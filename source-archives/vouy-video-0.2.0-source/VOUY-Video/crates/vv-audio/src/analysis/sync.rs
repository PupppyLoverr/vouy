//! Finds how two recordings of the same event lie in time.

use super::{filtered, percentile, slower};
use crate::dsp::{BUTTER4, Coefs};
use realfft::RealFftPlanner;
use realfft::num_complex::Complex;

/// Rate of the curves used for the first, coarse search.
const COARSE: f64 = 200.0;

/// Attacks in four bands, each at [`COARSE`] values per second and about the same size.
fn curves(x: &[f32], rate: u32) -> Vec<Vec<f32>> {
    let r = rate as f64;
    let hop = r / COARSE;
    let n = (x.len() as f64 / hop) as usize;
    [[150.0, 500.0], [500.0, 1200.0], [1200.0, 2600.0], [2600.0, 6000.0]]
        .iter()
        .filter(|b| b[1] < r * 0.45)
        .map(|b| {
            let v = filtered(x, &[Coefs::highpass(b[0], 0.7, r), Coefs::lowpass(b[1], 0.7, r)]);
            let level: Vec<f32> = (0..n)
                .map(|i| {
                    let s = &v[(i as f64 * hop) as usize..(((i + 1) as f64 * hop) as usize).min(v.len())];
                    s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32
                })
                .collect();
            let floor = percentile(&level, 0.5) * 0.1 + 1e-10;
            let log: Vec<f32> = level.iter().map(|l| (l + floor).ln()).collect();
            // The change against the last moments, both ways. A distant microphone smears attacks but keeps their shape.
            let mut slow = log.first().copied().unwrap_or(0.0);
            let mut c: Vec<f32> = log
                .iter()
                .map(|l| {
                    let d = l - slow;
                    slow += d * 0.06;
                    d.clamp(-2.0, 4.0)
                })
                .collect();
            let m = c.iter().sum::<f32>() / n.max(1) as f32;
            let size = (c.iter().map(|x| (x - m).powi(2)).sum::<f32>() / n.max(1) as f32).sqrt() + 1e-6;
            c.iter_mut().for_each(|x| *x = (*x - m) / size);
            c
        })
        .collect()
}

/// Correlation of two signals for every shift. Index `i` stands for a shift of `i - (b.len() - 1)`. With `white` every
/// frequency counts the same, which gives sharp peaks.
fn cross(pairs: &[(&[f32], &[f32])], white: bool) -> Vec<f32> {
    let (la, lb) = pairs.iter().fold((0, 1), |m, p| (m.0.max(p.0.len()), m.1.max(p.1.len())));
    let n = (la + lb).next_power_of_two();
    let mut plan = RealFftPlanner::<f32>::new();
    let (fwd, inv) = (plan.plan_fft_forward(n), plan.plan_fft_inverse(n));
    let mut sum = fwd.make_output_vec();
    let (mut t, mut sa, mut sb) = (fwd.make_input_vec(), fwd.make_output_vec(), fwd.make_output_vec());
    for (a, b) in pairs {
        let mut turn = |x: &[f32], s: &mut Vec<Complex<f32>>| {
            t.fill(0.0);
            t[..x.len()].copy_from_slice(x);
            fwd.process(&mut t, s).ok();
        };
        turn(a, &mut sa);
        turn(b, &mut sb);
        let top = sa.iter().zip(&sb).map(|(a, b)| (a * b.conj()).norm()).fold(0f32, f32::max) * 1e-4 + 1e-12;
        for ((o, a), b) in sum.iter_mut().zip(&sa).zip(&sb) {
            let c = a * b.conj();
            *o += if white { c / (c.norm() + top) } else { c };
        }
    }
    inv.process(&mut sum, &mut t).ok();
    let k = 1.0 / n as f32;
    (0..la + lb - 1).map(|i| t[(i + n - (lb - 1)) % n] * k).collect()
}

pub fn align(a: &[f32], b: &[f32], rate: u32) -> (f64, f64) {
    let least = rate as usize / 2;
    if a.len() < least || b.len() < least {
        return (0.0, 0.0);
    }
    let ((a, r), (b, _)) = (slower(a, rate, 8000), slower(b, rate, 8000));
    let (ca, cb) = (curves(&a, r), curves(&b, r));
    let pairs: Vec<(&[f32], &[f32])> = ca.iter().zip(&cb).map(|(a, b)| (&a[..], &b[..])).collect();
    let raw = cross(&pairs, false);
    let (la, lb) = (ca[0].len() as i64, cb[0].len() as i64);
    let bands = pairs.len() as f32;
    // Short overlaps agree by chance, so a match must earn its place by lasting.
    let shorter = la.min(lb) as f32;
    let score: Vec<f32> = raw
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let shift = i as i64 - (lb - 1);
            let overlap = (la.min(shift + lb) - shift.max(0)).max(0) as f32;
            if overlap < (COARSE as f32).min(shorter * 0.5) {
                0.0
            } else {
                v / (bands * overlap.sqrt() * (overlap + COARSE as f32 * 2.0).sqrt()) * (overlap / shorter).powf(0.2)
            }
        })
        .collect();
    let mut order: Vec<usize> = vec![];
    let mut left = score.clone();
    for _ in 0..4 {
        let i = (0..left.len()).max_by(|x, y| left[*x].total_cmp(&left[*y])).unwrap_or(0);
        order.push(i);
        let gap = (COARSE * 0.25) as usize;
        left[i.saturating_sub(gap)..(i + gap).min(score.len())].fill(f32::MIN);
    }
    let noise = (score.iter().map(|x| x * x).sum::<f32>() / score.len() as f32).sqrt() + 1e-6;

    let band = |x: &[f32]| filtered(x, &[Coefs::highpass(200.0, 0.7, r as f64), Coefs::lowpass(r as f64 * 0.4, BUTTER4[0], r as f64)]);
    let (fa, fb) = (band(&a), band(&b));
    let top = score[order[0]].max(1e-6);
    let mut found: Vec<Match> = order
        .iter()
        .map(|i| {
            let shift = (*i as i64 - (lb - 1)) as f64 / COARSE;
            let overlap = (a.len() as f64 / r as f64).min(shift + b.len() as f64 / r as f64) - shift.max(0.0);
            let (fine, sharp) = refine(&fa, &fb, r as f64, shift);
            // Short overlaps look alike by chance more easily.
            let limit = 12.0 + 12.0 * (1.0 - overlap / 4.0).max(0.0);
            let near = ((sharp / limit).ln() / 3f64.ln()).clamp(0.0, 1.0);
            let coarse = ((score[*i] / noise - 6.0) / 6.0).clamp(0.0, 0.8) as f64 * (overlap / 8.0).min(1.0);
            let rank = (score[*i] / top) as f64 + sharp.max(1.0).log2() / 6.0;
            Match { shift: if near > 0.0 { fine } else { shift }, sharp, near, coarse, rank }
        })
        .collect();
    found.sort_by(|a, b| b.rank.total_cmp(&a.rank));
    let best = &found[0];
    // Loops match themselves in many places. When another place fits as well, nobody can be sure.
    let rival = found[1..].iter().filter(|m| m.near > 0.0).map(|m| m.sharp).fold(0.0, f64::max);
    let clear = if rival > 0.0 { (0.25 + 0.75 * (best.sharp / rival).log2()).clamp(0.1, 1.0) } else { 1.0 };
    (best.shift, (best.near * clear).max(best.coarse))
}

struct Match {
    shift: f64,
    sharp: f64,
    near: f64,
    coarse: f64,
    rank: f64,
}

/// Looks closely around a shift in up to 24 loud places. Gives the exact shift and how far the peak stands out.
fn refine(a: &[f32], b: &[f32], rate: f64, shift: f64) -> (f64, f64) {
    let from = (shift * rate).round() as i64;
    let (start, end) = (from.max(0), (a.len() as i64).min(from + b.len() as i64));
    // The clocks of two devices drift apart, so long recordings are matched around the middle of what they share.
    let far = ((end - start) / 2 - (rate * 150.0) as i64).max(0);
    let (start, end) = (start + far, end - far);
    let size = (rate * 3.0) as i64;
    let reach = (rate * 0.08) as i64;
    if end - start < size / 4 {
        return (shift, 0.0);
    }
    let size = size.min(end - start);
    let count = ((end - start) / size).min(60);
    let gap = if count > 1 { (end - start - size) / (count - 1) } else { 0 };
    let loud = |x: &[f32], at: i64| x[at as usize..(at + size) as usize].iter().map(|v| v * v).sum::<f32>();
    let mut places: Vec<(f32, i64)> = (0..count).map(|i| start + gap * i).map(|p| (loud(a, p).min(1e9) * loud(b, p - from), p)).collect();
    places.sort_by(|x, y| y.0.total_cmp(&x.0));
    places.truncate(24);
    let pairs: Vec<(&[f32], &[f32])> =
        places.iter().map(|p| (&a[p.1 as usize..(p.1 + size) as usize], &b[(p.1 - from) as usize..(p.1 - from + size) as usize])).collect();
    let c = cross(&pairs, true);
    let zero = size - 1;
    // Reflections and drift between two clocks spread the peak a little.
    let soft: Vec<f32> = (0..c.len()).map(|i| (i.saturating_sub(1)..(i + 2).min(c.len())).map(|k| c[k]).sum::<f32>()).collect();
    let (first, last) = ((zero - reach).max(0) as usize, ((zero + reach + 1) as usize).min(c.len()));
    let i = (first..last).max_by(|x, y| soft[*x].total_cmp(&soft[*y])).unwrap_or(zero as usize);
    // What the rest looks like, away from the peak and its reflections and where the pieces still overlap well.
    let (gap, wide) = ((rate * 0.12) as i64, size * 2 / 3);
    let rest: Vec<f32> = soft.iter().enumerate().filter(|(k, _)| (gap..wide).contains(&(*k as i64 - i as i64).abs())).map(|(_, x)| x * x).collect();
    let noise = (rest.iter().sum::<f32>() / rest.len().max(1) as f32).sqrt() + 1e-9;
    ((from + i as i64 - zero) as f64 / rate, (soft[i] / noise) as f64)
}
