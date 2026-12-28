use super::dynamics::{Limiter, Squash};
use super::{Dsp, Learned};
use crate::dsp::*;
use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// Lowers only the band where s sounds live, and only while they are loud.
pub struct DeEsser {
    rate: f64,
    band: Biquad,
    threshold: f32,
    amount: f32,
    level: f32,
    rise: f32,
    fall: f32,
    cut: f32,
}

impl DeEsser {
    pub fn new(rate: u32) -> Self {
        let r = rate as f64;
        DeEsser { rate: r, band: Biquad::default(), threshold: -30.0, amount: -8.0, level: 0.0, rise: pole(0.6, r), fall: pole(35.0, r), cut: 0.0 }
    }
}

impl Dsp for DeEsser {
    fn set(&mut self, v: &[f64]) {
        self.band.set(Coefs::bandpass(v[0].min(self.rate * 0.42), 0.9, self.rate));
        self.threshold = v[1] as f32;
        self.amount = v[2] as f32;
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        let mut part = [0f32; 256];
        for chunk in block.chunks_mut(256) {
            let s = &mut part[..chunk.len()];
            s.copy_from_slice(chunk);
            self.band.run(s);
            for (f, b) in chunk.chunks_exact_mut(2).zip(s.chunks_exact(2)) {
                let a = b[0].abs().max(b[1].abs());
                let k = if a > self.level { self.rise } else { self.fall };
                self.level = a + (self.level - a) * k;
                let over = to_db(self.level) - self.threshold;
                let want = (-0.75 * (over + 2.0).max(0.0)).max(self.amount);
                self.cut = want + (self.cut - want) * self.rise;
                let g = from_db(self.cut) - 1.0;
                f[0] += b[0] * g;
                f[1] += b[1] * g;
            }
        }
    }

    fn reset(&mut self, _: i64) {
        self.band.reset();
        self.level = 0.0;
        self.cut = 0.0;
    }

    fn settle(&self) -> usize {
        (self.rate * 0.15) as usize
    }
}

const MOST_HARMONICS: usize = 20;

pub struct DeHum {
    rate: f64,
    notches: [Biquad; MOST_HARMONICS],
    width: f64,
}

impl DeHum {
    pub fn new(rate: u32) -> Self {
        DeHum { rate: rate as f64, notches: Default::default(), width: 2.0 }
    }
}

impl Dsp for DeHum {
    fn set(&mut self, v: &[f64]) {
        let base = if v[0] == 1.0 { 60.0 } else { 50.0 };
        self.width = v[2];
        for (i, n) in self.notches.iter_mut().enumerate() {
            let f = base * (i + 1) as f64;
            n.set(if i < v[1].round() as usize && f < self.rate * 0.45 { Coefs::notch(f, f / v[2], self.rate) } else { FLAT });
        }
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        self.notches.iter_mut().for_each(|n| n.run(block));
    }

    fn reset(&mut self, _: i64) {
        self.notches.iter_mut().for_each(Biquad::reset);
    }

    fn settle(&self) -> usize {
        (self.rate * (1.5 / self.width).clamp(0.1, 2.0)) as usize
    }
}

/// Window length of the noise reducer, about 43 ms.
pub fn noise_size(rate: u32) -> usize {
    let n = rate.max(8000) as f64 * 0.0427;
    2usize.pow(n.log2().round() as u32)
}

/// Steady noise power in each band, from the quietest moments of some stretches of stereo sound.
pub(crate) fn learn_noise(parts: &[Vec<f32>], rate: u32) -> Vec<f32> {
    let n = noise_size(rate);
    let bands = n / 2 + 1;
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(n);
    let window: Vec<f32> = hann(n).iter().map(|w| w.sqrt()).collect();
    let (mut time, mut spec) = (fft.make_input_vec(), fft.make_output_vec());
    let mut frames: Vec<(f32, Vec<f32>)> = vec![];
    let voice = (150.0 / rate as f64 * n as f64) as usize..((8000.0 / rate as f64 * n as f64) as usize).min(bands);
    for part in parts {
        let mut at = 0;
        while at + n <= part.len() / 2 {
            let mut p = vec![0f32; bands];
            for ch in 0..2 {
                for (i, t) in time.iter_mut().enumerate() {
                    *t = part[(at + i) * 2 + ch] * window[i];
                }
                fft.process(&mut time, &mut spec).ok();
                for (p, c) in p.iter_mut().zip(&spec) {
                    *p += c.norm_sqr() * 0.5;
                }
            }
            let e: f32 = p[voice.clone()].iter().sum();
            // Digital silence says nothing about the noise.
            if e > 1e-9 * n as f32 {
                frames.push((e, p));
            }
            at += n / 2;
        }
    }
    if frames.len() < 8 {
        return vec![];
    }
    frames.sort_by(|a, b| a.0.total_cmp(&b.0));
    let quiet = (frames.len() / 8).max(6).min(frames.len());
    let mut column = Vec::with_capacity(frames.len());
    let mut noise: Vec<f32> = (0..bands)
        .map(|k| {
            let mean = frames[..quiet].iter().map(|f| f.1[k]).sum::<f32>() / quiet as f32;
            column.clear();
            column.extend(frames.iter().map(|f| f.1[k]));
            column.sort_by(f32::total_cmp);
            // The lowest fifth of a noise band sits at 0.223 of its mean, so louder values here are not noise.
            mean.min(column[column.len() / 5] / 0.223 * 2.0).max(1e-12)
        })
        .collect();
    // Few frames give a ragged estimate, so neighbours share.
    for _ in 0..2 {
        let copy = noise.clone();
        for k in 1..bands - 1 {
            noise[k] = (copy[k - 1] * copy[k].sqrt() * copy[k + 1]).powf(0.4);
        }
    }
    noise
}

/// Takes steady noise out with the log-spectral estimator of Ephraim and Malah and the speech presence weighting of
/// Cohen. Gains move smoothly in time and across bands, so what is left stays even and does not chirp.
struct Spectral {
    n: usize,
    hop: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    input: [Vec<f32>; 2],
    output: [Vec<f32>; 2],
    fill: usize,
    time: Vec<f32>,
    spec: [Vec<Complex<f32>>; 2],
    scratch: Vec<Complex<f32>>,
    back: Vec<Complex<f32>>,
    learned: Option<Arc<Learned>>,
    noise: Vec<f32>,
    presence: Vec<f32>,
    frames: usize,
    power: Vec<f32>,
    snr: Vec<f32>,
    likely: Vec<f32>,
    prior: Vec<f32>,
    gain: Vec<f32>,
    shown: Vec<f32>,
    /// 0 to 1.
    amount: f32,
    smoothing: f32,
}

impl Spectral {
    fn new(rate: u32) -> Self {
        let n = noise_size(rate);
        let mut plan = RealFftPlanner::<f32>::new();
        let (fwd, inv) = (plan.plan_fft_forward(n), plan.plan_fft_inverse(n));
        let bands = n / 2 + 1;
        let v = || vec![0f32; bands];
        Spectral {
            n,
            hop: n / 4,
            window: hann(n).iter().map(|w| w.sqrt()).collect(),
            input: [vec![0.0; n], vec![0.0; n]],
            output: [vec![0.0; n], vec![0.0; n]],
            fill: 0,
            time: vec![0.0; n],
            spec: [fwd.make_output_vec(), fwd.make_output_vec()],
            scratch: fwd.make_scratch_vec(),
            back: inv.make_scratch_vec(),
            fwd,
            inv,
            learned: None,
            noise: vec![1e-12; bands],
            presence: v(),
            frames: 0,
            power: v(),
            snr: v(),
            likely: v(),
            prior: vec![0.0; bands],
            gain: vec![1.0; bands],
            shown: vec![1.0; bands],
            amount: 0.5,
            smoothing: 0.5,
        }
    }

    fn reset(&mut self, at: i64) {
        self.input.iter_mut().chain(&mut self.output).for_each(|b| b.fill(0.0));
        self.fill = at.rem_euclid(self.hop as i64) as usize;
        self.frames = 0;
        self.prior.fill(0.0);
        self.shown.fill(1.0);
        self.presence.fill(0.0);
        self.take_noise();
    }

    fn take_noise(&mut self) {
        match self.learned.as_ref().filter(|l| l.noise.len() == self.noise.len()) {
            Some(l) => self.noise.copy_from_slice(&l.noise),
            None => self.noise.fill(1e-12),
        }
    }

    fn learn(&mut self, l: Arc<Learned>) {
        self.learned = Some(l).filter(|l| !l.noise.is_empty());
        self.take_noise();
    }

    fn run(&mut self, block: &mut [f32]) {
        for f in block.chunks_exact_mut(2) {
            let i = self.n - self.hop + self.fill;
            for ch in 0..2 {
                self.input[ch][i] = f[ch];
                f[ch] = self.output[ch][self.fill];
            }
            self.fill += 1;
            if self.fill == self.hop {
                self.fill = 0;
                self.frame();
            }
        }
    }

    fn frame(&mut self) {
        let (n, hop) = (self.n, self.hop);
        for ch in 0..2 {
            for ((t, x), w) in self.time.iter_mut().zip(&self.input[ch]).zip(&self.window) {
                *t = x * w;
            }
            self.fwd.process_with_scratch(&mut self.time, &mut self.spec[ch], &mut self.scratch).ok();
            self.input[ch].copy_within(hop.., 0);
        }
        for ((p, l), r) in self.power.iter_mut().zip(&self.spec[0]).zip(&self.spec[1]) {
            *p = (l.re * l.re + l.im * l.im + r.re * r.re + r.im * r.im) * 0.5 + 1e-14;
        }
        if self.learned.is_none() {
            self.track();
        }
        self.gains();
        let scale = 0.5 / n as f32;
        for ch in 0..2 {
            let s = &mut self.spec[ch];
            for (c, g) in s.iter_mut().zip(&self.shown) {
                *c = Complex::new(c.re * g, c.im * g);
            }
            s[0].im = 0.0;
            s[n / 2].im = 0.0;
            self.inv.process_with_scratch(s, &mut self.time, &mut self.back).ok();
            let o = &mut self.output[ch];
            o.copy_within(hop.., 0);
            o[n - hop..].fill(0.0);
            for ((o, t), w) in o.iter_mut().zip(&self.time).zip(&self.window) {
                *o += t * w * scale;
            }
        }
        self.frames += 1;
    }

    /// Follows the noise when nothing was learned (Gerkmann and Hendriks, unbiased MMSE noise power).
    fn track(&mut self) {
        if self.power.iter().sum::<f32>() < 1e-9 * self.n as f32 {
            return;
        }
        if self.noise[8] <= 1e-11 {
            self.noise.copy_from_slice(&self.power);
            self.frames = 0;
            return;
        }
        if self.frames < 6 {
            for (n, p) in self.noise.iter_mut().zip(&self.power) {
                *n += (p - *n) * 0.3;
            }
            return;
        }
        const XI: f32 = 31.6;
        for ((n, p), s) in self.noise.iter_mut().zip(&self.power).zip(&mut self.presence) {
            let r = (p / *n).min(200.0);
            let mut speech = 1.0 / (1.0 + (1.0 + XI) * exp2(-r * XI / (1.0 + XI) * std::f32::consts::LOG2_E));
            *s = 0.9 * *s + 0.1 * speech;
            speech = if *s > 0.99 { speech.min(0.99) } else { speech };
            let e = (1.0 - speech) * p + speech * *n;
            *n = 0.85 * *n + 0.15 * e;
        }
    }

    fn gains(&mut self) {
        let a = self.amount;
        let floor = from_db(-34.0 * a);
        if a <= 0.0 {
            self.shown.fill(1.0);
            return;
        }
        let over = 1.0 + 0.5 * a;
        let alpha = 0.95 + 0.035 * self.smoothing;
        let bands = self.power.len();
        for k in 0..bands {
            let g = (self.power[k] / (self.noise[k] * over)).min(1e4);
            self.snr[k] = (alpha * self.prior[k] + (1.0 - alpha) * (g - 1.0).max(0.0)).max(0.003);
        }
        // Speech covers neighbouring bands, stray noise does not.
        let reach = 2 + (4.0 * self.smoothing) as usize;
        let mut sum: f32 = self.snr[..reach].iter().sum();
        for k in 0..bands {
            if k + reach < bands {
                sum += self.snr[k + reach];
            }
            if k > reach {
                sum -= self.snr[k - reach - 1];
            }
            self.likely[k] = sum.max(0.0) / (2 * reach + 1) as f32;
        }
        let low = log2(floor);
        for k in 0..bands {
            let g = (self.power[k] / (self.noise[k] * over)).min(1e4);
            let xi = self.snr[k];
            let w = xi / (1.0 + xi);
            let v = (g * w).max(1e-6);
            let l = log2(v) * std::f32::consts::LOG10_2;
            let e1 = if v < 0.1 { -2.31 * l - 0.6 } else { -1.544 * l + 0.166 };
            let e1 = if v > 1.0 { exp2((-0.52 * v - 0.26) * std::f32::consts::LOG2_10) } else { e1 };
            let lsa = (w * exp2(0.721_347_5 * e1)).min(1.0);
            self.prior[k] = lsa * lsa * g;
            // From nothing at -10 dB to certain at -2 dB.
            let there = ((log2(self.likely[k].max(1e-6)) + 3.32) * 0.376).clamp(0.05, 0.998);
            let p = 1.0 / (1.0 + (1.0 - there) / there * (1.0 + xi) * exp2(-v.min(80.0) * std::f32::consts::LOG2_E));
            self.gain[k] = exp2(p * log2(lsa.max(1e-6)) + (1.0 - p) * low).max(floor);
        }
        let hold = 0.45 + 0.4 * self.smoothing;
        for k in 0..bands {
            let (a, b) = (self.gain[k.saturating_sub(1)], self.gain[(k + 1).min(bands - 1)]);
            let g = 0.5 * self.gain[k] + 0.25 * (a + b);
            self.shown[k] = if g >= self.shown[k] { g + (self.shown[k] - g) * 0.15 } else { g + (self.shown[k] - g) * hold };
        }
    }
}

pub struct NoiseReduction {
    rate: f64,
    spectral: Spectral,
}

impl NoiseReduction {
    pub fn new(rate: u32) -> Self {
        NoiseReduction { rate: rate as f64, spectral: Spectral::new(rate) }
    }
}

impl Dsp for NoiseReduction {
    fn set(&mut self, v: &[f64]) {
        self.spectral.amount = (v[0] / 100.0) as f32;
        self.spectral.smoothing = (v[1] / 100.0) as f32;
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        self.spectral.run(block);
    }

    fn reset(&mut self, at: i64) {
        self.spectral.reset(at);
    }

    fn latency(&self) -> usize {
        self.spectral.n
    }

    fn settle(&self) -> usize {
        self.spectral.n * 2 + (self.rate * if self.spectral.learned.is_some() { 0.4 } else { 1.5 }) as usize
    }

    fn learn(&mut self, l: Arc<Learned>) {
        self.spectral.learn(l);
    }
}

/// Speech in one step: rumble out, steady noise down, level evened, harsh s softened, body and clarity added.
pub struct Voice {
    rate: f64,
    spectral: Spectral,
    rumble: [Biquad; 2],
    tone: [Biquad; 4],
    ess: DeEsser,
    squash: Squash,
    makeup: Glide,
    /// Level of the last moments, the gain for the whole recording and the slow moves around it, in dB.
    power: f32,
    base: f32,
    ride: f32,
    level: f32,
    /// How much of the gain for the whole recording is used.
    whole: Glide,
    known: Option<f64>,
    limiter: Limiter,
}

/// Mean level of clear speech that the rider aims at, in dB.
const SPEECH: f32 = -20.0;

impl Voice {
    pub fn delay(rate: u32) -> usize {
        noise_size(rate) + Limiter::delay(rate)
    }

    pub fn new(rate: u32) -> Self {
        let mut limiter = Limiter::new(rate);
        limiter.set_values(-1.0, 0.0, 80.0);
        Voice {
            rate: rate as f64,
            spectral: Spectral::new(rate),
            rumble: Default::default(),
            tone: Default::default(),
            ess: DeEsser::new(rate),
            squash: Squash::default(),
            makeup: Glide::new(0.0),
            power: 0.0,
            base: 0.0,
            ride: 0.0,
            level: 0.5,
            whole: Glide::new(1.0),
            known: None,
            limiter,
        }
    }
}

impl Dsp for Voice {
    fn set(&mut self, v: &[f64]) {
        let [clean, level, presence, warmth] = [v[0], v[1], v[2], v[3]].map(|x| x / 100.0);
        let r = self.rate;
        self.spectral.amount = (clean * 0.62) as f32;
        self.spectral.smoothing = 0.6;
        for (b, q) in self.rumble.iter_mut().zip(BUTTER4) {
            b.set(if clean > 0.0 { Coefs::highpass(80.0, q, r) } else { FLAT });
        }
        let c = [
            Coefs::low_shelf(190.0, warmth * 5.0, r),
            // Room boom and boxiness.
            Coefs::bell(380.0, 1.1, -3.5 * clean, r),
            Coefs::bell(3400.0, 0.8, 5.0 * presence, r),
            Coefs::high_shelf(9500.0, 4.0 * presence, r),
        ];
        for (b, c) in self.tone.iter_mut().zip(c) {
            b.set(c);
        }
        self.ess.set(&[6800.0, -26.0 - 4.0 * presence, -9.0 * (0.3 + 0.7 * presence) * f64::from(presence + clean > 0.0)]);
        self.squash.set(-17.0, 1.0 + 2.6 * level, 10.0, 6.0, 140.0, r);
        self.makeup.target = (6.0 * level + 1.5 * (2.0 * level).min(1.0)) as f32;
        self.level = level as f32;
        self.whole.target = (self.level * 2.0).min(1.0);
        self.limiter.set_values(-1.0, 0.0, 80.0);
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        self.rumble.iter_mut().for_each(|b| b.run(block));
        self.spectral.run(block);
        // The rider listens to speech only and stays still in pauses.
        let (fast, slow) = (pole(60.0, self.rate), pole(900.0, self.rate));
        // Without a measurement the gain for the whole recording is found along the way.
        let settle = if self.known.is_some() { 1.0 } else { pole(5000.0, self.rate) };
        let (mut whole, step) = self.whole.ramp(block.len() / 2);
        for f in block.chunks_exact_mut(2) {
            let e = (f[0] * f[0] + f[1] * f[1]) * 0.5;
            self.power = e + (self.power - e) * fast;
            let now = 0.5 * to_db(self.power);
            if now > -48.0 {
                let gap = (SPEECH - now).clamp(-24.0, 24.0);
                self.base = gap + (self.base - gap) * settle;
                let want = ((gap - self.base) * self.level).clamp(-14.0 * self.level, 14.0 * self.level);
                self.ride = want + (self.ride - want) * slow;
            }
            whole += step;
            let g = from_db(self.base * whole + self.ride);
            f[0] *= g;
            f[1] *= g;
        }
        self.squash.run(block, &mut self.makeup);
        self.tone.iter_mut().for_each(|b| b.run(block));
        self.ess.run(block, None);
        self.limiter.run(block, None);
    }

    fn reset(&mut self, at: i64) {
        self.spectral.reset(at);
        self.rumble.iter_mut().chain(&mut self.tone).for_each(Biquad::reset);
        self.ess.reset(at);
        self.squash.reset();
        self.makeup.reset();
        self.whole.reset();
        self.power = 0.0;
        // Gated loudness reads a little under the level of speech while it lasts, and stereo adds 3 dB to it.
        self.base = self.known.map_or(0.0, |l| (SPEECH as f64 - l + 1.0).clamp(-24.0, 24.0) as f32);
        self.ride = 0.0;
        self.limiter.reset(at);
    }

    fn latency(&self) -> usize {
        self.spectral.n + self.limiter.latency()
    }

    fn settle(&self) -> usize {
        self.latency() + (self.rate * 1.5) as usize
    }

    fn learn(&mut self, l: Arc<Learned>) {
        self.known = l.loudness;
        self.spectral.learn(l);
        self.reset(0);
    }
}
