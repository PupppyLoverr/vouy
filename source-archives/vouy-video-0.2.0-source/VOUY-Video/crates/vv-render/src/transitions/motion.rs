//! Moves of the whole picture with an open shutter.

use super::kit::*;
use super::{Aff, Dir, TransitionContext};
use vv_frame::Frame;

/// Lays pictures side by side along the movement and slides them past the frame.
/// `pick` gets a position in picture lengths, 0 to 1 being `from`, and gives the share of `to` and the place in each picture, mirrored outside 0 to 1.
/// `position` is the strip position at the first screen pixel, `shutter` the movement during one exposure, both in picture lengths.
fn slide_strip(from: &Frame, to: &Frame, dir: Dir, position: f32, shutter: f32, pick: impl Fn(f32) -> (f32, [f32; 2])) -> Frame {
    let n = if dir.vertical() { from.height() } else { from.width() };
    let nf = n as f32;
    let flip = dir.flipped();
    let length = (shutter.abs() * nf).clamp(1.0, 4.0 * nf);
    // The window for screen pixel i is centred on i + 0.5. With a flipped strip the pixels count backwards.
    let shift = if flip { -position * nf } else { position * nf };
    let low = shift + 0.5 - length / 2.0;
    let base = low.floor() - 1.0;
    let count = n + length.ceil() as usize + 4;
    let spots: Vec<Spot> = (0..count)
        .map(|i| {
            let c = base + i as f32 + 0.5;
            let u = if flip { 1.0 - c / nf } else { c / nf };
            let (which, places) = pick(u);
            let [a, b] = places.map(|v| {
                let v = mirror(v, 1.0);
                (((if flip { 1.0 - v } else { v }) * nf) as usize).min(n - 1) as u32
            });
            Spot { a, b, k: which }
        })
        .collect();
    strip(from, to, dir.vertical(), &spots, low - base, length)
}

/// Two neighbours, with mirror images past both ends.
fn pair(u: f32) -> (f32, [f32; 2]) {
    if u < 1.0 { (0.0, [u, 0.0]) } else { (1.0, [0.0, u - 1.0]) }
}

pub fn push(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    slide_strip(from, to, cx.dir(), t, cx.shutter(t, cx.params.num("blur")), pair)
}

/// A pan across four picture widths: the shot, its mirror image, the mirror image of the next shot, the next shot.
/// The join sits in the fastest part, so both sides leave and arrive at the same speed.
pub fn whip(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    const WIDTHS: f32 = 3.0;
    let blur = cx.shutter(t, cx.params.num("blur")) * WIDTHS;
    slide_strip(from, to, cx.dir(), t * WIDTHS, blur, |u| (smooth(1.8, 2.2, u), [u, u - WIDTHS]))
}

/// How far the elastic push has travelled. Swings past the end twice and stops exactly on it.
fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (-5.2 * t).exp() * (TAU * 1.55 * t).cos() * (1.0 - t * t * t)
}

pub fn elastic(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    // Movement over one frame, from the spring itself.
    let step = speed(t).max(0.4) / (cx.duration as f32).clamp(4.0, 40.0) * 0.5;
    let moved = (spring(t + step / 2.0) - spring(t - step / 2.0)).abs();
    slide_strip(from, to, cx.dir(), spring(t), moved, pair)
}

/// The new picture slides over the old one, which gives way a little and falls into shade.
pub fn slide(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let dir = cx.dir();
    let shadow = cx.params.num("shadow").clamp(0.0, 1.0);
    let n = if dir.vertical() { from.height() } else { from.width() } as f32;
    // `u` counts pixels in the direction the strip runs, and the new picture starts at `lead`.
    let lead = (1.0 - t) * n;
    let drift = t.clamp(0.0, 1.0) * 0.12 * n;
    let dim = 1.0 - shadow * 0.35 * smooth(0.0, 0.6, t);
    let back = |u: f32| if dir.flipped() { n - u } else { u };
    let table: Vec<Slat> = (0..n as usize)
        .map(|i| {
            let u = back(i as f32 + 0.5);
            let d = ((lead - u) / (0.16 * n)).max(0.0);
            let shade = dim * (1.0 - shadow * 0.75 * (-d * d * 5.0).exp() * smooth(0.0, 0.06, t));
            Slat { a: back(u + drift), b: back(u - lead), k: (u - lead + 0.5).clamp(0.0, 1.0), shade_a: shade, shade_b: 1.0 }
        })
        .collect();
    slats(from, to, dir.vertical(), &table)
}

/// Draws one shot, or two that mix while the camera moves fastest.
fn cut_between(from: &Frame, to: &Frame, k: f32, a: Aff, b: Aff, m: Moving) -> Frame {
    let one = |f, v, k| Shot::new(&[f], Tiles::Mirror, v, k, m.draft);
    if k <= 0.0 {
        moving(m, &[one(from, a, 1.0)])
    } else if k >= 1.0 {
        moving(m, &[one(to, b, 1.0)])
    } else {
        moving(m, &[one(from, a, 1.0 - k), one(to, b, k)])
    }
}

/// Travel of a zoom or spin, 0 to 1. Follows `t`, then runs a little past the end and settles.
fn settle(t: f32) -> f32 {
    let u = ((t - 0.5) * 2.0).max(0.0);
    t + 0.5 * 1.9 * u * u * (1.0 - u).max(0.0)
}

fn center(f: &Frame) -> [f64; 2] {
    [f.width() as f64 / 2.0, f.height() as f64 / 2.0]
}

pub fn zoom(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext, inward: bool) -> Frame {
    let amount = (cx.params.num("amount") as f64).max(1.0).ln() * if inward { 2.0 } else { -2.0 };
    let z = settle(t) as f64;
    let c = center(from);
    let view = |z: f64| Aff::around(c, 0.0, (-amount * z).exp(), [0.0; 2]);
    let shutter = Aff::around(c, 0.0, (amount * cx.shutter(t, cx.params.num("blur")) as f64).exp(), [0.0; 2]);
    cut_between(from, to, smooth(0.44, 0.56, t), view(z), view(z - 1.0), Moving { size: from.size(), shutter, draft: cx.draft })
}

pub fn spin(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let angle = (cx.params.num("angle") as f64).to_radians();
    let z = settle(t) as f64;
    let c = center(from);
    // Moves in a little so that the mirrored surroundings stay near the corners.
    let near = 1.0 + 0.35 * (std::f64::consts::PI * t as f64).sin().max(0.0).powi(2) * (angle.abs() / 1.5).min(1.0);
    let view = |z: f64| Aff::around(c, -angle * z, 1.0 / near, [0.0; 2]);
    let shutter = Aff::around(c, angle * cx.shutter(t, cx.params.num("blur")) as f64, 1.0, [0.0; 2]);
    cut_between(from, to, smooth(0.44, 0.56, t), view(z), view(z - 1.0), Moving { size: from.size(), shutter, draft: cx.draft })
}

/// The camera tumbles once around while it travels from one picture to the next one beside it.
pub fn roll(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let dir = cx.dir();
    let [dx, dy] = dir.vector().map(|v| -v as f64);
    let (w, h) = (from.width() as f64, from.height() as f64);
    let c = center(from);
    let turn = std::f64::consts::TAU * if dir.flipped() { -1.0 } else { 1.0 };
    let view = |t: f64| {
        let near = 1.0 - 0.22 * (std::f64::consts::PI * t).sin().max(0.0).powi(2);
        Aff::around(c, turn * t, near, [dx * w * t, dy * h * t])
    };
    let (now, s) = (view(t as f64), cx.shutter(t, cx.params.num("blur")) as f64);
    // Where the content under each screen point goes while the shutter is open.
    let shutter = view(t as f64 - s / 2.0).then(&view(t as f64 + s / 2.0).inverse());
    let shot = Shot::new(&[from, to], Tiles::Beside(dx as i32, dy as i32), now, 1.0, cx.draft);
    moving(Moving { size: from.size(), shutter, draft: cx.draft }, &[shot])
}

/// A hard cut that lands like a blow: the shot jumps, rattles and comes to rest.
pub fn shake(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let amount = cx.params.num("amount") as f64;
    let w = from.width() as f64;
    let c = center(from);
    let (seed, frames) = (cx.seed, cx.elapsed(1.0) as f64);
    let seconds = |t: f64| t * frames / cx.fps.max(1.0);
    let view = |t: f64| {
        let power = if t < 0.5 {
            0.25 * (((t - 0.36) / 0.14).clamp(0.0, 1.0)).powi(3)
        } else {
            let u = ((t - 0.5) * 2.0).min(1.0);
            (-4.2 * u).exp() * (1.0 - u * u * u)
        } * amount;
        let s = seconds(t) as f32;
        let wave = |f: f32, n: u32| (noise(s * f, n as f32 * 7.7, 0.3, seed.wrapping_add(n)) * 1.7) as f64;
        // The first blow goes one way, then it rattles.
        let blow = if t >= 0.5 { (-(seconds(t) - seconds(0.5)) * 26.0).exp() } else { 0.0 };
        let side = if seed & 1 == 0 { 1.0 } else { -1.0 };
        let shift = [(wave(13.0, 1) + blow * 0.8 * side) * 0.055 * w * power, (wave(15.0, 2) - blow * 0.6) * 0.055 * w * power];
        Aff::around(c, wave(11.0, 3) * 0.045 * power, 1.0 / (1.0 + 0.10 * power), shift)
    };
    let t = t as f64;
    let half = 0.3 / frames.max(4.0);
    // The shutter must not look across the cut.
    let (a, b) = if t < 0.5 { (t - half, (t + half).min(0.4999)) } else { ((t - half).max(0.5), t + half) };
    let shutter = view(a).then(&view(b).inverse());
    let (k, v) = (if t < 0.5 { 0.0 } else { 1.0 }, view(t));
    cut_between(from, to, k, v, v, Moving { size: from.size(), shutter, draft: cx.draft })
}
