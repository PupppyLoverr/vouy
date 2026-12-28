//! Spatial index of world-space bounds per page, plus a node snapshot used to
//! work out which page regions changed between document revisions.
//!
//! The index is hierarchical: every node stores the AABB of its whole drawn
//! subtree (including stroke / shadow / blur overflow, clipped by clipping
//! frames). The renderer walks the normal tree but skips any child whose
//! subtree box misses the window being painted.

use crate::geom::{to_sk_transform, transformed_bounds};
use crate::lens::Reach;
use vds_doc::{Document, Effect, Node, NodeId, NodeKind};
use std::collections::{BTreeSet, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;
use tiny_skia as sk;

/// Multiplicative hasher for dense integer ids (SipHash is needlessly slow
/// for the per-node maps rebuilt on every revision).
#[derive(Default, Clone, Copy)]
pub(crate) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(*b as u64);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn finish(&self) -> u64 {
        // fold the high bits down: hashbrown uses both ends
        self.0 ^ (self.0 >> 32)
    }
}

pub(crate) type IdMap<V> = HashMap<NodeId, V, BuildHasherDefault<IdHasher>>;

/// Axis-aligned box in page space: (x0, y0, x1, y1).
pub(crate) type B = (f32, f32, f32, f32);

pub(crate) const EMPTY: B = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);

pub(crate) fn is_empty(b: B) -> bool {
    b.0 > b.2 || b.1 > b.3
}

pub(crate) fn union(a: B, b: B) -> B {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

pub(crate) fn intersect(a: B, b: B) -> B {
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}

pub(crate) fn overlaps(a: B, b: B) -> bool {
    a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3 && !is_empty(a) && !is_empty(b)
}

/// Extra extent (local units) around the node bounds touched by strokes and
/// effects. Shared with the renderer's own culling so both agree exactly.
pub(crate) fn node_margin(n: &Node) -> f32 {
    let mut m = 0.0f32;
    let has_stroke_paint = n.stroke.paints.iter().any(|p| p.visible) && (n.stroke.weight > 0.0 || n.stroke.side_weights.is_some());
    if has_stroke_paint {
        let sw = n.stroke.side_weights.map(|s| s.iter().cloned().fold(0.0, f32::max)).unwrap_or(0.0);
        m = m.max(n.stroke.weight.max(sw) * 2.0);
        if crate::vectorops::has_end_marks(n) {
            m = m.max(crate::vectorops::mark_reach(n.stroke.start, n.stroke.weight).max(crate::vectorops::mark_reach(n.stroke.end, n.stroke.weight)));
        }
    }
    for e in vds_doc::shown_effects(&n.effects) {
        match e {
            Effect::DropShadow { offset, radius, spread, visible: true, .. } => {
                m = m.max(offset.x.abs().max(offset.y.abs()) + spread.max(0.0) + radius.min(vds_doc::MAX_BLUR) * 1.6 + 2.0)
            }
            Effect::LayerBlur { visible: true, .. } => m = m.max(e.blur_radius() * 1.6 + 2.0),
            Effect::Texture(t) if t.visible => m = m.max(t.radius.max(0.0) + 2.0),
            _ => {}
        }
    }
    if let NodeKind::Text(t) = &n.kind {
        m = m.max(t.style.font_size * 2.0);
    }
    if matches!(n.kind, NodeKind::Sticky(_)) {
        m = m.max(crate::board::sticky_shadow_reach(n.size));
    }
    if matches!(n.kind, NodeKind::BoardSection(_)) {
        // the title pill above the box
        m = m.max(vds_doc::SECTION_TITLE_REACH);
    }
    m
}

/// How far (local units) pixels of this node's shadows depend on content
/// outside the node's own footprint. A tile must be rendered with at least
/// this much padding for blurs to match a full-page render.
fn shadow_reach(n: &Node) -> f32 {
    let mut r = 0.0f32;
    for e in vds_doc::shown_effects(&n.effects) {
        match e {
            Effect::DropShadow { offset, radius, spread, visible: true, .. } => {
                r = r.max(offset.x.abs().max(offset.y.abs()) + spread.max(0.0) + radius.min(vds_doc::MAX_BLUR) * 1.6 + 2.0)
            }
            Effect::InnerShadow { offset, radius, spread, visible: true, .. } => {
                r = r.max(offset.x.abs().max(offset.y.abs()) + spread.abs() + radius.min(vds_doc::MAX_BLUR) * 1.6 + 2.0)
            }
            _ => {}
        }
    }
    r
}

/// Whether the node itself blurs or bends what lies behind it.
pub(crate) fn reads_backdrop(n: &Node) -> bool {
    vds_doc::shown_effects(&n.effects).any(|e| (matches!(e, Effect::BackgroundBlur { .. }) && e.blur_radius() > 0.0) || matches!(e, Effect::Glass(g) if g.visible))
}

/// How a node reads pixels around the one being drawn.
#[derive(Clone, Debug)]
pub(crate) enum Reads {
    /// Its own outline, this far away (local units).
    Shadow(f32),
    /// What it drew itself, this far away (local units).
    Own(f32),
    /// The layers behind it: radius of the background blur.
    Behind(f32),
    /// The layers behind it, through glass on a layer with this smaller side.
    Glass(vds_doc::GlassEffect, f32),
}

impl Reads {
    /// Device pixels read around a pixel in the picture being drawn, when one local unit is `scale` device pixels.
    fn near(&self, scale: f32) -> f32 {
        match self {
            Reads::Shadow(r) => r * scale,
            Reads::Own(r) => r * scale + 8.0,
            Reads::Behind(radius) => Reach::of_blur(*radius, scale).near(),
            Reads::Glass(g, side) => Reach::of_glass(g, *side, scale).near(),
        }
    }

    /// How far away (local units) a change behind the node shows in it.
    fn spread(&self) -> f32 {
        match self {
            Reads::Shadow(_) | Reads::Own(_) => 0.0,
            Reads::Behind(radius) => radius * 1.6,
            Reads::Glass(g, side) => {
                let r = Reach::of_glass(g, *side, 1.0);
                r.shift + g.clamped().frost * 1.6
            }
        }
    }
}

/// A node that reads pixels around the one being drawn.
#[derive(Clone, Debug)]
pub(crate) struct Reader {
    pub id: NodeId,
    pub bounds: B,
    /// Page units per local unit.
    pub scale: f32,
    pub reads: Reads,
}

/// Device pixels around `area` (page space) that have to be drawn so that its own pixels are
/// right. Glass over glass adds up: the one above reads pixels for which the one below reads others.
///
/// Also returns which part (page space) of each glass and background blur is looked at.
pub(crate) fn padding(readers: &[Reader], area: B, scale: f32) -> (f32, HashMap<NodeId, B>) {
    let (mut need, mut shadows, mut wanted) = (area, 0.0f32, HashMap::new());
    for r in readers.iter().rev() {
        if !overlaps(r.bounds, need) {
            continue;
        }
        let near = r.reads.near(r.scale * scale);
        if matches!(r.reads, Reads::Shadow(_)) {
            if overlaps(r.bounds, area) {
                shadows = shadows.max(near);
            }
            continue;
        }
        wanted.insert(r.id, need);
        need = union(need, grow(intersect(r.bounds, need), near / scale));
    }
    let sides = [area.0 - need.0, area.1 - need.1, need.2 - area.2, need.3 - area.3];
    (sides.iter().fold(0.0f32, |a, b| a.max(*b * scale)).max(shadows), wanted)
}

fn grow(b: B, by: f32) -> B {
    (b.0 - by, b.1 - by, b.2 + by, b.3 + by)
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// Page-space bounds of the node and everything it draws (empty if hidden).
    pub bounds: B,
    pub parent: Option<NodeId>,
    /// Has a visible layer blur: any change below it spreads over its bounds.
    pub blur_container: bool,
    pub mask: bool,
    pub boolean: bool,
}

/// Cached world bounds for one page, rebuilt when the revision changes.
#[derive(Default)]
pub struct SceneIndex {
    page: Option<NodeId>,
    rev: u64,
    built: bool,
    pub(crate) entries: IdMap<Entry>,
    /// Nodes with blur-like effects, in the order they are applied while drawing.
    pub(crate) readers: Vec<Reader>,
}

impl SceneIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Rebuilds if `rev` or `page` differ from the cached build. Returns the
    /// previous entries when a rebuild happened.
    pub(crate) fn ensure_prev(&mut self, doc: &Document, page: NodeId, rev: u64) -> Option<IdMap<Entry>> {
        if self.built && self.page == Some(page) && self.rev == rev {
            return None;
        }
        let prev = std::mem::take(&mut self.entries);
        self.entries.reserve(prev.len());
        self.readers.clear();
        self.page = Some(page);
        self.rev = rev;
        self.built = true;
        if let Some(p) = doc.get(page) {
            let id = sk::Transform::identity();
            for c in &p.children {
                self.build(doc, *c, id, Some(page));
            }
        }
        Some(prev)
    }

    /// Brings the index from revision `from` to `rev` when only properties of `touched` layers
    /// differ. Returns the entries before of all layers whose entry was made again, or `None`
    /// when the whole index has to be built.
    pub(crate) fn patch(&mut self, doc: &Document, page: NodeId, from: u64, rev: u64, touched: &BTreeSet<NodeId>) -> Option<IdMap<Entry>> {
        if !self.built || self.page != Some(page) || self.rev != from || touched.contains(&page) {
            return None;
        }
        let up = |id: NodeId| std::iter::successors(self.entries.get(&id).and_then(|e| e.parent), |p| self.entries.get(p).and_then(|e| e.parent));
        let mut part = SceneIndex::new();
        let mut holders: Vec<(usize, NodeId)> = Vec::new();
        for id in touched.iter().filter(|id| self.entries.contains_key(id)) {
            let mut path: Vec<NodeId> = up(*id).filter(|p| *p != page).collect();
            if path.iter().any(|p| touched.contains(p)) {
                continue;
            }
            path.reverse();
            let mut ts = sk::Transform::identity();
            for (depth, p) in path.iter().enumerate() {
                holders.push((depth, *p));
                ts = ts.pre_concat(to_sk_transform(&vds_doc::resolve_node(doc, doc.get(*p)?).transform));
            }
            part.build(doc, *id, ts, Some(path.last().copied().unwrap_or(page)));
        }
        holders.sort_unstable();
        holders.dedup();
        // The deepest first, so that each one finds its children done.
        for (_, id) in holders.into_iter().rev() {
            let mut ts = sk::Transform::identity();
            let mut path: Vec<NodeId> = up(id).filter(|p| *p != page).collect();
            path.reverse();
            for p in &path {
                ts = ts.pre_concat(to_sk_transform(&vds_doc::resolve_node(doc, doc.get(*p)?).transform));
            }
            let kept = &self.entries;
            let mut known = true;
            part.visit(doc, id, ts, Some(path.last().copied().unwrap_or(page)), &mut |part, c, _| {
                let found = part.entries.get(&c).or_else(|| kept.get(&c)).map(|e| e.bounds);
                known &= found.is_some();
                found.unwrap_or(EMPTY)
            });
            if !known {
                return None;
            }
        }
        // The order of the readers is the order of drawing, so each one stays where it is.
        let mut fresh: HashMap<NodeId, std::collections::VecDeque<Reader>> = HashMap::new();
        for r in part.readers {
            fresh.entry(r.id).or_default().push_back(r);
        }
        let mut readers = Vec::new();
        for (at, r) in self.readers.iter().enumerate().filter(|(_, r)| part.entries.contains_key(&r.id)) {
            readers.push((at, fresh.get_mut(&r.id)?.pop_front()?));
        }
        if fresh.values().any(|left| !left.is_empty()) {
            return None;
        }
        for (at, r) in readers {
            self.readers[at] = r;
        }
        self.rev = rev;
        Some(part.entries.into_iter().filter_map(|(id, e)| Some((id, self.entries.insert(id, e)?))).collect())
    }

    /// Where this index is not what a new one would be. For checks in debug builds.
    pub(crate) fn differs(&self, doc: &Document, page: NodeId, rev: u64) -> Option<String> {
        let mut new = SceneIndex::new();
        new.ensure(doc, page, rev);
        if new.entries.len() != self.entries.len() || new.readers.len() != self.readers.len() {
            return Some(format!("{} entries, not {}", self.entries.len(), new.entries.len()));
        }
        let entry = new.entries.iter().find(|(id, e)| format!("{:?}", self.entries.get(id)) != format!("{:?}", Some(e)));
        let reader = new.readers.iter().zip(&self.readers).find(|(a, b)| format!("{a:?}") != format!("{b:?}"));
        entry.map(|(id, e)| format!("{id:?}: {:?}, not {e:?}", self.entries.get(id))).or(reader.map(|r| format!("{r:?}")))
    }

    pub fn ensure(&mut self, doc: &Document, page: NodeId, rev: u64) {
        self.ensure_prev(doc, page, rev);
    }

    /// Forgets the cached build so the next `ensure` rebuilds.
    pub fn clear(&mut self) {
        self.built = false;
        self.entries.clear();
    }

    /// True unless the subtree of `id` is known to miss `win`.
    pub(crate) fn may_touch(&self, id: NodeId, win: B) -> bool {
        match self.entries.get(&id) {
            Some(e) => overlaps(e.bounds, win),
            None => true,
        }
    }

    /// Page-space bounds (x0, y0, x1, y1) of a node's drawn subtree, if indexed and visible.
    pub fn bounds_of(&self, id: NodeId) -> Option<(f32, f32, f32, f32)> {
        self.entries.get(&id).map(|e| e.bounds).filter(|b| !is_empty(*b))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn build(&mut self, doc: &Document, id: NodeId, parent_ts: sk::Transform, parent: Option<NodeId>) -> B {
        self.visit(doc, id, parent_ts, parent, &mut |this, c, ts| this.build(doc, c, ts, Some(id)))
    }

    /// Makes the entry of `id`. `child` gives the bounds of each layer inside.
    fn visit(&mut self, doc: &Document, id: NodeId, parent_ts: sk::Transform, parent: Option<NodeId>, child: &mut dyn FnMut(&mut Self, NodeId, sk::Transform) -> B) -> B {
        let Some(n) = doc.get(id) else { return EMPTY };
        let n = &*vds_doc::resolve_node(doc, n);
        let ts = parent_ts.pre_concat(to_sk_transform(&n.transform));
        let drawn = n.visible && !matches!(n.kind, NodeKind::Unknown { .. } | NodeKind::Page { .. });
        let m = node_margin(n);
        let mut sub = if drawn { transformed_bounds(&ts, -m, -m, n.size.x + 2.0 * m, n.size.y + 2.0 * m) } else { EMPTY };
        let boolean = matches!(n.kind, NodeKind::BooleanOp(_));
        let sc = (ts.sx * ts.sy - ts.kx * ts.ky).abs().sqrt().max(1e-6);
        if drawn && !is_empty(sub) && reads_backdrop(n) {
            // Before the children, which are drawn over it.
            for e in vds_doc::shown_effects(&n.effects) {
                let reads = match e {
                    Effect::BackgroundBlur { .. } if e.blur_radius() > 0.0 => Reads::Behind(e.blur_radius()),
                    Effect::Glass(g) if g.visible => Reads::Glass(g.clone(), n.size.x.min(n.size.y)),
                    _ => continue,
                };
                self.readers.push(Reader { id, bounds: sub, scale: sc, reads });
            }
        }
        let draws_kids = !n.children.is_empty() && !boolean;
        let mut kids = EMPTY;
        for c in &n.children {
            let cb = child(self, *c, ts);
            if draws_kids && drawn {
                kids = union(kids, cb);
            }
        }
        if !is_empty(kids) {
            if n.kind.frame_props().map(|f| f.clips_content).unwrap_or(false) {
                kids = intersect(kids, transformed_bounds(&ts, 0.0, 0.0, n.size.x, n.size.y));
            }
            if !is_empty(kids) {
                sub = union(sub, kids);
            }
        }
        let own = vds_doc::shown_effects(&n.effects).fold(0.0f32, |r, e| match e {
            Effect::LayerBlur { .. } => r.max(e.blur_radius() * 1.6),
            Effect::Texture(t) if t.visible => r.max(t.radius.max(0.0)),
            _ => r,
        });
        let layer_blur = vds_doc::shown_effects(&n.effects).any(|e| matches!(e, Effect::LayerBlur { .. }) && e.blur_radius() > 0.0);
        if drawn && !is_empty(sub) {
            for (reach, reads) in [(shadow_reach(n), Reads::Shadow as fn(f32) -> Reads), (own, Reads::Own)] {
                if reach > 0.0 {
                    self.readers.push(Reader { id, bounds: sub, scale: sc, reads: reads(reach) });
                }
            }
        }
        self.entries.insert(id, Entry { bounds: sub, parent, blur_container: layer_blur, mask: n.is_mask, boolean });
        sub
    }
}

/// Snapshot of every node of the page as of the last sync; compared against
/// the live document to find what changed.
#[derive(Default)]
pub(crate) struct Differ {
    snap: IdMap<Snap>,
}

/// Result of comparing a revision against the previous one.
pub(crate) struct Changes {
    /// Nothing is known about the previous state: drop everything.
    pub all: bool,
    /// Page-space regions whose pixels may differ.
    pub rects: Vec<B>,
    /// Parts of glass and background blurs that show a changed region. Their edge is only known
    /// to a few device pixels.
    pub seen: Vec<B>,
}

fn same_ignoring_structure(a: &Node, b: &Node) -> bool {
    if a == b {
        return true;
    }
    let mut t = b.clone();
    t.children = a.children.clone();
    t.parent = a.parent;
    t == *a
}

/// A layer as it was drawn last. It is shared with the document, so it is no second copy.
#[derive(Clone)]
struct Snap {
    node: Arc<Node>,
    /// Stands for the values of the variables it is bound to.
    values: u64,
}

impl Snap {
    fn of(doc: &Document, node: &Node) -> Self {
        let shared = doc.nodes.shared(&node.id).filter(|n| std::ptr::eq(&***n, node));
        Self { node: shared.cloned().unwrap_or_else(|| Arc::new(node.clone())), values: vds_doc::bound_values(doc, node) }
    }
}

impl PartialEq for Snap {
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values && (Arc::ptr_eq(&self.node, &other.node) || self.node == other.node)
    }
}

impl Differ {
    pub fn reset(&mut self) {
        self.snap.clear();
    }

    /// Compares the live page (indexed in `new`, previously indexed in `old`)
    /// with the snapshot and refreshes the snapshot. With `only`, no other layer changed, and `old`
    /// has just the entries that differ.
    pub fn diff(&mut self, doc: &Document, page: NodeId, old: &IdMap<Entry>, new: &SceneIndex, only: Option<&BTreeSet<NodeId>>) -> Changes {
        let first = self.snap.is_empty();
        let mut rects: Vec<B> = Vec::new();
        let mut seen: Vec<B> = Vec::new();
        // nodes whose change can spread to ancestors (blur layers, masks, boolean ops)
        let mut spread: Vec<NodeId> = Vec::new();
        let mut all = first;

        let before = |id: &NodeId| old.get(id).or_else(|| only.and_then(|_| new.entries.get(id)));
        let obounds = |id: &NodeId| before(id).map(|e| e.bounds).unwrap_or(EMPTY);
        let nbounds = |id: &NodeId| new.entries.get(id).map(|e| e.bounds).unwrap_or(EMPTY);
        let is_mask = |id: &NodeId| new.entries.get(id).is_some_and(|e| e.mask) || before(id).is_some_and(|e| e.mask);

        // page node itself (background colour etc.)
        if let (Some(p), Some(s)) = (doc.get(page), self.snap.get(&page)) {
            if !same_ignoring_structure(&s.node, p) {
                all = true;
            }
        }
        if let Some(p) = doc.get(page) {
            let changed_children = self.snap.get(&page).map(|s| s.node.children != p.children).unwrap_or(true);
            if changed_children {
                self.children_delta(
                    self.snap.get(&page).map(|s| s.node.children.clone()).unwrap_or_default(),
                    &p.children,
                    &obounds,
                    &nbounds,
                    &is_mask,
                    &mut rects,
                    &mut spread,
                );
            }
            self.snap.insert(page, Snap::of(doc, p));
        }

        let every = only.is_none().then(|| new.entries.iter()).into_iter().flatten();
        let some = only.into_iter().flatten().filter_map(|id| Some((id, new.entries.get(id)?)));
        for (id, ne) in every.chain(some) {
            let Some(live) = doc.get(*id) else { continue };
            // The values of bound variables are compared too, so editing a variable or a
            // mode dirties exactly the nodes whose drawn values changed.
            let live = &Snap::of(doc, live);
            match self.snap.get(id) {
                None => {
                    rects.push(ne.bounds);
                    spread.push(*id);
                    self.snap.insert(*id, live.clone());
                }
                Some(s) if s == live => {}
                Some(s) => {
                    let props_changed = s.values != live.values || !same_ignoring_structure(&s.node, &live.node);
                    if props_changed {
                        rects.push(obounds(id));
                        rects.push(ne.bounds);
                        spread.push(*id);
                        if s.node.is_mask != live.node.is_mask {
                            spread.push(*id);
                        }
                    }
                    if s.node.children != live.node.children {
                        self.children_delta(s.node.children.clone(), &live.node.children, &obounds, &nbounds, &is_mask, &mut rects, &mut spread);
                        spread.push(*id);
                    }
                    self.snap.insert(*id, live.clone());
                }
            }
        }
        // removed nodes
        let gone: Vec<NodeId> = if only.is_some() { Vec::new() } else { self.snap.keys().filter(|k| **k != page && !new.entries.contains_key(k)).copied().collect() };
        for g in gone {
            rects.push(obounds(&g));
            self.snap.remove(&g);
        }

        if !all {
            // ancestors that re-blur / re-mask / re-union what changed below them
            let mut extra: Vec<B> = Vec::new();
            for id in spread {
                let Some(e) = new.entries.get(&id).or_else(|| before(&id)) else { continue };
                if e.mask {
                    // a mask clips every sibling that follows it
                    if let Some(sibs) = e.parent.and_then(|p| doc.get(p)).map(|p| &p.children) {
                        if let Some(pos) = sibs.iter().position(|c| *c == id) {
                            for c in &sibs[pos + 1..] {
                                extra.push(obounds(c));
                                extra.push(nbounds(c));
                            }
                        }
                    }
                }
                let mut parent = e.parent;
                while let Some(p) = parent {
                    let Some(pe) = new.entries.get(&p) else { break };
                    if pe.blur_container || pe.boolean {
                        extra.push(pe.bounds);
                        extra.push(obounds(&p));
                    }
                    parent = pe.parent;
                }
            }
            rects.extend(extra);
            rects.retain(|r| !is_empty(*r));
            if !rects.is_empty() {
                // Glass and background blurs show what lies behind and around them, from back to front.
                for r in new.readers.iter().filter(|r| matches!(r.reads, Reads::Behind(_) | Reads::Glass(..))) {
                    let spread = r.reads.spread() * r.scale;
                    let near = grow(r.bounds, spread);
                    let hit = rects.iter().chain(&seen).filter(|c| overlaps(**c, near)).map(|c| intersect(grow(*c, spread), r.bounds)).fold(EMPTY, union);
                    if is_empty(hit) {
                        continue;
                    }
                    seen.push(hit);
                    let mut parent = new.entries.get(&r.id).and_then(|e| e.parent);
                    while let Some(e) = parent.and_then(|p| new.entries.get(&p)) {
                        if e.blur_container {
                            seen.push(e.bounds);
                        }
                        parent = e.parent;
                    }
                }
            }
        }
        Changes { all, rects, seen }
    }

    /// A layer whose snapshot is not up to date. For checks in debug builds.
    pub(crate) fn misses(&self, doc: &Document, new: &SceneIndex) -> Option<NodeId> {
        // A layer with a value that is not a number never equals itself.
        #[allow(clippy::eq_op)]
        let same = |id: &NodeId| doc.get(*id).is_none_or(|n| n != n || self.snap.get(id) == Some(&Snap::of(doc, n)));
        new.entries.keys().copied().find(|id| !same(id))
    }

    /// Dirty regions for an edit of a child list: everything between the first
    /// and last position that differs (inserts, removals, z-order moves).
    #[allow(clippy::too_many_arguments)]
    fn children_delta(
        &self,
        old: Vec<NodeId>,
        new: &[NodeId],
        obounds: &dyn Fn(&NodeId) -> B,
        nbounds: &dyn Fn(&NodeId) -> B,
        is_mask: &dyn Fn(&NodeId) -> bool,
        rects: &mut Vec<B>,
        spread: &mut Vec<NodeId>,
    ) {
        let pre = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let suf = old[pre..].iter().rev().zip(new[pre..].iter().rev()).take_while(|(a, b)| a == b).count();
        let mut masks = false;
        for id in &old[pre..old.len() - suf] {
            rects.push(obounds(id));
            spread.push(*id);
            masks |= is_mask(id);
        }
        for id in &new[pre..new.len() - suf] {
            rects.push(nbounds(id));
            spread.push(*id);
            masks |= is_mask(id);
        }
        if masks {
            // a mask added / removed / moved changes every sibling after it
            for id in &new[pre..] {
                rects.push(nbounds(id));
                rects.push(obounds(id));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::{Affine, Color, Rect, Vec2};

    /// Pages > frames > groups of layers, some with shadows, blurs and masks.
    fn sample() -> (Document, NodeId, Vec<NodeId>) {
        let mut doc = Document::new("t");
        let page = doc.add_page("p");
        let mut all = Vec::new();
        for i in 0..6 {
            let frame = doc.alloc_id();
            let mut n = Node::frame(frame, Rect::new(i as f32 * 130.0, 0.0, 120.0, 200.0));
            if i % 2 == 0 {
                n.effects = vec![Effect::DropShadow { color: Color::BLACK, offset: Vec2::new(0.0, 4.0), radius: 8.0, spread: 0.0, visible: true, show_behind: false }];
            }
            doc.insert(page, n).unwrap();
            all.push(frame);
            for k in 0..5 {
                let id = doc.alloc_id();
                let mut n = Node::rectangle(id, Rect::new(k as f32 * 20.0, k as f32 * 30.0, 30.0, 30.0));
                n.is_mask = k == 2 && i == 3;
                if k == 4 {
                    n.effects = vec![Effect::BackgroundBlur { radius: 6.0, visible: true, progressive: None }];
                }
                doc.insert(frame, n).unwrap();
                all.push(id);
            }
        }
        (doc, page, all)
    }

    #[test]
    fn a_patched_index_is_the_same_as_a_new_one() {
        let (mut doc, page, all) = sample();
        let mut idx = SceneIndex::new();
        idx.ensure(&doc, page, 1);
        let mut dice = 7u64;
        let mut roll = |n: usize| {
            dice = dice.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (dice >> 33) as usize % n
        };
        for rev in 1..300 {
            let mut touched = BTreeSet::new();
            for _ in 0..1 + roll(3) {
                let id = all[roll(all.len())];
                let n = doc.get_mut(id).unwrap();
                match roll(4) {
                    0 => n.transform = Affine::translate(roll(300) as f32, roll(300) as f32),
                    1 => n.size = Vec2::new(1.0 + roll(200) as f32, 1.0 + roll(200) as f32),
                    2 => n.visible = !n.visible,
                    _ => n.opacity = roll(100) as f32 / 100.0,
                }
                touched.insert(id);
            }
            // Hiding a layer with a shadow takes it from the readers, which needs a new index.
            if idx.patch(&doc, page, rev, rev + 1, &touched).is_none() {
                idx.ensure(&doc, page, rev + 1);
            }
            assert_eq!(idx.differs(&doc, page, rev + 1), None);
        }
    }

    #[test]
    fn a_patch_needs_the_revision_before() {
        let (doc, page, all) = sample();
        let mut idx = SceneIndex::new();
        let one = BTreeSet::from([all[0]]);
        assert!(idx.patch(&doc, page, 1, 2, &one).is_none());
        idx.ensure(&doc, page, 1);
        assert!(idx.patch(&doc, page, 2, 3, &one).is_none());
        assert!(idx.patch(&doc, page, 1, 2, &BTreeSet::from([page])).is_none());
        assert!(idx.patch(&doc, page, 1, 2, &one).is_some());
    }
}
