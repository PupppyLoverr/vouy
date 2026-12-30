//! The eyedropper, and the finer settings of texts, layouts and variables.

use gpui::Bounds;
use vouy_design_core::doc::{Color, Rect, TextDirection, Variable, VariableKind, VariableValue};

use super::*;
use crate::commands::Cmd;
use crate::extra::ExtraCmd;
use crate::extra::vision::Vision;
use crate::overlays::picker::Target;
use crate::panels::right::Prop;

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    cx.run_until_parked();
    let bounds: Bounds<Pixels> = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"));
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

/// A square of 100 with a color.
fn square(view: &Entity<Workspace>, cx: &mut VisualTestContext, x: f32, color: Color) -> NodeId {
    let id = view.update(cx, |this, cx| {
        let page = this.ed.page();
        let mut n = vouy_design_core::doc::Node::rectangle(NodeId(0), Rect::new(x, 300., 100., 100.));
        n.fills = vec![Paint::solid(color)];
        let id = this.ed.insert(n, page, None).unwrap();
        this.ed.select([id]);
        cx.notify();
        id
    });
    settle(view, cx);
    id
}

/// Draws until every tile is there.
fn settle(view: &Entity<Workspace>, cx: &mut VisualTestContext) {
    for _ in 0..20 {
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
}

fn fill(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> Vec<Paint> {
    view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().fills.clone())
}

fn open(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |this, _| this.extra.dropper.is_some())
}

#[gpui::test]
fn the_eyedropper_takes_a_color_from_the_canvas(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let (red, blue) = (Color::rgb(200, 40, 30), Color::rgb(20, 60, 220));
    let from = square(&view, cx, 300., red);
    let to = square(&view, cx, 450., blue);
    let steps = view.read_with(cx, |this, _| this.ed.steps());

    cx.simulate_keystrokes("i");
    assert!(open(&view, cx));
    cx.simulate_keystrokes("escape");
    assert!(!open(&view, cx), "Escape ends it");
    assert_eq!(only(&view, cx), to, "and nothing else");

    cx.simulate_keystrokes("i");
    let middle = at(&view, cx, 350., 350.);
    cx.simulate_mouse_move(middle, None, Modifiers::default());
    settle(&view, cx);
    click(&view, cx, 350., 350.);
    assert!(!open(&view, cx));
    assert_eq!(fill(&view, cx, to), [Paint::solid(red)]);
    assert_eq!(fill(&view, cx, from), [Paint::solid(red)]);
    assert_eq!(only(&view, cx), to, "the press selects nothing");
    view.read_with(cx, |this, _| assert_eq!(this.ed.steps(), steps + 1, "one undo step"));

    // Without a selection the color is copied.
    cx.simulate_keystrokes("escape i");
    click(&view, cx, 350., 350.);
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("#C8281E"));
}

#[gpui::test]
fn the_picker_gets_the_color_of_the_design(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let (red, blue) = (Color::rgb(200, 40, 30), Color::rgb(20, 60, 220));
    square(&view, cx, 300., red);
    let to = square(&view, cx, 450., blue);
    // What is seen changes, and the color that is picked does not.
    view.update(cx, |this, cx| this.see_as(Vision::Gray, cx));
    view.update(cx, |this, cx| this.open_picker(Target::Fill(0), point(px(900.), px(200.)), cx));
    press_at(cx, "picker-dropper");
    view.read_with(cx, |this, _| assert!(this.picker.is_none() && this.extra.dropper.is_some()));
    settle(&view, cx);
    click(&view, cx, 350., 350.);
    view.read_with(cx, |this, _| match this.ed.doc.get(to).unwrap().fills[0].kind {
        PaintKind::Solid(c) => assert_eq!(c.to_hex(), red.to_hex()),
        _ => panic!("not a plain color"),
    });
    view.read_with(cx, |this, _| {
        assert!(this.picker.is_some(), "the picker is back");
        assert_eq!((this.tiles.vision, this.extra.vision), (Vision::Gray, Vision::Gray));
    });
    press_at(cx, "picker-dropper");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.picker.is_some() && this.extra.dropper.is_none()));
    assert!(view.read_with(cx, |this, _| this.can(Cmd::Extra(ExtraCmd::PickColor))));

    // Another picker takes the place of the glass and of the picker it came from.
    press_at(cx, "picker-dropper");
    view.update(cx, |this, cx| this.open_picker(Target::Page, point(px(900.), px(200.)), cx));
    settle(&view, cx);
    view.read_with(cx, |this, _| assert!(this.extra.dropper.is_none() && this.picker.as_ref().is_some_and(|p| p.target == Target::Page)));
}

#[gpui::test]
fn a_text_gets_space_and_a_direction(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = view.update(cx, |this, cx| {
        let id = vouy_design_core::canvas::new_text(&mut this.ed, Vec2::new(300., 300.)).unwrap();
        this.ed.set_text(id, "One\nTwo").unwrap();
        this.ed.select([id]);
        cx.notify();
        id
    });
    let tall = boxed(&view, cx, id)[3];
    press_at(cx, "more-Text");
    focus_field(&view, cx, Key::Num(Prop::ParagraphSpacing));
    cx.simulate_input("20");
    cx.simulate_keystrokes("enter");
    assert_eq!(boxed(&view, cx, id)[3], tall + 20);
    press_at(cx, "direction-2");
    view.read_with(cx, |this, _| match &this.ed.doc.nodes[&id].kind {
        NodeKind::Text(t) => assert_eq!((t.direction, t.style.paragraph_spacing), (TextDirection::Rtl, 20.)),
        _ => panic!("not a text"),
    });
}

#[gpui::test]
fn the_first_layer_goes_on_top(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    square(&view, cx, 300., Color::BLACK);
    square(&view, cx, 450., Color::WHITE);
    cx.simulate_keystrokes(&format!("{}-a shift-a", md()));
    let id = only(&view, cx);
    press_at(cx, "switch-First layer on top");
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(id).unwrap().kind.frame_props().unwrap().auto_layout.unwrap().reverse_z));
    cx.simulate_keystrokes(&format!("{}-z", md()));
    view.read_with(cx, |this, _| assert!(!this.ed.doc.get(id).unwrap().kind.frame_props().unwrap().auto_layout.unwrap().reverse_z));
}

#[gpui::test]
fn a_variable_is_offered_where_its_menu_says(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = view.update(cx, |this, cx| {
        let c = this.ed.add_variable_collection("Theme").unwrap();
        let id = this.ed.add_variable(&c, "Ink", VariableKind::Color, Some(VariableValue::Color(Color::BLACK))).unwrap();
        cx.notify();
        id
    });
    let shape = square(&view, cx, 300., Color::WHITE);
    let scopes = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            let v: &Variable = &this.ed.doc.variables[&id];
            (v.scopes.clone(), this.ed.variables_for(shape, "fills/0").len())
        })
    };
    press_at(cx, "tab-variable");
    let row = cx.debug_bounds("var-row-0").expect("the row").center();
    cx.simulate_mouse_move(row, None, Modifiers::default());
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::default());
    press_at(cx, "var-scopes");
    press_at(cx, "scope-TEXT_FILL");
    assert_eq!(scopes(&view, cx), (vec!["TEXT_FILL".to_string()], 0));
    press_at(cx, "scope-SHAPE_FILL");
    assert_eq!(scopes(&view, cx), (vec!["TEXT_FILL".to_string(), "SHAPE_FILL".into()], 1));
    press_at(cx, "scope-all");
    assert_eq!(scopes(&view, cx), (vec![], 1));
}
