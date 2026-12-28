//! Picture tools shared by the transitions: sampling, blurs, noise and mattes.

use super::simd::V;
use rayon::prelude::*;
use vv_frame::{Frame, Px};

/// Compiles a function twice, for any x86-64 and for AVX2, and picks one at run time.
macro_rules! wide {
    ($(#[$m:meta])* $v:vis fn $name:ident($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $body:block) => {
        $(#[$m])* $v fn $name($($a: $t),*) $(-> $r)? {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                fn wide($($a: $t),*) $(-> $r)? $body
                if std::arch::is_x86_feature_detected!("avx2") {
                    // SAFETY: the processor was just asked whether it has AVX2.
                    return unsafe { wide($($a),*) };
                }
            }
            $body
        }
    };
}
pub(crate) use wide;

pub const TAU: f32 = std::f32::consts::TAU;
pub const PI: f32 = std::f32::consts::PI;

#[inline(always)]
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline(always)]
pub fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// Floor without the library call that plain x86-64 needs. Valid for values that fit an i32.
#[inline(always)]
pub fn floor(v: f32) -> f32 {
    let i = v as i32 as f32;
    i - (i > v) as u32 as f32
}

/// Folds a coordinate back into 0 to `n`, as if the picture were surrounded by its mirror images.
#[inline(always)]
pub fn mirror(v: f32, n: f32) -> f32 {
    if v >= 0.0 && v <= n {
        return v;
    }
    let u = v / (2.0 * n);
    let u = (u - floor(u)) * 2.0 * n;
    if u > n { 2.0 * n - u } else { u }
}

/// Typical speed at progress `t`, in whole moves per unit of time, for the usual ease in and out.
pub fn speed(t: f32) -> f32 {
    1.7 * (4.0 * t * (1.0 - t)).max(0.0).powf(0.55)
}

/// Bilinear reads of a picture. Coordinates are in pixels with 0.5 at the centre of the first one.
#[derive(Clone, Copy)]
pub struct Tex<'a> {
    px: &'a [Px],
    w: usize,
    pub width: f32,
    pub height: f32,
}

impl<'a> Tex<'a> {
    pub fn new(f: &'a Frame) -> Self {
        assert!(f.width() * f.height() == f.pixels().len() && !f.pixels().is_empty());
        Tex { px: f.pixels(), w: f.width(), width: f.width() as f32, height: f.height() as f32 }
    }

    /// Edge pixels repeat outside.
    #[inline(always)]
    pub fn clamp(&self, x: f32, y: f32) -> V {
        let x = (x - 0.5).max(0.0).min(self.width - 1.0);
        let y = (y - 0.5).max(0.0).min(self.height - 1.0);
        let (xi, yi) = (x as usize, y as usize);
        let (fx, fy) = (x - xi as f32, y - yi as f32);
        let a = yi * self.w + xi;
        let right = (xi + 1 < self.w) as usize;
        let c = if ((yi + 1) as f32) < self.height { a + self.w } else { a };
        // SAFETY: xi < w and yi < h after the clamps above (NaN becomes 0), and the steps right and down stay inside.
        unsafe {
            let top = V::new(self.px.get_unchecked(a)).lerp(V::new(self.px.get_unchecked(a + right)), fx);
            let low = V::new(self.px.get_unchecked(c)).lerp(V::new(self.px.get_unchecked(c + right)), fx);
            top.lerp(low, fy)
        }
    }

    /// One reflection at each border, then repeated edges.
    #[inline(always)]
    pub fn bounce(&self, x: f32, y: f32) -> V {
        self.clamp(self.width - (self.width - x.abs()).abs(), self.height - (self.height - y.abs()).abs())
    }
}

wide! {
/// Half size by averaging 2x2 pixels. With `light` the input is working values and the output squared light.
pub fn half(src: &Frame, light: bool) -> Frame {
    let (w, h) = src.size();
    let mut out = Frame::raw(w.div_ceil(2), h.div_ceil(2));
    out.rows_mut().for_each(|(y, row)| {
        let (a, b) = (src.row(2 * y), src.row((2 * y + 1).min(h - 1)));
        for (x, o) in row.iter_mut().enumerate() {
            let (l, r) = (2 * x, (2 * x + 1).min(w - 1));
            let p = [V::new(&a[l]), V::new(&a[r]), V::new(&b[l]), V::new(&b[r])];
            let sum = if light { p[0].light() + p[1].light() + p[2].light() + p[3].light() } else { p[0] + p[1] + p[2] + p[3] };
            *o = (sum * 0.25).px();
        }
    });
    out
}
}

/// Halves `times` times in squared light. `times` must be at least 1.
pub fn shrink(src: &Frame, times: usize) -> Frame {
    let mut f = half(src, true);
    for _ in 1..times {
        f = half(&f, false);
    }
    f
}

/// Reads a small picture row by row at full size, bilinear.
pub struct Up<'a> {
    low: &'a Frame,
    cols: Vec<(u32, f32)>,
    k: f32,
    shift: f32,
}

impl<'a> Up<'a> {
    pub fn new(low: &'a Frame, width: usize, factor: usize) -> Self {
        Self::zoomed(low, (width, 0), factor, 1.0)
    }

    /// The same, drawn `zoom` times larger around the middle of a frame of `size`.
    pub fn zoomed(low: &'a Frame, size: (usize, usize), factor: usize, zoom: f32) -> Self {
        let k = 1.0 / factor as f32 / zoom;
        let shift = [size.0, size.1].map(|n| n as f32 * 0.5 * (1.0 / factor as f32 - k) - 0.5);
        let last = low.width() - 1;
        let cols = (0..size.0)
            .map(|x| {
                let u = ((x as f32 + 0.5) * k + shift[0]).clamp(0.0, last as f32);
                let i = (u as usize).min(last.saturating_sub(1));
                (i as u32, u - i as f32)
            })
            .collect();
        Up { low, cols, k, shift: shift[1] }
    }

    /// Fills `out` with row `y` of the large picture. `tmp` is scratch space.
    #[inline(always)]
    pub fn row(&self, y: usize, tmp: &mut Vec<Px>, out: &mut [Px]) {
        let last = self.low.height() - 1;
        let v = ((y as f32 + 0.5) * self.k + self.shift).clamp(0.0, last as f32);
        let i = v as usize;
        let f = v - i as f32;
        let (a, b) = (self.low.row(i), self.low.row((i + 1).min(last)));
        tmp.clear();
        tmp.extend(a.iter().zip(b).map(|(a, b)| V::new(a).lerp(V::new(b), f).px()));
        let tail = *tmp.last().unwrap();
        tmp.push(tail);
        for (o, &(i, f)) in out.iter_mut().zip(&self.cols) {
            let i = i as usize;
            *o = V::new(&tmp[i]).lerp(V::new(&tmp[i + 1]), f).px();
        }
    }
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Vec<Vec<Px>>> = const { std::cell::RefCell::new(vec![]) };
}

/// Lends row buffers that keep their memory between calls.
pub fn scratch<R>(f: impl FnOnce(&mut Vec<Px>, &mut Vec<Px>, &mut Vec<Px>) -> R) -> R {
    let take = || SCRATCH.with(|s| s.borrow_mut().pop()).unwrap_or_default();
    let (mut a, mut b, mut c) = (take(), take(), take());
    let r = f(&mut a, &mut b, &mut c);
    SCRATCH.with(|s| s.borrow_mut().extend([a, b, c]));
    r
}

wide! {
fn convolve(src: &Frame, kernel: &[f32]) -> Frame {
    let (w, h) = src.size();
    let r = kernel.len() - 1;
    let mut mid = Frame::raw(w, h);
    mid.rows_mut().for_each(|(y, row)| {
        scratch(|line, _, _| {
            let s = src.row(y);
            line.clear();
            line.extend(std::iter::repeat_n(s[0], r));
            line.extend_from_slice(s);
            line.extend(std::iter::repeat_n(s[w - 1], r));
            for (x, o) in row.iter_mut().enumerate() {
                let c = &line[x..x + 2 * r + 1];
                let mut a = V::new(&c[r]) * kernel[0];
                for i in 1..=r {
                    a += (V::new(&c[r - i]) + V::new(&c[r + i])) * kernel[i];
                }
                *o = a.px();
            }
        })
    });
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        for (o, s) in row.iter_mut().zip(mid.row(y)) {
            *o = (V::new(s) * kernel[0]).px();
        }
        for i in 1..=r {
            let (a, b) = (mid.row(y.saturating_sub(i)), mid.row((y + i).min(h - 1)));
            for ((o, a), b) in row.iter_mut().zip(a).zip(b) {
                *o = (V::new(o) + (V::new(a) + V::new(b)) * kernel[i]).px();
            }
        }
    });
    out
}
}

/// Gaussian blur at the size given.
pub fn gauss_here(src: &Frame, sigma: f32) -> Frame {
    if sigma < 0.2 {
        return src.clone();
    }
    let r = ((sigma * 2.8).ceil() as usize).max(1);
    let mut k: Vec<f32> = (0..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
    let sum = k[0] + 2.0 * k[1..].iter().sum::<f32>();
    k.iter_mut().for_each(|v| *v /= sum);
    convolve(src, &k)
}

/// A blurred picture kept small, and how many times smaller each side is.
pub struct Low {
    pub frame: Frame,
    pub factor: usize,
}

/// Gaussian blur in squared light. Wide blurs run on a smaller copy.
pub fn gauss(src: &Frame, sigma: f32) -> Low {
    let level = (sigma / 2.4).max(1.0).log2().ceil() as usize;
    let level = level.min((src.width().min(src.height()) as f32 / 12.0).max(1.0).log2() as usize);
    if level == 0 {
        let mut lit = Frame::raw(src.width(), src.height());
        lit.rows_mut().for_each(|(y, row)| row.iter_mut().zip(src.row(y)).for_each(|(o, p)| *o = V::new(p).light().px()));
        return Low { frame: gauss_here(&lit, sigma), factor: 1 };
    }
    let f = 1usize << level;
    let grown = ((f * f - 1) as f32) / 12.0 + (f * f) as f32 / 8.0;
    let left = (sigma * sigma - grown).max(0.0).sqrt() / f as f32;
    Low { frame: gauss_here(&shrink(src, level), left), factor: f }
}

wide! {
/// Blurs with a flat disc, like an open lens. Built from running sums, so the cost grows with the radius and not with its square.
pub fn disc_here(src: &Frame, radius: f32) -> Frame {
    let (w, h) = src.size();
    let r = radius.max(0.6);
    let n = r.floor() as i64;
    let spans: Vec<(i64, f32)> = (-n..=n).map(|dy| (dy, (r * r - (dy * dy) as f32).max(0.05).sqrt())).collect();
    let pad = n as usize + 3;
    let mut sums = Frame::raw(w + 2 * pad + 1, h);
    sums.rows_mut().for_each(|(y, row)| {
        let s = src.row(y);
        let mut a = V::zero();
        for (x, o) in row.iter_mut().enumerate() {
            *o = a.px();
            a += V::new(&s[(x.max(pad) - pad).min(w - 1)]);
        }
    });
    let area: f32 = spans.iter().map(|s| 2.0 * s.1).sum();
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        scratch(|acc, _, _| {
            acc.clear();
            acc.resize(w, [0.0; 4]);
            for &(dy, half) in &spans {
                let s = sums.row((y as i64 + dy).clamp(0, h as i64 - 1) as usize);
                let (a, b) = (0.5 - half, 0.5 + half);
                let (ai, bi) = (a.floor(), b.floor());
                let (af, bf) = (a - ai, b - bi);
                let left = &s[(pad as i64 + ai as i64) as usize..][..w + 1];
                let right = &s[(pad as i64 + bi as i64) as usize..][..w + 1];
                for (x, o) in acc.iter_mut().enumerate() {
                    let lo = V::new(&left[x]).lerp(V::new(&left[x + 1]), af);
                    let hi = V::new(&right[x]).lerp(V::new(&right[x + 1]), bf);
                    *o = (V::new(o) + hi - lo).px();
                }
            }
            for (o, a) in row.iter_mut().zip(acc.iter()) {
                *o = (V::new(a) * (1.0 / area)).px();
            }
        })
    });
    out
}
}

/// A plane move: `[a b; c d] p + [x, y]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aff {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub x: f64,
    pub y: f64,
}

impl Aff {
    /// Turns by `angle`, scales by `zoom` around `center`, then shifts.
    pub fn around(center: [f64; 2], angle: f64, zoom: f64, shift: [f64; 2]) -> Aff {
        let (s, c) = angle.sin_cos();
        let (a, b, cc, d) = (c * zoom, -s * zoom, s * zoom, c * zoom);
        Aff { a, b, c: cc, d, x: center[0] - a * center[0] - b * center[1] + shift[0], y: center[1] - cc * center[0] - d * center[1] + shift[1] }
    }

    pub fn at(&self, x: f64, y: f64) -> [f64; 2] {
        [self.a * x + self.b * y + self.x, self.c * x + self.d * y + self.y]
    }

    /// `self` first, then `next`.
    pub fn then(&self, next: &Aff) -> Aff {
        let [x, y] = next.at(self.x, self.y);
        Aff {
            a: next.a * self.a + next.b * self.c,
            b: next.a * self.b + next.b * self.d,
            c: next.c * self.a + next.d * self.c,
            d: next.c * self.b + next.d * self.d,
            x,
            y,
        }
    }

    pub fn inverse(&self) -> Aff {
        let k = 1.0 / (self.a * self.d - self.b * self.c);
        let (a, b, c, d) = (self.d * k, -self.b * k, -self.c * k, self.a * k);
        Aff { a, b, c, d, x: -(a * self.x + b * self.y), y: -(c * self.x + d * self.y) }
    }

    /// A part `s` of a turn, zoom and shift, moving at constant speed around the pivot of the whole move.
    pub fn part(&self, s: f64) -> Aff {
        let (zoom, angle) = ((self.a * self.a + self.c * self.c).sqrt(), self.c.atan2(self.a));
        let (zs, (sn, cs)) = (zoom.powf(s), (angle * s).sin_cos());
        let (a, c) = (zs * cs, zs * sn);
        let det = (1.0 - self.a).powi(2) + self.c * self.c;
        if det < 1e-14 {
            return Aff { a: 1.0, b: 0.0, c: 0.0, d: 1.0, x: self.x * s, y: self.y * s };
        }
        let (px, py) = (((1.0 - self.a) * self.x - self.c * self.y) / det, (self.c * self.x + (1.0 - self.a) * self.y) / det);
        Aff { a, b: -c, c, d: a, x: px - a * px + c * py, y: py - c * px - a * py }
    }

    /// Longest distance a corner of a `w` by `h` picture moves.
    pub fn reach(&self, w: f64, h: f64) -> f64 {
        [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)]
            .iter()
            .map(|&(x, y)| {
                let p = self.at(x, y);
                (p[0] - x).hypot(p[1] - y)
            })
            .fold(0.0, f64::max)
    }
}

/// How pictures repeat around the frame.
#[derive(Clone, Copy, PartialEq)]
pub enum Tiles {
    /// One picture and its mirror images on all sides.
    Mirror,
    /// The second picture sits next to the first one, this many places right and down. Mirror images surround the two.
    Beside(i32, i32),
}

impl Tiles {
    /// Which picture fills a place, and whether it is mirrored in x and y.
    #[inline(always)]
    fn at(self, i: i32, j: i32) -> (usize, bool, bool) {
        let odd = |n: i32| n & 1 != 0;
        match self {
            Tiles::Mirror => (0, odd(i), odd(j)),
            Tiles::Beside(dx, dy) => {
                let second = i * dx + j * dy > 0;
                let (i, j) = if second { (i - dx, j - dy) } else { (i, j) };
                (second as usize, odd(i), odd(j))
            }
        }
    }
}

/// A picture, or two side by side, seen by a moving camera.
pub struct Shot<'a> {
    base: Vec<&'a Frame>,
    sharp: Vec<Frame>,
    lit: Vec<Frame>,
    sharp_k: f32,
    lit_k: f32,
    tiles: Tiles,
    /// From screen to picture, in full size pixels.
    view: Aff,
    pub weight: f32,
}

impl<'a> Shot<'a> {
    pub fn new(pictures: &[&'a Frame], tiles: Tiles, view: Aff, weight: f32, draft: bool) -> Shot<'a> {
        let small = (view.a.hypot(view.c).max(1.0).log2() + 0.25) as usize;
        let small = small.min(5);
        let shrink_plain = |f: &Frame| (1..small).fold(half(f, false), |f, _| half(&f, false));
        let sharp = if small == 0 { vec![] } else { pictures.iter().map(|f| shrink_plain(f)).collect() };
        let depth = 1 + small + draft as usize;
        Shot {
            base: pictures.to_vec(),
            sharp,
            lit: pictures.iter().map(|f| shrink(f, depth)).collect(),
            sharp_k: 0.5f32.powi(small as i32),
            lit_k: 0.5f32.powi(depth as i32),
            tiles,
            view,
            weight,
        }
    }

    /// Adds what lies behind a run of screen points. `at` maps the run's pixel index to the screen: start and step.
    fn add(&self, small: bool, at: ([f64; 2], [f64; 2]), gain: f32, out: &mut [Px]) {
        let k = if small { self.lit_k } else { self.sharp_k };
        let v = &self.view;
        let p = v.at(at.0[0], at.0[1]).map(|n| n as f32 * k);
        let d = [(v.a * at.1[0] + v.b * at.1[1]) as f32 * k, (v.c * at.1[0] + v.d * at.1[1]) as f32 * k];
        let pick = |i: usize| Tex::new(if small { &self.lit[i] } else { self.sharp.get(i).unwrap_or(self.base[i]) });
        let last = self.base.len() - 1;
        let (w, h) = (self.base[0].width() as f32 * k, self.base[0].height() as f32 * k);
        run([pick(0), pick(last)], self.tiles, [w, h], p, d, gain, out);
    }
}

wide! {
/// Reads along a line through tiled pictures. Between two borders the coordinates are straight lines, so only the borders need thought.
fn run(tex: [Tex; 2], tiles: Tiles, size: [f32; 2], p: [f32; 2], d: [f32; 2], gain: f32, out: &mut [Px]) {
    let n = out.len();
    let gain = V::splat(gain);
    let mut x = 0;
    while x < n {
        let at = [p[0] + d[0] * x as f32, p[1] + d[1] * x as f32];
        // Look from just inside the next pixel, so a run that starts on a border picks the right side.
        let tile = [((at[0] + d[0] * 1e-3) / size[0]).floor(), ((at[1] + d[1] * 1e-3) / size[1]).floor()];
        let mut end = n;
        for c in 0..2 {
            if d[c].abs() > 1e-7 {
                let border = (tile[c] + (d[c] > 0.0) as u32 as f32) * size[c];
                let hit = (border - p[c]) / d[c];
                if hit < end as f32 {
                    end = (hit.ceil().max(0.0) as usize).max(x + 1);
                }
            }
        }
        let (which, fx, fy) = tiles.at(tile[0] as i32, tile[1] as i32);
        let fold = |c: usize, flip: bool| {
            let (a, k) = (p[c] - tile[c] * size[c], d[c]);
            if flip { (size[c] - a, -k) } else { (a, k) }
        };
        let ((u, du), (v, dv)) = (fold(0, fx), fold(1, fy));
        let t = &tex[which];
        for (i, o) in out[x..end.min(n)].iter_mut().enumerate() {
            let i = (x + i) as f32;
            *o = (V::new(o) + t.clamp(u + du * i, v + dv * i) * gain).px();
        }
        x = end;
    }
}
}

#[derive(Clone, Copy)]
pub struct Moving {
    pub size: (usize, usize),
    /// How the picture moves on screen while the shutter is open.
    pub shutter: Aff,
    /// Coarser blur, for playback.
    pub draft: bool,
}

/// Runs over a picture in small blocks. Turned views read memory across rows, and blocks keep those reads close together.
fn blocks(out: &mut Frame, f: impl Fn(usize, usize, &mut [Px]) + Sync) {
    const TALL: usize = 16;
    const WIDE: usize = 128;
    let w = out.width();
    out.pixels_mut().par_chunks_mut(w * TALL).enumerate().for_each(|(band, rows)| {
        for x in (0..w).step_by(WIDE) {
            for (j, row) in rows.chunks_exact_mut(w).enumerate() {
                f(x, band * TALL + j, &mut row[x..(x + WIDE).min(w)]);
            }
        }
    });
}

/// Draws shots that move while the shutter is open.
///
/// The blur runs at half size in a few passes, each one spreading the last, so a handful of reads act like a few hundred.
/// Pixels that barely move are drawn sharp at full size.
pub fn moving(m: Moving, shots: &[Shot]) -> Frame {
    let (w, h) = m.size;
    let reach = m.shutter.reach(w as f64, h as f64) as f32;
    let factor = if m.draft { 4 } else { 2 };
    let sharp = |x: usize, y: usize, tmp: &mut Vec<Px>, out: &mut Vec<Px>, n: usize| {
        out.clear();
        out.resize(n, [0.0; 4]);
        let at = ([x as f64 + 0.5, y as f64 + 0.5], [1.0, 0.0]);
        for s in shots {
            tmp.clear();
            tmp.resize(n, [0.0; 4]);
            s.add(false, at, 1.0, tmp);
            for (o, t) in out.iter_mut().zip(tmp.iter()) {
                *o = (V::new(o) + V::new(t).light() * s.weight).px();
            }
        }
    };
    let mut out = Frame::raw(w, h);
    if reach < 1.2 {
        blocks(&mut out, |x, y, row| {
            if let [one] = shots {
                row.fill([0.0; 4]);
                return one.add(false, ([x as f64 + 0.5, y as f64 + 0.5], [1.0, 0.0]), 1.0, row);
            }
            scratch(|tmp, line, _| {
                sharp(x, y, tmp, line, row.len());
                row.iter_mut().zip(line.iter()).for_each(|(o, l)| *o = V::new(l).unlight().px());
            })
        });
        return out;
    }
    let f = factor as f64;
    let (lw, lh) = (w.div_ceil(factor), h.div_ceil(factor));
    let want = (reach / factor as f32 / 1.6).clamp(3.0, if m.draft { 25.0 } else { 125.0 });
    let passes = if want <= 5.0 {
        1
    } else if want <= 25.0 {
        2
    } else {
        3
    };
    let taps = (want.powf(1.0 / passes as f32).ceil() as usize).max(2);
    // Offsets of one pass sit `step` apart around zero; each later pass fills the gaps of the one before.
    let offsets = |pass: usize| -> Vec<Aff> {
        let step = 1.0 / (taps as f64).powi(pass as i32 + 1);
        (0..taps).map(|i| m.shutter.part((i as f64 - (taps as f64 - 1.0) / 2.0) * step)).collect()
    };
    let mut low = Frame::raw(lw, lh);
    let first = offsets(0);
    blocks(&mut low, |x, y, row| {
        row.fill([0.0; 4]);
        for s in shots {
            for o in &first {
                let start = o.at((x as f64 + 0.5) * f, (y as f64 + 0.5) * f);
                s.add(true, (start, [o.a * f, o.c * f]), s.weight / taps as f32, row);
            }
        }
    });
    let scale = Aff { a: f, b: 0.0, c: 0.0, d: f, x: 0.0, y: 0.0 };
    for pass in 1..passes {
        let moves: Vec<Aff> = offsets(pass).iter().map(|s| scale.then(s).then(&scale.inverse())).collect();
        let mut next = Frame::raw(lw, lh);
        blocks(&mut next, |x, y, row| spread(&low, &moves, x, y, row));
        low = next;
    }
    const SHARP: f32 = 1.2;
    const SOFT: f32 = 5.0;
    let s = m.shutter;
    let (ax, bx, ay, by) = (s.a as f32 - 1.0, s.b as f32, s.c as f32, s.d as f32 - 1.0);
    let up = Up::new(&low, w, factor);
    out.rows_mut().for_each(|(y, row)| {
        scratch(|tmp, line, _| {
            up.row(y, tmp, row);
            for o in row.iter_mut() {
                *o = V::new(o).unlight().px();
            }
            // Movement of a point is linear in x, so its square is a parabola and the slow part of a row is one stretch.
            let fy = y as f32 + 0.5;
            let (cx, cy) = (bx * fy + s.x as f32, by * fy + s.y as f32);
            let (qa, qb, qc) = (ax * ax + ay * ay, ax * cx + ay * cy, cx * cx + cy * cy - SOFT * SOFT);
            let (from, to) = if qa < 1e-12 {
                if qc < 0.0 { (0.0, w as f32) } else { (0.0, 0.0) }
            } else {
                let det = qb * qb - qa * qc;
                if det <= 0.0 { (0.0, 0.0) } else { ((-qb - det.sqrt()) / qa, (-qb + det.sqrt()) / qa) }
            };
            let (from, to) = (from.clamp(0.0, w as f32) as usize, to.clamp(0.0, w as f32) as usize);
            if to <= from {
                return;
            }
            sharp(from, y, tmp, line, to - from);
            for (i, (o, l)) in row[from..to].iter_mut().zip(line.iter()).enumerate() {
                let fx = (from + i) as f32 + 0.5;
                let (dx, dy) = (ax * fx + cx, ay * fx + cy);
                let k = smooth(SHARP, SOFT, (dx * dx + dy * dy).sqrt());
                *o = V::new(l).unlight().lerp(V::new(o), k).px();
            }
        })
    });
    out
}

wide! {
fn spread(src: &Frame, moves: &[Aff], x: usize, y: usize, row: &mut [Px]) {
    let tex = Tex::new(src);
    let k = 1.0 / moves.len() as f32;
    row.fill([0.0; 4]);
    for m in moves {
        let p = m.at(x as f64 + 0.5, y as f64 + 0.5).map(|v| v as f32);
        let (dx, dy) = (m.a as f32, m.c as f32);
        for (i, o) in row.iter_mut().enumerate() {
            let i = i as f32;
            *o = (V::new(o) + tex.bounce(p[0] + dx * i, p[1] + dy * i) * k).px();
        }
    }
}
}

/// Where a spot on a strip of pictures comes from.
#[derive(Clone, Copy)]
pub struct Spot {
    /// Pixel index along the strip in the first and the second picture.
    pub a: u32,
    pub b: u32,
    /// Share of the second picture.
    pub k: f32,
}

/// Slides a strip of pictures past the frame with an open shutter. `spots` holds the strip from `-pad` on, one entry per pixel along the movement;
/// the window for screen pixel `i` runs from `start + i` for `length` pixels, counted from the first entry.
pub fn strip(from: &Frame, to: &Frame, vertical: bool, spots: &[Spot], start: f32, length: f32) -> Frame {
    if vertical { strip_v(from, to, spots, start, length) } else { strip_h(from, to, spots, start, length) }
}

/// Splits a window into a leading part, whole pixels and a trailing part: first index, weight, count, weight.
fn window(start: f32, length: f32) -> (usize, f32, usize, f32) {
    let first = start.floor();
    let lead = 1.0 - (start - first);
    if length <= lead {
        return (first as usize, length, 0, 0.0);
    }
    let rest = length - lead;
    let whole = rest.floor();
    (first as usize, lead, whole as usize, rest - whole)
}

wide! {
fn strip_h(from: &Frame, to: &Frame, spots: &[Spot], start: f32, length: f32) -> Frame {
    let (w, h) = from.size();
    let (i0, lead, whole, tail) = window(start, length);
    let k = 1.0 / length;
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        scratch(|line, _, _| {
            let (a, b) = (from.row(y), to.row(y));
            line.clear();
            line.extend(spots.iter().map(|s| {
                if s.k <= 0.0 { V::new(&a[s.a as usize]).light() }
                else if s.k >= 1.0 { V::new(&b[s.b as usize]).light() }
                else { V::new(&a[s.a as usize]).light().lerp(V::new(&b[s.b as usize]).light(), s.k) }.px()
            }));
            let mut sum = V::zero();
            for p in &line[i0 + 1..i0 + 1 + whole] {
                sum += V::new(p);
            }
            let (l, r) = (&line[i0..], &line[i0 + 1 + whole..]);
            for (x, o) in row.iter_mut().enumerate() {
                let next = V::new(&r[x]);
                *o = ((sum + V::new(&l[x]) * lead + next * tail) * k).unlight().px();
                sum = sum + next - V::new(&l[x + 1]);
            }
        })
    });
    out
}
}

wide! {
fn strip_v(from: &Frame, to: &Frame, spots: &[Spot], start: f32, length: f32) -> Frame {
    let (w, h) = from.size();
    let (i0, lead, whole, tail) = window(start, length);
    let k = 1.0 / length;
    // Every band starts with a full sum, so wide blurs use fewer bands.
    let bands = (rayon::current_num_threads() * if whole < 64 { 4 } else { 1 }).clamp(1, h);
    let tall = h.div_ceil(bands);
    let fetch = |i: usize, out: &mut Vec<Px>| {
        let s = spots[i];
        out.clear();
        if s.k <= 0.0 {
            out.extend(from.row(s.a as usize).iter().map(|p| V::new(p).light().px()));
        } else if s.k >= 1.0 {
            out.extend(to.row(s.b as usize).iter().map(|p| V::new(p).light().px()));
        } else {
            out.extend(from.row(s.a as usize).iter().zip(to.row(s.b as usize)).map(|(a, b)| V::new(a).light().lerp(V::new(b).light(), s.k).px()));
        }
    };
    let mut out = Frame::raw(w, h);
    out.pixels_mut().par_chunks_mut(tall * w).enumerate().for_each(|(band, rows)| {
        scratch(|sum, first, last| {
            let y0 = band * tall + i0;
            sum.clear();
            sum.resize(w, [0.0; 4]);
            for i in y0 + 1..y0 + 1 + whole {
                fetch(i, first);
                for (s, p) in sum.iter_mut().zip(first.iter()) {
                    *s = (V::new(s) + V::new(p)).px();
                }
            }
            fetch(y0, first);
            for (j, row) in rows.chunks_exact_mut(w).enumerate() {
                let y = y0 + j;
                fetch(y + 1 + whole, last);
                for x in 0..w {
                    row[x] = ((V::new(&sum[x]) + V::new(&first[x]) * lead + V::new(&last[x]) * tail) * k).unlight().px();
                }
                if whole == 0 {
                    std::mem::swap(first, last);
                    continue;
                }
                fetch(y + 1, first);
                for x in 0..w {
                    sum[x] = (V::new(&sum[x]) + V::new(&last[x]) - V::new(&first[x])).px();
                }
            }
        })
    });
    out
}
}

#[inline(always)]
pub fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// A repeatable random number from 0 to 1.
#[inline(always)]
pub fn rnd(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth gradient noise, about -1 to 1. The third coordinate animates it.
#[inline(always)]
pub fn noise(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let (x0, y0, z0) = (floor(x), floor(y), floor(z));
    let (fx, fy, fz) = (x - x0, y - y0, z - z0);
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v, w) = (fade(fx), fade(fy), fade(fz));
    let (xi, yi, zi) = (x0 as i32, y0 as i32, z0 as i32);
    let dot = |dx: i32, dy: i32, dz: i32| {
        let h = hash(xi + dx, yi + dy, seed.wrapping_add((zi + dz) as u32 & 0xffff));
        let (px, py, pz) = (fx - dx as f32, fy - dy as f32, fz - dz as f32);
        let (gx, gy, gz) = ((h & 1023) as f32 - 511.5, ((h >> 10) & 1023) as f32 - 511.5, ((h >> 20) & 1023) as f32 - 511.5);
        (gx * px + gy * py + gz * pz) * (1.0 / 511.5)
    };
    let plane = |dz: i32| {
        let a = lerp(dot(0, 0, dz), dot(1, 0, dz), u);
        let b = lerp(dot(0, 1, dz), dot(1, 1, dz), u);
        lerp(a, b, v)
    };
    lerp(plane(0), plane(1), w) * 1.2
}

/// Several layers of [`noise`], each finer and weaker. About -1 to 1.
#[inline(always)]
pub fn fbm(x: f32, y: f32, z: f32, layers: usize, seed: u32) -> f32 {
    let (mut sum, mut k, mut f) = (0.0, 0.55, 1.0);
    for i in 0..layers {
        sum += noise(x * f + i as f32 * 17.3, y * f - i as f32 * 9.1, z * (1.0 + i as f32 * 0.4), seed.wrapping_add(i as u32 * 101)) * k;
        k *= 0.5;
        f *= 2.03;
    }
    sum
}

/// A small grid of numbers read back smoothly at full size, so mattes cut from it have clean edges.
pub struct Field {
    w: usize,
    h: usize,
    data: Vec<f32>,
    cols: Vec<(u32, [f32; 4])>,
    k: f32,
}

fn spline(f: f32) -> [f32; 4] {
    let g = 1.0 - f;
    [g * g * g / 6.0, (3.0 * f * f * f - 6.0 * f * f + 4.0) / 6.0, (3.0 * g * g * g - 6.0 * g * g + 4.0) / 6.0, f * f * f / 6.0]
}

impl Field {
    /// `f` gets positions in full size pixels.
    pub fn new(width: usize, height: usize, step: usize, f: impl Fn(f32, f32) -> f32 + Sync) -> Field {
        let k = 1.0 / step as f32;
        let (w, h) = (width.div_ceil(step) + 3, height.div_ceil(step) + 3);
        let mut data = vec![0.0; w * h];
        data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                *o = f((x as f32 - 0.5) * step as f32, (y as f32 - 0.5) * step as f32);
            }
        });
        let cols = (0..width)
            .map(|x| {
                let u = (x as f32 + 0.5) * k + 0.5;
                let i = (u as usize).clamp(1, w - 3);
                (i as u32 - 1, spline(u - i as f32))
            })
            .collect();
        Field { w, h, data, cols, k }
    }

    /// Fills `out` with row `y` at full size.
    #[inline(always)]
    pub fn row(&self, y: usize, tmp: &mut Vec<f32>, out: &mut [f32]) {
        let v = (y as f32 + 0.5) * self.k + 0.5;
        let i = (v as usize).clamp(1, self.h - 3);
        let s = spline(v - i as f32);
        let r = |j: usize| &self.data[(i - 1 + j) * self.w..(i + j) * self.w];
        tmp.clear();
        tmp.extend(r(0).iter().zip(r(1)).zip(r(2).iter().zip(r(3))).map(|((a, b), (c, d))| a * s[0] + b * s[1] + c * s[2] + d * s[3]));
        for (o, (i, k)) in out.iter_mut().zip(&self.cols) {
            let t = &tmp[*i as usize..*i as usize + 4];
            *o = t[0] * k[0] + t[1] * k[1] + t[2] * k[2] + t[3] * k[3];
        }
    }

    /// Values as they are, for statistics.
    pub fn values(&self) -> &[f32] {
        &self.data
    }
}

/// Mixes two pictures by a weight per pixel. `fill` writes how much of `to` shows in a row.
pub fn matte(from: &Frame, to: &Frame, fill: impl Fn(usize, &mut [f32]) + Sync) -> Frame {
    let (w, h) = from.size();
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each_init(
        || vec![0.0f32; w],
        |m, (y, row)| {
            fill(y, m);
            mix_row(row, from.row(y), to.row(y), m);
        },
    );
    out
}

wide! {
fn mix_row(out: &mut [Px], a: &[Px], b: &[Px], m: &[f32]) {
    for (((o, a), b), k) in out.iter_mut().zip(a).zip(b).zip(m) {
        *o = V::new(a).lerp(V::new(b), *k).px();
    }
}
}

/// The brightest value the pictures may reach. 1 for normal pictures, more when highlights go beyond white.
pub fn ceiling(from: &Frame, to: &Frame) -> f32 {
    let step = (from.pixels().len() / 20_000).max(1);
    let top = |f: &Frame| f.pixels().iter().step_by(step).fold(0.0f32, |m, p| m.max(p[0]).max(p[1]).max(p[2]));
    let m = top(from).max(top(to));
    if m > 1.02 { m.max(1.94) } else { 1.0 }
}

/// Adds light to squared light without passing the ceiling. `light` runs from 0 to 1 per channel with 0 alpha, so the picture's own alpha stays.
#[inline(always)]
pub fn lit(v: V, light: V, top: f32) -> V {
    v + light * (v.alpha() * (top * top) - v).max(V::zero())
}

/// Light from a colour and a strength, ready for [`lit`]. Strong light bleaches to white, as on film.
#[inline(always)]
pub fn glow(color: [f32; 3], strength: f32) -> [f32; 4] {
    let f = |c: f32| 1.0 - (-(c * c + 0.02) * strength).exp();
    [f(color[0]), f(color[1]), f(color[2]), 0.0]
}

/// One line of the frame across the movement, for pictures that slide without blur.
#[derive(Clone, Copy)]
pub struct Slat {
    /// Position in each picture, in pixels along the movement. Mirrored outside.
    pub a: f32,
    pub b: f32,
    /// Share of the second picture and brightness of both.
    pub k: f32,
    pub shade_a: f32,
    pub shade_b: f32,
}

wide! {
/// Draws a frame from a table with one entry per pixel along x, or along y when `vertical`.
pub fn slats(from: &Frame, to: &Frame, vertical: bool, table: &[Slat]) -> Frame {
    let (w, h) = from.size();
    let n = if vertical { h } else { w };
    let split = |v: f32| {
        let u = (mirror(v, n as f32) - 0.5).clamp(0.0, (n - 1) as f32);
        let i = (u as usize).min(n.saturating_sub(2));
        (i, (i + 1).min(n - 1), u - i as f32)
    };
    let ready: Vec<_> = table
        .iter()
        .map(|s| {
            let tint = |k: f32, v: f32| V::new(&[k * v, k * v, k * v, k]);
            (split(s.a), split(s.b), tint(1.0 - s.k, s.shade_a), tint(s.k, s.shade_b), s.k)
        })
        .collect();
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        if vertical {
            let (a, b, ka, kb, k) = ready[y];
            let read = |f: &Frame, s: (usize, usize, f32), x: usize| V::new(&f.pixels()[s.0 * w + x]).lerp(V::new(&f.pixels()[s.1 * w + x]), s.2);
            for (x, o) in row.iter_mut().enumerate() {
                *o = if k <= 0.0 { read(from, a, x) * ka } else if k >= 1.0 { read(to, b, x) * kb } else { read(from, a, x) * ka + read(to, b, x) * kb }.px();
            }
        } else {
            let (fa, fb) = (from.row(y), to.row(y));
            let read = |f: &[Px], s: (usize, usize, f32)| V::new(&f[s.0]).lerp(V::new(&f[s.1]), s.2);
            for (o, &(a, b, ka, kb, k)) in row.iter_mut().zip(&ready) {
                *o = if k <= 0.0 { read(fa, a) * ka } else if k >= 1.0 { read(fb, b) * kb } else { read(fa, a) * ka + read(fb, b) * kb }.px();
            }
        }
    });
    out
}
}

/// Turn around a point, 0 to 1, clockwise from the top. Good to about a hundredth of a degree.
#[inline(always)]
pub fn turn(dx: f32, dy: f32) -> f32 {
    let (ax, ay) = (dx.abs(), dy.abs());
    let (lo, hi) = (ax.min(ay), ax.max(ay).max(1e-9));
    let z = lo / hi;
    let z2 = z * z;
    let a = z * (0.99997726 + z2 * (-0.33262347 + z2 * (0.19354346 + z2 * (-0.11643287 + z2 * (0.05265332 - z2 * 0.01172120)))));
    // Angle from the vertical axis within a quarter.
    let a = if ax > ay { PI / 2.0 - a } else { a };
    let a = if dy > 0.0 { PI - a } else { a };
    (if dx < 0.0 { TAU - a } else { a }) / TAU
}
