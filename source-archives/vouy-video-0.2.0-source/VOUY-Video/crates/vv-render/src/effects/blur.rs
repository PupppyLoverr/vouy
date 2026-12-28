//! Blur and sharpen.

use super::EffectContext;
use super::simd::V;
use super::util::*;
use rayon::prelude::*;
use vv_frame::{Frame, Px, luma};

/// Floats handled at once, so the working set stays in the fastest cache.
const BLOCK: usize = 2048;

/// Centre weight first, then one side of the bell.
fn bell(sigma: f32) -> Vec<f32> {
    let r = (sigma * 3.0).ceil().max(1.0) as usize;
    // Averaging over the width of a pixel widens the bell a little, which is taken off first.
    let sigma = (sigma * sigma - 0.08 * smooth(0.7, 1.4, sigma)).sqrt();
    let at = |i: usize| (0..5).map(|k| i as f32 + (k as f32 - 2.0) * 0.2).map(|x| (-x * x / (2.0 * sigma * sigma)).exp()).sum::<f32>();
    let mut k: Vec<f32> = (0..=r).map(at).collect();
    let sum = k[0] + 2.0 * k[1..].iter().sum::<f32>();
    k.iter_mut().for_each(|v| *v /= sum);
    k
}

#[inline]
fn add_pair(out: &mut [f32], a: &[f32], b: &[f32], k: f32) {
    for ((o, a), b) in out.iter_mut().zip(a).zip(b) {
        *o += (a + b) * k;
    }
}

#[inline]
fn add_pairs(out: &mut [f32], a: [&[f32]; 4], k: [f32; 2]) {
    for ((((o, a0), a1), a2), a3) in out.iter_mut().zip(a[0]).zip(a[1]).zip(a[2]).zip(a[3]) {
        *o += (a0 + a1) * k[0] + (a2 + a3) * k[1];
    }
}

/// Applies a symmetric kernel given a way to read a shifted row.
fn weigh<'a>(out: &mut [f32], k: &[f32], centre: &[f32], at: impl Fn(isize) -> &'a [f32]) {
    out.iter_mut().zip(centre).for_each(|(o, c)| *o = c * k[0]);
    let mut j = 1;
    while j + 1 < k.len() {
        let i = j as isize;
        add_pairs(out, [at(-i), at(i), at(-i - 1), at(i + 1)], [k[j], k[j + 1]]);
        j += 2;
    }
    if j < k.len() {
        add_pair(out, at(-(j as isize)), at(j as isize), k[j]);
    }
}

fn across<const N: usize>(src: &[f32], w: usize, h: usize, sigma: f32, edge: Edge) -> Buf<N> {
    let k = bell(sigma);
    let r = k.len() - 1;
    let n = w * N;
    let mut out = Buf::<N>::raw(w, h);
    out.flat_mut().par_chunks_mut(n).enumerate().for_each_init(
        || vec![0.0f32; n + 2 * r * N],
        |pad, (y, row)| {
            let s = &src[y * n..(y + 1) * n];
            pad[r * N..r * N + n].copy_from_slice(s);
            for i in 0..r * N {
                pad[i] = if edge == Edge::Clear { 0.0 } else { s[i % N] };
                pad[r * N + n + i] = if edge == Edge::Clear { 0.0 } else { s[n - N + i % N] };
            }
            for (b, out) in row.chunks_mut(BLOCK).enumerate() {
                let base = (r * N + b * BLOCK) as isize;
                let len = out.len();
                let at = |i: isize| {
                    let s = (base + i * N as isize) as usize;
                    &pad[s..s + len]
                };
                weigh(out, &k, at(0), at);
            }
        },
    );
    out
}

fn along<const N: usize>(src: &[f32], w: usize, h: usize, sigma: f32, edge: Edge) -> Buf<N> {
    let k = bell(sigma);
    let n = w * N;
    let none = vec![0.0f32; n];
    let mut out = Buf::<N>::raw(w, h);
    out.flat_mut().par_chunks_mut(n).enumerate().for_each(|(y, row)| {
        for (b, out) in row.chunks_mut(BLOCK).enumerate() {
            let len = out.len();
            let at = |i: isize| {
                let r = y as isize + i;
                if edge == Edge::Clear && (r < 0 || r >= h as isize) {
                    return &none[..len];
                }
                let s = r.clamp(0, h as isize - 1) as usize * n + b * BLOCK;
                &src[s..s + len]
            };
            weigh(out, &k, at(0), at);
        }
    });
    out
}

/// Averages blocks of `fx` by `fy` pixels.
pub fn shrink<const N: usize>(src: &[[f32; N]], w: usize, h: usize, fx: usize, fy: usize, edge: Edge) -> Buf<N> {
    let mut out = Buf::<N>::raw(w.div_ceil(fx), h.div_ceil(fy));
    let src = src.as_flattened();
    let n = w * N;
    out.rows().for_each_init(
        || vec![0.0f32; n],
        |sum, (ly, row)| {
            let (a, b) = (ly * fy, ((ly + 1) * fy).min(h));
            sum.copy_from_slice(&src[a * n..(a + 1) * n]);
            for y in a + 1..b {
                sum.iter_mut().zip(&src[y * n..(y + 1) * n]).for_each(|(s, v)| *s += v);
            }
            let cells = sum.as_chunks::<N>().0;
            for (o, c) in row.iter_mut().zip(cells.chunks(fx)) {
                let share = if edge == Edge::Clear { 1.0 / (fx * fy) as f32 } else { 1.0 / (c.len() * (b - a)) as f32 };
                let mut t = [0.0; N];
                for p in c {
                    for i in 0..N {
                        t[i] += p[i];
                    }
                }
                *o = t.map(|v| v * share);
            }
        },
    );
    out
}

/// Makes a picture smaller with each pixel shared between the two nearest cells per axis.
/// Unlike plain block averages this keeps every point in its exact place, so the blur of a slowly moving light glides.
/// `line` returns a row of the picture, or writes it to the buffer it is given and returns nothing.
pub fn gather<'a, const N: usize>(
    w: usize,
    h: usize,
    fx: usize,
    fy: usize,
    edge: Edge,
    line: impl Fn(usize, &mut [[f32; N]]) -> Option<&'a [[f32; N]]> + Sync,
) -> Buf<N> {
    let (lw, lh) = (w.div_ceil(fx), h.div_ceil(fy));
    // Pixels between two cell centres form a band. Band 0 lies before the first centre.
    // For one axis: where each band starts, how far each pixel is through its band, and what evens out the sums.
    let axis = |to: usize, f: usize| {
        let n = to.div_ceil(f);
        let place: Vec<(usize, f32)> = (0..to).map(|v| (v as f32 + 0.5) / f as f32 + 0.5).map(|u| (u as usize, u - (u as usize) as f32)).collect();
        let (mut starts, mut sum) = (vec![to; n + 2], vec![0.0f32; n]);
        for (v, (i, t)) in place.iter().enumerate().rev() {
            starts[*i] = v;
            sum[i.saturating_sub(1)] += 1.0 - t;
            sum[(*i).min(n - 1)] += t;
        }
        for i in (0..=n).rev() {
            starts[i] = starts[i].min(starts[i + 1]);
        }
        let even: Vec<f32> = sum.iter().map(|s| if edge == Edge::Clear { 1.0 / f as f32 } else { 1.0 / s }).collect();
        (starts, place.iter().map(|p| p.1).collect::<Vec<f32>>(), even)
    };
    let ((sx, tx, kx), (sy, ty, ky)) = (axis(w, fx), axis(h, fy));
    let across = |src: &[[f32; N]], out: &mut [[f32; N]]| {
        out.fill([0.0; N]);
        for (i, r) in sx.windows(2).enumerate() {
            let (mut all, mut far) = ([0.0f32; N], [0.0f32; N]);
            for (p, t) in src[r[0]..r[1]].iter().zip(&tx[r[0]..r[1]]) {
                for c in 0..N {
                    all[c] += p[c];
                    far[c] += p[c] * t;
                }
            }
            let (a, b) = (i.saturating_sub(1), i.min(lw - 1));
            for c in 0..N {
                out[a][c] += all[c] - far[c];
                out[b][c] += far[c];
            }
        }
        out.iter_mut().zip(&kx).for_each(|(o, k)| *o = o.map(|v| v * k));
    };
    // Two short rows per band: everything in it, and the share of the cell after it.
    let mut bands = Buf::<N>::raw(lw, 2 * (lh + 1));
    bands.px_mut().par_chunks_mut(2 * lw).enumerate().for_each_init(
        || (vec![[0.0f32; N]; w], vec![[0.0f32; N]; w], vec![[0.0f32; N]; w]),
        |(own, all, far), (b, out)| {
            all.fill([0.0; N]);
            far.fill([0.0; N]);
            for y in sy[b]..sy[b + 1] {
                let t = ty[y];
                let src = line(y, own).unwrap_or(own);
                for ((a, f), v) in all.as_flattened_mut().iter_mut().zip(far.as_flattened_mut()).zip(src.as_flattened()) {
                    *a += v;
                    *f += v * t;
                }
            }
            let (one, two) = out.split_at_mut(lw);
            across(all, one);
            across(far, two);
        },
    );
    let mut low = Buf::<N>::raw(lw, lh);
    low.rows().for_each(|(y, row)| {
        row.fill([0.0; N]);
        let mut add = |r: usize, k: f32| row.as_flattened_mut().iter_mut().zip(bands.row(r).as_flattened()).for_each(|(o, v)| *o += v * k);
        for b in [Some(y + 1), (y == 0).then_some(0)].into_iter().flatten() {
            add(2 * b, ky[y]);
            add(2 * b + 1, -ky[y]);
        }
        for b in [Some(y), (y == lh - 1).then_some(lh)].into_iter().flatten() {
            add(2 * b + 1, ky[y]);
        }
    });
    low
}

/// Four neighbours and their weights on a smooth cubic spline, for growing by a whole factor.
fn spline(to: usize, f: usize) -> Vec<(i32, [f32; 4])> {
    (0..to)
        .map(|x| {
            let u = (x as f32 + 0.5) / f as f32 - 0.5;
            let i = u.floor();
            let t = u - i;
            let (t2, t3) = (t * t, t * t * t);
            let s = 1.0 - t;
            (i as i32 - 1, [s * s * s / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0])
        })
        .collect()
}

/// Grows a small picture row by row with a smooth spline. Inverse of [`shrink`] for the same factors.
pub struct Grow<const N: usize> {
    wide: Buf<N>,
    at: Vec<(i32, [f32; 4])>,
    edge: Edge,
}

impl<const N: usize> Grow<N> {
    pub fn new(low: &Buf<N>, fx: usize, fy: usize, w: usize, h: usize, edge: Edge) -> Self {
        let mut wide = Buf::<N>::raw(w, low.h);
        if fx == 1 {
            wide.px_mut().copy_from_slice(low.px());
        } else {
            let at = spline(w, fx);
            wide.rows().for_each_init(Vec::new, |pad, (y, row)| {
                // Extra cells on each side remove the edge tests from the inner loop.
                let s = low.row(y);
                let (first, last) = if edge == Edge::Clear { ([0.0; N], [0.0; N]) } else { (s[0], s[low.w - 1]) };
                pad.clear();
                pad.extend([first; 3]);
                pad.extend_from_slice(s);
                pad.extend([last; 3]);
                for (o, (i, k)) in row.iter_mut().zip(&at) {
                    let i = ((i + 3).max(0) as usize).min(pad.len() - 4);
                    let q = &pad[i..i + 4];
                    for c in 0..N {
                        o[c] = q[0][c] * k[0] + q[1][c] * k[1] + q[2][c] * k[2] + q[3][c] * k[3];
                    }
                }
            });
        }
        let at = if fy == 1 { vec![] } else { spline(h, fy) };
        Grow { wide, at, edge }
    }

    pub fn row(&self, y: usize, out: &mut [[f32; N]]) {
        let h = self.wide.h as i32;
        let Some((i, k)) = self.at.get(y) else {
            out.copy_from_slice(self.wide.row(y));
            return;
        };
        // Rows outside a picture with clear edges count for nothing.
        let r = |j: usize| {
            let y = i + j as i32;
            (self.wide.row(y.clamp(0, h - 1) as usize).as_flattened(), if self.edge == Edge::Clear && (y < 0 || y >= h) { 0.0 } else { k[j] })
        };
        let ((a, ka), (b, kb), (c, kc), (d, kd)) = (r(0), r(1), r(2), r(3));
        for ((((o, a), b), c), d) in out.as_flattened_mut().iter_mut().zip(a).zip(b).zip(c).zip(d) {
            *o = a * ka + b * kb + c * kc + d * kd;
        }
    }
}

/// Grows a whole picture at once.
pub fn grow<const N: usize>(low: &Buf<N>, fx: usize, fy: usize, w: usize, h: usize, dst: &mut [[f32; N]], edge: Edge) {
    let g = Grow::new(low, fx, fy, w, h, edge);
    dst.par_chunks_mut(w).enumerate().for_each(|(y, row)| g.row(y, row));
}

/// How far a blur of this width can work on a smaller copy, and the width left to do there.
fn plan(sigma: f32) -> (usize, f32) {
    if sigma < 4.0 {
        return (1, sigma);
    }
    let f = ((sigma / 2.2) as usize).clamp(1, 128);
    if f == 1 {
        return (1, sigma);
    }
    let ff = (f * f) as f32;
    // Making the picture smaller and larger again blurs it too, which is taken off here.
    let lost = if f % 2 == 1 { (ff - 1.0) / 6.0 } else { ff / 6.0 + 1.0 / 12.0 };
    (f, ((sigma * sigma - lost) / ff - 1.0 / 3.0).max(0.1).sqrt())
}

/// Gaussian blur. Wide blurs run on a smaller copy and grow back through a spline, which looks the same and costs far less.
pub fn gauss<const N: usize>(src: &[[f32; N]], w: usize, h: usize, dst: &mut [[f32; N]], sx: f32, sy: f32, edge: Edge) {
    let ((fx, lx), (fy, ly)) = (plan(sx), plan(sy));
    let low = (fx > 1 || fy > 1).then(|| gather(w, h, fx, fy, edge, |y, _| Some(&src[y * w..(y + 1) * w])));
    let (from, lw, lh) = match &low {
        Some(b) => (b.flat(), b.w, b.h),
        None => (src.as_flattened(), w, h),
    };
    let a = (lx > 0.12).then(|| across::<N>(from, lw, lh, lx, edge));
    let b = (ly > 0.12).then(|| along::<N>(a.as_ref().map_or(from, |a| a.flat()), lw, lh, ly, edge));
    match (b.or(a).or(low), fx * fy) {
        (None, _) => dst.copy_from_slice(src),
        (Some(b), 1) => dst.par_chunks_mut(1 << 13).zip(b.px().par_chunks(1 << 13)).for_each(|(d, s)| d.copy_from_slice(s)),
        (Some(b), _) => grow(&b, fx, fy, w, h, dst, edge),
    }
}

pub fn gauss_frame(f: &Frame, sx: f32, sy: f32, edge: Edge) -> Frame {
    let (w, h) = f.size();
    let mut out = Frame::raw(w, h);
    gauss(f.pixels(), w, h, out.pixels_mut(), sx, sy, edge);
    out
}

pub fn gauss_buf<const N: usize>(b: &Buf<N>, sigma: f32, edge: Edge) -> Buf<N> {
    let mut out = Buf::<N>::raw(b.w, b.h);
    gauss(b.px(), b.w, b.h, out.px_mut(), sigma, sigma, edge);
    out
}

pub fn gaussian(input: Frame, cx: &EffectContext) -> Frame {
    let s = cx.params.num("radius").max(0.0) * cx.scale * 0.5;
    if s < 0.05 {
        return input;
    }
    let edge = if cx.params.bool("repeat_edges") { Edge::Repeat } else { Edge::Clear };
    let (sx, sy) = match cx.params.text("direction").as_str() {
        "horizontal" => (s, 0.0),
        "vertical" => (0.0, s),
        _ => (s, s),
    };
    gauss_frame(&input, sx, sy, edge)
}

/// Adds a row shifted sideways by whole pixels, repeating the ends.
#[inline]
fn add_shifted(out: &mut [Px], from: usize, row: &[Px], shift: i32, k: f32) {
    let w = row.len() as i32;
    let start = from as i32 + shift;
    let n = out.len() as i32;
    let a = (-start).clamp(0, n) as usize;
    let b = ((w - start).clamp(0, n) as usize).max(a);
    let (first, last) = (V::of(&row[0]) * k, V::of(&row[w as usize - 1]) * k);
    out[..a].iter_mut().for_each(|o| *o = (V::of(o) + first).px());
    if b > a {
        let s = (start + a as i32) as usize;
        for (o, p) in out[a..b].iter_mut().zip(&row[s..s + b - a]) {
            *o = (V::of(o) + V::of(p) * k).px();
        }
    }
    out[b..].iter_mut().for_each(|o| *o = (V::of(o) + last).px());
}

/// Average of the picture shifted along a list of offsets.
fn shifts(src: &Frame, at: &[(f32, f32)]) -> Frame {
    let (w, h) = src.size();
    let share = 1.0 / at.len() as f32;
    let mut taps: Vec<(i32, i32, f32)> = vec![];
    for (x, y) in at {
        let (x0, y0) = (fl(*x), fl(*y));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
            if k > 1e-4 {
                match taps.iter_mut().find(|t| t.0 == x0 + dx && t.1 == y0 + dy) {
                    Some(t) => t.2 += k * share,
                    None => taps.push((x0 + dx, y0 + dy, k * share)),
                }
            }
        }
    }
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        for (b, part) in row.chunks_mut(BLOCK / 4).enumerate() {
            part.fill([0.0; 4]);
            for (dx, dy, k) in &taps {
                add_shifted(part, b * BLOCK / 4, src.row((y as i32 + dy).clamp(0, h as i32 - 1) as usize), *dx, *k);
            }
        }
    });
    out
}

/// Even streak along a vector, `x` and `y` being its whole length.
pub fn smear(src: Frame, x: f32, y: f32) -> Frame {
    let len = (x * x + y * y).sqrt();
    if len < 0.1 {
        return src;
    }
    let steps = len.ceil() + 1.0;
    let passes = if steps <= 9.0 {
        1
    } else if steps <= 200.0 {
        2
    } else {
        3
    };
    let per = steps.powf(1.0 / passes as f32).ceil() as usize;
    let mut step = 1.0 / (per as f32).powi(passes);
    let mut f = src;
    for _ in 0..passes {
        let at: Vec<(f32, f32)> = (0..per).map(|i| (i as f32 - (per - 1) as f32 * 0.5) * step).map(|t| (t * x, t * y)).collect();
        f = shifts(&f, &at);
        step *= per as f32;
    }
    f
}

pub fn directional(input: Frame, cx: &EffectContext) -> Frame {
    let l = cx.params.num("length").max(0.0) * cx.scale;
    let (s, c) = cx.params.num("angle").to_radians().sin_cos();
    smear(input, l * c, l * s)
}

/// Zoom or spin streaks. `turn` spins by an angle in radians, otherwise `reach` is the zoom range, 0 to 2.
/// `center` is in pixels.
pub fn swirl(input: Frame, center: [f32; 2], turn: Option<f32>, reach: f32) -> Frame {
    let (w, h) = input.size();
    let span = match turn {
        Some(a) => a.abs().min(std::f32::consts::TAU),
        None => {
            let a = reach.clamp(0.0, 1.96);
            ((1.0 + a * 0.5) / (1.0 - a * 0.5)).ln()
        }
    };
    let far =
        [(0.0, 0.0), (w as f32, 0.0), (0.0, h as f32), (w as f32, h as f32)].iter().map(|(x, y)| (x - center[0]).hypot(y - center[1])).fold(0.0, f32::max);
    let longest = span * far;
    if longest < 0.25 {
        return input;
    }
    let moves = |n: usize, step: f32| -> Vec<(f32, f32)> {
        let at = |i: usize| (i as f32 - (n - 1) as f32 * 0.5) * step;
        (0..n)
            .map(|i| {
                if turn.is_some() {
                    let (s, c) = at(i).sin_cos();
                    (c, s)
                } else {
                    (at(i).exp(), 0.0)
                }
            })
            .collect()
    };
    // A point close to the centre moves little and stays sharp: few taps at full size are enough there.
    let near = moves(8, span / 8.0);
    let gather = |f: &Frame, c: [f32; 2], x: f32, y: f32, taps: &[(f32, f32)]| {
        let (dx, dy) = (x - c[0], y - c[1]);
        let (fw, fh) = f.size();
        let mut sum = V::n(0.0);
        for (a, b) in taps {
            sum += bilinear(f.pixels(), fw, fh, c[0] + dx * a - dy * b, c[1] + dx * b + dy * a);
        }
        (sum * (1.0 / taps.len() as f32)).px()
    };
    const NEAR: f32 = 7.0;
    if longest <= NEAR {
        return Frame::from_fn(w, h, |x, y| gather(&input, center, x as f32 + 0.5, y as f32 + 0.5, &near));
    }
    let half = shrink(input.pixels(), w, h, 2, 2, Edge::Repeat);
    let mut low = Frame::raw(half.w, half.h);
    low.pixels_mut().copy_from_slice(half.px());
    let c2 = center.map(|v| v * 0.5);
    let steps = longest * 0.5;
    let passes = if steps < 100.0 { 2 } else { 3 };
    let per = (steps.powf(1.0 / passes as f32).ceil() as usize).clamp(3, 9);
    let mut step = span / (per as f32).powi(passes);
    for _ in 0..passes {
        let taps = moves(per, step);
        low = Frame::from_fn(half.w, half.h, |x, y| gather(&low, c2, x as f32 + 0.5, y as f32 + 0.5, &taps));
        step *= per as f32;
    }
    let mut back = Buf::<4>::raw(half.w, half.h);
    back.px_mut().copy_from_slice(low.pixels());
    let mut out = Frame::raw(w, h);
    grow(&back, 2, 2, w, h, out.pixels_mut(), Edge::Repeat);
    let (r0, r1) = (NEAR * 0.5 / span, NEAR / span);
    paint(&mut out, |x, y, p| {
        let (dx, dy) = (x as f32 + 0.5 - center[0], y as f32 + 0.5 - center[1]);
        let d = dx * dx + dy * dy;
        if d < r1 * r1 {
            let near = gather(&input, center, x as f32 + 0.5, y as f32 + 0.5, &near);
            *p = V::of(&near).mix(V::of(p), smooth(r0, r1, d.sqrt())).px();
        }
    });
    out
}

pub fn radial(input: Frame, cx: &EffectContext) -> Frame {
    let g = Geo::new(&input, cx);
    let c = g.pt(cx.params.point("center"));
    let a = cx.params.num("amount").max(0.0);
    if cx.params.text("style") == "spin" { swirl(input, c, Some(a.to_radians()), 0.0) } else { swirl(input, c, None, a / 100.0) }
}

/// Left and right ends of the opening of a lens for each row, from its centre.
fn aperture(r: f32, blades: usize) -> Vec<(i32, f32, f32)> {
    let n = (r + 1.0).ceil() as i32;
    let side = |y: f32| -> Option<(f32, f32)> {
        if blades < 3 {
            let d = r * r - y * y;
            return (d > 0.0).then(|| (-d.sqrt(), d.sqrt()));
        }
        let (mut a, mut b) = (-r, r);
        let inner = r * (std::f32::consts::PI / blades as f32).cos();
        for i in 0..blades {
            let t = (i as f32 + 0.35) / blades as f32 * std::f32::consts::TAU;
            let (ny, nx) = t.sin_cos();
            let x = (inner - ny * y) / nx;
            if nx > 1e-5 {
                b = b.min(x);
            } else if nx < -1e-5 {
                a = a.max(x);
            } else if ny * y > inner {
                return None;
            }
        }
        // Blades are slightly curved in a real lens.
        let round = (r * r - y * y).max(0.0).sqrt();
        (b > a).then(|| (a * 0.85 - round * 0.15, b * 0.85 + round * 0.15))
    };
    (-n..=n)
        .filter_map(|dy| {
            let cuts: Vec<(f32, f32)> = (0..8).filter_map(|i| side(dy as f32 + (i as f32 + 0.5) / 8.0 - 0.5)).collect();
            let k = 1.0 / 8.0;
            let area: f32 = cuts.iter().map(|c| c.1 - c.0).sum::<f32>() * k;
            if area < 1e-4 {
                return None;
            }
            let mid = cuts.iter().map(|c| (c.0 + c.1) * 0.5).sum::<f32>() / cuts.len() as f32;
            Some((dy, mid - area * 0.5, mid + area * 0.5))
        })
        .collect()
}

/// Average over the opening of a lens of radius `r` pixels. Each row of the shape is one subtraction of running sums.
fn bokeh(src: &Buf<4>, r: f32, blades: usize) -> Buf<4> {
    let shape = aperture(r.max(0.3), blades);
    let area: f32 = shape.iter().map(|s| s.2 - s.1).sum();
    let share = 1.0 / area;
    let pad = r.ceil() as usize + 3;
    let (w, h) = (src.w, src.h);
    let mut sums = Buf::<4>::raw(w + 2 * pad + 1, h);
    sums.rows().for_each(|(y, row)| {
        let s = src.row(y);
        let mut t = V::n(0.0);
        for (i, o) in row.iter_mut().enumerate() {
            *o = t.px();
            t += V::of(&s[(i as i32 - pad as i32).clamp(0, w as i32 - 1) as usize]);
        }
    });
    let mut out = Buf::<4>::raw(w, h);
    out.rows().for_each(|(y, row)| {
        for (b, part) in row.chunks_mut(BLOCK / 4).enumerate() {
            part.fill([0.0; 4]);
            for (dy, l, r) in &shape {
                let s = sums.row((y as i32 + dy).clamp(0, h as i32 - 1) as usize);
                let (l, r) = (l + 0.5, r + 0.5);
                let (li, ri) = (l.floor(), r.floor());
                let (lf, rf) = (l - li, r - ri);
                let base = (b * BLOCK / 4 + pad) as i32;
                let (li, ri) = ((base + li as i32) as usize, (base + ri as i32) as usize);
                let (left, right) = (&s[li..li + part.len() + 1], &s[ri..ri + part.len() + 1]);
                for ((o, a), b) in part.iter_mut().zip(left.windows(2)).zip(right.windows(2)) {
                    let v = V::of(&b[0]).mix(V::of(&b[1]), rf) - V::of(&a[0]).mix(V::of(&a[1]), lf);
                    *o = (V::of(o) + v).px();
                }
            }
            part.iter_mut().for_each(|o| *o = (V::of(o) * share).max(V::n(0.0)).px());
        }
    });
    out
}

/// Makes bright light much brighter, so that small lights grow into clear discs. Even areas come back unchanged.
#[derive(Clone, Copy)]
struct Boost(f32);

impl Boost {
    fn new(gain: f32) -> Boost {
        let g = gain.max(0.0) * 7.0;
        Boost(g / (1.0 + g))
    }
    #[inline(always)]
    fn up(self, p: V) -> V {
        let q = p.px();
        let m = q[0].max(q[1]).max(q[2]);
        let k = if m < 1.0 {
            1.0 / (1.0 - self.0 * m)
        } else {
            let e = 1.0 / (1.0 - self.0);
            e * (1.0 + e * (m - 1.0)) / m
        };
        (p * k).with_alpha(p)
    }
    #[inline(always)]
    fn down(self, p: V) -> V {
        let q = p.px();
        let m = q[0].max(q[1]).max(q[2]);
        let e = 1.0 / (1.0 - self.0);
        let k = if m < e { 1.0 / (1.0 + self.0 * m) } else { (1.0 + (m - e) / (e * e)) / m };
        (p * k).with_alpha(p)
    }
}

/// Lens blur of radius `r` pixels.
pub fn defocus(input: Frame, r: f32, highlights: f32, blades: usize) -> Frame {
    if r < 0.2 {
        return input;
    }
    let (w, h) = input.size();
    let boost = Boost::new(highlights);
    let f = ((r / 11.0).ceil() as usize).clamp(1, 16);
    let mut low = Buf::<4>::raw(w.div_ceil(f), h.div_ceil(f));
    low.rows().for_each(|(ly, row)| {
        let ys = ly * f..((ly + 1) * f).min(h);
        for (lx, o) in row.iter_mut().enumerate() {
            let xs = lx * f..((lx + 1) * f).min(w);
            let mut t = V::n(0.0);
            for y in ys.clone() {
                for p in &input.row(y)[xs.clone()] {
                    t += boost.up(V::of(p).linear());
                }
            }
            *o = (t * (1.0 / (xs.len() * ys.len()) as f32)).px();
        }
    });
    let low = bokeh(&low, r / f as f32, blades);
    let mut out = Frame::raw(w, h);
    if f == 1 {
        out.pixels_mut().copy_from_slice(low.px());
    } else {
        grow(&low, f, f, w, h, out.pixels_mut(), Edge::Repeat);
    }
    out.map(|p| boost.down(V::of(&p)).encoded().px());
    out
}

pub fn lens(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    defocus(input, p.num("radius") * cx.scale, p.num("highlights"), p.num("blades").round().max(0.0) as usize)
}

pub fn tilt_shift(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let r = p.num("radius").max(0.0) * cx.scale * 0.5;
    if r < 0.05 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let (s, c) = p.num("angle").to_radians().sin_cos();
    let middle = g.pt([0.5, p.num("center")]);
    let half = p.num("width").max(0.0) * 0.5 * g.ih;
    let soft = p.num("softness").max(0.0) * g.ih;
    // Each level is twice as soft as the one before it, so mixing two neighbours looks like a real blur in between.
    let levels: Vec<Frame> = [0.25f32, 0.5, 1.0].iter().map(|k| gauss_frame(&input, r * k, r * k, Edge::Repeat)).collect();
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        let dy = y as f32 + 0.5 - middle[1];
        let rows: [&[Px]; 4] = [input.row(y), levels[0].row(y), levels[1].row(y), levels[2].row(y)];
        for (x, o) in row.iter_mut().enumerate() {
            let d = (dy * c - (x as f32 + 0.5 - middle[0]) * s).abs() - half;
            let t = if soft < 0.5 { (d > 0.0) as i32 as f32 } else { ramp(0.0, soft, d) };
            // Blur width as a share of the widest, then its place among the levels.
            let k = t * t * (3.0 - 2.0 * t);
            let at = if k <= 0.25 {
                k * 4.0
            } else if k <= 0.5 {
                k * 4.0
            } else {
                1.0 + k * 2.0
            };
            let i = (at as usize).min(2);
            *o = V::of(&rows[i][x]).mix(V::of(&rows[i + 1][x]), at - i as f32).px();
        }
    });
    out
}

pub fn sharpen(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let amount = p.num("amount").max(0.0) / 100.0;
    if amount <= 0.0 {
        return input;
    }
    let limit = p.num("threshold").max(0.0);
    let light = Plane::of(&input, |p| luma([p[0], p[1], p[2]]));
    let soft = gauss_buf(&light, (p.num("radius") * cx.scale * 0.5).max(0.13), Edge::Repeat);
    // Small previews blur less than a pixel, where the detail is already gone.
    input.rows_mut().for_each(|(y, row)| {
        for ((o, a), b) in row.iter_mut().zip(light.line(y)).zip(soft.line(y)) {
            let d = a - b;
            let d = d.signum() * (d.abs() - limit).max(0.0) * amount;
            // Brightness alone is sharpened, which keeps colour edges clean.
            *o = [(o[0] + d).max(0.0), (o[1] + d).max(0.0), (o[2] + d).max(0.0), o[3]];
        }
    });
    input
}
