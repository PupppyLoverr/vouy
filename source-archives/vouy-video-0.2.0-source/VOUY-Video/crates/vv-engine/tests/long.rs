//! Long work: parts side by side give the same as one go, a later call finds it again, and it leaves room for the person.

mod common;

use common::{Film, Room, film, square, until};
use std::cell::Cell;
use std::f64::consts::TAU;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vv_engine::{ExportRequest, JobState};

const SMALL: Film = Film { width: 160, height: 90, fps: 25, frames: 500, keys: 1.0, sound: true };

/// A film of two minutes and a half in which the parts of a mix begin inside clips.
fn long_film(room: &Room) -> vv_core::Id {
    let path = room.dir.join("a.mp4");
    film(&path, &SMALL, 0.0, |n| square(160, 90, [20.0 + (n % 100) as f64, 45.0], [0.0, 0.0]));
    room.create(160, 90, 25);
    let media = room.import(&path);
    for i in 0..10 {
        room.place(media, i * 375, 1.0 + i as f64 * 0.3, 16.0 + i as f64 * 0.3);
    }
    media
}

/// Twenty seconds of three notes that swell. AAC would not do: its noise bands are made up anew by every decoder.
fn notes(path: &Path) {
    let mut data = vec![];
    for i in 0..960_000 {
        let t = i as f64 / 48000.0;
        let v = [(196.0, 0.7), (311.0, 1.1), (1480.0, 0.3)].iter().map(|(hz, slow)| (t * hz * TAU).sin() * (0.5 - 0.5 * (t * slow * TAU).cos())).sum::<f64>() * 0.3;
        data.extend([v, v * 0.6].into_iter().flat_map(|v| ((v * 32000.0) as i16).to_le_bytes()));
    }
    let mut f = b"RIFF".to_vec();
    f.extend((36 + data.len() as u32).to_le_bytes());
    f.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    f.extend(48000u32.to_le_bytes());
    f.extend(192_000u32.to_le_bytes());
    f.extend(b"\x04\0\x10\0data");
    f.extend((data.len() as u32).to_le_bytes());
    f.extend(data);
    std::fs::write(path, f).unwrap();
}

#[test]
fn a_long_mix_in_parts_sounds_like_one_go() {
    let room = Room::new();
    room.create(160, 90, 25);
    let path = room.dir.join("notes.wav");
    notes(&path);
    let media = room.import(&path);
    for i in 0..10 {
        room.place(media, i * 375, 1.0 + i as f64 * 0.3, 16.0 + i as f64 * 0.3);
    }
    let s = &room.session;
    let p = s.project();
    let (id, frames) = (p.active().id, p.active().duration());
    assert_eq!(frames, 3750);
    let parts = s.sound_of(&p, id, [0, frames]);
    let whole = s.render_sound(id, 0, frames);
    assert_eq!(parts.len(), whole.len());
    assert!(whole.iter().any(|v| *v > 0.3));
    let worst = parts.iter().zip(&whole).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 2e-4, "{worst}");
    // It comes in order and stops when told.
    let heard = Cell::new(0);
    let ended = s.hear(&p, id, [0, frames], &mut |b| {
        heard.set(heard.get() + b.len());
        heard.get() < 48000 * 2 * 10
    });
    assert!(!ended && heard.get() < whole.len() / 2, "{}", heard.get());
}

#[test]
fn a_later_call_finds_the_work_again_until_the_film_changes() {
    let room = Room::new();
    room.create(160, 90, 25);
    let s = &room.session;
    let (go, began) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let ask = |key: &str| {
        let p = s.project();
        let now = p.clone();
        let (go, began) = (go.clone(), began.clone());
        s.long_job("Count", "count", key, &p, &move |q| q.name == now.name, move |h| {
            began.fetch_add(1, Ordering::Relaxed);
            while !go.load(Ordering::Relaxed) {
                if !h.progress(0.5, "Half way") {
                    return Err("Cancelled".into());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(7.into())
        })
    };
    let first = ask("a");
    assert_eq!(ask("a"), first);
    let other = ask("b");
    assert_ne!(other, first);
    // The wait ends in time and the work goes on.
    let at = Instant::now();
    let j = s.wait_job_until(first, Some(at + Duration::from_millis(150)), &|_| true).unwrap();
    assert!(at.elapsed() < Duration::from_secs(2));
    assert_eq!((j.state, j.progress, j.note.as_str()), (JobState::Running, 0.5, "Half way"));

    // Another film: what was begun for the old one ends, the other question too when it is asked again.
    s.apply("user", vv_core::Command::RenameProject { name: "New".into() }).unwrap();
    let second = ask("a");
    assert_ne!(second, first);
    until("the old work ends", 5, || s.jobs().iter().find(|j| j.id == first).is_some_and(|j| j.state == JobState::Cancelled));
    assert_eq!(s.jobs().iter().find(|j| j.id == other).map(|j| j.state), Some(JobState::Running));

    go.store(true, Ordering::Relaxed);
    let j = s.wait_job(second, &|_| true).unwrap();
    assert_eq!((j.state, j.result.as_i64()), (JobState::Done, Some(7)));
    // It waits for whoever asks, and once it was fetched the next call begins anew.
    assert_eq!(ask("a"), second);
    s.take_long_job(second);
    assert_ne!(ask("a"), second);
    assert!(began.load(Ordering::Relaxed) >= 3);
}

#[test]
fn studying_stops_waiting_in_time_and_goes_on() {
    let room = Room::new();
    let media = long_film(&room);
    let s = &room.session;
    let left = s.study(&[media], Some(Instant::now()), &|_, _| true).unwrap_err().unwrap();
    assert!(!left.state.is_over() && (0.0..=1.0).contains(&left.progress));
    assert_eq!(s.study(&[media, media], None, &|p, _| (0.0..=1.0).contains(&p)), Ok(()));
    assert!(s.project().media(media).unwrap().analysis.is_some());
    assert_eq!(s.jobs().iter().filter(|j| j.media == Some(media) && j.kind == left.kind).count(), 1);
}

#[test]
fn long_work_leaves_room_for_playback_and_for_a_film_being_written() {
    let room = Room::new();
    long_film(&room);
    let s = &room.session;
    let all = std::thread::available_parallelism().map_or(2, |n| n.get());
    assert_eq!(s.hands(), all);
    s.player().play();
    until("playback", 5, || s.hands() == (all / 2).max(1));
    s.player().pause();
    until("rest", 5, || s.hands() == all);

    let p = s.project();
    let request = ExportRequest { sequence: p.active().id, path: room.dir.join("out.mp4"), settings: Default::default(), range: None, burn_captions: false, caption_files: vec![], loudness: None, overwrite: true };
    let job = s.export(request).unwrap();
    until("the export takes part of the computer", 20, || s.hands() == (all / 4).max(1) || s.exports().iter().any(|j| j.id == job && j.state.is_over()));
    until("the export ends", 60, || s.exports().iter().any(|j| j.id == job && j.state.is_over()));
    until("all of it again", 5, || s.hands() == all);
    // The pieces of a long task come back in order, without the ones that gave nothing.
    let got = s.spread(40, &|i| (i % 3 != 0).then_some(i));
    assert_eq!(got, (0..40).filter(|i| i % 3 != 0).collect::<Vec<_>>());
}
