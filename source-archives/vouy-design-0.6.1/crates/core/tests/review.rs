//! The review finds what is planted, repairs it in one step, and stays quiet about good work.

use std::collections::BTreeMap;

use vouy_design_core::Editor;
use vouy_design_core::doc::NodeId;
use vouy_design_core::ops::Write;
use vouy_design_core::review::{Finding, Kind};

fn made(source: &str) -> (Editor, Vec<NodeId>, BTreeMap<String, NodeId>) {
    let mut e = Editor::blank("Review");
    let page = e.page();
    let done = e.write_markup(source, Write::Into { parent: page, index: None }, &BTreeMap::new()).unwrap();
    (e, done.roots, done.handles.into_iter().collect())
}

/// The document without the counter for new ids, which never goes back.
fn json(e: &Editor) -> serde_json::Value {
    let mut out = serde_json::to_value(&e.doc).unwrap();
    out["next_id"] = serde_json::Value::Null;
    out
}

fn found(e: &Editor) -> Vec<Finding> {
    e.review(e.page()).unwrap()
}

/// The markup has one problem of this kind, and after the fix it has none at all.
#[track_caller]
fn one(source: &str, kind: Kind, says: &str) -> Editor {
    let (mut e, _, _) = made(source);
    let list = found(&e);
    let messages: Vec<&str> = list.iter().map(|f| f.message.as_str()).collect();
    assert_eq!(list.iter().map(|f| f.kind).collect::<Vec<_>>(), [kind], "{messages:#?}");
    assert!(list[0].message.contains(says), "{messages:?}");
    assert!(!list[0].fix.as_ref().unwrap().label().is_empty());
    let before = json(&e);
    assert_eq!(e.fix_findings(&list).unwrap(), 1);
    let left = found(&e);
    assert!(left.is_empty(), "{:#?}", left.iter().map(|f| &f.message).collect::<Vec<_>>());
    assert!(e.undo().unwrap());
    assert_eq!(json(&e), before, "one step");
    e.redo().unwrap();
    e
}

fn phone(inside: &str) -> String {
    format!("<col name=Home w=390 h=844 p=20 gap=16 fill=#FFFFFF><text size=20>Good words</text>{inside}</col>")
}

fn board(inside: &str) -> String {
    format!("<frame name=Board w=800 h=600 fill=#FFFFFF><text x=300 y=500 size=20>Good words</text>{inside}</frame>")
}

#[test]
fn numbers_that_a_variable_has() {
    use vouy_design_core::doc::{VariableKind, VariableValue};
    let (mut e, _, ids) = made(&phone("<col id=card name=Card p=14 radius=9 fill=#EEEEEE><text>One</text></col>"));
    let set = e.add_variable_collection("Sizes").unwrap();
    let mut add = |name: &str, x: f32| e.add_variable(&set, name, VariableKind::Number, Some(VariableValue::Number(x))).unwrap();
    let radius = add("radius/card", 9.);
    // Nothing says what this one is for, and these two cannot be told apart.
    add("nine", 9.);
    add("space/s", 14.);
    add("gap/s", 14.);
    let list = found(&e);
    let messages: Vec<&str> = list.iter().map(|f| f.message.as_str()).collect();
    assert_eq!(messages, ["Card has a corner radius of 9, which is the variable radius/card."]);
    assert_eq!((list[0].kind, list[0].fix.as_ref().unwrap().label().as_str()), (Kind::Token, "Follow radius/card"));
    let before = json(&e);
    e.fix_findings(&list).unwrap();
    assert!(found(&e).is_empty());
    e.set_variable(&radius, &e.doc.variable_collections[&set].default_mode.clone(), VariableValue::Number(20.)).unwrap();
    assert_eq!(e.doc.nodes[&ids["card"]].corner_radii, [20.; 4]);
    assert!(e.undo().unwrap() && e.undo().unwrap());
    assert_eq!(json(&e), before);
}

#[test]
fn contrast() {
    one(&phone("<text color=#BBBBBB>Hard to read</text>"), Kind::Contrast, "#BBBBBB on #FFFFFF has a contrast of 1.9. It needs 4.5.");
    one(&phone("<col p=16 fill=#111111><text color=#444444>Dark on dark</text></col>"), Kind::Contrast, "It needs 4.5");
    let source = format!("<vars><var name=pale value=#CCCCCC/></vars>{}", phone("<text color=$pale>Follows</text>"));
    one(&source, Kind::Contrast, "variable pale");
    // Large text needs less, faint and covered layers do not count, and a picture has no one color.
    let fine = "<text size=28 color=#8A8A8A>Large</text><text opacity=0.3 color=#BBBBBB>Off</text><col p=16 fill=\"linear(90, #111111, #333333)\"><text color=#777777>On a gradient</text></col>";
    assert!(found(&made(&phone(fine)).0).is_empty());
}

#[test]
fn texts_that_do_not_fit() {
    one(&board("<text x=20 y=20 w=100 h=20 size=14>A text of many words that needs more than one line here</text>"), Kind::CutOff, "needs a height of");
    let (mut e, _, _) = made(&board(""));
    let board_id = e.page_node().children[0];
    let words = "<frame name=Clip w=200 h=60 clip><text x=10 y=10 size=14>Words that go on past the right edge of it</text></frame>";
    e.write_markup(words, Write::Into { parent: board_id, index: None }, &BTreeMap::new()).unwrap();
    let list = found(&e);
    assert_eq!(list.len(), 1, "{list:#?}");
    assert!(list[0].message.contains("past the edge"));
    e.fix_findings(&list).unwrap();
    assert!(found(&e).iter().all(|f| !f.message.contains("past the edge")));

    let long = "<col w=fill gap=200><text>a</text><text>b</text><text>c</text><text>d</text><text>e</text></col>";
    one(&phone(long), Kind::CutOff, "goes on to");
}

#[test]
fn texts_leave_no_card_or_button() {
    one(&phone("<row name=Tag w=100 h=44 p=8 fill=#EEEEEE><text w=fill>Quite a long label here</text></row>"), Kind::CutOff, "past the edge of Tag");
    one(
        &board("<row name=Card x=20 y=20 w=150 h=60 p=10 fill=#EEEEEE><text name=Bird w=hug>Cormorant of the Northern Sea</text></row>"),
        Kind::CutOff,
        "past the edge",
    );
    let (e, ..) = made(&board("<frame name=Card x=20 y=60 w=200 h=60 fill=#EEEEEE><text x=10 y=-12 size=20>Over the edge</text></frame>"));
    assert!(found(&e).iter().all(|f| f.kind != Kind::CutOff), "a text placed there by hand is meant");
}

#[test]
fn fingers_and_eyes() {
    one(&phone("<button h=32>Go</button>"), Kind::TouchTarget, "A finger needs 44 × 44");
    // On a desktop frame there is a pointer.
    assert!(found(&made("<col name=Desk w=1280 h=800 p=20 fill=#FFFFFF><button h=32>Go</button></col>").0).is_empty());
    one(&phone("<text size=9>Fine print</text>"), Kind::SmallText, "hard to read");
}

#[test]
fn places() {
    one(&board("<rect name=Lost x=900 y=40 w=50 h=50/>"), Kind::OffScreen, "Lost is outside of Board");
    let e = one(
        &board("<rect name=A x=40 y=20 w=80 h=40/><rect name=B x=40 y=90 w=81 h=43/><rect name=C x=42 y=190 w=83 h=41/>"),
        Kind::Alignment,
        "left edge of C is 2 away",
    );
    let c = e.doc.nodes.values().find(|n| n.name == "C").unwrap();
    assert_eq!(c.transform.tx, 40.);
    let rows = "<rect name=A x=40 y=20 w=80 h=40/><rect name=B x=40 y=80 w=80 h=40/><rect name=C x=40 y=142 w=80 h=40/><rect name=D x=40 y=200 w=80 h=40/><rect name=E x=40 y=260 w=80 h=40/>";
    one(&board(rows), Kind::Spacing, "The others are 20.");
    // Far apart is meant to be apart.
    assert!(found(&made(&board("<rect x=40 y=20 w=80 h=40/><rect x=52 y=90 w=70 h=40/><rect x=70 y=190 w=60 h=40/>")).0).is_empty());
}

#[test]
fn colors_beside_variables() {
    let source =
        |c: &str| format!("<vars><var name=accent light=#2F6BFF dark=#8FB0FF/></vars>{}", board(&format!("<rect name=A x=40 y=40 w=40 h=40 fill={c}/>")));
    let e = one(&source("#2F6CFD"), Kind::Color, "the variable accent or almost");
    let n = e.doc.nodes.values().find(|n| n.name == "A").unwrap();
    assert!(n.variables.bindings.contains_key("fills/0"));
    assert!(found(&made(&source("#4F6BFF")).0).is_empty());
}

#[test]
fn too_many_sizes() {
    let texts: String = [11, 12, 13, 14, 15, 16, 17, 18, 24, 32].iter().map(|s| format!("<text size={s}>Size {s}</text><text size={s}>Again</text>")).collect();
    let (mut e, _, _) = made(&phone(&texts));
    let list = found(&e);
    assert_eq!(list.iter().map(|f| f.kind).collect::<Vec<_>>(), [Kind::TextSizes]);
    e.fix_findings(&list).unwrap();
    let sizes = |e: &Editor| found(e).iter().filter(|f| f.kind == Kind::TextSizes).count();
    assert_eq!(sizes(&e), 0);
}

#[test]
fn copies_and_leftovers() {
    let source = "<component name=Tag p=\"8 12\" fill=#EEEEEE><text name=Label>New</text></component>
<col name=Home w=390 h=844 p=20 gap=16 fill=#FFFFFF><row name=Tag p=\"8 12\" fill=#EEEEEE><text name=Label>Kept words</text></row></col>";
    let e = one(source, Kind::Copy, "does not follow the component Tag");
    assert!(e.doc.nodes.values().any(|n| matches!(&n.kind, vouy_design_core::doc::NodeKind::Text(t) if t.content == "Kept words")));
    one(&board("<frame name=Nothing x=10 y=10 w=30 h=30/>"), Kind::Empty, "is empty");
    one(&board("<rect name=Old x=10 y=10 w=30 h=30 hidden/>"), Kind::Hidden, "Old in Board is hidden");
    one("<col name=\"Frame 12\" w=400 h=300 p=20 fill=#FFFFFF><text size=24>Weekly plan</text></col>", Kind::Name, "no name of its own");
}

#[test]
fn everything_at_once_is_one_step_and_numbers_stay_sound() {
    let inside = "<text color=#BBBBBB>Pale</text><button h=30>Go</button><text size=8>Tiny</text><rect name=Old size=20 hidden/>";
    let (mut e, _, _) = made(&phone(inside));
    let before = json(&e);
    let list = found(&e);
    assert_eq!(list.len(), 4, "{list:#?}");
    assert_eq!(e.fix_findings(&list).unwrap(), 4);
    assert!(found(&e).is_empty());
    vouy_design_core::file::decode(&vouy_design_core::file::encode(&e.doc).unwrap()).unwrap();
    e.undo().unwrap();
    assert_eq!(json(&e), before);
    // Old findings about layers that are gone do nothing.
    let gone = e.page_node().children.clone();
    e.delete(&gone).unwrap();
    assert_eq!(e.fix_findings(&list).unwrap(), 0);
    assert!(e.review(NodeId(999_999)).is_err());
}

/// How long the slow parts take on large pages: cargo test --release -- --ignored --nocapture
#[test]
#[ignore]
fn times() {
    let row = |i: usize| {
        format!(
            "<row name=\"Item {i}\" w=fill p=12 gap=12 align=center border=\"0 0 1 0 #DDDDDD\"><icon name=star/><col w=fill gap=2><text size=16>Item {i}</text><text size=13 color=#777777>More</text></col></row>"
        )
    };
    let screen: String = (0..700).map(row).collect();
    let mut e = Editor::blank("Large");
    let page = e.page();
    let clock = std::time::Instant::now();
    e.write_markup(&format!("<col name=List w=390 fill=#FFFFFF>{screen}</col>"), Write::Into { parent: page, index: None }, &BTreeMap::new()).unwrap();
    println!("write {} layers: {:?}", e.doc.nodes.len(), clock.elapsed());
    let clock = std::time::Instant::now();
    let found = e.review(page).unwrap();
    println!("review: {:?}, {} findings", clock.elapsed(), found.len());
}
