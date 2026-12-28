//! Editing the points, handles and segments of one shape on the canvas.

use std::collections::BTreeSet;

use vds_doc::vector::{End, Face, Segment, cubic_nearest, cubic_point, paths_bounds};
use vds_doc::{Affine, Color, Document, HandleMirror, Node, NodeId, NodeKind, Paint, Rect, StrokeCap, Vec2, VectorNetwork};
use vds_engine::edit::Edit;
use vds_engine::layout;
use vds_render::vectorops::node_paths;

use super::{Axis, Feedback, GuideLine, add, dist, inside_instance, sub, turn};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::Align;

/// Shapes with more points than this are not opened.
pub const MAX_EDIT_POINTS: usize = 10_000;
/// Areas are looked for in networks up to this size; the search is recursive.
const MAX_AREA_SEGMENTS: usize = 2_000;
const MAX_REACH: f32 = 1e6;

/// What is under the pointer. The indices count points and segments of the network.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VectorHit {
    Point(usize),
    Handle {
        segment: usize,
        end: End,
    },
    /// `t` is the place on the segment, from 0 to 1.
    Segment {
        segment: usize,
        t: f32,
    },
}

/// The keys that change how a point or handle is dragged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointMods {
    /// Keeps to steps of 45 degrees from the start, or from the point of a handle.
    pub step: bool,
    /// Lines up with other points, and with whole pixels where none is near.
    pub snap: bool,
    /// Moves a handle without the one on the other side, and unlinks the two.
    pub free: bool,
}

/// What a drag that starts on a point or a segment does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DragMode {
    /// Moves points, handles and both ends of a segment.
    #[default]
    Move,
    /// Bends a segment, and pulls new handles out of a point.
    Bend,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointMark {
    pub point: usize,
    pub at: Vec2,
    pub selected: bool,
    /// The end of an open path, where the pen can go on.
    pub open: bool,
    pub mirror: HandleMirror,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandleMark {
    pub segment: usize,
    pub end: End,
    /// The point the handle belongs to.
    pub from: Vec2,
    pub at: Vec2,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentMark {
    pub segment: usize,
    /// Start, two control points and end.
    pub curve: [Vec2; 4],
    pub selected: bool,
}

/// Everything to draw over an open shape, in page coordinates. Handles are
/// listed for selected points and segments only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VectorMarks {
    pub segments: Vec<SegmentMark>,
    pub handles: Vec<HandleMark>,
    pub points: Vec<PointMark>,
    /// The first point of a new path, before it has a segment.
    pub pen_start: Option<Vec2>,
}

/// An area of the shape that the paint bucket can fill or empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    /// Polygons in page coordinates, to be filled even-odd.
    pub contours: Vec<Vec<Vec2>>,
    pub filled: bool,
}

enum Action {
    Points { grabbed: usize, moving: BTreeSet<usize> },
    Handle { segment: usize, end: End },
    Pull { point: usize },
    Bend { segment: usize, t: f32 },
    Radius { point: usize },
    Pen { point: Option<usize>, segment: Option<usize>, closes: bool },
}

struct Drag {
    action: Action,
    net: VectorNetwork,
    world: Affine,
    inverse: Affine,
    from: Vec2,
    moved: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct PenState {
    /// The point that the next segment starts from.
    from: Option<usize>,
    /// The same point before it is part of the shape.
    start: Option<Vec2>,
    /// The handle for the next segment, relative to the point, in page units.
    out: Vec2,
}

/// An open shape. The document is not changed by opening it: a rectangle
/// becomes a vector with the first change to its points. Every change is one
/// undo step. Call [`VectorEdit::sync`] after an undo, a redo or any other change.
pub struct VectorEdit {
    id: NodeId,
    points: BTreeSet<usize>,
    segments: BTreeSet<usize>,
    handle: Option<(usize, End)>,
    size: (usize, usize),
    drag: Option<Drag>,
    pen: Option<PenState>,
}

fn invalid<T>(message: &str) -> EditResult<T> {
    Err(EditError::invalid(message))
}

fn finite(p: Vec2) -> bool {
    p.x.is_finite() && p.y.is_finite() && p.x.abs() <= 1e9 && p.y.abs() <= 1e9
}

fn scaled(v: Vec2, s: f32) -> Vec2 {
    Vec2::new(v.x * s, v.y * s)
}

fn length(v: Vec2) -> f32 {
    v.x.hypot(v.y)
}

fn other(end: End) -> End {
    if end == End::Start { End::End } else { End::Start }
}

/// `v` turned to the nearest multiple of 45 degrees, as long as its shadow on that line.
fn stepped(v: Vec2) -> Vec2 {
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (v.y.atan2(v.x) / step).round() * step;
    let (s, c) = angle.sin_cos();
    let along = v.x * c + v.y * s;
    Vec2::new(c * along, s * along)
}

/// The network of a layer, for shapes without one made from what they look like.
pub fn network_of(doc: &Document, n: &Node) -> EditResult<VectorNetwork> {
    let corner = |points: &mut VectorNetwork, radii: &dyn Fn(usize) -> f32| {
        for (i, v) in points.vertices.iter_mut().enumerate() {
            v.corner_radius = radii(i);
        }
    };
    let drawn = |n: &Node| node_paths(doc, n).map(|p| VectorNetwork::from_paths(&p)).unwrap_or_default();
    let sharp = |n: &Node| drawn(&Node { corner_radii: [0.; 4], ..n.clone() });
    let net = match &n.kind {
        NodeKind::Vector { network: Some(net), .. } if net.is_valid() && !net.is_empty() => net.clone(),
        NodeKind::Vector { .. } | NodeKind::Ellipse(_) => drawn(n),
        NodeKind::Rectangle => {
            let sides = n.stroke.side_weights.is_some_and(|s| s.iter().any(|w| *w != s[0]));
            if sides && n.stroke.paints.iter().any(|p| p.visible) {
                return invalid("A shape with a different stroke on each side cannot be edited point by point.");
            }
            let limit = n.size.x.min(n.size.y) / 2.;
            let radii = n.corner_radii.map(|r| r.clamp(0., limit.max(0.)));
            if n.corner_smoothing > 0. && radii.iter().any(|r| *r > 0.) {
                drawn(n)
            } else {
                let mut net = sharp(n);
                corner(&mut net, &|i| radii.get(i).copied().unwrap_or(0.));
                net
            }
        }
        NodeKind::Polygon { .. } | NodeKind::Star { .. } => {
            let mut net = sharp(n);
            corner(&mut net, &|_| n.corner_radii[0].max(0.));
            net
        }
        NodeKind::Line => drawn(n),
        NodeKind::Text(_) => return invalid("Outline this text first to edit its shapes."),
        NodeKind::BooleanOp(_) => return invalid("Flatten this shape first to edit its points."),
        _ => return invalid("This layer has no points to edit."),
    };
    if net.is_empty() || !net.is_valid() {
        return invalid("This layer has no points to edit.");
    }
    if net.vertices.len() > MAX_EDIT_POINTS || net.segments.len() > 2 * MAX_EDIT_POINTS {
        return invalid("This shape has too many points to edit.");
    }
    Ok(net)
}

/// Puts a network into a layer and fits the box of the layer to it. The
/// coordinates are those of the layer as it is now.
pub(crate) fn store(doc: &mut Document, ed: &mut Edit, id: NodeId, mut net: VectorNetwork) {
    let area = paths_bounds(&net.to_paths());
    let sound = [area.x, area.y, area.w, area.h].iter().all(|v| v.is_finite() && v.abs() <= 1e9);
    if !sound || !net.is_valid() {
        return;
    }
    net.translate(Vec2::new(-area.x, -area.y));
    if let Some(n) = ed.node(doc, id) {
        if !matches!(n.kind, NodeKind::Vector { .. }) {
            if let Some(sides) = n.stroke.side_weights.take() {
                n.stroke.weight = sides[0];
            }
            n.corner_radii = [0.; 4];
            n.corner_smoothing = 0.;
        }
        n.transform = n.transform * Affine::translate(area.x, area.y);
        n.size = Vec2::new(area.w.max(1.), area.h.max(1.));
        n.fill_geometry = None;
        n.stroke_geometry = None;
        n.kind = NodeKind::Vector { paths: net.to_paths(), network: Some(net) };
    }
    layout::relayout_around(doc, ed, id);
}

fn check(doc: &Document, id: NodeId) -> EditResult<VectorNetwork> {
    let n = doc.get(id).ok_or_else(|| EditError::invalid("That layer is not there any more."))?;
    if inside_instance(doc, id) {
        return invalid("Detach the instance first to edit this shape.");
    }
    if doc.world_transform(id).invert().is_none() {
        return invalid("This layer has no points to edit.");
    }
    network_of(doc, n)
}

fn has_fill(editor: &Editor, id: NodeId) -> bool {
    editor.doc.get(id).is_some_and(|n| n.fills.iter().any(|p| p.visible))
}

impl VectorEdit {
    /// Opens a layer. The document stays as it is, except that a text is
    /// first turned into outlines, as an undo step of its own.
    pub fn enter(editor: &mut Editor, id: NodeId) -> EditResult<Self> {
        let id = match &editor.node(id)?.kind {
            NodeKind::Text(_) => editor.one_step(|editor| {
                let made = editor.outline_text(&[id])?;
                let [one] = made[..] else { return invalid("There is no text to outline.") };
                if matches!(editor.node(one)?.kind, NodeKind::Group) {
                    return invalid("This text has several styles. Outline it, then open one of its shapes.");
                }
                check(&editor.doc, one).map(|_| one)
            })?,
            _ => id,
        };
        let net = check(&editor.doc, id)?;
        let size = (net.vertices.len(), net.segments.len());
        Ok(Self { id, points: BTreeSet::new(), segments: BTreeSet::new(), handle: None, size, drag: None, pen: None })
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    /// Looks at the document again after an undo, a redo or a change from
    /// elsewhere. False when the layer cannot be edited any more: close the session then.
    pub fn sync(&mut self, editor: &Editor) -> bool {
        let Ok(net) = check(&editor.doc, self.id) else { return false };
        let size = (net.vertices.len(), net.segments.len());
        if size != self.size {
            self.size = size;
            self.forget();
            if self.pen.is_some() {
                self.pen = Some(PenState::default());
            }
        }
        true
    }

    fn forget(&mut self) {
        self.points.clear();
        self.segments.clear();
        self.handle = None;
    }

    fn net(&self, editor: &Editor) -> Option<VectorNetwork> {
        network_of(&editor.doc, editor.doc.get(self.id)?).ok()
    }

    fn world(&self, editor: &Editor) -> Affine {
        editor.doc.world_transform(self.id)
    }

    /// Runs a change as one undo step.
    fn change(&mut self, editor: &mut Editor, f: impl FnOnce(&mut VectorNetwork, &Affine) -> EditResult) -> EditResult<bool> {
        self.cancel_drag(editor);
        editor.commit_live();
        let mut net = check(&editor.doc, self.id)?;
        let world = self.world(editor);
        f(&mut net, &world)?;
        if net.vertices.len() > MAX_EDIT_POINTS {
            return invalid("This shape has too many points to edit.");
        }
        let id = self.id;
        self.size = (net.vertices.len(), net.segments.len());
        let (_, changed) = editor.transact(|doc, tx| {
            store(doc, &mut tx.ed, id, net);
            Ok(())
        })?;
        Ok(changed)
    }

    // What is where

    /// The marks to draw for the shape as it is now, also during a drag.
    pub fn marks(&self, editor: &Editor) -> VectorMarks {
        let Some(net) = self.net(editor) else { return VectorMarks::default() };
        let world = self.world(editor);
        let mut degree = vec![0usize; net.vertices.len()];
        for s in &net.segments {
            degree[s.a] += 1;
            degree[s.b] += 1;
        }
        let segments = (0..net.segments.len()).map(|segment| SegmentMark {
            segment,
            curve: net.cubic(segment).map(|p| world.apply(p)),
            selected: self.segments.contains(&segment),
        });
        let handles = self.shown_handles(&net).into_iter().map(|(segment, end)| {
            let from = net.pos(net.vertex_of(segment, end));
            HandleMark {
                segment,
                end,
                from: world.apply(from),
                at: world.apply(add(from, net.tangent(segment, end))),
                selected: self.handle == Some((segment, end)),
            }
        });
        let points = net.vertices.iter().enumerate().map(|(point, v)| PointMark {
            point,
            at: world.apply(v.pos),
            selected: self.points.contains(&point),
            open: degree[point] == 1,
            mirror: v.mirror,
            radius: v.corner_radius,
        });
        VectorMarks { segments: segments.collect(), handles: handles.collect(), points: points.collect(), pen_start: self.pen.and_then(|p| p.start) }
    }

    /// The handles of selected points and segments, and of the point whose handle was used last.
    fn shown_handles(&self, net: &VectorNetwork) -> Vec<(usize, End)> {
        let near = self.handle.filter(|(s, _)| *s < net.segments.len()).map(|(s, e)| net.vertex_of(s, e));
        let mut out = Vec::new();
        for (i, s) in net.segments.iter().enumerate() {
            let shown = |v: usize| self.points.contains(&v) || near == Some(v) || self.segments.contains(&i);
            for (end, v, t) in [(End::Start, s.a, s.ta), (End::End, s.b, s.tb)] {
                if shown(v) && length(t) > 1e-3 {
                    out.push((i, end));
                }
            }
        }
        out
    }

    /// What is at the page point `at`, give or take `tol` page units: a shown
    /// handle, a point or a segment, in this order.
    pub fn hit(&self, editor: &Editor, at: Vec2, tol: f32) -> Option<VectorHit> {
        let net = self.net(editor)?;
        self.hit_in(&net, &self.world(editor), at, tol)
    }

    fn hit_in(&self, net: &VectorNetwork, world: &Affine, at: Vec2, tol: f32) -> Option<VectorHit> {
        if !finite(at) || !tol.is_finite() {
            return None;
        }
        let near = |d: f32| d <= tol.max(0.);
        let closest = |found: Vec<(VectorHit, f32)>| found.into_iter().filter(|(_, d)| near(*d)).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(h, _)| h);
        let handles = self.shown_handles(net).into_iter().map(|(segment, end)| {
            let p = add(net.pos(net.vertex_of(segment, end)), net.tangent(segment, end));
            (VectorHit::Handle { segment, end }, dist(world.apply(p), at))
        });
        let points = net.vertices.iter().enumerate().map(|(i, v)| (VectorHit::Point(i), dist(world.apply(v.pos), at)));
        closest(handles.collect()).or_else(|| closest(points.collect())).or_else(|| {
            let segments = (0..net.segments.len()).map(|segment| {
                let (t, d) = cubic_nearest(&net.cubic(segment).map(|p| world.apply(p)), at);
                (VectorHit::Segment { segment, t }, d)
            });
            closest(segments.collect())
        })
    }

    /// The smallest closed area at a page point, for the paint bucket.
    pub fn area_at(&self, editor: &Editor, at: Vec2) -> Option<Area> {
        let net = self.net(editor)?;
        let world = self.world(editor);
        let face = face_at(&net, world.invert()?.apply(at))?;
        let contours = net.face_contours(&face).into_iter().map(|c| c.into_iter().map(|p| world.apply(p)).collect()).collect();
        Some(Area { contours, filled: net.region_of_face(&face).is_some() && has_fill(editor, self.id) })
    }

    /// Fills the area at a page point, or empties it. Returns whether it is filled now.
    pub fn toggle_area(&mut self, editor: &mut Editor, at: Vec2) -> EditResult<bool> {
        let mut filled = false;
        let id = self.id;
        // The areas of a closed shape are marked from the start, also while it has no colour to show.
        let painted = has_fill(editor, id);
        editor.one_step(|editor| {
            self.change(editor, |net, world| {
                let local = world.invert().map(|i| i.apply(at)).filter(|p| finite(*p));
                let Some(face) = local.and_then(|p| face_at(net, p)) else { return invalid("There is no closed area here.") };
                filled = (!painted && net.region_of_face(&face).is_some()) || net.toggle_face(&face);
                Ok(())
            })?;
            if filled {
                editor.edit_nodes(&[id], |n| {
                    if !n.fills.iter().any(|p| p.visible) {
                        n.fills.push(Paint::solid(Color::rgb(0xD9, 0xD9, 0xD9)));
                    }
                })?;
            }
            Ok(filled)
        })
    }

    // Selection

    pub fn selected_points(&self) -> impl Iterator<Item = usize> + '_ {
        self.points.iter().copied()
    }

    pub fn selected_segments(&self) -> impl Iterator<Item = usize> + '_ {
        self.segments.iter().copied()
    }

    pub fn has_selection(&self) -> bool {
        !(self.points.is_empty() && self.segments.is_empty())
    }

    /// Selects what was clicked, or nothing. With `extend` it is added to the
    /// selection, or taken out of it when it was selected already.
    pub fn click(&mut self, hit: Option<VectorHit>, extend: bool) {
        self.handle = None;
        if !extend {
            self.points.clear();
            self.segments.clear();
        }
        let toggle = |set: &mut BTreeSet<usize>, i: usize| {
            if !set.remove(&i) {
                set.insert(i);
            }
        };
        match hit {
            Some(VectorHit::Point(i)) if i < self.size.0 => toggle(&mut self.points, i),
            Some(VectorHit::Segment { segment, .. }) if segment < self.size.1 => toggle(&mut self.segments, segment),
            Some(VectorHit::Handle { segment, end }) if segment < self.size.1 => self.handle = Some((segment, end)),
            _ => {}
        }
    }

    pub fn select_points(&mut self, points: impl IntoIterator<Item = usize>) {
        self.forget();
        self.points = points.into_iter().filter(|p| *p < self.size.0).collect();
    }

    pub fn select_all(&mut self) {
        self.select_points(0..self.size.0);
    }

    pub fn clear_selection(&mut self) {
        self.forget();
    }

    /// Selects the points inside a page area. Call it with every move of the
    /// pointer; `before` is what was selected at the start and stays selected.
    pub fn marquee(&mut self, editor: &Editor, area: Rect, before: &[usize]) {
        let Some(net) = self.net(editor) else { return };
        let world = self.world(editor);
        let area = Rect::new(area.x.min(area.x + area.w), area.y.min(area.y + area.h), area.w.abs(), area.h.abs());
        let inside = net.vertices.iter().enumerate().filter(|(_, v)| area.contains(world.apply(v.pos))).map(|(i, _)| i);
        self.select_points(inside.chain(before.iter().copied()).collect::<Vec<_>>());
    }

    /// The selected points, and the ends of the selected segments.
    fn touched(&self, net: &VectorNetwork) -> BTreeSet<usize> {
        let ends = self.segments.iter().filter_map(|s| net.segments.get(*s)).flat_map(|s| [s.a, s.b]);
        self.points.iter().copied().filter(|p| *p < net.vertices.len()).chain(ends).collect()
    }

    /// The page box around the selected points.
    pub fn selection_bounds(&self, editor: &Editor) -> Option<Rect> {
        let net = self.net(editor)?;
        let world = self.world(editor);
        let at: Vec<Vec2> = self.touched(&net).into_iter().map(|i| world.apply(net.pos(i))).collect();
        (!at.is_empty()).then(|| vds_engine::util::aabb_of(&at))
    }

    // Dragging

    /// Starts a drag on what is at the page point `at`. A point or segment that
    /// is not selected yet becomes the selection first.
    pub fn begin_drag(&mut self, editor: &mut Editor, hit: VectorHit, at: Vec2, mode: DragMode) -> bool {
        self.cancel_drag(editor);
        let Some(net) = self.net(editor).filter(|_| finite(at)) else { return false };
        let action = match hit {
            VectorHit::Point(i) if i < net.vertices.len() => {
                if !self.points.contains(&i) {
                    self.click(Some(hit), false);
                }
                match mode {
                    DragMode::Bend => Action::Pull { point: i },
                    DragMode::Move => Action::Points { grabbed: i, moving: self.touched(&net) },
                }
            }
            VectorHit::Handle { segment, end } if segment < net.segments.len() => {
                self.handle = Some((segment, end));
                Action::Handle { segment, end }
            }
            VectorHit::Segment { segment, t } if segment < net.segments.len() && t.is_finite() => {
                if !self.segments.contains(&segment) {
                    self.click(Some(hit), false);
                }
                match mode {
                    DragMode::Bend => Action::Bend { segment, t: t.clamp(0.1, 0.9) },
                    DragMode::Move => Action::Points { grabbed: net.segments[segment].a, moving: self.touched(&net) },
                }
            }
            _ => return false,
        };
        self.start(editor, action, net, at)
    }

    /// Starts to drag the corner radius of a point and of the other selected
    /// points: the radius is the distance from the point to the pointer.
    pub fn begin_radius_drag(&mut self, editor: &mut Editor, point: usize, at: Vec2) -> bool {
        self.cancel_drag(editor);
        let Some(net) = self.net(editor).filter(|n| point < n.vertices.len() && finite(at)) else { return false };
        if !self.points.contains(&point) {
            self.click(Some(VectorHit::Point(point)), false);
        }
        self.start(editor, Action::Radius { point }, net, at)
    }

    fn start(&mut self, editor: &mut Editor, action: Action, net: VectorNetwork, from: Vec2) -> bool {
        let world = self.world(editor);
        let Some(inverse) = world.invert() else { return false };
        editor.commit_live();
        self.drag = Some(Drag { action, net, world, inverse, from, moved: false });
        true
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Shows the drag with the pointer at the page point `at`. `threshold` is the
    /// snap distance in page units. Returns the lines to show for points that line up.
    pub fn update_drag(&mut self, editor: &mut Editor, at: Vec2, mods: PointMods, threshold: f32) -> Feedback {
        let mut feedback = Feedback::default();
        let Some(drag) = self.drag.as_mut().filter(|_| finite(at)) else { return feedback };
        drag.moved |= at != drag.from;
        let mut net = drag.net.clone();
        let by = turn(&drag.inverse, sub(at, drag.from));
        match &drag.action {
            Action::Points { grabbed, moving } => {
                let start = drag.world.apply(net.pos(*grabbed));
                let mut d = sub(at, drag.from);
                if mods.step {
                    d = stepped(d);
                }
                if mods.snap && !mods.step && drag.moved {
                    let still = net.vertices.iter().enumerate().filter(|(i, _)| !moving.contains(i)).map(|(_, v)| drag.world.apply(v.pos));
                    let (to, guides) = snap_point(add(start, d), still, threshold);
                    d = sub(to, start);
                    feedback.guides = guides;
                }
                let d = turn(&drag.inverse, d);
                for i in moving {
                    net.vertices[*i].pos = add(net.vertices[*i].pos, d);
                }
            }
            Action::Handle { segment, end } => {
                let old = net.tangent(*segment, *end);
                let mut to = add(turn(&drag.world, old), sub(at, drag.from));
                if mods.step {
                    to = stepped(to);
                }
                net.set_tangent(*segment, *end, turn(&drag.inverse, to));
                if mods.free {
                    let v = net.vertex_of(*segment, *end);
                    net.vertices[v].mirror = HandleMirror::None;
                }
                net.enforce_mirror(*segment, *end);
            }
            Action::Pull { point } => {
                let to = if mods.step { turn(&drag.inverse, stepped(sub(at, drag.from))) } else { by };
                net.vertices[*point].mirror = if mods.free { HandleMirror::None } else { HandleMirror::AngleAndLength };
                // the handle that already points this way follows the pointer
                let mut ends = net.ends_at(*point);
                let toward = |(s, e): &(usize, End)| {
                    let far = sub(net.pos(net.vertex_of(*s, other(*e))), net.pos(*point));
                    (far.x * to.x + far.y * to.y) / length(far).max(1e-6)
                };
                ends.sort_by(|a, b| toward(b).total_cmp(&toward(a)));
                if let Some((s, e)) = ends.first().copied() {
                    net.set_tangent(s, e, to);
                    net.enforce_mirror(s, e);
                }
            }
            Action::Bend { segment, t } => bend(&mut net, *segment, *t, by),
            Action::Radius { point } => {
                let r = dist(at, drag.world.apply(net.pos(*point))) / scale_of(&drag.world);
                set_radius(&mut net, &self.points, r.round());
            }
            Action::Pen { point, segment, .. } => {
                let mut to = sub(at, drag.from);
                if mods.step {
                    to = stepped(to);
                }
                if let Some(pen) = &mut self.pen {
                    pen.out = to;
                }
                if let (Some(v), Some(s)) = (point, segment) {
                    let to = turn(&drag.inverse, to);
                    if length(to) > 1e-3 {
                        net.vertices[*v].mirror = HandleMirror::AngleAndLength;
                    }
                    net.set_tangent(*s, End::End, scaled(to, -1.));
                }
            }
        }
        let id = self.id;
        // a pen that only sets its first point has nothing to show in the document
        if !matches!(drag.action, Action::Pen { segment: None, .. }) {
            editor.preview(|doc, ed| store(doc, ed, id, net));
        }
        feedback.bounds = editor.bounds(id).unwrap_or_default();
        feedback
    }

    /// Makes the drag one undo step and returns whether anything changed. An
    /// open end that was dropped on another open end is joined with it.
    pub fn finish_drag(&mut self, editor: &mut Editor) -> EditResult<bool> {
        let Some(drag) = self.drag.take() else { return Ok(false) };
        if let Action::Pen { .. } = drag.action {
            self.drag = Some(drag);
            return self.pen_up(editor);
        }
        if !drag.moved {
            editor.cancel_live();
            return Ok(false);
        }
        if let Action::Points { grabbed, moving } = &drag.action
            && moving.len() == 1
            && let Some(mut net) = self.net(editor)
            && net.is_endpoint(*grabbed)
            && net.segments.len() <= MAX_AREA_SEGMENTS
        {
            let p = net.pos(*grabbed);
            let reach = 0.01 / scale_of(&drag.world);
            let onto = (0..net.vertices.len()).find(|i| i != grabbed && net.is_endpoint(*i) && dist(net.pos(*i), p) <= reach);
            if let Some(joined) = onto.and_then(|o| net.join_vertices(*grabbed, o)) {
                let id = self.id;
                self.size = (net.vertices.len(), net.segments.len());
                self.select_points([joined]);
                // the preview starts over, so the network goes back to where it was dragged from
                let back = drag.inverse * self.world(editor);
                net = net.transformed(&back);
                editor.preview(|doc, ed| store(doc, ed, id, net));
            }
        }
        Ok(editor.commit_live())
    }

    /// Puts everything back to before the drag.
    pub fn cancel_drag(&mut self, editor: &mut Editor) {
        if let Some(drag) = self.drag.take() {
            editor.cancel_live();
            if let Action::Pen { .. } = drag.action {
                self.pen = Some(PenState::default());
            }
        }
    }

    // Changes to the selection

    /// Moves the selected points, in page units.
    pub fn nudge(&mut self, editor: &mut Editor, dx: f32, dy: f32) -> EditResult<bool> {
        if !(dx.is_finite() && dy.is_finite() && dx.abs() <= MAX_REACH && dy.abs() <= MAX_REACH) {
            return invalid("That is too far.");
        }
        self.each_point(editor, |points| {
            for p in points {
                *p = add(*p, Vec2::new(dx, dy));
            }
        })
    }

    /// Runs `f` on the page positions of the selected points.
    fn each_point(&mut self, editor: &mut Editor, f: impl FnOnce(&mut Vec<Vec2>)) -> EditResult<bool> {
        let touched = match self.net(editor) {
            Some(net) => self.touched(&net),
            None => return Ok(false),
        };
        if touched.is_empty() {
            return Ok(false);
        }
        self.change(editor, |net, world| {
            let Some(back) = world.invert() else { return Ok(()) };
            let mut at: Vec<Vec2> = touched.iter().map(|i| world.apply(net.pos(*i))).collect();
            f(&mut at);
            for (i, p) in touched.iter().zip(at) {
                net.vertices[*i].pos = back.apply(p);
            }
            Ok(())
        })
    }

    /// Lines the selected points up with the side or middle of the box around them.
    pub fn align(&mut self, editor: &mut Editor, to: Align) -> EditResult<bool> {
        self.each_point(editor, |points| {
            let b = vds_engine::util::aabb_of(points);
            for p in points {
                match to {
                    Align::Left => p.x = b.x,
                    Align::CenterX => p.x = b.x + b.w / 2.,
                    Align::Right => p.x = b.x + b.w,
                    Align::Top => p.y = b.y,
                    Align::CenterY => p.y = b.y + b.h / 2.,
                    Align::Bottom => p.y = b.y + b.h,
                }
            }
        })
    }

    /// Spreads the selected points evenly between the first and the last.
    pub fn distribute(&mut self, editor: &mut Editor, axis: crate::ops::Axis) -> EditResult<bool> {
        let across = axis == crate::ops::Axis::Horizontal;
        self.each_point(editor, |points| {
            let value = |p: &Vec2| if across { p.x } else { p.y };
            let mut order: Vec<usize> = (0..points.len()).collect();
            order.sort_by(|a, b| value(&points[*a]).total_cmp(&value(&points[*b])));
            let (Some(first), Some(last)) = (order.first(), order.last()) else { return };
            let (from, to) = (value(&points[*first]), value(&points[*last]));
            let steps = (order.len() - 1).max(1) as f32;
            for (k, i) in order.iter().enumerate() {
                let at = from + (to - from) * k as f32 / steps;
                if across {
                    points[*i].x = at;
                } else {
                    points[*i].y = at;
                }
            }
        })
    }

    /// How the two handles of the selected points move together.
    pub fn set_mirror(&mut self, editor: &mut Editor, mode: HandleMirror) -> EditResult<bool> {
        let points = self.points.clone();
        self.change(editor, |net, _| {
            points.iter().filter(|p| **p < net.vertices.len()).copied().collect::<Vec<_>>().into_iter().for_each(|p| net.set_mirror(p, mode));
            Ok(())
        })
    }

    /// Gives the selected points handles when one of them has none, and takes them away otherwise.
    pub fn toggle_smooth(&mut self, editor: &mut Editor) -> EditResult<bool> {
        let points = self.points.clone();
        self.change(editor, |net, _| {
            let points: Vec<usize> = points.into_iter().filter(|p| *p < net.vertices.len()).collect();
            let sharp = |net: &VectorNetwork, p: usize| net.ends_at(p).iter().all(|(s, e)| length(net.tangent(*s, *e)) < 1e-3);
            let make = points.iter().any(|p| sharp(net, *p));
            for p in points {
                if !make {
                    net.straighten(p);
                    net.vertices[p].mirror = HandleMirror::None;
                } else if sharp(net, p) {
                    smooth(net, p);
                }
            }
            Ok(())
        })
    }

    /// Sets the corner radius of the selected points, or of all when none is
    /// selected. With `live` it is a preview: call [`Editor::commit_live`] at the end.
    pub fn set_radius(&mut self, editor: &mut Editor, radius: f32, live: bool) -> EditResult<bool> {
        if !(radius.is_finite() && (0. ..=MAX_REACH).contains(&radius)) {
            return invalid("The corner radius must be 0 or more.");
        }
        if !live {
            let points = self.points.clone();
            return self.change(editor, |net, _| {
                set_radius(net, &points, radius);
                Ok(())
            });
        }
        self.live(editor, |net, points| set_radius(net, points, radius))
    }

    fn live(&mut self, editor: &mut Editor, f: impl FnOnce(&mut VectorNetwork, &BTreeSet<usize>)) -> EditResult<bool> {
        let (id, points) = (self.id, &self.points);
        editor.preview(|doc, ed| {
            if let Ok(mut net) = check(doc, id) {
                f(&mut net, points);
                store(doc, ed, id, net);
            }
        });
        Ok(true)
    }

    /// Sets how the line ends at the selected points. `None` follows the stroke of the layer.
    pub fn set_cap(&mut self, editor: &mut Editor, cap: Option<StrokeCap>) -> EditResult<bool> {
        let points = self.points.clone();
        self.change(editor, |net, _| {
            for p in points {
                if let Some(v) = net.vertices.get_mut(p) {
                    v.cap = cap;
                }
            }
            Ok(())
        })
    }

    // Changes to the path

    /// Adds a point on a segment without changing the shape, and selects it.
    pub fn insert_point(&mut self, editor: &mut Editor, segment: usize, t: f32) -> EditResult<usize> {
        let mut made = 0;
        self.change(editor, |net, _| {
            if segment >= net.segments.len() || !t.is_finite() {
                return invalid("There is no line here.");
            }
            made = net.split_segment(segment, t);
            Ok(())
        })?;
        self.select_points([made]);
        Ok(made)
    }

    /// Deletes the selected points and segments. With `heal` the points before
    /// and after a deleted point are connected, otherwise a gap stays. Returns
    /// false when nothing was left: the layer is gone then and the session over.
    pub fn delete(&mut self, editor: &mut Editor, heal: bool) -> EditResult<bool> {
        if !self.has_selection() {
            return Ok(true);
        }
        let (points, segments) = (self.points.clone(), self.segments.clone());
        let Some(mut net) = self.net(editor) else { return Ok(false) };
        let points: BTreeSet<usize> = points.into_iter().filter(|p| *p < net.vertices.len()).collect();
        // segments first: deleting them keeps the numbers of the points in place
        let mut dead: BTreeSet<usize> = segments.into_iter().filter(|s| *s < net.segments.len()).collect();
        if !heal {
            dead.extend(points.iter().flat_map(|p| net.ends_at(*p)).map(|(s, _)| s));
        }
        let kept = remove_segments(&mut net, &dead);
        if heal {
            net.delete_vertices(&points.iter().filter_map(|p| kept.get(*p).copied().flatten()).collect());
        }
        if net.segments.is_empty() {
            self.cancel_drag(editor);
            editor.delete(&[self.id])?;
            return Ok(false);
        }
        self.change(editor, |n, _| {
            *n = net;
            Ok(())
        })?;
        self.forget();
        self.pen = self.pen.map(|_| PenState::default());
        Ok(true)
    }

    /// Cuts the path at a point or at a place on a segment. The two new ends lie on each other.
    pub fn cut(&mut self, editor: &mut Editor, hit: VectorHit) -> EditResult {
        let mut ends = Vec::new();
        self.change(editor, |net, _| {
            let made = match hit {
                VectorHit::Point(p) if p < net.vertices.len() => net.split_vertex(p).map(|q| (p, q)),
                VectorHit::Segment { segment, t } if segment < net.segments.len() && t.is_finite() => net.cut_at(segment, t),
                _ => None,
            };
            let Some((p, q)) = made else { return invalid("The path already ends here.") };
            ends = vec![p, q];
            Ok(())
        })?;
        // only the new end, so that it can be dragged away
        self.select_points(ends.pop());
        Ok(())
    }

    /// Connects the two selected points: with a line, or into one point when they are in the same place.
    pub fn join(&mut self, editor: &mut Editor) -> EditResult {
        let [a, b] = self.points.iter().copied().collect::<Vec<_>>()[..] else {
            return invalid("Select two points to join.");
        };
        let mut left = vec![a, b];
        self.change(editor, |net, world| {
            if a.max(b) >= net.vertices.len() {
                return invalid("Select two points to join.");
            }
            if dist(world.apply(net.pos(a)), world.apply(net.pos(b))) < 0.01 {
                check_areas(net)?;
                left = net.join_vertices(a, b).into_iter().collect();
                return Ok(());
            }
            connect(net, a, b, Vec2::ZERO, Vec2::ZERO)
        })?;
        self.select_points(left);
        Ok(())
    }

    /// Closes the open path that a selected point belongs to, or the only open path.
    pub fn close(&mut self, editor: &mut Editor) -> EditResult {
        let points = self.points.clone();
        self.change(editor, |net, _| {
            let open = net.open_chain_ends();
            let picked = open.iter().find(|(a, b)| points.contains(a) || points.contains(b));
            let only = (open.len() == 1).then(|| open.first()).flatten();
            let Some((a, b)) = picked.or(only).copied() else { return invalid("Select the end of an open path to close it.") };
            if a == b {
                return invalid("This path is closed already.");
            }
            connect(net, a, b, Vec2::ZERO, Vec2::ZERO)
        })?;
        Ok(())
    }

    // The pen

    /// Takes the pen, to go on from an open end or to add a new path to the shape.
    pub fn take_pen(&mut self, editor: &mut Editor) {
        self.cancel_drag(editor);
        let end = self.points.iter().next().copied().filter(|_| self.points.len() == 1);
        let from = end.filter(|p| self.net(editor).is_some_and(|n| *p < n.vertices.len() && n.is_endpoint(*p)));
        self.pen = Some(PenState { from, ..Default::default() });
    }

    /// Puts the pen away. A first point without a line is dropped.
    pub fn drop_pen(&mut self, editor: &mut Editor) {
        self.cancel_drag(editor);
        self.pen = None;
    }

    pub fn has_pen(&self) -> bool {
        self.pen.is_some()
    }

    /// Whether the pen is in the middle of a path. The first Escape should
    /// call [`VectorEdit::end_path`] then, and the next one leave.
    pub fn is_drawing(&self) -> bool {
        self.pen.is_some_and(|p| p.from.is_some() || p.start.is_some())
    }

    /// Ends the path; the next click starts a new one.
    pub fn end_path(&mut self) {
        if self.pen.is_some() {
            self.pen = Some(PenState::default());
        }
    }

    /// Presses the pen at a page point. On an open end it goes on from there, on
    /// a segment it adds a point, on another point it connects to it, and
    /// anywhere else it adds a corner. Move with [`VectorEdit::update_drag`] to
    /// pull out handles and let go with [`VectorEdit::pen_up`].
    pub fn pen_down(&mut self, editor: &mut Editor, at: Vec2, tol: f32, mods: PointMods) -> EditResult {
        let Some(pen) = self.pen.filter(|_| finite(at)) else { return Ok(()) };
        self.cancel_drag(editor);
        self.pen = Some(pen);
        let net = check(&editor.doc, self.id)?;
        let world = self.world(editor);
        let Some(inverse) = world.invert() else { return Ok(()) };
        // handles are not in the way of the pen
        let hit = {
            let (points, handle) = (std::mem::take(&mut self.points), self.handle.take());
            let hit = self.hit_in(&net, &world, at, tol);
            (self.points, self.handle) = (points, handle);
            hit
        };
        let drawing = pen.from.or(pen.start.map(|_| usize::MAX));
        let last = pen.from.filter(|p| *p < net.vertices.len()).map(|p| world.apply(net.pos(p))).or(pen.start);
        let place = self.pen_place(&net, &world, at, last, mods, tol);
        let (mut new, mut made, mut target) = (net.clone(), None, None);
        let action = match (drawing, hit) {
            (None, Some(VectorHit::Point(p))) => {
                self.pen = Some(PenState { from: Some(p), ..Default::default() });
                self.select_points([p]);
                Action::Pen { point: None, segment: None, closes: false }
            }
            (None, Some(VectorHit::Segment { segment, t })) => {
                self.insert_point(editor, segment, t)?;
                return Ok(());
            }
            (None, _) => {
                self.pen = Some(PenState { start: Some(place), ..Default::default() });
                self.forget();
                Action::Pen { point: None, segment: None, closes: false }
            }
            (Some(from), Some(VectorHit::Point(p))) if p == from => {
                self.end_path();
                return Ok(());
            }
            (Some(_), None) if pen.start.is_some_and(|s| dist(s, at) <= tol) => {
                self.end_path();
                return Ok(());
            }
            (Some(from), hit) => {
                self.pen = Some(PenState { out: Vec2::ZERO, ..pen });
                let from = if from < new.vertices.len() { from } else { new.add_vertex(inverse.apply(pen.start.unwrap_or(place))) };
                let to = match hit {
                    Some(VectorHit::Point(p)) => {
                        target = Some(p);
                        p
                    }
                    Some(VectorHit::Segment { segment, t }) => {
                        let p = new.split_segment(segment, t);
                        target = Some(p);
                        p
                    }
                    _ => new.add_vertex(inverse.apply(place)),
                };
                let out = turn(&inverse, pen.out);
                if length(out) > 1e-3 && new.is_endpoint(from) {
                    new.vertices[from].mirror = HandleMirror::AngleAndLength;
                }
                connect(&mut new, from, to, out, Vec2::ZERO)?;
                made = new.segments.len().checked_sub(1);
                Action::Pen { point: Some(to), segment: made, closes: target.is_some() }
            }
        };
        if new.vertices.len() > MAX_EDIT_POINTS {
            return invalid("This shape has too many points to edit.");
        }
        let from = if target.is_some() { at } else { place };
        if !self.start(editor, action, new.clone(), from) {
            return Ok(());
        }
        if made.is_some() {
            let id = self.id;
            editor.preview(|doc, ed| store(doc, ed, id, new));
            if let Some(d) = &mut self.drag {
                d.moved = true;
            }
        }
        Ok(())
    }

    /// Lets go of the pen: the new segment is one undo step.
    pub fn pen_up(&mut self, editor: &mut Editor) -> EditResult<bool> {
        let Some(drag) = self.drag.take() else { return Ok(false) };
        let Action::Pen { point, segment, closes } = drag.action else {
            self.drag = Some(drag);
            return self.finish_drag(editor);
        };
        if segment.is_none() {
            return Ok(false);
        }
        self.size = (drag.net.vertices.len(), drag.net.segments.len());
        let out = self.pen.map_or(Vec2::ZERO, |p| p.out);
        self.pen = Some(if closes { PenState::default() } else { PenState { from: point, start: None, out } });
        self.select_points(point);
        Ok(editor.commit_live())
    }

    /// Where the pen would put a point, with the angle and the other points taken into account.
    fn pen_place(&self, net: &VectorNetwork, world: &Affine, at: Vec2, last: Option<Vec2>, mods: PointMods, tol: f32) -> Vec2 {
        if let (true, Some(last)) = (mods.step, last) {
            return add(last, stepped(sub(at, last)));
        }
        if mods.snap { snap_point(at, net.vertices.iter().map(|v| world.apply(v.pos)), tol).0 } else { at }
    }

    /// The curve from the last point to the pointer, in page coordinates, to show before the next click.
    pub fn pen_line(&self, editor: &Editor, at: Vec2, tol: f32, mods: PointMods) -> Option<[Vec2; 4]> {
        let pen = self.pen.filter(|_| self.drag.is_none() && finite(at))?;
        let net = self.net(editor)?;
        let world = self.world(editor);
        let from = pen.from.filter(|p| *p < net.vertices.len()).map(|p| world.apply(net.pos(p))).or(pen.start)?;
        let to = match self.hit_in(&net, &world, at, tol) {
            Some(VectorHit::Point(p)) => world.apply(net.pos(p)),
            _ => self.pen_place(&net, &world, at, Some(from), mods, tol),
        };
        Some([from, add(from, pen.out), to, to])
    }
}

fn scale_of(world: &Affine) -> f32 {
    (world.a * world.d - world.b * world.c).abs().sqrt().max(1e-6)
}

fn check_areas(net: &VectorNetwork) -> EditResult {
    if net.segments.len() > MAX_AREA_SEGMENTS { invalid("This shape has too many points for this.") } else { Ok(()) }
}

fn face_at(net: &VectorNetwork, p: Vec2) -> Option<Face> {
    check_areas(net).ok()?;
    net.face_at(p)
}

/// Adds a segment and fills the area it closes.
fn connect(net: &mut VectorNetwork, a: usize, b: usize, ta: Vec2, tb: Vec2) -> EditResult {
    let joined = net.segments.iter().any(|s| (s.a == a && s.b == b) || (s.a == b && s.b == a));
    let bent = length(ta) > 1e-3
        || length(tb) > 1e-3
        || net.segments.iter().any(|s| (s.a == a && s.b == b || s.a == b && s.b == a) && length(s.ta) + length(s.tb) > 1e-3);
    if a == b || (joined && !bent) {
        return invalid("These points are connected already.");
    }
    let small = check_areas(net).is_ok();
    let before: BTreeSet<Vec<usize>> = if small { net.faces().iter().map(Face::key).collect() } else { BTreeSet::new() };
    net.segments.push(Segment { a, b, ta, tb });
    if small {
        net.fill_new_faces(&before);
    }
    Ok(())
}

/// Removes segments and the points only they used. Returns the new number of each point.
fn remove_segments(net: &mut VectorNetwork, dead: &BTreeSet<usize>) -> Vec<Option<usize>> {
    if dead.is_empty() {
        return (0..net.vertices.len()).map(Some).collect();
    }
    let mut used = vec![false; net.vertices.len()];
    for s in net.segments.iter().enumerate().filter(|(i, _)| !dead.contains(i)).map(|(_, s)| s) {
        used[s.a] = true;
        used[s.b] = true;
    }
    for s in dead.iter().rev() {
        net.delete_segment(*s);
    }
    let mut next = 0;
    used.into_iter()
        .map(|u| {
            next += u as usize;
            u.then(|| next - 1)
        })
        .collect()
}

fn set_radius(net: &mut VectorNetwork, points: &BTreeSet<usize>, radius: f32) {
    for (i, v) in net.vertices.iter_mut().enumerate() {
        if points.is_empty() || points.contains(&i) {
            v.corner_radius = radius.max(0.);
        }
    }
}

/// Moves the place `t` of a segment by `by` with the smallest change of its two handles.
fn bend(net: &mut VectorNetwork, segment: usize, t: f32, by: Vec2) {
    let s = &mut net.segments[segment];
    if length(s.ta) < 1e-3 && length(s.tb) < 1e-3 {
        let third = scaled(sub(net.vertices[s.b].pos, net.vertices[s.a].pos), 1. / 3.);
        (s.ta, s.tb) = (third, scaled(third, -1.));
    }
    let (a, b) = (3. * (1. - t) * (1. - t) * t, 3. * (1. - t) * t * t);
    let share = a * a + b * b;
    s.ta = add(s.ta, scaled(by, a / share));
    s.tb = add(s.tb, scaled(by, b / share));
    net.enforce_mirror(segment, End::Start);
    net.enforce_mirror(segment, End::End);
}

/// Handles along the line between the neighbours of a point.
fn smooth(net: &mut VectorNetwork, p: usize) {
    let ends = net.ends_at(p);
    let far = |net: &VectorNetwork, (s, e): (usize, End)| net.pos(net.vertex_of(s, other(e)));
    match ends[..] {
        [a, b] => {
            let (pa, pb, at) = (far(net, a), far(net, b), net.pos(p));
            let along = sub(pb, pa);
            let l = length(along);
            if l < 1e-3 {
                return;
            }
            net.set_tangent(a.0, a.1, scaled(along, -dist(pa, at) / l / 3.));
            net.set_tangent(b.0, b.1, scaled(along, dist(pb, at) / l / 3.));
            net.vertices[p].mirror = HandleMirror::Angle;
        }
        [a] => {
            let v = scaled(sub(far(net, a), net.pos(p)), 1. / 3.);
            net.set_tangent(a.0, a.1, v);
        }
        _ => {}
    }
}

/// Moves `p` onto the nearest column and row of `others` within `threshold`, or to whole pixels.
fn snap_point(p: Vec2, others: impl Iterator<Item = Vec2>, threshold: f32) -> (Vec2, Vec<GuideLine>) {
    let (mut x, mut y): (Option<Vec2>, Option<Vec2>) = (None, None);
    for o in others {
        if (o.x - p.x).abs() <= threshold && x.is_none_or(|b| (o.x - p.x).abs() < (b.x - p.x).abs()) {
            x = Some(o);
        }
        if (o.y - p.y).abs() <= threshold && y.is_none_or(|b| (o.y - p.y).abs() < (b.y - p.y).abs()) {
            y = Some(o);
        }
    }
    let to = Vec2::new(x.map_or(p.x.round(), |o| o.x), y.map_or(p.y.round(), |o| o.y));
    let mut guides = Vec::new();
    if let Some(o) = x {
        guides.push(GuideLine { axis: Axis::Vertical, at: o.x, from: o.y.min(to.y), to: o.y.max(to.y) });
    }
    if let Some(o) = y {
        guides.push(GuideLine { axis: Axis::Horizontal, at: o.y, from: o.x.min(to.x), to: o.x.max(to.x) });
    }
    (to, guides)
}

/// The page position of a place on a segment, for a mark under the pointer.
pub fn place_on(editor: &Editor, id: NodeId, segment: usize, t: f32) -> Option<Vec2> {
    let net = network_of(&editor.doc, editor.doc.get(id)?).ok()?;
    let c = (segment < net.segments.len() && t.is_finite()).then(|| net.cubic(segment))?;
    Some(editor.doc.world_transform(id).apply(cubic_point(&c, t.clamp(0., 1.))))
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{ArcData, StrokeAlign, StrokeEnd, TextProps, TextRun, TextStyle};
    use vds_render::tiny_skia::{Pixmap, Transform};
    use vds_render::vectorops::paths_area;

    const PLAIN: PointMods = PointMods { step: false, snap: false, free: false };
    const SNAP: PointMods = PointMods { snap: true, ..PLAIN };
    const STEP: PointMods = PointMods { step: true, ..PLAIN };

    fn shape(e: &mut Editor, kind: NodeKind, r: Rect, f: impl FnOnce(&mut Node)) -> NodeId {
        let page = e.page();
        put(e, page, |id| {
            let mut n = Node::new(id, kind);
            n.transform = Affine::translate(r.x, r.y);
            n.size = Vec2::new(r.w, r.h);
            n.fills = vec![Paint::solid(Color::rgb(200, 30, 30))];
            f(&mut n);
            n
        })
    }

    fn picture(e: &Editor) -> Pixmap {
        let mut pm = Pixmap::new(200, 200).unwrap();
        pm.fill(vds_render::tiny_skia::Color::WHITE);
        for id in &e.page_node().children {
            vds_render::render_node_into(&e.doc, *id, Transform::identity(), Transform::identity(), &mut pm);
        }
        pm
    }

    /// The largest difference of any channel, and how many pixels differ by more than 40.
    fn difference(a: &Pixmap, b: &Pixmap) -> usize {
        a.data().chunks(4).zip(b.data().chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 40)).count()
    }

    /// Runs `f` and checks that it is exactly one undo step.
    fn step<T>(e: &mut Editor, f: impl FnOnce(&mut Editor) -> T) -> T {
        let (before, state) = (text_of(e), e.state());
        let out = f(e);
        let after = text_of(e);
        assert_ne!(before, after);
        assert!(!e.is_live());
        e.undo().unwrap();
        assert_eq!((text_of(e), e.state()), (before, state));
        e.redo().unwrap();
        assert_eq!(text_of(e), after);
        out
    }

    fn at(s: &VectorEdit, e: &Editor, point: usize) -> Vec2 {
        s.marks(e).points[point].at
    }

    fn drag(s: &mut VectorEdit, e: &mut Editor, hit: VectorHit, from: Vec2, to: Vec2, mode: DragMode, mods: PointMods) -> Feedback {
        assert!(s.begin_drag(e, hit, from, mode));
        s.update_drag(e, Vec2::new((from.x + to.x) / 2., to.y), mods, 4.);
        let f = s.update_drag(e, to, mods, 4.);
        s.finish_drag(e).unwrap();
        f
    }

    fn square(e: &mut Editor) -> (NodeId, VectorEdit) {
        let id = shape(e, NodeKind::Rectangle, rect(20., 20., 100., 100.), |_| {});
        let s = VectorEdit::enter(e, id).unwrap();
        (id, s)
    }

    fn area(e: &Editor, id: NodeId) -> f64 {
        paths_area(&node_paths(&e.doc, e.node(id).unwrap()).unwrap(), 0.05)
    }

    #[test]
    fn shapes_keep_their_look() {
        let stroke = |n: &mut Node| {
            n.stroke.paints = vec![Paint::solid(Color::BLACK)];
            n.stroke.weight = 6.;
            n.stroke.align = StrokeAlign::Inside;
            n.transform = Affine::translate(60., 40.) * Affine::rotate(0.3);
        };
        type Change = fn(&mut Node);
        let kinds: Vec<(NodeKind, Change)> = vec![
            (NodeKind::Rectangle, |_| {}),
            (NodeKind::Rectangle, |n| n.corner_radii = [10., 0., 200., 25.]),
            (NodeKind::Rectangle, |n| (n.corner_radii, n.corner_smoothing) = ([25.; 4], 0.8)),
            (NodeKind::Rectangle, |n| n.stroke.side_weights = Some([4.; 4])),
            (NodeKind::Ellipse(Default::default()), |_| {}),
            (NodeKind::Ellipse(ArcData { start: 0.5, end: 4., inner_radius: 0.4 }), |_| {}),
            (NodeKind::Polygon { count: 5 }, |n| n.corner_radii = [8.; 4]),
            (NodeKind::Star { count: 6, inner_ratio: 0.5 }, |_| {}),
            (NodeKind::Line, |n| (n.size.y, n.stroke.end, n.stroke.start) = (0., StrokeEnd::Triangle, StrokeEnd::Circle)),
        ];
        for (kind, change) in kinds {
            let mut e = Editor::blank("t");
            let id = shape(&mut e, kind.clone(), rect(0., 0., 100., 80.), |n| {
                stroke(n);
                change(n);
            });
            let (before, text) = (picture(&e), text_of(&e));
            let mut s = VectorEdit::enter(&mut e, id).unwrap();
            assert_eq!(text_of(&e), text, "opening changes nothing");
            // a change that puts everything back in place
            s.select_all();
            s.nudge(&mut e, 3., 0.).unwrap();
            assert!(matches!(e.node(id).unwrap().kind, NodeKind::Vector { .. }));
            s.nudge(&mut e, -3., 0.).unwrap();
            let changed = difference(&before, &picture(&e));
            assert!(changed <= 12, "{kind:?} differs in {changed} pixels");
        }
    }

    #[test]
    fn text_is_outlined() {
        let style = TextStyle { font_size: 40., fills: vec![Paint::solid(Color::BLACK)], ..Default::default() };
        let text = |runs: Vec<TextRun>| NodeKind::Text(TextProps { content: "Agb".into(), style: style.clone(), runs, ..Default::default() });
        let mut e = Editor::blank("t");
        let id = shape(&mut e, text(vec![]), rect(20., 20., 120., 60.), |_| {});
        let before = picture(&e);
        let s = step(&mut e, |e| VectorEdit::enter(e, id).unwrap());
        assert_ne!(s.id(), id);
        assert!(difference(&before, &picture(&e)) <= 4);
        assert!(s.marks(&e).points.len() > 20);

        let mut e = Editor::blank("t");
        let red = TextStyle { fills: vec![Paint::solid(Color::rgb(255, 0, 0))], ..style.clone() };
        let id = shape(&mut e, text(vec![TextRun { start: 1, end: 2, style: red }]), rect(20., 20., 120., 60.), |n| n.opacity = 0.5);
        let (before, was) = (picture(&e), text_of(&e));
        assert!(VectorEdit::enter(&mut e, id).is_err());
        assert_eq!(text_of(&e), was);
        let group = step(&mut e, |e| e.outline_text(&[id]).unwrap())[0];
        assert_eq!(e.node(group).unwrap().children.len(), 2);
        assert!(difference(&before, &picture(&e)) <= 4);
    }

    #[test]
    fn points_are_hit_selected_and_dragged() {
        let mut e = Editor::blank("t");
        let (id, mut s) = square(&mut e);
        assert_eq!(s.hit(&e, v(21., 19.), 4.), Some(VectorHit::Point(0)));
        assert!(matches!(s.hit(&e, v(70., 21.), 4.), Some(VectorHit::Segment { segment: 0, t }) if (t - 0.5).abs() < 0.01));
        assert_eq!(s.hit(&e, v(70., 70.), 4.), None);
        step(&mut e, |e| drag(&mut s, e, VectorHit::Point(2), v(120., 120.), v(160., 141.), DragMode::Move, PLAIN));
        near(at(&s, &e, 2), v(160., 141.));
        near(at(&s, &e, 0), v(20., 20.));
        let n = e.node(id).unwrap();
        near(n.size, v(140., 121.));
        // back in line with the others, in both directions
        let f = drag(&mut s, &mut e, VectorHit::Point(2), v(160., 141.), v(122., 118.), DragMode::Move, SNAP);
        assert_eq!(f.guides.len(), 2);
        near(at(&s, &e, 2), v(120., 120.));
        drag(&mut s, &mut e, VectorHit::Point(2), v(120., 120.), v(150., 148.), DragMode::Move, STEP);
        near(at(&s, &e, 2), v(149., 149.));

        s.click(Some(VectorHit::Point(0)), false);
        s.click(Some(VectorHit::Point(1)), true);
        s.click(Some(VectorHit::Point(0)), true);
        assert_eq!(s.selected_points().collect::<Vec<_>>(), [1]);
        s.marquee(&e, rect(160., 160., -30., -60.), &[1]);
        assert_eq!(s.selected_points().collect::<Vec<_>>(), [1, 2]);
        near_rect(s.selection_bounds(&e).unwrap(), rect(120., 20., 29., 129.));
    }

    #[test]
    fn escape_puts_everything_back() {
        let mut e = Editor::blank("t");
        let (_, mut s) = square(&mut e);
        let (before, state) = (text_of(&e), e.state());
        for (hit, mode) in
            [(VectorHit::Point(0), DragMode::Move), (VectorHit::Point(0), DragMode::Bend), (VectorHit::Segment { segment: 1, t: 0.4 }, DragMode::Bend)]
        {
            assert!(s.begin_drag(&mut e, hit, v(20., 20.), mode));
            s.update_drag(&mut e, v(50., 90.), PLAIN, 4.);
            assert_ne!(text_of(&e), before);
            s.cancel_drag(&mut e);
            assert_eq!((text_of(&e), e.state()), (before.clone(), state));
        }
        assert!(s.begin_drag(&mut e, VectorHit::Point(0), v(20., 20.), DragMode::Move));
        assert!(!s.finish_drag(&mut e).unwrap());
        assert_eq!((text_of(&e), e.state()), (before, state));
    }

    #[test]
    fn handles_mirror_and_segments_bend() {
        let mut e = Editor::blank("t");
        let (id, mut s) = square(&mut e);
        step(&mut e, |e| drag(&mut s, e, VectorHit::Point(1), v(120., 20.), v(140., 40.), DragMode::Bend, PLAIN));
        let handles = s.marks(&e).handles;
        assert_eq!(handles.len(), 2);
        let mut ends: Vec<Vec2> = handles.iter().map(|h| h.at).collect();
        ends.sort_by(|a, b| a.x.total_cmp(&b.x));
        near(ends[0], v(100., 0.));
        near(ends[1], v(140., 40.));
        let h = handles.iter().find(|h| h.at.x > 120.).unwrap();
        let grab = VectorHit::Handle { segment: h.segment, end: h.end };
        assert_eq!(s.hit(&e, h.at, 2.), Some(grab));
        // only the angle is shared
        s.set_mirror(&mut e, HandleMirror::Angle).unwrap();
        drag(&mut s, &mut e, grab, h.at, v(120., 80.), DragMode::Move, PLAIN);
        let marks = s.marks(&e).handles;
        let back = marks.iter().find(|m| m.end != h.end).unwrap().at;
        near(back, v(120., 20. - 20f32.hypot(20.)));
        // free of the other
        drag(&mut s, &mut e, grab, v(120., 80.), v(160., 60.), DragMode::Move, PointMods { free: true, ..PLAIN });
        let marks = s.marks(&e).handles;
        near(marks.iter().find(|m| m.end != h.end).unwrap().at, back);
        assert_eq!(e.node(id).unwrap().kind.clone(), e.node(id).unwrap().kind);
        s.set_mirror(&mut e, HandleMirror::AngleAndLength).unwrap();

        let mut e = Editor::blank("t");
        let (_, mut s) = square(&mut e);
        step(&mut e, |e| drag(&mut s, e, VectorHit::Segment { segment: 0, t: 0.5 }, v(70., 20.), v(75., 50.), DragMode::Bend, PLAIN));
        let c = s.marks(&e).segments[0].curve;
        near(cubic_point(&c, 0.5), v(75., 50.));
        // moved as a whole
        drag(&mut s, &mut e, VectorHit::Segment { segment: 2, t: 0.5 }, v(70., 120.), v(70., 150.), DragMode::Move, PLAIN);
        near(at(&s, &e, 2), v(120., 150.));
        near(at(&s, &e, 3), v(20., 150.));
    }

    #[test]
    fn points_come_and_go() {
        let mut e = Editor::blank("t");
        let (id, mut s) = square(&mut e);
        let p = step(&mut e, |e| s.insert_point(e, 0, 0.5).unwrap());
        assert_eq!(p, 4);
        near(at(&s, &e, 4), v(70., 20.));
        assert!((area(&e, id) - 10_000.).abs() < 1.);
        assert!(step(&mut e, |e| s.delete(e, true).unwrap()));
        assert!((area(&e, id) - 10_000.).abs() < 1.);
        s.select_points([1]);
        s.delete(&mut e, true).unwrap();
        assert!((area(&e, id) - 5_000.).abs() < 1.);
        e.undo().unwrap();
        assert!(s.sync(&e) && !s.has_selection());
        // with a gap the path is open
        s.select_points([1]);
        step(&mut e, |e| s.delete(e, false).unwrap());
        let marks = s.marks(&e);
        assert_eq!((marks.points.len(), marks.segments.len()), (3, 2));
        assert_eq!(marks.points.iter().filter(|p| p.open).count(), 2);
        step(&mut e, |e| s.close(e).unwrap());
        assert!((area(&e, id) - 5_000.).abs() < 1.);
        assert!(s.close(&mut e).is_err());
        s.select_all();
        assert!(!step(&mut e, |e| s.delete(e, false).unwrap()));
        assert!(e.node(id).is_err() && !s.sync(&e));
    }

    #[test]
    fn cut_and_join() {
        let mut e = Editor::blank("t");
        let (id, mut s) = square(&mut e);
        step(&mut e, |e| s.cut(e, VectorHit::Point(1)).unwrap());
        let [new] = s.selected_points().collect::<Vec<_>>()[..] else { panic!() };
        assert_eq!(s.marks(&e).points.iter().filter(|p| p.open).count(), 2);
        drag(&mut s, &mut e, VectorHit::Point(new), v(120., 20.), v(150., 60.), DragMode::Move, PLAIN);
        assert_eq!(s.marks(&e).points.len(), 5);
        // dropped on the other end it is one point again
        step(&mut e, |e| drag(&mut s, e, VectorHit::Point(new), v(150., 60.), v(121., 21.), DragMode::Move, SNAP));
        assert_eq!(s.marks(&e).points.len(), 4);
        assert!((area(&e, id) - 10_000.).abs() < 1.);
        near_rect(e.bounds(id).unwrap(), rect(20., 20., 100., 100.));

        s.cut(&mut e, VectorHit::Segment { segment: 0, t: 0.5 }).unwrap();
        let ends: Vec<usize> = s.marks(&e).points.iter().filter(|p| p.open).map(|p| p.point).collect();
        s.select_points(ends.iter().copied());
        step(&mut e, |e| s.join(e).unwrap());
        assert!((area(&e, id) - 10_000.).abs() < 1.);
        let corners: Vec<usize> = [v(20., 20.), v(120., 120.)].iter().filter_map(|c| s.marks(&e).points.iter().position(|p| dist(p.at, *c) < 0.1)).collect();
        s.select_points(corners);
        step(&mut e, |e| s.join(e).unwrap());
        assert!(s.join(&mut e).is_err());
    }

    #[test]
    fn the_pen_goes_on_from_an_open_end() {
        let mut e = Editor::blank("t");
        let id = shape(&mut e, NodeKind::Line, rect(20., 20., 50., 0.), |_| {});
        let mut s = VectorEdit::enter(&mut e, id).unwrap();
        s.take_pen(&mut e);
        let click = |s: &mut VectorEdit, e: &mut Editor, x: f32, y: f32| {
            s.pen_down(e, v(x, y), 4., PLAIN).unwrap();
            s.pen_up(e).unwrap()
        };
        let before = text_of(&e);
        assert!(!click(&mut s, &mut e, 70., 21.));
        assert!(s.is_drawing() && text_of(&e) == before);
        near(s.pen_line(&e, v(90., 90.), 4., PLAIN).unwrap()[0], v(70., 20.));
        step(&mut e, |e| click(&mut s, e, 70., 70.));
        // pressed and dragged: a curve with handles on both sides
        step(&mut e, |e| {
            s.pen_down(e, v(20., 70.), 4., PLAIN).unwrap();
            s.update_drag(e, v(20., 60.), PLAIN, 4.);
            s.pen_up(e).unwrap()
        });
        let last = s.marks(&e).segments[2].curve;
        near(last[2], v(20., 80.));
        near(s.pen_line(&e, v(0., 0.), 1., PLAIN).unwrap()[1], v(20., 60.));
        step(&mut e, |e| click(&mut s, e, 21., 21.));
        assert!(s.has_pen() && !s.is_drawing());
        let NodeKind::Vector { network: Some(net), .. } = &e.node(id).unwrap().kind else { panic!() };
        assert_eq!((net.vertices.len(), net.segments.len(), net.regions.len()), (4, 4, 1));

        // a second path in the same shape, which is not there until it has a line
        let before = text_of(&e);
        click(&mut s, &mut e, 100., 100.);
        assert!(s.marks(&e).pen_start.is_some());
        s.end_path();
        assert_eq!(text_of(&e), before);
        click(&mut s, &mut e, 100., 100.);
        step(&mut e, |e| click(&mut s, e, 140., 100.));
        s.drop_pen(&mut e);
        near(at(&s, &e, 5), v(140., 100.));
        near(at(&s, &e, 0), v(20., 20.));
    }

    #[test]
    fn areas_fill_and_empty() {
        let mut e = Editor::blank("t");
        let (id, mut s) = square(&mut e);
        s.select_points([0, 2]);
        s.join(&mut e).unwrap();
        let (right, left) = (v(100., 40.), v(40., 100.));
        assert!(s.area_at(&e, v(5., 5.)).is_none());
        // the region around both halves is still one area with its own fill
        for p in [right, left] {
            if s.area_at(&e, p).unwrap().filled {
                s.toggle_area(&mut e, p).unwrap();
            }
            assert!(!s.area_at(&e, p).unwrap().filled);
        }
        let NodeKind::Vector { network: Some(net), .. } = &e.node(id).unwrap().kind else { panic!() };
        let regions = net.regions.len();
        assert!(step(&mut e, |e| s.toggle_area(e, right).unwrap()));
        let NodeKind::Vector { network: Some(net), .. } = &e.node(id).unwrap().kind else { panic!() };
        assert_eq!(net.regions.len(), regions + 1);
        assert!(s.toggle_area(&mut e, v(5., 5.)).is_err());
        e.edit_nodes(&[id], |n| n.fills.clear()).unwrap();
        step(&mut e, |e| s.toggle_area(e, left).unwrap());
        assert_eq!(e.node(id).unwrap().fills.len(), 1);
    }

    #[test]
    fn a_closed_shape_without_a_colour_is_filled_first() {
        let mut e = Editor::blank("t");
        let (id, mut s) = square(&mut e);
        e.edit_nodes(&[id], |n| n.fills.clear()).unwrap();
        let middle = v(70., 70.);
        assert!(!s.area_at(&e, middle).unwrap().filled);
        assert!(step(&mut e, |e| s.toggle_area(e, middle).unwrap()));
        assert_eq!(e.node(id).unwrap().fills.len(), 1);
        assert!(s.area_at(&e, middle).unwrap().filled);
        assert!(!step(&mut e, |e| s.toggle_area(e, middle).unwrap()));
    }

    #[test]
    fn many_points_at_once() {
        let mut e = Editor::blank("t");
        let (id, mut s) = square(&mut e);
        s.select_points([0, 1]);
        step(&mut e, |e| s.nudge(e, 0., -10.).unwrap());
        near(at(&s, &e, 0), v(20., 10.));
        s.select_points([0, 3]);
        s.nudge(&mut e, 5., 0.).unwrap();
        s.select_points([0, 1, 2]);
        step(&mut e, |e| s.align(e, Align::Right).unwrap());
        near(at(&s, &e, 0), v(120., 10.));
        s.insert_point(&mut e, 1, 0.1).unwrap();
        s.select_points([1, 2, 4]);
        step(&mut e, |e| s.distribute(e, crate::ops::Axis::Vertical).unwrap());
        near(at(&s, &e, 4), v(120., 65.));
        s.select_points([2]);
        step(&mut e, |e| s.toggle_smooth(e).unwrap());
        assert_eq!(s.marks(&e).handles.len(), 2);
        step(&mut e, |e| s.toggle_smooth(e).unwrap());
        assert!(s.marks(&e).handles.is_empty());

        let (id2, mut s) = square(&mut e);
        assert_ne!(id, id2);
        step(&mut e, |e| {
            for r in [3., 9., 20.] {
                s.set_radius(e, r, true).unwrap();
            }
            e.commit_live()
        });
        assert!((area(&e, id2) - (10_000. - (4. - std::f64::consts::PI) * 400.)).abs() < 5.);
        s.select_points([0]);
        assert!(s.begin_radius_drag(&mut e, 0, v(20., 20.)));
        s.update_drag(&mut e, v(50., 60.), PLAIN, 0.);
        s.finish_drag(&mut e).unwrap();
        assert_eq!(s.marks(&e).points[0].radius, 50.);
        s.set_cap(&mut e, Some(StrokeCap::Round)).unwrap();
        assert!(s.set_radius(&mut e, f32::NAN, false).is_err() && s.nudge(&mut e, f32::INFINITY, 0.).is_err());
    }

    #[test]
    fn layers_without_points_are_refused() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let frame = put_frame(&mut e, page, rect(0., 0., 50., 50.));
        let flat = shape(&mut e, NodeKind::Ellipse(Default::default()), rect(0., 0., 0., 0.), |_| {});
        let sides = shape(&mut e, NodeKind::Rectangle, rect(0., 0., 9., 9.), |n| {
            n.stroke.paints = vec![Paint::solid(Color::BLACK)];
            n.stroke.side_weights = Some([1., 0., 0., 0.]);
        });
        let before = text_of(&e);
        for id in [frame, flat, sides, page, NodeId(9999)] {
            assert!(VectorEdit::enter(&mut e, id).is_err());
        }
        assert_eq!(text_of(&e), before);
    }

    #[test]
    fn any_order_of_calls_is_safe() {
        let mut dice = 11u64;
        let mut next = |below: usize| {
            dice = dice.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (dice >> 40) as usize % below
        };
        for round in 0..25 {
            let mut e = Editor::blank("t");
            let kind =
                [NodeKind::Rectangle, NodeKind::Ellipse(Default::default()), NodeKind::Star { count: 5, inner_ratio: 0.4 }, NodeKind::Line][round % 4].clone();
            let id = shape(&mut e, kind, rect(20., 20., 100., 90.), |_| {});
            let mut s = VectorEdit::enter(&mut e, id).unwrap();
            let odd = [f32::NAN, f32::INFINITY, -1e30, 1e8];
            for _ in 0..80 {
                let p = if next(12) == 0 { v(odd[next(4)], 1.) } else { v(next(150) as f32, next(150) as f32) };
                let (i, j) = (next(14), next(14));
                let t = if next(9) == 0 { f32::NAN } else { next(11) as f32 / 10. };
                let end = if next(2) == 0 { End::Start } else { End::End };
                let hit = [VectorHit::Point(i), VectorHit::Segment { segment: i, t }, VectorHit::Handle { segment: i, end }][next(3)];
                let mods = PointMods { step: next(2) == 0, snap: next(2) == 0, free: next(3) == 0 };
                match next(22) {
                    0 => s.click(Some(hit), next(2) == 0),
                    1 => s.select_points([i, j]),
                    2 => drop(s.begin_drag(&mut e, hit, p, if next(2) == 0 { DragMode::Bend } else { DragMode::Move })),
                    3 | 4 => drop(s.update_drag(&mut e, p, mods, 5.)),
                    5 => drop(s.finish_drag(&mut e).unwrap()),
                    6 => s.cancel_drag(&mut e),
                    7 => drop(s.insert_point(&mut e, i, t)),
                    8 => {
                        if !s.delete(&mut e, next(2) == 0).unwrap() {
                            break;
                        }
                    }
                    9 => drop(s.cut(&mut e, hit)),
                    10 => drop(s.join(&mut e)),
                    11 => drop(s.close(&mut e)),
                    12 => s.take_pen(&mut e),
                    13 | 14 => drop(s.pen_down(&mut e, p, 5., mods)),
                    15 => drop(s.pen_up(&mut e).unwrap()),
                    16 => drop(s.toggle_area(&mut e, p)),
                    17 => drop(s.toggle_smooth(&mut e).unwrap()),
                    18 => drop(s.set_mirror(&mut e, HandleMirror::Angle).unwrap()),
                    19 => drop(s.begin_radius_drag(&mut e, i, p)),
                    20 => {
                        e.undo().unwrap();
                        if e.node(id).is_err() || !s.sync(&e) {
                            break;
                        }
                    }
                    _ => drop(s.nudge(&mut e, p.x, 3.)),
                }
                s.marks(&e);
                s.pen_line(&e, p, 3., mods);
                let NodeKind::Vector { network: Some(net), .. } = &e.node(id).unwrap().kind else { continue };
                assert!(net.is_valid());
            }
            e.commit_live();
            e.doc.to_json().unwrap();
        }
    }
}
