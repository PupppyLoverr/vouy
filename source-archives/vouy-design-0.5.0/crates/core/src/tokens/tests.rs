use vds_doc::{Color, Effect, LineHeight, NodeKind, Paint, StyleProperty, TextCase, Vec2};

use super::*;
use crate::Editor;
use crate::ops::testing::{editor, frame, one_step, refused, text};
use crate::ops::{TokenChange, TokenPlan, TokenTarget};

const RED: Color = Color { r: 1., g: 0., b: 0., a: 1. };
const ODD: Color = Color { r: 0.123_456, g: 0.5, b: 0.9, a: 0.25 };

fn sample() -> Editor {
    let mut e = editor();
    let page = e.page();
    let base = e.add_variable_collection("Base.Colors").unwrap();
    let red = e.add_variable(&base, "Brand/Red", VariableKind::Color, Some(VariableValue::Color(RED))).unwrap();
    let odd = e.add_variable(&base, "Brand", VariableKind::Color, Some(VariableValue::Color(ODD))).unwrap();
    let theme = e.add_variable_collection("Theme").unwrap();
    let light = e.doc.variable_collections[&theme].default_mode.clone();
    e.rename_variable_mode(&theme, &light, "Light").unwrap();
    let dark = e.add_variable_mode(&theme, "Dark").unwrap();
    let accent = e.add_variable(&theme, "zeta accent", VariableKind::Color, Some(VariableValue::Alias(red))).unwrap();
    e.set_variable(&accent, &dark, VariableValue::Alias(odd)).unwrap();
    let link = e.add_variable(&theme, "link", VariableKind::Color, Some(VariableValue::Alias(accent.clone()))).unwrap();
    let gap = e.add_variable(&theme, "space/gap", VariableKind::Number, Some(VariableValue::Number(0.1))).unwrap();
    e.set_variable(&gap, &dark, VariableValue::Number(24.)).unwrap();
    e.describe_variable(&gap, "Between cards", &["GAP".into()]).unwrap();
    e.add_variable(&theme, "word", VariableKind::String, Some(VariableValue::String("He said \"hi\"; {ok".into()))).unwrap();
    e.add_variable(&theme, "beta", VariableKind::Boolean, Some(VariableValue::Boolean(true))).unwrap();
    let f = frame(&mut e, page, 0., 0., 100., 80.);
    e.bind(&[f], "fills/0", &link).unwrap();
    e.edit_nodes(&[f], |n| {
        n.effects = vec![Effect::DropShadow { color: ODD, offset: Vec2::new(0., 4.), radius: 12., spread: -1., visible: true, show_behind: false }];
        n.stroke.paints = vec![Paint::solid(RED)];
    })
    .unwrap();
    e.create_style("Card/Shadow", StyleProperty::Effect, f).unwrap();
    e.create_style("Line", StyleProperty::Stroke, f).unwrap();
    let t = text(&mut e, page, "Hello");
    e.edit_nodes(&[t], |n| {
        if let NodeKind::Text(t) = &mut n.kind {
            (t.style.font_size, t.style.font_weight, t.style.italic, t.style.case) = (28., 700, true, TextCase::Upper);
            (t.style.line_height, t.style.letter_spacing) = (LineHeight::Pixels(33.), -0.5);
        }
    })
    .unwrap();
    e.create_style("Title", StyleProperty::Text, t).unwrap();
    e.create_component(f).unwrap();
    e
}

/// The variables in words that do not depend on ids.
fn shown(e: &Editor) -> Vec<String> {
    let mut out = Vec::new();
    for c in e.variable_collections() {
        let modes: Vec<String> = c.modes.iter().map(|m| format!("{}{}", m.name, if m.id == c.default_mode { "*" } else { "" })).collect();
        out.push(format!("{} {modes:?}", c.name));
        for v in e.variables_in(&c.id) {
            let values: Vec<String> = c
                .modes
                .iter()
                .map(|m| match v.values.get(&m.id) {
                    Some(VariableValue::Alias(to)) => format!("-> {}", e.doc.variables[to].name),
                    v => format!("{v:?}"),
                })
                .collect();
            out.push(format!("  {} {:?} {values:?} {} {:?}", v.name, v.kind, v.description, v.scopes));
        }
    }
    out
}

fn styles(e: &Editor) -> Vec<String> {
    e.styles().iter().map(|s| format!("{} {:?} {:?}", s.name, s.property, style_value(&e.doc.styles[&s.key]))).collect()
}

fn put(e: &mut Editor, text: &str) -> TokenPlan {
    e.import_tokens(&read(text.as_bytes()).unwrap(), &TokenTarget::default()).unwrap()
}

fn color_of(e: &Editor, name: &str, mode: usize) -> String {
    let v = e.doc.variables.values().find(|v| v.name == name).unwrap_or_else(|| panic!("{name} is missing: {:#?}", shown(e)));
    let mode = &e.doc.variable_collections[&v.collection].modes[mode].id;
    match e.variable_value(&v.id, mode) {
        Some(VariableValue::Color(c)) => c.to_hex(),
        v => format!("{v:?}"),
    }
}

#[test]
fn json_comes_back_the_same() {
    let from = sample();
    let made = export(&from.doc, Format::Json).unwrap();
    assert!(made.notes.is_empty(), "{:?}", made.notes);
    let mut to = editor();
    let plan = one_step(&mut to, |e| put(e, &made.text));
    assert!(plan.notes.is_empty(), "{:?}", plan.notes);
    assert_eq!(shown(&to), shown(&from));
    assert_eq!(styles(&to), styles(&from));
    assert_eq!(export(&to.doc, Format::Json).unwrap().text, made.text);
    crate::file::decode(&crate::file::encode(&to.doc).unwrap()).unwrap();
    // A second time there is nothing to do.
    let again = to.compare_tokens(&read(made.text.as_bytes()).unwrap(), &TokenTarget::default()).unwrap();
    assert!(again.rows.is_empty(), "{:?}", again.rows);
    assert_eq!(again.same, 7 + 3);
}

#[test]
fn the_json_follows_the_format() {
    let made = export(&sample().doc, Format::Json).unwrap().text;
    let v: serde_json::Value = serde_json::from_str(&made).unwrap();
    let accent = &v["Theme"]["zeta accent"];
    assert_eq!((accent["$type"].as_str(), accent["$value"].as_str()), (Some("color"), Some("{Base-Colors.Brand.Red}")));
    assert_eq!(accent["$extensions"]["vouy"]["modes"][1]["mode"], "Dark");
    // A name cannot be a group and a token at once.
    assert_eq!(v["Base-Colors"]["Brand-2"]["$value"]["colorSpace"], "srgb");
    assert_eq!(v["Theme"]["space"]["gap"]["$value"], serde_json::json!({"value": 0.1, "unit": "px"}));
    assert_eq!(v["Theme"]["space"]["gap"]["$description"], "Between cards");
    assert_eq!(v["Text styles"]["Title"]["$type"], "typography");
    assert_eq!(v["Effect styles"]["Card"]["Shadow"]["$value"][0]["blur"]["value"], 12);
}

#[test]
fn css_comes_back_with_modes_and_aliases() {
    let from = sample();
    for format in [Format::Css, Format::Tailwind] {
        let made = export(&from.doc, format).unwrap();
        assert_eq!(made.text.starts_with("@theme {"), format == Format::Tailwind, "{}", made.text);
        assert!(made.text.contains("[data-theme=\"dark\"] {"), "{}", made.text);
        assert!(made.notes.iter().any(|n| n.contains("on and off")), "{:?}", made.notes);
        let mut to = editor();
        let plan = put(&mut to, &made.text);
        assert!(plan.notes.is_empty(), "{:?}", plan.notes);
        let theme = to.variable_collections().into_iter().find(|c| c.name == "Theme").unwrap().clone();
        assert_eq!(theme.modes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Default", "Dark"]);
        let accent = to.doc.variables.values().find(|v| v.name.ends_with("zeta-accent")).unwrap().clone();
        assert!(accent.values.values().all(|v| matches!(v, VariableValue::Alias(_))), "{accent:?}");
        assert_eq!((color_of(&to, &accent.name, 0), color_of(&to, &accent.name, 1)), ("FF0000".into(), ODD.to_hex()));
        let word = to.doc.variables.values().find(|v| v.name == "word").unwrap();
        assert!(word.values.values().any(|v| *v == VariableValue::String("He said \"hi\"; {ok".into())));
        // Into the document it came from it changes nothing.
        let same = from.compare_tokens(&read(made.text.as_bytes()).unwrap(), &TokenTarget::default()).unwrap();
        assert!(same.rows.is_empty(), "{format:?} {:#?} {}", same.rows, made.text);
        // And neither does what came out of it a second time.
        let again = to.compare_tokens(&read(made.text.as_bytes()).unwrap(), &TokenTarget::default()).unwrap();
        assert!(again.rows.is_empty(), "{format:?} {:#?}", again.rows);
    }
}

#[test]
fn tailwind_names_say_what_a_value_is_for() {
    let made = export(&sample().doc, Format::Tailwind).unwrap().text;
    for line in ["--color-brand-red: #F00;", "--color-zeta-accent: var(--color-brand-red);", "--spacing-space-gap: 0.1px;", "--text-title: 28px;"] {
        assert!(made.contains(line), "{line} in {made}");
    }
    assert!(made.contains("--text-title--line-height: 33px;") && made.contains("--shadow-card-shadow: 0px 4px 12px -1px"), "{made}");
}

#[test]
fn an_import_keeps_ids_and_shows_its_changes_first() {
    let mut e = sample();
    let made = export(&e.doc, Format::Json).unwrap().text;
    let mut v: serde_json::Value = serde_json::from_str(&made).unwrap();
    v["Base-Colors"]["Brand"]["Red"]["$value"] = serde_json::json!("#00ff00");
    v["Theme"]["fresh"] = serde_json::json!({"$type": "color", "$value": "{Theme.link}"});
    v["Theme"].as_object_mut().unwrap().remove("word");
    v["Text styles"]["Title"]["$value"]["fontSize"]["value"] = serde_json::json!(30);
    let tokens = read(v.to_string().as_bytes()).unwrap();
    let before = e.doc.variables.clone();
    let plan = e.compare_tokens(&tokens, &TokenTarget::default()).unwrap();
    assert_eq!(e.doc.variables, before);
    let rows: Vec<(TokenChange, &str, &str)> = plan.rows.iter().map(|r| (r.change, r.name.as_str(), r.detail.as_str())).collect();
    assert_eq!(
        rows,
        [
            (TokenChange::Added, "fresh", "follows link"),
            (TokenChange::Changed, "Brand/Red", "#F00 to #0F0"),
            (TokenChange::Changed, "Title", "Inter 30 700"),
            (TokenChange::Missing, "word", "stays in Theme"),
        ]
    );
    let titled = e.doc.nodes.values().find(|n| n.style_refs.get("text").is_some()).unwrap().id;
    assert_eq!(one_step(&mut e, |e| e.import_tokens(&tokens, &TokenTarget::default()).unwrap()), plan);
    assert!(before.keys().all(|id| e.doc.variables.contains_key(id)));
    // The bound layer and the linked text follow.
    let bound = e.doc.nodes.values().find(|n| n.variables.bindings.contains_key("fills/0")).unwrap();
    assert_eq!(bound.fills[0], Paint::solid(Color::rgb(0, 255, 0)));
    assert!(matches!(&e.doc.nodes[&titled].kind, NodeKind::Text(t) if t.style.font_size == 30. && t.style.line_height == LineHeight::Percent(117.86)));
    assert_eq!(e.doc.nodes[&titled].style_refs.len(), 1);
}

#[test]
fn files_of_other_tools_can_be_read() {
    let mut e = editor();
    put(
        &mut e,
        r##"{"color": {"$type": "color", "blue": {"$value": "#0000FF"}, "hsl": {"$value": {"colorSpace": "hsl", "components": [120, 100, 50]}},
            "link": {"$value": "{color.blue}"}}, "size": {"m": {"$type": "dimension", "$value": "1rem"}, "bold": {"$type": "fontWeight", "$value": "bold"}},
            "heading": {"$type": "typography", "$value": {"fontFamily": ["Inter", "sans-serif"], "fontSize": "{size.m}", "fontWeight": "{size.bold}", "lineHeight": 1.5}}}"##,
    );
    assert_eq!((color_of(&e, "color/link", 0), color_of(&e, "color/hsl", 0)), ("0000FF".into(), "00FF00".into()));
    assert!(e.doc.variables.values().any(|v| v.name == "size/m" && v.values.values().all(|v| *v == VariableValue::Number(16.))));
    let Some(Style::Text(t)) = e.doc.styles.values().next() else { panic!() };
    assert_eq!((t.font_size, t.font_weight, t.line_height), (16., 700, LineHeight::Percent(150.)));

    // One file for each mode.
    let dark = TokenTarget { mode: Some("Dark".into()), ..Default::default() };
    let tokens = read(br##"{"color": {"blue": {"$type": "color", "$value": "#000088"}}}"##).unwrap();
    let plan = one_step(&mut e, |e| e.import_tokens(&tokens, &dark).unwrap());
    assert_eq!(plan.count(TokenChange::Added), 1, "{:?}", plan.rows);
    assert_eq!((color_of(&e, "color/link", 0), color_of(&e, "color/link", 1)), ("0000FF".into(), "000088".into()));

    let mut e = editor();
    let plan = put(
        &mut e,
        r##"{"core": {"red": {"value": "#ff0000", "type": "color"}, "pad": {"value": "8", "type": "spacing"}, "twice": {"value": "{pad} * 2", "type": "spacing"}},
            "light": {"danger": {"value": "{red}", "type": "color", "description": "Errors"}}, "$metadata": {"tokenSetOrder": ["core", "light"]}, "$themes": []}"##,
    );
    assert_eq!(color_of(&e, "danger", 0), "FF0000");
    assert_eq!(e.variable_collections().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["core", "light"]);
    assert!(plan.notes.iter().any(|n| n.contains("core.twice")), "{:?}", plan.notes);

    let mut e = editor();
    put(
        &mut e,
        ":root { --bg: hsl(0 0% 100%); --pad: 0.5rem; --ink: oklch(0 0 0); } .card { --bg: red } @media (prefers-color-scheme: dark) { :root { --bg: #111 } }
         .dark { --bg: #222 !important; }",
    );
    assert_eq!((color_of(&e, "bg", 0), color_of(&e, "bg", 1), color_of(&e, "ink", 0)), ("FFFFFF".into(), "222222".into(), "000000".into()));
}

#[test]
fn circles_and_floods_are_refused() {
    let bad = |text: &str| read(text.as_bytes()).map(|_| ()).unwrap_err();
    assert!(matches!(bad(r#"{"a": {"$type": "color", "$value": "{b}"}, "b": {"$type": "color", "$value": "{a}"}}"#), TokenError::Circle(_)));
    assert!(matches!(bad(":root { --a: var(--b); --b: var(--a); }"), TokenError::Circle(_)));
    // Only a mode closes this one.
    let tokens = read(
        br##"{"C": {"$extensions": {"vouy": {"collection": "C", "modes": ["x", "y"], "default": "x"}},
        "a": {"$type": "color", "$value": "#fff", "$extensions": {"vouy": {"modes": {"x": "#fff", "y": "{C.b}"}}}},
        "b": {"$type": "color", "$value": "{C.a}"}}}"##,
    )
    .unwrap();
    let said = refused(&mut editor(), |e| e.import_tokens(&tokens, &TokenTarget::default()));
    assert!(said.contains("circle"), "{said}");
    assert_eq!(bad(&format!("{}{}", r#"{"a":"#.repeat(40), "}".repeat(40)).replace(":}", ":{\"$value\":1}}")), TokenError::TooDeep);
    assert_eq!(bad(&r#"{"a":"#.repeat(100_000)), TokenError::TooDeep);
    assert_eq!(bad(&"@layer a {".repeat(100)), TokenError::TooDeep);
    let many: Vec<String> = (0..=MAX_TOKENS).map(|i| format!("\"t{i}\":{{\"$type\":\"number\",\"$value\":1}}")).collect();
    assert_eq!(bad(&format!("{{{}}}", many.join(","))), TokenError::TooMany);
    assert_eq!(read(&vec![b' '; MAX_BYTES + 1]).unwrap_err(), TokenError::TooLarge);
    for broken in ["", "{", "[1]", "hello", ":root { --a: 1px", "/* x", "{\"$value\": 1}", "a { --b: \"", "}", "\u{0}"] {
        assert!(read(broken.as_bytes()).is_err(), "{broken}");
    }
    for value in ["1e39", "\"1e39px\"", "\"NaN\"", "\"inf\"", "null", "[]", "{\"value\": 1, \"unit\": \"em\"}"] {
        assert!(
            read(format!("{{\"a\": {{\"$type\": \"dimension\", \"$value\": {value}}}, \"b\": {{\"$type\": \"number\", \"$value\": 1}}}}").as_bytes())
                .is_ok_and(|t| !t.notes.is_empty()),
            "{value}"
        );
    }
}

#[test]
fn many_tokens_and_a_long_row_do_not_take_long() {
    let chain: Vec<String> = (0..9000).map(|i| format!("\"t{i}\":{{\"$type\":\"color\",\"$value\":\"{{t{}}}\"}}", i + 1)).collect();
    assert!(read(format!("{{{}}}", chain.join(",")).as_bytes()).is_err());
    let many: Vec<String> = (0..MAX_TOKENS).map(|i| format!("\"t{i}\":{{\"$type\":\"number\",\"$value\":{i}}}")).collect();
    let at = std::time::Instant::now();
    let mut e = editor();
    assert_eq!(put(&mut e, &format!("{{{}}}", many.join(","))).count(TokenChange::Added), MAX_TOKENS + 1);
    assert!(at.elapsed().as_secs() < 20, "{:?}", at.elapsed());
}

#[test]
fn a_type_that_differs_stays() {
    let mut e = sample();
    let before = e.doc.variables.clone();
    let plan = put(
        &mut e,
        r##"{"Theme": {"$extensions": {"vouy": {"collection": "Theme"}}, "link": {"$type": "number", "$value": 3}, "space": {"gap": {"$type": "dimension", "$value": "8px"}}}}"##,
    );
    assert!(plan.notes[0].contains("another type"), "{:?}", plan.notes);
    let link = before.values().find(|v| v.name == "link").unwrap();
    assert_eq!(e.doc.variables[&link.id], *link);
    let wrong = TokenTarget { collection: Some("X".into()), ..Default::default() };
    let tokens = read(export(&sample().doc, Format::Json).unwrap().text.as_bytes()).unwrap();
    assert!(refused(&mut e, |e| e.import_tokens(&tokens, &wrong)).contains("collections itself"));
}

#[test]
fn the_page_for_agents_names_everything() {
    let mut e = sample();
    let v = e.doc.variables.values().find(|v| v.name == "link").unwrap().id.clone();
    e.rename_variable(&v, "li|nk").unwrap();
    let page = export(&e.doc, Format::DesignMd).unwrap().text;
    for part in [
        "## Colors",
        "| zeta accent | `--color-zeta-accent` | same as Brand/Red | same as Brand |",
        "Between cards",
        "li\\|nk",
        "## Type",
        "## Effects",
        "## Components",
        "- Theme: Light (default), Dark",
    ] {
        assert!(page.contains(part), "{part} in {page}");
    }
    assert_eq!(export(&editor().doc, Format::Json), Err(TokenError::Nothing));
}

#[test]
fn a_mode_that_leaves_a_value_out_in_css_has_the_usual_one() {
    let css = |dark: &str| format!(":root {{ --ink: #111; --bg: #fff; --both: var(--bg); }} [data-theme=\"dark\"] {{ --bg: #000; {dark} }}");
    let mut e = editor();
    put(&mut e, &css("--ink: #eee; --both: var(--ink);"));
    assert_eq!((color_of(&e, "ink", 1), color_of(&e, "both", 1)), ("EEEEEE".into(), "EEEEEE".into()));
    // A value that cannot be read says nothing about the mode.
    let plan = put(&mut Editor::open(e.doc.clone()), &css("--ink: calc(1px); --both: var(--ink);"));
    assert_eq!(plan.count(TokenChange::Changed), 0, "{:?}", plan.rows);
    for dark in ["--ink: #111;", ""] {
        let mut e = Editor::open(e.doc.clone());
        put(&mut e, &css(dark));
        assert_eq!((color_of(&e, "ink", 1), color_of(&e, "both", 1), color_of(&e, "bg", 1)), ("111111".into(), "000000".into(), "000000".into()));
    }
    // Without a word about the mode it stays.
    put(&mut e, ":root { --ink: #222 }");
    assert_eq!((color_of(&e, "ink", 0), color_of(&e, "ink", 1)), ("222222".into(), "EEEEEE".into()));
}

#[test]
fn a_kind_of_mode_that_changes_nothing_does_not_confuse_the_others() {
    let mut e = editor();
    put(&mut e, ":root { --a: #fff; --b: #000; --c: var(--b) } [data-x=\"1\"] { --a: #fff } [data-y=\"2\"] { --b: #111; --c: var(--b) }");
    assert_eq!((color_of(&e, "c", 0), color_of(&e, "b", 1)), ("000000".into(), "111111".into()));
}

#[test]
fn what_json_cannot_say_about_an_effect_stays() {
    let mut e = sample();
    let key = e.styles().iter().find(|s| s.name == "Card/Shadow").unwrap().key.clone();
    let made = export(&e.doc, Format::Json).unwrap().text.replace("\"value\": 12", "\"value\": 13");
    let blur = Effect::LayerBlur { radius: 3., visible: true, progressive: None };
    let Some(Style::Effect(all)) = e.doc.styles.get_mut(&key) else { panic!() };
    all.push(blur.clone());
    put(&mut e, &made);
    let Some(Style::Effect(all)) = e.doc.styles.get(&key) else { panic!() };
    assert!(matches!(all[0], Effect::DropShadow { radius: 13., .. }) && all[1..] == [blur], "{all:?}");
}
