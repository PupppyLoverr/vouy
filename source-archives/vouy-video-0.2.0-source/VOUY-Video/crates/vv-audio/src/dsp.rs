//! Small building blocks shared by the effects, the mixer and the analysers.

use std::f64::consts::PI;
use std::sync::{Arc, LazyLock};

pub const SILENT_DB: f32 = -200.0;

/// Sound that dies away goes through numbers so small that the processor takes ten times as long for each.
/// While this lives they count as zero on this thread.
pub struct SmallIsZero(u64);

impl SmallIsZero {
    pub fn new() -> Self {
        let old = float_mode::get();
        float_mode::set(old | float_mode::SMALL_IS_ZERO);
        SmallIsZero(old)
    }
}

impl Drop for SmallIsZero {
    fn drop(&mut self) {
        float_mode::set(self.0);
    }
}

#[cfg(target_arch = "x86_64")]
mod float_mode {
    pub const SMALL_IS_ZERO: u64 = 0x8040;

    pub fn get() -> u64 {
        let mut v = 0u32;
        // SAFETY: stores the control word of this thread in `v`.
        unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut v, options(nostack)) };
        v as u64
    }

    pub fn set(v: u64) {
        let v = v as u32;
        // SAFETY: a word from `get`, with at most the two bits above added.
        unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &raw const v, options(nostack)) };
    }
}

#[cfg(target_arch = "aarch64")]
mod float_mode {
    pub const SMALL_IS_ZERO: u64 = 1 << 24;

    pub fn get() -> u64 {
        let v: u64;
        // SAFETY: reads the control register of this thread.
        unsafe { std::arch::asm!("mrs {}, fpcr", out(reg) v, options(nostack)) };
        v
    }

    pub fn set(v: u64) {
        // SAFETY: a value from `get`, with at most the bit above added.
        unsafe { std::arch::asm!("msr fpcr, {}", in(reg) v, options(nostack)) };
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
mod float_mode {
    pub const SMALL_IS_ZERO: u64 = 0;

    pub fn get() -> u64 {
        0
    }

    pub fn set(_: u64) {}
}

pub fn db(v: f64) -> f64 {
    10f64.powf(v / 20.0)
}

/// Fader value to gain. The bottom of the fader is silence.
pub fn fader(v: f64) -> f32 {
    if v <= -95.9 { 0.0 } else { db(v) as f32 }
}

/// Fast base 2 logarithm for positive numbers, within 0.00002 dB.
#[inline(always)]
pub fn log2(x: f32) -> f32 {
    let b = x.to_bits();
    let e = (b >> 23) as i32 - 127;
    let m = f32::from_bits((b & 0x7f_ffff) | 0x3f80_0000) - 1.0;
    let p = 0.442_527_26 + m * (-0.275_386_2 + m * (0.181_154_2 + m * (-0.094_814_755 + m * 0.025_285_507)));
    e as f32 + m * (1.0 + (1.0 - m) * p)
}

/// Fast power of 2 for inputs between -126 and 126. Free of branches so that loops can use vector instructions.
#[inline(always)]
pub fn exp2(x: f32) -> f32 {
    const ROUND: f32 = 12_582_912.0;
    let t = x.clamp(-126.0, 126.0) + ROUND;
    let f = x.clamp(-126.0, 126.0) - (t - ROUND);
    let p = 0.693_146_9 + f * (0.240_222_38 + f * (0.055_508_93 + f * (0.009_671_703 + f * 0.001_321_867_5)));
    let bits = t.to_bits().wrapping_sub(ROUND.to_bits()).wrapping_add(127) << 23;
    f32::from_bits(bits) * (1.0 + f * p)
}

/// Level in dB of an amplitude.
#[inline(always)]
pub fn to_db(x: f32) -> f32 {
    if x > 1e-10 { 6.020_6 * log2(x) } else { SILENT_DB }
}

#[inline(always)]
pub fn from_db(x: f32) -> f32 {
    exp2(x * 0.166_096_4)
}

/// One-pole smoothing factor that covers 63% of a step in `ms`.
pub fn pole(ms: f64, rate: f64) -> f32 {
    if ms <= 0.0 { 0.0 } else { (-1000.0 / (ms * rate)).exp() as f32 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    pub b: [f64; 3],
    pub a: [f64; 2],
}

pub const FLAT: Coefs = Coefs { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };

impl Coefs {
    fn new(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Coefs { b: [b0 / a0, b1 / a0, b2 / a0], a: [a1 / a0, a2 / a0] }
    }

    fn parts(freq: f64, q: f64, rate: f64) -> (f64, f64) {
        let w = 2.0 * PI * (freq / rate).clamp(1e-6, 0.49);
        (w.cos(), w.sin() / (2.0 * q))
    }

    pub fn lowpass(freq: f64, q: f64, rate: f64) -> Self {
        let (c, a) = Self::parts(freq, q, rate);
        Self::new((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    pub fn highpass(freq: f64, q: f64, rate: f64) -> Self {
        let (c, a) = Self::parts(freq, q, rate);
        Self::new((1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    /// Unity gain at the centre.
    pub fn bandpass(freq: f64, q: f64, rate: f64) -> Self {
        let (c, a) = Self::parts(freq, q, rate);
        Self::new(a, 0.0, -a, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    pub fn notch(freq: f64, q: f64, rate: f64) -> Self {
        let (c, a) = Self::parts(freq, q, rate);
        Self::new(1.0, -2.0 * c, 1.0, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    pub fn allpass(freq: f64, q: f64, rate: f64) -> Self {
        let (c, a) = Self::parts(freq, q, rate);
        Self::new(1.0 - a, -2.0 * c, 1.0 + a, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    /// Fits a biquad to an analogue curve at zero, the centre and Nyquist, so that high bands keep their shape
    /// (Vicanek, "Matched second order digital filters").
    fn matched(freq: f64, rate: f64, pole_ratio: f64, pole_q: f64, power: impl Fn(f64) -> f64) -> Self {
        let w0 = 2.0 * PI * (freq / rate).clamp(1e-6, 0.45);
        let wp = (w0 * pole_ratio).min(0.93 * PI);
        let q = 0.5 / pole_q;
        let a1 =
            if q <= 1.0 { -2.0 * (-q * wp).exp() * ((1.0 - q * q).sqrt() * wp).cos() } else { -2.0 * (-q * wp).exp() * ((q * q - 1.0).sqrt() * wp).cosh() };
        let a2 = (-2.0 * q * wp).exp();
        let big = [(1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2];
        let phi = |w: f64| {
            let s = (w / 2.0).sin().powi(2);
            [1.0 - s, s, 4.0 * s * (1.0 - s)]
        };
        let den = |w: f64| phi(w).iter().zip(&big).map(|(p, a)| p * a).sum::<f64>();
        let b0 = big[0] * power(0.0);
        let b1 = big[1] * power(PI / w0);
        let p = phi(w0);
        let b2 = (power(1.0) * den(w0) - b0 * p[0] - b1 * p[1]) / p[2];
        let (r0, r1) = (b0.max(0.0).sqrt(), b1.max(0.0).sqrt());
        let w = 0.5 * (r0 + r1);
        let n0 = 0.5 * (w + (w * w + b2).max(0.0).sqrt());
        Coefs { b: [n0, 0.5 * (r0 - r1), w - n0], a: [a1, a2] }
    }

    /// A cut is the exact opposite of the same boost.
    fn inverse(self) -> Self {
        let [b0, b1, b2] = self.b;
        Self::new(1.0, self.a[0], self.a[1], b0, b1, b2)
    }

    pub fn bell(freq: f64, q: f64, gain_db: f64, rate: f64) -> Self {
        if gain_db.abs() < 1e-6 {
            return FLAT;
        }
        if gain_db < 0.0 {
            return Self::bell(freq, q, -gain_db, rate).inverse();
        }
        let a = 10f64.powf(gain_db / 40.0);
        Self::matched(freq, rate, 1.0, a * q, |x| {
            let d = (1.0 - x * x).powi(2);
            (d + (x * a / q).powi(2)) / (d + (x / (a * q)).powi(2))
        })
    }

    pub fn low_shelf(freq: f64, gain_db: f64, rate: f64) -> Self {
        if gain_db.abs() < 1e-6 {
            return FLAT;
        }
        if gain_db < 0.0 {
            return Self::low_shelf(freq, -gain_db, rate).inverse();
        }
        let a = 10f64.powf(gain_db / 40.0);
        Self::matched(freq, rate, 1.0 / a.sqrt(), std::f64::consts::FRAC_1_SQRT_2, |x| {
            let m = 2.0 * a * x * x;
            a * a * ((a - x * x).powi(2) + m) / ((1.0 - a * x * x).powi(2) + m)
        })
    }

    /// The same curve as the opposite low shelf, moved up or down. Fitted by itself it has a deep hole below a high corner.
    pub fn high_shelf(freq: f64, gain_db: f64, rate: f64) -> Self {
        let c = Self::low_shelf(freq, -gain_db, rate);
        let k = 10f64.powf(gain_db / 20.0);
        Coefs { b: c.b.map(|b| b * k), a: c.a }
    }

    /// Gain at a frequency, for tests and curves.
    #[cfg(test)]
    pub fn gain_at(&self, freq: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * freq / rate;
        let m = |c: [f64; 3]| (c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos()).hypot(c[1] * w.sin() + c[2] * (2.0 * w).sin());
        m(self.b) / m([1.0, self.a[0], self.a[1]])
    }
}

/// Stereo biquad with double precision state. New settings glide over the next block.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    cur: Coefs,
    target: Coefs,
    z: [[f64; 2]; 2],
    fresh: bool,
}

impl Default for Biquad {
    fn default() -> Self {
        Biquad { cur: FLAT, target: FLAT, z: [[0.0; 2]; 2], fresh: true }
    }
}

impl Biquad {
    pub fn with(c: Coefs) -> Self {
        Biquad { cur: c, target: c, ..Default::default() }
    }

    pub fn set(&mut self, c: Coefs) {
        self.target = c;
        if self.fresh {
            self.cur = c;
        }
    }

    pub fn reset(&mut self) {
        self.z = [[0.0; 2]; 2];
        self.cur = self.target;
        self.fresh = true;
    }

    #[inline(always)]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        let c = &self.cur;
        let mut y = [0.0; 2];
        for ch in 0..2 {
            y[ch] = c.b[0] * x[ch] + self.z[0][ch];
            self.z[0][ch] = c.b[1] * x[ch] - c.a[0] * y[ch] + self.z[1][ch];
            self.z[1][ch] = c.b[2] * x[ch] - c.a[1] * y[ch];
        }
        y
    }

    pub fn run(&mut self, block: &mut [f32]) {
        self.fresh = false;
        if self.cur != self.target {
            let k = 2.0 / block.len().max(2) as f64;
            let step = Coefs {
                b: std::array::from_fn(|i| (self.target.b[i] - self.cur.b[i]) * k),
                a: std::array::from_fn(|i| (self.target.a[i] - self.cur.a[i]) * k),
            };
            for f in block.chunks_exact_mut(2) {
                for i in 0..3 {
                    self.cur.b[i] += step.b[i];
                }
                for i in 0..2 {
                    self.cur.a[i] += step.a[i];
                }
                let y = self.tick([f[0] as f64, f[1] as f64]);
                f[0] = y[0] as f32;
                f[1] = y[1] as f32;
            }
            self.cur = self.target;
            return;
        }
        if self.cur == FLAT {
            self.z = [[0.0; 2]; 2];
            return;
        }
        let (c, mut z) = (self.cur, self.z);
        for f in block.chunks_exact_mut(2) {
            let x = [f[0] as f64, f[1] as f64];
            let y = [c.b[0] * x[0] + z[0][0], c.b[0] * x[1] + z[0][1]];
            z[0] = [c.b[1] * x[0] - c.a[0] * y[0] + z[1][0], c.b[1] * x[1] - c.a[0] * y[1] + z[1][1]];
            z[1] = [c.b[2] * x[0] - c.a[1] * y[0], c.b[2] * x[1] - c.a[1] * y[1]];
            f[0] = y[0] as f32;
            f[1] = y[1] as f32;
        }
        // Tiny leftovers would slow the processor down.
        for v in z.iter_mut().flatten() {
            if v.abs() < 1e-30 {
                *v = 0.0;
            }
        }
        self.z = z;
    }
}

/// Quality values of the two biquads in a fourth order Butterworth filter.
pub const BUTTER4: [f64; 2] = [0.541_196_1, 1.306_563];

/// A gain that glides to its target over a block, so that changes do not click.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    cur: f32,
    pub target: f32,
    live: bool,
}

impl Glide {
    pub fn new(v: f32) -> Self {
        Glide { cur: v, target: v, live: false }
    }

    pub fn reset(&mut self) {
        self.cur = self.target;
        self.live = false;
    }

    /// Start value and step for a block of `frames`.
    pub fn ramp(&mut self, frames: usize) -> (f32, f32) {
        if !self.live {
            self.cur = self.target;
            self.live = true;
        }
        let r = (self.cur, (self.target - self.cur) / frames.max(1) as f32);
        self.cur = self.target;
        r
    }

    pub fn apply(&mut self, block: &mut [f32]) {
        let (mut g, d) = self.ramp(block.len() / 2);
        if g == 1.0 && d == 0.0 {
            return;
        }
        for f in block.chunks_exact_mut(2) {
            g += d;
            f[0] *= g;
            f[1] *= g;
        }
    }
}

/// Modified Bessel function of the first kind, order zero.
pub fn bessel0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > sum * 1e-12 {
        term *= (x / 2.0 / k).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

/// Kaiser window value for a position from -1 to 1.
pub fn kaiser(x: f64, beta: f64) -> f64 {
    if x.abs() >= 1.0 { 0.0 } else { bessel0(beta * (1.0 - x * x).sqrt()) / bessel0(beta) }
}

pub fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) }
}

/// Raised cosine that adds up to a constant when repeated every half or quarter length.
pub fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos()) as f32).collect()
}

pub const SINC_HALF: usize = 16;
const SINC_STEPS: usize = 512;

/// Windowed sinc rows for reading between samples.
static SINC_TABLE: LazyLock<Vec<[f32; SINC_HALF * 2]>> = LazyLock::new(|| {
    (0..=SINC_STEPS)
        .map(|p| {
            let frac = p as f64 / SINC_STEPS as f64;
            let v: [f64; SINC_HALF * 2] = std::array::from_fn(|i| {
                let x = i as f64 - (SINC_HALF as f64 - 1.0) - frac;
                0.97 * sinc(0.97 * x) * kaiser(x / SINC_HALF as f64, 9.0)
            });
            let sum: f64 = v.iter().sum();
            v.map(|x| (x / sum) as f32)
        })
        .collect()
});

/// Reads stereo between samples. `data` starts at input sample `start`. `speed` above 1 lowers the cutoff to avoid aliasing.
#[inline]
pub fn read_between(data: &[f32], start: i64, at: f64, speed: f64) -> [f32; 2] {
    let base = at.floor();
    let frac = at - base;
    let table = &*SINC_TABLE;
    if speed <= 1.0 + 1e-9 {
        let i = (base as i64 - start) - (SINC_HALF as i64 - 1);
        if frac < 1e-9 {
            let k = (base as i64 - start) as usize * 2;
            return [data[k], data[k + 1]];
        }
        let p = frac * SINC_STEPS as f64;
        let (row, t) = (p as usize, p.fract() as f32);
        let (a, b) = (&table[row], &table[row + 1]);
        let d = &data[i as usize * 2..i as usize * 2 + SINC_HALF * 4];
        let mut acc = [[0f32; 2]; 4];
        for ((f, a), b) in d.chunks_exact(8).zip(a.chunks_exact(4)).zip(b.chunks_exact(4)) {
            for j in 0..4 {
                let w = a[j] + (b[j] - a[j]) * t;
                acc[j][0] += f[j * 2] * w;
                acc[j][1] += f[j * 2 + 1] * w;
            }
        }
        return [acc[0][0] + acc[1][0] + acc[2][0] + acc[3][0], acc[0][1] + acc[1][1] + acc[2][1] + acc[3][1]];
    }
    let half = SINC_HALF as f64 * speed;
    let (first, last) = ((at - half).ceil() as i64, (at + half).floor() as i64);
    let (mut l, mut r, mut sum) = (0.0f64, 0.0f64, 0.0f64);
    for n in first..=last {
        // Distance in kernel samples, folded to the table layout.
        let x = (n as f64 - at) / speed;
        let y = x + SINC_HALF as f64 - 1.0;
        let slot = y.ceil() as usize;
        let p = (y.ceil() - y) * SINC_STEPS as f64;
        if slot >= SINC_HALF * 2 {
            continue;
        }
        let (row, t) = (p as usize, p.fract());
        let w = table[row][slot] as f64 + (table[(row + 1).min(SINC_STEPS)][slot] - table[row][slot]) as f64 * t;
        let k = (n - start) as usize * 2;
        l += data[k] as f64 * w;
        r += data[k + 1] as f64 * w;
        sum += w;
    }
    let g = if sum.abs() > 1e-6 { 1.0 / sum } else { 0.0 };
    [(l * g) as f32, (r * g) as f32]
}

/// Input samples needed on each side by [`read_between`].
pub fn reach(speed: f64) -> i64 {
    (SINC_HALF as f64 * speed.max(1.0)).ceil() as i64 + 2
}

/// Four times oversampling for distortion, with linear phase and a whole number of samples of delay.
pub struct Oversampler {
    up: [[f32; 2]; 16],
    down: [[f32; 2]; 68],
    fir: Arc<[f32; 64]>,
}

impl Oversampler {
    pub const LATENCY: usize = 16;

    pub fn new() -> Self {
        static FIR: LazyLock<Arc<[f32; 64]>> = LazyLock::new(|| {
            let v: [f64; 64] = std::array::from_fn(|i| {
                let x = i as f64 - 32.0;
                0.235 * sinc(0.235 * x) * kaiser(x / 32.0, 8.0)
            });
            let sum: f64 = v.iter().sum();
            Arc::new(v.map(|x| (x / sum) as f32))
        });
        Oversampler { up: [[0.0; 2]; 16], down: [[0.0; 2]; 68], fir: FIR.clone() }
    }

    pub fn reset(&mut self) {
        self.up = [[0.0; 2]; 16];
        self.down = [[0.0; 2]; 68];
    }

    /// Raises one frame to four, shapes each and brings them back.
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], mut shape: impl FnMut([f32; 2]) -> [f32; 2]) -> [f32; 2] {
        self.up.copy_within(1.., 0);
        self.up[15] = x;
        self.down.copy_within(4.., 0);
        for p in 0..4 {
            let mut y = [0f32; 2];
            for (j, u) in self.up.iter().enumerate() {
                // Newest sample pairs with the first tap of the phase.
                let h = self.fir[(15 - j) * 4 + p] * 4.0;
                y[0] += u[0] * h;
                y[1] += u[1] * h;
            }
            self.down[64 + p] = shape(y);
        }
        let mut y = [0f32; 2];
        for (d, h) in self.down[1..=64].iter().zip(self.fir.iter().rev()) {
            y[0] += d[0] * h;
            y[1] += d[1] * h;
        }
        y
    }
}

/// Three points between samples for true peak, by a 4x polyphase filter.
/// The history is written twice, so that the last frames always lie in one piece.
pub struct PeakFinder {
    hist: [[f32; 2]; PEAK_TAPS * 2],
    at: usize,
    /// Frames for which a loud sample is still in reach.
    near: u32,
}

pub const PEAK_TAPS: usize = 32;

/// The most a value between samples can exceed the samples around it.
pub const PEAK_REACH: f32 = 3.2;

/// Weights of the three points. Each stands twice, for left and right, so that a point is one sum over a flat row.
static PEAK_FIR: LazyLock<[[f32; PEAK_TAPS * 2]; 3]> = LazyLock::new(|| {
    std::array::from_fn(|p| {
        let frac = (p + 1) as f64 / 4.0;
        let v: [f64; PEAK_TAPS] = std::array::from_fn(|i| {
            let x = i as f64 - (PEAK_TAPS as f64 / 2.0 - 1.0) - frac;
            sinc(x) * kaiser(x / (PEAK_TAPS as f64 / 2.0), 4.0)
        });
        let s: f64 = v.iter().sum();
        std::array::from_fn(|i| (v[i / 2] / s) as f32)
    })
});

impl PeakFinder {
    /// Frames between a sample going in and its peak coming out.
    pub const LATENCY: usize = PEAK_TAPS / 2;

    pub fn new() -> Self {
        PeakFinder { hist: [[0.0; 2]; PEAK_TAPS * 2], at: 0, near: 0 }
    }

    #[inline(always)]
    fn push(&mut self, x: [f32; 2]) -> &[[f32; 2]; PEAK_TAPS] {
        self.hist[self.at] = x;
        self.hist[self.at + PEAK_TAPS] = x;
        self.at = (self.at + 1) % PEAK_TAPS;
        self.hist[self.at..self.at + PEAK_TAPS].try_into().unwrap()
    }

    /// Like [`Self::tick`] for sound that cannot matter: looks at the samples only.
    #[inline(always)]
    pub fn skip(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.push(x)[PEAK_TAPS / 2 - 1].map(f32::abs)
    }

    /// The largest value at and just after the frame that went in [`Self::LATENCY`] frames ago, for each channel.
    #[inline(always)]
    pub fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let firs = &*PEAK_FIR;
        let hist = self.push(x);
        let mut m = hist[PEAK_TAPS / 2 - 1].map(f32::abs);
        let hist = hist.as_flattened();
        for fir in firs {
            let mut acc = [[0f32; 8]; 2];
            for (h, w) in hist.chunks_exact(16).zip(fir.chunks_exact(16)) {
                for (n, acc) in acc.iter_mut().enumerate() {
                    for j in 0..8 {
                        acc[j] += h[n * 8 + j] * w[n * 8 + j];
                    }
                }
            }
            let mut v = [0f32; 8];
            for (j, v) in v.iter_mut().enumerate() {
                *v = acc[0][j] + acc[1][j];
            }
            m[0] = m[0].max((v[0] + v[2] + v[4] + v[6]).abs());
            m[1] = m[1].max((v[1] + v[3] + v[5] + v[7]).abs());
        }
        m
    }

    /// The largest value of `so_far` and all peaks of a block. Parts that are too quiet to pass it are only glanced at.
    pub fn most(&mut self, stereo: &[f32], so_far: f32) -> f32 {
        #[cfg(target_arch = "x86_64")]
        if wide() {
            // SAFETY: the processor has these features.
            return unsafe { self.most_wide(stereo, so_far) };
        }
        self.most_plain(stereo, so_far)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn most_wide(&mut self, stereo: &[f32], so_far: f32) -> f32 {
        self.most_plain(stereo, so_far)
    }

    #[inline(always)]
    fn most_plain(&mut self, stereo: &[f32], mut most: f32) -> f32 {
        for f in stereo.chunks_exact(2) {
            let x = [f[0], f[1]];
            self.near = if x[0].abs().max(x[1].abs()) * PEAK_REACH > most { PEAK_TAPS as u32 } else { self.near.saturating_sub(1) };
            let m = if self.near > 0 { self.tick(x) } else { self.skip(x) };
            most = most.max(m[0]).max(m[1]);
        }
        most
    }
}

/// Whether the processor takes eight numbers at once. The results are the same either way.
#[cfg(target_arch = "x86_64")]
#[inline]
pub fn wide() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
}

/// A fixed stereo delay.
pub struct Delay {
    buf: Vec<[f32; 2]>,
    at: usize,
}

impl Delay {
    pub fn new(frames: usize) -> Self {
        Delay { buf: vec![[0.0; 2]; frames.max(1)], at: 0 }
    }

    pub fn reset(&mut self) {
        self.buf.fill([0.0; 2]);
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[inline(always)]
    pub fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let y = std::mem::replace(&mut self.buf[self.at], x);
        self.at += 1;
        if self.at == self.buf.len() {
            self.at = 0;
        }
        y
    }
}

/// A repeatable random number source.
#[derive(Clone, Copy, Debug)]
pub struct Noise(pub u64);

impl Noise {
    /// Uniform from -1 to 1.
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / 8_388_608.0 - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_maths_is_close() {
        for i in 1..4000 {
            let x = i as f32 * 0.0037;
            assert!((log2(x) - x.log2()).abs() < 1e-5, "{x}");
            let y = i as f32 * 0.01 - 20.0;
            assert!((exp2(y) / y.exp2() - 1.0).abs() < 1e-5, "{y}");
        }
        assert_eq!(log2(1.0), 0.0);
        assert_eq!(exp2(0.0), 1.0);
        assert_eq!(fader(0.0), 1.0);
    }

    #[test]
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    fn tiny_numbers_are_zero_only_while_asked() {
        use std::hint::black_box;
        let half = || black_box(1e-38f32) * black_box(0.5);
        assert!(half() > 0.0);
        let on = SmallIsZero::new();
        assert_eq!(half(), 0.0);
        drop(on);
        assert!(half() > 0.0);
    }

    #[test]
    fn bands_follow_the_analogue_curve() {
        let rate = 48000.0;
        let mut worst = 0f64;
        for gain in [-18.0, -6.0, 6.0, 12.0, 24.0] {
            for f0 in [60.0, 1000.0, 5000.0, 10000.0, 16000.0] {
                let a = 10f64.powf(gain / 40.0);
                for q in [0.5, 1.0, 4.0] {
                    let c = Coefs::bell(f0, q, gain, rate);
                    for i in 0..60 {
                        let f = 30.0 * 1.12f64.powi(i);
                        let x = f / f0;
                        let d = (1.0 - x * x).powi(2);
                        let want = ((d + (x * a / q).powi(2)) / (d + (x / (a * q)).powi(2))).sqrt();
                        if f < 20000.0 {
                            worst = worst.max((20.0 * (c.gain_at(f, rate) / want).log10()).abs());
                        }
                    }
                }
                let c = Coefs::high_shelf(f0, gain, rate);
                assert!((20.0 * c.gain_at(1.0, rate).log10()).abs() < 0.01);
                assert!(
                    (20.0 * c.gain_at(f0, rate).log10() - gain / 2.0).abs() < if f0 > 10000.0 { 3.0 } else { 0.05 },
                    "high shelf {f0} {gain} {}",
                    20.0 * c.gain_at(f0, rate).log10()
                );
                let c = Coefs::low_shelf(f0, gain, rate);
                assert!((20.0 * c.gain_at(1.0, rate).log10() - gain).abs() < 0.05, "low shelf {f0} {gain} {}", 20.0 * c.gain_at(1.0, rate).log10());
                assert!(f0 > 10000.0 || (20.0 * c.gain_at(f0, rate).log10() - gain / 2.0).abs() < 0.05, "low shelf {f0} {gain}");
            }
        }
        println!("largest bell error up to 20 kHz: {worst:.2} dB");
        assert!(worst < 1.7, "{worst}");
    }

    #[test]
    fn shelves_follow_the_analogue_curve_at_any_corner() {
        for rate in [16000.0, 48000.0] {
            for corner in [0.02, 0.2, 0.25, 0.33, 0.42] {
                for gain in [-24.0, -12.0, -5.0, 5.0, 12.0, 24.0] {
                    let a = 10f64.powf(gain / 40.0);
                    let (low, high) = (Coefs::low_shelf(corner * rate, gain, rate), Coefs::high_shelf(corner * rate, gain, rate));
                    for i in 1..90 {
                        let f = i as f64 * 0.005;
                        let x = f / corner;
                        let (m, p, q) = (2.0 * a * x * x, (a - x * x).powi(2), (1.0 - a * x * x).powi(2));
                        for (c, want) in [(&low, a * ((p + m) / (q + m)).sqrt()), (&high, a * ((q + m) / (p + m)).sqrt())] {
                            let off = 20.0 * (c.gain_at(f * rate, rate) / want).log10();
                            assert!(off.abs() < 1.6, "{corner} {gain} dB at {f}: {off:.1} dB off");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn peaks_between_samples_are_seen() {
        for f in PEAK_FIR.iter() {
            assert!(f.iter().step_by(2).map(|x| x.abs()).sum::<f32>() < PEAK_REACH);
        }
        // At these frequencies the samples miss the top of the wave by up to 3 dB.
        for (f, off) in [(12000.0f64, 0.785f64), (18000.0, 0.3), (20500.0, 0.1)] {
            let mut p = PeakFinder::new();
            let top = (0..4800).map(|i| p.tick([(f / 48000.0 * i as f64 * 2.0 * PI + off).sin() as f32; 2])[0]).skip(200).fold(0.0, f32::max);
            assert!((top - 1.0).abs() < 0.03, "{f} {top}");
        }
    }

    #[test]
    fn a_glance_at_quiet_parts_misses_no_peak() {
        let mut n = Noise(7);
        // Loud bursts in quiet noise, one of them at the very end.
        let v: Vec<f32> = (0..96000).flat_map(|i| [n.next() * if i % 9000 > 8960 || i > 95990 { 0.4 + i as f32 / 300_000.0 } else { 0.05 }, n.next() * 0.03]).collect();
        let (mut a, mut b) = (PeakFinder::new(), PeakFinder::new());
        let all = v.chunks_exact(2).map(|f| a.tick([f[0], f[1]])).fold(0f32, |m, p| m.max(p[0]).max(p[1]));
        let mut most = 0f32;
        for part in v.chunks(2 * 700) {
            most = b.most(part, most);
            assert_eq!(b.most_plain(&[], most), most);
        }
        assert_eq!(most, all);
    }

    #[test]
    fn reading_between_samples_is_clean() {
        let rate = 48000.0;
        for (f, speed) in [(1000.0, 0.7), (9000.0, 0.7), (1000.0, 1.0), (1000.0, 1.9), (3000.0, 3.0)] {
            let data: Vec<f32> = (0..40000).flat_map(|i| [(2.0 * PI * f * i as f64 / rate).sin() as f32; 2]).collect();
            let mut err = 0f64;
            for i in 0..2000 {
                let at = 5000.37 + i as f64 * speed;
                let y = read_between(&data, 0, at, speed);
                err = err.max((y[0] as f64 - (2.0 * PI * f * at / rate).sin()).abs());
            }
            assert!(err < 1.5e-3, "{f} Hz at {speed}: {err}");
        }
        // A tone above the new Nyquist must disappear.
        let data: Vec<f32> = (0..40000).flat_map(|i| [(2.0 * PI * 15000.0 * i as f64 / rate).sin() as f32; 2]).collect();
        let peak = (0..2000).map(|i| read_between(&data, 0, 5000.0 + i as f64 * 2.0, 2.0)[0].abs()).fold(0.0, f32::max);
        assert!(peak < 1e-3, "{peak}");
    }

    #[test]
    fn oversampling_keeps_level_and_time() {
        let mut o = Oversampler::new();
        let mut err = 0f32;
        for i in 0..4000 {
            let w = 2.0 * PI * 3000.0 / 48000.0;
            let y = o.tick([(w * i as f64).sin() as f32; 2], |x| x);
            if i > 100 {
                err = err.max((y[0] - (w * (i as f64 - Oversampler::LATENCY as f64)).sin() as f32).abs());
            }
        }
        assert!(err < 2e-3, "{err}");
    }
}
