//! Code with components, one design system from several screens, variations, and what a rebuilt picture gained.

mod common;

use std::collections::BTreeMap;

use common::Desk;
use serde_json::json;
use vouy_design_core::doc::{Effect, NodeKind, PaintKind, Vec2};
use vouy_design_core::ops::{Code, Variation, Write};
use vouy_design_core::replicate::draft::{Options, draft};
use vouy_design_core::replicate::{measure, source};
use vouy_design_core::{Editor, export};

fn write(e: &mut Editor, markup: &str) -> vouy_design_core::doc::NodeId {
    let page = e.page();
    e.write_markup(markup, Write::Into { parent: page, index: None }, &BTreeMap::new()).unwrap().roots[0]
}

fn rebuilt(markup: &str) -> (Editor, vouy_design_core::doc::NodeId) {
    let mut from = Editor::blank("Source");
    let root = write(&mut from, markup);
    let picture = source::decode(export::export_png(&from.doc, root, 1.)).unwrap();
    let mut e = Editor::blank("Rebuilt");
    let page = e.page();
    let done = draft(&mut e, &picture, &measure(&picture), page, &Options { name: "Screen".into(), ..Options::default() }).unwrap();
    (e, done.root)
}

fn all(e: &Editor, root: vouy_design_core::doc::NodeId) -> Vec<vouy_design_core::doc::NodeId> {
    let mut out = Vec::new();
    e.doc.walk(root, |n, _| out.push(n.id));
    out
}

#[test]
fn a_round_gradient_two_shadows_an_icon_and_a_row_are_rebuilt() {
    let (e, root) = rebuilt(
        r##"<frame name=Home w=640 h=480 fill=#F4F4F5>
  <ellipse x=40 y=40 w=200 h=200 fill="radial(#C4B5FD, #6D28D9)"/>
  <rect x=300 y=60 w=220 h=140 radius=16 fill=#FFFFFF shadow="0 2 4 #00000040, 0 10 24 #00000030"/>
  <icon name=heart x=60 y=300 size=48 color=#DC2626/>
  <rect x=40 y=380 w=170 h=50 fill=#2563EB/>
  <rect x=230 y=380 w=170 h=50 fill=#2563EB/>
  <rect x=420 y=380 w=170 h=50 fill=#2563EB/>
</frame>"##,
    );
    let nodes: Vec<_> = all(&e, root).into_iter().filter_map(|id| e.doc.get(id)).collect();
    assert!(nodes.iter().any(|n| n.fills.iter().any(|p| matches!(p.kind, PaintKind::RadialGradient { .. }))), "no round gradient");
    let shadows = nodes.iter().map(|n| n.effects.iter().filter(|x| matches!(x, Effect::DropShadow { .. })).count()).max();
    assert_eq!(shadows, Some(2), "the two shadows were not told apart");
    assert!(nodes.iter().any(|n| matches!(n.kind, NodeKind::Vector { .. })), "no vector icon: {:?}", nodes.iter().map(|n| &n.name).collect::<Vec<_>>());
    assert!(
        nodes.iter().any(|n| n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some())),
        "no auto layout: {}",
        nodes
            .iter()
            .map(|n| {
                let p = n.transform.apply(Vec2::ZERO);
                format!("{} {} {} {} {}", n.name, p.x, p.y, n.size.x, n.size.y)
            })
            .collect::<Vec<_>>()
            .join("; ")
    );
}

const SCREENS: &str = r##"<frame name=One w=300 h=200 fill=#FFFFFF>
  <rect x=20 y=20 w=100 h=40 radius=8 fill=#2563EB/>
  <text x=20 y=80 size=20 weight=700 color=#18181B>First title</text>
  <text x=20 y=120 size=14 color=#71717A>Some words</text>
</frame>"##;

#[test]
fn a_design_system_is_taken_out_of_two_screens_and_applied_to_a_third() {
    let mut e = Editor::blank("System");
    let one = write(&mut e, SCREENS);
    let two = write(&mut e, &SCREENS.replace("#2563EB", "#2664EA").replace("name=One", "name=Two x=400"));
    let report = e.extract_design_system(&[one, two]).unwrap();
    assert!(report.colors >= 3 && report.text_styles == 2 && report.radii == 1, "{report:?}");
    let button = |e: &Editor, root| all(e, root).into_iter().find(|id| e.doc.get(*id).is_some_and(|n| n.corner_radii[0] == 8.)).unwrap();
    let (a, b) = (button(&e, one), button(&e, two));
    let var = |e: &Editor, id| e.doc.get(id).unwrap().variables.bindings.get("fills/0").cloned().unwrap();
    assert_eq!(var(&e, a), var(&e, b), "nearly the same blue is one variable");

    let other = write(&mut e, &SCREENS.replace("#2563EB", "#1D5BD8").replace("size=20", "size=21").replace("name=One", "name=Three x=800"));
    let applied = e.apply_design_system(&[other]).unwrap();
    assert!(applied.linked >= 4, "{applied:?}");
    let c = button(&e, other);
    assert_eq!(var(&e, c), var(&e, a));
    let title = all(&e, other).into_iter().find(|id| e.doc.get(*id).is_some_and(|n| n.name.starts_with("First"))).unwrap();
    assert!(e.doc.get(title).unwrap().style_refs.iter().any(|(k, _)| k == "text"));
    let count = e.doc.variables.len();
    assert!(e.undo().is_ok());
    assert!(e.doc.get(c).unwrap().variables.bindings.is_empty(), "one undo step");
    assert_eq!(e.doc.variables.len(), count);

    let mut empty = Editor::blank("Empty");
    let frame = write(&mut empty, SCREENS);
    assert!(empty.apply_design_system(&[frame]).is_err());
}

#[test]
fn three_variations_stand_beside_the_frame() {
    let mut e = Editor::blank("Variations");
    let root = write(&mut e, SCREENS);
    let before = e.doc.get(root).unwrap().clone();
    let made = e.make_variations(root, &Variation::ALL).unwrap();
    assert_eq!(made.len(), 3);
    assert_eq!(e.doc.get(root), Some(&before));
    let fill = |e: &Editor, id| match e.doc.get(id).unwrap().fills[0].kind {
        PaintKind::Solid(c) => c,
        _ => panic!(),
    };
    assert!(fill(&e, made[0]).r < 0.3, "the white page is dark");
    assert!(e.doc.get(made[2]).unwrap().transform.apply(Vec2::ZERO).x > e.doc.get(made[1]).unwrap().transform.apply(Vec2::ZERO).x);
    assert!(e.undo().is_ok());
    assert!(made.iter().all(|id| e.doc.get(*id).is_none()), "one undo step");

    let desk = Desk::new("system");
    let tools = desk.tools();
    tools.call("design_create", &json!({"file": "a.vouydesign"})).unwrap().unwrap();
    let written = tools.call("design_write", &json!({"file": "a.vouydesign", "markup": SCREENS})).unwrap().unwrap();
    let id = written.data["ids"][0].clone();
    let reply = tools.call("design_system", &json!({"file": "a.vouydesign", "action": "variations", "ids": [id]})).unwrap().unwrap();
    assert_eq!(reply.data["ids"].as_array().unwrap().len(), 3);
}

#[test]
fn code_has_a_definition_for_each_component() {
    let mut e = Editor::blank("Code");
    let page = e.page();
    let button = write(&mut e, r##"<frame name=Button w=120 h=40 radius=8 fill=#2563EB><text x=20 y=10 size=14 color=#FFFFFF>Save</text></frame>"##);
    let component = e.create_component(button).unwrap();
    let screen = write(&mut e, r##"<frame name=Home w=390 h=300 fill=#FFFFFF x=400></frame>"##);
    let first = e.create_instance(component, screen, Vec2::new(20., 20.)).unwrap();
    let second = e.create_instance(component, screen, Vec2::new(20., 80.)).unwrap();
    let label = e.doc.get(second).unwrap().children[0];
    e.set_text(label, "Cancel").unwrap();
    assert!(page != screen && first != second);

    let react = e.code(screen, Code::ReactKit).unwrap();
    assert!(react.contains("function Button({ className = '', style, text = \"Save\" })") || react.contains("= \"Save\""), "{react}");
    assert_eq!(react.matches("function Button").count(), 1);
    assert!(react.contains("<Button") && react.contains("=\"Cancel\"") || react.contains("={\"Cancel\"}"), "{react}");
    let tailwind = e.code(screen, Code::TailwindKit).unwrap();
    assert!(tailwind.contains("className={`") && tailwind.contains("export function Home()"), "{tailwind}");
    let swift = e.code(screen, Code::SwiftUi).unwrap();
    assert!(swift.contains("struct ButtonView: View") && swift.contains("struct Home: View") && swift.contains("\"Cancel\""), "{swift}");
    if let Ok(dir) = std::env::var("VOUY_DESIGN_CODE") {
        std::fs::write(format!("{dir}/kit.jsx"), &react).unwrap();
        std::fs::write(format!("{dir}/kit-tailwind.jsx"), &tailwind).unwrap();
        std::fs::write(format!("{dir}/Design.swift"), &swift).unwrap();
    }
}
