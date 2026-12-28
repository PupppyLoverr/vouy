//! Editing a design as it looks at one moment of its animation.
//!
//! The stored layers never take a value from the animation. An edit starts from what is shown, and what it
//! changes goes either into a keyframe or, by the same amount, into the design.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use vds_doc::motion::edit::to_ms;
use vds_doc::motion::{AnimProperty, AnimValue, Ease, EvaluatedNode, animated_nodes, base_value, evaluate_node, keyframed_value_at};
use vds_doc::{Document, Node, NodeId, Vec2, sync_connector};
use vds_engine::connect::connectors_attached_to_tree;
use vds_engine::edit::{Edit, Tx};
use vds_engine::layout::{self, fit_group, fits_children};
use vds_engine::variables::has_own_size;

use super::{ancestors, in_flow, in_instance};
use crate::editor::{EditResult, Editor, refit_text};

/// The moment that is shown while layers are edited.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub time_ms: f32,
    /// Changes of the selected layers start new keyframes. Without it only properties that have some get more.
    pub record: bool,
}

/// The stored layers while the ones of a moment stand in their place.
#[must_use]
#[derive(Default)]
pub struct Stored(Vec<Node>);

#[derive(Default)]
pub(crate) struct Posing {
    pub(crate) pose: Option<Pose>,
    /// Tells the pictures of different moments apart.
    pub(crate) mask: u64,
    /// The animated layers of a page at a revision.
    list: Option<(u64, NodeId, Vec<NodeId>)>,
    /// The arrows that join one of them, at a revision.
    arrows: Option<(u64, NodeId, Vec<NodeId>)>,
}

/// Animated layers as they are shown and the layers that are edited, during one change.
pub(crate) struct Posed {
    pose: Pose,
    shown: BTreeMap<NodeId, Node>,
    chosen: Vec<NodeId>,
}

impl Editor {
    pub fn pose(&self) -> Option<Pose> {
        self.posing.pose
    }

    /// Edits from now on mean the design as it looks at this moment.
    pub fn set_pose(&mut self, pose: Option<Pose>) {
        if pose != self.posing.pose {
            self.commit_live();
            self.posing.pose = pose.filter(|p| p.time_ms.is_finite());
        }
    }

    /// Runs `f` on the resting design. What it copies, places or measures is not taken from a moment.
    pub(crate) fn at_rest<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        self.commit_live();
        let pose = self.suspend_pose();
        let out = f(self);
        self.resume_pose(pose);
        out
    }

    pub(super) fn transact_at_rest<T>(&mut self, f: impl FnOnce(&mut Document, &mut Tx) -> EditResult<T>) -> EditResult<(T, bool)> {
        self.at_rest(|e| e.transact(f))
    }

    pub(super) fn suspend_pose(&mut self) -> Option<Pose> {
        self.posing.pose.take()
    }

    pub(super) fn resume_pose(&mut self, pose: Option<Pose>) {
        self.posing.pose = pose;
    }

    fn moving(&mut self) -> Vec<NodeId> {
        let (rev, page) = (self.rev(), self.page());
        if let Some((r, p, ids)) = &self.posing.list
            && (*r, *p) == (rev, page)
        {
            return ids.clone();
        }
        let ids = animated_nodes(&self.doc, page);
        self.posing.list = Some((rev, page, ids.clone()));
        ids
    }

    /// The arrows that go along with an animated layer and have no animation of their own.
    fn moving_arrows(&mut self) -> Vec<NodeId> {
        let (rev, page) = (self.rev(), self.page());
        if let Some((r, p, ids)) = &self.posing.arrows
            && (*r, *p) == (rev, page)
        {
            return ids.clone();
        }
        let moving = self.moving();
        let mut ids = connectors_attached_to_tree(&self.doc, &moving);
        ids.retain(|id| !moving.contains(id));
        self.posing.arrows = Some((rev, page, ids.clone()));
        ids
    }

    /// Puts the animated layers of the page where they are at `time_ms`, to look at them. Nothing may be edited
    /// until [`Editor::put_back`] gets the result.
    pub fn show_at(&mut self, time_ms: f32) -> Stored {
        let mut stored = Vec::new();
        let arrows = self.moving_arrows();
        for id in self.moving() {
            if let Some(n) = self.doc.get_mut(id) {
                let base = n.clone();
                evaluate_node(&base, time_ms).apply_to(&base, n);
                stored.push(base);
            }
        }
        for id in arrows {
            stored.extend(self.doc.get(id).cloned());
            sync_connector(&mut self.doc, id);
        }
        if !stored.is_empty() {
            self.posing.mask = ((time_ms.max(0.) * 16.) as u64 + 1) << 38;
        }
        Stored(stored)
    }

    pub fn put_back(&mut self, stored: Stored) {
        for n in stored.0 {
            self.doc.nodes.insert(n.id, n);
        }
        self.posing.mask = 0;
    }

    /// The document as it looks at `time_ms`, as a copy of its own.
    pub fn doc_at(&mut self, time_ms: f32) -> Document {
        let stored = self.show_at(time_ms);
        let doc = self.doc.clone();
        self.put_back(stored);
        doc
    }

    /// Lets an edit begin from what is shown.
    pub(crate) fn enter_pose(&mut self, ed: &mut Edit) -> Option<Posed> {
        let pose = self.posing.pose?;
        let (mut shown, chosen) = (self.moving(), self.editable_selection());
        for id in &shown {
            if let Some(n) = ed.node(&mut self.doc, *id) {
                let base = n.clone();
                evaluate_node(&base, pose.time_ms).apply_to(&base, n);
            }
        }
        // The boxes of groups go around the layers as they are shown. Else the first edit would move them there.
        for group in groups_around(&self.doc, &shown) {
            fit_group(&mut self.doc, ed, group);
            shown.push(group);
            shown.extend(self.doc.get(group).into_iter().flat_map(|n| &n.children));
        }
        let shown = shown.into_iter().filter_map(|id| Some((id, self.doc.get(id)?.clone()))).collect();
        Some(Posed { pose, shown, chosen })
    }
}

/// The groups that hold one of `ids`, the innermost first.
fn groups_around(doc: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    let mut out: BTreeSet<(Reverse<usize>, NodeId)> = BTreeSet::new();
    for id in ids {
        let groups = ancestors(doc, *id).take_while(|n| fits_children(&n.kind));
        out.extend(groups.map(|n| (Reverse(ancestors(doc, n.id).count()), n.id)));
    }
    out.into_iter().map(|(_, id)| id).collect()
}

/// Turns what an edit did to the shown layers into keyframes and changes of the stored ones.
pub(crate) fn leave(doc: &mut Document, ed: &mut Edit, posed: Option<Posed>) {
    let Some(Posed { pose, shown, chosen }) = posed else { return };
    let mut keyed_shape = false;
    let mut edited = Vec::new();
    let mut touched = ed.touched();
    // The chosen layers first: what others did because of a size that became a keyframe is taken back.
    touched.sort_by_key(|id| !chosen.contains(id));
    for id in touched {
        let (Some(base), Some(now)) = (ed.originals().get(&id).cloned(), doc.get(id).cloned()) else { continue };
        let mut seen = shown.get(&id).unwrap_or(&base).clone();
        (seen.parent, seen.children) = (now.parent, now.children.clone());
        let picked = chosen.contains(&id);
        let mut out = now.clone();
        if now == seen {
            out = Node { parent: now.parent, children: now.children, ..base };
        } else {
            edited.push(id);
            if picked || shown.contains_key(&id) {
                // Layers in an instance move as those of the main component do.
                let keys = picked && base.parent == now.parent && !in_instance(doc, id);
                keyed_shape |= settle(&base, &seen, &now, &mut out, keys.then_some(pose), fixed(doc, &now));
            } else if keyed_shape {
                (out.transform, out.size) = (base.transform, base.size);
            }
        }
        if let Some(n) = doc.get_mut(id) {
            *n = out;
        }
    }
    // The layout above went around the layers as they are shown.
    for id in &edited {
        refit_text(doc, ed, *id);
    }
    for id in edited {
        layout::relayout_around(doc, ed, id);
    }
}

/// The properties of a layer that its content or the layout around it sets.
fn fixed(doc: &Document, n: &Node) -> Vec<AnimProperty> {
    let own = |across| fits_children(&n.kind) || has_own_size(doc, n, across);
    let all = [(AnimProperty::Position, in_flow(doc, n.id)), (AnimProperty::Width, !own(true)), (AnimProperty::Height, !own(false))];
    all.into_iter().filter(|p| p.1).map(|p| p.0).collect()
}

/// Writes one layer. `pose` is there when its changes may become keyframes. What is in `fixed` keeps its stored value.
/// Returns whether its place or size became a keyframe.
fn settle(base: &Node, seen: &Node, now: &Node, out: &mut Node, pose: Option<Pose>, fixed: Vec<AnimProperty>) -> bool {
    let mut still = EvaluatedNode::default();
    let mut keyed = false;
    let same_lists = now.fills.len() == base.fills.len() && now.stroke.paints.len() == base.stroke.paints.len() && now.effects.len() == base.effects.len();
    for p in AnimProperty::ALL {
        let (Some(b), Some(v0), Some(v1)) = (base_value(base, p), base_value(seen, p), base_value(now, p)) else { continue };
        let shape = matches!(p, AnimProperty::Position | AnimProperty::Rotation | AnimProperty::Width | AnimProperty::Height);
        if p == AnimProperty::Scale || (!shape && p != AnimProperty::Opacity && p != AnimProperty::StrokeWeight && !same_lists) {
            continue;
        }
        if near(&v0, &v1) || fixed.contains(&p) {
            still.set(p, b);
            continue;
        }
        let track = base.motion.track(p).filter(|t| t.visible);
        let Some(pose) = pose.filter(|pose| pose.record || track.is_some()) else {
            still.set(p, carried(p, &b, &v0, &v1));
            continue;
        };
        still.set(p, b);
        keyed |= shape;
        let held = keyframed_value_at(base, p, pose.time_ms).unwrap_or(b);
        let at = to_ms(pose.time_ms);
        let new = track.is_none();
        let t = out.motion.ensure_track(p);
        if new && at > 0 {
            t.set_key(0, b, Some(Ease::EaseInOut));
        }
        t.set_key(at, carried(p, &held, &v0, &v1), new.then_some(Ease::EaseInOut));
    }
    let flips = |n: &Node| n.transform.a * n.transform.d - n.transform.b * n.transform.c < 0.;
    if !keyed && flips(seen) != flips(now) {
        if let Some(back) = seen.transform.invert() {
            out.transform = now.transform * back * base.transform;
        }
        return false;
    }
    let shaped = keyed || !fixed.is_empty() || (seen.transform, seen.size) != (base.transform, base.size);
    let mut done = base.clone();
    still.apply_to(base, &mut done);
    if shaped {
        (out.transform, out.size) = (done.transform, done.size);
    }
    out.opacity = done.opacity;
    out.stroke.weight = if still.stroke_weight.is_some() { done.stroke.weight } else { now.stroke.weight };
    if same_lists {
        let radii = now.corner_radii;
        // Colors and effects go into the lists as they are now, so that other changes of these stay.
        let only = EvaluatedNode { position: None, rotation: None, scale: None, width: None, height: None, opacity: None, stroke_weight: None, ..still };
        let mixed = Node { fills: now.fills.clone(), stroke: out.stroke.clone(), effects: now.effects.clone(), ..base.clone() };
        only.apply_to(&mixed, out);
        if base.corner_radii.iter().any(|r| *r != base.corner_radii[0]) || radii.iter().any(|r| *r != radii[0]) {
            out.corner_radii = if radii == seen.corner_radii { base.corner_radii } else { radii };
        }
    }
    keyed
}

fn near(a: &AnimValue, b: &AnimValue) -> bool {
    let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
    match (a, b) {
        (AnimValue::Scalar(a), AnimValue::Scalar(b)) => close(*a, *b),
        (AnimValue::Vec2(a), AnimValue::Vec2(b)) => close(a.x, b.x) && close(a.y, b.y),
        (a, b) => a == b,
    }
}

/// What `held` becomes when what is shown goes from `v0` to `v1`. Clips on top of it stay as they are.
fn carried(p: AnimProperty, held: &AnimValue, v0: &AnimValue, v1: &AnimValue) -> AnimValue {
    let ratio = |h: f32, a: f32, b: f32| if a.abs() > 1e-3 { h * b / a } else { b };
    match (p, held, v0, v1) {
        (AnimProperty::Position, AnimValue::Vec2(h), AnimValue::Vec2(a), AnimValue::Vec2(b)) => AnimValue::Vec2(Vec2::new(h.x + b.x - a.x, h.y + b.y - a.y)),
        (AnimProperty::Rotation, AnimValue::Scalar(h), AnimValue::Scalar(a), AnimValue::Scalar(b)) => {
            // The short way around.
            let turn = (b - a + 180.).rem_euclid(360.) - 180.;
            AnimValue::Scalar(h + turn)
        }
        (AnimProperty::Width | AnimProperty::Height, AnimValue::Scalar(h), AnimValue::Scalar(a), AnimValue::Scalar(b)) => AnimValue::Scalar(ratio(*h, *a, *b)),
        (AnimProperty::Opacity, AnimValue::Scalar(h), AnimValue::Scalar(a), AnimValue::Scalar(b)) => AnimValue::Scalar(ratio(*h, *a, *b).clamp(0., 1.)),
        _ => *v1,
    }
}
