//! The curve editor of the colour panel. Unlike the plain one it knows curves whose rest is a flat line, such as
//! saturation by hue, shows what they do to the colours, and remembers the point that was touched last.

use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, ElementId, FocusHandle, Hsla, IntoElement, PathBuilder, Pixels, Point, RenderOnce, SharedString, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use vv_core::Value;

use crate::theme::{R_BTN, Theme};
use crate::ui::{
    ARROWS, Arrow, ArrowAdd, ArrowBack, ArrowNext, ArrowRemove, Phase, PointerAt, Track, control_context, curve_at, hsv_to_rgb, move_point, outline,
    pointer_area, to_hsla,
};

/// What a curve is drawn over, and so what its rest looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    /// Brightness in, brightness out. The rest is the diagonal.
    Tone,
    /// Hue in, a change out. The rest is the middle, and both ends meet.
    Hue(Effect),
    /// Brightness in, a change of saturation out.
    Light,
}

/// What a curve over hue changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Hue,
    Saturation,
    Light,
}

pub type Points = Vec<[f64; 2]>;

/// Two ends of a flat curve may not lie further apart than this, or the renderer takes it for a slanted one.
const FLAT: f64 = 0.5;

/// Reads the points from a setting. The untouched value of every curve is the diagonal, also where the rest is flat.
pub fn points(value: &Value, base: Base) -> Points {
    let list = value.list();
    let mut p: Points = list.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    if base != Base::Tone && p.first().zip(p.last()).is_none_or(|(a, b)| (b[1] - a[1]).abs() > FLAT) {
        p = p.iter().map(|q| [q[0], (0.5 + q[1] - q[0]).clamp(0., 1.)]).collect();
    }
    if p.len() < 2 { rest(base) } else { p }
}

pub fn value(points: &[[f64; 2]]) -> Value {
    Value::Vec(points.iter().flatten().map(|v| (v * 1e4).round() / 1e4).collect())
}

/// The curve that changes nothing.
pub fn rest(base: Base) -> Points {
    if base == Base::Tone { vec![[0., 0.], [1., 1.]] } else { vec![[0., 0.5], [1., 0.5]] }
}

/// Moves a point and keeps the rules of the curve.
pub fn shift(points: &mut Points, i: usize, to: [f64; 2], base: Base) {
    move_point(points, i, to);
    let last = points.len() - 1;
    match base {
        Base::Hue(_) if i == 0 || i == last => {
            // Red stands at both ends, so they move together.
            let y = points[i][1];
            (points[0], points[last]) = ([0., y], [1., y]);
        }
        Base::Light if i == 0 || i == last => {
            points[i][0] = if i == 0 { 0. } else { 1. };
            let other = points[last - i][1];
            points[i][1] = points[i][1].clamp(other - FLAT, other + FLAT);
        }
        _ => {}
    }
}

/// Adds a point and says which one it is.
pub fn add(points: &mut Points, at: [f64; 2], base: Base) -> usize {
    let i = points.partition_point(|q| q[0] < at[0]).clamp(1, points.len() - 1);
    points.insert(i, [at[0].clamp(0., 1.), at[1].clamp(0., 1.)]);
    shift(points, i, at, base);
    i
}

/// The widest stretch between two points, and its middle on the curve: where a point from the keyboard goes.
pub fn free_place(points: &[[f64; 2]]) -> [f64; 2] {
    let widest = points.windows(2).max_by(|a, b| (a[1][0] - a[0][0]).total_cmp(&(b[1][0] - b[0][0])));
    let x = widest.map_or(0.5, |w| (w[0][0] + w[1][0]) / 2.);
    [x, curve_at(points, x).clamp(0., 1.)]
}

type OnPoints = Rc<dyn Fn(Points, usize, Phase, &mut Window, &mut App)>;
type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Click adds a point, dragging moves one, double click or dragging it far out removes it. With the keyboard Enter picks
/// the next point, the arrows move it, Insert adds one, Delete takes it out and Backspace sets the curve back.
#[derive(IntoElement)]
pub struct Graph {
    id: ElementId,
    name: SharedString,
    points: Points,
    base: Base,
    behind: Rc<Vec<f32>>,
    picked: Option<usize>,
    focus: (FocusHandle, bool),
    on_change: OnPoints,
    on_pick: OnPick,
}

/// `on_change` gets the points and the one that was touched. `focus` is what [`crate::ui::key_focus`] gives.
pub fn graph(
    id: impl Into<ElementId>,
    points: Points,
    base: Base,
    picked: Option<usize>,
    focus: (FocusHandle, bool),
    on_change: impl Fn(Points, usize, Phase, &mut Window, &mut App) + 'static,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Graph {
    let name = "".into();
    Graph { id: id.into(), name, points, base, behind: Rc::default(), picked, focus, on_change: Rc::new(on_change), on_pick: Rc::new(on_pick) }
}

impl Graph {
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    pub fn histogram(mut self, bars: Rc<Vec<f32>>) -> Self {
        self.behind = bars;
        self
    }
}

const STRIP: f32 = 5.;
/// Between a strip of colours and the graph.
const NEAR: f32 = 5.;
/// One press of an arrow.
const STEP: f64 = 0.01;

/// The graph goes to the edges, as its lines are its frame. The strips of colours take their room above and below.
fn inner(b: Bounds<Pixels>, base: Base) -> Bounds<Pixels> {
    let strips = if base == Base::Tone { 0. } else { STRIP + NEAR };
    Bounds::new(point(b.left(), b.top() + px(strips)), size(b.size.width - px(1.), b.size.height - px(2. * strips + 1.)))
}

/// The colour a curve starts from at `x`, and what it makes of it.
fn colors(base: Base, x: f64, y: f64) -> (Hsla, Hsla) {
    let d = (y - 0.5) as f32;
    let hsv = |h: f32, s: f32, v: f32| {
        let [r, g, b] = hsv_to_rgb(h.rem_euclid(1.), s.clamp(0., 1.), v.clamp(0., 1.));
        to_hsla([r, g, b, 1.])
    };
    let x = x as f32;
    match base {
        Base::Tone => (gpui::black(), gpui::white()),
        Base::Hue(Effect::Hue) => (hsv(x, 0.62, 0.86), hsv(x + d, 0.62, 0.86)),
        Base::Hue(Effect::Saturation) => (hsv(x, 0.62, 0.86), hsv(x, 0.62 * (1. + 2. * d), 0.86)),
        Base::Hue(Effect::Light) => (hsv(x, 0.62, 0.72), hsv(x, 0.62, 0.72 * (1. + 1.6 * d * 0.6))),
        Base::Light => (hsv(0., 0., x), hsv(0.58, 0.5 * (1. + 2. * d), 0.25 + 0.7 * x)),
    }
}

fn paint_strip(b: Bounds<Pixels>, top: Pixels, color: impl Fn(f64) -> Hsla, window: &mut Window) {
    const N: usize = 48;
    let w = b.size.width / N as f32;
    for i in 0..N {
        let (from, to) = (color(i as f64 / N as f64), color((i + 1) as f64 / N as f64));
        let cell = Bounds::new(point(b.left() + w * i as f32, top), size(w + px(0.5), px(STRIP)));
        window.paint_quad(fill(cell, linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.))));
    }
}

fn dot(at: Point<Pixels>, wide: f32, held: bool, t: &Theme, window: &mut Window) {
    let mut round = |d: f32, color: Hsla| window.paint_quad(fill(Bounds::centered_at(at, size(px(d), px(d))), color).corner_radii(px(d / 2.)));
    if held {
        round(wide + 7., t.text);
        round(wide + 4., t.bg);
    } else {
        round(wide + 3., t.bg);
    }
    round(wide, t.text);
}

impl RenderOnce for Graph {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let Graph { id, name, points, base, behind, picked, focus: (focus, by_key), on_change, on_pick } = self;
        /// The points before the drag, the ones now, which one is held, and whether anything changed yet.
        type Held = Option<(Points, Points, usize, bool)>;
        let state = window.use_keyed_state(id.clone(), cx, |_, _| None as Held);
        let (shown, hold) = (points.clone(), focus.clone());
        let (now, last) = (points.clone(), points.len() - 1);
        let at = picked.filter(|i| *i <= last);
        let (go, add_one, take, next, back) = (on_change.clone(), on_change.clone(), on_change.clone(), on_pick.clone(), on_change.clone());
        let (for_add, for_take) = (points.clone(), points.clone());
        div()
            .id(id)
            .relative()
            .size_full()
            .role(gpui::Role::Slider)
            .aria_label(name)
            .key_context(format!("{} {ARROWS}", control_context()).as_str())
            .track_focus(&focus)
            .on_action(move |by: &Arrow, window, cx| {
                let (mut p, i) = (now.clone(), at.unwrap_or(0));
                let to = [p[i][0] + by.x * STEP, p[i][1] + by.y * STEP];
                shift(&mut p, i, to, base);
                go(p, i, Phase::Done, window, cx);
            })
            .on_action(move |_: &ArrowNext, window, cx| next(at.map_or(0, |i| (i + 1) % (last + 1)), window, cx))
            .on_action(move |_: &ArrowAdd, window, cx| {
                let mut p = for_add.clone();
                let i = add(&mut p, free_place(&for_add), base);
                add_one(p, i, Phase::Done, window, cx);
            })
            .on_action(move |_: &ArrowRemove, window, cx| {
                if let Some(i) = at.filter(|i| *i > 0 && *i < last) {
                    let mut p = for_take.clone();
                    p.remove(i);
                    take(p, i - 1, Phase::Done, window, cx);
                }
            })
            .on_action(move |_: &ArrowBack, window, cx| back(rest(Base::Tone), 0, Phase::Done, window, cx))
            .child(
                canvas(
                    |_, _, _| {},
                    move |full, _, window, _| {
                        let b = inner(full, base);
                        if behind.len() > 1 {
                            let mut p = PathBuilder::fill();
                            p.move_to(b.bottom_left());
                            for (i, v) in behind.iter().enumerate() {
                                let x = b.size.width * (i as f32 / (behind.len() - 1) as f32);
                                p.line_to(point(b.left() + x, b.bottom() - b.size.height * v.clamp(0., 1.)));
                            }
                            p.line_to(b.bottom_right());
                            if let Ok(p) = p.build() {
                                window.paint_path(p, t.text.opacity(0.10));
                            }
                        }
                        for i in 0..5 {
                            let k = i as f32 / 4.;
                            let (x, y) = (b.left() + b.size.width * k, b.top() + b.size.height * k);
                            window.paint_quad(fill(Bounds::new(point(x, b.top()), size(px(1.), b.size.height)), t.line));
                            // The rest of a flat curve is its middle.
                            let ink = if base != Base::Tone && i == 2 { t.line2 } else { t.line };
                            window.paint_quad(fill(Bounds::new(point(b.left(), y), size(b.size.width + px(1.), px(1.))), ink));
                        }
                        let at = |x: f64, y: f64| point(b.left() + b.size.width * x as f32, b.bottom() - b.size.height * y as f32);
                        let y_of = |x: f64| curve_at(&shown, x).clamp(0., 1.);
                        if base != Base::Tone {
                            paint_strip(b, full.top(), |x| colors(base, x, y_of(x)).1, window);
                            paint_strip(b, full.bottom() - px(STRIP), |x| colors(base, x, 0.5).0, window);
                        }
                        let mut line = PathBuilder::stroke(px(1.75));
                        line.move_to(at(0., y_of(0.)));
                        for i in 1..=120 {
                            let x = i as f64 / 120.;
                            line.line_to(at(x, y_of(x)));
                        }
                        if let Ok(p) = line.build() {
                            window.paint_path(p, t.text);
                        }
                        for (i, p) in shown.iter().enumerate() {
                            let end = i == 0 || i + 1 == shown.len();
                            dot(at(p[0], p[1]), if end { 7. } else { 10. }, picked == Some(i), &t, window);
                        }
                    },
                )
                .size_full(),
            )
            .child(pointer_area("points", CursorStyle::Crosshair, move |track, window, cx| {
                let place = |p: &PointerAt| {
                    let b = inner(p.bounds, base);
                    [f64::from((p.pos.x - b.left()) / b.size.width), 1. - f64::from((p.pos.y - b.top()) / b.size.height)]
                };
                match track {
                    Track::Down(p) => {
                        window.focus(&hold, cx);
                        let b = inner(p.bounds, base);
                        let far = |q: &[f64; 2]| {
                            let at = point(b.left() + b.size.width * q[0] as f32, b.bottom() - b.size.height * q[1] as f32);
                            (at - p.pos).magnitude()
                        };
                        let near = points.iter().enumerate().map(|(i, q)| (i, far(q))).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, d)| *d < 12.);
                        let mut now = points.clone();
                        match near {
                            Some((i, _)) if p.clicks == 2 && i > 0 && i + 1 < now.len() => {
                                now.remove(i);
                                on_change(now, i - 1, Phase::Done, window, cx);
                            }
                            // A press on a point only picks it. The film changes with the first move.
                            Some((i, _)) => {
                                state.update(cx, |s, _| *s = Some((points.clone(), now, i, false)));
                                on_pick(i, window, cx);
                            }
                            None => {
                                let i = add(&mut now, place(&p), base);
                                state.update(cx, |s, _| *s = Some((points.clone(), now.clone(), i, true)));
                                on_change(now, i, Phase::Live, window, cx);
                            }
                        }
                    }
                    Track::Move(p) | Track::Up(p) => {
                        let up = matches!(track, Track::Up(_));
                        let mut to = place(&p);
                        let next = state.update(cx, |s, _| {
                            let (_, now, i, changed) = s.as_mut()?;
                            if !p.moved() {
                                return changed.then(|| (now.clone(), *i));
                            }
                            *changed = true;
                            // Shift keeps the point on its place from left to right.
                            if p.modifiers.shift {
                                to[0] = now[*i][0];
                            }
                            shift(now, *i, to, base);
                            let mut out = now.clone();
                            let away = !(-0.3..=1.3).contains(&to[1]) && *i > 0 && *i + 1 < out.len();
                            if away {
                                out.remove(*i);
                                return Some((out, *i - 1));
                            }
                            Some((out, *i))
                        });
                        if up {
                            state.update(cx, |s, _| *s = None);
                        }
                        if let Some((now, i)) = next {
                            on_change(now, i, if up { Phase::Done } else { Phase::Live }, window, cx);
                        }
                    }
                    Track::Cancel => {
                        if let Some((before, _, i, true)) = state.update(cx, |s, _| s.take()) {
                            on_change(before, i, Phase::Cancel, window, cx);
                        }
                    }
                }
            }))
            .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUE: Base = Base::Hue(Effect::Saturation);

    #[test]
    fn untouched_curves_rest() {
        let d = Value::Vec(vec![0., 0., 1., 1.]);
        assert_eq!(points(&d, Base::Tone), [[0., 0.], [1., 1.]]);
        assert_eq!(points(&d, HUE), [[0., 0.5], [1., 0.5]]);
        assert_eq!(points(&Value::Vec(vec![0., 0.5, 0.3, 0.7, 1., 0.5]), HUE)[1], [0.3, 0.7]);
    }

    #[test]
    fn red_moves_at_both_ends() {
        let mut p = rest(HUE);
        shift(&mut p, 1, [0.8, 0.9], HUE);
        assert_eq!(p, [[0., 0.9], [1., 0.9]]);
    }

    #[test]
    fn a_flat_curve_never_looks_slanted() {
        let mut p = rest(Base::Light);
        shift(&mut p, 0, [0., 0.], Base::Light);
        shift(&mut p, 1, [1., 1.], Base::Light);
        assert_eq!(p, [[0., 0.], [1., 0.5]]);
        assert_eq!(points(&value(&p), Base::Light), p);
    }

    #[test]
    fn points_stay_in_order() {
        let mut p = rest(Base::Tone);
        assert_eq!(add(&mut p, [0.5, 0.7], Base::Tone), 1);
        assert_eq!(add(&mut p, [0.2, 0.1], Base::Tone), 1);
        shift(&mut p, 1, [0.9, 0.1], Base::Tone);
        assert!(p.windows(2).all(|w| w[0][0] < w[1][0]));
    }

    #[test]
    fn a_point_from_the_keyboard_goes_where_there_is_room() {
        assert_eq!(free_place(&rest(Base::Tone)), [0.5, 0.5]);
        let p = vec![[0., 0.], [0.2, 0.2], [1., 1.]];
        let at = free_place(&p);
        assert!((at[0] - 0.6).abs() < 1e-9 && (at[1] - 0.6).abs() < 0.05, "{at:?}");
    }
}
