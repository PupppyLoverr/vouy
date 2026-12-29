//! Points of shapes, handles inside shapes, scaling, even gaps, rulers, guides, layout grids and text settings.

use gpui::Bounds;
use vouy_design_core::canvas::vector_edit::PointMark;
use vouy_design_core::doc::{Affine, GuideAxis, LayoutGrid, LeadingTrim, ListKind, Node, Rect};

use super::*;
use crate::canvas::fine::{FineCmd, Hot};
use crate::canvas::points::Tool as PointTool;
use crate::overlays::menus::Menu;
use crate::panels::right::Exact;

const NONE: Modifiers = Modifiers { control: false, alt: false, shift: false, platform: false, function: false };
const ALT: Modifiers = Modifiers { alt: true, ..NONE };
const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };

type View = Entity<Workspace>;

fn second() -> Modifiers {
    if cfg!(target_os = "macos") { Modifiers { platform: true, ..NONE } } else { Modifiers { control: true, ..NONE } }
}

fn place(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.run_until_parked();
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"))
}

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    let p = place(cx, name).center();
    cx.simulate_mouse_move(p, None, NONE);
    cx.simulate_click(p, NONE);
    cx.run_until_parked();
}

fn double(view: &View, cx: &mut VisualTestContext, x: f32, y: f32) {
    let position = at(view, cx, x, y);
    for click_count in [1, 2] {
        cx.simulate_event(gpui::MouseDownEvent { position, modifiers: NONE, button: MouseButton::Left, click_count, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position, modifiers: NONE, button: MouseButton::Left, click_count });
    }
}

fn hover(view: &View, cx: &mut VisualTestContext, x: f32, y: f32, keys: Modifiers) {
    let p = at(view, cx, x, y);
    cx.simulate_mouse_move(p, None, keys);
    cx.run_until_parked();
}

fn points(view: &View, cx: &mut VisualTestContext) -> Vec<PointMark> {
    view.read_with(cx, |this, _| this.point_marks().expect("the points should be open").points)
}

fn has_point(view: &View, cx: &mut VisualTestContext, x: f32, y: f32) -> bool {
    points(view, cx).iter().any(|p| (p.at.x - x).abs() < 0.6 && (p.at.y - y).abs() < 0.6)
}

fn open_points(view: &View, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    view.read_with(cx, |this, _| this.precise.points.is_some())
}

fn segments(view: &View, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |this, _| this.point_marks().unwrap().segments.len())
}

/// Types a value in a field of the inspector.
fn enter(view: &View, cx: &mut VisualTestContext, what: Exact, text: &str) {
    cx.run_until_parked();
    focus_field(view, cx, Key::Exact(what));
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn shown_in(view: &View, cx: &mut VisualTestContext, what: Exact) -> String {
    cx.run_until_parked();
    let field = view.read_with(cx, |this, _| this.fields[&Key::Exact(what)].0.clone());
    field.read_with(cx, |f, _| f.text().to_string())
}

fn put(view: &View, cx: &mut VisualTestContext, node: Node) -> NodeId {
    let id = view.update(cx, |this, cx| {
        let page = this.ed.page();
        cx.notify();
        this.ed.insert(node, page, None).unwrap()
    });
    cx.run_until_parked();
    id
}

fn three(view: &View, cx: &mut VisualTestContext) -> [NodeId; 3] {
    let ids = [0., 120., 240.].map(|x| rectangle(view, cx, (100. + x, 100.), (180. + x, 180.)));
    view.update(cx, |this, cx| {
        this.ed.select(ids);
        cx.notify();
    });
    cx.run_until_parked();
    ids
}

fn xs(view: &View, cx: &mut VisualTestContext, ids: &[NodeId]) -> Vec<i32> {
    ids.iter().map(|id| boxed(view, cx, *id)[0]).collect()
}

fn text(view: &View, cx: &mut VisualTestContext, content: &str) -> NodeId {
    cx.simulate_keystrokes("t");
    click(view, cx, 120., 120.);
    for (i, line) in content.lines().enumerate() {
        if i > 0 {
            cx.simulate_keystrokes("enter");
        }
        cx.simulate_input(line);
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    only(view, cx)
}

fn lists(view: &View, cx: &mut VisualTestContext, id: NodeId) -> Vec<Option<ListKind>> {
    view.read_with(cx, |this, _| match &this.ed.doc.nodes[&id].kind {
        NodeKind::Text(t) => t.paragraph_lists().into_iter().map(|l| l.map(|l| l.kind)).collect(),
        _ => panic!("not a text"),
    })
}

#[gpui::test]
fn points_open_move_and_close(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    double(&view, cx, 150., 150.);
    assert!(open_points(&view, cx), "a double click on a shape opens its points");
    place(cx, "points-done");
    assert!(cx.debug_bounds("tools-0").is_none(), "the bar of the points takes the place of the tools");
    assert_eq!(points(&view, cx).len(), 4);

    drag(&view, cx, (200., 100.), (240., 80.), NONE);
    assert!(has_point(&view, cx, 240., 80.));
    assert_eq!(boxed(&view, cx, id), [100, 80, 140, 120], "the layer keeps fitting its points");
    press(cx, "z");
    assert!(open_points(&view, cx), "undo stays with the points");
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100]);
    press(cx, "shift-z");
    assert_eq!(boxed(&view, cx, id), [100, 80, 140, 120]);

    // A drag that Escape gives back.
    let (a, b) = (at(&view, cx, 100., 200.), at(&view, cx, 60., 260.));
    cx.simulate_mouse_down(a, MouseButton::Left, NONE);
    cx.simulate_mouse_move(b, MouseButton::Left, NONE);
    assert!(has_point(&view, cx, 60., 260.));
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(b, MouseButton::Left, NONE);
    assert!(has_point(&view, cx, 100., 200.) && open_points(&view, cx));

    cx.simulate_keystrokes("escape");
    assert!(open_points(&view, cx), "first the selection of points goes");
    cx.simulate_keystrokes("escape");
    assert!(!open_points(&view, cx));
    assert_eq!(only(&view, cx), id);

    cx.simulate_keystrokes("enter");
    assert!(open_points(&view, cx));
    press_at(cx, "points-done");
    assert!(!open_points(&view, cx));
    cx.simulate_keystrokes("enter enter");
    assert!(!open_points(&view, cx), "Enter goes in and out");
    double(&view, cx, 150., 150.);
    double(&view, cx, 500., 400.);
    assert!(!open_points(&view, cx), "a double click beside the shape leaves");
}

#[gpui::test]
fn points_are_selected_nudged_added_and_deleted(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    cx.simulate_keystrokes("enter");
    let picked = |view: &View, cx: &mut VisualTestContext| points(view, cx).iter().filter(|p| p.selected).count();
    drag(&view, cx, (80., 80.), (220., 120.), NONE);
    assert_eq!(picked(&view, cx), 2, "a marquee takes the points in it");
    cx.simulate_keystrokes("up shift-up");
    assert!(has_point(&view, cx, 100., 89.) && has_point(&view, cx, 200., 89.) && has_point(&view, cx, 100., 200.));
    press(cx, "z");
    press(cx, "z");

    click(&view, cx, 100., 100.);
    let p = at(&view, cx, 200., 200.);
    cx.simulate_click(p, SHIFT);
    assert_eq!(picked(&view, cx), 2);
    cx.simulate_keystrokes("alt-w");
    assert!(has_point(&view, cx, 200., 100.) && !has_point(&view, cx, 200., 200.), "aligning acts on the points");
    press(cx, "z");
    press(cx, "a");
    assert_eq!(picked(&view, cx), 4);

    double(&view, cx, 150., 100.);
    assert_eq!(points(&view, cx).len(), 5, "a double click on a line adds a point");
    assert!(has_point(&view, cx, 150., 100.));
    drag(&view, cx, (150., 100.), (150., 60.), NONE);
    cx.simulate_keystrokes("shift-delete");
    assert_eq!((points(&view, cx).len(), segments(&view, cx)), (4, 4), "the path stays whole");
    click(&view, cx, 100., 100.);
    cx.simulate_keystrokes("delete");
    assert_eq!((points(&view, cx).len(), segments(&view, cx)), (3, 2), "deleting opens the path");
    assert!(view.read_with(cx, |this, _| this.ed.doc.get(id).is_some()));
    press(cx, "a");
    cx.simulate_keystrokes("delete");
    assert!(!open_points(&view, cx));
    assert!(view.read_with(cx, |this, _| this.ed.doc.get(id).is_none()), "without points there is no layer");
    press(cx, "z");
    assert!(view.read_with(cx, |this, _| this.ed.doc.get(id).is_some()));
}

#[gpui::test]
fn lines_bend_and_points_turn_smooth(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    cx.simulate_keystrokes("enter c");
    drag(&view, cx, (150., 100.), (150., 60.), NONE);
    let handles = |view: &View, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.point_marks().unwrap().handles.len());
    assert!(handles(&view, cx) >= 2, "a bent line shows its handles");
    assert!(boxed(&view, cx, id)[1] < 75, "the line follows the pointer");
    press(cx, "z");
    // Held for a moment, Ctrl bends with the first tool too.
    cx.simulate_keystrokes("v");
    drag(&view, cx, (150., 100.), (150., 60.), second());
    assert!(boxed(&view, cx, id)[1] < 75);
    press(cx, "z");

    click(&view, cx, 200., 100.);
    cx.simulate_keystrokes("s");
    let mirror = |view: &View, cx: &mut VisualTestContext| points(view, cx).iter().find(|p| p.selected).unwrap().mirror;
    let sharp = vouy_design_core::doc::HandleMirror::None;
    assert_ne!(mirror(&view, cx), sharp);
    cx.simulate_keystrokes("s");
    assert_eq!(handles(&view, cx), 0);
    press_at(cx, "points-bend");
    click(&view, cx, 200., 100.);
    assert_eq!(handles(&view, cx), 2, "the bend tool turns a clicked point smooth");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert_eq!(this.precise.points.as_ref().unwrap().tool, PointTool::Move, "Escape goes back to the first tool"));
}

#[gpui::test]
fn paths_are_cut_joined_closed_and_continued(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    cx.simulate_keystrokes("enter x");
    click(&view, cx, 150., 100.);
    assert_eq!((points(&view, cx).len(), segments(&view, cx)), (6, 5), "a cut leaves two ends");
    assert_eq!(points(&view, cx).iter().filter(|p| p.open).count(), 2);
    press_at(cx, "points-close-path");
    assert!(points(&view, cx).iter().all(|p| !p.open), "the ends meet again");
    press(cx, "z");
    cx.simulate_keystrokes("v");
    drag(&view, cx, (140., 80.), (160., 120.), NONE);
    press(cx, "j");
    assert!(points(&view, cx).iter().all(|p| !p.open), "two ends are joined");
    press(cx, "z");
    press(cx, "z");
    assert_eq!(points(&view, cx).len(), 4);

    cx.simulate_keystrokes("p");
    click(&view, cx, 100., 100.);
    click(&view, cx, 150., 150.);
    click(&view, cx, 200., 200.);
    assert_eq!((points(&view, cx).len(), segments(&view, cx)), (5, 6), "the pen crosses the shape");
    cx.simulate_keystrokes("escape b");
    let before = view.read_with(cx, |this, _| this.ed.rev());
    hover(&view, cx, 180., 120., NONE);
    click(&view, cx, 180., 120.);
    let filled = |view: &View, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            let edit = &this.precise.points.as_ref().unwrap().edit;
            [Vec2::new(180., 120.), Vec2::new(120., 180.)].map(|p| edit.area_at(&this.ed, p).unwrap().filled)
        })
    };
    let [a, b] = filled(&view, cx);
    assert!(a != b, "one half is filled, the other is not");
    assert!(view.read_with(cx, |this, _| this.ed.rev()) > before);
    click(&view, cx, 180., 120.);
    let [a, b] = filled(&view, cx);
    assert!(a == b);
}

#[gpui::test]
fn point_fields_change_the_selected_points(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    cx.simulate_keystrokes("enter");
    click(&view, cx, 200., 100.);
    assert_eq!((shown_in(&view, cx, Exact::PointX), shown_in(&view, cx, Exact::PointY)), ("200".into(), "100".into()));
    enter(&view, cx, Exact::PointX, "260");
    assert!(has_point(&view, cx, 260., 100.));
    assert!(open_points(&view, cx));
    enter(&view, cx, Exact::PointRadius, "12");
    assert_eq!(points(&view, cx).iter().map(|p| p.radius).collect::<Vec<_>>().iter().filter(|r| **r == 12.).count(), 1);
    press(cx, "z");
    press(cx, "z");
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100], "each value is one step");

    click(&view, cx, 200., 100.);
    let label = place(cx, "label-Exact(PointY)").center();
    cx.simulate_mouse_down(label, MouseButton::Left, NONE);
    cx.simulate_mouse_move(point(label.x + px(10.), label.y), MouseButton::Left, NONE);
    cx.simulate_mouse_move(point(label.x + px(30.), label.y), MouseButton::Left, NONE);
    cx.simulate_mouse_up(point(label.x + px(30.), label.y), MouseButton::Left, NONE);
    assert!(has_point(&view, cx, 200., 130.), "the label drags the point");
    press(cx, "z");
    assert!(has_point(&view, cx, 200., 100.), "in one step");
}

#[gpui::test]
fn the_mode_ends_when_something_else_is_selected(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let other = rectangle(&view, cx, (300., 300.), (350., 350.));
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    cx.simulate_keystrokes("enter");
    assert!(open_points(&view, cx));
    view.update(cx, |this, cx| {
        this.ed.select([other]);
        cx.notify();
    });
    assert!(!open_points(&view, cx));
    view.update(cx, |this, _| this.ed.select([id]));
    cx.simulate_keystrokes("enter");
    press(cx, "d");
    assert!(!open_points(&view, cx), "a command for layers leaves the points");
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children.len(), 3));
    cx.simulate_keystrokes("enter");
    let layer = only(&view, cx);
    view.update(cx, |this, cx| {
        this.ed.delete(&[layer]).unwrap();
        cx.notify();
    });
    assert!(!open_points(&view, cx), "the layer went away");
}

#[gpui::test]
fn handles_inside_shapes_change_them(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (300., 260.));
    hover(&view, cx, 114., 114., NONE);
    view.read_with(cx, |this, _| assert!(matches!(this.precise.hot, Some(Hot::Shape(_)))));
    drag(&view, cx, (114., 114.), (144., 144.), NONE);
    let radii = |view: &View, cx: &mut VisualTestContext, id: NodeId| view.read_with(cx, |this, _| this.ed.doc.nodes[&id].corner_radii);
    let r = radii(&view, cx, id);
    assert!(r[0] > 20. && r == [r[0]; 4], "{r:?}");
    press(cx, "z");
    assert_eq!(radii(&view, cx, id), [0.; 4]);
    drag(&view, cx, (114., 114.), (144., 144.), ALT);
    let r = radii(&view, cx, id);
    assert!(r[0] > 20. && r[2] == 0., "Alt takes one corner: {r:?}");

    cx.simulate_keystrokes("shift-s");
    drag(&view, cx, (400., 100.), (600., 300.), NONE);
    let star = only(&view, cx);
    let marks = view.read_with(cx, |this, _| vouy_design_core::canvas::shape_marks(&this.ed, star, this.view.zoom));
    let of = |f: fn(&vouy_design_core::canvas::ShapeHandle) -> bool| marks.iter().find(|m| f(&m.handle)).map(|m| m.at).unwrap();
    use vouy_design_core::canvas::ShapeHandle as H;
    let ratio = of(|h| *h == H::StarRatio);
    let kind = |view: &View, cx: &mut VisualTestContext, id: NodeId| view.read_with(cx, |this, _| this.ed.doc.nodes[&id].kind.clone());
    let NodeKind::Star { count, inner_ratio } = kind(&view, cx, star) else { panic!("not a star") };
    drag(&view, cx, (ratio.x, ratio.y), (500. + (ratio.x - 500.) * 1.5, 200. + (ratio.y - 200.) * 1.5), NONE);
    let NodeKind::Star { inner_ratio: now, .. } = kind(&view, cx, star) else { panic!("not a star") };
    assert!(now > inner_ratio + 0.05, "{inner_ratio} became {now}");
    let more = of(|h| *h == H::PointCount);
    drag(&view, cx, (more.x, more.y), (more.x, more.y - 40.), NONE);
    let NodeKind::Star { count: now, .. } = kind(&view, cx, star) else { panic!("not a star") };
    assert_ne!(now, count);

    cx.simulate_keystrokes("o");
    drag(&view, cx, (100., 320.), (300., 520.), NONE);
    let disk = only(&view, cx);
    let marks = view.read_with(cx, |this, _| vouy_design_core::canvas::shape_marks(&this.ed, disk, this.view.zoom));
    let end = marks.iter().find(|m| m.handle == H::ArcEnd).unwrap().at;
    drag(&view, cx, (end.x, end.y), (200., 500.), NONE);
    let NodeKind::Ellipse(arc) = kind(&view, cx, disk) else { panic!("not an ellipse") };
    assert!((arc.end - arc.start).abs() < 6., "the circle is open: {arc:?}");
}

#[gpui::test]
fn the_scale_tool_scales_everything(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, _| {
        this.ed
            .edit_nodes(&[id], |n| {
                n.corner_radii = [10.; 4];
                n.stroke.paints = vec![Paint::solid(vouy_design_core::doc::Color::BLACK)];
                n.stroke.weight = 2.;
            })
            .unwrap();
    });
    cx.simulate_keystrokes("k");
    view.read_with(cx, |this, _| assert_eq!(this.tool, Tool::Scale));
    drag(&view, cx, (200., 200.), (300., 300.), NONE);
    assert_eq!(boxed(&view, cx, id), [100, 100, 200, 200]);
    let look = |view: &View, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            let n = &this.ed.doc.nodes[&id];
            (n.corner_radii[0], n.stroke.weight)
        })
    };
    assert_eq!(look(&view, cx), (20., 4.));
    press(cx, "z");
    assert_eq!((boxed(&view, cx, id), look(&view, cx)), ([100, 100, 100, 100], (10., 2.)));

    enter(&view, cx, Exact::Factor, "1.5");
    assert_eq!(boxed(&view, cx, id), [75, 75, 150, 150], "around the middle");
    assert_eq!(shown_in(&view, cx, Exact::Factor), "1");
    press(cx, "z");
    press_at(cx, "anchor-0-0");
    press_at(cx, "scale-Double");
    assert_eq!(boxed(&view, cx, id), [100, 100, 200, 200], "around the corner");
    press_at(cx, "scale-Half");
    assert_eq!(boxed(&view, cx, id), [100, 100, 100, 100]);
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert_eq!(this.tool, Tool::Select));
}

#[gpui::test]
fn even_gaps_are_dragged_typed_and_swapped(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let ids = three(&view, cx);
    assert_eq!(shown_in(&view, cx, Exact::GapX), "40");
    hover(&view, cx, 200., 140., NONE);
    view.read_with(cx, |this, _| assert_eq!(this.precise.hot, Some(Hot::Gap(0))));
    drag(&view, cx, (200., 140.), (210., 140.), NONE);
    assert_eq!(xs(&view, cx, &ids), [100, 240, 380], "every gap grows");
    press(cx, "z");
    assert_eq!(xs(&view, cx, &ids), [100, 220, 340]);
    enter(&view, cx, Exact::GapX, "10");
    assert_eq!(xs(&view, cx, &ids), [100, 190, 280]);
    let label = place(cx, "label-Exact(GapX)").center();
    cx.simulate_mouse_down(label, MouseButton::Left, NONE);
    cx.simulate_mouse_move(point(label.x + px(6.), label.y), MouseButton::Left, NONE);
    cx.simulate_mouse_move(point(label.x + px(20.), label.y), MouseButton::Left, NONE);
    cx.simulate_mouse_up(point(label.x + px(20.), label.y), MouseButton::Left, NONE);
    assert_eq!(xs(&view, cx, &ids), [100, 210, 320], "the label adds its way to every gap");
    press(cx, "z");
    press(cx, "z");
    assert_eq!(xs(&view, cx, &ids), [100, 220, 340]);

    drag(&view, cx, (140., 140.), (380., 150.), NONE);
    assert_eq!(xs(&view, cx, &ids), [340, 220, 100], "a ring dropped on another layer swaps them");
    press(cx, "z");
    let p = at(&view, cx, 260., 140.);
    cx.simulate_mouse_move(p, None, NONE);
    cx.simulate_click(p, NONE);
    assert_eq!(only(&view, cx), ids[1], "a click on a ring selects the layer");
}

#[gpui::test]
fn layers_are_tidied_swapped_and_rounded(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let ids = three(&view, cx);
    view.update(cx, |this, cx| {
        this.ed.nudge(&ids[1..2], 13.3, 4.).unwrap();
        cx.notify();
    });
    cx.run_until_parked();
    press_at(cx, "do-tidy");
    let b: Vec<_> = ids.iter().map(|id| boxed(&view, cx, *id)).collect();
    assert!(b[1][1] == b[0][1] && b[2][1] == b[0][1] && b[1][0] - b[0][0] == b[2][0] - b[1][0], "{b:?}");
    press(cx, "z");
    press(cx, "alt-shift-t");
    let c: Vec<_> = ids.iter().map(|id| boxed(&view, cx, *id)).collect();
    assert_eq!(b, c, "the key does the same");
    press(cx, "z");
    press_at(cx, "do-pixels");
    view.read_with(cx, |this, _| assert_eq!(this.ed.bounds(ids[1]).unwrap().x, 233.));
    assert!(cx.debug_bounds("do-swap").is_none(), "only two layers can be swapped");
    view.update(cx, |this, cx| {
        this.ed.select([ids[0], ids[2]]);
        cx.notify();
    });
    press_at(cx, "do-swap");
    assert_eq!(xs(&view, cx, &ids), [340, 233, 100]);
}

#[gpui::test]
fn properties_and_layers_are_pasted_onto_others(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let red = rectangle(&view, cx, (100., 100.), (160., 160.));
    let paint = Paint::solid(vouy_design_core::doc::Color::from_hex("E5484D").unwrap());
    view.update(cx, |this, _| this.ed.edit_nodes(&[red], |n| n.fills = vec![paint.clone()]).unwrap());
    let look = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    cx.simulate_keystrokes(&format!("{look}-alt-c"));
    let other = rectangle(&view, cx, (300., 100.), (400., 200.));
    cx.simulate_keystrokes(&format!("{look}-alt-v"));
    assert_eq!(fill(&view, cx, other), paint.kind);
    assert_eq!(boxed(&view, cx, other), [300, 100, 100, 100]);

    click(&view, cx, 130., 130.);
    press(cx, "c");
    click(&view, cx, 350., 150.);
    press(cx, "shift-v");
    let over = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children.len(), 3));
    assert_ne!(over, other);
    press(cx, "z");
    click(&view, cx, 350., 150.);
    press(cx, "shift-r");
    view.read_with(cx, |this, _| {
        assert!(this.ed.doc.get(other).is_none(), "the layer was replaced");
        assert_eq!(this.ed.page_node().children.len(), 2);
    });
    press(cx, "z");
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(other).is_some()));
}

#[gpui::test]
fn layers_under_the_pointer_can_be_picked(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let low = rectangle(&view, cx, (100., 100.), (300., 300.));
    let top = view.update(cx, |this, _| {
        let page = this.ed.page();
        this.ed.insert(Node::rectangle(NodeId(0), Rect::new(150., 150., 60., 60.)), page, None).unwrap()
    });
    let p = at(&view, cx, 180., 180.);
    cx.simulate_mouse_down(p, MouseButton::Right, second());
    cx.simulate_mouse_up(p, MouseButton::Right, second());
    view.read_with(cx, |this, _| assert!(matches!(this.menu, Some((Menu::Under(_), _)))));
    let row = place(cx, "under-1").center();
    cx.simulate_mouse_move(row, None, NONE);
    view.read_with(cx, |this, _| assert_eq!(this.hover, Some(low), "the row marks its layer"));
    cx.simulate_click(row, NONE);
    assert_eq!(only(&view, cx), low);

    cx.simulate_mouse_down(p, MouseButton::Right, NONE);
    cx.simulate_mouse_up(p, MouseButton::Right, NONE);
    press_at(cx, "select-layer");
    press_at(cx, "under-0");
    assert_eq!(only(&view, cx), top);
}

#[gpui::test]
fn guides_come_out_of_the_rulers(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let free = view.read_with(cx, |this, _| this.free());
    cx.simulate_keystrokes("shift-r");
    let side = place(cx, "ruler-side").center();
    let less = view.read_with(cx, |this, _| this.free());
    assert!(less.x > free.x && less.y > free.y && less.w < free.w, "the rulers have their own room");
    let guides = |view: &View, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.ed.guides(this.ed.page()).iter().map(|g| (g.guide.axis, g.guide.offset, g.guide.frame)).collect::<Vec<_>>())
    };
    let pull = |cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>| {
        cx.simulate_mouse_move(from, None, NONE);
        cx.simulate_mouse_down(from, MouseButton::Left, NONE);
        cx.simulate_mouse_move(point((from.x + to.x) / 2., (from.y + to.y) / 2.), MouseButton::Left, NONE);
        cx.simulate_mouse_move(to, MouseButton::Left, NONE);
        cx.run_until_parked();
        cx.simulate_mouse_up(to, MouseButton::Left, NONE);
        cx.run_until_parked();
    };
    let to = at(&view, cx, 200.4, 300.);
    pull(cx, side, to);
    assert_eq!(guides(&view, cx), [(GuideAxis::X, 200., None)], "on a whole unit");
    let (a, b) = (at(&view, cx, 200., 340.), at(&view, cx, 260., 340.));
    pull(cx, a, b);
    assert_eq!(guides(&view, cx), [(GuideAxis::X, 260., None)]);
    press(cx, "z");
    assert_eq!(guides(&view, cx), [(GuideAxis::X, 200., None)]);
    pull(cx, a, side);
    assert_eq!(guides(&view, cx), [], "back on the ruler it is gone");

    let frame = put(&view, cx, Node::frame(NodeId(0), Rect::new(100., 100., 300., 300.)));
    let (top, to) = (place(cx, "ruler-top").center(), at(&view, cx, 200., 150.));
    pull(cx, top, to);
    assert_eq!(guides(&view, cx), [(GuideAxis::Y, 50., Some(frame))], "a guide over a frame belongs to it");
    cx.simulate_keystrokes("delete");
    assert_eq!(guides(&view, cx), [], "Delete takes the guide that was just made");
    pull(cx, top, to);
    assert_eq!(guides(&view, cx).len(), 1);
    let p = at(&view, cx, 300., 150.);
    cx.simulate_mouse_move(p, None, NONE);
    cx.simulate_click(p, NONE);
    view.read_with(cx, |this, _| assert_eq!((this.precise.guide, this.ed.selection().len()), (Some(0), 0)));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert_eq!((this.precise.guide, this.ed.selection().len()), (None, 0)));
    cx.simulate_keystrokes("delete");
    assert_eq!(guides(&view, cx).len(), 1, "Escape lets go of it");
    press(cx, ";");
    view.read_with(cx, |this, _| assert!(!this.ed.aids.guides));
    hover(&view, cx, 300., 150., NONE);
    view.read_with(cx, |this, _| assert_eq!(this.precise.hot, None, "hidden guides are not grabbed"));
    view.update_in(cx, |this, window, cx| this.run(Cmd::Fine(FineCmd::ClearGuides), window, cx));
    assert_eq!(guides(&view, cx), []);
    cx.simulate_keystrokes("shift-r");
    assert!({
        cx.run_until_parked();
        cx.debug_bounds("ruler-top").is_none()
    });
}

#[gpui::test]
fn frames_get_layout_grids(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let frame = put(&view, cx, Node::frame(NodeId(0), Rect::new(100., 100., 400., 300.)));
    view.update(cx, |this, cx| {
        this.ed.select([frame]);
        cx.notify();
    });
    let grids = |view: &View, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.layout_grids(frame).to_vec());
    press_at(cx, "add-grid");
    assert!(matches!(grids(&view, cx)[..], [LayoutGrid::Columns { count: 12, .. }]));
    enter(&view, cx, Exact::GridCount(0), "4");
    enter(&view, cx, Exact::GridGutter(0), "20");
    enter(&view, cx, Exact::GridMargin(0), "32");
    assert!(matches!(grids(&view, cx)[..], [LayoutGrid::Columns { count: 4, gutter: 20., offset: 32., .. }]));
    press(cx, "z");
    assert!(matches!(grids(&view, cx)[..], [LayoutGrid::Columns { count: 4, gutter: 20., offset: 24., .. }]));

    view.update(cx, |this, cx| {
        this.menu = Some((Menu::Choose(crate::panels::right::Choice::GridKind(0)), point(px(600.), px(300.))));
        cx.notify();
    });
    press_at(cx, "grid-kind-2");
    assert!(matches!(grids(&view, cx)[..], [LayoutGrid::Grid { size: 8., .. }]));
    enter(&view, cx, Exact::GridSize(0), "20");
    assert!(matches!(grids(&view, cx)[..], [LayoutGrid::Grid { size: 20., .. }]));
    view.update(cx, |this, cx| {
        let red = vouy_design_core::doc::Color::from_hex("0050FF").unwrap();
        this.set_color(crate::overlays::picker::Target::Grid(0), red, false, false, cx);
    });
    let LayoutGrid::Grid { color, .. } = &grids(&view, cx)[0] else { panic!("not a grid") };
    assert!(color.b == 1. && color.a < 0.2, "the opacity stays");

    cx.simulate_keystrokes("shift-g");
    view.read_with(cx, |this, _| assert!(!this.ed.aids.grids));
    press_at(cx, "show-grids");
    view.read_with(cx, |this, _| assert!(this.ed.aids.grids));
    press_at(cx, "grid-remove-0");
    assert!(grids(&view, cx).is_empty());
}

#[gpui::test]
fn alt_measures_to_the_layer_under_the_pointer(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let other = rectangle(&view, cx, (300., 100.), (400., 200.));
    rectangle(&view, cx, (100., 100.), (200., 200.));
    hover(&view, cx, 350., 150., NONE);
    let target = |view: &View, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.measured_to());
    assert_eq!(target(&view, cx), None);
    cx.simulate_modifiers_change(ALT);
    cx.run_until_parked();
    assert_eq!(target(&view, cx), Some(other), "the key alone is enough");
    cx.simulate_modifiers_change(NONE);
    assert_eq!(target(&view, cx), None);
    hover(&view, cx, 600., 400., ALT);
    assert_eq!(target(&view, cx), None, "on the page there is nothing to measure to");
}

#[gpui::test]
fn text_gets_lists_trim_lines_and_features(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = text(&view, cx, "One\nTwo\nThree");
    press(cx, "shift-8");
    assert_eq!(lists(&view, cx, id), [Some(ListKind::Bullet); 3]);
    press(cx, "shift-7");
    assert_eq!(lists(&view, cx, id), [Some(ListKind::Numbered); 3]);
    press(cx, "shift-7");
    assert_eq!(lists(&view, cx, id), [None; 3], "the same key takes it away");
    cx.simulate_keystrokes("enter");
    press(cx, "shift-8");
    view.read_with(cx, |this, _| assert!(this.text.is_some(), "typing goes on"));
    assert_eq!(lists(&view, cx, id), [None, None, Some(ListKind::Bullet)], "only where the caret is");
    press(cx, "shift-8");
    assert_eq!(lists(&view, cx, id), [None; 3]);
    press(cx, "a");
    press(cx, "shift-8");
    cx.simulate_keystrokes("escape");
    assert_eq!(lists(&view, cx, id), [Some(ListKind::Bullet); 3]);
    press(cx, "shift-8");

    press_at(cx, "more-Text");
    enter(&view, cx, Exact::MaxLines, "2");
    let props = |view: &View, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| match &this.ed.doc.nodes[&id].kind {
            NodeKind::Text(t) => (t.max_lines, t.paragraph.leading_trim, t.style.features.clone()),
            _ => panic!("not a text"),
        })
    };
    assert_eq!(props(&view, cx).0, Some(2));
    focus_field(&view, cx, Key::Exact(Exact::MaxLines));
    cx.simulate_keystrokes("backspace enter");
    assert_eq!(props(&view, cx).0, None, "empty shows all lines");

    press_at(cx, "switch-Trim to the capitals");
    assert_eq!(props(&view, cx).1, LeadingTrim::CapHeight);
    let tag = view.read_with(cx, |this, _| this.ed.text_features(id).iter().map(|f| f.tag.clone()).find(|t| t == "tnum")).expect("Geist has it");
    view.update(cx, |this, cx| {
        this.menu = Some((Menu::Choose(crate::panels::right::Choice::Features), point(px(600.), px(100.))));
        cx.notify();
    });
    press_at(cx, "feature-tnum");
    assert_eq!(props(&view, cx).2, [(tag, 1)]);
    press_at(cx, "feature-tnum");
    assert_eq!(props(&view, cx).2, [], "off again is as the font has it");
    press_at(cx, "feature-kern");
    assert_eq!(props(&view, cx).2, [("kern".into(), 0)], "what the font has on can be taken away");
}

#[gpui::test]
fn turned_shapes_work_the_same(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let mut node = Node::rectangle(NodeId(0), Rect::new(200., 200., 100., 100.));
    node.transform = Affine::translate(250., 200.) * Affine::rotate(std::f32::consts::FRAC_PI_4);
    let id = put(&view, cx, node);
    view.update(cx, |this, _| this.ed.select([id]));
    cx.simulate_keystrokes("enter");
    assert!(has_point(&view, cx, 250., 200.));
    drag(&view, cx, (250., 200.), (250., 160.), NONE);
    assert!(has_point(&view, cx, 250., 160.));
    click(&view, cx, 250., 160.);
    enter(&view, cx, Exact::PointX, "270");
    assert!(has_point(&view, cx, 270., 160.), "fields count along the page");
}

// Pictures

enum Act {
    /// The pointer goes to a page point.
    To(f32, f32, Modifiers),
    Down(f32, f32),
    Click(f32, f32),
    Right(f32, f32),
    /// The same in pixels of the window.
    Window(f32, f32),
}

/// A poster and a board with shapes, colours and text.
fn herbarium(this: &mut Workspace) {
    use vouy_design_core::canvas::{Draw, Mods, Shape, new_text};
    use vouy_design_core::doc::{Color, GradientStop};
    let color = |hex: &str| Color::from_hex(hex).unwrap();
    let ed = &mut this.ed;
    let shape = |ed: &mut vouy_design_core::Editor, kind, name: &str, r: [f32; 4], fill: &str, radius: f32| {
        let mut draw = Draw::begin(ed, kind, Vec2::new(r[0], r[1]), None);
        draw.update(Vec2::new(r[0] + r[2], r[1] + r[3]), Mods::default(), 0.);
        let id = draw.finish(ed).unwrap().unwrap();
        ed.rename(id, name).unwrap();
        ed.edit_nodes(&[id], |n| {
            n.fills = vec![Paint::solid(color(fill))];
            n.corner_radii = [radius; 4];
        })
        .unwrap();
        id
    };
    let write = |ed: &mut vouy_design_core::Editor, name: &str, text: &str, x: f32, y: f32, px: f32, weight: u16, hex: &str| {
        let id = new_text(ed, Vec2::new(x, y)).unwrap();
        ed.set_text(id, text).unwrap();
        ed.rename(id, name).unwrap();
        ed.edit_nodes(&[id], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                (t.style.font_size, t.style.font_weight) = (px, weight);
                t.style.fills = vec![Paint::solid(color(hex))];
            }
        })
        .unwrap();
        let home = ed.doc.get(id).and_then(|n| n.parent).and_then(|p| ed.bounds(p)).map_or((0., 0.), |b| (b.x, b.y));
        ed.place(&[id], Placement { x: Some(x - home.0), y: Some(y - home.1), ..Default::default() }).unwrap();
        id
    };
    let poster = shape(ed, Shape::Frame, "Poster", [0., 0., 420., 560.], "F4EFE4", 24.);
    let sky = shape(ed, Shape::Rectangle, "Sky", [24., 24., 372., 330.], "FFFFFF", 18.);
    ed.edit_nodes(&[sky], |n| {
        n.fills = vec![Paint {
            kind: PaintKind::LinearGradient {
                handles: [Vec2::new(0.5, 0.), Vec2::new(0.5, 1.), Vec2::new(1., 0.)],
                stops: vec![GradientStop { pos: 0., color: color("BFD8CF") }, GradientStop { pos: 1., color: color("F6D9B8") }],
            },
            ..Paint::solid(color("FFFFFF"))
        }];
    })
    .unwrap();
    shape(ed, Shape::Ellipse, "Sun", [250., 58., 96., 96.], "F2A65A", 0.);
    let leaf = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="270"><path fill="#2F5D50" d="M100 262 C 96 220 88 190 60 170 C 20 142 4 96 22 52 C 62 60 92 92 98 134 C 98 80 110 34 152 8 C 186 56 178 128 116 172 C 104 190 104 224 100 262 Z"/></svg>"##;
    let leaf = ed.import_svg(leaf, "Leaf", poster, Vec2::new(56., 54.)).unwrap();
    this.ed.select([leaf]);
    let ed = &mut this.ed;
    let ids: Vec<NodeId> = ed.doc.nodes.values().filter(|n| matches!(n.kind, NodeKind::Vector { .. })).map(|n| n.id).collect();
    ed.rename(ids[0], "Leaf shape").unwrap();
    write(ed, "Title", "Herbarium", 24., 384., 44., 600, "23372F");
    write(ed, "Lead", "Leaves of the riverside, collected\nfrom the first thaw to late October.", 24., 448., 16., 400, "6B7A70");
    let board = shape(ed, Shape::Frame, "Board", [470., 0., 440., 560.], "FFFFFF", 24.);
    write(ed, "Heading", "Colours of 2026", 494., 26., 24., 600, "23372F");
    for (i, (name, hex)) in [("Moss", "2F5D50"), ("Clay", "D9764A"), ("Sand", "F2CF9B")].into_iter().enumerate() {
        shape(ed, Shape::Rectangle, name, [494. + i as f32 * 138., 76., 116., 150.], hex, 20.);
    }
    shape(ed, Shape::Star, "Badge", [500., 262., 120., 120.], "E9B44C", 0.);
    let ring = shape(ed, Shape::Ellipse, "Ring", [680., 256., 140., 140.], "2F5D50", 0.);
    ed.edit_nodes(&[ring], |n| {
        n.kind = NodeKind::Ellipse(vouy_design_core::doc::ArcData { start: -1.57, end: 3.1, inner_radius: 0.62 });
    })
    .unwrap();
    let steps = write(ed, "Steps", "Pick on a dry morning\nPress between two papers\nWait for 14 days", 494., 430., 17., 400, "3B4A42");
    ed.set_type(&[steps], &vouy_design_core::ops::TypeChange::List(Some(ListKind::Numbered))).unwrap();
    this.ed.doc.name = "Herbarium".into();
    this.open_layers.extend([poster, board]);
}

fn choose(this: &mut Workspace, names: &[&str]) {
    let ids: Vec<NodeId> = names.iter().map(|n| named(this, n)).collect();
    this.ed.select(ids);
}

/// Saves pictures of this file's surfaces when `VOUY_DESIGN_SHOTS` names a folder. Needs a Vulkan driver.
#[test]
fn pictures_of_precise_work() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(PathBuf::from) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use Act::*;
    use vouy_design_core::prefs::ThemeChoice::{Dark, Light};
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    const WIDE: (f32, f32) = (1360., 860.);
    let leaf: Setup = |this, _, cx| {
        choose(this, &["Leaf shape"]);
        let id = named(this, "Leaf shape");
        this.enter_points(id, cx);
    };
    let cards: Setup = |this, _, _| choose(this, &["Moss", "Clay", "Sand"]);
    let ruled: Setup = |this, _, _| {
        choose(this, &["Title"]);
        this.prefs.rulers = true;
        let (poster, board) = (named(this, "Poster"), named(this, "Board"));
        use vouy_design_core::doc::Guide;
        for (axis, offset, frame) in [
            (GuideAxis::X, 24., Some(poster)),
            (GuideAxis::X, 396., Some(poster)),
            (GuideAxis::Y, 354., Some(poster)),
            (GuideAxis::Y, 76., Some(board)),
            (GuideAxis::Y, 280., None),
        ] {
            this.ed.add_guide(Guide { axis, offset, frame }).unwrap();
        }
    };
    let grids: Setup = |this, _, _| {
        let (poster, board) = (named(this, "Poster"), named(this, "Board"));
        let pink = vouy_design_core::doc::Color { r: 1., g: 0.2, b: 0.35, a: 0.12 };
        this.ed.add_layout_grid(&[poster], LayoutGrid::Columns { count: 6, gutter: 16., offset: 24., color: pink }).unwrap();
        let blue = vouy_design_core::doc::Color { r: 0.1, g: 0.4, b: 1., a: 0.14 };
        this.ed.add_layout_grid(&[board], LayoutGrid::Grid { size: 20., color: blue }).unwrap();
        this.ed.add_layout_grid(&[poster], LayoutGrid::Rows { count: 5, gutter: 16., offset: 24., color: blue }).unwrap();
        this.ed.select([poster]);
    };
    let steps: Setup = |this, _, _| choose(this, &["Steps"]);
    type Shot = (&'static str, vouy_design_core::prefs::ThemeChoice, (f32, f32), Setup, Vec<Act>);
    let shots: Vec<Shot> = vec![
        ("points-dark", Dark, WIDE, leaf, vec![Click(154., 188.), To(222., 130., NONE)]),
        ("points-light", Light, WIDE, leaf, vec![Click(209., 62.), To(120., 150., NONE)]),
        ("points-narrow", Dark, (820., 560.), leaf, vec![Click(154., 188.)]),
        (
            "points-pen",
            Light,
            WIDE,
            |this, window, cx| {
                choose(this, &["Leaf shape"]);
                let id = named(this, "Leaf shape");
                this.enter_points(id, cx);
                this.run(Cmd::Fine(FineCmd::Point(PointTool::Pen)), window, cx);
            },
            vec![Click(156., 314.), Click(250., 290.), To(300., 220., NONE)],
        ),
        (
            "points-fill",
            Dark,
            WIDE,
            |this, window, cx| {
                choose(this, &["Leaf shape"]);
                let id = named(this, "Leaf shape");
                this.enter_points(id, cx);
                this.run(Cmd::Fine(FineCmd::Point(PointTool::Fill)), window, cx);
            },
            vec![To(190., 140., NONE)],
        ),
        ("shape-star", Light, WIDE, |this, _, _| choose(this, &["Badge"]), vec![To(560., 322., NONE)]),
        ("shape-radius", Dark, WIDE, |this, _, _| choose(this, &["Moss"]), vec![To(514., 96., NONE), Down(514., 96.), To(530., 112., NONE)]),
        ("shape-arc", Dark, WIDE, |this, _, _| choose(this, &["Ring"]), vec![To(750., 326., NONE)]),
        (
            "scale",
            Light,
            WIDE,
            |this, _, _| {
                choose(this, &["Title", "Lead"]);
                this.tool = Tool::Scale;
            },
            vec![],
        ),
        (
            "scale-drag",
            Dark,
            WIDE,
            |this, _, _| {
                choose(this, &["Badge"]);
                this.tool = Tool::Scale;
            },
            vec![Down(620., 382.), To(650., 412., NONE)],
        ),
        ("gaps-dark", Dark, WIDE, cards, vec![To(621., 151., NONE)]),
        ("gaps-swap", Light, WIDE, cards, vec![To(552., 151., NONE), Down(552., 151.), To(828., 170., NONE)]),
        ("rulers-light", Light, WIDE, ruled, vec![]),
        ("rulers-dark", Dark, WIDE, ruled, vec![To(396., 500., NONE), Down(396., 500.), To(300., 480., NONE)]),
        ("rulers-narrow", Dark, (820., 560.), ruled, vec![]),
        ("grids-light", Light, WIDE, grids, vec![]),
        ("grids-dark", Dark, WIDE, grids, vec![]),
        ("distances", Light, WIDE, |this, _, _| choose(this, &["Badge"]), vec![To(750., 270., ALT)]),
        ("distances-parent", Dark, WIDE, |this, _, _| choose(this, &["Clay"]), vec![To(690., 160., ALT)]),
        ("text-light", Light, (1360., 1000.), steps, vec![]),
        (
            "text-features",
            Dark,
            (1360., 1000.),
            |this, _, _| {
                choose(this, &["Steps"]);
                this.menu = Some((Menu::Choose(crate::panels::right::Choice::Features), point(px(1080.), px(260.))));
            },
            vec![],
        ),
        ("select-layer", Light, WIDE, |_, _, _| {}, vec![Right(200., 200.), Window(1., 1.)]),
        ("canvas-menu", Dark, (1360., 1000.), cards, vec![Right(552., 151.)]),
        ("shortcuts", Light, (1360., 1000.), |this, window, cx| this.run(Cmd::Shortcuts, window, cx), vec![]),
        (
            "tools",
            Dark,
            WIDE,
            |this, _, _| {
                choose(this, &["Badge"]);
                this.menu = Some((Menu::Tools(0), point(px(530.), px(800.))));
            },
            vec![],
        ),
    ];
    let only = std::env::var("VOUY_DESIGN_SHOT").ok();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    for (name, theme, (w, h), setup, acts) in shots.into_iter().filter(|(name, ..)| only.as_ref().is_none_or(|o| name.contains(o.as_str()))) {
        let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |view, window, cx| {
            view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.ed = crate::workspace::blank(cx);
                this.tiles.reset();
                this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
                herbarium(this);
                this.ed.select([]);
                setup(this, window, cx);
                this.fit_pending = true;
                cx.notify();
            });
        })
        .unwrap();
        let settle = |cx: &mut gpui::HeadlessAppContext, frames: usize| {
            for _ in 0..frames {
                std::thread::sleep(std::time::Duration::from_millis(16));
                cx.advance_clock(std::time::Duration::from_millis(40));
                cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
                cx.run_until_parked();
            }
        };
        settle(&mut cx, 20);
        let mut held = None;
        for act in acts {
            cx.update_window(window.into(), |view, window, cx| {
                let workspace = view.downcast::<Workspace>().unwrap();
                let spot = |x: f32, y: f32, cx: &gpui::App| {
                    let this = workspace.read(cx);
                    let p = this.view.to_screen(Vec2::new(x, y));
                    this.area.origin + point(px(p.x), px(p.y))
                };
                use gpui::PlatformInput::{MouseDown, MouseMove, MouseUp};
                let down = |position, button| MouseDown(gpui::MouseDownEvent { position, button, modifiers: NONE, click_count: 1, first_mouse: false });
                let up = |position, button| MouseUp(gpui::MouseUpEvent { position, button, modifiers: NONE, click_count: 1 });
                let to = |position, pressed_button, modifiers| MouseMove(gpui::MouseMoveEvent { position, pressed_button, modifiers });
                let events = match act {
                    To(x, y, keys) => vec![to(spot(x, y, cx), held, keys)],
                    Down(x, y) => {
                        held = Some(MouseButton::Left);
                        let p = spot(x, y, cx);
                        vec![to(p, None, NONE), down(p, MouseButton::Left)]
                    }
                    Click(x, y) => {
                        let p = spot(x, y, cx);
                        vec![to(p, None, NONE), down(p, MouseButton::Left), up(p, MouseButton::Left)]
                    }
                    Right(x, y) => {
                        let (p, button) = (spot(x, y, cx), MouseButton::Right);
                        let keys = if name == "select-layer" { second() } else { NONE };
                        vec![MouseDown(gpui::MouseDownEvent { position: p, button, modifiers: keys, click_count: 1, first_mouse: false }), up(p, button)]
                    }
                    Window(x, y) => vec![to(point(px(x), px(y)), None, NONE)],
                };
                for event in events {
                    window.dispatch_event(event, cx);
                }
            })
            .unwrap();
            settle(&mut cx, 2);
        }
        settle(&mut cx, 6);
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
