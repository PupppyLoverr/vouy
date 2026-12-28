//! Cuts out the main subject with U2-Net (small), then fits the mask to edges in the picture with a colour guided filter.
//!
//! Every frame is worked out on its own, so export and preview agree. To keep the mask calm the model always sees the same
//! scale and shape, and its answer is used as it is, without stretching it per frame.

use crate::models::net::{Net, flat};
use rayon::prelude::*;
use rten_tensor::Tensor;
use std::sync::OnceLock;
use vv_frame::{Frame, premultiply, straight};

/// Longest side of the picture the model sees.
const SIDE: usize = 384;
/// Longest side of the grid on which edges are fitted.
const GRID: usize = 640;

fn net() -> &'static Net {
    static NET: OnceLock<Net> = OnceLock::new();
    NET.get_or_init(|| Net::bundled(include_bytes!("../assets/u2netp.onnx")))
}

/// Cuts the main subject out of a picture. The result has the subject in the alpha channel. Uses a small built-in model.
pub fn subject(frame: &Frame, max: (usize, usize)) -> Option<Frame> {
    let (fw, fh) = frame.size();
    let (w, h) = Frame::fit_size(fw, fh, max);
    if w < 8 || h < 8 {
        return None;
    }
    let rough = guess(frame, SIDE)?;
    let sized;
    let picture = if (w, h) == (fw, fh) {
        frame
    } else {
        sized = frame.resized(w, h);
        &sized
    };
    Some(fit(picture, &rough))
}

/// A small mask from 0 to 1.
pub(crate) struct Mask {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

impl Mask {
    fn sample(&self, x: f32, y: f32) -> f32 {
        let (x, y) = ((x * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (y * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (u, v) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| self.v[y * self.w + x];
        (at(x0, y0) * (1.0 - u) + at(x1, y0) * u) * (1.0 - v) + (at(x0, y1) * (1.0 - u) + at(x1, y1) * u) * v
    }
}

/// What the model sees as the subject, on a small grid.
pub(crate) fn guess(frame: &Frame, side: usize) -> Option<Mask> {
    let (fw, fh) = frame.size();
    let k = side as f32 / fw.max(fh) as f32;
    let size = |v: usize| ((v as f32 * k / 32.0).round() as usize * 32).max(64);
    let (w, h) = (size(fw), size(fh));
    let small = frame.resized(w, h);
    // Dark pictures are lifted, because the model was trained on well lit ones.
    let mut light: Vec<f32> = small.pixels().iter().step_by(7).map(|p| p[0].max(p[1]).max(p[2])).collect();
    let n = light.len() * 98 / 100;
    let top = *light.select_nth_unstable_by(n, f32::total_cmp).1;
    let gain = (0.95 / top.max(0.05)).clamp(1.0, 3.0);
    let mut data = vec![0f32; 3 * w * h];
    data.par_chunks_mut(w * h).enumerate().for_each(|(c, plane)| {
        let (mean, dev) = ([0.485, 0.456, 0.406][c], [0.229, 0.224, 0.225][c]);
        for (o, p) in plane.iter_mut().zip(small.pixels()) {
            *o = ((p[c] * gain).min(1.0) - mean) / dev;
        }
    });
    let net = net();
    let out = net.run(vec![(net.input(0), Tensor::from_data(&[1, 3, h, w], data).into())], net.outputs()).ok()?;
    Some(Mask { w, h, v: flat(out.into_iter().next()?).ok()? })
}

/// Local straight lines from colour to mask, worked out on a small grid and used on the full picture.
fn fit(picture: &Frame, rough: &Mask) -> Frame {
    const EPS: f32 = 0.0004;
    let (w, h) = picture.size();
    let (gw, gh) = Frame::fit_size(w, h, (GRID, GRID));
    let small;
    let guide = if (gw, gh) == (w, h) {
        picture
    } else {
        small = picture.resized(gw, gh);
        &small
    };
    let r = (gw.max(gh) as f32 / rough.w.max(rough.h) as f32 * 3.5).round().max(2.0) as usize;
    let mut sums = vec![[0f32; 13]; gw * gh];
    sums.par_chunks_mut(gw).enumerate().for_each(|(y, row)| {
        for (x, (o, p)) in row.iter_mut().zip(guide.row(y)).enumerate() {
            let m = rough.sample((x as f32 + 0.5) / gw as f32, (y as f32 + 0.5) / gh as f32);
            let [r, g, b, _] = *p;
            *o = [r, g, b, m, r * m, g * m, b * m, r * r, r * g, r * b, g * g, g * b, b * b];
        }
    });
    average(&mut sums, gw, gh, r);
    let mut lines: Vec<[f32; 4]> = sums
        .par_iter()
        .map(|s| {
            let [r, g, b, m, rm, gm, bm, rr, rg, rb, gg, gb, bb] = *s;
            let (a, d, f) = (rr - r * r + EPS, gg - g * g + EPS, bb - b * b + EPS);
            let (b1, c1, e1) = (rg - r * g, rb - r * b, gb - g * b);
            let (x, y, z) = (rm - r * m, gm - g * m, bm - b * m);
            let (i0, i1, i2) = (d * f - e1 * e1, c1 * e1 - b1 * f, b1 * e1 - c1 * d);
            let det = a * i0 + b1 * i1 + c1 * i2;
            let k = if det.abs() > 1e-14 { 1.0 / det } else { 0.0 };
            let (j1, j2, l2) = (a * f - c1 * c1, b1 * c1 - a * e1, a * d - b1 * b1);
            let (p, q, t) = ((i0 * x + i1 * y + i2 * z) * k, (i1 * x + j1 * y + j2 * z) * k, (i2 * x + j2 * y + l2 * z) * k);
            [p, q, t, m - p * r - q * g - t * b]
        })
        .collect();
    average(&mut lines, gw, gh, r);
    let (kx, ky) = (gw as f32 / w as f32, gh as f32 / h as f32);
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        let fy = ((y as f32 + 0.5) * ky - 0.5).clamp(0.0, gh as f32 - 1.0);
        let y0 = fy as usize;
        let (up, down) = (&lines[y0 * gw..][..gw], &lines[(y0 + 1).min(gh - 1) * gw..][..gw]);
        let v = fy - y0 as f32;
        for (x, (o, p)) in row.iter_mut().zip(picture.row(y)).enumerate() {
            let fx = ((x as f32 + 0.5) * kx - 0.5).clamp(0.0, gw as f32 - 1.0);
            let x0 = fx as usize;
            let (x1, u) = ((x0 + 1).min(gw - 1), fx - x0 as f32);
            let l: [f32; 4] = std::array::from_fn(|c| (up[x0][c] * (1.0 - u) + up[x1][c] * u) * (1.0 - v) + (down[x0][c] * (1.0 - u) + down[x1][c] * u) * v);
            let m = l[0] * p[0] + l[1] * p[1] + l[2] * p[2] + l[3];
            // Faint haze and small holes go to the ends.
            let m = ((m - 0.06) / 0.88).clamp(0.0, 1.0);
            *o = premultiply(straight(*p), m * p[3]);
        }
    });
    out
}

/// Mean over a square around every pixel.
fn average<const N: usize>(v: &mut [[f32; N]], w: usize, h: usize, r: usize) {
    v.par_chunks_mut(w).for_each_init(Vec::new, |line, row| {
        line.clear();
        line.extend_from_slice(row);
        let mut sum = [0f32; N];
        line[..r.min(w)].iter().for_each(|p| add(&mut sum, p, 1.0));
        for (x, o) in row.iter_mut().enumerate() {
            if x + r < w {
                add(&mut sum, &line[x + r], 1.0);
            }
            if x > r {
                add(&mut sum, &line[x - r - 1], -1.0);
            }
            let k = 1.0 / ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as f32;
            *o = sum.map(|s| s * k);
        }
    });
    let rows = v.to_vec();
    let block = h.div_ceil(16).max(16);
    v.par_chunks_mut(w * block).enumerate().for_each(|(b, part)| {
        let first = b * block;
        let mut sum = vec![[0f32; N]; w];
        for y in first.saturating_sub(r)..(first + r).min(h) {
            sum.iter_mut().zip(&rows[y * w..][..w]).for_each(|(s, p)| add(s, p, 1.0));
        }
        for (i, row) in part.chunks_mut(w).enumerate() {
            let y = first + i;
            if y + r < h {
                sum.iter_mut().zip(&rows[(y + r) * w..][..w]).for_each(|(s, p)| add(s, p, 1.0));
            }
            if i > 0 && y > r {
                sum.iter_mut().zip(&rows[(y - r - 1) * w..][..w]).for_each(|(s, p)| add(s, p, -1.0));
            }
            let k = 1.0 / ((y + r).min(h - 1) - y.saturating_sub(r) + 1) as f32;
            row.iter_mut().zip(&sum).for_each(|(o, s)| *o = s.map(|s| s * k));
        }
    });
}

fn add<const N: usize>(sum: &mut [f32; N], p: &[f32; N], k: f32) {
    for (s, v) in sum.iter_mut().zip(p) {
        *s += v * k;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_squares() {
        let (w, h) = (37, 45);
        let v: Vec<[f32; 1]> = (0..w * h).map(|i| [((i * 7919) % 101) as f32]).collect();
        for r in [2, 5, 50] {
            let mut a = v.clone();
            average(&mut a, w, h, r);
            for (x, y) in [(0, 0), (36, 44), (10, 20), (30, 16), (5, 31)] {
                let (mut s, mut n) = (0.0, 0.0);
                for j in y.max(r) - r..=(y + r).min(h - 1) {
                    for i in x.max(r) - r..=(x + r).min(w - 1) {
                        s += v[j * w + i][0];
                        n += 1.0;
                    }
                }
                assert!((a[y * w + x][0] - s / n).abs() < 0.01, "{r} {x} {y}");
            }
        }
    }

    #[test]
    fn mask_snaps_to_an_edge() {
        // The rough mask is soft and two pixels off. The picture has a sharp edge at 96.
        let picture = Frame::from_fn(192, 96, |x, _| if x < 96 { [0.8, 0.3, 0.2, 1.0] } else { [0.1, 0.2, 0.6, 1.0] });
        let rough = Mask { w: 48, h: 24, v: (0..48 * 24).map(|i| ((25.5 - (i % 48) as f32) / 3.0).clamp(0.0, 1.0)).collect() };
        let out = fit(&picture, &rough);
        assert!(out.at(92, 48)[3] > 0.85 && out.at(99, 48)[3] < 0.2, "{} {}", out.at(92, 48)[3], out.at(99, 48)[3]);
        assert!(out.at(20, 48)[3] > 0.98 && out.at(180, 48)[3] < 0.02);
    }
}
