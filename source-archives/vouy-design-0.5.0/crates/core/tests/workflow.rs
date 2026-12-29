//! Whole journeys through the tools, on real files.

mod common;

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::tools::{Operation, Reply, Tools, Workspace, apply};
use vouy_design_core::{Editor, export, file};

const FILE: &str = "card.vouydesign";

fn reply(tools: &Tools, name: &str, mut args: Value) -> Result<Reply, String> {
    if args.get("file").is_none() {
        args["file"] = json!(FILE);
    }
    tools.call(name, &args).unwrap_or_else(|| panic!("no tool {name}")).map_err(|e| e.to_string())
}

fn call(tools: &Tools, name: &str, args: Value) -> Value {
    reply(tools, name, args.clone()).unwrap_or_else(|e| panic!("{name} {args}: {e}")).data
}

fn error(tools: &Tools, name: &str, args: Value) -> String {
    match reply(tools, name, args.clone()) {
        Ok(r) => panic!("{name} {args} worked: {}", r.data),
        Err(e) => e,
    }
}

fn add(tools: &Tools, args: Value) -> u64 {
    call(tools, "design_add", args)["ids"][0].as_u64().unwrap()
}

fn inspect(tools: &Tools, id: u64) -> Value {
    call(tools, "design_inspect", json!({"ids": [id]}))["layers"][0].clone()
}

#[test]
fn from_an_empty_file_to_a_picture() {
    let desk = Desk::new("journey");
    let tools = desk.tools();
    let path = desk.root().join(FILE);
    let made = call(&tools, "design_create", json!({"name": "Card", "page": "Home"}));
    assert_eq!(made["pages"][0]["name"], "Home");
    assert!(error(&tools, "design_create", json!({})).contains("already exists"));

    let frame = add(&tools, json!({"kind": "frame", "name": "Card", "w": 320, "h": 200, "fill": "#FFFFFF", "corner_radius": 12}));
    let title =
        add(&tools, json!({"kind": "text", "parent": frame, "text": "Hello", "x": 24, "y": 20, "font_size": 28, "font_weight": 700, "fill": "#112233"}));
    let sky = json!({"type": "linear", "angle": 45, "stops": [{"at": 0, "color": "#1E90FF"}, {"at": 1, "color": "#FFFFFF"}]});
    let dot = add(&tools, json!({"kind": "ellipse", "parent": frame, "x": 200, "y": 80, "w": 80, "h": 80, "fill": sky}));
    assert_eq!(inspect(&tools, dot)["fill"]["type"], "linear");

    let before = std::fs::read(&path).unwrap();
    let changed = call(&tools, "design_update", json!({"ids": [title], "text": "Goodbye", "x": 30, "opacity": 0.5}));
    assert_eq!(changed["layers"][0]["text"], "Goodbye");
    assert_eq!(changed["layers"][0]["x"], 30);
    assert_ne!(std::fs::read(&path).unwrap(), before);
    call(&tools, "design_undo", json!({"expect_revision": changed["revision"]}));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(inspect(&tools, title)["text"], "Hello");

    // Another instance knows everything from the file alone.
    let tools = desk.tools();
    let seen = call(&tools, "design_read", json!({"page": "Home"}));
    let names: Vec<&str> = seen["layers"].as_array().unwrap().iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(names, ["frame", "text", "ellipse"]);
    assert_eq!(seen["layers"][1]["depth"], 2);
    assert_eq!(seen["layers"][1]["parent"], frame);

    let out = call(&tools, "design_export", json!({"to": "out/card.png", "scale": 2}));
    let png = std::fs::read(desk.root().join("out/card.png")).unwrap();
    assert_eq!(out["bytes"], png.len());
    let doc = file::load(&path).unwrap().doc;
    assert_eq!(png, export::export_png(&doc, doc.pages[0], 2.));
    let picture = export::render_export(&doc, doc.pages[0], 2.).unwrap();
    assert_eq!((picture.width(), picture.height()), (640, 400));
    assert!(error(&tools, "design_export", json!({"to": "out/card.png"})).contains("overwrite"));
    call(&tools, "design_export", json!({"to": "out/card.png", "overwrite": true}));
}

#[test]
fn every_kind_of_layer_and_export() {
    let desk = Desk::new("kinds");
    let tools = desk.tools();
    call(&tools, "design_create", json!({}));
    let kinds = [
        json!({"kind": "rectangle", "corner_radius": [1, 2, 3, 4], "stroke": "#000", "stroke_width": 2, "stroke_align": "outside"}),
        json!({"kind": "ellipse", "shadow": {"y": 4, "blur": 8, "color": "#00000040"}, "blur": 2}),
        json!({"kind": "line", "w": 50, "rotation": 30}),
        json!({"kind": "polygon", "points": 6}),
        json!({"kind": "star", "points": 7, "inner_ratio": 0.5}),
        json!({"kind": "text", "text": "Two\nlines", "line_height": "150%", "text_align": "center", "w": 120, "letter_spacing": 1, "italic": true}),
        json!({"kind": "path", "d": "M10 10 L60 10 L35 50 Z", "fill": "#FF0000"}),
        json!({"kind": "svg", "svg": "<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24'><circle cx='12' cy='12' r='10'/></svg>", "x": 5, "y": 6}),
        json!({"kind": "frame", "clip": false, "constraints": {"horizontal": "stretch"}}),
    ];
    for args in kinds {
        let id = add(&tools, args.clone());
        let seen = inspect(&tools, id);
        for key in [
            "corner_radius",
            "points",
            "inner_ratio",
            "text",
            "line_height",
            "text_align",
            "letter_spacing",
            "italic",
            "stroke_width",
            "stroke_align",
            "blur",
            "clip",
            "rotation",
            "w",
            "x",
        ] {
            if let Some(wanted) = args.get(key) {
                assert_eq!(&seen[key], wanted, "{key} of {args}");
            }
        }
    }
    let flat = add(&tools, json!({"kind": "text", "text": "Flat", "line_height": 0}));
    call(&tools, "design_export", json!({"ids": [flat], "preview": true}));
    let path = &call(&tools, "design_read", json!({"kind": "path"}))["layers"][0];
    assert_eq!((&path["x"], &path["y"], &path["w"], &path["h"]), (&json!(10), &json!(10), &json!(50), &json!(40)));
    assert_eq!(inspect(&tools, path["id"].as_u64().unwrap())["d"], "M10 10 L60 10 L35 50 Z");

    call(&tools, "design_export", json!({"to": "all.png"}));
    let picture = json!({"kind": "image", "source": "all.png", "x": 300, "y": 0, "w": 40});
    let image = add(&tools, picture);
    assert_eq!(inspect(&tools, image)["name"], "all");
    assert_eq!(inspect(&tools, image)["fill"]["type"], "image");
    for (name, start) in [("a.svg", &b"<svg"[..]), ("a.jpg", b"\xFF\xD8"), ("a.pdf", b"%PDF")] {
        call(&tools, "design_export", json!({"to": name}));
        assert!(std::fs::read(desk.root().join(name)).unwrap().starts_with(start), "{name}");
    }
    let ids: Vec<Value> = call(&tools, "design_read", json!({"depth": 1}))["layers"].as_array().unwrap().iter().map(|l| l["id"].clone()).collect();
    for format in ["svg", "css", "tailwind", "react"] {
        let text = call(&tools, "design_export", json!({"format": format, "ids": ids[..2]}));
        assert!(text["text"].as_str().unwrap().len() > 20, "{format}");
    }
    let seen = reply(&tools, "design_export", json!({"ids": ids[..3], "preview": true, "scale": 8})).unwrap();
    assert!(seen.image.unwrap().starts_with(b"\x89PNG"));
    call(&tools, "design_export", json!({"ids": ids, "to": "layers.pdf"}));
}

#[test]
fn layers_can_be_arranged() {
    let desk = Desk::new("arrange");
    let tools = desk.tools();
    call(&tools, "design_create", json!({}));
    let [a, b, c] = [0, 50, 200].map(|x| add(&tools, json!({"kind": "rectangle", "x": x, "y": x, "w": 40, "h": 40})));
    let arrange = |args: Value| call(&tools, "design_arrange", args);
    let xs = |ids: &[u64]| ids.iter().map(|id| inspect(&tools, *id)["on_page"]["x"].as_f64().unwrap()).collect::<Vec<_>>();
    arrange(json!({"action": "distribute", "ids": [a, b, c], "axis": "horizontal"}));
    assert_eq!(xs(&[a, b, c]), [0., 100., 200.]);
    arrange(json!({"action": "align", "ids": [a, b, c], "edge": "top"}));
    assert_eq!(inspect(&tools, c)["y"], 0);
    let frame = arrange(json!({"action": "frame", "ids": [a, b, c]}))["ids"][0].as_u64().unwrap();
    let args = json!({"action": "auto_layout", "ids": [frame], "direction": "horizontal", "gap": 8, "padding": [1, 2, 3, 4], "width": "hug", "height": "hug", "align": "center"});
    arrange(args);
    let seen = inspect(&tools, frame);
    assert_eq!((&seen["w"], &seen["h"]), (&json!(3 * 40 + 2 * 8 + 6), &json!(44)));
    assert_eq!(seen["auto_layout"]["padding"], json!([1, 2, 3, 4]));
    assert_eq!(seen["sizing"], json!({"width": "hug", "height": "hug"}));
    arrange(json!({"action": "sizing", "ids": [frame], "width": "fixed"}));
    call(&tools, "design_update", json!({"ids": [frame], "w": 400}));
    arrange(json!({"action": "sizing", "ids": [b], "width": "fill"}));
    assert_eq!(inspect(&tools, b)["w"], 400 - 80 - 16 - 6);
    assert!(error(&tools, "design_arrange", json!({"action": "sizing", "ids": [frame], "width": "fill"})).contains("auto layout"));

    // A fixed frame keeps its size from the start, also with more in it than fits.
    let small = add(&tools, json!({"kind": "frame", "w": 260, "h": 300}));
    add(&tools, json!({"kind": "rectangle", "parent": small, "w": 386, "h": 20}));
    arrange(json!({"action": "auto_layout", "ids": [small], "direction": "vertical", "padding": 16, "width": "fixed", "height": "fixed"}));
    assert_eq!((&inspect(&tools, small)["w"], &inspect(&tools, small)["h"]), (&json!(260), &json!(300)));

    let copy = arrange(json!({"action": "duplicate", "ids": [frame], "dy": 100}))["ids"][0].as_u64().unwrap();
    assert_eq!(inspect(&tools, copy)["children"].as_array().unwrap().len(), 3);
    arrange(json!({"action": "order", "ids": [copy], "to": "back"}));
    assert_eq!(call(&tools, "design_read", json!({"depth": 1}))["layers"][0]["id"], copy);
    let page = call(&tools, "design_pages", json!({"action": "list"}))["pages"][0]["id"].clone();
    arrange(json!({"action": "move", "ids": [a], "parent": page}));
    let group = arrange(json!({"action": "group", "ids": [a, copy]}))["ids"][0].clone();
    assert_eq!(arrange(json!({"action": "ungroup", "ids": [group]}))["ids"].as_array().unwrap().len(), 2);
    arrange(json!({"action": "delete", "ids": [copy]}));
    assert!(error(&tools, "design_inspect", json!({"ids": [copy]})).contains("does not exist"));
}

#[test]
fn styles_components_and_pages() {
    let desk = Desk::new("shared");
    let tools = desk.tools();
    call(&tools, "design_create", json!({}));
    let a = add(&tools, json!({"kind": "rectangle", "fill": "#FF0000"}));
    let b = add(&tools, json!({"kind": "rectangle", "x": 200}));
    let style = call(&tools, "design_style", json!({"action": "create", "name": "Brand", "property": "fill", "id": a}))["style"].clone();
    call(&tools, "design_style", json!({"action": "apply", "style": "Brand", "ids": [b]}));
    assert_eq!(inspect(&tools, b)["fill"], "#FF0000");
    let listed = call(&tools, "design_style", json!({"action": "list"}));
    assert_eq!(listed["styles"], json!([{"style": style, "name": "Brand", "property": "fill"}]));

    let component = call(&tools, "design_component", json!({"action": "create", "id": a, "name": "Button"}))["ids"][0].clone();
    let made = call(&tools, "design_component", json!({"action": "instance", "component": component, "x": 10, "y": 300}));
    assert_eq!((&made["layers"][0]["kind"], &made["layers"][0]["y"]), (&json!("instance"), &json!(300)));
    assert_eq!(made["layers"][0]["component"], component);
    call(&tools, "design_component", json!({"action": "detach", "ids": made["ids"]}));
    assert_ne!(inspect(&tools, made["ids"][0].as_u64().unwrap())["kind"], "instance");

    call(&tools, "design_pages", json!({"action": "add", "name": "Two", "background": "#000000"}));
    call(&tools, "design_pages", json!({"action": "move", "page": "Two", "index": 0}));
    call(&tools, "design_pages", json!({"action": "rename", "page": "Two", "name": "First"}));
    let pages = call(&tools, "design_pages", json!({"action": "list"}))["pages"].clone();
    assert_eq!((&pages[0]["name"], &pages[0]["background"], pages.as_array().unwrap().len()), (&json!("First"), &json!("#000000"), 2));
    assert!(error(&tools, "design_export", json!({"page": "First", "preview": true})).contains("no visible layers"));
    let left = call(&tools, "design_pages", json!({"action": "remove", "page": "First"}));
    assert_eq!(left["pages"].as_array().unwrap().len(), 1);
    let only = left["pages"][0]["id"].clone();
    error(&tools, "design_pages", json!({"action": "remove", "page": only}));
}

#[test]
fn a_batch_is_one_change_or_none() {
    let desk = Desk::new("batch");
    let tools = desk.tools();
    call(&tools, "design_create", json!({}));
    let path = desk.root().join(FILE);
    let empty = std::fs::read(&path).unwrap();
    let mut steps = vec![
        json!({"op": "add", "kind": "frame", "as": "card", "w": 300, "h": 200}),
        json!({"op": "add", "kind": "text", "text": "One", "parent": "$card"}),
        json!({"op": "add", "kind": "text", "text": "Two", "parent": "$1", "as": "two"}),
        json!({"op": "arrange", "action": "auto_layout", "ids": ["$card"], "direction": "vertical", "gap": 4}),
        json!({"op": "update", "ids": ["$2", "$two"], "font_size": 20}),
        json!({"op": "style", "action": "create", "name": "Body", "property": "text", "id": "$two", "as": "body"}),
        json!({"op": "style", "action": "apply", "style": "$body", "ids": ["$2"]}),
    ];
    let done = call(&tools, "design_batch", json!({"steps": steps}));
    assert_eq!(done["results"].as_array().unwrap().len(), 7);
    assert_eq!(done["results"][0]["as"], "card");
    assert_eq!(done["layers"].as_array().unwrap().len(), 3);
    let after = std::fs::read(&path).unwrap();
    call(&tools, "design_undo", json!({}));
    assert_eq!(std::fs::read(&path).unwrap(), empty);
    assert!(error(&tools, "design_undo", json!({})).contains("no change"));

    call(&tools, "design_batch", json!({"steps": steps}));
    assert_eq!(std::fs::read(&path).unwrap(), after);
    steps.push(json!({"op": "update", "ids": ["$card"], "fill": "blue"}));
    let e = error(&tools, "design_batch", json!({"steps": steps}));
    assert!(e.contains("Step 8") && e.contains("\"fill\"") && e.contains("blue"), "{e}");
    assert_eq!(std::fs::read(&path).unwrap(), after);
    for (step, part) in [
        (json!({"op": "update", "ids": ["$later"], "x": 1}), "$later"),
        (json!({"op": "add", "kind": "frame", "as": "12"}), "\"12\""),
        (json!({"op": "update", "ids": [1], "colour": "#000"}), "\"colour\""),
        (json!({"op": "style", "action": "list"}), "\"action\""),
    ] {
        let e = error(&tools, "design_batch", json!({"steps": [step]}));
        assert!(e.contains(part) && e.contains("Step 1"), "{e}");
    }
}

#[test]
fn changes_by_others_are_noticed() {
    let desk = Desk::new("stale");
    let tools = desk.tools();
    let first = call(&tools, "design_create", json!({}))["revision"].clone();
    let id = add(&tools, json!({"kind": "rectangle"}));
    let e = error(&tools, "design_update", json!({"ids": [id], "x": 5, "expect_revision": first}));
    assert!(e.contains("Read it again"), "{e}");
    let same = call(&tools, "design_update", json!({"ids": [id], "opacity": 1}));
    assert_eq!(same["changed"], false);

    let path = desk.root().join(FILE);
    let mut e = Editor::open(file::load(&path).unwrap().doc);
    let page = e.page();
    e.rename(page, "Mine").unwrap();
    file::save_over(&path, &file::encode(&e.doc).unwrap()).unwrap();
    assert!(error(&tools, "design_undo", json!({})).contains("something else"));
    assert_eq!(call(&tools, "design_read", json!({}))["pages"][0]["name"], "Mine");
}

#[test]
fn wrong_arguments_are_explained() {
    let desk = Desk::new("wrong");
    let tools = desk.tools();
    call(&tools, "design_create", json!({}));
    let id = add(&tools, json!({"kind": "rectangle"}));
    let page = call(&tools, "design_pages", json!({"action": "list"}))["pages"][0]["id"].clone();
    let path = desk.root().join(FILE);
    let before = std::fs::read(&path).unwrap();
    for (tool, args, part) in [
        ("design_update", json!({"ids": [id], "opacity": 2}), "\"opacity\" must be from 0 to 1"),
        ("design_update", json!({"ids": [id]}), "at least one property"),
        ("design_update", json!({"ids": [id], "text": "x"}), "\"text\" does not fit"),
        ("design_update", json!({"ids": [page], "x": 1}), "is a page"),
        ("design_update", json!({"ids": [999], "x": 1}), "999 does not exist"),
        ("design_add", json!({"kind": "rectangle", "points": 4}), "\"points\" has no meaning with kind"),
        ("design_add", json!({"kind": "text"}), "\"text\" is missing"),
        ("design_add", json!({"kind": "rectangle", "parent": id}), ""),
        ("design_add", json!({"kind": "path", "d": "M0 0 L"}), "expected a number"),
        ("design_add", json!({"kind": "image", "source": "../x.png"}), "\"..\""),
        ("design_add", json!({"kind": "image", "source": "x.bmp"}), "must end in"),
        ("design_add", json!({"kind": "svg"}), "\"source\""),
        ("design_arrange", json!({"action": "align", "ids": [id], "edge": "left", "gap": 3}), "\"gap\" has no meaning"),
        ("design_arrange", json!({"action": "align", "ids": [id]}), "\"edge\" is missing"),
        ("design_export", json!({"to": "a.gif"}), "must end in"),
        ("design_export", json!({"format": "png"}), "\"to\""),
        ("design_export", json!({"to": "../a.png"}), "\"..\""),
        ("design_read", json!({"file": "/etc/passwd"}), "must end in"),
        ("design_read", json!({"file": "/etc/x.vouydesign"}), "outside"),
        ("design_read", json!({"file": "none.vouydesign"}), "design_create"),
    ] {
        let e = error(&tools, tool, args.clone());
        assert!(e.contains(part), "{tool} {args}: {e}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    call(&tools, "design_update", json!({"ids": [id], "w": 100000, "h": 100000}));
    let e = error(&tools, "design_export", json!({"to": "a.png"}));
    assert!(e.contains("too large"), "{e}");
    assert!(reply(&tools, "design_export", json!({"preview": true})).unwrap().image.is_some());
}

#[test]
fn an_operation_is_one_undo_step_in_the_editor() {
    let desk = Desk::new("editor");
    let space = Workspace::new(vec![desk.root()]).unwrap();
    let mut e = Editor::blank("t");
    let start = e.doc.to_json().unwrap();
    let op = Operation::parse("add", &json!({"kind": "text", "text": "Hi", "x": 5, "rotation": 10, "fill": "#F00", "name": "Label"}), &space).unwrap();
    let made = apply(&mut e, &op).unwrap();
    assert_eq!(e.node(made.ids[0]).unwrap().name, "Label");
    e.undo().unwrap();
    assert!(!e.can_undo());
    assert_eq!(e.page_node().children.len(), 0);
    assert_eq!(e.doc.to_json().unwrap().len(), start.len());
    e.redo().unwrap();
    assert_eq!(e.node(made.ids[0]).unwrap().name, "Label");
}

#[test]
fn a_figma_file_becomes_a_design_file() {
    let desk = Desk::new("figma");
    let tools = desk.tools();
    let bytes = vds_fig::testkit::sample_fig(vds_fig::container::Compression::Deflate, true);
    std::fs::write(desk.root().join("a.fig"), &bytes).unwrap();
    let made = call(&tools, "design_import", json!({"source": "a.fig"}));
    assert_eq!(made["name"], "card");
    assert!(made["notes"].as_array().unwrap().iter().any(|n| n == "1 FigJam item became a plain layer."), "{made}");
    let read = call(&tools, "design_read", json!({"expect_revision": made["revision"]}));
    assert!(read["total"].as_u64().unwrap() > 3);
    assert!(error(&tools, "design_import", json!({"source": "a.fig"})).contains("already exists"));
    for (source, says) in [("b.fig", "does not exist"), ("card.vouydesign", "must end in"), ("../a.fig", "\"..\"")] {
        assert!(error(&tools, "design_import", json!({"file": "new.vouydesign", "source": source})).contains(says), "{source}");
    }
    std::fs::write(desk.root().join("bad.json"), "{}").unwrap();
    assert!(error(&tools, "design_import", json!({"file": "new.vouydesign", "source": "bad.json"})).contains("not a Figma file"));
    assert!(!desk.root().join("new.vouydesign").exists());
    assert_eq!(std::fs::read(desk.root().join("a.fig")).unwrap(), bytes);
}

#[test]
fn a_web_page_becomes_a_design_file() {
    let desk = Desk::new("html");
    let tools = desk.tools();
    let page = "<title>T</title><link rel=stylesheet href=a.css><h1>Hello</h1><p class=wide>Only wide</p><script></script>";
    std::fs::write(desk.root().join("a.html"), page).unwrap();
    std::fs::write(desk.root().join("a.css"), "h1{color:#ff0000} @media (max-width:600px){.wide{display:none}}").unwrap();
    let made = call(&tools, "design_import", json!({"file": "a.vouydesign", "source": "a.html"}));
    assert_eq!(made["name"], "a");
    assert!(made["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("script")), "{made}");
    let seen = |file: &str| call(&tools, "design_read", json!({"file": file})).to_string();
    let first = seen("a.vouydesign");
    assert!(first.contains("Hello") && first.contains("Only wide"), "{first}");
    let doc = vouy_design_core::file::load(&desk.root().join("a.vouydesign")).unwrap().doc;
    let hello = doc.nodes.values().find_map(|n| n.kind.any_text().filter(|t| t.content == "Hello")).unwrap();
    assert!(
        matches!(hello.style.fills[0].kind, vouy_design_core::doc::PaintKind::Solid(c) if (c.r, c.g) == (1., 0.)),
        "the style sheet beside the page is read"
    );
    call(&tools, "design_import", json!({"file": "phone.vouydesign", "source": "a.html", "width": 390}));
    assert!(!seen("phone.vouydesign").contains("Only wide"));
    assert!(error(&tools, "design_import", json!({"file": "a.vouydesign", "source": "a.html"})).contains("already exists"));
    for (source, says) in [("b.html", "does not exist"), ("../a.html", "\"..\""), ("a.css", "must end in")] {
        assert!(error(&tools, "design_import", json!({"file": "new.vouydesign", "source": source})).contains(says), "{source}");
    }
    assert!(!desk.root().join("new.vouydesign").exists());
    assert_eq!(std::fs::read_to_string(desk.root().join("a.html")).unwrap(), page);
}

#[test]
fn layers_copied_in_figma_become_a_file_or_part_of_one() {
    use base64::Engine;
    let desk = Desk::new("copied");
    let tools = desk.tools();
    let fig = vds_fig::testkit::sample_fig(vds_fig::container::Compression::Deflate, true);
    let data = base64::engine::general_purpose::STANDARD.encode(fig);
    let html = format!("<meta charset='utf-8'><div><span data-buffer=\"<!--(figma){data}(/figma)-->\"></span></div>");
    let made = call(&tools, "design_import", json!({"clipboard_html": html}));
    assert_eq!(made["name"], "card");
    assert!(made["notes"].as_array().unwrap().iter().any(|n| n == "1 FigJam item became a plain layer."), "{made}");
    assert!(error(&tools, "design_import", json!({"clipboard_html": html})).contains("already exists"));

    std::fs::write(desk.root().join("a.HTML"), &html).unwrap();
    let from_file = call(&tools, "design_import", json!({"file": "two.vouydesign", "source": "a.HTML"}));
    assert_eq!(from_file["pages"].as_array().unwrap().len(), made["pages"].as_array().unwrap().len());

    call(&tools, "design_create", json!({"file": "mine.vouydesign", "page": "Start"}));
    let before = std::fs::read(desk.root().join("mine.vouydesign")).unwrap();
    let added = call(&tools, "design_import", json!({"file": "mine.vouydesign", "source": "a.HTML", "page": "Start"}));
    assert!(!added["ids"].as_array().unwrap().is_empty(), "{added}");
    let read = call(&tools, "design_read", json!({"file": "mine.vouydesign", "page": "Start"}));
    assert!(read["total"].as_u64().unwrap() > 0);
    call(&tools, "design_undo", json!({"file": "mine.vouydesign"}));
    assert_eq!(std::fs::read(desk.root().join("mine.vouydesign")).unwrap(), before, "one step takes all of it back");

    let nested = r#"{"name": "x", "document": {"id": "0:0", "type": "DOCUMENT", "children": [{"id": "0:1", "type": "CANVAS", "name": "Home", "children": [
        {"id": "1:1", "type": "FRAME", "name": "Card", "size": {"x": 90, "y": 40}, "children": [
            {"id": "1:2", "type": "TEXT", "name": "T", "size": {"x": 60, "y": 20}, "characters": "Hello", "style": {"fontFamily": "No Such Font", "fontSize": 12}}]}]}]}}"#;
    let nested = format!("<span data-buffer='(figma){}(/figma)'></span>", base64::engine::general_purpose::STANDARD.encode(nested));
    let added = call(&tools, "design_import", json!({"file": "mine.vouydesign", "clipboard_html": nested, "page": "Start"}));
    assert!(added["warnings"].to_string().contains("No Such Font"), "{added}");
    call(&tools, "design_undo", json!({"file": "mine.vouydesign"}));

    std::fs::write(desk.root().join("plain.html"), "<b>hello</b>").unwrap();
    for (args, says) in [
        (json!({"source": "plain.html"}), "nothing on that page"),
        (json!({"clipboard_html": "<b>hello</b>", "page": "Start"}), "no layers copied in Figma"),
        (json!({"source": "../a.html"}), "\"..\""),
        (json!({"source": "none.html"}), "does not exist"),
        (json!({}), "either source or clipboard_html"),
        (json!({"source": "a.HTML", "clipboard_html": html}), "either source or clipboard_html"),
        (json!({"source": "a.fig", "page": "Start"}), "only for layers copied"),
        (json!({"source": "a.HTML", "page": "Nope"}), "Nope"),
    ] {
        let mut args = args;
        args["file"] = json!(if args["page"].is_null() { "new.vouydesign" } else { "mine.vouydesign" });
        let answer = error(&tools, "design_import", args);
        assert!(answer.contains(says), "{answer} for {says}");
    }
    assert!(!desk.root().join("new.vouydesign").exists());
    assert_eq!(std::fs::read(desk.root().join("mine.vouydesign")).unwrap(), before);
}
