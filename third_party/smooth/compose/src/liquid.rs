//! Pills of glass that bend what is behind them, and a clear drop that glides over them from one thing to the next.
//!
//! The compositor cannot do either, so this is drawn here, from two live pictures the compositor makes of its own scenes: what is behind
//! the window (see `behind`), and what is on that pill. Nothing of the screen is recorded, and nothing is kept. It is drawn on a thread of
//! its own, because the drop must not wait for whatever else the program does, and only while something changes.
//!
//! What it shows are two sheets: the glass, under what is on the pills, and the drop, over it. Every pill shows its own part of the first. In the drop the things under it are seen
//! again, larger. So everything on the pill stays what it was, and does not know about any of this.
use crate::behind::{top_left, Behind};
use crate::gfx::Gfx;
use crate::glass::Glass;
use smooth_motion::Animated;
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::Composition::ICompositorInterop;
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// How high the strip along the edge of the screen is that this can draw in, in units of the interface.
const HIGH: f32 = 88.0;
/// A pill that grows higher than this becomes a panel, and that has the other glass. Between the two heights one passes into the other.
const PANEL: (f32, f32) = (64.0, 76.0);
/// How many times as high as that a pill is still drawn, unseen, so that it never ends before the panel is there.
const FAR: f32 = 3.0;
/// So much of the sheet each pill shows around itself. What is drawn is never quite where the pill is while that moves fast.
const AROUND: f32 = 24.0;
/// The lower sheet has this many strips below each other. Pills next to each other are never on the same one: on their way they may meet,
/// as when one makes room for a panel and the one before it leaves.
const LANES: usize = 3;
/// So much smaller than it is going to be, on each side together, the drop comes up.
const GROWS: f32 = 14.0;
/// As wide as the drop is on an icon. Wider ones are stretched and magnify no more than this one, counted in units, or what is in them would be
/// pushed out of them.
const SMALL: f32 = 56.0;
/// How far it reaches over a pill that it goes around, on each side.
pub const OVER: f32 = 5.0;
/// How far it is from one thing to the next. The springs count in that.
const STEP: f32 = 42.0;
/// How much larger things are in the drop.
const LARGER: f32 = 1.22;
/// As many levels of blur as the shader may ask for.
const LEVELS: u32 = 6;

/// What a kind of glass does to light. Lengths in units of the interface.
#[derive(Clone, Copy)]
struct Material {
    refraction: f32,
    depth: f32,
    outer: (f32, f32),
    pinch: (f32, f32),
    sideways: f32,
    dispersion: f32,
    across: f32,
    /// How much, what part of it there is at the edge, and how far in there is all of it.
    blur: (f32, f32, f32),
    range: (f32, f32),
    slope: f32,
    saturation: f32,
    rim: (f32, f32),
    dark_edge: f32,
    inner_glow: f32,
    inner_shadow: f32,
    shadow: (f32, f32, f32),
}
/// How much of the light behind the pills lets through.
const TINT: f32 = 0.32;
/// The pills: clear glass, tinted black. Over black nothing is left of it but its rim. It bends all around, and more than the drop alone, whose
/// strong bend is that of the things in it. It is a little blurred, by about a fifth of what frost would be: not at all at the edge, and all of
/// it only in the middle.
const PILL: Material = Material {
    refraction: 26.0,
    depth: 14.0,
    pinch: (0.0, 12.0),
    sideways: 0.0,
    dispersion: 0.2,
    across: 0.0,
    blur: (2.6, 0.0, 22.0),
    range: (0.0, TINT),
    saturation: TINT,
    inner_shadow: 0.024,
    shadow: (0.0, 5.8, 6.5),
    ..DROP
};
/// On panels are small and dim words, so they are a little darker.
const PANE_TINT: f32 = 0.24;
/// The panels: the same edge, and from there a long way to frost so soft that nothing behind can be made out. Their rim is the one of `Glass`: that is exactly at the edge while they grow and shrink, and two of them would show.
const PANE: Material = Material { refraction: 34.0, depth: 20.0, blur: (25.0, 0.0, 70.0), range: (0.0, PANE_TINT), saturation: PANE_TINT, rim: (0.0, 0.6), inner_glow: 0.0, ..PILL };
/// The white glass of the light theme bends in the same way. So much white is in it: with less, small words cannot be read over something black.
const WHITE: f32 = 0.63;
/// As many levels as the most blur needs: with seven, 80 pixels.
const SOFT: u32 = 7;
/// How far a panel may swing over its place, in units.
const SWINGS: f32 = 30.0;
/// The drop itself, clear.
const DROP: Material = Material {
    refraction: 24.0,
    depth: 8.0,
    outer: (0.0, 2.0),
    pinch: (3.4, 12.0),
    sideways: 1.0,
    dispersion: 0.8,
    across: 1.0,
    blur: (0.0, 1.0, 8.0),
    range: (0.0, 1.0),
    slope: 0.0,
    saturation: 1.05,
    rim: (0.55, 0.6),
    dark_edge: 0.6,
    inner_glow: 0.05,
    inner_shadow: 0.067,
    shadow: (0.067, 4.0, 4.3),
};
/// What it does to the things in it: near its edge they smear inwards.
const THINGS: Material =
    Material { refraction: 23.0, depth: 16.0, pinch: (0.0, 12.0), sideways: 0.5, dispersion: 0.18, across: 0.0, saturation: 1.0, inner_glow: 0.0, inner_shadow: 0.0, shadow: (0.0, 4.0, 4.3), ..DROP };

/// As in the shader.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default, PartialEq)]
struct Frame {
    size: [f32; 2],
    ppp: f32,
    white: f32,
    drop: [f32; 4],
    drop_radius: [f32; 2],
    drop_power: f32,
    magnify: f32,
    light: [f32; 2],
    /// To where the shader has the next four.
    gap: [f32; 2],
    accent: [f32; 4],
    lane_high: f32,
    lanes: f32,
    seen: f32,
    rest_seen: f32,
    rest: [f32; 4],
    rest_radius: [f32; 2],
    rest_power: f32,
    meld: f32,
    rest_magnify: f32,
    end: [f32; 3],
    rims: [f32; 4],
}
/// How far the corners reach along each side, and the power of their curve: 2 is a circle.
type Corners = ([f32; 2], f32);
/// The same for one piece of glass.
type Numbers = [f32; 36];

/// The corners of a capsule: a little longer than round, so that the straight sides run into them softly.
fn capsule(w: f32, h: f32) -> Corners {
    let half = w.min(h) / 2.0;
    let k = ((w.max(h) / w.min(h).max(0.1)) - 1.0).clamp(0.0, 0.3) / 0.3;
    let mix = |to: f32| half + (to - half) * k;
    ([mix((half * 1.16).min(w / 2.0)), mix((half * 1.16).min(h / 2.0))], 2.0 + 0.18 * k)
}
/// Corners of this radius, which begin a little earlier and are a little squarer than a circle, if there is room for it.
fn rounded(w: f32, h: f32, r: f32) -> Corners {
    let (half, want) = (w.min(h) / 2.0, r * 1.35);
    let k = ((half - r).max(0.0) / (want - r).max(0.01)).clamp(0.0, 1.0);
    let round = r.min(half);
    ([round + (want - round) * k; 2], 2.0 + 0.83 * k)
}
impl Material {
    /// The same glass with white in it instead of black.
    fn white(self, light: bool) -> Material {
        if light {
            // Light along its edge could not be seen on something white, so there is a fine shade instead.
            let rim = if self.rim.0 > 0.0 { (-0.45, self.rim.1) } else { self.rim };
            Material { range: (WHITE, 1.0), saturation: 1.0 - WHITE, rim, inner_glow: 0.0, dark_edge: 1.5, ..self }
        } else {
            self
        }
    }
    /// All of the blur is there this far in already, in units of the interface.
    fn soon(self, by: f32) -> Material {
        Material { blur: (self.blur.0, self.blur.1, by), ..self }
    }
    /// `presence`: how much of it is there already. Glass comes by getting thicker, not by fading in.
    fn numbers(&self, r: Rect, (radius, power): Corners, presence: f32, ppp: f32, light_bend: f32) -> Numbers {
        let k = ((r.w.min(r.h) / 2.0 / ppp) * 0.98 / self.depth).min(1.0);
        let on = presence * ppp;
        [
            r.cx(),
            r.cy(),
            r.w / 2.0,
            r.h / 2.0,
            radius[0],
            radius[1],
            power,
            1.0,
            self.refraction * k.max(0.35) * on,
            self.depth * k * ppp,
            self.outer.0 * k * on,
            self.outer.1 * k * ppp,
            self.dispersion,
            self.across,
            self.blur.0 * ppp * presence.sqrt(),
            presence,
            self.pinch.0 * k * on,
            self.pinch.1 * k * ppp,
            self.sideways,
            light_bend,
            self.range.0,
            self.range.1,
            if self.slope > 0.0 { self.slope } else { self.range.1 - self.range.0 },
            self.saturation,
            self.rim.0 * 0.72,
            self.rim.1 * ppp.max(1.0),
            self.dark_edge,
            self.inner_glow * 0.6,
            self.inner_shadow,
            self.shadow.0 * presence,
            self.shadow.1 * ppp,
            self.shadow.2 * ppp,
            self.blur.1,
            self.blur.2 * ppp,
            0.0,
            0.0,
        ]
    }
}

/// A number on a spring that is moved step by step, as its target may change with every picture.
#[derive(Clone, Copy, Default)]
struct Spring {
    at: f32,
    speed: f32,
}
impl Spring {
    fn step(&mut self, to: f32, (response, damping): (f32, f32), dt: f32) {
        let w = std::f32::consts::TAU / response;
        let h = dt / 4.0;
        for _ in 0..4 {
            self.speed += (w * w * (to - self.at) - 2.0 * damping * w * self.speed) * h;
            self.at += self.speed * h;
        }
    }
    fn rests(&self, to: f32) -> bool {
        (self.at - to).abs() < 0.001 && self.speed.abs() < 0.02
    }
}
/// What the drop is to be over: its middle, its size, and how round its corners are, in pixels of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aim {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub round: f32,
    /// How much of the coloured light it has along its lower edge.
    pub glow: f32,
}
impl Aim {
    /// On a sheet that begins at `x`, `y`, in units of the interface.
    fn seen(self, x: f32, y: f32, k: f32) -> Aim {
        Aim { x: (self.x - x) / k, y: (self.y - y) / k, w: self.w / k, h: self.h / k, round: self.round / k, glow: self.glow }
    }
}
/// How much of its bend a drop has at rest: what is in it is there to be seen. On its way it has all of it.
const CALM: f32 = 0.25;
/// How slowly it calms down: after so many seconds a good third of the stir is left.
const SETTLES: f32 = 1.10;
/// How stirred up a drop is, from 0 to 1, that goes `speed` units a second now. It is at once, and calms down slowly.
fn stirred(was: f32, speed: f32, dt: f32) -> f32 {
    let to = ((speed.abs() - 12.0) / 220.0).clamp(0.0, 1.0);
    let now = to + (was - to) * (-dt / if to > was { 0.02 } else { SETTLES }).exp();
    if to == 0.0 && now < 0.01 {
        0.0
    } else {
        now
    }
}
/// The drop: where it is, counted in steps, how far it is lifted, and how it is stretched by setting out and stopping. The rest is in units of the
/// interface.
#[derive(Clone, Copy, Default)]
struct Drop {
    at: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    round: Spring,
    glow: Spring,
    lift: Spring,
    flex: Spring,
    stir: f32,
}
impl Drop {
    /// `to`: what it is to be over, or nothing. In units of the interface. Returns whether it still moves.
    fn step(&mut self, to: Option<Aim>, dt: f32) -> bool {
        const GLIDE: (f32, f32) = (0.30, 0.90);
        let mut there = true;
        if let Some(a) = to {
            for (s, v) in [(&mut self.at, a.x / STEP), (&mut self.y, a.y), (&mut self.w, a.w), (&mut self.h, a.h), (&mut self.round, a.round), (&mut self.glow, a.glow)] {
                if self.lift.at < 0.02 {
                    // It comes up where it is wanted.
                    *s = Spring { at: v, speed: 0.0 };
                }
                s.step(v, GLIDE, dt);
                there &= s.rests(v);
            }
        } else {
            self.at.step(self.at.at, GLIDE, dt);
        }
        let up = to.is_some() as u8 as f32;
        self.lift.step(up, (0.27, 0.78), dt);
        self.flex.step(self.at.speed.abs() * STEP, (0.42, 0.9), dt);
        // Coming up it is on its way as well.
        self.stir = stirred(self.stir, self.at.speed * STEP + self.lift.speed * 40.0, dt);
        there &= self.lift.rests(up) && self.flex.speed.abs() < 20.0 && (self.stir == 0.0 || to.is_none());
        if there {
            (self.lift, self.flex, self.stir) = (Spring { at: up, speed: 0.0 }, Spring::default(), 0.0);
        }
        !there
    }
    /// Its size.
    fn size(&self) -> (f32, f32) {
        let up = self.lift.at.clamp(0.0, 1.1);
        let less = (1.0 - up) * GROWS;
        // Rubber on an icon. Around a whole pill it would show what is beside that.
        let pull = 0.16 * (self.flex.speed / 2300.0).tanh() * (0.2 + 0.8 * up.min(1.0)) * self.narrow().powi(2);
        let (w, h) = ((self.w.at - less).max(8.0), (self.h.at - less).max(8.0));
        (w + pull * w.min(SMALL), h / (1.0 + pull * (SMALL / w).min(1.0)))
    }
    /// Where it is on its sheet, in pixels.
    fn place(&self, k: f32) -> Rect {
        let (w, h) = self.size();
        rect((self.at.at * STEP - w / 2.0) * k, (self.y.at - h / 2.0) * k, w * k, h * k)
    }
    /// How the light on it turns while it glides.
    fn leans(&self) -> f32 {
        (self.at.speed / 40.0).clamp(-0.35, 0.35)
    }
    /// 1 on an icon, and less the wider it is. In a wide one is text, and that begins right at its edge.
    fn narrow(&self) -> f32 {
        (SMALL / self.w.at.max(1.0)).min(1.0)
    }
    /// 1 where it is as high as on the bar, and less on small buttons. The rim that bends what is in it would be all there is of those.
    fn roomy(&self) -> f32 {
        ((self.w.at.min(self.h.at) - 22.0) / (SMALL - 22.0)).clamp(0.2, 1.0)
    }
    /// How much larger things are in it.
    fn magnify(&self) -> f32 {
        1.0 + (LARGER - 1.0) * self.narrow().powf(1.5) * self.lift.at
    }
}

/// How large the resting drop is, in units: as high as the pill, whose ends go right around it on the first app and on the last.
pub const ROUND: f32 = 46.0;
/// How much of the coloured light it has along its lower edge. It takes the place of the mark under that app.
const LIGHT: f32 = 0.8;
/// From how far down that begins, 0 in the middle and 1 at the lower end, and how wide it is compared with the one of the Start pill.
const RIM: (f32, f32) = (0.45, 0.4);
/// So much there is between it and the other one beside it. They are liquid, and give way for that.
const APART: f32 = 2.5;
/// A second drop, round, that stays on the app in use. The other one takes it in when it comes there, and lets it out again.
#[derive(Clone, Copy, Default)]
struct Rest {
    /// Where it is on its pill, counted in steps from the left end, and how far down.
    at: Spring,
    y: f32,
    lift: Spring,
    flex: Spring,
    stir: f32,
    seen: f32,
}
impl Rest {
    /// `to`: its place on the pill, in units. Returns whether it still moves.
    fn step(&mut self, to: Option<(f32, f32)>, dt: f32) -> bool {
        let Some((x, y)) = to else {
            self.seen -= dt / FADES.as_secs_f32();
            if self.seen <= 0.0 {
                *self = Rest::default();
            }
            return self.seen > 0.0;
        };
        if self.seen <= 0.0 {
            // It comes up where it belongs.
            self.at = Spring { at: x / STEP, speed: 0.0 };
        }
        (self.seen, self.y) = (1.0, y);
        self.at.step(x / STEP, (0.36, 0.86), dt);
        self.lift.step(1.0, (0.34, 0.7), dt);
        self.flex.step(self.at.speed.abs() * STEP, (0.42, 0.9), dt);
        self.stir = stirred(self.stir, self.at.speed * STEP + self.lift.speed * 40.0, dt);
        !(self.at.rests(x / STEP) && self.lift.rests(1.0) && self.flex.speed.abs() < 20.0 && self.stir == 0.0)
    }
}
fn ramp(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// What two drops do to each other, `far` units from middle to middle, the first one `wide`: how much smaller the round one is, how far it is
/// drawn to the other, how far the edge of that gives way, and how much they flow together.
fn pull(far: f32, wide: f32) -> (f32, f32, f32, f32) {
    let half = wide / 2.0;
    // Between these two they part: the next app is a little further away.
    let (from, to) = (half + 5.0, half + 14.0);
    let drawn = 5.0 * ramp(half * 0.5, from, far) * (1.0 - ramp(from, to, far));
    // Beside each other neither is quite as large.
    let close = ramp(from, to, far) * (half + ROUND / 2.0 + APART - far).max(0.0);
    (0.34 + 0.66 * ramp(4.0, half + 2.0, far) - close * 0.35 / (ROUND / 2.0), drawn, close * 0.65, 3.0 + 17.0 * (1.0 - ramp(from, to, far)))
}
/// One of the drops as it is drawn.
struct Bead {
    r: Rect,
    corners: Corners,
    /// How much of it there is, and how much of that is seen.
    there: f32,
    seen: f32,
    magnify: f32,
    narrow: f32,
    roomy: f32,
    light: f32,
    glow: f32,
    rim: (f32, f32),
    stir: f32,
}
impl Bead {
    fn of(d: &Drop, r: Rect, seen: f32, k: f32) -> Bead {
        Bead {
            r,
            corners: rounded(r.w, r.h, d.round.at * k),
            there: d.lift.at.clamp(0.0, 1.0),
            seen,
            magnify: d.magnify(),
            narrow: d.narrow(),
            roomy: d.roomy(),
            light: d.leans(),
            glow: d.glow.at.clamp(0.0, 1.0) * d.lift.at.clamp(0.0, 1.0),
            rim: (0.0, 1.0),
            stir: d.stir,
        }
    }
    /// The clear glass, and what is in it. The calmer, the less it bends, and the nearer to the edge.
    fn numbers(&self, k: f32) -> (Numbers, Numbers) {
        let (n, room) = (self.narrow, self.roomy);
        let bend = CALM + (1.0 - CALM) * self.stir;
        let (much, far) = (bend * n * room * room, (0.45 + 0.55 * bend) * (0.4 + 0.6 * n) * room);
        let things = Material { refraction: THINGS.refraction * much, depth: THINGS.depth * far, ..THINGS };
        let mut things = things.numbers(self.r, self.corners, self.there, k, self.light);
        things[35] = self.glow;
        let clear = Material { refraction: DROP.refraction * (0.4 + 0.6 * bend), pinch: (DROP.pinch.0 * bend, DROP.pinch.1), ..DROP };
        (clear.numbers(self.r, self.corners, self.there, k, self.light), things)
    }
}

/// `px`, `py`, `w`, `h` and the radius of a pill as in `Glass`, on their way, its anchor, how much it has swollen, and its lane.
type Moves = ([Animated; 5], (f32, f32), Animated, usize);
/// What the thread is told.
#[derive(Clone)]
struct Wish {
    pills: Vec<Moves>,
    /// The open panels, by a number for each. The lane of these means nothing.
    panes: Vec<(u64, Moves)>,
    /// What the drop is to be over.
    drop: Option<Aim>,
    /// The pill with the app in use, and where on that this is, in pixels from its left upper corner.
    rest: Option<(Moves, (f32, f32))>,
    /// The same on a panel, which has a drop of its own: the number of that, and what it is to be over.
    within: Option<(u64, Aim)>,
    /// What it was over has become a panel, so it is to be gone soon.
    gone: bool,
    /// The colour of its light.
    accent: [f32; 4],
    /// The glass is white.
    light: bool,
    /// Nobody looks. What comes now is empty.
    rests: bool,
    quit: bool,
}

/// A pill, the part of the lower sheet it shows and the lane that is on, and the picture of what is on it.
struct Dressed {
    root: ContainerVisual,
    sheet: SpriteVisual,
    lane: usize,
    things: SpriteVisual,
}
/// An open panel, with a sheet of its own as large as it can get. `at`: left, top, width and height of that in the window.
struct Pane {
    id: u64,
    root: ContainerVisual,
    sheet: SpriteVisual,
    source: SpriteVisual,
    /// What of ours it lies on, and the picture of that.
    below: Vec<ContainerVisual>,
    under: Option<ContainerVisual>,
    /// The sheet of its drop, and the picture of what is on the panel.
    upper: Option<(SpriteVisual, ContainerVisual)>,
    at: Rect,
    rides: bool,
    out: Sheet,
}
/// The glass of a panel as a picture of its own, for somebody who puts it into another tree than ours.
#[derive(Clone)]
pub struct Sheet {
    /// Another one for each sheet.
    pub id: u64,
    pub chain: IDXGISwapChain1,
    /// There is something on it.
    pub drawn: Arc<AtomicBool>,
}
/// What the thread needs to draw on one.
struct Fresh {
    id: u64,
    edge: Option<Edge>,
    drawn: Arc<AtomicBool>,
    item: GraphicsCaptureItem,
    under: Option<GraphicsCaptureItem>,
    upper: Option<(GraphicsCaptureItem, IDXGISwapChain1)>,
    frosted: Option<f32>,
    rides: bool,
    chain: IDXGISwapChain1,
    at: Rect,
}
/// How glass bends and blurs, if not as a panel does. All in units of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    /// How far in it bends.
    pub depth: f32,
    /// How far from there it takes what is seen at the edge.
    pub refraction: f32,
    /// How much it is blurred where that is whole, and how far in that is. At the edge it is not.
    pub blur: f32,
    pub whole: f32,
}
/// A piece of glass that is, or was, a panel.
pub struct Panel<'a> {
    pub glass: &'a Glass,
    /// It grew out of a pill, and shows the glass of that while it is low.
    pub grown: bool,
    /// Open, and not on its way out.
    pub open: bool,
    /// What of ours it lies on, the lowest first.
    pub below: Vec<ContainerVisual>,
    /// It goes from one place to the next beside that, so its sheet is as wide as the screen.
    pub glides: bool,
    /// It is on the pointer, and its sheet goes along with it.
    pub rides: bool,
    /// There is a drop over what is pointed at on it.
    pub drops: bool,
    /// How far in it is frosted whole, in units of the interface, if that is sooner than on a panel: what is small has words near its edge.
    pub frosted: Option<f32>,
    pub edge: Option<Edge>,
    /// It is at the corner of its window and changes its size with that. Its sheet is as large as so many pixels times a whole number, so that it
    /// does not need another one all the time.
    pub room: Option<f32>,
}
pub struct Liquid {
    wish: Arc<Mutex<Wish>>,
    wake: isize,
    alive: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    pills: Vec<Dressed>,
    panes: Vec<Pane>,
    /// Those the thread has not taken over yet.
    fresh: Arc<Mutex<Vec<Hand<Fresh>>>>,
    count: u64,
    dev: ID3D11Device,
    window: (f32, f32),
    /// The lower sheet.
    glass: ICompositionSurface,
    /// The upper one.
    drop: SpriteVisual,
    /// Where the round drop rests: on which pill, and where on that.
    rest: Option<(ContainerVisual, (f32, f32))>,
    /// What is on all pills, side by side as it is on the screen.
    things: ContainerVisual,
    /// The live pictures, with their brushes.
    sources: Vec<(SpriteVisual, CompositionSurfaceBrush)>,
    hidden: ContainerVisual,
    awake: bool,
    size: (f32, f32),
    top: f32,
    scale: f32,
}

/// The small programs for the graphics card.
const PARTS: [&str; 9] = ["vs", "scene", "scene_on", "half_size", "glass", "below", "copy", "larger", "cut"];
/// One of them, translated once for all glass there will be: that takes a third of a second for all of them.
fn code(name: &str) -> Result<Arc<Vec<u8>>> {
    static CODE: [Mutex<Option<Arc<Vec<u8>>>>; PARTS.len()] = [const { Mutex::new(None) }; PARTS.len()];
    let place = PARTS.iter().position(|p| *p == name).ok_or(Error::from(E_INVALIDARG))?;
    // Whoever comes second waits for the first.
    let mut there = CODE[place].lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = &*there {
        return Ok(c.clone());
    }
    const SOURCE: &str = include_str!("liquid.hlsl");
    let (entry, to) = (format!("{name}\0"), if name == "vs" { s!("vs_5_0") } else { s!("ps_5_0") });
    let (mut made, mut wrong) = (None, None);
    let bytes = |b: &ID3DBlob| unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }.to_vec();
    let done = unsafe { D3DCompile(SOURCE.as_ptr() as _, SOURCE.len(), s!("liquid"), None, None, PCSTR(entry.as_ptr()), to, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut made, Some(&mut wrong)) };
    if let (Err(e), Some(w)) = (&done, wrong) {
        return Err(Error::new(e.code(), String::from_utf8_lossy(&bytes(&w))));
    }
    done?;
    let made = Arc::new(bytes(&made.ok_or(Error::from(E_FAIL))?));
    *there = Some(made.clone());
    Ok(made)
}
/// Have them ready before there is any glass, side by side. Returns at once.
pub fn prepare() {
    for name in PARTS {
        let _ = std::thread::Builder::new().name("liquid-code".into()).spawn(move || code(name).map(|_| ()));
    }
}

/// What a thread takes over from the one that made it.
struct Hand<T>(T);
// Everything in it may be used from any thread, one at a time; the bindings only do not say so.
unsafe impl<T> Send for Hand<T> {}
impl<T> Hand<T> {
    fn open(self) -> T {
        self.0
    }
}

/// So much of a sheet that goes along with its glass is around that, in pixels.
fn around(k: f32) -> f32 {
    (SWINGS * k).round()
}
/// Where such a sheet is.
fn along(g: &Glass, k: f32, solid: bool) -> Result<ExpressionAnimation> {
    let by = around(k);
    let at = format!("Floor(g.px - g.w * g.ax) - {by}, Floor(g.py - g.h * g.ay) - {by}");
    g.expr(&HSTRING::from(if solid { format!("Vector3({at}, 0)") } else { format!("Vector2({at})") }))
}
/// Put pictures of these into `to`, as far as they are at `at`, or where `rides` is.
fn gather(to: &ContainerVisual, all: &[ContainerVisual], at: Rect, rides: Option<(&Glass, f32)>) -> Result<()> {
    let c = to.Compositor()?;
    let kids = to.Children()?;
    kids.RemoveAll()?;
    let size = Vector2 { X: at.w, Y: at.h };
    for v in all {
        let live = c.CreateVisualSurface()?;
        live.SetSourceVisual(v)?;
        live.SetSourceOffset(Vector2 { X: at.x, Y: at.y })?;
        if let Some((g, scale)) = rides {
            live.StartAnimation(h!("SourceOffset"), &along(g, scale, false)?)?;
        }
        live.SetSourceSize(size)?;
        let s = c.CreateSpriteVisual()?;
        s.SetSize(size)?;
        s.SetBrush(&c.CreateSurfaceBrushWithSurface(&live)?)?;
        kids.InsertAtTop(&s)?;
    }
    Ok(())
}
/// Something the thread draws on, and the compositor shows.
fn sheet(dev: &ID3D11Device, c: &Compositor, w: u32, h: u32) -> Result<(IDXGISwapChain1, ICompositionSurface)> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: w,
        Height: h,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        ..Default::default()
    };
    unsafe {
        let factory: IDXGIFactory2 = dev.cast::<IDXGIDevice1>()?.GetAdapter()?.GetParent()?;
        let chain = factory.CreateSwapChainForComposition(dev, &desc, None)?;
        let surface = c.cast::<ICompositorInterop>()?.CreateCompositionSurfaceForSwapChain(&chain)?;
        Ok((chain, surface))
    }
}

impl Liquid {
    /// `root`: the tree of the window, of `size` pixels, and `bars` the part of it with the pills. `top`: the bar is at the upper edge. `white`: see `util::white`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(gfx: &Rc<Gfx>, behind: &Behind, root: &ContainerVisual, bars: &ContainerVisual, size: (f32, f32), top: bool, scale: f32, white: f32) -> Result<Liquid> {
        let c = &gfx.compositor;
        let (w, h) = (size.0, (HIGH * scale).ceil().min(size.1));
        let y = if top { 0.0 } else { size.1 - h };
        let part = Vector2 { X: w, Y: h };
        let sprite = |b: &CompositionBrush| -> Result<SpriteVisual> {
            let s = c.CreateSpriteVisual()?;
            s.SetSize(part)?;
            s.SetBrush(b)?;
            Ok(s)
        };
        // Pictures are only made of what is in the tree. Nobody sees these.
        let hidden = c.CreateContainerVisual()?;
        hidden.SetClip(&c.CreateInsetClip()?)?;
        let live = || -> Result<_> {
            let surface = c.CreateVisualSurface()?;
            surface.SetSourceOffset(Vector2 { X: 0.0, Y: y })?;
            surface.SetSourceSize(part)?;
            let b = c.CreateSurfaceBrushWithSurface(&surface)?;
            let s = sprite(&b.cast()?)?;
            hidden.Children()?.InsertAtTop(&s)?;
            Ok((surface, (s, b)))
        };
        let ((scene, one), (gathered, two)) = (live()?, live()?);
        scene.SetSourceVisual(behind.scene())?;
        let things = c.CreateContainerVisual()?;
        things.SetSize(part)?;
        hidden.Children()?.InsertAtTop(&things)?;
        gathered.SetSourceOffset(Vector2::default())?;
        gathered.SetSourceVisual(&things)?;
        let sources = vec![one, two];
        unsafe {
            let (mut dev, mut dc) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut dc))?;
            let (Some(dev), Some(dc)) = (dev, dc) else { return Err(E_FAIL.into()) };
            // Sheets for panels are made here while the thread draws.
            let _ = dev.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let one = dev.cast::<IDXGIDevice1>()?;
            one.SetMaximumFrameLatency(1)?;
            let _ = one.SetGPUThreadPriority(5);
            let ((lower, glass), (upper, over)) = (sheet(&dev, c, w as u32, h as u32 * LANES as u32)?, sheet(&dev, c, w as u32, h as u32)?);
            let drop = sprite(&c.CreateSurfaceBrushWithSurface(&over)?.cast()?)?;
            drop.SetOffset(Vector3 { X: 0.0, Y: y, Z: 0.0 })?;
            let items = [(&sources[0].0, DirectXPixelFormat::R16G16B16A16Float), (&sources[1].0, DirectXPixelFormat::B8G8R8A8UIntNormalized)];
            let items: Vec<_> = items.into_iter().map(|(v, f)| Ok((GraphicsCaptureItem::CreateFromVisual(v)?, f))).collect::<Result<_>>()?;
            let wake = CreateEventW(None, false, true, None)?;
            let wish = Arc::new(Mutex::new(Wish { pills: vec![], panes: vec![], drop: None, rest: None, within: None, gone: false, accent: [1.0; 4], light: false, rests: false, quit: false }));
            let alive = Arc::new(AtomicBool::new(true));
            let fresh = Arc::new(Mutex::new(vec![]));
            let hand = Hand((dev.clone(), dc, vec![lower, upper], items, wake));
            let (told, on, more) = (wish.clone(), alive.clone(), fresh.clone());
            let thread = std::thread::Builder::new().name("liquid".into()).spawn(move || {
                let (dev, dc, chains, items, wake) = hand.open();
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
                let made = Drawer::new(dev, dc, chains, (w, h), y, scale, white).and_then(|d| run(d, &items, wake, &told, &more));
                if let Err(e) = made {
                    if std::env::var_os("SMOOTH_TEST").is_some() {
                        eprintln!("liquid: {e}");
                    }
                }
                on.store(false, Relaxed);
            });
            let thread = thread.map_err(|_| Error::from(E_FAIL))?;
            root.Children()?.InsertAtBottom(&hidden)?;
            root.Children()?.InsertAbove(&drop, bars)?;
            Ok(Liquid {
                wish,
                wake: wake.0 as isize,
                alive,
                thread: Some(thread),
                pills: vec![],
                panes: vec![],
                fresh,
                count: 0,
                dev,
                window: size,
                glass,
                drop,
                rest: None,
                things,
                sources,
                hidden,
                awake: true,
                size: (w, h),
                top: y,
                scale,
            })
        }
    }
    /// It gave up, because the graphics card went away.
    pub fn dead(&self) -> bool {
        !self.alive.load(Relaxed)
    }
    fn tell(&self, f: impl FnOnce(&mut Wish)) {
        if let Ok(mut w) = self.wish.lock() {
            f(&mut w);
        }
        unsafe {
            let _ = SetEvent(HANDLE(self.wake as _));
        }
    }
    /// These are the pills now, and this is how they move. With each: whether the drop may show it, and whether its glass is still to be drawn. One that
    /// is out of sight keeps its place on the bar here, and another may have come out right there.
    pub fn follow(&mut self, all: &[(&Glass, bool, bool)]) -> Result<()> {
        let pills: Vec<&Glass> = all.iter().map(|p| p.0).collect();
        let things = self.things.Children()?;
        self.pills.retain(|p| {
            let there = pills.iter().any(|g| g.root == p.root);
            if !there {
                let _ = p.root.Children().and_then(|k| k.Remove(&p.sheet));
                let _ = things.Remove(&p.things);
            }
            there
        });
        let k = self.scale;
        let lane = |all: &[Dressed], g: Option<&&Glass>| g.and_then(|g| all.iter().find(|p| p.root == g.root)).map(|p| p.lane);
        for (i, g) in pills.iter().enumerate() {
            if lane(&self.pills, Some(g)).is_none() {
                let beside = [i.checked_sub(1).and_then(|i| lane(&self.pills, pills.get(i))), lane(&self.pills, pills.get(i + 1))];
                let free = (0..LANES).find(|l| !beside.contains(&Some(*l))).unwrap_or(0);
                let (sheet, seen) = (self.sheet(g, free)?, self.seen(g)?);
                g.lay(&sheet)?;
                things.InsertAtTop(&seen)?;
                self.pills.push(Dressed { root: g.root.clone(), sheet, lane: free, things: seen });
            }
            g.bare(Some((PANEL.0 * k, PANEL.1 * k)))?;
            if let Some(p) = self.pills.iter().find(|p| p.root == g.root) {
                p.things.SetIsVisible(all[i].1)?;
            }
        }
        let moves = all.iter().filter(|p| p.2).map(|(g, ..)| (g.moves(), lane(&self.pills, Some(g)).unwrap_or(0))).map(|((shape, anchor, swell), lane)| (shape, anchor, swell, lane)).collect();
        let rest = self.rest.as_ref().and_then(|(root, at)| Some((Self::carries(all.iter().map(|p| p.0).find(|g| g.root == *root)?), *at)));
        self.tell(|w| (w.pills, w.rest) = (moves, rest));
        Ok(())
    }
    fn carries(g: &Glass) -> Moves {
        let (shape, anchor, swell) = g.moves();
        (shape, anchor, swell, 0)
    }
    /// The app in use is there on this pill, in pixels from its left upper corner.
    pub fn rest_on(&mut self, to: Option<(&Glass, (f32, f32))>) {
        let now = to.map(|(g, at)| (g.root.clone(), at));
        if self.rest != now {
            self.rest = now;
            self.tell(|w| w.rest = to.map(|(g, at)| (Self::carries(g), at)));
        }
    }
    /// Whether there is any panel.
    pub fn has_panes(&self) -> bool {
        !self.panes.is_empty()
    }
    /// These are the panels now. Each gets a sheet while it is open, and keeps it until it has come to rest as a pill, or is gone.
    pub fn panels(&mut self, behind: &Behind, all: &[Panel]) -> Result<()> {
        let k = self.scale;
        let now = Instant::now();
        let high = |r: Rect| r.h > PANEL.1 * k;
        let fits = |r: Rect, at: Rect| r.x >= at.x - 1.0 && r.y >= at.y - 1.0 && r.right() <= at.right() + 1.0 && r.bottom() <= at.bottom() + 1.0;
        // Another size than it was made for: that needs another sheet.
        let stays = |p: &Pane| {
            all.iter().find(|a| a.glass.root == p.root).is_some_and(|a| {
                if p.rides {
                    let r = a.glass.target().rect;
                    return !a.open || (r.w - p.at.w + 2.0 * around(k)).abs() < 1.5 && (r.h - p.at.h + 2.0 * around(k)).abs() < 1.5;
                }
                if a.open && (!a.grown || high(a.glass.target().rect)) {
                    fits(a.glass.target().rect, p.at)
                } else {
                    !a.grown || !a.glass.settled(now)
                }
            })
        };
        let (stay, go): (Vec<Pane>, Vec<Pane>) = std::mem::take(&mut self.panes).into_iter().partition(stays);
        self.panes = stay;
        for p in &go {
            let _ = p.sheet.Parent().and_then(|v| v.Children()?.Remove(&p.sheet));
            let _ = self.hidden.Children().and_then(|k| k.Remove(&p.source));
            if let Some(u) = &p.under {
                let _ = self.hidden.Children().and_then(|k| k.Remove(u));
            }
            if let Some((v, seen)) = &p.upper {
                let _ = p.root.Children().and_then(|k| k.Remove(v));
                let _ = self.hidden.Children().and_then(|k| k.Remove(seen));
            }
        }
        for a in all.iter().filter(|a| a.open) {
            let r = a.glass.target().rect;
            if let Some(p) = self.panes.iter_mut().find(|p| p.root == a.glass.root) {
                if p.below != a.below {
                    if let Some(u) = &p.under {
                        gather(u, &a.below, p.at, p.rides.then_some((a.glass, k)))?;
                        p.below = a.below.clone();
                    }
                }
                continue;
            }
            if a.grown && !high(r) {
                continue;
            }
            let by = SWINGS * k;
            let (l, t) = ((r.x - by).max(0.0).floor(), (r.y - by).max(0.0).floor());
            let mut at = rect(l, t, (r.right() + by).min(self.window.0).ceil() - l, (r.bottom() + by).min(self.window.1).ceil() - t);
            if let Some(step) = a.room {
                let up = |v: f32, most: f32| ((v / step).ceil() * step).min(most);
                at = rect(0.0, 0.0, up(r.right(), self.window.0), up(r.bottom(), self.window.1));
            }
            if a.glides {
                (at.x, at.w) = (0.0, self.window.0);
            }
            if a.rides {
                at = rect(0.0, 0.0, (r.w + 2.0 * around(k)).ceil(), (r.h + 2.0 * around(k)).ceil());
            }
            if at.w >= 1.0 && at.h >= 1.0 {
                let pane = self.pane(behind, a, at)?;
                self.panes.push(pane);
            }
        }
        let moves: Vec<_> =
            self.panes.iter().filter_map(|p| Some((p.id, all.iter().find(|a| a.glass.root == p.root)?.glass.moves()))).map(|(id, (shape, anchor, swell))| (id, (shape, anchor, swell, 0))).collect();
        if !go.is_empty() || !moves.is_empty() {
            self.tell(|w| w.panes = moves);
        }
        Ok(())
    }
    /// The sheet of this panel, if it has one.
    pub fn sheet_of(&self, g: &Glass) -> Option<Sheet> {
        self.panes.iter().find(|p| p.root == g.root).map(|p| p.out.clone())
    }
    fn pane(&mut self, behind: &Behind, a: &Panel, at: Rect) -> Result<Pane> {
        let c = a.glass.root.Compositor()?;
        let (size, k) = (Vector2 { X: at.w, Y: at.h }, self.scale);
        let live = c.CreateVisualSurface()?;
        live.SetSourceVisual(behind.scene())?;
        live.SetSourceOffset(Vector2 { X: at.x, Y: at.y })?;
        if a.rides {
            live.StartAnimation(h!("SourceOffset"), &along(a.glass, k, false)?)?;
        }
        live.SetSourceSize(size)?;
        let source = c.CreateSpriteVisual()?;
        source.SetSize(size)?;
        source.SetBrush(&c.CreateSurfaceBrushWithSurface(&live)?)?;
        self.hidden.Children()?.InsertAtTop(&source)?;
        let under = if a.below.is_empty() {
            None
        } else {
            let u = c.CreateContainerVisual()?;
            u.SetSize(size)?;
            gather(&u, &a.below, at, a.rides.then_some((a.glass, k)))?;
            self.hidden.Children()?.InsertAtTop(&u)?;
            Some(u)
        };
        let (chain, surface) = sheet(&self.dev, &c, at.w as u32, at.h as u32)?;
        let sheet = c.CreateSpriteVisual()?;
        sheet.SetSize(size)?;
        sheet.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
        sheet.SetBrush(&c.CreateSurfaceBrushWithSurface(&surface)?)?;
        if a.rides {
            sheet.StartAnimation(h!("Offset"), &along(a.glass, k, true)?)?;
        }
        if a.grown {
            let (from, to) = (PANEL.0 * k, PANEL.1 * k);
            sheet.StartAnimation(h!("Opacity"), &a.glass.expr(&HSTRING::from(format!("Clamp((g.h - {from}) / {}, 0, 1)", to - from)))?)?;
        }
        a.glass.line(&sheet)?;
        let (upper, drawn) = if a.drops {
            let seen = c.CreateContainerVisual()?;
            seen.SetSize(size)?;
            gather(&seen, &[a.glass.content.clone(), a.glass.above.clone()], at, None)?;
            self.hidden.Children()?.InsertAtTop(&seen)?;
            let (chain, surface) = self::sheet(&self.dev, &c, at.w as u32, at.h as u32)?;
            let v = c.CreateSpriteVisual()?;
            v.SetSize(size)?;
            v.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
            v.SetBrush(&c.CreateSurfaceBrushWithSurface(&surface)?)?;
            a.glass.root.Children()?.InsertAtTop(&v)?;
            let item = GraphicsCaptureItem::CreateFromVisual(&seen)?;
            (Some((v, seen)), Some((item, chain)))
        } else {
            (None, None)
        };
        self.count += 1;
        let out = Sheet { id: self.count, chain: chain.clone(), drawn: Default::default() };
        if let Ok(mut f) = self.fresh.lock() {
            let under = under.as_ref().map(GraphicsCaptureItem::CreateFromVisual).transpose()?;
            f.push(Hand(Fresh {
                id: self.count,
                edge: a.edge,
                drawn: out.drawn.clone(),
                item: GraphicsCaptureItem::CreateFromVisual(&source)?,
                under,
                upper: drawn,
                frosted: a.frosted,
                rides: a.rides,
                chain,
                at,
            }));
        }
        Ok(Pane { id: self.count, root: a.glass.root.clone(), sheet, source, below: a.below.clone(), under, upper, at, rides: a.rides, out })
    }
    /// A picture of what is on this pill, where it is on the strip.
    fn seen(&self, g: &Glass) -> Result<SpriteVisual> {
        let c = g.root.Compositor()?;
        let (surface, v) = (c.CreateVisualSurface()?, c.CreateSpriteVisual()?);
        surface.SetSourceVisual(g.things())?;
        // Whole pixels, or it would be blurred.
        let (by, h) = ((AROUND * self.scale).round(), self.size.1);
        let left = format!("Floor(g.px - g.w * g.ax) - {by}");
        let size = g.expr(&HSTRING::from(format!("Vector2(Ceil(g.w) + {}, {h})", by * 2.0)))?;
        surface.StartAnimation(h!("SourceOffset"), &g.expr(&HSTRING::from(format!("Vector2({left}, {})", self.top)))?)?;
        surface.StartAnimation(h!("SourceSize"), &size)?;
        v.StartAnimation(h!("Offset"), &g.expr(&HSTRING::from(format!("Vector3({left}, 0, 0)")))?)?;
        v.StartAnimation(h!("Size"), &size)?;
        v.SetBrush(&top_left(c.CreateSurfaceBrushWithSurface(&surface)?)?)?;
        Ok(v)
    }
    /// The part of the lower sheet with this pill, as long as it is one.
    fn sheet(&self, g: &Glass, lane: usize) -> Result<SpriteVisual> {
        let c = g.root.Compositor()?;
        let v = c.CreateSpriteVisual()?;
        v.SetSize(Vector2 { X: self.size.0, Y: self.size.1 })?;
        v.SetOffset(Vector3 { X: 0.0, Y: self.top, Z: 0.0 })?;
        let b = top_left(c.CreateSurfaceBrushWithSurface(&self.glass)?)?;
        b.SetOffset(Vector2 { X: 0.0, Y: -(lane as f32 * self.size.1) })?;
        v.SetBrush(&b)?;
        let clip = c.CreateInsetClip()?;
        let (by, top, w, h) = (AROUND * self.scale, self.top, self.size.0, self.size.1);
        for (side, e) in [
            (h!("LeftInset"), format!("g.px - g.w * g.ax - {by}")),
            (h!("TopInset"), format!("g.py - g.h * g.ay - {top} - {by}")),
            (h!("RightInset"), format!("{w} - (g.px - g.w * g.ax + g.w) - {by}")),
            (h!("BottomInset"), format!("{h} - (g.py - g.h * g.ay + g.h - {top}) - {by}")),
        ] {
            clip.StartAnimation(side, &g.expr(&HSTRING::from(format!("Max({e}, 0)")))?)?;
        }
        v.SetClip(&clip)?;
        let (from, to) = (PANEL.0 * self.scale, PANEL.1 * self.scale);
        v.StartAnimation(h!("Opacity"), &g.expr(&HSTRING::from(format!("1 - Clamp((g.h - {from}) / {}, 0, 1)", to - from)))?)?;
        Ok(v)
    }
    /// Over what the drop is.
    pub fn drop_to(&self, to: Option<Aim>) {
        if self.wish.lock().is_ok_and(|w| w.drop == to) {
            return;
        }
        self.tell(|w| (w.drop, w.gone) = (to, w.gone && to.is_none()));
    }
    /// What the drop of a panel is to be over, if that has one.
    pub fn drop_within(&self, to: Option<(&Glass, Aim)>) {
        let to = to.and_then(|(g, a)| Some((self.panes.iter().find(|p| p.root == g.root)?.id, a)));
        if self.wish.lock().is_ok_and(|w| w.within != to) {
            self.tell(|w| w.within = to);
        }
    }
    /// What it was over opens into a panel: it fades where it is, at once. It does not wait or draw in, or it would lie over the panel.
    pub fn drop_off(&self) {
        if self.wish.lock().is_ok_and(|w| w.drop.is_none() && w.gone) {
            return;
        }
        self.tell(|w| (w.drop, w.gone) = (None, true));
    }
    /// The colour of its light, and whether the glass is white.
    pub fn dress(&self, c: smooth_shapes::color::Color, light: bool) {
        self.tell(|w| (w.accent, w.light) = ([c.r, c.g, c.b, 1.0], light));
    }
    /// Nobody sees the bar: then it takes no pictures of anything.
    pub fn wake(&mut self, on: bool) {
        if std::mem::replace(&mut self.awake, on) != on {
            // The last picture stays: the bar comes back with that, until there is a new one.
            self.tell(|w| w.rests = !on);
            for (v, b) in &self.sources {
                let _ = if on { v.SetBrush(b) } else { v.SetBrush(None) };
            }
        }
    }
}
impl std::ops::Drop for Liquid {
    fn drop(&mut self) {
        self.tell(|w| w.quit = true);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe {
            let _ = CloseHandle(HANDLE(self.wake as _));
        }
        for v in self.pills.iter().map(|p| &p.sheet).chain(self.panes.iter().map(|p| &p.sheet)).chain([&self.drop]) {
            let _ = v.Parent().and_then(|p| p.Children()?.Remove(v));
        }
        let _ = self.hidden.Parent().and_then(|p| p.Children()?.Remove(&self.hidden));
    }
}

/// One of the live pictures, as it comes.
struct Live {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    event: HANDLE,
}
impl Live {
    fn new(dev: &ID3D11Device, item: &GraphicsCaptureItem, format: DirectXPixelFormat) -> Result<Live> {
        unsafe {
            let d: windows::Graphics::DirectX::Direct3D11::IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dev.cast::<IDXGIDevice>()?)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d, format, 2, item.Size()?)?;
            let event = CreateEventW(None, false, false, None)?;
            let e = event.0 as isize;
            pool.FrameArrived(&TypedEventHandler::new(move |_, _| SetEvent(HANDLE(e as _))))?;
            let session = pool.CreateCaptureSession(item)?;
            // Otherwise it comes sixty times a second at most.
            let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 10_000 });
            session.StartCapture()?;
            Ok(Live { pool, session, event })
        }
    }
    fn skip(&self) {
        while let Ok(f) = self.pool.TryGetNextFrame() {
            let _ = f.Close();
        }
    }
    /// Put the newest one there. Whether there was any.
    fn take(&self, dc: &ID3D11DeviceContext, to: &ID3D11Texture2D) -> Result<bool> {
        let mut last = None;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            if let Some(old) = last.replace(f) {
                old.Close()?;
            }
        }
        let Some(f) = last else { return Ok(false) };
        unsafe {
            let t: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            dc.CopyResource(to, &t);
        }
        f.Close()?;
        Ok(true)
    }
}
impl std::ops::Drop for Live {
    fn drop(&mut self) {
        let _ = (self.session.Close(), self.pool.Close());
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}

/// The compositor sets out this much later than it was told to, and what is drawn here must not be ahead of the text on it. Measured: with
/// this the two are at most three pixels apart at full speed, without it nineteen.
const LATE: Duration = Duration::from_millis(11);
/// How long the pointer may be between two things.
const GAP: Duration = Duration::from_millis(130);
/// How long the drop takes to fade when a panel opens under it.
const FADES: Duration = Duration::from_millis(70);

fn run(mut d: Drawer, items: &[(GraphicsCaptureItem, DirectXPixelFormat)], wake: HANDLE, told: &Mutex<Wish>, more: &Mutex<Vec<Hand<Fresh>>>) -> Result<()> {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let lives: Vec<Live> = items.iter().map(|(i, f)| Live::new(&d.dev, i, *f)).collect::<Result<_>>()?;
    let mut panes: Vec<Board> = vec![];
    let mut drop = Drop::default();
    let mut rest = Rest::default();
    let mut over: Option<(Aim, Instant)> = None;
    let (mut moves, mut last, mut was, mut rode) = (true, Instant::now(), vec![], (0.0, 0.0));
    loop {
        // With something under way, every picture of the screen counts. Otherwise there is nothing to do until there is news.
        let events: Vec<HANDLE> = [wake, lives[0].event, lives[1].event]
            .into_iter()
            .chain(panes.iter().map(|p| p.live.event))
            .chain(panes.iter().filter_map(|p| Some(p.under.as_ref()?.0.event)))
            .chain(panes.iter().filter_map(|p| Some(p.upper.as_ref()?.live.as_ref()?.event)))
            .collect();
        unsafe {
            if moves {
                DCompositionWaitForCompositorClock(Some(&events), 100);
            } else {
                WaitForMultipleObjects(&events, false, INFINITE);
            }
        }
        let Ok(wish) = told.lock().map(|w| w.clone()) else { return Ok(()) };
        if wish.quit {
            return Ok(());
        }
        if wish.rests {
            lives.iter().for_each(Live::skip);
            d.drop(&d.upper, Some(&d.scene_view), &d.behind, d.frame, &[])?;
            (drop, rest, moves) = (Drop::default(), Rest::default(), false);
            d.changed = true;
            continue;
        }
        for f in more.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default() {
            panes.push(Board::new(&d.dev, f.open())?);
        }
        panes.retain(|p| wish.panes.iter().any(|w| w.0 == p.id));
        let behind = lives[0].take(&d.dc, &d.scene)?;
        let things = lives[1].take(&d.dc, &d.upper.things)?;
        let now = Instant::now();
        let dt = now.duration_since(last);
        if moves && dt < Duration::from_millis(2) {
            // Several pieces of news for one picture.
            d.stale |= behind;
            d.changed |= things;
            continue;
        }
        // After a rest, time begins now.
        let dt = if moves { dt.as_secs_f32().min(0.034) } else { 1.0 / 165.0 };
        last = now;
        let then = now.checked_sub(LATE).unwrap_or(now);
        let (top, k) = (d.top, d.scale);
        d.frame.accent = wish.accent;
        if std::mem::replace(&mut d.light, wish.light) != wish.light {
            (d.stale, d.changed) = (true, true);
            panes.iter_mut().for_each(|p| p.was = Default::default());
        }
        // The drop does not let go at once, so the pill under it waits as long before it gets smaller.
        let when = |swell: &Animated| if swell.target() > 0.0 { then } else { then.checked_sub(GAP).unwrap_or(then) };
        let place = |(shape, anchor, swell, lane): &Moves| {
            let [px, py, w, h, _] = shape.map(|a| a.value(then));
            // A panel is not swollen, so that is over before the one passes into the other.
            let by = swell.value(when(swell)) * ((PANEL.0 + 4.0 - h / k) / 6.0).clamp(0.0, 1.0);
            (rect(px - w * anchor.0, py - h * anchor.1 - top, w, h).inset(-by, -by), *lane)
        };
        let pills: Vec<(Rect, usize)> = wish.pills.iter().map(place).collect();
        let rides = wish.rest.as_ref().map(|(m, at)| {
            let r = place(m).0;
            ((r.x, r.y), (at.0 / k, at.1 / k))
        });
        let sails = wish.pills.iter().chain(wish.panes.iter().map(|p| &p.1)).any(|p| p.0.iter().any(|a| !a.settled(then)) || !p.2.settled(when(&p.2)));
        let mut within = false;
        for p in &mut panes {
            let Some((_, m)) = wish.panes.iter().find(|w| w.0 == p.id) else { continue };
            let r = place(m).0.offset(-p.at.x, top - p.at.y);
            let r = if p.rides { rect(around(k), around(k), r.w, r.h) } else { r };
            let round = m.0[4].value(then);
            let mut fresh = p.live.take(&d.dc, &p.scene)?;
            if let Some((live, pic, _)) = &p.under {
                fresh |= live.take(&d.dc, pic)?;
            }
            let fresh = fresh || p.was != (r, round);
            if fresh {
                d.pane(p, r, round)?;
                p.was = (r, round);
                p.drawn.store(true, Relaxed);
            }
            let Some(u) = &mut p.upper else { continue };
            let things = match &u.live {
                Some(l) => l.take(&d.dc, &u.things)?,
                None => false,
            };
            let want = wish.within.filter(|w| w.0 == p.id).map(|w| w.1);
            let aim = hold(&mut u.over, want, now);
            let glides = u.drop.step(aim.map(|a| a.seen(p.at.x, p.at.y, k)), dt) | (aim.is_some() && want.is_none());
            if fresh || things || glides || u.moves {
                d.drop_on(p)?;
            }
            if let Some(u) = &mut p.upper {
                u.moves = glides;
            }
            within |= glides;
        }
        // Between two things next to each other is a gap, where the pointer is on neither. The drop does not let go for that.
        if wish.drop.is_none() && wish.gone && over.is_some_and(|(_, at)| now.duration_since(at) >= FADES) {
            // Unseen after that, so it may as well not be there any more.
            (drop, over) = (Drop::default(), None);
        }
        let aim = hold(&mut over, wish.drop, now);
        let waits = aim.is_some() && wish.drop.is_none();
        let glides = drop.step(aim.map(|a| a.seen(0.0, d.top, k)), dt) | waits | rest.step(rides.map(|r| r.1), dt);
        // It goes along with its pill, so only its way on that is on a spring.
        let from = rides.map_or(rode, |r| r.0);
        rode = from;
        let gone = match over {
            Some((_, at)) if wish.drop.is_none() && wish.gone => 1.0 - now.duration_since(at).as_secs_f32() / FADES.as_secs_f32(),
            _ => 1.0,
        };
        let fresh = behind | std::mem::take(&mut d.stale) | (was != pills);
        let things = things | std::mem::take(&mut d.changed);
        if fresh {
            d.pills(&pills)?;
        }
        if fresh || things || glides || moves {
            let (beads, meld) = beads(&drop, gone.clamp(0.0, 1.0), &rest, from, k);
            d.drop(&d.upper, Some(&d.scene_view), &d.behind, Frame { meld, ..d.frame }, &beads)?;
        }
        was = pills;
        moves = sails || glides || within;
    }
}
/// The drops there are now, and how much they flow together. `from`: the left upper corner of the pill with the app in use.
fn beads(drop: &Drop, seen: f32, rest: &Rest, from: (f32, f32), k: f32) -> (Vec<Bead>, f32) {
    let mut all = vec![];
    let mut r = drop.place(k);
    let there = drop.lift.at > 0.01 && seen > 0.0;
    let mut meld = 0.0;
    let mut second = None;
    let mut stir = rest.stir;
    if rest.seen > 0.0 {
        let (x, y) = (from.0 / k + rest.at.at * STEP, from.1 / k + rest.y);
        let up = rest.lift.at.clamp(0.0, 1.15);
        let (mut size, mut mid) = (0.5 + 0.5 * up, x);
        let (cx, wide) = (r.cx() / k, r.w / k);
        if there && (r.cy() / k - y).abs() < 20.0 {
            let far = (cx - x).abs();
            let (less, drawn, yields, k2) = pull(far, wide);
            let on = drop.lift.at.clamp(0.0, 1.0) * seen;
            let to = (cx - x).signum();
            size *= 1.0 + (less - 1.0) * on;
            mid += drawn * to * on;
            // The edge towards it gives way, and the other one half as much, or what is in it would stand to one side.
            let by = yields * on * k;
            r = rect(r.x + if to > 0.0 { by } else { by / 2.0 }, r.y, r.w - by * 1.5, r.h);
            meld = k2 * k;
            // While they flow together both are stirred up.
            stir = stir.max(drop.stir * on * (1.0 - ramp(wide, wide + 20.0, far)));
        } else if there {
            meld = 3.0 * k;
        }
        let stretch = 0.16 * (rest.flex.speed / 2300.0).tanh();
        let (w, h) = (ROUND * size * (1.0 + stretch), ROUND * size / (1.0 + stretch));
        let q = rect((mid - w / 2.0) * k, (y - h / 2.0) * k, w * k, h * k);
        second = Some(Bead {
            r: q,
            corners: ([q.w / 2.0, q.h / 2.0], 2.0),
            there: up.min(1.0),
            seen: rest.seen.clamp(0.0, 1.0),
            magnify: 1.0,
            narrow: 1.0,
            roomy: 0.62,
            light: 0.0,
            glow: LIGHT * up.min(1.0),
            rim: RIM,
            stir,
        });
    }
    if there {
        all.push(Bead::of(drop, r, seen, k));
    }
    all.extend(second);
    (all, meld)
}
/// What the drop is to be over now. Between two things it does not let go at once.
fn hold(over: &mut Option<(Aim, Instant)>, want: Option<Aim>, now: Instant) -> Option<Aim> {
    if let Some(a) = want {
        *over = Some((a, now));
        return want;
    }
    over.filter(|(_, at)| now.duration_since(*at) < GAP).map(|o| o.0)
}

/// The sheet above what is on the glass, with the drop, and what is needed to draw that.
struct Upper {
    chain: IDXGISwapChain1,
    /// What is on the glass, and the glass itself without that.
    things: ID3D11Texture2D,
    things_view: ID3D11ShaderResourceView,
    glass: ID3D11Texture2D,
    glass_view: (ID3D11ShaderResourceView, ID3D11RenderTargetView),
    below: Pyramid,
    inside: Pyramid,
    /// There is a drop on the sheet.
    dropped: Cell<bool>,
    /// For a panel only: the bar has these elsewhere.
    live: Option<Live>,
    drop: Drop,
    over: Option<(Aim, Instant)>,
    moves: bool,
}
impl Upper {
    /// `lanes`: how many strips below each other the glass is on.
    fn new(dev: &ID3D11Device, chain: IDXGISwapChain1, (w, h): (u32, u32), lanes: u32, live: Option<Live>) -> Result<Upper> {
        let things = texture(dev, (w, h), DXGI_FORMAT_B8G8R8A8_UNORM, 1, false)?;
        let glass = texture(dev, (w, h * lanes), DXGI_FORMAT_B8G8R8A8_UNORM, 1, true)?;
        Ok(Upper {
            chain,
            things_view: view(dev, &things, None)?,
            things,
            glass_view: (view(dev, &glass, None)?, target(dev, &glass, 0)?),
            glass,
            below: pyramid(dev, (w, h), 4)?,
            inside: pyramid(dev, (w, h), 4)?,
            dropped: Cell::new(true),
            live,
            drop: Drop::default(),
            over: None,
            moves: false,
        })
    }
}
/// The sheet of a panel, and what is needed to draw on it.
struct Board {
    id: u64,
    edge: Option<Edge>,
    drawn: Arc<AtomicBool>,
    live: Live,
    chain: IDXGISwapChain1,
    at: Rect,
    scene: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    behind: Pyramid,
    /// What of ours it lies on.
    under: Option<(Live, ID3D11Texture2D, ID3D11ShaderResourceView)>,
    upper: Option<Upper>,
    frosted: Option<f32>,
    rides: bool,
    /// As it was drawn last.
    was: (Rect, f32),
}
impl Board {
    fn new(dev: &ID3D11Device, f: Fresh) -> Result<Board> {
        let size = (f.at.w as u32, f.at.h as u32);
        let scene = texture(dev, size, DXGI_FORMAT_R16G16B16A16_FLOAT, 1, false)?;
        let under = match &f.under {
            Some(item) => {
                let t = texture(dev, size, DXGI_FORMAT_B8G8R8A8_UNORM, 1, false)?;
                Some((Live::new(dev, item, DirectXPixelFormat::B8G8R8A8UIntNormalized)?, t.clone(), view(dev, &t, None)?))
            }
            None => None,
        };
        let upper = match f.upper {
            Some((item, chain)) => Some(Upper::new(dev, chain, size, 1, Some(Live::new(dev, &item, DirectXPixelFormat::B8G8R8A8UIntNormalized)?))?),
            None => None,
        };
        Ok(Board {
            upper,
            frosted: f.frosted,
            rides: f.rides,
            under,
            id: f.id,
            edge: f.edge,
            drawn: f.drawn,
            live: Live::new(dev, &f.item, DirectXPixelFormat::R16G16B16A16Float)?,
            chain: f.chain,
            at: f.at,
            view: view(dev, &scene, None)?,
            scene,
            behind: pyramid(dev, size, SOFT)?,
            was: Default::default(),
        })
    }
}
fn texture(dev: &ID3D11Device, (w, h): (u32, u32), format: DXGI_FORMAT, levels: u32, target: bool) -> Result<ID3D11Texture2D> {
    let bind = D3D11_BIND_SHADER_RESOURCE.0 | if target { D3D11_BIND_RENDER_TARGET.0 } else { 0 };
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: levels,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: bind as u32,
        ..Default::default()
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t))? };
    t.ok_or(E_FAIL.into())
}
/// To look at: all of it, or one level.
fn view(dev: &ID3D11Device, t: &ID3D11Texture2D, level: Option<u32>) -> Result<ID3D11ShaderResourceView> {
    let mut de = D3D11_TEXTURE2D_DESC::default();
    let mut v = None;
    unsafe {
        t.GetDesc(&mut de);
        let of = D3D11_TEX2D_SRV { MostDetailedMip: level.unwrap_or(0), MipLevels: if level.is_some() { 1 } else { de.MipLevels } };
        let desc = D3D11_SHADER_RESOURCE_VIEW_DESC { Format: de.Format, ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D, Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: of } };
        dev.CreateShaderResourceView(t, Some(&desc), Some(&mut v))?;
    }
    v.ok_or(E_FAIL.into())
}
/// To draw on.
fn target(dev: &ID3D11Device, t: &ID3D11Texture2D, level: u32) -> Result<ID3D11RenderTargetView> {
    let mut de = D3D11_TEXTURE2D_DESC::default();
    let mut v = None;
    unsafe {
        t.GetDesc(&mut de);
        let desc = D3D11_RENDER_TARGET_VIEW_DESC {
            Format: de.Format,
            ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_RTV { MipSlice: level } },
        };
        dev.CreateRenderTargetView(t, Some(&desc), Some(&mut v))?;
    }
    v.ok_or(E_FAIL.into())
}
fn pyramid(dev: &ID3D11Device, size: (u32, u32), levels: u32) -> Result<Pyramid> {
    // Something small cannot be halved as often.
    let levels = levels.min(u32::BITS - size.0.max(size.1).leading_zeros()).max(1);
    let t = texture(dev, size, DXGI_FORMAT_R10G10B10A2_UNORM, levels, true)?;
    Ok(Pyramid { all: view(dev, &t, None)?, levels: (0..levels).map(|l| Ok((view(dev, &t, Some(l))?, target(dev, &t, l)?))).collect::<Result<_>>()? })
}

/// A picture with its blurred copies.
struct Pyramid {
    all: ID3D11ShaderResourceView,
    levels: Vec<(ID3D11ShaderResourceView, ID3D11RenderTargetView)>,
}
/// Left, top, right, bottom.
type Part = (i32, i32, i32, i32);

struct Drawer {
    dev: ID3D11Device,
    dc: ID3D11DeviceContext,
    chains: Vec<IDXGISwapChain1>,
    size: (f32, f32),
    top: f32,
    scale: f32,
    frame: Frame,
    /// The live pictures as they came last, and whether they are newer than what is shown.
    scene: ID3D11Texture2D,
    scene_view: ID3D11ShaderResourceView,
    stale: bool,
    changed: bool,
    behind: Pyramid,
    upper: Upper,
    buffers: [ID3D11Buffer; 3],
    over: ID3D11BlendState,
    shaders: Shaders,
    /// The glass is white.
    light: bool,
}
struct Shaders {
    scene: ID3D11PixelShader,
    scene_on: ID3D11PixelShader,
    half: ID3D11PixelShader,
    glass: ID3D11PixelShader,
    below: ID3D11PixelShader,
    copy: ID3D11PixelShader,
    larger: ID3D11PixelShader,
    cut: ID3D11PixelShader,
}

impl Drawer {
    fn new(dev: ID3D11Device, dc: ID3D11DeviceContext, mut chains: Vec<IDXGISwapChain1>, size: (f32, f32), top: f32, scale: f32, white: f32) -> Result<Drawer> {
        let (w, h) = (size.0 as u32, size.1 as u32);
        let buffer = |bytes: usize| -> Result<ID3D11Buffer> {
            let mut b = None;
            unsafe { dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: bytes as u32, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut b))? };
            b.ok_or(E_FAIL.into())
        };
        let pixel = |name: &str| -> Result<ID3D11PixelShader> {
            let mut p = None;
            unsafe { dev.CreatePixelShader(&code(name)?, None, Some(&mut p))? };
            p.ok_or(E_FAIL.into())
        };
        let shaders = Shaders {
            scene: pixel("scene")?,
            scene_on: pixel("scene_on")?,
            half: pixel("half_size")?,
            glass: pixel("glass")?,
            below: pixel("below")?,
            copy: pixel("copy")?,
            larger: pixel("larger")?,
            cut: pixel("cut")?,
        };
        let scene = texture(&dev, (w, h), DXGI_FORMAT_R16G16B16A16_FLOAT, 1, false)?;
        let frame = Frame {
            size: [w as f32, h as f32],
            ppp: scale,
            white: white.max(0.1),
            light: [-0.447, -0.894],
            magnify: 1.0,
            lane_high: h as f32,
            lanes: LANES as f32,
            seen: 1.0,
            rest_seen: 1.0,
            rest_magnify: 1.0,
            rims: [0.0, 1.0, 0.0, 1.0],
            ..Default::default()
        };
        let mut over = None;
        unsafe {
            // Nothing of this ever changes, as nobody else draws here.
            let mut v = None;
            dev.CreateVertexShader(&code("vs")?, None, Some(&mut v))?;
            dc.VSSetShader(v.as_ref(), None);
            dc.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            let mut s = None;
            let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
            dev.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: clamp,
                    AddressV: clamp,
                    AddressW: clamp,
                    MaxLOD: f32::MAX,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                },
                Some(&mut s),
            )?;
            dc.PSSetSamplers(0, Some(&[s]));
            let mut r = None;
            dev.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, ScissorEnable: true.into(), DepthClipEnable: true.into(), ..Default::default() },
                Some(&mut r),
            )?;
            dc.RSSetState(r.as_ref());
            let one = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            dev.CreateBlendState(&D3D11_BLEND_DESC { RenderTarget: [one; 8], ..Default::default() }, Some(&mut over))?;
        }
        let buffers = [buffer(size_of::<Frame>())?, buffer(size_of::<Numbers>())?, buffer(size_of::<Numbers>())?];
        unsafe { dc.PSSetConstantBuffers(0, Some(&buffers.clone().map(Some))) };
        Ok(Drawer {
            scene_view: view(&dev, &scene, None)?,
            behind: pyramid(&dev, (w, h), LEVELS)?,
            upper: Upper::new(&dev, chains.pop().ok_or(Error::from(E_FAIL))?, (w, h), LANES as u32, None)?,
            over: over.ok_or(Error::from(E_FAIL))?,
            dev,
            dc,
            chains,
            size,
            top,
            scale,
            frame,
            scene,
            stale: false,
            changed: false,
            buffers,
            shaders,
            light: false,
        })
    }
    /// The pixels in reach of `r`, `by` more units on each side.
    fn part(&self, r: Rect, by: f32) -> Part {
        let by = by * self.scale;
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        (((r.x - by) as i32).clamp(0, w), ((r.y - by) as i32).clamp(0, h), ((r.right() + by).ceil() as i32).clamp(0, w), ((r.bottom() + by).ceil() as i32).clamp(0, h))
    }
    /// Light and dark edges are of other strengths on white glass.
    fn lit(&self, mut n: Numbers) -> Numbers {
        n[7] = !self.light as u8 as f32;
        n
    }
    fn put<T>(&self, at: usize, v: &T) {
        unsafe { self.dc.UpdateSubresource(&self.buffers[at], 0, None, v as *const _ as _, 0, 0) };
    }
    /// `level`: how often the target is half as large as the strip.
    fn draw(&self, with: &ID3D11PixelShader, from: [Option<&ID3D11ShaderResourceView>; 3], to: &ID3D11RenderTargetView, level: u32, part: Part, over: bool) {
        self.draw_on(with, from, to, level, part, over, None);
    }
    /// `lane`: the target has several strips, and this is the one meant.
    #[allow(clippy::too_many_arguments)]
    fn draw_on(&self, with: &ID3D11PixelShader, from: [Option<&ID3D11ShaderResourceView>; 3], to: &ID3D11RenderTargetView, level: u32, (l, t, r, b): Part, over: bool, lane: Option<usize>) {
        let dc = &self.dc;
        let side = |v: f32| ((v as u32) >> level).max(1);
        let (w, h) = (side(self.size.0), side(self.size.1));
        // A little more, as every level looks at its neighbours.
        let more = if level > 0 { 3 } else { 0 };
        let cut = RECT { left: ((l >> level) - more).max(0), top: ((t >> level) - more).max(0), right: ((r >> level) + 1 + more).min(w as i32), bottom: ((b >> level) + 1 + more).min(h as i32) };
        let (h, down) = lane.map_or((h, 0), |l| (h * LANES as u32, l as i32 * h as i32));
        let cut = RECT { top: cut.top + down, bottom: cut.bottom + down, ..cut };
        unsafe {
            dc.PSSetShaderResources(0, Some(&[None, None, None]));
            dc.OMSetRenderTargets(Some(&[Some(to.clone())]), None);
            dc.OMSetBlendState(over.then_some(&self.over), None, u32::MAX);
            dc.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]));
            dc.RSSetScissorRects(Some(&[cut]));
            dc.PSSetShader(with, None);
            dc.PSSetShaderResources(0, Some(&from.map(|v| v.cloned())));
            dc.Draw(3, 0);
        }
    }
    fn blur(&self, p: &Pyramid, part: Part, levels: u32) {
        for l in 1..p.levels.len().min(levels as usize) {
            self.draw(&self.shaders.half, [Some(&p.levels[l - 1].0), None, None], &p.levels[l].1, l as u32, part, false);
        }
    }
    fn show(&self, chain: usize, draw: impl FnOnce(&ID3D11Texture2D) -> Result<()>) -> Result<()> {
        self.show_on(&self.chains[chain], draw)
    }
    fn show_on(&self, chain: &IDXGISwapChain1, draw: impl FnOnce(&ID3D11Texture2D) -> Result<()>) -> Result<()> {
        unsafe {
            let back: ID3D11Texture2D = chain.GetBuffer(0)?;
            draw(&back)?;
            // Its picture belongs to the compositor again.
            self.dc.OMSetRenderTargets(None, None);
            chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
    /// The pills over what is behind them now.
    fn pills(&mut self, all: &[(Rect, usize)]) -> Result<()> {
        // What has become a panel shows nothing of this. The compositor fades it out, and its clock may be behind this one.
        let all: Vec<&(Rect, usize)> = all.iter().filter(|(r, ..)| r.h < PANEL.1 * FAR * self.scale && r.w >= 1.0).collect();
        // Next to each other they look at the same things, so those are only prepared once.
        let mut parts: Vec<Part> = all.iter().map(|(r, ..)| self.part(*r, 34.0)).collect();
        parts.sort_unstable();
        parts.dedup_by(|b, a| {
            let meet = b.0 <= a.2;
            if meet {
                *a = (a.0, a.1.min(b.1), a.2.max(b.2), a.3.max(b.3));
            }
            meet
        });
        self.put(0, &self.frame);
        for part in parts {
            self.draw(&self.shaders.scene, [Some(&self.scene_view), None, None], &self.behind.levels[0].1, 0, part, false);
            self.blur(&self.behind, part, LEVELS);
        }
        unsafe {
            // It may still be looked at from drawing the drop.
            self.dc.PSSetShaderResources(0, Some(&[None, None, None]));
            self.dc.ClearRenderTargetView(&self.upper.glass_view.1, &[0.0; 4]);
        }
        for (r, lane) in all {
            let mut numbers = self.lit(PILL.white(self.light).numbers(*r, capsule(r.w, r.h), 1.0, self.scale, 0.0));
            numbers[34] = *lane as f32 * self.size.1;
            self.put(1, &numbers);
            self.draw_on(&self.shaders.glass, [Some(&self.behind.all), None, None], &self.upper.glass_view.1, 0, self.part(*r, AROUND), true, Some(*lane));
        }
        self.show(0, |back| {
            unsafe {
                self.dc.OMSetRenderTargets(None, None);
                self.dc.CopyResource(back, &self.upper.glass);
            }
            Ok(())
        })
    }
    /// A panel at `r` on its own sheet, with corners this round.
    fn pane(&mut self, p: &Board, r: Rect, round: f32) -> Result<()> {
        // For this while its sheet is the one that is drawn on.
        let (size, frame) = (self.size, self.frame);
        self.size = (p.at.w, p.at.h);
        self.frame.size = [p.at.w, p.at.h];
        self.put(0, &self.frame);
        let part = self.part(r, 96.0);
        match &p.under {
            Some((_, _, on)) => self.draw(&self.shaders.scene_on, [Some(&p.view), Some(on), None], &p.behind.levels[0].1, 0, part, false),
            None => self.draw(&self.shaders.scene, [Some(&p.view), None, None], &p.behind.levels[0].1, 0, part, false),
        }
        self.blur(&p.behind, part, SOFT);
        let round = round.min(r.w.min(r.h) / 2.0);
        let look = p.frosted.map_or(PANE, |by| PANE.soon(by));
        let look = p.edge.map_or(look, |e| Material { refraction: e.refraction, depth: e.depth, blur: (e.blur, look.blur.1, e.whole), ..look });
        self.put(1, &self.lit(look.white(self.light).numbers(r, ([round; 2], 2.0), 1.0, self.scale, 0.0)));
        let done = self.show_on(&p.chain, |back| {
            let own;
            // The drop above it needs the glass as well.
            let v = match &p.upper {
                Some(u) => &u.glass_view.1,
                None => {
                    own = target(&self.dev, back, 0)?;
                    &own
                }
            };
            unsafe {
                self.dc.PSSetShaderResources(0, Some(&[None, None, None]));
                self.dc.ClearRenderTargetView(v, &[0.0; 4]);
            }
            self.draw(&self.shaders.glass, [Some(&p.behind.all), None, None], v, 0, self.part(r, 6.0), true);
            if let Some(u) = &p.upper {
                unsafe {
                    self.dc.OMSetRenderTargets(None, None);
                    self.dc.CopyResource(back, &u.glass);
                }
            }
            Ok(())
        });
        (self.size, self.frame) = (size, frame);
        done
    }
    /// The drop of a panel.
    fn drop_on(&mut self, p: &Board) -> Result<()> {
        let Some(u) = &p.upper else { return Ok(()) };
        let size = std::mem::replace(&mut self.size, (p.at.w, p.at.h));
        let frame = Frame { size: [p.at.w, p.at.h], lane_high: p.at.h, lanes: 1.0, ..self.frame };
        let one = (u.drop.lift.at > 0.01).then(|| Bead::of(&u.drop, u.drop.place(self.scale), 1.0, self.scale));
        let done = self.drop(u, None, &p.behind, frame, one.as_slice());
        self.size = size;
        done
    }
    /// The drops as they are now, two at most. `scene`: what is behind the glass, unless it is in `behind` already.
    fn drop(&self, u: &Upper, scene: Option<&ID3D11ShaderResourceView>, behind: &Pyramid, mut frame: Frame, all: &[Bead]) -> Result<()> {
        if !u.dropped.replace(!all.is_empty()) && all.is_empty() {
            return Ok(());
        }
        let k = self.scale;
        // Far from each other each has a part of the sheet of its own.
        let parts = |by: f32| -> Vec<Part> {
            let mut p: Vec<Part> = all.iter().map(|b| self.part(b.r, by)).collect();
            if let [a, b] = p[..] {
                if a.0 <= b.2 && b.0 <= a.2 {
                    p = vec![(a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))];
                }
            }
            p
        };
        let numbers: Vec<_> = all.iter().map(|b| b.numbers(k)).collect();
        let put = |things: bool| {
            for (n, at) in numbers.iter().zip([1, 2]) {
                self.put(at, &self.lit(if things { n.1 } else { n.0 }));
            }
        };
        if let Some(a) = all.first() {
            let sides = |r: Rect| [r.cx(), r.cy(), r.w / 2.0, r.h / 2.0];
            (frame.drop, (frame.drop_radius, frame.drop_power), frame.magnify) = (sides(a.r), a.corners, a.magnify);
            if let Some(b) = all.get(1) {
                (frame.rest, (frame.rest_radius, frame.rest_power), frame.rest_magnify) = (sides(b.r), b.corners, b.magnify);
            } else {
                frame.meld = 0.0;
            }
            let second = all.get(1).map_or((0.0, 1.0), |b| b.rim);
            frame.rims = [a.rim.0, a.rim.1, second.0, second.1];
            (frame.seen, frame.rest_seen) = (1.0, 1.0);
            self.put(0, &frame);
            put(false);
            let s = &self.shaders;
            for part in parts(28.0) {
                // On its way it is between the pills, where nobody else has looked.
                if let Some(scene) = scene {
                    self.draw(&s.scene, [Some(scene), None, None], &behind.levels[0].1, 0, part, false);
                }
                self.draw(&s.below, [Some(&behind.levels[0].0), Some(&u.glass_view.0), Some(&u.things_view)], &u.below.levels[0].1, 0, part, false);
                self.blur(&u.below, part, 4);
                let inside = &u.inside.levels[0].1;
                self.draw(&s.copy, [Some(&u.below.levels[0].0), None, None], inside, 0, part, false);
                self.draw(&s.glass, [Some(&u.below.all), None, None], inside, 0, part, true);
                self.draw(&s.larger, [None, None, Some(&u.things_view)], inside, 0, part, true);
                self.blur(&u.inside, part, 4);
            }
            (frame.seen, frame.rest_seen) = (a.seen, all.get(1).map_or(1.0, |b| b.seen));
        }
        self.show_on(&u.chain, |back| unsafe {
            let mut v = None;
            self.dev.CreateRenderTargetView(back, None, Some(&mut v))?;
            let Some(v) = v else { return Err(E_FAIL.into()) };
            self.dc.ClearRenderTargetView(&v, &[0.0; 4]);
            if !all.is_empty() {
                self.put(0, &frame);
                let s = &self.shaders;
                for part in parts(12.0) {
                    put(false);
                    self.draw(&s.glass, [Some(&u.below.all), None, None], &v, 0, part, true);
                    self.draw(&s.cut, [Some(&u.inside.levels[0].0), None, None], &v, 0, part, true);
                    put(true);
                    self.draw(&s.glass, [Some(&u.inside.all), None, None], &v, 0, part, true);
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_drop_glides_and_comes_to_rest() {
        let mut d = Drop::default();
        let dt = 1.0 / 165.0;
        let on = |n: f32| Some(Aim { x: n * STEP, y: 30.0, w: SMALL, h: SMALL, round: 17.0, glow: 0.0 });
        let go = |d: &mut Drop, to: Option<Aim>, frames: usize| (0..frames).map(|_| (d.step(to, dt), d.at.at, d.size())).collect::<Vec<_>>();
        // It comes up where it is wanted, without travelling.
        // Its bend needs longer to calm down than the way does.
        let up = go(&mut d, on(7.0), 1400);
        assert!(up.iter().all(|s| (s.1 - 7.0).abs() < 1e-4) && !up[1399].0);
        assert!(up[0].2 .0 < SMALL - 10.0 && (d.size().0 - SMALL).abs() < 0.1 && (d.size().1 - SMALL).abs() < 0.1);
        // To the next: always on its way there, hardly past it, and stretched at first.
        let to = go(&mut d, on(8.0), 1400);
        assert!(to.windows(2).all(|s| s[1].1 >= s[0].1 - 0.002) && to.iter().all(|s| s.1 < 1.02 * 8.0));
        assert!(to.iter().any(|s| s.2 .0 > SMALL + 1.0) && !to[1399].0 && (to[249].1 - 8.0).abs() < 1e-3);
        // Told the same again and again, it does not start over.
        let mut e = d;
        let one = go(&mut d, on(9.0), 60).last().unwrap().1;
        let mut last = 0.0;
        for _ in 0..60 {
            e.step(on(9.0), dt);
            last = e.at.at;
        }
        assert_eq!(one, last);
        // Around a whole pill it takes the shape of that, and what is in it is hardly larger, so that it still fits.
        go(&mut d, Some(Aim { x: 400.0, y: 30.0, w: 270.0, h: 50.0, round: 25.0, glow: 1.0 }), 300);
        assert!((d.size().0 - 270.0).abs() < 0.2 && (d.size().1 - 50.0).abs() < 0.2 && (d.round.at - 25.0).abs() < 0.1);
        assert!((d.magnify() - 1.0) * 270.0 < 13.0 && d.magnify() > 1.0);
        // Gone with the pointer.
        go(&mut d, None, 250);
        assert_eq!(d.lift.at, 0.0);
    }
    #[test]
    fn the_two_drops_flow_together_and_part_again() {
        let wide = SMALL;
        // Far from each other neither knows of the other.
        assert_eq!(pull(200.0, wide), (1.0, 0.0, 0.0, 3.0));
        // Over the app in use there is only the first one: the other is small, in the middle of it.
        let (less, _, yields, _) = pull(0.0, wide);
        assert!(less * ROUND < wide / 2.0 && yields == 0.0);
        // Over the one next to it there is a gap between them, too wide to flow over.
        let next = 45.0;
        let (less, drawn, yields, meld) = pull(next, wide);
        let gap = next - drawn - less * ROUND / 2.0 - (wide / 2.0 - yields);
        assert!((gap - APART).abs() < 0.2 && meld / 4.0 < gap / 2.0, "{gap} {meld}");
        // On the way there is a neck.
        let (less, drawn, yields, meld) = pull(33.0, wide);
        assert!(33.0 - drawn - less * ROUND / 2.0 - (wide / 2.0 - yields) < 0.0 && meld > 15.0);
        // And nothing jumps.
        let all: Vec<_> = (0..900).map(|n| pull(n as f32 / 10.0, wide)).collect();
        assert!(all.windows(2).all(|p| (p[0].0 - p[1].0).abs() * ROUND < 0.4 && (p[0].1 - p[1].1).abs() < 0.3 && (p[0].2 - p[1].2).abs() < 0.3));
    }
    #[test]
    fn the_round_drop_stays_on_its_app() {
        let (mut r, dt) = (Rest::default(), 1.0 / 165.0);
        assert!(!r.step(None, dt));
        // It comes up in its place, and glides to the next app.
        let up: Vec<_> = (0..1400).map(|_| (r.step(Some((90.0, 23.0)), dt), r.at.at * STEP)).collect();
        assert!(up.iter().all(|u| (u.1 - 90.0).abs() < 0.01) && !up[1399].0 && (r.lift.at - 1.0).abs() < 0.01);
        r.step(Some((225.0, 23.0)), dt);
        assert!(r.at.at * STEP < 120.0);
        assert!(!(0..1400).map(|_| r.step(Some((225.0, 23.0)), dt)).last().unwrap() && (r.at.at * STEP - 225.0).abs() < 0.1);
        // Gone at once with its pill.
        for _ in 0..12 {
            r.step(None, dt);
        }
        assert_eq!(r.seen, 0.0);
    }
    #[test]
    fn it_bends_much_on_its_way_and_little_at_rest() {
        let (mut d, dt) = (Drop::default(), 1.0 / 165.0);
        let on = |n: f32| Some(Aim { x: n * STEP, y: 30.0, w: SMALL, h: SMALL, round: 17.0, glow: 0.0 });
        (0..1400).for_each(|_| {
            d.step(on(7.0), dt);
        });
        let bends = |d: &Drop| Bead::of(d, d.place(1.0), 1.0, 1.0).numbers(1.0).1[8];
        let calm = bends(&d);
        assert_eq!(d.stir, 0.0);
        let way: Vec<f32> = (0..1400)
            .map(|_| {
                d.step(on(8.0), dt);
                bends(&d)
            })
            .collect();
        // Within a few pictures all of it is there, and it goes without a jump.
        assert!(way[..12].iter().any(|b| *b > 3.5 * calm), "{:?}", &way[..12]);
        assert!((way[1399] - calm).abs() < 1e-3 && way[60..].windows(2).all(|b| b[1] <= b[0] + 1e-3 && b[0] - b[1] < 0.8));
        // It stands after about a third of a second. Of the bend there is much left then, and it takes its time.
        let left = |n: usize| (way[n] - calm) / (way.iter().fold(0.0f32, |a, b| a.max(*b)) - calm);
        println!("left after 0.3, 0.5, 0.8, 1.2, 2, 3 and 4 s: {:?}", [50, 83, 132, 198, 330, 495, 660].map(left));
        assert!(left(50) > 0.6 && left(132) > 0.25 && left(990) < 0.02);
    }
    #[test]
    fn the_shader_is_sound() {
        for name in PARTS {
            let t = Instant::now();
            assert!(!code(name).unwrap().is_empty());
            let first = t.elapsed();
            assert!(Arc::ptr_eq(&code(name).unwrap(), &code(name).unwrap()));
            println!("{name}: {} ms", first.as_millis());
        }
    }
}
