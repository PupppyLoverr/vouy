//! Decoded pictures to working frames. FFmpeg resizes in YUV, where it has fast code; the matrix,
//! curves and transparency are done here straight into floats, so nothing is rounded to 8 bits.

use crate::curves::{self, ToWorking};
use crate::ffi::{self, AvFrame, Pic, Sws};
use crate::log;
use rayon::prelude::*;
use std::cell::RefCell;
use std::sync::Arc;
use vv_core::ColorMode;
use vv_frame::{Frame, Px};

/// Owns a decoded FFmpeg frame.
pub struct Picture {
    ptr: *mut AvFrame,
    pub pic: Pic,
}

// The frame is reference counted by FFmpeg and only read here.
unsafe impl Send for Picture {}
unsafe impl Sync for Picture {}

impl Picture {
    /// # Safety
    /// `ptr` must be a valid frame that nothing else frees.
    pub unsafe fn new(ptr: *mut AvFrame, input: *const ffi::In) -> Self {
        let mut pic = std::mem::MaybeUninit::<Pic>::zeroed();
        unsafe {
            ffi::vv_frame_pic(input, ptr, pic.as_mut_ptr());
            Picture { ptr, pic: pic.assume_init() }
        }
    }

    pub fn ptr(&self) -> *const AvFrame {
        self.ptr
    }

    /// Size after rotation and with square pixels.
    pub fn upright(&self) -> (usize, usize) {
        let (w, h) = self.square();
        if self.pic.transpose != 0 { (h, w) } else { (w, h) }
    }

    fn square(&self) -> (usize, usize) {
        let p = &self.pic;
        let (w, h) = (p.w.max(1) as usize, p.h.max(1) as usize);
        if p.sar_num > 0 && p.sar_den > 0 && p.sar_num != p.sar_den {
            let k = (p.sar_num as f64 / p.sar_den as f64).clamp(0.05, 20.0);
            return (((w as f64 * k).round() as usize).max(1), h);
        }
        (w, h)
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe { ffi::vv_frame_free(self.ptr) }
    }
}

#[derive(Default)]
struct Rows {
    y: Vec<f32>,
    u: Vec<f32>,
    v: Vec<f32>,
    u2: Vec<f32>,
    v2: Vec<f32>,
    a: Vec<f32>,
    wide: Vec<Px>,
}

thread_local!(static ROWS: RefCell<Rows> = RefCell::default());

/// Turns pictures of one stream into frames, keeping the scaler between calls.
pub struct Converter {
    sws: *mut Sws,
    threads: i32,
}

unsafe impl Send for Converter {}

impl Drop for Converter {
    fn drop(&mut self) {
        unsafe { ffi::vv_scale_free(&mut self.sws) }
    }
}

const YUV10: i32 = 0;
const YUV16: i32 = 1;
const RGBA8: i32 = 2;
const RGBA16: i32 = 3;
const YUVA16: i32 = 4;
const FLOAT: i32 = 5;

impl Converter {
    pub fn new(threads: i32) -> Self {
        Converter { sws: std::ptr::null_mut(), threads }
    }

    pub fn scale(&mut self, p: &Picture, w: usize, h: usize, kind: i32) -> Result<Picture, String> {
        let mut out = std::ptr::null_mut();
        let r = unsafe { ffi::vv_scale(&mut self.sws, p.ptr, w as i32, h as i32, kind, self.threads, &mut out) };
        if r < 0 || out.is_null() {
            return Err(log::reason(r));
        }
        Ok(unsafe { Picture::new(out, std::ptr::null()) })
    }

    /// Upright working frame no larger than `max`.
    pub fn frame(&mut self, p: &Picture, max: Option<(usize, usize)>, mode: ColorMode) -> Result<Frame, String> {
        let (uw, uh) = p.upright();
        let (tw, th) = max.map_or((uw, uh), |m| Frame::fit_size(uw, uh, (m.0.max(1), m.1.max(1))));
        let turned = p.pic.transpose != 0;
        let (w, h) = if turned { (th, tw) } else { (tw, th) };
        let flat = self.flat(p, w, h, mode)?;
        Ok(orient(flat, turned, p.pic.flip_x != 0, p.pic.flip_y != 0))
    }

    fn flat(&mut self, p: &Picture, w: usize, h: usize, mode: ColorMode) -> Result<Frame, String> {
        let q = &p.pic;
        let own = (q.w.max(1) as usize, q.h.max(1) as usize);
        let mut primaries = q.primaries;
        if q.icc_size > 0 && q.primaries == 2 && !q.icc.is_null() {
            let icc = unsafe { std::slice::from_raw_parts(q.icc, q.icc_size as usize) };
            primaries = curves::icc_primaries(icc).unwrap_or(primaries);
        }
        let look = ToWorking::choose(q.transfer, primaries, q.flt != 0, mode);
        if q.flt != 0 {
            return match self.scale(p, own.0, own.1, FLOAT) {
                Ok(s) => Ok(reduce(&Floats { p: &s, look }, own, (w, h))),
                Err(_) => {
                    let s = self.scale(p, own.0, own.1, RGBA16)?;
                    Ok(reduce(&Packed::<u16>::new(&s, look, true), own, (w, h)))
                }
            };
        }
        let grey = q.layout == 2;
        if q.rgb != 0 {
            if q.layout == 3 && (own == (w, h) || q.alpha != 0) {
                return Ok(reduce(&Planar::new(p, look, 0, true), own, (w, h)));
            }
            let deep = q.depth > 8;
            // Transparent pictures are blended while shrinking, so they cannot go through the scaler.
            let size = if q.alpha != 0 { own } else { (w, h) };
            let s = self.scale(p, size.0, size.1, if deep { RGBA16 } else { RGBA8 })?;
            let alpha = q.alpha != 0;
            return Ok(if deep {
                reduce(&Packed::<u16>::new(&s, look, alpha), size, (w, h))
            } else {
                reduce(&Packed::<u8>::new(&s, look, alpha), size, (w, h))
            });
        }
        let matrix = curves::guess_matrix(q.matrix, primaries, q.transfer, q.w, q.h);
        let direct = matches!(q.layout, 0..=2) && q.log2_cw <= 1 && q.log2_ch <= 1;
        if direct && (own == (w, h) || q.alpha != 0) {
            return Ok(reduce(&Planar::new(p, look, matrix, false), own, (w, h)));
        }
        if q.alpha != 0 {
            let s = self.scale(p, own.0, own.1, YUVA16)?;
            return Ok(reduce(&Planar::scaled(&s, q, look, matrix), own, (w, h)));
        }
        let s = self.scale(p, w, h, if q.depth > 8 && !grey { YUV16 } else { YUV10 })?;
        Ok(reduce(&Planar::scaled(&s, q, look, matrix), (w, h), (w, h)))
    }
}

/// Writes one row of premultiplied working pixels at the picture's own size.
trait RowSource: Sync {
    fn row(&self, y: usize, rows: &mut Rows, out: &mut [Px]);
}

/// Builds the frame, averaging whole blocks first when it has to shrink a lot, so that a huge
/// picture never exists in floats at full size.
fn reduce(src: &impl RowSource, own: (usize, usize), want: (usize, usize)) -> Frame {
    let k = (own.0 / want.0).min(own.1 / want.1).max(1);
    if k == 1 {
        let mut f = Frame::raw(own.0, own.1);
        f.rows_mut().with_min_len(8).for_each(|(y, out)| ROWS.with_borrow_mut(|r| src.row(y, r, out)));
        return if own == want { f } else { f.resized(want.0, want.1) };
    }
    let (bw, bh) = (own.0.div_ceil(k), own.1.div_ceil(k));
    let mut f = Frame::raw(bw, bh);
    f.rows_mut().for_each(|(by, out)| {
        ROWS.with_borrow_mut(|r| {
            let mut wide = std::mem::take(&mut r.wide);
            wide.resize(own.0, [0.0; 4]);
            out.fill([0.0; 4]);
            let lines = by * k..((by + 1) * k).min(own.1);
            for y in lines.clone() {
                src.row(y, r, &mut wide);
                for (o, block) in out.iter_mut().zip(wide.chunks(k)) {
                    let n = 1.0 / (block.len() * lines.len()) as f32;
                    for p in block {
                        for c in 0..4 {
                            o[c] += p[c] * n;
                        }
                    }
                }
            }
            r.wide = wide;
        })
    });
    if (bw, bh) == want { f } else { f.resized(want.0, want.1) }
}

/// Turns and mirrors a frame.
pub fn orient(f: Frame, transpose: bool, flip_x: bool, flip_y: bool) -> Frame {
    if !transpose && !flip_x && !flip_y {
        return f;
    }
    let (w, h) = f.size();
    if !transpose {
        let mut o = Frame::raw(w, h);
        o.rows_mut().for_each(|(y, row)| {
            let s = f.row(if flip_y { h - 1 - y } else { y });
            if flip_x { row.iter_mut().zip(s.iter().rev()).for_each(|(a, b)| *a = *b) } else { row.copy_from_slice(s) }
        });
        return o;
    }
    const B: usize = 16;
    let mut o = Frame::raw(h, w);
    o.pixels_mut().par_chunks_mut(h * B).enumerate().for_each(|(band, rows)| {
        for x0 in (0..h).step_by(B) {
            for (i, row) in rows.chunks_mut(h).enumerate() {
                let sx = if flip_y { w - 1 - (band * B + i) } else { band * B + i };
                for (dx, p) in row[x0..(x0 + B).min(h)].iter_mut().enumerate() {
                    let x = x0 + dx;
                    *p = f.at(sx, if flip_x { h - 1 - x } else { x });
                }
            }
        }
    });
    o
}

/// Reads one plane row into floats: (value - offset) * scale.
#[inline(always)]
unsafe fn load(p: &Pic, plane: usize, y: usize, step: usize, first: usize, offset: f32, scale: f32, out: &mut [f32]) {
    unsafe {
        let base = p.data[plane].offset(p.stride[plane] as isize * y as isize);
        if p.bytes == 1 {
            let s = std::slice::from_raw_parts(base.add(first), (out.len() - 1) * step + 1);
            if step == 1 {
                for (o, v) in out.iter_mut().zip(s) {
                    *o = (*v as f32 - offset) * scale;
                }
            } else {
                for (i, o) in out.iter_mut().enumerate() {
                    *o = (*s.get_unchecked(i * step) as f32 - offset) * scale;
                }
            }
        } else {
            let s = std::slice::from_raw_parts(base.cast::<u16>().add(first), (out.len() - 1) * step + 1);
            let shift = p.shift as u32 & 15;
            if step == 1 && shift == 0 {
                for (o, v) in out.iter_mut().zip(s) {
                    *o = (*v as f32 - offset) * scale;
                }
            } else {
                for (i, o) in out.iter_mut().enumerate() {
                    *o = ((*s.get_unchecked(i * step) >> shift) as f32 - offset) * scale;
                }
            }
        }
    }
}

/// YUV or RGB in separate planes, 8 to 16 bits.
struct Planar<'a> {
    p: &'a Pic,
    look: Arc<ToWorking>,
    rgb: bool,
    /// Offset and scale for brightness, chroma and transparency.
    y: (f32, f32),
    c: (f32, f32),
    a: f32,
    /// Red from Cr, green from Cb and Cr, blue from Cb.
    k: [f32; 4],
}

impl<'a> Planar<'a> {
    fn new(p: &'a Picture, look: Arc<ToWorking>, matrix: i32, rgb: bool) -> Self {
        Self::scaled(p, &p.pic, look, matrix).with_rgb(rgb)
    }

    fn with_rgb(mut self, rgb: bool) -> Self {
        self.rgb = rgb;
        self
    }

    /// `from` is the picture before scaling. The scaler shifts values up, so full range white keeps the source's top value.
    fn scaled(p: &'a Picture, from: &Pic, look: Arc<ToWorking>, matrix: i32) -> Self {
        let up = (1u32 << (p.pic.depth - from.depth).max(0)) as f32;
        let unit = (1u32 << (from.depth - 8).max(0)) as f32 * up;
        let top = ((1u32 << from.depth) - 1) as f32 * up;
        let (y, c) = if from.full != 0 {
            ((0.0, 1.0 / top), ((1u32 << (from.depth - 1)) as f32 * up, 1.0 / top))
        } else {
            ((16.0 * unit, 1.0 / (219.0 * unit)), (128.0 * unit, 1.0 / (224.0 * unit)))
        };
        let (kr, kb) = curves::luma_shares(matrix);
        let kg = 1.0 - kr - kb;
        let k = [2.0 * (1.0 - kr), -2.0 * kb * (1.0 - kb) / kg, -2.0 * kr * (1.0 - kr) / kg, 2.0 * (1.0 - kb)];
        Planar { p: &p.pic, look, rgb: false, y, c, a: 1.0 / top, k }
    }

    #[inline(always)]
    fn body(&self, y: usize, r: &mut Rows, out: &mut [Px]) {
        let (p, w) = (self.p, out.len());
        for v in [&mut r.y, &mut r.u, &mut r.v, &mut r.u2, &mut r.v2, &mut r.a] {
            v.resize(w + 4, 0.0);
        }
        let (ys, us, vs) = (&mut r.y[..w], &mut r.u[..w], &mut r.v[..w]);
        // Every plane pointer comes from a live frame of at least this size.
        unsafe {
            if self.rgb {
                load(p, 2, y, 1, 0, self.y.0, self.y.1, ys);
                load(p, 0, y, 1, 0, self.y.0, self.y.1, us);
                load(p, 1, y, 1, 0, self.y.0, self.y.1, vs);
                for x in 0..w {
                    out[x] = [ys[x].clamp(0.0, 1.0), us[x].clamp(0.0, 1.0), vs[x].clamp(0.0, 1.0), 1.0];
                }
            } else {
                load(p, 0, y, 1, 0, self.y.0, self.y.1, ys);
                if p.layout == 2 {
                    for x in 0..w {
                        let v = ys[x].max(0.0).min(1.0);
                        out[x] = [v, v, v, 1.0];
                    }
                } else {
                    self.chroma(y, w, us, vs, &mut r.u2, &mut r.v2);
                    let [rv, gu, gv, bu] = self.k;
                    for x in 0..w {
                        let (l, u, v) = (ys[x], us[x], vs[x]);
                        out[x] = [(l + rv * v).max(0.0).min(1.0), (l + gu * u + gv * v).max(0.0).min(1.0), (l + bu * u).max(0.0).min(1.0), 1.0];
                    }
                }
            }
        }
        if !self.look.is_same() {
            for o in out.iter_mut() {
                let c = self.look.at([o[0], o[1], o[2]]);
                *o = [c[0], c[1], c[2], 1.0];
            }
        }
        if p.alpha != 0 && matches!(p.layout, 0 | 3) {
            let a = &mut r.a[..w];
            unsafe { load(p, 3, y, 1, 0, 0.0, self.a, a) };
            for x in 0..w {
                let k = a[x].min(1.0);
                let o = out[x];
                out[x] = [o[0] * k, o[1] * k, o[2] * k, k];
            }
        }
    }

    /// Chroma for one row at full width. Samples sit where the file says: level with the left
    /// pixel (video) or between two pixels (JPEG).
    #[inline(always)]
    unsafe fn chroma(&self, y: usize, w: usize, us: &mut [f32], vs: &mut [f32], u2: &mut [f32], v2: &mut [f32]) {
        let p = self.p;
        let (cw, ch) = (w.div_ceil(1 << p.log2_cw), (p.h as usize).div_ceil(1 << p.log2_ch));
        let (step, pu, pv, fu, fv) = if p.layout == 1 { (2, 1, 1, 0, 1) } else { (1, 1, 2, 0, 0) };
        // 1 left, 2 centre, 3 top left, 4 top, 5 bottom left, 6 bottom. Unknown means left, or centre for JPEG.
        let site = if p.siting == 0 && p.full != 0 && p.log2_ch == 1 { 2 } else { p.siting };
        unsafe {
            let near = y >> p.log2_ch;
            let (o, s) = self.c;
            // Without horizontal subsampling the rows can be read straight into place.
            let wide = p.log2_cw == 0;
            let (tu, tv): (&mut [f32], &mut [f32]) = if wide { (&mut *us, &mut *vs) } else { (&mut u2[..cw], &mut v2[..cw]) };
            load(p, pu, near, step, fu, o, s, tu);
            load(p, pv, near, step, fv, o, s, tv);
            if p.log2_ch == 1 {
                let odd = y & 1 == 1;
                let (other, k) = match (site, odd) {
                    (3 | 4, false) | (5 | 6, true) => (near, 0.0),
                    (3 | 4, true) => (near + 1, 0.5),
                    (5 | 6, false) => (near.wrapping_sub(1), 0.5),
                    (_, true) => (near + 1, 0.25),
                    (_, false) => (near.wrapping_sub(1), 0.25),
                };
                if k > 0.0 && other < ch {
                    blend(p, pu, other, step, fu, o, s, k, tu);
                    blend(p, pv, other, step, fv, o, s, k, tv);
                }
            }
            if !wide {
                let centre = matches!(site, 2 | 4 | 6);
                widen(&u2[..cw], us, centre);
                widen(&v2[..cw], vs, centre);
            }
        }
    }
}

/// Mixes part of another chroma row into `out`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
unsafe fn blend(p: &Pic, plane: usize, y: usize, step: usize, first: usize, offset: f32, scale: f32, k: f32, out: &mut [f32]) {
    let j = 1.0 - k;
    let scale = scale * k;
    unsafe {
        let base = p.data[plane].offset(p.stride[plane] as isize * y as isize);
        if p.bytes == 1 {
            let s = base.add(first);
            for (i, o) in out.iter_mut().enumerate() {
                *o = *o * j + (*s.add(i * step) as f32 - offset) * scale;
            }
        } else {
            let s = base.cast::<u16>().add(first);
            let shift = p.shift as u32 & 15;
            for (i, o) in out.iter_mut().enumerate() {
                *o = *o * j + ((*s.add(i * step) >> shift) as f32 - offset) * scale;
            }
        }
    }
}

#[inline(always)]
fn widen(s: &[f32], out: &mut [f32], centre: bool) {
    let (n, w) = (s.len(), out.len());
    let pairs = (n - 1).min(w / 2);
    let (e, o) = if centre { (0.25, 0.25) } else { (0.0, 0.5) };
    if centre {
        out[0] = s[0];
        for i in 0..pairs {
            out[2 * i + 1] = s[i] + (s[i + 1] - s[i]) * o;
            if 2 * i + 2 < w {
                out[2 * i + 2] = s[i + 1] + (s[i] - s[i + 1]) * e;
            }
        }
    } else {
        for i in 0..pairs {
            out[2 * i] = s[i];
            out[2 * i + 1] = (s[i] + s[i + 1]) * o;
        }
    }
    let last = s[n - 1];
    let done = if centre { (2 * pairs + 1).min(w) } else { 2 * pairs };
    out[done..].fill(last);
}

#[cfg(target_arch = "x86_64")]
fn wide_cpu() -> bool {
    std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
}

impl Planar<'_> {
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn body_wide(&self, y: usize, r: &mut Rows, out: &mut [Px]) {
        self.body(y, r, out)
    }
}

impl RowSource for Planar<'_> {
    fn row(&self, y: usize, r: &mut Rows, out: &mut [Px]) {
        #[cfg(target_arch = "x86_64")]
        if wide_cpu() {
            return unsafe { self.body_wide(y, r, out) };
        }
        self.body(y, r, out)
    }
}

/// RGBA with 8 or 16 bits.
struct Packed<'a, T> {
    p: &'a Pic,
    look: Arc<ToWorking>,
    alpha: bool,
    _t: std::marker::PhantomData<T>,
}

unsafe impl<T> Sync for Packed<'_, T> {}

impl<'a, T: Copy + Into<f32>> Packed<'a, T> {
    fn new(p: &'a Picture, look: Arc<ToWorking>, alpha: bool) -> Self {
        Packed { p: &p.pic, look, alpha, _t: std::marker::PhantomData }
    }
}

impl<T: Copy + Into<f32>> RowSource for Packed<'_, T> {
    fn row(&self, y: usize, _: &mut Rows, out: &mut [Px]) {
        let s = unsafe {
            let base = self.p.data[0].offset(self.p.stride[0] as isize * y as isize);
            std::slice::from_raw_parts(base.cast::<[T; 4]>(), out.len())
        };
        let k = if size_of::<T>() == 1 { 1.0 / 255.0 } else { 1.0 / 65535.0 };
        let same = self.look.is_same();
        for (o, p) in out.iter_mut().zip(s) {
            let v = p.map(|v| v.into() * k);
            let a = if self.alpha { v[3] } else { 1.0 };
            let c = if same { [v[0], v[1], v[2]] } else { self.look.at([v[0], v[1], v[2]]) };
            *o = [c[0] * a, c[1] * a, c[2] * a, a];
        }
    }
}

/// Planar float GBRA, as OpenEXR and Radiance files give. Colour is already multiplied by transparency.
struct Floats<'a> {
    p: &'a Picture,
    look: Arc<ToWorking>,
}

impl RowSource for Floats<'_> {
    fn row(&self, y: usize, _: &mut Rows, out: &mut [Px]) {
        let p = &self.p.pic;
        let plane = |i: usize| unsafe { std::slice::from_raw_parts(p.data[i].offset(p.stride[i] as isize * y as isize).cast::<f32>(), out.len()) };
        let (g, b, r, a) = (plane(0), plane(1), plane(2), plane(3));
        for (x, o) in out.iter_mut().enumerate() {
            let alpha = if a[x].is_finite() { a[x].clamp(0.0, 1.0) } else { 1.0 };
            let un = if alpha > 1e-6 { 1.0 / alpha } else { 0.0 };
            let c = self.look.at([r[x], g[x], b[x]].map(|v| if v.is_finite() { v.max(0.0) * un } else { 0.0 }));
            *o = [c[0] * alpha, c[1] * alpha, c[2] * alpha, alpha];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_matches_the_plain_definition() {
        let f = Frame::from_fn(37, 21, |x, y| [x as f32, y as f32, 0.0, 1.0]);
        for (t, fx, fy) in [(true, true, false), (true, false, true), (true, true, true), (true, false, false), (false, true, true), (false, true, false)] {
            let o = orient(f.clone(), t, fx, fy);
            let (w, h) = o.size();
            assert_eq!((w, h), if t { (21, 37) } else { (37, 21) });
            for y in 0..h {
                for x in 0..w {
                    let (a, b) = (if fx { w - 1 - x } else { x }, if fy { h - 1 - y } else { y });
                    let (sx, sy) = if t { (b, a) } else { (a, b) };
                    assert_eq!(o.at(x, y), f.at(sx, sy), "{t} {fx} {fy} {x} {y}");
                }
            }
        }
    }

    #[test]
    fn chroma_widening() {
        let mut out = [0.0; 7];
        widen(&[0.0, 1.0, 2.0, 3.0], &mut out, false);
        assert_eq!(out, [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0]);
        let mut out = [0.0; 8];
        widen(&[0.0, 1.0, 2.0, 3.0], &mut out, true);
        assert_eq!(out, [0.0, 0.25, 0.75, 1.25, 1.75, 2.25, 2.75, 3.0]);
        let mut one = [9.0; 1];
        widen(&[5.0], &mut one, false);
        assert_eq!(one, [5.0]);
    }

    #[test]
    fn block_averages_keep_the_mean() {
        struct Ramp;
        impl RowSource for Ramp {
            fn row(&self, y: usize, _: &mut Rows, out: &mut [Px]) {
                out.iter_mut().enumerate().for_each(|(x, p)| *p = [x as f32, y as f32, 0.0, 1.0]);
            }
        }
        let f = reduce(&Ramp, (64, 48), (16, 12));
        assert_eq!(f.size(), (16, 12));
        assert!((f.at(0, 0)[0] - 1.5).abs() < 1e-4 && (f.at(15, 11)[1] - 45.5).abs() < 1e-3);
        assert_eq!(reduce(&Ramp, (65, 47), (13, 9)).size(), (13, 9));
    }
}
