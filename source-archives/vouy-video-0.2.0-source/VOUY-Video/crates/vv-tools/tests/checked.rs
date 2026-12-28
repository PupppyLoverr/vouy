//! Ways around "who holds the film" that a check found, through the tools. Each test is named after the rule it holds.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use vv_engine::Folders;
use vv_mcp::{CallContext, Content, ToolResult};
use vv_tools::App;

const PERSON: &str = "user";

/// An app with a window and a person at it.
struct Desk {
    dir: PathBuf,
    app: Arc<App>,
}

impl Desk {
    fn new() -> Desk {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-checked-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), true).unwrap();
        app.session.set_person_present(true);
        app.set_patience(Duration::from_millis(400));
        Desk { dir, app }
    }

    fn try_as(&self, who: &str, tool: &str, a: Value) -> ToolResult {
        self.app.call(who, tool, &a, &CallContext::detached())
    }

    fn call(&self, who: &str, tool: &str, a: Value) -> Value {
        let r = self.try_as(who, tool, a.clone());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    fn fails(&self, who: &str, tool: &str, a: Value) -> String {
        let r = self.try_as(who, tool, a.clone());
        assert!(r.is_error, "{tool} {a} should fail: {:?}", r.structured);
        match r.content.first() {
            Some(Content::Text(t)) => t.clone(),
            c => panic!("{c:?}"),
        }
    }

    /// A film of four clips in two scenes on one track, made by the person. Returns the clip ids and the scene ids.
    fn film(&self) -> (Vec<Value>, Vec<Value>) {
        self.call(PERSON, "project_create", json!({ "name": "Small job", "width": 320, "height": 180, "fps": 25 }));
        let clips: Vec<Value> = (0..4).map(|i| json!({ "generator": "solid", "start": i * 2, "duration": 2, "name": format!("Clip {}", i + 1) })).collect();
        let made = self.call(PERSON, "clip_add", json!({ "clips": clips }));
        self.call(PERSON, "scene_edit", json!({ "action": "set", "scenes": [{ "name": "Day", "start": 0, "end": 4 }, { "name": "Night", "start": 4, "end": 8 }] }));
        let ids = self.call(PERSON, "scene_list", json!({}))["scenes"].as_array().map(|s| s.iter().map(|x| x["id"].clone()).collect()).unwrap_or_default();
        (made["clips"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect(), ids)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_trial_run_is_held_to_the_part_like_the_real_change() {
    let desk = Desk::new();
    let (clips, scenes) = desk.film();
    // Who holds nothing is told so, and a trial asks the person nothing.
    let none = desk.fails("Scout", "clip_update", json!({ "clips": [clips[0]], "name": "Trial", "dry_run": true }));
    assert!(none.starts_with("You hold no part of the film yet. The real change would ask the person"), "{none}");
    assert!(desk.app.session.control_view().requests.is_empty() && desk.app.sheets().is_empty());
    desk.call(PERSON, "person_hand", json!({ "action": "hand_over", "agent": "Scout", "scene": scenes[0], "asks": "never" }));
    let before = desk.app.session.project();
    let inside = desk.call("Scout", "clip_update", json!({ "clips": [clips[0]], "name": "Trial", "dry_run": true }));
    assert_eq!(inside["dry_run"], true);
    for (tool, a) in [
        ("clip_update", json!({ "clips": [clips[2]], "name": "Trial", "dry_run": true })),
        ("sequence_update", json!({ "fps": 24, "dry_run": true })),
        ("batch", json!({ "dry_run": true, "calls": [{ "tool": "clip_update", "args": { "clips": [clips[0]], "name": "In" } }, { "tool": "clip_update", "args": { "clips": [clips[3]], "name": "Out" } }] })),
        ("apply_commands", json!({ "dry_run": true, "commands": [{ "op": "update_clips", "ids": [clips[3]], "patch": { "name": "Out" } }] })),
    ] {
        let e = desk.fails("Scout", tool, a);
        assert!(e.starts_with("You hold scene 1, 'Day'") && e.ends_with("which is outside it, so nothing was changed."), "{tool}: {e}");
    }
    // A held scene may grow and shrink, and what follows it moves along.
    let shorter = desk.call("Scout", "clip_remove", json!({ "clips": [clips[0]], "ripple": true, "dry_run": true }));
    assert!(shorter["dry_run"] == true && shorter["changed"]["sequences"][0]["clips"]["gone"] == json!([clips[0]]), "{shorter}");
    assert!(Arc::ptr_eq(&before, &desk.app.session.project()), "a trial changes nothing");
    // The person's trial runs as before.
    assert_eq!(desk.call(PERSON, "clip_update", json!({ "clips": [clips[2]], "name": "Trial", "dry_run": true }))["dry_run"], true);
}

#[test]
fn an_older_hand_over_that_is_done_does_not_hide_what_the_agent_holds_and_waits_for() {
    let desk = Desk::new();
    let (clips, scenes) = desk.film();
    desk.call(PERSON, "person_hand", json!({ "action": "hand_over", "agent": "Scout", "new": true, "scene": scenes[0], "asks": "start_and_end" }));
    desk.call(PERSON, "person_hand", json!({ "action": "hand_over", "agent": "Scout", "scene": scenes[1], "asks": "start_and_end" }));
    let told = desk.call("Scout", "work_tell", json!({ "stages": ["Names"] }));
    assert!(told["holds"].as_str().is_some_and(|h| h.starts_with("scene 2")) && told["state"] == "asking", "{told}");
    assert!(told["waits_for"].as_str().is_some_and(|w| w.contains("yes to go on")), "{told}");
    // The change waits for the yes inside the call, as long as the app has patience.
    let began = Instant::now();
    let e = desk.fails("Scout", "clip_update", json!({ "clips": [clips[2]], "name": "Waits" }));
    assert!(e.starts_with("Your plan waits for the person's yes"), "{e}");
    assert!(began.elapsed() >= Duration::from_millis(400), "it did not wait: {:?}", began.elapsed());
    // When only a finished hand-over is left, the agent is not told that it holds it.
    desk.call(PERSON, "person_hand", json!({ "action": "yes", "agent": "Scout" }));
    desk.call("Scout", "work_tell", json!({ "finished": true }));
    let s = desk.call("Scout", "work_status", json!({}));
    assert!(s["holds"].as_str().is_some_and(|h| h.starts_with("Nothing now.")) && s.get("part").is_none(), "{s}");
}

#[test]
fn another_plan_after_the_yes_waits_for_the_person_again() {
    let desk = Desk::new();
    let (clips, _) = desk.film();
    desk.call(PERSON, "person_hand", json!({ "action": "hand_over", "agent": "Scout", "new": true, "film": true, "asks": "start_and_end" }));
    desk.call("Scout", "work_tell", json!({ "stages": ["Rename one clip"] }));
    desk.call(PERSON, "person_hand", json!({ "action": "yes", "agent": "Scout" }));
    desk.call("Scout", "clip_update", json!({ "clips": [clips[0]], "name": "Renamed" }));
    let told = desk.call("Scout", "work_tell", json!({ "stages": ["Remove everything", "Build it again"] }));
    assert!(told["waits_for"].as_str().is_some_and(|w| w.contains("yes to go on")), "{told}");
    let e = desk.fails("Scout", "clip_remove", json!({ "clips": [clips[1]] }));
    assert!(e.starts_with("Your plan waits for the person's yes"), "{e}");
    let list = desk.call(PERSON, "person_hand", json!({ "action": "list" }));
    assert_eq!(list["agents"][0]["question"]["text"], "Scout changed its plan to 2 stages: Remove everything, Build it again. Go on?", "{list}");
}
