//! How an agent looks and searches: moments that go into the film as they are, one picture for each different shot, places
//! read from a grid, ready arrangements, and files for other editors.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command as Program, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_core::{Rate, StartTime, TrackKind};
use vv_engine::Folders;
use vv_frame::Frame;
use vv_mcp::{CallContext, Content, ToolResult};
use vv_media::{AudioCodec, Encoder, ExportSettings};
use vv_tools::App;

const PERSON: &str = "user";

struct Room {
    dir: PathBuf,
    app: Arc<App>,
}

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-sight-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), true).unwrap();
        app.session.set_auto_analyse(false);
        Room { dir, app }
    }

    fn film(&self, width: u32, height: u32) {
        self.call("project_create", json!({ "name": "Look", "width": width, "height": height, "fps": 25, "discard": true }));
    }

    fn answer(&self, tool: &str, a: Value) -> ToolResult {
        let r = self.app.call(PERSON, tool, &a, &CallContext::detached());
        assert!(!r.is_error, "{tool} {a}: {:?}", r.content);
        r
    }

    fn call(&self, tool: &str, a: Value) -> Value {
        self.answer(tool, a).structured.unwrap_or(Value::Null)
    }

    fn fails(&self, tool: &str, a: Value) -> String {
        let r = self.app.call(PERSON, tool, &a, &CallContext::detached());
        assert!(r.is_error, "{tool} {a} should fail");
        r.content.iter().filter_map(|c| if let Content::Text(t) = c { Some(t.as_str()) } else { None }).collect()
    }

    /// The picture of an answer, as the model gets it, and what is said about it.
    fn look(&self, tool: &str, a: Value) -> (Frame, Value) {
        static N: AtomicU32 = AtomicU32::new(0);
        let r = self.answer(tool, a);
        let bytes = r.content.iter().find_map(|c| if let Content::Image(b, _) = c { Some(b.clone()) } else { None }).expect("a picture");
        let n = N.fetch_add(1, Ordering::Relaxed);
        let path = self.dir.join(format!("{tool}-{n}.jpg"));
        std::fs::write(&path, &bytes).unwrap();
        if let Some(keep) = std::env::var_os("VV_KEEP_PICTURES") {
            let _ = std::fs::write(Path::new(&keep).join(format!("{}-{tool}-{n}.jpg", std::thread::current().name().unwrap_or("test"))), &bytes);
        }
        (vv_media::read_image(&path, None, Default::default()).unwrap(), r.structured.unwrap_or(Value::Null))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join("work").join(name)
    }

    fn import(&self, path: &Path) -> Value {
        self.call("media_import", json!({ "paths": [path] }))["added"][0]["id"].clone()
    }

    fn steps(&self) -> usize {
        self.app.session.history().0.len()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Writes a film of 25 frames in a second.
fn write(path: &Path, size: (u32, u32), frames: i64, sound: bool, draw: impl Fn(i64) -> Frame) {
    let settings = ExportSettings { quality: 14, speed: "ultrafast".into(), keyframe_interval: 1.0, audio: sound.then_some(AudioCodec::Aac), ..Default::default() };
    let mut e = Encoder::create(path, &settings, size.0, size.1, Rate::new(25, 1), 48000).unwrap();
    for n in 0..frames {
        e.video(&draw(n)).unwrap();
        if sound {
            e.audio(&(0..1920).flat_map(|i| [(i as f32 * 0.03).sin() * 0.2; 2]).collect::<Vec<f32>>()).unwrap();
        }
    }
    e.finish().unwrap();
}

/// Four looks that have nothing in common.
fn scene(kind: usize, w: usize, h: usize) -> Frame {
    Frame::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        match kind {
            0 => [0.1, 0.25 + 0.4 * v, 0.8 - 0.5 * v, 1.0],
            1 if (x / 20 + y / 20) % 2 == 0 => [0.7, 0.1, 0.05, 1.0],
            1 => [0.02, 0.02, 0.02, 1.0],
            2 if (u - 0.5).hypot(v - 0.5) < 0.3 => [0.9, 0.85, 0.2, 1.0],
            2 => [0.05, 0.3, 0.08, 1.0],
            _ => [u * 0.8, u * 0.8, u * 0.8, 1.0],
        }
    })
}

/// Shots that begin at these frames, each with its look.
fn shots(path: &Path, list: &[(i64, usize)], end: i64) {
    write(path, (320, 180), end, true, |n| scene(list.iter().rev().find(|s| n >= s.0).unwrap().1, 320, 180));
}

/// A dark picture with a bright spot, at a part of its width and height.
fn spot(path: &Path, size: (u32, u32), at: [f64; 2]) {
    let (w, h) = (size.0 as f64, size.1 as f64);
    write(path, size, 50, false, |_| {
        Frame::from_fn(size.0 as usize, size.1 as usize, |x, y| {
            let near = (x as f64 + 0.5 - at[0] * w).hypot(y as f64 + 0.5 - at[1] * h) < h * 0.05;
            if near { [1.0, 1.0, 1.0, 1.0] } else { [0.02, 0.03, 0.05, 1.0] }
        })
    });
}

/// Where the bright spot is in a picture, from 0 to 1.
fn bright(f: &Frame) -> Option<[f64; 2]> {
    bright_above(f, f.height())
}

/// The same in the upper rows only, since the words under a picture are bright too.
fn bright_above(f: &Frame, h: usize) -> Option<[f64; 2]> {
    let w = f.width();
    let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
    for (i, p) in f.pixels()[..w * h].iter().enumerate() {
        if p[0] > 0.7 && p[1] > 0.7 && p[2] > 0.7 {
            x += (i % w) as f64 + 0.5;
            y += (i / w) as f64 + 0.5;
            n += 1.0;
        }
    }
    (n > 3.0).then(|| [x / n / w as f64, y / n / h as f64])
}

/// The square that a place lies in, as a reader of the grid would name it.
fn square(grid: &Value, at: [f64; 2]) -> i64 {
    let (columns, rows) = (grid["columns"].as_i64().unwrap(), grid["rows"].as_i64().unwrap());
    (at[1] * rows as f64) as i64 * columns + (at[0] * columns as f64) as i64 + 1
}

fn pair(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}

#[test]
fn a_moment_that_is_found_goes_into_the_film_as_it_is() {
    let room = Room::new();
    room.film(320, 180);
    shots(&room.file("harbour.mp4"), &[(0, 0), (50, 1), (125, 2)], 200);
    shots(&room.file("silent.mp4"), &[(0, 3)], 25);
    let media = room.import(&room.file("harbour.mp4"));
    room.import(&room.file("silent.mp4"));
    let words = "We left early that day. The old harbour was quiet and still. Then the rain came.";
    let words: Vec<Value> = words.split(' ').enumerate().map(|(i, w)| json!({ "text": w, "start": 0.5 + i as f64 * 0.4, "end": 0.8 + i as f64 * 0.4 })).collect();
    room.call("media_transcript", json!({ "media": media, "words": words }));
    let found = room.call("media_search", json!({ "query": "quiet harbour" }));
    let hit = &found["hits"][0];
    assert_eq!((&hit["media"], &hit["kind"]), (&media, &json!("said")), "{found}");
    assert!(hit["text"].as_str().unwrap().contains("harbour was quiet") && !hit["reason"].as_str().unwrap().is_empty(), "{hit}");
    let score = hit["score"].as_f64().unwrap();
    assert!(score > 0.3 && score <= 1.0, "{hit}");
    assert!(hit.get("in_film").is_none());
    // The answer says what it could not know, and what helps.
    let come = &found["still_to_come"];
    assert_eq!((&come["never_looked_at"], &come["words_not_written_down"]), (&json!(2), &json!(1)), "{come}");
    assert!(come["means"].as_str().unwrap().contains("media_analyse") && come["means"].as_str().unwrap().contains("media_transcribe"));
    // The hit goes into clip_add without a change.
    let made = room.call("clip_add", json!({ "clips": [hit["clip"]] }));
    let clip = &made["clips"][0];
    let (from, to) = (hit["start"].as_f64().unwrap(), hit["end"].as_f64().unwrap());
    assert!((clip["source"][0].as_f64().unwrap() - from).abs() < 0.05 && (clip["end"].as_f64().unwrap() - (to - from)).abs() < 0.05, "{clip} for {hit}");
    // Now it says where the film has it.
    let again = room.call("media_search", json!({ "query": "quiet harbour" }));
    let at = &again["hits"][0]["in_film"];
    assert_eq!(at["clip"], clip["id"], "{again}");
    assert!(at["from"].as_f64().unwrap() < 0.1 && at["to"].as_f64().unwrap() > 1.0, "{at}");
    // Words that are only in the film have their own list.
    room.call("clip_add", json!({ "clips": [{ "generator": "title", "start": 1, "duration": 1, "params": { "text": "Lighthouse at dawn" } }] }));
    let title = room.call("media_search", json!({ "query": "lighthouse" }));
    assert_eq!(title["hits"], json!([]));
    assert!(title["film"][0]["text"].as_str().unwrap().contains("Lighthouse"), "{title}");
    assert_eq!(title["film"][0]["at"]["from"], 1.0);
}

#[test]
fn a_sheet_has_one_picture_for_each_different_shot() {
    let room = Room::new();
    room.film(320, 180);
    // Short and long shots, and the first look comes back at the end.
    let list = [(0, 0), (15, 1), (90, 2), (110, 3), (122, 0)];
    shots(&room.file("cut.mp4"), &list, 150);
    shots(&room.file("other.mp4"), &[(0, 2)], 50);
    let (media, other) = (room.import(&room.file("cut.mp4")), room.import(&room.file("other.mp4")));
    let look_of = |t: f64| list.iter().rev().find(|s| t * 25.0 >= s.0 as f64 - 0.01).unwrap().1;
    for analysed in [false, true] {
        if analysed {
            room.call("media_analyse", json!({ "media": [media, other] }));
        }
        let (sheet, told) = room.look("media_view", json!({ "media": media }));
        let pictures = told["pictures"].as_array().unwrap();
        let mut looks: Vec<usize> = pictures.iter().map(|p| look_of(p["seconds"].as_f64().unwrap())).collect();
        looks.sort();
        assert_eq!(looks, [0, 1, 2, 3], "analysed: {analysed}, {told}");
        let first = pictures.iter().find(|p| look_of(p["seconds"].as_f64().unwrap()) == 0).unwrap();
        assert!(first["also"].as_array().is_some_and(|a| !a.is_empty()), "the look that comes back is told, not shown twice: {told}");
        assert!(sheet.width() > 600 && sheet.width() <= 1536, "{:?}", sheet.size());
        assert_eq!(room.call("media_view", json!({ "media": media, "count": 2 }))["pictures"].as_array().unwrap().len(), 2);
    }
    // A part of the file, and several files on one sheet.
    let part = room.call("media_view", json!({ "media": media, "from": 0.7, "to": 4.2 }));
    let looks: Vec<usize> = part["pictures"].as_array().unwrap().iter().map(|p| look_of(p["seconds"].as_f64().unwrap())).collect();
    assert_eq!(looks, [1, 2], "{part}");
    let both = room.call("media_view", json!({ "media": [media, other] }));
    let files: Vec<&Value> = both["pictures"].as_array().unwrap().iter().map(|p| &p["media"]).collect();
    assert_eq!(files.iter().filter(|m| **m == &media).count(), 4, "{both}");
    assert_eq!(files.iter().filter(|m| **m == &other).count(), 1, "{both}");
}

#[test]
fn a_place_on_footage_is_read_from_the_grid() {
    let room = Room::new();
    for (name, size, at) in [("wide.mp4", (640, 360), [0.73, 0.31]), ("tall.mp4", (360, 640), [0.22, 0.81])] {
        room.film(640, 360);
        spot(&room.file(name), size, at);
        let media = room.import(&room.file(name));
        let (picture, told) = room.look("media_view", json!({ "media": media, "seconds": 1 }));
        assert!(told.get("grid").is_none() && told.get("place").is_none());
        // The band with the time stands under the picture, so the picture is found by its shape.
        let rows = (picture.width() as f64 * size.1 as f64 / size.0 as f64) as usize;
        assert!(rows < picture.height(), "{:?}", picture.size());
        let seen = bright_above(&picture, rows).unwrap();
        assert!((seen[0] - at[0]).abs() < 0.02 && (seen[1] - at[1]).abs() < 0.02, "{seen:?} is not {at:?}");
        let (_, told) = room.look("media_view", json!({ "media": media, "seconds": 1, "grid": true }));
        let n = square(&told["grid"], seen);
        let (_, told) = room.look("media_view", json!({ "media": media, "seconds": 1, "grid": true, "cells": [n] }));
        let (center, half) = (pair(&told["place"]["center"]), pair(&told["place"]["size"]).map(|v| v / 2.0 + 1e-3));
        assert!((center[0] - at[0]).abs() <= half[0] && (center[1] - at[1]).abs() <= half[1], "{told}");
        // A second look at that part alone gives a place that is ten times as exact.
        let area = told["place"]["area"].clone();
        let (_, near) = room.look("media_view", json!({ "media": media, "seconds": 1, "grid": true, "area": area }));
        let a: Vec<f64> = area.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let inside = [(at[0] - a[0]) / (a[2] - a[0]), (at[1] - a[1]) / (a[3] - a[1])];
        let told = room.call("media_view", json!({ "media": media, "seconds": 1, "area": area, "cells": [square(&near["grid"], inside)] }));
        let center = pair(&told["place"]["center"]);
        assert!((center[0] - at[0]).abs() < 0.02 && (center[1] - at[1]).abs() < 0.02, "{told}");
        let e = room.fails("media_view", json!({ "media": media, "seconds": 1, "cells": [5000] }));
        assert!(e.contains("from 1 to"), "{e}");
    }
}

#[test]
fn a_place_in_the_film_fits_masks_crops_and_tracking() {
    let room = Room::new();
    let at = [0.3, 0.6];
    for (how, change) in [
        ("as it is", json!({})),
        ("small and aside", json!({ "transform.scale": [60, 60], "transform.position": [90, -40] })),
        ("mirrored", json!({ "transform.flip_x": true, "transform.scale": [80, 80] })),
        ("cropped and turned", json!({ "transform.crop_left": 10, "transform.crop_top": 20, "transform.rotation": 90, "transform.scale": [90, 90] })),
    ] {
        room.film(640, 360);
        spot(&room.file("spot.mp4"), (640, 360), at);
        let media = room.import(&room.file("spot.mp4"));
        let clip = room.call("clip_add", json!({ "clips": [{ "media": media, "in": 0, "out": 2 }] }))["clips"][0]["id"].clone();
        if change != json!({}) {
            room.call("param_set", json!({ "clips": [clip], "values": change }));
        }
        let (picture, told) = room.look("view_frame", json!({ "time": 1, "grid": true }));
        let seen = bright(&room.look("view_frame", json!({ "time": 1 })).0).unwrap_or_else(|| panic!("{how}: the spot is not in {:?}", picture.size()));
        let cell = square(&told["grid"], seen);
        let (_, told) = room.look("view_frame", json!({ "time": 1, "cells": [cell] }));
        let place = &told["place"];
        assert_eq!(place["clip"], clip, "{how}: {told}");
        let on_clip = if how == "mirrored" { [1.0 - at[0], at[1]] } else { at };
        let (center, half) = (pair(&place["center"]), pair(&place["size"]).map(|v| v / 2.0 + 0.004));
        assert!((center[0] - on_clip[0]).abs() <= half[0] && (center[1] - on_clip[1]).abs() <= half[1], "{how}: {place} should hold {on_clip:?}");
        // A mask with these numbers keeps the spot and hides the rest. The square may touch the spot at its side only, so it is made wider.
        let size = pair(&place["size"]).map(|v| v * 3.0);
        let masked = room.call("mask_edit", json!({ "action": "add", "clip": clip, "shape": "rectangle", "cuts_layer": true, "params": { "center": place["center"], "size": size } }));
        let kept = bright(&room.look("view_frame", json!({ "time": 1 })).0).unwrap_or_else(|| panic!("{how}: the mask hides the spot"));
        assert!((kept[0] - seen[0]).abs() < 0.02 && (kept[1] - seen[1]).abs() < 0.02, "{how}: {kept:?} {seen:?}");
        // The same mask the other way round takes it away.
        room.call("mask_edit", json!({ "action": "update", "mask": masked["mask"], "invert": true }));
        assert!(bright(&room.look("view_frame", json!({ "time": 1 })).0).is_none(), "{how}: the mask is not over the spot");
        room.call("mask_edit", json!({ "action": "remove", "mask": masked["mask"] }));
        // The crop shows this square and nothing else.
        if how == "as it is" {
            room.call("param_set", json!({ "clips": [clip], "values": place["crop"] }));
            let cut = room.look("view_frame", json!({ "time": 1 })).0;
            let lit = cut.pixels().iter().filter(|p| p[3] > 0.0 && p[2] > 0.03).count() as f64 / cut.pixels().len() as f64;
            let own = pair(&place["size"]);
            assert!(lit <= own[0] * own[1] * 1.3, "{lit} of the picture is left, not {}", own[0] * own[1]);
        }
        // Tracking looks at the file, so it gets the place as the file has it.
        let file = pair(place.get("center_for_track_motion").unwrap_or(&place["center"]));
        assert!((file[0] - at[0]).abs() <= half[0] && (file[1] - at[1]).abs() <= half[1], "{how}: {file:?}");
    }
    // Where nothing is seen it says so.
    room.film(640, 360);
    room.call("clip_add", json!({ "clips": [{ "generator": "solid", "start": 0, "duration": 2, "transform": { "scale": [20, 20] } }] }));
    let told = room.call("view_frame", json!({ "time": 1, "cells": [1] }));
    assert!(told["place"]["note"].as_str().unwrap().contains("No clip"), "{told}");
}

#[test]
fn a_strip_names_the_clip_under_each_picture() {
    let room = Room::new();
    room.film(320, 180);
    let made = room.call(
        "clip_add",
        json!({ "clips": [
            { "generator": "solid", "start": 0, "duration": 2, "name": "Sea", "params": { "color": "#205080" } },
            { "generator": "solid", "start": 2, "duration": 2, "name": "Forest", "params": { "color": "#206030" } },
        ] }),
    );
    let (sheet, told) = room.look("view_strip", json!({ "count": 4, "grid": true }));
    let names: Vec<&str> = told["pictures"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Sea", "Sea", "Forest", "Forest"]);
    assert_eq!(told["pictures"][3]["clip"], made["clips"][1]["id"]);
    assert_eq!(told["pictures"][3]["seconds"], 3.48);
    assert!(told["grid"]["columns"].as_i64().unwrap() >= 5 && sheet.width() <= 1536);
}

#[test]
fn an_arrangement_is_one_step_and_shows_every_clip() {
    let room = Room::new();
    for (w, h) in [(640, 360), (360, 360), (360, 640)] {
        room.film(w, h);
        shots(&room.file("a.mp4"), &[(0, 1)], 75);
        shots(&room.file("b.mp4"), &[(0, 2)], 100);
        let media: Vec<Value> = ["a.mp4", "b.mp4", "a.mp4"].iter().map(|n| room.call("media_import", json!({ "paths": [room.file(n)] }))).map(|v| v["added"].get(0).or(v["already_there"].get(0)).unwrap()["id"].clone()).collect();
        let list: Vec<Value> = media.iter().map(|m| json!({ "media": m, "in": 0, "out": 3 })).collect();
        room.call("clip_add", json!({ "clips": list }));
        let clips: Vec<Value> = room.app.session.project().active().tracks_of(TrackKind::Video).flat_map(|t| &t.clips).map(|c| c.id.into()).collect();
        assert_eq!(clips.len(), 3);
        let before = room.steps();
        let dry = room.call("layout_apply", json!({ "layout": "side_by_side", "clips": clips[..2], "dry_run": true }));
        assert_eq!((dry["dry_run"].as_bool(), room.steps()), (Some(true), before));
        let done = room.call("layout_apply", json!({ "layout": "side_by_side", "clips": clips[..2] }));
        assert_eq!(room.steps(), before + 1, "one step");
        assert_eq!(room.app.session.history().0.last().map(String::as_str), Some("Arrange: side by side"));
        let places = done["places_in_pixels"].as_array().unwrap();
        let first = &places[0];
        if h > w {
            assert_eq!((&first["right"], &first["bottom"]), (&json!(w as f64), &json!(h as f64 / 2.0)));
        } else {
            assert_eq!((&first["right"], &first["bottom"]), (&json!(w as f64 / 2.0), &json!(h as f64)));
        }
        assert!(done["clips"].as_array().unwrap().iter().all(|c| c["start"] == 0.0 && c["end"] == 3.0), "{done}");
        // Both looks are in the picture: the red squares of the first and the green ground of the second.
        let f = room.look("view_frame", json!({ "time": 1 })).0;
        let (red, green) = f.pixels().iter().fold((0, 0), |(r, g), p| (r + (p[0] > 0.3 && p[1] < 0.2) as usize, g + (p[1] > 0.2 && p[0] < 0.15) as usize));
        let all = f.pixels().len();
        assert!(red * 6 > all && green * 6 > all, "{w}x{h}: {red} and {green} of {all}");
        room.call("undo", json!({}));
        assert_eq!(room.call("timeline_get", json!({}))["seconds"], 9.0);
        for layout in ["corner", "stacked"] {
            room.call("layout_apply", json!({ "layout": layout, "clips": clips[..2], "corner": "top_left" }));
            room.look("view_frame", json!({ "time": 1 }));
            room.call("undo", json!({}));
        }
        room.call("layout_apply", json!({ "layout": "thirds", "clips": clips[..3], "gap": 6 }));
        room.look("view_frame", json!({ "time": 1 }));
        room.call("undo", json!({}));
    }
    let e = room.fails("layout_apply", json!({ "layout": "grid", "clips": [1, 2, 3] }));
    assert!(e.contains("timeline_get") || e.contains("takes 4"), "{e}");
}

#[test]
fn a_recording_says_when_and_where_it_was_made() {
    let room = Room::new();
    room.film(320, 180);
    let path = room.file("card.mov");
    let made = Program::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=320x180:d=0.4:r=25", "-c:v", "mjpeg"])
        .args(["-metadata", "creation_time=2026-03-14T09:26:53Z", "-metadata:s:v", "reel_name=A001C002", "-timecode", "10:11:12:13"])
        .arg(&path)
        .stdout(Stdio::null())
        .status()
        .expect("this test needs the ffmpeg program");
    assert!(made.success());
    let media = room.import(&path);
    let list = room.call("media_list", json!({}));
    for v in [&list["media"][0], &room.call("media_get", json!({ "media": media })), &room.call("media_get", json!({ "media": [media] }))["media"][0]] {
        assert_eq!((&v["start_timecode"], &v["recorded"], &v["reel"]), (&json!("10:11:12:13"), &json!("2026-03-14T09:26:53Z"), &json!("A001C002")), "{v}");
    }
    let start = room.app.session.project().media[0].info.start;
    assert!(matches!(start, Some(StartTime { drop: false, .. })));
    // The file for another program carries it, and the way the program wants it.
    room.call("clip_add", json!({ "clips": [{ "media": media }] }));
    let write = |target: Option<&str>| {
        let to = room.file(&format!("cut-{}.fcpxml", target.unwrap_or("plain")));
        let mut a = json!({ "path": to, "format": "fcpxml" });
        if let Some(t) = target {
            a["for"] = t.into();
        }
        let r = room.call("export_timeline", a);
        (std::fs::read_to_string(&to).unwrap(), r["report"].to_string())
    };
    let (plain, any, resolve, premiere) = (write(None), write(Some("any")), write(Some("resolve")), write(Some("premiere")));
    assert_eq!(plain.0, any.0, "without it nothing changes for a caller of today");
    assert!(resolve.0 != plain.0 || resolve.1 != plain.1);
    assert!(premiere.1.contains("Premiere Pro may not read"), "{}", premiere.1);
    let e = room.fails("export_timeline", json!({ "path": room.file("x.xml"), "format": "fcpxml", "for": "avid" }));
    assert!(e.contains("resolve"), "{e}");
}

#[test]
fn a_square_of_a_tall_film_is_the_place_that_it_shows() {
    let room = Room::new();
    // Wide and tall footage, whole and filling, in a tall film.
    for (size, at) in [((640, 360), [0.42, 0.3]), ((360, 640), [0.8, 0.12]), ((360, 640), [0.2, 0.9])] {
        for change in [json!({}), json!({ "transform.fit": "fill" }), json!({ "transform.scale": [70, 70], "transform.position": [20, 100] })] {
            room.film(360, 640);
            spot(&room.file("spot.mp4"), size, at);
            let media = room.import(&room.file("spot.mp4"));
            let clip = room.call("clip_add", json!({ "clips": [{ "media": media, "in": 0, "out": 2 }] }))["clips"][0]["id"].clone();
            room.call("param_set", json!({ "clips": [clip], "values": if change == json!({}) { json!({ "transform.opacity": 100 }) } else { change.clone() } }));
            let (picture, told) = room.look("view_frame", json!({ "time": 1, "grid": true }));
            assert!(picture.height() > picture.width(), "{:?}", picture.size());
            let seen = bright(&room.look("view_frame", json!({ "time": 1 })).0).unwrap_or_else(|| panic!("{size:?} {change}: no spot"));
            let place = room.call("view_frame", json!({ "time": 1, "cells": [square(&told["grid"], seen)] }))["place"].clone();
            let (center, half) = (pair(&place["center"]), pair(&place["size"]).map(|v| v / 2.0 + 0.006));
            assert!(place["clip"] == clip && (center[0] - at[0]).abs() <= half[0] && (center[1] - at[1]).abs() <= half[1], "{size:?} {change}: {place} should hold {at:?}");
        }
    }
}

/// Clips that were moved, enlarged or turned by keyframes stand in an arrangement like any other.
#[test]
fn an_arrangement_of_clips_with_keyframes_stands_still_in_its_places() {
    let room = Room::new();
    room.film(640, 360);
    shots(&room.file("a.mp4"), &[(0, 1)], 75);
    shots(&room.file("b.mp4"), &[(0, 2)], 75);
    let media: Vec<Value> = ["a.mp4", "b.mp4"].iter().map(|n| room.import(&room.file(n))).collect();
    let made = room.call("clip_add", json!({ "clips": media.iter().map(|m| json!({ "media": m, "in": 0, "out": 3 })).collect::<Vec<_>>() }));
    let clips: Vec<Value> = room.app.session.project().active().tracks_of(TrackKind::Video).flat_map(|t| &t.clips).map(|c| c.id.into()).collect();
    assert_eq!(clips.len(), 2, "{made}");
    let back = |steps: i64| assert!(!room.app.call(PERSON, "undo", &json!({ "steps": steps }), &CallContext::detached()).is_error);
    let picture = |t: f64| room.look("view_frame", json!({ "time": t })).0;
    let apart = |a: &Frame, b: &Frame| a.pixels().iter().zip(b.pixels()).map(|(a, b)| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>()).sum::<f32>() / a.pixels().len() as f32;
    let mut wrong = vec![];
    for layout in ["side_by_side", "stacked", "corner"] {
        room.call("layout_apply", json!({ "layout": layout, "clips": clips }));
        let plain = [0.1, 1.5, 2.8].map(&picture);
        back(1);
        for (path, from, to) in [
            ("transform.scale", json!([100, 100]), json!([180, 180])),
            ("transform.position", json!([0, 0]), json!([200, 60])),
            ("transform.crop_left", json!(0), json!(40)),
            ("transform.rotation", json!(0), json!(40)),
            ("transform.anchor", json!([0, 0]), json!([80, 0])),
        ] {
            let r = room.app.call(PERSON, "animate", &json!({ "clip": clips[0], "path": path, "keys": [{ "time": 0, "value": from }, { "time": 3, "value": to }] }), &CallContext::detached());
            if r.is_error {
                println!("{path}: {:?}", r.content);
                continue;
            }
            let told = room.call("layout_apply", json!({ "layout": layout, "clips": clips }));
            let far: Vec<f32> = [0.1, 1.5, 2.8].iter().zip(&plain).map(|(t, p)| apart(&picture(*t), p)).collect();
            if far.iter().any(|f| *f > 0.02) && !told["notes"].to_string().contains("turned") {
                wrong.push(format!("{layout} {path}: {far:?} {}", told["notes"]));
            }
            back(2);
        }
        // Turned without keyframes.
        for (turn, says) in [(80, true), (90, false)] {
            room.call("param_set", json!({ "clips": [clips[0]], "values": { "transform.rotation": turn } }));
            let told = room.call("layout_apply", json!({ "layout": layout, "clips": clips }));
            if told["notes"].to_string().contains("turned") != says {
                wrong.push(format!("{layout} turned by {turn}: {}", told["notes"]));
            }
            back(2);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Clips on their side fill their places, and what stands upright in them is still turned.
#[test]
fn an_arrangement_of_clips_on_their_side_leaves_no_hole() {
    let room = Room::new();
    for (w, h) in [(640, 360), (360, 640)] {
        room.film(w, h);
        room.call("sequence_update", json!({ "background": "#ff00ff" }));
        spot(&room.file("wide.mp4"), (640, 360), [0.3, 0.3]);
        spot(&room.file("tall.mp4"), (360, 640), [0.6, 0.3]);
        let media: Vec<Value> = ["wide.mp4", "tall.mp4"].iter().map(|n| room.import(&room.file(n))).collect();
        room.call("clip_add", json!({ "clips": media.iter().map(|m| json!({ "media": m, "in": 0, "out": 2 })).collect::<Vec<_>>() }));
        let clips: Vec<Value> = room.app.session.project().active().tracks_of(TrackKind::Video).flat_map(|t| &t.clips).map(|c| c.id.into()).collect();
        for turn in [90, -90, 180] {
            for layout in ["side_by_side", "stacked", "corner"] {
                room.call("param_set", json!({ "clips": clips, "values": { "transform.rotation": turn } }));
                let told = room.call("layout_apply", json!({ "layout": layout, "clips": clips }));
                let f = room.look("view_frame", json!({ "time": 1 })).0;
                let holes = f.pixels().iter().filter(|p| p[0] > 0.5 && p[2] > 0.5 && p[1] < 0.2).count();
                assert!(holes * 400 < f.pixels().len(), "{w}x{h} {layout} {turn}: {holes} of {} show the background, {told}", f.pixels().len());
                assert!(!told["notes"].to_string().contains("turned"), "{told}");
                room.call("undo", json!({ "steps": 2 }));
            }
        }
    }
}

#[test]
fn a_search_for_several_things_looks_for_each_and_says_what_it_can_know() {
    let room = Room::new();
    room.film(320, 180);
    shots(&room.file("a.mp4"), &[(0, 0)], 50);
    let media = room.import(&room.file("a.mp4"));
    room.call("media_update", json!({ "media": [media], "tags": ["battle"] }));
    let v = room.call("media_search", json!({ "query": "zebra, battle, trombone" }));
    assert_eq!(v["hits"][0]["media"], media, "{v}");
    let v = room.call("media_search", json!({ "query": "zebra, trombone" }));
    assert!(v["hits"] == json!([]) && v["next"].as_str().unwrap().contains("media_view"), "{v}");
}
