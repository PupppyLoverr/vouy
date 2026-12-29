//! Shapes made from other shapes: offset paths, live corners, width profiles, image trace and text along a path.

use std::collections::HashMap;

use vds_doc::{Affine, Command, Document, FillRule, Node, NodeId, NodeKind, Paint, PaintKind, Path, PathCmd, Vec2, VectorNetwork, resolve_node};
use vds_render::text_outlines;
use vds_render::vectorops::{Shapes, join_or_cut, node_paths, outline_stroke, paths_to_shapes, shapes_to_paths};

use super::*;
use crate::canvas::vector_edit::network_of;
use crate::editor::{EditError, EditResult, Editor};

/// The longest side of the picture that is traced. Larger ones are made smaller first.
const TRACE_SIDE: u32 = 1024;

/// How the width of a stroke changes along its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidthProfile {
    TaperEnd,
    TaperStart,
    TaperBoth,
    Bulge,
}

impl WidthProfile {
    pub const ALL: [(WidthProfile, &str); 4] =
        [(Self::TaperEnd, "taper_end"), (Self::TaperStart, "taper_start"), (Self::TaperBoth, "taper_both"), (Self::Bulge, "bulge")];

    /// The share of the full width at `t`, 0 at the start of the line and 1 at its end.
    fn at(self, t: f32) -> f32 {
        let wave = (t * std::f32::consts::PI).sin();
        match self {
            Self::TaperEnd => 1. - t,
            Self::TaperStart => t,
            Self::TaperBoth => wave,
            Self::Bulge => 0.35 + 0.65 * wave,
        }
    }
}

/// A vector layer of `paths`, which lie where `template` has its own coordinates.
fn shape_at(id: NodeId, name: String, paths: &[Path], template: &Node) -> Node {
    let mut network = VectorNetwork::from_paths(paths);
    let area = network.bounds();
    network.translate(Vec2::new(-area.x, -area.y));
    let mut n = Node::new(id, NodeKind::Vector { paths: network.to_paths(), network: Some(network) });
    n.name = name;
    n.transform = template.transform * Affine::translate(area.x, area.y);
    n.size = Vec2::new(area.w.max(1.), area.h.max(1.));
    n.fills = template.fills.clone();
    n.stroke = template.stroke.clone();
    n.effects = template.effects.clone();
    n.opacity = template.opacity;
    n.constraints = template.constraints;
    n.layout_child = template.layout_child;
    n
}

/// Puts `node` where the layer `old` is, and removes `old`.
fn replace(doc: &mut Document, tx: &mut Tx, old: NodeId, node: Node) -> EditResult {
    let parent = parent_of(doc, old)?;
    let index = index_of(doc, parent, old);
    tx.cmd(doc, Command::Insert { parent, index: index + 1, nodes: vec![node] })?;
    tx.cmd(doc, Command::Remove { id: old })?;
    relayout(doc, &mut tx.ed, &[parent]);
    Ok(())
}

fn plain(doc: &Document, id: NodeId) -> EditResult<Node> {
    check_movable(doc, &[id])?;
    let n = layer(doc, id)?;
    if is_main(n) || is_instance(n) || !n.children.is_empty() && !matches!(n.kind, NodeKind::BooleanOp(_)) {
        return Err(EditError::invalid("This works on a single shape."));
    }
    Ok(n.clone())
}

/// The lines of a path as points, one list per part, and whether each part is closed.
fn polylines(path: &Path) -> Vec<(Vec<Vec2>, bool)> {
    let mut out: Vec<(Vec<Vec2>, bool)> = Vec::new();
    let mut at = Vec2::ZERO;
    let mix = |a: Vec2, b: Vec2, t: f32| Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    for cmd in &path.cmds {
        let mut curve = |points: &[Vec2], at: &mut Vec2| {
            let Some((list, _)) = out.last_mut() else { return };
            let steps = if points.len() == 1 { 1 } else { 24 };
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let mut p: Vec<Vec2> = std::iter::once(*at).chain(points.iter().copied()).collect();
                while p.len() > 1 {
                    p = p.windows(2).map(|w| mix(w[0], w[1], t)).collect();
                }
                list.push(p[0]);
            }
            *at = points[points.len() - 1];
        };
        match *cmd {
            PathCmd::MoveTo(p) => {
                out.push((vec![p], false));
                at = p;
            }
            PathCmd::LineTo(p) => curve(&[p], &mut at),
            PathCmd::QuadTo(a, b) => curve(&[a, b], &mut at),
            PathCmd::CubicTo(a, b, c) => curve(&[a, b, c], &mut at),
            PathCmd::Close => {
                if let Some((list, closed)) = out.last_mut() {
                    *closed = true;
                    if let Some(&first) = list.first() {
                        at = first;
                        list.push(first);
                    }
                }
            }
        }
    }
    out.retain(|(l, _)| l.len() > 1);
    out
}

/// A line measured by its length.
struct Measured {
    points: Vec<Vec2>,
    lengths: Vec<f32>,
}

impl Measured {
    fn new(points: Vec<Vec2>) -> Self {
        let mut lengths = vec![0.];
        for w in points.windows(2) {
            let d = (w[1].x - w[0].x).hypot(w[1].y - w[0].y);
            lengths.push(lengths.last().copied().unwrap_or(0.) + d);
        }
        Self { points, lengths }
    }

    fn length(&self) -> f32 {
        self.lengths.last().copied().unwrap_or(0.)
    }

    /// The point at `s` along the line and the direction there. Past an end the line goes straight on.
    fn at(&self, s: f32) -> (Vec2, Vec2) {
        let i = self.lengths.partition_point(|l| *l < s).clamp(1, self.points.len() - 1);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let len = (self.lengths[i] - self.lengths[i - 1]).max(1e-6);
        let dir = Vec2::new((b.x - a.x) / len, (b.y - a.y) / len);
        let d = s - self.lengths[i - 1];
        (Vec2::new(a.x + dir.x * d, a.y + dir.y * d), dir)
    }
}

/// The outline of a line that is `width` wide times what the profile says.
fn profiled(line: &Measured, width: f32, profile: WidthProfile) -> Path {
    let length = line.length();
    let steps = ((length / 3.) as usize).clamp(16, 800);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let (p, d) = line.at(t * length);
        let half = width * profile.at(t).max(0.) / 2.;
        left.push(Vec2::new(p.x - d.y * half, p.y + d.x * half));
        right.push(Vec2::new(p.x + d.y * half, p.y - d.x * half));
    }
    left.extend(right.into_iter().rev());
    polygon(&left)
}

fn polygon(points: &[Vec2]) -> Path {
    let mut cmds: Vec<PathCmd> = points.iter().enumerate().map(|(i, p)| if i == 0 { PathCmd::MoveTo(*p) } else { PathCmd::LineTo(*p) }).collect();
    cmds.push(PathCmd::Close);
    Path { cmds, fill_rule: FillRule::NonZero }
}

/// The edges between the pixels that are set and those that are not, as closed loops.
fn contours(set: &[bool], w: usize, h: usize) -> Vec<Vec<[f64; 2]>> {
    let on = |x: isize, y: isize| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && set[y as usize * w + x as usize];
    let mut edges: HashMap<(usize, usize), Vec<(usize, usize)>> = HashMap::new();
    for y in 0..h {
        for x in 0..w {
            let (i, j) = (x as isize, y as isize);
            if !on(i, j) {
                continue;
            }
            let mut edge = |a, b| edges.entry(a).or_default().push(b);
            if !on(i, j - 1) {
                edge((x, y), (x + 1, y));
            }
            if !on(i + 1, j) {
                edge((x + 1, y), (x + 1, y + 1));
            }
            if !on(i, j + 1) {
                edge((x + 1, y + 1), (x, y + 1));
            }
            if !on(i - 1, j) {
                edge((x, y + 1), (x, y));
            }
        }
    }
    let mut starts: Vec<_> = edges.keys().copied().collect();
    starts.sort_unstable_by_key(|p| (p.1, p.0));
    let mut out = Vec::new();
    for start in starts {
        while let Some(mut next) = edges.get_mut(&start).and_then(Vec::pop) {
            let mut points = vec![start];
            while next != start {
                points.push(next);
                let Some(after) = edges.get_mut(&next).and_then(Vec::pop) else { break };
                next = after;
            }
            out.push(points.iter().map(|p| [p.0 as f64, p.1 as f64]).collect());
        }
    }
    out
}

/// The points that are needed to stay within `tolerance` of the line.
fn simplified(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    let mut keep = vec![false; points.len()];
    let n = points.len();
    if n < 4 {
        return points.to_vec();
    }
    // A loop is cut at its first point and at the point farthest from it.
    let far = (1..n).max_by(|a, b| dist(points[0], points[*a]).total_cmp(&dist(points[0], points[*b]))).unwrap_or(n / 2);
    keep[0] = true;
    keep[far] = true;
    let mut parts = vec![(0, far), (far, n)];
    while let Some((a, b)) = parts.pop() {
        let end = points[b % n];
        let worst = (a + 1..b).map(|i| (i, from_line(points[i], points[a], end))).max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = worst.filter(|w| w.1 > tolerance) {
            debug_assert!(d > 0.);
            keep[i] = true;
            parts.push((a, i));
            parts.push((i, b));
        }
    }
    points.iter().zip(keep).filter_map(|(p, k)| k.then_some(*p)).collect()
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn from_line(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let len = dist(a, b);
    if len == 0. {
        return dist(p, a);
    }
    ((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])).abs() / len
}

impl Editor {
    /// Grows a shape by `distance` on every side, or shrinks it when negative. The layer becomes a vector shape.
    pub fn offset_path(&mut self, id: NodeId, distance: f32) -> EditResult<NodeId> {
        if !distance.is_finite() || distance == 0. || distance.abs() > 1000. {
            return Err(EditError::invalid("The offset is a number of pixels, not 0 and at most 1000."));
        }
        self.create_one(|doc, tx| {
            let n = plain(doc, id)?;
            let empty = || EditError::invalid("This layer has no area to offset.");
            let paths = node_paths(doc, &n).filter(|p| !p.is_empty()).ok_or_else(empty)?;
            let mut stroke = n.stroke.clone();
            (stroke.weight, stroke.side_weights, stroke.dashes) = (distance.abs() * 2., None, Vec::new());
            (stroke.align, stroke.join) = (vds_doc::StrokeAlign::Center, vds_doc::StrokeJoin::Round);
            (stroke.start, stroke.end) = Default::default();
            let band: Shapes = paths_to_shapes(&outline_stroke(&paths, &stroke, None), 0.05);
            let fill = paths_to_shapes(&paths, 0.05);
            let made = shapes_to_paths(&join_or_cut(&fill, &band, distance > 0.), 0.08);
            if made.is_empty() {
                return Err(EditError::invalid("Nothing is left of the shape at this offset."));
            }
            let node = shape_at(doc.alloc_id(), n.name.clone(), &made, &n);
            let new = node.id;
            replace(doc, tx, id, node)?;
            Ok(new)
        })
    }

    /// Rounds the points of a shape. With no points given, all of them. The radius stays editable.
    pub fn set_point_corners(&mut self, id: NodeId, points: &[usize], radius: f32) -> EditResult<bool> {
        if !(radius.is_finite() && (0. ..=10_000.).contains(&radius)) {
            return Err(EditError::invalid("A corner radius is between 0 and 10000."));
        }
        let n = plain(&self.doc, id)?;
        let mut net = network_of(&self.doc, &n)?;
        if points.iter().any(|p| *p >= net.vertices.len()) {
            return Err(EditError::invalid(format!("This shape has {} points.", net.vertices.len())));
        }
        for (i, v) in net.vertices.iter_mut().enumerate() {
            if points.is_empty() || points.contains(&i) {
                v.corner_radius = radius;
            }
        }
        self.edit_nodes(&[id], |n| {
            n.kind = NodeKind::Vector { paths: net.to_paths(), network: Some(net.clone()) };
            n.corner_radii = [0.; 4];
            (n.fill_geometry, n.stroke_geometry) = (None, None);
        })
    }

    /// Makes the stroke of a shape a filled shape whose width follows the profile.
    pub fn width_profile(&mut self, id: NodeId, profile: WidthProfile) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let n = plain(doc, id)?;
            let none = || EditError::invalid("Select a line or a shape that has a stroke.");
            if n.stroke.weight <= 0. || !n.stroke.paints.iter().any(|p| p.visible) {
                return Err(none());
            }
            let lines: Vec<_> = node_paths(doc, &n).ok_or_else(none)?.iter().flat_map(polylines).collect();
            let made: Vec<Path> = lines.into_iter().map(|(points, _)| profiled(&Measured::new(points), n.stroke.weight, profile)).collect();
            if made.is_empty() {
                return Err(none());
            }
            let mut look = Node { fills: n.stroke.paints.clone(), ..n.clone() };
            look.stroke.paints.clear();
            let node = shape_at(doc.alloc_id(), n.name.clone(), &made, &look);
            let new = node.id;
            replace(doc, tx, id, node)?;
            Ok(new)
        })
    }

    /// Traces the dark (or, in a picture with clear parts, the solid) areas of an image into a vector shape
    /// that lies over it. `level` from 0 to 1 is where dark ends.
    pub fn trace_image(&mut self, id: NodeId, level: f32) -> EditResult<NodeId> {
        if !(0. ..=1.).contains(&level) {
            return Err(EditError::invalid("The level is a number from 0 to 1."));
        }
        let n = layer(&self.doc, id)?;
        let not = || EditError::invalid("Select a layer with a picture.");
        let image = n.fills.iter().rev().find_map(|p| match &p.kind {
            PaintKind::Image { image_ref, .. } if p.visible => self.doc.images.get(image_ref),
            _ => None,
        });
        let picture = image::load_from_memory(image.ok_or_else(not)?).map_err(|_| not())?;
        let picture = if picture.width().max(picture.height()) > TRACE_SIDE { picture.thumbnail(TRACE_SIDE, TRACE_SIDE) } else { picture };
        let rgba = picture.to_rgba8();
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        let clear = rgba.pixels().any(|p| p[3] < 128);
        let luma = |p: &image::Rgba<u8>| (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.;
        let dark = rgba.pixels().any(|p| p[3] >= 128 && luma(p) < level);
        // A picture with clear parts and nothing dark in it is traced by what is solid.
        let set: Vec<bool> = rgba.pixels().map(|p| p[3] >= 128 && (luma(p) < level || clear && !dark)).collect();
        let (sx, sy) = (n.size.x / w as f32, n.size.y / h as f32);
        let at = |p: &[f64; 2]| Vec2::new(p[0] as f32 * sx, p[1] as f32 * sy);
        let loops: Vec<Vec<[f64; 2]>> = contours(&set, w, h).iter().map(|l| simplified(l, 0.9)).filter(|l| l.len() > 2).collect();
        let points: usize = loops.iter().map(Vec::len).sum();
        if loops.is_empty() {
            return Err(EditError::invalid("Nothing in this picture is darker than the level."));
        }
        if points > crate::file::MAX_POINTS as usize {
            return Err(EditError::invalid("This picture is too detailed to trace. Try a lower level or a simpler picture."));
        }
        let mut path = Path { cmds: Vec::new(), fill_rule: FillRule::EvenOdd };
        for l in &loops {
            path.cmds.extend(polygon(&l.iter().map(at).collect::<Vec<_>>()).cmds);
        }
        let mut look = Node { effects: Vec::new(), ..n.clone() };
        look.fills = vec![Paint::solid(vds_doc::Color::BLACK)];
        look.stroke.paints.clear();
        let name = format!("{} trace", n.name);
        self.create_one(|doc, tx| {
            check_movable(doc, &[id])?;
            let parent = parent_of(doc, id)?;
            let mut node = shape_at(doc.alloc_id(), name, &[path], &look);
            node.layout_child.absolute = true;
            let new = node.id;
            tx.cmd(doc, Command::Insert { parent, index: index_of(doc, parent, id) + 1, nodes: vec![node] })?;
            relayout(doc, &mut tx.ed, &[parent]);
            Ok(new)
        })
    }

    /// Turns a text into shapes that follow the line of another layer. The letters keep their look.
    pub fn text_on_path(&mut self, text: NodeId, path: NodeId, start: f32) -> EditResult<NodeId> {
        if !start.is_finite() {
            return Err(EditError::invalid("That number is too large."));
        }
        self.create_one(|doc, tx| {
            check_movable(doc, &[text])?;
            let n = resolve_node(doc, layer(doc, text)?).into_owned();
            let NodeKind::Text(props) = &n.kind else { return Err(EditError::invalid("The first layer has to be a text.")) };
            let along = layer(doc, path)?.clone();
            let none = || EditError::invalid("The second layer has no line to follow.");
            let lines: Vec<_> = node_paths(doc, &along).ok_or_else(none)?.iter().flat_map(polylines).collect();
            let (points, _) = lines.into_iter().next().ok_or_else(none)?;
            // The line in the coordinates of the parent of the text.
            let parent = parent_of(doc, text)?;
            let to = page_inverse(doc, parent)? * doc.world_transform(path);
            let line = Measured::new(points.into_iter().map(|p| to.apply(p)).collect());
            let outlines = text_outlines(props, n.size);
            let glyphs: Vec<(Path, Vec<Paint>)> =
                outlines.into_iter().filter(|o| !o.path.is_empty()).map(|o| (vds_render::vectorops::sk_to_doc(&o.path, FillRule::NonZero), o.fills)).collect();
            let baseline = props.style.font_size;
            let bend = |p: Vec2| {
                let (at, d) = line.at(start + p.x);
                let off = p.y - baseline;
                Vec2::new(at.x - d.y * off, at.y + d.x * off)
            };
            let mut made: Vec<Path> = Vec::new();
            for (glyph, _) in &glyphs {
                for (points, _) in polylines(glyph) {
                    let bent: Vec<Vec2> = points.into_iter().map(bend).collect();
                    made.push(polygon(&bent));
                }
            }
            if made.is_empty() {
                return Err(EditError::invalid("There are no letters to place."));
            }
            let mut all = Path { cmds: Vec::new(), fill_rule: FillRule::NonZero };
            made.into_iter().for_each(|p| all.cmds.extend(p.cmds));
            let mut look = Node { transform: Affine::IDENTITY, stroke: Default::default(), ..n.clone() };
            look.fills = glyphs[0].1.clone();
            let mut node = shape_at(doc.alloc_id(), n.name.clone(), &[all], &look);
            node.layout_child.absolute = true;
            let new = node.id;
            replace(doc, tx, text, node)?;
            Ok(new)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{Color, Rect, Stroke};

    fn square(e: &mut Editor) -> NodeId {
        let page = e.page();
        let mut n = Node::rectangle(NodeId(0), Rect::new(10., 10., 100., 100.));
        n.fills = vec![Paint::solid(Color::BLACK)];
        n.stroke = Stroke { paints: vec![Paint::solid(Color::BLACK)], weight: 10., ..Default::default() };
        e.insert(n, page, None).unwrap()
    }

    fn size(e: &Editor, id: NodeId) -> (f32, f32) {
        let s = e.node(id).unwrap().size;
        (s.x.round(), s.y.round())
    }

    #[test]
    fn an_offset_grows_and_shrinks() {
        let mut e = Editor::blank("t");
        let id = square(&mut e);
        let big = one_step(&mut e, |e| e.offset_path(id, 10.).unwrap());
        assert_eq!(size(&e, big), (120., 120.));
        let small = e.offset_path(big, -20.).unwrap();
        assert_eq!(size(&e, small), (80., 80.));
        refused(&mut e, |e| e.offset_path(small, -100.));
        refused(&mut e, |e| e.offset_path(small, f32::NAN));
    }

    #[test]
    fn corners_and_profiles() {
        let mut e = Editor::blank("t");
        let id = square(&mut e);
        one_step(&mut e, |e| e.set_point_corners(id, &[], 20.).unwrap());
        let NodeKind::Vector { network: Some(net), .. } = &e.node(id).unwrap().kind else { panic!() };
        assert!(net.vertices.iter().all(|v| v.corner_radius == 20.));
        refused(&mut e, |e| e.set_point_corners(id, &[99], 2.));
        let thin = one_step(&mut e, |e| e.width_profile(id, WidthProfile::TaperEnd).unwrap());
        assert!(e.node(thin).unwrap().stroke.paints.is_empty());
    }

    #[test]
    fn a_picture_is_traced_around_its_dark_parts() {
        let mut img = image::RgbaImage::from_pixel(40, 40, image::Rgba([255, 255, 255, 255]));
        for y in 10..30 {
            for x in 5..35 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = e.insert_image(png.into_inner(), "Box", page, Vec2::new(20., 20.)).unwrap();
        let traced = one_step(&mut e, |e| e.trace_image(id, 0.5).unwrap());
        assert_eq!(size(&e, traced), (30., 20.));
        refused(&mut e, |e| e.trace_image(traced, 0.5));
        refused(&mut e, |e| e.trace_image(id, 0.));
    }

    #[test]
    fn text_follows_a_line() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let t = text(&mut e, page, "Around we go");
        let mut n = Node::new(NodeId(0), NodeKind::Ellipse(Default::default()));
        n.size = Vec2::new(200., 200.);
        let ring = e.insert(n, page, None).unwrap();
        let made = one_step(&mut e, |e| e.text_on_path(t, ring, 0.).unwrap());
        assert!(matches!(e.node(made).unwrap().kind, NodeKind::Vector { .. }));
        refused(&mut e, |e| e.text_on_path(ring, ring, 0.));
    }
}
