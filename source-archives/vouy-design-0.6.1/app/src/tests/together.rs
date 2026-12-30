//! Features of different panels used on the same design, and names for screen readers.

#[allow(dead_code)]
#[path = "../../../crates/core/tests/common/sample.rs"]
mod sample;

use sample::{All, everything};
use serde_json::Value;

use super::shell::press_at;
use super::*;
use crate::panels::left::LeftTab;
use crate::panels::right::{Prop, RightTab};

fn shown(cx: &mut TestAppContext) -> (Entity<Workspace>, All, &mut VisualTestContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1280.), px(1700.)));
    let (ed, all) = everything();
    view.update(cx, |this, cx| {
        this.ed = ed;
        this.ed.mark_saved();
        this.home = false;
        cx.notify();
    });
    cx.run_until_parked();
    (view, all, cx)
}

fn run(view: &Entity<Workspace>, cx: &mut VisualTestContext, cmd: Cmd) {
    cx.update(|window, cx| view.update(cx, |this, cx| this.run(cmd, window, cx)));
    cx.run_until_parked();
}

fn type_in(view: &Entity<Workspace>, cx: &mut VisualTestContext, key: Key, text: &str) {
    let field = view.read_with(cx, |this, _| this.fields.get(&key).unwrap_or_else(|| panic!("no field {key:?}")).0.clone());
    cx.update(|window, cx| field.update(cx, |f, cx| f.edit(window, cx)));
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
fn undo_goes_back_through_all_panels(cx: &mut TestAppContext) {
    let (view, all, cx) = shown(cx);
    let start = view.read_with(cx, |this, _| (this.ed.doc.nodes.clone(), this.ed.doc.comments.clone(), this.ed.doc.variables.clone()));
    let card = all.cards[0];
    view.update(cx, |this, cx| {
        this.ed.select([card]);
        cx.notify();
    });
    cx.run_until_parked();

    // Design, the variables at the left, Prototype, the comments, and Inspect in between.
    type_in(&view, cx, Key::Num(Prop::X), "40");
    run(&view, cx, Cmd::Tab(LeftTab::Variables));
    let mode = view.read_with(cx, |this, _| this.ed.variable_collections().iter().find(|c| c.id == all.theme).unwrap().default_mode.clone());
    view.update(cx, |this, _| {
        let red = vouy_design_core::doc::Color::rgb(220, 30, 30);
        this.ed.set_variable(&all.accent, &mode, vouy_design_core::doc::VariableValue::Color(red)).unwrap();
    });
    run(&view, cx, Cmd::RightTab(RightTab::Prototype));
    view.update(cx, |this, _| this.ed.connect(card, all.sheet).unwrap());
    run(&view, cx, Cmd::RightTab(RightTab::Inspect));
    run(&view, cx, Cmd::Tab(LeftTab::Comments));
    view.update(cx, |this, _| this.ed.reply_comment(&all.thread, "Me", "Done").unwrap());
    cx.run_until_parked();
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.node(card).unwrap().transform.tx, 40.);
        assert_ne!(this.ed.doc.variables, start.2);
        assert_ne!(this.ed.doc.comments, start.1);
    });

    let undo = format!("{}-z", md());
    cx.update(|window, cx| {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.simulate_keystrokes(&undo);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.comments, start.1, "the answer was the last step"));
    cx.simulate_keystrokes(&undo);
    view.read_with(cx, |this, _| assert_ne!(this.ed.doc.variables, start.2));
    cx.simulate_keystrokes(&undo);
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.variables, start.2);
        assert_eq!(this.ed.node(card).unwrap().transform.tx, 40.);
    });
    cx.simulate_keystrokes(&undo);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.nodes, start.0, "four steps for four changes"));
    let redo = format!("{}-shift-z", md());
    cx.simulate_keystrokes(&[redo.as_str(); 4].join(" "));
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.comments[0].messages.len(), 3));
}

#[gpui::test]
fn a_design_with_everything_is_saved_and_opened_again(cx: &mut TestAppContext) {
    let (view, all, cx) = shown(cx);
    let path = home().join("Everything.vouydesign");
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    let nodes = view.read_with(cx, |this, _| {
        assert!(!this.ed.is_dirty());
        this.ed.doc.nodes.clone()
    });
    let (again, cx) = open(OpenRequest { path: Some(path), ..Default::default() }, &mut cx.cx);
    for id in [all.home, all.detail, all.card, all.button, all.cards[1]] {
        again.update(cx, |this, cx| {
            assert_eq!(this.ed.doc.nodes, nodes);
            assert!(this.toast.is_none() && this.dialog.is_none());
            this.ed.select([id]);
            cx.notify();
        });
        for (tab, _) in RightTab::ALL {
            run(&again, cx, Cmd::RightTab(tab));
        }
    }
    again.read_with(cx, |this, _| assert!(!this.ed.is_dirty() && !this.ed.can_undo(), "looking at it changes nothing"));
}

#[gpui::test]
fn corners_that_differ_read_mixed(cx: &mut TestAppContext) {
    let (view, all, cx) = shown(cx);
    let card = all.cards[0];
    let read =
        |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| crate::panels::right::shown(this.read(Prop::Radius), Prop::Radius));
    view.update(cx, |this, _| {
        this.ed.select([card]);
        this.ed.edit_nodes(&[card], |n| n.corner_radii = [8.; 4]).unwrap();
    });
    assert_eq!(read(&view, cx), "8");
    view.update(cx, |this, _| this.ed.edit_nodes(&[card], |n| n.corner_radii = [8., 0., 8., 0.]).unwrap());
    assert_eq!(read(&view, cx), "Mixed");
}

#[gpui::test]
fn a_switch_shows_that_instances_differ(cx: &mut TestAppContext) {
    let (view, all, cx) = shown(cx);
    let on = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| all.cards.map(|c| this.ed.instance_properties(c).unwrap().into_iter().find(|p| p.name == "Progress").unwrap().value))
    };
    use vouy_design_core::doc::PropValue::Bool;
    assert_eq!(on(&view, cx), [Bool(true), Bool(false)]);
    view.update(cx, |this, cx| {
        this.ed.select(all.cards);
        cx.notify();
    });
    cx.simulate_accessibility_activation();
    let switch = controls(cx).into_iter().find(|c| c.name.as_deref() == Some("Progress")).expect("the switch has the name of the property");
    assert!(switch.text.to_lowercase().contains("mixed"), "{}", switch.text);
    let at = (0..8).map(|i| format!("value-switch-{i}")).find(|n| cx.debug_bounds(Box::leak(n.clone().into_boxed_str())).is_some()).unwrap();
    press_at(cx, Box::leak(at.into_boxed_str()));
    assert_eq!(on(&view, cx), [Bool(true), Bool(true)]);
}

pub struct Control {
    pub role: String,
    pub name: Option<String>,
    pub text: String,
}

/// What a screen reader is told about the controls of the last frame.
pub fn controls(cx: &mut VisualTestContext) -> Vec<Control> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let json = cx.update(|window, _| window.debug_a11y_tree_json()).expect("a tree for screen readers");
    if let Some(path) = std::env::var_os("VOUY_DESIGN_TREE") {
        std::fs::write(path, &json).unwrap();
    }
    fn walk(v: &Value, out: &mut Vec<Control>) {
        match v {
            Value::Object(m) => {
                if let Some(role) = m.get("role").and_then(Value::as_str) {
                    let name = m.get("label").and_then(Value::as_str).filter(|n| !n.trim().is_empty()).map(String::from);
                    let mut own = m.clone();
                    own.remove("children");
                    out.push(Control { role: role.into(), name, text: Value::Object(own).to_string() });
                }
                m.values().for_each(|v| walk(v, out));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&serde_json::from_str(&json).unwrap(), &mut out);
    out
}

#[gpui::test]
fn every_control_has_a_name_for_screen_readers(cx: &mut TestAppContext) {
    let (view, all, cx) = shown(cx);
    cx.simulate_accessibility_activation();
    let (mut seen, mut nameless) = (0, Vec::new());
    let mut check = |cx: &mut VisualTestContext, place: &str| {
        for c in controls(cx) {
            if !matches!(
                c.role.as_str(),
                "Button" | "Tab" | "Switch" | "ComboBox" | "RadioButton" | "TextInput" | "Slider" | "MenuItem" | "ListItem" | "TreeItem"
            ) {
                continue;
            }
            seen += 1;
            if c.name.is_none() {
                nameless.push(format!("{place}: {}", c.text));
            }
        }
    };
    for tab in [LeftTab::Layers, LeftTab::Assets, LeftTab::Variables, LeftTab::Find, LeftTab::Comments, LeftTab::Review] {
        run(&view, cx, Cmd::Tab(tab));
        check(cx, &format!("{tab:?}"));
    }
    view.update(cx, |this, _| this.shelf.show_blocks = true);
    run(&view, cx, Cmd::Tab(LeftTab::Assets));
    check(cx, "blocks");
    for id in [None, Some(all.home), Some(all.card), Some(all.button), Some(all.cards[0]), Some(all.detail)] {
        view.update(cx, |this, cx| {
            this.ed.select(id);
            cx.notify();
        });
        for (tab, _) in RightTab::ALL {
            run(&view, cx, Cmd::RightTab(tab));
            check(cx, &format!("{tab:?} of {id:?}"));
        }
    }
    for cmd in [Cmd::Palette, Cmd::Export, Cmd::Shortcuts] {
        run(&view, cx, cmd);
        check(cx, &format!("{cmd:?}"));
        cx.simulate_keystrokes("escape");
    }
    nameless.dedup();
    assert!(nameless.is_empty(), "controls without a name:\n{}", nameless.join("\n"));
    assert!(seen > 500, "{seen}");
}
