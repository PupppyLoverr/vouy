//! Blend modes by the W3C compositing text and, for the modes it leaves out, the usual Adobe formulas.
//! All of them work on display values. Pictures stay premultiplied; the formulas see straight colour.

use rayon::prelude::*;
use std::sync::LazyLock;
use vv_core::Blend;
use vv_frame::{Frame, Px, color};

/// How the maths runs. `linear` applies to normal, dissolve, add and multiply: the other modes are defined on display values only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Math {
    pub linear: bool,
    /// Keep highlights above reference white instead of stopping at 1.
    pub hdr: bool,
}

/// Blends one premultiplied layer pixel onto a premultiplied backdrop pixel, by the W3C compositing formulas.
/// `x` and `y` seed the dissolve mode.
pub fn pixel(mode: Blend, base: Px, layer: Px, x: u32, y: u32) -> Px {
    let mut b = [base];
    row(mode, &mut b, &[layer], 1.0, Math::default(), x as usize, y as usize);
    b[0]
}

/// Blends a whole layer at an opacity from 0 to 1. With `linear` the maths runs in linear light.
pub fn layer(mode: Blend, base: &mut Frame, top: &Frame, opacity: f32, linear: bool) {
    layer_with(mode, base, top, opacity, Math { linear, hdr: false });
}

/// Like [`layer`], with every option.
pub fn layer_with(mode: Blend, base: &mut Frame, top: &Frame, opacity: f32, math: Math) {
    let w = base.width().min(top.width());
    let h = top.height();
    base.rows_mut().filter(|(y, _)| *y < h).for_each(|(y, b)| row(mode, &mut b[..w], &top.row(y)[..w], opacity, math, 0, y));
}

/// True for modes that cut what is below, also where the layer itself is empty.
pub fn cuts_below(mode: Blend) -> bool {
    matches!(mode, Blend::StencilAlpha | Blend::StencilLuma | Blend::SilhouetteAlpha | Blend::SilhouetteLuma)
}

/// Blends one row. `x0` and `y` are the place of the first pixel in the picture.
pub fn row(mode: Blend, base: &mut [Px], top: &[Px], opacity: f32, math: Math, x0: usize, y: usize) {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") {
        // SAFETY: the processor has these features.
        return unsafe { row_wide(mode, base, top, opacity, math, x0, y) };
    }
    row_plain(mode, base, top, opacity, math, x0, y);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn row_wide(mode: Blend, base: &mut [Px], top: &[Px], opacity: f32, math: Math, x0: usize, y: usize) {
    row_plain(mode, base, top, opacity, math, x0, y);
}

#[inline(always)]
fn row_plain(mode: Blend, base: &mut [Px], top: &[Px], opacity: f32, math: Math, x0: usize, y: usize) {
    let op = opacity.clamp(0.0, 1.0);
    let top_limit = if math.hdr { f32::INFINITY } else { 1.0 };
    match mode {
        Blend::Normal if math.linear => normal_linear(base, top, op),
        Blend::Normal => normal(base, top, op),
        Blend::Dissolve => {
            for (i, (b, t)) in base.iter_mut().zip(top).enumerate() {
                let a = t[3] * op;
                if a > 0.0 && scatter((x0 + i) as u32, y as u32) < a {
                    let k = 1.0 / t[3];
                    *b = [t[0] * k, t[1] * k, t[2] * k, 1.0];
                }
            }
        }
        Blend::Multiply if math.linear => separable_linear(base, top, op, |b, s| b * s),
        Blend::Add if math.linear => separable_linear(base, top, op, move |b, s| (b + s).min(top_limit.max(b).max(s))),
        Blend::Multiply => separable(base, top, op, |b, s| b * s),
        Blend::Add => separable(base, top, op, move |b, s| (b + s).min(top_limit.max(b).max(s))),
        Blend::Darken => separable(base, top, op, f32::min),
        Blend::Lighten => separable(base, top, op, f32::max),
        Blend::Difference => separable(base, top, op, |b, s| (b - s).abs()),
        Blend::Subtract => separable(base, top, op, |b, s| (b - s).max(0.0)),
        Blend::LinearBurn => separable(base, top, op, |b, s| (b + s - 1.0).max(0.0)),
        Blend::Divide => separable(base, top, op, move |b, s| if s <= 0.0 { 1.0 } else { (b / s).min(top_limit.max(b)) }),
        Blend::ColorBurn => bounded(base, top, op, burn),
        Blend::ColorDodge => bounded(base, top, op, dodge),
        Blend::Screen => bounded(base, top, op, screen),
        Blend::Exclusion => bounded(base, top, op, |b, s| b + s - 2.0 * b * s),
        Blend::Overlay => bounded(base, top, op, |b, s| hard_light(s, b)),
        Blend::HardLight => bounded(base, top, op, hard_light),
        Blend::SoftLight => bounded(base, top, op, soft_light),
        Blend::VividLight => bounded(base, top, op, |b, s| if s < 0.5 { burn(b, 2.0 * s) } else { dodge(b, 2.0 * s - 1.0) }),
        Blend::LinearLight => bounded(base, top, op, |b, s| (b + 2.0 * s - 1.0).clamp(0.0, 1.0)),
        Blend::PinLight => bounded(base, top, op, |b, s| if s < 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) }),
        Blend::HardMix => bounded(base, top, op, |b, s| if b + s >= 1.0 { 1.0 } else { 0.0 }),
        Blend::DarkerColor => whole(base, top, op, |b, s| if lum(s) < lum(b) { s } else { b }),
        Blend::LighterColor => whole(base, top, op, |b, s| if lum(s) > lum(b) { s } else { b }),
        Blend::Hue => whole_bounded(base, top, op, |b, s| set_lum(set_sat(s, sat(b)), lum(b))),
        Blend::Saturation => whole_bounded(base, top, op, |b, s| set_lum(set_sat(b, sat(s)), lum(b))),
        Blend::Color => whole_bounded(base, top, op, |b, s| set_lum(s, lum(b))),
        Blend::Luminosity => whole_bounded(base, top, op, |b, s| set_lum(b, lum(s))),
        Blend::StencilAlpha => cut(base, top, |t| 1.0 - op + op * t[3]),
        Blend::StencilLuma => cut(base, top, |t| 1.0 - op + op * brightness(t)),
        Blend::SilhouetteAlpha => cut(base, top, |t| 1.0 - op * t[3]),
        Blend::SilhouetteLuma => cut(base, top, |t| 1.0 - op * brightness(t)),
    }
}

#[inline]
fn brightness(t: &Px) -> f32 {
    vv_frame::luma([t[0], t[1], t[2]]).clamp(0.0, 1.0)
}

#[inline(always)]
fn cut(base: &mut [Px], top: &[Px], keep: impl Fn(&Px) -> f32) {
    for (b, t) in base.iter_mut().zip(top) {
        let k = keep(t).clamp(0.0, 1.0);
        *b = b.map(|v| v * k);
    }
}

#[inline(always)]
fn normal(base: &mut [Px], top: &[Px], op: f32) {
    for (b, t) in base.iter_mut().zip(top) {
        let k = 1.0 - t[3] * op;
        for c in 0..4 {
            b[c] = t[c] * op + b[c] * k;
        }
    }
}

fn normal_linear(base: &mut [Px], top: &[Px], op: f32) {
    for (b, t) in base.iter_mut().zip(top) {
        let a = t[3] * op;
        if a >= 1.0 - 1e-6 {
            *b = *t;
        } else if a <= 1e-6 || b[3] <= 1e-6 {
            // Nothing to mix with, so the plain formula is exact.
            let k = 1.0 - a;
            for c in 0..4 {
                b[c] = t[c] * op + b[c] * k;
            }
        } else {
            let ao = a + b[3] * (1.0 - a);
            let (ks, kb, k) = (1.0 / t[3], 1.0 / b[3], b[3] * (1.0 - a));
            for c in 0..3 {
                let v = to_linear(t[c] * ks) * a + to_linear(b[c] * kb) * k;
                b[c] = from_linear(v / ao) * ao;
            }
            b[3] = ao;
        }
    }
}

/// Pixels handled at once, one array per channel, so that the compiler can use wide registers.
const N: usize = 8;
type Lanes = [[f32; N]; 4];

#[inline(always)]
fn split(p: &[Px; N]) -> Lanes {
    std::array::from_fn(|c| std::array::from_fn(|i| p[i][c]))
}

/// `co = (1 - ab) cs + (1 - as) cb + as ab B(Cb, Cs)`, with `f` on straight channels of `N` pixels.
#[inline(always)]
fn mix(base: &mut [Px], top: &[Px], op: f32, f: impl Fn(&Lanes, &Lanes, &mut Lanes)) {
    let eight = |b: &mut [Px; N], t: &[Px; N]| {
        let (bl, tl) = (split(b), split(t));
        let (mut cb, mut cs, mut m) = (bl, tl, [[0.0f32; N]; 4]);
        for c in 0..3 {
            for i in 0..N {
                cb[c][i] = bl[c][i] / bl[3][i].max(1e-6);
                cs[c][i] = tl[c][i] / tl[3][i].max(1e-6);
            }
        }
        f(&cb, &cs, &mut m);
        let mut out = bl;
        for c in 0..3 {
            for i in 0..N {
                let (sa, ba) = (tl[3][i] * op, bl[3][i]);
                // Where one of the two is clear there is nothing to mix, and light without alpha is simply added.
                let both = sa > 1e-6 && ba > 1e-6;
                let plain = tl[c][i] * op + bl[c][i] * (1.0 - sa);
                let mixed = (1.0 - ba) * tl[c][i] * op + (1.0 - sa) * bl[c][i] + sa * ba * m[c][i];
                out[c][i] = if both { mixed } else { plain };
            }
        }
        for i in 0..N {
            let sa = tl[3][i] * op;
            out[3][i] = sa + bl[3][i] * (1.0 - sa);
        }
        for (i, p) in b.iter_mut().enumerate() {
            *p = [out[0][i], out[1][i], out[2][i], out[3][i]];
        }
    };
    let n = base.len().min(top.len());
    let (b, b_rest) = base[..n].as_chunks_mut::<N>();
    let (t, t_rest) = top[..n].as_chunks::<N>();
    for (b, t) in b.iter_mut().zip(t) {
        eight(b, t);
    }
    if !b_rest.is_empty() {
        let (mut b, mut t) = ([[0.0; 4]; N], [[0.0; 4]; N]);
        b[..b_rest.len()].copy_from_slice(b_rest);
        t[..t_rest.len()].copy_from_slice(t_rest);
        eight(&mut b, &t);
        b_rest.copy_from_slice(&b[..t_rest.len()]);
    }
}

#[inline(always)]
fn separable(base: &mut [Px], top: &[Px], op: f32, f: impl Fn(f32, f32) -> f32) {
    mix(base, top, op, |b, s, m| {
        for c in 0..3 {
            for i in 0..N {
                m[c][i] = f(b[c][i], s[c][i]);
            }
        }
    });
}

fn separable_linear(base: &mut [Px], top: &[Px], op: f32, f: impl Fn(f32, f32) -> f32) {
    for (b, t) in base.iter_mut().zip(top) {
        let (sa, ba) = (t[3] * op, b[3]);
        if sa <= 1e-6 || ba <= 1e-6 {
            for c in 0..4 {
                b[c] = t[c] * op + b[c] * (1.0 - sa);
            }
            continue;
        }
        let ao = sa + ba * (1.0 - sa);
        let (ks, kb) = (1.0 / t[3], 1.0 / ba);
        for c in 0..3 {
            let (cb, cs) = (to_linear(b[c] * kb), to_linear(t[c] * ks));
            let v = (1.0 - ba) * sa * cs + (1.0 - sa) * ba * cb + sa * ba * f(cb, cs);
            b[c] = from_linear(v / ao) * ao;
        }
        b[3] = ao;
    }
}

/// For formulas that only make sense from 0 to 1. Light above white in the backdrop is added back afterwards.
#[inline(always)]
fn bounded(base: &mut [Px], top: &[Px], op: f32, f: impl Fn(f32, f32) -> f32) {
    separable(base, top, op, |b, s| f(b.clamp(0.0, 1.0), s.clamp(0.0, 1.0)) + (b - 1.0).max(0.0));
}

#[inline(always)]
fn whole(base: &mut [Px], top: &[Px], op: f32, f: impl Fn([f32; 3], [f32; 3]) -> [f32; 3]) {
    mix(base, top, op, |b, s, m| {
        for i in 0..N {
            let v = f([b[0][i], b[1][i], b[2][i]], [s[0][i], s[1][i], s[2][i]]);
            (m[0][i], m[1][i], m[2][i]) = (v[0], v[1], v[2]);
        }
    });
}

#[inline(always)]
fn whole_bounded(base: &mut [Px], top: &[Px], op: f32, f: impl Fn([f32; 3], [f32; 3]) -> [f32; 3]) {
    whole(base, top, op, |b, s| {
        let m = f(b.map(|v| v.clamp(0.0, 1.0)), s.map(|v| v.clamp(0.0, 1.0)));
        std::array::from_fn(|i| m[i] + (b[i] - 1.0).max(0.0))
    });
}

#[inline(always)]
fn screen(b: f32, s: f32) -> f32 {
    b + s - b * s
}

#[inline(always)]
fn dodge(b: f32, s: f32) -> f32 {
    if b <= 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

#[inline(always)]
fn burn(b: f32, s: f32) -> f32 {
    if b >= 1.0 {
        1.0
    } else if s <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

#[inline(always)]
fn hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 { b * 2.0 * s } else { screen(b, 2.0 * s - 1.0) }
}

#[inline(always)]
fn soft_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
        b + (2.0 * s - 1.0) * (d - b)
    }
}

#[inline(always)]
fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

#[inline(always)]
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

#[inline(always)]
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    let mut c = c.map(|v| v + d);
    let l = lum(c);
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if n < 0.0 {
        c = c.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    c
}

#[inline(always)]
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if x > n { c.map(|v| (v - n) * s / (x - n)) } else { [0.0; 3] }
}

/// An even spread of values from 0 to 1, fixed per place.
#[inline]
fn scatter(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    ((h ^ h >> 15) >> 8) as f32 / (1 << 24) as f32
}

const STEPS: usize = 4096;

static LINEAR: LazyLock<Vec<f32>> = LazyLock::new(|| (0..=STEPS + 1).map(|i| color::to_linear(i as f32 / STEPS as f32)).collect());

/// Indexed by the square root of the light, which keeps the dark end exact.
static WORKING: LazyLock<Vec<f32>> = LazyLock::new(|| (0..=STEPS + 1).map(|i| color::from_linear((i as f32 / STEPS as f32).powi(2))).collect());

#[inline]
fn lookup(t: &[f32], v: f32) -> f32 {
    let x = v * STEPS as f32;
    let i = (x as usize).min(STEPS);
    t[i] + (t[i + 1] - t[i]) * (x - i as f32)
}

/// `color::to_linear` from a table inside 0 to 1.
#[inline]
pub(crate) fn to_linear(v: f32) -> f32 {
    if (0.0..=1.0).contains(&v) { lookup(&LINEAR, v) } else { color::to_linear(v) }
}

/// `color::from_linear` from a table inside 0 to 1.
#[inline]
pub(crate) fn from_linear(v: f32) -> f32 {
    if (0.0..=1.0).contains(&v) { lookup(&WORKING, v.sqrt()) } else { color::from_linear(v) }
}

/// `color::hdr_to_sdr` for a whole picture, with the curves from tables.
pub(crate) fn hdr_to_sdr(f: &mut Frame) {
    f.map(|p| {
        if p[3] <= 0.0 {
            return p;
        }
        let c = vv_frame::straight(p).map(to_linear);
        let c = color::tone_map(color::mul(&color::REC2020_TO_REC709, c).map(|v| v.max(0.0)), 1000.0 / color::REFERENCE_NITS);
        vv_frame::premultiply(c.map(from_linear), p[3])
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_match_the_curves() {
        for i in 0..=2000 {
            let v = i as f32 / 1600.0;
            assert!((to_linear(v) - color::to_linear(v)).abs() < 2e-6, "{v}");
            assert!((from_linear(v) - color::from_linear(v)).abs() < 2e-4, "{v} {} {}", from_linear(v), color::from_linear(v));
        }
        let mut f = Frame::from_fn(64, 4, |x, y| [x as f32 / 20.0, y as f32 / 2.0, 0.3, 1.0]);
        let want: Vec<Px> = f.pixels().iter().map(|p| color::hdr_to_sdr(*p)).collect();
        hdr_to_sdr(&mut f);
        assert!(f.pixels().iter().zip(&want).all(|(a, b)| (0..4).all(|c| (a[c] - b[c]).abs() < 5e-4)));
    }

    #[test]
    fn linear_normal_mixes_light() {
        let mut b = [[0.0, 0.0, 0.0, 1.0]];
        row(Blend::Normal, &mut b, &[[0.5, 0.5, 0.5, 0.5]], 1.0, Math { linear: true, hdr: false }, 0, 0);
        assert!((b[0][0] - color::from_linear(0.5)).abs() < 1e-3, "{:?}", b[0]);
        assert_eq!(b[0][3], 1.0);
    }

    #[test]
    fn hdr_add_keeps_highlights() {
        let mut b = [[0.8, 0.8, 0.8, 1.0]];
        row(Blend::Add, &mut b, &[[0.9, 0.9, 0.9, 1.0]], 1.0, Math { linear: false, hdr: true }, 0, 0);
        assert!((b[0][0] - 1.7).abs() < 1e-5);
        let mut b = [[2.0, 0.5, 0.5, 1.0]];
        row(Blend::Overlay, &mut b, &[[0.5, 0.5, 0.5, 1.0]], 1.0, Math { linear: false, hdr: true }, 0, 0);
        assert!((b[0][0] - 2.0).abs() < 1e-5, "{:?}", b[0]);
    }
}
