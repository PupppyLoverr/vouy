//! Where a mask lies on the picture of its clip, and its outline. Places are parts of the layer, 0 to 1 each way.

use vv_core::model::{Clip, Mask, MaskShape};
use vv_core::registry::MASK;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lie {
    pub center: [f64; 2],
    pub size: [f64; 2],
    pub turn: f64,
    pub round: f64,
    /// Width of the layer divided by its height.
    pub aspect: f64,
}

impl Lie {
    /// The place of a mask at a frame of its clip.
    pub fn of(m: &Mask, at: f64, fps: f64, aspect: f64) -> Self {
        let get = |key: &str| MASK.value(&m.params, key, at, fps);
        Self { center: get("center").point(), size: get("size").point(), turn: get("rotation").num(), round: get("roundness").num(), aspect }
    }

    /// From the mask's own space, where the centre is 0 and the edges are half of `size`, to the layer.
    pub fn out(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.turn.to_radians().sin_cos();
        let (x, y) = (p[0] * self.aspect, p[1]);
        [self.center[0] + (x * c - y * s) / self.aspect, self.center[1] + x * s + y * c]
    }

    pub fn back(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.turn.to_radians().sin_cos();
        let (x, y) = ((p[0] - self.center[0]) * self.aspect, p[1] - self.center[1]);
        [(x * c + y * s) / self.aspect, -x * s + y * c]
    }

    /// A path is drawn on the layer itself. Centre and size move and stretch it from there.
    pub fn path_out(&self, p: [f64; 2]) -> [f64; 2] {
        self.out([(p[0] - 0.5) * self.size[0] * 2., (p[1] - 0.5) * self.size[1] * 2.])
    }

    pub fn path_back(&self, p: [f64; 2]) -> [f64; 2] {
        let q = self.back(p);
        [q[0] / (self.size[0] * 2.).max(1e-6) + 0.5, q[1] / (self.size[1] * 2.).max(1e-6) + 0.5]
    }
}

pub fn bezier(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2], t: f64) -> [f64; 2] {
    let u = 1. - t;
    let f = |i: usize| u * u * u * a[i] + 3. * u * u * t * b[i] + 3. * u * t * t * c[i] + t * t * t * d[i];
    [f(0), f(1)]
}

/// The outline as points on the layer. Nothing for a mask without a shape of its own.
pub fn outline(shape: &MaskShape, l: &Lie) -> Vec<[f64; 2]> {
    let (w, h) = (l.size[0] / 2., l.size[1] / 2.);
    match shape {
        MaskShape::Rectangle if l.round <= 0. => [[-w, -h], [w, -h], [w, h], [-w, h]].map(|p| l.out(p)).to_vec(),
        MaskShape::Rectangle => {
            let r = (l.round / 100.) * (w * l.aspect).min(h);
            let (rx, ry) = (r / l.aspect, r);
            [(w - rx, -h + ry, -90.), (w - rx, h - ry, 0.), (-w + rx, h - ry, 90.), (-w + rx, -h + ry, 180.)]
                .into_iter()
                .flat_map(|(x, y, from)| (0..=8).map(move |i| (x, y, f64::to_radians(from + i as f64 * 11.25))))
                .map(|(x, y, a)| l.out([x + a.cos() * rx, y + a.sin() * ry]))
                .collect()
        }
        MaskShape::Ellipse => (0..64).map(|i| (i as f64 / 64. * std::f64::consts::TAU).sin_cos()).map(|(s, c)| l.out([c * w, s * h])).collect(),
        MaskShape::Path { points, closed } => path(points, *closed).into_iter().map(|p| l.path_out(p)).collect(),
        MaskShape::Matte { .. } | MaskShape::Subject => vec![],
    }
}

/// The points along a path, curves included.
pub fn path(points: &[[f64; 6]], closed: bool) -> Vec<[f64; 2]> {
    let n = points.len();
    let mut out: Vec<[f64; 2]> = points.first().map(|p| [p[0], p[1]]).into_iter().collect();
    for i in 0..if closed { n } else { n.saturating_sub(1) } {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let q = [b[0], b[1]];
        if is_straight(a, b) {
            out.push(q);
        } else {
            out.extend((1..=14).map(|k| on_part(a, b, k as f64 / 14.)));
        }
    }
    out
}

fn is_straight(a: [f64; 6], b: [f64; 6]) -> bool {
    a[4] == 0. && a[5] == 0. && b[2] == 0. && b[3] == 0.
}

fn on_part(a: [f64; 6], b: [f64; 6], t: f64) -> [f64; 2] {
    bezier([a[0], a[1]], [a[0] + a[4], a[1] + a[5]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1]], t)
}

/// Adds a point to a closed path where it comes nearest to `p`, without changing its shape. Nothing when it stays
/// further away than `reach`.
pub fn with_point(points: &[[f64; 6]], p: [f64; 2], reach: f64) -> Option<Vec<[f64; 6]>> {
    let n = points.len();
    let mut best: Option<(f64, usize, f64)> = None;
    for i in 0..n {
        for k in 1..40 {
            let t = k as f64 / 40.;
            let q = on_part(points[i], points[(i + 1) % n], t);
            let far = (q[0] - p[0]).hypot(q[1] - p[1]);
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, i, t));
            }
        }
    }
    let (_, i, t) = best.filter(|b| b.0 <= reach)?;
    let (a, b) = (points[i], points[(i + 1) % n]);
    let mut out = points.to_vec();
    if is_straight(a, b) {
        let q = on_part(a, b, t);
        out.insert(i + 1, [q[0], q[1], 0., 0., 0., 0.]);
        return Some(out);
    }
    // A curve in two halves is the same curve.
    let mix = |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let (p0, p1, p2, p3) = ([a[0], a[1]], [a[0] + a[4], a[1] + a[5]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1]]);
    let (q0, q1, q2) = (mix(p0, p1), mix(p1, p2), mix(p2, p3));
    let (r0, r1) = (mix(q0, q1), mix(q1, q2));
    let s = mix(r0, r1);
    (out[i][4], out[i][5]) = (q0[0] - p0[0], q0[1] - p0[1]);
    let next = (i + 1) % n;
    (out[next][2], out[next][3]) = (q2[0] - p3[0], q2[1] - p3[1]);
    out.insert(i + 1, [s[0], s[1], r0[0] - s[0], r0[1] - s[1], r1[0] - s[0], r1[1] - s[1]]);
    Some(out)
}

/// The points of a rectangle or an ellipse as a drawn shape that looks the same with the same centre and size.
pub fn as_path(shape: &MaskShape) -> Option<MaskShape> {
    let points = match shape {
        MaskShape::Rectangle => [[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]].map(|p| [p[0], p[1], 0., 0., 0., 0.]).to_vec(),
        MaskShape::Ellipse => {
            let k = 0.25 * 0.552_284_75;
            vec![[0.5, 0.25, -k, 0., k, 0.], [0.75, 0.5, 0., -k, 0., k], [0.5, 0.75, k, 0., -k, 0.], [0.25, 0.5, 0., k, 0., -k]]
        }
        _ => return None,
    };
    Some(MaskShape::Path { points, closed: true })
}

/// Whether a point is inside an outline.
pub fn inside(o: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut on = false;
    for i in 0..o.len() {
        let (a, b) = (o[i], o[(i + 1) % o.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            on = !on;
        }
    }
    on
}

/// The box around an outline: its middle and its size.
pub fn around(o: &[[f64; 2]]) -> Option<([f64; 2], [f64; 2])> {
    let span = |k: usize| o.iter().map(|p| p[k]).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    let ((x0, x1), (y0, y1)) = (span(0), span(1));
    (!o.is_empty()).then_some(([(x0 + x1) / 2., (y0 + y1) / 2.], [x1 - x0, y1 - y0]))
}

/// The frames of the clip over which a mask follows something: from its first keyframe of the place to its last.
pub fn tracked(m: &Mask, c: &Clip) -> Option<(i64, i64)> {
    let keys = &m.params.get("center")?.keys;
    let (a, b) = (keys.first()?.t.max(0), keys.last()?.t.min(c.duration - 1));
    (keys.len() > 1 && b > a).then_some((a, b))
}

pub fn has_place(s: &MaskShape) -> bool {
    matches!(s, MaskShape::Rectangle | MaskShape::Ellipse | MaskShape::Path { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lie() -> Lie {
        Lie { center: [0.6, 0.4], size: [0.4, 0.3], turn: 30., round: 0., aspect: 16. / 9. }
    }

    #[test]
    fn places_go_there_and_back() {
        let l = lie();
        for p in [[0.2, 0.1], [0.6, 0.4], [0.9, 0.95]] {
            let (a, b) = (l.out(l.back(p)), l.path_out(l.path_back(p)));
            assert!((a[0] - p[0]).abs() < 1e-9 && (a[1] - p[1]).abs() < 1e-9);
            assert!((b[0] - p[0]).abs() < 1e-9 && (b[1] - p[1]).abs() < 1e-9);
        }
        let still = Lie { center: [0.5, 0.5], size: [0.5, 0.5], turn: 0., ..l };
        assert_eq!(still.path_out([0.2, 0.9]), [0.2, 0.9], "a fresh path stays where it was drawn");
    }

    #[test]
    fn outlines_know_what_is_inside() {
        let l = lie();
        let square = outline(&MaskShape::Rectangle, &l);
        assert!(inside(&square, l.center) && !inside(&square, [0.05, 0.05]));
        let near_corner = l.out([0.19, 0.14]);
        assert!(inside(&square, near_corner));
        assert!(!inside(&outline(&MaskShape::Ellipse, &l), near_corner));
        assert!(!inside(&outline(&MaskShape::Rectangle, &Lie { round: 100., ..l }), l.out([0.199, 0.149])));
        assert!(outline(&MaskShape::Subject, &l).is_empty());
    }

    #[test]
    fn a_path_bends_only_with_handles() {
        let straight = [[0., 0., 0., 0., 0., 0.], [1., 0., 0., 0., 0., 0.], [1., 1., 0., 0., 0., 0.]];
        assert_eq!(path(&straight, false).len(), 3);
        assert_eq!(path(&straight, true).len(), 4);
        let mut bent = straight;
        bent[0][5] = 0.5;
        assert!(path(&bent, false).len() > 10);
    }

    #[test]
    fn a_new_point_leaves_the_shape_as_it_was() {
        let Some(MaskShape::Path { points, .. }) = as_path(&MaskShape::Ellipse) else { panic!() };
        let l = lie();
        let near = |a: &[[f64; 2]], p: [f64; 2]| a.iter().map(|q| (q[0] - p[0]).hypot(q[1] - p[1])).fold(f64::MAX, f64::min);
        let round = outline(&MaskShape::Ellipse, &l);
        let drawn = outline(&MaskShape::Path { points: points.clone(), closed: true }, &l);
        assert!(drawn.iter().all(|p| near(&round, *p) < 0.02), "an ellipse as a drawn shape is the same ellipse");
        let more = with_point(&points, [0.68, 0.32], 0.05).unwrap();
        assert_eq!(more.len(), 5);
        let (a, b) = (path(&points, true), path(&more, true));
        assert!(b.iter().all(|p| near(&a, *p) < 0.015));
        assert!(with_point(&points, [0.5, 0.5], 0.05).is_none(), "far from the line there is no new point");
    }
}
