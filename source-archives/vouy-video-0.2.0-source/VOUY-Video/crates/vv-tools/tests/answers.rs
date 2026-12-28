//! An agent that read the film once goes on from the answers to its edits. The test keeps a reading, brings it up to date
//! from each answer alone, by the rules that the guide gives, and compares it with a new reading.

use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_connect::permissions::{Policy, Rule, Scope};
use vv_engine::Folders;
use vv_mcp::{CallContext, Content, ToolResult};
use vv_tools::App;

const PERSON: &str = "user";
const FPS: f64 = 25.0;

struct Room {
    dir: PathBuf,
    app: Arc<App>,
}

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-answers-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), false).unwrap();
        let mut policy = Policy { folders: vec![dir.join("work")], ..Default::default() };
        policy.rules.insert(Scope::Files, Rule::Allow);
        policy.rules.insert(Scope::Destroy, Rule::Allow);
        app.approvals.set_policy(policy);
        Room { dir, app }
    }

    fn try_as(&self, who: &str, tool: &str, a: Value) -> ToolResult {
        self.app.call(who, tool, &a, &CallContext::detached())
    }

    fn as_who(&self, who: &str, tool: &str, a: Value) -> Value {
        let r = self.try_as(who, tool, a.clone());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        self.as_who("tester", tool, a)
    }

    fn fails(&self, tool: &str, a: Value) -> String {
        let r = self.try_as("tester", tool, a.clone());
        assert!(r.is_error, "{tool} {a} should fail: {:?}", r.structured);
        match &r.content[0] {
            Content::Text(t) => t.clone(),
            c => panic!("{c:?}"),
        }
    }

    fn file(&self, name: &str) -> String {
        self.dir.join("work").join(name).to_string_lossy().into_owned()
    }

    /// The film as somebody else reads it, so that nothing about the tester's own knowledge changes.
    fn read(&self) -> Film {
        let state = self.as_who("reader", "project_state", json!({}));
        let mut film = Film { name: state["name"].clone(), notes: state["notes"].clone(), active: state["active_sequence"].clone(), ..Default::default() };
        for s in state["sequences"].as_array().unwrap() {
            let v = self.as_who("reader", "timeline_get", json!({ "sequence": s["id"], "max_chars": 200_000 }));
            assert!(v.get("complete").is_none(), "the film of the test is short enough for one answer");
            let notes = self.as_who("reader", "notes", json!({ "sequence": s["id"] }));
            film.sequences.insert(num(&s["id"]), Sequence::of(&v, &notes["notes"]));
        }
        let media = self.as_who("reader", "media_list", json!({}));
        film.media = named(&media["media"], "id").into_iter().map(|(k, mut v)| {
            v.retain(|k, _| k != "offline");
            (k, v)
        }).collect();
        film.bins = named(&state["bins"], "id").into_iter().map(|(k, v)| (k, v["name"].clone())).collect();
        film.multicams = named(&state["multicams"], "id").into_iter().map(|(k, v)| (k, v["name"].clone())).collect();
        film
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn num(v: &Value) -> u64 {
    v.as_u64().unwrap_or_else(|| panic!("{v} is no id"))
}

fn seconds(frames: i64) -> Value {
    json!((frames as f64 / FPS * 1000.0).round() / 1000.0)
}

fn frames(v: &Value) -> i64 {
    (v.as_f64().unwrap_or_else(|| panic!("{v} is no time")) * FPS).round() as i64
}

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

type Thing = Map<String, Value>;

fn named(v: &Value, key: &str) -> BTreeMap<u64, Thing> {
    list(v).iter().map(|x| (num(&x[key]), x.as_object().unwrap().clone())).collect()
}

/// Everything that timeline_get and notes say about a sequence.
#[derive(Clone, Debug, Default, PartialEq)]
struct Sequence {
    head: Thing,
    tracks: Vec<(u64, Thing)>,
    clips: BTreeMap<u64, Thing>,
    /// Times are kept as the distance from the clips that they join.
    transitions: BTreeMap<u64, Thing>,
    scenes: BTreeMap<u64, Thing>,
    chapters: BTreeMap<u64, Value>,
    markers: BTreeMap<u64, Thing>,
    notes: BTreeMap<u64, Thing>,
}

impl Sequence {
    fn of(v: &Value, notes: &Value) -> Sequence {
        let mut s = Sequence::default();
        for k in ["name", "settings", "seconds", "marks"] {
            if !v[k].is_null() {
                s.head.insert(k.into(), v[k].clone());
            }
        }
        for t in list(&v["tracks"]) {
            let id = num(&t["id"]);
            for c in list(&t["clips"]) {
                let mut c = c.as_object().unwrap().clone();
                c.insert("track".into(), t["id"].clone());
                s.clips.insert(num(&c["id"]), c);
            }
            for x in list(&t["transitions"]) {
                let mut x = x.as_object().unwrap().clone();
                x.insert("track".into(), t["id"].clone());
                s.transitions.insert(num(&x["id"]), x);
            }
            let mut t = t.as_object().unwrap().clone();
            t.retain(|k, _| k != "clips" && k != "transitions");
            s.tracks.push((id, t));
        }
        s.scenes = named(&v["scenes"], "id");
        for x in s.scenes.values_mut() {
            x.remove("number");
        }
        s.chapters = named(&v["chapters"], "id").into_iter().map(|(k, c)| (k, c["name"].clone())).collect();
        s.markers = named(&v["markers"], "id");
        s.notes = named(notes, "id");
        for n in s.notes.values_mut() {
            let answers = list(n.get("answers").unwrap_or(&Value::Null)).len();
            n.insert("answers".into(), n.get("answers").filter(|a| a.is_u64()).cloned().unwrap_or(json!(answers)));
            n.retain(|k, _| ["id", "time", "text", "by", "answers"].contains(&k.as_str()));
        }
        s
    }

    /// The cut or the edge that a transition lies on, as a frame.
    fn cut(&self, x: &Thing) -> i64 {
        let at = |side: &str, i: usize| x.get(side).and_then(Value::as_u64).and_then(|id| self.clips.get(&id)).map(|c| c["frames"][i].as_i64().unwrap());
        at("left", 1).or(at("right", 0)).unwrap_or(0)
    }

    fn follow(&mut self, c: &Value) {
        for k in ["name", "settings", "seconds", "marks"] {
            match c.get(k) {
                Some(Value::Null) => drop(self.head.remove(k)),
                Some(v) => drop(self.head.insert(k.into(), v.clone())),
                None => {}
            }
        }
        // Transitions stay at their clips.
        let cuts: BTreeMap<u64, i64> = self.transitions.iter().map(|(id, x)| (*id, self.cut(x))).collect();
        let holds = |r: &Value, start: i64| start >= frames(&r["from"]) && r.get("to").is_none_or(|t| start < frames(t));
        let on = |r: &Value, x: &Thing| list(&r["tracks"]).contains(&x["track"]) && !list(&r["except"]).contains(&x["id"]);
        let gone = |k: &str| list(&c[k]["gone"]).iter().map(num).collect::<BTreeSet<u64>>();
        self.clips.retain(|_, x| !list(&c["cleared"]).iter().any(|r| on(r, x) && holds(r, x["frames"][0].as_i64().unwrap())));
        for x in self.clips.values_mut() {
            let [a, b] = [0, 1].map(|i| x["frames"][i].as_i64().unwrap());
            let by: i64 = list(&c["moved"]).iter().filter(|r| on(r, x) && holds(r, a)).map(|r| r["by_frames"].as_i64().unwrap()).sum();
            for (k, v) in [("frames", json!([a + by, b + by])), ("start", seconds(a + by)), ("end", seconds(b + by))] {
                x.insert(k.into(), v);
            }
        }
        let lost = gone("tracks");
        self.tracks.retain(|t| !lost.contains(&t.0));
        self.transitions.retain(|_, x| !lost.contains(&num(&x["track"])));
        for t in list(&c["tracks"]["changed"]) {
            for id in ids(&t) {
                merge(&mut self.tracks.iter_mut().find(|x| x.0 == id).expect("a changed track is known").1, &t);
            }
        }
        for t in list(&c["tracks"]["new"]) {
            let mut x = t.as_object().unwrap().clone();
            let at = x.remove("index").unwrap().as_u64().unwrap() as usize;
            self.tracks.insert(at, (num(&t["id"]), x));
        }
        if let Some(o) = c["track_order"].as_array() {
            self.tracks.sort_by_key(|t| o.iter().position(|x| num(x) == t.0));
        }
        update(&mut self.clips, &c["clips"]);
        self.clips.retain(|_, x| !lost.contains(&num(&x["track"])));
        let lost = gone("transitions");
        self.transitions.retain(|id, _| !lost.contains(id));
        let mut fresh = BTreeSet::new();
        for x in list(&c["transitions"]["new"]).iter().chain(&list(&c["transitions"]["changed"])) {
            fresh.insert(num(&x["id"]));
            self.transitions.insert(num(&x["id"]), x.as_object().unwrap().clone());
        }
        let now: BTreeMap<u64, i64> = self.transitions.iter().map(|(id, x)| (*id, self.cut(x))).collect();
        for (id, x) in self.transitions.iter_mut().filter(|x| !fresh.contains(x.0)) {
            let by = now[id] - cuts[id];
            for k in ["start", "end"] {
                let v = seconds(frames(&x[k]) + by);
                x.insert(k.into(), v);
            }
        }
        for (things, key, places) in [(&mut self.scenes, "scenes", &["start", "end"][..]), (&mut self.markers, "markers", &["time"]), (&mut self.notes, "notes", &["time"])] {
            for x in things.values_mut() {
                let start = frames(&x[places[0]]);
                let by: i64 = list(&c["moved"]).iter().filter(|r| r[key].as_u64().is_some() && !list(&r["except"]).contains(&x["id"]) && holds(r, start)).map(|r| r["by_frames"].as_i64().unwrap()).sum();
                for k in places {
                    let v = seconds(frames(&x[*k]) + by);
                    x.insert((*k).into(), v);
                }
            }
            update(things, &c[key]);
        }
        for x in list(&c["chapters"]["new"]).iter().chain(&list(&c["chapters"]["changed"])) {
            for id in ids(x) {
                self.chapters.insert(id, x["name"].clone());
            }
        }
        let lost = gone("chapters");
        self.chapters.retain(|id, _| !lost.contains(id));
    }
}

fn ids(v: &Value) -> Vec<u64> {
    v.get("ids").map_or_else(|| vec![num(&v["id"])], |l| list(l).iter().map(num).collect())
}

/// Only the keys that differ are named, and null means that a key is gone.
fn merge(x: &mut Thing, now: &Value) {
    for (k, v) in now.as_object().unwrap() {
        match (k.as_str(), v) {
            ("id" | "ids" | "what" | "settings", _) => {}
            (_, Value::Null) => drop(x.remove(k)),
            _ => drop(x.insert(k.clone(), v.clone())),
        }
    }
}

/// New clips that the answer lists in full under `clips` stand in `listed` with their ids and their track.
fn with_listed(changed: &Value, answer: &Value) -> Value {
    let mut all: Vec<Value> = list(&answer["clips"]);
    all.extend(list(&answer["results"]).iter().flat_map(|r| list(&r["result"]["clips"])));
    let mut c = changed.clone();
    for s in c["sequences"].as_array_mut().into_iter().flatten() {
        for l in list(&s["clips"]["listed"]) {
            for id in list(&l["ids"]) {
                let mut x = all.iter().rfind(|x| x["id"] == id).unwrap_or_else(|| panic!("{id} is not in the answer")).clone();
                x["track"] = l["track"].clone();
                match s["clips"]["new"].as_array_mut() {
                    Some(n) => n.push(x),
                    None => s["clips"]["new"] = json!([x]),
                }
            }
        }
    }
    c
}

fn update(things: &mut BTreeMap<u64, Thing>, c: &Value) {
    for id in list(&c["gone"]) {
        assert!(things.remove(&num(&id)).is_some(), "{id} is gone, and nobody knew it");
    }
    for x in list(&c["changed"]) {
        for id in ids(&x) {
            merge(things.get_mut(&id).unwrap_or_else(|| panic!("{id} changed, and nobody knew it")), &x);
        }
    }
    for x in list(&c["new"]) {
        let mut own = x.as_object().unwrap().clone();
        own.remove("number");
        assert!(things.insert(num(&x["id"]), own).is_none(), "{} is not new", x["id"]);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Film {
    name: Value,
    notes: Value,
    active: Value,
    sequences: BTreeMap<u64, Sequence>,
    media: BTreeMap<u64, Thing>,
    bins: BTreeMap<u64, Value>,
    multicams: BTreeMap<u64, Value>,
}

impl Film {
    /// Uses nothing but the answer. What is new is only named there, a sequence or a file, and has to be read.
    fn follow(&mut self, c: &Value, room: &Room) {
        assert!(c.get("left_out").is_none(), "{c}");
        for (k, v) in [("project_name", &mut self.name), ("project_notes", &mut self.notes), ("active_sequence", &mut self.active)] {
            if let Some(x) = c.get(k) {
                *v = x.clone();
            }
        }
        for id in list(&c["gone_sequences"]) {
            assert!(self.sequences.remove(&num(&id)).is_some());
        }
        let mut read = None;
        for s in list(&c["sequences"]) {
            assert!(s.get("left_out").is_none(), "{s}");
            let id = num(&s["id"]);
            if s["new"] == json!(true) {
                let now = read.get_or_insert_with(|| room.read()).sequences[&id].clone();
                assert_eq!((s["clips"].as_u64(), &s["seconds"]), (Some(now.clips.len() as u64), &now.head["seconds"]));
                self.sequences.insert(id, now);
            } else if s["title"] != json!(true) {
                self.sequences.get_mut(&id).unwrap_or_else(|| panic!("sequence {id} changed, and nobody knew it")).follow(&s);
            }
        }
        for m in list(&c["media"]["new"]) {
            let id = num(&m["id"]);
            self.media.insert(id, read.get_or_insert_with(|| room.read()).media[&id].clone());
        }
        let mut media = c["media"].clone();
        if let Some(o) = media.as_object_mut() {
            o.remove("new");
        }
        update(&mut self.media, &media);
        for (things, key) in [(&mut self.bins, "bins"), (&mut self.multicams, "multicams")] {
            for x in list(&c[key]["new"]).iter().chain(&list(&c[key]["changed"])) {
                things.insert(num(&x["id"]), x["name"].clone());
            }
            for id in list(&c[key]["gone"]) {
                things.remove(&num(&id));
            }
        }
    }

    fn compare(&self, now: &Film, what: &str) {
        for (id, s) in &now.sequences {
            let Some(mine) = self.sequences.get(id) else { panic!("{what}: sequence {id} was not told") };
            assert_eq!(mine.clips.keys().collect::<Vec<_>>(), s.clips.keys().collect::<Vec<_>>(), "{what}: the clips of sequence {id}");
            for (k, c) in &s.clips {
                assert_eq!(&mine.clips[k], c, "{what}: clip {k}");
            }
            assert_eq!(mine, s, "{what}: sequence {id}");
        }
        assert_eq!(self, now, "{what}");
    }
}

/// An agent that knows the film from one reading and from its answers.
struct Editor<'a> {
    room: &'a Room,
    film: Film,
    used: BTreeSet<String>,
    /// In a long test every fault is told at the end, not only the first one.
    faults: Option<Vec<String>>,
}

impl Editor<'_> {
    fn new(room: &Room) -> Editor<'_> {
        room.call("timeline_get", json!({}));
        Editor { room, film: room.read(), used: BTreeSet::new(), faults: None }
    }

    fn take(&mut self, tool: &str, a: &Value, v: &Value) {
        let mut others = v["others"].clone();
        // What someone else made and this call then changed can only be read as it is after both.
        let mut read = BTreeSet::new();
        for s in others["sequences"].as_array_mut().into_iter().flatten().filter(|s| s["new"] == json!(true)) {
            if let Some(after) = list(&v["changed"]["sequences"]).iter().find(|c| c["id"] == s["id"]) {
                read.insert(num(&s["id"]));
                s["clips"] = self.room.app.session.project().sequence(num(&s["id"])).map_or(0, |s| s.clips().count()).into();
                s["seconds"] = after["seconds"].clone();
            }
        }
        if !others.is_null() {
            self.film.follow(&others, self.room);
        }
        if let Some(c) = v.get("changed") {
            let mut c = with_listed(c, v);
            if let Some(l) = c["sequences"].as_array_mut() {
                l.retain(|s| !read.contains(&num(&s["id"])));
            }
            self.film.follow(&c, self.room);
        }
        self.film.compare(&self.room.read(), &format!("{tool} {a} answered {v}"));
        self.used.insert(tool.to_string());
    }

    /// Makes an edit and goes on from its answer alone.
    fn edit(&mut self, tool: &str, a: Value) -> Value {
        if self.faults.is_none() {
            return self.make(tool, a);
        }
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.make(tool, a.clone())));
        done.unwrap_or_else(|e| {
            let said = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            self.faults.as_mut().unwrap().push(said.chars().take(3000).collect());
            self.used.insert(tool.to_string());
            // From here on with a film that is known again.
            self.film = self.room.read();
            self.room.call("timeline_get", json!({}));
            Value::Null
        })
    }

    fn make(&mut self, tool: &str, a: Value) -> Value {
        let before = self.room.app.session.project();
        let v = self.room.call(tool, a.clone());
        let same = Arc::ptr_eq(&before, &self.room.app.session.project());
        assert!(same || v.get("changed").is_some(), "{tool} {a} changed the film and does not say what: {v}");
        assert!(same || v["revision"] == json!(self.room.app.session.revision()), "{tool}: {v}");
        self.take(tool, &a, &v);
        v
    }

    fn clips(&self, pick: impl Fn(&Thing) -> bool) -> Vec<Value> {
        let s = &self.film.sequences[&num(&self.film.active)];
        let mut v: Vec<&Thing> = s.clips.values().filter(|c| pick(c)).collect();
        v.sort_by_key(|c| c["frames"][0].as_i64());
        v.into_iter().map(|c| c["id"].clone()).collect()
    }
}

fn shows(kind: &str) -> impl Fn(&Thing) -> bool + '_ {
    move |c| c["content"]["type"] == kind
}

#[test]
fn a_reading_and_the_answers_are_enough_for_every_edit() {
    let room = Room::new();
    room.call("project_create", json!({ "name": "Answers", "width": 320, "height": 180, "fps": 25 }));
    let mut e = Editor::new(&room);
    e.faults = Some(vec![]);

    // Footage of its own: colours that move, with music.
    let made = e.edit("clip_add", json!({ "clips": [
        { "generator": "solid", "start": 0, "duration": 2, "params": { "color": "#802020" } }, { "generator": "gradient", "duration": 2 }, { "generator": "solid", "duration": 2, "params": { "color": "#204080" } },
        { "generator": "title", "start": 0.5, "duration": 5, "params": { "text": "Footage" } }] }));
    let id = |i: usize| made["clips"][i]["id"].clone();
    e.edit("animate", json!({ "clip": id(3), "path": "transform.position", "keys": [{ "time": 0, "value": [-60, 0] }, { "time": 5, "value": [60, 20] }] }));
    e.edit("music_make", json!({ "mood": "electronic", "seconds": 6 }));
    room.call("export", json!({ "path": room.file("take.mp4"), "speed": "ultrafast" }));
    let added = e.edit("media_import", json!({ "paths": [room.file("take.mp4")] }));
    let take = added["added"][0]["id"].clone();
    e.edit("media_analyse", json!({ "media": [take] }));
    let words: Vec<Value> = "well we went down to the harbour and um the boats were gone".split(' ').enumerate().map(|(i, w)| json!({ "text": w, "start": i as f64 * 0.4, "end": i as f64 * 0.4 + 0.35 })).collect();
    e.edit("media_transcript", json!({ "media": take, "words": words }));
    e.edit("media_update", json!({ "media": [take], "tags": ["boats"], "rating": 4 }));
    let bin = e.edit("bin_edit", json!({ "action": "add", "name": "Harbour" }))["bin"].clone();
    e.edit("media_update", json!({ "media": [take], "bin": bin }));
    e.edit("bin_edit", json!({ "action": "rename", "bin": bin, "name": "Port" }));

    // A film from it.
    e.edit("sequence_create", json!({ "name": "Film", "width": 320, "height": 180, "fps": 25 }));
    let made = e.edit("clip_add", json!({ "clips": [{ "media": take, "in": 0, "out": 5.2 }, { "media": take, "in": 1, "out": 4 }, { "media": take, "in": 2, "out": 5, "name": "Third" }, { "media": take, "in": 0, "out": 2 }, { "media": take, "in": 3, "out": 6 }] }));
    let v: Vec<Value> = made["clips"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect();
    e.edit("words_cut", json!({ "text": "um", "from": 0, "to": 5 }));
    e.edit("words_move", json!({ "text": "the boats", "before_text": "well we went down to the harbour and the", "from": 0, "to": 5 }));
    e.edit("speech_clean", json!({}));
    e.edit("undo", json!({ "steps": 2 }));
    e.edit("redo", json!({}));
    e.edit("undo", json!({ "steps": 2 }));
    let plan = room.call("speech_clean", json!({ "apply": false }))["plan"].clone();
    e.edit("plan_apply", json!({ "plan": plan }));
    e.edit("undo", json!({}));
    e.edit("scene_edit", json!({ "action": "propose" }));
    e.edit("scene_edit", json!({ "action": "set", "scenes": [{ "name": "Quay", "start": 0, "end": 5 }, { "name": "Boats", "start": 5, "end": 8 }, { "name": "Night", "start": 8, "end": 16 }], "chapters": [] }));
    let s: Vec<Value> = e.film.sequences[&num(&e.film.active)].scenes.keys().map(|k| json!(k)).collect();
    let chapter = e.edit("chapter_edit", json!({ "action": "add", "name": "One", "first_scene": s[1] }));
    assert!(chapter["changed"].is_object());
    e.edit("scene_edit", json!({ "action": "split", "scene": s[2], "time": 12, "name": "Dawn" }));
    e.edit("scene_edit", json!({ "action": "update", "scene": s[0], "note": "Slow" }));
    e.edit("marker_edit", json!({ "action": "add", "time": 9, "duration": 2, "name": "Later" }));
    e.edit("note_edit", json!({ "action": "add", "at": 10, "text": "Is this too long?" }));

    // Moves of all kinds.
    e.edit("clip_split", json!({ "times": [1, 2.4, 6.4] }));
    e.edit("clip_trim", json!({ "clip": v[1], "edge": "start", "to": 6, "mode": "ripple" }));
    e.edit("clip_trim", json!({ "clip": v[3], "edge": "end", "to": 15, "mode": "roll" }));
    e.edit("clip_slip", json!({ "clip": v[2], "mode": "slip", "seconds": -0.4 }));
    e.edit("clip_slip", json!({ "clip": v[2], "mode": "slide", "seconds": 0.2 }));
    e.edit("clip_speed", json!({ "clip": v[0], "speed": 0.5 }));
    e.edit("clip_move", json!({ "clips": [v[4]], "by": 3 }));
    e.edit("clip_move", json!({ "clips": [v[4]], "to": 0, "placement": "insert" }));
    e.edit("clip_move", json!({ "clips": [v[3]], "by": 1, "tracks_up": 1, "copy": true }));
    e.edit("timeline_range", json!({ "action": "insert_space", "from": 4, "to": 6 }));
    e.edit("timeline_range", json!({ "action": "extract", "from": 1, "to": 2 }));
    e.edit("timeline_range", json!({ "action": "lift", "from": 8, "to": 9 }));
    let main = e.film.sequences[&num(&e.film.active)].clips[&num(&v[2])]["track"].clone();
    e.edit("timeline_range", json!({ "action": "close_gaps", "tracks": [main] }));
    e.edit("clip_remove", json!({ "clips": [v[1]], "ripple": true }));
    e.edit("clip_update", json!({ "clips": [v[2]], "name": "Third take", "enabled": false, "note": "Dark" }));
    e.edit("clip_update", json!({ "clips": [v[2]], "enabled": true }));
    let pictures = e.clips(|c| c["track"] == main);
    e.edit("clip_group", json!({ "action": "group", "clips": [pictures[0], pictures[1]] }));
    e.edit("clip_group", json!({ "action": "ungroup", "clips": [pictures[0], pictures[1]] }));

    // Pictures.
    let fx = e.edit("effect_add", json!({ "clips": [pictures[0], pictures[1]], "kind": "gaussian_blur", "params": { "radius": 4 } }));
    e.edit("effect_update", json!({ "effect": fx["added"][0]["effect"], "enabled": false }));
    e.edit("clip_copy_look", json!({ "from": pictures[0], "to": [pictures[2]] }));
    e.edit("param_set", json!({ "clips": pictures, "values": { "transform.scale": [110, 110] } }));
    e.edit("mask_edit", json!({ "action": "add", "clip": pictures[0], "shape": "ellipse" }));
    e.edit("follow_sound", json!({ "clip": pictures[0], "path": "transform.scale", "quiet": [100, 100], "loud": [120, 120] }));
    e.edit("look_apply", json!({ "id": "look/teal-orange" }));
    e.edit("motion_apply", json!({ "id": "motion/slow-push-in", "clips": [pictures[1]] }));
    e.edit("graph_set", json!({ "clip": pictures[2], "graph": { "nodes": [{ "id": 1, "kind": "source", "position": [0, 0] }, { "id": 2, "kind": { "effect": "gaussian_blur" }, "params": { "radius": 8 }, "inputs": [1], "position": [200, 0] }], "output": 2 } }));
    e.edit("color_match", json!({ "reference": pictures[0], "clips": [pictures.last().unwrap()] }));
    e.edit("stabilise", json!({ "clip": pictures[1] }));
    let on = e.film.sequences[&num(&e.film.active)].clips[&num(&pictures[1])].clone();
    let mask = e.edit("mask_edit", json!({ "action": "add", "clip": pictures[1], "shape": "rectangle" }))["mask"].clone();
    e.edit("track_motion", json!({ "clip": pictures[1], "time": on["start"], "center": [0.5, 0.5], "size": [0.3, 0.3], "mask": mask }));
    let joined = e.edit("transition_add", json!({ "kind": "cross_dissolve", "track": main, "every": true, "seconds": 0.4 }));
    assert!(joined["transitions"].as_array().is_some_and(|t| !t.is_empty()), "{joined}");
    let t = e.film.sequences[&num(&e.film.active)].transitions.keys().next().copied().unwrap();
    e.edit("transition_update", json!({ "transition": t, "seconds": 0.2, "kind": "dip_to_color" }));
    // What moves takes its transitions along.
    e.edit("timeline_range", json!({ "action": "insert_space", "from": 0, "to": 1 }));

    // Titles, captions and sound.
    let title = e.edit("title_add", json!({ "id": "title/cinema-wide", "start": 1, "seconds": 3, "fields": { "title": "The harbour" } }));
    let title = title["clips"][0]["id"].clone();
    e.edit("title_text", json!({ "clip": title, "text": "The port" }));
    let layers = list(&e.film.sequences[&num(&e.film.active)].clips[&num(&title)]["content"]["layers"]);
    e.edit("param_set", json!({ "clips": [layers[0]["id"]], "values": { "transform.opacity": 80 } }));
    e.edit("clip_group", json!({ "action": "unnest", "clips": [title] }));
    e.edit("title_gather", json!({}));
    let chart = e.edit("chart_make", json!({ "text": "Season,Boats\nWinter,18\nSpring,34\nSummer,62", "start": 1 }));
    e.edit("title_redraw", json!({ "clips": [chart["clip"]["id"]], "fields": { "color": "#e76624" } }));
    e.edit("batch", json!({ "calls": [
        { "tool": "chart_make", "args": { "text": "Place,Boats\nNorth,12\nSouth,30", "start": 5 }, "as": "chart" },
        { "tool": "title_redraw", "args": { "clips": ["${chart.clip.id}"], "fields": { "color": "#204080" } } }] }));
    e.edit("captions_make", json!({ "lines": [{ "start": 0, "end": 1, "text": "Hi" }, { "start": 1, "end": 2, "text": "There" }] }));
    let line = e.clips(shows("caption"))[0].clone();
    e.edit("captions_edit", json!({ "lines": [{ "id": line, "text": "Hello" }] }));
    room.call("captions_file", json!({ "action": "export", "path": room.file("a.srt") }));
    e.edit("captions_file", json!({ "action": "import", "path": room.file("a.srt") }));
    let sounds = e.clips(|c| c.get("link").is_some_and(Value::is_u64) && !pictures.contains(&c["id"]));
    e.edit("sound_level", json!({ "clips": sounds, "volume": -6 }));
    e.edit("sound_effect_add", json!({ "kind": "compressor", "tracks": [main] }));
    e.edit("sound_level", json!({ "master": true, "volume": -2 }));
    e.edit("music_make", json!({ "mood": "calm", "seconds": 8, "start": 2 }));
    e.edit("sound_add", json!({ "id": "sound/whoosh-soft", "times": [3] }));
    e.edit("sound_design", json!({}));
    e.edit("music_duck", json!({}));
    e.edit("cut_to_beat", json!({}));
    e.edit("b_roll", json!({}));

    // Tracks and sequences.
    let track = e.edit("track_edit", json!({ "action": "add", "kind": "video", "name": "Signs" }))["track"].clone();
    e.edit("track_edit", json!({ "action": "update", "track": track, "hidden": true, "group": "title" }));
    e.edit("track_edit", json!({ "action": "move", "track": track, "index": 0 }));
    e.edit("track_edit", json!({ "action": "remove", "track": track }));
    e.edit("sequence_update", json!({ "name": "Port film", "mark_in": 1, "mark_out": 6 }));
    e.edit("sequence_update", json!({ "clear_marks": true }));
    e.edit("project_update", json!({ "name": "Port", "notes": "For the harbour office." }));
    e.edit("apply_commands", json!({ "commands": [{ "op": "update_clips", "ids": [pictures[0]], "patch": { "name": "Raw" } }] }));
    e.edit("layout_apply", json!({ "layout": "side_by_side", "clips": [pictures[0], pictures[2]] }));
    e.edit("batch", json!({ "calls": [
        { "tool": "clip_add", "args": { "clips": [{ "generator": "solid", "duration": 1 }] }, "as": "end" },
        { "tool": "clip_update", "args": { "clips": ["${end.clips.0.id}"], "name": "End" } },
        { "tool": "marker_edit", "args": { "action": "add", "time": 3, "name": "Here" } }] }));
    e.edit("tool_run", json!({ "name": "marker_edit", "arguments": { "action": "add", "time": 4, "name": "There" } }));
    let copy = e.edit("sequence_duplicate", json!({}))["sequence"].clone();
    e.edit("sequence_remove", json!({ "sequence": copy }));
    e.edit("reframe", json!({ "format": "square" }));
    e.edit("highlights", json!({ "source": take, "count": 1, "min_seconds": 2, "max_seconds": 4 }));
    e.edit("storyboard", json!({ "script": "A boat leaves the harbour.\n\nThe sea is calm.", "seconds": 8, "place": true }));
    e.edit("template_use", json!({ "id": room.call("library_search", json!({ "kind": "template" }))["items"][0]["id"], "media": [take] }));
    e.edit("film_make", json!({ "style": "montage", "seconds": 6 }));

    // Papers.
    e.edit("paper_edit", json!({ "action": "script", "script": "# Harbour\nA boat leaves the harbour.\n\nThe sea is calm.", "seconds": 8, "drawn": true }));
    let card = e.edit("scene_lay", json!({ "speak": false }))["card"].clone();
    e.edit("scene_lay", json!({ "card": card, "speak": false }));

    // Cameras.
    std::fs::copy(room.file("take.mp4"), room.file("second.mp4")).unwrap();
    let second = e.edit("media_import", json!({ "paths": [room.file("second.mp4")] }))["added"][0]["id"].clone();
    let cams = e.edit("multicam_create", json!({ "media": [take, second], "name": "Two" }));
    let cams = cams["result"]["multicam"].clone();
    e.edit("sequence_create", json!({ "name": "Cameras", "width": 320, "height": 180, "fps": 25 }));
    let cam = e.edit("clip_add", json!({ "clips": [{ "multicam": cams }] }))["clips"][0]["id"].clone();
    e.edit("multicam_switch", json!({ "clip": cam, "time": 2, "angle": 1 }));
    e.edit("speakers_switch", json!({ "clip": cam }));
    e.edit("zoom_to", json!({ "clip": cam, "places": [{ "time": 1, "place": [0.7, 0.3] }] }));
    e.edit("variants_make", json!({ "shapes": ["1:1"] }));

    // The upload.
    e.edit("sequence_create", json!({ "name": "Upload", "width": 320, "height": 180, "fps": 25 }));
    e.edit("clip_add", json!({ "clips": [{ "generator": "solid", "start": 0, "duration": 200 }] }));
    for (time, name) in [(3, "One"), (60, "Two"), (64, "Slip"), (120, "Three")] {
        e.edit("marker_edit", json!({ "action": "add", "time": time, "name": name }));
    }
    e.edit("publish_text", json!({ "set_markers": true }));

    // Files.
    std::fs::rename(room.file("take.mp4"), room.file("moved.mp4")).unwrap();
    e.edit("media_relink", json!({ "media": take, "path": room.file("moved.mp4") }));
    e.edit("media_remove", json!({ "media": [take, second] }));

    // No editing tool may be missing here without a reason.
    let not_here = [
        ("project_create", "opens another film"),
        ("project_open", "opens another film"),
        ("generate", "needs a service and a key"),
        ("voice_make", "needs a voice model"),
        ("media_transcribe", "needs a speech model"),
    ];
    let keeps = ["project_save", "project_collect", "export", "export_batch", "export_status", "export_still", "export_timeline", "job_status", "media_proxy", "server_call", "model_install", "recipe_save", "work_ask", "work_tell", "ask_editor", "play_control", "show"];
    let missing: Vec<String> = room.app.tools().into_iter().filter(|t| !t.annotations.read_only_hint).map(|t| t.name).filter(|n| !e.used.contains(n) && !not_here.iter().any(|x| x.0 == n) && !keeps.contains(&n.as_str())).collect();
    assert!(missing.is_empty(), "these change the film and nobody checks their answers: {missing:?}");
    let faults = e.faults.take().unwrap();
    assert!(faults.is_empty(), "{} faults:\n\n{}", faults.len(), faults.join("\n\n"));
}

/// A film of `n` clips of one second on one track, with a scene for each ten.
fn long_film(room: &Room, n: usize) -> Vec<Value> {
    film_of(room, n, 1.0)
}

fn film_of(room: &Room, n: usize, seconds: f64) -> Vec<Value> {
    room.as_who(PERSON, "project_create", json!({ "name": "Long", "width": 320, "height": 180, "fps": 25 }));
    let clips: Vec<Value> = (0..n).map(|i| json!({ "generator": "solid", "start": i, "duration": seconds, "name": format!("Shot {i}") })).collect();
    let made = room.as_who(PERSON, "clip_add", json!({ "clips": clips }));
    let scenes: Vec<Value> = (0..n / 10).map(|i| json!({ "name": format!("Scene {i}"), "start": i * 10, "end": i * 10 + 10 })).collect();
    room.as_who(PERSON, "scene_edit", json!({ "action": "set", "scenes": scenes }));
    made["clips"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect()
}

#[test]
fn what_stays_in_a_stretch_that_changes_is_told_right() {
    let room = Room::new();
    let clips = film_of(&room, 24, 0.5);
    let mut e = Editor::new(&room);
    // Every other clip goes or moves, while something else changes about those between them.
    let [even, odd] = [0, 1].map(|i| clips.iter().skip(i).step_by(2).collect::<Vec<_>>());
    let named = json!({ "tool": "clip_update", "args": { "clips": even, "name": "Stays" } });
    e.edit("batch", json!({ "calls": [{ "tool": "clip_remove", "args": { "clips": odd } }, named] }));
    e.edit("undo", json!({}));
    let shorter = json!({ "tool": "clip_trim", "args": { "clip": clips[5], "edge": "end", "to": 5.4 } });
    e.edit("batch", json!({ "calls": [named, { "tool": "clip_move", "args": { "clips": odd, "by": 0.2 } }, shorter] }));
    e.edit("undo", json!({}));
    // The clips around one that is renamed move, and it does not.
    let calls = |name: &str, by: f64| json!({ "calls": [
        { "tool": "clip_remove", "args": { "clips": [clips[23]] } },
        { "tool": "clip_update", "args": { "clips": [clips[12]], "name": name } },
        { "tool": "clip_trim", "args": { "clip": clips[12], "edge": "start", "to": 12.2 } },
        { "tool": "clip_move", "args": { "clips": &clips[13..23], "by": by } },
        { "tool": "clip_move", "args": { "clips": &clips[8..12], "by": by, "tracks_up": 1 } }] });
    e.edit("batch", calls("Stays", 0.2));
    e.edit("undo", json!({}));
    e.edit("redo", json!({}));
    // A clip goes to another track, and its own track goes.
    let track = |e: &Editor, c: &Value| e.film.sequences[&num(&e.film.active)].clips[&num(c)]["track"].clone();
    let low = track(&e, &clips[2]);
    e.edit("clip_move", json!({ "clips": &clips[2..8], "tracks_up": 1 }));
    let high = track(&e, &clips[2]);
    assert_ne!(low, high);
    e.edit("batch", json!({ "calls": [{ "tool": "clip_move", "args": { "clips": [clips[2]], "tracks_up": -1 } }, { "tool": "track_edit", "args": { "action": "remove", "track": high } }] }));
    assert_eq!(track(&e, &clips[2]), low);
    // Another frame rate counts every place anew, so the whole sequence has to be read.
    let v = room.call("sequence_update", json!({ "fps": 30 }));
    assert_eq!(v["changed"]["sequences"][0]["left_out"]["from"], 0.0, "{v}");
}

#[test]
fn a_change_of_many_clips_is_told_in_a_few_lines() {
    let room = Room::new();
    let clips = long_film(&room, 60);
    let mut e = Editor::new(&room);
    // One second out of the middle moves everything after it by the same amount.
    let v = e.edit("clip_remove", json!({ "clips": [clips[3]], "ripple": true }));
    let s = &v["changed"]["sequences"][0];
    assert_eq!(s["clips"], json!({ "gone": [clips[3]] }));
    assert_eq!(s["moved"].as_array().unwrap().len(), 1, "{s}");
    assert_eq!((&s["moved"][0]["by"], &s["moved"][0]["from"], &s["moved"][0]["clips"]), (&json!(-1.0), &json!(4.0), &json!(56)), "{s}");
    assert!(v["changed"].to_string().len() < 700, "{v}");
    // The same setting on many clips is one line with their ids.
    let v = e.edit("param_set", json!({ "clips": &clips[10..50], "values": { "transform.scale": [120, 120] } }));
    let changed = v["changed"]["sequences"][0]["clips"]["changed"].as_array().unwrap();
    assert_eq!((changed.len(), changed[0]["ids"].as_array().unwrap().len(), &changed[0]["settings"]), (1, 40, &json!(["transform.scale"])), "{v}");
    // Forty changes that are all different do not fit. The rest is counted, and the place to read again is named.
    let calls: Vec<Value> = clips[10..50].iter().enumerate().map(|(i, c)| json!({ "tool": "clip_update", "args": { "clips": [c], "name": format!("Take {i}") } })).collect();
    let v = room.call("batch", json!({ "calls": calls }));
    let s = &v["changed"]["sequences"][0];
    let told = s["clips"]["changed"].as_array().unwrap().len();
    assert!(told <= 30 && s["left_out"]["clips"] == json!(40 - told) && s["left_out"]["to"].as_f64().unwrap() <= 60.0, "{s}");
    // The stretch that it names has all of it.
    let again = room.call("timeline_get", json!({ "from": s["left_out"]["from"], "to": s["left_out"]["to"] }));
    let names: Vec<&str> = again["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).filter_map(|c| c["name"].as_str()).collect();
    let known: Vec<&str> = s["clips"]["changed"].as_array().unwrap().iter().filter_map(|c| c["name"].as_str()).collect();
    assert!((0..40).all(|i| names.contains(&format!("Take {i}").as_str()) || known.contains(&format!("Take {i}").as_str())), "{again}");
}

#[test]
fn a_dry_run_tells_what_would_change() {
    let room = Room::new();
    let clips = long_film(&room, 10);
    let mut e = Editor::new(&room);
    let a = json!({ "clips": [clips[2]], "ripple": true });
    let mut dry = a.clone();
    dry["dry_run"] = true.into();
    let would = room.call("clip_remove", dry);
    let v = e.edit("clip_remove", a);
    assert_eq!(would["changed"], v["changed"]);
    let calls = json!([{ "tool": "clip_update", "args": { "clips": [clips[4]], "name": "Four" } }, { "tool": "marker_edit", "args": { "action": "add", "time": 1, "name": "M" } }]);
    let would = room.call("batch", json!({ "calls": calls, "dry_run": true }));
    let v = e.edit("batch", json!({ "calls": calls }));
    assert_eq!(would["changed"], v["changed"]);
}

#[test]
fn what_someone_else_changed_comes_with_the_next_answer_and_only_once() {
    let room = Room::new();
    let clips = long_film(&room, 20);
    let mut e = Editor::new(&room);
    let known = room.call("project_state", json!({}))["revision"].clone();
    room.as_who(PERSON, "clip_update", json!({ "clips": [clips[1]], "name": "Named by hand" }));
    room.as_who(PERSON, "clip_remove", json!({ "clips": [clips[5]], "ripple": true }));
    // An edit that relies on the older reading is refused, and the sentence says where the film is another now.
    let before = room.app.session.project();
    let stale = room.fails("clip_update", json!({ "clips": [clips[2]], "name": "Two", "revision": known }));
    let now = room.app.session.revision();
    assert!(stale.contains(&format!("now at revision {now}, not {known}")) && stale.contains("of sequence 1 between 1 and 19 s") && stale.contains(&format!("then pass {now}")), "{stale}");
    assert!(Arc::ptr_eq(&before, &room.app.session.project()));
    // Without a revision the edit is made, and the answer has both: what others did, and what this call did.
    let v = e.edit("clip_update", json!({ "clips": [clips[2]], "name": "Two" }));
    assert_eq!(v["others"]["sequences"][0]["clips"]["changed"], json!([{ "id": clips[1], "name": "Named by hand" }]), "{v}");
    assert_eq!(v["changed"]["sequences"][0]["clips"]["changed"], json!([{ "id": clips[2], "name": "Two" }]), "{v}");
    let v = e.edit("clip_update", json!({ "clips": [clips[3]], "name": "Three" }));
    assert!(v.get("others").is_none(), "{v}");
    // The person takes a step of their own back.
    room.as_who(PERSON, "undo", json!({}));
    let v = e.edit("marker_edit", json!({ "action": "add", "time": 2, "name": "Here" }));
    assert_eq!(v["others"]["sequences"][0]["clips"]["new"][0]["name"], "Shot 5", "{v}");
}

#[test]
fn a_revision_stays_good_while_only_facts_about_files_come_in() {
    let room = Room::new();
    room.call("project_create", json!({ "name": "Facts", "width": 320, "height": 180, "fps": 25 }));
    let made = room.call("music_make", json!({ "mood": "calm", "seconds": 3 }));
    let media = room.call("media_list", json!({}))["media"][0]["id"].as_u64().unwrap();
    let known = made["revision"].clone();
    // The app analyses files by itself, and each finding makes a new revision.
    assert!(room.app.session.ensure_analysis(&[media], &|_, _| true));
    room.app.session.apply("other", vv_core::Command::SetMarks { sequence: room.app.session.project().active_sequence, mark_in: Some(1), mark_out: None }).unwrap();
    room.app.session.undo_as("other").unwrap();
    assert_ne!(json!(room.app.session.revision()), known);
    room.call("marker_edit", json!({ "action": "add", "time": 1, "name": "Here", "revision": known }));
}

/// A film with one spoken passage: a piece of sound with words written for it.
fn speech(room: &Room, text: &str) -> Value {
    room.call("project_create", json!({ "name": "Talk", "width": 320, "height": 180, "fps": 25 }));
    let n = text.split(' ').count();
    room.call("music_make", json!({ "mood": "calm", "seconds": n as f64 * 0.5 }));
    let media = room.call("media_list", json!({}))["media"][0]["id"].clone();
    let words: Vec<Value> = text.split(' ').enumerate().map(|(i, w)| json!({ "text": w, "start": i as f64 * 0.5 + 0.05, "end": i as f64 * 0.5 + 0.45 })).collect();
    room.call("media_transcript", json!({ "media": media, "words": words }));
    media
}

fn said(room: &Room) -> String {
    let v = room.as_who("reader", "words_get", json!({ "style": "words" }));
    list(&v["words"]).iter().map(|w| w[3].as_str().unwrap().to_string()).collect::<Vec<_>>().join(" ")
}

#[test]
fn an_old_list_of_words_is_refused_and_nothing_changes() {
    let room = Room::new();
    speech(&room, "we went down to the harbour and the boats were gone so we went home");
    let read = room.call("words_get", json!({ "style": "words" }));
    let (old, count) = (read["revision"].clone(), read["count"].as_u64().unwrap());
    assert_eq!(count, 15);
    // Numbers without their revision mean nothing.
    let e = room.fails("words_cut", json!({ "words": [0] }));
    assert!(e.contains("need the revision of the words_get answer") && e.contains("as text"), "{e}");
    let v = room.call("words_cut", json!({ "ranges": [[0, 3]], "revision": old }));
    assert_eq!(said(&room), "the harbour and the boats were gone so we went home");
    assert!(v["next"].as_str().is_some_and(|n| n.contains("numbers of the words changed")), "{v}");
    // The same numbers again would cut other words: refused, as a trial too, and with the newer revision too.
    let before = room.app.session.project();
    let now = room.app.session.revision();
    for a in [json!({ "ranges": [[4, 5]], "revision": old }), json!({ "words": [4], "revision": old, "dry_run": true }), json!({ "words": [4], "revision": now }), json!({ "words": [4], "revision": old, "apply": false })] {
        let e = room.fails("words_cut", a.clone());
        assert!(e.contains("changed after you read them") && e.contains("Nothing was changed") && e.contains("words_get again"), "{a}: {e}");
    }
    for a in [json!({ "first": 0, "last": 1, "before": 5, "revision": old }), json!({ "first": 0, "last": 1, "before": 5, "revision": old, "dry_run": true }), json!({ "text": "the harbour", "before": 5, "revision": old }), json!({ "first": 0, "last": 1, "before": 5 })] {
        let e = room.fails("words_move", a.clone());
        assert!(e.contains("Nothing was changed"), "{a}: {e}");
    }
    assert!(Arc::ptr_eq(&before, &room.app.session.project()), "a refused call changed the film");
    // Another edit of the film does not touch the words, so a new list stays good.
    let read = room.call("words_get", json!({}));
    room.as_who(PERSON, "marker_edit", json!({ "action": "add", "time": 1, "name": "Here" }));
    room.call("words_cut", json!({ "words": [0], "revision": read["revision"] }));
    assert_eq!(said(&room), "harbour and the boats were gone so we went home");
}

#[test]
fn words_are_cut_and_moved_by_what_they_say() {
    let room = Room::new();
    speech(&room, "Well, we went down to the harbour and the boats were gone so we went home.");
    // Capitals and commas do not matter. A passage that is heard twice needs more words or a stretch.
    room.call("words_cut", json!({ "text": "well we went down" }));
    assert_eq!(said(&room), "to the harbour and the boats were gone so we went home.");
    let e = room.fails("words_cut", json!({ "text": "the" }));
    assert!(e.contains("heard 2 times") && e.contains("from and to"), "{e}");
    let e = room.fails("words_cut", json!({ "text": "the submarine" }));
    assert!(e.contains("is not heard in this film"), "{e}");
    room.call("words_move", json!({ "text": "so we went home", "before_text": "to the harbour" }));
    assert_eq!(said(&room), "so we went home. to the harbour and the boats were gone");
    room.call("words_cut", json!({ "text": ["home", "and the boats"] }));
    assert_eq!(said(&room), "so we went to the harbour were gone");
    // Numbers with the words they stand for need no revision, and wrong ones are caught.
    let e = room.fails("words_cut", json!({ "words": [0, 1], "text": "were gone" }));
    assert!(e.contains("These numbers say 'so we'"), "{e}");
    room.call("words_cut", json!({ "words": [0], "text": "so" }));
    assert_eq!(said(&room), "we went to the harbour were gone");
}

#[test]
fn a_list_of_words_says_what_it_leaves_out() {
    let room = Room::new();
    speech(&room, "one two three four five six seven eight nine ten");
    let v = room.call("words_get", json!({ "style": "words", "from": 0, "to": 2 }));
    assert_eq!((v["count"].as_u64(), v["outside_the_stretch"].as_u64(), v["words"].as_array().unwrap().len()), (Some(10), Some(6), 4), "{v}");
    assert_eq!(v["revision"], json!(room.app.session.revision()));
    let long: Vec<String> = (0..6000).map(|i| format!("word{i}")).collect();
    let media = room.call("media_list", json!({}))["media"][0]["id"].clone();
    let words: Vec<Value> = long.iter().enumerate().map(|(i, w)| json!({ "text": w, "start": i as f64 * 0.0008, "end": i as f64 * 0.0008 + 0.0004 })).collect();
    room.call("media_transcript", json!({ "media": media, "words": words }));
    let v = room.call("words_get", json!({ "style": "words" }));
    let shown = v["words"].as_array().unwrap().len();
    assert_eq!((v["cut"]["shown"].as_u64(), v["cut"]["of"].as_u64()), (Some(shown as u64), Some(6000)), "{}", v["read_on"]);
    let rest = room.call("words_get", json!({ "style": "words", "skip": shown }));
    assert_eq!(rest["words"][0][0].as_u64(), Some(shown as u64), "the next call goes on where this one stopped");
}

#[test]
fn lengths_in_seconds_end_where_the_next_thing_starts() {
    let room = Room::new();
    // At 24 frames a second few times in tenths fall on a frame.
    room.call("project_create", json!({ "name": "Meet", "width": 320, "height": 180, "fps": 24 }));
    let times = [(0.0, 2.3), (2.3, 1.1), (3.4, 4.45), (7.85, 0.7), (8.55, 3.33)];
    let clips: Vec<Value> = times.iter().map(|(a, n)| json!({ "generator": "solid", "start": a, "duration": n })).collect();
    let made = room.call("clip_add", json!({ "clips": clips, "placement": "strict" }));
    let ends = |v: &Value| list(&v["clips"]).iter().map(|c| (c["start"].clone(), c["end"].clone())).collect::<Vec<_>>();
    let e = ends(&made);
    assert!(e.windows(2).all(|w| w[0].1 == w[1].0), "{e:?}");
    // Titles and markers keep the same rule.
    let mut titles = vec![];
    for (a, n) in times {
        titles.extend(ends(&room.call("title_add", json!({ "id": "title/cinema-wide", "start": a, "seconds": n }))));
    }
    assert!(titles.windows(2).all(|w| w[0].1 == w[1].0), "{titles:?}");
    for (a, n) in times {
        room.call("marker_edit", json!({ "action": "add", "time": a, "duration": n, "name": "Part" }));
    }
    let marks: Vec<(i64, i64)> = room.app.session.project().active().markers.iter().map(|m| (m.frame, m.frame + m.duration)).collect();
    assert!(marks.windows(2).all(|w| w[0].1 == w[1].0), "{marks:?}");
}

/// A small source of chance that gives the same numbers for the same seed.
struct Chance(u64);

impl Chance {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }

    fn of<T: Clone>(&mut self, v: &[T]) -> Option<T> {
        if v.is_empty() { None } else { Some(v[self.below(v.len())].clone()) }
    }

    /// A time in tenths of a second, so many fall between two frames.
    fn time(&mut self, to: usize) -> f64 {
        self.below(to * 10 + 1) as f64 / 10.0
    }

    fn some(&mut self, v: &[Value], most: usize) -> Vec<Value> {
        let mut all: Vec<Value> = (0..=self.below(most)).filter_map(|_| self.of(v)).collect();
        all.sort_by_key(|x| x.as_u64());
        all.dedup();
        all
    }
}

/// A call that may or may not make sense in this film.
fn any_call(r: &mut Chance, film: &Film, deep: bool) -> (&'static str, Value) {
    let s = &film.sequences[&num(&film.active)];
    let ids = |m: &BTreeMap<u64, Thing>| m.keys().map(|k| json!(k)).collect::<Vec<_>>();
    let (clips, scenes, markers, joints) = (ids(&s.clips), ids(&s.scenes), ids(&s.markers), ids(&s.transitions));
    let tracks: Vec<Value> = s.tracks.iter().map(|t| json!(t.0)).collect();
    let clip = r.of(&clips).unwrap_or(json!(1));
    let track = r.of(&tracks).unwrap_or(json!(1));
    let some = r.some(&clips, 5);
    let (a, b) = (r.time(30), r.time(6));
    let flag = r.below(2) == 0;
    let placement = ["strict", "insert", "overwrite"][r.below(3)];
    let n = r.below(1000);
    match r.below(if deep { 42 } else { 40 }) {
        0 => ("clip_add", json!({ "clips": [{ "generator": "solid", "start": a, "duration": b + 0.2 }, { "generator": "title", "start": a + 1.0, "duration": 1.3, "params": { "text": format!("T{n}") } }], "placement": placement })),
        1 => ("clip_add", json!({ "clips": (0..4).map(|i| json!({ "generator": "gradient", "duration": 0.3 + b, "name": format!("N{n}.{i}") })).collect::<Vec<_>>() })),
        2 | 3 => ("clip_remove", json!({ "clips": some, "ripple": flag })),
        4 | 5 => ("clip_move", json!({ "clips": some, "by": b - 3.0, "tracks_up": r.below(3) as i64 - 1, "copy": r.below(4) == 0 })),
        6 => ("clip_move", json!({ "clips": some, "to": a, "placement": placement })),
        7 | 8 => ("clip_split", json!({ "times": [a, a + b] })),
        9 | 10 => ("clip_trim", json!({ "clip": clip, "edge": if flag { "start" } else { "end" }, "to": a, "mode": (["trim", "ripple", "roll"][r.below(3)]) })),
        11 => ("clip_slip", json!({ "clip": clip, "mode": if flag { "slip" } else { "slide" }, "seconds": b - 3.0 })),
        12 => ("clip_speed", json!({ "clip": clip, "speed": ([0.5, 2.0, 1.25][r.below(3)]) })),
        13 => ("timeline_range", json!({ "action": (["insert_space", "extract", "lift", "close_gaps"][r.below(4)]), "from": a, "to": a + b })),
        14 => ("timeline_range", json!({ "action": "close_gaps", "tracks": [track] })),
        15 | 16 => ("clip_update", json!({ "clips": some, "name": format!("C{n}"), "enabled": flag })),
        17 => ("clip_update", json!({ "clips": some, "note": if flag { format!("Note {n}") } else { String::new() } })),
        18 => ("clip_group", json!({ "action": (["group", "ungroup", "nest", "unnest"][r.below(4)]), "clips": some })),
        19 => ("param_set", json!({ "clips": some, "values": { "transform.scale": [100 + n % 20, 110], "transform.opacity": n % 100 } })),
        20 => ("effect_add", json!({ "clips": some, "kind": "gaussian_blur", "params": { "radius": n % 9 } })),
        21 => ("animate", json!({ "clip": clip, "path": "transform.position", "keys": [{ "time": 0, "value": [n % 90, 0] }, { "time": 0.5, "value": [0, 20] }] })),
        22 | 23 => ("transition_add", json!({ "kind": "cross_dissolve", "track": track, "every": true, "seconds": 0.4 })),
        24 => ("transition_update", json!({ "transition": r.of(&joints).unwrap_or(json!(1)), "seconds": 0.2 + b / 10.0, "kind": if flag { "dip_to_color" } else { "cross_dissolve" } })),
        25 => ("scene_edit", json!({ "action": "add", "name": format!("S{n}"), "start": a, "end": a + b + 0.4 })),
        26 => ("scene_edit", json!({ "action": "split", "scene": r.of(&scenes).unwrap_or(json!(1)), "time": a, "name": format!("Half {n}") })),
        27 => ("scene_edit", json!({ "action": "remove", "scene": r.of(&scenes).unwrap_or(json!(1)) })),
        28 => ("scene_edit", json!({ "action": "update", "scene": r.of(&scenes).unwrap_or(json!(1)), "name": format!("Name {n}"), "start": a, "end": a + b })),
        29 => ("chapter_edit", json!({ "action": "add", "name": format!("Ch {n}"), "first_scene": r.of(&scenes).unwrap_or(json!(1)) })),
        30 => ("marker_edit", json!({ "action": "add", "time": a, "duration": b, "name": format!("M{n}") })),
        31 => ("marker_edit", json!({ "action": "remove", "marker": r.of(&markers).unwrap_or(json!(1)) })),
        32 => ("note_edit", json!({ "action": "add", "at": a, "text": format!("Text {n}") })),
        33 => ("track_edit", json!({ "action": "add", "kind": if flag { "video" } else { "audio" }, "name": format!("Track {n}") })),
        34 => ("track_edit", json!({ "action": "update", "track": track, "hidden": flag, "name": format!("Track {n}") })),
        35 => ("track_edit", json!({ "action": if flag { "move" } else { "remove" }, "track": track, "index": r.below(3) })),
        36 => ("title_add", json!({ "id": "title/cinema-wide", "start": a, "seconds": 1.0 + b, "fields": { "title": format!("Title {n}") } })),
        37 => ("captions_make", json!({ "lines": [{ "start": a, "end": a + 1.0, "text": format!("Line {n}") }, { "start": a + 1.0, "end": a + 2.2, "text": "Next" }] })),
        38 => ("sequence_update", json!({ "name": format!("Q{n}"), "mark_in": a, "mark_out": a + b + 0.1 })),
        39 => ("words_cut", json!({ "text": (["harbour", "the", "and", "we went"][r.below(4)]), "from": a, "to": a + 4.0 })),
        40 => (["undo", "redo"][r.below(2)], json!({ "steps": 1 + r.below(3) })),
        _ => {
            let calls: Vec<Value> = (0..2 + r.below(4)).map(|_| any_call(r, film, false)).map(|(tool, args)| json!({ "tool": tool, "args": args })).collect();
            ("batch", json!({ "calls": calls }))
        }
    }
}

/// Random films, random edits, and others who edit in between. ROUNDS makes it long, and FROM starts at another seed.
#[test]
fn a_reading_and_the_answers_are_enough_on_random_films() {
    let set = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let room = Room::new();
    speech(&room, "we went down to the harbour and the boats were gone and so we went home by the old road");
    let sound = std::env::temp_dir().join(format!("vv-answers-{}.wav", std::process::id()));
    let made = room.app.session.project();
    std::fs::copy(&made.media(num(&room.call("media_list", json!({}))["media"][0]["id"])).unwrap().path, &sound).unwrap();
    let words: Vec<Value> = ["we", "went", "down", "to", "the", "harbour", "and", "the", "boats", "were", "gone"].iter().enumerate().map(|(i, w)| json!({ "text": w, "start": i as f64 * 0.5 + 0.05, "end": i as f64 * 0.5 + 0.45 })).collect();
    let (mut landed, mut refused, mut cut, mut faults) = (BTreeMap::<&str, u32>::new(), 0, 0, Vec::<String>::new());
    for round in set("FROM", 1)..set("FROM", 1) + set("ROUNDS", 8) {
        let mut r = Chance(round);
        room.as_who(PERSON, "project_create", json!({ "name": format!("Round {round}"), "width": 320, "height": 180, "fps": 25, "discard": true }));
        let take = room.as_who(PERSON, "media_import", json!({ "paths": [sound] }))["added"][0]["id"].clone();
        room.as_who(PERSON, "media_transcript", json!({ "media": take, "words": words }));
        let clips: Vec<Value> = (0..4 + r.below(14)).map(|i| if r.below(4) == 0 { json!({ "media": take, "in": r.time(2), "out": 2.5 + r.time(2) }) } else { json!({ "generator": "solid", "duration": 0.4 + r.time(3), "name": format!("Shot {i}") }) }).collect();
        room.as_who(PERSON, "clip_add", json!({ "clips": clips }));
        room.try_as(PERSON, "scene_edit", json!({ "action": "set", "scenes": [{ "name": "One", "start": 0, "end": 4 }, { "name": "Two", "start": 4, "end": 9.3 }, { "name": "Three", "start": 9.3, "end": 14 }] }));
        let mut e = Editor::new(&room);
        for step in 0..24 {
            for _ in 0..r.below(3) {
                let deep = r.below(3) == 0;
                let (tool, a) = any_call(&mut r, &e.film, deep);
                room.try_as(if r.below(2) == 0 { PERSON } else { "other" }, tool, a);
            }
            let (tool, a) = any_call(&mut r, &e.film, true);
            let before = room.app.session.project();
            let answer = room.try_as("tester", tool, a.clone());
            if answer.is_error {
                refused += 1;
                if !Arc::ptr_eq(&before, &room.app.session.project()) && !(before == room.app.session.project()) {
                    faults.push(format!("round {round} step {step}: {tool} {a} was refused and changed the film: {:?}", answer.content));
                    e.film = room.read();
                }
                continue;
            }
            *landed.entry(tool).or_default() += 1;
            let v = answer.structured.unwrap_or_default();
            if v.to_string().contains("\"left_out\"") {
                cut += 1;
                room.call("timeline_get", json!({}));
                e.film = room.read();
                continue;
            }
            let known = e.film.clone();
            if let Err(x) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.take(tool, &a, &v))) {
                let said = x.downcast_ref::<String>().cloned().or_else(|| x.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                faults.push(format!("round {round} step {step}: {tool} {a}\n{}\nanswer {v}\nknown clips {:?}", said.chars().take(1500).collect::<String>(), known.sequences[&num(&known.active)].clips.keys()));
                room.call("timeline_get", json!({}));
                e.film = room.read();
            }
        }
    }
    println!("{landed:?} landed, {refused} refused, {cut} cut short");
    assert!(faults.is_empty(), "{} faults, the first ones:\n\n{}", faults.len(), faults.iter().take(6).cloned().collect::<Vec<_>>().join("\n\n"));
}

#[test]
fn a_list_of_words_after_an_undo_is_the_one_that_counts() {
    let room = Room::new();
    speech(&room, "we went down to the harbour and the boats were gone so we went home");
    let first = room.call("words_get", json!({ "style": "words" }))["revision"].clone();
    room.call("words_cut", json!({ "ranges": [[0, 3]], "revision": first }));
    let second = room.call("words_get", json!({ "style": "words" }))["revision"].clone();
    room.call("undo", json!({}));
    // The words are those of the first list again. The second one is of a film that is not there any more.
    let before = room.app.session.project();
    for a in [json!({ "words": [0], "revision": second }), json!({ "ranges": [[0, 3]], "revision": second, "dry_run": true })] {
        let e = room.fails("words_cut", a);
        assert!(e.contains("Nothing was changed"), "{e}");
    }
    assert!(room.fails("words_move", json!({ "first": 0, "last": 1, "before": 5, "revision": second })).contains("Nothing was changed"));
    assert!(Arc::ptr_eq(&before, &room.app.session.project()));
    room.call("words_cut", json!({ "words": [5], "revision": first }));
    assert_eq!(said(&room), "we went down to the and the boats were gone so we went home");
    // Taken back and done again: the list is still old.
    room.call("undo", json!({}));
    room.call("redo", json!({}));
    assert!(room.fails("words_cut", json!({ "words": [0], "revision": first })).contains("Nothing was changed"));
}

#[test]
fn the_name_that_a_save_gives_is_not_told_as_work_of_someone_else() {
    let room = Room::new();
    room.call("clip_add", json!({ "clips": [{ "generator": "solid", "duration": 1 }] }));
    let v = room.call("project_save", json!({ "path": room.file("harbour.vvproj") }));
    assert!(v.get("others").is_none(), "{v}");
    assert_eq!(v["changed"]["project_name"], "harbour", "{v}");
    let v = room.call("marker_edit", json!({ "action": "add", "time": 0.5, "name": "Here" }));
    assert!(v.get("others").is_none(), "{v}");
}

#[test]
fn a_batch_tells_each_clip_once_and_asks_for_nothing_that_it_holds() {
    let room = Room::new();
    room.call("project_create", json!({ "name": "Once", "width": 320, "height": 180, "fps": 25 }));
    let mut e = Editor::new(&room);
    // An empty film takes another rate, and all that is in it then stands in the answer.
    let v = e.edit("batch", json!({ "calls": [
        { "tool": "sequence_update", "args": { "fps": 30 } },
        { "tool": "clip_add", "args": { "clips": [{ "generator": "solid", "start": 0, "duration": 2 }, { "generator": "solid", "duration": 2 }] }, "as": "made" },
        { "tool": "param_set", "args": { "clips": ["${made.clips.0.id}"], "values": { "transform.scale": [120, 120] } }, "as": "larger" },
        { "tool": "param_set", "args": { "clips": ["${larger.clips.0.id}"], "values": { "transform.rotation": 4 } } }] }));
    let clips = |i: usize| list(&v["results"][i]["result"]["clips"]);
    let first = clips(1)[0]["id"].clone();
    assert_eq!((&clips(1)[0], &clips(2)[0]), (&json!({ "id": first }), &json!({ "id": first })), "{v}");
    assert!(clips(3)[0]["name"].is_string() && clips(1)[1]["name"].is_string() && v["next"].is_string(), "{v}");
    // Another rate for a film whose clips the answer lists all.
    let all = e.clips(|_| true);
    let v = room.call("batch", json!({ "calls": [{ "tool": "sequence_update", "args": { "fps": 24 } }, { "tool": "clip_update", "args": { "clips": all, "name": "All" } }] }));
    let s = &v["changed"]["sequences"][0];
    assert!(s.get("left_out").is_none() && list(&s["clips"]["listed"]).iter().map(|l| list(&l["ids"]).len()).sum::<usize>() == all.len(), "{v}");
    // With one that it does not list, the film has to be read.
    let v = room.call("batch", json!({ "calls": [{ "tool": "sequence_update", "args": { "fps": 25 } }, { "tool": "clip_update", "args": { "clips": [all[0]], "name": "One" } }] }));
    assert!(v["changed"]["sequences"][0].get("left_out").is_some(), "{v}");
}

#[test]
fn a_change_on_paper_is_told() {
    let room = Room::new();
    room.call("project_create", json!({ "name": "Paper", "width": 320, "height": 180, "fps": 25 }));
    let mut e = Editor::new(&room);
    let v = e.edit("apply_commands", json!({ "commands": [
        { "op": "set_treatment", "patch": { "says": "A day in the harbour" } }, { "op": "set_card", "card": { "which": "scene", "name": "Morning" } }, { "op": "set_card", "card": { "which": "scene", "name": "Evening" } }] }));
    let made = list(&v["changed"]["cards"]["new"]);
    assert_eq!((made.len(), &made[0]["name"], &v["changed"]["papers"]), (2, &json!("Morning"), &json!(["treatment"])), "{v}");
    let ids: Vec<Value> = made.iter().rev().map(|c| c["id"].clone()).collect();
    let v = e.edit("apply_commands", json!({ "commands": [{ "op": "order_scenes", "ids": ids }] }));
    assert_eq!(v["changed"]["papers"], json!(["order of the scene cards"]), "{v}");
    let v = e.edit("apply_commands", json!({ "commands": [{ "op": "remove_card", "id": ids[0], "seen": 1 }] }));
    assert_eq!(v["changed"]["cards"]["gone"], json!([ids[0]]), "{v}");
    // What the person writes on paper reaches the agent as well, and does not make its reading old.
    let agent = |tool: &str, a: Value| room.app.call("Scout", tool, &a, &CallContext::detached());
    let read = agent("timeline_get", json!({})).structured.unwrap()["revision"].clone();
    room.call("apply_commands", json!({ "commands": [{ "op": "set_card", "card": { "which": "scene", "name": "Noon" } }] }));
    let r = agent("clip_add", json!({ "clips": [{ "generator": "solid", "duration": 1 }], "revision": read }));
    let v = r.structured.expect("an answer");
    assert!(!r.is_error && v["others"]["cards"]["new"][0]["name"] == "Noon", "{v}");
}

#[test]
fn a_ripple_that_something_stops_says_so_and_goes_on_when_asked() {
    let room = Room::new();
    room.call("project_create", json!({ "name": "Way", "width": 320, "height": 180, "fps": 25 }));
    let row = |clips: Value| room.call("clip_add", json!({ "clips": clips }))["clips"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect::<Vec<_>>();
    let low = row(json!([{ "generator": "solid", "start": 0, "duration": 2 }, { "generator": "solid", "start": 2, "duration": 2 }]));
    let track = list(&room.call("timeline_get", json!({}))["tracks"]).iter().find(|t| t["kind"] == "video" && list(&t["clips"]).is_empty()).expect("an empty track")["id"].clone();
    let high = row(json!([{ "generator": "solid", "start": 0, "duration": 2.4, "track": track }, { "generator": "solid", "start": 2.4, "duration": 1, "track": track }]));
    let mut e = Editor::new(&room);
    let start = |e: &Editor, c: &Value| e.film.sequences[&num(&e.film.active)].clips[&num(c)]["start"].clone();
    let v = e.edit("clip_remove", json!({ "clips": [low[0]], "ripple": true }));
    let b = &v["blocked"][0];
    assert_eq!((&b["wanted"], &b["moved"], &b["went_on"], &b["in_the_way"][0]["id"], &b["in_the_way"][0]["why"]), (&json!(-2.0), &json!(0.0), &json!(false), &high[0], &json!("no_room")), "{v}");
    assert!(v["next"].as_str().unwrap().contains("go_on: true"), "{v}");
    assert_eq!(start(&e, &low[1]), 2.0);
    e.edit("undo", json!({}));
    let v = e.edit("clip_remove", json!({ "clips": [low[0]], "ripple": true, "go_on": true }));
    assert_eq!((&v["blocked"][0]["went_on"], &v["blocked"][0]["moved"]), (&json!(true), &json!(-2.0)), "{v}");
    assert_eq!((start(&e, &low[1]), start(&e, &high[1])), (json!(0.0), json!(2.4)));
}

#[test]
fn a_pair_that_is_out_of_step_is_named_and_brought_together() {
    let room = Room::new();
    room.call("project_create", json!({ "name": "Step", "width": 320, "height": 180, "fps": 25 }));
    // Music is an edit of the timeline like any other, so it may be a part of a batch.
    let v = room.call("batch", json!({ "calls": [{ "tool": "clip_add", "args": { "clips": [{ "generator": "gradient", "duration": 4 }] } }, { "tool": "music_make", "args": { "mood": "calm", "seconds": 4 } }] }));
    assert!(v["results"][1]["result"]["clip"].is_u64(), "{v}");
    room.call("export", json!({ "path": room.file("take.mp4"), "speed": "ultrafast" }));
    let take = room.call("media_import", json!({ "paths": [room.file("take.mp4")] }))["added"][0]["id"].clone();
    room.call("sequence_create", json!({ "name": "Film", "width": 320, "height": 180, "fps": 25 }));
    room.call("clip_add", json!({ "clips": [{ "media": take, "in": 1, "out": 3, "start": 1 }] }));
    let mut e = Editor::new(&room);
    let sound = list(&room.call("timeline_get", json!({}))["tracks"]).iter().filter(|t| t["kind"] == "audio").flat_map(|t| list(&t["clips"])).next().expect("the sound of the take")["id"].clone();
    e.edit("clip_move", json!({ "clips": [sound], "by": 0.2, "linked": false }));
    let told = |room: &Room| room.call("timeline_get", json!({ "detail": "outline" }))["problems"].to_string();
    assert!(told(&room).contains("out of step") && told(&room).contains("in_step"), "{}", told(&room));
    e.edit("clip_group", json!({ "clips": [sound], "action": "in_step" }));
    assert_eq!(told(&room), "[]");
    assert_eq!(room.app.session.history().0.last().map(String::as_str), Some("Bring back in step"));
}
