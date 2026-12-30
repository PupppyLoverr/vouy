//! Inputs and edits that once went wrong.

use std::time::{Duration, Instant};

use vouy_design_core::doc::{AutoLayout, Guide, GuideAxis, LayoutDirection, Node, NodeId, NodeKind, OverrideField, PropKind, PropValue, Rect, Sizing, Vec2};
use vouy_design_core::{Editor, file};

fn frame(e: &mut Editor, parent: NodeId, [x, y, w, h]: [f32; 4]) -> NodeId {
    e.insert(Node::frame(NodeId(0), Rect::new(x, y, w, h)), parent, None).unwrap()
}

fn text(e: &mut Editor, parent: NodeId, content: &str) -> NodeId {
    e.insert(Node::text(NodeId(0), Rect::default(), content, Default::default()), parent, None).unwrap()
}

fn hug(e: &mut Editor, id: NodeId) {
    let auto = AutoLayout {
        direction: LayoutDirection::Horizontal,
        padding: [10.; 4],
        item_spacing: 8.,
        primary_sizing: Sizing::Hug,
        counter_sizing: Sizing::Hug,
        ..Default::default()
    };
    e.set_auto_layout(id, Some(auto)).unwrap();
}

fn child(e: &Editor, id: NodeId, i: usize) -> NodeId {
    e.node(id).unwrap().children[i]
}

/// A set of two buttons whose labels are bound to one property.
fn buttons(e: &mut Editor) -> (NodeId, [NodeId; 2]) {
    let page = e.page();
    let button = frame(e, page, [0., 0., 50., 30.]);
    hug(e, button);
    text(e, button, "Go");
    let main = e.create_component(button).unwrap();
    let other = e.add_variant(main).unwrap();
    let set = e.node(main).unwrap().parent.unwrap();
    e.add_component_property(set, "Label", PropKind::Text, PropValue::Text("Go".into())).unwrap();
    for v in [main, other] {
        let label = child(e, v, 0);
        e.bind_property(label, OverrideField::Characters, Some("Label")).unwrap();
    }
    (set, [main, other])
}

fn fits(e: &Editor, button: NodeId) -> bool {
    (e.node(button).unwrap().size.x - e.node(child(e, button, 0)).unwrap().size.x - 20.).abs() < 0.5
}

#[test]
fn the_buttons_of_all_variants_fit_a_label_they_share() {
    let mut e = Editor::blank("t");
    let (_, [a, b]) = buttons(&mut e);
    let label = child(&e, a, 0);
    e.set_text(label, "Go to the shop").unwrap();
    assert!(e.node(a).unwrap().size.x > 90. && fits(&e, a));
    assert_eq!(e.node(child(&e, b, 0)).unwrap().size, e.node(label).unwrap().size);
    assert!(fits(&e, b), "{:?}", e.node(b).unwrap().size);
}

#[test]
fn renaming_a_variant_moves_nothing_in_its_instances() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let (_, [main, _]) = buttons(&mut e);
    let at = e.create_instance(main, page, Vec2::new(400., 0.)).unwrap();
    let label = child(&e, at, 0);
    e.set_text(label, "A much longer label").unwrap();
    let own = frame(&mut e, main, [0., 0., 20., 20.]);
    let shapes = |e: &Editor| {
        let mut out = Vec::new();
        e.doc.walk(at, |n, _| out.push((n.id, n.transform, n.size)));
        out
    };
    let before = shapes(&e);
    assert!(e.doc.get(own).is_some() && before.len() == 3);
    let name = e.node(main).unwrap().name.replace("Default", "Quiet");
    e.rename(main, &format!("{name}x")).unwrap();
    assert_eq!(shapes(&e), before);
}

#[test]
fn guides_and_comments_scale_with_their_frame() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let f = frame(&mut e, page, [100., 100., 200., 100.]);
    let inner = frame(&mut e, f, [20., 20., 50., 50.]);
    let guide = |frame, offset| Guide { axis: GuideAxis::X, offset, frame };
    e.add_guide(guide(Some(f), 40.)).unwrap();
    e.add_guide(guide(None, 70.)).unwrap();
    e.add_comment(Some(inner), Vec2::new(130., 130.), "a", "Here").unwrap();
    e.scale(&[f], 2., Vec2::ZERO).unwrap();
    let offsets: Vec<f32> = e.doc.guides[&page].iter().map(|g| g.offset).collect();
    assert_eq!(offsets, [80., 70.]);
    assert_eq!(e.thread_position(&e.doc.comments[0]), Vec2::new(160., 160.));
    e.undo().unwrap();
    assert_eq!((e.doc.guides[&page][0].offset, e.thread_position(&e.doc.comments[0])), (40., Vec2::new(130., 130.)));
}

#[test]
fn undo_goes_back_to_the_page_and_the_selection_of_the_change() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let a = frame(&mut e, page, [0., 0., 50., 50.]);
    let b = frame(&mut e, page, [90., 0., 50., 50.]);
    e.select([a, b]);
    let group = e.group(&[a, b]).unwrap();
    assert_eq!(e.selection(), [group]);
    e.undo().unwrap();
    assert_eq!(e.selection(), [a, b]);
    e.redo().unwrap();
    assert_eq!(e.selection(), [group]);
    e.delete(&[group]).unwrap();
    assert!(e.selection().is_empty());
    e.undo().unwrap();
    assert_eq!(e.selection(), [group]);

    e.rename(group, "Pair").unwrap();
    let state = e.state();
    let other = e.add_page(None).unwrap();
    e.set_page(other).unwrap();
    let c = frame(&mut e, other, [0., 0., 9., 9.]);
    e.undo().unwrap();
    assert!(e.doc.get(c).is_none() && e.page() == other);
    e.undo().unwrap();
    assert_eq!((e.state(), e.page()), (state, page));
    e.undo().unwrap();
    assert_eq!((e.page(), e.selection()), (page, &[group][..]));
}

#[test]
fn undo_shows_the_page_that_changed() {
    let mut e = Editor::blank("t");
    let first = e.page();
    let a = frame(&mut e, first, [0., 0., 50., 50.]);
    e.add_page(None).unwrap();
    e.set_page(first).unwrap();
    e.rename(a, "A").unwrap();
    let second = e.doc.pages[1];
    e.set_page(second).unwrap();
    e.undo().unwrap();
    assert_eq!(e.page(), first);
    e.set_page(second).unwrap();
    e.redo().unwrap();
    assert_eq!(e.page(), first);
}

#[test]
fn steps_are_joined_and_taken_back() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let a = frame(&mut e, page, [0., 0., 50., 50.]);
    let (before, steps) = (e.doc.nodes.clone(), e.steps());
    let state = e.state();
    let copy = e.duplicate(&[a], Vec2::ZERO).unwrap()[0];
    e.edit_nodes(&[copy], |n| n.transform.tx = 80.).unwrap();
    e.join_since(steps);
    assert_eq!(e.steps(), steps + 1);
    let after = e.doc.nodes.clone();
    e.undo().unwrap();
    assert_eq!(e.doc.nodes, before);
    e.redo().unwrap();
    assert_eq!(e.doc.nodes, after);
    e.take_back(steps).unwrap();
    assert_eq!((e.doc.nodes.clone(), e.state(), e.can_redo()), (before, state, false));
    e.undo().unwrap();
    assert!(e.doc.get(a).is_none());
}

#[test]
fn a_design_from_disk_replaces_the_open_one_as_one_step() {
    let mut e = Editor::blank("Mine");
    let page = e.page();
    frame(&mut e, page, [0., 0., 50., 50.]);
    let mine = e.doc.nodes.clone();
    let mut theirs = Editor::blank("Theirs");
    let on = theirs.page();
    let far = frame(&mut theirs, on, [500., 500., 70., 70.]);
    for name in ["Theirs", "Theirs again"] {
        theirs.doc.name = name.into();
        e.replace_with(theirs.doc.clone()).unwrap();
        assert!(!e.is_dirty() && !e.is_live() && e.doc.name == name);
    }
    assert!(e.node(far).is_ok());
    e.undo().unwrap();
    assert_eq!(e.doc.nodes, mine);
    assert!(e.is_dirty());
    e.redo().unwrap();
    assert!(e.doc.name == "Theirs again" && !e.is_dirty());
    // Work goes on from there as usual.
    e.edit_nodes(&[far], |n| n.opacity = 0.5).unwrap();
    e.undo().unwrap();
    e.undo().unwrap();
    assert_eq!(e.doc.nodes, mine);
}

#[test]
fn a_design_from_disk_takes_no_undone_step_of_the_one_before() {
    let mut e = Editor::blank("Mine");
    let mut theirs = Editor::blank("Theirs");
    let on = theirs.page();
    let old = frame(&mut theirs, on, [0., 0., 50., 50.]);
    e.replace_with(theirs.doc.clone()).unwrap();
    e.edit_nodes(&[old], |n| n.opacity = 0.5).unwrap();
    e.undo().unwrap();
    let mut later = Editor::blank("Later");
    let on = later.page();
    frame(&mut later, on, [90., 90., 10., 10.]);
    e.replace_with(later.doc.clone()).unwrap();
    assert!(!e.redo().unwrap());
    assert_eq!(e.doc.nodes, later.doc.nodes);
    e.undo().unwrap();
    assert_eq!(e.doc.nodes, theirs.doc.nodes);
}

#[test]
fn a_page_with_an_impossible_colour_can_be_saved_again() {
    let mut file = numbers();
    let page = file["document"]["pages"][0].to_string();
    *file.pointer_mut(&format!("/document/nodes/{page}/kind/Page/background/a")).unwrap() = 3e38.into();
    let doc = file::decode(&serde_json::to_vec(&file).unwrap()).unwrap();
    file::encode(&doc).unwrap();
}

#[test]
fn a_large_selection_is_read_quickly() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let root = frame(&mut e, page, [0., 0., 900., 900.]);
    let mut nodes = vec![Node::frame(NodeId(10_001), Rect::new(0., 0., 900., 900.))];
    nodes[0].children = (10_002..18_002).map(NodeId).collect();
    nodes.extend((10_002..18_002).map(|i| Node { parent: Some(NodeId(10_001)), ..Node::rectangle(NodeId(i), Rect::new(0., 0., 5., 5.)) }));
    let list = e.insert_tree(nodes, root, None).unwrap();
    let ids = e.node(list).unwrap().children.clone();
    e.select(ids.iter().copied());
    let from = Instant::now();
    for _ in 0..100 {
        assert_eq!(e.editable_selection().len(), 8000);
    }
    assert!(from.elapsed() < Duration::from_secs(1), "{:?}", from.elapsed());
}

#[test]
fn an_svg_whose_masks_copy_each_other_is_refused_at_once() {
    let mut svg = String::from(r##"<svg xmlns="http://www.w3.org/2000/svg" width="99" height="99"><mask id="m0"><rect width="9" height="9"/></mask>"##);
    for i in 1..17 {
        svg.push_str(&format!(r##"<mask id="m{i}" mask="url(#m{0})"><rect width="9" height="9" mask="url(#m{0})"/></mask>"##, i - 1));
    }
    svg.push_str(r##"<rect width="9" height="9" mask="url(#m16)"/></svg>"##);
    let mut e = Editor::blank("t");
    let page = e.page();
    let refused = e.import_svg(&svg, "masks", page, Vec2::ZERO);
    assert_eq!(refused.unwrap_err().to_string(), "The SVG cannot be read: it repeats its parts too often.");
}

#[test]
fn an_svg_with_many_circles_is_read_in_a_few_seconds() {
    let circles: String = (0..100_000).map(|i| format!(r#"<circle cx="{}" cy="{}" r="2"/>"#, i % 900, i / 900)).collect();
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="900" height="900">{circles}</svg>"#);
    let mut e = Editor::blank("t");
    let page = e.page();
    let from = Instant::now();
    let id = e.import_svg(&svg, "circles", page, Vec2::ZERO).unwrap();
    assert_eq!(e.node(id).unwrap().children.len(), 100_000);
    println!("{:?}", from.elapsed());
    assert!(from.elapsed() < Duration::from_secs(8), "{:?}", from.elapsed());
}

#[test]
#[ignore]
fn files_of_the_review() {
    let Ok(dir) = std::env::var("VOUY_DESIGN_FILES") else { return };
    for f in std::fs::read_dir(dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "svg")) {
        let svg = String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()).into_owned();
        let mut e = Editor::blank("t");
        let page = e.page();
        let from = Instant::now();
        let out = e.import_svg(&svg, "x", page, Vec2::ZERO);
        println!("{:?} {:?} {:?}", f.file_name(), from.elapsed(), out.map(|_| e.doc.nodes.len()).map_err(|e| e.to_string()));
    }
}

fn time_to_lay_out(text: &str) -> Duration {
    let mut e = Editor::blank("t");
    let page = e.page();
    let from = Instant::now();
    let n = Node::text(NodeId(0), Rect::new(0., 0., 300., 20.), text, Default::default());
    let id = e.insert(n, page, None).unwrap();
    e.set_text(id, &format!("{text}.")).unwrap();
    from.elapsed()
}

#[test]
fn a_long_word_with_missing_letters_is_laid_out_in_time() {
    for part in ["\u{202e}\u{600}\u{200d}", "a\u{5d0}", "\u{2067}a\u{2069}", "a \u{5d0} ", "\u{5d0}1 a, "] {
        let took = time_to_lay_out(&part.repeat(12_000));
        assert!(took < Duration::from_secs(8), "{part:?} {took:?}");
        println!("{part:?} {took:?}");
    }
}

/// A page with one layer of each kind that has numbers of its own.
fn numbers() -> serde_json::Value {
    use vouy_design_core::doc::{Color, Effect, FillRule, Paint, Path, PathCmd, StrokeAlign, VectorNetwork};
    let mut e = Editor::blank("t");
    let page = e.page();
    let holder = frame(&mut e, page, [10., 10., 300., 200.]);
    hug(&mut e, holder);
    let mut kinds = vec![Node::rectangle(NodeId(0), Rect::new(0., 0., 60., 40.)); 3];
    kinds[1].kind = NodeKind::Ellipse(Default::default());
    let line = [PathCmd::MoveTo(Vec2::ZERO), PathCmd::LineTo(Vec2::new(60., 40.)), PathCmd::LineTo(Vec2::new(0., 40.)), PathCmd::Close];
    kinds[2].kind = NodeKind::Vector { paths: vec![Path { cmds: line.into(), fill_rule: FillRule::NonZero }], network: None::<VectorNetwork> };
    for (n, align) in kinds.iter_mut().zip([StrokeAlign::Inside, StrokeAlign::Outside, StrokeAlign::Center]) {
        n.stroke.paints = vec![Paint::solid(Color::BLACK)];
        (n.stroke.weight, n.stroke.align, n.stroke.dashes) = (2., align, vec![4., 2.]);
        n.corner_radii = [3.; 4];
        n.effects = vec![
            Effect::DropShadow { color: Color::BLACK, offset: Vec2::new(1., 2.), radius: 4., spread: 1., visible: true, show_behind: false },
            Effect::InnerShadow { color: Color::BLACK, offset: Vec2::new(1., 2.), radius: 4., spread: 1., visible: true },
        ];
    }
    kinds[0].stroke.side_weights = Some([1., 2., 3., 4.]);
    kinds.push(Node::text(NodeId(0), Rect::default(), "Some words", Default::default()));
    for n in kinds {
        e.insert(n, holder, None).unwrap();
    }
    serde_json::from_slice(&file::encode(&e.doc).unwrap()).unwrap()
}

fn number_places(v: &serde_json::Value, at: String, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Number(n) if n.is_f64() => out.push(at),
        serde_json::Value::Object(o) => o.iter().for_each(|(k, v)| number_places(v, format!("{at}/{k}"), out)),
        serde_json::Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| number_places(v, format!("{at}/{i}"), out)),
        _ => {}
    }
}

#[test]
fn a_file_with_extreme_numbers_opens_and_draws_or_is_refused() {
    use vouy_design_core::render::{TileBudget, TileCache, Viewport, render_page, tiny_skia::Pixmap};
    let good = numbers();
    let mut places = Vec::new();
    number_places(&good["document"]["nodes"], "/document/nodes".into(), &mut places);
    assert!(places.len() > 150, "{}", places.len());
    let (mut bad, mut seen) = (Vec::new(), std::collections::HashSet::new());
    for place in places {
        for v in [3e38, -3e38, 1e30, 1e12, -1e12, 1e10, 9e8, 1e-38, 0.] {
            let mut file = good.clone();
            *file.pointer_mut(&place).unwrap() = v.into();
            let Ok(doc) = file::decode(&serde_json::to_vec(&file).unwrap()) else { continue };
            // Most of the numbers that are out of range end at the same one.
            if !seen.insert(file::encode(&doc).unwrap_or_else(|e| panic!("{place} {v:e} {e}"))) {
                continue;
            }
            let from = Instant::now();
            let drawn = std::panic::catch_unwind(|| {
                let mut e = Editor::open(doc);
                let page = e.page();
                render_page(&e.doc, page, &Viewport { zoom: 0.5, ..Default::default() }, &mut Pixmap::new(200, 150).unwrap());
                TileCache::new().render_tiles(&e.doc, page, &Viewport::default(), (250, 200), 1, TileBudget::tiles(1));
                let ids = e.node(page).unwrap().children.clone();
                e.edit_nodes(&ids, |n| n.opacity = 0.5).unwrap();
            });
            if drawn.is_err() || from.elapsed() > Duration::from_secs(3) {
                bad.push(format!("{place} {v:e} {:?} {}", from.elapsed(), if drawn.is_err() { "panic" } else { "slow" }));
            }
        }
    }
    assert!(bad.is_empty(), "{}\n{}", bad.len(), bad.join("\n"));
}
