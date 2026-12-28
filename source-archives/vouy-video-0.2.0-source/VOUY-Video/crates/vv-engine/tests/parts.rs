//! Films made of kept parts: they equal the film made in one go, only what changed is made again, and the queue comes back
//! after the program was killed.

mod common;

use common::{Room, square, until};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vv_core::{Clip, Content, Effect, Id, Mask, MaskShape, ParamMap, Project, Rate, Sequence, Track, TrackKind, Transition, Value, Word};
use vv_engine::{ExportJob, ExportRequest, ExportState, Folders, More, Parts, Session};
use vv_media::{AudioCodec, Encoder, ExportSettings, VideoCodec};

const W: u32 = 160;
const H: u32 = 90;
const FPS: i64 = 25;

/// The ids of the test film.
const NESTED: Id = 900;
const TITLE: Id = 300;
const HIDDEN: Id = 400;
const PICTURES: Id = 501;

/// Lengths of the shots in seconds.
const SHOTS: [f64; 14] = [6.0, 4.0, 8.0, 3.0, 5.0, 7.0, 9.0, 4.0, 6.0, 26.0, 5.0, 8.0, 6.0, 7.0];

fn source(path: &Path, hue: f32) {
    // Decoded AAC has noise in it that differs from one reading to the next, so the sound of these files is kept as it is.
    let settings = ExportSettings { quality: 16, speed: "ultrafast".into(), keyframe_interval: 1.0, audio: Some(AudioCodec::Pcm16), ..Default::default() };
    let mut e = Encoder::create(path, &settings, W, H, Rate::new(FPS as _, 1), 48000).unwrap();
    for n in 0..30 * FPS {
        let mut p = square(W as usize, H as usize, [20.0 + (n % 120) as f64, 30.0 + (n % 37) as f64], [n as f64 * 0.3, 0.0]);
        p.pixels_mut().iter_mut().for_each(|p| *p = [p[0] * hue, p[1], p[2] * (1.0 - hue) + 0.1, 1.0]);
        e.video(&p).unwrap();
        let tone = |i: i64| (i as f64 * 0.02 * (1.0 + hue as f64)).sin() as f32 * 0.3 * ((i / 9000) % 4) as f32 / 3.0;
        e.audio(&(n * 1920..(n + 1) * 1920).flat_map(|i| [tone(i); 2]).collect::<Vec<_>>()).unwrap();
    }
    e.finish().unwrap();
}

fn effect(id: Id, kind: &str, params: &[(&str, Value)]) -> Effect {
    Effect { id, kind: kind.into(), enabled: true, params: map(params), masks: vec![] }
}

fn map(params: &[(&str, Value)]) -> ParamMap {
    params.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect()
}

fn text(t: &str) -> Value {
    Value::Text(t.into())
}

/// Changes the film, or the sequence nested in it.
fn change(p: &Arc<Project>, sequence: usize, f: impl FnOnce(&mut Sequence)) -> Arc<Project> {
    let mut p = (**p).clone();
    f(Arc::make_mut(&mut p.sequences[sequence]));
    Arc::new(p)
}

fn on_clip(s: &mut Sequence, id: Id, f: impl FnOnce(&mut Clip)) {
    let c = s.tracks.iter_mut().flat_map(|t| &mut Arc::make_mut(t).clips).find(|c| c.id == id).expect("no such clip");
    f(Arc::make_mut(c));
}

/// Two minutes with everything that makes a part hang on more than its own pictures.
fn movie(room: &Room) -> Arc<Project> {
    room.create(W, H, FPS);
    let media: Vec<Id> = ["a", "b", "c"]
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let path = room.dir.join(format!("{n}.mov"));
            source(&path, 0.3 + 0.3 * i as f32);
            room.import(&path)
        })
        .collect();
    let mut p = (*room.session.project()).clone();
    let track = |id: Id, kind: TrackKind, clips: Vec<Clip>| {
        let mut t = Track::new(id, kind, "");
        t.clips = clips.into_iter().map(Arc::new).collect();
        t
    };
    let mut at = 0;
    let mut shots = vec![];
    for (i, seconds) in SHOTS.iter().enumerate() {
        let long = (seconds * FPS as f64) as i64;
        let mut c = Clip::new(100 + i as Id, format!("Shot {i}"), Content::Media { media: media[i % 3] }, at, long);
        c.src_in = 1.0 + 0.36 * i as f64;
        shots.push(c);
        at += long;
    }
    shots[6].effects = vec![effect(601, "echo", &[])];
    shots[8].masks = vec![Mask { id: 602, name: String::new(), shape: MaskShape::Matte { clip: HIDDEN, luma: false }, mode: Default::default(), invert: false, enabled: true, cuts_layer: true, params: ParamMap::new(), sure: vec![] }];
    let generator = |id: Id, kind: &str, start: f64, seconds: f64, params: &[(&str, Value)]| {
        let mut c = Clip::new(id, "", Content::Generator { kind: kind.into() }, (start * FPS as f64) as i64, (seconds * FPS as f64) as i64);
        c.params = map(params);
        c
    };
    let mut pictures = track(PICTURES, TrackKind::Video, shots);
    pictures.transitions = vec![Transition { id: 603, kind: "cross_dissolve".into(), left: Some(103), right: Some(104), duration: 20, align: Default::default(), ease: Default::default(), params: ParamMap::new() }];
    let mut hidden = track(502, TrackKind::Video, vec![generator(HIDDEN, "ellipse", 44.0, 12.0, &[("size", Value::Vec(vec![60.0, 60.0]))])]);
    hidden.hidden = true;
    let mut nested = Clip::new(700, "Inner", Content::Sequence { sequence: NESTED }, 58 * FPS, 10 * FPS);
    nested.transform = map(&[("scale", Value::Vec(vec![40.0, 40.0]))]);
    let over = track(503, TrackKind::Video, vec![generator(TITLE, "title", 20.0, 4.0, &[("text", text("Chapter one")), ("size", Value::Num(20.0)), ("anim_in", text("rise"))]), nested, generator(301, "waveform", 100.0, 3.0, &[("size", Value::Vec(vec![140.0, 60.0]))])]);
    let mut captions = track(504, TrackKind::Caption, vec![]);
    captions.clips = (0..20)
        .map(|i| {
            let words = vec![Word { text: format!("Line {i}"), end: 1.0, ..Default::default() }];
            Arc::new(Clip::new(800 + i, "", Content::Caption { words }, 25 + i as i64 * 130, 50))
        })
        .collect();
    let mut sound = Clip::new(710, "", Content::Media { media: media[0] }, 0, 29 * FPS);
    sound.src_in = 0.0;
    let heard = track(505, TrackKind::Audio, vec![sound, Clip::new(711, "", Content::Media { media: media[1] }, 90 * FPS, 14 * FPS)]);
    let mut inner = Sequence::clone(&p.sequences[0]);
    inner.id = NESTED;
    let mut c = Clip::new(720, "", Content::Media { media: media[2] }, 0, 10 * FPS);
    c.src_in = 3.0;
    inner.tracks = vec![Arc::new(track(506, TrackKind::Video, vec![c])), Arc::new(track(507, TrackKind::Video, vec![generator(721, "title", 6.0, 2.0, &[("text", text("Inside")), ("size", Value::Num(30.0))])]))];
    let main = Arc::make_mut(&mut p.sequences[0]);
    main.tracks = [pictures, hidden, over, captions, heard].into_iter().map(Arc::new).collect();
    p.sequences.push(Arc::new(inner));
    p.next_id = 1000;
    Arc::new(p)
}

fn request(p: &Project, path: PathBuf, video: Option<VideoCodec>, range: Option<[i64; 2]>) -> ExportRequest {
    let settings = ExportSettings { video, audio: Some(AudioCodec::Pcm16), speed: "ultrafast".into(), ..Default::default() };
    ExportRequest { sequence: p.sequences[0].id, path, settings, range, burn_captions: true, caption_files: vec![], loudness: None, overwrite: true }
}

fn over(s: &Session, id: u64) -> (ExportJob, Parts) {
    let j = s.wait_export(id, &|_| true).unwrap();
    assert_eq!(j.state, ExportState::Done, "{:?}", j.error);
    (j, s.export_parts(id).unwrap())
}

fn export(room: &Room, p: &Arc<Project>, name: &str, fresh: bool) -> (ExportJob, Parts) {
    let id = room.session.export_with(p.clone(), request(p, room.dir.join(name), Some(VideoCodec::Ffv1), None), More { fresh, ..Default::default() }).unwrap();
    over(&room.session, id)
}

/// A sum of every decoded picture or of the sound, by the system FFmpeg, which must have nothing to complain about.
fn sums(path: &Path, stream: &str) -> Vec<String> {
    let o = Command::new("ffmpeg").args(["-v", "warning", "-guess_layout_max", "0", "-i"]).arg(path).args(["-map", stream, "-f", "framemd5", "-"]).output().unwrap();
    assert!(o.stderr.is_empty(), "{}: {}", path.display(), String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect()
}

fn pictures(path: &Path) -> Vec<String> {
    sums(path, "0:v")
}

/// The same film as pieces of at most 20 seconds, each written in one go as before there were parts.
fn truth(room: &Room, p: &Arc<Project>, video: VideoCodec, ending: &str) -> Vec<String> {
    let end = p.sequences[0].duration();
    let mut all = vec![];
    for a in (0..end).step_by(500) {
        let path = room.dir.join(format!("truth-{a}.{ending}"));
        let id = room.session.export_project(p.clone(), request(p, path.clone(), Some(video), Some([a, (a + 500).min(end)]))).unwrap();
        let (_, parts) = over(&room.session, id);
        assert_eq!((parts.all, parts.whole.is_some()), (0, true), "a short film has no parts");
        all.extend(pictures(&path));
    }
    all
}

fn differ(a: &[String], b: &[String]) -> Vec<usize> {
    assert_eq!(a.len(), b.len());
    (0..a.len()).filter(|i| a[*i] != b[*i]).collect()
}

#[test]
fn a_film_of_parts_equals_the_film_in_one_go() {
    let room = Room::new();
    let p = movie(&room);
    for (video, ending) in [(VideoCodec::Ffv1, "mkv"), (VideoCodec::ProRes, "mov"), (VideoCodec::H264, "mp4")] {
        let path = room.dir.join(format!("film.{ending}"));
        let mut r = request(&p, path.clone(), Some(video), None);
        if ending == "mp4" {
            r.settings.audio = Some(AudioCodec::Aac);
        }
        let (job, parts) = over(&room.session, room.session.export_project(p.clone(), r).unwrap());
        println!("{ending}: {parts:?} {job:?}");
        assert!(parts.all > 6 && parts.made == parts.all && parts.kept == 0 && parts.whole.is_none(), "{parts:?}");
        assert_eq!(job.note, "");
        let got = pictures(&path);
        assert_eq!(got.len() as i64, p.sequences[0].duration());
        if video != VideoCodec::H264 {
            assert_eq!(differ(&got, &truth(&room, &p, video, ending)), Vec::<usize>::new(), "{ending}: these pictures are others");
        }
        if ending != "mp4" {
            // The sound is written beside the parts in one run. A film of sound alone has the same.
            let wav = room.dir.join("sound.wav");
            over(&room.session, room.session.export_project(p.clone(), request(&p, wav.clone(), None, None)).unwrap());
            let raw = |p: &Path| Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-map", "0:a", "-f", "s16le", "-"]).output().unwrap().stdout;
            let (a, b) = (raw(&path), raw(&wav));
            assert!(a.len() as i64 == p.sequences[0].duration() * 48000 / FPS * 4 && a == b, "{ending}: {} and {} bytes of sound", a.len(), b.len());
        }
    }
}

/// Every kind of change: only the parts that show it are made again, and the film equals one that is made all new.
#[test]
fn only_what_changed_is_made_again() {
    let room = Room::new();
    let p = movie(&room);
    let (_, first) = export(&room, &p, "film.mkv", false);
    assert_eq!((first.kept, first.made), (0, first.all));
    let all = first.all;
    let (_, again) = export(&room, &p, "film.mkv", false);
    assert_eq!((again.kept, again.made), (all, 0), "nothing changed");
    let old = pictures(&room.dir.join("film.mkv"));

    let bad = std::cell::RefCell::new(vec![]);
    let check = |what: &str, q: &Arc<Project>, most: usize, least: usize| {
        let (_, parts) = export(&room, q, "film.mkv", false);
        let got = pictures(&room.dir.join("film.mkv"));
        let (_, new) = export(&room, q, "fresh.mkv", true);
        assert_eq!((new.kept, new.made), (0, new.all), "{what}: all of it was asked for");
        assert_eq!(differ(&got, &pictures(&room.dir.join("fresh.mkv"))), Vec::<usize>::new(), "{what}: these pictures are old");
        let others = if got.len() == old.len() { differ(&got, &old).len().to_string() } else { "all later".into() };
        println!("{what:44} {:2} of {} parts new, {others} pictures are others", parts.made, parts.all);
        // A change that nobody sees would prove nothing.
        if !(least..=most).contains(&parts.made) || (others == "0") != (least == 0) {
            bad.borrow_mut().push(format!("{what}: {parts:?}"));
        }
    };

    check("names, colours of labels, notes, markers", &change(&p, 0, |s| {
        s.name = "Other".into();
        on_clip(s, 102, |c| (c.name, c.label, c.note, c.group) = ("Renamed".into(), 3, "Why".into(), Some(5)));
        Arc::make_mut(&mut s.tracks[0]).name = "Pictures".into();
    }), 0, 0);
    check("another word in a title", &change(&p, 0, |s| on_clip(s, TITLE, |c| _ = c.params.insert("text".into(), text("Chapter two").into()))), 2, 1);
    check("a colour on one shot", &change(&p, 0, |s| on_clip(s, 102, |c| c.effects.push(effect(604, "color", &[("exposure", Value::Num(0.6))])))), 3, 1);
    check("a hidden matte moves", &change(&p, 0, |s| on_clip(s, HIDDEN, |c| _ = c.transform.insert("position".into(), Value::Vec(vec![12.0, 5.0]).into()))), 2, 1);
    check("a word inside a nested film", &change(&p, 1, |s| on_clip(s, 721, |c| _ = c.params.insert("text".into(), text("Deeper").into()))), 2, 1);
    // The sound of these shots changes with them, and one part draws the sound.
    check("a longer transition", &change(&p, 0, |s| Arc::make_mut(&mut s.tracks[0]).transitions[0].duration = 30), 3, 1);
    check("one caption", &change(&p, 0, |s| on_clip(s, 810, |c| if let Content::Caption { words } = &mut c.content { words[0].text = "Changed".into() })), 1, 1);
    check("the sound, which one drawing follows", &change(&p, 0, |s| on_clip(s, 711, |c| _ = c.audio.params.insert("volume".into(), Value::Num(-12.0).into()))), 2, 1);
    check("a shot shows another moment", &change(&p, 0, |s| on_clip(s, 111, |c| c.src_in += 2.0)), 3, 1);

    // The first shot becomes 11 frames shorter and all others follow. The drawing that follows the sound lies elsewhere now.
    let trim = |s: &mut Sequence| {
        on_clip(s, 100, |c| c.duration -= 11);
        for t in &mut s.tracks {
            for c in Arc::make_mut(t).clips.iter_mut().filter(|c| c.start >= 100) {
                Arc::make_mut(c).start -= 11;
            }
        }
    };
    let short = change(&p, 0, trim);
    check("the first shot is shorter", &short, 4, 1);
    let (_, parts) = export(&room, &short, "film.mkv", false);
    assert_eq!(parts.made, 0);

    // Grain counts from the start of its own clip, and this one lies over the whole film. So its parts are made again after
    // a cut near the start, until the looks of a film are drawn apart from the shots (wave 2).
    let grain = change(&p, 0, |s| {
        let mut look = Clip::new(605, "Grain", Content::Adjustment, 0, s.duration());
        look.effects = vec![effect(606, "film_grain", &[])];
        let mut t = Track::new(508, TrackKind::Video, "");
        t.clips = vec![Arc::new(look)];
        s.tracks.insert(3, Arc::new(t));
    });
    let (_, parts) = export(&room, &grain, "film.mkv", false);
    assert_eq!(parts.made, parts.all);
    let cut = change(&grain, 0, |s| {
        trim(s);
        on_clip(s, 605, |c| (c.start, c.duration) = (0, c.duration - 11));
    });
    let (_, parts) = export(&room, &cut, "film.mkv", false);
    assert!(parts.made + 1 >= parts.all, "{parts:?}");
    assert_eq!(parts.because, Some(format!("The look 'Grain' moves over the whole film, so {} parts are new.", parts.made)));

    // Another picture in a file that is used.
    let used = p.media.iter().find(|m| m.path.ends_with("b.mov")).unwrap().path.clone();
    source(Path::new(&used), 0.95);
    check("another file under the same name", &p, all - 1, 3);
    assert!(all >= 8, "the film has {all} parts");
    assert_eq!(*bad.borrow(), Vec::<String>::new());
}

#[test]
fn a_damaged_part_is_made_again_without_a_question() {
    let room = Room::new();
    let p = movie(&room);
    let (_, first) = export(&room, &p, "film.mkv", false);
    let old = pictures(&room.dir.join("film.mkv"));
    let mut files: Vec<PathBuf> = std::fs::read_dir(room.cache().join("parts")).unwrap().flatten().map(|f| f.path()).collect();
    files.sort();
    assert_eq!(files.len(), first.all);
    let mut data = std::fs::read(&files[2]).unwrap();
    let at = data.len() / 2;
    data[at] ^= 0xff;
    std::fs::write(&files[2], data).unwrap();
    std::fs::write(&files[5], b"").unwrap();
    let (job, parts) = export(&room, &p, "film.mkv", false);
    assert_eq!((parts.kept, parts.made), (first.all - 2, 2));
    assert!(job.note.starts_with("2 parts were damaged and were made again."), "{}", job.note);
    assert_eq!(differ(&pictures(&room.dir.join("film.mkv")), &old), Vec::<usize>::new());
    let (_, parts) = export(&room, &p, "film.mkv", false);
    assert_eq!(parts.made, 0);
}

/// The other rate shows other frames, and a range begins elsewhere.
#[test]
fn another_rate_and_a_range() {
    let room = Room::new();
    let p = movie(&room);
    let mut r = request(&p, room.dir.join("30.mkv"), Some(VideoCodec::Ffv1), Some([200, 1900]));
    r.settings.rate = Some(Rate::new(30, 1));
    let (_, parts) = over(&room.session, room.session.export_project(p.clone(), r.clone()).unwrap());
    assert!(parts.all > 3 && parts.made == parts.all);
    let got = pictures(&r.path);
    assert_eq!(got.len(), 2040);
    // The frames of the sequence that were shown, from a film at its own rate.
    let own = request(&p, room.dir.join("25.mkv"), Some(VideoCodec::Ffv1), Some([200, 1900]));
    over(&room.session, room.session.export_project(p.clone(), own.clone()).unwrap());
    let own = pictures(&own.path);
    let want: Vec<String> = (0..2040).map(|i| own[i * 25 / 30].clone()).collect();
    assert_eq!(differ(&got, &want), Vec::<usize>::new());
}

#[test]
fn parts_from_before_a_stop_are_not_new() {
    let room = Room::new();
    let p = movie(&room);
    let r = request(&p, room.dir.join("stopped.mkv"), Some(VideoCodec::Ffv1), None);
    let s = &room.session;
    let id = s.export_with(p.clone(), r, More { fresh: true, ..Default::default() }).unwrap();
    while s.export_parts(id).unwrap().made == 0 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    s.pause_export(id, true);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let before = s.export_parts(id).unwrap().made;
    s.pause_export(id, false);
    let (_, parts) = over(s, id);
    assert!(before > 0 && parts.kept == before && parts.kept + parts.made == parts.all, "{before} {parts:?}");
}

// A program that is killed

fn home() -> Option<PathBuf> {
    std::env::var_os("VV_PARTS_HOME").map(PathBuf::from)
}

/// Runs in a process of its own: takes up what is there and goes on with everything that waits.
#[test]
#[ignore = "a helper of the test below"]
fn the_other_program() {
    let Some(dir) = home() else { return };
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let s = Session::new(Folders::inside(&dir.join("home")));
    s.set_auto_analyse(false);
    let left = s.exports();
    if left.is_empty() {
        let p: Project = serde_json::from_slice(&std::fs::read(dir.join("film.json")).unwrap()).unwrap();
        let p = Arc::new(p);
        for name in ["one.mp4", "two.mp4", "three.mp4"] {
            let mut r = request(&p, dir.join(name), Some(VideoCodec::H264), None);
            r.settings.audio = Some(AudioCodec::Aac);
            r.settings.quality = 18 + name.as_bytes()[1] % 10;
            r.overwrite = false;
            s.export_project(p.clone(), r).unwrap();
        }
    }
    for j in &left {
        println!("found {} {:?} {}", j.name, j.state, j.frame);
        assert!(j.state == ExportState::Paused || j.state.is_over(), "nothing goes on by itself: {:?}", j.state);
        if j.state == ExportState::Paused {
            s.resume_export(j.id).unwrap();
        }
    }
    for j in s.exports() {
        let r = s.wait_export(j.id, &|j| {
            println!("at {} {}", j.name, j.frame);
            true
        });
        let r = r.unwrap();
        assert_eq!(r.state, ExportState::Done, "{:?}", r.error);
        println!("done {} {:?}", r.name, s.export_parts(j.id).unwrap());
    }
}

fn other(dir: &Path) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--ignored", "--exact", "the_other_program", "--nocapture"]).env("VV_PARTS_HOME", dir).stderr(std::process::Stdio::null());
    c
}

#[test]
fn killed_and_continued() {
    let room = Room::new();
    let p = movie(&room);
    let home = |name: &str| {
        let d = room.dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("film.json"), serde_json::to_vec(&*p).unwrap()).unwrap();
        d
    };
    let calm = home("calm");
    let began = Instant::now();
    assert!(other(&calm).stdout(std::process::Stdio::null()).status().unwrap().success());
    let whole = began.elapsed();
    let hard = home("hard");
    // Killed again and again at moments that have nothing to do with each other.
    let (mut seed, mut kills) = (0x2545_f491_4f6c_dd1du64, 0);
    let last;
    loop {
        seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        let mut c = other(&hard).stdout(std::fs::File::create(hard.join("said.txt")).unwrap()).spawn().unwrap();
        let wait = whole.mul_f64(0.08 + 0.12 * ((seed >> 40) as f64 / (1u64 << 24) as f64));
        let end = Instant::now() + if kills < 20 { wait } else { Duration::from_secs(600) };
        let over = loop {
            if let Some(s) = c.try_wait().unwrap() {
                break Some(s);
            }
            if Instant::now() > end {
                break None;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let said = std::fs::read_to_string(hard.join("said.txt")).unwrap();
        match over {
            Some(s) => {
                assert!(s.success(), "{said}");
                last = said;
                break;
            }
            None => {
                c.kill().unwrap();
                c.wait().unwrap();
                kills += 1;
            }
        }
    }
    println!("killed {kills} times, one run without a kill takes {whole:?}");
    println!("{}", last.lines().filter(|l| l.starts_with("found") || l.starts_with("done")).collect::<Vec<_>>().join("\n"));
    assert!(kills >= 3, "it was over too soon to say anything");
    for name in ["one.mp4", "two.mp4", "three.mp4"] {
        let (a, b) = (calm.join(name), hard.join(name));
        if std::fs::read(&a).unwrap() != std::fs::read(&b).unwrap() {
            let (sound, picture) = (differ(&sums(&a, "0:a"), &sums(&b, "0:a")), differ(&pictures(&a), &pictures(&b)));
            panic!("{name} is another film after {kills} kills: sound {sound:?}, pictures {picture:?}");
        }
    }
    let left: Vec<_> = std::fs::read_dir(&hard).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).filter(|n| n.contains(".part")).collect();
    assert_eq!(left, Vec::<String>::new());
}

/// Three exports, killed in the second one: one is done, one half, one waits. Nothing begins by itself, and a yes to writing
/// over a file does not count for a file that came later.
#[test]
fn the_queue_comes_back() {
    let room = Room::new();
    let p = movie(&room);
    let dir = room.dir.join("queue");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("film.json"), serde_json::to_vec(&*p).unwrap()).unwrap();
    let mut c = other(&dir).stdout(std::fs::File::create(dir.join("said.txt")).unwrap()).spawn().unwrap();
    let said = || std::fs::read_to_string(dir.join("said.txt")).unwrap_or_default();
    until("the second film", 120, || said().lines().any(|l| l.strip_prefix("at two.mp4 ").is_some_and(|n| n.parse::<i64>().unwrap_or(0) > 1500)));
    c.kill().unwrap();
    c.wait().unwrap();
    let open = || {
        let s = Session::new(Folders::inside(&dir.join("home")));
        s.set_auto_analyse(false);
        s
    };
    let s = open();
    let list = |s: &Session| s.exports().iter().map(|j| (j.name.clone(), j.state)).collect::<Vec<_>>();
    use ExportState::*;
    assert_eq!(list(&s), [("one.mp4".into(), Done), ("two.mp4".into(), Paused), ("three.mp4".into(), Paused)]);
    assert!(open().exports().is_empty(), "another program that runs at the same time leaves them alone");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(list(&s)[1].1, Paused, "nothing begins by itself");
    let jobs = s.exports();
    // Somebody put a file where the third film goes.
    std::fs::write(dir.join("three.mp4"), b"mine").unwrap();
    let e = s.resume_export(jobs[2].id).unwrap_err();
    assert!(e.contains("three.mp4' is there now and was not when this export was asked for"), "{e}");
    assert_eq!(std::fs::read(dir.join("three.mp4")).unwrap(), b"mine");
    s.resume_export(jobs[1].id).unwrap();
    let (_, parts) = over(&s, jobs[1].id);
    assert!(parts.kept > 2 && parts.made > 0 && parts.kept + parts.made == parts.all, "only the rest is made: {parts:?}");
    std::fs::remove_file(dir.join("three.mp4")).unwrap();
    s.resume_export(jobs[2].id).unwrap();
    over(&s, jobs[2].id);
    pictures(&dir.join("three.mp4"));
    drop(s);
    // Finished ones stay in the list without their film, and one that cannot be read is told and put aside.
    let kept = dir.join("home").join("data").join("exports");
    let kept = if kept.is_dir() { kept } else { Folders::inside(&dir.join("home")).data.join("exports") };
    let one = std::fs::read_dir(&kept).unwrap().flatten().map(|d| d.path()).find(|d| d.join("job.json").exists()).unwrap();
    until("the first session to let go", 10, || std::fs::File::open(one.join("lock")).unwrap().try_lock().is_ok());
    std::fs::write(one.join("job.json"), b"{ half").unwrap();
    let s = open();
    assert_eq!(list(&s).iter().map(|j| j.1).collect::<Vec<_>>(), [Done, Done]);
    assert_eq!(s.exports_left_out().as_deref(), Some("One export could not be read and was left out."));
    assert!(one.with_extension("broken").join("job.json").exists());
    s.clear_exports();
    drop(s);
    until("the folders to go", 10, || std::fs::read_dir(&kept).unwrap().flatten().filter(|d| d.path().join("job.json").exists()).count() == 1);
}

/// Pictures around the places where parts meet, to look at: `cargo test -p vv-engine --test parts -- --ignored to_look_at`.
#[test]
#[ignore = "writes pictures to look at"]
fn to_look_at() {
    let Some(out) = std::env::var_os("VV_LOOK").map(PathBuf::from) else { return };
    let room = Room::new();
    let p = movie(&room);
    let path = out.join("joined.mp4");
    let mut r = request(&p, path.clone(), Some(VideoCodec::H264), None);
    r.settings.audio = Some(AudioCodec::Aac);
    r.settings.speed = "medium".into();
    r.settings.width = Some(640);
    r.settings.height = Some(360);
    println!("{:?}", over(&room.session, room.session.export_project(p, r).unwrap()));
}

/// What is said before an export is what the export then finds.
#[test]
fn the_parts_are_counted_before_the_export() {
    let room = Room::new();
    let s = &room.session;
    let mut p = movie(&room);
    let ask = |p: &Project, name: &str| request(p, room.dir.join(name), Some(VideoCodec::Ffv1), None);
    let first = s.parts_ahead(&p, &ask(&p, "a.mkv"));
    assert!(first.all > 6 && first.kept == 0 && first.whole.is_none(), "{first:?}");
    assert!(s.exports().is_empty() && !room.dir.join("a.mkv").exists() && s.parts_space() == (0, 0), "looking makes nothing");
    let (_, made) = export(&room, &p, "a.mkv", false);
    assert_eq!((made.all, made.kept), (first.all, 0));
    assert_eq!(s.parts_space().0, made.all);
    let again = s.parts_ahead(&p, &ask(&p, "b.mkv"));
    assert_eq!((again.all, again.kept), (made.all, made.all), "another name changes nothing");
    let q = Arc::make_mut(&mut Arc::make_mut(&mut p).sequences[0]);
    let t = q.tracks.iter_mut().find(|t| t.kind == TrackKind::Caption).unwrap();
    Arc::make_mut(&mut Arc::make_mut(t).clips[3]).content = Content::Caption { words: vec![Word { text: "Another".into(), end: 1.0, ..Default::default() }] };
    let ahead = s.parts_ahead(&p, &ask(&p, "b.mkv"));
    let (_, found) = export(&room, &p, "b.mkv", false);
    assert!(ahead.kept < ahead.all && ahead.kept > 0, "{ahead:?}");
    assert_eq!((ahead.all, ahead.kept), (found.all, found.kept));
    let short = s.parts_ahead(&p, &request(&p, room.dir.join("c.mkv"), Some(VideoCodec::Ffv1), Some([0, 100])));
    assert_eq!(short.whole.as_deref(), Some("Written in one piece, because it is short."));
    assert_eq!((s.clear_parts(), s.parts_space()), (Ok(0), (0, 0)));
}

/// An export that is only put on the list waits for a word, also in the next run, and one that is over can be forgotten alone.
#[test]
fn a_held_export_waits_through_a_restart() {
    use vv_engine::Held;
    let room = Room::new();
    let p = movie(&room);
    let home = room.dir.join("held");
    let open = || {
        let s = Session::new(Folders::inside(&home));
        s.set_auto_analyse(false);
        s
    };
    let short = |name: &str| request(&p, room.dir.join(name), Some(VideoCodec::Ffv1), Some([0, 50]));
    let hold = |s: &Session, name: &str| s.export_with(p.clone(), short(name), More { held: true, ..Default::default() });
    let s = open();
    let one = hold(&s, "one.mkv").unwrap();
    hold(&s, "two.mkv").unwrap();
    assert!(hold(&s, "one.mkv").unwrap_err().contains("'one.mkv' is on the list and not started (job"));
    // One that is let go does not take the others along.
    let id = s.export_project(p.clone(), short("three.mkv")).unwrap();
    over(&s, id);
    assert_eq!(s.exports().iter().map(|j| (j.held, j.state)).collect::<Vec<_>>(), [(Some(Held::New), ExportState::Paused), (Some(Held::New), ExportState::Paused), (None, ExportState::Done)]);
    assert_eq!(s.clear_parts(), Ok(0), "one that has not begun needs no parts");
    s.cancel_export(one);
    s.forget_export(one);
    s.forget_export(s.exports()[0].id);
    assert_eq!(s.exports().len(), 2, "only what is over is forgotten");
    drop(s);
    // A thread of the first session may hold them for a moment longer.
    let s = (0..100)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            Some(open()).filter(|s| !s.exports().is_empty())
        })
        .expect("the exports of the first run");
    std::thread::sleep(Duration::from_millis(300));
    let there = s.exports();
    assert_eq!(there.iter().map(|j| (j.name.as_str(), j.held, j.state)).collect::<Vec<_>>(), [("two.mkv", Some(Held::New), ExportState::Paused), ("three.mkv", None, ExportState::Done)]);
    assert!(!room.dir.join("two.mkv").exists());
    s.resume_export(there[0].id).unwrap();
    over(&s, there[0].id);
    assert_eq!(pictures(&room.dir.join("two.mkv")).len(), 50);
}

/// The program ends during an export. Asked for again, the same film goes on, and another one hears which job has the file.
#[test]
fn an_export_left_by_a_closed_program_gives_its_file_back() {
    use vv_engine::Held;
    let room = Room::new();
    let p = movie(&room);
    let home = room.dir.join("left");
    let open = || {
        let s = Session::new(Folders::inside(&home));
        s.set_auto_analyse(false);
        s
    };
    let ask = |p: &Arc<Project>| request(p, room.dir.join("film.mkv"), Some(VideoCodec::Ffv1), None);
    let s = open();
    s.export_project(p.clone(), ask(&p)).unwrap();
    until("some frames", 120, || s.exports()[0].frame > 200);
    drop(s);
    let s = (0..200)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            Some(open()).filter(|s| !s.exports().is_empty())
        })
        .expect("the export of the first run");
    let left = s.exports()[0].clone();
    assert_eq!((left.held, left.state), (Some(Held::Left), ExportState::Paused));
    // Another film, or other settings, to the same file.
    let q = change(&p, 0, |s| on_clip(s, 101, |c| c.duration -= 5));
    let mut coarse = ask(&p);
    coarse.settings.quality += 9;
    for r in [s.export_project(q.clone(), ask(&q)), s.export_project(p.clone(), coarse)] {
        let e = r.unwrap_err();
        assert!(e.contains(&format!("'film.mkv' is paused since the program was closed (job {})", left.id)) && e.contains("Resume or cancel it first"), "{e}");
    }
    assert_eq!(s.exports()[0].state, ExportState::Paused);
    // Read from a file again, as after a restart.
    let p: Arc<Project> = Arc::new(serde_json::from_slice(&serde_json::to_vec(&*p).unwrap()).unwrap());
    assert_eq!(s.export_project(p.clone(), ask(&p)), Ok(left.id));
    let (_, parts) = over(&s, left.id);
    assert_eq!((s.exports().len(), parts.kept + parts.made), (1, parts.all));
    assert_eq!(pictures(&room.dir.join("film.mkv")).len() as i64, left.frames);
}
