//! Light that washes over the cut.

use super::TransitionContext;
use super::kit::*;
use super::simd::V;
use rayon::prelude::*;
use vv_frame::Frame;

/// Cross-fades two pictures in light and adds a small light picture on top.
fn wash(from: &Frame, to: &Frame, k: impl Fn(usize, usize) -> f32 + Sync, gain: f32, light: &Frame, factor: usize) -> Frame {
    let (w, h) = from.size();
    let up = Up::new(light, w, factor);
    let top = ceiling(from, to);
    let cap = top * top;
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        scratch(|tmp, _, _| up.row(y, tmp, row));
        for (x, ((o, a), b)) in row.iter_mut().zip(from.row(y)).zip(to.row(y)).enumerate() {
            let k = k(x, y);
            let mut v = if k <= 0.0 {
                V::new(a).light()
            } else if k >= 1.0 {
                V::new(b).light()
            } else {
                V::new(a).light().lerp(V::new(b).light(), k)
            };
            if gain > 0.0 {
                // Overexposure that bends over at the ceiling instead of clipping.
                v = lit(v, v.min(V::splat(cap)) * V::new(&[gain, gain, gain, 0.0]) * (1.0 / cap), top);
            }
            *o = lit(v, V::new(o), top).unlight().px();
        }
    });
    out
}

/// Warm patches of light drift across, strongest at the cut.
pub fn leak(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let color = cx.params.color("color");
    let power = cx.params.num("intensity") * color[3];
    let c = [color[0], color[1], color[2]];
    // One patch is hotter and one is redder than the chosen colour, like real light through a camera back.
    let hot = [lerp(c[0], 1.0, 0.55), lerp(c[1], 0.92, 0.5), lerp(c[2], 0.62, 0.35)];
    let deep = [c[0], c[1] * 0.42, c[2] * 0.55];
    let (w, h) = from.size();
    const STEP: usize = 8;
    let wide = w as f32 / h as f32;
    let seed = cx.seed;
    let bell = (PI * t).sin().max(0.0);
    let peak = power * bell * bell;
    let patch = |x: f32, y: f32, at: [f32; 2], size: [f32; 2], lean: f32| {
        let (dx, dy) = (x - at[0], y - at[1]);
        let (u, v) = ((dx + dy * lean) / size[0], (dy - dx * lean * 0.3) / size[1]);
        (-(u * u + v * v)).exp()
    };
    let light = Frame::from_fn(w.div_ceil(STEP), h.div_ceil(STEP), |x, y| {
        let (x, y) = ((x as f32 + 0.5) * STEP as f32 / h as f32, (y as f32 + 0.5) * STEP as f32 / h as f32);
        let mist = 0.72 + 0.55 * fbm(x * 1.3 - t * 1.4, y * 0.9, t * 1.3, 3, seed);
        let a = patch(x, y, [lerp(-0.55, wide + 0.25, t), 0.30], [0.62, 1.1], 0.35);
        let b = patch(x, y, [lerp(wide + 0.45, 0.05, t), 0.85], [0.50, 0.75], -0.25);
        let d = patch(x, y, [lerp(-0.2, wide + 0.6, t * t), 0.55], [0.17, 1.6], 0.22);
        let veil = 0.015 + 0.10 * smooth(0.25, 0.5, t) * smooth(0.75, 0.5, t);
        let mut s = [0.0; 4];
        for (col, k) in [(c, a * 1.8 * mist + veil), (deep, b * 1.9 * mist + veil * 0.4), (hot, d * 3.0 * mist)] {
            for i in 0..3 {
                s[i] += (col[i] * col[i] + 0.008) * k;
            }
        }
        [1.0 - (-s[0] * peak * 1.5).exp(), 1.0 - (-s[1] * peak * 1.5).exp(), 1.0 - (-s[2] * peak * 1.5).exp(), 0.0]
    });
    let k = smooth(0.30, 0.70, t);
    wash(from, to, |_, _| k, 0.45 * peak.min(2.0), &light, STEP)
}

/// Fires at the cut: everything burns out in a frame or two, then the new shot settles out of the glow.
pub fn flash(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let color = cx.params.color("color");
    let power = cx.params.num("intensity") * color[3];
    let c = [color[0], color[1], color[2]];
    let rise = if t < 0.5 { (t / 0.5).powi(5) } else { (1.0 - (t - 0.5) / 0.5).powi(3) };
    let near = if t < 0.5 { from } else { to };
    // Bloom comes from the picture itself, so windows and lamps flare first.
    let level = 4;
    let factor = 1usize << level;
    let gain = power * rise;
    let mut bright = shrink(near, level);
    bright.pixels_mut().iter_mut().for_each(|p| {
        let l = 0.25 * p[0] + 0.6 * p[1] + 0.15 * p[2];
        // Early on only the brightest places flare. Later the threshold falls and everything does.
        let over = smooth(lerp(0.45, 0.0, gain.min(1.0)), 1.0, l);
        *p = [over * l, 0.0, 0.0, 0.0];
    });
    let near_glow = gauss_here(&bright, 0.012 * near.height() as f32 / factor as f32 + 0.5);
    let mut light = gauss_here(&bright, 0.075 * near.height() as f32 / factor as f32 + 0.5);
    // Shadows stay dark until the flash is almost at its height, so the picture burns out instead of turning grey.
    let veil = gain.powi(4) * 7.0;
    light.pixels_mut().iter_mut().zip(near_glow.pixels()).for_each(|(p, n)| *p = glow(c, veil + gain * (n[0] * 5.0 + p[0] * 9.0)));
    wash(from, to, |_, _| if t < 0.5 { 0.0 } else { 1.0 }, (3.2 * gain).min(8.0), &light, factor)
}

/// A flare runs across the frame and the next shot appears behind it.
pub fn flare(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let color = cx.params.color("color");
    let power = cx.params.num("intensity") * color[3] * smooth(0.0, 0.18, t) * smooth(1.0, 0.82, t);
    let c = [color[0], color[1], color[2]];
    let (w, h) = from.size();
    const STEP: usize = 2;
    let wide = w as f32 / h as f32;
    // Works in picture heights around the middle.
    let (fx, fy) = (lerp(-0.7 * wide, 0.7 * wide, t), -0.13 + 0.10 * (PI * t).cos());
    let burst = 1.0 + 0.8 * (PI * t).sin().max(0.0).powi(2);
    // Reflections between the lens parts sit on the line through the middle: place, size, brightness, how hollow they are, tint.
    let ghosts: [([f32; 4], [f32; 3]); 8] = [
        ([-0.42, 0.055, 0.30, 0.2], [0.6, 1.0, 0.8]),
        ([-0.75, 0.13, 0.13, 0.7], [1.0, 0.75, 0.5]),
        ([-1.05, 0.032, 0.42, 0.1], [0.7, 0.9, 1.0]),
        ([-1.45, 0.21, 0.10, 0.9], [0.6, 0.8, 1.0]),
        ([-1.85, 0.075, 0.18, 0.4], [1.0, 0.7, 0.9]),
        ([0.45, 0.04, 0.22, 0.2], [0.8, 1.0, 0.9]),
        ([0.62, 0.10, 0.10, 0.8], [1.0, 0.9, 0.7]),
        ([-0.20, 0.018, 0.50, 0.0], [1.0, 1.0, 1.0]),
    ];
    let base = [c[0] * c[0] + 0.02, c[1] * c[1] + 0.02, c[2] * c[2] + 0.02];
    let light = Frame::from_fn(w.div_ceil(STEP), h.div_ceil(STEP), |x, y| {
        let x = ((x as f32 + 0.5) * STEP as f32 / h as f32) - wide * 0.5;
        let y = ((y as f32 + 0.5) * STEP as f32 / h as f32) - 0.5;
        let (dx, dy) = (x - fx, y - fy);
        let r2 = dx * dx + dy * dy;
        let core = 0.0022 * burst / (r2 + 0.00035);
        let halo = 0.050 * burst / (r2 * 5.0 + 0.10);
        // The long thin streak of an anamorphic lens, with a softer one around it.
        let along = 1.0 / (1.0 + dx * dx * 1.6);
        let s1 = 0.000042 * burst / (dy * dy + 0.000032);
        let s2 = 0.00085 / (dy * dy + 0.0016);
        let streak = along * along * (s1 * 0.95 + s2 * 0.75);
        let shared = halo + core;
        let mut s = [shared * 0.9, shared * 0.95, shared];
        // White in the middle, coloured further out.
        let white = core * 0.9 + s1 * along * along * 0.35;
        for i in 0..3 {
            s[i] = (s[i] + streak * 1.4) * base[i] + white;
        }
        for (g, tint) in &ghosts {
            let (gx, gy) = (x - fx * -g[0], y - fy * -g[0]);
            let d = (gx * gx + gy * gy).sqrt() / g[1];
            if d < 1.15 {
                let disc = smooth(1.05, 0.95, d) * (1.0 - g[3] + g[3] * d * d * d * d);
                for i in 0..3 {
                    s[i] += disc * g[2] * 0.95 * tint[i] * (0.30 + 0.70 * base[i]);
                }
            }
        }
        [1.0 - (-s[0] * power).exp(), 1.0 - (-s[1] * power).exp(), 1.0 - (-s[2] * power).exp(), 0.0]
    });
    let edge = (fx / wide + 0.5) * w as f32;
    let soft = 0.17 * w as f32;
    wash(from, to, |x, _| smooth(edge + soft, edge - soft, x as f32 + 0.5), 0.12 * power.min(3.0), &light, STEP)
}
