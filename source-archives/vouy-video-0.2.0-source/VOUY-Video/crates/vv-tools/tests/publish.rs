//! What a film needs when it goes online: chapters, transcript, covers and credits, through the tool.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use vv_connect::permissions::{Policy, Rule, Scope};
use vv_core::{Command, MediaItem, Project};
use vv_engine::Folders;
use vv_mcp::CallContext;
use vv_tools::App;

struct Room {
    dir: PathBuf,
    app: Arc<App>,
}

impl Room {
    fn new(name: &str) -> Room {
        let dir = std::env::temp_dir().join(format!("vv-publish-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), false).unwrap();
        let mut policy = Policy { folders: vec![dir.join("work")], ..Default::default() };
        policy.rules.insert(Scope::Files, Rule::Allow);
        app.approvals.set_policy(policy);
        let room = Room { dir, app };
        room.call("project_create", json!({ "name": "Upload", "width": 640, "height": 360, "fps": 25 }));
        room
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        let r = self.app.call("tester", tool, &a, &CallContext::detached());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    fn fails(&self, tool: &str, a: Value) -> String {
        let r = self.app.call("tester", tool, &a, &CallContext::detached());
        assert!(r.is_error, "{tool} {a}: {:?}", r.structured);
        format!("{:?}", r.content)
    }

    fn film(&self) -> Arc<Project> {
        self.app.session.project()
    }

    fn file(&self, name: &str, kind: &str, seconds: f64, more: Value) -> u64 {
        let info = json!({ "duration": seconds, "width": 640, "height": 360, "has_video": kind != "audio", "has_audio": kind != "image", "sample_rate": 48000, "channels": 2, "rate": { "num": 25, "den": 1 } });
        let mut v = json!({ "id": 0, "name": name, "path": self.dir.join("work").join(name), "kind": kind, "info": info });
        more.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        let item: MediaItem = serde_json::from_value(v).unwrap();
        self.app.session.apply("user", Command::AddMedia { item: Box::new(item) }).unwrap().first()
    }

    /// A film of one colour.
    fn plain(&self, seconds: f64) {
        self.call("clip_add", json!({ "clips": [{ "generator": "solid", "start": 0, "duration": seconds }] }));
    }

    fn marker(&self, time: f64, name: &str) {
        self.call("marker_edit", json!({ "action": "add", "time": time, "name": name }));
    }

    /// A film of talk. Each part is a pause before it and its sentences, a word every 0.4 s.
    fn talk(&self, parts: &[(f64, &str, &str)]) {
        let mut at = 0.5;
        let mut words = vec![];
        for (pause, who, text) in parts {
            at += pause;
            for w in text.split(' ') {
                words.push(json!({ "text": w, "start": at, "end": at + 0.35, "confidence": 0.9, "speaker": who }));
                at += 0.4;
            }
        }
        let id = self.file("talk.wav", "audio", at + 1.0, json!({ "transcript": { "words": words } }));
        self.call("clip_add", json!({ "clips": [{ "media": id, "start": 0 }] }));
    }

    fn chapters(&self) -> (String, Vec<String>, String) {
        let v = &self.call("publish_text", json!({ "parts": ["chapters"] }))["chapters"];
        let text = v["text"].as_str().unwrap().lines().map(String::from).collect();
        (v["from"].as_str().unwrap().into(), text, v["remarks"].to_string())
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const GARDEN: &str = "The garden began with one apple tree behind the old wooden house. My father planted roses around the apple tree every spring. We watered the garden and the roses each evening after school.";
const BOATS: &str = "Fishing boats left the harbour long before sunrise. The nets were heavy and the harbour smelled of salt. Every boat carried a lantern and a bell for the fog.";
const MUSIC: &str = "Later a violin teacher moved into our street. She taught music to children who had never seen a violin. On Sundays the street was full of music and dancing.";

#[test]
fn named_markers_win_and_are_repaired() {
    let room = Room::new("markers");
    room.plain(3800.0);
    room.call("scene_edit", json!({ "action": "add", "start": 0, "end": 100, "name": "A scene" }));
    assert_eq!(room.chapters().0, "scenes");
    for (at, name) in [(4.0, "Opening"), (60.5, "The  yard"), (65.0, "A detail"), (300.0, "black"), (125.9, "Rain"), (3723.0, "Night"), (3795.0, "Credits")] {
        room.marker(at, name);
    }
    room.marker(900.0, "");
    let (from, list, remarks) = room.chapters();
    assert_eq!((from.as_str(), list), ("markers", vec!["0:00 Opening".to_string(), "1:05 A detail".into(), "2:05 Rain".into(), "1:02:03 Night".into()]));
    for part in ["'Opening' starts at 0:00 and not at 0:04", "10 seconds or longer", "'The yard'", "'Credits'"] {
        assert!(remarks.contains(part), "{part}: {remarks}");
    }
}

#[test]
fn an_opening_without_a_name_is_said_and_fewer_than_three_too() {
    let room = Room::new("opening");
    room.plain(120.0);
    room.marker(50.0, "The bridge");
    let (_, list, remarks) = room.chapters();
    assert_eq!(list, ["0:00 Start", "0:50 The bridge"]);
    assert!(remarks.contains("Nothing names the film before 0:50") && remarks.contains("from three on. Here are only 2."), "{remarks}");
}

#[test]
fn chapters_of_the_film_come_before_its_scenes() {
    let room = Room::new("parts");
    room.plain(200.0);
    let scenes: Vec<Value> = (0..5).map(|i| json!({ "name": format!("Scene {i}"), "start": i * 40, "end": i * 40 + 40, "chapter": ([1, 1, 2, 3, 3][i as usize]) })).collect();
    room.call("scene_edit", json!({ "action": "set", "scenes": scenes, "chapters": [{ "id": 1, "name": "Morning" }, { "id": 2, "name": "Noon" }, { "id": 3, "name": "Evening" }] }));
    let (from, list, remarks) = room.chapters();
    assert_eq!((from.as_str(), list, remarks.as_str()), ("chapters", vec!["0:00 Morning".to_string(), "1:20 Noon".into(), "2:00 Evening".into()], "[]"));
}

#[test]
fn chapters_are_proposed_where_the_talk_changes_with_words_that_are_said() {
    let room = Room::new("talk");
    room.talk(&[(0.0, "Ada", GARDEN), (2.5, "Ben", BOATS), (2.5, "Ada", MUSIC)]);
    let (from, list, _) = room.chapters();
    assert_eq!(from, "talk");
    assert_eq!(list.len(), 3, "{list:?}");
    let all = format!("{GARDEN} {BOATS} {MUSIC}");
    for (l, start) in list.iter().zip(["The garden began", "Fishing boats left", "Later a violin"]) {
        let name = l.split_once(' ').unwrap().1;
        assert!(name.starts_with(start) && all.contains(name.trim_end_matches('…')), "{l}");
    }
    assert!(list[0].starts_with("0:00 "));

    let v = room.call("publish_text", json!({}));
    assert!(v.get("covers").is_none() && v["next"].as_str().unwrap().contains("proposed"));
    let t = v["transcript"].as_array().unwrap();
    assert_eq!(t.iter().map(|x| x["speaker"].as_str().unwrap()).collect::<Vec<_>>(), ["Ada", "Ben", "Ada"]);
    assert_eq!((t[1]["text"].as_str(), t[0]["time"].as_f64()), (Some(BOATS), Some(0.52)), "{v}");
    assert_eq!(v["credits"]["no_maker_noted"][0]["name"], "talk.wav");
    assert!(v["material"].to_string().contains("transcript"), "{}", v["material"]);
}

#[test]
fn a_film_with_nothing_to_read_gets_a_plain_sentence() {
    let room = Room::new("nothing");
    let v = room.call("publish_text", json!({ "parts": ["chapters", "transcript", "credits", "covers"] }));
    assert!(v["chapters"]["remarks"].to_string().contains("The film is empty"), "{v}");
    assert_eq!((v["chapters"]["text"].as_str(), v["covers"].as_array().map(Vec::len)), (Some(""), Some(0)));
    assert!(v["no_transcript"].is_string());
    room.plain(20.0);
    assert!(room.chapters().2.contains("shorter than 30 seconds"));
    room.plain(60.0);
    assert!(room.chapters().2.contains("nothing to read chapters from"));
    assert!(room.fails("publish_text", json!({ "set_markers": true })).contains("No markers were set"));
    assert!(room.fails("publish_text", json!({ "parts": ["title"] })).contains("There is no part 'title'"));
}

#[test]
fn use_as_chapters_is_one_step_and_the_export_says_the_same() {
    let room = Room::new("use");
    room.plain(200.0);
    for (at, name) in [(3.0, "One"), (60.0, "Two"), (64.0, "Slip"), (120.0, "Three"), (150.0, "black")] {
        room.marker(at, name);
    }
    let before = room.film();
    let first = room.call("publish_text", json!({}));
    assert!(Arc::ptr_eq(&before, &room.film()), "reading changes nothing");
    let v = room.call("publish_text", json!({ "set_markers": true, "dry_run": true }));
    assert!(v["dry_run"] == true && Arc::ptr_eq(&before, &room.film()), "{v}");

    let steps = room.app.session.steps().0.len();
    room.call("publish_text", json!({ "set_markers": true }));
    assert_eq!(room.app.session.steps().0.len(), steps + 1);
    let p = room.film();
    let s = p.active();
    let written = vv_engine::chapters(s, [0, s.duration()]);
    let asked: Vec<(f64, String)> = first["chapters"]["list"].as_array().unwrap().iter().map(|m| (m["time"].as_f64().unwrap(), m["name"].as_str().unwrap().to_string())).collect();
    assert_eq!(written, asked);
    assert_eq!(written.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["One", "Slip", "Three"]);
    // What is no chapter keeps its place, and its name is in its note.
    let notes: Vec<(i64, &str)> = s.markers.iter().filter(|m| m.name.is_empty()).map(|m| (m.frame, m.note.as_str())).collect();
    assert_eq!(notes, [(75, "One"), (1500, "Two"), (3750, "black")]);

    // Again there is nothing to do, and one undo brings all back.
    room.call("publish_text", json!({ "set_markers": true }));
    assert_eq!(room.app.session.steps().0.len(), steps + 1);
    room.call("undo", json!({}));
    assert_eq!(room.film().active().markers, before.active().markers);
}

#[test]
fn credits_name_who_made_what_is_used() {
    let room = Room::new("credits");
    let song = room.file("song.wav", "audio", 60.0, json!({ "credit": { "author": "Mara Lind", "license": "CC-BY-4.0", "source": "https://example.org/song" } }));
    room.file("unused.wav", "audio", 60.0, json!({ "credit": { "author": "Nobody", "license": "CC-BY-4.0", "source": "" } }));
    room.call("clip_add", json!({ "clips": [{ "media": song, "start": 0 }] }));
    let v = room.call("publish_text", json!({ "parts": ["credits"] }));
    assert_eq!(v["credits"]["text"], "song.wav: Mara Lind, CC-BY-4.0, https://example.org/song");
    assert_eq!(v["credits"]["no_maker_noted"], json!([]));
}

/// A picture of coloured fields, sharp or blurred, as a file.
fn picture(room: &Room, name: &str, seed: usize, blur: usize) -> Value {
    let field = |x: usize, y: usize| {
        let n = ((x / 40) * 7 + (y / 40) * 13 + seed * 5 + (x / 40) * (y / 40)) % 11;
        [0.15 + 0.07 * n as f32, 0.2 + 0.06 * ((n * 3) % 11) as f32, 0.2 + 0.05 * ((n * 7) % 11) as f32, 1.0]
    };
    let mut all: Vec<[f32; 4]> = (0..640 * 360).map(|i| field(i % 640, i / 640)).collect();
    // The mean of the pixels around, along the rows, then down the columns.
    for (step, long, lines, next) in [(1, 640, 360, 640), (640, 360, 640, 1)] {
        for line in (0..lines).filter(|_| blur > 0) {
            let row: Vec<[f32; 4]> = (0..long).map(|i| all[line * next + i * step]).collect();
            for i in 0..long {
                let mean = |k: usize| (0..=2 * blur).map(|d| row[(i + d).saturating_sub(blur).min(long - 1)][k]).sum::<f32>() / (2 * blur + 1) as f32;
                all[line * next + i * step] = [mean(0), mean(1), mean(2), mean(3)];
            }
        }
    }
    let f = vv_engine::frame::Frame::from_fn(640, 360, |x, y| all[y * 640 + x]);
    let path = room.dir.join("work").join(name);
    vv_engine::media_io::write_image(&path, &f).unwrap();
    room.call("media_import", json!({ "paths": [path] }))["added"][0]["id"].clone()
}

#[test]
fn covers_are_the_sharp_frames_far_apart_and_the_same_each_time() {
    let room = Room::new("covers");
    let (soft, sharp, other) = (picture(&room, "soft.png", 1, 24), picture(&room, "sharp.png", 2, 0), picture(&room, "other.png", 6, 0));
    // Black to 10 s, blurred to 20 s, sharp to 30 s, blurred to 40 s, sharp to 50 s.
    room.call("clip_add", json!({ "clips": [
        { "generator": "solid", "start": 0, "duration": 10, "params": { "color": "#000000" } },
        { "media": soft, "start": 10, "duration": 10 }, { "media": sharp, "start": 20, "duration": 10 },
        { "media": soft, "start": 30, "duration": 10 }, { "media": other, "start": 40, "duration": 10 }
    ] }));
    let look = || room.call("publish_text", json!({ "parts": ["covers"] }))["covers"].clone();
    let v = look();
    let times: Vec<f64> = v.as_array().unwrap().iter().map(|c| c["time"].as_f64().unwrap()).collect();
    assert_eq!(times.len(), 2, "one for each sharp picture: {v}");
    assert!(times.iter().any(|t| (20.0..30.0).contains(t)) && times.iter().any(|t| (40.0..50.0).contains(t)), "{v}");
    assert!((times[0] - times[1]).abs() >= 50.0 / 12.0, "{v}");
    assert!(v.to_string().contains("Sharp"), "{v}");
    assert_eq!(v, look());
}
