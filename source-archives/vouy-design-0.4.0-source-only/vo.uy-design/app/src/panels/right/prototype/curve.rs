//! How a transition moves: kind, direction, length, and the graph of the curve.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Bounds, MouseButton, MouseDownEvent, PathBuilder, Pixels, Point, canvas, fill, point, size};
use vouy_design_core::play::{control_points, ease, length};

use super::*;
use crate::panels::right::{Common, Prop};
use crate::ui::{Step, Tips, row};

pub const MOTIONS: [(&str, TransitionKind); 7] = [
    ("Dissolve", TransitionKind::Dissolve),
    ("Smart animate", TransitionKind::SmartAnimate),
    ("Move in", TransitionKind::MoveIn(Direction::Left)),
    ("Move out", TransitionKind::MoveOut(Direction::Left)),
    ("Push", TransitionKind::Push(Direction::Left)),
    ("Slide in", TransitionKind::SlideIn(Direction::Left)),
    ("Slide out", TransitionKind::SlideOut(Direction::Left)),
];

const WAYS: [(Direction, &str, &str); 4] = [
    (Direction::Left, "arrow-left", "To the left"),
    (Direction::Right, "arrow-right", "To the right"),
    (Direction::Top, "arrow-up", "Upwards"),
    (Direction::Bottom, "arrow-down", "Downwards"),
];

const HEIGHT: f32 = 104.;
/// The longest time the slider reaches. The field takes more.
const SLIDER_MS: f32 = 2000.;

pub fn motion_name(t: Option<&Transition>) -> &'static str {
    let Some(t) = t else { return "Instant" };
    MOTIONS.iter().find(|(_, k)| std::mem::discriminant(k) == std::mem::discriminant(&t.kind)).map_or("Other", |m| m.0)
}

pub fn curve_name(e: &Easing) -> &'static str {
    let known = EASINGS.iter().find(|(_, x)| x == e).map(|(n, _)| *n);
    known.unwrap_or(if matches!(e, Easing::Spring { .. }) { "Custom spring" } else { "Custom curve" })
}

/// The points to drag. A straight line has them on itself.
fn points(e: &Easing) -> Option<[f32; 4]> {
    if *e == Easing::Linear { Some([0.3, 0.3, 0.7, 0.7]) } else { control_points(e) }
}

/// The lowest and the highest value the graph has to show.
fn range(e: &Easing) -> (f32, f32) {
    let handles = points(e).map_or([0., 1.], |c| [c[1], c[3]]);
    let all = (0..=40).map(|i| ease(e, i as f32 / 40.)).chain(handles);
    let (low, high) = all.fold((0f32, 1f32), |(l, h), v| (l.min(v), h.max(v)));
    (low - 0.08, high + 0.08)
}

/// Where a value of the graph is in the window.
fn spot(area: Bounds<Pixels>, (low, high): (f32, f32), x: f32, y: f32) -> Point<Pixels> {
    let side = px(12.);
    point(area.left() + side + (area.size.width - side * 2.) * x, area.bottom() - area.size.height * ((y - low) / (high - low)))
}

fn value(area: Bounds<Pixels>, (low, high): (f32, f32), at: Point<Pixels>) -> (f32, f32) {
    let side = 12.;
    let x = (f32::from(at.x - area.left()) - side) / (f32::from(area.size.width) - side * 2.).max(1.);
    let y = low + f32::from(area.bottom() - at.y) / f32::from(area.size.height).max(1.) * (high - low);
    let round = |v: f32| (v * 100.).round() / 100.;
    (round(x.clamp(0., 1.)), round(y.clamp(-1., 2.)))
}

impl Workspace {
    pub fn motion_rows(&mut self, r: &Reaction, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![row(vec![self.choose_proto(Pick::Motion, motion_name(r.transition.as_ref()), "How it moves", cx)])];
        let Some(t) = r.transition else { return out };
        if let Some(way) = direction_of(t.kind) {
            let ways = self.icons(
                "way",
                Common::One(way),
                &WAYS,
                |this, d, cx| {
                    this.change_link(cx, |r| {
                        if let Some(t) = &mut r.transition {
                            t.kind = with_direction(t.kind, d);
                        }
                    });
                },
                cx,
            );
            out.push(ways);
        }
        out.push(row(vec![self.choose_proto(Pick::Curve, curve_name(&t.easing), "How the speed changes", cx)]));
        out.push(self.graph(&t.easing, cx));
        match t.easing {
            Easing::Bezier(c) => {
                let shown = c.map(crate::canvas::number).join(", ");
                out.push(row(vec![self.text_box(Text::Curve, &shown, "0.3, 0, 0.2, 1", "The curve as CSS writes it", window, cx)]));
            }
            Easing::Spring { .. } => {
                out.push(row(vec![
                    self.num(Prop::Proto(Num::Stiffness), "S", "Stiffness", window, cx),
                    self.num(Prop::Proto(Num::Damping), "D", "Damping", window, cx),
                    self.num(Prop::Proto(Num::Mass), "M", "Mass", window, cx),
                ]));
                out.push(note(format!("Comes to rest after {} ms", length(&t).round()), cx));
                return out;
            }
            _ => {}
        }
        let slider = ui::slider(
            "slide-duration",
            Some(t.duration_ms as f32),
            0. ..=SLIDER_MS,
            10.,
            |this, v, cx| {
                this.write_proto(Num::Duration, |_| v);
                cx.notify();
            },
            cx,
        );
        out.push(row(vec![slider.into_any_element(), self.small_num(Num::Duration, "How long it takes, in milliseconds", 84., window, cx)]));
        out
    }

    fn graph(&self, e: &Easing, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let e = *e;
        let span = self.proto.graph.unwrap_or_else(|| range(&e));
        let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = area.clone();
        let handles = points(&e);
        div()
            .id("curve")
            .debug_selector(|| "curve".into())
            .h(px(HEIGHT))
            .flex_none()
            .rounded(px(8.))
            .bg(t.field)
            .overflow_hidden()
            .when(handles.is_some(), |d| d.cursor_crosshair().tip("Drag the points to make your own curve"))
            .child(
                canvas(
                    move |bounds, _, _| measured.set(bounds),
                    move |area, _, window, _| {
                        let at = |x: f32, y: f32| spot(area, span, x, y);
                        for y in [0., 1.] {
                            let from = at(0., y);
                            window.paint_quad(fill(Bounds::new(from, size(at(1., y).x - from.x, px(1.))), t.line_strong));
                        }
                        let mut path = PathBuilder::stroke(px(1.75));
                        path.move_to(at(0., 0.));
                        for i in 1..=72 {
                            let x = i as f32 / 72.;
                            path.line_to(at(x, ease(&e, x)));
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, t.text);
                        }
                        let Some([x1, y1, x2, y2]) = handles else { return };
                        for (a, b) in [(at(0., 0.), at(x1, y1)), (at(1., 1.), at(x2, y2))] {
                            crate::canvas::line(a, b, 1., t.muted, window);
                            window.paint_quad(fill(crate::canvas::square(b, 9.), t.text).corner_radii(px(4.5)));
                            window.paint_quad(fill(crate::canvas::square(b, 5.), t.panel).corner_radii(px(2.5)));
                        }
                    },
                )
                .size_full(),
            )
            .when_some(handles, |d, c| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, press: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.settle(cx);
                        let area = area.get();
                        let far = |i: usize| {
                            let p = spot(area, span, c[i], c[i + 1]);
                            f32::from(p.x - press.position.x).hypot(f32::from(p.y - press.position.y))
                        };
                        let first = if far(0) <= far(2) { 0 } else { 2 };
                        this.pull(press.position, move |this, pull, step, _| {
                            if step != Step::Move {
                                this.proto.graph = None;
                                return;
                            }
                            this.proto.graph = Some(span);
                            let (x, y) = value(area, span, pull.at);
                            let mut c = c;
                            (c[first], c[first + 1]) = (x, y);
                            this.drag_link(|r| {
                                if let Some(t) = &mut r.transition {
                                    t.easing = Easing::Bezier(c);
                                }
                            });
                        });
                    }),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_graph_and_the_pointer_agree() {
        let area = Bounds::new(point(px(20.), px(40.)), size(px(224.), px(104.)));
        for e in EASINGS.map(|e| e.1) {
            let span = range(&e);
            assert!(span.0 < 0. && span.1 > 1.);
            for (x, y) in [(0., 0.), (0.25, 1.), (1., 0.5)] {
                let (a, b) = value(area, span, spot(area, span, x, y));
                assert!((a - x).abs() < 0.011 && (b - y).abs() < 0.011, "{e:?}: {a} {b}");
            }
        }
        assert_eq!(value(area, (0., 1.), point(px(-900.), px(9000.))), (0., -1.));
        assert_eq!(curve_name(&Easing::Bezier([0.1, 0., 1., 1.])), "Custom curve");
        assert_eq!(curve_name(&Easing::EaseOut), "Ease out");
        assert_eq!(motion_name(None), "Instant");
        assert_eq!(motion_name(Some(&Transition { kind: TransitionKind::Push(Direction::Top), ..DEFAULT_TRANSITION })), "Push");
    }
}
