use super::dsp::{lufs, peak, true_peak};
use super::*;
use rayon::prelude::*;
use std::collections::HashSet;

const RATE: u32 = 24000;

fn stereo(v: &[f32]) -> Vec<[f32; 2]> {
    v.as_chunks::<2>().0.to_vec()
}

fn level(b: &[[f32; 2]]) -> f64 {
    b.iter().map(|x| (x[0] * x[0] + x[1] * x[1]) as f64).sum::<f64>() / b.len().max(1) as f64
}

#[test]
fn recipes_are_complete() {
    assert!(sounds().len() >= 60);
    let mut seen = HashSet::new();
    for r in sounds() {
        assert!(seen.insert(r.id) && !r.name.is_empty(), "{}", r.id);
        assert!(["Whoosh", "Impact", "Riser", "Ambience", "Interface", "Foley", "Drone", "Texture"].contains(&r.category), "{}", r.category);
        assert!(r.hit >= 0.0 && r.hit < r.seconds, "{}", r.id);
    }
    assert!(make_sound("nothing", None, RATE, 1).is_none());
}

fn clean(r: &SoundRecipe, seconds: Option<f64>, seed: u64) {
    let b = stereo(&make_sound(r.id, seconds, RATE, seed).unwrap());
    let want = seconds.unwrap_or(r.seconds);
    let name = format!("{} at {want} s", r.id);
    assert_eq!(b.len(), (want * RATE as f64).round() as usize, "{name}");
    let top = 20.0 * (peak(&b) as f64).log10();
    assert!((top + 3.0).abs() < 0.02, "{name} peaks at {top}");
    for side in 0..2 {
        let mean = b.iter().map(|x| x[side] as f64).sum::<f64>() / b.len() as f64;
        assert!(mean.abs() < 1e-3, "{name} is off centre by {mean}");
    }
    assert!(b[0].iter().all(|x| x.abs() < 0.03), "{name} starts with a click: {:?}", b[0]);
    assert!(b[b.len() - 1].iter().all(|x| x.abs() < 0.003), "{name} is cut off: {:?}", b[b.len() - 1]);
}

#[test]
fn sounds_are_clean_at_any_length() {
    sounds().par_iter().for_each(|r| {
        clean(r, Some(r.seconds.min(4.0)), 1);
        clean(r, Some(1.0), 2);
        clean(r, Some(2.3), 3);
    });
}

#[test]
fn seeds_give_variations_and_repeat() {
    sounds().par_iter().for_each(|r| {
        let s = Some(r.seconds.min(1.5));
        let a = make_sound(r.id, s, 16000, 5).unwrap();
        assert_eq!(a, make_sound(r.id, s, 16000, 5).unwrap(), "{}", r.id);
        assert_ne!(a, make_sound(r.id, s, 16000, 6).unwrap(), "{} ignores the seed", r.id);
    });
}

#[test]
fn risers_and_whooshes_peak_on_their_hit() {
    for id in ["riser-noise", "riser-tension", "hit-reverse", "whoosh-fast", "whoosh-soft"] {
        let r = sounds().iter().find(|r| r.id == id).unwrap();
        for secs in [r.seconds, 1.7] {
            let b = stereo(&make_sound(id, Some(secs), RATE, 4).unwrap());
            let n = RATE as usize / 20;
            let loud = b.windows(n).step_by(n / 4).map(level).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
            let at = (loud * (n / 4) + n / 2) as f64 / RATE as f64;
            let hit = sound_hit(r, Some(secs));
            assert!((at - hit).abs() < 0.12 + 0.035 * secs, "{id} at {secs} s is loudest at {at:.2}, not {hit:.2}");
        }
    }
}

fn spec(mood: Mood, seconds: f64) -> MusicSpec {
    MusicSpec { mood, seconds, seed: 3, ..Default::default() }
}

#[test]
fn every_mood_is_mixed_to_level() {
    for mood in Mood::ALL {
        let m = make_music(&spec(mood, 14.0), RATE);
        let b = stereo(&m.samples);
        assert_eq!(b.len(), 14 * RATE as usize, "{mood:?}");
        let l = lufs(&b, RATE);
        assert!((l + 16.0).abs() < 0.4, "{mood:?} at {l} LUFS");
        assert!(true_peak(&b) < -1.0, "{mood:?} peaks at {}", true_peak(&b));
        assert!(b[b.len() - 1].iter().all(|x| x.abs() < 1e-3), "{mood:?} is cut off");
        assert_eq!(m.beats[0], 0.0);
        let step = 60.0 / m.bpm;
        assert!(m.beats.windows(2).all(|w| (w[1] - w[0] - step).abs() < 1e-6));
        assert!(m.downbeats.iter().all(|d| m.beats.contains(d)) && m.downbeats.len() * 3 >= m.beats.len() / 2);
        assert_eq!(m.sections[0].0, 0.0);
        assert_eq!(m.sections.last().unwrap().1, "Ending");
        assert!(m.sections.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 != w[1].1) && m.sections.last().unwrap().0 < 14.0);
    }
}

#[test]
fn music_repeats_with_its_seed() {
    let a = make_music(&spec(Mood::Calm, 4.0), 12000);
    assert_eq!(a.samples, make_music(&spec(Mood::Calm, 4.0), 12000).samples);
    assert_ne!(a.samples, make_music(&MusicSpec { seed: 4, ..spec(Mood::Calm, 4.0) }, 12000).samples);
}

/// Share of playing time that lies in the best fitting major scale, and the pitch class of the lowest note of the last chord.
fn scale_fit(s: &compose::Score) -> (f64, usize) {
    let mut time = [0.0; 12];
    let mut low = f64::MAX;
    for t in s.tracks.iter().filter(|t| !t.part.inst.is_drum()) {
        for n in &t.notes {
            time[(n.p.round() as i32).rem_euclid(12) as usize] += n.d.min(4.0) * n.v;
            if n.t > s.last_chord - 0.1 {
                low = low.min(n.p);
            }
        }
    }
    let all: f64 = time.iter().sum();
    let fit = (0..12).map(|k| [0, 2, 4, 5, 7, 9, 11].iter().map(|d| time[(k + d) % 12]).sum::<f64>() / all).fold(0.0, f64::max);
    (fit, low.round() as usize % 12)
}

#[test]
fn long_pieces_hold_their_key_tempo_and_form() {
    for mood in Mood::ALL {
        for (key, seconds) in [(0, 45.0), (5, 120.0), (10, 300.0)] {
            let spec = MusicSpec { key: Some(key), bpm: Some(96.0), ..spec(mood, seconds) };
            let (score, m) = compose::write(&spec, seconds);
            assert!((m.bpm - 96.0).abs() < 96.0 * 0.04, "{mood:?} plays at {}", m.bpm);
            let (fit, home) = scale_fit(&score);
            assert!(fit > 0.88, "{mood:?} in {key}: only {fit:.2} of it fits one scale");
            assert_eq!(home, key as usize, "{mood:?} does not come home");
            let names: HashSet<_> = m.sections.iter().map(|s| &s.1).collect();
            assert!(names.len() >= if seconds > 60.0 { 4 } else { 3 }, "{mood:?} over {seconds} s: {:?}", m.sections);
            assert!(m.sections.windows(2).all(|w| w[1].0 - w[0].0 < 75.0), "{mood:?} stays in one part: {:?}", m.sections);
            for t in &score.tracks {
                assert!(
                    t.notes.iter().all(|n| n.t >= 0.0 && n.t < seconds && n.d > 0.0 && n.v > 0.0 && n.v <= 1.2 && (20.0..=110.0).contains(&n.p)),
                    "{mood:?} {:?}",
                    t.part.inst
                );
            }
        }
    }
}

#[test]
fn music_follows_the_given_energy() {
    let spec = MusicSpec { energy: vec![0.15, 1.0, 0.2, 0.9], ..spec(Mood::Uplifting, 32.0) };
    let m = make_music(&spec, 16000);
    let b = stereo(&m.samples);
    let part = |a: f64, z: f64| 10.0 * level(&b[(a * 16000.0) as usize..(z * 16000.0) as usize]).log10();
    let (one, two, three, four) = (part(1.0, 7.0), part(9.5, 15.0), part(17.5, 22.5), part(25.0, 29.0));
    assert!(two > one + 4.0 && two > three + 3.0 && four > three + 2.0, "{one:.1} {two:.1} {three:.1} {four:.1}");
}

#[test]
fn odd_requests_still_play() {
    let odd = [
        MusicSpec { seconds: 0.0, ..Default::default() },
        MusicSpec { seconds: f64::NAN, bpm: Some(f64::NAN), energy: vec![f32::NAN; 3], key: Some(200), ..Default::default() },
        MusicSpec { seconds: 5.0, bpm: Some(0.0), ..Default::default() },
        MusicSpec { seconds: 5.0, bpm: Some(1e9), mood: Mood::Electronic, ..Default::default() },
        MusicSpec { seconds: 2.0, bpm: Some(40.0), energy: vec![1.0; 500], mood: Mood::Emotional, ..Default::default() },
    ];
    for s in odd {
        let (score, m) = compose::write(&s, if s.seconds.is_finite() { s.seconds.max(1.0) } else { 6.0 });
        assert!((30.0..=300.0).contains(&m.bpm) && !m.sections.is_empty() && !score.tracks.is_empty());
        let m = make_music(&MusicSpec { seconds: s.seconds.min(5.0), ..s }, 8000);
        assert!(!m.samples.is_empty() && m.samples.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
    }
    let b = make_sound("whoosh-soft", Some(f64::NAN), 0, 0).unwrap();
    assert!(!b.is_empty() && b.iter().all(|x| x.is_finite()));
}
