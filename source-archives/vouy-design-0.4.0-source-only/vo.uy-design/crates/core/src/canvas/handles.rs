// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! The handles around a selection, and the resize and rotate maths behind them.

use vds_doc::{Affine, AutoLayout, Document, LayoutDirection, Node, NodeId, NodeKind, Rect, Sizing, TextAutoResize, Vec2};
use vds_engine::edit::Edit;
use vds_engine::util::rect_corners;
use vds_engine::{apply_resize, layout};

use super::{ANGLE_STEP, add, auto_layout, center, dist, in_flow, sub, turn};
use crate::editor::{Editor, node_bounds, refit_text};

/// A side or corner of a layer, named in the layer's own directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

impl Handle {
    pub const ALL: [Handle; 8] = [Handle::N, Handle::NE, Handle::E, Handle::SE, Handle::S, Handle::SW, Handle::W, Handle::NW];
    /// In the order of [`corners`].
    pub const CORNERS: [Handle; 4] = [Handle::NW, Handle::NE, Handle::SE, Handle::SW];

    /// Where it sits on a box of 1 by 1.
    pub fn place(self) -> Vec2 {
        let (x, y) = match self {
            Handle::N => (0.5, 0.),
            Handle::NE => (1., 0.),
            Handle::E => (1., 0.5),
            Handle::SE => (1., 1.),
            Handle::S => (0.5, 1.),
            Handle::SW => (0., 1.),
            Handle::W => (0., 0.5),
            Handle::NW => (0., 0.),
        };
        Vec2::new(x, y)
    }

    /// Where it sits on a box with these corners.
    pub fn on(self, corners: &[Vec2; 4]) -> Vec2 {
        let (at, x, y) = (self.place(), sub(corners[1], corners[0]), sub(corners[3], corners[0]));
        Vec2::new(corners[0].x + x.x * at.x + y.x * at.y, corners[0].y + x.y * at.x + y.y * at.y)
    }

    pub fn moves_x(self) -> bool {
        !matches!(self, Handle::N | Handle::S)
    }

    pub fn moves_y(self) -> bool {
        !matches!(self, Handle::E | Handle::W)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Resize(Handle),
    /// The area just outside a corner.
    Rotate(Handle),
}

/// The corners of a layer in page coordinates: top left, top right, bottom right and bottom left before rotation.
pub fn corners(doc: &Document, id: NodeId) -> [Vec2; 4] {
    let world = doc.world_transform(id);
    rect_corners(&doc.get(id).map(Node::local_bounds).unwrap_or_default()).map(|p| world.apply(p))
}

/// The box to draw handles on: one layer keeps its rotation, several share an upright box.
pub fn selection_corners(editor: &Editor) -> Option<[Vec2; 4]> {
    match editor.selection() {
        [] => None,
        [one] => Some(corners(&editor.doc, *one)),
        many => editor.bounds_of(many).map(|b| rect_corners(&b)),
    }
}

/// The handle at `p`. All lengths are in the unit of `corners`, usually screen
/// pixels. Sides can be grabbed along their whole length, but on a box too
/// small to leave room inside only from outside.
pub fn hit_handle(corners: &[Vec2; 4], p: Vec2, radius: f32, rotate_zone: f32) -> Option<Grab> {
    let (width, height) = (dist(corners[0], corners[1]), dist(corners[0], corners[3]));
    let flat = height < 1e-3 || width < 1e-3;
    let inside = !flat && in_quad(corners, p);
    if flat {
        let ends = if height < 1e-3 { [Handle::W, Handle::E] } else { [Handle::N, Handle::S] };
        if let Some(h) = ends.into_iter().filter(|h| dist(h.on(corners), p) <= radius).min_by(|a, b| dist(a.on(corners), p).total_cmp(&dist(b.on(corners), p)))
        {
            return Some(Grab::Resize(h));
        }
    } else {
        let room = width.min(height) >= 4. * radius;
        let corner = Handle::CORNERS.into_iter().zip(corners).map(|(h, c)| (h, dist(*c, p))).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((h, d)) = corner
            && d <= radius
            && (room || !inside)
        {
            return Some(Grab::Resize(h));
        }
        let sides = [(Handle::N, 0, 1), (Handle::E, 1, 2), (Handle::S, 2, 3), (Handle::W, 3, 0)];
        let side = sides.into_iter().map(|(h, a, b)| (h, segment_distance(p, corners[a], corners[b]))).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((h, d)) = side
            && d <= radius
            && (room || !inside)
        {
            return Some(Grab::Resize(h));
        }
    }
    if inside {
        return None;
    }
    Handle::CORNERS
        .into_iter()
        .zip(corners)
        .map(|(h, c)| (h, dist(*c, p)))
        .filter(|(_, d)| *d <= rotate_zone)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(h, _)| Grab::Rotate(h))
}

pub(super) fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (d, q) = (sub(b, a), sub(p, a));
    let len = d.x * d.x + d.y * d.y;
    let t = if len > 0. { ((q.x * d.x + q.y * d.y) / len).clamp(0., 1.) } else { 0. };
    dist(p, Vec2::new(a.x + d.x * t, a.y + d.y * t))
}

fn in_quad(c: &[Vec2; 4], p: Vec2) -> bool {
    let turns = [0, 1, 2, 3].map(|i| {
        let (e, q) = (sub(c[(i + 1) % 4], c[i]), sub(p, c[i]));
        e.x * q.y - e.y * q.x
    });
    turns.iter().all(|t| *t >= 0.) || turns.iter().all(|t| *t <= 0.)
}

/// The size of a box after its `handle` is dragged to `p`, and how far its top
/// left moves, both in the box's own coordinates. Dragging past the opposite
/// side stops at a length of 1; the box never flips.
pub fn resize_box(size: Vec2, handle: Handle, p: Vec2, keep_ratio: bool, from_center: bool) -> (Vec2, Vec2) {
    let at = handle.place();
    let (x, y) = (handle.moves_x(), handle.moves_y());
    let anchor = |moves: bool, at: f32| if from_center || !moves { 0.5 } else { 1. - at };
    let (ax, ay) = (anchor(x, at.x), anchor(y, at.y));
    let reach = |moves: bool, len: f32, at: f32, anchor: f32, p: f32| {
        if !moves {
            return len;
        }
        let d = if at > 0.5 { p - anchor * len } else { anchor * len - p };
        (if from_center { 2. * d } else { d }).max(1.)
    };
    let mut new = Vec2::new(reach(x, size.x, at.x, ax, p.x), reach(y, size.y, at.y, ay, p.y));
    if keep_ratio && size.x > 1e-3 && size.y > 1e-3 {
        let (sx, sy) = (new.x / size.x, new.y / size.y);
        let wanted = match (x, y) {
            (true, true) => sx.max(sy),
            (true, false) => sx,
            _ => sy,
        };
        let s = wanted.max(1. / size.x).max(1. / size.y);
        new = Vec2::new(size.x * s, size.y * s);
    }
    (new, Vec2::new(ax * (size.x - new.x), ay * (size.y - new.y)))
}

struct Item {
    id: NodeId,
    size: Vec2,
    world: Affine,
    /// From page coordinates to those of the layer's parent.
    to_parent: Affine,
}

impl Item {
    fn of(doc: &Document, id: NodeId) -> Option<Self> {
        let n = doc.get(id)?;
        let to_parent = n.parent.map_or(Affine::IDENTITY, |p| doc.world_transform(p)).invert()?;
        let world = doc.world_transform(id);
        world.invert()?;
        Some(Self { id, size: n.size, world, to_parent })
    }

    fn center(&self) -> Vec2 {
        self.world.apply(Vec2::new(self.size.x / 2., self.size.y / 2.))
    }
}

/// Layers as they were when a handle was grabbed.
pub struct ResizeStart {
    items: Vec<Item>,
    /// The common box of several layers.
    bounds: Rect,
}

impl ResizeStart {
    pub fn of(doc: &Document, ids: &[NodeId]) -> Option<Self> {
        let items: Vec<Item> = ids.iter().filter_map(|id| Item::of(doc, *id)).collect();
        let bounds = items.iter().filter_map(|i| node_bounds(doc, i.id)).reduce(|a, b| a.union(&b))?;
        Some(Self { items, bounds })
    }

    /// The box the handles sit on, see [`corners`].
    pub fn corners(&self) -> [Vec2; 4] {
        match self.items.as_slice() {
            [one] => rect_corners(&Rect::new(0., 0., one.size.x, one.size.y)).map(|p| one.world.apply(p)),
            _ => rect_corners(&self.bounds),
        }
    }

    /// Whether sides of the box run along the page axes.
    pub fn is_upright(&self) -> bool {
        self.items.len() > 1 || self.items.iter().all(|i| super::is_upright(&i.world))
    }
}

/// Drags `handle` to `p`. One layer changes in its own directions, whatever its
/// rotation. Several layers scale as one box: each keeps its angle, and its
/// sides grow with the box along their own direction.
pub fn resize(doc: &mut Document, ed: &mut Edit, start: &ResizeStart, handle: Handle, p: Vec2, keep_ratio: bool, from_center: bool) {
    if let [one] = start.items.as_slice() {
        resize_one(doc, ed, one, handle, p, keep_ratio, from_center);
        return;
    }
    let from = start.bounds;
    let (size, shift) = resize_box(Vec2::new(from.w, from.h), handle, Vec2::new(p.x - from.x, p.y - from.y), keep_ratio, from_center);
    let (sx, sy) = (size.x / from.w.max(1e-3), size.y / from.h.max(1e-3));
    for i in &start.items {
        let grow = |v: Vec2| (v.x * sx).hypot(v.y * sy) / v.x.hypot(v.y);
        let long = |len: f32, axis: Vec2| if len > 0. { (len * grow(turn(&i.world, axis))).max(1.) } else { len };
        let size = Vec2::new(long(i.size.x, Vec2::new(1., 0.)), long(i.size.y, Vec2::new(0., 1.)));
        let c = i.center();
        let c = Vec2::new(from.x + shift.x + (c.x - from.x) * sx, from.y + shift.y + (c.y - from.y) * sy);
        let half = turn(&i.world, Vec2::new(size.x / 2., size.y / 2.));
        let world = Affine { tx: c.x - half.x, ty: c.y - half.y, ..i.world };
        let transform = i.to_parent * world;
        fix_size(doc, ed, i.id, handle.moves_x() || keep_ratio, handle.moves_y() || keep_ratio);
        apply_resize(doc, ed, i.id, size, transform, false);
    }
    for i in &start.items {
        layout::relayout_up(doc, ed, i.id);
    }
}

fn resize_one(doc: &mut Document, ed: &mut Edit, start: &Item, handle: Handle, p: Vec2, keep_ratio: bool, from_center: bool) {
    let Some(p) = start.world.invert().map(|inv| inv.apply(p)) else { return };
    let line = matches!(doc.get(start.id).map(|n| &n.kind), Some(NodeKind::Line));
    let (mut size, mut shift) = resize_box(start.size, handle, p, keep_ratio && !line, from_center);
    if line {
        size.y = start.size.y;
        shift.y = 0.;
    }
    let (x, y) = (handle.moves_x() || keep_ratio, handle.moves_y() || keep_ratio);
    fix_size(doc, ed, start.id, x, y);
    let follows_content = matches!(doc.get(start.id).map(|n| &n.kind), Some(NodeKind::Text(t)) if matches!(t.auto_resize, TextAutoResize::WidthAndHeight | TextAutoResize::Height));
    apply_resize(doc, ed, start.id, size, start.to_parent * start.world * Affine::translate(shift.x, shift.y), false);
    if follows_content {
        let sizing = if y { TextAutoResize::None } else { TextAutoResize::Height };
        if let Some(NodeKind::Text(t)) = ed.node(doc, start.id).map(|n| &mut n.kind) {
            t.auto_resize = sizing;
        }
        refit_text(doc, ed, start.id);
    }
    layout::relayout_up(doc, ed, start.id);
}

/// A side that is dragged no longer follows the content or the parent.
fn fix_size(doc: &mut Document, ed: &mut Edit, id: NodeId, x: bool, y: bool) {
    let main_cross = |al: &AutoLayout| if al.direction == LayoutDirection::Horizontal { (x, y) } else { (y, x) };
    let parent = doc.get(id).filter(|_| in_flow(doc, id)).and_then(|n| n.parent).and_then(|p| auto_layout(doc, p));
    let Some(n) = ed.node(doc, id) else { return };
    let fix = |sizing: &mut Sizing, on: bool| {
        if on {
            *sizing = Sizing::Fixed;
        }
    };
    if let Some(al) = parent {
        fix(&mut n.layout_child.horizontal, x);
        fix(&mut n.layout_child.vertical, y);
        if main_cross(&al).0 {
            n.layout_child.grow = 0.;
        }
    }
    if let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
        let (main, cross) = main_cross(al);
        fix(&mut al.primary_sizing, main);
        fix(&mut al.counter_sizing, cross);
    }
}

/// Layers as they were when a rotation began.
pub struct RotateStart {
    items: Vec<Item>,
    center: Vec2,
}

impl RotateStart {
    pub fn of(doc: &Document, ids: &[NodeId]) -> Option<Self> {
        let items: Vec<Item> = ids.iter().filter_map(|id| Item::of(doc, *id)).collect();
        let center = match items.as_slice() {
            [one] => one.center(),
            many => center(&many.iter().filter_map(|i| node_bounds(doc, i.id)).reduce(|a, b| a.union(&b))?),
        };
        Some(Self { items, center })
    }

    /// The turn from one pointer position to another in radians, clockwise.
    /// With `step` one layer ends at a multiple of 15 degrees, several turn by one.
    pub fn angle(&self, from: Vec2, to: Vec2, step: bool) -> f32 {
        let of = |p: Vec2| (p.y - self.center.y).atan2(p.x - self.center.x);
        let angle = of(to) - of(from);
        if !step {
            return angle;
        }
        let base = match self.items.as_slice() {
            [one] => one.world.rotation_rad(),
            _ => 0.,
        };
        ((base + angle) / ANGLE_STEP).round() * ANGLE_STEP - base
    }
}

/// Turns the layers by `angle` radians, clockwise, about their common centre.
pub fn rotate_layers(doc: &mut Document, ed: &mut Edit, start: &RotateStart, angle: f32) {
    let c = start.center;
    let turn = Affine::translate(c.x, c.y) * Affine::rotate(angle) * Affine::translate(-c.x, -c.y);
    for i in &start.items {
        let transform = clean(i.to_parent * turn * i.world);
        if let Some(n) = ed.node(doc, i.id) {
            n.transform = transform;
        }
    }
    for i in &start.items {
        layout::relayout_up(doc, ed, i.id);
    }
}

/// Removes the rounding noise that would make a straight layer count as rotated.
fn clean(mut t: Affine) -> Affine {
    for v in [&mut t.a, &mut t.b, &mut t.c, &mut t.d] {
        if (*v - v.round()).abs() < 1e-6 {
            *v = v.round();
        }
    }
    t
}

/// Moves the layers by `d` in page coordinates.
pub(super) fn shift(doc: &mut Document, ed: &mut Edit, ids: &[(NodeId, Affine)], d: Vec2) {
    for (id, to_parent) in ids {
        let d = turn(to_parent, d);
        if let Some(n) = ed.node(doc, *id) {
            let t = add(n.transform.translation(), d);
            (n.transform.tx, n.transform.ty) = (t.x, t.y);
        }
    }
    for (id, _) in ids {
        if !in_flow(doc, *id) {
            layout::relayout_up(doc, ed, *id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    const BOX: [Vec2; 4] = [Vec2::new(0., 0.), Vec2::new(100., 0.), Vec2::new(100., 60.), Vec2::new(0., 60.)];

    #[test]
    fn finds_corners_sides_and_the_rotate_zone() {
        let hit = |x, y| hit_handle(&BOX, v(x, y), 5., 20.);
        assert_eq!(hit(1., 2.), Some(Grab::Resize(Handle::NW)));
        assert_eq!(hit(102., 61.), Some(Grab::Resize(Handle::SE)));
        assert_eq!(hit(30., -3.), Some(Grab::Resize(Handle::N)));
        assert_eq!(hit(97., 30.), Some(Grab::Resize(Handle::E)));
        assert_eq!(hit(50., 30.), None);
        assert_eq!(hit(110., -10.), Some(Grab::Rotate(Handle::NE)));
        assert_eq!(hit(10., 10.), None);
        assert_eq!(hit(150., 30.), None);
    }

    #[test]
    fn small_boxes_can_be_grabbed_inside_to_move() {
        let small = [v(0., 0.), v(8., 0.), v(8., 8.), v(0., 8.)];
        assert_eq!(hit_handle(&small, v(2., 2.), 5., 20.), None);
        assert_eq!(hit_handle(&small, v(10., 10.), 5., 20.), Some(Grab::Resize(Handle::SE)));
        assert_eq!(hit_handle(&small, v(12., 4.), 5., 20.), Some(Grab::Resize(Handle::E)));
    }

    #[test]
    fn a_line_has_handles_at_its_ends() {
        let line = [v(0., 0.), v(50., 0.), v(50., 0.), v(0., 0.)];
        assert_eq!(hit_handle(&line, v(1., 1.), 5., 20.), Some(Grab::Resize(Handle::W)));
        assert_eq!(hit_handle(&line, v(49., 1.), 5., 20.), Some(Grab::Resize(Handle::E)));
        assert_eq!(hit_handle(&line, v(25., 0.), 5., 20.), None);
        assert!(matches!(hit_handle(&line, v(60., 5.), 5., 20.), Some(Grab::Rotate(_))));
    }

    #[test]
    fn the_opposite_side_stays_and_a_box_never_flips() {
        let size = v(100., 50.);
        assert_eq!(resize_box(size, Handle::SE, v(120., 80.), false, false), (v(120., 80.), v(0., 0.)));
        assert_eq!(resize_box(size, Handle::NW, v(20., 10.), false, false), (v(80., 40.), v(20., 10.)));
        assert_eq!(resize_box(size, Handle::W, v(500., 0.), false, false), (v(1., 50.), v(99., 0.)));
        assert_eq!(resize_box(size, Handle::E, v(-500., 0.), false, false), (v(1., 50.), v(0., 0.)));
        assert_eq!(resize_box(v(100., 0.5), Handle::E, v(120., 0.), false, false), (v(120., 0.5), v(0., 0.)));
    }

    #[test]
    fn ratio_and_centre_combine() {
        let size = v(100., 50.);
        assert_eq!(resize_box(size, Handle::SE, v(200., 60.), true, false), (v(200., 100.), v(0., 0.)));
        assert_eq!(resize_box(size, Handle::E, v(200., 0.), true, false), (v(200., 100.), v(0., -25.)));
        assert_eq!(resize_box(size, Handle::E, v(110., 0.), false, true), (v(120., 50.), v(-10., 0.)));
        assert_eq!(resize_box(size, Handle::SE, v(-900., -900.), true, false).0, v(2., 1.));
        let (grown, shift) = resize_box(size, Handle::NW, v(-10., -5.), true, true);
        near(grown, v(120., 60.));
        near(shift, v(-10., -5.));
    }

    #[test]
    fn upright_and_quarter_turned_layers_scale_with_the_group_box() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let a = put_rect(&mut e, page, rect(0., 0., 40., 40.));
        let b = put_rect(&mut e, page, rect(100., 0., 20., 60.));
        let turned = Affine::translate(160., 40.) * Affine::rotate(std::f32::consts::FRAC_PI_2);
        e.doc.get_mut(b).unwrap().transform = turned;
        near_rect(e.bounds(b).unwrap(), rect(100., 40., 60., 20.));
        let start = ResizeStart::of(&e.doc, &[a, b]).unwrap();
        let mut ed = Edit::new();
        resize(&mut e.doc, &mut ed, &start, Handle::SE, v(320., 180.), false, false);
        near_rect(e.bounds(a).unwrap(), rect(0., 0., 80., 120.));
        near_rect(e.bounds(b).unwrap(), rect(200., 120., 120., 60.));
        near(e.node(b).unwrap().size, v(60., 120.));
        ed.revert(&mut e.doc);
        near_rect(e.bounds(a).unwrap(), rect(0., 0., 40., 40.));
    }

    #[test]
    fn a_full_turn_leaves_no_noise() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let a = put_rect(&mut e, page, rect(10., 10., 40., 20.));
        let start = RotateStart::of(&e.doc, &[a]).unwrap();
        let mut ed = Edit::new();
        rotate_layers(&mut e.doc, &mut ed, &start, std::f32::consts::PI);
        let t = e.node(a).unwrap().transform;
        assert_eq!((t.a, t.b, t.c, t.d), (-1., 0., 0., -1.));
        near_rect(e.bounds(a).unwrap(), rect(10., 10., 40., 20.));
    }

    #[test]
    fn stepping_ends_one_layer_on_a_multiple() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let a = put_rect(&mut e, page, rect(-20., -20., 40., 40.));
        let r = 7f32.to_radians();
        e.doc.get_mut(a).unwrap().transform = Affine::rotate(r) * Affine::translate(-20., -20.);
        let start = RotateStart::of(&e.doc, &[a]).unwrap();
        let angle = start.angle(v(100., 0.), v(100., 20.), true);
        assert!((angle - (15f32.to_radians() - r)).abs() < 1e-5);
    }
}
