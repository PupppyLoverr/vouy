//! The shell: panels, dock, palette, start screen, bar above the selection.

use gpui::{Bounds, ScrollDelta, ScrollEvent};
use vouy_design_core::doc::{Node, Rect};

use super::*;
use crate::extra::ExtraCmd;
use crate::panels::left::LeftTab;
use crate::panels::right::{Key, Prop};

pub fn place(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.run_until_parked();
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"))
}

pub fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    let p = place(cx, name).center();
    cx.simulate_mouse_move(p, None, Modifiers::default());
    cx.simulate_click(p, Modifiers::default());
}

pub fn pull(cx: &mut VisualTestContext, from: Point<Pixels>, by: (f32, f32), keys: Modifiers) {
    let to = point(from.x + px(by.0), from.y + px(by.1));
    let half = point(from.x + px(by.0 / 2.), from.y + px(by.1 / 2.));
    cx.simulate_mouse_move(from, None, keys);
    cx.simulate_mouse_down(from, MouseButton::Left, keys);
    cx.simulate_mouse_move(half, MouseButton::Left, keys);
    cx.simulate_mouse_move(to, MouseButton::Left, keys);
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, keys);
}

#[gpui::test]
fn dragging_a_label_changes_the_number_in_one_step(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let label = place(cx, "label-Num(W)").center();
    pull(cx, label, (30., 0.), Modifiers::default());
    assert_eq!(boxed(&view, cx, id), [100, 100, 130, 100]);
    press(cx, "z");
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100]);
    pull(cx, label, (12., 0.), Modifiers { shift: true, ..Default::default() });
    assert_eq!(boxed(&view, cx, id), [100, 100, 220, 100]);
    press(cx, "z");
    pull(cx, label, (12., 0.), Modifiers { alt: true, ..Default::default() });
    view.read_with(cx, |this, _| assert!((this.ed.bounds(id).unwrap().w - 101.2).abs() < 0.01));
    press(cx, "z");

    cx.simulate_mouse_down(label, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(label.x + px(50.), label.y), MouseButton::Left, Modifiers::default());
    assert_eq!(boxed(&view, cx, id), [100, 100, 150, 100]);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(label, MouseButton::Left, Modifiers::default());
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100], "Escape gives the number back");
    press(cx, "z");
    view.read_with(cx, |this, _| assert!(this.ed.page_node().children.is_empty(), "a cancelled drag leaves no step"));
}

#[gpui::test]
fn the_slider_sets_the_opacity(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let line = place(cx, "slide-Opacity");
    pull(cx, point(line.right() - px(6.), line.center().y), (-f32::from(line.size.width) / 2. + 6., 0.), Modifiers::default());
    let opacity = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().opacity);
    assert!((opacity(&view, cx) - 0.5).abs() < 0.02, "{}", opacity(&view, cx));
    press(cx, "z");
    assert_eq!(opacity(&view, cx), 1.);
}

#[gpui::test]
fn number_fields_step_with_keys_and_follow_tab(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    focus_field(&view, cx, Key::Num(Prop::X));
    cx.simulate_keystrokes("up up shift-up");
    assert_eq!(boxed(&view, cx, id)[0], 112);
    cx.simulate_keystrokes("tab");
    cx.simulate_input("40");
    cx.simulate_keystrokes("enter");
    assert_eq!(boxed(&view, cx, id), [112, 40, 100, 100], "Tab goes from X to Y");
}

#[gpui::test]
fn the_palette_runs_commands_and_finds_layers(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| {
        this.ed.rename(id, "Harbour").unwrap();
        this.ed.select([]);
        cx.notify();
    });
    press(cx, "k");
    cx.simulate_input("ellipse");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| {
        assert!(this.finder.is_none());
        assert_eq!(this.tool, Tool::Draw(vouy_design_core::canvas::Shape::Ellipse));
    });
    cx.simulate_keystrokes("v");
    view.read_with(cx, |this, _| assert_eq!(this.tool, Tool::Select, "the canvas has the keyboard again"));

    press(cx, "k");
    cx.simulate_input("harb");
    cx.simulate_keystrokes("enter");
    assert_eq!(only(&view, cx), id);

    press(cx, "k");
    view.read_with(cx, |this, _| {
        let finder = this.finder.as_ref().unwrap();
        assert!(finder.found.iter().all(|f| !f.label.is_empty()));
        assert_eq!(finder.at, 0);
    });
    cx.simulate_keystrokes("down down up");
    view.read_with(cx, |this, _| assert_eq!(this.finder.as_ref().unwrap().at, 1));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.finder.is_none() && this.ed.is_selected(id), "Escape only closes the list"));
}

#[gpui::test]
fn every_command_of_the_palette_runs(cx: &mut TestAppContext) {
    for cmd in crate::commands::listed() {
        // These open windows, system dialogs or leave.
        if matches!(
            cmd,
            Cmd::Extra(ExtraCmd::Recreate(crate::extra::recreate::Source::File))
                | Cmd::New
                | Cmd::Open
                | Cmd::Import
                | Cmd::ImportFolder
                | Cmd::Save
                | Cmd::SaveAs
                | Cmd::Close
                | Cmd::Quit
                | Cmd::AddLibrary
        ) {
            continue;
        }
        let (view, cx) = blank(cx);
        rectangle(&view, cx, (100., 100.), (200., 200.));
        cx.update(|window, cx| view.update(cx, |this, cx| this.run(cmd, window, cx)));
        cx.run_until_parked();
        cx.update(|window, _| window.remove_window());
    }
}

#[gpui::test]
fn the_start_screen_makes_a_page_of_a_size(cx: &mut TestAppContext) {
    let (view, cx) = open(OpenRequest::default(), cx);
    view.update(cx, |this, cx| this.show_home(cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("r");
    press(cx, "a");
    view.read_with(cx, |this, _| assert!(this.home && this.tool == Tool::Select, "the canvas is not there yet"));
    view.read_with(cx, |this, _| assert_eq!(this.window_title(), "vo.uy Design"));
    press_at(cx, "size-0");
    let frame = only(&view, cx);
    assert_eq!(boxed(&view, cx, frame), [0, 0, 402, 874]);
    view.read_with(cx, |this, _| {
        assert!(!this.home && !this.ed.is_dirty() && !this.ed.can_undo(), "the frame is the start, not a change");
        assert_eq!(this.ed.doc.get(frame).unwrap().name, "Phone");
    });
    assert!(cx.simulate_close());
}

#[gpui::test]
fn new_design_leaves_the_start_screen(cx: &mut TestAppContext) {
    let (view, cx) = open(OpenRequest::default(), cx);
    view.update(cx, |this, cx| this.show_home(cx));
    cx.run_until_parked();
    press(cx, "n");
    view.read_with(cx, |this, _| assert!(!this.home && this.ed.page_node().children.is_empty()));
}

#[gpui::test]
fn the_dock_keeps_the_last_tool_of_a_group(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    press_at(cx, "tools-2");
    view.read_with(cx, |this, _| assert!(this.menu.is_some()));
    cx.simulate_keystrokes("escape shift-s v");
    view.read_with(cx, |this, _| assert_eq!(this.last_tools[2], 4, "the star stays in the dock"));
    press_at(cx, "tools-2");
    press_at(cx, "tools-2");
    view.read_with(cx, |this, _| assert!(this.menu.is_none(), "the arrow closes its list again"));
}

#[gpui::test]
fn panels_resize_fold_and_give_the_canvas_their_room(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let edge = place(cx, "left-edge").center();
    let before = view.read_with(cx, |this, _| (this.panel_width(true), this.free()));
    pull(cx, edge, (50., 0.), Modifiers::default());
    view.read_with(cx, |this, _| {
        assert_eq!(this.panel_width(true), before.0 + 50.);
        assert_eq!(this.free().x, before.1.x + 50.);
    });
    press(cx, "\\");
    view.read_with(cx, |this, _| assert!(!this.shows(true) && !this.shows(false) && this.free().x < 20.));
    press(cx, "\\");
    view.update(cx, |this, cx| {
        assert!(this.shows(true) && this.shows(false));
        (this.prefs.left_width, this.prefs.right_width) = (before.0, this.prefs.right_width);
        this.save_prefs(cx);
    });
    cx.simulate_resize(size(px(760.), px(520.)));
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(!this.shows(true) && this.shows(false), "a narrow window shows one panel"));
    cx.simulate_keystrokes("alt-1");
    view.read_with(cx, |this, _| assert!(this.shows(true) && !this.shows(false)));
}

#[gpui::test]
fn the_bar_stays_clear_of_the_selection(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    view.update(cx, |this, _| this.prefs.selection_bar = true);
    let id = rectangle(&view, cx, (200., 200.), (300., 300.));
    let bar = place(cx, "selection-bar");
    let top = at(&view, cx, 200., 200.).y;
    assert!(bar.bottom() + px(20.) < top, "the bar covers the handles: {bar:?}, {top:?}");
    let grab = at(&view, cx, 250., 250.);
    cx.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(grab.x + px(40.), grab.y - px(290.)), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("selection-bar").is_none(), "it hides during a drag");
    cx.simulate_mouse_up(point(grab.x + px(40.), grab.y - px(290.)), MouseButton::Left, Modifiers::default());
    let bar = place(cx, "selection-bar");
    let low = boxed(&view, cx, id);
    let bottom = at(&view, cx, 0., (low[1] + low[3]) as f32).y;
    assert!(bar.top() > bottom + px(20.), "without room above it goes under the selection");
}

#[gpui::test]
fn components_come_from_the_assets(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (160., 140.));
    view.update(cx, |this, _| this.ed.create_component(id).map(|_| ()).unwrap());
    cx.simulate_keystrokes("alt-2");
    view.read_with(cx, |this, _| assert_eq!(this.left_tab, LeftTab::Assets));
    let count = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.page_node().children.len());
    press_at(cx, "asset-0");
    assert_eq!(count(&view, cx), 2);
    let tile = place(cx, "asset-0").center();
    let to = at(&view, cx, 400., 300.);
    pull(cx, tile, (f32::from(to.x - tile.x), f32::from(to.y - tile.y)), Modifiers::default());
    assert_eq!(count(&view, cx), 3);
    let placed = only(&view, cx);
    assert_eq!(boxed(&view, cx, placed), [370, 280, 60, 40], "it lands where it is dropped");
}

#[gpui::test]
fn layers_move_in_the_list_and_can_be_searched(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let a = rectangle(&view, cx, (100., 100.), (140., 140.));
    let b = rectangle(&view, cx, (200., 100.), (240., 140.));
    let c = rectangle(&view, cx, (300., 100.), (340., 140.));
    let row = place(cx, "layer-0");
    let far = f32::from(row.size.height) * 2. + 10.;
    pull(cx, row.center(), (0., far), Modifiers::default());
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children, [c, a, b], "the front layer went to the back"));
    press(cx, "z");
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children, [a, b, c]));

    let (first, last) = (place(cx, "layer-0").center(), place(cx, "layer-2").center());
    cx.simulate_click(first, Modifiers::default());
    cx.simulate_click(last, Modifiers { shift: true, ..Default::default() });
    view.read_with(cx, |this, _| assert_eq!(this.ed.selection().len(), 3));

    view.update(cx, |this, cx| {
        this.ed.rename(b, "Needle").unwrap();
        cx.notify();
    });
    focus_field(&view, cx, Key::LayerSearch);
    cx.simulate_input("need");
    cx.simulate_keystrokes("enter");
    assert_eq!(only(&view, cx), b);
    view.read_with(cx, |this, _| assert_eq!(this.layer_rows, [b]));
}

#[gpui::test]
fn zoom_keys_keep_the_selection_in_place(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    let before = at(&view, cx, 150., 150.);
    press(cx, "=");
    let after = at(&view, cx, 150., 150.);
    view.read_with(cx, |this, _| assert!(this.view.zoom > 1.));
    assert!(f32::from(after.x - before.x).abs() < 1. && f32::from(after.y - before.y).abs() < 1.);
}

/// Prints how long moves take: `cargo test -p vouy-design many_layers -- --nocapture`.
#[gpui::test]
fn many_layers_stay_quick_and_moves_leave_the_panels_alone(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let first = view.update(cx, |this, cx| {
        let mut ed = vouy_design_core::Editor::blank("Many");
        let page = ed.page();
        for i in 0..2000 {
            let r = Rect::new((i % 50) as f32 * 24., (i / 50) as f32 * 24., 20., 20.);
            ed.insert(Node { kind: NodeKind::Rectangle, ..Node::frame(NodeId(0), r) }, page, None).unwrap();
        }
        this.ed = vouy_design_core::Editor::open(ed.doc);
        this.tiles.reset();
        cx.notify();
        this.ed.page_node().children[1000]
    });
    cx.run_until_parked();
    let built = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, cx| (this.left.read(cx).built, this.right.read(cx).built));
    let b = boxed(&view, cx, first);
    let start = at(&view, cx, b[0] as f32 + 10., b[1] as f32 + 10.);
    let empty = at(&view, cx, 22., -10.);
    let pan = |cx: &mut VisualTestContext| {
        // The page moves down, so that no layer comes under the pointer.
        cx.simulate_event(ScrollEvent { position: empty, delta: ScrollDelta::Pixels(point(px(0.), px(1.))), ..Default::default() });
        cx.run_until_parked();
    };
    cx.simulate_mouse_move(empty, None, Modifiers::default());
    // The first pan may draw a panel once more, the ones after it may not.
    pan(cx);
    let before = built(&view, cx);
    for i in 0..20 {
        cx.simulate_mouse_move(point(empty.x + px(i as f32 * 5.), empty.y), None, Modifiers::default());
        pan(cx);
    }
    assert_eq!(built(&view, cx), before, "moving the pointer and the page must not build the panels");

    view.update(cx, |this, _| this.view.offset.y += 21.);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(start.x + px(10.), start.y), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let before = built(&view, cx);
    let time = std::time::Instant::now();
    for i in 0..60 {
        cx.simulate_mouse_move(point(start.x + px(10. + i as f32), start.y + px(i as f32)), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }
    let each = time.elapsed().as_secs_f32() * 1000. / 60.;
    println!("a move with 2000 layers takes {each:.2} ms in this build");
    assert_eq!(built(&view, cx).0, before.0, "a drag must not build the layer list");
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::default());
    assert!(each < 400., "{each} ms for one move");
}
