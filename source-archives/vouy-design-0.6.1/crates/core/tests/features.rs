//! Glass, variables, components, prototypes, search, guides and export settings through the tools.

mod common;

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::tools::Tools;

const FILE: &str = "app.vouydesign";

struct Session {
    desk: Desk,
    tools: Tools,
}

impl Session {
    fn new(name: &str) -> Self {
        let desk = Desk::new(name);
        let s = Self { tools: desk.tools(), desk };
        s.fine("create", json!({}));
        s
    }

    fn run(&self, tool: &str, mut args: Value) -> Result<Value, String> {
        args["file"] = json!(FILE);
        let name = format!("design_{tool}");
        self.tools.call(&name, &args).unwrap_or_else(|| panic!("no tool {name}")).map(|r| r.data).map_err(|e| e.to_string())
    }

    fn fine(&self, tool: &str, args: Value) -> Value {
        self.run(tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
    }

    /// The call fails with a sentence that has `part` in it, and the file stays as it was.
    fn refused(&self, tool: &str, args: Value, part: &str) {
        let before = self.bytes();
        let e = self.run(tool, args.clone()).expect_err(&format!("{tool} {args} worked"));
        assert!(e.contains(part), "{tool} {args}: {e}");
        assert_eq!(self.bytes(), before);
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.desk.root().join(FILE)).unwrap()
    }

    fn add(&self, args: Value) -> u64 {
        self.fine("add", args)["ids"][0].as_u64().unwrap()
    }

    fn inspect(&self, id: u64) -> Value {
        self.fine("inspect", json!({"ids": [id]}))["layers"][0].clone()
    }
}

#[test]
fn glass_and_blurs() {
    let s = Session::new("glass");
    let id = s.add(json!({"kind": "rectangle", "w": 200, "h": 80, "fill": "#FFFFFF20", "glass": "Frosted", "shadow": {"color": "#00000040", "blur": 8}}));
    let frosted = s.inspect(id)["glass"].clone();
    assert!(frosted["frost"].as_f64().unwrap() > 0., "{frosted}");
    s.fine("update", json!({"ids": [id], "glass": {"depth": 33}}));
    let mut wanted = frosted.clone();
    wanted["depth"] = json!(33);
    assert_eq!(s.inspect(id)["glass"], wanted, "other values stay");
    s.fine("update", json!({"ids": [id], "glass": wanted}));
    assert_eq!(s.inspect(id)["glass"], wanted, "what is shown can be sent back");
    assert_eq!(s.inspect(id)["shadow"][0]["blur"], 8);
    s.fine("update", json!({"ids": [id], "glass": "none", "blur": {"radius": 20}, "background_blur": 12}));
    let now = s.inspect(id);
    assert_eq!(now.get("glass"), None);
    assert_eq!((&now["blur"], &now["background_blur"]), (&json!({"radius": 20, "start_radius": 0, "from": [0.5, 0], "to": [0.5, 1]}), &json!(12)));
    s.fine("update", json!({"ids": [id], "blur": now["blur"]}));
    assert_eq!(s.inspect(id)["blur"], now["blur"]);
    s.fine("update", json!({"ids": [id], "blur": 0, "background_blur": 0}));
    let now = s.inspect(id);
    assert!(now.get("blur").is_none() && now.get("background_blur").is_none());

    s.refused("update", json!({"ids": [id], "glass": "Milky"}), "Frosted");
    s.refused("update", json!({"ids": [id], "glass": {"frost": -1}}), "glass.frost");
    s.refused("update", json!({"ids": [id], "glass": {"shine": 1}}), "not a known field");
    s.refused("update", json!({"ids": [id], "blur": {"start_radius": 4}}), "blur.radius");
}

#[test]
fn variables_and_modes() {
    let s = Session::new("variables");
    let steps = json!([
        {"op": "variables", "action": "add_collection", "name": "Theme", "modes": ["Light", "Dark"], "as": "theme"},
        {"op": "variables", "action": "add", "collection": "$theme", "name": "brand/paper", "type": "color",
            "values": [{"mode": "Light", "value": "#FFFFFF"}, {"mode": "Dark", "value": "#101010"}], "as": "paper"},
        {"op": "variables", "action": "add", "collection": "$theme", "name": "card", "type": "color", "value": {"alias": "$paper"}, "as": "card"},
        {"op": "variables", "action": "add", "collection": "Theme", "name": "round", "type": "number", "value": 12},
        {"op": "add", "kind": "frame", "as": "f", "w": 100, "h": 100},
        {"op": "variables", "action": "bind", "ids": ["$f"], "property": "fill", "variable": "$paper"},
        {"op": "variables", "action": "bind", "ids": ["$f"], "property": "corner_radius", "variable": "round"},
        {"op": "variables", "action": "use_mode", "ids": ["$f"], "collection": "Theme", "mode": "Dark"}
    ]);
    let done = s.fine("batch", json!({"steps": steps}));
    let id = done["results"][4]["ids"][0].as_u64().unwrap();
    assert!(done["results"][0]["collection"].is_string() && done["results"][1]["variable"].is_string(), "{done}");
    let now = s.inspect(id);
    assert_eq!((&now["fill"], &now["corner_radius"]), (&json!("#101010"), &json!(12)));
    assert_eq!(now["variables"]["fill"], "brand/paper");

    s.fine("variables", json!({"action": "set", "variable": "brand/paper", "mode": "Dark", "value": "#222222"}));
    assert_eq!(s.inspect(id)["fill"], "#222222");
    s.fine("variables", json!({"action": "use_mode", "ids": [id], "collection": "Theme"}));
    assert_eq!(s.inspect(id)["fill"], "#FFFFFF");
    let list = s.fine("variables", json!({"action": "list", "collection": "Theme"}));
    let theme = &list["collections"][0];
    assert_eq!((&theme["modes"][1]["name"], theme["variables"].as_array().unwrap().len()), (&json!("Dark"), 3));
    assert_eq!(theme["variables"][1]["values"][0]["value"]["name"], "brand/paper");

    let css = s.fine("export", json!({"format": "variables_css"}))["text"].as_str().unwrap().to_string();
    assert!(css.contains("--brand-paper: #FFF;"), "{css}");
    serde_json::from_str::<Value>(s.fine("export", json!({"format": "variables_json"}))["text"].as_str().unwrap()).unwrap();
    assert!(s.fine("export", json!({"ids": [id], "format": "css"}))["text"].as_str().unwrap().contains("var(--brand-paper)"));

    s.refused("export", json!({"format": "variables_css", "to": "x.css"}), "no meaning");
    s.refused("variables", json!({"action": "set", "variable": "round", "value": "big"}), "cannot have the value");
    s.refused("variables", json!({"action": "set", "variable": "nope", "value": 1}), "no variable");
    s.refused("variables", json!({"action": "set", "variable": "brand/paper", "value": {"alias": "card"}}), "");
    s.refused("variables", json!({"action": "bind", "ids": [id], "property": "gap", "variable": "round"}), "do not have this property");
    s.refused("variables", json!({"action": "delete", "variable": "round", "collection": "Theme"}), "Give a");
    s.refused("variables", json!({"action": "delete", "mode": "Dark"}), "Give a");
    s.fine("variables", json!({"action": "delete", "collection": "Theme", "mode": "Dark"}));
    s.fine("variables", json!({"action": "unbind", "ids": [id], "property": "fill"}));
    s.fine("variables", json!({"action": "rename", "collection": "Theme", "name": "Look"}));
    s.fine("variables", json!({"action": "delete", "collection": "Look"}));
    assert_eq!(s.inspect(id)["corner_radius"], 12, "layers keep what they show");
}

#[test]
fn components_with_variants_and_properties() {
    let s = Session::new("components");
    let steps = json!([
        {"op": "add", "kind": "frame", "as": "a", "w": 120, "h": 40, "name": "Button"},
        {"op": "add", "kind": "text", "as": "label", "parent": "$a", "text": "Buy"},
        {"op": "component", "action": "create", "id": "$a", "as": "main"},
        {"op": "component", "action": "add_property", "id": "$label", "field": "text", "property": "Label"},
        {"op": "component", "action": "add_property", "id": "$label", "field": "visible", "property": "Show label"},
        {"op": "component", "action": "add_variant", "id": "$main", "as": "second"}
    ]);
    let done = s.fine("batch", json!({"steps": steps}));
    assert_eq!(done["results"][3]["property"], "Label");
    let list = s.fine("component", json!({"action": "list"}));
    let set = &list["components"][0];
    let property = set["properties"].as_array().unwrap().iter().find(|p| p["type"] == "variant").unwrap()["property"].clone();
    let second = done["results"][5]["ids"][0].as_u64().unwrap();
    s.fine("component", json!({"action": "set_variant", "id": second, "property": property, "value": "Hover"}));

    let id = s.fine("component", json!({"action": "instance", "component": set["id"], "x": 0, "y": 200}))["ids"][0].as_u64().unwrap();
    s.fine("component", json!({"action": "set_property", "ids": [id], "property": "Label", "value": "Sell"}));
    s.fine("component", json!({"action": "set_property", "ids": [id], "property": "Show label", "value": false}));
    s.fine("component", json!({"action": "set_property", "ids": [id], "property": property, "value": "Hover"}));
    let shown = s.fine("component", json!({"action": "list", "id": id}));
    let value = |name: &Value| shown["properties"].as_array().unwrap().iter().find(|p| p["property"] == *name).unwrap()["value"].clone();
    assert_eq!((value(&json!("Label")), value(&json!("Show label")), value(&property)), (json!("Sell"), json!(false), json!("Hover")));
    assert_eq!(shown["component"], second);
    assert!(s.inspect(id)["properties"].is_array());

    s.refused("component", json!({"action": "set_property", "ids": [id], "property": "Label", "value": true}), "takes a text");
    s.refused("component", json!({"action": "set_property", "ids": [id], "property": property, "value": "Gone"}), "one of");
    s.refused("component", json!({"action": "set_property", "ids": [id], "property": "Size", "value": "L"}), "Label");
    s.refused("component", json!({"action": "combine", "ids": [id]}), "");
    s.refused("component", json!({"action": "list", "component": id}), "no meaning");
    s.fine("component", json!({"action": "reset", "ids": [id], "property": "Label"}));
    s.fine("component", json!({"action": "describe", "id": set["id"], "description": "Main action", "link": "https://example.com"}));
    s.fine("component", json!({"action": "describe", "id": set["id"], "link": "https://example.com/b"}));
    let after = s.fine("component", json!({"action": "list"}));
    assert_eq!((&after["components"][0]["description"], &after["components"][0]["instances"]), (&json!("Main action"), &json!(1)));
    s.fine("component", json!({"action": "detach", "ids": [id]}));
    assert_eq!(s.inspect(id)["kind"], "frame");
}

#[test]
fn prototype_links() {
    let s = Session::new("prototype");
    let steps = json!([
        {"op": "add", "kind": "frame", "as": "home", "w": 390, "h": 800},
        {"op": "add", "kind": "frame", "as": "detail", "w": 390, "h": 800, "x": 500},
        {"op": "add", "kind": "rectangle", "as": "button", "parent": "$home", "w": 100, "h": 40},
        {"op": "prototype", "action": "add", "id": "$button", "do": "go_to", "to": "$detail", "transition": "push", "direction": "right", "easing": "bouncy"},
        {"op": "prototype", "action": "add", "id": "$detail", "do": "back", "trigger": "after_delay", "delay": 1500},
        {"op": "prototype", "action": "add", "id": "$button", "do": "open_url", "trigger": "key", "key": "Ctrl+K", "url": "https://example.com"},
        {"op": "prototype", "action": "scroll", "ids": ["$home"], "overflow": "vertical"},
        {"op": "prototype", "action": "stay", "ids": ["$button"], "position": "fixed"},
        {"op": "prototype", "action": "add_flow", "id": "$home", "name": "Shop"},
        {"op": "prototype", "action": "device", "device": "iPhone 15"}
    ]);
    let done = s.fine("batch", json!({"steps": steps}));
    let id = |i: usize| done["results"][i]["ids"][0].as_u64().unwrap();
    let (home, detail, button) = (id(0), id(1), id(2));
    assert_eq!(done["results"][5]["index"], 1);
    let list = s.fine("prototype", json!({"action": "list"}));
    assert_eq!((&list["device"], &list["flows"][0]["name"]), (&json!("iPhone 15"), &json!("Shop")));
    let now = s.inspect(button);
    let first =
        json!({"index": 0, "do": "go_to", "to": detail, "trigger": "click", "transition": "push", "direction": "right", "easing": "bouncy", "duration": 300});
    assert_eq!(now["interactions"][0], first);
    assert_eq!((&now["interactions"][1]["url"], &now["scroll_position"]), (&json!("https://example.com"), &json!("fixed")));
    assert_eq!(s.inspect(home)["overflow"], "vertical");
    assert_eq!(s.inspect(detail)["interactions"][0]["delay"], 1500);

    let set = |more: Value| {
        let mut args = json!({"action": "set", "id": button, "index": 0});
        more.as_object().unwrap().iter().for_each(|(k, v)| args[k] = v.clone());
        args
    };
    s.fine("prototype", set(json!({"do": "open_overlay", "to": detail, "overlay_at": "bottom", "close_on_click_outside": true, "background": "#00000080"})));
    assert_eq!(s.inspect(button)["interactions"][0]["overlay_at"], "bottom");
    s.refused("prototype", set(json!({"do": "go_to"})), "\"to\" is missing");
    s.refused("prototype", set(json!({"do": "back", "to": detail})), "only with");
    s.refused("prototype", set(json!({"do": "open_url", "url": "file:///etc/passwd"})), "");
    s.refused("prototype", set(json!({"do": "open_url", "url": "javascript:alert(1)"})), "");
    s.refused("prototype", set(json!({"do": "go_to", "to": detail, "delay": 5})), "only with");
    s.refused("prototype", set(json!({"do": "go_to", "to": detail, "transition": "instant", "duration": 5})), "only with");
    s.refused("prototype", json!({"action": "remove", "id": button, "index": 9}), "");
    s.fine("prototype", json!({"action": "remove", "id": button, "index": 1}));
    s.fine("prototype", json!({"action": "clear", "ids": [button, home]}));
    assert!(s.inspect(button).get("interactions").is_none());
}

#[test]
fn the_new_interactions_are_set_and_read_by_the_tool() {
    let s = Session::new("interactions");
    let steps = json!([
        {"op": "add", "kind": "frame", "as": "home", "w": 390, "h": 800},
        {"op": "add", "kind": "frame", "as": "detail", "w": 390, "h": 800, "x": 500},
        {"op": "add", "kind": "rectangle", "as": "button", "parent": "$home", "w": 100, "h": 40},
        {"op": "add", "kind": "text", "as": "email", "parent": "$home", "text": "Email", "y": 100},
        {"op": "prototype", "action": "add", "id": "$button", "do": "go_to", "to": "$detail", "trigger": "swipe", "way": "left"},
        {"op": "prototype", "action": "add", "id": "$button", "do": "check_form", "trigger": "long_press"},
        {"op": "prototype", "action": "drag", "ids": ["$button"], "min": [0, 0], "max": [80, 0], "snaps": [[0, 0], [80, 0]]},
        {"op": "prototype", "action": "field", "id": "$email", "field": "email", "required": true},
        {"op": "prototype", "action": "scroll_link", "ids": ["$home"], "on": true}
    ]);
    let done = s.fine("batch", json!({"steps": steps}));
    let id = |i: usize| done["results"][i]["ids"][0].as_u64().unwrap();
    let (button, email) = (id(2), id(3));
    let now = s.inspect(button);
    assert_eq!((&now["interactions"][0]["trigger"], &now["interactions"][1]["do"]), (&json!("swipe"), &json!("check_form")));
    s.refused("prototype", json!({"action": "field", "id": email, "field": "colour"}), "");
    s.refused("prototype", json!({"action": "add", "id": button, "do": "back", "trigger": "value_change", "variable": "none"}), "");
}

#[test]
fn find_replace_and_rename() {
    let s = Session::new("find");
    let a = s.add(json!({"kind": "text", "text": "Blue sky, blue sea", "name": "One"}));
    let b = s.add(json!({"kind": "text", "text": "Blueberry", "name": "Two"}));
    let found = s.fine("find", json!({"action": "find", "text": "blue", "limit": 2}));
    assert_eq!((&found["total"], &found["left_out"]), (&json!(3), &json!(1)));
    let done = s.fine("find", json!({"action": "replace", "text": "blue", "with": "green", "whole_word": true, "match_case": true}));
    assert_eq!((&done["replaced"], &done["ids"]), (&json!(1), &json!([a])));
    assert_eq!(s.inspect(a)["text"], "Blue sky, green sea");
    let done = s.fine("find", json!({"action": "replace", "text": "(b)lue", "with": "$1leu", "regex": true, "ids": [b]}));
    assert_eq!(done["replaced"], 1);
    assert_eq!(s.inspect(b)["text"], "Bleuberry");
    s.fine("find", json!({"action": "rename", "ids": [a, b], "to": "Word {nn}"}));
    let mut names = [s.inspect(a)["name"].clone(), s.inspect(b)["name"].clone()].map(|n| n.as_str().unwrap().to_string());
    names.sort();
    assert_eq!(names, ["Word 01", "Word 02"]);
    s.refused("find", json!({"action": "find", "text": "(", "regex": true}), "");
    s.refused("find", json!({"action": "find", "text": "x", "with": "y"}), "no meaning");
    s.refused("batch", json!({"steps": [{"op": "find", "action": "find", "text": "x"}]}), "action");
    assert_eq!(s.fine("find", json!({"action": "replace", "text": "zebra", "with": ""}))["changed"], false);
}

#[test]
fn guides_and_grids() {
    let s = Session::new("guides");
    let f = s.add(json!({"kind": "frame", "w": 1200, "h": 800}));
    s.fine("guides", json!({"action": "add_guide", "axis": "vertical", "at": 64}));
    assert_eq!(s.fine("guides", json!({"action": "add_guide", "axis": "horizontal", "at": 20, "frame": f}))["index"], 1);
    s.fine("guides", json!({"action": "move_guide", "index": 0, "at": 72}));
    s.fine("guides", json!({"action": "add_grid", "ids": [f], "grid": "columns", "margin": 40}));
    s.fine("guides", json!({"action": "add_grid", "ids": [f], "grid": "squares", "size": 8, "color": "#0000FF20"}));
    let list = s.fine("guides", json!({"action": "list"}));
    assert_eq!(list["guides"][0], json!({"index": 0, "axis": "vertical", "at": 72, "frame": null}));
    assert_eq!(list["guides"][1]["frame"], f);
    let grids = s.inspect(f)["grids"].clone();
    assert_eq!((&grids[0]["count"], &grids[0]["gutter"], &grids[1]["color"]), (&json!(12), &json!(20), &json!("#0000FF20")));
    s.refused("guides", json!({"action": "add_grid", "ids": [f], "grid": "squares", "count": 3}), "count");
    s.refused("guides", json!({"action": "remove_grid", "ids": [f], "index": 5}), "grid 5");
    s.refused("guides", json!({"action": "move_guide", "index": 9, "at": 1}), "no guide 9");
    s.fine("guides", json!({"action": "remove_grid", "ids": [f], "index": 0}));
    s.fine("guides", json!({"action": "remove_guides"}));
    assert_eq!(s.fine("guides", json!({"action": "list"}))["guides"], json!([]));
}

#[test]
fn export_settings_and_their_files() {
    let s = Session::new("settings");
    let id = s.add(json!({"kind": "rectangle", "name": "../Icon", "w": 40, "h": 20, "fill": "#FF0000"}));
    s.refused("export_all", json!({"to": "out"}), "None of these layers");
    s.fine("export_settings", json!({"action": "add", "ids": [id]}));
    s.fine("export_settings", json!({"action": "add", "ids": [id], "width": 80, "suffix": "@big"}));
    s.fine("export_settings", json!({"action": "add", "ids": [id], "format": "svg"}));
    s.fine("export_settings", json!({"action": "set", "ids": [id], "index": 1, "format": "jpg"}));
    let list = s.fine("export_settings", json!({"action": "list"}));
    assert_eq!((&list["files"][1]["format"], &list["files"][1]["width"], &list["files"][2]["index"]), (&json!("jpg"), &json!(80), &json!(2)));
    s.refused("export_settings", json!({"action": "add", "ids": [id], "scale": 2, "width": 9}), "only one");
    s.refused("export_settings", json!({"action": "add", "ids": [id], "format": "pdf", "scale": 2}), "keep the size");
    s.refused("export_settings", json!({"action": "add", "ids": [id], "suffix": "/../x"}), "File names");
    s.refused("export_settings", json!({"action": "set", "ids": [id], "index": 7, "scale": 2}), "no export setting 7");

    for bad in ["../out", "/etc", "a/../../b", "/"] {
        assert!(s.run("export_all", json!({"to": bad})).is_err(), "{bad}");
    }
    let done = s.fine("export_all", json!({"to": "out/icons"}));
    let files = done["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    let out = s.desk.root().join("out/icons").canonicalize().unwrap();
    assert!(files.iter().all(|f| std::path::Path::new(f["path"].as_str().unwrap()).canonicalize().unwrap().parent() == Some(&out)));
    let first = std::path::PathBuf::from(files[0]["path"].as_str().unwrap());
    std::fs::write(&first, "mine").unwrap();
    std::fs::remove_file(files[2]["path"].as_str().unwrap()).unwrap();
    s.refused("export_all", json!({"to": "out/icons"}), "already exists");
    assert_eq!(std::fs::read(&first).unwrap(), b"mine");
    assert!(!std::path::Path::new(files[2]["path"].as_str().unwrap()).exists(), "nothing is written when one file is in the way");
    s.fine("export_all", json!({"to": "out/icons", "overwrite": true, "ids": [id]}));
    assert_ne!(std::fs::read(&first).unwrap(), b"mine");
    s.fine("export_settings", json!({"action": "remove", "ids": [id]}));
    assert!(s.inspect(id).get("export_settings").is_none());
}

#[test]
fn code_in_every_form_and_undo() {
    let s = Session::new("code");
    let id = s.add(json!({"kind": "frame", "w": 100, "h": 50, "fill": "#00FF00"}));
    for (format, part) in
        [("css", "width: 100px;"), ("html", "<div style=\""), ("tailwind", "class=\""), ("react", "style={{"), ("react_tailwind", "className=\"")]
    {
        let text = s.fine("export", json!({"ids": [id], "format": format}))["text"].as_str().unwrap().to_string();
        assert!(text.contains(part), "{format}: {text}");
    }
    let before = s.bytes();
    s.fine("variables", json!({"action": "add_collection", "name": "Sizes"}));
    s.fine("undo", json!({}));
    assert_eq!(s.bytes(), before);
}

#[test]
fn the_pictures_of_the_code_come_with_it() {
    let s = Session::new("code-assets");
    let id = s.add(json!({"kind": "frame", "w": 100, "h": 50}));
    let star = s.add(json!({"kind": "star", "parent": id, "name": "Big star", "w": 20, "h": 20, "fill": "#00FF00"}));
    s.add(json!({"kind": "text", "parent": id, "text": "Rated"}));
    let args = json!({"ids": [id], "format": "html", "assets": "site/assets"});
    let out = s.fine("export", args.clone());
    assert!(out["text"].as_str().unwrap().contains("/assets/big-star.svg"), "{out}");
    let file = s.desk.root().join("site/assets/big-star.svg").canonicalize().unwrap();
    assert_eq!(out["assets"].as_array().unwrap().len(), 1);
    assert_eq!(std::path::Path::new(out["assets"][0].as_str().unwrap()).canonicalize().unwrap(), file);
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("<svg"));
    // The same file again is fine, another one is not replaced.
    s.fine("export", args.clone());
    s.fine("update", json!({"ids": [star], "fill": "#FF0000"}));
    s.refused("export", args, "already exists");
    s.refused("export", json!({"ids": [id], "format": "png", "to": "a.png", "assets": "x"}), "for code");
}

/// Names of fields and values that a schema has, apart from texts for people.
fn words(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (key, inner) in o {
                match key.as_str() {
                    "enum" => out.extend(inner.as_array().into_iter().flatten().filter_map(|w| w.as_str().map(String::from))),
                    "properties" => out.extend(inner.as_object().into_iter().flat_map(|o| o.keys().cloned())),
                    _ => {}
                }
                // The names of devices are many and explain themselves.
                if key != "device" {
                    words(inner, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| words(v, out)),
        _ => {}
    }
}

#[test]
fn the_documentation_names_everything_in_the_schemas() {
    let docs = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/TOOLS.md")).unwrap();
    let mut missing = Vec::new();
    for tool in vouy_design_core::tools::list() {
        let mut all = vec![tool.name.to_string()];
        words(&tool.schema, &mut all);
        missing.extend(
            all.into_iter().filter(|w| !docs.contains(&format!("`{w}`")) && !docs.contains(&format!("\"{w}\""))).map(|w| format!("{}: {w}", tool.name)),
        );
    }
    assert!(missing.is_empty(), "{missing:#?}");
}
