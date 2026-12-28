//! Speech detection with Silero VAD.

use crate::models::net::{Net, flat};
use rten_tensor::Tensor;
use std::sync::OnceLock;

/// Samples per step at 16 kHz.
pub(crate) const STEP: usize = 512;
const CONTEXT: usize = 64;
const RATE: f64 = 16000.0;
/// Seconds that warm up the memory of a lane which starts inside the sound.
const WARM: usize = 48;

fn net() -> &'static Net {
    static NET: OnceLock<Net> = OnceLock::new();
    NET.get_or_init(|| Net::bundled(include_bytes!("../../assets/silero-vad.onnx")))
}

/// Chance of speech for every 32 ms.
pub(crate) fn chances(mono: &[f32]) -> Vec<f32> {
    let steps = mono.len().div_ceil(STEP);
    if steps == 0 {
        return vec![];
    }
    // Long sounds are cut into lanes that run side by side.
    let lanes = (steps / 400).clamp(1, 16);
    let per = steps.div_ceil(lanes);
    let first = |lane: usize| (lane * per) as i64 - if lane > 0 { WARM as i64 } else { 0 };
    let count = per + if lanes > 1 { WARM } else { 0 };
    let net = net();
    let (input, state, sr, out) = (net.input(0), net.input(1), net.input(2), net.outputs().to_vec());
    let mut result = vec![0.0; steps];
    net.many(|run| {
        let mut memory = Tensor::<f32>::zeros(&[2, lanes, 128]);
        for k in 0..count {
            let mut x = vec![0.0f32; lanes * (CONTEXT + STEP)];
            for (lane, row) in x.chunks_exact_mut(CONTEXT + STEP).enumerate() {
                let a = (first(lane) + k as i64) * STEP as i64 - CONTEXT as i64;
                let from = a.max(0) as usize;
                let to = ((a + row.len() as i64).max(0) as usize).min(mono.len());
                if from < to {
                    let at = (from as i64 - a) as usize;
                    row[at..at + to - from].copy_from_slice(&mono[from..to]);
                }
            }
            let x = Tensor::from_data(&[lanes, CONTEXT + STEP], x);
            let rate = Tensor::from(16000i32);
            let Ok(mut r) = run(vec![(input, x.into()), (state, memory.into()), (sr, rate.into())], &out) else { return };
            let Some(next) = r.pop().and_then(|v| v.into_tensor::<f32>()) else { return };
            memory = next;
            let Some(Ok(p)) = r.pop().map(flat) else { return };
            for (lane, p) in p.iter().enumerate() {
                let i = first(lane) + k as i64;
                if i >= (lane * per) as i64 && (i as usize) < steps.min((lane + 1) * per) {
                    result[i as usize] = *p;
                }
            }
        }
    });
    result
}

/// Joins steps into speech, with a lower bar for staying in it than for starting it.
pub(crate) fn segments(p: &[f32], seconds: f64) -> Vec<[f64; 2]> {
    const ON: f32 = 0.5;
    const OFF: f32 = 0.35;
    const MIN_GAP: usize = 4;
    const MIN_SPEECH: f64 = 0.2;
    const PAD: f64 = 0.04;
    let mut out: Vec<[f64; 2]> = vec![];
    let step = STEP as f64 / RATE;
    let mut start = None;
    let mut quiet = 0;
    for (i, v) in p.iter().chain(std::iter::repeat_n(&0.0, MIN_GAP)).enumerate() {
        match start {
            None if *v >= ON => (start, quiet) = (Some(i), 0),
            Some(s) if *v < OFF => {
                quiet += 1;
                if quiet >= MIN_GAP {
                    let (a, b) = (s as f64 * step, (i + 1 - quiet) as f64 * step);
                    if b - a >= MIN_SPEECH {
                        out.push([a, b]);
                    }
                    start = None;
                }
            }
            _ => quiet = 0,
        }
    }
    for i in 0..out.len() {
        let before = if i > 0 { (out[i][0] + out[i - 1][1]) / 2.0 } else { 0.0 };
        let after = out.get(i + 1).map_or(seconds, |n| (out[i][1] + n[0]) / 2.0);
        out[i] = [(out[i][0] - PAD).max(before), (out[i][1] + PAD).min(after).min(seconds)];
    }
    out
}
