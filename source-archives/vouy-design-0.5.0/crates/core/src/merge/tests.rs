use std::collections::BTreeSet;
use std::ffi::OsString;

use serde_json::Value;
use vds_doc::{Color, Document, Guide, GuideAxis, NodeId, NodeKind, Paint, StyleProperty, VariableKind, VariableValue, Vec2};

use super::*;
use crate::editor::Editor;
use crate::file::tests::TempDir;
use crate::ops::testing::{editor, frame, rect, text};

fn none() -> BTreeSet<String> {
    BTreeSet::new()
}

/// The document as it is after it was saved and opened.
fn saved(doc: &Document) -> Document {
    file::decode(&file::encode(doc).unwrap()).unwrap()
}

fn json(doc: &Document) -> Value {
    let mut v = serde_json::to_value(doc).unwrap();
    v.as_object_mut().unwrap().remove("next_id");
    v
}

fn png(shade: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(2, 2, image::Rgb([shade, 0, 0])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// Numbers that are the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }

    fn of<T: Copy>(&mut self, list: &[T]) -> Option<T> {
        if list.is_empty() { None } else { Some(list[self.below(list.len())]) }
    }
}

/// Two frames with layers, auto layout, a group, an instance, a variable, a style and the rest.
fn start() -> Document {
    let mut e = editor();
    let page = e.page();
    for x in [0., 500.] {
        let f = frame(&mut e, page, x, 0., 400., 400.);
        for i in 0..3 {
            rect(&mut e, f, 10. + 60. * i as f32, 20., 50., 40.);
        }
        text(&mut e, f, "Hello");
        let row = frame(&mut e, f, 10., 200., 200., 60.);
        rect(&mut e, row, 0., 0., 30., 30.);
        rect(&mut e, row, 40., 0., 30., 30.);
        e.set_auto_layout(row, Some(Default::default())).unwrap();
        let (a, b) = (rect(&mut e, f, 10., 300., 20., 20.), rect(&mut e, f, 50., 300., 20., 20.));
        e.group(&[a, b]).unwrap();
        e.add_flow(f, Some("Start")).unwrap();
    }
    let part = frame(&mut e, page, 0., 600., 100., 40.);
    rect(&mut e, part, 0., 0., 10., 10.);
    let main = e.create_component(part).unwrap();
    e.create_instance(main, page, Vec2::new(200., 600.)).unwrap();
    let c = e.add_variable_collection("Colors").unwrap();
    e.add_variable(&c, "Accent", VariableKind::Color, Some(VariableValue::Color(Color::BLACK))).unwrap();
    let first = e.doc.nodes[&page].children[0];
    e.create_style("Card", StyleProperty::Fill, first).unwrap();
    e.add_comment(Some(first), Vec2::new(5., 5.), "Ann", "Look at this").unwrap();
    e.add_guide(Guide { axis: GuideAxis::X, offset: 40., frame: None }).unwrap();
    e.set_image_fill(&[main], png(9)).unwrap();
    e.add_page(Some("Second")).unwrap();
    saved(&e.doc)
}

/// Some edits, inside the layers that `mine` allows.
fn shake(doc: &Document, dice: &mut Dice, times: usize, adds: bool, mine: Option<NodeId>) -> Document {
    let mut e = Editor::open(doc.clone());
    for i in 0..times {
        let all: Vec<NodeId> = match mine {
            Some(root) => {
                let mut out = Vec::new();
                e.doc.walk(root, |n, depth| {
                    if depth > 0 {
                        out.push(n.id)
                    }
                });
                out
            }
            None => e.doc.nodes.values().filter(|n| !is_page(n)).map(|n| n.id).collect(),
        };
        let boxes: Vec<NodeId> = all.iter().copied().filter(|id| matches!(e.doc.nodes[id].kind, NodeKind::Frame(_))).chain(mine).collect();
        let (Some(id), Some(into)) = (dice.of(&all), dice.of(&boxes)) else { break };
        // Some are refused, for example inside instances. That is fine.
        let color = Color::rgb(dice.below(256) as u8, dice.below(256) as u8, 0);
        match dice.below(if mine.is_some() { 7 } else { 15 }) {
            0 => drop(e.rename(id, &format!("Name {i} {}", dice.below(99)))),
            1 => drop(e.nudge(&[id], dice.below(50) as f32, 3.)),
            2 => drop(e.set_visible(&[id], dice.below(2) == 0)),
            3 => drop(e.delete(&[id])),
            4 => drop(e.move_to(&[id], into, dice.below(3))),
            5 if adds => drop(rect(&mut e, into, dice.below(90) as f32, 0., 9., 9.)),
            5 | 6 => drop(e.set_text(id, &format!("Words {}", dice.below(99)))),
            7 => {
                let c = e.doc.variable_collections.keys().next().cloned();
                let made =
                    c.and_then(|c| e.add_variable(&c, &format!("Color {}", dice.below(99)), VariableKind::Color, Some(VariableValue::Color(color))).ok());
                let _ = made.map(|v| e.bind(&[id], "fills/0", &v));
            }
            8 => drop(e.create_style(&format!("Style {}", dice.below(99)), StyleProperty::Fill, id)),
            9 => drop(e.add_comment(Some(id), Vec2::ZERO, "Bo", &format!("Note {}", dice.below(99)))),
            10 => {
                let t = e.doc.comments.first().map(|t| t.id.clone());
                let _ = t.map(|t| e.reply_comment(&t, "Cy", &format!("Answer {}", dice.below(99))));
            }
            11 => drop(e.add_guide(Guide { axis: GuideAxis::Y, offset: dice.below(99) as f32, frame: None })),
            12 => drop(e.set_image_fill(&[id], png(dice.below(200) as u8))),
            13 => drop(e.add_preset(&[id], "rise", dice.below(500) as u32)),
            _ => drop(e.add_page(Some("More"))),
        }
    }
    saved(&e.doc)
}

#[test]
fn one_changed_side_is_taken_as_it_is() {
    let base = start();
    for seed in 1..60 {
        let a = shake(&base, &mut Dice(seed * 7919), 12, true, None);
        let ours = merge(&base, &a, &base, &none());
        let theirs = merge(&base, &base, &a, &none());
        let both = merge(&base, &a, &a, &none());
        assert!(ours.conflicts.is_empty() && theirs.conflicts.is_empty() && both.conflicts.is_empty(), "{seed}");
        for made in [ours, theirs, both] {
            assert_eq!(json(&made.doc), json(&a), "{seed}");
            assert_eq!(file::encode(&made.doc).unwrap(), file::encode(&a).unwrap(), "{seed}");
        }
        assert!(compare(&a, &a).changes.is_empty());
        assert_eq!(compare(&base, &a).changes.is_empty(), json(&base) == json(&a), "{seed}");
    }
}

#[test]
fn separate_edits_go_together_in_any_order() {
    let base = start();
    let frames = &base.nodes[&base.pages[0]].children[..2];
    for seed in 1..60 {
        let mut dice = Dice(seed * 104_729);
        let a = shake(&base, &mut dice, 8, true, Some(frames[0]));
        let b = shake(&base, &mut dice, 8, false, Some(frames[1]));
        let (one, two) = (merge(&base, &a, &b, &none()), merge(&base, &b, &a, &none()));
        assert!(one.conflicts.is_empty(), "{seed}: {:?}", one.conflicts);
        assert_eq!(json(&one.doc), json(&two.doc), "{seed}");
        let left = |d: &Document, f| d.walk_ids(f).into_iter().map(|id| d.nodes[&id].clone()).collect::<Vec<_>>();
        assert_eq!(left(&one.doc, frames[0]), left(&a, frames[0]), "{seed}");
        assert_eq!(left(&one.doc, frames[1]), left(&b, frames[1]), "{seed}");
    }
}

trait WalkIds {
    fn walk_ids(&self, id: NodeId) -> Vec<NodeId>;
}

impl WalkIds for Document {
    fn walk_ids(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        self.walk(id, |n, _| out.push(n.id));
        out
    }
}

#[test]
fn wild_edits_never_make_a_broken_file() {
    let base = start();
    let mut conflicts = 0;
    for seed in 1..200 {
        let mut dice = Dice(seed * 15_485_863);
        let a = shake(&base, &mut dice, 14, true, None);
        let b = shake(&base, &mut dice, 14, true, None);
        let made = merge(&base, &a, &b, &none());
        assert!(!made.conflicts.iter().any(|c| c.key == "file/everything"), "{seed}: {:?}", made.conflicts);
        assert_eq!(json(&saved(&made.doc)), json(&made.doc), "{seed}");
        let keys: BTreeSet<String> = made.conflicts.iter().map(|c| c.key.clone()).collect();
        assert_eq!(keys.len(), made.conflicts.len(), "{seed}: each conflict can be chosen: {:?}", made.conflicts);
        conflicts += keys.len();
        let picked = merge(&base, &a, &b, &keys);
        file::validate(&picked.doc).unwrap();
        assert!(picked.conflicts.iter().filter(|c| keys.contains(&c.key)).all(|c| c.side == Side::Theirs), "{seed}");
        assert_eq!(json(&saved(&picked.doc)), json(&picked.doc), "{seed}");
    }
    assert!(conflicts > 100, "{conflicts}");
}

fn two(base: &Editor) -> (Editor, Editor) {
    (Editor::open(base.doc.clone()), Editor::open(base.doc.clone()))
}

#[test]
fn a_conflict_keeps_ours_until_theirs_is_chosen() {
    let mut e = editor();
    let page = e.page();
    let r = rect(&mut e, page, 0., 0., 50., 50.);
    let (mut a, mut b) = two(&e);
    a.rename(r, "Ours").unwrap();
    b.rename(r, "Theirs").unwrap();
    b.nudge(&[r], 5., 0.).unwrap();
    let made = merge(&e.doc, &a.doc, &b.doc, &none());
    assert_eq!(made.conflicts.len(), 1);
    let c = &made.conflicts[0];
    assert_eq!((c.layer, c.side), (Some(r), Side::Ours));
    assert_eq!(c.sentence(), "Rectangle \"Ours\", name: \"Ours\" in ours, \"Theirs\" in theirs.");
    assert_eq!((made.doc.nodes[&r].name.as_str(), made.doc.nodes[&r].transform.tx), ("Ours", 5.));
    let made = merge(&e.doc, &a.doc, &b.doc, &[c.key.clone()].into());
    assert_eq!((made.doc.nodes[&r].name.as_str(), made.conflicts[0].side), ("Theirs", Side::Theirs));
}

#[test]
fn new_layers_with_one_id_both_stay() {
    let mut e = editor();
    let page = e.page();
    let f = frame(&mut e, page, 0., 0., 300., 300.);
    let (mut a, mut b) = two(&e);
    let ours = rect(&mut a, f, 1., 1., 5., 5.);
    let card = frame(&mut b, f, 9., 9., 50., 50.);
    let inner = text(&mut b, card, "In the card");
    let away = frame(&mut b, page, 500., 0., 50., 50.);
    b.connect(inner, away).unwrap();
    b.add_flow(f, None).unwrap();
    assert_eq!(ours, card);
    let made = merge(&e.doc, &a.doc, &b.doc, &none());
    assert!(made.conflicts.is_empty());
    let kids = &made.doc.nodes[&f].children;
    assert_eq!(kids.len(), 2);
    assert!(matches!(made.doc.nodes[&ours].kind, NodeKind::Rectangle));
    let card = kids.iter().find(|k| **k != ours).unwrap();
    assert!(matches!(&made.doc.nodes[&made.doc.nodes[card].children[0]].kind, NodeKind::Text(t) if t.content == "In the card"));
    let away = made.doc.nodes[&page].children.iter().find(|k| **k != f).unwrap();
    let inner = &made.doc.nodes[&made.doc.nodes[card].children[0]];
    assert!(format!("{:?}", inner.prototype.reactions).contains(&format!("{away:?}")), "links follow");
}

#[test]
fn without_an_earlier_version_every_difference_is_a_question() {
    let mut e = editor();
    let page = e.page();
    let (r, s) = (rect(&mut e, page, 0., 0., 50., 50.), rect(&mut e, page, 90., 0., 50., 50.));
    let (mut a, mut b) = two(&e);
    a.rename(r, "Ours").unwrap();
    b.nudge(&[s], 5., 0.).unwrap();
    for (e, name) in [(&mut a, "Mine"), (&mut b, "Yours")] {
        let id = rect(e, page, 0., 90., 9., 9.);
        let words = text(e, page, name);
        e.rename(id, name).unwrap();
        assert_eq!(words, NodeId(5));
    }
    let made = merge_two(&a.doc, &b.doc, &none());
    // New layers of one kind with one id cannot be told from a layer that both changed.
    let questions: Vec<(&str, &str)> = made.conflicts.iter().map(|c| (c.property.as_str(), c.theirs.as_str())).collect();
    assert_eq!(questions, [("name", "\"Rectangle 1\""), ("place", "95, 0"), ("name", "\"Yours\""), ("text", "\"Yours\"")]);
    assert_eq!(made.doc.nodes[&page].children.len(), 4);
    assert_eq!(made.doc.nodes[&s].transform.tx, 90.);
    let all = made.conflicts.iter().map(|c| c.key.clone()).collect();
    let made = merge_two(&a.doc, &b.doc, &all).doc;
    assert_eq!((made.nodes[&s].transform.tx, made.nodes[&r].name == "Ours"), (95., false));
    assert_eq!(distance(&a.doc, &a.doc), 0);
    let mut near = Editor::open(b.doc.clone());
    near.nudge(&[s], 1., 0.).unwrap();
    assert_eq!(distance(&near.doc, &b.doc), 1);
}

#[test]
fn a_changed_layer_that_the_other_side_deleted_is_a_conflict() {
    let mut e = editor();
    let page = e.page();
    let f = frame(&mut e, page, 0., 0., 300., 300.);
    let r = rect(&mut e, f, 1., 1., 5., 5.);
    let (mut a, mut b) = two(&e);
    a.rename(r, "Kept").unwrap();
    b.delete(&[f]).unwrap();
    let made = merge(&e.doc, &a.doc, &b.doc, &none());
    assert_eq!(made.conflicts.len(), 1);
    assert!(made.doc.nodes.contains_key(&f) && made.doc.nodes[&r].name == "Kept");
    let keys: BTreeSet<String> = [made.conflicts[0].key.clone()].into();
    assert!(!merge(&e.doc, &a.doc, &b.doc, &keys).doc.nodes.contains_key(&r));
    // The other way around the layer is gone, until it is chosen back.
    let made = merge(&e.doc, &b.doc, &a.doc, &none());
    assert!(!made.doc.nodes.contains_key(&f) && made.conflicts.len() == 1);
    let made = merge(&e.doc, &b.doc, &a.doc, &keys);
    assert_eq!(made.doc.nodes[&r].name, "Kept");
}

#[test]
fn layers_moved_into_each_other_make_no_loop() {
    let mut e = editor();
    let page = e.page();
    let (x, y) = (frame(&mut e, page, 0., 0., 100., 100.), frame(&mut e, page, 200., 0., 100., 100.));
    let (mut a, mut b) = two(&e);
    a.move_to(&[x], y, 0).unwrap();
    b.move_to(&[y], x, 0).unwrap();
    let made = merge(&e.doc, &a.doc, &b.doc, &none());
    file::validate(&made.doc).unwrap();
    assert_eq!((made.doc.nodes[&x].parent, made.doc.nodes[&y].parent), (Some(y), Some(page)));
    assert_eq!(made.conflicts.len(), 1);
}

#[test]
fn variables_styles_and_comments_of_both_sides_stay() {
    let base = Editor::open(start());
    let first = base.doc.nodes[&base.page()].children[0];
    let (mut a, mut b) = two(&base);
    let c = base.doc.variable_collections.keys().next().unwrap().clone();
    let mut ids = Vec::new();
    for (e, name) in [(&mut a, "Ink"), (&mut b, "Paper")] {
        let id = e.add_variable(&c, name, VariableKind::Color, None).unwrap();
        let shape = rect(e, first, 0., 0., 8., 8.);
        e.rename(shape, name).unwrap();
        e.bind(&[shape], "fills/0", &id).unwrap();
        e.create_style(name, StyleProperty::Fill, shape).unwrap();
        e.add_comment(None, Vec2::ZERO, name, name).unwrap();
        let thread = e.doc.comments[0].id.clone();
        e.reply_comment(&thread, name, "Yes").unwrap();
        ids.push(id);
    }
    assert_eq!(ids[0], ids[1], "both count on from the same number");
    let made = merge(&base.doc, &a.doc, &b.doc, &none());
    assert!(made.conflicts.is_empty(), "{:?}", made.conflicts);
    let doc = made.doc;
    let names: BTreeSet<&str> = doc.variables.values().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["Accent", "Ink", "Paper"].into());
    for name in ["Ink", "Paper"] {
        let shape = doc.nodes.values().find(|n| n.name == name).unwrap();
        assert_eq!(doc.variables[shape.variables.bindings.get("fills/0").unwrap()].name, name);
        assert!(doc.style_meta.values().any(|m| m.name == name));
        assert!(doc.comments.iter().any(|t| t.messages[0].text == name));
        assert!(doc.comments[0].messages.iter().any(|m| m.author == name));
    }
    assert_eq!(doc.styles.len(), 3);
}

#[test]
fn layouts_fit_after_a_merge() {
    let mut e = editor();
    let page = e.page();
    let row = frame(&mut e, page, 0., 0., 200., 60.);
    for _ in 0..2 {
        rect(&mut e, row, 0., 0., 30., 30.);
    }
    e.set_auto_layout(row, Some(vds_doc::AutoLayout { item_spacing: 10., ..Default::default() })).unwrap();
    let (mut a, mut b) = two(&e);
    a.insert(vds_doc::Node::rectangle(NodeId(0), vds_doc::Rect::new(0., 0., 30., 30.)), row, Some(0)).unwrap();
    b.insert(vds_doc::Node::rectangle(NodeId(0), vds_doc::Rect::new(0., 0., 50., 30.)), row, None).unwrap();
    let made = merge(&e.doc, &a.doc, &b.doc, &none());
    assert!(made.conflicts.is_empty(), "{:?}", made.conflicts);
    let places: Vec<f32> = made.doc.nodes[&row].children.iter().map(|c| made.doc.nodes[c].transform.tx).collect();
    assert_eq!(places, [0., 40., 80., 120.]);
}

#[test]
fn a_comparison_reads_like_sentences() {
    let mut e = editor();
    let page = e.page();
    let f = frame(&mut e, page, 0., 0., 300., 300.);
    let (r, t, gone) = (rect(&mut e, f, 1., 1., 5., 5.), text(&mut e, f, "Old"), rect(&mut e, page, 0., 0., 9., 9.));
    let mut b = Editor::open(e.doc.clone());
    b.edit_nodes(&[r], |n| n.fills = vec![Paint::solid(Color::rgb(255, 0, 0))]).unwrap();
    b.set_text(t, "New").unwrap();
    b.nudge(&[f], 10., 0.).unwrap();
    b.delete(&[gone]).unwrap();
    let card = frame(&mut b, page, 0., 0., 10., 10.);
    rect(&mut b, card, 0., 0., 1., 1.);
    let diff = compare(&e.doc, &b.doc);
    let text = diff.text();
    assert!(diff.related);
    for line in [
        "Page \"Page 1\"\n",
        &format!("Moved frame \"Frame 1\" ({}): x 0 to 10.", f.0),
        "fill #D9D9D9 to #FF0000",
        "text \"Old\" to \"New\"",
        "Added frame",
        "with 1 layer inside",
        "Removed rectangle",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    assert_eq!(diff.changes.len(), 5, "{text}");
    assert!(outline(&b.doc).contains("text: \"New\""), "{}", outline(&b.doc));
    let other = Editor::open(start());
    assert!(!related(&b.doc, &other.doc) || compare(&b.doc, &other.doc).changes.len() > 5);
}

#[test]
fn the_commands_merge_files() {
    let dir = TempDir::new();
    let mut e = editor();
    let page = e.page();
    let r = rect(&mut e, page, 0., 0., 50., 50.);
    let (mut a, mut b) = two(&e);
    a.nudge(&[r], 5., 0.).unwrap();
    b.rename(r, "New").unwrap();
    let write = |name: &str, doc: &Document| {
        std::fs::write(dir.join(name), file::encode(doc).unwrap()).unwrap();
        dir.join(name).to_str().unwrap().to_string()
    };
    // Git names its files without an ending.
    let (base, ours, theirs) = (write("base", &e.doc), write("ours", &a.doc), write("theirs", &b.doc));
    let out = dir.join("out.vouydesign").to_str().unwrap().to_string();
    let run = |list: &[&str]| cli::run(cli::parse(list[0], &list[1..].iter().map(OsString::from).collect::<Vec<_>>())?);
    assert_eq!(run(&["merge", &base, &ours, &theirs, "-o", &out]).unwrap().1, 0);
    let made = file::load(out.as_ref()).unwrap().doc;
    assert_eq!((made.nodes[&r].name.as_str(), made.nodes[&r].transform.tx), ("New", 5.));
    assert!(run(&["merge", &base, &ours, &theirs, "-o", &out]).unwrap_err().contains("--overwrite"));
    a.rename(r, "Mine").unwrap();
    let ours = write("ours", &a.doc);
    let (text, code) = run(&["merge", &base, &ours, &theirs, "-o", &ours, "--overwrite"]).unwrap();
    assert!(code == 1 && text.contains("Conflicts: 1") && text.contains("\"Mine\" in ours"), "{text}");
    assert_eq!(file::load(ours.as_ref()).unwrap().doc.nodes[&r].name, "Mine");
    assert!(run(&["diff", &base, &theirs]).unwrap().0.contains("name \"Rectangle"));
    let json: Value = serde_json::from_str(&run(&["diff", &base, &theirs, "--json"]).unwrap().0).unwrap();
    assert_eq!((json["same_file"].as_bool(), json["changes"][0]["id"].as_u64()), (Some(true), Some(r.0)));
    assert!(run(&["diff", "--text", &theirs]).unwrap().0.contains("Rectangle \"New\""));
    assert!(run(&["git-setup"]).unwrap().0.contains("*.vouydesign diff=vouydesign merge=vouydesign"));
    // Both sides added the file, and Git gives an empty one as the earlier version.
    std::fs::write(&base, "").unwrap();
    let before = std::fs::read(&ours).unwrap();
    assert!(run(&["merge", &base, &ours, &theirs, "-o", &ours, "--overwrite"]).unwrap_err().contains("one earlier version"));
    assert_eq!(std::fs::read(&ours).unwrap(), before);
    for wrong in [&["diff", "a"][..], &["diff", "a", "b", "--x"], &["merge", "a", "b", "c"], &["merge", "a", "b", "-o", "c"], &["git-setup", "x"]] {
        assert!(cli::parse(wrong[0], &wrong[1..].iter().map(OsString::from).collect::<Vec<_>>()).is_err(), "{wrong:?}");
    }
}
