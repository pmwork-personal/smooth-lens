//! The thread that makes the glass, see the crate.
use crate::behind::{self, Place};
use crate::screens::{self, Monitor};
use smooth_compose::glass::{self, Backdrop, Glass, GlassStyle, Shape};
use smooth_compose::{Behind, Edge, Gfx, Liquid, LiquidPanel};
use smooth_shapes::color::{Palette, rgb};
use smooth_shapes::rect;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Everything is looked at again at least this often.
const LOOKS: Duration = Duration::from_millis(1000);
/// While something moves, everything but its place is looked at this often.
const STEP: Duration = Duration::from_millis(16);
/// While a new picture is on its way, it is looked for this often.
const SOON: Duration = Duration::from_millis(3);
/// Without a window for so long, the graphics device goes.
const IDLE: Duration = Duration::from_secs(30);
/// The corners of a window, in units.
const CORNER: f32 = 8.0;
/// A window is large, so its glass bends further in than a panel of Smooth, and blurs more. The blur is there soon enough that nothing sharp is
/// behind the names of files.
const EDGE: Edge = Edge { depth: 83.0, refraction: 91.0, blur: 40.0, whole: 140.0 };
/// A window that gets larger gets a new sheet each time it has grown by so much, in pixels.
const ROOM: f32 = 512.0;

type Sides = (i32, i32, i32, i32);

/// The windows that want glass.
static WANTED: Mutex<Vec<isize>> = Mutex::new(vec![]);
/// The thread, once it is there.
static THREAD: AtomicU32 = AtomicU32::new(0);

/// Say this early: what takes longest is then done beside everything else, and the first window has its glass sooner.
pub fn prepare() {
    smooth_compose::liquid::prepare();
}

/// Whether this window of ours is to have glass. May be said as often as one likes.
pub fn want(window: isize, on: bool) {
    let h = HWND(window as _);
    let first = {
        let Ok(mut all) = WANTED.lock() else { return };
        if all.contains(&window) == on {
            return;
        }
        if on {
            all.push(window)
        } else {
            all.retain(|w| *w != window)
        }
        // Until there is a picture the window is black, see `gpui_windows::put_glass`.
        unsafe {
            if on {
                let _ = SetPropW(h, w!("ArkeGlass"), Some(HANDLE(1 as _)));
            } else {
                let _ = RemovePropW(h, w!("ArkeGlass"));
            }
        }
        on && THREAD.compare_exchange(0, 1, Relaxed, Relaxed).is_ok()
    };
    if !on {
        gpui_windows::put_glass(window, None);
    }
    if first {
        let made = std::thread::Builder::new().name("arke-glass".into()).spawn(|| {
            if let Err(e) = run() {
                log::warn!("no glass: {e}");
            }
            // The windows are black then, and stay it.
            let all = WANTED.lock().map(|a| a.clone()).unwrap_or_default();
            all.into_iter().for_each(|w| gpui_windows::put_glass(w, None));
        });
        if let Err(e) = made {
            log::warn!("no thread for the glass: {e}");
        }
    } else {
        unsafe {
            let _ = PostThreadMessageW(THREAD.load(Relaxed), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}

/// The inside of a window on the desktop, where Arke's own layer is, and whether it has round corners.
#[derive(Clone, Copy, PartialEq)]
struct Seen {
    at: Sides,
    square: bool,
}
fn inside(h: HWND) -> Option<Sides> {
    let (mut r, mut p) = (RECT::default(), POINT::default());
    unsafe {
        GetClientRect(h, &mut r).ok()?;
        ClientToScreen(h, &mut p).ok().ok()?;
    }
    (r.right > 0 && r.bottom > 0).then_some((p.x, p.y, p.x + r.right, p.y + r.bottom))
}
fn seen(h: HWND) -> Option<Seen> {
    behind::shown(h)?;
    Some(Seen { at: inside(h)?, square: unsafe { IsZoomed(h) }.as_bool() || snapped(h) })
}
/// Windows has put it into a part of the screen.
fn snapped(h: HWND) -> bool {
    type Ask = unsafe extern "system" fn(HWND) -> BOOL;
    static ASK: std::sync::OnceLock<Option<Ask>> = std::sync::OnceLock::new();
    // Not in the libraries of older kits.
    let ask =
        ASK.get_or_init(|| unsafe { GetProcAddress(GetModuleHandleW(w!("user32.dll")).ok()?, s!("IsWindowArranged")).map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(f)) });
    ask.is_some_and(|f| unsafe { f(h) }.as_bool())
}

/// The place in a window where the glass is made. A window has only one, so the glass for one screen and the next one for another share it.
struct Stage {
    gfx: Rc<Gfx>,
    root: ContainerVisual,
    target: DesktopWindowTarget,
}
impl Stage {
    fn new(gfx: &Rc<Gfx>, win: HWND) -> Result<Stage> {
        // Arke's layer is on the lower of the two places a window has for such trees. Nothing of ours is seen on the upper one: pictures are only
        // made of what is in the tree of a window.
        let target = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(win, true)? };
        let root = gfx.compositor.CreateContainerVisual()?;
        root.SetClip(&gfx.compositor.CreateInsetClip()?)?;
        target.SetRoot(&root)?;
        Ok(Stage { gfx: gfx.clone(), root, target })
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        // Or the window counts as taken for as long as anybody still knows of it.
        let _ = self.target.Close();
    }
}

/// The glass and what it takes to draw it, for one screen.
struct Made {
    screen: isize,
    /// A window larger than this needs another one.
    most: (f32, f32),
    scale: f32,
    glass: Glass,
    liquid: Liquid,
    behind: Behind,
    root: ContainerVisual,
}
impl Made {
    fn new(stage: &Stage, win: HWND, screen: &Monitor, (w, h): (f32, f32)) -> Result<Made> {
        let (gfx, c, k) = (&stage.gfx, &stage.gfx.compositor, screen.scale);
        let root = c.CreateContainerVisual()?;
        stage.root.Children()?.InsertAtTop(&root)?;
        let haze = (glass::HAZE.0 * k, glass::HAZE.1 * k);
        let behind = Behind::new(gfx, win.0 as isize, (w, h), glass::BAR_HAZE * k, glass::BAR_BEND, haze).ok_or(Error::from(E_NOTIMPL))?;
        root.Children()?.InsertAtBottom(&behind.hidden)?;
        let bars = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&bars)?;
        let liquid = Liquid::new(gfx, &behind, &root, &bars, (w, h), false, k, screens::white(&screen.name))?;
        let glass = Glass::new(gfx, (w, h))?;
        root.Children()?.InsertAtTop(&glass.root)?;
        glass.set_anchor(0.0, 0.0)?;
        glass.style(&GlassStyle::new(gfx, Backdrop::Solid, k, 0.0, None)?, &Palette::new(true, rgb(0xffffff)))?;
        glass.flat()?;
        glass.show()?;
        Ok(Made { screen: screen.id, most: (w, h), scale: k, glass, liquid, behind, root })
    }
    fn shape(&mut self, s: Seen) -> Result<()> {
        let (w, h) = ((s.at.2 - s.at.0) as f32, (s.at.3 - s.at.1) as f32);
        if w > self.most.0 || h > self.most.1 {
            // It does not fit any more. `look` makes another one.
            return Ok(());
        }
        let radius = if s.square { 0.0 } else { (CORNER * self.scale).round() };
        self.glass.move_to(Shape { rect: rect(0.0, 0.0, w, h), radius }, None)?;
        let panel = LiquidPanel { glass: &self.glass, grown: false, open: true, below: vec![], glides: false, rides: false, drops: false, frosted: None, edge: Some(EDGE), room: Some(ROOM) };
        self.liquid.panels(&self.behind, &[panel])
    }
}
impl Drop for Made {
    fn drop(&mut self) {
        let _ = self.root.Children().and_then(|k| k.RemoveAll());
        let _ = self.root.Parent().and_then(|p| p.Children()?.Remove(&self.root));
    }
}
struct Pane {
    win: HWND,
    made: Option<Made>,
    /// The next one, until it has something to show.
    next: Option<Made>,
    /// The sheet that is in the window.
    shows: Option<(isize, u64)>,
    seen: Option<Seen>,
    /// The windows behind, on the desktop, and those of them that are in the picture.
    places: Vec<Place>,
    shown: Vec<isize>,
    /// When it last could not be made. It is not tried again at once.
    failed: Option<Instant>,
    /// Goes last: what is above hangs in it.
    stage: Option<Stage>,
}
impl Pane {
    fn new(win: isize) -> Pane {
        Pane { win: HWND(win as _), made: None, next: None, shows: None, seen: None, places: vec![], shown: vec![], failed: None, stage: None }
    }
    /// Glass for this screen, in the place this window has for it.
    fn make(&mut self, gfx: &Rc<Gfx>, screen: &Monitor, most: (f32, f32)) -> Result<()> {
        if !self.stage.as_ref().is_some_and(|s| Rc::ptr_eq(&s.gfx, gfx)) {
            (self.next, self.made, self.stage) = (None, None, None);
            self.stage = Some(Stage::new(gfx, self.win)?);
        }
        // The one that was on its way is not wanted any more.
        self.next = None;
        if let Some(stage) = &self.stage {
            self.next = Some(Made::new(stage, self.win, screen, most)?);
        }
        Ok(())
    }
    /// The window moves: this has to be quick.
    fn follow(&mut self) {
        let (Some(mut s), Some(at)) = (self.seen, inside(self.win)) else { return };
        if at == s.at {
            return;
        }
        let same = (at.2 - at.0, at.3 - at.1) == (s.at.2 - s.at.0, s.at.3 - s.at.1);
        s.at = at;
        self.seen = Some(s);
        if !same {
            self.shape();
        }
        self.scene(false);
    }
    /// The glass is as large as the window.
    fn shape(&mut self) {
        let Some(s) = self.seen else { return };
        for m in self.made.iter_mut().chain(&mut self.next) {
            if let Err(e) = m.shape(s) {
                log::debug!("glass: {e}");
            }
        }
    }
    /// What is behind, where it is from here. `less`: only take away what is no longer there. Two windows that change places must never be in the
    /// pictures of each other.
    fn scene(&mut self, less: bool) {
        let Some(s) = self.seen else { return };
        let (x, y) = (s.at.0, s.at.1);
        let old: Vec<isize> = if less { self.shown.clone() } else { vec![] };
        let list: Vec<Place> = self.places.iter().filter(|p| !less || old.contains(&p.0)).map(|(h, p)| (*h, (p.0 - x, p.1 - y, p.2 - x, p.3 - y))).collect();
        self.shown = list.iter().map(|p| p.0).collect();
        for m in self.made.iter_mut().chain(&mut self.next) {
            m.behind.show(&list);
        }
    }
    /// Put the newest sheet into the window, once there is something on it. `true` while it is waited for.
    fn hand_over(&mut self) -> bool {
        if self.seen.is_none() {
            // Nobody sees it, so nothing is drawn.
            return false;
        }
        let id = |m: &Made| std::ptr::from_ref(&m.root).addr() as isize;
        if let Some(n) = &self.next {
            match n.liquid.sheet_of(&n.glass) {
                Some(sheet) if sheet.drawn.load(Relaxed) => {
                    self.made = self.next.take();
                    self.shows = None;
                }
                _ => return true,
            }
        }
        let Some(m) = &self.made else { return false };
        let Some(sheet) = m.liquid.sheet_of(&m.glass) else { return false };
        let key = (id(m), sheet.id);
        if self.shows == Some(key) {
            return false;
        }
        if !sheet.drawn.load(Relaxed) {
            return true;
        }
        gpui_windows::put_glass(self.win.0 as isize, Some(sheet.chain));
        self.shows = Some(key);
        false
    }
}

/// How large the glass can get before another one is made: a window may reach over the edge of its screen, and be wider than that. One that is
/// larger than every screen gets some more, as it may still grow.
fn room(all: &[Monitor], (w, h): (f32, f32)) -> (f32, f32) {
    let (a, b) = all.iter().fold((0f32, 0f32), |(a, b), m| (a.max(m.w as f32), b.max(m.h as f32)));
    let most = |screen: f32, v: f32| if v > screen { v + ROOM } else { screen };
    (most(a, w), most(b, h))
}

#[derive(Default)]
struct All {
    /// Only while there are windows.
    gfx: Option<Rc<Gfx>>,
    since: Option<Instant>,
    panes: Vec<Pane>,
    /// Whose moves are heard about, by the threads of the windows.
    heard: Vec<(u32, HWINEVENTHOOK)>,
}
thread_local! {
    static ALL: RefCell<All> = RefCell::default();
    static NEWS: Cell<bool> = const { Cell::new(true) };
}

impl All {
    /// Look at everything anew. Says when to do so again at the latest.
    fn look(&mut self) -> Duration {
        let mut wanted = WANTED.lock().map(|a| a.clone()).unwrap_or_default();
        wanted.retain(|h| unsafe { IsWindow(Some(HWND(*h as _))) }.as_bool());
        if let Ok(mut a) = WANTED.lock() {
            a.retain(|h| unsafe { IsWindow(Some(HWND(*h as _))) }.as_bool());
        }
        self.panes.retain(|p| wanted.contains(&(p.win.0 as isize)));
        for h in wanted {
            if !self.panes.iter().any(|p| p.win.0 as isize == h) {
                self.panes.push(Pane::new(h));
            }
        }
        let now = Instant::now();
        if self.panes.is_empty() {
            self.hear();
            if self.since.is_some_and(|t| now.duration_since(t) > IDLE) {
                self.gfx = None;
            }
            return if self.gfx.is_some() { LOOKS } else { IDLE };
        }
        self.since = Some(now);
        let gfx = match &self.gfx {
            Some(g) => g.clone(),
            None => match Gfx::new() {
                Ok(g) => self.gfx.insert(g).clone(),
                Err(e) => {
                    log::warn!("no graphics device for the glass: {e}");
                    return IDLE;
                }
            },
        };
        let monitors = std::cell::OnceCell::new();
        for p in &mut self.panes {
            p.seen = seen(p.win);
            let Some(s) = p.seen else {
                // Minimized, or on another desktop. The last picture stays, and nothing new is drawn.
                p.places.clear();
                p.made.iter_mut().chain(&mut p.next).for_each(|m| m.behind.show(&[]));
                p.shown.clear();
                continue;
            };
            let screen = unsafe { MonitorFromWindow(p.win, MONITOR_DEFAULTTONEAREST) }.0 as isize;
            let size = ((s.at.2 - s.at.0) as f32, (s.at.3 - s.at.1) as f32);
            let fits = |m: &Made| m.screen == screen && size.0 <= m.most.0 && size.1 <= m.most.1 && !m.liquid.dead();
            if !p.next.as_ref().or(p.made.as_ref()).is_some_and(fits) && p.failed.is_none_or(|t| now.duration_since(t) >= LOOKS) {
                let all: &Vec<Monitor> = monitors.get_or_init(screens::monitors);
                let t = Instant::now();
                p.failed = None;
                if let Some(Err(e)) = all.iter().find(|m| m.id == screen).map(|m| p.make(&gfx, m, room(all, size))) {
                    log::warn!("glass could not be made: {e}");
                    p.failed = Some(now);
                }
                p.shown.clear();
                log::debug!("glass made in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
            }
            p.shape();
            p.places = behind::below(p.win, s.at);
        }
        // First out of the pictures, then into them.
        self.panes.iter_mut().for_each(|p| p.scene(true));
        self.panes.iter_mut().for_each(|p| p.scene(false));
        self.hear();
        LOOKS
    }
    /// `true` while something new is on its way into a window.
    fn hand_over(&mut self) -> bool {
        self.panes.iter_mut().fold(false, |waits, p| p.hand_over() | waits)
    }
    /// Hear about every move of our windows, and of those behind them.
    fn hear(&mut self) {
        let all = self.panes.iter().flat_map(|p| std::iter::once(p.win.0 as isize).chain(p.places.iter().map(|x| x.0)));
        let mut threads: Vec<u32> = all.map(|h| unsafe { GetWindowThreadProcessId(HWND(h as _), None) }).filter(|t| *t != 0).collect();
        threads.sort_unstable();
        threads.dedup();
        self.heard.retain(|(t, hook)| {
            let stays = threads.contains(t);
            if !stays {
                unsafe {
                    let _ = UnhookWinEvent(*hook);
                }
            }
            stays
        });
        for t in threads {
            if !self.heard.iter().any(|h| h.0 == t) {
                let e = EVENT_OBJECT_LOCATIONCHANGE;
                self.heard.push((t, unsafe { SetWinEventHook(e, e, None, Some(moved), 0, t, WINEVENT_OUTOFCONTEXT) }));
            }
        }
    }
}

unsafe extern "system" fn moved(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() || unsafe { GetAncestor(h, GA_ROOT) } != h {
        return;
    }
    // It may come while something of ours waits for an answer.
    ALL.with(|a| {
        if let Ok(mut a) = a.try_borrow_mut()
            && let Some(p) = a.panes.iter_mut().find(|p| p.win == h)
        {
            p.follow();
        }
    });
    NEWS.set(true);
}
unsafe extern "system" fn changed(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    // The order of the windows is told of the desktop.
    if obj != OBJID_WINDOW.0 && obj != OBJID_CLIENT.0 || child != 0 || h.is_invalid() {
        return;
    }
    let top = unsafe { GetAncestor(h, GA_ROOT) };
    if obj == OBJID_CLIENT.0 || top.is_invalid() || top == h {
        NEWS.set(true);
    }
}

fn run() -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let size = size_of::<DispatcherQueueOptions>() as u32;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let mut m = MSG::default();
        // Makes the queue, so that nothing sent to it gets lost.
        let _ = PeekMessageW(&mut m, None, WM_USER, WM_USER, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        for (a, b) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            SetWinEventHook(a, b, None, Some(changed), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        let (mut next, mut soonest) = (Instant::now(), Instant::now());
        loop {
            let waits = ALL.with_borrow_mut(All::hand_over);
            let mut until = if NEWS.get() { soonest.min(next) } else { next };
            if waits {
                until = until.min(Instant::now() + SOON);
            }
            // Rounded up, or it would go round and round for the last bit of it.
            let left = until.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000) as u32;
            if left > 0 {
                MsgWaitForMultipleObjects(None, false, left, QS_ALLINPUT);
            }
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_NULL {
                    // Another window wants glass, or one no longer does.
                    NEWS.set(true);
                    soonest = Instant::now();
                }
                DispatchMessageW(&m);
            }
            let now = Instant::now();
            if NEWS.get() && now >= soonest || now >= next {
                NEWS.set(false);
                soonest = now + STEP;
                next = Instant::now() + ALL.with_borrow_mut(All::look);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_window_wider_than_its_screen_has_room() {
        let screen = |w, h| Monitor { id: 0, name: String::new(), x: 0, y: 0, w, h, scale: 1.0, primary: false };
        let two = [screen(5120, 2160), screen(1440, 2560)];
        assert_eq!(room(&two, (1481.0, 899.0)), (5120.0, 2560.0));
        assert_eq!(room(&two[1..], (1481.0, 899.0)), (1481.0 + ROOM, 2560.0));
    }
}
