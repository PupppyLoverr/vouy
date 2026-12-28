//! The small pictures along a clip show the right moment. The films in here say in black and white blocks which picture each
//! one is, and the number is read back from every small picture.

mod common;

use common::{Film, Room, film, until};
use std::path::{Path, PathBuf};
use std::time::Instant;
use vv_core::Id;
use vv_core::{Command, Speed};
use vv_engine::frame::Frame;
use vv_engine::media::{Moment, moment};

const BITS: usize = 14;

/// Two rows of seven blocks, white for one and black for nothing.
fn numbered(width: usize, height: usize, n: i64) -> Frame {
    Frame::from_fn(width, height, |x, y| {
        let bit = (y * 2 / height) * (BITS / 2) + x * (BITS / 2) / width;
        let v = if n >> bit & 1 == 1 { 0.95 } else { 0.02 };
        [v, v, v, 1.0]
    })
}

/// The number that a picture shows.
fn number(f: &Frame) -> i64 {
    let (w, h) = f.size();
    (0..BITS)
        .map(|bit| {
            let (col, row) = (bit % (BITS / 2), bit / (BITS / 2));
            let p = f.at((2 * col + 1) * w / BITS, (2 * row + 1) * h / 4);
            i64::from(p[1] > 0.35) << bit
        })
        .sum()
}

fn counting(room: &Room, name: &str, fps: i64, frames: i64, keys: f64) -> PathBuf {
    let path = room.dir.join(name);
    film(&path, &Film { width: 224, height: 128, fps, frames, keys, sound: false }, 0.0, |n| numbered(224, 128, n));
    path
}

/// Waits for a small picture and reads its number.
fn shown(room: &Room, m: &Moment) -> i64 {
    until("a small picture", 30, || room.session.thumbnail_at(m, 48).is_some());
    number(&room.session.thumbnail_at(m, 48).unwrap())
}

/// Checks every small picture along a clip when each covers `wide` frames of it. Returns how many different ones there are.
fn along(room: &Room, clip: Id, wide: f64, most: usize) -> usize {
    let p = room.session.project();
    let (s, _, c) = p.find_clip(clip).unwrap();
    let rate = s.settings.rate;
    let map = c.time_map(rate);
    let fps = p.media(media_of(c)).unwrap().info.rate.fps();
    let film = |f: f64| (map.at(f) * fps + 1e-3).floor() as i64;
    let long = c.duration as f64;
    let used = [film(0.0), film(long - 1.0)];
    let list: Vec<(f64, f64)> = (0..).map(|i| (i as f64 * wide, ((i + 1) as f64 * wide).min(long))).take_while(|t| t.0 < long).collect();
    let picked: Vec<(f64, f64)> = list.iter().copied().step_by(list.len().div_ceil(most)).chain(list.last().copied()).collect();
    // The window asks for all of them at once.
    let moments: Vec<Moment> = picked.iter().map(|t| moment(&p, rate, c, t.0, t.1).unwrap()).collect();
    moments.iter().for_each(|m| _ = room.session.thumbnail_at(m, 48));
    for (t, m) in picked.iter().zip(&moments) {
        let n = shown(room, m);
        // From the frame under the left edge to the last one that is still under the picture, seen in the first half of it.
        let (a, b) = (film(t.0.floor()), film((t.1 - 1e-6).max(t.0).floor()));
        assert!((a.min(b)..=a.max(b)).contains(&n), "{wide} frames wide at {t:?}: picture {n} is not in {a}..{b} ({m:?})");
        assert!((n - a).abs() as f64 <= ((b - a).abs() + 1) as f64 / 2.0, "{wide} frames wide at {t:?}: picture {n} is not in the first half of {a}..{b}");
        assert!((used[0].min(used[1])..=used[0].max(used[1])).contains(&n), "picture {n} is outside the used part {used:?}");
    }
    moments.iter().collect::<std::collections::HashSet<_>>().len()
}

fn media_of(c: &vv_core::Clip) -> Id {
    let vv_core::Content::Media { media } = c.content else { panic!("no file") };
    media
}

/// Frames of the clip under one small picture, from far in to far out.
const ZOOMS: [f64; 5] = [0.4, 3.0, 11.0, 47.0, 260.0];

#[test]
fn every_small_picture_shows_the_moment_it_stands_for() {
    let room = Room::new();
    let path = counting(&room, "count.mp4", 25, 1500, 4.0);
    room.create(224, 128, 25);
    let m = room.import(&path);
    // Three of the sixty seconds are cut away before the clip and seven after it.
    let clip = room.place(m, 40, 3.0, 53.0);
    for speed in [Speed::default(), Speed { rate: 2.0, ..Default::default() }, Speed { rate: 0.5, ..Default::default() }, Speed { reverse: true, ..Default::default() }, Speed { rate: 1.5, reverse: true, ..Default::default() }] {
        room.session.apply("user", Command::SetSpeed { id: clip, speed, ripple: false, keep_length: false, linked: true }).unwrap();
        for wide in ZOOMS {
            along(&room, clip, wide, 24);
        }
    }
}

#[test]
fn a_film_at_another_rate_than_the_sequence_and_one_with_far_full_pictures() {
    let room = Room::new();
    let path = counting(&room, "fast.mp4", 50, 1200, 10.0);
    room.create(224, 128, 24);
    let m = room.import(&path);
    let clip = room.place(m, 0, 1.0, 22.0);
    for wide in ZOOMS {
        along(&room, clip, wide, 16);
    }
    // The picture of the file itself, for the browser: at most a quarter of a second later.
    for at in [0.0, 5.1, 11.98, 23.99, 40.0] {
        until("a picture of the file", 30, || room.session.thumbnail(m, at, 48).is_some());
        let n = number(&room.session.thumbnail(m, at, 48).unwrap());
        let want = ((at * 50.0) as i64).min(1199);
        assert!((n - want).abs() <= 12, "{at} s shows {n}, not about {want}");
    }
}

/// The preview reads the light copy, and every picture of it stands at the time of its original.
#[test]
fn a_light_copy_shows_the_same_pictures() {
    let room = Room::new();
    let path = counting(&room, "far.mp4", 25, 500, 20.0);
    room.create(224, 128, 25);
    let m = room.import(&path);
    let clip = room.place(m, 0, 2.0, 18.0);
    let s = &room.session;
    assert!(s.wait_job(s.make_proxy(m), &|_| true).unwrap().error.is_none());
    assert!(s.light_copy(m).is_some());
    let sequence = s.project().active_sequence;
    for draft in [true, false] {
        for frame in [0, 1, 12, 13, 199, 398, 399] {
            let f = s.render_frame(sequence, frame, vv_render::Options { draft, sdr_preview: true, ..Default::default() });
            assert_eq!(number(&f), frame + 50, "frame {frame}, draft {draft}");
        }
    }
    for wide in ZOOMS {
        along(&room, clip, wide, 16);
    }
}

/// Files with full pictures and nothing else, as cameras and other editors write them, and with none but the first.
#[test]
fn small_pictures_are_right_in_other_kinds_of_files() {
    let room = Room::new();
    let film = counting(&room, "one.mp4", 25, 700, 1000.0);
    room.create(224, 128, 25);
    for (name, args) in [("one.mp4", ""), ("all.mov", "-c:v mjpeg -q:v 3"), ("own.mkv", "-c:v copy"), ("vp8.webm", "-c:v libvpx -b:v 300k -deadline realtime -g 50"), ("broadcast.ts", "-c:v libx264 -preset ultrafast -bf 2 -g 60")] {
        let path = room.dir.join(name);
        if !args.is_empty() && !convert(&film, &path, args) {
            return eprintln!("the ffmpeg program is missing, so {name} was not tried");
        }
        let m = room.import(&path);
        let end = room.session.project().active().duration();
        let clip = room.place(m, end, 2.0, 26.0);
        for wide in [3.0, 60.0, 260.0] {
            along(&room, clip, wide, 6);
        }
    }
}

fn convert(from: &Path, to: &Path, args: &str) -> bool {
    let mut p = std::process::Command::new("ffmpeg");
    p.args(["-nostdin", "-v", "error", "-y", "-i"]).arg(from).args(args.split(' ')).arg(to);
    p.status().is_ok_and(|s| s.success())
}

/// `cargo test --release -- --ignored --nocapture long_files`: how long a screen of small pictures takes in a film of hours.
#[test]
#[ignore]
fn long_files_stay_quick_and_small_on_disk() {
    let room = Room::new();
    let short = counting(&room, "part.mp4", 25, 15000, 10.0);
    let list = room.dir.join("list.txt");
    std::fs::write(&list, "file 'part.mp4'\n".repeat(18)).unwrap();
    let path = room.dir.join("hours.mp4");
    let made = std::process::Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-f", "concat", "-i"]).arg(&list).args(["-c", "copy"]).arg(&path).status();
    assert!(made.unwrap().success() && short.is_file());
    room.create(224, 128, 25);
    let m = room.import(&path);
    let long = room.session.project().media(m).unwrap().info.duration;
    let clip = room.place(m, 0, 0.0, long);
    let folder = room.cache().join("stills");
    let size = || walk(&folder).iter().fold((0, 0), |(n, b), f| (n + 1, b + std::fs::metadata(f).unwrap().len()));
    println!("a film of {:.1} hours, {} MB", long / 3600.0, std::fs::metadata(&path).unwrap().len() >> 20);
    for across in [1.0, 6.0, 60.0, 1000.0, 20000.0] {
        // Thirty small pictures fill the window, in the middle of the film.
        let p = room.session.project();
        let (s, _, c) = p.find_clip(clip).unwrap();
        let wide = c.duration as f64 / across / 30.0;
        let from = c.duration as f64 * 0.5 - if across > 1.0 { 0.0 } else { c.duration as f64 * 0.5 };
        let before = size();
        let began = Instant::now();
        let moments: Vec<Moment> = (0..30).map(|i| moment(&p, s.settings.rate, c, from + i as f64 * wide, from + (i + 1) as f64 * wide).unwrap()).collect();
        moments.iter().for_each(|m| _ = room.session.thumbnail_at(m, 48));
        until("the first small picture", 60, || moments.iter().any(|m| room.session.thumbnail_at(m, 48).is_some()));
        let first = began.elapsed();
        until("a screen of small pictures", 60, || moments.iter().all(|m| room.session.thumbnail_at(m, 48).is_some()));
        let after = size();
        println!("zoom {across}: {:.2} s of film each, first after {first:.0?}, all 30 after {:.0?}, {} new files, {} KB", wide / 25.0, began.elapsed(), after.0 - before.0, (after.1 - before.1) >> 10);
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
}
