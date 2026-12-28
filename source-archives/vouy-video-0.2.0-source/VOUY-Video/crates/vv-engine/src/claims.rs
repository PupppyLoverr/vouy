//! Keeps two copies of the app from writing one project file over each other: a window that is open says which file it
//! holds, and saves of one file take turns.
//!
//! Each window has a mark in the data folder that the system frees when the program ends, also after a crash, and beside
//! it a note with the file it has open.

use crate::session::Folders;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a save waits for the save of another copy.
const TURN: Duration = Duration::from_secs(10);

/// A window of the app that is open now, in this program or another one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    /// The project file it has open.
    pub file: Option<PathBuf>,
    pub process: u32,
}

/// The windows of the app that are open now and use these folders.
pub fn windows(folders: &Folders) -> Vec<Window> {
    others(&folders.data.join("open"), "")
}

pub(crate) struct Desk {
    dir: PathBuf,
    session: String,
    mark: Mutex<Option<File>>,
}

/// Holds the turn to write a file until it is dropped.
pub(crate) struct Turn(#[allow(dead_code)] Option<File>);

fn real(path: &Path) -> PathBuf {
    let folder = path.parent().and_then(|d| fs::canonicalize(d).ok());
    fs::canonicalize(path).unwrap_or_else(|_| match (folder, path.file_name()) {
        (Some(d), Some(n)) => d.join(n),
        _ => path.to_path_buf(),
    })
}

fn held(mark: &Path) -> bool {
    // Shared, so that looking never stands in the way of a window that marks itself.
    File::open(mark).is_ok_and(|f| matches!(f.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

fn others(dir: &Path, own: &str) -> Vec<Window> {
    let marks = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "window"));
    let mut found = vec![];
    for mark in marks.filter(|m| m.file_stem().is_some_and(|s| s != own)) {
        if held(&mark) {
            found.push(fs::read(mark.with_extension("json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default());
        } else if fs::metadata(&mark).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > Duration::from_secs(60))) {
            // Left behind by a crash. A new one is not locked for a moment, so only old ones go.
            let _ = fs::remove_file(mark.with_extension("json"));
            let _ = fs::remove_file(&mark);
        }
    }
    found
}

impl Desk {
    pub fn new(data: &Path, session: &str) -> Desk {
        Desk { dir: data.join("open"), session: session.into(), mark: Mutex::default() }
    }

    fn file(&self, ending: &str) -> PathBuf {
        self.dir.join(format!("{}.{ending}", self.session))
    }

    pub fn is_window(&self) -> bool {
        self.mark.lock().is_some()
    }

    /// Marks this copy as a window from here on.
    pub fn set_window(&self, file: Option<&Path>) {
        let mut mark = self.mark.lock();
        if mark.is_some() {
            return;
        }
        let made = fs::create_dir_all(&self.dir).and_then(|()| File::create(self.file("window")));
        *mark = made.ok().filter(|f| (0..50).any(|_| f.try_lock().inspect_err(|_| std::thread::sleep(Duration::from_millis(5))).is_ok()));
        drop(mark);
        self.note(file);
    }

    /// Notes which file this window has open.
    pub fn note(&self, file: Option<&Path>) {
        if self.is_window()
            && let Ok(d) = serde_json::to_vec(&Window { file: file.map(real).filter(|f| f.to_str().is_some()), process: std::process::id() })
        {
            let _ = vv_core::persist::write_atomic(&self.file("json"), &d);
        }
    }

    pub fn others(&self) -> Vec<Window> {
        others(&self.dir, &self.session)
    }

    /// Whether another window has this file open.
    pub fn taken(&self, file: &Path) -> bool {
        let file = real(file);
        self.others().iter().any(|w| w.file.as_deref() == Some(&*file))
    }

    /// Waits until no other copy saves this file. After a while it goes on: a program that hangs must not keep a person from
    /// saving, and what is on the disk is compared in any case.
    pub fn turn(&self, file: &Path) -> Turn {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        real(file).hash(&mut h);
        let place = self.dir.join(format!("saving-{}.lock", h.finish() % 16));
        let Ok(lock) = fs::create_dir_all(&self.dir).and_then(|()| File::create(place)) else { return Turn(None) };
        let end = Instant::now() + TURN;
        while lock.try_lock().is_err() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        Turn(Some(lock))
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        if self.mark.get_mut().take().is_some() {
            let _ = fs::remove_file(self.file("json"));
            let _ = fs::remove_file(self.file("window"));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Folders, NewProject, Session};
    use std::path::PathBuf;
    use vv_core::Command;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vv-claims-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn film(s: &Session, notes: &str) {
        s.apply("user", Command::SetNotes { notes: notes.into() }).unwrap();
    }

    fn notes(file: &std::path::Path) -> String {
        vv_core::persist::load(file).unwrap().notes
    }

    #[test]
    fn two_copies_never_write_over_each_other() {
        // SAFETY: every test of this program sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let dir = folder("save");
        let folders = Folders::inside(&dir.join("home"));
        let file = dir.join("film.vvproj");
        let (window, hidden) = (Session::new(folders.clone()), Session::new(folders.clone()));
        window.set_window();
        window.create(NewProject { name: "Film".into(), settings: Default::default() });
        film(&window, "one");
        window.save(Some(&file)).unwrap();
        assert_eq!(crate::windows(&folders).len(), 1);
        assert!(window.other_windows().is_empty() && hidden.other_windows()[0].file.is_some());

        // The hidden copy may read the film. It cannot write it while the window has it open, under any name for the file.
        hidden.open(&file).unwrap();
        film(&hidden, "hidden");
        for path in [None, Some(&*file), Some(&*dir.join("home/../film.vvproj"))] {
            let e = hidden.save(path).unwrap_err();
            assert!(e.contains("is open in a window"), "{e}");
        }
        assert_eq!(notes(&file), "one");

        // The window goes, and what it saved last is still not written over.
        film(&window, "two");
        window.save(None).unwrap();
        window.create(NewProject { name: "Another".into(), settings: Default::default() });
        for path in [None, Some(&*file)] {
            let e = hidden.save(path).unwrap_err();
            assert!(e.contains("was changed by another program"), "{e}");
        }
        assert_eq!(notes(&file), "two");

        // Nor when the unsaved work of the hidden copy is opened somewhere else later.
        hidden.keep_unsaved().unwrap();
        drop(hidden);
        // Its threads let go of it a moment later.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while window.leftovers().is_empty() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let left = window.leftovers();
        assert_eq!(left.len(), 1);
        window.recover(&left[0].file).unwrap();
        assert_eq!(window.project().notes, "hidden");
        assert!(window.save(None).unwrap_err().contains("was changed by another program"));
        assert_eq!(notes(&file), "two");
        window.save(Some(&dir.join("mine.vvproj"))).unwrap();
        drop(window);
        assert!(crate::windows(&folders).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saves_at_the_same_time_lose_nothing() {
        // SAFETY: as above.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let dir = folder("race");
        let folders = Folders::inside(&dir.join("home"));
        let file = dir.join("film.vvproj");
        let first = Session::new(folders.clone());
        first.save(Some(&file)).unwrap();
        let copies: Vec<_> = (0..3).map(|_| Session::new(folders.clone())).collect();
        copies.iter().for_each(|s| s.open(&file).unwrap());
        // All of them opened the same state, so only one save can be right.
        let saved: Vec<bool> = std::thread::scope(|s| {
            let all: Vec<_> = copies.iter().enumerate().map(|(i, c)| s.spawn(move || {
                film(c, &format!("copy {i}"));
                c.save(None).is_ok()
            })).collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert_eq!(saved.iter().filter(|ok| **ok).count(), 1, "{saved:?}");
        assert_eq!(notes(&file), format!("copy {}", saved.iter().position(|ok| *ok).unwrap()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
