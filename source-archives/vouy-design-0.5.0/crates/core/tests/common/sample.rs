//! A design that uses every part of the app. The tests of the core and of the window share it.

use vouy_design_core::Editor;
use vouy_design_core::doc::{
    Action, ArcData, AutoLayout, BinaryOp, Color, Direction, Easing, ExportFileFormat, ExportPreset, Expression, GlassEffect, GradientStop, Guide, GuideAxis,
    LayoutAlign, LayoutDirection, LayoutGrid, Node, NodeId, NodeKind, Overflow, OverlayPosition, OverrideField, Paint, PaintKind, ProgressiveBlur, PropValue,
    PrototypeDevice, Reaction, Rect, Sizing, StrokeEnd, StyleProperty, Transition, TransitionKind, Trigger, VariableKind, VariableValue, Vec2,
};
use vouy_design_core::ops::prototype::ScrollPosition;
use vouy_design_core::ops::{BlurKind, LookChange, PictureChange};
use vouy_design_core::play::Player;

const INK: &str = "17212B";

fn color(hex: &str) -> Color {
    Color::from_hex(hex).unwrap()
}

fn frame(e: &mut Editor, parent: NodeId, name: &str, r: [f32; 4], fill: Option<&str>, radius: f32) -> NodeId {
    let mut n = Node::frame(NodeId(0), Rect::new(r[0], r[1], r[2], r[3]));
    (n.name, n.corner_radii) = (name.into(), [radius; 4]);
    n.fills = fill.map(|f| Paint::solid(color(f))).into_iter().collect();
    e.insert(n, parent, None).unwrap()
}

fn shape(e: &mut Editor, parent: NodeId, name: &str, kind: NodeKind, r: [f32; 4], fill: &str) -> NodeId {
    let mut n = Node::rectangle(NodeId(0), Rect::new(r[0], r[1], r[2], r[3]));
    (n.name, n.kind, n.fills) = (name.into(), kind, vec![Paint::solid(color(fill))]);
    e.insert(n, parent, None).unwrap()
}

fn words(e: &mut Editor, parent: NodeId, name: &str, text: &str, at: [f32; 2], (size, weight): (f32, u16), hex: &str) -> NodeId {
    let id = e.insert(Node::text(NodeId(0), Rect::new(at[0], at[1], 0., 0.), text, Default::default()), parent, None).unwrap();
    e.edit_nodes(&[id], |n| {
        if let NodeKind::Text(t) = &mut n.kind {
            (t.style.font_size, t.style.font_weight) = (size, weight);
            t.style.fills = vec![Paint::solid(color(hex))];
        }
    })
    .unwrap();
    e.rename(id, name).unwrap();
    id
}

fn row(e: &mut Editor, id: NodeId, direction: LayoutDirection, gap: f32, padding: [f32; 4], sizing: [Sizing; 2]) {
    let across = direction == LayoutDirection::Horizontal;
    let auto = AutoLayout {
        direction,
        item_spacing: gap,
        padding,
        counter_align: if across { LayoutAlign::Center } else { LayoutAlign::Start },
        primary_sizing: sizing[0],
        counter_sizing: sizing[1],
        ..Default::default()
    };
    e.set_auto_layout(id, Some(auto)).unwrap();
}

fn slope(from: &str, to: &str) -> Paint {
    let stops = vec![GradientStop { pos: 0., color: color(from) }, GradientStop { pos: 1., color: color(to) }];
    let handles = [Vec2::new(0.5, 0.), Vec2::new(0.5, 1.), Vec2::new(1., 0.)];
    Paint { kind: PaintKind::LinearGradient { handles, stops }, ..Paint::solid(Color::WHITE) }
}

pub fn inner(e: &Editor, of: NodeId, name: &str) -> NodeId {
    let mut todo = e.node(of).unwrap().children.clone();
    while let Some(id) = todo.pop() {
        let n = e.node(id).unwrap();
        if n.name == name {
            return id;
        }
        todo.extend(&n.children);
    }
    panic!("there is no {name}");
}

fn on(trigger: Trigger, actions: Vec<Action>, kind: TransitionKind) -> Reaction {
    Reaction { trigger, actions, transition: Some(Transition { kind, easing: Easing::EaseOut, duration_ms: 300 }) }
}

/// A landscape as a PNG, drawn by the app itself.
fn photo() -> Vec<u8> {
    let mut e = Editor::blank("photo");
    let page = e.page();
    let sky = frame(&mut e, page, "Sky", [0., 0., 640., 480.], None, 0.);
    e.edit_nodes(&[sky], |n| n.fills = vec![slope("F6B26B", "7D4E8C")]).unwrap();
    shape(&mut e, sky, "Sun", NodeKind::Ellipse(ArcData::default()), [400., 90., 110., 110.], "FFF1D0");
    for (path, fill) in [
        ("M0 300L120 180 220 260 340 130 470 270 560 200 640 280V480H0Z", "5B4A7D"),
        ("M0 370L140 290 260 350 400 260 520 340 640 300V480H0Z", "3A3A63"),
        ("M0 430L180 380 330 420 500 370 640 410V480H0Z", "1E2745"),
    ] {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 640 480\" width=\"640\" height=\"480\"><path d=\"{path}\" fill=\"#{fill}\"/></svg>"
        );
        e.import_svg(&svg, "Hills", sky, Vec2::ZERO).unwrap();
    }
    Player::new(&e.doc, sky).unwrap().render(1.).unwrap().encode_png().unwrap()
}

pub struct All {
    pub home: NodeId,
    pub detail: NodeId,
    pub sheet: NodeId,
    /// Instances of the glass card on the first screen.
    pub cards: [NodeId; 2],
    pub card: NodeId,
    pub button: NodeId,
    pub save: NodeId,
    pub theme: String,
    pub dark: String,
    pub accent: String,
    pub visits: String,
    pub thread: String,
}

pub fn everything() -> (Editor, All) {
    let mut e = Editor::blank("Trail");
    let page = e.page();
    e.rename(page, "App").unwrap();

    let theme = e.add_variable_collection("Theme").unwrap();
    let light = e.variable_collections().iter().find(|c| c.id == theme).unwrap().default_mode.clone();
    e.rename_variable_mode(&theme, &light, "Light").unwrap();
    let dark = e.add_variable_mode(&theme, "Dark").unwrap();
    let paint = |e: &mut Editor, name: &str, day: &str, night: &str| {
        let id = e.add_variable(&theme, name, VariableKind::Color, Some(VariableValue::Color(color(day)))).unwrap();
        e.set_variable(&id, &dark, VariableValue::Color(color(night))).unwrap();
        id
    };
    let surface = paint(&mut e, "color/surface", "F6F2EA", "141A22");
    let ink = paint(&mut e, "color/ink", INK, "F2EEE6");
    let accent = paint(&mut e, "color/accent", "D9653B", "F08A5D");
    let button_color = e.add_variable(&theme, "button/back", VariableKind::Color, Some(VariableValue::Alias(accent.clone()))).unwrap();
    let state = e.add_variable_collection("State").unwrap();
    let visits = e.add_variable(&state, "visits", VariableKind::Number, Some(VariableValue::Number(0.))).unwrap();
    let round = e.add_variable(&state, "card radius", VariableKind::Number, Some(VariableValue::Number(24.))).unwrap();

    // Components.
    let button = |e: &mut Editor, name: &str, x: f32, back: &str, front: &str| {
        let id = frame(e, page, name, [x, 700., 120., 44.], Some(back), 22.);
        words(e, id, "Label", "Open", [0., 0.], (15., 600), front);
        row(e, id, LayoutDirection::Horizontal, 8., [12., 22., 12., 22.], [Sizing::Hug, Sizing::Hug]);
        e.create_component(id).unwrap()
    };
    let strong = button(&mut e, "Button/Strong", -420., "D9653B", "FFFFFF");
    let quiet = button(&mut e, "Button/Quiet", -300., "EADFCF", INK);
    e.bind(&[strong], "fills/0", &button_color).unwrap();
    let set = e.combine_as_variants(&[strong, quiet]).unwrap();
    e.rename_component_property(set, "Property 1", "Style").unwrap();
    let label = inner(&e, strong, "Label");
    e.create_property_from_layer(label, OverrideField::Characters, Some("Label")).unwrap();
    let label = inner(&e, quiet, "Label");
    e.bind_property(label, OverrideField::Characters, Some("Label")).unwrap();
    e.add_reaction(strong, on(Trigger::WhileHovering, vec![Action::ChangeTo { dest: quiet }], TransitionKind::SmartAnimate)).unwrap();

    let card = frame(&mut e, page, "Glass card", [-420., 0., 160., 120.], Some("FFFFFF"), 24.);
    e.edit_nodes(&[card], |n| n.fills[0].opacity = 0.18).unwrap();
    e.set_glass(&[card], Some(&GlassEffect { frost: 6., depth: 18., ..Default::default() })).unwrap();
    let title = words(&mut e, card, "Title", "Ridge", [16., 62.], (19., 600), "FFFFFF");
    words(&mut e, card, "Length", "8 km", [16., 88.], (13., 400), "FFFFFF");
    let ring = shape(&mut e, card, "Progress", NodeKind::Ellipse(ArcData::default()), [16., 16., 32., 32.], "FFFFFF");
    e.set_look(&[ring], &LookChange::Arc(ArcData { start: -1.57, end: 2.6, inner_radius: 0.72 })).unwrap();
    for corner in ["topLeftRadius", "topRightRadius", "bottomLeftRadius", "bottomRightRadius"] {
        e.bind(&[card], corner, &round).unwrap();
    }
    let card = e.create_component(card).unwrap();
    e.create_property_from_layer(title, OverrideField::Characters, Some("Title")).unwrap();
    e.create_property_from_layer(ring, OverrideField::Visible, Some("Progress")).unwrap();

    // First screen.
    let home = frame(&mut e, page, "Home", [0., 0., 390., 780.], Some("F6F2EA"), 40.);
    e.bind(&[home], "fills/0", &surface).unwrap();
    e.edit_nodes(&[home], |n| {
        if let NodeKind::Frame(f) = &mut n.kind {
            f.clips_content = true;
        }
    })
    .unwrap();
    let hero = shape(&mut e, home, "Photo", NodeKind::Rectangle, [0., 0., 390., 420.], "FFFFFF");
    let picture = photo();
    e.set_image_fill(&[hero], picture.clone()).unwrap();
    let fog = shape(&mut e, home, "Fog", NodeKind::Rectangle, [0., 300., 390., 120.], "FFFFFF");
    e.edit_nodes(&[fog], |n| n.fills[0].opacity = 0.01).unwrap();
    e.set_blur(&[fog], BlurKind::Background, 24., Some(ProgressiveBlur::DOWN)).unwrap();
    let first = e.create_instance(card, home, Vec2::new(24., 270.)).unwrap();
    let second = e.create_instance(card, home, Vec2::new(206., 270.)).unwrap();
    e.set_instance_property(&[second], "Title", PropValue::Text("Lake".into())).unwrap();
    e.set_instance_property(&[second], "Progress", PropValue::Bool(false)).unwrap();
    let head = words(&mut e, home, "Heading", "Walk today", [24., 446.], (32., 700), INK);
    e.bind(&[head], "fills/0", &ink).unwrap();
    let heading = e.create_style("Heading", StyleProperty::Text, head).unwrap();
    words(&mut e, home, "Note", "Two trails are close to you.", [24., 494.], (15., 400), "6E7681");
    let go = e.create_instance(strong, home, Vec2::new(24., 536.)).unwrap();
    let save = e.create_instance(quiet, home, Vec2::new(130., 536.)).unwrap();
    e.set_instance_property(&[save], "Label", PropValue::Text("Save".into())).unwrap();

    // Portraits: a picture under a mask, a turned and cropped one, a merged shape and an arrow.
    let disc = shape(&mut e, home, "Disc", NodeKind::Ellipse(ArcData::default()), [24., 610., 72., 72.], "000000");
    let face = shape(&mut e, home, "Face", NodeKind::Rectangle, [14., 600., 110., 90.], "FFFFFF");
    e.set_image_fill(&[face], picture.clone()).unwrap();
    let masked = e.use_as_mask(&[disc, face]).unwrap();
    e.rename(masked, "Portrait").unwrap();
    let crop = shape(&mut e, home, "Crop", NodeKind::Rectangle, [112., 610., 72., 72.], "FFFFFF");
    e.set_image_fill(&[crop], picture).unwrap();
    e.set_picture(&[crop], &PictureChange::Crop(Rect::new(0.55, 0.1, 0.3, 0.4))).unwrap();
    e.set_look(&[crop], &LookChange::Radius(20.)).unwrap();
    e.set_look(&[crop], &LookChange::Smoothing(0.6)).unwrap();
    let a = shape(&mut e, home, "Moon", NodeKind::Ellipse(ArcData::default()), [204., 616., 60., 60.], "D9653B");
    let b = shape(&mut e, home, "Bite", NodeKind::Ellipse(ArcData::default()), [224., 606., 56., 56.], "D9653B");
    let moon = e.boolean(&[a, b], vouy_design_core::doc::BooleanOp::Subtract).unwrap();
    e.bind(&[moon], "fills/0", &accent).unwrap();
    let mut line = Node::rectangle(NodeId(0), Rect::new(286., 646., 80., 0.));
    (line.name, line.kind, line.fills) = ("Arrow".into(), NodeKind::Line, Vec::new());
    line.stroke.paints = vec![Paint::solid(color("D9653B"))];
    line.stroke.weight = 3.;
    let line = e.insert(line, home, None).unwrap();
    e.set_look(&[line], &LookChange::EndMark(StrokeEnd::Arrow)).unwrap();

    // Second screen, which scrolls, with a bar that stays.
    let detail = frame(&mut e, page, "Detail", [460., 0., 390., 780.], Some("F6F2EA"), 40.);
    e.bind(&[detail], "fills/0", &surface).unwrap();
    for i in 0..8 {
        let names = ["Start", "Bridge", "Spring", "Pines", "Ridge", "Summit", "Hut", "Valley"];
        let stop = frame(&mut e, detail, names[i], [24., 96. + 130. * i as f32, 342., 114.], Some("FFFFFF"), 20.);
        words(&mut e, stop, "Stop", names[i], [20., 20.], (18., 600), INK);
        words(&mut e, stop, "Far", &format!("{} km from the start", i + 1), [20., 50.], (13., 400), "6E7681");
    }
    let bar = frame(&mut e, detail, "Bar", [16., 16., 358., 60.], Some("FFFFFF"), 30.);
    e.edit_nodes(&[bar], |n| n.fills[0].opacity = 0.3).unwrap();
    e.set_glass(&[bar], Some(&GlassEffect { frost: 10., ..Default::default() })).unwrap();
    let title = words(&mut e, bar, "Bar title", "Ridge trail", [24., 18.], (18., 600), INK);
    e.apply_style(&[title], &heading).unwrap();
    e.edit_nodes(&[detail], |n| {
        if let NodeKind::Frame(f) = &mut n.kind {
            f.clips_content = true;
        }
    })
    .unwrap();
    e.set_overflow(&[detail], Overflow::Vertical).unwrap();
    e.set_scroll_position(&[bar], ScrollPosition::Fixed).unwrap();
    e.add_reaction(bar, on(Trigger::OnClick, vec![Action::Back], TransitionKind::Push(Direction::Right))).unwrap();

    let sheet = frame(&mut e, page, "Saved sheet", [920., 0., 340., 180.], Some("FFFFFF"), 28.);
    words(&mut e, sheet, "Saved", "Saved for later", [28., 36.], (22., 700), INK);
    let done = e.create_instance(strong, sheet, Vec2::new(28., 104.)).unwrap();
    e.set_instance_property(&[done], "Label", PropValue::Text("Done".into())).unwrap();
    e.add_reaction(done, on(Trigger::OnClick, vec![Action::CloseOverlay], TransitionKind::Dissolve)).unwrap();

    // The first click only counts, the second goes on. Both screens follow the theme.
    let once = Expression::Binary { op: BinaryOp::Ge, lhs: Box::new(Expression::Variable(visits.clone())), rhs: Box::new(Expression::number(1.)) };
    let more = Expression::Binary { op: BinaryOp::Add, lhs: Box::new(Expression::Variable(visits.clone())), rhs: Box::new(Expression::number(1.)) };
    let count = Action::SetVariable { variable: visits.clone(), value: more };
    let test = Action::Conditional { branches: vec![(once, vec![Action::Navigate { dest: detail, preserve_scroll: false }])], otherwise: vec![count] };
    e.add_reaction(go, on(Trigger::OnClick, vec![test], TransitionKind::Push(Direction::Left))).unwrap();
    let open = Action::OpenOverlay { dest: sheet, position: OverlayPosition::BottomCenter, offset: Vec2::ZERO, close_on_click_outside: true, background: None };
    e.add_reaction(save, on(Trigger::OnClick, vec![open], TransitionKind::MoveIn(Direction::Top))).unwrap();
    let night = Action::SetVariableMode { collection: theme.clone(), mode: dark.clone() };
    e.add_reaction(home, on(Trigger::KeyPress { keys: "D".into() }, vec![night], TransitionKind::Dissolve)).unwrap();
    e.connect(first, detail).unwrap();
    e.add_flow(home, Some("Find a trail")).unwrap();
    e.set_prototype_device(PrototypeDevice { preset: None, size: Some(Vec2::new(390., 780.)), background: Some(color("0E1116")) }).unwrap();

    e.add_guide(Guide { axis: GuideAxis::X, offset: 24., frame: Some(home) }).unwrap();
    e.add_guide(Guide { axis: GuideAxis::Y, offset: 420., frame: None }).unwrap();
    e.add_layout_grid(&[detail], LayoutGrid::Columns { count: 4, gutter: 16., offset: 24., color: Color { a: 0.08, ..color("D9653B") } }).unwrap();
    e.add_export_preset(&[home, first], ExportPreset { format: ExportFileFormat::Png, suffix: "@2x".into(), ..Default::default() }).unwrap();
    e.add_export_preset(&[moon], ExportPreset { format: ExportFileFormat::Svg, ..Default::default() }).unwrap();
    let thread = e.add_comment(Some(first), Vec2::new(150., 10.), "Reviewer", "Is the glass clear enough here?").unwrap();
    e.reply_comment(&thread, "Designer", "Less frost, yes.").unwrap();
    let old = e.add_comment(None, Vec2::new(460., -60.), "Reviewer", "The list may get longer.").unwrap();
    e.resolve_thread(&old, true).unwrap();

    // The night version stands on a page of its own.
    let nights = e.add_page(Some("Night")).unwrap();
    let copy = e.copy(&[home]).unwrap();
    let night = e.paste(&copy, Some(nights), None).unwrap()[0];
    e.rename(night, "Home at night").unwrap();
    e.set_variable_mode(&[night], &theme, Some(&dark)).unwrap();
    e.set_page(page).unwrap();
    e.select([]);
    (e, All { home, detail, sheet, cards: [first, second], card, button: go, save, theme, dark, accent, visits, thread })
}
