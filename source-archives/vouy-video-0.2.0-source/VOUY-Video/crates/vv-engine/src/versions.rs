//! Kept versions of a film: the film as it was before each hand-over, and the ones a person asks for. They live in the
//! data folder under the id of the film, not in the project file, so the file stays small and they survive a restart.
//! What agents changed since each hand-over is written beside them.

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use vv_core::Project;
use vv_core::control::Job;
use vv_core::persist::write_atomic;

/// The oldest versions go when a film has more than this many.
pub const VERSIONS_KEPT: usize = 20;
/// Or when they take more room than this.
pub const BYTES_KEPT: u64 = 256 << 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    pub id: u64,
    pub name: String,
    /// Seconds since 1970.
    pub time: u64,
    /// The agent whose hand-over it was kept for. Empty when the person asked for it.
    #[serde(default)]
    pub who: String,
    #[serde(default)]
    pub job: Option<u64>,
    pub bytes: u64,
    /// "scene:12" or "stage:3" for a version that the app keeps of a scene or a stage. A newer one takes its place, and it
    /// does not count among the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// Versions of the same state of the film share one file.
    file: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    next: u64,
    versions: Vec<VersionInfo>,
}

pub(crate) struct Versions {
    root: PathBuf,
    lock: Mutex<()>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// An id for a film that has none yet.
pub(crate) fn new_uid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.write_u32(std::process::id());
    format!("{:08x}{:016x}", now() as u32, h.finish())
}

impl Versions {
    pub fn new(root: PathBuf) -> Versions {
        Versions { root, lock: Mutex::new(()) }
    }

    /// The id comes from a project file, so it is not trusted as a path.
    fn dir(&self, uid: &str) -> Option<PathBuf> {
        let plain = !uid.is_empty() && uid.len() <= 64 && uid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        plain.then(|| self.root.join(uid))
    }

    fn index(dir: &Path) -> Index {
        std::fs::read(dir.join("index.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
    }

    fn write_index(dir: &Path, index: &Index) -> Result<(), String> {
        write_atomic(&dir.join("index.json"), &serde_json::to_vec_pretty(index).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    pub fn list(&self, uid: &str) -> Vec<VersionInfo> {
        let _g = self.lock.lock();
        self.dir(uid).map(|d| Self::index(&d).versions).unwrap_or_default()
    }

    /// Writes the film as it is into the store. The oldest versions go when there are too many or they take too much room.
    pub fn keep(&self, uid: &str, p: &Project, name: &str, who: &str, job: Option<u64>) -> Result<VersionInfo, String> {
        self.keep_in(uid, p, name, who, job, None)
    }

    /// `slot` names the one place that this version takes from the one before it.
    pub fn keep_in(&self, uid: &str, p: &Project, name: &str, who: &str, job: Option<u64>, slot: Option<&str>) -> Result<VersionInfo, String> {
        use std::hash::{Hash, Hasher};
        let dir = self.dir(uid).ok_or("This film has no id under which versions can be kept.")?;
        let data = serde_json::to_vec(p).map_err(|e| format!("The version could not be written: {e}"))?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        data.hash(&mut h);
        let file = format!("{:016x}-{}.json", h.finish(), data.len());
        let _g = self.lock.lock();
        std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create the folder '{}': {e}", dir.display()))?;
        if !dir.join(&file).is_file() {
            write_atomic(&dir.join(&file), &data).map_err(|e| format!("The version could not be written to '{}': {e}", dir.display()))?;
        }
        let mut index = Self::index(&dir);
        let id = index.next.max(1);
        let name = if name.trim().is_empty() { "Version".to_string() } else { name.trim().chars().take(80).collect() };
        let info = VersionInfo { id, name, time: now(), who: who.into(), job, bytes: data.len() as u64, slot: slot.map(str::to_string), file };
        index.next = id + 1;
        if let Some(at) = slot.and_then(|s| index.versions.iter().position(|v| v.slot.as_deref() == Some(s))) {
            Self::drop_at(&dir, &mut index, at);
        }
        index.versions.push(info.clone());
        Self::prune(&dir, &mut index);
        Self::write_index(&dir, &index)?;
        Ok(info)
    }

    fn prune(dir: &Path, index: &mut Index) {
        let room = |v: &[VersionInfo]| {
            let mut files: Vec<(&str, u64)> = v.iter().map(|x| (x.file.as_str(), x.bytes)).collect();
            files.sort_unstable();
            files.dedup();
            files.iter().map(|f| f.1).sum::<u64>()
        };
        // The app's own versions give way first when room is short. The newest always stays.
        loop {
            let last = index.versions.len().saturating_sub(1);
            let own = |slotted: bool| index.versions[..last].iter().position(|v| v.slot.is_some() == slotted);
            let at = if index.versions.iter().filter(|v| v.slot.is_none()).count() > VERSIONS_KEPT {
                own(false)
            } else if room(&index.versions) > BYTES_KEPT {
                own(true).or_else(|| own(false))
            } else {
                None
            };
            let Some(at) = at else { return };
            Self::drop_at(dir, index, at);
        }
    }

    fn drop_at(dir: &Path, index: &mut Index, at: usize) {
        let gone = index.versions.remove(at);
        if !index.versions.iter().any(|v| v.file == gone.file) {
            let _ = std::fs::remove_file(dir.join(&gone.file));
        }
    }

    pub fn remove(&self, uid: &str, id: u64) -> Result<(), String> {
        let _g = self.lock.lock();
        let dir = self.dir(uid).ok_or("This film has no kept versions.")?;
        let mut index = Self::index(&dir);
        let Some(i) = index.versions.iter().position(|v| v.id == id) else { return Err(format!("There is no version with id {id}.")) };
        let gone = index.versions.remove(i);
        if !index.versions.iter().any(|v| v.file == gone.file) {
            let _ = std::fs::remove_file(dir.join(&gone.file));
        }
        Self::write_index(&dir, &index)
    }

    pub fn load(&self, uid: &str, id: u64) -> Result<(VersionInfo, Project), String> {
        let _g = self.lock.lock();
        let dir = self.dir(uid).ok_or("This film has no kept versions.")?;
        let info = Self::index(&dir).versions.into_iter().find(|v| v.id == id).ok_or_else(|| format!("There is no version with id {id}. It may have made room for newer ones."))?;
        let plain = !info.file.contains(['/', '\\']) && !info.file.starts_with('.');
        let data = plain.then(|| std::fs::read(dir.join(&info.file)).ok()).flatten().ok_or_else(|| format!("The file of the version '{}' is gone.", info.name))?;
        let p: Project = serde_json::from_slice(&data).map_err(|e| format!("The version '{}' cannot be read: {e}", info.name))?;
        match vv_core::query::faults(&p).first() {
            Some(f) => Err(format!("The version '{}' is damaged: {f}", info.name)),
            None => Ok((info, p)),
        }
    }

    /// What agents changed in each hand-over, as the film was when it was last saved.
    pub fn write_journal(&self, uid: &str, jobs: &[Job]) -> Result<(), String> {
        self.write(uid, "journal.json", &jobs, jobs.is_empty())
    }

    /// The journal that goes with a save that is about to begin. The program can end between the film and its journal, so
    /// it says beforehand which file is to change: `was` is what that file is like now. `settle` ends it.
    pub fn write_next(&self, uid: &str, file: &Path, was: Option<u64>, jobs: &[Job]) -> Result<(), String> {
        self.write(uid, NEXT, &Next { file: file.to_string_lossy().into(), was, jobs: jobs.to_vec() }, jobs.is_empty())
    }

    /// The save is over. When it went well, the journal that was written for it is the one of the film.
    pub fn settle(&self, uid: &str, jobs: &[Job], saved: bool) {
        if saved {
            let _ = self.write_journal(uid, jobs);
        }
        let _g = self.lock.lock();
        let _ = self.dir(uid).map(|d| std::fs::remove_file(d.join(NEXT)));
    }

    /// The journal of a film. `file` is where it was opened and what that file is like.
    pub fn read_journal(&self, uid: &str, file: Option<(&Path, Option<u64>)>) -> Vec<Job> {
        if let Some((path, is)) = file
            && let Some(n) = self.read::<Next>(uid, NEXT)
            && n.file == path.to_string_lossy()
            && is.is_some()
            && n.was != is
        {
            // The film was saved, and the program ended before its journal had its place.
            self.settle(uid, &n.jobs, true);
            return n.jobs;
        }
        self.read(uid, "journal.json").unwrap_or_default()
    }

    /// Which agents hold a part of the film now, for the next start of the program.
    pub fn write_held(&self, uid: &str, held: &Holders) -> Result<(), String> {
        self.write(uid, "held.json", held, held.agents.is_empty())
    }

    pub fn read_held(&self, uid: &str) -> Holders {
        self.read(uid, "held.json").unwrap_or_default()
    }

    /// Nothing is written when there is nothing to say and nothing was said before.
    fn write(&self, uid: &str, name: &str, what: &impl Serialize, empty: bool) -> Result<(), String> {
        let Some(dir) = self.dir(uid) else { return Ok(()) };
        let _g = self.lock.lock();
        if empty && !dir.join(name).is_file() && !(name == NEXT && dir.join("journal.json").is_file()) {
            return Ok(());
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        write_atomic(&dir.join(name), &serde_json::to_vec(what).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    fn read<T: serde::de::DeserializeOwned>(&self, uid: &str, name: &str) -> Option<T> {
        let _g = self.lock.lock();
        serde_json::from_slice(&std::fs::read(self.dir(uid)?.join(name)).ok()?).ok()
    }
}

const NEXT: &str = "journal.next.json";

#[derive(Serialize, Deserialize)]
struct Next {
    file: String,
    was: Option<u64>,
    jobs: Vec<Job>,
}

/// Agents that hold a part of a film, as one run of the program left them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Holders {
    /// The session that wrote it. Its own film coming back later in the same run hands nothing out.
    pub session: String,
    pub agents: Vec<Holder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Holder {
    pub job: u64,
    pub name: String,
    /// What tells this agent from every other one, never the secret itself: see `Session::admit_session`.
    pub key: String,
    /// It showed a key that the person had made for it.
    pub proven: bool,
    /// Its next change waited for the person's yes.
    pub waits: bool,
    pub paused: bool,
}
