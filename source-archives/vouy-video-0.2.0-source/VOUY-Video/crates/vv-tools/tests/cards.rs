//! `film_make` in a project without footage.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use vv_connect::permissions::{Policy, Rule, Scope};
use vv_engine::Folders;
use vv_mcp::CallContext;
use vv_tools::App;

struct Room {
    dir: PathBuf,
    app: Arc<App>,
}

impl Room {
    fn new(name: &str) -> Room {
        let dir = std::env::temp_dir().join(format!("vv-cards-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), false).unwrap();
        let mut policy = Policy { folders: vec![dir.join("work")], ..Default::default() };
        policy.rules.insert(Scope::Files, Rule::Allow);
        app.approvals.set_policy(policy);
        let room = Room { dir, app };
        room.call("project_create", json!({ "name": "Cards", "width": 320, "height": 180, "fps": 25 }));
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
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_script_is_enough_for_a_film() {
    let room = Room::new("film");
    let script = "The tide goes out twice a day.\n\nIt leaves pools behind.\nMore than 200 kinds of animals live in them.\n\nLook closely.";
    let v = room.call("film_make", json!({ "title": "Tide pools", "script": script, "recipe": "explainer", "shapes": ["16:9", "9:16"] }));
    assert_eq!(v["applied"], true, "{v}");
    let p = room.app.session.project();
    let films: Vec<_> = p.sequences.iter().filter(|s| !s.title && s.name.starts_with("Tide pools")).map(|s| (s.settings.width, s.settings.height, s.scenes.len())).collect();
    assert_eq!(films, [(320, 180, 4), (180, 320, 4)]);
    let papers = p.papers.as_ref().expect("papers");
    assert_eq!((papers.treatment.recipe.as_str(), papers.scenes.len()), ("explainer", 4));
    // The cards go along to the tall cut when that is asked for.
    let tall = p.sequences.iter().find(|s| !s.title && s.settings.height == 320).unwrap().id;
    assert_ne!(papers.sequence, tall);
    let v = room.call("scene_edit", json!({ "action": "move_papers", "sequence": tall }));
    assert_eq!((v["count"].as_u64(), room.app.session.project().papers.as_ref().unwrap().sequence), (Some(4), tall), "{v}");
    // The music was composed and the loudness measured, because the plan was applied.
    let music = p.media.iter().find(|m| m.name.starts_with("Music, ")).expect("music");
    assert!(std::path::Path::new(&music.path).is_file());
    let e = room.fails("film_make", json!({ "script": script, "shapes": ["wide"] }));
    assert!(e.contains("'wide' is not a shape. Use one such as 16:9 or 9:16."), "{e}");
}

#[test]
fn without_words_it_asks_for_them() {
    let room = Room::new("words");
    let e = room.fails("film_make", json!({ "title": "Coffee" }));
    assert!(e.contains("I need the words. Paste a script or a few points, or connect an AI that can write them."), "{e}");
    let e = room.fails("film_make", json!({}));
    assert!(e.contains("There is no footage in the project."), "{e}");
    let long = "The river is long and it takes its time to reach the sea. ".repeat(30);
    let e = room.fails("film_make", json!({ "script": long, "seconds": 20 }));
    assert!(e.contains("The film is 0:20. Make the film longer, or shorten the text."), "{e}");
    assert!(room.app.session.project().papers.is_none(), "nothing was written");
}
