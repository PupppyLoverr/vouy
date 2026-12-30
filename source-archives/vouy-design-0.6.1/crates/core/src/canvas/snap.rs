// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! What a dragged box lines up with, and the lines that show it.

use std::collections::HashSet;

use vds_doc::{Document, NodeId, NodeKind, Rect, Vec2};
use vouy_design_kernel::{Box2, SnapHit, snap};

use super::holds_layers;
use crate::editor::{Editor, node_bounds};

/// Above this many candidates only those near the visible area count.
const MANY: usize = 2000;

/// The direction in which a line runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// A line through layers that share an edge or a centre. A vertical line sits at x = `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideLine {
    pub axis: Axis,
    pub at: f32,
    pub from: f32,
    pub to: f32,
}

/// One of several equal gaps. A horizontal bar runs between two x positions at y = `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpacingBar {
    pub axis: Axis,
    pub from: f32,
    pub to: f32,
    pub at: f32,
    pub gap: f32,
}

/// What to show on the canvas during a drag, in page units.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feedback {
    pub guides: Vec<GuideLine>,
    pub spacing: Vec<SpacingBar>,
    /// The box around what is dragged.
    pub bounds: Rect,
    /// The frame or page the layers would move into, when they are not in it yet.
    pub target: Option<NodeId>,
    /// The line between the layers of an auto layout frame where the drop would go.
    pub insertion: Option<[Vec2; 2]>,
}

/// Which lines of a box may snap: start, middle and end on each axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Lines {
    pub x: [bool; 3],
    pub y: [bool; 3],
    pub spacing: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Snapped {
    pub x: SnapHit,
    pub y: SnapHit,
}

impl Snapped {
    pub fn delta(&self) -> Vec2 {
        Vec2::new(self.x.delta(), self.y.delta())
    }
}

/// The boxes of the layers a drag can align with, in page coordinates.
#[derive(Clone, Debug, Default)]
pub(super) struct Targets {
    boxes: Vec<Box2>,
    /// Ruler guides and the lines of layout grids.
    lines: Vec<GuideLine>,
}

impl Targets {
    /// The layers next to `dragged` and the frames that hold them.
    pub fn around(doc: &Document, dragged: &[NodeId], view: Option<Rect>) -> Self {
        let mut skip: HashSet<NodeId> = dragged.iter().copied().collect();
        for id in dragged {
            skip.extend(ancestors(doc, *id));
        }
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        for id in dragged {
            for parent in ancestors(doc, *id) {
                if !seen.insert(parent) {
                    break;
                }
                let Some(n) = doc.get(parent) else { break };
                ids.extend(n.children.iter().filter(|c| !skip.contains(c)));
                if holds_layers(&n.kind) {
                    ids.push(parent);
                    break;
                }
            }
        }
        Self::of(doc, &ids, view)
    }

    /// The layers in `parent` and `parent` itself.
    pub fn inside(doc: &Document, parent: NodeId, view: Option<Rect>) -> Self {
        let mut ids = doc.get(parent).map(|n| n.children.clone()).unwrap_or_default();
        ids.push(parent);
        Self::of(doc, &ids, view)
    }

    fn of(doc: &Document, ids: &[NodeId], view: Option<Rect>) -> Self {
        let near = view.filter(|_| ids.len() > MANY).map(|v| Rect::new(v.x - v.w / 2., v.y - v.h / 2., v.w * 2., v.h * 2.));
        let boxes = ids
            .iter()
            .filter(|id| doc.get(**id).is_some_and(|n| n.visible && !matches!(n.kind, NodeKind::Page { .. })))
            .filter_map(|id| node_bounds(doc, *id))
            .filter(|b| near.is_none_or(|v| v.intersects(b)))
            .map(|b| to_box(&b))
            .filter(Box2::is_finite)
            .collect();
        Self { boxes, lines: Vec::new() }
    }

    /// Adds the guides and layout grids of the frames that hold the dragged layers.
    pub fn with_lines_around(mut self, editor: &Editor, dragged: &[NodeId]) -> Self {
        let holders: HashSet<NodeId> = dragged.iter().flat_map(|id| ancestors(&editor.doc, *id)).filter(|id| !dragged.contains(id)).collect();
        self.lines = editor.snap_lines(&holders);
        self
    }

    /// Adds the guides and layout grids of `parent` and of the frames that hold it.
    pub fn with_lines_inside(mut self, editor: &Editor, parent: NodeId) -> Self {
        self.lines = editor.snap_lines(&ancestors(&editor.doc, parent).chain([parent]).collect());
        self
    }

    /// The nearest alignment within `threshold` on each axis.
    pub fn snap(&self, moving: &Rect, lines: Lines, threshold: f32) -> Snapped {
        let pick = |values: [f32; 3], on: [bool; 3]| -> Vec<f32> { values.into_iter().zip(on).filter(|(_, on)| *on).map(|(v, _)| v).collect() };
        let (xs, ys) = (pick(spans(moving.x, moving.w), lines.x), pick(spans(moving.y, moving.h), lines.y));
        let (mut x, mut y) = snap(to_box(moving), &xs, &ys, &self.boxes, threshold.max(0.), lines.spacing);
        if xs.is_empty() {
            x = SnapHit::None;
        }
        if ys.is_empty() {
            y = SnapHit::None;
        }
        for (axis, edges, hit) in [(Axis::Vertical, &xs, &mut x), (Axis::Horizontal, &ys, &mut y)] {
            for line in self.lines.iter().filter(|l| l.axis == axis) {
                for delta in edges.iter().map(|e| line.at - e).filter(|d| d.abs() <= threshold.max(0.)) {
                    if *hit == SnapHit::None || delta.abs() < hit.delta().abs() {
                        *hit = SnapHit::Line { delta, line: line.at, other: usize::MAX };
                    }
                }
            }
        }
        Snapped { x, y }
    }

    /// The lines and gaps to show for a box that now sits at `placed`.
    pub fn show(&self, placed: &Rect, lines: Lines, hit: Snapped) -> (Vec<GuideLine>, Vec<SpacingBar>) {
        let placed = to_box(placed);
        let mut guides = Vec::new();
        let mut bars = Vec::new();
        for (axis, hit, on) in [(Axis::Vertical, hit.x, lines.x), (Axis::Horizontal, hit.y, lines.y)] {
            match hit {
                SnapHit::None => {}
                SnapHit::Line { .. } => self.guides(axis, &placed, on, &mut guides),
                SnapHit::Spacing { near, far, .. } => self.bars(axis, &placed, near, far, &mut bars),
            }
        }
        (guides, bars)
    }

    fn guides(&self, axis: Axis, placed: &Box2, on: [bool; 3], out: &mut Vec<GuideLine>) {
        let start = out.len();
        let (lo, hi, from, to) = across(axis, placed);
        for at in spans(lo, hi - lo).into_iter().zip(on).filter(|(_, on)| *on).map(|(v, _)| v) {
            let same = |v: f32| (v - at).abs() <= (at.abs() * 1e-6).max(0.01);
            if out[start..].iter().any(|g| same(g.at)) {
                continue;
            }
            let on_line = self.boxes.iter().map(|b| across(axis, b)).filter(|(lo, hi, ..)| spans(*lo, hi - lo).into_iter().any(same));
            let drawn = self.lines.iter().filter(|l| l.axis == axis && same(l.at)).map(|l| (l.from, l.to));
            if let Some((a, b)) = on_line.map(|(.., from, to)| (from, to)).chain(drawn).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) {
                out.push(GuideLine { axis, at, from: from.min(a), to: to.max(b) });
            }
        }
    }

    /// `line` is the direction of an alignment line on this axis, so the bars run the other way.
    fn bars(&self, line: Axis, placed: &Box2, near: usize, far: usize, out: &mut Vec<SpacingBar>) {
        let (Some(near), Some(far)) = (self.boxes.get(near), self.boxes.get(far)) else { return };
        let mut row = [across(line, placed), across(line, near), across(line, far)];
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let axis = if line == Axis::Vertical { Axis::Horizontal } else { Axis::Vertical };
        for pair in row.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            out.push(SpacingBar { axis, from: a.1, to: b.0, at: (a.2.max(b.2) + a.3.min(b.3)) / 2., gap: b.0 - a.1 });
        }
    }
}

/// The extent of a box over the position of a line, then along the line.
fn across(line: Axis, b: &Box2) -> (f32, f32, f32, f32) {
    match line {
        Axis::Vertical => (b.x0, b.x1, b.y0, b.y1),
        Axis::Horizontal => (b.y0, b.y1, b.x0, b.x1),
    }
}

fn spans(at: f32, len: f32) -> [f32; 3] {
    [at, at + len / 2., at + len]
}

fn to_box(r: &Rect) -> Box2 {
    Box2 { x0: r.x, y0: r.y, x1: r.x + r.w, y1: r.y + r.h }
}

fn ancestors(doc: &Document, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::successors(doc.get(id).and_then(|n| n.parent), |p| doc.get(*p).and_then(|n| n.parent))
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::editor::Editor;

    const ALL: Lines = Lines { x: [true; 3], y: [true; 3], spacing: true };

    #[test]
    fn a_shared_edge_gives_a_line_over_every_layer_on_it() {
        let mut e = Editor::blank("t");
        let page = e.page();
        put_rect(&mut e, page, rect(100., 0., 50., 50.));
        put_rect(&mut e, page, rect(100., 300., 80., 50.));
        let id = put_rect(&mut e, page, rect(103., 100., 30., 30.));
        let t = Targets::around(&e.doc, &[id], None);
        let hit = t.snap(&rect(103., 100., 30., 30.), ALL, 5.);
        assert_eq!(hit.delta().x, -3.);
        let (guides, bars) = t.show(&rect(100., 100., 30., 30.), ALL, Snapped { y: SnapHit::None, ..hit });
        assert_eq!(guides, [GuideLine { axis: Axis::Vertical, at: 100., from: 0., to: 350. }]);
        assert!(bars.is_empty());
    }

    #[test]
    fn equal_gaps_give_a_bar_for_each_gap() {
        let mut e = Editor::blank("t");
        let page = e.page();
        put_rect(&mut e, page, rect(0., 0., 40., 41.));
        put_rect(&mut e, page, rect(60., 0., 40., 41.));
        let t = Targets::inside(&e.doc, page, None);
        let hit = t.snap(&rect(118., 7., 33., 20.), ALL, 4.);
        assert_eq!(hit.delta().x, 2.);
        let (_, bars) = t.show(&rect(120., 7., 33., 20.), ALL, hit);
        let horizontal: Vec<_> = bars.iter().filter(|b| b.axis == Axis::Horizontal).copied().collect();
        assert_eq!(
            horizontal,
            [
                SpacingBar { axis: Axis::Horizontal, from: 40., to: 60., at: 20.5, gap: 20. },
                SpacingBar { axis: Axis::Horizontal, from: 100., to: 120., at: 17., gap: 20. },
            ]
        );
    }

    #[test]
    fn looks_past_groups_but_not_out_of_frames() {
        let mut e = Editor::blank("t");
        let page = e.page();
        put_rect(&mut e, page, rect(900., 900., 10., 10.));
        let frame = put_frame(&mut e, page, rect(100., 100., 300., 300.));
        put_rect(&mut e, frame, rect(10., 10., 20., 20.));
        let (_, kids) = put_group(&mut e, frame, &[rect(50., 50., 10., 10.), rect(80., 80., 10., 10.)]);
        let hidden = put_rect(&mut e, frame, rect(200., 200., 5., 5.));
        e.doc.get_mut(hidden).unwrap().visible = false;
        let t = Targets::around(&e.doc, &[kids[0]], None);
        let mut boxes: Vec<f32> = t.boxes.iter().map(|b| b.x0).collect();
        boxes.sort_by(f32::total_cmp);
        assert_eq!(boxes, [100., 110., 180.]);
    }

    #[test]
    fn a_long_list_is_cut_to_the_visible_part() {
        let mut e = Editor::blank("t");
        let page = e.page();
        for i in 0..MANY + 10 {
            put_rect(&mut e, page, rect(i as f32 * 20., 0., 10., 10.));
        }
        assert_eq!(Targets::inside(&e.doc, page, None).boxes.len(), MANY + 10);
        assert_eq!(Targets::inside(&e.doc, page, Some(rect(0., 0., 200., 100.))).boxes.len(), 15);
    }

    #[test]
    fn a_switched_off_axis_stays_still() {
        let mut e = Editor::blank("t");
        let page = e.page();
        put_rect(&mut e, page, rect(0., 0., 40., 40.));
        put_rect(&mut e, page, rect(60., 0., 40., 40.));
        let t = Targets::inside(&e.doc, page, None);
        let hit = t.snap(&rect(119., 1., 40., 40.), Lines { x: [false; 3], y: [true; 3], spacing: true }, 4.);
        assert_eq!(hit.delta(), v(0., -1.));
    }
}
