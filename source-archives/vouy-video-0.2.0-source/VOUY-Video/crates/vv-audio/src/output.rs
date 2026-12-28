//! The last step before a device or a file: keeps samples within full scale and turns them into whole numbers.
//! The mixer never limits, so meters show the true level. What happens here is counted, for the interface to show.

use crate::dsp::Noise;

/// What a block needed to fit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Over {
    /// Samples that went over full scale.
    pub samples: usize,
    /// The highest level before rounding off, 1 for full scale.
    pub peak: f32,
}

/// Rounds off peaks over full scale. Only the half-waves that go over are bent, everything else passes untouched.
#[derive(Clone, Debug, Default)]
pub struct Guard {
    /// The bend of a half-wave that goes on from the last block, per channel.
    bend: [f32; 2],
}

/// Levels up to 2 keep their order. Beyond that the bend itself would fold over.
fn tame(x: f32) -> f32 {
    let a = x.abs();
    if a <= 1.5 { x } else { (1.5 + 0.5 * ((a - 1.5) * 2.0).tanh()).copysign(x) }
}

impl Guard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Works on interleaved stereo and reports what was over.
    pub fn apply(&mut self, block: &mut [f32]) -> Over {
        let mut over = Over::default();
        for x in block.iter_mut() {
            if !x.is_finite() {
                *x = 0.0;
            }
            over.peak = over.peak.max(x.abs());
            over.samples += (x.abs() > 1.0) as usize;
        }
        if over.samples == 0 && self.bend == [0.0; 2] {
            return over;
        }
        for ch in 0..2 {
            self.channel(block, ch);
        }
        over
    }

    fn channel(&mut self, block: &mut [f32], ch: usize) {
        let n = block.len() / 2;
        let at = |i: usize| i * 2 + ch;
        let mut a = self.bend[ch];
        let mut i = 0;
        // The half-wave from before keeps its bend until it crosses zero.
        while i < n && block[at(i)] * a < 0.0 {
            let x = tame(block[at(i)]);
            block[at(i)] = (x + a * x * x).clamp(-1.0, 1.0);
            i += 1;
        }
        a = 0.0;
        let first = block.get(ch).copied().unwrap_or(0.0);
        while let Some(hit) = (i..n).find(|k| block[at(*k)].abs() > 1.0) {
            let side = block[at(hit)];
            let mut start = hit;
            while start > i && block[at(start - 1)] * side >= 0.0 {
                start -= 1;
            }
            let (mut end, mut top, mut top_at) = (hit, 0f32, hit);
            while end < n && block[at(end)] * side >= 0.0 {
                let v = tame(block[at(end)]).abs();
                if v > top {
                    (top, top_at) = (v, end);
                }
                end += 1;
            }
            // The half-wave began in the last block, unbent. The bend then grows towards the peak.
            let grow = start == 0 && first * side >= 0.0 && top_at > 0;
            a = ((top - 1.0) / (top * top)).copysign(-side) * (1.0 + 2.4e-7);
            for k in start..end {
                let x = tame(block[at(k)]);
                let part = if grow && k < top_at { a * (k as f32 / top_at as f32) } else { a };
                block[at(k)] = (x + part * x * x).clamp(-1.0, 1.0);
            }
            i = end;
            if end == n {
                break;
            }
            a = 0.0;
        }
        self.bend[ch] = a;
    }
}

/// Turns samples into whole numbers with triangular dither, which hides the rounding under an even, very quiet hiss.
pub struct Rounder {
    noise: Noise,
}

impl Default for Rounder {
    fn default() -> Self {
        Rounder { noise: Noise(0x9e37_79b9_7f4a_7c15) }
    }
}

impl Rounder {
    pub fn to_i16(&mut self, samples: &[f32], out: &mut Vec<i16>) {
        out.extend(samples.iter().map(|x| {
            // Silence stays silent.
            let d = if *x == 0.0 { 0.0 } else { (self.noise.next() + self.noise.next()) * 0.5 };
            (x * 32767.0 + d).round().clamp(-32768.0, 32767.0) as i16
        }));
    }

    /// 24 bits in the low part of each number.
    pub fn to_i24(&mut self, samples: &[f32], out: &mut Vec<i32>) {
        out.extend(samples.iter().map(|x| (*x as f64 * 8_388_607.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn only_loud_waves_are_bent() {
        let mut v = sine(200.0, 0.99, 0.2, 48000);
        let quiet = v.clone();
        assert_eq!(Guard::new().apply(&mut v).samples, 0);
        assert_eq!(v, quiet);
        let loud: Vec<f32> = v.iter().enumerate().map(|(i, x)| if (4800..9600).contains(&i) { x * 1.6 } else { *x }).collect();
        for size in [128, 1000, 19200] {
            let mut w = loud.clone();
            let mut g = Guard::new();
            let mut hits = 0;
            for b in w.chunks_mut(size) {
                hits += g.apply(b).samples;
            }
            assert!(hits > 1000 && w.iter().all(|x| x.abs() <= 1.0));
            assert_eq!(w[..4700], loud[..4700]);
            let steepest = w.windows(3).map(|w| (w[2] - w[0]).abs()).fold(0.0, f32::max);
            assert!(steepest < 0.2, "{size} {steepest}");
        }
    }

    #[test]
    fn dither_keeps_tiny_tones() {
        let v = sine(1000.0, 0.4 / 32767.0, 1.0, 48000);
        let mut out = vec![];
        Rounder::default().to_i16(&v, &mut out);
        let back: Vec<f32> = out.iter().step_by(2).map(|x| *x as f32).collect();
        assert!((tone(&back, 1000.0, 48000) - 0.4).abs() < 0.05);
    }
}
