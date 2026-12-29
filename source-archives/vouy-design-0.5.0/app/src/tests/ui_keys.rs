//! The window without a mouse: menus, dialogs, the start screen and the panels.

use super::faults::enter;
use super::shell::{place, press_at};
use super::*;
use crate::overlays::menus::Menu;

fn start(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (view, cx) = open(OpenRequest::default(), cx);
    view.update(cx, |this, cx| this.show_home(cx));
    cx.run_until_parked();
    (view, cx)
}

fn show(view: &Entity<Workspace>, cx: &mut VisualTestContext, menu: Menu, at: (f32, f32)) {
    view.update(cx, |this, cx| {
        this.menu = Some((menu, point(px(at.0), px(at.1))));
        cx.notify();
    });
    cx.run_until_parked();
}

fn tab(cx: &mut VisualTestContext, times: usize) {
    for _ in 0..times {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
    }
}

/// Turns the wheel over the open menu until a row shows, then clicks it.
fn click_row(cx: &mut VisualTestContext, row: &'static str) {
    let menu = point(px(120.), px(300.));
    for _ in 0..60 {
        let p = place(cx, row).center();
        if p.y < px(700.) {
            cx.simulate_mouse_move(p, None, Modifiers::default());
            cx.simulate_click(p, Modifiers::default());
            cx.run_until_parked();
            return;
        }
        cx.simulate_mouse_move(menu, None, Modifiers::default());
        cx.simulate_event(gpui::ScrollEvent { position: menu, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-40.))), ..Default::default() });
        cx.run_until_parked();
    }
    panic!("{row} never shows");
}

#[gpui::test]
fn every_part_of_the_app_menu_answers_a_click(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    show(&view, cx, Menu::App, (20., 48.));
    click_row(cx, "row-Shortcuts");
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Shortcuts))));
    press_at(cx, "sheet-close");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none(), "the button closes the sheet"));
    show(&view, cx, Menu::App, (20., 48.));
    click_row(cx, "row-About");
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::About))));
}

#[gpui::test]
fn paste_over_and_replace_answer_a_click(cx: &mut TestAppContext) {
    for row in ["row-Fine(PasteOver)", "row-Fine(PasteReplace)"] {
        let (view, cx) = blank(cx);
        let a = rectangle(&view, cx, (100., 100.), (140., 130.));
        press(cx, "c");
        let b = rectangle(&view, cx, (300., 300.), (400., 400.));
        show(&view, cx, Menu::Canvas(Vec2::new(350., 350.)), (20., 60.));
        click_row(cx, "more-commands");
        click_row(cx, row);
        view.read_with(cx, |this, _| {
            assert!(this.menu.is_none(), "{row}");
            let layers = &this.ed.page_node().children;
            let over = row.contains("Over");
            assert_eq!((layers.len(), layers.contains(&a), layers.contains(&b)), (2 + over as usize, true, over), "{row}");
        });
    }
}

#[gpui::test]
fn arrows_move_in_the_canvas_menu(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let p = at(&view, cx, 150., 150.);
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("down down up right left delete");
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100]);
    view.read_with(cx, |this, _| assert!(this.menu.is_some()));
    enter(cx);
    view.read_with(cx, |this, _| assert!(matches!(this.menu, Some((Menu::Same, _))), "Enter runs the marked row, which opens another menu"));
    cx.simulate_keystrokes("down");
    enter(cx);
    view.read_with(cx, |this, _| assert!(this.menu.is_none() && this.ed.is_selected(id)));
}

#[gpui::test]
fn dialogs_and_the_menu_close_with_escape_on_the_start_screen(cx: &mut TestAppContext) {
    let (view, cx) = start(cx);
    press_at(cx, "app-menu");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.menu.is_some()));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.menu.is_none() && this.home));
    for which in 0..2 {
        view.update(cx, |this, cx| {
            this.dialog = Some(if which == 0 { Dialog::Shortcuts } else { Dialog::Recover(Vec::new(), None) });
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.home, "{which}"));
    }
}

#[gpui::test]
fn tab_reaches_the_sizes_on_the_start_screen(cx: &mut TestAppContext) {
    let mut names = Vec::new();
    for n in 1..16 {
        let (view, cx) = start(cx);
        tab(cx, n);
        enter(cx);
        view.read_with(cx, |this, _| {
            if let [id] = this.ed.selection()
                && !this.home
            {
                names.push(this.ed.doc.get(*id).unwrap().name.clone());
            }
        });
    }
    assert!(names.contains(&"Phone".into()) && names.len() > 2, "{names:?}");
}

#[gpui::test]
fn tab_chooses_the_answer_of_a_question(cx: &mut TestAppContext) {
    let mut cancelled = 0;
    for n in 1..5 {
        let (view, cx) = blank(cx);
        rectangle(&view, cx, (100., 100.), (200., 200.));
        view.update(cx, |this, cx| {
            this.dialog = Some(Dialog::Replace(home().join(format!("asked-{n}.vouydesign"))));
            cx.notify();
        });
        cx.run_until_parked();
        tab(cx, n);
        enter(cx);
        cx.run_until_parked();
        view.read_with(cx, |this, _| assert!(this.dialog.is_none(), "{n}"));
        cancelled += !home().join(format!("asked-{n}.vouydesign")).exists() as usize;
    }
    // The first of the two buttons is Cancel, and Tab goes round in the dialog.
    assert_eq!(cancelled, 2);
}

#[gpui::test]
fn tab_reaches_the_controls_of_the_panels(cx: &mut TestAppContext) {
    let mut made = false;
    for n in 1..20 {
        let (view, cx) = blank(cx);
        let id = rectangle(&view, cx, (100., 100.), (200., 200.));
        for _ in 0..n {
            cx.simulate_keystrokes("shift-tab");
            cx.run_until_parked();
        }
        enter(cx);
        made |= view.read_with(cx, |this, _| this.ed.doc.get(id).is_some_and(|n| !n.export_settings.is_empty()));
        // The first closes what Enter opened, and the button has the keyboard again.
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| assert!(view.read(cx).focus.is_focused(window), "Escape gives the canvas the keyboard, {n}"));
    }
    assert!(made, "the export button is reached");
}

#[gpui::test]
fn a_control_that_gets_the_keyboard_scrolls_into_view(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    cx.simulate_resize(size(px(1280.), px(420.)));
    cx.run_until_parked();
    let bottom = place(cx, "add-export").bottom();
    assert!(bottom > px(420.), "it is out of sight at first");
    for _ in 0..20 {
        let keystroke = gpui::Keystroke::parse("shift-tab").unwrap();
        cx.simulate_event(gpui::KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
        cx.run_until_parked();
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        cx.run_until_parked();
    }
    view.read_with(cx, |this, _| assert!(this.scrolls.panel.offset().y < px(0.)));
}

#[gpui::test]
fn the_search_finds_the_start_sizes(cx: &mut TestAppContext) {
    let (view, cx) = start(cx);
    press(cx, "k");
    cx.simulate_input("phone");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let frame = only(&view, cx);
    view.read_with(cx, |this, _| assert!(!this.home && this.ed.doc.get(frame).unwrap().name == "Phone"));
}

#[gpui::test]
fn the_search_tells_layers_with_one_name_apart(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    for (x, name) in [(100., "Left"), (400., "Right")] {
        cx.simulate_keystrokes("f");
        drag(&view, cx, (x, 100.), (x + 200., 300.), Modifiers::default());
        let frame = only(&view, cx);
        let inner = rectangle(&view, cx, (x + 20., 150.), (x + 80., 200.));
        view.update(cx, |this, _| {
            this.ed.rename(frame, name).unwrap();
            this.ed.rename(inner, "Twin").unwrap();
        });
    }
    press(cx, "k");
    cx.simulate_input("twin");
    cx.run_until_parked();
    view.read_with(cx, |this, _| {
        let notes: Vec<_> = this.finder.as_ref().unwrap().found.iter().filter(|f| f.label == "Twin").map(|f| f.note.clone()).collect();
        assert_eq!(notes.len(), 2);
        assert!(notes.iter().any(|n| n.starts_with("Left")) && notes.iter().any(|n| n.starts_with("Right")), "{notes:?}");
    });
}

#[gpui::test]
fn a_message_that_nothing_happened_shows_no_check_mark(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let icon = |cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.toast.as_ref().unwrap().icon());
    press(cx, "alt-e");
    assert_eq!(icon(cx), "info");
    view.update(cx, |this, cx| this.say("Saved.", false, cx));
    assert_eq!(icon(cx), "check");
    view.update(cx, |this, cx| this.say("It broke.", true, cx));
    assert_eq!(icon(cx), "alert");
}

#[test]
fn the_scroll_bar_shows_only_when_there_is_more() {
    let view = gpui::Bounds::new(point(px(10.), px(20.)), size(px(200.), px(300.)));
    assert!(crate::ui::bar_of(view, px(0.), px(0.)).is_none());
    let top = crate::ui::bar_of(view, px(300.), px(0.)).unwrap();
    let end = crate::ui::bar_of(view, px(300.), px(-300.)).unwrap();
    assert!(top.top() < end.top() && end.bottom() < view.bottom() && top.right() < view.right());
    assert_eq!(top.size.height, px(144.));
}
