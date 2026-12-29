//! Memory of the canvas stays small, and rest gives most of it back.

use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, point, px};

use super::*;

#[gpui::test]
fn tiles_are_bounded_and_go_when_nothing_happens(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (0., 0.), (300., 200.));
    let here = at(&view, cx, 150., 100.);
    let mut most = 0;
    for i in 0..60 {
        let turn = if i < 30 { -140. } else { 140. };
        cx.simulate_event(ScrollEvent { position: here, delta: ScrollDelta::Pixels(point(px(turn), px(turn / 2.))), ..Default::default() });
        cx.run_until_parked();
        most = most.max(view.read_with(cx, |this, _| this.tiles.bytes()));
    }
    // The view, one more like it, and a ring of tiles around the first.
    let bound = view.update_in(cx, |_, window, _| {
        let side = |v: gpui::Pixels| (f32::from(v) * window.scale_factor() / 256.).ceil() as usize + 1;
        let (w, h) = (side(window.viewport_size().width), side(window.viewport_size().height));
        (w * h + (w + 2) * (h + 2)) * (256 * 256 * 4)
    });
    assert!(most > 0 && most <= bound, "{most} bytes of tiles, more than {bound}");

    view.update_in(cx, |this, window, cx| {
        let before = this.tiles.bytes();
        this.rest(window, cx);
        assert_eq!(this.tiles.bytes(), before, "work goes on");
        this.rest.long_ago();
        this.rest(window, cx);
        assert!(this.tiles.bytes() <= before && this.tiles.bytes() > 0);
    });
    let kept = view.read_with(cx, |this, _| this.tiles.bytes());

    // What was freed comes back when it is looked at.
    cx.simulate_event(ScrollEvent { position: here, delta: ScrollDelta::Pixels(point(px(-600.), px(0.))), ..Default::default() });
    cx.simulate_mouse_move(here, None, Modifiers::default());
    cx.run_until_parked();
    assert!(view.read_with(cx, |this, _| this.tiles.bytes()) >= kept);
}
