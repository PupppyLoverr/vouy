//! Rebuilding a screenshot: the frame, the original over it, the match and the request for an agent.

use gpui::{ClipboardItem, Image, ImageFormat};
use vouy_design_core::Editor;
use vouy_design_core::doc::{Color, Node, Rect};
use vouy_design_core::ops::original::original_in;

use super::shell::{place, press_at};
use super::*;
use crate::extra::ExtraCmd;
use crate::extra::recreate::{Look, Source};
use crate::overlays::dialogs::Ask;
use crate::overlays::menus::Menu;

/// White with a blue box of 100 by 60 at 40, 30.
fn shot(w: u32, h: u32) -> Vec<u8> {
    let picture = image::RgbImage::from_fn(w, h, |x, y| image::Rgb(if (40..140).contains(&x) && (30..90).contains(&y) { [20, 60, 200] } else { [255; 3] }));
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn copied(cx: &mut VisualTestContext) -> String {
    cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default()
}

fn run(view: &Entity<Workspace>, cx: &mut VisualTestContext, cmd: ExtraCmd) {
    view.update_in(cx, |this, window, cx| this.run(Cmd::Extra(cmd), window, cx));
    cx.run_until_parked();
}

fn from_clipboard(view: &Entity<Workspace>, cx: &mut VisualTestContext, w: u32, h: u32) -> NodeId {
    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, shot(w, h))));
    run(view, cx, ExtraCmd::Recreate(Source::Clipboard));
    only(view, cx)
}

#[gpui::test]
fn a_copied_picture_becomes_a_frame_with_its_original(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("words".into()));
    run(&view, cx, ExtraCmd::Recreate(Source::Clipboard));
    view.read_with(cx, |this, _| {
        assert!(this.ed.page_node().children.is_empty());
        assert!(this.toast.as_ref().unwrap().text.contains("no picture"));
    });
    let frame = from_clipboard(&view, cx, 400, 300);
    assert_eq!(boxed(&view, cx, frame), [0, 0, 400, 300]);
    view.read_with(cx, |this, _| {
        assert!(original_in(&this.ed.doc, frame).is_some());
        assert_eq!(this.over_now(), Some(frame), "it shows at once");
        assert_eq!(this.match_of(frame), Some(95.), "6,000 of 120,000 pixels are blue");
    });
    press(cx, "z");
    view.read_with(cx, |this, _| assert!(this.ed.page_node().children.is_empty() && this.over_now().is_none(), "one step takes it back"));
}

#[gpui::test]
fn the_match_follows_the_design(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let frame = from_clipboard(&view, cx, 400, 300);
    view.update(cx, |this, cx| {
        let node = Node::rectangle(NodeId(0), Rect::new(40., 30., 100., 60.));
        let id = this.ed.insert(Node { fills: vec![Paint::solid(Color::rgb(20, 60, 200))], ..node }, frame, None).unwrap();
        this.ed.select([frame]);
        assert_ne!(id, frame);
        cx.notify();
    });
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!(this.match_of(frame), Some(100.)));
    place(cx, "match-percent");
}

#[gpui::test]
fn the_panel_changes_how_the_original_shows(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let frame = from_clipboard(&view, cx, 400, 300);
    let bounds = view.read_with(cx, |this, _| this.original_bounds(frame).unwrap());
    let corner = at(&view, cx, 0., 0.);
    assert_eq!(bounds.origin, corner);

    let slider = place(cx, "original-opacity");
    cx.simulate_click(point(slider.right() - px(1.), slider.center().y), Modifiers::default());
    view.read_with(cx, |this, _| assert_eq!(this.extra.recreate.opacity, 100.));
    press_at(cx, "look-Split");
    let slider = place(cx, "original-split");
    cx.simulate_click(point(slider.left() + px(1.), slider.center().y), Modifiers::default());
    view.read_with(cx, |this, _| assert_eq!((this.extra.recreate.look, this.extra.recreate.split), (Look::Split, 0.)));
    press_at(cx, "look-Difference");
    assert!(cx.debug_bounds("original-split").is_none());

    // The design under the original can still be edited.
    let steps = view.read_with(cx, |this, _| this.ed.state());
    cx.simulate_keystrokes("r");
    drag(&view, cx, (200., 200.), (260., 240.), Modifiers::default());
    let made = only(&view, cx);
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.get(made).unwrap().parent, Some(frame));
        assert_ne!(this.ed.state(), steps);
        assert_eq!(this.over_now(), Some(frame), "it stays while layers in the frame are edited");
    });
    assert!(cx.debug_bounds("match-percent").is_none(), "the panel belongs to the frame");
    run(&view, cx, ExtraCmd::Original);
    view.read_with(cx, |this, _| assert_eq!(this.over_now(), None));
    run(&view, cx, ExtraCmd::Original);
    view.read_with(cx, |this, _| assert_eq!(this.over_now(), Some(frame)));

    view.update(cx, |this, cx| {
        this.ed.edit_nodes(&[frame], |n| n.transform = vouy_design_core::doc::Affine { a: 0., b: 1., c: -1., d: 0., ..n.transform }).unwrap();
        assert_eq!(this.original_bounds(frame), None, "a turned frame has no original over it");
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_picture_on_the_page_can_be_recreated(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = view.update(cx, |this, cx| {
        let page = this.ed.page();
        cx.notify();
        this.ed.insert_image(shot(200, 100), "Login", page, Vec2::new(150., 150.)).unwrap()
    });
    let p = at(&view, cx, 150., 150.);
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(matches!(this.menu, Some((Menu::Canvas(_), _)))));
    press_at(cx, "row-Extra(Recreate(Layer))");
    let frame = only(&view, cx);
    assert_eq!(boxed(&view, cx, frame), [350, 100, 200, 100], "beside the picture");
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.get(frame).unwrap().name, "Login");
        assert!(this.ed.doc.get(id).is_some(), "the picture stays");
        assert!(!this.can(Cmd::Extra(ExtraCmd::Recreate(Source::Layer))));
    });
}

#[gpui::test]
fn the_start_screen_takes_a_screenshot(cx: &mut TestAppContext) {
    let (view, cx) = open(OpenRequest::default(), cx);
    view.update(cx, |this, cx| this.show_home(cx));
    cx.run_until_parked();
    place(cx, "home-recreate");
    let dir = home().join("shots");
    std::fs::create_dir_all(&dir).unwrap();
    let (good, bad) = (dir.join("Settings.png"), dir.join("Broken.png"));
    std::fs::write(&good, shot(300, 200)).unwrap();
    std::fs::write(&bad, b"nothing").unwrap();
    view.update_in(cx, |this, window, cx| this.picked(Ask::Screenshot, vec![bad], window, cx));
    view.read_with(cx, |this, _| assert!(this.home && this.toast.as_ref().unwrap().bad));
    view.update_in(cx, |this, window, cx| this.picked(Ask::Screenshot, vec![good], window, cx));
    cx.run_until_parked();
    let frame = only(&view, cx);
    assert_eq!(boxed(&view, cx, frame), [0, 0, 300, 200]);
    view.read_with(cx, |this, _| {
        assert!(!this.home && this.ed.is_dirty(), "the work is not lost without a question");
        assert_eq!(this.ed.doc.get(frame).unwrap().name, "Settings");
        assert_eq!(this.over_now(), Some(frame));
    });
}

#[gpui::test]
fn the_request_for_an_agent_needs_a_file(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let frame = from_clipboard(&view, cx, 400, 300);
    cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    press_at(cx, "copy-agent-request");
    assert_eq!(copied(cx), "before");
    view.read_with(cx, |this, _| assert!(this.toast.as_ref().unwrap().text.starts_with("Save the design first")));
    let path = home().join(format!("recreate-{}.vouydesign", frame.0));
    let _ = std::fs::remove_file(&path);
    view.update(cx, |this, cx| this.save_to(path.clone(), true, cx));
    cx.run_until_parked();
    press_at(cx, "copy-agent-request");
    let text = copied(cx);
    let id = format!("id {}, 400 x 300", frame.0);
    for part in [path.to_str().unwrap(), &id, "design_replicate", "design_compare"] {
        assert!(text.contains(part), "{part} is not in {text}");
    }
    let doc = file::load(&path).unwrap().doc;
    assert!(original_in(&doc, frame).is_some(), "the agent finds the original in the file");

    // What the agent writes into the file shows here, still with the original over it.
    let mut agent = Editor::open(doc);
    let node = Node { fills: vec![Paint::solid(Color::rgb(20, 60, 200))], ..Node::rectangle(NodeId(0), Rect::new(40., 30., 100., 60.)) };
    agent.insert(node, frame, None).unwrap();
    file::save_over(&path, &file::encode(&agent.doc).unwrap()).unwrap();
    view.update(cx, |this, cx| this.seen_on_disk(file::DiskState::Changed, cx));
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!((this.match_of(frame), this.over_now()), (Some(100.), Some(frame))));

    std::fs::remove_file(&path).unwrap();
}
