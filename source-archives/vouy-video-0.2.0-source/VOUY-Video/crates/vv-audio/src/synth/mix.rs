//! Plays the score, places each part, and finishes the mix.

use super::compose::{Score, Track};
use super::dsp::*;
use super::instruments::{Inst, body, play};
use super::{Mood, sfx};
use rayon::prelude::*;

/// Where a finished track sits, in dB per octave band from 31.5 Hz up. A mean of released music of these kinds.
const SHAPE: [f64; 10] = [-15.0, -8.5, -6.5, -7.8, -10.5, -13.5, -15.5, -17.0, -19.0, -23.0];

pub fn render(s: &Score, rate: u32) -> Buf {
    let len = (s.seconds * rate as f64).round() as usize;
    let mut dry = silence(len);
    let mut hall = silence(len);
    let mut room = silence(len);
    let mut late = silence(len);
    let mut rng = Rng::new(s.seed);

    let seeds: Vec<u64> = s.tracks.iter().map(|_| rng.next()).collect();
    // Several parts at once, fewer when each takes a lot of memory.
    let at_once = if s.seconds > 400.0 {
        1
    } else if s.seconds > 150.0 {
        2
    } else {
        4
    };
    for (tracks, seeds) in s.tracks.chunks(at_once).zip(seeds.chunks(at_once)) {
        let done: Vec<Option<(Buf, f32)>> = tracks.par_iter().zip(seeds).map(|(t, seed)| track(s, t, rate, len, *seed)).collect();
        for (t, done) in tracks.iter().zip(done) {
            let (p, Some((b, g))) = (&t.part, done) else { continue };
            mix_at(&mut dry, &b, 0, g);
            for (bus, send) in [(&mut hall, p.hall), (&mut room, p.room), (&mut late, p.echo)] {
                if send > 0.0 {
                    mix_at(bus, &b, 0, g * send as f32);
                }
            }
        }
    }

    for e in &s.extras {
        let Some(r) = super::sounds().iter().find(|r| r.id == e.sound) else { continue };
        let secs = (e.seconds > 0.0).then_some(e.seconds);
        let hit = super::sound_hit(r, secs);
        let b = sfx::make(r, secs, rate, rng.next());
        let g = db(e.level + 3.0 - 20.0 + 14.0);
        let at = ((e.at - hit) * rate as f64).round() as i64;
        mix_at(&mut dry, &b, at, g);
        mix_at(&mut hall, &b, at, g * 0.12);
    }

    // Echoes a dotted eighth apart, then into the same hall.
    if peak(&late) > 0.0 {
        let e = echo(&late, rate, s.spb * 0.75, 0.42, 3200.0);
        mix_at(&mut dry, &e, 0, 0.8);
        mix_at(&mut hall, &e, 0, 0.25);
    }
    drop(late);
    let big = match s.mood {
        Mood::Cinematic | Mood::Trailer | Mood::Tense => Space { decay: 3.4, ..Space::HALL },
        Mood::Emotional | Mood::Calm => Space { decay: 3.0, ..Space::HALL },
        Mood::LoFi => Space { decay: 1.4, high: 0.35, ..Space::PLATE },
        _ => Space { decay: 1.9, ..Space::PLATE },
    };
    for (mut bus, space, low, wet) in [(hall, big, 220.0, 1.0), (room, Space::ROOM, 160.0, 0.9)] {
        if peak(&bus) == 0.0 {
            continue;
        }
        high_pass(&mut bus, rate, low);
        let w = reverb(&bus, rate, space, s.seed ^ space.decay.to_bits(), len);
        mix_at(&mut dry, &w, 0, wet);
    }
    let mut b = dry;
    if s.mood == Mood::LoFi {
        b = wow(&b, rate);
        let drive = 1.0 + 0.5 * (0.5 / peak(&b).max(0.05)) as f64;
        saturate(&mut b, rate, drive, 0.04);
        low_pass(&mut b, rate, 11000.0);
    }
    finish(&mut b, rate, s);
    b
}

/// One part, played and shaped, with the gain that puts it at its place in the mix.
fn track(s: &Score, t: &Track, rate: u32, len: usize, seed: u64) -> Option<(Buf, f32)> {
    let p = &t.part;
    let mut b = play(p.inst, &t.notes, rate, len, seed);
    body(p.inst, &mut b, rate);
    high_pass(&mut b, rate, p.cut.0);
    if p.open {
        // Dull when quiet, bright when loud.
        sweep(&mut b, rate, Mode::Low, |t| (glide(900.0, p.cut.1, 0.12 + 0.88 * line(&s.energy, t)), 0.7));
    } else {
        low_pass(&mut b, rate, p.cut.1);
    }
    if p.wide != 1.0 {
        width(&mut b, p.wide);
    }
    if p.pan != 0.0 {
        pan(&mut b, |_| p.pan, rate);
    }
    // Drums by their peak, everything else by how loud it is while it plays.
    let now = if p.inst.is_drum() { 20.0 * (peak(&b) as f64).max(1e-6).log10() + 14.0 } else { gated(&power_steps(&b, rate), 12.0) };
    if !now.is_finite() || now < -90.0 {
        return None;
    }
    if p.duck > 0.0 && !s.kicks.is_empty() {
        duck(&mut b, rate, &s.kicks, p.duck, s.spb);
    }
    // Metal and shakers sit a little forward: they carry most of the top octaves.
    let up = if matches!(p.inst, Inst::Hat | Inst::HatOpen | Inst::Shaker | Inst::Tambourine) { 4.0 } else { 0.0 };
    Some((b, db(-20.0 + p.level + up - now)))
}

fn line(points: &[(f64, f64)], t: f64) -> f64 {
    let i = points.partition_point(|p| p.0 <= t);
    if i == 0 {
        return points.first().map_or(0.5, |p| p.1);
    }
    if i == points.len() {
        return points[i - 1].1;
    }
    let (a, b) = (points[i - 1], points[i]);
    lerp(a.1, b.1, ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0))
}

/// Dips on every kick and swells back over most of a beat.
fn duck(b: &mut Buf, rate: u32, kicks: &[f64], depth: f64, beat: f64) {
    let back = (beat * 0.62).min(0.42);
    let mut i = 0;
    let state = std::cell::RefCell::new(&mut i);
    gain(
        b,
        |t| {
            let mut i = state.borrow_mut();
            while **i < kicks.len() && kicks[**i] <= t {
                **i += 1;
            }
            let since = if **i == 0 { 1.0 } else { t - kicks[**i - 1] };
            let ahead = kicks.get(**i).map_or(1.0, |k| k - t);
            let dip = (1.0 - smooth(since / back)).max(1.0 - smooth(ahead / 0.006));
            1.0 - depth * dip
        },
        rate,
    );
}

/// The slow pitch drift of worn tape.
fn wow(b: &Buf, rate: u32) -> Buf {
    let sr = rate as f64;
    (0..b.len())
        .map(|i| {
            let t = i as f64 / sr;
            let d = 0.0016 + 0.0011 * (std::f64::consts::TAU * 0.55 * t).sin() + 0.00005 * (std::f64::consts::TAU * 6.3 * t).sin();
            let x = i as f64 - d * sr;
            if x < 0.0 {
                return [0.0; 2];
            }
            let (k, f) = (x as usize, x.fract() as f32);
            let (a, c) = (b[k], b[(k + 1).min(b.len() - 1)]);
            [a[0] + (c[0] - a[0]) * f, a[1] + (c[1] - a[1]) * f]
        })
        .collect()
}

/// Share of the power in each octave from 31.5 Hz to 16 kHz, in dB.
pub fn octaves(b: &Buf, rate: u32) -> [f64; 10] {
    const N: usize = 8192;
    let mut sum = [1e-12f64; 10];
    if b.len() < N {
        return SHAPE;
    }
    let count = (b.len() / N).clamp(1, 240);
    for w in 0..count {
        let at = (b.len() - N) * w / count.max(2).saturating_sub(1).max(1);
        let at = at.min(b.len() - N);
        let mut d: Vec<[f32; 2]> = (0..N)
            .map(|i| {
                let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos() as f32;
                [(b[at + i][0] + b[at + i][1]) * 0.5 * h, 0.0]
            })
            .collect();
        fft(&mut d, false);
        for (i, x) in d.iter().enumerate().take(N / 2).skip(2) {
            let f = i as f64 * rate as f64 / N as f64;
            let o = (f / 31.5).log2().round();
            if (0.0..10.0).contains(&o) {
                sum[o as usize] += (x[0] * x[0] + x[1] * x[1]) as f64;
            }
        }
    }
    let all: f64 = sum.iter().sum();
    sum.map(|s| 10.0 * (s / all).log10())
}

/// Adds overtones of the upper middle where the top octaves are thin, as tape and valves do.
fn sparkle(b: &mut Buf, rate: u32, want8: f64, want16: f64) {
    let now = octaves(b, rate);
    let mut air = b.clone();
    high_pass(&mut air, rate, 2600.0);
    let rms = (air.iter().map(|x| (x[0] * x[0] + x[1] * x[1]) as f64).sum::<f64>() / air.len().max(1) as f64).sqrt();
    if rms < 1e-6 {
        return;
    }
    let k = (1.6 / rms) as f32;
    air.iter_mut().for_each(|x| *x = x.map(|v| warm(v * k + 0.35) - warm(0.35)));
    high_pass(&mut air, rate, 7000.0);
    low_pass(&mut air, rate, 17500.0);
    let made = octaves(&air, rate);
    let total = |b: &Buf| 10.0 * (b.iter().map(|x| ((x[0] + x[1]) * (x[0] + x[1])) as f64).sum::<f64>() + 1e-12).log10();
    let (all, top) = (total(b), total(&air));
    // Go most of the way to the wanted level, with a limit so that it never sounds like fizz.
    let gap = |want: f64, now: f64| 10.0 * (10f64.powf((want - 3.0) / 10.0) - 10f64.powf(now / 10.0)).max(1e-7).log10();
    let g8 = gap(want8, now[8]) + all - (made[8] + top);
    let g16 = gap(want16, now[9]) + all - (made[9] + top);
    mix_at(b, &air, 0, db(g8.min(g16).min(all - top - 16.0)));
}

fn finish(b: &mut Buf, rate: u32, s: &Score) {
    high_pass_soft(b, rate, 26.0);
    mono_lows(b, rate, 110.0);
    // Lean the balance toward finished music, but never far: a solo piano should stay one.
    let tilt = match s.mood {
        Mood::LoFi => [0.0, 0.5, 0.5, 0.5, 0.0, 0.0, -1.0, -3.0, -6.0, -8.0],
        Mood::Calm | Mood::Emotional => [-5.0, -3.0, 0.0, 0.5, 0.5, 0.0, -0.5, -1.5, -2.0, -2.0],
        Mood::Electronic => [1.5, 1.5, 0.0, -0.5, -0.5, 0.0, 0.0, 0.5, 1.0, 1.0],
        Mood::Trailer | Mood::Cinematic => [1.0, 0.5, 0.5, 0.0, 0.0, 0.0, -0.5, -1.0, -1.5, -2.0],
        Mood::Tense => [2.0, 1.0, 0.0, 0.0, 0.0, -0.5, -0.5, -1.0, -1.5, -2.0],
        _ => [0.0; 10],
    };
    sparkle(b, rate, SHAPE[8] + tilt[8], SHAPE[9] + tilt[9]);
    let now = octaves(b, rate);
    // Bands that a low sample rate cannot hold stay as they are.
    for i in (1..10).take_while(|i| 31.5 * f64::from(1 << i) < rate as f64 * 0.45) {
        let off = ((SHAPE[i] + tilt[i] - now[i]) * 0.72).clamp(-6.0, 5.0);
        if off.abs() > 0.4 {
            Biquad::bell(31.5 * f64::from(1 << i), off, if i == 9 { 0.7 } else { 1.1 }, rate).run(b);
        }
    }
    let g = db(-19.0 - lufs(b, rate));
    if g.is_finite() {
        b.iter_mut().for_each(|x| *x = [x[0] * g, x[1] * g]);
    }
    glue(b, rate, -20.0, 1.7, 0.025, 0.22);
    // End cleanly, whatever is still ringing.
    let hold = s.seconds - s.last_chord;
    fade_edges(b, rate, 0.002, (hold * 0.55).max(0.05).min(s.seconds * 0.5));
    let mut target = -16.0;
    for _ in 0..2 {
        let g = db(target - lufs(b, rate));
        if g.is_finite() {
            b.iter_mut().for_each(|x| *x = [x[0] * g, x[1] * g]);
        }
        limit(b, rate, -1.3, 0.12);
        target = -16.0;
    }
}
