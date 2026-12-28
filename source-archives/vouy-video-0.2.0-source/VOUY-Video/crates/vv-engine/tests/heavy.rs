//! Numbers for docs/benchmarks.md, not run by themselves: `cargo test -p vv-engine --test heavy -- --ignored --nocapture`.
//! They need the ffmpeg program. Each says what it compares, and gives the median of its runs.

mod common;

use common::{Film, Room, film, square, until};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vv_core::Id;
use vv_engine::{ExportRequest, ExportState, Session};
use vv_media::ExportSettings;

fn ffmpeg(args: &[&str], out: &Path) {
    let done = std::process::Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y"]).args(args).arg(out).status();
    assert!(done.expect("this test needs the ffmpeg program").success(), "{args:?}");
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Plays from the start and returns the pictures dropped per hundred.
fn dropped(s: &Session, seconds: f64, fps: f64) -> f64 {
    s.player().seek(0);
    std::thread::sleep(Duration::from_millis(600));
    s.player().play();
    std::thread::sleep(Duration::from_secs_f64(seconds));
    let n = s.player().state().dropped;
    s.player().pause();
    n as f64 / (seconds * fps) * 100.0
}

/// Milliseconds from a jump to a random place until its picture is there.
fn jumps(s: &Session, frames: i64, count: u64) -> Vec<f64> {
    (0..count)
        .map(|i| {
            let to = (i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20) as i64 % frames;
            let t = Instant::now();
            s.player().seek(to);
            until("a picture", 300, || s.player().picture().is_some_and(|p| p.0 == to));
            let took = t.elapsed().as_secs_f64() * 1e3;
            std::thread::sleep(Duration::from_millis(60));
            took
        })
        .collect()
}

/// Ten seconds of 4K at 60 Mbit per second with full pictures eight seconds apart. `HEAVY_FILMS` names other films to measure,
/// with `:` between them.
#[test]
#[ignore]
fn a_heavy_film_with_and_without_its_light_copy() {
    let room = Room::new();
    let s = &room.session;
    let given: Vec<PathBuf> = std::env::var_os("HEAVY_FILMS").iter().flat_map(std::env::split_paths).collect();
    let films = if given.is_empty() {
        let source = "testsrc2=size=3840x2160:rate=30:duration=10,noise=alls=12:allf=t,format=yuv420p";
        let far = "-b:v 60M -maxrate 60M -bufsize 120M -g 240 -keyint_min 240";
        [("h264.mp4", "-c:v libx264 -preset veryfast -sc_threshold 0"), ("h265.mp4", "-c:v libx265 -preset ultrafast -x265-params scenecut=0:log-level=none")]
            .map(|(name, codec)| {
                let path = room.dir.join(name);
                ffmpeg(&[&["-f", "lavfi", "-i", source][..], &format!("{codec} {far}").split(' ').collect::<Vec<_>>()].concat(), &path);
                path
            })
            .into()
    } else {
        given
    };
    for path in films {
        s.set_auto_light(false);
        room.create(3840, 2160, 30);
        let m = room.import(&path);
        let info = s.project().media(m).unwrap().info.clone();
        room.place(m, 0, 0.0, info.duration);
        println!("{}, {} x {}, {:.0} s, {} MB", path.file_name().unwrap().display(), info.width, info.height, info.duration, info.size_bytes >> 20);
        let measure = |name: &str| {
            // The jumps come first, before playing has left pictures in memory.
            let mut t = jumps(s, (info.duration * 30.0) as i64, 15);
            let lost: Vec<f64> = (0..3).map(|_| dropped(s, 6.0, 30.0)).collect();
            t.sort_by(f64::total_cmp);
            println!("  {name}: dropped {:.0} % {lost:.0?}, a random place after {:.0} ms, the slowest after {:.0} ms", median(lost.clone()), t[7], t[14]);
        };
        measure("the original");
        let t = Instant::now();
        s.set_auto_light(true);
        until("the light copy", 400, || s.light_copy(m).is_some());
        println!("  the copy came by itself after {:.1} s and takes {} MB", t.elapsed().as_secs_f64(), std::fs::metadata(s.light_copy(m).unwrap()).unwrap().len() >> 20);
        for f in std::fs::read_dir(room.cache().join("weights")).unwrap().flatten() {
            println!("  measured: {}", std::fs::read_to_string(f.path()).unwrap());
        }
        measure("its light copy");
    }
}

#[test]
#[ignore]
fn an_export_while_thirty_files_wait_to_be_measured() {
    let room = Room::new();
    let s = &room.session;
    let first = room.dir.join("take.mp4");
    film(&first, &Film { width: 1280, height: 720, fps: 25, frames: 300, keys: 2.0, sound: true }, 0.0, |n| square(1280, 720, [n as f64 * 4.0, 300.0], [n as f64, 0.0]));
    let files: Vec<_> = (0..30).map(|i| room.dir.join(format!("take-{i}.mp4"))).collect();
    files.iter().for_each(|f| _ = std::fs::copy(&first, f).unwrap());
    let fresh = || {
        room.create(1280, 720, 25);
        let m = room.import(&first);
        room.place(m, 0, 0.0, 12.0);
    };
    let export = |name: &str| {
        let settings = ExportSettings { speed: "veryfast".into(), ..Default::default() };
        let r = ExportRequest { sequence: s.project().active_sequence, path: room.dir.join(name), settings, range: None, burn_captions: true, caption_files: vec![], loudness: None, overwrite: true };
        let t = Instant::now();
        let id = s.export(r).unwrap();
        assert_eq!(s.wait_export(id, &|_| true).unwrap().state, ExportState::Done);
        t.elapsed().as_secs_f64()
    };
    let (mut alone, mut before, mut after) = (vec![], vec![], vec![]);
    for run in 0..3 {
        fresh();
        alone.push(export("alone.mp4"));
        // As it was: two at a time, whatever else goes on.
        let media: Vec<Id> = s.import("user", &files, None).added;
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    while let Some(m) = media.get(next.fetch_add(1, Ordering::Relaxed)) {
                        s.wait_job(s.analyse(*m), &|_| true);
                    }
                });
            }
            std::thread::sleep(Duration::from_millis(300));
            before.push(export("before.mp4"));
            next.store(media.len(), Ordering::Relaxed);
        });
        // As it is: they start by themselves and wait.
        fresh();
        s.set_auto_analyse(true);
        assert_eq!(s.import("user", &files, None).added.len(), 30);
        s.set_auto_analyse(false);
        std::thread::sleep(Duration::from_millis(300));
        after.push(export("after.mp4"));
        let waiting = s.jobs().iter().filter(|j| j.kind == "analyse" && !j.state.is_over()).count();
        until("measuring after the export", 120, || s.jobs().iter().filter(|j| j.kind == "analyse" && !j.state.is_over()).count() < waiting);
        println!("run {run}: alone {:.1} s, before {:.1} s, after {:.1} s, {waiting} files still waited at the end", alone[run], before[run], after[run]);
    }
    println!("an export of 12 s: alone {:.1} s, with 30 files at work {:.1} s, with 30 files waiting {:.1} s", median(alone), median(before), median(after));
}
