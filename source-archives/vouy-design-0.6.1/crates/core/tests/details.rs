//! Space between paragraphs, the direction of text, which layer lies on top, and where variables are offered.

mod common;

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::canvas::hit::HitIndex;
use vouy_design_core::doc::{Color, NodeId, NodeKind, Paint, Rect, Vec2};
use vouy_design_core::play::Player;
use vouy_design_core::tools::{Format, What, render};
use vouy_design_core::{Editor, export, file, site};

const FILE: &str = "a.vouydesign";

fn run(desk: &Desk, name: &str, mut args: Value) -> Result<Value, String> {
    args["file"] = json!(FILE);
    desk.tools().call(name, &args).unwrap().map(|r| r.data).map_err(|e| e.to_string())
}

fn load(desk: &Desk) -> Editor {
    Editor::open(file::load(&desk.root().join(FILE)).unwrap().doc)
}

fn add(desk: &Desk, args: Value) -> u64 {
    run(desk, "design_add", args).unwrap()["ids"][0].as_u64().unwrap()
}

fn inspect(desk: &Desk, id: u64) -> Value {
    run(desk, "design_inspect", json!({"ids": [id]})).unwrap()["layers"][0].clone()
}

#[test]
fn paragraphs_have_space_between_them_in_every_export() {
    let desk = Desk::new("details-space");
    run(&desk, "design_create", json!({"page": "Home"})).unwrap();
    let frame = add(&desk, json!({"kind": "frame", "w": 400, "h": 300, "fill": "#FFFFFF"}));
    let id = add(&desk, json!({"kind": "text", "parent": frame, "text": "One\nTwo", "font_size": 20, "line_height": 24, "fill": "#000000"}));
    let tall = |desk: &Desk| inspect(desk, id)["h"].as_f64().unwrap();
    let plain = export::export_svg(&load(&desk).doc, NodeId(frame), &Default::default());
    assert_eq!(tall(&desk), 48.);
    run(&desk, "design_update", json!({"ids": [id], "paragraph_spacing": 18})).unwrap();
    assert_eq!((tall(&desk), &inspect(&desk, id)["paragraph_spacing"]), (66., &json!(18)));
    let doc = load(&desk).doc;
    assert_ne!(export::export_svg(&doc, NodeId(frame), &Default::default()), plain, "the second line lies lower");
    assert!(export::html_for(&doc, NodeId(frame)).contains("One<span style=\"display: block; height: 18px;\"></span>Two"));
    assert!(export::react_for(&doc, NodeId(frame)).contains("One<span style={{ display: \"block\", height: 18 }} />Two"));
    assert!(export::tailwind_for(&doc, NodeId(frame)).contains("<span class=\"block h-[18px]\"></span>"));
    let made = site::export(&doc).unwrap();
    let text = |path: &str| String::from_utf8(made.files.iter().find(|f| f.path == path).unwrap().bytes.clone()).unwrap();
    assert!(text("index.html").contains("One<span class=\""), "{}", text("index.html"));
    assert!(text("site.css").contains("display: block;\n  height: 18px;"), "{}", text("site.css"));

    // An empty paragraph keeps its line.
    run(&desk, "design_update", json!({"ids": [id], "text": "One\n\nTwo"})).unwrap();
    let html = export::html_for(&load(&desk).doc, NodeId(frame));
    assert!(html.contains("</span><br><span") && html.matches("<br>").count() == 1, "{html}");
    let shape = add(&desk, json!({"kind": "rectangle"}));
    assert!(run(&desk, "design_update", json!({"ids": [shape], "paragraph_spacing": 4})).unwrap_err().contains("paragraph_spacing"));
    assert!(run(&desk, "design_update", json!({"ids": [id], "paragraph_spacing": -4})).is_err());
}

#[test]
fn text_runs_from_right_to_left() {
    let desk = Desk::new("details-way");
    run(&desk, "design_create", json!({"page": "Home"})).unwrap();
    let id = add(&desk, json!({"kind": "text", "text": "Word one.", "w": 300, "font_size": 20, "fill": "#000000"}));
    let picture = |desk: &Desk| render(load(desk).doc, &What::Layers(vec![NodeId(id)]), Format::Png, 1.).unwrap();
    let before = picture(&desk);
    assert_eq!(inspect(&desk, id)["text_direction"], "auto");
    run(&desk, "design_update", json!({"ids": [id], "text_direction": "rtl"})).unwrap();
    assert_eq!(inspect(&desk, id)["text_direction"], "rtl");
    assert_ne!(picture(&desk), before, "the period goes to the left");
    assert!(export::css_for(&load(&desk).doc, NodeId(id)).contains("direction: rtl;"));
}

#[test]
fn the_first_layer_can_lie_on_top() {
    let desk = Desk::new("details-order");
    run(&desk, "design_create", json!({"page": "Home"})).unwrap();
    let frame = add(&desk, json!({"kind": "frame", "w": 160, "h": 100}));
    let red = add(&desk, json!({"kind": "rectangle", "parent": frame, "w": 100, "h": 100, "fill": "#FF0000"}));
    let blue = add(&desk, json!({"kind": "rectangle", "parent": frame, "w": 100, "h": 100, "fill": "#0000FF"}));
    run(&desk, "design_arrange", json!({"action": "auto_layout", "ids": [frame], "direction": "horizontal", "padding": 0})).unwrap();
    let mut e = load(&desk);
    e.edit_nodes(&[NodeId(frame)], |n| n.kind.frame_props_mut().unwrap().auto_layout.as_mut().unwrap().item_spacing = -40.).unwrap();
    file::save_over(&desk.root().join(FILE), &file::encode(&e.doc).unwrap()).unwrap();
    // The point (80, 50) lies in both.
    let look = |e: &Editor| {
        let png = render(e.doc.clone(), &What::Layers(vec![NodeId(frame)]), Format::Png, 1.).unwrap();
        let p = image::load_from_memory(&png).unwrap().to_rgba8().get_pixel(80, 50).0;
        let svg = export::export_svg(&e.doc, NodeId(frame), &Default::default());
        let hit = HitIndex::build(e).hit(e, e.doc.world_transform(NodeId(frame)).apply(Vec2::new(80., 50.)), 0., true);
        ([p[0], p[2]], svg.rfind("FF0000") > svg.rfind("0000FF"), hit)
    };
    assert_eq!(look(&load(&desk)), ([0, 255], false, Some(NodeId(blue))));
    assert_eq!(inspect(&desk, frame)["auto_layout"]["first_on_top"], false);
    run(&desk, "design_arrange", json!({"action": "auto_layout", "ids": [frame], "first_on_top": true})).unwrap();
    let e = load(&desk);
    assert_eq!(look(&e), ([255, 0], true, Some(NodeId(red))));
    assert_eq!(e.node(NodeId(frame)).unwrap().children, [NodeId(red), NodeId(blue)], "the order of the list stays");
    assert_eq!(inspect(&desk, frame)["auto_layout"]["first_on_top"], true);
    assert!(export::css_for(&e.doc, NodeId(red)).contains("z-index: 2;"));
    assert!(export::css_for(&e.doc, NodeId(blue)).contains("z-index: 1;"));
    assert!(export::css_for(&e.doc, NodeId(frame)).contains("isolation: isolate;"));
    assert!(export::tailwind_for(&e.doc, NodeId(frame)).contains("[z-index:2]"));
    let css = site::export(&e.doc).unwrap().files.iter().find(|f| f.path == "site.css").map(|f| String::from_utf8(f.bytes.clone()).unwrap()).unwrap();
    assert!(css.contains("z-index: 2;") && css.contains("isolation: isolate;"), "{css}");

    // The prototype shows the same.
    let mut player = Player::new(&e.doc, NodeId(frame)).unwrap();
    let shown = player.render(1.).unwrap();
    let at = (50 * shown.width() + 80) as usize * 4;
    assert_eq!(shown.data()[at..at + 3], [255, 0, 0]);
}

#[test]
fn variables_are_offered_where_they_belong() {
    let desk = Desk::new("details-scopes");
    run(&desk, "design_create", json!({"page": "Home"})).unwrap();
    let vars = |args: Value| run(&desk, "design_variables", args);
    vars(json!({"action": "add_collection", "name": "Theme"})).unwrap();
    vars(json!({"action": "add", "collection": "Theme", "name": "Ink", "type": "color", "value": "#112233", "scopes": ["text_fill", "stroke"]})).unwrap();
    vars(json!({"action": "add", "collection": "Theme", "name": "Space", "type": "number", "value": 8})).unwrap();
    vars(json!({"action": "set", "variable": "Space", "scopes": ["gap", "gap"]})).unwrap();
    let list = vars(json!({"action": "list"})).unwrap();
    let rows = &list["collections"][0]["variables"];
    assert_eq!((&rows[0]["scopes"], &rows[1]["scopes"]), (&json!(["text_fill", "stroke"]), &json!(["gap"])));
    assert!(vars(json!({"action": "set", "variable": "Space", "scopes": ["text_fill"]})).unwrap_err().contains("text_fill"));
    assert!(vars(json!({"action": "set", "variable": "Space", "scopes": ["nothing"]})).is_err());

    let mut e = load(&desk);
    let page = e.page();
    let node = vouy_design_core::doc::Node::rectangle(NodeId(0), Rect::new(0., 0., 50., 50.));
    let shape = e.insert(node, page, None).unwrap();
    e.edit_nodes(&[shape], |n| n.fills = vec![Paint::solid(Color::BLACK)]).unwrap();
    let words = vouy_design_core::canvas::new_text(&mut e, Vec2::new(100., 0.)).unwrap();
    assert!(matches!(e.node(words).unwrap().kind, NodeKind::Text(_)));
    let offered = |e: &Editor, id, key| e.variables_for(id, key).iter().map(|v| v.name.clone()).collect::<Vec<_>>();
    assert_eq!(offered(&e, words, "fills/0"), ["Ink"]);
    assert!(offered(&e, shape, "fills/0").is_empty() && offered(&e, shape, "width").is_empty());

    vars(json!({"action": "set", "variable": "Ink", "scopes": []})).unwrap();
    assert!(vars(json!({"action": "list"})).unwrap()["collections"][0]["variables"][0].get("scopes").is_none());
}
