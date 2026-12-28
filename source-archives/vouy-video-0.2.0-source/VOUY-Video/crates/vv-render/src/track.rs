//! Point tracking, planar tracking and camera motion.

use crate::flow::plane::Plane;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use vv_frame::Frame;

/// Camera motion of a clip, one entry per source frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CameraPath {
    pub fps: f64,
    /// Shift in fractions of the width, rotation in radians, scale. Adds up from the first frame.
    ///
    /// An entry says where the content of the first frame has moved to: a point `p`, measured from the middle of the picture in widths,
    /// is now at `scale * turn(rotation) * p + shift`. The first entry is `[0, 0, 0, 1]`.
    pub steps: Vec<[f32; 4]>,
}

/// One move after another, both in the units of [`CameraPath`].
pub fn chain(first: [f32; 4], then: [f32; 4]) -> [f32; 4] {
    let (s, c) = then[2].sin_cos();
    let k = then[3];
    [k * (c * first[0] - s * first[1]) + then[0], k * (s * first[0] + c * first[1]) + then[1], first[2] + then[2], first[3] * k]
}

/// The move that undoes another one.
pub fn undo(m: [f32; 4]) -> [f32; 4] {
    let k = 1.0 / m[3].max(1e-6);
    let (s, c) = (-m[2]).sin_cos();
    [-k * (c * m[0] - s * m[1]), -k * (s * m[0] + c * m[1]), -m[2], k]
}

impl CameraPath {
    pub fn new(fps: f64) -> CameraPath {
        CameraPath { fps, steps: vec![[0.0, 0.0, 0.0, 1.0]] }
    }

    /// Adds the next frame from its [`camera_step`].
    pub fn push(&mut self, step: [f32; 4]) {
        let last = self.steps.last().copied().unwrap_or([0.0, 0.0, 0.0, 1.0]);
        self.steps.push(chain(last, step));
    }

    /// The path without its shake: a Gaussian average over about `seconds` each way. Steady pans keep their speed up to both ends.
    pub fn smoothed(&self, seconds: f64) -> CameraPath {
        let n = self.steps.len();
        let sigma = (seconds * self.fps.max(1.0) / 2.0) as f32;
        if n < 3 || sigma < 0.2 {
            return self.clone();
        }
        let r = ((sigma * 3.0).ceil() as usize).min(n * 2);
        let kernel: Vec<f32> = (0..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
        let flat: Vec<[f32; 4]> = self.steps.iter().map(|s| [s[0], s[1], s[2], s[3].max(1e-6).ln()]).collect();
        // Past the ends the path goes on as its own reflection through the last point.
        let at = |i: i64| -> [f32; 4] {
            let last = n as i64 - 1;
            if i < 0 {
                let m = flat[(-i).min(last) as usize];
                std::array::from_fn(|c| 2.0 * flat[0][c] - m[c])
            } else if i > last {
                let m = flat[(2 * last - i).max(0) as usize];
                std::array::from_fn(|c| 2.0 * flat[last as usize][c] - m[c])
            } else {
                flat[i as usize]
            }
        };
        let steps = (0..n as i64)
            .into_par_iter()
            .map(|i| {
                let (mut sum, mut total) = ([0.0f32; 4], 0.0);
                for j in -(r as i64)..=r as i64 {
                    let k = kernel[j.unsigned_abs() as usize];
                    let p = at(i + j);
                    (0..4).for_each(|c| sum[c] += p[c] * k);
                    total += k;
                }
                let s = sum.map(|v| v / total);
                [s[0], s[1], s[2], s[3].exp()]
            })
            .collect();
        CameraPath { fps: self.fps, steps }
    }

    /// The move to draw each frame with so that it follows `target` instead of this path.
    /// With `rotation` off only shift and scale are corrected.
    pub fn corrections(&self, target: &CameraPath, rotation: bool) -> Vec<[f32; 4]> {
        self.steps
            .iter()
            .zip(&target.steps)
            .map(|(now, want)| {
                if rotation {
                    return chain(undo(*now), *want);
                }
                let k = want[3] / now[3].max(1e-6);
                [want[0] - now[0] * k, want[1] - now[1] * k, 0.0, k]
            })
            .collect()
    }

    /// Corrections for a smoothing time that never need more than `most` zoom, and the zoom that hides the borders.
    /// When the shake is too strong for that zoom, part of it stays.
    pub fn steady(&self, seconds: f64, rotation: bool, height_by_width: f32, most: f32) -> (Vec<[f32; 4]>, f32) {
        let full = self.corrections(&self.smoothed(seconds), rotation);
        let ease = |k: f32| -> Vec<[f32; 4]> { full.iter().map(|m| [m[0] * k, m[1] * k, m[2] * k, m[3].max(1e-6).powf(k)]).collect() };
        let need = |m: &[[f32; 4]]| m.iter().map(|m| zoom_needed(*m, height_by_width)).fold(1.0, f32::max);
        let zoom = need(&full);
        if zoom <= most.max(1.0) {
            return (full, zoom);
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..14 {
            let mid = (lo + hi) * 0.5;
            if need(&ease(mid)) <= most.max(1.0) { lo = mid } else { hi = mid }
        }
        let m = ease(lo);
        let zoom = need(&m);
        (m, zoom)
    }
}

/// How far a moved picture must be enlarged around the middle of the frame to cover all of it.
pub fn zoom_needed(m: [f32; 4], height_by_width: f32) -> f32 {
    let (s, c) = m[2].sin_cos();
    let k = 1.0 / m[3].max(1e-6);
    let back = |x: f32, y: f32| [k * (c * x + s * y), k * (c * y - s * x)];
    let half = [0.5, 0.5 * height_by_width];
    let shift = back(m[0], m[1]);
    // An output point o shows the picture at back(o / zoom) - shift, which is linear in 1 / zoom.
    let mut most = f32::MAX;
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let p = back(x * half[0], y * half[1]);
        for i in 0..2 {
            let room = if p[i] > 0.0 { half[i] + shift[i] } else { half[i] - shift[i] };
            if p[i].abs() > 1e-9 {
                most = most.min(room / p[i].abs());
            }
        }
    }
    (1.0 / most.max(1e-3)).max(1.0)
}

/// A square grid of brightness around a point, with its slopes.
#[derive(Clone)]
struct Patch {
    /// Samples across and down.
    n: [usize; 2],
    image: Vec<f32>,
}

/// Where a patch sits in a frame: middle in full size pixels, then scale and turn as `[k cos, k sin]`.
#[derive(Clone, Copy, Debug)]
struct Pose {
    at: [f32; 2],
    turn: [f32; 2],
}

/// Likeness from which a place counts as the patch: close to where it should be, and anywhere else.
const NEAR: f32 = 0.6;
const FAR: f32 = 0.8;

/// Follows a patch from frame to frame. Points and sizes are 0 to 1 across the picture.
///
/// It looks for the patch around the place where it should be by now, then settles on a fraction of a pixel. The patch may slowly change
/// its look, size and angle. Each answer is checked against the first frame, so small errors do not add up.
pub struct PointTracker {
    frame: (usize, usize),
    /// Full size pixels between two samples of the patch.
    step: f32,
    first: Patch,
    now: Patch,
    pose: Pose,
    speed: [f32; 2],
    lost: u32,
    flat: bool,
}

/// Part of a frame as brightness, with the place of its first sample.
struct Window {
    image: Plane,
    step: usize,
    from: [f32; 2],
}

impl Window {
    fn new(f: &Frame, middle: [f32; 2], reach: [f32; 2], step: usize) -> Window {
        let corner = [(middle[0] - reach[0]).floor() as i64, (middle[1] - reach[1]).floor() as i64];
        let size = [0, 1].map(|i| ((2.0 * reach[i]) / step as f32).ceil() as usize + 2);
        let image = Plane::luma_of(f, step, (corner[0], corner[1]), (size[0], size[1]));
        Window { image, step, from: [corner[0] as f32 + step as f32 * 0.5, corner[1] as f32 + step as f32 * 0.5] }
    }

    /// Value at a full size pixel position, where 0.5 is the middle of the first pixel.
    #[inline(always)]
    fn at(&self, x: f32, y: f32) -> f32 {
        self.image.at((x - self.from[0]) / self.step as f32, (y - self.from[1]) / self.step as f32)
    }
}

fn sample(w: &Window, pose: &Pose, n: [usize; 2], step: f32) -> Patch {
    let (cx, cy) = ((n[0] as f32 - 1.0) * 0.5, (n[1] as f32 - 1.0) * 0.5);
    let [a, b] = pose.turn.map(|v| v * step);
    let mut image = Vec::with_capacity(n[0] * n[1]);
    for j in 0..n[1] {
        for i in 0..n[0] {
            let (x, y) = (i as f32 - cx, j as f32 - cy);
            image.push(w.at(pose.at[0] + a * x - b * y, pose.at[1] + b * x + a * y));
        }
    }
    Patch { n, image }
}

/// The middle of a patch counts most, because its border may show the background.
fn weight(n: [usize; 2], i: usize, j: usize) -> f32 {
    let f = |v: usize, n: usize| {
        let u = (v as f32 + 0.5) / n as f32 * 2.0 - 1.0;
        1.0 - 0.75 * u * u
    };
    f(i, n[0]) * f(j, n[1])
}

fn weights(n: [usize; 2]) -> Vec<f32> {
    (0..n[0] * n[1]).map(|k| weight(n, k % n[0], k / n[0])).collect()
}

/// Weighted mean and spread.
fn stats(p: &[f32], w: &[f32]) -> (f32, f32) {
    let sum: f32 = w.iter().sum();
    let mean = p.iter().zip(w).map(|(p, w)| p * w).sum::<f32>() / sum;
    let var = p.iter().zip(w).map(|(p, w)| (p - mean) * (p - mean) * w).sum::<f32>() / sum;
    (mean, var.sqrt())
}

/// How alike two patches are, -1 to 1, whatever their brightness and contrast.
fn alike(a: &[f32], b: &[f32], w: &[f32]) -> f32 {
    let ((ma, sa), (mb, sb)) = (stats(a, w), stats(b, w));
    if sa < 0.4 || sb < 0.4 {
        return 0.0;
    }
    // Light changes contrast a little. A much flatter or harsher place is another place, however well its pattern fits.
    let even = (sa.min(sb) / sa.max(sb) * 3.0).min(1.0);
    let sum: f32 = w.iter().sum();
    a.iter().zip(b).zip(w).map(|((a, b), w)| (a - ma) * (b - mb) * w).sum::<f32>() / (sum * sa * sb) * even
}

/// Moves, turns and scales a pose until the frame matches the patch as well as it can. With `free` off it only moves.
fn settle(w: &Window, patch: &Patch, step: f32, start: Pose, free: bool) -> Pose {
    let n = patch.n;
    let (cx, cy) = ((n[0] as f32 - 1.0) * 0.5, (n[1] as f32 - 1.0) * 0.5);
    let k = weights(n);
    let total: f32 = k.iter().sum();
    let (mean, spread) = stats(&patch.image, &k);
    let at = |i: usize, j: usize| patch.image[j * n[0] + i];
    // What each unit of shift, scale and turn does to the patch.
    let mut rows: Vec<[f32; 4]> = Vec::with_capacity(n[0] * n[1]);
    for j in 0..n[1] {
        for i in 0..n[0] {
            let (l, r) = (i.saturating_sub(1), (i + 1).min(n[0] - 1));
            let (u, d) = (j.saturating_sub(1), (j + 1).min(n[1] - 1));
            let gx = (at(r, j) - at(l, j)) / (r - l).max(1) as f32;
            let gy = (at(i, d) - at(i, u)) / (d - u).max(1) as f32;
            let (x, y) = (i as f32 - cx, j as f32 - cy);
            rows.push(if free { [gx, gy, gx * x + gy * y, gy * x - gx * y] } else { [gx, gy, 0.0, 0.0] });
        }
    }
    let mut avg = [0.0f32; 4];
    rows.iter().zip(&k).for_each(|(r, k)| (0..4).for_each(|c| avg[c] += r[c] * k / total));
    let mut h = [[0.0f64; 4]; 4];
    for (r, k) in rows.iter_mut().zip(&k) {
        (0..4).for_each(|c| r[c] -= avg[c]);
        for a in 0..4 {
            for b in 0..4 {
                h[a][b] += (r[a] * r[b] * k) as f64;
            }
        }
    }
    let size = (n[0] * n[1]) as f64;
    for (i, row) in h.iter_mut().enumerate() {
        row[i] += if free || i < 2 { row[i] * 1e-3 + size * 1e-3 } else { 1.0 };
    }
    let mut pose = start;
    for _ in 0..24 {
        let seen = sample(w, &pose, n, step);
        let (m, s) = stats(&seen.image, &k);
        let gain = spread / s.max(0.3);
        let mut b = [0.0f64; 4];
        for ((p, t), (r, k)) in seen.image.iter().zip(&patch.image).zip(rows.iter().zip(&k)) {
            let e = ((p - m) * gain - (t - mean)) * k;
            (0..4).for_each(|c| b[c] += (r[c] * e) as f64);
        }
        let Some(d) = solve(h, b) else { break };
        let d = d.map(|v| v as f32);
        // Undo the step on the patch side: the frame moves the other way.
        let (ka, kb) = (1.0 + d[2], d[3]);
        let det = (ka * ka + kb * kb).max(1e-3);
        let (ia, ib) = (ka / det, -kb / det);
        let (sx, sy) = (-(ia * d[0] - ib * d[1]), -(ib * d[0] + ia * d[1]));
        let [a, b] = pose.turn;
        pose.at[0] += (a * sx - b * sy) * step;
        pose.at[1] += (b * sx + a * sy) * step;
        pose.turn = [a * ia - b * ib, a * ib + b * ia];
        if d[0].abs().max(d[1].abs()) < 0.004 && d[2].abs().max(d[3].abs()) < 1e-4 {
            break;
        }
    }
    pose
}

/// Solves four equations with four unknowns.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for i in 0..N {
        let p = (i..N).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        if a[p][i].abs() < 1e-12 {
            return None;
        }
        a.swap(i, p);
        b.swap(i, p);
        for r in i + 1..N {
            let k = a[r][i] / a[i][i];
            for c in i..N {
                a[r][c] -= k * a[i][c];
            }
            b[r] -= k * b[i];
        }
    }
    let mut x = [0.0; N];
    for i in (0..N).rev() {
        x[i] = (b[i] - (i + 1..N).map(|c| a[i][c] * x[c]).sum::<f64>()) / a[i][i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

impl PointTracker {
    pub fn new(first: &Frame, center: [f32; 2], size: [f32; 2]) -> Self {
        let (w, h) = first.size();
        let px = [(size[0].abs() * w as f32).clamp(9.0, w as f32), (size[1].abs() * h as f32).clamp(9.0, h as f32)];
        // Up to 45 samples across are enough for a hundredth of the patch size.
        let step = (px[0].max(px[1]) / 45.0).max(1.0);
        let n = px.map(|v| ((v / step).round() as usize).max(7));
        let pose = Pose { at: [center[0] * w as f32, center[1] * h as f32], turn: [1.0, 0.0] };
        let window = Window::new(first, pose.at, px.map(|v| v * 0.5 + 4.0 * step), step.round() as usize);
        let patch = sample(&window, &pose, n, step);
        let flat = stats(&patch.image, &weights(n)).1 < 0.8;
        PointTracker { frame: (w, h), step, now: patch.clone(), first: patch, pose, speed: [0.0; 2], lost: 0, flat }
    }

    fn reach(&self) -> [f32; 2] {
        let k = self.pose.turn[0].hypot(self.pose.turn[1]);
        let r = 0.5 * self.step * k * (self.first.n[0] as f32).hypot(self.first.n[1] as f32);
        [r, r]
    }

    /// The new centre and a confidence from 0 to 1.
    ///
    /// Below 0.25 the patch is lost: the point then coasts on, and the search widens until the patch comes back.
    pub fn next(&mut self, frame: &Frame) -> ([f32; 2], f32) {
        let (w, h) = frame.size();
        if (w, h) != self.frame {
            // The same shot at another size, such as a proxy.
            let k = [w as f32 / self.frame.0 as f32, h as f32 / self.frame.1 as f32];
            self.pose.at = [self.pose.at[0] * k[0], self.pose.at[1] * k[1]];
            self.speed = [self.speed[0] * k[0], self.speed[1] * k[1]];
            self.step *= k[0];
            self.frame = (w, h);
        }
        let out = |p: &Pose| [p.at[0] / w as f32, p.at[1] / h as f32];
        if self.flat {
            return (out(&self.pose), 0.0);
        }
        let guess = [self.pose.at[0] + self.speed[0], self.pose.at[1] + self.speed[1]];
        let body = self.reach();
        let wide = (body[0] * 1.1).max(w as f32 * 0.05) * (1.0 + 0.6 * self.lost.min(6) as f32);
        let step = (self.step.round() as usize).max(1);

        // A quick look at low detail over the whole search area.
        let n = self.now.n;
        let shrink = (n[0].max(n[1]) as f32 / 15.0).max(1.0);
        let coarse = self.step * shrink;
        let cn = n.map(|v| ((v as f32 / shrink).round() as usize).max(5));
        let k = self.pose.turn[0].hypot(self.pose.turn[1]);
        let look = Window::new(frame, guess, [body[0] + wide + 2.0 * coarse; 2], ((coarse * k).round() as usize).max(1));
        let small = |p: &Patch| {
            // The patch read at low detail, as an average of the samples each coarse one covers.
            let s = Plane { w: p.n[0], h: p.n[1], d: p.image.clone() };
            let taps = shrink.ceil() as usize;
            let mut image = Vec::with_capacity(cn[0] * cn[1]);
            for j in 0..cn[1] {
                for i in 0..cn[0] {
                    let (x, y) = (
                        (i as f32 + 0.5 - cn[0] as f32 * 0.5) * shrink + (n[0] as f32 - 1.0) * 0.5,
                        (j as f32 + 0.5 - cn[1] as f32 * 0.5) * shrink + (n[1] as f32 - 1.0) * 0.5,
                    );
                    let mut sum = 0.0;
                    for t in 0..taps * taps {
                        let (u, v) = ((t % taps) as f32 + 0.5, (t / taps) as f32 + 0.5);
                        sum += s.at(x + (u / taps as f32 - 0.5) * shrink, y + (v / taps as f32 - 0.5) * shrink);
                    }
                    image.push(sum / (taps * taps) as f32);
                }
            }
            image
        };
        let (cw, tn, tf) = (weights(cn), small(&self.now), small(&self.first));
        let hop = coarse * k;
        let m = (wide / hop).ceil() as i32;
        let score = |x: f32, y: f32| {
            let seen = sample(&look, &Pose { at: [x, y], turn: self.pose.turn }, cn, coarse);
            let far = ((x - guess[0]).powi(2) + (y - guess[1]).powi(2)) / (wide * wide);
            alike(&seen.image, &tn, &cw).max(alike(&seen.image, &tf, &cw)) - 0.06 * far
        };
        // Outside the picture only repeated edge pixels could match.
        let inside = |p: [f32; 2]| (0.0..=w as f32).contains(&p[0]) && (0.0..=h as f32).contains(&p[1]);
        let mut found: Vec<(f32, [f32; 2])> = (-m..=m)
            .into_par_iter()
            .flat_map_iter(|j| (-m..=m).map(move |i| (i, j)))
            .map(|(i, j)| [guess[0] + i as f32 * hop, guess[1] + j as f32 * hop])
            .filter(|at| inside(*at))
            .map(|at| (score(at[0], at[1]), at))
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));

        // The best few places at full detail.
        let kn = weights(n);
        let mut best: Option<(f32, Pose)> = None;
        let mut tried: Vec<[f32; 2]> = vec![];
        for (_, at) in found {
            if tried.iter().any(|t| (t[0] - at[0]).abs().max((t[1] - at[1]).abs()) < hop * 2.5) {
                continue;
            }
            tried.push(at);
            let start = Pose { at, turn: self.pose.turn };
            let window = Window::new(frame, at, [body[0] * 1.15 + 3.0 * hop; 2], step);
            let moved = settle(&window, &self.now, self.step, start, false);
            for pose in [settle(&window, &self.now, self.step, moved, true), moved] {
                let size = pose.turn[0].hypot(pose.turn[1]) / k;
                if !(0.8..1.25).contains(&size) || !inside(pose.at) || (pose.at[0] - at[0]).hypot(pose.at[1] - at[1]) > hop * 3.0 {
                    continue;
                }
                let c = alike(&sample(&window, &pose, n, self.step).image, &self.now.image, &kn);
                if best.as_ref().is_none_or(|b| c > b.0 + 0.002) {
                    best = Some((c, pose));
                }
            }
            if tried.len() >= 3 {
                break;
            }
        }
        // A weak match is believed only where the patch was expected. Many textures hold a place that looks somewhat alike.
        let enough = |b: &(f32, Pose)| {
            let off = (b.1.at[0] - guess[0]).hypot(b.1.at[1] - guess[1]) / (body[0] * 0.5);
            b.0 >= if self.lost > 0 { FAR } else { NEAR + (FAR - NEAR) * off.min(1.0) }
        };
        let Some((mut sure, mut pose)) = best.filter(enough) else {
            self.lost += 1;
            self.speed = self.speed.map(|v| v * 0.8);
            self.pose.at = [(self.pose.at[0] + self.speed[0]).clamp(0.0, w as f32), (self.pose.at[1] + self.speed[1]).clamp(0.0, h as f32)];
            return (out(&self.pose), best.map_or(0.0, |b| b.0.max(0.0) * 0.3));
        };

        // Check against the first frame. When the old look still fits, its answer has no drift.
        let window = Window::new(frame, pose.at, [body[0] * 1.15 + 3.0 * self.step + 4.0; 2], step);
        let anchor = settle(&window, &self.first, self.step, pose, true);
        let fit = alike(&sample(&window, &anchor, n, self.step).image, &self.first.image, &kn);
        let gap = (anchor.at[0] - pose.at[0]).hypot(anchor.at[1] - pose.at[1]);
        if fit > 0.8 && gap < self.step * 2.0 && inside(anchor.at) {
            pose = anchor;
            sure = sure.max(fit);
        }
        if sure > 0.68 {
            // The remembered look follows slow changes such as light and small turns. It learns faster while the likeness slips,
            // so that a turning head stays in reach. Something that gets in the way drops the likeness at once and is not learned.
            let rate = 0.40 - 0.28 * ((sure - 0.80) / 0.15).clamp(0.0, 1.0);
            let seen = sample(&window, &pose, n, self.step);
            let ((ma, sa), (mb, sb)) = (stats(&self.now.image, &kn), stats(&seen.image, &kn));
            let gain = sa / sb.max(0.3);
            for (t, s) in self.now.image.iter_mut().zip(&seen.image) {
                *t += rate * ((s - mb) * gain + ma - *t);
            }
        }
        let moved = [pose.at[0] - self.pose.at[0], pose.at[1] - self.pose.at[1]];
        // After a gap the jump says little about the speed.
        self.speed = if self.lost > 0 { [0.0; 2] } else { [0, 1].map(|i| self.speed[i] * 0.3 + moved[i] * 0.7) };
        self.lost = 0;
        self.pose = pose;
        (out(&pose), sure.clamp(0.0, 1.0))
    }
}

/// One size of a picture with slopes, for following corners.
struct Stage {
    image: Plane,
    gx: Plane,
    gy: Plane,
}

struct Stages {
    levels: Vec<Stage>,
    step: usize,
}

impl Stages {
    fn new(f: &Frame) -> Stages {
        let step = (f.width().max(f.height()) as f32 / 720.0).round().max(1.0) as usize;
        let mut levels = vec![];
        let mut image = Plane::luma(f, step).soft();
        loop {
            let (gx, gy) = image.slopes();
            let next = (image.w.min(image.h) >= 40).then(|| image.half());
            levels.push(Stage { image, gx, gy });
            match next {
                Some(n) if levels.len() < 5 => image = n,
                _ => return Stages { levels, step },
            }
        }
    }
}

/// The clearest corner of every cell of a grid, in pixels of the finest stage.
fn corners(s: &Stages, inside: impl Fn(f32, f32) -> bool + Sync, cells: usize) -> Vec<[f32; 2]> {
    let Stage { image, gx, gy } = &s.levels[0];
    let (w, h) = (image.w, image.h);
    let side = ((w * h) as f32 / cells as f32).sqrt().max(6.0);
    let (nx, ny) = ((w as f32 / side).ceil() as usize, (h as f32 / side).ceil() as usize);
    const R: usize = 3;
    let mut found: Vec<(f32, [f32; 2])> = (0..nx * ny)
        .into_par_iter()
        .filter_map(|c| {
            let range = |i: usize, n: usize| ((i as f32 * side) as usize).max(R + 4)..(((i + 1) as f32 * side) as usize).min(n.saturating_sub(R + 4));
            let mut best = (0.0f32, [0.0f32; 2]);
            for y in range(c / nx, h).step_by(2) {
                for x in range(c % nx, w).step_by(2) {
                    let (mut a, mut b, mut d) = (0.0, 0.0, 0.0);
                    for j in y - R..=y + R {
                        let (gx, gy) = (&gx.row(j)[x - R..=x + R], &gy.row(j)[x - R..=x + R]);
                        for (u, v) in gx.iter().zip(gy) {
                            a += u * u;
                            b += u * v;
                            d += v * v;
                        }
                    }
                    // The smaller eigenvalue is large only where the picture changes in both directions.
                    let low = 0.5 * (a + d - ((a - d) * (a - d) + 4.0 * b * b).sqrt());
                    if low > best.0 && inside(x as f32, y as f32) {
                        best = (low, [x as f32, y as f32]);
                    }
                }
            }
            (best.0 > 12.0).then_some(best)
        })
        .collect();
    let top = found.iter().map(|f| f.0).fold(0.0, f32::max);
    found.retain(|f| f.0 > top * 0.002);
    found.into_iter().map(|f| f.1).collect()
}

/// Follows a corner from one picture to another, from coarse to fine. None when it leaves the picture or does not settle.
fn follow(a: &Stages, b: &Stages, p: [f32; 2], guess: [f32; 2]) -> Option<[f32; 2]> {
    const R: i32 = 7;
    const N: usize = ((2 * R + 1) * (2 * R + 1)) as usize;
    let count = a.levels.len().min(b.levels.len());
    let top = 0.5f32.powi(count as i32 - 1);
    let mut d = [(guess[0] - p[0]) * top, (guess[1] - p[1]) * top];
    for l in (0..count).rev() {
        let k = 0.5f32.powi(l as i32);
        // Whole numbers are pixel centres here, and halving moves them by a quarter pixel.
        let q = [(p[0] + 0.5) * k - 0.5, (p[1] + 0.5) * k - 0.5];
        let (sa, sb) = (&a.levels[l], &b.levels[l]);
        let (mut t, mut tx, mut ty) = ([0.0f32; N], [0.0f32; N], [0.0f32; N]);
        let (mut xx, mut xy, mut yy) = (0.0f32, 0.0, 0.0);
        for (n, (j, i)) in (-R..=R).flat_map(|j| (-R..=R).map(move |i| (j, i))).enumerate() {
            let (x, y) = (q[0] + i as f32, q[1] + j as f32);
            t[n] = sa.image.at(x, y);
            tx[n] = sa.gx.at(x, y);
            ty[n] = sa.gy.at(x, y);
            xx += tx[n] * tx[n];
            xy += tx[n] * ty[n];
            yy += ty[n] * ty[n];
        }
        let det = xx * yy - xy * xy;
        let low = 0.5 * (xx + yy - ((xx - yy) * (xx - yy) + 4.0 * xy * xy).sqrt());
        if low >= N as f32 * 0.02 && det > 1e-3 {
            for round in 0..12 {
                let (mut ex, mut ey) = (0.0f32, 0.0f32);
                let mut mean = 0.0;
                let mut e = [0.0f32; N];
                for (n, (j, i)) in (-R..=R).flat_map(|j| (-R..=R).map(move |i| (j, i))).enumerate() {
                    e[n] = sb.image.at(q[0] + d[0] + i as f32, q[1] + d[1] + j as f32) - t[n];
                    mean += e[n];
                }
                mean /= N as f32;
                for n in 0..N {
                    ex += tx[n] * (e[n] - mean);
                    ey += ty[n] * (e[n] - mean);
                }
                let step = [(yy * ex - xy * ey) / det, (xx * ey - xy * ex) / det];
                d = [d[0] - step[0], d[1] - step[1]];
                let size = step[0].hypot(step[1]);
                if size < 0.01 {
                    break;
                }
                if l == 0 && round == 11 && size > 0.3 {
                    return None;
                }
            }
        } else if l == 0 {
            return None;
        }
        if l > 0 {
            d = [d[0] * 2.0, d[1] * 2.0];
        }
    }
    let end = [p[0] + d[0], p[1] + d[1]];
    let s = &a.levels[0].image;
    (end[0] > 1.0 && end[1] > 1.0 && end[0] < s.w as f32 - 2.0 && end[1] < s.h as f32 - 2.0).then_some(end)
}

/// Follows corners there and back and keeps the ones that return to where they started.
fn pairs(a: &Stages, b: &Stages, points: &[[f32; 2]], guess: impl Fn([f32; 2]) -> [f32; 2] + Sync) -> Vec<([f32; 2], [f32; 2])> {
    points
        .par_iter()
        .filter_map(|p| {
            let q = follow(a, b, *p, guess(*p))?;
            let r = follow(b, a, q, *p)?;
            ((r[0] - p[0]).hypot(r[1] - p[1]) < 0.5).then_some((*p, q))
        })
        .collect()
}

/// A small repeatable random number source for picking samples.
struct Dice(u32);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % n
    }
}

/// `[a, b, x, y]` for `x' = a x - b y + x0, y' = b x + a y + y0`, by weighted least squares.
fn similar(m: &[([f32; 2], [f32; 2])], w: &[f32]) -> Option<[f32; 4]> {
    let sum: f32 = w.iter().sum();
    if sum <= 1e-6 {
        return None;
    }
    let mean = |f: &dyn Fn(&([f32; 2], [f32; 2])) -> f32| m.iter().zip(w).map(|(p, w)| f(p) * w).sum::<f32>() / sum;
    let (px, py, qx, qy) = (mean(&|m| m.0[0]), mean(&|m| m.0[1]), mean(&|m| m.1[0]), mean(&|m| m.1[1]));
    let (mut a, mut b, mut n) = (0.0f32, 0.0, 0.0);
    for ((p, q), w) in m.iter().zip(w) {
        let (x, y, u, v) = (p[0] - px, p[1] - py, q[0] - qx, q[1] - qy);
        a += (x * u + y * v) * w;
        b += (x * v - y * u) * w;
        n += (x * x + y * y) * w;
    }
    if n < 1e-3 {
        return None;
    }
    let (a, b) = (a / n, b / n);
    Some([a, b, qx - a * px + b * py, qy - b * px - a * py])
}

/// The move from `a` to `b` in the units of [`CameraPath`], and the share of followed corners that agree with it.
/// None when the pictures do not match, for example across a cut.
pub fn camera_match(a: &Frame, b: &Frame) -> Option<([f32; 4], f32)> {
    if a.size() != b.size() || a.width().min(a.height()) < 32 {
        return None;
    }
    let (sa, sb) = rayon::join(|| Stages::new(a), || Stages::new(b));
    let points = corners(&sa, |_, _| true, 420);
    let m = pairs(&sa, &sb, &points, |p| p);
    if m.len() < 8 {
        return None;
    }
    let miss = |t: &[f32; 4], m: &([f32; 2], [f32; 2])| {
        let ([x, y], [u, v]) = *m;
        (t[0] * x - t[1] * y + t[2] - u).hypot(t[1] * x + t[0] * y + t[3] - v)
    };
    // Pairs of corners vote. The answer most corners agree with is the camera; things that move by themselves are outvoted.
    let mut dice = Dice(0x9E37_79B9);
    let mut best = (0.0f32, None);
    for _ in 0..400 {
        let (i, j) = (dice.roll(m.len()), dice.roll(m.len()));
        if i == j || (m[i].0[0] - m[j].0[0]).hypot(m[i].0[1] - m[j].0[1]) < 20.0 {
            continue;
        }
        let Some(t) = similar(&[m[i], m[j]], &[1.0, 1.0]) else { continue };
        let votes: f32 = m.iter().map(|p| (1.0 - (miss(&t, p) / 1.2).powi(2)).max(0.0)).sum();
        if votes > best.0 {
            best = (votes, Some(t));
        }
    }
    let mut t = best.1?;
    for _ in 0..8 {
        let w: Vec<f32> = m.iter().map(|p| (1.0 - (miss(&t, p) / 1.0).powi(2)).max(0.0).powi(2)).collect();
        t = similar(&m, &w)?;
    }
    let agree = m.iter().filter(|p| miss(&t, p) < 1.0).count();
    let share = agree as f32 / m.len() as f32;
    if agree < 8 || share < 0.2 || (m.len() as f32) < points.len() as f32 * 0.12 {
        return None;
    }
    // From pixels of the reduced picture, counted from its corner, to widths counted from the middle.
    let step = sa.step as f32;
    let (w, h) = (a.width() as f32, a.height() as f32);
    let mid = [w * 0.5 / step - 0.5, h * 0.5 / step - 0.5];
    let shift = [t[0] * mid[0] - t[1] * mid[1] + t[2] - mid[0], t[1] * mid[0] + t[0] * mid[1] + t[3] - mid[1]];
    Some(([shift[0] * step / w, shift[1] * step / w, t[1].atan2(t[0]), t[0].hypot(t[1])], share))
}

/// Shift, rotation and scale between two frames, in the units of [`CameraPath`].
///
/// Pictures that do not match, such as both sides of a cut, count as no movement.
pub fn camera_step(a: &Frame, b: &Frame) -> [f32; 4] {
    camera_match(a, b).map_or([0.0, 0.0, 0.0, 1.0], |m| m.0)
}

/// Eight numbers of a perspective map; the ninth is 1.
type Map = [f64; 8];

fn map(m: &Map, p: [f32; 2]) -> [f32; 2] {
    let (x, y) = (p[0] as f64, p[1] as f64);
    let k = 1.0 / (m[6] * x + m[7] * y + 1.0);
    [((m[0] * x + m[1] * y + m[2]) * k) as f32, ((m[3] * x + m[4] * y + m[5]) * k) as f32]
}

/// The perspective map that takes the first points to the second ones, by weighted least squares.
fn perspective(m: &[([f32; 2], [f32; 2])], w: &[f32]) -> Option<Map> {
    let (mut a, mut b) = ([[0.0f64; 8]; 8], [0.0f64; 8]);
    for ((p, q), w) in m.iter().zip(w).filter(|m| *m.1 > 0.0) {
        let (x, y, u, v, w) = (p[0] as f64, p[1] as f64, q[0] as f64, q[1] as f64, *w as f64);
        for (r, t) in [([x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y], u), ([0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y], v)] {
            for i in 0..8 {
                b[i] += r[i] * t * w;
                for j in 0..8 {
                    a[i][j] += r[i] * r[j] * w;
                }
            }
        }
    }
    solve(a, b)
}

/// Follows a flat surface such as a screen or a sign. Corners are 0 to 1 across the picture, in any order that goes around.
///
/// Every frame is matched with a reference frame and not with the one before, so errors do not add up. A new reference is taken only when
/// the surface has changed too much.
pub struct PlaneTracker {
    reference: Stages,
    points: Vec<[f32; 2]>,
    /// Corners in the reference frame and from the reference frame to the latest one, in pixels of the reduced picture.
    home: [[f32; 2]; 4],
    now: Map,
    size: [f32; 2],
}

const STAY: Map = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// True for points inside a four-sided outline.
fn within(c: &[[f32; 2]; 4], x: f32, y: f32) -> bool {
    let side = |i: usize| {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
    };
    let s = [side(0), side(1), side(2), side(3)];
    s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)
}

impl PlaneTracker {
    pub fn new(first: &Frame, corners_at: [[f32; 2]; 4]) -> Self {
        let reference = Stages::new(first);
        let size = [first.width() as f32 / reference.step as f32, first.height() as f32 / reference.step as f32];
        let home = corners_at.map(|c| [c[0] * size[0] - 0.5, c[1] * size[1] - 0.5]);
        let points = Self::pick(&reference, &home);
        PlaneTracker { reference, points, home, now: STAY, size }
    }

    fn pick(s: &Stages, home: &[[f32; 2]; 4]) -> Vec<[f32; 2]> {
        // Small surfaces get a finer grid, so that they too have enough corners.
        let area: f32 = (0..4).map(|i| home[i][0] * home[(i + 1) % 4][1] - home[(i + 1) % 4][0] * home[i][1]).sum::<f32>().abs() * 0.5;
        let whole = (s.levels[0].image.w * s.levels[0].image.h) as f32;
        let cells = (220.0 * whole / area.max(1.0)).clamp(220.0, whole / 40.0) as usize;
        corners(s, |x, y| within(home, x, y), cells)
    }

    /// The new corners and the share of followed points that agree, 0 when the surface is lost.
    pub fn next(&mut self, frame: &Frame) -> ([[f32; 2]; 4], f32) {
        let stages = Stages::new(frame);
        let out = |m: &Map, home: &[[f32; 2]; 4], size: [f32; 2]| home.map(|c| map(m, c)).map(|c| [(c[0] + 0.5) / size[0], (c[1] + 0.5) / size[1]]);
        let hold = |s: &Self| (out(&s.now, &s.home, s.size), 0.0);
        if stages.levels[0].image.w != self.reference.levels[0].image.w || stages.levels[0].image.h != self.reference.levels[0].image.h {
            return hold(self);
        }
        let now = self.now;
        let m = pairs(&self.reference, &stages, &self.points, |p| map(&now, p));
        if m.len() < 6 {
            return hold(self);
        }
        let miss = |t: &Map, m: &([f32; 2], [f32; 2])| {
            let p = map(t, m.0);
            (p[0] - m.1[0]).hypot(p[1] - m.1[1])
        };
        let mut dice = Dice(0x1234_5677);
        let mut best = (0.0f32, None);
        for _ in 0..300 {
            let four = [0; 4].map(|_| m[dice.roll(m.len())]);
            let Some(t) = perspective(&four, &[1.0; 4]) else { continue };
            let votes: f32 = m.iter().map(|p| (1.0 - (miss(&t, p) / 1.5).powi(2)).max(0.0)).sum();
            if votes > best.0 {
                best = (votes, Some(t));
            }
        }
        let Some(mut t) = best.1 else { return hold(self) };
        for _ in 0..6 {
            let w: Vec<f32> = m.iter().map(|p| (1.0 - (miss(&t, p) / 1.5).powi(2)).max(0.0).powi(2)).collect();
            match perspective(&m, &w) {
                Some(n) => t = n,
                None => break,
            }
        }
        let agree = m.iter().filter(|p| miss(&t, p) < 1.5).count();
        if agree < 6 || agree * 3 < m.len() {
            return hold(self);
        }
        self.now = t;
        let sure = agree as f32 / self.points.len().max(1) as f32;
        let corners = out(&t, &self.home, self.size);
        if sure < 0.45 {
            self.home = self.home.map(|c| map(&t, c));
            self.points = Self::pick(&stages, &self.home);
            self.reference = stages;
            self.now = STAY;
        }
        (corners, (agree as f32 / m.len() as f32).clamp(0.0, 1.0))
    }
}
