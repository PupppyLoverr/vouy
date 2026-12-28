//! Finds beats, silence and speech-like sound. Input is mono.

mod beat;
mod sync;

use crate::dsp::{BUTTER4, Biquad, Coefs, hann};
use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use std::sync::Arc;

pub fn to_mono(stereo: &[f32]) -> Vec<f32> {
    stereo.chunks_exact(2).map(|s| (s[0] + s[1]) * 0.5).collect()
}

/// Power spectra of short windows.
struct Spectra {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    time: Vec<f32>,
    spec: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    power: Vec<f32>,
}

impl Spectra {
    fn new(n: usize) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(n);
        Spectra { window: hann(n), time: fft.make_input_vec(), spec: fft.make_output_vec(), scratch: fft.make_scratch_vec(), power: vec![0.0; n / 2 + 1], fft }
    }

    /// Power in each band around sample `middle`, scaled so that a full sine reads 1. Silence lies outside the input.
    fn at(&mut self, x: &[f32], middle: i64) -> &[f32] {
        let n = self.window.len();
        let from = middle - n as i64 / 2;
        for (i, (t, w)) in self.time.iter_mut().zip(&self.window).enumerate() {
            let k = from + i as i64;
            *t = if k >= 0 { x.get(k as usize).copied().unwrap_or(0.0) * w } else { 0.0 };
        }
        self.fft.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch).ok();
        let k = (4.0 / n as f32).powi(2);
        for (p, c) in self.power.iter_mut().zip(&self.spec) {
            *p = c.norm_sqr() * k;
        }
        &self.power
    }
}

/// Filters a mono signal.
fn filtered(x: &[f32], filters: &[Coefs]) -> Vec<f32> {
    let mut v: Vec<f32> = x.iter().flat_map(|x| [*x, 0.0]).collect();
    filters.iter().for_each(|c| Biquad::with(*c).run(&mut v));
    v.chunks_exact(2).map(|f| f[0]).collect()
}

/// Brings a signal near a lower rate by a whole factor.
fn slower(x: &[f32], rate: u32, target: u32) -> (Vec<f32>, u32) {
    let k = (rate / target).max(1) as usize;
    if k == 1 {
        return (x.to_vec(), rate);
    }
    let r = rate as f64;
    let v = filtered(x, &BUTTER4.map(|q| Coefs::lowpass(r / k as f64 * 0.42, q, r)));
    (v.into_iter().step_by(k).collect(), rate / k as u32)
}

fn percentile(values: &[f32], p: f64) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    *v.select_nth_unstable_by(i, f32::total_cmp).1
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SilenceRules {
    /// dB below the speech level. The level is measured, not fixed.
    pub threshold: f64,
    /// Shortest pause to report, in seconds.
    pub min_silence: f64,
    /// Sound kept on each side of speech.
    pub padding: f64,
}

impl Default for SilenceRules {
    fn default() -> Self {
        SilenceRules { threshold: 28.0, min_silence: 0.45, padding: 0.12 }
    }
}

/// Quiet parts as start and end seconds.
pub fn silences(mono: &[f32], rate: u32, rules: &SilenceRules) -> Vec<[f64; 2]> {
    let r = rate.max(1000) as f64;
    let length = mono.len() as f64 / r;
    let (hop, size) = ((r * 0.01) as usize, (r * 0.02) as usize);
    if mono.len() < size * 4 {
        return vec![];
    }
    // Rumble and hum say nothing about speech.
    let v = filtered(mono, &BUTTER4.map(|q| Coefs::highpass(110.0, q, r)));
    let level: Vec<f32> = (0..=(v.len() - size) / hop)
        .map(|i| {
            let w = &v[i * hop..i * hop + size];
            10.0 * (w.iter().map(|x| x * x).sum::<f32>() / size as f32 + 1e-12).log10()
        })
        .collect();
    let top = percentile(&level, 0.95);
    if top < -65.0 {
        return if length >= rules.min_silence { vec![[0.0, length]] } else { vec![] };
    }
    let loud: Vec<f32> = level.iter().filter(|l| **l > top - 20.0).map(|l| 10f32.powf(l / 10.0)).collect();
    let speech = 10.0 * (loud.iter().sum::<f32>() / loud.len().max(1) as f32).log10();
    // The room is never quieter than its quietest moments. In a noisy room the threshold rises above the noise, but
    // stays clear of quiet syllables.
    let floor = percentile(&level, 0.04);
    let threshold = (speech - rules.threshold as f32).max((floor + 6.0).min(speech - 12.0));

    let mut runs: Vec<[usize; 2]> = vec![];
    for (i, l) in level.iter().enumerate() {
        if *l > threshold {
            match runs.last_mut() {
                Some(r) if r[1] + 3 >= i => r[1] = i,
                _ => runs.push([i, i]),
            }
        }
    }
    // Clicks and knocks: over within a moment and with nothing close to them.
    let alone = |k: usize| (k == 0 || runs[k][0] - runs[k - 1][1] > 15) && (k + 1 == runs.len() || runs[k + 1][0] - runs[k][1] > 15);
    let kept: Vec<[f64; 2]> =
        (0..runs.len()).filter(|k| runs[*k][1] - runs[*k][0] > 5 || !alone(*k)).map(|k| [runs[k][0] as f64 * 0.01, runs[k][1] as f64 * 0.01 + 0.02]).collect();

    let mut out = vec![];
    let mut from = 0.0;
    for (i, next) in kept.iter().map(|k| Some(*k)).chain([None]).enumerate() {
        let to = next.map_or(length, |k| k[0]);
        // There is no speech to protect at the ends of the file.
        let a = if i == 0 { from } else { from + rules.padding };
        let b = if next.is_none() { to } else { to - rules.padding };
        if to - from >= rules.min_silence && b - a > 0.02 {
            out.push([a, b]);
        }
        from = next.map_or(to, |k| k[1]);
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Beats {
    pub bpm: f64,
    /// 0 to 1.
    pub confidence: f64,
    pub beats: Vec<f64>,
    /// First beats of bars.
    pub downbeats: Vec<f64>,
    /// Seconds where the music changes section, such as a drop.
    pub sections: Vec<f64>,
}

pub fn beats(mono: &[f32], rate: u32) -> Beats {
    beat::beats(mono, rate)
}

/// Sudden sounds: seconds and strength from 0 to 1.
pub fn onsets(mono: &[f32], rate: u32) -> Vec<(f64, f32)> {
    beat::onsets(mono, rate)
}

/// How far `b` starts after `a` in seconds, and a confidence from 0 to 1. For multicam sync.
pub fn align(a: &[f32], b: &[f32], rate: u32) -> (f64, f64) {
    sync::align(a, b, rate)
}

/// Loudness steps for the audio visual generator, 0 to 1 from low to high.
pub fn spectrum(mono: &[f32], rate: u32, bands: usize) -> Vec<f32> {
    if mono.len() < 64 || bands == 0 {
        return vec![0.0; bands];
    }
    let n = mono.len().min(8192);
    let mut s = Spectra::new(n);
    let mut power = vec![0f32; n / 2 + 1];
    let count = (mono.len() - n).div_ceil(n / 2) + 1;
    for i in 0..count {
        let middle = (i * n / 2).min(mono.len() - n) + n / 2;
        power.iter_mut().zip(s.at(mono, middle as i64)).for_each(|(p, x)| *p += x / count as f32);
    }
    let (low, high) = (40f64, 16000f64.min(rate as f64 * 0.45));
    let edge = |i: usize| low * (high / low).powf(i as f64 / bands as f64);
    let bin = n as f64 / rate as f64;
    (0..bands)
        .map(|i| {
            let (f0, f1) = (edge(i), edge(i + 1));
            let (a, b) = (f0 * bin, f1 * bin);
            // Narrow bands fall between two bins and are read between them. Wide ones show their strongest part.
            let p = if b - a < 2.0 {
                let x = (a + b) * 0.5;
                let k = x as usize;
                let t = (x - k as f64) as f32;
                power[k] * (1.0 - t) + power[(k + 1).min(n / 2)] * t
            } else {
                power[a.round() as usize..(b.round() as usize).min(n / 2)].iter().copied().fold(0.0, f32::max)
            };
            // Music falls by about 4 dB per octave. Evened out, every band moves.
            let tilt = 4.0 * ((f0 * f1).sqrt() / 1000.0).log2();
            ((10.0 * (p as f64 + 1e-12).log10() + tilt + 62.0) / 56.0).clamp(0.0, 1.0) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests;
