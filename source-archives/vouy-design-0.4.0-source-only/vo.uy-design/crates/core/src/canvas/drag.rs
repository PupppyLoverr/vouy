// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Moving, resizing and rotating layers with the pointer, as one undo step.

use vds_doc::{Affine, Command, Document, Node, NodeId, NodeKind, Rect, Vec2, enclosing_component, instance_component, would_nest_in_itself};
use vds_engine::layout;

use super::handles::{ResizeStart, RotateStart, resize, rotate_layers, shift};
use super::snap::{Lines, Targets};
use super::{Feedback, Grab, Handle, Mods, Slot, add, frame_around, frame_at, in_flow, inside_instance, slot_at, sub};
use crate::editor::{EditResult, Editor, top_layers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    Move,
    Handle(Grab),
}

impl From<Grab> for DragKind {
    fn from(grab: Grab) -> Self {
        Self::Handle(grab)
    }
}

enum Action {
    /// Each layer with the way from page coordinates to those of its parent.
    Move(Vec<(NodeId, Affine)>),
    Resize(ResizeStart, Handle),
    Rotate(RotateStart),
}

/// A drag in progress. The document shows a preview until [`Drag::finish`] or [`Drag::cancel`].
pub struct Drag {
    ids: Vec<NodeId>,
    action: Action,
    from: Vec2,
    at: Vec2,
    bounds: Rect,
    targets: Targets,
    live: bool,
}

impl Drag {
    /// Starts at the page point `at`. Locked layers and layers inside other
    /// dragged ones are left out; `None` when nothing remains. `view` is the
    /// visible page area, which limits alignment on crowded pages.
    pub fn begin(editor: &Editor, ids: &[NodeId], kind: impl Into<DragKind>, at: Vec2, view: Option<Rect>) -> Option<Self> {
        let doc = &editor.doc;
        let ids: Vec<NodeId> = top_layers(doc, editor.page(), ids).into_iter().filter(|id| !editor.is_locked(*id)).collect();
        let bounds = editor.bounds_of(&ids)?;
        if !finite(at) {
            return None;
        }
        let action = match kind.into() {
            DragKind::Move => {
                let to_parent = |id: &NodeId| Some((*id, doc.world_transform(doc.get(*id)?.parent?).invert()?));
                Action::Move(ids.iter().filter_map(to_parent).collect())
            }
            DragKind::Handle(Grab::Resize(handle)) => Action::Resize(ResizeStart::of(doc, &ids)?, handle),
            DragKind::Handle(Grab::Rotate(_)) => Action::Rotate(RotateStart::of(doc, &ids)?),
        };
        Some(Self { targets: Targets::around(doc, &ids, view).with_lines_around(editor, &ids), ids, action, from: at, at, bounds, live: false })
    }

    /// The layers that take part.
    pub fn layers(&self) -> &[NodeId] {
        &self.ids
    }

    /// Shows the drag with the pointer at the page point `at`. `threshold` is the snap distance in page units.
    pub fn update(&mut self, editor: &mut Editor, at: Vec2, mods: Mods, threshold: f32) -> Feedback {
        if !self.live {
            editor.commit_live();
            self.live = true;
        }
        if finite(at) {
            self.at = at;
        }
        let mut feedback = match &self.action {
            Action::Move(_) => self.show_move(editor, mods, threshold),
            Action::Resize(..) => self.show_resize(editor, mods, threshold),
            Action::Rotate(start) => {
                let angle = start.angle(self.from, self.at, mods.step);
                editor.preview(|doc, ed| rotate_layers(doc, ed, start, angle));
                Feedback::default()
            }
        };
        feedback.bounds = editor.bounds_of(&self.ids).unwrap_or(self.bounds);
        feedback
    }

    fn show_move(&self, editor: &mut Editor, mods: Mods, threshold: f32) -> Feedback {
        let Action::Move(layers) = &self.action else { return Feedback::default() };
        let mut d = sub(self.at, self.from);
        let across = !mods.step || d.x.abs() >= d.y.abs();
        let down = !mods.step || !across;
        if !across {
            d.x = 0.;
        }
        if !down {
            d.y = 0.;
        }
        let mut feedback = Feedback::default();
        let floating = self.ids.iter().any(|id| in_flow(&editor.doc, *id));
        if mods.snap && !floating && self.at != self.from {
            let lines = Lines { x: [across; 3], y: [down; 3], spacing: true };
            let moved = |d: Vec2| Rect { x: self.bounds.x + d.x, y: self.bounds.y + d.y, ..self.bounds };
            let hit = self.targets.snap(&moved(d), lines, threshold);
            d = add(d, hit.delta());
            if across && hit.x == Default::default() {
                d.x = (self.bounds.x + d.x).round() - self.bounds.x;
            }
            if down && hit.y == Default::default() {
                d.y = (self.bounds.y + d.y).round() - self.bounds.y;
            }
            (feedback.guides, feedback.spacing) = self.targets.show(&moved(d), lines, hit);
        }
        editor.preview(|doc, ed| shift(doc, ed, layers, d));
        if editor.pose().is_some() {
            return feedback;
        }
        let drop = Landing::at(editor, &self.ids, self.at);
        feedback.target = (!drop.enter.is_empty()).then_some(drop.frame);
        feedback.insertion = drop.slot.filter(|_| !drop.enter.is_empty() || !drop.reorder.is_empty()).map(|s| s.line);
        feedback
    }

    fn show_resize(&self, editor: &mut Editor, mods: Mods, threshold: f32) -> Feedback {
        let Action::Resize(start, handle) = &self.action else { return Feedback::default() };
        let (x, y) = (handle.moves_x(), handle.moves_y());
        // The side keeps its distance to the pointer instead of jumping under it.
        let mut p = add(handle.on(&start.corners()), sub(self.at, self.from));
        let mut hit = Default::default();
        let snaps = mods.snap && !mods.keep_ratio && start.is_upright() && self.at != self.from;
        if snaps {
            let lines = Lines { x: [x, false, false], y: [y, false, false], spacing: false };
            hit = self.targets.snap(&Rect::new(p.x, p.y, 0., 0.), lines, threshold);
            p = add(p, hit.delta());
            if x && hit.x == Default::default() {
                p.x = p.x.round();
            }
            if y && hit.y == Default::default() {
                p.y = p.y.round();
            }
        }
        editor.preview(|doc, ed| resize(doc, ed, start, *handle, p, mods.keep_ratio, mods.from_center));
        let mut feedback = Feedback::default();
        if let Some(b) = editor.bounds_of(&self.ids).filter(|_| snaps) {
            let ends = |on: bool, lo: f32, len: f32, p: f32| [on && (lo - p).abs() < 0.01, false, on && (lo + len - p).abs() < 0.01];
            let lines = Lines { x: ends(x, b.x, b.w, p.x), y: ends(y, b.y, b.h, p.y), spacing: false };
            (feedback.guides, feedback.spacing) = self.targets.show(&b, lines, hit);
        }
        feedback
    }

    /// Makes the preview one undo step and returns whether anything changed.
    /// Moved layers go into the frame under the pointer; in an auto layout
    /// frame they take the slot at the pointer.
    pub fn finish(self, editor: &mut Editor) -> EditResult<bool> {
        if !self.live {
            return Ok(false);
        }
        let flowing = self.ids.iter().any(|id| in_flow(&editor.doc, *id));
        let drop = match self.action {
            // While a moment of an animation is shown, a layer stays in its frame.
            Action::Move(_) if editor.pose().is_none() => Landing::at(editor, &self.ids, self.at),
            _ => return Ok(editor.commit_live()),
        };
        if drop.enter.is_empty() && !flowing {
            return Ok(editor.commit_live());
        }
        let worlds: Vec<(NodeId, Affine)> = self.ids.iter().map(|id| (*id, editor.doc.world_transform(*id))).collect();
        editor.cancel_live();
        if self.at == self.from {
            return Ok(false);
        }
        let (_, changed) = editor.transact(|doc, tx| {
            let mut holders: Vec<NodeId> = Vec::new();
            for id in &self.ids {
                let enters = drop.enter.contains(id);
                if !enters && !drop.reorder.contains(id) {
                    continue;
                }
                let Some(old) = doc.get(*id).and_then(|n| n.parent) else { continue };
                let index = drop.index_of(doc, *id);
                if !enters && doc.get(old).and_then(|p| p.children.iter().position(|c| c == id)) == Some(index) {
                    continue;
                }
                tx.cmd(doc, Command::Reparent { id: *id, parent: drop.frame, index })?;
                holders.push(old);
            }
            for holder in &mut holders {
                while let Some(up) = emptied(doc, *holder) {
                    tx.cmd(doc, Command::Remove { id: *holder })?;
                    *holder = up;
                }
            }
            for (id, world) in &worlds {
                let enters = drop.enter.contains(id);
                if !enters && in_flow(doc, *id) {
                    continue;
                }
                let Some(to_parent) = doc.get(*id).and_then(|n| n.parent).and_then(|p| doc.world_transform(p).invert()) else { continue };
                if let Some(n) = tx.ed.node(doc, *id) {
                    n.transform = to_parent * *world;
                    if enters {
                        n.layout_child.absolute = false;
                    }
                }
            }
            holders.push(drop.frame);
            holders.retain(|id| doc.get(*id).is_some());
            holders.dedup();
            for id in holders {
                layout::relayout_around(doc, &mut tx.ed, id);
            }
            for id in &self.ids {
                layout::relayout_up(doc, &mut tx.ed, *id);
            }
            Ok(())
        })?;
        Ok(changed)
    }

    /// Puts everything back.
    pub fn cancel(self, editor: &mut Editor) {
        if self.live {
            editor.cancel_live();
        }
    }
}

fn finite(p: Vec2) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

/// The parent of a group that lost its last layer.
fn emptied(doc: &Document, id: NodeId) -> Option<NodeId> {
    let n = doc.get(id)?;
    (n.children.is_empty() && matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp(_))).then_some(n.parent)?
}

/// What letting go of moved layers at a point does.
struct Landing {
    frame: NodeId,
    slot: Option<Slot>,
    /// Layers that move into `frame`.
    enter: Vec<NodeId>,
    /// Layers of the auto layout frame `frame` that get a new place in it.
    reorder: Vec<NodeId>,
}

impl Landing {
    fn at(editor: &Editor, ids: &[NodeId], p: Vec2) -> Self {
        let doc = &editor.doc;
        let frame = frame_at(doc, editor.page(), p, ids);
        let free: Vec<NodeId> = ids.iter().copied().filter(|id| !inside_instance(doc, *id) && !is_variant(doc, *id)).collect();
        let enter = free.iter().copied().filter(|id| frame_around(doc, *id) != Some(frame) && may_enter(doc, *id, frame)).collect();
        let reorder = free.iter().copied().filter(|id| in_flow(doc, *id) && doc.get(*id).and_then(|n| n.parent) == Some(frame)).collect();
        Self { frame, slot: slot_at(doc, frame, ids, p), enter, reorder }
    }

    /// The index for `id` in the frame, counted without `id` itself.
    fn index_of(&self, doc: &Document, id: NodeId) -> usize {
        let others: Vec<NodeId> = doc.get(self.frame).map(|n| n.children.iter().copied().filter(|c| *c != id).collect()).unwrap_or_default();
        self.slot.and_then(|s| s.before).and_then(|b| others.iter().position(|c| *c == b)).unwrap_or(others.len())
    }
}

fn is_variant(doc: &Document, id: NodeId) -> bool {
    let parent = doc.get(id).and_then(|n| n.parent).and_then(|p| doc.get(p));
    matches!(parent.map(|p| &p.kind), Some(NodeKind::ComponentSet(_)))
}

/// A component cannot hold itself or another main component.
fn may_enter(doc: &Document, id: NodeId, frame: NodeId) -> bool {
    if enclosing_component(doc, frame).is_none() {
        return true;
    }
    let mut ok = true;
    doc.walk(id, |n: &Node, _| {
        ok &= !matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_));
        ok &= instance_component(n).is_none_or(|c| !would_nest_in_itself(doc, c, Some(frame)));
    });
    ok
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::canvas::{Axis, GuideLine};
    use vds_doc::Sizing;

    const FREE: Mods = Mods { keep_ratio: false, from_center: false, snap: false, step: false };
    const SNAP: Mods = Mods { snap: true, ..FREE };

    fn drag(e: &mut Editor, ids: &[NodeId], kind: impl Into<DragKind>, from: Vec2, to: Vec2, mods: Mods) -> Feedback {
        let mut d = Drag::begin(e, ids, kind, from, None).unwrap();
        d.update(e, v((from.x + to.x) / 2., (from.y + to.y) / 2.), mods, 4.);
        let feedback = d.update(e, to, mods, 4.);
        assert!(d.finish(e).unwrap());
        assert!(!e.is_live());
        feedback
    }

    /// Runs `f`, then checks that one undo brings back the document and one redo the result.
    fn undoes(e: &mut Editor, f: impl FnOnce(&mut Editor)) {
        let before = text_of(e);
        f(e);
        let after = text_of(e);
        assert_ne!(before, after);
        e.undo().unwrap();
        assert_eq!(text_of(e), before);
        assert!(!e.can_undo());
        e.redo().unwrap();
        assert_eq!(text_of(e), after);
    }

    #[test]
    fn moves_a_layer_in_a_rotated_frame_with_the_pointer() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(0., 0., 400., 400.));
        e.doc.get_mut(frame).unwrap().transform = Affine::translate(300., 50.) * Affine::rotate(0.6);
        let id = put_rect(&mut e, frame, rect(50., 50., 40., 40.));
        let from = e.doc.world_transform(id).apply(v(20., 20.));
        undoes(&mut e, |e| {
            drag(e, &[id], DragKind::Move, from, add(from, v(30., 20.)), FREE);
            near(e.doc.world_transform(id).apply(v(20., 20.)), add(from, v(30., 20.)));
            assert_eq!(e.node(id).unwrap().parent, Some(frame));
        });
    }

    #[test]
    fn a_group_keeps_its_layers_and_follows_them() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (group, kids) = put_group(&mut e, page, &[rect(100., 100., 40., 40.), rect(200., 100., 40., 40.)]);
        undoes(&mut e, |e| {
            drag(e, &[kids[1]], DragKind::Move, v(210., 110.), v(310., 160.), FREE);
            near_rect(e.bounds(kids[0]).unwrap(), rect(100., 100., 40., 40.));
            near_rect(e.bounds(kids[1]).unwrap(), rect(300., 150., 40., 40.));
            near_rect(e.bounds(group).unwrap(), rect(100., 100., 240., 90.));
            assert_eq!(e.node(kids[1]).unwrap().parent, Some(group));
        });
    }

    #[test]
    fn dropping_in_a_frame_moves_the_layer_into_it_and_out_again() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let outer = put_frame(&mut e, page, rect(200., 0., 300., 300.));
        let inner = put_frame(&mut e, outer, rect(50., 50., 200., 200.));
        let id = put_rect(&mut e, page, rect(0., 0., 40., 40.));
        undoes(&mut e, |e| {
            let f = drag(e, &[id], DragKind::Move, v(10., 10.), v(300., 100.), FREE);
            assert_eq!(f.target, Some(inner));
            assert_eq!(e.node(id).unwrap().parent, Some(inner));
            near_rect(e.bounds(id).unwrap(), rect(290., 90., 40., 40.));
        });
        drag(&mut e, &[id], DragKind::Move, v(300., 100.), v(10., 400.), FREE);
        assert_eq!(e.node(id).unwrap().parent, Some(page));
        near_rect(e.bounds(id).unwrap(), rect(0., 390., 40., 40.));
        e.doc.get_mut(inner).unwrap().locked = true;
        drag(&mut e, &[id], DragKind::Move, v(10., 400.), v(300., 100.), FREE);
        assert_eq!(e.node(id).unwrap().parent, Some(outer));
    }

    #[test]
    fn a_frame_is_not_dropped_into_itself() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(0., 0., 300., 300.));
        let inner = put_frame(&mut e, frame, rect(50., 50., 200., 200.));
        drag(&mut e, &[frame, inner], DragKind::Move, v(100., 100.), v(120., 130.), FREE);
        assert_eq!(e.node(frame).unwrap().parent, Some(page));
        near_rect(e.bounds(inner).unwrap(), rect(70., 80., 200., 200.));
    }

    #[test]
    fn dragging_the_last_layers_out_of_a_group_removes_the_group() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(500., 0., 300., 300.));
        let (group, kids) = put_group(&mut e, page, &[rect(0., 0., 40., 40.), rect(60., 0., 40., 40.)]);
        undoes(&mut e, |e| {
            drag(e, &kids, DragKind::Move, v(10., 10.), v(610., 110.), FREE);
            assert!(e.doc.get(group).is_none());
            assert_eq!(e.node(frame).unwrap().children, kids);
            near_rect(e.bounds(kids[1]).unwrap(), rect(660., 100., 40., 40.));
        });
    }

    #[test]
    fn reorders_in_an_auto_layout_frame() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (frame, k) = put_row(&mut e, page, 100., 100., 4);
        undoes(&mut e, |e| {
            let f = drag(e, &[k[0], k[2]], DragKind::Move, v(120., 120.), v(290., 120.), FREE);
            assert_eq!(f.target, None);
            assert_eq!(f.insertion, Some([v(305., 110.), v(305., 150.)]));
            assert_eq!(e.node(frame).unwrap().children, [k[1], k[3], k[0], k[2]]);
            near_rect(e.bounds(k[1]).unwrap(), rect(110., 110., 40., 40.));
            near_rect(e.bounds(k[2]).unwrap(), rect(260., 110., 40., 40.));
        });
    }

    #[test]
    fn a_layer_let_go_on_its_own_slot_adds_no_step() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (_, k) = put_row(&mut e, page, 100., 100., 3);
        let before = text_of(&e);
        let mut d = Drag::begin(&e, &[k[1]], DragKind::Move, v(180., 130.), None).unwrap();
        d.update(&mut e, v(185., 135.), FREE, 4.);
        assert_ne!(text_of(&e), before);
        assert!(!d.finish(&mut e).unwrap());
        assert_eq!(text_of(&e), before);
        assert!(!e.can_undo());
    }

    #[test]
    fn enters_and_leaves_an_auto_layout_frame_at_the_pointer() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (frame, k) = put_row(&mut e, page, 100., 100., 2);
        let id = put_rect(&mut e, page, rect(500., 500., 40., 40.));
        undoes(&mut e, |e| {
            let f = drag(e, &[id], DragKind::Move, v(510., 510.), v(156., 120.), FREE);
            assert_eq!(f.target, Some(frame));
            assert_eq!(e.node(frame).unwrap().children, [k[0], id, k[1]]);
            assert_eq!(e.node(frame).unwrap().size.x, 160.);
            near_rect(e.bounds(id).unwrap(), rect(160., 110., 40., 40.));
        });
        drag(&mut e, &[id], DragKind::Move, v(170., 120.), v(600., 600.), FREE);
        assert_eq!(e.node(page).unwrap().children, [frame, id]);
        assert_eq!(e.node(frame).unwrap().size.x, 110.);
        near_rect(e.bounds(id).unwrap(), rect(590., 590., 40., 40.));
    }

    #[test]
    fn resizing_a_rotated_layer_keeps_the_opposite_corner() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put_rect(&mut e, page, rect(0., 0., 100., 60.));
        e.doc.get_mut(id).unwrap().transform = Affine::translate(200., 100.) * Affine::rotate(0.5);
        let world = e.doc.world_transform(id);
        undoes(&mut e, |e| {
            // The pointer grabs 3 units off the corner; the corner still moves by the same way.
            drag(e, &[id], Grab::Resize(Handle::NW), world.apply(v(3., 0.)), world.apply(v(23., 10.)), SNAP);
            near(e.node(id).unwrap().size, v(80., 50.));
            near(e.doc.world_transform(id).apply(v(80., 50.)), world.apply(v(100., 60.)));
        });
    }

    #[test]
    fn resizing_a_group_scales_what_is_inside() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (group, kids) = put_group(&mut e, page, &[rect(100., 100., 40., 40.), rect(200., 160., 40., 40.)]);
        undoes(&mut e, |e| {
            drag(e, &[group], Grab::Resize(Handle::SE), v(240., 200.), v(380., 300.), FREE);
            near_rect(e.bounds(kids[0]).unwrap(), rect(100., 100., 80., 80.));
            near_rect(e.bounds(kids[1]).unwrap(), rect(300., 220., 80., 80.));
        });
    }

    #[test]
    fn a_resized_child_of_an_auto_layout_frame_gets_a_fixed_size() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (frame, k) = put_row(&mut e, page, 0., 0., 2);
        e.doc.get_mut(k[0]).unwrap().layout_child.vertical = Sizing::Fill;
        undoes(&mut e, |e| {
            drag(e, &[k[0]], Grab::Resize(Handle::SE), v(50., 50.), v(80., 70.), FREE);
            assert_eq!(e.node(k[0]).unwrap().size, v(70., 60.));
            assert_eq!(e.node(k[0]).unwrap().layout_child.vertical, Sizing::Fixed);
            assert_eq!(e.bounds(k[1]).unwrap().x, 90.);
            assert_eq!(e.node(frame).unwrap().size, v(140., 80.));
        });
        drag(&mut e, &[frame], Grab::Resize(Handle::E), v(140., 20.), v(300., 20.), FREE);
        assert_eq!(e.node(frame).unwrap().size, v(300., 80.));
    }

    #[test]
    fn text_wraps_when_its_width_is_dragged() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put(&mut e, page, |id| Node::text(id, rect(0., 0., 1., 1.), "some words that wrap", Default::default()));
        settle_text(&mut e, id);
        let size = e.node(id).unwrap().size;
        drag(&mut e, &[id], Grab::Resize(Handle::E), v(size.x, 5.), v(size.x / 2., 5.), FREE);
        let n = e.node(id).unwrap();
        assert!(n.size.y > size.y * 1.5);
        assert!(matches!(&n.kind, NodeKind::Text(t) if t.auto_resize == vds_doc::TextAutoResize::Height));
    }

    fn settle_text(e: &mut Editor, id: NodeId) {
        let mut ed = vds_engine::edit::Edit::new();
        crate::editor::refit_text(&mut e.doc, &mut ed, id);
    }

    #[test]
    fn rotates_layers_of_different_parents_about_one_centre() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(100., 0., 100., 100.));
        let a = put_rect(&mut e, page, rect(0., 0., 20., 20.));
        let b = put_rect(&mut e, frame, rect(0., 0., 20., 20.));
        undoes(&mut e, |e| {
            drag(e, &[a, b], Grab::Rotate(Handle::NE), v(120., 10.), v(62., 90.), Mods { step: true, ..FREE });
            near_rect(e.bounds(a).unwrap(), rect(50., -50., 20., 20.));
            near_rect(e.bounds(b).unwrap(), rect(50., 50., 20., 20.));
        });
    }

    #[test]
    fn snapping_aligns_and_reports_the_line() {
        let mut e = Editor::blank("t");
        let page = e.page();
        put_rect(&mut e, page, rect(100., 0., 50., 50.));
        let id = put_rect(&mut e, page, rect(300.5, 200.25, 30., 30.));
        let f = drag(&mut e, &[id], DragKind::Move, v(310., 210.), v(112., 210.), SNAP);
        assert_eq!(f.guides, [GuideLine { axis: Axis::Vertical, at: 100., from: 0., to: 230. }]);
        assert_eq!(e.bounds(id).unwrap(), rect(100., 200., 30., 30.));
        assert_eq!(f.bounds, rect(100., 200., 30., 30.));
        let f = drag(&mut e, &[id], Grab::Resize(Handle::E), v(130., 215.), v(148., 215.), SNAP);
        assert_eq!(f.guides, [GuideLine { axis: Axis::Vertical, at: 150., from: 0., to: 230. }]);
        assert_eq!(e.bounds(id).unwrap().w, 50.);
    }

    #[test]
    fn a_stepped_move_stays_on_one_axis() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put_rect(&mut e, page, rect(0., 0., 30., 30.));
        drag(&mut e, &[id], DragKind::Move, v(0., 0.), v(50., 20.), Mods { step: true, ..SNAP });
        assert_eq!(e.bounds(id).unwrap(), rect(50., 0., 30., 30.));
        drag(&mut e, &[id], DragKind::Move, v(0., 0.), v(5., -20.), Mods { step: true, ..FREE });
        assert_eq!(e.bounds(id).unwrap(), rect(50., -20., 30., 30.));
    }

    #[test]
    fn cancelling_and_idle_drags_change_nothing() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put_rect(&mut e, page, rect(0.5, 0., 30., 30.));
        let before = text_of(&e);
        let mut d = Drag::begin(&e, &[id], DragKind::Move, v(0., 0.), None).unwrap();
        d.update(&mut e, v(40., 40.), SNAP, 4.);
        d.update(&mut e, v(f32::NAN, 0.), SNAP, 4.);
        d.cancel(&mut e);
        assert_eq!(text_of(&e), before);
        for kind in [DragKind::Move, Grab::Resize(Handle::W).into(), Grab::Rotate(Handle::NW).into()] {
            let mut d = Drag::begin(&e, &[id], kind, v(0., 0.), None).unwrap();
            d.update(&mut e, v(0., 0.), SNAP, 4.);
            assert!(!d.finish(&mut e).unwrap());
        }
        assert!(!Drag::begin(&e, &[id], DragKind::Move, v(0., 0.), None).unwrap().finish(&mut e).unwrap());
        assert_eq!(text_of(&e), before);
    }

    #[test]
    fn locked_layers_do_not_move() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(0., 0., 100., 100.));
        let id = put_rect(&mut e, frame, rect(0., 0., 30., 30.));
        e.doc.get_mut(frame).unwrap().locked = true;
        assert!(Drag::begin(&e, &[id], DragKind::Move, v(0., 0.), None).is_none());
        assert!(Drag::begin(&e, &[], DragKind::Move, v(0., 0.), None).is_none());
        assert!(Drag::begin(&e, &[page], DragKind::Move, v(0., 0.), None).is_none());
    }

    #[test]
    fn components_do_not_end_up_in_themselves_and_instances_keep_their_layers() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let main = put_frame(&mut e, page, rect(0., 0., 100., 100.));
        put_rect(&mut e, main, rect(10., 10., 20., 20.));
        let cmd = vds_doc::create_component(&mut e.doc, main);
        cmd.apply(&mut e.doc).unwrap();
        let cmd = vds_doc::create_instance(&mut e.doc, main, page, v(300., 0.));
        cmd.apply(&mut e.doc).unwrap();
        let instance = *e.node(page).unwrap().children.last().unwrap();
        let copy = e.node(instance).unwrap().children[0];
        drag(&mut e, &[instance], DragKind::Move, v(305., 5.), v(50., 50.), FREE);
        assert_eq!(e.node(instance).unwrap().parent, Some(page));
        drag(&mut e, &[copy], DragKind::Move, v(60., 60.), v(500., 500.), FREE);
        assert_eq!(e.node(copy).unwrap().parent, Some(instance));
    }
}
