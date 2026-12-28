use super::Dsp;
use super::clean::noise_size;
use crate::dsp::*;
use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// How far back the sound lies that the late echo is guessed from, in seconds. The voice itself has moved on by then.
const LATE: f64 = 0.05;

/// Lowers the tail that a room leaves behind a voice. In each band the power a moment ago says how loud the tail can
/// be now. What falls no faster than the room does is taken for tail, what holds or rises is left as it is.
pub struct RoomEcho {
    rate: f64,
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
    /// Running sum over the bands, one longer than there are bands.
    sum: Vec<f64>,
    /// Even power of the last moments, the newest at `at`.
    past: Vec<Vec<f32>>,
    at: usize,
    gain: Vec<f32>,
    shown: Vec<f32>,
    amount: f32,
    /// What is left of the power of a tail after [`LATE`].
    left: f32,
    /// How much of the last frame the even power keeps.
    keep: f32,
}

impl RoomEcho {
    pub fn new(rate: u32) -> Self {
        let n = noise_size(rate);
        let hop = n / 4;
        let mut plan = RealFftPlanner::<f32>::new();
        let (fwd, inv) = (plan.plan_fft_forward(n), plan.plan_fft_inverse(n));
        let bands = n / 2 + 1;
        let late = (LATE * rate as f64 / hop as f64).round().max(1.0) as usize;
        RoomEcho {
            rate: rate as f64,
            n,
            hop,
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
            sum: vec![0.0; bands + 1],
            past: vec![vec![0.0; bands]; late + 1],
            at: 0,
            gain: vec![1.0; bands],
            shown: vec![1.0; bands],
            amount: 0.6,
            left: 0.25,
            keep: 0.67,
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
    }

    fn gains(&mut self) {
        let bands = self.gain.len();
        let mut sum = 0f64;
        for (k, (l, r)) in self.spec[0].iter().zip(&self.spec[1]).enumerate() {
            sum += ((l.re * l.re + l.im * l.im + r.re * r.re + r.im * r.im) * 0.5 + 1e-14) as f64;
            self.sum[k + 1] = sum;
        }
        let last = self.at;
        self.at = (self.at + 1) % self.past.len();
        for k in 0..bands {
            // Neighbours share, more of them further up, so that a gliding voice is not taken for one that stops.
            let wide = 1 + k * 2048 / (60 * self.n);
            let (a, b) = (k.saturating_sub(wide), (k + wide + 1).min(bands));
            let now = ((self.sum[b] - self.sum[a]) / (b - a) as f64) as f32;
            self.past[self.at][k] = now + (self.past[last][k] - now) * self.keep;
        }
        if self.amount <= 0.0 {
            self.shown.fill(1.0);
            return;
        }
        let now = &self.past[self.at];
        let then = &self.past[(self.at + 1) % self.past.len()];
        let floor = from_db(-24.0 * self.amount);
        for k in 0..bands {
            // 0 for a pure tail, 1 for sound that holds its level.
            let own = (1.0 - self.left * then[k] / now[k].max(1e-20)) / (1.0 - self.left);
            self.gain[k] = own.clamp(floor, 1.0);
        }
        for k in 0..bands {
            let g = 0.5 * self.gain[k] + 0.25 * (self.gain[k.saturating_sub(1)] + self.gain[(k + 1).min(bands - 1)]);
            self.shown[k] = g + (self.shown[k] - g) * if g >= self.shown[k] { 0.15 } else { 0.6 };
        }
    }
}

impl Dsp for RoomEcho {
    fn set(&mut self, v: &[f64]) {
        self.amount = (v[0] / 100.0) as f32;
        // The share of power a room keeps over some frames, when it falls by 60 dB in v[1] seconds.
        let kept = |frames: usize| 10f64.powf(-6.0 * (frames * self.hop) as f64 / self.rate / v[1]);
        self.left = (1.1 * kept(self.past.len() - 1)).min(0.95) as f32;
        // Slower than the room itself, the even power would hide its tail.
        self.keep = (0.9 * kept(1)).min(0.75) as f32;
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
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

    fn reset(&mut self, at: i64) {
        self.input.iter_mut().chain(&mut self.output).chain(&mut self.past).for_each(|b| b.fill(0.0));
        self.fill = at.rem_euclid(self.hop as i64) as usize;
        self.shown.fill(1.0);
    }

    fn latency(&self) -> usize {
        self.n
    }

    fn settle(&self) -> usize {
        self.n * 2 + (self.rate * 0.4) as usize
    }
}
