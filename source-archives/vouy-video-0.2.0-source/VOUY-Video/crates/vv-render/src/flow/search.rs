//! Dense motion: inverse patch search from coarse to fine, then a smoothing solver on every level.
//! After Kroeger and others, "Fast Optical Flow using Dense Inverse Search", with the refinement of Brox and others.

use super::plane::Plane;
use crate::transitions::kit::wide;
use rayon::prelude::*;

const PATCH: usize = 8;
const STEP: usize = 4;
const AREA: f32 = (PATCH * PATCH) as f32;
/// Pixels repeated around a picture so that patches may hang over the edge.
const PAD: usize = 16;

/// One size of a picture with its slopes.
pub struct Level {
    pub image: Plane,
    gx: Plane,
    gy: Plane,
    padded: Plane,
}

impl Level {
    fn new(image: Plane) -> Level {
        let (gx, gy) = image.slopes();
        let mut padded = Plane::new(image.w + 2 * PAD, image.h + 2 * PAD);
        padded.rows().for_each(|(y, row)| {
            let s = image.row(y.saturating_sub(PAD).min(image.h - 1));
            row[..PAD].fill(s[0]);
            row[PAD..PAD + image.w].copy_from_slice(s);
            row[PAD + image.w..].fill(s[image.w - 1]);
        });
        Level { image, gx, gy, padded }
    }
}

/// Finest size first.
pub struct Pyramid(pub Vec<Level>);

impl Pyramid {
    pub fn new(image: Plane) -> Pyramid {
        let mut levels = vec![Level::new(image)];
        loop {
            let last = &levels.last().unwrap().image;
            if last.w.min(last.h) < 28 {
                return Pyramid(levels);
            }
            let next = last.half();
            levels.push(Level::new(next));
        }
    }
}

/// Motion from `a` to `b` in pixels of the finest level.
pub fn motion(a: &Pyramid, b: &Pyramid) -> (Plane, Plane) {
    let mut flow: Option<(Plane, Plane)> = None;
    for (i, (a, b)) in a.0.iter().zip(&b.0).enumerate().rev() {
        let (w, h) = (a.image.w, a.image.h);
        let start = match &flow {
            Some((u, v)) => (u.grown(w, h, 2.0), v.grown(w, h, 2.0)),
            None => (Plane::new(w, h), Plane::new(w, h)),
        };
        let mut next = if w >= PATCH && h >= PATCH { patches(a, b, &start) } else { start };
        refine(a, b, &mut next, if i == 0 { 3 } else { 4 }, if i == 0 { 6 } else { 8 });
        flow = Some(next);
    }
    flow.unwrap()
}

type Patch = [f32; PATCH * PATCH];

/// Reads a patch at a fractional place in a padded picture.
#[inline(always)]
fn fetch(p: &Plane, x: f32, y: f32, out: &mut Patch) {
    let x = (x + PAD as f32).max(0.0).min((p.w - PATCH - 2) as f32);
    let y = (y + PAD as f32).max(0.0).min((p.h - PATCH - 2) as f32);
    let (xi, yi) = (x as usize, y as usize);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (k00, k01, k10, k11) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy);
    for j in 0..PATCH {
        let a: &[f32; PATCH + 1] = p.d[(yi + j) * p.w + xi..][..PATCH + 1].try_into().unwrap();
        let b: &[f32; PATCH + 1] = p.d[(yi + j + 1) * p.w + xi..][..PATCH + 1].try_into().unwrap();
        let o: &mut [f32; PATCH] = (&mut out[j * PATCH..(j + 1) * PATCH]).try_into().unwrap();
        for i in 0..PATCH {
            o[i] = a[i] * k00 + a[i + 1] * k01 + b[i] * k10 + b[i + 1] * k11;
        }
    }
}

/// Sum over eight lanes, so that the compiler keeps the loop wide.
#[inline(always)]
fn total(f: impl Fn(usize) -> f32) -> f32 {
    let mut s = [0.0f32; PATCH];
    for j in 0..PATCH {
        for (i, s) in s.iter_mut().enumerate() {
            *s += f(j * PATCH + i);
        }
    }
    s.iter().sum()
}

/// Difference between two patches that ignores a change of brightness.
#[inline(always)]
fn cost(a: &Patch, b: &Patch) -> f32 {
    let sum = total(|i| b[i] - a[i]);
    total(|i| (b[i] - a[i]) * (b[i] - a[i])) - sum * sum / AREA
}

struct Template {
    image: Patch,
    gx: Patch,
    gy: Patch,
    /// Inverse of the summed slopes.
    inv: [f32; 3],
}

#[inline(always)]
fn template(a: &Level, x: usize, y: usize) -> Template {
    let copy = |p: &Plane| {
        let mut o = [0.0; PATCH * PATCH];
        for j in 0..PATCH {
            o[j * PATCH..(j + 1) * PATCH].copy_from_slice(&p.d[(y + j) * p.w + x..][..PATCH]);
        }
        o
    };
    let (image, mut gx, mut gy) = (copy(&a.image), copy(&a.gx), copy(&a.gy));
    let (mx, my) = (total(|i| gx[i]) / AREA, total(|i| gy[i]) / AREA);
    gx.iter_mut().for_each(|v| *v -= mx);
    gy.iter_mut().for_each(|v| *v -= my);
    // A little weight on the diagonal keeps flat patches where they are.
    let (xx, xy, yy) = (total(|i| gx[i] * gx[i]) + 24.0, total(|i| gx[i] * gy[i]), total(|i| gy[i] * gy[i]) + 24.0);
    let det = 1.0 / (xx * yy - xy * xy).max(1e-3);
    Template { image, gx, gy, inv: [yy * det, -xy * det, xx * det] }
}

/// Walks a patch downhill from `start`. Returns the best place and its cost.
#[inline(always)]
fn descend(t: &Template, b: &Plane, x: f32, y: f32, start: [f32; 2], first: f32) -> ([f32; 2], f32) {
    let mut p: Patch = [0.0; PATCH * PATCH];
    let (mut at, mut best, mut low) = (start, start, first);
    for round in 0..14 {
        fetch(b, x + at[0], y + at[1], &mut p);
        if round > 0 {
            let c = cost(&t.image, &p);
            if c >= low {
                break;
            }
            (best, low) = (at, c);
        }
        let (sx, sy) = (total(|i| t.gx[i] * (p[i] - t.image[i])), total(|i| t.gy[i] * (p[i] - t.image[i])));
        let step = [t.inv[0] * sx + t.inv[1] * sy, t.inv[1] * sx + t.inv[2] * sy];
        at = [at[0] - step[0], at[1] - step[1]];
        if step[0] * step[0] + step[1] * step[1] < 4e-4 || (at[0] - start[0]).abs().max((at[1] - start[1]).abs()) > PATCH as f32 {
            break;
        }
    }
    (best, low)
}

wide! {
/// Searches one band of patch rows, passing good answers on to neighbours, first forwards and then backwards.
fn band(a: &Level, b: &Level, start: &(Plane, Plane), first: usize, cols: usize, out: &mut [[f32; 2]]) {
    let rows = out.len() / cols;
    let corner = |i: usize, n: usize| (i * STEP).min(n - PATCH);
    let mut costs = vec![0.0f32; out.len()];
    let mut ready: Vec<Template> = Vec::with_capacity(out.len());
    let mut p: Patch = [0.0; PATCH * PATCH];
    for j in 0..rows {
        for i in 0..cols {
            let (x, y) = (corner(i, a.image.w), corner(first + j, a.image.h));
            let t = template(a, x, y);
            let (fx, fy) = (x as f32, y as f32);
            let mid = (y + PATCH / 2) * a.image.w + x + PATCH / 2;
            let n = j * cols + i;
            let mut pick = [start.0.d[mid], start.1.d[mid]];
            fetch(&b.padded, fx + pick[0], fy + pick[1], &mut p);
            let mut low = cost(&t.image, &p);
            for other in [(i > 0).then(|| out[n - 1]), (j > 0).then(|| out[n - cols])].into_iter().flatten() {
                fetch(&b.padded, fx + other[0], fy + other[1], &mut p);
                let c = cost(&t.image, &p);
                if c < low {
                    (pick, low) = (other, c);
                }
            }
            (out[n], costs[n]) = descend(&t, &b.padded, fx, fy, pick, low);
            ready.push(t);
        }
    }
    for j in (0..rows).rev() {
        for i in (0..cols).rev() {
            let n = j * cols + i;
            let (fx, fy) = (corner(i, a.image.w) as f32, corner(first + j, a.image.h) as f32);
            let t = &ready[n];
            let (mut pick, mut low) = (out[n], costs[n]);
            for other in [(i + 1 < cols).then(|| out[n + 1]), (j + 1 < rows).then(|| out[n + cols])].into_iter().flatten() {
                fetch(&b.padded, fx + other[0], fy + other[1], &mut p);
                let c = cost(&t.image, &p);
                if c < low {
                    (pick, low) = (other, c);
                }
            }
            if pick != out[n] {
                (out[n], costs[n]) = descend(t, &b.padded, fx, fy, pick, low);
            }
        }
    }
}
}

wide! {
/// Mixes the patches that cover each pixel of a row, trusting those that match well there.
fn blend_row(a: &Level, b: &Level, y: usize, found: &[[f32; 2]], cols: usize, rows: usize, u: &mut [f32], v: &mut [f32]) {
    let (w, h) = (a.image.w, a.image.h);
    let mut sum = vec![0.0f32; w];
    let image = a.image.row(y);
    let pad = &b.padded;
    let lowest = y.saturating_sub(PATCH - 1).div_ceil(STEP).min(rows - 1);
    for j in lowest.saturating_sub(1)..rows {
        let top = (j * STEP).min(h - PATCH);
        if top > y {
            break;
        }
        if top + PATCH <= y {
            continue;
        }
        for i in 0..cols {
            let x = (i * STEP).min(w - PATCH);
            let [fu, fv] = found[j * cols + i];
            let px = (x as f32 + fu + PAD as f32).max(0.0).min((pad.w - PATCH - 2) as f32);
            let py = (y as f32 + fv + PAD as f32).max(0.0).min((pad.h - 2) as f32);
            let (xi, yi) = (px as usize, py as usize);
            let (fx, fy) = (px - xi as f32, py - yi as f32);
            let r0: &[f32; PATCH + 1] = pad.d[yi * pad.w + xi..][..PATCH + 1].try_into().unwrap();
            let r1: &[f32; PATCH + 1] = pad.d[(yi + 1) * pad.w + xi..][..PATCH + 1].try_into().unwrap();
            let im: &[f32; PATCH] = image[x..x + PATCH].try_into().unwrap();
            let mut k = [0.0f32; PATCH];
            for n in 0..PATCH {
                let top = r0[n] + (r0[n + 1] - r0[n]) * fx;
                let low = r1[n] + (r1[n + 1] - r1[n]) * fx;
                k[n] = 1.0 / (top + (low - top) * fy - im[n]).abs().max(1.0);
            }
            let (su, sv, ss) = (&mut u[x..x + PATCH], &mut v[x..x + PATCH], &mut sum[x..x + PATCH]);
            for n in 0..PATCH {
                su[n] += fu * k[n];
                sv[n] += fv * k[n];
                ss[n] += k[n];
            }
        }
    }
    for x in 0..w {
        let k = 1.0 / sum[x].max(1e-6);
        u[x] *= k;
        v[x] *= k;
    }
}
}

fn patches(a: &Level, b: &Level, start: &(Plane, Plane)) -> (Plane, Plane) {
    let (w, h) = (a.image.w, a.image.h);
    let (cols, rows) = ((w - PATCH).div_ceil(STEP) + 1, (h - PATCH).div_ceil(STEP) + 1);
    let mut found = vec![[0.0f32; 2]; cols * rows];
    // Bands of a fixed height give the same answer on any number of cores.
    const BAND: usize = 6;
    found.par_chunks_mut(cols * BAND).enumerate().for_each(|(i, out)| band(a, b, start, i * BAND, cols, out));
    let (mut u, mut v) = (Plane::new(w, h), Plane::new(w, h));
    u.rows().zip(v.rows()).for_each(|((y, u), (_, v))| blend_row(a, b, y, &found, cols, rows, u, v));
    (u, v)
}

/// Numbers of one half of a checkerboard, packed so that neighbours of a pixel all sit in the other half.
/// Column `i` of row `y` holds pixel `2 i + (y + colour) % 2`, one column in from the border.
struct Half {
    stride: usize,
    d: Vec<f32>,
}

impl Half {
    fn new(w: usize, h: usize) -> Half {
        let stride = w.div_ceil(2) + 2;
        Half { stride, d: vec![0.0; stride * (h + 2)] }
    }

    fn row(&self, y: usize) -> &[f32] {
        &self.d[(y + 1) * self.stride..(y + 2) * self.stride]
    }
}

/// Weights of the equations of one checkerboard half: left, right, up, down, then the data terms.
struct Terms {
    stride: usize,
    /// Nine numbers per pixel, stored as nine runs per row.
    d: Vec<f32>,
}

const TERMS: usize = 9;

wide! {
fn warp_row(b: &Level, y: usize, u: &[f32], v: &[f32], image: &mut [f32], gx: &mut [f32], gy: &mut [f32]) {
    let (w, h) = (b.image.w, b.image.h);
    for x in 0..w {
        let fx = (x as f32 + u[x]).max(0.0).min((w - 1) as f32);
        let fy = (y as f32 + v[x]).max(0.0).min((h - 1) as f32);
        let (xi, yi) = ((fx as usize).min(w - 2), (fy as usize).min(h - 2));
        let (fx, fy) = (fx - xi as f32, fy - yi as f32);
        let n = yi * w + xi;
        let k = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
        let read = |p: &Plane| {
            let (a, b) = (&p.d[n..n + 2], &p.d[n + w..n + w + 2]);
            a[0] * k[0] + a[1] * k[1] + b[0] * k[2] + b[1] * k[3]
        };
        image[x] = read(&b.image);
        gx[x] = read(&b.gx);
        gy[x] = read(&b.gy);
    }
}
}

/// Pulls the flow towards brightness and slope matches while keeping it smooth, except where it changes sharply.
fn refine(a: &Level, b: &Level, flow: &mut (Plane, Plane), rounds: usize, sweeps: usize) {
    const SMOOTH: f32 = 14.0;
    const BRIGHT: f32 = 5.0;
    const SLOPE: f32 = 10.0;
    const EASY: f32 = 1e-3;
    let (w, h) = (a.image.w, a.image.h);
    if w < 4 || h < 4 {
        return;
    }
    let (mut wi, mut wx, mut wy) = (Plane::new(w, h), Plane::new(w, h), Plane::new(w, h));
    let mut stiff = Plane::new(w, h);
    let half = w.div_ceil(2);
    for _ in 0..rounds {
        let (u, v) = &*flow;
        wi.rows().zip(wx.rows()).zip(wy.rows()).for_each(|(((y, i), (_, gx)), (_, gy))| warp_row(b, y, u.row(y), v.row(y), i, gx, gy));
        stiff.rows().for_each(|(y, row)| {
            let (up, dn) = (y.saturating_sub(1), (y + 1).min(h - 1));
            let (u0, u1, u2, v0, v1, v2) = (u.row(up), u.row(y), u.row(dn), v.row(up), v.row(y), v.row(dn));
            for x in 0..w {
                let (l, r) = (x.saturating_sub(1), (x + 1).min(w - 1));
                let (ux, uy, vx, vy) = ((u1[r] - u1[l]) * 0.5, (u2[x] - u0[x]) * 0.5, (v1[r] - v1[l]) * 0.5, (v2[x] - v0[x]) * 0.5);
                row[x] = SMOOTH / (ux * ux + uy * uy + vx * vx + vy * vy + EASY).sqrt();
            }
        });
        // Slopes of the slopes, shared by both pictures.
        let mix = |p: &Plane, q: &Plane| {
            let mut m = Plane::new(w, h);
            m.rows().for_each(|(y, row)| row.iter_mut().zip(p.row(y)).zip(q.row(y)).for_each(|((o, a), b)| *o = (a + b) * 0.5));
            m
        };
        let (mx, my) = (mix(&a.gx, &wx), mix(&a.gy, &wy));
        let build = |colour: usize| {
            let stride = half;
            let mut t = Terms { stride, d: vec![0.0; stride * TERMS * h] };
            t.d.par_chunks_mut(stride * TERMS).enumerate().for_each(|(y, out)| {
                let p = (y + colour) & 1;
                let (up, dn) = (y.saturating_sub(1), (y + 1).min(h - 1));
                let (s0, s1, s2) = (stiff.row(up), stiff.row(y), stiff.row(dn));
                let (ur, vr) = (u.row(y), v.row(y));
                for i in 0..half {
                    let x = 2 * i + p;
                    let mut set = |n: usize, v: f32| out[n * stride + i] = v;
                    if x >= w {
                        set(4, 1.0);
                        set(6, 1.0);
                        continue;
                    }
                    let s = s1[x];
                    set(0, if x > 0 { (s + s1[x - 1]) * 0.5 } else { 0.0 });
                    set(1, if x + 1 < w { (s + s1[x + 1]) * 0.5 } else { 0.0 });
                    set(2, if y > 0 { (s + s0[x]) * 0.5 } else { 0.0 });
                    set(3, if y + 1 < h { (s + s2[x]) * 0.5 } else { 0.0 });
                    let n = y * w + x;
                    let (l, r) = (x.saturating_sub(1), (x + 1).min(w - 1));
                    let (gx, gy, gt) = (mx.d[n], my.d[n], wi.d[n] - a.image.d[n]);
                    let xx = (mx.d[y * w + r] - mx.d[y * w + l]) * 0.5;
                    let xy = (mx.d[dn * w + x] - mx.d[up * w + x]) * 0.5;
                    let yy = (my.d[dn * w + x] - my.d[up * w + x]) * 0.5;
                    let (xt, yt) = (wx.d[n] - a.gx.d[n], wy.d[n] - a.gy.d[n]);
                    // Dividing by the slope makes strong and weak edges count alike.
                    let n0 = 1.0 / (gx * gx + gy * gy + 0.01);
                    let kb = BRIGHT * n0 / (gt * gt * n0 + EASY).sqrt();
                    let (n1, n2) = (1.0 / (xx * xx + xy * xy + 0.01), 1.0 / (xy * xy + yy * yy + 0.01));
                    let ks = SLOPE / (xt * xt * n1 + yt * yt * n2 + EASY).sqrt();
                    let (k1, k2) = (ks * n1, ks * n2);
                    let a11 = kb * gx * gx + k1 * xx * xx + k2 * xy * xy;
                    let a12 = kb * gx * gy + k1 * xx * xy + k2 * xy * yy;
                    let a22 = kb * gy * gy + k1 * xy * xy + k2 * yy * yy;
                    let b1 = -(kb * gx * gt + k1 * xx * xt + k2 * xy * yt);
                    let b2 = -(kb * gy * gt + k1 * xy * xt + k2 * yy * yt);
                    set(4, a11 + 1e-6);
                    set(5, a12);
                    set(6, a22 + 1e-6);
                    set(7, b1 + a11 * ur[x] + a12 * vr[x]);
                    set(8, b2 + a12 * ur[x] + a22 * vr[x]);
                }
            });
            t
        };
        let terms = [build(0), build(1)];
        let pack = |f: &Plane, colour: usize| {
            let mut o = Half::new(w, h);
            for y in 0..h {
                let (p, row) = ((y + colour) & 1, f.row(y));
                let s = (y + 1) * o.stride + 1;
                for i in 0..half {
                    o.d[s + i] = row[(2 * i + p).min(w - 1)];
                }
            }
            o
        };
        let mut us = [pack(u, 0), pack(u, 1)];
        let mut vs = [pack(v, 0), pack(v, 1)];
        for _ in 0..sweeps {
            for colour in 0..2 {
                let [u0, u1] = &mut us;
                let [v0, v1] = &mut vs;
                let (uc, uo, vc, vo) = if colour == 0 { (u0, &*u1, v0, &*v1) } else { (u1, &*u0, v1, &*v0) };
                let stride = uc.stride;
                let t = &terms[colour];
                uc.d[stride..stride * (h + 1)]
                    .par_chunks_mut(stride)
                    .zip(vc.d[stride..stride * (h + 1)].par_chunks_mut(stride))
                    .enumerate()
                    .with_min_len(16)
                    .for_each(|(y, (ur, vr))| {
                        let p = (y + colour) & 1;
                        let t = &t.d[y * t.stride * TERMS..(y + 1) * t.stride * TERMS];
                        relax(p, t, [uo.row(y), above(uo, y), below(uo, y)], [vo.row(y), above(vo, y), below(vo, y)], ur, vr);
                    });
            }
        }
        let unpack = |f: &mut Plane, o: &[Half; 2]| {
            f.rows().for_each(|(y, row)| {
                for (x, v) in row.iter_mut().enumerate() {
                    *v = o[(x + y) & 1].row(y)[x / 2 + 1];
                }
            });
        };
        unpack(&mut flow.0, &us);
        unpack(&mut flow.1, &vs);
    }
}

fn above(o: &Half, y: usize) -> &[f32] {
    &o.d[y * o.stride..(y + 1) * o.stride]
}

fn below(o: &Half, y: usize) -> &[f32] {
    &o.d[(y + 2) * o.stride..(y + 3) * o.stride]
}

wide! {
/// One over-relaxed step for a row of one checkerboard half. `u` and `v` hold the other half: this row, the one above and the one below.
fn relax(p: usize, t: &[f32], u: [&[f32]; 3], v: [&[f32]; 3], ur: &mut [f32], vr: &mut [f32]) {
    const OMEGA: f32 = 1.6;
    let n = t.len() / TERMS;
    let term = |i: usize| &t[i * n..(i + 1) * n];
    let (wl, wr, wu, wd, a11, a12, a22, b1, b2) = (term(0), term(1), term(2), term(3), term(4), term(5), term(6), term(7), term(8));
    // With p = 1 the left neighbour has the same column in the other half, otherwise the right one has.
    let (l, r) = if p == 1 { (1, 2) } else { (0, 1) };
    let (ul, ue, uu, ud) = (&u[0][l..][..n], &u[0][r..][..n], &u[1][1..][..n], &u[2][1..][..n]);
    let (vl, ve, vu, vd) = (&v[0][l..][..n], &v[0][r..][..n], &v[1][1..][..n], &v[2][1..][..n]);
    let (ur, vr) = (&mut ur[1..][..n], &mut vr[1..][..n]);
    for i in 0..n {
        let s = wl[i] + wr[i] + wu[i] + wd[i];
        let su = wl[i] * ul[i] + wr[i] * ue[i] + wu[i] * uu[i] + wd[i] * ud[i];
        let sv = wl[i] * vl[i] + wr[i] * ve[i] + wu[i] * vu[i] + wd[i] * vd[i];
        let nu = (b1[i] + su - a12[i] * vr[i]) / (a11[i] + s);
        ur[i] += OMEGA * (nu - ur[i]);
        let nv = (b2[i] + sv - a12[i] * ur[i]) / (a22[i] + s);
        vr[i] += OMEGA * (nv - vr[i]);
    }
}
}
