//! The picture type every part shares, and colour conversions.
//!
//! A [`Frame`] holds premultiplied RGBA in 32-bit floats. Values are encoded with a plain 2.4 gamma,
//! where 1.0 is reference white (203 nits in HDR). SDR pictures use 0 to 1 and pass through unchanged.
//! Highlights in HDR sequences go above 1. Primaries are Rec.709 for SDR sequences and Rec.2020 for HDR.

pub mod color;
mod pool;

pub use pool::free_buffers;

use rayon::prelude::*;

pub type Px = [f32; 4];

/// Premultiplied RGBA picture. Memory is reused when frames are dropped.
pub struct Frame {
    width: usize,
    height: usize,
    px: Vec<Px>,
}

impl Clone for Frame {
    fn clone(&self) -> Self {
        let mut f = Frame::raw(self.width, self.height);
        f.px.par_chunks_mut(1 << 14).zip(self.px.par_chunks(1 << 14)).for_each(|(a, b)| a.copy_from_slice(b));
        f
    }
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frame({}x{})", self.width, self.height)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        pool::give(std::mem::take(&mut self.px));
    }
}

impl Frame {
    /// Transparent black.
    pub fn new(width: usize, height: usize) -> Self {
        Self::filled(width, height, [0.0; 4])
    }

    pub fn filled(width: usize, height: usize, color: Px) -> Self {
        let mut f = Self::raw(width, height);
        f.px.par_chunks_mut(1 << 14).for_each(|c| c.fill(color));
        f
    }

    /// A frame with unspecified contents, for callers that write every pixel.
    pub fn raw(width: usize, height: usize) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        Frame { width, height, px: pool::take(width * height) }
    }

    pub fn from_fn(width: usize, height: usize, f: impl Fn(usize, usize) -> Px + Sync) -> Self {
        let mut out = Self::raw(width, height);
        out.rows_mut().for_each(|(y, row)| row.iter_mut().enumerate().for_each(|(x, p)| *p = f(x, y)));
        out
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub fn pixels(&self) -> &[Px] {
        &self.px
    }

    pub fn pixels_mut(&mut self) -> &mut [Px] {
        &mut self.px
    }

    pub fn row(&self, y: usize) -> &[Px] {
        &self.px[y * self.width..(y + 1) * self.width]
    }

    /// Rows with their index, in parallel.
    pub fn rows_mut(&mut self) -> impl IndexedParallelIterator<Item = (usize, &mut [Px])> {
        self.px.par_chunks_mut(self.width).enumerate()
    }

    #[inline]
    pub fn at(&self, x: usize, y: usize) -> Px {
        self.px[y * self.width + x]
    }

    /// Edge pixels repeat outside the frame.
    #[inline]
    pub fn clamped(&self, x: i64, y: i64) -> Px {
        self.px[y.clamp(0, self.height as i64 - 1) as usize * self.width + x.clamp(0, self.width as i64 - 1) as usize]
    }

    /// Transparent outside the frame.
    #[inline]
    pub fn inside(&self, x: i64, y: i64) -> Px {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 { [0.0; 4] } else { self.px[y as usize * self.width + x as usize] }
    }

    /// Bilinear sample at pixel coordinates, where 0.5 is the centre of the first pixel. Edges repeat.
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> Px {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        lerp2(self.clamped(x0, y0), self.clamped(x0 + 1, y0), self.clamped(x0, y0 + 1), self.clamped(x0 + 1, y0 + 1), fx, fy)
    }

    /// Bilinear sample that fades to transparent at the edges.
    #[inline]
    pub fn sample_inside(&self, x: f32, y: f32) -> Px {
        let (x, y) = (x - 0.5, y - 0.5);
        if x <= -1.0 || y <= -1.0 || x >= self.width as f32 || y >= self.height as f32 {
            return [0.0; 4];
        }
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        lerp2(self.inside(x0, y0), self.inside(x0 + 1, y0), self.inside(x0, y0 + 1), self.inside(x0 + 1, y0 + 1), fx, fy)
    }

    /// Runs `f` on every pixel in parallel.
    pub fn map(&mut self, f: impl Fn(Px) -> Px + Sync) {
        self.px.par_chunks_mut(1 << 13).for_each(|c| c.iter_mut().for_each(|p| *p = f(*p)));
    }

    /// Straight-alpha 8-bit input.
    pub fn from_rgba8(width: usize, height: usize, data: &[u8]) -> Self {
        let mut f = Self::raw(width, height);
        let w = f.width;
        f.rows_mut().for_each(|(y, row)| {
            for (p, s) in row.iter_mut().zip(data[y * w * 4..].as_chunks::<4>().0) {
                let a = s[3] as f32 / 255.0;
                let k = a / 255.0;
                *p = [s[0] as f32 * k, s[1] as f32 * k, s[2] as f32 * k, a];
            }
        });
        f
    }

    /// Straight-alpha 8-bit output.
    pub fn to_rgba8(&self) -> Vec<u8> {
        self.to_8(false, false)
    }

    /// Premultiplied BGRA, the order GPUI wants.
    pub fn to_bgra8_premultiplied(&self) -> Vec<u8> {
        self.to_8(true, true)
    }

    fn to_8(&self, bgr: bool, premultiplied: bool) -> Vec<u8> {
        let mut out = vec![0u8; self.width * self.height * 4];
        out.par_chunks_mut(self.width * 4).enumerate().for_each(|(y, row)| {
            for (o, p) in row.as_chunks_mut::<4>().0.iter_mut().zip(self.row(y)) {
                let a = p[3].clamp(0.0, 1.0);
                let k = if premultiplied || a <= 0.0 { 255.0 } else { 255.0 / a };
                let q = |v: f32| (v * k + 0.5).clamp(0.0, 255.0) as u8;
                let (r, g, b) = (q(p[0]), q(p[1]), q(p[2]));
                *o = if bgr { [b, g, r, (a * 255.0 + 0.5) as u8] } else { [r, g, b, (a * 255.0 + 0.5) as u8] };
            }
        });
        out
    }

    /// Resizes with an area filter when shrinking and Catmull-Rom when growing.
    pub fn resized(&self, width: usize, height: usize) -> Frame {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == self.size() {
            return self.clone();
        }
        let wx = weights(self.width, width);
        let wy = weights(self.height, height);
        let mut mid = Frame::raw(width, self.height);
        mid.rows_mut().for_each(|(y, row)| {
            let src = self.row(y);
            for (o, (start, w)) in row.iter_mut().zip(&wx) {
                *o = weigh(w.iter().enumerate().map(|(i, k)| (src[start + i], *k)));
            }
        });
        let mut out = Frame::raw(width, height);
        out.rows_mut().for_each(|(y, row)| {
            let (start, w) = &wy[y];
            row.fill([0.0; 4]);
            for (i, k) in w.iter().enumerate() {
                for (o, s) in row.iter_mut().zip(mid.row(start + i)) {
                    for c in 0..4 {
                        o[c] += s[c] * k;
                    }
                }
            }
            for p in row {
                p[3] = p[3].clamp(0.0, 1.0);
            }
        });
        out
    }

    /// Largest size that fits a box and keeps the shape. Never grows.
    pub fn fit_size(width: usize, height: usize, max: (usize, usize)) -> (usize, usize) {
        let k = (max.0 as f64 / width as f64).min(max.1 as f64 / height as f64).min(1.0);
        (((width as f64 * k).round() as usize).max(1), ((height as f64 * k).round() as usize).max(1))
    }

    /// Draws `top` over this frame, both the same size.
    pub fn over(&mut self, top: &Frame) {
        debug_assert_eq!(self.size(), top.size());
        self.rows_mut().for_each(|(y, row)| {
            for (b, t) in row.iter_mut().zip(top.row(y)) {
                let k = 1.0 - t[3];
                *b = [t[0] + b[0] * k, t[1] + b[1] * k, t[2] + b[2] * k, t[3] + b[3] * k];
            }
        });
    }
}

fn weigh(items: impl Iterator<Item = (Px, f32)>) -> Px {
    let mut o = [0.0f32; 4];
    for (p, k) in items {
        for c in 0..4 {
            o[c] += p[c] * k;
        }
    }
    o[3] = o[3].clamp(0.0, 1.0);
    o
}

fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = from as f32 / to as f32;
    (0..to)
        .map(|i| {
            let c = (i as f32 + 0.5) * ratio;
            let (radius, shrink) = if ratio > 1.0 { (ratio * 0.5 + 0.5, true) } else { (2.0, false) };
            let a = ((c - radius).floor().max(0.0) as usize).min(from - 1);
            let b = ((c + radius).ceil() as usize).clamp(a + 1, from);
            let mut w: Vec<f32> = (a..b)
                .map(|x| {
                    if shrink {
                        let (l, r) = (x as f32, x as f32 + 1.0);
                        (r.min(c + ratio * 0.5) - l.max(c - ratio * 0.5)).max(0.0)
                    } else {
                        cubic((x as f32 + 0.5 - c).abs())
                    }
                })
                .collect();
            let sum: f32 = w.iter().sum();
            if sum.abs() > 1e-6 {
                w.iter_mut().for_each(|v| *v /= sum);
            } else {
                w.fill(1.0 / (b - a) as f32);
            }
            (a, w)
        })
        .collect()
}

fn cubic(x: f32) -> f32 {
    if x < 1.0 {
        1.5 * x * x * x - 2.5 * x * x + 1.0
    } else if x < 2.0 {
        -0.5 * x * x * x + 2.5 * x * x - 4.0 * x + 2.0
    } else {
        0.0
    }
}

#[inline]
fn lerp2(a: Px, b: Px, c: Px, d: Px, fx: f32, fy: f32) -> Px {
    let mut o = [0.0; 4];
    for i in 0..4 {
        let t = a[i] + (b[i] - a[i]) * fx;
        let u = c[i] + (d[i] - c[i]) * fx;
        o[i] = t + (u - t) * fy;
    }
    o
}

/// Straight colour from a premultiplied pixel.
#[inline]
pub fn straight(p: Px) -> [f32; 3] {
    if p[3] <= 1e-6 { [0.0; 3] } else { [p[0] / p[3], p[1] / p[3], p[2] / p[3]] }
}

#[inline]
pub fn premultiply(c: [f32; 3], a: f32) -> Px {
    [c[0] * a, c[1] * a, c[2] * a, a]
}

/// Rec.709 brightness.
#[inline]
pub fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_bit_round_trip() {
        let data: Vec<u8> = (0..64u32).flat_map(|i| [i as u8 * 4, 255 - i as u8, i as u8, 255]).collect();
        let f = Frame::from_rgba8(8, 8, &data);
        assert_eq!(f.to_rgba8(), data);
        let half = Frame::from_rgba8(1, 1, &[200, 100, 50, 128]);
        assert_eq!(half.to_rgba8(), [200, 100, 50, 128]);
        assert_eq!(half.to_bgra8_premultiplied(), [25, 50, 100, 128]);
    }

    #[test]
    fn resize_keeps_flat_colour_and_mean() {
        let f = Frame::filled(100, 60, [0.25, 0.5, 0.75, 1.0]);
        for (w, h) in [(33, 17), (250, 200), (1, 1)] {
            assert!(f.resized(w, h).pixels().iter().all(|p| (p[1] - 0.5).abs() < 1e-4 && (p[3] - 1.0).abs() < 1e-4));
        }
        let ramp = Frame::from_fn(64, 4, |x, _| [x as f32 / 63.0, 0.0, 0.0, 1.0]);
        let m = ramp.resized(1, 1).at(0, 0)[0];
        assert!((m - 0.5).abs() < 1e-3);
    }

    #[test]
    fn sampling_centres() {
        let f = Frame::from_fn(4, 1, |x, _| [x as f32, 0.0, 0.0, 1.0]);
        assert_eq!(f.sample(1.5, 0.5)[0], 1.0);
        assert_eq!(f.sample(2.0, 0.5)[0], 1.5);
        assert_eq!(f.sample_inside(-3.0, 0.5), [0.0; 4]);
    }
}
