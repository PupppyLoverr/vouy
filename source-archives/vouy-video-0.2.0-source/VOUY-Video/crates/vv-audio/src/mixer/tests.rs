use super::*;
use crate::dsp::Noise;
use crate::testing::*;
use vv_core::{Angle, Clip, Content, Ease, MediaInfo, MediaKind, SequenceSettings, TrackKind, Transition};

const RATE: u32 = 48000;

/// Sounds by path.
#[derive(Default)]
struct Shelf(HashMap<String, Vec<f32>>);

impl SoundSource for Shelf {
    fn read(&self, media: &MediaItem, start: i64, _: u32, out: &mut [f32]) {
        crate::stretch::copy_from(&self.0[&media.path], start, out);
    }
}

struct Studio {
    project: Project,
    shelf: Shelf,
    next: Id,
}

impl Studio {
    fn new(fps: i64, den: i64) -> Self {
        let settings = SequenceSettings { rate: Rate::new(fps as _, den as _), ..Default::default() };
        let mut project = Project::with_settings("test", settings);
        let id = project.active_sequence;
        let seq = project.sequences.iter_mut().find(|s| s.id == id).unwrap();
        Arc::make_mut(seq).tracks.clear();
        Studio { project, shelf: Shelf::default(), next: 1000 }
    }

    fn id(&mut self) -> Id {
        self.next += 1;
        self.next
    }

    fn sound(&mut self, samples: Vec<f32>) -> Id {
        let id = self.id();
        let info = MediaInfo { duration: samples.len() as f64 / 2.0 / RATE as f64, has_audio: true, channels: 2, sample_rate: RATE, ..Default::default() };
        let path = format!("sound {id}");
        self.shelf.0.insert(path.clone(), samples);
        let item = MediaItem {
            id,
            name: path.clone(),
            path,
            kind: MediaKind::Audio,
            info,
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: None,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        };
        self.project.media.push(Arc::new(item));
        id
    }

    fn seq(&mut self) -> &mut Sequence {
        let id = self.project.active_sequence;
        Arc::make_mut(self.project.sequences.iter_mut().find(|s| s.id == id).unwrap())
    }

    fn track(&mut self) -> Id {
        let id = self.id();
        self.seq().tracks.push(Arc::new(Track::new(id, TrackKind::Audio, "A")));
        id
    }

    fn edit(&mut self, track: Id) -> &mut Track {
        Arc::make_mut(self.seq().tracks.iter_mut().find(|t| t.id == track).unwrap())
    }

    fn clip(&mut self, track: Id, content: Content, start: i64, duration: i64, src_in: f64) -> Id {
        let id = self.id();
        let mut c = Clip::new(id, "clip", content, start, duration);
        c.src_in = src_in;
        let t = self.edit(track);
        t.clips.push(Arc::new(c));
        t.clips.sort_by_key(|c| c.start);
        id
    }

    fn change(&mut self, clip: Id, f: impl FnOnce(&mut Clip)) {
        for t in &mut self.seq().tracks {
            if let Some(c) = Arc::make_mut(t).clips.iter_mut().find(|c| c.id == clip) {
                return f(Arc::make_mut(c));
            }
        }
    }

    fn effect(&mut self, kind: &str, params: &[(&str, Param)]) -> Effect {
        Effect { id: self.id(), kind: kind.into(), enabled: true, params: params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(), masks: vec![] }
    }

    fn transition(&mut self, track: Id, left: Option<Id>, right: Option<Id>, duration: i64, curve: &str) {
        let t = Transition {
            id: self.id(),
            kind: "crossfade".into(),
            left,
            right,
            duration,
            align: Default::default(),
            ease: Default::default(),
            params: [("curve".to_string(), Param::from(curve))].into(),
        };
        self.edit(track).transitions.push(t);
    }

    fn mixer(&mut self) -> Mixer {
        Mixer::new(Arc::new(std::mem::take(&mut self.shelf)))
    }

    fn play(&mut self, start: i64, frames: usize) -> Vec<f32> {
        let shelf = Shelf(self.shelf.0.clone());
        render(&mut Mixer::new(Arc::new(shelf)), &self.project, start, frames, 1024)
    }
}

fn render(m: &mut Mixer, p: &Project, start: i64, frames: usize, block: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    let mut at = start;
    for b in out.chunks_mut(block * 2) {
        m.render(p, p.active_sequence, at, b);
        at += b.len() as i64 / 2;
    }
    out
}

fn media(id: Id) -> Content {
    Content::Media { media: id }
}

fn hiss(seconds: f64, gain: f32, seed: u64) -> Vec<f32> {
    let mut n = Noise(seed);
    (0..(seconds * RATE as f64) as usize * 2).map(|_| n.next() * gain).collect()
}

/// Notes, noise bursts and pauses, a stand-in for real sound.
fn talk(seconds: f64, seed: u64) -> Vec<f32> {
    let mut n = Noise(seed);
    let mut v = hiss(seconds, 0.003, seed + 9);
    let len = v.len() / 2;
    let mut at = 2000;
    while at + 30000 < len {
        let f0 = 110.0 + 80.0 * (n.next().abs() as f64);
        let long = 5000 + (n.next().abs() * 9000.0) as usize;
        for i in 0..long {
            let e = (std::f64::consts::PI * i as f64 / long as f64).sin().powf(0.7);
            let t = i as f64 / RATE as f64;
            let glide = f0 * t * (1.0 + 0.3 * t);
            let x: f64 = (1..18).map(|h| (h as f64 * glide * std::f64::consts::TAU).sin() / (1.0 + (h as f64 - 4.0).abs())).sum();
            v[(at + i) * 2] += (0.18 * e * x) as f32;
            v[(at + i) * 2 + 1] += (0.15 * e * x) as f32;
        }
        at += long + 1500 + (n.next().abs() * 12000.0) as usize;
    }
    v
}

fn worst(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

#[test]
fn a_clip_plays_its_samples() {
    let mut s = Studio::new(30000, 1001);
    let t = s.track();
    let sound = hiss(4.0, 0.5, 3);
    let m = s.sound(sound.clone());
    s.clip(t, media(m), 10, 60, 0.0);
    let out = s.play(0, 5 * 48000);
    let start = Rate::new(30000, 1001).sample(10, RATE) as usize;
    assert!(out[..start * 2].iter().all(|x| *x == 0.0));
    let end = Rate::new(30000, 1001).sample(70, RATE) as usize;
    assert_eq!(out[start * 2..(end - 100) * 2], sound[..(end - 100 - start) * 2]);
    assert!(out[end * 2..].iter().all(|x| *x == 0.0));
}

/// A session that uses nearly everything without echoes.
fn busy(s: &mut Studio) {
    let (voice, music) = (s.sound(talk(14.0, 5)), s.sound(talk(14.0, 77)));
    let (a, b, c) = (s.track(), s.track(), s.track());
    let one = s.clip(a, media(voice), 0, 90, 0.5);
    let two = s.clip(a, media(music), 90, 120, 2.0);
    s.transition(a, Some(one), Some(two), 14, "equal_power");
    let bed = s.clip(b, media(music), 5, 280, 1.0);
    let fast = s.clip(c, media(voice), 20, 100, 1.0);
    let ramp = s.clip(c, media(voice), 130, 120, 2.0);
    s.change(fast, |c| c.speed.rate = 1.3);
    s.change(ramp, |c| {
        let mut p = Param::from(1.0);
        p.set_key(0, 0.7.into(), Some(Ease::EaseInOut));
        p.set_key(100, 1.8.into(), None);
        c.speed.ramp = Some(p);
        c.speed.keep_pitch = false;
    });
    let mut volume = Param::from(0.0);
    volume.set_key(10, (-20.0).into(), Some(Ease::EaseInOut));
    volume.set_key(200, 3.0.into(), None);
    s.change(bed, |c| {
        c.audio.params.insert("volume".into(), volume);
        c.audio.params.insert("fade_in".into(), 20.0.into());
        c.audio.params.insert("fade_out".into(), 30.0.into());
    });
    let duck = s.effect("ducking", &[("sidechain", (a as f64).into())]);
    let comp = s.effect("compressor", &[]);
    let limit = s.effect("limiter", &[("gain", 6.0.into())]);
    let eq = s.effect("eq", &[("low_gain", 4.0.into())]);
    s.edit(b).channel.effects = vec![eq, duck];
    s.edit(a).channel.effects = vec![comp];
    s.seq().master.effects = vec![limit];
}

#[test]
fn block_size_and_start_do_not_matter() {
    let mut s = Studio::new(30, 1);
    busy(&mut s);
    let len = 9 * 48000;
    let mut m = s.mixer();
    let whole = render(&mut m, &s.project, 0, len, 1024);
    assert!(rms_db(&whole) > -40.0);
    m.seek();
    let other = render(&mut m, &s.project, 0, len, 333);
    assert_eq!(whole, other);
    for start in [777usize, 48000, 100_001, 200_000, 300_123] {
        let part = render(&mut m, &s.project, start as i64, 30000, 800);
        let d = worst(&part, &whole[start * 2..]);
        println!("start {start}: {:.1} dB", 20.0 * d.max(1e-9).log10());
        assert!(d < 0.004, "start {start} {d}");
    }
}

#[test]
fn a_cut_changes_nothing() {
    for (fps, den) in [(30, 1), (30000, 1001)] {
        for (speed, back, keep) in [(1.0, false, true), (1.25, false, true), (0.8, false, false), (1.0, true, false)] {
            let build = |cut: Option<i64>| {
                let mut s = Studio::new(fps, den);
                let m = s.sound(talk(10.0, 5));
                let t = s.track();
                let e = s.effect("compressor", &[]);
                let id = s.clip(t, media(m), 3, 180, 0.7);
                s.change(id, |c| {
                    c.speed.rate = speed;
                    c.speed.reverse = back;
                    c.speed.keep_pitch = keep;
                    c.audio.effects = vec![e];
                });
                if let Some(at) = cut {
                    let whole = s.edit(t).clips[0].clone();
                    let step = speed * den as f64 / fps as f64;
                    let mut right = (*whole).clone();
                    right.id += 5000;
                    right.start += at;
                    right.duration -= at;
                    if !back {
                        right.src_in += at as f64 * step;
                    }
                    s.change(id, |c| {
                        c.duration = at;
                        if back {
                            c.src_in += (180 - at) as f64 * step;
                        }
                    });
                    s.edit(t).clips.push(Arc::new(right));
                }
                s.play(0, 48000 * 6)
            };
            let d = worst(&build(None), &build(Some(77)));
            assert!(d < 0.002, "{fps} {speed} {back} {keep}: {d}");
        }
    }
}

#[test]
fn crossfades_keep_their_power() {
    let mut s = Studio::new(25, 1);
    let (a, b) = (s.sound(hiss(10.0, 0.3, 1)), s.sound(hiss(10.0, 0.3, 2)));
    let t = s.track();
    let (l, r) = (s.clip(t, media(a), 0, 100, 1.0), s.clip(t, media(b), 100, 100, 3.0));
    s.transition(t, Some(l), Some(r), 50, "equal_power");
    let out = s.play(0, 8 * 48000);
    let before = rms_db(&out[48000..96000]);
    for i in 0..10 {
        let from = (3 * 48000 + i * 4800) * 2;
        let v = rms_db(&out[from..from + 9600]);
        assert!((v - before).abs() < 0.4, "{i}: {v} {before}");
    }
}

#[test]
fn cuts_do_not_click() {
    let mut s = Studio::new(30, 1);
    let (a, b) = (s.sound(sine(100.0, 0.8, 8.0, RATE)), s.sound(sine(140.0, 0.8, 8.0, RATE)));
    let t = s.track();
    s.clip(t, media(a), 0, 41, 1.003);
    s.clip(t, media(b), 41, 40, 2.0011);
    s.clip(t, media(a), 100, 31, 1.0021);
    let out = left(&s.play(0, 5 * 48000));
    let bend = out.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max);
    assert!(bend < 0.02, "{bend}");
}

/// Files with nothing to spare at either end cannot cross over.
#[test]
fn whole_files_side_by_side_do_not_click() {
    let mut s = Studio::new(30, 1);
    let cut = |f: f64, from: usize| sine(f, 0.8, 3.0, RATE)[from * 2..(from + 48000) * 2].to_vec();
    let (a, b) = (s.sound(cut(100.25, 0)), s.sound(cut(140.0, 90)));
    let t = s.track();
    for (i, m) in [a, b, a].into_iter().enumerate() {
        s.clip(t, media(m), i as i64 * 30, 30, 0.0);
    }
    let whole = s.play(0, 3 * 48000);
    let out = left(&whole);
    let step = out[..out.len() - 200].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(step < 0.03, "{step}");
    for start in [47_996, 48_003, 48_130, 96_050] {
        assert!(worst(&s.play(start, 2000), &whole[start as usize * 2..]) < 1e-5, "{start}");
    }
    // A loop that closes stays exactly as it is.
    let loops = sine(100.0, 0.8, 1.0, RATE);
    let mut s = Studio::new(30, 1);
    let (m, t) = (s.sound(loops.clone()), s.track());
    for i in 0..3 {
        s.clip(t, media(m), i * 30, 30, 0.0);
    }
    let out = s.play(0, 3 * 48000 - 200);
    assert!(out.chunks(96000).all(|c| c == &loops[..c.len()]));
}

#[test]
fn delays_are_made_up_for() {
    for kind in ["limiter", "gate", "noise_reduction", "dereverb", "voice", "distortion", "telephone", "pitch"] {
        let mut s = Studio::new(30, 1);
        let mut v = vec![0f32; 48000 * 2 * 6];
        for k in 0..5 {
            for i in 0..1200 {
                let x = 0.5 * (-(i as f32) / 200.0).exp() * (i as f32 * 0.21).sin();
                v[(48000 * k + 30000 + i) * 2] = x;
                v[(48000 * k + 30000 + i) * 2 + 1] = x;
            }
        }
        let m = s.sound(v);
        let t = s.track();
        let id = s.clip(t, media(m), 0, 180, 0.0);
        let dry = left(&s.play(0, 48000 * 6));
        let mut runs = vec![];
        for place in 0..3 {
            let params: &[(&str, Param)] = if kind == "pitch" { &[("semitones", 0.0.into())] } else { &[] };
            let e = s.effect(kind, params);
            s.change(id, |c| c.audio.effects = if place == 0 { vec![e.clone()] } else { vec![] });
            s.edit(t).channel.effects = if place == 1 { vec![e.clone()] } else { vec![] };
            s.seq().master.effects = if place == 2 { vec![e] } else { vec![] };
            runs.push(left(&s.play(0, 48000 * 6)));
        }
        for wet in &runs {
            let score = |shift: i64| -> f64 { (100_000..240_000).map(|i| wet[(i as i64 + shift) as usize].abs() as f64 * dry[i].abs() as f64).sum() };
            let best = (-600..600).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap();
            // The steep filters of the telephone hold sound back by half a millisecond by nature.
            assert!(best.abs() <= if kind == "telephone" { 30 } else { 12 }, "{kind} is off by {best}");
        }
    }
}

#[test]
fn nesting_changes_nothing() {
    let mut s = Studio::new(30, 1);
    busy(&mut s);
    let direct = s.play(0, 6 * 48000);
    let inner = s.project.active_sequence;
    let id = s.id();
    let mut outer = s.project.blank_sequence("outer", SequenceSettings { rate: Rate::new(30, 1), ..Default::default() });
    outer.id = id;
    outer.tracks.clear();
    s.project.sequences.push(Arc::new(outer));
    s.project.active_sequence = id;
    let t = s.track();
    s.clip(t, Content::Sequence { sequence: inner }, 0, 200, 0.0);
    let nested = s.play(0, 6 * 48000);
    assert_eq!(worst(&direct, &nested), 0.0);
    // A sequence that contains itself must end somewhere.
    let c = s.edit(t).clips[0].id;
    s.change(c, |c| c.content = Content::Sequence { sequence: id });
    s.play(0, 2000);
}

#[test]
fn multicam_uses_the_chosen_sound() {
    let mut s = Studio::new(30, 1);
    let (a, b) = (s.sound(sine(300.0, 0.5, 9.0, RATE)), s.sound(sine(500.0, 0.5, 9.0, RATE)));
    let id = s.id();
    let angles = vec![Angle { name: "1".into(), media: a, offset: 0.5, sure: None }, Angle { name: "2".into(), media: b, offset: 0.0, sure: None }];
    s.project.multicams.push(Arc::new(Multicam { id, name: "cam".into(), angles, audio_angle: None }));
    let t = s.track();
    s.clip(t, Content::Multicam { multicam: id, angle: 0 }, 0, 60, 1.0);
    let v = left(&s.play(0, 48000));
    assert!(tone(&v[4800..], 300.0, RATE) > 0.45 && tone(&v[4800..], 500.0, RATE) < 0.01);
    let expected = (0.5 * (std::f64::consts::TAU * 300.0 * (1.5 + 0.25)).sin()) as f32;
    assert!((v[12000] - expected).abs() < 1e-3);
    Arc::make_mut(&mut s.project.multicams[0]).audio_angle = Some(1);
    let v = left(&s.play(0, 48000));
    assert!(tone(&v[4800..], 300.0, RATE) < 0.01 && tone(&v[4800..], 500.0, RATE) > 0.45);
}

#[test]
fn ducking_starts_before_the_voice() {
    let mut s = Studio::new(30, 1);
    let (music, voice) = (s.sound(sine(440.0, 0.4, 10.0, RATE)), s.sound(sine(150.0, 0.4, 3.0, RATE)));
    let (v, m) = (s.track(), s.track());
    s.clip(m, media(music), 0, 300, 0.0);
    s.clip(v, media(voice), 120, 60, 0.0);
    let e = s.effect("ducking", &[("sidechain", (v as f64).into()), ("amount", (-12.0).into()), ("attack", 100.0.into())]);
    s.edit(m).channel.effects = vec![e];
    let out = left(&s.play(0, 10 * 48000));
    let level = |from: f64| 20.0 * tone(&out[(from * 48000.0) as usize..(from * 48000.0) as usize + 2400], 440.0, RATE).log10();
    let full = level(1.0);
    assert!((level(5.0) - full + 12.0).abs() < 0.5, "{} {full}", level(5.0));
    assert!(level(4.0) - full < -8.0, "{}", level(4.0) - full);
    assert!((level(3.8) - full).abs() < 0.5);
    assert!((level(8.5) - full).abs() < 0.5);
    // Soloing the music leaves the ducking as it was, muting the voice ends it.
    s.edit(m).solo = true;
    let solo = left(&s.play(0, 6 * 48000));
    assert!((20.0 * tone(&solo[5 * 48000..], 440.0, RATE).log10() - full + 12.0).abs() < 0.5);
    s.edit(m).solo = false;
    s.edit(v).muted = true;
    let alone = left(&s.play(0, 6 * 48000));
    assert!((20.0 * tone(&alone[5 * 48000..], 440.0, RATE).log10() - full).abs() < 0.1);
}

#[test]
fn speed_moves_pitch_only_when_asked() {
    for (rate, back) in [(2.0, false), (0.5, false), (1.5, true), (1.0, true)] {
        for keep in [true, false] {
            let mut s = Studio::new(30, 1);
            let m = s.sound(sine(400.0, 0.5, 12.0, RATE));
            let t = s.track();
            let id = s.clip(t, media(m), 0, 90, 1.0);
            s.change(id, |c| {
                c.speed.rate = rate;
                c.speed.reverse = back;
                c.speed.keep_pitch = keep;
            });
            let v = left(&s.play(0, 3 * 48000));
            let f = if keep { 400.0 } else { 400.0 * rate };
            let level = tone(&v[24000..120_000], f, RATE);
            assert!((level - 0.5).abs() < 0.03, "{rate} {back} {keep}: {level}");
        }
    }
}

#[test]
fn reversed_sound_is_the_mirror_image() {
    let mut s = Studio::new(30, 1);
    let sound = talk(6.0, 4);
    let m = s.sound(sound.clone());
    let t = s.track();
    let id = s.clip(t, media(m), 0, 60, 1.0);
    s.change(id, |c| {
        c.speed.reverse = true;
        c.speed.keep_pitch = false;
    });
    let v = s.play(0, 96000);
    for i in 200..95800 {
        assert!((v[i * 2] - sound[(48000 + 96000 - i) * 2]).abs() < 1e-3, "{i}");
    }
}

#[test]
fn levels_and_faders() {
    let mut s = Studio::new(30, 1);
    let m = s.sound(sine(1000.0, 0.5, 5.0, RATE));
    let (a, b) = (s.track(), s.track());
    let id = s.clip(a, media(m), 0, 100, 0.0);
    s.clip(b, media(m), 0, 100, 0.0);
    s.change(id, |c| {
        c.audio.params.insert("volume".into(), 6.0206.into());
    });
    s.edit(a).channel.params.insert("pan".into(), 1.0.into());
    s.edit(b).channel.params.insert("volume".into(), (-96.0).into());
    s.seq().master.params.insert("volume".into(), 6.0206.into());
    let p = s.project.clone();
    let mut mixer = s.mixer();
    let mut out = vec![0.0; 9600];
    let l = mixer.render(&p, p.active_sequence, 4800, &mut out);
    let peak = |v: [f32; 2], w: [f32; 2]| assert!((v[0] - w[0]).abs() < 0.01 && (v[1] - w[1]).abs() < 0.01, "{v:?} {w:?}");
    peak(l.tracks[&a], [0.0, 2f32.sqrt()]);
    peak(l.tracks[&b], [0.0, 0.0]);
    peak(l.master, [0.0, 8f32.sqrt()]);
    assert!(out.iter().any(|x| *x > 2.8), "the mix must not be clipped");
}

#[test]
fn moving_volume_is_smooth() {
    let mut s = Studio::new(30, 1);
    let m = s.sound(vec![0.5; 48000 * 8]);
    let t = s.track();
    let id = s.clip(t, media(m), 0, 120, 0.0);
    let mut p = Param::from(0.0);
    p.set_key(15, 0.0.into(), Some(Ease::EaseInOut));
    p.set_key(30, (-30.0).into(), None);
    s.change(id, |c| {
        c.audio.params.insert("volume".into(), p);
    });
    let v = left(&s.play(0, 2 * 48000));
    assert!((v[20000] - 0.5).abs() < 1e-4 && (v[60000] - 0.5 * 10f32.powf(-1.5)).abs() < 1e-4);
    let bend = v[20000..60000].windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max);
    assert!(bend < 2e-6, "{bend}");
}

/// Eight tracks with three effects each must run at least twenty times faster than real time.
#[test]
fn eight_tracks_are_fast() {
    let mut s = Studio::new(30, 1);
    let sets = [["eq", "compressor", "reverb"], ["eq", "gate", "deesser"], ["eq", "compressor", "limiter"], ["noise_reduction", "eq", "compressor"]];
    for i in 0..8 {
        let m = s.sound(talk(22.0, i as u64 + 1));
        let t = s.track();
        s.clip(t, media(m), 0, 600, 0.5);
        let bands: &[(&str, Param)] = &[("low_gain", 3.0.into()), ("mid1_gain", (-3.0).into()), ("mid2_gain", 2.0.into()), ("high_gain", 4.0.into())];
        let e = sets[i % 4].map(|k| s.effect(k, if k == "eq" { bands } else { &[] }));
        s.edit(t).channel.effects = e.to_vec();
    }
    let p = s.project.clone();
    let mut m = s.mixer();
    render(&mut m, &p, 0, 1024, 1024);
    let t = Watch::new();
    render(&mut m, &p, 1024, 48000 * 15, 1024);
    let times = 15.0 / t.seconds();
    println!("8 tracks with 3 effects each: {times:.0} times real time");
    assert!(times > if cfg!(debug_assertions) { 4.0 } else { 20.0 }, "{times}");
}

#[test]
fn edits_are_heard_at_once_and_quietly() {
    fn is_send<T: Send>(_: &T) {}
    let mut s = Studio::new(30, 1);
    let m = s.sound(sine(200.0, 0.4, 20.0, RATE));
    let (a, b) = (s.track(), s.track());
    let one = s.clip(a, media(m), 0, 300, 0.0);
    let two = s.clip(b, media(m), 0, 300, 5.0);
    let e = s.effect("reverb", &[]);
    s.edit(b).channel.effects = vec![e];
    s.edit(b).muted = true;
    let mut mixer = s.mixer();
    is_send(&mixer);
    let mut out = render(&mut mixer, &s.project, 0, 48000, 480);
    // A fader pulled down, a clip trimmed, another track changed: none of it may click.
    for (i, db) in [-3.0, -6.0, -9.0, -12.0].into_iter().enumerate() {
        s.edit(a).channel.params.insert("volume".into(), Param::from(db));
        s.change(one, |c| c.duration -= 5);
        s.change(two, |c| c.name = format!("{i}"));
        out.extend(render(&mut mixer, &s.project, 48000 + i as i64 * 4800, 4800, 480));
    }
    let v = left(&out);
    let bend = v[200..].windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max);
    assert!(bend < 0.0006, "{bend}");
    assert!((tone(&v[64800..67200], 200.0, RATE) - 0.4 * 10f64.powf(-12.0 / 20.0)).abs() < 0.003);
}

#[test]
fn muting_and_cutting_while_playing_never_clicks() {
    let mut s = Studio::new(30, 1);
    let m = s.sound(sine(150.0, 0.4, 20.0, RATE));
    let (a, b) = (s.track(), s.track());
    let one = s.clip(a, media(m), 0, 500, 0.0);
    s.clip(b, media(m), 0, 500, 0.2015);
    let mut mixer = s.mixer();
    let mut at = 0;
    let mut out = vec![];
    let mut play = |s: &Studio, out: &mut Vec<f32>| {
        out.extend(render(&mut mixer, &s.project, at, 9600, 480));
        at += 9600;
    };
    let jumps = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    play(&s, &mut out);
    s.edit(b).muted = true;
    play(&s, &mut out);
    s.edit(b).muted = false;
    play(&s, &mut out);
    s.edit(b).solo = true;
    play(&s, &mut out);
    s.edit(b).solo = false;
    play(&s, &mut out);
    let steep = jumps(&left(&out)[600..]);
    assert!(steep < 0.8 * std::f32::consts::TAU * 150.0 / RATE as f32 * 1.1, "{steep}");
    let quiet = left(&out);
    assert!((tone(&quiet[12800..16000], 150.0, RATE) - 0.4).abs() < 0.003, "muted track still heard");
    let e = s.effect("reverb", &[]);
    s.edit(a).channel.effects = vec![e];
    play(&s, &mut out);
    s.edit(a).channel.effects.clear();
    play(&s, &mut out);
    s.change(one, |c| c.start += 7);
    play(&s, &mut out);
    s.edit(a).clips.clear();
    play(&s, &mut out);
    s.clip(a, media(m), 0, 500, 1.0);
    play(&s, &mut out);
    let steep = jumps(&left(&out)[600..]);
    assert!(steep < 0.05, "{steep}");
}
