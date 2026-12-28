//! Several cameras of one event: found by their sound, and a silent one that is marked and stops nobody.

mod common;

use common::{Film, Room, film_heard, square};
use std::process::Command as Program;
use vv_core::Id;
use vv_engine::JobState;
use vv_engine::cameras::{Stand, StepBy};

fn stands(room: &Room, media: Vec<Id>) -> Vec<Stand> {
    let job = room.session.wait_job(room.session.line_up(media), &|_| true).unwrap();
    assert_eq!(job.state, JobState::Done, "{:?}", job.error);
    serde_json::from_value(job.result["cameras"].clone()).unwrap()
}

/// A camera that began `late` seconds after the event, with a clock that gains `drift` samples in a million.
fn camera(room: &Room, name: &str, late: f64, drift: i64, sound: bool) -> Id {
    let f = Film { width: 64, height: 36, fps: 10, frames: 400, keys: 4.0, sound };
    let path = room.dir.join(name);
    film_heard(&path, &f, |i| (late * 48000.0) as i64 + i + i * drift / 1_000_000, |_| square(64, 36, [30.0, 20.0], [0.0, 0.0]));
    room.import(&path)
}

#[test]
fn three_cameras_line_up_and_the_silent_one_is_marked() {
    let room = Room::new();
    room.create(64, 36, 25);
    let silent = camera(&room, "silent.mp4", 0.0, 0, false);
    let wide = camera(&room, "wide.mp4", 2.0, 0, true);
    let close = camera(&room, "close.mp4", 4.6, 0, true);
    let drifts = camera(&room, "drifts.mp4", 0.5, 50, true);
    let found = stands(&room, vec![silent, wide, close, drifts, close]);
    assert_eq!(found.iter().map(|c| c.by).collect::<Vec<_>>(), [StepBy::Start, StepBy::First, StepBy::Sound, StepBy::Sound]);
    let frame = 1.0 / 25.0;
    assert!((found[2].start - 2.6).abs() < frame && (found[3].start + 1.5).abs() < frame, "{found:?}");
    assert!(found[2].sure > 0.5 && found[3].sure > 0.3 && found[0].sure == 0.0, "{found:?}");
    assert!(found[0].silent && found[0].doubt().unwrap().contains("has no sound") && found[2].doubt().is_none());
    assert!(room.session.project().multicams.is_empty(), "nothing is changed");

    // The camera clip of an agent has all four, and keeps the sound of the wide one.
    let s = &room.session;
    let job = s.wait_job(s.sync_multicam("Party", vec![silent, wide, close, drifts]), &|_| true).unwrap();
    assert_eq!((job.state, job.result["notes"].as_array().map(|n| n.len())), (JobState::Done, Some(1)), "{:?}", job.error);
    let cam = s.project().multicams[0].clone();
    assert_eq!((cam.angles.len(), cam.audio_angle), (4, Some(1)));
    assert!(cam.angles[2].offset.abs() < 1e-9 && (cam.angles[1].offset - 2.6).abs() < frame, "the clip begins where the last camera does");
}

#[test]
fn the_film_keeps_how_sure_each_match_was() {
    let room = Room::new();
    room.create(64, 36, 25);
    let media = vec![camera(&room, "silent.mp4", 0.0, 0, false), camera(&room, "wide.mp4", 2.0, 0, true), camera(&room, "close.mp4", 4.6, 0, true)];
    let found = stands(&room, media.clone());
    let s = &room.session;
    let job = s.wait_job(s.sync_multicam("Party", media), &|_| true).unwrap();
    assert_eq!(job.state, JobState::Done, "{:?}", job.error);
    let kept: Vec<Option<f32>> = s.project().multicams[0].angles.iter().map(|a| a.sure).collect();
    assert_eq!(kept, [None, None, Some(found[2].sure as f32)], "only the third was put in step by its sound");
}

#[test]
fn a_silent_camera_stands_at_the_time_of_its_recording() {
    let room = Room::new();
    room.create(64, 36, 25);
    let card = |name: &str, code: &str, sound: bool| {
        let path = room.dir.join(name);
        let mut p = Program::new("ffmpeg");
        p.args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=64x36:d=6:r=25"]);
        if sound {
            p.args(["-f", "lavfi", "-i", "anoisesrc=d=6:r=48000", "-c:a", "pcm_s16le"]);
        }
        let done = p.args(["-c:v", "mjpeg", "-timecode", code]).arg(&path).status().expect("this test needs the ffmpeg program");
        assert!(done.success());
        room.import(&path)
    };
    let a = card("a.mov", "10:00:00:00", true);
    let b = card("b.mov", "10:00:02:05", false);
    let c = card("c.mov", "16:00:00:00", false);
    let found = stands(&room, vec![a, b, c]);
    assert_eq!((found[1].by, found[2].by), (StepBy::Clock, StepBy::Start), "{found:?}");
    assert!((found[1].start - 2.2).abs() < 0.001, "{found:?}");

    // Alone they have nothing to compare with.
    let job = room.session.wait_job(room.session.line_up(vec![a, a]), &|_| true).unwrap();
    assert_eq!(job.state, JobState::Failed);
}
