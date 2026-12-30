//! `design_compare`: a design against the picture of an original that the app drew itself, so the right answers are known.

mod common;

use base64::Engine;
use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::tools::{Reply, Tools};
use vouy_design_core::{doc::NodeId, file};

const FILE: &str = "a.vouydesign";

const SCREEN: &str = r##"<frame name="Screen" w=300 h=220 fill=#FFFFFF>
<rect name="Card" x=20 y=20 w=120 h=60 fill=#18181B radius=8/>
<rect name="Chip" x=180 y=30 w=60 h=24 fill=#2F6BFF/>
<text name="Title" x=24 y=110 size=20 weight=600 color=#111113>Morning walk</text>
<text name="Note" x=24 y=150 size=14 color=#6B6B72>Along the river</text>
</frame>"##;

struct Work {
    desk: Desk,
    tools: Tools,
}

impl Work {
    fn new(name: &str, markup: &str) -> Self {
        let desk = Desk::new(name);
        let w = Self { tools: desk.tools(), desk };
        w.call("design_create", json!({}));
        w.call("design_write", json!({"markup": markup}));
        w
    }

    fn ask(&self, tool: &str, mut args: Value) -> Result<Reply, String> {
        args["file"] = json!(FILE);
        self.tools.call(tool, &args).unwrap().map_err(|e| e.to_string())
    }

    #[track_caller]
    fn call(&self, tool: &str, args: Value) -> Value {
        self.ask(tool, args).unwrap_or_else(|e| panic!("{tool}: {e}")).data
    }

    fn id(&self, name: &str) -> u64 {
        let all = self.call("design_read", json!({}));
        all["layers"].as_array().unwrap().iter().find(|l| l["name"] == name).unwrap_or_else(|| panic!("no {name}"))["id"].as_u64().unwrap()
    }

    /// Writes the frame as the original.
    fn shoot(&self, scale: f64) -> u64 {
        let frame = self.id("Screen");
        self.call("design_export", json!({"ids": [frame], "to": "o.png", "scale": scale}));
        frame
    }

    fn compare(&self, frame: u64) -> Value {
        self.call("design_compare", json!({"action": "compare", "frame": frame, "source": "o.png"}))
    }

    fn update(&self, name: &str, mut change: Value) {
        change["ids"] = json!([self.id(name)]);
        self.call("design_update", change);
    }
}

#[test]
fn a_design_is_the_same_as_its_own_picture() {
    let w = Work::new("same", SCREEN);
    for scale in [1., 2.] {
        let _ = std::fs::remove_file(w.desk.root().join("o.png"));
        let frame = w.shoot(scale);
        let said = w.compare(frame);
        assert_eq!((&said["exact"], &said["identical_percent"], &said["structure_percent"]), (&json!(true), &json!(100.), &json!(100.)), "{said}");
        assert_eq!((&said["mean_difference"], &said["regions"]), (&json!(0.), &json!([])));
    }
    let frame = w.id("Screen");
    let data = base64::engine::general_purpose::STANDARD.encode(std::fs::read(w.desk.root().join("o.png")).unwrap());
    let reply = w.ask("design_compare", json!({"action": "compare", "frame": frame, "data": data})).unwrap();
    assert_eq!(reply.data["exact"], true);
    let sheet = image::load_from_memory(&reply.image.unwrap()).unwrap();
    assert!(sheet.width() <= 2048 && sheet.height() <= 2048 && sheet.width() > sheet.height() * 3);
}

#[test]
fn a_frame_with_a_broken_width_is_the_same_as_its_own_picture() {
    let w = Work::new("broken", &SCREEN.replace("w=300 ", "w=300.4 "));
    let frame = w.shoot(1.);
    let said = w.compare(frame);
    assert_eq!((&said["scale"], &said["exact"]), (&json!(1), &json!(true)), "{said}");
}

#[test]
fn a_color_from_a_variable_is_not_replaced_without_a_word() {
    let w = Work::new("bound", SCREEN);
    let frame = w.shoot(1.);
    let id = w.id("Chip");
    let steps = json!([
        {"op": "variables", "action": "add_collection", "name": "Colors", "as": "colors"},
        {"op": "variables", "action": "add", "collection": "$colors", "name": "accent", "type": "color", "value": "#3366FF", "as": "accent"},
        {"op": "variables", "action": "bind", "ids": [id], "property": "fill", "variable": "$accent"}
    ]);
    w.call("design_batch", json!({"steps": steps}));
    let said = w.call("design_compare", json!({"action": "nudge", "frame": frame, "source": "o.png", "id": id, "apply": true}));
    assert_eq!((&said["better"], &said["after"]["exact"]), (&json!({"fill": "#2F6BFF"}), &json!(true)), "{said:#}");
    assert!(said["notes"][0].as_str().unwrap().contains("variable"), "{said:#}");
    assert_eq!(w.compare(frame)["exact"], true);
}

#[test]
fn one_level_of_one_color_is_not_exact() {
    let w = Work::new("level", SCREEN);
    let frame = w.shoot(1.);
    w.update("Card", json!({"fill": "#19181B"}));
    let said = w.compare(frame);
    assert_eq!((&said["exact"], &said["near_percent"]), (&json!(false), &json!(100.)));
    assert!(said["identical_percent"].as_f64().unwrap() < 100.);
    let first = &said["regions"][0];
    assert_eq!(first["hint"], "The color is #19181B, should be #18181B.", "{said}");
    assert_eq!(first["layers"][0]["name"], "Card");
    // Another height can not be exact either, whatever the pixels say.
    w.update("Card", json!({"fill": "#18181B"}));
    w.update("Screen", json!({"h": 260}));
    let said = w.compare(frame);
    assert_eq!((&said["exact"], &said["identical_percent"]), (&json!(false), &json!(100.)));
    assert!(said["notes"][0].as_str().unwrap().contains("260"), "{said}");
}

#[test]
fn a_moved_layer_is_found() {
    let w = Work::new("moved", SCREEN);
    let frame = w.shoot(1.);
    let title = w.id("Title");
    let card = w.id("Card");
    w.update("Title", json!({"x": 26}));
    w.update("Card", json!({"x": 20, "y": 17}));
    let said = w.compare(frame);
    let regions = said["regions"].as_array().unwrap();
    let of = |id: u64| regions.iter().find(|r| r["move"]["id"] == id).unwrap_or_else(|| panic!("{said:#}"));
    assert_eq!(of(title)["hint"], format!("Layer {title} is shifted by 2 px right."));
    assert_eq!((&of(title)["move"]["dx"], &of(title)["move"]["dy"]), (&json!(-2), &json!(0)));
    assert_eq!(of(card)["hint"], format!("Layer {card} is shifted by 3 px up."));
    assert_eq!(regions.len(), 2, "{said:#}");
    let area = of(card);
    let edge = |k: &str| area[k].as_f64().unwrap();
    assert!(edge("x") >= 19. && edge("y") >= 16. && edge("y") + edge("h") <= 81., "{area}");
}

#[test]
fn missing_and_extra_things_are_named() {
    let w = Work::new("missing", SCREEN);
    let frame = w.shoot(1.);
    w.update("Chip", json!({"visible": false}));
    w.call("design_add", json!({"kind": "ellipse", "parent": frame, "name": "Dot", "x": 220, "y": 120, "w": 30, "h": 30, "fill": "#FF0000"}));
    let said = w.compare(frame);
    let hints: Vec<&str> = said["regions"].as_array().unwrap().iter().map(|r| r["hint"].as_str().unwrap()).collect();
    assert!(hints.contains(&"Missing here. The original has #2F6BFF."), "{said:#}");
    assert!(hints.contains(&"Not in the original. The design has #FF0000."), "{said:#}");
    let part = w.call("design_compare", json!({"action": "compare", "frame": frame, "source": "o.png", "region": {"x": 0, "y": 0, "w": 150, "h": 100}}));
    assert_eq!(part["exact"], true);
}

#[test]
fn the_font_of_words_is_found() {
    let markup = r##"<frame name="Screen" w=320 h=200 fill=#F4F4F5>
<text name="Head" x=21 y=18 font="Inter" size=24 weight=700 tracking=-0.5 color=#18181B>Weekly report</text>
<text name="Body" x=20 y=70 font="Geist" size=15 weight=500 leading=22 w=200 color=#52525B>Two people keep a lighthouse for one more season</text>
<text name="Mine" x=5 y=170 size=10>Weekly report</text>
</frame>"##;
    let w = Work::new("fit", markup);
    w.update("Mine", json!({"visible": false}));
    let frame = w.shoot(1.);
    let fonts = json!(["Geist", "Inter", "Geist Mono"]);
    let region = json!({"x": 12, "y": 12, "w": 220, "h": 42});
    let said = w.call(
        "design_compare",
        json!({"action": "fit_text", "frame": frame, "source": "o.png", "region": region, "words": "Weekly report", "families": fonts}),
    );
    let best = &said["fits"][0];
    assert_eq!((&best["font_family"], &best["font_weight"], &best["font_size"]), (&json!("Inter"), &json!(700), &json!(24)), "{said:#}");
    assert!((best["letter_spacing"].as_f64().unwrap() + 0.5).abs() < 0.03, "{best}");
    assert!((best["x"].as_f64().unwrap() - 21.).abs() < 0.1 && (best["y"].as_f64().unwrap() - 18.).abs() < 0.1, "{best}");
    assert!(best["match_percent"].as_f64().unwrap() > 99.5, "{best}");
    assert_eq!((&best["color"], said["fits"].as_array().unwrap().len()), (&json!("#18181B"), 3));

    // Several lines, and the result goes into a layer that looked quite different.
    let id = w.id("Mine");
    w.update("Mine", json!({"visible": true}));
    w.update("Body", json!({"visible": false}));
    let args = json!({"action": "fit_text", "frame": frame, "source": "o.png", "region": {"x": 12, "y": 64, "w": 240, "h": 74}, "id": id,
        "words": "Two people keep a lighthouse for one more season", "families": fonts, "apply": true});
    let said = w.call("design_compare", args);
    let best = &said["fits"][0];
    assert_eq!((&best["font_family"], &best["font_weight"], &best["font_size"]), (&json!("Geist"), &json!(500), &json!(15)), "{said:#}");
    assert_eq!((&best["line_height"], &best["letter_spacing"]), (&json!(22), &json!(0)), "{said:#}");
    w.update("Mine", json!({"fill": best["color"]}));
    let left = w.compare(frame);
    assert!(left["identical_percent"].as_f64().unwrap() > 99.9, "{left:#}");
    w.call("design_undo", json!({}));
    w.call("design_undo", json!({}));
    let doc = file::load(&w.desk.root().join(FILE)).unwrap().doc;
    let vouy_design_core::doc::NodeKind::Text(t) = &doc.get(NodeId(id)).unwrap().kind else { panic!() };
    assert_eq!((t.content.as_str(), t.style.font_size), ("Weekly report", 10.));
}

#[test]
fn a_layer_is_nudged_into_place() {
    let w = Work::new("nudge", SCREEN);
    let frame = w.shoot(1.);
    let id = w.id("Chip");
    w.update("Chip", json!({"x": 183, "y": 29, "w": 57, "fill": "#3366FF"}));
    let args = json!({"action": "nudge", "frame": frame, "source": "o.png", "id": id});
    let before = w.call("design_read", json!({}));
    let said = w.call("design_compare", args.clone());
    assert_eq!((&said["changed"], &said["revision"]), (&json!(false), &before["revision"]));
    assert_eq!(said["better"], json!({"x": 180, "y": 30, "w": 60, "fill": "#2F6BFF"}), "{said:#}");
    assert_eq!((&said["before"]["exact"], &said["after"]["exact"]), (&json!(false), &json!(true)));
    let mut args = args;
    args["apply"] = json!(true);
    w.call("design_compare", args.clone());
    assert_eq!(w.compare(frame)["exact"], true);
    let again = w.call("design_compare", args);
    assert_eq!((&again["changed"], &again["better"]), (&json!(false), &json!({})));
    w.call("design_undo", json!({}));
    assert_eq!(w.call("design_read", json!({}))["layers"], before["layers"]);
}

#[test]
fn bad_input_changes_nothing() {
    let w = Work::new("bad", SCREEN);
    let frame = w.shoot(1.);
    let id = w.id("Title");
    std::fs::write(w.desk.root().join("no.png"), "no picture").unwrap();
    std::fs::write(w.desk.dir.join("out.png"), std::fs::read(w.desk.root().join("o.png")).unwrap()).unwrap();
    let outside = w.desk.dir.join("out.png");
    let mut long = Vec::new();
    image::DynamicImage::new_rgb8(4, 9000).write_to(&mut std::io::Cursor::new(&mut long), image::ImageFormat::Png).unwrap();
    std::fs::write(w.desk.root().join("long.png"), long).unwrap();
    let before = w.call("design_read", json!({}))["revision"].clone();
    let whole = json!({"x": 0, "y": 0, "w": 300, "h": 220});
    for (args, why) in [
        (json!({"action": "compare", "source": outside}), "outside"),
        (json!({"action": "compare", "source": "../out.png"}), ".."),
        (json!({"action": "compare", "source": "no.png"}), "cannot be read"),
        (json!({"action": "compare", "source": "long.png"}), "fit together"),
        (json!({"action": "compare", "data": "%%%"}), "base64"),
        (json!({"action": "compare", "data": "aGVsbG8="}), "cannot be read"),
        (json!({"action": "compare"}), "source"),
        (json!({"action": "compare", "source": "o.png", "data": "aGVsbG8="}), "source"),
        (json!({"action": "compare", "source": "o.png", "apply": true}), "apply"),
        (json!({"action": "compare", "source": "o.png", "region": {"x": 900, "y": 0, "w": 5, "h": 5}}), "outside"),
        (json!({"action": "compare", "source": "o.png", "frame": 99_999}), "99999"),
        (json!({"action": "nudge", "source": "o.png"}), "id"),
        (json!({"action": "nudge", "source": "o.png", "id": frame}), "inside"),
        (json!({"action": "fit_text", "source": "o.png", "words": "x"}), "region"),
        (json!({"action": "fit_text", "source": "o.png", "region": whole}), "words"),
        (json!({"action": "fit_text", "source": "o.png", "words": "x", "region": {"x": 260, "y": 150, "w": 20, "h": 20}}), "even"),
        (json!({"action": "fit_text", "source": "o.png", "words": "x", "region": whole, "apply": true}), "text layer"),
        (json!({"action": "fit_text", "source": "o.png", "id": w.id("Card")}), "not a text"),
        (json!({"action": "fit_text", "source": "o.png", "id": id, "families": ["No Such Font"]}), "installed"),
    ] {
        let mut args = args;
        if args["frame"].is_null() {
            args["frame"] = json!(frame);
        }
        let said = w.ask("design_compare", args.clone()).err().unwrap_or_else(|| panic!("{args}"));
        assert!(said.contains(why), "{args}: {said}");
    }
    assert_eq!(w.call("design_read", json!({}))["revision"], before);
}

/// Moving a text by a small part of a pixel changes its edges like another program does.
#[test]
fn other_smoothing_is_told_apart() {
    let w = Work::new("smooth", SCREEN);
    let frame = w.shoot(1.);
    w.update("Title", json!({"x": 24.06}));
    let said = w.compare(frame);
    assert!(said["regions"][0]["hint"].as_str().unwrap().contains("smoothing"), "{said:#}");
    assert_eq!(said["exact"], false);
}

/// `cargo test --release -p vouy-design-core --test compare -- --ignored --nocapture`
#[test]
#[ignore]
fn how_long_it_takes() {
    let markup = r##"<frame name="Screen" w=1440 h=900 fill=#FFFFFF>
<text name="Head" x=80 y=90 font="Inter" size=40 weight=700 tracking=-1 color=#18181B>Plan your week in peace</text>
<text name="Body" x=80 y=170 font="Geist" size=17 leading=26 w=420 color=#52525B>Two people keep a lighthouse for one more season, and find out what they will miss when the lamp goes dark.</text>
<rect name="Card" x=700 y=100 w=500 h=400 fill=#18181B radius=16/>
</frame>"##;
    let w = Work::new("time", markup);
    let frame = w.shoot(1.);
    w.update("Card", json!({"x": 704}));
    let id = w.id("Card");
    for args in [
        json!({"action": "compare"}),
        json!({"action": "nudge", "id": id}),
        json!({"action": "fit_text", "words": "Plan your week in peace", "region": {"x": 60, "y": 80, "w": 600, "h": 70}}),
        json!({"action": "fit_text", "id": w.id("Body")}),
    ] {
        let mut args = args;
        (args["frame"], args["source"]) = (json!(frame), json!("o.png"));
        let start = std::time::Instant::now();
        let said = w.call("design_compare", args.clone());
        println!("{} {:?}\n{:#}", args["action"], start.elapsed(), if said["fits"].is_null() { json!(said["better"]) } else { said.clone() });
        assert!(start.elapsed().as_secs() < 15);
    }
}

#[test]
fn words_on_a_gradient_are_found_and_a_worse_fit_is_not_applied() {
    let markup = r##"<frame name="Screen" w=600 h=160 fill="linear(0, #6366F1, #EC4899)">
<text name="Head" x=32 y=30 font="Inter" size=24 weight=700 color=#FFFFFF>Your winter launch is live</text></frame>"##;
    let w = Work::new("gradient", markup);
    let frame = w.shoot(1.);
    let id = w.id("Head");
    let ask = json!({"action": "fit_text", "frame": frame, "source": "o.png", "id": id, "region": {"x": 26, "y": 26, "w": 320, "h": 40}, "families": ["Inter"], "apply": true});
    w.update("Head", json!({"font_size": 25, "x": 30, "font_weight": 600}));
    let said = w.call("design_compare", ask.clone());
    let best = &said["fits"][0];
    assert_eq!((&best["font_weight"], &best["font_size"]), (&json!(700), &json!(24)), "{said:#}");
    let after = w.compare(frame);
    assert!(after["identical_percent"].as_f64().unwrap() > 99.5, "{after:#}");
    // With other words nothing fits, so the layer stays as it is.
    let mut other = ask;
    other["words"] = json!("Quite different words");
    let said = w.call("design_compare", other);
    assert_eq!(said["changed"], false, "{said:#}");
    assert_eq!(w.compare(frame)["identical_percent"], after["identical_percent"]);
}
