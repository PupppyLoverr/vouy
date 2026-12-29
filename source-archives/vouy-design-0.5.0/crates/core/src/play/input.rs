//! What a prototype does with more than clicks: layers that come into view, gestures, dragging
//! and typing into form fields.

use vds_doc::{Affine, Direction, DragRule, Field, FieldKind, NodeId, NodeKind, Overflow, Reaction, Rect, Trigger, Vec2};

use super::smart::{Part, Tree};
use super::{Player, Spot, stage};
use crate::ops::prototype::prototype_of;

/// How far a swipe has to go.
const SWIPE: f32 = 30.;
const MAX_TYPED: usize = 500;

/// What a watched trigger saw last.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Seen {
    Holds(bool),
    Value(String),
}

#[derive(Clone, Debug)]
pub(super) struct Dragging {
    node: NodeId,
    /// Where the layer was when the pointer took it.
    from: Vec2,
    rule: DragRule,
}

/// Which way a move of the pointer goes.
pub(super) fn way_of(by: Vec2) -> Direction {
    match (by.x.abs() > by.y.abs(), by.x < 0., by.y < 0.) {
        (true, true, _) => Direction::Left,
        (true, false, _) => Direction::Right,
        (false, _, true) => Direction::Top,
        (false, _, false) => Direction::Bottom,
    }
}

/// The layers of a tree with their box on the screen and the part of it that shows.
fn boxes(t: &Tree, parent: Affine, clip: Rect, out: &mut Vec<(NodeId, Rect, bool)>) {
    let at = parent * t.node.transform;
    let r = stage::bounds(&at, t.node.size);
    if t.key.part == Part::Layer {
        out.push((t.key.id, r, r.intersects(&clip)));
    }
    let clip = match t.node.kind.frame_props().is_some_and(|f| f.clips_content) {
        true => {
            let (x, y) = (clip.x.max(r.x), clip.y.max(r.y));
            Rect::new(x, y, ((clip.x + clip.w).min(r.x + r.w) - x).max(0.), ((clip.y + clip.h).min(r.y + r.h) - y).max(0.))
        }
        false => clip,
    };
    for k in &t.kids {
        boxes(k, at, clip, out);
    }
}

impl Player {
    /// Runs the interactions that wait for something to become true.
    pub(super) fn observe(&mut self) {
        if self.motion.is_some() {
            return;
        }
        let screen = Rect::new(0., 0., self.size().x, self.size().y);
        let mut due: Vec<(Spot, Reaction)> = Vec::new();
        for sheet in self.sheets() {
            let mut list = Vec::new();
            for t in &sheet.trees {
                boxes(t, Affine::IDENTITY, screen, &mut list);
            }
            for (id, r, shows) in list {
                let spot = (sheet.visit, id);
                let props = prototype_of(&self.ed.doc, id);
                let watched: Vec<(usize, Reaction)> = props
                    .reactions
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        matches!(r.trigger, Trigger::InView | Trigger::ScrollPast { .. } | Trigger::PointerPast { .. } | Trigger::ValueChange { .. })
                    })
                    .map(|(i, r)| (i, r.clone()))
                    .collect();
                for (i, reaction) in watched {
                    let last = self.watch.get(&(spot, i)).cloned();
                    let now = match &reaction.trigger {
                        // Once per visit: scrolling away and back does not run it again.
                        Trigger::InView => Seen::Holds(shows || last == Some(Seen::Holds(true))),
                        Trigger::ScrollPast { at } => Seen::Holds(self.scrolled(id) >= *at as f32),
                        Trigger::PointerPast { x, y } => Seen::Holds(
                            self.pointer
                                .is_some_and(|p| r.contains(p) && (p.x - r.x) * 100. >= f32::from(*x) * r.w && (p.y - r.y) * 100. >= f32::from(*y) * r.h),
                        ),
                        Trigger::ValueChange { variable } => Seen::Value(format!("{:?}", self.value(id, variable))),
                        _ => continue,
                    };
                    let fire = match (&now, &last) {
                        (Seen::Holds(true), Some(Seen::Holds(true))) => false,
                        (Seen::Holds(holds), _) => *holds,
                        (Seen::Value(a), Some(Seen::Value(b))) => a != b,
                        (Seen::Value(_), _) => false,
                    };
                    self.watch.insert((spot, i), now);
                    if fire {
                        due.push((spot, reaction));
                    }
                }
            }
        }
        for (spot, r) in due {
            if self.is_shown(spot) {
                self.perform(spot, &r, None);
            }
        }
    }

    /// How far the frame around a layer, or the layer itself, is scrolled.
    fn scrolled(&self, id: NodeId) -> f32 {
        let doc = &self.ed.doc;
        let frame = std::iter::successors(doc.get(id), |n| n.parent.and_then(|p| doc.get(p)))
            .filter(|n| n.kind.frame_props().is_some())
            .find(|n| prototype_of(doc, n.id).overflow != Overflow::None || self.area(n.id).range != Vec2::ZERO);
        frame.map_or(0., |f| {
            let at = self.scroll_of(f.id);
            if self.area(f.id).range.y > 0. { at.y } else { at.x }
        })
    }

    /// Two fingers moving apart or together over `p`.
    pub fn pinch(&mut self, p: Vec2, apart: bool) -> bool {
        let hits = self.hits(p).0;
        let did = self.fire(&hits, &|t| matches!(t, Trigger::Pinch { apart: a } if *a == apart));
        self.observe();
        did
    }

    pub(super) fn wants_swipe(&self, hits: &[Spot]) -> bool {
        self.first(hits, &|t| matches!(t, Trigger::Swipe { .. })).is_some()
    }

    pub(super) fn swipe(&mut self, hits: &[Spot], by: Vec2) -> bool {
        if by.x.hypot(by.y) < SWIPE {
            return false;
        }
        let way = way_of(by);
        self.fire(hits, &|t| matches!(t, Trigger::Swipe { way: w } if *w == way))
    }

    /// Takes hold of the first of `hits` that can be dragged.
    pub(super) fn grab(&mut self, hits: &[Spot]) -> bool {
        let found = hits.iter().find_map(|s| prototype_of(&self.ed.doc, s.1).drag.clone().map(|rule| (s.1, rule)));
        let Some((node, rule)) = found else { return false };
        let Some(n) = self.ed.doc.get(node) else { return false };
        let from = n.transform.translation();
        self.origins.entry(node).or_insert(from);
        self.dragging = Some(Dragging { node, from, rule });
        true
    }

    pub(super) fn drag_to(&mut self, by: Vec2) {
        let Some(d) = self.dragging.clone() else { return };
        let origin = self.origins.get(&d.node).copied().unwrap_or(d.from);
        let keep = |v: f32, lo: f32, hi: f32| if lo <= hi { v.clamp(lo, hi) } else { 0. };
        let offset = Vec2::new(keep(d.from.x + by.x - origin.x, d.rule.min.x, d.rule.max.x), keep(d.from.y + by.y - origin.y, d.rule.min.y, d.rule.max.y));
        self.place(d.node, Vec2::new(origin.x + offset.x, origin.y + offset.y));
    }

    /// Lets the dragged layer go to the nearest snap point.
    pub(super) fn drop_drag(&mut self) -> bool {
        let Some(d) = self.dragging.take() else { return false };
        let origin = self.origins.get(&d.node).copied().unwrap_or(d.from);
        if let Some(n) = self.ed.doc.get(d.node) {
            let at = n.transform.translation();
            let off = Vec2::new(at.x - origin.x, at.y - origin.y);
            let far = |s: &&Vec2| (s.x - off.x).hypot(s.y - off.y);
            if let Some(s) = d.rule.snaps.iter().min_by(|a, b| far(a).total_cmp(&far(b))) {
                self.place(d.node, Vec2::new(origin.x + s.x, origin.y + s.y));
            }
        }
        true
    }

    fn place(&mut self, node: NodeId, at: Vec2) {
        if let Some(n) = self.ed.doc.get_mut(node) {
            (n.transform.tx, n.transform.ty) = (at.x, at.y);
            self.touch();
        }
    }

    // ----- form fields

    /// Error messages are not there until a check fails.
    pub(super) fn hide_errors(&mut self) {
        let errors: Vec<NodeId> = self.ed.doc.nodes.keys().filter_map(|id| prototype_of(&self.ed.doc, *id).field.as_ref().and_then(|f| f.error)).collect();
        for id in errors {
            self.show_layer(id, false);
        }
    }

    fn show_layer(&mut self, id: NodeId, visible: bool) {
        if let Some(n) = self.ed.doc.get_mut(id)
            && n.visible != visible
        {
            n.visible = visible;
            self.touch();
        }
    }

    /// The text layer of a field: the layer itself, or the first text in it.
    fn text_of(&self, field: NodeId) -> Option<NodeId> {
        let mut found = None;
        self.ed.doc.walk(field, |n, _| {
            if found.is_none() && matches!(n.kind, NodeKind::Text(_)) {
                found = Some(n.id);
            }
        });
        found
    }

    pub(super) fn field_of(&self, id: NodeId) -> Option<Field> {
        prototype_of(&self.ed.doc, id).field.clone()
    }

    /// Whether typing goes into a form field now.
    pub fn typing(&self) -> bool {
        self.focus.is_some_and(|s| self.is_shown(s) && self.field_of(s.1).is_some())
    }

    /// What was typed into a field.
    pub fn typed(&self, field: NodeId) -> &str {
        self.typed.get(&field).map_or("", |(t, _)| t)
    }

    /// Types into the field with the focus.
    pub fn type_text(&mut self, text: &str) -> bool {
        if !self.typing() {
            return false;
        }
        let mut now = self.typed(self.focus.map_or(NodeId(0), |s| s.1)).to_string();
        let room = MAX_TYPED.saturating_sub(now.chars().count());
        now.extend(text.chars().filter(|c| !c.is_control()).take(room));
        self.set_typed(now);
        self.observe();
        true
    }

    /// Backspace in a field.
    pub(super) fn erase(&mut self) -> bool {
        if !self.typing() {
            return false;
        }
        let mut now = self.typed(self.focus.map_or(NodeId(0), |s| s.1)).to_string();
        now.pop();
        self.set_typed(now);
        true
    }

    fn set_typed(&mut self, value: String) {
        let Some((_, id)) = self.focus else { return };
        let Some(field) = self.field_of(id) else { return };
        let Some(text) = self.text_of(id) else { return };
        let placeholder = match self.typed.get(&id) {
            Some((_, p)) => p.clone(),
            None => match self.ed.doc.get(text).map(|n| &n.kind) {
                Some(NodeKind::Text(t)) => t.content.clone(),
                _ => return,
            },
        };
        let shown = match (value.is_empty(), field.kind) {
            (true, _) => placeholder.clone(),
            (false, FieldKind::Password) => "\u{2022}".repeat(value.chars().count()),
            (false, _) => value.clone(),
        };
        self.typed.insert(id, (value, placeholder));
        if self.ed.set_text(text, &shown).is_ok() {
            self.touch();
        }
    }

    /// Checks the fields of the frame that `spot` is in. Shows the errors of those that fail.
    pub(super) fn check_form(&mut self, spot: Spot) -> bool {
        let Some(frame) = std::iter::once(self.base).chain(self.overlays.iter().map(|o| o.shown)).find(|s| s.visit == spot.0).map(|s| s.frame) else {
            return false;
        };
        let mut fields = Vec::new();
        self.ed.doc.walk(frame, |n, _| fields.push(n.id));
        let mut all = true;
        for id in fields {
            let Some(field) = self.field_of(id) else { continue };
            let ok = field.accepts(self.typed(id));
            all &= ok;
            if let Some(error) = field.error {
                self.show_layer(error, !ok);
            }
        }
        all
    }

    /// Gives the keyboard focus to a layer, or to nothing.
    pub(super) fn set_focus(&mut self, spot: Option<Spot>) {
        if self.focus == spot {
            return;
        }
        self.focus = spot;
        self.release(|h| h.focus);
        if let Some(spot) = spot.filter(|s| self.is_shown(*s))
            && let Some((spot, r)) = self.first(&[spot], &|t| *t == Trigger::WhileFocused)
        {
            self.hold_focus(spot, &r);
        }
    }

    /// The first of `hits` that can have the focus.
    pub(super) fn focusable(&self, hits: &[Spot]) -> Option<Spot> {
        hits.iter()
            .find(|s| {
                let p = prototype_of(&self.ed.doc, s.1);
                p.field.is_some() || p.reactions.iter().any(|r| r.trigger == Trigger::WhileFocused)
            })
            .copied()
    }

    /// Moves the focus to the next or the one before, as Tab does.
    pub(super) fn focus_next(&mut self, back: bool) -> bool {
        let mut all = Vec::new();
        for sheet in self.sheets().iter().rev().take(1) {
            let mut list = Vec::new();
            for t in &sheet.trees {
                boxes(t, Affine::IDENTITY, Rect::new(0., 0., f32::MAX, f32::MAX), &mut list);
            }
            all.extend(list.into_iter().map(|(id, _, _)| (sheet.visit, id)).filter(|s| self.focusable(&[*s]).is_some()));
        }
        if all.is_empty() {
            return false;
        }
        let n = all.len();
        let next = match self.focus.and_then(|f| all.iter().position(|s| *s == f)) {
            Some(i) => (i + if back { n - 1 } else { 1 }) % n,
            None => {
                if back {
                    n - 1
                } else {
                    0
                }
            }
        };
        self.set_focus(Some(all[next]));
        true
    }
}
