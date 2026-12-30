//! Even gaps: tidying up a loose selection, and gaps that can be dragged.

use vds_doc::{Document, NodeId, Rect, Vec2};
use vds_engine::edit::Edit;

use super::arrange::{Axis, check_finite, place_in, shift};
use super::layers::apply_order;
use super::*;
use crate::editor::{EditError, EditResult, Editor, node_bounds};

/// How far two gaps or edges may differ and still count as even, in page units.
const EVEN: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    /// As the layers lie now: a row, a column or a grid.
    Auto,
    Row,
    Column,
    /// With this many columns, filled row by row.
    Grid(usize),
}

/// A gap between two neighbours, in page coordinates. A horizontal one lies between a left and a right layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GapBar {
    pub axis: Axis,
    pub area: Rect,
    /// How many gaps come before it on its axis.
    pub index: usize,
}

/// The even gaps of a selection.
#[derive(Clone, Debug, PartialEq)]
pub struct SmartGaps {
    /// The layers row by row, each from left to right.
    pub rows: Vec<Vec<NodeId>>,
    /// The gap between columns, when there is more than one.
    pub across: Option<f32>,
    /// The gap between rows, when there is more than one.
    pub down: Option<f32>,
    pub bars: Vec<GapBar>,
}

type Item = (NodeId, Rect);

impl Editor {
    /// Arranges layers with even gaps from the top left of their common box.
    /// Without `gap` it takes the one they have in the middle, in whole units.
    pub fn tidy_up(&mut self, ids: &[NodeId], arrange: Arrange, gap: Option<f32>) -> EditResult<bool> {
        let (_, changed) = self.transact(|doc, tx| {
            check_finite(gap.as_slice())?;
            let items = free_items(doc, ids)?;
            if items.len() < 2 {
                return Err(EditError::invalid("Select two or more layers to tidy up."));
            }
            let found = rows_of(&items);
            let (gap_x, gap_y) = (gap.unwrap_or_else(|| middle(&gaps_across(&found))), gap.unwrap_or_else(|| middle(&gaps_down(&found))));
            let (gap_x, gap_y) = match (gaps_across(&found).is_empty(), gaps_down(&found).is_empty()) {
                (true, false) => (gap_y, gap_y),
                (false, true) => (gap_x, gap_x),
                _ => (gap_x, gap_y),
            };
            let in_order = || found.iter().flatten().copied().collect::<Vec<Item>>();
            let rows = match arrange {
                Arrange::Auto => found.clone(),
                Arrange::Row => {
                    let mut all = in_order();
                    all.sort_by(|a, b| center(&a.1).x.total_cmp(&center(&b.1).x));
                    vec![all]
                }
                Arrange::Column => {
                    let mut all = in_order();
                    all.sort_by(|a, b| center(&a.1).y.total_cmp(&center(&b.1).y));
                    all.chunks(1).map(|c| c.to_vec()).collect()
                }
                Arrange::Grid(columns) => in_order().chunks(columns.clamp(1, items.len())).map(|c| c.to_vec()).collect(),
            };
            shift(doc, &mut tx.ed, &in_cells(&rows, gap_x, gap_y));
            Ok(())
        })?;
        Ok(changed)
    }

    /// The gaps of the layers when they are even: a row, a column, or a grid with aligned columns.
    pub fn smart_gaps(&self, ids: &[NodeId]) -> Option<SmartGaps> {
        even_gaps(&self.doc, ids).map(|(gaps, _)| gaps)
    }

    /// Gives layers with even gaps other ones. The first row and column stay. `None` keeps a gap.
    pub fn set_gaps(&mut self, ids: &[NodeId], across: Option<f32>, down: Option<f32>) -> EditResult<bool> {
        let (_, changed) = self.transact(|doc, tx| {
            check_finite(across.as_slice())?;
            check_finite(down.as_slice())?;
            let Some((gaps, rows)) = even_gaps(doc, ids) else {
                return Err(EditError::invalid("The gaps between these layers are not even. Tidy them up first."));
            };
            spread(doc, &mut tx.ed, &gaps, &rows, across, down);
            Ok(())
        })?;
        Ok(changed)
    }

    /// Puts layers one after the other with `gap` between them. The first one stays.
    pub fn distribute_by(&mut self, ids: &[NodeId], axis: Axis, gap: f32) -> EditResult<bool> {
        let (_, changed) = self.transact(|doc, tx| {
            check_finite(&[gap])?;
            let mut items = free_items(doc, ids)?;
            if items.len() < 2 {
                return Err(EditError::invalid("Select two or more layers to distribute."));
            }
            items.sort_by(|a, b| axis.span(&a.1).0.total_cmp(&axis.span(&b.1).0));
            let mut at = axis.span(&items[0].1).0;
            let mut moves = Vec::new();
            for (id, r) in &items {
                let (from, len) = axis.span(r);
                moves.push((*id, axis.vec(at - from)));
                at += len + gap;
            }
            shift(doc, &mut tx.ed, &moves);
            Ok(())
        })?;
        Ok(changed)
    }

    /// Exchanges the places of two layers: their centres on the page, or their order in the same auto layout.
    pub fn swap_layers(&mut self, a: NodeId, b: NodeId) -> EditResult<bool> {
        let (_, changed) = self.transact_at_rest(|doc, tx| {
            check_layers(doc, &[a, b])?;
            check_movable(doc, &[a, b])?;
            if top_level(doc, &[a, b])?.len() != 2 {
                return Err(EditError::invalid("Select two layers that do not hold each other."));
            }
            let (parent, other) = (parent_of(doc, a)?, parent_of(doc, b)?);
            match (in_flow(doc, a), in_flow(doc, b)) {
                (true, true) if parent == other => {
                    let mut order = get(doc, parent)?.children.clone();
                    let (i, j) = (index_of(doc, parent, a), index_of(doc, parent, b));
                    order.swap(i, j);
                    apply_order(doc, tx, parent, &order)?;
                    relayout(doc, &mut tx.ed, &[parent]);
                }
                (false, false) => {
                    let [Some(ra), Some(rb)] = [a, b].map(|id| node_bounds(doc, id)) else { return Ok(()) };
                    let (ca, cb) = (center(&ra), center(&rb));
                    let d = Vec2::new(cb.x - ca.x, cb.y - ca.y);
                    shift(doc, &mut tx.ed, &[(a, d), (b, Vec2::new(-d.x, -d.y))]);
                }
                _ => return Err(EditError::invalid("Only layers in the same auto layout can change places.")),
            }
            Ok(())
        })?;
        Ok(changed)
    }

    /// Moves and sizes layers to whole units in their parent. What an auto
    /// layout or the content decides stays, and so do turned layers.
    pub fn round_to_pixels(&mut self, ids: &[NodeId]) -> EditResult<bool> {
        let (_, changed) = self.transact(|doc, tx| {
            for id in top_level(doc, ids)? {
                let n = layer(doc, id)?;
                let t = n.transform;
                if t.b.abs().min(t.a.abs()) > 1e-4 || t.c.abs().min(t.d.abs()) > 1e-4 {
                    continue;
                }
                let b = box_in_parent(n);
                let turned = t.b.abs() > 1e-4;
                let (hug_x, hug_y) = follows_content(n);
                let own = [(b.w, hug_x, n.layout_child.horizontal), (b.h, hug_y, n.layout_child.vertical)];
                let flows = in_flow(doc, id);
                // a group is as large as what it holds
                let fixed = matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp(_)) || turned;
                let [w, h] = own.map(|(len, hugs, sizing)| {
                    let free = !fixed && !hugs && !(flows && sizing == vds_doc::Sizing::Fill) && len > 0.;
                    free.then(|| len.round().max(1.))
                });
                place_in(doc, &mut tx.ed, id, &super::Placement { w, h, ..Default::default() });
                let Some(now) = doc.get(id).map(box_in_parent).filter(|_| !flows) else { continue };
                let d = Vec2::new(b.x.round() - now.x, b.y.round() - now.y);
                if d != Vec2::ZERO {
                    if let Some(n) = tx.ed.node(doc, id) {
                        n.transform.tx += d.x;
                        n.transform.ty += d.y;
                    }
                    layout::relayout_up(doc, &mut tx.ed, id);
                }
            }
            Ok(())
        })?;
        Ok(changed)
    }
}

/// Whether width and height come from the content.
pub(super) fn follows_content(n: &Node) -> (bool, bool) {
    use vds_doc::{LayoutDirection, Sizing, TextAutoResize};
    if let NodeKind::Text(t) = &n.kind {
        return (t.auto_resize == TextAutoResize::WidthAndHeight, matches!(t.auto_resize, TextAutoResize::WidthAndHeight | TextAutoResize::Height));
    }
    let Some(al) = auto_layout_of(n) else { return (false, false) };
    let (main, cross) = (al.primary_sizing == Sizing::Hug, al.counter_sizing == Sizing::Hug);
    if al.direction == LayoutDirection::Horizontal { (main, cross) } else { (cross, main) }
}

/// The layers that can move freely, with their boxes on the page.
fn free_items(doc: &Document, ids: &[NodeId]) -> EditResult<Vec<Item>> {
    let tops = top_level(doc, ids)?;
    if tops.iter().any(|id| in_flow(doc, *id)) {
        return Err(EditError::invalid("The auto layout around these layers sets their gaps."));
    }
    Ok(tops.into_iter().filter_map(|id| Some((id, node_bounds(doc, id)?))).collect())
}

/// Layers in rows from top to bottom, each from left to right. A layer joins a
/// row when at least half of the shorter one of both lies beside the other.
fn rows_of(items: &[Item]) -> Vec<Vec<Item>> {
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| center(&a.1).y.total_cmp(&center(&b.1).y));
    let mut rows: Vec<(f32, f32, Vec<Item>)> = Vec::new();
    for (id, r) in sorted {
        let (top, bottom) = (r.y, r.y + r.h);
        match rows.last_mut() {
            Some((t, b, row)) if bottom.min(*b) - top.max(*t) >= 0.5 * r.h.min(*b - *t) && beside(row, &r) => {
                (*t, *b) = (t.min(top), b.max(bottom));
                row.push((id, r));
            }
            _ => rows.push((top, bottom, vec![(id, r)])),
        }
    }
    let mut rows: Vec<Vec<Item>> = rows.into_iter().map(|(_, _, row)| row).collect();
    rows.iter_mut().for_each(|row| row.sort_by(|a, b| a.1.x.total_cmp(&b.1.x)));
    rows
}

/// Whether a box lies more beside those of the row than on top of them.
fn beside(row: &[Item], r: &Rect) -> bool {
    row.iter().all(|(_, o)| (r.x + r.w).min(o.x + o.w) - r.x.max(o.x) <= 0.5 * r.w.min(o.w))
}

fn gaps_across(rows: &[Vec<Item>]) -> Vec<f32> {
    rows.iter().flat_map(|row| row.windows(2).map(|w| w[1].1.x - w[0].1.x - w[0].1.w)).collect()
}

fn gaps_down(rows: &[Vec<Item>]) -> Vec<f32> {
    let spans: Vec<(f32, f32)> = rows.iter().map(|r| row_span(r)).collect();
    spans.windows(2).map(|w| w[1].0 - w[0].1).collect()
}

/// The top and the bottom of a row.
fn row_span(row: &[Item]) -> (f32, f32) {
    row.iter().fold((f32::MAX, f32::MIN), |(a, b), (_, r)| (a.min(r.y), b.max(r.y + r.h)))
}

/// The median, in whole units and not below zero.
fn middle(gaps: &[f32]) -> f32 {
    let mut sorted = gaps.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted.get(sorted.len() / 2).map_or(0., |g| g.round().max(0.))
}

/// The moves that put each layer at the top left of its cell.
fn in_cells(rows: &[Vec<Item>], gap_x: f32, gap_y: f32) -> Vec<(NodeId, Vec2)> {
    let all = || rows.iter().flatten();
    let left = all().map(|(_, r)| r.x).fold(f32::MAX, f32::min);
    let mut y = all().map(|(_, r)| r.y).fold(f32::MAX, f32::min);
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<f32> = (0..columns).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|(_, r)| r.w).fold(0., f32::max)).collect();
    let mut moves = Vec::new();
    for row in rows {
        let mut x = left;
        for ((id, r), w) in row.iter().zip(&widths) {
            moves.push((*id, Vec2::new(x - r.x, y - r.y)));
            x += w + gap_x;
        }
        y += row.iter().map(|(_, r)| r.h).fold(0., f32::max) + gap_y;
    }
    moves
}

fn even(gaps: &[f32]) -> Option<f32> {
    let first = *gaps.first()?;
    gaps.iter().all(|g| (g - first).abs() <= EVEN).then_some(first)
}

fn even_gaps(doc: &Document, ids: &[NodeId]) -> Option<(SmartGaps, Vec<Vec<Item>>)> {
    let items = free_items(doc, ids).ok().filter(|i| i.len() > 1)?;
    let rows = rows_of(&items);
    let columns = rows.iter().map(Vec::len).max()?;
    let column = |c: usize| -> (f32, f32) { rows.iter().filter_map(|r| r.get(c)).fold((f32::MAX, f32::MIN), |(a, b), (_, r)| (a.min(r.x), b.max(r.x + r.w))) };
    let across = if columns > 1 {
        let spans: Vec<(f32, f32)> = (0..columns).map(column).collect();
        let aligned = rows.iter().all(|row| row.iter().zip(&spans).all(|((_, r), (x, _))| (r.x - x).abs() <= EVEN));
        if !aligned {
            return None;
        }
        Some(even(&spans.windows(2).map(|w| w[1].0 - w[0].1).collect::<Vec<_>>())?)
    } else {
        None
    };
    let down = if rows.len() > 1 { Some(even(&gaps_down(&rows))?) } else { None };
    let mut bars = Vec::new();
    for row in &rows {
        let (top, bottom) = row_span(row);
        for (index, w) in row.windows(2).enumerate() {
            let x = w[0].1.x + w[0].1.w;
            bars.push(GapBar { axis: Axis::Horizontal, area: Rect::new(x, top, w[1].1.x - x, bottom - top), index });
        }
    }
    for (index, w) in rows.windows(2).enumerate() {
        let (top, bottom) = (row_span(&w[0]).1, row_span(&w[1]).0);
        for (a, b) in w[0].iter().zip(&w[1]) {
            let (x, end) = (a.1.x.min(b.1.x), (a.1.x + a.1.w).max(b.1.x + b.1.w));
            bars.push(GapBar { axis: Axis::Vertical, area: Rect::new(x, top, end - x, bottom - top), index });
        }
    }
    let ids = rows.iter().map(|r| r.iter().map(|(id, _)| *id).collect()).collect();
    Some((SmartGaps { rows: ids, across, down, bars }, rows))
}

fn spread(doc: &mut Document, ed: &mut Edit, gaps: &SmartGaps, rows: &[Vec<Item>], across: Option<f32>, down: Option<f32>) {
    let by = |new: Option<f32>, old: Option<f32>| new.zip(old).map_or(0., |(n, o)| n - o);
    let (dx, dy) = (by(across, gaps.across), by(down, gaps.down));
    let each = rows.iter().enumerate().flat_map(|(i, row)| row.iter().enumerate().map(move |(j, (id, _))| (*id, Vec2::new(dx * j as f32, dy * i as f32))));
    shift(doc, ed, &each.collect::<Vec<_>>());
}

/// The drag of one gap that changes all of them. Shows a preview until [`GapDrag::finish`] or [`GapDrag::cancel`].
pub struct GapDrag {
    gaps: SmartGaps,
    rows: Vec<Vec<Item>>,
    bar: GapBar,
    from: Vec2,
    live: bool,
}

impl GapDrag {
    /// Starts at the page point `at` on `bar`, one of those in [`Editor::smart_gaps`].
    pub fn begin(editor: &Editor, ids: &[NodeId], bar: usize, at: Vec2) -> Option<Self> {
        let (gaps, rows) = even_gaps(&editor.doc, ids)?;
        let locked = gaps.rows.iter().flatten().any(|id| editor.is_locked(*id));
        let bar = *gaps.bars.get(bar).filter(|_| !locked && at.x.is_finite() && at.y.is_finite())?;
        Some(Self { gaps, rows, bar, from: at, live: false })
    }

    /// Shows the gaps with the pointer at the page point `at` and returns the
    /// new gap, a whole number. The middle of the grabbed gap follows the pointer.
    pub fn update(&mut self, editor: &mut Editor, at: Vec2) -> f32 {
        let (moved, old) = match self.bar.axis {
            Axis::Horizontal => (at.x - self.from.x, self.gaps.across),
            Axis::Vertical => (at.y - self.from.y, self.gaps.down),
        };
        let old = old.unwrap_or(0.);
        let moved = if moved.is_finite() { moved.clamp(-1e6, 1e6) } else { 0. };
        let new = if moved == 0. { old } else { (old + moved / (self.bar.index as f32 + 0.5)).round().max(old.min(0.)) };
        if !self.live {
            editor.commit_live();
            self.live = true;
        }
        let (across, down) = if self.bar.axis == Axis::Horizontal { (Some(new), None) } else { (None, Some(new)) };
        editor.preview(|doc, ed| spread(doc, ed, &self.gaps, &self.rows, across, down));
        new
    }

    /// Makes the preview one undo step and returns whether anything changed.
    pub fn finish(self, editor: &mut Editor) -> bool {
        self.live && editor.commit_live()
    }

    /// Puts everything back.
    pub fn cancel(self, editor: &mut Editor) {
        if self.live {
            editor.cancel_live();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{Affine, AutoLayout};

    fn boxes(e: &Editor, ids: &[NodeId]) -> Vec<[f32; 4]> {
        ids.iter().map(|id| world(e, *id)).collect()
    }

    #[test]
    fn a_loose_grid_becomes_even() {
        let mut e = editor();
        let page = e.page();
        let at = [(0., 3.), (57., 0.), (103., 6.), (2., 51.), (49., 55.)];
        let ids = at.map(|(x, y)| rect(&mut e, page, x, y, 40., 40.));
        assert!(e.smart_gaps(&ids).is_none());
        one_step(&mut e, |e| e.tidy_up(&ids, Arrange::Auto, None).unwrap());
        let gaps = e.smart_gaps(&ids).unwrap();
        assert_eq!(gaps.rows, [ids[..3].to_vec(), ids[3..].to_vec()]);
        assert_eq!((gaps.across, gaps.down), (Some(7.), Some(5.)), "{:?}", boxes(&e, &ids));
        assert_eq!((gaps.bars.len(), world(&e, ids[0])), (5, [0., 0., 40., 40.]));
        assert!(!e.tidy_up(&ids, Arrange::Auto, None).unwrap());
        one_step(&mut e, |e| e.set_gaps(&ids, Some(20.), None).unwrap());
        assert_eq!(boxes(&e, &ids[1..3]), [[60., 0., 40., 40.], [120., 0., 40., 40.]]);
        assert_eq!(world(&e, ids[4]), [60., 45., 40., 40.]);
        one_step(&mut e, |e| e.tidy_up(&ids, Arrange::Row, Some(5.)).unwrap());
        assert_eq!(e.smart_gaps(&ids).unwrap().across, Some(5.));
        one_step(&mut e, |e| e.tidy_up(&ids, Arrange::Column, None).unwrap());
        assert_eq!((e.smart_gaps(&ids).unwrap().across, e.smart_gaps(&ids).unwrap().down), (None, Some(5.)));
        one_step(&mut e, |e| e.tidy_up(&ids, Arrange::Grid(2), Some(1.)).unwrap());
        assert_eq!(e.smart_gaps(&ids).unwrap().rows.len(), 3);
    }

    #[test]
    fn a_dragged_gap_changes_all_of_them() {
        let mut e = editor();
        let page = e.page();
        let ids = [0., 30., 60.].map(|x| rect(&mut e, page, x, 0., 20., 20.));
        let bar = e.smart_gaps(&ids).unwrap().bars[1];
        assert_eq!((bar.area, bar.index), (Rect::new(50., 0., 10., 20.), 1));
        let before = json(&e);
        let mut d = GapDrag::begin(&e, &ids, 1, Vec2::new(55., 5.)).unwrap();
        assert_eq!(d.update(&mut e, Vec2::new(70., 5.)), 20.);
        assert_eq!(world(&e, ids[2])[0], 80.);
        assert_eq!(d.update(&mut e, Vec2::new(-900., 5.)), 0.);
        d.update(&mut e, Vec2::new(f32::NAN, 5.));
        d.cancel(&mut e);
        assert_eq!(json(&e), before);
        one_step(&mut e, |e| {
            let mut d = GapDrag::begin(e, &ids, 0, Vec2::new(25., 5.)).unwrap();
            d.update(e, Vec2::new(26., 5.));
            d.update(e, Vec2::new(27., 5.));
            d.finish(e)
        });
        assert_eq!(boxes(&e, &ids[1..]), [[34., 0., 20., 20.], [68., 0., 20., 20.]]);
        assert!(GapDrag::begin(&e, &ids, 9, Vec2::ZERO).is_none());
        refused(&mut e, |e| e.set_gaps(&ids, Some(f32::NAN), None));
    }

    #[test]
    fn given_gaps_and_swaps() {
        let mut e = editor();
        let page = e.page();
        let ids = [50., 0., 30.].map(|y| rect(&mut e, page, y, y, 20., 10.));
        one_step(&mut e, |e| e.distribute_by(&ids, Axis::Vertical, 4.).unwrap());
        assert_eq!(boxes(&e, &ids), [[50., 28., 20., 10.], [0., 0., 20., 10.], [30., 14., 20., 10.]]);
        refused(&mut e, |e| e.distribute_by(&ids[..1], Axis::Vertical, 4.));
        one_step(&mut e, |e| e.swap_layers(ids[0], ids[1]).unwrap());
        assert_eq!(boxes(&e, &ids[..2]), [[0., 0., 20., 10.], [50., 28., 20., 10.]]);
        let f = frame(&mut e, page, 100., 0., 100., 50.);
        let kids = [0., 1., 2.].map(|x| rect(&mut e, f, x, 0., 10., 10.));
        e.set_auto_layout(f, Some(AutoLayout::default())).unwrap();
        one_step(&mut e, |e| e.swap_layers(kids[0], kids[2]).unwrap());
        assert_eq!(children(&e, f), [kids[2], kids[1], kids[0]]);
        refused(&mut e, |e| e.swap_layers(kids[0], ids[0]));
        refused(&mut e, |e| e.swap_layers(kids[0], f));
        refused(&mut e, |e| e.swap_layers(ids[0], ids[0]));
        refused(&mut e, |e| e.tidy_up(&kids, Arrange::Auto, None));
        assert!(e.smart_gaps(&kids).is_none());
    }

    #[test]
    fn whole_pixels() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 1.4, 2.6, 10.3, 0.2);
        let turned = rect(&mut e, page, 1.4, 2.6, 10.3, 5.);
        e.edit_nodes(&[turned], |n| n.transform = n.transform * Affine::rotate(0.5)).unwrap();
        let t = text(&mut e, page, "Hi");
        e.edit_nodes(&[t], |n| n.transform.tx = 5.7).unwrap();
        let (size, was) = (e.node(t).unwrap().size, e.node(turned).unwrap().transform);
        one_step(&mut e, |e| e.round_to_pixels(&[a, turned, t]).unwrap());
        assert_eq!(world(&e, a), [1., 3., 10., 1.]);
        assert_eq!((e.node(t).unwrap().size, e.node(t).unwrap().transform.tx, e.node(turned).unwrap().transform), (size, 6., was));
        assert!(!e.round_to_pixels(&[a, turned, t]).unwrap());
    }
}
