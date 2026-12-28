//! Shared tools: buffers, noise, fast maths, sampling and warping.

use super::EffectContext;
use super::simd::V;
use parking_lot::Mutex;
use rayon::prelude::*;
use vv_frame::{Frame, Px};

/// Largest whole number not above `x`. The library call is slow on the baseline x86-64 target.
#[inline(always)]
pub fn fl(x: f32) -> i32 {
    let i = x as i32;
    i - ((i as f32) > x) as i32
}

#[inline(always)]
pub fn fract(x: f32) -> f32 {
    x - fl(x) as f32
}

#[inline(always)]
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline(always)]
pub fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

/// Straight line from 0 at `a` to 1 at `b`. A step when they meet.
#[inline(always)]
pub fn ramp(a: f32, b: f32, x: f32) -> f32 {
    let d = b - a;
    if d.abs() < 1e-6 { (x >= a) as i32 as f32 } else { ((x - a) / d).clamp(0.0, 1.0) }
}

#[inline(always)]
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ramp(a, b, x);
    t * t * (3.0 - 2.0 * t)
}

/// Sine of a number of turns. Error below 2e-4.
#[inline(always)]
pub fn sin_turns(t: f32) -> f32 {
    let t = t - 0.25;
    let f = t - fl(t) as f32 - 0.5;
    // Cosine from the folded quarter keeps the polynomial short.
    let x = (f.abs() - 0.25) * std::f32::consts::TAU;
    let x2 = x * x;
    x * (1.0 + x2 * (-0.166_666_55 + x2 * (0.008_332_9 + x2 * -0.000_195_2)))
}

#[inline(always)]
pub fn cos_turns(t: f32) -> f32 {
    sin_turns(t + 0.25)
}

/// Sine and cosine of an angle in radians.
#[inline(always)]
pub fn sin_cos(a: f32) -> (f32, f32) {
    let t = a * (1.0 / std::f32::consts::TAU);
    (sin_turns(t), cos_turns(t))
}

/// `e` to the power of `x`, within a few parts in a hundred thousand.
#[inline(always)]
pub fn exp(x: f32) -> f32 {
    let y = (x * std::f32::consts::LOG2_E).clamp(-126.0, 126.0);
    let i = fl(y);
    let f = y - i as f32 - 0.5;
    let m = 1.414_213_6 * (1.0 + f * (0.693_147_2 + f * (0.240_226_5 + f * (0.055_504_1 + f * (0.009_618 + f * 0.001_333_4)))));
    m * f32::from_bits(((i + 127) as u32) << 23)
}

/// Direction of a vector in turns, -0.5 to 0.5. 0 points right, a quarter points down.
#[inline(always)]
pub fn turn_of(y: f32, x: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let (lo, hi) = if ax < ay { (ax, ay) } else { (ay, ax) };
    if hi < 1e-20 {
        return 0.0;
    }
    let t = lo / hi;
    let q = t * t;
    let a = t
        * (0.999_999_3
            + q * (-0.333_298_56
                + q * (0.199_465_36 + q * (-0.139_085_33 + q * (0.096_420_04 + q * (-0.055_909_886 + q * (0.021_861_23 + q * -0.004_054_058)))))));
    let a = a * (1.0 / std::f32::consts::TAU);
    let a = if ax < ay { 0.25 - a } else { a };
    let a = if x < 0.0 { 0.5 - a } else { a };
    if y < 0.0 { -a } else { a }
}

#[inline(always)]
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

#[inline(always)]
pub fn hash3(x: i32, y: i32, s: u32) -> u32 {
    hash((x as u32).wrapping_mul(0x9e37_79b1) ^ hash((y as u32).wrapping_mul(0x85eb_ca77) ^ s))
}

/// 0 up to 1.
#[inline(always)]
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// A repeatable number from 0 to 1 for a key and a seed.
#[inline(always)]
pub fn rnd(x: i32, y: i32, s: u32) -> f32 {
    unit(hash3(x, y, s))
}

/// Mixes a salt with the seed that somebody picked, or with one of the clip's own.
pub fn seed(cx: &EffectContext, salt: u32) -> u32 {
    let user = if cx.params.def.param("seed").is_some() { cx.params.num("seed") } else { 0.0 };
    let own = if cx.params.map.contains_key("seed") { 0 } else { cx.seed };
    hash(own ^ hash((user * 16.0) as i32 as u32 ^ salt.wrapping_mul(0x9e37_79b1)))
}

#[inline(always)]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Smooth noise along a line, about -1 to 1.
pub fn noise1(x: f32, s: u32) -> f32 {
    let i = fl(x);
    let f = x - i as f32;
    let g = |k: i32| rnd(i + k, 0, s) * 2.0 - 1.0;
    mix(g(0) * f, g(1) * (f - 1.0), fade(f)) * 2.0
}

/// Two octaves of `noise1`, for hand movement.
pub fn wander(x: f32, s: u32) -> f32 {
    noise1(x, s) * 0.75 + noise1(x * 2.13 + 7.7, s ^ 0x55) * 0.4
}

/// Gradient noise in three dimensions, about -1 to 1.
pub fn noise3(x: f32, y: f32, z: f32, s: u32) -> f32 {
    let (xi, yi, zi) = (fl(x), fl(y), fl(z));
    let (fx, fy, fz) = (x - xi as f32, y - yi as f32, z - zi as f32);
    let (u, v, w) = (fade(fx), fade(fy), fade(fz));
    let mut p = [0.0f32; 2];
    for (dz, p) in p.iter_mut().enumerate() {
        let zs = hash(s ^ (zi.wrapping_add(dz as i32) as u32).wrapping_mul(0xc2b2_ae3d));
        let g = |dx: i32, dy: i32| {
            let h = hash3(xi.wrapping_add(dx), yi.wrapping_add(dy), zs);
            let (a, b, c) = (fx - dx as f32, fy - dy as f32, fz - dz as f32);
            let (p, q) = match (h >> 4) % 12 {
                0..=3 => (a, b),
                4..=7 => (a, c),
                _ => (b, c),
            };
            (if h & 1 == 0 { p } else { -p }) + (if h & 2 == 0 { q } else { -q })
        };
        *p = mix(mix(g(0, 0), g(1, 0), u), mix(g(0, 1), g(1, 1), u), v);
    }
    mix(p[0], p[1], w)
}

/// Layers of `noise3`, each finer and weaker, about -1 to 1.
pub fn fbm(x: f32, y: f32, z: f32, octaves: usize, s: u32) -> f32 {
    let (mut sum, mut k, mut total, mut f) = (0.0, 0.5, 0.0, 1.0);
    for i in 0..octaves {
        sum += noise3(x * f + i as f32 * 17.3, y * f - i as f32 * 9.1, z * (1.0 + i as f32 * 0.35), s.wrapping_add(i as u32 * 101)) * k;
        total += k;
        k *= 0.5;
        f *= 2.03;
    }
    sum / total * 1.4
}

static POOL: Mutex<Vec<Vec<f32>>> = Mutex::new(Vec::new());
const POOL_FLOATS: usize = 64 << 20;

/// A picture with `N` floats per pixel. Memory is reused.
pub struct Buf<const N: usize> {
    pub w: usize,
    pub h: usize,
    v: Vec<f32>,
}

pub type Plane = Buf<1>;

impl<const N: usize> Buf<N> {
    /// Contents are unspecified.
    pub fn raw(w: usize, h: usize) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        let len = w * h * N;
        let mut v = {
            let mut p = POOL.lock();
            match p.iter().position(|v| v.capacity() >= len && v.capacity() <= len * 2) {
                Some(i) => p.swap_remove(i),
                None => vec![],
            }
        };
        if v.capacity() < len {
            v = vec![0.0; len];
        }
        v.resize(len, 0.0);
        Buf { w, h, v }
    }

    pub fn from_fn(w: usize, h: usize, f: impl Fn(usize, usize) -> [f32; N] + Sync) -> Self {
        let mut b = Self::raw(w, h);
        b.rows().for_each(|(y, r)| r.iter_mut().enumerate().for_each(|(x, p)| *p = f(x, y)));
        b
    }

    pub fn flat(&self) -> &[f32] {
        &self.v
    }

    pub fn flat_mut(&mut self) -> &mut [f32] {
        &mut self.v
    }

    pub fn px(&self) -> &[[f32; N]] {
        self.v.as_chunks::<N>().0
    }

    pub fn px_mut(&mut self) -> &mut [[f32; N]] {
        self.v.as_chunks_mut::<N>().0
    }

    pub fn row(&self, y: usize) -> &[[f32; N]] {
        &self.px()[y * self.w..(y + 1) * self.w]
    }

    pub fn rows(&mut self) -> impl IndexedParallelIterator<Item = (usize, &mut [[f32; N]])> {
        let w = self.w;
        self.px_mut().par_chunks_mut(w).enumerate()
    }

    #[inline(always)]
    pub fn clamped(&self, x: i32, y: i32) -> [f32; N] {
        self.px()[y.clamp(0, self.h as i32 - 1) as usize * self.w + x.clamp(0, self.w as i32 - 1) as usize]
    }

    /// Bilinear, edges repeat, 0.5 is the centre of the first pixel.
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> [f32; N] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (xi, yi) = (fl(x), fl(y));
        let (fx, fy) = (x - xi as f32, y - yi as f32);
        let (a, b, c, d) = (self.clamped(xi, yi), self.clamped(xi + 1, yi), self.clamped(xi, yi + 1), self.clamped(xi + 1, yi + 1));
        std::array::from_fn(|i| mix(mix(a[i], b[i], fx), mix(c[i], d[i], fx), fy))
    }
}

impl<const N: usize> Drop for Buf<N> {
    fn drop(&mut self) {
        let v = std::mem::take(&mut self.v);
        if v.capacity() < 4096 || v.capacity() > POOL_FLOATS / 2 {
            return;
        }
        let mut p = POOL.lock();
        let mut total: usize = p.iter().map(|v| v.capacity()).sum();
        while total + v.capacity() > POOL_FLOATS && !p.is_empty() {
            total -= p.remove(0).capacity();
        }
        p.push(v);
    }
}

impl Plane {
    #[inline(always)]
    pub fn line(&self, y: usize) -> &[f32] {
        &self.v[y * self.w..(y + 1) * self.w]
    }

    pub fn lines(&mut self) -> impl IndexedParallelIterator<Item = (usize, &mut [f32])> {
        self.v.par_chunks_mut(self.w).enumerate()
    }

    pub fn map(&mut self, f: impl Fn(f32) -> f32 + Sync) {
        self.v.par_chunks_mut(1 << 13).for_each(|c| c.iter_mut().for_each(|v| *v = f(*v)));
    }

    pub fn of(f: &Frame, pick: impl Fn(Px) -> f32 + Sync) -> Plane {
        let mut p = Plane::raw(f.width(), f.height());
        p.lines().for_each(|(y, r)| r.iter_mut().zip(f.row(y)).for_each(|(o, p)| *o = pick(*p)));
        p
    }
}

/// Where the real picture sits inside a frame that may carry extra margin.
#[derive(Clone, Copy)]
pub struct Geo {
    /// Left and top of the picture.
    pub m: f32,
    /// Size of the picture without margin.
    pub iw: f32,
    pub ih: f32,
}

impl Geo {
    pub fn new(f: &Frame, cx: &EffectContext) -> Geo {
        let (w, h) = (f.width() as f32, f.height() as f32);
        let m = cx.margin as f32;
        if m * 2.0 + 1.0 > w.min(h) { Geo { m: 0.0, iw: w, ih: h } } else { Geo { m, iw: w - 2.0 * m, ih: h - 2.0 * m } }
    }

    /// A 0 to 1 point in output pixels.
    pub fn pt(&self, p: [f32; 2]) -> [f32; 2] {
        [self.m + p[0] * self.iw, self.m + p[1] * self.ih]
    }

    /// The shorter side, the measure for round shapes.
    pub fn short(&self) -> f32 {
        self.iw.min(self.ih)
    }
}

/// What lies beyond the edge of a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Clear,
    Repeat,
    Mirror,
}

#[inline(always)]
fn fold(x: f32, w: f32) -> f32 {
    if x >= 0.0 && x <= w {
        return x;
    }
    let p = x / (2.0 * w);
    let p = (p - fl(p.clamp(-1e9, 1e9)) as f32) * 2.0 * w;
    if p > w { 2.0 * w - p } else { p }
}

#[inline(always)]
pub fn bilinear(px: &[Px], w: usize, h: usize, x: f32, y: f32) -> V {
    let (x, y) = (x - 0.5, y - 0.5);
    let (xi, yi) = (fl(x), fl(y));
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (a, b, c, d) = if xi >= 0 && yi >= 0 && (xi as usize) + 1 < w && (yi as usize) + 1 < h {
        let i = yi as usize * w + xi as usize;
        let (top, low) = (&px[i..i + 2], &px[i + w..i + w + 2]);
        (V::of(&top[0]), V::of(&top[1]), V::of(&low[0]), V::of(&low[1]))
    } else {
        let g = |dx: i32, dy: i32| V::of(&px[(yi + dy).clamp(0, h as i32 - 1) as usize * w + (xi + dx).clamp(0, w as i32 - 1) as usize]);
        (g(0, 0), g(1, 0), g(0, 1), g(1, 1))
    };
    a.mix(b, fx).mix(c.mix(d, fx), fy)
}

#[inline(always)]
fn catmull(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
}

/// Catmull-Rom sample, for warps that must stay sharp.
#[inline(always)]
pub fn bicubic(px: &[Px], w: usize, h: usize, x: f32, y: f32) -> V {
    let (x, y) = (x - 0.5, y - 0.5);
    let (xi, yi) = (fl(x), fl(y));
    let (wx, wy) = (catmull(x - xi as f32), catmull(y - yi as f32));
    let mut o = V::n(0.0);
    if xi >= 1 && yi >= 1 && (xi as usize) + 2 < w && (yi as usize) + 2 < h {
        let mut i = (yi as usize - 1) * w + xi as usize - 1;
        for ky in wy {
            let r = &px[i..i + 4];
            o += (V::of(&r[0]) * wx[0] + V::of(&r[1]) * wx[1] + V::of(&r[2]) * wx[2] + V::of(&r[3]) * wx[3]) * ky;
            i += w;
        }
    } else {
        for (j, ky) in wy.iter().enumerate() {
            let r = (yi - 1 + j as i32).clamp(0, h as i32 - 1) as usize * w;
            for (i, kx) in wx.iter().enumerate() {
                o += V::of(&px[r + (xi - 1 + i as i32).clamp(0, w as i32 - 1) as usize]) * (kx * ky);
            }
        }
    }
    let o = o.max(V::n(0.0));
    if o.px()[3] > 1.0 { o.with_alpha(V::n(1.0)) } else { o }
}

/// Moves pixels. `map` gives the source position in pixels for an output position.
/// Areas that shrink are averaged so they do not shimmer.
pub fn warp(src: &Frame, edge: Edge, sharp: bool, map: impl Fn(f32, f32) -> (f32, f32) + Sync) -> Frame {
    let (w, h) = src.size();
    let (wf, hf) = (w as f32, h as f32);
    const CELL: usize = 16;
    // How many source pixels one output pixel covers, per cell.
    let stretch = |x: f32, y: f32| {
        let (a, b, c) = (map(x, y), map(x + 1.0, y), map(x, y + 1.0));
        let l = |p: (f32, f32)| ((p.0 - a.0) * (p.0 - a.0) + (p.1 - a.1) * (p.1 - a.1)).sqrt();
        let s = l(b).max(l(c));
        if s.is_finite() { s } else { 1.0 }
    };
    let cells = Plane::from_fn(w.div_ceil(CELL), h.div_ceil(CELL), |x, y| [stretch((x * CELL + CELL / 2) as f32, (y * CELL + CELL / 2) as f32)]);
    let most = cells.flat().iter().fold(0.0f32, |a, b| a.max(*b));
    let small: Vec<Frame> = {
        let mut v: Vec<Frame> = vec![];
        let mut s = most;
        while s > 3.0 && v.len() < 4 {
            let last = v.last().unwrap_or(src);
            v.push(last.resized(last.width().div_ceil(2), last.height().div_ceil(2)));
            s /= 2.0;
        }
        v
    };
    let place = |x: f32, y: f32| -> (f32, f32, f32) {
        match edge {
            // A map can point far away to leave a pixel empty.
            Edge::Repeat => (x, y, (x > -1e5) as i32 as f32),
            Edge::Mirror => (fold(x, wf), fold(y, hf), 1.0),
            Edge::Clear => {
                let k = (x + 0.5).min(wf - x + 0.5).clamp(0.0, 1.0) * (y + 0.5).min(hf - y + 0.5).clamp(0.0, 1.0);
                (x, y, k)
            }
        }
    };
    let sane = |p: (f32, f32)| (if p.0.is_finite() { p.0.clamp(-1e7, 1e7) } else { -1e4 }, if p.1.is_finite() { p.1.clamp(-1e7, 1e7) } else { -1e4 });
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each(|(y, row)| {
        let yf = y as f32 + 0.5;
        for (cx, part) in row.chunks_mut(CELL).enumerate() {
            let s = cells.line(y / CELL)[cx];
            if s <= 1.5 {
                for (i, p) in part.iter_mut().enumerate() {
                    let q = sane(map((cx * CELL + i) as f32 + 0.5, yf));
                    let (sx, sy, k) = place(q.0, q.1);
                    let v = if k <= 0.0 {
                        V::n(0.0)
                    } else if (sx - (cx * CELL + i) as f32 - 0.5).abs() + (sy - yf).abs() < 1e-3 {
                        // Parts that stay in place are copied.
                        V::of(&src.row(y)[cx * CELL + i])
                    } else if sharp {
                        bicubic(src.pixels(), w, h, sx, sy)
                    } else {
                        bilinear(src.pixels(), w, h, sx, sy)
                    };
                    *p = if k >= 1.0 { v.px() } else { (v * k).px() };
                }
                continue;
            }
            let mut level = 0;
            let mut left = s;
            while left > 3.0 && level < small.len() {
                left /= 2.0;
                level += 1;
            }
            let from = if level == 0 { src } else { &small[level - 1] };
            let (lw, lh) = from.size();
            let (kx, ky) = (lw as f32 / wf, lh as f32 / hf);
            let n = (left.ceil() as usize).clamp(2, 4);
            let share = 1.0 / (n * n) as f32;
            for (i, p) in part.iter_mut().enumerate() {
                let mut sum = V::n(0.0);
                for a in 0..n * n {
                    let ox = ((a % n) as f32 + 0.5) / n as f32;
                    let oy = ((a / n) as f32 + 0.5) / n as f32;
                    let q = sane(map((cx * CELL + i) as f32 + ox, y as f32 + oy));
                    let (sx, sy, k) = place(q.0, q.1);
                    if k > 0.0 {
                        sum += bilinear(from.pixels(), lw, lh, sx * kx, sy * ky) * k;
                    }
                }
                *p = (sum * share).px();
            }
        }
    });
    out
}

/// Runs `f` on every pixel with its position, in parallel.
pub fn paint(f: &mut Frame, go: impl Fn(usize, usize, &mut Px) + Sync) {
    f.rows_mut().for_each(|(y, row)| row.iter_mut().enumerate().for_each(|(x, p)| go(x, y, p)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_maths() {
        for i in -3000..3000 {
            let t = i as f32 / 700.0;
            assert!((sin_turns(t) - (t * std::f32::consts::TAU).sin()).abs() < 2e-4, "{t} {}", sin_turns(t));
            assert!((cos_turns(t) - (t * std::f32::consts::TAU).cos()).abs() < 2e-4);
            assert_eq!(fl(t), t.floor() as i32);
        }
        for i in 0..2000 {
            let a = i as f32 / 2000.0 * 6.2 - 3.1;
            assert!((turn_of(a.sin() * 5.0, a.cos() * 5.0) * std::f32::consts::TAU - a).abs() < 3e-6, "{a}");
            let e = a * 7.0;
            assert!((exp(e) / e.exp() - 1.0).abs() < 4e-5, "{e} {}", exp(e));
        }
        assert_eq!(fold(-3.0, 10.0), 3.0);
        assert!((fold(12.0, 10.0) - 8.0).abs() < 1e-4);
        assert!((fold(23.0, 10.0) - 3.0).abs() < 1e-4);
    }

    #[test]
    fn noise_is_smooth_centred_and_bounded() {
        let (mut sum, mut top) = (0.0, 0.0f32);
        for i in 0..20000 {
            let x = i as f32 * 0.071;
            let v = noise3(x, x * 0.37, 2.5, 9);
            assert!((v - noise3(x + 1e-3, x * 0.37, 2.5, 9)).abs() < 0.02);
            sum += v;
            top = top.max(v.abs());
        }
        assert!((sum / 20000.0f32).abs() < 0.03 && top > 0.5 && top < 1.3);
    }

    #[test]
    fn identity_warp_changes_nothing() {
        let f = Frame::from_fn(50, 40, |x, y| [rnd(x as i32, y as i32, 1), 0.5, 0.2, 1.0]);
        for sharp in [false, true] {
            let g = warp(&f, Edge::Mirror, sharp, |x, y| (x, y));
            assert!(f.pixels().iter().zip(g.pixels()).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5));
        }
    }
}
