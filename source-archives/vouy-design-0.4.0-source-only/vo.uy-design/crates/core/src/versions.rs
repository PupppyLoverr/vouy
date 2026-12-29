//! Earlier states of a file, kept in the data folder of the app and never in the file itself.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vds_doc::Document;

use crate::file::{self, EXTENSION, FileError};

/// A version that was made while saving follows the last one after this time.
pub const EVERY: Duration = Duration::from_secs(10 * 60);
/// Files above this are only kept when somebody asks.
pub const MAX_OWN: usize = 48 * 1024 * 1024;
const MOST_OWN: usize = 30;
const MOST_NAMED: usize = 100;
const MAX_FOLDER: u64 = 400 * 1024 * 1024;
const MAX_NAME: usize = 100;
const MAX_PICTURE: u64 = 4 * 1024 * 1024;

/// The versions of one file.
#[derive(Clone, Debug)]
pub struct Versions {
    dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub id: String,
    pub at: SystemTime,
    /// Empty for those made while saving.
    pub name: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Note {
    name: String,
    digest: String,
}

fn check_id(id: &str) -> Result<(), FileError> {
    let fine = id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit());
    if fine { Ok(()) } else { Err(FileError::Invalid("This is no version.".into())) }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Versions {
    /// `root` is the folder for the versions of all files. They belong to the path, so a file that is
    /// moved starts again.
    pub fn of(root: &Path, file: &Path) -> Self {
        let path = file.canonicalize().or_else(|_| std::path::absolute(file)).unwrap_or_else(|_| file.to_path_buf());
        Self { dir: root.join(&hex(&Sha256::digest(path.as_os_str().as_encoded_bytes()))[..32]) }
    }

    fn file(&self, id: &str, ending: &str) -> PathBuf {
        self.dir.join(format!("{id}.{ending}"))
    }

    fn note(&self, id: &str) -> Note {
        std::fs::read(self.file(id, "json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Whether so much time has passed that a save should add a version.
    pub fn is_due(&self) -> bool {
        let Some(newest) = self.list().into_iter().next() else { return true };
        // A clock that was wrong can give a version a time in the future. The time of its file tells more then.
        let written = || std::fs::metadata(self.file(&newest.id, EXTENSION)).and_then(|m| m.modified()).ok()?.elapsed().ok();
        newest.at.elapsed().ok().or_else(written).is_none_or(|past| past >= EVERY)
    }

    /// Keeps a design. Without a name it is one of those that make room for newer ones. Returns `None`
    /// when the newest version is the same and there is no name to add.
    pub fn keep(&self, name: &str, bytes: &[u8], picture: Option<&[u8]>) -> Result<Option<Version>, FileError> {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
        let digest = hex(&Sha256::digest(bytes));
        let newest = self.list().into_iter().next();
        if let Some(last) = newest.as_ref().filter(|v| self.note(&v.id).digest == digest) {
            if name.is_empty() {
                return Ok(None);
            }
            self.rename(&last.id, &name)?;
            return Ok(Some(Version { name, ..last.clone() }));
        }
        std::fs::create_dir_all(&self.dir).map_err(FileError::write)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        let after = newest.and_then(|v| v.id.parse::<u64>().ok()).map_or(0, |last| last + 1);
        let id = format!("{:016}", now.max(after));
        file::write_private(
            &self.file(&id, "json"),
            &serde_json::to_vec(&Note { name: name.clone(), digest }).map_err(|e| FileError::Invalid(e.to_string()))?,
        )?;
        if let Some(picture) = picture {
            file::write_private(&self.file(&id, "png"), picture)?;
        }
        // The design comes last: without it the rest is not a version.
        file::write_private(&self.file(&id, EXTENSION), bytes)?;
        self.make_room(&id, MAX_FOLDER);
        Ok(Some(Version { at: time_of(&id), id, name }))
    }

    /// All versions, the newest first.
    pub fn list(&self) -> Vec<Version> {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let ids = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == EXTENSION));
        let ids = ids.filter_map(|p| p.file_stem()?.to_str().map(str::to_string)).filter(|id| check_id(id).is_ok());
        let mut out: Vec<Version> = ids.map(|id| Version { at: time_of(&id), name: self.note(&id).name, id }).collect();
        out.sort_by(|a, b| b.id.cmp(&a.id));
        out
    }

    pub fn load(&self, id: &str) -> Result<Document, FileError> {
        check_id(id)?;
        Ok(file::load(&self.file(id, EXTENSION))?.doc)
    }

    /// The PNG that was kept with a version.
    pub fn picture(&self, id: &str) -> Option<Vec<u8>> {
        check_id(id).ok()?;
        let path = self.file(id, "png");
        std::fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= MAX_PICTURE)?;
        std::fs::read(path).ok()
    }

    /// A version with a name stays until it is removed. An empty name takes it away.
    pub fn rename(&self, id: &str, name: &str) -> Result<(), FileError> {
        check_id(id)?;
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
        let note = Note { name, ..self.note(id) };
        file::write_private(&self.file(id, "json"), &serde_json::to_vec(&note).map_err(|e| FileError::Invalid(e.to_string()))?)
    }

    pub fn remove(&self, id: &str) -> Result<(), FileError> {
        check_id(id)?;
        for ending in [EXTENSION, "png", "json"] {
            match std::fs::remove_file(self.file(id, ending)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(FileError::write(e)),
                _ => {}
            }
        }
        Ok(())
    }

    /// Removes the oldest until there are few enough, and those without a name are small enough. `new` always stays.
    fn make_room(&self, new: &str, max: u64) {
        let (mut own, mut named, mut size) = (0, 0, 0);
        let size_of = |id: &str| std::fs::metadata(self.file(id, EXTENSION)).map_or(0, |m| m.len());
        let (with, without): (Vec<Version>, Vec<Version>) = self.list().into_iter().partition(|v| !v.name.is_empty());
        for v in with.iter().chain(&without) {
            let count = if v.name.is_empty() { &mut own } else { &mut named };
            *count += 1;
            let bytes = if v.name.is_empty() { size_of(&v.id) } else { 0 };
            size += bytes;
            let most = if v.name.is_empty() { MOST_OWN } else { MOST_NAMED };
            let full = *count > most || size > max;
            if full && v.id != new {
                size -= bytes;
                let _ = self.remove(&v.id);
            }
        }
    }
}

fn time_of(id: &str) -> SystemTime {
    // Sixteen-digit IDs can exceed Windows FILETIME. Keep a future
    // sentinel so is_due still falls back to the file modification time.
    UNIX_EPOCH.checked_add(Duration::from_millis(id.parse().unwrap_or(0)))
        .unwrap_or_else(|| UNIX_EPOCH + Duration::from_secs(253_402_300_799))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::{TempDir, sample};

    #[test]
    fn versions_are_kept_named_and_removed() {
        let dir = TempDir::new();
        let v = Versions::of(&dir.join("versions"), &dir.join("a.vouydesign"));
        assert!(v.is_due() && v.list().is_empty());
        let mut doc = sample();
        let first = v.keep("", &file::encode(&doc).unwrap(), Some(b"png")).unwrap().unwrap();
        assert!(!v.is_due());
        assert!(v.keep("", &file::encode(&doc).unwrap(), None).unwrap().is_none(), "nothing changed");
        doc.name = "Second".into();
        let second = v.keep(" Before the review\n", &file::encode(&doc).unwrap(), None).unwrap().unwrap();
        assert_eq!(second.name, "Before the review");
        assert_eq!(v.list().iter().map(|v| v.id.clone()).collect::<Vec<_>>(), [second.id.clone(), first.id.clone()]);
        assert_eq!(v.load(&second.id).unwrap().name, "Second");
        assert_eq!(v.picture(&first.id).unwrap(), b"png");
        // A name for what is there already makes no copy.
        assert_eq!(v.keep("Final", &file::encode(&doc).unwrap(), None).unwrap().unwrap().id, second.id);
        v.remove(&first.id).unwrap();
        assert_eq!(v.list().len(), 1);
        assert_eq!(v.list()[0].name, "Final");
        assert!(Versions::of(&dir.join("versions"), &dir.join("b.vouydesign")).list().is_empty());
    }

    #[test]
    fn the_oldest_make_room() {
        let dir = TempDir::new();
        let v = Versions::of(&dir.join("versions"), &dir.join("a.vouydesign"));
        let first = v.keep("Named", b"0", None).unwrap().unwrap();
        for i in 1..MOST_OWN + 6 {
            v.keep("", format!("{i}").as_bytes(), None).unwrap();
        }
        let list = v.list();
        assert_eq!(list.len(), MOST_OWN + 1);
        assert!(list.contains(&first));
    }

    #[test]
    fn versions_with_a_name_take_no_room_from_the_others() {
        let dir = TempDir::new();
        let v = Versions::of(&dir.join("versions"), &dir.join("a.vouydesign"));
        v.keep("Named", &[1; 100], None).unwrap();
        let own: Vec<String> = (2..6).map(|i| v.keep("", &[i; 10], None).unwrap().unwrap().id).collect();
        v.make_room(&own[3], 25);
        assert_eq!(v.list().iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["", "", "Named"]);
    }

    #[test]
    fn a_version_from_the_future_does_not_end_the_series() {
        let dir = TempDir::new();
        let v = Versions::of(&dir.join("versions"), &dir.join("a.vouydesign"));
        v.keep("", b"0", None).unwrap();
        let id = v.list()[0].id.clone();
        let later = "9000000000000000";
        for ending in [EXTENSION, "json"] {
            std::fs::rename(v.file(&id, ending), v.file(later, ending)).unwrap();
        }
        assert!(!v.is_due(), "it was written just now");
        let file = std::fs::File::options().write(true).open(v.file(later, EXTENSION)).unwrap();
        file.set_modified(time_of(later)).unwrap();
        assert!(v.is_due());
        v.keep("", b"1", None).unwrap();
        assert!(!v.is_due());
    }

    #[test]
    fn ids_never_leave_the_folder() {
        let dir = TempDir::new();
        let v = Versions::of(&dir.join("versions"), &dir.join("a.vouydesign"));
        for id in ["../../x", "", "123", "00000000000000/1"] {
            assert!(v.load(id).is_err() && v.remove(id).is_err() && v.rename(id, "x").is_err() && v.picture(id).is_none());
        }
    }
}
