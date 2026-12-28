use crate::fsx::{self, Stamp};
use crate::{Id, history};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// Something the person should be told, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub level: Level,
    pub text: String,
}

impl Notice {
    pub fn info(text: impl Into<String>) -> Self {
        Self { level: Level::Info, text: text.into() }
    }
    pub fn warning(text: impl Into<String>) -> Self {
        Self { level: Level::Warning, text: text.into() }
    }
    pub fn error(text: impl Into<String>) -> Self {
        Self { level: Level::Error, text: text.into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

impl Seen {
    pub fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        Some(Self { modified: meta.modified().ok(), len: meta.len() })
    }
}

/// A canvas file and its journal, as they were last read or written here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub board: Stamp,
    pub journal: Stamp,
}

/// When both were changed last.
pub(crate) fn seen_pair(board: &Path, journal: &Path) -> [Option<Seen>; 2] {
    [Seen::of(board), Seen::of(journal)]
}

#[derive(Debug)]
pub enum Job {
    /// Replaces a file. With `guard`, a version that something else wrote in
    /// the meantime is kept beside it instead of being lost.
    Write {
        path: PathBuf,
        bytes: Vec<u8>,
        guard: bool,
        backup: Option<PathBuf>,
    },
    /// Adds to the journal of the canvas in `board`. `read` is what was read
    /// from the disk since the last job for it. A version that something else
    /// wrote in the meantime becomes a canvas of its own.
    Append {
        path: PathBuf,
        bytes: Vec<u8>,
        board: PathBuf,
        read: Option<Pair>,
    },
    /// Replaces `path`, and only when that worked starts `journal` again. The
    /// version before is kept as `*.prev`, so a damaged file can be rebuilt.
    Snapshot {
        path: PathBuf,
        bytes: Vec<u8>,
        journal: PathBuf,
        read: Option<Pair>,
    },
    /// Adds lines to a file of lines, and only when that worked removes
    /// `done`, which held them until then.
    AppendLine {
        path: PathBuf,
        bytes: Vec<u8>,
        done: Option<PathBuf>,
    },
    /// Takes the oldest versions out of the history of a page.
    TrimHistory {
        path: PathBuf,
        days: u32,
        count: usize,
        bytes: usize,
    },
    /// Moves a file. When that fails, the next `Write` to the new place
    /// removes the file at the old one.
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    /// Writes what is known about deleted things, and only when that worked
    /// moves their files.
    SetAside {
        path: PathBuf,
        bytes: Vec<u8>,
        moves: Vec<(PathBuf, PathBuf)>,
    },
    Copy {
        from: PathBuf,
        to: PathBuf,
    },
    Remove {
        path: PathBuf,
    },
    Know {
        path: PathBuf,
        stamp: Stamp,
    },
    Forget {
        path: PathBuf,
    },
}

impl Job {
    fn path(&self) -> &Path {
        match self {
            Job::Write { path, .. } | Job::Append { path, .. } | Job::Remove { path } => path,
            Job::Snapshot { path, .. } | Job::SetAside { path, .. } => path,
            Job::AppendLine { path, .. } | Job::TrimHistory { path, .. } => path,
            Job::Know { path, .. } | Job::Forget { path } => path,
            Job::Rename { from, .. } | Job::Copy { from, .. } => from,
        }
    }

    /// Every file that is not as it will be until the job is done.
    fn paths(&self) -> Vec<PathBuf> {
        let mut out = vec![self.path().to_path_buf()];
        if let Job::SetAside { moves, .. } = self {
            out.extend(moves.iter().map(|(from, _)| from.clone()));
        }
        if let Job::AppendLine { done: Some(done), .. } = self {
            out.push(done.clone());
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Saved {
        path: PathBuf,
        stamp: Stamp,
        seen: Option<Seen>,
    },
    Conflict {
        path: PathBuf,
        kept: PathBuf,
    },
    /// A file of something deleted is still where it was.
    NotMoved {
        from: PathBuf,
        to: PathBuf,
        error: String,
    },
    Failed {
        path: PathBuf,
        error: String,
    },
}

/// Carries out file work in order, on its own thread in the app and at once in
/// tests and the command line.
pub struct Writer {
    mode: Mode,
    outcomes: Receiver<Outcome>,
    shared: Arc<Shared>,
}

enum Mode {
    Inline(Mutex<Worker>),
    Threaded { jobs: Sender<Message>, thread: Option<std::thread::JoinHandle<()>> },
}

enum Message {
    Job(Job),
    Flush(Sender<()>),
}

#[derive(Default)]
struct Shared {
    pending: Mutex<HashMap<PathBuf, usize>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

struct Worker {
    known: HashMap<PathBuf, Stamp>,
    /// Files that could not be moved: the new place, and where they still are,
    /// the newest version last.
    stranded: HashMap<PathBuf, Vec<PathBuf>>,
    canvases: HashMap<PathBuf, (Pair, [Option<Seen>; 2])>,
    out: Sender<Outcome>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Writer {
    pub fn inline() -> Self {
        let (out, outcomes) = channel();
        let worker =
            Worker { known: HashMap::new(), stranded: HashMap::new(), canvases: HashMap::new(), out, wake: None };
        Self { mode: Mode::Inline(Mutex::new(worker)), outcomes, shared: Arc::default() }
    }

    pub fn threaded(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (out, outcomes) = channel();
        let (jobs, inbox) = channel::<Message>();
        let shared = Arc::<Shared>::default();
        let theirs = shared.clone();
        let thread = std::thread::Builder::new()
            .name("saver".into())
            .spawn(move || {
                let mut worker = Worker {
                    known: HashMap::new(),
                    stranded: HashMap::new(),
                    canvases: HashMap::new(),
                    out,
                    wake: Some(wake),
                };
                while let Ok(first) = inbox.recv() {
                    let mut batch = vec![first];
                    batch.extend(inbox.try_iter());
                    worker.run_batch(batch, &theirs);
                }
            })
            .ok();
        Self { mode: Mode::Threaded { jobs, thread }, outcomes, shared }
    }

    pub fn send(&self, job: Job) {
        match &self.mode {
            Mode::Inline(worker) => lock(worker).run(job),
            Mode::Threaded { jobs, .. } => {
                let mut pending = lock(&self.shared.pending);
                job.paths().into_iter().for_each(|path| *pending.entry(path).or_default() += 1);
                drop(pending);
                let _ = jobs.send(Message::Job(job));
            }
        }
    }

    pub fn write(&self, path: &Path, bytes: Vec<u8>) {
        self.send(Job::Write { path: path.into(), bytes, guard: false, backup: None });
    }

    pub fn is_pending(&self, path: &Path) -> bool {
        lock(&self.shared.pending).contains_key(path)
    }

    pub fn is_idle(&self) -> bool {
        lock(&self.shared.pending).is_empty()
    }

    /// Waits until everything sent so far is on disk.
    pub fn flush(&self) {
        if let Mode::Threaded { jobs, .. } = &self.mode {
            let (done, wait) = channel();
            if jobs.send(Message::Flush(done)).is_ok() {
                let _ = wait.recv();
            }
        }
    }

    pub fn outcomes(&self) -> Vec<Outcome> {
        self.outcomes.try_iter().collect()
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.flush();
        if let Mode::Threaded { jobs, thread } = &mut self.mode {
            let (closed, _) = channel();
            drop(std::mem::replace(jobs, closed));
            if let Some(thread) = thread.take() {
                let _ = thread.join();
            }
        }
    }
}

impl Worker {
    fn run_batch(&mut self, batch: Vec<Message>, shared: &Shared) {
        let mut last_write: HashMap<PathBuf, usize> = HashMap::new();
        let mut skip = vec![false; batch.len()];
        for (i, message) in batch.iter().enumerate() {
            let Message::Job(job) = message else { continue };
            match job {
                Job::Write { path, .. } => {
                    if let Some(earlier) = last_write.insert(path.clone(), i) {
                        skip[earlier] = true;
                    }
                }
                other => {
                    for path in other.paths() {
                        last_write.remove(&path);
                    }
                    if let Job::Rename { to, .. } | Job::Copy { to, .. } = other {
                        last_write.remove(to);
                    }
                }
            }
        }
        for (message, skip) in batch.into_iter().zip(skip) {
            match message {
                Message::Flush(done) => {
                    let _ = done.send(());
                }
                Message::Job(job) => {
                    let paths = job.paths();
                    if !skip {
                        self.run(job);
                    }
                    let mut pending = lock(&shared.pending);
                    for path in paths {
                        if let Some(count) = pending.get_mut(&path) {
                            *count -= 1;
                            if *count == 0 {
                                pending.remove(&path);
                            }
                        }
                    }
                }
            }
        }
        if let Some(wake) = &self.wake {
            wake();
        }
    }

    fn run(&mut self, job: Job) {
        let path = job.path().to_path_buf();
        if let Err(error) = self.try_run(job) {
            let _ = self.out.send(Outcome::Failed { path, error: error.to_string() });
        }
    }

    fn try_run(&mut self, job: Job) -> io::Result<()> {
        match job {
            Job::Write { path, bytes, guard, backup } => {
                let stamp = Stamp::of(&bytes);
                if guard {
                    self.keep_foreign_version(&path, stamp)?;
                }
                if let Some(backup) = backup.filter(|_| path.exists()) {
                    if let Some(dir) = backup.parent() {
                        fsx::create_private_dir(dir)?;
                    }
                    // On a full disk the room is better used for the new version.
                    if fs::copy(&path, &backup).is_err() {
                        let _ = fs::remove_file(&backup);
                    }
                }
                fsx::write_atomic(&path, &bytes)?;
                self.known.insert(path.clone(), stamp);
                if let Some(mut left) = self.stranded.remove(&path) {
                    left.retain(|old| self.remove_unchanged(old).is_err());
                    if !left.is_empty() {
                        self.stranded.insert(path, left);
                        return Err(io::Error::other("the file at the old place could not be removed"));
                    }
                }
                let seen = Seen::of(&path);
                let _ = self.out.send(Outcome::Saved { path, stamp, seen });
            }
            Job::Append { path, bytes, board, read } => {
                if self.keep_foreign_canvas(&board, &path, read)? {
                    // The journal goes with another canvas now, so this one is written whole next.
                    let gone = io::Error::new(io::ErrorKind::NotFound, "another program removed the canvas");
                    return if board.is_file() { Ok(()) } else { Err(gone) };
                }
                if let Some(dir) = path.parent() {
                    fsx::create_private_dir(dir)?;
                }
                let mut file = fsx::open_append(&path)?;
                let before = file.metadata()?.len();
                if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_data()) {
                    let _ = file.set_len(before);
                    return Err(error);
                }
                if let Some((pair, seen)) = self.canvases.get_mut(&board) {
                    (pair.journal, *seen) = (pair.journal.and(&bytes), seen_pair(&board, &path));
                }
            }
            Job::AppendLine { path, bytes, done } => {
                if let Some(dir) = path.parent() {
                    fsx::create_private_dir(dir)?;
                }
                // A crash can leave half a line, which the next one must not join.
                let is_cut = fsx::last_byte(&path)?.is_some_and(|b| b != b'\n');
                let mut file = fsx::open_append(&path)?;
                let before = file.metadata()?.len();
                let line = [if is_cut { &b"\n"[..] } else { b"" }, &bytes, b"\n"].concat();
                if let Err(error) = file.write_all(&line).and_then(|()| file.sync_data()) {
                    let _ = file.set_len(before);
                    return Err(error);
                }
                if let Some(done) = done {
                    self.known.remove(&done);
                    let _ = fs::remove_file(done);
                }
            }
            Job::TrimHistory { path, days, count, bytes } => {
                let limits = history::Limits { days, count, bytes };
                if let Some(left) = history::trimmed(&fs::read(&path)?, crate::time::now(), limits) {
                    fsx::write_atomic(&path, &left)?;
                }
            }
            Job::Snapshot { path, bytes, journal, read } => {
                self.keep_foreign_canvas(&path, &journal, read)?;
                if path.exists() {
                    fs::copy(&path, previous(&path))?;
                    if journal.exists() {
                        fs::copy(&journal, previous(&journal))?;
                    }
                }
                // Until both are written there is nothing to compare with.
                self.canvases.remove(&path);
                fsx::write_atomic(&path, &bytes)?;
                fsx::write_atomic(&journal, b"")?;
                let (stamp, seen) = (Stamp::of(&bytes), seen_pair(&path, &journal));
                self.canvases.insert(path.clone(), (Pair { board: stamp, journal: Stamp::of(b"") }, seen));
                let _ = self.out.send(Outcome::Saved { path, stamp, seen: seen[0] });
            }
            Job::Rename { from, to } => {
                let (from, mut older) = self.find(&from);
                let made = to.parent().map_or(Ok(()), fsx::create_private_dir);
                let result = made.and_then(|()| fs::rename(&from, &to));
                if result.is_err() {
                    older.push(from);
                } else if let Some(stamp) = self.known.remove(&from) {
                    self.known.insert(to.clone(), stamp);
                }
                if !older.is_empty() {
                    self.stranded.insert(to, older);
                }
                result?;
            }
            Job::SetAside { path, bytes, moves } => {
                fsx::write_atomic(&path, &bytes)?;
                for (from, to) in &moves {
                    let (place, older) = self.find(from);
                    older.iter().for_each(|old| drop(self.remove_unchanged(old)));
                    self.known.remove(&place);
                    if let Err(error) = fs::rename(&place, to)
                        && to.symlink_metadata().is_err()
                    {
                        let (to, error) = (to.clone(), error.to_string());
                        let _ = self.out.send(Outcome::NotMoved { from: place, to, error });
                    }
                }
                if let Some(dir) = path.parent().filter(|_| !moves.is_empty()) {
                    fsx::sync_dir(dir);
                }
                let (stamp, seen) = (Stamp::of(&bytes), Seen::of(&path));
                let _ = self.out.send(Outcome::Saved { path, stamp, seen });
            }
            Job::Copy { from, to } => {
                if let Some(dir) = to.parent() {
                    fsx::create_private_dir(dir)?;
                }
                fs::copy(&from, &to)?;
            }
            Job::Remove { path } => {
                self.known.remove(&path);
                if path.is_dir() {
                    fs::remove_dir_all(&path)?;
                } else if path.exists() {
                    fs::remove_file(&path)?;
                }
            }
            Job::Know { path, stamp } => {
                self.known.insert(path, stamp);
            }
            Job::Forget { path } => {
                self.known.remove(&path);
            }
        }
        Ok(())
    }

    /// Whether another program changed or removed a canvas since it was read
    /// or written here. What it wrote is copied to a canvas of its own.
    fn keep_foreign_canvas(&mut self, board: &Path, journal: &Path, read: Option<Pair>) -> io::Result<bool> {
        let seen = seen_pair(board, journal);
        let known = match (read, self.canvases.get(board)) {
            (None, None) => return Ok(false),
            (None, Some((_, last))) if *last == seen => return Ok(false),
            (Some(pair), _) => pair,
            (None, Some((pair, _))) => *pair,
        };
        let stamp = |path: &Path| Stamp::of(&fs::read(path).unwrap_or_default());
        if known == (Pair { board: stamp(board), journal: stamp(journal) }) {
            self.canvases.insert(board.into(), (known, seen));
            return Ok(false);
        }
        self.canvases.remove(board);
        if !board.is_file() {
            return Ok(true);
        }
        let folder = board.parent().unwrap_or(board);
        let kept = folder.with_file_name(Id::new("c").as_str());
        fsx::create_private_dir(&kept)?;
        for name in [board.file_name(), journal.file_name(), Some("agent-history.json".as_ref())].into_iter().flatten()
        {
            let from = folder.join(name);
            if from.is_file() {
                fs::copy(from, kept.join(name))?;
            }
        }
        let _ = self.out.send(Outcome::Conflict { path: board.into(), kept });
        Ok(true)
    }

    /// Where the file for `path` really is, and places with older versions.
    fn find(&mut self, path: &Path) -> (PathBuf, Vec<PathBuf>) {
        let mut older = self.stranded.remove(path).unwrap_or_default();
        let here = path.exists().then(|| path.to_path_buf());
        (here.or_else(|| older.pop()).unwrap_or_else(|| path.into()), older)
    }

    fn remove_unchanged(&mut self, path: &Path) -> io::Result<()> {
        let known = self.known.get(path).copied();
        if known.is_some() && fs::read(path).ok().map(|bytes| Stamp::of(&bytes)) == known {
            fs::remove_file(path)?;
        }
        self.known.remove(path);
        Ok(())
    }

    fn keep_foreign_version(&mut self, path: &Path, ours: Stamp) -> io::Result<()> {
        let Ok(on_disk) = fs::read(path) else { return Ok(()) };
        let theirs = Stamp::of(&on_disk);
        if self.known.get(path) == Some(&theirs) || theirs == ours {
            return Ok(());
        }
        let dir = path.parent().unwrap_or(Path::new("."));
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled");
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let kept = fsx::free_path(dir, &format!("{stem} (changed elsewhere)"), ext, Path::exists);
        fsx::write_atomic(&kept, &on_disk)?;
        let _ = self.out.send(Outcome::Conflict { path: path.into(), kept });
        Ok(())
    }
}

/// Where the version before `path` is kept.
pub fn previous(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".prev");
    path.with_file_name(name)
}

/// One kind of thing that is kept in a versioned JSON file.
pub trait Record: Serialize + DeserializeOwned + Clone {
    const FORMAT: &'static str;
    const VERSION: u32;
    fn id(&self) -> &Id;
    /// Brings one stored item from `version` up to the next one.
    fn migrate(_version: u32, _item: &mut Value) {}
}

const LAG: usize = 256;

pub struct Collection<T> {
    path: PathBuf,
    backups: PathBuf,
    items: Vec<T>,
    /// Where each item was put. Others may have been taken out before it since,
    /// at most [`LAG`] of them, so it is there or a little earlier.
    places: HashMap<Id, usize>,
    taken: usize,
    /// Items this version could not read. They are written back untouched.
    unreadable: Vec<Value>,
    extra: Map<String, Value>,
    dirty: bool,
    newer: Option<u64>,
    /// The file as it was last read or written here.
    stamp: Option<Stamp>,
    seen: Option<Seen>,
    /// The file on the disk is damaged, so it is no backup.
    broken: bool,
}

impl<T: Record> Collection<T> {
    fn empty(path: &Path, backups: &Path) -> Self {
        Self {
            path: path.into(),
            backups: backups.into(),
            items: Vec::new(),
            places: HashMap::new(),
            taken: 0,
            unreadable: Vec::new(),
            extra: Map::new(),
            dirty: false,
            newer: None,
            stamp: None,
            seen: None,
            broken: false,
        }
    }

    pub fn load(path: &Path, backups: &Path, notices: &mut Vec<Notice>) -> Self {
        let mut this = Self { seen: Seen::of(path), ..Self::empty(path, backups) };
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if this.last_good().is_file() {
                    this.recover(None, notices);
                }
                return this;
            }
            Err(error) => {
                notices.push(Notice::error(format!("Could not read {}: {error}", this.name())));
                this.newer = Some(0);
                return this;
            }
        };
        this.stamp = Some(Stamp::of(&bytes));
        if let Err(problem) = this.read(&bytes, notices) {
            this.broken = true;
            this.recover(Some((bytes, problem)), notices);
        }
        this
    }

    fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn last_good(&self) -> PathBuf {
        self.backups.join("last").join(self.name())
    }

    fn read(&mut self, bytes: &[u8], notices: &mut Vec<Notice>) -> Result<(), String> {
        let value: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let Value::Object(mut root) = value else { return Err("not an object".into()) };
        if root.get("format").and_then(Value::as_str) != Some(T::FORMAT) {
            return Err("not the expected format".into());
        }
        let version = root.get("version").and_then(Value::as_u64).ok_or("no version")?;
        let Some(Value::Array(items)) = root.remove("items") else { return Err("no items".into()) };
        root.remove("format");
        root.remove("version");
        if version > u64::from(T::VERSION) {
            self.newer = Some(version);
            notices.push(Notice::warning(format!(
                "{} was saved by a newer version of {}. It is open for reading only.",
                self.name(),
                crate::brand::NAME
            )));
        }
        self.dirty |= version < u64::from(T::VERSION);
        self.items.clear();
        self.places.clear();
        self.unreadable.clear();
        self.extra = root;
        for mut item in items {
            for step in (version as u32)..T::VERSION {
                T::migrate(step, &mut item);
            }
            match T::deserialize(&item) {
                Ok(item) if self.get(item.id()).is_none() => self.push(item),
                _ => self.unreadable.push(item),
            }
        }
        if !self.unreadable.is_empty() {
            notices.push(Notice::warning(format!(
                "{} item(s) in {} could not be read. They are kept in the file as they are.",
                self.unreadable.len(),
                self.name()
            )));
        }
        Ok(())
    }

    fn recover(&mut self, broken: Option<(Vec<u8>, String)>, notices: &mut Vec<Notice>) {
        let name = self.name();
        if let Some((bytes, problem)) = broken {
            let dir = self.backups.join("damaged");
            let kept = dir.join(format!("{}-{name}", crate::time::now().strftime("%Y%m%d-%H%M%S")));
            if let Err(error) = fsx::write_atomic(&kept, &bytes) {
                notices.push(Notice::error(format!("{name} is damaged and could not be set aside: {error}")));
                self.newer = Some(0);
                return;
            }
            notices.push(Notice::warning(format!("{name} was damaged ({problem}). A copy is in {}.", kept.display())));
        }
        let mut candidates = vec![self.last_good()];
        let mut days: Vec<_> = fs::read_dir(self.backups.join("daily"))
            .map(|dir| dir.flatten().map(|e| e.path().join(&name)).filter(|p| p.is_file()).collect())
            .unwrap_or_default();
        days.sort();
        candidates.extend(days.into_iter().rev());
        for candidate in candidates {
            let Ok(bytes) = fs::read(&candidate) else { continue };
            if self.read(&bytes, &mut Vec::new()).is_ok() {
                notices.push(Notice::info(format!("Restored {} item(s) in {name} from a backup.", self.items.len())));
                self.dirty = true;
                return;
            }
        }
    }

    pub fn items(&self) -> &[T] {
        &self.items
    }

    pub fn get(&self, id: &Id) -> Option<&T> {
        self.place(id).map(|at| &self.items[at])
    }

    pub(crate) fn place(&self, id: &Id) -> Option<usize> {
        let latest = *self.places.get(id)?;
        self.items[..self.items.len().min(latest + 1)].iter().rposition(|item| item.id() == id)
    }

    fn push(&mut self, item: T) {
        self.places.insert(item.id().clone(), self.items.len());
        self.items.push(item);
    }

    pub fn put(&mut self, item: T) {
        self.dirty = true;
        match self.place(item.id()) {
            Some(at) => self.items[at] = item,
            None => self.push(item),
        }
    }

    pub fn take(&mut self, id: &Id) -> Option<T> {
        let at = self.place(id)?;
        self.dirty = true;
        self.places.remove(id);
        let item = self.items.remove(at);
        self.taken += 1;
        if self.taken == LAG {
            self.note_places();
        }
        Some(item)
    }

    fn note_places(&mut self) {
        self.taken = 0;
        self.places = self.items.iter().enumerate().map(|(at, item)| (item.id().clone(), at)).collect();
    }

    /// Moves an item to a place in the list, or to its end.
    pub(crate) fn move_to(&mut self, id: &Id, to: usize) {
        let Some(at) = self.place(id) else { return };
        let item = self.items.remove(at);
        self.items.insert(to.min(self.items.len()), item);
        self.dirty = true;
        self.note_places();
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut items: Vec<Value> = self.items.iter().filter_map(|i| serde_json::to_value(i).ok()).collect();
        items.extend(self.unreadable.iter().cloned());
        let mut root = Map::new();
        root.insert("format".into(), json!(T::FORMAT));
        root.insert("version".into(), json!(T::VERSION));
        root.extend(self.extra.clone());
        root.insert("items".into(), Value::Array(items));
        let mut bytes = serde_json::to_vec_pretty(&root).unwrap_or_default();
        bytes.push(b'\n');
        bytes
    }
}

/// What the three lists have in common, whatever is in them.
pub(crate) trait List {
    fn path(&self) -> &Path;
    /// What was last read or written here, for the writer to know its own file.
    fn stamp(&self) -> Option<Stamp>;
    /// Whether the file on the disk is worth a backup.
    fn is_sound(&self) -> bool;
    /// False when a newer version wrote the file, so saving would lose data.
    fn is_writable(&self) -> bool;
    fn is_dirty(&self) -> bool;
    fn save(&mut self, writer: &Writer);
    fn note_saved(&mut self, stamp: Stamp, seen: Option<Seen>);
    /// Marks everything for saving again after a save failed.
    fn retry(&mut self);
    /// Reads the file again when another program changed it. Changes that are
    /// not saved yet stay; saving them keeps both versions. A file that cannot
    /// be read may be half of one and is left alone.
    fn refresh(&mut self, notices: &mut Vec<Notice>) -> bool;
}

impl<T: Record> List for Collection<T> {
    fn path(&self) -> &Path {
        &self.path
    }

    fn stamp(&self) -> Option<Stamp> {
        self.stamp
    }

    fn is_sound(&self) -> bool {
        !self.broken && self.path.is_file()
    }

    fn note_saved(&mut self, stamp: Stamp, seen: Option<Seen>) {
        (self.stamp, self.seen, self.broken) = (Some(stamp), seen, false);
    }

    fn refresh(&mut self, notices: &mut Vec<Notice>) -> bool {
        let seen = Seen::of(&self.path);
        if self.is_dirty() || seen == self.seen {
            return false;
        }
        let Ok(bytes) = fs::read(&self.path) else {
            self.dirty |= seen.is_none() && self.stamp.is_some();
            return false;
        };
        if self.stamp == Some(Stamp::of(&bytes)) {
            self.seen = seen;
            return false;
        }
        let mut fresh = Self::empty(&self.path, &self.backups);
        (fresh.stamp, fresh.seen) = (Some(Stamp::of(&bytes)), seen);
        let mut told = Vec::new();
        if fresh.read(&bytes, &mut told).is_err() {
            return false;
        }
        notices.extend(told);
        *self = fresh;
        true
    }

    fn is_writable(&self) -> bool {
        self.newer.is_none()
    }

    fn is_dirty(&self) -> bool {
        self.dirty && self.is_writable()
    }

    fn retry(&mut self) {
        self.dirty = true;
    }

    fn save(&mut self, writer: &Writer) {
        if !self.is_dirty() {
            return;
        }
        self.dirty = false;
        writer.send(Job::Write {
            path: self.path.clone(),
            bytes: self.to_bytes(),
            guard: true,
            backup: (!self.broken).then(|| self.last_good()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsx::scratch;
    use serde::Deserialize;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Thing {
        id: Id,
        name: String,
        #[serde(flatten)]
        extra: Map<String, Value>,
    }

    impl Record for Thing {
        const FORMAT: &'static str = "test-things";
        const VERSION: u32 = 2;
        fn id(&self) -> &Id {
            &self.id
        }
        fn migrate(version: u32, item: &mut Value) {
            if version == 1
                && let Some(title) = item.as_object_mut().and_then(|o| o.remove("title"))
            {
                item["name"] = title;
            }
        }
    }

    fn thing(id: &str, name: &str) -> Thing {
        Thing { id: Id::parse(id).unwrap(), name: name.into(), extra: Map::new() }
    }

    fn open(dir: &Path) -> (Collection<Thing>, Vec<Notice>) {
        let mut notices = Vec::new();
        let c = Collection::load(&dir.join("things.json"), &dir.join("backups"), &mut notices);
        (c, notices)
    }

    #[test]
    fn saves_and_loads() {
        let dir = scratch("store");
        let writer = Writer::inline();
        let (mut c, _) = open(&dir);
        c.put(thing("a", "one"));
        c.put(thing("b", "two"));
        c.put(thing("a", "one again"));
        c.save(&writer);
        let (c, notices) = open(&dir);
        assert!(notices.is_empty());
        assert_eq!(c.items(), [thing("a", "one again"), thing("b", "two")]);
    }

    #[test]
    fn migrates_old_versions_and_keeps_unknown_fields() {
        let dir = scratch("migrate");
        let old =
            r#"{"format":"test-things","version":1,"note":"kept","items":[{"id":"a","title":"old","color":"red"}]}"#;
        fs::write(dir.join("things.json"), old).unwrap();
        let (mut c, _) = open(&dir);
        assert_eq!(c.items()[0].name, "old");
        assert!(c.is_dirty());
        c.save(&Writer::inline());
        let text = fs::read_to_string(dir.join("things.json")).unwrap();
        assert!(
            text.contains("\"color\": \"red\"")
                && text.contains("\"note\": \"kept\"")
                && text.contains("\"version\": 2")
        );
    }

    #[test]
    fn unreadable_items_survive_a_save() {
        let dir = scratch("unreadable");
        let text = r#"{"format":"test-things","version":2,"items":[{"id":"a","name":"ok"},{"id":7}]}"#;
        fs::write(dir.join("things.json"), text).unwrap();
        let (mut c, notices) = open(&dir);
        assert_eq!(c.items().len(), 1);
        assert_eq!(notices.len(), 1);
        c.put(thing("b", "new"));
        c.save(&Writer::inline());
        assert!(fs::read_to_string(dir.join("things.json")).unwrap().contains("\"id\": 7"));
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_restored() {
        let dir = scratch("damaged");
        let writer = Writer::inline();
        let (mut c, _) = open(&dir);
        c.put(thing("a", "one"));
        c.save(&writer);
        c.put(thing("b", "two"));
        c.save(&writer);
        fs::write(dir.join("things.json"), b"{\"format\":\"test-th").unwrap();
        let (c, notices) = open(&dir);
        assert_eq!(c.items(), [thing("a", "one")]);
        assert_eq!(notices.len(), 2);
        assert_eq!(fs::read_dir(dir.join("backups/damaged")).unwrap().count(), 1);
    }

    #[test]
    fn a_newer_file_is_never_overwritten() {
        let dir = scratch("newer");
        let text = r#"{"format":"test-things","version":9,"items":[{"id":"a","name":"future"}]}"#;
        fs::write(dir.join("things.json"), text).unwrap();
        let (mut c, notices) = open(&dir);
        assert_eq!(notices[0].level, Level::Warning);
        c.put(thing("b", "x"));
        c.save(&Writer::inline());
        assert_eq!(fs::read_to_string(dir.join("things.json")).unwrap(), text);
    }

    #[test]
    fn a_guarded_write_keeps_a_version_made_elsewhere() {
        let dir = scratch("guard");
        let path = dir.join("note.md");
        let writer = Writer::inline();
        let write = |text: &str| {
            writer.send(Job::Write { path: path.clone(), bytes: text.into(), guard: true, backup: None });
        };
        write("mine 1");
        fs::write(&path, "theirs").unwrap();
        write("mine 2");
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine 2");
        assert_eq!(fs::read_to_string(dir.join("note (changed elsewhere).md")).unwrap(), "theirs");
        assert!(writer.outcomes().iter().any(|o| matches!(o, Outcome::Conflict { .. })));
    }

    #[test]
    fn the_thread_writes_everything_before_it_stops() {
        let dir = scratch("thread");
        let writer = Writer::threaded(Arc::new(|| {}));
        for i in 0..200 {
            writer.write(&dir.join("a.txt"), format!("{i}").into_bytes());
            let (path, board) = (dir.join("log.txt"), dir.join("board.json"));
            writer.send(Job::Append { path, bytes: b"x".to_vec(), board, read: None });
        }
        writer.flush();
        assert!(writer.is_idle());
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "199");
        assert_eq!(fs::read(dir.join("log.txt")).unwrap().len(), 200);
    }

    #[test]
    fn a_failed_write_is_reported() {
        let dir = scratch("failed");
        fs::write(dir.join("file"), "x").unwrap();
        let writer = Writer::inline();
        writer.write(&dir.join("file/child.txt"), b"x".to_vec());
        assert!(matches!(writer.outcomes()[0], Outcome::Failed { .. }));
    }

    #[test]
    fn a_file_that_could_not_be_moved_is_found_when_it_is_deleted() {
        let dir = scratch("store-stranded");
        let writer = Writer::inline();
        let [here, there, gone, about] = ["a.md", "folder/a.md", "gone.item", "gone.json"].map(|name| dir.join(name));
        writer.write(&here, b"text".to_vec());
        fs::write(dir.join("folder"), "in the way").unwrap();
        writer.send(Job::Rename { from: here.clone(), to: there.clone() });
        writer.send(Job::SetAside { path: about, bytes: b"{}".to_vec(), moves: vec![(there, gone.clone())] });
        assert_eq!((here.exists(), fs::read(&gone).unwrap()), (false, b"text".to_vec()));
    }

    #[test]
    fn records_are_found_after_many_others_were_taken_out() {
        let dir = scratch("store-places");
        let mut list = Collection::<crate::tasks::Task>::load(&dir.join("tasks.json"), &dir, &mut Vec::new());
        let ids: Vec<Id> = (0..1500)
            .map(|n| {
                let task = crate::tasks::Task::new(n.to_string());
                let id = task.id.clone();
                list.put(task);
                id
            })
            .collect();
        for (n, id) in ids.iter().enumerate().filter(|(n, _)| n % 3 != 1) {
            assert_eq!(list.take(id).unwrap().title, n.to_string());
            assert!(list.take(id).is_none());
        }
        for (n, id) in ids.iter().enumerate() {
            assert_eq!(list.get(id).map(|t| t.title.clone()), (n % 3 == 1).then(|| n.to_string()));
        }
        let mut last = list.get(&ids[1]).unwrap().clone();
        last.title = "Changed".into();
        list.put(last);
        assert_eq!((list.items().len(), list.items()[0].title.as_str()), (500, "Changed"));
    }
}
