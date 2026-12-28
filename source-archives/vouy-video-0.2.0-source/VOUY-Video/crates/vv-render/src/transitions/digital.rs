//! Broken signals: glitch, pixels, channel split, static and a codec smear.

use super::TransitionContext;
use super::kit::*;
use super::simd::V;
use rayon::prelude::*;
use vv_frame::{Frame, Px};

/// Tears the picture into slices and blocks that jump every other frame, with split channels, and swaps them to the new shot one by one.
pub fn glitch(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = from.size();
    let amount = cx.params.num("amount");
    let bell = smooth(0.0, 0.42, t) * smooth(1.0, 0.58, t);
    // New random numbers about twelve times a second.
    let beat = (cx.elapsed(t) / (cx.fps.max(1.0) as f32 / 12.0).max(1.0)) as i32;
    let seed = (cx.params.num("seed") as u32).wrapping_mul(7919) ^ (beat as u32).wrapping_mul(104_729);
    let burst = 0.55 + 0.75 * rnd(beat, 9, seed);
    let power = amount * bell * burst;
    let unit = (h as f32 / 1080.0).max(0.1);
    let swap = smooth(0.30, 0.70, t);
    // Slices of uneven height.
    let mut slices: Vec<(usize, i64, i64, bool)> = vec![];
    let mut y = 0.0f32;
    let mut i = 0;
    while (y as usize) < h {
        let tall = (8.0 + 150.0 * rnd(i, 1, seed).powi(3)) * unit;
        let wild = rnd(i, 2, seed) < 0.10 + 0.30 * power.min(1.6);
        let shift = if wild { (rnd(i, 3, seed) - 0.5) * 0.26 * w as f32 * power } else { (rnd(i, 3, seed) - 0.5) * 0.008 * w as f32 * power };
        let split = (2.0 + if wild { 34.0 * rnd(i, 4, seed) } else { 7.0 }) * unit * power;
        y += tall.max(1.0);
        slices.push(((y as usize).min(h), shift as i64, split as i64, rnd(i, 5, 11) < swap));
        i += 1;
    }
    // Rectangles that show another place, or the other shot.
    let count = (26.0 * power).min(60.0) as i32;
    let rects: Vec<[i64; 7]> = (0..count)
        .map(|i| {
            let r = |n: i32| rnd(i, 20 + n, seed);
            let (rw, rh) = ((0.03 + 0.24 * r(1) * r(1)) * w as f32, (0.008 + 0.07 * r(2) * r(2)) * h as f32);
            let (x, y) = (r(3) * w as f32 - rw * 0.5, r(4) * h as f32 - rh * 0.5);
            let kind = if r(5) < 0.13 { 2 } else { (r(6) < swap) as i64 };
            [x as i64, y as i64, (x + rw) as i64, (y + rh) as i64, ((r(7) - 0.5) * 0.3 * w as f32) as i64, ((r(8) - 0.5) * 0.2 * h as f32) as i64, kind]
        })
        .collect();
    let lines = 0.10 * power.min(1.5);
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        let s = slices.iter().find(|s| y < s.0).unwrap_or(slices.last().unwrap());
        let src = if s.3 { to.row(y) } else { from.row(y) };
        let wrap = |x: i64| x.rem_euclid(w as i64) as usize;
        if s.1 == 0 && s.2 == 0 {
            row.copy_from_slice(src);
        } else {
            let (mut r, mut g, mut b) = (wrap(-s.1 - s.2), wrap(-s.1), wrap(-s.1 + s.2));
            for o in row.iter_mut() {
                let (pr, pg, pb) = (&src[r], &src[g], &src[b]);
                *o = [pr[0], pg[1], pb[2], pg[3].max(pr[3]).max(pb[3])];
                for i in [&mut r, &mut g, &mut b] {
                    *i += 1;
                    if *i == w {
                        *i = 0;
                    }
                }
            }
        }
        for q in &rects {
            if (y as i64) < q[1] || y as i64 >= q[3] {
                continue;
            }
            let (x0, x1) = (q[0].clamp(0, w as i64), q[2].clamp(0, w as i64));
            let line = (y as i64 + q[5]).clamp(0, h as i64 - 1) as usize;
            let src = if q[6] == 1 { to.row(line) } else { from.row(line) };
            for x in x0..x1 {
                let p = src[wrap(x + q[4])];
                row[x as usize] = if q[6] == 2 {
                    // Lost blocks keep only two loud channels.
                    let o = row[x as usize];
                    let l = 0.3 * o[0] + 0.6 * o[1] + 0.1 * o[2];
                    [o[3] - o[0] * 0.9, l * 0.35, (o[3] - l) * 0.8 + o[2] * 0.2, o[3]]
                } else {
                    p
                };
            }
        }
        if lines > 0.0 && (y as f32 / (2.0 * unit).max(1.0)) as usize % 2 == 0 {
            row.iter_mut().for_each(|p| *p = V::new(p).shade(1.0 - lines).px());
        }
    });
    out
}

/// Pixels grow into large squares, which change shot one by one, and shrink back.
pub fn pixelate(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = from.size();
    let bell = (PI * t).sin().max(0.0);
    let size = 1.0 + (cx.params.num("size") * cx.scale - 1.0).max(0.0) * bell * bell;
    let (hw, hh) = (w as f32 * 0.5, h as f32 * 0.5);
    let cols = (hw / size).ceil() as i32 + 1;
    let rows = (hh / size).ceil() as i32 + 1;
    let depth = (size * 0.5).max(1.0).log2() as usize;
    let small = |f: &Frame| (depth > 0).then(|| (1..depth).fold(half(f, false), |f, _| half(&f, false)));
    let (sa, sb) = (small(from), small(to));
    let (ta, tb) = (Tex::new(sa.as_ref().unwrap_or(from)), Tex::new(sb.as_ref().unwrap_or(to)));
    let k = 0.5f32.powi(depth as i32);
    let table = Frame::from_fn((cols * 2) as usize, (rows * 2) as usize, |x, y| {
        let (i, j) = (x as i32 - cols, y as i32 - rows);
        let mean = |t: &Tex| {
            let mut s = V::zero();
            for q in [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]] {
                s += t.clamp((hw + (i as f32 + q[0]) * size) * k, (hh + (j as f32 + q[1]) * size) * k);
            }
            s * 0.25
        };
        let wait = 0.32 + 0.24 * rnd(i, j, cx.seed);
        mean(&ta).lerp(mean(&tb), smooth(wait, wait + 0.12, t)).px()
    });
    let column: Vec<u32> = (0..w).map(|x| (floor((x as f32 + 0.5 - hw) / size) as i32 + cols) as u32).collect();
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        let line = table.row((floor((y as f32 + 0.5 - hh) / size) as i32 + rows) as usize);
        for (o, c) in row.iter_mut().zip(&column) {
            *o = line[*c as usize];
        }
    });
    out
}

/// Red, green and blue slide and zoom apart, and each one crosses to the new shot at its own moment.
pub fn split(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = (from.width() as f32, from.height() as f32);
    let amount = cx.params.num("amount");
    let bell = (PI * t).sin().max(0.0);
    let power = amount * bell * bell;
    let (a, b) = (Tex::new(from), Tex::new(to));
    let channel: [(f32, f32, f32); 3] = [-1.0f32, 0.0, 1.0].map(|c| {
        let k = smooth(0.38 + 0.12 * c, 0.62 + 0.12 * c, t);
        (c * power * 0.030 * w, 1.0 / (1.0 + (0.05 + 0.055 * c) * power), k)
    });
    let mut out = Frame::raw(from.width(), from.height());
    out.rows_mut().for_each(|(y, row)| {
        let dy = y as f32 + 0.5 - h * 0.5;
        for (x, o) in row.iter_mut().enumerate() {
            let dx = x as f32 + 0.5 - w * 0.5;
            let mut p: Px = [0.0; 4];
            for (i, &(shift, zoom, k)) in channel.iter().enumerate() {
                let (u, v) = (w * 0.5 + (dx - shift) * zoom, h * 0.5 + dy * zoom);
                let s = if k <= 0.0 {
                    a.bounce(u, v)
                } else if k >= 1.0 {
                    b.bounce(u, v)
                } else {
                    a.bounce(u, v).lerp(b.bounce(u, v), k)
                }
                .px();
                p[i] = s[i];
                p[3] = p[3].max(s[3]);
            }
            *o = p;
        }
    });
    out
}

/// A television that loses one channel and finds the next.
pub fn noise_burst(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = from.size();
    let amount = cx.params.num("amount").clamp(0.0, 1.0);
    let snow = (smooth(0.02, 0.44, t) * smooth(0.98, 0.56, t)).powf(1.3) * amount;
    let frame = cx.elapsed(t).round() as i32;
    let seed = cx.seed ^ (frame as u32).wrapping_mul(7_368_787);
    let unit = (h as f32 / 540.0).max(1.0);
    let roll = 0.05 * snow * snow * (rnd(frame, 3, cx.seed) - 0.3);
    let bar = (rnd(frame / 3, 4, cx.seed) + frame as f32 * 0.043).fract();
    let k = smooth(0.42, 0.58, t);
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        let v = y as f32 / h as f32;
        let line = (y as f32 / unit) as i32;
        // Lines lose their timing and wobble sideways, worst near the rolling bar.
        let near = (-((v - bar) / 0.05).powi(2)).exp();
        let wobble =
            (noise(v * 9.0, frame as f32 * 0.7, 0.0, cx.seed) * 0.018 + (rnd(line, 1, seed) - 0.5) * 0.012 + near * 0.07 * (rnd(frame, 8, cx.seed) - 0.3))
                * snow
                * w as f32;
        let src = ((v + roll).rem_euclid(1.0) * h as f32) as usize % h;
        let (a, b) = (from.row(src), to.row(src));
        let tint = (line & 1) as f32 * 0.14 * snow;
        let shift = wobble as i64;
        for (x, o) in row.iter_mut().enumerate() {
            let i = (x as i64 + shift).rem_euclid(w as i64) as usize;
            let p = if k <= 0.0 {
                V::new(&a[i])
            } else if k >= 1.0 {
                V::new(&b[i])
            } else {
                V::new(&a[i]).lerp(V::new(&b[i]), k)
            };
            let c = p.px();
            // Grains a little wider than tall, with a few longer dashes.
            let cell = (x as f32 / (unit * 1.5)) as i32;
            let n = hash(cell, line, seed);
            let grain = (n & 0xffff) as f32 / 65535.0;
            let dash = if rnd(cell / 14, line, seed ^ 99) > 0.985 { 0.5 } else { 0.0 };
            let g = ((grain * grain * 1.05 + dash + near * 0.25) * c[3]).min(c[3]);
            let grey = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
            let fade = (snow * 1.4).min(1.0);
            let wash = p.lerp(V::new(&[grey, grey, grey, c[3]]), fade);
            let share = smooth(0.0, 1.0, snow + (snow * (1.0 - snow)) * ((n >> 16) as f32 / 65535.0 - 0.5) * 2.4);
            *o = wash.lerp(V::new(&[g, g, g * 1.04, c[3]]), share * 0.94).shade(1.0 - tint).px();
        }
    });
    out
}

/// A codec that lost its key frame: blocks of the old shot are dragged along while the outlines of the new one draw themselves with old colours,
/// until block by block the new shot arrives.
pub fn smear(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = from.size();
    let amount = cx.params.num("amount");
    let block = (h as f32 / 34.0).max(4.0);
    let (cols, rows) = ((w as f32 / block).ceil() as usize, (h as f32 / block).ceil() as usize);
    let hf = h as f32;
    let seed = cx.seed;
    // A codec only knows one movement per block. Real movement leads, and a drifting current fills in where the shots do not match.
    let flow = crate::flow::coarse(from, to, cols, rows);
    let moves: Vec<[f32; 2]> = (0..cols * rows)
        .map(|i| {
            let (x, y) = ((i % cols) as f32 / rows as f32, (i / cols) as f32 / rows as f32);
            let u = noise(x * 1.5, y * 1.5, 0.0, seed) + 0.5 * noise(x * 4.5, y * 4.5, 0.0, seed ^ 3);
            let v = noise(x * 1.5 + 9.0, y * 1.5, 0.0, seed ^ 7) + 0.5 * noise(x * 4.5, y * 4.5 + 5.0, 0.0, seed ^ 13);
            // Neighbouring blocks never agree quite, which tears the trails into squares.
            let (ju, jv) = (rnd((i % cols) as i32, (i / cols) as i32, seed ^ 41) - 0.5, rnd((i % cols) as i32, (i / cols) as i32, seed ^ 43) - 0.5);
            let (fu, fv) = (flow[i][0].clamp(-0.2 * hf, 0.2 * hf), flow[i][1].clamp(-0.2 * hf, 0.2 * hf));
            [fu * 0.8 + (u * 0.95 + ju * 0.10) * hf, fv * 0.8 + (v * 0.50 + jv * 0.10 + 0.20) * hf]
        })
        .collect();
    let drive = amount * (t * 1.5 + t * t * 0.5);
    // Blocks refresh in clumps, all of them late.
    let wait: Vec<f32> = (0..cols * rows)
        .map(|i| {
            let (x, y) = ((i % cols) as i32, (i / cols) as i32);
            let clump = noise(x as f32 / 6.0, y as f32 / 6.0, 0.0, seed ^ 21) * 0.5 + 0.5;
            (0.50 + 0.46 * (0.75 * clump + 0.25 * rnd(x, y, seed)).clamp(0.0, 1.0)).min(0.94)
        })
        .collect();
    const LEVEL: usize = 4;
    let plain = gauss_here(&shrink(to, LEVEL), 1.2);
    let plain = Up::new(&plain, w, 1 << LEVEL);
    let etch = smooth(0.04, 0.45, t) * 0.95;
    let old = Tex::new(from);
    let steps = if cx.draft { 3 } else { 5 };
    // Pixels are carried step by step, each with the movement found where the last one ended, which stretches them into trails.
    let trail = |x: f32, y: f32| {
        let (mut u, mut v) = (x, y);
        for _ in 0..steps {
            let q = ((v / block).max(0.0) as usize).min(rows - 1) * cols + ((u / block).max(0.0) as usize).min(cols - 1);
            u -= moves[q][0] * drive / steps as f32;
            v -= moves[q][1] * drive / steps as f32;
        }
        [u - x, v - y]
    };
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        let j = ((y as f32 / block) as usize).min(rows - 1);
        let new = to.row(y);
        // The new shot without its large shapes is what the codec sends as a correction.
        scratch(|tmp, _, _| plain.row(y, tmp, row));
        let (mut shift, mut carried) = ([0.0; 2], false);
        for (x, o) in row.iter_mut().enumerate() {
            let i = j * cols + ((x as f32 / block) as usize).min(cols - 1);
            let age = t - wait[i];
            if age > 0.0 {
                *o = new[x];
                carried = false;
                continue;
            }
            // Four pixels share one path, which nobody sees between blocks this large.
            if x % 4 == 0 || !carried {
                shift = trail(x as f32 + 2.0, y as f32 + 0.5);
            }
            let p = old.bounce(x as f32 + 0.5 + shift[0], y as f32 + 0.5 + shift[1]);
            carried = true;
            let detail = (V::new(&new[x]) - V::new(o).unlight()) * V::new(&[etch, etch, etch, 0.0]);
            let mut q = (p + detail).max(V::zero()).px();
            // Colour may not pass alpha, or the block would glow over what lies below.
            q[3] = lerp(q[3], new[x][3], smooth(0.0, 0.5, t));
            (0..3).for_each(|c| q[c] = q[c].min(p.px()[c].max(q[3])));
            *o = q;
        }
    });
    out
}
