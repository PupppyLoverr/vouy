//! Variables, components, prototypes, effects and strokes used on the same layers.

use vouy_design_core::doc::{
    Action, Color, Document, Easing, Effect, GlassEffect, Node, NodeId, NodeKind, OverrideField, Paint, ProgressiveBlur, Reaction, Rect, StrokeEnd, Transition,
    TransitionKind, Trigger, VariableKind, VariableValue, Vec2,
};
use vouy_design_core::ops::{BlurKind, LookChange};
use vouy_design_core::play::Player;
use vouy_design_core::{Editor, file};

fn frame(e: &mut Editor, x: f32, y: f32, w: f32, h: f32) -> NodeId {
    let page = e.page();
    e.insert(Node::frame(NodeId(0), Rect::new(x, y, w, h)), page, None).unwrap()
}

fn block(e: &mut Editor, parent: NodeId, name: &str, r: [f32; 4]) -> NodeId {
    let id = e.insert(Node::rectangle(NodeId(0), Rect::new(r[0], r[1], r[2], r[3])), parent, None).unwrap();
    e.rename(id, name).unwrap();
    e.edit_nodes(&[id], |n| n.fills = vec![Paint::solid(Color::rgb(200, 0, 0))]).unwrap();
    id
}

fn inner(e: &Editor, of: NodeId, name: &str) -> NodeId {
    let all = &e.node(of).unwrap().children;
    all.iter().copied().find(|c| e.node(*c).unwrap().name == name).unwrap()
}

/// What a file keeps is what the editor has, and opening it repairs nothing.
fn same_after_saving(e: &Editor) -> Document {
    let back = file::decode(&file::encode(&e.doc).unwrap()).unwrap();
    assert_eq!(back.nodes, e.doc.nodes);
    assert_eq!(back.variables, e.doc.variables);
    back
}

fn radius(e: &Editor, id: NodeId) -> f32 {
    e.node(id).unwrap().corner_radii[0]
}

#[test]
fn a_bound_variable_inside_an_instance() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let main = frame(&mut e, 0., 0., 100., 100.);
    let dot = block(&mut e, main, "Dot", [10., 10., 40., 40.]);
    let sizes = e.add_variable_collection("Sizes").unwrap();
    let small = e.variable_collections()[0].default_mode.clone();
    let large = e.add_variable_mode(&sizes, "Large").unwrap();
    let round = e.add_variable(&sizes, "Round", VariableKind::Number, Some(VariableValue::Number(4.))).unwrap();
    e.set_variable(&round, &large, VariableValue::Number(12.)).unwrap();
    e.bind(&[dot], "topLeftRadius", &round).unwrap();
    e.create_component(main).unwrap();
    let a = e.create_instance(main, page, Vec2::new(200., 0.)).unwrap();
    let b = e.create_instance(main, page, Vec2::new(400., 0.)).unwrap();
    let (in_a, in_b) = (inner(&e, a, "Dot"), inner(&e, b, "Dot"));

    e.set_variable_mode(&[a], &sizes, Some(&large)).unwrap();
    assert_eq!([dot, in_a, in_b].map(|n| radius(&e, n)), [4., 12., 4.]);
    e.set_variable(&round, &large, VariableValue::Number(16.)).unwrap();
    e.set_variable(&round, &small, VariableValue::Number(6.)).unwrap();
    assert_eq!([dot, in_a, in_b].map(|n| radius(&e, n)), [6., 16., 6.]);

    // The value of a mode is no change of the instance, one made by hand is.
    assert!(!e.node(in_a).unwrap().component.overrides.contains(&OverrideField::CornerRadii));
    e.edit_nodes(&[in_b], |n| n.corner_radii[0] = 9.).unwrap();
    assert!(e.bindings(in_b).is_empty() && !e.bindings(dot).is_empty());
    e.set_variable(&round, &small, VariableValue::Number(7.)).unwrap();
    assert_eq!([dot, in_a, in_b].map(|n| radius(&e, n)), [7., 16., 9.]);
    e.reset_instance(&[b]).unwrap();
    assert_eq!(radius(&e, inner(&e, b, "Dot")), 7.);
    same_after_saving(&e);

    // The variable goes, the values that are shown stay.
    e.delete_variables(&[round]).unwrap();
    assert_eq!([dot, inner(&e, a, "Dot")].map(|n| radius(&e, n)), [7., 16.]);
    same_after_saving(&e);
}

fn change_to(dest: NodeId) -> Reaction {
    let transition = Transition { kind: TransitionKind::SmartAnimate, easing: Easing::Linear, duration_ms: 400 };
    Reaction { trigger: Trigger::OnClick, actions: vec![Action::ChangeTo { dest }], transition: Some(transition) }
}

#[test]
fn smart_animate_between_two_variants_with_glass() {
    let mut e = Editor::blank("t");
    let off = frame(&mut e, 0., 400., 100., 100.);
    let pane = block(&mut e, off, "Pane", [10., 10., 30., 30.]);
    e.set_glass(&[pane], Some(&GlassEffect { depth: 10., frost: 0., ..Default::default() })).unwrap();
    let cloud = block(&mut e, off, "Cloud", [50., 50., 30., 30.]);
    e.set_blur(&[cloud], BlurKind::Layer, 4., None).unwrap();
    e.create_component(off).unwrap();
    let on = e.add_variant(off).unwrap();
    let (pane_on, cloud_on) = (inner(&e, on, "Pane"), inner(&e, on, "Cloud"));
    e.set_glass(&[pane_on], Some(&GlassEffect { depth: 30., frost: 8., ..Default::default() })).unwrap();
    e.edit_nodes(&[pane_on], |n| n.transform.tx = 50.).unwrap();
    let progressive = ProgressiveBlur::DOWN;
    e.set_blur(&[cloud_on], BlurKind::Layer, 12., Some(progressive)).unwrap();
    e.add_reaction(off, change_to(on)).unwrap();

    let screen = frame(&mut e, 0., 0., 200., 200.);
    let i = e.create_instance(off, screen, Vec2::new(20., 20.)).unwrap();
    assert!(e.inherits_prototype(i));
    let doc = same_after_saving(&e);
    let mut p = Player::new(&doc, screen).unwrap();
    p.tick(0.);
    let look = |p: &mut Player| {
        let scene = p.scene();
        let nodes = scene.doc.nodes.values().filter(|n| scene.doc.page_of(n.id) == Some(scene.page));
        let (mut glass, mut blur, mut left) = (None, None, 0.);
        for n in nodes {
            match n.effects.first() {
                Some(Effect::Glass(g)) => (glass, left) = (Some((g.depth, g.frost)), n.transform.tx),
                Some(Effect::LayerBlur { radius, progressive, .. }) => blur = Some((*radius, progressive.map(|p| p.start_radius))),
                _ => {}
            }
        }
        (glass.unwrap(), blur.unwrap(), left)
    };
    assert_eq!(look(&mut p), ((10., 0.), (4., None), 10.));
    p.pointer_down(Vec2::new(25., 25.));
    assert!(p.pointer_up(Vec2::new(25., 25.)));
    p.tick(0.);
    p.tick(200.);
    let ((depth, frost), (radius, start), left) = look(&mut p);
    let near = |a: f32, b: f32| assert!((a - b).abs() < 0.2, "{a} is not {b}");
    near(depth, 20.);
    near(frost, 4.);
    near(radius, 8.);
    near(start.unwrap(), 2.);
    near(left, 30.);
    assert!(p.render(1.).is_some());
    p.tick(500.);
    assert_eq!(look(&mut p), ((30., 8.), (12., Some(0.)), 50.));
}

#[test]
fn a_scaled_component_with_stroke_ends() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let main = frame(&mut e, 0., 0., 100., 100.);
    let mut line = Node::rectangle(NodeId(0), Rect::new(10., 50., 80., 0.));
    (line.kind, line.fills) = (NodeKind::Line, Vec::new());
    line.stroke.paints = vec![Paint::solid(Color::BLACK)];
    line.stroke.weight = 2.;
    let line = e.insert(line, main, None).unwrap();
    e.rename(line, "Arrow").unwrap();
    e.set_look(&[line], &LookChange::EndMark(StrokeEnd::Triangle)).unwrap();
    e.create_component(main).unwrap();
    let i = e.create_instance(main, page, Vec2::new(300., 0.)).unwrap();
    let k = inner(&e, i, "Arrow");
    let shape = |e: &Editor, id: NodeId| {
        let n = e.node(id).unwrap();
        (n.size.x, n.stroke.weight, n.stroke.start, n.stroke.end)
    };

    e.scale(&[main], 2., Vec2::ZERO).unwrap();
    let doubled = (160., 4., StrokeEnd::None, StrokeEnd::Triangle);
    assert_eq!((shape(&e, line), shape(&e, k)), (doubled, doubled));
    assert_eq!(e.node(i).unwrap().size, Vec2::new(200., 200.));

    e.scale(&[i], 0.5, Vec2::ZERO).unwrap();
    assert_eq!(shape(&e, k), (80., 2., StrokeEnd::None, StrokeEnd::Triangle));
    // An edit of the main component leaves the scale of the instance alone.
    e.edit_nodes(&[main], |n| n.opacity = 0.5).unwrap();
    assert_eq!(shape(&e, k), (80., 2., StrokeEnd::None, StrokeEnd::Triangle));
    assert_eq!(e.node(i).unwrap().opacity, 0.5);
    same_after_saving(&e);
    while e.undo().unwrap() {}
    assert!(e.node(main).is_err());
}

#[test]
fn copying_a_layer_with_links_and_bindings() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let home = frame(&mut e, 0., 0., 200., 200.);
    let next = frame(&mut e, 300., 0., 200., 200.);
    let go = block(&mut e, home, "Go", [10., 10., 40., 40.]);
    let all = e.add_variable_collection("All").unwrap();
    let round = e.add_variable(&all, "Round", VariableKind::Number, Some(VariableValue::Number(5.))).unwrap();
    e.bind(&[go], "topLeftRadius", &round).unwrap();
    e.connect(go, next).unwrap();
    let text = e.copy(&[go]).unwrap();

    let twin = e.paste(&text, Some(next), None).unwrap()[0];
    assert_eq!(e.bindings(twin), e.bindings(go));
    assert_eq!(e.prototype(twin).unwrap().reactions, e.prototype(go).unwrap().reactions);
    let mode = e.variable_collections()[0].default_mode.clone();
    e.set_variable(&round, &mode, VariableValue::Number(8.)).unwrap();
    assert_eq!((radius(&e, go), radius(&e, twin)), (8., 8.));
    same_after_saving(&e);

    // As a component the link and the binding work in every instance of it.
    let main = e.create_component(home).unwrap();
    let i = e.create_instance(main, page, Vec2::new(0., 400.)).unwrap();
    let in_i = inner(&e, i, "Go");
    assert_eq!(e.bindings(in_i), e.bindings(go));
    assert!(e.inherits_prototype(in_i) && e.prototype(in_i).unwrap().reactions.len() == 1);

    // Another file has neither the variable nor the frame, and keeps what is shown.
    let mut other = Editor::blank("other");
    let to = other.page();
    let copy = other.paste(&text, Some(to), None).unwrap()[0];
    assert_eq!(radius(&other, copy), 5.);
    assert!(other.bindings(copy).is_empty());
    assert!(other.prototype(copy).unwrap().reactions.is_empty());
    same_after_saving(&other);
}
