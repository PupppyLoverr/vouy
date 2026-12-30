//! An agent makes an app with three screens in a few calls, on a real file.

mod common;

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::file;
use vouy_design_core::tools::{Reply, Tools};

const FILE: &str = "app.vouydesign";

struct Agent {
    tools: Tools,
    calls: usize,
    read: usize,
}

impl Agent {
    fn ask(&mut self, name: &str, mut args: Value) -> Result<Reply, String> {
        if name != "design_guide" {
            args["file"] = json!(FILE);
        }
        self.calls += 1;
        let answer = self.tools.call(name, &args).unwrap_or_else(|| panic!("no tool {name}")).map_err(|e| e.to_string());
        self.read += answer.as_ref().map_or_else(String::len, |r| r.data.to_string().len());
        answer
    }

    #[track_caller]
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.ask(name, args).unwrap_or_else(|e| panic!("{name}: {e}")).data
    }
}

fn agent(desk: &Desk) -> Agent {
    Agent { tools: desk.tools(), calls: 0, read: 0 }
}

const APP: &str = r##"<vars collection="Theme"><var name="bg" light="#FFFFFF" dark="#101012"/><var name="ink" light="#131316" dark="#F4F4F5"/>
<var name="muted" light="#65656D" dark="#A0A0A8"/><var name="line" light="#E6E6EA" dark="#2B2B30"/><var name="accent" light="#2F5BFF" dark="#8FA8FF"/>
<var name="on-accent" light="#FFFFFF" dark="#101012"/></vars>
<component name="Row" p="14 0" gap=12 align=center w=342><icon name=book color=$accent/><text name="Title" w=fill size=16 color=$ink prop="Title">A book</text><icon name=chevron-right color=$muted/></component>
<col name="Books" w=390 h=844 p="64 24 24" gap=20 fill=$bg>
  <text size=32 weight=700 color=$ink>Books</text>
  <input placeholder="Search" icon=search/>
  <col id="list" name="List" w=fill>
    <instance of="Row" w=fill to="Book"><prop name="Title" value="A winter by the sea"/></instance>
    <instance of="Row" w=fill><prop name="Title" value="Small gardens"/></instance>
  </col>
  <spacer/>
  <button w=fill size=lg icon=plus to="New book">Add a book</button>
</col>
<col name="Book" w=390 h=844 p="64 24 24" gap=16 fill=$bg>
  <row w=44 h=44 align=center to=back name="Back"><icon name=arrow-left color=$ink/></row>
  <image w=fill h=280 radius=16/>
  <text size=28 weight=700 w=fill color=$ink>A winter by the sea</text>
  <text size=16 leading=1.5 w=fill color=$muted>Two people keep a lighthouse for one more season, and find out what they will miss.</text>
</col>
<col name="New book" w=390 h=844 p="64 24 24" gap=20 fill=$bg>
  <text size=28 weight=700 color=$ink>New book</text>
  <input label="Title" placeholder="What is it called?"/>
  <input label="Writer" placeholder="Who wrote it?"/>
  <spacer/>
  <button w=fill size=lg to="Books">Save</button>
</col>"##;

#[test]
fn an_app_with_three_screens_takes_fewer_than_ten_calls() {
    let desk = Desk::new("agent");
    let mut a = agent(&desk);
    a.call("design_guide", json!({}));
    a.call("design_create", json!({"name": "Book club"}));
    let made = a.ask("design_write", json!({"markup": APP, "preview": true})).unwrap();
    assert_eq!(made.data["ids"].as_array().unwrap().len(), 4, "{}", made.data);
    let image = made.image.expect("a picture");
    assert!(image.len() < 250_000, "{} bytes", image.len());
    let list = made.data["named"]["list"].clone();
    let more = r##"<instance of="Row" w=fill><prop name="Title" value="Bread at home"/></instance>"##;
    a.call("design_write", json!({"markup": more, "parent": list}));
    let found = a.call("design_review", json!({"action": "list"}));
    assert_eq!(found["count"], 0, "{found}");
    a.call("design_export", json!({"format": "png", "page": "Page 1", "to": "app.png", "scale": 1}));
    assert!(a.calls < 10, "{} calls", a.calls);
    // About 4 letters are one token. The guide is most of it.
    assert!(a.read < 16_000, "{} letters to read", a.read);

    let doc = file::load(&desk.root().join(FILE)).unwrap().doc;
    let links = doc.nodes.values().filter(|n| !n.prototype.reactions.is_empty()).count();
    assert_eq!(links, 4);
    if let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(desk.root().join("app.png"), std::path::Path::new(&dir).join("agent-app.png")).unwrap();
        std::fs::write(std::path::Path::new(&dir).join("agent-preview.png"), image).unwrap();
    }
}

#[test]
fn a_layer_is_read_changed_and_sent_back() {
    let desk = Desk::new("agent-edit");
    let mut a = agent(&desk);
    a.call("design_create", json!({}));
    let made = a.call("design_write", json!({"markup": APP}));
    let screen = made["ids"][1].clone();
    let shown = a.call("design_markup", json!({"id": screen}));
    let text = shown["markup"].as_str().unwrap();
    let same = a.call("design_write", json!({"markup": text, "replace": screen}));
    assert_eq!(same["revision"], shown["revision"], "nothing changed, nothing was saved: {same}");
    let changed =
        a.call("design_write", json!({"markup": text.replace("Books</text>", "My books</text>"), "replace": screen, "expect_revision": shown["revision"]}));
    assert_eq!((&changed["updated"], &changed["created"]), (&json!(1), &json!(0)), "{changed}");
    let e = a.ask("design_write", json!({"markup": text, "replace": screen, "expect_revision": shown["revision"]})).unwrap_err();
    assert!(e.contains("changed"), "{e}");
    a.call("design_undo", json!({}));
    assert_eq!(a.call("design_markup", json!({"id": screen}))["markup"], text);
    for args in
        [json!({"markup": "<col gapp=4/>"}), json!({"markup": "<text>a</text>", "replace": 4, "patch": true}), json!({"markup": "<image src=../out.png/>"})]
    {
        let before = std::fs::read(desk.root().join(FILE)).unwrap();
        a.ask("design_write", args).unwrap_err();
        assert_eq!(std::fs::read(desk.root().join(FILE)).unwrap(), before);
    }
}

#[test]
fn blocks_are_placed_and_reviewed() {
    let desk = Desk::new("agent-blocks");
    let mut a = agent(&desk);
    a.call("design_create", json!({}));
    let list = a.call("design_blocks", json!({"action": "list"}));
    assert!(list["website"].as_array().unwrap().len() > 5 && list["templates"].as_array().unwrap().len() > 3);
    let landing = a.call("design_blocks", json!({"action": "place", "block": "landing"}));
    let screen = landing["ids"][0].clone();
    let faq = a.call("design_blocks", json!({"action": "place", "block": "faq", "parent": screen, "index": 1}));
    let shown = a.call("design_markup", json!({"id": screen, "depth": 2}));
    assert!(shown["markup"].as_str().unwrap().contains(&format!("id={}", faq["ids"][0])), "{shown}");
    assert!(a.ask("design_blocks", json!({"action": "place"})).unwrap_err().contains("which block"));

    a.call("design_write", json!({"markup": "<col name=Home w=390 h=844 p=20 gap=8 fill=#FFFFFF><text color=#BBBBBB>Pale</text><text size=8>Tiny</text><button h=30>Go</button></col>"}));
    let found = a.call("design_review", json!({"action": "list"}));
    let kinds: Vec<&str> = found["findings"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["contrast", "touch_target", "small_text"], "{found}");
    assert!(a.ask("design_review", json!({"action": "fix", "numbers": [1]})).unwrap_err().contains("expect_revision"));
    let one = a.call("design_review", json!({"action": "fix", "numbers": [2], "expect_revision": found["revision"]}));
    assert_eq!((&one["fixed"], &one["left"]), (&json!(1), &json!(2)));
    assert_eq!(a.call("design_review", json!({"action": "fix", "kinds": ["contrast"]}))["left"], 1);
    assert_eq!(a.call("design_review", json!({"action": "fix"}))["left"], 0);
    a.call("design_undo", json!({}));
    assert_eq!(a.call("design_review", json!({"action": "list"}))["count"], 1);
}

#[test]
fn the_guide_is_short_and_its_example_works() {
    let desk = Desk::new("agent-guide");
    let mut a = agent(&desk);
    let guide = a.call("design_guide", json!({}))["guide"].as_str().unwrap().to_string();
    assert!(guide.lines().count() <= 64, "{}", guide.lines().count());
    let example: String = guide.lines().skip_while(|l| !l.starts_with("<vars")).take_while(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    a.call("design_create", json!({}));
    a.call("design_write", json!({"markup": format!("<frame name=Details w=390 h=844/>{example}")}));
    assert_eq!(a.call("design_review", json!({"action": "list"}))["count"], 0);
    for name in guide.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| w.starts_with("design_")) {
        assert!(vouy_design_core::tools::list().iter().any(|t| t.name == name), "{name}");
    }
}
