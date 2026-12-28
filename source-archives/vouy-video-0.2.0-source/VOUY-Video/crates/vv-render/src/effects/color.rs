//! Colour correction. Every effect here changes a pixel by its own value only, so a stack of them runs in one pass over the picture.

use super::EffectContext;
use super::simd::V;
use super::util::*;
use crate::Lut;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use vv_frame::color::{Mat3, mul};
use vv_frame::{Frame, Px, luma};

/// Changes straight colours in place. Alpha must stay as it is.
pub type Grade = Box<dyn Fn(&mut [Px]) + Send + Sync>;

/// A function of one value as a table. Steps are finer near black. Goes on in a straight line past the end.
pub struct Tab {
    v: Vec<f32>,
    top: f32,
    k: f32,
    slope: f32,
}

const STEPS: usize = 2048;

impl Tab {
    pub fn new(top: f32, f: impl Fn(f32) -> f32) -> Tab {
        let x = |i: usize| top * (i as f32 / STEPS as f32).powi(2);
        let v: Vec<f32> = (0..=STEPS).map(|i| f(x(i))).collect();
        let slope = (v[STEPS] - v[STEPS - 8]) / (top - x(STEPS - 8));
        Tab { v, top, k: (STEPS * STEPS) as f32 / top, slope }
    }

    #[inline(always)]
    pub fn at(&self, x: f32) -> f32 {
        let p = (x.max(0.0) * self.k).sqrt();
        let i = p as usize;
        if i >= STEPS {
            return self.v[STEPS] + self.slope * (x - self.top);
        }
        let (a, b) = (self.v[i], self.v[i + 1]);
        a + (b - a) * (p - i as f32)
    }
}

/// A smooth curve through points that never overshoots them (Fritsch and Carlson).
pub struct Curve {
    p: Vec<[f32; 2]>,
    m: Vec<f32>,
}

impl Curve {
    pub fn new(mut p: Vec<[f32; 2]>) -> Curve {
        p.sort_by(|a, b| a[0].total_cmp(&b[0]));
        p.dedup_by(|b, a| (b[0] - a[0]).abs() < 1e-5);
        if p.is_empty() {
            p.push([0.0, 0.0]);
        }
        let d: Vec<f32> = p.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0])).collect();
        let n = p.len();
        let mut m = vec![0.0; n];
        for i in 0..n {
            m[i] = match (i, d.len()) {
                (_, 0) => 0.0,
                (0, _) => d[0],
                (i, l) if i == l => d[l - 1],
                _ if d[i - 1] * d[i] <= 0.0 => 0.0,
                _ => {
                    let (a, b) = (p[i][0] - p[i - 1][0], p[i + 1][0] - p[i][0]);
                    let (u, v) = (2.0 * b + a, b + 2.0 * a);
                    (u + v) / (u / d[i - 1] + v / d[i])
                }
            };
        }
        for i in 0..d.len() {
            if d[i] != 0.0 {
                let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
                let s = a * a + b * b;
                if s > 9.0 {
                    let t = 3.0 / s.sqrt();
                    m[i] = t * a * d[i];
                    m[i + 1] = t * b * d[i];
                }
            }
        }
        Curve { p, m }
    }

    pub fn at(&self, x: f32) -> f32 {
        let (p, m) = (&self.p, &self.m);
        let last = p.len() - 1;
        if x <= p[0][0] {
            return p[0][1];
        }
        if x >= p[last][0] {
            return p[last][1];
        }
        let i = p.partition_point(|q| q[0] <= x) - 1;
        let h = p[i + 1][0] - p[i][0];
        let t = (x - p[i][0]) / h;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * p[i][1] + (t3 - 2.0 * t2 + t) * h * m[i] + (3.0 * t2 - 2.0 * t3) * p[i + 1][1] + (t3 - t2) * h * m[i + 1]
    }

    fn is_line(&self) -> bool {
        self.p.iter().all(|p| (p[0] - p[1]).abs() < 1e-5) && self.p.len() > 1 && self.p[0][0] <= 0.0 && self.p[self.p.len() - 1][0] >= 1.0
    }

    /// Past the last point the curve goes on with the slope it had there, so HDR light keeps its steps.
    fn open(&self, x: f32) -> f32 {
        let last = self.p.len() - 1;
        let [ex, ey] = self.p[last];
        if x > ex && ex >= 1.0 { ey + (x - ex) * self.m[last].max(0.0) } else { self.at(x) }
    }
}

/// One grade in a stack.
pub struct Step {
    grade: Grade,
    /// From 0 to 1.
    strength: f32,
    /// Rough time per pixel, where 1 is a table per channel. None for grades with hard steps, which a coarse table would soften.
    cost: Option<u32>,
}

/// Prepares an effect for [`run`], when it is a pure colour effect and its settings do something.
pub fn step(kind: &str, cx: &EffectContext, strength: f32) -> Option<Step> {
    let cost = match kind {
        "threshold" | "posterize" | "qualifier" => None,
        "color" if cx.params.num("temperature") != 0.0 || cx.params.num("tint") != 0.0 => Some(4),
        "color" | "hue_curves" | "match" => Some(2),
        _ => Some(1),
    };
    grade(kind, cx).map(|grade| Step { grade, strength, cost })
}

fn chain(stack: &[Step], c: &mut [Px], before: &mut Vec<Px>) {
    for s in stack {
        if s.strength < 1.0 {
            before.clear();
            before.extend_from_slice(c);
        }
        (s.grade)(c);
        if s.strength < 1.0 {
            for (o, b) in c.iter_mut().zip(before.iter()) {
                *o = V::of(b).mix(V::of(o), s.strength).px();
            }
        }
    }
}

/// Size of the table that stands in for a costly stack.
const BAKED: usize = 41;

fn bake(stack: &[Step]) -> Vec<Px> {
    use rayon::prelude::*;
    let v = |i: usize| (i % BAKED) as f32 / (BAKED - 1) as f32;
    let mut data: Vec<Px> = (0..BAKED * BAKED * BAKED).map(|i| [v(i), v(i / BAKED), v(i / (BAKED * BAKED)), 1.0]).collect();
    data.par_chunks_mut(1024).for_each_init(Vec::new, |before, c| chain(stack, c, before));
    data
}

/// Runs a stack of grades in one pass. A costly stack on a large picture becomes one lookup table first.
pub fn run(stack: &[Step], mut f: Frame) -> Frame {
    if stack.is_empty() {
        return f;
    }
    use rayon::prelude::*;
    let cost: Option<u32> = stack.iter().map(|s| s.cost).sum();
    let table = (f.pixels().len() > 800_000 && cost.is_some_and(|c| c >= 4)).then(|| bake(stack));
    f.pixels_mut().par_chunks_mut(1024).for_each_init(
        || (vec![], vec![], vec![]),
        |(before, far, at): &mut (Vec<Px>, Vec<Px>, Vec<usize>), c| {
            let solid = c.iter().all(|p| p[3] >= 1.0);
            if !solid {
                for p in c.iter_mut() {
                    let a = p[3];
                    *p = if a > 1e-6 { [p[0] / a, p[1] / a, p[2] / a, a] } else { [0.0, 0.0, 0.0, a] };
                }
            }
            if let Some(t) = &table {
                far.clear();
                at.clear();
                for (i, p) in c.iter_mut().enumerate() {
                    if p[..3].iter().all(|v| (0.0..=1.0).contains(v)) {
                        *p = tetra(t, BAKED, [p[0], p[1], p[2]].map(|v| v * (BAKED - 1) as f32)).with_alpha(V::of(p)).px();
                    } else {
                        at.push(i);
                        far.push(*p);
                    }
                }
                // Light outside the table goes the long way.
                if !far.is_empty() {
                    chain(stack, far, before);
                    at.iter().zip(far.iter()).for_each(|(i, p)| c[*i] = *p);
                }
            } else {
                chain(stack, c, before);
            }
            let zero = V::n(0.0);
            for p in c.iter_mut() {
                let a = p[3].clamp(0.0, 1.0);
                let v = V::of(p).max(zero).min(V::n(1000.0));
                *p = if solid { v.with_alpha(V::n(a)).px() } else { (v * a).with_alpha(V::n(a)).px() };
            }
        },
    );
    f
}

fn grade(kind: &str, cx: &EffectContext) -> Option<Grade> {
    match kind {
        "color" => basic(cx),
        "wheels" => wheels(cx),
        "curves" => curves(cx),
        "hue_curves" => hue_curves(cx),
        "qualifier" => qualifier(cx),
        "lut" => look(cx),
        "tint" => tint(cx),
        "mono" => mono(cx),
        "invert" => Some(each(|p| [1.0 - p[0], 1.0 - p[1], 1.0 - p[2], p[3]])),
        "posterize" => posterize(cx),
        "threshold" => threshold(cx),
        "match" => matched(cx),
        "tonemap" => tonemap(cx),
        _ => None,
    }
}

pub fn is_grade(kind: &str) -> bool {
    matches!(
        kind,
        "color" | "wheels" | "curves" | "hue_curves" | "qualifier" | "lut" | "tint" | "mono" | "invert" | "posterize" | "threshold" | "match" | "tonemap"
    )
}

fn each(f: impl Fn(Px) -> Px + Send + Sync + 'static) -> Grade {
    Box::new(move |c| c.iter_mut().for_each(|p| *p = f(*p)))
}

const XYZ_709: Mat3 = [[0.412_390_8, 0.357_584_3, 0.180_480_8], [0.212_639, 0.715_168_7, 0.072_192_3], [0.019_330_8, 0.119_194_8, 0.950_532_2]];
const XYZ_2020: Mat3 = [[0.636_958, 0.144_616_9, 0.168_881], [0.262_700_2, 0.677_998_1, 0.059_301_7], [0.0, 0.028_072_7, 1.060_985]];
const BRADFORD: Mat3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];

fn times(a: &Mat3, b: &Mat3) -> Mat3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn inverse(m: &Mat3) -> Mat3 {
    let c = |a: usize, b: usize, c: usize, d: usize| m[a][b] * m[c][d] - m[a][d] * m[c][b];
    let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
    let k = 1.0 / det;
    [
        [c(1, 1, 2, 2) * k, -c(0, 1, 2, 2) * k, c(0, 1, 1, 2) * k],
        [-c(1, 0, 2, 2) * k, c(0, 0, 2, 2) * k, -c(0, 0, 1, 2) * k],
        [c(1, 0, 2, 1) * k, -c(0, 0, 2, 1) * k, c(0, 0, 1, 1) * k],
    ]
}

/// White of daylight at a colour temperature, shifted toward green or magenta, as XYZ.
fn white(mired: f32, tint: f32) -> [f32; 3] {
    let t = 1e6 / mired;
    let x = if t <= 7000.0 {
        -4.607e9 / t.powi(3) + 2.9678e6 / t.powi(2) + 99.11 / t + 0.244_063
    } else {
        -2.0064e9 / t.powi(3) + 1.9018e6 / t.powi(2) + 247.48 / t + 0.237_04
    };
    let y = -3.0 * x * x + 2.87 * x - 0.275;
    let d = -2.0 * x + 12.0 * y + 3.0;
    let (u, v) = (4.0 * x / d, 6.0 * y / d - tint);
    let d = 2.0 * u - 8.0 * v + 4.0;
    let (x, y) = (3.0 * u / d, 2.0 * v / d);
    [x / y, 1.0, (1.0 - x - y) / y]
}

/// Moves white from daylight to a warmer or cooler white, in linear light.
fn balance(temperature: f32, tint: f32, hdr: bool) -> Mat3 {
    let xyz = if hdr { XYZ_2020 } else { XYZ_709 };
    const DAY: f32 = 1e6 / 6504.0;
    let from = mul(&BRADFORD, white(DAY, 0.0));
    let to = mul(&BRADFORD, white(DAY + temperature * 0.8, tint * 0.000_22));
    let scale = [[to[0] / from[0], 0.0, 0.0], [0.0, to[1] / from[1], 0.0], [0.0, 0.0, to[2] / from[2]]];
    let adapt = times(&inverse(&BRADFORD), &times(&scale, &BRADFORD));
    times(&inverse(&xyz), &times(&adapt, &xyz))
}

/// Turns hue and scales saturation while brightness stays.
fn chroma_matrix(degrees: f32, sat: f32) -> Mat3 {
    let (s, c) = degrees.to_radians().sin_cos();
    let turn = |p: [f32; 3]| {
        let y = luma(p);
        let (cb, cr) = ((p[2] - y) / 1.8556, (p[0] - y) / 1.5748);
        // Positive degrees go from red toward yellow, as on a colour wheel.
        from_ycc(y, (cb * c - cr * s) * sat, (cb * s + cr * c) * sat)
    };
    let cols = [turn([1.0, 0.0, 0.0]), turn([0.0, 1.0, 0.0]), turn([0.0, 0.0, 1.0])];
    std::array::from_fn(|i| std::array::from_fn(|j| cols[j][i]))
}

#[inline(always)]
fn from_ycc(y: f32, cb: f32, cr: f32) -> [f32; 3] {
    let (r, b) = (y + 1.5748 * cr, y + 1.8556 * cb);
    [r, (y - 0.2126 * r - 0.0722 * b) / 0.7152, b]
}

/// Middle grey, 18 percent light, in working values.
const PIVOT: f32 = 0.489_4;

fn contrast(x: f32, k: f32) -> f32 {
    if x <= PIVOT {
        PIVOT * (x / PIVOT).max(0.0).powf(k)
    } else if x <= 1.0 {
        1.0 - (1.0 - PIVOT) * ((1.0 - x) / (1.0 - PIVOT)).powf(k)
    } else {
        x
    }
}

fn basic(cx: &EffectContext) -> Option<Grade> {
    let p = &cx.params;
    let g = |k: &str| p.num(k) / 100.0;
    let (ev, con, high, shad, wh, bl) = (p.num("exposure"), g("contrast"), g("highlights"), g("shadows"), g("whites"), g("blacks"));
    let (temp, tint, sat, vib, hue) = (p.num("temperature"), p.num("tint"), g("saturation"), g("vibrance"), p.num("hue"));
    let wb = temp != 0.0 || tint != 0.0;
    let tone = con != 0.0;
    let zones = high != 0.0 || shad != 0.0 || wh != 0.0 || bl != 0.0;
    let chroma = sat != 0.0 || hue != 0.0;
    if !(ev != 0.0 || wb || tone || zones || chroma || vib != 0.0) {
        return None;
    }
    let light = 2f32.powf(ev);
    let m = balance(temp, tint, cx.hdr).map(|r| r.map(|v| v * light));
    let gain = 2f32.powf(ev / 2.4);
    let k = 2f32.powf(con * if con > 0.0 { 1.3 } else { 1.6 });
    let steps = Tab::new(4.0, |x| contrast(x, k));
    // Brightness decides how much each zone moves. The colour is then scaled by the same ratio, which keeps hue and saturation.
    let zone = |y: f32| {
        let mut v = y;
        let dark = (1.0 - v).max(0.0);
        v *= 1.0 + shad * if shad > 0.0 { 1.5 } else { 0.7 } * dark.powi(3);
        if v < 1.0 {
            let z = 1.0 - v;
            v = 1.0 - z * (1.0 - high * if high < 0.0 { 1.5 } else { 0.7 } * v.max(0.0).powi(3));
        } else if high < 0.0 {
            v = 1.0 + (v - 1.0) * (1.0 + 0.85 * high);
        }
        v * (1.0 + wh * 0.25 * smooth(0.2, 1.0, y))
    };
    let ratio = Tab::new(4.0, |y| if y < 1e-3 { zone(1e-3) / 1e-3 } else { zone(y) / y });
    let lift = Tab::new(4.0, |y| bl * 0.14 * (1.0 - y).max(0.0).powi(4));
    let cm = chroma_matrix(hue, 1.0 + sat);
    Some(Box::new(move |c| {
        if wb {
            let cols: [V; 3] = std::array::from_fn(|j| V::of(&[m[0][j], m[1][j], m[2][j], 0.0]));
            for p in c.iter_mut() {
                let l = V::of(p).pow(2.4).px();
                *p = (cols[0] * l[0] + cols[1] * l[1] + cols[2] * l[2]).pow(1.0 / 2.4).with_alpha(V::of(p)).px();
            }
        } else if ev != 0.0 {
            for p in c.iter_mut() {
                *p = (V::of(p) * gain).with_alpha(V::of(p)).px();
            }
        }
        if tone {
            for p in c.iter_mut() {
                *p = [steps.at(p[0]), steps.at(p[1]), steps.at(p[2]), p[3]];
            }
        }
        if zones {
            for p in c.iter_mut() {
                let y = luma([p[0], p[1], p[2]]);
                let (r, l) = (ratio.at(y), lift.at(y));
                *p = [p[0] * r + l, p[1] * r + l, p[2] * r + l, p[3]];
            }
        }
        if chroma {
            for p in c.iter_mut() {
                let o = mul(&cm, [p[0], p[1], p[2]]);
                *p = [o[0], o[1], o[2], p[3]];
            }
        }
        if vib != 0.0 {
            for p in c.iter_mut() {
                let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
                let s = (hi - lo) / hi.max(1e-3);
                // Skin sits between red and yellow and needs less. The change is gradual, so no line shows where it starts.
                let near = 4.0 / (hi - lo).max(1e-4);
                let skin = 1.0 - 0.5 * ((p[0] - p[1]) * near).clamp(0.0, 1.0) * ((p[1] - p[2]) * near).clamp(0.0, 1.0);
                let k = 1.0 + vib * (1.0 - s).max(0.0) * if vib > 0.0 { 1.4 * skin } else { 1.0 };
                let y = luma([p[0], p[1], p[2]]);
                *p = [y + (p[0] - y) * k, y + (p[1] - y) * k, y + (p[2] - y) * k, p[3]];
            }
        }
    }))
}

/// One table per channel.
fn channels(t: [Tab; 3]) -> Grade {
    each(move |p| [t[0].at(p[0]), t[1].at(p[1]), t[2].at(p[2]), p[3]])
}

fn wheels(cx: &EffectContext) -> Option<Grade> {
    let v = |k: &str| cx.params.color(k);
    let (lift, gamma, gain, offset) = (v("lift"), v("gamma"), v("gain"), v("offset"));
    if [lift, gamma, gain, offset].iter().flatten().all(|v| *v == 0.0) {
        return None;
    }
    Some(channels(std::array::from_fn(|c| {
        let g = ((1.0 + gain[c]) * (1.0 + gain[3])).clamp(1e-4, 64.0);
        let l = (lift[c] + lift[3]).clamp(-0.9 / g, 4.0);
        let e = 2f32.powf(-(gamma[c] + gamma[3])).clamp(1.0 / 64.0, 64.0);
        let o = offset[c] + offset[3];
        // White stays put when lift moves and black stays put when gain moves.
        let slope = 1.0 / (1.0 / g + l);
        Tab::new(6.0, move |x| {
            let x = (x + o + l) * slope;
            x.abs().powf(e).copysign(x)
        })
    })))
}

fn curves(cx: &EffectContext) -> Option<Grade> {
    let c = |k: &str| Curve::new(cx.params.curve(k));
    let (master, rgb) = (c("master"), [c("red"), c("green"), c("blue")]);
    if master.is_line() && rgb.iter().all(|c| c.is_line()) {
        return None;
    }
    Some(channels(rgb.map(|c| Tab::new(6.0, |x| c.open(master.open(x))))))
}

/// Reads a curve that changes something by an amount. The straight diagonal means no change, and so does a flat line at one half.
/// The result runs from -0.5 to 0.5.
fn delta(points: Vec<[f32; 2]>, wrap: bool) -> Option<impl Fn(f32) -> f32> {
    let (a, b) = (*points.first()?, *points.last()?);
    let slanted = (b[1] - a[1]).abs() > 0.5;
    let mut p: Vec<[f32; 2]> = points.iter().map(|p| [p[0], if slanted { p[1] - p[0] } else { p[1] - 0.5 }]).collect();
    if p.iter().all(|p| p[1].abs() < 1e-5) {
        return None;
    }
    if wrap {
        // Hue goes round, so the curve is drawn three times and the middle copy is used.
        let one = p.clone();
        p = [-1.0, 0.0, 1.0].iter().flat_map(|o| one.iter().map(move |q| [q[0] + o, q[1]])).collect();
    }
    let c = Curve::new(p);
    Some(move |x| c.at(x))
}

/// Hue from 0 to 1, plus the largest and smallest channel.
#[inline(always)]
fn hue_of(p: &Px) -> (f32, f32, f32) {
    let [r, g, b, _] = *p;
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    if d <= 1e-6 {
        return (0.0, hi, lo);
    }
    let h = if hi == r {
        (g - b) / d
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (if h < 0.0 { h + 6.0 } else { h } / 6.0, hi, lo)
}

fn hue_curves(cx: &EffectContext) -> Option<Grade> {
    let c = |k: &str, wrap| delta(cx.params.curve(k), wrap);
    let (hh, hs, hl, ls) = (c("hue_hue", true), c("hue_sat", true), c("hue_luma", true), c("luma_sat", false));
    if hh.is_none() && hs.is_none() && hl.is_none() && ls.is_none() {
        return None;
    }
    const N: usize = 720;
    // Per hue: cosine and sine of the turn, saturation and brightness.
    let by_hue: Vec<Px> = (0..=N)
        .map(|i| {
            let h = i as f32 / N as f32;
            let (s, c) = (hh.as_ref().map_or(0.0, |f| f(h)) * std::f32::consts::TAU).sin_cos();
            [c, s, hs.as_ref().map_or(1.0, |f| (1.0 + 2.0 * f(h)).max(0.0)), hl.as_ref().map_or(0.0, |f| f(h))]
        })
        .collect();
    let by_light = Tab::new(4.0, |y| ls.as_ref().map_or(1.0, |f| (1.0 + 2.0 * f(y.min(1.0))).max(0.0)));
    Some(each(move |p| {
        let (h, hi, lo) = hue_of(&p);
        let t = h * N as f32;
        let i = (t as usize).min(N - 1);
        let k = V::of(&by_hue[i]).mix(V::of(&by_hue[i + 1]), t - i as f32).px();
        let y = luma([p[0], p[1], p[2]]);
        let (cb, cr) = ((p[2] - y) / 1.8556, (p[0] - y) / 1.5748);
        let s = k[2] * by_light.at(y);
        // Hue means little in near greys, so brightness by hue fades out there.
        let light = 1.0 + k[3] * 1.6 * smooth(0.0, 0.35, (hi - lo) / hi.max(1e-3));
        let o = from_ycc(y * light, (cb * k[0] - cr * k[1]) * s * light, (cb * k[1] + cr * k[0]) * s * light);
        [o[0], o[1], o[2], p[3]]
    }))
}

fn qualifier(cx: &EffectContext) -> Option<Grade> {
    let p = &cx.params;
    let t = p.color("target");
    let (h0, hi, lo) = hue_of(&t);
    let (s0, l0) = ((hi - lo) / hi.max(1e-3), luma([t[0], t[1], t[2]]));
    let soft = p.num("softness").clamp(0.0, 1.0);
    let band = |r: f32| (r, r + (soft * r.max(0.08)).max(0.004));
    let (hr, sr, lr) = (band(p.num("hue_range") / 360.0), band(p.num("sat_range") * 0.5), band(p.num("luma_range") * 0.5));
    let all_hues = p.num("hue_range") >= 179.9 || s0 < 0.03;
    let (show, invert) = (p.bool("show_mask"), p.bool("invert"));
    let (hue, sat, ev, tint) = (p.num("hue"), p.num("saturation") / 100.0, p.num("exposure"), p.color("tint"));
    if !show && hue == 0.0 && sat == 0.0 && ev == 0.0 && tint[3] <= 0.0 {
        return None;
    }
    let gain = 2f32.powf(ev / 2.4);
    let m = chroma_matrix(hue, 1.0 + sat).map(|r| r.map(|v| v * gain));
    let tl = luma([tint[0], tint[1], tint[2]]);
    Some(each(move |p| {
        let (h, hi, lo) = hue_of(&p);
        let c = [p[0], p[1], p[2]];
        let (s, y) = ((hi - lo) / hi.max(1e-3), luma(c));
        let mut k = (1.0 - smooth(sr.0, sr.1, (s - s0).abs())) * (1.0 - smooth(lr.0, lr.1, (y - l0).abs()));
        if !all_hues {
            let d = (h - h0).abs();
            // Near grey the hue is only noise.
            k *= (1.0 - smooth(hr.0, hr.1, d.min(1.0 - d))) * smooth(0.02, 0.10, s);
        }
        if invert {
            k = 1.0 - k;
        }
        if show {
            return [k, k, k, p[3]];
        }
        let mut o = mul(&m, c);
        if tint[3] > 0.0 {
            // The tint brings its colour and leaves the brightness.
            let y = luma(o) - tl;
            o = mix3(o, [tint[0] + y, tint[1] + y, tint[2] + y], tint[3]);
        }
        let o = mix3(c, o, k);
        [o[0], o[1], o[2], p[3]]
    }))
}

fn look(cx: &EffectContext) -> Option<Grade> {
    let (file, name) = (cx.params.text("file"), cx.params.text("look"));
    let path = if file.is_empty() { name } else { file };
    if path.is_empty() {
        return None;
    }
    cx.sources.lut(&path).and_then(cube)
}

/// Reads a table of `n` steps per axis between the four corners around a place, which keeps greys clean.
#[inline(always)]
fn tetra(data: &[Px], n: usize, t: [f32; 3]) -> V {
    let i: [usize; 3] = t.map(|v| (v as usize).min(n - 2));
    let f: [f32; 3] = std::array::from_fn(|k| t[k] - i[k] as f32);
    let base = i[0] + n * (i[1] + n * i[2]);
    // Walks from one corner to the opposite one along the axes, largest step first.
    let (mut a, mut b, mut c) = ((f[0], 1), (f[1], n), (f[2], n * n));
    if a.0 < b.0 {
        std::mem::swap(&mut a, &mut b);
    }
    if b.0 < c.0 {
        std::mem::swap(&mut b, &mut c);
    }
    if a.0 < b.0 {
        std::mem::swap(&mut a, &mut b);
    }
    let g = |o: usize| V::of(&data[base + o]);
    g(0) * (1.0 - a.0) + g(a.1) * (a.0 - b.0) + g(a.1 + b.1) * (b.0 - c.0) + g(1 + n + n * n) * c.0
}

/// Applies a lookup table.
pub fn cube(lut: Arc<Lut>) -> Option<Grade> {
    let n = lut.size;
    let whole = if lut.three_d { n.checked_pow(3)? } else { n };
    if n < 2 || lut.data.len() < whole {
        return None;
    }
    let top = (n - 1) as f32;
    let scale: [f32; 3] = std::array::from_fn(|i| top / (lut.max[i] - lut.min[i]).abs().max(1e-6));
    let data: Vec<Px> = lut.data.iter().map(|c| [c[0], c[1], c[2], 0.0]).collect();
    let min = lut.min;
    // Light above the table keeps its distance from the last entry.
    let over = move |c: f32, i: usize| (c - (min[i] + top / scale[i])).max(0.0);
    if !lut.three_d {
        return Some(each(move |p| {
            let g = |i: usize| {
                let t = ((p[i] - min[i]) * scale[i]).clamp(0.0, top);
                let j = (t as usize).min(n - 2);
                mix(data[j][i], data[j + 1][i], t - j as f32) + over(p[i], i)
            };
            [g(0), g(1), g(2), p[3]]
        }));
    }
    Some(each(move |p| {
        let t: [f32; 3] = std::array::from_fn(|i| ((p[i] - min[i]) * scale[i]).max(0.0).min(top));
        let v = tetra(&data, n, t);
        let o = v.px();
        [o[0] + over(p[0], 0), o[1] + over(p[1], 1), o[2] + over(p[2], 2), p[3]]
    }))
}

fn tint(cx: &EffectContext) -> Option<Grade> {
    let (d, l) = (cx.params.color("dark"), cx.params.color("light"));
    Some(each(move |p| {
        let c = [p[0], p[1], p[2]];
        let y = luma(c);
        let a = mix(d[3], l[3], y.clamp(0.0, 1.0));
        let o = mix3(c, [mix(d[0], l[0], y), mix(d[1], l[1], y), mix(d[2], l[2], y)], a);
        [o[0], o[1], o[2], p[3]]
    }))
}

fn mono(cx: &EffectContext) -> Option<Grade> {
    let k = ["red", "green", "blue"].map(|c| cx.params.num(c) / 100.0);
    Some(each(move |p| {
        let y = (p[0] * k[0] + p[1] * k[1] + p[2] * k[2]).max(0.0);
        [y, y, y, p[3]]
    }))
}

fn posterize(cx: &EffectContext) -> Option<Grade> {
    let n = cx.params.num("levels").round().max(2.0) - 1.0;
    let q = move |v: f32| fl(v * n + 0.5) as f32 / n;
    Some(each(move |p| [q(p[0]), q(p[1]), q(p[2]), p[3]]))
}

fn threshold(cx: &EffectContext) -> Option<Grade> {
    let p = &cx.params;
    let (at, soft, d, l) = (p.num("level"), p.num("softness").max(0.002) * 0.5, p.color("dark"), p.color("light"));
    Some(each(move |p| {
        let c = [p[0], p[1], p[2]];
        let k = smooth(at - soft, at + soft, luma(c));
        let t = V::of(&d).mix(V::of(&l), k).px();
        let o = mix3(c, [t[0], t[1], t[2]], t[3]);
        [o[0], o[1], o[2], p[3]]
    }))
}

/// What the colour matcher stores in the `data` setting of the "match" effect.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Match {
    /// Brightness curve as pairs of before and after.
    pub tone: Vec<[f32; 2]>,
    /// Shadows, middle and highlights: gain, then the shift of Cb and Cr.
    pub color: [[f32; 3]; 3],
}

/// Weights of shadows, middle and highlights at a brightness.
fn zones(y: f32) -> [f32; 3] {
    let (s, h) = (1.0 - smooth(0.0, 0.5, y), smooth(0.5, 1.0, y));
    [s, (1.0 - s - h).max(0.0), h]
}

/// Compares two pictures and writes the `data` that moves `source` toward `reference`.
pub fn match_data(source: &Frame, reference: &Frame) -> String {
    struct Stats {
        light: Vec<f32>,
        zones: [[f32; 3]; 3],
    }
    let read = |f: &Frame| {
        let step = ((f.width() * f.height()) / 40_000).max(1);
        let step = if f.width() % step == 0 && step > 1 { step + 1 } else { step };
        let mut light = vec![];
        let mut sums = [[0.0f64; 6]; 3];
        for p in f.pixels().iter().step_by(step).filter(|p| p[3] > 0.5) {
            let c = vv_frame::straight(*p);
            let y = luma(c);
            let (cb, cr) = (((c[2] - y) / 1.8556) as f64, ((c[0] - y) / 1.5748) as f64);
            light.push(y);
            for (s, w) in sums.iter_mut().zip(zones(y)) {
                let w = w as f64;
                for (s, v) in s.iter_mut().zip([1.0, cb, cr, cb * cb + cr * cr, 0.0, 0.0]) {
                    *s += v * w;
                }
            }
        }
        light.sort_by(f32::total_cmp);
        let zones = sums.map(|s| {
            let n = s[0].max(1e-9);
            let (cb, cr) = (s[1] / n, s[2] / n);
            let spread = (s[3] / n - cb * cb - cr * cr).max(0.0).sqrt();
            // A zone with hardly any pixels says nothing.
            if s[0] < light.len() as f64 * 0.01 { [f32::NAN; 3] } else { [spread as f32, cb as f32, cr as f32] }
        });
        Stats { light, zones }
    };
    let (a, b) = (read(source), read(reference));
    let mut out = Match { tone: vec![[0.0, 0.0], [1.0, 1.0]], color: [[1.0, 0.0, 0.0]; 3] };
    if a.light.len() > 16 && b.light.len() > 16 {
        let at = |v: &[f32], q: f32| v[((v.len() - 1) as f32 * q) as usize];
        let mut tone: Vec<[f32; 2]> = vec![[0.0, 0.0]];
        for q in [0.02, 0.1, 0.25, 0.5, 0.75, 0.9, 0.98] {
            let (x, y) = (at(&a.light, q), at(&b.light, q));
            let [lx, ly] = tone[tone.len() - 1];
            if x > lx + 0.02 {
                // Steep parts would show noise and bands.
                tone.push([x, y.clamp(ly + (x - lx) * 0.35, ly + (x - lx) * 2.2)]);
            }
        }
        let [lx, ly] = tone[tone.len() - 1];
        if lx < 1.0 {
            tone.push([1.0, 1f32.clamp(ly + (1.0 - lx) * 0.35, ly + (1.0 - lx) * 2.2)]);
        }
        out.tone = tone;
        let pair = |i: usize| {
            let (s, r) = (a.zones[i], b.zones[i]);
            (s[0].is_finite() && r[0].is_finite()).then(|| {
                let g = ((r[0] + 0.01) / (s[0] + 0.01)).clamp(0.5, 2.0);
                [g, r[1] - s[1] * g, r[2] - s[2] * g]
            })
        };
        let found = [pair(0), pair(1), pair(2)];
        let any = found[1].or(found[0]).or(found[2]).unwrap_or([1.0, 0.0, 0.0]);
        out.color = found.map(|f| f.unwrap_or(any));
    }
    serde_json::to_string(&out).unwrap_or_default()
}

fn matched(cx: &EffectContext) -> Option<Grade> {
    let m: Match = serde_json::from_str(&cx.params.text("data")).ok()?;
    let sane = m.tone.iter().flatten().chain(m.color.iter().flatten()).all(|v| v.is_finite());
    if !sane || m.tone.len() < 2 {
        return None;
    }
    let c = Curve::new(m.tone);
    let tone = Tab::new(4.0, |y| c.open(y));
    let color = Tab3::new(|y| {
        let w = zones(y);
        std::array::from_fn(|i| (0..3).map(|z| m.color[z][i] * w[z]).sum())
    });
    Some(each(move |p| {
        let y = luma([p[0], p[1], p[2]]);
        let (cb, cr) = ((p[2] - y) / 1.8556, (p[0] - y) / 1.5748);
        let k = color.at(y);
        let o = from_ycc(tone.at(y), cb * k[0] + k[1], cr * k[0] + k[2]);
        [o[0], o[1], o[2], p[3]]
    }))
}

struct Tab3(Vec<[f32; 3]>);

impl Tab3 {
    fn new(f: impl Fn(f32) -> [f32; 3]) -> Tab3 {
        Tab3((0..=256).map(|i| f(i as f32 / 256.0)).collect())
    }
    #[inline(always)]
    fn at(&self, y: f32) -> [f32; 3] {
        let t = y.clamp(0.0, 1.0) * 256.0;
        let i = (t as usize).min(255);
        mix3(self.0[i], self.0[i + 1], t - i as f32)
    }
}

fn tonemap(cx: &EffectContext) -> Option<Grade> {
    let p = &cx.params;
    let (curve, ev) = (p.text("curve"), 2f32.powf(p.num("exposure")));
    let peak = (p.num("peak") / vv_frame::color::REFERENCE_NITS).max(0.3);
    let hable = |x: f32| ((x * (0.15 * x + 0.05) + 0.004) / (x * (0.15 * x + 0.5) + 0.06)) - 0.02 / 0.3;
    let shape: Box<dyn Fn(f32) -> f32> = match curve.as_str() {
        "clip" => Box::new(|x| x),
        "reinhard" => Box::new(move |x| {
            let top = peak.max(1.0);
            x * (1.0 + x / (top * top)) / (1.0 + x)
        }),
        "hable" => Box::new(move |x| hable(x * 2.0) / hable(peak.max(1.0) * 2.0)),
        _ => Box::new(move |x| {
            // Untouched up to the knee, then a smooth shoulder that reaches white at the peak.
            const KNEE: f32 = 0.45;
            if x <= KNEE || peak <= 1.0 {
                return x;
            }
            let (room, top, x) = (1.0 - KNEE, peak - KNEE, x - KNEE);
            let a = room * top / (top - room);
            KNEE + (x * a / (x + a)).min(room)
        }),
    };
    // Every curve leaves middle grey where it was, so changing the curve does not change the exposure.
    let (mut lo, mut hi) = (0.05f32, 20.0f32);
    for _ in 0..40 {
        let k = (lo * hi).sqrt();
        if shape(0.18 * k) < 0.18 { lo = k } else { hi = k }
    }
    let k = if matches!(curve.as_str(), "reinhard" | "hable") { (lo * hi).sqrt() } else { 1.0 };
    let out = Tab::new(8.0, |v| {
        let x = v.powf(2.4) * ev * k;
        shape(x).clamp(0.0, 1.0).powf(1.0 / 2.4)
    });
    let ratio = Tab::new(8.0, |v| {
        let v = v.max(1e-3);
        shape(v.powf(2.4) * ev * k).clamp(0.0, 1.0).powf(1.0 / 2.4) / v
    });
    let clip = curve == "clip";
    let gain = ev.powf(1.0 / 2.4);
    Some(each(move |p| {
        if clip {
            return [(p[0] * gain).min(1.0), (p[1] * gain).min(1.0), (p[2] * gain).min(1.0), p[3]];
        }
        // Per channel the brightest colours fade to white like film. By ratio they keep their hue. Half of each looks natural.
        let r = ratio.at(p[0].max(p[1]).max(p[2]));
        let g = |v: f32| ((out.at(v) + v * r) * 0.5).min(1.0);
        [g(p[0]), g(p[1]), g(p[2]), p[3]]
    }))
}
