//! Pictures as objects in space: cube, card, folded paper and a peeling page.

use super::kit::*;
use super::simd::V;
use super::{Dir, TransitionContext};
use rayon::prelude::*;
use vv_frame::Frame;

/// Distance from the eye to the screen, in picture lengths along the movement.
const EYE: f32 = 1.9;

/// A flat piece seen from its thin side: from one end to the other as [across, depth], in picture lengths, with the screen at depth 0.
#[derive(Clone, Copy)]
struct Plank {
    ends: [[f32; 2]; 2],
    /// Which picture is on it, and the part of the picture between its ends.
    picture: usize,
    part: [f32; 2],
    shade: f32,
}

/// What one line of the screen sees.
#[derive(Clone, Copy)]
struct Hit {
    picture: usize,
    /// Pixels along the movement, and how many picture pixels one screen pixel covers.
    u: f32,
    span: f32,
    /// How much smaller things look there.
    far: f32,
    shade: f32,
    cover: f32,
}

/// The nearest planks behind every line of the screen, front to back.
fn trace(planks: &[Plank], n: usize) -> Vec<[Option<Hit>; 2]> {
    let nf = n as f32;
    let solve = |p: &Plank, s: f32| {
        let ([x0, z0], [x1, z1]) = (p.ends[0], p.ends[1]);
        let q = (s * (1.0 + z0 / EYE) - x0) / ((x1 - x0) - s * (z1 - z0) / EYE);
        (q, 1.0 + (z0 + q * (z1 - z0)) / EYE)
    };
    (0..n)
        .map(|i| {
            let s = (i as f32 + 0.5) / nf - 0.5;
            let mut hits: [Option<Hit>; 2] = [None, None];
            for p in planks {
                let (q, far) = solve(p, s);
                if !q.is_finite() || far <= 0.05 {
                    continue;
                }
                let step = (solve(p, s + 0.5 / nf).0 - solve(p, s - 0.5 / nf).0).abs().max(1e-7);
                let cover = (q / step + 0.5).min((1.0 - q) / step + 0.5).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let q = q.clamp(0.0, 1.0);
                let long = (p.part[1] - p.part[0]).abs();
                let hit = Hit { picture: p.picture, u: lerp(p.part[0], p.part[1], q) * nf, span: step * long * nf, far, shade: p.shade, cover };
                match &hits[0] {
                    Some(h) if h.far <= far => {
                        if hits[1].is_none_or(|h| far < h.far) {
                            hits[1] = Some(hit);
                        }
                    }
                    _ => {
                        hits[1] = hits[0];
                        hits[0] = Some(hit);
                    }
                }
            }
            hits
        })
        .collect()
}

/// Reads a hit, averaging along the squeezed axis.
#[inline(always)]
fn read(t: &Tex, h: &Hit, v: f32, vertical: bool) -> V {
    let taps = (h.span.ceil() as i32).clamp(1, 12);
    let mut sum = V::zero();
    for i in 0..taps {
        let u = h.u + h.span * ((i as f32 + 0.5) / taps as f32 - 0.5) * (taps > 1) as i32 as f32;
        sum += if vertical { t.clamp(v, u) } else { t.clamp(u, v) };
    }
    (sum * (1.0 / taps as f32)).shade(h.shade)
}

/// Draws traced lines. `behind` fills what stays open, given the pixel position; the default is nothing.
fn draw(pictures: [&Frame; 2], vertical: bool, hits: &[[Option<Hit>; 2]], behind: impl Fn(usize, usize) -> V + Sync) -> Frame {
    let (w, h) = pictures[0].size();
    let tex = pictures.map(Tex::new);
    let across = if vertical { w } else { h } as f32;
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (line, c) = if vertical { (y, x) } else { (x, y) };
            let mut sum = V::zero();
            let mut left = 1.0;
            for hit in hits[line].iter().flatten() {
                let v = (c as f32 + 0.5 - across * 0.5) * hit.far + across * 0.5;
                let cover = hit.cover * ((v.min(across - v)) / hit.far + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    sum += read(&tex[hit.picture], hit, v, vertical) * (cover * left);
                    left *= 1.0 - cover;
                }
            }
            if left > 0.0 {
                sum += behind(x, y) * left;
            }
            *o = sum.px();
        }
    });
    out
}

/// Turns the table around for moves to the right and down, which run against the pixel order.
fn face(dir: Dir, planks: &mut [Plank]) {
    if dir.flipped() {
        for p in planks {
            for e in &mut p.ends {
                e[0] = -e[0];
            }
            p.part = p.part.map(|v| 1.0 - v);
        }
    }
}

pub fn cube(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let dir = cx.dir();
    let (s, c) = (t * PI / 2.0).sin_cos();
    let spin = |x: f32, z: f32| [x * c + z * s, -x * s + z * c];
    let corners = [spin(-0.5, -0.5), spin(0.5, -0.5), spin(0.5, 0.5)];
    // The cube backs away so that its nearest edge never comes through the screen.
    let near = corners.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    let back = -near + 0.10 * (PI * t).sin();
    let at = |i: usize| [corners[i][0], corners[i][1] + back];
    let light = |facing: f32| 0.30 + 0.70 * facing.max(0.0).powf(0.8);
    let mut planks = [
        Plank { ends: [at(0), at(1)], picture: 0, part: [0.0, 1.0], shade: light(c) },
        Plank { ends: [at(1), at(2)], picture: 1, part: [0.0, 1.0], shade: light(s) },
    ];
    face(dir, &mut planks);
    let n = if dir.vertical() { from.height() } else { from.width() };
    draw([from, to], dir.vertical(), &trace(&planks, n), |_, _| V::zero())
}

pub fn flip(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let dir = cx.dir();
    let (s, c) = (t * PI).sin_cos();
    let back = 0.5 * s + 0.12 * s * s;
    let first = t < 0.5;
    let (x, z) = (0.5 * c.abs(), if first { 0.5 * s } else { -0.5 * s });
    // A sheen passes over the card just before it turns edge on and just after.
    let sheen = 0.25 * (-((c.abs() - 0.55) / 0.18).powi(2)).exp() * if first { 0.0 } else { 1.0 };
    let shade = 0.28 + 0.72 * c.abs().powf(0.7) + sheen;
    let mut planks = [Plank { ends: [[-x, back - z], [x, back + z]], picture: !first as usize, part: [0.0, 1.0], shade: shade.min(1.12) }];
    face(dir, &mut planks);
    let n = if dir.vertical() { from.height() } else { from.width() };
    draw([from, to], dir.vertical(), &trace(&planks, n), |_, _| V::zero())
}

/// The old picture folds up like a paper fan towards one side.
pub fn fold(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let dir = cx.dir();
    let n = if dir.vertical() { from.height() } else { from.width() };
    let count = (cx.params.num("count").round().max(1.0) as usize).min(n / 4 + 1);
    let strip = 1.0 / count as f32;
    // The width falls evenly, so the angle follows from it.
    let c = 1.0 - t;
    let s = (1.0 - c * c).max(0.0).sqrt();
    let depth = |i: usize| if i & 1 == 1 { strip * s } else { 0.0 };
    let mut planks: Vec<Plank> = (0..count)
        .map(|i| {
            let x = |i: usize| -0.5 + i as f32 * strip * c;
            let lean = if i & 1 == 0 { 0.62 } else { 0.22 };
            Plank { ends: [[x(i), depth(i)], [x(i + 1), depth(i + 1)]], picture: 0, part: [i as f32 * strip, (i + 1) as f32 * strip], shade: 1.0 - lean * s }
        })
        .collect();
    face(dir, &mut planks);
    let hits = trace(&planks, n);
    let end = (-0.5 + c) / (1.0 + depth(count) / EYE) + 0.5;
    let shadow: Vec<f32> = (0..n)
        .map(|i| {
            let u = (i as f32 + 0.5) / n as f32;
            let d = ((if dir.flipped() { 1.0 - u } else { u }) - end).max(0.0) / 0.11;
            1.0 - 0.6 * (-d * d).exp() * smooth(0.0, 0.1, t) * smooth(1.0, 0.85, t)
        })
        .collect();
    let vertical = dir.vertical();
    draw([from, to], vertical, &hits, |x, y| V::new(&to.at(x, y)).shade(shadow[if vertical { y } else { x }]))
}

/// The old picture peels off around a moving cylinder. The far side of the sheet shows as paper with the picture shining through.
pub fn page_curl(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = (from.width() as f32, from.height() as f32);
    let [vx, vy] = cx.dir().vector();
    // The peel starts at a corner, so the axis leans a little.
    let (s, c) = (if cx.dir().vertical() { 0.42f32 } else { -0.30 }).sin_cos();
    let (mx, my) = (-(vx * c - vy * s), -(vx * s + vy * c));
    let project = |x: f32, y: f32| x * mx + y * my;
    let ends = [project(0.0, 0.0), project(w, 0.0), project(0.0, h), project(w, h)];
    let (lo, hi) = (ends.iter().fold(f32::MAX, |a, b| a.min(*b)), ends.iter().fold(f32::MIN, |a, b| a.max(*b)));
    let r = 0.13 * w.min(h) * (0.35 + 0.65 * smooth(0.0, 0.35, t));
    // The axis runs from the corner until the roll has left the frame.
    let axis = lerp(hi, lo - r * 1.02, t);
    let a = Tex::new(from);
    let paper = |p: V| {
        let alpha = p.alpha();
        p.lerp(alpha * V::new(&[0.93, 0.92, 0.89, 1.0]), 0.80)
    };
    let mut out = Frame::raw(w as usize, h as usize);
    out.rows_mut().for_each(|(y, row)| {
        let py = y as f32 + 0.5;
        for (x, o) in row.iter_mut().enumerate() {
            let px = x as f32 + 0.5;
            let d = project(px, py) - axis;
            // How much of the sheet covers the point that lies `move` further along it, and how far outside it is.
            let sheet = |shift: f32| {
                let (qx, qy) = (px + mx * shift, py + my * shift);
                let out = (-qx).max(qx - w).max(-qy).max(qy - h);
                ((0.5 - out).clamp(0.0, 1.0), qx, qy, out.max(0.0))
            };
            let mut under = V::zero();
            if d > 0.0 {
                // The next picture, in the shadow of the roll.
                let gap = ((d - r).max(0.0)) / (r * 1.5);
                let dark = 0.62 * (-gap * gap * 1.6).exp() * smooth(0.0, 0.08, t) * smooth(1.0, 0.9, t);
                under = V::new(&to.at(x, y)).shade(1.0 - dark);
                if d < r {
                    // Inside of the sheet where it leaves the table.
                    let turn = (d / r).min(1.0).asin();
                    let (cover, qx, qy, _) = sheet(r * turn - d);
                    if cover > 0.0 {
                        under = under.lerp(a.clamp(qx, qy).shade(1.0 - 0.55 * (d / r)), cover);
                    }
                }
            }
            let top = if d <= 0.0 { PI * r - 2.0 * d } else { r * (PI - (d / r).min(1.0).asin()) - d };
            let (mut cover, qx, qy, away) = sheet(top);
            if d <= 0.0 {
                // The flat sheet, with a soft shadow from the flap above it.
                let k = away / (r * 0.8);
                let dark = 0.42 * (-k * k * 2.0).exp() * smooth(0.0, 0.08, t);
                under = V::new(&from.at(x, y)).shade(1.0 - dark);
            } else {
                cover *= (r - d + 0.5).clamp(0.0, 1.0);
            }
            if cover > 0.0 {
                // Light falls from above the roll: bright on its shoulder, dark where it turns under.
                let bend = (d / r).clamp(0.0, 1.0);
                let n = (1.0 - bend * bend).sqrt();
                let sheen = 0.10 * (-((bend - 0.35) / 0.2).powi(2)).exp();
                let shade = if d <= 0.0 { 0.90 + 0.06 * (d / (2.0 * r)).exp() } else { 0.52 + 0.44 * n + sheen };
                under = under.lerp(paper(a.clamp(qx, qy)).shade(shade), cover);
            }
            *o = under.px();
        }
    });
    out
}
