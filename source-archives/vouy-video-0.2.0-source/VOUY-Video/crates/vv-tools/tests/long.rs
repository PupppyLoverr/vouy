//! Tools that need long work: they answer in time, the work goes on, and the same call picks it up.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_connect::permissions::{Policy, Rule, Scope};
use vv_core::Rate;
use vv_engine::Folders;
use vv_engine::frame::Frame;
use vv_mcp::CallContext;
use vv_media::{AudioCodec, Encoder, ExportSettings};
use vv_tools::App;

struct Room {
    dir: PathBuf,
    app: Arc<App>,
}

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-long-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), false).unwrap();
        app.session.set_auto_analyse(false);
        let mut policy = Policy { folders: vec![dir.join("work")], ..Default::default() };
        policy.rules.insert(Scope::Files, Rule::Allow);
        app.approvals.set_policy(policy);
        let room = Room { dir, app };
        room.call("project_create", json!({ "name": "Long", "width": 320, "height": 180, "fps": 25 }));
        room
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        let r = self.app.call("tester", tool, &a, &CallContext::detached());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    /// Twelve seconds of a bright square that goes to the right on a dark ground, with a beat of two hits a second.
    fn footage(&self) -> Value {
        let path = self.dir.join("work").join("walk.mp4");
        let settings = ExportSettings { quality: 16, speed: "ultrafast".into(), keyframe_interval: 2.0, audio: Some(AudioCodec::Aac), ..Default::default() };
        let mut e = Encoder::create(&path, &settings, 320, 180, Rate::new(25, 1), 48000).unwrap();
        for n in 0..300i64 {
            let at = 40.0 + n as f32 * 0.8;
            e.video(&Frame::from_fn(320, 180, |x, y| {
                let near = (x as f32 - at).abs() < 16.0 && (y as f32 - 90.0).abs() < 24.0;
                let v = if near { 0.8 } else { 0.02 + 0.03 * ((x / 9 + y / 9) % 2) as f32 };
                [v, v * 0.9, v * 0.7, 1.0]
            }))
            .unwrap();
            let hit = |i: i64| {
                let t = (i % 24000) as f32 / 48000.0;
                (t * 400.0).sin() * (-t * 30.0).exp() * 0.8
            };
            e.audio(&(n * 1920..(n + 1) * 1920).flat_map(|i| [hit(i); 2]).collect::<Vec<f32>>()).unwrap();
        }
        e.finish().unwrap();
        self.call("media_import", json!({ "paths": [path] }))["added"][0]["id"].clone()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn reframing_answers_at_once_and_goes_on_where_it_was() {
    let room = Room::new();
    let walk = room.footage();
    // The same seconds of the file are used by many clips, as in a film with repeated shots.
    let clips: Vec<Value> = (0..12).map(|i| json!({ "media": walk, "in": i as f64 * 0.5, "out": i as f64 * 0.5 + 2.0, "with": "picture" })).collect();
    room.call("clip_add", json!({ "clips": clips }));
    let ask = json!({ "format": "portrait", "apply": false });
    let mut now = ask.clone();
    now["wait"] = false.into();

    // Analysis comes first, then the look at the pictures. Each has a job and says how far it is.
    let got = room.call("reframe", now.clone());
    assert_eq!((got["state"].as_str(), got["applied"].is_null()), (Some("running"), true), "{got:#}");
    assert!((0.0..=1.0).contains(&got["progress"].as_f64().unwrap()) && got["job"].is_u64(), "{got:#}");
    let plan = room.call("reframe", ask.clone());
    assert_eq!(plan["applied"], false, "{plan:#}");
    assert!(!plan["steps"].as_array().unwrap().is_empty(), "{plan:#}");
    let looks = || room.call("job_status", json!({}))["jobs"].as_array().unwrap().iter().filter(|j| j["kind"] == "look").count();
    assert_eq!(looks(), 1);

    // What was seen is kept on disk: another shape and another program need no second look.
    let square = room.call("reframe", json!({ "format": "square", "apply": false, "wait": false }));
    assert!(!square["steps"].as_array().unwrap().is_empty(), "{square:#}");
    assert_eq!(looks(), 1);
    let kept = std::fs::read_dir(Folders::inside(&room.dir.join("home")).cache.join("sights")).unwrap().count();
    assert_eq!(kept, 1);

    // The picture follows the square to the right.
    let done = room.call("reframe", json!({ "format": "portrait" }));
    assert_eq!(done["applied"], true, "{done:#}");
    let p = room.app.session.project();
    let keys: Vec<f64> = p.active().clips().filter_map(|(_, c)| c.transform.get("position").map(|q| q.keys.last().map_or(q.value.point()[0], |k| k.v.point()[0]))).collect();
    assert_eq!(keys.len(), 12);
    assert!(keys[0] > keys[11] + 100.0, "{keys:?}");
}

#[test]
fn beats_come_from_the_sound_alone_and_a_long_mix_is_measured_whole() {
    let room = Room::new();
    let walk = room.footage();
    let got = room.call("sound_beats", json!({ "media": walk }));
    assert!((got["bpm"].as_f64().unwrap() - 120.0).abs() < 2.0, "{got:#}");
    // Nobody looked at the pictures for it, so the film knows no more than before.
    let p = room.app.session.project();
    assert!(p.media.iter().all(|m| m.analysis.is_none()));

    room.call("clip_add", json!({ "clips": (0..10).map(|_| json!({ "media": walk })).collect::<Vec<_>>() }));
    let whole = room.call("sound_measure", json!({}));
    // Two minutes in parts on several threads, against the same in one go.
    let p = room.app.session.project();
    let s = p.active();
    let end = s.settings.rate.sample(s.duration(), s.settings.sample_rate);
    let mut mix = vec![0.0; end as usize * 2];
    let source = room.app.session.render_sound(s.id, 0, s.duration());
    mix.copy_from_slice(&source);
    let l = vv_engine::audio::loudness::measure(&mix, s.settings.sample_rate);
    assert!((whole["integrated_lufs"].as_f64().unwrap() - l.integrated).abs() < 0.02, "{whole:#} {l:?}");
    assert!((whole["true_peak_db"].as_f64().unwrap() - l.true_peak).abs() < 0.05, "{whole:#} {l:?}");
}
