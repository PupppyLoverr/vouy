//! Agents propose changes, a person goes on working, and both are put together.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::adopt::{Clash, Merged, merge};
use vouy_design_core::doc::{Document, NodeId, Vec2};
use vouy_design_core::proposals::{Proposals, State};
use vouy_design_core::showing::{Showing, Sign, showing};
use vouy_design_core::tools::Tools;
use vouy_design_core::{Editor, file};

const FILE: &str = "a.vouydesign";

struct Work {
    desk: Desk,
    tools: Tools,
}

impl Work {
    /// A page with a frame "Card" that holds "Title", and a rectangle "Box" beside it.
    fn new(name: &str) -> Self {
        let desk = Desk::new(name);
        let tools = desk.tools();
        let work = Self { desk, tools };
        work.fine("design_create", json!({}));
        work.fine(
            "design_batch",
            json!({"steps": [
                {"op": "add", "kind": "frame", "name": "Card", "as": "card", "w": 200, "h": 100},
                {"op": "add", "kind": "text", "name": "Title", "parent": "$card", "text": "Hello"},
                {"op": "add", "kind": "rectangle", "name": "Box", "x": 300, "w": 50, "h": 50, "fill": "#FF0000"}
            ]}),
        );
        work
    }

    fn call(&self, tool: &str, mut args: Value) -> Result<Value, String> {
        args["file"] = json!(FILE);
        self.tools.call(tool, &args).unwrap().map(|r| r.data).map_err(|e| e.0)
    }

    fn fine(&self, tool: &str, args: Value) -> Value {
        self.call(tool, args).unwrap_or_else(|e| panic!("{tool}: {e}"))
    }

    fn path(&self) -> PathBuf {
        self.desk.root().join(FILE)
    }

    fn doc(&self) -> Document {
        Editor::open(file::load(&self.path()).unwrap().doc).doc
    }

    fn store(&self) -> Proposals {
        Proposals::of(&self.desk.dir, &self.path())
    }

    fn begin(&self, title: &str) -> u32 {
        self.fine("design_propose", json!({"action": "begin", "title": title}))["number"].as_u64().unwrap() as u32
    }

    fn finish(&self, number: u32) -> Value {
        self.fine("design_propose", json!({"action": "finish", "number": number}))
    }

    fn accept(&self, number: u32, mine: &Document, take: &[String]) -> Merged {
        let (base, copy) = self.store().load(number).unwrap();
        let merged = merge(&base, mine, &copy, &take.iter().cloned().collect::<BTreeSet<_>>()).unwrap();
        file::decode(&file::encode(&merged.doc).unwrap()).unwrap();
        merged
    }
}

fn named(doc: &Document, name: &str) -> NodeId {
    doc.nodes.iter().find(|(_, n)| n.name == name).unwrap_or_else(|| panic!("no layer {name}")).0.to_owned()
}

fn has(doc: &Document, name: &str) -> bool {
    doc.nodes.values().any(|n| n.name == name)
}

fn words(doc: &Document, name: &str) -> String {
    doc.nodes[&named(doc, name)].kind.any_text().unwrap().content.clone()
}

fn edit(doc: Document, f: impl FnOnce(&mut Editor)) -> Document {
    let mut e = Editor::open(doc);
    f(&mut e);
    e.doc
}

#[test]
fn a_proposal_leaves_the_file_alone_until_it_is_accepted() {
    let w = Work::new("propose");
    let before = std::fs::read(w.path()).unwrap();
    let n = w.begin("  Blue\nbox ");
    assert!(w.call("design_propose", json!({"action": "finish", "number": n})).unwrap_err().contains("changes nothing yet"));
    let id = named(&w.doc(), "Box").0;
    let done = w.fine("design_update", json!({"proposal": n, "ids": [id], "fill": "#0000FF"}));
    assert_eq!(done["proposal"], n);
    w.fine("design_write", json!({"proposal": n, "markup": "<col name=New w=100 h=100/>"}));
    assert_eq!(w.fine("design_read", json!({"proposal": n, "name": "New"}))["total"], 1);
    assert_eq!(w.fine("design_read", json!({"name": "New"}))["total"], 0);
    assert_eq!(std::fs::read(w.path()).unwrap(), before);

    let told = w.finish(n);
    assert_eq!((&told["title"], &told["count"]), (&json!("Blue box"), &json!(2)), "{told}");
    assert!(w.call("design_update", json!({"proposal": n, "ids": [id], "fill": "#00FF00"})).unwrap_err().contains("reopen"));
    assert!(w.call("design_undo", json!({"proposal": n})).unwrap_err().contains("reopen"));

    let merged = w.accept(n, &w.doc(), &[]);
    assert!(merged.conflicts.is_empty() && has(&merged.doc, "New"));
    assert_eq!(std::fs::read(w.path()).unwrap(), before);
}

#[test]
fn undo_and_revisions_work_inside_a_proposal() {
    let w = Work::new("inside");
    let n = w.begin("Try");
    let first = w.fine("design_add", json!({"proposal": n, "kind": "frame", "name": "One"}))["revision"].clone();
    w.fine("design_add", json!({"proposal": n, "kind": "frame", "name": "Two", "expect_revision": first}));
    assert!(w.call("design_add", json!({"proposal": n, "kind": "frame", "expect_revision": first})).is_err());
    w.fine("design_undo", json!({"proposal": n}));
    let (_, copy) = w.store().load(n).unwrap();
    assert!(has(&copy, "One") && !has(&copy, "Two"));
    assert!(w.call("design_read", json!({"proposal": n + 1})).unwrap_err().contains("no proposal"));
    assert!(w.call("design_create", json!({"proposal": n})).unwrap_err().contains("proposal"));
    for bad in [json!({"action": "begin"}), json!({"action": "finish"}), json!({"action": "list", "number": 1}), json!({"action": "list", "title": "x"})] {
        assert!(w.call("design_propose", bad).is_err());
    }
}

#[test]
fn what_both_changed_is_named_and_the_person_wins_unless_asked() {
    let w = Work::new("clash");
    let n = w.begin("Words");
    let (title, block) = (named(&w.doc(), "Title"), named(&w.doc(), "Box"));
    w.fine("design_update", json!({"proposal": n, "ids": [title.0], "text": "Agent"}));
    w.fine("design_update", json!({"proposal": n, "ids": [block.0], "x": 400}));
    w.finish(n);
    let mine = edit(w.doc(), |e| {
        e.edit_nodes(&[title], |n| n.kind.any_text_mut().unwrap().content = "Person".into()).unwrap();
        e.rename(named(&e.doc, "Card"), "My card").unwrap();
    });

    let kept = w.accept(n, &mine, &[]);
    let [conflict] = kept.conflicts.as_slice() else { panic!("{:?}", kept.conflicts) };
    assert_eq!((conflict.name.as_str(), conflict.layer, conflict.kind), ("Title", Some(title), Clash::BothChanged));
    assert_eq!(words(&kept.doc, "Title"), "Person");
    assert_eq!(kept.doc.nodes[&block].transform, w.store().load(n).unwrap().1.nodes[&block].transform);
    assert!(has(&kept.doc, "My card"));

    let taken = w.accept(n, &mine, std::slice::from_ref(&conflict.key));
    assert_eq!(words(&taken.doc, "Title"), "Agent");
    assert!(has(&taken.doc, "My card") && taken.conflicts.len() == 1);
}

#[test]
fn removed_on_one_side_and_changed_on_the_other() {
    let w = Work::new("removed");
    let n = w.begin("Tidy");
    let (card, title, block) = (named(&w.doc(), "Card"), named(&w.doc(), "Title"), named(&w.doc(), "Box"));
    w.fine("design_arrange", json!({"proposal": n, "action": "delete", "ids": [card.0]}));
    w.fine("design_update", json!({"proposal": n, "ids": [block.0], "fill": "#00FF00"}));
    w.finish(n);

    // Nobody touched the card, so it goes.
    assert!(!has(&w.accept(n, &w.doc(), &[]).doc, "Title"));

    let mine = edit(w.doc(), |e| {
        e.edit_nodes(&[title], |n| n.opacity = 0.5).unwrap();
        e.delete(&[block]).unwrap();
    });
    let kept = w.accept(n, &mine, &[]);
    let found: Vec<_> = kept.conflicts.iter().map(|c| (c.name.as_str(), c.kind)).collect();
    assert_eq!(found, [("Card", Clash::RemovedThere), ("Box", Clash::RemovedHere)]);
    assert!(has(&kept.doc, "Card") && has(&kept.doc, "Title") && !has(&kept.doc, "Box"));

    let keys: Vec<String> = kept.conflicts.iter().map(|c| c.key.clone()).collect();
    let taken = w.accept(n, &mine, &keys);
    assert!(!has(&taken.doc, "Card") && !has(&taken.doc, "Title") && has(&taken.doc, "Box"));
}

#[test]
fn two_agents_keep_each_others_work() {
    let w = Work::new("two");
    let (a, b) = (w.begin("Header"), w.begin("Footer"));
    let card = named(&w.doc(), "Card").0;
    for (n, name, color) in [(a, "Header", "#111111"), (b, "Footer", "#222222")] {
        w.fine("design_add", json!({"proposal": n, "kind": "rectangle", "name": name, "parent": card, "w": 20, "h": 20}));
        let made = w.fine("design_variables", json!({"proposal": n, "action": "add_collection", "name": name}));
        let collection = made["collection"].clone();
        w.fine("design_variables", json!({"proposal": n, "action": "add", "collection": collection, "name": "ink", "type": "color", "value": color}));
    }
    w.finish(a);
    w.finish(b);
    let first = w.accept(a, &w.doc(), &[]);
    assert!(first.conflicts.is_empty(), "{:?}", first.conflicts);
    // The person adds something after the first one, with new numbers.
    let mine = edit(first.doc, |e| {
        let at = e.page();
        e.insert(vouy_design_core::doc::Node::ellipse(NodeId(0), vouy_design_core::doc::Rect::new(0., 0., 9., 9.)), at, None).unwrap();
    });
    let both = w.accept(b, &mine, &[]);
    assert!(both.conflicts.is_empty(), "{:?}", both.conflicts);
    assert!(has(&both.doc, "Header") && has(&both.doc, "Footer"));
    assert_eq!(both.doc.nodes[&NodeId(card)].children.len(), 3);
    assert_eq!((both.doc.variables.len(), both.doc.variable_collections.len()), (2, 2));
    assert_eq!(both.doc.nodes.len(), w.doc().nodes.len() + 3);
}

#[test]
fn rows_added_on_both_sides_do_not_lie_on_each_other() {
    let w = Work::new("rows");
    w.fine("design_write", json!({"markup": "<col name=List w=200 gap=10><rect name=A w=100 h=20/></col>"}));
    let list = named(&w.doc(), "List");
    let n = w.begin("Row");
    w.fine("design_write", json!({"proposal": n, "parent": list.0, "markup": "<rect name=B w=100 h=20/>"}));
    w.fine("design_write", json!({"parent": list.0, "markup": "<rect name=C w=100 h=20/>"}));
    let merged = w.accept(n, &w.doc(), &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.doc.nodes[&list].size.y, 80.);
    let e = Editor::open(merged.doc);
    let tops: BTreeSet<i32> = ["A", "B", "C"].iter().map(|n| e.bounds(named(&e.doc, n)).unwrap().y as i32).collect();
    assert_eq!(tops.len(), 3);

    // One side makes the first row taller, the other one the second.
    let sized = |doc: &Document, name: &str| edit(doc.clone(), |e| assert!(e.edit_nodes(&[named(&e.doc, name)], |n| n.size.y = 50.).unwrap()));
    let both = merge(&e.doc, &sized(&e.doc, "A"), &sized(&e.doc, "B"), &BTreeSet::new()).unwrap();
    assert_eq!((both.conflicts.len(), both.doc.nodes[&list].size.y), (0, 140.));
}

#[test]
fn a_size_that_the_person_gave_in_a_layout_is_not_lost() {
    let w = Work::new("sizes");
    w.fine("design_write", json!({"markup": "<col name=List w=200 gap=10><rect name=A w=100 h=20/><rect name=B w=100 h=20/></col>"}));
    let base = w.doc();
    let (list, a) = (named(&base, "List"), named(&base, "A"));
    let faded = |id: NodeId| edit(base.clone(), move |e| assert!(e.edit_nodes(&[id], |n| n.opacity = 0.5).unwrap()));
    let taller = edit(base.clone(), |e| assert!(e.edit_nodes(&[a], |n| n.size.y = 50.).unwrap()));

    let both = merge(&base, &taller, &faded(a), &BTreeSet::new()).unwrap();
    assert_eq!((both.conflicts.len(), both.doc.nodes[&a].size.y), (1, 50.));

    // The list fits its rows, so its size is nobody's change.
    for (mine, copy) in [(&taller, &faded(list)), (&faded(list), &taller)] {
        let both = merge(&base, mine, copy, &BTreeSet::new()).unwrap();
        assert!(both.conflicts.is_empty(), "{:?}", both.conflicts);
        assert_eq!((both.doc.nodes[&list].size.y, both.doc.nodes[&list].opacity), (80., 0.5));
    }
}

#[test]
fn a_reopened_proposal_can_be_accepted_again() {
    let w = Work::new("again");
    let n = w.begin("Dot");
    let dot = w.fine("design_add", json!({"proposal": n, "kind": "ellipse", "name": "Dot"}));
    let id = NodeId(dot["ids"][0].as_u64().or_else(|| dot["id"].as_u64()).unwrap_or_else(|| panic!("{dot}")));
    w.finish(n);
    let mine = edit(w.accept(n, &w.doc(), &[]).doc, |e| e.rename(id, "My dot").unwrap());
    w.store().turn(n, &[State::Ready], State::Accepted).unwrap();
    w.fine("design_propose", json!({"action": "reopen", "number": n}));
    w.fine("design_update", json!({"proposal": n, "ids": [id.0], "opacity": 0.5}));
    w.finish(n);
    let kept = w.accept(n, &mine, &[]);
    assert_eq!((kept.conflicts.len(), kept.doc.nodes[&id].name.as_str(), kept.doc.nodes[&id].opacity), (1, "My dot", 1.));
    let taken = w.accept(n, &mine, &[kept.conflicts[0].key.clone()]);
    assert_eq!((taken.doc.nodes[&id].name.as_str(), taken.doc.nodes[&id].opacity), ("Dot", 0.5));
}

#[test]
fn nothing_points_to_a_variable_that_is_gone() {
    let w = Work::new("dangling");
    let made = w.fine("design_variables", json!({"action": "add_collection", "name": "Theme"}));
    let collection = made["collection"].as_str().unwrap().to_string();
    w.fine("design_variables", json!({"action": "add", "collection": collection, "name": "ink", "type": "color", "value": "#111111"}));
    let base = w.doc();
    let copy = edit(base.clone(), |e| e.delete_variable_collection(&collection).unwrap());
    let mine = edit(base.clone(), |e| e.rename_variable_collection(&collection, "Mine").unwrap());
    let both = merge(&base, &mine, &copy, &BTreeSet::new()).unwrap();
    for c in both.doc.variable_collections.values() {
        assert!(c.variables.iter().all(|v| both.doc.variables.contains_key(v)));
    }
}

#[test]
fn layers_moved_into_each_other_are_refused() {
    let w = Work::new("cycle");
    w.fine("design_add", json!({"kind": "frame", "name": "Other", "x": 500}));
    let (card, other) = (named(&w.doc(), "Card"), named(&w.doc(), "Other"));
    let base = w.doc();
    let mine = edit(base.clone(), |e| e.move_to(&[card], other, 0).unwrap());
    let copy = edit(base.clone(), |e| e.move_to(&[other], card, 0).unwrap());
    assert!(merge(&base, &mine, &copy, &BTreeSet::new()).unwrap_err().contains("into each other"));
}

#[test]
fn a_crash_in_the_middle_loses_nothing_and_shows_nothing() {
    let w = Work::new("crash");
    let n = w.begin("Half done");
    w.fine("design_add", json!({"proposal": n, "kind": "frame", "name": "Kept"}));
    // The agent ends here. Another one finds the work and goes on.
    let again = Work { desk: Desk { dir: w.desk.dir.clone() }, tools: w.desk.tools() };
    let listed = again.fine("design_propose", json!({"action": "list"}));
    assert_eq!(listed["proposals"], json!([{"number": n, "title": "Half done", "state": "open"}]));
    assert_eq!(again.fine("design_read", json!({"proposal": n, "name": "Kept"}))["total"], 1);

    // A beginning that was cut off: the folder is there, the note is not.
    let folder = w.store().copy(n).parent().unwrap().with_file_name((n + 1).to_string());
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("base.vouydesign"), "{\"type\"").unwrap();
    assert_eq!(w.store().list().len(), 1);
    assert_eq!(w.begin("Next"), n + 2);

    // A damaged copy is an error, not a change.
    w.finish(n);
    std::fs::write(w.store().copy(n), "half").unwrap();
    assert!(w.store().load(n).is_err());
    std::mem::forget(again);
}

#[test]
fn a_rejected_proposal_can_be_improved() {
    let w = Work::new("reject");
    let n = w.begin("Idea");
    w.fine("design_add", json!({"proposal": n, "kind": "frame", "name": "Idea"}));
    assert!(w.store().turn(n, &[State::Ready], State::Accepted).is_err(), "only a finished one can be accepted");
    w.finish(n);
    w.store().turn(n, &[State::Ready], State::Rejected).unwrap();
    assert_eq!(w.fine("design_propose", json!({"action": "list"}))["proposals"][0]["state"], "rejected");
    assert!(!has(&w.doc(), "Idea"));
    assert_eq!(w.fine("design_read", json!({"proposal": n, "name": "Idea"}))["total"], 1);
    w.fine("design_propose", json!({"action": "reopen", "number": n}));
    w.fine("design_add", json!({"proposal": n, "kind": "frame", "name": "Better"}));
    w.finish(n);
    w.fine("design_propose", json!({"action": "withdraw", "number": n}));
    assert!(w.call("design_read", json!({"proposal": n})).unwrap_err().contains("withdrawn"));
    assert!(w.store().turn(n, &[State::Ready], State::Accepted).is_err());
}

#[test]
fn there_is_an_end_to_open_proposals() {
    let w = Work::new("many");
    for i in 0..vouy_design_core::proposals::MAX_OPEN {
        w.begin(&format!("{i}"));
    }
    assert!(w.call("design_propose", json!({"action": "begin", "title": "x"})).unwrap_err().contains("Withdraw one"));
}

#[test]
fn comments_for_agents_are_listed() {
    let w = Work::new("requests");
    let mut e = Editor::open(w.doc());
    let block = named(&e.doc, "Box");
    e.add_comment(Some(block), Vec2::new(5., 5.), "Ann", "@Agent make this round").unwrap();
    e.add_comment(None, Vec2::ZERO, "Ann", "Nice").unwrap();
    let old = e.add_comment(None, Vec2::ZERO, "Ann", "@agent done already").unwrap();
    e.resolve_thread(&old, true).unwrap();
    file::save_over(&w.path(), &file::encode(&e.doc).unwrap()).unwrap();
    let got = w.fine("design_propose", json!({"action": "requests"}));
    assert_eq!((&got["total"], &got["requests"][0]["layer"]), (&json!(1), &json!(block.0)));
    assert_eq!(got["requests"][0]["messages"][0], json!({"author": "Ann", "text": "@Agent make this round"}));
}

fn shows(file: &Path, active: bool) -> Showing {
    Showing {
        file: Showing::name_of(file),
        page: 1,
        page_name: "Page 1".into(),
        selection: vec![2],
        selected: 1,
        view: [0., 0., 10., 10.],
        zoom: 1.,
        unsaved: true,
        active,
    }
}

#[test]
fn tools_see_what_the_window_shows_while_it_is_open() {
    let w = Work::new("window");
    assert!(w.fine("design_read", json!({})).get("window").is_none());
    let mut sign = Sign::new(&w.desk.dir).unwrap();
    sign.show(shows(&w.path(), true)).unwrap();
    let mut other = Sign::new(&w.desk.dir).unwrap();
    other.show(shows(&w.desk.root().join("b.vouydesign"), true)).unwrap();
    let got = w.fine("design_read", json!({}))["window"].clone();
    assert_eq!((&got["selection"], &got["unsaved"], &got["page_name"]), (&json!([2]), &json!(true), &json!("Page 1")));
    drop(sign);
    assert!(w.fine("design_read", json!({})).get("window").is_none());

    // A crash leaves the file but not the lock.
    let left = w.desk.dir.join("windows").join("0123456789abcdef.json");
    std::fs::write(&left, serde_json::to_vec(&shows(&w.path(), true)).unwrap()).unwrap();
    assert_eq!(showing(&w.desk.dir, &w.path()), None);
    assert!(!left.exists());
}
