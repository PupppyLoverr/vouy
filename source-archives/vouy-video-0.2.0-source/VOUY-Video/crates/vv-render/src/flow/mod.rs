//! Dense optical flow for smooth slow motion and morphing cuts.

pub(crate) mod plane;
mod search;

use crate::transitions::kit::{Tex, lerp, smooth, wide};
use crate::transitions::simd::V;
use parking_lot::Mutex;
use plane::Plane;
use rayon::prelude::*;
use search::Pyramid;
use std::sync::Arc;
use vv_frame::{Frame, Px};

/// Motion per pixel, in pixels of the frame it was made for.
pub struct Flow {
    pub width: usize,
    pub height: usize,
    pub motion: Vec<[f32; 2]>,
}

/// Longest side of the picture that motion is searched on.
const WORK: usize = 640;

/// Motion between two frames in both directions, at reduced size and in pixels of that size.
struct Pair {
    step: usize,
    there: (Plane, Plane),
    back: (Plane, Plane),
    /// How likely a pixel of each frame is to be hidden in the other one, 0 to 1.
    hidden: [Plane; 2],
    /// Share of the picture whose motion agrees in both directions.
    trust: f32,
}

/// The last few pairs. Slow motion asks for several pictures between the same two frames.
static RECENT: Mutex<Vec<([u64; 2], Arc<Pair>)>> = Mutex::new(vec![]);

fn fingerprint(p: &Plane) -> u64 {
    p.d.iter().fold(p.w as u64, |h, v| (h.rotate_left(23) ^ v.to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

fn pair(a: &Frame, b: &Frame) -> Arc<Pair> {
    let step = (a.width().max(a.height()) as f32 / WORK as f32).round().max(1.0) as usize;
    let (la, lb) = rayon::join(|| Plane::luma(a, step), || Plane::luma(b, step));
    let key = [fingerprint(&la), fingerprint(&lb)];
    {
        let mut recent = RECENT.lock();
        if let Some(i) = recent.iter().position(|r| r.0 == key) {
            let hit = recent.remove(i);
            let pair = hit.1.clone();
            recent.push(hit);
            return pair;
        }
    }
    let (pa, pb) = rayon::join(|| Pyramid::new(la), || Pyramid::new(lb));
    let (there, back) = rayon::join(|| search::motion(&pa, &pb), || search::motion(&pb, &pa));
    let (ha, hb) = (hidden(&there, &back), hidden(&back, &there));
    let sure = |h: &Plane| h.d.iter().filter(|v| **v < 0.5).count() as f32 / h.d.len() as f32;
    let trust = sure(&ha).min(sure(&hb));
    let pair = Arc::new(Pair { step, there, back, hidden: [ha.soft(), hb.soft()], trust });
    let mut recent = RECENT.lock();
    if recent.len() >= 4 {
        recent.remove(0);
    }
    recent.push((key, pair.clone()));
    pair
}

/// Follows the motion out and back again. Pixels that do not return were covered or have left the frame.
fn hidden(there: &(Plane, Plane), back: &(Plane, Plane)) -> Plane {
    let (u, v) = there;
    let mut out = Plane::new(u.w, u.h);
    out.rows().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (fu, fv) = (u.row(y)[x], v.row(y)[x]);
            let (tx, ty) = (x as f32 + fu, y as f32 + fv);
            let (bu, bv) = (back.0.at(tx, ty), back.1.at(tx, ty));
            let miss = (fu + bu).powi(2) + (fv + bv).powi(2);
            let allow = 0.02 * (fu * fu + fv * fv + bu * bu + bv * bv) + 0.5;
            *o = smooth(0.6, 1.6, miss / allow);
        }
    });
    out
}

/// Motion from `a` to `b`.
pub fn between(a: &Frame, b: &Frame) -> Flow {
    let (width, height) = a.size();
    let sized;
    let b = if b.size() == a.size() {
        b
    } else {
        sized = b.resized(width, height);
        &sized
    };
    let p = pair(a, b);
    let k = p.step as f32;
    let mut motion = vec![[0.0; 2]; width * height];
    motion.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        let v = (y as f32 + 0.5) / k - 0.5;
        for (x, o) in row.iter_mut().enumerate() {
            let u = (x as f32 + 0.5) / k - 0.5;
            *o = [p.there.0.at(u, v) * k, p.there.1.at(u, v) * k];
        }
    });
    Flow { width, height, motion }
}

/// The picture at `t` between two frames, 0 to 1. Handles covered and uncovered areas.
///
/// Across a cut, where nothing matches, it gives the nearer frame instead of a smear.
pub fn interpolate(a: &Frame, b: &Frame, t: f32) -> Frame {
    if t.is_nan() || t <= 0.0 || a.size() != b.size() {
        return a.clone();
    }
    if t >= 1.0 {
        return b.clone();
    }
    if a.width().min(a.height()) < 16 {
        return if t < 0.5 { a.clone() } else { b.clone() };
    }
    let p = pair(a, b);
    if p.trust < 0.25 {
        return if t < 0.5 { a.clone() } else { b.clone() };
    }
    let mid = Middle::new(&p, t);
    draw(a, b, &mid, p.step, false)
}

/// Motion and visibility seen from a moment between two frames, at reduced size.
struct Middle {
    u: Plane,
    v: Plane,
    /// Share of the second frame.
    k: Plane,
    t: f32,
}

impl Middle {
    fn new(p: &Pair, t: f32) -> Middle {
        let (w, h) = (p.there.0.w, p.there.0.h);
        // Every pixel throws its motion to where it is at time t. Pixels known to be hidden in the other frame weigh little,
        // so things in front win over what they cover.
        let throw = |flow: &(Plane, Plane), hidden: &Plane, part: f32, sign: f32| {
            let mut sum = vec![[0.0f32; 3]; w * h];
            for y in 0..h {
                let (u, v, hide) = (flow.0.row(y), flow.1.row(y), hidden.row(y));
                for x in 0..w {
                    let (tx, ty) = (x as f32 + u[x] * part, y as f32 + v[x] * part);
                    if tx <= -1.0 || ty <= -1.0 || tx >= w as f32 || ty >= h as f32 {
                        continue;
                    }
                    let (x0, y0) = (tx.floor(), ty.floor());
                    let (fx, fy) = (tx - x0, ty - y0);
                    let weight = 0.004 + (1.0 - hide[x]) * (1.0 - hide[x]);
                    for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                        let (px, py) = (x0 as i32 + dx, y0 as i32 + dy);
                        if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                            let o = &mut sum[py as usize * w + px as usize];
                            let k = k * weight;
                            o[0] += u[x] * sign * k;
                            o[1] += v[x] * sign * k;
                            o[2] += k;
                        }
                    }
                }
            }
            sum
        };
        let (sa, sb) = rayon::join(|| throw(&p.there, &p.hidden[0], t, 1.0), || throw(&p.back, &p.hidden[1], 1.0 - t, -1.0));
        let sum: Vec<[f32; 3]> = sa.iter().zip(&sb).map(|(a, b)| [a[0] + b[0], a[1] + b[1], a[2] + b[2]]).collect();
        let (u, v) = fill(sum, w, h);
        let (u, v) = (u.soft(), v.soft());
        let mut k = Plane::new(w, h);
        k.rows().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let (fu, fv) = (u.row(y)[x], v.row(y)[x]);
                let (ax, ay) = (x as f32 - t * fu, y as f32 - t * fv);
                let (bx, by) = (x as f32 + (1.0 - t) * fu, y as f32 + (1.0 - t) * fv);
                // A place that only one frame shows is taken from that frame alone.
                let only_a = p.hidden[0].at(ax, ay).max(outside(bx, by, w, h));
                let only_b = p.hidden[1].at(bx, by).max(outside(ax, ay, w, h));
                let (ka, kb) = ((1.0 - t) * (1.0 - only_b) + 1e-3 * (1.0 - t), t * (1.0 - only_a) + 1e-3 * t);
                *o = kb / (ka + kb);
            }
        });
        Middle { u, v, k: k.soft(), t }
    }
}

/// 1 for places outside the picture, 0 inside, with a short ramp.
fn outside(x: f32, y: f32, w: usize, h: usize) -> f32 {
    let d = (-x).max(x - (w - 1) as f32).max(-y).max(y - (h - 1) as f32);
    d.clamp(0.0, 1.0)
}

/// Closes gaps from their surroundings, by shrinking until they are gone and growing back.
fn fill(sum: Vec<[f32; 3]>, w: usize, h: usize) -> (Plane, Plane) {
    let mut levels = vec![(sum, w, h)];
    loop {
        let (s, w, h) = levels.last().unwrap();
        let (w, h) = (*w, *h);
        if w.min(h) <= 2 {
            break;
        }
        let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
        let mut n = vec![[0.0f32; 3]; nw * nh];
        for (i, o) in n.iter_mut().enumerate() {
            let (x, y) = (i % nw * 2, i / nw * 2);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = s[(y + dy).min(h - 1) * w + (x + dx).min(w - 1)];
                // One loud pixel must not count for more than a full one.
                let k = p[2].min(1.0) / p[2].max(1e-9);
                (0..3).for_each(|c| o[c] += p[c] * k);
            }
        }
        levels.push((n, nw, nh));
    }
    let (s, lw, lh) = levels.pop().unwrap();
    let get = |s: &[[f32; 3]], i: usize| [s[i][0] / s[i][2].max(1e-9), s[i][1] / s[i][2].max(1e-9)];
    let mut done: Vec<[f32; 2]> = (0..s.len()).map(|i| get(&s, i)).collect();
    let (mut dw, mut dh) = (lw, lh);
    while let Some((s, w, h)) = levels.pop() {
        let mut next = vec![[0.0f32; 2]; w * h];
        next.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let v = ((y as f32 + 0.5) * 0.5 - 0.5).clamp(0.0, (dh - 1) as f32);
            let (y0, fy) = (v as usize, v.fract());
            let y1 = (y0 + 1).min(dh - 1);
            for (x, o) in row.iter_mut().enumerate() {
                let p = s[y * w + x];
                let k = (p[2] * 4.0).min(1.0);
                if k >= 1.0 {
                    *o = [p[0] / p[2], p[1] / p[2]];
                    continue;
                }
                let u = ((x as f32 + 0.5) * 0.5 - 0.5).clamp(0.0, (dw - 1) as f32);
                let (x0, fx) = (u as usize, u.fract());
                let x1 = (x0 + 1).min(dw - 1);
                for c in 0..2 {
                    let up = lerp(lerp(done[y0 * dw + x0][c], done[y0 * dw + x1][c], fx), lerp(done[y1 * dw + x0][c], done[y1 * dw + x1][c], fx), fy);
                    o[c] = lerp(up, p[c] / p[2].max(1e-9), k);
                }
            }
        });
        (done, dw, dh) = (next, w, h);
    }
    let plane = |c: usize| Plane { w, h, d: done.iter().map(|p| p[c]).collect() };
    (plane(0), plane(1))
}

/// Sharp reads between pixels, so that pictures in between do not look softer than the frames around them.
struct Cubic<'a> {
    px: &'a [Px],
    w: usize,
    h: usize,
}

#[inline(always)]
fn weights(f: f32) -> [f32; 4] {
    let (f2, f3) = (f * f, f * f * f);
    [-0.5 * f3 + f2 - 0.5 * f, 1.5 * f3 - 2.5 * f2 + 1.0, -1.5 * f3 + 2.0 * f2 + 0.5 * f, 0.5 * f3 - 0.5 * f2]
}

impl Cubic<'_> {
    /// Catmull-Rom value at a place where whole numbers are pixel centres.
    #[inline(always)]
    fn at(&self, x: f32, y: f32) -> V {
        let x = x.max(0.0).min((self.w - 1) as f32);
        let y = y.max(0.0).min((self.h - 1) as f32);
        let (xi, yi) = (x as usize, y as usize);
        let (kx, ky) = (weights(x - xi as f32), weights(y - yi as f32));
        let mut sum = V::zero();
        if xi >= 1 && yi >= 1 && xi + 2 < self.w && yi + 2 < self.h {
            for (j, k) in ky.iter().enumerate() {
                let r: &[Px; 4] = self.px[(yi + j - 1) * self.w + xi - 1..][..4].try_into().unwrap();
                sum += (V::new(&r[0]) * kx[0] + V::new(&r[1]) * kx[1] + V::new(&r[2]) * kx[2] + V::new(&r[3]) * kx[3]) * *k;
            }
        } else {
            for (j, k) in ky.iter().enumerate() {
                let row = (yi + j).saturating_sub(1).min(self.h - 1) * self.w;
                for (i, kx) in kx.iter().enumerate() {
                    sum += V::new(&self.px[row + (xi + i).saturating_sub(1).min(self.w - 1)]) * (kx * k);
                }
            }
        }
        // Overshoot must not turn negative or make alpha pass 1.
        sum.max(V::zero())
    }
}

/// One row of a reduced plane at full size.
fn grow_row(p: &Plane, y: usize, step: usize, gain: f32, out: &mut [f32]) {
    let k = 1.0 / step as f32;
    let v = ((y as f32 + 0.5) * k - 0.5).clamp(0.0, (p.h - 1) as f32);
    let (yi, fy) = (v as usize, v.fract());
    let (a, b) = (p.row(yi), p.row((yi + 1).min(p.h - 1)));
    for (x, o) in out.iter_mut().enumerate() {
        let u = ((x as f32 + 0.5) * k - 0.5).max(0.0).min((p.w - 1) as f32);
        let xi = u as usize;
        let fx = u - xi as f32;
        let x1 = (xi + 1).min(p.w - 1);
        let (l, r) = (a[xi] + (b[xi] - a[xi]) * fy, a[x1] + (b[x1] - a[x1]) * fy);
        *o = (l + (r - l) * fx) * gain;
    }
}

wide! {
fn draw(a: &Frame, b: &Frame, m: &Middle, step: usize, quick: bool) -> Frame {
    let (w, h) = a.size();
    let (ca, cb) = (Cubic { px: a.pixels(), w, h }, Cubic { px: b.pixels(), w, h });
    let (la, lb) = (Tex::new(a), Tex::new(b));
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each_init(
        || (vec![0.0f32; w], vec![0.0f32; w], vec![0.0f32; w]),
        |(u, v, k), (y, row)| {
            grow_row(&m.u, y, step, step as f32, u);
            grow_row(&m.v, y, step, step as f32, v);
            grow_row(&m.k, y, step, 1.0, k);
            let fy = y as f32;
            for (x, o) in row.iter_mut().enumerate() {
                let fx = x as f32;
                let k = k[x];
                let mut p = V::zero();
                if k < 0.998 {
                    let (sx, sy) = (fx - m.t * u[x], fy - m.t * v[x]);
                    p = if quick { la.clamp(sx + 0.5, sy + 0.5) } else { ca.at(sx, sy) };
                }
                if k > 0.002 {
                    let (sx, sy) = (fx + (1.0 - m.t) * u[x], fy + (1.0 - m.t) * v[x]);
                    let q = if quick { lb.clamp(sx + 0.5, sy + 0.5) } else { cb.at(sx, sy) };
                    p = if k < 0.998 { p.lerp(q, k) } else { q };
                }
                *o = p.px();
                o[3] = o[3].min(1.0);
            }
        },
    );
    out
}
}

/// One movement per block, in full size pixels, for the smear transition.
pub(crate) fn coarse(a: &Frame, b: &Frame, cols: usize, rows: usize) -> Vec<[f32; 2]> {
    if a.width().min(a.height()) < 16 {
        return vec![[0.0; 2]; cols * rows];
    }
    let p = pair(a, b);
    let (w, h) = (p.there.0.w, p.there.0.h);
    (0..cols * rows)
        .map(|i| {
            let (x, y) = (i % cols, i / cols);
            let at = |c: usize, n: usize, size: usize| (c * size / n)..((c + 1) * size / n).max(c * size / n + 1).min(size.max(1));
            let (mut s, mut n) = ([0.0f32; 2], 0.0);
            for j in at(y, rows, h) {
                for i in at(x, cols, w) {
                    s[0] += p.there.0.row(j)[i];
                    s[1] += p.there.1.row(j)[i];
                    n += 1.0;
                }
            }
            s.map(|v| v / f32::max(n, 1.0) * p.step as f32)
        })
        .collect()
}

/// Bends each picture along the movement between them while they cross-fade. Shots that match move like slow motion;
/// shots that do not match get a slow, wide bend.
pub(crate) fn morph(a: &Frame, b: &Frame, t: f32, quick: bool) -> Frame {
    if a.width().min(a.height()) < 16 {
        return if t < 0.5 { a.clone() } else { b.clone() };
    }
    let p = pair(a, b);
    let mut mid = Middle::new(&p, t);
    let (w, h) = (mid.u.w, mid.u.h);
    // Where the two directions disagree the motion is a guess. There the wide average of the sure parts takes over.
    let sure = 1.0 - smooth(0.35, 0.75, p.trust);
    let limit = 0.16 * w.max(h) as f32;
    let mut sum = vec![[0.0f32; 3]; w * h];
    sum.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (fu, fv) = (mid.u.row(y)[x], mid.v.row(y)[x]);
            let (ax, ay) = (x as f32 - t * fu, y as f32 - t * fv);
            let k = (1.0 - p.hidden[0].at(ax, ay)).powi(2) * smooth(1.5, 0.7, fu.hypot(fv) / limit) + 0.02;
            *o = [fu * k, fv * k, k];
        }
    });
    let wide_u = spread(&sum, w, h, 0.05 * h as f32);
    let doubt = |x: usize, y: usize| {
        let s = sum[y * w + x][2].min(1.0);
        lerp(1.0 - s, 1.0, sure)
    };
    for y in 0..h {
        for x in 0..w {
            let n = y * w + x;
            let k = doubt(x, y);
            let s = wide_u[n];
            mid.u.d[n] = lerp(mid.u.d[n], s[0], k);
            mid.v.d[n] = lerp(mid.v.d[n], s[1], k);
            // A short fade keeps the moment brief in which both faces show.
            let fade = smooth(0.28, 0.72, t);
            mid.k.d[n] = lerp(mid.k.d[n], fade, lerp(0.75, 1.0, k));
        }
    }
    draw(a, b, &mid, p.step, quick)
}

/// Weighted average over a wide area, with three box blurs each way.
fn spread(sum: &[[f32; 3]], w: usize, h: usize, radius: f32) -> Vec<[f32; 2]> {
    let r = (radius as usize).max(1);
    let mut cur = sum.to_vec();
    let line = |src: &dyn Fn(usize) -> [f32; 3], n: usize, out: &mut dyn FnMut(usize, [f32; 3])| {
        let mut s = [0.0f32; 3];
        let get = |i: i64| src(i.clamp(0, n as i64 - 1) as usize);
        for i in -(r as i64)..=r as i64 {
            let p = get(i);
            (0..3).for_each(|c| s[c] += p[c]);
        }
        for i in 0..n {
            out(i, s.map(|v| v / (2 * r + 1) as f32));
            let (p, q) = (get(i as i64 + r as i64 + 1), get(i as i64 - r as i64));
            (0..3).for_each(|c| s[c] += p[c] - q[c]);
        }
    };
    for _ in 0..3 {
        let src = cur.clone();
        cur.par_chunks_mut(w).enumerate().for_each(|(y, row)| line(&|x| src[y * w + x], w, &mut |x, v| row[x] = v));
        // Columns are blurred in a turned copy.
        let src = cur.clone();
        let mut turned = vec![[0.0f32; 3]; w * h];
        turned.par_chunks_mut(h).enumerate().for_each(|(x, col)| line(&|y| src[y * w + x], h, &mut |y, v| col[y] = v));
        cur.par_chunks_mut(w).enumerate().for_each(|(y, row)| row.iter_mut().enumerate().for_each(|(x, o)| *o = turned[x * h + y]));
    }
    cur.iter().map(|s| [s[0] / s[2].max(1e-6), s[1] / s[2].max(1e-6)]).collect()
}
