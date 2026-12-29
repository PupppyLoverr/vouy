//! What the open windows show, as small files that tools read. They go away with the window.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file::{self, FileError};
use crate::proposals::make_private;
use crate::recovery;
use crate::tools::folder_of;

/// Selected layers that are passed on.
pub const MAX_SELECTED: usize = 200;
const MAX_BYTES: u64 = 64 * 1024;
const MAX_WINDOWS: usize = 200;

/// What one window shows of a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Showing {
    /// Stands for the path of the file.
    pub file: String,
    pub page: u64,
    pub page_name: String,
    pub selection: Vec<u64>,
    /// How many layers are selected in all.
    pub selected: usize,
    /// The visible part of the page: x, y, width and height.
    pub view: [f32; 4],
    pub zoom: f32,
    /// There are changes that are not in the file.
    pub unsaved: bool,
    pub active: bool,
}

impl Showing {
    /// What stands for a file in [`Showing::file`].
    pub fn name_of(file: &Path) -> String {
        folder_of(file)
    }
}

/// The file of one window. A lock beside it tells that the window still runs.
pub struct Sign {
    dir: PathBuf,
    key: String,
    lock: File,
    last: Option<Showing>,
}

fn folder(state: &Path) -> PathBuf {
    state.join("windows")
}

impl Sign {
    pub fn new(state: &Path) -> Result<Self, FileError> {
        let dir = folder(state);
        make_private(&dir).map_err(FileError::write)?;
        let key = recovery::new_key();
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let lock = options.open(dir.join(format!("{key}.lock"))).map_err(FileError::write)?;
        if lock.try_lock().is_err() {
            let _ = fs::remove_file(dir.join(format!("{key}.lock")));
            return Err(FileError::InUse);
        }
        Ok(Self { dir, key, lock, last: None })
    }

    /// Writes what the window shows, when that is something new.
    pub fn show(&mut self, now: Showing) -> Result<(), FileError> {
        if self.last.as_ref() == Some(&now) {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&now).map_err(|e| FileError::Invalid(e.to_string()))?;
        file::write_private(&self.dir.join(format!("{}.json", self.key)), &bytes)?;
        self.last = Some(now);
        Ok(())
    }
}

impl Drop for Sign {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.dir.join(format!("{}.json", self.key)));
        let _ = self.lock.unlock();
        let _ = fs::remove_file(self.dir.join(format!("{}.lock", self.key)));
    }
}

/// What an open window shows of `file`, the active one first.
pub fn showing(state: &Path, file: &Path) -> Option<Showing> {
    let wanted = folder_of(file);
    let entries = fs::read_dir(folder(state)).ok()?;
    let read = |path: PathBuf| {
        fs::symlink_metadata(&path).ok().filter(|m| m.is_file() && m.len() <= MAX_BYTES)?;
        let mut now: Showing = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
        let lock = path.with_extension("lock");
        let runs = match File::open(&lock) {
            Ok(held) => match held.try_lock_shared() {
                Ok(()) => {
                    let _ = held.unlock();
                    false
                }
                Err(e) => matches!(e, TryLockError::WouldBlock),
            },
            Err(_) => false,
        };
        if !runs {
            // Left behind by a crash.
            let _ = fs::remove_file(&path);
            let _ = fs::remove_file(&lock);
            return None;
        }
        now.selection.truncate(MAX_SELECTED);
        now.page_name = now.page_name.chars().take(200).collect();
        (now.file == wanted && now.zoom.is_finite() && now.view.iter().all(|v| v.is_finite())).then_some(now)
    };
    let files = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).take(MAX_WINDOWS);
    files.filter_map(read).max_by_key(|s| s.active)
}
