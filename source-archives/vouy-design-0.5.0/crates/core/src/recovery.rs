//! Copies of unsaved work that outlive a crash.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{File, OpenOptions, TryLockError};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use vds_doc::Document;

use crate::file::{self, EXTENSION, FileError, Stamp};

/// The recovery folder. Each design being edited has a key; its lock file
/// stays locked for as long as the process that owns the key runs.
pub struct Recovery {
    dir: PathBuf,
    held: Mutex<HashMap<String, Option<Lock>>>,
}

/// Unlocks by hand: a program being started at this moment still shares the
/// open file, so closing it alone would leave the lock on for a while.
struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// A copy left behind by a process that no longer runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub original: Option<PathBuf>,
    pub name: String,
    /// The original as it was when it was last read or written, if that is known.
    pub stamp: Option<Stamp>,
    pub saved_at: SystemTime,
    pub file: PathBuf,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Meta {
    /// An `OsString` keeps paths that are not Unicode.
    original: Option<OsString>,
    name: String,
    stamp: Option<Stamp>,
}

/// A fresh random key for one open design.
pub fn new_key() -> String {
    let word = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", word(), word())
}

impl Recovery {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), held: Mutex::default() }
    }

    /// Writes or replaces the copy for `key`. `original` is the file the design came from, if any, and `stamp` how that file looked.
    pub fn store(&self, key: &str, original: Option<&Path>, stamp: Option<&Stamp>, name: &str, bytes: &[u8]) -> Result<(), FileError> {
        check_key(key)?;
        self.make_dir().map_err(FileError::write)?;
        let mut held = self.held();
        self.hold(&mut held, key)?;
        let meta = Meta { original: original.map(|p| p.as_os_str().to_owned()), name: name.to_owned(), stamp: stamp.cloned() };
        let meta = serde_json::to_vec(&meta).map_err(|e| FileError::Invalid(e.to_string()))?;
        file::write_private(&self.file(key, "json"), &meta)?;
        file::write_private(&self.file(key, EXTENSION), bytes)
    }

    /// Deletes the copy, after the design was saved or closed on purpose.
    pub fn clear(&self, key: &str) -> Result<(), FileError> {
        check_key(key)?;
        if !self.dir.is_dir() {
            return Ok(());
        }
        let mut held = self.held();
        self.hold(&mut held, key)?;
        let remove = |path: &Path| match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(FileError::write(e)),
            _ => Ok(()),
        };
        // The design goes first: without it the rest is never listed.
        remove(&self.file(key, EXTENSION))?;
        let lock = self.file(key, "lock");
        let prefix = format!("{key}.");
        for entry in std::fs::read_dir(&self.dir).map_err(FileError::read)?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(&prefix) && entry.path() != lock {
                remove(&entry.path())?;
            }
        }
        remove(&lock)?;
        held.remove(key);
        Ok(())
    }

    /// Copies whose process has ended, newest first.
    pub fn pending(&self) -> Vec<Entry> {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let held = self.held();
        let mut out: Vec<Entry> = dir
            .flatten()
            .filter_map(|entry| {
                let file = entry.path();
                if file.extension()? != EXTENSION {
                    return None;
                }
                let key = file.file_stem()?.to_str()?.to_owned();
                if check_key(&key).is_err() || held.contains_key(&key) || self.is_running(&key) {
                    return None;
                }
                let info = entry.metadata().ok().filter(|m| m.is_file())?;
                let meta: Meta = std::fs::read(self.file(&key, "json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                let name = if meta.name.is_empty() { "Untitled".to_owned() } else { meta.name };
                Some(Entry {
                    key,
                    original: meta.original.map(PathBuf::from),
                    name,
                    stamp: meta.stamp,
                    saved_at: info.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    file,
                })
            })
            .collect();
        out.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then_with(|| a.key.cmp(&b.key)));
        out
    }

    /// Opens a copy and makes this process its owner. The copy stays on disk
    /// until [`Recovery::clear`], so another crash before saving loses nothing.
    pub fn take(&self, key: &str) -> Result<Document, FileError> {
        check_key(key)?;
        let path = self.file(key, EXTENSION);
        if !path.is_file() {
            return Err(FileError::Missing);
        }
        let mut held = self.held();
        let ours = held.contains_key(key);
        self.hold(&mut held, key)?;
        let loaded = file::load(&path);
        if loaded.is_err() && !ours {
            held.remove(key);
        }
        loaded.map(|l| l.doc)
    }

    fn file(&self, key: &str, extension: &str) -> PathBuf {
        self.dir.join(format!("{key}.{extension}"))
    }

    fn held(&self) -> MutexGuard<'_, HashMap<String, Option<Lock>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hold(&self, held: &mut HashMap<String, Option<Lock>>, key: &str) -> Result<(), FileError> {
        if held.contains_key(key) {
            return Ok(());
        }
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(self.file(key, "lock")).map_err(FileError::write)?;
        let lock = match file.try_lock() {
            Ok(()) => Some(Lock(file)),
            Err(TryLockError::WouldBlock) => return Err(FileError::InUse),
            // Some network folders have no locks. A copy that is listed too early beats no copy.
            Err(TryLockError::Error(_)) => None,
        };
        held.insert(key.to_owned(), lock);
        Ok(())
    }

    fn is_running(&self, key: &str) -> bool {
        let Ok(file) = OpenOptions::new().write(true).open(self.file(key, "lock")) else { return false };
        match file.try_lock() {
            Ok(()) => {
                drop(Lock(file));
                false
            }
            Err(e) => matches!(e, TryLockError::WouldBlock),
        }
    }

    fn make_dir(&self) -> std::io::Result<()> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            builder.mode(0o700).create(&self.dir)?;
            if std::fs::metadata(&self.dir)?.permissions().mode() & 0o077 != 0 {
                std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        }
        #[cfg(not(unix))]
        builder.create(&self.dir)
    }
}

fn check_key(key: &str) -> Result<(), FileError> {
    if (8..=64).contains(&key.len()) && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(FileError::Invalid("That is not a recovery key.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::{TempDir, sample};

    fn bytes(name: &str) -> Vec<u8> {
        let mut doc = sample();
        doc.name = name.into();
        file::encode(&doc).unwrap()
    }

    /// Dropping a `Recovery` lets go of its locks, as the end of a process does.
    #[test]
    fn work_comes_back_after_a_crash() {
        let dir = TempDir::new();
        let root = dir.join("recovery");
        let key = new_key();
        let first = Recovery::new(&root);
        first.store(&key, Some(Path::new("/p/a.vouydesign")), None, "Poster", &bytes("one")).unwrap();
        first.store(&key, Some(Path::new("/p/b.vouydesign")), None, "Poster 2", &bytes("two")).unwrap();

        let second = Recovery::new(&root);
        assert!(first.pending().is_empty());
        assert!(second.pending().is_empty());
        assert!(matches!(second.take(&key), Err(FileError::InUse)));
        assert!(matches!(second.clear(&key), Err(FileError::InUse)));
        assert!(matches!(second.store(&key, None, None, "x", b"x"), Err(FileError::InUse)));

        drop(first);
        let found = second.pending();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].original.as_deref()), ("Poster 2", Some(Path::new("/p/b.vouydesign"))));
        assert_eq!(second.take(&key).unwrap().name, "two");
        assert!(second.pending().is_empty());

        drop(second);
        let third = Recovery::new(&root);
        assert_eq!(third.pending().len(), 1, "taking a copy must not delete it");
        third.take(&key).unwrap();
        third.clear(&key).unwrap();
        assert!(third.pending().is_empty());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        third.clear(&key).unwrap();
    }

    #[test]
    fn entries_without_details_or_lock_are_still_listed() {
        let dir = TempDir::new();
        let key = new_key();
        std::fs::write(dir.join(&format!("{key}.vouydesign")), bytes("bare")).unwrap();
        std::fs::write(dir.join(&format!("{key}.json")), "{broken").unwrap();
        std::fs::write(dir.join(&format!("{key}.vouydesign.tmp-1-0")), "half").unwrap();
        std::fs::write(dir.join("notes.vouydesign"), "x").unwrap();
        let r = Recovery::new(&dir.path);
        let found = r.pending();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), &found[0].original), ("Untitled", &None));
        assert_eq!(r.take(&key).unwrap().name, "bare");
        r.clear(&key).unwrap();
        assert_eq!(std::fs::read_dir(&dir.path).unwrap().count(), 1);
        assert!(dir.join("notes.vouydesign").exists());
    }

    #[test]
    fn a_damaged_copy_is_reported_and_kept() {
        let dir = TempDir::new();
        let key = new_key();
        let r = Recovery::new(&dir.path);
        let whole = bytes("x");
        r.store(&key, None, None, "x", &whole[..whole.len() / 2]).unwrap();
        drop(r);
        let r = Recovery::new(&dir.path);
        assert!(matches!(r.take(&key), Err(FileError::Damaged(_))));
        assert_eq!(r.pending().len(), 1);
        assert!(matches!(r.take(&new_key()), Err(FileError::Missing)));
    }

    #[test]
    fn keys_cannot_leave_the_folder() {
        let dir = TempDir::new();
        let r = Recovery::new(dir.join("in"));
        for key in ["", "../../etc/passwd", "/abcdef012", "abcdef0", "ABCDEF0123", "abcdef01.x", "abcdef01\0", &"a".repeat(65)] {
            assert!(r.store(key, None, None, "x", b"x").is_err(), "{key}");
            assert!(r.take(key).is_err() && r.clear(key).is_err(), "{key}");
        }
        assert!(!dir.join("in").exists());
        assert_ne!(new_key(), new_key());
        assert!(check_key(&new_key()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn copies_are_private_and_keep_odd_paths() {
        use std::os::unix::{ffi::OsStringExt, fs::PermissionsExt};
        let dir = TempDir::new();
        let root = dir.join("r");
        std::fs::create_dir(&root).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        let odd = PathBuf::from(OsString::from_vec(b"/a\xff.vouydesign".to_vec()));
        let key = new_key();
        let r = Recovery::new(&root);
        r.store(&key, Some(&odd), None, "x", &bytes("x")).unwrap();
        r.store(&key, Some(&odd), None, "x", &bytes("x")).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&root), 0o700);
        for f in std::fs::read_dir(&root).unwrap() {
            assert_eq!(mode(&f.unwrap().path()), 0o600);
        }
        drop(r);
        assert_eq!(Recovery::new(&root).pending()[0].original.as_deref(), Some(odd.as_path()));
    }

    /// The child is this test binary, killed while it holds the lock.
    #[test]
    fn a_killed_process_leaves_its_copy() {
        const DIR: &str = "VOUY_DESIGN_TEST_RECOVERY";
        const KEY: &str = "0123456789abcdef";
        if let Some(root) = std::env::var_os(DIR) {
            let r = Recovery::new(PathBuf::from(&root));
            r.store(KEY, None, None, "child", &bytes("child")).unwrap();
            std::fs::write(PathBuf::from(root).join("ready"), "").unwrap();
            std::thread::sleep(std::time::Duration::from_secs(30));
            return;
        }
        let dir = TempDir::new();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "recovery::tests::a_killed_process_leaves_its_copy"])
            .env(DIR, &dir.path)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        for _ in 0..1000 {
            if dir.join("ready").exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let r = Recovery::new(&dir.path);
        let while_running = r.pending().len();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(dir.join("ready").exists());
        assert_eq!(while_running, 0);
        assert_eq!(r.pending().len(), 1);
        assert_eq!(r.take(KEY).unwrap().name, "child");
    }
}
