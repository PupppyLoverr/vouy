//! Noise removal with GTCRN. The model hears 16 kHz. Its gains are applied to the full sound.

use crate::models::net::{Net, flat};
use rten::Value;
use rten_tensor::Tensor;
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use std::sync::{Arc, OnceLock};

const SIZE: usize = 512;
const HOP: usize = SIZE / 2;
const BINS: usize = SIZE / 2 + 1;

fn net() -> &'static Net {
    static NET: OnceLock<Net> = OnceLock::new();
    NET.get_or_init(|| Net::bundled(include_bytes!("../../assets/gtcrn.onnx")))
}

/// Overlapping windows with a forward and a backward transform.
struct Windows {
    size: usize,
    shape: Vec<f32>,
    there: Arc<dyn Fft<f32>>,
    back: Arc<dyn Fft<f32>>,
}

impl Windows {
    fn new(size: usize) -> Windows {
        let mut p = FftPlanner::new();
        let shape = (0..size).map(|i| (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos()).sqrt()).collect();
        Windows { size, shape, there: p.plan_fft_forward(size), back: p.plan_fft_inverse(size) }
    }

    fn take(&self, sound: &[f32], frame: usize) -> Vec<Complex32> {
        let hop = self.size / 2;
        let start = frame as i64 * hop as i64 - hop as i64;
        let mut b: Vec<Complex32> = (0..self.size)
            .map(|i| {
                let j = start + i as i64;
                let v = if j >= 0 { sound.get(j as usize).copied().unwrap_or(0.0) } else { 0.0 };
                Complex32::new(v * self.shape[i], 0.0)
            })
            .collect();
        self.there.process(&mut b);
        b
    }

    fn put(&self, mut b: Vec<Complex32>, out: &mut [f32], frame: usize) {
        let hop = self.size / 2;
        for i in 1..hop {
            b[self.size - i] = b[i].conj();
        }
        self.back.process(&mut b);
        let start = frame as i64 * hop as i64 - hop as i64;
        for (i, c) in b.iter().enumerate() {
            let j = start + i as i64;
            if j >= 0 && (j as usize) < out.len() {
                out[j as usize] += c.re / self.size as f32 * self.shape[i];
            }
        }
    }
}

/// Changes the sample rate with a windowed sinc.
fn resample(x: &[f32], from: f64, to: f64) -> Vec<f32> {
    if from == to {
        return x.to_vec();
    }
    let k = (to / from).min(1.0);
    let reach = (16.0 / k).ceil() as i64;
    let n = (x.len() as f64 * to / from).round() as usize;
    (0..n)
        .map(|i| {
            let c = i as f64 * from / to;
            let mid = c.floor() as i64;
            let (mut sum, mut norm) = (0.0f64, 0.0f64);
            for j in mid - reach + 1..=mid + reach {
                let d = (j as f64 - c) * k;
                let s = if d.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d) };
                let w = s * (0.5 + 0.5 * (std::f64::consts::PI * d / 16.0).clamp(-std::f64::consts::PI, std::f64::consts::PI).cos());
                norm += w;
                if j >= 0 && (j as usize) < x.len() {
                    sum += x[j as usize] as f64 * w;
                }
            }
            (sum / norm) as f32
        })
        .collect()
}

pub(super) fn denoise(mono: &[f32], rate: u32) -> Vec<f32> {
    if mono.is_empty() || rate < 8000 {
        return mono.to_vec();
    }
    let narrow = Windows::new(SIZE);
    // Windows cover the same time at both rates, so gains can be used one for one. The model's rate is off by less than 0.1 %.
    let size = (rate as f64 * SIZE as f64 / 16000.0 / 2.0).round() as usize * 2;
    let low = resample(mono, size as f64, SIZE as f64);
    let same = rate == 16000;
    let wide = (!same).then(|| Windows::new(size));
    let frames = low.len().div_ceil(HOP) + 1;
    let mut out = vec![0f32; mono.len()];
    let net = net();
    let ids: Vec<_> = (0..4).map(|i| net.input(i)).collect();
    let mut memory: Vec<Value> =
        vec![Tensor::<f32>::zeros(&[2, 1, 16, 16, 33]).into(), Tensor::<f32>::zeros(&[2, 3, 1, 1, 16]).into(), Tensor::<f32>::zeros(&[2, 1, 33, 16]).into()];
    for f in 0..frames {
        let mut x = narrow.take(&low, f);
        let mix: Vec<f32> = x[..BINS].iter().flat_map(|c| [c.re, c.im]).collect();
        let mut inputs = vec![(ids[0], Tensor::from_data(&[1, BINS, 1, 2], mix).into())];
        inputs.extend(ids[1..].iter().zip(memory).map(|(i, m)| (*i, m.into())));
        let Ok(mut r) = net.run(inputs, net.outputs()) else { return mono.to_vec() };
        memory = r.split_off(1);
        let Some(Ok(clean)) = r.pop().map(flat) else { return mono.to_vec() };
        let Some(wide) = &wide else {
            for (c, v) in x.iter_mut().zip(clean.chunks_exact(2)) {
                *c = Complex32::new(v[0], v[1]);
            }
            narrow.put(x, &mut out, f);
            continue;
        };
        let gain: Vec<f32> =
            x[..BINS].iter().zip(clean.chunks_exact(2)).map(|(c, v)| ((v[0] * v[0] + v[1] * v[1]) / (c.norm_sqr() + 1e-12)).sqrt().min(1.0)).collect();
        // Above 7 kHz the model says little, so the band below decides.
        let edge = BINS * 7 / 8;
        let high = gain[BINS * 5 / 8..edge].iter().sum::<f32>() / (edge - BINS * 5 / 8) as f32;
        let mut y = wide.take(mono, f);
        for (i, c) in y[..=size / 2].iter_mut().enumerate() {
            // Bins have the same width in both transforms.
            *c *= if i < edge { gain[i] } else { high };
        }
        wide.put(y, &mut out, f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_give_the_sound_back() {
        let x: Vec<f32> = (0..4000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        for size in [512, 1412] {
            let w = Windows::new(size);
            let mut out = vec![0.0; x.len()];
            for f in 0..x.len().div_ceil(size / 2) + 1 {
                w.put(w.take(&x, f), &mut out, f);
            }
            assert!(x.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-3));
        }
    }

    #[test]
    fn resampling_keeps_a_tone() {
        let x: Vec<f32> = (0..4800).map(|i| (i as f32 * 440.0 / 48000.0 * std::f32::consts::TAU).sin()).collect();
        let y = resample(&x, 48000.0, 16000.0);
        assert_eq!(y.len(), 1600);
        assert!((100..1500).all(|i| (y[i] - (i as f32 * 440.0 / 16000.0 * std::f32::consts::TAU).sin()).abs() < 0.01));
    }
}
