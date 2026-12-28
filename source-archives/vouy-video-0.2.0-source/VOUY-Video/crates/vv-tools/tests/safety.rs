//! A person and agents share one open project. These tests keep agents from taking the person's work away.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use vv_connect::permissions::{Request, Rule, Scope};
use vv_engine::Folders;
use vv_mcp::{CallContext, Content, ToolResult};
use vv_tools::App;

const PERSON: &str = "user";

/// An app with a window: questions wait for an answer.
struct Desk {
    dir: PathBuf,
    app: Arc<App>,
}

impl Desk {
    fn new() -> Desk {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-safety-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), true).unwrap();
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
        words(&r)
    }

    fn file(&self, name: &str) -> String {
        self.dir.join("work").join(name).to_string_lossy().into_owned()
    }

    /// The question that waits, once it is there.
    fn question(&self) -> Request {
        let began = Instant::now();
        loop {
            if let Some(r) = self.app.approvals.waiting().first() {
                return r.clone();
            }
            assert!(began.elapsed() < Duration::from_secs(20), "no question came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A saved film with two clips, made by the person.
    fn film(&self, name: &str) -> (String, Vec<Value>) {
        let path = self.file(&format!("{name}.vvproj"));
        self.call(PERSON, "project_create", json!({ "name": name, "width": 320, "height": 180, "fps": 25 }));
        let clips = self.call(PERSON, "clip_add", json!({ "clips": [{ "generator": "solid", "start": 0, "duration": 2 }, { "generator": "title", "start": 2, "duration": 2, "params": { "text": "The end" } }] }));
        self.call(PERSON, "project_save", json!({ "path": path }));
        (path, clips["clips"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect())
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn words(r: &ToolResult) -> String {
    match r.content.first() {
        Some(Content::Text(t)) => t.clone(),
        c => panic!("{c:?}"),
    }
}

#[test]
fn a_late_yes_never_saves_another_project_over_a_film() {
    let desk = Desk::new();
    let (film, _) = desk.film("Small job");
    let saved = std::fs::read(&film).unwrap();
    std::thread::scope(|s| {
        let asked = s.spawn(|| desk.try_as("Mender", "project_save", json!({})));
        let q = desk.question();
        assert_eq!((q.who.as_str(), q.scope), ("Mender", Scope::Files));
        assert!(q.what.contains("'Small job'"), "the question names the project: {}", q.what);
        let origin = desk.app.approvals.origin(q.id).unwrap();
        assert_eq!((origin.name.as_str(), origin.project, origin.revision), ("Small job", desk.app.session.project_id(), desk.app.session.revision()));
        // Another agent replaces the open project, and the person allows that.
        let other = s.spawn(|| desk.try_as("Scout", "project_create", json!({ "name": "Scout's own project" })));
        let replace = loop {
            match desk.app.approvals.waiting().into_iter().find(|r| r.who == "Scout") {
                Some(r) => break r,
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        desk.app.approvals.answer(replace.id, true, false);
        assert!(!other.join().unwrap().is_error);
        assert_eq!(desk.app.session.project().name, "Scout's own project");
        // The old question is gone, and a click on it would do nothing.
        assert!(desk.app.approvals.waiting().is_empty(), "{:?}", desk.app.approvals.waiting());
        desk.app.approvals.answer(q.id, true, true);
        let r = asked.join().unwrap();
        assert!(r.is_error && words(&r).contains("Another project was opened"), "{}", words(&r));
    });
    assert_eq!(std::fs::read(&film).unwrap(), saved, "the film on the disk is untouched");
    assert_eq!(desk.app.approvals.rule("Mender", Scope::Files), Rule::Ask);
    // A question of the open project is still answered and saved.
    std::thread::scope(|s| {
        let asked = s.spawn(|| desk.try_as("Scout", "project_save", json!({ "path": desk.file("own.vvproj") })));
        while !asked.is_finished() {
            desk.app.approvals.waiting().iter().for_each(|q| desk.app.approvals.answer(q.id, true, false));
            std::thread::sleep(Duration::from_millis(5));
        }
        let r = asked.join().unwrap();
        assert!(!r.is_error, "{:?}", r.content);
    });
    assert!(std::fs::read_to_string(desk.file("own.vvproj")).unwrap().contains("Scout's own project"));
}

#[test]
fn a_question_goes_away_with_the_client_that_asked() {
    let desk = Desk::new();
    let (film, _) = desk.film("Small job");
    let saved = std::fs::read(&film).unwrap();
    desk.call(PERSON, "project_update", json!({ "notes": "not saved yet" }));
    let client = CallContext::detached();
    std::thread::scope(|s| {
        let asked = s.spawn(|| desk.app.call("Mender", "project_save", &json!({}), &client));
        let q = desk.question();
        // The program that asked ends.
        client.cancelled.store(true, Ordering::SeqCst);
        let r = asked.join().unwrap();
        assert!(r.is_error, "{:?}", r.structured);
        // The advice is one that the caller can follow.
    assert!(desk.fails("Scout", "project_create", json!({ "name": "Empty" })).contains("project_save"));
    let policy = desk.app.approvals.policy();
    let mut never = policy.clone();
    never.rules.insert(Scope::Files, Rule::Deny);
    desk.app.approvals.set_policy(never);
    let e = desk.fails("Scout", "project_create", json!({ "name": "Empty" }));
    assert!(e.contains("ask the person to save it") && !e.contains("project_save"), "{e}");
    desk.app.approvals.set_policy(policy);
    assert!(desk.app.approvals.waiting().is_empty());
        desk.app.approvals.answer(q.id, true, false);
    });
    assert_eq!(std::fs::read(&film).unwrap(), saved);
    assert!(desk.app.session.is_dirty());
}

#[test]
fn an_agent_asks_before_it_replaces_the_open_project() {
    let desk = Desk::new();
    let (film, _) = desk.film("Small job");
    // Even an agent that may overwrite files is not let through, and the project is saved.
    desk.app.approvals.set_agent_rules("Scout", [(Scope::Destroy, Rule::Allow), (Scope::Files, Rule::Allow), (Scope::Outside, Rule::Allow)].into());
    assert!(!desk.app.session.is_dirty());
    for (tool, a) in [("project_create", json!({ "name": "Empty" })), ("project_open", json!({ "path": film }))] {
        std::thread::scope(|s| {
            let asked = s.spawn(|| desk.try_as("Scout", tool, a.clone()));
            let q = desk.question();
            assert_eq!(q.scope, Scope::Destroy);
            assert!(q.what.starts_with("Replace the open project 'Small job' with"), "{}", q.what);
            assert!(q.detail.contains("undo steps"), "{}", q.detail);
            // "Always" must not let the next one through without a question.
            desk.app.approvals.answer(q.id, false, true);
            let r = asked.join().unwrap();
            assert!(r.is_error && words(&r).contains("did not allow"), "{}", words(&r));
        });
        assert_eq!(desk.app.session.project().name, "Small job");
        assert_eq!(desk.call(PERSON, "history", json!({}))["steps"].as_array().unwrap().len(), 1, "the undo list is still there");
    }
    // The person goes on working while the question waits. A late yes then replaces nothing.
    std::thread::scope(|s| {
        let asked = s.spawn(|| desk.try_as("Scout", "project_create", json!({ "name": "Empty" })));
        let q = desk.question();
        desk.call(PERSON, "project_update", json!({ "notes": "work done in the meantime" }));
        desk.app.approvals.answer(q.id, true, false);
        let r = asked.join().unwrap();
        assert!(r.is_error && words(&r).contains("changed in the meantime"), "{}", words(&r));
    });
    assert_eq!(desk.app.session.project().notes, "work done in the meantime");
    // Unsaved work needs discard, and then one question says what is lost.
    assert!(desk.fails("Scout", "project_create", json!({ "name": "Empty" })).contains("unsaved changes"));
    assert!(desk.app.approvals.waiting().is_empty());
    std::thread::scope(|s| {
        let asked = s.spawn(|| desk.try_as("Scout", "project_create", json!({ "name": "Empty", "discard": true })));
        let q = desk.question();
        assert!(q.detail.contains("unsaved changes"), "{}", q.detail);
        desk.app.approvals.answer(q.id, true, false);
        assert!(!asked.join().unwrap().is_error);
    });
    assert_eq!(desk.app.session.project().name, "Empty");
    // The person is never asked about their own step.
    desk.call(PERSON, "project_open", json!({ "path": film }));
    assert_eq!(desk.app.session.project().name, "Small job");
}

#[test]
fn a_lock_of_the_person_holds_for_agents() {
    let desk = Desk::new();
    let (_, clips) = desk.film("Locks");
    let tracks = desk.call(PERSON, "timeline_get", json!({}))["tracks"].clone();
    let holds = |t: &Value| t["clips"].as_array().is_some_and(|c| !c.is_empty());
    let held = tracks.as_array().unwrap().iter().find(|t| holds(t)).unwrap();
    let (track, name) = (held["id"].clone(), held["name"].as_str().unwrap());
    let free = tracks.as_array().unwrap().iter().find(|t| !holds(t)).unwrap()["id"].clone();
    desk.call(PERSON, "track_edit", json!({ "action": "update", "track": track, "locked": true }));
    let before = desk.app.session.revision();
    for (tool, a) in [
        ("clip_trim", json!({ "clip": clips[0], "edge": "end", "to": 1 })),
        ("param_set", json!({ "clips": [clips[0]], "values": { "transform.rotation": 2 } })),
        ("clip_remove", json!({ "clips": [clips[0]] })),
    ] {
        let e = desk.fails("Scout", tool, a);
        assert!(e.contains("is locked") && !e.to_lowercase().contains("unlock it"), "{tool}: {e}");
    }
    for a in [json!({ "action": "update", "track": track, "locked": false }), json!({ "action": "update", "track": track, "locked": false, "dry_run": true })] {
        let e = desk.fails("Scout", "track_edit", a);
        assert_eq!(e, format!("Track '{name}' was locked by the person. Only they can unlock it, so it stays as it is."));
    }
    let raw = json!({ "commands": [{ "op": "update_track", "id": track, "patch": { "locked": false } }, { "op": "remove_clips", "ids": [clips[0]] }, { "op": "update_track", "id": track, "patch": { "locked": true } }] });
    assert!(desk.fails("Scout", "apply_commands", raw).contains("locked by the person"));
    assert!(desk.fails("assistant", "track_edit", json!({ "action": "update", "track": track, "locked": false })).contains("locked by the person"));
    assert_eq!(desk.app.session.revision(), before, "nothing changed");
    let seen = desk.call("Scout", "timeline_get", json!({}));
    let shown = seen["tracks"].as_array().unwrap().iter().find(|t| t["id"] == track).unwrap();
    assert_eq!((&shown["locked"], &shown["locked_by"]), (&json!(true), &json!("user")));
    // A lock that an agent set is its own to remove, and not another agent's.
    desk.call("Scout", "track_edit", json!({ "action": "update", "track": free, "locked": true }));
    assert!(desk.fails("Mender", "track_edit", json!({ "action": "update", "track": free, "locked": false })).contains("Only Scout or the person"));
    desk.call("Scout", "track_edit", json!({ "action": "update", "track": free, "locked": false }));
    // The person removes any lock, and then the agent may work there.
    desk.call(PERSON, "track_edit", json!({ "action": "update", "track": track, "locked": false }));
    desk.call("Scout", "clip_trim", json!({ "clip": clips[0], "edge": "end", "to": 1 }));
}

#[test]
fn long_work_of_an_agent_asks_the_rules_first() {
    let desk = Desk::new();
    let (_, clips) = desk.film("Held");
    let s = &desk.app.session;
    s.set_person_present(true);
    let before = s.revision();
    for (tool, a) in [("stabilise", json!({ "clip": clips[0] })), ("track_motion", json!({ "clip": clips[0], "center": [0.5, 0.5], "size": [0.2, 0.2], "follower": clips[1] }))] {
        let said = desk.fails("Scout", tool, a);
        assert!(s.jobs().is_empty() && s.revision() == before, "{tool} started: {said}");
        assert!(said.contains("Scout") || said.contains("hold") || said.contains("person"), "{tool}: {said}");
    }
}

#[test]
fn an_agent_undoes_only_its_own_latest_steps() {
    let desk = Desk::new();
    let (_, clips) = desk.film("Undo");
    desk.call(PERSON, "clip_move", json!({ "clips": [clips[1]], "to": 3 }));
    desk.call("Mender", "clip_update", json!({ "clips": [clips[0]], "name": "By Mender" }));
    desk.call("Scout", "clip_update", json!({ "clips": [clips[0]], "name": "By Scout" }));
    let h = desk.call("Scout", "history", json!({}));
    let by: Vec<&str> = h["steps"].as_array().unwrap().iter().map(|s| s["by"].as_str().unwrap()).collect();
    assert_eq!(by, ["user", "user", "Mender", "Scout"]);
    let yours: Vec<bool> = h["steps"].as_array().unwrap().iter().map(|s| s["yours"].as_bool().unwrap()).collect();
    assert_eq!(yours, [false, false, false, true]);
    // Three steps are asked for, one is its own.
    let done = desk.call("Scout", "undo", json!({ "steps": 3 }));
    assert_eq!(done["steps"].as_array().unwrap().len(), 1);
    assert!(done.get("stopped").is_none(), "it has no more steps of its own, and that is no fault: {done}");
    let name = |d: &Desk| d.call(PERSON, "clip_get", json!({ "clip": clips[0] }))["name"].clone();
    let start = |d: &Desk| d.call(PERSON, "clip_get", json!({ "clip": clips[1] }))["start"].clone();
    assert_eq!((name(&desk), start(&desk)), (json!("By Mender"), json!(3.0)));
    let e = desk.fails("Scout", "undo", json!({}));
    assert_eq!(e, "There is nothing to undo.", "the step of Mender is not Scout's to take back");
    assert_eq!(desk.fails("Mender", "redo", json!({})), "There is nothing to redo.", "the step that Scout took back is not Mender's to bring back");
    desk.call("Mender", "undo", json!({}));
    let e = desk.fails("Mender", "undo", json!({ "steps": 5 }));
    assert_eq!(e, "There is nothing to undo.", "the move of the person is not Mender's to take back");
    assert_eq!(desk.fails("assistant", "undo", json!({})), "There is nothing to undo.");
    assert_eq!(start(&desk), json!(3.0), "the person's move is still there");
    // The person takes back their own latest step, and never a step of an agent.
    desk.call("Scout", "clip_update", json!({ "clips": [clips[0]], "name": "Scout stays" }));
    desk.call(PERSON, "undo", json!({}));
    assert_eq!((name(&desk), start(&desk)), (json!("Scout stays"), json!(2.0)));
    // Who undid is told to everyone who listens.
    let said = Arc::new(parking_lot::Mutex::new(vec![]));
    let hear = said.clone();
    let _sub = desk.app.session.subscribe(move |e| {
        if let vv_engine::Event::Project { who, label, .. } = e {
            hear.lock().push(format!("{who}: {label}"));
        }
    });
    desk.call("Scout", "clip_update", json!({ "clips": [clips[0]], "name": "Again" }));
    desk.call("Scout", "undo", json!({}));
    assert_eq!(said.lock().last().unwrap(), "Scout: Undo Change clips");
}

#[test]
fn show_user_waits_while_the_person_plays_or_drags() {
    let desk = Desk::new();
    desk.film("Show");
    let at = |d: &Desk| d.app.session.player().state().frame;
    // Free: the playhead moves.
    let shown = desk.call("Scout", "show_user", json!({ "time": 1 }));
    assert_eq!((&shown["shown"], at(&desk)), (&json!(true), 25));
    assert!(desk.app.hint().is_none());
    // The person drags a clip.
    desk.app.session.begin_gesture("Move clips");
    let busy = desk.call("Scout", "show_user", json!({ "time": 3, "play": true }));
    assert_eq!(busy["shown"], false);
    assert!(busy["busy"].as_str().unwrap().contains("dragging"), "{busy}");
    assert!(busy["hint"].as_str().unwrap().contains("note is left"), "{busy}");
    assert_eq!(at(&desk), 25, "nothing moved");
    assert!(desk.app.session.in_gesture() && !desk.app.session.player().state().playing);
    let hint = desk.app.hint().unwrap();
    assert_eq!((hint.who.as_str(), hint.text.as_str(), hint.focus.playhead), ("Scout", "Scout wants to show you 0:03 in the timeline.", 75));
    let note = &desk.app.activity.recent(1)[0];
    assert_eq!((note.who.as_str(), note.what.as_str()), ("Scout", "Scout wants to show you 0:03 in the timeline."));
    desk.app.session.end_gesture();
    assert_eq!(desk.app.take_hint().unwrap().focus.playhead, 75);
    assert!(desk.app.hint().is_none());
    // The person plays the film.
    desk.app.session.player().seek(0);
    desk.app.session.player().play();
    assert!(desk.app.session.player().state().playing);
    let busy = desk.call("Scout", "show_user", json!({ "time": 3.5 }));
    assert!(busy["shown"] == false && busy["busy"].as_str().unwrap().contains("playing"), "{busy}");
    assert!(at(&desk) < 60 && desk.app.session.player().state().playing, "the playhead was left alone at {}", at(&desk));
    desk.app.session.player().pause();
    // Playback that the agent started itself is its own to move.
    assert_eq!(desk.call("Scout", "show_user", json!({ "time": 1, "play": true }))["shown"], true);
    assert_eq!(desk.call("Scout", "show_user", json!({ "time": 2 }))["shown"], true);
    assert_eq!(desk.call("Mender", "show_user", json!({ "time": 3 }))["shown"], false);
    desk.app.session.player().pause();
    // The person's own tools are never held back.
    desk.app.session.player().play();
    assert_eq!(desk.call(PERSON, "show_user", json!({ "time": 3, "play": false }))["shown"], true);
}

#[test]
fn answers_say_what_was_set_and_keys_are_written_one_way() {
    let desk = Desk::new();
    let (_, clips) = desk.film("Edges");
    let clip = clips[0].clone();
    let set = desk.call("Scout", "param_set", json!({ "clips": [clip], "values": { "transform.rotation": 2, "transform.opacity": 250 } }));
    let value = |path: &str| set["set"].as_array().unwrap().iter().find(|s| s["path"] == path).unwrap()["value"].clone();
    assert_eq!((set["set"][0]["clip"].clone(), value("transform.rotation")), (clip.clone(), json!(2.0)));
    assert_eq!(value("transform.opacity"), json!(100.0), "the value as it is stored, not as it was asked for");
    // animate takes seconds and value, or frames and v.
    let a = desk.call("Scout", "animate", json!({ "clip": clip, "path": "transform.opacity", "keys": [{ "time": 0, "value": 0 }, { "t": 25, "v": 100 }] }));
    let keys = a["now"]["opacity"]["keys"].as_array().unwrap();
    assert_eq!((keys.len(), &keys[1]["time"], &keys[1]["value"]), (2, &json!(1.0), &json!(100.0)));
    assert!(desk.fails("Scout", "animate", json!({ "clip": clip, "path": "transform.opacity", "keys": [{ "value": 1 }] })).contains("time in seconds or t in frames"));
    assert!(desk.fails("Scout", "animate", json!({ "clip": clip, "path": "transform.opacity", "keys": [{ "time": 1 }] })).contains("value or v"));
    // effect_add takes the same two spellings.
    for keys in [json!([{ "time": 0, "value": 0 }, { "time": 1, "value": 10 }]), json!([{ "t": 0, "v": 0 }, { "t": 25, "v": 10 }])] {
        let made = desk.call("Scout", "effect_add", json!({ "clips": [clip], "kind": "gaussian_blur", "params": { "radius": { "keys": keys } } }));
        let effect = made["added"][0]["effect"].clone();
        let full = desk.call("Scout", "clip_get", json!({ "clip": clip }));
        let e = full["effects"].as_array().unwrap().iter().find(|e| e["id"] == effect).unwrap();
        let k = e["params"]["radius"]["keys"].as_array().unwrap();
        assert_eq!((k.len(), &k[1]["time"], &k[1]["value"]), (2, &json!(1.0), &json!(10.0)), "{e}");
    }
    // sound_level says what the levels are now.
    let track = desk.call("Scout", "timeline_get", json!({}))["tracks"].as_array().unwrap().iter().find(|t| t["kind"] == "audio").unwrap()["id"].clone();
    let l = desk.call("Scout", "sound_level", json!({ "clips": [clip], "tracks": [track], "master": true, "volume": -6, "pan": 0.25, "fade_in": 0.4 }));
    let levels = l["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 3, "{l}");
    assert_eq!((&levels[0]["clip"], &levels[0]["volume"], &levels[0]["pan"], &levels[0]["fade_in"], &levels[0]["fade_out"]), (&clip, &json!(-6.0), &json!(0.25), &json!(0.4), &json!(0.0)));
    assert_eq!((&levels[1]["track"], &levels[1]["volume"]), (&track, &json!(-6.0)));
    assert!(levels[2]["master"].is_number() && levels[2]["pan"] == 0.25, "{l}");
    assert!(l["revision"].is_number());
}

#[test]
fn the_timeline_of_a_long_film_comes_in_small_answers() {
    let desk = Desk::new();
    desk.call(PERSON, "project_create", json!({ "name": "Long", "width": 320, "height": 180, "fps": 24 }));
    let tracks = desk.call(PERSON, "timeline_get", json!({}))["tracks"].clone();
    let video: Vec<Value> = tracks.as_array().unwrap().iter().filter(|t| t["kind"] == "video").map(|t| t["id"].clone()).collect();
    // 50 minutes: 1500 shots of two seconds, and a title over every fifth one.
    let mut all = std::collections::BTreeSet::new();
    for part in 0..5 {
        let mut clips = vec![];
        for i in part * 300..(part + 1) * 300 {
            clips.push(json!({ "generator": "solid", "start": i * 2, "duration": 2, "track": video[0], "name": format!("Shot {i}") }));
            if i % 5 == 0 {
                clips.push(json!({ "generator": "title", "start": i * 2, "duration": 6, "track": video[1], "params": { "text": format!("Chapter {i}") } }));
            }
        }
        let made = desk.call(PERSON, "clip_add", json!({ "clips": clips }));
        all.extend(made["clips"].as_array().unwrap().iter().map(|c| c["id"].as_u64().unwrap()));
    }
    desk.call(PERSON, "marker_edit", json!({ "action": "add", "time": 600, "name": "Second act" }));
    assert_eq!(all.len(), 1800);
    let size = |v: &Value| v.to_string().chars().count();
    // The map of the whole film.
    let map = desk.call("Scout", "timeline_get", json!({ "detail": "outline" }));
    assert!(size(&map) < 4000, "{}", size(&map));
    assert_eq!((&map["clips"], &map["seconds"], &map["markers"][0]["name"]), (&json!(1800), &json!(3000.0), &json!("Second act")));
    let parts = map["parts"].as_array().unwrap();
    assert!(parts.len() <= 24 && parts.iter().map(|p| p["clips"].as_u64().unwrap()).sum::<u64>() == 1800, "{parts:?}");
    assert_eq!(map["tracks"].as_array().unwrap().iter().map(|t| t["clips"].as_u64().unwrap()).sum::<u64>(), 1800);
    // Every way of reading stays under the limit and says where to go on.
    for detail in ["short", "full"] {
        let mut seen = std::collections::BTreeSet::new();
        let mut from = json!(0);
        let mut calls = 0;
        loop {
            let v = desk.call("Scout", "timeline_get", json!({ "detail": detail, "from": from }));
            assert!(size(&v) <= 20_000, "{detail}: {} characters", size(&v));
            for t in v["tracks"].as_array().unwrap() {
                seen.extend(t["clips"].as_array().unwrap().iter().map(|c| c["id"].as_u64().unwrap()));
            }
            calls += 1;
            if v.get("complete").is_none() {
                break;
            }
            assert_eq!(v["complete"], false);
            assert!(v["note"].as_str().unwrap().contains("read on"), "{}", v["note"]);
            assert!(v["next"]["from"].as_f64().unwrap() > from.as_f64().unwrap(), "{} after {from}", v["next"]);
            from = v["next"]["from"].clone();
            assert!(calls < 400, "{detail} does not get anywhere");
        }
        assert_eq!(seen, all, "{detail}: every clip is reached by following next");
    }
    // The first answer without any argument is cut as well.
    let first = desk.call("Scout", "timeline_get", json!({}));
    assert!(size(&first) <= 20_000 && first["complete"] == false && first["next"]["from"].as_f64().unwrap() > 60.0, "{}", first["next"]);
    // A compound clip is a sequence that lies on the timeline. The map names each one once, though picture and sound are two clips.
    let scene = desk.call(PERSON, "sequence_create", json!({ "name": "Scene one", "fps": 24 }))["id"].clone();
    desk.call(PERSON, "clip_add", json!({ "clips": [{ "generator": "solid", "start": 0, "duration": 4 }] }));
    desk.call(PERSON, "sequence_update", json!({ "sequence": map["id"], "active": true }));
    desk.call(PERSON, "clip_add", json!({ "clips": [{ "nested_sequence": scene, "start": 3000, "track": video[0] }] }));
    let map = desk.call("Scout", "timeline_get", json!({ "detail": "outline" }));
    assert_eq!(map["compound_clips"], json!([{ "name": "Scene one", "sequence": scene, "start": 3000.0, "end": 3004.0 }]), "{map}");
    assert!(map["other_sequences"].as_array().unwrap().iter().any(|s| s["id"] == scene) && size(&map) < 4000);
    // A stretch that fits is complete, and a short film is not marked at all.
    let stretch = desk.call("Scout", "timeline_get", json!({ "from": 600, "to": 630 }));
    assert!(stretch.get("complete").is_none() && stretch["markers"][0]["name"] == "Second act");
    assert_eq!(stretch["tracks"].as_array().unwrap().iter().map(|t| t["clips"].as_array().unwrap().len()).sum::<usize>(), 15 + 3);
    let cut = desk.call("Scout", "timeline_get", json!({ "from": 0, "to": 2000 }));
    assert_eq!(cut["next"]["to"], 2000.0, "the end that was asked for is kept");
}

#[test]
fn a_call_that_was_stopped_changes_nothing() {
    // Switching agents off in the settings stops the calls that run, and they must not edit afterwards.
    let desk = Desk::new();
    let (_, clips) = desk.film("Stopped");
    let before = desk.app.session.revision();
    let stopped = CallContext::detached();
    stopped.cancelled.store(true, Ordering::SeqCst);
    for (tool, a) in [
        ("clip_update", json!({ "clips": [clips[0]], "name": "Too late" })),
        ("clip_remove", json!({ "clips": [clips[0]] })),
        ("look_apply", json!({ "clips": [clips[0]], "look": "warm" })),
        ("captions_make", json!({ "text": "Too late" })),
    ] {
        let r = desk.app.call("Scout", tool, &a, &stopped);
        assert!(r.is_error, "{tool}: {:?}", r.structured);
    }
    let r = desk.app.call("Scout", "clip_update", &json!({ "clips": [clips[0]], "name": "Too late" }), &stopped);
    assert_eq!(words(&r), "This call was stopped, so it changed nothing.");
    assert_eq!(desk.app.session.revision(), before);
    // Looking and trying out are still answered.
    assert!(!desk.app.call("Scout", "clip_update", &json!({ "clips": [clips[0]], "name": "Try", "dry_run": true }), &stopped).is_error);
}

#[test]
fn a_long_sequence_as_a_resource_is_a_map() {
    use vv_mcp::{Host, ResourceBody};
    let desk = Desk::new();
    desk.call(PERSON, "project_create", json!({ "name": "Long", "width": 320, "height": 180, "fps": 24 }));
    let host = vv_tools::AgentHost::new(desk.app.clone());
    let read = |uri: &str| match host.read(uri).unwrap().1 {
        ResourceBody::Text(t) => t,
        _ => panic!("text expected"),
    };
    let clips: Vec<Value> = (0..12).map(|i| json!({ "generator": "solid", "start": i * 2, "duration": 2 })).collect();
    desk.call(PERSON, "clip_add", json!({ "clips": clips }));
    let short: Value = serde_json::from_str(&read("vouy-video://timeline")).unwrap();
    assert!(short.get("note").is_none() && short["tracks"].as_array().unwrap().iter().any(|t| t["clips"].as_array().is_some_and(|c| c.len() == 12)), "{short}");
    for part in 0..3 {
        let clips: Vec<Value> = (0..300).map(|i| json!({ "generator": "solid", "start": 24 + (part * 300 + i) * 2, "duration": 2 })).collect();
        desk.call(PERSON, "clip_add", json!({ "clips": clips }));
    }
    let id = desk.app.session.project().active().id;
    for uri in ["vouy-video://timeline".to_string(), format!("vouy-video://sequence/{id}")] {
        let text = read(&uri);
        assert!(text.chars().count() <= 20_000, "{uri}: {} characters", text.chars().count());
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!((&v["detail"], &v["clips"]), (&json!("outline"), &json!(912)));
        assert!(v["note"].as_str().unwrap().contains("timeline_get"));
    }
}
