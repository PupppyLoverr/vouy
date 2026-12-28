//! Ink, burning film, focus pulls, water and a flow morph.

use super::TransitionContext;
use super::kit::*;
use super::simd::V;
use rayon::prelude::*;
use vv_frame::{Frame, Px};

/// Turns a field into an order from 0 to 1, so that the edge starts and ends with the picture.
struct Order {
    field: Field,
    low: f32,
    k: f32,
}

impl Order {
    fn new(field: Field) -> Order {
        let (low, high) = field.values().iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        Order { low, k: 1.0 / (high - low).max(1e-6), field }
    }

    #[inline(always)]
    fn row(&self, y: usize, tmp: &mut Vec<f32>, out: &mut [f32]) {
        self.field.row(y, tmp, out);
        out.iter_mut().for_each(|v| *v = (*v - self.low) * self.k);
    }
}

/// Drops of ink that spread and run into each other. The new picture shows inside, behind a dark, bleeding rim.
pub fn ink(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = from.size();
    let hf = h as f32;
    let seed = cx.params.num("seed") as u32;
    let scale = cx.params.num("scale").max(0.1);
    let soft = cx.params.num("softness").clamp(0.0, 1.0);
    let wide = w as f32 / hf;
    // The first drop lands near the middle and the others follow around it.
    let drops: Vec<[f32; 4]> = (0..7)
        .map(|i| {
            let r = |n: i32| rnd(i, n, seed);
            if i == 0 { [wide * (0.42 + 0.16 * r(1)), 0.42 + 0.16 * r(2), 0.0, 1.0] } else { [wide * r(1), r(2), 0.10 + 0.30 * r(3), 0.8 + 0.5 * r(4)] }
        })
        .collect();
    let time = t * 0.7;
    let field = Order::new(Field::new(w, h, 4, |x, y| {
        let (x, y) = (x / hf, y / hf);
        let (sx, sy) = (x * scale, y * scale);
        // Noise that moves other noise gives the curls of a liquid.
        let wx = fbm(sx, sy, time, 3, seed);
        let wy = fbm(sx + 5.2, sy + 1.3, time, 3, seed ^ 77);
        let fine = fbm(sx * 1.6 + wx * 1.7, sy * 1.6 + wy * 1.7, time, 4, seed ^ 191);
        let bend = 0.42 / scale.max(1.0).sqrt();
        let (px, py) = (x + wx * bend, y + wy * bend);
        // Smooth minimum over the drops.
        let sum: f32 = drops.iter().map(|d| (-9.0 * (((px - d[0]).powi(2) + (py - d[1]).powi(2)).sqrt() / d[3] + d[2])).exp()).sum();
        -sum.ln() / 9.0 + fine * 0.17
    }));
    let width = 0.010 + soft * 0.30;
    let rim = 0.10 + soft * 0.1;
    let e = -width + (1.0 + width * 2.0 + rim) * (t * 0.55 + t * t * 0.45);
    let live = smooth(0.0, 0.06, t);
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each_init(
        || (vec![0.0f32; w], vec![]),
        |(m, tmp), (y, row)| {
            field.row(y, tmp, m);
            for (((o, a), b), v) in row.iter_mut().zip(from.row(y)).zip(to.row(y)).zip(m.iter()) {
                let d = (e - v) / width;
                if d <= -1.0 - 3.0 * rim / width {
                    *o = *a;
                    continue;
                }
                let k = smooth(-1.0, 1.0, d);
                // Wet paper darkens ahead of the edge while the picture stays readable, and pigment gathers in a thin line right at it.
                let ahead = ((v - e) / rim).max(0.0);
                let wet = live * (0.34 * (-ahead * 1.6).exp() + 0.26 * (-ahead * ahead * 60.0).exp());
                let behind = ((e - v) / rim).max(0.0);
                let line = live * 0.34 * (-behind * 7.0).exp();
                // Blue goes last, as it does in thinned black ink.
                let tint = |k: f32| V::new(&[1.0 - k, 1.0 - k * 0.93, 1.0 - k * 0.80, 1.0]);
                *o = (V::new(a) * tint(wet)).lerp(V::new(b) * tint(line), k).px();
            }
        },
    );
    out
}

/// Film that catches fire: it browns, chars and glows along a ragged edge while sparks rise.
pub fn burn(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = from.size();
    let hf = h as f32;
    let seed = cx.params.num("seed") as u32;
    let scale = cx.params.num("scale").max(0.1);
    let color = cx.params.color("color");
    let c = [color[0], color[1], color[2]];
    let wide = w as f32 / hf;
    let holes: Vec<[f32; 3]> =
        (0..5).map(|i| [wide * (0.1 + 0.8 * rnd(i, 1, seed)), 0.1 + 0.8 * rnd(i, 2, seed), 0.35 * rnd(i, 3, seed) * (i > 0) as i32 as f32]).collect();
    let field = Order::new(Field::new(w, h, 3, |x, y| {
        let (x, y) = (x / hf, y / hf);
        let base = fbm(x * scale * 0.8, y * scale * 0.8, 0.0, 3, seed);
        let rag = fbm(x * scale * 3.1, y * scale * 3.1, 0.0, 4, seed ^ 31);
        let sum: f32 = holes.iter().map(|d| (-7.0 * (((x - d[0]).powi(2) + (y - d[1]).powi(2)).sqrt() + d[2])).exp()).sum();
        -sum.ln() / 7.0 + base * 0.30 + rag * 0.10
    }));
    let seconds = cx.elapsed(t) / cx.fps.max(1.0) as f32;
    let flicker = Field::new(w, h, 16, |x, y| 0.75 + 0.5 * noise(x / hf * 6.0, y / hf * 6.0 + seconds * 1.2, seconds * 7.0, seed ^ 5));
    let live = smooth(0.0, 0.05, t) * smooth(1.0, 0.95, t);
    let e = -0.10 + 1.32 * (t * 0.6 + t * t * 0.4);
    let top = ceiling(from, to);
    // Light by distance from the edge, looked up instead of worked out for every pixel. Index 0 is a full unit behind the edge.
    const STEPS: usize = 2048;
    let hot: Vec<Px> = (0..=STEPS)
        .map(|i| {
            let d = i as f32 / STEPS as f32 * 2.0 - 1.0;
            let ember = (-(d / 0.0085).powi(2)).exp();
            let near = (-(d.abs() / 0.030)).exp() * 0.55;
            let halo = (-(d.abs() / 0.13)).exp() * 0.30;
            let mut l = glow(c, (ember * 2.4 + near * 1.3 + halo * 0.9) * live);
            // The thin core is hotter than the chosen colour.
            let core = (-(d / 0.0028).powi(2)).exp() * live;
            for (v, hot) in l.iter_mut().zip([1.0, 0.66, 0.22]) {
                *v = v.max(core * hot);
            }
            l
        })
        .collect();
    let (aw, ah) = (w as f32, hf);
    let sparks: Vec<[f32; 4]> = (0..90)
        .filter_map(|i| {
            let r = |n: i32| rnd(i, n, seed ^ 0x51);
            let born = r(1) * 0.85;
            let age = (t - born) / (0.12 + 0.2 * r(2));
            if !(0.0..1.0).contains(&age) {
                return None;
            }
            let x = r(3) * aw + (age * 5.0 + r(4) * TAU).sin() * 0.02 * ah + (r(5) - 0.5) * 0.25 * ah * age;
            let y = r(6) * ah * 1.1 - age * (0.25 + 0.45 * r(7)) * ah;
            Some([x, y, (1.0 + 2.2 * r(8)) * ah / 1080.0, (1.0 - age).sqrt() * live])
        })
        .collect();
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each_init(
        || (vec![0.0f32; w], vec![0.0f32; w], vec![]),
        |(m, f, tmp), (y, row)| {
            field.row(y, tmp, m);
            flicker.row(y, tmp, f);
            for ((((o, a), b), v), f) in row.iter_mut().zip(from.row(y)).zip(to.row(y)).zip(m.iter()).zip(f.iter()) {
                // Positive ahead of the fire, negative where the film has gone.
                let d = v - e;
                let gone = smooth(0.0025, -0.0025, d);
                let mut p = V::zero();
                if gone < 1.0 {
                    let brown = live * (-(d.max(0.0) / 0.085)).exp();
                    let char = 1.0 - live * smooth(0.075, 0.018, d) * 0.97;
                    let tint = V::new(&[1.0 - 0.30 * brown, 1.0 - 0.60 * brown, 1.0 - 0.85 * brown, 1.0]);
                    p = V::new(a).light() * tint;
                    p = p.shade(char);
                }
                if gone > 0.0 {
                    p = p.lerp(V::new(b).light(), gone);
                }
                let i = ((d.clamp(-1.0, 1.0) * 0.5 + 0.5) * STEPS as f32) as usize;
                *o = lit(p, V::new(&hot[i]) * f.clamp(0.4, 1.0), top).unlight().px();
            }
            let py = y as f32 + 0.5;
            for s in &sparks {
                let reach = s[2] * 5.0;
                if (py - s[1]).abs() > reach {
                    continue;
                }
                let (x0, x1) = ((s[0] - reach).max(0.0) as usize, (s[0] + reach).clamp(0.0, aw) as usize);
                for (x, o) in row.iter_mut().enumerate().take(x1).skip(x0) {
                    let d = (((x as f32 + 0.5 - s[0]).powi(2) + (py - s[1]).powi(2)).sqrt() / s[2]).max(0.0);
                    let core = smooth(1.3, 0.4, d);
                    let l = glow(c, s[3] * (core * 9.0 + (-d * 1.1).exp() * 1.1));
                    let l = V::new(&[l[0].max(core * s[3]), l[1].max(core * s[3] * 0.8), l[2].max(core * s[3] * 0.4), 0.0]);
                    *o = lit(V::new(o).light(), l, top).unlight().px();
                }
            }
        },
    );
    out
}

/// Bright spots count for more, so they open into discs the way lights do in front of a lens.
fn swell(f: &mut Frame, gain: f32) {
    let one = V::new(&[1.0, 1.0, 1.0, 1.0]);
    f.pixels_mut().par_chunks_mut(1 << 13).for_each(|c| {
        for p in c {
            let v = V::new(p);
            let m = p[0].max(p[1]).max(p[2]) * gain;
            *p = v.over((one - V::splat(m)).max(V::splat(0.05))).px();
        }
    });
}

/// A blurred shot for the focus pull. Colour is stored divided by `1 - gain * brightest`, with alpha treated the same way.
fn open_lens(f: &Frame, radius: f32, gain: f32) -> Low {
    let level = (radius / 9.0).max(1.0).log2().ceil() as usize;
    let level = level.min((f.height().min(f.width()) as f32 / 16.0).max(1.0).log2() as usize);
    let mut lit = if level == 0 {
        let mut lit = Frame::raw(f.width(), f.height());
        lit.rows_mut().for_each(|(y, row)| row.iter_mut().zip(f.row(y)).for_each(|(o, p)| *o = V::new(p).light().px()));
        lit
    } else {
        shrink(f, level)
    };
    swell(&mut lit, gain);
    let factor = 1usize << level;
    Low { frame: disc_here(&lit, radius / factor as f32), factor }
}

pub fn defocus(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = from.size();
    // Focus drifts off slowly, is lost quickly and snaps back in.
    let bell = (PI * t).sin();
    let radius = cx.params.num("radius") * cx.scale * bell.powf(1.6);
    let top = ceiling(from, to);
    let gain = 0.86 / (top * top);
    let k = smooth(0.40, 0.60, t);
    if radius < 0.6 {
        return if t < 0.5 { from.clone() } else { to.clone() };
    }
    let a = (k < 1.0).then(|| open_lens(from, radius, gain));
    let b = (k > 0.0).then(|| open_lens(to, radius, gain));
    // Lenses breathe: the view widens a little as the focus moves.
    let breath = 1.0 + 0.035 * bell * bell * (radius / (h as f32 * 0.037)).min(1.0);
    let ups = [&a, &b].map(|l| l.as_ref().map(|l| Up::zoomed(&l.frame, (w, h), l.factor, breath)));
    // Undoes `swell` after the blur.
    let settle = |v: V| {
        let p = v.px();
        let m = p[0].max(p[1]).max(p[2]);
        // Where colours mix, the brightest channel alone falls short of the weight. Opaque areas come out above 1 by just that.
        let k = 1.0 / (1.0 + gain * m);
        v * (k / (p[3] * k).max(1.0))
    };
    // Thin blur mixes with the sharp picture so that focus is lost gradually.
    let bite = smooth(0.6, 1.8, radius);
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        scratch(|tmp, other, _| {
            let both = matches!(ups, [Some(_), Some(_)]);
            let first = ups[0].as_ref().or(ups[1].as_ref()).unwrap();
            first.row(y, tmp, row);
            if both {
                other.resize(w, [0.0; 4]);
                ups[1].as_ref().unwrap().row(y, tmp, other);
            }
            let sharp = if t < 0.5 { from.row(y) } else { to.row(y) };
            for (x, o) in row.iter_mut().enumerate() {
                let mut v = settle(V::new(o));
                if both {
                    v = v.lerp(settle(V::new(&other[x])), k);
                }
                v = v.unlight();
                *o = if bite < 1.0 { V::new(&sharp[x]).lerp(v, bite) } else { v }.px();
            }
        })
    });
    out
}

/// A ring of water runs out from a point and leaves the new picture behind it.
pub fn ripple(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = (from.width() as f32, from.height() as f32);
    let [cx0, cy0] = cx.params.point("center");
    let (px, py) = (cx0 * w, cy0 * h);
    let reach = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].iter().map(|c| (c.0 - px).hypot(c.1 - py)).fold(1.0, f32::max);
    let wave = 0.105 * h;
    let band = wave * 2.4;
    let front = -band + (reach + band * 2.0) * t;
    let height = cx.params.num("height") * h * 2.2;
    let (a, b) = (Tex::new(from), Tex::new(to));
    let top = ceiling(from, to);
    let mut out = Frame::raw(from.width(), from.height());
    out.rows_mut().for_each(|(y, row)| {
        let fy = y as f32 + 0.5;
        let dy = fy - py;
        for (x, o) in row.iter_mut().enumerate() {
            let fx = x as f32 + 0.5;
            let dx = fx - px;
            let r = (dx * dx + dy * dy).sqrt();
            let d = r - front;
            if d.abs() >= band {
                *o = if d > 0.0 { from.at(x, y) } else { to.at(x, y) };
                continue;
            }
            // Rings fade in towards the front and trail off behind it.
            let edge = 1.0 - (d / band) * (d / band);
            let power = edge * edge;
            let phase = d / wave * TAU;
            let (sn, cs) = phase.sin_cos();
            let push = height * power * cs * (r / (r + wave)).min(1.0);
            let k = push / r.max(1.0);
            let (sx, sy) = (fx + dx * k, fy + dy * k);
            let mix = smooth(wave * 0.35, -wave * 0.35, d);
            let mut v = V::zero();
            if mix < 1.0 {
                v = a.bounce(sx, sy).light();
            }
            if mix > 0.0 {
                v = v.lerp(b.bounce(sx, sy).light(), mix);
            }
            // Slopes that face the light at the top left shine, the others fall dark.
            let slope = -sn * power * (height / wave).min(1.5);
            let facing = slope * -(dx * 0.6 + dy * 0.8) / r.max(1.0);
            let shine = (facing.max(0.0) * 1.1).powi(2).min(0.8);
            v = v.shade(1.0 + 0.55 * facing.clamp(-0.9, 0.9));
            *o = lit(v.min(v.alpha() * (top * top)), V::new(&[shine, shine, shine, 0.0]), top).unlight().px();
        }
    });
    out
}
