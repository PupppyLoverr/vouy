//! Scenes, chapters, track groups and titles of one clip, as agents see and change them, and proof that a title of one
//! clip looks the same as its layers did on tracks of their own.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_core::edit::{NewClip, TitleLayer};
use vv_core::ops::gather_titles;
use vv_core::{Command, Content, Editor, Id, Placement, Project, Sequence, SequenceSettings, TrackKind, TrackRole};
use vv_engine::Folders;
use vv_frame::Frame;
use vv_mcp::CallContext;
use vv_tools::App;

const PERSON: &str = "user";
/// Written by the 0.1.0 program: three shots, a lower third of three clips on three tracks, two markers.
const OLD_FILM: &str = include_str!("../../vv-core/tests/data/film-0.1.0.vvproj");

struct Desk {
    dir: PathBuf,
    app: Arc<App>,
}

impl Desk {
    fn new() -> Desk {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-shapes-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), true).unwrap();
        Desk { dir, app }
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        let r = self.app.call(PERSON, tool, &a, &CallContext::detached());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    fn fails(&self, tool: &str, a: Value) -> String {
        let r = self.app.call(PERSON, tool, &a, &CallContext::detached());
        assert!(r.is_error, "{tool} {a} should fail: {:?}", r.structured);
        format!("{:?}", r.content)
    }

    fn film(&self) -> Vec<Value> {
        self.call("project_create", json!({ "name": "Harbour", "width": 320, "height": 180, "fps": 25 }));
        let shots = json!([
            { "generator": "solid", "start": 0, "duration": 4, "name": "Dawn", "params": { "color": "#204060" } },
            { "generator": "gradient", "start": 4, "duration": 6, "name": "Boats" },
            { "generator": "solid", "start": 10, "duration": 6, "name": "Market", "params": { "color": "#703020" } },
        ]);
        let made = self.call("clip_add", json!({ "clips": shots }));
        made["clips"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect()
    }

    fn scenes(&self) -> Vec<(String, f64, f64)> {
        let v = self.call("scene_list", json!({}));
        v["scenes"].as_array().unwrap().iter().map(|x| (x["name"].as_str().unwrap().to_string(), x["start"].as_f64().unwrap(), x["end"].as_f64().unwrap())).collect()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn s(name: &str, start: f64, end: f64) -> (String, f64, f64) {
    (name.to_string(), start, end)
}

#[test]
fn agents_read_and_change_scenes_and_chapters() {
    let desk = Desk::new();
    desk.film();
    desk.call("marker_edit", json!({ "action": "add", "time": 10, "duration": 6, "name": "The market" }));
    assert!(desk.scenes().is_empty());

    // Proposed from the cut: the first shot is too short for a scene of its own, the marker with a length is one.
    let tried = desk.call("scene_edit", json!({ "action": "propose", "dry_run": true }));
    assert_eq!((tried["count"].clone(), tried["dry_run"].clone(), desk.scenes().len()), (json!(2), json!(true), 0), "a dry run shows the scenes and keeps the film as it is");
    let made = desk.call("scene_edit", json!({ "action": "propose" }));
    assert_eq!(desk.scenes(), [s("Boats", 0.0, 10.0), s("The market", 10.0, 16.0)]);
    assert_eq!(made["scenes"][0]["number"], 1);
    assert!(desk.fails("scene_edit", json!({ "action": "propose" })).contains("already"));
    desk.call("undo", json!({}));
    assert!(desk.scenes().is_empty(), "one undo takes all proposed scenes back");
    desk.call("redo", json!({}));
    let ids: Vec<Value> = desk.call("scene_list", json!({}))["scenes"].as_array().unwrap().iter().map(|x| x["id"].clone()).collect();

    // Cut, rename, add, and what is refused.
    let cut = desk.call("scene_edit", json!({ "action": "split", "time": 4 }));
    assert_eq!(cut["scenes"].as_array().unwrap().len(), 2, "both parts come back");
    desk.call("scene_edit", json!({ "action": "update", "scene": ids[0], "name": "Dawn", "note": "Quiet, no music yet" }));
    assert_eq!(desk.scenes(), [s("Dawn", 0.0, 4.0), s("Boats (2)", 4.0, 10.0), s("The market", 10.0, 16.0)]);
    let boats = cut["scenes"][1]["id"].clone();
    desk.call("scene_edit", json!({ "action": "update", "scene": boats, "name": "Boats", "start": 5 }));
    assert_eq!(desk.scenes()[1], s("Boats", 5.0, 10.0), "a new start keeps the end");
    assert!(desk.fails("scene_edit", json!({ "action": "add", "start": 3, "end": 6, "name": "Late" })).contains("overlap"));
    assert!(desk.fails("scene_edit", json!({ "action": "add", "start": 6, "end": 6 })).contains("after its start"));
    let coda = desk.call("scene_edit", json!({ "action": "add", "start": 20, "end": 22, "name": "Coda", "note": "After the end" }))["scenes"][0].clone();
    assert_eq!((coda["number"].clone(), coda["note"].clone()), (json!(4), json!("After the end")));

    // Chapters are runs of scenes.
    let morning = desk.call("chapter_edit", json!({ "action": "add", "name": "Morning", "first_scene": ids[0] }))["chapter"].clone();
    let trade = desk.call("chapter_edit", json!({ "action": "add", "name": "Trade", "first_scene": ids[1] }))["chapter"].clone();
    desk.call("chapter_edit", json!({ "action": "rename", "chapter": trade, "name": "The trade" }));
    let list = desk.call("scene_list", json!({}));
    assert_eq!(list["chapters"], json!([{ "id": morning, "name": "Morning", "start": 0.0, "end": 10.0, "scenes": 2 }, { "id": trade, "name": "The trade", "start": 10.0, "end": 22.0, "scenes": 2 }]));
    assert_eq!(list["scenes"][0], json!({ "id": ids[0], "number": 1, "name": "Dawn", "start": 0.0, "end": 4.0, "chapter": morning, "note": "Quiet, no music yet" }));
    desk.call("scene_edit", json!({ "action": "update", "scene": coda["id"], "chapter": 0 }));
    assert_eq!(desk.call("scene_list", json!({}))["chapters"][1]["end"], 16.0, "a scene can leave its chapter");
    assert_eq!(desk.call("scene_list", json!({ "from": 4.5, "to": 9 }))["scenes"].as_array().unwrap().len(), 1, "only the scenes of a stretch");

    // The map of the film and the timeline show them, with the group of every track.
    let map = desk.call("timeline_get", json!({ "detail": "outline" }));
    assert_eq!(map["scenes"].as_array().unwrap().len(), 4);
    assert_eq!(map["chapters"].as_array().unwrap().len(), 2);
    let groups: Vec<&str> = map["tracks"].as_array().unwrap().iter().map(|t| t["group"].as_str().unwrap()).collect();
    assert_eq!(groups, ["picture", "picture", "sound", "sound"]);
    let part = desk.call("timeline_get", json!({ "from": 0, "to": 4.5 }));
    assert_eq!(part["scenes"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Dawn"], "{part}");
    assert!(part["tracks"].as_array().unwrap().iter().all(|t| t["group"].is_string()));
    let state = desk.call("project_state", json!({}));
    assert!(state.to_string().contains("\"group\":\"picture\"") && state.to_string().contains("\"scenes\":4"), "{state}");

    // A group can be set on a track and given back to the app.
    let sound = map["tracks"][2]["id"].clone();
    let group = |desk: &Desk| desk.call("timeline_get", json!({ "detail": "outline" }))["tracks"][2]["group"].clone();
    desk.call("track_edit", json!({ "action": "update", "track": sound, "group": "music" }));
    assert_eq!(group(&desk), "music");
    assert!(desk.fails("track_edit", json!({ "action": "update", "track": sound, "group": "title" })).contains("video tracks"));
    desk.call("track_edit", json!({ "action": "update", "track": sound, "group": "auto" }));
    assert_eq!(group(&desk), "sound");

    // Time taken out of the film moves the scenes.
    desk.call("timeline_range", json!({ "action": "extract", "from": 0, "to": 4 }));
    assert_eq!(desk.scenes(), [s("Boats", 1.0, 6.0), s("The market", 6.0, 12.0), s("Coda", 16.0, 18.0)]);
    desk.call("undo", json!({}));

    // Join, remove, set all at once, and the editor's own commands.
    desk.call("scene_edit", json!({ "action": "join", "scene": ids[0] }));
    assert_eq!(desk.scenes()[0], s("Dawn", 0.0, 10.0));
    desk.call("scene_edit", json!({ "action": "remove", "scene": coda["id"] }));
    assert_eq!(desk.scenes().len(), 2);
    let set = json!({ "action": "set", "chapters": [{ "id": 1, "name": "All of it" }], "scenes": [{ "name": "One", "start": 0, "end": 8, "chapter": 1 }, { "name": "Two", "start": 8, "end": "end", "chapter": 1, "id": ids[1] }] });
    let all = desk.call("scene_edit", set);
    assert_eq!(desk.scenes(), [s("One", 0.0, 8.0), s("Two", 8.0, 16.0)]);
    assert_eq!((all["scenes"][1]["id"].clone(), all["chapters"][0]["scenes"].clone()), (ids[1].clone(), json!(2)), "a scene named by id is kept");
    desk.call("chapter_edit", json!({ "action": "remove", "chapter": all["chapters"][0]["id"] }));
    assert!(desk.call("scene_list", json!({}))["chapters"].as_array().unwrap().is_empty());
    let sequence = map["id"].clone();
    desk.call("apply_commands", json!({ "commands": [{ "op": "set_scenes", "sequence": sequence, "scenes": [] }, { "op": "add_scene", "sequence": sequence, "start": 25, "duration": 50, "name": "By command" }] }));
    assert_eq!(desk.scenes(), [s("By command", 1.0, 3.0)]);
}

#[test]
fn a_title_is_one_clip_on_a_titles_track() {
    let desk = Desk::new();
    desk.film();
    let fields = json!({ "name": "Maya Okafor", "role": "Harbour pilot" });
    let made = desk.call("title_add", json!({ "id": "title/lower-third-clean", "start": 1, "seconds": 3, "fields": fields }));
    let clips = made["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 1, "{made}");
    let title = clips[0].clone();
    assert_eq!((title["content"]["type"].clone(), title["text"].clone(), title["name"].clone(), title["start"].clone(), title["end"].clone()), (json!("title"), json!("Maya Okafor"), json!("Maya Okafor"), json!(1.0), json!(4.0)));
    let layers = title["content"]["layers"].as_array().unwrap().clone();
    assert_eq!(layers.iter().map(|l| l["text"].clone()).collect::<Vec<_>>(), [Value::Null, json!("Maya Okafor"), json!("Harbour pilot")], "the layers show their words");

    let line = desk.call("timeline_get", json!({}));
    let tracks = line["tracks"].as_array().unwrap();
    let own: Vec<&Value> = tracks.iter().filter(|t| t["group"] == "title").collect();
    assert_eq!((own.len(), own[0]["name"].clone(), own[0]["clips"].as_array().unwrap().len()), (1, json!("Titles"), 1));
    assert_eq!(tracks.iter().filter(|t| t["kind"] == "video").count(), 3, "one track was added, not three");
    assert!(!desk.call("project_state", json!({}))["sequences"].as_array().unwrap().iter().any(|q| q["name"] == "Maya Okafor"), "the layers of a title are not listed as a sequence of the project");

    // The next title goes on the same track; one at the same time goes on a second Titles track.
    desk.call("title_add", json!({ "id": "title/lower-third-clean", "start": 6, "seconds": 2, "fields": fields }));
    desk.call("title_add", json!({ "id": "title/lower-third-clean", "start": 2, "seconds": 2, "fields": fields }));
    let line = desk.call("timeline_get", json!({}));
    let own: Vec<(String, usize)> = line["tracks"].as_array().unwrap().iter().filter(|t| t["group"] == "title").map(|t| (t["name"].as_str().unwrap().to_string(), t["clips"].as_array().unwrap().len())).collect();
    assert_eq!(own, [("Titles".to_string(), 2), ("Titles 2".to_string(), 1)]);

    // The words change in one call, on the first text or on a named layer.
    let changed = desk.call("title_text", json!({ "clip": title["id"], "text": "Ada Obi" }));
    assert_eq!((changed["clips"][0]["text"].clone(), changed["clips"][0]["name"].clone()), (json!("Ada Obi"), json!("Ada Obi")));
    let changed = desk.call("title_text", json!({ "clip": title["id"], "text": "Captain", "layer": layers[2]["id"] }));
    assert_eq!(changed["clips"][0]["content"]["layers"][2]["text"], "Captain");
    assert_eq!(desk.call("clip_get", json!({ "clip": layers[2]["id"] }))["text"], "Captain", "a layer is a clip that the other tools reach");
    desk.call("undo", json!({}));
    assert_eq!(desk.call("clip_get", json!({ "clip": layers[2]["id"] }))["text"], "Harbour pilot", "one undo step for one change of words");
    assert!(desk.fails("title_text", json!({ "clip": title["id"], "text": "x", "layer": layers[0]["id"] })).contains("text layer"));

    // Taken apart and made one again.
    let apart = desk.call("clip_group", json!({ "action": "unnest", "clips": [title["id"]] }));
    assert_eq!(apart["created"].as_array().unwrap().len(), 3);
    let again = desk.call("clip_group", json!({ "action": "title", "clips": apart["created"] }));
    let back = desk.call("clip_get", json!({ "clip": again["created"][1] }));
    assert_eq!((back["content"]["type"].clone(), back["text"].clone(), back["start"].clone(), back["end"].clone()), (json!("title"), json!("Ada Obi"), json!(1.0), json!(4.0)));

    // A title that lights up the film below it keeps its layers on tracks, and says so.
    let dust = desk.call("title_add", json!({ "id": "title/opener-particles", "start": 10, "seconds": 3 }));
    assert!(dust["clips"].as_array().unwrap().len() > 1 && dust["note"].as_str().unwrap().contains("tracks of their own"), "{dust}");
}

fn worst(a: &Frame, b: &Frame) -> f32 {
    assert_eq!(a.size(), b.size());
    a.pixels().iter().zip(b.pixels()).flat_map(|(x, y)| (0..4).map(move |i| (x[i] - y[i]).abs())).fold(0.0, f32::max)
}

fn picture(desk: &Desk, p: &Project, frame: i64, scale: f32) -> Frame {
    desk.app.session.render_project(p, p.active_sequence, frame, vv_render::Options { scale, ..Default::default() })
}

/// A small film with a picture below, where titles go.
fn stage(burn: usize) -> (Editor, Id) {
    let mut e = Editor::new(Project::with_settings("Stage", SequenceSettings { width: 320, height: 180, ..Default::default() }));
    let s = e.project().active().clone();
    // Ids that are used up before the title comes, so that two films differ in nothing but the ids of the title.
    for _ in 0..burn {
        let m = e.apply(Command::AddMarker { sequence: s.id, frame: 0, name: String::new(), note: String::new(), color: 0, duration: 0 }).unwrap().first();
        e.apply(Command::RemoveMarker { id: m }).unwrap();
    }
    let below = s.tracks_of(TrackKind::Video).next().unwrap().id;
    let mut clip = NewClip::new(Content::Generator { kind: "gradient".into() }, 0);
    clip.duration = Some(150);
    e.apply(Command::AddClip { track: below, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
    (e, s.id)
}

/// The way 0.1.0 placed a title: every layer on a track of its own above the film, all in one group.
fn old_way(e: &mut Editor, s: Id, layers: &[TitleLayer], start: i64) {
    let mut ids = vec![];
    for l in layers {
        while e.project().active().tracks_of(TrackKind::Video).count() <= l.track + 1 {
            e.apply(Command::AddTrack { sequence: s, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap();
        }
        let track = e.project().active().tracks_of(TrackKind::Video).nth(l.track + 1).unwrap().id;
        let mut clip = l.clip.clone();
        clip.start += start;
        ids.extend(e.apply(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap().created);
    }
    if ids.len() > 1 {
        e.apply(Command::Group { ids }).unwrap();
    }
}

fn title_clips(p: &Project, s: &Sequence) -> usize {
    s.clips().filter(|(_, c)| p.title_of(c).is_some()).count()
}

#[test]
fn every_library_title_looks_the_same_as_one_clip() {
    let desk = Desk::new();
    let (start, len) = (17, 60);
    let frames = [start, start + 7, start + 21, start + 40, start + len - 1];
    let titles = vv_library::search(Some(vv_library::Kind::Title), "");
    assert!(titles.len() > 40);
    let (mut nested, mut gathered, mut made_new, mut by_ids, mut kept, mut most) = (0, 0, 0, vec![], vec![], 0.0f32);
    for t in &titles {
        let (mut old, s) = stage(0);
        let layers: Vec<TitleLayer> = vv_library::title(&t.id, old.project(), s, len, &[]).unwrap().into_iter().map(|l| TitleLayer { track: l.track, clip: l.clip }).collect();
        old_way(&mut old, s, &layers, start);
        let before: Vec<Frame> = frames.iter().map(|f| picture(&desk, old.project(), *f, 1.0)).collect();
        let same = |p: &Project, what: &str, most: &mut f32| {
            for (f, a) in frames.iter().zip(&before) {
                let d = worst(a, &picture(&desk, p, *f, 1.0));
                assert!(d <= 1e-5, "{} {what}: frame {f} differs by {d}", t.id);
                *most = most.max(d);
            }
        };

        let keeps = layers.iter().all(|l| l.keeps_look());
        // The same clips put into one title keep their look. Their ids stay, so what is drawn by chance stays too.
        if keeps {
            let mut one = Editor::new((**old.project()).clone());
            let ids: Vec<Id> = one.project().active().tracks_of(TrackKind::Video).skip(1).flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
            one.apply(Command::Nest { ids, name: String::new(), title: true }).unwrap();
            let p = one.project().clone();
            assert_eq!((title_clips(&p, p.active()), p.active().clips().count()), (1, 2), "{}: the film and one title", t.id);
            same(&p, "as one title", &mut most);
            nested += 1;
        } else {
            kept.push(t.id.clone());
        }

        // Old titles of several clips are found and gathered, in one undo step.
        let plan = gather_titles(old.project(), s);
        assert_eq!(plan.is_empty(), !keeps || layers.len() < 2, "{}: {} layers", t.id, layers.len());
        if !plan.is_empty() {
            let mut one = Editor::new((**old.project()).clone());
            let steps = one.history().0.len();
            for c in plan {
                one.apply(c).unwrap();
            }
            assert_eq!(one.history().0.len(), steps + 1, "{}: one undo step", t.id);
            let p = one.project().clone();
            assert_eq!((title_clips(&p, p.active()), p.active().clips().count()), (1, 2), "{}: the film and one title", t.id);
            assert_eq!(p.active().tracks_of(TrackKind::Video).count(), 2, "{}: the tracks of the upper layers are gone", t.id);
            same(&p, "gathered", &mut most);
            gathered += 1;
        }

        // The new way: one clip from the start. Titles that draw by chance (dust, sparks) differ from one placing to the
        // next by their ids alone, in the old way too, so they are compared through gathering only.
        if keeps {
            let (mut twin, s2) = stage(3);
            old_way(&mut twin, s2, &layers, start);
            let by_chance = frames.iter().zip(&before).any(|(f, a)| worst(a, &picture(&desk, twin.project(), *f, 1.0)) > 0.0);
            let (mut new, s3) = stage(0);
            let track = new.apply(Command::AddTrack { sequence: s3, kind: TrackKind::Video, name: Some("Titles".into()), index: None, role: Some(TrackRole::Title) }).unwrap().first();
            new.apply(Command::AddTitle { track, start, name: String::new(), layers: layers.clone(), placement: Placement::Overwrite }).unwrap();
            let p = new.project().clone();
            assert_eq!((title_clips(&p, p.active()), p.active().clips().count()), (1, 2), "{}", t.id);
            if by_chance {
                by_ids.push(t.id.clone());
            } else {
                same(&p, "made as one clip", &mut most);
                made_new += 1;
            }
        }
    }
    println!("{} titles. As one title and equal: {nested}; gathered and equal: {gathered}; made new and equal: {made_new}; drawn by chance, so compared with their own ids only: {by_ids:?}; kept as layers: {kept:?}; largest difference of a colour value: {most}", titles.len());
    assert_eq!(nested + kept.len(), titles.len());
    assert!(gathered >= 55 && made_new >= 55, "gathered {gathered}, new {made_new}");
    assert_eq!(kept, ["title/opener-particles", "title/cinema-glow", "title/now-playing"], "only titles that light up the film or follow its sound stay as layers");
}

#[test]
fn the_title_of_a_0_1_0_film_is_gathered_and_looks_the_same() {
    let desk = Desk::new();
    let path = desk.dir.join("work").join("old.vvproj");
    std::fs::write(&path, OLD_FILM).unwrap();
    desk.call("project_open", json!({ "path": path.to_string_lossy() }));
    let before = desk.app.session.project();
    let frames = [29, 30, 34, 38, 45, 60, 100, 119, 120];
    let old: Vec<Frame> = frames.iter().map(|f| picture(&desk, &before, *f, 0.25)).collect();
    assert!(worst(&old[0], &old[5]) > 0.2, "the title is in the picture");
    let line = desk.call("timeline_get", json!({}));
    assert_eq!(line["tracks"].as_array().unwrap().iter().filter(|t| t["group"] == "title").count(), 3, "opening changed nothing: three tracks of title layers");

    let made = desk.call("title_gather", json!({}));
    assert_eq!((made["titles"].clone(), made["clips"][0]["content"]["type"].clone(), made["clips"][0]["text"].clone()), (json!(1), json!("title"), json!("Maya Okafor")), "{made}");
    let after = desk.app.session.project();
    let line = desk.call("timeline_get", json!({}));
    let own: Vec<&Value> = line["tracks"].as_array().unwrap().iter().filter(|t| t["group"] == "title").collect();
    assert_eq!((own.len(), own[0]["clips"].as_array().unwrap().len()), (1, 1), "one clip on one Titles track");
    for (f, a) in frames.iter().zip(&old) {
        let d = worst(a, &picture(&desk, &after, *f, 0.25));
        assert!(d <= 1e-5, "frame {f} differs by {d}");
    }
    assert_eq!(desk.call("title_gather", json!({}))["titles"], 0);
    desk.call("undo", json!({}));
    assert_eq!(desk.app.session.project().sequences, before.sequences, "one undo brings the three clips back");
}
