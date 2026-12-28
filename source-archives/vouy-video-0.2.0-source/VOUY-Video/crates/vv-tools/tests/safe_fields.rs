//! What an agent can and cannot write with `apply_commands`, which turns any JSON into a command of the editor.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use vv_engine::Folders;
use vv_mcp::{CallContext, Content, ToolResult};
use vv_tools::App;

const PERSON: &str = "user";

/// An app with a window and a person at it, and a film of two scenes.
struct Desk {
    dir: PathBuf,
    app: Arc<App>,
    clip: Value,
    media: u64,
    scenes: Vec<Value>,
}

impl Desk {
    fn new() -> Desk {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-safe-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), true).unwrap();
        app.session.set_person_present(true);
        app.set_patience(Duration::from_millis(50));
        let mut desk = Desk { dir, app, clip: Value::Null, media: 0, scenes: vec![] };
        desk.call(PERSON, "project_create", json!({ "name": "Harbour", "width": 320, "height": 180, "fps": 25 }));
        let clips: Vec<Value> = (0..2).map(|i| json!({ "generator": "solid", "start": i * 4, "duration": 4, "name": format!("Clip {i}") })).collect();
        desk.clip = desk.call(PERSON, "clip_add", json!({ "clips": clips }))["clips"][0]["id"].clone();
        desk.call(PERSON, "scene_edit", json!({ "action": "set", "scenes": [{ "name": "Day", "start": 0, "end": 4 }, { "name": "Night", "start": 4, "end": 8 }] }));
        desk.scenes = desk.call(PERSON, "scene_list", json!({}))["scenes"].as_array().unwrap().iter().map(|x| x["id"].clone()).collect();
        let item = json!({ "id": 0, "name": "a.mp4", "path": "/none/a.mp4", "kind": "video", "info": { "duration": 60.0, "has_video": true, "width": 320, "height": 180 } });
        desk.media = desk.send(PERSON, json!({ "op": "add_media", "item": item })).unwrap()["created"][0][0].as_u64().unwrap();
        desk
    }

    fn call(&self, who: &str, tool: &str, a: Value) -> Value {
        let r = self.app.call(who, tool, &a, &CallContext::detached());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    fn send(&self, who: &str, command: Value) -> Result<Value, String> {
        let r: ToolResult = self.app.call(who, "apply_commands", &json!({ "commands": [command] }), &CallContext::detached());
        match r.content.first() {
            Some(Content::Text(t)) if r.is_error => Err(t.clone()),
            _ => Ok(r.structured.unwrap_or(Value::Null)),
        }
    }

    /// One change of every new field that JSON can name, and whether it belongs to the first scene.
    fn changes(&self) -> Vec<(bool, Value)> {
        let card = self.app.session.project().papers.as_ref().map_or(0, |p| p.scenes[0].id);
        let made = json!({ "asset": "lower-third" });
        vec![
            (false, json!({ "op": "set_treatment", "patch": { "says": "x" } })),
            (false, json!({ "op": "set_card", "card": { "which": "footage", "media": self.media, "about": "x" } })),
            (false, json!({ "op": "set_card", "card": { "which": "scene", "name": "x" } })),
            (true, json!({ "op": "set_card", "card": { "which": "shot", "card": card, "text": "x" }, "seen": 1 })),
            (false, json!({ "op": "set_card", "card": { "which": "cast", "name": "Anna" } })),
            (true, json!({ "op": "set_card", "card": { "which": "finding", "card": card, "text": "x" } })),
            (true, json!({ "op": "remove_card", "id": card, "seen": 1 })),
            (false, json!({ "op": "set_brand", "brand": { "name": "x" } })),
            (false, json!({ "op": "update_media", "id": self.media, "patch": { "input": { "logc3": { "ei": 800 } } } })),
            (true, json!({ "op": "update_clips", "ids": [self.clip], "patch": { "made": made } })),
        ]
    }

    fn with_card() -> Desk {
        let desk = Desk::new();
        desk.send(PERSON, json!({ "op": "set_card", "card": { "which": "scene", "name": "Day", "scene": desk.scenes[0] } })).unwrap();
        desk
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn no_new_field_changes_without_a_part() {
    let desk = Desk::with_card();
    let before = desk.app.session.project();
    for (_, c) in desk.changes() {
        let e = desk.send("Scout", c.clone()).unwrap_err();
        assert!(e.contains("You hold no part of the film yet"), "{c}: {e}");
        assert_eq!(*desk.app.session.project(), *before, "{c}");
    }
    for (k, (inside, c)) in Desk::with_card().changes().into_iter().enumerate() {
        let desk = Desk::with_card();
        desk.call(PERSON, "person_hand", json!({ "action": "hand_over", "agent": "Scout", "new": true, "scene": desk.scenes[0], "asks": "never" }));
        let before = desk.app.session.project();
        let r = desk.send("Scout", c.clone());
        assert_eq!(r.is_ok(), inside, "{k} {c}: {r:?}");
        assert_eq!(*desk.app.session.project() != *before, inside, "{c}");
        if let Err(e) = r {
            assert!(e.contains("which is outside it"), "{c}: {e}");
        }
    }
}

#[test]
fn what_the_app_writes_is_refused_by_name() {
    let desk = Desk::with_card();
    desk.call(PERSON, "person_hand", json!({ "action": "hand_over", "agent": "Scout", "new": true, "film": true, "asks": "never", "request": "A film about boats" }));
    let before = desk.app.session.project();
    let e = desk.send("Scout", json!({ "op": "set_card", "card": { "which": "finding", "text": "x", "found": "measured" } })).unwrap_err();
    assert!(e.contains("The app writes this itself: 'found'. Leave it out."), "{e}");
    let e = desk.send("Scout", json!({ "op": "add_media", "item": { "id": 0, "name": "b", "path": "/none/b.mp4", "kind": "video", "info": {}, "rights": { "shows": "invented" } } })).unwrap_err();
    assert!(e.contains("The app writes this itself: 'rights'. Leave it out. See "), "{e}");
    for op in ["set_run", "set_consents", "add_consent"] {
        assert!(desk.send("Scout", json!({ "op": op, "consents": [{ "id": 1, "person": "Anna" }] })).is_err());
    }
    assert_eq!(*desk.app.session.project(), *before);
    // The draft in which a tool tries its commands and the film sign a card with the same name.
    let e = desk.send("Scout", json!({ "op": "set_treatment", "patch": { "says": "Boats." }, "sign": { "who": "user" }, "app": { "request": "Mine" } })).unwrap_err();
    assert!(e.contains("The app writes this itself: 'app'. Leave it out."), "{e}");
    for (field, value) in [("rights", json!({ "shows": "invented" })), ("offset", json!(5)), ("waiting", json!({})), ("app", json!({}))] {
        let e = desk.send("Scout", json!({ "op": "update_media", "id": 1, "patch": { field: value } })).unwrap_err();
        assert!(e.contains(&format!("The app writes this itself: '{field}'")), "{e}");
    }
    assert_eq!(*desk.app.session.project(), *before);
    desk.send("Scout", json!({ "op": "set_treatment", "patch": { "says": "Boats." } })).unwrap();
    let t = desk.app.session.project().papers.as_ref().unwrap().treatment.clone();
    assert_eq!((t.mark.by.as_str(), t.request.as_str()), ("Scout", "A film about boats"));
}
