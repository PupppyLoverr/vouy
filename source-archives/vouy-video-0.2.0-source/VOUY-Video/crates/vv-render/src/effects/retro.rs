//! Film, tape and tube looks.

use super::EffectContext;
use super::blur::{Grow, gauss_buf, shrink};
use super::simd::V;
use super::util::*;
use parking_lot::Mutex;
use rayon::prelude::*;
use std::sync::Arc;
use vv_frame::{Frame, Px, luma};

const TILE: usize = 1024;

/// Grain of one size: four layers of clumped noise that repeat without a seam, in 32nds of their spread.
fn grain_tile(sigma: f32) -> Arc<Vec<[i8; 4]>> {
    static MADE: Mutex<Vec<(u32, Arc<Vec<[i8; 4]>>)>> = Mutex::new(vec![]);
    let key = (sigma * 25.0).round() as u32;
    if let Some(t) = MADE.lock().iter().find(|t| t.0 == key) {
        return t.1.clone();
    }
    let sigma = key as f32 / 25.0;
    let layer = |sigma: f32, salt: u32| {
        let pad = ((sigma * 4.0).ceil() as usize + 2).min(TILE / 2);
        let n = TILE + 2 * pad;
        let wrap = |v: usize| ((v + TILE - pad) % TILE) as i32;
        let b = Buf::<4>::from_fn(n, n, |x, y| {
            let (x, y) = (wrap(x), wrap(y));
            std::array::from_fn(|c| rnd(x, y, salt + c as u32) + rnd(x, y, salt + 40 + c as u32) - 1.0)
        });
        let b = if sigma > 0.13 { gauss_buf(&b, sigma, Edge::Repeat) } else { b };
        let power = b.flat().iter().map(|v| (v * v) as f64).sum::<f64>() / b.flat().len() as f64;
        (b, pad, 1.0 / power.sqrt().max(1e-9) as f32)
    };
    // Crystals of silver are not all one size.
    let (a, pa, ka) = layer(sigma, 11);
    let (b, pb, kb) = layer(sigma * 1.9 + 0.2, 211);
    let mut out = vec![[0i8; 4]; TILE * TILE];
    out.par_chunks_mut(TILE).enumerate().for_each(|(y, r)| {
        for (x, o) in r.iter_mut().enumerate() {
            let (p, q) = (a.row(y + pa)[x + pa], b.row(y + pb)[x + pb]);
            *o = std::array::from_fn(|c| ((p[c] * ka * 0.94 + q[c] * kb * 0.34) * 32.0).clamp(-127.0, 127.0) as i8);
        }
    });
    let out = Arc::new(out);
    let mut m = MADE.lock();
    if m.len() >= 6 {
        m.remove(0);
    }
    m.push((key, out.clone()));
    out
}

pub fn film_grain(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let amount = p.num("amount").max(0.0) / 100.0;
    if amount <= 0.0 {
        return input;
    }
    let size = p.num("size").max(0.1) * 0.42;
    // Grain finer than a preview pixel averages out, exactly as it does when an export is viewed small.
    let scale = cx.scale.clamp(0.05, 4.0);
    let cell = if scale < 1.0 { (1.0 / (scale * scale) - 1.0) / 12.0 } else { 0.0 };
    let wide = (size * size + cell).sqrt();
    let tile = grain_tile(wide * scale);
    let k = amount * 0.13 * (size / wide).min(1.0) / 32.0;
    let color = (p.num("color") / 100.0).clamp(0.0, 1.0);
    let dark = (p.num("shadows") / 100.0).clamp(0.0, 1.0) * 1.15;
    // Middle tones show grain most. Dense highlights hide it, and shadows follow the setting.
    let weight: Vec<f32> =
        (0..=256).map(|i| i as f32 / 256.0 * 1.25).map(|y| mix(dark, 1.0, smooth(0.02, 0.42, y)) * (1.0 - 0.72 * smooth(0.5, 1.05, y)) * k).collect();
    let s = hash(seed(cx, 9) ^ (cx.frame.round() as i64 as u32).wrapping_mul(0x9e37_79b1));
    let (ox, oy) = ((hash(s) as usize) % TILE, (hash(s ^ 5) as usize) % TILE);
    let mono = 1.0 - color * 0.75;
    let (ks, kc) = (V::n(mono), color);
    input.rows_mut().for_each(|(y, row)| {
        let line = &tile[((y + oy) % TILE) * TILE..][..TILE];
        for (x, p) in row.iter_mut().enumerate() {
            let a = p[3];
            if a <= 0.0 {
                continue;
            }
            let n = line[(x + ox) % TILE];
            let l = luma([p[0], p[1], p[2]]) / a;
            let w = weight[(l * 204.8).clamp(0.0, 256.0) as usize] * a;
            let v = V::of(p);
            let all = V::n(n[3] as f32) * ks;
            let each = V::of(&[n[0] as f32, n[1] as f32, n[2] as f32 * 1.2, 0.0]) * kc;
            *p = (v + (all + each) * w).max(V::n(0.0)).with_alpha(v).px();
        }
    });
    input
}

/// Average cover of a repeating line pattern once a pixel is wide compared with it.
fn seen(period_px: f32) -> f32 {
    let x = std::f32::consts::PI / period_px.max(0.3);
    (x.sin() / x).max(0.0)
}

pub fn old_film(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let g01 = |k: &str| (p.num(k) / 100.0).clamp(0.0, 1.0);
    let (dust, scratch, flicker, weave, fade) = (g01("dust"), g01("scratches"), g01("flicker"), g01("weave"), g01("fade"));
    if dust + scratch + flicker + weave + fade <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    // Old cameras ran slower, so marks stay for a moment. Lengths below are parts of a 1080 line picture.
    let rate = cx.fps.clamp(1.0, 18.0);
    let n = (cx.seconds * rate + 1e-6).floor();
    let base = seed(cx, 10);
    let s = hash(base ^ (n as i64 as u32).wrapping_mul(0x9e37_79b1));
    let u = g.short() / 1080.0;
    let mut f = input;
    if weave > 0.0 {
        let t = n as f32 * 0.31;
        let (dx, dy) = (wander(t, base) * 3.2 * weave * u, (wander(t * 1.7, base ^ 1) * 3.6 + (rnd(1, 1, s) > 0.94) as i32 as f32 * 9.0) * weave * u);
        let turn = wander(t * 0.6, base ^ 2) * 0.0022 * weave;
        let grow = 1.0 - weave * 0.014;
        let [ox, oy] = g.pt([0.5, 0.5]);
        f = warp(&f, Edge::Mirror, true, |x, y| {
            let (a, b) = ((x - ox) * grow, (y - oy) * grow);
            (ox + a - b * turn + dx, oy + b + a * turn + dy)
        });
    }
    let pulse = 1.0 + flicker * ((rnd(2, 2, s) - 0.5) * 0.22 + wander(n as f32 * 0.23, base ^ 3) * 0.10);
    let (tilt, wash) = ((rnd(3, 3, s) - 0.5) * flicker * 0.14, 0.055 * fade);
    let [ox, oy] = g.pt([0.5, 0.5]);
    let half = 0.5 * (g.iw * g.iw + g.ih * g.ih).sqrt();
    let (kx, tone) = (1.0 / g.iw, V::of(&[1.045, 0.965, 0.80, 0.0]));
    f.rows_mut().for_each(|(y, row)| {
        let dy = (y as f32 + 0.5 - oy) / half;
        for (x, p) in row.iter_mut().enumerate() {
            let dx = (x as f32 + 0.5 - ox) / half;
            let v = V::of(p);
            let l = luma([p[0], p[1], p[2]]);
            let edge = 1.0 - fade * 0.55 * smooth(0.45, 1.15, (dx * dx + dy * dy).sqrt());
            let k = pulse * (1.0 + tilt * (x as f32 * kx - 0.5)) * edge;
            // Dyes fade toward a warm grey and blacks turn milky.
            let old = v.mix(tone * l, fade * 0.72) * (k * (1.0 - fade * 0.10)) + V::of(&[wash * 1.1, wash, wash * 0.75, 0.0]) * p[3];
            *p = old.max(V::n(0.0)).with_alpha(v).px();
        }
    });
    let (w, h) = f.size();
    let mut marks = Plane::raw(w, h);
    marks.lines().for_each(|(_, r)| r.fill(0.0));
    let mut any = false;
    if scratch > 0.0 {
        any = true;
        // Each scratch runs along the film for many frames and wanders a little.
        let slots = (scratch * 7.0).ceil() as i32;
        for i in 0..slots {
            let life = 14.0 + 40.0 * rnd(i, 1, base);
            let turn = ((n as f32 + rnd(i, 2, base) * 500.0) / life).floor();
            let q = hash(base ^ hash3(i, turn as i32, 77));
            if rnd(i, 3, q) > 0.25 + scratch * 0.6 {
                continue;
            }
            let x0 = g.m + g.iw * rnd(i, 4, q);
            let wide = (0.5 + 1.3 * rnd(i, 5, q) * rnd(i, 5, q)) * u;
            let k = (0.18 + 0.45 * rnd(i, 6, q)) * if rnd(i, 7, q) > 0.35 { 1.0 } else { -1.0 } * (0.4 + 0.6 * scratch);
            let (a, b) = if rnd(i, 8, q) > 0.5 {
                (0.0, 1.0)
            } else {
                let a = rnd(i, 9, q);
                (a - 0.4, a + 0.4)
            };
            marks.lines().for_each(|(y, r)| {
                let v = (y as f32 + 0.5 - g.m) / g.ih;
                if v < a || v > b {
                    return;
                }
                let sway = wander(n as f32 * 0.13 + v * 0.7, q) * 4.0 * u;
                let gap = smooth(-0.55, 0.0, noise1(v * 14.0 + n as f32 * 3.0, q ^ 3)) * (0.75 + 0.25 * noise1(v * 90.0, q ^ 4));
                let c = x0 + sway;
                let from = ((c - wide - 1.0).max(0.0)) as usize;
                for (x, o) in r.iter_mut().enumerate().skip(from).take((2.0 * wide) as usize + 4) {
                    let d = (x as f32 + 0.5 - c).abs();
                    *o += k * gap * (wide + 0.5 - d).clamp(0.0, 1.0);
                }
            });
        }
    }
    if dust > 0.0 {
        any = true;
        let count = (dust * 34.0 * (0.4 + 1.2 * rnd(4, 4, s))) as i32;
        for i in 0..count {
            let r = |k| rnd(i, k, s);
            let (x0, y0) = (g.m + g.iw * r(0), g.m + g.ih * r(1));
            let k = (0.35 + 0.5 * r(2)) * if r(3) > 0.3 { -1.0 } else { 1.0 };
            let hair = r(4) > 0.86;
            let size = if hair { (22.0 + 70.0 * r(5)) * u } else { (0.9 + 5.5 * r(5).powi(3)) * u };
            let (turn, bend) = (r(6), (r(7) - 0.5) * 1.4);
            let (sn, c) = (sin_turns(turn), cos_turns(turn));
            let q = s ^ (i as u32).wrapping_mul(977);
            let (left, right) = (((x0 - size * 1.5 - 2.0).max(0.0)) as usize, ((x0 + size * 1.5 + 2.0).max(0.0) as usize).min(w));
            let (top, low) = (((y0 - size * 1.5 - 2.0).max(0.0)) as usize, ((y0 + size * 1.5 + 2.0).max(0.0) as usize).min(h));
            for y in top..low {
                let r = &mut marks.flat_mut()[y * w..(y + 1) * w];
                for (x, o) in r.iter_mut().enumerate().take(right).skip(left) {
                    let (dx, dy) = (x as f32 + 0.5 - x0, y as f32 + 0.5 - y0);
                    let (a, b) = (dx * c + dy * sn, dy * c - dx * sn);
                    let cover = if hair {
                        let t = a / size;
                        if t.abs() > 1.0 {
                            0.0
                        } else {
                            (0.75 * u + 0.5 - (b - bend * size * (t * t - 0.4) - noise1(t * 3.0, q) * size * 0.12).abs()).clamp(0.0, 1.0)
                        }
                    } else {
                        // Specks have ragged edges.
                        let e = size * (0.75 + 0.45 * noise3(a / size * 1.3 + 3.0, b / size * 1.3, 0.5, q));
                        (e + 0.5 - (a * a + b * b * 1.5).sqrt()).clamp(0.0, 1.0) * (size * 1.2).min(1.0)
                    };
                    *o += k * cover;
                }
            }
        }
    }
    if any {
        f.rows_mut().for_each(|(y, row)| {
            for (p, m) in row.iter_mut().zip(marks.line(y)) {
                if *m != 0.0 {
                    let (v, k) = (V::of(p), m.clamp(-0.9, 0.9));
                    *p = if k > 0.0 { v.mix(V::of(&[0.98, 0.95, 0.86, 1.0]) * p[3], k) } else { v.mix(V::of(&[0.05, 0.04, 0.03, 1.0]) * p[3], -k) }
                        .with_alpha(v)
                        .px();
                }
            }
        });
    }
    f
}

/// Two running averages over a line, close to a soft bell of the given width.
fn soften(v: &mut [f32], tmp: &mut Vec<f32>, radius: f32) {
    let r = radius.round() as usize;
    if r == 0 {
        return;
    }
    let n = v.len();
    let share = 1.0 / (2 * r + 1) as f32;
    for _ in 0..2 {
        tmp.clear();
        tmp.extend_from_slice(v);
        let mut s = tmp[0] * r as f32;
        for i in 0..=r {
            s += tmp[i.min(n - 1)];
        }
        for i in 0..n {
            v[i] = s * share;
            s += tmp[(i + r + 1).min(n - 1)] - tmp[i.saturating_sub(r)];
        }
    }
}

pub fn vhs(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let g01 = |k: &str| (p.num(k) / 100.0).clamp(0.0, 1.0);
    let (amount, tracking, bleed, scan) = (g01("amount"), g01("tracking"), g01("bleed"), g01("scanlines"));
    if amount + tracking + bleed + scan <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    // One unit is a pixel of a 1080 line picture. Tape carries 480 lines.
    let u = g.ih / 1080.0;
    let lines = 480.0;
    let step = (cx.seconds * 30.0 + 1e-6).floor();
    let base = seed(cx, 12);
    let s = hash(base ^ (step as i64 as u32).wrapping_mul(0x9e37_79b1));
    let t = cx.seconds as f32;
    // A band of bad tracking climbs through the picture now and then.
    let band = 1.15 - fract(t * 0.13 + rnd(1, 1, base)) * 1.35;
    let band_k = tracking * (0.35 + 0.65 * smooth(-0.3, 0.4, noise1(t * 0.9, base ^ 4)));
    let jump = tracking * smooth(0.55, 0.9, noise1(t * 2.3, base ^ 5).abs());
    let scan_k = scan * 0.34 * seen(g.ih / 240.0);
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each_init(
        || (vec![0.0f32; w], vec![0.0f32; w], vec![0.0f32; w], vec![0.0f32; w], vec![]),
        |(yy, cb, cr, wide, tmp), (y, row)| {
            let v = (y as f32 + 0.5 - g.m) / g.ih;
            let line = fl(v * lines);
            let r = |k: i32| rnd(line, k, s);
            let near = (v - band) / 0.045;
            let inside = (-near * near).exp() * band_k;
            // The heads switch in the last few lines, which bends the bottom edge.
            let foot = smooth(0.982, 1.0, v) * (0.25 * amount + tracking).min(1.0);
            let dx = u
                * (amount * (noise1(line as f32 * 0.045 + t * 7.0, base) * 1.6 + (r(1) - 0.5) * 1.3)
                    + inside * (noise1(line as f32 * 0.21, s) * 46.0 + 26.0 * near.signum() * (1.0 - near.abs()).max(0.0))
                    + foot * (70.0 + 60.0 * r(2)) * (0.6 + 0.4 * noise1(line as f32 * 0.6, s ^ 7))
                    + jump * 14.0 * noise1(v * 5.0 + t * 9.0, base ^ 8));
            let vy = jump * u * 10.0 * noise1(t * 11.0, base ^ 9);
            let src = |yy: i32| input.row(yy.clamp(0, h as i32 - 1) as usize);
            let y0 = y as i32 + vy as i32;
            let (a, b) = (src(y0), src(y0 - (2.0 * u * (bleed + 0.3 * amount)).round() as i32));
            let (whole, part) = (fl(dx), dx - fl(dx) as f32);
            for x in 0..w {
                let x0 = x as i32 + whole;
                let (i, j) = (x0.clamp(0, w as i32 - 1) as usize, (x0 + 1).clamp(0, w as i32 - 1) as usize);
                let q = V::of(&a[i]).mix(V::of(&a[j]), part).px();
                let c = V::of(&b[i]).mix(V::of(&q), 0.5).px();
                yy[x] = luma([q[0], q[1], q[2]]);
                let l = luma([c[0], c[1], c[2]]);
                cb[x] = (c[2] - l) / 1.8556;
                cr[x] = (c[0] - l) / 1.5748;
            }
            soften(yy, tmp, (0.4 + 2.0 * amount) * u * amount.min(0.25) * 4.0);
            soften(cb, tmp, (9.0 * bleed + 2.5 * amount) * u);
            soften(cr, tmp, (13.0 * bleed + 3.0 * amount) * u);
            wide.copy_from_slice(yy);
            soften(wide, tmp, 3.5 * u);
            // Colour arrives late, so it trails to the right.
            let late = ((7.0 * bleed + 1.5 * amount) * u) as usize;
            let level = 1.0 - scan_k * (1.0 - cos_turns(v * 240.0));
            let (cell, hiss) = (1.0 / (3.2 * u), amount * 0.085 + inside * 0.5);
            let field = line / 2;
            // Lost signal leaves short white streaks.
            let lost = (r(3) < amount * 0.010 + inside * 0.35 + foot * 0.2).then(|| (r(4) * w as f32, (14.0 + 150.0 * r(5) * r(5)) * u, 0.35 + 0.6 * r(6)));
            for (x, o) in row.iter_mut().enumerate() {
                let q = input.at(x, y);
                let i = x.saturating_sub(late);
                let t = x as f32 * cell;
                let k = fl(t);
                let n = mix(rnd(k, line, s), rnd(k + 1, line, s), t - k as f32) - 0.5;
                let c = fl(t * 0.11);
                let f = t * 0.11 - c as f32;
                let (n1, n2) = (mix(rnd(c, field, s ^ 21), rnd(c + 1, field, s ^ 21), f) - 0.5, mix(rnd(c, field, s ^ 22), rnd(c + 1, field, s ^ 22), f) - 0.5);
                // The recorder sharpens edges, which leaves a pale line after dark shapes.
                let edge = (yy[x] - wide[x.saturating_sub((2.0 * u) as usize)]) * 0.75 * amount;
                let mut l = yy[x] + edge;
                l = l * (1.0 - 0.07 * amount) + 0.035 * amount + n * hiss * (1.15 - 0.6 * l.clamp(0.0, 1.0));
                if let Some((at, long, k)) = lost {
                    let d = (x as f32 - at) / long;
                    if (0.0..1.0).contains(&d) {
                        l += k * (1.0 - d) * (0.6 + 0.8 * n);
                    }
                }
                let cn = 0.10 * amount + 0.25 * inside;
                let keep = 1.0 - 0.8 * inside;
                let (b, r) = (cb[i] * keep + n1 * cn, cr[i] * keep + n2 * cn);
                let l = l * level;
                let (r, b) = (l + 1.5748 * r * level, l + 1.8556 * b * level);
                let gr = (l - 0.2126 * r - 0.0722 * b) / 0.7152;
                *o = [r.max(0.0) * q[3].min(1.0), gr.max(0.0) * q[3].min(1.0), b.max(0.0) * q[3].min(1.0), q[3]];
            }
        },
    );
    out
}

pub fn crt(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let curve = p.num("curve").clamp(0.0, 1.0);
    let g01 = |k: &str| (p.num(k) / 100.0).clamp(0.0, 1.0);
    let (scan, mask, glow) = (g01("scanlines"), g01("mask"), g01("glow"));
    if curve + scan + mask + glow <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let [ox, oy] = g.pt([0.5, 0.5]);
    let u = g.ih / 1080.0;
    let (hx, hy) = (g.iw * 0.5, g.ih * 0.5);
    let (bx, by) = (curve * 0.16, curve * 0.26);
    let bend = move |x: f32, y: f32| {
        let (a, b) = ((x - ox) / hx, (y - oy) / hy);
        // Edge centres stay on the glass, the corners pull in.
        (a * (1.0 + bx * b * b), b * (1.0 + by * a * a))
    };
    let picture = if curve > 0.0 {
        warp(&input, Edge::Repeat, true, |x, y| {
            let (a, b) = bend(x, y);
            (ox + a * hx, oy + b * hy)
        })
    } else {
        input
    };
    let halo = (glow > 0.0).then(|| {
        let f = ((3.0 * u) as usize).max(1);
        let low = shrink(picture.pixels(), w, h, f, f, Edge::Repeat);
        let near = gauss_buf(&low, 5.0 * u / f as f32, Edge::Clear);
        let far = gauss_buf(&near, 16.0 * u / f as f32, Edge::Clear);
        let mut sum = near;
        sum.rows().for_each(|(y, r)| r.iter_mut().zip(far.row(y)).for_each(|(a, b)| *a = (V::of(a) * 0.55 + V::of(b) * 0.45).px()));
        Grow::new(&sum, f, f, w, h, Edge::Repeat)
    });
    let rows = 270.0;
    let (scan_k, mask_k) = (scan * seen(g.ih / rows), mask * seen(3.0 * u.max(1e-3)));
    let radius = 0.05 * curve.sqrt() * g.short();
    let stripes: Vec<Px> = (0..w)
        .map(|x| {
            let t = (x as f32 + 0.5 - g.m) / (3.0 * u);
            std::array::from_fn(|c| if c == 3 { 1.0 } else { 1.0 - mask_k * 0.62 * (0.5 - 0.5 * cos_turns(t - (c as f32 + 0.5) / 3.0)) })
        })
        .collect();
    let (one, zero) = (V::n(1.0), V::n(0.0));
    let mut out = picture;
    out.rows_mut().for_each_init(
        || vec![[0.0f32; 4]; w],
        |light, (y, row)| {
            if let Some(f) = &halo {
                f.row(y, light);
            }
            let py = y as f32 + 0.5;
            for (x, o) in row.iter_mut().enumerate() {
                let q = *o;
                let (a, b) = bend(x as f32 + 0.5, py);
                let v = V::of(o);
                let l = (luma([q[0], q[1], q[2]]) / q[3].max(1e-4)).min(1.0);
                // Bright beams are wider and fill the gaps between lines.
                let beam = 0.5 + 0.5 * cos_turns((b * 0.5 + 0.5) * rows);
                let gap = scan_k * (0.80 - 0.42 * l);
                // The tube is driven harder to make up for the dark parts.
                let lift = 1.0 + gap * 0.42 + mask_k * 0.30;
                let mut c = v * V::of(&stripes[x]) * ((1.0 - gap * (1.0 - beam)) * lift);
                if glow > 0.0 {
                    c = c + V::of(&light[x]) * (one - c.min(one)) * (glow * 0.55);
                }
                if curve > 0.0 {
                    let mut k = 1.0 - curve * 0.35 * smooth(0.6, 1.6, a * a + b * b);
                    // Rounded glass with a soft rim.
                    let (dx, dy) = (a.abs() * hx - hx + radius, b.abs() * hy - hy + radius);
                    if dx > 0.0 || dy > 0.0 {
                        let (dx, dy) = (dx.max(0.0), dy.max(0.0));
                        k *= (0.5 - ((dx * dx + dy * dy).sqrt() - radius) / (1.5 * u.max(0.5))).clamp(0.0, 1.0);
                    }
                    c = c * k;
                }
                *o = c.max(zero).with_alpha(v).px();
            }
        },
    );
    out
}
