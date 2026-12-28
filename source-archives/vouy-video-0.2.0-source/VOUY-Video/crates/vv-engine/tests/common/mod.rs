//! What the tests of media share: a folder of their own, a session in it, and small films made on the spot.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use vv_core::edit::Placement;
use vv_core::{Command, Id, Rate, SequenceSettings};
use vv_engine::frame::Frame;
use vv_engine::{Folders, NewProject, Session};
use vv_media::{AudioCodec, Encoder, ExportSettings};

pub struct Room {
    pub dir: PathBuf,
    pub session: Arc<Session>,
}

impl Room {
    pub fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-media-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let session = Session::new(Folders::inside(&dir.join("home")));
        session.set_auto_analyse(false);
        Room { dir, session }
    }

    pub fn cache(&self) -> PathBuf {
        Folders::inside(&self.dir.join("home")).cache
    }

    pub fn create(&self, width: u32, height: u32, fps: i64) {
        let settings = SequenceSettings { width, height, rate: Rate::new(fps as _, 1), ..Default::default() };
        self.session.create(NewProject { name: "Test".into(), settings });
    }

    pub fn import(&self, path: &Path) -> Id {
        let got = self.session.import("user", &[path.to_path_buf()], None);
        assert!(got.failed.is_empty(), "{:?}", got.failed);
        got.added[0]
    }

    /// Puts a part of a media item on the timeline and returns its picture clip.
    pub fn place(&self, media: Id, start: i64, src_in: f64, src_out: f64) -> Id {
        let c = Command::AddMediaClip { media, video_track: None, audio_track: None, start, src_in, src_out: Some(src_out), placement: Placement::Overwrite };
        self.session.apply("user", c).unwrap().first()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub struct Film {
    pub width: u32,
    pub height: u32,
    pub fps: i64,
    pub frames: i64,
    /// Seconds between full pictures.
    pub keys: f64,
    pub sound: bool,
}

/// Writes a film picture by picture. The sound is a noise that is the same in every film, from `late` seconds on.
pub fn film(path: &Path, f: &Film, late: f64, draw: impl Fn(i64) -> Frame) {
    film_heard(path, f, |i| i + (late * 48000.0) as i64, draw)
}

/// The same with a clock of its own: `heard` gives the moment of the event, in samples, for each sample of the file.
pub fn film_heard(path: &Path, f: &Film, heard: impl Fn(i64) -> i64, draw: impl Fn(i64) -> Frame) {
    let settings = ExportSettings { quality: 16, speed: "ultrafast".into(), keyframe_interval: f.keys, audio: f.sound.then_some(AudioCodec::Aac), ..Default::default() };
    let rate = Rate::new(f.fps as _, 1);
    let mut e = Encoder::create(path, &settings, f.width, f.height, rate, 48000).unwrap();
    for n in 0..f.frames {
        e.video(&draw(n)).unwrap();
        if f.sound {
            let (a, b) = (rate.sample(n, 48000), rate.sample(n + 1, 48000));
            e.audio(&(a..b).flat_map(|i| [noise(heard(i)); 2]).collect::<Vec<f32>>()).unwrap();
        }
    }
    e.finish().unwrap();
}

/// Bursts at uneven times, so that two recordings of it fit together in one way only.
fn noise(i: i64) -> f32 {
    // Mixed twice: numbers that are only multiplied come back after a while.
    let hash = |x: i64| {
        let x = ((x as u64) ^ 0x5bd1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        ((x ^ (x >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 40) as f32 / (1u64 << 24) as f32
    };
    let loud = hash(i.div_euclid(3000) + 77);
    (hash(i / 6) - 0.5) * if loud > 0.6 { 0.7 } else { 0.02 }
}

/// A bright square on a dark, spotted ground. Both can move.
pub fn square(width: usize, height: usize, at: [f64; 2], shake: [f64; 2]) -> Frame {
    Frame::from_fn(width, height, |x, y| {
        let (x, y) = (x as f64, y as f64);
        if (x - at[0]).abs() < 14.0 && (y - at[1]).abs() < 14.0 {
            let v = if ((x - at[0]) * (y - at[1])) > 0.0 { 0.9 } else { 0.5 };
            return [v, v, v, 1.0];
        }
        let (gx, gy) = (((x + shake[0]) / 9.0).floor() as i64, ((y + shake[1]) / 9.0).floor() as i64);
        let v = (((gx * 7349 + gy * 9151) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as f32 / 1000.0;
        [v, v, v, 1.0]
    })
}

pub fn until(what: &str, seconds: u64, f: impl Fn() -> bool) {
    let began = Instant::now();
    while !f() {
        assert!(began.elapsed() < Duration::from_secs(seconds), "{what} took too long");
        std::thread::sleep(Duration::from_millis(5));
    }
}
