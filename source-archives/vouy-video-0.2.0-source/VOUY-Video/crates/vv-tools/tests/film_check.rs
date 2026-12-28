//! film_check on small films with planted faults: it has to look at the frames and listen at the cuts, not only read the timeline.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_connect::permissions::{Policy, Rule, Scope};
use vv_engine::Folders;
use vv_mcp::CallContext;
use vv_tools::App;

struct Room {
    dir: PathBuf,
    app: Arc<App>,
}

impl Room {
    /// A film of 24 frames a second with nothing in it.
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-film-check-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), false).unwrap();
        let mut policy = Policy { folders: vec![dir.join("work")], ..Default::default() };
        policy.rules.insert(Scope::Files, Rule::Allow);
        app.approvals.set_policy(policy);
        let room = Room { dir, app };
        room.call("project_create", json!({ "name": "Check", "width": 320, "height": 180, "fps": 24 }));
        room
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        let r = self.app.call("tester", tool, &a, &CallContext::detached());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    /// Ids of the tracks of one kind, from the bottom.
    fn tracks(&self, kind: &str) -> Vec<Value> {
        let t = self.call("timeline_get", json!({}));
        t["tracks"].as_array().unwrap().iter().filter(|t| t["kind"] == kind).map(|t| t["id"].clone()).collect()
    }

    /// A shot: a picture of two colours. Times are in frames.
    fn shot(&self, name: &str, track: &Value, start: i64, frames: i64, colors: [&str; 2]) -> Value {
        let clip = json!({ "generator": "gradient", "name": name, "track": track, "start": format!("{start}f"), "duration": format!("{frames}f"), "params": { "color": colors[0], "color2": colors[1] } });
        self.call("clip_add", json!({ "clips": [clip] }))["clips"][0]["id"].clone()
    }

    /// A tone as a sound file in the project. `turn` is where in its wave it starts: 0 at rest, 0.25 at the top.
    fn tone(&self, name: &str, hertz: f32, level: f32, seconds: f32, turn: f32) -> Value {
        let n = (seconds * 48000.0) as u32;
        let mut wav: Vec<u8> = vec![];
        wav.extend(b"RIFF");
        wav.extend((36 + n * 2).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1u16.to_le_bytes(), 1u16.to_le_bytes()].concat());
        wav.extend([48000u32.to_le_bytes(), 96000u32.to_le_bytes()].concat());
        wav.extend([2u16.to_le_bytes(), 16u16.to_le_bytes()].concat());
        wav.extend(b"data");
        wav.extend((n * 2).to_le_bytes());
        for i in 0..n {
            let v = level * ((i as f32 / 48000.0 * hertz + turn) * std::f32::consts::TAU).sin();
            wav.extend(((v * 32767.0) as i16).to_le_bytes());
        }
        let path = self.dir.join("work").join(name);
        std::fs::write(&path, wav).unwrap();
        self.call("media_import", json!({ "paths": [path.to_string_lossy()] }))["added"][0]["id"].clone()
    }

    fn check(&self, a: Value) -> Value {
        self.call("film_check", a)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn kinds(v: &Value) -> Vec<(String, f64)> {
    v["issues"].as_array().unwrap().iter().map(|i| (i["kind"].as_str().unwrap().to_string(), i["time"].as_f64().unwrap())).collect()
}

fn of<'a>(v: &'a Value, kind: &str) -> Vec<&'a Value> {
    v["issues"].as_array().unwrap().iter().filter(|i| i["kind"] == kind).collect()
}

#[test]
fn a_black_frame_between_shots_is_found_under_bars_and_gone_after_a_trim() {
    let room = Room::new();
    let v = room.tracks("video");
    // Shots lie on two tracks in turn. The second starts one frame late. Bars lie over the whole film, as in a wide film.
    let sea = room.shot("Sea", &v[0], 0, 48, ["#2060a0", "#a0d0f0"]);
    room.shot("Waves", &v[1], 49, 48, ["#f0c060", "#803020"]);
    room.shot("Otters", &v[0], 97, 48, ["#40a060", "#e0f0c0"]);
    let bar = |y: i64| json!({ "generator": "rectangle", "name": "Bar", "start": 0, "duration": "145f", "params": { "color": "#000000", "size": [320, 24] }, "transform": { "position": [0, y] } });
    room.call("clip_add", json!({ "clips": [bar(-78)] }));
    room.call("clip_add", json!({ "clips": [bar(78)] }));

    let got = room.check(json!({}));
    let black = of(&got, "black");
    assert_eq!(black.len(), 1, "{got:#}");
    assert_eq!((black[0]["time"].as_f64(), black[0]["serious"].as_bool(), black[0]["frames"].as_i64()), (Some(2.0), Some(true), Some(1)), "{got:#}");
    let message = black[0]["message"].as_str().unwrap();
    assert!(message.contains("1 black frame at 0:02.000: 'Sea' ends 1 frame before 'Waves' starts."), "{message}");
    // The timeline alone does not show it: something lies on every frame. So no other picture fault is listed.
    assert!(kinds(&got).iter().all(|(k, _)| !matches!(k.as_str(), "gap" | "flash_frame")), "{got:#}");

    // It says how much it looked at.
    let w = &got["watched"];
    assert_eq!((w["frames_in_film"].as_i64(), w["cuts"].as_i64(), w["cuts_in_film"].as_i64()), (Some(145), Some(3), Some(3)), "{w:#}");
    assert!(w["frames"].as_i64().unwrap() < 40, "{w:#}");
    assert!(w["not_looked_at"][0].as_str().unwrap().contains("of 145 frames"), "{w:#}");

    // The program's own trim closes the hole.
    room.call("clip_trim", json!({ "clip": sea, "edge": "end", "to": "49f" }));
    let got = room.check(json!({}));
    assert!(of(&got, "black").is_empty() && of(&got, "flash_frame").is_empty() && of(&got, "gap").is_empty(), "{got:#}");
}

#[test]
fn one_frame_of_the_wrong_picture_is_found_under_a_title() {
    let room = Room::new();
    let v = room.tracks("video");
    // The plate shows through a hole of one frame between two shots, while a title stands over all of it.
    room.shot("Plate", &v[0], 0, 97, ["#101010", "#f0f0f0"]);
    room.shot("Sea", &v[1], 0, 48, ["#2060a0", "#a0d0f0"]);
    room.shot("Waves", &v[1], 49, 48, ["#f0c060", "#803020"]);
    room.call("clip_add", json!({ "clips": [{ "generator": "title", "start": 0, "duration": "97f", "params": { "text": "Light", "size": 40 } }] }));
    let got = room.check(json!({}));
    let flash = of(&got, "flash_frame");
    assert_eq!(flash.len(), 1, "{got:#}");
    assert_eq!((flash[0]["time"].as_f64(), flash[0]["serious"].as_bool()), (Some(2.0), Some(true)), "{got:#}");
    assert!(flash[0]["message"].as_str().unwrap().contains("'Sea' ends 1 frame before 'Waves' starts"), "{got:#}");
}

#[test]
fn sound_that_stops_dead_or_clicks_at_a_cut_is_heard() {
    let room = Room::new();
    let v = room.tracks("video");
    room.shot("Sea", &v[0], 0, 96, ["#2060a0", "#a0d0f0"]);
    let tone = room.tone("tone.wav", 220.0, 0.5, 4.0, 0.0);
    let made = room.call("clip_add", json!({ "clips": [{ "media": tone, "start": 0, "name": "Tone" }] }));
    let clip = made["clips"][0]["id"].clone();
    // Whole, the tone runs into the end of the film at full level. That is said, and it is not called a fault at a cut.
    let got = room.check(json!({}));
    let end = of(&got, "sound_drop");
    assert_eq!(end.len(), 1, "{got:#}");
    assert_eq!((end[0]["time"].as_f64(), end[0]["serious"].as_bool()), (Some(4.0), Some(false)), "{got:#}");
    assert!(end[0]["message"].as_str().unwrap().contains("The film ends at 0:04.000 while the sound is still at about -9 dB"), "{got:#}");
    assert!(of(&got, "click").is_empty(), "{got:#}");
    assert_eq!(got["watched"]["sound_cuts_in_film"], 0, "{got:#}");
    // With a fade out of a quarter of a second there is nothing to say.
    room.call("sound_level", json!({ "clips": [clip], "fade_out": 0.25 }));
    let got = room.check(json!({}));
    assert!(of(&got, "sound_drop").is_empty() && of(&got, "click").is_empty(), "{got:#}");
    room.call("sound_level", json!({ "clips": [clip], "fade_out": 0 }));

    // Cut at frame 49 the wave is near its top, and silence follows.
    room.call("clip_trim", json!({ "clip": clip, "edge": "end", "to": "49f" }));
    let got = room.check(json!({}));
    let drop = of(&got, "sound_drop");
    assert_eq!(drop.len(), 1, "{got:#}");
    assert_eq!((drop[0]["time"].as_f64(), drop[0]["serious"].as_bool()), (Some(2.042), Some(true)), "{got:#}");
    assert!(drop[0]["message"].as_str().unwrap().contains("stops dead at 0:02.042, where 'Tone' ends"), "{got:#}");
    assert_eq!((got["watched"]["sound_cuts"].as_i64(), got["watched"]["sound_cuts_in_film"].as_i64()), (Some(1), Some(1)), "{got:#}");

    // With a quiet bed under it there is no silence, and the mixer rounds the end of a clip off, so nothing is said.
    let bed = room.tone("bed.wav", 90.0, 0.03, 4.0, 0.0);
    let a = room.tracks("audio");
    let made = room.call("clip_add", json!({ "clips": [{ "media": bed, "start": 0, "name": "Bed", "audio_track": a[1] }] }));
    room.call("sound_level", json!({ "clips": [made["clips"][0]["id"]], "fade_out": 0.25 }));
    let got = room.check(json!({}));
    assert!(of(&got, "sound_drop").is_empty() && of(&got, "click").is_empty(), "{got:#}");

    // A file that begins at the top of its wave is played as it was recorded, and that clicks.
    let hit = room.tone("hit.wav", 220.0, 0.5, 1.0, 0.25);
    room.call("clip_add", json!({ "clips": [{ "media": hit, "start": "60f", "name": "Hit", "audio_track": a[0] }] }));
    let got = room.check(json!({}));
    let click = of(&got, "click");
    assert_eq!(click.len(), 1, "{got:#}");
    assert_eq!((click[0]["time"].as_f64(), click[0]["serious"].as_bool()), (Some(2.5), Some(true)), "{got:#}");
    assert!(click[0]["message"].as_str().unwrap().contains("clicks at 0:02.500, where 'Hit' starts in the middle of a wave"), "{got:#}");
}

#[test]
fn a_film_with_many_cuts_stays_within_its_frames_and_says_what_it_left_out() {
    let room = Room::new();
    let v = room.tracks("video");
    let colors = [["#2060a0", "#a0d0f0"], ["#f0c060", "#803020"], ["#40a060", "#e0f0c0"]];
    let clips: Vec<Value> = (0..60).map(|i| json!({ "generator": "gradient", "track": v[0], "start": format!("{}f", i * 12), "duration": "12f", "params": { "color": colors[i % 3][0], "color2": colors[i % 3][1] } })).collect();
    room.call("clip_add", json!({ "clips": clips }));
    let got = room.check(json!({ "frames": 40 }));
    let w = &got["watched"];
    assert!(w["frames"].as_i64().unwrap() <= 40, "{w:#}");
    assert_eq!(w["cuts_in_film"], 59, "{w:#}");
    assert!(w["cuts"].as_i64().unwrap() < 10, "{w:#}");
    let not: Vec<&str> = w["not_looked_at"].as_array().unwrap().iter().filter_map(|n| n.as_str()).collect();
    assert!(not.iter().any(|n| n.contains("of 59 cuts were not looked at")), "{w:#}");
    // With the usual room every cut is looked at, and clean cuts give no fault.
    let got = room.check(json!({}));
    assert_eq!((got["watched"]["cuts"].as_i64(), got["watched"]["step"].as_f64()), (Some(59), Some(1.0)), "{got:#}");
    assert!(kinds(&got).iter().all(|(k, _)| !matches!(k.as_str(), "black" | "flash_frame" | "repeated_frame" | "frozen" | "gap")), "{got:#}");
}

/// Shots given in seconds that meet in time have to meet in frames: 56.8 s and 10.1 s end where 66.9 s starts.
#[test]
fn shots_that_meet_in_seconds_leave_no_black_frame() {
    let room = Room::new();
    let v = room.tracks("video");
    let add = |name: &str, track: &Value, start: f64, duration: f64, colors: [&str; 2]| {
        let clip = json!({ "generator": "gradient", "name": name, "track": track, "start": start, "duration": duration, "params": { "color": colors[0], "color2": colors[1] } });
        room.call("clip_add", json!({ "clips": [clip] }))["clips"][0]["frames"].clone()
    };
    assert_eq!(add("Sea", &v[0], 0.0, 2.3, ["#2060a0", "#a0d0f0"]), json!([0, 55]));
    assert_eq!(add("Waves", &v[1], 2.3, 10.1, ["#f0c060", "#803020"]), json!([55, 298]));
    assert_eq!(add("Otters", &v[0], 12.4, 8.5, ["#40a060", "#e0f0c0"]), json!([298, 502]));
    let got = room.check(json!({}));
    assert!(of(&got, "black").is_empty() && of(&got, "flash_frame").is_empty(), "{got:#}");
}

/// The same hole of one frame, in a sequence that the film plays slowed down and backwards.
#[test]
fn a_hole_in_a_slowed_or_reversed_sequence_is_found() {
    for (speed, seconds) in [(json!({ "speed": 0.5, "ripple": false }), 4.0), (json!({ "reverse": true, "ripple": false }), 2.0)] {
        let room = Room::new();
        let film = room.call("project_state", json!({}))["active_sequence"].clone();
        let inner = room.call("sequence_create", json!({ "name": "Inner", "width": 320, "height": 180, "fps": 24 }))["id"].clone();
        let v = room.tracks("video");
        room.shot("Sea", &v[0], 0, 48, ["#2060a0", "#a0d0f0"]);
        room.shot("Waves", &v[1], 49, 47, ["#f0c060", "#803020"]);
        room.call("sequence_update", json!({ "sequence": film, "active": true }));
        let nest = room.call("clip_add", json!({ "sequence": film, "clips": [{ "nested_sequence": inner, "name": "Nest", "with": "picture", "start": 0 }] }))["clips"][0]["id"].clone();
        let mut a = speed.clone();
        a["clip"] = nest;
        room.call("clip_speed", a);
        let got = room.check(json!({ "sequence": film, "step": 20 }));
        let black = of(&got, "black");
        assert_eq!(black.len(), 1, "{speed}: {got:#}");
        assert!((black[0]["time"].as_f64().unwrap() - seconds).abs() < 0.09, "{speed}: {got:#}");
        assert!(black[0]["message"].as_str().unwrap().contains("inside 'Nest', 'Sea' ends 1 frame before 'Waves' starts."), "{speed}: {got:#}");
    }
}

#[test]
fn a_long_check_goes_on_as_a_job_and_the_same_call_gets_its_result() {
    let room = Room::new();
    let v = room.tracks("video");
    let clips: Vec<Value> = (0..40).map(|i| json!({ "generator": "gradient", "track": v[0], "start": format!("{}f", i * 24), "duration": "24f", "params": { "color": (["#2060a0", "#f0c060"][i % 2]), "color2": "#102030" } })).collect();
    let first = room.call("clip_add", json!({ "clips": clips }))["clips"][0]["id"].clone();
    let job = |id: &Value| room.call("job_status", json!({ "job": id }))["jobs"][0].clone();

    let got = room.check(json!({ "wait": false }));
    assert_eq!(got["state"], "running", "{got:#}");
    assert!(got["next"].as_str().unwrap().contains("Send the same call again"), "{got:#}");
    assert_eq!((job(&got["job"])["kind"].as_str(), job(&got["job"])["title"].as_str()), (Some("check"), Some("Check the film")));
    // The same call goes on with that job, and a third one begins another.
    let report = room.check(json!({}));
    assert_eq!((report["watched"]["cuts"].as_i64(), job(&got["job"])["state"].as_str()), (Some(39), Some("done")), "{report:#}");
    assert!(of(&report, "gap").is_empty(), "{report:#}");
    let again = room.check(json!({ "wait": false }));
    assert_ne!(again["job"], got["job"]);
    // The film changes meanwhile, so what was begun is of no use any more and the call checks the new film.
    room.call("clip_remove", json!({ "clips": [first] }));
    let report = room.check(json!({}));
    assert_eq!((of(&report, "gap").len(), of(&report, "gap")[0]["time"].as_f64()), (1, Some(0.0)), "{report:#}");
    assert!(matches!(job(&again["job"])["state"].as_str(), Some("cancelled" | "done")), "{:#}", job(&again["job"]));
    // The person waits to the end without a word about jobs.
    let r = room.app.call("user", "film_check", &json!({}), &CallContext::detached());
    assert!(r.structured.unwrap()["watched"].is_object());
}

/// One film for each fault, with nothing else wrong in it.
#[test]
fn each_planted_fault_is_named_and_a_clean_film_has_none() {
    let colors = [["#2060a0", "#a0d0f0"], ["#f0c060", "#803020"], ["#40a060", "#e0f0c0"]];
    let film = |room: &Room| -> Vec<Value> {
        let v = room.tracks("video");
        let shots = (0..3).map(|i| room.shot(["Sea", "Waves", "Otters"][i], &v[0], i as i64 * 48, 48, colors[i])).collect();
        let bed = room.tone("bed.wav", 220.0, 0.1, 6.0, 0.0);
        let made = room.call("clip_add", json!({ "clips": [{ "media": bed, "start": 0, "name": "Bed" }] }));
        room.call("sound_level", json!({ "clips": [made["clips"][0]["id"]], "fade_in": 0.2, "fade_out": 0.4 }));
        shots
    };
    let serious = |v: &Value| -> Vec<(String, f64)> { v["issues"].as_array().unwrap().iter().filter(|i| i["serious"] == true).map(|i| (i["kind"].as_str().unwrap().to_string(), i["time"].as_f64().unwrap())).collect() };
    let room = Room::new();
    film(&room);
    let clean = room.check(json!({}));
    assert!(serious(&clean).is_empty(), "{clean:#}");

    type Plant = fn(&Room, &[Value]);
    let faults: &[(&str, &str, f64, Plant)] = &[
        ("a shot is gone", "black", 2.0, |r, s| drop(r.call("clip_remove", json!({ "clips": [s[1]] })))),
        ("two frames are missing", "black", 2.0, |r, s| drop(r.call("clip_trim", json!({ "clip": s[1], "edge": "start", "to": "50f" })))),
        ("a shot of two frames", "flash_frame", 2.0, |r, s| {
            r.call("clip_split", json!({ "times": ["48f", "50f"] }));
            r.call("clip_update", json!({ "clips": [s[1]], "name": "Scrap" }));
            let v = r.tracks("video");
            r.shot("Scrap", &v[1], 48, 2, ["#ffffff", "#ffffff"]);
        }),
        ("the picture ends before the sound", "gap", 4.0, |r, s| drop(r.call("clip_remove", json!({ "clips": [s[2]] })))),
        ("a file is lost", "missing_media", 1.0, |r, _| {
            let hit = r.tone("hit.wav", 440.0, 0.1, 1.0, 0.0);
            r.call("clip_add", json!({ "clips": [{ "media": hit, "start": 1, "name": "Hit" }] }));
            std::fs::remove_file(r.dir.join("work/hit.wav")).unwrap();
        }),
        ("the sound drops out", "sound_drop", 3.0, |r, _| {
            let v = r.call("timeline_get", json!({}));
            let bed = v["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).find(|c| c["name"] == "Bed").unwrap()["id"].clone();
            let cut = r.call("clip_split", json!({ "clips": [bed], "times": [3, 3.5] }));
            let v = r.call("timeline_get", json!({}));
            let middle = v["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).find(|c| c["name"] == "Bed" && c["start"] == 3.0).unwrap_or_else(|| panic!("{cut}"))["id"].clone();
            r.call("clip_remove", json!({ "clips": [middle] }));
        }),
    ];
    let mut missed = vec![];
    for (what, kind, time, plant) in faults {
        let room = Room::new();
        let shots = film(&room);
        plant(&room, &shots);
        let got = room.check(json!({}));
        if !got["issues"].as_array().unwrap().iter().any(|i| i["kind"] == *kind && (i["time"].as_f64().unwrap() - time).abs() < 0.05) {
            missed.push(format!("{what}: {kind} at {time} s is not in {:#}", got["issues"]));
        }
    }
    assert!(missed.is_empty(), "{}", missed.join("\n"));
    // Words that are gone before they are read, and sound over the top.
    let room = Room::new();
    film(&room);
    room.call("captions_make", json!({ "lines": [{ "start": 1, "end": 1.5, "text": "This line has far too many words for the half second in which it is shown" }] }));
    let loud = room.tone("loud.wav", 330.0, 0.99, 3.0, 0.0);
    let made = room.call("clip_add", json!({ "clips": [{ "media": loud, "start": 1, "name": "Loud" }] }));
    room.call("sound_level", json!({ "clips": [made["clips"][0]["id"]], "volume": 9, "fade_in": 0.2, "fade_out": 0.2 }));
    let got = room.check(json!({}));
    let all: Vec<&str> = got["issues"].as_array().unwrap().iter().filter_map(|i| i["kind"].as_str()).collect();
    assert!(all.iter().any(|k| k.contains("caption")) && all.iter().any(|k| k.contains("clip") || k.contains("loud") || k.contains("peak")), "{got:#}");
}

/// A photo whose file holds black bars, in a film between photos without any.
#[test]
fn bars_inside_a_file_are_found_and_bars_of_a_clip_are_not_blamed_on_it() {
    let room = Room::new();
    let v = room.tracks("video");
    let photo = |name: &str, bars: usize, seed: usize| {
        let f = vv_frame::Frame::from_fn(640, 360, |x, y| {
            if x < bars || x >= 640 - bars {
                return [0.0, 0.0, 0.0, 1.0];
            }
            let n = ((x / 80 * 7 + y / 60 * 13 + seed) * 37 % 100) as f32 / 100.0;
            [0.2 + 0.7 * n, 0.8 - 0.5 * n, 0.3 + 0.4 * n, 1.0]
        });
        let path = room.dir.join("work").join(name);
        vv_media::write_image(&path, &f).unwrap();
        room.call("media_import", json!({ "paths": [path.to_string_lossy()] }))["added"][0]["id"].clone()
    };
    let (open, boxed, after) = (photo("open.png", 0, 1), photo("boxed.png", 80, 5), photo("after.png", 0, 9));
    for (i, m) in [open, boxed, after].iter().enumerate() {
        room.call("clip_add", json!({ "clips": [{ "media": m, "track": v[0], "start": i as f64 * 3.0, "duration": 3.0 }] }));
    }
    let got = room.check(json!({}));
    let bars = of(&got, "bars");
    assert_eq!(bars.len(), 1, "{got:#}");
    assert_eq!((bars[0]["time"].as_f64(), bars[0]["serious"].as_bool()), (Some(3.0), Some(true)), "{got:#}");
    let message = bars[0]["message"].as_str().unwrap();
    assert!(message.contains("'boxed.png' has black bars of its own left and right. They cover 25% of the frame at 0:03.000. Enlarge the clip by 34%"), "{message}");
    // Enlarged as it says, the bars are gone.
    let t = room.call("timeline_get", json!({}));
    let clip = t["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().cloned().unwrap_or_default()).find(|c| c["start"].as_f64() == Some(3.0)).unwrap()["id"].clone();
    room.call("param_set", json!({ "clips": [clip], "values": { "transform.scale": [134, 134] } }));
    assert!(of(&room.check(json!({})), "bars").is_empty());
}

#[test]
fn pale_words_on_a_bright_picture_are_found_and_a_box_helps() {
    let room = Room::new();
    let v = room.tracks("video");
    room.shot("Snow", &v[0], 0, 72, ["#f4f4f6", "#e4e8f0"]);
    room.shot("Pine", &v[0], 72, 72, ["#103020", "#205040"]);
    let title = |start: i64, params: Value| {
        let mut p = json!({ "text": "Morning light", "size": 40 });
        p.as_object_mut().unwrap().extend(params.as_object().unwrap().clone());
        room.call("clip_add", json!({ "clips": [{ "generator": "title", "start": format!("{start}f"), "duration": "60f", "params": p }] }))["clips"][0]["id"].clone()
    };
    let pale = title(6, json!({}));
    title(80, json!({}));
    let got = room.check(json!({}));
    let faint = of(&got, "words_faint");
    assert_eq!(faint.len(), 1, "{got:#}");
    assert_eq!((faint[0]["time"].as_f64(), faint[0]["serious"].as_bool()), (Some(0.25), Some(true)), "{got:#}");
    assert!(faint[0]["message"].as_str().unwrap().starts_with("'Morning light' is hard to read at 0:00.250: pale words on a bright picture"), "{got:#}");
    room.call("clip_remove", json!({ "clips": [pale] }));
    title(6, json!({ "box_color": "#101418" }));
    assert!(of(&room.check(json!({})), "words_faint").is_empty());
}
