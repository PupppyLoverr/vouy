//! A hand-over that the program ended in the middle of goes on after the next start, with the very agent that had it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vv_core::control::{Asks, Part, WorkState};
use vv_core::edit::{ClipPatch, NewClip};
use vv_core::papers::Run;
use vv_core::{Command, Content, EditError, Id, Placement, TrackKind};
use vv_engine::{Folders, NewProject, Session};

struct Room(PathBuf);

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-again-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        Room(dir)
    }

    /// Another start of the program.
    fn start(&self) -> Arc<Session> {
        let s = Session::new(Folders::inside(&self.0.join("home")));
        s.set_auto_analyse(false);
        s
    }

    fn film(&self) -> PathBuf {
        self.0.join("film.vvproj")
    }

    /// The program ends without a word, and starts again with the film.
    fn again(&self, s: Arc<Session>) -> Arc<Session> {
        end(s);
        let s = self.start();
        s.open(&self.film()).unwrap();
        s.set_person_present(true);
        s
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// In one process the threads of the old session need a moment to see that it is over.
fn end(s: Arc<Session>) {
    drop(s);
    std::thread::sleep(std::time::Duration::from_millis(600));
}

fn clips(s: &Session) -> Vec<Id> {
    s.create(NewProject::default());
    let track = s.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
    let one = |i: i64| Box::new(NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "solid".into() }, i * 50) });
    (0..4).map(|i| s.apply("user", Command::AddClip { track, clip: one(i), placement: Placement::Overwrite }).unwrap().first()).collect()
}

fn name(id: Id, name: &str) -> Command {
    Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { name: Some(name.into()), ..Default::default() }) }
}

fn may(s: &Session, who: &str, id: Id) -> bool {
    // Another name each time: an edit that changes nothing is let through.
    static N: AtomicU32 = AtomicU32::new(0);
    match s.apply(who, name(id, &format!("{who} {}", N.fetch_add(1, Ordering::Relaxed)))) {
        Ok(_) => true,
        Err(EditError::Outside(_) | EditError::Waits(_)) => false,
        Err(e) => panic!("{e:?}"),
    }
}

#[test]
fn an_agent_holds_its_part_again_and_another_one_of_that_name_does_not() {
    let room = Room::new();
    let s = room.start();
    s.set_person_present(true);
    let ids = clips(&s);
    let a = s.admit_session("Claude Code", "session:one").name;
    let b = s.admit("Cutter", Some("agent:7")).name;
    let at = |start, end| Part::Range { start, end };
    s.hand_over(&a, at(0, 100), None, Asks::Never, "Tighten it").unwrap();
    s.hand_over(&b, at(100, 200), None, Asks::Never, "").unwrap();
    assert!(may(&s, &a, ids[0]) && may(&s, &b, ids[2]));
    s.save(Some(&room.film())).unwrap();

    let s = room.again(s);
    let held: Vec<(String, WorkState)> = s.control_view().agents.iter().map(|j| (j.name.clone(), j.state)).collect();
    assert_eq!(held.len(), 2, "{held:?}");
    assert!(s.control_view().known.iter().all(|k| !k.connected || !["Claude Code", "Cutter"].contains(&k.name.as_str())), "they are away until they come");
    // Others with the names come first. They are somebody else.
    let other = s.admit_session("Claude Code", "session:two").name;
    assert_eq!(other, "Claude Code 2");
    assert!(!may(&s, &other, ids[0]));
    let bare = s.admit("Cutter", None).name;
    assert!(bare != "Cutter" && !may(&s, &bare, ids[2]), "{bare}");
    // The secret stands nowhere on the disk.
    let kept = std::fs::read_dir(Folders::inside(&room.0.join("home")).data.join("versions").join(&s.project().uid)).unwrap().flatten();
    assert!(kept.map(|f| std::fs::read(f.path()).unwrap()).all(|d| !d.windows(11).any(|w| w == b"session:one")));
    // The same ones go on, with the same list of what they did.
    let (one, two) = (s.admit_session("Claude Code", "session:one"), s.admit("Cutter", Some("agent:7")));
    assert_eq!((one.name.as_str(), one.proven, two.name.as_str(), two.proven), ("Claude Code", false, "Cutter", true));
    assert!(may(&s, &a, ids[1]) && may(&s, &b, ids[3]));
    assert!(!may(&s, &a, ids[2]), "only its own part");
    let job = s.control_view().agents.iter().find(|j| j.name == a).unwrap().job;
    assert_eq!(s.since(job).unwrap().changes.len(), 2);
    // What the person takes back stays taken back.
    s.take_back(&a).unwrap();
    s.save(None).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    let held = Folders::inside(&room.0.join("home")).data.join("versions").join(&s.project().uid).join("held.json");
    let held = std::fs::read_to_string(held).unwrap();
    assert!(!held.contains("Claude Code") && held.contains("Cutter"), "{held}");
    let s = room.again(s);
    s.admit_session("Claude Code", "session:one");
    assert!(!may(&s, &a, ids[1]));
    assert_eq!(s.control_view().agents.iter().map(|j| j.name.as_str()).collect::<Vec<_>>(), ["Cutter"]);
}

#[test]
fn what_waited_asks_again_and_what_was_paused_stays_paused() {
    let room = Room::new();
    let s = room.start();
    s.set_person_present(true);
    let ids = clips(&s);
    let part = |start, end| Part::Range { start, end };
    s.admit_session("Asker", "session:a");
    s.admit_session("Sleeper", "session:s");
    s.hand_over("Asker", part(0, 100), None, Asks::StartAndEnd, "Title").unwrap();
    s.hand_over("Sleeper", part(100, 200), None, Asks::Never, "").unwrap();
    s.pause("Sleeper");
    s.save(Some(&room.film())).unwrap();
    let s = room.again(s);
    let state = |who: &str| s.control_view().agents.iter().find(|j| j.name == who).map(|j| j.state);
    assert_eq!((state("Sleeper"), state("Asker")), (Some(WorkState::Paused), Some(WorkState::Asking)));
    s.admit_session("Asker", "session:a");
    s.admit_session("Sleeper", "session:s");
    assert!(s.apply("Asker", name(ids[0], "x")).is_err(), "nobody said yes yet");
    assert!(s.apply("Sleeper", name(ids[2], "x")).is_err());
    s.resume("Sleeper");
    assert!(may(&s, "Sleeper", ids[2]));
}

#[test]
fn nothing_comes_back_where_the_person_went_on_or_is_not_there() {
    let room = Room::new();
    let s = room.start();
    s.set_person_present(true);
    let ids = clips(&s);
    s.admit_session("Scout", "session:a");
    s.hand_over("Scout", Part::Film, None, Asks::Never, "").unwrap();
    s.save(Some(&room.film())).unwrap();
    end(s);
    // Without a window there is nobody who could take it back.
    let s = room.start();
    s.open(&room.film()).unwrap();
    assert!(s.control_view().agents.is_empty());
    s.set_person_present(true);
    assert_eq!(s.control_view().agents.len(), 1, "it holds the part as soon as the window is there");
    // Another film in the same session has no part for it, and the first one gives it no second time.
    s.create(NewProject::default());
    assert!(s.control_view().agents.is_empty());
    s.open(&room.film()).unwrap();
    assert!(s.control_view().agents.is_empty(), "the person went to another film, which ends a hand-over");
    s.admit_session("Scout", "session:a");
    assert!(!may(&s, "Scout", ids[0]));
}

#[test]
fn what_goes_inside_a_change_is_what_the_undo_takes_along() {
    let room = Room::new();
    let s = room.start();
    s.set_person_present(true);
    let ids = clips(&s);
    s.admit("Scout", Some("agent:1"));
    let job = s.hand_over("Scout", Part::Film, None, Asks::Never, "").unwrap().job;
    s.apply("Scout", name(ids[0], "one")).unwrap();
    s.apply("Scout", name(ids[1], "two")).unwrap();
    s.apply("Scout", name(ids[0], "three")).unwrap();
    let changes: Vec<u64> = s.since(job).unwrap().changes.iter().map(|c| c.id).collect();
    for id in &changes {
        let (with, _) = s.goes_with(*id);
        let inside = s.goes_inside(*id);
        assert!(inside.iter().all(|x| !with.contains(x) && x != id));
        let n = with.len() + inside.len() + 1;
        assert_eq!(s.undo_together(*id, false).unwrap(), n, "change {id} with {with:?} and {inside:?}");
        s.undo().unwrap();
    }
}

#[test]
fn the_run_the_consents_and_a_scene_of_a_version_are_set_through_the_session() {
    let room = Room::new();
    let s = room.start();
    s.set_person_present(true);
    clips(&s);
        s.set_run("Assistant", Run { stage: 2, who: "Assistant".into(), began: 5, ..Default::default() });
    assert_eq!(s.project().papers.as_ref().map(|p| p.run.stage), Some(2));
    let c = vv_core::consent::Consent { id: 3, person: "Ada".into(), given: "2026-12-24".into(), purpose: "Narration".into(), ..Default::default() };
    s.set_consents(vec![c.clone()]);
    assert_eq!(s.project().consents.iter().map(|x| (x.id, x.person.as_str())).collect::<Vec<_>>(), [(3, "Ada")]);
    assert!(s.undo().unwrap().contains("lip"), "neither is a step of the person");
    s.redo();
    assert_eq!(s.project().consents.len(), 1);
    s.save(Some(&room.film())).unwrap();
    s.open(&room.film()).unwrap();
    assert_eq!((s.project().papers.as_ref().map(|p| p.run.stage), s.project().consents.len()), (Some(2), 1));
    let v = s.keep_version("Now").unwrap().id;
    let sequence = s.project().active_sequence;
    assert!(s.restore_scene(v, sequence, 999_999, false).is_err(), "a scene that is not there");
}
