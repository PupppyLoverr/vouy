//! Building blocks for the synthesiser: noise, oscillators, filters, reverb, limiting and loudness.

use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

/// Stereo frames.
pub type Buf = Vec<[f32; 2]>;

pub fn silence(n: usize) -> Buf {
    vec![[0.0; 2]; n]
}

pub fn db(v: f64) -> f32 {
    10f64.powf(v / 20.0) as f32
}

pub fn midi(p: f64) -> f64 {
    440.0 * ((p - 69.0) / 12.0).exp2()
}

/// 0 to 1 with soft ends.
pub fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Moves between two frequencies along an even musical path.
pub fn glide(a: f64, b: f64, t: f64) -> f64 {
    a * (b / a).powf(t.clamp(0.0, 1.0))
}

/// Small repeatable random numbers.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03);
        r.next();
        r.next();
        r
    }

    /// An independent stream, so that adding sounds to one part does not change the others.
    pub fn fork(&self, salt: u64) -> Rng {
        Rng::new(self.0 ^ salt.wrapping_mul(0xA24B_AED4_963E_E407))
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0 to 1.
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// -1 to 1.
    pub fn bi(&mut self) -> f64 {
        self.f() * 2.0 - 1.0
    }

    /// Bell-shaped around 0, kept within three times `s`.
    pub fn bell(&mut self, s: f64) -> f64 {
        let g = (0..6).map(|_| self.f()).sum::<f64>() - 3.0;
        (g * 1.414 * s).clamp(-3.0 * s, 3.0 * s)
    }

    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }

    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

pub fn white(n: usize, rng: &mut Rng) -> Vec<f32> {
    let mut s = rng.next() | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 40) as f32 / 8_388_608.0 - 1.0
        })
        .collect()
}

/// Equal energy in every octave.
pub fn pink(n: usize, rng: &mut Rng) -> Vec<f32> {
    let mut b = [0f32; 7];
    let mut v = white(n, rng);
    for x in &mut v {
        let w = *x;
        b[0] = 0.99886 * b[0] + w * 0.0555179;
        b[1] = 0.99332 * b[1] + w * 0.0750759;
        b[2] = 0.96900 * b[2] + w * 0.1538520;
        b[3] = 0.86650 * b[3] + w * 0.3104856;
        b[4] = 0.55000 * b[4] + w * 0.5329522;
        b[5] = -0.7616 * b[5] - w * 0.0168980;
        *x = (b.iter().sum::<f32>() + w * 0.5362) * 0.16;
        b[6] = w * 0.115926;
    }
    v
}

/// Two unrelated noises as left and right.
pub fn wide(mut make: impl FnMut(&mut Rng) -> Vec<f32>, rng: &mut Rng) -> Buf {
    let (l, r) = (make(rng), make(rng));
    l.into_iter().zip(r).map(|(l, r)| [l, r]).collect()
}

/// A slowly wandering value between -1 and 1. Smooth, never periodic.
#[derive(Clone)]
pub struct Drift {
    seed: u32,
}

impl Drift {
    pub fn new(rng: &mut Rng) -> Self {
        Drift { seed: rng.next() as u32 }
    }

    pub fn at(&self, x: f64) -> f64 {
        vv_core::expr::noise(x, self.seed)
    }
}

/// Drops values so small that processors slow down on them. They would otherwise fill every silence.
#[inline]
fn tidy(v: f32) -> f32 {
    if v.abs() < 1e-18 { 0.0 } else { v }
}

/// A state variable filter that stays stable while its frequency moves.
#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
    z1: [f32; 2],
    z2: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Low,
    Band,
    High,
}

impl Svf {
    pub fn new(freq: f64, q: f64, rate: u32) -> Self {
        let mut s = Svf::default();
        s.tune(freq, q, rate);
        s
    }

    pub fn tune(&mut self, freq: f64, q: f64, rate: u32) {
        let g = (PI * (freq / rate as f64).clamp(0.0002, 0.49)).tan();
        let k = 1.0 / q.max(0.05);
        let a1 = 1.0 / (1.0 + g * (g + k));
        self.k = k as f32;
        self.a1 = a1 as f32;
        self.a2 = (g * a1) as f32;
        self.a3 = (g * g * a1) as f32;
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2], mode: Mode) -> [f32; 2] {
        let mut out = [0.0; 2];
        for c in 0..2 {
            let v3 = x[c] - self.z2[c];
            let v1 = self.a1 * self.z1[c] + self.a2 * v3;
            let v2 = self.z2[c] + self.a2 * self.z1[c] + self.a3 * v3;
            self.z1[c] = tidy(2.0 * v1 - self.z1[c]);
            self.z2[c] = tidy(2.0 * v2 - self.z2[c]);
            out[c] = match mode {
                Mode::Low => v2,
                Mode::Band => v1 * self.k,
                Mode::High => x[c] - self.k * v1 - v2,
            };
        }
        out
    }
}

const STEP: usize = 16;

/// Filters with a frequency and width that move. `f` gets seconds and returns both.
pub fn sweep(b: &mut Buf, rate: u32, mode: Mode, f: impl Fn(f64) -> (f64, f64)) {
    let (fr, q) = f(0.0);
    let mut s = Svf::new(fr, q, rate);
    for (i, part) in b.chunks_mut(STEP).enumerate() {
        let (fr, q) = f((i * STEP) as f64 / rate as f64);
        s.tune(fr, q, rate);
        for x in part {
            *x = s.tick(*x, mode);
        }
    }
}

pub fn low_pass(b: &mut Buf, rate: u32, freq: f64) {
    let mut a = Svf::new(freq, 0.541, rate);
    let mut c = Svf::new(freq, 1.307, rate);
    b.iter_mut().for_each(|x| *x = c.tick(a.tick(*x, Mode::Low), Mode::Low));
}

pub fn high_pass(b: &mut Buf, rate: u32, freq: f64) {
    let mut a = Svf::new(freq, 0.541, rate);
    let mut c = Svf::new(freq, 1.307, rate);
    b.iter_mut().for_each(|x| *x = c.tick(a.tick(*x, Mode::High), Mode::High));
}

/// One 12 dB step, gentler on the phase than [`high_pass`].
pub fn high_pass_soft(b: &mut Buf, rate: u32, freq: f64) {
    let mut a = Svf::new(freq, 0.707, rate);
    b.iter_mut().for_each(|x| *x = a.tick(*x, Mode::High));
}

pub fn band_pass(b: &mut Buf, rate: u32, freq: f64, q: f64) {
    let mut a = Svf::new(freq, q, rate);
    b.iter_mut().for_each(|x| *x = a.tick(*x, Mode::Band));
}

/// Second order equaliser section, in double precision for low frequencies.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    c: [f64; 5],
    z: [[f64; 2]; 2],
}

impl Biquad {
    pub fn raw(b: [f64; 3], a: [f64; 3]) -> Self {
        Biquad { c: [b[0] / a[0], b[1] / a[0], b[2] / a[0], a[1] / a[0], a[2] / a[0]], z: [[0.0; 2]; 2] }
    }

    pub fn bell(freq: f64, gain: f64, q: f64, rate: u32) -> Self {
        let (a, w) = (10f64.powf(gain / 40.0), TAU * (freq / rate as f64).min(0.45));
        let al = w.sin() / (2.0 * q);
        Self::raw([1.0 + al * a, -2.0 * w.cos(), 1.0 - al * a], [1.0 + al / a, -2.0 * w.cos(), 1.0 - al / a])
    }

    pub fn shelf(freq: f64, gain: f64, high: bool, rate: u32) -> Self {
        let (a, w) = (10f64.powf(gain / 40.0), TAU * (freq / rate as f64).min(0.45));
        let c = if high { -w.cos() } else { w.cos() };
        let s = 2.0 * a.sqrt() * w.sin() / 2.0 * 2f64.sqrt();
        let flip = if high { -1.0 } else { 1.0 };
        Self::raw(
            [a * ((a + 1.0) - (a - 1.0) * c + s), flip * 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - s)],
            [(a + 1.0) + (a - 1.0) * c + s, flip * -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - s],
        )
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut out = [0.0; 2];
        for i in 0..2 {
            let v = x[i] as f64;
            let y = self.c[0] * v + self.z[i][0];
            let (a, b) = (self.c[1] * v - self.c[3] * y + self.z[i][1], self.c[2] * v - self.c[4] * y);
            self.z[i] = if a.abs() + b.abs() < 1e-18 { [0.0; 2] } else { [a, b] };
            out[i] = y as f32;
        }
        out
    }

    pub fn run(mut self, b: &mut Buf) {
        b.iter_mut().for_each(|x| *x = self.tick(*x));
    }
}

/// Single cycle waves with fewer harmonics for higher notes, so nothing folds back.
pub struct Wave {
    levels: Vec<Vec<f32>>,
}

const TABLE: usize = 2048;

impl Wave {
    /// `amp(n)` is the size of harmonic `n`.
    pub fn new(amp: impl Fn(usize) -> f64) -> Self {
        let levels = (0..11)
            .map(|l| {
                let top = (TABLE / 3) >> l;
                let mut t = vec![0f64; TABLE];
                for n in 1..=top.max(1) {
                    let a = amp(n);
                    if a.abs() < 1e-6 {
                        continue;
                    }
                    let (mut re, mut im) = (0.0f64, a);
                    let (s, c) = (TAU * n as f64 / TABLE as f64).sin_cos();
                    for v in t.iter_mut() {
                        *v += re;
                        (re, im) = (re * c + im * s, im * c - re * s);
                    }
                }
                let mut t: Vec<f32> = t.into_iter().map(|v| v as f32).collect();
                t.push(t[0]);
                t
            })
            .collect();
        Wave { levels }
    }

    pub fn saw() -> &'static Wave {
        static W: OnceLock<Wave> = OnceLock::new();
        W.get_or_init(|| Wave::new(|n| 0.55 / n as f64))
    }

    pub fn square() -> &'static Wave {
        static W: OnceLock<Wave> = OnceLock::new();
        W.get_or_init(|| Wave::new(|n| if n % 2 == 1 { 0.8 / n as f64 } else { 0.0 }))
    }

    pub fn triangle() -> &'static Wave {
        static W: OnceLock<Wave> = OnceLock::new();
        W.get_or_init(|| Wave::new(|n| if n % 2 == 1 { 0.8 / (n * n) as f64 * if n % 4 == 1 { 1.0 } else { -1.0 } } else { 0.0 }))
    }

    /// A bowed string: full, with a slow fall of the upper harmonics.
    pub fn bow() -> &'static Wave {
        static W: OnceLock<Wave> = OnceLock::new();
        W.get_or_init(|| Wave::new(|n| 0.6 / (n as f64).powf(1.12) * [1.0, 0.92, 1.05, 0.8, 0.95, 0.7, 0.85][n % 7]))
    }

    /// The table to use when the phase moves `step` cycles per sample.
    pub fn level(&self, step: f64) -> &[f32] {
        let l = (step * TABLE as f64 * 0.72).max(1.0).log2().ceil() as usize;
        &self.levels[l.min(self.levels.len() - 1)]
    }
}

#[inline]
pub fn look(t: &[f32], phase: f64) -> f32 {
    let x = phase * TABLE as f64;
    let i = x as usize & (TABLE - 1);
    let f = (x - x.floor()) as f32;
    t[i] + (t[i + 1] - t[i]) * f
}

/// One decaying sine.
#[derive(Clone, Copy, Debug)]
pub struct Mode1 {
    pub freq: f64,
    pub amp: f64,
    /// Seconds to fall by 60 dB.
    pub t60: f64,
    /// -1 to 1.
    pub pan: f64,
}

/// Adds decaying sines. Pairs at the same place in the list keep independent phases, so near-equal pitches beat.
pub fn modes(out: &mut Buf, rate: u32, list: &[Mode1], attack: f64, rng: &mut Rng) {
    let nyq = rate as f64 * 0.46;
    let att = (attack * rate as f64).max(8.0);
    for m in list.iter().filter(|m| m.freq < nyq && m.freq > 8.0 && m.amp.abs() > 1e-6) {
        let r = 10f64.powf(-3.0 / (m.t60.max(0.004) * rate as f64));
        let (s, c) = (TAU * m.freq / rate as f64).sin_cos();
        let ph = rng.range(-0.5, 0.5);
        let a = (m.pan.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
        let (gl, gr) = ((a.cos() * 1.414) as f32, (a.sin() * 1.414) as f32);
        // Stop once the partial is far below hearing.
        let end = ((m.t60 * 1.35 * rate as f64) as usize).min(out.len());
        let fade = 256.min(end) as f64;
        // Eight neighbouring samples turn together, each by eight steps at a time.
        let (mut re, mut im) = ([0f32; 8], [0f32; 8]);
        let (mut x, mut y) = (m.amp * ph.cos(), m.amp * ph.sin());
        let (mut rx, mut ry) = (1.0f64, 0.0f64);
        for k in 0..8 {
            (re[k], im[k]) = (x as f32, y as f32);
            (x, y) = (r * (x * c - y * s), r * (x * s + y * c));
            (rx, ry) = (r * (rx * c - ry * s), r * (rx * s + ry * c));
        }
        let (rx, ry) = (rx as f32, ry as f32);
        for (i, part) in out[..end].chunks_mut(8).enumerate() {
            let mut v = im;
            let at = (i * 8) as f64;
            if at < att || (end as f64) - at < fade + 8.0 {
                for (k, v) in v.iter_mut().enumerate() {
                    let at = at + k as f64;
                    let up = if at < att { 0.5 - 0.5 * (PI * at / att).cos() } else { 1.0 };
                    *v *= (up * ((end as f64 - at) / fade).clamp(0.0, 1.0)) as f32;
                }
            }
            for (o, v) in part.iter_mut().zip(v) {
                o[0] += v * gl;
                o[1] += v * gr;
            }
            for k in 0..8 {
                (re[k], im[k]) = (re[k] * rx - im[k] * ry, re[k] * ry + im[k] * rx);
            }
        }
    }
}

/// In-place complex transform. Length must be a power of two. Interleaved real and imaginary parts.
pub fn fft(d: &mut [[f32; 2]], inverse: bool) {
    let n = d.len();
    debug_assert!(n.is_power_of_two());
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            d.swap(i, j);
        }
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let tw: Vec<[f32; 2]> = (0..n / 2)
        .map(|i| {
            let (s, c) = (sign * TAU * i as f64 / n as f64).sin_cos();
            [c as f32, s as f32]
        })
        .collect();
    let mut len = 2;
    while len <= n {
        let (half, step) = (len / 2, n / len);
        for block in d.chunks_exact_mut(len) {
            let (a, b) = block.split_at_mut(half);
            for i in 0..half {
                let w = tw[i * step];
                let t = [b[i][0] * w[0] - b[i][1] * w[1], b[i][0] * w[1] + b[i][1] * w[0]];
                b[i] = [a[i][0] - t[0], a[i][1] - t[1]];
                a[i] = [a[i][0] + t[0], a[i][1] + t[1]];
            }
        }
        len *= 2;
    }
    if inverse {
        let g = 1.0 / n as f32;
        d.iter_mut().for_each(|x| *x = [x[0] * g, x[1] * g]);
    }
}

/// The sound of a space.
#[derive(Clone, Copy, Debug)]
pub struct Space {
    /// Seconds to fall by 60 dB in the middle of the range.
    pub decay: f64,
    /// Decay of lows and highs against the middle.
    pub low: f64,
    pub high: f64,
    pub predelay: f64,
    /// Seconds until the tail is dense. Larger rooms take longer.
    pub build: f64,
    /// Level of the first reflections against the tail.
    pub early: f64,
}

impl Space {
    pub const HALL: Space = Space { decay: 2.6, low: 1.15, high: 0.42, predelay: 0.024, build: 0.05, early: 0.5 };
    pub const CATHEDRAL: Space = Space { decay: 5.0, low: 1.2, high: 0.36, predelay: 0.035, build: 0.09, early: 0.35 };
    pub const ROOM: Space = Space { decay: 0.55, low: 0.9, high: 0.6, predelay: 0.004, build: 0.008, early: 0.9 };
    pub const PLATE: Space = Space { decay: 1.5, low: 0.75, high: 0.65, predelay: 0.01, build: 0.006, early: 0.2 };

    /// Impulse response with unit energy per side.
    fn response(&self, rate: u32, seed: u64) -> Buf {
        let mut rng = Rng::new(seed ^ 0x5EED_0F_A_4A11);
        let sr = rate as f64;
        let n = ((self.predelay + self.decay * 1.15f64.max(self.low)) * sr) as usize;
        let pre = (self.predelay * sr) as usize;
        let mut out = silence(n);
        // Bands of noise that fade at their own speed, as air and walls take the highs first.
        let edges = [0.0, 180.0, 500.0, 1400.0, 3500.0, 8000.0, 20000.0];
        let times = [self.low, lerp(1.0, self.low, 0.6), 1.0, lerp(1.0, self.high, 0.4), lerp(1.0, self.high, 0.8), self.high * 0.75];
        for (b, t) in times.iter().enumerate() {
            let mut band = wide(|r| white(n - pre, r), &mut rng);
            if edges[b] > 0.0 {
                high_pass_soft(&mut band, rate, edges[b]);
            }
            if b + 1 < times.len() {
                let mut s = Svf::new(edges[b + 1], 0.707, rate);
                band.iter_mut().for_each(|x| *x = s.tick(*x, Mode::Low));
            }
            let r = 10f64.powf(-3.0 / (self.decay * t * sr)) as f32;
            let grow = (self.build * sr).max(1.0) as f32;
            let mut g = 1.0f32;
            for (i, x) in band.iter().enumerate() {
                let up = 1.0 - (-(i as f32) / grow).exp();
                out[pre + i][0] += x[0] * g * up;
                out[pre + i][1] += x[1] * g * up;
                g *= r;
            }
        }
        let tail = out.iter().map(|x| (x[0] * x[0]) as f64).sum::<f64>().sqrt().max(1e-9);
        let mut refl = silence(n);
        for i in 0..14 {
            let t = self.predelay * 0.6 + self.build * (0.15 + 1.6 * (i as f64 + rng.f()) / 14.0);
            let g = self.early * tail * 0.42 * (0.86f64).powi(i) * if rng.chance(0.5) { 1.0 } else { -1.0 };
            let p = rng.bi() * 0.9;
            let at = (t * sr) as usize;
            if at < n {
                refl[at][0] += (g * (1.0 - p.max(0.0))) as f32;
                refl[(at + rng.below(20)).min(n - 1)][1] += (g * (1.0 + p.min(0.0))) as f32;
            }
        }
        low_pass(&mut refl, rate, 6500.0);
        out.iter_mut().zip(&refl).for_each(|(o, r)| *o = [o[0] + r[0], o[1] + r[1]]);
        high_pass_soft(&mut out, rate, 40.0);
        for c in 0..2 {
            let e = out.iter().map(|x| (x[c] * x[c]) as f64).sum::<f64>().sqrt().max(1e-9) as f32;
            out.iter_mut().for_each(|x| x[c] /= e);
        }
        out
    }
}

/// The reverberated sound only, as long as `len`. A little of each side reaches the other.
pub fn reverb(input: &Buf, rate: u32, space: Space, seed: u64, len: usize) -> Buf {
    let ir = space.response(rate, seed);
    let size = (ir.len() * 2).next_power_of_two().max(1 << 12);
    let hop = size - ir.len();
    let split = |x: &[[f32; 2]], k: usize| -> ([f32; 2], [f32; 2]) {
        let (a, b) = (x[k], x[(size - k) & (size - 1)]);
        ([(a[0] + b[0]) * 0.5, (a[1] - b[1]) * 0.5], [(a[1] + b[1]) * 0.5, (b[0] - a[0]) * 0.5])
    };
    let mut h = ir.clone();
    h.resize(size, [0.0; 2]);
    fft(&mut h, false);
    let starts: Vec<usize> = (0..input.len().min(len)).step_by(hop).collect();
    let mul = |a: [f32; 2], b: [f32; 2]| [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]];
    let one = |start: &usize| -> Buf {
        let mut x = vec![[0f32; 2]; size];
        for (o, i) in x.iter_mut().zip(&input[*start..(*start + hop).min(input.len())]) {
            *o = [i[0] * 0.86 + i[1] * 0.14, i[1] * 0.86 + i[0] * 0.14];
        }
        fft(&mut x, false);
        let mut y = vec![[0f32; 2]; size];
        for (k, o) in y.iter_mut().enumerate() {
            let ((xl, xr), (hl, hr)) = (split(&x, k), split(&h, k));
            let (l, r) = (mul(xl, hl), mul(xr, hr));
            *o = [l[0] - r[1], l[1] + r[0]];
        }
        fft(&mut y, true);
        y
    };
    use rayon::prelude::*;
    let mut out = silence(len);
    for group in starts.chunks(4) {
        let done: Vec<Buf> = group.par_iter().map(one).collect();
        for (s, y) in group.iter().zip(done) {
            mix_at(&mut out, &y, *s as i64, 1.0);
        }
    }
    out
}

/// Adds `src` to `out` starting at `at`. Parts outside are left out.
pub fn mix_at(out: &mut [[f32; 2]], src: &[[f32; 2]], at: i64, gain: f32) {
    let skip = (-at).max(0) as usize;
    let at = at.max(0) as usize;
    if at >= out.len() || skip >= src.len() {
        return;
    }
    for (o, s) in out[at..].iter_mut().zip(&src[skip..]) {
        o[0] += s[0] * gain;
        o[1] += s[1] * gain;
    }
}

/// Adds a wet copy in place. `wet` is the energy of the tail against the dry sound.
pub fn add_reverb(b: &mut Buf, rate: u32, space: Space, wet: f64, seed: u64) {
    let r = reverb(b, rate, space, seed, b.len());
    b.iter_mut().zip(r).for_each(|(o, w)| *o = [o[0] + w[0] * wet as f32, o[1] + w[1] * wet as f32]);
}

/// Echoes that cross between the sides and lose their highs.
pub fn echo(input: &Buf, rate: u32, seconds: f64, feedback: f64, tone: f64) -> Buf {
    let d = ((seconds * rate as f64) as usize).max(1);
    let mut line = silence(d);
    let mut lp = Svf::new(tone, 0.6, rate);
    let mut hp = Svf::new(220.0, 0.6, rate);
    let fb = feedback as f32;
    input
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let y = line[i % d];
            let f = hp.tick(lp.tick([y[1] * fb, y[0] * fb], Mode::Low), Mode::High);
            line[i % d] = [x[0] * 0.8 + x[1] * 0.2 + f[0], x[1] * 0.25 + f[1]];
            y
        })
        .collect()
}

/// Soft clipping that keeps quiet sound as it is.
#[inline]
pub fn warm(x: f32) -> f32 {
    x.tanh()
}

/// Tape-like drive. Level stays about the same for loud sound.
pub fn saturate(b: &mut Buf, rate: u32, drive: f64, bias: f64) {
    let (d, o) = (drive as f32, bias as f32);
    let (base, make) = (o.tanh(), 1.0 / d.tanh().max(d.min(0.3)).max(0.05));
    b.iter_mut().for_each(|x| *x = x.map(|v| ((v * d + o).tanh() - base) * make));
    if bias != 0.0 {
        high_pass_soft(b, rate, 18.0);
    }
}

pub fn gain(b: &mut Buf, f: impl Fn(f64) -> f64, rate: u32) {
    let mut last = f(0.0) as f32;
    for (i, part) in b.chunks_mut(STEP).enumerate() {
        let next = f(((i + 1) * STEP) as f64 / rate as f64) as f32;
        let d = (next - last) / STEP as f32;
        for x in part {
            last += d;
            *x = [x[0] * last, x[1] * last];
        }
        last = next;
    }
}

/// Moves the sound across the field. `f` gives -1 to 1.
pub fn pan(b: &mut Buf, f: impl Fn(f64) -> f64, rate: u32) {
    for (i, part) in b.chunks_mut(STEP).enumerate() {
        let a = (f((i * STEP) as f64 / rate as f64).clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
        let (l, r) = ((a.cos() * 1.414) as f32, (a.sin() * 1.414) as f32);
        for x in part {
            *x = [x[0] * l, x[1] * r];
        }
    }
}

/// 0 is mono, 1 leaves the sound, 2 doubles the sides.
pub fn width(b: &mut Buf, w: f64) {
    let w = w as f32;
    b.iter_mut().for_each(|x| {
        let (m, s) = ((x[0] + x[1]) * 0.5, (x[0] - x[1]) * 0.5 * w);
        *x = [m + s, m - s];
    });
}

/// Folds everything under `freq` to the middle, so the lows stay solid.
pub fn mono_lows(b: &mut Buf, rate: u32, freq: f64) {
    let mut s = Svf::new(freq, 0.6, rate);
    b.iter_mut().for_each(|x| {
        let (m, d) = ((x[0] + x[1]) * 0.5, (x[0] - x[1]) * 0.5);
        let d = s.tick([d, 0.0], Mode::High)[0];
        *x = [m + d, m - d];
    });
}

pub fn peak(b: &[[f32; 2]]) -> f32 {
    b.iter().fold(0.0, |m, x| m.max(x[0].abs()).max(x[1].abs()))
}

pub fn fade_edges(b: &mut Buf, rate: u32, head: f64, tail: f64) {
    let n = b.len();
    let (h, t) = (((head * rate as f64) as usize).min(n / 2), ((tail * rate as f64) as usize).min(n / 2));
    for i in 0..h {
        let g = smooth(i as f64 / h as f64) as f32;
        b[i] = [b[i][0] * g, b[i][1] * g];
    }
    for i in 0..t {
        let g = smooth(i as f64 / t as f64) as f32;
        b[n - 1 - i] = [b[n - 1 - i][0] * g, b[n - 1 - i][1] * g];
    }
}

/// The two filters of ITU-R BS.1770 for any sample rate.
fn k_weighting(rate: u32) -> [Biquad; 2] {
    let sr = rate as f64;
    let (f, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let (k, vh) = ((PI * f / sr).tan(), 10f64.powf(g / 20.0));
    let vb = vh.powf(0.4996667741545416);
    let a =
        Biquad::raw([vh + vb * k / q + k * k, 2.0 * (k * k - vh), vh - vb * k / q + k * k], [1.0 + k / q + k * k, 2.0 * (k * k - 1.0), 1.0 - k / q + k * k]);
    let (f, q) = (38.13547087602444, 0.5003270373238773);
    let k = (PI * f / sr).tan();
    let d = 1.0 + k / q + k * k;
    [a, Biquad { c: [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / d, (1.0 - k / q + k * k) / d], z: [[0.0; 2]; 2] }]
}

/// Weighted power of steps of 0.1 s.
pub fn power_steps(b: &[[f32; 2]], rate: u32) -> Vec<f64> {
    use rayon::prelude::*;
    let step = (rate / 10).max(1) as usize;
    // Blocks overlap by a run-in that settles the filters.
    b.par_chunks(step * 50)
        .enumerate()
        .flat_map_iter(|(i, part)| {
            let [mut s, mut h] = k_weighting(rate);
            let from = (i * step * 50).saturating_sub(step * 3);
            b[from..i * step * 50].iter().for_each(|x| {
                h.tick(s.tick(*x));
            });
            part.chunks(step)
                .map(|c| {
                    c.iter()
                        .map(|x| {
                            let y = h.tick(s.tick(*x));
                            (y[0] * y[0] + y[1] * y[1]) as f64
                        })
                        .sum::<f64>()
                        / step as f64
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Integrated loudness in LUFS, gated as in ITU-R BS.1770.
pub fn lufs(b: &[[f32; 2]], rate: u32) -> f64 {
    gated(&power_steps(b, rate), 10.0)
}

pub fn gated(steps: &[f64], gate: f64) -> f64 {
    let lu = |p: f64| -0.691 + 10.0 * p.max(1e-12).log10();
    let blocks: Vec<f64> = if steps.len() < 4 {
        vec![steps.iter().sum::<f64>() / steps.len().max(1) as f64]
    } else {
        steps.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect()
    };
    let mean = |v: &[f64]| if v.is_empty() { 1e-12 } else { v.iter().sum::<f64>() / v.len() as f64 };
    let loud: Vec<f64> = blocks.into_iter().filter(|p| lu(*p) > -70.0).collect();
    let floor = lu(mean(&loud)) - gate;
    lu(mean(&loud.iter().copied().filter(|p| lu(*p) > floor).collect::<Vec<_>>()))
}

const OVER: [[f32; 12]; 4] = [
    [
        0.0017089844,
        0.010986328,
        -0.019653320,
        0.033203125,
        -0.059448242,
        0.13732910,
        0.97216797,
        -0.10229492,
        0.047607422,
        -0.026611328,
        0.014892578,
        -0.0083007812,
    ],
    [
        -0.029174805,
        0.029296875,
        -0.051757812,
        0.089111328,
        -0.16650391,
        0.46508789,
        0.77978516,
        -0.20031738,
        0.10156250,
        -0.058227539,
        0.033081055,
        -0.018920898,
    ],
    [
        -0.018920898,
        0.033081055,
        -0.058227539,
        0.10156250,
        -0.20031738,
        0.77978516,
        0.46508789,
        -0.16650391,
        0.089111328,
        -0.051757812,
        0.029296875,
        -0.029174805,
    ],
    [
        -0.0083007812,
        0.014892578,
        -0.026611328,
        0.047607422,
        -0.10229492,
        0.97216797,
        0.13732910,
        -0.059448242,
        0.033203125,
        -0.019653320,
        0.010986328,
        0.0017089844,
    ],
];

/// Highest value between samples around each frame, from four times oversampling.
fn true_peaks(b: &[[f32; 2]]) -> Vec<f32> {
    use rayon::prelude::*;
    (0..b.len())
        .into_par_iter()
        .with_min_len(4096)
        .map(|i| {
            let mut m = b[i][0].abs().max(b[i][1].abs());
            if m > 0.2 && i >= 6 && i + 6 <= b.len() {
                let w = &b[i - 6..i + 6];
                for f in &OVER {
                    let (mut l, mut r) = (0f32, 0f32);
                    for (x, c) in w.iter().zip(f) {
                        l += x[0] * c;
                        r += x[1] * c;
                    }
                    m = m.max(l.abs()).max(r.abs());
                }
            }
            m
        })
        .collect()
}

#[cfg(test)]
pub fn true_peak(b: &[[f32; 2]]) -> f64 {
    20.0 * (true_peaks(b).into_iter().fold(0f32, f32::max).max(1e-9) as f64).log10()
}

/// Looks ahead and turns down just enough to stay under the ceiling, with a smooth gain.
pub fn limit(b: &mut Buf, rate: u32, ceiling: f64, release: f64) {
    let ceil = db(ceiling);
    let look = (rate as f64 * 0.004) as usize;
    let need: Vec<f32> = true_peaks(b).into_iter().map(|p| if p > ceil { ceil / p } else { 1.0 }).collect();
    if need.iter().all(|g| *g >= 1.0) {
        return;
    }
    let n = need.len();
    // Lowest gain within `look` frames on both sides, by a sliding window.
    let mut q = std::collections::VecDeque::<usize>::new();
    let mut low = vec![1f32; n];
    for i in 0..n + look {
        if i < n {
            while q.back().is_some_and(|j| need[*j] >= need[i]) {
                q.pop_back();
            }
            q.push_back(i);
        }
        if i >= look {
            let c = i - look;
            while q.front().is_some_and(|j| j + look < c) {
                q.pop_front();
            }
            low[c] = q.front().map_or(1.0, |j| need[*j]);
        }
    }
    let up = (1.0 - (-1.0 / (release * rate as f64)).exp()) as f32;
    let mut g = 1f32;
    for v in &mut low {
        g = if *v < g { *v } else { g + (*v - g) * up };
        *v = g;
    }
    // A moving average over the same window turns the steps into ramps that end in time.
    let span = look + 1;
    let mut sum = low[0] as f64 * span as f64;
    for i in 0..n {
        let new = low[(i + look / 2).min(n - 1)] as f64;
        let old = if i + look / 2 >= span { low[i + look / 2 - span] } else { low[0] } as f64;
        sum += new - old;
        let g = (sum / span as f64) as f32;
        b[i] = [b[i][0] * g, b[i][1] * g];
    }
}

/// Slow, gentle levelling of the whole mix.
pub fn glue(b: &mut Buf, rate: u32, threshold: f64, ratio: f64, attack: f64, release: f64) {
    let co = |t: f64| (1.0 - (-1.0 / (t * rate as f64 / 8.0)).exp()) as f32;
    let (at, re) = (co(attack), co(release));
    let mut hp = Svf::new(110.0, 0.6, rate);
    let (mut env, mut g) = (0f32, 1f32);
    for part in b.chunks_mut(8) {
        let mut p = 0f32;
        for x in part.iter() {
            let y = hp.tick(*x, Mode::High);
            p += y[0] * y[0] + y[1] * y[1];
        }
        p /= part.len() as f32;
        env += (p - env) * if p > env { at } else { re };
        let over = (10.0 * (env as f64).max(1e-12).log10() - threshold).max(0.0);
        // Soft knee of 6 dB.
        let soft = if over < 6.0 { over * over / 12.0 } else { over - 3.0 };
        let want = db(-soft * (1.0 - 1.0 / ratio));
        for x in part {
            g += (want - g) * 0.05;
            *x = [x[0] * g, x[1] * g];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(f: f64, secs: f64, amp: f64) -> Buf {
        (0..(secs * 48000.0) as usize).map(|i| [((TAU * f * i as f64 / 48000.0).sin() * amp) as f32; 2]).collect()
    }

    #[test]
    fn fft_round_trip() {
        let mut r = Rng::new(3);
        let a: Vec<[f32; 2]> = (0..1024).map(|_| [r.bi() as f32, r.bi() as f32]).collect();
        let mut b = a.clone();
        fft(&mut b, false);
        fft(&mut b, true);
        assert!(a.iter().zip(&b).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5));
    }

    #[test]
    fn loudness_of_a_reference_tone() {
        // A 997 Hz sine at -20 dBFS on both sides reads -20.0 + 3.01 - 3.01 LUFS.
        let l = lufs(&tone(997.0, 5.0, 0.1), 48000);
        assert!((l + 20.0).abs() < 0.1, "{l}");
        let l = lufs(&tone(100.0, 5.0, 0.1), 44100);
        assert!((-22.5..-20.5).contains(&l), "{l}");
    }

    #[test]
    fn limiter_holds_the_true_peak() {
        let mut b = tone(11025.0, 0.5, 1.3);
        for (i, x) in b.iter_mut().enumerate() {
            if i % 7000 < 300 {
                *x = [x[0] * 2.0, x[1] * 0.5];
            }
        }
        limit(&mut b, 48000, -1.0, 0.08);
        assert!(true_peak(&b) < -0.95, "{}", true_peak(&b));
    }

    #[test]
    fn waves_do_not_fold_back() {
        let f = 3000.0;
        let t = Wave::saw().level(f / 48000.0);
        let mut b: Vec<[f32; 2]> = (0..16384).map(|i| [look(t, (i as f64 * f / 48000.0).fract()), 0.0]).collect();
        fft(&mut b, false);
        let power = |hz: f64| {
            let k = (hz / 48000.0 * 16384.0).round() as usize;
            (k - 2..k + 3).map(|i| b[i][0].powi(2) + b[i][1].powi(2)).sum::<f32>()
        };
        // A plain saw would fold its upper harmonics back between the ones that belong there.
        assert!(power(4500.0) < power(3000.0) * 1e-5);
        assert!(power(1500.0) < power(3000.0) * 1e-5);
    }

    #[test]
    fn reverb_is_smooth_and_level() {
        let mut x = silence(48000 * 3);
        x[0] = [1.0, 1.0];
        let r = reverb(&x, 48000, Space::HALL, 1, x.len());
        let e = |a: f64, b: f64| r[(a * 48000.0) as usize..(b * 48000.0) as usize].iter().map(|v| (v[0] * v[0]) as f64).sum::<f64>();
        let drop = 10.0 * (e(0.2, 0.4) / e(1.2, 1.4)).log10();
        assert!((15.0..32.0).contains(&drop), "falls {drop} dB in one second");
        assert!((0.6..1.4).contains(&r.iter().map(|v| (v[0] * v[0]) as f64).sum::<f64>()));
    }
}
