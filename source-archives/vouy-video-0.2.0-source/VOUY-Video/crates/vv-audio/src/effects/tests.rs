use super::*;
use crate::testing::*;
use vv_core::registry::AUDIO_EFFECTS;

const RATE: u32 = 48000;

fn effect(kind: &str, params: &[(&str, Value)]) -> Effect {
    let def = registry::audio_effect(kind).unwrap();
    assert!(params.iter().all(|p| def.param(p.0).is_some()), "{kind} {params:?}");
    Effect { id: 1, kind: kind.into(), enabled: true, params: params.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect(), masks: vec![] }
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn pass(e: &Effect, input: &[f32], side: Option<&[f32]>, block: usize) -> Vec<f32> {
    let mut u = create(e, RATE).unwrap();
    pass_with(&mut *u, e, input, side, block)
}

/// Runs an effect and takes its delay away again.
fn pass_with(u: &mut dyn Processor, e: &Effect, input: &[f32], side: Option<&[f32]>, block: usize) -> Vec<f32> {
    let late = u.latency();
    let mut v = input.to_vec();
    v.resize(v.len() + late * 2, 0.0);
    let mut at = 0;
    for b in v.chunks_mut(block * 2) {
        let s = side.and_then(|s| s.get(at..at + b.len()));
        u.process(b, s, &e.params, at as f64 / 2.0 / RATE as f64 * 30.0, 30.0);
        at += b.len();
    }
    v.drain(..late * 2);
    v
}

fn noise(seconds: f64, gain: f32) -> Vec<f32> {
    let mut r = crate::dsp::Noise(7);
    (0..(seconds * RATE as f64) as usize * 2).map(|_| r.next() * gain).collect()
}

#[test]
#[ignore]
fn show_speed() {
    let v = noise(20.0, 0.2);
    for d in AUDIO_EFFECTS.iter() {
        let params: &[(&str, Value)] = match d.kind {
            "pitch" => &[("semitones", Value::Num(3.0))],
            "eq" => &[("low_gain", Value::Num(3.0)), ("mid1_gain", Value::Num(-3.0)), ("mid2_gain", Value::Num(3.0)), ("high_gain", Value::Num(3.0))],
            _ => &[],
        };
        let e = effect(d.kind, params);
        let mut u = create(&e, RATE).unwrap();
        for polyphonic in [false, true] {
            if d.kind != "pitch" && polyphonic {
                continue;
            }
            u.learn(Arc::new(Learned { polyphonic, ..Default::default() }));
            let mut x = v.clone();
            let t = Watch::new();
            for b in x.chunks_mut(1024) {
                u.process(b, Some(&v[..b.len()]), &e.params, 0.0, 30.0);
            }
            let s = t.seconds();
            println!("{:16} {:6.1} ns per frame, {:5.0} times real time", d.kind, s * 1e9 / (v.len() / 2) as f64, 20.0 / s);
        }
    }
}

/// Level of a tone after an effect against before, in dB.
fn response(e: &Effect, freq: f64, gain: f64) -> f64 {
    let v = sine(freq, gain, 1.5, RATE);
    let out = left(&pass(e, &v, None, 512));
    20.0 * (tone(&out[36000..68000], freq, RATE) / gain).log10()
}

#[test]
fn every_effect_runs_at_any_setting() {
    for d in AUDIO_EFFECTS.iter() {
        for pick in 0..3 {
            let params: Vec<(&str, Value)> = d
                .params
                .iter()
                .filter_map(|p| match &p.kind {
                    ParamKind::Number { min, max, .. } => Some((p.key, n([*min, *max, 1e9][pick]))),
                    ParamKind::Bool { .. } => Some((p.key, Value::Bool(pick == 1))),
                    ParamKind::Choice { options, .. } => Some((p.key, Value::Text(options[(pick * 7) % options.len()].to_string()))),
                    _ => None,
                })
                .collect();
            for rate in [44100, 48000, 8000, 96000] {
                let e = effect(d.kind, &params);
                let mut u = create(&e, rate).unwrap_or_else(|| panic!("{} is missing", d.kind));
                assert_eq!(u.latency(), latency_of(&e, rate), "{} {rate}", d.kind);
                assert_eq!(u.sidechain_lead(), lead_of(&e, rate), "{} {rate}", d.kind);
                assert_eq!(u.tail() > 0, rings(d.kind), "{}", d.kind);
                let mut v = noise(0.3, 0.9);
                v.extend(vec![0.0; 9600]);
                let side = v.clone();
                for (b, s) in v.chunks_mut(1000).zip(side.chunks(1000)) {
                    u.process(b, Some(s), &e.params, 0.0, 30.0);
                }
                assert!(v.iter().all(|x| x.is_finite() && x.abs() < 1e5), "{} {pick} {rate}", d.kind);
            }
        }
    }
}

#[test]
fn every_parameter_does_something() {
    // Speech with hiss, hum and a change of level, so that every kind of effect finds work.
    let mut input = voice(2.0);
    for (i, (f, x)) in input.chunks_exact_mut(2).zip(noise(2.0, 0.02).chunks_exact(2)).enumerate() {
        let t = i as f32 / RATE as f32;
        let hum: f32 = (1..4).map(|h| (t * 50.0 * h as f32 * std::f32::consts::TAU).sin() * 0.03).sum();
        let g = if t < 1.0 { 1.6 } else { 0.4 };
        f[0] = (f[0] + x[0]) * g + hum;
        f[1] = (f[1] * 0.6 + x[1]) * g + hum;
    }
    // It ends halfway, because ducking bridges the short gaps between words.
    let side: Vec<f32> = voice(2.0).iter().enumerate().map(|(i, x)| if i < 2 * RATE as usize { x * 1.5 } else { 0.0 }).collect();
    // Settings with which the others have something to act on.
    let base = |kind: &str| -> Vec<(&str, Value)> {
        match kind {
            "eq" => ["low_gain", "mid1_gain", "mid2_gain", "high_gain"].map(|k| (k, n(6.0))).to_vec(),
            "multiband" => ["low", "mid", "high"].map(|k| (k, n(-45.0))).to_vec(),
            "limiter" => vec![("gain", n(12.0))],
            "pitch" => vec![("semitones", n(2.0))],
            "voice" => ["clean", "level", "presence", "warmth"].map(|k| (k, n(50.0))).to_vec(),
            // Above the hum, so that it closes between the words.
            "gate" => vec![("threshold", n(-12.0))],
            _ => vec![],
        }
    };
    for d in AUDIO_EFFECTS.iter() {
        let with = |change: Option<(&'static str, Value)>| {
            let mut p = base(d.kind);
            if let Some((k, v)) = change {
                p.retain(|p| p.0 != k);
                p.push((k, v));
            }
            pass(&effect(d.kind, &p), &input, Some(&side), 512)
        };
        let plain = with(None);
        for p in &d.params {
            let now = base(d.kind).into_iter().find(|b| b.0 == p.key).map_or(p.default_value(), |b| b.1);
            let tries: Vec<Value> = match &p.kind {
                ParamKind::Number { min, max, .. } => vec![n(min + (max - min) * 0.2), n(min + (max - min) * 0.8)],
                ParamKind::Bool { default } => vec![Value::Bool(!default)],
                ParamKind::Choice { options, .. } => options.iter().map(|o| Value::from(*o)).collect(),
                _ => continue,
            };
            let heard = tries.into_iter().filter(|v| *v != now).any(|v| {
                let out = with(Some((p.key, v)));
                out.len() != plain.len() || out.iter().zip(&plain).any(|(a, b)| (a - b).abs() > 1e-4)
            });
            assert!(heard, "{} {} changes nothing", d.kind, p.key);
        }
    }
}

#[test]
fn effects_do_not_care_about_block_size() {
    let mut v = noise(0.5, 0.02);
    v.extend(sine(220.0, 0.6, 0.5, RATE));
    v.extend(noise(0.5, 0.3));
    for d in AUDIO_EFFECTS.iter() {
        let e = effect(d.kind, if d.kind == "pitch" { &[("semitones", Value::Num(4.0))] } else { &[] });
        let (a, b) = (pass(&e, &v, Some(&v), 512), pass(&e, &v, Some(&v), 1024));
        let worst = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-3, "{} {worst}", d.kind);
    }
}

#[test]
fn eq_bands_do_what_they_say() {
    let e = effect(
        "eq",
        &[("low_gain", n(6.0)), ("mid1_gain", n(-9.0)), ("mid2_gain", n(5.0)), ("mid2_q", n(3.0)), ("high_gain", n(-4.0)), ("high_freq", n(9000.0))],
    );
    for (f, want) in [(30.0, 6.0), (500.0, -9.0), (3000.0, 5.0), (16000.0, -4.0)] {
        let r = response(&e, f, 0.1);
        assert!((r - want).abs() < 0.7, "{f}: {r}");
    }
    let e = effect("eq", &[("low_cut", n(100.0)), ("high_cut", n(8000.0))]);
    assert!((response(&e, 100.0, 0.1) + 3.0).abs() < 0.2);
    assert!((response(&e, 50.0, 0.1) + 24.1).abs() < 0.6);
    assert!(response(&e, 1000.0, 0.1).abs() < 0.05);
    assert!((response(&e, 8000.0, 0.1) + 3.0).abs() < 0.2);
}

#[test]
fn compressor_follows_its_curve() {
    let e = effect("compressor", &[("threshold", n(-20.0)), ("ratio", n(4.0)), ("knee", n(6.0)), ("makeup", n(2.0)), ("release", n(400.0))]);
    let out = |level: f64| level + response(&e, 1000.0, 10f64.powf(level / 20.0));
    assert!((out(-40.0) + 38.0).abs() < 0.05, "{}", out(-40.0));
    assert!((out(0.0) - (-20.0 + 20.0 / 4.0 + 2.0)).abs() < 0.4, "{}", out(0.0));
    assert!((out(-8.0) - (-20.0 + 12.0 / 4.0 + 2.0)).abs() < 0.4, "{}", out(-8.0));
    // The middle of the knee takes slope * knee / 8.
    assert!((out(-20.0) - (-18.0 - 0.75 * 6.0 / 8.0)).abs() < 0.15, "{}", out(-20.0));
}

#[test]
fn multiband_is_flat_at_rest() {
    let e = effect("multiband", &[("low", n(0.0)), ("mid", n(0.0)), ("high", n(0.0)), ("makeup", n(0.0))]);
    for f in [40.0, 160.0, 400.0, 1000.0, 4000.0, 9000.0, 15000.0] {
        assert!(response(&e, f, 0.05).abs() < 0.1, "{f}: {}", response(&e, f, 0.05));
    }
    let e = effect("multiband", &[("low", n(-40.0)), ("mid", n(0.0)), ("high", n(0.0)), ("makeup", n(0.0))]);
    assert!(response(&e, 60.0, 0.3) < -12.0);
    assert!(response(&e, 1500.0, 0.3).abs() < 0.3);
}

#[test]
fn limiter_holds_the_true_peak() {
    let mut v = noise(1.0, 0.5);
    v.extend(sine(11025.3, 0.9, 1.0, RATE));
    v.extend(sine(80.0, 0.9, 1.0, RATE));
    for (i, f) in v.chunks_exact_mut(2).enumerate() {
        if i % 9000 == 0 {
            f[0] = 0.99;
        }
    }
    let e = effect("limiter", &[("ceiling", n(-1.0)), ("gain", n(12.0))]);
    let out = pass(&e, &v, None, 512);
    let own = crate::loudness::measure(&out, RATE).true_peak;
    assert!(own <= -1.0 && own > -1.3, "{own}");
    if let Some([_, _, peak]) = ffmpeg_loudness(&out, RATE) {
        println!("limiter at -1 dB: true peak {own:.2}, ffmpeg says {peak}");
        assert!(peak <= -0.95, "{peak}");
    }
    // Under the ceiling nothing happens.
    let quiet = sine(300.0, 0.2, 1.0, RATE);
    assert_eq!(pass(&effect("limiter", &[]), &quiet, None, 512), quiet);
}

#[test]
fn loudness_reaches_its_target() {
    let v = noise(12.0, 0.03);
    let before = crate::loudness::measure(&v, RATE).integrated;
    let e = effect("loudness", &[("target", n(-16.0))]);
    let mut u = create(&e, RATE).unwrap();
    u.learn(Arc::new(Learned { loudness: Some(before), ..Default::default() }));
    let out = pass_with(&mut *u, &e, &v, None, 512);
    let l = crate::loudness::measure(&out, RATE).integrated;
    assert!((l + 16.0).abs() < 0.1, "{l}");
    // Without measurements it follows by ear.
    let out = pass(&e, &v, None, 512);
    let l = crate::loudness::measure(&out[RATE as usize * 12..], RATE).integrated;
    assert!((l + 16.0).abs() < 1.0, "{l}");
    let e = effect("loudness", &[("gain", n(7.0))]);
    assert!((response(&e, 1000.0, 0.1) - 7.0).abs() < 0.01);
}

#[test]
fn gate_closes_and_keeps_attacks() {
    let mut v = sine(500.0, 0.001, 1.0, RATE);
    v.extend(sine(500.0, 0.3, 0.5, RATE));
    v.extend(sine(500.0, 0.001, 1.5, RATE));
    let e = effect("gate", &[]);
    let out = pass(&e, &v, None, 512);
    let part = |a: f64, b: f64| rms_db(&out[(a * 96000.0) as usize..(b * 96000.0) as usize]) - rms_db(&v[(a * 96000.0) as usize..(b * 96000.0) as usize]);
    assert!((part(0.5, 0.9) + 40.0).abs() < 1.0, "{}", part(0.5, 0.9));
    assert!(part(1.0, 1.01) > -1.0, "{}", part(1.0, 1.01));
    assert!(part(1.05, 1.45).abs() < 0.01);
    assert!((part(2.5, 2.9) + 40.0).abs() < 1.0);
}

#[test]
fn deesser_lowers_only_sharp_sounds() {
    let e = effect("deesser", &[]);
    assert!((response(&e, 6500.0, 0.4) + 8.0).abs() < 1.0, "{}", response(&e, 6500.0, 0.4));
    assert!(response(&e, 6500.0, 0.01).abs() < 0.2);
    assert!(response(&e, 300.0, 0.4).abs() < 0.2, "{}", response(&e, 300.0, 0.4));
}

#[test]
fn dehum_removes_the_harmonics() {
    for (mains, base) in [("50", 50.0), ("60", 60.0)] {
        let e = effect("dehum", &[("mains", Value::Text(mains.into())), ("harmonics", n(5.0))]);
        for h in [1.0, 2.0, 5.0] {
            assert!(response(&e, base * h, 0.2) < -30.0, "{base} {h}: {}", response(&e, base * h, 0.2));
        }
        assert!(response(&e, base * 6.0, 0.2).abs() < 0.3);
        assert!(response(&e, base * 1.5, 0.2).abs() < 0.3);
    }
}

/// Excess kurtosis of band powers over time. Chirps left by a bad denoiser push it far above that of the noise itself.
fn chirpiness(v: &[f32]) -> f64 {
    let m = left(v);
    let size = 512;
    let mut fft = realfft::RealFftPlanner::<f32>::new();
    let f = fft.plan_fft_forward(size);
    let (mut t, mut s) = (f.make_input_vec(), f.make_output_vec());
    let mut bands = vec![vec![]; 200];
    for c in m.chunks_exact(size) {
        for (i, (t, c)) in t.iter_mut().zip(c).enumerate() {
            *t = c * (std::f32::consts::PI * i as f32 / size as f32).sin().powi(2);
        }
        f.process(&mut t, &mut s).unwrap();
        for (b, x) in bands.iter_mut().zip(&s[10..]) {
            b.push(x.norm_sqr() as f64);
        }
    }
    let k: Vec<f64> = bands
        .iter()
        .map(|b| {
            let n = b.len() as f64;
            let mean = b.iter().sum::<f64>() / n;
            let var = b.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
            b.iter().map(|x| (x - mean).powi(4)).sum::<f64>() / n / (var * var) - 3.0
        })
        .collect();
    k.iter().sum::<f64>() / k.len() as f64
}

/// Harmonic syllables with pauses.
fn voice(seconds: f64) -> Vec<f32> {
    let mut v = vec![0f32; (seconds * RATE as f64) as usize * 2];
    for (i, f) in v.chunks_exact_mut(2).enumerate() {
        let t = i as f64 / RATE as f64;
        let beat = (t / 0.45).fract();
        let e = if t % 3.0 > 2.3 || beat > 0.75 { 0.0 } else { (std::f64::consts::PI * beat / 0.75).sin() };
        let phase = std::f64::consts::TAU * (130.0 * t + 4.0 * (t * 5.0).sin());
        let x: f64 = (1..30)
            .map(|h| {
                (h as f64 * phase).sin()
                    * (1.0 / (1.0 + ((h as f64 * 130.0 - 600.0) / 500.0).powi(2)) + 0.3 / (1.0 + ((h as f64 * 130.0 - 2300.0) / 400.0).powi(2)))
            })
            .sum();
        f.fill((0.12 * e * x) as f32);
    }
    v
}

/// Signal to noise in dB of `out` against the clean sound, at the best scale.
fn snr(clean: &[f32], out: &[f32]) -> f64 {
    let (mut cc, mut co, mut oo) = (0f64, 0f64, 0f64);
    for (c, o) in clean.iter().zip(out) {
        cc += (*c * *c) as f64;
        co += (*c * *o) as f64;
        oo += (*o * *o) as f64;
    }
    let fit = co * co / cc;
    10.0 * (fit / (oo - fit).max(1e-20)).log10()
}

#[test]
fn noise_goes_and_the_voice_stays() {
    let clean = voice(9.0);
    let dirt = noise(9.0, 0.012);
    let mixed: Vec<f32> = clean.iter().zip(&dirt).map(|(a, b)| a + b).collect();
    let learned = Arc::new(Learned { noise: learn_noise(&[mixed.clone()], RATE), ..Default::default() });
    assert!(!learned.noise.is_empty());
    for (amount, know) in [(60.0, true), (100.0, true), (60.0, false)] {
        let e = effect("noise_reduction", &[("amount", n(amount))]);
        let mut u = create(&e, RATE).unwrap();
        if know {
            u.learn(learned.clone());
        }
        let out = pass_with(&mut *u, &e, &mixed, None, 512);
        // The pause between 5.4 and 5.9 seconds holds only noise.
        let pause = 5400 * 96..5900 * 96;
        let gone = rms_db(&mixed[pause.clone()]) - rms_db(&out[pause.clone()]);
        let better = snr(&clean[96000 * 2..], &out[96000 * 2..]) - snr(&clean[96000 * 2..], &mixed[96000 * 2..]);
        let only = if know {
            let mut u = create(&e, RATE).unwrap();
            u.learn(learned.clone());
            chirpiness(&pass_with(&mut *u, &e, &noise(20.0, 0.012), None, 512)[96000..])
        } else {
            0.0
        };
        println!(
            "noise reduction {amount} learned {know}: noise in pauses -{gone:.1} dB, signal to noise +{better:.1} dB, chirpiness {only:.1} (plain noise {:.1})",
            chirpiness(&noise(20.0, 0.012)[96000..])
        );
        assert!(gone > if amount > 90.0 { 20.0 } else { 10.0 }, "{gone}");
        assert!(better > 3.0, "{better}");
        assert!(only < 14.0, "{only}");
    }
}

#[test]
fn voice_enhance_helps() {
    let clean = voice(12.0);
    let hum = sine(50.0, 0.05, 12.0, RATE);
    let mixed: Vec<f32> =
        clean.iter().zip(&noise(12.0, 0.01)).zip(&hum).enumerate().map(|(i, ((a, b), h))| (a * if i > 96000 * 6 { 0.35 } else { 1.0 } + b + h) * 0.4).collect();
    let e = effect("voice", &[]);
    let mut u = create(&e, RATE).unwrap();
    u.learn(Arc::new(Learned {
        noise: learn_noise(&[mixed.clone()], RATE),
        loudness: Some(crate::loudness::measure(&mixed, RATE).integrated),
        polyphonic: false,
    }));
    let out = pass_with(&mut *u, &e, &mixed, None, 512);
    let half = |v: &[f32], i: usize| crate::loudness::measure(&v[96000 * (1 + 6 * i)..96000 * (5 + 6 * i) + 96000], RATE).integrated;
    let spread = |v: &[f32]| (half(v, 0) - half(v, 1)).abs();
    println!("voice: loud and quiet part {:.1} and {:.1} LUFS become {:.1} and {:.1}", half(&mixed, 0), half(&mixed, 1), half(&out, 0), half(&out, 1));
    assert!(spread(&out) < spread(&mixed) * 0.55);
    assert!((half(&out, 0) + 16.0).abs() < 3.5);
    let hum_left = |v: &[f32]| tone(&left(&v[96000 * 2..96000 * 5]), 50.0, RATE) / rms(&v[96000 * 2..96000 * 5]);
    assert!(hum_left(&out) < hum_left(&mixed) * 0.25);
    let pause = |v: &[f32]| rms_db(&v[5400 * 96..5900 * 96]) - rms_db(&v[4600 * 96..5200 * 96]);
    println!("voice: pauses lie {:.1} dB under the voice, before {:.1}", -pause(&out), -pause(&mixed));
    assert!(pause(&out) < pause(&mixed) - 8.0);
}

#[test]
fn room_echo_lowers_the_tail_and_keeps_the_voice() {
    let dry = voice(9.0);
    let pause = |v: &[f32]| rms_db(&v[5450 * 96..5900 * 96]) - rms_db(&v[4600 * 96..5200 * 96]);
    for (decay, mix, lower, nearer) in [(0.4, 25.0, 9.0, 0.6), (0.6, 30.0, 9.0, 1.0), (0.8, 40.0, 9.0, 1.2), (1.4, 40.0, 5.0, 1.7)] {
        let wet = pass(&effect("reverb", &[("decay", n(decay)), ("mix", n(mix))]), &dry, None, 512);
        let out = pass(&effect("dereverb", &[("room", n(decay))]), &wet, None, 512);
        let (was, now) = (snr(&dry[96000..], &wet[96000..]), snr(&dry[96000..], &out[96000..]));
        println!("room echo {decay} s: pauses {:.1} dB under the voice, before {:.1}, distance to the dry voice {was:.1} then {now:.1} dB", -pause(&out), -pause(&wet));
        assert!(pause(&out) < pause(&wet) - lower, "{decay}");
        assert!(now > was + nearer, "{decay} {was} {now}");
    }
    let out = pass(&effect("dereverb", &[]), &dry, None, 512);
    let (same, level) = (snr(&dry, &out), rms_db(&out) - rms_db(&dry));
    println!("room echo on a dry voice: {same:.1} dB apart, level {level:.2} dB");
    assert!(same > 22.0 && level.abs() < 0.3);
}

#[test]
fn room_echo_leaves_other_sound_alone() {
    let v = voice(3.0);
    let out = pass(&effect("dereverb", &[("amount", n(0.0))]), &v, None, 512);
    assert!(out.iter().zip(&v).all(|(a, b)| (a - b).abs() < 1e-5));
    let full = effect("dereverb", &[("amount", n(100.0)), ("room", n(1.5))]);
    assert!(pass(&full, &vec![0.0; 96000], None, 512).iter().all(|x| *x == 0.0));
    for f in [100.0, 440.0, 3000.0] {
        let out = pass(&full, &sine(f, 0.3, 3.0, RATE), None, 512);
        let level: Vec<f64> = out[96000..192_000].chunks(9600).map(rms_db).collect();
        let (low, high) = level.iter().fold((0f64, -99f64), |(a, b), x| (a.min(*x), b.max(*x)));
        println!("room echo on {f} Hz: moves by {:.3} dB, level {:.3} dB", high - low, high - rms_db(&sine(f, 0.3, 1.0, RATE)));
        assert!(high - low < 0.05 && (high - rms_db(&sine(f, 0.3, 1.0, RATE))).abs() < 0.1);
    }
    let hiss = noise(6.0, 0.05);
    let out = pass(&effect("dereverb", &[]), &hiss, None, 512);
    let (level, chirps, before) = (rms_db(&out[96000..]) - rms_db(&hiss[96000..]), chirpiness(&out[96000..]), chirpiness(&hiss[96000..]));
    println!("room echo on steady hiss: level {level:.2} dB, chirpiness {chirps:.2}, before {before:.2}");
    assert!(level > -0.5 && chirps < before + 1.0);
}

#[test]
fn reverb_dies_away_evenly() {
    for (decay, size) in [(1.8, 0.5), (4.0, 0.9), (0.6, 0.2)] {
        let e = effect("reverb", &[("decay", n(decay)), ("size", n(size)), ("damping", n(0.0)), ("mix", n(100.0)), ("predelay", n(0.0))]);
        let mut v = vec![0f32; (decay * 1.2 * 96000.0) as usize / 2 * 2];
        v[0] = 1.0;
        v[1] = 1.0;
        let out = pass(&e, &v, None, 512);
        // Schroeder's backward sum.
        let mut left_over: Vec<f64> = out.chunks_exact(2).map(|f| (f[0] as f64).powi(2) + (f[1] as f64).powi(2)).collect();
        for i in (0..left_over.len() - 1).rev() {
            left_over[i] += left_over[i + 1];
        }
        let when = |db: f64| left_over.iter().position(|e| 10.0 * (e / left_over[0]).log10() < db).unwrap() as f64 / RATE as f64;
        let t60 = (when(-35.0) - when(-5.0)) * 2.0;
        // Echo density after Abel and Huang: 1 for a dense, noise-like tail.
        let dense = |ms: usize| {
            let w: Vec<f32> = out[ms * 96..(ms + 30) * 96].iter().step_by(2).copied().collect();
            let s = rms(&w) as f32;
            w.iter().filter(|x| x.abs() > s).count() as f64 / w.len() as f64 / 0.3173
        };
        let (m, s) = out
            .chunks_exact(2)
            .skip(4800)
            .fold((0f64, [0f64; 2]), |(m, s), f| (m + (f[0] * f[1]) as f64, [s[0] + (f[0] as f64).powi(2), s[1] + (f[1] as f64).powi(2)]));
        let alike = m / (s[0] * s[1]).sqrt();
        println!("reverb {decay} s, size {size}: measured {t60:.2} s, density {:.2} at 60 ms, {:.2} at 150 ms, sides alike {alike:.2}", dense(60), dense(150));
        assert!((t60 / decay - 1.0).abs() < 0.12, "{t60}");
        assert!(dense(150) > 0.8);
        assert!(alike.abs() < 0.25);
    }
}

#[test]
fn reverb_does_not_ring() {
    // The tail of noise, seen as a spectrum, should have no bands that outlast the others.
    let e = effect("reverb", &[("decay", n(3.0)), ("damping", n(0.3)), ("mix", n(100.0))]);
    let mut v = noise(0.5, 0.5);
    v.extend(vec![0.0; 96000 * 3]);
    let out = left(&pass(&e, &v, None, 512));
    let mut fft = realfft::RealFftPlanner::<f32>::new();
    let f = fft.plan_fft_forward(16384);
    let mut s = f.make_output_vec();
    let mut power = vec![0f32; s.len()];
    for k in 0..6 {
        let mut t: Vec<f32> =
            out[62000 + k * 8192..][..16384].iter().enumerate().map(|(i, x)| x * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / 16384.0).cos())).collect();
        f.process(&mut t, &mut s).unwrap();
        let sum: f32 = s.iter().map(|c| c.norm_sqr()).sum();
        power.iter_mut().zip(&s).for_each(|(p, c)| *p += c.norm_sqr() / sum);
    }
    let worst = (100..3000).map(|k| 10.0 * (power[k] / (power[k - 40..k + 40].iter().sum::<f32>() / 80.0)).log10()).fold(0.0, f32::max);
    println!("reverb: strongest band stands {worst:.1} dB over its neighbours");
    assert!(worst < 9.0, "{worst}");
}

#[test]
fn echoes_arrive_on_time() {
    let mut v = vec![0f32; 96000 * 2];
    v[0] = 1.0;
    let find = |out: &[f32], ms: f64, ch: usize| {
        let at = (ms * 48.0) as usize;
        out.chunks_exact(2).skip(at.saturating_sub(4)).take(9).map(|f| f[ch].abs()).fold(0.0, f32::max)
    };
    let e = effect("delay", &[("time", n(250.0)), ("feedback", n(0.5)), ("mix", n(50.0)), ("tone", n(20000.0)), ("ping_pong", Value::Bool(false))]);
    let out = pass(&e, &v, None, 512);
    let (one, two) = (find(&out, 250.0, 0), find(&out, 500.0, 0));
    assert!(one > 0.3 && find(&out, 250.0, 1) < 0.01 && (two / one - 0.5).abs() < 0.12, "{one} {two}");
    let e = effect("delay", &[("time", n(250.0)), ("feedback", n(0.5)), ("mix", n(50.0)), ("ping_pong", Value::Bool(true))]);
    let out = pass(&e, &v, None, 512);
    let sides: Vec<bool> = [250.0, 500.0, 750.0].iter().map(|t| find(&out, *t, 0) > find(&out, *t, 1)).collect();
    assert!(sides[0] != sides[1] && sides[1] != sides[2], "{sides:?}");
}

#[test]
fn width_and_chorus() {
    let v: Vec<f32> = noise(1.0, 0.2);
    let mono = pass(&effect("stereo_width", &[("width", n(0.0))]), &v, None, 512);
    assert!(mono.chunks_exact(2).skip(600).all(|f| (f[0] - f[1]).abs() < 1e-6));
    let same = pass(&effect("stereo_width", &[("width", n(100.0))]), &v, None, 512);
    assert!(same.iter().zip(&v).all(|(a, b)| (a - b).abs() < 1e-6));
    let out = pass(&effect("chorus", &[]), &sine(440.0, 0.4, 2.0, RATE), None, 512);
    let apart: Vec<f32> = out.chunks_exact(2).map(|f| f[0] - f[1]).collect();
    assert!(rms(&apart[48000..]) > 0.02, "a chorus is wide");
    assert!((rms_db(&out[96000..]) - rms_db(&sine(440.0, 0.4, 2.0, RATE))).abs() < 3.0);
}

#[test]
fn pitch_lands_on_the_note() {
    for (semitones, cents) in [(7.0, 0.0), (-5.0, 0.0), (0.0, 50.0), (12.0, 0.0), (-12.0, 0.0)] {
        for polyphonic in [false, true] {
            let e = effect("pitch", &[("semitones", n(semitones)), ("cents", n(cents))]);
            let mut u = create(&e, RATE).unwrap();
            u.learn(Arc::new(Learned { polyphonic, ..Default::default() }));
            let out = left(&pass_with(&mut *u, &e, &sine(330.0, 0.4, 6.0, RATE), None, 512));
            let f = 330.0 * 2f64.powf((semitones + cents / 100.0) / 12.0);
            // Short pieces, since a hundredth of a semitone would already turn the phase of a long one.
            let level = out[96000..240_000].chunks_exact(9600).map(|c| tone(c, f, RATE)).sum::<f64>() / 15.0;
            println!("pitch {semitones} {cents} music {polyphonic}: {level:.3} of 0.4");
            assert!((level / 0.4 - 1.0).abs() < 0.08, "{semitones} {cents} {polyphonic} {level}");
        }
    }
}

/// The pitch is read at another speed while pieces are cut, and the level of the voice turns the gain found for the whole.
#[test]
fn moving_settings_do_not_click() {
    for (kind, key, from, to) in [("pitch", "semitones", 0.0, 4.0), ("voice", "level", 10.0, 50.0)] {
        for ease in [vv_core::Ease::Hold, vv_core::Ease::Linear] {
            let mut e = effect(kind, &[]);
            let mut p = vv_core::Param::from(from);
            p.set_key(75, n(from), Some(ease));
            p.set_key(100, n(to), None);
            e.params.insert(key.into(), p);
            let out = left(&pass(&e, &sine(220.0, 0.1, 6.0, RATE), None, 512));
            let bend = out[72_000..].windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max);
            println!("{kind} {ease:?}: {bend:.4}");
            assert!(bend < 0.004, "{kind} {ease:?} {bend}");
        }
    }
}

#[test]
fn distortion_does_not_alias() {
    let kinds = ["tape", "tube", "hard"];
    for kind in kinds {
        let e = effect("distortion", &[("style", Value::Text(kind.into())), ("drive", n(18.0)), ("mix", n(100.0))]);
        let out = left(&pass(&e, &sine(7000.0, 0.5, 1.0, RATE), None, 512));
        let v = &out[12000..44000];
        // Harmonics 5 and 7 of 7 kHz fold down to 13 and 1 kHz without oversampling.
        let folded = tone(v, 1000.0, RATE).max(tone(v, 13000.0, RATE)) / tone(v, 7000.0, RATE);
        println!("{kind}: folded tones at {:.0} dB", 20.0 * folded.log10());
        assert!(folded < 0.004, "{kind} {folded}");
        let out = left(&pass(&e, &sine(300.0, 0.5, 1.0, RATE), None, 512));
        let h = (tone(&out[12000..44000], 600.0, RATE) + tone(&out[12000..44000], 900.0, RATE)) / tone(&out[12000..44000], 300.0, RATE);
        assert!(h > 0.02, "{kind} adds harmonics: {h}");
    }
}

#[test]
fn telephone_is_narrow() {
    let e = effect("telephone", &[]);
    let mid = response(&e, 1200.0, 0.1);
    assert!(response(&e, 100.0, 0.1) < mid - 20.0);
    assert!(response(&e, 9000.0, 0.1) < mid - 20.0);
}
