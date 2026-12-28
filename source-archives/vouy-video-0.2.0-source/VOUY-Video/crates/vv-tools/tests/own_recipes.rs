//! A film by recipe through the tools: built-in recipes, a recipe of the person, a table, and what is refused.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_connect::permissions::{Rule, Scope};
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
        let dir = std::env::temp_dir().join(format!("vv-own-recipes-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), true).unwrap();
        let room = Room { dir, app };
        room.call("project_create", json!({ "name": "Harbour", "width": 160, "height": 90, "fps": 25 }));
        room
    }

    fn ask(&self, tool: &str, a: Value) -> Result<Value, String> {
        let r = self.app.call("user", tool, &a, &CallContext::detached());
        if r.is_error { Err(format!("{:?}", r.content)) } else { Ok(r.structured.unwrap_or(Value::Null)) }
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        self.ask(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }

    fn footage(&self) {
        self.call("clip_add", json!({ "clips": [{ "generator": "gradient", "duration": 3 }, { "generator": "solid", "duration": 3 }] }));
        let shot = self.dir.join("work/shot.mp4").to_string_lossy().into_owned();
        self.call("export", json!({ "path": shot, "speed": "ultrafast" }));
        self.call("media_import", json!({ "paths": [shot], "analyse": true }));
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_recipe_of_the_person_makes_films() {
    let room = Room::new();
    room.footage();
    let text = room.call("recipe_get", json!({ "id": "travel" }))["text"].as_str().unwrap().to_string();
    let line = |key: &str, new: &str, t: String| t.lines().map(|l| if l.starts_with(key) { format!("{key} {new}") } else { l.to_string() }).collect::<Vec<_>>().join("\n");
    let text = [("recipe:", "boat-diary"), ("name:", "Boat diary"), ("called:", "a boat diary"), ("words:", "boat diary"), ("says:", "Boats stay in the order of your files."), ("length:", "12 (6 to 60)")].iter().fold(text, |t, (k, v)| line(k, v, t));
    room.call("recipe_save", json!({ "text": text }));
    for (tool, a) in [("ask_editor", json!({ "request": "make a boat diary", "apply": false })), ("film_make", json!({ "recipe": "boat-diary", "apply": false }))] {
        let v = room.call(tool, a);
        assert!(v["plan"].is_string(), "{tool}: {v}");
        assert!(v["warnings"].to_string().contains("Boats stay in the order of your files."), "{tool}: {v}");
    }
    room.call("film_make", json!({ "recipe": "boat-diary", "without": ["music"] }));
    let p = room.app.session.project();
    let s = p.active();
    // Six seconds of footage and a recipe of 6 to 60: the film is as long as the footage lasts, not the 60 seconds of a film without a recipe.
    assert!((s.settings.rate.seconds(s.duration()) - 6.0).abs() < 1.0, "{}", s.settings.rate.seconds(s.duration()));
}

#[test]
fn built_in_recipes_are_followed_or_refused_with_a_reason() {
    let room = Room::new();
    let e = room.ask("film_make", json!({ "recipe": "weding" })).unwrap_err();
    assert!(e.contains("There is no recipe 'weding'") && e.contains("wedding"), "{e}");
    let e = room.ask("film_make", json!({ "recipe": "wedding" })).unwrap_err();
    assert!(e.to_lowercase().contains("footage"), "{e}");
    let e = room.ask("film_make", json!({ "recipe": "finish_film" })).unwrap_err();
    assert!(e.contains("written for an AI"), "{e}");

    // The rows of a table become charts, and nothing of them is read as a script.
    let rows = "Season,Boats\nWinter,18\nSpring,34\nSummer,62";
    let e = room.ask("film_make", json!({ "recipe": "data_story", "script": rows, "shapes": ["9:16"] })).unwrap_err();
    assert!(e.contains("A film from a table"), "{e}");
    room.call("film_make", json!({ "recipe": "data_story", "title": "Boats", "script": rows, "without": ["music"] }));
    let p = room.app.session.project();
    let papers = p.papers.as_ref().expect("papers");
    assert_eq!(papers.treatment.recipe, "data_story");
    let chart = papers.scenes.iter().flat_map(|s| &s.shots).find_map(|s| match &s.body {
        Some(vv_core::papers::Body::Chart { chart }) => Some(chart.clone()),
        _ => None,
    });
    let chart = chart.expect("a chart card");
    assert_eq!((chart.labels.join(","), chart.series[0].values.clone()), ("Winter,Spring,Summer".into(), vec![18.0, 34.0, 62.0]));

    // Footage is cut by the recipe, and what the rules cannot know is said first.
    room.footage();
    let v = room.call("film_make", json!({ "recipe": "wedding", "seconds": 20, "apply": false }));
    assert!(v["warnings"][0].as_str().unwrap().starts_with("The rules do not know a vow"), "{v}");
}

#[test]
fn an_agent_needs_a_yes_to_replace_a_built_in_recipe() {
    let room = Room::new();
    let text = room.call("recipe_get", json!({ "id": "wedding" }))["text"].as_str().unwrap().to_string();
    let mut policy = room.app.approvals.policy();
    policy.rules.insert(Scope::Files, Rule::Allow);
    policy.rules.insert(Scope::Destroy, Rule::Deny);
    room.app.approvals.set_policy(policy);
    let save = |who: &str, text: &str| room.app.call(who, "recipe_save", &json!({ "text": text }), &CallContext::detached());
    let r = save("Scout", &text);
    assert!(r.is_error, "{:?}", r.structured);
    assert!(!save("Scout", &text.replacen("recipe: wedding", "recipe: my_wedding", 1)).is_error, "one with its own id needs no such yes");
    assert!(!save("user", &text).is_error, "the person is not asked");
}

#[test]
fn an_agent_leaves_the_list_of_the_person_alone() {
    let room = Room::new();
    room.call("clip_add", json!({ "clips": [{ "generator": "gradient", "duration": 2 }] }));
    let p = room.app.session.project();
    let request = vv_engine::ExportRequest { sequence: p.active_sequence, path: room.dir.join("work/later.mp4"), settings: Default::default(), range: None, burn_captions: true, caption_files: vec![], loudness: None, overwrite: false };
    let id = room.app.session.export_with(p, request, vv_engine::More { held: true, ..Default::default() }).unwrap();
    for action in ["resume", "pause", "cancel"] {
        let r = room.app.call("Scout", "export_status", &json!({ "job": id, "action": action }), &CallContext::detached());
        assert!(r.is_error && format!("{:?}", r.content).contains("starts it themselves"), "{action}: {:?}", r.structured);
    }
    // Waiting for it does not hang.
    assert_eq!(room.call("export_status", json!({ "job": id, "action": "wait" }))["state"], "paused");
    room.call("export_status", json!({ "job": id, "action": "resume" }));
    assert_eq!(room.call("export_status", json!({ "job": id, "action": "wait" }))["state"], "done");
}
