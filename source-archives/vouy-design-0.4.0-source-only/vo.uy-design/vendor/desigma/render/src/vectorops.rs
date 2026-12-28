//! Vector operations on document geometry: outline stroke, flatten, and the
//! region arrangement behind the shape builder. Everything here is pure
//! geometry (no pixmaps) so it can be tested by measuring areas.

use crate::boolean::flatten;
use crate::geom::{node_shape, vector_paths};
use vds_doc as d;
use vds_doc::vector::{cubic_length, cubic_param_at_distance, cubic_point, cubic_sub, fit_polygons, flatten_path, path_curves, point_in_polygon, polygon_area, VectorNetwork};
use vds_doc::{Affine, Document, Node, NodeId, NodeKind, Vec2};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use tiny_skia as sk;
use tiny_skia::PathSegment;

pub type Pt = [f64; 2];
/// Polygons with holes: shape -> contour -> point.
pub type Shapes = Vec<Vec<Vec<Pt>>>;

// ---------------------------------------------------------------- conversion
/// A tiny-skia path as a document path.
pub fn sk_to_doc(path: &sk::Path, rule: d::FillRule) -> d::Path {
    let mut cmds = Vec::new();
    let v = |p: sk::Point| Vec2::new(p.x, p.y);
    for seg in path.segments() {
        cmds.push(match seg {
            PathSegment::MoveTo(p) => d::PathCmd::MoveTo(v(p)),
            PathSegment::LineTo(p) => d::PathCmd::LineTo(v(p)),
            PathSegment::QuadTo(c, p) => d::PathCmd::QuadTo(v(c), v(p)),
            PathSegment::CubicTo(c1, c2, p) => d::PathCmd::CubicTo(v(c1), v(c2), v(p)),
            PathSegment::Close => d::PathCmd::Close,
        });
    }
    d::Path { cmds, fill_rule: rule }
}

fn rule_of(r: sk::FillRule) -> d::FillRule {
    match r {
        sk::FillRule::Winding => d::FillRule::NonZero,
        sk::FillRule::EvenOdd => d::FillRule::EvenOdd,
    }
}

/// Geometry of a shape node in its own coordinate space as document paths
/// (rectangles, ellipses, polygons, stars, lines, vectors, boolean groups).
/// Text and containers have none.
pub fn node_paths(doc: &Document, n: &Node) -> Option<Vec<d::Path>> {
    if let NodeKind::Vector { paths, network: Some(net) } = &n.kind {
        let p = net.to_paths();
        return Some(if p.is_empty() { paths.clone() } else { p });
    }
    if matches!(n.kind, NodeKind::BooleanOp(_)) {
        // polygons from the boolean engine, fitted back to curves
        let shape = node_shape(doc, n, 0.05)?;
        let mut contours = Vec::new();
        for (p, _) in &shape.paths {
            contours.extend(flatten(p, 0.05));
        }
        let pts: Vec<Vec<Vec2>> = contours.iter().map(|c| c.iter().map(|p| Vec2::new(p[0] as f32, p[1] as f32)).collect()).collect();
        let fitted = fit_polygons(&pts, d::FillRule::EvenOdd, 0.1);
        return (!fitted.cmds.is_empty()).then(|| vec![fitted]);
    }
    let shape = node_shape(doc, n, 0.05)?;
    Some(shape.paths.iter().map(|(p, r)| sk_to_doc(p, rule_of(*r))).collect())
}

fn contours_of(paths: &[d::Path], tol: f32) -> Vec<Vec<Pt>> {
    let mut out = Vec::new();
    for (p, _) in vector_paths(paths).paths {
        out.extend(flatten(&p, tol));
    }
    out
}

/// Normalised polygon shapes (outer contours with holes) of document paths.
pub fn paths_to_shapes(paths: &[d::Path], tol: f32) -> Shapes {
    let mut acc: Option<Shapes> = None;
    for p in paths {
        let contours = contours_of(std::slice::from_ref(p), tol);
        if contours.is_empty() {
            continue;
        }
        let rule = match p.fill_rule {
            d::FillRule::NonZero => FillRule::NonZero,
            d::FillRule::EvenOdd => FillRule::EvenOdd,
        };
        let s = contours.simplify_shape(rule);
        acc = Some(match acc {
            None => s,
            Some(a) => a.overlay(&s, OverlayRule::Union, FillRule::NonZero),
        });
    }
    acc.unwrap_or_default()
}

pub fn transform_shapes(shapes: &mut Shapes, a: &Affine) {
    for sh in shapes.iter_mut() {
        for c in sh.iter_mut() {
            for p in c.iter_mut() {
                let (x, y) = (p[0] as f32, p[1] as f32);
                p[0] = (a.a * x + a.c * y + a.tx) as f64;
                p[1] = (a.b * x + a.d * y + a.ty) as f64;
            }
        }
    }
}

fn contour_area(c: &[Pt]) -> f64 {
    let mut a = 0.0;
    for i in 0..c.len() {
        let (p, q) = (c[i], c[(i + 1) % c.len()]);
        a += p[0] * q[1] - q[0] * p[1];
    }
    a * 0.5
}

/// Area of polygon shapes (holes subtract).
pub fn shapes_area(shapes: &Shapes) -> f64 {
    shapes.iter().map(|sh| sh.iter().enumerate().map(|(i, c)| if i == 0 { contour_area(c).abs() } else { -contour_area(c).abs() }).sum::<f64>()).sum()
}

/// Whether `p` is inside any of the shapes (holes excluded).
pub fn shapes_contain(shapes: &Shapes, p: Vec2) -> bool {
    shapes.iter().any(|sh| {
        let pts = |c: &Vec<Pt>| c.iter().map(|q| Vec2::new(q[0] as f32, q[1] as f32)).collect::<Vec<_>>();
        sh.iter().filter(|c| point_in_polygon(p, &pts(c))).count() % 2 == 1
    })
}

/// `a` together with `b`, or what is left of `a` without `b`.
pub fn join_or_cut(a: &Shapes, b: &Shapes, join: bool) -> Shapes {
    a.overlay(b, if join { OverlayRule::Union } else { OverlayRule::Difference }, FillRule::NonZero)
}

/// Document paths (curve-fitted) of polygon shapes.
pub fn shapes_to_paths(shapes: &Shapes, fit_tol: f32) -> Vec<d::Path> {
    let mut paths = Vec::new();
    for sh in shapes {
        let contours: Vec<Vec<Vec2>> = sh.iter().map(|c| c.iter().map(|p| Vec2::new(p[0] as f32, p[1] as f32)).collect()).collect();
        let p = fit_polygons(&contours, d::FillRule::EvenOdd, fit_tol);
        if !p.cmds.is_empty() {
            paths.push(p);
        }
    }
    paths
}

/// Area filled by document paths, by flattening and combining them (non-zero /
/// even-odd as each path says).
pub fn paths_area(paths: &[d::Path], tol: f32) -> f64 {
    shapes_area(&paths_to_shapes(paths, tol))
}

// ---------------------------------------------------------------- outline stroke
fn sk_stroke(s: &d::Stroke, width: f32, cap: d::StrokeCap) -> sk::Stroke {
    let mut st = sk::Stroke {
        width,
        miter_limit: s.miter_limit.max(1.0),
        line_cap: match cap {
            d::StrokeCap::None => sk::LineCap::Butt,
            d::StrokeCap::Round => sk::LineCap::Round,
            d::StrokeCap::Square => sk::LineCap::Square,
        },
        line_join: match s.join {
            d::StrokeJoin::Miter => sk::LineJoin::Miter,
            d::StrokeJoin::Bevel => sk::LineJoin::Bevel,
            d::StrokeJoin::Round => sk::LineJoin::Round,
        },
        dash: None,
    };
    if !s.dashes.is_empty() && s.dashes.iter().all(|x| *x >= 0.0) && s.dashes.iter().sum::<f32>() > 0.0 {
        let mut v = s.dashes.clone();
        if v.len() % 2 == 1 {
            v.extend_from_within(..);
        }
        st.dash = sk::StrokeDash::new(v, 0.0);
    }
    st
}

/// Expands one tiny-skia path by the stroke (dashes first).
fn expand(path: &sk::Path, st: &sk::Stroke) -> Option<sk::Path> {
    let p = match &st.dash {
        Some(dash) => path.dash(dash, 1.0)?,
        None => path.clone(),
    };
    p.stroke(st, 1.0)
}

/// Splits a document path into its sub-paths.
fn subpaths(p: &d::Path) -> Vec<(d::Path, bool)> {
    let mut out = vec![];
    let mut cur: Vec<d::PathCmd> = vec![];
    let mut closed = false;
    let flush = |cur: &mut Vec<d::PathCmd>, closed: &mut bool, out: &mut Vec<(d::Path, bool)>| {
        if cur.len() > 1 || (cur.len() == 1 && !matches!(cur[0], d::PathCmd::MoveTo(_))) {
            out.push((d::Path { cmds: std::mem::take(cur), fill_rule: p.fill_rule }, *closed));
        }
        cur.clear();
        *closed = false;
    };
    for c in &p.cmds {
        match c {
            d::PathCmd::MoveTo(_) => {
                flush(&mut cur, &mut closed, &mut out);
                cur.push(*c);
            }
            d::PathCmd::Close => {
                cur.push(*c);
                closed = true;
                flush(&mut cur, &mut closed, &mut out);
            }
            _ => cur.push(*c),
        }
    }
    flush(&mut cur, &mut closed, &mut out);
    out
}

fn circle_polygon(c: Vec2, r: f32) -> Vec<Pt> {
    let n = 48;
    (0..n)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            [(c.x + r * a.cos()) as f64, (c.y + r * a.sin()) as f64]
        })
        .collect()
}

/// Cap shapes (circle or square) at the ends of open sub-paths for caps that
/// differ from what the stroker would draw.
fn cap_polygons(sub: &d::Path, w: f32, start_cap: d::StrokeCap, end_cap: d::StrokeCap) -> Vec<Vec<Pt>> {
    let curves = path_curves(sub);
    let Some((cs, _)) = curves.first() else { return vec![] };
    let (first, last) = (cs.first().unwrap(), cs.last().unwrap());
    let dir = |from: Vec2, cands: [Vec2; 3]| -> Vec2 {
        for c in cands {
            let v = Vec2::new(c.x - from.x, c.y - from.y);
            let l = (v.x * v.x + v.y * v.y).sqrt();
            if l > 1e-4 {
                return Vec2::new(v.x / l, v.y / l);
            }
        }
        Vec2::new(1.0, 0.0)
    };
    let mut out = vec![];
    let mut cap_at = |p: Vec2, outward: Vec2, cap: d::StrokeCap| match cap {
        d::StrokeCap::None => {}
        d::StrokeCap::Round => out.push(circle_polygon(p, w / 2.0)),
        d::StrokeCap::Square => {
            let n = Vec2::new(-outward.y, outward.x);
            let h = w / 2.0;
            let pt = |a: f32, b: f32| [(p.x + n.x * a + outward.x * b) as f64, (p.y + n.y * a + outward.y * b) as f64];
            out.push(vec![pt(-h, 0.0), pt(h, 0.0), pt(h, h), pt(-h, h)]);
        }
    };
    let s_out = dir(first[0], [first[1], first[2], first[3]]);
    let e_out = dir(last[3], [last[2], last[1], last[0]]);
    cap_at(first[0], Vec2::new(-s_out.x, -s_out.y), start_cap);
    cap_at(last[3], e_out, end_cap);
    out
}

/// Cap shapes to draw over a butt-capped stroke of a vector whose vertices
/// carry their own stroke caps; `None` when no vertex overrides the cap.
pub fn vertex_caps(n: &Node) -> Option<Vec<d::Path>> {
    let NodeKind::Vector { network: Some(net), .. } = &n.kind else { return None };
    if !net.is_valid() || !net.vertices.iter().any(|v| v.cap.is_some()) || n.stroke.weight <= 0.0 {
        return None;
    }
    let ends = net.open_chain_ends();
    let mut out = vec![];
    let mut idx = 0;
    for p in net.to_paths() {
        for (sub, closed) in subpaths(&p) {
            if closed {
                continue;
            }
            if let Some((a, b)) = ends.get(idx) {
                let cap = |v: usize, mark: d::StrokeEnd| match mark {
                    d::StrokeEnd::None => net.vertices[v].cap.unwrap_or(n.stroke.cap),
                    _ => d::StrokeCap::None,
                };
                let (sc, ec) = (cap(*a, n.stroke.start), cap(*b, n.stroke.end));
                for poly in cap_polygons(&sub, n.stroke.weight, sc, ec) {
                    let pts: Vec<Vec2> = poly.iter().map(|q| Vec2::new(q[0] as f32, q[1] as f32)).collect();
                    let mut cmds = vec![d::PathCmd::MoveTo(pts[0])];
                    cmds.extend(pts[1..].iter().map(|q| d::PathCmd::LineTo(*q)));
                    cmds.push(d::PathCmd::Close);
                    out.push(d::Path { cmds, fill_rule: d::FillRule::NonZero });
                }
            }
            idx += 1;
        }
    }
    Some(out)
}

/// The lines and end marks of a node whose stroke has marks at its ends.
#[derive(Clone, Debug, Default)]
pub struct MarkedLines {
    /// What to stroke in place of the node's own paths: open ends are shortened
    /// so that no line shows beyond the tip of its mark.
    pub lines: Vec<d::Path>,
    /// What to fill with the stroke paints (non-zero rule).
    pub marks: Vec<d::Path>,
}

fn s_has_marks(s: &d::Stroke) -> bool {
    s.start != d::StrokeEnd::None || s.end != d::StrokeEnd::None
}

/// Whether `n` is of a kind that can have open ends and asks for marks there.
pub fn has_end_marks(n: &Node) -> bool {
    let s = &n.stroke;
    // far larger marks overflow the rasterizer
    s_has_marks(s) && s.weight > 0.0 && s.weight <= 1e6 && matches!(n.kind, NodeKind::Line | NodeKind::Vector { .. })
}

/// How far a mark reaches from the end of a line with this weight, in any direction.
pub fn mark_reach(end: d::StrokeEnd, weight: f32) -> f32 {
    weight
        * match end {
            d::StrokeEnd::None => 0.0,
            d::StrokeEnd::Arrow => 5.0,
            d::StrokeEnd::Triangle => 4.5,
            d::StrokeEnd::Circle => 2.0,
            d::StrokeEnd::Diamond => 2.5,
        }
}

/// The marks and shortened lines for `paths` of `n`, or `None` without marks.
pub fn marked_lines(n: &Node, paths: &[d::Path]) -> Option<MarkedLines> {
    has_end_marks(n).then(|| mark_paths(paths, &n.stroke))
}

/// [`marked_lines`] for paths and a stroke.
pub fn mark_paths(paths: &[d::Path], s: &d::Stroke) -> MarkedLines {
    let w = s.weight;
    let mut out = MarkedLines::default();
    for p in paths {
        let mut cmds = vec![];
        for (sub, closed) in subpaths(p) {
            let Some((curves, _)) = path_curves(&sub).into_iter().next().filter(|_| !closed) else {
                cmds.extend(sub.cmds);
                continue;
            };
            let lengths: Vec<f32> = curves.iter().map(cubic_length).collect();
            let total: f32 = lengths.iter().sum();
            if !total.is_finite() || total < 1e-3 {
                cmds.extend(sub.cmds);
                continue;
            }
            // the direction comes from a little way along the line, so that a tiny
            // hook at the end does not turn the mark
            let probe = (w * 2.0).min(total / 2.0);
            let cut = |end: d::StrokeEnd| -> f32 {
                let d = match end {
                    d::StrokeEnd::Arrow => w,
                    d::StrokeEnd::Triangle => w * 2.0,
                    _ => 0.0,
                };
                d.min(total * 0.45)
            };
            let first = curves[0][0];
            let last = curves[curves.len() - 1][3];
            let along = |d: f32| point_along(&curves, &lengths, d);
            for (end, tip, from) in [(s.start, first, along(probe)), (s.end, last, along(total - probe))] {
                if let Some(m) = mark(end, tip, from, w) {
                    out.marks.push(m);
                }
            }
            cmds.extend(trimmed(&curves, &lengths, cut(s.start), total - cut(s.end)));
        }
        out.lines.push(d::Path { cmds, fill_rule: p.fill_rule });
    }
    out
}

/// The stroke of `paths` with its marks as one shape, so that a see-through
/// paint has the same strength everywhere.
pub fn marked_outline(paths: &[d::Path], s: &d::Stroke, caps: Option<&[d::Path]>) -> Vec<d::Path> {
    let m = mark_paths(paths, s);
    let tol = (s.weight as f64 * 0.02).clamp(0.002, 0.05) as f32;
    let st = sk_stroke(s, s.weight, if caps.is_none() { s.cap } else { d::StrokeCap::None });
    let mut parts: Shapes = vec![];
    let mut add = |more: Shapes| {
        parts = if parts.is_empty() { more } else { std::mem::take(&mut parts).overlay(&more, OverlayRule::Union, FillRule::NonZero) };
    };
    for (line, _) in vector_paths(&m.lines).paths {
        if let Some(o) = expand(&line, &st) {
            add(flatten(&o, tol).simplify_shape(FillRule::NonZero));
        }
    }
    for (mark, _) in vector_paths(&m.marks).paths.into_iter().chain(vector_paths(caps.unwrap_or_default()).paths) {
        add(flatten(&mark, tol).simplify_shape(FillRule::NonZero));
    }
    shapes_to_paths(&parts, tol * 1.6)
}

fn point_along(curves: &[d::vector::Cubic], lengths: &[f32], mut at: f32) -> Vec2 {
    for (c, l) in curves.iter().zip(lengths) {
        if at <= *l {
            return cubic_point(c, cubic_param_at_distance(c, at.max(0.0)));
        }
        at -= l;
    }
    curves[curves.len() - 1][3]
}

/// The part of a run of curves between two distances from its start.
fn trimmed(curves: &[d::vector::Cubic], lengths: &[f32], from: f32, to: f32) -> Vec<d::PathCmd> {
    let mut out = vec![];
    let mut start = 0.0;
    for (c, l) in curves.iter().zip(lengths) {
        let end = start + l;
        if end > from && start < to {
            let t0 = if from > start { cubic_param_at_distance(c, from - start) } else { 0.0 };
            let t1 = if to < end { cubic_param_at_distance(c, to - start) } else { 1.0 };
            let part = if t0 > 0.0 || t1 < 1.0 { cubic_sub(c, t0, t1) } else { *c };
            if out.is_empty() {
                out.push(d::PathCmd::MoveTo(part[0]));
            }
            let flat = c[0] == c[1] && c[2] == c[3];
            out.push(if flat { d::PathCmd::LineTo(part[3]) } else { d::PathCmd::CubicTo(part[1], part[2], part[3]) });
        }
        start = end;
    }
    out
}

/// A mark with its tip or centre at `tip`, on a line that comes from `from`.
fn mark(end: d::StrokeEnd, tip: Vec2, from: Vec2, w: f32) -> Option<d::Path> {
    let (dx, dy) = (tip.x - from.x, tip.y - from.y);
    let l = (dx * dx + dy * dy).sqrt();
    let u = if l > 1e-6 { Vec2::new(dx / l, dy / l) } else { Vec2::new(1.0, 0.0) };
    // x along the line towards the tip, y to its side, in line widths
    let at = |x: f32, y: f32| Vec2::new(tip.x + (u.x * x - u.y * y) * w, tip.y + (u.y * x + u.x * y) * w);
    let points: Vec<Vec2> = match end {
        d::StrokeEnd::None => return None,
        d::StrokeEnd::Arrow => {
            let (arm, s) = (3.0, std::f32::consts::SQRT_2);
            let h = s / 2.0;
            vec![at(0.0, 0.0), at(-arm, arm), at(-arm - h, arm - h), at(-s, 0.0), at(-arm - h, h - arm), at(-arm, -arm)]
        }
        d::StrokeEnd::Triangle => vec![at(0.0, 0.0), at(-3.6, 2.0), at(-3.6, -2.0)],
        d::StrokeEnd::Diamond => vec![at(2.4, 0.0), at(0.0, 2.4), at(-2.4, 0.0), at(0.0, -2.4)],
        d::StrokeEnd::Circle => {
            let (r, k) = (2.0, 2.0 * 0.552_284_8);
            let c = d::PathCmd::CubicTo;
            let cmds = vec![
                d::PathCmd::MoveTo(at(r, 0.0)),
                c(at(r, k), at(k, r), at(0.0, r)),
                c(at(-k, r), at(-r, k), at(-r, 0.0)),
                c(at(-r, -k), at(-k, -r), at(0.0, -r)),
                c(at(k, -r), at(r, -k), at(r, 0.0)),
                d::PathCmd::Close,
            ];
            return Some(d::Path { cmds, fill_rule: d::FillRule::NonZero });
        }
    };
    let mut cmds = vec![d::PathCmd::MoveTo(points[0])];
    cmds.extend(points[1..].iter().map(|p| d::PathCmd::LineTo(*p)));
    cmds.push(d::PathCmd::Close);
    Some(d::Path { cmds, fill_rule: d::FillRule::NonZero })
}

/// The outline of a box with smoothed corners, or of a polygon or star with
/// rounded ones, as it is drawn. `None` for every other layer.
pub fn rounded_outline(n: &Node) -> Option<d::Path> {
    let (w, h) = (n.size.x, n.size.y);
    let path = match &n.kind {
        NodeKind::Polygon { .. } | NodeKind::Star { .. } if n.corner_radii[0] > 0.0 => crate::geom::rounded_poly(n)?,
        NodeKind::Frame(_) | NodeKind::Component(_) | NodeKind::ComponentSet(_) | NodeKind::Instance { .. } | NodeKind::Rectangle
            if n.corner_smoothing > 0.0 && n.corner_radii.iter().any(|r| *r > 0.0) =>
        {
            crate::geom::smooth_rounded_rect(w, h, n.corner_radii, n.corner_smoothing)?
        }
        _ => return None,
    };
    Some(sk_to_doc(&path, d::FillRule::NonZero))
}

/// Converts the stroke of `paths` into filled geometry: weight, alignment,
/// caps, joins, miter limit and dashes are honoured. `network` supplies
/// per-vertex stroke caps (`paths` must then be `network.to_paths()`). The
/// result is filled with the non-zero (or, after clipping, even-odd) rule.
///
/// Centered strokes without per-vertex caps keep their curves exactly (the
/// stroker's own offset curves); inside/outside alignment and mixed caps go
/// through polygon clipping and are re-fitted to curves.
pub fn outline_stroke(paths: &[d::Path], stroke: &d::Stroke, network: Option<&VectorNetwork>) -> Vec<d::Path> {
    let w = stroke.weight;
    if w <= 0.0 || paths.is_empty() {
        return vec![];
    }
    if s_has_marks(stroke) && paths.iter().flat_map(subpaths).any(|(_, closed)| !closed) {
        return marked_outline(paths, stroke, None);
    }
    let per_vertex_caps = network.is_some_and(|n| n.vertices.iter().any(|v| v.cap.is_some()));
    let chain_caps: Vec<(d::StrokeCap, d::StrokeCap)> = match network {
        Some(n) if per_vertex_caps => {
            n.open_chain_ends().iter().map(|(a, b)| (n.vertices[*a].cap.unwrap_or(stroke.cap), n.vertices[*b].cap.unwrap_or(stroke.cap))).collect()
        }
        _ => vec![],
    };
    let base_cap = if per_vertex_caps { d::StrokeCap::None } else { stroke.cap };
    let aligned = stroke.align != d::StrokeAlign::Center;
    let st_center = sk_stroke(stroke, w, base_cap);
    let st_double = sk_stroke(stroke, w * 2.0, base_cap);

    let mut out: Vec<d::Path> = vec![];
    let mut open_index = 0;
    for p in paths {
        let mut closed_subs: Vec<d::Path> = vec![];
        for (sub, closed) in subpaths(p) {
            let Some(skp) = vector_paths(std::slice::from_ref(&sub)).paths.into_iter().next().map(|x| x.0) else { continue };
            if closed {
                if aligned {
                    closed_subs.push(sub);
                } else if let Some(o) = expand(&skp, &st_center) {
                    out.push(sk_to_doc(&o, d::FillRule::NonZero));
                }
                continue;
            }
            let caps = if per_vertex_caps { chain_caps.get(open_index).copied() } else { None };
            open_index += 1;
            let Some(o) = expand(&skp, &st_center) else { continue };
            match caps {
                Some((sc, ec)) => {
                    let mut shapes: Shapes = flatten(&o, 0.05).simplify_shape(FillRule::NonZero);
                    let extra: Vec<Vec<Pt>> = cap_polygons(&sub, w, sc, ec);
                    if !extra.is_empty() {
                        shapes = shapes.overlay(&extra.simplify_shape(FillRule::NonZero), OverlayRule::Union, FillRule::NonZero);
                    }
                    out.extend(shapes_to_paths(&shapes, 0.08));
                }
                None => out.push(sk_to_doc(&o, d::FillRule::NonZero)),
            }
        }
        if !closed_subs.is_empty() {
            let fill = paths_to_shapes(&[d::Path { cmds: closed_subs.iter().flat_map(|c| c.cmds.clone()).collect(), fill_rule: p.fill_rule }], 0.05);
            let mut ring: Shapes = vec![];
            for c in &closed_subs {
                let Some(skp) = vector_paths(std::slice::from_ref(c)).paths.into_iter().next().map(|x| x.0) else { continue };
                let Some(o) = expand(&skp, &st_double) else { continue };
                let polys = flatten(&o, 0.05).simplify_shape(FillRule::NonZero);
                ring = if ring.is_empty() { polys } else { ring.overlay(&polys, OverlayRule::Union, FillRule::NonZero) };
            }
            let rule = if stroke.align == d::StrokeAlign::Inside { OverlayRule::Intersect } else { OverlayRule::Difference };
            let clipped = ring.overlay(&fill, rule, FillRule::NonZero);
            out.extend(shapes_to_paths(&clipped, 0.08));
        }
    }
    out
}

// ---------------------------------------------------------------- flatten
/// Result of flattening: geometry in the target space.
#[derive(Clone, Debug)]
pub struct Flattened {
    pub paths: Vec<d::Path>,
    /// Index (within the input ids) of the topmost node that contributed; its style is kept.
    pub style_from: usize,
}

fn collect_geometry(doc: &Document, id: NodeId, to_target: &Affine, out: &mut Vec<d::Path>) {
    let Some(n) = doc.get(id) else { return };
    if !n.visible {
        return;
    }
    let here = *to_target * n.transform;
    match &n.kind {
        NodeKind::Group => {
            for c in &n.children {
                collect_geometry(doc, *c, &here, out);
            }
        }
        NodeKind::Text(_) | NodeKind::Page { .. } | NodeKind::Unknown { .. } => {}
        k if k.is_container() && !matches!(k, NodeKind::BooleanOp(_)) => {
            // frames flatten their children, not their own box
            for c in &n.children {
                collect_geometry(doc, *c, &here, out);
            }
        }
        _ => {
            if let Some(paths) = node_paths(doc, n) {
                out.extend(paths.into_iter().map(|p| transform_path(&p, &here)));
            }
        }
    }
}

pub fn transform_path(p: &d::Path, a: &Affine) -> d::Path {
    let t = |v: Vec2| a.apply(v);
    d::Path {
        cmds: p
            .cmds
            .iter()
            .map(|c| match *c {
                d::PathCmd::MoveTo(v) => d::PathCmd::MoveTo(t(v)),
                d::PathCmd::LineTo(v) => d::PathCmd::LineTo(t(v)),
                d::PathCmd::QuadTo(c1, v) => d::PathCmd::QuadTo(t(c1), t(v)),
                d::PathCmd::CubicTo(c1, c2, v) => d::PathCmd::CubicTo(t(c1), t(c2), t(v)),
                d::PathCmd::Close => d::PathCmd::Close,
            })
            .collect(),
        fill_rule: p.fill_rule,
    }
}

/// Merges the geometry of `ids` into one list of paths in the space given by
/// `target_world` (the world transform of the parent the result will live in).
/// Boolean groups contribute their computed result. Returns `None` when
/// nothing has geometry.
pub fn flatten_nodes(doc: &Document, ids: &[NodeId], target_world: &Affine) -> Option<Flattened> {
    let inv = target_world.invert()?;
    let mut paths = vec![];
    let mut style_from = 0;
    for (i, id) in ids.iter().enumerate() {
        let Some(n) = doc.get(id.to_owned()) else { continue };
        let parent_world = n.parent.map(|p| doc.world_transform(p)).unwrap_or(Affine::IDENTITY);
        let before = paths.len();
        collect_geometry_rooted(doc, *id, &(inv * parent_world), &mut paths);
        if paths.len() > before {
            style_from = i;
        }
    }
    (!paths.is_empty()).then_some(Flattened { paths, style_from })
}

fn collect_geometry_rooted(doc: &Document, id: NodeId, to_target: &Affine, out: &mut Vec<d::Path>) {
    collect_geometry(doc, id, to_target, out);
}

// ---------------------------------------------------------------- shape builder
/// One region of the arrangement of overlapping shapes.
#[derive(Clone, Debug)]
pub struct Cell {
    /// The region as polygon shapes (a single polygon with its holes).
    pub shape: Shapes,
    /// Indices of the input shapes that cover this region.
    pub members: Vec<usize>,
    pub area: f64,
}

/// Splits overlapping shapes into the regions their outlines cut out: for two
/// overlapping circles, two crescents and the lens.
pub fn arrange(shapes: &[Shapes]) -> Vec<Cell> {
    let mut cells: Vec<(Shapes, Vec<usize>)> = vec![];
    for (i, s) in shapes.iter().enumerate() {
        if s.is_empty() {
            continue;
        }
        let mut next: Vec<(Shapes, Vec<usize>)> = vec![];
        let mut rest: Shapes = s.clone();
        for (g, mem) in &cells {
            let inter = g.overlay(s, OverlayRule::Intersect, FillRule::NonZero);
            let diff = g.overlay(s, OverlayRule::Difference, FillRule::NonZero);
            if shapes_area(&inter) > 1e-3 {
                let mut m = mem.clone();
                m.push(i);
                next.push((inter, m));
            }
            if shapes_area(&diff) > 1e-3 {
                next.push((diff, mem.clone()));
            }
            if !rest.is_empty() {
                rest = rest.overlay(g, OverlayRule::Difference, FillRule::NonZero);
            }
        }
        if shapes_area(&rest) > 1e-3 {
            next.push((rest, vec![i]));
        }
        cells = next;
    }
    let mut out = vec![];
    for (g, mem) in cells {
        for poly in g {
            let area = shapes_area(&vec![poly.clone()]);
            if area > 1e-3 {
                out.push(Cell { shape: vec![poly], members: mem.clone(), area });
            }
        }
    }
    out
}

/// What the shape builder does to the original shapes.
#[derive(Clone, Debug)]
pub struct BuilderResult {
    /// New shapes (merged groups of cells) with the index of the original whose style they take.
    pub pieces: Vec<(Shapes, usize)>,
    /// Per original: `None` when untouched, `Some(rest)` with what remains of it (maybe empty).
    pub remainders: Vec<Option<Shapes>>,
}

/// Resolves the builder state. `group[i]` is the merge group of cell `i`
/// (cells with the same group merge), `deleted[i]` removes the cell and
/// `touched[i]` marks cells the user acted on. Cells that are neither
/// merged nor deleted stay part of their original shapes.
pub fn resolve_builder(originals: &[Shapes], cells: &[Cell], group: &[Option<usize>], deleted: &[bool]) -> BuilderResult {
    let mut pieces: Vec<(Shapes, usize)> = vec![];
    let mut groups: Vec<usize> = group.iter().flatten().copied().collect();
    groups.sort_unstable();
    groups.dedup();
    let mut consumed: Vec<Shapes> = vec![vec![]; originals.len()];
    let consume = |consumed: &mut Vec<Shapes>, cell: &Cell| {
        for &m in &cell.members {
            consumed[m] = if consumed[m].is_empty() { cell.shape.clone() } else { consumed[m].overlay(&cell.shape, OverlayRule::Union, FillRule::NonZero) };
        }
    };
    let mut touched_orig = vec![false; originals.len()];
    for (i, c) in cells.iter().enumerate() {
        if deleted.get(i).copied().unwrap_or(false) || group.get(i).copied().flatten().is_some() {
            consume(&mut consumed, c);
            for &m in &c.members {
                touched_orig[m] = true;
            }
        }
    }
    for g in groups {
        let mut acc: Shapes = vec![];
        let mut style = 0;
        for (i, c) in cells.iter().enumerate() {
            if group[i] == Some(g) && !deleted[i] {
                acc = if acc.is_empty() { c.shape.clone() } else { acc.overlay(&c.shape, OverlayRule::Union, FillRule::NonZero) };
                style = style.max(c.members.iter().copied().max().unwrap_or(0));
            }
        }
        if !acc.is_empty() {
            pieces.push((acc, style));
        }
    }
    let remainders = originals
        .iter()
        .enumerate()
        .map(|(i, o)| {
            if !touched_orig[i] {
                None
            } else if consumed[i].is_empty() {
                Some(o.clone())
            } else {
                Some(o.overlay(&consumed[i], OverlayRule::Difference, FillRule::NonZero))
            }
        })
        .collect();
    BuilderResult { pieces, remainders }
}

/// Signed area of a flattened document path set; handy for tests.
pub fn flattened_area(paths: &[d::Path]) -> f32 {
    paths.iter().flat_map(|p| flatten_path(p, 0.01)).filter(|(_, c)| *c).map(|(pts, _)| polygon_area(&pts)).sum()
}
