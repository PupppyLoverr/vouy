//! Repeat grids: a wrapping auto layout of equal copies. Nothing marks them in the file,
//! so every frame that is built like one can be extended.

use vds_doc::{AutoLayout, FrameProps, LayoutAlign, LayoutDirection, Sizing, Vec2};

use super::layers::{remove_layers, wrap};
use super::properties::shown_component;
use super::*;

/// The most copies a grid can hold.
pub const MAX_COPIES: usize = 1000;
const MAX_GAP: f32 = 10_000.;

/// How the copies of a grid lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repeat {
    pub frame: NodeId,
    /// Copies in the first line.
    pub across: usize,
    pub count: usize,
    pub gap: Vec2,
    /// The size of the first copy.
    pub item: Vec2,
    /// Whether it can grow to the right, and down.
    pub grows: (bool, bool),
}

impl Repeat {
    pub fn down(&self) -> usize {
        self.count.div_ceil(self.across.max(1))
    }
}

impl Editor {
    /// Turns layers into the first cell of a grid of `across` by `down` copies, and selects the grid.
    /// A main component stays where it is, and the grid holds instances of it.
    pub fn repeat(&mut self, ids: &[NodeId], across: usize, down: usize, gap: Vec2) -> EditResult<NodeId> {
        let count = checked_count(across, across.saturating_mul(down))?;
        check_gap(gap)?;
        self.create_one(|doc, tx| {
            let tops = top_level(doc, ids)?;
            let item = match tops.as_slice() {
                [] => return Err(EditError::invalid("Select one or more layers first.")),
                [one] if doc.get(*one).is_some_and(is_main) => beside(doc, tx, *one)?,
                [one] => *one,
                _ => wrap(doc, tx, &tops, NodeKind::Frame(FrameProps::default()))?,
            };
            fix_sizing(doc, &mut tx.ed, item, true, true);
            if let Some(n) = tx.ed.node(doc, item) {
                n.layout_child = Default::default();
                if let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
                    al.primary_sizing = Sizing::Fixed;
                    al.counter_sizing = Sizing::Fixed;
                }
            }
            let frame = wrap(doc, tx, &[item], NodeKind::Frame(FrameProps::default()))?;
            let name = unique_name(doc, "Grid");
            if let Some(n) = tx.ed.node(doc, frame) {
                n.name = name;
                if let Some(f) = n.kind.frame_props_mut() {
                    f.auto_layout =
                        Some(AutoLayout { wrap: true, item_spacing: gap.x, counter_spacing: gap.y, counter_sizing: Sizing::Hug, ..Default::default() });
                }
            }
            resize_repeat(doc, tx, frame, across, count)?;
            Ok(frame)
        })
    }

    /// The grid a frame is, when its layers are equal copies that an auto layout puts in lines.
    pub fn repeat_of(&self, id: NodeId) -> Option<Repeat> {
        repeat_of(&self.doc, id)
    }

    /// Adds or removes copies at the end until there are `count`, with `across` of them in a line.
    /// New copies take the layers that are there in turn.
    pub fn set_repeat(&mut self, id: NodeId, across: usize, count: usize) -> EditResult {
        let count = checked_count(across, count)?;
        self.transact_at_rest(|doc, tx| {
            layer(doc, id)?;
            if in_instance(doc, id) || doc.get(id).is_some_and(is_instance) {
                return Err(EditError::invalid(INSIDE_INSTANCE));
            }
            let now = repeat_of(doc, id).ok_or_else(|| EditError::invalid("This frame is no repeat grid."))?;
            let line = if now.grows.0 { across } else { 1 };
            let across = if now.grows.1 { line } else { count };
            resize_repeat(doc, tx, id, across, count)
        })?;
        self.select([id]);
        Ok(())
    }

    pub(super) fn resize_grid(&mut self, id: NodeId, across: usize, count: usize) -> EditResult {
        self.transact_at_rest(|doc, tx| resize_repeat(doc, tx, id, across, count)).map(|_| ())
    }
}

fn checked_count(across: usize, count: usize) -> EditResult<usize> {
    if across == 0 || count == 0 {
        return Err(EditError::invalid("A grid needs at least one copy."));
    }
    if across > MAX_COPIES || count > MAX_COPIES {
        return Err(EditError::invalid(format!("A grid can hold at most {MAX_COPIES} copies.")));
    }
    Ok(count)
}

fn check_gap(gap: Vec2) -> EditResult {
    match [gap.x, gap.y].iter().all(|g| (0. ..=MAX_GAP).contains(g)) {
        true => Ok(()),
        false => Err(EditError::invalid("The gap has to be between 0 and 10000.")),
    }
}

/// An instance of a main component to the right of it.
fn beside(doc: &mut Document, tx: &mut Tx, main: NodeId) -> EditResult<NodeId> {
    let b = crate::editor::node_bounds(doc, main).ok_or(EditError::NoLayer(main.0))?;
    let page = doc.page_of(main).ok_or(EditError::NoLayer(main.0))?;
    let component = shown_component(doc, main, &[])?;
    super::components::put_instance(doc, tx, component, page, usize::MAX, Vec2::new(b.x + b.w + 40., b.y))
}

fn resize_repeat(doc: &mut Document, tx: &mut Tx, id: NodeId, across: usize, count: usize) -> EditResult {
    let kids = flow(doc, id);
    if count < kids.len() {
        remove_layers(doc, tx, &kids[count..])?;
    }
    if count > kids.len() {
        let sources: Vec<NodeId> = (kids.len()..count).map(|i| kids[i % kids.len()]).collect();
        let size: usize = kids.iter().map(|k| subtree(doc, *k).len()).max().unwrap_or(1);
        if doc.nodes.len() + size.saturating_mul(sources.len()) > MAX_LAYERS {
            return Err(EditError::invalid("The document would hold too many layers."));
        }
        let end = doc.get(id).map_or(0, |n| n.children.len());
        for (i, source) in sources.into_iter().enumerate() {
            let nodes = super::clipboard::copy_layers(doc, &[source]).remove(0);
            add_subtree(doc, tx, id, end + i, nodes)?;
        }
    }
    let item = kids.first().and_then(|k| doc.get(*k)).map(|n| box_in_parent(n).w).unwrap_or_default();
    if let Some(n) = tx.ed.node(doc, id)
        && let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut())
        && al.wrap
    {
        al.primary_sizing = Sizing::Fixed;
        n.size.x = al.padding[1] + al.padding[3] + item * across as f32 + al.item_spacing * (across as f32 - 1.);
        // Such a grid has a width of its own, also in a layout around it.
        n.layout_child.horizontal = Sizing::Fixed;
        n.layout_child.grow = 0.;
    }
    layout::relayout_around(doc, &mut tx.ed, id);
    Ok(())
}

/// The layers of a frame that its auto layout places.
pub(super) fn flow(doc: &Document, id: NodeId) -> Vec<NodeId> {
    let children = doc.get(id).map(|n| n.children.as_slice()).unwrap_or_default();
    children.iter().copied().filter(|c| doc.get(*c).is_some_and(|n| n.visible && !n.layout_child.absolute)).collect()
}

/// Whether two layers are built alike: the same kinds in the same order.
pub(super) fn alike(doc: &Document, a: NodeId, b: NodeId) -> bool {
    let (Some(x), Some(y)) = (doc.get(a), doc.get(b)) else { return false };
    let same = std::mem::discriminant(&x.kind) == std::mem::discriminant(&y.kind)
        && vds_doc::instance_component(x) == vds_doc::instance_component(y)
        && x.children.len() == y.children.len();
    same && x.children.iter().zip(&y.children).all(|(a, b)| alike(doc, *a, *b))
}

fn repeat_of(doc: &Document, id: NodeId) -> Option<Repeat> {
    let n = doc.get(id)?;
    let al = auto_layout_of(n).filter(|al| al.primary_align != LayoutAlign::SpaceBetween)?;
    if is_instance(n) || matches!(n.kind, NodeKind::ComponentSet(_)) || in_instance(doc, id) {
        return None;
    }
    let kids = flow(doc, id);
    let first = doc.get(*kids.first()?)?;
    let enough = kids.len() > 1 || (al.wrap && kids.len() == 1);
    let words = matches!(first.kind, NodeKind::Text(_)) && !al.wrap;
    if !enough || words || kids.len() > MAX_COPIES || kids.len() != n.children.len() || !kids.iter().all(|k| alike(doc, kids[0], *k)) {
        return None;
    }
    let boxes: Vec<Rect> = kids.iter().filter_map(|k| doc.get(*k)).map(box_in_parent).collect();
    let item = boxes[0];
    let across = 1 + boxes.windows(2).take_while(|w| w[1].x > w[0].x + 0.01).count();
    let across = if al.wrap && across == kids.len() && al.direction == LayoutDirection::Horizontal {
        // One line that is not full: the width says how many would fit.
        let room = n.size.x - al.padding[1] - al.padding[3] + al.item_spacing;
        across.max((room / (item.w + al.item_spacing).max(1.) + 1e-3).floor() as usize).min(MAX_COPIES)
    } else {
        across
    };
    let (gap, grows) = match (al.direction, al.wrap) {
        (LayoutDirection::Horizontal, true) => (Vec2::new(al.item_spacing, al.counter_spacing), (true, true)),
        (LayoutDirection::Horizontal, false) => (Vec2::new(al.item_spacing, 0.), (true, false)),
        (LayoutDirection::Vertical, false) => (Vec2::new(0., al.item_spacing), (false, true)),
        (LayoutDirection::Vertical, true) => return None,
    };
    Some(Repeat { frame: id, across, count: kids.len(), gap, item: Vec2::new(item.w, item.h), grows })
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn a_grid_is_one_step_and_an_ordinary_layout() {
        let mut e = editor();
        let page = e.page();
        let (a, b) = (rect(&mut e, page, 10., 20., 80., 60.), rect(&mut e, page, 10., 90., 80., 10.));
        let grid = one_step(&mut e, |e| e.repeat(&[a, b], 3, 2, Vec2::new(10., 20.)).unwrap());
        assert_eq!(e.selection(), [grid]);
        assert_eq!(world(&e, grid), [10., 20., 260., 180.]);
        let kids = children(&e, grid);
        assert_eq!(kids.len(), 6);
        assert_eq!(world(&e, kids[4]), [100., 120., 80., 80.]);
        let r = e.repeat_of(grid).unwrap();
        assert_eq!((r.across, r.down(), r.count, r.gap), (3, 2, 6, Vec2::new(10., 20.)));
        assert!(e.node(grid).unwrap().kind.frame_props().unwrap().auto_layout.unwrap().wrap);
    }

    #[test]
    fn a_grid_grows_and_shrinks() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 33.3, 20.);
        let grid = e.repeat(&[a], 2, 2, Vec2::new(7., 7.)).unwrap();
        one_step(&mut e, |e| e.set_repeat(grid, 7, 30).unwrap());
        let r = e.repeat_of(grid).unwrap();
        assert_eq!((r.across, r.count, r.down()), (7, 30, 5));
        one_step(&mut e, |e| e.set_repeat(grid, 1, 1).unwrap());
        assert_eq!(children(&e, grid), [a]);
        e.set_repeat(grid, 5, 2).unwrap();
        assert_eq!(e.repeat_of(grid).unwrap().across, 5, "a line that is not full keeps its room");
    }

    #[test]
    fn lists_made_by_hand_grow_in_their_direction() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 50., 20.);
        let b = rect(&mut e, page, 0., 30., 50., 20.);
        let list = e.wrap_in_auto_layout(&[a, b]).unwrap();
        assert_eq!(e.repeat_of(list).unwrap().grows, (false, true));
        e.set_repeat(list, 9, 5).unwrap();
        assert_eq!(world(&e, list), [0., 0., 50., 140.]);
        let t = text(&mut e, page, "Home");
        let u = text(&mut e, page, "About");
        let menu = e.wrap_in_auto_layout(&[t, u]).unwrap();
        assert!(e.repeat_of(menu).is_none(), "a row of words is no grid");
        assert!(refused(&mut e, |e| e.set_repeat(menu, 1, 3)).contains("no repeat grid"));
    }

    #[test]
    fn a_main_component_gives_instances() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 50.);
        let main = e.create_component(f).unwrap();
        let grid = one_step(&mut e, |e| e.repeat(&[main], 2, 1, Vec2::ZERO).unwrap());
        assert!(children(&e, grid).iter().all(|k| is_instance(e.node(*k).unwrap())));
        assert_eq!(world(&e, main), [0., 0., 100., 50.]);
        assert_eq!(world(&e, grid), [140., 0., 200., 50.]);
    }

    #[test]
    fn numbers_are_checked() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        refused(&mut e, |e| e.repeat(&[a], 0, 2, Vec2::ZERO));
        refused(&mut e, |e| e.repeat(&[a], 1000, 2, Vec2::ZERO));
        refused(&mut e, |e| e.repeat(&[a], usize::MAX, usize::MAX, Vec2::ZERO));
        refused(&mut e, |e| e.repeat(&[a], 2, 2, Vec2::new(f32::NAN, 0.)));
        refused(&mut e, |e| e.repeat(&[], 2, 2, Vec2::ZERO));
    }
}
