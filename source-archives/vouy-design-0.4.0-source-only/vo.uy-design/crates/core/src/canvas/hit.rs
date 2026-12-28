// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Which layer is under the pointer or inside a marquee.

use std::collections::HashSet;

use vds_doc::vector::flatten_path;
use vds_doc::{Affine, Document, FillRule, Node, NodeId, NodeKind, PathCmd, Rect, StrokeAlign, Vec2, connector_route};
use vds_engine::util::{aabb_of, rect_corners};
use vds_render::vectorops::{has_end_marks, mark_reach, marked_lines, node_paths};
use vouy_design_kernel::{Box2, SpatialIndex};

use super::handles::segment_distance;
use crate::editor::Editor;

struct Entry {
    id: NodeId,
    parent: Option<usize>,
    world: Affine,
    role: Role,
    /// From page coordinates into a frame that clips, with the size of that frame.
    clip: Option<(Affine, Vec2)>,
    /// The last mask below it in the same parent, in `HitIndex::masks`.
    mask: Option<usize>,
}

/// A shown mask, which hides what is outside of it in the layers above it.
struct Mask {
    id: NodeId,
    world: Affine,
    /// The mask before it in the same parent, which counts as well.
    below: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// Clicks reach the layers inside.
    Frame,
    /// Like a frame, and what is directly inside counts as top level.
    Section,
    /// Selected as one until it holds the selection.
    Whole,
    /// Like `Whole`, but drawn by itself and not by the layers inside.
    Merged,
    Leaf,
}

fn role(kind: &NodeKind) -> Role {
    match kind {
        NodeKind::Frame(_) | NodeKind::Component(_) | NodeKind::ComponentSet(_) => Role::Frame,
        NodeKind::Page { .. } | NodeKind::Section | NodeKind::BoardSection(_) => Role::Section,
        NodeKind::Group | NodeKind::Instance { .. } => Role::Whole,
        NodeKind::BooleanOp(_) | NodeKind::Table(_) => Role::Merged,
        _ => Role::Leaf,
    }
}

/// The shown and unlocked layers of one page, indexed by place. Build it again when [`HitIndex::is_current`] says so.
pub struct HitIndex {
    rev: u64,
    page: NodeId,
    /// Back to front, each layer before the ones inside it.
    entries: Vec<Entry>,
    masks: Vec<Mask>,
    /// The entry behind each box of `index`.
    boxed: Vec<usize>,
    index: SpatialIndex,
}

impl HitIndex {
    pub fn build(editor: &Editor) -> Self {
        let doc = &editor.doc;
        let mut entries: Vec<Entry> = Vec::new();
        let (mut boxed, mut boxes) = (Vec::new(), Vec::new());
        let mut masks: Vec<Mask> = Vec::new();
        // Children in the order they are pushed on the stack, from the top down, each with its mask.
        let mut layers = |children: &[NodeId], outer: Affine, holder: Option<usize>| {
            let mut mask = None;
            let mut out = Vec::with_capacity(children.len());
            for id in children {
                out.push((*id, holder, outer, mask));
                // a locked mask still hides
                if let Some(n) = doc.get(*id).filter(|n| n.is_mask && n.visible) {
                    masks.push(Mask { id: *id, world: outer * n.transform, below: mask });
                    mask = Some(masks.len() - 1);
                }
            }
            out.reverse();
            out
        };
        let mut stack = layers(&editor.page_node().children, Affine::IDENTITY, None);
        while let Some((id, parent, outer, mask)) = stack.pop() {
            let Some(n) = doc.get(id).filter(|n| n.visible && !n.locked) else { continue };
            let world = outer * n.transform;
            let at = entries.len();
            let clips = n.kind.frame_props().is_some_and(|f| f.clips_content);
            entries.push(Entry { id, parent, world, role: role(&n.kind), clip: world.invert().filter(|_| clips).map(|inv| (inv, n.size)), mask });
            stack.extend(layers(&doc.paint_order(n), world, Some(at)));
            let b = reach(n, &world);
            if b.is_finite() && !matches!(n.kind, NodeKind::Group) {
                boxed.push(at);
                boxes.push(b);
            }
        }
        let index = SpatialIndex::build(&boxes).unwrap_or_default();
        Self { rev: editor.rev(), page: editor.page(), entries, masks, boxed, index }
    }

    pub fn is_current(&self, editor: &Editor) -> bool {
        self.rev == editor.rev() && self.page == editor.page()
    }

    /// The topmost layer at the page point `p`, give or take `tol` page units.
    /// Groups and instances answer for what is inside them, unless `deep` is
    /// set or they hold the selection.
    pub fn hit(&self, editor: &Editor, p: Vec2, tol: f32, deep: bool) -> Option<NodeId> {
        self.find(editor, p, tol, deep, &opened(editor))
    }

    /// Like [`HitIndex::hit`] with `container` opened, for a double click on it.
    pub fn hit_inside(&self, editor: &Editor, container: NodeId, p: Vec2, tol: f32) -> Option<NodeId> {
        let mut open = opened(editor);
        open.insert(container);
        open.extend(std::iter::successors(editor.doc.get(container).and_then(|n| n.parent), |p| editor.doc.get(*p).and_then(|n| n.parent)));
        self.find(editor, p, tol, false, &open)
    }

    fn find(&self, editor: &Editor, p: Vec2, tol: f32, deep: bool, open: &HashSet<NodeId>) -> Option<NodeId> {
        if !(p.x.is_finite() && p.y.is_finite() && tol.is_finite()) {
            return None;
        }
        let tol = tol.max(0.);
        let mut found = self.query(&Rect::new(p.x - tol, p.y - tol, 2. * tol, 2. * tol));
        found.reverse();
        found.into_iter().find_map(|i| {
            let e = &self.entries[i];
            let closed = self.around(i).filter(|a| is_closed(a, deep, open)).last();
            let hidden = self.around(i).any(|a| (a.role == Role::Merged && is_closed(a, deep, open)) || a.clip.is_some_and(|c| !in_clip(c, p)));
            let n = editor.doc.get(e.id).filter(|_| !hidden)?;
            (covers(&editor.doc, n, e, p, tol) && !self.is_masked(&editor.doc, i, p, tol)).then(|| closed.map_or(e.id, |a| a.id))
        })
    }

    /// Every layer at the page point `p`, topmost first, with the groups that
    /// hold them after what is inside.
    pub fn all_at(&self, editor: &Editor, p: Vec2, tol: f32) -> Vec<NodeId> {
        if !(p.x.is_finite() && p.y.is_finite() && tol.is_finite()) {
            return Vec::new();
        }
        let tol = tol.max(0.);
        let mut found: Vec<usize> = Vec::new();
        for i in self.query(&Rect::new(p.x - tol, p.y - tol, 2. * tol, 2. * tol)) {
            let e = &self.entries[i];
            let clipped = self.around(i).any(|a| a.clip.is_some_and(|c| !in_clip(c, p)));
            let Some(n) = editor.doc.get(e.id).filter(|_| !clipped) else { continue };
            if covers(&editor.doc, n, e, p, tol) && !self.is_masked(&editor.doc, i, p, tol) {
                found.push(i);
                let up = std::iter::successors(e.parent, |i| self.entries[*i].parent);
                found.extend(up.filter(|a| matches!(self.entries[*a].role, Role::Whole | Role::Merged)));
            }
        }
        found.sort_unstable();
        found.dedup();
        found.into_iter().rev().map(|i| self.entries[i].id).collect()
    }

    /// Whether a mask of the entry or of something around it hides the point.
    fn is_masked(&self, doc: &Document, i: usize, p: Vec2, tol: f32) -> bool {
        std::iter::once(&self.entries[i]).chain(self.around(i)).any(|e| self.masks_of(e).any(|m| !in_mask(doc, m.id, &m.world, p, tol)))
    }

    fn masks_of(&self, e: &Entry) -> impl Iterator<Item = &Mask> {
        std::iter::successors(e.mask, |i| self.masks[*i].below).map(|i| &self.masks[i])
    }

    /// The layers that `area` touches, back to front. Frames at the top level
    /// count only when `area` holds them entirely; otherwise what is inside them does.
    pub fn marquee(&self, editor: &Editor, area: Rect) -> Vec<NodeId> {
        let area = Rect::new(area.x.min(area.x + area.w), area.y.min(area.y + area.h), area.w.abs(), area.h.abs());
        let mut picked: Vec<usize> = Vec::new();
        for i in self.query(&area) {
            let Some(target) = self.marquee_target(editor, i, &area) else { continue };
            let clips = self.around(i).filter_map(|a| a.clip.map(|(_, size)| aabb_of(&quad(size, &a.world))));
            let masks = std::iter::once(&self.entries[i]).chain(self.around(i)).flat_map(|e| self.masks_of(e));
            let masks = masks.map(|m| aabb_of(&quad(editor.doc.get(m.id).map(|n| n.size).unwrap_or_default(), &m.world)));
            let clipped = clips.chain(masks).try_fold(area, |r, c| overlap(&r, &c));
            let Some(part) = clipped else { continue };
            if let Some(n) = editor.doc.get(self.entries[i].id)
                && Outline::of(&editor.doc, n, &self.entries[i].world, 0.5).touches(&part)
            {
                picked.push(target);
            }
        }
        picked.sort_unstable();
        picked.dedup();
        picked.into_iter().map(|i| self.entries[i].id).collect()
    }

    fn marquee_target(&self, editor: &Editor, i: usize, area: &Rect) -> Option<usize> {
        let mut chain: Vec<usize> = std::iter::successors(Some(i), |i| self.entries[*i].parent).collect();
        chain.reverse();
        let mut top = true;
        for at in chain {
            let e = &self.entries[at];
            match e.role {
                Role::Merged if at != i => return None,
                Role::Leaf | Role::Whole | Role::Merged => return Some(at),
                Role::Frame if !top => return Some(at),
                Role::Frame | Role::Section => {
                    if quad(editor.doc.get(e.id)?.size, &e.world).iter().all(|p| area.contains(*p)) {
                        return Some(at);
                    }
                    top = e.role == Role::Section;
                }
            }
        }
        None
    }

    /// Entries whose box meets `area`, back to front.
    fn query(&self, area: &Rect) -> Vec<usize> {
        let area = Box2 { x0: area.x, y0: area.y, x1: area.x + area.w, y1: area.y + area.h };
        if !area.is_finite() {
            return Vec::new();
        }
        let mut found: Vec<usize> = self.index.query(area).into_iter().map(|i| self.boxed[i]).collect();
        found.sort_unstable();
        found
    }

    /// What holds an entry, from the inside out.
    fn around(&self, i: usize) -> impl Iterator<Item = &Entry> {
        std::iter::successors(self.entries[i].parent, |i| self.entries[*i].parent).map(|i| &self.entries[i])
    }
}

fn is_closed(e: &Entry, deep: bool, open: &HashSet<NodeId>) -> bool {
    !deep && matches!(e.role, Role::Whole | Role::Merged) && !open.contains(&e.id)
}

/// Everything that holds a selected layer.
fn opened(editor: &Editor) -> HashSet<NodeId> {
    let up = |id: NodeId| editor.doc.get(id).and_then(|n| n.parent);
    editor.selection().iter().flat_map(|id| std::iter::successors(up(*id), |p| up(*p))).collect()
}

fn in_clip((inverse, size): (Affine, Vec2), p: Vec2) -> bool {
    Rect::new(0., 0., size.x, size.y).contains(inverse.apply(p))
}

/// Whether a mask shows what is at `p`.
fn in_mask(doc: &Document, id: NodeId, world: &Affine, p: Vec2, tol: f32) -> bool {
    let Some(n) = doc.get(id) else { return false };
    if matches!(n.kind, NodeKind::Group) {
        return n.children.iter().any(|c| doc.get(*c).is_some_and(|n| n.visible && in_mask(doc, *c, &(*world * n.transform), p, tol)));
    }
    let outline = Outline::of(doc, n, world, tol);
    outline.contains_any(p) || outline.distance(p) <= tol
}

fn quad(size: Vec2, world: &Affine) -> [Vec2; 4] {
    rect_corners(&Rect::new(0., 0., size.x, size.y)).map(|p| world.apply(p))
}

fn overlap(a: &Rect, b: &Rect) -> Option<Rect> {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = ((a.x + a.w).min(b.x + b.w), (a.y + a.h).min(b.y + b.h));
    (x0 <= x1 && y0 <= y1).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

fn scale_of(world: &Affine) -> f32 {
    (world.a * world.d - world.b * world.c).abs().sqrt()
}

/// How far a stroke reaches out of and into the outline, in the layer's units.
fn stroke_reach(n: &Node) -> (f32, f32) {
    if !is_stroked(n) {
        return (0., 0.);
    }
    let w = sides_of(n).map_or(n.stroke.weight, |s| s.into_iter().fold(0., f32::max));
    match n.stroke.align {
        StrokeAlign::Inside => (0., w),
        StrokeAlign::Center => (w / 2., w / 2.),
        StrokeAlign::Outside => (w, 0.),
    }
}

/// The stroke widths of a box whose sides differ: top, right, bottom and left.
fn sides_of(n: &Node) -> Option<[f32; 4]> {
    let is_box = matches!(n.kind, NodeKind::Rectangle | NodeKind::Section | NodeKind::Instance { .. }) || n.kind.frame_props().is_some();
    n.stroke.side_weights.filter(|_| is_box)
}

fn is_stroked(n: &Node) -> bool {
    (n.stroke.weight > 0. || sides_of(n).is_some_and(|s| s.iter().any(|w| *w > 0.))) && n.stroke.paints.iter().any(|p| p.visible)
}

fn is_filled(n: &Node) -> bool {
    n.fills.iter().any(|p| p.visible)
}

/// The page box that holds everything a hit on the layer can be in.
fn reach(n: &Node, world: &Affine) -> Box2 {
    let mut points: Vec<Vec2> = rect_corners(&n.local_bounds()).to_vec();
    if let NodeKind::Vector { paths, .. } = &n.kind {
        for cmd in paths.iter().flat_map(|p| &p.cmds) {
            match *cmd {
                PathCmd::MoveTo(a) | PathCmd::LineTo(a) => points.push(a),
                PathCmd::QuadTo(a, b) => points.extend([a, b]),
                PathCmd::CubicTo(a, b, c) => points.extend([a, b, c]),
                PathCmd::Close => {}
            }
        }
    }
    for p in &mut points {
        *p = world.apply(*p);
    }
    if points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Box2 { x0: f32::NAN, ..Default::default() };
    }
    let b = aabb_of(&points);
    let (out, within) = stroke_reach(n);
    let marks = if is_stroked(n) && has_end_marks(n) { mark_reach(n.stroke.start, n.stroke.weight).max(mark_reach(n.stroke.end, n.stroke.weight)) } else { 0. };
    let m = out.max(within).max(marks) * scale_of(world);
    Box2 { x0: b.x - m, y0: b.y - m, x1: b.x + b.w + m, y1: b.y + b.h + m }
}

fn covers(doc: &Document, n: &Node, e: &Entry, p: Vec2, tol: f32) -> bool {
    let outline = Outline::of(doc, n, &e.world, tol);
    // The empty middle of a frame that shows nothing itself belongs to the canvas.
    let see_through = e.role == Role::Frame && e.parent.is_none() && !n.children.is_empty() && !is_filled(n);
    let inside = !see_through && outline.contains(p);
    if inside {
        return true;
    }
    if let Some(sides) = sides_of(n).filter(|_| is_stroked(n)) {
        return on_sides(n, sides, &e.world, p, tol);
    }
    if is_stroked(n) && has_end_marks(n) && on_marks(doc, n, &e.world, p, tol) {
        return true;
    }
    let scale = scale_of(&e.world);
    let (out, within) = stroke_reach(n);
    let reach = match outline.lines.iter().all(|(_, closed)| *closed) {
        // Only a closed outline has an inside for the stroke to keep to.
        false => (out + within) / 2.,
        true if outline.contains_any(p) => within,
        true => out,
    };
    outline.distance(p) <= tol + scale * reach
}

fn on_sides(n: &Node, [top, right, bottom, left]: [f32; 4], world: &Affine, p: Vec2, tol: f32) -> bool {
    let Some(q) = world.invert().map(|i| i.apply(p)) else { return false };
    let tol = tol / scale_of(world).max(1e-6);
    let out = match n.stroke.align {
        StrokeAlign::Inside => 0.,
        StrokeAlign::Center => 0.5,
        StrokeAlign::Outside => 1.,
    };
    let (x0, y0, x1, y1) = (-left * out, -top * out, n.size.x + right * out, n.size.y + bottom * out);
    let bars = [(top, x0, y0, x1, y0 + top), (right, x1 - right, y0, x1, y1), (bottom, x0, y1 - bottom, x1, y1), (left, x0, y0, x0 + left, y1)];
    bars.into_iter().any(|(w, x0, y0, x1, y1)| w > 0. && q.x >= x0 - tol && q.x <= x1 + tol && q.y >= y0 - tol && q.y <= y1 + tol)
}

fn on_marks(doc: &Document, n: &Node, world: &Affine, p: Vec2, tol: f32) -> bool {
    let marks = node_paths(doc, n).and_then(|paths| marked_lines(n, &paths)).map(|m| m.marks).unwrap_or_default();
    let line = |m| flatten_path(m, 0.25).into_iter().map(|(l, _)| l.into_iter().map(|q| world.apply(q)).collect::<Vec<_>>());
    marks.iter().flat_map(line).any(|l| winding(&l, p) != 0 || l.iter().zip(l.iter().cycle().skip(1)).any(|(a, b)| segment_distance(p, *a, *b) <= tol))
}

/// The edge of a layer as polygons in page coordinates.
struct Outline {
    lines: Vec<(Vec<Vec2>, bool)>,
    /// The parts to fill, each path with its rule.
    areas: Vec<(Vec<Vec<Vec2>>, FillRule)>,
    /// Whether the area counts, and not only the edge.
    solid: bool,
}

impl Outline {
    fn of(doc: &Document, n: &Node, world: &Affine, tol: f32) -> Self {
        let place = |points: Vec<Vec2>| -> Vec<Vec2> { points.into_iter().map(|p| world.apply(p)).collect() };
        let flat = (tol / 4.).clamp(0.01, 0.25) / scale_of(world).max(1e-3);
        let paths = match &n.kind {
            NodeKind::Ellipse(_) | NodeKind::Polygon { .. } | NodeKind::Star { .. } | NodeKind::Vector { .. } | NodeKind::BooleanOp(_) => node_paths(doc, n),
            NodeKind::Connector(_) => connector_route(doc, n.id).map(|r| vec![r.translated(Vec2::new(-n.transform.tx, -n.transform.ty)).path()]),
            NodeKind::Line => {
                let line = vec![world.apply(Vec2::ZERO), world.apply(Vec2::new(n.size.x, 0.))];
                return Self { lines: vec![(line, false)], areas: Vec::new(), solid: false };
            }
            _ => None,
        };
        let shape = matches!(role(&n.kind), Role::Leaf | Role::Merged) && !matches!(n.kind, NodeKind::Text(_));
        let solid = !shape || is_filled(n) || !is_stroked(n);
        let Some(paths) = paths.filter(|p| p.iter().any(|p| p.cmds.len() > 1)) else {
            let corners = quad(n.size, world).to_vec();
            return Self { lines: vec![(corners.clone(), true)], areas: vec![(vec![corners], FillRule::NonZero)], solid };
        };
        let filled = match &n.kind {
            NodeKind::Vector { network: Some(net), .. } if net.is_valid() && net.has_stroke_only_segments() => Some(net.fill_paths()),
            _ => None,
        };
        let areas =
            filled.as_ref().unwrap_or(&paths).iter().map(|p| (flatten_path(p, flat).into_iter().map(|(l, _)| place(l)).collect(), p.fill_rule)).collect();
        let lines = paths.iter().flat_map(|p| flatten_path(p, flat)).map(|(l, closed)| (place(l), closed)).collect();
        Self { lines, areas, solid }
    }

    fn edges(&self) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        self.lines.iter().flat_map(|(l, closed)| {
            let last = closed.then(|| Some((*l.last()?, *l.first()?))).flatten();
            l.windows(2).map(|w| (w[0], w[1])).chain(last)
        })
    }

    fn distance(&self, p: Vec2) -> f32 {
        self.edges().map(|(a, b)| segment_distance(p, a, b)).fold(f32::MAX, f32::min)
    }

    fn contains(&self, p: Vec2) -> bool {
        self.solid && self.contains_any(p)
    }

    fn contains_any(&self, p: Vec2) -> bool {
        self.areas.iter().any(|(contours, rule)| {
            let turns: i32 = contours.iter().map(|c| winding(c, p)).sum();
            match rule {
                FillRule::NonZero => turns != 0,
                FillRule::EvenOdd => turns % 2 != 0,
            }
        })
    }

    fn touches(&self, r: &Rect) -> bool {
        self.edges().any(|(a, b)| segment_meets(a, b, r)) || rect_corners(r).iter().any(|p| self.contains(*p))
    }
}

/// How often `line`, closed at its ends, goes around `p`.
fn winding(line: &[Vec2], p: Vec2) -> i32 {
    let ends = line.last().into_iter().chain(line).zip(line);
    ends.map(|(a, b)| {
        let side = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
        match (a.y <= p.y, b.y <= p.y) {
            (true, false) if side > 0. => 1,
            (false, true) if side < 0. => -1,
            _ => 0,
        }
    })
    .sum()
}

fn segment_meets(a: Vec2, b: Vec2, r: &Rect) -> bool {
    let (mut from, mut to) = (0f32, 1f32);
    for (start, d, lo, hi) in [(a.x, b.x - a.x, r.x, r.x + r.w), (a.y, b.y - a.y, r.y, r.y + r.h)] {
        if d == 0. {
            if start < lo || start > hi {
                return false;
            }
            continue;
        }
        let (t0, t1) = ((lo - start) / d, (hi - start) / d);
        from = from.max(t0.min(t1));
        to = to.min(t0.max(t1));
    }
    from <= to
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{Color, Paint, Path, VectorNetwork};

    fn hit(e: &Editor, x: f32, y: f32) -> Option<NodeId> {
        HitIndex::build(e).hit(e, v(x, y), 1., false)
    }

    fn deep(e: &Editor, x: f32, y: f32) -> Option<NodeId> {
        HitIndex::build(e).hit(e, v(x, y), 1., true)
    }

    struct Dice(u64);

    impl Dice {
        fn next(&mut self, below: f32) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * below
        }
    }

    /// Goes through every layer from the top without an index and with plain formulas for the shapes.
    /// The second value is false when the point is too close to an edge to tell.
    fn scan(doc: &Document, parent: NodeId, p: Vec2, deep: bool, open: &[NodeId], sure: &mut bool) -> Option<NodeId> {
        for id in doc.get(parent)?.children.iter().rev() {
            let n = doc.get(*id)?;
            if !n.visible || n.locked {
                continue;
            }
            let q = doc.world_transform(*id).invert()?.apply(p);
            let group = matches!(n.kind, NodeKind::Group);
            let (w, h) = if group { (1., 1.) } else { (n.size.x, n.size.y) };
            let (x, y) = (q.x / w * 2. - 1., q.y / h * 2. - 1.);
            let d = if matches!(n.kind, NodeKind::Ellipse(_)) { x.hypot(y) } else { x.abs().max(y.abs()) };
            *sure &= group || (d - 1.).abs() * w.max(h) > 0.2;
            let inside = d <= 1.;
            let clips = n.kind.frame_props().is_some_and(|f| f.clips_content);
            if n.kind.is_container()
                && (inside || !clips)
                && let Some(found) = scan(doc, *id, p, deep, open, sure)
            {
                return Some(if group && !deep && !open.contains(id) { *id } else { found });
            }
            if inside && !group {
                return Some(*id);
            }
        }
        None
    }

    #[test]
    fn agrees_with_a_scan_of_every_layer() {
        let mut dice = Dice(7);
        let mut checked = 0;
        for round in 0..12 {
            let mut e = Editor::blank("t");
            let page = e.page();
            let mut holders = vec![page];
            let mut all = Vec::new();
            for i in 0..120 {
                let parent = holders[dice.next(holders.len() as f32) as usize];
                let r = rect(dice.next(300.), dice.next(300.), 20. + dice.next(120.), 20. + dice.next(120.));
                let id = put(&mut e, parent, |id| match i % 5 {
                    0 => Node::frame(id, r),
                    1 => Node::new(id, NodeKind::Group),
                    2 => Node::ellipse(id, r),
                    _ => Node::rectangle(id, r),
                });
                let n = e.doc.get_mut(id).unwrap();
                n.transform = n.transform * Affine::rotate(dice.next(6.));
                n.visible = i % 17 != 3;
                n.locked = i % 19 == 5;
                if let Some(f) = n.kind.frame_props_mut() {
                    f.clips_content = i % 2 == 0;
                }
                if n.kind.is_container() {
                    holders.push(id);
                }
                all.push(id);
            }
            e.select([all[round * 9 + 2]]);
            let open: Vec<NodeId> = opened(&e).into_iter().collect();
            let index = HitIndex::build(&e);
            for _ in 0..300 {
                let p = v(dice.next(500.) - 50., dice.next(500.) - 50.);
                for deep in [false, true] {
                    let mut sure = true;
                    let want = scan(&e.doc, page, p, deep, &open, &mut sure);
                    if sure {
                        assert_eq!(index.hit(&e, p, 0., deep), want, "round {round} at {p:?} deep {deep}");
                        checked += usize::from(want.is_some());
                    }
                }
            }
        }
        assert!(checked > 1000, "{checked}");
    }

    #[test]
    fn groups_answer_for_their_layers_until_opened() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (group, kids) = put_group(&mut e, page, &[rect(0., 0., 40., 40.), rect(100., 0., 40., 40.)]);
        assert_eq!(hit(&e, 10., 10.), Some(group));
        assert_eq!(hit(&e, 70., 10.), None);
        assert_eq!(deep(&e, 10., 10.), Some(kids[0]));
        assert_eq!(HitIndex::build(&e).hit_inside(&e, group, v(10., 10.), 1.), Some(kids[0]));
        e.select([kids[1]]);
        assert_eq!(hit(&e, 10., 10.), Some(kids[0]));
        e.select([group]);
        assert_eq!(hit(&e, 10., 10.), Some(group));
    }

    #[test]
    fn opening_an_outer_group_shows_the_inner_one() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (outer, _) = put_group(&mut e, page, &[rect(0., 0., 10., 10.)]);
        let (inner, kids) = put_group(&mut e, outer, &[rect(50., 50., 40., 40.)]);
        settle(&mut e, inner);
        let index = HitIndex::build(&e);
        assert_eq!(index.hit(&e, v(60., 60.), 1., false), Some(outer));
        assert_eq!(index.hit_inside(&e, outer, v(60., 60.), 1.), Some(inner));
        assert_eq!(index.hit_inside(&e, inner, v(60., 60.), 1.), Some(kids[0]));
    }

    #[test]
    fn shapes_are_hit_by_their_outline() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let star = put(&mut e, page, |id| {
            let mut n = Node::rectangle(id, rect(0., 0., 100., 100.));
            n.kind = NodeKind::Star { count: 5, inner_ratio: 0.4 };
            n
        });
        assert_eq!(hit(&e, 50., 50.), Some(star));
        assert_eq!(hit(&e, 5., 5.), None);
        let oval = put(&mut e, page, |id| Node::ellipse(id, rect(200., 0., 100., 50.)));
        assert_eq!(hit(&e, 250., 2.), Some(oval));
        assert_eq!(hit(&e, 204., 4.), None);
        let line = put(&mut e, page, |id| {
            let mut n = Node::new(id, NodeKind::Line);
            n.transform = Affine::translate(0., 200.) * Affine::rotate(std::f32::consts::FRAC_PI_4);
            n.size = v(100., 0.);
            n.stroke.weight = 4.;
            n.stroke.paints = vec![Paint::solid(Color::BLACK)];
            n
        });
        assert_eq!(hit(&e, 30., 230.), Some(line));
        assert_eq!(hit(&e, 32., 229.), Some(line));
        assert_eq!(hit(&e, 40., 230.), None);
    }

    fn triangle(id: NodeId, stroke: f32) -> Node {
        let cmds = vec![PathCmd::MoveTo(v(0., 0.)), PathCmd::LineTo(v(100., 0.)), PathCmd::LineTo(v(0., 100.)), PathCmd::Close];
        let net = VectorNetwork::from_paths(&[Path { cmds, fill_rule: FillRule::NonZero }]);
        let mut n = Node::new(id, NodeKind::Vector { paths: net.to_paths(), network: Some(net) });
        n.size = v(100., 100.);
        n.stroke.weight = stroke;
        n.stroke.align = StrokeAlign::Center;
        n.stroke.paints = vec![Paint::solid(Color::BLACK)];
        n
    }

    #[test]
    fn an_unfilled_vector_is_hit_on_its_stroke_only() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put(&mut e, page, |id| triangle(id, 6.));
        assert_eq!(hit(&e, 20., 20.), None);
        assert_eq!(hit(&e, 20., 3.5), Some(id));
        assert_eq!(hit(&e, 20., -3.5), Some(id));
        assert_eq!(hit(&e, 80., 80.), None);
        e.doc.get_mut(id).unwrap().fills = vec![Paint::solid(Color::WHITE)];
        assert_eq!(hit(&e, 20., 20.), Some(id));
        assert_eq!(hit(&e, 80., 80.), None);
    }

    #[test]
    fn a_merged_shape_answers_only_where_it_is_drawn() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let cut = put(&mut e, page, |id| {
            let mut n = Node::new(id, NodeKind::BooleanOp(vds_doc::BooleanOp::Subtract));
            n.size = v(100., 100.);
            n.fills = vec![Paint::solid(Color::BLACK)];
            n
        });
        put_rect(&mut e, cut, rect(0., 0., 100., 100.));
        let hole = put_rect(&mut e, cut, rect(50., 0., 50., 100.));
        assert_eq!(hit(&e, 20., 50.), Some(cut));
        assert_eq!(hit(&e, 80., 50.), None);
        assert_eq!(deep(&e, 80., 50.), Some(hole));
        assert_eq!(HitIndex::build(&e).marquee(&e, rect(10., 10., 5., 5.)), [cut]);
        assert!(HitIndex::build(&e).marquee(&e, rect(70., 10., 5., 5.)).is_empty());
    }

    #[test]
    fn frames_clip_and_show_through_when_empty() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(0., 0., 100., 100.));
        let id = put_rect(&mut e, frame, rect(80., 80., 50., 50.));
        assert_eq!(hit(&e, 120., 120.), Some(id));
        assert_eq!(hit(&e, 10., 10.), Some(frame));
        let n = e.doc.get_mut(frame).unwrap();
        n.kind.frame_props_mut().unwrap().clips_content = true;
        n.fills.clear();
        assert_eq!(hit(&e, 120., 120.), None);
        assert_eq!(hit(&e, 90., 90.), Some(id));
        assert_eq!(hit(&e, 10., 10.), None);
        assert_eq!(hit(&e, 0.5, 50.), Some(frame));
        assert!(HitIndex::build(&e).marquee(&e, rect(110., 110., 10., 10.)).is_empty());
    }

    #[test]
    fn a_marquee_takes_whole_frames_or_what_is_inside() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(0., 0., 200., 200.));
        let a = put_rect(&mut e, frame, rect(10., 10., 20., 20.));
        let nested = put_frame(&mut e, frame, rect(50., 50., 100., 100.));
        put_rect(&mut e, nested, rect(10., 10., 20., 20.));
        let (group, _) = put_group(&mut e, page, &[rect(300., 0., 20., 20.), rect(400., 0., 20., 20.)]);
        let oval = put(&mut e, page, |id| Node::ellipse(id, rect(500., 0., 100., 100.)));
        let index = HitIndex::build(&e);
        assert_eq!(index.marquee(&e, rect(-5., -5., 210., 210.)), [frame]);
        assert_eq!(index.marquee(&e, rect(20., 20., 50., 50.)), [a, nested]);
        assert_eq!(index.marquee(&e, rect(70., 70., -50., -50.)), [a, nested]);
        assert!(index.marquee(&e, rect(160., 10., 10., 10.)).is_empty());
        assert_eq!(index.marquee(&e, rect(310., 5., 5., 5.)), [group]);
        assert!(index.marquee(&e, rect(350., 0., 10., 10.)).is_empty());
        assert!(index.marquee(&e, rect(500., 0., 5., 5.)).is_empty());
        assert_eq!(index.marquee(&e, rect(545., 45., 5., 5.)), [oval]);
    }

    #[test]
    fn knows_when_it_is_out_of_date() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put_rect(&mut e, page, rect(0., 0., 10., 10.));
        let index = HitIndex::build(&e);
        assert!(index.is_current(&e));
        e.edit_nodes(&[id], |n| n.transform.tx = 50.).unwrap();
        assert!(!index.is_current(&e));
        e.doc.get_mut(id).unwrap().transform.tx = f32::NAN;
        assert_eq!(hit(&e, 0., 0.), None);
        assert_eq!(HitIndex::build(&e).hit(&e, v(f32::NAN, 0.), 1., false), None);
    }

    #[test]
    fn masks_hide_what_is_outside_of_them() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let back = put_rect(&mut e, page, rect(0., 0., 200., 200.));
        let (group, ids) = put_group(&mut e, page, &[rect(20., 20., 60., 60.), rect(0., 0., 100., 100.)]);
        let [mask, shown] = ids[..] else { panic!() };
        e.doc.get_mut(mask).unwrap().is_mask = true;
        assert_eq!((hit(&e, 50., 50.), hit(&e, 10., 10.)), (Some(group), Some(back)));
        assert_eq!((deep(&e, 50., 50.), deep(&e, 90., 50.)), (Some(shown), Some(back)));
        let index = HitIndex::build(&e);
        assert_eq!(index.all_at(&e, v(50., 50.), 1.), [shown, mask, group, back]);
        assert_eq!(index.all_at(&e, v(10., 10.), 1.), [back]);
        assert_eq!(index.marquee(&e, rect(82., 82., 10., 10.)), [back]);
        assert_eq!(index.marquee(&e, rect(70., 70., 30., 30.)), [back, group]);
        // still a mask when it is locked, and not any more when it is hidden
        e.doc.get_mut(mask).unwrap().locked = true;
        assert_eq!(hit(&e, 10., 10.), Some(back));
        e.doc.get_mut(mask).unwrap().visible = false;
        assert_eq!(hit(&e, 10., 10.), Some(group));
        // the shape counts, not its box, and two masks count together
        let n = e.doc.get_mut(mask).unwrap();
        (n.visible, n.locked, n.kind) = (true, false, NodeKind::Ellipse(Default::default()));
        assert_eq!((hit(&e, 23., 23.), hit(&e, 50., 50.)), (Some(back), Some(group)));
        e.doc.get_mut(shown).unwrap().is_mask = true;
        let third = put_rect(&mut e, group, rect(0., 0., 300., 300.));
        assert_eq!((deep(&e, 50., 50.), deep(&e, 23., 23.), deep(&e, 150., 150.)), (Some(third), Some(back), Some(back)));
    }

    #[test]
    fn sides_and_end_marks_are_hit() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put_rect(&mut e, page, rect(20., 20., 100., 100.));
        let n = e.doc.get_mut(id).unwrap();
        n.fills.clear();
        n.stroke.paints = vec![Paint::solid(Color::BLACK)];
        (n.stroke.weight, n.stroke.side_weights, n.stroke.align) = (0., Some([0., 0., 20., 0.]), StrokeAlign::Outside);
        assert_eq!((hit(&e, 70., 138.), hit(&e, 70., 20.), hit(&e, 70., 70.)), (Some(id), None, None));

        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put(&mut e, page, |id| Node { size: v(100., 0.), transform: Affine::translate(20., 50.), ..Node::new(id, NodeKind::Line) });
        let n = e.doc.get_mut(id).unwrap();
        n.stroke.paints = vec![Paint::solid(Color::BLACK)];
        n.stroke.weight = 6.;
        assert_eq!(hit(&e, 126., 57.), None);
        e.doc.get_mut(id).unwrap().stroke.end = vds_doc::StrokeEnd::Circle;
        assert_eq!((hit(&e, 126., 57.), hit(&e, 14., 57.)), (Some(id), None));
    }
}
