use crate::store::{Job, Notice, Writer};
use crate::{Id, Ref, RefKind, fsx};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const KEEP_DAYS: i64 = 30;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub format: String,
    pub version: u32,
    pub id: Id,
    pub kind: RefKind,
    pub item: Id,
    pub title: String,
    pub deleted: Timestamp,
    /// Where a file or folder came from, relative to the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The record itself, for things that are not files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<Value>,
    /// What a deleted project had to let go of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<Ref>,
    /// Where a deleted project stood among the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<usize>,
}

const FORMAT: &str = "aevora-trash";

/// Deleted things wait here for 30 days.
///
/// Things that are deleted together share one file, so that thousands are as
/// quick as one. That file is on the disk before the lists are saved without
/// the things, and loses them only after the lists are saved with them again.
/// A crash in between leaves something in both places, never in none.
pub struct Trash {
    dir: PathBuf,
    entries: Vec<Entry>,
    /// The file that each entry is in.
    files: HashMap<Id, PathBuf>,
    /// What was just deleted, until [`Self::send`].
    fresh: Vec<Entry>,
    fresh_moves: Moves,
    /// Files that are not known to be on the disk yet.
    sent: BTreeMap<PathBuf, Sent>,
    /// Files with entries that have left the trash.
    thinned: BTreeSet<PathBuf>,
}

/// From where to where.
type Moves = Vec<(PathBuf, PathBuf)>;

struct Sent {
    /// What moves into the trash once the file is written.
    moves: Moves,
    due: bool,
}

impl Trash {
    pub fn load(dir: &Path, notices: &mut Vec<Notice>) -> Self {
        let mut this = Self {
            dir: dir.into(),
            entries: Vec::new(),
            files: HashMap::new(),
            fresh: Vec::new(),
            fresh_moves: Vec::new(),
            sent: BTreeMap::new(),
            thinned: BTreeSet::new(),
        };
        let mut present = HashSet::new();
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.extension().is_none_or(|e| e != "json") {
                present.insert(path);
                continue;
            }
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| read(&bytes)) {
                Ok(entries) => {
                    this.files.extend(entries.iter().map(|e| (e.id.clone(), path.clone())));
                    this.entries.extend(entries);
                }
                Err(error) => notices.push(Notice::warning(format!("Could not read {}: {error}", path.display()))),
            }
        }
        // Its file never got here, or it went back before a crash.
        let lost = |e: &&Entry| e.from.is_some() && !present.contains(&this.payload_path(&e.id));
        let lost: Vec<Id> = this.entries.iter().filter(lost).map(|e| e.id.clone()).collect();
        lost.iter().for_each(|id| drop(this.take(id)));
        this.entries.sort_by_key(|e| std::cmp::Reverse(e.deleted));
        this
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn payload_path(&self, id: &Id) -> PathBuf {
        self.dir.join(format!("{id}.item"))
    }

    /// Adds something. It is in the list and on its way to the disk after
    /// [`Self::send`].
    pub fn put(&mut self, kind: RefKind, item: Id, title: &str, what: Payload) -> Id {
        let id = Id::new("x");
        let (from, record, members, place) = match what {
            Payload::File { path, relative } => {
                self.fresh_moves.push((path, self.payload_path(&id)));
                (Some(relative), None, Vec::new(), None)
            }
            Payload::Record(value, members, place) => (None, Some(value), members, place),
        };
        self.fresh.push(Entry {
            format: FORMAT.into(),
            version: 1,
            id: id.clone(),
            kind,
            item,
            title: title.into(),
            deleted: crate::time::now(),
            from,
            record,
            members,
            place,
        });
        id
    }

    /// Writes what was put in since the last time, and what failed before.
    pub fn send(&mut self, writer: &Writer) {
        if let Some(first) = self.fresh.first() {
            let path = self.dir.join(format!("{}.json", first.id));
            self.files.extend(self.fresh.iter().map(|e| (e.id.clone(), path.clone())));
            self.entries.splice(0..0, self.fresh.drain(..).rev());
            self.sent.insert(path, Sent { moves: std::mem::take(&mut self.fresh_moves), due: true });
        }
        let due: Vec<PathBuf> = self.sent.iter().filter(|(_, s)| s.due).map(|(path, _)| path.clone()).collect();
        for path in due {
            let entries: Vec<&Entry> = self.entries.iter().filter(|e| self.files.get(&e.id) == Some(&path)).collect();
            if entries.is_empty() {
                self.sent.remove(&path);
                continue;
            }
            let Some(sent) = self.sent.get_mut(&path) else { continue };
            sent.due = false;
            writer.send(Job::SetAside { path, bytes: to_bytes(&entries), moves: sent.moves.clone() });
        }
    }

    /// Whether something here is not on the disk as it should be.
    pub fn has_unsaved(&self) -> bool {
        self.is_arriving() || !self.thinned.is_empty()
    }

    /// Whether something was deleted that is not known to be on the disk.
    pub fn is_arriving(&self) -> bool {
        !self.fresh.is_empty() || !self.sent.is_empty()
    }

    /// Whether a file belongs here but is still at its old place.
    pub(crate) fn is_leaving(&self, path: &Path) -> bool {
        let sent = self.sent.values().flat_map(|sent| &sent.moves);
        sent.chain(&self.fresh_moves).any(|(from, _)| from == path)
    }

    pub(crate) fn note_saved(&mut self, path: &Path) {
        self.sent.remove(path);
    }

    pub(crate) fn note_failed(&mut self, path: &Path) {
        if let Some(sent) = self.sent.get_mut(path) {
            sent.due = true;
        } else if path.parent() == Some(&self.dir) && path.extension().is_some_and(|e| e == "json") {
            self.thinned.insert(path.into());
        }
    }

    /// Takes out the entry whose file could not be moved here.
    pub(crate) fn note_not_moved(&mut self, payload: &Path) -> Option<Entry> {
        let id = payload.file_stem().and_then(|s| s.to_str()).and_then(Id::parse)?;
        self.take(&id)
    }

    /// Takes an entry out. Its file is the matter of the caller.
    pub fn take(&mut self, id: &Id) -> Option<Entry> {
        let at = self.entries.iter().position(|e| e.id == *id)?;
        self.thinned.extend(self.files.remove(id));
        Some(self.entries.remove(at))
    }

    /// The place where the file of an entry still is, when moving it here
    /// failed. It stays there from now on.
    pub(crate) fn unmove(&mut self, id: &Id) -> Option<PathBuf> {
        let payload = self.payload_path(id);
        let due = self.sent.values_mut().filter(|sent| sent.due).map(|sent| &mut sent.moves);
        due.chain([&mut self.fresh_moves]).find_map(|moves| {
            let at = moves.iter().position(|(_, to)| *to == payload)?;
            Some(moves.remove(at).0)
        })
    }

    /// Makes the files smaller that lost entries. Call it when the lists are
    /// on the disk.
    pub(crate) fn thin(&mut self, writer: &Writer) {
        let thinned = std::mem::take(&mut self.thinned);
        let (thinned, later): (BTreeSet<_>, _) = thinned.into_iter().partition(|p| !self.sent.contains_key(p));
        self.thinned = later;
        if thinned.is_empty() {
            return;
        }
        let mut left: HashMap<&Path, Vec<&Entry>> = HashMap::new();
        for entry in &self.entries {
            if let Some(path) = self.files.get(&entry.id).filter(|p| thinned.contains(*p)) {
                left.entry(path).or_default().push(entry);
            }
        }
        for path in &thinned {
            match left.get(path.as_path()) {
                Some(entries) => writer.write(path, to_bytes(entries)),
                None => writer.send(Job::Remove { path: path.clone() }),
            }
        }
    }

    pub fn erase(&mut self, writer: &Writer, id: &Id) {
        let original = self.unmove(id);
        self.fresh.retain(|e| e.id != *id);
        let entry = self.take(id);
        if let Some(path) = original.or_else(|| entry?.from.map(|_| self.payload_path(id))) {
            writer.send(Job::Remove { path });
        }
    }

    /// Erases what has been here too long, and says what that was.
    pub fn erase_old(&mut self, writer: &Writer, now: Timestamp) -> Vec<Id> {
        let limit = now.as_second() - KEEP_DAYS * 86_400;
        let old: Vec<Id> =
            self.entries.iter().filter(|e| e.deleted.as_second() < limit).map(|e| e.id.clone()).collect();
        for id in &old {
            self.erase(writer, id);
        }
        old
    }
}

/// A file holds one entry, or a list of what was deleted together.
fn read(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let is_list = bytes.trim_ascii_start().starts_with(b"[");
    let entries = if is_list { serde_json::from_slice(bytes) } else { serde_json::from_slice(bytes).map(|e| vec![e]) };
    entries.map_err(|e| e.to_string())
}

fn to_bytes(entries: &[&Entry]) -> Vec<u8> {
    match entries {
        [one] => serde_json::to_vec_pretty(one),
        many => serde_json::to_vec_pretty(many),
    }
    .unwrap_or_default()
}

pub enum Payload {
    File {
        path: PathBuf,
        relative: String,
    },
    /// The record, the things that belonged to it and its place in the list.
    Record(Value, Vec<Ref>, Option<usize>),
}

/// The place an entry should go back to, never outside `root` and never over
/// something that is there now.
pub fn restore_path(root: &Path, entry: &Entry, taken: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let wanted = fsx::join_inside(root, entry.from.as_deref()?)?;
    if !taken(&wanted) {
        return Some(wanted);
    }
    let stem = wanted.file_stem()?.to_str()?.to_string();
    let ext = wanted.extension().and_then(|e| e.to_str()).unwrap_or("").to_string();
    Some(fsx::free_path(wanted.parent()?, &stem, &ext, taken))
}
