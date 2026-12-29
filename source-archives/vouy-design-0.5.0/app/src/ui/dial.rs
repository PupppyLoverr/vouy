use std::cell::Cell;
use std::rc::Rc;

use gpui::{Bounds, Context, ElementId, MouseButton, MouseDownEvent, PathBuilder, Pixels, Point, Stateful, canvas, div, point, prelude::*, px};

use crate::theme::Theme;
use crate::ui::Step;
use crate::workspace::Workspace;

/// An angle in degrees, clockwise from the right. `set` is called for every move with a whole number from 0 to 359,
/// under the same rules as in [`crate::ui::slider`].
pub fn dial(
    id: impl Into<ElementId>,
    value: Option<f32>,
    side: f32,
    set: impl Fn(&mut Workspace, f32, &mut Context<Workspace>) + 'static,
    cx: &mut Context<Workspace>,
) -> Stateful<gpui::Div> {
    let t = Theme::get(cx);
    let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let measured = area.clone();
    let set = Rc::new(set);
    let hand = move |bounds: Bounds<Pixels>, window: &mut gpui::Window| {
        let Some(angle) = value.filter(|v| v.is_finite()) else { return };
        let (sin, cos) = angle.to_radians().sin_cos();
        let mid = bounds.center();
        let reach = side / 2. - 5.;
        let mut path = PathBuilder::stroke(px(1.75));
        path.move_to(mid);
        path.line_to(point(mid.x + px(cos * reach), mid.y + px(sin * reach)));
        if let Ok(path) = path.build() {
            window.paint_path(path, t.text);
        }
    };
    div()
        .id(id)
        .size(px(side))
        .flex_none()
        .rounded_full()
        .bg(t.field)
        .border_1()
        .border_color(t.line_strong)
        .cursor_pointer()
        .hover(|s| s.border_color(t.faint))
        .child(canvas(move |bounds, _, _| measured.set(bounds), move |bounds, _, window, _| hand(bounds, window)).size_full())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.settle(cx);
                let mid = area.get().center();
                let set = set.clone();
                this.pull(e.position, move |this, pull, step, cx| {
                    if step == Step::Move
                        && let Some(angle) = angle_at(mid, pull.at)
                    {
                        set(this, angle, cx);
                    }
                });
            }),
        )
}

fn angle_at(mid: Point<Pixels>, at: Point<Pixels>) -> Option<f32> {
    let (x, y) = (f32::from(at.x - mid.x), f32::from(at.y - mid.y));
    (x.hypot(y) > 2.).then(|| y.atan2(x).to_degrees().round().rem_euclid(360.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_go_clockwise_from_the_right() {
        let mid = point(px(50.), px(50.));
        let at = |x: f32, y: f32| angle_at(mid, point(px(x), px(y)));
        assert_eq!(at(90., 50.), Some(0.));
        assert_eq!(at(50., 90.), Some(90.));
        assert_eq!(at(10., 50.), Some(180.));
        assert_eq!(at(50., 10.), Some(270.));
        assert_eq!(at(50.5, 50.), None);
    }
}
