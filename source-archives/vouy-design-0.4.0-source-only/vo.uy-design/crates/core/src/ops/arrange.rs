// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Position, size, alignment and auto layout.

use std::collections::HashSet;

use vds_doc::{Affine, AutoLayout, Document, FrameProps, LayoutAlign, LayoutDirection, Node, NodeId, NodeKind, Rect, Sizing, TextAutoResize, Vec2};
use vds_engine::edit::{Edit, Tx};
use vds_engine::{apply_resize, layout};

use super::layers::{apply_order, reordered, wrap};
use super::*;
use crate::editor::{EditError, EditResult, Editor, edit_each, node_bounds, refit_text};

const MIN_SIZE: f32 = 0.01;
const MAX_LENGTH: f32 = 1e6;
const DEFAULT_GAP: f32 = 10.;
const SAME: f32 = 0.5;

/// Where a layer sits: its box before rotation, relative to its parent, and
/// the rotation about the centre of that box in degrees, clockwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub w: Option<f32>,
    pub h: Option<f32>,
    pub rotation: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    pub(super) fn span(self, r: &Rect) -> (f32, f32) {
        match self {
            Axis::Horizontal => (r.x, r.w),
            Axis::Vertical => (r.y, r.h),
        }
    }

    pub(super) fn vec(self, along: f32) -> Vec2 {
        match self {
            Axis::Horizontal => Vec2::new(along, 0.),
            Axis::Vertical => Vec2::new(0., along),
        }
    }
}

impl Editor {
    /// Sets the given parts of the placement of every layer.
    pub fn place(&mut self, ids: &[NodeId], p: Placement) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            let parts = [p.x, p.y, p.w, p.h, p.rotation];
            if parts.iter().flatten().any(|v| !v.is_finite() || v.abs() > MAX_LENGTH) {
                return Err(EditError::invalid("That number is too large."));
            }
            if [p.w, p.h].iter().flatten().any(|v| *v < 0.) {
                return Err(EditError::invalid("A size cannot be negative."));
            }
            ids.iter().for_each(|id| place_in(doc, &mut tx.ed, *id, &p));
            Ok(())
        })?;
        Ok(())
    }

    pub fn position_of(&self, id: NodeId) -> EditResult<Placement> {
        Ok(placement(layer(&self.doc, id)?))
    }

    /// Moves layers on the page. In an auto layout they change places with their neighbours instead.
    pub fn nudge(&mut self, ids: &[NodeId], dx: f32, dy: f32) -> EditResult {
        self.transact(|doc, tx| {
            check_finite(&[dx, dy])?;
            let (flowing, free): (Vec<_>, Vec<_>) = top_level(doc, ids)?.into_iter().partition(|id| in_flow(doc, *id));
            check_movable(doc, &flowing)?;
            let moving: HashSet<NodeId> = flowing.iter().copied().collect();
            let mut parents = Vec::new();
            for id in &flowing {
                push_new(&mut parents, parent_of(doc, *id)?);
            }
            for p in &parents {
                let n = get(doc, *p)?;
                let along = match auto_layout_of(n).map(|al| al.direction) {
                    Some(LayoutDirection::Vertical) => dy,
                    _ => dx,
                };
                if along == 0. {
                    continue;
                }
                let step = if along > 0. { ZMove::Forward } else { ZMove::Backward };
                let slots: Vec<NodeId> = flow_children(doc, n);
                let wanted = fill_slots(&n.children, &slots, &reordered(&slots, &moving, step));
                apply_order(doc, tx, *p, &wanted)?;
            }
            let moves: Vec<(NodeId, Vec2)> = free.into_iter().map(|id| (id, Vec2::new(dx, dy))).collect();
            shift(doc, &mut tx.ed, &moves);
            relayout(doc, &mut tx.ed, &parents);
            Ok(())
        })?;
        Ok(())
    }

    /// Lines layers up with the box around them. A single layer lines up with the frame it is in.
    pub fn align(&mut self, ids: &[NodeId], align: Align) -> EditResult {
        self.transact(|doc, tx| {
            let tops = top_level(doc, ids)?;
            let target = match tops.as_slice() {
                [only] => {
                    let holds = |n: &&Node| n.kind.frame_props().is_some() || matches!(n.kind, NodeKind::Section);
                    ancestors(doc, *only).find(holds).and_then(|n| node_bounds(doc, n.id))
                }
                many => many.iter().filter_map(|id| node_bounds(doc, *id)).reduce(|a, b| a.union(&b)),
            };
            let Some(target) = target else { return Ok(()) };
            let moves: Vec<(NodeId, Vec2)> = tops
                .iter()
                .filter_map(|id| {
                    let r = node_bounds(doc, *id)?;
                    let (axis, part) = match align {
                        Align::Left => (Axis::Horizontal, 0.),
                        Align::CenterX => (Axis::Horizontal, 0.5),
                        Align::Right => (Axis::Horizontal, 1.),
                        Align::Top => (Axis::Vertical, 0.),
                        Align::CenterY => (Axis::Vertical, 0.5),
                        Align::Bottom => (Axis::Vertical, 1.),
                    };
                    let ((at, len), (to, room)) = (axis.span(&r), axis.span(&target));
                    Some((*id, axis.vec(to - at + (room - len) * part)))
                })
                .collect();
            shift(doc, &mut tx.ed, &moves);
            Ok(())
        })?;
        Ok(())
    }

    /// Makes the gaps between three or more layers equal without moving the outer edges.
    pub fn distribute(&mut self, ids: &[NodeId], axis: Axis) -> EditResult {
        if ids.is_empty() {
            return Ok(());
        }
        self.transact(|doc, tx| {
            let mut items: Vec<(NodeId, (f32, f32))> =
                top_level(doc, ids)?.into_iter().filter_map(|id| Some((id, axis.span(&node_bounds(doc, id)?)))).collect();
            if items.len() < 3 {
                return Err(EditError::invalid("Select three or more layers to distribute."));
            }
            items.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
            let first = items[0].1.0;
            let last = items.iter().map(|(_, (at, len))| at + len).fold(f32::MIN, f32::max);
            let filled: f32 = items.iter().map(|(_, (_, len))| len).sum();
            let gap = (last - first - filled) / (items.len() - 1) as f32;
            let mut at = first;
            let mut moves = Vec::new();
            for (id, (from, len)) in items {
                moves.push((id, axis.vec(at - from)));
                at += len + gap;
            }
            shift(doc, &mut tx.ed, &moves);
            Ok(())
        })?;
        Ok(())
    }

    /// Mirrors layers about their common centre: left and right for `Horizontal`, top and bottom for `Vertical`.
    pub fn flip(&mut self, ids: &[NodeId], axis: Axis) -> EditResult {
        let mirror = match axis {
            Axis::Horizontal => Affine::scale(-1., 1.),
            Axis::Vertical => Affine::scale(1., -1.),
        };
        self.turn(ids, mirror)
    }

    /// Rotates layers clockwise about their common centre.
    pub fn rotate(&mut self, ids: &[NodeId], degrees: f32) -> EditResult {
        check_finite(&[degrees])?;
        if degrees % 360. == 0. {
            return check_layers(&self.doc, ids);
        }
        self.turn(ids, rotation(degrees))
    }

    fn turn(&mut self, ids: &[NodeId], turn: Affine) -> EditResult {
        self.transact(|doc, tx| {
            let tops = top_level(doc, ids)?;
            let Some(area) = tops.iter().filter_map(|id| node_bounds(doc, *id)).reduce(|a, b| a.union(&b)) else {
                return Ok(());
            };
            let c = center(&area);
            let about = Affine::translate(c.x, c.y) * turn * Affine::translate(-c.x, -c.y);
            let mut places = Vec::new();
            for id in &tops {
                places.push((*id, page_inverse(doc, parent_of(doc, *id)?)? * about * doc.world_transform(*id)));
            }
            for (id, transform) in places {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.transform = transform;
                }
            }
            tops.iter().for_each(|id| layout::relayout_up(doc, &mut tx.ed, *id));
            Ok(())
        })?;
        Ok(())
    }

    /// Turns auto layout of a frame on, changes it or turns it off. When a frame gets
    /// `AutoLayout::default()` and had none, the settings come from how its layers are arranged.
    pub fn set_auto_layout(&mut self, id: NodeId, auto: Option<AutoLayout>) -> EditResult {
        self.transact(|doc, tx| {
            let n = layer(doc, id)?;
            let Some(frame) = n.kind.frame_props() else {
                return Err(EditError::invalid("Only frames can have an auto layout."));
            };
            if let Some(al) = &auto {
                check_finite(&al.padding)?;
                check_finite(&[al.item_spacing, al.counter_spacing])?;
            }
            let fixed_order = is_instance(n) || in_instance(doc, id);
            let auto = if frame.auto_layout.is_none() && auto == Some(AutoLayout::default()) {
                let (al, order) = infer(doc, n);
                if !fixed_order {
                    apply_order(doc, tx, id, &order)?;
                }
                Some(al)
            } else {
                auto.map(|al| AutoLayout { padding: al.padding.map(|p| p.max(0.)), ..al })
            };
            set_layout(doc, tx, id, auto);
            Ok(())
        })?;
        Ok(())
    }

    /// Sets how layers get their width and their height: from their content, from the auto layout
    /// around them, or by hand. A frame hugs with its auto layout, a text with its lines.
    pub fn set_sizing(&mut self, ids: &[NodeId], width: Option<Sizing>, height: Option<Sizing>) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            for (across, sizing) in [(true, width), (false, height)] {
                let Some(sizing) = sizing else { continue };
                for id in ids {
                    size_by(doc, &mut tx.ed, *id, across, sizing)?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Puts layers into a new frame with an auto layout that keeps their arrangement.
    pub fn wrap_in_auto_layout(&mut self, ids: &[NodeId]) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let id = wrap(doc, tx, ids, NodeKind::Frame(FrameProps::default()))?;
            let (al, order) = infer(doc, get(doc, id)?);
            apply_order(doc, tx, id, &order)?;
            set_layout(doc, tx, id, Some(al));
            Ok(id)
        })
    }
}

pub(super) fn placement(n: &Node) -> Placement {
    let b = Upright::of(n);
    let degrees = (b.rotation.to_degrees() * 1000.).round() / 1000.;
    Placement { x: Some(b.x), y: Some(b.y), w: Some(b.w), h: Some(b.h), rotation: Some(degrees) }
}

pub(super) fn check_finite(values: &[f32]) -> EditResult {
    match values.iter().all(|v| v.is_finite() && v.abs() <= MAX_LENGTH) {
        true => Ok(()),
        false => Err(EditError::invalid("That number is too large.")),
    }
}

fn set_layout(doc: &mut Document, tx: &mut Tx, id: NodeId, auto: Option<AutoLayout>) {
    if let Some(f) = tx.ed.node(doc, id).and_then(|n| n.kind.frame_props_mut()) {
        f.auto_layout = auto;
    }
    layout::relayout_around(doc, &mut tx.ed, id);
}

/// Sets how a layer gets its width (`across`) or its height.
pub(super) fn size_by(doc: &mut Document, ed: &mut Edit, id: NodeId, across: bool, sizing: Sizing) -> EditResult {
    let n = layer(doc, id)?;
    let parent = n.parent.and_then(|p| doc.get(p)).and_then(auto_layout_of);
    if sizing == Sizing::Fill && (parent.is_none() || n.layout_child.absolute) {
        return Err(EditError::invalid(format!("Layer {} is not in an auto layout, so it cannot fill.", id.0)));
    }
    if sizing == Sizing::Hug && auto_layout_of(n).is_none() && !matches!(n.kind, NodeKind::Text(_)) {
        return Err(EditError::invalid(format!("Layer {} has no auto layout and no text, so there is nothing to hug.", id.0)));
    }
    let along = parent.is_some_and(|al| (al.direction == LayoutDirection::Horizontal) == across);
    edit_each(doc, ed, &[id], &mut |n| {
        let child = &mut n.layout_child;
        *if across { &mut child.horizontal } else { &mut child.vertical } = sizing;
        if along && sizing != Sizing::Fill {
            child.grow = 0.;
        }
        if let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
            let side = if (al.direction == LayoutDirection::Horizontal) == across { &mut al.primary_sizing } else { &mut al.counter_sizing };
            *side = if sizing == Sizing::Hug { Sizing::Hug } else { Sizing::Fixed };
        }
        if let NodeKind::Text(t) = &mut n.kind {
            t.auto_resize = match (across, sizing, t.auto_resize) {
                (true, Sizing::Hug, _) => TextAutoResize::WidthAndHeight,
                (true, _, TextAutoResize::WidthAndHeight) => TextAutoResize::Height,
                (false, Sizing::Hug, TextAutoResize::None | TextAutoResize::Truncate) => TextAutoResize::Height,
                (false, Sizing::Fixed | Sizing::Fill, TextAutoResize::WidthAndHeight | TextAutoResize::Height) => TextAutoResize::None,
                (_, _, mode) => mode,
            };
        }
    });
    Ok(())
}

/// A quarter turn keeps exact numbers.
fn rotation(degrees: f32) -> Affine {
    let turn = |a, b, c, d| Affine { a, b, c, d, tx: 0., ty: 0. };
    match degrees.rem_euclid(360.) {
        90. => turn(0., 1., -1., 0.),
        180. => turn(-1., 0., 0., -1.),
        270. => turn(0., -1., 1., 0.),
        d => Affine::rotate(d.to_radians()),
    }
}

/// Moves layers by distances on the page, then lays out what surrounds them.
pub(super) fn shift(doc: &mut Document, ed: &mut Edit, moves: &[(NodeId, Vec2)]) {
    let local: Vec<(NodeId, Vec2)> =
        moves.iter().filter(|(_, d)| d.x.abs() > 1e-4 || d.y.abs() > 1e-4).map(|(id, d)| (*id, delta_in_parent(doc, *id, *d))).collect();
    for (id, d) in &local {
        if let Some(n) = ed.node(doc, *id) {
            n.transform.tx += d.x;
            n.transform.ty += d.y;
        }
    }
    local.iter().for_each(|(id, _)| layout::relayout_up(doc, ed, *id));
}

/// The box of a layer as it would be without its rotation.
#[derive(Clone, Copy)]
struct Upright {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: Vec2,
    rotation: f32,
}

impl Upright {
    fn of(n: &Node) -> Self {
        let t = n.transform;
        let scale = Vec2::new(t.a.hypot(t.b), t.c.hypot(t.d));
        let mirrored = t.a * t.d - t.b * t.c < 0.;
        let rotation = if mirrored { (-t.b).atan2(-t.a) } else { t.b.atan2(t.a) };
        let (w, h) = (n.size.x * scale.x, n.size.y * scale.y);
        let c = t.apply(Vec2::new(n.size.x / 2., n.size.y / 2.));
        Self { x: c.x - w / 2., y: c.y - h / 2., w, h, scale, rotation: if rotation == 0. { 0. } else { rotation } }
    }
}

/// Moves `n` so that its box before rotation starts at `x`, `y`.
fn anchor(n: &mut Node, x: f32, y: f32) {
    let now = Upright::of(n);
    for (at, from, to) in [(&mut n.transform.tx, now.x, x), (&mut n.transform.ty, now.y, y)] {
        if (to - from).abs() > 1e-4 {
            *at += to - from;
        }
    }
}

/// Places one layer through `ed` and lays out what surrounds it. For live previews.
pub fn place_in(doc: &mut Document, ed: &mut Edit, id: NodeId, p: &Placement) {
    let Some(n) = doc.get(id).filter(|n| !matches!(n.kind, NodeKind::Page { .. })) else { return };
    let given = |v: Option<f32>| v.filter(|v| v.is_finite());
    let now = Upright::of(n);
    let (x, y) = (given(p.x).unwrap_or(now.x), given(p.y).unwrap_or(now.y));
    let limits = n.layout_child;
    let least = |min: Option<f32>, flat: bool| min.unwrap_or(0.).max(if flat { 0. } else { MIN_SIZE });
    let flat = matches!(n.kind, NodeKind::Line);
    let resized = |v: Option<f32>, now: f32, scale: f32, min: f32, max: Option<f32>| {
        given(v).filter(|v| (v - now).abs() > 1e-3 && scale > 1e-6).map(|v| (v / scale).min(max.unwrap_or(f32::INFINITY)).max(min))
    };
    let w = resized(p.w, now.w, now.scale.x, least(limits.min_w, flat), limits.max_w);
    let h = resized(p.h, now.h, now.scale.y, least(limits.min_h, flat), limits.max_h);
    if w.is_some() || h.is_some() {
        let text_mode = match &n.kind {
            NodeKind::Text(t) => Some(match t.auto_resize {
                TextAutoResize::Truncate => TextAutoResize::Truncate,
                _ if h.is_some() => TextAutoResize::None,
                TextAutoResize::WidthAndHeight => TextAutoResize::Height,
                mode => mode,
            }),
            _ => None,
        };
        let size = Vec2::new(w.unwrap_or(n.size.x), h.unwrap_or(n.size.y));
        let transform = n.transform;
        fix_sizing(doc, ed, id, w.is_some(), h.is_some());
        apply_resize(doc, ed, id, size, transform, false);
        if let (Some(mode), Some(NodeKind::Text(t))) = (text_mode, ed.node(doc, id).map(|n| &mut n.kind)) {
            t.auto_resize = mode;
        }
        refit_text(doc, ed, id);
    }
    if let Some(n) = ed.node(doc, id) {
        if let Some(degrees) = given(p.rotation)
            && (degrees - now.rotation.to_degrees()).abs() > 1e-3
        {
            let back = n.transform * Affine::translate(n.size.x / 2., n.size.y / 2.);
            let turn = Affine { tx: 0., ty: 0., ..rotation(degrees) * Affine::rotate(-now.rotation) * back };
            n.transform = turn;
        }
        anchor(n, x, y);
    }
    layout::relayout_up(doc, ed, id);
}

/// Stops a layer from hugging or filling along the directions in which it gets a size by hand.
pub fn fix_sizing(doc: &mut Document, ed: &mut Edit, id: NodeId, width: bool, height: bool) {
    let Some(n) = doc.get(id) else { return };
    let grows_across = n.parent.and_then(|p| doc.get(p)).and_then(auto_layout_of).map(|al| al.direction == LayoutDirection::Horizontal);
    let before = (auto_layout_of(n).copied(), n.layout_child);
    let (mut auto, mut child) = before;
    if let Some(al) = &mut auto {
        let across = al.direction == LayoutDirection::Horizontal;
        if if across { width } else { height } {
            al.primary_sizing = Sizing::Fixed;
        }
        if if across { height } else { width } {
            al.counter_sizing = Sizing::Fixed;
        }
    }
    if width {
        child.horizontal = Sizing::Fixed;
    }
    if height {
        child.vertical = Sizing::Fixed;
    }
    if grows_across.is_some_and(|across| if across { width } else { height }) {
        child.grow = 0.;
    }
    if (auto, child) != before
        && let Some(n) = ed.node(doc, id)
    {
        n.layout_child = child;
        if let Some(f) = n.kind.frame_props_mut() {
            f.auto_layout = auto;
        }
    }
}

fn flow_children(doc: &Document, n: &Node) -> Vec<NodeId> {
    n.children.iter().copied().filter(|c| doc.get(*c).is_some_and(|c| c.visible && !c.layout_child.absolute)).collect()
}

/// `all` with the ids in `slots` replaced, in turn, by `order`.
fn fill_slots(all: &[NodeId], slots: &[NodeId], order: &[NodeId]) -> Vec<NodeId> {
    let slots: HashSet<&NodeId> = slots.iter().collect();
    let mut order = order.iter();
    all.iter().map(|id| if slots.contains(id) { *order.next().unwrap_or(id) } else { *id }).collect()
}

/// An auto layout that keeps the layers of a frame about where they are, and the order of its children for it.
fn infer(doc: &Document, frame: &Node) -> (AutoLayout, Vec<NodeId>) {
    let slots = flow_children(doc, frame);
    let mut items: Vec<(NodeId, Rect)> = slots.iter().filter_map(|c| Some((*c, box_in_parent(doc.get(*c)?)))).collect();
    let Some(area) = items.iter().map(|i| i.1).reduce(|a, b| a.union(&b)) else {
        let direction = if frame.size.y > frame.size.x { LayoutDirection::Vertical } else { LayoutDirection::Horizontal };
        let al = AutoLayout { direction, item_spacing: DEFAULT_GAP, counter_spacing: DEFAULT_GAP, padding: [DEFAULT_GAP; 4], ..Default::default() };
        return (al, frame.children.clone());
    };
    let axis = main_axis(&mut items, frame);
    items.sort_by(|a, b| axis.span(&a.1).0.total_cmp(&axis.span(&b.1).0));
    let gaps: Vec<f32> = items
        .windows(2)
        .map(|w| {
            let ((at, len), (next, _)) = (axis.span(&w[0].1), axis.span(&w[1].1));
            next - at - len
        })
        .collect();
    let item_spacing = if gaps.is_empty() {
        DEFAULT_GAP
    } else {
        let mean = gaps.iter().sum::<f32>() / gaps.len() as f32;
        if gaps.iter().all(|g| (g - mean).abs() < 0.01) { mean.max(0.) } else { mean.round().max(0.) }
    };
    let (direction, across) = match axis {
        Axis::Horizontal => (LayoutDirection::Horizontal, Axis::Vertical),
        Axis::Vertical => (LayoutDirection::Vertical, Axis::Horizontal),
    };
    let lined_up = |part: f32| {
        let at = |r: &Rect| across.span(r).0 + across.span(r).1 * part;
        items.iter().all(|i| (at(&i.1) - at(&items[0].1)).abs() < SAME)
    };
    let counter_align = match () {
        _ if lined_up(0.) => LayoutAlign::Start,
        _ if lined_up(0.5) => LayoutAlign::Center,
        _ if lined_up(1.) => LayoutAlign::End,
        _ => LayoutAlign::Start,
    };
    let bounds = frame.local_bounds();
    let margins = |axis: Axis, exact: bool| {
        let ((at, len), (_, room)) = (axis.span(&area), axis.span(&bounds));
        let (before, after) = (at.max(0.), (room - at - len).max(0.));
        let hugs = (before - after).abs() < SAME;
        (before, if exact || hugs { after } else { after.min(before) }, if hugs { Sizing::Hug } else { Sizing::Fixed })
    };
    let main = margins(axis, false);
    let cross = margins(across, counter_align != LayoutAlign::Start);
    let (h, v) = if axis == Axis::Horizontal { (main, cross) } else { (cross, main) };
    let al = AutoLayout {
        direction,
        item_spacing,
        counter_spacing: item_spacing,
        padding: [v.0, h.1, v.1, h.0],
        counter_align,
        primary_sizing: main.2,
        counter_sizing: cross.2,
        ..Default::default()
    };
    let order: Vec<NodeId> = items.iter().map(|i| i.0).collect();
    (al, fill_slots(&frame.children, &slots, &order))
}

/// The direction in which the layers follow each other.
fn main_axis(items: &mut [(NodeId, Rect)], frame: &Node) -> Axis {
    if items.len() < 2 {
        return if frame.size.y > frame.size.x { Axis::Vertical } else { Axis::Horizontal };
    }
    let mut apart = |axis: Axis| {
        items.sort_by(|a, b| axis.span(&a.1).0.total_cmp(&axis.span(&b.1).0));
        items.windows(2).all(|w| axis.span(&w[0].1).0 + axis.span(&w[0].1).1 <= axis.span(&w[1].1).0 + SAME)
    };
    let (row, column) = (apart(Axis::Horizontal), apart(Axis::Vertical));
    if row != column {
        return if row { Axis::Horizontal } else { Axis::Vertical };
    }
    let spread = |axis: Axis| {
        let middle = |r: &Rect| axis.span(r).0 + axis.span(r).1 / 2.;
        let (low, high) = items.iter().map(|i| middle(&i.1)).fold((f32::MAX, f32::MIN), |(l, h), m| (l.min(m), h.max(m)));
        high - low
    };
    if spread(Axis::Horizontal) >= spread(Axis::Vertical) { Axis::Horizontal } else { Axis::Vertical }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::Constraint;

    fn near(a: Option<f32>, b: f32) -> bool {
        (a.unwrap() - b).abs() < 0.01
    }

    fn auto(e: &Editor, id: NodeId) -> AutoLayout {
        *auto_layout_of(e.node(id).unwrap()).unwrap()
    }

    #[test]
    fn what_is_placed_reads_back() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 10., 20., 30., 40.);
        let p = Placement { x: Some(5.), y: Some(-6.), w: Some(70.), h: Some(8.), rotation: Some(33.) };
        one_step(&mut e, |e| e.place(&[r], p).unwrap());
        let q = e.position_of(r).unwrap();
        assert!(near(q.x, 5.) && near(q.y, -6.) && near(q.w, 70.) && near(q.h, 8.) && near(q.rotation, 33.), "{q:?}");
        let state = e.state();
        e.place(&[r], q).unwrap();
        assert_eq!(e.state(), state);
        e.place(&[r], Placement::default()).unwrap();
        assert_eq!(e.state(), state);
    }

    #[test]
    fn rotation_turns_about_the_centre() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 40., 20.);
        e.place(&[r], Placement { rotation: Some(90.), ..Default::default() }).unwrap();
        assert_eq!(world(&e, r), [10., -10., 20., 40.]);
        let q = e.position_of(r).unwrap();
        assert!(near(q.x, 0.) && near(q.y, 0.) && near(q.rotation, 90.));
        e.place(&[r], Placement { w: Some(80.), ..Default::default() }).unwrap();
        let q = e.position_of(r).unwrap();
        assert!(near(q.x, 0.) && near(q.y, 0.) && near(q.w, 80.));
        e.place(&[r], Placement { rotation: Some(0.), ..Default::default() }).unwrap();
        assert_eq!(world(&e, r), [0., 0., 80., 20.]);
    }

    #[test]
    fn mirrored_and_scaled_layers_keep_their_look() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 40., 20.);
        e.flip(&[r], Axis::Horizontal).unwrap();
        assert_eq!(world(&e, r), [0., 0., 40., 20.]);
        assert!(near(e.position_of(r).unwrap().rotation, 0.));
        e.place(&[r], Placement { rotation: Some(90.), ..Default::default() }).unwrap();
        let t = e.node(r).unwrap().transform;
        assert!(t.a * t.d - t.b * t.c < 0.);
        assert!(near(e.position_of(r).unwrap().rotation, 90.));
        let s = rect(&mut e, page, 0., 0., 10., 10.);
        e.edit_nodes(&[s], |n| n.transform = Affine::scale(2., 3.)).unwrap();
        e.place(&[s], Placement { w: Some(50.), ..Default::default() }).unwrap();
        assert_eq!(world(&e, s), [0., 0., 50., 30.]);
    }

    #[test]
    fn bad_numbers_are_refused() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 40., 20.);
        refused(&mut e, |e| e.place(&[r], Placement { x: Some(f32::NAN), ..Default::default() }));
        refused(&mut e, |e| e.place(&[r], Placement { w: Some(-1.), ..Default::default() }));
        refused(&mut e, |e| e.nudge(&[r], f32::INFINITY, 0.));
        refused(&mut e, |e| e.rotate(&[r], f32::NAN));
        assert!(e.place(&[page], Placement::default()).is_err());
        assert!(e.position_of(NodeId(99)).is_err());
        e.place(&[r], Placement { w: Some(0.), ..Default::default() }).unwrap();
        assert!(e.node(r).unwrap().size.x > 0.);
    }

    #[test]
    fn a_line_stays_flat() {
        let mut e = editor();
        let page = e.page();
        let mut line = Node::new(NodeId(0), NodeKind::Line);
        line.size = Vec2::new(50., 0.);
        let l = e.insert(line, page, None).unwrap();
        e.place(&[l], Placement { w: Some(80.), h: Some(0.), rotation: Some(45.), ..Default::default() }).unwrap();
        assert_eq!(e.node(l).unwrap().size, Vec2::new(80., 0.));
    }

    #[test]
    fn a_text_width_wraps_the_text() {
        let mut e = editor();
        let page = e.page();
        let t = text(&mut e, page, "one two three four");
        let line = e.node(t).unwrap().size;
        e.place(&[t], Placement { w: Some(line.x / 2.), ..Default::default() }).unwrap();
        let n = e.node(t).unwrap();
        assert!(n.size.y > line.y);
        assert!(matches!(&n.kind, NodeKind::Text(t) if t.auto_resize == TextAutoResize::Height));
        e.place(&[t], Placement { h: Some(300.), ..Default::default() }).unwrap();
        assert_eq!(e.node(t).unwrap().size.y, 300.);
    }

    #[test]
    fn a_width_ends_hugging_and_filling() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 50.);
        let r = rect(&mut e, f, 0., 0., 20., 20.);
        let al = AutoLayout { primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() };
        e.set_auto_layout(f, Some(al)).unwrap();
        assert_eq!(world(&e, f), [0., 0., 20., 20.]);
        e.place(&[f], Placement { w: Some(200.), ..Default::default() }).unwrap();
        assert_eq!(world(&e, f), [0., 0., 200., 20.]);
        e.edit_nodes(&[r], |n| n.layout_child.horizontal = Sizing::Fill).unwrap();
        assert_eq!(world(&e, r)[2], 200.);
        e.place(&[r], Placement { w: Some(50.), ..Default::default() }).unwrap();
        assert_eq!(world(&e, r)[2], 50.);
    }

    #[test]
    fn nudging_moves_on_the_page() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 100.);
        let r = rect(&mut e, f, 10., 10., 10., 10.);
        e.rotate(&[f], 90.).unwrap();
        let [x, y, ..] = world(&e, r);
        one_step(&mut e, |e| e.nudge(&[r], 3., -2.).unwrap());
        assert_eq!(world(&e, r), [x + 3., y - 2., 10., 10.]);
        e.nudge(&[r, f], 1., 0.).unwrap();
        assert_eq!(world(&e, r)[0], x + 4.);
    }

    #[test]
    fn nudging_in_auto_layout_changes_the_order() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 20.);
        let [a, b, c] = [0., 20., 40.].map(|x| rect(&mut e, f, x, 0., 10., 10.));
        e.set_auto_layout(f, Some(AutoLayout { item_spacing: 5., ..Default::default() })).unwrap();
        e.set_visible(&[b], false).unwrap();
        one_step(&mut e, |e| e.nudge(&[a], 1., 0.).unwrap());
        assert_eq!(children(&e, f), [c, b, a]);
        assert_eq!(world(&e, a)[0], 15.);
        let state = e.state();
        e.nudge(&[a], 1., 0.).unwrap();
        e.nudge(&[a], 0., 9.).unwrap();
        assert_eq!(e.state(), state);
    }

    #[test]
    fn aligning() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 100., 100., 100.);
        let a = rect(&mut e, f, 10., 20., 10., 10.);
        let b = rect(&mut e, f, 40., 60., 20., 20.);
        one_step(&mut e, |e| e.align(&[a, b], Align::Right).unwrap());
        assert_eq!((world(&e, a)[0], world(&e, b)[0]), (150., 140.));
        e.align(&[a, b], Align::CenterY).unwrap();
        assert_eq!((world(&e, a)[1], world(&e, b)[1]), (145., 140.));
        for (align, at) in [(Align::Left, 100.), (Align::CenterX, 145.), (Align::Right, 190.)] {
            e.align(&[a], align).unwrap();
            assert_eq!(world(&e, a)[0], at);
        }
        e.align(&[a], Align::Bottom).unwrap();
        assert_eq!(world(&e, a)[1], 190.);
        let state = e.state();
        e.align(&[f], Align::Left).unwrap();
        e.align(&[], Align::Left).unwrap();
        assert_eq!(e.state(), state);
    }

    #[test]
    fn a_grouped_layer_aligns_to_its_frame() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 100.);
        let a = rect(&mut e, f, 10., 20., 10., 10.);
        let b = rect(&mut e, f, 40., 20., 10., 10.);
        let g = e.group(&[a, b]).unwrap();
        e.align(&[a], Align::Left).unwrap();
        assert_eq!(world(&e, a)[0], 0.);
        assert_eq!(world(&e, b)[0], 40.);
        assert_eq!(world(&e, g), [0., 20., 50., 10.]);
    }

    #[test]
    fn distributing_makes_equal_gaps() {
        let mut e = editor();
        let page = e.page();
        let [a, b, c] = [(0., 10.), (15., 30.), (90., 10.)].map(|(x, w)| rect(&mut e, page, x, 0., w, 10.));
        one_step(&mut e, |e| e.distribute(&[c, b, a], Axis::Horizontal).unwrap());
        assert_eq!([a, b, c].map(|id| world(&e, id)[0]), [0., 35., 90.]);
        refused(&mut e, |e| e.distribute(&[a, b], Axis::Horizontal));
        assert!(e.distribute(&[], Axis::Vertical).is_ok());
    }

    #[test]
    fn flipping_and_rotating_use_the_common_centre() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        let b = rect(&mut e, page, 30., 0., 10., 30.);
        one_step(&mut e, |e| e.flip(&[a, b], Axis::Horizontal).unwrap());
        assert_eq!((world(&e, a)[0], world(&e, b)[0]), (30., 0.));
        e.flip(&[a, b], Axis::Vertical).unwrap();
        assert_eq!(world(&e, a), [30., 20., 10., 10.]);
        e.rotate(&[a, b], 180.).unwrap();
        assert_eq!((world(&e, a), world(&e, b)), ([0., 0., 10., 10.], [30., 0., 10., 30.]));
        let state = e.state();
        e.rotate(&[a], 720.).unwrap();
        e.rotate(&[], 10.).unwrap();
        assert_eq!(e.state(), state);
    }

    #[test]
    fn turning_in_auto_layout_stays_in_the_row() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 10., 10.);
        let a = rect(&mut e, f, 0., 0., 40., 10.);
        let b = rect(&mut e, f, 40., 0., 10., 10.);
        let hug = AutoLayout { primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() };
        e.set_auto_layout(f, Some(hug)).unwrap();
        e.rotate(&[a], 90.).unwrap();
        assert_eq!(world(&e, a), [0., 0., 10., 40.]);
        assert_eq!(world(&e, b), [10., 0., 10., 10.]);
        assert_eq!(world(&e, f), [0., 0., 20., 40.]);
    }

    #[test]
    fn auto_layout_follows_the_arrangement() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 60., 100.);
        let low = rect(&mut e, f, 20., 58., 20., 30.);
        let high = rect(&mut e, f, 10., 12., 40., 30.);
        one_step(&mut e, |e| e.set_auto_layout(f, Some(AutoLayout::default())).unwrap());
        let al = auto(&e, f);
        assert_eq!((al.direction, al.item_spacing, al.counter_align), (LayoutDirection::Vertical, 16., LayoutAlign::Center));
        assert_eq!(al.padding, [12., 10., 12., 10.]);
        assert_eq!(children(&e, f), [high, low]);
        assert_eq!((world(&e, low), world(&e, high)), ([20., 58., 20., 30.], [10., 12., 40., 30.]));
        assert_eq!(world(&e, f), [0., 0., 60., 100.]);
        e.set_auto_layout(f, None).unwrap();
        assert!(auto_layout_of(e.node(f).unwrap()).is_none());
        assert_eq!(world(&e, low), [20., 58., 20., 30.]);
    }

    #[test]
    fn a_large_frame_keeps_its_size() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 1000., 800.);
        rect(&mut e, f, 20., 20., 100., 40.);
        rect(&mut e, f, 140., 20., 100., 40.);
        e.set_auto_layout(f, Some(AutoLayout::default())).unwrap();
        assert_eq!(world(&e, f), [0., 0., 1000., 800.]);
        assert_eq!(auto(&e, f).padding, [20.; 4]);
        let empty = frame(&mut e, page, 0., 0., 10., 80.);
        e.set_auto_layout(empty, Some(AutoLayout::default())).unwrap();
        assert_eq!(world(&e, empty), [0., 0., 10., 80.]);
    }

    #[test]
    fn wrapping_in_auto_layout_moves_nothing() {
        let mut e = editor();
        let page = e.page();
        let b = rect(&mut e, page, 50., 10., 20., 20.);
        let a = rect(&mut e, page, 10., 10., 30., 20.);
        let before = [a, b].map(|id| world(&e, id));
        let f = one_step(&mut e, |e| e.wrap_in_auto_layout(&[a, b]).unwrap());
        assert_eq!([a, b].map(|id| world(&e, id)), before);
        assert_eq!(children(&e, f), [a, b]);
        assert_eq!(auto(&e, f).item_spacing, 10.);
        refused(&mut e, |e| e.set_auto_layout(a, Some(AutoLayout::default())));
    }

    #[test]
    fn minimum_and_maximum_sizes_hold() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 300., 20.);
        let [a, b] = [0., 50.].map(|x| rect(&mut e, f, x, 0., 10., 10.));
        e.edit_nodes(&[a, b], |n| n.layout_child.horizontal = Sizing::Fill).unwrap();
        e.edit_nodes(&[a], |n| n.layout_child.max_w = Some(50.)).unwrap();
        e.set_auto_layout(f, Some(AutoLayout { item_spacing: 10., ..Default::default() })).unwrap();
        assert_eq!((world(&e, a)[2], world(&e, b)[2]), (50., 240.));
        e.place(&[a], Placement { w: Some(90.), ..Default::default() }).unwrap();
        assert_eq!(world(&e, a)[2], 50.);
    }

    #[test]
    fn previews_place_through_an_edit() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 10., 10.);
        for x in [5., 9.] {
            e.preview(|doc, ed| place_in(doc, ed, r, &Placement { x: Some(x), ..Default::default() }));
        }
        assert!(e.commit_live());
        assert_eq!(world(&e, r)[0], 9.);
    }

    fn width(e: &mut Editor, id: NodeId, w: f32) {
        one_step(e, |e| e.place(&[id], Placement { w: Some(w), ..Default::default() }).unwrap());
    }

    fn column(padding: f32) -> AutoLayout {
        AutoLayout { direction: LayoutDirection::Vertical, item_spacing: 10., padding: [padding; 4], primary_sizing: Sizing::Hug, ..Default::default() }
    }

    fn text_mode(e: &Editor, id: NodeId) -> TextAutoResize {
        match &e.node(id).unwrap().kind {
            NodeKind::Text(t) => t.auto_resize,
            _ => panic!(),
        }
    }

    #[test]
    fn a_column_makes_room_when_text_in_a_nested_frame_wraps() {
        let mut e = editor();
        let page = e.page();
        let outer = frame(&mut e, page, 0., 0., 300., 100.);
        let card = frame(&mut e, outer, 0., 0., 300., 20.);
        let below = rect(&mut e, outer, 0., 50., 40., 40.);
        let t = text(&mut e, card, "some words that will certainly wrap when the card gets narrow");
        e.set_auto_layout(outer, Some(column(2.))).unwrap();
        e.set_auto_layout(card, Some(column(1.))).unwrap();
        e.edit_nodes(&[card, t], |n| n.layout_child.horizontal = Sizing::Fill).unwrap();
        width(&mut e, outer, 500.);
        let flat = world(&e, card)[3];
        width(&mut e, outer, 120.);
        let [_, y, _, h] = world(&e, card);
        assert!(h > flat * 1.5);
        assert_eq!((world(&e, below)[1], world(&e, outer)[3]), (y + h + 10., y + h + 10. + 40. + 2.));
        let state = json(&e);
        e.edit_nodes(&[t], |n| n.opacity = 0.5).unwrap();
        e.edit_nodes(&[t], |n| n.opacity = 1.).unwrap();
        assert_eq!(json(&e), state);
    }

    #[test]
    fn filling_layers_take_their_contents_along() {
        let mut e = editor();
        let page = e.page();
        let outer = frame(&mut e, page, 0., 0., 200., 100.);
        let inner = frame(&mut e, outer, 0., 0., 200., 50.);
        let pinned = rect(&mut e, inner, 180., 0., 20., 20.);
        e.edit_nodes(&[pinned], |n| n.constraints.horizontal = Constraint::Max).unwrap();
        let v = curve(&mut e, outer, 200., 30.);
        let (a, b) = (rect(&mut e, outer, 0., 90., 100., 10.), rect(&mut e, outer, 100., 90., 100., 10.));
        let g = e.group(&[a, b]).unwrap();
        e.set_auto_layout(outer, Some(column(0.))).unwrap();
        e.edit_nodes(&[inner, v, g], |n| n.layout_child.horizontal = Sizing::Fill).unwrap();
        width(&mut e, outer, 400.);
        assert_eq!((world(&e, inner)[2], world(&e, pinned)[0]), (400., 380.));
        assert_eq!((e.node(v).unwrap().size, curve_end(&e, v)), (Vec2::new(400., 30.), Vec2::new(400., 30.)));
        assert_eq!((world(&e, g)[2], world(&e, a)[2], world(&e, b)[0]), (400., 200., 200.));
    }

    #[test]
    fn a_group_scales_turned_and_mirrored_layers_along_the_page() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 100., 20.);
        let b = rect(&mut e, page, 100., 0., 50., 50.);
        e.rotate(&[a], 90.).unwrap();
        e.flip(&[a], Axis::Vertical).unwrap();
        let g = e.group(&[a, b]).unwrap();
        let (from, turned) = (world(&e, g), world(&e, a));
        assert_eq!((from, turned), ([40., -40., 110., 100.], [40., -40., 20., 100.]));
        width(&mut e, g, 220.);
        assert_eq!((world(&e, g), world(&e, a), world(&e, b)), ([40., -40., 220., 100.], [40., -40., 40., 100.], [160., 0., 100., 50.]));
        width(&mut e, g, 110.);
        assert_eq!((world(&e, g), world(&e, a)), (from, turned));
    }

    #[test]
    fn hairlines_and_lines_stay_thin_when_their_frame_changes() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 100.);
        let thin = rect(&mut e, f, 0., 50., 80., 0.5);
        let line = e.insert(Node { size: Vec2::new(80., 0.), ..Node::new(NodeId(0), NodeKind::Line) }, f, None).unwrap();
        let wide = rect(&mut e, f, 0., 60., 80., 10.);
        e.edit_nodes(&[wide], |n| n.constraints.horizontal = Constraint::Stretch).unwrap();
        width(&mut e, f, 120.);
        assert_eq!((e.node(thin).unwrap().size, e.node(line).unwrap().size), (Vec2::new(80., 0.5), Vec2::new(80., 0.)));
        width(&mut e, f, 10.);
        assert_eq!(e.node(wide).unwrap().size, Vec2::new(1., 10.));
    }

    #[test]
    fn mirrored_layers_pinned_to_both_sides_stay_inside() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 100.);
        let r = rect(&mut e, f, 10., 10., 80., 70.);
        e.edit_nodes(&[r], |n| (n.constraints.horizontal, n.constraints.vertical) = (Constraint::Stretch, Constraint::Stretch)).unwrap();
        e.flip(&[r], Axis::Horizontal).unwrap();
        e.flip(&[r], Axis::Vertical).unwrap();
        one_step(&mut e, |e| e.place(&[f], Placement { w: Some(200.), h: Some(150.), ..Default::default() }).unwrap());
        assert_eq!(world(&e, r), [10., 10., 180., 120.]);
        width(&mut e, f, 15.);
        assert_eq!(world(&e, r), [10., 10., 1., 120.]);
    }

    #[test]
    fn text_stretched_by_its_parent_keeps_the_width_it_got() {
        let mut e = editor();
        let page = e.page();
        let t = text(&mut e, page, "Hello world");
        let r = rect(&mut e, page, 0., 50., 200., 50.);
        let g = e.group(&[t, r]).unwrap();
        width(&mut e, g, 400.);
        let size = e.node(t).unwrap().size;
        assert_eq!(text_mode(&e, t), TextAutoResize::Height);
        e.edit_nodes(&[t], |n| n.opacity = 0.4).unwrap();
        assert_eq!(e.node(t).unwrap().size, size);
        width(&mut e, g, 40.);
        assert!(e.node(t).unwrap().size.y > size.y);
        let f = frame(&mut e, page, 0., 300., 100., 100.);
        let t = text(&mut e, f, "Hello world");
        e.edit_nodes(&[t], |n| n.constraints.vertical = Constraint::Stretch).unwrap();
        let [_, _, w, h] = world(&e, t);
        one_step(&mut e, |e| e.place(&[f], Placement { h: Some(150.), ..Default::default() }).unwrap());
        assert_eq!((world(&e, t)[2..].to_vec(), text_mode(&e, t)), (vec![w, h + 50.], TextAutoResize::None));
    }

    #[test]
    fn sizing_follows_what_is_asked_in_one_step() {
        let mut e = editor();
        let page = e.page();
        let row = frame(&mut e, page, 0., 0., 300., 100.);
        e.set_auto_layout(row, Some(AutoLayout { padding: [10.; 4], item_spacing: 10., ..AutoLayout::default() })).unwrap();
        let a = rect(&mut e, row, 0., 0., 40., 20.);
        let b = rect(&mut e, row, 0., 0., 40., 20.);
        let before = e.doc.clone();
        e.set_sizing(&[a, b], Some(Sizing::Fill), Some(Sizing::Fill)).unwrap();
        for id in [a, b] {
            assert_eq!(e.node(id).unwrap().size, Vec2::new(135., 80.));
        }
        e.undo().unwrap();
        assert_eq!(e.doc.nodes, before.nodes, "both sides are one step");
        e.redo().unwrap();
        e.set_sizing(&[a, b], Some(Sizing::Fixed), None).unwrap();
        assert_eq!(e.node(a).unwrap().size, Vec2::new(135., 80.));
        assert_eq!(e.node(a).unwrap().layout_child.vertical, Sizing::Fill);
        e.set_sizing(&[a, b], None, Some(Sizing::Fixed)).unwrap();
        e.set_sizing(&[row], Some(Sizing::Hug), Some(Sizing::Hug)).unwrap();
        assert_eq!(e.node(row).unwrap().size, Vec2::new(300., 100.));
        width(&mut e, a, 35.);
        assert_eq!(e.node(row).unwrap().size, Vec2::new(200., 100.));
    }

    #[test]
    fn sizing_that_cannot_work_changes_nothing() {
        let mut e = editor();
        let page = e.page();
        let row = frame(&mut e, page, 0., 0., 300., 100.);
        e.set_auto_layout(row, Some(AutoLayout::default())).unwrap();
        let a = rect(&mut e, row, 0., 0., 40., 20.);
        let loose = rect(&mut e, page, 0., 200., 40., 20.);
        let before = e.doc.clone();
        assert!(e.set_sizing(&[a, loose], Some(Sizing::Fill), None).is_err());
        assert!(e.set_sizing(&[a], Some(Sizing::Fill), Some(Sizing::Hug)).is_err());
        assert_eq!(e.doc.nodes, before.nodes);
    }

    #[test]
    fn sizing_a_text_sets_its_mode() {
        let mut e = editor();
        let page = e.page();
        let t = e.insert(Node::text(NodeId(0), Rect::default(), "some words", Default::default()), page, None).unwrap();
        e.set_sizing(&[t], Some(Sizing::Fixed), None).unwrap();
        assert_eq!(text_mode(&e, t), TextAutoResize::Height);
        e.set_sizing(&[t], None, Some(Sizing::Fixed)).unwrap();
        assert_eq!(text_mode(&e, t), TextAutoResize::None);
        e.set_sizing(&[t], Some(Sizing::Hug), None).unwrap();
        assert_eq!(text_mode(&e, t), TextAutoResize::WidthAndHeight);
    }
}
