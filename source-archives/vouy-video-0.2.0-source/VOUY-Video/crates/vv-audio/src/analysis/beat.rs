//! Onsets, tempo, beats, bars and sections (after Ellis, "Beat tracking by dynamic programming", and Böck and Widmer,
//! "Maximum filter vibrato suppression for onset detection").

use super::{Beats, Spectra, percentile, slower};
use realfft::RealFftPlanner;

const MEL: usize = 72;

struct Flow {
    /// Frames per second.
    fps: f64,
    /// Rise of the sound in each frame.
    rise: Vec<f32>,
    /// The same below 150 Hz.
    bass: Vec<f32>,
    /// The same in four parts of the spectrum: up to 150, 500 and 2500 Hz and above.
    parts: [Vec<f32>; 4],
    /// Log energy in 24 wide bands and 12 pitch classes, per frame.
    colour: Vec<[f32; 24]>,
    pitch: Vec<[f32; 12]>,
    energy: Vec<f32>,
}

/// Attacks show up in the frames this many seconds late.
const LATE: f64 = 0.005;

/// Triangular bands on the mel scale as first bin and weights.
fn mel_bands(n: usize, rate: f64, count: usize, low: f64, high: f64) -> Vec<(usize, Vec<f32>)> {
    let mel = |f: f64| 2595.0 * (1.0 + f / 700.0).log10();
    let back = |m: f64| 700.0 * (10f64.powf(m / 2595.0) - 1.0);
    let edge = |i: usize| back(mel(low) + (mel(high) - mel(low)) * i as f64 / (count + 1) as f64) * n as f64 / rate;
    (0..count)
        .map(|i| {
            let (a, m, b) = (edge(i), edge(i + 1), edge(i + 2));
            let (from, to) = ((a.ceil() as usize).min(m.round() as usize), (b.floor() as usize).max(m.round() as usize).min(n / 2));
            let w: Vec<f32> = (from..=to)
                .map(|k| {
                    let x = k as f64;
                    (if x < m { (x - a) / (m - a) } else { (b - x) / (b - m) }).clamp(0.0, 1.0) as f32
                })
                .collect();
            // Low bands may hold a single bin that sits off their centre.
            let sum: f32 = w.iter().sum();
            if sum < 0.3 { ((m.round() as usize).min(n / 2), vec![1.0]) } else { (from, w) }
        })
        .collect()
}

fn flow(mono: &[f32], rate: u32) -> Flow {
    let (x, rate) = slower(mono, rate, 16000);
    let r = rate as f64;
    let hop = (r * 0.01).round() as usize;
    let n = 2usize.pow((r * 0.046).log2().round() as u32);
    let mut s = Spectra::new(n);
    let bands = mel_bands(n, r, MEL, 30.0, (r * 0.45).min(8000.0));
    // Pitch needs a longer window than rhythm.
    let mut fine = Spectra::new(n * 4);
    let classes: Vec<(usize, usize)> = (0..fine.power.len())
        .filter_map(|k| {
            let f = k as f64 * r / (n * 4) as f64;
            (100.0..2000.0).contains(&f).then(|| (k, (12.0 * (f / 440.0).log2()).round().rem_euclid(12.0) as usize))
        })
        .collect();
    let frames = x.len() / hop + 1;
    let part: Vec<usize> = bands
        .iter()
        .map(|(from, w)| {
            let hz = (*from as f64 + (w.len() - 1) as f64 / 2.0) * r / n as f64;
            [150.0, 500.0, 2500.0].iter().filter(|e| hz > **e).count()
        })
        .collect();
    let deep = bands.iter().take_while(|b| (b.0 as f64) * r / (n as f64) < 150.0).count().max(1);
    let mut f = Flow {
        fps: r / hop as f64,
        rise: vec![0.0; frames],
        bass: vec![0.0; frames],
        parts: std::array::from_fn(|_| vec![0.0; frames]),
        colour: vec![[0.0; 24]; frames],
        pitch: vec![[0.0; 12]; frames],
        energy: vec![0.0; frames],
    };
    let mut past: Vec<[f32; MEL]> = vec![[0.0; MEL]; 3];
    let mut chroma = [0f32; 12];
    for i in 0..frames {
        let power = s.at(&x, (i * hop) as i64);
        let mut now = [0f32; MEL];
        for (o, (from, w)) in now.iter_mut().zip(&bands) {
            let p: f32 = power[*from..].iter().zip(w).map(|(p, w)| p * w).sum();
            *o = (1.0 + 3000.0 * p.sqrt()).ln();
        }
        f.energy[i] = power.iter().sum();
        let before = past[i % 3];
        // Compared with the strongest neighbour a moment ago, so that vibrato does not look like a new note.
        for b in 0..MEL {
            let old = before[b.saturating_sub(1)..(b + 2).min(MEL)].iter().copied().fold(0.0, f32::max);
            let up = (now[b] - old).max(0.0);
            f.rise[i] += up;
            f.parts[part[b]][i] += up;
            if b < deep {
                f.bass[i] += (now[b] - before[b]).max(0.0);
            }
        }
        for (c, w) in f.colour[i].iter_mut().zip(now.chunks_exact(3)) {
            *c = w.iter().sum::<f32>() / 3.0;
        }
        past[i % 3] = now;
        if i % 5 == 0 {
            let p = fine.at(&x, (i * hop) as i64);
            chroma = [0.0; 12];
            for (k, c) in &classes {
                chroma[*c] += p[*k].sqrt();
            }
            let size = chroma.iter().map(|c| c * c).sum::<f32>().sqrt() + 1e-6;
            chroma.iter_mut().for_each(|c| *c /= size);
        }
        f.pitch[i] = chroma;
    }
    f
}

/// Takes the mean of the surroundings away and brings values to a common size.
fn standout(v: &[f32], reach: usize) -> Vec<f32> {
    let mut sum = vec![0f64; v.len() + 1];
    for (i, x) in v.iter().enumerate() {
        sum[i + 1] = sum[i] + *x as f64;
    }
    let mut out: Vec<f32> = (0..v.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(reach), (i + reach + 1).min(v.len()));
            (v[i] - ((sum[b] - sum[a]) / (b - a) as f64) as f32).max(0.0)
        })
        .collect();
    let size = (out.iter().map(|x| x * x).sum::<f32>() / out.len().max(1) as f32).sqrt() + 1e-6;
    out.iter_mut().for_each(|x| *x /= size);
    out
}

pub fn onsets(mono: &[f32], rate: u32) -> Vec<(f64, f32)> {
    if mono.len() < rate as usize / 10 || percentile(&mono.iter().map(|x| x.abs()).collect::<Vec<_>>(), 1.0) < 1e-5 {
        return vec![];
    }
    let f = flow(mono, rate);
    let v = &f.rise;
    let big = percentile(v, 0.995).max(4.0);
    let loud = percentile(&f.energy, 0.97);
    let (near, wide) = (3, 40);
    let mut out: Vec<(f64, f32)> = vec![];
    for i in 0..v.len() {
        let around = &v[i.saturating_sub(near)..(i + near + 1).min(v.len())];
        if around.iter().any(|x| *x > v[i]) || v[i] < big * 0.06 {
            continue;
        }
        let back = &v[i.saturating_sub(wide)..(i + wide / 4).min(v.len())];
        let mean = back.iter().sum::<f32>() / back.len() as f32;
        if v[i] < mean * 1.8 + big * 0.04 {
            continue;
        }
        // A file that opens in the middle of a room tone or a held note does not open with a hit.
        if i < 3 && f.energy.iter().take(8).copied().fold(0.0, f32::max) < loud * 0.02 {
            continue;
        }
        let at = attack(mono, rate, i as f64 / f.fps);
        if out.last().is_some_and(|l| at - l.0 < 0.045) {
            let l = out.last_mut().unwrap();
            l.1 = l.1.max((v[i] / big).min(1.0));
            continue;
        }
        out.push((at, (v[i] / big).min(1.0)));
    }
    out
}

/// The exact place of an attack near a time: where energy rises the most against what came just before.
fn attack(x: &[f32], rate: u32, near: f64) -> f64 {
    let r = rate as f64;
    let hop = (r * 0.001).max(1.0) as usize;
    let first = ((near - 0.03) * r).max(0.0) as usize / hop;
    let last = (((near + 0.05) * r) as usize / hop).min(x.len() / hop);
    let energy = |h: usize| {
        let s = &x[h * hop..((h + 1) * hop).min(x.len())];
        // Differences weigh the treble, where attacks show first.
        s.windows(2).map(|w| (w[1] - w[0]).powi(2) + 0.02 * w[1] * w[1]).sum::<f32>()
    };
    let e: Vec<f32> = (first.saturating_sub(12)..last).map(energy).collect();
    let offset = first - first.saturating_sub(12);
    let loud = e.iter().copied().fold(0.0, f32::max);
    let mut best = (0f32, near);
    for i in offset..e.len().saturating_sub(3) {
        let after = e[i..i + 3].iter().sum::<f32>() / 3.0;
        let before = e[i.saturating_sub(12)..i].iter().sum::<f32>() / i.clamp(1, 12) as f32;
        let score = (after - before).max(0.0) / (loud + 1e-12) * ((after + 1e-9) / (before + loud * 0.003 + 1e-9)).ln().max(0.0);
        if score > best.0 * 1.02 {
            best = (score, ((first + i - offset) * hop) as f64 / r);
        }
    }
    best.1
}

/// Correlation of a curve with itself for shifts up to `most`.
fn echo(v: &[f32], most: usize) -> Vec<f32> {
    let n = (v.len() + most).next_power_of_two();
    let mut p = RealFftPlanner::<f32>::new();
    let (fwd, inv) = (p.plan_fft_forward(n), p.plan_fft_inverse(n));
    let mean = v.iter().sum::<f32>() / v.len().max(1) as f32;
    let mut t = fwd.make_input_vec();
    t.iter_mut().zip(v).for_each(|(t, x)| *t = x - mean);
    let mut s = fwd.make_output_vec();
    fwd.process(&mut t, &mut s).ok();
    s.iter_mut().for_each(|c| *c = realfft::num_complex::Complex::new(c.norm_sqr(), 0.0));
    inv.process(&mut s, &mut t).ok();
    let zero = t[0].max(1e-9);
    // Long shifts overlap less, which is made up for.
    (0..=most.min(v.len().saturating_sub(1))).map(|k| t[k] / zero * v.len() as f32 / (v.len() - k) as f32).collect()
}

fn between(v: &[f32], x: f64) -> f32 {
    let k = x as usize;
    let t = (x - k as f64) as f32;
    match (v.get(k), v.get(k + 1)) {
        (Some(a), Some(b)) => a + (b - a) * t,
        _ => 0.0,
    }
}

/// The highest value near a shift. Real beats wander a little.
fn peak_near(v: &[f32], x: f64, width: f64) -> f32 {
    (-2..=2).map(|i| between(v, (x + width * i as f64 / 2.0).max(0.0))).fold(f32::MIN, f32::max)
}

/// How well a beat length fits a correlation curve.
fn fit(echo: &[f32], period: f64) -> f32 {
    let at = |k: f64| peak_near(echo, period * k, (period * k * 0.012).max(0.6));
    let weights = [(1.0, 1.0), (2.0, 0.8), (3.0, 0.35), (4.0, 0.8), (8.0, 0.4)];
    let mut sum = 0.0;
    let mut all = 0.0;
    for (k, w) in weights {
        if period * k + 1.0 < echo.len() as f64 {
            sum += at(k) * w;
            all += w;
        }
    }
    sum / f32::max(all, 1e-6)
}

fn prior(period: f64) -> f32 {
    let x = (period / 0.55).log2() / 0.75;
    (-0.5 * x * x).exp() as f32
}

pub fn beats(mono: &[f32], rate: u32) -> Beats {
    if (mono.len() as f64) < rate as f64 * 3.0 || percentile(&mono.iter().step_by(7).map(|x| x.abs()).collect::<Vec<_>>(), 0.99) < 1e-4 {
        return Beats::default();
    }
    let f = flow(mono, rate);
    let second = f.fps;
    let near = second as usize / 2;
    let mut both = vec![0f32; f.rise.len()];
    for (p, w) in f.parts.iter().zip([0.7, 0.3, 0.4, 0.4]) {
        both.iter_mut().zip(standout(p, near)).for_each(|(o, x)| *o += w * x.min(4.0));
    }
    both.iter_mut().zip(standout(&f.bass, near)).for_each(|(o, x)| *o += 0.5 * x.min(4.0));
    let curve = standout(&both, near);

    let whole = echo(&curve, (second * 9.0) as usize);
    let mut best = (f32::MIN, 0.5);
    let mut period: f64 = 0.25;
    while period <= 1.5 {
        let s = fit(&whole, period * second) * prior(period);
        if s > best.0 {
            best = (s, period);
        }
        period *= 1.003;
    }
    // The first look is broad. Up close the exact length counts.
    let mut close = (f32::MIN, best.1);
    for k in -30..=30 {
        let p = best.1 * 1.001f64.powi(k);
        let s = (1..=12).map(|k| between(&whole, p * second * k as f64)).sum();
        if s > close.0 {
            close = (s, p);
        }
    }
    let mut main = close.1;
    let (mut frames, mut local) = path(&curve, main, second);
    // The best fit may count half beats as well.
    if weak_beats(&curve, &frames) < 0.45 && 60.0 / main > 112.0 {
        main *= 2.0;
        (frames, local) = path(&curve, main, second);
    }
    // Bass between the beats, as in much dance music, can be louder than what falls on them.
    let half: Vec<f64> = frames.windows(2).map(|w| (w[0] + w[1]) * 0.5).collect();
    let even = {
        let mut v = vec![0f32; f.rise.len()];
        for (p, w) in f.parts.iter().zip([0.15, 0.3, 0.5, 0.5]) {
            v.iter_mut().zip(standout(p, near)).for_each(|(o, x)| *o += w * x.min(4.0));
        }
        v
    };
    let power = |at: &[f64]| at.iter().map(|t| peak_near(&even, *t, 2.5)).sum::<f32>() / at.len().max(1) as f32;
    let [on, off] = [&frames, &half].map(|b| (power(b), turns(&f, b, main * second)));
    if (on.0 / off.0.max(1e-3)).ln() + (on.1 / off.1.max(1e-6)).ln() < -0.1 {
        frames = half;
    }
    let steady = fit(&whole, main * second);
    // Beats in silence before the first sound and after the last are dropped.
    let hearable = percentile(&f.energy, 0.95) * 1e-4;
    let heard = |t: f64| f.energy[(t as usize).min(f.energy.len() - 1)..].iter().take(3).any(|e| *e > hearable);
    while frames.first().is_some_and(|t| !heard(*t)) {
        frames.remove(0);
    }
    while frames.last().is_some_and(|t| !heard(*t)) {
        frames.pop();
    }
    if frames.len() < 4 {
        return Beats::default();
    }

    // Chance alone makes short sounds look a little regular.
    let sure = |fit: f32, seconds: f64| ((fit as f64 - 0.1 - 0.25 / seconds.sqrt()) / 0.3).clamp(0.0, 1.0);
    let confidence = sure(steady, mono.len() as f64 / rate as f64).max(sure(local - 0.05, 12.0));

    let bars = bars(&f, &curve, &frames);
    let sections = sections(&f, &frames, &bars);
    let seconds = |t: &f64| (t / second - LATE).max(0.0);
    let gaps: Vec<f32> = frames.windows(2).map(|w| (w[1] - w[0]) as f32).collect();
    let middle = percentile(&gaps, 0.5) as f64;
    let usual: Vec<f64> = gaps.iter().map(|g| *g as f64).filter(|g| (g / middle - 1.0).abs() < 0.12).collect();
    Beats {
        bpm: 60.0 * second * usual.len() as f64 / usual.iter().sum::<f64>().max(1e-9),
        confidence,
        beats: frames.iter().map(seconds).collect(),
        downbeats: bars.iter().map(|i| seconds(&frames[*i])).collect(),
        sections: sections.iter().map(|i| seconds(&frames[*i])).collect(),
    }
}

/// How clearly chords change right at these beats: the mean change on the best beat of four. A change half a beat away
/// does not count.
fn turns(f: &Flow, beats: &[f64], period: f64) -> f32 {
    let mut sum = [0f32; 4];
    let mut count = [1e-6f32; 4];
    for (i, t) in beats.iter().enumerate() {
        let (a, b) = (mean(&f.pitch, t - period * 0.5, *t), mean(&f.pitch, *t, t + period * 0.5));
        sum[i % 4] += 1.0 - a.iter().zip(&b).map(|(a, b)| a * b).sum::<f32>() / (size(&a) * size(&b) + 1e-6);
        count[i % 4] += 1.0;
    }
    (0..4).map(|k| sum[k] / count[k]).fold(0.0, f32::max)
}

/// How strong weak beats are against strong ones when every other beat is taken.
fn weak_beats(curve: &[f32], beats: &[f64]) -> f32 {
    let (mut weak, mut strong) = (0.0, 1e-6);
    for w in beats.chunks(8) {
        let (a, b) = w
            .iter()
            .map(|t| peak_near(curve, *t, 2.5).max(0.0))
            .enumerate()
            .fold((0.0, 0.0), |s, (i, x)| if i % 2 == 0 { (s.0 + x, s.1) } else { (s.0, s.1 + x) });
        weak += f32::min(a, b);
        strong += f32::max(a, b);
    }
    weak / strong
}

/// Beats close to one tempo, which may drift: it is measured again around every few seconds. Also gives how well the
/// tempo fits each stretch on average.
fn path(curve: &[f32], main: f64, second: f64) -> (Vec<f64>, f32) {
    let (window, step) = ((second * 12.0) as usize, (second * 3.0) as usize);
    let count = curve.len().div_ceil(step);
    let wide: Vec<(f32, f64)> = (0..count)
        .map(|i| {
            let from = (i * step).saturating_sub(window / 2);
            let part = &curve[from..(from + window).min(curve.len())];
            if part.len() < window / 2 {
                return (0.0, main);
            }
            let e = echo(part, (second * 4.5) as usize);
            let mut best = (0.0, main);
            for k in -40..=40 {
                let p = main * 1.003f64.powi(k);
                let s = fit(&e, p * second) - 0.12 * (k as f32 / 40.0).powi(2);
                if s > best.0 {
                    best = (s, p);
                }
            }
            if best.0 < 0.08 { (best.0, main) } else { best }
        })
        .collect();
    let local: Vec<f64> = (0..count)
        .map(|i| {
            let mut w: Vec<f64> = wide[i.saturating_sub(2)..(i + 3).min(count)].iter().map(|w| w.1).collect();
            w.sort_by(f64::total_cmp);
            w[w.len() / 2]
        })
        .collect();
    let fits: Vec<f32> = wide.iter().map(|w| w.0).filter(|f| *f > 0.0).collect();
    (follow(curve, |t| local[(t / step).min(count - 1)] * second), fits.iter().sum::<f32>() / fits.len().max(1) as f32)
}

/// The chain of beats that hits the most onsets while keeping an even pace.
fn follow(curve: &[f32], period: impl Fn(usize) -> f64) -> Vec<f64> {
    // A little blur forgives players who are not machines.
    let soft: Vec<f32> = (0..curve.len())
        .map(|i| {
            let g = |k: usize| curve.get(k).copied().unwrap_or(0.0);
            g(i) * 0.5 + 0.2 * (g(i + 1) + if i > 0 { g(i - 1) } else { 0.0 }) + 0.05 * (g(i + 2) + if i > 1 { g(i - 2) } else { 0.0 })
        })
        .collect();
    let mut score = vec![0f32; curve.len()];
    let mut from = vec![usize::MAX; curve.len()];
    for t in 0..curve.len() {
        let p = period(t);
        let (near, far) = ((p * 0.5) as usize, (p * 2.0) as usize);
        let mut best = (0f32, usize::MAX);
        for back in near.max(1)..=far.min(t) {
            let x = (back as f64 / p).ln() as f32;
            let s = score[t - back] - 140.0 * x * x;
            if s > best.0 {
                best = (s, t - back);
            }
        }
        score[t] = soft[t] + best.0;
        from[t] = best.1;
    }
    let last = period(curve.len() - 1) as usize;
    let mut t = (curve.len().saturating_sub(last + 1)..curve.len()).max_by(|a, b| score[*a].total_cmp(&score[*b])).unwrap_or(0);
    let mut out = vec![];
    loop {
        // Between frames, by a parabola through the peak.
        let (a, b, c) = (soft[t.saturating_sub(1)], soft[t], soft[(t + 1).min(soft.len() - 1)]);
        let bend = a - 2.0 * b + c;
        let shift = if bend < -1e-3 { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) } else { 0.0 };
        out.push(t as f64 + shift as f64);
        if from[t] == usize::MAX {
            break;
        }
        t = from[t];
    }
    out.reverse();
    out
}

/// Mean of a feature between two beats.
fn mean<const N: usize>(rows: &[[f32; N]], from: f64, to: f64) -> [f32; N] {
    let (a, b) = (from.max(0.0) as usize, (to as usize).min(rows.len()));
    let mut m = [0f32; N];
    for r in &rows[a.min(b)..b] {
        m.iter_mut().zip(r).for_each(|(m, x)| *m += x);
    }
    let n = (b - a.min(b)).max(1) as f32;
    m.map(|x| x / n)
}

fn normal(v: &mut [f32]) {
    let n = v.len().max(1) as f32;
    let m = v.iter().sum::<f32>() / n;
    let d = (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / n).sqrt() + 1e-6;
    v.iter_mut().for_each(|x| *x = (*x - m) / d);
}

/// Indices of the first beats of bars.
fn bars(f: &Flow, curve: &[f32], beats: &[f64]) -> Vec<usize> {
    let n = beats.len();
    let next = |i: usize| if i + 1 < n { beats[i + 1] } else { beats[i] + (beats[n - 1] - beats[0]) / (n - 1) as f64 };
    let chords: Vec<[f32; 12]> = (0..n).map(|i| mean(&f.pitch, beats[i], next(i))).collect();
    let mut chord: Vec<f32> = (0..n)
        .map(|i| {
            if i == 0 {
                0.0
            } else {
                1.0 - chords[i].iter().zip(&chords[i - 1]).map(|(a, b)| a * b).sum::<f32>() / (size(&chords[i]) * size(&chords[i - 1]) + 1e-6)
            }
        })
        .collect();
    let mut bass: Vec<f32> = beats.iter().map(|t| peak_near(&f.bass, *t, 2.0)).collect();
    let mut hit: Vec<f32> = beats.iter().map(|t| peak_near(curve, *t, 2.0)).collect();
    [&mut chord, &mut bass, &mut hit].into_iter().for_each(|v| normal(v));
    let first: Vec<f32> = (0..n).map(|i| chord[i].clamp(-2.0, 3.0) + 0.7 * bass[i].clamp(-2.0, 2.0) + 0.25 * hit[i].clamp(-2.0, 2.0)).collect();
    // Bars of four unless three fits clearly better.
    let (four, three) = (count_bars(&first, 4), count_bars(&first, 3));
    let score = |b: &[usize]| b.iter().map(|i| first[*i]).sum::<f32>() / b.len().max(1) as f32;
    if n >= 24 && score(&three) > score(&four) * 1.5 + 0.35 { three } else { four }
}

fn size(v: &[f32]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt()
}

/// The best way to count bars of `metre` beats, which may restart now and then at a cost.
fn count_bars(first: &[f32], metre: usize) -> Vec<usize> {
    let restart = 7.0;
    let n = first.len();
    let mut score = vec![0f32; metre];
    let mut from: Vec<Vec<u8>> = vec![];
    for (i, v) in first.iter().enumerate() {
        let mut now = vec![f32::MIN; metre];
        let mut back = vec![0u8; metre];
        for p in 0..metre {
            let gain = if p == 0 { *v } else { -*v / (metre - 1) as f32 };
            let usual = (p + metre - 1) % metre;
            now[p] = score[usual];
            back[p] = usual as u8;
            if p == 0 && i > 0 {
                for q in 0..metre {
                    if score[q] - restart > now[0] {
                        now[0] = score[q] - restart;
                        back[0] = q as u8;
                    }
                }
            }
            now[p] += gain;
        }
        score = now;
        from.push(back);
    }
    let mut p = (0..metre).max_by(|a, b| score[*a].total_cmp(&score[*b])).unwrap_or(0);
    let mut out = vec![];
    for i in (0..n).rev() {
        if p == 0 {
            out.push(i);
        }
        p = from[i][p] as usize;
    }
    out.reverse();
    out
}

/// Beats where the sound of the next bars differs from that of the bars before.
fn sections(f: &Flow, beats: &[f64], bars: &[usize]) -> Vec<usize> {
    if bars.len() < 9 {
        return vec![];
    }
    let ends: Vec<f64> = bars.iter().map(|i| beats[*i]).chain([*beats.last().unwrap()]).collect();
    let rows: Vec<Vec<f32>> = ends
        .windows(2)
        .map(|w| {
            let mut v = mean(&f.colour, w[0], w[1]).to_vec();
            v.extend(mean(&f.pitch, w[0], w[1]));
            let (a, b) = (w[0] as usize, (w[1] as usize).min(f.rise.len()));
            v.push((f.rise[a.min(b)..b].iter().sum::<f32>() / (b - a.min(b)).max(1) as f32).sqrt());
            v
        })
        .collect();
    let width = rows[0].len();
    let apart = |a: &[f32], b: &[f32]| (a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / width as f32).sqrt();
    // A change counts when it is large next to how much bars differ anyway. Chords often go round in one, two or four
    // bars, so the bars compared are those that match best. The limit is above what chance gives between two means of four.
    let usual = [1, 2, 4].map(|k| percentile(&(k..rows.len()).map(|i| apart(&rows[i], &rows[i - k])).collect::<Vec<_>>(), 0.5));
    let limit = 0.6 * (usual.into_iter().fold(f32::MAX, f32::min) + 0.05);
    let reach = 4;
    let side = |a: usize, b: usize| -> Vec<f32> { (0..width).map(|k| rows[a..b].iter().map(|r| r[k]).sum::<f32>() / (b - a) as f32).collect() };
    let news: Vec<f32> =
        (0..rows.len()).map(|i| if i == 0 { 0.0 } else { apart(&side(i.saturating_sub(reach), i), &side(i, (i + reach).min(rows.len()))) }).collect();
    // An intro or an ending of a few bars is not a section.
    (reach..(news.len() + 1).saturating_sub(3).max(reach))
        .filter(|i| news[*i] > limit && (i.saturating_sub(3)..(i + 4).min(news.len())).all(|j| news[j] < news[*i] || j == *i || j > *i && news[j] == news[*i]))
        .map(|i| bars[i])
        .collect()
}
