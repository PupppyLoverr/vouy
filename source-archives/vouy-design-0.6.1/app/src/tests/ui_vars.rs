//! Variables, find and replace, renaming and comments, with real mouse and keys.

use gpui::Bounds;
use vouy_design_core::doc::{Color, Variable, VariableKind, VariableValue};
use vouy_design_core::ops::Same;

use super::*;
use crate::overlays::menus::Menu;
use crate::panels::left::LeftTab;
use crate::panels::right::Prop;

type View = Entity<Workspace>;

fn place(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.run_until_parked();
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"))
}

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    let p = place(cx, name).center();
    cx.simulate_mouse_move(p, None, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_click(p, Modifiers::default());
    cx.run_until_parked();
}

fn press_twice(cx: &mut VisualTestContext, name: &'static str) {
    let p = place(cx, name);
    // The name, clear of the button at the end.
    let at = point(p.left() + px(44.), p.center().y);
    press_twice_at(cx, at);
}

fn press_twice_at(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_mouse_move(position, None, Modifiers::default());
    for click_count in [1, 2] {
        let modifiers = Modifiers::default();
        cx.simulate_event(gpui::MouseDownEvent { position, modifiers, button: MouseButton::Left, click_count, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position, modifiers, button: MouseButton::Left, click_count });
    }
    cx.run_until_parked();
}

fn press_right(cx: &mut VisualTestContext, name: &'static str) {
    let p = place(cx, name).center();
    cx.simulate_mouse_move(p, None, Modifiers::default());
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
}

fn pull(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    let half = point((from.x + to.x) / 2., (from.y + to.y) / 2.);
    let keys = Modifiers::default();
    cx.simulate_mouse_move(from, None, keys);
    cx.simulate_mouse_down(from, MouseButton::Left, keys);
    cx.simulate_mouse_move(half, MouseButton::Left, keys);
    cx.simulate_mouse_move(to, MouseButton::Left, keys);
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, keys);
    cx.run_until_parked();
}

/// The names of the variables, in the order of the table.
fn names(view: &View, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let c = this.open_collection().expect("a collection").id.clone();
        this.ed.variables_in(&c).iter().map(|v| v.name.clone()).collect()
    })
}

fn variable(view: &View, cx: &mut VisualTestContext, name: &str) -> Variable {
    view.read_with(cx, |this, _| this.ed.doc.variables.values().find(|v| v.name == name).unwrap_or_else(|| panic!("no {name}")).clone())
}

/// What a variable is in the mode of the given place.
fn value(view: &View, cx: &mut VisualTestContext, name: &str, mode: usize) -> VariableValue {
    let v = variable(view, cx, name);
    view.read_with(cx, |this, _| {
        let mode = this.ed.doc.variable_collections[&v.collection].modes[mode].id.clone();
        this.ed.variable_value(&v.id, &mode).unwrap()
    })
}

fn color(hex: &str) -> VariableValue {
    VariableValue::Color(Color::from_hex(hex).unwrap())
}

/// Makes a collection with variables, the way the core does it.
fn stock(view: &View, cx: &mut VisualTestContext, modes: &[&str], list: &[(&str, VariableKind, VariableValue)]) {
    view.update(cx, |this, cx| {
        let c = this.ed.add_variable_collection("Theme").unwrap();
        for (i, name) in modes.iter().enumerate() {
            if i == 0 {
                let first = this.ed.doc.variable_collections[&c].modes[0].id.clone();
                this.ed.rename_variable_mode(&c, &first, name).unwrap();
            } else {
                this.ed.add_variable_mode(&c, name).unwrap();
            }
        }
        for (name, kind, value) in list {
            this.ed.add_variable(&c, name, *kind, Some(value.clone())).unwrap();
        }
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_tabs_open_by_mouse_and_key(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let tab = |view: &View, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.left_tab);
    for (name, wanted) in [
        ("tab-component", LeftTab::Assets),
        ("tab-variable", LeftTab::Variables),
        ("tab-search", LeftTab::Find),
        ("tab-comment", LeftTab::Comments),
        ("tab-layers", LeftTab::Layers),
    ] {
        press_at(cx, name);
        assert_eq!(tab(&view, cx), wanted);
    }
    for (key, wanted) in [("alt-3", LeftTab::Variables), ("alt-4", LeftTab::Find), ("alt-5", LeftTab::Comments), ("alt-1", LeftTab::Layers)] {
        cx.simulate_keystrokes(key);
        assert_eq!(tab(&view, cx), wanted, "{key}");
    }
    press(cx, "f");
    assert_eq!(tab(&view, cx), LeftTab::Find);
    cx.simulate_input("word");
    view.read_with(cx, |this, cx| assert_eq!(this.draft_text(Key::FindText, cx), "word", "the field has the keyboard at once"));
}

#[gpui::test]
fn a_table_is_made_from_nothing(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    press_at(cx, "tab-variable");
    press_at(cx, "vars-first");
    cx.simulate_input("Theme");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert_eq!(this.open_collection().unwrap().name, "Theme"));

    for (item, name) in [("add-color", "Brand/Main"), ("add-number", "Gap"), ("add-text", "Greeting"), ("add-switch", "Beta")] {
        view.update(cx, |this, cx| {
            this.vars.picked.clear();
            cx.notify();
        });
        press_at(cx, "vars-add");
        press_at(cx, item);
        cx.simulate_input(name);
        cx.simulate_keystrokes("enter");
    }
    assert_eq!(names(&view, cx), ["Brand/Main", "Gap", "Greeting", "Beta"]);
    let kinds = ["Brand/Main", "Gap", "Greeting", "Beta"].map(|n| variable(&view, cx, n).kind);
    assert_eq!(kinds, [VariableKind::Color, VariableKind::Number, VariableKind::String, VariableKind::Boolean]);

    press_at(cx, "vars-add-mode");
    cx.simulate_input("Dark");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| {
        let modes: Vec<_> = this.open_collection().unwrap().modes.iter().map(|m| m.name.clone()).collect();
        assert_eq!(modes[1..], ["Dark"]);
    });

    // Gap is the first row, since folders come last. Its value in the second mode:
    press_at(cx, "value-0-1");
    cx.simulate_input("12");
    cx.simulate_keystrokes("up enter");
    assert_eq!(value(&view, cx, "Gap", 1), VariableValue::Number(13.));
    assert_eq!(value(&view, cx, "Gap", 0), VariableValue::Number(8.));
    press_at(cx, "value-1-0");
    cx.simulate_input("Hello");
    cx.simulate_keystrokes("enter");
    assert_eq!(value(&view, cx, "Greeting", 0), VariableValue::String("Hello".into()));
    let before = value(&view, cx, "Beta", 1);
    let switch = place(cx, "value-2-1");
    cx.simulate_click(point(switch.left() + px(20.), switch.center().y), Modifiers::default());
    assert_ne!(value(&view, cx, "Beta", 1), before);
    press(cx, "z");
    assert_eq!(value(&view, cx, "Beta", 1), before, "a switch is one step");
    press(cx, "z");
    press(cx, "z");
    assert_eq!(value(&view, cx, "Gap", 1), VariableValue::Number(8.), "and so is a typed value");
}

#[gpui::test]
fn wrong_and_untouched_values_change_nothing(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    stock(&view, cx, &["Light"], &[("Ratio", VariableKind::Number, VariableValue::Number(1.23456))]);
    press_at(cx, "tab-variable");
    let state = view.read_with(cx, |this, _| this.ed.state());
    press_at(cx, "value-0-0");
    cx.simulate_keystrokes("enter");
    press_at(cx, "value-0-0");
    cx.simulate_input("many");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert!(this.toast.as_ref().is_some_and(|t| t.bad)));
    press_at(cx, "value-0-0");
    cx.simulate_input("5");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert_eq!(this.ed.state(), state));
    assert_eq!(value(&view, cx, "Ratio", 0), VariableValue::Number(1.23456));
    // A press elsewhere takes what was typed.
    press_at(cx, "value-0-0");
    cx.simulate_input("7");
    click(&view, cx, 400., 400.);
    assert_eq!(value(&view, cx, "Ratio", 0), VariableValue::Number(7.));
}

#[gpui::test]
fn the_picker_changes_a_color_and_its_layers(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (300., 300.), (400., 400.));
    stock(&view, cx, &["Light"], &[("Brand", VariableKind::Color, color("336699"))]);
    view.update(cx, |this, _| {
        let v = this.ed.doc.variables.keys().next().unwrap().clone();
        this.ed.bind(&[id], "fills/0", &v).unwrap();
    });
    press_at(cx, "tab-variable");
    press_at(cx, "value-0-0");
    view.read_with(cx, |this, _| assert!(this.picker.is_some()));
    focus_field(&view, cx, Key::PickerHex);
    cx.simulate_input("ff0000");
    cx.simulate_keystrokes("enter");
    assert_eq!(value(&view, cx, "Brand", 0), color("ff0000"));
    assert_eq!(fill(&view, cx, id), PaintKind::Solid(Color::from_hex("ff0000").unwrap()));
    press(cx, "z");
    assert_eq!(value(&view, cx, "Brand", 0), color("336699"));
}

#[gpui::test]
fn rows_move_rename_copy_and_go(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let n = |v: f32| VariableValue::Number(v);
    stock(
        &view,
        cx,
        &["Base"],
        &[
            ("One", VariableKind::Number, n(1.)),
            ("Two", VariableKind::Number, n(2.)),
            ("Three", VariableKind::Number, n(3.)),
            ("Space/Small", VariableKind::Number, n(4.)),
        ],
    );
    press_at(cx, "tab-variable");
    // Under the third row.
    let (one, three) = (place(cx, "var-row-0"), place(cx, "var-row-2"));
    pull(cx, one.center(), point(three.center().x, three.bottom() - px(4.)));
    assert_eq!(names(&view, cx), ["Two", "Three", "One", "Space/Small"]);
    press(cx, "z");
    assert_eq!(names(&view, cx), ["One", "Two", "Three", "Space/Small"], "a move is one step");
    // Into the folder, which is the fourth row.
    let folder = place(cx, "var-row-3");
    pull(cx, one.center(), folder.center());
    assert!(names(&view, cx).contains(&"Space/One".into()));
    press(cx, "z");

    press_at(cx, "var-row-1");
    cx.simulate_keystrokes("alt-up");
    assert_eq!(names(&view, cx)[..2], ["Two", "One"]);
    cx.simulate_keystrokes("alt-down alt-down");
    assert_eq!(names(&view, cx)[..3], ["One", "Three", "Two"]);
    cx.simulate_keystrokes("f2");
    cx.simulate_input("Space/Two");
    cx.simulate_keystrokes("enter");
    assert!(names(&view, cx).contains(&"Space/Two".into()));
    press_twice(cx, "var-row-0");
    cx.simulate_input("First");
    cx.simulate_keystrokes("enter");
    assert!(names(&view, cx).contains(&"First".into()));

    press_at(cx, "var-row-0");
    press(cx, "d");
    assert_eq!(names(&view, cx).len(), 5);
    cx.simulate_keystrokes("delete");
    assert_eq!(names(&view, cx).len(), 4);
    press_right(cx, "var-row-1");
    press_at(cx, "var-folder");
    cx.simulate_input("New/Home");
    cx.simulate_keystrokes("enter");
    assert!(names(&view, cx).contains(&"New/Home/Three".into()), "{:?}", names(&view, cx));
}

#[gpui::test]
fn folders_fold_rename_and_go(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let red = color("ff0000");
    stock(&view, cx, &["Base"], &[("Brand/Main", VariableKind::Color, red.clone()), ("Brand/Soft", VariableKind::Color, red)]);
    press_at(cx, "tab-variable");
    let rows = |view: &View, cx: &mut VisualTestContext| {
        cx.run_until_parked();
        view.read_with(cx, |this, _| this.vars.rows.len())
    };
    assert_eq!(rows(&view, cx), 3);
    press_at(cx, "var-row-0");
    assert_eq!(rows(&view, cx), 1);
    press_at(cx, "var-row-0");
    press_right(cx, "var-row-0");
    press_at(cx, "folder-rename");
    cx.simulate_input("House");
    cx.simulate_keystrokes("enter");
    assert_eq!(names(&view, cx), ["House/Main", "House/Soft"]);
    press_right(cx, "var-row-0");
    press_at(cx, "folder-delete");
    assert!(names(&view, cx).is_empty());
    press(cx, "z");
    assert_eq!(names(&view, cx).len(), 2);
}

#[gpui::test]
fn a_value_follows_another_variable(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let list = [
        ("Blue", VariableKind::Color, color("0000ff")),
        ("Link", VariableKind::Color, color("ff0000")),
        ("Size", VariableKind::Number, VariableValue::Number(1.)),
    ];
    stock(&view, cx, &["Base"], &list);
    press_at(cx, "tab-variable");
    let link = variable(&view, cx, "Link").id;
    press_at(cx, "follow-1-0");
    view.read_with(cx, |this, _| assert_eq!(this.vars.listed.len(), 1, "only another color"));
    cx.simulate_input("bl");
    cx.simulate_keystrokes("enter");
    assert_eq!(value(&view, cx, "Link", 0), color("0000ff"));
    // The other way round would be a circle.
    press_at(cx, "follow-0-0");
    view.read_with(cx, |this, _| assert!(this.vars.listed.is_empty()));
    cx.simulate_keystrokes("escape");
    press_at(cx, "value-1-0");
    press_at(cx, "follow-end");
    view.read_with(cx, |this, _| {
        let v = &this.ed.doc.variables[&link];
        assert!(v.values.values().all(|v| *v == color("0000ff")), "the value stays");
    });
}

#[gpui::test]
fn modes_and_collections_have_menus(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    stock(&view, cx, &["Light", "Dark"], &[("Gap", VariableKind::Number, VariableValue::Number(4.))]);
    press_at(cx, "tab-variable");
    let modes = |view: &View, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.open_collection().unwrap().modes.iter().map(|m| m.name.clone()).collect::<Vec<_>>())
    };
    press_at(cx, "mode-1");
    press_at(cx, "mode-left");
    assert_eq!(modes(&view, cx), ["Dark", "Light"]);
    press_at(cx, "mode-0");
    press_at(cx, "mode-default");
    view.read_with(cx, |this, _| {
        let c = this.open_collection().unwrap();
        assert_eq!(c.default_mode, c.modes[0].id);
    });
    press_at(cx, "mode-0");
    press_at(cx, "mode-copy");
    assert_eq!(modes(&view, cx).len(), 3);
    press_at(cx, "mode-2");
    press_at(cx, "mode-rename");
    cx.simulate_input("Night");
    cx.simulate_keystrokes("enter");
    assert_eq!(modes(&view, cx)[2], "Night");
    press_at(cx, "mode-2");
    press_at(cx, "mode-delete");
    assert_eq!(modes(&view, cx).len(), 2);

    press_at(cx, "vars-collection");
    press_at(cx, "collection-copy");
    press_at(cx, "vars-collection");
    press_at(cx, "collection-rename");
    cx.simulate_input("Second");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| {
        let all: Vec<_> = this.ed.variable_collections().iter().map(|c| c.name.clone()).collect();
        assert_eq!(all, ["Second", "Theme"], "sorted by name");
        assert_eq!(this.open_collection().unwrap().name, "Second");
    });
    press_at(cx, "vars-collection");
    press_at(cx, "collection-1");
    view.read_with(cx, |this, _| assert_eq!(this.open_collection().unwrap().name, "Theme"));
    press_at(cx, "vars-collection");
    press_at(cx, "collection-delete");
    view.read_with(cx, |this, _| assert_eq!(this.ed.variable_collections().len(), 1));
}

#[gpui::test]
fn many_columns_scroll_with_their_heads(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let names: Vec<String> = (0..60).map(|i| format!("Step {i}")).collect();
    let list: Vec<_> = names.iter().map(|n| (n.as_str(), VariableKind::Number, VariableValue::Number(1.))).collect();
    stock(&view, cx, &["A", "B", "C", "D", "E", "F", "G"], &list);
    press_at(cx, "tab-variable");
    let (head, cell, name) = (place(cx, "mode-1"), place(cx, "value-0-1"), place(cx, "var-row-0"));
    cx.simulate_mouse_move(cell.center(), None, Modifiers::default());
    cx.run_until_parked();
    let wheel = |cx: &mut VisualTestContext, x: f32, y: f32| {
        let delta = gpui::ScrollDelta::Pixels(point(px(x), px(y)));
        cx.simulate_event(gpui::ScrollEvent { position: cell.center(), delta, ..Default::default() });
        cx.run_until_parked();
    };
    wheel(cx, -60., 0.);
    assert_eq!(place(cx, "value-0-1").left(), cell.left() - px(60.));
    assert_eq!(place(cx, "mode-1").left(), head.left() - px(60.));
    assert_eq!(place(cx, "var-row-0"), name, "the names stay");
    wheel(cx, 0., -56.);
    assert_eq!(place(cx, "var-row-3").top(), name.top() + px(28.), "up and down goes to the list");
}

#[gpui::test]
fn enter_keeps_the_variable_a_field_has(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (300., 300.), (400., 400.));
    let n = VariableValue::Number;
    stock(&view, cx, &["Base"], &[("One", VariableKind::Number, n(10.)), ("Two", VariableKind::Number, n(20.)), ("Three", VariableKind::Number, n(30.))]);
    press_at(cx, "bind-Num(W)");
    cx.simulate_input("t");
    cx.simulate_keystrokes("down enter");
    assert_eq!(boxed(&view, cx, id)[2], 30);
    press_at(cx, "chip-Num(W)");
    cx.simulate_keystrokes("enter");
    assert_eq!(boxed(&view, cx, id)[2], 30);
}

#[gpui::test]
fn fields_take_and_leave_a_variable(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (300., 300.), (400., 400.));
    stock(
        &view,
        cx,
        &["Light", "Dark"],
        &[
            ("Wide", VariableKind::Number, VariableValue::Number(160.)),
            ("Round", VariableKind::Number, VariableValue::Number(12.)),
            ("Brand", VariableKind::Color, color("336699")),
        ],
    );
    press_at(cx, "bind-Num(W)");
    view.read_with(cx, |this, _| assert_eq!(this.vars.listed.len(), 2, "numbers only"));
    cx.simulate_input("wi");
    cx.simulate_keystrokes("enter");
    assert_eq!(boxed(&view, cx, id)[2], 160);
    let bindings = |view: &View, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.bindings(id).len());
    assert_eq!(bindings(&view, cx), 1);

    // The corner field stands for all four corners.
    press_at(cx, "bind-Num(Radius)");
    cx.simulate_keystrokes("down down up enter");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(id).unwrap().corner_radii, [12.; 4]));
    assert_eq!(bindings(&view, cx), 5);
    press_at(cx, "unbind-Num(Radius)");
    assert_eq!(bindings(&view, cx), 1);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(id).unwrap().corner_radii, [12.; 4], "the value stays"));

    press_at(cx, "bind-Paint(Fill(0))");
    press_at(cx, "listed-0");
    assert_eq!(fill(&view, cx, id), PaintKind::Solid(Color::from_hex("336699").unwrap()));
    place(cx, "chip-Paint(Fill(0))");
    press(cx, "z");
    assert_eq!(bindings(&view, cx), 1, "binding is one step");
}

#[gpui::test]
fn an_equals_sign_asks_for_a_variable(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (300., 300.), (400., 400.));
    stock(&view, cx, &["Light"], &[("Tall", VariableKind::Number, VariableValue::Number(50.))]);
    focus_field(&view, cx, Key::Num(Prop::H));
    cx.simulate_input("=");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(matches!(this.menu, Some((Menu::Bind(_), _)))));
    cx.simulate_input("ta");
    cx.simulate_keystrokes("enter");
    assert_eq!(boxed(&view, cx, id)[3], 50);
}

#[gpui::test]
fn a_value_becomes_a_variable(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (300., 300.), (400., 400.));
    press_at(cx, "bind-Num(W)");
    cx.simulate_input("Card width");
    press_at(cx, "bind-new");
    assert_eq!(value(&view, cx, "Card width", 0), VariableValue::Number(100.));
    view.read_with(cx, |this, _| assert_eq!(this.ed.bindings(id).len(), 1));
    press(cx, "z");
    view.read_with(cx, |this, _| assert!(this.ed.doc.variables.is_empty() && this.ed.doc.variable_collections.is_empty(), "all of it is one step"));
}

#[gpui::test]
fn the_picker_binds_a_color(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (300., 300.), (400., 400.));
    stock(&view, cx, &["Light"], &[("Brand", VariableKind::Color, color("336699"))]);
    view.update(cx, |this, cx| this.open_picker(crate::overlays::picker::Target::Fill(0), point(px(1000.), px(300.)), cx));
    press_at(cx, "picker-variable");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert!(this.picker.is_none() && this.ed.bindings(id).len() == 1));
}

#[gpui::test]
fn a_page_and_a_layer_choose_their_mode(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (300., 300.), (400., 400.));
    stock(&view, cx, &["Light", "Dark"], &[("Brand", VariableKind::Color, color("ffffff"))]);
    view.update(cx, |this, cx| {
        let v = this.ed.doc.variables.values().next().unwrap().clone();
        let dark = this.ed.doc.variable_collections[&v.collection].modes[1].id.clone();
        this.ed.set_variable(&v.id, &dark, color("000000")).unwrap();
        this.ed.bind(&[id], "fills/0", &v.id).unwrap();
        this.ed.select([]);
        cx.notify();
    });
    let shown = |view: &View, cx: &mut VisualTestContext| fill(view, cx, id);
    press_at(cx, "layer-mode-0");
    press_at(cx, "mode-choice-2");
    assert_eq!(shown(&view, cx), PaintKind::Solid(Color::from_hex("000000").unwrap()));
    click(&view, cx, 350., 350.);
    press_at(cx, "layer-mode-0");
    press_at(cx, "mode-choice-1");
    assert_eq!(shown(&view, cx), PaintKind::Solid(Color::from_hex("ffffff").unwrap()));
    press_at(cx, "layer-mode-0");
    press_at(cx, "mode-choice-0");
    assert_eq!(shown(&view, cx), PaintKind::Solid(Color::from_hex("000000").unwrap()), "the layer follows its page again");
}

/// Three rectangles with a name, side by side.
fn trio(view: &View, cx: &mut VisualTestContext, names: [&str; 3]) -> [NodeId; 3] {
    let mut x = 300.;
    let ids = names.map(|name| {
        let id = rectangle(view, cx, (x, 300.), (x + 50., 350.));
        x += 80.;
        view.update(cx, |this, _| this.ed.rename(id, name).unwrap());
        id
    });
    view.update(cx, |this, cx| {
        this.ed.select([]);
        cx.notify();
    });
    ids
}

fn layer_name(view: &View, cx: &mut VisualTestContext, id: NodeId) -> String {
    view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().name.clone())
}

#[gpui::test]
fn finds_steps_and_replaces(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let ids = trio(&view, cx, ["Card one", "card two", "Button"]);
    press(cx, "f");
    cx.simulate_input("card");
    cx.run_until_parked();
    let found = |view: &View, cx: &mut VisualTestContext| {
        cx.run_until_parked();
        view.read_with(cx, |this, _| this.seek.found.len())
    };
    assert_eq!(found(&view, cx), 2);
    press_at(cx, "find-Aa");
    assert_eq!(found(&view, cx), 1);
    press_at(cx, "find-Aa");
    press_at(cx, "find-Ab|");
    assert_eq!(found(&view, cx), 2);
    press_at(cx, "match-1");
    let second = only(&view, cx);
    press_at(cx, "find-next");
    assert_ne!(only(&view, cx), second);
    press_at(cx, "find-back");
    assert_eq!(only(&view, cx), second);

    // The new text holds the old one and is not replaced twice.
    focus_field(&view, cx, Key::FindWith);
    cx.simulate_input("card card");
    press_at(cx, "match-0");
    press_at(cx, "replace-one");
    press_at(cx, "replace-one");
    let mut all = ids.map(|id| layer_name(&view, cx, id));
    all.sort();
    assert_eq!(all, ["Button", "card card one", "card card two"]);
    press(cx, "z");
    press(cx, "z");
    press_at(cx, "replace-all");
    assert_eq!(layer_name(&view, cx, ids[0]), "card card one");
    press(cx, "z");
    assert_eq!(layer_name(&view, cx, ids[0]), "Card one", "all of them are one step");

    press_at(cx, "find-select");
    view.read_with(cx, |this, _| assert_eq!(this.ed.selection().len(), 2));
    press_at(cx, "find-Names");
    press_at(cx, "find-Names");
    press_at(cx, "find-Text");
    assert_eq!(found(&view, cx), 2);
    press_at(cx, "find-Names");
    assert_eq!(found(&view, cx), 0, "one of the two stays on");
}

#[gpui::test]
fn a_broken_expression_is_told_and_groups_work(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let ids = trio(&view, cx, ["a1", "b2", "c"]);
    press(cx, "f");
    press_at(cx, "find-.*");
    focus_field(&view, cx, Key::FindText);
    cx.simulate_input("(");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.seek.error.as_ref().is_some_and(|e| e.contains("regular expression"))));
    focus_field(&view, cx, Key::FindText);
    cx.simulate_input(r"([a-z])(\d)");
    focus_field(&view, cx, Key::FindWith);
    cx.simulate_input("$2$1");
    press_at(cx, "replace-all");
    assert_eq!(ids.map(|id| layer_name(&view, cx, id)), ["1a", "2b", "c"]);
}

#[gpui::test]
fn searching_all_pages_goes_to_the_page(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    trio(&view, cx, ["Card", "Card", "Button"]);
    let (first, second) = view.update(cx, |this, cx| {
        let first = this.ed.page();
        let second = this.ed.add_page(None).unwrap();
        this.page_changed();
        this.view.offset = Vec2::new(-5000., 0.);
        cx.notify();
        (first, second)
    });
    view.read_with(cx, |this, _| assert_eq!(this.ed.page(), second));
    press(cx, "f");
    cx.simulate_input("card");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.seek.found.is_empty()));
    press_at(cx, "place-All pages");
    press_at(cx, "match-0");
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.page(), first);
        assert_eq!(this.ed.selection().len(), 1);
    });
    // Limited to the selection, and it needs one.
    press_at(cx, "place-Selection");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!(this.seek.found.len(), 1));
}

#[gpui::test]
fn many_layers_get_new_names(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let ids = trio(&view, cx, ["Old A", "Old B", "Old C"]);
    press(cx, "a");
    cx.simulate_keystrokes("f2");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Rename))));
    cx.simulate_input("Card ");
    press_at(cx, "token-{nnn}");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let mut new = ids.map(|id| layer_name(&view, cx, id));
    new.sort();
    assert_eq!(new, ["Card 001", "Card 002", "Card 003"]);
    view.read_with(cx, |this, _| assert!(this.dialog.is_none()));

    cx.simulate_keystrokes("f2");
    focus_field(&view, cx, Key::RenameFind);
    cx.simulate_input("card");
    focus_field(&view, cx, Key::RenameTo);
    cx.simulate_input("Tile");
    press_at(cx, "rename-all");
    assert!(layer_name(&view, cx, ids[0]).starts_with("Tile 00"));
    press(cx, "z");
    assert!(layer_name(&view, cx, ids[0]).starts_with("Card 00"), "one step");
    cx.simulate_keystrokes("f2 escape");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none()));
}

#[gpui::test]
fn alike_layers_are_selected_from_the_menu(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let ids = trio(&view, cx, ["A", "B", "C"]);
    view.update(cx, |this, cx| {
        this.ed.edit_nodes(&ids[..2], |n| n.fills = vec![Paint::solid(Color::from_hex("ff0000").unwrap())]).unwrap();
        cx.notify();
    });
    click(&view, cx, 325., 325.);
    let p = at(&view, cx, 325., 325.);
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::default());
    press_at(cx, "select-same");
    view.read_with(cx, |this, _| assert!(matches!(this.menu, Some((Menu::Same, _)))));
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| view.update(cx, |this, cx| this.run(Cmd::Same(Same::Fill), window, cx)));
    view.read_with(cx, |this, _| assert_eq!(this.ed.selection().len(), 2));
    press(cx, "shift-a");
    assert_eq!(only(&view, cx), ids[2]);
    press(cx, "alt-a");
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.selection().len(), 1);
        assert!(this.toast.is_some(), "nothing else looks the same");
    });
}

fn write_comment(view: &View, cx: &mut VisualTestContext, at: (f32, f32), text: &str) -> String {
    cx.simulate_keystrokes("c");
    click(view, cx, at.0, at.1);
    cx.run_until_parked();
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |this, _| this.ed.doc.comments.last().expect("a thread").id.clone())
}

fn pin(view: &View, cx: &mut VisualTestContext, id: &str) -> Vec2 {
    view.read_with(cx, |this, _| {
        let t = this.ed.doc.comments.iter().find(|t| t.id == id).unwrap();
        this.ed.thread_position(t)
    })
}

#[gpui::test]
fn a_comment_is_written_answered_and_resolved(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (300., 300.), (400., 400.));
    let thread = write_comment(&view, cx, (350., 350.), "Too dark?");
    view.read_with(cx, |this, _| {
        let t = &this.ed.doc.comments[0];
        assert_eq!((t.messages[0].text.as_str(), t.messages[0].author.as_str(), t.anchor.node), ("Too dark?", "You", Some(id)));
        assert_eq!(this.tool, Tool::Select);
    });
    cx.simulate_input("A bit lighter");
    press_at(cx, "comment-send");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.comments[0].messages.len(), 2));

    press_at(cx, "message-edit-1");
    cx.simulate_input("Much lighter");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| {
        let m = &this.ed.doc.comments[0].messages[1];
        assert!(m.text == "Much lighter" && m.edited.is_some());
    });
    press_at(cx, "message-delete-1");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.comments[0].messages.len(), 1));

    // The pin follows its layer.
    let before = pin(&view, cx, &thread);
    view.update(cx, |this, cx| {
        this.ed.place(&[id], Placement { x: Some(340.), ..Default::default() }).unwrap();
        cx.notify();
    });
    assert_eq!(pin(&view, cx, &thread).x, before.x + 40.);

    press_at(cx, "comment-resolve");
    view.read_with(cx, |this, _| assert!(this.ed.doc.comments[0].resolved && this.talk.open.is_none()));
    press_at(cx, "tab-comment");
    press_at(cx, "comments-all");
    press_at(cx, "thread-0");
    view.read_with(cx, |this, _| assert!(this.talk.open.is_some()));
    press_at(cx, "comment-delete");
    view.read_with(cx, |this, _| assert!(this.ed.doc.comments.is_empty()));
    press(cx, "z");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.comments.len(), 1));
}

#[gpui::test]
fn a_pin_moves_opens_and_hides(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let thread = write_comment(&view, cx, (350., 350.), "Here");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.talk.open.is_none(), "Escape closes the thread"));
    // The pin stands above its place.
    let (from, to) = (at(&view, cx, 360., 338.), at(&view, cx, 460., 388.));
    pull(cx, from, to);
    let now = pin(&view, cx, &thread);
    assert_eq!((now.x.round(), now.y.round()), (450., 400.));
    view.read_with(cx, |this, _| assert!(this.talk.open.is_none(), "a drag does not open it"));
    press(cx, "z");
    assert_eq!(pin(&view, cx, &thread).x.round(), 350.);
    let p = at(&view, cx, 360., 338.);
    cx.simulate_click(p, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!(this.talk.open.as_ref(), Some(&thread)));
    click(&view, cx, 600., 600.);
    view.read_with(cx, |this, _| assert!(this.talk.open.is_none(), "a press on the canvas closes it"));
    cx.simulate_keystrokes("shift-c");
    view.read_with(cx, |this, _| assert!(this.talk.hidden));
    // Hidden pins do not catch the mouse.
    let p = at(&view, cx, 360., 338.);
    cx.simulate_click(p, Modifiers::default());
    view.read_with(cx, |this, _| assert!(this.talk.open.is_none()));
}

#[gpui::test]
fn unsent_words_are_not_lost(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("c");
    click(&view, cx, 350., 350.);
    cx.run_until_parked();
    cx.simulate_input("Half a");
    click(&view, cx, 600., 600.);
    cx.run_until_parked();
    view.read_with(cx, |this, cx| {
        assert!(this.talk.draft.is_some());
        assert_eq!(this.draft_text(Key::Reply, cx), "Half a");
    });
    focus_field(&view, cx, Key::Reply);
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.talk.draft.is_none() && this.ed.doc.comments.is_empty()));
    // An empty one leaves nothing behind.
    cx.simulate_keystrokes("c");
    click(&view, cx, 350., 350.);
    cx.simulate_keystrokes("enter");
    click(&view, cx, 600., 600.);
    view.read_with(cx, |this, _| assert!(this.talk.draft.is_none() && this.ed.doc.comments.is_empty()));
}

#[gpui::test]
fn comments_carry_the_typed_name_and_start_from_the_menu(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("alt-5");
    focus_field(&view, cx, Key::Author);
    cx.simulate_input("Mara");
    cx.simulate_keystrokes("enter");
    let p = at(&view, cx, 350., 350.);
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    let menu = view.read_with(cx, |this, _| this.menu);
    assert!(matches!(menu, Some((Menu::Canvas(_), _))));
    press_at(cx, "comment-here");
    cx.simulate_input("Hello");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.comments[0].messages[0].author, "Mara"));
}

/// The walking app with variables, bound layers and comments.
fn studio(this: &mut Workspace) -> [NodeId; 2] {
    poster(this);
    let ed = &mut this.ed;
    let c = ed.add_variable_collection("Theme").unwrap();
    let light = ed.doc.variable_collections[&c].modes[0].id.clone();
    ed.rename_variable_mode(&c, &light, "Light").unwrap();
    let dark = ed.add_variable_mode(&c, "Dark").unwrap();
    let all = [
        ("Color/Paper", color("F6F4EE"), color("17141F")),
        ("Color/Ink", color("1E1A2B"), color("F3EEFF")),
        ("Color/Quiet", color("6B6577"), color("A79FB8")),
        ("Color/Sunset", color("C2347A"), color("FF6FA8")),
        ("Space/Card radius", VariableValue::Number(22.), VariableValue::Number(22.)),
        ("Space/Page", VariableValue::Number(24.), VariableValue::Number(24.)),
        ("Words/Title", VariableValue::String("Evening walk".into()), VariableValue::String("Night walk".into())),
        ("Show sun", VariableValue::Boolean(true), VariableValue::Boolean(false)),
    ];
    let mut made = std::collections::HashMap::new();
    for (name, day, night) in all {
        let kind = match day {
            VariableValue::Color(_) => VariableKind::Color,
            VariableValue::Number(_) => VariableKind::Number,
            VariableValue::String(_) => VariableKind::String,
            _ => VariableKind::Boolean,
        };
        let id = ed.add_variable(&c, name, kind, Some(day)).unwrap();
        ed.set_variable(&id, &dark, night).unwrap();
        made.insert(name, id);
    }
    let button = ed.add_variable(&c, "Color/Button", VariableKind::Color, Some(VariableValue::Alias(made["Color/Ink"].clone()))).unwrap();
    ed.set_variable(&button, &dark, VariableValue::Alias(made["Color/Sunset"].clone())).unwrap();
    let find = |ed: &vouy_design_core::Editor, name: &str| {
        let is = |n: &&vouy_design_core::doc::Node| n.name == name || n.kind.any_text().is_some_and(|t| t.content.starts_with(name));
        ed.doc.nodes.values().find(is).unwrap().id
    };
    for (layer, key, name) in [
        ("Phone", "fills/0", "Color/Paper"),
        ("Hero", "cornerRadius", "Space/Card radius"),
        ("Evening walk", "fills/0", "Color/Ink"),
        ("Evening walk", "characters", "Words/Title"),
        ("Forty", "fills/0", "Color/Quiet"),
        ("Sun", "visible", "Show sun"),
    ] {
        let id = find(ed, layer);
        ed.bind(&[id], key, &made[name]).unwrap();
    }
    let id = find(ed, "Button");
    ed.bind(&[id], "fills/0", &button).unwrap();
    let title = find(ed, "Evening walk");
    let notes = [
        ("Hero", (250., 120.), vec![("Mara", "The sun could sit a little lower, so it feels later in the day."), ("Jon", "Agreed, and maybe a warmer pink.")]),
        ("Button", (300., 575.), vec![("Jon", "Start or Begin?")]),
        ("Hill", (560., 230.), vec![("Mara", "Swap for the real map when we have it.")]),
    ];
    for (layer, (x, y), messages) in notes {
        let on = find(ed, layer);
        let thread = ed.add_comment(Some(on), Vec2::new(x, y), messages[0].0, messages[0].1).unwrap();
        for (author, text) in &messages[1..] {
            ed.reply_comment(&thread, author, text).unwrap();
        }
    }
    this.vars.picked.clear();
    [title, find(&this.ed, "Phone")]
}

/// Saves pictures of everything here when `VOUY_DESIGN_SHOTS` names a folder. Needs a Vulkan driver.
#[test]
fn pictures_of_variables_find_and_comments() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(PathBuf::from) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use vouy_design_core::prefs::ThemeChoice::{Dark, Light};
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    let big = (1280., 820.);
    /// Name, theme, size of the window, place of the pointer and what is in it.
    type Shot = (&'static str, vouy_design_core::prefs::ThemeChoice, (f32, f32), Option<(f32, f32)>, Setup);
    let shots: Vec<Shot> = vec![
        ("variables", Light, big, None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Variables), window, cx);
        }),
        ("variables-dark", Dark, big, Some((250., 260.)), |this, window, cx| {
            let [_, phone] = studio(this);
            this.run(Cmd::Tab(LeftTab::Variables), window, cx);
            let c = this.open_collection().unwrap().clone();
            this.ed.set_variable_mode(&[phone], &c.id, Some(&c.modes[1].id)).unwrap();
            this.vars.picked = vec![c.variables[1].clone()];
            this.ed.select([phone]);
        }),
        ("variables-many", Light, big, Some((420., 240.)), |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Variables), window, cx);
            let c = this.open_collection().unwrap().id.clone();
            for name in ["Dawn", "Harbour fog", "High contrast"] {
                this.ed.add_variable_mode(&c, name).unwrap();
            }
        }),
        ("follow", Light, big, None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Variables), window, cx);
            let c = this.open_collection().unwrap().clone();
            let button = this.ed.doc.variables.values().find(|v| v.name == "Color/Button").unwrap().id.clone();
            this.vars.cell = Some((button, c.modes[0].id.clone()));
            this.menu = Some((Menu::Vars(crate::overlays::var_menus::VarMenu::Follow), point(px(150.), px(390.))));
            this.start_list(window, cx);
        }),
        ("comment-new", Dark, big, None, |this, window, cx| {
            studio(this);
            this.ed.select([]);
            this.start_comment(Vec2::new(700., 330.), cx);
            this.edit_field(Key::Reply, "", window, cx);
        }),
        ("variables-empty", Light, big, None, |this, window, cx| {
            poster(this);
            this.run(Cmd::Tab(LeftTab::Variables), window, cx);
        }),
        ("variables-narrow", Dark, (860., 600.), None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Variables), window, cx);
        }),
        ("bind", Light, big, Some((1150., 240.)), |this, window, cx| {
            let [title, _] = studio(this);
            this.ed.select([title]);
            let _ = (window, cx);
        }),
        ("bind-menu", Dark, big, None, |this, window, cx| {
            studio(this);
            let button = named(this, "Button");
            this.ed.select([button]);
            this.menu = Some((Menu::Bind(crate::panels::right::bind::Slot::Paint(crate::overlays::picker::Target::Fill(0))), point(px(980.), px(380.))));
            this.start_list(window, cx);
        }),
        ("bind-picker", Light, big, None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Variables), window, cx);
            let c = this.open_collection().unwrap().clone();
            this.vars.cell = Some((c.variables[3].clone(), c.modes[0].id.clone()));
            this.open_picker(crate::overlays::picker::Target::Variable, point(px(200.), px(240.)), cx);
        }),
        ("dropper", Light, big, Some((760., 420.)), |this, window, cx| {
            studio(this);
            this.run(Cmd::Extra(crate::extra::ExtraCmd::PickColor), window, cx);
        }),
        ("dropper-button", Dark, big, None, |this, _, cx| {
            studio(this);
            let button = named(this, "Button");
            this.ed.select([button]);
            this.open_picker(crate::overlays::picker::Target::Fill(0), point(px(980.), px(300.)), cx);
        }),
        ("text-finer", Light, big, None, |this, _, cx| {
            let [title, _] = studio(this);
            this.ed.set_type(&[title], &vouy_design_core::ops::TypeChange::Direction(vouy_design_core::doc::TextDirection::Rtl)).unwrap();
            this.ed.select([title]);
            cx.notify();
        }),
        ("scopes", Dark, big, None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Variables), window, cx);
            let c = this.open_collection().unwrap().clone();
            this.vars.picked = vec![c.variables[0].clone()];
            this.ed.scope_variables(&this.vars.picked.clone(), &["TEXT_FILL", "STROKE_COLOR"]).unwrap();
            this.menu = Some((Menu::Vars(crate::overlays::var_menus::VarMenu::Scopes), point(px(150.), px(240.))));
            cx.notify();
        }),
        ("find", Light, big, None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Find), window, cx);
            let field = this.fields[&Key::FindText].0.clone();
            field.update(cx, |f, cx| f.replace_text_in_range(None, "wa", window, cx));
            this.next_match(1, cx);
        }),
        ("find-empty", Dark, big, None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Find), window, cx);
        }),
        ("find-narrow", Light, (860., 600.), None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Find), window, cx);
            let field = this.fields[&Key::FindText].0.clone();
            field.update(cx, |f, cx| f.replace_text_in_range(None, "a", window, cx));
        }),
        ("rename", Light, big, None, |this, window, cx| {
            studio(this);
            let ids: Vec<_> = this.ed.doc.nodes.values().filter(|n| n.children.is_empty() && !matches!(n.kind, NodeKind::Page { .. })).map(|n| n.id).collect();
            this.open_rename(ids, window, cx);
        }),
        ("rename-dark", Dark, (860., 600.), None, |this, window, cx| {
            studio(this);
            let ids = ["Hill", "Pond", "Sun"].map(|n| named(this, n));
            this.open_rename(ids.to_vec(), window, cx);
        }),
        ("same", Dark, big, None, |this, _, cx| {
            studio(this);
            this.menu = Some((Menu::Same, point(px(560.), px(200.))));
            cx.notify();
        }),
        ("comments", Light, big, Some((760., 300.)), |this, window, cx| {
            studio(this);
            this.ed.select([]);
            this.run(Cmd::Tab(LeftTab::Comments), window, cx);
            let id = this.ed.doc.comments[0].id.clone();
            this.open_thread(&id, cx);
        }),
        ("comments-dark", Dark, big, None, |this, window, cx| {
            studio(this);
            let id = this.ed.doc.comments[1].id.clone();
            this.ed.resolve_thread(&id, true).unwrap();
            this.talk.all = true;
            this.prefs.author = "Mara".into();
            this.run(Cmd::Tab(LeftTab::Comments), window, cx);
            let id = this.ed.doc.comments[0].id.clone();
            this.open_thread(&id, cx);
        }),
        ("comments-narrow", Light, (860., 600.), None, |this, window, cx| {
            studio(this);
            this.run(Cmd::Tab(LeftTab::Comments), window, cx);
            let id = this.ed.doc.comments[2].id.clone();
            this.open_thread(&id, cx);
        }),
    ];
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    let wanted = std::env::var("VOUY_DESIGN_SHOT").ok();
    for (name, theme, (w, h), pointer, setup) in shots {
        if wanted.as_ref().is_some_and(|w| !w.split(',').any(|w| w == name)) {
            continue;
        }
        let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |view, window, cx| {
            view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.ed = crate::workspace::blank(cx);
                this.tiles.reset();
                this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
                setup(this, window, cx);
                this.fit_pending = true;
                cx.notify();
            });
        })
        .unwrap();
        for i in 0..25 {
            std::thread::sleep(std::time::Duration::from_millis(16));
            cx.advance_clock(std::time::Duration::from_millis(40));
            cx.update_window(window.into(), |_, window, cx| {
                window.refresh();
                if let (Some((x, y)), 20) = (pointer, i) {
                    window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position: point(px(x), px(y)), ..Default::default() }), cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
