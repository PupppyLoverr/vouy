//! Project files that are written badly, damaged, made to do harm, or come from another version.

use std::path::{Path, PathBuf};
use std::process::{Command as Program, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use vv_core::edit::*;
use vv_core::persist::{self, Autosave, load, save, write_atomic};
use vv_core::query::problems;
use vv_core::*;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("vv-files-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn media(name: &str, duration: f64) -> Command {
    let info = MediaInfo { duration, width: 1920, height: 1080, has_video: true, has_audio: true, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": name, "path": format!("/media/{name}"), "kind": "video", "info": info });
    Command::AddMedia { item: serde_json::from_value(item).unwrap() }
}

fn place(media: Id, start: i64, seconds: f64) -> Command {
    Command::AddMediaClip { media, video_track: None, audio_track: None, start, src_in: 0.0, src_out: Some(seconds), placement: Placement::Overwrite }
}

/// Two linked clips, a title, an effect with a mask, keyframes, a marker and a transition.
fn sample() -> (Editor, Id, Id) {
    let mut e = Editor::new(Project::new("Sample"));
    let m = e.apply(media("a.mp4", 20.0)).unwrap().first();
    let v = e.apply(place(m, 0, 4.0)).unwrap().first();
    let s = e.project().active_sequence;
    e.apply(place(m, 120, 3.0)).unwrap();
    let mask = e.apply(Command::AddMask { clip: v, shape: MaskShape::Ellipse, params: Default::default(), patch: Default::default() }).unwrap().first();
    let fx = e.apply(Command::AddEffect { target: Target::Clip { id: v }, kind: "gaussian_blur".into(), params: Default::default(), index: None }).unwrap().first();
    e.apply(Command::SetEffectMasks { effect: fx, masks: vec![mask] }).unwrap();
    for (f, x) in [(0, 0.1), (30, 12.0)] {
        e.apply(Command::SetKey { clip: v, path: format!("fx.{fx}.radius"), frame: f, value: x.into(), ease: None }).unwrap();
    }
    e.apply(Command::AddMarker { sequence: s, frame: 9, name: "m".into(), note: String::new(), color: 1, duration: 0 }).unwrap();
    let track = e.project().find_clip(v).unwrap().1.id;
    e.apply(Command::AddTransition { track, kind: "cross_dissolve".into(), left: Some(v), right: None, duration: 10, align: Align::Center, ease: None, params: Default::default() }).unwrap();
    (e, v, fx)
}

/// Saves, opens again and compares.
fn same_again(e: &Editor) {
    let d = Dir::new();
    save(e.project(), &d.at("p.vvproj")).unwrap();
    assert_eq!(load(&d.at("p.vvproj")).unwrap(), **e.project());
}

#[test]
fn a_cut_clip_with_effects_can_be_opened_again() {
    let (mut e, v, fx) = sample();
    let s = e.project().active_sequence;
    let right = e.apply(Command::Split { sequence: s, frame: 60, ids: vec![v] }).unwrap().first();
    assert_eq!(problems(e.project()), Vec::<String>::new());
    same_again(&e);
    let get = |e: &Editor, id| e.project().find_clip(id).unwrap().2.clone();
    let c = get(&e, right);
    assert_ne!(c.effects[0].id, fx);
    assert_eq!(c.effects[0].masks, [c.masks[0].id], "the effect still knows its mask");
    e.apply(Command::RemoveEffect { effect: c.effects[0].id }).unwrap();
    assert_eq!((get(&e, v).effects.len(), get(&e, right).effects.len()), (1, 0), "only the right half changes");
    // The other way a clip is cut in two: something is put in its middle.
    e.undo();
    let t = Box::new(NewClip { duration: Some(5), ..NewClip::new(Content::Generator { kind: "title".into() }, 20) });
    let track = e.project().find_clip(v).unwrap().1.id;
    e.apply(Command::AddClip { track, clip: t, placement: Placement::Overwrite }).unwrap();
    assert_eq!(problems(e.project()), Vec::<String>::new());
    same_again(&e);
}

#[test]
fn projects_of_earlier_versions_with_doubled_ids_open() {
    let (mut e, v, fx) = sample();
    let s = e.project().active_sequence;
    let right = e.apply(Command::Split { sequence: s, frame: 60, ids: vec![v] }).unwrap().first();
    let mut p = (**e.project()).clone();
    let c = p.sequences[0].clone();
    let old = c.find_clip(v).unwrap().1.clone();
    for t in &mut Arc::make_mut(&mut p.sequences[0]).tracks {
        for c in Arc::make_mut(t).clips.iter_mut().filter(|c| c.id == right) {
            let c = Arc::make_mut(c);
            (c.effects, c.masks) = (old.effects.clone(), old.masks.clone());
            c.parent = Some(9999);
        }
    }
    let d = Dir::new();
    std::fs::write(d.at("old.vvproj"), serde_json::to_vec(&p).unwrap()).unwrap();
    let q = load(&d.at("old.vvproj")).unwrap();
    assert_eq!(problems(&q), Vec::<String>::new());
    let c = q.find_clip(right).unwrap().2;
    assert!(c.effects[0].id != fx && c.effects[0].masks == [c.masks[0].id] && c.parent.is_none());
}

#[test]
fn clips_that_read_past_their_source_do_not_lock_the_project() {
    // The nested sequence gets shorter than the clip that shows it.
    let (mut e, v, _) = sample();
    let inner = e.apply(Command::Nest { ids: vec![v], name: "In".into(), title: false }).unwrap().created[0];
    let clip = e.project().sequence(inner).unwrap().clips().next().unwrap().1.id;
    e.apply(Command::Trim { id: clip, edge: Edge::End, to: 10, ripple: false, linked: true }).unwrap();
    same_again(&e);
    // The file is replaced by a shorter one.
    let (mut e, _, _) = sample();
    let m = e.project().media[0].clone();
    let info = MediaInfo { duration: 1.0, ..m.info.clone() };
    e.amend(&Command::UpdateMedia { id: m.id, patch: Box::new(MediaPatch { info: Some(info), ..Default::default() }) }).unwrap();
    same_again(&e);
    // One frame is the shortest a clip can be.
    let (mut e, v, _) = sample();
    e.apply(Command::SetSpeed { id: v, speed: Speed { rate: 100.0, ..Default::default() }, ripple: false, keep_length: false, linked: true }).unwrap();
    same_again(&e);
}

#[test]
fn every_setting_of_the_speed_is_kept() {
    let (mut e, v, _) = sample();
    e.apply(Command::SetSpeed { id: v, speed: Speed { fill: FrameFill::OpticalFlow, keep_pitch: false, ..Default::default() }, ripple: false, keep_length: false, linked: true }).unwrap();
    same_again(&e);
}

#[test]
fn numbers_come_back_to_the_last_digit() {
    let mut e = Editor::new(Project::new("Numbers"));
    let track = e.project().active().tracks[0].id;
    let mut x = 0.123_456_789f64;
    for i in 0..3000 {
        x = (x * 3.999_999).rem_euclid(1.0) * 0.999_9 + 1e-5;
        let c = NewClip { duration: Some(1), src_in: x / 7.0, ..NewClip::new(Content::Null, i) };
        e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap();
    }
    same_again(&e);
}

#[test]
fn a_value_that_cannot_be_written_keeps_the_old_file() {
    let d = Dir::new();
    let (e, v, _) = sample();
    save(e.project(), &d.at("p.vvproj")).unwrap();
    let mut p = (**e.project()).clone();
    for t in &mut Arc::make_mut(&mut p.sequences[0]).tracks {
        for c in Arc::make_mut(t).clips.iter_mut().filter(|c| c.id == v) {
            Arc::make_mut(c).src_in = f64::NAN;
        }
    }
    assert!(save(&p, &d.at("p.vvproj")).unwrap_err().to_string().contains("cannot be written"));
    assert_eq!(load(&d.at("p.vvproj")).unwrap(), **e.project());
}

#[test]
fn versions_are_told_apart() {
    let d = Dir::new();
    let (e, ..) = sample();
    let mut v = serde_json::to_value(&**e.project()).unwrap();
    for (n, newer) in [(serde_json::json!(3), true), (serde_json::json!(4_294_967_297u64), true), (serde_json::json!(u64::MAX), true), (serde_json::json!(-1), false), (serde_json::json!("1"), false)] {
        v["version"] = n.clone();
        std::fs::write(d.at("v.vvproj"), v.to_string()).unwrap();
        let said = load(&d.at("v.vvproj")).unwrap_err().to_string();
        assert_eq!(said.contains("newer version"), newer, "{n}: {said}");
        std::fs::write(d.at("s_000001.autosave"), serde_json::json!({ "original": null, "session": "s", "project": v }).to_string()).unwrap();
        let said = Autosave::recover(&d.at("s_000001.autosave")).unwrap_err().to_string();
        assert_eq!(said.contains("newer version"), newer, "{n}: {said}");
    }
}

#[test]
fn links_rights_and_read_only_files_are_respected() {
    let d = Dir::new();
    let (e, ..) = sample();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        std::fs::create_dir_all(d.at("real")).unwrap();
        save(&Project::new("Old"), &d.at("real/p.vvproj")).unwrap();
        std::fs::set_permissions(d.at("real/p.vvproj"), std::fs::Permissions::from_mode(0o600)).unwrap();
        symlink(d.at("real/p.vvproj"), d.at("link.vvproj")).unwrap();
        save(e.project(), &d.at("link.vvproj")).unwrap();
        assert!(d.at("link.vvproj").is_symlink());
        assert_eq!(load(&d.at("real/p.vvproj")).unwrap().name, "Sample");
        assert_eq!(std::fs::metadata(d.at("real/p.vvproj")).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let kept = d.at("kept.vvproj");
    save(&Project::new("Kept"), &kept).unwrap();
    let mut r = std::fs::metadata(&kept).unwrap().permissions();
    r.set_readonly(true);
    std::fs::set_permissions(&kept, r).unwrap();
    assert!(save(e.project(), &kept).unwrap_err().to_string().contains("read-only"));
    assert_eq!(load(&kept).unwrap().name, "Kept");
}

#[test]
fn two_writers_never_mix_their_files() {
    let d = Dir::new();
    let path = d.at("x.vvproj");
    std::thread::scope(|s| {
        for n in 0..4u8 {
            let path = &path;
            s.spawn(move || (0..60).for_each(|_| write_atomic(path, &vec![b'0' + n; 100_000 + n as usize]).unwrap()));
        }
        for _ in 0..200 {
            let Ok(data) = std::fs::read(&path) else { continue };
            assert!(data.iter().all(|b| *b == data[0]) && data.len() == 100_000 + (data[0] - b'0') as usize, "half a file of {} bytes", data.len());
        }
    });
    assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 1, "nothing is left over");
}

/// Not a test of its own: the program that the next one kills.
#[test]
#[ignore]
fn saves_until_it_is_killed() {
    let dir = PathBuf::from(std::env::var("VV_KILL_DIR").unwrap());
    let (mut e, ..) = sample();
    let copies = Autosave::new(dir.join("auto"), 3);
    let _open = copies.begin("k");
    for i in 0.. {
        e.apply(Command::SetNotes { notes: format!("{i} {}", "x".repeat(200_000)) }).unwrap();
        save(e.project(), &dir.join("p.vvproj")).unwrap();
        copies.write("k", e.project(), None).unwrap();
        std::fs::write(dir.join("ready"), "").unwrap();
    }
}

#[test]
fn a_killed_save_leaves_a_whole_file() {
    let d = Dir::new();
    let (mut newest, mut parts) = (0, 0);
    for round in 0..40u64 {
        let _ = std::fs::remove_file(d.at("ready"));
        let mut child = Program::new(std::env::current_exe().unwrap())
            .args(["--exact", "saves_until_it_is_killed", "--ignored"])
            .env("VV_KILL_DIR", &d.0)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let began = Instant::now();
        while !d.at("ready").exists() {
            assert!(began.elapsed() < Duration::from_secs(30), "the program never saved");
            std::thread::sleep(Duration::from_millis(1));
        }
        let copies = Autosave::new(d.at("auto"), 3);
        assert!(round > 0 || copies.leftovers().is_empty(), "an open session is not offered");
        std::thread::sleep(Duration::from_micros(round * 733 % 9000));
        child.kill().unwrap();
        child.wait().unwrap();
        let p = load(&d.at("p.vvproj")).unwrap();
        assert_eq!(p.name, "Sample");
        let left = copies.leftovers();
        assert_eq!(left.len(), 1);
        let (q, _) = Autosave::recover(&left[0].file).unwrap();
        newest = newest.max(q.notes.split(' ').next().unwrap().parse::<u64>().unwrap());
        parts += std::fs::read_dir(&d.0).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".tmp")).count();
    }
    println!("killed 40 times, up to {newest} saves each, {parts} times in the middle of a write");
}

/// Not a test of its own: the next one runs it with a limit on the size of files, which fails like a full disk.
#[test]
#[ignore]
fn saves_more_than_fits() {
    let dir = PathBuf::from(std::env::var("VV_KILL_DIR").unwrap());
    let mut big = Project::new("Big");
    big.notes = "x".repeat(1_000_000);
    save(&big, &dir.join("p.vvproj")).unwrap_err();
    Autosave::new(dir.join("auto"), 3).write("k", &big, None).unwrap_err();
}

#[test]
#[cfg(unix)]
fn a_full_disk_keeps_the_old_file() {
    let d = Dir::new();
    let small = Project::new("Small");
    save(&small, &d.at("p.vvproj")).unwrap();
    let copies = Autosave::new(d.at("auto"), 3);
    copies.write("k", &small, None).unwrap();
    let done = Program::new("sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 200; exec \"$0\" --exact saves_more_than_fits --ignored"])
        .arg(std::env::current_exe().unwrap())
        .env("VV_KILL_DIR", &d.0)
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(done.success());
    assert_eq!(load(&d.at("p.vvproj")).unwrap(), small);
    assert_eq!(copies.leftovers().len(), 1);
    assert_eq!(copies.leftovers()[0].project_name, "Small");
    assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 2, "nothing half written is left");
}

#[test]
fn odd_files_are_refused_quickly() {
    let d = Dir::new();
    let (e, v, _) = sample();
    let good = serde_json::to_value(&**e.project()).unwrap();
    let mut cases: Vec<(&str, Vec<u8>)> = vec![
        ("nothing", vec![]),
        ("zeros", vec![0; 5000]),
        ("a list", b"[]".to_vec()),
        ("deep lists", [b"{\"version\":1,\"name\":".to_vec(), vec![b'['; 400_000]].concat()),
        ("deep in a part nobody reads", [b"{\"version\":1,\"zzz\":".to_vec(), vec![b'['; 400_000], vec![b']'; 400_000], b"}".to_vec()].concat()),
        ("no sequences", serde_json::json!({ "version": 1, "name": "", "next_id": 1, "media": [], "sequences": [], "active_sequence": 0 }).to_string().into_bytes()),
    ];
    let mut change = |name: &'static str, f: &dyn Fn(&mut serde_json::Value)| {
        let mut v = good.clone();
        f(&mut v);
        assert_ne!(v, good, "{name} changes nothing");
        cases.push((name, v.to_string().into_bytes()));
    };
    let track = |v: &mut serde_json::Value| v["sequences"][0]["tracks"].as_array().unwrap().iter().position(|t| !t["clips"].as_array().unwrap().is_empty()).unwrap();
    change("a clip without end", &|v| {
        let t = track(v);
        v["sequences"][0]["tracks"][t]["clips"][0]["duration"] = i64::MAX.into();
        v["sequences"][0]["tracks"][t]["clips"][0]["start"] = i64::MAX.into();
        v["sequences"][0]["tracks"][t]["clips"][0]["speed"] = serde_json::json!({ "ramp": { "keys": [{ "t": 0, "v": 1 }] } });
    });
    change("a long clip with a speed curve", &|v| {
        let t = track(v);
        v["sequences"][0]["tracks"][t]["clips"][1]["duration"] = (1i64 << 44).into();
        v["sequences"][0]["tracks"][t]["clips"][1]["speed"] = serde_json::json!({ "ramp": { "keys": [{ "t": 0, "v": 1 }] } });
    });
    change("a day with a speed curve", &|v| {
        let t = track(v);
        v["sequences"][0]["tracks"][t]["clips"][1]["duration"] = (24i64 * 3600 * 240).into();
        v["sequences"][0]["tracks"][t]["clips"][1]["speed"] = serde_json::json!({ "ramp": { "keys": [{ "t": 0, "v": 1 }] } });
    });
    change("no frame rate", &|v| v["sequences"][0]["settings"]["rate"] = serde_json::json!({ "num": 0, "den": 0 }));
    change("a picture without end", &|v| v["sequences"][0]["settings"]["width"] = u32::MAX.into());
    change("no speed", &|v| {
        let t = track(v);
        v["sequences"][0]["tracks"][t]["clips"][0]["speed"] = serde_json::json!({ "rate": 0 });
    });
    change("a clip that follows itself", &|v| {
        let t = track(v);
        let id = v["sequences"][0]["tracks"][t]["clips"][1]["id"].clone();
        let first = v["sequences"][0]["tracks"][t]["clips"][0]["id"].clone();
        v["sequences"][0]["tracks"][t]["clips"][0]["parent"] = id;
        v["sequences"][0]["tracks"][t]["clips"][1]["parent"] = first;
    });
    change("a sequence in itself", &|v| {
        let t = track(v);
        v["sequences"][0]["tracks"][t]["clips"][0]["content"] = serde_json::json!({ "type": "sequence", "sequence": v["sequences"][0]["id"] });
    });
    change("ids at the end of all numbers", &|v| v["next_id"] = u64::MAX.into());
    change("ids that were given twice", &|v| v["next_id"] = 3.into());
    change("a clip without its media", &|v| v["media"] = serde_json::json!([]));
    for (name, data) in cases {
        std::fs::write(d.at("odd.vvproj"), &data).unwrap();
        let began = Instant::now();
        let r = load(&d.at("odd.vvproj"));
        assert!(began.elapsed() < Duration::from_secs(2), "{name} took {:?}", began.elapsed());
        let said = r.expect_err(name).to_string();
        assert!(said.contains("odd.vvproj") && said.len() < 400, "{name}: {said}");
        std::fs::write(d.at("odd_000001.autosave"), [b"{\"original\":null,\"session\":\"odd\",\"project\":".to_vec(), data, b"}".to_vec()].concat()).unwrap();
        assert!(Autosave::recover(&d.at("odd_000001.autosave")).is_err(), "{name} as a copy");
        Autosave::new(&d.0, 5).leftovers();
    }
    assert!(load(&d.0).is_err(), "a folder");
    #[cfg(unix)]
    assert!(load(Path::new("/dev/zero")).unwrap_err().to_string().contains("not a file"));
    assert!(e.project().find_clip(v).is_some());
}

/// A sequence that holds the next one twice, forty deep. Counting every way through it would take for ever.
#[test]
fn deep_nesting_does_not_hang() {
    let mut e = Editor::new(Project::new("Deep"));
    let mut last = e.project().active_sequence;
    let null = |start| Box::new(NewClip { duration: Some(3), ..NewClip::new(Content::Null, start) });
    let track = |e: &Editor, s: Id| e.project().sequence(s).unwrap().tracks[0].id;
    e.apply(Command::AddClip { track: track(&e, last), clip: null(0), placement: Placement::Append }).unwrap();
    let began = Instant::now();
    for i in 0..40 {
        let s = e.apply(Command::AddSequence { name: format!("s{i}"), settings: None }).unwrap().first();
        for start in [0, 3] {
            let clip = Box::new(NewClip { duration: Some(3), ..NewClip::new(Content::Sequence { sequence: last }, start) });
            e.apply(Command::AddClip { track: track(&e, s), clip, placement: Placement::Append }).unwrap();
        }
        last = s;
    }
    same_again(&e);
    assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
}

/// Thousands of damaged files: an error or a usable project, never a panic and never a long wait.
#[test]
fn damaged_files_never_panic() {
    let d = Dir::new();
    let (e, ..) = sample();
    let good = serde_json::to_vec(&**e.project()).unwrap();
    let mut s = 0x1357_9bdf_2468u64;
    let mut dice = move |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % n.max(1) as u64) as usize
    };
    let odd = ["-1", "0", "9223372036854775807", "-9223372036854775808", "18446744073709551615", "1e308", "-1e308", "1e-300", "null", "[]", "{}", "\"\"", "true", "0.1", "4294967296"];
    let (mut opened, mut refused) = (0, 0);
    let rounds = std::env::var("ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    for round in 0..rounds {
        let mut data = good.clone();
        for _ in 0..1 + dice(3) {
            let at = dice(data.len());
            match dice(5) {
                0 => data[at] ^= 1 << dice(8),
                1 => data.truncate(at.max(1)),
                2 => _ = data.drain(at..(at + dice(300)).min(data.len())),
                // A number becomes another one.
                _ => {
                    let Some(from) = (at..data.len()).find(|i| data[*i].is_ascii_digit() && b":[,-".contains(&data[i.saturating_sub(1)])) else { continue };
                    let to = (from..data.len()).find(|i| !b"0123456789.eE+-".contains(&data[*i])).unwrap_or(data.len());
                    data.splice(from..to, odd[dice(odd.len())].bytes());
                }
            }
        }
        std::fs::write(d.at("bad.vvproj"), &data).unwrap();
        let began = Instant::now();
        let r = std::panic::catch_unwind(|| {
            let p = load(&d.at("bad.vvproj")).ok()?;
            problems(&p);
            let mut e = Editor::new(p);
            let s = e.project().active_sequence;
            let _ = e.apply(Command::Split { sequence: s, frame: 50, ids: vec![] });
            let _ = e.apply(Command::InsertSpace { sequence: s, at: 20, frames: 10 });
            let _ = e.apply(Command::DuplicateSequence { id: s, name: None });
            save(e.project(), &d.at("again.vvproj")).unwrap();
            assert_eq!(load(&d.at("again.vvproj")).unwrap(), **e.project());
            Some(())
        });
        let kept = || String::from_utf8_lossy(&data).into_owned();
        assert!(began.elapsed() < Duration::from_secs(3), "round {round} took {:?}\n{}", began.elapsed(), kept());
        match r {
            Ok(Some(())) => opened += 1,
            Ok(None) => refused += 1,
            Err(_) => panic!("round {round} panicked\n{}", kept()),
        }
    }
    println!("{refused} refused, {opened} still usable");
}

#[test]
fn a_copy_with_a_strange_origin_is_still_written() {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let d = Dir::new();
        let odd = Path::new(std::ffi::OsStr::from_bytes(b"/films/caf\xe9.vvproj"));
        let auto = Autosave::new(d.at("auto"), 3);
        auto.write("s", &Project::new("Kept"), Some(odd)).unwrap();
        assert_eq!(auto.leftovers()[0].project_name, "Kept");
    }
    let _ = persist::EXTENSION;
}

/// A project file that was moved finds the media beside it first, and then where it was before.
#[test]
fn a_moved_project_finds_its_media() {
    let d = Dir::new();
    let (old, new) = (d.at("old"), d.at("new/deeper"));
    std::fs::create_dir_all(old.join("clips")).unwrap();
    std::fs::create_dir_all(new.join("clips")).unwrap();
    std::fs::write(old.join("clips/a.mp4"), "a").unwrap();
    let full = std::fs::canonicalize(old.join("clips/a.mp4")).unwrap().display().to_string();
    let Command::AddMedia { mut item } = media("a.mp4", 4.0) else { unreachable!() };
    item.path = full.clone();
    let mut e = Editor::new(Project::new("Moved"));
    e.apply(Command::AddMedia { item }).unwrap();
    save(e.project(), &old.join("film.vvproj")).unwrap();
    std::fs::copy(old.join("film.vvproj"), new.join("film.vvproj")).unwrap();
    let path = |f: &Path| load(f).unwrap().media[0].path.clone();
    assert_eq!(path(&old.join("film.vvproj")), full);
    assert_eq!(path(&new.join("film.vvproj")), full);
    // With its media beside it, the copy uses those.
    std::fs::write(new.join("clips/a.mp4"), "a").unwrap();
    assert_eq!(path(&new.join("film.vvproj")), std::fs::canonicalize(new.join("clips/a.mp4")).unwrap().display().to_string());
}

#[test]
fn who_locked_a_track_is_kept_and_older_versions_still_read_the_file() {
    let dir = Dir::new();
    let (mut e, _, _) = sample();
    let track = e.project().active().tracks[0].id;
    let lock = Command::UpdateTrack { id: track, patch: TrackPatch { locked: Some(true), ..Default::default() } };
    e.apply(lock.clone()).unwrap();
    save(e.project(), &dir.at("person.vvproj")).unwrap();
    assert!(!std::fs::read_to_string(dir.at("person.vvproj")).unwrap().contains("locked_by"), "nothing new in a file without agent locks");
    e.undo();
    e.set_author("Scout");
    e.apply(lock).unwrap();
    save(e.project(), &dir.at("agent.vvproj")).unwrap();
    let text = std::fs::read_to_string(dir.at("agent.vvproj")).unwrap();
    assert!(text.contains("\"locked_by\": \"Scout\"") && text.contains("\"locked\": true"), "an added field next to the old one");
    let back = load(&dir.at("agent.vvproj")).unwrap();
    assert_eq!(back.active().tracks[0].locked_by, "Scout");
    assert_eq!(load(&dir.at("person.vvproj")).unwrap().active().tracks[0].locked_by, "");
    assert_eq!(back.version, FORMAT_VERSION, "the format number is the same, so the old version opens it");
}
