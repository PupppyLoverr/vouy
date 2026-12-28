//! Versions of one main film: texts from a table, shapes and lengths. And copies in other shapes, and zooms, as tools.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_core::{Id, Rate, TrackKind};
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
        let dir = std::env::temp_dir().join(format!("vv-variants-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), true).unwrap();
        Room { dir, app }
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        let r = self.app.call("user", tool, &a, &CallContext::detached());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r.structured.unwrap_or(Value::Null)
    }

    fn fails(&self, tool: &str, a: Value) -> String {
        let r = self.app.call("user", tool, &a, &CallContext::detached());
        assert!(r.is_error, "{tool} {a} should fail: {:?}", r.structured);
        format!("{:?}", r.content)
    }

    /// Footage with sound. With VV_VARIANTS_FOOTAGE a real file is used, for looking at.
    fn footage(&self) -> Value {
        let path = match std::env::var("VV_VARIANTS_FOOTAGE") {
            Ok(p) => PathBuf::from(p),
            Err(_) => {
                let path = self.dir.join("work/walk.mp4");
                let settings = ExportSettings { quality: 20, speed: "ultrafast".into(), audio: Some(AudioCodec::Aac), ..Default::default() };
                let mut e = Encoder::create(&path, &settings, 320, 180, Rate::new(25, 1), 48000).unwrap();
                for n in 0..400i64 {
                    let at = 40.0 + n as f32 * 0.6;
                    e.video(&Frame::from_fn(320, 180, |x, y| {
                        let near = (x as f32 - at).abs() < 16.0 && (y as f32 - 90.0).abs() < 24.0;
                        let v = if near { 0.8 } else { 0.02 + 0.03 * ((x / 9 + y / 9) % 2) as f32 };
                        [v, v * 0.9, v * 0.7, 1.0]
                    }))
                    .unwrap();
                    e.audio(&(n * 1920..(n + 1) * 1920).flat_map(|i| [(i as f32 * 0.03).sin() * 0.2; 2]).collect::<Vec<f32>>()).unwrap();
                }
                e.finish().unwrap();
                path
            }
        };
        self.call("media_import", json!({ "paths": [path] }))["added"][0]["id"].clone()
    }

    /// Four scenes of 16 seconds in all, a headline, a lower third and a price card.
    fn film(&self) -> Id {
        self.call("project_create", json!({ "name": "Kettle", "width": 1280, "height": 720, "fps": 25 }));
        let media = self.footage();
        self.call("clip_add", json!({ "clips": [
            { "media": media, "start": 0, "duration": 4, "in": 0, "with": "picture" },
            { "media": media, "start": 4, "duration": 4, "in": 4, "with": "picture" },
            { "media": media, "start": 8, "duration": 4, "in": 8, "with": "picture" },
            { "generator": "solid", "start": 12, "duration": 4, "params": { "color": "#16324a" } },
        ] }));
        self.call("title_add", json!({ "titles": [
            { "id": "title/title-bold", "start": 0.4, "seconds": 3.4, "fields": { "title": "Slow mornings", "subtitle": "A kettle that waits" } },
            { "id": "title/lower-third-card", "start": 8.4, "seconds": 3.2, "fields": { "name": "Two years old", "role": "Still the first boil" } },
            { "id": "title/price-card", "start": 12, "seconds": 4, "fields": { "name": "Stove kettle", "price": "$38", "before": "$52" } },
        ] }));
        self.call("scene_edit", json!({ "action": "set", "scenes": [
            { "name": "Hook", "start": 0, "end": 4 }, { "name": "Use", "start": 4, "end": 8 }, { "name": "Proof", "start": 8, "end": 12 }, { "name": "Offer", "start": 12, "end": 16 },
        ] }));
        self.app.session.project().active_sequence
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const TEXTS: &str = "Version,Headline,title-bold subtitle,price\n";

fn table(film: &vv_core::Project) -> String {
    let title = film.active().clips().find(|(_, c)| c.made.as_ref().is_some_and(|m| m.asset == "title/title-bold")).unwrap().1.name.clone();
    let head = TEXTS.replace("Headline", &format!("{title}.title")).replace("title-bold subtitle", "A kettle that waits");
    format!("{head}Calm,Slow mornings,,$38\nWork,Desk days,Tea before the first call,$36\nGift,A present that lasts,Wrapped and ready,$38\nCamp,Boils on any fire,Made for wind and rain,$41\n")
}

#[test]
fn four_texts_three_shapes_and_two_lengths_give_24_films() {
    let room = Room::new();
    let main = room.film();
    let before = room.app.session.project();
    let ask = json!({ "text": table(&before), "shapes": ["16:9", "9:16", "1:1"], "seconds": [16, 12] });
    let mut look = ask.clone();
    look["apply"] = false.into();
    let list = room.call("variants_make", look);
    assert_eq!((list["applied"].as_bool(), list["count"].as_u64(), list["left_out"].clone()), (Some(false), Some(24), json!([])), "{list:#}");
    assert_eq!(room.app.session.project().sequences.len(), before.sequences.len(), "a list changes nothing");

    let made = room.call("variants_make", ask);
    let p = room.app.session.project();
    let films = made["films"].as_array().unwrap();
    assert_eq!((films.len(), p.active_sequence), (24, main), "the main film stays open");
    assert_eq!(p.sequence(main), before.sequence(main), "and as it was");
    let rows = [("Calm", "Slow mornings", "A kettle that waits", "$38"), ("Work", "Desk days", "Tea before the first call", "$36"), ("Gift", "A present that lasts", "Wrapped and ready", "$38"), ("Camp", "Boils on any fire", "Made for wind and rain", "$41")];
    for f in films {
        let s = p.sequence(f["sequence"].as_u64().unwrap()).unwrap();
        assert_eq!(s.name, f["name"].as_str().unwrap());
        let name: Vec<&str> = s.name.split(", ").collect();
        let row = rows.iter().find(|r| r.0 == name[1]).unwrap();
        let size = match name[2] { "16:9" => (1280, 720), "9:16" => (720, 1280), "1:1" => (720, 720), n => panic!("{n}") };
        assert_eq!((s.settings.width, s.settings.height), size);
        let long = if name[3] == "12 s" { 12 } else { 16 };
        assert_eq!(s.duration(), long * 25, "{}", s.name);
        let scenes: Vec<&str> = s.scenes.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(scenes, if long == 12 { vec!["Hook", "Use", "Offer"] } else { vec!["Hook", "Use", "Proof", "Offer"] }, "{}", s.name);
        let origin = s.main.as_ref().unwrap();
        assert_eq!((origin.sequence, origin.differs.clone()), (main, vec![name[1].to_string(), name[3].to_string(), name[2].to_string()]));
        // The words of its row stand in the picture itself.
        let words: Vec<String> = s.clips().filter_map(|(_, c)| p.title_of(c)).flat_map(|t| t.clips().filter_map(|(_, c)| c.text())).map(|t| t.to_lowercase()).collect();
        for w in [row.1, row.2, row.3] {
            assert!(words.iter().any(|x| x.contains(&w.to_lowercase())), "{}: {w} in {words:?}", s.name);
        }
        assert_eq!(vv_ai::reframe::misfits(&p, s.id), []);
        assert!(s.clips().all(|(_, c)| c.made.as_ref().is_none_or(|m| m.size == [size.0, size.1])), "{}", s.name);
        // No picture is missing between the scenes.
        let mut at = 0;
        for c in &s.tracks_of(TrackKind::Video).find(|t| t.clips.iter().any(|c| c.name.contains("walk") || c.duration == 100)).unwrap().clips {
            assert_eq!(c.start, at, "{}", s.name);
            at = c.end();
        }
    }
    if let Ok(out) = std::env::var("VV_VARIANTS_SHEET") {
        sheet(&room, &p, films, &out);
    }
    // The copies say when the main film moved on, and one undo takes all of them back.
    let state = |v: &Value| v["sequences"].as_array().unwrap().iter().filter(|s| s["copy_of"]["main_film_changed_since"] == true).count();
    assert_eq!(state(&room.call("project_state", json!({}))), 0);
    let clip = p.sequence(main).unwrap().clips().next().unwrap().1.id;
    room.call("clip_update", json!({ "clips": [clip], "name": "Other", "enabled": false }));
    assert_eq!(state(&room.call("project_state", json!({}))), 24);
    room.call("undo", json!({ "steps": 2 }));
    assert_eq!(room.app.session.project().sequences.len(), before.sequences.len());
}

/// Three moments of every film on one picture, for a person to look at.
fn sheet(room: &Room, p: &vv_core::Project, films: &[Value], out: &str) {
    let (w, h, across) = (250usize, 250usize, 12usize);
    let rows = films.len().div_ceil(across / 3);
    let mut all = Frame::from_fn(w * across, h * rows, |_, _| [0.12, 0.12, 0.12, 1.0]);
    for (i, f) in films.iter().enumerate() {
        let s = p.sequence(f["sequence"].as_u64().unwrap()).unwrap();
        let k = (h - 10) as f32 / s.settings.width.max(s.settings.height) as f32;
        let last = s.duration() - 45;
        for (j, at) in [50, if s.duration() == 400 { 250 } else { 150 }, last].into_iter().enumerate() {
            let pic = room.app.session.render_project(p, s.id, at, vv_render::Options { scale: k, sdr_preview: true, ..Default::default() });
            let (x0, y0) = ((i * 3 + j) % across * w + (w - pic.width()) / 2, (i * 3 / across) * h + (h - pic.height()) / 2);
            for y in 0..pic.height() {
                let from = (y0 + y) * w * across + x0;
                all.pixels_mut()[from..from + pic.width()].copy_from_slice(pic.row(y));
            }
        }
    }
    vv_media::write_image(std::path::Path::new(out), &all).unwrap();
}

#[test]
fn a_text_that_does_not_fit_is_named_with_its_line() {
    let room = Room::new();
    room.film();
    let p = room.app.session.project();
    let long = "Incomprehensibilities notwithstanding, an extraordinarily long headline that somebody pasted out of a press release about kettles, stoves, mornings and everything else that was on their mind";
    let text = format!("{}Long,\"{long}\",,$38\n", table(&p));
    let v = room.call("variants_make", json!({ "text": text, "shapes": ["9:16"], "apply": false }));
    assert_eq!(v["count"], 4, "{v:#}");
    let left = v["left_out"].as_array().unwrap();
    assert_eq!((left.len(), left[0]["row"].as_u64()), (1, Some(6)), "{left:?}");
    assert!(left[0]["name"].as_str().unwrap().ends_with("Long, 9:16"), "{left:?}");
    assert_eq!((left[0]["lines"][0]["field"].as_str(), left[0]["lines"][0]["line"].as_str()), (Some("title"), Some(long)), "{left:?}");

    // What the table or the lengths get wrong is said before anything is made.
    let wrong = room.fails("variants_make", json!({ "text": "Slogan\nHello\n" }));
    assert!(wrong.contains("No text in the film is called 'Slogan'") && wrong.contains("Slow mornings"), "{wrong}");
    assert!(room.fails("variants_make", json!({ "text": "Title,price\nHello,$1\n", "shapes": ["wide"] })).contains("not a shape"));
    assert!(room.fails("variants_make", json!({})).contains("Say what the versions differ in"));
    let short = room.call("variants_make", json!({ "seconds": [6], "apply": false }));
    assert!(short["left_out"][0]["why"].as_str().unwrap().contains("\"Hook\" and \"Offer\" alone take 8 s, more than 6 s"), "{short:#}");
    let kept = room.call("variants_make", json!({ "seconds": [6], "keep": ["proof"] }));
    assert_eq!((kept["films"][0]["seconds"].as_f64(), kept["films"][0]["without"].clone()), (Some(4.0), json!(["Hook", "Use", "Offer"])), "{kept:#}");
}

#[test]
fn several_shapes_and_a_zoom_as_tools() {
    let room = Room::new();
    let main = room.film();
    let v = room.call("reframe", json!({ "formats": ["9:16", "1:1", "4:5"] }));
    assert_eq!(v["applied"], true, "{v:#}");
    let p = room.app.session.project();
    let copies: Vec<(u32, u32)> = p.sequences.iter().filter(|s| s.main.as_ref().is_some_and(|m| m.sequence == main)).map(|s| (s.settings.width, s.settings.height)).collect();
    assert_eq!(copies, [(720, 1280), (720, 720), (720, 900)]);
    assert_eq!((p.active().settings.width, p.active().settings.height), (720, 1280), "the first copy is open");
    // Said in plain words while the tall copy is open: the other two come from the main film again.
    room.call("ask_editor", json!({ "request": "make it 9:16, 1:1 and 4:5" }));
    let p = room.app.session.project();
    assert_eq!(p.sequences.iter().filter(|s| s.main.as_ref().is_some_and(|m| m.sequence == main && m.differs.len() == 1)).count(), 5, "{:?}", p.sequences.iter().map(|s| &s.name).collect::<Vec<_>>());

    let clicks = room.dir.join("work/clicks.json");
    std::fs::write(&clicks, r#"[{"time": 5.0, "place": [0.8, 0.2], "button": "left"}, {"time": 30, "place": [0.5, 0.5]}]"#).unwrap();
    let clip = p.sequence(main).unwrap().clips().find(|(_, c)| c.start == 100).unwrap().1.id;
    let z = room.call("zoom_to", json!({ "sequence": main, "clip": clip, "clicks": clicks }));
    assert_eq!((z["applied"].as_bool(), z["summary"].as_str()), (Some(true), Some("1 zoom for 1 place.")), "{z:#}");
    let p = room.app.session.project();
    let c = p.find_clip(clip).unwrap().2;
    assert_eq!(c.transform["scale"].keys.iter().map(|k| k.v.point()[0]).fold(0.0, f64::max), 160.0);
    assert!(c.transform["scale"].keys.iter().any(|k| k.t == 25), "a click at 5 s of the file is 1 s into this clip");
    assert!(room.fails("zoom_to", json!({ "sequence": main })).contains("Say what to enlarge"));
    assert!(room.fails("zoom_to", json!({ "places": [{ "time": 1, "place": [0.5] }] })).contains("two numbers"));
}

#[test]
fn a_copy_is_not_taken_for_the_main_film_in_silence() {
    let room = Room::new();
    let main = room.film();
    room.call("variants_make", json!({ "shapes": ["1:1"] }));
    let p = room.app.session.project();
    let copy = p.sequences.iter().find(|s| s.main.is_some()).unwrap().clone();
    let ask = json!({ "seconds": [12], "apply": false });
    let with = |id: Id| {
        let mut a = ask.clone();
        a["sequence"] = id.into();
        a
    };
    let e = room.fails("variants_make", with(copy.id));
    assert!(e.contains(&copy.name) && e.contains(&format!("Give sequence {main}")), "{e}");
    assert_eq!(room.app.session.project().sequences.len(), p.sequences.len());
    assert!(room.call("variants_make", with(main)).get("made_from_main_film").is_none());
    // Without an id the open copy leads to the main film, and the answer says so.
    room.app.session.apply("user", vv_core::edit::Command::SetActiveSequence { id: copy.id }).unwrap();
    assert_eq!(room.call("variants_make", ask)["made_from_main_film"]["sequence"], json!(main));
}
