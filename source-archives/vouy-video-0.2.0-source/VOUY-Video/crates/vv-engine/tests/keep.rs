//! Nothing that a person made or shot gets lost: copies after a crash, files changed by others, lost media and collected folders.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use vv_core::persist::{self, Autosave};
use vv_core::{Command, Id};
use vv_engine::{Folders, JobState, NewProject, Session, write_wav};

struct Room(PathBuf);

impl Room {
    fn new() -> Room {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-keep-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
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

    /// A tone of its own for every pitch.
    fn tone(&self, name: &str, seconds: usize, pitch: f32) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let samples: Vec<f32> = (0..seconds * 16000).map(|i| (i as f32 / 16000.0 * pitch * std::f32::consts::TAU).sin() * 0.5).collect();
        write_wav(&path, &samples, 1, 16000).unwrap();
        path
    }

    fn autosave(&self) -> PathBuf {
        Folders::inside(&self.0.join("home")).data.join("autosave")
    }

    /// Projects in the folder of automatic copies.
    fn copies(&self) -> Vec<vv_core::Project> {
        let Ok(d) = std::fs::read_dir(self.autosave()) else { return vec![] };
        d.flatten().filter_map(|e| Autosave::recover(&e.path()).ok()).map(|(p, _)| p).collect()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(20), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn notes(s: &Session, text: &str) {
    s.apply("test", Command::SetNotes { notes: text.into() }).unwrap();
}

fn import(s: &Session, path: &Path) -> Id {
    let got = s.import("test", &[path.to_path_buf()], None);
    assert!(got.failed.is_empty(), "{:?}", got.failed);
    got.added[0]
}

#[test]
fn every_project_gets_automatic_copies() {
    let room = Room::new();
    let s = room.session();
    for name in ["First", "Second"] {
        s.create(NewProject { name: name.into(), ..Default::default() });
        notes(&s, "one edit");
        until(name, || room.copies().iter().any(|p| p.name == name && p.notes == "one edit"));
    }
    assert!(room.copies().iter().all(|p| p.name == "Second"), "copies of the closed project are gone");
}

#[test]
fn recovered_work_survives_a_second_crash() {
    let room = Room::new();
    let mut p = vv_core::Project::new("Lost");
    p.notes = "a day of work".into();
    Autosave::new(room.autosave(), 5).write("gone", &p, Some(&room.0.join("x.vvproj"))).unwrap();
    let s = room.session();
    let found = s.leftovers();
    s.recover(&found[0].file).unwrap();
    assert!(!found[0].file.exists());
    assert!(room.copies().iter().any(|p| p.notes == "a day of work"), "there is a copy the moment the old one goes");
    assert!(s.is_dirty());
}

#[test]
fn a_program_that_ends_keeps_the_last_edit() {
    let room = Room::new();
    let s = room.session();
    s.create(NewProject { name: "Short".into(), ..Default::default() });
    notes(&s, "just now");
    s.keep_unsaved().unwrap();
    drop(s);
    assert!(room.copies().iter().any(|p| p.notes == "just now"));
}

#[test]
fn an_older_copy_does_not_replace_a_newer_file() {
    let room = Room::new();
    let file = room.0.join("x.vvproj");
    Autosave::new(room.autosave(), 5).write("gone", &vv_core::Project::new("Older"), Some(&file)).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    persist::save(&vv_core::Project::new("Newer"), &file).unwrap();
    let s = room.session();
    s.recover(&s.leftovers()[0].file).unwrap();
    assert!(s.save(None).unwrap_err().contains("another name"));
    assert_eq!(persist::load(&file).unwrap().name, "Newer");
}

#[test]
fn a_file_changed_elsewhere_is_not_overwritten() {
    let room = Room::new();
    let file = room.0.join("shared.vvproj");
    let (a, b) = (room.session(), room.session());
    a.create(NewProject { name: "Shared".into(), ..Default::default() });
    a.save(Some(&file)).unwrap();
    b.open(&file).unwrap();
    notes(&a, "from a");
    a.save(None).unwrap();
    notes(&b, "from b");
    let said = b.save(None).unwrap_err();
    assert!(said.contains("changed by another"), "{said}");
    assert_eq!(persist::load(&file).unwrap().notes, "from a");
    assert!(b.is_dirty());
    b.save(Some(&room.0.join("mine.vvproj"))).unwrap();
    notes(&b, "from b again");
    b.save(None).unwrap();
    notes(&a, "more from a");
    a.save(None).unwrap();
    assert_eq!(persist::load(&file).unwrap().notes, "more from a");
}

#[test]
fn facts_about_a_file_stay_with_that_file() {
    let room = Room::new();
    let s = room.session();
    let (long, short) = (room.tone("long.wav", 240, 220.0), room.tone("short.wav", 1, 440.0));
    let id = import(&s, &long);
    let job = s.analyse(id);
    s.undo_as("test").unwrap().unwrap();
    assert_eq!(import(&s, &short), id, "the id is used again");
    let done = s.wait_job(job, &|_| true).unwrap();
    assert_eq!(done.state, JobState::Done, "{:?}", done.error);
    assert!(s.project().media(id).unwrap().analysis.is_none(), "the short file got the analysis of the long one");
}

#[test]
fn cards_with_the_same_names_are_told_apart() {
    let room = Room::new();
    let s = room.session();
    let files = [room.tone("old/card1/C0001.wav", 1, 220.0), room.tone("old/card2/C0001.wav", 2, 220.0), room.tone("old/card3/C0001.wav", 2, 440.0)];
    let ids = files.map(|f| import(&s, &f));
    std::fs::rename(room.0.join("old"), room.0.join("new")).unwrap();
    // One of the files has the right name and nothing else.
    std::fs::write(room.0.join("new/card1/C0001.wav"), "not a sound").unwrap();
    assert_eq!(s.relink(None, &room.0.join("new")).unwrap(), 2, "a bad file does not stop the others");
    let at = |i: usize| s.project().media(ids[i]).unwrap().path.clone();
    assert!(at(1).ends_with("new/card2/C0001.wav") && at(2).ends_with("new/card3/C0001.wav"), "{} {}", at(1), at(2));
    assert!(s.is_offline(ids[0]));
}

#[test]
fn collecting_never_overwrites_a_file() {
    let room = Room::new();
    let s = room.session();
    s.create(NewProject { name: "Film".into(), ..Default::default() });
    // The folder holds other footage and another project under the same names.
    let folder = room.0.join("out");
    let there = room.tone("out/Media/a.wav", 1, 880.0);
    std::fs::write(folder.join("Film.vvproj"), "mine").unwrap();
    let before = std::fs::read(&there).unwrap();
    let (a, b) = (room.tone("one/a.wav", 1, 220.0), room.tone("two/a.wav", 1, 330.0));
    let ids = [import(&s, &a), import(&s, &b), import(&s, &there)];
    for round in 0..2 {
        let done = s.wait_job(s.collect(folder.clone()), &|_| true).unwrap();
        assert_eq!(done.state, JobState::Done, "{:?}", done.error);
        assert_eq!(std::fs::read(&there).unwrap(), before);
        assert_eq!(std::fs::read(folder.join("Film.vvproj")).unwrap(), b"mine");
        let p = persist::load(Path::new(done.result["project"].as_str().unwrap())).unwrap();
        for (id, from) in ids.iter().zip([&a, &b, &there]) {
            let to = &p.media(*id).unwrap().path;
            assert!(Path::new(to).starts_with(folder.join("Media")), "{to}");
            assert_eq!(std::fs::read(to).unwrap(), std::fs::read(from).unwrap(), "{to}");
        }
        assert_eq!(std::fs::read_dir(folder.join("Media")).unwrap().count(), 3, "round {round} copies nothing twice");
    }
}

#[test]
fn a_late_save_never_writes_another_project_over_a_film() {
    let room = Room::new();
    let s = room.session();
    s.create(NewProject { name: "Film".into(), ..Default::default() });
    notes(&s, "the finished film");
    let film = s.save(Some(&room.0.join("film.vvproj"))).unwrap();
    let asked = s.seen();
    let size = std::fs::metadata(&film).unwrap().len();
    // Someone asks to save, and by the time of the answer another project is open.
    s.create(NewProject { name: "Empty".into(), ..Default::default() });
    assert_ne!(s.project_id(), asked.project);
    let e = s.save_project(Some(asked.project), Some(&film)).unwrap_err();
    assert_eq!(e, "Another project was opened in the meantime, so nothing was saved.");
    assert_eq!(std::fs::metadata(&film).unwrap().len(), size);
    assert_eq!(persist::load(&film).unwrap().notes, "the finished film");
    // The project that is asked for is saved as before.
    assert!(s.save_project(Some(s.project_id()), Some(&room.0.join("empty.vvproj"))).is_ok());
}

#[test]
fn a_project_is_replaced_only_as_it_was_seen() {
    let room = Room::new();
    let s = room.session();
    let seen = s.seen();
    notes(&s, "work done while a question waited");
    let e = s.create_at(NewProject { name: "New".into(), ..Default::default() }, Some(seen)).unwrap_err();
    assert!(e.to_string().starts_with("The open project changed in the meantime"), "{e}");
    assert_eq!(s.project().notes, "work done while a question waited");
    let film = s.save(Some(&room.0.join("film.vvproj"))).unwrap();
    assert!(matches!(s.open_at(&film, Some(seen)), Err(vv_engine::OpenError::Changed)));
    s.create_at(NewProject { name: "New".into(), ..Default::default() }, Some(s.seen())).unwrap();
    assert_eq!(s.project().name, "New");
    assert!(matches!(s.open_at(&film, Some(seen)), Err(vv_engine::OpenError::Changed)), "an answer for the project before this one");
    s.open_at(&film, Some(s.seen())).unwrap();
    assert_eq!(s.project().notes, "work done while a question waited");
}

#[test]
fn undo_knows_whose_step_it_takes() {
    let room = Room::new();
    let s = room.session();
    let said = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let hear = said.clone();
    let _sub = s.subscribe(move |e| {
        if let vv_engine::Event::Project { who, label, .. } = e {
            hear.lock().push((who.clone(), label.clone()));
        }
    });
    s.apply("user", Command::SetNotes { notes: "by the person".into() }).unwrap();
    s.apply("Scout", Command::RenameProject { name: "By Scout".into() }).unwrap();
    s.begin_gesture("Move clips");
    assert!(s.in_gesture());
    assert!(s.undo_as("Scout").is_err() && s.in_gesture(), "the drag goes on");
    s.end_gesture();
    let who: Vec<String> = s.steps().0.into_iter().map(|x| x.who).collect();
    assert_eq!(who, ["user", "Scout"]);
    assert_eq!(s.undo_as("Mender").unwrap(), None, "Mender made no step");
    assert_eq!(s.undo_as("Scout").unwrap().as_deref(), Some("Rename project"));
    assert_eq!(said.lock().last().unwrap(), &("Scout".to_string(), "Undo Rename project".to_string()));
    assert_eq!(s.undo_as("Scout").unwrap(), None, "the step that is left is the person's");
    assert_eq!(s.project().notes, "by the person");
    assert_eq!(s.redo_as("Scout").unwrap().as_deref(), Some("Rename project"));
    // The person's undo takes the person's step and leaves Scout's.
    assert_eq!(s.undo().as_deref(), Some("Set notes"));
    assert_eq!(said.lock().last().unwrap().0, "user");
    assert_eq!(s.project().name, "By Scout");
    assert_eq!(s.project().notes, "");
}
