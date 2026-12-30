//! `design_diff` on real files.

mod common;

use common::Desk;
use serde_json::{Value, json};

#[test]
fn an_agent_sees_what_changed_since_a_copy() {
    let desk = Desk::new("diff");
    let tools = desk.tools();
    let call = |name: &str, args: Value| tools.call(name, &args).unwrap().map(|r| r.data);
    let fine = |name: &str, args: Value| call(name, args).unwrap_or_else(|e| panic!("{name}: {e}"));
    fine("design_create", json!({"file": "now.vouydesign"}));
    let card = fine("design_add", json!({"file": "now.vouydesign", "kind": "frame", "name": "Card", "w": 100, "h": 50}))["ids"][0].clone();
    std::fs::copy(desk.root().join("now.vouydesign"), desk.root().join("before.vouydesign")).unwrap();
    fine("design_update", json!({"file": "now.vouydesign", "ids": [card], "w": 140}));
    fine("design_add", json!({"file": "now.vouydesign", "kind": "text", "text": "Hi", "parent": card}));

    let before = std::fs::read(desk.root().join("now.vouydesign")).unwrap();
    let ask = json!({"file": "now.vouydesign", "before": "before.vouydesign"});
    let out = fine("design_diff", ask.clone());
    assert_eq!((out["total"].as_u64(), out["same_file"].as_bool()), (Some(2), Some(true)), "{out}");
    assert_eq!(
        out["changes"][0],
        json!({"change": "changed", "what": "Frame \"Card\"", "id": card, "page": 1, "properties": [{"name": "width", "old": "100", "new": "140"}]})
    );
    assert_eq!(out["changes"][1]["change"], "added");
    let with = |more: Value| {
        let mut args = ask.clone();
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    let part = fine("design_diff", with(json!({"limit": 1, "page": "Page 1"})));
    assert_eq!((part["next_offset"].as_u64(), part["changes"].as_array().unwrap().len()), (Some(1), 1));
    assert_eq!(fine("design_diff", with(json!({"offset": 1})))["changes"].as_array().unwrap().len(), 1);
    assert!(call("design_diff", with(json!({"page": "Nope"}))).is_err());
    assert!(call("design_diff", with(json!({"limit": 0}))).is_err());
    assert!(call("design_diff", json!({"file": "now.vouydesign", "before": "../../outside.vouydesign"})).is_err());
    assert!(call("design_diff", json!({"file": "now.vouydesign", "before": "missing.vouydesign"})).is_err());
    assert_eq!(std::fs::read(desk.root().join("now.vouydesign")).unwrap(), before, "it only reads");

    fine("design_create", json!({"file": "other.vouydesign"}));
    for i in 0..4 {
        fine("design_add", json!({"file": "other.vouydesign", "kind": "star", "name": format!("Star {i}"), "w": 9, "h": 9}));
    }
    let out = fine("design_diff", json!({"file": "other.vouydesign", "before": "now.vouydesign"}));
    assert_eq!(out["same_file"], false);
    assert!(out["warnings"][0].as_str().unwrap().contains("do not share their layers"));
}
