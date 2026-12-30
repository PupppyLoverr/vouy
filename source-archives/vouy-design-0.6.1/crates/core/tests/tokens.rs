//! `design_tokens` on real files.

mod common;

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::tools::Tools;

fn run(tools: &Tools, tool: &str, args: Value) -> Result<Value, String> {
    tools.call(&format!("design_{tool}"), &args).expect("the tool is there").map(|r| r.data).map_err(|e| e.to_string())
}

fn fine(tools: &Tools, tool: &str, args: Value) -> Value {
    run(tools, tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

const CSS: &str = ":root { --color-ink: #111111; --space-m: 12px } [data-theme=\"dark\"] { --color-ink: #EEEEEE }";

#[test]
fn tokens_go_from_one_file_to_another() {
    let desk = Desk::new("tokens");
    let tools = desk.tools();
    for file in ["a.vouydesign", "b.vouydesign"] {
        fine(&tools, "create", json!({"file": file}));
    }
    assert!(run(&tools, "tokens", json!({"file": "a.vouydesign", "action": "export"})).unwrap_err().contains("no variables"));
    let bytes = std::fs::read(desk.root().join("a.vouydesign")).unwrap();
    let args = |action: &str| json!({"file": "a.vouydesign", "action": action, "text": CSS});
    let look = fine(&tools, "tokens", args("compare"));
    assert_eq!(std::fs::read(desk.root().join("a.vouydesign")).unwrap(), bytes, "a comparison writes nothing");
    let done = fine(&tools, "tokens", args("import"));
    assert_eq!((&look["added"], done["added"].as_array().unwrap().len()), (&done["added"], 4), "{done}");
    assert_ne!(std::fs::read(desk.root().join("a.vouydesign")).unwrap(), bytes);
    assert_eq!(fine(&tools, "tokens", args("compare"))["same"], 2);

    let made = fine(&tools, "tokens", json!({"file": "a.vouydesign", "action": "export", "to": "t.tokens.json"}));
    assert!(made.get("text").is_none() && made["path"] == "t.tokens.json", "{made}");
    let again = json!({"file": "a.vouydesign", "action": "export", "to": "t.tokens.json"});
    assert!(run(&tools, "tokens", again).unwrap_err().contains("exists"));
    fine(&tools, "tokens", json!({"file": "a.vouydesign", "action": "export", "to": "t.tokens.json", "overwrite": true}));
    fine(&tools, "tokens", json!({"file": "b.vouydesign", "action": "import", "source": "t.tokens.json"}));
    let text = |file: &str, format: &str| fine(&tools, "tokens", json!({"file": file, "action": "export", "format": format}))["text"].clone();
    for format in ["json", "css", "tailwind"] {
        assert_eq!(text("a.vouydesign", format), text("b.vouydesign", format), "{format}");
    }
    assert!(text("a.vouydesign", "design_md").as_str().unwrap().contains("## Colors"));
    fine(&tools, "undo", json!({"file": "b.vouydesign"}));
    assert!(run(&tools, "tokens", json!({"file": "b.vouydesign", "action": "export"})).unwrap_err().contains("no variables"));
}

#[test]
fn wrong_input_changes_nothing() {
    let desk = Desk::new("tokens-wrong");
    let tools = desk.tools();
    fine(&tools, "create", json!({"file": "a.vouydesign"}));
    fine(&tools, "tokens", json!({"file": "a.vouydesign", "action": "import", "text": CSS}));
    let bytes = std::fs::read(desk.root().join("a.vouydesign")).unwrap();
    std::fs::write(desk.root().parent().unwrap().join("outside.css"), CSS).unwrap();
    std::fs::write(desk.root().join("notes.txt"), CSS).unwrap();
    for (args, part) in [
        (json!({"action": "import"}), "source"),
        (json!({"action": "import", "text": CSS, "source": "x.css"}), "source"),
        (json!({"action": "import", "source": "../outside.css"}), ""),
        (json!({"action": "import", "source": "notes.txt"}), ""),
        (json!({"action": "export", "to": "../t.css"}), ""),
        (json!({"action": "export", "to": "a.vouydesign", "overwrite": true}), ""),
        (json!({"action": "export", "to": "t.md", "format": "css"}), ""),
        (json!({"action": "export", "mode": "Dark"}), "mode"),
        (json!({"action": "import", "text": CSS, "format": "css"}), "format"),
        (json!({"action": "import", "text": ":root { --a: var(--b); --b: var(--a) }"}), "circle"),
        (json!({"action": "import", "text": "{"}), "JSON"),
    ] {
        let mut args = args;
        args["file"] = json!("a.vouydesign");
        let said = run(&tools, "tokens", args.clone()).unwrap_err();
        assert!(said.contains(part), "{args}: {said}");
    }
    assert_eq!(std::fs::read(desk.root().join("a.vouydesign")).unwrap(), bytes);
    let _ = std::fs::remove_file(desk.root().parent().unwrap().join("outside.css"));
}
