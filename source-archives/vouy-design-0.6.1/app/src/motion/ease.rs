//! How a change goes over time: a named curve, a graph to drag, or a spring.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, MouseButton, MouseDownEvent, PathBuilder, Pixels, Point, Window, canvas, div, fill, point, prelude::*, px, size};
use vouy_design_core::doc::motion::Ease;

use super::panel::{Num, Pick};
use crate::panels::right::Prop;
use crate::theme::Theme;
use crate::ui::{self, Step, Tips, row};
use crate::workspace::Workspace;

const HEIGHT: f32 = 104.;
const SIDE: f32 = 12.;

/// The points to drag. A straight line has them on itself.
fn points(e: &Ease) -> Option<[f32; 4]> {
    if e.is_linear() { Some([0.3, 0.3, 0.7, 0.7]) } else { e.control_points() }
}

/// The lowest and the highest value the graph has to show.
fn range(e: &Ease) -> (f32, f32) {
    let handles = points(e).map_or([0., 1.], |c| [c[1], c[3]]);
    let all = (0..=40).map(|i| e.ease(i as f32 / 40.)).chain(handles);
    let (low, high) = all.fold((0f32, 1f32), |(l, h), v| (l.min(v), h.max(v)));
    (low - 0.08, high + 0.08)
}

fn spot(area: Bounds<Pixels>, (low, high): (f32, f32), x: f32, y: f32) -> Point<Pixels> {
    point(area.left() + px(SIDE) + (area.size.width - px(SIDE * 2.)) * x, area.bottom() - area.size.height * ((y - low) / (high - low)))
}

fn value(area: Bounds<Pixels>, (low, high): (f32, f32), at: Point<Pixels>) -> (f32, f32) {
    let x = (f32::from(at.x - area.left()) - SIDE) / (f32::from(area.size.width) - SIDE * 2.).max(1.);
    let y = low + f32::from(area.bottom() - at.y) / f32::from(area.size.height).max(1.) * (high - low);
    let round = |v: f32| (v * 100.).round() / 100.;
    (round(x.clamp(0., 1.)), round(y.clamp(-1., 2.)))
}

impl Workspace {
    pub fn ease_rows(&mut self, e: Option<Ease>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let name = e.map_or("Mixed", |e| e.name());
        let mut out = vec![row(vec![self.choose_motion(Pick::Ease, name, "How the speed changes", cx)])];
        let Some(e) = e else { return out };
        out.push(self.ease_graph(e, cx));
        if e.is_spring() {
            let slider = ui::slider(
                "slide-bounce",
                e.bounce(),
                0. ..=0.9,
                0.01,
                |this, v, cx| {
                    this.write_motion(Num::Bounce, |_| v * 100.);
                    cx.notify();
                },
                cx,
            )
            .aria_label("Bounce");
            let number = div().w(px(76.)).flex().flex_none().child(self.num(Prop::Motion(Num::Bounce), "", "Bounce of the spring", window, cx));
            out.push(row(vec![slider.into_any_element(), number.into_any_element()]));
        }
        out
    }

    fn ease_graph(&self, e: Ease, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let span = self.motion.graph.unwrap_or_else(|| range(&e));
        let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = area.clone();
        let handles = points(&e);
        div()
            .id("ease")
            .debug_selector(|| "ease".into())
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
                            path.line_to(at(x, e.ease(x)));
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
                        let beats = this.motion.picked.clone();
                        this.pull(press.position, move |this, pull, step, cx| {
                            this.motion.graph = (step == Step::Move).then_some(span);
                            if step == Step::Move {
                                let mut c = c;
                                (c[first], c[first + 1]) = value(area, span, pull.at);
                                let done = this.ed.set_easing(&beats, Ease::CustomBezier(c), true);
                                this.check(done, cx);
                            }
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
        for (name, e) in Ease::PRESETS {
            let span = range(&e);
            assert!(span.0 < 0. && span.1 > 1.);
            for (x, y) in [(0., 0.), (0.25, 1.), (1., 0.5)] {
                let (a, b) = value(area, span, spot(area, span, x, y));
                assert!((a - x).abs() < 0.011 && (b - y).abs() < 0.011, "{name}: {a} {b}");
            }
        }
    }
}
