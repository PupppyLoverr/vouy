//! Light added to a picture, and light taken away.

use super::EffectContext;
use super::blur::{Grow, gather, gauss_buf, grow};
use super::simd::V;
use super::util::*;
use rayon::prelude::*;
use vv_frame::{Frame, Px, luma};

/// Adds linear light to a premultiplied working pixel. On empty areas the light brings its own alpha.
#[inline(always)]
pub fn add_light(p: &Px, l: V, hdr: bool) -> Px {
    let a = p[3];
    let one = V::n(1.0);
    let zero = V::n(0.0);
    let lit = |s: V| {
        // Standard range bends toward white like film, so light never clips hard. High range just adds.
        let s = s.pow(2.4);
        (if hdr { s + l } else { s + (one - s).max(zero) * (one - (l * -std::f32::consts::LOG2_E).exp2()) }).pow(1.0 / 2.4)
    };
    if a >= 1.0 {
        return lit(V::of(p)).with_alpha(one).px();
    }
    let bare = l.pow(1.0 / 2.4);
    let q = bare.px();
    let reach = q[0].max(q[1]).max(q[2]).clamp(0.0, 1.0);
    let own = if a > 1e-6 { lit(V::of(p) * (1.0 / a)) * a } else { zero };
    (own + bare * (1.0 - a)).with_alpha(V::n(a + (1.0 - a) * reach)).px()
}

/// Adds a small picture of linear light, made `f` times smaller than the frame.
fn lay(mut input: Frame, light: &Buf<4>, f: usize, tint: [f32; 3], hdr: bool) -> Frame {
    let (w, h) = input.size();
    let full = Grow::new(light, f, f, w, h, Edge::Repeat);
    let t = V::of(&[tint[0], tint[1], tint[2], 0.0]);
    let zero = V::n(0.0);
    input.rows_mut().for_each_init(
        || vec![[0.0f32; 4]; w],
        |line, (y, row)| {
            full.row(y, line);
            for (p, l) in row.iter_mut().zip(line.iter()) {
                let v = (V::of(l) * t).max(zero);
                let q = v.px();
                if q[0] + q[1] + q[2] > 2e-6 {
                    *p = add_light(p, v, hdr);
                }
            }
        },
    );
    input
}

/// Linear light of the parts above a threshold, `f` times smaller than the picture.
fn bright(input: &Frame, f: usize, threshold: f32) -> Buf<4> {
    let (w, h) = input.size();
    let (a, b) = (threshold - 0.06, threshold + 0.10 + 0.3 * (1.0 - threshold).max(0.0));
    gather(w, h, f, f, Edge::Repeat, |y, own| {
        for (o, p) in own.iter_mut().zip(input.row(y)) {
            let m = p[0].max(p[1]).max(p[2]);
            *o = if m > a { (V::of(p).linear() * smooth(a, b, m)).px() } else { [0.0; 4] };
        }
        None
    })
}

fn opaque(c: [f32; 4]) -> [f32; 3] {
    // Alpha of a light colour works as strength.
    [c[0], c[1], c[2]].map(|v| vv_frame::color::to_linear(v.max(0.0)) * c[3])
}

pub fn glow(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let sigma = p.num("radius").max(0.0) * cx.scale * 0.5;
    let k = p.num("intensity").max(0.0);
    if k <= 0.0 || sigma < 0.1 {
        return input;
    }
    let f = ((sigma * 0.3 / 1.5) as usize).clamp(1, 16);
    let low = bright(&input, f, p.num("threshold"));
    // A tight core, a body and a long tail. Film scatters red furthest, so each step out is warmer.
    let s = sigma / f as f32;
    let core = gauss_buf(&low, s * 0.3, Edge::Clear);
    let body = gauss_buf(&core, s * 0.85, Edge::Clear);
    let tail = gauss_buf(&body, s * 2.1, Edge::Clear);
    let mut sum = core;
    let (kc, kb, kt) = (0.42, V::of(&[0.62, 0.52, 0.44, 0.0]), V::of(&[0.72, 0.42, 0.24, 0.0]));
    sum.rows().for_each(|(y, r)| {
        r.iter_mut().zip(body.row(y)).zip(tail.row(y)).for_each(|((c, b), t)| *c = ((V::of(c) * kc + V::of(b) * kb + V::of(t) * kt) * k).px())
    });
    lay(input, &sum, f, opaque(p.color("tint")), cx.hdr)
}

pub fn light_rays(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (k, len) = (p.num("intensity").max(0.0), p.num("length").clamp(0.0, 2.0));
    if k <= 0.0 || len <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let f = ((g.short() / 270.0).round() as usize).max(1);
    let low = bright(&input, f, p.num("threshold"));
    let c = g.pt(p.point("center")).map(|v| v / f as f32);
    // Looks from each point toward the source. The second pass fills the gaps between the steps of the first.
    let reach = 1.0 - 1.0 / (1.0 + len * 1.6);
    let march = |src: &Buf<4>, n: usize, span: f32, fade: f32| {
        let taps: Vec<(f32, f32)> = (0..n).map(|i| i as f32 / n as f32).map(|t| (1.0 - span * t, (1.0 - t).powf(fade))).collect();
        let total: f32 = taps.iter().map(|t| t.1).sum();
        Buf::<4>::from_fn(src.w, src.h, |x, y| {
            let (dx, dy) = (x as f32 + 0.5 - c[0], y as f32 + 0.5 - c[1]);
            let mut s = V::n(0.0);
            for (a, w) in &taps {
                let (sx, sy) = (c[0] + dx * a, c[1] + dy * a);
                // Light that would come from outside the picture is missing, not repeated.
                if sx > -1.0 && sy > -1.0 && sx < src.w as f32 + 1.0 && sy < src.h as f32 + 1.0 {
                    s += bilinear(src.px(), src.w, src.h, sx, sy) * *w;
                }
            }
            (s * (1.0 / total)).px()
        })
    };
    let rays = march(&march(&low, 18, reach, 1.3), 6, reach / 18.0, 0.0);
    let rays = gauss_buf(&rays, 0.8, Edge::Repeat);
    let tint = opaque(p.color("tint")).map(|v| v * k * 2.2);
    lay(input, &rays, f, tint, cx.hdr)
}

pub fn lens_flare(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let k = p.num("intensity").max(0.0);
    if k <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let f = ((g.short() / 540.0).round() as usize).max(1);
    let ff = f as f32;
    let u = g.short() / ff;
    let size = p.num("scale").max(0.05);
    let streak = p.num("streak").max(0.0);
    let ghosts = p.num("ghosts").max(0.0);
    let c = opaque(p.color("color"));
    let cool = [c[0] * 0.35 + 0.02, c[1] * 0.55 + 0.05, c[2] * 0.6 + 0.35].map(|v| v * p.color("color")[3]);
    let [sx, sy] = g.pt(p.point("center")).map(|v| v / ff);
    let [mx, my] = g.pt([0.5, 0.5]).map(|v| v / ff);
    // Reflections between lens elements: place along the axis, size, strength, colour, how hollow.
    const GHOSTS: [(f32, f32, f32, [f32; 3], f32); 9] = [
        (0.42, 0.030, 0.30, [1.0, 0.75, 0.40], 0.2),
        (0.68, 0.055, 0.16, [0.40, 0.90, 0.55], 0.5),
        (0.90, 0.018, 0.40, [0.55, 0.75, 1.00], 0.0),
        (1.22, 0.085, 0.10, [0.45, 0.60, 1.00], 0.8),
        (1.42, 0.040, 0.22, [1.00, 0.55, 0.30], 0.4),
        (1.66, 0.130, 0.075, [0.55, 1.00, 0.70], 0.9),
        (1.84, 0.026, 0.30, [0.90, 0.45, 0.85], 0.1),
        (2.12, 0.180, 0.060, [0.50, 0.65, 1.00], 1.0),
        (2.45, 0.070, 0.12, [1.00, 0.70, 0.45], 0.7),
    ];
    let s = seed(cx, 6);
    // Uneven spikes around the source.
    let spikes: Vec<f32> = (0..=720)
        .map(|i| {
            let a = i as f32 / 720.0;
            let sharp =
                (0..3).map(|j| (cos_turns(a * (4.0 + 3.0 * j as f32) + rnd(j, 1, s)) * 0.5 + 0.5).powi(18 - 4 * j) * (0.6 - 0.15 * j as f32)).sum::<f32>();
            let fine = (0..24)
                .map(|j| {
                    let d = (a - rnd(j, 5, s) + 0.5).rem_euclid(1.0) - 0.5;
                    (-(d * 260.0).powi(2)).exp() * rnd(j, 6, s)
                })
                .sum::<f32>();
            sharp + fine * 0.8
        })
        .collect();
    let light = Buf::<4>::from_fn(w.div_ceil(f), h.div_ceil(f), |x, y| {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let (dx, dy) = ((x - sx) / (u * size), (y - sy) / (u * size));
        let r2 = dx * dx + dy * dy;
        let r = r2.sqrt();
        let core = 5.0 / (1.0 + r2 * 16000.0) + 0.55 * exp(-r * 30.0);
        let haze = 0.030 / (1.0 + r2 * 60.0) + 0.05 * exp(-r2 * 26.0);
        let turn = (fract(turn_of(dy, dx) + 1.0) * 720.0).clamp(0.0, 719.99);
        let i = turn as usize;
        let spike = mix(spikes[i], spikes[i + 1], turn - i as f32);
        let burst = spike * 0.10 * exp(-r * 9.0) * ramp(0.0, 0.02, r);
        let white = core + burst * 0.5;
        let mut o = [0.0f32; 3];
        for i in 0..3 {
            o[i] = white * (0.5 + 0.5 * c[i]) + (haze + burst) * c[i];
        }
        if streak > 0.0 {
            // A thin line with a soft body, as from an anamorphic lens.
            let across = exp(-dy.abs() * 150.0) * 0.9 + exp(-dy * dy * 1156.0) * 0.12;
            let along = 1.0 / (1.0 + dx * dx * 10.24) * exp(-dx.abs() * 0.75);
            let v = across * along * streak * 0.75;
            for i in 0..3 {
                o[i] += v * cool[i];
            }
        }
        // A broken rainbow ring around the source.
        if r > 0.30 && r < 0.48 {
            let part = 0.35 + 0.65 * (cos_turns(turn / 720.0 * 2.0 + rnd(9, 9, s)) * 0.5 + 0.5);
            for (i, at) in [0.415f32, 0.395, 0.375].iter().enumerate() {
                o[i] += 0.028 * ghosts * part * exp(-(r - at) * (r - at) * 4900.0);
            }
        }
        for (along, gs, gk, gc, hollow) in GHOSTS {
            let (gx, gy) = (sx + (mx - sx) * along, sy + (my - sy) * along);
            let rad = gs * u * size;
            let (ex, ey) = ((x - gx) / rad, (y - gy) / rad);
            let d2 = ex * ex + ey * ey;
            if d2 > 1.4 || ghosts <= 0.0 {
                continue;
            }
            // Six blades with rounded sides.
            let d = d2.sqrt();
            let side = (ex.abs()).max(ex.abs() * 0.5 + ey.abs() * 0.866_025_4);
            let d = d * 0.45 + side * 0.55 / 0.93;
            for i in 0..3 {
                // Each colour bends a little differently, which tints the rim.
                let e = d * [0.965, 1.0, 1.045][i];
                let body = 1.0 - smooth(0.90, 1.02, e);
                let rim = 0.25 + 0.75 * mix(1.0, (e * e * e).min(1.0), hollow);
                o[i] += body * rim * gk * 0.32 * ghosts * gc[i] * (0.35 + 0.65 * c[i]);
            }
        }
        [o[0] * k, o[1] * k, o[2] * k, 0.0]
    });
    lay(input, &light, f, [1.0; 3], cx.hdr)
}

pub fn light_leak(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let k = p.num("intensity").max(0.0);
    if k <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let f = ((g.short() / 90.0) as usize).clamp(1, 32);
    let t = (cx.seconds * p.num("speed") as f64) as f32;
    let s = seed(cx, 7);
    let (a, b) = (opaque(p.color("color")), opaque(p.color("color2")));
    struct Blob {
        x: f32,
        y: f32,
        long: f32,
        wide: f32,
        s: f32,
        c: f32,
        k: f32,
        hue: f32,
    }
    let aspect = g.iw / g.ih;
    let blobs: Vec<Blob> = (0..5)
        .map(|i| {
            let r = |j| rnd(i, j, s);
            // Leaks enter from an edge and slide along it.
            let side = (r(0) * 4.0) as i32;
            let slide = r(1) + wander(t * 0.35 + r(2) * 40.0, s ^ i as u32) * 0.55;
            let depth = -0.10 + 0.22 * wander(t * 0.5 + r(3) * 40.0, s ^ (i as u32 + 77));
            let (x, y, turn) = match side {
                0 => (depth, slide, 0.25),
                1 => (1.0 - depth, slide, 0.25),
                2 => (slide, depth, 0.0),
                _ => (slide, 1.0 - depth, 0.0),
            };
            let turn = turn + wander(t * 0.2 + r(4) * 9.0, s ^ (i as u32 + 5)) * 0.10;
            let pulse = 0.55 + 0.45 * wander(t * 1.1 + r(5) * 20.0, s ^ (i as u32 + 31));
            Blob {
                x: x * aspect,
                y,
                long: 0.45 + 0.5 * r(6),
                wide: 0.13 + 0.20 * r(7),
                s: sin_turns(turn),
                c: cos_turns(turn),
                k: pulse.max(0.0) * (1.25 - 0.18 * i as f32),
                hue: r(8),
            }
        })
        .collect();
    let light = Buf::<4>::from_fn(w.div_ceil(f), h.div_ceil(f), |x, y| {
        let u = ((x as f32 + 0.5) * f as f32 - g.m) / g.ih;
        let v = ((y as f32 + 0.5) * f as f32 - g.m) / g.ih;
        let mut o = [0.0f32; 3];
        let mut heat = 0.0;
        for q in &blobs {
            let (dx, dy) = (u - q.x, v - q.y);
            let (e, n) = ((dx * q.c + dy * q.s) / q.long, (dy * q.c - dx * q.s) / q.wide);
            let m = exp(-(e * e + n * n) * 0.9) * q.k;
            heat += m;
            for i in 0..3 {
                o[i] += m * mix(a[i], b[i], q.hue);
            }
        }
        let cloud = 0.7 + 0.5 * noise3(u * 1.6, v * 1.6 + 9.0, t * 0.4, s);
        // The hottest parts turn yellow, then white.
        let hot = smooth(0.7, 1.9, heat);
        let lift = [0.55 * hot, 0.38 * hot, 0.12 * hot];
        [(o[0] + lift[0]) * cloud * k, (o[1] + lift[1]) * cloud * k, (o[2] + lift[2]) * cloud * k, 0.0]
    });
    lay(input, &light, f, [1.0; 3], cx.hdr)
}

pub fn vignette(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let amount = (p.num("amount") / 100.0).clamp(-1.0, 1.0);
    if amount == 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt(p.point("center"));
    let (size, soft, round) = (p.num("size"), p.num("softness").max(0.01), p.num("roundness").clamp(0.0, 1.0));
    let r = (g.iw * g.ih).sqrt() * 0.5;
    let (kx, ky) = (1.0 / mix(g.iw * 0.5, r, round), 1.0 / mix(g.ih * 0.5, r, round));
    let c = p.color("color");
    let ink = V::of(&[c[0], c[1], c[2], 0.0]);
    let strength = amount * c[3];
    let (a, b) = (size - soft * 0.5, size + soft * 0.5);
    paint(&mut input, |x, y, p| {
        let (dx, dy) = ((x as f32 + 0.5 - ox) * kx, (y as f32 + 0.5 - oy) * ky);
        let d = ((dx * dx + dy * dy) * 0.5).sqrt();
        if d <= a {
            return;
        }
        let m = smooth(a, b, d);
        let v = V::of(p);
        *p = if amount > 0.0 { v.mix(ink * p[3], m * strength) } else { v * (1.0 - amount * m * 0.9) }.with_alpha(v).px();
    });
    input
}

pub fn fog(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (density, height) = (p.num("density").clamp(0.0, 1.0), p.num("height").clamp(0.0, 1.0));
    if density <= 0.0 || height <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let k = p.num("scale").max(0.05);
    let step = ((g.short() / (k * 40.0)) as usize).clamp(1, 16);
    let t = (cx.seconds * p.num("speed") as f64) as f32;
    let s = seed(cx, 8);
    let low = Plane::from_fn(w.div_ceil(step), h.div_ceil(step), |x, y| {
        let u = ((x as f32 + 0.5) * step as f32 - g.m) / g.short();
        let v = ((y as f32 + 0.5) * step as f32 - g.m) / g.ih;
        let up = 1.0 - v;
        // Two sheets drift at different speeds, so the mist has depth.
        let near = fbm(u * k * 0.7 - t * 0.35, v * k * 1.1 + t * 0.03, t * 0.18, 4, s);
        let far = fbm(u * k * 1.5 - t * 0.16 + 40.0, v * k * 2.4, t * 0.12 + 7.0, 4, s ^ 0x31);
        let sheet = |n: f32| smooth(-0.55, 0.75, n);
        let reach = height * (1.0 + 0.35 * near);
        let base = if height >= 1.0 { mix(1.0, 1.0 - up * 0.4, 0.8) } else { 1.0 - smooth(reach * 0.25, reach * 1.05 + 0.02, up) };
        [base * (0.25 + 0.95 * sheet(near) + 0.55 * sheet(far))]
    });
    let mut full = Plane::raw(w, h);
    if step == 1 {
        full.flat_mut().copy_from_slice(low.flat())
    } else {
        grow(&low, step, step, w, h, full.px_mut(), Edge::Repeat)
    }
    let c = p.color("color");
    let mist = V::of(&[c[0], c[1], c[2], 1.0]);
    // Thickness to cover through a table of the usual law for light in mist.
    let cover: Vec<f32> = (0..=256).map(|i| (1.0 - (-(i as f32 / 256.0 * 2.0) * density * 2.4).exp()) * c[3]).collect();
    input.rows_mut().for_each(|(y, row)| {
        for (p, m) in row.iter_mut().zip(full.line(y)) {
            let a = cover[(m * 128.0).clamp(0.0, 256.0) as usize];
            *p = V::of(p).mix(mist * p[3], a).px();
        }
    });
    input
}

pub fn spotlight(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (dim, gain) = (p.num("dim").clamp(0.0, 1.0), p.num("gain").max(0.0));
    if dim <= 0.0 && gain <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt(p.point("center"));
    let k = 1.0 / g.short();
    let (size, soft) = (p.num("size").max(0.0), p.num("softness").max(0.002));
    let (a, b) = ((size - soft * 0.5).max(0.0), size + soft * 0.5);
    let hdr = cx.hdr;
    paint(&mut input, |x, y, p| {
        let (dx, dy) = ((x as f32 + 0.5 - ox) * k, (y as f32 + 0.5 - oy) * k);
        let m = 1.0 - smooth(a, b, (dx * dx + dy * dy).sqrt());
        let v = V::of(p);
        let mut q = v * mix(1.0 - dim, 1.0 + gain, m);
        if !hdr && gain > 0.0 && m > 0.0 {
            // Bright parts roll off instead of clipping.
            let c = q.px();
            let top = c[0].max(c[1]).max(c[2]) / p[3].max(1e-5);
            if top > 0.8 {
                let was = luma([p[0], p[1], p[2]]) / p[3].max(1e-5);
                let to = 1.0 - 0.2 * (-(top - 0.8) / 0.2).exp();
                q = q * (to / top).max((was.min(1.0) / top).min(1.0));
            }
        }
        *p = q.with_alpha(v).px();
    });
    input
}
