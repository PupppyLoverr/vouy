//! How parts of a text move in and out. Every pose depends only on the frame, so any frame can be drawn on its own.

use super::layout::Layout;
use super::raster::Mat;
use super::{rnd, smooth};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Char,
    Word,
    Line,
    All,
}

#[derive(Clone, Debug)]
pub struct Timing {
    pub frame: f32,
    pub fps: f32,
    pub duration: f32,
    pub kind_in: String,
    pub kind_out: String,
    pub by: By,
    pub order: String,
    pub time_in: f32,
    pub time_out: f32,
    /// 0 is one after another, 1 is all together.
    pub overlap: f32,
    pub amount: f32,
    pub seed: u32,
}

/// Where a part is and how it looks at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Applied in sequence pixels around the middle of the block.
    pub m: Mat,
    pub alpha: f32,
    /// Standard deviation in sequence pixels.
    pub blur: f32,
    /// Shows only what is between these heights.
    pub clip: Option<[f32; 2]>,
    /// Smears toward this scale around the given point.
    pub zoom: Option<([f32; 2], f32)>,
    /// Shows another letter picked by this number.
    pub swap: Option<f32>,
}

impl Pose {
    pub const REST: Pose = Pose { m: Mat::ID, alpha: 1.0, blur: 0.0, clip: None, zoom: None, swap: None };

    fn hidden() -> Pose {
        Pose { alpha: 0.0, ..Pose::REST }
    }

    pub fn then(self, o: Pose) -> Pose {
        Pose {
            m: o.m.after(self.m),
            alpha: self.alpha * o.alpha,
            blur: self.blur.hypot(o.blur),
            clip: match (self.clip, o.clip) {
                (Some(a), Some(b)) => Some([a[0].max(b[0]), a[1].min(b[1])]),
                (a, b) => a.or(b),
            },
            zoom: self.zoom.or(o.zoom),
            swap: self.swap.or(o.swap),
        }
    }
}

/// A part that moves as one.
#[derive(Clone, Debug)]
pub struct Unit {
    pub x0: f32,
    pub x1: f32,
    pub base: f32,
    pub line: usize,
    pub rtl: bool,
}

impl Unit {
    fn cx(&self) -> f32 {
        (self.x0 + self.x1) * 0.5
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Caret {
    pub x: f32,
    pub line: usize,
    pub alpha: f32,
    pub width: f32,
}

/// How a box behind the text opens, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoxPose {
    Fade(f32),
    Wipe(f32),
    Grow(f32),
}

pub struct Motion {
    /// Unit of every cluster.
    pub unit_of: Vec<usize>,
    pub poses: Vec<Pose>,
    pub caret: Option<Caret>,
    /// Strength from 0 to 1 and the step of a broken signal.
    pub glitch: Option<(f32, u32)>,
    pub plate: BoxPose,
    /// Nothing moves, so the picture can be kept.
    pub still: bool,
}

pub fn units(l: &Layout, by: By) -> (Vec<Unit>, Vec<usize>) {
    let mut list: Vec<Unit> = vec![];
    let mut of = Vec::with_capacity(l.clusters.len());
    let mut last = None;
    for (i, c) in l.clusters.iter().enumerate() {
        // Joined letters would tear apart, so they move as a word.
        let key = match by {
            By::Char if c.joined => (1, c.word, c.line),
            By::Char => (0, i, 0),
            By::Word => (0, c.word, c.line),
            By::Line => (0, c.line, 0),
            By::All => (0, 0, 0),
        };
        if last != Some(key) {
            list.push(Unit { x0: c.x0, x1: c.x1, base: l.lines[c.line].base, line: c.line, rtl: c.rtl });
            last = Some(key);
        }
        let u = list.last_mut().unwrap();
        (u.x0, u.x1) = (u.x0.min(c.x0), u.x1.max(c.x1));
        of.push(list.len() - 1);
    }
    if by == By::All
        && let Some(u) = list.first_mut()
    {
        // The middle of the block.
        u.base = l.cap * 0.5;
    }
    (list, of)
}

/// When each part starts, 0 to 1, and its place in the order.
fn order(n: usize, kind: &str, seed: u32) -> Vec<(f32, usize)> {
    let mid = (n as f32 - 1.0) * 0.5;
    let mut score: Vec<(usize, f32)> = (0..n)
        .map(|i| {
            let far = (i as f32 - mid).abs();
            let s = match kind {
                "backward" => (n - 1 - i) as f32,
                "center" => far,
                "edges" => mid - far,
                "random" => rnd(seed, i as u32, 77),
                _ => i as f32,
            };
            (i, s)
        })
        .collect();
    let paired = matches!(kind, "center" | "edges");
    let max = score.iter().map(|s| s.1).fold(0.0, f32::max).max(1e-6);
    score.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    let mut out = vec![(0.0, 0); n];
    for (rank, (i, s)) in score.iter().enumerate() {
        let q = if paired { s / max } else { rank as f32 / (n.max(2) - 1) as f32 };
        out[*i] = (q, rank);
    }
    out
}

fn expo_out(t: f32) -> f32 {
    if t >= 1.0 { 1.0 } else { (1.0 - 2f32.powf(-9.0 * t)) / (1.0 - 2f32.powf(-9.0)) }
}
fn expo_in(t: f32) -> f32 {
    1.0 - expo_out(1.0 - t)
}
fn cubic_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}
fn cubic_in(t: f32) -> f32 {
    t * t * t
}
/// Overshoots by about a tenth and settles.
fn back_out(t: f32) -> f32 {
    let c = 1.7;
    let u = t - 1.0;
    1.0 + (c + 1.0) * u * u * u + c * u * u
}
fn back_in(t: f32) -> f32 {
    1.0 - back_out(1.0 - t)
}
/// Rises past the goal, dips and settles.
fn spring(t: f32) -> f32 {
    if t >= 1.0 {
        return 1.0;
    }
    let fade = (-6.2 * t).exp();
    1.0 - fade * ((10.5 * t).cos() + 0.35 * (10.5 * t).sin()) * (1.0 - t.powi(6))
}
fn bounce_out(t: f32) -> f32 {
    vv_core::Ease::BounceOut.at(t as f64) as f32
}
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

struct Stage<'a> {
    l: &'a Layout,
    u: &'a Unit,
    index: usize,
    /// Seconds from the start of the clip.
    seconds: f32,
    /// Progress of the whole animation.
    whole: f32,
    /// Place in the order, 0 to 1.
    wait: f32,
    amount: f32,
    seed: u32,
}

impl Stage<'_> {
    fn mid(&self) -> f32 {
        self.u.base - self.l.cap * 0.5
    }

    fn step(&self, rate: f32) -> u32 {
        (self.seconds.max(0.0) * rate + 1e-3) as u32
    }

    fn enter(&self, kind: &str, t: f32) -> Pose {
        let (s, a) = (self.l.size, self.amount);
        let (cx, base, mid) = (self.u.cx(), self.u.base, self.mid());
        let left = 1.0 - expo_out(t);
        let shown = smooth(t / 0.45);
        let mv = |x: f32, y: f32| Pose { m: Mat::shift(x, y), alpha: shown, ..Pose::REST };
        match kind {
            "fade" => Pose { alpha: smooth(t), ..Pose::REST },
            "rise" => mv(0.0, 0.85 * s * a * left),
            "drop" => Pose { m: Mat::shift(0.0, -0.8 * s * a * (1.0 - back_out(t))), alpha: smooth(t / 0.35), ..Pose::REST },
            "slide_left" => Pose { m: Mat::shift(1.3 * s * a * left, 0.0).after(Mat::skew(0.35 * a.min(2.0) * left).about(cx, base)), ..mv(0.0, 0.0) },
            "slide_right" => Pose { m: Mat::shift(-1.3 * s * a * left, 0.0).after(Mat::skew(-0.35 * a.min(2.0) * left).about(cx, base)), ..mv(0.0, 0.0) },
            "scale" => {
                let k = lerp((1.0 - 0.7 * a).max(0.0), 1.0, expo_out(t));
                Pose { m: Mat::scale(k, k).about(cx, mid), alpha: shown, ..Pose::REST }
            }
            "pop" => {
                let k = spring(t);
                // A wide word that grows as much as a letter would hit the next one.
                let wide = (1.6 * s / (self.u.x1 - self.u.x0).max(1.0)).clamp(0.3, 1.0);
                let k = if k > 1.0 { 1.0 + (k - 1.0) * a * wide } else { k }.max(0.0);
                Pose { m: Mat::scale(k, k).about(cx, mid), alpha: smooth(t / 0.12), ..Pose::REST }
            }
            "blur" => {
                let e = 1.0 - cubic_out(t);
                let k = 1.0 + 0.12 * a * e;
                Pose {
                    m: Mat::shift(0.0, 0.12 * s * a * e).after(Mat::scale(k, k).about(cx, mid)),
                    alpha: smooth(t / 0.8),
                    blur: 0.3 * s * a * e * e,
                    ..Pose::REST
                }
            }
            "decode" => Pose {
                alpha: if t < 1.0 { 0.55 + 0.35 * t } else { 1.0 },
                swap: (t < 1.0).then(|| rnd(self.seed, self.index as u32, self.step(18.0))),
                ..Pose::REST
            },
            "flip" => {
                let e = back_out(t);
                let turn = (1.0 - e) * PI * 0.5 * a.clamp(0.1, 1.15);
                Pose { m: Mat::tilt(turn, s * 5.0).about(cx, base), alpha: smooth(t / 0.3), ..Pose::REST }
            }
            "spin" => {
                let e = back_out(t);
                let k = lerp(0.2, 1.0, cubic_out(t));
                Pose { m: Mat::turn(-(1.0 - e) * PI * 0.9 * a).after(Mat::scale(k, k)).about(cx, mid), alpha: smooth(t / 0.35), ..Pose::REST }
            }
            "stretch" => {
                let e = 1.0 - spring(t);
                let m = Mat::scale((1.0 - 0.45 * a * e).max(0.05), (1.0 + 1.9 * a * e).max(0.05)).about(cx, base);
                Pose { m, alpha: smooth(t / 0.25), ..Pose::REST }
            }
            "mask_up" | "mask_down" => {
                let line = &self.l.lines[self.u.line];
                let (top, bottom) = (line.top.min(line.ink[0]), line.bottom.max(line.ink[1]));
                let far = (bottom - top) * 1.04 * if kind == "mask_up" { 1.0 } else { -1.0 };
                let e = 1.0 - quint_out(t);
                let m = Mat::shift(0.0, far * e).after(Mat::turn(0.12 * a * e * far.signum()).about(self.u.x0, base));
                Pose { m, clip: (t < 1.0 && self.u.line < self.l.lines.len()).then_some([top - 1.0, bottom + 1.0]), ..Pose::REST }
            }
            "tracking" => {
                let line = &self.l.lines[self.u.line];
                let e = 1.0 - quint_out(self.whole);
                // The line moves as one, so its letters come up almost together.
                let alpha = smooth((self.whole * 1.9 - 0.35 * self.wait).max(0.0));
                Pose { m: Mat::shift((cx - (line.x0 + line.x1) * 0.5) * 0.6 * a * e, 0.0), alpha, blur: 0.05 * s * a * e, ..Pose::REST }
            }
            "bounce" => {
                let y = bounce_out(t);
                // Flatten a little at each landing.
                let hit: f32 =
                    [1.0 / 2.75, 2.0 / 2.75, 2.5 / 2.75].iter().zip([0.2, 0.1, 0.05]).map(|(p, k)| k * (1.0 - ((t - p).abs() / 0.07)).max(0.0)).sum::<f32>()
                        * a.min(2.0);
                let m = Mat::shift(0.0, -1.7 * s * a * (1.0 - y)).after(Mat::scale(1.0 + hit * 0.7, 1.0 - hit).about(cx, base));
                Pose { m, alpha: smooth(t / 0.15), ..Pose::REST }
            }
            "swing" => {
                let w = (-4.2 * t).exp() * (1.0 - t).powf(0.6);
                let turn = -1.25 * a * w * (9.0 * t).cos();
                Pose { m: Mat::turn(turn).about(cx, base - self.l.cap * 1.15), alpha: smooth(t / 0.2), ..Pose::REST }
            }
            "zoom_blur" => {
                let k = |t: f32| 1.0 + 1.7 * a * (1.0 - expo_out(t.clamp(0.0, 1.0)));
                let (now, before) = (k(t), k(t - 0.11));
                Pose {
                    m: Mat::scale(now, now).about(cx, mid),
                    alpha: smooth(t / 0.4),
                    zoom: (before - now > 0.004).then_some(([cx, mid], before / now)),
                    ..Pose::REST
                }
            }
            "flicker" => {
                let on = t >= 0.92 || rnd(self.seed, self.index as u32, self.step(20.0)) < 0.18 + 0.75 * t;
                let low = 0.1 * smooth(t * 4.0);
                Pose { alpha: if on { 0.6 + 0.4 * t } else { low }, ..Pose::REST }
            }
            "stomp" => {
                let land = 0.42;
                if t < land {
                    let e = t / land;
                    let k = lerp(1.0 + 2.4 * a, 1.0, e * e * e);
                    let slow = lerp(1.0 + 2.4 * a, 1.0, (e - 0.14).max(0.0).powi(3));
                    return Pose {
                        m: Mat::scale(k, k).about(cx, mid),
                        alpha: smooth(e * 1.3) * 0.9,
                        zoom: Some(([cx, mid], slow / k)),
                        blur: 0.0,
                        ..Pose::REST
                    };
                }
                let e = (t - land) / (1.0 - land);
                let k = 1.0 - 0.09 * a.min(3.0) * (-5.0 * e).exp() * (e * 14.0).cos() * (1.0 - e);
                Pose { m: Mat::scale(k, k).about(cx, mid), ..Pose::REST }
            }
            _ => Pose::REST,
        }
    }

    fn leave(&self, kind: &str, t: f32) -> Pose {
        let (s, a) = (self.l.size, self.amount);
        let (cx, base, mid) = (self.u.cx(), self.u.base, self.mid());
        let gone = expo_in(t);
        let shown = 1.0 - smooth((t - 0.45) / 0.55);
        let mv = |x: f32, y: f32| Pose { m: Mat::shift(x, y), alpha: shown, ..Pose::REST };
        match kind {
            // These carry on in the same direction, which feels like one movement.
            "rise" => mv(0.0, -0.85 * s * a * cubic_in(t)),
            "drop" => Pose { m: Mat::shift(0.0, 1.0 * s * a * back_in(t)), alpha: shown, ..Pose::REST },
            "slide_left" => Pose { m: Mat::shift(-1.3 * s * a * gone, 0.0).after(Mat::skew(0.3 * a.min(2.0) * gone).about(cx, base)), ..mv(0.0, 0.0) },
            "slide_right" => Pose { m: Mat::shift(1.3 * s * a * gone, 0.0).after(Mat::skew(-0.3 * a.min(2.0) * gone).about(cx, base)), ..mv(0.0, 0.0) },
            "pop" => {
                let k = (1.0 - back_in(t)).max(0.0);
                Pose { m: Mat::scale(k, k).about(cx, mid), alpha: 1.0 - smooth((t - 0.85) / 0.15), ..Pose::REST }
            }
            "blur" => {
                let e = cubic_in(t);
                let k = 1.0 - 0.06 * a * e;
                Pose {
                    m: Mat::shift(0.0, -0.12 * s * a * e).after(Mat::scale(k, k).about(cx, mid)),
                    alpha: 1.0 - smooth((t - 0.2) / 0.8),
                    blur: 0.3 * s * a * t * t,
                    ..Pose::REST
                }
            }
            "flip" => Pose {
                m: Mat::tilt(-back_in(t) * PI * 0.5 * a.clamp(0.1, 1.0), s * 5.0).about(cx, base - self.l.cap),
                alpha: 1.0 - smooth((t - 0.7) / 0.3),
                ..Pose::REST
            },
            "spin" => {
                let k = lerp(1.0, 0.2, cubic_in(t));
                Pose { m: Mat::turn(back_in(t) * PI * 0.9 * a).after(Mat::scale(k, k)).about(cx, mid), alpha: shown, ..Pose::REST }
            }
            "stretch" => {
                let e = back_in(t);
                Pose { m: Mat::scale((1.0 + 0.5 * a * e).max(0.05), (1.0 - e).max(0.0)).about(cx, base), alpha: 1.0 - smooth((t - 0.8) / 0.2), ..Pose::REST }
            }
            "mask_up" | "mask_down" => {
                let line = &self.l.lines[self.u.line];
                let (top, bottom) = (line.top.min(line.ink[0]), line.bottom.max(line.ink[1]));
                let far = (bottom - top) * 1.04 * if kind == "mask_up" { -1.0 } else { 1.0 };
                let e = 1.0 - quint_out(1.0 - t);
                Pose { m: Mat::shift(0.0, far * e), clip: (t > 0.0).then_some([top - 1.0, bottom + 1.0]), ..Pose::REST }
            }
            "tracking" => {
                let line = &self.l.lines[self.u.line];
                let e = cubic_in(self.whole);
                let alpha = 1.0 - smooth((self.whole * 1.6 - 0.35 * self.wait - 0.25).max(0.0));
                Pose { m: Mat::shift((cx - (line.x0 + line.x1) * 0.5) * 0.6 * a * e, 0.0), alpha, blur: 0.05 * s * a * e, ..Pose::REST }
            }
            "bounce" => {
                let y = if t < 0.3 { -0.22 * smooth(t / 0.3) } else { lerp(-0.22, 1.9, ((t - 0.3) / 0.7).powi(2)) };
                Pose { m: Mat::shift(0.0, y * s * a), alpha: 1.0 - smooth((t - 0.65) / 0.35), ..Pose::REST }
            }
            "swing" => Pose { m: Mat::turn(1.3 * a * back_in(t)).about(self.u.x0, base - self.l.cap), alpha: shown, ..Pose::REST },
            "zoom_blur" => {
                let k = |t: f32| 1.0 + 1.7 * a * cubic_in(t.clamp(0.0, 1.0));
                let (now, before) = (k(t), k(t - 0.12));
                Pose {
                    m: Mat::scale(now, now).about(cx, mid),
                    alpha: 1.0 - smooth((t - 0.35) / 0.65),
                    zoom: (now - before > 0.004).then_some(([cx, mid], before / now)),
                    ..Pose::REST
                }
            }
            "stomp" => {
                let k = |t: f32| 1.0 + 1.2 * a * cubic_in(t.clamp(0.0, 1.0));
                let (now, before) = (k(t), k(t - 0.1));
                Pose { m: Mat::scale(now, now).about(cx, mid), alpha: 1.0 - smooth((t - 0.25) / 0.75), zoom: Some(([cx, mid], before / now)), ..Pose::REST }
            }
            // The rest look right when played backward.
            k => self.enter(k, 1.0 - t),
        }
    }
}

fn quint_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(4)
}

/// The share of the whole time that each part moves for.
fn share(n: usize, overlap: f32) -> f32 {
    let one = 1.0 / n.max(1) as f32;
    one + (1.0 - one) * overlap.clamp(0.0, 1.0).powf(1.5)
}

pub fn motion(l: &Layout, t: &Timing) -> Motion {
    let (units, unit_of) = units(l, t.by);
    let n = units.len();
    let rest = Motion { unit_of, poses: vec![Pose::REST; n], caret: None, glitch: None, plate: BoxPose::Fade(1.0), still: true };
    let (has_in, has_out) = (t.kind_in != "none", t.kind_out != "none");
    if n == 0 || !has_in && !has_out {
        return rest;
    }
    // Both ends fit in short clips.
    let want = if has_in { t.time_in } else { 0.0 } + if has_out { t.time_out } else { 0.0 };
    let fit = if want > t.duration && t.duration > 0.0 { t.duration / want } else { 1.0 };
    let (time_in, time_out) = ((t.time_in * fit).max(1e-3), (t.time_out * fit).max(1e-3));
    let f_out = t.frame - (t.duration - time_out);
    let (moving_in, moving_out) = (has_in && t.frame < time_in, has_out && f_out > 0.0);
    let waving = t.kind_in == "wave" || t.kind_out == "wave";
    let seconds = t.frame / t.fps.max(1.0);
    let part = share(n, t.overlap);
    let mut m = rest;
    let orders = order(n, &t.order, t.seed);

    let typed_in = t.kind_in == "typewriter";
    let typed_out = t.kind_out == "typewriter";
    if typed_in || typed_out {
        m.caret = caret(l, &units, &orders, t, [time_in, time_out], f_out, typed_in, typed_out);
    }
    if !(moving_in || moving_out || waving || m.caret.is_some()) {
        return m;
    }
    m.still = false;
    let (whole_in, whole_out) = ((t.frame / time_in).clamp(0.0, 1.0), (f_out / time_out).clamp(0.0, 1.0));
    let mut shake = [0.0f32; 2];
    for (i, u) in units.iter().enumerate() {
        let (q, rank) = orders[i];
        let local = |whole: f32| ((whole - q * (1.0 - part)) / part).clamp(0.0, 1.0);
        let stage = |whole: f32| Stage { l, u, index: i, seconds, whole, wait: q, amount: t.amount, seed: t.seed };
        let mut pose = Pose::REST;
        if moving_in {
            pose = match t.kind_in.as_str() {
                "typewriter" => {
                    if whole_in * n as f32 + 1e-3 >= rank as f32 {
                        Pose::REST
                    } else {
                        Pose::hidden()
                    }
                }
                "wave" => Pose { alpha: smooth(local(whole_in)), ..Pose::REST },
                "glitch" => {
                    let k = local(whole_in);
                    let seen = k > 0.0 && (k > 0.6 || rnd(t.seed, i as u32, (seconds * 20.0) as u32) < 0.35 + k);
                    if seen { Pose::REST } else { Pose::hidden() }
                }
                k => {
                    let k_t = local(whole_in);
                    if k_t <= 0.0 && !matches!(k, "mask_up" | "mask_down" | "tracking") { Pose::hidden() } else { stage(whole_in).enter(k, k_t) }
                }
            };
            if t.kind_in == "stomp" {
                // Every landing shakes the whole title a little.
                let since = (whole_in - q * (1.0 - part) - 0.42 * part) * time_in / t.fps.max(1.0);
                if since >= 0.0 {
                    let k = 0.05 * l.size * t.amount * (-11.0 * since).exp() / (n as f32).sqrt();
                    shake[0] += k * (since * 61.0 + i as f32).sin();
                    shake[1] += k * (since * 73.0 + i as f32 * 2.0).cos();
                }
            }
        }
        if moving_out {
            let o = match t.kind_out.as_str() {
                "typewriter" => {
                    if (1.0 - whole_out) * n as f32 > rank as f32 + 1e-3 {
                        Pose::REST
                    } else {
                        Pose::hidden()
                    }
                }
                "wave" => Pose { alpha: 1.0 - smooth(local(whole_out)), ..Pose::REST },
                "glitch" => {
                    let k = 1.0 - local(whole_out);
                    let seen = k > 0.0 && (k > 0.6 || rnd(t.seed, i as u32, (seconds * 20.0) as u32) < 0.35 + k);
                    if seen { Pose::REST } else { Pose::hidden() }
                }
                k => {
                    let k_t = local(whole_out);
                    if k_t >= 1.0 { Pose::hidden() } else { stage(whole_out).leave(k, k_t) }
                }
            };
            pose = pose.then(o);
        }
        if waving {
            let grow = if t.kind_in == "wave" { smooth(t.frame / time_in) } else { smooth(f_out / time_out) };
            let a = 0.13 * l.size * t.amount * grow;
            let phase = seconds * 0.85 - u.cx() / (l.size * 3.4);
            let m = Mat::shift(0.0, a * (TAU * phase).sin()).after(Mat::turn(0.05 * t.amount.min(3.0) * grow * (TAU * phase).cos()).about(u.cx(), u.base));
            pose = pose.then(Pose { m, ..Pose::REST });
        }
        m.poses[i] = pose;
    }
    if shake != [0.0; 2] {
        m.poses.iter_mut().for_each(|p| *p = p.then(Pose { m: Mat::shift(shake[0], shake[1]), ..Pose::REST }));
    }
    let broken = if moving_in && t.kind_in == "glitch" {
        1.0 - whole_in
    } else if moving_out && t.kind_out == "glitch" {
        whole_out
    } else {
        0.0
    };
    if broken > 0.0 {
        let step = (seconds * 15.0 + 1e-3) as u32;
        // Bursts with calm gaps, and a strong start.
        let burst = if rnd(t.seed, step, 5) < 0.25 + 0.75 * broken { 0.35 + 0.65 * rnd(t.seed, step, 6) } else { 0.08 };
        m.glitch = Some((burst * broken.powf(0.6) * t.amount, step));
    }
    m.plate = plate(t, moving_in.then_some(whole_in), moving_out.then_some(whole_out));
    m
}

fn plate(t: &Timing, enter: Option<f32>, leave: Option<f32>) -> BoxPose {
    let (kind, k) = match (enter, leave) {
        (_, Some(o)) => (t.kind_out.as_str(), 1.0 - expo_in(((o - 0.35) / 0.65).clamp(0.0, 1.0))),
        (Some(i), _) => (t.kind_in.as_str(), expo_out((i / 0.65).min(1.0))),
        _ => return BoxPose::Fade(1.0),
    };
    match kind {
        "typewriter" | "none" => BoxPose::Fade(1.0),
        "rise" | "drop" | "slide_left" | "slide_right" | "mask_up" | "mask_down" | "tracking" | "stretch" => BoxPose::Wipe(k),
        "scale" | "pop" | "bounce" | "stomp" | "zoom_blur" | "spin" | "swing" | "flip" => BoxPose::Grow(k),
        _ => BoxPose::Fade(k),
    }
}

#[allow(clippy::too_many_arguments)]
fn caret(l: &Layout, units: &[Unit], orders: &[(f32, usize)], t: &Timing, times: [f32; 2], f_out: f32, typed_in: bool, typed_out: bool) -> Option<Caret> {
    let n = units.len();
    let width = 0.055 * l.size * t.amount.min(4.0);
    if width <= 0.0 {
        return None;
    }
    let seconds = |f: f32| f / t.fps.max(1.0);
    let blink = |s: f32| if (s / 0.53) as u32 % 2 == 1 { 0.0 } else { 1.0 };
    let (seen, alpha) = if typed_out && f_out > 0.0 {
        (((1.0 - f_out / times[1]) * n as f32).ceil().max(0.0) as usize, 1.0)
    } else if typed_out && f_out > -0.5 * t.fps {
        (n, 1.0)
    } else if typed_in && t.frame < times[0] {
        (((t.frame / times[0] * n as f32 + 1e-3).floor() as usize + 1).min(n), 1.0)
    } else if typed_in {
        // Three blinks after the last letter, then it goes.
        let s = seconds(t.frame - times[0]);
        if s > 0.53 * 6.0 {
            return None;
        }
        (n, blink(s))
    } else {
        return None;
    };
    let last = (0..n).filter(|i| orders[*i].1 < seen).max_by_key(|i| orders[*i].1);
    let gap = 0.05 * l.size;
    let (x, line) = match last {
        Some(i) if units[i].rtl => (units[i].x0 - gap - width, units[i].line),
        Some(i) => (units[i].x1 + gap, units[i].line),
        None if units[0].rtl => (units[0].x1 - width, 0),
        None => (units[0].x0, 0),
    };
    Some(Caret { x, line, alpha, width })
}
