//! Handles inside a shape: corner radii, the arc of an ellipse, and the points of polygons and stars.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use vds_doc::{Affine, ArcData, Node, NodeId, NodeKind, Vec2, resolve_node};

use super::{Mods, dist};
use crate::editor::{Editor, edit_each};
use crate::ops::{LookChange, MAX_SHAPE_POINTS};

const ANGLE_STEP: f32 = PI / 12.;
/// Distance of a radius handle from its corner when there is no radius to show, in pixels.
const MIN_INSET: f32 = 14.;
/// Shapes shorter than this on screen show no handles, in pixels.
const MIN_SHOWN: f32 = 40.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeHandle {
    /// The radius of a corner, counted clockwise from the top left. Polygons and stars have only the first.
    Radius(usize),
    /// Where the arc of an ellipse begins. Dragging it turns the whole arc.
    ArcStart,
    /// Where the arc ends. On a whole ellipse this opens it.
    ArcEnd,
    /// The hole of an ellipse.
    InnerRadius,
    /// How deep the corners of a star go in.
    StarRatio,
    /// The number of points of a polygon or star.
    PointCount,
}

/// A handle to draw, in page coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeMark {
    pub handle: ShapeHandle,
    pub at: Vec2,
}

/// The handles of a layer at `zoom` screen pixels per page unit. Empty when it has none or is too small.
pub fn shape_marks(editor: &Editor, id: NodeId, zoom: f32) -> Vec<ShapeMark> {
    let Some(n) = editor.doc.get(id) else { return Vec::new() };
    let world = editor.doc.world_transform(id);
    let n = &*resolve_node(&editor.doc, n);
    let unit = zoom * world.a.hypot(world.b).min(world.c.hypot(world.d));
    if !(unit.is_finite() && unit > 1e-6) || n.size.x.min(n.size.y) * unit < MIN_SHOWN {
        return Vec::new();
    }
    marks_in(n, MIN_INSET / unit).into_iter().map(|(handle, p)| ShapeMark { handle, at: world.apply(p) }).collect()
}

/// The handle within `tol` page units of the page point `p`.
pub fn hit_shape_handle(marks: &[ShapeMark], p: Vec2, tol: f32) -> Option<ShapeHandle> {
    marks.iter().map(|m| (m.handle, dist(m.at, p))).filter(|(_, d)| *d <= tol).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(h, _)| h)
}

fn marks_in(n: &Node, inset: f32) -> Vec<(ShapeHandle, Vec2)> {
    let (w, h) = (n.size.x, n.size.y);
    let most = w.min(h) / 2.;
    match &n.kind {
        NodeKind::Ellipse(arc) => {
            let (start, sweep) = span(arc);
            let mid = |r: f32| (r + arc.inner_radius.clamp(0., 1.)) / 2.;
            let whole = sweep >= TAU - 1e-3;
            let mut out = vec![(ShapeHandle::ArcEnd, on_ellipse(n, start + sweep, if whole { 0.8 } else { mid(1.) }))];
            if !whole {
                out.push((ShapeHandle::ArcStart, on_ellipse(n, start, mid(1.))));
            }
            let across = if whole { start + PI } else { start + sweep / 2. };
            out.push((ShapeHandle::InnerRadius, on_ellipse(n, across, if whole && arc.inner_radius <= 0. { 0. } else { arc.inner_radius.clamp(0., 1.) })));
            out
        }
        NodeKind::Polygon { count } => {
            let points = outline(n, *count, 1.);
            vec![
                (ShapeHandle::Radius(0), toward(points[0], Vec2::new(w / 2., h / 2.), n.corner_radii[0].clamp(inset, most.max(inset)))),
                (ShapeHandle::PointCount, points[1]),
            ]
        }
        NodeKind::Star { count, inner_ratio } => {
            let points = outline(n, *count, *inner_ratio);
            vec![
                (ShapeHandle::Radius(0), toward(points[0], Vec2::new(w / 2., h / 2.), n.corner_radii[0].clamp(inset, most.max(inset)))),
                (ShapeHandle::StarRatio, points[1]),
                (ShapeHandle::PointCount, points[2]),
            ]
        }
        kind if matches!(kind, NodeKind::Rectangle | NodeKind::Section) || kind.frame_props().is_some() => (0..4)
            .map(|i| {
                let r = n.corner_radii[i].min(most).max(inset);
                let x = if matches!(i, 0 | 3) { r } else { w - r };
                let y = if i < 2 { r } else { h - r };
                (ShapeHandle::Radius(i), Vec2::new(x, y))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Where an arc starts and how far it runs clockwise, as the renderer reads it.
fn span(arc: &ArcData) -> (f32, f32) {
    let raw = arc.end - arc.start;
    let sweep = if raw.abs() >= TAU - 1e-4 { TAU } else { raw.rem_euclid(TAU) };
    (arc.start, sweep)
}

fn on_ellipse(n: &Node, angle: f32, r: f32) -> Vec2 {
    let (rx, ry) = (n.size.x / 2., n.size.y / 2.);
    Vec2::new(rx + rx * r * angle.cos(), ry + ry * r * angle.sin())
}

/// The corners of a polygon (`ratio` 1) or star as they are drawn: stretched to the box.
fn outline(n: &Node, count: u32, ratio: f32) -> Vec<Vec2> {
    let count = count.clamp(3, 10_000);
    let star = matches!(n.kind, NodeKind::Star { .. });
    let (steps, turn) = if star { (count * 2, PI / count as f32) } else { (count, TAU / count as f32) };
    let points: Vec<Vec2> = (0..steps)
        .map(|i| {
            let r = if star && i % 2 == 1 { ratio.clamp(0., 1.) } else { 1. };
            let a = -FRAC_PI_2 + turn * i as f32;
            Vec2::new(a.cos() * r, a.sin() * r)
        })
        .collect();
    let fold = |f: fn(&Vec2) -> f32| points.iter().map(f).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let ((x0, x1), (y0, y1)) = (fold(|p| p.x), fold(|p| p.y));
    points.iter().map(|p| Vec2::new((p.x - x0) / (x1 - x0) * n.size.x, (p.y - y0) / (y1 - y0) * n.size.y)).collect()
}

fn toward(from: Vec2, to: Vec2, by: f32) -> Vec2 {
    let d = dist(from, to).max(1e-6);
    let t = (by / d).min(1.);
    Vec2::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
}

/// The drag of a handle. The document shows a preview until [`ShapeDrag::finish`] or [`ShapeDrag::cancel`].
pub struct ShapeDrag {
    id: NodeId,
    handle: ShapeHandle,
    node: Node,
    to_local: Affine,
    from: Vec2,
    grip: Vec2,
    /// The angle of the pointer at the last update, to follow it past a full turn.
    angle: f32,
    turned: f32,
    live: bool,
}

impl ShapeDrag {
    /// Starts at the page point `at` on a handle of [`shape_marks`].
    pub fn begin(editor: &Editor, id: NodeId, handle: ShapeHandle, at: Vec2, zoom: f32) -> Option<Self> {
        let grip = shape_marks(editor, id, zoom).into_iter().find(|m| m.handle == handle)?.at;
        if editor.is_locked(id) || !(at.x.is_finite() && at.y.is_finite()) {
            return None;
        }
        let node = resolve_node(&editor.doc, editor.doc.get(id)?).into_owned();
        let to_local = editor.doc.world_transform(id).invert()?;
        let mut drag = Self { id, handle, node, to_local, from: at, grip, angle: 0., turned: 0., live: false };
        drag.angle = drag.angle_at(to_local.apply(grip));
        Some(drag)
    }

    /// Shows the shape with the pointer at the page point `at` and returns the
    /// change, for a label. `keep_ratio` changes only the grabbed corner,
    /// `step` turns arcs in steps of 15 degrees, `snap` keeps to whole numbers.
    pub fn update(&mut self, editor: &mut Editor, at: Vec2, mods: Mods) -> Option<LookChange> {
        if !(at.x.is_finite() && at.y.is_finite()) {
            return None;
        }
        let p = self.to_local.apply(Vec2::new(self.grip.x + at.x - self.from.x, self.grip.y + at.y - self.from.y));
        let change = self.change(p, mods);
        if !self.live {
            editor.commit_live();
            self.live = true;
        }
        let id = self.id;
        editor.preview(|doc, ed| edit_each(doc, ed, &[id], &mut |n| change.apply(n)));
        Some(change)
    }

    fn change(&mut self, p: Vec2, mods: Mods) -> LookChange {
        let n = &self.node;
        let (w, h) = (n.size.x, n.size.y);
        let most = w.min(h) / 2.;
        let whole = |v: f32| if mods.snap { v.round() } else { v };
        let share = |v: f32| if mods.snap { (v * 100.).round() / 100. } else { v };
        match (self.handle, &n.kind) {
            (ShapeHandle::Radius(_), NodeKind::Polygon { .. } | NodeKind::Star { .. }) => LookChange::Radius(whole(p.y.clamp(0., most))),
            (ShapeHandle::Radius(i), _) => {
                let (x, y) = (if matches!(i, 0 | 3) { p.x } else { w - p.x }, if i < 2 { p.y } else { h - p.y });
                let r = whole(((x + y) / 2.).clamp(0., most));
                if mods.keep_ratio { LookChange::Corner(i.min(3), r) } else { LookChange::Radius(r) }
            }
            (ShapeHandle::ArcStart | ShapeHandle::ArcEnd, NodeKind::Ellipse(arc)) => {
                let (start, sweep) = span(arc);
                let angle = self.angle_at(p);
                self.turned += (angle - self.angle + PI).rem_euclid(TAU) - PI;
                self.angle = angle;
                let stepped = |a: f32| if mods.step { (a / ANGLE_STEP).round() * ANGLE_STEP } else { a };
                let inner_radius = arc.inner_radius;
                if self.handle == ShapeHandle::ArcStart {
                    let start = stepped(start + self.turned).rem_euclid(TAU);
                    return LookChange::Arc(ArcData { start, end: start + sweep, inner_radius });
                }
                // a whole ellipse opens in the direction of the drag
                let grown = if sweep >= TAU - 1e-3 { self.turned.rem_euclid(TAU) } else { (sweep + self.turned).clamp(0.01, TAU) };
                let sweep = if grown < 0.01 { TAU } else { stepped(start + grown) - start };
                LookChange::Arc(ArcData { start, end: start + sweep.clamp(0.01, TAU), inner_radius })
            }
            (ShapeHandle::InnerRadius, NodeKind::Ellipse(arc)) => {
                let q = Vec2::new((p.x - w / 2.) / (w / 2.), (p.y - h / 2.) / (h / 2.));
                LookChange::Arc(ArcData { inner_radius: share(q.x.hypot(q.y).min(0.99)), ..*arc })
            }
            (ShapeHandle::StarRatio, NodeKind::Star { count, .. }) => {
                // the box fits the star, so a deep and a flat one are stretched differently
                let off = |r: &f32| dist(outline(n, *count, *r)[1], p);
                let nearest =
                    |from: f32, step: f32| (0..=50).map(|i| (from + step * i as f32).clamp(0.01, 1.)).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(1.);
                let rough = nearest(0., 0.02);
                LookChange::StarRatio(share(nearest(rough - 0.02, 0.0008)))
            }
            (_, NodeKind::Star { count, .. } | NodeKind::Polygon { count }) => {
                // the handle is the second point, whose angle from the top gives the count
                let angle = (self.angle_at(p) + FRAC_PI_2).rem_euclid(TAU);
                let angle = if angle > PI { 0. } else { angle };
                let wanted = if angle < 1e-3 { MAX_SHAPE_POINTS as f32 } else { TAU / angle };
                let still = dist(self.to_local.apply(self.grip), p) < 1e-3;
                LookChange::PointCount(if still { (*count).clamp(3, MAX_SHAPE_POINTS) } else { (wanted.round() as u32).clamp(3, MAX_SHAPE_POINTS) })
            }
            // begin only takes handles that the shape has
            _ => LookChange::Smoothing(n.corner_smoothing),
        }
    }

    /// The angle of a point about the centre, as if the ellipse were a circle.
    fn angle_at(&self, p: Vec2) -> f32 {
        let (rx, ry) = ((self.node.size.x / 2.).max(1e-3), (self.node.size.y / 2.).max(1e-3));
        ((p.y - ry) / ry).atan2((p.x - rx) / rx)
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

    const NONE: Mods = Mods { keep_ratio: false, from_center: false, snap: false, step: false };

    fn shape(e: &mut Editor, kind: NodeKind) -> NodeId {
        let page = e.page();
        put(e, page, |id| Node { size: v(100., 100.), transform: Affine::translate(100., 100.), ..Node::new(id, kind) })
    }

    fn mark(e: &Editor, id: NodeId, h: ShapeHandle) -> Vec2 {
        shape_marks(e, id, 1.).into_iter().find(|m| m.handle == h).unwrap().at
    }

    fn pull(e: &mut Editor, id: NodeId, h: ShapeHandle, to: Vec2, mods: Mods) -> LookChange {
        let at = mark(e, id, h);
        assert_eq!(hit_shape_handle(&shape_marks(e, id, 1.), v(at.x + 1., at.y), 4.), Some(h));
        let (before, state) = (text_of(e), e.state());
        let mut d = ShapeDrag::begin(e, id, h, at, 1.).unwrap();
        d.update(e, v(f32::NAN, 0.), mods);
        d.update(e, v((at.x + to.x) / 2., (at.y + to.y) / 2.), mods);
        d.cancel(e);
        assert_eq!((text_of(e), e.state()), (before.clone(), state));
        let mut d = ShapeDrag::begin(e, id, h, at, 1.).unwrap();
        d.update(e, v((at.x + to.x) / 2., (at.y + to.y) / 2.), mods);
        let change = d.update(e, to, mods).unwrap();
        assert!(d.finish(e));
        let after = text_of(e);
        e.undo().unwrap();
        assert_eq!(text_of(e), before);
        e.redo().unwrap();
        assert_eq!(text_of(e), after);
        change
    }

    #[test]
    fn corners() {
        let mut e = Editor::blank("t");
        let id = shape(&mut e, NodeKind::Rectangle);
        near(mark(&e, id, ShapeHandle::Radius(2)), v(186., 186.));
        pull(&mut e, id, ShapeHandle::Radius(2), v(170., 170.), NONE);
        assert_eq!(e.node(id).unwrap().corner_radii, [30.; 4]);
        near(mark(&e, id, ShapeHandle::Radius(1)), v(170., 130.));
        pull(&mut e, id, ShapeHandle::Radius(1), v(0., 400.), Mods { keep_ratio: true, ..NONE });
        assert_eq!(e.node(id).unwrap().corner_radii, [30., 50., 30., 30.]);
        assert!(shape_marks(&e, id, 0.2).is_empty() && shape_marks(&e, id, f32::NAN).is_empty());
    }

    #[test]
    fn an_ellipse_opens_turns_and_gets_a_hole() {
        let mut e = Editor::blank("t");
        let id = shape(&mut e, NodeKind::Ellipse(Default::default()));
        near(mark(&e, id, ShapeHandle::ArcEnd), v(190., 150.));
        pull(&mut e, id, ShapeHandle::ArcEnd, v(150., 199.), NONE);
        let arc = |e: &Editor| match e.node(id).unwrap().kind {
            NodeKind::Ellipse(a) => a,
            _ => panic!(),
        };
        let is = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
        is(arc(&e).end, FRAC_PI_2);
        // the start takes the end along
        near(mark(&e, id, ShapeHandle::ArcStart), v(175., 150.));
        pull(&mut e, id, ShapeHandle::ArcStart, v(151., 190.), Mods { step: true, ..NONE });
        is(arc(&e).start, FRAC_PI_2);
        is(arc(&e).end, PI);
        near(mark(&e, id, ShapeHandle::InnerRadius), v(150., 150.));
        pull(&mut e, id, ShapeHandle::InnerRadius, v(150. - 18., 150. + 24.), NONE);
        is(arc(&e).inner_radius, 0.6);
        // it closes when the end goes all the way round
        let at = mark(&e, id, ShapeHandle::ArcEnd);
        let mut d = ShapeDrag::begin(&e, id, ShapeHandle::ArcEnd, at, 1.).unwrap();
        for i in 1..=16 {
            let a = PI + i as f32 * 0.4;
            d.update(&mut e, v(150. + 40. * a.cos(), 150. + 40. * a.sin()), NONE);
        }
        d.finish(&mut e);
        is(arc(&e).end - arc(&e).start, TAU);
    }

    #[test]
    fn points_of_stars_and_polygons() {
        let mut e = Editor::blank("t");
        let id = shape(&mut e, NodeKind::Star { count: 5, inner_ratio: 0.4 });
        for want in [0.8, 0.2] {
            let mut n = e.node(id).unwrap().clone();
            n.kind = NodeKind::Star { count: 5, inner_ratio: want };
            let to = outline(&n, 5, want)[1];
            pull(&mut e, id, ShapeHandle::StarRatio, v(100. + to.x, 100. + to.y), Mods { snap: true, ..NONE });
            assert_eq!(e.node(id).unwrap().kind, n.kind);
        }
        pull(&mut e, id, ShapeHandle::Radius(0), v(150., 120.), NONE);
        assert_eq!(e.node(id).unwrap().corner_radii[0], 20.);
        let id = shape(&mut e, NodeKind::Polygon { count: 3 });
        pull(&mut e, id, ShapeHandle::PointCount, v(200., 150.), NONE);
        assert_eq!(e.node(id).unwrap().kind, NodeKind::Polygon { count: 4 });
        pull(&mut e, id, ShapeHandle::PointCount, v(150., 90.), NONE);
        assert_eq!(e.node(id).unwrap().kind, NodeKind::Polygon { count: MAX_SHAPE_POINTS });
        let line = shape(&mut e, NodeKind::Line);
        assert!(shape_marks(&e, line, 1.).is_empty());
    }
}
