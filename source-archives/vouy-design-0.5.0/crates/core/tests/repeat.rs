//! `design_repeat` and `design_colors` on real files.

mod common;

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::tools::Tools;

const FILE: &str = "app.vouydesign";

fn run(tools: &Tools, tool: &str, mut args: Value) -> Result<Value, String> {
    args["file"] = json!(FILE);
    tools.call(&format!("design_{tool}"), &args).expect("the tool is there").map(|r| r.data).map_err(|e| e.to_string())
}

fn fine(tools: &Tools, tool: &str, args: Value) -> Value {
    run(tools, tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn texts(tools: &Tools) -> Vec<String> {
    let rows = fine(tools, "read", json!({"kind": "text"}));
    let mut ids: Vec<u64> = rows["layers"].as_array().unwrap().iter().map(|r| r["id"].as_u64().unwrap()).collect();
    ids.sort();
    let all = fine(tools, "inspect", json!({"ids": ids}));
    all["layers"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_card_becomes_a_filled_grid() {
    let desk = Desk::new("repeat");
    let tools = desk.tools();
    fine(&tools, "create", json!({}));
    let made = fine(
        &tools,
        "batch",
        json!({"steps": [
            {"op": "add", "kind": "frame", "as": "card", "w": 200, "h": 100, "fill": "#FFFFFF"},
            {"op": "add", "kind": "text", "parent": "$card", "name": "Name", "text": "Name"},
            {"op": "add", "kind": "text", "parent": "$card", "name": "Price", "text": "0", "y": 40},
            {"op": "repeat", "action": "make", "ids": ["$card"], "across": 3, "down": 1, "gap": 12, "as": "grid"},
            {"op": "repeat", "action": "fill", "ids": ["$grid"], "one_each": true, "columns": {"Price": "cost"},
             "rows": [{"name": "Tea", "cost": 3.5}, {"name": "Rice", "cost": 2}, {"name": "Milk", "cost": 1}, {"name": "Figs", "cost": 6}]}
        ]}),
    );
    let grid = made["results"][3]["ids"][0].as_u64().unwrap();
    let shown = fine(&tools, "repeat", json!({"action": "fields", "ids": [grid]}));
    assert_eq!((&shown["copies"], &shown["across"]), (&json!(4), &json!(3)));
    assert_eq!(shown["fields"], json!([{"name": "Name", "kind": "text"}, {"name": "Price", "kind": "text"}]));
    let mut found = texts(&tools);
    found.sort();
    assert_eq!(found, ["1", "2", "3.5", "6", "Figs", "Milk", "Rice", "Tea"]);

    fine(&tools, "repeat", json!({"action": "set", "ids": [grid], "count": 2}));
    fine(&tools, "repeat", json!({"action": "fill", "ids": [grid], "samples": {"Name": "cities"}}));
    assert!(texts(&tools).contains(&"Nairobi".to_string()));
    for (args, part) in [
        (json!({"action": "fill", "ids": [grid], "rows": [{"color": 1}]}), "Name, Price"),
        (json!({"action": "fill", "ids": [grid], "samples": {"Name": "poems"}}), "poems"),
        (json!({"action": "fill", "ids": [grid], "samples": {"Nope": "names"}}), "Nope"),
        (json!({"action": "set", "ids": [grid], "count": 5000}), "count"),
        (json!({"action": "make", "ids": [grid], "across": 900, "down": 900}), "1000"),
    ] {
        let e = run(&tools, "repeat", args).unwrap_err();
        assert!(e.contains(part), "{e}");
    }
}

#[test]
fn colors_scales_and_contrast() {
    let desk = Desk::new("colors");
    let tools = desk.tools();
    fine(&tools, "create", json!({"background": "#FFFFFF"}));
    let id = fine(&tools, "add", json!({"kind": "text", "text": "Faint", "fill": "#CCCCCC"}))["ids"][0].as_u64().unwrap();
    let list = fine(&tools, "colors", json!({"action": "contrast"}));
    assert_eq!((&list["checked"], &list["too_faint"][0]["id"], &list["too_faint"][0]["contrast"]), (&json!(1), &json!(id), &json!(1.6)));
    assert_eq!(fine(&tools, "colors", json!({"action": "fix_contrast", "ids": [id]}))["fixed"], 1);
    assert_eq!(fine(&tools, "colors", json!({"action": "contrast"}))["too_faint"], json!([]));

    assert_eq!(fine(&tools, "colors", json!({"action": "add_scale", "name": "Brand", "color": "#3366FF"}))["added"], 11);
    let scale = fine(&tools, "colors", json!({"action": "scale", "color": "#3366FF"}));
    assert!(scale["scale"].as_array().unwrap().iter().any(|s| s["color"] == "#3366FF"));
    assert_eq!(fine(&tools, "colors", json!({"action": "add", "colors": {"Ink": "#111111"}}))["added"], 1);
    assert!(run(&tools, "colors", json!({"action": "add", "colors": {"Ink": "blue-ish"}})).is_err());
    assert!(run(&tools, "colors", json!({"action": "palette", "ids": [id]})).unwrap_err().contains("picture"));
}

#[test]
fn arrows_join_layers_and_follow() {
    let desk = Desk::new("arrows");
    let tools = desk.tools();
    fine(&tools, "create", json!({}));
    let one = |x: f64| fine(&tools, "add", json!({"kind": "frame", "x": x, "y": 0, "w": 100, "h": 80}))["ids"][0].as_u64().unwrap();
    let (a, b) = (one(0.), one(300.));
    let id = fine(&tools, "arrows", json!({"action": "join", "ids": [a, b], "line": "straight", "label": "Next"}))["ids"][0].as_u64().unwrap();
    let list = fine(&tools, "arrows", json!({"action": "list"}));
    assert_eq!(list["arrows"], json!([{"id": id, "from": a, "to": b, "line": "straight", "start": "none", "end": "arrow", "label": "Next"}]));
    fine(&tools, "arrows", json!({"action": "turn", "ids": [id]}));
    fine(&tools, "arrows", json!({"action": "set", "ids": [id], "label": "", "start": "circle"}));
    let list = fine(&tools, "arrows", json!({"action": "list"}));
    assert_eq!((&list["arrows"][0]["from"], &list["arrows"][0]["label"], &list["arrows"][0]["start"]), (&json!(b), &json!(null), &json!("circle")));
    assert!(run(&tools, "arrows", json!({"action": "join", "ids": [a]})).unwrap_err().contains("two"));

    let section = fine(&tools, "arrange", json!({"action": "section", "ids": [a, b, id]}))["ids"][0].as_u64().unwrap();
    assert_eq!(fine(&tools, "read", json!({"kind": "section"}))["layers"][0]["id"], section);
}

/// Prints how long one step of a drag takes. Run with `-- --ignored --nocapture`.
#[test]
#[ignore]
fn how_fast_arrows_follow() {
    use vouy_design_core::Editor;
    use vouy_design_core::doc::{Node, NodeId, Rect, Vec2};
    for arrows in [0, 1, 200] {
        let mut e = Editor::blank("t");
        let page = e.page();
        let mut frames = vec![e.insert(Node::frame(NodeId(0), Rect::new(0., 0., 200., 200.)), page, None).unwrap()];
        for i in 0..24 {
            e.insert(Node::rectangle(NodeId(0), Rect::new(i as f32 * 8., 8., 6., 6.)), frames[0], None).unwrap();
        }
        for i in 0..9 {
            let far = 300. * (1 << (i % 5)) as f32;
            let more = e.duplicate(&frames, if i < 5 { Vec2::new(far, 0.) } else { Vec2::new(0., far) }).unwrap();
            frames.extend(more);
        }
        for pair in frames.chunks(2).take(arrows) {
            e.join_layers(pair, &Default::default()).unwrap();
        }
        let from = std::time::Instant::now();
        for i in 0..200 {
            e.preview(|doc, ed| ed.node(doc, frames[0]).unwrap().transform.ty = i as f32);
        }
        println!("{} layers, {arrows} arrows: {:.2} ms a step", e.doc.nodes.len(), from.elapsed().as_secs_f64() * 5.);
        e.cancel_live();
    }
}
