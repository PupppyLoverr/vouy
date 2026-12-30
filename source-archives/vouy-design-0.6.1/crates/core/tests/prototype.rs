//! A prototype from the first link to a web page that plays.

#[allow(dead_code)]
mod common;

use common::Desk;
use vouy_design_core::doc::{
    Action, Color, Constraint, Direction, Document, Easing, Node, NodeId, NodeKind, Overflow, OverlayPosition, Paint, PrototypeDevice, Reaction, Rect,
    TextStyle, Transition, TransitionKind, Trigger, Vec2,
};
use vouy_design_core::ops::prototype::ScrollPosition;
use vouy_design_core::play::{Player, export_html};
use vouy_design_core::{Editor, cli, file};

const EVIL: &str = "</script><script>window.evil=1</script><img src=x onerror=window.evil=1>\"'";

struct Demo {
    doc: Document,
    home: NodeId,
    list: NodeId,
    toggle: NodeId,
    on: NodeId,
}

fn paint(e: &mut Editor, id: NodeId, r: u8, g: u8, b: u8) {
    e.edit_nodes(&[id], |n| n.fills = vec![Paint::solid(Color::rgb(r, g, b))]).unwrap();
}

fn frame(e: &mut Editor, x: f32, y: f32, w: f32, h: f32, name: &str, c: [u8; 3]) -> NodeId {
    let page = e.page();
    let id = e.insert(Node::frame(NodeId(0), Rect::new(x, y, w, h)), page, None).unwrap();
    e.rename(id, name).unwrap();
    paint(e, id, c[0], c[1], c[2]);
    id
}

fn block(e: &mut Editor, parent: NodeId, r: [f32; 4], name: &str, c: [u8; 3]) -> NodeId {
    let id = e.insert(Node::rectangle(NodeId(0), Rect::new(r[0], r[1], r[2], r[3])), parent, None).unwrap();
    e.rename(id, name).unwrap();
    paint(e, id, c[0], c[1], c[2]);
    id
}

fn on(trigger: Trigger, action: Action, kind: Option<TransitionKind>) -> Reaction {
    let transition = kind.map(|kind| Transition { kind, easing: Easing::EaseOut, duration_ms: 300 });
    Reaction { trigger, actions: vec![action], transition }
}

/// Three screens of 200 by 300, a sheet and a switch with two variants. The colours tell the test what it sees.
fn demo() -> Demo {
    let mut e = Editor::blank("Demo");
    let page = e.page();
    let home = frame(&mut e, 0., 0., 200., 600., EVIL, [255, 255, 255]);
    let next = frame(&mut e, 300., 0., 200., 300., "Next", [0, 0, 255]);
    let last = frame(&mut e, 600., 0., 200., 300., "Last", [0, 128, 0]);
    let sheet = frame(&mut e, 900., 0., 200., 100., "Sheet", [255, 255, 0]);
    e.set_prototype_device(PrototypeDevice { preset: None, size: Some(Vec2::new(200., 300.)), background: Some(Color::rgb(40, 40, 40)) }).unwrap();
    e.add_flow(home, Some("Main")).unwrap();

    let go = block(&mut e, home, [10., 50., 40., 40.], "Go", [255, 0, 0]);
    let smart = block(&mut e, home, [60., 50., 40., 40.], "Smart", [255, 0, 255]);
    let more = block(&mut e, home, [110., 50., 40., 40.], "More", [0, 255, 255]);
    let link = block(&mut e, home, [155., 50., 40., 40.], "Link", [128, 128, 0]);
    let header = block(&mut e, home, [0., 0., 200., 30.], "Header", [100, 100, 100]);
    let footer = block(&mut e, home, [0., 580., 200., 20.], "Footer", [50, 50, 50]);
    e.edit_nodes(&[footer], |n| n.constraints.vertical = Constraint::Max).unwrap();
    e.set_scroll_position(&[header, footer], ScrollPosition::Fixed).unwrap();
    let words = Node::text(NodeId(0), Rect::new(10., 400., 180., 40.), EVIL, TextStyle::default());
    e.insert(words, home, None).unwrap();

    let list = e.insert(Node::frame(NodeId(0), Rect::new(10., 180., 180., 50.)), home, None).unwrap();
    e.rename(list, "List").unwrap();
    e.set_overflow(&[list], Overflow::Horizontal).unwrap();
    block(&mut e, list, [0., 0., 180., 50.], "One", [10, 10, 10]);
    block(&mut e, list, [180., 0., 180., 50.], "Two", [250, 100, 0]);

    let set = Node { size: Vec2::new(100., 40.), ..Node::new(NodeId(0), NodeKind::ComponentSet(Default::default())) };
    let set = e.insert(set, page, None).unwrap();
    let mut variant = |x, c| {
        let f = frame(&mut e, x, 900., 40., 20., "Off", c);
        e.create_component(f).unwrap();
        e.move_to(&[f], set, 0).unwrap();
        f
    };
    let (off, on_) = (variant(0., [200, 200, 200]), variant(50., [0, 200, 0]));
    e.connect(off, on_).unwrap();
    e.connect(on_, off).unwrap();
    let toggle = e.create_instance(off, home, Vec2::new(10., 110.)).unwrap();

    let smart_to = block(&mut e, last, [100., 200., 80., 80.], "Smart", [255, 128, 0]);
    let nav = |dest| Action::Navigate { dest, preserve_scroll: false };
    e.add_reaction(go, on(Trigger::OnClick, nav(next), Some(TransitionKind::Push(Direction::Left)))).unwrap();
    e.add_reaction(smart, on(Trigger::OnClick, nav(last), Some(TransitionKind::SmartAnimate))).unwrap();
    e.add_reaction(smart_to, on(Trigger::OnClick, Action::Back, None)).unwrap();
    e.add_reaction(next, on(Trigger::OnClick, Action::Back, None)).unwrap();
    e.add_reaction(next, on(Trigger::AfterDelay { delay_ms: 1500 }, nav(last), None)).unwrap();
    e.add_reaction(link, on(Trigger::OnClick, Action::OpenUrl { url: "https://example.com/?a=</script>".replace(['<', '>'], ""), new_tab: true }, None))
        .unwrap();
    let open = Action::OpenOverlay {
        dest: sheet,
        position: OverlayPosition::BottomCenter,
        offset: Vec2::ZERO,
        close_on_click_outside: true,
        background: Some(Color { r: 0., g: 0., b: 0., a: 0.5 }),
    };
    e.add_reaction(more, on(Trigger::OnClick, open, Some(TransitionKind::MoveIn(Direction::Top)))).unwrap();
    e.add_reaction(home, on(Trigger::KeyPress { keys: "ctrl+k".into() }, nav(next), None)).unwrap();
    Demo { doc: e.doc, home, list, toggle, on: on_ }
}

/// What the first one leaves out: hovering, pressing, dragging, scrolling to a layer, sticky layers,
/// swapping and closing overlays, and two frames that change places without end.
fn second() -> Demo {
    let mut e = Editor::blank("Second");
    let page = e.page();
    let home = frame(&mut e, 0., 0., 200., 900., "Home", [255, 255, 255]);
    let [left, right] = [(300., [1, 2, 3]), (600., [3, 2, 1])].map(|(x, c)| frame(&mut e, x, 0., 200., 300., "Loop", c));
    let first = frame(&mut e, 900., 0., 100., 100., "First", [255, 255, 0]);
    let other = frame(&mut e, 1100., 0., 100., 100., "Other", [0, 255, 255]);
    e.set_prototype_device(PrototypeDevice { preset: None, size: Some(Vec2::new(200., 300.)), background: Some(Color::rgb(40, 40, 40)) }).unwrap();

    let set = Node { size: Vec2::new(200., 40.), ..Node::new(NodeId(0), NodeKind::ComponentSet(Default::default())) };
    let set = e.insert(set, page, None).unwrap();
    let mut variant = |x, c| {
        let f = frame(&mut e, x, 1200., 40., 40., "Button", c);
        e.create_component(f).unwrap();
        e.move_to(&[f], set, 0).unwrap();
        f
    };
    let (plain, over, down) = (variant(0., [200, 200, 200]), variant(50., [0, 200, 0]), variant(100., [0, 0, 200]));
    let change = |dest| Action::ChangeTo { dest };
    e.add_reaction(plain, on(Trigger::WhileHovering, change(over), None)).unwrap();
    e.add_reaction(over, on(Trigger::WhilePressing, change(down), None)).unwrap();
    let toggle = e.create_instance(plain, home, Vec2::new(10., 10.)).unwrap();

    let jump = block(&mut e, home, [60., 10., 40., 40.], "Jump", [255, 0, 0]);
    let open = block(&mut e, home, [110., 10., 40., 40.], "Open", [0, 255, 0]);
    let turn = block(&mut e, home, [155., 10., 40., 40.], "Turn", [0, 0, 255]);
    let bar = block(&mut e, home, [0., 100., 200., 20.], "Bar", [90, 90, 90]);
    e.set_scroll_position(&[bar], ScrollPosition::Sticky).unwrap();
    let target = block(&mut e, home, [0., 500., 200., 50.], "Target", [250, 100, 0]);
    let scroll = Action::ScrollTo { dest: target, offset: Vec2::new(0., 60.) };
    e.add_reaction(jump, on(Trigger::OnClick, scroll, Some(TransitionKind::Dissolve))).unwrap();
    let overlay = Action::OpenOverlay { dest: first, position: OverlayPosition::Center, offset: Vec2::ZERO, close_on_click_outside: false, background: None };
    e.add_reaction(open, on(Trigger::OnClick, overlay, None)).unwrap();
    e.add_reaction(first, on(Trigger::OnClick, Action::SwapOverlay { dest: other }, None)).unwrap();
    e.add_reaction(other, on(Trigger::OnClick, Action::CloseOverlay, None)).unwrap();
    let nav = |dest| Action::Navigate { dest, preserve_scroll: false };
    e.add_reaction(turn, on(Trigger::OnDrag, nav(left), None)).unwrap();
    e.add_reaction(left, on(Trigger::AfterDelay { delay_ms: 0 }, nav(right), None)).unwrap();
    e.add_reaction(right, on(Trigger::AfterDelay { delay_ms: 0 }, nav(left), None)).unwrap();
    Demo { doc: e.doc, home, list: target, toggle, on: over }
}

#[test]
fn a_prototype_survives_a_file_and_plays_the_same() {
    let d = demo();
    let doc = file::decode(&file::encode(&d.doc).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(&doc).unwrap(), serde_json::to_value(&d.doc).unwrap());
    let mut p = Player::new(&doc, d.home).unwrap();
    p.tick(0.);
    assert_eq!(p.size(), Vec2::new(200., 300.));
    let click = |p: &mut Player, x, y| {
        p.pointer_down(Vec2::new(x, y));
        p.pointer_up(Vec2::new(x, y));
    };
    click(&mut p, 20., 120.);
    assert!(p.tick(150.).moving);
    p.tick(1000.);
    assert!(p.scene().doc.nodes.values().any(|n| n.fills == [Paint::solid(Color::rgb(0, 200, 0))]));
    assert!(p.wheel(Vec2::new(100., 200.), Vec2::new(100., 0.)));
    assert_eq!(p.scroll_of(d.list), Vec2::new(100., 0.));
    click(&mut p, 20., 60.);
    p.tick(1300.);
    assert_eq!(doc.get(p.frame()).unwrap().name, "Next");
    assert!(d.toggle != d.on);
    p.tick(2800.);
    assert_eq!(doc.get(p.frame()).unwrap().name, "Last");
}

#[test]
fn the_web_page_holds_no_text_as_code() {
    let d = demo();
    let out = export_html(&d.doc, d.home, 1.).unwrap();
    assert_eq!((out.screens, out.notes), (4, vec!["Smart animate between overlays or variants is a dissolve in the exported file.".to_string()]));
    assert_eq!(out.html.matches("<script").count(), 2);
    assert_eq!(out.html.matches("</script").count(), 2);
    assert!(!out.html.contains("<img"));
    for outside in ["src=\"http", "href=", "url(", "@import", "fetch(", "XMLHttp", "WebSocket", "eval("] {
        assert!(!out.html.contains(outside), "{outside}");
    }
    assert!(export_html(&d.doc, d.home, f32::NAN).is_err());
    assert!(export_html(&d.doc, NodeId(12345), 1.).is_err());
}

#[test]
fn the_command_line_writes_it() {
    let desk = Desk::new("prototype");
    let d = demo();
    let (from, to) = (desk.root().join("demo.vouydesign"), desk.root().join("demo.html"));
    std::fs::write(&from, file::encode(&d.doc).unwrap()).unwrap();
    let run = |more: &[&str]| {
        let args = ["prototype", from.to_str().unwrap()].iter().chain(more).map(|a| (*a).into()).collect::<Vec<_>>();
        cli::parse(&args).map(cli::run).unwrap_or(2)
    };
    let to = to.to_str().unwrap();
    assert_eq!(run(&["--to", to, "--scale", "1"]), 0);
    assert!(std::fs::read_to_string(to).unwrap().starts_with("<!doctype html>"));
    assert_eq!(run(&["--to", to]), 1, "it is there already");
    assert_eq!(run(&["--to", to, "--overwrite", "--start", "Next", "--scale", "1"]), 0);
    assert!(std::fs::read_to_string(to).unwrap().contains("<title>Next</title>"));
    assert_eq!(run(&["--to", "x.png"]), 1);
    assert_eq!(run(&["--to", to, "--overwrite", "--start", "Nobody"]), 1);
    for wrong in [&["--to"][..], &[], &["--to", to, "--scale", "9"], &["--to", to, "--page", "x"], &["b", "--to", to]] {
        assert_eq!(run(wrong), 2, "{wrong:?}");
    }
}

/// Plays the page in Chromium. `PROTOTYPE_SHOTS` names a folder for screenshots.
#[test]
#[ignore = "needs node with playwright and Chromium"]
fn a_browser_plays_it() {
    let desk = Desk::new("browser");
    let [page, more] = ["demo.html", "second.html"].map(|n| desk.root().join(n));
    for (d, to) in [(demo(), &page), (second(), &more)] {
        std::fs::write(to, export_html(&d.doc, d.home, 2.).unwrap().html).unwrap();
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/browser/prototype.cjs");
    let done = std::process::Command::new("node").arg(script).args([&page, &more]).status().unwrap();
    assert!(done.success());
}
