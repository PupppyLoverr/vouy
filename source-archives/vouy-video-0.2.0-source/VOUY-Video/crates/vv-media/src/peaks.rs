use crate::{AudioReader, MediaError, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Peak levels for drawing a waveform.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Peaks {
    pub per_second: u32,
    /// Smallest and largest sample of both channels in each step.
    pub values: Vec<[f32; 2]>,
}

/// `progress` gets 0 to 1 and returns false to stop.
pub fn read_peaks(path: &Path, per_second: u32, progress: &dyn Fn(f64) -> bool) -> Result<Peaks> {
    let per_second = per_second.clamp(1, 48_000);
    // Reading at the file's own rate skips the resampler.
    let rate = crate::probe(path)?.1.sample_rate.clamp(8000, 192_000);
    let mut reader = AudioReader::open(path, rate)?;
    let len = reader.len();
    let steps = (len as u128 * per_second as u128).div_ceil(rate as u128) as usize;
    let mut values = vec![[0.0f32; 2]; steps];
    let mut buf = vec![0.0f32; rate as usize * 2];
    let mut at = 0i64;
    while at < len {
        if !progress(at as f64 / len as f64) {
            return Err(MediaError::Cancelled);
        }
        reader.read(at, &mut buf)?;
        let n = ((len - at).min(rate as i64)) as usize;
        // The buffer holds one second, so step borders fall at the same places in each.
        let base = (at / rate as i64) as usize * per_second as usize;
        for s in 0..per_second as usize {
            let (a, b) = (s * rate as usize / per_second as usize, ((s + 1) * rate as usize / per_second as usize).min(n));
            if a >= b || base + s >= steps {
                continue;
            }
            let part = &buf[a * 2..b * 2];
            let lo = part.iter().fold(f32::MAX, |m, v| m.min(*v));
            let hi = part.iter().fold(f32::MIN, |m, v| m.max(*v));
            values[base + s] = [lo, hi];
        }
        at += rate as i64;
    }
    progress(1.0);
    Ok(Peaks { per_second, values })
}
