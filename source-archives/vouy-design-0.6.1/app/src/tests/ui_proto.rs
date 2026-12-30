//! Prototypes: the tab, the arrows on the canvas, presenting and the exports.

use gpui::{Bounds, ScrollDelta, ScrollEvent};
use vouy_design_core::Editor;
use vouy_design_core::canvas::{Draw, Mods, Shape, new_text};
use vouy_design_core::doc::*;
use vouy_design_core::ops::{self, prototype::*};

use super::*;
use crate::overlays::picker::Target;
use crate::panels::right::prototype::{Num, Pick, Spot};
use crate::panels::right::{Key, Prop, RightTab};

const FIRST: Spot = Spot { list: None, at: 0 };

fn place(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.run_until_parked();
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"))
}

fn is_shown(cx: &mut VisualTestContext, name: &'static str) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(name).is_some()
}

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    let p = place(cx, name).center();
    cx.simulate_mouse_move(p, None, Modifiers::default());
    cx.simulate_click(p, Modifiers::default());
    cx.run_until_parked();
}

fn pull(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    let none = Modifiers::default();
    cx.simulate_mouse_move(from, None, none);
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(point((from.x + to.x) / 2., (from.y + to.y) / 2.), MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
}

/// Types into a field that is on screen and leaves it with Enter.
fn write(cx: &mut VisualTestContext, name: &'static str, text: &str) {
    let p = place(cx, name).center();
    cx.simulate_click(p, Modifiers::default());
    press(cx, "a");
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

/// Opens a list and takes one of its rows.
fn choose(cx: &mut VisualTestContext, list: &'static str, row: &'static str) {
    press_at(cx, list);
    press_at(cx, row);
}

/// Two frames of 200 by 300 next to each other, with a button in the first one, in the Prototype tab.
fn two_frames(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, [NodeId; 3]) {
    let (view, cx) = blank(cx);
    let ids = view.update(cx, |this, cx| {
        let page = this.ed.page();
        let a = this.ed.insert(Node::frame(NodeId(0), Rect::new(20., 40., 200., 300.)), page, None).unwrap();
        let b = this.ed.insert(Node::frame(NodeId(0), Rect::new(360., 40., 200., 300.)), page, None).unwrap();
        let button = Node { size: Vec2::new(120., 60.), ..Node::new(NodeId(0), NodeKind::Rectangle) };
        let button = this.ed.insert(button, a, None).unwrap();
        this.ed.place(&[button], ops::Placement { x: Some(40.), y: Some(200.), ..Default::default() }).unwrap();
        for (id, name) in [(a, "Home"), (b, "Details"), (button, "Button")] {
            this.ed.rename(id, name).unwrap();
        }
        this.ed.select([]);
        cx.notify();
        [a, b, button]
    });
    cx.simulate_keystrokes("alt-9");
    view.read_with(cx, |this, _| assert_eq!(this.right_tab, RightTab::Prototype));
    cx.run_until_parked();
    (view, cx, ids)
}

fn reactions(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> Vec<Reaction> {
    view.read_with(cx, |this, _| this.ed.prototype(id).unwrap().reactions.clone())
}

fn select(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) {
    view.update(cx, |this, cx| {
        this.ed.select([id]);
        cx.notify();
    });
    cx.run_until_parked();
}

/// Undoes one step and says whether the interactions of a layer are what they were.
fn undone(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId, before: &[Reaction]) {
    press(cx, "z");
    assert_eq!(reactions(view, cx, id), before, "one undo step");
    press(cx, "shift-z");
}

fn showing(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> NodeId {
    view.read_with(cx, |this, _| this.proto.show.as_ref().expect("nothing is presented").player.frame())
}

/// A point of the presented screen in window coordinates.
fn on_screen(view: &Entity<Workspace>, cx: &mut VisualTestContext, x: f32, y: f32) -> Point<Pixels> {
    view.read_with(cx, |this, _| {
        let (area, scale) = this.screen_area().unwrap();
        point(area.left() + px(x * scale), area.top() + px(y * scale))
    })
}

/// Lets the clock of the window run on, drawing on the way.
fn wait(view: &Entity<Workspace>, cx: &mut VisualTestContext, ms: u64) {
    for _ in 0..ms.div_ceil(20) {
        cx.executor().advance_clock(std::time::Duration::from_millis(20));
        view.update(cx, |this, cx| this.redraw_canvas(cx));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_handle_pulls_a_link_to_another_frame(cx: &mut TestAppContext) {
    let (view, cx, [a, b, button]) = two_frames(cx);
    click(&view, cx, 100., 270.);
    assert_eq!(only(&view, cx), button);
    let handle = at(&view, cx, 180., 270.);
    let target = at(&view, cx, 460., 150.);

    // Escape in the middle gives up.
    cx.simulate_mouse_move(handle, None, Modifiers::default());
    cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::default());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::default());
    assert!(reactions(&view, cx, button).is_empty());

    // Nothing happens over an empty place or over the own frame.
    for (x, y) in [(300., 500.), (50., 60.)] {
        let to = at(&view, cx, x, y);
        pull(cx, handle, to);
        assert!(reactions(&view, cx, button).is_empty());
    }
    pull(cx, handle, target);
    let made = reactions(&view, cx, button);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].actions, [Action::Navigate { dest: b, preserve_scroll: false }]);
    assert_eq!(boxed(&view, cx, button), [60, 240, 120, 60], "the layer itself did not move");
    undone(&view, cx, button, &[]);
    assert!(is_shown(cx, "pick-Trigger"), "the new interaction is unfolded");

    // A click on the handle adds one without aiming.
    select(&view, cx, b);
    let handle = at(&view, cx, 560., 190.);
    cx.simulate_click(handle, Modifiers::default());
    assert_eq!(reactions(&view, cx, b)[0].actions, [Action::Navigate { dest: a, preserve_scroll: false }]);
}

#[gpui::test]
fn an_arrow_is_picked_retargeted_and_deleted(cx: &mut TestAppContext) {
    let (view, cx, [_, b, button]) = two_frames(cx);
    let c = view.update(cx, |this, _| {
        this.ed.connect(button, b).unwrap();
        let page = this.ed.page();
        this.ed.insert(Node::frame(NodeId(0), Rect::new(360., 400., 200., 200.)), page, None).unwrap()
    });
    select(&view, cx, b);
    // Half way between the button and the frame, in the gap between both frames.
    let mid = view.read_with(cx, |this, _| {
        let l = vouy_design_core::canvas::links::links(&this.ed.doc, this.ed.page());
        l[0].curve.at(0.7)
    });
    click(&view, cx, mid.x, mid.y);
    assert_eq!(only(&view, cx), button, "a click on the arrow selects its layer");
    view.read_with(cx, |this, _| assert_eq!(this.chosen_arrow(), Some((button, 0))));

    let before = reactions(&view, cx, button);
    drag(&view, cx, (mid.x, mid.y), (450., 500.), Modifiers::default());
    assert_eq!(reactions(&view, cx, button)[0].actions, [Action::Navigate { dest: c, preserve_scroll: false }]);
    undone(&view, cx, button, &before);
    press(cx, "z");

    click(&view, cx, mid.x, mid.y);
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.chosen_arrow().is_none() && this.ed.selection() == [button], "Escape lets go of the arrow first"));
    click(&view, cx, mid.x, mid.y);
    cx.simulate_keystrokes("delete");
    assert!(reactions(&view, cx, button).is_empty());
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(button).is_some(), "the layer stays"));
    undone(&view, cx, button, &before);
    cx.simulate_keystrokes("delete");
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(button).is_none(), "without an arrow Delete is for the layer"));

    // In the Design tab the arrows are gone.
    press(cx, "z");
    press(cx, "z");
    cx.simulate_keystrokes("alt-8");
    click(&view, cx, mid.x, mid.y);
    view.read_with(cx, |this, _| assert!(this.ed.selection().is_empty() && this.proto.arrow.is_none()));
}

#[gpui::test]
fn the_tab_edits_every_part_of_an_interaction(cx: &mut TestAppContext) {
    let (view, cx, [_, b, button]) = two_frames(cx);
    select(&view, cx, button);
    press_at(cx, "link-add");
    let r = reactions(&view, cx, button);
    assert_eq!((r[0].trigger.clone(), r[0].transition), (Trigger::OnClick, Some(DEFAULT_TRANSITION)));

    // Trigger, with its delay.
    choose(cx, "pick-Trigger", "choice-8");
    assert_eq!(reactions(&view, cx, button)[0].trigger, Trigger::AfterDelay { delay_ms: 800 });
    focus_field(&view, cx, Key::Num(Prop::Proto(Num::Delay)));
    cx.simulate_input("1500");
    cx.simulate_keystrokes("enter");
    assert_eq!(reactions(&view, cx, button)[0].trigger, Trigger::AfterDelay { delay_ms: 1500 });
    press(cx, "z");
    assert_eq!(reactions(&view, cx, button)[0].trigger, Trigger::AfterDelay { delay_ms: 800 });

    // A key is taken from the keyboard, even one that means something here.
    choose(cx, "pick-Trigger", "choice-9");
    cx.simulate_keystrokes("ctrl-shift-k");
    assert_eq!(reactions(&view, cx, button)[0].trigger, Trigger::KeyPress { keys: "Ctrl+Shift+k".into() });
    press_at(cx, "key-press");
    cx.simulate_keystrokes("delete");
    assert_eq!(reactions(&view, cx, button)[0].trigger, Trigger::KeyPress { keys: "delete".into() });
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(button).is_some() && this.proto.listening.is_none()));

    // Kind of movement, direction, length and curve.
    let motion = |view: &Entity<Workspace>, cx: &mut VisualTestContext| reactions(view, cx, button)[0].transition;
    choose(cx, "pick-Motion", "choice-5");
    assert_eq!(motion(&view, cx).unwrap().kind, TransitionKind::Push(Direction::Left));
    focus_field(&view, cx, Key::Num(Prop::Proto(Num::Duration)));
    cx.simulate_input("450");
    cx.simulate_keystrokes("enter");
    assert_eq!(motion(&view, cx).unwrap().duration_ms, 450);
    let line = place(cx, "slide-duration");
    pull(cx, line.center(), point(line.right() + px(40.), line.center().y));
    assert_eq!(motion(&view, cx).unwrap().duration_ms, 2000);
    press(cx, "z");
    assert_eq!(motion(&view, cx).unwrap().duration_ms, 450, "a drag is one step");

    let graph = place(cx, "curve");
    let before = reactions(&view, cx, button);
    pull(cx, graph.center(), point(graph.left() + px(12.), graph.top() + px(30.)));
    let Easing::Bezier(c) = motion(&view, cx).unwrap().easing else { panic!("the curve was not changed") };
    assert!(c.contains(&0.) && c.iter().all(|v| v.is_finite()), "{c:?}");
    undone(&view, cx, button, &before);
    write(cx, "text-Curve", "0.3, -0.5, 0.2, 1.5");
    assert_eq!(motion(&view, cx).unwrap().easing, Easing::Bezier([0.3, -0.5, 0.2, 1.5]));
    write(cx, "text-Curve", "3, 1");
    view.read_with(cx, |this, _| assert!(this.toast.as_ref().is_some_and(|t| t.bad)));
    assert_eq!(motion(&view, cx).unwrap().easing, Easing::Bezier([0.3, -0.5, 0.2, 1.5]));
    // The last row is a spring of one's own, which has numbers instead of a length.
    choose(cx, "pick-Curve", "choice-12");
    assert!(!is_shown(cx, "slide-duration"));
    focus_field(&view, cx, Key::Num(Prop::Proto(Num::Stiffness)));
    cx.simulate_input("320");
    cx.simulate_keystrokes("enter");
    assert_eq!(motion(&view, cx).unwrap().easing, Easing::Spring { mass: 1., stiffness: 320., damping: 18. });
    choose(cx, "pick-Motion", "choice-0");
    assert_eq!(motion(&view, cx), None);
    assert!(!is_shown(cx, "curve"));
    assert_eq!(reactions(&view, cx, button)[0].actions, [Action::Navigate { dest: b, preserve_scroll: false }], "the action stayed the same");
}

#[gpui::test]
fn actions_can_be_changed_and_added(cx: &mut TestAppContext) {
    let (view, cx, [a, b, button]) = two_frames(cx);
    let count = view.update(cx, |this, cx| {
        this.ed.connect(button, b).unwrap();
        let set = this.ed.add_variable_collection("Cart").unwrap();
        let id = this.ed.add_variable(&set, "Count", VariableKind::Number, None).unwrap();
        this.ed.select([button]);
        cx.notify();
        id
    });
    cx.run_until_parked();
    // An overlay with its place and colour.
    choose(cx, "pick-Action(Spot { list: None, at: 0 })", "choice-1");
    choose(cx, "pick-Place(Spot { list: None, at: 0 })", "choice-5");
    press_at(cx, "flag-Close with a click outside");
    let Action::OpenOverlay { dest, position, close_on_click_outside, background, .. } = reactions(&view, cx, button)[0].actions[0].clone() else { panic!() };
    assert_eq!((dest, position, close_on_click_outside), (b, OverlayPosition::BottomCenter, false));
    assert_eq!(background.unwrap().a, 0.4);
    focus_field(&view, cx, Key::Hex(Target::Veil(FIRST)));
    cx.simulate_input("ff0000");
    cx.simulate_keystrokes("enter");
    focus_field(&view, cx, Key::Num(Prop::PaintOpacity(Target::Veil(FIRST))));
    cx.simulate_input("70");
    cx.simulate_keystrokes("enter");
    let Action::OpenOverlay { background: Some(c), .. } = reactions(&view, cx, button)[0].actions[0] else { panic!() };
    assert_eq!((c.to_hex().as_str(), (c.a * 100.).round()), ("FF0000", 70.));
    press(cx, "z");
    press(cx, "z");
    let Action::OpenOverlay { background: Some(c), .. } = reactions(&view, cx, button)[0].actions[0] else { panic!() };
    assert_eq!((c.to_hex().as_str(), (c.a * 100.).round()), ("000000", 40.), "each colour is one step");

    // A second action with a sum.
    choose(cx, "add-action-None", "choice-8");
    write(cx, "text-Value(Spot { list: None, at: 1 })", "{Count} + 1");
    let list = reactions(&view, cx, button)[0].actions.clone();
    let sum = Expression::binary(BinaryOp::Add, Expression::var(count.clone()), Expression::Literal(ExprValue::Number(1.)));
    assert_eq!(list[1], Action::SetVariable { variable: count.clone(), value: sum });
    write(cx, "text-Value(Spot { list: None, at: 1 })", "{Nothing} + 1");
    view.read_with(cx, |this, _| assert!(this.toast.as_ref().is_some_and(|t| t.bad)));
    assert_eq!(reactions(&view, cx, button)[0].actions, list);

    // A condition with an action of its own. The tab is longer than the window now.
    view.update(cx, |this, cx| {
        let done = this.ed.remove_reaction(button, 0);
        this.check(done, cx);
    });
    press_at(cx, "link-add");
    choose(cx, "pick-Action(Spot { list: None, at: 0 })", "choice-10");
    write(cx, "text-Test(0, 0)", "{Count} > 2");
    choose(cx, "add-action-Some((0, 0))", "choice-0");
    let Action::Conditional { branches, otherwise } = &reactions(&view, cx, button)[0].actions[0] else { panic!() };
    assert_eq!(branches[0].1, [Action::Navigate { dest: b, preserve_scroll: false }]);
    assert!(otherwise.is_empty());

    // An address, and one that cannot be opened.
    choose(cx, "pick-Action(Spot { list: None, at: 0 })", "choice-6");
    write(cx, "text-Url(Spot { list: None, at: 0 })", "vo.uy/design");
    assert_eq!(reactions(&view, cx, button)[0].actions, [Action::OpenUrl { url: "https://vo.uy/design".into(), new_tab: true }]);
    write(cx, "text-Url(Spot { list: None, at: 0 })", "file:///etc/passwd");
    assert_eq!(reactions(&view, cx, button)[0].actions, [Action::OpenUrl { url: "https://vo.uy/design".into(), new_tab: true }]);
    assert!(!is_shown(cx, "pick-Motion"), "a link has no animation");
    press_at(cx, "link-0");
    assert!(!is_shown(cx, "pick-Trigger"), "it folds");
    let _ = a;
}

#[gpui::test]
fn flows_scrolling_and_the_screen(cx: &mut TestAppContext) {
    let (view, cx, [a, b, button]) = two_frames(cx);
    select(&view, cx, a);
    press_at(cx, "flow-add");
    write(cx, "text-Flow(NodeId(0))".replace("NodeId(0)", &format!("{a:?}")).leak(), "Order food");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.flows[0].name, "Order food"));
    choose(cx, "pick-Scrolling", "choice-1");
    view.read_with(cx, |this, _| assert_eq!(this.ed.prototype(a).unwrap().overflow, Overflow::Vertical));
    select(&view, cx, button);
    press_at(cx, "scroll-Fixed");
    view.read_with(cx, |this, _| assert_eq!(this.ed.scroll_position(button), ScrollPosition::Fixed));
    press(cx, "z");
    view.read_with(cx, |this, _| assert_eq!(this.ed.scroll_position(button), ScrollPosition::Scrolls));

    // Two layers at once.
    view.update(cx, |this, cx| {
        this.ed.select([a, b]);
        cx.notify();
    });
    choose(cx, "pick-Scrolling", "choice-3");
    view.read_with(cx, |this, _| assert!([a, b].iter().all(|id| this.ed.prototype(*id).unwrap().overflow == Overflow::Both)));

    view.update(cx, |this, cx| {
        this.ed.select([]);
        cx.notify();
    });
    choose(cx, "pick-Device", "choice-1");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.prototype_device.preset.as_deref(), Some(DEVICES[0].0)));
    let label = place(cx, "label-Num(Proto(Width))").center();
    pull(cx, label, point(label.x + px(20.), label.y));
    view.read_with(cx, |this, _| {
        let d = &this.ed.doc.prototype_device;
        assert_eq!((d.preset.clone(), d.size.unwrap().x), (None, DEVICES[0].1[0] + 20.));
    });
    focus_field(&view, cx, Key::Hex(Target::Screen));
    cx.simulate_input("eeeeee");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.prototype_device.background.unwrap().to_hex(), "EEEEEE"));
    press(cx, "z");
    press(cx, "z");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.prototype_device.preset.as_deref(), Some(DEVICES[0].0)));
    press(cx, "z");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.prototype_device, PrototypeDevice::default()));

    press_at(cx, "flow-play-0");
    view.read_with(cx, |this, _| assert!(this.preview));
    assert_eq!(showing(&view, cx), a);
    press_at(cx, "show-done");
    press_at(cx, "flow-remove-0");
    view.read_with(cx, |this, _| assert!(this.ed.doc.flows.is_empty()));
}

#[gpui::test]
fn presenting_plays_the_links(cx: &mut TestAppContext) {
    let (view, cx, [a, b, button]) = two_frames(cx);
    view.update(cx, |this, _| {
        this.ed.connect(button, b).unwrap();
        this.ed.set_reaction(button, 0, Reaction { transition: Some(DEFAULT_TRANSITION), ..this.ed.prototype(button).unwrap().reactions[0].clone() }).unwrap();
    });
    press(cx, "p");
    cx.run_until_parked();
    assert_eq!(showing(&view, cx), a);
    let hot = on_screen(&view, cx, 100., 230.);
    cx.simulate_mouse_move(hot, None, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!(this.cursor(hot), gpui::CursorStyle::PointingHand));
    let cold = on_screen(&view, cx, 100., 50.);
    cx.simulate_click(cold, Modifiers::default());
    view.read_with(cx, |this, _| assert!(this.show_moves(), "a click on nothing points out the links"));
    wait(&view, cx, 1000);
    view.read_with(cx, |this, _| assert!(!this.show_moves(), "nothing is drawn while nothing moves"));

    cx.simulate_click(hot, Modifiers::default());
    assert_eq!(showing(&view, cx), b);
    view.read_with(cx, |this, _| assert!(this.show_moves()));
    wait(&view, cx, 400);
    view.read_with(cx, |this, _| assert!(!this.show_moves()));

    cx.simulate_keystrokes("backspace");
    assert_eq!(showing(&view, cx), a);
    cx.simulate_keystrokes("right");
    assert_eq!(showing(&view, cx), b);
    cx.simulate_keystrokes("right left");
    assert_eq!(showing(&view, cx), a);
    press_at(cx, "show-next");
    press_at(cx, "show-back");
    assert_eq!(showing(&view, cx), a);
    cx.simulate_keystrokes("right r");
    assert_eq!(showing(&view, cx), a, "R starts again");

    // The size of the screen.
    let scale = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.screen_area().unwrap().1);
    assert!(scale(&view, cx) > 1.5);
    cx.simulate_keystrokes("z");
    assert_eq!(scale(&view, cx), 1.);
    press_at(cx, "show-size");
    assert!(scale(&view, cx) > 1.5);

    // The list of flows and frames.
    press_at(cx, "show-name");
    press_at(cx, "show-frame-1");
    let shown = showing(&view, cx);
    press_at(cx, "show-name");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.preview && this.menu.is_none(), "Escape closes the list first"));
    assert!([a, b].contains(&shown));
    let before = view.read_with(cx, |this, _| this.ed.rev());
    cx.simulate_keystrokes("delete");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(!this.preview && this.proto.show.is_none() && this.ed.rev() == before));
    // The keys are back at the canvas.
    cx.simulate_keystrokes("r");
    view.read_with(cx, |this, _| assert_ne!(this.tool, Tool::Select));
}

#[gpui::test]
fn time_keys_and_the_wheel_reach_the_prototype(cx: &mut TestAppContext) {
    let (view, cx, [a, b, button]) = two_frames(cx);
    view.update(cx, |this, _| {
        let go = |to| vec![Action::Navigate { dest: to, preserve_scroll: false }];
        this.ed.add_reaction(a, Reaction { trigger: Trigger::AfterDelay { delay_ms: 500 }, actions: go(b), transition: None }).unwrap();
        this.ed.add_reaction(b, Reaction { trigger: Trigger::KeyPress { keys: "r".into() }, actions: go(a), transition: None }).unwrap();
        this.ed.place(&[button], ops::Placement { h: Some(400.), ..Default::default() }).unwrap();
        this.ed.set_overflow(&[a], Overflow::Vertical).unwrap();
        this.ed.select([]);
    });
    press(cx, "p");
    cx.run_until_parked();
    let p = on_screen(&view, cx, 100., 100.);
    let delta = ScrollDelta::Pixels(point(px(0.), px(-60.)));
    cx.simulate_event(ScrollEvent { position: p, delta, ..Default::default() });
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.proto.show.as_ref().unwrap().player.scroll_of(a).y > 10.));
    // Nothing is drawn meanwhile, only the timer runs.
    cx.executor().advance_clock(std::time::Duration::from_millis(520));
    cx.run_until_parked();
    assert_eq!(showing(&view, cx), b);
    cx.simulate_keystrokes("r");
    assert_eq!(showing(&view, cx), a, "a key of the prototype comes before the one of the app");
    press(cx, "p");
    view.read_with(cx, |this, _| assert!(!this.preview));
}

#[gpui::test]
fn a_link_is_shown_in_full_before_it_opens(cx: &mut TestAppContext) {
    let (view, cx, [_, _, button]) = two_frames(cx);
    let url = format!("https://vo.uy/{}?next=evil", "long/".repeat(40));
    view.update(cx, |this, _| {
        let open = Action::OpenUrl { url: url.clone(), new_tab: true };
        this.ed.add_reaction(button, Reaction { trigger: Trigger::OnClick, actions: vec![open], transition: None }).unwrap();
    });
    press(cx, "p");
    cx.run_until_parked();
    let p = on_screen(&view, cx, 100., 230.);
    cx.simulate_click(p, Modifiers::default());
    view.read_with(cx, |this, _| assert!(matches!(&this.dialog, Some(Dialog::Link(list)) if *list == [url.clone()])));
    cx.simulate_keystrokes("enter");
    assert!(cx.opened_url().is_none(), "Enter does not open it by accident");
    press_at(cx, "link-cancel");
    assert!(cx.opened_url().is_none());
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.preview));
    cx.simulate_click(p, Modifiers::default());
    press_at(cx, "link-open");
    assert_eq!(cx.opened_url(), Some(url));
}

/// The work runs on threads of its own, which the clock of the test does not wait for.
fn until(view: &Entity<Workspace>, cx: &mut VisualTestContext, done: impl Fn(&Workspace) -> bool) {
    for _ in 0..1500 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| done(this)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("it took too long");
}

#[gpui::test]
fn exports_a_web_page_and_a_gif(cx: &mut TestAppContext) {
    let dir = home().join("proto");
    std::fs::create_dir_all(&dir).unwrap();
    let (view, cx, [a, b, button]) = two_frames(cx);
    let run = |cx: &mut VisualTestContext, cmd: Cmd| {
        cx.update(|window, cx| view.update(cx, |this, cx| this.run(cmd, window, cx)));
        cx.run_until_parked();
    };
    view.read_with(cx, |this, _| assert!(!this.can(Cmd::ExportGif)));
    run(cx, Cmd::ExportGif);
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.toast.is_some(), "it says what to do instead"));
    view.update(cx, |this, _| {
        let at = this.ed.connect(button, b).unwrap();
        this.ed.set_reaction(button, at, Reaction { transition: Some(DEFAULT_TRANSITION), ..this.ed.prototype(button).unwrap().reactions[0].clone() }).unwrap();
        let set = this.ed.add_variable_collection("Cart").unwrap();
        let count = this.ed.add_variable(&set, "Count", VariableKind::Number, None).unwrap();
        let set = Action::SetVariable { variable: count, value: Expression::Literal(ExprValue::Number(2.)) };
        this.ed.add_reaction(b, Reaction { trigger: Trigger::OnClick, actions: vec![set], transition: None }).unwrap();
        this.ed.select([button]);
    });

    run(cx, Cmd::ExportWeb);
    view.read_with(cx, |this, _| assert!(matches!(&this.dialog, Some(Dialog::Web(job)) if job.start == a)));
    press_at(cx, "job-go");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(dir.join("walk")));
    until(&view, cx, |this| !matches!(this.dialog, Some(Dialog::Web(_))));
    let html = std::fs::read_to_string(dir.join("walk.html")).unwrap();
    assert!(html.to_lowercase().starts_with("<!doctype html>"));
    view.read_with(cx, |this, _| {
        assert!(matches!(&this.dialog, Some(Dialog::WebNotes(notes)) if !notes.is_empty()), "variables do not work there, and it says so");
        assert_eq!(this.toast.as_ref().unwrap().text, "Saved walk.html with 2 screens.");
    });
    press_at(cx, "notes-done");

    // A file that is there already is not replaced when its ending was added here.
    run(cx, Cmd::ExportWeb);
    cx.simulate_keystrokes("enter");
    cx.simulate_new_path_selection(|_| Some(dir.join("walk")));
    until(&view, cx, |this| matches!(&this.dialog, Some(Dialog::Web(job)) if !job.busy) && this.toast.as_ref().is_some_and(|t| t.bad));
    cx.simulate_keystrokes("escape");

    run(cx, Cmd::ExportGif);
    press_at(cx, "job-go");
    cx.simulate_new_path_selection(|_| Some(dir.join("walk.gif")));
    until(&view, cx, |this| this.dialog.is_none());
    assert!(std::fs::read(dir.join("walk.gif")).unwrap().starts_with(b"GIF89a"));
}

#[gpui::test]
fn a_page_without_frames_says_so(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    press(cx, "p");
    cx.run_until_parked();
    assert!(place(cx, "show-done").bottom() < px(820.));
    view.read_with(cx, |this, _| assert!(this.preview && this.proto.show.is_none()));
    press_at(cx, "show-done");
    view.read_with(cx, |this, _| assert!(!this.preview));
}

#[gpui::test]
fn the_tab_fits_a_narrow_window(cx: &mut TestAppContext) {
    let (view, cx, [_, b, button]) = two_frames(cx);
    view.update(cx, |this, _| {
        this.ed.connect(button, b).unwrap();
        this.ed.select([button]);
    });
    cx.simulate_resize(size(px(640.), px(480.)));
    for name in ["pick-Trigger", "pick-Motion", "link-add"] {
        let r = place(cx, name);
        assert!(r.left() >= px(0.) && r.right() <= px(640.), "{name}: {r:?}");
    }
    press(cx, "p");
    let bar = place(cx, "show-bar");
    assert!(bar.left() >= px(0.) && bar.right() <= px(640.) && bar.bottom() <= px(480.), "{bar:?}");
}

// ----- pictures

/// A small app for walks with four screens that lead to each other.
pub fn walks(this: &mut Workspace) {
    let ed = &mut this.ed;
    let color = |hex: &str| Color::from_hex(hex).unwrap();
    let shape = |ed: &mut Editor, kind, name: &str, r: [f32; 4], fill: &str, round: f32| {
        let mut draw = Draw::begin(ed, kind, Vec2::new(r[0], r[1]), None);
        draw.update(Vec2::new(r[0] + r[2], r[1] + r[3]), Mods::default(), 0.);
        let id = draw.finish(ed).unwrap().unwrap();
        ed.rename(id, name).unwrap();
        let ends: Vec<Color> = fill.split(' ').map(color).collect();
        ed.edit_nodes(&[id], |n| {
            n.corner_radii = [round; 4];
            n.fills = vec![match ends.as_slice() {
                [a, b] => Paint {
                    kind: PaintKind::LinearGradient {
                        handles: [Vec2::new(0., 0.), Vec2::new(0.4, 1.), Vec2::new(1., 0.)],
                        stops: vec![GradientStop { pos: 0., color: *a }, GradientStop { pos: 1., color: *b }],
                    },
                    ..Paint::solid(*a)
                },
                list => Paint::solid(list[0]),
            }];
        })
        .unwrap();
        id
    };
    let write = |ed: &mut Editor, text: &str, x: f32, y: f32, px: f32, weight: u16, hex: &str| {
        let id = new_text(ed, Vec2::new(x, y)).unwrap();
        ed.set_text(id, text).unwrap();
        ed.edit_nodes(&[id], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                (t.style.font_size, t.style.font_weight) = (px, weight);
                t.style.fills = vec![Paint::solid(color(hex))];
            }
        })
        .unwrap();
        let home = ed.doc.get(id).and_then(|n| n.parent).and_then(|p| ed.bounds(p)).map_or((0., 0.), |b| (b.x, b.y));
        ed.place(&[id], ops::Placement { x: Some(x - home.0), y: Some(y - home.1), ..Default::default() }).unwrap();
        id
    };
    use Shape::{Ellipse as E, Frame as F, Rectangle as R};
    let ink = "1D2420";
    let sky = "F7B267 D1495B";

    let today = shape(ed, F, "Today", [0., 0., 393., 852.], "F7F5EF", 0.);
    write(ed, "Tuesday", 24., 70., 15., 500, "7C857F");
    write(ed, "Your walks", 24., 92., 34., 700, ink);
    shape(ed, E, "Avatar", [322., 86., 44., 44.], "6A9C78 2F5D50", 0.);
    let card = shape(ed, R, "Picture", [24., 160., 342., 250.], sky, 28.);
    shape(ed, E, "Sun", [214., 196., 104., 104.], "FFE3B3", 0.);
    write(ed, "River loop", 48., 322., 26., 700, "FFFFFF");
    write(ed, "40 min, 3.2 km, easy", 48., 358., 15., 500, "FFE9D6");
    write(ed, "This week", 24., 442., 20., 600, ink);
    for (i, (name, more, fill)) in [
        ("Old harbour", "Saturday, 55 min", "7FB7BE 2D7D90"),
        ("Pine hill", "Sunday, 1 h 20 min", "A3B18A 588157"),
        ("Night market", "Friday, 30 min", "9D8DF1 5A4FCF"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 484. + i as f32 * 92.;
        shape(ed, R, &format!("Row {}", i + 1), [24., y, 342., 78.], "FFFFFF", 20.);
        shape(ed, R, "Thumb", [34., y + 10., 58., 58.], fill, 14.);
        write(ed, name, 108., y + 17., 17., 600, ink);
        write(ed, more, 108., y + 42., 14., 400, "7C857F");
    }
    let bar = shape(ed, F, "Tab bar", [24., 756., 342., 64.], "1D2420", 32.);
    for (i, on) in [true, false, false, false].into_iter().enumerate() {
        shape(ed, E, "Tab", [64. + i as f32 * 74., 776., 24., 24.], if on { "F7B267" } else { "56605A" }, 0.);
    }

    let walk = shape(ed, F, "River loop", [510., 0., 393., 852.], "F7F5EF", 0.);
    shape(ed, R, "Picture", [510., 0., 393., 430.], sky, 0.);
    shape(ed, E, "Sun", [690., 96., 150., 150.], "FFE3B3", 0.);
    let back = shape(ed, R, "Back", [534., 64., 84., 40.], "FFFFFF", 20.);
    write(ed, "Back", 559., 74., 15., 600, ink);
    write(ed, "River loop", 534., 462., 34., 700, ink);
    write(ed, "Along the water to the old bridge, then\nback through the park. Flat all the way.", 534., 512., 16., 400, "5C655F");
    for (i, (big, small)) in [("40", "minutes"), ("3.2", "kilometres"), ("12", "metres up")].into_iter().enumerate() {
        let x = 534. + i as f32 * 116.;
        shape(ed, R, "Fact", [x, 588., 106., 88.], "FFFFFF", 20.);
        write(ed, big, x + 14., 602., 24., 700, ink);
        write(ed, small, x + 14., 638., 13., 400, "7C857F");
    }
    let invite = shape(ed, R, "Invite", [534., 740., 342., 60.], ink, 30.);
    write(ed, "Invite a friend", 645., 758., 17., 600, "FFFFFF");

    let sheet = shape(ed, F, "Invite sheet", [1020., 0., 393., 420.], "FFFFFF", 0.);
    ed.edit_nodes(&[sheet], |n| n.corner_radii = [28., 28., 0., 0.]).unwrap();
    write(ed, "Who comes along?", 1044., 36., 24., 700, ink);
    for (i, (name, fill)) in [("Ada", "F7B267 D1495B"), ("Ben", "7FB7BE 2D7D90"), ("Cleo", "9D8DF1 5A4FCF"), ("Dan", "A3B18A 588157")].into_iter().enumerate() {
        let x = 1044. + i as f32 * 88.;
        shape(ed, E, name, [x, 100., 72., 72.], fill, 0.);
        write(ed, name, x + 22., 184., 14., 500, "5C655F");
    }
    write(ed, "They get a message with the meeting point.", 1044., 236., 14., 400, "7C857F");
    let send = shape(ed, R, "Send", [1044., 320., 342., 60.], "D1495B", 30.);
    write(ed, "Send", 1194., 338., 17., 600, "FFFFFF");

    let done = shape(ed, F, "See you", [1020., 520., 393., 852.], "2F5D50 14302A", 0.);
    shape(ed, E, "Moon", [1155., 760., 120., 120.], "FFE3B3", 0.);
    write(ed, "See you at six", 1097., 930., 34., 700, "FFFFFF");
    write(ed, "At the old bridge", 1155., 980., 16., 400, "B7CCC2");

    let push = Transition { kind: TransitionKind::SmartAnimate, easing: Easing::EaseInOut, duration_ms: 420 };
    ed.connect(card, walk).unwrap();
    let mut r = ed.prototype(card).unwrap().reactions[0].clone();
    r.transition = Some(push);
    ed.set_reaction(card, 0, r).unwrap();
    ed.add_reaction(back, Reaction { trigger: Trigger::OnClick, actions: vec![Action::Back], transition: Some(push) }).unwrap();
    let overlay = Action::OpenOverlay {
        dest: sheet,
        position: OverlayPosition::BottomCenter,
        offset: Vec2::ZERO,
        close_on_click_outside: true,
        background: Some(Color::BLACK.with_alpha(0.45)),
    };
    let up = Transition { kind: TransitionKind::MoveIn(Direction::Top), easing: Easing::Bezier([0.2, 0.9, 0.3, 1.]), duration_ms: 360 };
    ed.add_reaction(invite, Reaction { trigger: Trigger::OnClick, actions: vec![overlay], transition: Some(up) }).unwrap();
    let go = Action::Navigate { dest: done, preserve_scroll: false };
    ed.add_reaction(send, Reaction { trigger: Trigger::OnClick, actions: vec![go], transition: Some(DEFAULT_TRANSITION) }).unwrap();
    let home = Action::Navigate { dest: today, preserve_scroll: false };
    ed.add_reaction(done, Reaction { trigger: Trigger::AfterDelay { delay_ms: 2500 }, actions: vec![home], transition: Some(DEFAULT_TRANSITION) }).unwrap();
    ed.set_overflow(&[today], Overflow::Vertical).unwrap();
    ed.set_scroll_position(&[bar], ScrollPosition::Fixed).unwrap();
    ed.add_flow(today, Some("Plan a walk")).unwrap();
    ed.add_flow(walk, Some("Shared link")).unwrap();
    let (name, size, _) = DEVICES[0];
    ed.set_prototype_device(PrototypeDevice { preset: Some(name.into()), size: Some(Vec2::new(size[0], size[1])), background: Some(color("101312")) }).unwrap();
    ed.doc.name = "Walks".into();
    this.right_tab = RightTab::Prototype;
    this.ed.select([card]);
}

/// Saves pictures of the prototype surfaces when `VOUY_DESIGN_SHOTS` names a folder.
#[test]
fn pictures_of_prototypes() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(PathBuf::from) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use vouy_design_core::prefs::ThemeChoice::{self, Dark, Light};
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    /// Acts on the window once it was drawn, and says how long to wait until the picture.
    type Then = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>) -> u64;
    fn pick(this: &mut Workspace, name: &str) {
        let id = named(this, name);
        this.ed.select([id]);
    }
    fn play(this: &mut Workspace, cx: &mut gpui::Context<Workspace>, x: f32, y: f32) {
        let (area, scale) = this.screen_area().unwrap();
        let p = point(area.left() + px(x * scale), area.top() + px(y * scale));
        this.show_move(Some(p), cx);
        this.show_down(p, cx);
        this.mouse_up(cx);
    }
    let still: Then = |_, _, _| 1000;
    let wide = (1440., 900.);
    type Shot = (&'static str, ThemeChoice, (f32, f32), Setup, Then);
    let shots: Vec<Shot> = vec![
        ("link-dark", Dark, wide, |this, _, _| walks(this), still),
        ("link-light", Light, wide, |this, _, _| walks(this), still),
        (
            "flows-light",
            Light,
            wide,
            |this, _, _| {
                walks(this);
                this.ed.select([]);
            },
            still,
        ),
        (
            "flows-dark",
            Dark,
            wide,
            |this, _, _| {
                walks(this);
                this.ed.select([]);
            },
            still,
        ),
        (
            "overlay-dark",
            Dark,
            (1440., 1000.),
            |this, _, _| {
                walks(this);
                pick(this, "Invite");
            },
            still,
        ),
        (
            "frame-light",
            Light,
            wide,
            |this, _, _| {
                walks(this);
                pick(this, "Today");
            },
            still,
        ),
        (
            "arrow-light",
            Light,
            wide,
            |this, _, _| {
                walks(this);
                pick(this, "Send");
                let id = this.ed.selection()[0];
                this.proto.arrow = Some((id, 0));
            },
            still,
        ),
        (
            "condition-dark",
            Dark,
            (1440., 1000.),
            |this, _, _| {
                walks(this);
                let set = this.ed.add_variable_collection("Trip").unwrap();
                let count = this.ed.add_variable(&set, "Friends", VariableKind::Number, None).unwrap();
                let id = named(this, "Send");
                let mut r = this.ed.prototype(id).unwrap().reactions[0].clone();
                let test = Expression::binary(BinaryOp::Gt, Expression::var(count.clone()), Expression::Literal(ExprValue::Number(0.)));
                let more = Action::SetVariable { variable: count.clone(), value: Expression::Literal(ExprValue::Number(1.)) };
                r.actions = vec![Action::Conditional { branches: vec![(test, r.actions)], otherwise: vec![more] }];
                this.ed.set_reaction(id, 0, r).unwrap();
                this.ed.select([id]);
            },
            still,
        ),
        (
            "spring-light",
            Light,
            wide,
            |this, _, _| {
                walks(this);
                let id = this.ed.selection()[0];
                let mut r = this.ed.prototype(id).unwrap().reactions[0].clone();
                r.trigger = Trigger::KeyPress { keys: "Ctrl+Enter".into() };
                r.transition = Some(Transition {
                    kind: TransitionKind::SmartAnimate,
                    easing: Easing::Spring { mass: 1., stiffness: 320., damping: 18. },
                    duration_ms: 420,
                });
                this.ed.set_reaction(id, 0, r).unwrap();
                let more = Reaction {
                    trigger: Trigger::MouseEnter { delay_ms: 0 },
                    actions: vec![Action::OpenUrl { url: "https://vo.uy".into(), new_tab: true }],
                    transition: None,
                };
                this.ed.add_reaction(id, more).unwrap();
                this.proto.open = Some((id, Some(0)));
                this.ed.select([id]);
            },
            still,
        ),
        (
            "pull-dark",
            Dark,
            wide,
            |this, _, _| {
                walks(this);
                pick(this, "Send");
            },
            |this, window, cx| {
                let id = this.ed.selection()[0];
                let b = this.ed.bounds(id).unwrap();
                let spot = |x, y| {
                    let p = this.view.to_screen(Vec2::new(x, y));
                    this.area.origin + point(px(p.x), px(p.y))
                };
                let (from, to) = (spot(b.x + b.w, b.y + b.h / 2.), spot(700., 300.));
                assert!(this.link_down(from, window, cx));
                this.mouse_move(to, Modifiers::default(), cx);
                400
            },
        ),
        (
            "menu-light",
            Light,
            wide,
            |this, _, _| {
                walks(this);
                let menu = crate::overlays::menus::Menu::Choose(crate::panels::right::Choice::Proto(Pick::Action(FIRST)));
                this.menu = Some((menu, point(px(1190.), px(230.))));
            },
            still,
        ),
        (
            "curves-dark",
            Dark,
            wide,
            |this, _, _| {
                walks(this);
                let menu = crate::overlays::menus::Menu::Choose(crate::panels::right::Choice::Proto(Pick::Curve));
                this.menu = Some((menu, point(px(1190.), px(330.))));
            },
            still,
        ),
        ("narrow-dark", Dark, (760., 620.), |this, _, _| walks(this), still),
        (
            "app-menu-light",
            Light,
            (1280., 820.),
            |this, _, _| {
                walks(this);
                this.menu = Some((crate::overlays::menus::Menu::App, point(px(20.), px(48.))));
            },
            still,
        ),
        (
            "web-dark",
            Dark,
            (1280., 820.),
            |this, window, cx| {
                walks(this);
                this.show_web(window, cx);
            },
            still,
        ),
        (
            "web-notes-light",
            Light,
            (1280., 820.),
            |this, _, _| {
                walks(this);
                let notes = [
                    "Smart animate between overlays or variants is a dissolve in the exported file.",
                    "Variables and conditions do nothing in the exported file.",
                ];
                this.dialog = Some(Dialog::WebNotes(notes.map(String::from).into()));
            },
            still,
        ),
        (
            "gif-light",
            Light,
            (1280., 820.),
            |this, _, cx| {
                walks(this);
                this.show_gif(cx);
            },
            still,
        ),
        (
            "present-dark",
            Dark,
            (1280., 820.),
            |this, window, cx| {
                walks(this);
                this.present(None, window, cx);
            },
            still,
        ),
        (
            "present-hint",
            Light,
            (1280., 820.),
            |this, window, cx| {
                walks(this);
                this.present(None, window, cx);
            },
            |this, _, cx| {
                play(this, cx, 200., 120.);
                200
            },
        ),
        (
            "present-moving",
            Dark,
            (1280., 820.),
            |this, window, cx| {
                walks(this);
                this.present(None, window, cx);
            },
            |this, _, cx| {
                play(this, cx, 180., 300.);
                200
            },
        ),
        (
            "present-overlay",
            Light,
            (1280., 820.),
            |this, window, cx| {
                walks(this);
                let walk = named(this, "Picture");
                let walk = this.ed.doc.nodes.values().find(|n| n.name == "River loop" && n.kind.frame_props().is_some()).map_or(walk, |n| n.id);
                this.present(Some(walk), window, cx);
            },
            |this, _, cx| {
                play(this, cx, 180., 770.);
                600
            },
        ),
        (
            "present-menu",
            Dark,
            (1280., 820.),
            |this, window, cx| {
                walks(this);
                this.present(None, window, cx);
            },
            |this, _, _| {
                this.menu = Some((crate::overlays::menus::Menu::Show, point(px(560.), px(780.))));
                600
            },
        ),
        (
            "present-narrow",
            Dark,
            (520., 700.),
            |this, window, cx| {
                walks(this);
                this.present(None, window, cx);
            },
            still,
        ),
        ("present-empty", Light, (1000., 640.), |this, window, cx| this.present(None, window, cx), still),
        (
            "open-link",
            Dark,
            (1280., 820.),
            |this, window, cx| {
                walks(this);
                this.present(None, window, cx);
            },
            |this, _, _| {
                this.dialog = Some(Dialog::Link(vec!["https://maps.example.com/places/old-bridge?from=walks&meet=18:00&zoom=15".into()]));
                600
            },
        ),
    ];
    let only = std::env::var("VOUY_DESIGN_SHOT").ok();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    for (name, theme, (w, h), setup, then) in shots.into_iter().filter(|s| only.as_ref().is_none_or(|o| s.0.contains(o.as_str()))) {
        let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
        let act = |cx: &mut gpui::HeadlessAppContext, f: &mut dyn FnMut(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>)| {
            cx.update_window(window.into(), |view, window, cx| view.downcast::<Workspace>().unwrap().update(cx, |this, cx| f(this, window, cx))).unwrap();
        };
        cx.run_until_parked();
        act(&mut cx, &mut |this, window, cx| {
            crate::theme::Theme::apply(theme, cx);
            this.ed = crate::workspace::blank(cx);
            this.tiles.reset();
            this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
            setup(this, window, cx);
            this.fit_pending = !this.preview;
            cx.notify();
        });
        let run = |cx: &mut gpui::HeadlessAppContext, ms: u64| {
            for _ in 0..ms / 40 {
                std::thread::sleep(std::time::Duration::from_millis(16));
                cx.advance_clock(std::time::Duration::from_millis(40));
                cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
                cx.run_until_parked();
            }
        };
        run(&mut cx, 1000);
        let mut ms = 0;
        act(&mut cx, &mut |this, window, cx| {
            ms = then(this, window, cx);
            cx.notify();
        });
        run(&mut cx, ms);
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}

#[gpui::test]
fn a_shortcut_can_be_recorded_and_goes_back_with_the_preset(cx: &mut TestAppContext) {
    use crate::commands::Cmd;
    let (view, cx) = blank(cx);
    let before = Cmd::Group.hint();
    view.update_in(cx, |this, window, cx| this.run(Cmd::Shortcuts, window, cx));
    press_at(cx, "keys-figma");
    view.update(cx, |this, _| assert!(this.prefs.figma_keys));
    press_at(cx, "keys-own");
    view.update_in(cx, |this, window, cx| this.record_keys(Cmd::Group, window, cx));
    cx.simulate_keystrokes("alt-shift-u");
    view.update(cx, |this, _| {
        assert_eq!(this.prefs.shortcuts.get("Group").map(String::as_str), Some("alt-shift-u"));
        assert!(this.recording.is_none());
    });
    assert_ne!(Cmd::Group.hint(), before);
    view.update_in(cx, |this, window, cx| this.record_keys(Cmd::Group, window, cx));
    cx.simulate_keystrokes("escape");
    view.update(cx, |this, _| assert!(this.dialog.is_some() && this.recording.is_none()));
    press_at(cx, "keys-own");
    assert_eq!(Cmd::Group.hint(), before);
}

#[gpui::test]
fn a_layer_is_made_draggable_and_a_text_a_form_field_in_the_panel(cx: &mut TestAppContext) {
    let (view, cx, [a, _, _]) = two_frames(cx);
    let text = view.update(cx, |this, cx| {
        let text = this.ed.insert(Node::text(NodeId(0), Rect::new(20., 20., 80., 16.), "Email", Default::default()), a, None).unwrap();
        this.ed.select([text]);
        cx.notify();
        text
    });
    choose(cx, "pick-Drag", "choice-1");
    choose(cx, "pick-Field", "choice-2");
    view.read_with(cx, |this, _| {
        let props = this.ed.prototype(text).unwrap();
        assert!(props.drag.as_ref().is_some_and(|d| d.max.x > 0. && d.max.y == 0.));
        assert_eq!(props.field.as_ref().map(|f| f.kind), Some(FieldKind::Email));
    });
}
