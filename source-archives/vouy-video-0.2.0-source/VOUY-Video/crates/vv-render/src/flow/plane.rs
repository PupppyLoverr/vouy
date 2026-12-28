//! Brightness pictures for matching.

use rayon::prelude::*;
use vv_frame::Frame;

/// One channel of floats. Brightness runs from 0 to 255.
#[derive(Clone, Default)]
pub struct Plane {
    pub w: usize,
    pub h: usize,
    pub d: Vec<f32>,
}

impl Plane {
    pub fn new(w: usize, h: usize) -> Plane {
        Plane { w, h, d: vec![0.0; w * h] }
    }

    pub fn row(&self, y: usize) -> &[f32] {
        &self.d[y * self.w..(y + 1) * self.w]
    }

    pub fn rows(&mut self) -> impl IndexedParallelIterator<Item = (usize, &mut [f32])> {
        self.d.par_chunks_mut(self.w).enumerate()
    }

    /// Bilinear value where whole numbers are pixel centres. Edges repeat.
    #[inline(always)]
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let x = x.max(0.0).min((self.w - 1) as f32);
        let y = y.max(0.0).min((self.h - 1) as f32);
        let (xi, yi) = (x as usize, y as usize);
        let (fx, fy) = (x - xi as f32, y - yi as f32);
        let (x1, y1) = ((xi + 1).min(self.w - 1), (yi + 1).min(self.h - 1));
        let (a, b) = (&self.d[yi * self.w..][..self.w], &self.d[y1 * self.w..][..self.w]);
        let top = a[xi] + (a[x1] - a[xi]) * fx;
        let low = b[xi] + (b[x1] - b[xi]) * fx;
        top + (low - top) * fy
    }

    /// Brightness of a picture, averaged over squares of `step` pixels. Transparent areas count as black.
    pub fn luma(f: &Frame, step: usize) -> Plane {
        Plane::luma_of(f, step, (0, 0), (f.width().div_ceil(step), f.height().div_ceil(step)))
    }

    /// The same for a part of the picture. `from` is the corner in full size pixels and may lie outside; edges repeat.
    pub fn luma_of(f: &Frame, step: usize, from: (i64, i64), size: (usize, usize)) -> Plane {
        let mut out = Plane::new(size.0.max(1), size.1.max(1));
        let (fw, fh) = (f.width() as i64, f.height() as i64);
        let k = 255.0 / (step * step) as f32;
        out.rows().for_each(|(y, row)| {
            for j in 0..step {
                let sy = (from.1 + (y * step + j) as i64).clamp(0, fh - 1) as usize;
                let src = f.row(sy);
                let mut x0 = from.0;
                for o in row.iter_mut() {
                    let mut s = 0.0;
                    if x0 >= 0 && x0 + step as i64 <= fw {
                        for p in &src[x0 as usize..x0 as usize + step] {
                            s += 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
                        }
                    } else {
                        for i in 0..step as i64 {
                            let p = &src[(x0 + i).clamp(0, fw - 1) as usize];
                            s += 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
                        }
                    }
                    *o += s * k;
                    x0 += step as i64;
                }
            }
        });
        out
    }

    /// Half size with a small blur, which keeps gradients smooth.
    pub fn half(&self) -> Plane {
        let mut out = Plane::new(self.w.div_ceil(2), self.h.div_ceil(2));
        out.rows().for_each(|(y, row)| {
            let r = |j: i32| self.row((2 * y as i32 + j).clamp(0, self.h as i32 - 1) as usize);
            let (a, b, c, d) = (r(-1), r(0), r(1), r(2));
            let col = |x: i32| {
                let x = x.clamp(0, self.w as i32 - 1) as usize;
                a[x] + d[x] + 3.0 * (b[x] + c[x])
            };
            for (x, o) in row.iter_mut().enumerate() {
                let x = 2 * x as i32;
                *o = (col(x - 1) + col(x + 2) + 3.0 * (col(x) + col(x + 1))) / 64.0;
            }
        });
        out
    }

    /// Light 3x3 blur.
    pub fn soft(&self) -> Plane {
        let mut out = Plane::new(self.w, self.h);
        out.rows().for_each(|(y, row)| {
            let (a, b, c) = (self.row(y.saturating_sub(1)), self.row(y), self.row((y + 1).min(self.h - 1)));
            for (x, o) in row.iter_mut().enumerate() {
                let (l, r) = (x.saturating_sub(1), (x + 1).min(self.w - 1));
                *o = (a[l] + a[r] + c[l] + c[r] + 2.0 * (a[x] + c[x] + b[l] + b[r]) + 4.0 * b[x]) / 16.0;
            }
        });
        out
    }

    /// Slopes in x and y.
    pub fn slopes(&self) -> (Plane, Plane) {
        let (mut gx, mut gy) = (Plane::new(self.w, self.h), Plane::new(self.w, self.h));
        gx.rows().zip(gy.rows()).for_each(|((y, gx), (_, gy))| {
            let (a, b, c) = (self.row(y.saturating_sub(1)), self.row(y), self.row((y + 1).min(self.h - 1)));
            for x in 0..self.w {
                let (l, r) = (x.saturating_sub(1), (x + 1).min(self.w - 1));
                gx[x] = (3.0 * (a[r] - a[l] + c[r] - c[l]) + 10.0 * (b[r] - b[l])) / 32.0;
                gy[x] = (3.0 * (c[l] - a[l] + c[r] - a[r]) + 10.0 * (c[x] - a[x])) / 32.0;
            }
        });
        (gx, gy)
    }

    /// Resizes by bilinear reads and multiplies the values.
    pub fn grown(&self, w: usize, h: usize, gain: f32) -> Plane {
        let mut out = Plane::new(w, h);
        let (kx, ky) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        out.rows().for_each(|(y, row)| {
            let v = (y as f32 + 0.5) * ky - 0.5;
            for (x, o) in row.iter_mut().enumerate() {
                *o = self.at((x as f32 + 0.5) * kx - 0.5, v) * gain;
            }
        });
        out
    }
}
