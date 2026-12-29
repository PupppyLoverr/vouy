//! Components: the assets panel, libraries, and the component part of the design panel.

use std::path::Path;

use vouy_design_core::Editor;
use vouy_design_core::doc::{AutoLayout, Color, LayoutAlign, LayoutDirection, Node, OverrideField, PropValue, Rect, Sizing, instance_component, variant_set};
use vouy_design_core::library::Library;
use vouy_design_core::ops::InstanceProperty;
use vouy_design_core::prefs::ThemeChoice;

use super::shell::{place, press_at, pull};
use super::*;
use crate::panels::left::LeftTab;
use crate::panels::left::assets::Piece;
use crate::panels::left::libraries::Shown;
use crate::panels::right::{PartKey, Prop};

// A small shop kit: icons, a set of buttons, a badge and a card that uses them.

const INK: &str = "1B2A2F";
const CLAY: &str = "D9653B";
const SAND: &str = "F7F1E8";

fn color(hex: &str) -> Color {
    Color::from_hex(hex).unwrap()
}

fn block(ed: &mut Editor, parent: NodeId, name: &str, r: [f32; 4], fill: Option<&str>, radius: f32) -> NodeId {
    let mut n = Node::frame(NodeId(0), Rect::new(r[0], r[1], r[2], r[3]));
    (n.name, n.corner_radii) = (name.into(), [radius; 4]);
    n.fills = fill.map(|f| Paint::solid(color(f))).into_iter().collect();
    ed.insert(n, parent, None).unwrap()
}

fn words(ed: &mut Editor, parent: NodeId, name: &str, text: &str, size: f32, weight: u16, hex: &str) -> NodeId {
    let id = ed.insert(Node::text(NodeId(0), Rect::default(), text, Default::default()), parent, None).unwrap();
    let c = color(hex);
    ed.edit_nodes(&[id], |n| {
        if let NodeKind::Text(t) = &mut n.kind {
            (t.style.font_size, t.style.font_weight) = (size, weight);
            t.style.fills = vec![Paint::solid(c)];
        }
    })
    .unwrap();
    ed.rename(id, name).unwrap();
    id
}

fn stack(ed: &mut Editor, id: NodeId, direction: LayoutDirection, gap: f32, pad: [f32; 4], sizing: (Sizing, Sizing)) {
    let auto = AutoLayout {
        direction,
        item_spacing: gap,
        padding: pad,
        counter_align: if direction == LayoutDirection::Horizontal { LayoutAlign::Center } else { LayoutAlign::Start },
        primary_sizing: sizing.0,
        counter_sizing: sizing.1,
        ..Default::default()
    };
    ed.set_auto_layout(id, Some(auto)).unwrap();
}

const HEART: &str = "M12 20C5 15 3 11.500 3 8.500A4.500 4.500 0 0 1 12 7a4.500 4.500 0 0 1 9 1.500c0 3-2 6.500-9 11.500Z";
const STAR: &str = "M12 3l2.700 5.800 6.300.800-4.600 4.300 1.200 6.200L12 17l-5.600 3.100 1.200-6.200L3 9.600l6.300-.800Z";
const BAG: &str = "M5 8h14l1 12H4L5 8Zm3 0a4 4 0 0 1 8 0h-1.800a2.200 2.200 0 0 0-4.400 0Z";

fn icon(ed: &mut Editor, name: &str, path: &str, x: f32, hex: &str) -> NodeId {
    let page = ed.page();
    let frame = block(ed, page, name, [x, 0., 24., 24.], None, 0.);
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"24\" height=\"24\"><path d=\"{path}\" fill=\"#{hex}\"/></svg>");
    let id = ed.import_svg(&svg, "Shape", frame, Vec2::new(x, 0.)).unwrap();
    assert_eq!(ed.doc.get(id).unwrap().parent, Some(frame));
    ed.create_component(frame).unwrap()
}

/// The components of the kit. They stand to the left of the page's own frames.
struct Kit {
    icons: [NodeId; 3],
    /// Style is Primary or Quiet.
    set: NodeId,
    card: NodeId,
}

fn kit(ed: &mut Editor) -> Kit {
    let page = ed.page();
    let icons = [icon(ed, "Icons/Bag", BAG, 0., CLAY), icon(ed, "Icons/Heart", HEART, 48., CLAY), icon(ed, "Icons/Star", STAR, 96., CLAY)];
    let button = |ed: &mut Editor, name: &str, x: f32, back: &str, ink: &str| {
        let id = block(ed, page, name, [x, 80., 150., 44.], Some(back), 22.);
        ed.create_instance(icons[0], id, Vec2::ZERO).unwrap();
        words(ed, id, "Label", "Add to bag", 15., 600, ink);
        stack(ed, id, LayoutDirection::Horizontal, 8., [10., 20., 10., 16.], (Sizing::Hug, Sizing::Hug));
        ed.create_component(id).unwrap()
    };
    let primary = button(ed, "Button/Primary", 0., INK, "FFFFFF");
    let quiet = button(ed, "Button/Quiet", 200., "EADFCF", INK);
    let set = ed.combine_as_variants(&[primary, quiet]).unwrap();
    ed.rename_component_property(set, "Property 1", "Style").unwrap();
    ed.set_component_info(set, "Starts an action. Use one primary button in a view.", "https://example.com/button").unwrap();
    let label = ed.doc.get(primary).unwrap().children[1];
    ed.create_property_from_layer(label, OverrideField::Characters, Some("Label")).unwrap();
    let mark = ed.doc.get(primary).unwrap().children[0];
    ed.create_property_from_layer(mark, OverrideField::Visible, Some("Show icon")).unwrap();
    ed.create_property_from_layer(mark, OverrideField::MainComponent, Some("Icon")).unwrap();
    for (field, name) in [(OverrideField::Visible, "Show icon"), (OverrideField::MainComponent, "Icon")] {
        let mark = ed.doc.get(quiet).unwrap().children[0];
        ed.bind_property(mark, field, Some(name)).unwrap();
    }
    let label = ed.doc.get(quiet).unwrap().children[1];
    ed.bind_property(label, OverrideField::Characters, Some("Label")).unwrap();

    let card = block(ed, page, "Cards/Product", [0., 260., 240., 300.], Some("FFFFFF"), 24.);
    let photo = block(ed, card, "Photo", [0., 0., 208., 130.], None, 16.);
    let (a, b) = (color("F3B27A"), color(CLAY));
    ed.edit_nodes(&[photo], |n| {
        n.fills = vec![Paint {
            kind: PaintKind::LinearGradient {
                handles: [Vec2::new(0., 0.), Vec2::new(1., 1.), Vec2::new(1., 0.)],
                stops: vec![vouy_design_core::doc::GradientStop { pos: 0., color: a }, vouy_design_core::doc::GradientStop { pos: 1., color: b }],
            },
            ..Paint::solid(a)
        }];
    })
    .unwrap();
    let badge = block(ed, photo, "New", [10., 10., 46., 24.], Some("FFFFFF"), 12.);
    words(ed, badge, "Badge", "New", 12., 600, CLAY);
    stack(ed, badge, LayoutDirection::Horizontal, 0., [4., 10., 4., 10.], (Sizing::Hug, Sizing::Hug));
    let title = words(ed, card, "Title", "Clay mug", 20., 600, INK);
    words(ed, card, "Price", "24 euro", 14., 400, "7A6F63");
    ed.create_instance(primary, card, Vec2::ZERO).unwrap();
    stack(ed, card, LayoutDirection::Vertical, 10., [16.; 4], (Sizing::Hug, Sizing::Hug));
    let card = ed.create_component(card).unwrap();
    ed.create_property_from_layer(title, OverrideField::Characters, Some("Title")).unwrap();
    ed.create_property_from_layer(badge, OverrideField::Visible, Some("New")).unwrap();
    ed.select([]);
    Kit { icons, set, card }
}

/// A shop page made of the kit. Returns its cards.
fn shop(ed: &mut Editor, kit: &Kit) -> Vec<NodeId> {
    let page = ed.page();
    let shop = block(ed, page, "Shop", [420., 0., 580., 560.], Some(SAND), 28.);
    let title = words(ed, shop, "Heading", "New this week", 32., 600, INK);
    ed.place(&[title], Placement { x: Some(36.), y: Some(32.), ..Default::default() }).unwrap();
    let row = block(ed, shop, "Row", [36., 100., 500., 320.], None, 0.);
    let mut cards = Vec::new();
    for (name, price) in [("Clay mug", "24 euro"), ("Tea bowl", "31 euro")] {
        let id = ed.create_instance(kit.card, row, Vec2::ZERO).unwrap();
        ed.set_instance_property(&[id], "Title", PropValue::Text(name.into())).unwrap();
        let label = ed.doc.get(id).unwrap().children[2];
        ed.set_text(label, price).unwrap();
        cards.push(id);
    }
    stack(ed, row, LayoutDirection::Horizontal, 20., [0.; 4], (Sizing::Hug, Sizing::Hug));
    ed.set_instance_property(&[cards[1]], "New", PropValue::Bool(false)).unwrap();
    let quiet = ed.create_instance(kit.set, shop, Vec2::new(456., 470.)).unwrap();
    ed.set_instance_property(&[quiet], "Style", PropValue::Variant("Quiet".into())).unwrap();
    ed.set_instance_property(&[quiet], "Label", PropValue::Text("See everything".into())).unwrap();
    cards.push(quiet);
    ed.select([]);
    cards
}

fn with_kit(cx: &mut TestAppContext) -> (Entity<Workspace>, Kit, Vec<NodeId>, &mut VisualTestContext) {
    let (view, cx) = blank(cx);
    let (kit, placed) = view.update(cx, |this, cx| {
        let kit = kit(&mut this.ed);
        let placed = shop(&mut this.ed, &kit);
        this.view = vouy_design_core::canvas::View { offset: Vec2::new(-450., -110.), zoom: 0.6 };
        cx.notify();
        (kit, placed)
    });
    // High enough for the whole design panel.
    cx.simulate_resize(size(px(1280.), px(1500.)));
    cx.run_until_parked();
    (view, kit, placed, cx)
}

fn choose(view: &Entity<Workspace>, cx: &mut VisualTestContext, ids: &[NodeId]) {
    let ids = ids.to_vec();
    view.update(cx, |this, cx| {
        this.ed.select(ids);
        cx.notify();
    });
    cx.run_until_parked();
}

/// Runs `act` and checks that one undo takes back all of it.
#[track_caller]
fn one_step(view: &Entity<Workspace>, cx: &mut VisualTestContext, act: impl FnOnce(&mut VisualTestContext)) {
    let state = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.state());
    let before = state(view, cx);
    act(cx);
    cx.run_until_parked();
    assert_ne!(state(view, cx), before, "nothing changed");
    let chosen = view.read_with(cx, |this, _| this.ed.selection().to_vec());
    press(cx, "z");
    cx.run_until_parked();
    assert_eq!(state(view, cx), before, "one undo takes it back");
    press(cx, "shift-z");
    choose(view, cx, &chosen);
}

fn prop(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId, name: &str) -> InstanceProperty {
    view.read_with(cx, |this, _| this.ed.instance_properties(id).unwrap().into_iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no {name}")))
}

fn type_in(view: &Entity<Workspace>, cx: &mut VisualTestContext, key: PartKey, text: &str) {
    focus_field(view, cx, Key::Part(key));
    press(cx, "a");
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn names(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> Vec<String> {
    view.read_with(cx, |this, _| this.ed.component_properties(id).unwrap().into_iter().map(|p| p.name).collect())
}

/// Reading files and drawing pictures happens on threads of its own.
fn wait(view: &Entity<Workspace>, cx: &mut VisualTestContext, what: &str, done: impl Fn(&Workspace) -> bool) {
    for _ in 0..200 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| done(this)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("waited too long for {what}");
}

/// Draws a few times, so that the lists measure and pictures arrive.
fn settle(view: &Entity<Workspace>, cx: &mut VisualTestContext) {
    for _ in 0..3 {
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn the_assets_have_folders_sets_and_counts(cx: &mut TestAppContext) {
    let (view, kit, _, cx) = with_kit(cx);
    cx.simulate_keystrokes("alt-2");
    settle(&view, cx);
    let (own, _) = view.update(cx, |this, _| this.pieces());
    let listed: Vec<String> = own.iter().map(|t| t.path()).collect();
    assert_eq!(listed, ["Icons/Bag", "Icons/Heart", "Icons/Star", "Button", "Cards/Product"]);
    // The set of buttons stands first, the folders after it.
    place(cx, "asset-0");
    place(cx, "asset-4");
    wait(&view, cx, "the pictures", |this| this.picture_of(&Piece::Own(kit.set)).is_some());
    press_at(cx, "folder-Icons");
    settle(&view, cx);
    assert!(cx.debug_bounds("asset-4").is_none(), "a folded folder hides its components");
    press_at(cx, "folder-Icons");

    focus_field(&view, cx, Key::AssetSearch);
    cx.simulate_input("prod");
    settle(&view, cx);
    assert!(cx.debug_bounds("asset-1").is_none());
    one_step(&view, cx, |cx| cx.simulate_keystrokes("enter"));
    let placed = only(&view, cx);
    view.read_with(cx, |this, _| {
        let node = this.ed.doc.get(placed).unwrap();
        assert_eq!((instance_component(node), node.parent), (Some(kit.card), Some(this.ed.page())), "it is on the page, not in the frame below it");
    });
}

#[gpui::test]
fn a_dragged_component_goes_between_layers(cx: &mut TestAppContext) {
    let (view, kit, placed, cx) = with_kit(cx);
    cx.simulate_keystrokes("alt-2");
    settle(&view, cx);
    let row = view.read_with(cx, |this, _| this.ed.doc.get(placed[0]).unwrap().parent.unwrap());
    let gap = view.read_with(cx, |this, _| {
        let b = this.ed.bounds(placed[1]).unwrap();
        (b.x - 8., b.y + 40.)
    });
    // The first tile is the set of buttons.
    let tile = place(cx, "asset-0").center();
    let to = at(&view, cx, gap.0, gap.1);
    let keys = Modifiers::default();
    cx.simulate_mouse_move(tile, None, keys);
    cx.simulate_mouse_down(tile, MouseButton::Left, keys);
    cx.simulate_mouse_move(point(tile.x + px(30.), tile.y), MouseButton::Left, keys);
    cx.simulate_mouse_move(to, MouseButton::Left, keys);
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!(this.shelf.landing, Some((row, 1))));
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(to, MouseButton::Left, keys);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(row).unwrap().children.len(), 2, "Escape gives the drag up"));
    one_step(&view, cx, |cx| pull(cx, tile, (f32::from(to.x - tile.x), f32::from(to.y - tile.y)), keys));
    let made = only(&view, cx);
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.get(row).unwrap().children, [placed[0], made, placed[1]]);
        let shown = instance_component(this.ed.doc.get(made).unwrap()).unwrap();
        assert_eq!(variant_set(&this.ed.doc, shown), Some(kit.set));
        assert!(this.shelf.landing.is_none());
    });
}

#[gpui::test]
fn a_dropped_component_leaves_no_marked_frame(cx: &mut TestAppContext) {
    let (view, _, placed, cx) = with_kit(cx);
    cx.simulate_keystrokes("alt-2");
    settle(&view, cx);
    let to = view.read_with(cx, |this, _| {
        let b = this.ed.bounds(placed[1]).unwrap();
        (b.x - 8., b.y + 40.)
    });
    let (tile, to) = (place(cx, "asset-0").center(), at(&view, cx, to.0, to.1));
    pull(cx, tile, (f32::from(to.x - tile.x), f32::from(to.y - tile.y)), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.hover.is_none() && this.shelf.landing.is_none()));
    // Beside everything it lands on whole pixels, at any zoom.
    view.update(cx, |this, cx| {
        this.view.zoom = 0.77;
        cx.notify();
    });
    let empty = view.read_with(cx, |this, _| point(this.area.right() - px(301.3), this.area.bottom() - px(120.7)));
    pull(cx, tile, (f32::from(empty.x - tile.x), f32::from(empty.y - tile.y)), Modifiers::default());
    cx.run_until_parked();
    let made = only(&view, cx);
    let b = view.read_with(cx, |this, _| this.ed.bounds(made).unwrap());
    assert_eq!((b.x.fract(), b.y.fract()), (0., 0.));
}

#[gpui::test]
fn an_open_list_has_the_keyboard(cx: &mut TestAppContext) {
    use super::faults::enter;
    let (view, _, placed, cx) = with_kit(cx);
    let button = placed[2];
    choose(&view, cx, &[button]);
    let was = prop(&view, cx, button, "Style").value;
    let y = view.read_with(cx, |this, _| this.ed.bounds(button).unwrap().y);
    // A field had the keyboard before.
    focus_field(&view, cx, Key::Num(Prop::X));
    for _ in 0..2 {
        press_at(cx, "part-Value(0)");
        cx.run_until_parked();
        view.read_with(cx, |this, _| assert!(this.menu.is_some()));
        cx.simulate_keystrokes("delete backspace down");
        view.read_with(cx, |this, _| {
            assert!(this.menu.is_some() && this.ed.is_selected(button), "the layer behind the list is still there");
            assert_eq!(this.ed.bounds(button).unwrap().y, y);
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        view.read_with(cx, |this, _| assert!(this.menu.is_none() && this.ed.is_selected(button)));
    }
    press_at(cx, "part-Value(0)");
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    enter(cx);
    let first = prop(&view, cx, button, "Style").value;
    press_at(cx, "part-Value(0)");
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    enter(cx);
    let second = prop(&view, cx, button, "Style").value;
    assert!(first != second && (first == was || second == was), "Enter takes the marked row");
}

#[gpui::test]
fn no_tooltip_covers_an_open_list(cx: &mut TestAppContext) {
    let (view, _, placed, cx) = with_kit(cx);
    choose(&view, cx, &[placed[2]]);
    for name in ["app-menu", "part-Value(0)", "part-Swap", "tools-2", "add-effect", "vars-collection", "vars-add"] {
        if name == "vars-collection" {
            view.update(cx, |this, cx| {
                this.ed.add_variable_collection("Theme").unwrap();
                cx.notify();
            });
            cx.simulate_keystrokes("alt-3");
        }
        let p = place(cx, name).center();
        let near = point(p.x + px(1.), p.y);
        let wait = |cx: &mut VisualTestContext| {
            cx.executor().advance_clock(std::time::Duration::from_secs(2));
            cx.run_until_parked();
        };
        cx.simulate_mouse_move(p, None, Modifiers::default());
        wait(cx);
        assert!(cx.debug_bounds("tip").is_some(), "{name} has a tooltip");
        cx.simulate_click(p, Modifiers::default());
        wait(cx);
        assert!(cx.debug_bounds("tip").is_none(), "{name}");
        view.read_with(cx, |this, _| assert!(this.menu.is_some(), "{name} opens a list"));
        for q in [near, p] {
            cx.simulate_mouse_move(q, None, Modifiers::default());
            wait(cx);
            assert!(cx.debug_bounds("tip").is_none(), "{name}");
        }
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        view.read_with(cx, |this, _| assert!(this.menu.is_none()));
    }
}

#[gpui::test]
fn the_menu_of_an_asset_works(cx: &mut TestAppContext) {
    let (view, kit, placed, cx) = with_kit(cx);
    cx.simulate_keystrokes("alt-2");
    settle(&view, cx);
    let menu = |cx: &mut VisualTestContext, tile: &'static str| {
        let p = place(cx, tile).center();
        cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::default());
        cx.run_until_parked();
    };
    menu(cx, "asset-0");
    press_at(cx, "asset-uses");
    view.read_with(cx, |this, _| assert!(this.ed.selection().contains(&placed[2]) && !this.ed.selection().contains(&kit.set)));
    menu(cx, "asset-0");
    press_at(cx, "asset-main");
    assert_eq!(only(&view, cx), kit.set);
    choose(&view, cx, &[placed[0]]);
    menu(cx, "asset-0");
    one_step(&view, cx, |cx| press_at(cx, "asset-swap"));
    view.read_with(cx, |this, _| {
        let shown = instance_component(this.ed.doc.get(placed[0]).unwrap()).unwrap();
        assert_eq!(variant_set(&this.ed.doc, shown), Some(kit.set));
    });
}

#[gpui::test]
fn an_instance_takes_values_and_gives_them_back(cx: &mut TestAppContext) {
    let (view, kit, placed, cx) = with_kit(cx);
    let button = placed[2];
    choose(&view, cx, &[button]);
    let list: Vec<String> = view.read_with(cx, |this, _| this.shared_properties().into_iter().map(|(p, _)| p.name).collect());
    assert_eq!(list, ["Style", "Label", "Show icon", "Icon"]);

    one_step(&view, cx, |cx| {
        press_at(cx, "part-Value(0)");
        press_at(cx, "option-0");
    });
    assert_eq!(prop(&view, cx, button, "Style").value, PropValue::Variant("Primary".into()));
    one_step(&view, cx, |cx| type_in(&view, cx, PartKey::Text(1), "Buy now"));
    assert_eq!(prop(&view, cx, button, "Label").value, PropValue::Text("Buy now".into()));
    one_step(&view, cx, |cx| press_at(cx, "value-switch-2"));
    assert_eq!(prop(&view, cx, button, "Show icon").value, PropValue::Bool(false));

    // The swap list has the keyboard, and Enter takes the first that was found.
    one_step(&view, cx, |cx| {
        press_at(cx, "part-Value(3)");
        cx.simulate_input("heart");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
    });
    assert_eq!(prop(&view, cx, button, "Icon").value, PropValue::Instance(kit.icons[1]));
    one_step(&view, cx, |cx| press_at(cx, "reset-value-3"));
    assert_eq!(prop(&view, cx, button, "Icon").value, PropValue::Instance(kit.icons[0]));

    // The list of changes takes back one, the button all.
    let count = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.instance_changes(button).unwrap().len());
    let before = count(&view, cx);
    assert!(before >= 2, "{before}");
    one_step(&view, cx, |cx| press_at(cx, "change-reset-0"));
    assert_eq!(count(&view, cx), before - 1);
    one_step(&view, cx, |cx| press_at(cx, "reset-all"));
    assert_eq!(prop(&view, cx, button, "Label").value, PropValue::Text("Add to bag".into()));
    assert_eq!(count(&view, cx), 0);
}

#[gpui::test]
fn several_instances_are_set_at_once(cx: &mut TestAppContext) {
    let (view, _, placed, cx) = with_kit(cx);
    choose(&view, cx, &placed[..2]);
    let shared = view.read_with(cx, |this, _| this.shared_properties());
    assert_eq!(shared.iter().map(|(p, v)| (p.name.as_str(), v.is_some())).collect::<Vec<_>>(), [("Title", false), ("New", false)]);
    // Leaving a field that shows two texts changes neither.
    let state = view.read_with(cx, |this, _| this.ed.state());
    focus_field(&view, cx, Key::Part(PartKey::Text(0)));
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert_eq!(this.ed.state(), state));
    one_step(&view, cx, |cx| type_in(&view, cx, PartKey::Text(0), "Gift"));
    for id in &placed[..2] {
        assert_eq!(prop(&view, cx, *id, "Title").value, PropValue::Text("Gift".into()));
    }
    one_step(&view, cx, |cx| press_at(cx, "value-switch-1"));
    for id in &placed[..2] {
        assert_eq!(prop(&view, cx, *id, "New").value, PropValue::Bool(true));
    }
}

#[gpui::test]
fn swaps_goes_to_the_main_component_pushes_and_detaches(cx: &mut TestAppContext) {
    let (view, kit, placed, cx) = with_kit(cx);
    choose(&view, cx, &[placed[0]]);
    press_at(cx, "go-main");
    assert_eq!(only(&view, cx), kit.card);
    choose(&view, cx, &[placed[0]]);
    cx.simulate_keystrokes("shift-m");
    assert_eq!(only(&view, cx), kit.card);

    choose(&view, cx, &[placed[1]]);
    let price = view.read_with(cx, |this, _| this.ed.doc.get(placed[1]).unwrap().children[2]);
    one_step(&view, cx, |cx| press_at(cx, "push"));
    view.read_with(cx, |this, _| {
        let main = this.ed.doc.get(kit.card).unwrap().children[2];
        let NodeKind::Text(t) = &this.ed.doc.get(main).unwrap().kind else { panic!("not a text") };
        assert_eq!(t.content, "31 euro");
        assert!(this.ed.doc.get(price).is_some());
    });
    one_step(&view, cx, |cx| {
        press_at(cx, "part-Swap");
        cx.simulate_input("star");
        cx.run_until_parked();
        press_at(cx, "component-1");
    });
    view.read_with(cx, |this, _| assert_eq!(instance_component(this.ed.doc.get(placed[1]).unwrap()), Some(kit.icons[2])));
    one_step(&view, cx, |cx| press_at(cx, "detach"));
    view.read_with(cx, |this, _| assert!(matches!(this.ed.doc.get(placed[1]).unwrap().kind, NodeKind::Frame(_))));
}

#[gpui::test]
fn properties_are_made_changed_and_deleted(cx: &mut TestAppContext) {
    let (view, kit, _, cx) = with_kit(cx);
    choose(&view, cx, &[kit.card]);
    for (name, made) in [("add-shown", "Show layer"), ("add-text", "Text"), ("add-swap", "Component")] {
        one_step(&view, cx, |cx| {
            press_at(cx, "add-property");
            press_at(cx, name);
        });
        assert!(names(&view, cx, kit.card).contains(&made.to_string()), "{made}");
        choose(&view, cx, &[kit.card]);
    }
    assert_eq!(names(&view, cx, kit.card), ["Title", "New", "Show layer", "Text", "Component"]);
    // A new one is open, with its name ready to be typed.
    one_step(&view, cx, |cx| type_in(&view, cx, PartKey::Name(4), "Logo"));
    assert_eq!(names(&view, cx, kit.card)[4], "Logo");
    view.read_with(cx, |this, _| assert_eq!(this.open_property.as_deref(), Some("Logo")));
    one_step(&view, cx, |cx| {
        press_at(cx, "part-Default(4)");
        cx.simulate_input("star");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
    });
    one_step(&view, cx, |cx| {
        press_at(cx, "part-Suggested(4)");
        cx.simulate_input("heart");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
    });
    view.read_with(cx, |this, _| {
        let p = &this.ed.component_properties(kit.card).unwrap()[4];
        assert_eq!(p.default, PropValue::Instance(kit.icons[2]));
        assert_eq!(p.kind, vouy_design_core::doc::PropKind::InstanceSwap { preferred: vec![kit.icons[1]] });
    });
    cx.simulate_keystrokes("escape");
    choose(&view, cx, &[kit.card]);
    press_at(cx, "property-0");
    one_step(&view, cx, |cx| type_in(&view, cx, PartKey::Default(0), "Vase"));
    press_at(cx, "property-1");
    one_step(&view, cx, |cx| press_at(cx, "property-default-1"));
    view.read_with(cx, |this, _| {
        let list = this.ed.component_properties(kit.card).unwrap();
        assert_eq!((&list[0].default, &list[1].default), (&PropValue::Text("Vase".into()), &PropValue::Bool(false)));
    });
    one_step(&view, cx, |cx| {
        press_at(cx, "property-more-1");
        press_at(cx, "property-up");
    });
    assert_eq!(names(&view, cx, kit.card)[0], "New");
    one_step(&view, cx, |cx| {
        press_at(cx, "property-more-0");
        press_at(cx, "property-delete");
    });
    assert_eq!(names(&view, cx, kit.card)[0], "Title");
    // A name that is taken is refused, and the field shows the old one again.
    press_at(cx, "property-0");
    type_in(&view, cx, PartKey::Name(0), "Text");
    assert_eq!(names(&view, cx, kit.card)[0], "Title");
    view.read_with(cx, |this, _| assert!(this.toast.as_ref().is_some_and(|t| t.bad)));
}

#[gpui::test]
fn a_layer_follows_a_property(cx: &mut TestAppContext) {
    let (view, kit, placed, cx) = with_kit(cx);
    let price = view.read_with(cx, |this, _| this.ed.doc.get(kit.card).unwrap().children[2]);
    choose(&view, cx, &[price]);
    one_step(&view, cx, |cx| {
        press_at(cx, "part-Bind(Characters)");
        press_at(cx, "add-new-property");
    });
    assert_eq!(names(&view, cx, kit.card), ["Title", "New", "Price"]);
    assert_eq!(prop(&view, cx, placed[1], "Price").value, PropValue::Text("31 euro".into()), "what an instance said stays");
    one_step(&view, cx, |cx| {
        press_at(cx, "part-Bind(Characters)");
        press_at(cx, "add-no-property");
    });
    one_step(&view, cx, |cx| {
        press_at(cx, "part-Bind(Visible)");
        press_at(cx, "bind-0");
    });
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(price).unwrap().component.bindings.get(&OverrideField::Visible).map(String::as_str), Some("New")));
    // In an instance and outside of components there is nothing to bind.
    let inside = view.read_with(cx, |this, _| this.ed.doc.get(placed[0]).unwrap().children[1]);
    choose(&view, cx, &[inside]);
    assert!(cx.debug_bounds("part-Bind(Visible)").is_none());
}

#[gpui::test]
fn components_become_variants(cx: &mut TestAppContext) {
    let (view, kit, _, cx) = with_kit(cx);
    choose(&view, cx, &kit.icons);
    one_step(&view, cx, |cx| press_at(cx, "combine"));
    let set = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(set).unwrap().children.len(), 3));

    one_step(&view, cx, |cx| press_at(cx, "variant-plus"));
    let new = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(variant_set(&this.ed.doc, new), Some(set)));
    one_step(&view, cx, |cx| type_in(&view, cx, PartKey::Variant(0), "Moon"));
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(new).unwrap().name, "Property 1=Moon"));
    // Two variants cannot be the same.
    press_at(cx, "part-Variant(0)");
    press_at(cx, "option-0");
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.get(new).unwrap().name, "Property 1=Moon");
        assert!(this.toast.as_ref().is_some_and(|t| t.bad));
    });
    one_step(&view, cx, |cx| cx.simulate_keystrokes("delete"));
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(set).unwrap().children.len(), 3));

    // The place next to a single component gives it a set first.
    choose(&view, cx, &[kit.card]);
    one_step(&view, cx, |cx| press_at(cx, "add-variant"));
    let copy = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(variant_set(&this.ed.doc, copy), variant_set(&this.ed.doc, kit.card)));
}

#[gpui::test]
fn values_of_a_set_and_its_documentation(cx: &mut TestAppContext) {
    let (view, kit, placed, cx) = with_kit(cx);
    choose(&view, cx, &[kit.set]);
    press_at(cx, "property-0");
    one_step(&view, cx, |cx| type_in(&view, cx, PartKey::Option(0, 1), "Soft"));
    assert_eq!(prop(&view, cx, placed[2], "Style").value, PropValue::Variant("Soft".into()));
    one_step(&view, cx, |cx| press_at(cx, "option-up-0-1"));
    one_step(&view, cx, |cx| press_at(cx, "option-default-0-0"));
    view.read_with(cx, |this, _| {
        let p = &this.ed.component_properties(kit.set).unwrap()[0];
        assert_eq!(p.default, PropValue::Variant("Soft".into()));
        assert_eq!(p.kind, vouy_design_core::doc::PropKind::Variant { options: vec!["Soft".into(), "Primary".into()] });
    });
    one_step(&view, cx, |cx| type_in(&view, cx, PartKey::Description, "For actions."));
    type_in(&view, cx, PartKey::Link, "javascript:alert(1)");
    let about = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            (this.ed.doc.get(kit.set).unwrap().component.description.clone(), this.ed.doc.get(kit.set).unwrap().component.link.clone())
        })
    };
    assert_eq!(about(&view, cx), ("For actions.".into(), "https://example.com/button".into()), "only web addresses");
    one_step(&view, cx, |cx| type_in(&view, cx, PartKey::Link, "https://example.com/new"));
    assert_eq!(about(&view, cx).1, "https://example.com/new");
    press_at(cx, "open-link");
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/new"));
}

#[gpui::test]
fn the_palette_places_components(cx: &mut TestAppContext) {
    let (view, kit, _, cx) = with_kit(cx);
    press(cx, "k");
    cx.simulate_input("cards/prod");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let id = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(instance_component(this.ed.doc.get(id).unwrap()), Some(kit.card)));
}

fn save_kit(path: &Path, change: impl FnOnce(&mut Editor, &Kit)) {
    let mut ed = Editor::blank("Shop kit");
    let kit = kit(&mut ed);
    change(&mut ed, &kit);
    std::fs::write(path, file::encode(&ed.doc).unwrap()).unwrap();
}

fn ready(this: &Workspace, id: &str) -> bool {
    matches!(this.shelf.libraries.get(id), Some(Shown::Ready { .. }))
}

#[gpui::test]
fn a_library_is_added_used_updated_and_removed(cx: &mut TestAppContext) {
    let dir = home().join("library");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Shop kit.vouydesign");
    save_kit(&path, |_, _| {});
    let id = Library::open(&path).unwrap().id().to_string();
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("alt-2");
    settle(&view, cx);
    place(cx, "add-library");
    view.update(cx, |this, cx| this.library_picked(&path, cx));
    wait(&view, cx, "the library", |this| ready(this, &id));
    settle(&view, cx);
    place(cx, "library-Shop kit");
    // Without components of its own the first tile is one of the library.
    one_step(&view, cx, |cx| press_at(cx, "asset-0"));
    let button = only(&view, cx);
    view.update(cx, |this, _| {
        let main = this.ed.main_component(button).unwrap();
        assert_eq!((main.library.as_deref(), this.component_name(main.id).as_str()), (Some("Shop kit"), "Button"));
        assert!(!this.can(Cmd::MainComponent) && !this.can(Cmd::PushChanges), "a library is only read");
        assert!(!this.has_library_news());
    });
    let tile = place(cx, "asset-1").center();
    let to = at(&view, cx, 500., 100.);
    one_step(&view, cx, |cx| pull(cx, tile, (f32::from(to.x - tile.x), f32::from(to.y - tile.y)), Modifiers::default()));

    // The file changes while it is used here.
    save_kit(&path, |ed, kit| {
        let first = ed.doc.get(kit.set).unwrap().children[0];
        ed.edit_nodes(&[first], |n| n.corner_radii = [6.; 4]).unwrap();
    });
    view.update(cx, |this, cx| this.watch_libraries(cx));
    wait(&view, cx, "the update", |this| this.toast.as_ref().is_some_and(|t| t.text.contains("Shop kit has")));
    settle(&view, cx);
    view.update(cx, |this, _| assert!(this.has_library_news()));
    press_at(cx, "library-review");
    // Nothing is taken over when nothing is ticked.
    press_at(cx, "update-0");
    press_at(cx, "update-0");
    one_step(&view, cx, |cx| press_at(cx, "update-go"));
    view.update(cx, |this, _| {
        assert_eq!(this.ed.doc.get(button).unwrap().corner_radii, [6.; 4]);
        assert!(!this.has_library_news() && this.dialog.is_none());
    });

    one_step(&view, cx, |cx| {
        press_at(cx, "library-more-Shop kit");
        press_at(cx, "library-remove");
    });
    settle(&view, cx);
    view.read_with(cx, |this, _| {
        assert!(this.ed.doc.get(button).is_some());
        assert!(this.ed.libraries().iter().all(|l| !l.enabled));
    });
    press_at(cx, "library-find");
    view.read_with(cx, |this, _| assert!(this.ed.libraries().iter().any(|l| l.enabled), "it can be put back"));

    // A file that goes away is noticed, and its copies still work.
    std::fs::remove_file(&path).unwrap();
    view.update(cx, |this, cx| this.watch_libraries(cx));
    wait(&view, cx, "the missing file", |this| matches!(this.shelf.libraries.get(&id), Some(Shown::Ready { gone: true, .. })));
}

#[gpui::test]
fn a_style_of_a_library_goes_on_the_selection(cx: &mut TestAppContext) {
    let path = home().join("Paints.vouydesign");
    save_kit(&path, |ed, kit| {
        ed.create_style("Paper", vouy_design_core::doc::StyleProperty::Fill, kit.card).unwrap();
    });
    let id = Library::open(&path).unwrap().id().to_string();
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1280.), px(1500.)));
    let rect = rectangle(&view, cx, (100., 100.), (200., 200.));
    cx.simulate_keystrokes("alt-2");
    view.update(cx, |this, cx| this.library_picked(&path, cx));
    wait(&view, cx, "the library", |this| ready(this, &id));
    settle(&view, cx);
    one_step(&view, cx, |cx| press_at(cx, "library-style-Paper"));
    assert_eq!(fill(&view, cx, rect), PaintKind::Solid(Color::WHITE));
}

#[gpui::test]
fn a_library_that_cannot_be_read_is_refused(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let path = home().join("broken-library.vouydesign");
    std::fs::write(&path, b"not a design").unwrap();
    view.update(cx, |this, cx| this.library_picked(&path, cx));
    wait(&view, cx, "the message", |this| this.toast.as_ref().is_some_and(|t| t.bad));
    view.read_with(cx, |this, _| assert!(this.ed.libraries().is_empty() && !this.ed.can_undo()));
}

/// Saves pictures of what components add when `VOUY_DESIGN_SHOTS` names a folder. Needs a Vulkan driver.
#[test]
fn pictures_of_components() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(PathBuf::from) else { return };
    let dir = dir.join("ui_comps");
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use ThemeChoice::{Dark, Light};
    type Setup = fn(&mut Workspace, &Kit, &[NodeId], &mut gpui::Window, &mut gpui::Context<Workspace>);
    const WIDE: (f32, f32) = (1280., 820.);
    const TALL: (f32, f32) = (1280., 1100.);
    fn assets(this: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<Workspace>) {
        this.run(Cmd::Tab(LeftTab::Assets), window, cx);
    }
    fn menu(this: &mut Workspace, part: crate::panels::right::Part, y: f32, cx: &mut gpui::Context<Workspace>) {
        this.menu = Some((crate::overlays::menus::Menu::Choose(crate::panels::right::Choice::Part(part)), point(px(1010.), px(y))));
        cx.notify();
    }
    use crate::panels::right::Part;
    let shots: [(&str, ThemeChoice, (f32, f32), Setup); 23] = [
        ("assets-dark", Dark, WIDE, |this, _, _, w, cx| assets(this, w, cx)),
        ("assets-light", Light, WIDE, |this, _, _, w, cx| assets(this, w, cx)),
        ("library-light", Light, TALL, |this, _, _, w, cx| assets(this, w, cx)),
        ("library-dark", Dark, TALL, |this, _, _, w, cx| assets(this, w, cx)),
        ("library-menu", Dark, WIDE, |this, _, _, w, cx| assets(this, w, cx)),
        ("library-lost", Light, WIDE, |this, _, _, w, cx| assets(this, w, cx)),
        ("updates-light", Light, WIDE, |this, _, _, w, cx| assets(this, w, cx)),
        ("updates-dark", Dark, WIDE, |this, _, _, w, cx| assets(this, w, cx)),
        ("instance-light", Light, TALL, |this, _, placed, _, _| this.ed.select([placed[2]])),
        ("instance-dark", Dark, TALL, |this, _, placed, _, _| this.ed.select([placed[2]])),
        ("instances", Light, WIDE, |this, _, placed, _, _| this.ed.select(placed[..2].to_vec())),
        ("swap", Dark, WIDE, |this, _, placed, _, cx| {
            this.ed.select([placed[2]]);
            menu(this, Part::Swap, 200., cx);
        }),
        ("set-light", Light, TALL, |this, kit, _, _, _| {
            this.ed.select([kit.set]);
            this.open_property = Some("Style".into());
        }),
        ("set-dark", Dark, TALL, |this, kit, _, _, _| {
            this.ed.select([kit.set]);
            this.open_property = Some("Icon".into());
        }),
        ("variant", Light, TALL, |this, kit, _, _, _| {
            let first = this.ed.doc.get(kit.set).unwrap().children[0];
            this.ed.select([first]);
        }),
        ("add-property", Dark, WIDE, |this, kit, _, _, cx| {
            this.ed.select([kit.card]);
            menu(this, Part::Add, 300., cx);
        }),
        ("bind", Light, WIDE, |this, kit, _, _, cx| {
            let title = this.ed.doc.get(kit.card).unwrap().children[1];
            this.ed.select([title]);
            menu(this, Part::Bind(OverrideField::Characters), 300., cx);
        }),
        ("combine", Dark, WIDE, |this, kit, _, _, _| this.ed.select(kit.icons)),
        ("drag", Light, WIDE, |this, _, _, w, cx| assets(this, w, cx)),
        ("asset-menu", Dark, WIDE, |this, kit, placed, w, cx| {
            assets(this, w, cx);
            this.ed.select([placed[2]]);
            this.menu = Some((crate::overlays::menus::Menu::Asset(kit.set), point(px(90.), px(190.))));
        }),
        ("palette", Light, WIDE, |this, _, _, window, cx| {
            this.open_finder(window, cx);
            let field = this.fields[&Key::Palette].0.clone();
            field.update(cx, |f, cx| f.replace_text_in_range(None, "icon", window, cx));
        }),
        ("narrow-assets", Light, (820., 540.), |this, _, _, w, cx| assets(this, w, cx)),
        ("narrow-instance", Dark, (820., 540.), |this, _, placed, _, _| this.ed.select([placed[2]])),
    ];
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    let path = home().join("Home goods.vouydesign");
    for (name, theme, (w, h), setup) in shots {
        let from_library = name.starts_with("library") || name.starts_with("updates");
        let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
        cx.run_until_parked();
        if from_library {
            save_kit(&path, |_, _| {});
        }
        cx.update_window(window.into(), |view, window, cx| {
            view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.ed = crate::workspace::blank(cx);
                this.ed.doc.name = "Clay shop".into();
                this.tiles.reset();
                this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
                let kit = kit(&mut this.ed);
                let placed = shop(&mut this.ed, &kit);
                if from_library {
                    let lib = Library::open(&path).unwrap();
                    this.ed.enable_library(&lib).unwrap();
                    let keys: Vec<String> = lib.components().into_iter().filter(|c| c.name != "Star").map(|c| c.key).collect();
                    for (i, key) in keys.iter().enumerate() {
                        let id = this.ed.insert_library_component(&lib, key, Vec2::new(1200. + 260. * (i % 2) as f32, 100. + 120. * i as f32)).unwrap();
                        let _ = id;
                    }
                    this.ed.select([]);
                    this.prefs.libraries.insert(lib.id().to_string(), path.clone());
                    for folder in ["/Icons", "/Cards"] {
                        this.shelf.fold(folder);
                    }
                }
                setup(this, &kit, &placed, window, cx);
                this.fit_pending = true;
                cx.notify();
            });
        })
        .unwrap();
        let wait = |cx: &mut gpui::HeadlessAppContext| {
            for _ in 0..25 {
                std::thread::sleep(std::time::Duration::from_millis(16));
                cx.advance_clock(std::time::Duration::from_millis(40));
                cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
                cx.run_until_parked();
            }
        };
        wait(&mut cx);
        if from_library {
            save_kit(&path, |ed, kit| {
                let first = ed.doc.get(kit.set).unwrap().children[0];
                ed.edit_nodes(&[first, kit.card], |n| n.corner_radii = [8.; 4]).unwrap();
                ed.set_property_default(kit.card, "Title", PropValue::Text("Vase".into())).unwrap();
            });
            let review = name.starts_with("updates");
            if name == "library-lost" {
                std::fs::remove_file(&path).unwrap();
            }
            for step in 0..2 {
                cx.update_window(window.into(), |view, _, cx| {
                    view.downcast::<Workspace>().unwrap().update(cx, |this, cx| match step {
                        0 => this.watch_libraries(cx),
                        _ if review => {
                            let id = this.ed.libraries()[0].id.clone();
                            this.review_updates(&id, cx);
                        }
                        _ if name == "library-menu" => {
                            this.shelf.menu_of = Some(this.ed.libraries()[0].id.clone());
                            this.menu = Some((crate::overlays::menus::Menu::Library, point(px(222.), px(365.))));
                            cx.notify();
                        }
                        _ => {}
                    });
                })
                .unwrap();
                wait(&mut cx);
            }
        }
        if name == "drag" {
            let to = cx
                .update_window(window.into(), |view, _, cx| {
                    view.downcast::<Workspace>().unwrap().read_with(cx, |this, _| {
                        let p = this.view.to_screen(Vec2::new(716., 220.));
                        this.area.origin + point(px(p.x), px(p.y))
                    })
                })
                .unwrap();
            let from = point(px(60.), px(170.));
            let held = Some(MouseButton::Left);
            cx.update_window(window.into(), |_, window, cx| {
                let down = gpui::MouseDownEvent { button: MouseButton::Left, position: from, click_count: 1, ..Default::default() };
                window.dispatch_event(gpui::PlatformInput::MouseDown(down), cx);
            })
            .unwrap();
            for position in [from + point(px(30.), px(0.)), to, to] {
                cx.update_window(window.into(), |_, window, cx| {
                    window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, pressed_button: held, ..Default::default() }), cx);
                })
                .unwrap();
                wait(&mut cx);
            }
        }
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, cx| cx.stop_active_drag(window)).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
