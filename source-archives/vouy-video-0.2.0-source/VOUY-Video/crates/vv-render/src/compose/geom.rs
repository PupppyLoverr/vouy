//! Where a layer lands: clip transforms, motion paths, parents and the camera.

use vv_core::registry::{CAMERA, TRANSFORM};
use vv_core::{Clip, Content, Ease, Key, ParamMap, Sequence};

/// Field of view and distance at which a flat layer fills the frame exactly.
const HOME_FOV: f64 = 50.0;
const HOME_DISTANCE: f64 = 1000.0;
/// Nearest visible depth, where 1 is the distance that shows a layer at its own size.
pub const NEAR: f64 = 0.02;

/// A plane to plane map, row by row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map(pub [[f64; 3]; 3]);

impl Map {
    pub const IDENTITY: Map = Map([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    /// Scales, then moves.
    pub fn place(sx: f64, sy: f64, tx: f64, ty: f64) -> Map {
        Map([[sx, 0.0, tx], [0.0, sy, ty], [0.0, 0.0, 1.0]])
    }

    /// `self` after `o`.
    pub fn after(&self, o: &Map) -> Map {
        Map(std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| self.0[r][k] * o.0[k][c]).sum())))
    }

    /// Unprojected result: divide the first two by the third.
    #[inline]
    pub fn raw(&self, x: f64, y: f64) -> [f64; 3] {
        let m = &self.0;
        [m[0][0] * x + m[0][1] * y + m[0][2], m[1][0] * x + m[1][1] * y + m[1][2], m[2][0] * x + m[2][1] * y + m[2][2]]
    }

    /// None for points behind the camera.
    pub fn apply(&self, x: f64, y: f64) -> Option<[f64; 2]> {
        let p = self.raw(x, y);
        (p[2] > NEAR * 0.5).then(|| [p[0] / p[2], p[1] / p[2]])
    }

    pub fn invert(&self) -> Option<Map> {
        let m = &self.0;
        let c = |a: usize, b: usize, c: usize, d: usize| m[a][b] * m[c][d] - m[a][d] * m[c][b];
        let adj =
            [[c(1, 1, 2, 2), -c(0, 1, 2, 2), c(0, 1, 1, 2)], [-c(1, 0, 2, 2), c(0, 0, 2, 2), -c(0, 0, 1, 2)], [c(1, 0, 2, 1), -c(0, 0, 2, 1), c(0, 0, 1, 1)]];
        let det = m[0][0] * adj[0][0] + m[0][1] * adj[1][0] + m[0][2] * adj[2][0];
        (det.is_finite() && det.abs() > 1e-14).then(|| Map(adj.map(|r| r.map(|v| v / det))))
    }

    /// Whether perspective moves nothing visibly inside a box of this half size.
    pub fn is_flat(&self, reach: f64) -> bool {
        let m = &self.0;
        (m[2][0].abs() + m[2][1].abs()) * reach < 1e-7 * m[2][2].abs() && m[2][2] > 0.0
    }

    /// The same map with the last row 0, 0, 1. Only for flat maps.
    pub fn flat(&self) -> Map {
        let k = 1.0 / self.0[2][2];
        let m = &self.0;
        Map([m[0].map(|v| v * k), m[1].map(|v| v * k), [0.0, 0.0, 1.0]])
    }

    /// How far one unit along x and along y reaches at a point.
    pub fn stretch(&self, x: f64, y: f64) -> [f64; 2] {
        let p = self.raw(x, y);
        let w = p[2].max(NEAR);
        let (px, py) = (p[0] / w, p[1] / w);
        let m = &self.0;
        std::array::from_fn(|c| ((m[0][c] - px * m[2][c]) / w).hypot((m[1][c] - py * m[2][c]) / w))
    }
}

/// The part of a box in front of the camera, projected. Empty when nothing is.
pub fn project(map: &Map, r: [f64; 4]) -> Vec<[f64; 2]> {
    let pts = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]].map(|p| map.raw(p[0], p[1]));
    let mut out = Vec::with_capacity(6);
    for i in 0..4 {
        let (a, b) = (pts[i], pts[(i + 1) % 4]);
        if a[2] >= NEAR {
            out.push([a[0] / a[2], a[1] / a[2]]);
        }
        if (a[2] >= NEAR) != (b[2] >= NEAR) {
            let t = (NEAR - a[2]) / (b[2] - a[2]);
            out.push([(a[0] + (b[0] - a[0]) * t) / NEAR, (a[1] + (b[1] - a[1]) * t) / NEAR]);
        }
    }
    out
}

/// An affine 3D transform, row by row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid(pub [[f64; 4]; 3]);

impl Solid {
    /// `self` after `o`.
    pub fn after(&self, o: &Solid) -> Solid {
        let (a, b) = (&self.0, &o.0);
        Solid(std::array::from_fn(|r| std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c] + if c == 3 { a[r][3] } else { 0.0 })))
    }

    pub fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|r| self.0[r][0] * p[0] + self.0[r][1] * p[1] + self.0[r][2] * p[2] + self.0[r][3])
    }

    /// The layer plane seen from the front, without depth.
    pub fn front(&self) -> Map {
        let m = &self.0;
        Map([[m[0][0], m[0][1], m[0][3]], [m[1][0], m[1][1], m[1][3]], [0.0, 0.0, 1.0]])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Fit,
    Fill,
    Stretch,
    None,
}

/// The settings that shape the layer itself rather than place it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub fit: Fit,
    pub flip: [bool; 2],
    /// Left, top, right, bottom, 0 to 1 of the layer.
    pub crop: [f64; 4],
    pub radius: f64,
    /// 0 to 1.
    pub opacity: f32,
}

fn num(m: &ParamMap, key: &str, frame: f64, fps: f64) -> f64 {
    TRANSFORM.value(m, key, frame, fps).num()
}

pub fn shape(clip: &Clip, frame: f64, fps: f64) -> Shape {
    let m = &clip.transform;
    let crop = |k| (num(m, k, frame, fps) / 100.0).clamp(0.0, 1.0);
    Shape {
        fit: match TRANSFORM.value(m, "fit", frame, fps).text().as_str() {
            "fill" => Fit::Fill,
            "stretch" => Fit::Stretch,
            "none" => Fit::None,
            _ => Fit::Fit,
        },
        flip: [TRANSFORM.value(m, "flip_x", frame, fps).bool(), TRANSFORM.value(m, "flip_y", frame, fps).bool()],
        crop: [crop("crop_left"), crop("crop_top"), crop("crop_right"), crop("crop_bottom")],
        radius: num(m, "corner_radius", frame, fps).max(0.0),
        opacity: (num(m, "opacity", frame, fps) / 100.0).clamp(0.0, 1.0) as f32,
    }
}

const PLACING: [&str; 8] = ["position", "scale", "rotation", "anchor", "z", "rotation_x", "rotation_y", "skew"];

fn moves(m: &ParamMap) -> bool {
    PLACING.iter().any(|k| m.get(*k).is_some_and(|p| p.keys.len() > 1 || p.expr.is_some()))
}

/// World units per depth unit, so that the camera's default place shows the frame unchanged at any size.
fn depth_unit(width: f64) -> f64 {
    width / 2.0 / (HOME_FOV / 2.0).to_radians().tan() / HOME_DISTANCE
}

fn local(clip: &Clip, frame: f64, fps: f64, unit: f64) -> Solid {
    let m = &clip.transform;
    let curved = TRANSFORM.value(m, "spatial_curve", frame, fps).bool();
    let pos = position(m, frame, fps, curved);
    let scale = TRANSFORM.value(m, "scale", frame, fps).point().map(|v| v / 100.0);
    let anchor = TRANSFORM.value(m, "anchor", frame, fps).point();
    let mut turn = num(m, "rotation", frame, fps);
    if TRANSFORM.value(m, "auto_orient", frame, fps).bool() {
        turn += heading(m, frame, fps, curved);
    }
    let (s, c) = turn.to_radians().sin_cos();
    let k = num(m, "skew", frame, fps).clamp(-89.0, 89.0).to_radians().tan();
    // Turn, skew and scale in the plane of the layer, about the anchor.
    let (a, b, d, e) = (c * scale[0], (c * k - s) * scale[1], s * scale[0], (s * k + c) * scale[1]);
    let flat = Solid([[a, b, 0.0, -a * anchor[0] - b * anchor[1]], [d, e, 0.0, -d * anchor[0] - e * anchor[1]], [0.0, 0.0, 1.0, 0.0]]);
    if !clip.three_d {
        let mut flat = flat;
        flat.0[0][3] += pos[0];
        flat.0[1][3] += pos[1];
        return flat;
    }
    // Depth grows away from the viewer. A positive tilt leans the top back, a positive turn sends the right side back.
    let (sx, cx) = num(m, "rotation_x", frame, fps).to_radians().sin_cos();
    let (sy, cy) = num(m, "rotation_y", frame, fps).to_radians().sin_cos();
    let tilt = Solid([[1.0, 0.0, 0.0, 0.0], [0.0, cx, sx, 0.0], [0.0, -sx, cx, 0.0]]);
    let turned = Solid([[cy, 0.0, -sy, 0.0], [0.0, 1.0, 0.0, 0.0], [sy, 0.0, cy, 0.0]]);
    let mut out = tilt.after(&turned).after(&flat);
    out.0[0][3] += pos[0];
    out.0[1][3] += pos[1];
    out.0[2][3] += num(m, "z", frame, fps) * unit;
    out
}

/// Where a clip sits in the scene, with its parents.
#[derive(Clone, Copy, Debug)]
pub struct World {
    pub matrix: Solid,
    pub three_d: bool,
    /// Something in the chain has keyframes or an expression.
    pub moving: bool,
}

pub fn world(s: &Sequence, clip: &Clip, frame: f64) -> World {
    let fps = s.settings.rate.fps();
    let unit = depth_unit(s.settings.width as f64);
    let mut out = World { matrix: local(clip, frame - clip.start as f64, fps, unit), three_d: clip.three_d, moving: moves(&clip.transform) };
    let mut next = clip.parent;
    for _ in 0..32 {
        let Some((_, p)) = next.filter(|id| *id != clip.id).and_then(|id| s.find_clip(id)) else { break };
        out.matrix = local(p, frame - p.start as f64, fps, unit).after(&out.matrix);
        out.three_d |= p.three_d;
        out.moving |= moves(&p.transform);
        next = p.parent;
    }
    out
}

/// The view that clips with depth are drawn through.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    eye: [f64; 3],
    right: [f64; 3],
    down: [f64; 3],
    forward: [f64; 3],
    /// Pixels at which a layer shows at its own size.
    zoom: f64,
    unit: f64,
    aperture: f64,
    focus: f64,
    pub moving: bool,
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit_vector(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1e-9).then(|| a.map(|v| v / l))
}

/// The camera at a sequence frame. Without a camera clip it stands where a flat layer fills the frame.
pub fn camera(s: &Sequence, clip: Option<&Clip>, frame: f64) -> Camera {
    let fps = s.settings.rate.fps();
    let w = s.settings.width as f64;
    let unit = depth_unit(w);
    let empty = ParamMap::new();
    let (map, f) = clip.map_or((&empty, frame), |c| (&c.params, frame - c.start as f64));
    let get = |k: &str| CAMERA.value(map, k, f, fps);
    let (p, t) = (get("position").point(), get("target").point());
    let mut eye = [p[0], p[1], get("z").num() * unit];
    let mut target = [t[0], t[1], get("target_z").num() * unit];
    let mut roll = get("roll").num();
    let mut moving = map.values().any(|p| p.keys.len() > 1 || p.expr.is_some());
    if let Some(parent) = clip.and_then(|c| c.parent).and_then(|id| s.find_clip(id)) {
        let up = world(s, parent.1, frame);
        eye = up.matrix.apply(eye);
        target = up.matrix.apply(target);
        moving |= up.moving;
    }
    let shake = get("shake").num();
    if shake > 0.0 {
        moving = true;
        let (seed, f) = (clip.map_or(0, |c| c.pattern()), f + clip.map_or(0, |c| c.before()) as f64);
        let wobble =
            |k: u64| drift(f / fps * 1.7, seed.wrapping_mul(4).wrapping_add(k)) + 0.35 * drift(f / fps * 5.3, seed.wrapping_mul(4).wrapping_add(k) ^ 0x5bd1);
        let (x, y) = (wobble(0) * shake, wobble(1) * shake);
        eye[0] += x;
        eye[1] += y;
        target[0] += x + wobble(2) * shake * 0.5;
        target[1] += y;
        roll += wobble(3) * shake * 0.03;
    }
    let forward = unit_vector(std::array::from_fn(|i| target[i] - eye[i])).unwrap_or([0.0, 0.0, 1.0]);
    // Looking straight up or down leaves no level direction, so keep the picture's own up.
    let right = unit_vector(cross([0.0, 1.0, 0.0], forward)).unwrap_or([1.0, 0.0, 0.0]);
    let down = cross(forward, right);
    let (rs, rc) = roll.to_radians().sin_cos();
    let mix = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| std::array::from_fn(|i| a[i] * x + b[i] * y);
    Camera {
        eye,
        right: mix(right, down, rc, rs),
        down: mix(down, right, rc, -rs),
        forward,
        zoom: w / 2.0 / (get("fov").num().clamp(1.0, 175.0) / 2.0).to_radians().tan(),
        unit,
        aperture: get("aperture").num().max(0.0),
        focus: get("focus").num().max(1.0),
        moving,
    }
}

impl Camera {
    /// Maps the layer plane of a placed clip to sequence pixels from the centre.
    pub fn view(&self, m: &Solid) -> Map {
        // Each column of the plane: its x axis, its y axis and its origin.
        let col = |c: usize| -> [f64; 3] {
            let v: [f64; 3] = std::array::from_fn(|r| m.0[r][c] - if c == 3 { self.eye[r] } else { 0.0 });
            [dot(self.right, v), dot(self.down, v), dot(self.forward, v) / self.zoom]
        };
        let (x, y, o) = (col(0), col(1), col(3));
        Map(std::array::from_fn(|r| [x[r], y[r], o[r]]))
    }

    /// The direction a layer faces, away from the camera, and how far its plane is along it.
    pub fn plane(&self, m: &Solid) -> ([f64; 3], f64) {
        let col = |c: usize| std::array::from_fn(|r| m.0[r][c]);
        let Some(n) = unit_vector(cross(col(0), col(1))) else { return Default::default() };
        let o: [f64; 3] = col(3);
        let d = dot(n, std::array::from_fn(|i| o[i] - self.eye[i]));
        if d < 0.0 { (n.map(|v| -v), -d) } else { (n, d) }
    }

    /// Distance along the view, for sorting.
    pub fn depth(&self, p: [f64; 3]) -> f64 {
        dot(self.forward, std::array::from_fn(|i| p[i] - self.eye[i]))
    }

    /// Diameter in sequence pixels of the blur of a point at a depth.
    pub fn blur(&self, depth: f64) -> f64 {
        let (d, s) = (depth.max(self.zoom * NEAR), self.focus * self.unit);
        self.aperture * (d - s).abs() / d * (self.zoom / s).min(20.0)
    }
}

/// Smooth noise from -1 to 1.
fn drift(t: f64, seed: u64) -> f64 {
    let at = |i: i64| {
        let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seed.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        h = (h ^ h >> 31).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        ((h ^ h >> 29) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    };
    let i = t.floor();
    let f = t - i;
    let (a, b) = (at(i as i64), at(i as i64 + 1));
    a + (b - a) * f * f * (3.0 - 2.0 * f)
}

fn position(m: &ParamMap, frame: f64, fps: f64, curved: bool) -> [f64; 2] {
    let Some(p) = m.get("position") else { return [0.0; 2] };
    if !curved || p.keys.len() < 3 {
        return p.at(frame, fps).point();
    }
    let base = along(&p.keys, frame);
    match &p.expr {
        Some(e) => vv_core::expr::apply(e, &base.into(), frame + p.from as f64, fps).map(|v| v.point()).unwrap_or(base),
        None => base,
    }
}

/// A smooth path through the keys. Timing still comes from the eases: they say how far along each stretch the clip is.
fn along(keys: &[Key], frame: f64) -> [f64; 2] {
    let last = keys.len() - 1;
    if frame <= keys[0].t as f64 {
        return keys[0].v.point();
    }
    if frame >= keys[last].t as f64 {
        return keys[last].v.point();
    }
    let i = keys.partition_point(|k| k.t as f64 <= frame) - 1;
    let e = keys[i].ease.at((frame - keys[i].t as f64) / (keys[i + 1].t - keys[i].t).max(1) as f64);
    let (a, b) = (keys[i].v.point(), keys[i + 1].v.point());
    let len = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    if len(a, b) < 1e-6 {
        return a;
    }
    // A jump or a rest next to this stretch ends the curve there.
    let before = (i > 0 && keys[i - 1].ease != Ease::Hold).then(|| keys[i - 1].v.point()).filter(|p| len(*p, a) > 1e-6);
    let after = (i + 2 <= last && keys[i + 1].ease != Ease::Hold).then(|| keys[i + 2].v.point()).filter(|p| len(*p, b) > 1e-6);
    if before.is_none() && after.is_none() {
        return [a[0] + (b[0] - a[0]) * e, a[1] + (b[1] - a[1]) * e];
    }
    let d = len(a, b).sqrt();
    // Tangents of a centripetal Catmull-Rom curve, which never loops or overshoots between keys.
    let slope = |p: [f64; 2], q: [f64; 2], r: [f64; 2], pq: f64, qr: f64| -> [f64; 2] {
        std::array::from_fn(|c| d * ((q[c] - p[c]) / pq - (r[c] - p[c]) / (pq + qr) + (r[c] - q[c]) / qr))
    };
    let start = before.map(|p| slope(p, a, b, len(p, a).sqrt(), d));
    let end = after.map(|p| slope(a, b, p, d, len(b, p).sqrt()));
    let relaxed = |other: [f64; 2]| -> [f64; 2] { std::array::from_fn(|c| (3.0 * (b[c] - a[c]) - other[c]) / 2.0) };
    let m0 = start.unwrap_or_else(|| relaxed(end.unwrap_or_default()));
    let m1 = end.unwrap_or_else(|| relaxed(m0));
    let at = |t: f64| -> [f64; 2] {
        let (t2, t3) = (t * t, t * t * t);
        std::array::from_fn(|c| (2.0 * t3 - 3.0 * t2 + 1.0) * a[c] + (t3 - 2.0 * t2 + t) * m0[c] + (3.0 * t2 - 2.0 * t3) * b[c] + (t3 - t2) * m1[c])
    };
    const N: usize = 64;
    let mut dist = [0.0; N + 1];
    let mut prev = a;
    for k in 1..=N {
        let p = at(k as f64 / N as f64);
        dist[k] = dist[k - 1] + len(prev, p);
        prev = p;
    }
    let total = dist[N];
    // Eases such as "back" go past the ends. Carry on in a straight line there.
    let beyond = |from: [f64; 2], dir: [f64; 2], far: f64| {
        let l = dir[0].hypot(dir[1]).max(1e-9);
        [from[0] + dir[0] / l * far, from[1] + dir[1] / l * far]
    };
    if e < 0.0 {
        return beyond(a, m0, e * total);
    }
    if e > 1.0 {
        return beyond(b, m1, (e - 1.0) * total);
    }
    let want = e * total;
    let k = dist.partition_point(|v| *v < want).clamp(1, N);
    let f = (want - dist[k - 1]) / (dist[k] - dist[k - 1]).max(1e-12);
    at((k as f64 - 1.0 + f) / N as f64)
}

/// Degrees the motion path points to, where 0 is right and 90 is down.
fn heading(m: &ParamMap, frame: f64, fps: f64, curved: bool) -> f64 {
    let Some(p) = m.get("position") else { return 0.0 };
    let step = |f: f64| {
        let (a, b) = (position(m, f - 0.5, fps, curved), position(m, f + 0.5, fps, curved));
        [b[0] - a[0], b[1] - a[1]]
    };
    let angle = |d: [f64; 2]| (d[0].hypot(d[1]) > 1e-4).then(|| d[1].atan2(d[0]).to_degrees());
    if let Some(a) = angle(step(frame)) {
        return a;
    }
    // At rest: point the way the nearest movement goes.
    let mut best: Option<(f64, f64)> = None;
    for w in p.keys.windows(2) {
        let (a, b) = (w[0].t as f64, w[1].t as f64);
        let near = if frame <= a {
            a + 0.5
        } else if frame >= b {
            b - 0.5
        } else {
            frame
        };
        for f in [near, (a + b) / 2.0] {
            if let Some(d) = angle(step(f)) {
                let gap = (near - frame).abs();
                if best.is_none_or(|(g, _)| gap < g) {
                    best = Some((gap, d));
                }
                break;
            }
        }
    }
    best.map_or(0.0, |b| b.1)
}

/// Size of a layer in sequence pixels before its transform.
pub fn fitted(fit: Fit, natural: [f64; 2], frame: [f64; 2]) -> [f64; 2] {
    let (kx, ky) = (frame[0] / natural[0].max(1e-6), frame[1] / natural[1].max(1e-6));
    match fit {
        Fit::Fit => natural.map(|v| v * kx.min(ky)),
        Fit::Fill => natural.map(|v| v * kx.max(ky)),
        Fit::Stretch => frame,
        Fit::None => natural,
    }
}

/// Clips that are placed but never drawn as a layer of their own.
pub fn invisible(c: &Content) -> bool {
    matches!(c, Content::Null | Content::Camera)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::{Param, SequenceSettings};

    fn seq(clips: Vec<Clip>) -> Sequence {
        let mut p = vv_core::Project::new("t");
        let mut s = p.blank_sequence("s", SequenceSettings::default());
        std::sync::Arc::make_mut(&mut s.tracks[0]).clips = clips.into_iter().map(std::sync::Arc::new).collect();
        s
    }

    #[test]
    fn inverse_and_projection() {
        let m = Map([[1.2, 0.3, 40.0], [-0.2, 0.9, -7.0], [0.0004, -0.0002, 1.1]]);
        let i = m.invert().unwrap();
        let p = m.apply(120.0, -30.0).unwrap();
        let q = i.raw(p[0], p[1]);
        assert!((q[0] / q[2] - 120.0).abs() < 1e-9 && (q[1] / q[2] + 30.0).abs() < 1e-9);
        assert!(Map([[1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]).invert().is_none());
    }

    #[test]
    fn the_default_camera_changes_nothing() {
        let s = seq(vec![]);
        for c in [None, Some(Clip::new(9, "cam", Content::Camera, 0, 10))] {
            let v = camera(&s, c.as_ref(), 0.0).view(&Solid([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]));
            for (r, row) in v.0.iter().enumerate() {
                for (k, x) in row.iter().enumerate() {
                    assert!((x - if r == k { 1.0 } else { 0.0 }).abs() < 1e-9, "{v:?}");
                }
            }
        }
    }

    #[test]
    fn far_layers_shrink_and_tilt_leans_back() {
        let mut c = Clip::new(1, "a", Content::Null, 0, 10);
        c.three_d = true;
        c.transform.insert("z".into(), 1000.0.into());
        let s = seq(vec![]);
        let cam = camera(&s, None, 0.0);
        let v = cam.view(&world(&s, &c, 0.0).matrix);
        assert!((v.apply(100.0, 0.0).unwrap()[0] - 50.0).abs() < 1e-6);
        c.transform = [("rotation_x".to_string(), Param::from(40.0))].into();
        let v = cam.view(&world(&s, &c, 0.0).matrix);
        let width = |y: f64| v.apply(100.0, y).unwrap()[0] - v.apply(-100.0, y).unwrap()[0];
        assert!(width(-300.0) < width(0.0) && width(0.0) < width(300.0));
        c.transform = [("rotation_y".to_string(), Param::from(40.0))].into();
        let v = cam.view(&world(&s, &c, 0.0).matrix);
        let height = |x: f64| v.apply(x, 100.0).unwrap()[1] - v.apply(x, -100.0).unwrap()[1];
        assert!(height(300.0) < height(-300.0));
    }

    #[test]
    fn curved_path_passes_the_keys_and_keeps_the_ease() {
        let mut p = Param::from([0.0, 0.0]);
        for (t, v) in [(0, [0.0, 0.0]), (10, [100.0, 0.0]), (20, [100.0, 100.0]), (30, [100.0, 100.0]), (40, [0.0, 100.0])] {
            p.set_key(t, v.into(), Some(Ease::Linear));
        }
        let at = |f: f64| along(&p.keys, f);
        for k in &p.keys {
            let (a, b) = (at(k.t as f64), k.v.point());
            assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6, "{k:?} {a:?}");
        }
        assert!(at(5.0)[1] < -1.0, "the corner is rounded: {:?}", at(5.0));
        assert_eq!(at(25.0), [100.0, 100.0]);
        assert!((at(35.0)[1] - 100.0).abs() < 1e-9 && (at(35.0)[0] - 50.0).abs() < 1e-6);
        // Even speed inside one stretch.
        let step = |f: f64| (at(f + 1.0)[0] - at(f)[0]).hypot(at(f + 1.0)[1] - at(f)[1]);
        assert!((step(1.0) - step(7.0)).abs() < 0.05 * step(1.0));
        // Collinear keys stay on their line.
        let mut q = Param::from([0.0, 0.0]);
        for (t, x) in [(0, 0.0), (10, 10.0), (20, 200.0)] {
            q.set_key(t, [x, x * 2.0].into(), Some(Ease::Linear));
        }
        let m = along(&q.keys, 15.0);
        assert!((m[0] - 105.0).abs() < 0.5 && (m[1] - 2.0 * m[0]).abs() < 1e-6, "{m:?}");
    }

    #[test]
    fn auto_orient_points_along_the_path() {
        let mut c = Clip::new(1, "a", Content::Null, 0, 30);
        let mut p = Param::from([0.0, 0.0]);
        p.set_key(0, [0.0, 0.0].into(), Some(Ease::Linear));
        p.set_key(10, [0.0, 100.0].into(), Some(Ease::Linear));
        c.transform.insert("position".into(), p);
        for f in [0.0, 5.0, 10.0, 25.0] {
            assert!((heading(&c.transform, f, 30.0, true) - 90.0).abs() < 1e-6, "{f}");
        }
    }

    #[test]
    fn children_follow_their_parent() {
        let mut parent = Clip::new(1, "p", Content::Null, 0, 100);
        parent.transform = [
            ("position".to_string(), Param::from([100.0, 50.0])),
            ("rotation".to_string(), Param::from(90.0)),
            ("scale".to_string(), Param::from([200.0, 200.0])),
        ]
        .into();
        let mut child = Clip::new(2, "c", Content::Null, 100, 100);
        child.parent = Some(1);
        child.transform = [("position".to_string(), Param::from([10.0, 0.0]))].into();
        let s = seq(vec![parent, child.clone()]);
        let p = world(&s, &child, 100.0).matrix.apply([5.0, 0.0, 0.0]);
        assert!((p[0] - 100.0).abs() < 1e-9 && (p[1] - 80.0).abs() < 1e-9, "{p:?}");
    }
}
