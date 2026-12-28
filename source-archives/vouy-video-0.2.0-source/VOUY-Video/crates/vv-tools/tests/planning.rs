//! The planning tools on a real project: what they make while planning, what they leave until a plan is applied, and what they report.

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
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-planning-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), false).unwrap();
        let mut policy = Policy { folders: vec![dir.join("work")], ..Default::default() };
        policy.rules.insert(Scope::Files, Rule::Allow);
        app.approvals.set_policy(policy);
        Room { dir, app }
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        let r = self.app.call("tester", tool, &a, &CallContext::detached());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    /// A short film of plain colours as a file in the project, analysed.
    fn footage(&self) {
        self.call("project_create", json!({ "name": "Plans", "width": 64, "height": 36, "fps": 25 }));
        self.call("clip_add", json!({ "clips": [{ "generator": "gradient", "duration": 3 }, { "generator": "solid", "duration": 3 }] }));
        let shot = self.dir.join("work").join("shot.mp4").to_string_lossy().into_owned();
        self.call("export", json!({ "path": shot, "speed": "ultrafast" }));
        self.call("media_import", json!({ "paths": [shot], "analyse": true }));
    }

    fn music(&self) -> Vec<PathBuf> {
        let dir = self.dir.join("home").join("data").join("library").join("music");
        std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect()).unwrap_or_default()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_film_plan_composes_its_music_only_when_it_is_applied() {
    let room = Room::new();
    room.footage();
    let sequences = room.app.session.project().sequences.len();
    for (tool, a) in [("film_make", json!({ "seconds": 20, "style": "montage", "apply": false })), ("ask_editor", json!({ "request": "make a 20 second montage", "apply": false }))] {
        let v = room.call(tool, a);
        assert_eq!(v["applied"], false, "{v}");
        assert!(v["later"].as_str().is_some_and(|l| l.contains("composed") && l.contains("applied")), "{tool}: {v}");
        assert!(room.music().is_empty(), "{tool} composed music while planning: {:?}", room.music());
        // Six seconds of footage for twenty of film: that is the first thing the plan says.
        let first = v["warnings"][0].as_str().unwrap();
        assert!(first.starts_with("There is ") && first.contains("for 20 s of film"), "{tool}: {first}");
        assert!(v["summary"].as_str().unwrap().starts_with(first), "{tool}: {v}");
        assert_eq!(room.app.session.project().sequences.len(), sequences);
    }
    let plan = room.call("film_make", json!({ "seconds": 20, "style": "montage", "apply": false }))["plan"].clone();
    let done = room.call("plan_apply", json!({ "plan": plan }));
    assert_eq!(done["applied"], true, "{done}");
    let made = room.music();
    assert_eq!(made.len(), 1, "{made:?}");
    // The film holds the file that was made, at the length that was planned.
    let p = room.app.session.project();
    assert_eq!(p.sequences.len(), sequences + 1);
    let music = p.media.iter().find(|m| m.name.starts_with("Music, ")).expect("music in the project");
    assert_eq!(std::path::Path::new(&music.path).canonicalize().unwrap(), made[0].canonicalize().unwrap());
    assert!((music.info.duration - 20.0).abs() < 0.6, "{:?}", music.info);
    let level = p.active().master.effects.iter().find(|e| e.kind == "loudness").expect("a loudness effect");
    assert!(level.params.get("gain").is_some(), "{level:?}");

    // Applying at once makes the same film, music included.
    room.call("undo", json!({}));
    let v = room.call("film_make", json!({ "seconds": 20, "style": "montage" }));
    assert_eq!(v["applied"], true, "{v}");
    assert!(v.get("later").is_none());
    let p = room.app.session.project();
    let again = p.media.iter().find(|m| m.name.starts_with("Music, ")).expect("music in the project");
    assert!(std::path::Path::new(&again.path).is_file());
}

#[test]
fn a_storyboard_counts_its_empty_cards() {
    let room = Room::new();
    room.footage();
    let script = "INT. WORKSHOP - NIGHT\n\nMara solders a small brass fox. Rain on the window.\n\nEXT. HARBOUR - DAWN\n\nMara runs along the pier with the fox under her coat.";
    let v = room.call("storyboard", json!({ "script": script, "seconds": 20 }));
    let shots = v["shots"].as_array().unwrap();
    assert!(shots.len() >= 3, "{v}");
    assert_eq!((v["with_footage"].as_u64(), v["empty"].as_u64()), (Some(0), Some(shots.len() as u64)), "{v}");
    assert!(shots.iter().all(|s| s["suggestion"].is_null() && s.get("reason").is_none()), "{v}");
    let placed = room.call("storyboard", json!({ "script": script, "seconds": 20, "place": true, "dry_run": true }));
    assert_eq!(placed["empty"].as_u64(), Some(shots.len() as u64), "{placed}");
    let first = placed["warnings"][0].as_str().unwrap();
    assert!(first.starts_with(&format!("{0} of {0} shots have no footage that fits", shots.len())), "{placed}");
    assert!(placed["summary"].as_str().unwrap().starts_with(first), "{placed}");
}
