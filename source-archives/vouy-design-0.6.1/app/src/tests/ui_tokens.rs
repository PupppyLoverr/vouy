//! Design tokens in the window: a list of changes first, then one step.

use gpui::Bounds;
use vouy_design_core::doc::{Color, VariableKind, VariableValue};

use super::*;
use crate::extra::ExtraSheet;
use crate::overlays::dialogs::Ask;
use crate::panels::left::LeftTab;

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    cx.run_until_parked();
    let bounds: Bounds<Pixels> = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"));
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn tokens_are_shown_before_they_come_in(cx: &mut TestAppContext) {
    let folder = home().join("tokens-in");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("t.css"), ":root { --color-ink: #111111; --space-m: 12px }").unwrap();
    std::fs::write(folder.join("bad.css"), ":root { --a: var(--b); --b: var(--a) }").unwrap();
    let (view, cx) = open(OpenRequest::default(), cx);
    view.update(cx, |this, cx| {
        this.left_tab = LeftTab::Variables;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("vars-tokens").is_some(), "an empty list offers it");
    view.update_in(cx, |this, window, cx| this.picked(Ask::TokensIn, vec![folder.join("bad.css")], window, cx));
    cx.run_until_parked();
    press_at(cx, "tokens-apply");
    view.read_with(cx, |this, _| {
        assert!(this.extra.tokens.problem.as_ref().is_some_and(|p| p.contains("circle")));
        assert!(this.dialog.is_some() && this.ed.doc.variables.is_empty());
    });
    view.update_in(cx, |this, window, cx| this.picked(Ask::TokensIn, vec![folder.join("t.css")], window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("token-row-2").is_some());
    view.read_with(cx, |this, _| assert!(this.ed.doc.variables.is_empty(), "nothing happens before the click"));
    press_at(cx, "tokens-apply");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.ed.doc.variables.len() == 2));
    cx.simulate_keystrokes(&format!("{}-z", if cfg!(target_os = "macos") { "cmd" } else { "ctrl" }));
    view.read_with(cx, |this, _| assert!(this.ed.doc.variables.is_empty() && this.ed.doc.variable_collections.is_empty()));
}

#[gpui::test]
fn the_menu_of_the_table_exports_them(cx: &mut TestAppContext) {
    let folder = home().join("tokens-out");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let (view, cx) = open(OpenRequest::default(), cx);
    view.update(cx, |this, cx| {
        let c = this.ed.add_variable_collection("Brand").unwrap();
        this.ed.add_variable(&c, "ink", VariableKind::Color, Some(VariableValue::Color(Color::rgb(1, 2, 3)))).unwrap();
        this.left_tab = LeftTab::Variables;
        cx.notify();
    });
    press_at(cx, "vars-collection");
    assert!(cx.debug_bounds("tokens-in").is_some());
    press_at(cx, "tokens-out");
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Extra(ExtraSheet::TokensOut)))));
    press_at(cx, "tokens-tailwind");
    press_at(cx, "tokens-copy");
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(copied.starts_with("@theme {") && copied.contains("--color-ink"), "{copied}");
    let path = folder.join("theme.css");
    view.update_in(cx, |this, window, cx| this.picked(Ask::TokensOut, vec![path.clone()], window, cx));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), copied);
    // A typed name never replaces a file.
    std::fs::write(&path, "mine").unwrap();
    view.update_in(cx, |this, window, cx| this.picked(Ask::TokensOut, vec![path.clone()], window, cx));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
    view.read_with(cx, |this, _| assert!(this.dialog.is_some() && this.extra.tokens.problem.is_some()));
}
