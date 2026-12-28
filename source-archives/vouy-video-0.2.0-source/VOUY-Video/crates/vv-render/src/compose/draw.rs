//! Puts a layer picture on the canvas through a map, with clean edges and good resampling.

use super::geom::{self, Map, NEAR};
use super::mask::Plane;
use crate::blend::{self, Math};
use rayon::prelude::*;
use std::sync::Arc;
use vv_core::Blend;
use vv_frame::{Frame, Px};

/// A layer picture and where it sits in layer space, which is sequence pixels from the layer's centre.
#[derive(Clone)]
pub struct Picture {
    pub frame: Arc<Frame>,
    /// Layer position of the top left corner of the picture.
    pub origin: [f64; 2],
    /// Picture pixels per layer unit.
    pub density: [f64; 2],
    /// Mirroring that is still to be done.
    pub flip: [bool; 2],
    /// Every pixel is known to have full alpha.
    pub opaque: bool,
    /// Pixels outside this box are known to be empty: left, top, right, bottom.
    pub ink: Option<[usize; 4]>,
}

impl Picture {
    /// Picture pixels to layer units.
    pub fn to_layer(&self) -> Map {
        let (w, h) = (self.frame.width() as f64, self.frame.height() as f64);
        let axis = |flip: bool, n: f64, d: f64, o: f64| if flip { (-1.0 / d, o + n / d) } else { (1.0 / d, o) };
        let (sx, tx) = axis(self.flip[0], w, self.density[0], self.origin[0]);
        let (sy, ty) = axis(self.flip[1], h, self.density[1], self.origin[1]);
        Map::place(sx, sy, tx, ty)
    }

    /// A box in layer units, in picture pixels.
    pub fn pixels(&self, r: [f64; 4]) -> [f64; 4] {
        let m = self.to_layer();
        let f = |axis: usize, v: f64| (v - m.0[axis][2]) / m.0[axis][axis];
        let (a, b, c, d) = (f(0, r[0]), f(1, r[1]), f(0, r[2]), f(1, r[3]));
        [a.min(c), b.min(d), a.max(c), b.max(d)]
    }
}

/// The visible box of a layer, in layer units, with round corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub rect: [f64; 4],
    pub radius: f64,
}

/// The picture being built. Rows are only filled with the background when something needs them.
pub struct Canvas {
    size: (usize, usize),
    ground: Px,
    frame: Option<Frame>,
}

impl Canvas {
    pub fn new(size: (usize, usize), ground: Px) -> Self {
        Canvas { size: (size.0.max(1), size.1.max(1)), ground, frame: None }
    }

    pub fn from_frame(frame: Frame, ground: Px) -> Self {
        Canvas { size: frame.size(), ground, frame: Some(frame) }
    }

    pub fn ground(&self) -> Px {
        self.ground
    }

    pub fn frame(&mut self) -> &mut Frame {
        let (size, ground) = (self.size, self.ground);
        self.frame.get_or_insert_with(|| Frame::filled(size.0, size.1, ground))
    }

    pub fn into_frame(mut self) -> Frame {
        self.frame();
        self.frame.take().unwrap()
    }
}

pub struct Draw<'a> {
    pub picture: &'a Picture,
    /// None when the picture already has its final shape in its alpha.
    pub cut: Option<Cut>,
    /// Layer units to canvas pixels. Several maps are averaged for motion blur.
    pub maps: &'a [Map],
    /// Line the layer up with whole pixels. For layers that stand still.
    pub snap: bool,
    pub opacity: f32,
    pub blend: Blend,
    pub math: Math,
    /// Limits the layer on the canvas. The size of the canvas.
    pub matte: Option<&'a Plane>,
    pub draft: bool,
}

pub fn draw(canvas: &mut Canvas, d: &Draw) {
    if blend::cuts_below(d.blend) {
        let mut top = Canvas::new(canvas.size, [0.0; 4]);
        draw(
            &mut top,
            &Draw { blend: Blend::Normal, opacity: 1.0, math: Math { linear: false, ..d.math }, maps: d.maps, matte: d.matte, picture: d.picture, ..*d },
        );
        let top = top.into_frame();
        cut_below(canvas, d.blend, &top, d.opacity);
        return;
    }
    if d.opacity <= 0.0 || d.maps.is_empty() {
        return;
    }
    let to_layer = d.picture.to_layer();
    let maps: Vec<Map> = d.maps.iter().map(|m| m.after(&to_layer)).collect();
    let (w, h) = (d.picture.frame.width() as f64, d.picture.frame.height() as f64);
    let rect = d.cut.map_or([0.0, 0.0, w, h], |c| {
        let r = d.picture.pixels(c.rect);
        [r[0].max(0.0), r[1].max(0.0), r[2].min(w), r[3].min(h)]
    });
    if rect[2] - rect[0] < 1e-6 || rect[3] - rect[1] < 1e-6 {
        return;
    }
    let radius = d.cut.map_or(0.0, |c| {
        let r = c.rect;
        c.radius.min((r[2] - r[0]) / 2.0).min((r[3] - r[1]) / 2.0).max(0.0)
    });
    let reach = w.max(h);
    if let [m] = maps[..]
        && m.is_flat(reach)
    {
        let m = m.flat();
        if (m.0[0][1].abs() + m.0[1][0].abs()) * reach < 1e-4 {
            return straight(canvas, d, &m, rect, radius);
        }
    }
    warped(canvas, d, maps, rect, radius);
}

/// Applies a stencil or silhouette to everything drawn so far and shows the background in the holes.
pub fn cut_below(canvas: &mut Canvas, mode: Blend, top: &Frame, opacity: f32) {
    let ground = canvas.ground;
    let f = canvas.frame();
    f.rows_mut().for_each(|(y, row)| {
        blend::row(mode, row, top.row(y), opacity, Math::default(), 0, y);
        if ground[3] > 0.0 {
            for p in row {
                let k = 1.0 - p[3];
                for c in 0..4 {
                    p[c] += ground[c] * k;
                }
            }
        }
    });
}

/// Which source pixels make up each output pixel along one axis.
struct Axis {
    taps: usize,
    start: Vec<u32>,
    weights: Vec<f32>,
    /// Whole pixels are copied in order.
    copy: bool,
}

impl Axis {
    /// `out = a * source + e`, for output pixels `from..to` and `n` source pixels.
    fn new(a: f64, e: f64, n: usize, from: usize, to: usize, draft: bool) -> Axis {
        let len = to - from;
        let whole = (a.abs() - 1.0).abs() * n as f64 <= 1e-3 && (e - e.round()).abs() < 1e-3;
        if whole {
            let start = (from..to)
                .map(|i| {
                    let c = if a > 0.0 { i as i64 - e.round() as i64 } else { e.round() as i64 - 1 - i as i64 };
                    c.clamp(0, n as i64 - 1) as u32
                })
                .collect();
            return Axis { taps: 1, start, weights: vec![1.0; len], copy: a > 0.0 && from as f64 >= e.round() && to as f64 <= e.round() + n as f64 };
        }
        let ratio = (1.0 / a.abs()).max(1.0);
        let radius = ratio * if draft { 1.0 } else { 2.0 };
        let taps = ((2.0 * radius).ceil() as usize + 1).min(n);
        let mut start = Vec::with_capacity(len);
        let mut weights = vec![0.0f32; len * taps];
        for (o, w) in (from..to).zip(weights.chunks_exact_mut(taps)) {
            let c = (o as f64 + 0.5 - e) / a;
            let (lo, hi) = ((c - radius - 0.5).ceil() as i64, (c + radius - 0.5).floor() as i64);
            let first = lo.clamp(0, (n - taps) as i64);
            let mut sum = 0.0;
            for k in lo..=hi {
                let x = ((k as f64 + 0.5 - c) / ratio).abs();
                let v = if draft { (1.0 - x).max(0.0) } else { cubic(x) } as f32;
                let i = (k.clamp(0, n as i64 - 1) - first).clamp(0, taps as i64 - 1);
                w[i as usize] += v;
                sum += v;
            }
            if sum.abs() > 1e-6 {
                w.iter_mut().for_each(|v| *v /= sum);
            } else {
                w[0] = 1.0;
            }
            start.push(first as u32);
        }
        Axis { taps, start, weights, copy: false }
    }

    /// Source pixels used, as `[first, last)`.
    fn span(&self) -> (usize, usize) {
        let a = self.start.iter().min().copied().unwrap_or(0) as usize;
        let b = self.start.iter().max().copied().unwrap_or(0) as usize + self.taps;
        (a, b)
    }

    #[inline]
    fn across(&self, src: &[Px], out: &mut [Px]) {
        #[cfg(target_arch = "x86_64")]
        if wide() {
            // SAFETY: the processor has these features.
            unsafe { self.across_wide(src, out) };
            return;
        }
        self.across_plain(src, out);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    fn across_wide(&self, src: &[Px], out: &mut [Px]) {
        self.across_plain(src, out);
    }

    #[inline(always)]
    fn across_plain(&self, src: &[Px], out: &mut [Px]) {
        if self.taps == 1 {
            for (o, s) in out.iter_mut().zip(&self.start) {
                *o = src[*s as usize];
            }
            return;
        }
        for ((o, s), w) in out.iter_mut().zip(&self.start).zip(self.weights.chunks_exact(self.taps)) {
            let s = *s as usize;
            let mut acc = [0.0f32; 4];
            for (p, k) in src[s..s + self.taps].iter().zip(w) {
                for c in 0..4 {
                    acc[c] += p[c] * k;
                }
            }
            *o = acc;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline]
fn wide() -> bool {
    std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
}

/// Adds weighted rows together.
#[inline(always)]
fn down_plain<'a>(rows: impl Iterator<Item = (&'a [Px], f32)>, out: &mut [Px]) {
    for (i, (row, k)) in rows.enumerate() {
        if i == 0 {
            for (o, s) in out.iter_mut().zip(row) {
                for c in 0..4 {
                    o[c] = s[c] * k;
                }
            }
        } else if k != 0.0 {
            for (o, s) in out.iter_mut().zip(row) {
                for c in 0..4 {
                    o[c] += s[c] * k;
                }
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn down_wide<'a>(rows: impl Iterator<Item = (&'a [Px], f32)>, out: &mut [Px]) {
    down_plain(rows, out);
}

fn down<'a>(rows: impl Iterator<Item = (&'a [Px], f32)>, out: &mut [Px]) {
    #[cfg(target_arch = "x86_64")]
    if wide() {
        // SAFETY: the processor has these features.
        unsafe { down_wide(rows, out) };
        return;
    }
    down_plain(rows, out);
}

fn cubic(x: f64) -> f64 {
    if x < 1.0 {
        (1.5 * x - 2.5) * x * x + 1.0
    } else if x < 2.0 {
        ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
    } else {
        0.0
    }
}

fn tidy_alpha(row: &mut [Px], opaque: bool) {
    if opaque {
        row.iter_mut().for_each(|p| p[3] = 1.0);
    } else {
        row.iter_mut().for_each(|p| p[3] = p[3].clamp(0.0, 1.0));
    }
}

/// Resizes with a filter that widens when shrinking.
pub fn resample(src: &Frame, w: usize, h: usize, opaque: bool, draft: bool) -> Frame {
    let (w, h) = (w.max(1), h.max(1));
    let x = Axis::new(w as f64 / src.width() as f64, 0.0, src.width(), 0, w, draft);
    let y = Axis::new(h as f64 / src.height() as f64, 0.0, src.height(), 0, h, draft);
    let mid = (!x.copy).then(|| {
        let mut m = Frame::raw(w, src.height());
        m.rows_mut().for_each(|(r, row)| x.across(src.row(r), row));
        m
    });
    let mid = mid.as_ref().unwrap_or(src);
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(r, row)| {
        let s = y.start[r] as usize;
        down(y.weights[r * y.taps..][..y.taps].iter().enumerate().map(|(i, k)| (&mid.row(s + i)[..w], *k)), row);
        tidy_alpha(row, opaque);
    });
    out
}

/// How the visible box of a layer covers output pixels.
struct Edges {
    rect: [f32; 4],
    /// Corner radius in layer units, and picture pixels per layer unit.
    radius: f32,
    density: [f32; 2],
}

/// Coverage of each pixel of a picture by its cut.
pub fn outline(p: &Picture, cut: Cut) -> impl Fn(usize, usize) -> f32 + Sync + use<> {
    let r = cut.rect;
    let radius = cut.radius.min((r[2] - r[0]) / 2.0).min((r[3] - r[1]) / 2.0).max(0.0);
    let e = Edges { rect: p.pixels(r).map(|v| v as f32), radius: radius as f32, density: p.density.map(|v| v as f32) };
    move |x, y| e.at(x as f32 + 0.5, y as f32 + 0.5, [1.0, 0.0, 0.0, 1.0])
}

/// Change of the picture position from one output pixel to the next: right in x and y, down in x and y.
type Step = [f32; 4];

impl Edges {
    /// Coverage of an output pixel whose centre shows the picture at `u, v`.
    #[inline]
    fn at(&self, u: f32, v: f32, s: Step) -> f32 {
        let gu = 1.0 / s[0].hypot(s[2]).max(1e-12);
        let gv = 1.0 / s[1].hypot(s[3]).max(1e-12);
        let slab = |a: f32, b: f32| ((a + 0.5).clamp(0.0, 1.0) + (b + 0.5).clamp(0.0, 1.0) - 1.0).max(0.0);
        let flat = slab((u - self.rect[0]) * gu, (self.rect[2] - u) * gu) * slab((v - self.rect[1]) * gv, (self.rect[3] - v) * gv);
        if self.radius <= 0.0 || flat <= 0.0 { flat } else { flat * self.corner(u, v, s) }
    }

    #[inline]
    fn corner(&self, u: f32, v: f32, s: Step) -> f32 {
        let r = self.radius;
        let (dx, dy) = (self.density[0], self.density[1]);
        let (cu, cv) = ((self.rect[0] + self.rect[2]) / 2.0, (self.rect[1] + self.rect[3]) / 2.0);
        let x = ((u - cu).abs() - (self.rect[2] - self.rect[0]) / 2.0) / dx + r;
        let y = ((v - cv).abs() - (self.rect[3] - self.rect[1]) / 2.0) / dy + r;
        if x <= 0.0 || y <= 0.0 {
            return 1.0;
        }
        let l = x.hypot(y).max(1e-6);
        let (nx, ny) = (x / l * (u - cu).signum() / dx, y / l * (v - cv).signum() / dy);
        let grow = (nx * s[0] + ny * s[1]).hypot(nx * s[2] + ny * s[3]).max(1e-12);
        (0.5 - (l - r) / grow).clamp(0.0, 1.0)
    }
}

/// Moves the two ends of one axis to whole output pixels. Sizes within a pixel of the source are drawn one to one.
fn snap_axis(a: f64, e: f64, n: f64) -> (f64, f64) {
    let (p, q) = (e.min(a * n + e), e.max(a * n + e));
    let (lo, k) = if ((q - p) - n).abs() < 1.0 {
        (((p + q - n) / 2.0 + 1e-6).round(), 1.0)
    } else {
        let lo = (p + 1e-6).round();
        (lo, ((q + 1e-6).round() - lo).max(1.0) / n)
    };
    if a > 0.0 { (k, lo) } else { (-k, lo + k * n) }
}

fn straight(canvas: &mut Canvas, d: &Draw, m: &Map, rect: [f64; 4], radius: f64) {
    let src = &*d.picture.frame;
    let (sw, sh) = src.size();
    let ((mut ax, mut ex), (mut ay, mut ey)) = ((m.0[0][0], m.0[0][2]), (m.0[1][1], m.0[1][2]));
    if ax == 0.0 || ay == 0.0 {
        return;
    }
    if d.snap {
        (ax, ex) = snap_axis(ax, ex, sw as f64);
        (ay, ey) = snap_axis(ay, ey, sh as f64);
    }
    // The visible box on the canvas.
    let side = |a: f64, e: f64, p: f64, q: f64| {
        let (p, q) = (a * p + e, a * q + e);
        let (p, q) = (p.min(q), p.max(q));
        if d.snap { ((p + 1e-6).round(), (q + 1e-6).round().max((p + 1e-6).round() + 1.0)) } else { (p, q) }
    };
    let (x0, x1) = side(ax, ex, rect[0], rect[2]);
    let (y0, y1) = side(ay, ey, rect[1], rect[3]);
    let (cw, ch) = canvas.size;
    let limit = |a: f64, b: f64, n: usize| ((a.floor().max(0.0) as usize).min(n), (b.ceil().max(0.0) as usize).min(n));
    let ((mut ox0, mut ox1), (mut oy0, mut oy1)) = (limit(x0, x1, cw), limit(y0, y1, ch));
    if let Some(k) = d.picture.ink {
        let trim = |a: f64, e: f64, p: usize, q: usize, lo: &mut usize, hi: &mut usize, n: usize| {
            let pad = 2.0 * a.abs().max(1.0) + 1.0;
            let (p, q) = (a * p as f64 + e, a * q as f64 + e);
            let t = limit(p.min(q) - pad, p.max(q) + pad, n);
            (*lo, *hi) = ((*lo).max(t.0), (*hi).min(t.1));
        };
        trim(ax, ex, k[0], k[2], &mut ox0, &mut ox1, cw);
        trim(ay, ey, k[1], k[3], &mut oy0, &mut oy1, ch);
    }
    if ox0 >= ox1 || oy0 >= oy1 {
        return;
    }
    let x = Axis::new(ax, ex, sw, ox0, ox1, d.draft);
    let y = Axis::new(ay, ey, sh, oy0, oy1, d.draft);
    let ow = ox1 - ox0;
    let (r0, r1) = y.span();
    let mid = (!x.copy).then(|| {
        let mut f = Frame::raw(ow, r1 - r0);
        f.rows_mut().for_each(|(r, row)| x.across(src.row(r0 + r), row));
        f
    });
    let line = |r: usize| -> &[Px] {
        match &mid {
            Some(f) => f.row(r - r0),
            None => &src.row(r)[x.start[0] as usize..][..ow],
        }
    };
    let overlap = |i: usize, a: f64, b: f64| ((i as f64 + 1.0).min(b) - (i as f64).max(a)).clamp(0.0, 1.0) as f32;
    let cover: Vec<f32> = (ox0..ox1).map(|i| overlap(i, x0, x1)).collect();
    let full = cover.iter().all(|c| *c >= 1.0);
    let edges = (radius > 0.0).then(|| Edges {
        rect: [x0, y0, x1, y1].map(|v| v as f32),
        radius: radius as f32,
        density: [ax.abs() * d.picture.density[0], ay.abs() * d.picture.density[1]].map(|v| v as f32),
    });
    let solid = d.picture.opaque && d.opacity >= 1.0 && d.blend == Blend::Normal;
    paint(canvas, (ox0, ox1), (oy0, oy1), |base, tmp, oy| {
        let i = oy - oy0;
        let cy = overlap(oy, y0, y1);
        let s = y.start[i] as usize;
        let plain = full && cy >= 1.0 && edges.is_none() && d.matte.is_none();
        if y.taps == 1 && plain {
            let row = line(s);
            if solid {
                base.copy(row);
            } else {
                blend::row(d.blend, base.get(), row, d.opacity, d.math, ox0, oy);
            }
            return;
        }
        let tmp = &mut tmp[..ow];
        if y.taps == 1 {
            tmp.copy_from_slice(line(s));
        } else {
            down(y.weights[i * y.taps..][..y.taps].iter().enumerate().map(|(k, w)| (line(s + k), *w)), tmp);
        }
        if y.taps > 1 || x.taps > 1 {
            tidy_alpha(tmp, d.picture.opaque);
        }
        if plain && solid {
            base.copy(tmp);
            return;
        }
        if !plain {
            let round = edges.as_ref().filter(|e| {
                let r = e.radius * e.density[1] + 1.0;
                (oy as f32) < e.rect[1] + r || oy as f32 + 1.0 > e.rect[3] - r
            });
            let matte = d.matte.map(|m| &m.row(oy)[ox0..ox1]);
            for (k, p) in tmp.iter_mut().enumerate() {
                let mut c = cover[k] * cy;
                if let Some(e) = round {
                    c *= e.corner((ox0 + k) as f32 + 0.5, oy as f32 + 0.5, [1.0, 0.0, 0.0, 1.0]);
                }
                if let Some(m) = matte {
                    c *= m[k];
                }
                if c < 1.0 {
                    *p = p.map(|v| v * c);
                }
            }
        }
        blend::row(d.blend, base.get(), tmp, d.opacity, d.math, ox0, oy);
    });
}

/// One span of a canvas row. A new canvas fills it with the background unless it is overwritten whole.
struct Span<'a> {
    row: &'a mut [Px],
    from: usize,
    to: usize,
    fill: Option<Px>,
}

impl Span<'_> {
    fn get(&mut self) -> &mut [Px] {
        if let Some(g) = self.fill.take() {
            self.row.fill(g);
        }
        &mut self.row[self.from..self.to]
    }

    fn copy(&mut self, src: &[Px]) {
        if self.from == 0 && self.to == self.row.len() {
            self.fill = None;
        }
        self.get().copy_from_slice(src);
    }
}

/// Runs `f` on every row in `ys`, with a scratch row, in parallel.
fn paint(canvas: &mut Canvas, xs: (usize, usize), ys: (usize, usize), f: impl Fn(&mut Span, &mut Vec<Px>, usize) + Sync) {
    let w = xs.1 - xs.0;
    let ground = canvas.ground;
    let fresh = canvas.frame.is_none();
    let (cw, ch) = canvas.size;
    let frame = canvas.frame.get_or_insert_with(|| Frame::raw(cw, ch));
    let (skip, take) = if fresh { (0, ch) } else { (ys.0, ys.1 - ys.0) };
    frame.rows_mut().skip(skip).take(take).for_each_init(
        || vec![[0.0f32; 4]; w],
        |tmp, (y, row)| {
            let mut span = Span { row, from: xs.0, to: xs.1, fill: fresh.then_some(ground) };
            if y >= ys.0 && y < ys.1 {
                f(&mut span, tmp, y);
            }
            span.get();
        },
    );
}

/// Halved copies of a picture for parts that are far away.
fn mips(src: &Arc<Frame>, levels: usize) -> Vec<Arc<Frame>> {
    let mut out = vec![src.clone()];
    while out.len() <= levels && out[out.len() - 1].width().max(out[out.len() - 1].height()) > 2 {
        let f = &out[out.len() - 1];
        let (w, h) = (f.width().div_ceil(2), f.height().div_ceil(2));
        out.push(Arc::new(resample(f, w, h, false, true)));
    }
    out
}

#[inline]
fn bicubic(f: &Frame, u: f32, v: f32) -> Px {
    let (x, y) = (u - 0.5, v - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let k = |t: f32| {
        let (t2, t3) = (t * t, t * t * t);
        [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
    };
    let (wx, wy) = (k(x - x0), k(y - y0));
    let (ix, iy) = (x0 as i64 - 1, y0 as i64 - 1);
    let mut out = [0.0f32; 4];
    let inside = ix >= 0 && iy >= 0 && ix + 4 <= f.width() as i64 && iy + 4 <= f.height() as i64;
    for (j, ky) in wy.iter().enumerate() {
        let mut acc = [0.0f32; 4];
        if inside {
            let at = (iy as usize + j) * f.width() + ix as usize;
            let r = &f.pixels()[at..at + 4];
            for c in 0..4 {
                acc[c] = r[0][c] * wx[0] + r[1][c] * wx[1] + r[2][c] * wx[2] + r[3][c] * wx[3];
            }
        } else {
            for (i, kx) in wx.iter().enumerate() {
                let p = f.clamped(ix + i as i64, iy + j as i64);
                for c in 0..4 {
                    acc[c] += p[c] * kx;
                }
            }
        }
        for c in 0..4 {
            out[c] += acc[c] * ky;
        }
    }
    out[3] = out[3].clamp(0.0, 1.0);
    out
}

/// Reads a surface seen at an angle: several reads along the squeezed direction from smaller copies.
fn slanted(mips: &[Arc<Frame>], u: f32, v: f32, s: Step, draft: bool) -> Px {
    let (lx, ly) = (s[0].hypot(s[1]), s[2].hypot(s[3]));
    let (long, short, dir) = if lx > ly { (lx, ly, [s[0], s[1]]) } else { (ly, lx, [s[2], s[3]]) };
    if long <= 1.05 {
        return if draft { mips[0].sample(u, v) } else { bicubic(&mips[0], u, v) };
    }
    let n = (long / short.max(1.0)).ceil().clamp(1.0, if draft { 2.0 } else { 12.0 });
    let level = (long / n).max(1.0).log2().min((mips.len() - 1) as f32);
    let (i, f) = (level as usize, level.fract());
    let read = |i: usize, u: f32, v: f32| {
        let m = &mips[i];
        m.sample(u * m.width() as f32 / mips[0].width() as f32, v * m.height() as f32 / mips[0].height() as f32)
    };
    let mut out = [0.0f32; 4];
    for k in 0..n as usize {
        let t = (k as f32 + 0.5) / n - 0.5;
        let (u, v) = (u + dir[0] * t, v + dir[1] * t);
        let a = read(i, u, v);
        let p = if f > 0.01 && i + 1 < mips.len() {
            let b = read(i + 1, u, v);
            std::array::from_fn(|c| a[c] + (b[c] - a[c]) * f)
        } else {
            a
        };
        for c in 0..4 {
            out[c] += p[c] / n;
        }
    }
    out
}

/// How much the maps stretch a box of the picture: the most on each axis, and the least of all.
fn stretches(maps: &[Map], r: [f64; 4]) -> ([f64; 2], f64) {
    let (mut most, mut least) = ([0.0f64; 2], f64::INFINITY);
    for m in maps {
        for (x, y) in [(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3]), ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0)] {
            if m.raw(x, y)[2] >= NEAR {
                let s = m.stretch(x, y);
                most = [most[0].max(s[0]), most[1].max(s[1])];
                least = least.min(s[0]).min(s[1]);
            } else {
                (most, least) = ([f64::INFINITY; 2], 0.0);
            }
        }
    }
    (most, least)
}

fn warped(canvas: &mut Canvas, d: &Draw, mut maps: Vec<Map>, mut rect: [f64; 4], radius: f64) {
    let mut src = d.picture.frame.clone();
    let mut density = d.picture.density;
    // Only the part of the picture that shows something is worth the work. `rect` stays the edge of the layer.
    let mut area = rect;
    if let Some(k) = d.picture.ink.or_else(|| (!d.picture.opaque).then(|| ink(&src))) {
        if k[0] >= k[2] || k[1] >= k[3] {
            return;
        }
        // As far as the filters look when the layer lands small.
        let (_, least) = stretches(&maps, k.map(|v| v as f64));
        let pad = if least > 0.0 { 2.0 * (1.0 / least.min(1.0)).log2().ceil().exp2() + 3.0 } else { f64::INFINITY };
        let (w, h) = src.size();
        let low = |v: usize| (v as f64 - pad).max(0.0) as usize;
        let high = |v: usize, n: usize| (v as f64 + pad).min(n as f64) as usize;
        let (x0, y0, x1, y1) = (low(k[0]), low(k[1]), high(k[2], w), high(k[3], h));
        if (x1 - x0) * (y1 - y0) < w * h * 4 / 5 {
            let mut part = Frame::raw(x1 - x0, y1 - y0);
            part.rows_mut().for_each(|(y, row)| row.copy_from_slice(&src.row(y0 + y)[x0..x1]));
            src = Arc::new(part);
            let (x, y) = (x0 as f64, y0 as f64);
            maps.iter_mut().for_each(|m| *m = m.after(&Map::place(1.0, 1.0, x, y)));
            rect = [rect[0] - x, rect[1] - y, rect[2] - x, rect[3] - y];
            area = [rect[0].max(0.0), rect[1].max(0.0), rect[2].min((x1 - x0) as f64), rect[3].min((y1 - y0) as f64)];
            if area[0] >= area[2] || area[1] >= area[3] {
                return;
            }
        }
    }
    let outlines: Vec<Vec<[f64; 2]>> = maps.iter().map(|m| geom::project(m, area)).filter(|p| p.len() > 2).collect();
    if outlines.is_empty() {
        return;
    }
    // Shrink first where the layer lands smaller than its picture everywhere.
    let (stretch, least) = stretches(&maps, area);
    let (w, h) = (src.width() as f64, src.height() as f64);
    let small = |n: f64, k: f64| if k < 0.92 { (n * k).ceil().max(1.0) } else { n };
    let (nw, nh) = (small(w, stretch[0]), small(h, stretch[1]));
    if (nw, nh) != (w, h) {
        src = Arc::new(resample(&src, nw as usize, nh as usize, d.picture.opaque, d.draft));
        let (kx, ky) = (nw / w, nh / h);
        maps.iter_mut().for_each(|m| *m = m.after(&Map::place(1.0 / kx, 1.0 / ky, 0.0, 0.0)));
        rect = [rect[0] * kx, rect[1] * ky, rect[2] * kx, rect[3] * ky];
        density = [density[0] * kx, density[1] * ky];
    }
    let edges = Edges { rect: rect.map(|v| v as f32), radius: radius as f32, density: density.map(|v| v as f32) };
    let flat = maps.iter().all(|m| m.is_flat(nw.max(nh)));
    if flat {
        maps.iter_mut().for_each(|m| *m = m.flat());
    }
    let views: Vec<(Map, [f64; 3])> = maps.iter().filter_map(|m| Some((m.invert()?, m.0[2]))).collect();
    if views.is_empty() {
        return;
    }
    let (cw, ch) = canvas.size;
    let bound = |f: fn(f64, f64) -> f64, c: usize, z: f64| outlines.iter().flatten().fold(z, |a, p| f(a, p[c]));
    let pad = 1.0;
    let clip = |a: f64, b: f64, n: usize| (((a - pad).floor().max(0.0) as usize).min(n), ((b + pad).ceil().max(0.0) as usize).min(n));
    let (ox0, ox1) = clip(bound(f64::min, 0, f64::INFINITY), bound(f64::max, 0, f64::NEG_INFINITY), cw);
    let (oy0, oy1) = clip(bound(f64::min, 1, f64::INFINITY), bound(f64::max, 1, f64::NEG_INFINITY), ch);
    if ox0 >= ox1 || oy0 >= oy1 {
        return;
    }
    let pyramid = if !flat && views.len() == 1 { mips(&src, (1.0 / least.max(1e-3)).log2().ceil().clamp(0.0, 9.0) as usize + 1) } else { vec![src.clone()] };
    let one = views.len() == 1;
    let share = 1.0 / views.len() as f32;
    let src = &*src;
    paint(canvas, (ox0, ox1), (oy0, oy1), |base, tmp, y| {
        let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
        for o in &outlines {
            let (a, b) = row_span(o, y as f64 - pad, y as f64 + 1.0 + pad);
            (from, to) = (from.min(a), to.max(b));
        }
        let (from, to) = clip(from, to, cw);
        let (from, to) = (from.max(ox0), to.min(ox1));
        if from >= to {
            return;
        }
        let row = &mut tmp[from - ox0..to - ox0];
        let fy = y as f64 + 0.5;
        if one && flat {
            let i = views[0].0.0;
            let step: Step = [i[0][0], i[1][0], i[0][1], i[1][1]].map(|v| v as f32);
            for (k, p) in row.iter_mut().enumerate() {
                let fx = (from + k) as f64 + 0.5;
                let (u, v) = ((i[0][0] * fx + i[0][1] * fy + i[0][2]) as f32, (i[1][0] * fx + i[1][1] * fy + i[1][2]) as f32);
                let c = edges.at(u, v, step);
                *p = if c <= 0.0 {
                    [0.0; 4]
                } else {
                    let s = if d.draft { src.sample(u, v) } else { bicubic(src, u, v) };
                    if c < 1.0 { s.map(|v| v * c) } else { s }
                };
            }
        } else if flat {
            row.fill([0.0; 4]);
            for (inverse, _) in &views {
                smear(row, src, &edges, inverse, from as f64 + 0.5, fy, share);
            }
        } else {
            for (k, p) in row.iter_mut().enumerate() {
                let fx = (from + k) as f64 + 0.5;
                let mut sum = [0.0f32; 4];
                for (inverse, front) in &views {
                    let q = inverse.raw(fx, fy);
                    if q[2].abs() < 1e-12 {
                        continue;
                    }
                    let z = 1.0 / q[2];
                    let (u, v) = (q[0] * z, q[1] * z);
                    if front[0] * u + front[1] * v + front[2] < NEAR {
                        continue;
                    }
                    let i = &inverse.0;
                    let step: Step =
                        [(i[0][0] - u * i[2][0]) * z, (i[1][0] - v * i[2][0]) * z, (i[0][1] - u * i[2][1]) * z, (i[1][1] - v * i[2][1]) * z].map(|v| v as f32);
                    let (u, v) = (u as f32, v as f32);
                    let c = edges.at(u, v, step) * share;
                    if c > 0.0 {
                        let s = if one { slanted(&pyramid, u, v, step, d.draft) } else { src.sample(u, v) };
                        for j in 0..4 {
                            sum[j] += s[j] * c;
                        }
                    }
                }
                *p = sum;
            }
        }
        if let Some(m) = d.matte {
            for (p, m) in row.iter_mut().zip(&m.row(y)[from..to]) {
                *p = p.map(|v| v * m);
            }
        }
        let off = from - ox0;
        let n = to - from;
        blend::row(d.blend, &mut base.get()[off..off + n], &tmp[off..off + n], d.opacity, d.math, from, y);
    });
}

/// Adds one moment of a moving layer to a row. Most pixels lie well inside the layer, and there no edge has to be looked at.
fn smear(row: &mut [Px], src: &Frame, edges: &Edges, inverse: &Map, x: f64, y: f64, share: f32) {
    let i = &inverse.0;
    let (u0, v0) = (i[0][0] * x + i[0][1] * y + i[0][2], i[1][0] * x + i[1][1] * y + i[1][2]);
    let (du, dv) = (i[0][0], i[1][0]);
    let step: Step = [i[0][0], i[1][0], i[0][1], i[1][1]].map(|v| v as f32);
    let (w, h) = src.size();
    let mut inner = (0.0f64, row.len() as f64);
    for (at, d, low, high, reach, size) in
        [(u0, du, edges.rect[0], edges.rect[2], step[0].hypot(step[2]), w), (v0, dv, edges.rect[1], edges.rect[3], step[1].hypot(step[3]), h)]
    {
        let round = edges.radius * edges.density[0].max(edges.density[1]);
        let low = ((low + reach * 0.5 + round) as f64).max(0.5) + 0.02;
        let high = ((high - reach * 0.5 - round) as f64).min(size as f64 - 0.5) - 0.02;
        if d.abs() < 1e-12 {
            if at < low || at > high {
                inner = (0.0, 0.0);
            }
        } else {
            let (a, b) = ((low - at) / d, (high - at) / d);
            inner = (inner.0.max(a.min(b).ceil()), inner.1.min(a.max(b).floor() + 1.0));
        }
    }
    let n = row.len();
    let first = (inner.0.max(0.0) as usize).min(n);
    let end = (inner.1.max(0.0) as usize).clamp(first, n);
    let place = |k: usize| ((u0 + du * k as f64) as f32, (v0 + dv * k as f64) as f32);
    for k in (0..first).chain(end..n) {
        let (u, v) = place(k);
        let c = edges.at(u, v, step) * share;
        if c > 0.0 {
            let s = src.sample(u, v);
            (0..4).for_each(|j| row[k][j] += s[j] * c);
        }
    }
    let px = src.pixels();
    for (k, p) in row.iter_mut().enumerate().take(end).skip(first) {
        let (u, v) = place(k);
        let (u, v) = (u - 0.5, v - 0.5);
        let (iu, iv) = (u as usize, v as usize);
        let (fu, fv) = (u - iu as f32, v - iv as f32);
        let at = iv * w + iu;
        let (t, b) = (&px[at..at + 2], &px[at + w..at + w + 2]);
        for j in 0..4 {
            let top = t[0][j] + (t[1][j] - t[0][j]) * fu;
            let low = b[0][j] + (b[1][j] - b[0][j]) * fu;
            p[j] += (top + (low - top) * fv) * share;
        }
    }
}

/// Where a convex outline crosses the band between two heights.
fn row_span(o: &[[f64; 2]], top: f64, bottom: f64) -> (f64, f64) {
    let (mut a, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..o.len() {
        let (p, q) = (o[i], o[(i + 1) % o.len()]);
        let (lo, hi) = if p[1] <= q[1] { (p, q) } else { (q, p) };
        if hi[1] < top || lo[1] > bottom {
            continue;
        }
        let at = |y: f64| {
            let t = if hi[1] - lo[1] < 1e-9 { 0.0 } else { ((y - lo[1]) / (hi[1] - lo[1])).clamp(0.0, 1.0) };
            lo[0] + (hi[0] - lo[0]) * t
        };
        let flat = hi[1] - lo[1] < 1e-9;
        for x in [at(top), at(bottom), if flat { hi[0] } else { at(top) }] {
            (a, b) = (a.min(x), b.max(x));
        }
    }
    (a, b)
}

/// The box around pixels with any light or alpha.
pub fn ink(f: &Frame) -> [usize; 4] {
    let (w, h) = f.size();
    let filled = |p: &Px| p.iter().any(|v| *v != 0.0);
    let (x0, y0, x1, y1) = (0..h)
        .into_par_iter()
        .filter_map(|y| {
            let r = f.row(y);
            let a = r.iter().position(filled)?;
            let b = r.iter().rposition(filled)?;
            Some((a, y, b + 1, y + 1))
        })
        .reduce(|| (w, h, 0, 0), |a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
    [x0, y0, x1.max(x0), y1.max(y0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_parts_of_a_turned_layer_are_skipped_without_a_trace() {
        let (w, h) = (1200, 700);
        let frame = Arc::new(Frame::from_fn(w, h, |x, y| {
            // Soft waves, so that only the place counts and not how a filter meets a hard edge.
            let hill = |v: usize, a: usize, b: usize, n: f32| if (a..b).contains(&v) { ((v - a) as f32 / (b - a) as f32 * n * std::f32::consts::PI).sin().powi(2) } else { 0.0 };
            let v = hill(x, 700, 820, 2.0) * hill(y, 90, 400, 5.0);
            [0.9 * v, 0.5 * v, 0.2 * v, v]
        }));
        let size = (640, 360);
        let tilted = Map([[0.6, -0.12, 330.0], [0.1, 0.42, 190.0], [0.0005, 0.0002, 1.1]]);
        let turned = Map([[0.5, -0.3, 320.0], [0.3, 0.5, 180.0], [0.0, 0.0, 1.0]]);
        let small = Map([[0.11, -0.03, 320.0], [0.02, 0.1, 180.0], [0.0004, 0.0, 1.0]]);
        for (name, maps) in [("tilted", vec![tilted]), ("turned", vec![turned]), ("small", vec![small]), ("moving", vec![tilted, turned, tilted])] {
            let drawn = |ink| {
                let picture = Picture { frame: frame.clone(), origin: [-600.0, -350.0], density: [1.0; 2], flip: [false, true], opaque: false, ink };
                let mut c = Canvas::new(size, [0.1, 0.2, 0.3, 1.0]);
                let math = Math { linear: false, ..Default::default() };
                draw(&mut c, &Draw { picture: &picture, cut: None, maps: &maps, snap: false, opacity: 1.0, blend: Blend::Normal, math, matte: None, draft: false });
                c.into_frame()
            };
            let (whole, part) = (drawn(Some([0, 0, w, h])), drawn(None));
            let most = whole.pixels().iter().zip(part.pixels()).flat_map(|(a, b)| (0..4).map(move |i| (a[i] - b[i]).abs())).fold(0.0f32, f32::max);
            assert!(whole.pixels().iter().any(|p| p[0] > 0.3), "{name}: something is drawn");
            assert!(most < 0.04, "{name}: {most}");
        }
    }

    /// Motion blur is the mean of its moments, however they are drawn.
    #[test]
    fn a_moving_layer_is_the_mean_of_its_moments() {
        let (w, h) = (640, 420);
        let wave = |x: usize, y: usize, k: f32| 0.5 + 0.5 * (x as f32 * 0.021 * k).sin() * (y as f32 * 0.017 * k).cos();
        let frame = Arc::new(Frame::from_fn(w, h, |x, y| [wave(x, y, 1.0), wave(x, y, 1.7), wave(x, y, 2.3), 1.0]));
        let picture = Picture { frame, origin: [-320.0, -210.0], density: [1.0; 2], flip: [false; 2], opaque: true, ink: None };
        let maps: Vec<Map> = (0..12)
            .map(|i| {
                let (t, a) = (i as f64, 0.05 + i as f64 * 0.012);
                let k = 1.02 + t * 0.03;
                // The same map in another scale, as a camera gives it.
                let z = 1.0 + t * 0.1;
                Map([[k * a.cos(), -k * a.sin(), 300.0 + t * 6.0].map(|v| v * z), [k * a.sin(), k * a.cos(), 170.0 - t * 3.0].map(|v| v * z), [0.0, 0.0, z]])
            })
            .collect();
        for cut in [None, Some(Cut { rect: [-250.0, -150.0, 250.0, 150.0], radius: 40.0 })] {
            let drawn = |maps: &[Map]| {
                let mut c = Canvas::new((600, 340), [0.0; 4]);
                draw(&mut c, &Draw { picture: &picture, cut, maps, snap: false, opacity: 1.0, blend: Blend::Normal, math: Math::default(), matte: None, draft: true });
                c.into_frame()
            };
            let whole = drawn(&maps);
            let parts: Vec<Frame> = maps.iter().map(|m| drawn(std::slice::from_ref(m))).collect();
            let mut most = 0.0f32;
            for (i, p) in whole.pixels().iter().enumerate() {
                for c in 0..4 {
                    let mean = parts.iter().map(|f| f.pixels()[i][c]).sum::<f32>() / parts.len() as f32;
                    most = most.max((p[c] - mean).abs());
                }
            }
            assert!(most < 2e-3, "{most}");
        }
    }

    #[test]
    #[ignore = "measures"]
    fn speed_of_motion_blur() {
        let frame = Arc::new(Frame::from_fn(2400, 1600, |x, y| [x as f32 / 2400.0, y as f32 / 1600.0, 0.5, 1.0]));
        let picture = Picture { frame, origin: [-1200.0, -800.0], density: [1.0; 2], flip: [false; 2], opaque: true, ink: None };
        // A touch of depth is drawn moment by moment and point by point.
        for (name, depth) in [("flat", 0.0), ("with depth", 1e-9)] {
            let maps: Vec<Map> = (0..40).map(|i| Map([[1.0 + i as f64 * 0.004, 0.0, 960.0], [0.0, 1.0 + i as f64 * 0.004, 540.0], [depth, 0.0, 1.0]])).collect();
            let began = std::time::Instant::now();
            let mut c = Canvas::new((1920, 1080), [0.0; 4]);
            draw(&mut c, &Draw { picture: &picture, cut: None, maps: &maps, snap: false, opacity: 1.0, blend: Blend::Normal, math: Math::default(), matte: None, draft: false });
            println!("40 moments of a 1080p frame, {name}: {:?}", began.elapsed());
        }
    }
}
