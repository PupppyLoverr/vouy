// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! The tools that make layers: shapes, pen, freehand and text.

use vds_doc::vector::{anchors_to_path, flatten_path, paths_bounds};
use vds_doc::{
    Affine, Anchor, Color, FillRule, FrameProps, Node, NodeId, NodeKind, Paint, Path, Rect, StrokeAlign, StrokeCap, StrokeJoin, TextAutoResize, TextProps,
    TextStyle, Vec2, VectorNetwork, fit_polyline,
};
use vds_engine::util::{aabb_of, rect_corners};
use vouy_design_kernel::{Point, simplify};

use super::snap::{Lines, Targets};
use super::{ANGLE_STEP, Feedback, Mods, add, dist, frame_at, free_name, index_for, insert_layer, is_upright, sub};
use crate::editor::{EditResult, Editor, to_local};

/// The size of a shape made by a click.
const CLICK_SIZE: f32 = 100.;
const TEXT_SIZE: f32 = 16.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Frame,
    Rectangle,
    Ellipse,
    Line,
    Polygon,
    Star,
}

/// A shape being dragged out. The document changes only in [`Draw::finish`].
pub struct Draw {
    shape: Shape,
    parent: NodeId,
    /// From the parent to page coordinates.
    world: Affine,
    to_parent: Affine,
    from: Vec2,
    targets: Targets,
    /// The pointer went far enough to mean a drag and not a click.
    moved: bool,
    place: Option<Place>,
}

/// Where the new layer goes, in the coordinates of its parent.
#[derive(Clone, Copy)]
struct Place {
    transform: Affine,
    size: Vec2,
}

impl Draw {
    /// Starts at the page point `at`, in the deepest unlocked frame there. `view` is the visible page area.
    pub fn begin(editor: &Editor, shape: Shape, at: Vec2, view: Option<Rect>) -> Self {
        let doc = &editor.doc;
        let under = frame_at(doc, editor.page(), at, &[]);
        let inverse = doc.world_transform(under).invert();
        let parent = if inverse.is_some() { under } else { editor.page() };
        Self {
            shape,
            parent,
            world: doc.world_transform(parent),
            to_parent: inverse.unwrap_or(Affine::IDENTITY),
            from: at,
            targets: Targets::inside(doc, parent, view).with_lines_inside(editor, parent),
            moved: false,
            place: None,
        }
    }

    /// Follows the pointer to the page point `at`. `threshold` is the snap distance in page units.
    pub fn update(&mut self, at: Vec2, mods: Mods, threshold: f32) -> Feedback {
        let mut feedback = Feedback::default();
        self.moved |= at != self.from && dist(at, self.from) * 2. >= threshold;
        if !(at.x.is_finite() && at.y.is_finite() && self.moved) {
            self.place = None;
            return feedback;
        }
        let snaps = mods.snap && is_upright(&self.world);
        let (from, to) = if snaps { (self.snapped(self.from, threshold).0, self.snapped(at, threshold)) } else { (self.from, (at, Default::default())) };
        let (a, mut b) = (self.to_parent.apply(from), self.to_parent.apply(to.0));
        let place = if self.shape == Shape::Line {
            if mods.step {
                let d = sub(b, a);
                let angle = (d.y.atan2(d.x) / ANGLE_STEP).round() * ANGLE_STEP;
                b = add(a, turned(d.x.hypot(d.y), angle));
            }
            let start = if mods.from_center { sub(a, sub(b, a)) } else { a };
            let d = sub(b, start);
            Place { transform: Affine::translate(start.x, start.y) * Affine::rotate(d.y.atan2(d.x)), size: Vec2::new(d.x.hypot(d.y), 0.) }
        } else {
            let mut d = sub(b, a);
            if mods.keep_ratio {
                let side = d.x.abs().max(d.y.abs());
                d = Vec2::new(side.copysign(d.x), side.copysign(d.y));
            }
            let start = if mods.from_center { sub(a, d) } else { a };
            let r = aabb_of(&[start, add(a, d)]);
            Place { transform: Affine::translate(r.x, r.y), size: Vec2::new(r.w.max(1.), r.h.max(1.)) }
        };
        self.place = Some(place);
        feedback.bounds = aabb_of(&self.outline());
        if snaps {
            let b = feedback.bounds;
            let ends = |lo: f32, len: f32, p: f32| [(lo - p).abs() < 0.01, false, (lo + len - p).abs() < 0.01];
            let lines = Lines { x: ends(b.x, b.w, to.0.x), y: ends(b.y, b.h, to.0.y), spacing: false };
            (feedback.guides, feedback.spacing) = self.targets.show(&b, lines, to.1);
        }
        feedback
    }

    /// `p` on the nearest line of a layer, or on whole pixels.
    fn snapped(&self, p: Vec2, threshold: f32) -> (Vec2, super::snap::Snapped) {
        let lines = Lines { x: [true, false, false], y: [true, false, false], spacing: false };
        let hit = self.targets.snap(&Rect::new(p.x, p.y, 0., 0.), lines, threshold);
        let mut to = add(p, hit.delta());
        if hit.x == Default::default() {
            to.x = to.x.round();
        }
        if hit.y == Default::default() {
            to.y = to.y.round();
        }
        (to, hit)
    }

    /// The corners of the shape in page coordinates. Those of a line fall together at its ends.
    pub fn outline(&self) -> [Vec2; 4] {
        let Some(place) = self.place else { return [self.from; 4] };
        let world = self.world * place.transform;
        rect_corners(&Rect::new(0., 0., place.size.x, place.size.y)).map(|p| world.apply(p))
    }

    /// Adds the shape and selects it. Without a drag it gets a size of 100 by
    /// 100, with its top left at the click.
    pub fn finish(self, editor: &mut Editor) -> EditResult<Option<NodeId>> {
        if !(self.from.x.is_finite() && self.from.y.is_finite()) || editor.doc.get(self.parent).is_none() {
            return Ok(None);
        }
        let clicked = || {
            let p = self.to_parent.apply(self.from);
            let height = if self.shape == Shape::Line { 0. } else { CLICK_SIZE };
            Place { transform: Affine::translate(p.x.round(), p.y.round()), size: Vec2::new(CLICK_SIZE, height) }
        };
        let place = self.place.filter(|p| p.size.x >= 1.).unwrap_or_else(clicked);
        let id = editor.doc.alloc_id();
        let mut node = new_shape(id, self.shape);
        node.transform = place.transform;
        node.size = place.size;
        node.name = free_name(&editor.doc, node.kind.default_name());
        let index = index_for(&editor.doc, self.parent, self.from);
        insert_layer(editor, node, self.parent, index).map(Some)
    }

    /// Adds an empty text layer and selects it. A drag gives it a fixed size, a click lets it grow with its text.
    pub fn finish_text(self, editor: &mut Editor) -> EditResult<NodeId> {
        let Some(place) = self.place.filter(|_| editor.doc.get(self.parent).is_some()) else {
            return new_text(editor, Vec2::new(self.from.x.round(), self.from.y.round()));
        };
        let mut node = text_layer(editor.doc.alloc_id(), TextAutoResize::None);
        (node.transform, node.size) = (place.transform, place.size);
        let index = index_for(&editor.doc, self.parent, self.from);
        insert_layer(editor, node, self.parent, index)
    }

    /// Leaves without adding anything.
    pub fn cancel(self) {}
}

fn turned(len: f32, angle: f32) -> Vec2 {
    let clean = |v: f32| if v.abs() < 1e-6 { 0. } else { v };
    Vec2::new(len * clean(angle.cos()), len * clean(angle.sin()))
}

fn new_shape(id: NodeId, shape: Shape) -> Node {
    let kind = match shape {
        Shape::Frame => {
            let mut n = Node::frame(id, Rect::default());
            n.kind = NodeKind::Frame(FrameProps { clips_content: true, ..Default::default() });
            return n;
        }
        Shape::Rectangle => NodeKind::Rectangle,
        Shape::Ellipse => NodeKind::Ellipse(Default::default()),
        Shape::Polygon => NodeKind::Polygon { count: 3 },
        Shape::Star => NodeKind::Star { count: 5, inner_ratio: 0.382 },
        Shape::Line => {
            let mut n = Node::new(id, NodeKind::Line);
            draw_stroke(&mut n);
            return n;
        }
    };
    Node { kind: kind.clone(), name: kind.default_name().into(), ..Node::rectangle(id, Rect::default()) }
}

fn draw_stroke(n: &mut Node) {
    n.stroke.paints = vec![Paint::solid(Color::BLACK)];
    n.stroke.weight = 1.;
    n.stroke.align = StrokeAlign::Center;
}

fn text_layer(id: NodeId, auto_resize: TextAutoResize) -> Node {
    let style = TextStyle { font_size: TEXT_SIZE, ..Default::default() };
    Node::new(id, NodeKind::Text(TextProps { style, auto_resize, ..Default::default() }))
}

/// Adds an empty text layer with its top left at the page point `at` and selects it. Edit it with [`crate::text_edit::TextEdit`].
pub fn new_text(editor: &mut Editor, at: Vec2) -> EditResult<NodeId> {
    let parent = frame_at(&editor.doc, editor.page(), at, &[]);
    let p = to_local(&editor.doc, parent, at);
    let mut node = text_layer(editor.doc.alloc_id(), TextAutoResize::WidthAndHeight);
    node.transform = Affine::translate(p.x, p.y);
    let index = index_for(&editor.doc, parent, at);
    insert_layer(editor, node, parent, index)
}

/// Adds the curve through `anchors`, given in page coordinates, to the frame under its first point.
fn insert_curve(editor: &mut Editor, anchors: &[Anchor], closed: bool, round: bool) -> EditResult<Option<NodeId>> {
    if anchors.len() < 2 {
        return Ok(None);
    }
    let at = anchors[0].pos;
    let parent = frame_at(&editor.doc, editor.page(), at, &[]);
    let place = |p: Vec2| to_local(&editor.doc, parent, p);
    let anchors: Vec<Anchor> = anchors.iter().map(|a| Anchor { pos: place(a.pos), hin: a.hin.map(place), hout: a.hout.map(place) }).collect();
    let mut net = VectorNetwork::from_paths(&[anchors_to_path(&anchors, closed, FillRule::NonZero)]);
    let bounds = paths_bounds(&net.to_paths());
    net.translate(Vec2::new(-bounds.x, -bounds.y));
    let id = editor.doc.alloc_id();
    let mut node = Node::new(id, NodeKind::Vector { paths: net.to_paths(), network: Some(net) });
    node.transform = Affine::translate(bounds.x, bounds.y);
    node.size = Vec2::new(bounds.w.max(1.), bounds.h.max(1.));
    draw_stroke(&mut node);
    if round {
        node.stroke.weight = 2.;
        node.stroke.cap = StrokeCap::Round;
        node.stroke.join = StrokeJoin::Round;
    }
    node.name = free_name(&editor.doc, node.kind.default_name());
    let index = index_for(&editor.doc, parent, at);
    insert_layer(editor, node, parent, index).map(Some)
}

/// A path made point by point. All points are in page coordinates.
#[derive(Clone, Debug, Default)]
pub struct Pen {
    anchors: Vec<Anchor>,
    hover: Option<Vec2>,
    pressed: bool,
}

impl Pen {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a corner at `p`; [`Pen::drag`] before [`Pen::up`] turns it into a curve.
    pub fn down(&mut self, p: Vec2) {
        if p.x.is_finite() && p.y.is_finite() {
            self.anchors.push(Anchor::new(p));
            self.hover = None;
            self.pressed = true;
        }
    }

    /// Pulls the handles of the last point: one to `p`, the other to the opposite side.
    pub fn drag(&mut self, p: Vec2) {
        if self.pressed
            && let Some(a) = self.anchors.last_mut()
        {
            let bent = p != a.pos;
            a.hout = bent.then_some(p);
            a.hin = bent.then_some(sub(add(a.pos, a.pos), p));
        }
    }

    pub fn up(&mut self) {
        self.pressed = false;
    }

    /// Shows the next segment up to `p`.
    pub fn hover(&mut self, p: Vec2) {
        if !self.pressed {
            self.hover = Some(p);
        }
    }

    /// `p` moved to the nearest multiple of 45 degrees around the last point.
    pub fn straight(&self, p: Vec2) -> Vec2 {
        let Some(last) = self.anchors.last() else { return p };
        let d = sub(p, last.pos);
        let step = std::f32::consts::FRAC_PI_4;
        let axis = turned(1., (d.y.atan2(d.x) / step).round() * step);
        let len = d.x * axis.x + d.y * axis.y;
        add(last.pos, Vec2::new(axis.x * len, axis.y * len))
    }

    /// Whether a press at `p` would close the path, `tol` page units around its first point.
    pub fn close_target(&self, p: Vec2, tol: f32) -> bool {
        self.anchors.len() > 1 && dist(self.anchors[0].pos, p) <= tol
    }

    /// Takes back the last point and returns whether there was one.
    pub fn undo_point(&mut self) -> bool {
        self.pressed = false;
        self.anchors.pop().is_some()
    }

    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// The handles of the last point, each as a line from the point.
    pub fn handles(&self) -> Vec<[Vec2; 2]> {
        self.anchors.last().map(|a| [a.hin, a.hout].into_iter().flatten().map(|h| [a.pos, h]).collect()).unwrap_or_default()
    }

    /// The curve so far as short lines, with the segment to the pointer.
    pub fn path_points(&self) -> Vec<Vec2> {
        let mut anchors = self.anchors.clone();
        anchors.extend(self.hover.filter(|_| !anchors.is_empty()).map(Anchor::new));
        let extent = aabb_of(&anchors.iter().map(|a| a.pos).collect::<Vec<_>>());
        flat(&anchors_to_path(&anchors, false, FillRule::NonZero), extent.w.max(extent.h) / 2000.)
    }

    /// Adds the path as a vector layer. Fewer than two points add nothing.
    pub fn finish(self, editor: &mut Editor, closed: bool) -> EditResult<Option<NodeId>> {
        insert_curve(editor, &self.anchors, closed, false)
    }
}

fn flat(path: &Path, tol: f32) -> Vec<Vec2> {
    flatten_path(path, tol.max(1e-3)).into_iter().next().map(|(points, _)| points).unwrap_or_default()
}

/// A line drawn by hand, in page coordinates.
#[derive(Clone, Debug, Default)]
pub struct Freehand {
    points: Vec<Vec2>,
}

impl Freehand {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, p: Vec2) {
        if p.x.is_finite() && p.y.is_finite() && self.points.last() != Some(&p) {
            self.points.push(p);
        }
    }

    pub fn points(&self) -> &[Vec2] {
        &self.points
    }

    /// Adds the line as a smooth vector layer. Its ends join when they meet
    /// after a long way. `zoom` turns the tolerances into screen distances.
    pub fn finish(self, editor: &mut Editor, zoom: f32) -> EditResult<Option<NodeId>> {
        let (anchors, closed) = smooth(&self.points, zoom.max(1e-3));
        insert_curve(editor, &anchors, closed, true)
    }
}

fn smooth(points: &[Vec2], zoom: f32) -> (Vec<Anchor>, bool) {
    let mut pts: Vec<Vec2> = Vec::new();
    for p in points {
        if pts.last().is_none_or(|l| dist(*l, *p) * zoom >= 0.75) {
            pts.push(*p);
        }
    }
    let (Some(first), Some(end)) = (pts.first().copied(), points.last().copied()) else { return (Vec::new(), false) };
    if pts.last() != Some(&end) {
        pts.push(end);
    }
    let way: f32 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    let gap = dist(first, end);
    let closed = pts.len() > 8 && gap * zoom < 10. && way > gap * 4.;
    if closed {
        pts.pop();
    }
    let n = pts.len();
    // Takes out the shake of the hand; the ends of an open line stay.
    for _ in 0..3 {
        let raw = pts.clone();
        for i in 0..n {
            if closed || (i > 0 && i + 1 < n) {
                let (a, b, c) = (raw[(i + n - 1) % n], raw[i], raw[(i + 1) % n]);
                pts[i] = Vec2::new((a.x + 2. * b.x + c.x) / 4., (a.y + 2. * b.y + c.y) / 4.);
            }
        }
    }
    let raw: Vec<Point> = pts.iter().map(|p| Point { x: p.x, y: p.y }).collect();
    let slim: Vec<Vec2> = simplify(&raw, 0.1 / zoom).iter().map(|p| Vec2::new(p.x, p.y)).collect();
    (fit_polyline(&slim, closed, 1. / zoom, 45.), closed)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::canvas::{Axis, GuideLine};

    const FREE: Mods = Mods { keep_ratio: false, from_center: false, snap: false, step: false };

    fn draw(e: &mut Editor, shape: Shape, from: Vec2, to: Vec2, mods: Mods) -> NodeId {
        let mut d = Draw::begin(e, shape, from, None);
        d.update(to, mods, 4.);
        d.finish(e).unwrap().unwrap()
    }

    #[test]
    fn a_drag_makes_a_shape_of_that_size() {
        let mut e = Editor::blank("t");
        let before = text_of(&e);
        let id = draw(&mut e, Shape::Rectangle, v(50., 60.), v(10., 20.), FREE);
        assert_eq!(e.bounds(id), Some(rect(10., 20., 40., 40.)));
        assert_eq!(e.selection(), [id]);
        assert_eq!(e.node(id).unwrap().name, "Rectangle 1");
        let id = draw(&mut e, Shape::Rectangle, v(50., 60.), v(80., 160.), Mods { keep_ratio: true, from_center: true, ..FREE });
        assert_eq!(e.bounds(id), Some(rect(-50., -40., 200., 200.)));
        assert_eq!(e.node(id).unwrap().name, "Rectangle 2");
        e.undo().unwrap();
        e.undo().unwrap();
        assert_eq!(text_of(&e), before);
        assert!(!e.can_undo());
    }

    #[test]
    fn a_click_makes_a_default_size() {
        let mut e = Editor::blank("t");
        for shape in [Shape::Frame, Shape::Ellipse, Shape::Polygon, Shape::Star] {
            let id = Draw::begin(&e, shape, v(10.4, 20.), None).finish(&mut e).unwrap().unwrap();
            assert_eq!(e.bounds(id), Some(rect(10., 20., 100., 100.)));
            e.undo().unwrap();
        }
        let id = Draw::begin(&e, Shape::Line, v(10., 20.), None).finish(&mut e).unwrap().unwrap();
        assert_eq!(e.node(id).unwrap().size, v(100., 0.));
    }

    #[test]
    fn new_layers_go_into_the_frame_at_the_start() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(100., 100., 300., 300.));
        e.doc.get_mut(frame).unwrap().transform = Affine::translate(300., 100.) * Affine::rotate(std::f32::consts::FRAC_PI_2);
        let mut d = Draw::begin(&e, Shape::Rectangle, v(250., 150.), None);
        d.update(v(220., 210.), Mods { snap: true, ..FREE }, 4.);
        near_rect(aabb_of(&d.outline()), rect(220., 150., 30., 60.));
        let id = d.finish(&mut e).unwrap().unwrap();
        assert_eq!(e.node(id).unwrap().parent, Some(frame));
        near(e.node(id).unwrap().size, v(60., 30.));
        near_rect(e.bounds(id).unwrap(), rect(220., 150., 30., 60.));
    }

    #[test]
    fn a_shape_drawn_in_an_auto_layout_frame_takes_a_slot() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (frame, k) = put_row(&mut e, page, 0., 0., 2);
        let id = draw(&mut e, Shape::Ellipse, v(54., 20.), v(74., 40.), FREE);
        assert_eq!(e.node(frame).unwrap().children, [k[0], id, k[1]]);
        near_rect(e.bounds(id).unwrap(), rect(60., 10., 20., 20.));
    }

    #[test]
    fn lines_run_from_point_to_point() {
        let mut e = Editor::blank("t");
        let id = draw(&mut e, Shape::Line, v(10., 10.), v(40., 50.), FREE);
        assert_eq!(e.node(id).unwrap().size, v(50., 0.));
        near(e.doc.world_transform(id).apply(v(50., 0.)), v(40., 50.));
        let id = draw(&mut e, Shape::Line, v(0., 0.), v(100., 8.), Mods { step: true, from_center: true, ..FREE });
        let n = e.node(id).unwrap();
        assert_eq!(n.transform.b, 0.);
        assert!(n.transform.tx < -100. && n.size.x > 200.);
    }

    #[test]
    fn drawing_snaps_to_neighbours_and_pixels() {
        let mut e = Editor::blank("t");
        let page = e.page();
        put_rect(&mut e, page, rect(100., 0., 50., 50.));
        let mut d = Draw::begin(&e, Shape::Rectangle, v(10.4, 100.2), None);
        let f = d.update(v(98., 140.3), Mods { snap: true, ..FREE }, 4.);
        assert_eq!(f.bounds, rect(10., 100., 90., 40.));
        assert_eq!(f.guides, [GuideLine { axis: Axis::Vertical, at: 100., from: 0., to: 140. }]);
        d.cancel();
        assert_eq!(e.page_node().children.len(), 1);
    }

    #[test]
    fn the_pen_makes_corners_and_curves() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(100., 100., 300., 300.));
        let before = text_of(&e);
        let mut pen = Pen::new();
        assert!(!pen.close_target(v(0., 0.), 5.));
        pen.down(v(150., 150.));
        pen.up();
        pen.down(v(250., 150.));
        pen.drag(v(250., 200.));
        pen.up();
        assert_eq!(pen.anchors()[1].hin, Some(v(250., 100.)));
        assert_eq!(pen.handles().len(), 2);
        pen.hover(v(150., 250.));
        let shown = pen.path_points();
        assert!(shown.len() > 5);
        assert_eq!((shown[0], shown[shown.len() - 1]), (v(150., 150.), v(150., 250.)));
        pen.down(v(150., 250.));
        pen.down(v(1., 1.));
        assert!(pen.undo_point());
        assert!(pen.close_target(v(152., 151.), 5.));
        let id = pen.finish(&mut e, true).unwrap().unwrap();
        let n = e.node(id).unwrap();
        assert_eq!(n.parent, Some(frame));
        let NodeKind::Vector { network: Some(net), paths } = &n.kind else { panic!() };
        assert_eq!((net.vertices.len(), net.segments.len(), net.regions.len()), (3, 3, 1));
        assert_eq!(paths, &net.to_paths());
        let b = paths_bounds(paths);
        near_rect(b, rect(0., 0., n.size.x, n.size.y));
        near(add(n.transform.translation(), net.vertices[0].pos), v(50., 50.));
        e.undo().unwrap();
        assert_eq!(text_of(&e), before);
    }

    #[test]
    fn a_pen_path_needs_two_points() {
        let mut e = Editor::blank("t");
        let mut pen = Pen::new();
        assert!(pen.path_points().is_empty());
        pen.down(v(0., 0.));
        assert_eq!(pen.straight(v(10., 1.)), v(10., 0.));
        near(pen.straight(v(10., 8.)), v(9., 9.));
        assert_eq!(pen.finish(&mut e, false).unwrap(), None);
        assert!(!e.can_undo());
    }

    #[test]
    fn freehand_lines_become_a_few_curves() {
        let mut e = Editor::blank("t");
        let mut f = Freehand::new();
        for i in 0..=200 {
            let a = i as f32 / 200. * std::f32::consts::TAU;
            let r = 80. + if i % 2 == 0 { 0.3 } else { -0.3 };
            f.add(v(200. + r * a.cos(), 200. + r * a.sin()));
        }
        assert_eq!(f.points().len(), 201);
        let id = f.finish(&mut e, 1.).unwrap().unwrap();
        let n = e.node(id).unwrap();
        let NodeKind::Vector { network: Some(net), paths } = &n.kind else { panic!() };
        assert!(net.vertices.len() < 20, "{}", net.vertices.len());
        assert_eq!(net.regions.len(), 1);
        for p in flat(&paths[0], 0.1) {
            let r = dist(add(p, n.transform.translation()), v(200., 200.));
            assert!((r - 80.).abs() < 2., "{r}");
        }
        assert_eq!(Freehand::new().finish(&mut e, 1.).unwrap(), None);
    }

    #[test]
    fn new_text_is_empty_and_selected() {
        let mut e = Editor::blank("t");
        let id = new_text(&mut e, v(30., 40.)).unwrap();
        assert_eq!(e.selection(), [id]);
        let n = e.node(id).unwrap();
        assert_eq!(n.transform.translation(), v(30., 40.));
        assert!(n.size.y >= 16.);
    }
}
