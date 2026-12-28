use super::TransitionContext;
use super::kit::*;
use super::simd::V;
use rayon::prelude::*;
use vv_frame::Frame;

wide! {
pub fn dissolve(from: &Frame, to: &Frame, t: f32) -> Frame {
    let mut out = Frame::raw(from.width(), from.height());
    out.rows_mut().for_each(|(y, row)| {
        for ((o, a), b) in row.iter_mut().zip(from.row(y)).zip(to.row(y)) {
            *o = V::new(a).lerp(V::new(b), t).px();
        }
    });
    out
}
}

/// Through a colour. The colour follows the outline of the pictures, so a title dips without a full card behind it.
pub fn dip(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let c = cx.params.color("color");
    let first = t < 0.5;
    let cover = smooth(0.0, 0.5, if first { t } else { 1.0 - t });
    // How much of each outline the colour fills.
    let (ka, kb) = (smooth(1.0, 0.5, t), smooth(0.0, 0.5, t));
    let mut out = Frame::raw(from.width(), from.height());
    out.rows_mut().for_each(|(y, row)| {
        for ((o, a), b) in row.iter_mut().zip(from.row(y)).zip(to.row(y)) {
            let p = V::new(if first { a } else { b });
            let fill = (a[3] * ka).max(b[3] * kb) * c[3];
            let paint = V::new(&[c[0] * fill, c[1] * fill, c[2] * fill, fill]);
            // A see-through colour lets the picture show instead of a hole.
            *o = (p.lerp(paint, cover) + p * (cover * (1.0 - c[3]))).px();
        }
    });
    out
}

/// Both pictures overlap at more than half strength in light, like a double exposure.
pub fn additive(from: &Frame, to: &Frame, t: f32) -> Frame {
    let (ka, kb) = (1.0 - t * t * t, 1.0 - (1.0 - t).powi(3));
    let top = ceiling(from, to);
    let k = V::new(&[1.0 / (top * top), 1.0 / (top * top), 1.0 / (top * top), 1.0]);
    let mut out = Frame::raw(from.width(), from.height());
    out.rows_mut().for_each(|(y, row)| {
        for ((o, a), b) in row.iter_mut().zip(from.row(y)).zip(to.row(y)) {
            let (a, b) = (V::new(a).light() * ka, V::new(b).light() * kb);
            *o = (a + b - a * b * k).unlight().px();
        }
    });
    out
}

pub fn blur(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let bell = (PI * t).sin();
    let sigma = cx.params.num("radius") * cx.scale * 0.5 * bell * bell;
    let k = smooth(0.25, 0.75, t);
    let one = |f: &Frame| gauss(f, sigma);
    let a = (k < 1.0).then(|| one(from));
    let b = (k > 0.0).then(|| one(to));
    let (w, h) = from.size();
    let ups = [&a, &b].map(|l| l.as_ref().map(|l| Up::new(&l.frame, w, l.factor)));
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        scratch(|tmp, other, _| match &ups {
            [Some(a), Some(b)] => {
                a.row(y, tmp, row);
                other.resize(w, [0.0; 4]);
                b.row(y, tmp, other);
                for (o, p) in row.iter_mut().zip(other.iter()) {
                    *o = V::new(o).lerp(V::new(p), k).unlight().px();
                }
            }
            [a, b] => {
                a.as_ref().or(b.as_ref()).unwrap().row(y, tmp, row);
                row.iter_mut().for_each(|o| *o = V::new(o).unlight().px());
            }
        })
    });
    out
}

/// Bright parts change first. Brightness is ranked against the rest of the picture, so dark and bright shots change at the same pace.
pub fn luma(from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let soft = cx.params.num("softness").max(0.02) * 1.2;
    let invert = cx.params.bool("invert");
    let step = (from.pixels().len() / 60_000).max(1);
    let mut count = [0u32; 257];
    let bin = |p: &[f32; 4]| (vv_frame::luma(vv_frame::straight(*p)).clamp(0.0, 1.0) * 256.0) as usize;
    from.pixels().iter().step_by(step).for_each(|p| count[bin(p).min(256)] += 1);
    let total = count.iter().sum::<u32>().max(1) as f32;
    let mut below = 0.0;
    // A part of the plain brightness keeps flat areas in order when many pixels share a rank.
    let rank: Vec<f32> = (0..258)
        .map(|i| {
            let n = count.get(i).copied().unwrap_or(0) as f32;
            let r = (below + n * 0.5) / total;
            below += n;
            r * 0.75 + (i as f32 / 256.0).min(1.0) * 0.25
        })
        .collect();
    let edge = (1.0 + soft) * t;
    matte(from, to, |y, m| {
        for (k, p) in m.iter_mut().zip(from.row(y)) {
            let v = vv_frame::luma(vv_frame::straight(*p)).clamp(0.0, 1.0) * 256.0;
            let i = v as usize;
            let r = lerp(rank[i], rank[i + 1], v - i as f32);
            let order = if invert { r } else { 1.0 - r };
            *k = smooth(order, order + soft, edge);
        }
    })
}
