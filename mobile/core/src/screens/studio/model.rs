use std::sync::Arc;

use base64::Engine;
use serde::Deserialize;
use serde_json::Value;

use super::{Do, act, args};
use crate::app::{Asked, Cx, Screen, Theme};
use crate::ui::{Color, Drag, Node, On, Paint, Phase, Shape, Stroke, Web, div, drawing, hex, model, white};

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l < 1e-9 { [0., 0., 0.] } else { [a[0] / l, a[1] / l, a[2] / l] }
}

pub fn cube(p: &mut Vec<f32>, i: &mut Vec<u32>, a: V3, b: V3) {
    let at = (p.len() / 3) as u32;
    for k in 0..8 {
        p.extend([if k & 1 == 0 { a[0] } else { b[0] }, if k & 2 == 0 { a[1] } else { b[1] }, if k & 4 == 0 { a[2] } else { b[2] }]);
    }
    let faces = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    for f in faces {
        i.extend([at + f[0], at + f[1], at + f[2], at + f[0], at + f[2], at + f[3]]);
    }
}

pub fn stl(name: &str, p: &[f32], idx: &[u32]) -> Vec<u8> {
    let mut out = vec![0u8; 80];
    let head = format!("{name} from Vouy");
    for (k, b) in head.bytes().take(80).enumerate() {
        out[k] = b;
    }
    let n = idx.len() / 3;
    out.extend((n as u32).to_le_bytes());
    for t in idx.chunks(3) {
        let v = |k: u32| -> V3 {
            let k = k as usize * 3;
            [p.get(k).copied().unwrap_or(0.), p.get(k + 1).copied().unwrap_or(0.), p.get(k + 2).copied().unwrap_or(0.)]
        };
        let (a, b, c) = (v(t[0]), v(t[1]), v(t.get(2).copied().unwrap_or(t[0])));
        let nrm = unit(cross(sub(b, a), sub(c, a)));
        for x in nrm.iter().chain(a.iter()).chain(b.iter()).chain(c.iter()) {
            out.extend(x.to_le_bytes());
        }
        out.extend([0, 0]);
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
pub struct Cam {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub light: usize,
    pub inside: bool,
}

impl Default for Cam {
    fn default() -> Self {
        Self { yaw: 45., pitch: 35.26, zoom: 1.18, light: 0, inside: false }
    }
}

impl Cam {
    fn basis(&self) -> (V3, V3, V3) {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        let f = [p.cos() * y.sin(), p.sin(), p.cos() * y.cos()];
        let r = unit(cross([0., 1., 0.], f));
        let u = cross(f, r);
        (f, r, u)
    }

    fn scale(&self, w: f32, h: f32, size: f32) -> f32 {
        w.min(h) / size.max(2e-3) * self.zoom
    }
}

const LIGHTS: [V3; 3] = [[-0.45, 0.77, 0.45], [0.6, 0.8, -0.2], [-0.7, 0.4, 0.6]];

pub fn shade(b: f32, t: &Theme) -> Color {
    let (lo, mid, hi) = if t.dark { (hex(0xa8652a), hex(0xd9944a), hex(0xffe3b8)) } else { (hex(0x9c5a22), hex(0xd08a40), hex(0xffd8a0)) };
    if b < 0.45 {
        lo.mix(mid, ((b + 0.2) / 0.65).clamp(0., 1.))
    } else {
        mid.mix(hi, ((b - 0.45) / 0.3).clamp(0., 1.))
    }
}

pub struct Mesh<'a> {
    pub p: &'a [f32],
    pub i: &'a [u32],
}

pub fn parts(m: &Mesh) -> Vec<usize> {
    let n = m.p.len() / 3;
    let mut up: Vec<usize> = (0..n).collect();
    fn root(up: &mut [usize], mut k: usize) -> usize {
        while up[k] != k {
            up[k] = up[up[k]];
            k = up[k];
        }
        k
    }
    let mut same: std::collections::HashMap<[i64; 3], usize> = std::collections::HashMap::new();
    for k in 0..n {
        let key = [0, 1, 2].map(|a| (m.p[k * 3 + a] * 1000.).round() as i64);
        let first = *same.entry(key).or_insert(k);
        let (x, y) = (root(&mut up, k), root(&mut up, first));
        up[x] = y;
    }
    for t in m.i.chunks(3) {
        if t.len() < 3 || t.iter().any(|x| *x as usize >= n) {
            continue;
        }
        for e in [t[1], t[2]] {
            let (x, y) = (root(&mut up, t[0] as usize), root(&mut up, e as usize));
            up[x] = y;
        }
    }
    let mut names: Vec<usize> = Vec::new();
    m.i.chunks(3)
        .map(|t| {
            let r = t.first().filter(|x| (**x as usize) < n).map_or(0, |x| root(&mut up, *x as usize));
            names.iter().position(|v| *v == r).unwrap_or_else(|| {
                names.push(r);
                names.len() - 1
            })
        })
        .collect()
}

struct Flat {
    depth: f32,
    xy: [f32; 6],
    at: [V3; 3],
    nrm: V3,
    lit: f32,
    deep: bool,
    part: usize,
}

fn side(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

fn overlap(a: &[f32; 6], b: &[f32; 6]) -> bool {
    let pa = [[a[0], a[1]], [a[2], a[3]], [a[4], a[5]]];
    let pb = [[b[0], b[1]], [b[2], b[3]], [b[4], b[5]]];
    let lo = |p: &[[f32; 2]; 3], k: usize| p.iter().map(|v| v[k]).fold(f32::MAX, f32::min);
    let hi = |p: &[[f32; 2]; 3], k: usize| p.iter().map(|v| v[k]).fold(f32::MIN, f32::max);
    if lo(&pa, 0) >= hi(&pb, 0) || lo(&pb, 0) >= hi(&pa, 0) || lo(&pa, 1) >= hi(&pb, 1) || lo(&pb, 1) >= hi(&pa, 1) {
        return false;
    }
    for (p, q) in [(&pa, &pb), (&pb, &pa)] {
        let turn = side(p[0], p[1], p[2]).signum();
        for k in 0..3 {
            let (e0, e1) = (p[k], p[(k + 1) % 3]);
            if q.iter().all(|v| side(e0, e1, *v) * turn <= 0.05) {
                return false;
            }
        }
    }
    true
}

fn behind(a: &Flat, b: &Flat, f: V3) -> Option<bool> {
    let toward = |t: &Flat, o: &Flat| -> [f32; 3] {
        let s = if dot(t.nrm, f) >= 0. { 1. } else { -1. };
        o.at.map(|v| dot(t.nrm, sub(v, t.at[0])) * s)
    };
    let eps = 1e-3;
    let (da, db) = (toward(b, a), toward(a, b));
    if da.iter().all(|d| d.abs() < eps) && db.iter().all(|d| d.abs() < eps) {
        return None;
    }
    if da.iter().all(|d| *d <= eps) || db.iter().all(|d| *d >= -eps) {
        return Some(true);
    }
    if da.iter().all(|d| *d >= -eps) || db.iter().all(|d| *d <= eps) {
        return Some(false);
    }
    None
}

fn paint_order(tris: &[Flat], f: V3) -> Vec<usize> {
    let n = tris.len();
    let mut by_depth: Vec<usize> = (0..n).collect();
    by_depth.sort_by(|a, b| tris[*a].depth.total_cmp(&tris[*b].depth));
    if n > 700 {
        return by_depth;
    }
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut wait = vec![0usize; n];
    for a in 0..n {
        for b in a + 1..n {
            if !overlap(&tris[a].xy, &tris[b].xy) {
                continue;
            }
            match behind(&tris[a], &tris[b], f) {
                Some(true) => {
                    after[a].push(b);
                    wait[b] += 1;
                }
                Some(false) => {
                    after[b].push(a);
                    wait[a] += 1;
                }
                None => {}
            }
        }
    }
    let rank: Vec<usize> = {
        let mut r = vec![0; n];
        by_depth.iter().enumerate().for_each(|(k, t)| r[*t] = k);
        r
    };
    let mut ready: std::collections::BinaryHeap<std::cmp::Reverse<(usize, usize)>> = (0..n).filter(|t| wait[*t] == 0).map(|t| std::cmp::Reverse((rank[t], t))).collect();
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let next = match ready.pop() {
            Some(std::cmp::Reverse((_, t))) if !done[t] => t,
            Some(_) => continue,
            None => match by_depth.iter().copied().find(|t| !done[*t]) {
                Some(t) => t,
                None => break,
            },
        };
        done[next] = true;
        out.push(next);
        for &b in &after[next] {
            wait[b] = wait[b].saturating_sub(1);
            if wait[b] == 0 && !done[b] {
                ready.push(std::cmp::Reverse((rank[b], b)));
            }
        }
    }
    out
}

fn hit(o: V3, d: V3, t: [V3; 3]) -> Option<f32> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-7 {
        return None;
    }
    let s = sub(o, t[0]);
    let u = dot(s, p) / det;
    let q = cross(s, e1);
    let v = dot(d, q) / det;
    let at = dot(e2, q) / det;
    (u >= 0. && v >= 0. && u + v <= 1. && at > 1e-4).then_some(at)
}

pub fn hollows(m: &Mesh) -> Vec<bool> {
    let n = m.p.len() / 3;
    let tris: Vec<[V3; 3]> = m.i.chunks(3).filter(|t| t.len() == 3 && t.iter().all(|x| (*x as usize) < n)).map(|t| [t[0], t[1], t[2]].map(|k| [m.p[k as usize * 3], m.p[k as usize * 3 + 1], m.p[k as usize * 3 + 2]])).collect();
    if tris.len() != m.i.len() / 3 || tris.len() > 2000 {
        return Vec::new();
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in tris.iter().flatten() {
        for a in 0..3 {
            lo[a] = lo[a].min(v[a]);
            hi[a] = hi[a].max(v[a]);
        }
    }
    let reach = dot(sub(hi, lo), sub(hi, lo)).sqrt() * 0.08;
    tris.iter()
        .enumerate()
        .map(|(k, t)| {
            let nrm = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
            let mid = [0, 1, 2].map(|a| (t[0][a] + t[1][a] + t[2][a]) / 3.);
            [mid, t[0], t[1], t[2]].iter().all(|v| {
                let o = [0, 1, 2].map(|a| v[a] + (mid[a] - v[a]) * 0.1 + nrm[a] * 0.01);
                tris.iter().enumerate().any(|(j, other)| j != k && hit(o, nrm, *other).is_some_and(|d| d < reach))
            })
        })
        .collect()
}

#[derive(Default)]
pub struct Marks {
    pub parts: Vec<usize>,
    pub deep: Vec<bool>,
    pub foot: Vec<[f32; 2]>,
}

struct Frame {
    lo: V3,
    hi: V3,
    mid: V3,
    size: f32,
}

fn frame(m: &Mesh) -> Option<Frame> {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in m.p.as_chunks::<3>().0 {
        for a in 0..3 {
            lo[a] = lo[a].min(v[a]);
            hi[a] = hi[a].max(v[a]);
        }
    }
    let size = dot(sub(hi, lo), sub(hi, lo)).sqrt();
    (m.p.len() >= 3 && size.is_finite()).then(|| Frame { lo, hi, mid: [0, 1, 2].map(|a| (lo[a] + hi[a]) / 2.), size })
}

fn hull(mut pts: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    pts.retain(|p| p[0].is_finite() && p[1].is_finite());
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let half = |it: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut out: Vec<[f32; 2]> = Vec::new();
        for p in it {
            while out.len() > 1 {
                let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
                if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 0. {
                    break;
                }
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut pts.iter().copied());
    out.extend(half(&mut pts.iter().rev().copied()));
    out
}

pub fn foot(m: &Mesh) -> Vec<[f32; 2]> {
    hull(m.p.as_chunks::<3>().0.iter().map(|v| [v[0], v[2]]).collect())
}

pub fn render(t: &Theme, m: &Mesh, cam: &Cam, w: f32, h: f32, pick: Option<usize>, marks: &Marks) -> Vec<Stroke> {
    let n = m.p.len() / 3;
    if n == 0 {
        return Vec::new();
    }
    let pt = |k: usize| -> V3 { [m.p[k * 3], m.p[k * 3 + 1], m.p[k * 3 + 2]] };
    let Some(Frame { mid, size, .. }) = frame(m) else { return Vec::new() };
    let (f, r, u) = cam.basis();
    let scale = cam.scale(w, h, size);
    let light = unit(LIGHTS[cam.light % LIGHTS.len()]);
    let mut tris: Vec<Flat> = Vec::new();
    for (k, t3) in m.i.chunks(3).enumerate() {
        if t3.len() < 3 || t3.iter().any(|x| *x as usize >= n) {
            continue;
        }
        let at = [pt(t3[0] as usize), pt(t3[1] as usize), pt(t3[2] as usize)];
        let nrm = unit(cross(sub(at[1], at[0]), sub(at[2], at[0])));
        if dot(nrm, f) <= 0. && !cam.inside {
            continue;
        }
        let mut xy = [0.; 6];
        let mut depth = 0.;
        for (j, v) in at.iter().enumerate() {
            let d = sub(*v, mid);
            xy[j * 2] = w / 2. + dot(d, r) * scale;
            xy[j * 2 + 1] = h / 2. - dot(d, u) * scale;
            depth += dot(d, f);
        }
        let deep = marks.deep.get(k).copied().unwrap_or(false);
        tris.push(Flat { depth, xy, at, nrm, lit: dot(nrm, light), deep, part: marks.parts.get(k).copied().unwrap_or(0) });
    }
    let alpha = if cam.inside { 0.5 } else { 1. };
    paint_order(&tris, f)
        .into_iter()
        .map(|k| {
            let x = &tris[k];
            let mut color = shade(x.lit, t);
            if x.deep {
                color = shade(-0.2, t).mix(hex(0x1e1008), 0.7 - 0.3 * x.lit.clamp(0., 1.));
            }
            if pick == Some(x.part) {
                color = color.mix(t.info, 0.55);
            }
            Stroke {
                points: vec![0., x.xy[0], x.xy[1], 1., x.xy[2], x.xy[3], 1., x.xy[4], x.xy[5], 3.],
                fill: Paint::Fixed { color: color.alpha(alpha) },
                line: Paint::Fixed { color: color.alpha(alpha) },
                width: if cam.inside { 0. } else { 0.6 },
                round: true,
                even_odd: false,
                opacity: 1.,
                dash: Vec::new(),
            }
        })
        .collect()
}

fn step(size: f32) -> f32 {
    let raw = (size / 7.4).max(1e-4);
    let ten = 10f32.powf(raw.log10().floor());
    [1., 2., 5., 10.].map(|k| k * ten).into_iter().min_by(|a, b| (a / raw).ln().abs().total_cmp(&(b / raw).ln().abs())).unwrap_or(raw)
}

fn floor(m: &Mesh, foot: &[[f32; 2]], cam: &Cam, (w, h, top): (f32, f32, f32), dark: bool) -> (Vec<Stroke>, Vec<Stroke>) {
    const SOFT: usize = 9;
    let Some(Frame { lo, hi, mid, size }) = frame(m) else { return Default::default() };
    let (f, r, u) = cam.basis();
    let scale = cam.scale(w, h, size);
    let to = |x: f32, z: f32| {
        let d = sub([x, lo[1], z], mid);
        [w / 2. + dot(d, r) * scale, top + h / 2. - dot(d, u) * scale]
    };
    let one = step(size);
    let far = (720. / (one * scale)).ceil().clamp(16., 48.);
    let mut pts = Vec::new();
    for k in -(far as i32)..=far as i32 {
        let (x, z, reach) = (lo[0] + k as f32 * one, hi[2] + k as f32 * one, far * one);
        for (a, b) in [(to(x, hi[2] - reach), to(x, hi[2] + reach)), (to(lo[0] - reach, z), to(lo[0] + reach, z))] {
            pts.extend([0., a[0], a[1], 1., b[0], b[1]]);
        }
    }
    let ink = if dark { white(0.085) } else { hex(0).alpha(0.08) };
    let line = |points, fill, line| Stroke { points, fill, line, width: 1., round: false, even_odd: false, opacity: 1., dash: Vec::new() };
    let grid = vec![line(pts, Paint::None, Paint::Fixed { color: ink })];
    if f[1] < 0.05 || foot.len() < 3 {
        return (grid, Vec::new());
    }
    let light = unit(LIGHTS[cam.light % LIGHTS.len()]);
    let (dx, dz) = (-light[0] * size * 0.2, -light[2] * size * 0.2);
    let flat = hull(foot.iter().flat_map(|p| [to(p[0], p[1]), to(p[0] + dx, p[1] + dz)]).collect());
    let n = flat.len().max(1) as f32;
    let (cx, cy) = (flat.iter().map(|p| p[0]).sum::<f32>() / n, flat.iter().map(|p| p[1]).sum::<f32>() / n);
    let alpha = if dark { 0.075 } else { 0.03 };
    let shade = (0..SOFT)
        .map(|k| {
            let d = k as f32 / (SOFT - 1) as f32 * 20.;
            let wide = flat.iter().flat_map(|p| {
                let (x, y) = (cx + (p[0] - cx) * 0.94, cy + (p[1] - cy) * 0.94);
                (0..12).map(move |a| {
                    let a = std::f32::consts::TAU * a as f32 / 12.;
                    [x + d * a.cos(), y + d * a.sin()]
                })
            });
            let mut points: Vec<f32> = hull(wide.collect()).iter().enumerate().flat_map(|(j, p)| [if j == 0 { 0. } else { 1. }, p[0], p[1]]).collect();
            points.push(3.);
            line(points, Paint::Fixed { color: hex(0).alpha(alpha) }, Paint::None)
        })
        .collect();
    (grid, shade)
}

const TILE: usize = 4000;
const FULL: usize = 20_000;

fn drawable(m: &Mesh3, most: usize) -> bool {
    !m.positions.is_empty() && m.positions.len() <= most * 9 && m.indices.len() / 3 <= most
}

fn preview_mesh(p: &Value) -> (Vec<f32>, Vec<u32>) {
    let small = Mesh3::deserialize(&p["mesh"]).ok().filter(|m| drawable(m, TILE));
    if let Some(m) = small {
        return (m.positions, m.indices);
    }
    let size: Vec<f32> = p["size"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(1.) as f32).collect()).unwrap_or_default();
    let (sx, sy, sz) = match size.as_slice() {
        [x, y, z] => (*x, *y, *z),
        _ => (1., 1., 1.),
    };
    let (mut pos, mut idx) = (Vec::new(), Vec::new());
    cube(&mut pos, &mut idx, [0., 0., 0.], [sx, sy, sz]);
    (pos, idx)
}

pub fn preview(p: &Value, w: f32, h: f32) -> Node {
    let (pos, idx) = preview_mesh(p);
    let t = crate::app::DARK;
    let cam = Cam { zoom: 0.86, ..Default::default() };
    let s = render(&t, &Mesh { p: &pos, i: &idx }, &cam, w, h, None, &Marks::default());
    let r = (w / 2.).hypot(h * 0.54);
    div().inset(0.).glow(w / 2., h * 0.46, r, r, &[(0., hex(0x3a3d44)), (1., hex(0x17181b))]).child(drawing(Shape { id: 0, x: 0., y: 0., w, h, strokes: s }).inset(0.))
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Mesh3 {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct ModelFile {
    pub path: String,
    pub name: String,
    pub format: String,
    pub triangles: usize,
    pub size: Vec<f32>,
    pub mesh: Option<Mesh3>,
    pub file: Option<String>,
    pub note: Option<String>,
    pub parts: Vec<Piece>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Piece {
    pub name: String,
    pub from: usize,
    pub to: usize,
}

fn named(parts: &[Piece], total: usize) -> Option<Vec<usize>> {
    if parts.len() < 2 || parts.iter().any(|p| p.from >= p.to || p.to > total) {
        return None;
    }
    let mut out = vec![0; total];
    for (i, p) in parts.iter().enumerate() {
        out[p.from..p.to].fill(i);
    }
    Some(out)
}

pub fn split(p: &[f32], i: &[u32]) -> usize {
    let all = parts(&Mesh { p, i });
    all.iter().position(|x| *x != all[0]).unwrap_or(all.len())
}

pub fn sizes(size: &[f32], unit: &str) -> String {
    let mut s: Vec<f32> = size.to_vec();
    s.sort_by(|a, b| b.total_cmp(a));
    let words: Vec<String> = s.iter().map(|v| if v.fract().abs() < 0.05 { format!("{}", v.round()) } else { format!("{v:.1}") }).collect();
    match (words.is_empty(), unit.is_empty()) {
        (true, _) => String::new(),
        (false, true) => words.join(" × "),
        (false, false) => format!("{} {unit}", words.join(" × ")),
    }
}

type Drawn = (Cam, [u32; 2], Option<usize>, bool, Arc<Vec<Stroke>>);

const TURNS: [(f32, f32); 4] = [(45., 35.26), (-45., 35.26), (0., 10.), (45., 80.)];

pub struct Model {
    path: String,
    cam: Cam,
    from: Cam,
    turn: usize,
    part: Option<usize>,
    saved: Option<(Arc<ModelFile>, String)>,
    seen: Option<Arc<ModelFile>>,
    marks: Marks,
    count: usize,
    drawn: Option<Drawn>,
    failed: bool,
}

impl Model {
    pub fn new(path: &str) -> Self {
        Self { path: path.into(), cam: Cam::default(), from: Cam::default(), turn: 0, part: None, saved: None, seen: None, marks: Marks::default(), count: 0, drawn: None, failed: false }
    }

    fn strokes(&mut self, t: &Theme, f: &Arc<ModelFile>, m: &Mesh3, w: f32, h: f32) -> Arc<Vec<Stroke>> {
        let mesh = Mesh { p: &m.positions, i: &m.indices };
        if !self.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, f)) {
            let parts = named(&f.parts, m.indices.len() / 3).unwrap_or_else(|| parts(&mesh));
            self.count = parts.iter().copied().max().map_or(0, |x| x + 1);
            self.marks = Marks { parts, deep: hollows(&mesh), foot: foot(&mesh) };
            self.seen = Some(f.clone());
            self.drawn = None;
            self.part = self.part.filter(|p| *p < self.count);
        }
        let key = (self.cam, [w.to_bits(), h.to_bits()], self.part, t.dark);
        if let Some(d) = &self.drawn
            && (d.0, d.1, d.2, d.3) == key
        {
            return d.4.clone();
        }
        let s = Arc::new(render(t, &mesh, &self.cam, w, h, self.part, &self.marks));
        self.drawn = Some((key.0, key.1, key.2, key.3, s.clone()));
        s
    }

    fn data(cx: &mut Cx, path: &str) -> Asked<ModelFile> {
        cx.get_once("studio.read", args(path))
    }

    fn drag(&mut self, cx: &mut Cx, d: Drag) {
        match d.phase {
            Phase::Start => self.from = self.cam,
            Phase::Move => {
                self.cam.yaw = self.from.yaw - d.dx * 0.5;
                self.cam.pitch = (self.from.pitch + d.dy * 0.4).clamp(-85., 85.);
            }
            _ => {}
        }
        cx.dirty();
    }

    fn pinch(&mut self, cx: &mut Cx, d: Drag) {
        match d.phase {
            Phase::Start => self.from = self.cam,
            Phase::Move => self.cam.zoom = (self.from.zoom * d.zoom).clamp(0.3, 5.),
            _ => {}
        }
        cx.dirty();
    }

    fn turn(&mut self, cx: &mut Cx) {
        self.turn = (self.turn + 1) % TURNS.len();
        (self.cam.yaw, self.cam.pitch) = TURNS[self.turn];
        cx.dirty();
    }

    fn fit(&mut self, cx: &mut Cx) {
        let (light, inside) = (self.cam.light, self.cam.inside);
        self.cam = Cam { light, inside, ..Default::default() };
        self.turn = 0;
        cx.dirty();
    }

    fn native(&mut self, cx: &mut Cx, f: &Arc<ModelFile>) -> Option<String> {
        if let Some((of, p)) = &self.saved
            && Arc::ptr_eq(of, f)
        {
            return Some(p.clone());
        }
        let data = base64::engine::general_purpose::STANDARD.decode(f.file.as_deref()?).ok()?;
        let dir = cx.cache.join("models");
        std::fs::create_dir_all(&dir).ok()?;
        let name = super::file_name(&f.path);
        let at = dir.join(if name.is_empty() { format!("model.{}", f.format) } else { name });
        std::fs::write(&at, data).ok()?;
        let p = at.to_string_lossy().to_string();
        self.saved = Some((f.clone(), p.clone()));
        Some(p)
    }
}

fn phone_draws(format: &str) -> bool {
    format != "gltf"
}

impl Screen for Model {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = Self::data(cx, &self.path);
        let Some(f) = got.data.clone() else {
            return super::waiting(cx, &super::stem(&self.path), got.error, act(|cx| cx.forget("studio")));
        };
        let (w, h) = (cx.room.w, cx.room.h);
        let stage_h = h * 0.62;
        let top = cx.room.top + 57.;
        let back = if t.dark {
            div().inset(0.).glow(w / 2., 380., 420., 460., &[(0., hex(0x41444c)), (0.58, hex(0x26282d)), (1., hex(0x1a1b1e))])
        } else {
            div().inset(0.).glow(w / 2., 380., 420., 460., &[(0., hex(0xffffff)), (0.58, hex(0xeef0f3)), (1., hex(0xe4e6ea))])
        };
        let mut stage = div().inset(0.).key("stage").child(back.key("back"));
        let mut count = 0;
        let mut turns = false;
        if let Some(m) = f.mesh.as_ref().filter(|m| drawable(m, FULL)) {
            let s = self.strokes(&t, &f, m, w, stage_h);
            let (grid, shadow) = floor(&Mesh { p: &m.positions, i: &m.indices }, &self.marks.foot, &self.cam, (w, stage_h, top), t.dark);
            count = self.count;
            turns = true;
            stage = stage
                .child(div().inset(0.).fade(180., &[(0.1, 0.), (0.24, 1.), (0.7, 1.), (0.82, 0.)]).key("floor").child(drawing(Shape { id: 0, x: 0., y: 0., w, h, strokes: grid }).inset(0.).key("grid")))
                .child(drawing(Shape { id: 0, x: 0., y: 0., w, h, strokes: shadow }).inset(0.).key("shadow"))
                .child(drawing(Shape { id: 0, x: 0., y: 0., w, h: stage_h, strokes: (*s).clone() }).abs().left(0.).top(top).wh(w, stage_h).key("mesh"));
        } else if let Some(p) = (phone_draws(&f.format) && !self.failed).then(|| self.native(cx, &f)).flatten() {
            stage = stage.child(model(p, false, t.dark).abs().left(0.).top(top).wh(w, stage_h).key("native").act(On::Page, crate::ui::act(|s: &mut Model, _, said| s.failed |= said.web == Web::Broke)));
        } else {
            let words = f.note.clone().filter(|_| !self.failed).unwrap_or_else(|| if self.failed { "The phone couldn't read this 3D file. Export it to open it in another app." } else { "This kind of 3D file can't be drawn on the phone. Export it to open it in another app." }.into());
            stage = stage.child(crate::kit::empty(&t, crate::ui::Mood::Idle, "Can't show this model", &words).abs().left(0.).right(0.).top(top + 120.));
        }
        if turns {
            stage = stage.drag(|s: &mut Model, cx, d| s.drag(cx, d)).pinch(|s: &mut Model, cx, d| s.pinch(cx, d));
        }
        let fade = div().abs().left(0.).right(0.).top(h - 244.).bottom(0.).gradient(180., &[(0., t.bg.alpha(0.)), (116. / 244., t.bg), (1., t.bg)]).key("fade");
        let path = self.path.clone();
        let own = turns.then(|| {
            [
                super::tool(&t, "cube", "Turn", false).tap(|s: &mut Model, cx| s.turn(cx)),
                super::tool(&t, "expand", "Fit", false).tap(|s: &mut Model, cx| s.fit(cx)),
                super::tool(&t, "eye", "See inside", self.cam.inside).tap(|s: &mut Model, cx| {
                    s.cam.inside = !s.cam.inside;
                    cx.dirty();
                }),
            ]
        });
        let export = super::tool(&t, "download", "Export", false).does({
            let ex = super::export(&path, None);
            move |cx| ex(cx)
        });
        let tools = super::tools(&t, own.into_iter().flatten().chain([export]));
        let mut menu: Vec<(&'static str, String, Do)> = Vec::new();
        if turns {
            menu.push((
                "sun",
                "Move the light".into(),
                act(|cx| _ = cx.under::<Model>(|s, cx| {
                    s.cam.light += 1;
                    cx.dirty();
                })),
            ));
        }
        if (2..=40).contains(&count) {
            for i in 0..count {
                let name = f.parts.get(i).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("part {}", i + 1));
                let words = if self.part == Some(i) { format!("Hide {name}") } else { format!("Show {name}") };
                menu.push(("layers", words, act(move |cx| _ = cx.under::<Model>(move |s, cx| {
                    s.part = if s.part == Some(i) { None } else { Some(i) };
                    cx.dirty();
                }))));
            }
        }
        menu.push(("download", "Export".into(), super::export(&path, None)));
        let title = if f.name.is_empty() { super::stem(&self.path) } else { f.name.clone() };
        let sub = sizes(&f.size, if matches!(f.format.as_str(), "stl" | "") { "mm" } else { "" });
        let ask = super::ask_vouy(&self.path, &format!("On the {title} model, "));
        div()
            .bg(t.bg)
            .child(stage)
            .child(fade)
            .child(super::haze(cx))
            .child(super::bar(cx, &title, &sub, super::export(&self.path, None), super::more(menu)))
            .child(super::bare_foot(cx, "Tell Vouy what to change", ask, Some(tools)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Did, Event, How};

    struct Quiet;

    impl crate::app::Host for Quiet {
        fn wake(&self) {}

        fn measure(&self, text: String, _: bool, size: f32) -> f32 {
            text.chars().count() as f32 * size * 0.6
        }

        fn key_get(&self, _: String) -> Option<String> {
            None
        }

        fn key_set(&self, _: String, _: String) -> bool {
            true
        }

        fn key_remove(&self, _: String) {}
    }

    #[test]
    fn the_phone_draws_glb_but_not_gltf() {
        assert!(phone_draws("glb") && phone_draws("usdz") && phone_draws("stl"));
        assert!(!phone_draws("gltf"));
    }

    #[test]
    fn a_model_the_phone_turns_itself_has_no_dead_buttons() {
        let dir = std::env::temp_dir().join(format!("vouy-model-{}", std::process::id()));
        let at = dir.display().to_string();
        let mut app = crate::app::App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        let room = crate::app::Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XHome".into()) });
        app.present(Model::new("/work/shop/bracket.stl"), How::Push);
        let id = app.at_top().unwrap();
        app.settle(std::time::Duration::from_millis(100));
        assert!(app.top_canvas().is_some_and(|c| c.find("See inside").is_some()));
        app.guess("studio.read", &args("/work/shop/bracket.stl"), |v| {
            v["file"] = serde_json::json!(base64::engine::general_purpose::STANDARD.encode(b"solid"));
            v["mesh"] = Value::Null;
        });
        app.settle(std::time::Duration::from_millis(100));
        let seen = |app: &crate::app::App| {
            let c = app.top_canvas().expect("a page");
            let native = c.list().into_iter().find(|i| matches!(i.kind, crate::ui::Kind::Model { .. })).map(|i| i.id);
            (native, c.find("Turn").is_some() || c.find("See inside").is_some(), c.find("Export").is_some(), c.words().contains("Can't show this model"))
        };
        let (native, own, export, failed) = seen(&app);
        assert!(native.is_some() && !own && export && !failed, "{:?}", seen(&app));
        app.event(Event::Did { surface: id, item: native.unwrap_or(0), what: Did::Broke { url: "chair.glb".into(), code: 0 } });
        app.settle(std::time::Duration::from_millis(100));
        assert_eq!(seen(&app), (None, false, true, true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bracket_has_two_parts_and_draws() {
        let (p, i) = super::super::demo::bracket();
        let m = Mesh { p: &p, i: &i };
        let marks = Marks { parts: parts(&m), deep: hollows(&m), foot: foot(&m) };
        assert_eq!(marks.parts.len(), i.len() / 3);
        assert_eq!(marks.parts.iter().max(), Some(&1));
        assert!(marks.deep.iter().filter(|d| **d).count() >= 32);
        let s = render(&crate::app::DARK, &m, &Cam::default(), 300., 300., Some(1), &marks);
        assert!(!s.is_empty() && s.len() < i.len() / 3);
    }

    #[test]
    fn a_tile_draws_a_small_mesh_and_falls_back_to_the_box() {
        let (p, i) = super::super::demo::bracket();
        let got = preview_mesh(&serde_json::json!({"size": [80, 120, 30], "mesh": {"positions": p, "indices": i}}));
        assert_eq!(got.1.len(), i.len());
        let boxed = preview_mesh(&serde_json::json!({"size": [80, 120, 30]}));
        assert_eq!(boxed.1.len(), 36);
        let big = preview_mesh(&serde_json::json!({"size": [1, 1, 1], "mesh": {"positions": vec![0.; 40_000], "indices": vec![0; 30]}}));
        assert_eq!(big.1.len(), 36);
        let huge = Mesh3 { positions: vec![0.; FULL * 9 + 3], indices: vec![0, 1, 2] };
        assert!(!drawable(&huge, FULL) && drawable(&Mesh3 { positions: vec![0.; 9], indices: vec![0, 1, 2] }, FULL));
        let many = preview_mesh(&serde_json::json!({"size": [1, 1, 1], "mesh": {"positions": [0., 0., 0.], "indices": vec![0; 12_003]}}));
        assert_eq!(many.1.len(), 36);
        let odd = preview_mesh(&serde_json::json!({"size": [1, 1, 1], "mesh": {"positions": [0., 0., 0., 1., 0., 0.], "indices": [0, 1, 9, 4_000_000_000u32]}}));
        let s = render(&crate::app::DARK, &Mesh { p: &odd.0, i: &odd.1 }, &Cam::default(), 100., 100., None, &Marks::default());
        assert!(s.is_empty());
        let junk = preview_mesh(&serde_json::json!({"size": "x", "mesh": "y"}));
        assert_eq!(junk.1.len(), 36);
    }

    #[test]
    fn planes_beat_centres() {
        let flat = |at: [V3; 3]| {
            let nrm = unit(cross(sub(at[1], at[0]), sub(at[2], at[0])));
            let nrm = if nrm[1] < 0. { [-nrm[0], -nrm[1], -nrm[2]] } else { nrm };
            Flat { depth: at.iter().map(|v| v[1]).sum(), xy: [at[0][0], at[0][2], at[1][0], at[1][2], at[2][0], at[2][2]], at, nrm, lit: 0., deep: false, part: 0 }
        };
        let big = flat([[0., 10., 0.], [100., -10., 0.], [0., 10., 100.]]);
        let small = flat([[60., 0., 1.], [62., 0., 1.], [60., 0., 3.]]);
        assert!(small.depth < big.depth);
        assert_eq!(paint_order(&[small, big], [0., 1., 0.]), vec![1, 0]);
    }

    #[test]
    fn the_server_parts_pick_triangles() {
        let piece = |name: &str, from, to| Piece { name: name.into(), from, to };
        assert_eq!(named(&[piece("Base", 0, 2), piece("Arm", 2, 3)], 3), Some(vec![0, 0, 1]));
        assert_eq!(named(&[piece("Base", 0, 2)], 3), None);
        assert_eq!(named(&[piece("Base", 0, 2), piece("x", 5, 9)], 3), None);
        let (p, i) = super::super::demo::bracket();
        let own = parts(&Mesh { p: &p, i: &i });
        let at = split(&p, &i);
        assert!(own[..at].iter().all(|x| *x == own[0]) && own[at..].iter().all(|x| *x != own[0]));
    }

    #[test]
    fn the_floor_sits_under_the_model_and_has_round_squares() {
        let (p, i) = super::super::demo::bracket();
        let m = Mesh { p: &p, i: &i };
        assert_eq!(step(147.3), 20.);
        assert_eq!((step(1.5), step(38.)), (0.2, 5.));
        assert!((4..12).contains(&foot(&m).len()));
        let (grid, shade) = floor(&m, &foot(&m), &Cam::default(), (390., 523., 104.), true);
        assert!(!grid[0].points.is_empty() && !shade.is_empty());
        assert!(shade.iter().all(|s| s.points.iter().all(|v| v.is_finite())));
        let below = floor(&m, &foot(&m), &Cam { pitch: -30., ..Default::default() }, (390., 523., 104.), true);
        assert!(below.1.is_empty());
        assert!(floor(&Mesh { p: &[], i: &[] }, &[], &Cam::default(), (390., 523., 104.), true).0.is_empty());
    }

    #[test]
    fn cube_faces_point_out() {
        let (mut p, mut i) = (Vec::new(), Vec::new());
        cube(&mut p, &mut i, [0., 0., 0.], [2., 2., 2.]);
        for t in i.chunks(3) {
            let v = |k: u32| [p[k as usize * 3], p[k as usize * 3 + 1], p[k as usize * 3 + 2]];
            let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
            let mid = [(a[0] + b[0] + c[0]) / 3. - 1., (a[1] + b[1] + c[1]) / 3. - 1., (a[2] + b[2] + c[2]) / 3. - 1.];
            assert!(dot(cross(sub(b, a), sub(c, a)), mid) > 0.);
        }
    }

    #[test]
    fn stl_size_and_words() {
        let (p, i) = super::super::demo::bracket();
        let out = stl("Shelf bracket", &p, &i);
        assert_eq!(out.len(), 84 + 50 * (i.len() / 3));
        assert_eq!(sizes(&[80., 120., 30.], "mm"), "120 × 80 × 30 mm");
        assert_eq!(sizes(&[2., 1.5], ""), "2 × 1.5");
    }
}
