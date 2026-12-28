//! What is behind our window, as live pictures that can be moved and stretched. The backdrop brush of the compositor cannot.
//! Nothing is recorded: the window manager draws the windows once more, as it does for the previews.
use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::thumbs::shared;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::IDCompositionDesktopDevice;
use windows::Win32::Graphics::Dwm::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

type Part = (i32, i32, i32, i32);
/// How long glass may take to become smaller. Until then it needs the larger picture.
const SHRINKS: Duration = Duration::from_millis(1200);

/// A window and where it is, in pixels of ours: `left, top, right, bottom`.
pub type Place = (isize, (i32, i32, i32, i32));

const ENABLE_3D: u32 = 0x400_0000;

/// The part of the scene that is needed, as one picture for all the glass there. Drawing it once for every piece took too long.
#[derive(Clone)]
pub struct Picture {
    /// Blurred a little: glass is never quite clear, not even at its edge.
    /// That of the bar is bent already, for all of its glass at once: stretching a blurred picture has it blurred again for every piece.
    pub light: CompositionSurfaceBrush,
    /// Blurred more, for what lies between that and the frost. The bar has none: it is too low for it, and has the most pieces of glass.
    pub soft: Option<CompositionVisualSurface>,
    /// `x`, `y`, `w` and `h` of that part, in pixels of our window.
    pub place: CompositionPropertySet,
}

pub struct Behind {
    win: HWND,
    older: IDCompositionDesktopDevice,
    /// Everything there, in pixels of our window.
    scene: ContainerVisual,
    /// One for the bar, and one for the panel that is open: together they would be as wide as the one and as high as the other.
    views: [View; 2],
    /// Belongs into the tree of the window, or the pictures stay empty. There it shows nothing.
    pub hidden: ContainerVisual,
    shown: Vec<Seen>,
}
/// A part of the scene.
struct View {
    surface: CompositionVisualSurface,
    picture: Picture,
    /// What they are made from.
    sharp: CompositionSurfaceBrush,
    blurred: Vec<Blurred>,
    /// How much the sharp one is stretched upright, about the middle of the bar.
    bend: f32,
    part: Option<(Part, Instant)>,
    middle: f32,
}
/// A blurred copy of it.
struct Blurred {
    surface: CompositionVisualSurface,
    scene: ContainerVisual,
    sprite: SpriteVisual,
}
struct Seen {
    source: isize,
    id: isize,
    /// Moves the picture, which cannot be moved itself.
    frame: ContainerVisual,
    visual: Visual,
    at: (i32, i32, i32, i32),
}

impl Behind {
    /// `bar` and `panel`: how much their pictures are blurred. `bend`: how much that of the bar is stretched. `None` where Windows does not have what it takes.
    pub fn new(gfx: &Rc<Gfx>, win: isize, size: (f32, f32), bar: f32, bend: f32, panel: (f32, f32)) -> Option<Behind> {
        shared()?;
        let scene = gfx.compositor.CreateContainerVisual().ok()?;
        scene.SetSize(Vector2 { X: size.0, Y: size.1 }).ok()?;
        let hidden = gfx.compositor.CreateContainerVisual().ok()?;
        hidden.SetClip(&gfx.compositor.CreateInsetClip().ok()?).ok()?;
        hidden.Children().ok()?.InsertAtTop(&scene).ok()?;
        let views = [View::new(gfx, &scene, &[bar], bend).ok()?, View::new(gfx, &scene, &[panel.0, panel.1], 1.0).ok()?];
        Some(Behind { win: HWND(win as _), older: gfx.older.clone()?, scene, views, hidden, shown: vec![] })
    }
    /// Of the bar, and of the open panel.
    pub fn pictures(&self) -> [Picture; 2] {
        [self.views[0].picture.clone(), self.views[1].picture.clone()]
    }
    /// The part of the window (`left, top, right, bottom`) where there is glass of the bar, or of a panel, and the height the middle of it is at.
    pub fn frame(&mut self, panel: bool, part: Part, middle: f32) -> Result<()> {
        self.views[panel as usize].frame(part, middle)
    }
    /// Exactly these windows, the lowest first.
    pub fn show(&mut self, list: &[Place]) {
        if self.shown.len() == list.len() && self.shown.iter().zip(list).all(|(a, b)| (a.source, a.at) == *b) {
            return;
        }
        let order = self.shown.iter().map(|s| s.source).ne(list.iter().map(|l| l.0));
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            let seen = match old.iter().position(|s| s.source == *source) {
                Some(i) => Some(old.remove(i)),
                None => self.add(*source, (at.2 - at.0, at.3 - at.1)),
            };
            if let Some(mut s) = seen {
                if s.at != *at {
                    let _ = s.go(*at);
                }
                self.shown.push(s);
            }
        }
        for s in old {
            self.drop_one(s);
        }
        if order {
            let _ = (|| -> Result<()> {
                let kids = self.scene.Children()?;
                for s in &self.shown {
                    kids.Remove(&s.frame)?;
                    kids.InsertAtTop(&s.frame)?;
                }
                Ok(())
            })();
        }
        unsafe {
            let _ = self.older.Commit();
        }
    }
    /// All of it, as it is.
    pub fn scene(&self) -> &ContainerVisual {
        &self.scene
    }
    pub fn len(&self) -> usize {
        self.shown.len()
    }
    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }
    fn drop_one(&self, s: Seen) {
        let _ = self.scene.Children().and_then(|k| k.Remove(&s.frame));
        unsafe {
            let _ = DwmUnregisterThumbnail(s.id);
        }
    }
    fn add(&self, source: isize, (w, h): (i32, i32)) -> Option<Seen> {
        // It has to know its size from the beginning.
        let whole = RECT { left: 0, top: 0, right: w, bottom: h };
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | ENABLE_3D,
            rcDestination: whole,
            rcSource: whole,
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
        unsafe {
            shared()?(self.win, HWND(source as _), 2, &p, self.older.as_raw(), &mut v, &mut id).ok().ok()?;
            if v.is_null() {
                return None;
            }
            let visual = IUnknown::from_raw(v).cast::<Visual>();
            let Ok(visual) = visual else {
                let _ = DwmUnregisterThumbnail(id);
                return None;
            };
            let frame = (|| -> Result<ContainerVisual> {
                let f = self.scene.Compositor()?.CreateContainerVisual()?;
                f.Children()?.InsertAtTop(&visual)?;
                self.scene.Children()?.InsertAtTop(&f)?;
                Ok(f)
            })();
            let Ok(frame) = frame else {
                let _ = DwmUnregisterThumbnail(id);
                return None;
            };
            Some(Seen { source, id, frame, visual, at: (0, 0, w, h) })
        }
    }
}
/// As large as it is, from the top left corner.
pub(crate) fn top_left(b: CompositionSurfaceBrush) -> Result<CompositionSurfaceBrush> {
    b.SetStretch(CompositionStretch::None)?;
    b.SetHorizontalAlignmentRatio(0.0)?;
    b.SetVerticalAlignmentRatio(0.0)?;
    Ok(b)
}
impl Blurred {
    fn new(c: &Compositor, sharp: &CompositionSurfaceBrush, blur: f32) -> Result<Blurred> {
        let src: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(h!("sharp"))?.cast()?;
        let b = c.CreateEffectFactory(&Effect::blur(src, blur))?.CreateBrush()?;
        b.SetSourceParameter(h!("sharp"), sharp)?;
        let sprite = c.CreateSpriteVisual()?;
        sprite.SetBrush(&b)?;
        // Windows keeps a surface brighter than white only if it finds something as bright in there, and it does not look into effects. Then
        // the picture of an HDR video burns out to plain white. One pixel of the sharp picture under the blurred one is enough to find it.
        let hint = c.CreateSpriteVisual()?;
        hint.SetSize(Vector2 { X: 1.0, Y: 1.0 })?;
        hint.SetBrush(sharp)?;
        let scene = c.CreateContainerVisual()?;
        scene.Children()?.InsertAtTop(&hint)?;
        scene.Children()?.InsertAtTop(&sprite)?;
        let surface = c.CreateVisualSurface()?;
        surface.SetSourceVisual(&scene)?;
        Ok(Blurred { surface, scene, sprite })
    }
}
impl View {
    fn new(gfx: &Rc<Gfx>, scene: &ContainerVisual, blurs: &[f32], bend: f32) -> Result<View> {
        let c = &gfx.compositor;
        let surface = c.CreateVisualSurface()?;
        surface.SetSourceVisual(scene)?;
        let sharp = top_left(c.CreateSurfaceBrushWithSurface(&surface)?)?;
        let blurred = blurs.iter().map(|b| Blurred::new(c, &sharp, *b)).collect::<Result<Vec<_>>>()?;
        let (light, soft) = (top_left(c.CreateSurfaceBrushWithSurface(&blurred[0].surface)?)?, blurred.get(1).map(|b| b.surface.clone()));
        let place = c.CreatePropertySet()?;
        for n in [h!("x"), h!("y"), h!("w"), h!("h")] {
            place.InsertScalar(n, 0.0)?;
        }
        Ok(View { surface, picture: Picture { light, soft, place }, sharp, blurred, bend, part: None, middle: 0.0 })
    }
    /// It grows at once, and shrinks after a while.
    fn frame(&mut self, part: Part, middle: f32) -> Result<()> {
        let now = Instant::now();
        let moved = std::mem::replace(&mut self.middle, middle) != middle;
        let part = match &mut self.part {
            Some((old, at)) if *old == part && !moved => {
                *at = now;
                return Ok(());
            }
            Some((old, at)) if now.duration_since(*at) < SHRINKS => {
                let both = (old.0.min(part.0), old.1.min(part.1), old.2.max(part.2), old.3.max(part.3));
                if both == *old && !moved {
                    return Ok(());
                }
                both
            }
            _ => part,
        };
        self.part = Some((part, now));
        let (x, y, w, h) = (part.0 as f32, part.1 as f32, (part.2 - part.0) as f32, (part.3 - part.1) as f32);
        self.surface.SetSourceOffset(Vector2 { X: x, Y: y })?;
        self.surface.SetSourceSize(Vector2 { X: w, Y: h })?;
        let size = Vector2 { X: w, Y: h };
        if self.bend != 1.0 {
            self.sharp.SetScale(Vector2 { X: 1.0, Y: self.bend })?;
            self.sharp.SetOffset(Vector2 { X: 0.0, Y: (middle - y) * (1.0 - self.bend) })?;
        }
        for b in &self.blurred {
            b.scene.SetSize(size)?;
            b.sprite.SetSize(size)?;
            b.surface.SetSourceSize(size)?;
        }
        for (n, v) in [(h!("x"), x), (h!("y"), y), (h!("w"), w), (h!("h"), h)] {
            self.picture.place.InsertScalar(n, v)?;
        }
        Ok(())
    }
}
impl Seen {
    fn go(&mut self, at: (i32, i32, i32, i32)) -> Result<()> {
        let (w, h) = (at.2 - at.0, at.3 - at.1);
        self.frame.SetOffset(Vector3 { X: at.0 as f32, Y: at.1 as f32, Z: 0.0 })?;
        let sized = (w, h) != (self.at.2 - self.at.0, self.at.3 - self.at.1);
        self.at = at;
        if sized {
            let whole = RECT { left: 0, top: 0, right: w, bottom: h };
            // Without the last flag it refuses.
            let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | ENABLE_3D, rcDestination: whole, rcSource: whole, ..Default::default() };
            unsafe {
                DwmUpdateThumbnailProperties(self.id, &p)?;
            }
            self.visual.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        }
        Ok(())
    }
}
impl Drop for Behind {
    fn drop(&mut self) {
        self.show(&[]);
    }
}
