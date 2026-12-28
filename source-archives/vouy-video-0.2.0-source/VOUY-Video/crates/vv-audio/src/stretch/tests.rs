use super::*;
use crate::testing::*;

const RATE: u32 = 48000;

fn stretched(input: &[f32], speed: f64, material: Material) -> Vec<f32> {
    let mut s = Stretcher::of(RATE, material);
    let mut out = vec![0.0; (input.len() as f64 / 2.0 / speed) as usize * 2];
    for (i, b) in out.chunks_mut(1024).enumerate() {
        s.render(i as i64 * 512, b, &|n| n * speed, &mut |from, part| copy_from(input, from, part));
    }
    out
}

/// Struck notes, some at once, with decays.
fn chords(seconds: f64) -> Vec<f32> {
    let mut v = vec![0f32; (seconds * RATE as f64) as usize * 2];
    let mut k = 0;
    let mut at = 0.1;
    while at < seconds - 0.1 {
        for (j, semi) in [0.0, 4.0, 7.0, 12.0].iter().enumerate() {
            let f = 220.0 * 2f64.powf((semi + [0.0, 5.0, -3.0, 2.0][k % 4]) / 12.0);
            let a = (at * RATE as f64) as usize;
            for i in 0..RATE as usize / 2 {
                let t = i as f64 / RATE as f64;
                let e = (t * 400.0).min(1.0) * (-t * 5.0).exp();
                let x = (0.12 * e * (1..5).map(|h| (h as f64 * f * t * std::f64::consts::TAU + j as f64).sin() / h as f64).sum::<f64>()) as f32;
                if let Some(s) = v.get_mut((a + i) * 2..(a + i) * 2 + 2) {
                    s[0] += x;
                    s[1] += x * 0.7;
                }
            }
        }
        k += 1;
        at += 0.5;
    }
    v
}

#[test]
fn tones_keep_their_pitch_and_level() {
    for speed in [0.5, 0.8, 1.25, 2.0, 3.0] {
        for material in [Material::Voice, Material::Music] {
            let out = left(&stretched(&sine(311.0, 0.4, 6.0, RATE), speed, material));
            let v = &out[9600..out.len() - 9600];
            let level = v.chunks_exact(9600).map(|c| tone(c, 311.0, RATE)).sum::<f64>() / (v.len() / 9600) as f64;
            println!("{speed} {material:?}: {level:.3}");
            assert!((level / 0.4 - 1.0).abs() < 0.07, "{speed} {material:?} {level}");
        }
    }
}

#[test]
fn chords_stay_clean() {
    // Two notes a fifth apart. What is left after taking them out is roughness.
    let pair: Vec<f32> = sine(261.6, 0.2, 6.0, RATE).iter().zip(&sine(392.0, 0.2, 6.0, RATE)).map(|(a, b)| a + b).collect();
    for speed in [0.7, 1.5] {
        let out = left(&stretched(&pair, speed, Material::Music));
        let v = &out[24000..24000 + 48000];
        let kept = (tone(v, 261.6, RATE).powi(2) + tone(v, 392.0, RATE).powi(2)) / 2.0;
        let all = rms(v).powi(2);
        println!("{speed}: {:.1} dB of roughness", 10.0 * ((all - kept).max(1e-12) / all).log10());
        assert!((all - kept) / all < 0.02, "{speed}");
    }
}

#[test]
fn starting_anywhere_gives_the_same() {
    let input = chords(20.0);
    for (material, speed) in [(Material::Voice, 1.3), (Material::Music, 1.3), (Material::Music, 0.7), (Material::Auto, 1.6)] {
        let whole = stretched(&input, speed, material);
        for start in [40_000i64, 200_000, 333_333] {
            let mut s = Stretcher::of(RATE, material);
            let mut part = vec![0.0; 40_000];
            for (i, b) in part.chunks_mut(700).enumerate() {
                s.render(start + i as i64 * 350, b, &|n| n * speed, &mut |from, p| copy_from(&input, from, p));
            }
            let worst = part.iter().zip(&whole[start as usize * 2..]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 2e-3, "{material:?} {speed} {start} {worst}");
        }
    }
}

#[test]
fn hits_stay_sharp_and_on_time() {
    let mut input = chords(12.0);
    let at: Vec<usize> = (0..22).map(|i| 14400 + i * 24000 + 12000).collect();
    let mut n = crate::dsp::Noise(3);
    for a in &at {
        for i in 0..1500 {
            let x = 0.6 * (-(i as f32) / 250.0).exp() * n.next();
            input[(a + i) * 2] += x;
            input[(a + i) * 2 + 1] += x;
        }
    }
    let mono = |v: &[f32]| crate::analysis::to_mono(v);
    for speed in [0.5, 0.75, 1.5, 2.0] {
        for material in [Material::Voice, Material::Music] {
            let out = mono(&stretched(&input, speed, material));
            let found = crate::analysis::onsets(&out, RATE);
            let mut off = vec![];
            for a in &at {
                let want = *a as f64 / speed / RATE as f64;
                let near = found.iter().map(|f| f.0 - want).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap();
                off.push(near.abs());
            }
            off.sort_by(f64::total_cmp);
            println!("{speed} {material:?}: hits off by {:.1} ms, at most {:.1} ms", off[11] * 1000.0, off[21] * 1000.0);
            assert!(off[20] < 0.006, "{speed} {material:?} {off:?}");
        }
    }
}

#[test]
fn the_streaming_way_agrees() {
    let input = sine(500.0, 0.3, 8.0, RATE);
    let mut s = Stretcher::new(RATE);
    let mut out = vec![0.0; 48000 * 4];
    let mut at = 1000.0;
    for (i, b) in out.chunks_mut(960).enumerate() {
        let speed = if i < 100 { 1.5 } else { 0.8 };
        s.process(at, speed, b, &mut |from, p| copy_from(&input, from, p));
        at += speed * 480.0;
    }
    let v = left(&out);
    for part in v[4800..].chunks_exact(9600) {
        assert!((tone(part, 500.0, RATE) - 0.3).abs() < 0.03, "{}", tone(part, 500.0, RATE));
    }
}

#[test]
fn whole_files_shift_in_pitch() {
    let out = left(&pitch_shift(&sine(440.0, 0.3, 4.0, RATE), RATE, 4.0));
    let f = 440.0 * 2f64.powf(4.0 / 12.0);
    assert_eq!(out.len(), 4 * 48000);
    assert!((tone(&out[48000..57600], f, RATE) - 0.3).abs() < 0.03);
}
