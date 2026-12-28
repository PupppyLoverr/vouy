//! Working frames to the pixel layouts encoders take.

use crate::curves;
use crate::ffi::Pic;
use rayon::prelude::*;
use std::cell::RefCell;
use vv_core::ColorMode;
use vv_frame::Frame;

/// How pixels are arranged in the encoder's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Planar YUV, with a transparency plane when the format has one.
    Yuv,
    /// Planar GBR.
    Gbr,
    /// One plane. `order` gives the channel (0 red to 3 transparency, 4 unused) at each place.
    Packed { order: [u8; 4], channels: usize, big_endian: bool },
}

impl Target {
    pub fn of(pix_fmt: &str) -> Target {
        let packed = |order, channels| Target::Packed { order, channels, big_endian: pix_fmt.ends_with("be") };
        match pix_fmt {
            "rgb24" | "rgb48be" | "rgb48le" => packed([0, 1, 2, 4], 3),
            "rgba" | "rgba64be" | "rgba64le" => packed([0, 1, 2, 3], 4),
            "bgr0" => packed([2, 1, 0, 4], 4),
            "bgra" => packed([2, 1, 0, 3], 4),
            f if f.starts_with("gbr") => Target::Gbr,
            _ => Target::Yuv,
        }
    }
}

pub struct Packer {
    pub target: Target,
    pub mode: ColorMode,
    pub alpha: bool,
    pub matrix: i32,
    pub full: bool,
    /// Spreads rounding errors in 8-bit film, so that skies do not band.
    pub dither: bool,
    /// Measure brightness for HDR10 players.
    pub light: bool,
    /// Colours outside the film's range keep their hue and lose strength. Without it each channel is cut by itself.
    pub limit: bool,
}

#[derive(Default)]
struct Rows {
    c: [Vec<f32>; 4],
    u: Vec<f32>,
    v: Vec<f32>,
}

thread_local!(static ROWS: RefCell<Rows> = RefCell::default());

const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Threshold for a pixel, below half a step either way so that exact values stay exact.
#[inline(always)]
pub fn bayer(x: usize, y: usize) -> f32 {
    (BAYER[y & 7][x & 7] as f32 - 31.5) / 64.0 * 0.96
}

/// Raw plane pointers for writing rows from several threads. Each row is written by one thread only.
#[derive(Clone, Copy)]
struct Planes {
    data: [*mut u8; 4],
    stride: [isize; 4],
}

unsafe impl Send for Planes {}
unsafe impl Sync for Planes {}

impl Planes {
    #[inline(always)]
    unsafe fn row<T>(&self, plane: usize, y: usize, n: usize) -> &'static mut [T] {
        unsafe { std::slice::from_raw_parts_mut(self.data[plane].offset(self.stride[plane] * y as isize).cast::<T>(), n) }
    }
}

/// Brightest pixel and average of the brightest channel, in nits.
#[derive(Clone, Copy, Default, Debug)]
pub struct Light {
    pub peak: f32,
    pub average: f32,
}

#[inline(always)]
unsafe fn store(p: &Planes, plane: usize, y: usize, s: &[f32], scale: f32, offset: f32, bytes: i32, dither: bool) {
    let mut d = [0.5f32; 8];
    if dither {
        for (x, d) in d.iter_mut().enumerate() {
            *d += bayer(x, y);
        }
    }
    // Inputs are clamped by the callers, so the conversion stays inside the type.
    unsafe {
        if bytes == 1 {
            let o = p.row::<u8>(plane, y, s.len());
            for (o, s) in o.chunks_mut(8).zip(s.chunks(8)) {
                for x in 0..s.len() {
                    o[x] = (s[x] * scale + offset + d[x]).to_int_unchecked::<i32>() as u8;
                }
            }
        } else {
            let o = p.row::<u16>(plane, y, s.len());
            for (o, s) in o.chunks_mut(8).zip(s.chunks(8)) {
                for x in 0..s.len() {
                    o[x] = (s[x] * scale + offset + d[x]).to_int_unchecked::<i32>() as u16;
                }
            }
        }
    }
}

/// A colour of Rec. 709 brought into 0 to 1 without a change of hue. One that is too strong keeps its brightest channel, so a
/// deep blue light does not go black. What is too bright gives way half in brightness and the rest in strength: strength alone
/// would turn a bright orange into white, brightness alone would make it dull.
#[inline(always)]
fn held(c: [f32; 3]) -> [f32; 3] {
    let (top, low) = (c[0].max(c[1]).max(c[2]).max(0.0), c[0].min(c[1]).min(c[2]));
    let near = if low < 0.0 { top / (top - low) } else { 1.0 };
    let less = if top > 1.0 { 1.0 / top.sqrt() } else { 1.0 };
    let c = c.map(|v| (top - (top - v) * near) * less);
    let was = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (l, over) = (was.min(1.0), top * less - was);
    let k = if over > 1.0 - l { (1.0 - l) / over } else { 1.0 };
    c.map(|v| l + (v - was) * k)
}

impl Packer {
    /// Straight colour of one row in file values, 0 to 1. Pixels past the edge repeat the last one.
    #[inline(always)]
    fn colours(&self, f: &Frame, y: usize, c: &mut [Vec<f32>; 4], w: usize) -> (f32, f64) {
        let row = f.row(y.min(f.height() - 1));
        c.iter_mut().for_each(|c| c.resize(w, 0.0));
        let [r, g, b, a] = c;
        let (r, g, b, a) = (&mut r[..w], &mut g[..w], &mut b[..w], &mut a[..w]);
        let n = row.len().min(w);
        if self.alpha {
            for x in 0..n {
                let p = row[x];
                let k = if p[3] > 1e-6 { 1.0 / p[3] } else { 0.0 };
                (r[x], g[x], b[x], a[x]) = (p[0] * k, p[1] * k, p[2] * k, p[3].max(0.0).min(1.0));
            }
        } else {
            for x in 0..n {
                let p = row[x];
                (r[x], g[x], b[x], a[x]) = (p[0], p[1], p[2], 1.0);
            }
        }
        let (mut peak, mut sum) = (0.0f32, 0.0f64);
        if self.mode != ColorMode::Rec709 {
            for x in 0..n {
                let c = [r[x], g[x], b[x]];
                if self.light {
                    let m = curves::nits(c[0].max(c[1]).max(c[2])).min(10000.0);
                    peak = peak.max(m);
                    sum += m as f64;
                }
                [r[x], g[x], b[x]] = curves::from_working(c, self.mode);
            }
        } else if self.limit {
            for x in 0..n {
                [r[x], g[x], b[x]] = held([r[x], g[x], b[x]]);
            }
        }
        for c in [&mut *r, &mut *g, &mut *b] {
            for v in c[..n].iter_mut() {
                // Not a number becomes 0 here.
                *v = v.max(0.0).min(1.0);
            }
            let last = c[n - 1];
            c[n..].fill(last);
        }
        let last = a[n - 1];
        a[n..].fill(last);
        (peak, sum)
    }

    pub fn pack(&self, f: &Frame, to: &Pic) -> Light {
        let planes = Planes { data: to.data.map(|p| p as *mut u8), stride: to.stride.map(|s| s as isize) };
        let (w, h) = (to.w as usize, to.h as usize);
        let lines = if self.target == Target::Yuv { 1usize << to.log2_ch } else { 1 };
        let (peak, sum) = (0..h.div_ceil(lines))
            .into_par_iter()
            .with_min_len(4)
            .map(|block| ROWS.with_borrow_mut(|r| unsafe { self.block(f, to, &planes, block, lines, w, h, r) }))
            .reduce(|| (0.0, 0.0), |a, b| (a.0.max(b.0), a.1 + b.1));
        Light { peak, average: (sum / (w * h) as f64) as f32 }
    }

    /// # Safety
    /// `p` must point at a writable picture of the size and layout in `to`.
    #[allow(clippy::too_many_arguments)]
    unsafe fn block(&self, f: &Frame, to: &Pic, p: &Planes, block: usize, lines: usize, w: usize, h: usize, r: &mut Rows) -> (f32, f64) {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") {
            return unsafe { self.block_wide(f, to, p, block, lines, w, h, r) };
        }
        unsafe { self.block_body(f, to, p, block, lines, w, h, r) }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    #[allow(clippy::too_many_arguments)]
    unsafe fn block_wide(&self, f: &Frame, to: &Pic, p: &Planes, block: usize, lines: usize, w: usize, h: usize, r: &mut Rows) -> (f32, f64) {
        unsafe { self.block_body(f, to, p, block, lines, w, h, r) }
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    unsafe fn block_body(&self, f: &Frame, to: &Pic, p: &Planes, block: usize, lines: usize, w: usize, h: usize, r: &mut Rows) -> (f32, f64) {
        let top = ((1u32 << to.depth) - 1) as f32;
        let mut light = (0.0f32, 0.0f64);
        let Rows { c, u, v } = r;
        match self.target {
            Target::Yuv => {
                let (kr, kb) = curves::luma_shares(self.matrix);
                let kg = 1.0 - kr - kb;
                let unit = (1u32 << (to.depth - 8)) as f32;
                let (ys, yo) = if self.full { (top, 0.0) } else { (219.0 * unit, 16.0 * unit) };
                let (cs, co) = if self.full { (top, 128.0 * unit) } else { (224.0 * unit, 128.0 * unit) };
                let cw = w.div_ceil(1 << to.log2_cw);
                u.clear();
                u.resize(cw, 0.0);
                v.clear();
                v.resize(cw, 0.0);
                let first = block * lines;
                for y in first..(first + lines).min(h) {
                    let l = self.colours(f, y, c, w);
                    light = (light.0.max(l.0), light.1 + l.1);
                    let [r, g, b, a] = &mut *c;
                    let (r, g, b, a) = (&mut r[..w], &mut g[..w], &mut b[..w], &a[..w]);
                    let (ku, kv) = (0.5 / (1.0 - kb), 0.5 / (1.0 - kr));
                    for x in 0..w {
                        let l = kr * r[x] + kg * g[x] + kb * b[x];
                        (g[x], b[x], r[x]) = (l, (b[x] - l) * ku, (r[x] - l) * kv);
                    }
                    unsafe { store(p, 0, y, g, ys, yo, to.bytes, self.dither) };
                    if to.alpha != 0 {
                        unsafe { store(p, 3, y, a, top, 0.0, to.bytes, false) };
                    }
                    gather(b, u, to.log2_cw == 1, self.full);
                    gather(r, v, to.log2_cw == 1, self.full);
                }
                let used = lines.min(h - first) as f32;
                let (lo, hi) = (0.5 - co, top - co - 0.5);
                for c in [&mut *u, &mut *v] {
                    c.iter_mut().for_each(|c| *c = (*c / used * cs).max(lo).min(hi));
                }
                unsafe {
                    store(p, 1, block, u, 1.0, co, to.bytes, self.dither);
                    store(p, 2, block, v, 1.0, co, to.bytes, self.dither);
                }
            }
            Target::Gbr => {
                light = self.colours(f, block, c, w);
                for (plane, from) in [(0, 1), (1, 2), (2, 0)] {
                    unsafe { store(p, plane, block, &c[from], top, 0.0, to.bytes, self.dither) };
                }
                if to.alpha != 0 {
                    unsafe { store(p, 3, block, &c[3], top, 0.0, to.bytes, false) };
                }
            }
            Target::Packed { order, channels, big_endian } => {
                light = self.colours(f, block, c, w);
                let top = if to.bytes == 1 { 255.0 } else { 65535.0 };
                for (i, from) in order[..channels].iter().enumerate() {
                    let s = (*from < 4).then(|| &c[*from as usize]);
                    let at = |x: usize| s.map_or(top, |s| s[x] * top + 0.5);
                    unsafe {
                        if to.bytes == 1 {
                            let o = p.row::<u8>(0, block, w * channels);
                            (0..w).for_each(|x| o[x * channels + i] = at(x) as u8);
                        } else {
                            let o = p.row::<u16>(0, block, w * channels);
                            (0..w).for_each(|x| {
                                let v = at(x) as u16;
                                o[x * channels + i] = if big_endian { v.to_be() } else { v.to_le() };
                            });
                        }
                    }
                }
            }
        }
        light
    }
}

/// Adds a row of chroma to `out`. Half width samples sit on the left pixel of each pair, as video
/// expects, or between the two, as JPEG expects.
#[inline(always)]
fn gather(s: &[f32], out: &mut [f32], half: bool, centre: bool) {
    if !half {
        out.iter_mut().zip(s).for_each(|(o, s)| *o += s);
        return;
    }
    let w = s.len();
    if centre {
        for (o, s) in out.iter_mut().zip(s.chunks(2)) {
            *o += (s[0] + s[s.len() - 1]) * 0.5;
        }
        return;
    }
    out[0] += s[0] * 0.75 + s[1.min(w - 1)] * 0.25;
    let n = (w - 1) / 2;
    for i in 1..=n.min(out.len() - 1) {
        if 2 * i + 1 < w {
            out[i] += s[2 * i - 1] * 0.25 + s[2 * i] * 0.5 + s[2 * i + 1] * 0.25;
        } else {
            out[i] += s[2 * i - 1] * 0.25 + s[2 * i] * 0.75;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_never_move_exact_values() {
        for y in 0..8 {
            for x in 0..8 {
                assert_eq!((235.0f32 + 0.5 + bayer(x, y)) as u8, 235);
            }
        }
    }

    #[test]
    fn layouts_by_name() {
        assert_eq!(Target::of("yuv420p10le"), Target::Yuv);
        assert_eq!(Target::of("gbrap10le"), Target::Gbr);
        assert_eq!(Target::of("rgb48be"), Target::Packed { order: [0, 1, 2, 4], channels: 3, big_endian: true });
    }

    #[test]
    fn a_colour_out_of_range_is_held_without_a_change_of_hue() {
        let grey = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        for c in [[1.8, 0.9, 0.1], [0.2, 0.3, 1.4], [0.5, -0.2, 0.4], [1.2, -0.3, 0.6], [0.3, 0.6, 0.9], [2.0, 1.9, 1.7], [-0.2, -0.1, 0.0]] {
            let h = held(c);
            assert!(h.iter().all(|v| (-1e-5..=1.00001).contains(v)), "{c:?} {h:?}");
            // The channels lie on one line with the grey, in the same order and proportion.
            let (a, b) = ([c[0] - grey(c), c[1] - grey(c)], [h[0] - grey(h), h[1] - grey(h)]);
            assert!((a[0] * b[1] - a[1] * b[0]).abs() < 1e-4, "{c:?} {h:?}");
        }
        let orange = held([1.8, 0.7, 0.1]);
        assert!(orange[0] - orange[2] > 0.5, "a strong colour is still one: {orange:?}");
        let blue = held([0.05, -0.15, 0.9]);
        assert!((blue[2] - 0.9).abs() < 1e-5 && blue[0] > blue[1], "a deep blue light stays bright: {blue:?}");
        assert_eq!(held([-0.2, -0.1, 0.0]), [0.0; 3], "what is darker than black is black");
        assert!((0..3).all(|i| (held([0.3, 0.6, 0.9])[i] - [0.3, 0.6, 0.9][i]).abs() < 1e-6), "what is in range is not touched");
    }

    #[test]
    fn chroma_gathering_keeps_flat_values() {
        for w in [1usize, 2, 5, 8] {
            for centre in [false, true] {
                let mut out = vec![0.0; w.div_ceil(2)];
                gather(&vec![0.3; w], &mut out, true, centre);
                assert!(out.iter().all(|v| (v - 0.3).abs() < 1e-6), "{w} {out:?}");
            }
        }
    }
}
