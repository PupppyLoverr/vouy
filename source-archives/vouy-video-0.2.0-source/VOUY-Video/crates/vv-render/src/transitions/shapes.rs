//! Wipes and shapes: a matte per pixel decides which picture shows.

use super::TransitionContext;
use super::kit::*;
use super::simd::V;
use rayon::prelude::*;
use vv_frame::{Frame, Px};

/// Progress of an edge that is `soft` wide, so that both ends are fully clean.
fn edge_at(t: f32, soft: f32) -> f32 {
    -soft * 0.5 + (1.0 + soft) * t
}

/// Share of the new picture at `order` when the edge is at `e`.
#[inline(always)]
fn passed(order: f32, e: f32, soft: f32) -> f32 {
    let t = ((e - order) / soft + 0.5).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Unit vector and longest extent of the frame along an angle in degrees. 0 points right and 90 points down.
fn axis(angle: f32, w: f32, h: f32) -> ([f32; 2], f32) {
    let (s, c) = angle.to_radians().sin_cos();
    ([c, s], (w * c.abs() + h * s.abs()).max(1.0))
}

pub fn wipe(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = (from.width() as f32, from.height() as f32);
    let ([dx, dy], len) = axis(cx.params.num("angle"), w, h);
    let soft = (cx.params.num("softness") * len).max(1.4);
    let band = cx.params.num("edge") * cx.scale;
    // The edge and its coloured line start and end outside the frame.
    let margin = soft * 0.5 + band * 0.5 + 1.0;
    let e = -margin + (len + 2.0 * margin) * t;
    let place = move |x: f32, y: f32| (x - w * 0.5) * dx + (y - h * 0.5) * dy + len * 0.5;
    let mut out = matte(from, to, |y, m| {
        for (x, k) in m.iter_mut().enumerate() {
            *k = passed(place(x as f32 + 0.5, y as f32 + 0.5), e, soft);
        }
    });
    if band > 0.0 {
        let c = cx.params.color("edge_color");
        let feather = (soft * 0.35).max(1.0);
        out.rows_mut().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let d = (place(x as f32 + 0.5, y as f32 + 0.5) - e).abs();
                let k = ((band * 0.5 - d) / feather + 0.5).clamp(0.0, 1.0);
                if k > 0.0 {
                    paint(o, c, k);
                }
            }
        });
    }
    out
}

/// Lays a straight colour over a pixel without going past the outline of the picture.
#[inline(always)]
fn paint(o: &mut Px, c: [f32; 4], k: f32) {
    let k = k * c[3];
    let a = o[3];
    *o = V::new(o).lerp(V::new(&[c[0] * a, c[1] * a, c[2] * a, a]), k).px();
}

fn round_matte(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext, close: bool, far: impl Fn(f32, f32) -> f32 + Sync) -> Frame {
    let (w, h) = (from.width() as f32, from.height() as f32);
    let [px, py] = cx.params.point("center");
    let (px, py) = (px * w, py * h);
    let reach = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].iter().map(|c| far(c.0 - px, c.1 - py)).fold(1.0, f32::max);
    let soft = (cx.params.num("softness") * reach).max(1.4);
    let e = edge_at(if close { 1.0 - t } else { t }, soft / reach) * reach;
    matte(from, to, |y, m| {
        for (x, k) in m.iter_mut().enumerate() {
            let inside = passed(far(x as f32 + 0.5 - px, y as f32 + 0.5 - py), e, soft);
            *k = if close { 1.0 - inside } else { inside };
        }
    })
}

pub fn circle(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    round_matte(from, to, t, cx, cx.params.bool("close"), |x, y| (x * x + y * y).sqrt())
}

pub fn diamond(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    round_matte(from, to, t, cx, false, |x, y| (x.abs() + y.abs()) * std::f32::consts::FRAC_1_SQRT_2)
}

pub fn clock(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = (from.width() as f32 * 0.5, from.height() as f32 * 0.5);
    let side = if cx.params.bool("reverse") { -1.0 } else { 1.0 };
    let soft = cx.params.num("softness") * 0.5;
    matte(from, to, |y, m| {
        let dy = y as f32 + 0.5 - h;
        for (x, k) in m.iter_mut().enumerate() {
            let dx = (x as f32 + 0.5 - w) * side;
            // Close to the middle a pixel covers a wide angle.
            let s = soft.max(1.4 / (TAU * (dx * dx + dy * dy).sqrt()).max(1.4));
            *k = passed(turn(dx, dy), edge_at(t, s), s);
        }
    })
}

pub fn blinds(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = (from.width() as f32, from.height() as f32);
    let ([dx, dy], len) = axis(cx.params.num("angle") + 90.0, w, h);
    let count = cx.params.num("count").round().max(1.0);
    let wide = len / count;
    let soft = cx.params.num("softness").max(1.4 / wide);
    let e = edge_at(t, soft);
    let k = 1.0 / wide;
    matte(from, to, |y, m| {
        let base = (y as f32 + 0.5 - h * 0.5) * dy + len * 0.5;
        for (x, o) in m.iter_mut().enumerate() {
            let u = ((x as f32 + 0.5 - w * 0.5) * dx + base) * k;
            *o = passed(u - floor(u), e, soft);
        }
    })
}

/// Squares grow in a wave from the top left, every second one a little later.
pub fn checker(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let (w, h) = (from.width() as f32, from.height() as f32);
    let cell = w / cx.params.num("count").round().max(1.0);
    let (cols, rows) = ((w / cell).ceil(), (h / cell).ceil());
    let soft = (cx.params.num("softness") * 0.7).max(1.4 / cell);
    const WAVE: f32 = 0.38;
    const TURN: f32 = 0.22;
    let span = 1.0 - WAVE - TURN;
    let table: Vec<f32> = (0..(cols * rows) as usize)
        .map(|i| {
            let (x, y) = ((i % cols as usize) as f32, (i / cols as usize) as f32);
            let wait = WAVE * (x / (cols - 1.0).max(1.0) + y / (rows - 1.0).max(1.0)) * 0.5 + if (x + y) as i32 & 1 == 1 { TURN } else { 0.0 };
            let p = ((t - wait) / span).clamp(0.0, 1.0);
            edge_at(p * p * (3.0 - 2.0 * p), soft)
        })
        .collect();
    matte(from, to, |y, m| {
        let v = (y as f32 + 0.5) / cell;
        let line = &table[(v as usize).min(rows as usize - 1) * cols as usize..][..cols as usize];
        let v = (v.fract() - 0.5).abs() * 2.0;
        for (x, k) in m.iter_mut().enumerate() {
            let u = (x as f32 + 0.5) / cell;
            let i = u as usize;
            let u = (u - i as f32 - 0.5).abs() * 2.0;
            *k = passed(u.max(v), line[i.min(cols as usize - 1)], soft);
        }
    })
}

/// The old picture parts in the middle and both halves slide away like doors.
pub fn split(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let vertical = cx.params.text("direction") == "vertical";
    let n = if vertical { from.height() } else { from.width() } as f32;
    let half = n * 0.5;
    let soft = (cx.params.num("softness") * half).max(1.0);
    let gap = t * (half + soft * 0.5);
    let table: Vec<Slat> = (0..n as usize)
        .map(|i| {
            let u = i as f32 + 0.5 - half;
            let d = u.abs();
            // Doors throw a shadow into the opening, and the room behind them lights up as they part.
            let inside = ((gap - d) / (n * 0.09)).max(0.0);
            let shade = lerp(1.0 - 0.45 * (-inside * inside * 3.0).exp(), 1.0, smooth(0.8, 1.0, t));
            Slat { a: half + (d - gap).max(0.0) * u.signum(), b: i as f32 + 0.5, k: passed(d, gap, soft), shade_a: 1.0, shade_b: shade }
        })
        .collect();
    slats(from, to, vertical, &table)
}

/// Bars sweep in one after another. Each brings the first colour, then the second, then the new picture.
pub fn blocks(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let dir = cx.dir();
    let (w, h) = from.size();
    let (along, across) = if dir.vertical() { (h, w) } else { (w, h) };
    let count = (cx.params.num("count").round().max(1.0) as usize).min(across);
    let (c1, c2) = (cx.params.color("color"), cx.params.color("color2"));
    const STAGGER: f32 = 0.32;
    let ease = |p: f32| {
        let p = p.clamp(0.0, 1.0);
        if p < 0.5 { 4.0 * p * p * p } else { 1.0 - (2.0 - 2.0 * p).powi(3) / 2.0 }
    };
    let bars: Vec<[f32; 3]> = (0..count)
        .map(|i| {
            let wait = STAGGER * i as f32 / (count as f32 - 1.0).max(1.0);
            let p = (t - wait) / (1.0 - STAGGER);
            // How far each of the three edges has crossed, in pixels, with a pixel to spare at both ends.
            [0.0, 0.17, 0.34].map(|lag| ease((p - lag) / 0.66) * (along as f32 + 2.0) - 1.0)
        })
        .collect();
    let pixel = |i: usize, j: usize, a: &Px, b: &Px| -> Px {
        let e = &bars[(j * count / across).min(count - 1)];
        let d = if dir.flipped() { i as f32 + 0.5 } else { along as f32 - i as f32 - 0.5 };
        let k = [0, 1, 2].map(|n| (e[n] - d + 0.5).clamp(0.0, 1.0));
        if k[0] <= 0.0 {
            return *a;
        }
        if k[2] >= 1.0 {
            return *b;
        }
        let solid = a[3].max(b[3]);
        let card = |c: [f32; 4]| V::new(&[c[0] * c[3] * solid, c[1] * c[3] * solid, c[2] * c[3] * solid, c[3] * solid]);
        // See-through colours keep the picture that is on its way out.
        let one = card(c1).cover(V::new(a));
        let two = card(c2).cover(V::new(a));
        V::new(a).lerp(one, k[0]).lerp(two, k[1]).lerp(V::new(b), k[2]).px()
    };
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        for (x, ((o, a), b)) in row.iter_mut().zip(from.row(y)).zip(to.row(y)).enumerate() {
            *o = if dir.vertical() { pixel(y, x, a, b) } else { pixel(x, y, a, b) };
        }
    });
    out
}
