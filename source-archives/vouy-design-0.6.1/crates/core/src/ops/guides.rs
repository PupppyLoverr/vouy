//! Ruler guides, the layout grids of frames, and the lines that a drag snaps to because of them.

use vds_doc::{Document, Guide, GuideAxis, LayoutGrid, Node, NodeId, NodeKind, Rect, StyleProperty, Vec2};

use super::*;
use crate::canvas::{Axis, GuideLine};
use crate::editor::{EditError, EditResult, Editor};

pub const MAX_GUIDES: usize = 1_000;
pub const MAX_GRIDS: usize = 50;
/// The most columns or rows of one grid.
pub const MAX_COUNT: u32 = 1_000;
/// Grids with more lines than this are too fine to show or to snap to.
const MAX_LINES: f32 = 4_000.;
const MAX_LENGTH: f32 = 1e6;

/// The helper lines that are shown. Drags only snap to those.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aids {
    pub guides: bool,
    pub grids: bool,
}

impl Default for Aids {
    fn default() -> Self {
        Self { guides: true, grids: true }
    }
}

/// A guide with its number on the page, which the operations on guides take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideInfo {
    pub index: usize,
    pub guide: Guide,
}

/// What to draw for a layout grid, in the coordinates of its frame.
#[derive(Clone, Debug, PartialEq)]
pub enum GridShape {
    /// Columns or rows.
    Bands(Vec<Rect>),
    /// The x positions of the vertical and the y positions of the horizontal lines, without the edges.
    Lines { x: Vec<f32>, y: Vec<f32> },
}

impl Editor {
    /// The guides of a page. Those of frames that were removed are left out.
    pub fn guides(&self, page: NodeId) -> Vec<GuideInfo> {
        let live = |g: &Guide| g.frame.is_none_or(|f| self.doc.page_of(f) == Some(page));
        let all = self.doc.guides.get(&page).into_iter().flatten().enumerate();
        all.filter(|(_, g)| live(g)).map(|(index, g)| GuideInfo { index, guide: *g }).collect()
    }

    /// Adds a guide to the current page and returns its number. The offset is in page units from the
    /// origin of the page, or from the top left corner of `frame`.
    pub fn add_guide(&mut self, guide: Guide) -> EditResult<usize> {
        let page = self.page();
        let (index, _) = self.transact(|doc, tx| {
            check_guide(doc, page, &guide)?;
            let all = tx.ed.guides(doc, page);
            if all.len() >= MAX_GUIDES {
                return Err(EditError::invalid(format!("A page can have {MAX_GUIDES} guides.")));
            }
            all.push(guide);
            Ok(all.len() - 1)
        })?;
        Ok(index)
    }

    /// Moves a guide of the current page, also to another frame or to the page.
    pub fn set_guide(&mut self, index: usize, guide: Guide) -> EditResult {
        let page = self.page();
        self.transact(|doc, tx| {
            check_guide(doc, page, &guide)?;
            *tx.ed.guides(doc, page).get_mut(index).ok_or_else(no_guide)? = guide;
            Ok(())
        })?;
        Ok(())
    }

    /// Shows [`Editor::set_guide`] during a drag, until `commit_live` or `cancel_live`.
    pub fn preview_guide(&mut self, index: usize, guide: Guide) -> EditResult {
        let page = self.page();
        check_guide(&self.doc, page, &guide)?;
        if self.doc.guides.get(&page).is_none_or(|all| index >= all.len()) {
            return Err(no_guide());
        }
        self.preview(|doc, ed| {
            if let Some(g) = ed.guides(doc, page).get_mut(index) {
                *g = guide;
            }
        });
        Ok(())
    }

    /// Removes guides of the current page. The ones after them move up in number.
    pub fn remove_guides(&mut self, indices: &[usize]) -> EditResult {
        let page = self.page();
        self.transact(|doc, tx| {
            let all = tx.ed.guides(doc, page);
            if indices.iter().any(|i| *i >= all.len()) {
                return Err(no_guide());
            }
            let mut i = 0;
            all.retain(|_| {
                i += 1;
                !indices.contains(&(i - 1))
            });
            Ok(())
        })?;
        Ok(())
    }

    /// Removes the guides of a frame, or with `None` all on the current page.
    pub fn clear_guides(&mut self, frame: Option<NodeId>) -> EditResult {
        let page = self.page();
        self.transact(|doc, tx| {
            tx.ed.guides(doc, page).retain(|g| frame.is_some() && g.frame != frame);
            Ok(())
        })?;
        Ok(())
    }

    pub fn layout_grids(&self, id: NodeId) -> &[LayoutGrid] {
        self.doc.get(id).and_then(|n| n.kind.frame_props()).map(|f| f.grids.as_slice()).unwrap_or_default()
    }

    /// Adds a layout grid to frames.
    pub fn add_layout_grid(&mut self, ids: &[NodeId], grid: LayoutGrid) -> EditResult {
        check_grid(&grid)?;
        self.edit_grids(ids, |all| {
            if all.len() >= MAX_GRIDS {
                return Err(EditError::invalid(format!("A frame can have {MAX_GRIDS} layout grids.")));
            }
            all.push(grid.clone());
            Ok(())
        })
    }

    /// Changes the layout grid with this number on every frame that has one.
    pub fn set_layout_grid(&mut self, ids: &[NodeId], index: usize, grid: LayoutGrid) -> EditResult {
        check_grid(&grid)?;
        self.edit_grids(ids, |all| {
            if let Some(g) = all.get_mut(index) {
                *g = grid.clone();
            }
            Ok(())
        })
    }

    /// Shows [`Editor::set_layout_grid`] during a drag, until `commit_live` or `cancel_live`.
    pub fn preview_layout_grid(&mut self, ids: &[NodeId], index: usize, grid: LayoutGrid) -> EditResult {
        check_grid(&grid)?;
        check_frames(&self.doc, ids)?;
        self.preview(|doc, ed| {
            for id in ids {
                let Some(n) = ed.node(doc, *id) else { continue };
                if let Some(g) = n.kind.frame_props_mut().and_then(|f| f.grids.get_mut(index)) {
                    *g = grid.clone();
                    n.style_refs.remove(super::styles::slot(StyleProperty::Grid));
                }
            }
        });
        Ok(())
    }

    pub fn remove_layout_grid(&mut self, ids: &[NodeId], index: usize) -> EditResult {
        self.edit_grids(ids, |all| {
            if index < all.len() {
                all.remove(index);
            }
            Ok(())
        })
    }

    fn edit_grids(&mut self, ids: &[NodeId], mut f: impl FnMut(&mut Vec<LayoutGrid>) -> EditResult) -> EditResult {
        self.transact(|doc, tx| {
            check_frames(doc, ids)?;
            for id in ids {
                let Some(n) = tx.ed.node(doc, *id) else { continue };
                let before = n.clone();
                if let Some(frame) = n.kind.frame_props_mut() {
                    f(&mut frame.grids)?;
                }
                unlink_changed(&before, n);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// The guides and grid lines of the page and of the frames `holders`, in page coordinates.
    pub(crate) fn snap_lines(&self, holders: &HashSet<NodeId>) -> Vec<GuideLine> {
        let mut out = Vec::new();
        let doc = &self.doc;
        if self.aids.guides {
            let near = |g: &GuideInfo| g.guide.frame.is_none_or(|f| holders.contains(&f));
            out.extend(self.guides(self.page()).iter().filter(|g| near(g)).filter_map(|g| upright_line(guide_line(doc, &g.guide)?, g.guide.axis)));
        }
        if self.aids.grids {
            for n in holders.iter().filter_map(|id| doc.get(*id)) {
                let world = doc.world_transform(n.id);
                let mut add = |axis, v: f32| out.extend(upright_line(frame_line(&world, n.size, axis, v), axis));
                for grid in self.layout_grids(n.id) {
                    match grid_shape(grid, n.size) {
                        GridShape::Lines { x, y } => {
                            x.into_iter().for_each(|v| add(GuideAxis::X, v));
                            y.into_iter().for_each(|v| add(GuideAxis::Y, v));
                        }
                        GridShape::Bands(bands) => {
                            let columns = matches!(grid, LayoutGrid::Columns { .. });
                            for b in bands {
                                let ends = if columns { [b.x, b.x + b.w] } else { [b.y, b.y + b.h] };
                                ends.into_iter().for_each(|v| add(if columns { GuideAxis::X } else { GuideAxis::Y }, v));
                            }
                        }
                    }
                }
            }
        }
        out
    }
}

fn no_guide() -> EditError {
    EditError::invalid("This guide no longer exists.")
}

fn check_guide(doc: &Document, page: NodeId, g: &Guide) -> EditResult {
    if !g.offset.is_finite() || g.offset.abs() > MAX_LENGTH {
        return Err(EditError::invalid("That place is too far away."));
    }
    if let Some(frame) = g.frame {
        if !holds_guides(layer(doc, frame)?) {
            return Err(EditError::invalid("Only frames can have guides of their own."));
        }
        if doc.page_of(frame) != Some(page) {
            return Err(EditError::invalid("This layer is on another page."));
        }
    }
    Ok(())
}

fn holds_guides(n: &Node) -> bool {
    n.kind.frame_props().is_some() || matches!(n.kind, NodeKind::Section)
}

fn check_frames(doc: &Document, ids: &[NodeId]) -> EditResult {
    for id in ids {
        if layer(doc, *id)?.kind.frame_props().is_none() {
            return Err(EditError::invalid("Only frames can have a layout grid."));
        }
    }
    Ok(())
}

fn check_grid(grid: &LayoutGrid) -> EditResult {
    let (numbers, count, color) = match grid {
        LayoutGrid::Grid { size, color } => ([*size, 0.], 1, color),
        LayoutGrid::Columns { count, gutter, offset, color } | LayoutGrid::Rows { count, gutter, offset, color } => ([*gutter, *offset], *count, color),
    };
    if numbers.iter().any(|v| !v.is_finite() || *v < 0. || *v > MAX_LENGTH) || ![color.r, color.g, color.b, color.a].iter().all(|v| v.is_finite()) {
        return Err(EditError::invalid("Use a number from 0 to 1000000."));
    }
    if matches!(grid, LayoutGrid::Grid { size, .. } if *size < 1.) {
        return Err(EditError::invalid("A grid needs a size of 1 or more."));
    }
    if !(1..=MAX_COUNT).contains(&count) {
        return Err(EditError::invalid(format!("Use 1 to {MAX_COUNT} columns or rows.")));
    }
    Ok(())
}

/// The ends of a guide in page coordinates. A guide of the page has none and gives the points
/// where it starts and ends within a very large area.
pub fn guide_line(doc: &Document, g: &Guide) -> Option<[Vec2; 2]> {
    match g.frame {
        Some(frame) => {
            let n = doc.get(frame)?;
            Some(frame_line(&doc.world_transform(frame), n.size, g.axis, g.offset))
        }
        None => Some(match g.axis {
            GuideAxis::X => [Vec2::new(g.offset, -MAX_LENGTH), Vec2::new(g.offset, MAX_LENGTH)],
            GuideAxis::Y => [Vec2::new(-MAX_LENGTH, g.offset), Vec2::new(MAX_LENGTH, g.offset)],
        }),
    }
}

fn frame_line(world: &Affine, size: Vec2, axis: GuideAxis, at: f32) -> [Vec2; 2] {
    let ends = match axis {
        GuideAxis::X => [Vec2::new(at, 0.), Vec2::new(at, size.y)],
        GuideAxis::Y => [Vec2::new(0., at), Vec2::new(size.x, at)],
    };
    ends.map(|p| world.apply(p))
}

/// `None` for lines in turned frames, which nothing can align with. The line of a page has no end, so
/// it adds nothing to what is drawn while snapping.
fn upright_line([a, b]: [Vec2; 2], axis: GuideAxis) -> Option<GuideLine> {
    let straight = |a: f32, b: f32| (a - b).abs() < 1e-3;
    let (axis, at, from, to) = match axis {
        GuideAxis::X if straight(a.x, b.x) => (Axis::Vertical, a.x, a.y, b.y),
        GuideAxis::Y if straight(a.y, b.y) => (Axis::Horizontal, a.y, a.x, b.x),
        _ => return None,
    };
    let (from, to) = (from.min(to), from.max(to));
    let endless = to - from >= MAX_LENGTH * 2.;
    at.is_finite().then_some(GuideLine { axis, at, from: if endless { f32::INFINITY } else { from }, to: if endless { f32::NEG_INFINITY } else { to } })
}

/// Where the columns, rows or lines of a grid are in a frame of this size. Empty when they do not fit.
pub fn grid_shape(grid: &LayoutGrid, size: Vec2) -> GridShape {
    let bands = |count: u32, gutter: f32, offset: f32, length: f32| -> Vec<(f32, f32)> {
        let n = count.min(MAX_COUNT) as f32;
        let each = (length - offset * 2. - gutter * (n - 1.)) / n;
        // Also false when a number is not finite.
        if !(each > 0. && each.is_finite()) {
            return Vec::new();
        }
        (0..count.min(MAX_COUNT)).map(|i| (offset + i as f32 * (each + gutter), each)).collect()
    };
    match *grid {
        LayoutGrid::Columns { count, gutter, offset, .. } => {
            GridShape::Bands(bands(count, gutter, offset, size.x).into_iter().map(|(x, w)| Rect::new(x, 0., w, size.y)).collect())
        }
        LayoutGrid::Rows { count, gutter, offset, .. } => {
            GridShape::Bands(bands(count, gutter, offset, size.y).into_iter().map(|(y, h)| Rect::new(0., y, size.x, h)).collect())
        }
        LayoutGrid::Grid { size: step, .. } => {
            let lines = |length: f32| -> Vec<f32> {
                let count = (length / step).ceil() - 1.;
                if !(1. ..=MAX_LINES).contains(&count) {
                    return Vec::new();
                }
                (1..=count as u32).map(|i| i as f32 * step).collect()
            };
            GridShape::Lines { x: lines(size.x), y: lines(size.y) }
        }
    }
}

#[cfg(test)]
mod tests {
    use vds_doc::Color;

    use super::super::testing::*;
    use super::*;
    use crate::canvas::{Drag, DragKind, Draw, Mods, Shape};

    fn guide(axis: GuideAxis, offset: f32, frame: Option<NodeId>) -> Guide {
        Guide { axis, offset, frame }
    }

    fn columns(count: u32, gutter: f32, offset: f32) -> LayoutGrid {
        LayoutGrid::Columns { count, gutter, offset, color: Color::rgb(255, 0, 0) }
    }

    const SNAP: Mods = Mods { keep_ratio: false, from_center: false, snap: true, step: false };

    /// Drags a layer and returns where it lands, with the lines shown.
    fn drop(e: &mut Editor, id: NodeId, by: (f32, f32)) -> ([f32; 4], Vec<GuideLine>) {
        let from = Vec2::new(world(e, id)[0] + 1., world(e, id)[1] + 1.);
        let mut d = Drag::begin(e, &[id], DragKind::Move, from, None).unwrap();
        let f = d.update(e, Vec2::new(from.x + by.0, from.y + by.1), SNAP, 5.);
        let at = world(e, id);
        d.cancel(e);
        (at, f.guides)
    }

    #[test]
    fn guides_can_be_added_moved_and_removed() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 0., 50., 50.);
        let a = one_step(&mut e, |e| e.add_guide(guide(GuideAxis::X, 30., None)).unwrap());
        let b = one_step(&mut e, |e| e.add_guide(guide(GuideAxis::Y, 10., Some(f))).unwrap());
        assert_eq!((a, b, e.guides(page).len()), (0, 1, 2));
        assert_eq!(guide_line(&e.doc, &e.guides(page)[1].guide), Some([Vec2::new(100., 10.), Vec2::new(150., 10.)]));
        one_step(&mut e, |e| {
            for x in [31., 32.] {
                e.preview_guide(a, guide(GuideAxis::X, x, None)).unwrap();
            }
            assert!(e.commit_live());
        });
        assert_eq!(e.guides(page)[0].guide.offset, 32.);
        one_step(&mut e, |e| e.set_guide(a, guide(GuideAxis::X, 5., Some(f))).unwrap());
        let doc = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(doc.guides, e.doc.guides);
        let copy = one_step(&mut e, |e| e.duplicate_page(page).unwrap());
        let copied = e.guides(copy)[0].guide.frame.unwrap();
        assert!(copied != f && e.doc.page_of(copied) == Some(copy));
        e.set_page(page).unwrap();
        one_step(&mut e, |e| e.remove_guides(&[0]).unwrap());
        assert_eq!(e.guides(page)[0].guide.axis, GuideAxis::Y);
        e.add_guide(guide(GuideAxis::X, 1., None)).unwrap();
        one_step(&mut e, |e| e.clear_guides(Some(f)).unwrap());
        assert_eq!(e.guides(page).len(), 1);
        one_step(&mut e, |e| e.clear_guides(None).unwrap());
        assert!(!e.doc.guides.contains_key(&page));
        let r = rect(&mut e, page, 0., 0., 5., 5.);
        refused(&mut e, |e| e.add_guide(guide(GuideAxis::X, f32::NAN, None)));
        refused(&mut e, |e| e.add_guide(guide(GuideAxis::X, 0., Some(r))));
        refused(&mut e, |e| e.add_guide(guide(GuideAxis::X, 0., Some(copied))));
        refused(&mut e, |e| e.set_guide(0, guide(GuideAxis::X, 0., None)));
        refused(&mut e, |e| e.preview_guide(0, guide(GuideAxis::X, 0., None)));
        refused(&mut e, |e| e.remove_guides(&[0]));
    }

    #[test]
    fn guides_of_a_removed_frame_come_back_with_it() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 50., 50.);
        e.add_guide(guide(GuideAxis::Y, 10., Some(f))).unwrap();
        e.delete(&[f]).unwrap();
        assert!(e.guides(page).is_empty());
        let doc = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert!(doc.guides.is_empty());
        e.undo().unwrap();
        assert_eq!(e.guides(page).len(), 1);
    }

    #[test]
    fn grids_can_be_managed_and_have_a_shape() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 40.);
        let r = rect(&mut e, page, 0., 0., 5., 5.);
        one_step(&mut e, |e| e.add_layout_grid(&[f], columns(4, 10., 5.)).unwrap());
        let GridShape::Bands(bands) = grid_shape(&e.layout_grids(f)[0], Vec2::new(100., 40.)) else { panic!() };
        assert_eq!((bands.len(), bands[0], bands[3]), (4, Rect::new(5., 0., 15., 40.), Rect::new(80., 0., 15., 40.)));
        let rows = LayoutGrid::Rows { count: 2, gutter: 0., offset: 0., color: Color::rgb(0, 0, 0) };
        one_step(&mut e, |e| e.set_layout_grid(&[f], 0, rows.clone()).unwrap());
        one_step(&mut e, |e| {
            e.preview_layout_grid(&[f], 0, columns(3, 0., 0.)).unwrap();
            e.preview_layout_grid(&[f], 0, columns(2, 0., 0.)).unwrap();
            e.commit_live();
        });
        assert_eq!(e.layout_grids(f), [columns(2, 0., 0.)]);
        let doc = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(doc.get(f), e.doc.get(f));
        one_step(&mut e, |e| e.remove_layout_grid(&[f], 0).unwrap());
        refused(&mut e, |e| e.add_layout_grid(&[f, r], rows));
        for bad in [columns(0, 0., 0.), columns(5000, 0., 0.), columns(2, f32::NAN, 0.), columns(2, 0., -1.)] {
            refused(&mut e, |e| e.add_layout_grid(&[f], bad));
        }
        let fine = |size| LayoutGrid::Grid { size, color: Color::rgb(0, 0, 0) };
        refused(&mut e, |e| e.add_layout_grid(&[f], fine(0.)));
        assert_eq!(grid_shape(&fine(40.), Vec2::new(100., 40.)), GridShape::Lines { x: vec![40., 80.], y: vec![] });
        for size in [0., -1., f32::NAN, 1e-9, f32::INFINITY] {
            assert_eq!(grid_shape(&fine(size), Vec2::new(100., 40.)), GridShape::Lines { x: vec![], y: vec![] });
        }
        assert_eq!(grid_shape(&columns(u32::MAX, 1., 0.), Vec2::new(10., 10.)), GridShape::Bands(vec![]));
        assert_eq!(grid_shape(&columns(0, 0., 0.), Vec2::new(10., 10.)), GridShape::Bands(vec![]));
    }

    #[test]
    fn drags_snap_to_guides_and_grids() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 20., 20.);
        e.add_guide(guide(GuideAxis::X, 60., None)).unwrap();
        let (at, lines) = drop(&mut e, a, (43., 200.4));
        assert_eq!(at, [40., 200., 20., 20.]);
        assert_eq!(lines, [GuideLine { axis: Axis::Vertical, at: 60., from: 200., to: 220. }]);
        e.aids.guides = false;
        assert_eq!(drop(&mut e, a, (43., 200.4)).0[0], 43.);
        // Lines of a frame count for what is in it.
        let f = frame(&mut e, page, 300., 300., 100., 100.);
        let inside = rect(&mut e, f, 3., 3., 10., 10.);
        e.add_layout_grid(&[f], columns(2, 10., 0.)).unwrap();
        assert_eq!(drop(&mut e, inside, (55., 8.)).0[0], 355.);
        assert_eq!(drop(&mut e, inside, (50., 8.)).0[0], 355.);
        e.aids.grids = false;
        assert_eq!(drop(&mut e, inside, (55., 8.)).0[0], 358.);
        e.aids = Aids::default();
        e.edit_nodes(&[f], |n| n.transform = Affine::translate(300., 300.) * Affine::rotate(0.3)).unwrap();
        assert!(e.snap_lines(&HashSet::from([f])).iter().all(|l| l.at == 60.));
    }

    #[test]
    fn drawing_snaps_to_a_grid() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 100.);
        e.add_layout_grid(&[f], LayoutGrid::Grid { size: 30., color: Color::rgb(0, 0, 0) }).unwrap();
        let mut d = Draw::begin(&e, Shape::Rectangle, Vec2::new(28., 31.), None);
        d.update(Vec2::new(62., 88.), SNAP, 4.);
        let id = d.finish(&mut e).unwrap().unwrap();
        assert_eq!(world(&e, id), [30., 30., 30., 60.]);
    }

    #[test]
    fn a_grid_style_ends_when_the_grid_changes() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 100.);
        e.add_layout_grid(&[f], columns(2, 0., 0.)).unwrap();
        e.create_style("Columns", StyleProperty::Grid, f).unwrap();
        one_step(&mut e, |e| e.set_layout_grid(&[f], 0, columns(3, 0., 0.)).unwrap());
        assert!(e.node(f).unwrap().style_refs.is_empty());
    }
}
