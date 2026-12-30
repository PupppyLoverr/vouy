//! Animations through the tools for agents, from a preset to a file that moves.

#[allow(dead_code)]
mod common;

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::file;
use vouy_design_core::tools::Tools;

fn fine(t: &Tools, name: &str, args: Value) -> Value {
    t.call(name, &args).unwrap().unwrap_or_else(|e| panic!("{name} {args}: {e}")).data
}

fn wrong(t: &Tools, args: Value, says: &str) {
    let e = t.call("design_motion", &args).unwrap().err().unwrap_or_else(|| panic!("{args} went through")).to_string();
    assert!(e.contains(says), "{args}: {e}");
}

/// A frame with three cards. Returns the file, the frame and the cards.
fn cards(desk: &Desk) -> (Tools, String, u64, Vec<u64>) {
    let t = desk.tools();
    let f = desk.root().join("a.vouydesign").to_str().unwrap().to_string();
    fine(&t, "design_create", json!({"file": f}));
    let frame = fine(&t, "design_add", json!({"file": f, "kind": "frame", "x": 0, "y": 0, "w": 300, "h": 120, "fill": "#FFFFFF"}))["ids"][0].as_u64().unwrap();
    let card = |i: u64| {
        let args = json!({"file": f, "kind": "rectangle", "parent": frame, "x": 10 + i * 95, "y": 30, "w": 80, "h": 60, "fill": "#1E90FF"});
        fine(&t, "design_add", args)["ids"][0].as_u64().unwrap()
    };
    let all = (0..3).map(card).collect();
    (t, f, frame, all)
}

#[test]
fn an_agent_animates_and_sees_it() {
    let desk = Desk::new("motion");
    let (t, f, frame, cards) = cards(&desk);
    fine(&t, "design_motion", json!({"file": f, "action": "preset", "ids": cards, "preset": "Rise", "at": 200, "duration": 400, "stagger": 100}));
    let list = fine(&t, "design_motion", json!({"file": f, "action": "list"}));
    let starts: Vec<u64> = list["layers"].as_array().unwrap().iter().map(|l| l["clips"][0]["at"].as_u64().unwrap()).collect();
    assert_eq!(starts, [200, 300, 400]);
    fine(&t, "design_motion", json!({"file": f, "action": "timeline", "length": 1500, "fps": 30, "loop": true}));
    let keys = json!([{"at": 600, "value": 0}, {"at": 1200, "value": 90, "easing": "bouncy"}]);
    fine(&t, "design_motion", json!({"file": f, "action": "keyframes", "ids": [cards[0]], "property": "rotation", "keys": keys}));
    let list = fine(&t, "design_motion", json!({"file": f, "action": "list"}));
    assert_eq!(list["timeline"], json!({"length": 1500, "fps": 30, "loop": true}));
    let first = list["layers"].as_array().unwrap().iter().find(|l| l["id"] == cards[0]).unwrap();
    assert_eq!(first["keyframes"]["rotation"][1], json!({"at": 1200, "value": 90, "easing": "bouncy"}));

    let reply = t.call("design_motion", &json!({"file": f, "action": "preview", "id": frame, "count": 6})).unwrap().unwrap();
    assert_eq!(reply.data["moments"].as_array().unwrap().len(), 6);
    assert!(reply.image.is_some_and(|png| png.starts_with(b"\x89PNG")));
    let css = fine(&t, "design_motion", json!({"file": f, "action": "css", "id": frame}));
    assert!(css["css"].as_str().unwrap().contains("@keyframes"));
    assert_eq!(css["classes"].as_object().unwrap().len(), 3);

    fine(&t, "design_motion", json!({"file": f, "action": "stagger", "ids": cards, "step": 50}));
    fine(&t, "design_motion", json!({"file": f, "action": "clear", "ids": cards}));
    let list = fine(&t, "design_motion", json!({"file": f, "action": "list"}));
    assert_eq!(list["layers"], json!([]));
    fine(&t, "design_undo", json!({"file": f}));
    let list = fine(&t, "design_motion", json!({"file": f, "action": "list"}));
    assert_eq!(list["layers"].as_array().unwrap().len(), 3);
    file::load(std::path::Path::new(&f)).unwrap();
}

#[test]
fn animations_go_into_files_inside_the_folder_only() {
    let desk = Desk::new("motion");
    let (t, f, frame, cards) = cards(&desk);
    wrong(&t, json!({"file": f, "action": "preview"}), "animated");
    fine(&t, "design_motion", json!({"file": f, "action": "preset", "ids": cards, "preset": "Slam"}));
    let out = |to: &str| json!({"file": f, "action": "export", "id": frame, "to": to, "fps": 10, "scale": 0.5});
    fine(&t, "design_motion", out("a.gif"));
    fine(&t, "design_motion", out("a.svg"));
    let gif = std::fs::read(desk.root().join("a.gif")).unwrap();
    assert!(gif.starts_with(b"GIF89a"));
    let svg = std::fs::read_to_string(desk.root().join("a.svg")).unwrap();
    assert!(svg.starts_with("<svg") && svg.contains("@keyframes"));
    wrong(&t, out("a.gif"), "exists");
    wrong(&t, out("a.avi"), ".mp4");
    fine(&t, "design_motion", out("b.svg/"));
    assert!(std::fs::read_to_string(desk.root().join("b.svg")).unwrap().starts_with("<svg"));
    wrong(&t, out("../../b.gif"), "");
    assert!(!desk.root().join("../../b.gif").exists());
}

#[test]
fn an_agent_writes_a_video() {
    let desk = Desk::new("motion");
    let (t, f, frame, cards) = cards(&desk);
    fine(&t, "design_motion", json!({"file": f, "action": "preset", "ids": cards, "preset": "Pop"}));
    let out = |to: &str| json!({"file": f, "action": "export", "id": frame, "to": to, "fps": 10, "scale": 0.5});
    let clear = |to: &str| {
        let mut args = out(to);
        args["transparent"] = json!(true);
        args
    };
    wrong(&t, clear("a.gif"), ".webm");
    wrong(&t, clear("a.mp4"), "WebM");
    wrong(&t, out("../b.mp4"), "\"..\"");
    wrong(&t, out("/b.mp4"), "outside");
    if vouy_design_core::video::find_ffmpeg().is_none() {
        println!("skipped: ffmpeg is not installed");
        wrong(&t, out("a.mp4"), "ffmpeg");
        return;
    }
    let made = fine(&t, "design_motion", out("out/a.mp4"));
    assert_eq!((&made["w"], &made["h"]), (&json!(150), &json!(60)));
    let mp4 = std::fs::read(desk.root().join("out/a.mp4")).unwrap();
    assert_eq!((&mp4[4..8], made["bytes"].as_u64()), (&b"ftyp"[..], Some(mp4.len() as u64)));
    wrong(&t, out("out/a.mp4"), "overwrite");
    assert_eq!(std::fs::read(desk.root().join("out/a.mp4")).unwrap(), mp4);
    fine(&t, "design_motion", clear("a.webm"));
    assert!(std::fs::read(desk.root().join("a.webm")).unwrap().starts_with(&[0x1a, 0x45, 0xdf, 0xa3]));
}

#[test]
fn wrong_animations_are_refused_and_change_nothing() {
    let desk = Desk::new("motion");
    let (t, f, _, cards) = cards(&desk);
    let before = std::fs::read(&f).unwrap();
    let key = |p: &str, key: Value| json!({"file": f, "action": "keyframes", "ids": [cards[0]], "property": p, "keys": [key]});
    wrong(&t, key("opacity", json!({"at": 0, "value": 4})), "0 to 1");
    wrong(&t, key("position", json!({"at": 0, "value": 4})), "two numbers");
    wrong(&t, key("fill", json!({"at": 0, "value": 4})), "color");
    wrong(&t, key("rotation", json!({"at": 900_000, "value": 4})), "at");
    wrong(&t, key("shadow_x", json!({"at": 0, "value": 4})), "");
    wrong(&t, json!({"file": f, "action": "preset", "ids": cards, "preset": "Nope"}), "preset");
    wrong(&t, json!({"file": f, "action": "preset", "ids": [cards[0]], "preset": "Rise", "step": 5}), "step");
    wrong(&t, json!({"file": f, "action": "stagger", "ids": cards, "step": 100}), "");
    assert_eq!(std::fs::read(&f).unwrap(), before);
}

#[test]
fn animations_fit_into_a_batch() {
    let desk = Desk::new("motion");
    let (t, f, _, cards) = cards(&desk);
    let steps = json!([
        {"op": "update", "ids": [cards[0]], "opacity": 0.5},
        {"op": "motion", "action": "preset", "ids": cards, "preset": "Pop", "stagger": 60},
        {"op": "motion", "action": "timeline", "length": 3000}
    ]);
    fine(&t, "design_batch", json!({"file": f, "steps": steps}));
    let list = fine(&t, "design_motion", json!({"file": f, "action": "list"}));
    assert_eq!((list["layers"].as_array().unwrap().len(), &list["timeline"]["length"]), (3, &json!(3000)));
}
