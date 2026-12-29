//! Editing at a moment of the animation, and what copies, instances and arrows do with it.

use std::collections::BTreeMap;
use std::fmt::Debug;

use serde_json::Value;
use vouy_design_core::doc::motion::{AnimProperty as P, AnimValue as V};
use vouy_design_core::doc::*;
use vouy_design_core::ops::arrows::ArrowLook;
use vouy_design_core::ops::{Placement, Pose, Write};
use vouy_design_core::render::{TileBudget, TileCache, Viewport};
use vouy_design_core::review::{Finding, Fix, Kind};
use vouy_design_core::{EditResult, Editor, blocks, site};

fn json(e: &Editor) -> Value {
    let mut v = serde_json::to_value(&e.doc).unwrap();
    v.as_object_mut().unwrap().remove("next_id");
    v
}

fn differences(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                differences(&format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().for_each(|(i, (p, q))| differences(&format!("{path}[{i}]"), p, q, out));
        }
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-2 => {}
        _ if a == b => {}
        _ => out.push(format!("{path}: {a} at rest, {b} at the moment")),
    }
}

fn frame(e: &mut Editor, parent: NodeId, x: f32, y: f32, w: f32, h: f32) -> NodeId {
    e.insert(Node::frame(NodeId(0), Rect::new(x, y, w, h)), parent, None).unwrap()
}

fn rect(e: &mut Editor, parent: NodeId, x: f32, y: f32, w: f32, h: f32) -> NodeId {
    e.insert(Node::rectangle(NodeId(0), Rect::new(x, y, w, h)), parent, None).unwrap()
}

fn at(time_ms: f32, record: bool) -> Option<Pose> {
    Some(Pose { time_ms, record })
}

fn place(e: &Editor, id: NodeId) -> (f32, f32) {
    let t = e.node(id).unwrap().transform;
    (t.tx, t.ty)
}

fn tracks(e: &Editor, id: NodeId) -> Vec<P> {
    e.node(id).unwrap().motion.tracks.iter().map(|t| t.property).collect()
}

fn point(x: f32, y: f32) -> V {
    V::Vec2(Vec2::new(x, y))
}

struct Scene {
    e: Editor,
    page: NodeId,
    frame: NodeId,
    a: NodeId,
    b: NodeId,
    text: NodeId,
    /// Holds `a` and `b` in a row.
    row: NodeId,
}

fn scene() -> Scene {
    let mut e = Editor::blank("t");
    let page = e.page();
    let frame = frame(&mut e, page, 0., 0., 400., 400.);
    let a = rect(&mut e, frame, 10., 20., 60., 40.);
    let b = rect(&mut e, frame, 100., 25., 60., 40.);
    let text = e.insert(Node::text(NodeId(0), Rect::new(10., 200., 0., 0.), "Hello", Default::default()), frame, None).unwrap();
    let row = e.wrap_in_auto_layout(&[a, b]).unwrap();
    e.add_preset(&[a, text], "Rise", 0).unwrap();
    e.select([]);
    Scene { e, page, frame, a, b, text, row }
}

/// Runs a command at rest and at the first moment. Both have to leave the same document.
fn same<T: Debug>(name: &str, chosen: impl Fn(&Scene) -> Vec<NodeId>, op: impl Fn(&mut Scene) -> EditResult<T>) {
    let [rest, posed] = [None, at(0., true)].map(|pose| {
        let mut s = scene();
        let ids = chosen(&s);
        s.e.select(ids);
        s.e.set_pose(pose);
        let before = json(&s.e);
        let done = op(&mut s).map(|v| format!("{v:?}")).map_err(|e| e.to_string());
        assert_eq!(s.e.pose(), pose, "{name}");
        let after = json(&s.e);
        s.e.undo().unwrap();
        assert_eq!(json(&s.e), before, "{name}");
        (done, after)
    });
    assert_eq!(rest.0, posed.0, "{name}");
    let mut out = Vec::new();
    differences("", &rest.1, &posed.1, &mut out);
    assert!(out.is_empty(), "{name}: {out:#?}");
}

fn finding(id: NodeId, fix: Fix) -> [Finding; 1] {
    [Finding { kind: Kind::Alignment, message: String::new(), ids: vec![id], fix: Some(fix) }]
}

#[test]
fn copies_and_repairs_come_from_the_resting_design() {
    same("duplicate", |s| vec![s.text], |s| s.e.duplicate(&[s.text], Vec2::new(5., 5.)));
    same("repeat", |s| vec![s.text], |s| s.e.repeat(&[s.text], 2, 1, Vec2::new(5., 5.)));
    same("set_repeat", |s| vec![s.row], |s| s.e.set_repeat(s.row, 4, 4));
    same("move_to", |s| vec![s.text], |s| s.e.move_to(&[s.text], s.page, usize::MAX));
    same("swap", |s| vec![s.text], |s| s.e.swap_layers(s.text, s.row));
    same("group", |s| vec![s.text], |s| s.e.group(&[s.text]));
    same("delete", |s| vec![s.text], |s| s.e.delete(&[s.text]));
    same("duplicate_page", |_| vec![], |s| s.e.duplicate_page(s.page));
    same("join", |s| vec![s.text], |s| s.e.join_layers(&[s.text, s.b], &ArrowLook::default()));
    same("section", |s| vec![s.frame], |s| s.e.section_around(&[s.frame]));
    same("block", |s| vec![s.frame], |s| s.e.add_block(blocks::find("faq").unwrap()).map(|_| ()));
    same("rename", |s| vec![s.text], |s| s.e.rename(s.text, "Name"));
    let component = |s: &mut Scene| {
        let (frame, page) = (s.frame, s.page);
        s.e.one_step(|e| {
            let c = e.create_component(frame)?;
            let i = e.create_instance(c, page, Vec2::new(600., 0.))?;
            let inside = e.node(i)?.children[0];
            e.set_visible(&[inside], false)?;
            e.reset_instance(&[i])?;
            e.detach(&[i])
        })
    };
    same("component", |s| vec![s.row], component);
    same("move", |_| vec![], |s| s.e.fix_findings(&finding(s.text, Fix::Move { dx: 6., dy: 0. })));
    same("at least", |_| vec![], |s| s.e.fix_findings(&finding(s.text, Fix::AtLeast { w: Some(80.), h: Some(80.) })));
    same("wrap", |_| vec![], |s| s.e.fix_findings(&finding(s.text, Fix::WrapText(20.))));
    same("markup", |_| vec![], |s| s.e.write_markup(&format!("<rect id={} name=\"x\"/>", s.b.0), Write::Patch, &BTreeMap::new()).map(|_| ()));
    let into = |s: &mut Scene| s.e.write_markup("<text>New</text>", Write::Into { parent: s.row, index: None }, &BTreeMap::new()).map(|_| ());
    same("markup into", |_| vec![], into);
}

#[test]
fn a_layout_at_a_moment_does_not_move_the_design() {
    for record in [true, false] {
        for time in [0., 90., 500.] {
            let mut s = scene();
            let (a, b, row) = (place(&s.e, s.a), place(&s.e, s.b), s.e.bounds(s.row));
            s.e.select([s.b]);
            s.e.set_pose(at(time, record));
            s.e.edit_nodes(&[s.b], |n| n.fills = vec![Paint::solid(Color::rgb(1, 2, 3))]).unwrap();
            assert_eq!((place(&s.e, s.a), place(&s.e, s.b), s.e.bounds(s.row)), (a, b, row));
            s.e.select([s.a]);
            s.e.edit_nodes(&[s.a], |n| (n.name, n.corner_radii) = ("Other".into(), [5.; 4])).unwrap();
            assert_eq!((place(&s.e, s.a), s.e.bounds(s.row)), (a, row));
            assert!(!tracks(&s.e, s.a).contains(&P::Position));
        }
    }
}

#[test]
fn a_wider_layer_moves_its_neighbours_in_the_design() {
    let mut s = scene();
    let b = place(&s.e, s.b);
    s.e.select([s.a]);
    s.e.set_pose(at(0., false));
    s.e.place(&[s.a], Placement { w: Some(90.), ..Default::default() }).unwrap();
    assert_eq!(place(&s.e, s.a), (0., 0.));
    assert_eq!(place(&s.e, s.b), (b.0 + 30., b.1));
    // Recorded, the width is a key and the design stays.
    s.e.set_pose(at(500., true));
    s.e.place(&[s.a], Placement { w: Some(200.), ..Default::default() }).unwrap();
    assert_eq!(tracks(&s.e, s.a), [P::Width]);
    assert_eq!((s.e.node(s.a).unwrap().size.x, place(&s.e, s.b)), (90., (b.0 + 30., b.1)));
}

#[test]
fn a_group_around_an_animated_layer_stays() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let [a, b] = [10., 100.].map(|x| rect(&mut e, page, x, 20., 60., 40.));
    let group = e.group(&[a, b]).unwrap();
    e.add_preset(&[a], "Rise", 0).unwrap();
    let was = [a, b, group].map(|id| e.bounds(id));
    e.set_pose(at(0., true));
    for id in [a, b] {
        e.select([id]);
        e.edit_nodes(&[id], |n| n.corner_radii = [5.; 4]).unwrap();
    }
    assert_eq!([a, b, group].map(|id| e.bounds(id)), was);
    assert!(!tracks(&e, a).contains(&P::Position) && !tracks(&e, b).contains(&P::Position));
    e.nudge(&[b], 30., 0.).unwrap();
    assert_eq!([a, b, group].map(|id| e.bounds(id)), was);
    assert!(tracks(&e, b).contains(&P::Position));
}

#[test]
fn the_size_of_a_text_follows_its_words() {
    for record in [true, false] {
        let mut s = scene();
        let large = |n: &mut Node| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.style.font_size = 40.;
            }
        };
        let id = s.text;
        s.e.select([id]);
        s.e.set_pose(at(0., record));
        s.e.edit_nodes(&[id], large).unwrap();
        let mut rest = scene();
        rest.e.edit_nodes(&[id], large).unwrap();
        assert_eq!(s.e.node(id).unwrap().size, rest.e.node(id).unwrap().size);
        assert!(tracks(&s.e, id).is_empty());
    }
}

#[test]
fn a_duplicate_takes_its_path_along() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let a = rect(&mut e, page, 10., 20., 60., 40.);
    e.set_key(a, P::Position, 0, None, None).unwrap();
    let copy = e.duplicate(&[a], Vec2::new(100., 0.)).unwrap()[0];
    assert_eq!(e.node(copy).unwrap().motion.tracks[0].keys[0].value, point(110., 20.));
}

/// An arrow in a frame that joins two boxes of it.
fn joined(e: &mut Editor) -> (NodeId, NodeId, NodeId, NodeId) {
    let page = e.page();
    let f = frame(e, page, 0., 0., 400., 100.);
    let a = rect(e, f, 5., 5., 60., 60.);
    let b = rect(e, f, 305., 5., 60., 60.);
    let arrow = e.join_layers(&[a, b], &ArrowLook::default()).unwrap()[0];
    e.move_to(&[arrow], f, usize::MAX).unwrap();
    (f, a, b, arrow)
}

fn ends(e: &Editor, id: NodeId) -> [Option<NodeId>; 2] {
    let c = e.arrow_of(id).unwrap();
    [c.start.node, c.end.node]
}

/// Arrows whose stored place is not where their layers are.
fn stale(e: &Editor) -> Vec<NodeId> {
    let off = |n: &&Node| {
        connector_geometry(&e.doc, n.id).is_some_and(|g| {
            let mut now = (*n).clone();
            g.apply(&mut now);
            let far = |a: Vec2, b: Vec2| (a.x - b.x).abs() + (a.y - b.y).abs() > 0.1;
            let moved = far(Vec2::new(now.transform.tx, now.transform.ty), Vec2::new(n.transform.tx, n.transform.ty));
            moved || far(now.size, n.size)
        })
    };
    e.doc.nodes.values().filter(off).map(|n| n.id).collect()
}

#[test]
fn an_arrow_in_an_instance_joins_the_layers_there() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let (f, a, b, arrow) = joined(&mut e);
    let main = e.create_component(f).unwrap();
    let i = e.create_instance(main, page, Vec2::new(0., 300.)).unwrap();
    let kids = e.node(i).unwrap().children.clone();
    assert_eq!(ends(&e, kids[2]), [Some(kids[0]), Some(kids[1])]);
    e.nudge(&[b], 0., 20.).unwrap();
    assert_eq!(ends(&e, kids[2]), [Some(kids[0]), Some(kids[1])]);
    assert_eq!(stale(&e), []);
    // What the main component joins later is joined in the instance too.
    let d = rect(&mut e, f, 150., 60., 20., 20.);
    e.move_arrow_end(arrow, false, vouy_design_core::ops::arrows::ArrowTo::Layer(d)).unwrap();
    let kids = e.node(i).unwrap().children.clone();
    let copy = |of: NodeId| kids.iter().copied().find(|k| e.node(*k).unwrap().component.source == Some(of));
    assert_eq!(ends(&e, copy(arrow).unwrap()), [copy(a), copy(d)]);
    assert_eq!(stale(&e), []);
    let drawn = copy(arrow).unwrap();
    let before = ends(&e, drawn);
    e.detach(&[i]).unwrap();
    assert_eq!(ends(&e, drawn), before);
}

#[test]
fn arrows_follow_components_and_variables() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let f = frame(&mut e, page, 0., 0., 100., 60.);
    let r = rect(&mut e, f, 5., 5., 20., 20.);
    let far = rect(&mut e, page, 700., 0., 100., 60.);
    let main = e.create_component(f).unwrap();
    let i = e.create_instance(main, page, Vec2::new(300., 0.)).unwrap();
    e.join_layers(&[i, far], &ArrowLook::default()).unwrap();
    let inner = e.node(i).unwrap().children[0];
    e.join_layers(&[inner, far], &ArrowLook::default()).unwrap();
    let before = json(&e);
    e.place(&[main], Placement { w: Some(200.), h: Some(160.), ..Default::default() }).unwrap();
    assert_eq!(stale(&e), []);
    e.undo().unwrap();
    assert_eq!(json(&e), before);
    e.nudge(&[r], 0., 30.).unwrap();
    assert_eq!(stale(&e), []);
    let c = e.add_variable_collection("C").unwrap();
    let v = e.add_variable(&c, "w", VariableKind::Number, Some(VariableValue::Number(100.))).unwrap();
    e.bind(&[far], "width", &v).unwrap();
    let mode = e.doc.variable_collections[&c].default_mode.clone();
    let last = rect(&mut e, page, 1200., 0., 50., 50.);
    e.join_layers(&[far, last], &ArrowLook::default()).unwrap();
    e.set_variable(&v, &mode, VariableValue::Number(300.)).unwrap();
    assert_eq!(stale(&e), []);
}

#[test]
fn an_arrow_to_an_animated_layer_is_drawn_again() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let a = rect(&mut e, page, 0., 0., 100., 60.);
    let b = rect(&mut e, page, 700., 0., 100., 60.);
    let arrow = e.join_layers(&[a, b], &ArrowLook::default()).unwrap()[0];
    e.set_key(b, P::Position, 0, Some(point(700., 0.)), None).unwrap();
    e.set_key(b, P::Position, 500, Some(point(700., 500.)), None).unwrap();
    let before = json(&e);
    let mut cache = TileCache::new();
    let view = Viewport { offset: Vec2::new(-50., -50.), zoom: 0.8, dpr: 1. };
    for time in [0., 100., 300., 500.] {
        let stored = e.show_at(time);
        let (page, rev) = (e.page(), e.rev());
        let draw = |cache: &mut TileCache| cache.render_tiles(&e.doc, page, &view, (1100, 700), rev, TileBudget::unlimited());
        let (kept, fresh) = (draw(&mut cache), draw(&mut TileCache::new()));
        for t in &kept.tiles {
            let other = fresh.tiles.iter().find(|u| u.key == t.key).unwrap();
            assert!(t.pixmap.data().iter().zip(other.pixmap.data()).all(|(x, y)| x.abs_diff(*y) <= 8), "at {time}");
        }
        assert_eq!(stale(&e), []);
        e.put_back(stored);
    }
    assert!(e.node(arrow).is_ok());
    assert_eq!(json(&e), before);
}

#[test]
fn an_instance_is_animated_where_it_is() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let f = frame(&mut e, page, 1000., 0., 400., 300.);
    rect(&mut e, f, 10., 10., 60., 60.);
    e.set_site_page(f, Some(SitePage { slug: "about".into(), title: "About".into(), ..Default::default() })).unwrap();
    e.set_key(f, P::Position, 0, Some(point(1000., 0.)), None).unwrap();
    e.set_key(f, P::Position, 500, Some(point(1000., 400.)), None).unwrap();
    let main = e.create_component(f).unwrap();
    let i = e.create_instance(main, page, Vec2::new(0., 900.)).unwrap();
    let k = e.create_instance(main, page, Vec2::new(0., 1900.)).unwrap();
    let stored = e.show_at(0.);
    assert_eq!(e.bounds(i), Some(Rect::new(0., 900., 400., 300.)));
    e.put_back(stored);
    e.detach(&[i, k]).unwrap();
    assert!([i, k].iter().all(|id| e.node(*id).unwrap().site.is_none()), "only the main component has the address");
    assert!(site::pages(&e.doc).is_empty());
}

#[test]
fn layers_in_instances_move_like_the_ones_of_the_main_component() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let f = frame(&mut e, page, 0., 0., 400., 300.);
    let r = rect(&mut e, f, 10., 10., 60., 60.);
    let main = e.create_component(f).unwrap();
    let i = e.create_instance(main, page, Vec2::new(0., 900.)).unwrap();
    let k = e.node(i).unwrap().children[0];
    e.add_preset(&[r], "Rise", 0).unwrap();
    e.set_key(r, P::Position, 500, Some(point(200., 10.)), None).unwrap();
    assert_eq!(e.node(k).unwrap().motion, e.node(r).unwrap().motion);
    e.add_preset(&[main], "Pop", 0).unwrap();
    assert!(e.node(i).unwrap().motion.is_empty(), "the instance itself has its own");
    // A layer that was moved in the instance goes its way from there.
    e.nudge(&[k], 0., 50.).unwrap();
    e.add_preset(&[r], "Pop", 0).unwrap();
    assert_eq!(e.node(k).unwrap().motion.clips, e.node(r).unwrap().motion.clips);
    assert_eq!(e.node(k).unwrap().motion.tracks[0].keys[0].value, point(200., 60.));
    // Nothing is recorded there, so a later change of the main component takes nothing away.
    e.select([k]);
    e.set_pose(at(900., true));
    e.edit_nodes(&[k], |n| n.opacity = 0.5).unwrap();
    assert!(!tracks(&e, k).contains(&P::Opacity));
    assert_eq!(e.node(k).unwrap().opacity, 0.5);
}

#[test]
fn an_earlier_version_is_not_in_the_file_yet() {
    let mut e = Editor::blank("now");
    e.replace_with(Editor::blank("from disk").doc).unwrap();
    assert!(!e.is_dirty());
    e.restore(Editor::blank("old").doc).unwrap();
    assert!(e.is_dirty() && e.doc.name == "old");
    e.undo().unwrap();
    assert!(!e.is_dirty() && e.doc.name == "from disk");
}
