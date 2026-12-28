//! Two small graphs that can be dragged: a tone curve through any number of points, and the ease between two keyframes.

use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, ElementId, Hsla, IntoElement, PathBuilder, Pixels, Point, RenderOnce, Window, canvas, div, fill, point, prelude::*, px, size,
};

use super::{Phase, Track, pointer_area};
use crate::theme::{R_FIELD, Theme};

/// The slope at every point of a curve that never overshoots its points (Fritsch and Carlson).
fn slopes(p: &[[f64; 2]]) -> Vec<f64> {
    let n = p.len();
    if n < 2 {
        return vec![0.; n];
    }
    let d: Vec<f64> = p.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]).max(1e-6)).collect();
    let mut m: Vec<f64> = (0..n)
        .map(|i| {
            if i == 0 {
                d[0]
            } else if i == n - 1 {
                d[n - 2]
            } else if d[i - 1] * d[i] <= 0. {
                0.
            } else {
                (d[i - 1] + d[i]) / 2.
            }
        })
        .collect();
    for i in 0..n - 1 {
        if d[i] == 0. {
            (m[i], m[i + 1]) = (0., 0.);
            continue;
        }
        let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
        let s = a * a + b * b;
        if s > 9. {
            let k = 3. / s.sqrt();
            (m[i], m[i + 1]) = (k * a * d[i], k * b * d[i]);
        }
    }
    m
}

/// The height of a smooth curve through `points`, which are sorted by x.
pub fn curve_at(points: &[[f64; 2]], x: f64) -> f64 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return x };
    if x <= first[0] {
        return first[1];
    }
    if x >= last[0] {
        return last[1];
    }
    let m = slopes(points);
    let i = points.partition_point(|p| p[0] <= x) - 1;
    let (a, b) = (points[i], points[i + 1]);
    let h = (b[0] - a[0]).max(1e-6);
    let t = (x - a[0]) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2. * t3 - 3. * t2 + 1.) * a[1] + (t3 - 2. * t2 + t) * h * m[i] + (3. * t2 - 2. * t3) * b[1] + (t3 - t2) * h * m[i + 1]
}

type OnPoints = Rc<dyn Fn(Vec<[f64; 2]>, Phase, &mut Window, &mut App)>;

/// A curve from 0 to 1 in both directions. Click adds a point, dragging moves one, double click or dragging it out
/// removes it. It fills the size it is given.
#[derive(IntoElement)]
pub struct CurveEditor {
    id: ElementId,
    points: Vec<[f64; 2]>,
    color: Option<Hsla>,
    behind: Vec<f32>,
    on_change: OnPoints,
}

pub fn curve_editor(id: impl Into<ElementId>, points: Vec<[f64; 2]>, on_change: impl Fn(Vec<[f64; 2]>, Phase, &mut Window, &mut App) + 'static) -> CurveEditor {
    CurveEditor { id: id.into(), points, color: None, behind: vec![], on_change: Rc::new(on_change) }
}

impl CurveEditor {
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// A histogram behind the curve, each bar from 0 to 1.
    pub fn histogram(mut self, bars: Vec<f32>) -> Self {
        self.behind = bars;
        self
    }
}

const INSET: f32 = 8.;

fn inner(b: Bounds<Pixels>) -> Bounds<Pixels> {
    b.dilate(px(-INSET))
}

fn grid(b: Bounds<Pixels>, t: &Theme, window: &mut Window) {
    for i in 1..4 {
        let k = i as f32 / 4.;
        window.paint_quad(fill(Bounds::new(point(b.left() + b.size.width * k, b.top()), size(px(1.), b.size.height)), t.line));
        window.paint_quad(fill(Bounds::new(point(b.left(), b.top() + b.size.height * k), size(b.size.width, px(1.))), t.line));
    }
}

fn dot(at: Point<Pixels>, color: Hsla, held: bool, t: &Theme, window: &mut Window) {
    let d = if held { 12. } else { 9. };
    window.paint_quad(fill(Bounds::centered_at(at, size(px(d + 3.), px(d + 3.))), t.stage).corner_radii(px((d + 3.) / 2.)));
    window.paint_quad(fill(Bounds::centered_at(at, size(px(d), px(d))), color).corner_radii(px(d / 2.)));
}

/// Moves point `i` to `to` but keeps it between its neighbours. The ends stay at the sides.
pub fn move_point(points: &mut [[f64; 2]], i: usize, to: [f64; 2]) {
    const APART: f64 = 0.01;
    let n = points.len();
    let x = match i {
        0 => to[0].clamp(0., points.get(1).map_or(1., |p| p[0] - APART)),
        _ if i == n - 1 => to[0].clamp(points[i - 1][0] + APART, 1.),
        _ => to[0].clamp(points[i - 1][0] + APART, points[i + 1][0] - APART),
    };
    points[i] = [x, to[1].clamp(0., 1.)];
}

impl RenderOnce for CurveEditor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let CurveEditor { id, points, color, behind, on_change } = self;
        let color = color.unwrap_or(t.text);
        /// The points before the drag, the ones now, and which one is held.
        type Held = Option<(Vec<[f64; 2]>, Vec<[f64; 2]>, usize)>;
        let state = window.use_keyed_state(id.clone(), cx, |_, _| None as Held);
        let held = state.read(cx).as_ref().map(|s| s.2);
        let shown = points.clone();
        div()
            .id(id)
            .relative()
            .size_full()
            .rounded(R_FIELD)
            .bg(t.stage)
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let b = inner(b);
                        if !behind.is_empty() {
                            let w = b.size.width / behind.len() as f32;
                            for (i, v) in behind.iter().enumerate() {
                                let high = b.size.height * v.clamp(0., 1.);
                                window.paint_quad(fill(Bounds::new(point(b.left() + w * i as f32, b.bottom() - high), size(w, high)), t.text.opacity(0.07)));
                            }
                        }
                        grid(b, &t, window);
                        let at = |x: f64, y: f64| point(b.left() + b.size.width * x as f32, b.bottom() - b.size.height * y as f32);
                        let mut base = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(4.)]);
                        base.move_to(at(0., 0.));
                        base.line_to(at(1., 1.));
                        if let Ok(p) = base.build() {
                            window.paint_path(p, t.faint.opacity(0.5));
                        }
                        let mut line = PathBuilder::stroke(px(2.));
                        line.move_to(at(0., curve_at(&shown, 0.).clamp(0., 1.)));
                        for i in 1..=80 {
                            let x = i as f64 / 80.;
                            line.line_to(at(x, curve_at(&shown, x).clamp(0., 1.)));
                        }
                        if let Ok(p) = line.build() {
                            window.paint_path(p, color);
                        }
                        for (i, p) in shown.iter().enumerate() {
                            dot(at(p[0], p[1]), color, held == Some(i), &t, window);
                        }
                    },
                )
                .size_full(),
            )
            .child(pointer_area("points", CursorStyle::Crosshair, move |track, window, cx| {
                let place = |p: &super::PointerAt| {
                    let b = inner(p.bounds);
                    [f64::from((p.pos.x - b.left()) / b.size.width), 1. - f64::from((p.pos.y - b.top()) / b.size.height)]
                };
                match track {
                    Track::Down(p) => {
                        let b = inner(p.bounds);
                        let far = |q: &[f64; 2]| {
                            let at = point(b.left() + b.size.width * q[0] as f32, b.bottom() - b.size.height * q[1] as f32);
                            (at - p.pos).magnitude()
                        };
                        let near = points.iter().enumerate().map(|(i, q)| (i, far(q))).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, d)| *d < 12.);
                        let mut now = points.clone();
                        match near {
                            Some((i, _)) if p.clicks == 2 && i > 0 && i + 1 < now.len() => {
                                now.remove(i);
                                on_change(now, Phase::Done, window, cx);
                            }
                            Some((i, _)) => state.update(cx, |s, _| *s = Some((points.clone(), now, i))),
                            None => {
                                let to = place(&p);
                                let i = now.partition_point(|q| q[0] < to[0]).clamp(1, now.len().saturating_sub(1).max(1));
                                now.insert(i, [to[0].clamp(0., 1.), to[1].clamp(0., 1.)]);
                                move_point(&mut now, i, to);
                                state.update(cx, |s, _| *s = Some((points.clone(), now.clone(), i)));
                                on_change(now, Phase::Live, window, cx);
                            }
                        }
                    }
                    Track::Move(p) | Track::Up(p) => {
                        let up = matches!(track, Track::Up(_));
                        let to = place(&p);
                        let next = state.update(cx, |s, _| {
                            let (_, now, i) = s.as_mut()?;
                            move_point(now, *i, to);
                            let mut now = now.clone();
                            // Well outside the box means away with it.
                            let out = !(-0.25..=1.25).contains(&to[1]) && *i > 0 && *i + 1 < now.len();
                            if out {
                                now.remove(*i);
                            }
                            Some(now)
                        });
                        if up {
                            state.update(cx, |s, _| *s = None);
                        }
                        if let Some(now) = next {
                            on_change(now, if up { Phase::Done } else { Phase::Live }, window, cx);
                        }
                    }
                    Track::Cancel => {
                        if let Some((before, ..)) = state.update(cx, |s, _| s.take()) {
                            on_change(before, Phase::Cancel, window, cx);
                        }
                    }
                }
            }))
    }
}

type OnEase = Rc<dyn Fn([f64; 4], Phase, &mut Window, &mut App)>;

/// The ease from one keyframe to the next, with its two handles. Give it a shape to draw, so that springs and bounces show
/// what they do, and hide the handles for those.
#[derive(IntoElement)]
pub struct EaseEditor {
    id: ElementId,
    handles: Option<[f64; 4]>,
    shape: Rc<dyn Fn(f64) -> f64>,
    on_change: OnEase,
}

pub fn ease_editor(
    id: impl Into<ElementId>,
    handles: Option<[f64; 4]>,
    shape: impl Fn(f64) -> f64 + 'static,
    on_change: impl Fn([f64; 4], Phase, &mut Window, &mut App) + 'static,
) -> EaseEditor {
    EaseEditor { id: id.into(), handles, shape: Rc::new(shape), on_change: Rc::new(on_change) }
}

impl RenderOnce for EaseEditor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let EaseEditor { id, handles, shape, on_change } = self;
        let state = window.use_keyed_state(id.clone(), cx, |_, _| None::<([f64; 4], usize)>);
        // Room above and below, because an ease may overshoot.
        let area = |b: Bounds<Pixels>| {
            let b = inner(b);
            let high = b.size.height * 0.6;
            Bounds::new(point(b.left(), b.top() + (b.size.height - high) / 2.), size(b.size.width, high))
        };
        div()
            .id(id)
            .relative()
            .size_full()
            .rounded(R_FIELD)
            .bg(t.stage)
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let b = area(b);
                        grid(b, &t, window);
                        let at = |x: f64, y: f64| point(b.left() + b.size.width * x as f32, b.bottom() - b.size.height * y as f32);
                        let mut line = PathBuilder::stroke(px(2.));
                        line.move_to(at(0., shape(0.)));
                        for i in 1..=100 {
                            let x = i as f64 / 100.;
                            line.line_to(at(x, shape(x)));
                        }
                        if let Ok(p) = line.build() {
                            window.paint_path(p, t.text);
                        }
                        if let Some(h) = handles {
                            for (from, to) in [([0., 0.], [h[0], h[1]]), ([1., 1.], [h[2], h[3]])] {
                                let mut arm = PathBuilder::stroke(px(1.));
                                arm.move_to(at(from[0], from[1]));
                                arm.line_to(at(to[0], to[1]));
                                if let Ok(p) = arm.build() {
                                    window.paint_path(p, t.hand.opacity(0.7));
                                }
                                dot(at(to[0], to[1]), t.hand, false, &t, window);
                            }
                        }
                    },
                )
                .size_full(),
            )
            .when_some(handles, |d, now| {
                d.child(pointer_area("handles", CursorStyle::Arrow, move |track, window, cx| {
                    let place = |p: &super::PointerAt| {
                        let b = area(p.bounds);
                        [f64::from((p.pos.x - b.left()) / b.size.width), 1. - f64::from((p.pos.y - b.top()) / b.size.height)]
                    };
                    let moved = |p: &super::PointerAt, which: usize| {
                        let to = place(p);
                        let mut h = now;
                        h[which * 2] = to[0].clamp(0., 1.);
                        h[which * 2 + 1] = to[1].clamp(-1., 2.);
                        h
                    };
                    match track {
                        Track::Down(p) => {
                            let to = place(&p);
                            let far = |i: usize| (now[i * 2] - to[0]).hypot(now[i * 2 + 1] - to[1]);
                            let which = usize::from(far(1) < far(0));
                            state.update(cx, |s, _| *s = Some((now, which)));
                            on_change(moved(&p, which), Phase::Live, window, cx);
                        }
                        Track::Move(p) => {
                            if let Some((_, which)) = *state.read(cx) {
                                on_change(moved(&p, which), Phase::Live, window, cx);
                            }
                        }
                        Track::Up(p) => {
                            if let Some((_, which)) = state.update(cx, |s, _| s.take()) {
                                on_change(moved(&p, which), Phase::Done, window, cx);
                            }
                        }
                        Track::Cancel => {
                            if let Some((before, _)) = state.update(cx, |s, _| s.take()) {
                                on_change(before, Phase::Cancel, window, cx);
                            }
                        }
                    }
                }))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_straight_curve_changes_nothing() {
        for x in [0., 0.1, 0.5, 0.93, 1.] {
            assert!((curve_at(&[[0., 0.], [1., 1.]], x) - x).abs() < 1e-9);
        }
        assert_eq!(curve_at(&[], 0.3), 0.3);
    }

    #[test]
    fn a_curve_goes_through_its_points_and_never_past_them() {
        let p = [[0., 0.], [0.25, 0.1], [0.5, 0.9], [1., 0.9]];
        for q in p {
            assert!((curve_at(&p, q[0]) - q[1]).abs() < 1e-9);
        }
        for i in 0..=100 {
            let y = curve_at(&p, i as f64 / 100.);
            assert!((0. ..=0.9 + 1e-9).contains(&y), "{y}");
        }
    }

    #[test]
    fn points_stay_in_order() {
        let mut p = [[0., 0.], [0.5, 0.5], [1., 1.]];
        move_point(&mut p, 1, [2., -1.]);
        assert_eq!(p[1], [0.99, 0.]);
        move_point(&mut p, 0, [0.3, 0.2]);
        assert_eq!(p[0], [0.3, 0.2]);
    }
}
