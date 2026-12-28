// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! The arrows from layers to the frames they lead to.

use std::collections::BTreeMap;

use vds_doc::{Action, Document, NodeId, Rect, Vec2};

use super::handles::segment_distance;
use super::{add, center, dist, sub};
use crate::editor::{EditError, EditResult, Editor, node_bounds};
use crate::ops::prototype::{each_action, screen_of, screens};

/// Room between two arrows that share an edge, in page units.
const GAP: f32 = 12.;
const STEPS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    /// Points away from the box.
    pub fn outward(self) -> Vec2 {
        match self {
            Side::Left => Vec2::new(-1., 0.),
            Side::Right => Vec2::new(1., 0.),
            Side::Top => Vec2::new(0., -1.),
            Side::Bottom => Vec2::new(0., 1.),
        }
    }

    fn is_upright(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }

    /// The point of the edge of `r` at `along`, which is a y for left and right and an x for the others.
    fn point(self, r: &Rect, along: f32) -> Vec2 {
        match self {
            Side::Left => Vec2::new(r.x, along),
            Side::Right => Vec2::new(r.x + r.w, along),
            Side::Top => Vec2::new(along, r.y),
            Side::Bottom => Vec2::new(along, r.y + r.h),
        }
    }

    /// Where the edge of `r` begins and how long it is.
    fn span(self, r: &Rect) -> (f32, f32) {
        if self.is_upright() { (r.y, r.h) } else { (r.x, r.w) }
    }
}

/// A cubic curve in page coordinates that leaves a layer and arrives at a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub points: [Vec2; 4],
    /// The edge of the target it arrives at. `None` while the end follows the pointer.
    pub into: Option<Side>,
}

impl Curve {
    fn new(from: Vec2, out: Side, to: Vec2, into: Option<Side>) -> Self {
        let reach = (dist(from, to) * 0.4).clamp(24., 240.);
        let toward = |s: Side| Vec2::new(s.outward().x * reach, s.outward().y * reach);
        let last = into.map_or(to, |s| add(to, toward(s)));
        Self { points: [from, add(from, toward(out)), last, to], into }
    }

    /// The point at `t` from 0 to 1.
    pub fn at(&self, t: f32) -> Vec2 {
        let u = 1. - t;
        let w = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
        self.points.iter().zip(w).fold(Vec2::ZERO, |sum, (p, w)| Vec2::new(sum.x + p.x * w, sum.y + p.y * w))
    }

    /// How far `p` is from the curve.
    pub fn distance(&self, p: Vec2) -> f32 {
        let points: Vec<Vec2> = (0..=STEPS).map(|i| self.at(i as f32 / STEPS as f32)).collect();
        points.windows(2).map(|w| segment_distance(p, w[0], w[1])).fold(f32::MAX, f32::min)
    }

    /// The arrow head, tip first. `len` is in page units: divide pixels by the zoom.
    pub fn arrow(&self, len: f32) -> [Vec2; 3] {
        let tip = self.points[3];
        let d = match self.into {
            Some(s) => s.outward(),
            None => {
                let back = sub(self.at(0.95), tip);
                let l = back.x.hypot(back.y).max(1e-6);
                Vec2::new(back.x / l, back.y / l)
            }
        };
        let base = Vec2::new(tip.x + d.x * len, tip.y + d.y * len);
        let half = len * 0.55;
        [tip, Vec2::new(base.x - d.y * half, base.y + d.x * half), Vec2::new(base.x + d.y * half, base.y - d.x * half)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Navigate,
    Overlay,
    Scroll,
    Variant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub source: NodeId,
    /// The place of the interaction in the list of the layer.
    pub reaction: usize,
    pub dest: NodeId,
    pub kind: LinkKind,
    pub curve: Curve,
}

/// Where a link wants to touch an edge, which link it is, and whether it starts there.
type Port = (f32, usize, bool);

/// The arrows of a page. Links that a copy has from its main component are drawn at the main component only.
pub fn links(doc: &Document, page: NodeId) -> Vec<Link> {
    let mut found: Vec<(NodeId, usize, NodeId, LinkKind)> = Vec::new();
    let mut open = vec![page];
    while let Some(id) = open.pop() {
        let Some(n) = doc.get(id).filter(|n| n.visible) else { continue };
        open.extend(n.children.iter().rev());
        for (i, r) in n.prototype.reactions.iter().enumerate() {
            each_action(&r.actions, &mut |a| {
                let (dest, kind) = match a {
                    Action::Navigate { dest, .. } => (*dest, LinkKind::Navigate),
                    Action::OpenOverlay { dest, .. } | Action::SwapOverlay { dest } => (*dest, LinkKind::Overlay),
                    Action::ScrollTo { dest, .. } => (*dest, LinkKind::Scroll),
                    Action::ChangeTo { dest } => (*dest, LinkKind::Variant),
                    _ => return,
                };
                let link = (n.id, i, dest, kind);
                if dest != n.id && doc.page_of(dest) == Some(page) && !found.contains(&link) {
                    found.push(link);
                }
            });
        }
    }

    struct Ends {
        from: Rect,
        to: Rect,
        out: Side,
        into: Side,
    }
    let ends: Vec<Option<Ends>> = found
        .iter()
        .map(|(source, _, dest, _)| {
            let (from, to) = (node_bounds(doc, *source)?, node_bounds(doc, *dest)?);
            let (out, into) = sides(&from, &to);
            Some(Ends { from, to, out, into })
        })
        .collect();
    // Arrows that share an edge are spread along it, in the order of what is at their other end.
    let mut edges: BTreeMap<(NodeId, Side), Vec<Port>> = BTreeMap::new();
    for (i, e) in ends.iter().enumerate() {
        let Some(e) = e else { continue };
        let across = |side: Side, r: &Rect| if side.is_upright() { center(r).y } else { center(r).x };
        edges.entry((found[i].0, e.out)).or_default().push((across(e.out, &e.to), i, true));
        edges.entry((found[i].2, e.into)).or_default().push((across(e.into, &e.from), i, false));
    }
    let mut spots = vec![[0f32; 2]; found.len()];
    for ((_, side), mut list) in edges {
        list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let Some(e) = list.first().and_then(|l| ends[l.1].as_ref().map(|e| if l.2 { e.from } else { e.to })) else { continue };
        let (start, len) = side.span(&e);
        // A layer sends its arrows from the middle, a frame takes each where it comes in straight.
        let wanted: Vec<f32> = list.iter().map(|l| if l.2 { start + len / 2. } else { l.0 }).collect();
        for (l, at) in list.iter().zip(spread(&wanted, start, len)) {
            spots[l.1][usize::from(!l.2)] = at;
        }
    }
    let mut out = Vec::new();
    for (((source, reaction, dest, kind), e), [from, to]) in found.into_iter().zip(&ends).zip(spots) {
        let Some(e) = e else { continue };
        let curve = Curve::new(e.out.point(&e.from, from), e.out, e.into.point(&e.to, to), Some(e.into));
        out.push(Link { source, reaction, dest, kind, curve });
    }
    out
}

/// Places near `wanted`, which is sorted, on an edge, so that neighbours keep a gap where there is room.
fn spread(wanted: &[f32], start: f32, len: f32) -> Vec<f32> {
    let margin = (len / 4.).min(16.);
    let (lo, hi) = (start + margin, start + len - margin);
    let gap = if wanted.len() > 1 { GAP.min((hi - lo).max(0.) / (wanted.len() - 1) as f32) } else { 0. };
    // Moved as one, so that equal places end up around their middle.
    let shift = |i: usize| (i as f32 - (wanted.len() - 1) as f32 / 2.) * gap;
    let mut out: Vec<f32> = wanted.iter().map(|w| w.clamp(lo, hi.max(lo))).collect();
    if wanted.iter().all(|w| *w == wanted[0]) {
        out.iter_mut().enumerate().for_each(|(i, v)| *v += shift(i));
    }
    for i in 0..out.len() {
        let least = if i == 0 { lo } else { out[i - 1] + gap };
        out[i] = out[i].max(least);
    }
    for i in (0..out.len()).rev() {
        let most = if i + 1 == out.len() { hi.max(lo) } else { out[i + 1] - gap };
        out[i] = out[i].min(most);
    }
    out
}

/// The edges for an arrow, so that it goes straight and stays out of both boxes.
fn sides(from: &Rect, to: &Rect) -> (Side, Side) {
    let gaps = [
        (to.x - (from.x + from.w), Side::Right, Side::Left),
        (from.x - (to.x + to.w), Side::Left, Side::Right),
        (to.y - (from.y + from.h), Side::Bottom, Side::Top),
        (from.y - (to.y + to.h), Side::Top, Side::Bottom),
    ];
    // Side by side wins over one below the other, which is how screens are usually laid out.
    for pair in [&gaps[..2], &gaps[2..]] {
        if let Some(g) = pair.iter().find(|g| g.0 >= 0.) {
            return (g.1, g.2);
        }
    }
    (Side::Right, Side::Right)
}

/// The topmost arrow within `tol` page units of `p`.
pub fn link_at(links: &[Link], p: Vec2, tol: f32) -> Option<usize> {
    if !(p.x.is_finite() && p.y.is_finite()) {
        return None;
    }
    let near = links.iter().enumerate().map(|(i, l)| (i, l.curve.distance(p))).filter(|(_, d)| *d <= tol);
    near.min_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map(|(i, _)| i)
}

/// Where the handles to pull a new arrow from are: the middle of each edge.
pub fn link_handles(doc: &Document, id: NodeId) -> Option<[(Side, Vec2); 4]> {
    let r = node_bounds(doc, id)?;
    Some(Side::ALL.map(|s| (s, s.point(&r, s.span(&r).0 + s.span(&r).1 / 2.))))
}

/// Pulling an arrow from a layer to a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkDrag {
    pub source: NodeId,
}

impl LinkDrag {
    pub fn start(doc: &Document, source: NodeId) -> EditResult<Self> {
        let in_main = vds_doc::enclosing_component(doc, source).is_some();
        if doc.get(source).is_none() || (screen_of(doc, source).is_none() && !in_main) {
            return Err(EditError::invalid("Put the layer into a frame first. Interactions work inside frames."));
        }
        Ok(Self { source })
    }

    /// The frame, or the variant next to the one the layer is in, that would get the arrow at `p`.
    pub fn target(&self, doc: &Document, p: Vec2) -> Option<NodeId> {
        let page = doc.page_of(self.source)?;
        let own = vds_doc::enclosing_component(doc, self.source);
        let mates = own.and_then(|c| vds_doc::variant_set(doc, c)).and_then(|s| doc.get(s)).map(|s| s.children.clone()).unwrap_or_default();
        let screen = screen_of(doc, self.source);
        let all: Vec<NodeId> = screens(doc, page).into_iter().chain(mates).collect();
        let fits = |id: &NodeId| Some(*id) != own && Some(*id) != screen && doc.get(*id).is_some_and(|n| n.visible);
        all.into_iter().rev().filter(fits).find(|id| node_bounds(doc, *id).is_some_and(|r| r.contains(p)))
    }

    /// The arrow to draw while the pointer is at `p`.
    pub fn curve(&self, doc: &Document, p: Vec2) -> Option<Curve> {
        let from = node_bounds(doc, self.source)?;
        let along = |s: Side, r: &Rect| s.span(r).0 + s.span(r).1 / 2.;
        if let Some(to) = self.target(doc, p).and_then(|id| node_bounds(doc, id)) {
            let (out, into) = sides(&from, &to);
            let at = if into.is_upright() { center(&from).y } else { center(&from).x };
            let end = spread(&[at], into.span(&to).0, into.span(&to).1)[0];
            return Some(Curve::new(out.point(&from, along(out, &from)), out, into.point(&to, end), Some(into)));
        }
        let (out, _) = sides(&from, &Rect::new(p.x, p.y, 0., 0.));
        Some(Curve::new(out.point(&from, along(out, &from)), out, p, None))
    }

    /// Makes the link when there is a frame at `p`. Returns the place of the interaction.
    pub fn finish(self, editor: &mut Editor, p: Vec2) -> EditResult<Option<usize>> {
        match self.target(&editor.doc, p) {
            Some(to) => editor.connect(self.source, to).map(Some),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::testing::*;

    #[test]
    fn arrows_go_from_the_layer_to_the_frame() {
        let mut e = editor();
        let page = e.page();
        let a = frame(&mut e, page, 0., 0., 100., 100.);
        let b = frame(&mut e, page, 300., 0., 100., 100.);
        let c = frame(&mut e, page, 0., 300., 100., 100.);
        let r = rect(&mut e, a, 10., 10., 20., 40.);
        e.connect(r, b).unwrap();
        e.connect(b, a).unwrap();
        e.connect(a, c).unwrap();
        let all = links(&e.doc, page);
        let of = |s: NodeId| all.iter().find(|l| l.source == s).unwrap();
        assert_eq!(all.len(), 3);
        let l = of(r);
        assert_eq!((l.curve.points[0], l.curve.points[3], l.curve.into), (Vec2::new(30., 30.), Vec2::new(300., 30.), Some(Side::Left)));
        assert_eq!((of(b).curve.points[0].x, of(b).curve.into), (300., Some(Side::Right)));
        assert_eq!((of(a).curve.points[0].y, of(a).curve.into), (100., Some(Side::Top)));
        let i = all.iter().position(|l| l.source == r).unwrap();
        let mid = l.curve.at(0.5);
        assert_eq!(link_at(&all, Vec2::new(mid.x, mid.y + 3.), 4.), Some(i));
        assert_eq!(link_at(&all, Vec2::new(mid.x, mid.y - 60.), 4.), None);
        assert_eq!(link_at(&all, Vec2::new(f32::NAN, 0.), 4.), None);
        let head = l.curve.arrow(8.);
        assert_eq!(head[0], l.curve.points[3]);
        assert!(head[1].x == 292. && head[2].x == 292.);
        e.set_visible(&[a], false).unwrap();
        assert_eq!(links(&e.doc, page).len(), 1);
    }

    #[test]
    fn arrows_on_one_edge_do_not_cover_each_other() {
        let mut e = editor();
        let page = e.page();
        let a = frame(&mut e, page, 0., 0., 100., 100.);
        let b = frame(&mut e, page, 300., 0., 100., 100.);
        for y in [40., 42., 44.] {
            let r = rect(&mut e, a, 10., y, 10., 10.);
            e.connect(r, b).unwrap();
        }
        let ends: Vec<f32> = links(&e.doc, page).iter().map(|l| l.curve.points[3].y).collect();
        assert!(ends.windows(2).all(|w| w[1] - w[0] >= GAP - 0.01), "{ends:?}");
        assert!(ends.iter().all(|y| (0. ..=100.).contains(y)));
        assert_eq!(spread(&[5., 5., 5.], 0., 10.).len(), 3);
        assert!(spread(&[1e9, 1e9], 0., 0.).iter().all(|v| *v == 0.));
        // One on top of the other goes around.
        e.place(&[b], crate::ops::Placement { x: Some(5.), ..Default::default() }).unwrap();
        assert!(links(&e.doc, page).iter().all(|l| l.curve.into == Some(Side::Right)));
    }

    #[test]
    fn a_new_arrow_is_pulled_to_a_frame() {
        let mut e = editor();
        let page = e.page();
        let a = frame(&mut e, page, 0., 0., 100., 100.);
        let b = frame(&mut e, page, 300., 0., 100., 100.);
        rect(&mut e, b, 0., 0., 100., 100.);
        let r = rect(&mut e, a, 10., 10., 20., 20.);
        assert!(link_handles(&e.doc, r).unwrap().contains(&(Side::Right, Vec2::new(30., 20.))));
        let d = LinkDrag::start(&e.doc, r).unwrap();
        assert_eq!((d.target(&e.doc, Vec2::new(50., 50.)), d.target(&e.doc, Vec2::new(350., 50.))), (None, Some(b)));
        let free = d.curve(&e.doc, Vec2::new(200., 20.)).unwrap();
        assert_eq!((free.points[3], free.into), (Vec2::new(200., 20.), None));
        assert_eq!(d.curve(&e.doc, Vec2::new(350., 50.)).unwrap().into, Some(Side::Left));
        assert_eq!(d.clone().finish(&mut e, Vec2::new(200., 20.)).unwrap(), None);
        one_step(&mut e, |e| assert_eq!(d.finish(e, Vec2::new(350., 50.)).unwrap(), Some(0)));
        let loose = rect(&mut e, page, 0., 500., 5., 5.);
        assert!(LinkDrag::start(&e.doc, loose).is_err());
    }
}
