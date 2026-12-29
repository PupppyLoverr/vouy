//! What a pointer does on the canvas: view, hit tests, handles, drags, snapping and drawing.

pub mod crop;
pub mod drag;
pub mod draw;
pub mod handles;
pub mod hit;
pub mod links;
pub mod scale;
pub mod shape_handles;
pub mod snap;
pub mod vector_edit;
pub mod view;

pub use crop::{Crop, CropMarks, CropPart};
pub use drag::{Drag, DragKind};
pub use draw::{Draw, Freehand, Pen, Shape, new_text};
pub use handles::{Grab, Handle};
pub use hit::HitIndex;
pub use links::{Curve, Link, LinkDrag, LinkKind};
pub use scale::ScaleDrag;
pub use shape_handles::{ShapeDrag, ShapeHandle, ShapeMark, hit_shape_handle, shape_marks};
pub use snap::{Axis, Feedback, GuideLine, SpacingBar};
pub use vector_edit::VectorEdit;
pub use view::View;

use vds_doc::{Affine, AutoLayout, Command, Document, LayoutDirection, Node, NodeId, NodeKind, Rect, Vec2, instance_root_of};
use vds_engine::layout;

use crate::editor::{EditError, EditResult, Editor, refit_text};

/// The keys that change how a drag behaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    /// Resizing keeps the proportions, a drawn shape becomes a square.
    pub keep_ratio: bool,
    /// Resizing and drawing grow from the centre.
    pub from_center: bool,
    /// Aligns with other layers, and with whole pixels where no layer is near.
    pub snap: bool,
    /// Rotation and lines go in steps of 15 degrees, a move stays on one axis.
    pub step: bool,
}

const ANGLE_STEP: f32 = std::f32::consts::PI / 12.;

fn sub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x - b.x, a.y - b.y)
}

fn add(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x + b.x, a.y + b.y)
}

fn dist(a: Vec2, b: Vec2) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn center(r: &Rect) -> Vec2 {
    Vec2::new(r.x + r.w / 2., r.y + r.h / 2.)
}

/// The vector `v` under `t`, without the offset of `t`.
fn turn(t: &Affine, v: Vec2) -> Vec2 {
    Vec2::new(t.a * v.x + t.c * v.y, t.b * v.x + t.d * v.y)
}

fn is_upright(t: &Affine) -> bool {
    t.b.abs() < 1e-4 && t.c.abs() < 1e-4
}

/// Containers that layers can be dropped into.
fn holds_layers(kind: &NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::Page { .. } | NodeKind::Frame(_) | NodeKind::Section | NodeKind::BoardSection(_) | NodeKind::Component(_) | NodeKind::ComponentSet(_)
    )
}

fn auto_layout(doc: &Document, id: NodeId) -> Option<AutoLayout> {
    doc.get(id)?.kind.frame_props()?.auto_layout
}

/// Whether the position of the layer is up to the auto layout frame that holds it.
fn in_flow(doc: &Document, id: NodeId) -> bool {
    doc.get(id).is_some_and(|n| !n.layout_child.absolute && n.parent.is_some_and(|p| auto_layout(doc, p).is_some()))
}

/// Whether the layer is part of an instance, and not the instance itself.
fn inside_instance(doc: &Document, id: NodeId) -> bool {
    doc.get(id)
        .and_then(|n| n.parent)
        .is_some_and(|p| instance_root_of(doc, p).is_some() || matches!(doc.get(p).map(|n| &n.kind), Some(NodeKind::Instance { .. })))
}

/// The nearest frame or page around a layer, past groups.
fn frame_around(doc: &Document, id: NodeId) -> Option<NodeId> {
    let mut cur = doc.get(id)?.parent?;
    while !holds_layers(&doc.get(cur)?.kind) {
        cur = doc.get(cur)?.parent?;
    }
    Some(cur)
}

/// The deepest shown and unlocked frame under `p`, or the page. Nothing in `skip` counts.
pub fn frame_at(doc: &Document, page: NodeId, p: Vec2, skip: &[NodeId]) -> NodeId {
    fn find(doc: &Document, parent: NodeId, world: Affine, p: Vec2, skip: &[NodeId]) -> Option<NodeId> {
        for id in doc.paint_order(doc.get(parent)?).iter().rev() {
            let Some(n) = doc.get(*id) else { continue };
            let group = matches!(n.kind, NodeKind::Group);
            if !n.visible || n.locked || skip.contains(id) || !(group || holds_layers(&n.kind)) {
                continue;
            }
            let world = world * n.transform;
            if group {
                if let Some(found) = find(doc, *id, world, p, skip) {
                    return Some(found);
                }
            } else if world.invert().is_some_and(|inv| n.local_bounds().contains(inv.apply(p))) {
                // Only variants belong straight in a component set.
                let own = (!matches!(n.kind, NodeKind::ComponentSet(_))).then_some(*id);
                return find(doc, *id, world, p, skip).or(own);
            }
        }
        None
    }
    find(doc, page, Affine::IDENTITY, p, skip).unwrap_or(page)
}

/// Where layers dropped at a point go in an auto layout frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slot {
    /// The layer that will follow them; `None` puts them last.
    before: Option<NodeId>,
    /// The line to show there, in page coordinates.
    line: [Vec2; 2],
}

struct Item {
    id: NodeId,
    from: f32,
    to: f32,
    cross_to: f32,
}

fn slot_at(doc: &Document, frame: NodeId, dragged: &[NodeId], p: Vec2) -> Option<Slot> {
    let al = auto_layout(doc, frame)?;
    let n = doc.get(frame)?;
    let world = doc.world_transform(frame);
    let p = world.invert()?.apply(p);
    let across = al.direction == LayoutDirection::Horizontal;
    let (main, cross) = if across { (p.x, p.y) } else { (p.y, p.x) };

    let mut rows: Vec<Vec<Item>> = Vec::new();
    for id in n.children.iter().filter(|id| !dragged.contains(id)) {
        let Some(child) = doc.get(*id).filter(|c| c.visible && !c.layout_child.absolute) else { continue };
        let b = vds_engine::util::aabb_of(&vds_engine::util::rect_corners(&child.local_bounds()).map(|q| child.transform.apply(q)));
        let item = if across {
            Item { id: *id, from: b.x, to: b.x + b.w, cross_to: b.y + b.h }
        } else {
            Item { id: *id, from: b.y, to: b.y + b.h, cross_to: b.x + b.w }
        };
        match rows.last_mut() {
            Some(row) if !al.wrap || row.last().is_none_or(|last| item.from >= last.from) => row.push(item),
            _ => rows.push(vec![item]),
        }
    }

    let [top, right, bottom, left] = al.padding;
    let (mut lo, mut hi) = if across { (top, n.size.y - bottom) } else { (left, n.size.x - right) };
    let ends: Vec<f32> = rows.iter().map(|row| row.iter().fold(f32::MIN, |end, i| end.max(i.cross_to))).collect();
    let at_row = ends.iter().position(|end| cross < end + al.counter_spacing.max(0.) / 2.).unwrap_or(rows.len().saturating_sub(1));
    if rows.len() > 1 {
        lo = if at_row > 0 { ends[at_row - 1] + al.counter_spacing } else { lo };
        hi = ends[at_row];
    }
    let gap = al.item_spacing.max(0.) / 2.;
    let (before, at) = match rows.get(at_row) {
        None => (None, if across { left } else { top }),
        Some(row) => {
            let k = row.iter().filter(|i| (i.from + i.to) / 2. < main).count();
            let next = row.get(k).or_else(|| rows.get(at_row + 1).and_then(|r| r.first())).map(|i| i.id);
            let at = match (k.checked_sub(1).and_then(|i| row.get(i)), row.get(k)) {
                (Some(a), Some(b)) => (a.to + b.from) / 2.,
                (None, Some(b)) => b.from - gap,
                (Some(a), None) => a.to + gap,
                (None, None) => 0.,
            };
            (next, at)
        }
    };
    let line = if across { [Vec2::new(at, lo), Vec2::new(at, hi)] } else { [Vec2::new(lo, at), Vec2::new(hi, at)] };
    Some(Slot { before, line: line.map(|q| world.apply(q)) })
}

fn free_name(doc: &Document, base: &str) -> String {
    let used: std::collections::HashSet<&str> = doc.nodes.values().map(|n| n.name.as_str()).filter(|n| n.starts_with(base)).collect();
    (1..).map(|i| format!("{base} {i}")).find(|name| !used.contains(name.as_str())).unwrap_or_else(|| base.to_owned())
}

/// Adds a finished layer as one undo step and selects it.
pub(crate) fn insert_layer(editor: &mut Editor, node: Node, parent: NodeId, index: usize) -> EditResult<NodeId> {
    let id = node.id;
    if inside_instance(&editor.doc, parent) || matches!(editor.node(parent)?.kind, NodeKind::Instance { .. }) {
        return Err(EditError::invalid("Layers cannot be added to an instance. Detach it first."));
    }
    editor.transact(|doc, tx| {
        tx.cmd(doc, Command::Insert { parent, index, nodes: vec![node] })?;
        refit_text(doc, &mut tx.ed, id);
        layout::relayout_around(doc, &mut tx.ed, id);
        Ok(())
    })?;
    editor.select([id]);
    Ok(id)
}

/// The place for a new layer at the page point `p`: on top, or between the children of an auto layout frame.
fn index_for(doc: &Document, parent: NodeId, p: Vec2) -> usize {
    let Some(n) = doc.get(parent) else { return 0 };
    slot_at(doc, parent, &[], p).and_then(|s| s.before).and_then(|b| n.children.iter().position(|c| *c == b)).unwrap_or(n.children.len())
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use vds_doc::FrameProps;

    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(x, y, w, h)
    }

    pub fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    pub fn put(e: &mut Editor, parent: NodeId, make: impl FnOnce(NodeId) -> Node) -> NodeId {
        let id = e.doc.alloc_id();
        let node = make(id);
        e.doc.insert(parent, node).unwrap()
    }

    pub fn put_rect(e: &mut Editor, parent: NodeId, r: Rect) -> NodeId {
        put(e, parent, |id| Node::rectangle(id, r))
    }

    pub fn put_frame(e: &mut Editor, parent: NodeId, r: Rect) -> NodeId {
        put(e, parent, |id| Node::frame(id, r))
    }

    /// A group around rectangles, its box fitted to them.
    pub fn put_group(e: &mut Editor, parent: NodeId, rects: &[Rect]) -> (NodeId, Vec<NodeId>) {
        let group = put(e, parent, |id| Node::new(id, NodeKind::Group));
        let kids = rects.iter().map(|r| put_rect(e, group, *r)).collect();
        settle(e, group);
        (group, kids)
    }

    /// A horizontal auto layout frame with a gap of 10 and a padding of 10 that hugs squares of 40.
    pub fn put_row(e: &mut Editor, parent: NodeId, x: f32, y: f32, count: usize) -> (NodeId, Vec<NodeId>) {
        let al = AutoLayout {
            item_spacing: 10.,
            padding: [10.; 4],
            primary_sizing: vds_doc::Sizing::Hug,
            counter_sizing: vds_doc::Sizing::Hug,
            ..Default::default()
        };
        let frame = put(e, parent, |id| {
            let mut n = Node::frame(id, rect(x, y, 10., 10.));
            n.kind = NodeKind::Frame(FrameProps { auto_layout: Some(al), ..Default::default() });
            n
        });
        let kids = (0..count).map(|_| put_rect(e, frame, rect(0., 0., 40., 40.))).collect();
        settle(e, frame);
        (frame, kids)
    }

    pub fn settle(e: &mut Editor, id: NodeId) {
        let mut ed = vds_engine::edit::Edit::new();
        layout::relayout_around(&mut e.doc, &mut ed, id);
    }

    pub fn near(a: Vec2, b: Vec2) {
        assert!(dist(a, b) < 0.01, "{a:?} is not {b:?}");
    }

    pub fn near_rect(a: Rect, b: Rect) {
        near(v(a.x, a.y), v(b.x, b.y));
        near(v(a.w, a.h), v(b.w, b.h));
    }

    /// The document as text, without the id counter that never goes back.
    pub fn text_of(e: &Editor) -> String {
        let mut value: serde_json::Value = serde_json::from_str(&e.doc.to_json().unwrap()).unwrap();
        value.as_object_mut().unwrap().remove("next_id");
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    #[test]
    fn finds_the_deepest_open_frame() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let outer = put_frame(&mut e, page, rect(0., 0., 200., 200.));
        let inner = put_frame(&mut e, outer, rect(50., 50., 100., 100.));
        assert_eq!(frame_at(&e.doc, page, v(60., 60.), &[]), inner);
        assert_eq!(frame_at(&e.doc, page, v(60., 60.), &[inner]), outer);
        assert_eq!(frame_at(&e.doc, page, v(10., 10.), &[]), outer);
        assert_eq!(frame_at(&e.doc, page, v(300., 10.), &[]), page);
        e.doc.get_mut(outer).unwrap().locked = true;
        assert_eq!(frame_at(&e.doc, page, v(60., 60.), &[]), page);
    }

    #[test]
    fn slots_follow_rows_of_a_wrapping_frame() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (frame, kids) = put_row(&mut e, page, 100., 100., 4);
        {
            let n = e.doc.get_mut(frame).unwrap();
            n.size.x = 120.;
            let al = n.kind.frame_props_mut().unwrap().auto_layout.as_mut().unwrap();
            al.wrap = true;
            al.counter_spacing = 10.;
            al.primary_sizing = vds_doc::Sizing::Fixed;
        }
        settle(&mut e, frame);
        assert_eq!(e.bounds(kids[2]).unwrap().y, 160.);
        let slot = |p| slot_at(&e.doc, frame, &[], p).unwrap();
        assert_eq!(slot(v(112., 120.)).before, Some(kids[0]));
        assert_eq!(slot(v(215., 120.)).before, Some(kids[2]));
        assert_eq!(slot(v(112., 180.)).before, Some(kids[2]));
        assert_eq!(slot(v(155., 180.)).before, Some(kids[3]));
        assert_eq!(slot(v(215., 180.)).before, None);
        assert_eq!(slot(v(155., 180.)).line, [v(155., 160.), v(155., 200.)]);
    }

    #[test]
    fn an_empty_auto_layout_frame_takes_anything_last() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (frame, _) = put_row(&mut e, page, 0., 0., 0);
        assert_eq!(slot_at(&e.doc, frame, &[], v(5., 5.)).unwrap().before, None);
        assert_eq!(index_for(&e.doc, frame, v(5., 5.)), 0);
        assert_eq!(slot_at(&e.doc, page, &[], v(5., 5.)), None);
    }
}
