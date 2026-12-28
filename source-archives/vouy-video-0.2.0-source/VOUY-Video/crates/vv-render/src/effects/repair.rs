//! Noise, flicker and shaky cameras.

use super::EffectContext;
use super::blur::{gauss_buf, grow, shrink};
use super::simd::V;
use super::util::*;
use crate::track::{CameraPath, chain, undo};
use rayon::prelude::*;
use std::sync::Arc;
use vv_frame::{Frame, luma};

/// Another moment for the denoiser: its brightness, a smoothed copy to compare with, and its weight.
struct Moment {
    light: Plane,
    guide: Plane,
    frame: Arc<Frame>,
    weight: f32,
}

fn light_of(f: &Frame) -> Plane {
    Plane::of(f, |p| luma([p[0], p[1], p[2]]))
}

/// Averages each pixel with others whose surroundings look alike (non-local means). `spatial` and `temporal` are
/// the noise levels to remove. Also returns how much each moment counted at each pixel.
fn alike(light: &Plane, guide: &Plane, spatial: f32, temporal: f32, moments: &[Moment]) -> (Plane, Vec<Plane>) {
    let (w, h) = (light.w, light.h);
    const BAND: usize = 32;
    let mut out = Plane::raw(w, h);
    let mut shares: Vec<Plane> = moments.iter().map(|_| Plane::raw(w, h)).collect();
    let mut offsets: Vec<(i32, i32)> = vec![];
    if spatial > 0.0 {
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                if (dx, dy) != (0, 0) {
                    offsets.push((dx, dy));
                }
            }
        }
    }
    let scale = |sigma: f32| 1.0 / (9.0 * 7.0 * sigma * sigma).max(1e-9);
    let mut bands: Vec<Vec<&mut [f32]>> = shares.iter_mut().map(|s| s.flat_mut().chunks_mut(w * BAND).collect()).collect();
    let count = h.div_ceil(BAND);
    let mut jobs: Vec<Vec<&mut [f32]>> = (0..count).map(|_| vec![]).collect();
    for b in bands.iter_mut() {
        for (job, part) in jobs.iter_mut().zip(b.drain(..)) {
            job.push(part);
        }
    }
    out.flat_mut().par_chunks_mut(w * BAND).zip(jobs).enumerate().for_each(|(b, (band, mut parts))| {
        let y0 = b * BAND;
        let rows = band.len() / w;
        let clamp = |y: i32| y.clamp(0, h as i32 - 1) as usize;
        let mut weight = vec![1.0f32; band.len()];
        for (i, row) in band.chunks_mut(w).enumerate() {
            row.copy_from_slice(light.line(y0 + i));
        }
        // Three rows of squared differences, already summed over three columns.
        let mut diff = vec![vec![0.0f32; w]; 3];
        let mut raw = vec![0.0f32; w + 2];
        let mut moved = vec![0.0f32; w + 4];
        let mut run = |with: &Plane, value: &Plane, dx: i32, dy: i32, k: f32, gain: f32, mut note: Option<&mut [f32]>| {
            for j in 0..rows + 2 {
                let y = y0 as i32 + j as i32 - 1;
                let a = guide.line(clamp(y));
                let b = with.line(clamp(y + dy));
                // The other row with two repeated pixels on each side.
                moved[2..w + 2].copy_from_slice(b);
                (moved[0], moved[1], moved[w + 2], moved[w + 3]) = (b[0], b[0], b[w - 1], b[w - 1]);
                let shift = &moved[(2 + dx) as usize..][..w];
                raw[1..w + 1].iter_mut().zip(a).zip(shift).for_each(|((o, a), b)| *o = (a - b) * (a - b));
                (raw[0], raw[w + 1]) = (raw[1], raw[w]);
                let d = &mut diff[j % 3];
                for (((o, a), b), c) in d.iter_mut().zip(&raw[..w]).zip(&raw[1..w + 1]).zip(&raw[2..]) {
                    *o = a + b + c;
                }
                if j < 2 {
                    continue;
                }
                let i = j - 2;
                let v = value.line(clamp((y0 + i) as i32 + dy));
                moved[2..w + 2].copy_from_slice(v);
                (moved[0], moved[1], moved[w + 2], moved[w + 3]) = (v[0], v[0], v[w - 1], v[w - 1]);
                let v = &moved[(2 + dx) as usize..][..w];
                let (o, n) = (&mut band[i * w..(i + 1) * w], &mut weight[i * w..(i + 1) * w]);
                let (d0, d1, d2) = (&diff[0], &diff[1], &diff[2]);
                for x in 0..w {
                    let t = 1.0 - (d0[x] + d1[x] + d2[x]) * k;
                    let t = if t > 0.0 { t } else { 0.0 };
                    let t = t * t * gain;
                    o[x] += v[x] * t;
                    n[x] += t;
                }
                if let Some(note) = note.as_deref_mut() {
                    for (x, o) in note[i * w..(i + 1) * w].iter_mut().enumerate() {
                        let t = (1.0 - (d0[x] + d1[x] + d2[x]) * k).max(0.0);
                        *o = t * t * gain;
                    }
                }
            }
        };
        let k = scale(spatial);
        for (dx, dy) in &offsets {
            run(guide, light, *dx, *dy, k, 1.0, None);
        }
        let k = scale(temporal);
        for (m, part) in moments.iter().zip(parts.iter_mut()) {
            run(&m.guide, &m.light, 0, 0, k, m.weight, Some(part));
        }
        band.iter_mut().zip(&weight).for_each(|(o, n)| *o /= n);
    });
    (out, shares)
}

pub fn denoise(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (kl, kc, kt) = (p.num("luma") / 100.0, p.num("chroma") / 100.0, p.num("temporal") / 100.0);
    if kl <= 0.0 && kc <= 0.0 && kt <= 0.0 {
        return input;
    }
    let (w, h) = input.size();
    // A smaller preview has already averaged part of the noise away.
    let left = cx.scale.clamp(0.25, 1.0);
    let level = |k: f32| if k > 0.0 { (0.003 + 0.055 * k.powf(1.4)) * left } else { 0.0 };
    let light = light_of(&input);
    let guide = gauss_buf(&light, 0.6, Edge::Repeat);
    let moments: Vec<Moment> = if kt > 0.0 {
        let reach: &[f64] = if kt > 0.5 { &[-1.0, 1.0, -2.0, 2.0] } else { &[-1.0, 1.0] };
        reach
            .iter()
            .filter_map(|d| (cx.other)(cx.frame + d).filter(|f| f.size() == input.size()))
            .map(|frame| {
                let light = light_of(&frame);
                Moment { guide: gauss_buf(&light, 0.6, Edge::Repeat), light, frame, weight: 0.6 + kt * 1.4 }
            })
            .collect()
    } else {
        vec![]
    };
    let (clean, shares) = alike(&light, &guide, level(kl), level(kt.max(kl)), &moments);
    drop(guide);
    let ycc = |p: &[f32; 4]| {
        let y = luma([p[0], p[1], p[2]]);
        [y, (p[2] - y) / 1.8556, (p[0] - y) / 1.5748]
    };
    // Colour noise is coarse and the eye barely sees fine colour, so it is cleaned at half size.
    let mut tone = Buf::<4>::raw(w, h);
    tone.rows().for_each(|(y, r)| {
        for (x, (o, p)) in r.iter_mut().zip(input.row(y)).enumerate() {
            let mut c = ycc(p);
            if !moments.is_empty() {
                let mut n = 1.0;
                for (m, s) in moments.iter().zip(&shares) {
                    let k = s.line(y)[x];
                    if k > 0.0 {
                        let q = ycc(&m.frame.at(x, y));
                        c[1] += q[1] * k;
                        c[2] += q[2] * k;
                        n += k;
                    }
                }
                c[1] /= n;
                c[2] /= n;
            }
            *o = [c[1], c[2], clean.line(y)[x], 0.0];
        }
    });
    let mut full = Buf::<4>::raw(w, h);
    if kc > 0.0 {
        let mut low = shrink(tone.px(), w, h, 2, 2, Edge::Repeat);
        let s = level(kc) * 1.4 + 0.004;
        let (kd, ky) = (1.0 / (7.0 * s * s), 1.0 / (60.0 * s * s));
        for step in [1i32, 2, 4] {
            let src = low;
            let (lw, lh) = (src.w, src.h);
            let mut next = Buf::<4>::raw(lw, lh);
            next.rows().for_each(|(y, r)| {
                let rows = [-step, 0, step].map(|d| src.row((y as i32 + d).clamp(0, lh as i32 - 1) as usize));
                for (x, o) in r.iter_mut().enumerate() {
                    let c = rows[1][x];
                    let v = V::of(&c);
                    let mut t = v;
                    let mut n = 1.0;
                    let cols = [x.saturating_sub(step as usize), x, (x + step as usize).min(lw - 1)];
                    for (j, row) in rows.iter().enumerate() {
                        for (i, cx) in cols.iter().enumerate() {
                            if i == 1 && j == 1 {
                                continue;
                            }
                            let q = &row[*cx];
                            let (a, b, l) = (q[0] - c[0], q[1] - c[1], q[2] - c[2]);
                            let k = (1.0 - (a * a + b * b) * kd - l * l * ky).max(0.0);
                            t += V::of(q) * k;
                            n += k;
                        }
                    }
                    let mut q = (t * (1.0 / n)).px();
                    q[2] = c[2];
                    *o = q;
                }
            });
            low = next;
        }
        grow(&low, 2, 2, w, h, full.px_mut(), Edge::Repeat);
    }
    let whole = (kc * 2.5).min(1.0);
    input.rows_mut().for_each(|(y, row)| {
        for (x, p) in row.iter_mut().enumerate() {
            let l = clean.line(y)[x];
            let t = tone.row(y)[x];
            let (mut cb, mut cr) = (t[0], t[1]);
            if whole > 0.0 {
                let f = full.row(y)[x];
                (cb, cr) = (mix(cb, f[0], whole), mix(cr, f[1], whole));
            }
            let (r, b) = (l + 1.5748 * cr, l + 1.8556 * cb);
            *p = [r.max(0.0), ((l - 0.2126 * r - 0.0722 * b) / 0.7152).max(0.0), b.max(0.0), p[3]];
        }
    });
    input
}

/// Mean colour of a sparse grid of pixels.
fn average(f: &Frame) -> [f32; 3] {
    let step = (f.height() / 135).max(1);
    let (mut s, mut n) = ([0.0f64; 3], 1e-6f64);
    for y in (step / 2..f.height()).step_by(step) {
        for p in f.row(y).iter().skip(step / 2).step_by(step) {
            for i in 0..3 {
                s[i] += p[i].min(1.0) as f64;
            }
            n += p[3] as f64;
        }
    }
    s.map(|v| (v / n) as f32)
}

pub fn deflicker(mut input: Frame, cx: &EffectContext) -> Frame {
    let k = (cx.params.num("amount") / 100.0).clamp(0.0, 1.0);
    if k <= 0.0 {
        return input;
    }
    let now = average(&input);
    let (mut sum, mut total) = (now, 1.0f32);
    for side in [-1.0, 1.0] {
        let mut last = now;
        for i in 1..=5 {
            let Some(f) = (cx.other)(cx.frame + side * i as f64) else { break };
            let a = average(&f);
            // A cut is not flicker.
            if (0..3).any(|c| (a[c] - last[c]).abs() > 0.16) {
                break;
            }
            let w = (-(i * i) as f32 / 14.0).exp();
            for c in 0..3 {
                sum[c] += a[c] * w;
            }
            total += w;
            last = a;
        }
    }
    let g: [f32; 3] = std::array::from_fn(|c| 1.0 + ((sum[c] / total + 0.004) / (now[c] + 0.004) - 1.0).clamp(-0.5, 1.0) * k);
    let g = V::of(&[g[0], g[1], g[2], 1.0]);
    input.map(|p| (V::of(&p) * g).px());
    input
}

pub fn stabilize(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let zoom = 1.0 + p.num("zoom").max(0.0) / 100.0;
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt([0.5, 0.5]);
    let stored: Option<CameraPath> = serde_json::from_str(&p.text("data")).ok();
    let camera = stored.map(Arc::new).or_else(|| cx.media.and_then(|(m, _)| cx.sources.stabilization(m)));
    let Some(camera) = camera.filter(|c| c.steps.len() > 1 && c.fps > 0.0) else {
        return input;
    };
    let way = &camera.steps;
    let t = cx.media.map_or(cx.seconds, |m| m.1) * camera.fps;
    let read = |t: f64| {
        let t = t.clamp(0.0, (way.len() - 1) as f64);
        let i = (t as usize).min(way.len() - 2);
        let f = (t - i as f64) as f32;
        // Scale is averaged as a logarithm, so growing and shrinking weigh the same.
        let at = |i: usize| if way[i].iter().all(|v| v.is_finite()) { [way[i][0], way[i][1], way[i][2], way[i][3].clamp(1e-3, 1e3).ln()] } else { [0.0; 4] };
        let (a, b) = (at(i), at(i + 1));
        std::array::from_fn::<f32, 4, _>(|k| mix(a[k], b[k], f))
    };
    let sigma = (p.num("smoothness") / 100.0).max(0.0).powf(1.5) as f64 * 2.5 * camera.fps;
    let here = read(t);
    let mut calm = here;
    if sigma > 0.05 {
        let reach = (sigma * 3.0).ceil() as i64;
        let (mut s, mut n) = ([0.0f64; 4], 0.0);
        for i in -reach..=reach {
            let w = (-((i * i) as f64) / (2.0 * sigma * sigma)).exp();
            // Beyond the ends the path is mirrored around its last point, which keeps a pan moving at the same pace.
            let u = t + i as f64;
            let end = (way.len() - 1) as f64;
            let v = if u < 0.0 {
                let (a, b) = (read(0.0), read(-u));
                std::array::from_fn(|k| 2.0 * a[k] - b[k])
            } else if u > end {
                let (a, b) = (read(end), read(2.0 * end - u));
                std::array::from_fn(|k| 2.0 * a[k] - b[k])
            } else {
                read(u)
            };
            for (s, v) in s.iter_mut().zip(v) {
                *s += v as f64 * w;
            }
            n += w;
        }
        calm = s.map(|v| (v / n) as f32);
    }
    let whole = |m: [f32; 4]| [m[0], m[1], m[2], m[3].exp()];
    let (now, want) = (whole(here), whole(calm));
    // The move that carries this frame from the shaky path to the calm one.
    let mut d = if p.bool("rotation") {
        chain(undo(now), want)
    } else {
        [want[0] - now[0] * want[3] / now[3], want[1] - now[1] * want[3] / now[3], 0.0, want[3] / now[3]]
    };
    d[3] = d[3].ln();
    if zoom > 1.004 {
        // The crop leaves a border to move in. Larger corrections bend toward that limit, so no edge shows and nothing jumps.
        let free = 1.0 - 1.0 / zoom;
        let (bx, by) = (free * 0.5, free * 0.5 * g.ih / g.iw);
        let soft = |v: f32, limit: f32| limit * (v / limit).tanh();
        let turn = by.min(bx) * 0.7;
        d[2] = soft(d[2], turn);
        d[3] = soft(d[3], free * 0.15);
        let used = d[2].abs() * 0.5 + d[3].abs() * 0.5;
        d[0] = soft(d[0], (bx - used * g.ih / g.iw).max(1e-4));
        d[1] = soft(d[1], (by - used).max(1e-4));
    }
    if d.iter().all(|v| v.abs() < 1e-6) && zoom <= 1.0 {
        return input;
    }
    let (s, c) = (-d[2]).sin_cos();
    let k = (-d[3]).exp() / zoom;
    let (sx, sy) = (d[0] * g.iw, d[1] * g.iw);
    warp(&input, Edge::Mirror, true, |x, y| {
        let (u, v) = (x - ox - sx * zoom, y - oy - sy * zoom);
        (ox + (u * c - v * s) * k, oy + (u * s + v * c) * k)
    })
}
