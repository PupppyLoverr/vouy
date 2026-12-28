//! Sound and picture stay together: films with flashes and beeps are exported, and the ffmpeg program says when each is seen and heard.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command as Program, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_core::edit::Placement;
use vv_core::model::{Speed, TrackKind};
use vv_core::{Command, Id, Rate, SequenceSettings};
use vv_engine::{ExportRequest, ExportState, Folders, NewProject, Session};
use vv_media::{AudioCodec, ExportSettings, VideoCodec};

const NTSC_FILM: (i64, i64) = (24000, 1001);
const NTSC: (i64, i64) = (30000, 1001);
const NTSC_FAST: (i64, i64) = (60000, 1001);

fn seconds(frames: i64, rate: (i64, i64)) -> f64 {
    frames as f64 * rate.1 as f64 / rate.0 as f64
}

fn ffmpeg(args: &[&str], out: Option<&Path>) -> Vec<u8> {
    let mut p = Program::new("ffmpeg");
    p.args(["-hide_banner", "-nostdin", "-v", "error", "-y"]).args(args).args(out).stdout(Stdio::piped());
    let done = p.output().expect("this test needs the ffmpeg program");
    assert!(done.status.success(), "ffmpeg {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    done.stdout
}

/// A recording that is dark and silent, with a flash and a beep at the same moment again and again.
struct Take {
    picture: Option<PathBuf>,
    sound: Option<PathBuf>,
    /// Seconds of each flash and beep.
    marks: Vec<f64>,
    length: f64,
    rate: (i64, i64),
}

struct Shape<'a> {
    rate: (i64, i64),
    frames: i64,
    /// The first flash and the frames from one to the next.
    first: i64,
    every: i64,
    /// Seconds the sound starts after the picture, and ends after it.
    late: f64,
    over: f64,
    hz: u32,
    /// Endings of the file: one for both, or one for the picture and one for the sound.
    files: &'a [&'a str],
}

fn codecs(ext: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    match ext {
        "mov" => (vec!["-c:v", "mjpeg", "-q:v", "3", "-pix_fmt", "yuvj420p"], vec!["-c:a", "pcm_s16le"]),
        "webm" => (vec!["-c:v", "libvpx", "-b:v", "200k", "-deadline", "realtime"], vec!["-c:a", "libopus"]),
        "mp3" => (vec![], vec!["-c:a", "libmp3lame"]),
        "wav" => (vec![], vec!["-c:a", "pcm_s16le"]),
        "flac" => (vec![], vec!["-c:a", "flac"]),
        _ => (vec!["-c:v", "libx264", "-preset", "ultrafast", "-bf", "2", "-g", "48", "-crf", "20", "-pix_fmt", "yuv420p"], vec!["-c:a", "aac", "-b:a", "128k"]),
    }
}

fn take(dir: &Path, name: &str, s: Shape) -> Take {
    let length = seconds(s.frames, s.rate);
    let (first, every) = (seconds(s.first, s.rate), seconds(s.every, s.rate));
    // A flash lasts three frames, because a film at another rate or speed may leave one out.
    let picture = format!(
        "color=c=black:s=64x48:r={}/{}:d={length},drawbox=c=white:t=fill:enable='between(mod(n,{}),{},{})',trim=end_frame={}",
        s.rate.0,
        s.rate.1,
        s.every,
        s.first,
        s.first + 2,
        s.frames
    );
    // A sine that begins at each mark, so its first moment is sharp.
    let sound = format!(
        "aevalsrc='st(0,mod(t+{every}-{first},{every}));0.8*sin(2*PI*1000*ld(0))*lt(ld(0),0.04)*gte(t,{first}-0.0001)':s={}:d={},atrim=start={}",
        s.hz,
        length + s.over,
        s.late
    );
    let file = |ext: &str| dir.join(format!("{name}.{ext}"));
    let (mut p, mut a) = (None, None);
    match s.files {
        [both] => {
            let (v, c) = codecs(both);
            // Without -copyts the program would start late sound at zero.
            let args = [vec!["-copyts", "-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i", &sound, "-map", "0:v", "-map", "1:a"], v, c].concat();
            ffmpeg(&args, Some(&file(both)));
            p = Some(file(both));
        }
        [v, c] => {
            ffmpeg(&[vec!["-f", "lavfi", "-i", &picture], codecs(v).0].concat(), Some(&file(v)));
            ffmpeg(&[vec!["-f", "lavfi", "-i", &sound], codecs(c).1].concat(), Some(&file(c)));
            (p, a) = (Some(file(v)), Some(file(c)));
        }
        _ => unreachable!(),
    }
    let marks = (0..).map(|i| s.first + i * s.every).take_while(|f| *f < s.frames).map(|f| seconds(f, s.rate)).filter(|t| (s.late..length + s.over).contains(t)).collect();
    Take { picture: p, sound: a, marks, length, rate: s.rate }
}

struct Room {
    dir: PathBuf,
    session: Arc<Session>,
}

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-in-step-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let session = Session::new(Folders::inside(&dir.join("home")));
        session.set_auto_analyse(false);
        Room { dir, session }
    }

    fn import(&self, path: &Path) -> Id {
        let got = self.session.import("test", &[path.to_path_buf()], None);
        assert!(got.failed.is_empty(), "{:?}", got.failed);
        got.added[0]
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Mark {
    /// Where the flash and the beep belong in the film.
    at: f64,
    clip: String,
}

struct Film<'a> {
    room: &'a Room,
    rate: (i64, i64),
    marks: Vec<Mark>,
    media: HashMap<PathBuf, Id>,
}

impl<'a> Film<'a> {
    fn new(room: &'a Room, rate: (i64, i64)) -> Self {
        let settings = SequenceSettings { width: 64, height: 48, rate: Rate::new(rate.0 as u32, rate.1 as u32), ..Default::default() };
        room.session.create(NewProject { name: "In step".into(), settings });
        Film { room, rate, marks: vec![], media: HashMap::new() }
    }

    fn end(&self) -> i64 {
        self.room.session.project().active().duration()
    }

    /// Puts a take, or a part of it, at the end of the film.
    fn add(&mut self, name: &str, t: &Take, part: Option<[f64; 2]>, speed: f64) {
        let session = &self.room.session;
        let start = self.end();
        let [from, to] = part.unwrap_or([0.0, t.length]);
        for file in [&t.picture, &t.sound].into_iter().flatten() {
            let media = *self.media.entry(file.clone()).or_insert_with(|| self.room.import(file));
            let to = to.min(session.project().media(media).unwrap().info.duration);
            let track = |kind| session.project().active().tracks.iter().find(|t| t.kind == kind).unwrap().id;
            let add = Command::AddMediaClip {
                media,
                video_track: Some(track(TrackKind::Video)).filter(|_| Some(file) == t.picture.as_ref()),
                audio_track: Some(track(TrackKind::Audio)),
                start,
                src_in: from,
                src_out: Some(to),
                placement: Placement::Overwrite,
            };
            let id = session.apply("test", add).unwrap().created[0];
            if speed != 1.0 {
                session.apply("test", Command::SetSpeed { id, speed: Speed { rate: speed, ..Default::default() }, ripple: false, keep_length: false, linked: true }).unwrap();
            }
        }
        let (start, end) = (seconds(start, self.rate), seconds(self.end(), self.rate));
        // A flash in the last frame of a clip can only be missed when it falls between two frames of the film.
        let steady = t.rate == self.rate && speed == 1.0;
        let room = seconds(1, self.rate) + if steady { -0.001 } else { 0.004 };
        let inside = t.marks.iter().filter(|m| **m >= from - 1e-6).map(|m| start + (m - from) / speed).filter(|at| at + room < end);
        self.marks.extend(inside.map(|at| Mark { at, clip: name.into() }));
    }

    /// Exports the film and says how far each flash is from its beep, in seconds. Positive: the flash is late.
    fn distances(&self, ext: &str) -> Vec<f64> {
        let (video, audio) = match ext {
            "mov" => (VideoCodec::ProRes, AudioCodec::Pcm16),
            "webm" => (VideoCodec::Vp9, AudioCodec::Opus),
            _ => (VideoCodec::H264, AudioCodec::Aac),
        };
        let settings = ExportSettings { video: Some(video), audio: Some(audio), speed: "ultrafast".into(), ..Default::default() };
        let path = self.room.dir.join(format!("the whole film.{ext}"));
        let session = &self.room.session;
        let request =
            ExportRequest { sequence: session.project().active_sequence, path: path.clone(), settings, range: None, burn_captions: true, caption_files: vec![], loudness: None, overwrite: true };
        let began = std::time::Instant::now();
        let id = session.export(request).unwrap();
        let job = session.wait_export(id, &|_| true).unwrap();
        assert_eq!(job.state, ExportState::Done, "{:?}", job.error);
        let took = began.elapsed().as_secs_f64();
        let (seen, heard) = (flashes(&path), beeps(&path));
        let near = |all: &[f64], at: f64| all.iter().copied().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs())).filter(|t| (t - at).abs() < 0.2);
        let frame = seconds(1, self.rate);
        let mut out = vec![];
        let mut clips: Vec<(String, [f64; 6])> = vec![];
        for m in &self.marks {
            let flash = near(&seen, m.at).unwrap_or_else(|| panic!("no flash at {:.3} s, {}", m.at, m.clip));
            let beep = near(&heard, m.at).unwrap_or_else(|| panic!("no beep at {:.3} s, {}", m.at, m.clip));
            let v = [flash - beep, flash - m.at, beep - m.at].map(|x| x * 1000.0);
            if clips.last().is_none_or(|c| c.0 != m.clip) {
                clips.push((m.clip.clone(), [v[0], v[0], v[1], v[1], v[2], v[2]]));
            }
            let c = &mut clips.last_mut().unwrap().1;
            for i in 0..3 {
                c[i * 2] = c[i * 2].min(v[i]);
                c[i * 2 + 1] = c[i * 2 + 1].max(v[i]);
            }
            out.push(flash - beep);
        }
        let ms = |x: f64| x * 1000.0;
        let worst = out.iter().fold(0f64, |m, x| m.max(x.abs()));
        println!(
            "{:.3} fps {ext}: {:.1} s of film, {} marks, first {:.1} ms, middle {:.1} ms, last {:.1} ms, most {:.1} ms of {:.1}, export took {took:.1} s",
            self.rate.0 as f64 / self.rate.1 as f64,
            seconds(self.end(), self.rate),
            out.len(),
            ms(out[0]),
            ms(out[out.len() / 2]),
            ms(out[out.len() - 1]),
            ms(worst),
            ms(frame)
        );
        for (name, v) in clips.iter().filter(|_| std::env::var_os("VV_EACH").is_some()) {
            println!("    {name:32} flash to beep {:6.1} {:6.1}   flash {:6.1} {:6.1}   beep {:6.1} {:6.1}", v[0], v[1], v[2], v[3], v[4], v[5]);
        }
        assert!(self.marks.last().unwrap().at > seconds(self.end(), self.rate) - 1.0, "nothing to see in the last second");
        for (name, v) in &clips {
            assert!(v[0] > -ms(frame) && v[1] < ms(frame), "{ext} {name}: flash and beep are {:.1} to {:.1} ms apart, a frame lasts {:.1}", v[0], v[1], ms(frame));
            // Together, and also where they belong. A flash between two frames of the film is seen in the second one.
            assert!(v[2] > -2.0 && v[3] < ms(frame) + 1.0, "{ext} {name}: flashes are {:.1} to {:.1} ms late", v[2], v[3]);
            assert!(v[4] > -6.0 && v[5] < 6.0, "{ext} {name}: beeps are {:.1} to {:.1} ms late", v[4], v[5]);
        }
        out
    }
}

/// When the picture turns from dark to light.
fn flashes(film: &Path) -> Vec<f64> {
    let print = "signalstats,metadata=mode=print:key=lavfi.signalstats.YAVG:file=-";
    let text = ffmpeg(&["-copyts", "-i", film.to_str().unwrap(), "-map", "0:v:0", "-vf", print, "-f", "null", "-"], None);
    let (mut out, mut at, mut light) = (vec![], 0.0, false);
    for line in String::from_utf8_lossy(&text).lines() {
        if let Some((_, t)) = line.split_once("pts_time:") {
            at = t.trim().parse().unwrap();
        } else if let Some((_, y)) = line.split_once("YAVG=") {
            let now = y.trim().parse::<f64>().unwrap() > 110.0;
            if now && !light {
                out.push(at);
            }
            light = now;
        }
    }
    out
}

/// When a sound begins after a pause.
fn beeps(film: &Path) -> Vec<f64> {
    let args = ["-copyts", "-i", film.to_str().unwrap(), "-map", "0:a:0", "-af", "aresample=48000:async=1:first_pts=0", "-ac", "1", "-f", "s16le", "-"];
    let data = ffmpeg(&args, None);
    let (mut out, mut last) = (vec![], -48000i64);
    for (i, s) in data.chunks_exact(2).enumerate() {
        if i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 5000 {
            // The last beep of a clip and the first of the next can lie 30 ms apart.
            if i as i64 - last > 960 {
                out.push(i as f64 / 48000.0);
            }
            last = i as i64;
        }
    }
    out
}

/// Takes of many kinds, one after the other: other rates, speeds, sound that starts late or ends early or late, sound files of their own.
fn everything(room: &Room, rate: (i64, i64)) -> Film<'_> {
    let base = |rate: (i64, i64), files: &'static [&'static str]| {
        let every = (rate.0 as f64 / rate.1 as f64 * 0.4).round() as i64;
        Shape { rate, frames: every * 4 + 3, first: 2, every, late: 0.0, over: 0.0, hz: 48000, files }
    };
    let mut f = Film::new(room, rate);
    let made = |name: &str, s: Shape| take(&room.dir, name, s);
    let own = made("own", base(rate, &["mp4"]));
    let film = made("film", base(NTSC_FILM, &["mp4"]));
    let pal = made("pal", base((25, 1), &["mov"]));
    let ntsc = made("ntsc", base(NTSC, &["mp4"]));
    let fast = made("fast", Shape { late: 0.1, ..base(NTSC_FAST, &["webm"]) });
    let late = made("late", Shape { late: 0.3, ..base((30, 1), &["mp4"]) });
    let short = made("short", Shape { over: -0.25, ..base((25, 1), &["mp4"]) });
    let long = made("long", Shape { over: 0.09, ..base(rate, &["mp4"]) });
    let longer = made("longer", Shape { over: 0.5, ..base((50, 1), &["mov"]) });
    let cd = made("cd", Shape { hz: 44100, ..base(NTSC, &["mp4", "wav"]) });
    let dat = made("dat", Shape { hz: 48000, ..base(rate, &["mp4", "flac"]) });
    let mp3 = made("mp3", Shape { hz: 44100, ..base((25, 1), &["mov", "mp3"]) });
    f.add("own rate", &own, None, 1.0);
    f.add("23.976", &film, None, 1.0);
    f.add("25", &pal, None, 1.0);
    f.add("29.97", &ntsc, None, 1.0);
    f.add("59.94, sound 0.1 s late", &fast, None, 1.0);
    f.add("sound 0.3 s late", &late, None, 1.0);
    f.add("sound 0.25 s short", &short, None, 1.0);
    f.add("sound 0.09 s long", &long, None, 1.0);
    f.add("sound 0.5 s long", &longer, None, 1.0);
    f.add("44.1 kHz file", &cd, None, 1.0);
    f.add("48 kHz file", &dat, None, 1.0);
    f.add("44.1 kHz MP3", &mp3, None, 1.0);
    for speed in [1.1, 1.15, 0.5] {
        f.add(&format!("own rate at {speed}"), &own, None, speed);
        f.add(&format!("23.976 at {speed}"), &film, None, speed);
        f.add(&format!("late sound at {speed}"), &late, None, speed);
        f.add(&format!("44.1 kHz file at {speed}"), &cd, None, speed);
    }
    // Flashes in the very last frame of a file, again and again.
    let every = (rate.0 as f64 / rate.1 as f64 * 0.5).round() as i64;
    let last = made("last", Shape { frames: every * 2, first: every - 1, every, ..base(rate, &["mp4"]) });
    for _ in 0..4 {
        f.add("the last frame of a file", &last, Some([last.length / 2.0, last.length]), 1.0);
    }
    f
}

fn every_kind(rate: (i64, i64), endings: &[&str]) {
    let room = Room::new();
    let film = everything(&room, rate);
    for ext in endings {
        film.distances(ext);
    }
}

// WebM counts in milliseconds, so it is tried where a frame is not a whole number of them.
#[test]
fn in_step_at_23_976() {
    every_kind(NTSC_FILM, &["mp4", "mov", "webm"]);
}

#[test]
fn in_step_at_25() {
    every_kind((25, 1), &["mp4", "mov"]);
}

#[test]
fn in_step_at_29_97() {
    every_kind(NTSC, &["mp4", "mov", "webm"]);
}

#[test]
fn in_step_at_30() {
    every_kind((30, 1), &["mp4", "mov"]);
}

#[test]
fn in_step_at_50() {
    every_kind((50, 1), &["mp4", "mov"]);
}

#[test]
fn in_step_at_60() {
    every_kind((60, 1), &["mp4", "mov", "webm"]);
}

/// Ten minutes: eight of one take at 1.15 with sound at 44.1 kHz, then forty cuts that each end on the last frame of a file.
/// `cargo test --release -p vv-engine --test in_step -- --ignored --nocapture`
#[test]
#[ignore = "takes some minutes"]
fn ten_minutes_stay_in_step() {
    let room = Room::new();
    let mut f = Film::new(&room, NTSC);
    let long = take(&room.dir, "long", Shape { rate: NTSC_FILM, frames: 24 * 552, first: 12, every: 48, late: 0.0, over: 0.0, hz: 44100, files: &["mp4"] });
    f.add("one long take at 1.15", &long, None, 1.15);
    let cut = take(&room.dir, "cut", Shape { rate: NTSC, frames: 90, first: 29, every: 30, late: 0.0, over: 0.0, hz: 48000, files: &["mp4"] });
    for _ in 0..41 {
        f.add("a cut on the last frame", &cut, None, 1.0);
    }
    assert!(seconds(f.end(), NTSC) > 600.0);
    for ext in ["mp4", "mov", "webm"] {
        f.distances(ext);
    }
}
