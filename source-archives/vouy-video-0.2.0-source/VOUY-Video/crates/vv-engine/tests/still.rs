//! A picture that stands stays when an edit cannot be seen in it, and is drawn anew when it can. And the files that are gone.

mod common;

use common::{Film, Room, film, square, until};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use vv_core::edit::{ClipPatch, Edge, NewClip, Target};
use vv_core::model::{Align, Speed};
use vv_core::{Command, Content, Id, ParamMap, Placement, TrackKind, Value};
use vv_engine::{Event, same_at};

fn solid(color: &str, start: i64, duration: i64) -> NewClip {
    let params: ParamMap = [("color".to_string(), Value::Text(color.into()).into())].into_iter().collect();
    NewClip { duration: Some(duration), params, ..NewClip::new(Content::Generator { kind: "solid".into() }, start) }
}

fn add(room: &Room, track: Id, c: NewClip) -> Id {
    room.session.apply("user", Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().first()
}

fn track(room: &Room, kind: TrackKind) -> Id {
    room.session.apply("user", Command::AddTrack { sequence: room.session.project().active_sequence, kind, name: None, index: None, role: None }).unwrap().first()
}

/// Ten clips of twenty frames that differ, and a second track above with one clip in every other place.
fn cuts(room: &Room) -> (Vec<Id>, Vec<Id>, Id, Id) {
    room.create(160, 90, 25);
    let v = room.session.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
    let low = (0..10).map(|i| add(room, v, solid(&format!("#{:02x}{:02x}40", 20 * i + 20, 250 - 20 * i), i * 20, 20))).collect();
    let up = track(room, TrackKind::Video);
    let high: Vec<Id> = (0..5).map(|i| add(room, up, solid("#ff2000", i * 40 + 10, 8))).collect();
    let small = Value::Num(30.0);
    for c in &high {
        room.session.apply("user", Command::SetParam { clip: *c, path: "transform.scale".into(), value: small.clone() }).unwrap();
    }
    (low, high, v, up)
}

fn chance(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

/// Many edits by chance. Wherever the comparison says "the same", the two pictures are the same to the last bit.
#[test]
fn what_is_called_the_same_is_drawn_the_same() {
    let room = Room::new();
    let (.., v, up) = cuts(&room);
    let s = &room.session;
    let mut seed = 0x51_7e_ed_u64;
    let (mut same, mut other, mut drawn) = (0, 0, 0);
    for step in 0..260 {
        let before = s.project();
        let clips: Vec<(Id, i64, i64)> = before.active().tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips).map(|c| (c.id, c.start, c.end())).collect();
        let (id, start, end) = clips[chance(&mut seed) as usize % clips.len()];
        let at = chance(&mut seed) as i64 % 230;
        let pick = chance(&mut seed) % 15;
        let on = if chance(&mut seed).is_multiple_of(2) { v } else { up };
        let c = match pick {
            0 => Command::SetParam { clip: id, path: "transform.opacity".into(), value: Value::Num((at % 100) as f64) },
            1 => Command::Trim { id, edge: Edge::End, to: (start + 1).max(end - at % 9), ripple: at % 2 == 0, linked: true },
            2 => Command::MoveClips { ids: vec![id], delta: at % 31 - 15, track_delta: 0, placement: Placement::Overwrite, linked: true },
            3 => Command::Split { sequence: before.active_sequence, frame: at, ids: vec![] },
            4 => Command::AddClip { track: on, clip: Box::new(solid(["#00ff00", "#0000ff", "#ffffff"][at as usize % 3], at, 6 + at % 20)), placement: Placement::Overwrite },
            5 => Command::AddEffect { target: Target::Clip { id }, kind: "gaussian_blur".into(), params: Default::default(), index: None },
            6 => Command::AddTransition { track: on, kind: "dissolve".into(), left: Some(id), right: None, duration: 6, align: Align::default(), ease: None, params: Default::default() },
            7 => Command::SetSpeed { id, speed: Speed { rate: 2.0, ..Default::default() }, ripple: false, keep_length: true, linked: true },
            8 => Command::AddClip { track: up, clip: Box::new(NewClip { duration: Some(12), ..NewClip::new(Content::Adjustment, at) }), placement: Placement::Overwrite },
            9 => Command::SetKey { clip: id, path: "transform.position".into(), frame: 3, value: Value::Vec(vec![at as f64 - 100.0, 0.0]), ease: None },
            10 => Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { enabled: Some(at % 2 == 0), ..Default::default() }) },
            11 if step % 4 == 0 => Command::RemoveClips { ids: vec![id], ripple: false, linked: true },
            12 => {
                let parent = clips[at as usize % clips.len()].0;
                Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { parent: Some(if parent == id { 0 } else { parent }), ..Default::default() }) }
            }
            13 if step % 7 == 0 => Command::Nest { ids: vec![id], name: "Inside".into(), title: false },
            _ => Command::AddMarker { sequence: before.active_sequence, frame: at, name: "m".into(), note: String::new(), color: 0, duration: 0 },
        };
        if s.apply("user", c.clone()).is_err() {
            continue;
        }
        let after = s.project();
        for _ in 0..8 {
            let f = chance(&mut seed) as i64 % 230;
            if !same_at(&before, &after, f) {
                other += 1;
                continue;
            }
            same += 1;
            let draw = |p| s.render_project(p, before.active_sequence, f, vv_render::Options::default());
            let (a, b) = (draw(&before), draw(&after));
            assert!(a.pixels() == b.pixels(), "step {step}, frame {f}: {c:?} is seen and was not noticed");
            drawn += 1;
        }
    }
    println!("{same} the same, {other} not, {drawn} pairs of pictures compared");
    assert!(same > 300 && other > 100, "{same} the same, {other} not");
}

#[test]
fn an_edit_far_away_does_not_draw_the_standing_picture_again() {
    let room = Room::new();
    let (low, high, v, _) = cuts(&room);
    let s = &room.session;
    let count = Arc::new(AtomicUsize::new(0));
    let n = count.clone();
    let _sub = s.subscribe(move |e| {
        if let Event::Picture { .. } = e {
            n.fetch_add(1, Ordering::SeqCst);
        }
    });
    let rest = || {
        // Nothing more comes for a while.
        until("the picture", 20, || {
            let now = count.load(Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(800));
            count.load(Ordering::SeqCst) == now
        });
        count.swap(0, Ordering::SeqCst)
    };
    s.player().seek(15);
    until("the first picture", 20, || s.player().picture().is_some_and(|p| p.0 == 15));
    rest();
    let first = s.player().picture().unwrap().1;
    // Trims, colours and effects a second further on.
    for i in 0..12 {
        s.apply("user", Command::SetParam { clip: low[4 + i % 4], path: "transform.opacity".into(), value: Value::Num(40.0 + i as f64) }).unwrap();
        s.apply("user", Command::Trim { id: low[8], edge: Edge::End, to: 179 - i as i64 % 3, ripple: false, linked: true }).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(rest(), 0, "the picture was drawn again although nothing in it changed");
    assert!(Arc::ptr_eq(&first, &s.player().picture().unwrap().1));
    // What can be seen is drawn, also right after edits that could not.
    for (what, c) in [
        ("the clip under the playhead", Command::SetParam { clip: low[0], path: "transform.opacity".into(), value: Value::Num(50.0) }),
        ("the one above it", Command::SetParam { clip: high[0], path: "transform.opacity".into(), value: Value::Num(50.0) }),
        ("a clip laid over it", Command::AddClip { track: v, clip: Box::new(solid("#0000ff", 12, 6)), placement: Placement::Overwrite }),
        ("an undo", Command::SetNotes { notes: String::new() }),
    ] {
        if what == "an undo" {
            s.undo().unwrap();
        } else {
            s.apply("user", c).unwrap();
        }
        let want = s.render_frame(s.project().active_sequence, 15, vv_render::Options { sdr_preview: true, ..Default::default() });
        assert!(rest() > 0, "{what} did not draw a picture");
        let (f, got) = s.player().picture().unwrap();
        let mid = |p: &vv_engine::frame::Frame| {
            let (w, h) = (p.width(), p.height());
            p.pixels()[h / 2 * w + w / 2].map(|x| (x * 100.0).round() as i64)
        };
        assert_eq!((f, mid(&got)), (15, mid(&want)), "{what}");
    }
}

#[test]
fn files_that_are_gone_are_told_and_drawn_again_when_they_are_back() {
    let room = Room::new();
    room.create(64, 36, 25);
    let f = Film { width: 64, height: 36, fps: 25, frames: 50, keys: 1.0, sound: false };
    let (path, away) = (room.dir.join("a.mp4"), room.dir.join("away.mp4"));
    film(&path, &f, 0.0, |_| square(64, 36, [30.0, 20.0], [0.0, 0.0]));
    let m = room.import(&path);
    room.place(m, 0, 0.0, 2.0);
    let s = &room.session;
    let told = Arc::new(parking_lot::Mutex::new(vec![]));
    let t = told.clone();
    let _sub = s.subscribe(move |e| {
        if let Event::Missing { media } = e {
            t.lock().push(media.clone());
        }
    });
    std::thread::sleep(Duration::from_millis(700));
    assert!(s.missing().is_empty() && told.lock().is_empty());
    std::fs::rename(&path, &away).unwrap();
    until("the missing file", 12, || s.missing() == [m]);
    until("the news", 2, || *told.lock() == [vec![m]]);
    std::fs::rename(&away, &path).unwrap();
    until("the file that is back", 12, || s.missing().is_empty());
    until("the news", 2, || *told.lock() == [vec![m], vec![]]);
    // Another film knows nothing of it.
    room.create(64, 36, 25);
    assert!(s.missing().is_empty());
}
