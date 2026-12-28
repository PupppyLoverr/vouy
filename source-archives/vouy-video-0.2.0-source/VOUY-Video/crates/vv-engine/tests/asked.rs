//! Long work in somebody's name: stabilise, follow, line up cameras and relink. What an agent asked for is judged before the
//! work starts, carries its name at the end, and goes back with its undo, not with the person's.

mod common;

use common::{Film, Room, film, square};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use vv_core::control::{Asks, Part};
use vv_core::edit::ClipPatch;
use vv_core::{Command, EditError, Id};
use vv_engine::{Event, JobState, Session};

const SCOUT: &str = "Scout";

/// Two clips of a second each from a film in which a square walks to the right while the camera shakes.
fn two_clips(room: &Room) -> (Id, Id, Id) {
    let path = room.dir.join("walk.mp4");
    let f = Film { width: 320, height: 180, fps: 25, frames: 50, keys: 1.0, sound: false };
    film(&path, &f, 0.0, |n| square(320, 180, [60.0 + n as f64 * 3.0, 90.0], [(n % 3) as f64 * 2.0, 0.0]));
    room.create(320, 180, 25);
    let m = room.import(&path);
    (m, room.place(m, 0, 0.0, 1.0), room.place(m, 25, 1.0, 2.0))
}

/// Pictures of the same event from two places. The second camera began a second later.
fn cameras(room: &Room) -> [PathBuf; 2] {
    let f = Film { width: 64, height: 36, fps: 10, frames: 60, keys: 1.0, sound: true };
    [("a.mp4", 0.0), ("b.mp4", 1.0)].map(|(name, late)| {
        let path = room.dir.join(name);
        film(&path, &f, late, |_| square(64, 36, [30.0, 20.0], [0.0, 0.0]));
        path
    })
}

fn done(s: &Session, job: u64) -> serde_json::Value {
    let j = s.wait_job(job, &|_| true).unwrap();
    assert_eq!(j.state, JobState::Done, "{:?}", j.error);
    j.result
}

fn last(s: &Session) -> (String, String) {
    s.steps().0.last().map(|s| (s.who.clone(), s.label.clone())).unwrap()
}

fn effects(s: &Session, clip: Id) -> usize {
    s.project().find_clip(clip).unwrap().2.effects.len()
}

fn moves(s: &Session, clip: Id) -> bool {
    vv_core::ops::read_param(s.project().find_clip(clip).unwrap().2, "transform.position").is_some_and(|p| p.animated())
}

fn rename(id: Id) -> Command {
    Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { name: Some("By the person".into()), ..Default::default() }) }
}

#[test]
fn what_an_agent_asked_for_carries_its_name_and_goes_back_with_its_undo() {
    let room = Room::new();
    let (_, a, b) = two_clips(&room);
    let s = &room.session;
    s.set_person_present(true);
    s.hand_over(SCOUT, Part::Film, None, Asks::Never, "Calm the camera").unwrap();
    s.apply("user", rename(b)).unwrap();

    let job = s.stabilise_as(SCOUT, a).unwrap();
    assert_eq!(s.jobs().iter().find(|j| j.id == job).unwrap().who, SCOUT);
    done(s, job);
    assert_eq!((last(s).0.as_str(), effects(s, a)), (SCOUT, 1));

    // The person's undo passes it by, and the agent's own undo takes it back.
    assert_eq!(s.undo().as_deref(), Some("Change clips"));
    assert_eq!(effects(s, a), 1);
    assert!(s.undo_as(SCOUT).unwrap().is_some());
    assert_eq!(effects(s, a), 0);

    // Measured once more, now that the effect is there already: no second one, and nobody else's name on it.
    let who = Arc::new(Mutex::new(vec![]));
    let w = who.clone();
    let _sub = s.subscribe(move |e| if let Event::Project { who, .. } = e { w.lock().unwrap().push(who.clone()) });
    done(s, s.stabilise_as(SCOUT, a).unwrap());
    done(s, s.stabilise_as(SCOUT, a).unwrap());
    assert_eq!((effects(s, a), who.lock().unwrap().clone()), (1, vec![SCOUT.to_string(); 2]));
}

#[test]
fn a_part_of_somebody_else_is_refused_before_the_job_starts() {
    let room = Room::new();
    let (m, a, b) = two_clips(&room);
    let s = &room.session;
    let files = cameras(&room);
    let both: Vec<Id> = files.iter().map(|f| room.import(f)).collect();
    s.set_person_present(true);
    let raised = Arc::new(AtomicBool::new(false));
    let r = raised.clone();
    let _sub = s.subscribe(move |e| r.store(r.load(Ordering::Relaxed) || matches!(e, Event::Control { .. }), Ordering::Relaxed));
    let nothing = |what: &str| assert!(s.jobs().is_empty(), "{what} started: {:?}", s.jobs());

    // An agent that holds nothing: refused, and the person is asked.
    assert!(matches!(s.stabilise_as(SCOUT, a), Err(EditError::Waits(_))));
    nothing("stabilise");
    assert!(raised.load(Ordering::Relaxed));
    assert_eq!(s.control_view().requests.len(), 1);

    // An agent that holds the first second only.
    s.hand_over(SCOUT, Part::Range { start: 0, end: 25 }, None, Asks::Never, "The first second").unwrap();
    assert!(matches!(s.stabilise_as(SCOUT, b), Err(EditError::Outside(_))));
    assert!(matches!(s.track_as(SCOUT, a, 5, [0.2, 0.5], [0.1, 0.1], b.to_string()), Err(EditError::Outside(_))));
    assert!(s.relink_as(SCOUT, Some(m), &files[0]).is_err());
    assert!(s.project().media(m).unwrap().path.ends_with("walk.mp4"));
    nothing("work on another part");
    done(s, s.stabilise_as(SCOUT, a).unwrap());

    // An agent that is paused, and one whose part was taken back while the work went on.
    s.pause(SCOUT);
    assert!(matches!(s.sync_multicam_as(SCOUT, "Party", both.clone()), Err(EditError::Paused(_))));
    s.resume(SCOUT);
    assert_eq!(s.jobs().len(), 1);
    let job = s.sync_multicam_as(SCOUT, "Party", both).unwrap();
    s.take_back(SCOUT);
    let j = s.wait_job(job, &|_| true).unwrap();
    assert_eq!(j.state, JobState::Failed);
    assert!(s.project().multicams.is_empty());
}

#[test]
fn following_and_lining_up_carry_the_name_too() {
    let room = Room::new();
    let (m, a, _) = two_clips(&room);
    let s = &room.session;
    let both: Vec<Id> = cameras(&room).iter().map(|f| room.import(f)).collect();
    // A second picture above the first one that follows the square.
    let track = s.apply("user", Command::AddTrack { sequence: s.project().active_sequence, kind: vv_core::TrackKind::Video, name: None, index: None, role: None }).unwrap().first();
    let over = Command::AddMediaClip { media: m, video_track: Some(track), audio_track: None, start: 0, src_in: 1.0, src_out: Some(2.0), placement: vv_core::Placement::Overwrite };
    let over = s.apply("user", over).unwrap().first();
    s.set_person_present(true);
    s.hand_over(SCOUT, Part::Film, None, Asks::Never, "Everything").unwrap();

    let r = done(s, s.track_as(SCOUT, a, 0, [60.0 / 320.0, 0.5], [0.14, 0.24], over.to_string()).unwrap());
    assert!(r["keys"].as_u64().unwrap() >= 2, "{r}");
    assert_eq!(last(s), (SCOUT.into(), "Follow".into()));
    assert!(moves(s, over));

    let r = done(s, s.sync_multicam_as(SCOUT, "Party", both.clone()).unwrap());
    let cam = s.project().multicams[0].clone();
    assert_eq!((last(s).0.as_str(), cam.name.as_str()), (SCOUT, "Party"));
    assert!((cam.angles[0].offset - cam.angles[1].offset).abs() > 0.9, "{r}");

    // The person's undo takes back the person's own step and leaves the agent's. The agent's own undo takes its steps back.
    s.apply("user", rename(a)).unwrap();
    s.undo().unwrap();
    assert!(moves(s, over) && s.project().multicams.len() == 1);
    s.undo_as(SCOUT).unwrap().unwrap();
    assert!(s.project().multicams.is_empty() && moves(s, over));
    s.undo_as(SCOUT).unwrap().unwrap();
    assert!(!moves(s, over));

    // The forms without a name mean the person.
    done(s, s.stabilise(a));
    assert_eq!((last(s).0.as_str(), effects(s, a)), ("user", 1));
    done(s, s.sync_multicam("", both));
    assert_eq!(last(s).0, "user");
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!((effects(s, a), s.project().multicams.len()), (0, 0));
}

/// The square of the second camera is three quarters of a second further than the clip's own time says.
#[test]
fn a_camera_of_a_multicam_is_followed_at_its_own_time() {
    let room = Room::new();
    let (m, a, _) = two_clips(&room);
    let s = &room.session;
    let angles = [("near", 0.0), ("late", 0.76)].map(|(name, offset)| vv_core::Angle { name: name.into(), media: m, offset, sure: None }).to_vec();
    let cam = s.apply("user", Command::AddMulticam { name: "Party".into(), angles, audio_angle: None }).unwrap().first();
    let track = s.project().find_clip(a).unwrap().1.id;
    let clip = vv_core::edit::NewClip { duration: Some(20), ..vv_core::edit::NewClip::new(vv_core::Content::Multicam { multicam: cam, angle: 1 }, 100) };
    let clip = s.apply("user", Command::AddClip { track, clip: Box::new(clip), placement: vv_core::Placement::Overwrite }).unwrap().first();
    let mask = s.apply("user", Command::AddMask { clip, shape: vv_core::MaskShape::Ellipse, params: Default::default(), patch: Default::default() }).unwrap().first();
    // It starts at 60 and goes 3 pixels to the right in every picture, so picture 19 has it at 117.
    let r = done(s, s.track(clip, 100, [117.0 / 320.0, 0.5], [0.12, 0.2], format!("mask.{mask}")));
    assert!(r["lost_at"].is_null(), "{r}");
    let end = vv_core::ops::read_param(s.project().find_clip(clip).unwrap().2, &format!("mask.{mask}.center")).unwrap().at(19.0, 25.0).point();
    assert!((end[0] - (117.0 + 57.0) / 320.0).abs() < 0.02, "{end:?}");
    // The film keeps how sure it was in every frame, and that comes back with the keyframes in one step.
    let sure = |s: &vv_engine::Session| s.project().find_clip(clip).unwrap().2.masks[0].sure.clone();
    let list = sure(s);
    assert_eq!(list.iter().map(|x| x.0).collect::<Vec<_>>(), (0..20).collect::<Vec<i64>>());
    assert!(list[0].1 == 1.0 && list.iter().all(|x| (0.25..=1.0).contains(&x.1)), "{list:?}");
    s.undo().unwrap();
    assert!(sure(s).is_empty());
}
