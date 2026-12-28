//! Log-mel pictures of sound, the way Whisper wants them.

use rayon::prelude::*;
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use std::sync::{Arc, LazyLock};

pub(crate) const HOP: usize = 160;
const SIZE: usize = 400;
const BINS: usize = SIZE / 2 + 1;

/// Slaney's mel scale: straight below 1 kHz, logarithmic above.
fn to_hz(mel: f64) -> f64 {
    if mel < 15.0 { mel * 200.0 / 3.0 } else { 1000.0 * ((mel - 15.0) * (6.4f64).ln() / 27.0).exp() }
}

fn to_mel(hz: f64) -> f64 {
    if hz < 1000.0 { hz * 3.0 / 200.0 } else { 15.0 + (hz / 1000.0).ln() * 27.0 / (6.4f64).ln() }
}

/// First bin and weights of each band.
type Bands = Vec<(usize, Vec<f32>)>;

fn bands(mels: usize) -> Bands {
    let top = to_mel(8000.0);
    let edge: Vec<f64> = (0..mels + 2).map(|i| to_hz(top * i as f64 / (mels + 1) as f64)).collect();
    (0..mels)
        .map(|m| {
            let (l, c, r) = (edge[m], edge[m + 1], edge[m + 2]);
            let w: Vec<f32> = (0..BINS)
                .map(|b| {
                    let f = b as f64 * 16000.0 / SIZE as f64;
                    (((f - l) / (c - l)).min((r - f) / (r - c)).max(0.0) * 2.0 / (r - l)) as f32
                })
                .collect();
            let a = w.iter().position(|v| *v > 0.0).unwrap_or(0);
            let b = w.iter().rposition(|v| *v > 0.0).map_or(a, |b| b + 1);
            (a, w[a..b].to_vec())
        })
        .collect()
}

/// The largest model hears finer bands than the others.
static COARSE: LazyLock<Bands> = LazyLock::new(|| bands(80));
static FINE: LazyLock<Bands> = LazyLock::new(|| bands(128));

static WINDOW: LazyLock<Vec<f32>> = LazyLock::new(|| (0..SIZE).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / SIZE as f64).cos()) as f32).collect());
static PLAN: LazyLock<Arc<dyn Fft<f32>>> = LazyLock::new(|| FftPlanner::new().plan_fft_forward(SIZE));

/// `mels` rows of `frames` values, 80 or 128. Sound past the end counts as silence.
pub(crate) fn log_mel(mono: &[f32], frames: usize, mels: usize) -> Vec<f32> {
    let bands: &Bands = if mels == 128 { &FINE } else { &COARSE };
    let n = mono.len() as i64;
    let at = |i: i64| -> f32 {
        // The picture is centred, so the first window is mirrored at the start.
        let i = if i < 0 { -i } else { i };
        if i < n { mono[i as usize] } else { 0.0 }
    };
    let mut columns = vec![0f32; frames * mels];
    columns.par_chunks_mut(mels * 64).enumerate().for_each(|(k, part)| {
        let mut buf = vec![Complex32::default(); SIZE];
        let mut scratch = vec![Complex32::default(); PLAN.get_inplace_scratch_len()];
        for (j, col) in part.chunks_exact_mut(mels).enumerate() {
            let start = ((k * 64 + j) * HOP) as i64 - (SIZE / 2) as i64;
            for (i, (b, w)) in buf.iter_mut().zip(WINDOW.iter()).enumerate() {
                *b = Complex32::new(at(start + i as i64) * w, 0.0);
            }
            PLAN.process_with_scratch(&mut buf, &mut scratch);
            for (o, (a, w)) in col.iter_mut().zip(bands.iter()) {
                *o = w.iter().zip(&buf[*a..]).map(|(w, c)| w * c.norm_sqr()).sum::<f32>().max(1e-10).log10();
            }
        }
    });
    let top = columns.iter().copied().fold(f32::MIN, f32::max) - 8.0;
    let mut out = vec![0f32; frames * mels];
    out.par_chunks_mut(frames).enumerate().for_each(|(m, row)| {
        for (t, o) in row.iter_mut().enumerate() {
            *o = (columns[t * mels + m].max(top) + 4.0) / 4.0;
        }
    });
    out
}
