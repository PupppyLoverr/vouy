//! The controls of the glass effect: presets with their pictures, the light, and the numbers.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, MouseButton, MouseDownEvent, PathBuilder, Pixels, Point, RenderImage, Window, canvas, div, fill, img, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};
use vouy_design_core::Editor;
use vouy_design_core::doc::*;
use vouy_design_core::ops::{GLASS_PRESETS, GlassPreset, takes_glass};

use crate::overlays::picker::Target;
use crate::panels::right::*;
use crate::theme::Theme;
use crate::thumbs;
use crate::ui::{self, Step, Tips, row};
use crate::workspace::Workspace;

/// The pictures of the presets, drawn once by the renderer of the canvas.
#[derive(Default)]
pub struct Samples {
    asked: bool,
    images: Vec<Option<Arc<RenderImage>>>,
    /// Whether the ready gradients are listed under the fill and under the stroke.
    pub gradients_open: [bool; 2],
    pub gradients: Vec<Option<Arc<RenderImage>>>,
}

/// The size a sample is drawn for, in page units and in pixels.
const SCENE: (f32, f32) = (150., 90.);
const PICTURE: (u32, u32) = (300, 180);
const TILE: f32 = 46.;
const DIAL: f32 = 64.;

/// Bright shapes with hard edges, because those show best what a glass does.
fn scene(glass: &GlassEffect) -> (Document, NodeId) {
    let mut ed = Editor::blank("Sample");
    let page = ed.page();
    let color = |hex: &str| Color::from_hex(hex).unwrap_or(Color::BLACK);
    let mut frame = Node::frame(NodeId(0), Rect::new(0., 0., SCENE.0, SCENE.1));
    frame.fills = vec![Paint {
        kind: PaintKind::LinearGradient {
            handles: [Vec2::new(0., 0.), Vec2::new(1., 1.), Vec2::new(1., 0.)],
            stops: vec![GradientStop { pos: 0., color: color("3B2F8F") }, GradientStop { pos: 1., color: color("0E9FB5") }],
        },
        ..Paint::solid(Color::BLACK)
    }];
    let Ok(frame) = ed.insert(frame, page, None) else { return (ed.doc, page) };
    let mut put = |r: Rect, radius: f32, fill: Color, effects: Vec<Effect>| {
        let mut n = Node { kind: NodeKind::Rectangle, ..Node::frame(NodeId(0), r) };
        (n.corner_radii, n.fills, n.effects) = ([radius; 4], vec![Paint::solid(fill)], effects);
        // A sample without one of its shapes is still a sample.
        let _ = ed.insert(n, frame, None);
    };
    put(Rect::new(-14., 30., 84., 84.), 42., color("FF6B4A"), vec![]);
    put(Rect::new(94., -22., 66., 66.), 33., color("FFD166"), vec![]);
    for i in 0..4 {
        put(Rect::new(20., 24. + i as f32 * 12., 110., 3.5), 1.75, Color::WHITE.with_alpha(0.85), vec![]);
    }
    put(Rect::new(25., 15., 100., 60.), 22., Color::WHITE.with_alpha(0.04), vec![Effect::Glass(glass.clone())]);
    (ed.doc, frame)
}

impl Workspace {
    fn glass_samples(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.samples.asked, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let work = cx.background_executor().spawn(async move {
                thumbs::with_room(|| {
                    GLASS_PRESETS
                        .iter()
                        .map(|p| {
                            let (doc, frame) = scene(&p.glass);
                            thumbs::layer(&doc, frame, PICTURE)
                        })
                        .collect::<Vec<_>>()
                })
            });
            let images = work.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.samples.images = images.into_iter().map(|i| i.and_then(thumbs::upload)).collect();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn glass_controls(&mut self, at: u8, glass: &GlassEffect, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.glass_samples(cx);
        let part = |p: GlassPart| Prop::Fx(FxProp::Glass(at, p));
        let mut rows = Vec::new();
        if glass.visible && self.fill_covers_glass() {
            let t = Theme::get(cx);
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(t.muted).child("The fill covers the glass."))
                    .child(
                        ui::word("thin-fill", "Thin the fill", true, cx)
                            .debug_selector(|| "thin-fill".into())
                            .on_click(cx.listener(|this, _, _, cx| this.make_glass(cx))),
                    )
                    .into_any_element(),
            );
        }
        let tiles: Vec<AnyElement> =
            GLASS_PRESETS.iter().enumerate().map(|(i, p)| self.preset_tile(i, p, p.glass == GlassEffect { visible: true, ..glass.clone() }, cx)).collect();
        let mut tiles = tiles.into_iter();
        for _ in 0..2 {
            rows.push(row(tiles.by_ref().take(4).collect()));
        }
        let angle = self.num(part(GlassPart::Angle), "", "Where the light comes from", window, cx);
        let light = self.num(part(GlassPart::Light), "", "How strong the light is", window, cx);
        let t = Theme::get(cx);
        let name = |text: &'static str| div().w(px(38.)).flex_none().text_color(t.muted).child(text);
        rows.push(
            div()
                .pt(px(4.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(self.light_dial(at, glass, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(div().flex().items_center().gap(px(6.)).child(name("Angle")).child(angle))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(name("Light"))
                                .child(self.num_slider(part(GlassPart::Light), 0. ..=100., 1., cx))
                                .child(div().w(px(58.)).flex().flex_none().child(light)),
                        ),
                )
                .into_any_element(),
        );
        for (label, tip, p) in [
            ("Refraction", "How much the edge bends what is behind", GlassPart::Refraction),
            ("Depth", "How wide the bent edge is", GlassPart::Depth),
            ("Dispersion", "How far the colors split at the edge", GlassPart::Dispersion),
            ("Frost", "How blurred the background is", GlassPart::Frost),
            ("Splay", "How far the light spreads into the glass", GlassPart::Splay),
            ("Legibility", "Keeps the background light enough for text, or dark with a dark tint", GlassPart::Adapt),
        ] {
            rows.push(self.value_row(label, tip, part(p), 0. ..=100., 1., window, cx));
        }
        rows.push(div().text_color(Theme::get(cx).muted).child("Tint").into_any_element());
        rows.push(row(vec![self.color_row(Target::Effect(at), window, cx)]));
        rows
    }

    /// Whether a fill lies on top of the glass so that nothing of it can be seen.
    fn fill_covers_glass(&self) -> bool {
        self.nodes().any(|n| {
            takes_glass(n)
                && paints(n, false).iter().any(|p| {
                    let see_through = match &p.kind {
                        PaintKind::Solid(c) => c.a,
                        PaintKind::LinearGradient { stops, .. }
                        | PaintKind::RadialGradient { stops, .. }
                        | PaintKind::AngularGradient { stops, .. }
                        | PaintKind::DiamondGradient { stops, .. } => stops.iter().map(|s| s.color.a).fold(1., f32::min),
                        PaintKind::Image { .. } => 1.,
                    };
                    p.visible && p.opacity * see_through > 0.85
                })
        })
    }

    fn preset_tile(&self, i: usize, preset: &'static GlassPreset, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let picture = self.samples.images.get(i).cloned().flatten();
        ui::stop(div().id(("glass-preset", i)))
            .debug_selector(move || format!("glass-preset-{i}"))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .cursor_pointer()
            .group("preset")
            .child(
                div()
                    .w_full()
                    .h(px(TILE))
                    .p(px(2.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(if on { t.text } else { gpui::transparent_black() })
                    .group_hover("preset", move |s| s.border_color(if on { t.text } else { t.line_strong }))
                    .child(
                        div()
                            .size_full()
                            .rounded(px(7.))
                            .overflow_hidden()
                            .bg(t.field)
                            .children(picture.map(|p| img(p).size_full().rounded(px(7.)).object_fit(gpui::ObjectFit::Cover))),
                    ),
            )
            .child(div().text_size(px(11.5)).text_color(if on { t.text } else { t.muted }).child(preset.name))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.settle(cx);
                let ids = this.ed.editable_selection();
                let done = this.ed.set_glass(&ids, Some(&preset.glass));
                this.check(done, cx);
            }))
            .into_any_element()
    }

    /// A small ball that is lit from where the knob is.
    fn light_dial(&self, at: u8, glass: &GlassEffect, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = area.clone();
        let (angle, light) = (glass.light_angle, glass.light_intensity.clamp(0., 1.));
        let paint = move |b: Bounds<Pixels>, window: &mut Window| {
            let ball = Bounds::new(point(b.left() + px(8.), b.top() + px(8.)), size(b.size.width - px(16.), b.size.height - px(16.)));
            let round = ball.size.width / 2.;
            let (base, shade) = if t.dark { (0.24, 0.10) } else { (0.80, 0.62) };
            let near = gpui::hsla(0., 0., base + (1. - base) * light, 1.);
            let far = gpui::hsla(0., 0., base + (shade - base) * light, 1.);
            // Zero degrees of a gradient point up, those of the light to the right.
            let turn = (angle + 270.).rem_euclid(360.);
            window.paint_quad(fill(ball, linear_gradient(turn, linear_color_stop(near, 0.), linear_color_stop(far, 1.))).corner_radii(round));
            let (mid, reach) = (b.center(), f32::from(b.size.width) / 2. - 4.);
            let (sin, cos) = angle.to_radians().sin_cos();
            let mut ring = PathBuilder::stroke(px(1.));
            let spot = |a: f32| point(mid.x + px(a.cos() * reach), mid.y + px(a.sin() * reach));
            ring.move_to(spot(0.));
            for i in 1..=48 {
                ring.line_to(spot(i as f32 / 48. * std::f32::consts::TAU));
            }
            if let Ok(ring) = ring.build() {
                window.paint_path(ring, t.line_strong);
            }
            let knob = point(mid.x + px(cos * reach), mid.y + px(sin * reach));
            window.paint_quad(fill(crate::canvas::square(knob, 13.), t.panel).corner_radii(px(6.5)));
            window.paint_quad(fill(crate::canvas::square(knob, 9.), t.text).corner_radii(px(4.5)));
        };
        div()
            .id("light-dial")
            .debug_selector(|| "light-dial".into())
            .size(px(DIAL))
            .flex_none()
            .rounded_full()
            .cursor_pointer()
            .tip("Where the light comes from. Shift turns in steps.")
            .child(canvas(move |bounds, _, _| measured.set(bounds), move |bounds, _, window, _| paint(bounds, window)).size_full())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.settle(cx);
                    let mid = area.get().center();
                    let set = move |this: &mut Self, to: Point<Pixels>, steps: bool, cx: &mut Context<Self>| {
                        if let Some(angle) = angle_to(mid, to, steps) {
                            this.write(Prop::Fx(FxProp::Glass(at, GlassPart::Angle)), |_| angle);
                            cx.notify();
                        }
                    };
                    set(this, e.position, window.modifiers().shift, cx);
                    this.pull(e.position, move |this, pull, step, cx| {
                        if step == Step::Move {
                            set(this, pull.at, pull.steps, cx);
                        }
                    });
                }),
            )
            .into_any_element()
    }

    /// Runs the command "Make glass".
    pub fn make_glass(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let ids = self.ed.editable_selection();
        let done = self.ed.make_glass(&ids);
        self.check(done, cx);
    }
}

/// The direction from `mid` to `to`, in whole degrees or in steps of 15.
pub fn angle_to(mid: Point<Pixels>, to: Point<Pixels>, steps: bool) -> Option<f32> {
    let (x, y) = (f32::from(to.x - mid.x), f32::from(to.y - mid.y));
    let step = if steps { 15. } else { 1. };
    (x.hypot(y) > 2.).then(|| ((y.atan2(x).to_degrees() / step).round() * step).rem_euclid(360.))
}
