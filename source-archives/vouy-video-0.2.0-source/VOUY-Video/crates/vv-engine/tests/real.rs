//! The session with real files: what is exported can be imported, cut, played, lost, found and recovered.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vv_core::edit::{NewClip, Placement};
use vv_core::model::TrackKind;
use vv_core::{Command, Content, Id, ParamMap, Rate, SequenceSettings, Value};
use vv_engine::{Event, ExportRequest, ExportState, Folders, NewProject, Session};
use vv_media::{AudioCodec, ExportSettings, VideoCodec};

struct Room {
    dir: PathBuf,
    session: Arc<Session>,
}

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-engine-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let session = Session::new(Folders::inside(&dir.join("home")));
        session.set_auto_analyse(false);
        Room { dir, session }
    }

    fn create(&self, name: &str, fps: i32) {
        let settings = SequenceSettings { width: 320, height: 180, rate: Rate::new(fps as _, 1), ..Default::default() };
        self.session.create(NewProject { name: name.into(), settings });
    }

    fn tracks(&self) -> (Id, Id) {
        let p = self.session.project();
        let s = p.active();
        (s.tracks.iter().find(|t| t.kind == TrackKind::Video).unwrap().id, s.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().id)
    }

    /// A film whose grey level says which frame it is: 25 frames, then lighter ones.
    fn counting(&self, frames: i64, fps: i32) -> PathBuf {
        let path = self.dir.join(format!("count-{frames}-{fps}.mp4"));
        self.create("Count", fps);
        let (video, _) = self.tracks();
        let clips = (0..frames)
            .map(|i| {
                let v = (grey(i) * 255.0).round() as u8;
                let params: ParamMap = [("color".to_string(), Value::Text(format!("#{v:02x}{v:02x}{v:02x}")).into())].into_iter().collect();
                let clip = NewClip { duration: Some(1), params, ..NewClip::new(Content::Generator { kind: "solid".into() }, i) };
                Command::AddClip { track: video, clip: Box::new(clip), placement: Placement::Overwrite }
            })
            .collect();
        self.session.apply_all("test", "Count", clips).unwrap();
        self.export(&path, ExportSettings { quality: 8, speed: "veryfast".into(), ..Default::default() });
        path
    }

    fn request(&self, path: &Path, settings: ExportSettings) -> ExportRequest {
        ExportRequest { sequence: self.session.project().active_sequence, path: path.into(), settings, range: None, burn_captions: true, caption_files: vec![], loudness: None, overwrite: true }
    }

    fn export(&self, path: &Path, settings: ExportSettings) {
        let id = self.session.export(self.request(path, settings)).unwrap();
        let job = self.session.wait_export(id, &|_| true).unwrap();
        assert_eq!(job.state, ExportState::Done, "{:?}", job.error);
    }

    fn import(&self, path: &Path) -> Id {
        let got = self.session.import("test", &[path.to_path_buf()], None);
        assert!(got.failed.is_empty(), "{:?}", got.failed);
        got.added[0]
    }

    /// Reads back which frame of the counting film is shown.
    fn seen(&self, frame: i64) -> i64 {
        let s = self.session.project().active_sequence;
        let f = self.session.render_frame(s, frame, Default::default());
        let p = f.at(f.width() / 2, f.height() / 2);
        ((p[1] - 0.1) / 0.03).round() as i64
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn grey(i: i64) -> f32 {
    0.1 + 0.03 * i as f32
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let began = Instant::now();
    while !f() {
        assert!(began.elapsed() < Duration::from_secs(20), "{what} took too long");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn every_exported_frame_comes_back_in_its_place() {
    let room = Room::new();
    let film = room.counting(28, 25);
    room.create("Read", 25);
    let media = room.import(&film);
    let item = room.session.project().media(media).unwrap().clone();
    assert_eq!((item.info.width, item.info.height), (320, 180));
    assert!((item.info.duration - 28.0 / 25.0).abs() < 0.001, "{}", item.info.duration);
    let (video, _) = room.tracks();
    let add = |start, src_in, src_out| Command::AddMediaClip {
        media,
        video_track: Some(video),
        audio_track: None,
        start,
        src_in,
        src_out: Some(src_out),
        placement: Placement::Overwrite,
    };
    // The second half first, then the first half.
    room.session.apply_all("test", "Swap", vec![add(0, 14.0 / 25.0, 28.0 / 25.0), add(14, 0.0, 14.0 / 25.0)]).unwrap();
    let order: Vec<i64> = (0..28).map(|f| room.seen(f)).collect();
    assert_eq!(order, (14..28).chain(0..14).collect::<Vec<_>>());
    // Jumping around finds the same frames as reading in order.
    for f in [27, 3, 15, 0, 26, 13, 14] {
        assert_eq!(room.seen(f), (f + 14) % 28, "frame {f}");
    }
}

#[test]
fn a_film_of_another_rate_keeps_its_speed() {
    let room = Room::new();
    let film = room.counting(20, 10);
    room.create("Fast", 30);
    let media = room.import(&film);
    let (video, _) = room.tracks();
    let add = Command::AddMediaClip { media, video_track: Some(video), audio_track: None, start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite };
    room.session.apply("test", add).unwrap();
    assert_eq!(room.session.project().active().duration(), 60);
    assert_eq!((0..60).step_by(3).map(|f| room.seen(f)).collect::<Vec<_>>(), (0..20).collect::<Vec<_>>());
}

/// Phones and screen recorders give pictures different lengths. The frame rate of such a file is only an average.
#[test]
fn pictures_of_uneven_length_are_shown_when_they_begin() {
    let room = Room::new();
    let film = room.counting(28, 25);
    let uneven = room.dir.join("uneven.mp4");
    let shown = |n: i64| matches!(n, 0 | 3 | 4 | 9..=13 | 20..);
    let pick = "select=eq(n\\,0)+between(n\\,3\\,4)+between(n\\,9\\,13)+gte(n\\,20)";
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&film)
        .args(["-vf", pick, "-fps_mode", "passthrough", "-an", "-crf", "8"])
        .arg(&uneven)
        .status();
    assert!(made.expect("this test needs the ffmpeg program").success());
    room.create("Uneven", 25);
    let media = room.import(&uneven);
    let (video, _) = room.tracks();
    let add = Command::AddMediaClip { media, video_track: Some(video), audio_track: None, start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite };
    room.session.apply("test", add).unwrap();
    let want: Vec<i64> = (0..28).map(|f| (0..=f).rev().find(|n| shown(*n)).unwrap()).collect();
    assert_eq!((0..28).map(|f| room.seen(f)).collect::<Vec<_>>(), want);
}

#[test]
fn playback_runs_at_the_right_speed_and_stops_at_the_end() {
    let room = Room::new();
    let film = room.counting(28, 25);
    room.create("Play", 25);
    let media = room.import(&film);
    let (video, _) = room.tracks();
    let add = Command::AddMediaClip { media, video_track: Some(video), audio_track: None, start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite };
    room.session.apply("test", add).unwrap();
    let pictures = Arc::new(AtomicUsize::new(0));
    let count = pictures.clone();
    let _s = room.session.subscribe(move |e| {
        if matches!(e, Event::Picture { .. }) {
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    let player = room.session.player();
    player.set_view(320, 180);
    until("the first picture", || player.picture().is_some());
    let began = Instant::now();
    player.play();
    until("playing", || player.state().playing);
    until("the end", || !player.state().playing);
    let took = began.elapsed().as_secs_f64();
    assert!((1.0..2.5).contains(&took), "28 frames at 25 per second took {took:.2} s");
    assert!(pictures.load(Ordering::Relaxed) >= 10, "{} pictures", pictures.load(Ordering::Relaxed));
    player.seek(7);
    until("the picture of frame 7", || player.picture().is_some_and(|(f, _)| f == 7));
    let (_, f) = player.picture().unwrap();
    let p = f.at(f.width() / 2, f.height() / 2);
    assert!((p[1] - grey(7)).abs() < 0.015, "{} is not {}", p[1], grey(7));
}

#[test]
fn work_is_found_again_after_a_crash() {
    let room = Room::new();
    room.create("Lost", 25);
    let (video, _) = room.tracks();
    let clip = NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
    room.session.apply("test", Command::AddClip { track: video, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
    let home = Folders::inside(&room.dir.join("home"));
    until("the automatic copy", || std::fs::read_dir(home.data.join("autosave")).is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "autosave"))));
    // A copy of the folder stands for the machine after the crash: the first session never closed.
    let after = room.dir.join("after");
    copy(&room.dir.join("home"), &after);
    let next = Session::new(Folders::inside(&after));
    let found = next.leftovers();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].project_name, "Lost");
    next.recover(&found[0].file).unwrap();
    assert_eq!(next.project().active().duration(), 50);
    assert!(next.is_dirty(), "recovered work still has to be saved");
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.path().is_dir() { copy(&e.path(), &t) } else { drop(std::fs::copy(e.path(), t)) }
    }
}

#[test]
fn moved_files_are_offline_until_they_are_found() {
    let room = Room::new();
    let film = room.counting(5, 25);
    room.create("Move", 25);
    let media = room.import(&film);
    let project = room.dir.join("move.vvproj");
    room.session.save(Some(&project)).unwrap();
    let elsewhere = room.dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::rename(&film, elsewhere.join(film.file_name().unwrap())).unwrap();
    let next = Session::new(Folders::inside(&room.dir.join("home2")));
    next.open(&project).unwrap();
    assert!(next.is_offline(media));
    assert_eq!(next.relink(None, &elsewhere).unwrap(), 1);
    assert!(!next.is_offline(media));
}

#[test]
fn collected_files_do_not_write_over_each_other() {
    let room = Room::new();
    room.create("Pack", 25);
    let (one, two) = (room.dir.join("one/a.png"), room.dir.join("pack/Media/a.png"));
    for (path, grey) in [(&one, 40), (&two, 200)] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut picture = png::Encoder::new(std::fs::File::create(path).unwrap(), 8, 8);
        picture.set_color(png::ColorType::Grayscale);
        picture.write_header().unwrap().write_image_data(&[grey; 64]).unwrap();
    }
    let before = [std::fs::read(&one).unwrap(), std::fs::read(&two).unwrap()];
    room.import(&one);
    room.import(&two);
    let job = room.session.collect(room.dir.join("pack"));
    room.session.wait_job(job, &|_| true).unwrap();
    let packed = vv_core::persist::load(&room.dir.join("pack/Pack.vvproj")).unwrap();
    let after: Vec<Vec<u8>> = packed.media.iter().map(|m| std::fs::read(&m.path).unwrap()).collect();
    assert_eq!(after, before);
}

#[test]
fn an_export_names_every_file_it_would_replace() {
    let room = Room::new();
    room.create("Over", 25);
    let (video, _) = room.tracks();
    let clip = NewClip { duration: Some(2), ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
    room.session.apply("test", Command::AddClip { track: video, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
    let ask = |name: &str| ExportRequest { overwrite: false, caption_files: vec!["srt".into()], ..room.request(&room.dir.join(name), ExportSettings::default()) };
    let project = room.session.project();
    assert!(ask("shot_%04d.png").replaces(&project).is_empty());
    std::fs::write(room.dir.join("shot_0007.png"), "mine").unwrap();
    assert_eq!(ask("shot_%04d.png").replaces(&project), [room.dir.join("shot_0007.png")]);
    assert!(room.session.export(ask("shot_%04d.png")).unwrap_err().contains("already exists"));
}

#[test]
fn a_failed_export_names_the_film_and_not_a_working_file() {
    let room = Room::new();
    room.create("Taken", 25);
    let (video, _) = room.tracks();
    let clip = NewClip { duration: Some(2), ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
    room.session.apply("test", Command::AddClip { track: video, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
    let path = room.dir.join("film.mp4");
    std::fs::create_dir(&path).unwrap();
    let id = room.session.export(ExportRequest { overwrite: true, ..room.request(&path, ExportSettings::default()) }).unwrap();
    let job = room.session.wait_export(id, &|_| true).unwrap();
    assert_eq!(job.state, ExportState::Failed);
    let error = job.error.unwrap();
    assert!(error.contains(&format!("'{}'", path.display())) && error.contains("already a folder"), "{error}");
}

#[test]
fn a_stopped_export_leaves_no_file() {
    let room = Room::new();
    room.create("Long", 30);
    let (video, _) = room.tracks();
    let clip = NewClip { duration: Some(30 * 600), ..NewClip::new(Content::Generator { kind: "noise".into() }, 0) };
    room.session.apply("test", Command::AddClip { track: video, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
    let path = room.dir.join("long.mp4");
    let id = room.session.export(room.request(&path, ExportSettings::default())).unwrap();
    until("progress", || room.session.exports().iter().any(|j| j.id == id && j.state == ExportState::Running && j.frame > 0 && j.size_bytes > 0));
    room.session.cancel_export(id);
    let job = room.session.wait_export(id, &|_| true).unwrap();
    assert_eq!(job.state, ExportState::Cancelled);
    let left: Vec<_> = std::fs::read_dir(&room.dir).unwrap().flatten().map(|e| e.file_name()).filter(|n| n.to_string_lossy().contains("long")).collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn other_formats_can_be_written_and_read() {
    let room = Room::new();
    let film = room.counting(6, 25);
    for (ext, video, audio) in [
        ("mov", Some(VideoCodec::ProRes), Some(AudioCodec::Pcm16)),
        ("webm", Some(VideoCodec::Vp9), Some(AudioCodec::Opus)),
        ("mxf", Some(VideoCodec::DnxHr), Some(AudioCodec::Pcm16)),
        ("mkv", Some(VideoCodec::Ffv1), Some(AudioCodec::Flac)),
        ("gif", Some(VideoCodec::Gif), None),
        ("wav", None, Some(AudioCodec::Pcm16)),
        ("mp3", None, Some(AudioCodec::Mp3)),
    ] {
        room.create("Format", 25);
        let media = room.import(&film);
        let (track, _) = room.tracks();
        let add = Command::AddMediaClip { media, video_track: Some(track), audio_track: None, start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite };
        room.session.apply("test", add).unwrap();
        let path = room.dir.join(format!("out.{ext}"));
        let settings = ExportSettings { video, audio, profile: if ext == "mxf" { "hq".into() } else { String::new() }, width: (ext == "mxf").then_some(1280), height: (ext == "mxf").then_some(720), ..Default::default() };
        room.export(&path, settings);
        let info = vv_engine::media::describe(&path).unwrap_or_else(|e| panic!("{ext}: {e}")).info;
        assert!((info.duration - 0.24).abs() < 0.08, "{ext}: {}", info.duration);
        assert_eq!(info.has_video, video.is_some(), "{ext}");
        assert_eq!(info.has_audio, audio.is_some(), "{ext}");
    }
}

/// A quiet chord with a hard hit every half second, which is what makes loud films clip.
fn hits(path: &Path) {
    wave(path, |t| {
        let tone = 0.05 * ((t * 220.0 * 6.283).sin() + (t * 331.0 * 6.283).sin());
        let since = t % 0.5;
        tone + 0.8 * (-since * 60.0).exp() * (since * 9000.0).sin()
    });
}

/// Eight seconds of a sound given by its time.
fn wave(path: &Path, level: impl Fn(f32) -> f32) {
    let (rate, seconds) = (48000u32, 8u32);
    let mut data = vec![];
    for i in 0..rate * seconds {
        let v = (level(i as f32 / rate as f32).clamp(-1.0, 1.0) * 32767.0) as i16;
        data.extend([v, v].into_iter().flat_map(i16::to_le_bytes));
    }
    let mut f = b"RIFF".to_vec();
    f.extend((36 + data.len() as u32).to_le_bytes());
    f.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    f.extend(rate.to_le_bytes());
    f.extend((rate * 4).to_le_bytes());
    f.extend(b"\x04\0\x10\0data");
    f.extend((data.len() as u32).to_le_bytes());
    f.extend(data);
    std::fs::write(path, f).unwrap();
}

#[test]
fn a_loud_export_meets_its_target_and_does_not_clip() {
    let room = Room::new();
    let sound = room.dir.join("hits.wav");
    hits(&sound);
    room.create("Loud", 25);
    let media = room.import(&sound);
    let (_, track) = room.tracks();
    let add = Command::AddMediaClip { media, video_track: None, audio_track: Some(track), start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite };
    room.session.apply("test", add).unwrap();
    for (ext, codec, peak) in [("wav", AudioCodec::Pcm16, -0.95), ("m4a", AudioCodec::Aac, -0.97)] {
        let path = room.dir.join(format!("loud.{ext}"));
        let settings = ExportSettings { video: None, audio: Some(codec), ..Default::default() };
        let id = room.session.export(ExportRequest { loudness: Some(-14.0), ..room.request(&path, settings) }).unwrap();
        let job = room.session.wait_export(id, &|_| true).unwrap();
        assert_eq!(job.state, ExportState::Done, "{:?}", job.error);
        let mut file = vv_media::AudioReader::open(&path, 48000).unwrap();
        let mut heard = vec![0.0; file.len() as usize * 2];
        file.read(0, &mut heard).unwrap();
        let l = vv_audio::loudness::measure(&heard, 48000);
        println!("{ext}: {:.2} LUFS, true peak {:.2} dB", l.integrated, l.true_peak);
        assert!((l.integrated + 14.0).abs() < 0.3, "{ext}: {l:?}");
        assert!(l.true_peak < peak, "{ext}: {l:?}");
    }
}

/// Puts one sound on the audio track and writes it to a WAV file. Returns the job and what the file holds.
fn through_export(room: &Room, sound: &Path, volume: f64, loudness: Option<f64>) -> (vv_engine::ExportJob, Vec<f32>) {
    room.create("Through", 25);
    let media = room.import(sound);
    let (_, track) = room.tracks();
    let add = Command::AddMediaClip { media, video_track: None, audio_track: Some(track), start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite };
    room.session.apply("test", add).unwrap();
    let clip = room.session.project().active().tracks.iter().find(|t| t.id == track).unwrap().clips[0].id;
    room.session.apply("test", Command::SetParam { clip, path: "audio.volume".into(), value: Value::Num(volume) }).unwrap();
    let path = room.dir.join("through.wav");
    let settings = ExportSettings { video: None, audio: Some(AudioCodec::Pcm16), ..Default::default() };
    let id = room.session.export(ExportRequest { loudness, ..room.request(&path, settings) }).unwrap();
    let job = room.session.wait_export(id, &|_| true).unwrap();
    assert_eq!(job.state, ExportState::Done, "{:?}", job.error);
    let mut file = vv_media::AudioReader::open(&path, 48000).unwrap();
    let mut heard = vec![0.0; file.len() as usize * 2];
    file.read(0, &mut heard).unwrap();
    (job, heard)
}

/// Clicks over a quiet tone need far more gain than their own loudness says. What cannot be reached is said.
#[test]
fn sharp_peaks_meet_the_target_or_a_note_says_why() {
    let room = Room::new();
    let sound = room.dir.join("clicks.wav");
    wave(&sound, |t| 0.02 * (t * 2765.0).sin() + 0.9 * (-(t % 1.0) * 400.0).exp() * ((t % 1.0) * 9425.0).sin());
    let (job, heard) = through_export(&room, &sound, 0.0, Some(-14.0));
    let l = vv_audio::loudness::measure(&heard, 48000);
    println!("{:.2} LUFS, true peak {:.2} dB", l.integrated, l.true_peak);
    assert!((l.integrated + 14.0).abs() < 0.5 && l.true_peak < -0.9, "{l:?}");
    assert_eq!(job.note, "");
    let sound = room.dir.join("bare.wav");
    wave(&sound, |t| 0.8 * (-(t % 0.5) * 90.0).exp() * ((t % 0.5) * 9000.0).sin());
    let (job, heard) = through_export(&room, &sound, 0.0, Some(-14.0));
    let l = vv_audio::loudness::measure(&heard, 48000);
    let said: f64 = job.note.split(' ').nth(3).and_then(|n| n.parse().ok()).expect("a note with the loudness");
    assert!((said - l.integrated).abs() < 0.11 && said < -16.0, "{} but {l:?}", job.note);
    let sound = room.dir.join("quiet.wav");
    wave(&sound, |t| 0.001 * (t * 6283.0).sin());
    let (job, heard) = through_export(&room, &sound, 0.0, Some(-14.0));
    let l = vv_audio::loudness::measure(&heard, 48000);
    assert!(job.note.starts_with("The sound reached -30.") && (l.integrated + 30.3).abs() < 0.7, "{} but {l:?}", job.note);
}

/// The mix may go over full scale. The file then rounds the peaks off, and does not cut them.
#[test]
fn an_export_over_full_scale_is_rounded_off() {
    let room = Room::new();
    let sound = room.dir.join("tone.wav");
    wave(&sound, |t| 0.9 * (t * 1000.0).sin());
    let (_, heard) = through_export(&room, &sound, 4.0, None);
    let flat = heard[48000..].iter().step_by(2).collect::<Vec<_>>().windows(2).filter(|w| w[0].abs() > 0.99 && w[0] == w[1]).count();
    let peak = heard.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak <= 1.0 && peak > 0.98, "{peak}");
    assert!(flat < 6000, "{flat} samples in a row at the same level");
}

#[test]
fn the_film_check_hears_what_the_meter_measures() {
    let room = Room::new();
    let sound = room.dir.join("hits.wav");
    hits(&sound);
    room.create("Check", 25);
    let media = room.import(&sound);
    let (_, track) = room.tracks();
    let add = Command::AddMediaClip { media, video_track: None, audio_track: Some(track), start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite };
    room.session.apply("test", add).unwrap();
    let s = room.session.project().active_sequence;
    let check = || vv_engine::ai::planners::check_film(&room.session.project(), s, room.session.toolbox()).unwrap();
    let params: ParamMap = [("gain".to_string(), Value::Num(30.0).into()), ("ceiling".to_string(), Value::Num(-1.0).into())].into();
    room.session.apply("test", Command::SetParam { clip: room.session.project().active().tracks.iter().find(|t| t.id == track).unwrap().clips[0].id, path: "audio.volume".into(), value: Value::Num(12.0) }).unwrap();
    assert!(check().iter().any(|i| i.kind == "clipping" && i.message.contains("mix")));
    room.session.apply("test", Command::AddEffect { target: vv_core::edit::Target::Master { id: s }, kind: "limiter".into(), params, index: None }).unwrap();
    let all = check();
    assert!(!all.iter().any(|i| i.message.contains("The mix is about")), "the limiter holds the peaks: {all:?}");
    let l = vv_audio::loudness::measure(&room.session.render_sound(s, 0, 200), 48000).integrated;
    let said = all.iter().find(|i| i.kind == "loudness").expect("this is far too loud");
    assert!(said.message.contains(&format!("{l:.0} LUFS")), "{l} {}", said.message);
}

#[test]
fn a_job_that_edits_does_it_as_the_one_who_asked_and_is_held_to_its_part() {
    use vv_core::control::{Asks, Part};
    let room = Room::new();
    let film = room.counting(30, 25);
    room.create("Held", 25);
    let media = room.import(&film);
    let (video, _) = room.tracks();
    let add = Command::AddMediaClip { media, video_track: Some(video), audio_track: None, start: 0, src_in: 0.0, src_out: Some(1.0), placement: Placement::Overwrite };
    let clip = room.session.apply("user", add).unwrap().created[0];
    room.session.set_person_present(true);
    let effects = || room.session.project().find_clip(clip).unwrap().2.effects.len();
    // An agent that holds nothing changes nothing, also not through a job that edits when it ends. It is told before the work.
    let e = room.session.stabilise_as("Scout", clip).unwrap_err();
    assert!(e.to_string().contains("You hold no part of the film yet"), "{e}");
    assert_eq!(effects(), 0);
    // With the film in its hands the step is its own, not the person's.
    room.session.hand_over("Scout", Part::Film, None, Asks::Never, "").unwrap();
    let job = room.session.stabilise_as("Scout", clip).unwrap();
    let done = room.session.wait_job(job, &|_| true).unwrap();
    assert!(done.error.is_none(), "{done:?}");
    assert_eq!(effects(), 1);
    assert_eq!(room.session.steps().0.last().unwrap().who, "Scout");
    // Another file for a media item changes the picture wherever it is used: only who holds the whole film may give one.
    let other = room.dir.join("other.mp4");
    std::fs::copy(&film, &other).unwrap();
    let e = room.session.relink_as("Mender", Some(media), &other).unwrap_err();
    assert!(e.contains("You hold no part of the film"), "{e}");
    assert_eq!(room.session.project().media(media).unwrap().path, film.to_string_lossy());
    assert_eq!(room.session.relink_as("Scout", Some(media), &other).unwrap(), 1);
    assert_eq!(room.session.project().media(media).unwrap().path, other.to_string_lossy());
}
