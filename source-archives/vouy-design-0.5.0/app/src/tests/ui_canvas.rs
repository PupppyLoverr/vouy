//! Handles on the canvas for padding, gap, shadow and gradient, and the search of the right panel.

use vouy_design_core::doc::*;

use super::*;
use crate::canvas::{BoxHandle, FxHandle};

fn handle(view: &Entity<Workspace>, cx: &mut VisualTestContext, wanted: BoxHandle) -> Point<Pixels> {
    cx.run_until_parked();
    view.read_with(cx, |this, _| this.fx_handles().into_iter().find(|(h, _)| *h == FxHandle::Box(wanted)).expect("the handle is there").1)
}

fn pull(cx: &mut VisualTestContext, from: Point<Pixels>, by: (f32, f32)) {
    let to = point(from.x + px(by.0), from.y + px(by.1));
    cx.simulate_mouse_move(from, None, Modifiers::default());
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point((from.x + to.x) / 2., (from.y + to.y) / 2.), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn padding_and_gap_are_dragged_on_the_canvas(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let frame = view.update(cx, |this, cx| {
        let page = this.ed.page();
        let frame = this.ed.insert(Node::frame(NodeId(0), Rect::new(100., 100., 300., 200.)), page, None).unwrap();
        for x in [0., 60.] {
            this.ed.insert(Node::rectangle(NodeId(0), Rect::new(x, 0., 50., 50.)), frame, None).unwrap();
        }
        let layout = AutoLayout { direction: LayoutDirection::Horizontal, item_spacing: 10., padding: [20.; 4], ..Default::default() };
        this.ed.set_auto_layout(frame, Some(layout)).unwrap();
        this.ed.select([frame]);
        cx.notify();
        frame
    });
    let layout = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.ed.doc.get(frame).unwrap().kind.frame_props().unwrap().auto_layout.unwrap())
    };
    let top = handle(&view, cx, BoxHandle::Padding(0));
    pull(cx, top, (0., 15.));
    assert_eq!(layout(&view, cx).padding, [35., 20., 20., 20.]);
    let gap = handle(&view, cx, BoxHandle::Gap(0));
    pull(cx, gap, (12., 0.));
    assert_eq!(layout(&view, cx).item_spacing, 34.);
    press(cx, "z");
    assert_eq!(layout(&view, cx).item_spacing, 10., "one drag is one step");
}

#[gpui::test]
fn shadow_and_gradient_are_dragged_on_the_canvas(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (200., 150.), (400., 300.));
    view.update(cx, |this, cx| {
        let stops = vec![GradientStop { pos: 0., color: Color::BLACK }, GradientStop { pos: 1., color: Color::WHITE }];
        let kind = PaintKind::LinearGradient { handles: [Vec2::new(0.5, 0.), Vec2::new(0.5, 1.), Vec2::new(0., 0.)], stops };
        this.ed
            .edit_nodes(&[id], |n| {
                n.fills = vec![Paint { kind: kind.clone(), opacity: 1., visible: true, blend: Default::default() }];
                n.effects =
                    vec![Effect::DropShadow { color: Color::BLACK, offset: Vec2::new(0., 4.), radius: 8., spread: 0., visible: true, show_behind: false }];
            })
            .unwrap();
        cx.notify();
    });
    let shadow = handle(&view, cx, BoxHandle::ShadowOffset(0));
    pull(cx, shadow, (-10., 16.));
    let effect = view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().effects[0].clone());
    assert!(matches!(effect, Effect::DropShadow { offset, .. } if offset == Vec2::new(-10., 20.)), "{effect:?}");
    let blur = handle(&view, cx, BoxHandle::ShadowBlur(0));
    pull(cx, blur, (-6., 0.));
    let effect = view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().effects[0].clone());
    assert!(matches!(effect, Effect::DropShadow { radius, .. } if radius == 20.), "{effect:?}");
    let end = handle(&view, cx, BoxHandle::Gradient { fill: 0, end: true });
    pull(cx, end, (100., -64.));
    let handles = view.read_with(cx, |this, _| vouy_design_core::ops::gradient_handles(&this.ed.doc.get(id).unwrap().fills[0]).unwrap());
    assert_eq!(handles[1], Vec2::new(1., 0.5));
}

#[gpui::test]
fn the_right_panel_is_searched(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1280.), px(1200.)));
    rectangle(&view, cx, (100., 100.), (300., 220.));
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext, name: &'static str| cx.debug_bounds(name).is_some();
    assert!(shown(cx, "fold-Appearance") && shown(cx, "fold-Fill"));
    let search = cx.debug_bounds("panel-search").expect("the search field").center();
    cx.simulate_click(search, Modifiers::default());
    cx.simulate_input("corner");
    cx.run_until_parked();
    assert!(shown(cx, "fold-Appearance") && !shown(cx, "fold-Fill"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(shown(cx, "fold-Fill"), "escape ends the search");
}

#[gpui::test]
fn the_start_screen_picker_and_menus_are_named(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (300., 220.));
    cx.simulate_accessibility_activation();
    let named = |cx: &mut VisualTestContext, place: &str| {
        let controls = super::together::controls(cx);
        let nameless: Vec<_> = controls
            .iter()
            .filter(|c| matches!(c.role.as_str(), "Button" | "Tab" | "Switch" | "ComboBox" | "RadioButton" | "TextInput" | "Slider" | "MenuItem"))
            .filter(|c| c.name.is_none())
            .map(|c| c.text.clone())
            .collect();
        assert!(nameless.is_empty(), "{place}:\n{}", nameless.join("\n"));
    };
    view.update(cx, |this, cx| {
        this.open_picker(crate::overlays::picker::Target::Fill(0), point(px(600.), px(200.)), cx);
        cx.notify();
    });
    named(cx, "picker");
    view.update(cx, |this, cx| {
        this.picker = None;
        this.menu = Some((crate::overlays::menus::Menu::Canvas(Vec2::new(100., 100.)), point(px(500.), px(200.))));
        cx.notify();
    });
    named(cx, "menu");
    view.update(cx, |this, cx| {
        this.menu = None;
        this.show_home(cx);
    });
    named(cx, "home");
}
