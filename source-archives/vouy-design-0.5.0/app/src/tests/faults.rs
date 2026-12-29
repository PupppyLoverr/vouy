//! Faults that were found by using the window.

use super::shell::{place, press_at};
use super::*;
use crate::documents::FileState;
use crate::overlays::menus::Menu;
use crate::overlays::picker::Target;
use crate::panels::right::Prop;
use vouy_design_core::doc::{Color, Command, GradientStop, Node, Rect, StyleProperty, TextAutoResize};
use vouy_design_core::recovery::{Entry, Recovery, new_key};

fn undo(cx: &mut VisualTestContext) {
    press(cx, "z");
    cx.run_until_parked();
}

fn type_in(view: &Entity<Workspace>, cx: &mut VisualTestContext, key: Key, text: &str) {
    focus_field(view, cx, key);
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn count(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |this, _| this.ed.page_node().children.len())
}

/// A copy that a crash left behind.
fn left_behind(name: &str, original: Option<&std::path::Path>, stamp: Option<&file::Stamp>) -> Entry {
    home();
    let copies = Recovery::new(vouy_design_core::paths::data_dir().join("recovery"));
    let key = new_key();
    let mut doc = vouy_design_core::Editor::blank(name).doc;
    let page = doc.pages[0];
    let id = doc.alloc_id();
    Command::Insert { parent: page, index: 0, nodes: vec![Node::rectangle(id, Rect::new(0., 0., 10., 10.))] }.apply(&mut doc).unwrap();
    copies.store(&key, original, stamp, name, &file::encode(&doc).unwrap()).unwrap();
    drop(copies);
    FileState::pending().into_iter().find(|e| e.key == key).unwrap()
}

#[gpui::test]
fn saving_leaves_an_open_text_open(cx: &mut TestAppContext) {
    let path = home().join("typing.vouydesign");
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    cx.simulate_keystrokes("t");
    click(&view, cx, 120., 120.);
    cx.simulate_input("Hello");
    let id = only(&view, cx);
    let words = |doc: &vouy_design_core::doc::Document| doc.get(id).and_then(|n| n.kind.any_text()).map(|t| t.content.clone());
    press(cx, "s");
    assert_eq!(words(&file::load(&path).unwrap().doc).as_deref(), Some("Hello"), "what is typed is saved");
    view.read_with(cx, |this, _| assert_eq!(this.save_status().0, "Saved"));
    cx.simulate_input(" rest");
    cx.simulate_keystrokes("backspace");
    view.read_with(cx, |this, _| {
        assert_eq!(words(&this.ed.doc).as_deref(), Some("Hello res"));
        assert_eq!(this.save_status().0, "Edited");
        assert!(this.window_title().starts_with('•'));
    });
    press(cx, "s");
    cx.simulate_keystrokes("escape");
    assert_eq!(words(&file::load(&path).unwrap().doc).as_deref(), Some("Hello res"));
    undo(cx);
    view.read_with(cx, |this, _| assert_eq!(words(&this.ed.doc).as_deref(), Some("Hello")));
    undo(cx);
    assert_eq!(count(&view, cx), 0, "the layer and its first words are one step");
}

#[gpui::test]
fn keys_stay_in_an_open_menu(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let p = at(&view, cx, 500., 400.);
    view.update(cx, |this, cx| {
        this.menu = Some((Menu::Zoom, p));
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("right delete backspace shift-down");
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100]);
    view.read_with(cx, |this, _| assert!(this.menu.is_some()));
    // The first row zooms in. The way up from the first row leads to the last.
    let zoom = view.read_with(cx, |this, _| this.view.zoom);
    cx.simulate_keystrokes("down up");
    enter(cx);
    view.read_with(cx, |this, _| assert!(this.menu.is_none() && this.view.zoom > zoom));
    cx.run_until_parked();
    cx.simulate_keystrokes("right");
    assert_eq!(boxed(&view, cx, id)[0], 101, "the canvas has the keyboard again");

    view.update(cx, |this, cx| {
        this.menu = Some((Menu::Zoom, p));
        cx.notify();
    });
    cx.run_until_parked();
    let shown = view.read_with(cx, |this, _| this.shows(false));
    cx.simulate_keystrokes("up");
    enter(cx);
    view.read_with(cx, |this, _| assert_ne!(this.shows(false), shown, "the last row hides the right panel"));
    view.update(cx, |this, cx| {
        this.menu = Some((Menu::Zoom, p));
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.menu.is_none() && this.ed.is_selected(id)));
}

/// Presses and lets go of Enter.
pub fn enter(cx: &mut VisualTestContext) {
    let keystroke = gpui::Keystroke::parse("enter").unwrap();
    cx.simulate_event(gpui::KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[gpui::test]
fn delete_in_the_picker_removes_the_stop(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let stops = [0., 0.5, 1.].map(|pos| GradientStop { pos, color: Color::BLACK }).to_vec();
    let handles = [Vec2::new(0.5, 0.), Vec2::new(0.5, 1.), Vec2::ZERO];
    let p = at(&view, cx, 500., 200.);
    view.update(cx, |this, cx| {
        this.change(cx, |n| n.fills[0].kind = PaintKind::LinearGradient { handles, stops: stops.clone() });
        this.open_picker(Target::Fill(0), p, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("right delete");
    let PaintKind::LinearGradient { stops, .. } = fill(&view, cx, id) else { panic!("no gradient") };
    assert_eq!(stops.len(), 2);
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100]);
    cx.simulate_keystrokes("delete");
    assert_eq!(count(&view, cx), 1, "the last two stops stay, and so does the layer");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_keystrokes("delete");
    assert_eq!(count(&view, cx), 0);
}

#[gpui::test]
fn number_fields_take_whole_sums_or_nothing(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    for (typed, width) in [("10+20+30", 60), ("100*2+1", 201), ("20+100/4", 45), ("50*2*", 45), ("80abc", 45), ("70", 70), ("99999999", 1_000_000)] {
        type_in(&view, cx, Key::Num(Prop::W), typed);
        assert_eq!(boxed(&view, cx, id)[2], width, "{typed}");
    }
}

#[gpui::test]
fn a_hex_colour_brings_its_opacity(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let paint = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            let p = &this.ed.doc.get(id).unwrap().fills[0];
            let PaintKind::Solid(c) = p.kind else { panic!("no colour") };
            (c.to_hex(), (c.a * p.opacity * 255.).round() as i32)
        })
    };
    type_in(&view, cx, Key::Hex(Target::Fill(0)), "#FF000080");
    assert_eq!(paint(cx), ("FF0000".into(), 128));
    type_in(&view, cx, Key::Hex(Target::Fill(0)), "00FF00");
    assert_eq!(paint(cx), ("00FF00".into(), 128), "without alpha the opacity stays");
    type_in(&view, cx, Key::Hex(Target::Fill(0)), "00f4");
    assert_eq!(paint(cx), ("0000FF".into(), 0x44));
    type_in(&view, cx, Key::Hex(Target::Fill(0)), "FF00FF1");
    assert_eq!(paint(cx), ("0000FF".into(), 0x44), "seven digits are no colour");
    let p = at(&view, cx, 500., 200.);
    view.update(cx, |this, cx| this.open_picker(Target::Fill(0), p, cx));
    type_in(&view, cx, Key::PickerHex, "12345633");
    assert_eq!(paint(cx), ("123456".into(), 0x33));
}

#[gpui::test]
fn a_copy_is_made_by_a_real_drag_only(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let alt = Modifiers { alt: true, ..Default::default() };
    let p = at(&view, cx, 150., 150.);
    cx.simulate_click(p, alt);
    assert_eq!(count(&view, cx), 1);
    drag(&view, cx, (150., 150.), (350., 150.), alt);
    assert_eq!(count(&view, cx), 2);
    let copy = only(&view, cx);
    assert_eq!((boxed(&view, cx, id)[0], boxed(&view, cx, copy)[0]), (100, 300));
    undo(cx);
    assert_eq!(count(&view, cx), 1, "the copy and its move are one step");
    assert_eq!(only(&view, cx), id);
    press(cx, "shift-z");
    assert_eq!(count(&view, cx), 2);
    undo(cx);

    cx.simulate_mouse_down(p, MouseButton::Left, alt);
    let far = at(&view, cx, 400., 300.);
    cx.simulate_mouse_move(far, MouseButton::Left, alt);
    assert_eq!(count(&view, cx), 2);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(far, MouseButton::Left, alt);
    assert_eq!((count(&view, cx), only(&view, cx)), (1, id), "Escape takes the copy away");
    undo(cx);
    assert_eq!(count(&view, cx), 0, "nothing of it is left to undo");
}

#[gpui::test]
fn the_middle_button_leaves_a_drag_alone(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| this.save_to(home().join("middle.vouydesign"), true, cx));
    let (a, b) = (at(&view, cx, 150., 150.), at(&view, cx, 250., 150.));
    cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(b, MouseButton::Middle, Modifiers::default());
    cx.simulate_mouse_up(b, MouseButton::Middle, Modifiers::default());
    cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
    assert_eq!(boxed(&view, cx, id)[0], 200);
    view.read_with(cx, |this, _| assert!(this.save_status().0 == "Edited" && !this.ed.is_live()));
    undo(cx);
    assert_eq!(boxed(&view, cx, id)[0], 100);
}

#[gpui::test]
fn a_drag_with_the_text_tool_makes_a_box(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let resize = |cx: &mut VisualTestContext, id: NodeId| view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().kind.any_text().unwrap().auto_resize);
    cx.simulate_keystrokes("t");
    drag(&view, cx, (100., 100.), (300., 180.), Modifiers::default());
    cx.simulate_input("A long line of words that needs more than one line");
    cx.simulate_keystrokes("escape");
    let id = only(&view, cx);
    assert_eq!((boxed(&view, cx, id), resize(cx, id)), ([100, 100, 200, 80], TextAutoResize::None));
    undo(cx);
    assert_eq!(count(&view, cx), 0);
    cx.simulate_keystrokes("t");
    click(&view, cx, 400., 300.);
    cx.simulate_input("Hi");
    let id = only(&view, cx);
    assert_eq!(resize(cx, id), TextAutoResize::WidthAndHeight);
}

#[gpui::test]
fn a_tooltip_does_not_cover_the_menu_of_its_button(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let p = place(cx, "app-menu").center();
    cx.simulate_mouse_move(p, None, Modifiers::default());
    cx.executor().advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tip").is_some(), "the button has a tooltip");
    cx.simulate_click(p, Modifiers::default());
    cx.executor().advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.menu.is_some()));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("tip").is_none());
}

#[gpui::test]
fn the_pen_lands_on_whole_pixels(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    view.update(cx, |this, _| {
        this.prefs.snap = true;
        this.view.offset = Vec2::new(-264.4, -66.3);
    });
    cx.simulate_keystrokes("p");
    for (x, y) in [(100.3, 100.4), (200.7, 120.2), (150.1, 220.9)] {
        click(&view, cx, x, y);
    }
    cx.simulate_keystrokes("enter");
    let id = only(&view, cx);
    let b = view.read_with(cx, |this, _| this.ed.bounds(id).unwrap());
    for v in [b.x, b.y, b.w, b.h] {
        assert!((v - v.round()).abs() < 1e-3, "{b:?}");
    }
}

#[gpui::test]
fn other_copies_stay_on_offer(cx: &mut TestAppContext) {
    let entries: Vec<Entry> = ["One", "Two", "Three"].map(|name| left_behind(name, None, None)).to_vec();
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| {
        this.dialog = Some(Dialog::Recover(entries.clone(), None));
        cx.notify();
    });
    press_at(cx, "recover-open-0");
    let left = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| match &this.dialog {
            Some(Dialog::Recover(list, _)) => list.iter().map(|e| e.name.clone()).collect::<Vec<_>>(),
            _ => Vec::new(),
        })
    };
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.name, "One"));
    assert_eq!(left(cx), ["Two", "Three"]);

    // Work is only deleted after another question.
    press_at(cx, "recover-drop-0");
    assert!(left(cx).len() == 2 && FileState::pending().iter().any(|e| e.key == entries[1].key));
    press_at(cx, "recover-delete-0");
    assert_eq!(left(cx), ["Three"]);
    assert!(!FileState::pending().iter().any(|e| e.key == entries[1].key));

    // This window is in use now.
    let windows = cx.windows().len();
    press_at(cx, "recover-open-0");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), windows + 1);
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.ed.doc.name == "One"));
}

#[gpui::test]
fn unsaved_work_can_be_asked_for_later(cx: &mut TestAppContext) {
    let entry = left_behind("Later", None, None);
    let (view, cx) = blank(cx);
    cx.update(|window, cx| view.update(cx, |this, cx| this.run(Cmd::Recover, window, cx)));
    view.read_with(cx, |this, _| {
        let Some(Dialog::Recover(list, _)) = &this.dialog else { panic!("nothing is offered") };
        assert!(list.iter().any(|e| e.key == entry.key));
    });
    FileState::discard(&entry.key).unwrap();
}

#[gpui::test]
fn a_recovered_file_asks_only_when_the_file_changed(cx: &mut TestAppContext) {
    let path = home().join("crashed.vouydesign");
    let other = vouy_design_core::Editor::blank("Other").doc;
    let stamp = file::save_over(&path, &file::encode(&other).unwrap()).unwrap();
    let entry = left_behind("Crashed", Some(&path), Some(&stamp));
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| this.recover(&entry, cx));
    view.read_with(cx, |this, _| assert_eq!(this.save_status().0, "Edited"));
    press(cx, "s");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && !this.ed.is_dirty()));
    assert_eq!(file::load(&path).unwrap().doc.name, "Crashed");

    let entry = left_behind("Crashed again", Some(&path), Some(&stamp));
    view.update(cx, |this, cx| this.recover(&entry, cx));
    press(cx, "s");
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Conflict)), "the file is newer than the copy"));
}

#[gpui::test]
fn a_file_loaded_again_can_be_undone(cx: &mut TestAppContext) {
    let path = home().join("twice.vouydesign");
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("f");
    drag(&view, cx, (100., 100.), (400., 400.), Modifiers::default());
    let frame = only(&view, cx);
    let inner = rectangle(&view, cx, (150., 150.), (200., 200.));
    view.update(cx, |this, cx| {
        this.save_to(path.clone(), false, cx);
        this.open_layers.insert(frame);
        this.ed.select([inner]);
    });
    let mut theirs = file::load(&path).unwrap().doc;
    theirs.get_mut(inner).unwrap().name = "Theirs".into();
    for _ in 0..2 {
        file::save_over(&path, &file::encode(&theirs).unwrap()).unwrap();
        view.update(cx, |this, cx| this.seen_on_disk(DiskState::Changed, cx));
        theirs.get_mut(inner).unwrap().name = "Theirs again".into();
    }
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.get(inner).unwrap().name, "Theirs again");
        assert!(!this.ed.is_dirty() && this.ed.can_undo() && this.open_layers.contains(&frame));
        assert_eq!(this.ed.selection(), [inner]);
    });
    undo(cx);
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.get(inner).unwrap().name, "Rectangle 1");
        assert!(this.ed.is_dirty());
    });
    undo(cx);
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(inner).is_none(), "the steps from before are still there"));
    press(cx, "shift-z");
    press(cx, "shift-z");
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(inner).unwrap().name == "Theirs again" && !this.ed.is_dirty()));
}

#[gpui::test]
fn tables_and_lists_follow_a_file_that_is_loaded_again(cx: &mut TestAppContext) {
    use vouy_design_core::doc::VariableKind;
    let path = home().join("lists.vouydesign");
    let (view, cx) = blank(cx);
    let mut ed = vouy_design_core::Editor::blank("Lists");
    let coll = ed.add_variable_collection("C").unwrap();
    ed.add_variable(&coll, "first", VariableKind::Number, None).unwrap();
    let first = file::encode(&ed.doc).unwrap();
    ed.add_variable(&coll, "second", VariableKind::Number, None).unwrap();
    let second = file::encode(&ed.doc).unwrap();
    let shown = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            let ids = this.vars.rows.iter().filter_map(|r| match r {
                crate::panels::left::variables::Row::Variable { id, .. } => Some(id.clone()),
                _ => None,
            });
            ids.map(|id| this.ed.doc.variables[&id].name.clone()).collect::<Vec<_>>()
        })
    };
    file::save_over(&path, &first).unwrap();
    view.update(cx, |this, cx| {
        this.load(&path, cx);
        this.left_tab = crate::panels::left::LeftTab::Variables;
    });
    cx.run_until_parked();
    assert_eq!(shown(cx), ["first"]);
    file::save_over(&path, &second).unwrap();
    view.update(cx, |this, cx| this.load(&path, cx));
    cx.run_until_parked();
    assert_eq!(shown(cx), ["first", "second"]);
}

#[gpui::test]
fn a_finished_export_leaves_other_dialogs_alone(cx: &mut TestAppContext) {
    let dir = home().join("exports");
    std::fs::create_dir_all(&dir).unwrap();
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    press(cx, "shift-e");
    view.update(cx, |this, cx| {
        let Some(Dialog::Export(job)) = &mut this.dialog else { panic!("no export dialog") };
        job.dir = dir.clone();
        this.export(cx);
        this.dialog = Some(Dialog::Shortcuts);
    });
    for _ in 0..200 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| this.toast.is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    view.read_with(cx, |this, _| assert!(this.toast.is_some() && matches!(this.dialog, Some(Dialog::Shortcuts))));
}

#[gpui::test]
fn a_component_of_several_layers_is_one_step(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let a = rectangle(&view, cx, (100., 100.), (200., 200.));
    let b = rectangle(&view, cx, (300., 100.), (400., 200.));
    view.update(cx, |this, _| this.ed.select([a, b]));
    cx.update(|window, cx| view.update(cx, |this, cx| this.run(Cmd::Component, window, cx)));
    assert_eq!(count(&view, cx), 1);
    undo(cx);
    assert_eq!(count(&view, cx), 2);
    view.read_with(cx, |this, _| assert_eq!(this.ed.selection(), [a, b]));
}

#[gpui::test]
fn undo_shows_what_it_changed(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let a = rectangle(&view, cx, (100., 100.), (200., 200.));
    let b = rectangle(&view, cx, (300., 100.), (400., 200.));
    let first = view.update(cx, |this, _| {
        this.ed.select([a, b]);
        this.ed.page()
    });
    cx.simulate_keystrokes("delete");
    undo(cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.selection(), [a, b]));
    cx.simulate_keystrokes("delete");
    view.update(cx, |this, cx| {
        let page = this.ed.add_page(None).unwrap();
        this.go_to_page(page, cx);
        this.ed.undo().unwrap();
        this.ed.undo().unwrap();
        assert_eq!(this.ed.page(), first);
    });
}

#[gpui::test]
fn the_name_of_the_design_can_be_undone(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| this.rename_document("Shop", cx));
    undo(cx);
    view.read_with(cx, |this, _| assert!(this.ed.doc.name == "Untitled" && !this.ed.is_dirty()));
}

#[gpui::test]
fn the_keyboard_opens_a_layer_in_the_list(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("f");
    drag(&view, cx, (100., 100.), (400., 400.), Modifiers::default());
    let frame = only(&view, cx);
    let inner = rectangle(&view, cx, (150., 150.), (200., 200.));
    view.update(cx, |this, cx| {
        this.ed.select([frame]);
        this.open_layers.clear();
        cx.notify();
    });
    press_at(cx, "open-0");
    view.read_with(cx, |this, _| assert!(this.open_layers.contains(&frame) && this.layer_rows.contains(&inner)));
    cx.simulate_keystrokes("right");
    assert_eq!(boxed(&view, cx, frame)[0], 101, "the canvas keeps the keyboard");
    press_at(cx, "open-0");
    view.read_with(cx, |this, _| assert!(!this.open_layers.contains(&frame)));
    for _ in 0..40 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        if cx.update(|window, cx| view.read(cx).tree.is_focused(window)) {
            cx.simulate_keystrokes("right");
            view.read_with(cx, |this, _| assert!(this.open_layers.contains(&frame)));
            cx.simulate_keystrokes("down");
            assert_eq!(only(&view, cx), inner);
            cx.simulate_keystrokes("up left");
            view.read_with(cx, |this, _| assert!(!this.open_layers.contains(&frame) && this.ed.is_selected(frame)));
            return;
        }
    }
    panic!("no way to the list with the keyboard");
}

#[gpui::test]
fn a_style_gets_another_name(cx: &mut TestAppContext) {
    use crate::panels::right::Choice;
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let p = at(&view, cx, 500., 200.);
    let key = view.update(cx, |this, cx| {
        let key = this.ed.create_style("Old", StyleProperty::Fill, id).unwrap();
        this.menu = Some((Menu::Choose(Choice::Style(StyleProperty::Fill)), p));
        cx.notify();
        key
    });
    press_at(cx, "style-rename");
    cx.run_until_parked();
    cx.simulate_keystrokes(&format!("{}-a", md()));
    cx.simulate_input("Brand");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert!(this.ed.doc.style_name(&key) == "Brand" && this.menu.is_none()));
    undo(cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.style_name(&key), "Old"));
}

#[gpui::test]
fn it_is_told_when_copies_cannot_be_written(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, _| this.file.block_copies());
    for _ in 0..6 {
        cx.executor().advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
    }
    view.read_with(cx, |this, _| assert_eq!(this.save_status(), ("Unsaved work cannot be kept safe. Save soon.".into(), true)));
    view.update(cx, |this, cx| this.save_to(home().join("kept.vouydesign"), true, cx));
    view.read_with(cx, |this, _| assert_eq!(this.save_status().0, "Saved"));
}

/// Timing of a drag in a large design. Run with
/// `cargo test -p vouy-design --config 'profile.dev.opt-level=2' a_large_design_moves -- --ignored --nocapture`
#[gpui::test]
#[ignore]
fn a_large_design_moves(cx: &mut TestAppContext) {
    use std::time::Instant;
    use vouy_design_core::doc::{Node, Rect};
    let (view, cx) = blank(cx);
    let id = view.update(cx, |this, _| {
        let page = this.ed.page();
        let mut ids = Vec::new();
        for i in 0..5000u32 {
            let r = Rect::new((i % 100) as f32 * 14., (i / 100) as f32 * 18., 12., 14.);
            let n = if i % 5 == 0 { Node::text(NodeId(0), r, "Label", Default::default()) } else { Node::rectangle(NodeId(0), r) };
            ids.push(this.ed.insert(n, page, None).unwrap());
        }
        this.ed.select([ids[2151]]);
        this.prefs.snap = true;
        ids[2151]
    });
    cx.run_until_parked();
    let from = view.read_with(cx, |this, _| this.ed.bounds(id).unwrap());
    let (x, y) = (from.x + 6., from.y + 7.);
    let start = at(&view, cx, x, y);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    let mut times = Vec::new();
    for i in 1..=30 {
        let to = at(&view, cx, x + i as f32 * 4., y);
        let now = Instant::now();
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        times.push(now.elapsed().as_secs_f64() * 1000.);
    }
    println!("ms a move: {times:.1?}");
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::default());
}
