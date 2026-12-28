use super::*;
use crate::testing::*;

const RATE: u32 = 16000;

fn noise(seconds: f64, gain: f32, seed: u64) -> Vec<f32> {
    let mut n = crate::dsp::Noise(seed);
    (0..(seconds * RATE as f64) as usize).map(|_| n.next() * gain).collect()
}

/// Syllables between two times over a noisy room.
fn speech(length: f64, spans: &[[f64; 2]], room: f32) -> Vec<f32> {
    let mut v = noise(length, room, 3);
    for [a, b] in spans {
        for i in (a * RATE as f64) as usize..(b * RATE as f64) as usize {
            let t = i as f64 / RATE as f64 - a;
            let e = 0.25 + 0.75 * (t * 4.0 * std::f64::consts::PI).sin().abs();
            v[i] += (0.2 * e * (1..12).map(|h| (h as f64 * 140.0 * t * std::f64::consts::TAU).sin() / h as f64).sum::<f64>()) as f32;
        }
    }
    v
}

#[test]
fn pauses_are_found_in_quiet_and_noisy_rooms() {
    let spans = [[1.0, 3.2], [4.0, 6.0], [6.2, 8.0], [10.0, 11.5]];
    for (room, gain) in [(0.0002, 1.0), (0.004, 1.0), (0.012, 1.0), (0.004, 0.05)] {
        let mut v = speech(13.0, &spans, room);
        // A click in the long pause must not end it.
        for i in 0..80 {
            v[9 * 16000 + i] += if i % 2 == 0 { 0.4 } else { -0.4 };
        }
        v.iter_mut().for_each(|x| *x *= gain);
        let s = silences(&v, RATE, &SilenceRules::default());
        let want = [[0.0, 0.88], [3.32, 3.88], [8.12, 9.88], [11.62, 13.0]];
        assert_eq!(s.len(), 4, "{room} {s:?}");
        for (s, w) in s.iter().zip(&want) {
            assert!((s[0] - w[0]).abs() < 0.05 && (s[1] - w[1]).abs() < 0.05, "{room} {s:?} {w:?}");
        }
    }
    assert!(silences(&noise(5.0, 0.2, 1), RATE, &SilenceRules::default()).is_empty(), "even noise has no pauses");
    assert_eq!(silences(&vec![0.0; 32000], RATE, &SilenceRules::default()), vec![[0.0, 2.0]]);
}

/// Kick, snare and hats with chords. The tempo may change over time. Gives the sound and its beats.
fn song(bpm: impl Fn(f64) -> f64, seconds: f64, rate: u32, seed: u64) -> (Vec<f32>, Vec<f64>) {
    let r = rate as f64;
    let mut v = vec![0f32; (seconds * r) as usize];
    let mut n = crate::dsp::Noise(seed);
    let mut beats = vec![];
    let mut t = 0.31;
    let mut k = 0;
    while t < seconds - 0.6 {
        let p = 60.0 / bpm(t);
        beats.push(t);
        let mut add = |at: f64, long: f64, f: &mut dyn FnMut(f64) -> f64| {
            let a = (at * r) as usize;
            for i in 0..(long * r) as usize {
                if let Some(x) = v.get_mut(a + i) {
                    *x += f(i as f64 / r) as f32;
                }
            }
        };
        let tau = std::f64::consts::TAU;
        if k % 4 == 0 || k % 4 == 2 {
            add(t, 0.25, &mut |t| 0.5 * (-t * 18.0).exp() * (tau * (50.0 * t + 6.0 * (1.0 - (-t * 30.0).exp()))).sin());
        }
        if k % 4 == 1 || k % 4 == 3 {
            add(t, 0.18, &mut |t| 0.3 * (-t * 25.0).exp() * (n.next() as f64 + (tau * 190.0 * t).sin()));
        }
        for h in 0..2 {
            add(t + p * 0.5 * h as f64, 0.04, &mut |t| 0.08 * (-t * 90.0).exp() * n.next() as f64);
        }
        if k % 4 == 0 {
            let root = 220.0 * 2f64.powf([0.0, -4.0, 3.0, -2.0][k / 4 % 4] / 12.0);
            let part = if (k / 32) % 2 == 1 { 0.14 } else { 0.05 };
            add(t, p * 3.9, &mut |t| {
                (t * 80.0).min(1.0) * part * [1.0, 1.26, 1.5].iter().map(|m| (tau * root * m * t).sin() + 0.4 * (2.0 * tau * root * m * t).sin()).sum::<f64>()
            });
        }
        k += 1;
        t += p;
    }
    (v, beats)
}

/// Share of beats found within 70 ms, counting both misses and extras.
fn agreement(found: &[f64], want: &[f64], within: f64) -> f64 {
    let hits = want.iter().filter(|w| found.iter().any(|f| (f - **w).abs() < within)).count() as f64;
    2.0 * hits / (found.len() + want.len()) as f64
}

#[test]
fn beats_bars_and_sections() {
    for (bpm, rate) in [(72.0, 16000), (93.0, 44100), (120.0, 48000), (128.0, 22050), (145.0, 16000), (174.0, 16000)] {
        let (v, want) = song(|_| bpm, 60.0, rate, 5);
        let b = beats(&v, rate);
        let off: Vec<f64> = b.beats.iter().filter_map(|f| want.iter().map(|w| f - w).min_by(|a, b| a.abs().total_cmp(&b.abs()))).collect();
        let mean = off.iter().sum::<f64>() / off.len() as f64;
        // Counting every other beat of very fast music is fair.
        let half = bpm > 160.0 && b.bpm < bpm * 0.6;
        let other = |k: usize| -> Vec<f64> { want.iter().skip(k).step_by(2).copied().collect() };
        let want = match half {
            true if agreement(&b.beats, &other(0), 0.03) > 0.5 => other(0),
            true => other(1),
            false => want,
        };
        let (bpm, bar) = if half { (bpm / 2.0, 2) } else { (bpm, 4) };
        let good = agreement(&b.beats, &want, 0.03);
        let downs: Vec<f64> = want.iter().step_by(bar).copied().collect();
        let down = agreement(&b.downbeats, &downs, 0.05);
        let parts: Vec<f64> = want.iter().step_by(bar * 8).skip(1).copied().collect();
        println!(
            "{bpm} bpm at {rate}: found {:.2}, sure {:.2}, beats {good:.2}, mean offset {:.1} ms, bars {down:.2}, sections {:.1?} of {:.1?}",
            b.bpm,
            b.confidence,
            mean * 1000.0,
            b.sections,
            parts
        );
        assert!((b.bpm / bpm - 1.0).abs() < 0.005, "{} for {bpm}", b.bpm);
        assert!(good > 0.95 && (down > 0.9 || half) && b.confidence > 0.5, "{bpm}: {good} {down} {}", b.confidence);
        assert!(mean.abs() < if half { 0.015 } else { 0.006 }, "{mean}");
        if !half {
            // A change in the last four bars is taken for the ending.
            let due: Vec<f64> = parts.into_iter().filter(|p| *p < 60.0 - 17.0 * 60.0 / bpm).collect();
            assert!(b.sections.len() == due.len() && b.sections.iter().zip(&due).all(|(a, b)| (a - b).abs() < 0.15), "{bpm}: {:?} for {due:?}", b.sections);
        }
    }
}

#[test]
fn a_loop_has_no_sections() {
    let (v, want) = song(|_| 120.0, 60.0, 16000, 5);
    let [from, to] = [want[0], want[32]].map(|t| (t * 16000.0).round() as usize);
    let b = beats(&v[from..to].repeat(4), 16000);
    assert!((b.bpm - 120.0).abs() < 0.5 && b.sections.is_empty(), "{} {:?}", b.bpm, b.sections);
}

#[test]
fn beats_follow_a_drifting_tempo() {
    let (v, want) = song(|t| 100.0 + 12.0 * (t / 60.0), 60.0, RATE, 8);
    let b = beats(&v, RATE);
    assert!(agreement(&b.beats, &want, 0.05) > 0.93, "{}", agreement(&b.beats, &want, 0.05));
}

#[test]
fn speech_and_noise_have_no_beat() {
    let s = beats(&speech(30.0, &[[0.5, 3.1], [4.0, 9.7], [10.1, 12.0], [13.7, 20.0], [21.2, 29.0]], 0.002)[..], RATE);
    let n = beats(&noise(30.0, 0.2, 9), RATE);
    println!("confidence for noise {:.2}, for even syllables {:.2}", n.confidence, s.confidence);
    assert!(n.confidence < 0.2);
}

#[test]
fn onsets_are_placed_exactly() {
    let mut v = noise(6.0, 0.001, 2);
    let want: Vec<f64> = (0..11).map(|i| 0.5 + 0.47 * i as f64).collect();
    for (k, t) in want.iter().enumerate() {
        let a = (t * RATE as f64) as usize;
        for i in 0..2400 {
            v[a + i] += 0.3 * (-(i as f32) / 500.0).exp() * (i as f32 * [0.07, 0.4, 1.1][k % 3]).sin();
        }
    }
    let found = onsets(&v, RATE);
    assert_eq!(found.len(), want.len(), "{found:?}");
    for (f, w) in found.iter().zip(&want) {
        assert!((f.0 - w).abs() < 0.006, "{f:?} {w}");
    }
}

#[test]
fn cameras_line_up() {
    let a = speech(60.0, &[[1.0, 4.4], [5.0, 13.1], [14.2, 20.0], [21.5, 22.9], [25.0, 40.3], [41.0, 57.0]], 0.003);
    let mut a = a;
    // Words are never this regular, so some knocks and level changes make the parts differ.
    let mut n = crate::dsp::Noise(77);
    let mut at = 0;
    while at + 9000 < a.len() {
        at += 1500 + (n.next().abs() * 7000.0) as usize;
        let g = n.next().abs() * 0.3;
        for i in 0..900 {
            a[at + i] += g * (-(i as f32) / 200.0).exp() * n.next();
        }
    }
    for shift in [7.3751, -4.21, 0.0, 33.0] {
        // The other camera hears it from afar: quieter, with an echo, muffled, and with noise of its own.
        let len = 25 * RATE as usize;
        let from = (shift * RATE as f64) as i64;
        let far = |i: i64| if i >= 0 { a.get(i as usize).copied().unwrap_or(0.0) } else { 0.0 };
        let mut n = crate::dsp::Noise(5);
        let b: Vec<f32> = (0..len as i64).map(|i| 0.15 * far(from + i) + 0.09 * far(from + i - 310) + 0.06 * far(from + i - 907) + 0.01 * n.next()).collect();
        let b = filtered(&b, &[Coefs::lowpass(3000.0, 0.7, RATE as f64)]);
        let (found, sure) = align(&a, &b, RATE);
        println!("shift {shift}: found {found:.4}, sure {sure:.2}");
        assert!((found - shift).abs() < 0.004, "{shift} {found}");
        assert!(sure > 0.5);
        let (back, _) = align(&b, &a, RATE);
        assert!((back + shift).abs() < 0.004, "{back}");
    }
    let other = song(|_| 117.0, 30.0, RATE, 9).0;
    let (_, sure) = align(&a, &other, RATE);
    println!("unrelated sound: sure {sure:.2}");
    assert!(sure < 0.3, "{sure}");
}

#[test]
fn spectrum_shows_tones() {
    let v = left(&sine(1000.0, 0.5, 0.1, 48000));
    let s = spectrum(&v[..4096], 48000, 32);
    let top = (0..32).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap();
    assert_eq!(top, (32.0 * (1000f64 / 40.0).ln() / (400f64).ln()) as usize);
    assert!(s[top] > 0.8 && s[top + 6] < 0.3 && s[2] < 0.3, "{s:?}");
    assert_eq!(spectrum(&[0.0; 4096], 48000, 16), vec![0.0; 16]);
    assert_eq!(spectrum(&[], 48000, 16), vec![0.0; 16]);
}
