//! ITU-R BS.1770-5 loudness, EBU Tech 3341 and 3342.

use crate::dsp::PeakFinder;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct Loudness {
    /// LUFS over the whole sound. -70 when there is nothing to measure.
    pub integrated: f64,
    /// Loudest 0.4 s and 3 s.
    pub momentary_max: f64,
    pub short_term_max: f64,
    /// Loudness range in LU.
    pub range: f64,
    /// True peak in dBTP. -120 for silence.
    pub true_peak: f64,
}

/// Quietest value the meters show.
pub const FLOOR: f64 = -70.0;

fn lufs(energy: f64) -> f64 {
    if energy > 0.0 { -0.691 + 10.0 * energy.log10() } else { f64::NEG_INFINITY }
}

/// The two filters that stand in for the ear, with double precision state.
#[derive(Clone, Debug)]
pub struct Weighting {
    b: [f64; 3],
    a: [f64; 2],
    c: [f64; 2],
    s1: [[f64; 2]; 2],
    s2: [[f64; 2]; 2],
}

impl Weighting {
    pub fn new(rate: u32) -> Self {
        let fs = rate as f64;
        let k = (PI * 1_681.974_450_955_533 / fs).tan();
        let q = 0.707_175_236_955_419_6;
        let vh = 10f64.powf(3.999_843_853_973_347 / 20.0);
        let vb = vh.powf(0.499_666_774_154_541_6);
        let a0 = 1.0 + k / q + k * k;
        let b = [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0];
        let a = [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
        let k = (PI * 38.135_470_876_024_44 / fs).tan();
        let q = 0.500_327_037_323_877_3;
        let a0 = 1.0 + k / q + k * k;
        let c = [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
        Weighting { b, a, c, s1: [[0.0; 2]; 2], s2: [[0.0; 2]; 2] }
    }

    #[inline(always)]
    pub fn tick(&mut self, x: [f64; 2]) -> [f64; 2] {
        let mut out = [0.0; 2];
        for ch in 0..2 {
            let y = self.b[0] * x[ch] + self.s1[0][ch];
            self.s1[0][ch] = self.b[1] * x[ch] - self.a[0] * y + self.s1[1][ch];
            self.s1[1][ch] = self.b[2] * x[ch] - self.a[1] * y;
            let z = y + self.s2[0][ch];
            self.s2[0][ch] = -2.0 * y - self.c[0] * z + self.s2[1][ch];
            self.s2[1][ch] = y - self.c[1] * z;
            out[ch] = z;
        }
        out
    }

    pub fn reset(&mut self) {
        self.s1 = [[0.0; 2]; 2];
        self.s2 = [[0.0; 2]; 2];
    }
}

/// Measures as sound arrives, for live meters and export checks.
pub struct Meter {
    filter: Weighting,
    /// Samples in 100 ms.
    step: usize,
    filled: usize,
    sum: f64,
    /// Energy of the last thirty steps of 100 ms.
    recent: [f64; 30],
    steps: usize,
    /// Energy of every 0.4 s block above the absolute gate, and of every 3 s block.
    blocks: Vec<f32>,
    long: Vec<f32>,
    momentary: f64,
    short: f64,
    momentary_max: f64,
    short_max: f64,
    finder: PeakFinder,
    oversample: bool,
    peak: f32,
}

impl Meter {
    pub fn new(rate: u32) -> Self {
        Meter {
            filter: Weighting::new(rate),
            step: (rate as usize / 10).max(1),
            filled: 0,
            sum: 0.0,
            recent: [0.0; 30],
            steps: 0,
            blocks: Vec::with_capacity(4096),
            long: Vec::with_capacity(4096),
            momentary: f64::NEG_INFINITY,
            short: f64::NEG_INFINITY,
            momentary_max: f64::NEG_INFINITY,
            short_max: f64::NEG_INFINITY,
            finder: PeakFinder::new(),
            oversample: rate < 176_400,
            peak: 0.0,
        }
    }

    pub fn push(&mut self, stereo: &[f32]) {
        self.push_peaks(stereo);
        let mut rest = stereo;
        while rest.len() >= 2 {
            let n = (self.step - self.filled).min(rest.len() / 2);
            let (now, later) = rest.split_at(n * 2);
            let mut sum = 0.0;
            for f in now.chunks_exact(2) {
                let y = self.filter.tick([f[0] as f64, f[1] as f64]);
                sum += y[0] * y[0] + y[1] * y[1];
            }
            self.sum += sum;
            self.filled += n;
            rest = later;
            if self.filled == self.step {
                self.close_step();
            }
        }
    }

    fn push_peaks(&mut self, stereo: &[f32]) {
        for f in stereo.chunks_exact(2) {
            self.peak = self.peak.max(f[0].abs()).max(f[1].abs());
        }
        if self.oversample {
            self.peak = self.finder.most(stereo, self.peak);
        }
    }

    fn close_step(&mut self) {
        self.recent[self.steps % 30] = self.sum / self.step as f64;
        self.steps += 1;
        self.sum = 0.0;
        self.filled = 0;
        let last = |n: usize| (1..=n).map(|i| self.recent[(self.steps + 30 - i) % 30]).sum::<f64>() / n as f64;
        if self.steps >= 4 {
            let e = last(4);
            self.momentary = lufs(e);
            self.momentary_max = self.momentary_max.max(self.momentary);
            if self.momentary > FLOOR {
                self.blocks.push(e as f32);
            }
        }
        if self.steps >= 30 {
            let e = last(30);
            self.short = lufs(e);
            self.short_max = self.short_max.max(self.short);
            if self.short > FLOOR {
                self.long.push(e as f32);
            }
        }
    }

    /// Loudness of the last 0.4 s.
    pub fn momentary(&self) -> f64 {
        self.momentary.max(FLOOR)
    }

    /// Loudness of the last 3 s.
    pub fn short_term(&self) -> f64 {
        self.short.max(FLOOR)
    }

    /// Gated loudness so far.
    pub fn integrated(&self) -> f64 {
        let mean = |v: &mut dyn Iterator<Item = f64>| {
            let (s, n) = v.fold((0.0, 0u64), |(s, n), e| (s + e, n + 1));
            if n > 0 { s / n as f64 } else { 0.0 }
        };
        let all = mean(&mut self.blocks.iter().map(|e| *e as f64));
        lufs(mean(&mut self.blocks.iter().map(|e| *e as f64).filter(|e| *e > all * 0.1))).max(FLOOR)
    }

    fn range(&self) -> f64 {
        if self.long.is_empty() {
            return 0.0;
        }
        let gate = self.long.iter().map(|e| *e as f64).sum::<f64>() / self.long.len() as f64 * 0.01;
        let mut v: Vec<f32> = self.long.iter().copied().filter(|e| *e as f64 >= gate).collect();
        v.sort_unstable_by(f32::total_cmp);
        let at = |p: f64| lufs(v[((v.len() - 1) as f64 * p).round() as usize] as f64);
        if v.is_empty() { 0.0 } else { at(0.95) - at(0.1) }
    }

    pub fn result(&self) -> Loudness {
        Loudness {
            integrated: self.integrated(),
            momentary_max: self.momentary_max.max(FLOOR),
            short_term_max: self.short_max.max(FLOOR),
            range: self.range(),
            true_peak: (20.0 * (self.peak as f64).max(1e-6).log10()).max(-120.0),
        }
    }
}

pub fn measure(stereo: &[f32], rate: u32) -> Loudness {
    let mut m = Meter::new(rate);
    m.push(stereo);
    // Lets the last samples through the peak filter.
    let tail = [0.0; PeakFinder::LATENCY * 2];
    m.push_peaks(&tail);
    m.result()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn known_signals() {
        let one: Vec<f32> = sine(997.0, 1.0, 5.0, 48000).chunks(2).flat_map(|f| [f[0], 0.0]).collect();
        assert!((measure(&one, 48000).integrated + 3.01).abs() < 0.02);
        for rate in [44100, 48000, 96000] {
            let l = measure(&sine(1000.0, 10f64.powf(-23.0 / 20.0), 20.0, rate), rate);
            assert!((l.integrated + 22.99).abs() < 0.03, "{l:?}");
            assert!((l.momentary_max + 22.99).abs() < 0.05 && (l.short_term_max + 22.99).abs() < 0.05);
            assert!(l.range < 0.05);
        }
        let quarter: Vec<f32> = (0..48000)
            .flat_map(|i| [((i as f64 * 0.5 + 0.25) * PI).sin() as f32 * 0.5 * (i as f32 / 4000.0).min((47999 - i) as f32 / 4000.0).min(1.0); 2])
            .collect();
        let l = measure(&quarter, 48000);
        assert!((l.true_peak + 6.02).abs() < 0.1, "{}", l.true_peak);
        let s = measure(&vec![0.0; 96000], 48000);
        assert_eq!((s.integrated, s.true_peak, s.range), (FLOOR, -120.0, 0.0));
        assert!(measure(&[], 48000).integrated == FLOOR);
    }

    #[test]
    fn gating_ignores_pauses() {
        let mut v = sine(1000.0, 0.1, 10.0, 48000);
        let loud = measure(&v, 48000).integrated;
        v.extend(vec![0.0; 48000 * 2 * 10]);
        assert!((measure(&v, 48000).integrated - loud).abs() < 0.2);
    }

    #[test]
    fn agrees_with_ffmpeg() {
        let mut n = crate::dsp::Noise(3);
        let rate = 48000;
        let mut low = 0.0f32;
        let v: Vec<f32> = (0..rate * 24)
            .flat_map(|i| {
                let t = i as f64 / rate as f64;
                let env = (0.02 + 0.5 * (t * 0.7).sin().abs().powi(3)) as f32 * if (9.0..12.0).contains(&t) { 0.01 } else { 1.0 };
                low = low * 0.97 + n.next() * 0.2;
                let tone = (2.0 * PI * (200.0 + 40.0 * t) * t).sin() as f32 * 0.4;
                [(low + tone) * env, (low * 0.6 - tone + n.next() * 0.1) * env]
            })
            .collect();
        let Some(f) = ffmpeg_loudness(&v, rate) else { return };
        let l = measure(&v, rate);
        println!("ours {l:?} ffmpeg {f:?}");
        assert!((l.integrated - f[0]).abs() < 0.1 && (l.range - f[1]).abs() < 0.11 && (l.true_peak - f[2]).abs() < 0.2, "{l:?} {f:?}");
    }
}
