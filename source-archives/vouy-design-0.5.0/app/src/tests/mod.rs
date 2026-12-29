//! Drives the whole window with real mouse and key events.

mod faults;
mod lean;
mod shell;
mod together;
mod ui_agents;
mod ui_ai;
mod ui_canvas;
mod ui_compare;
mod ui_comps;
mod ui_details;
mod ui_effects;
mod ui_extra;
mod ui_figma;
mod ui_handoff;
mod ui_keys;
mod ui_look;
mod ui_motion;
mod ui_proposals;
mod ui_proto;
mod ui_recreate;
mod ui_screens;
mod ui_site;
mod ui_team;
mod ui_tokens;
mod ui_vars;
mod ui_vector;

use std::path::PathBuf;
use std::sync::Once;

use gpui::{Entity, EntityInputHandler, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};
use vouy_design_core::bridge::OpenRequest;
use vouy_design_core::doc::{Effect, NodeId, NodeKind, Paint, PaintKind, Vec2};
use vouy_design_core::file::{self, DiskState};
use vouy_design_core::ops::Placement;

use crate::commands::{Cmd, Tool};
use crate::overlays::dialogs::Dialog;
use crate::panels::right::Key;
use crate::workspace::Workspace;

/// Keeps settings and recovery files of the tests out of the real folders.
fn home() -> PathBuf {
    static ONCE: Once = Once::new();
    let dir = std::env::temp_dir().join(format!("vouy-design-test-{}", std::process::id()));
    ONCE.call_once(|| {
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: every test calls this first, and nothing reads the environment before.
        unsafe { std::env::set_var("VOUY_DESIGN_HOME", &dir) };
    });
    dir
}

thread_local! {
    static LAST: std::cell::Cell<Option<Opened>> = const { std::cell::Cell::new(None) };
}

/// The contexts of window tests are never dropped, and each would keep its window with some 100 MB.
struct Opened(VisualTestContext);

impl Drop for Opened {
    fn drop(&mut self) {
        let close = std::panic::AssertUnwindSafe(|| {
            let window = gpui::VisualContext::window_handle(&self.0);
            let _ = gpui::AppContext::update_window(&mut self.0.cx, window, |_, window, _| window.remove_window());
            self.0.deactivate_window();
            // What was let go is only freed with the next update.
            self.0.cx.update(|_| {});
            self.0.cx.run_until_parked();
        });
        let _ = std::panic::catch_unwind(close);
    }
}

fn open(request: OpenRequest, cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    home();
    cx.update(|cx| {
        crate::start(cx);
        crate::ui::recall(&Default::default(), cx);
        cx.set_reduce_motion(true);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Workspace::new(request, window, cx));
    LAST.set(Some(Opened(cx.clone())));
    cx.update(|window, cx| {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        window.activate_window();
    });
    // The tests share one settings file, and some of them change it.
    view.update(cx, |this, _| this.prefs = Default::default());
    cx.simulate_resize(size(px(1280.), px(820.)));
    cx.run_until_parked();
    (view, cx)
}

fn blank(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (view, cx) = open(OpenRequest::default(), cx);
    view.update(cx, |this, _| {
        this.fit_pending = false;
        // The start of the page stands clear of the left panel and the header.
        this.view = vouy_design_core::canvas::View { offset: Vec2::new(-264., -66.), zoom: 1. };
        this.prefs.snap = false;
        this.prefs.selection_bar = false;
    });
    cx.run_until_parked();
    (view, cx)
}

/// A page point in window coordinates.
fn at(view: &Entity<Workspace>, cx: &mut VisualTestContext, x: f32, y: f32) -> Point<Pixels> {
    view.read_with(cx, |this, _| {
        let p = this.view.to_screen(Vec2::new(x, y));
        this.area.origin + point(px(p.x), px(p.y))
    })
}

fn drag(view: &Entity<Workspace>, cx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32), keys: Modifiers) {
    let (a, b) = (at(view, cx, from.0, from.1), at(view, cx, to.0, to.1));
    let mid = point((a.x + b.x) / 2., (a.y + b.y) / 2.);
    cx.simulate_mouse_move(a, None, keys);
    cx.simulate_mouse_down(a, MouseButton::Left, keys);
    cx.simulate_mouse_move(mid, MouseButton::Left, keys);
    cx.simulate_mouse_move(b, MouseButton::Left, keys);
    cx.simulate_mouse_up(b, MouseButton::Left, keys);
}

fn click(view: &Entity<Workspace>, cx: &mut VisualTestContext, x: f32, y: f32) {
    let p = at(view, cx, x, y);
    cx.simulate_click(p, Modifiers::default());
}

fn only(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> NodeId {
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.selection().len(), 1, "one layer should be selected");
        this.ed.selection()[0]
    })
}

fn boxed(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> [i32; 4] {
    view.read_with(cx, |this, _| {
        let b = this.ed.bounds(id).unwrap();
        [b.x, b.y, b.w, b.h].map(|v| v.round() as i32)
    })
}

fn md() -> &'static str {
    if cfg!(target_os = "macos") { "cmd" } else { "ctrl" }
}

#[gpui::test]
fn draws_moves_resizes_and_undoes(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("r");
    view.read_with(cx, |this, _| assert_eq!(this.tool, Tool::Draw(vouy_design_core::canvas::Shape::Rectangle)));
    drag(&view, cx, (100., 100.), (220., 180.), Modifiers::default());
    let id = only(&view, cx);
    assert_eq!(boxed(&view, cx, id), [100, 100, 120, 80]);
    view.read_with(cx, |this, _| assert_eq!(this.tool, Tool::Select));

    drag(&view, cx, (150., 150.), (200., 190.), Modifiers::default());
    assert_eq!(boxed(&view, cx, id), [150, 140, 120, 80]);
    drag(&view, cx, (270., 220.), (300., 240.), Modifiers::default());
    assert_eq!(boxed(&view, cx, id), [150, 140, 150, 100]);

    cx.simulate_keystrokes(&format!("{}-z", md()));
    assert_eq!(boxed(&view, cx, id), [150, 140, 120, 80]);
    cx.simulate_keystrokes(&format!("{}-z", md()));
    assert_eq!(boxed(&view, cx, id), [100, 100, 120, 80]);
    cx.simulate_keystrokes(&format!("{}-shift-z", md()));
    assert_eq!(boxed(&view, cx, id), [150, 140, 120, 80]);
    cx.simulate_keystrokes("right shift-down");
    assert_eq!(boxed(&view, cx, id), [151, 150, 120, 80]);
    cx.simulate_keystrokes("delete");
    view.read_with(cx, |this, _| assert!(this.ed.page_node().children.is_empty()));
}

#[gpui::test]
fn escape_gives_a_drag_back(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("r");
    drag(&view, cx, (100., 100.), (200., 200.), Modifiers::default());
    let id = only(&view, cx);
    let (a, b) = (at(&view, cx, 150., 150.), at(&view, cx, 400., 300.));
    cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
    assert_eq!(boxed(&view, cx, id), [350, 250, 100, 100]);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100]);
}

#[gpui::test]
fn frames_take_layers_in_and_clicks_select_what_is_on_top(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("f");
    drag(&view, cx, (50., 50.), (450., 350.), Modifiers::default());
    let frame = only(&view, cx);
    cx.simulate_keystrokes("o");
    drag(&view, cx, (100., 100.), (200., 200.), Modifiers::default());
    let ellipse = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(ellipse).unwrap().parent, Some(frame)));
    click(&view, cx, 600., 400.);
    view.read_with(cx, |this, _| assert!(this.ed.selection().is_empty()));
    drag(&view, cx, (20., 20.), (500., 400.), Modifiers::default());
    assert_eq!(only(&view, cx), frame);
}

#[gpui::test]
fn types_text_on_the_canvas(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("t");
    click(&view, cx, 120., 120.);
    cx.simulate_input("Hello r there");
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("escape");
    let id = only(&view, cx);
    view.read_with(cx, |this, _| {
        let NodeKind::Text(t) = &this.ed.doc.get(id).unwrap().kind else { panic!("not a text") };
        assert_eq!(t.content, "Hello r ther");
        assert_eq!(this.tool, Tool::Select);
        assert!(this.text.is_none());
    });
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes(&format!("{}-a", md()));
    cx.simulate_input("New");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(&format!("{}-z", md()));
    view.read_with(cx, |this, _| {
        let NodeKind::Text(t) = &this.ed.doc.get(id).unwrap().kind else { panic!("not a text") };
        assert_eq!(t.content, "Hello r ther", "one step takes the whole edit back");
    });
}

#[gpui::test]
fn typing_in_a_field_changes_the_layer(cx: &mut TestAppContext) {
    use crate::panels::right::{Key, Prop};
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("r");
    drag(&view, cx, (100., 100.), (200., 200.), Modifiers::default());
    let id = only(&view, cx);
    cx.run_until_parked();
    let field = view.read_with(cx, |this, _| this.fields[&Key::Num(Prop::W)].0.clone());
    cx.update(|window, cx| field.update(cx, |f, cx| f.edit(window, cx)));
    cx.simulate_input("20*4");
    cx.simulate_keystrokes("enter");
    assert_eq!(boxed(&view, cx, id), [100, 100, 80, 100]);
    cx.simulate_keystrokes(&format!("{}-z", md()));
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100], "a typed value is one step");
}

#[gpui::test]
fn saves_opens_again_and_notices_other_programs(cx: &mut TestAppContext) {
    let path = home().join("journey.vouydesign");
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("r");
    drag(&view, cx, (100., 100.), (200., 200.), Modifiers::default());
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    view.read_with(cx, |this, _| {
        assert!(!this.ed.is_dirty());
        assert_eq!(this.save_status().0, "Saved");
        assert_eq!(this.ed.doc.name, "journey");
    });
    let loaded = file::load(&path).unwrap();
    assert_eq!(loaded.doc.nodes.len(), view.read_with(cx, |this, _| this.ed.doc.nodes.len()));

    let mut other = loaded.doc.clone();
    other.name = "Changed elsewhere".into();
    file::save_over(&path, &file::encode(&other).unwrap()).unwrap();
    view.update(cx, |this, cx| this.seen_on_disk(DiskState::Changed, cx));
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.name, "Changed elsewhere", "a clean document follows the file"));

    cx.simulate_keystrokes("o");
    drag(&view, cx, (300., 100.), (400., 200.), Modifiers::default());
    file::save_over(&path, &file::encode(&loaded.doc).unwrap()).unwrap();
    cx.simulate_keystrokes(&format!("{}-s", md()));
    view.read_with(cx, |this, _| {
        assert!(matches!(this.dialog, Some(Dialog::Conflict)), "unsaved work and a changed file need a decision");
        assert!(this.ed.is_dirty());
    });
    assert_eq!(file::load(&path).unwrap().doc.name, "journey", "the other version is untouched");
}

#[gpui::test]
fn a_large_document_is_saved_in_the_background(cx: &mut TestAppContext) {
    use vouy_design_core::doc::{Node, NodeId, Rect};
    let path = home().join("large.vouydesign");
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    view.update(cx, |this, _| {
        let page = this.ed.page();
        let nodes = (0..5001).map(|i| Node::rectangle(NodeId(0), Rect::new(i as f32, 0., 1., 1.))).collect::<Vec<_>>();
        for n in nodes {
            this.ed.insert(n, page, None).unwrap();
        }
    });
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            assert!(!this.save(window, cx), "not written yet");
            assert_eq!(this.save_status().0, "Saving");
            let page = this.ed.page();
            this.ed.insert(Node::rectangle(NodeId(0), Rect::new(0., 9., 1., 1.)), page, None).unwrap();
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!(this.save_status().0, "Edited", "what came after stays unsaved"));
    assert_eq!(file::load(&path).unwrap().doc.nodes.len(), view.read_with(cx, |this, _| this.ed.doc.nodes.len()) - 1);
}

#[gpui::test]
fn a_name_that_exists_is_not_replaced_silently(cx: &mut TestAppContext) {
    let path = home().join("taken.vouydesign");
    std::fs::write(&path, "mine").unwrap();
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Replace(_)))));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
}

#[gpui::test]
fn closing_asks_only_with_changes(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("r");
    drag(&view, cx, (100., 100.), (200., 200.), Modifiers::default());
    assert!(!cx.simulate_close());
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Unsaved(_)))));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none()));
    cx.simulate_keystrokes(&format!("{}-z", md()));
    assert!(cx.simulate_close());
}

#[gpui::test]
fn files_that_can_not_be_read_leave_the_document_alone(cx: &mut TestAppContext) {
    let path = home().join("future.vouydesign");
    std::fs::write(&path, r#"{"type":"vouydesign","version":99,"document":{}}"#).unwrap();
    let (view, cx) = open(OpenRequest { path: Some(path), ..Default::default() }, cx);
    view.read_with(cx, |this, _| {
        assert!(this.toast.as_ref().is_some_and(|t| t.bad), "the reason is shown");
        assert!(this.file.path.is_none());
        assert_eq!(this.ed.doc.pages.len(), 1);
    });
}

#[gpui::test]
fn sizing_is_one_step_and_says_why_it_cannot_be_set(cx: &mut TestAppContext) {
    use vouy_design_core::doc::{AutoLayout, Node, Rect, Sizing};
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| {
        let page = this.ed.page();
        let frame = Node::frame(NodeId(0), Rect::new(0., 0., 200., 100.));
        let frame = this.ed.insert(frame, page, None).unwrap();
        let text = Node::text(NodeId(0), Rect::new(0., 0., 60., 20.), "Hello", Default::default());
        let text = this.ed.insert(text, frame, None).unwrap();
        this.ed.select([text]);
        this.set_sizing(true, Sizing::Fill, cx);
        assert_eq!(this.ed.doc.nodes[&text].layout_child.horizontal, Sizing::Fixed);
        assert!(this.toast.is_some(), "the reason is shown");
        this.ed.set_auto_layout(frame, Some(AutoLayout::default())).unwrap();
        this.set_sizing(true, Sizing::Fill, cx);
        assert_eq!(this.ed.doc.nodes[&text].size.x, 200.);
        this.ed.undo().unwrap();
        assert_ne!(this.ed.doc.nodes[&text].size.x, 200.);
    });
}

#[gpui::test]
fn a_figma_file_opens_as_a_new_document(cx: &mut TestAppContext) {
    let path = home().join("Landing.json");
    let text = r#"{"name": "x", "document": {"id": "0:0", "type": "DOCUMENT", "children": [{"id": "0:1", "type": "CANVAS", "name": "Home", "children": [
        {"id": "1:1", "type": "RECTANGLE", "name": "Box", "size": {"x": 30, "y": 20}}, {"id": "1:2", "type": "WIDGET", "name": "W"}]}]}}"#;
    std::fs::write(&path, text).unwrap();
    let (view, cx) = open(OpenRequest { path: Some(path.clone()), ..Default::default() }, cx);
    // The file is read on a thread of its own, which the test clock does not wait for.
    for _ in 0..500 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| !this.file.opening) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.name, "Landing");
        assert_eq!(this.ed.page_node().children.len(), 1);
        assert!(this.file.path.is_none() && this.file.source.as_ref() == Some(&path));
        assert!(this.ed.is_dirty() && !this.ed.can_undo());
        let Some(Dialog::Notes(notes)) = &this.dialog else { panic!("nothing says what was left out") };
        assert_eq!(notes.file, "Landing.json");
        assert!(notes.notes.iter().any(|n| n.contains("1 plugin widget was left out.")), "{notes:?}");
    });
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    std::fs::write(&path, "{}").unwrap();
    let (view, cx) = open(OpenRequest { path: Some(path), ..Default::default() }, cx);
    view.read_with(cx, |this, _| {
        assert!(this.toast.as_ref().is_some_and(|t| t.bad && t.text.contains("not a Figma file")));
        assert!(this.is_untouched());
    });
}

#[gpui::test]
fn pictures_and_svg_come_in_without_touching_the_source(cx: &mut TestAppContext) {
    let svg = home().join("logo.svg");
    let text = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30" fill="#ff0000"/></svg>"##;
    std::fs::write(&svg, text).unwrap();
    let (view, cx) = open(OpenRequest { path: Some(svg.clone()), ..Default::default() }, cx);
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.name, "logo");
        assert_eq!(this.ed.page_node().children.len(), 1);
        assert!(this.file.path.is_none(), "saving must not write to the SVG file");
        assert!(this.ed.is_dirty() && !this.ed.can_undo(), "the picture is the start, not a step to undo");
        assert_eq!(this.ed.selection().len(), 1);
    });
    assert_eq!(std::fs::read_to_string(&svg).unwrap(), text);
    press(cx, "shift-e");
    view.read_with(cx, |this, _| {
        let Some(Dialog::Export(job)) = &this.dialog else { panic!("no export dialog") };
        assert_eq!(job.dir, home(), "exports go next to the file that was opened");
    });
}

#[gpui::test]
fn copies_between_windows(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("r");
    drag(&view, cx, (100., 100.), (200., 200.), Modifiers::default());
    let m = md();
    cx.simulate_keystrokes(&format!("{m}-c {m}-v"));
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children.len(), 2));
    cx.simulate_keystrokes(&format!("{m}-x"));
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children.len(), 1));
}

#[gpui::test]
fn exports_the_selection_and_keeps_older_files(cx: &mut TestAppContext) {
    let dir = home().join("out");
    std::fs::create_dir_all(&dir).unwrap();
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("r");
    drag(&view, cx, (100., 100.), (140., 130.), Modifiers::default());
    for _ in 0..2 {
        cx.simulate_keystrokes(&format!("{}-shift-e", md()));
        view.update(cx, |this, _| {
            let Some(Dialog::Export(job)) = &mut this.dialog else { panic!("no export dialog") };
            job.dir = dir.clone();
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        view.read_with(cx, |this, _| assert!(this.dialog.is_none()));
    }
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    assert_eq!(files.len(), 2);
    for file in files {
        let shown = image::open(file).unwrap().to_rgba8();
        assert_eq!(shown.dimensions(), (40, 30));
        assert_eq!(shown.get_pixel(20, 15).0, [0xD9, 0xD9, 0xD9, 0xFF]);
    }

    cx.simulate_keystrokes("f");
    drag(&view, cx, (200., 100.), (300., 200.), Modifiers::default());
    cx.simulate_keystrokes(&format!("{}-shift-e", md()));
    view.update(cx, |this, _| {
        let Some(Dialog::Export(job)) = &mut this.dialog else { panic!("no export dialog") };
        (job.dir, job.format) = (dir.clone(), None);
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(std::fs::read(dir.join("Frame 1.pdf")).unwrap().starts_with(b"%PDF"));
}

fn focus_field(view: &Entity<Workspace>, cx: &mut VisualTestContext, key: crate::panels::right::Key) {
    cx.run_until_parked();
    let field = view.read_with(cx, |this, _| this.fields[&key].0.clone());
    cx.update(|window, cx| field.update(cx, |f, cx| f.edit(window, cx)));
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(&format!("{}-{key}", md()));
}

fn rectangle(view: &Entity<Workspace>, cx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) -> NodeId {
    cx.simulate_keystrokes("r");
    drag(view, cx, from, to, Modifiers::default());
    only(view, cx)
}

fn fill(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> PaintKind {
    view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().fills[0].kind.clone())
}

#[gpui::test]
fn a_colour_field_stays_with_its_layer(cx: &mut TestAppContext) {
    use crate::overlays::picker::Target;
    use crate::panels::right::Key;
    let (view, cx) = blank(cx);
    let a = rectangle(&view, cx, (100., 100.), (200., 200.));
    let b = rectangle(&view, cx, (300., 100.), (400., 200.));
    let blue = PaintKind::Solid(vouy_design_core::doc::Color::from_hex("#0000ff").unwrap());
    let gradient = view.update(cx, |this, cx| {
        this.ed.select([b]);
        let stop = |pos, color| vouy_design_core::doc::GradientStop { pos, color };
        let stops = vec![stop(0., vouy_design_core::doc::Color::BLACK), stop(1., vouy_design_core::doc::Color::WHITE)];
        let handles = [Vec2::new(0.5, 0.), Vec2::new(0.5, 1.), Vec2::ZERO];
        this.change(cx, |n| n.fills[0].kind = PaintKind::LinearGradient { handles, stops: stops.clone() });
        this.ed.doc.get(b).unwrap().fills[0].kind.clone()
    });
    click(&view, cx, 150., 150.);
    focus_field(&view, cx, Key::Hex(Target::Fill(0)));
    click(&view, cx, 350., 150.);
    cx.run_until_parked();
    assert_eq!(only(&view, cx), b);
    assert_eq!(fill(&view, cx, b), gradient);

    click(&view, cx, 150., 150.);
    focus_field(&view, cx, Key::Hex(Target::Fill(0)));
    cx.simulate_input("0000ff");
    click(&view, cx, 350., 150.);
    cx.run_until_parked();
    assert_eq!(fill(&view, cx, a), blue);
    assert_eq!(fill(&view, cx, b), gradient);
}

#[gpui::test]
fn the_keyboard_comes_back_when_a_field_goes_away(cx: &mut TestAppContext) {
    use crate::panels::right::{Key, Prop};
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    focus_field(&view, cx, Key::Num(Prop::W));
    press(cx, "p");
    view.read_with(cx, |this, _| assert!(this.preview));
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace");
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(id).is_some(), "nothing is edited in the preview"));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(!this.preview));

    focus_field(&view, cx, Key::Num(Prop::W));
    press(cx, "z");
    view.read_with(cx, |this, _| assert!(this.ed.page_node().children.is_empty()));
    cx.run_until_parked();
    press(cx, "shift-z");
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children.len(), 1));
}

#[gpui::test]
fn escape_in_the_size_field_keeps_the_text(cx: &mut TestAppContext) {
    use crate::panels::right::{Key, Prop};
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("t");
    click(&view, cx, 120., 120.);
    cx.simulate_input("Hello");
    let id = view.read_with(cx, |this, _| this.text.as_ref().unwrap().id());
    let size = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            let NodeKind::Text(t) = &this.ed.doc.get(id).unwrap().kind else { panic!("not a text") };
            (t.content.clone(), t.style.font_size)
        })
    };
    let before = size(&view, cx);
    focus_field(&view, cx, Key::Num(Prop::FontSize));
    cx.simulate_input("48");
    assert_eq!(size(&view, cx).1, 48.);
    cx.simulate_keystrokes("escape");
    assert_eq!(size(&view, cx), before);
    cx.simulate_keystrokes("escape");
    assert_eq!(size(&view, cx), before);
}

#[gpui::test]
fn bold_can_be_taken_back_for_some_letters(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("t");
    click(&view, cx, 120., 120.);
    cx.simulate_input("Hello");
    cx.simulate_keystrokes("shift-left shift-left");
    let weight = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.text.as_ref().unwrap().current_style(&this.ed).unwrap().font_weight)
    };
    let plain = weight(&view, cx);
    press(cx, "b");
    assert_eq!(weight(&view, cx), 700);
    press(cx, "b");
    assert_eq!(weight(&view, cx), plain);
}

#[gpui::test]
fn undo_in_an_empty_text_takes_back_only_that(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    cx.simulate_keystrokes("t");
    click(&view, cx, 320., 320.);
    press(cx, "z");
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children, [id]));
}

#[gpui::test]
fn names_that_are_being_typed_count(cx: &mut TestAppContext) {
    use crate::panels::right::Key;
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| this.save_to(home().join("naming.vouydesign"), true, cx));
    cx.simulate_keystrokes("f2");
    focus_field(&view, cx, Key::LayerName);
    cx.simulate_input("Card");
    assert!(!cx.simulate_close(), "the new name is a change");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(id).unwrap().name, "Card"));
}

#[gpui::test]
fn space_is_let_go_when_the_canvas_loses_the_keyboard(cx: &mut TestAppContext) {
    use crate::panels::right::{Key, Prop};
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, _| this.space = true);
    focus_field(&view, cx, Key::Num(Prop::W));
    view.read_with(cx, |this, _| assert!(!this.space));
}

#[gpui::test]
fn a_name_without_the_ending_does_not_replace_a_design(cx: &mut TestAppContext) {
    let path = home().join("precious.vouydesign");
    std::fs::write(&path, "mine").unwrap();
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| this.save_to(home().join("precious"), true, cx));
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Replace(_)))));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
}

#[gpui::test]
fn safety_copies_belong_to_one_window_until_it_is_saved(cx: &mut TestAppContext) {
    use crate::documents::FileState;
    let mine = |name: &str| FileState::pending().into_iter().find(|e| e.name == name);
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| this.rename_document("Held", cx));
    for _ in 0..6 {
        cx.executor().advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
    }
    let folder = home().join("data/recovery");
    let folder = if folder.is_dir() { folder } else { vouy_design_core::paths::data_dir().join("recovery") };
    let copies = || std::fs::read_dir(&folder).unwrap().filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "vouydesign")).count();
    assert!(copies() > 0, "a copy is written");
    assert!(mine("Held").is_none(), "the window that made it still runs");

    let left = vouy_design_core::recovery::Recovery::new(&folder);
    let key = vouy_design_core::recovery::new_key();
    let mut doc = view.read_with(cx, |this, _| this.ed.doc.clone());
    doc.name = "Left behind".into();
    left.store(&key, None, None, "Left behind", &file::encode(&doc).unwrap()).unwrap();
    drop(left);
    let entry = mine("Left behind").unwrap();
    view.update(cx, |this, cx| this.recover(&entry, cx));
    assert!(mine("Left behind").is_none());
    view.update(cx, |this, cx| {
        assert_eq!(this.ed.doc.name, "Left behind");
        this.save_to(home().join("recovered.vouydesign"), false, cx);
    });
    assert!(!folder.join(format!("{key}.vouydesign")).exists(), "saving ends the copy");
}

#[gpui::test]
fn a_deleted_file_is_not_given_up_silently(cx: &mut TestAppContext) {
    let path = home().join("gone.vouydesign");
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    std::fs::remove_file(&path).unwrap();
    view.update(cx, |this, cx| this.seen_on_disk(DiskState::Missing, cx));
    assert!(!cx.simulate_close());
    cx.simulate_keystrokes("enter");
    assert!(path.exists(), "saving writes it again");
}

#[gpui::test]
fn a_picture_that_is_too_large_is_refused(cx: &mut TestAppContext) {
    let dir = home().join("large");
    std::fs::create_dir_all(&dir).unwrap();
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| {
        this.ed.place(&[id], Placement { w: Some(200_000.), h: Some(200_000.), ..Default::default() }).unwrap();
        cx.notify();
    });
    press(cx, "shift-e");
    view.update(cx, |this, _| {
        let Some(Dialog::Export(job)) = &mut this.dialog else { panic!("no export dialog") };
        job.dir = dir.clone();
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.toast.as_ref().is_some_and(|t| t.bad && t.text.contains("too large"))));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

/// A document that shows most of what the app can draw.
fn poster(this: &mut Workspace) {
    use vouy_design_core::canvas::{Draw, Mods, Shape, new_text};
    let ed = &mut this.ed;
    let color = |hex: &str| vouy_design_core::doc::Color::from_hex(hex).unwrap();
    let shape = |ed: &mut vouy_design_core::Editor, kind, name: &str, r: [f32; 4], fill: Option<&str>| {
        let mut draw = Draw::begin(ed, kind, Vec2::new(r[0], r[1]), None);
        draw.update(Vec2::new(r[0] + r[2], r[1] + r[3]), Mods::default(), 0.);
        let id = draw.finish(ed).unwrap().unwrap();
        ed.rename(id, name).unwrap();
        if let Some(hex) = fill {
            let c = color(hex);
            ed.edit_nodes(&[id], |n| n.fills = vec![Paint::solid(c)]).unwrap();
        }
        id
    };
    let write = |ed: &mut vouy_design_core::Editor, text: &str, x: f32, y: f32, px: f32, weight: u16, hex: &str| {
        let id = new_text(ed, Vec2::new(x, y)).unwrap();
        let c = color(hex);
        ed.set_text(id, text).unwrap();
        ed.edit_nodes(&[id], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                (t.style.font_size, t.style.font_weight) = (px, weight);
                t.style.fills = vec![Paint::solid(c)];
            }
        })
        .unwrap();
        let home = ed.doc.get(id).and_then(|n| n.parent).and_then(|p| ed.bounds(p)).map_or((0., 0.), |b| (b.x, b.y));
        ed.place(&[id], Placement { x: Some(x - home.0), y: Some(y - home.1), ..Default::default() }).unwrap();
        id
    };
    let phone = shape(ed, Shape::Frame, "Phone", [0., 0., 360., 640.], Some("F6F4EE"));
    ed.edit_nodes(&[phone], |n| n.corner_radii = [32.; 4]).unwrap();
    let hero = shape(ed, Shape::Rectangle, "Hero", [24., 24., 312., 250.], None);
    let (a, b) = (color("FF9A5A"), color("C2347A"));
    ed.edit_nodes(&[hero], |n| {
        n.corner_radii = [22.; 4];
        n.fills = vec![Paint {
            kind: PaintKind::LinearGradient {
                handles: [Vec2::new(0., 0.), Vec2::new(1., 1.), Vec2::new(1., 0.)],
                stops: vec![vouy_design_core::doc::GradientStop { pos: 0., color: a }, vouy_design_core::doc::GradientStop { pos: 1., color: b }],
            },
            ..Paint::solid(a)
        }];
    })
    .unwrap();
    shape(ed, Shape::Ellipse, "Sun", [190., 60., 110., 110.], Some("FFD9A0"));
    shape(ed, Shape::Star, "Star", [56., 64., 64., 64.], Some("FFF3DC"));
    write(ed, "Evening walk", 24., 296., 34., 600, "1E1A2B");
    write(ed, "Forty minutes along the river,\nthen back through the park.", 24., 346., 16., 400, "6B6577");
    let button = shape(ed, Shape::Rectangle, "Button", [24., 560., 312., 52.], Some("1E1A2B"));
    ed.edit_nodes(&[button], |n| {
        n.corner_radii = [26.; 4];
        n.effects = vec![Effect::DropShadow {
            offset: Vec2::new(0., 8.),
            radius: 20.,
            spread: 0.,
            show_behind: false,
            color: color("1E1A2B").with_alpha(0.3),
            visible: true,
        }];
    })
    .unwrap();
    write(ed, "Start", 158., 573., 18., 600, "FFFFFF");
    let desk = shape(ed, Shape::Frame, "Tablet", [420., 0., 520., 400.], Some("FFFFFF"));
    shape(ed, Shape::Polygon, "Hill", [450., 180., 220., 180.], Some("7FB069"));
    shape(ed, Shape::Ellipse, "Pond", [640., 280., 240., 80.], Some("6FA8DC"));
    write(ed, "Map", 450., 30., 28., 600, "1E1A2B");
    this.ed.doc.name = "Evening walk".into();
    this.open_layers.extend([phone, desk]);
    this.ed.select([hero]);
}

/// Files for the start screen.
fn recent_files() {
    use vouy_design_core::doc::{Color, Node, Rect};
    let mut prefs = vouy_design_core::prefs::Prefs::load();
    for (name, back, shape) in [("Walking app", "F6F4EE", "C2347A"), ("Poster", "1E1A2B", "FFD9A0"), ("Icons", "FFFFFF", "7FB069")] {
        let mut ed = vouy_design_core::Editor::blank(name);
        let page = ed.page();
        let mut frame = Node::frame(NodeId(0), Rect::new(0., 0., 440., 300.));
        frame.fills = vec![Paint::solid(Color::from_hex(back).unwrap())];
        let frame = ed.insert(frame, page, None).unwrap();
        let mut dot = Node { kind: NodeKind::Rectangle, ..Node::frame(NodeId(0), Rect::new(140., 60., 170., 170.)) };
        (dot.corner_radii, dot.fills) = ([85.; 4], vec![Paint::solid(Color::from_hex(shape).unwrap())]);
        ed.insert(dot, frame, None).unwrap();
        let path = home().join(format!("{name}.vouydesign"));
        std::fs::write(&path, file::encode(&ed.doc).unwrap()).unwrap();
        prefs.push_recent(&path);
    }
    prefs.save().unwrap();
}

fn named(this: &Workspace, name: &str) -> NodeId {
    this.ed.doc.nodes.values().find(|n| n.name == name).unwrap().id
}

/// The question before unsaved work is deleted.
fn left_over(this: &mut Workspace) {
    poster(this);
    let entry = |name: &str, original: Option<&str>| vouy_design_core::recovery::Entry {
        key: name.into(),
        name: name.into(),
        original: original.map(PathBuf::from),
        stamp: None,
        saved_at: std::time::SystemTime::now(),
        file: PathBuf::new(),
    };
    let entries = vec![entry("Poster", Some("/designs/Poster.vouydesign")), entry("Untitled", None), entry("Icons", None)];
    this.dialog = Some(Dialog::Recover(entries, Some("Untitled".into())));
}

fn styles(this: &mut Workspace) {
    use vouy_design_core::doc::StyleProperty;
    poster(this);
    for name in ["Hill", "Pond"] {
        let id = named(this, name);
        this.ed.create_style(name, StyleProperty::Fill, id).unwrap();
        this.ed.select([id]);
    }
    let choice = crate::panels::right::Choice::Style(StyleProperty::Fill);
    this.menu = Some((crate::overlays::menus::Menu::Choose(choice), point(px(1000.), px(360.))));
}

/// Saves pictures of the window when `VOUY_DESIGN_SHOTS` names a folder. Needs a Vulkan driver.
#[test]
fn pictures_of_the_window() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(PathBuf::from) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use vouy_design_core::prefs::ThemeChoice;
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    let shots: [(&str, ThemeChoice, (f32, f32), Setup); 29] = [
        ("dark", ThemeChoice::Dark, (1280., 820.), |this, _, _| poster(this)),
        ("light", ThemeChoice::Light, (1280., 820.), |this, _, _| poster(this)),
        ("empty", ThemeChoice::Dark, (1280., 820.), |_, _, _| {}),
        ("small", ThemeChoice::Light, (820., 540.), |this, _, _| {
            poster(this);
            let text = this.ed.doc.nodes.values().find(|n| matches!(&n.kind, NodeKind::Text(t) if t.content == "Evening walk")).unwrap().id;
            this.ed.select([text]);
        }),
        ("picker", ThemeChoice::Dark, (1280., 820.), |this, _, cx| {
            poster(this);
            this.open_picker(crate::overlays::picker::Target::Fill(0), point(px(1000.), px(300.)), cx);
        }),
        ("menu", ThemeChoice::Light, (1280., 820.), |this, window, cx| {
            poster(this);
            let _ = (window, cx);
            this.menu = Some((crate::overlays::menus::Menu::Canvas(Vec2::new(100., 100.)), point(px(500.), px(200.))));
        }),
        ("export", ThemeChoice::Dark, (1280., 820.), |this, window, cx| {
            poster(this);
            this.show_export(window, cx);
        }),
        ("shortcuts", ThemeChoice::Light, (1280., 820.), |this, window, cx| {
            poster(this);
            this.run(Cmd::Shortcuts, window, cx);
        }),
        ("text", ThemeChoice::Dark, (1280., 820.), |this, _, cx| {
            poster(this);
            let text = this.ed.doc.nodes.values().find(|n| matches!(&n.kind, NodeKind::Text(t) if t.content == "Evening walk")).unwrap().id;
            this.start_text(text, None, cx);
        }),
        ("home", ThemeChoice::Dark, (1280., 820.), |this, _, cx| this.show_home(cx)),
        ("home-light", ThemeChoice::Light, (1280., 820.), |this, _, cx| this.show_home(cx)),
        ("palette", ThemeChoice::Dark, (1280., 820.), |this, window, cx| {
            poster(this);
            this.open_finder(window, cx);
        }),
        ("palette-light", ThemeChoice::Light, (1280., 820.), |this, window, cx| {
            poster(this);
            this.open_finder(window, cx);
            let field = this.fields[&Key::Palette].0.clone();
            field.update(cx, |f, cx| f.replace_text_in_range(None, "st", window, cx));
        }),
        ("bar", ThemeChoice::Light, (1280., 820.), |this, _, _| {
            poster(this);
            let text = named(this, "Hill");
            this.ed.select([text]);
        }),
        ("many", ThemeChoice::Dark, (1280., 820.), |this, _, _| {
            poster(this);
            let ids = [named(this, "Hill"), named(this, "Pond")];
            this.ed.select(ids);
        }),
        ("assets", ThemeChoice::Dark, (1280., 820.), |this, window, cx| {
            poster(this);
            for name in ["Phone", "Pond", "Hill"] {
                let id = named(this, name);
                this.ed.create_component(id).unwrap();
            }
            this.run(Cmd::Tab(crate::panels::left::LeftTab::Assets), window, cx);
        }),
        ("narrow", ThemeChoice::Dark, (960., 640.), |this, _, _| poster(this)),
        ("turn", ThemeChoice::Light, (1280., 820.), |this, _, _| {
            poster(this);
            let hill = named(this, "Hill");
            this.ed.rotate(&[hill], 20.).unwrap();
            this.ed.select([hill]);
        }),
        ("hover", ThemeChoice::Dark, (1280., 820.), |this, _, _| {
            poster(this);
            this.ed.select([]);
        }),
        ("tools", ThemeChoice::Light, (1280., 820.), |this, _, cx| {
            poster(this);
            this.menu = Some((crate::overlays::menus::Menu::Tools(2), point(px(560.), px(760.))));
            cx.notify();
        }),
        ("present", ThemeChoice::Dark, (1280., 820.), |this, window, cx| {
            poster(this);
            this.run(Cmd::Preview, window, cx);
        }),
        ("layout", ThemeChoice::Dark, (1280., 1100.), |this, _, _| {
            poster(this);
            let tablet = named(this, "Tablet");
            this.ed.set_auto_layout(tablet, Some(vouy_design_core::doc::AutoLayout::default())).unwrap();
            this.ed.select([tablet]);
            let ink = vouy_design_core::doc::Color::BLACK;
            let shadow =
                Effect::DropShadow { offset: Vec2::new(0., 12.), radius: 30., spread: 0., show_behind: false, color: ink.with_alpha(0.3), visible: true };
            this.ed.edit_nodes(&[tablet], |n| n.effects = vec![shadow.clone(), Effect::LayerBlur { radius: 2., visible: true, progressive: None }]).unwrap();
        }),
        ("app-menu", ThemeChoice::Dark, (1280., 820.), |this, _, cx| {
            poster(this);
            this.menu = Some((crate::overlays::menus::Menu::App, point(px(20.), px(48.))));
            cx.notify();
        }),
        ("zoom-menu", ThemeChoice::Light, (1280., 820.), |this, _, cx| {
            poster(this);
            this.menu = Some((crate::overlays::menus::Menu::Zoom, point(px(960.), px(48.))));
            cx.notify();
        }),
        ("group", ThemeChoice::Dark, (1280., 520.), |this, _, _| {
            poster(this);
            let ids = [named(this, "Hill"), named(this, "Pond")];
            this.ed.group(&ids).unwrap();
        }),
        ("recover", ThemeChoice::Dark, (1280., 820.), |this, _, _| left_over(this)),
        ("recover-light", ThemeChoice::Light, (1280., 820.), |this, _, _| left_over(this)),
        ("styles", ThemeChoice::Dark, (1280., 820.), |this, _, _| styles(this)),
        ("styles-light", ThemeChoice::Light, (1280., 820.), |this, _, _| {
            styles(this);
            this.naming_style = this.ed.doc.styles.keys().next().cloned();
        }),
    ];
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    recent_files();
    for (name, theme, (w, h), setup) in shots {
        let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |view, window, cx| {
            view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.ed = crate::workspace::blank(cx);
                this.tiles.reset();
                this.prefs = vouy_design_core::prefs::Prefs { theme, recent: this.prefs.recent.clone(), ..Default::default() };
                setup(this, window, cx);
                this.fit_pending = true;
                cx.notify();
            });
        })
        .unwrap();
        // Tiles arrive over several frames, as time allows.
        for _ in 0..25 {
            std::thread::sleep(std::time::Duration::from_millis(16));
            cx.advance_clock(std::time::Duration::from_millis(40));
            cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
            cx.run_until_parked();
        }
        let pointer = cx
            .update_window(window.into(), |view, _, cx| {
                view.downcast::<Workspace>().unwrap().read_with(cx, |this, _| match name {
                    "turn" => this.selection_box().map(|c| point(px(c[1].x + 9.), px(c[1].y - 7.))),
                    "hover" => Some(point(px(700.), px(400.))),
                    _ => None,
                })
            })
            .unwrap();
        if let Some(position) = pointer {
            cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, ..Default::default() }), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
