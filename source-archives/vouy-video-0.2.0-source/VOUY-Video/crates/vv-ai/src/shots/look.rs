//! Numbers and small planes taken from one picture.

use vv_frame::{Frame, luma};

/// Longest side of the grid for comparing pictures.
const GRID: usize = 160;

/// A picture reduced to what comparing needs.
pub(super) struct Look {
    pub w: usize,
    pub h: usize,
    /// Light, then blue and red difference around 128.
    pub y: Vec<u8>,
    pub cb: Vec<u8>,
    pub cr: Vec<u8>,
    /// Light at half the grid size.
    pub half: Vec<u8>,
    pub stats: Stats,
}

#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Stats {
    pub color: [f32; 3],
    pub light: f32,
    pub contrast: f32,
    pub sharpness: f32,
    pub colorfulness: f32,
    /// Share of the picture with fine structure.
    pub edges: f32,
}

impl Look {
    pub fn new(f: &Frame) -> Look {
        let (fw, fh) = f.size();
        // Whole blocks of pixels are averaged, so the grid is a clean fraction of the picture.
        let k = fw.max(fh).div_ceil(GRID).max(1);
        let (w, h) = ((fw / k).max(1), (fh / k).max(1));
        let mut plane = vec![0f32; fw * fh];
        for (o, p) in plane.iter_mut().zip(f.pixels()) {
            *o = luma([p[0], p[1], p[2]]).clamp(0.0, 1.0);
        }
        let n = w * h;
        let (mut y, mut cb, mut cr) = (vec![0u8; n], vec![0u8; n], vec![0u8; n]);
        let mut sum = [0f64; 3];
        let (mut rg, mut yb, mut rg2, mut yb2, mut l2) = (0f64, 0f64, 0f64, 0f64, 0f64);
        for gy in 0..h {
            for gx in 0..w {
                let mut c = [0f32; 3];
                for j in 0..k.min(fh) {
                    let row = &f.row(gy * k + j)[gx * k..((gx + 1) * k).min(fw)];
                    for p in row {
                        c = [c[0] + p[0], c[1] + p[1], c[2] + p[2]];
                    }
                }
                let c = c.map(|v| (v / (k * k) as f32).clamp(0.0, 1.0));
                let l = luma(c);
                let i = gy * w + gx;
                y[i] = (l * 255.0 + 0.5) as u8;
                cb[i] = (128.0 + (c[2] - l) * 137.0).clamp(0.0, 255.0) as u8;
                cr[i] = (128.0 + (c[0] - l) * 162.0).clamp(0.0, 255.0) as u8;
                for (s, v) in sum.iter_mut().zip(c) {
                    *s += v as f64;
                }
                let (a, b) = ((c[0] - c[1]) as f64, ((c[0] + c[1]) / 2.0 - c[2]) as f64);
                (rg, yb, rg2, yb2) = (rg + a, yb + b, rg2 + a * a, yb2 + b * b);
                l2 += (l * l) as f64;
            }
        }
        let m = n as f64;
        let color = sum.map(|s| (s / m) as f32);
        let light = luma(color);
        let (srg, syb) = ((rg2 / m - (rg / m).powi(2)).max(0.0), (yb2 / m - (yb / m).powi(2)).max(0.0));
        let colorfulness = ((srg + syb).sqrt() + 0.3 * ((rg / m).powi(2) + (yb / m).powi(2)).sqrt()) as f32;
        let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
        let mut half = vec![0u8; hw * hh];
        for j in 0..hh {
            for i in 0..hw {
                let at = |x: usize, z: usize| y[(j * 2 + z).min(h - 1) * w + (i * 2 + x).min(w - 1)] as u16;
                half[j * hw + i] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
            }
        }
        let (sharpness, edges) = crispness(&plane, fw, fh);
        let contrast = ((l2 / m) as f32 - light * light).max(0.0).sqrt();
        // The middle of Hasler and Süsstrunk's scale is about 0.18 here. 0.35 is very colourful.
        let stats = Stats { color, light, contrast, sharpness, colorfulness: (colorfulness / 0.4).min(1.0), edges };
        Look { w, h, y, cb, cr, half, stats }
    }

    /// Mean difference between two pictures, 0 to 255. Colour counts as much as light.
    pub fn difference(&self, o: &Look) -> f32 {
        if self.y.len() != o.y.len() {
            return 255.0;
        }
        let d = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>();
        (d(&self.y, &o.y) + 2 * d(&self.cb, &o.cb) + 2 * d(&self.cr, &o.cr)) as f32 / (self.y.len() as f32 * 2.2)
    }

    /// Difference of light and colour spread, 0 to 1, whatever the place in the picture.
    pub fn palette_shift(&self, o: &Look) -> f32 {
        let count = |l: &Look| {
            let mut n = [0i32; 512];
            for ((y, b), r) in l.y.iter().zip(&l.cb).zip(&l.cr) {
                // Colour differences rarely leave the middle half of their range.
                let c = |v: u8| ((v as i32 - 64) / 16).clamp(0, 7) as usize;
                n[(*y as usize >> 5) << 6 | c(*b) << 3 | c(*r)] += 1;
            }
            n
        };
        count(self).iter().zip(count(o)).map(|(a, b)| (a - b).abs()).sum::<i32>() as f32 / (2 * self.y.len()) as f32
    }

    /// How well this picture is the mean of two others: 0 is exact, 1 is no better than chance.
    pub fn between(&self, a: &Look, b: &Look) -> f32 {
        let (mut off, mut gap) = (0u32, 1u32);
        for (s, x, z) in [(&self.y, &a.y, &b.y), (&self.cb, &a.cb, &b.cb), (&self.cr, &a.cr, &b.cr)] {
            for ((m, p), q) in s.iter().zip(x).zip(z) {
                off += (2 * *m as i32 - *p as i32 - *q as i32).unsigned_abs();
                gap += p.abs_diff(*q) as u32;
            }
        }
        off as f32 / gap as f32
    }

    /// Whether two pictures show the same shapes, from -1 to 1, whatever the light.
    pub fn likeness(&self, o: &Look) -> f32 {
        let n = self.half.len() as f32;
        let mean = |v: &[u8]| v.iter().map(|x| *x as u32).sum::<u32>() as f32 / n;
        let (ma, mb) = (mean(&self.half), mean(&o.half));
        let (mut ab, mut aa, mut bb) = (0f32, 1e-3f32, 1e-3f32);
        for (a, b) in self.half.iter().zip(&o.half) {
            let (a, b) = (*a as f32 - ma, *b as f32 - mb);
            (ab, aa, bb) = (ab + a * b, aa + a * a, bb + b * b);
        }
        ab / (aa * bb).sqrt()
    }
}

/// Sharpness from 0 to 1 of the sharpest parts, and the share of the picture with fine structure.
fn crispness(y: &[f32], w: usize, h: usize) -> (f32, f32) {
    const B: usize = 24;
    if w < B + 8 || h < B + 8 {
        return (0.5, 0.0);
    }
    let mut blocks = vec![];
    for by in (4..h - B - 3).step_by(B) {
        for bx in (4..w - B - 3).step_by(B) {
            let (mut fine, mut wide) = (0f32, 0f32);
            for j in (by..by + B).step_by(2) {
                let r = |d: i64| &y[(j as i64 + d) as usize * w..][..w];
                let (u4, u1, m, d1, d4) = (r(-4), r(-1), r(0), r(1), r(4));
                for i in bx..bx + B {
                    fine += (m[i + 1] - m[i - 1]).abs() + (d1[i] - u1[i]).abs();
                    wide += (m[i + 4] - m[i - 4]).abs() + (d4[i] - u4[i]).abs();
                }
            }
            let n = (B * B / 2) as f32;
            blocks.push((fine / n, wide / n));
        }
    }
    let edges = blocks.iter().filter(|b| b.0 > 0.045).count() as f32 / blocks.len() as f32;
    // Steps across two pixels against steps across eight. A blurred edge changes slowly, so the first is small.
    let mut rates: Vec<f32> = blocks.iter().filter(|b| b.1 > 0.04).map(|b| b.0 / b.1).collect();
    if rates.len() < 3 {
        return (0.4, edges);
    }
    let k = rates.len() * 4 / 5;
    let top = *rates.select_nth_unstable_by(k, f32::total_cmp).1;
    (((top - 0.27) / 0.25).clamp(0.0, 1.0), edges)
}
