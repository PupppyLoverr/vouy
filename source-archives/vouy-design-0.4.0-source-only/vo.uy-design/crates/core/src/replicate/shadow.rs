//! The soft shadow around an area, from the colours beside its four sides.

use super::pixels::{Bounds, Pixels, pack, parts};

const REACH: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub color: u32,
    pub opacity: f32,
}

fn below(x: f32) -> f32 {
    // The normal distribution, after Abramowitz and Stegun 26.2.17.
    let t = 1. / (1. + 0.231_641_9 * x.abs());
    let tail = 0.398_942_3 * (-x * x / 2.).exp() * t * (0.319_381_53 + t * (-0.356_563_78 + t * (1.781_477_9 + t * (-1.821_255_9 + t * 1.330_274_4))));
    if x >= 0. { 1. - tail } else { tail }
}

/// How much of a blurred bar from `lo` to `hi` is at `x`.
fn bar(x: f32, lo: f32, hi: f32, sigma: f32) -> f32 {
    below((hi - x) / sigma) - below((lo - x) / sigma)
}

impl Shadow {
    /// How much of the shadow of `b` is at the middle of a pixel.
    pub fn at(&self, b: &Bounds, x: i32, y: i32) -> f32 {
        let s = (self.blur / 2.).max(0.3);
        let (px, py) = (x as f32 + 0.5 - self.x, y as f32 + 0.5 - self.y);
        self.opacity * bar(px, b.x0 as f32, b.x1 as f32, s) * bar(py, b.y0 as f32, b.y1 as f32, s)
    }
}

/// Darkening beside the middle of each side: top, right, bottom, left.
pub type Sides = [Vec<i32>; 4];

/// Returns nothing when there is no even, soft edge.
pub fn sides(p: &Pixels, b: &Bounds, back: u32, room: &Bounds) -> Option<(Sides, u32)> {
    let (cx, cy) = ((b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2);
    let back_parts = parts(back);
    let mut deepest = (0, back);
    let mut line = |x: i32, y: i32, dx: i32, dy: i32| {
        let mut out: Vec<i32> = Vec::new();
        for d in 0..REACH as i32 {
            let (x, y) = (x + dx * d, y + dy * d);
            if x < room.x0 || y < room.y0 || x >= room.x1 || y >= room.y1 {
                break;
            }
            let Some(c) = p.at(x, y) else { break };
            let c_parts = parts(c);
            let drop: i32 = (0..3).map(|i| back_parts[i] - c_parts[i]).max().unwrap_or(0);
            let rises = (0..3).any(|i| c_parts[i] > back_parts[i] + 1);
            if rises || out.last().is_some_and(|last| drop > last + 1) {
                break;
            }
            if drop > deepest.0 {
                deepest = (drop, c);
            }
            out.push(drop);
            if drop == 0 && d > 2 {
                break;
            }
        }
        out
    };
    let all = [line(cx, b.y0 - 1, 0, -1), line(b.x1, cy, 1, 0), line(cx, b.y1, 0, 1), line(b.x0 - 1, cy, -1, 0)];
    let soft = all.iter().any(|s| s.first().is_some_and(|f| *f >= 2) && s.iter().filter(|v| **v > 0).count() >= 3);
    (soft && all.iter().all(|s| s.len() >= 2)).then_some((all, deepest.1))
}

/// Places beside a side and how much darker they are: side, distance, amount.
type Points = Vec<(usize, f32, f32)>;

/// The one shadow that explains the points best, with its miss. `opacity` is still in steps of a channel.
fn single(points: &Points, sides: &Sides, b: &Bounds, full: f32, wide: bool) -> Option<(f32, Shadow)> {
    let (w, h) = (b.w() as f32, b.h() as f32);
    let reach = |s: &Vec<i32>| s.iter().filter(|v| **v > 0).count() as f32;
    let [top, right, bottom, left] = sides.each_ref().map(reach);
    let first = |s: &Vec<i32>| s.first().copied().unwrap_or(0);
    let even = |a: usize, b: usize| (first(&sides[a]) - first(&sides[b])).abs() <= 1 && (reach(&sides[a]) - reach(&sides[b])).abs() <= 2.;
    // One of two shadows can be moved much less than both together.
    let shift = |even: bool, by: f32| {
        let (low, high) = ((by - 5.).floor() as i32, (by + 5.).ceil() as i32);
        match (even, wide) {
            (true, _) => 0..=0,
            (false, false) => low..=high,
            (false, true) => low.min(0)..=high.max(0),
        }
    };
    let mut best: Option<(f32, Shadow)> = None;
    for blur in 1..=120 {
        let s = blur as f32 / 2.;
        for oy in shift(even(0, 2), (bottom - top) / 2.) {
            for ox in shift(even(1, 3), (right - left) / 2.) {
                let shadow = Shadow { x: ox as f32, y: oy as f32, blur: blur as f32, color: 0, opacity: 1. };
                let model = model(&shadow, w, h, s);
                let (mut mv, mut mm) = (0., 0.);
                for (side, d, v) in points {
                    let m = model(*side, *d);
                    mv += m * v;
                    mm += m * m;
                }
                if mm < 1e-6 {
                    continue;
                }
                let strength = (mv / mm).max(0.);
                if strength > full * 1.02 {
                    continue;
                }
                let miss = points.iter().map(|(side, d, v)| (strength * model(*side, *d) - v).powi(2)).sum::<f32>() / points.len() as f32;
                if best.as_ref().is_none_or(|(least, _)| miss < *least) {
                    best = Some((miss, Shadow { opacity: strength, ..shadow }));
                }
            }
        }
    }
    best
}

fn model(shadow: &Shadow, w: f32, h: f32, s: f32) -> impl Fn(usize, f32) -> f32 {
    let (ox, oy) = (shadow.x, shadow.y);
    let (across, along) = (bar(w / 2., ox, ox + w, s), bar(h / 2., oy, oy + h, s));
    move |side, d| match side {
        0 => across * bar(-d, oy, oy + h, s),
        1 => along * bar(w + d, ox, ox + w, s),
        2 => across * bar(h + d, oy, oy + h, s),
        _ => along * bar(-d, ox, ox + w, s),
    }
}

/// What is left of the points when `taken` lies over the rest.
fn without(points: &Points, taken: &Shadow, b: &Bounds, full: f32) -> Points {
    let m = model(taken, b.w() as f32, b.h() as f32, taken.blur / 2.);
    points
        .iter()
        .map(|(side, d, v)| {
            let a = (taken.opacity / full * m(*side, *d)).clamp(0., 0.95);
            (*side, *d, full * ((v / full - a) / (1. - a)).max(0.))
        })
        .collect()
}

/// The shadow that explains the four sides best, and a second one when one is not enough.
pub fn fit(sides: &Sides, b: &Bounds, back: u32, deepest: u32) -> Option<(Shadow, Option<Shadow>)> {
    let full = parts(back).into_iter().max().unwrap_or(0) as f32;
    if full < 1. {
        return None;
    }
    let points: Points = sides
        .iter()
        .enumerate()
        .flat_map(|(side, s)| s.iter().enumerate().map(move |(d, v)| (side, d as f32 + 0.5, *v as f32)))
        .filter(|(_, d, _)| *d < 6. || *d as i32 % 3 == 0)
        .collect();
    let peak = sides.iter().flatten().copied().max().unwrap_or(0) as f32;
    let allowed = 0.7 + 0.04 * peak;
    let (miss, one) = single(&points, sides, b, full, false)?;
    let mut pair = None;
    if miss.sqrt() > 0.6 {
        let mut left = miss;
        // Starts with part of the one shadow, or with what explains the far places alone.
        let far: Points = points.iter().copied().filter(|p| p.1 > 8.).collect();
        let starts = [Some(Shadow { opacity: one.opacity * 0.6, ..one }), single(&far, sides, b, full, true).map(|f| f.1)];
        for mut first in starts.into_iter().flatten() {
            for _ in 0..5 {
                let Some((_, second)) = single(&without(&points, &first, b, full), sides, b, full, true) else { break };
                let Some((_, again)) = single(&without(&points, &second, b, full), sides, b, full, true) else { break };
                first = again;
                let (m1, m2) = (model(&first, b.w() as f32, b.h() as f32, first.blur / 2.), model(&second, b.w() as f32, b.h() as f32, second.blur / 2.));
                let off = points.iter().map(|(side, d, v)| {
                    let (x, y) = (first.opacity / full * m1(*side, *d), second.opacity / full * m2(*side, *d));
                    (full * (1. - (1. - x) * (1. - y)) - v).powi(2)
                });
                let now = off.sum::<f32>() / points.len() as f32;
                if now < left && now < miss * 0.2 && second.opacity >= 1. && first.opacity >= 1. {
                    left = now;
                    pair = Some((first, second));
                }
            }
        }
        if left.sqrt() > allowed.min(1.6) {
            pair = None;
        }
    }
    if pair.is_none() && miss.sqrt() > allowed {
        return None;
    }
    // Black or the darkest colour that gives the same tint.
    let (b_parts, d_parts) = (parts(back), parts(deepest));
    let drop: [f32; 3] = std::array::from_fn(|i| (b_parts[i] - d_parts[i]) as f32);
    let most = drop.into_iter().fold(0., f32::max).max(1.);
    let tint: [f32; 3] = std::array::from_fn(|i| b_parts[i] as f32 - drop[i] / most * full);
    let black = tint.iter().all(|v| *v < 24. + 60. / most);
    let done = |mut s: Shadow| {
        s.color = if black { 0 } else { pack(tint) };
        s.opacity = (s.opacity / full).clamp(0., 1.);
        s
    };
    Some(match pair {
        Some((a, c)) => {
            let (near, wide) = if a.blur <= c.blur { (a, c) } else { (c, a) };
            (done(near), Some(done(wide)))
        }
        None => (done(one), None),
    })
}
