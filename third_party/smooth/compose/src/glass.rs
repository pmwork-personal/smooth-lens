//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::behind::{top_left, Picture};
use crate::effect::Effect;
use crate::gfx::Gfx;
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    pub shadow: CompositionNineGridBrush,
    pub shadow_reach: f32,
    /// Strongest at the edge of the glass and gone a little way in.
    edge: CompositionNineGridBrush,
    clear: Option<Clear>,
}
/// What the glass is made of where it is clear: along the edge it shows what is behind it sharply, and bends it at the very rim.
struct Clear {
    /// Of the bar, and of the open panel.
    pictures: [Picture; 2],
    /// Where the frost lies on it: on what is as low as the bar, and on panels, whose corners have more room.
    frost: [CompositionNineGridBrush; 2],
    /// Where the picture is blurred more, under the frost of panels.
    soft: CompositionNineGridBrush,
    scale: f32,
}
/// In units of the interface: how far the rim of a panel looks further in, through the lesser blur and through the stronger one.
const LOOK: (f32, f32) = (9.0, 5.0);
/// The bar is bent upright only, and by the same: a pill is 46 high.
pub const BAR_BEND: f32 = 46.0 / (46.0 - 2.0 * LOOK.0);
/// Where each kind of blur begins and is whole. It gets stronger slowly and from the very edge: on what is as low as the bar until the
/// middle, on panels a good way in. Shorter, the frost looks like a box in clear glass.
const FROST: (f32, f32) = (0.0, 21.0);
const PANEL_SOFT: (f32, f32) = (0.0, 20.0);
const PANEL_FROST: (f32, f32) = (0.0, 40.0);
/// The deviations of the lesser blurs, on the bar and on panels. The first is all there is at the edge, about a tenth of the frost.
pub const BAR_HAZE: f32 = 2.4;
pub const HAZE: (f32, f32) = (1.8, 6.0);
/// How round a panel is, and the frost on it.
const PANEL: (f32, f32) = (28.0, 22.0);
/// Glass higher than this is a panel.
const HIGH: f32 = 102.0;
/// How much of the light behind dark glass lets through where it is frosted. The tint in the settings takes more.
const LEFT: f32 = 0.37;
/// How much the clear glass takes from the light behind.
const SHADE: f32 = 0.5;

impl GlassStyle {
    /// `pictures`: what is behind the window, live. With it the edge of the glass is clear, and bends what is there.
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, strength: f32, pictures: Option<[Picture; 2]>) -> Result<GlassStyle> {
        let (reach, corner) = ((34.0 * scale).round(), (22.0 * scale).round());
        let inset = reach + corner;
        let n = (inset * 2.0) as u32 + 2;
        let nine = |n: u32, inset: f32, px: Vec<u8>| -> Result<CompositionNineGridBrush> {
            let layer = gfx.layer()?;
            layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
            layer.stretch()?;
            let nine = gfx.compositor.CreateNineGridBrush()?;
            nine.SetInsets(inset)?;
            nine.SetSource(layer.brush())?;
            Ok(nine)
        };
        let shadow = nine(n, inset, shadow_pixels(n, reach, corner, strength))?;
        let m = (corner * 2.0) as u32 + 2;
        let edge = nine(m, corner, edge_pixels(m, corner, (11.0 * scale).round()))?;
        let clear = match pictures {
            Some(pictures) => {
                let mask = |(from, to): (f32, f32), round: f32, within: f32| -> Result<CompositionNineGridBrush> {
                    let inset = ((within + to).max(round) * scale).round();
                    let n = (inset * 2.0) as u32 + 2;
                    nine(n, inset, frost_pixels(n, from * scale, to * scale, round * scale, within * scale))
                };
                let frost = [mask(FROST, 22.0, 22.0 - FROST.1)?, mask(PANEL_FROST, PANEL.0, PANEL.1)?];
                let soft = mask(PANEL_SOFT, PANEL.0, PANEL.1)?;
                Some(Clear { pictures, frost, soft, scale })
            }
            None => None,
        };
        Ok(GlassStyle { backdrop, shadow, shadow_reach: reach, edge, clear })
    }
}

/// How far a point is outside a square of `n` pixels with round corners, after `reach` of them on every side.
fn outside(n: u32, x: u32, y: u32, reach: f32, corner: f32) -> f32 {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
    let (qx, qy) = (px - edge + corner, py - edge + corner);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner
}
fn edge_pixels(n: u32, corner: f32, deep: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let a = (1.0 + outside(n, x, y, 0.0, corner).min(0.0) / deep).max(0.0).powi(2) * 0.7;
            out.extend_from_slice(&[(a * 255.0).round() as u8; 4]);
        }
    }
    out
}
/// Nothing at the edge up to `from`, and everything `to` pixels in. `round`: the corner of the glass; `within`: of the frost
/// where it is whole. That one is rounder than a corner so much further in would be, or it looks like a box in the glass.
fn frost_pixels(n: u32, from: f32, to: f32, round: f32, within: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let a = (-outside(n, x, y, 0.0, round) - from).max(0.0);
            let b = outside(n, x, y, to, within).max(0.0);
            let t = if a + b > 0.0 { a / (a + b) } else { 1.0 };
            out.extend_from_slice(&[(t * t * (3.0 - 2.0 * t) * 255.0).round() as u8; 4]);
        }
    }
    out
}
fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let d = outside(n, x, y, reach, corner);
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / reach + 0.12).clamp(0.0, 1.0)).powi(3) * 0.62;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.30;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

/// The coloured rim of a pill.
struct Light {
    all: ContainerVisual,
    line: ContainerVisual,
    halo: ContainerVisual,
    /// Where the colour sets in, at rest and under the pointer.
    stops: Vec<(CompositionColorGradientStop, f32, f32)>,
    warm: Cell<bool>,
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    /// The same for panels, if the frost does not reach the edge.
    panel: SpriteVisual,
    tint: SpriteVisual,
    /// What is behind, brighter along the edge, as thick glass gathers light there.
    edge: SpriteVisual,
    /// The clear glass under the frost.
    clear: ContainerVisual,
    shadow: SpriteVisual,
    rim: ShapeVisual,
    /// Light of its own along the edge.
    glow: RefCell<Option<Light>>,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    /// See `swell` and `lit`.
    swell: RefCell<Animated>,
    lit: Cell<bool>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    fade_until: Cell<Option<Instant>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
    /// Part of the bar, and not something that lies over it.
    level: Cell<bool>,
    /// Somebody else draws it, see `bare`.
    bare: Cell<Option<(f32, f32)>>,
    /// The glass itself, without what is on it.
    look: ContainerVisual,
    /// Everything but the shadow.
    things: ContainerVisual,
    /// The clear edge with the picture of the bar, and with that of the panel.
    edges: RefCell<Vec<ContainerVisual>>,
    /// Higher than this it is a panel; zero while there is no clear edge.
    high: Cell<f32>,
}

/// The coloured rim of a pill, and the glow it gives off. In units of the interface.
mod rim {
    /// How high the pill is, and how much room the glow needs on each side.
    pub const HIGH: f32 = 46.0;
    pub const ROOM: f32 = 12.0;
    /// How strong the line is, and how far down that is at rest and under the pointer. It has a colour along the lowest third, which
    /// rises to the middle, and it fades with the height.
    pub const LINE: [(f32, f32, f32); 5] = [(0.0, 0.0, 0.0), (0.0, 0.64, 0.5), (0.15, 0.76, 0.65), (0.35, 0.89, 0.83), (0.5, 1.0, 1.0)];
    /// The same for the line that the glow is made of. That one fades sooner on its way up: a blur evens out what is next to each other,
    /// and the glow would look as strong at the top as at the bottom.
    pub const LIGHT: [(f32, f32, f32); 6] = [(0.0, 0.0, 0.0), (0.0, 0.64, 0.5), (0.03, 0.664, 0.596), (0.1, 0.72, 0.717), (0.27, 0.84, 0.873), (0.5, 1.0, 1.0)];
    /// How far the glow reaches, as a deviation.
    pub const GLOW: f32 = 2.6;
    /// How much of the line and of the glow there is at rest. All of it is there under the pointer.
    pub const REST: (f32, f32) = (0.476, 0.204);
    pub const TIME: u64 = 320;
}

/// How strong the line around the glass is, from the top left to the bottom right.
pub const RIM: [(f32, f32); 4] = [(0.0, 1.0), (0.35, 0.55), (0.65, 0.5), (1.0, 0.8)];

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay"), h!("s")]) {
            props.InsertScalar(n, 0.0)?;
        }
        props.InsertScalar(h!("q"), 1.0)?;
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(h!("Vector2(Min(g.r, g.h / 2), Min(g.r, g.h / 2))"))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        // Without a shadow around it, steps in the curves would show.
        body.SetBorderMode(CompositionBorderMode::Soft)?;
        let clear = c.CreateContainerVisual()?;
        clear.StartAnimation(h!("Offset"), &pos3)?;
        clear.StartAnimation(h!("Size"), &size)?;
        let look = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&look)?;
        look.Children()?.InsertAtTop(&clear)?;
        let (backdrop, panel, tint, edge) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        for v in [&backdrop, &panel, &tint, &edge] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            look.Children()?.InsertAtTop(v)?;
        }
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        rim.SetBorderMode(CompositionBorderMode::Soft)?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + 0.5, g.py - g.h * g.ay + 0.5)"))?)?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Min(g.r, g.h / 2) - 0.5, Min(g.r, g.h / 2) - 0.5)"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let things = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&shadow)?;
        root.Children()?.InsertAtTop(&things)?;
        let kids = things.Children()?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            panel,
            tint,
            edge,
            clear,
            shadow,
            rim,
            glow: RefCell::new(None),
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            swell: RefCell::new(Animated::new(0.0)),
            lit: Cell::new(true),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            fade_until: Cell::new(None),
            frost: RefCell::new(None),
            level: Cell::new(false),
            bare: Cell::new(None),
            look,
            things,
            edges: RefCell::new(vec![]),
            high: Cell::new(0.0),
        })
    }

    /// Without a shadow: what belongs to the bar.
    pub fn flat(&self) -> Result<()> {
        self.level.set(true);
        self.shadow.SetIsVisible(false)
    }
    /// Somebody else draws the glass while it is this low: up to the first height it is all theirs, from the second on it is this one again,
    /// and between them one passes into the other. `None`: it is always this one.
    pub fn bare(&self, low: Option<(f32, f32)>) -> Result<()> {
        if self.bare.replace(low) == low {
            return Ok(());
        }
        for v in [&self.look.cast::<Visual>()?, &self.rim.cast()?] {
            match low {
                Some((from, to)) => v.StartAnimation(h!("Opacity"), &self.expr(&HSTRING::from(format!("Clamp((g.h - {from}) / {}, 0, 1)", to - from)))?)?,
                None => {
                    v.StopAnimation(h!("Opacity"))?;
                    v.SetOpacity(1.0)?;
                }
            }
        }
        Ok(())
    }
    /// Lay the glass of somebody else under what is on this one.
    pub(crate) fn lay(&self, v: &SpriteVisual) -> Result<()> {
        self.root.Children()?.InsertBelow(v, &self.things)
    }
    /// The same, but over the glass of this one, and cut to its shape.
    pub(crate) fn line(&self, v: &SpriteVisual) -> Result<()> {
        self.content.Parent()?.Children()?.InsertBelow(v, &self.content)
    }
    pub(crate) fn things(&self) -> &ContainerVisual {
        &self.things
    }
    /// The pill under the selector gets as large as that, by `by` on each side. What is on it stays as it is. Whether that is news.
    pub fn swell(&self, by: f32) -> Result<bool> {
        let mut a = self.swell.borrow_mut();
        if a.target() == by {
            return Ok(false);
        }
        drive(&self.gfx.compositor, &self.props, h!("s"), &mut a, by, Some(Spring::new(21.0, 0.9)), Instant::now())?;
        Ok(true)
    }
    /// Whether the coloured rim is there, or somebody else shows it.
    pub fn lit(&self, on: bool) -> Result<()> {
        if self.lit.replace(on) != on {
            let a = self.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(1.0, on as u8 as f32)?;
            a.SetDuration(span(Duration::from_millis(160)))?;
            self.props.StartAnimation(h!("q"), &a)?;
        }
        Ok(())
    }
    /// Its shape, on its way: `px`, `py`, `w`, `h` and the radius of its corners, the point that stays put, and how much it has swollen.
    pub fn moves(&self) -> ([Animated; 5], (f32, f32), Animated) {
        (*self.values.borrow(), self.anchor.get(), *self.swell.borrow())
    }
    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    pub(crate) fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    /// The picture lies under the glass, stretched about the middle, so at the rim one looks a little further in, as through the
    /// round edge of thick glass; on the bar it comes bent. It is a little blurred everywhere. On panels, the picture that is blurred more sets in over it at once and softly. Several sheets, each stretched less
    /// than the one below, bend more finely, but cutting them took the graphics card longer than all the rest.
    fn clear_edge(&self, k: &Clear) -> Result<()> {
        let c = &self.gfx.compositor;
        let size = self.expr(h!("Vector2(g.w, g.h)"))?;
        self.edges.borrow_mut().clear();
        for p in &k.pictures {
            // In these, `o` is where the picture begins.
            let from = |e: &str| -> Result<ExpressionAnimation> {
                let x = self.expr(&HSTRING::from(e))?;
                x.SetReferenceParameter(h!("o"), &p.place)?;
                Ok(x)
            };
            let all = c.CreateContainerVisual()?;
            all.StartAnimation(h!("Size"), &size)?;
            let kids = all.Children()?;
            let wide = |side: &str, look: f32| format!("(g.{side} / Max(g.{side} - {}, 1))", look * k.scale * 2.0);
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&p.light)?;
            v.StartAnimation(h!("Size"), &from("Vector2(o.w, o.h)")?)?;
            v.StartAnimation(h!("Offset"), &from("Vector3(o.x - g.px + g.w * g.ax, o.y - g.py + g.h * g.ay, 0)")?)?;
            if p.soft.is_some() {
                v.StartAnimation(h!("CenterPoint"), &from("Vector3(g.px - g.w * g.ax + g.w / 2 - o.x, g.py - g.h * g.ay + g.h / 2 - o.y, 0)")?)?;
                v.StartAnimation(h!("Scale"), &self.expr(&HSTRING::from(format!("Vector3({}, {}, 1)", wide("w", LOOK.0), wide("h", LOOK.0))))?)?;
            }
            kids.InsertAtTop(&v)?;
            if let Some(more) = &p.soft {
                // Stretched in the brush, because the mask must not be.
                let b = top_left(c.CreateSurfaceBrushWithSurface(more)?)?;
                let at = |o: &str, p: &str, side: &str, a: &str| format!("(o.{o} - g.{p} + g.{side} * g.{a} - g.{side} / 2) * {} + g.{side} / 2", wide(side, LOOK.1));
                b.StartAnimation(h!("Scale"), &self.expr(&HSTRING::from(format!("Vector2({}, {})", wide("w", LOOK.1), wide("h", LOOK.1))))?)?;
                b.StartAnimation(h!("Offset"), &from(&format!("Vector2({}, {})", at("x", "px", "w", "ax"), at("y", "py", "h", "ay")))?)?;
                let masked = c.CreateMaskBrush()?;
                masked.SetSource(&b)?;
                masked.SetMask(&k.soft)?;
                let soft = c.CreateSpriteVisual()?;
                soft.StartAnimation(h!("Size"), &size)?;
                soft.SetBrush(&masked)?;
                kids.InsertAtTop(&soft)?;
            }
            let shade = c.CreateSpriteVisual()?;
            shade.StartAnimation(h!("Size"), &size)?;
            shade.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: (SHADE * 255.0) as u8, R: 0, G: 0, B: 0 })?)?;
            kids.InsertAtTop(&shade)?;
            self.clear.Children()?.InsertAtTop(&all)?;
            self.edges.borrow_mut().push(all);
        }
        self.high.set(HIGH * k.scale);
        self.settle()
    }
    /// It has come to rest: take the picture that belongs to its size.
    pub fn settle(&self) -> Result<()> {
        self.tall(self.target().rect.h > self.high.get())
    }
    fn tall(&self, on: bool) -> Result<()> {
        if let [bar, panel] = &self.edges.borrow()[..] {
            bar.SetIsVisible(!on)?;
            panel.SetIsVisible(on)?;
            self.panel.SetIsVisible(on)?;
        }
        Ok(())
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;
        let behind: Option<CompositionBrush> = match &s.backdrop {
            Backdrop::Live => c.CreateHostBackdropBrush().ok().and_then(|b| b.cast().ok()),
            Backdrop::Wallpaper(b) => Some(b.clone()),
            Backdrop::Solid => None,
        };
        self.edge.SetIsVisible(false)?;
        self.panel.SetIsVisible(false)?;
        self.backdrop.StopAnimation(h!("Opacity"))?;
        self.backdrop.SetOpacity(1.0)?;
        self.clear.Children()?.RemoveAll()?;
        self.edges.borrow_mut().clear();
        self.high.set(0.0);
        match behind {
            Some(behind) => {
                // Raw blur washes colours out; put some life back. Dark glass is black glass: it darkens whatever is behind, so
                // that white text can be read on it, and adds nothing of its own.
                let src: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(h!("behind"))?.cast()?;
                let lively = |v| -> Result<IGraphicsEffectSource> { Effect::saturation(src.clone(), v).cast() };
                let fx = if p.dark { Effect::gamma(lively(2.0)?, LEFT, 1.0) } else { lively(1.35)?.cast()? };
                let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                brush.SetSourceParameter(h!("behind"), &behind)?;
                self.backdrop.SetBrush(&brush)?;
                let clear = s.clear.as_ref().filter(|_| p.dark && self.level.get() && matches!(s.backdrop, Backdrop::Live));
                let frosted = |k: &Clear| -> Result<()> {
                    let mask = CompositionEffectSourceParameter::Create(h!("mask"))?;
                    let fx = Effect::masked(Effect::gamma(lively(2.0)?, LEFT, 1.0).cast()?, mask.cast()?);
                    let made = c.CreateEffectFactory(&fx)?;
                    let high = HIGH * k.scale;
                    for (v, mask, when) in [(&self.backdrop, &k.frost[0], format!("g.h > {high} ? 0 : 1")), (&self.panel, &k.frost[1], format!("g.h > {high} ? 1 : 0"))] {
                        let brush = made.CreateBrush()?;
                        brush.SetSourceParameter(h!("behind"), &behind)?;
                        brush.SetSourceParameter(h!("mask"), mask)?;
                        v.SetBrush(&brush)?;
                        v.StartAnimation(h!("Opacity"), &self.expr(&HSTRING::from(when))?)?;
                    }
                    self.clear_edge(k)
                };
                if clear.is_some_and(|k| frosted(k).is_ok()) {
                    // Clear along the edge, it needs no other light there.
                } else if p.dark && matches!(s.backdrop, Backdrop::Live) {
                    self.clear.Children()?.RemoveAll()?;
                    // Only an ornament: without it the glass is still glass. It is the colour behind, never whiter than that.
                    let light = || -> Result<()> {
                        let mask = CompositionEffectSourceParameter::Create(h!("mask"))?;
                        let fx = Effect::masked(Effect::gamma(lively(2.0)?, 0.72, 1.0).cast()?, mask.cast()?);
                        let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                        brush.SetSourceParameter(h!("behind"), &behind)?;
                        brush.SetSourceParameter(h!("mask"), &s.edge)?;
                        self.edge.SetBrush(&brush)?;
                        self.edge.SetIsVisible(true)
                    };
                    let _ = light();
                }
            }
            None => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(live)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        }
        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.tint.0))?)?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.tint.1))?)?;
        self.tint.SetBrush(&tint)?;

        // Light falls on it from the top left, and leaves at the bottom right.
        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 1.0, Y: 1.0 })?;
        for (at, v) in RIM {
            rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(p.rim.alpha(p.rim.a * v)))?)?;
        }
        self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?.SetStrokeBrush(&rim)?;

        self.shadow.SetBrush(&s.shadow)?;
        let r = s.shadow_reach;
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {r}, g.py - g.h * g.ay - {r} + {}, 0)", (r * 0.18).round())))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    /// A soft rim of this colour along the lower part of the edge, which glows a little. It is there while the glass is a pill, and fades as
    /// that becomes a panel.
    pub fn glow(&self, color: Color, scale: f32) -> Result<()> {
        let warm = self.glow.take().map(|old| {
            let _ = self.things.Children().and_then(|k| k.Remove(&old.all));
            old.warm.get()
        });
        let c = &self.gfx.compositor;
        let room = (rim::ROOM * scale).ceil();
        let size = self.expr(&HSTRING::from(format!("Vector2(g.w + 2 * g.s + {0}, g.h + 2 * g.s + {0})", room * 2.0)))?;
        let part = || -> Result<ContainerVisual> {
            let v = c.CreateContainerVisual()?;
            v.StartAnimation(h!("Size"), &size)?;
            Ok(v)
        };
        let all = part()?;
        all.StartAnimation(h!("Offset"), &self.expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - g.s - {room}, g.py - g.h * g.ay - g.s - {room}, 0)")))?)?;
        let way = c.CreateRoundedRectangleGeometry()?;
        way.SetOffset(Vector2 { X: room + 0.5, Y: room + 0.5 })?;
        way.StartAnimation(h!("Size"), &self.expr(h!("Vector2(Max(g.w + 2 * g.s - 1, 0), Max(g.h + 2 * g.s - 1, 0))"))?)?;
        way.StartAnimation(h!("CornerRadius"), &self.expr(h!("Vector2(Min(g.r, g.h / 2) + g.s - 0.5, Min(g.r, g.h / 2) + g.s - 0.5)"))?)?;
        let warm = warm.unwrap_or(false);
        let mut stops = vec![];
        let mut stroke = |fades: &[(f32, f32, f32)]| -> Result<ShapeVisual> {
            let ink = c.CreateLinearGradientBrush()?;
            ink.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
            ink.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
            for &(v, rest, risen) in fades {
                let stop = c.CreateColorGradientStopWithOffsetAndColor(if warm { risen } else { rest }, ui_color(color.alpha(v * color.a)))?;
                ink.ColorStops()?.Append(&stop)?;
                stops.push((stop, rest, risen));
            }
            let shape = c.CreateSpriteShapeWithGeometry(&way)?;
            shape.SetStrokeThickness(scale.max(1.0))?;
            shape.SetStrokeBrush(&ink)?;
            let v = c.CreateShapeVisual()?;
            v.StartAnimation(h!("Size"), &size)?;
            v.SetBorderMode(CompositionBorderMode::Soft)?;
            v.Shapes()?.Append(&shape)?;
            Ok(v)
        };
        let (sharp, light) = (stroke(&rim::LINE)?, stroke(&rim::LIGHT)?);
        // The glow is such a line, blurred. This one is not shown itself.
        let picture = c.CreateVisualSurface()?;
        picture.SetSourceVisual(&light)?;
        picture.StartAnimation(h!("SourceSize"), &size)?;
        let source: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(h!("line"))?.cast()?;
        let soft = c.CreateEffectFactory(&Effect::blur(source, rim::GLOW * scale))?.CreateBrush()?;
        soft.SetSourceParameter(h!("line"), &top_left(c.CreateSurfaceBrushWithSurface(&picture)?)?)?;
        let (line, halo) = (part()?, part()?);
        line.Children()?.InsertAtTop(&sharp)?;
        // Blurred, a thin line leaves little.
        for _ in 0..3 {
            let v = c.CreateSpriteVisual()?;
            v.StartAnimation(h!("Size"), &size)?;
            v.SetBrush(&soft)?;
            halo.Children()?.InsertAtTop(&v)?;
        }
        line.SetOpacity(if warm { 1.0 } else { rim::REST.0 })?;
        halo.SetOpacity(if warm { 1.0 } else { rim::REST.1 })?;
        all.Children()?.InsertAtTop(&halo)?;
        all.Children()?.InsertAtTop(&line)?;
        let (low, high) = (rim::HIGH * 1.1 * scale, HIGH * scale);
        all.StartAnimation(h!("Opacity"), &self.expr(&HSTRING::from(format!("g.q * Clamp(({high} - g.h) / {}, 0, 1)", high - low)))?)?;
        self.things.Children()?.InsertBelow(&all, &self.above)?;
        self.glow.replace(Some(Light { all, line, halo, stops, warm: Cell::new(warm) }));
        Ok(())
    }
    /// The pointer is on it, so the rim rises and glows more, or it has left. `still`: without a transition.
    pub fn warm(&self, on: bool, still: bool) -> Result<()> {
        let glow = self.glow.borrow();
        let Some(l) = glow.as_ref().filter(|l| l.warm.replace(on) != on) else { return Ok(()) };
        let c = &self.gfx.compositor;
        let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.3, Y: 0.0 }, Vector2 { X: 0.2, Y: 1.0 })?;
        let to = |v: f32| -> Result<ScalarKeyFrameAnimation> {
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, v, &ease)?;
            // It takes a little longer to go.
            a.SetDuration(span(Duration::from_millis(if still { 1 } else { rim::TIME * if on { 1 } else { 2 } })))?;
            Ok(a)
        };
        l.line.StartAnimation(h!("Opacity"), &to(if on { 1.0 } else { rim::REST.0 })?)?;
        l.halo.StartAnimation(h!("Opacity"), &to(if on { 1.0 } else { rim::REST.1 })?)?;
        l.stops.iter().try_for_each(|(s, rest, risen)| s.StartAnimation(h!("Offset"), &to(if on { *risen } else { *rest })?))
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        // On its way back it still needs the larger picture.
        if s.rect.h > self.high.get() || spring.is_none() {
            self.tall(s.rect.h > self.high.get())?;
        }
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        Ok(())
    }
    /// Head for a shape like a drop: the width on one spring, the height on another, and rounder on the way than it ends up. `swell`: the
    /// spring of the corners, and the push they get.
    pub fn pour(&self, s: Shape, (wide, tall): (Spring, Spring), swell: Option<(Spring, f32)>) -> Result<()> {
        self.tall(s.rect.h > self.high.get())?;
        let now = Instant::now();
        let target = self.numbers(s);
        let round = swell.map_or(tall, |s| s.0);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            let push = swell.map_or(0.0, |s| s.1);
            if i == 4 && push > 0.0 {
                a.push(now, push);
            } else if a.target() == target[i] {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], Some([wide, tall, wide, tall, round][i]), now)?;
        }
        Ok(())
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    /// How long until nothing of it is more than a pixel from where it belongs.
    pub fn left(&self, now: Instant) -> Duration {
        self.values.borrow().iter().map(|v| v.left(now, 1.0)).max().unwrap_or_default()
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.leaves_to(from)?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.93), 1.0, time)
    }
    /// The point it shrinks to in `pop_out`. Without one that is the corner of the screen.
    pub fn leaves_to(&self, at: (f32, f32)) -> Result<()> {
        self.root.SetCenterPoint(Vector3 { X: at.0, Y: at.1, Z: 0.0 })
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        zoom(&self.root, None, 0.96, time)
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}
