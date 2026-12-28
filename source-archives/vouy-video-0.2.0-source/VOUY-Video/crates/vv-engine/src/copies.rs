//! Copies of unsaved work, each with the list of what agents changed in it. The list lies beside the copy and not with the
//! saved film: opened from its file, the film does not have those changes.

use std::path::{Path, PathBuf};
use vv_core::Project;
use vv_core::control::Job;
use vv_core::persist::{Autosave, Recovered, Running, write_atomic};

/// Copies kept of one session.
const KEPT: usize = 5;

pub(crate) struct Copies {
    dir: PathBuf,
    store: Autosave,
}

fn list(copy: &Path) -> PathBuf {
    copy.with_extension("journal")
}

impl Copies {
    pub fn new(dir: PathBuf) -> Copies {
        Copies { store: Autosave::new(&dir, KEPT), dir }
    }

    pub fn begin(&self, session: &str) -> Option<Running> {
        self.store.begin(session)
    }

    pub fn is_running(&self, session: &str) -> bool {
        self.store.is_running(session)
    }

    pub fn leftovers(&self) -> Vec<Recovered> {
        self.store.leftovers()
    }

    fn files(&self, session: &str, ending: &str) -> Vec<PathBuf> {
        let begin = format!("{session}_");
        let mut v: Vec<PathBuf> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == ending) && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&begin)))
            .collect();
        v.sort();
        v
    }

    /// The list goes first, under the name that the copy will get. So no copy is ever there without its list, whenever the
    /// program ends.
    pub fn write(&self, session: &str, p: &Project, jobs: &[Job], original: Option<&Path>, base: Option<u64>) -> std::io::Result<()> {
        let last = self.files(session, "autosave").last().and_then(|f| f.file_stem()?.to_str()?.rsplit('_').next()?.parse::<u64>().ok()).unwrap_or(0);
        let first = self.dir.join(format!("{session}_{:06}.journal", last + 1));
        std::fs::create_dir_all(&self.dir)?;
        let listed = serde_json::to_vec(jobs).map_err(std::io::Error::other).and_then(|d| write_atomic(&first, &d));
        let copy = self.store.write_on(session, p, original, base)?;
        if listed.is_ok() && list(&copy) != first {
            let _ = std::fs::rename(&first, list(&copy));
        }
        for old in self.files(session, "journal") {
            if !old.with_extension("autosave").is_file() {
                let _ = std::fs::remove_file(old);
            }
        }
        listed
    }

    /// What agents changed in a copy. None for a copy of an older version of the app.
    pub fn jobs(&self, copy: &Path) -> Option<Vec<Job>> {
        serde_json::from_slice(&std::fs::read(list(copy)).ok()?).ok()
    }

    /// The copies go before their lists.
    pub fn clear(&self, session: &str) {
        self.store.clear(session);
        for f in self.files(session, "journal") {
            let _ = std::fs::remove_file(f);
        }
    }
}
