//! The colour picker: solid colours, gradients and pictures.

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Div, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
    canvas, div, fill, img, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use vouy_design_core::doc::{Action, Color, GradientStop, ImageScaleMode, Node, NodeKind, Paint, PaintKind, PrototypeDevice, Vec2};

use crate::documents::read_image;
use crate::panels::right::design::precise::{grid_color, set_grid_color};
use crate::panels::right::prototype::{Spot, action_mut, action_of};
use crate::panels::right::{Common, Key, color_in, edit_paints, effect_color, paints};
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// What a colour belongs to: a paint of the selection, a shadow, or the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Fill(u8),
    Stroke(u8),
    /// The color of a shadow or of grain.
    Effect(u8),
    /// A layout grid of a frame.
    Grid(u8),
    /// The second color of grain.
    Second(u8),
    Page,
    /// The value of a variable that is open in the table.
    Variable,
    /// What is around the screen of the prototype.
    Screen,
    /// The colour behind an overlay.
    Veil(Spot),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Field,
    Hue,
    Alpha,
    Stop,
}

pub struct Picker {
    pub target: Target,
    at: Point<Pixels>,
    /// Hue, saturation and value. Kept apart from the colour, which forgets the hue of greys.
    hsv: [f32; 3],
    alpha: f32,
    stop: usize,
    drag: Option<Part>,
    areas: [Bounds<Pixels>; 4],
}

const WIDTH: f32 = 248.;

pub fn to_hsv(c: Color) -> [f32; 3] {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let d = max - min;
    let h = if d <= 0. {
        0.
    } else if max == c.r {
        ((c.g - c.b) / d).rem_euclid(6.)
    } else if max == c.g {
        (c.b - c.r) / d + 2.
    } else {
        (c.r - c.g) / d + 4.
    };
    [h / 6., if max <= 0. { 0. } else { d / max }, max]
}

pub fn from_hsv([h, s, v]: [f32; 3], a: f32) -> Color {
    let f = |n: f32| {
        let k = (n + h * 6.).rem_euclid(6.);
        v - v * s * k.min(4. - k).clamp(0., 1.)
    };
    Color { r: f(5.), g: f(3.), b: f(1.), a }
}

pub fn paint_color(c: Color) -> gpui::Rgba {
    gpui::Rgba { r: c.r, g: c.g, b: c.b, a: c.a }
}

fn stops(kind: &PaintKind) -> Option<&Vec<GradientStop>> {
    match kind {
        PaintKind::LinearGradient { stops, .. }
        | PaintKind::RadialGradient { stops, .. }
        | PaintKind::AngularGradient { stops, .. }
        | PaintKind::DiamondGradient { stops, .. } => Some(stops),
        _ => None,
    }
}

fn stops_mut(kind: &mut PaintKind) -> Option<&mut Vec<GradientStop>> {
    match kind {
        PaintKind::LinearGradient { stops, .. }
        | PaintKind::RadialGradient { stops, .. }
        | PaintKind::AngularGradient { stops, .. }
        | PaintKind::DiamondGradient { stops, .. } => Some(stops),
        _ => None,
    }
}

fn gradient_angle(kind: &PaintKind) -> Option<f32> {
    match kind {
        // The colours of a linear gradient run at a right angle to the line from the first to the third handle.
        PaintKind::LinearGradient { handles: [start, end, side], .. } if start != side => {
            let across = Vec2::new(side.y - start.y, start.x - side.x);
            let ahead = across.x * (end.x - start.x) + across.y * (end.y - start.y);
            let sign = if ahead < 0. { -1. } else { 1. };
            Some((across.y * sign).atan2(across.x * sign).to_degrees().rem_euclid(360.)).filter(|a| a.is_finite())
        }
        PaintKind::LinearGradient { handles, .. }
        | PaintKind::RadialGradient { handles, .. }
        | PaintKind::AngularGradient { handles, .. }
        | PaintKind::DiamondGradient { handles, .. } => {
            let (x, y) = (handles[1].x - handles[0].x, handles[1].y - handles[0].y);
            Some(y.atan2(x).to_degrees().rem_euclid(360.)).filter(|a| a.is_finite())
        }
        _ => None,
    }
}

/// A small sample of a paint. GPUI gradients have two stops, so it shows the first and the last.
pub fn swatch(paint: Option<&Paint>, side: f32, cx: &App) -> Div {
    let t = Theme::get(cx);
    let d = div().size(px(side)).flex_none().rounded(px(5.)).overflow_hidden().border_1().border_color(t.line_strong).bg(gpui::checkerboard(t.line_strong, 3.));
    let ends = |s: &Vec<GradientStop>| Some((s.first()?.color, s.last()?.color));
    let inner = div().size_full().rounded(px(4.));
    match paint.map(|p| &p.kind) {
        Some(PaintKind::Solid(c)) => d.child(inner.bg(paint_color(*c))),
        Some(PaintKind::Image { .. }) => d.flex().items_center().justify_center().bg(t.selected).child(ui::icon("image", side * 0.7, t.soft)),
        Some(kind) => match stops(kind).and_then(ends) {
            Some((a, b)) => d.child(inner.bg(linear_gradient(
                if matches!(kind, PaintKind::LinearGradient { .. }) { gradient_angle(kind).unwrap_or(0.) + 90. } else { 90. },
                linear_color_stop(paint_color(a), 0.),
                linear_color_stop(paint_color(b), 1.),
            ))),
            None => d,
        },
        None => d,
    }
}

impl Workspace {
    pub fn paint_of(&self, target: Target) -> Option<Paint> {
        let of = |f: &dyn Fn(&Node) -> Option<Paint>| match self.common(f) {
            Common::One(p) => Some(p),
            _ => None,
        };
        match target {
            Target::Page => Some(Paint::solid(self.page_color())),
            Target::Variable => self.open_color().map(Paint::solid),
            Target::Screen => Some(Paint::solid(self.ed.doc.prototype_device.background.unwrap_or(Color::BLACK))),
            Target::Veil(spot) => match action_of(&self.open_link()?.2, spot)? {
                Action::OpenOverlay { background, .. } => background.map(Paint::solid),
                _ => None,
            },
            Target::Fill(i) => of(&|n| paints(n, false).get(i as usize).cloned()),
            Target::Stroke(i) => of(&|n| paints(n, true).get(i as usize).cloned()),
            Target::Grid(i) => of(&|n| Some(Paint::solid(grid_color(n.kind.frame_props()?.grids.get(i as usize)?)))),
            Target::Effect(i) => of(&|n| color_in(n, i, false).map(Paint::solid)),
            Target::Second(i) => of(&|n| color_in(n, i, true).map(Paint::solid)),
        }
    }

    /// The colour of a plain paint. `None` for gradients and pictures.
    pub fn color_of(&self, target: Target) -> Option<Color> {
        match self.paint_of(target)?.kind {
            PaintKind::Solid(c) => Some(c),
            _ => None,
        }
    }

    fn edit_paint(&mut self, target: Target, live: bool, cx: &mut Context<Self>, f: impl Fn(&mut Paint)) {
        if target == Target::Variable {
            self.edit_open_color(live, cx, f);
            return;
        }
        self.end_text(cx);
        if matches!(target, Target::Screen | Target::Veil(_)) {
            // These are no paints of a layer, but they are edited in the same way.
            self.ed.cancel_live();
            let Some(mut p) = self.paint_of(target) else { return };
            f(&mut p);
            if let PaintKind::Solid(c) = p.kind {
                match target {
                    Target::Veil(spot) => self.live_veil(spot, c),
                    _ => {
                        let device = PrototypeDevice { background: Some(c.with_alpha(1.)), ..self.ed.doc.prototype_device.clone() };
                        let _ = self.ed.preview_prototype_device(device);
                    }
                }
            }
            if !live {
                self.ed.commit_live();
            }
            cx.notify();
            return;
        }
        let ids = if target == Target::Page { vec![self.ed.page()] } else { self.ed.editable_selection() };
        self.live(&ids, |n| match target {
            Target::Variable | Target::Screen | Target::Veil(_) => {}
            Target::Page => {
                if let NodeKind::Page { background } = &mut n.kind {
                    let mut p = Paint::solid(*background);
                    f(&mut p);
                    if let PaintKind::Solid(c) = p.kind {
                        *background = c.with_alpha(1.);
                    }
                }
            }
            Target::Fill(i) | Target::Stroke(i) => edit_paints(n, matches!(target, Target::Stroke(_)), |list| {
                if let Some(p) = list.get_mut(i as usize) {
                    f(p);
                }
            }),
            Target::Grid(i) => {
                if let Some(grid) = n.kind.frame_props_mut().and_then(|f| f.grids.get_mut(i as usize)) {
                    let mut p = Paint::solid(grid_color(grid));
                    f(&mut p);
                    if let PaintKind::Solid(c) = p.kind {
                        set_grid_color(grid, c);
                    }
                }
            }
            Target::Effect(i) | Target::Second(i) => {
                if let Some(color) = n.effects.get_mut(i as usize).and_then(|e| effect_color(e, matches!(target, Target::Second(_)))) {
                    let mut p = Paint::solid(*color);
                    f(&mut p);
                    if let PaintKind::Solid(c) = p.kind {
                        *color = c;
                    }
                }
            }
        });
        if !live {
            self.ed.commit_live();
        }
        cx.notify();
    }

    pub fn live_veil(&mut self, spot: Spot, color: Color) {
        self.drag_link(|r| {
            if let Some(Action::OpenOverlay { background, .. }) = action_mut(r, spot) {
                *background = Some(color);
            }
        });
    }

    /// Sets a plain colour. Without `with_alpha` the opacity stays as it is.
    pub fn set_color(&mut self, target: Target, color: Color, with_alpha: bool, live: bool, cx: &mut Context<Self>) {
        self.edit_paint(target, live, cx, |p| {
            let a = match &p.kind {
                PaintKind::Solid(c) if !with_alpha => c.a,
                _ => color.a,
            };
            p.kind = PaintKind::Solid(color.with_alpha(a));
            if with_alpha {
                p.opacity = 1.;
            }
        });
        if let Some(picker) = self.picker.as_mut().filter(|p| p.target == target && p.drag.is_none()) {
            picker.hsv = keep_hue(picker.hsv, color);
        }
    }

    pub fn open_picker(&mut self, target: Target, at: Point<Pixels>, cx: &mut Context<Self>) {
        // The glass gives back the picker that it was opened from, and this one takes its place.
        if self.end_dropper(cx) {
            self.picker = None;
        }
        if self.picker.take().is_some_and(|p| p.target == target) {
            cx.notify();
            return;
        }
        self.end_text(cx);
        self.menu = None;
        let mut picker = Picker { target, at, hsv: [0.; 3], alpha: 1., stop: 0, drag: None, areas: Default::default() };
        if let Some(c) = self.picked_color(&picker) {
            (picker.hsv, picker.alpha) = (to_hsv(c), c.a);
        }
        self.picker = Some(picker);
        cx.notify();
    }

    fn picked_color(&self, picker: &Picker) -> Option<Color> {
        let paint = self.paint_of(picker.target)?;
        match &paint.kind {
            PaintKind::Solid(c) => Some(*c),
            kind => stops(kind)?.get(picker.stop).map(|s| s.color),
        }
    }

    pub fn picked_hex(&self) -> Option<String> {
        Some(self.picked_color(self.picker.as_ref()?)?.to_hex())
    }

    pub fn picker_color(&self) -> Option<Color> {
        self.picker.as_ref().map(|p| from_hsv(p.hsv, 1.))
    }

    pub fn pick_color(&mut self, color: Color, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.picker {
            picker.hsv = keep_hue(picker.hsv, color);
            self.apply_pick(cx);
        }
    }

    pub fn pick_hex(&mut self, color: Color, with_alpha: bool, cx: &mut Context<Self>) {
        if with_alpha && let Some(picker) = &mut self.picker {
            picker.alpha = color.a;
        }
        self.pick_color(color, cx);
    }

    /// Shows the colour of the document in the picker again after a preview was taken back.
    pub fn reread_pick(&mut self) {
        let Some(picker) = &self.picker else { return };
        let (target, stop) = (picker.target, picker.stop);
        if let (Some(c), Some(picker)) = (self.picked_color(picker), &mut self.picker)
            && (picker.target, picker.stop) == (target, stop)
        {
            (picker.hsv, picker.alpha) = (keep_hue(picker.hsv, c), c.a);
        }
    }

    pub fn pick_alpha(&mut self, alpha: f32, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.picker {
            picker.alpha = alpha.clamp(0., 1.);
            self.apply_pick(cx);
        }
    }

    fn apply_pick(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &self.picker else { return };
        let (target, stop) = (picker.target, picker.stop);
        let color = from_hsv(picker.hsv, picker.alpha);
        self.edit_paint(target, true, cx, |p| match stops_mut(&mut p.kind) {
            Some(stops) => {
                if let Some(s) = stops.get_mut(stop) {
                    s.color = color;
                }
            }
            None => p.kind = PaintKind::Solid(color),
        });
    }

    fn picker_down(&mut self, part: Part, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.ed.commit_live();
        if part == Part::Stop {
            self.stop_down(at, cx);
        }
        if let Some(picker) = &mut self.picker {
            picker.drag = Some(part);
        }
        if part != Part::Stop {
            self.picker_move(at, cx);
        }
    }

    /// Takes the stop under the pointer, or adds one there.
    fn stop_down(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(picker) = &self.picker else { return };
        let Some(list) = self.paint_of(picker.target).and_then(|p| stops(&p.kind).cloned()) else { return };
        let (pos, _) = share(picker.areas[3], at);
        let reach = 8. / f32::from(picker.areas[3].size.width).max(1.);
        let near = list.iter().enumerate().min_by(|a, b| (a.1.pos - pos).abs().total_cmp(&(b.1.pos - pos).abs()));
        let (target, stop) = match near {
            Some((i, s)) if (s.pos - pos).abs() <= reach => (picker.target, i),
            _ => {
                let target = picker.target;
                let stop = list.iter().filter(|s| s.pos <= pos).count();
                let color = color_at(&list, pos);
                self.edit_paint(target, false, cx, |p| {
                    if let Some(stops) = stops_mut(&mut p.kind) {
                        stops.insert(stop.min(stops.len()), GradientStop { pos, color });
                    }
                });
                (target, stop)
            }
        };
        self.choose_stop(target, stop);
    }

    fn choose_stop(&mut self, target: Target, stop: usize) {
        let color = self.paint_of(target).and_then(|p| stops(&p.kind)?.get(stop).map(|s| s.color));
        if let (Some(picker), Some(c)) = (&mut self.picker, color) {
            picker.stop = stop;
            (picker.hsv, picker.alpha) = (keep_hue(picker.hsv, c), c.a);
        }
    }

    fn picker_move(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.picker else { return };
        let Some(part) = picker.drag else { return };
        let (x, y) = share(picker.areas[part as usize], at);
        match part {
            Part::Field => (picker.hsv[1], picker.hsv[2]) = (x, 1. - y),
            Part::Hue => picker.hsv[0] = along(picker.areas[part as usize], at).min(0.9999),
            Part::Alpha => picker.alpha = (along(picker.areas[part as usize], at) * 100.).round() / 100.,
            Part::Stop => {
                let (target, stop) = (picker.target, picker.stop);
                self.edit_paint(target, true, cx, |p| {
                    if let Some(stops) = stops_mut(&mut p.kind) {
                        let low = stop.checked_sub(1).and_then(|i| stops.get(i)).map_or(0., |s| s.pos);
                        let high = stops.get(stop + 1).map_or(1., |s| s.pos);
                        if let Some(s) = stops.get_mut(stop) {
                            s.pos = x.clamp(low, high.max(low));
                        }
                    }
                });
                return;
            }
        }
        self.apply_pick(cx);
    }

    fn picker_up(&mut self, cx: &mut Context<Self>) {
        if self.picker.as_mut().and_then(|p| p.drag.take()).is_some() {
            self.ed.commit_live();
            cx.notify();
        }
    }

    /// Turns the paint into another kind and keeps its colours where it can.
    fn set_kind(&mut self, kind: u8, cx: &mut Context<Self>) {
        let Some(picker) = &self.picker else { return };
        let (target, base) = (picker.target, from_hsv(picker.hsv, picker.alpha));
        self.edit_paint(target, false, cx, |p| {
            let list =
                stops(&p.kind).cloned().unwrap_or_else(|| vec![GradientStop { pos: 0., color: base }, GradientStop { pos: 1., color: base.with_alpha(0.) }]);
            let (mid, right, down) = (Vec2::new(0.5, 0.5), Vec2::new(1., 0.5), Vec2::new(0.5, 1.));
            p.kind = match kind {
                0 => PaintKind::Solid(list.first().map_or(base, |s| s.color)),
                1 => PaintKind::LinearGradient { handles: [Vec2::new(0.5, 0.), down, Vec2::new(0., 0.)], stops: list },
                2 => PaintKind::RadialGradient { handles: [mid, down, right], stops: list },
                _ => PaintKind::AngularGradient { handles: [mid, down, right], stops: list },
            };
        });
        self.choose_stop(target, 0);
    }

    /// Points a gradient in a direction, in degrees clockwise from the right.
    fn turn_gradient(&mut self, angle: f32, cx: &mut Context<Self>) {
        let Some(target) = self.picker.as_ref().map(|p| p.target) else { return };
        // The preview starts from the paint before the drag, so the turn is measured from that one.
        self.ed.cancel_live();
        let Some(before) = self.paint_of(target).and_then(|p| gradient_angle(&p.kind)) else { return };
        let (sin, cos) = (angle - before).to_radians().sin_cos();
        self.edit_paint(target, true, cx, |p| {
            let (PaintKind::LinearGradient { handles, .. }
            | PaintKind::RadialGradient { handles, .. }
            | PaintKind::AngularGradient { handles, .. }
            | PaintKind::DiamondGradient { handles, .. }) = &mut p.kind
            else {
                return;
            };
            for h in handles {
                let (x, y) = (h.x - 0.5, h.y - 0.5);
                *h = Vec2::new(0.5 + x * cos - y * sin, 0.5 + x * sin + y * cos);
            }
        });
    }

    fn remove_stop(&mut self, cx: &mut Context<Self>) {
        let Some((target, stop)) = self.picker.as_ref().map(|p| (p.target, p.stop)) else { return };
        self.edit_paint(target, false, cx, |p| {
            if let Some(stops) = stops_mut(&mut p.kind)
                && stops.len() > 2
                && stop < stops.len()
            {
                stops.remove(stop);
            }
        });
        self.choose_stop(target, stop.saturating_sub(1));
    }

    fn picker_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "delete" | "backspace" => self.remove_stop(cx),
            _ => self.menu_key(e, window, cx),
        }
    }

    pub fn set_image(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let Some(target) = self.picker.as_ref().map(|p| p.target) else { return };
        let added = self.ed.add_image(bytes);
        if let Some(info) = self.check(added, cx) {
            self.edit_paint(target, false, cx, |p| {
                p.kind = PaintKind::Image { image_ref: info.hash.clone(), scale_mode: ImageScaleMode::Fill, props: Default::default() }
            });
        }
    }

    pub fn picker_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let target = self.picker.as_ref()?.target;
        let Some(paint) = self.paint_of(target) else {
            self.picker = None;
            return None;
        };
        let t = Theme::get(cx);
        let hex = self.picked_hex().unwrap_or_default();
        let hex = self.field(Key::PickerHex, &hex, window, cx);
        let picker = self.picker.as_ref()?;
        let percent = format!("{}", (picker.alpha * 100.).round());
        let alpha = self.field(Key::PickerAlpha, &percent, window, cx);
        let picker = self.picker.as_ref()?;
        let (hsv, a, stop, at) = (picker.hsv, picker.alpha, picker.stop, picker.at);

        let kind = match &paint.kind {
            PaintKind::Solid(_) => 0u8,
            PaintKind::LinearGradient { .. } => 1,
            PaintKind::RadialGradient { .. } => 2,
            PaintKind::AngularGradient { .. } | PaintKind::DiamondGradient { .. } => 3,
            PaintKind::Image { .. } => 4,
        };
        let paintable = matches!(target, Target::Fill(_) | Target::Stroke(_));
        let kinds = paintable.then(|| {
            let mut tabs = vec![(0u8, "Solid"), (1, "Linear"), (2, "Radial"), (3, "Angle")];
            if matches!(target, Target::Fill(_)) {
                tabs.push((4, "Image"));
            }
            div().flex().justify_between().children(tabs.into_iter().map(|(k, name)| {
                ui::word(name, name, k == kind, cx).px(px(6.)).on_click(cx.listener(move |this, _, window, cx| {
                    if k == 4 {
                        this.ask_fill_image(window, cx);
                    } else if k != kind {
                        this.set_kind(k, cx);
                    }
                }))
            }))
        });

        let area = |part: Part, height: f32, cx: &mut Context<Self>| {
            let entity = cx.entity();
            ui::stop(div().id(("part", part as usize)))
                .relative()
                .w_full()
                .h(px(height))
                .cursor_crosshair()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.picker_down(part, e.position, cx)))
                .child(
                    canvas(
                        move |bounds, _, cx| {
                            entity.update(cx, |this, _| {
                                if let Some(p) = &mut this.picker {
                                    p.areas[part as usize] = bounds;
                                }
                            });
                            bounds
                        },
                        move |_, bounds, window, _| match part {
                            Part::Field => paint_field(bounds, hsv, window),
                            Part::Hue => paint_hue(bounds, hsv[0], window),
                            Part::Alpha => paint_alpha(bounds, from_hsv(hsv, 1.), a, t.line_strong, window),
                            Part::Stop => {}
                        },
                    )
                    .size_full(),
                )
        };

        let mut body = div().w_full().p(px(5.)).flex().flex_col().gap(px(9.)).children(kinds);
        if let Some(list) = stops(&paint.kind) {
            let marks = list.iter().enumerate().map(|(i, s)| {
                div()
                    .absolute()
                    .top(px(1.))
                    .left(gpui::relative(s.pos))
                    .ml(px(-6.))
                    .size(px(12.))
                    .rounded(px(3.))
                    .border_2()
                    .border_color(if i == stop { t.text } else { gpui::white() })
                    .bg(paint_color(s.color.with_alpha(1.)))
            });
            let bars = list.windows(2).map(|w| {
                div().h_full().flex_none().w(gpui::relative((w[1].pos - w[0].pos).max(0.))).bg(linear_gradient(
                    90.,
                    linear_color_stop(paint_color(w[0].color), 0.),
                    linear_color_stop(paint_color(w[1].color), 1.),
                ))
            });
            let lead = list.first().map_or(0., |s| s.pos);
            let bar = div()
                .absolute()
                .inset_0()
                .rounded(px(5.))
                .overflow_hidden()
                .flex()
                .child(div().flex_none().w(gpui::relative(lead)))
                .children(bars.collect::<Vec<_>>());
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().flex_1().px(px(6.)).child(area(Part::Stop, 14., cx).child(bar).children(marks.collect::<Vec<_>>())))
                    .child(
                        ui::tool("stop-remove", "minus", false, list.len() > 2, cx)
                            .tip("Remove this color")
                            .on_click(cx.listener(|this, _, _, cx| this.remove_stop(cx))),
                    )
                    .child(ui::dial("gradient-angle", gradient_angle(&paint.kind), 26., |this, angle, cx| this.turn_gradient(angle, cx), cx).tip("Direction")),
            );
        }
        if let PaintKind::Image { image_ref, scale_mode, .. } = &paint.kind {
            let mode = *scale_mode;
            let picture = self.thumbnail(image_ref);
            let modes = [(ImageScaleMode::Fill, "Fill"), (ImageScaleMode::Fit, "Fit"), (ImageScaleMode::Tile, "Tile")].map(|(m, name)| {
                ui::word(name, name, m == mode, cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_paint(target, false, cx, |p| {
                        if let PaintKind::Image { scale_mode, .. } = &mut p.kind {
                            *scale_mode = m;
                        }
                    })
                }))
            });
            body = body
                .child(
                    div()
                        .h(px(130.))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .bg(t.field)
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(picture.map(|image| img(image).max_w_full().max_h_full().object_fit(gpui::ObjectFit::Contain))),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(2.))
                        .children(modes)
                        .child(div().flex_1())
                        .child(ui::word("image-replace", "Replace", false, cx).on_click(cx.listener(|this, _, window, cx| this.ask_fill_image(window, cx)))),
                );
        } else {
            let extras = self.picker_extras(target, cx);
            let used = self.used_colors();
            let hex = ui::field_box("hex-field", cx).gap(px(4.)).child(div().text_color(t.faint).child("#")).child(hex);
            let alpha = ui::field_box("alpha-field", cx)
                .gap(px(4.))
                .flex_none()
                .w(px(62.))
                .child(alpha)
                .child(div().text_size(px(11.5)).text_color(t.faint).child("%"));
            body = body
                .child(area(Part::Field, 140., cx))
                .child(area(Part::Hue, 14., cx))
                .when(target != Target::Page, |d| d.child(area(Part::Alpha, 14., cx)))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(hex)
                        .when(target != Target::Page, |d| d.child(alpha))
                        .child(self.dropper_button(cx))
                        .children(self.picker_variable(target, cx)),
                )
                .children(extras)
                .when(!used.is_empty(), |d| {
                    d.child(div().flex().flex_wrap().gap(px(5.)).children(used.into_iter().enumerate().map(|(i, c)| {
                        ui::stop(swatch(Some(&Paint::solid(c)), 18., cx).id(("used", i))).cursor_pointer().tip(format!("#{}", c.to_hex())).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(p) = &mut this.picker {
                                    p.alpha = c.a;
                                }
                                this.pick_color(c, cx);
                                this.ed.commit_live();
                            }),
                        )
                    })))
                });
        }
        let entity = cx.entity();
        let watch = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moved = entity.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        moved.update(cx, |this, cx| {
                            if this.picker.as_ref().is_some_and(|p| p.drag.is_some()) {
                                if e.pressed_button.is_some() { this.picker_move(e.position, cx) } else { this.picker_up(cx) }
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        entity.update(cx, |this, cx| this.picker_up(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0();
        // Next to the panel it was opened from, so that both can be used. From the bar it opens under the pointer.
        let panel = self.area.right() - px(self.panel_width(false) + ui::GAP);
        let in_panel = self.shows(false) && at.x > panel;
        let table = target == Target::Variable && self.shows(true);
        let left = if table {
            px(self.panel_width(true) + 2. * ui::GAP)
        } else if in_panel {
            panel - px(WIDTH + ui::GAP)
        } else {
            at.x - px(WIDTH / 2.)
        };
        let place = point(left, if in_panel || table { at.y - px(20.) } else { at.y + px(26.) });
        let over = self.menu.is_none().then(|| self.over.clone());
        let close = |this: &mut Self, _: &mut Context<Self>| {
            this.ed.commit_live();
            this.picker = None;
        };
        Some(ui::popover(
            "picker",
            ui::Place::At(place, gpui::Anchor::TopLeft),
            gpui::size(px(WIDTH), self.area.size.height),
            body.child(watch),
            over.as_ref(),
            &self.scrolls.picker.clone(),
            close,
            Self::picker_key,
            cx,
        ))
    }

    /// The plain colours of this document, the most used first.
    fn used_colors(&mut self) -> Vec<Color> {
        let state = self.ed.state();
        if let Some((at, list)) = &self.palette
            && *at == state
        {
            return list.clone();
        }
        const MOST: usize = 64;
        let mut counts: Vec<(Color, usize)> = Vec::new();
        for node in self.ed.doc.nodes.values() {
            for p in paints(node, false).iter().chain(paints(node, true)) {
                if let PaintKind::Solid(c) = p.kind {
                    match counts.iter().position(|(have, _)| *have == c) {
                        Some(i) => counts[i].1 += 1,
                        None if counts.len() < MOST => counts.push((c, 1)),
                        None => {}
                    }
                }
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_hex().cmp(&b.0.to_hex())));
        let list: Vec<Color> = counts.into_iter().take(18).map(|(c, _)| c).collect();
        self.palette = Some((state, list.clone()));
        list
    }

    fn thumbnail(&mut self, key: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
        if let Some((have, image)) = &self.thumb
            && have == key
        {
            return Some(image.clone());
        }
        let bytes = self.ed.doc.images.get(key)?;
        let small = image::load_from_memory(bytes).ok()?.thumbnail(440, 260).to_rgba8();
        let (w, h) = small.dimensions();
        let mut pixels = small.into_raw();
        vouy_design_core::kernel::swap_red_blue(&mut pixels);
        let picture = std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(image::RgbaImage::from_raw(w, h, pixels)?)]));
        self.thumb = Some((key.to_string(), picture.clone()));
        Some(picture)
    }

    pub fn use_fill_image(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        match read_image(path) {
            Ok(bytes) => self.set_image(bytes, cx),
            Err(e) => self.say(e.to_string(), true, cx),
        }
    }
}

/// The knob of the bars for hue and opacity.
const KNOB: f32 = 14.;

/// Greys and black have no hue of their own, so the last one stays.
fn keep_hue(old: [f32; 3], c: Color) -> [f32; 3] {
    let [h, s, v] = to_hsv(c);
    [if s == 0. || v == 0. { old[0] } else { h }, if v == 0. { old[1] } else { s }, v]
}

fn share(area: Bounds<Pixels>, at: Point<Pixels>) -> (f32, f32) {
    let part = |v: Pixels, len: Pixels| (f32::from(v) / f32::from(len).max(1.)).clamp(0., 1.);
    (part(at.x - area.origin.x, area.size.width), part(at.y - area.origin.y, area.size.height))
}

/// How far a point is along a bar with a round knob, which stays inside the bar.
fn along(bar: Bounds<Pixels>, at: Point<Pixels>) -> f32 {
    share(bar.inset(px(KNOB / 2.)), at).0
}

/// The place of the knob, the other way around.
fn knob_at(bar: Bounds<Pixels>, part: f32) -> Point<Pixels> {
    point(bar.left() + px(KNOB / 2.) + (bar.size.width - px(KNOB)) * part, bar.center().y)
}

fn color_at(stops: &[GradientStop], pos: f32) -> Color {
    let after = stops.iter().position(|s| s.pos >= pos);
    match after {
        None => stops.last().map_or(Color::BLACK, |s| s.color),
        Some(0) => stops[0].color,
        Some(i) => {
            let (a, b) = (stops[i - 1], stops[i]);
            let k = (pos - a.pos) / (b.pos - a.pos).max(1e-6);
            let m = |x: f32, y: f32| x + (y - x) * k;
            Color { r: m(a.color.r, b.color.r), g: m(a.color.g, b.color.g), b: m(a.color.b, b.color.b), a: m(a.color.a, b.color.a) }
        }
    }
}

fn paint_field(b: Bounds<Pixels>, hsv: [f32; 3], window: &mut Window) {
    let hue = paint_color(from_hsv([hsv[0], 1., 1.], 1.));
    let clear = gpui::hsla(0., 0., 0., 0.);
    window.paint_quad(fill(b, linear_gradient(90., linear_color_stop(gpui::white(), 0.), linear_color_stop(hue, 1.))).corner_radii(px(8.)));
    window.paint_quad(fill(b, linear_gradient(180., linear_color_stop(clear, 0.), linear_color_stop(gpui::black(), 1.))).corner_radii(px(8.)));
    let at = point(b.left() + b.size.width * hsv[1], b.top() + b.size.height * (1. - hsv[2]));
    ring(at, 12., paint_color(from_hsv(hsv, 1.)).into(), window);
}

fn paint_hue(b: Bounds<Pixels>, hue: f32, window: &mut Window) {
    let step = b.size.width / 6.;
    for i in 0..6 {
        let stop = |k: i32| paint_color(from_hsv([k as f32 / 6., 1., 1.], 1.));
        let part = Bounds::new(point(b.left() + step * i as f32, b.top() + px(2.)), size(step + px(0.5), b.size.height - px(4.)));
        let end = |on: bool| if on { part.size.height / 2. } else { px(0.) };
        let round = gpui::Corners { top_left: end(i == 0), bottom_left: end(i == 0), top_right: end(i == 5), bottom_right: end(i == 5) };
        window.paint_quad(fill(part, linear_gradient(90., linear_color_stop(stop(i), 0.), linear_color_stop(stop(i + 1), 1.))).corner_radii(round));
    }
    ring(knob_at(b, hue), KNOB, paint_color(from_hsv([hue, 1., 1.], 1.)).into(), window);
}

fn paint_alpha(b: Bounds<Pixels>, color: Color, a: f32, check: gpui::Hsla, window: &mut Window) {
    let bar = Bounds::new(point(b.left(), b.top() + px(2.)), size(b.size.width, b.size.height - px(4.)));
    window.paint_quad(fill(bar, gpui::checkerboard(check, 4.)).corner_radii(bar.size.height / 2.));
    let color_over = linear_gradient(90., linear_color_stop(paint_color(color.with_alpha(0.)), 0.), linear_color_stop(paint_color(color), 1.));
    window.paint_quad(fill(bar, color_over).corner_radii(bar.size.height / 2.));
    ring(knob_at(b, a), KNOB, paint_color(color).into(), window);
}

fn ring(at: Point<Pixels>, side: f32, color: gpui::Hsla, window: &mut Window) {
    let b = Bounds::new(point(at.x - px(side / 2.), at.y - px(side / 2.)), size(px(side), px(side)));
    window.paint_quad(fill(b, color).corner_radii(px(side / 2.)).border_widths(px(2.)).border_color(gpui::white()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_way_to_hue_and_back() {
        for hex in ["FF0000", "00FF00", "0000FF", "808080", "1A73E8", "FFFFFF", "000000", "D9A441"] {
            let c = Color::from_hex(hex).unwrap();
            assert_eq!(from_hsv(to_hsv(c), 1.).to_hex(), hex);
        }
        assert_eq!(keep_hue([0.4, 0.5, 0.5], Color::BLACK), [0.4, 0.5, 0.]);
        assert_eq!(keep_hue([0.4, 0.5, 0.5], Color::WHITE)[0], 0.4);
    }

    #[test]
    fn the_knob_of_a_bar_stays_inside_it() {
        let bar = Bounds::new(point(px(20.), px(5.)), size(px(200.), px(14.)));
        for part in [0., 0.25, 1.] {
            let at = knob_at(bar, part);
            assert!(at.x >= bar.left() + px(7.) && at.x <= bar.right() - px(7.));
            assert!((along(bar, at) - part).abs() < 1e-4);
        }
        assert_eq!((along(bar, bar.origin), along(bar, bar.bottom_right())), (0., 1.));
    }

    #[test]
    fn new_stops_take_the_color_that_was_there() {
        let list = [GradientStop { pos: 0., color: Color::BLACK }, GradientStop { pos: 1., color: Color::WHITE }];
        assert_eq!(color_at(&list, 0.5).to_hex(), "808080");
        assert_eq!(color_at(&list, 0.).to_hex(), "000000");
    }
}
