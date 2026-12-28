//! What is heard while a hand moves the playhead of a film that stands. An ear takes the place of the sound card.

use std::f64::consts::TAU;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use vv_core::edit::{Placement, Target, TrackPatch};
use vv_core::model::TrackKind;
use vv_core::{Command, Id, Rate, SequenceSettings, Value};
use vv_engine::{Ear, Folders, NewProject, Session, write_wav};

const RATE: u32 = 48000;
/// 25 pictures a second.
const FRAME: usize = 1920;
const BLOCK: usize = 480;

struct Room {
    dir: PathBuf,
    session: Arc<Session>,
}

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-scrub-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let session = Session::new(Folders::inside(&dir.join("home")));
        session.set_auto_analyse(false);
        let settings = SequenceSettings { width: 320, height: 180, rate: Rate::new(25, 1), sample_rate: RATE, ..Default::default() };
        session.create(NewProject { name: "Scrub".into(), settings });
        Room { dir, session }
    }

    /// Lays a sound from the start of the film on a new track.
    fn lay(&self, name: &str, sound: &[[f32; 2]]) -> Id {
        let path = self.dir.join(format!("{name}.wav"));
        write_wav(&path, sound.as_flattened(), 2, RATE).unwrap();
        let got = self.session.import("test", &[path], None);
        assert!(got.failed.is_empty(), "{:?}", got.failed);
        let sequence = self.session.project().active_sequence;
        let add = Command::AddTrack { sequence, kind: TrackKind::Audio, name: Some(name.into()), index: None, role: None };
        self.session.apply("test", add).unwrap();
        let track = self.session.project().active().tracks.iter().find(|t| t.name == name).unwrap().id;
        let clip = Command::AddMediaClip { media: got.added[0], video_track: None, audio_track: Some(track), start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite };
        self.session.apply("test", clip).unwrap();
        track
    }

    /// Moves the playhead as a hand does and waits for the piece.
    fn scrub(&self, ear: &Ear, frame: i64) {
        self.session.player().scrub(frame);
        until("a piece", || ear.ready());
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let began = Instant::now();
    while !f() {
        assert!(began.elapsed() < Duration::from_secs(20), "{what} took too long");
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// The note of each second of the film of tones.
fn note(second: usize) -> f64 {
    300.0 + 70.0 * second as f64
}

/// Every second has a tone of its own, without a break in between.
fn tones(seconds: usize) -> Vec<[f32; 2]> {
    let mut turn = 0.0;
    (0..seconds * RATE as usize)
        .map(|i| {
            turn += note(i / RATE as usize) / RATE as f64;
            [((turn * TAU).sin() * 0.5) as f32; 2]
        })
        .collect()
}

fn steady(freq: f64, seconds: usize) -> Vec<[f32; 2]> {
    (0..seconds * RATE as usize).map(|i| [((i as f64 * freq * TAU / RATE as f64).sin() * 0.5) as f32; 2]).collect()
}

/// The second of the film of tones whose note is loudest.
fn second_of(v: &[[f32; 2]], rate: u32) -> usize {
    let power = |f: f64| {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, x) in v.iter().enumerate() {
            let (s, c) = (f * TAU * i as f64 / rate as f64).sin_cos();
            a += x[0] as f64 * c;
            b += x[0] as f64 * s;
        }
        a.hypot(b)
    };
    (0..12).max_by(|a, b| power(note(*a)).total_cmp(&power(note(*b)))).unwrap()
}

/// The largest step between two samples. Silence comes before the first.
fn largest_step(v: &[[f32; 2]]) -> f32 {
    let mut last = [0.0; 2];
    v.iter().fold(0.0, |m, x| {
        let d = (x[0] - last[0]).abs().max((x[1] - last[1]).abs());
        last = *x;
        m.max(d)
    })
}

/// The largest step of a tone at half of full scale.
fn step_of(freq: f64, rate: u32) -> f32 {
    (0.5 * TAU * freq / rate as f64) as f32
}

fn loud(v: &[[f32; 2]]) -> Option<(usize, usize)> {
    let is = |x: &[f32; 2]| x[0].abs().max(x[1].abs()) > 1e-4;
    Some((v.iter().position(is)?, v.iter().rposition(is)?))
}

fn rms(v: &[[f32; 2]]) -> f64 {
    (v.iter().map(|x| (x[0] as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
}

#[test]
fn a_move_plays_the_sound_of_its_place_once() {
    for rate in [48000, 44100] {
        let room = Room::new();
        room.lay("tones", &tones(12));
        let mut ear = room.session.player().ear(rate);
        assert!(ear.take(BLOCK).iter().all(|x| *x == [0.0; 2]));
        // Jumps both ways, and single steps.
        for frame in [30, 257, 258, 77, 76, 2, 0, 290] {
            // Quick moves are a drag, and its pieces are longer.
            room.session.player().seek(room.session.player().state().frame);
            room.scrub(&ear, frame);
            let v = ear.take(rate as usize / 2);
            let (a, b) = loud(&v).expect("something is heard");
            let long = (b - a) as f64 / rate as f64;
            // Going back to the first frame there is nothing before it to go on into.
            let least = if frame == 0 { 0.04 } else { 0.085 };
            assert!((least..0.12).contains(&long), "frame {frame} is heard for {long:.3} s");
            assert_eq!(second_of(&v[a..b], rate), frame as usize / 25, "frame {frame}");
            let (most, own) = (largest_step(&v), step_of(note(frame as usize / 25), rate));
            assert!(most < own * 1.02, "frame {frame}: a step of {most}, the tone has {own}");
            assert!(v[b + rate as usize / 100..].iter().all(|x| *x == [0.0; 2]), "silence is silent");
            // The hand rests.
            room.session.player().scrub(frame);
            std::thread::sleep(Duration::from_millis(5));
            assert!(!ear.ready() && ear.take(BLOCK).iter().all(|x| *x == [0.0; 2]));
        }
    }
}

/// A click that rings for a moment, some milliseconds into each of these frames.
fn clicks(at: &[(i64, f64)], frames: i64) -> Vec<[f32; 2]> {
    let mut v = vec![[0.0f32; 2]; frames as usize * FRAME];
    for (frame, ms) in at {
        let from = *frame as usize * FRAME + (ms * RATE as f64 / 1000.0) as usize;
        for i in 0..480 {
            v[from + i] = [(0.8 * (-(i as f64) / 60.0).exp() * (i as f64 * 0.4).cos()) as f32; 2];
        }
    }
    v
}

#[test]
fn going_back_turns_the_piece_round() {
    let room = Room::new();
    let film = clicks(&[(50, 10.0)], 200);
    room.lay("clicks", &film);
    let mut ear = room.session.player().ear(RATE);
    let frame = &film[50 * FRAME..51 * FRAME];
    // A piece rises for 4 ms before its place.
    let rise = 192;
    let same = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3;
    room.scrub(&ear, 50);
    let there = ear.take(RATE as usize / 4);
    assert!(there[rise..rise + FRAME].iter().zip(frame).all(|(a, b)| same(*a, *b)), "the whole frame at full level");
    room.scrub(&ear, 150);
    ear.take(RATE as usize / 4);
    room.scrub(&ear, 50);
    let back = ear.take(RATE as usize / 4);
    assert!(back[rise..rise + FRAME].iter().zip(frame.iter().rev()).all(|(a, b)| same(*a, *b)), "the same frame from its end");
    // An attack on the first sample of a frame keeps its edge.
    let room = Room::new();
    let film = clicks(&[(50, 0.0)], 200);
    room.lay("clicks", &film);
    let mut ear = room.session.player().ear(RATE);
    room.scrub(&ear, 50);
    assert!(same(ear.take(BLOCK)[rise], film[50 * FRAME]));
}

#[test]
fn nothing_older_than_the_newest_move_begins() {
    let room = Room::new();
    room.lay("tones", &tones(12));
    let mut ear = room.session.player().ear(RATE);
    // A finished piece waits when the hand is already elsewhere.
    for (a, b) in [(30, 200), (280, 60), (110, 290), (10, 260), (240, 90)] {
        room.session.player().seek(150);
        ear.take(BLOCK);
        room.scrub(&ear, a);
        room.session.player().scrub(b);
        let mut v = ear.take(BLOCK);
        until("the newest", || {
            v.extend(ear.take(BLOCK));
            rms(&v[v.len() - BLOCK..]) > 0.05
        });
        v.extend(ear.take(RATE as usize / 4));
        let (from, to) = loud(&v).expect("the newest is heard");
        for part in v[from..to].chunks(BLOCK).filter(|p| p.len() == BLOCK && rms(p) > 0.05) {
            assert_eq!(second_of(part, RATE), b as usize / 25, "from {a} to {b}");
        }
    }
    // A fast drag through the film, heard as it goes.
    room.scrub(&ear, 0);
    let mut v = vec![];
    let began = Instant::now();
    for i in 1..=100 {
        room.session.player().scrub(i * 11 / 4);
        v.extend(ear.take(BLOCK));
        std::thread::sleep((began + Duration::from_millis(10 * i as u64)).saturating_duration_since(Instant::now()));
    }
    let heard = |v: &[[f32; 2]]| v.chunks(BLOCK * 2).filter(|p| rms(p) > 0.05).map(|p| second_of(p, RATE)).collect::<Vec<_>>();
    let on_the_way = heard(&v);
    assert!(on_the_way.is_sorted(), "{on_the_way:?}");
    let seconds: std::collections::BTreeSet<usize> = on_the_way.into_iter().collect();
    assert!(seconds.len() >= 7, "heard only the seconds {seconds:?}");
    // The hand stops in the last second. Nothing else comes after it, and then nothing at all.
    let mut v = vec![];
    until("the last place", || {
        v = ear.take(BLOCK * 2);
        rms(&v) > 0.05 && second_of(&v, RATE) == 11
    });
    let after = ear.take(RATE as usize / 2);
    assert!(heard(&after).iter().all(|s| *s == 11));
    assert!(after[RATE as usize / 4..].iter().all(|x| *x == [0.0; 2]));
}

#[test]
fn a_drag_is_one_sound_and_not_many() {
    let room = Room::new();
    room.lay("tone", &steady(440.0, 20));
    let mut ear = room.session.player().ear(RATE);
    // Frames for each move, and milliseconds between moves.
    for (frames, ms) in [(1, 40), (1, 80), (1, 33), (2, 16), (12, 16), (31, 8), (-1, 40), (-1, 80), (-9, 16)] {
        room.session.player().seek(if frames > 0 { 0 } else { 480 });
        ear.take(BLOCK * 4);
        let mut v = vec![];
        let mut at = if frames > 0 { 0 } else { 480 };
        for _ in 0..(480 / i64::abs(frames)).min(1200 / ms) {
            at += frames;
            room.scrub(&ear, at);
            // The clock of the test is the sound, but the pace of the hand is real.
            v.extend(ear.take(ms as usize * 48));
            std::thread::sleep(Duration::from_millis(ms as u64).saturating_sub(Duration::from_millis(1)));
        }
        let (most, own) = (largest_step(&v), step_of(440.0, RATE));
        // Nobody knows at the first move that more will follow.
        let mut levels: Vec<f64> = v[v.len().min(RATE as usize / 4) / 2..].chunks_exact(BLOCK).map(rms).collect();
        levels.sort_by(f64::total_cmp);
        // A busy computer may hold the hand of the test up once.
        let (low, high) = (levels[levels.len() / 25], levels[levels.len() - 1]);
        println!("{frames} frames every {ms} ms: levels {low:.3} to {high:.3}, largest step {:.2} of the tone's own", most / own);
        assert!(most < own * 1.35, "{frames} frames every {ms} ms: a step of {most}, the tone has {own}");
        assert!(low > 0.25 && high < 0.45, "{frames} frames every {ms} ms: levels from {low:.3} to {high:.3}");
    }
}

#[test]
fn play_right_after_a_move_is_clean() {
    let room = Room::new();
    let film = steady(440.0, 20);
    room.lay("tone", &film);
    let player = room.session.player();
    let mut ear = player.ear(RATE);
    let own = step_of(440.0, RATE);
    for wait in [0, BLOCK, RATE as usize / 25, RATE as usize / 12] {
        player.seek(10);
        ear.take(RATE as usize / 5);
        room.scrub(&ear, 100);
        let mut v = ear.take(wait);
        player.play();
        let began = Instant::now();
        while v.len() < RATE as usize / 2 {
            v.extend(ear.take(BLOCK));
            std::thread::sleep((began + Duration::from_millis(v.len().saturating_sub(wait) as u64 / 48)).saturating_duration_since(Instant::now()));
        }
        assert!(!ear.ready());
        let most = largest_step(&v);
        println!("play {wait} frames after a move: largest step {:.2} of the tone's own", most / own);
        assert!(most < own * 1.5, "play {wait} frames after a move: a step of {most}, the tone has {own}");
        // From there on it is the film and nothing else.
        let tail = &v[v.len() - 4800..];
        let at = (0..FRAME * 40).find(|at| tail.iter().zip(&film[100 * FRAME + at..]).all(|(a, b)| (a[0] - b[0]).abs() < 1e-3));
        assert!(at.is_some(), "the film goes on from the place");
        player.pause();
        until("the end of the film's sound", || ear.take(BLOCK).iter().all(|x| *x == [0.0; 2]));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!ear.ready() && ear.take(RATE as usize / 5).iter().all(|x| *x == [0.0; 2]), "the piece is not heard again");
    }
}

#[test]
fn only_a_hand_is_heard_and_only_when_it_is_wanted() {
    let room = Room::new();
    room.lay("tones", &tones(12));
    let player = room.session.player();
    let mut ear = player.ear(RATE);
    let mut silent = |ms: u64| {
        std::thread::sleep(Duration::from_millis(ms));
        !ear.ready() && ear.take(RATE as usize / 5).iter().all(|x| *x == [0.0; 2])
    };
    assert!(player.state().scrub_sound, "it is on at first");
    // Agents and the program itself use `seek`.
    player.seek(100);
    assert!(silent(60));
    assert_eq!(player.state().frame, 100);
    player.set_scrub_sound(false);
    player.scrub(150);
    assert!(silent(60) && !player.state().scrub_sound);
    assert_eq!(player.state().frame, 150);
    player.set_scrub_sound(true);
    player.set_volume(0.0);
    player.scrub(151);
    assert!(silent(60));
    player.set_volume(1.0);
    // An agent that moves the playhead away also ends what the hand made sound.
    room.scrub(&ear, 200);
    assert!(rms(&ear.take(BLOCK * 2)) > 0.1);
    player.seek(20);
    assert!(ear.take(BLOCK)[RATE as usize / 200 + 1..].iter().all(|x| *x == [0.0; 2]));
    // While the film plays, a move goes to another place in it and adds nothing.
    player.play();
    player.scrub(60);
    std::thread::sleep(Duration::from_millis(30));
    assert!(!ear.ready() && player.state().playing);
}

#[test]
fn without_a_sound_output_the_playhead_still_moves() {
    let room = Room::new();
    room.lay("tones", &tones(12));
    let player = room.session.player();
    for f in 1..20 {
        player.scrub(f * 10);
    }
    until("the picture", || player.picture().is_some_and(|(f, _)| f == 190));
    assert_eq!((player.state().frame, player.state().output), (190, None));
    player.play();
    until("the film to go on", || player.state().frame > 193);
}

#[test]
fn the_film_goes_on_when_the_headphones_are_pulled_out() {
    let room = Room::new();
    room.lay("tones", &tones(12));
    let p = room.session.player();
    let mut ear = p.ear(RATE);
    p.play();
    let began = Instant::now();
    for n in 1..60 {
        ear.take(BLOCK);
        std::thread::sleep((began + Duration::from_millis(10 * n)).saturating_duration_since(Instant::now()));
    }
    let at = p.state().frame;
    assert!(p.state().output.is_some() && (8..30).contains(&at), "{at}");
    drop(ear);
    until("going on without them", || p.state().frame > at + 25);
    let s = p.state();
    assert!(s.playing && s.output.is_none() && s.frame < at + 40, "it goes on from where it stood: {} after {at}", s.frame);
    p.pause();
    p.scrub(40);
    until("the picture", || p.picture().is_some_and(|x| x.0 == 40));
}

#[test]
fn many_hands_at_once_never_hang() {
    let room = Room::new();
    room.lay("tones", &tones(12));
    let s = &room.session;
    let mut ear = s.player().ear(RATE);
    let stop = AtomicBool::new(false);
    let slowest = std::thread::scope(|scope| {
        let hand = |k: u64| {
            let (mut n, mut slowest) = (k + 1, Duration::ZERO);
            while !stop.load(Ordering::Relaxed) {
                n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let frame = (n >> 33) as i64 % 320 - 10;
                let began = Instant::now();
                let p = s.player();
                match k {
                    0 => p.play(),
                    1 => p.pause(),
                    2 => p.toggle(),
                    3 => p.set_speed([1.0, -1.0, 2.0, 0.25][frame.unsigned_abs() as usize % 4]),
                    4 => p.set_scrub_sound(frame % 2 == 0),
                    5 => drop(s.apply("test", Command::AddMarker { sequence: s.project().active_sequence, frame: frame.max(0), name: "x".into(), note: String::new(), color: 0, duration: 0 })),
                    6 => p.seek(frame),
                    _ => p.scrub(frame),
                }
                slowest = slowest.max(began.elapsed());
                std::thread::sleep(Duration::from_micros(200 + (n >> 50) % 3000));
            }
            slowest
        };
        let hands: Vec<_> = (0..10).map(|k| scope.spawn(move || hand(k))).collect();
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(2500) {
            assert!(ear.take(BLOCK).iter().all(|x| x[0].is_finite() && x[0].abs() <= 1.2));
            std::thread::sleep(Duration::from_millis(9));
        }
        stop.store(true, Ordering::Relaxed);
        hands.into_iter().map(|h| h.join().unwrap()).max().unwrap()
    });
    assert!(slowest < Duration::from_secs(2), "a call took {slowest:?}");
    // Everything still works afterwards.
    let p = s.player();
    p.pause();
    p.set_speed(1.0);
    p.set_scrub_sound(true);
    p.seek(100);
    until("the picture", || p.picture().is_some_and(|x| x.0 == 100));
    p.play();
    until("the film to go on", || ear.take(BLOCK).len() == BLOCK && p.state().frame > 105);
    p.pause();
    p.scrub(50);
    until("a piece", || ear.ready());
    assert!(ear.take(BLOCK * 10).iter().any(|x| x[0].abs() > 0.001));
}

#[test]
fn a_piece_is_mixed_as_in_play() {
    let room = Room::new();
    let hiss = |seed: u64| {
        let mut x = seed;
        (0..RATE as usize * 8)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                [((x >> 40) as f32 / (1u64 << 23) as f32 - 1.0) * 0.3; 2]
            })
            .collect::<Vec<_>>()
    };
    let (a, b, c) = (room.lay("a", &hiss(1)), room.lay("b", &tones(8)), room.lay("c", &hiss(3)));
    let sequence = room.session.project().active_sequence;
    let set = |target, path: &str, value: f64| Command::SetStripParam { target, path: path.into(), value: Value::Num(value), frame: None, ease: None };
    let effect = |target, kind: &str| Command::AddEffect { target, kind: kind.into(), params: Default::default(), index: None };
    room.session.apply("test", set(Target::Track { id: a }, "volume", -9.0)).unwrap();
    room.session.apply("test", set(Target::Track { id: b }, "pan", 0.5)).unwrap();
    room.session.apply("test", effect(Target::Track { id: b }, "eq")).unwrap();
    room.session.apply("test", effect(Target::Track { id: c }, "compressor")).unwrap();
    room.session.apply("test", effect(Target::Master { id: sequence }, "limiter")).unwrap();
    let player = room.session.player();
    let mut ear = player.ear(RATE);
    let (rise, melt, full) = (192, 240, RATE as usize / 20);
    let mut seen: Vec<Vec<[f32; 2]>> = vec![];
    let patches = [
        TrackPatch::default(),
        TrackPatch { muted: Some(true), ..Default::default() },
        TrackPatch { muted: Some(false), solo: Some(true), ..Default::default() },
    ];
    for patch in patches {
        room.session.apply("test", Command::UpdateTrack { id: c, patch }).unwrap();
        player.seek(20);
        room.scrub(&ear, 90);
        let piece = ear.take(RATE as usize / 5)[rise..rise + full].to_vec();
        let mut off = f32::MAX;
        // On a busy computer the film may run dry and stutter, which is not what is compared here.
        for _ in 0..5 {
            player.seek(90);
            player.play();
            let mut film = vec![];
            until("the film", || {
                film.extend(ear.take(BLOCK));
                std::thread::sleep(Duration::from_millis(8));
                loud(&film).is_some_and(|l| film.len() - l.0 > full + BLOCK)
            });
            player.pause();
            until("silence", || ear.take(BLOCK).iter().all(|x| *x == [0.0; 2]));
            // The film starts with a melt of 5 ms, so its first sample is hard to tell.
            let from = loud(&film).unwrap().0;
            for from in from.saturating_sub(4)..from + 4 {
                let pairs = piece[melt..].iter().zip(&film[from + melt..]);
                off = off.min(pairs.map(|(p, f)| (p[0] - f[0]).abs().max((p[1] - f[1]).abs())).fold(0.0, f32::max));
            }
            if off < 1e-3 {
                break;
            }
        }
        println!("largest difference to the film: {off:.5}");
        assert!(off < 1e-3, "{off}");
        seen.push(piece);
    }
    let apart = |a: &[[f32; 2]], b: &[[f32; 2]]| a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max) > 0.05;
    assert!(apart(&seen[0], &seen[1]) && apart(&seen[1], &seen[2]) && apart(&seen[0], &seen[2]), "mute and solo are heard");
}

/// Median and worst, in milliseconds.
fn sum_up(v: &mut [f64]) -> String {
    v.sort_by(f64::total_cmp);
    format!("{:6.1} {:6.1}", v[v.len() / 2], v[v.len() - 1])
}

/// Measures films named in `SCRUB_FILMS`, separated by colons. Run it with `--ignored --nocapture`. What the drags sound
/// like is written to the folder `SCRUB_OUT` if there is one.
#[test]
#[ignore]
fn how_soon_a_move_is_heard() {
    let films = std::env::var("SCRUB_FILMS").expect("SCRUB_FILMS names project files");
    for film in films.split(':') {
        let room = Room::new();
        room.session.open(film.as_ref()).unwrap();
        let player = room.session.player();
        player.set_view(960, 540);
        let mut ear = player.ear(RATE);
        let end = room.session.project().active().duration();
        println!("\n{film}: {end} frames, median and worst in ms");
        let out = std::env::var("SCRUB_OUT").ok().map(PathBuf::from);
        let title = room.session.project().name.clone();
        let mut n = 12345u64;
        let mut place = || {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (n >> 33) as i64 % end
        };
        let sound = |ear: &mut Ear, to: i64, rest: u64| {
            let t = Instant::now();
            room.scrub(ear, to);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            ear.take(RATE as usize / 5);
            std::thread::sleep(Duration::from_millis(rest));
            ms
        };
        println!("  the very first     {:6.1}", sound(&mut ear, place(), 300));
        let mut ms: Vec<f64> = (0..30).map(|_| sound(&mut ear, place(), 100)).collect();
        println!("  far jumps          {}", sum_up(&mut ms));
        for (name, by) in [("steps forward", 1), ("steps back", -1)] {
            let mut at = end / 2;
            player.seek(at);
            let mut ms: Vec<f64> = (0..40)
                .map(|_| {
                    at += by;
                    sound(&mut ear, at, 100)
                })
                .collect();
            println!("  {name:<18} {}", sum_up(&mut ms));
        }
        for (name, seconds, back) in [("3 s in a second", 3, false), ("10 s in a second", 10, false), ("the whole film", 0, false), ("and back", 0, true)] {
            let long = if seconds == 0 { end - 2 } else { (seconds as f64 * room.session.project().active().settings.rate.fps()) as i64 };
            let from = if back { end - 1 } else if seconds == 0 { 0 } else { end / 3 };
            player.seek(from);
            ear.take(RATE as usize / 5);
            let began = Instant::now();
            let mut v = vec![];
            for i in 1..=120i64 {
                let by = long * i / 120;
                player.scrub(if back { from - by } else { from + by });
                // Half a move goes by in two blocks.
                for half in 1..=2 {
                    v.extend(ear.take(BLOCK * 5 / 6));
                    let next = Duration::from_micros(((i - 1) * 2 + half) as u64 * 8333);
                    std::thread::sleep((began + next).saturating_duration_since(Instant::now()));
                }
            }
            // The film itself has silent places, so a piece counts while it lasts.
            let heard = v.chunks(BLOCK).filter(|p| p.iter().any(|x| *x != [0.0; 2])).count() as f64 / v.chunks(BLOCK).count() as f64;
            println!("  drag, {name:<18} sound for {:.0} % of the time", heard * 100.0);
            if let Some(d) = &out {
                write_wav(&d.join(format!("{title}, {name}.wav")), v.as_flattened(), 2, RATE).unwrap();
            }
        }
    }
}

/// Measures what the sound under a hand costs the picture and the start of play, on the films of `SCRUB_FILMS`. Two copies
/// of a film go to the same places, one with the sound and one without, and take turns in going first.
#[test]
#[ignore]
fn what_a_move_costs_the_picture_and_play() {
    let films = std::env::var("SCRUB_FILMS").expect("SCRUB_FILMS names project files");
    for film in films.split(':') {
        let rooms = [false, true].map(|on| {
            let room = Room::new();
            room.session.open(film.as_ref()).unwrap();
            let player = room.session.player();
            player.set_view(960, 540);
            player.set_scrub_sound(on);
            let ear = player.ear(RATE);
            (room, ear)
        });
        let end = rooms[0].0.session.project().active().duration();
        println!("\n{film}: median and worst in ms, without and with the sound, and the median of the differences");
        let mut n = 98765u64;
        let mut rooms = rooms;
        for what in ["picture", "play"] {
            let mut ms = [vec![], vec![]];
            for i in 0..41 {
                n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let to = (n >> 33) as i64 % (end - 100);
                for on in if i % 2 == 0 { [0, 1] } else { [1, 0] } {
                    let (room, ear) = &mut rooms[on];
                    let player = room.session.player();
                    let t = Instant::now();
                    player.scrub(to);
                    if what == "picture" {
                        until("the picture", || player.picture().is_some_and(|(f, _)| f == to));
                    } else {
                        player.play();
                        until("play", || player.state().frame > to || { ear.take(BLOCK / 5); false });
                    }
                    let took = t.elapsed().as_secs_f64() * 1e3;
                    player.pause();
                    // Whatever still goes on must not weigh on the other.
                    ear.take(BLOCK);
                    std::thread::sleep(Duration::from_millis(400));
                    // The first visit measures the clips.
                    if i > 0 {
                        ms[on].push(took);
                    }
                }
            }
            let mut more: Vec<f64> = ms[1].iter().zip(&ms[0]).map(|(a, b)| a - b).collect();
            more.sort_by(f64::total_cmp);
            println!("  {what:<8} {}   {}   {:+6.1}", sum_up(&mut ms[0]), sum_up(&mut ms[1]), more[more.len() / 2]);
        }
    }
}
