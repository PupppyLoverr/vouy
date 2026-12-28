//! Who holds the film, through a session: kept versions, what survives a restart, events for a window, and waiting for
//! the person's yes. Each test is named after the rule it holds.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use vv_core::control::{Asks, Part, Verdict, WorkState};
use vv_core::edit::{ClipPatch, Edge};
use vv_core::{Command, EditError, Id, MediaInfo, Placement, TrackKind};
use vv_engine::{Event, Folders, NewProject, Session, VERSIONS_KEPT};

const SCOUT: &str = "Scout";

struct Room(PathBuf);

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-control-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        Room(dir)
    }

    fn session(&self) -> Arc<Session> {
        let s = Session::new(Folders::inside(&self.0.join("home")));
        s.set_auto_analyse(false);
        s
    }

    fn versions(&self) -> PathBuf {
        Folders::inside(&self.0.join("home")).data.join("versions")
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Four clips of four seconds on the first video track. Returns their ids.
fn film(s: &Session) -> Vec<Id> {
    let info = MediaInfo { duration: 60.0, width: 1920, height: 1080, has_video: true, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
    let m = s.apply("user", Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    (0..4)
        .map(|i| {
            let c = Command::AddMediaClip { media: m, video_track: None, audio_track: None, start: i * 120, src_in: i as f64 * 4.0, src_out: Some(i as f64 * 4.0 + 4.0), placement: Placement::Overwrite };
            s.apply("user", c).unwrap().created[0]
        })
        .collect()
}

fn rename(id: Id, name: &str) -> Command {
    Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { name: Some(name.into()), ..Default::default() }) }
}

fn name(s: &Session, id: Id) -> String {
    s.project().find_clip(id).unwrap().2.name.clone()
}

#[test]
fn a_version_is_kept_before_every_job_outside_the_project_file_and_survives_a_restart() {
    let room = Room::new();
    let s = room.session();
    s.set_person_present(true);
    let clips = film(&s);
    assert!(s.versions().is_empty() && s.project().uid.is_empty());
    let handed = s.hand_over(SCOUT, Part::Film, None, Asks::Never, "Tighten it").unwrap();
    assert_eq!(handed.fault, None);
    let v = s.versions();
    assert_eq!((v.len(), v[0].name.as_str(), v[0].who.as_str(), v[0].job, Some(v[0].id)), (1, "Before Scout", SCOUT, Some(handed.job), handed.version));
    assert!(v[0].time > 1_600_000_000 && v[0].bytes > 1000);
    s.apply(SCOUT, Command::Trim { id: clips[0], edge: Edge::End, to: 100, ripple: false, linked: true }).unwrap();
    s.apply(SCOUT, rename(clips[2], "By Scout")).unwrap();
    s.remark(SCOUT, None, true, "A guess.").unwrap();
    let path = s.save(Some(&room.0.join("film.vvproj"))).unwrap();
    let uid = s.project().uid.clone();
    let on_disk: Vec<String> = std::fs::read_dir(room.versions().join(&uid)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(on_disk.contains(&"index.json".to_string()) && on_disk.contains(&"journal.json".to_string()) && on_disk.len() == 3, "{on_disk:?}");
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(file.contains(&uid) && !file.contains("Before Scout"), "the project file names the film and holds no version");
    drop(s);

    // Another run of the program.
    let s = room.session();
    s.set_person_present(true);
    s.open(&path).unwrap();
    assert_eq!(s.versions(), v);
    assert!(s.control_view().agents.is_empty(), "after a restart nobody holds anything");
    assert!(matches!(s.apply(SCOUT, rename(clips[1], "Still mine?")), Err(EditError::Outside(_))));
    let since = s.since(handed.job).unwrap();
    assert_eq!(since.changes.iter().map(|c| (c.what.as_str(), c.unsure)).collect::<Vec<_>>(), [("Trim", false), ("Change clips", true)]);
    assert_eq!((since.who.as_str(), since.working, since.version), (SCOUT, false, handed.version));
    // Before and after can be compared, and one change goes back from the kept version.
    let before = s.since_before(handed.job).unwrap();
    assert_eq!(before.find_clip(clips[0]).unwrap().2.duration, 120);
    assert_eq!(s.undo_change(since.changes[0].id).unwrap(), "Undo 'Trim' by Scout");
    assert_eq!(s.project().find_clip(clips[0]).unwrap().2.duration, 120);
    assert_eq!(name(&s, clips[2]), "By Scout");
    assert_eq!(s.since(handed.job).unwrap().changes[0].verdict, Verdict::Undone);
    assert_eq!(s.undo().as_deref(), Some("Undo 'Trim' by Scout"));
}

#[test]
fn kept_versions_are_limited_and_the_same_state_is_stored_once() {
    let room = Room::new();
    let s = room.session();
    let clips = film(&s);
    let first = s.keep_version("  Rough cut  ").unwrap();
    let again = s.keep_version("Rough cut, again").unwrap();
    assert_eq!(first.name, "Rough cut");
    let dir = room.versions().join(&s.project().uid);
    let films = || std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name() != "index.json").count();
    assert_eq!((s.versions().len(), films()), (2, 1), "two names for one state of the film share a file");
    for i in 0..VERSIONS_KEPT + 3 {
        s.apply("user", rename(clips[0], &format!("Take {i}"))).unwrap();
        s.keep_version(&format!("Take {i}")).unwrap();
    }
    let v = s.versions();
    assert_eq!((v.len(), films()), (VERSIONS_KEPT, VERSIONS_KEPT));
    assert!(!v.iter().any(|x| x.id == first.id || x.id == again.id), "the oldest made room");
    assert!(s.version(first.id).unwrap_err().contains("made room"));
    s.remove_version(v[0].id).unwrap();
    assert_eq!((s.versions().len(), films()), (VERSIONS_KEPT - 1, VERSIONS_KEPT - 1));
}

#[test]
fn a_part_or_the_whole_film_comes_back_from_a_kept_version_as_one_step() {
    let room = Room::new();
    let s = room.session();
    let clips = film(&s);
    let v = s.keep_version("Before the trims").unwrap();
    let track = s.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
    s.apply("user", Command::Trim { id: clips[0], edge: Edge::End, to: 60, ripple: false, linked: false }).unwrap();
    s.apply("user", Command::Trim { id: clips[3], edge: Edge::End, to: 400, ripple: false, linked: false }).unwrap();
    assert_eq!(s.differs_from_version(v.id).unwrap().ranges(s.project().active_sequence), [(0, 120), (360, 480)]);
    let steps = s.steps().0.len();
    s.restore_part(v.id, s.project().active_sequence, &[track], 0, 120).unwrap();
    let p = s.project();
    assert_eq!((p.find_clip(clips[0]).unwrap().2.duration, p.find_clip(clips[3]).unwrap().2.duration), (120, 40), "only the part came back");
    assert_eq!(s.steps().0.len(), steps + 1);
    assert_eq!(s.history().0.last().unwrap(), "Bring back 00:00:00:00 to 00:00:04:00 from the version 'Before the trims'");
    s.restore_version(v.id).unwrap();
    assert_eq!(s.project().find_clip(clips[3]).unwrap().2.duration, 120);
    assert_eq!(s.undo().as_deref(), Some("Bring back the version 'Before the trims'"));
    assert_eq!(s.project().find_clip(clips[3]).unwrap().2.duration, 40);
    assert!(s.restore_version(999).unwrap_err().to_string().contains("no version with id 999"));
}

#[test]
fn a_window_hears_when_who_holds_what_changes() {
    let room = Room::new();
    let s = room.session();
    s.set_person_present(true);
    let clips = film(&s);
    let heard = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let h = heard.clone();
    let _sub = s.subscribe(move |e| match e {
        Event::Control { .. } => h.lock().push("control".to_string()),
        Event::Project { who, label, .. } => h.lock().push(format!("{who}: {label}")),
        _ => {}
    });
    let take = || std::mem::take(&mut *heard.lock());
    // A refused first try changes no film, but it raises the question.
    assert!(matches!(s.apply(SCOUT, rename(clips[0], "Try")), Err(EditError::Waits(_))));
    assert_eq!(take(), ["control"]);
    let v = s.control_view();
    assert_eq!((v.requests.len(), v.requests[0].who.as_str(), v.agents.len()), (1, SCOUT, 0));
    s.grant(SCOUT, Some(Asks::Never)).unwrap();
    let heard_at_the_hand_over = take();
    assert_eq!(heard_at_the_hand_over[..2], ["user: ", "control"], "the film got its id, which is no step, and the part was handed over");
    s.apply(SCOUT, rename(clips[0], "Now")).unwrap();
    assert_eq!(take(), ["Scout: Change clips", "control"]);
    assert!(s.pause(SCOUT));
    assert_eq!(take(), ["control"]);
    assert_eq!(s.control_view().agents[0].state, WorkState::Paused);
    assert_eq!(s.take_back_all(), ["The whole film is yours again."]);
    assert_eq!(take(), ["control"]);
    assert_eq!(s.messages(SCOUT).last().unwrap(), "The person took the whole film back. What you finished stays in the film. You hold nothing now.");
}

#[test]
fn an_agent_waits_for_the_persons_yes_in_the_engine() {
    let room = Room::new();
    let s = room.session();
    s.set_person_present(true);
    let clips = film(&s);
    let (agent, id) = (s.clone(), clips[0]);
    let worker = std::thread::spawn(move || {
        let mut tries = 0;
        loop {
            tries += 1;
            match agent.apply(SCOUT, rename(id, "Done")) {
                Ok(_) => return tries,
                Err(EditError::Waits(_)) => assert!(agent.wait_for_person(SCOUT, Duration::from_secs(20)) || tries < 4, "the person never answered"),
                Err(e) => panic!("{e}"),
            }
            if agent.control_view().agents.iter().any(|a| a.name == SCOUT && a.steps.is_empty()) {
                agent.tell_stages(SCOUT, &["Rename".into()]).unwrap();
            }
        }
    });
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let began = std::time::Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(20), "waited too long for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    until("the question", &|| !s.control_view().requests.is_empty());
    assert_eq!(name(&s, id), "a.mp4");
    s.grant(SCOUT, Some(Asks::StartAndEnd)).unwrap();
    until("the plan", &|| s.control_view().agents.first().is_some_and(|a| a.question.is_some()));
    assert_eq!(name(&s, id), "a.mp4", "with a part in hand the first change still waits for the yes to the plan");
    assert!(s.approve(SCOUT));
    assert!(worker.join().unwrap() >= 3);
    assert_eq!(name(&s, id), "Done");
    assert!(!s.wait_for_person("Nobody", Duration::from_millis(1)), "someone who holds nothing and asked for nothing may not go on");
}

#[test]
fn a_trial_run_through_the_session_is_held_to_the_part_and_changes_nothing() {
    let room = Room::new();
    let s = room.session();
    s.set_person_present(true);
    let clips = film(&s);
    s.hand_over(SCOUT, Part::Range { start: 0, end: 240 }, None, Asks::Never, "").unwrap();
    let revision = s.revision();
    assert!(s.judge(SCOUT, &[rename(clips[1], "In")]).is_ok());
    let e = s.judge(SCOUT, &[rename(clips[1], "In"), rename(clips[2], "Out")]).unwrap_err();
    assert_eq!(e.to_string(), "You hold 00:00:00:00 to 00:00:08:00. This would change track 'V1' from 00:00:08:00 to 00:00:12:00, which is outside it, so nothing was changed.");
    assert_eq!((s.revision(), name(&s, clips[1])), (revision, "a.mp4".to_string()));
    assert_eq!(s.holds(SCOUT), "00:00:00:00 to 00:00:08:00");
}

#[test]
fn another_film_takes_every_part_back_and_keeps_who_is_known() {
    let room = Room::new();
    let s = room.session();
    s.set_person_present(true);
    film(&s);
    let scout = s.admit(SCOUT, Some("key-1"));
    s.hand_over(&scout.name, Part::Film, None, Asks::Never, "").unwrap();
    s.create(NewProject { name: "Next film".into(), ..Default::default() });
    let v = s.control_view();
    assert!(v.present && v.agents.is_empty() && v.requests.is_empty());
    assert_eq!(s.admit("someone", Some("key-1")).id, scout.id, "the key still names the same agent");
    assert!(s.versions().is_empty(), "the new film has no versions of the old one");
}

#[test]
fn an_agent_that_makes_a_sequence_leaves_the_persons_view_where_it_is() {
    let room = Room::new();
    let s = room.session();
    s.set_person_present(true);
    film(&s);
    let looked_at = s.project().active_sequence;
    s.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    let made = s.apply(SCOUT, Command::AddSequence { name: "Scout's cut".into(), settings: None }).unwrap().first();
    s.apply_all(SCOUT, "Open it", vec![Command::SetActiveSequence { id: made }]).unwrap();
    assert_eq!(s.project().active_sequence, looked_at);
    assert_eq!((s.working_sequence(SCOUT), s.working_sequence("user")), (made, looked_at));
}

#[test]
fn with_no_window_nothing_is_held_and_nothing_asks() {
    let room = Room::new();
    let s = room.session();
    let clips = film(&s);
    s.apply(SCOUT, rename(clips[0], "Free")).unwrap();
    s.apply(SCOUT, Command::RenameProject { name: "Free".into() }).unwrap();
    let v = s.control_view();
    assert!(!v.present && v.requests.is_empty() && v.agents.is_empty());
    assert!(s.versions().is_empty(), "no hand-over, so no version");
}

/// Measures the cost through a session on a long film. Set VV_LONG_FILM to a project file and run with `--ignored --nocapture`.
#[test]
#[ignore]
fn a_hand_over_and_the_checks_cost_little_on_a_long_film() {
    use std::time::Instant;
    let Ok(path) = std::env::var("VV_LONG_FILM") else { return };
    let room = Room::new();
    let s = room.session();
    s.open(std::path::Path::new(&path)).unwrap();
    let p = s.project();
    let track = p.active().tracks.iter().max_by_key(|t| t.clips.len()).unwrap().clone();
    let (seq, mid, last) = (p.active_sequence, track.clips[track.clips.len() / 2].clone(), track.clips[track.clips.len() - 2].clone());
    let time = |what: &str, n: usize, f: &mut dyn FnMut(usize)| {
        let mut t: Vec<f64> = (0..n)
            .map(|i| {
                let began = Instant::now();
                f(i);
                began.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        t.sort_by(|a, b| a.total_cmp(b));
        println!("{what:<62} median {:>8.3} ms   least {:>8.3}   most {:>8.3}", t[n / 2], t[0], t[n - 1]);
    };
    time("the person renames a clip, no window", 41, &mut |i| drop(s.apply("user", rename(mid.id, &format!("a{i}"))).unwrap()));
    time("an agent renames a clip, no window", 41, &mut |i| drop(s.apply(SCOUT, rename(last.id, &format!("a{i}"))).unwrap()));
    s.set_person_present(true);
    let mut job = 0;
    time("a hand-over of the film, with its version written", 5, &mut |_| job = s.hand_over(SCOUT, Part::Range { start: last.start - 3000, end: last.end() + 3000 }, None, Asks::Never, "").unwrap().job);
    let v = s.versions();
    println!("{} versions in {} file(s), {:.1} MB each", v.len(), v.iter().map(|x| x.bytes).collect::<std::collections::BTreeSet<_>>().len(), v[0].bytes as f64 / 1e6);
    time("the person renames a clip, an agent holds a range", 41, &mut |i| drop(s.apply("user", rename(mid.id, &format!("b{i}"))).unwrap()));
    time("the agent renames a clip in its range", 41, &mut |i| drop(s.apply(SCOUT, rename(last.id, &format!("b{i}"))).unwrap()));
    time("the agent is refused outside its range", 41, &mut |i| drop(s.apply(SCOUT, rename(mid.id, &format!("c{i}"))).unwrap_err()));
    time("a trial run of the agent", 41, &mut |i| drop(s.judge(SCOUT, &[rename(last.id, &format!("d{i}"))]).unwrap()));
    time("the view for a window", 41, &mut |_| drop(s.control_view()));
    time("the list of changes since the hand-over", 41, &mut |_| drop(s.since(job)));
    let change = s.since(job).unwrap().changes[0].id;
    time("one change goes back from the version", 1, &mut |_| drop(s.undo_change(change).unwrap()));
    time("a part of 20 seconds comes back from a version", 5, &mut |i| s.restore_part(v[0].id, seq, &[track.id], 1000 + 600 * i as i64, 1600 + 600 * i as i64).unwrap());
    time("the whole film comes back from a version", 3, &mut |_| s.restore_version(v[0].id).unwrap());
}

#[test]
fn the_versions_of_a_long_film_never_push_out_those_of_the_person() {
    use vv_core::papers::{CardPatch, Papers, SceneCardPatch, TreatmentPatch};
    const AI: &str = "assistant";
    let room = Room::new();
    let s = room.session();
    s.set_person_present(true);
    film(&s);
    let sequence = s.project().active_sequence;
    let mine: Vec<u64> = (0..5).map(|i| s.keep_version(&format!("Mine {i}")).unwrap().id).collect();
    s.hand_over(AI, Part::Film, None, Asks::StartAndEnd, "A film").unwrap();
    s.tell_film(AI).unwrap();
    s.stage_done(AI).unwrap();
    s.apply(AI, Command::treatment(TreatmentPatch { says: Some("Boats".into()), seconds: Some(16.0), ..Default::default() }, 0)).unwrap();
    assert!(s.stage_done(AI).unwrap() && !s.approve_question(AI, Some(9999)) && s.approve(AI));
    let scenes: Vec<Id> = (0..40).map(|i| s.apply("user", Command::AddScene { sequence, start: i * 5, duration: 5, name: format!("Scene {i}"), chapter: None }).unwrap().first()).collect();
    let cards: Vec<Id> = scenes
        .iter()
        .enumerate()
        .map(|(i, scene)| s.apply("user", Command::card(CardPatch::Scene(SceneCardPatch { name: Some(format!("Scene {i}")), seconds: Some(0.4), scene: Some(Some(*scene)), ..Default::default() }), 0)).unwrap().first())
        .collect();
    let first = s.keep_scene(AI, cards[0]).unwrap().id;
    for c in &cards {
        s.keep_scene(AI, *c).unwrap();
    }
    let all = s.versions();
    let slots = |of: &str| all.iter().filter(|v| v.slot.as_deref().is_some_and(|x| x.starts_with(of))).count();
    assert_eq!((slots("scene:"), slots("stage:")), (40, 2));
    assert!(mine.iter().all(|id| all.iter().any(|v| v.id == *id)));
    let papers = s.project().papers.as_deref().cloned().unwrap_or_else(Papers::default);
    assert!(papers.scenes[0].version.is_some_and(|v| v != first && s.version(v).is_ok()) && s.version(first).is_err(), "one version for a scene, and the card knows it");
    assert_eq!((papers.run.stage, papers.run.stages.len(), papers.run.stages[1].asked), (3, 2, true));
    assert!(papers.run.stages.iter().all(|e| e.version.is_some_and(|v| s.version(v).is_ok())));
}

#[test]
fn without_a_person_a_film_is_the_agents_until_one_comes() {
    let room = Room::new();
    let s = room.session();
    film(&s);
    s.tell_film(SCOUT).unwrap();
    assert!(s.job_of(SCOUT).is_some_and(|j| j.film && j.asks == Asks::Never) && !s.waits(SCOUT));
    s.set_person_present(true);
    assert!(s.job_of(SCOUT).is_none());
}
