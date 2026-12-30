// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! How frames, overlays and scrolled content are laid out on the screen of a prototype.

use std::collections::HashMap;

use vds_doc::motion::evaluate_node;
use vds_doc::{
    Affine, Color, Constraint, Direction, Document, FrameProps, Node, NodeId, NodeKind, Overflow, OverlayPosition, Paint, Rect, TransitionKind, Vec2,
    resolve_node,
};

use super::smart::{Key, Part, Tree, is_opaque};
use crate::ops::prototype::prototype_of;

/// How far what is below moves along when something slides over it, as a share of the screen.
const PARALLAX: f32 = 0.3;

/// What scrolls inside a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ScrollArea {
    /// The part of the frame that shows.
    pub shown: Vec2,
    /// The furthest it scrolls.
    pub range: Vec2,
}

impl ScrollArea {
    pub fn clamp(&self, v: Vec2) -> Vec2 {
        let c = |v: f32, max: f32| if v.is_finite() { v.clamp(0., max) } else { 0. };
        Vec2::new(c(v.x, self.range.x), c(v.y, self.range.y))
    }
}

/// `screen` is given for a frame that is shown on its own, which then scrolls when it is larger.
pub(super) fn scroll_area(doc: &Document, id: NodeId, screen: Option<Vec2>) -> ScrollArea {
    let Some(n) = doc.get(id) else { return ScrollArea::default() };
    let n = resolve_node(doc, n);
    let size = Vec2::new(n.size.x.max(0.), n.size.y.max(0.));
    let shown = screen.map_or(size, |s| Vec2::new(size.x.min(s.x), size.y.min(s.y)));
    let mut all = size;
    let props = prototype_of(doc, id);
    if props.overflow != Overflow::None {
        let (across, down) = (props.overflow != Overflow::Vertical, props.overflow != Overflow::Horizontal);
        let padding = n.kind.frame_props().and_then(|f| f.auto_layout).map_or([0.; 4], |a| a.padding);
        for c in n.children.iter().filter(|c| !props.fixed_children.contains(c)).filter_map(|c| doc.get(*c)) {
            let c = resolve_node(doc, c);
            if !c.visible {
                continue;
            }
            let b = bounds(&c.transform, c.size);
            if across {
                all.x = all.x.max(b.x + b.w + padding[1]);
            }
            if down {
                all.y = all.y.max(b.y + b.h + padding[2]);
            }
        }
    }
    let over = |all: f32, shown: f32| if all.is_finite() { (all - shown).max(0.) } else { 0. };
    ScrollArea { shown, range: Vec2::new(over(all.x, shown.x), over(all.y, shown.y)) }
}

/// The box around a layer in the space of its parent.
pub(super) fn bounds(t: &Affine, size: Vec2) -> Rect {
    let p = [Vec2::ZERO, Vec2::new(size.x, 0.), size, Vec2::new(0., size.y)].map(|p| t.apply(p));
    let side = |v: fn(&Vec2) -> f32| (p.iter().map(v).fold(f32::MAX, f32::min), p.iter().map(v).fold(f32::MIN, f32::max));
    let ((x0, x1), (y0, y1)) = (side(|p| p.x), side(|p| p.y));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// A layer as the renderer gets it, with variables applied and without what only the editor needs.
pub(super) fn plain(doc: &Document, id: NodeId) -> Option<Node> {
    let mut n = resolve_node(doc, doc.get(id)?).into_owned();
    if !n.visible {
        return None;
    }
    let props = match &n.kind {
        NodeKind::Component(f) | NodeKind::ComponentSet(f) | NodeKind::Instance { frame: f, .. } => Some(f.clone()),
        _ => None,
    };
    if let Some(f) = props {
        n.kind = NodeKind::Frame(f);
    }
    // The layers come in the order they are drawn in.
    if let Some(l) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
        l.reverse_z = false;
    }
    n.parent = None;
    n.children.clear();
    n.component = Default::default();
    n.prototype = Default::default();
    n.variables = Default::default();
    n.export_settings.clear();
    n.style_refs.clear();
    Some(n)
}

/// Whether something in a frame has a timeline.
pub(super) fn moves(doc: &Document, id: NodeId) -> bool {
    let mut any = false;
    doc.walk(id, |n, _| any |= !n.motion.is_empty());
    any
}

/// The layers of `id` with everything scrolled to where `scroll` has it. `screen` as in [`scroll_area`].
/// With `at` they are as that moment of their timeline has them.
pub(super) fn layers(doc: &Document, id: NodeId, slot: u32, screen: Option<Vec2>, at: Option<f32>, scroll: &dyn Fn(NodeId) -> Vec2) -> Option<Tree> {
    // Files may nest deeply, so the part that calls itself stays small.
    let mut tree = bare(doc, id, slot, at)?;
    tree.kids = doc.paint_order(doc.get(id)?).iter().filter_map(|c| layers(doc, *c, slot, None, at, scroll)).collect();
    arrange(doc, id, screen, scroll, &mut tree);
    Some(tree)
}

#[inline(never)]
fn bare(doc: &Document, id: NodeId, slot: u32, at: Option<f32>) -> Option<Tree> {
    let mut n = plain(doc, id)?;
    if let Some(t) = at.filter(|_| !n.motion.is_empty()) {
        let base = n.clone();
        evaluate_node(&base, t).apply_to(&base, &mut n);
    }
    n.motion = Default::default();
    Some(Tree::new(Key { slot, id, part: Part::Layer }, n))
}

/// Puts what is in a frame where it is while scrolled.
#[inline(never)]
fn arrange(doc: &Document, id: NodeId, screen: Option<Vec2>, scroll: &dyn Fn(NodeId) -> Vec2, tree: &mut Tree) {
    let Some(n) = doc.get(id).filter(|n| n.kind.frame_props().is_some()) else { return };
    let props = prototype_of(doc, id);
    let area = scroll_area(doc, id, screen);
    if props.overflow == Overflow::None && area.range == Vec2::ZERO && props.fixed_children.is_empty() {
        return;
    }
    let at = area.clamp(scroll(id));
    let full = tree.node.size;
    let mut on_top = Vec::new();
    for mut kid in std::mem::take(&mut tree.kids) {
        if props.fixed_children.contains(&kid.key.id) {
            fix(&mut kid.node, full, area.shown);
            on_top.push(kid);
            continue;
        }
        let t = &mut kid.node.transform;
        let (x, y) = (t.tx, t.ty);
        (t.tx, t.ty) = (x - at.x, y - at.y);
        if props.sticky_children.contains(&kid.key.id) {
            (t.tx, t.ty) = (t.tx.max(x.min(0.)), t.ty.max(y.min(0.)));
        }
        tree.kids.push(kid);
    }
    // A mask works on the layers after it, so the order must stay in that case.
    if tree.kids.iter().chain(&on_top).any(|k| k.node.is_mask) {
        let mut rest: HashMap<NodeId, Tree> = tree.kids.drain(..).chain(on_top).map(|k| (k.key.id, k)).collect();
        tree.kids = doc.paint_order(n).iter().filter_map(|c| rest.remove(c)).collect();
    } else {
        tree.kids.extend(on_top);
    }
    let moves = props.overflow != Overflow::None || area.range != Vec2::ZERO;
    if let NodeKind::Frame(f) = &mut tree.node.kind {
        f.clips_content |= moves;
    }
    if area.shown != full {
        let slot = tree.key.slot;
        let n = &mut tree.node;
        let mut back = Node::rectangle(id, Rect::new(-at.x, -at.y, full.x, full.y));
        back.name = "Background".into();
        back.fills = std::mem::take(&mut n.fills);
        back.stroke = std::mem::take(&mut n.stroke);
        back.corner_radii = std::mem::take(&mut n.corner_radii);
        back.corner_smoothing = n.corner_smoothing;
        n.size = area.shown;
        (n.fill_geometry, n.stroke_geometry) = (None, None);
        tree.kids.insert(0, Tree::new(Key { slot, id, part: Part::Fill }, back));
    }
}

/// Places a fixed layer in the part of its frame that shows, as its constraints say.
fn fix(n: &mut Node, full: Vec2, shown: Vec2) {
    let axis = |c: Constraint, at: f32, len: f32, full: f32, shown: f32| {
        let free = full - shown;
        match c {
            // Below the edge of the screen nobody would ever see it.
            Constraint::Min if at < shown => (at, len),
            Constraint::Min | Constraint::Max => (at - free, len),
            Constraint::Center | Constraint::Scale => (at - free / 2., len),
            Constraint::Stretch => (at, if len > free { len - free } else { len }),
        }
    };
    let (x, w) = axis(n.constraints.horizontal, n.transform.tx, n.size.x, full.x, shown.x);
    let (y, h) = axis(n.constraints.vertical, n.transform.ty, n.size.y, full.y, shown.y);
    (n.transform.tx, n.transform.ty) = (x, y);
    n.size = Vec2::new(w, h);
}

/// Where an overlay of `size` goes on a `screen`. `trigger` is the layer that opened it.
pub(super) fn overlay_origin(position: OverlayPosition, offset: Vec2, size: Vec2, screen: Vec2, trigger: Rect) -> Vec2 {
    let free = Vec2::new(screen.x - size.x, screen.y - size.y);
    let mid = Vec2::new(free.x / 2., free.y / 2.);
    let keep = |v: f32, free: f32| if free >= 0. { v.clamp(0., free) } else { v };
    match position {
        OverlayPosition::Center => mid,
        OverlayPosition::TopLeft => Vec2::ZERO,
        OverlayPosition::TopCenter => Vec2::new(mid.x, 0.),
        OverlayPosition::TopRight => Vec2::new(free.x, 0.),
        OverlayPosition::BottomLeft => Vec2::new(0., free.y),
        OverlayPosition::BottomCenter => Vec2::new(mid.x, free.y),
        OverlayPosition::BottomRight => free,
        OverlayPosition::Manual => Vec2::new(keep(trigger.x + offset.x, free.x), keep(trigger.y + offset.y, free.y)),
    }
}

/// The way something moves in a direction. Left means to the left.
pub(super) fn way(d: Direction) -> Vec2 {
    match d {
        Direction::Left => Vec2::new(-1., 0.),
        Direction::Right => Vec2::new(1., 0.),
        Direction::Top => Vec2::new(0., -1.),
        Direction::Bottom => Vec2::new(0., 1.),
    }
}

fn opposite(d: Direction) -> Direction {
    match d {
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
        Direction::Top => Direction::Bottom,
        Direction::Bottom => Direction::Top,
    }
}

/// What undoes a transition.
pub(super) fn reverse(kind: TransitionKind) -> TransitionKind {
    match kind {
        TransitionKind::Dissolve | TransitionKind::SmartAnimate => kind,
        TransitionKind::MoveIn(d) => TransitionKind::MoveOut(opposite(d)),
        TransitionKind::MoveOut(d) => TransitionKind::MoveIn(opposite(d)),
        TransitionKind::Push(d) => TransitionKind::Push(opposite(d)),
        TransitionKind::SlideIn(d) => TransitionKind::SlideOut(opposite(d)),
        TransitionKind::SlideOut(d) => TransitionKind::SlideIn(opposite(d)),
    }
}

/// How something is drawn during a transition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub offset: Vec2,
    pub opacity: f32,
}

/// The poses of what leaves and what arrives, and whether the arriving one is on top.
/// `out` and `into` are where the two are on the screen.
pub(super) fn poses(kind: TransitionKind, p: f32, screen: Vec2, out: Rect, into: Rect) -> (Pose, Pose, bool) {
    const STILL: Pose = Pose { offset: Vec2::ZERO, opacity: 1. };
    // From the edge it comes in at, or to the edge it leaves by.
    let enter = |d: Direction| {
        let v = way(d);
        let far = Vec2::new(if v.x < 0. { screen.x - into.x } else { into.x + into.w }, if v.y < 0. { screen.y - into.y } else { into.y + into.h });
        Pose { offset: Vec2::new(-v.x * far.x * (1. - p), -v.y * far.y * (1. - p)), opacity: 1. }
    };
    let leave = |d: Direction| {
        let v = way(d);
        let far = Vec2::new(if v.x < 0. { out.x + out.w } else { screen.x - out.x }, if v.y < 0. { out.y + out.h } else { screen.y - out.y });
        Pose { offset: Vec2::new(v.x * far.x * p, v.y * far.y * p), opacity: 1. }
    };
    let drift = |d: Direction, by: f32, opacity: f32| {
        let v = way(d);
        Pose { offset: Vec2::new(v.x * screen.x * PARALLAX * by, v.y * screen.y * PARALLAX * by), opacity: opacity.clamp(0., 1.) }
    };
    match kind {
        TransitionKind::Dissolve | TransitionKind::SmartAnimate => {
            (Pose { opacity: (1. - p).clamp(0., 1.), ..STILL }, Pose { opacity: p.clamp(0., 1.), ..STILL }, true)
        }
        TransitionKind::MoveIn(d) => (STILL, enter(d), true),
        TransitionKind::MoveOut(d) => (leave(d), STILL, false),
        TransitionKind::Push(d) => (leave(d), enter(d), true),
        TransitionKind::SlideIn(d) => (drift(d, p, 1. - p), enter(d), true),
        TransitionKind::SlideOut(d) => (leave(d), drift(d, p - 1., p), false),
    }
}

pub(super) fn dimmer(slot: u32, id: NodeId, screen: Vec2, color: Color) -> Tree {
    let mut n = Node::rectangle(id, Rect::new(0., 0., screen.x, screen.y));
    n.name = "Backdrop".into();
    n.fills = vec![Paint::solid(color)];
    n.stroke = Default::default();
    Tree::new(Key { slot, id, part: Part::Backdrop }, n)
}

#[inline(never)]
pub(super) fn insert(doc: &mut Document, mut n: Box<Node>, id: NodeId, parent: NodeId) {
    (n.id, n.parent) = (id, Some(parent));
    doc.nodes.insert(id, *n);
    if let Some(p) = doc.nodes.get_mut(&parent) {
        p.children.push(id);
    }
}

/// An invisible box around layers that move or fade as one.
pub(super) fn bundle(part: Part, screen: Vec2, pose: Pose, kids: Vec<Tree>) -> Tree {
    let mut n = Node::frame(NodeId(0), Rect::new(pose.offset.x, pose.offset.y, screen.x, screen.y));
    n.kind = NodeKind::Frame(FrameProps { clips_content: false, ..Default::default() });
    n.fills.clear();
    n.stroke = Default::default();
    n.opacity = pose.opacity;
    Tree { key: Key { slot: 0, id: NodeId(0), part }, old: 0, node: Box::new(n), kids }
}

/// Whether nothing below shows through.
pub(super) fn covers(t: &Tree, screen: Vec2) -> bool {
    let n = &t.node;
    let b = bounds(&n.transform, n.size);
    let full = b.x <= 0. && b.y <= 0. && b.x + b.w >= screen.x && b.y + b.h >= screen.y;
    let fill = n.fills.iter().any(is_opaque) || t.kids.first().is_some_and(|k| k.key.part == Part::Fill && k.node.fills.iter().any(is_opaque));
    full && fill && n.opacity >= 1. && n.corner_radii == [0.; 4]
}

/// The layers at `p`, front to back and children before the frame they are in.
/// Returns whether a layer that lets nothing through was hit.
pub(super) fn hits(t: &Tree, p: Vec2, out: &mut Vec<NodeId>) -> bool {
    let n = &t.node;
    let Some(p) = n.transform.invert().map(|i| i.apply(p)) else { return false };
    let inside = Rect::new(0., 0., n.size.x, n.size.y).contains(p);
    if !inside && n.kind.frame_props().is_some_and(|f| f.clips_content) {
        return false;
    }
    let mut blocked = !matches!(n.kind, NodeKind::BooleanOp(_)) && t.kids.iter().rev().any(|k| hits(k, p, out));
    if inside && t.key.part == Part::Layer {
        out.push(t.key.id);
    }
    blocked |= inside && n.opacity >= 1. && !n.is_mask && n.fills.iter().any(is_opaque);
    blocked
}

/// Calls `f` with every layer and the box it has on the screen, until it returns false.
pub(super) fn each(t: &Tree, parent: Affine, f: &mut dyn FnMut(&Tree, Rect) -> bool) -> bool {
    let at = parent * t.node.transform;
    f(t, bounds(&at, t.node.size)) && t.kids.iter().all(|k| each(k, at, f))
}
