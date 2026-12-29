use super::*;
use crate::ops::prototype::tests::{go, number, on, two, variants};
use crate::ops::prototype::{DEFAULT_TRANSITION, ScrollPosition};
use crate::ops::testing::*;
use vds_doc::{Constraint, Direction, DragRule, Expression, Field, FieldKind, Node, Overflow, PrototypeDevice};

const P: Vec2 = Vec2::new(20., 20.);

fn anim(kind: TransitionKind, ms: u32) -> Option<Transition> {
    Some(Transition { kind, easing: Easing::Linear, duration_ms: ms })
}

fn paint(e: &mut Editor, id: NodeId, c: Color) {
    e.edit_nodes(&[id], |n| n.fills = vec![Paint::solid(c)]).unwrap();
}

fn play(e: &Editor, start: NodeId) -> Player {
    let mut p = Player::new(&e.doc, start).unwrap();
    p.tick(1000.);
    p
}

fn click(p: &mut Player, at: Vec2) -> bool {
    p.pointer_down(at);
    p.pointer_up(at)
}

/// The box of a layer in the scene, by name.
fn find(p: &mut Player, name: &str) -> Vec<(Rect, f32)> {
    let scene = p.scene();
    let mut out = Vec::new();
    scene.doc.walk(scene.page, |n, _| {
        if n.name == name {
            let mut opacity = 1.;
            let mut at = Some(n.id);
            while let Some(n) = at.and_then(|id| scene.doc.get(id)) {
                opacity *= n.opacity;
                at = n.parent;
            }
            let r = crate::editor::node_bounds(&scene.doc, n.id).unwrap();
            out.push((Rect::new(r.x.round(), r.y.round(), r.w.round(), r.h.round()), (opacity * 100.).round() / 100.));
        }
    });
    out
}

fn at(p: &mut Player, name: &str) -> [f32; 5] {
    let all = find(p, name);
    assert_eq!(all.len(), 1, "{name}: {all:?}");
    let (r, o) = all[0];
    [r.x, r.y, r.w, r.h, o]
}

fn pixel(p: &mut Player, x: u32, y: u32) -> [u8; 4] {
    let px = p.render(1.).unwrap().pixel(x, y).unwrap();
    [px.red(), px.green(), px.blue(), px.alpha()]
}

/// Two frames named A and B with the rectangle "Button" in A, which has `r`.
fn pair(r: impl FnOnce(NodeId) -> Reaction) -> (Editor, NodeId, NodeId, NodeId) {
    let mut e = editor();
    let (a, b, button) = two(&mut e);
    for (id, name) in [(a, "A"), (b, "B"), (button, "Button")] {
        e.rename(id, name).unwrap();
    }
    e.add_reaction(button, r(b)).unwrap();
    (e, a, b, button)
}

#[test]
fn a_click_goes_to_the_frame_and_back_returns() {
    let (mut e, a, b, _) = pair(go);
    e.add_reaction(b, on(Trigger::OnClick, Action::Back)).unwrap();
    let before = json(&e);
    let mut p = play(&e, a);
    assert_eq!((p.frame(), p.can_go_back(), p.size()), (a, false, Vec2::new(100., 100.)));
    assert!(!p.back());
    assert!(!click(&mut p, Vec2::new(90., 90.)), "nothing is there");
    assert_eq!(p.frame(), a);
    assert!(p.is_hotspot(P) && !p.is_hotspot(Vec2::new(90., 90.)));
    assert_eq!(p.hotspots(), [Rect::new(10., 10., 20., 20.)]);
    assert!(click(&mut p, P));
    assert_eq!((p.frame(), p.can_go_back()), (b, true));
    let t = p.tick(1001.);
    assert_eq!(t, Tick { changed: true, moving: false, wake: None });
    assert_eq!(p.tick(1002.), Tick::default());
    assert!(click(&mut p, P));
    assert_eq!((p.frame(), p.can_go_back()), (a, false));
    click(&mut p, P);
    p.restart();
    assert_eq!((p.frame(), p.can_go_back()), (a, false));
    assert!(p.tick(1003.).changed);
    assert_eq!(json(&e), before);
}

#[test]
fn it_needs_a_frame_to_start_from() {
    let mut e = editor();
    let page = e.page();
    assert_eq!(Player::start_on(&e.doc, page), None);
    let loose = rect(&mut e, page, 0., 0., 10., 10.);
    assert!(Player::new(&e.doc, loose).is_err());
    assert!(Player::new(&e.doc, NodeId(777)).is_err());
    let (a, b, r) = two(&mut e);
    assert_eq!(Player::start_on(&e.doc, page), Some(a));
    e.add_flow(b, None).unwrap();
    assert_eq!(Player::start_on(&e.doc, page), Some(b));
    assert_eq!(Player::new(&e.doc, r).unwrap().frame(), a);
}

#[test]
fn links_to_what_is_gone_do_nothing() {
    let (mut e, a, b, button) = pair(go);
    // Such a document cannot be made here, but it can come from elsewhere.
    let gone = NodeId(4242);
    let all = [
        Action::Navigate { dest: gone, preserve_scroll: true },
        Action::OpenOverlay { dest: gone, position: OverlayPosition::Center, offset: Vec2::ZERO, close_on_click_outside: true, background: None },
        Action::SwapOverlay { dest: gone },
        Action::CloseOverlay,
        Action::Back,
        Action::ScrollTo { dest: gone, offset: Vec2::ZERO },
        Action::ChangeTo { dest: gone },
        Action::SetVariable { variable: "x".into(), value: Expression::Variable("y".into()) },
        Action::SetVariableMode { collection: "x".into(), mode: "y".into() },
        Action::OpenUrl { url: "javascript:alert(1)".into(), new_tab: false },
        Action::Conditional { branches: vec![(Expression::Variable("y".into()), vec![Action::Back])], otherwise: vec![] },
    ];
    e.doc.get_mut(button).unwrap().prototype.reactions =
        vec![Reaction { trigger: Trigger::OnClick, actions: all.to_vec(), transition: anim(TransitionKind::Dissolve, 100) }];
    e.doc.get_mut(b).unwrap().size = Vec2::ZERO;
    let mut p = play(&e, a);
    click(&mut p, P);
    assert_eq!((p.frame(), p.overlays().len(), p.take_links().len()), (a, 0, 0));
    assert!(!p.tick(1001.).moving);
    assert!(!p.go_to(b, None) && !p.go_to(gone, None));
}

#[test]
fn every_transition_is_halfway_in_the_middle() {
    use Direction::*;
    use TransitionKind::*;
    let cases = [
        (Dissolve, [0., 0., 1.], [0., 0., 0.5]),
        (MoveIn(Left), [0., 0., 1.], [50., 0., 1.]),
        (MoveIn(Right), [0., 0., 1.], [-50., 0., 1.]),
        (MoveIn(Top), [0., 0., 1.], [0., 50., 1.]),
        (MoveIn(Bottom), [0., 0., 1.], [0., -50., 1.]),
        (MoveOut(Left), [-50., 0., 1.], [0., 0., 1.]),
        (MoveOut(Bottom), [0., 50., 1.], [0., 0., 1.]),
        (Push(Left), [-50., 0., 1.], [50., 0., 1.]),
        (Push(Top), [0., -50., 1.], [0., 50., 1.]),
        (SlideIn(Left), [-15., 0., 0.5], [50., 0., 1.]),
        (SlideOut(Right), [50., 0., 1.], [-15., 0., 0.5]),
    ];
    for (kind, from, to) in cases {
        let (mut e, a, b, button) = pair(go);
        paint(&mut e, a, Color::WHITE);
        paint(&mut e, b, Color::WHITE);
        e.set_reaction(button, 0, Reaction { transition: anim(kind, 200), ..go(b) }).unwrap();
        let mut p = play(&e, a);
        click(&mut p, P);
        assert_eq!(p.frame(), b, "it is there at once");
        let t = p.tick(1100.);
        assert!(t.changed && t.moving && t.wake.is_none());
        let place = |p: &mut Player, n| {
            let [x, y, _, _, o] = at(p, n);
            [x, y, o]
        };
        assert_eq!((place(&mut p, "A"), place(&mut p, "B")), (from, to), "{kind:?}");
        // Leaving goes over what comes.
        let scene = p.scene();
        let mut order = Vec::new();
        scene.doc.walk(scene.page, |n, _| {
            if n.name == "A" || n.name == "B" {
                order.push(n.name.clone())
            }
        });
        assert_eq!(order.last().unwrap(), if matches!(kind, MoveOut(_) | SlideOut(_)) { "A" } else { "B" });
        assert!(!p.tick(1200.).moving);
        assert!(find(&mut p, "A").is_empty());
        assert_eq!(place(&mut p, "B"), [0., 0., 1.]);
        // Back goes the other way.
        p.back();
        p.tick(1300.);
        if let Push(d) = kind {
            let v = stage::way(d);
            assert_eq!(place(&mut p, "B"), [-v.x * 50. + 0., -v.y * 50. + 0., 1.]);
        }
        assert!(p.motion.is_some());
    }
}

#[test]
fn instant_changes_do_not_move() {
    let (e, a, _, _) = pair(go);
    let mut p = play(&e, a);
    click(&mut p, P);
    assert_eq!(p.tick(1000.), Tick { changed: true, moving: false, wake: None });
    let (mut e, a, b, button) = pair(go);
    e.set_reaction(button, 0, Reaction { transition: anim(TransitionKind::Dissolve, 0), ..go(b) }).unwrap();
    let mut p = play(&e, a);
    click(&mut p, P);
    assert!(!p.tick(1000.).moving);
}

#[test]
fn easings_begin_and_end_where_they_should() {
    for (name, e) in crate::ops::prototype::EASINGS {
        assert_eq!((ease(&e, 0.), ease(&e, 1.)), (0., 1.), "{name}");
        assert!((0..100).all(|i| ease(&e, i as f32 / 100.).is_finite()));
    }
    assert_eq!(ease(&Easing::Linear, 0.3), 0.3);
    assert!(ease(&Easing::EaseIn, 0.3) < 0.3 && ease(&Easing::EaseOut, 0.3) > 0.3);
    assert!(ease(&Easing::EaseInBack, 0.2) < 0. && ease(&Easing::EaseOutBack, 0.8) > 1.);
    assert!((0..100).any(|i| ease(&Easing::Spring { mass: 1., stiffness: 600., damping: 15. }, i as f32 / 100.) > 1.05));
    assert_eq!(ease(&Easing::Linear, f32::NAN), 1.);
}

#[test]
fn smart_animate_moves_layers_with_the_same_name() {
    let (mut e, a, b, button) = pair(|b| Reaction { transition: anim(TransitionKind::SmartAnimate, 200), ..go(b) });
    let to = rect(&mut e, b, 70., 50., 40., 40.);
    let only = rect(&mut e, b, 0., 0., 5., 5.);
    let gone = rect(&mut e, a, 80., 0., 5., 5.);
    for (id, name) in [(to, "Button"), (only, "New"), (gone, "Gone")] {
        e.rename(id, name).unwrap();
    }
    e.edit_nodes(&[to], |n| (n.opacity, n.corner_radii) = (0.5, [10.; 4])).unwrap();
    paint(&mut e, button, Color::BLACK);
    paint(&mut e, to, Color::WHITE);
    let mut p = play(&e, a);
    click(&mut p, P);
    p.tick(1100.);
    assert_eq!(at(&mut p, "Button"), [40., 30., 30., 30., 0.75]);
    assert_eq!((at(&mut p, "New")[4], at(&mut p, "Gone")[4]), (0.5, 0.5));
    let scene = p.scene();
    let n = scene.doc.nodes.values().find(|n| n.name == "Button").unwrap();
    assert_eq!((n.corner_radii, &n.fills[..]), ([5.; 4], &[Paint::solid(Color { r: 0.5, g: 0.5, b: 0.5, a: 1. })][..]));
    p.tick(1200.);
    assert_eq!(at(&mut p, "Button"), [70., 50., 40., 40., 0.5]);
    assert!(find(&mut p, "Gone").is_empty());
}

#[test]
fn hovering_lasts_as_long_as_the_pointer_is_there() {
    let mut e = editor();
    let (one, two, screen, copy) = variants(&mut e);
    e.add_reaction(
        one,
        Reaction { trigger: Trigger::WhileHovering, actions: vec![Action::ChangeTo { dest: two }], transition: anim(TransitionKind::SmartAnimate, 100) },
    )
    .unwrap();
    e.edit_nodes(&[two], |n| n.opacity = 0.5).unwrap();
    let mut p = play(&e, screen);
    let shown = |p: &Player| instance_component(p.ed.doc.get(copy).unwrap()).unwrap();
    assert_eq!(shown(&p), one);
    p.pointer_move(Some(Vec2::new(30., 30.)));
    assert_eq!(shown(&p), two);
    assert!(p.tick(1050.).moving);
    let opacity = |p: &mut Player| p.scene().doc.nodes.values().map(|n| n.opacity).fold(1., f32::min);
    assert!((opacity(&mut p) - 0.75).abs() < 0.01);
    // Leaving halfway goes on from there.
    p.pointer_move(Some(Vec2::new(150., 150.)));
    assert_eq!(shown(&p), one);
    p.tick(1050.);
    assert!((opacity(&mut p) - 0.75).abs() < 0.01);
    p.tick(1100.);
    assert!((opacity(&mut p) - 0.875).abs() < 0.01);
    assert!(!p.tick(1150.).moving);
    p.pointer_move(Some(Vec2::new(30., 30.)));
    p.pointer_move(None);
    assert_eq!(shown(&p), one);
    // The document it was made from has the first variant still.
    assert_eq!(instance_component(e.node(copy).unwrap()), Some(one));
}

#[test]
fn hovering_and_pressing_can_show_another_frame() {
    for trigger in [Trigger::WhileHovering, Trigger::WhilePressing] {
        let (e, a, b, _) = pair(|b| Reaction { trigger: trigger.clone(), ..go(b) });
        let mut p = play(&e, a);
        p.pointer_move(Some(P));
        if trigger == Trigger::WhilePressing {
            assert_eq!(p.frame(), a);
            p.pointer_down(P);
        }
        assert_eq!(p.frame(), b);
        p.pointer_move(Some(Vec2::new(22., 22.)));
        assert_eq!(p.frame(), b, "still over where the button was");
        match trigger {
            Trigger::WhilePressing => _ = p.pointer_up(P),
            _ => p.pointer_move(Some(Vec2::new(90., 90.))),
        }
        assert_eq!((p.frame(), p.can_go_back()), (a, false));
    }
}

#[test]
fn pointer_triggers_fire_once_each() {
    let mut e = editor();
    let (a, _, r) = two(&mut e);
    number(&mut e.doc, "n", 0.);
    let add = |by: f64| {
        let sum = Expression::Binary { op: vds_doc::BinaryOp::Add, lhs: Box::new(Expression::Variable("n".into())), rhs: Box::new(Expression::number(by)) };
        Action::SetVariable { variable: "n".into(), value: sum }
    };
    for (trigger, by) in [
        (Trigger::MouseEnter { delay_ms: 0 }, 1.),
        (Trigger::MouseLeave { delay_ms: 0 }, 10.),
        (Trigger::MouseDown { delay_ms: 0 }, 100.),
        (Trigger::MouseUp { delay_ms: 0 }, 1000.),
        (Trigger::OnClick, 10_000.),
        (Trigger::MouseEnter { delay_ms: 100 }, 100_000.),
    ] {
        e.add_reaction(r, on(trigger, add(by))).unwrap();
    }
    let mut p = play(&e, a);
    let n = |p: &Player| match p.ed.doc.resolve_variable(a, "n") {
        Some(VariableValue::Number(n)) => n,
        _ => panic!(),
    };
    p.pointer_move(Some(P));
    p.pointer_move(Some(Vec2::new(21., 21.)));
    assert_eq!(n(&p), 1.);
    p.pointer_down(P);
    assert_eq!(n(&p), 101.);
    p.pointer_up(P);
    assert_eq!(n(&p), 11_101.);
    p.pointer_move(Some(Vec2::new(90., 90.)));
    assert_eq!(n(&p), 11_111.);
    // The late one is for a pointer that stays.
    p.tick(1200.);
    assert_eq!(n(&p), 11_111.);
    p.pointer_move(Some(P));
    assert_eq!(p.tick(1250.).wake, Some(50.));
    p.tick(1300.);
    assert_eq!(n(&p), 111_112.);
    // The document is as it was.
    assert_eq!(e.doc.resolve_variable(a, "n"), Some(VariableValue::Number(0.)));
}

#[test]
fn drags_go_the_way_of_their_transition() {
    let (e, a, b, _) = pair(|b| Reaction { trigger: Trigger::OnDrag, transition: anim(TransitionKind::Push(Direction::Left), 100), ..go(b) });
    let mut p = play(&e, a);
    let drag = |p: &mut Player, dx: f32| {
        p.pointer_down(P);
        for i in 1..=10 {
            p.pointer_move(Some(Vec2::new(P.x + dx * i as f32 / 10., P.y)));
        }
        p.pointer_up(Vec2::new(P.x + dx, P.y));
    };
    drag(&mut p, 3.);
    drag(&mut p, 40.);
    assert_eq!(p.frame(), a);
    drag(&mut p, -40.);
    assert_eq!((p.frame(), p.history.len()), (b, 1));
}

#[test]
fn keys() {
    let (mut e, a, b, button) = pair(go);
    e.set_reaction(button, 0, Reaction { trigger: Trigger::KeyPress { keys: "ctrl+Right".into() }, ..go(b) }).unwrap();
    let mut p = play(&e, a);
    assert!(!p.key("ArrowRight") && !p.key("") && !p.key("Ctrl+Shift+ArrowRight"));
    assert!(p.key("Ctrl+ArrowRight"));
    assert_eq!(p.frame(), b);
    assert!(!p.key("Ctrl+ArrowRight"), "that layer is not shown any more");
}

#[test]
fn delays() {
    let mut e = editor();
    let (a, b, _) = two(&mut e);
    let after = |ms, dest| Reaction { trigger: Trigger::AfterDelay { delay_ms: ms }, transition: anim(TransitionKind::Dissolve, 100), ..go(dest) };
    e.add_reaction(a, after(500, b)).unwrap();
    e.add_reaction(b, after(300, a)).unwrap();
    let mut p = play(&e, a);
    assert_eq!(p.tick(1200.).wake, Some(300.));
    assert_eq!((p.tick(1499.).moving, p.frame()), (false, a));
    assert_eq!((p.tick(1500.).moving, p.frame()), (true, b));
    // The next delay counts from the end of the transition.
    assert_eq!(p.tick(1600.).wake, Some(300.));
    p.tick(1899.);
    assert_eq!(p.frame(), b);
    // One long step ends up where many short ones do.
    let mut q = play(&e, a);
    q.tick(2650.);
    for ms in (1900..=2650).step_by(10) {
        p.tick(f64::from(ms));
    }
    assert_eq!((p.frame(), p.now, q.frame()), (b, 1650., b));
    // Leaving stops the delay of what was left.
    let mut p = play(&e, a);
    p.go_to(b, None);
    assert_eq!(p.tick(1000.).wake, Some(300.));
}

#[test]
fn a_circle_of_delays_does_not_hang() {
    let mut e = editor();
    let (a, b, r) = two(&mut e);
    let now = |dest| Reaction { trigger: Trigger::AfterDelay { delay_ms: 0 }, ..go(dest) };
    e.add_reaction(a, now(b)).unwrap();
    e.add_reaction(b, now(a)).unwrap();
    // An interaction that leads to itself through many layers.
    e.add_reaction(r, on(Trigger::OnClick, Action::Conditional { branches: vec![], otherwise: vec![Action::Back; 5] })).unwrap();
    let mut p = play(&e, a);
    for i in 0..50 {
        let t = p.tick(1000. + f64::from(i) * 1e7);
        assert!(!t.moving && t.wake.is_some_and(|w| w <= 1.), "{t:?}");
        click(&mut p, P);
    }
    assert!(p.history.len() <= MAX_HISTORY);
    assert!(p.scene().doc.nodes.len() < 10);
}

#[test]
fn time_that_makes_no_sense_is_no_time() {
    let (e, a, _, _) = pair(|b| Reaction { trigger: Trigger::AfterDelay { delay_ms: 100 }, ..go(b) });
    let mut p = play(&e, a);
    p.tick(1050.);
    for bad in [f64::NAN, f64::INFINITY, -5., 1000.] {
        assert_eq!(p.tick(bad).wake, Some(50.));
    }
    p.pointer_move(Some(Vec2::new(f32::NAN, 0.)));
    p.pointer_down(Vec2::new(f32::INFINITY, 0.));
    assert!(p.pointer_up(P));
    assert!(!p.wheel(P, Vec2::new(0., f32::NAN)));
}

fn overlay(dest: NodeId, position: OverlayPosition, outside: bool, background: Option<Color>) -> Action {
    Action::OpenOverlay { dest, position, offset: Vec2::new(5., 6.), close_on_click_outside: outside, background }
}

#[test]
fn overlays_open_where_they_should_and_close() {
    let mut e = editor();
    let page = e.page();
    let (a, b, r) = two(&mut e);
    let menu = frame(&mut e, page, 0., 500., 40., 20.);
    let other = frame(&mut e, page, 100., 500., 60., 30.);
    for (id, name) in [(a, "A"), (menu, "Menu"), (other, "Other")] {
        e.rename(id, name).unwrap();
    }
    use OverlayPosition::*;
    let grey = Some(Color { r: 0., g: 0., b: 0., a: 0.5 });
    for (position, x, y) in [
        (Center, 30., 40.),
        (TopLeft, 0., 0.),
        (TopCenter, 30., 0.),
        (TopRight, 60., 0.),
        (BottomLeft, 0., 80.),
        (BottomCenter, 30., 80.),
        (BottomRight, 60., 80.),
        (Manual, 15., 16.),
    ] {
        e.clear_prototype(&[r]).unwrap();
        e.add_reaction(r, on(Trigger::OnClick, overlay(menu, position, true, grey))).unwrap();
        let mut p = play(&e, a);
        click(&mut p, P);
        assert_eq!((p.overlays(), at(&mut p, "Menu")), (vec![menu], [x, y, 40., 20., 1.]), "{position:?}");
        assert_eq!(at(&mut p, "Backdrop"), [0., 0., 100., 100., 1.]);
    }
    // Clicks do not reach what is behind.
    let mut p = play(&e, a);
    click(&mut p, P);
    assert!(p.is_hotspot(Vec2::new(90., 90.)) && p.hotspots().is_empty());
    assert!(!click(&mut p, Vec2::new(20., 20.)), "the menu does nothing");
    assert_eq!(p.overlays(), [menu]);
    assert!(click(&mut p, Vec2::new(90., 90.)));
    assert!(p.overlays().is_empty());
    // Inside it: swap, and close.
    e.add_reaction(menu, on(Trigger::OnClick, Action::SwapOverlay { dest: other })).unwrap();
    e.add_reaction(other, on(Trigger::OnClick, Action::CloseOverlay)).unwrap();
    let mut p = play(&e, a);
    click(&mut p, P);
    click(&mut p, P);
    assert_eq!((p.overlays(), at(&mut p, "Other")), (vec![other], [15., 16., 60., 30., 1.]));
    click(&mut p, P);
    assert!(p.overlays().is_empty() && !p.can_go_back());
    // Leaving the frame closes them.
    click(&mut p, P);
    p.go_to(b, None);
    assert!(p.overlays().is_empty());
    // One without a dimmer lets clicks beside it through.
    e.clear_prototype(&[r]).unwrap();
    e.add_reaction(r, on(Trigger::OnClick, overlay(menu, BottomRight, false, None))).unwrap();
    e.add_reaction(a, go(b)).unwrap();
    let mut p = play(&e, a);
    click(&mut p, P);
    click(&mut p, Vec2::new(50., 50.));
    assert_eq!(p.frame(), b);
}

#[test]
fn overlays_move_in_and_go_the_way_they_came() {
    let mut e = editor();
    let page = e.page();
    let (a, _, r) = two(&mut e);
    let sheet = frame(&mut e, page, 0., 500., 100., 40.);
    e.rename(sheet, "Sheet").unwrap();
    let open = Reaction {
        transition: anim(TransitionKind::MoveIn(Direction::Top), 100),
        ..on(Trigger::OnClick, overlay(sheet, OverlayPosition::BottomCenter, true, Some(Color::BLACK)))
    };
    e.add_reaction(r, open).unwrap();
    let mut p = play(&e, a);
    click(&mut p, P);
    p.tick(1050.);
    assert_eq!((at(&mut p, "Sheet"), at(&mut p, "Backdrop")[4]), ([0., 80., 100., 40., 1.], 0.5));
    p.tick(1100.);
    assert_eq!(at(&mut p, "Sheet"), [0., 60., 100., 40., 1.]);
    click(&mut p, P);
    assert!(p.overlays().is_empty());
    p.tick(1175.);
    assert_eq!((at(&mut p, "Sheet"), at(&mut p, "Backdrop")[4]), ([0., 90., 100., 40., 1.], 0.25));
    p.tick(1200.);
    assert!(find(&mut p, "Sheet").is_empty() && find(&mut p, "Backdrop").is_empty());
}

#[test]
fn a_menu_that_hovering_opens_stays_while_it_is_used() {
    let mut e = editor();
    let page = e.page();
    let (a, _, r) = two(&mut e);
    let menu = frame(&mut e, page, 0., 500., 40., 40.);
    e.add_reaction(r, on(Trigger::WhileHovering, overlay(menu, OverlayPosition::Manual, false, None))).unwrap();
    let mut p = play(&e, a);
    p.pointer_move(Some(P));
    assert_eq!(p.overlays(), [menu]);
    p.pointer_move(Some(Vec2::new(50., 50.)));
    assert_eq!(p.overlays(), [menu], "over the menu");
    p.pointer_move(Some(Vec2::new(90., 90.)));
    assert!(p.overlays().is_empty());
}

#[test]
fn links_are_handed_over_and_only_web_pages() {
    let (mut e, a, _, button) = pair(go);
    let open = |url: &str| on(Trigger::OnClick, Action::OpenUrl { url: url.into(), new_tab: true });
    e.set_reaction(button, 0, open("https://example.com/")).unwrap();
    e.doc.get_mut(button).unwrap().prototype.reactions.push(open("file:///etc/passwd"));
    let mut p = play(&e, a);
    click(&mut p, P);
    assert_eq!(p.take_links(), ["https://example.com/"]);
    assert!(p.take_links().is_empty());
    assert!(!p.tick(1001.).changed);
}

/// A frame of 100 by 300 with a header, a button at the bottom and a row in the middle, on a device of 100 by 100.
fn long() -> (Editor, NodeId, [NodeId; 3]) {
    let mut e = editor();
    let page = e.page();
    let f = frame(&mut e, page, 0., 0., 100., 300.);
    let all = [rect(&mut e, f, 0., 0., 100., 10.), rect(&mut e, f, 0., 280., 100., 20.), rect(&mut e, f, 0., 150., 100., 10.)];
    for (id, name) in all.iter().zip(["Header", "Footer", "Row"]) {
        e.rename(*id, name).unwrap();
    }
    e.set_prototype_device(PrototypeDevice { preset: None, size: Some(Vec2::new(100., 100.)), background: None }).unwrap();
    (e, f, all)
}

#[test]
fn a_frame_larger_than_the_device_scrolls() {
    let (mut e, f, [header, footer, row]) = long();
    e.set_scroll_position(&[header, footer], ScrollPosition::Fixed).unwrap();
    e.edit_nodes(&[footer], |n| n.constraints.vertical = Constraint::Max).unwrap();
    let mut p = play(&e, f);
    assert_eq!(p.size(), Vec2::new(100., 100.));
    assert_eq!((at(&mut p, "Header")[1], at(&mut p, "Footer")[1], at(&mut p, "Row")[1]), (0., 80., 150.));
    assert!(p.wheel(P, Vec2::new(0., 100.)));
    assert!(p.tick(1001.).changed);
    assert_eq!((at(&mut p, "Header")[1], at(&mut p, "Footer")[1], at(&mut p, "Row")[1]), (0., 80., 50.));
    // It ends at the end.
    p.wheel(P, Vec2::new(50., 1e9));
    assert_eq!(p.scroll_of(f), Vec2::new(0., 200.));
    assert!(!p.wheel(P, Vec2::new(0., 1.)));
    // The background goes along, and dragging scrolls too.
    assert_eq!(at(&mut p, "Background"), [0., -200., 100., 300., 1.]);
    p.pointer_down(Vec2::new(50., 50.));
    p.pointer_move(Some(Vec2::new(50., 80.)));
    p.pointer_move(Some(Vec2::new(50., 90.)));
    assert!(p.pointer_up(Vec2::new(50., 90.)));
    assert_eq!(p.scroll_of(f).y, 160.);
    // A fixed layer left at the top edge by its constraints would be out of sight.
    e.edit_nodes(&[footer], |n| n.constraints.vertical = Constraint::Min).unwrap();
    assert_eq!(at(&mut play(&e, f), "Footer")[1], 80.);
    e.set_scroll_position(&[row], ScrollPosition::Sticky).unwrap();
    let mut p = play(&e, f);
    p.wheel(P, Vec2::new(0., 120.));
    assert_eq!(at(&mut p, "Row")[1], 30.);
    p.wheel(P, Vec2::new(0., 60.));
    assert_eq!(at(&mut p, "Row")[1], 0.);
}

#[test]
fn frames_inside_scroll_their_own_content() {
    let mut e = editor();
    let page = e.page();
    let f = frame(&mut e, page, 0., 0., 200., 200.);
    let list = frame(&mut e, f, 50., 50., 100., 100.);
    let wide = rect(&mut e, list, 0., 0., 300., 250.);
    e.rename(wide, "Wide").unwrap();
    let mut p = play(&e, f);
    assert!(!p.wheel(Vec2::new(100., 100.), Vec2::new(0., 10.)), "it does not scroll yet");
    for (overflow, end) in [(Overflow::Horizontal, Vec2::new(200., 0.)), (Overflow::Vertical, Vec2::new(0., 150.)), (Overflow::Both, Vec2::new(200., 150.))] {
        e.set_overflow(&[list], overflow).unwrap();
        let mut p = play(&e, f);
        assert!(!p.wheel(Vec2::new(10., 10.), Vec2::new(500., 500.)));
        p.wheel(Vec2::new(100., 100.), Vec2::new(500., 0.));
        p.wheel(Vec2::new(100., 100.), Vec2::new(0., 500.));
        assert_eq!(p.scroll_of(list), end);
        assert_eq!(at(&mut p, "Wide")[..2], [50. - end.x, 50. - end.y]);
        let scene = p.scene();
        let clip = scene.doc.nodes.values().filter(|n| n.kind.frame_props().is_some_and(|f| f.clips_content) && n.size.x == 100.).count();
        assert_eq!(clip, 1);
    }
}

#[test]
fn scroll_to_and_what_stays_scrolled() {
    let (mut e, f, [header, _, row]) = long();
    let page = e.page();
    let g = frame(&mut e, page, 200., 0., 100., 250.);
    let to =
        |dest, y| Reaction { transition: anim(TransitionKind::SmartAnimate, 100), ..on(Trigger::OnClick, Action::ScrollTo { dest, offset: Vec2::new(0., y) }) };
    e.add_reaction(header, to(row, 10.)).unwrap();
    let mut p = play(&e, f);
    click(&mut p, Vec2::new(5., 5.));
    assert!(p.tick(1050.).moving);
    assert_eq!(p.scroll_of(f).y, 70.);
    assert_eq!((p.tick(1100.).moving, p.scroll_of(f).y), (false, 140.));
    // Navigating starts at the top unless told otherwise, and back finds the old place.
    p.go_to(g, None);
    assert_eq!(p.scroll_of(g).y, 0.);
    p.back();
    assert_eq!(p.scroll_of(f).y, 140.);
    e.set_reaction(header, 0, on(Trigger::KeyPress { keys: "n".into() }, Action::Navigate { dest: g, preserve_scroll: true })).unwrap();
    let mut p = play(&e, f);
    p.wheel(P, Vec2::new(0., 170.));
    p.key("n");
    assert_eq!((p.frame(), p.scroll_of(g).y), (g, 150.), "as far as this one goes");
}

#[test]
fn variants_follow_clicks_and_delays() {
    let mut e = editor();
    let (one, two, screen, copy) = variants(&mut e);
    e.add_reaction(one, on(Trigger::OnClick, Action::ChangeTo { dest: two })).unwrap();
    e.add_reaction(two, on(Trigger::AfterDelay { delay_ms: 100 }, Action::ChangeTo { dest: one })).unwrap();
    let mut p = play(&e, screen);
    let shown = |p: &Player| instance_component(p.ed.doc.get(copy).unwrap()).unwrap();
    assert_eq!(p.tick(5000.).wake, None);
    click(&mut p, Vec2::new(22., 22.));
    assert_eq!((shown(&p), p.tick(5000.).wake), (two, Some(100.)));
    p.tick(5100.);
    assert_eq!((shown(&p), p.tick(5100.).wake), (one, None));
    click(&mut p, Vec2::new(27., 27.));
    assert_eq!(shown(&p), two, "a click on a layer inside counts for the copy");
}

#[test]
fn variables_and_conditions() {
    let mut e = editor();
    let (a, b, r) = two(&mut e);
    number(&mut e.doc, "n", 100.);
    e.doc.variable_collections.get_mut("c").unwrap().modes.push(vds_doc::VariableMode { id: "big".into(), name: "Big".into() });
    e.doc.variables.get_mut("n").unwrap().values.insert("big".into(), VariableValue::Number(25.));
    e.rename(r, "Button").unwrap();
    e.edit_nodes(&[r], |n| _ = n.variables.bindings.insert("opacity".into(), "n".into())).unwrap();
    let set = |v: f64| Action::SetVariable { variable: "n".into(), value: Expression::number(v) };
    let less = Expression::Binary { op: vds_doc::BinaryOp::Lt, lhs: Box::new(Expression::Variable("n".into())), rhs: Box::new(Expression::number(100.)) };
    let test = Action::Conditional { branches: vec![(less, go(b).actions)], otherwise: vec![set(50.)] };
    e.add_reaction(r, Reaction { transition: anim(TransitionKind::SmartAnimate, 100), ..on(Trigger::OnClick, test) }).unwrap();
    e.add_reaction(r, on(Trigger::KeyPress { keys: "m".into() }, Action::SetVariableMode { collection: "c".into(), mode: "big".into() })).unwrap();
    let mut p = play(&e, a);
    let before = at(&mut p, "Button")[4];
    click(&mut p, P);
    p.tick(1050.);
    let mid = at(&mut p, "Button")[4];
    p.tick(1100.);
    let after = at(&mut p, "Button")[4];
    assert!(before > mid && mid > after, "{before} {mid} {after}");
    click(&mut p, P);
    assert_eq!(p.frame(), b);
    p.restart();
    assert_eq!(at(&mut p, "Button")[4], before);
    assert!(p.key("m"));
    assert!(at(&mut p, "Button")[4] < after);
    // A number no layer could take is not set.
    e.set_reaction(r, 0, on(Trigger::OnClick, set(f64::MAX))).unwrap();
    let mut p = play(&e, a);
    click(&mut p, P);
    assert_eq!(at(&mut p, "Button")[4], before);
}

#[test]
fn covered_layers_do_not_get_clicks() {
    let (mut e, a, b, _) = pair(go);
    let glass = rect(&mut e, a, 0., 0., 100., 100.);
    e.edit_nodes(&[glass], |n| n.fills.clear()).unwrap();
    let mut p = play(&e, a);
    click(&mut p, P);
    assert_eq!(p.frame(), b, "nothing to see is nothing in the way");
    paint(&mut e, glass, Color::WHITE);
    let mut p = play(&e, a);
    assert!(!click(&mut p, P));
    e.set_visible(&[glass], false).unwrap();
    assert!(click(&mut play(&e, a), P));
}

#[test]
fn a_device_shows_a_smaller_frame_in_the_middle() {
    let (mut e, a, _, _) = pair(go);
    let grey = Color::rgb(10, 20, 30);
    e.set_prototype_device(PrototypeDevice { preset: None, size: Some(Vec2::new(200., 300.)), background: Some(grey) }).unwrap();
    paint(&mut e, a, Color::WHITE);
    let mut p = play(&e, a);
    assert_eq!(at(&mut p, "A"), [50., 100., 100., 100., 1.]);
    assert_eq!((pixel(&mut p, 5, 5), pixel(&mut p, 145, 195)), ([10, 20, 30, 255], [255, 255, 255, 255]));
    assert!(p.is_hotspot(Vec2::new(70., 120.)));
}

#[test]
fn what_it_draws_is_right() {
    let (mut e, a, b, _) = pair(|b| Reaction { transition: anim(TransitionKind::Dissolve, 100), ..go(b) });
    paint(&mut e, a, Color::WHITE);
    paint(&mut e, b, Color::BLACK);
    let mut p = play(&e, a);
    assert_eq!(pixel(&mut p, 90, 90), [255; 4]);
    click(&mut p, P);
    p.tick(1050.);
    let mid = pixel(&mut p, 90, 90);
    assert!((126..=129).contains(&mid[0]) && mid[3] == 255, "{mid:?}");
    p.tick(1100.);
    assert_eq!(pixel(&mut p, 90, 90), [0, 0, 0, 255]);
    assert!(p.render(f32::NAN).is_some());
}

#[test]
fn layers_keep_their_ids_from_scene_to_scene() {
    let (e, a, b, _) = pair(|b| Reaction { transition: anim(TransitionKind::SmartAnimate, 100), ..go(b) });
    let mut p = play(&e, a);
    let id = |p: &mut Player, name: &str| p.scene().doc.nodes.values().find(|n| n.name == name).map(|n| n.id);
    let (rev, first) = (p.scene().rev, id(&mut p, "Button"));
    for _ in 0..100 {
        p.go_to(b, anim(TransitionKind::Dissolve, 10));
        p.tick(p.now + 1005.);
        p.back();
        p.tick(p.now + 1020.);
    }
    assert_eq!(id(&mut p, "Button"), first);
    assert!(p.scene().rev > rev && p.ids.len() < 40, "{}", p.ids.len());
}

#[test]
fn a_click_during_a_transition_means_what_comes() {
    let (mut e, a, b, _) = pair(|b| Reaction { transition: Some(DEFAULT_TRANSITION), ..go(b) });
    let page = e.page();
    let c = frame(&mut e, page, 0., 500., 10., 10.);
    e.add_reaction(b, go(c)).unwrap();
    let mut p = play(&e, a);
    click(&mut p, P);
    p.tick(1010.);
    click(&mut p, P);
    assert_eq!((p.frame(), p.tick(1011.).moving), (c, false));
}

#[test]
fn a_preview_is_a_row_of_pictures() {
    let (mut e, a, b, _) = pair(go);
    paint(&mut e, a, Color::WHITE);
    paint(&mut e, b, Color::BLACK);
    e.add_reaction(b, Reaction { trigger: Trigger::AfterDelay { delay_ms: 0 }, ..go(a) }).unwrap();
    let t = anim(TransitionKind::Dissolve, 500).unwrap();
    let frames = transition_frames(&e.doc, a, b, &t, 20, 0.5).unwrap();
    assert_eq!((frames.len(), frames[0].width()), (11, 50));
    let red = |i: usize| frames[i].pixel(45, 45).unwrap().red();
    assert_eq!((red(0), red(10)), (255, 0));
    assert!((120..=135).contains(&red(5)));
    let gif = encode_gif(&frames, 20).unwrap();
    assert_eq!(&gif[..6], b"GIF89a");
    let mut back = gif::Decoder::new(&gif[..]).unwrap();
    let mut delays = Vec::new();
    while let Some(f) = back.next_frame_info().unwrap() {
        delays.push(f.delay);
    }
    assert_eq!((delays.len(), delays[0], delays[10]), (11, 5, 80));
    assert!(encode_gif(&[], 20).is_none());
    for (fps, scale, from, to) in [(0, 1., a, b), (61, 1., a, b), (20, 1e9, a, b), (20, f32::NAN, a, b), (20, 1., a, a), (20, 1., a, NodeId(99))] {
        assert!(transition_frames(&e.doc, from, to, &t, fps, scale).is_err(), "{fps} {scale}");
    }
    assert!(transition_frames(&e.doc, a, b, &Transition { duration_ms: u32::MAX, ..t }, 1, 1.).is_err());
}

#[test]
fn glass_goes_from_one_look_to_another() {
    let glass = |frost| {
        vds_doc::Effect::Glass(vds_doc::GlassEffect {
            light_angle: 0.,
            light_intensity: 0.5,
            refraction: 0.5,
            depth: 10.,
            dispersion: 0.,
            frost,
            splay: 0.,
            visible: true,
            ..Default::default()
        })
    };
    let (mut e, a, b, button) = pair(|b| Reaction { transition: anim(TransitionKind::SmartAnimate, 100), ..go(b) });
    let to = e.insert(Node::rectangle(NodeId(0), Rect::new(50., 50., 20., 20.)), b, None).unwrap();
    e.rename(to, "Button").unwrap();
    e.edit_nodes(&[button], |n| n.effects = vec![glass(4.)]).unwrap();
    e.edit_nodes(&[to], |n| n.effects = vec![glass(12.)]).unwrap();
    let mut p = play(&e, a);
    click(&mut p, P);
    p.tick(1050.);
    let scene = p.scene();
    let n = scene.doc.nodes.values().find(|n| n.name == "Button").unwrap();
    assert!(matches!(&n.effects[..], [vds_doc::Effect::Glass(g)] if g.frost == 8.));
    assert!(p.render(1.).is_some());
}

#[test]
fn the_web_page_says_what_it_leaves_out() {
    let mut e = editor();
    let (a, b, r) = two(&mut e);
    number(&mut e.doc, "n", 1.);
    let set = Action::SetVariable { variable: "n".into(), value: Expression::number(2.) };
    e.add_reaction(r, on(Trigger::OnClick, set)).unwrap();
    e.add_reaction(r, Reaction { transition: anim(TransitionKind::SmartAnimate, 100), ..go(b) }).unwrap();
    let out = export_html(&e.doc, r, 1.).unwrap();
    assert_eq!((out.screens, &out.notes[..]), (2, &["Variables and conditions do nothing in the exported file.".to_string()][..]));
    assert!(out.html.contains("data:image/jpeg"), "the frames of smart animate");
    // Glass on a frame that scrolls has nothing behind it there.
    let list = frame(&mut e, a, 0., 0., 50., 50.);
    rect(&mut e, list, 0., 0., 50., 500.);
    e.set_overflow(&[list], Overflow::Vertical).unwrap();
    e.edit_nodes(&[list], |n| n.effects = vec![vds_doc::Effect::BackgroundBlur { radius: 4., visible: true, progressive: None }]).unwrap();
    assert!(export_html(&e.doc, a, 1.).unwrap().notes.iter().any(|n| n.starts_with("Glass")));
}

#[test]
fn the_web_page_says_that_a_fixed_glass_bar_does_not_blur_what_scrolls() {
    let mut e = editor();
    let (a, _, _) = two(&mut e);
    rect(&mut e, a, 0., 0., 50., 3000.);
    e.set_overflow(&[a], Overflow::Vertical).unwrap();
    let bar = rect(&mut e, a, 0., 0., 100., 20.);
    e.set_scroll_position(&[bar], crate::ops::prototype::ScrollPosition::Fixed).unwrap();
    let glass = |e: &Editor| export_html(&e.doc, a, 1.).unwrap().notes.iter().any(|n| n.starts_with("Glass"));
    assert!(!glass(&e));
    e.edit_nodes(&[bar], |n| n.effects = vec![vds_doc::Effect::BackgroundBlur { radius: 4., visible: true, progressive: None }]).unwrap();
    assert!(glass(&e));
}

#[test]
fn the_web_page_holds_all_variants_a_copy_can_reach() {
    let mut e = editor();
    let (one, two, screen, copy) = variants(&mut e);
    e.add_reaction(one, on(Trigger::WhileHovering, Action::ChangeTo { dest: two })).unwrap();
    e.add_reaction(two, on(Trigger::OnClick, Action::ChangeTo { dest: one })).unwrap();
    // A copy inside of a copy, and a circle of them, end.
    let outer = frame(&mut e, screen, 0., 100., 80., 80.);
    e.create_component(outer).unwrap();
    e.create_instance(one, outer, Vec2::new(5., 705.)).unwrap();
    let before = json(&e);
    let html = export_html(&e.doc, screen, 1.).unwrap().html;
    for id in [one, two, copy] {
        assert!(html.contains(&format!("\"{}\"", id.0)) || html.contains(&format!("\"id\":{}", id.0)), "{id:?}");
    }
    assert_eq!(html.matches("\"k\":\"copy\"").count(), 2);
    assert_eq!(json(&e), before);
}

#[test]
fn hostile_numbers_do_not_stop_it() {
    let mut e = editor();
    let (a, b, r) = two(&mut e);
    e.add_reaction(r, Reaction { transition: anim(TransitionKind::SmartAnimate, 100), ..go(b) }).unwrap();
    let deep = (0..100).fold(b, |at, _| frame(&mut e, at, 0., 0., 10., 10.));
    e.set_overflow(&[deep, a], Overflow::Both).unwrap();
    for (size, t) in [
        (Vec2::new(1e30, 1e30), Affine::scale(1e20, 1e20)),
        (Vec2::new(-5., 0.), Affine::scale(0., 0.)),
        (Vec2::new(f32::MAX, 1.), Affine { tx: f32::MAX, ..Affine::rotate(1.) }),
    ] {
        let mut doc = e.doc.clone();
        let n = doc.get_mut(r).unwrap();
        (n.size, n.transform) = (size, t);
        let Reaction { transition, .. } = &mut n.prototype.reactions[0];
        *transition = Some(Transition {
            kind: TransitionKind::SmartAnimate,
            easing: Easing::Spring { mass: 0., stiffness: -1., damping: f32::MAX },
            duration_ms: u32::MAX,
        });
        let mut p = Player::new(&doc, a).unwrap();
        for i in 0..20 {
            p.tick(f64::from(i) * 50.);
            click(&mut p, Vec2::new(i as f32 * 5., 10.));
            p.wheel(P, Vec2::new(1e30, 1e30));
            p.render(0.5);
        }
        p.go_to(b, transition_of(&doc, r));
        p.tick(2000.);
        p.render(0.5);
        let _ = export_html(&doc, a, 0.5);
    }
}

fn transition_of(doc: &Document, id: NodeId) -> Option<Transition> {
    doc.get(id).unwrap().prototype.reactions[0].transition
}

#[test]
fn frames_as_deep_as_a_file_allows_play() {
    let mut e = editor();
    let page = e.page();
    let [a, b] = [0., 200.].map(|x| frame(&mut e, page, x, 0., 100., 100.));
    for f in [a, b] {
        (2..crate::file::MAX_DEPTH).fold(f, |at, _| frame(&mut e, at, 0., 0., 10., 10.));
    }
    let mut p = Player::new(&e.doc, a).unwrap();
    p.go_to(b, anim(TransitionKind::SmartAnimate, 100));
    p.tick(0.);
    p.tick(50.);
    assert!(p.scene().doc.nodes.len() >= crate::file::MAX_DEPTH);
}

#[test]
fn the_timeline_of_a_frame_plays_each_time_it_comes() {
    let (mut e, a, b, button) = pair(go);
    e.add_preset(&[button], "Opacity", 0).unwrap();
    e.set_timeline(1000, 60, false).unwrap();
    let mut p = Player::new(&e.doc, a).unwrap();
    assert!(p.tick(5000.).moving);
    assert_eq!(at(&mut p, "Button")[4], 0.);
    p.tick(5150.);
    let half = at(&mut p, "Button")[4];
    assert!(half > 0. && half < 1., "{half}");
    assert!(p.tick(5990.).moving);
    p.tick(6100.);
    let rest = p.tick(6200.);
    assert!(!rest.moving && !rest.changed);
    assert_eq!(at(&mut p, "Button")[4], 1.);
    assert!(p.go_to(b, None) && !p.tick(6300.).moving);
    assert!(p.go_to(a, None));
    assert!(p.tick(6310.).moving);
    assert!(at(&mut p, "Button")[4] < 0.5);
    p.restart();
    assert!(at(&mut p, "Button")[4] < 0.5);
    assert!(e.doc.get(button).unwrap().opacity == 1., "the design is not touched");
}

#[test]
fn a_timeline_that_loops_goes_on() {
    let (mut e, a, _, button) = pair(go);
    e.add_preset(&[button], "Spin", 0).unwrap();
    e.set_timeline(1000, 60, true).unwrap();
    let mut p = play(&e, a);
    let mut last = p.scene().rev;
    for i in 1..40 {
        assert!(p.tick(1000. + f64::from(i) * 170.).moving);
        let rev = p.scene().rev;
        assert!(rev > last);
        last = rev;
    }
}

#[test]
fn layers_that_come_into_view_run_once_and_scrolling_far_enough_again_and_again() {
    let mut e = editor();
    let page = e.page();
    let a = frame(&mut e, page, 0., 0., 100., 100.);
    let b = frame(&mut e, page, 200., 0., 100., 100.);
    let tall = rect(&mut e, a, 0., 300., 100., 100.);
    let top = rect(&mut e, a, 0., 0., 10., 10.);
    e.set_overflow(&[a], Overflow::Vertical).unwrap();
    let open = |dest| Action::OpenOverlay { dest, position: OverlayPosition::Center, offset: Vec2::ZERO, close_on_click_outside: false, background: None };
    e.add_reaction(tall, on(Trigger::InView, open(b))).unwrap();
    let mut p = play(&e, a);
    assert!(p.overlays().is_empty(), "it is below the screen");
    p.wheel(P, Vec2::new(0., 250.));
    p.tick(2000.);
    assert_eq!(p.overlays(), [b]);

    e.remove_reaction(tall, 0).unwrap();
    e.add_reaction(top, on(Trigger::ScrollPast { at: 100 }, open(b))).unwrap();
    let mut p = play(&e, a);
    p.wheel(P, Vec2::new(0., 90.));
    assert!(p.overlays().is_empty());
    p.wheel(P, Vec2::new(0., 20.));
    assert_eq!(p.overlays(), [b]);
}

#[test]
fn gestures_long_press_swipe_pinch_and_pointer_position() {
    let back = |t| on(t, Action::Back);
    let _ = back;
    for (trigger, act) in [
        (Trigger::LongPress { delay_ms: 500 }, 0),
        (Trigger::Swipe { way: Direction::Left }, 1),
        (Trigger::Pinch { apart: true }, 2),
        (Trigger::PointerPast { x: 50, y: 0 }, 3),
    ] {
        let (mut e, a, b, button) = pair(go);
        e.set_reaction(button, 0, Reaction { trigger: trigger.clone(), ..go(b) }).unwrap();
        let r = crate::editor::node_bounds(&e.doc, button).unwrap();
        let mid = Vec2::new(r.x + r.w / 4., r.y + r.h / 2.);
        let mut p = play(&e, a);
        match act {
            0 => {
                p.pointer_down(mid);
                p.tick(1400.);
                assert_eq!(p.frame(), a);
                p.tick(1600.);
                p.pointer_up(mid);
            }
            1 => {
                p.pointer_down(mid);
                p.pointer_move(Some(Vec2::new(mid.x - 60., mid.y)));
                p.pointer_up(Vec2::new(mid.x - 60., mid.y));
            }
            2 => {
                assert!(!p.pinch(mid, false));
                assert!(p.pinch(mid, true));
            }
            _ => {
                p.pointer_move(Some(mid));
                assert_eq!(p.frame(), a);
                p.pointer_move(Some(Vec2::new(r.x + r.w * 0.75, mid.y)));
            }
        }
        assert_eq!(p.frame(), b, "{trigger:?}");
    }
}

#[test]
fn a_dragged_layer_stays_within_its_limits_and_comes_to_rest_on_a_snap_point() {
    let (mut e, a, _, button) = pair(go);
    e.clear_prototype(&[button]).unwrap();
    let rule = DragRule { min: Vec2::ZERO, max: Vec2::new(40., 0.), snaps: vec![Vec2::ZERO, Vec2::new(40., 0.)] };
    e.set_drag(&[button], Some(rule)).unwrap();
    let r = crate::editor::node_bounds(&e.doc, button).unwrap();
    let mid = Vec2::new(r.x + r.w / 2., r.y + r.h / 2.);
    let mut p = play(&e, a);
    p.pointer_down(mid);
    p.pointer_move(Some(Vec2::new(mid.x + 300., mid.y + 50.)));
    let id = button;
    let x = |p: &Player| p.ed.doc.get(id).map(|n| (n.transform.tx, n.transform.ty));
    let start = e.node(id).map(|n| (n.transform.tx, n.transform.ty)).unwrap();
    assert_eq!(x(&p), Some((start.0 + 40., start.1)));
    p.pointer_move(Some(Vec2::new(mid.x + 15., mid.y)));
    p.pointer_up(Vec2::new(mid.x + 15., mid.y));
    assert_eq!(x(&p), Some(start), "the start is nearer than the end");
}

#[test]
fn a_form_takes_typing_and_a_check_shows_what_is_wrong() {
    let (mut e, a, b, button) = pair(go);
    let email = e.insert(Node::text(NodeId(0), Rect::new(0., 60., 80., 14.), "Email", Default::default()), a, None).unwrap();
    let error = e.insert(Node::text(NodeId(0), Rect::new(0., 80., 80., 14.), "Check the address", Default::default()), a, None).unwrap();
    e.set_field(email, Some(Field { kind: FieldKind::Email, required: true, min_length: 0, error: Some(error) })).unwrap();
    e.set_reaction(button, 0, Reaction { actions: vec![Action::CheckForm, go(b).actions[0].clone()], ..go(b) }).unwrap();
    let mid = |id| {
        let r = crate::editor::node_bounds(&e.doc, id).unwrap();
        Vec2::new(r.x + r.w / 2., r.y + r.h / 2.)
    };
    let mut p = play(&e, a);
    let visible = |p: &Player| p.ed.doc.get(error).is_some_and(|n| n.visible);
    assert!(!visible(&p) && !p.typing() && !p.type_text("x"));
    click(&mut p, mid(button));
    assert_eq!((p.frame(), visible(&p)), (a, true));
    click(&mut p, mid(email));
    assert!(p.typing() && p.type_text("a@b.cx"));
    assert!(p.key("Backspace"));
    assert_eq!(p.typed(email), "a@b.c");
    click(&mut p, mid(button));
    assert_eq!(p.frame(), b);
}

#[test]
fn states_made_in_one_step_follow_the_pointer_and_the_keyboard() {
    let mut e = editor();
    let page = e.page();
    let a = frame(&mut e, page, 0., 0., 100., 100.);
    let part = frame(&mut e, page, 300., 0., 40., 20.);
    paint(&mut e, part, Color::rgb(1, 2, 3));
    let part = e.create_component(part).unwrap();
    let set = e.add_states(part).unwrap();
    assert_eq!(e.node(set).unwrap().children.len(), 5);
    assert!(e.add_states(part).is_err());
    let copy = e.create_instance(part, a, Vec2::new(30., 30.)).unwrap();
    let states = e.node(set).unwrap().children.clone();
    let now = |p: &Player| p.ed.doc.get(copy).and_then(vds_doc::instance_component);
    let r = crate::editor::node_bounds(&e.doc, copy).unwrap();
    let mid = Vec2::new(r.x + r.w / 2., r.y + r.h / 2.);
    let mut p = play(&e, a);
    p.pointer_move(Some(mid));
    assert_eq!(now(&p), Some(states[1]), "hover");
    p.pointer_down(mid);
    assert_eq!(now(&p), Some(states[2]), "pressed");
    p.pointer_up(mid);
    assert_eq!(now(&p), Some(states[1]));
    p.pointer_move(Some(Vec2::new(99., 99.)));
    assert_eq!(now(&p), Some(states[0]));
    assert!(p.key("Tab"));
    assert_eq!(now(&p), Some(states[3]), "focus");
    let back = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), serde_json::to_value(&e.doc).unwrap());
}

#[test]
fn a_timeline_that_follows_scrolling_and_a_version_1_file() {
    let (mut e, a, _, _) = pair(go);
    e.set_scroll_linked(&[a], true).unwrap();
    assert!(e.node(a).unwrap().prototype.scroll_linked);
    let bytes = crate::file::encode(&e.doc).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("\"version\":2"));
    let mut old = e.doc.clone();
    old.get_mut(a).unwrap().prototype = Default::default();
    let text = String::from_utf8(crate::file::encode(&old).unwrap()).unwrap().replace("\"version\":2", "\"version\":1");
    assert!(crate::file::decode(text.as_bytes()).is_ok());
}
