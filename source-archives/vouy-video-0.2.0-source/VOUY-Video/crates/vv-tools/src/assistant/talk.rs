//! The record of one talk: what was really said, called and answered, failures included. It belongs to a project,
//! is kept in the data folder of the app and survives a restart.

use crate::App;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};
use vv_connect::ai::{Budget, Entry, Part, Role, Turn, Usage};
use vv_engine::Session;

/// One line of a talk as a person reads it. Lines are never cut down, also when the model gets a summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Line {
    Person {
        text: String,
    },
    Assistant {
        text: String,
    },
    /// One tool call. `failed` is None for a step that did not finish.
    Step {
        call: u64,
        tool: String,
        title: String,
        arguments: Value,
        failed: Option<bool>,
        summary: String,
        pictures: usize,
    },
    /// Something the app says: a stop, a failure, a summary that was made.
    Note {
        text: String,
    },
}

/// What one job may use before it stops and asks. The person sees these and can change them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub budget: Budget,
    /// Most requests to the model.
    pub steps: u32,
    /// Most minutes of work, pauses not counted.
    pub minutes: u32,
}

impl Limits {
    /// The limits kept with a connection.
    pub fn of(entry: &Entry) -> Limits {
        Limits { budget: entry.budget, steps: entry.steps(), minutes: entry.minutes() }
    }
}

/// One request and what it took.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spent {
    pub usage: Usage,
    /// Characters of the request, pictures not counted.
    pub chars: usize,
    pub tools: usize,
}

/// A job that has not ended: it was paused, it waits for the person, or the app closed in the middle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Job {
    pub limits: Limits,
    pub steps: u32,
    pub millis: u64,
    pub usage: Usage,
    /// A call with its arguments and its answer, and how often it came.
    pub repeats: Vec<(String, u32)>,
    /// The kept version of the film as it was before this job, 0 when it could not be kept.
    pub version: Option<u64>,
}

impl Job {
    pub fn new(limits: Limits) -> Job {
        Job { limits, steps: 0, millis: 0, usage: Usage::default(), repeats: vec![], version: None }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Record {
    pub version: u32,
    /// The open project when it has no file yet.
    pub project: u64,
    /// What the model is sent: everything since the start or since the last summary.
    pub turns: Vec<Turn>,
    pub kept_from: usize,
    /// Open tool groups.
    pub groups: Vec<String>,
    pub lines: Vec<Line>,
    /// The line at which the part of the talk begins that the model still has in full.
    pub told_from: usize,
    pub usage: Usage,
    pub requests: Vec<Spent>,
    pub job: Option<Job>,
    pub summaries: u32,
    /// Tokens of the talk right after its last summary.
    pub floor: u64,
    pub calls: u64,
    /// How many tokens the service counted last for each one the app expected. 0 before the first count.
    pub ratio: f64,
    /// Marks the cut as the last step of this talk left it, and whether the film was not saved by then.
    pub cut: u64,
    pub unsaved: bool,
    /// When that was, in milliseconds since 1970, and in which run of the app.
    pub marked: u64,
    pub run: u64,
    /// Marks the instructions and the tools that went along with the last request.
    pub told: u64,
    /// Another one each time the talk is written, to tell whether someone else went on with it.
    pub stamp: u64,
}

const INTERRUPTED: &str = "This step was interrupted when the app closed. Nobody knows whether it ran. Look at the project before you do it again.";
const FORGOTTEN: &str = "(A picture was here. It is no longer kept. Ask for the frame again if you need it.)";
/// Pictures that stay in a talk across a restart.
const KEPT_PICTURES: usize = 6;
const MOST_LINES: usize = 4000;
const MOST_REQUESTS: usize = 1000;

impl Record {
    /// Makes a record that was read from a file fit to go on: calls that never got an answer get one that says so, and
    /// old pictures go. Returns true when a step had been interrupted.
    pub fn settle(&mut self) -> bool {
        let mut interrupted = false;
        if let Some(at) = self.turns.iter().rposition(|t| t.role == Role::Assistant) {
            let calls: Vec<(String, String)> =
                self.turns[at].parts.iter().filter_map(|p| if let Part::Call { id, tool, .. } = p { Some((id.clone(), tool.clone())) } else { None }).collect();
            let answered = |turns: &[Turn], id: &str| turns[at + 1..].iter().flat_map(|t| &t.parts).any(|p| matches!(p, Part::Result { id: r, .. } if r == id));
            let open: Vec<(String, String)> = calls.into_iter().filter(|(id, _)| !answered(&self.turns, id)).collect();
            if !open.is_empty() {
                interrupted = true;
                let results: Vec<Part> = open.into_iter().map(|(id, tool)| Part::Result { id, tool, failed: true, content: vec![Part::text(INTERRUPTED)] }).collect();
                match self.turns.get_mut(at + 1) {
                    Some(turn) => turn.parts.extend(results),
                    None => self.turns.push(Turn { role: Role::User, parts: results }),
                }
            }
        }
        for line in &mut self.lines {
            if let Line::Step { failed: None, summary, .. } = line
                && summary.is_empty()
            {
                *summary = "It did not finish.".into();
            }
        }
        let mut seen = 0;
        let mut dropped = false;
        for turn in self.turns.iter_mut().rev() {
            for part in turn.parts.iter_mut().rev() {
                let Part::Result { content, .. } = part else { continue };
                for inner in content.iter_mut().rev() {
                    if matches!(inner, Part::Picture { .. }) {
                        seen += 1;
                        if seen > KEPT_PICTURES {
                            *inner = Part::text(FORGOTTEN);
                            dropped = true;
                        }
                    }
                }
            }
        }
        if dropped {
            // What a model sealed against the old turns no longer holds.
            self.kept_from = self.turns.len();
        }
        interrupted
    }

    pub fn trim(&mut self) {
        if self.lines.len() > MOST_LINES {
            let gone = self.lines.len() - MOST_LINES;
            self.lines.drain(..gone);
            self.told_from = self.told_from.saturating_sub(gone);
        }
        if self.requests.len() > MOST_REQUESTS {
            let gone = self.requests.len() - MOST_REQUESTS;
            self.requests.drain(..gone);
        }
    }
}

pub(super) fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Marks the cut of a film. Two films with the same mark have the same tracks and clips.
pub(super) fn cut(app: &App) -> u64 {
    // Never 0, which means that no step was made yet.
    serde_json::to_string(&app.session.project().sequences).map_or(1, |text| hash(&text).max(1))
}

fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn stamp() -> u64 {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    hash(&format!("{nanos} {}", std::process::id())).max(1)
}

/// Marks this run of the app, so that a film that is still open is told from one that was opened again.
fn run(app: &App) -> u64 {
    static RUNS: parking_lot::Mutex<Vec<(Weak<Session>, u64)>> = parking_lot::Mutex::new(vec![]);
    let mut runs = RUNS.lock();
    runs.retain(|r| r.0.strong_count() > 0);
    let here = Arc::downgrade(&app.session);
    if let Some(r) = runs.iter().find(|r| r.0.ptr_eq(&here)) {
        return r.1;
    }
    let new = stamp();
    runs.push((here, new));
    new
}

impl Record {
    /// Notes the cut as the last step left it, to tell later whether it was kept.
    pub fn mark(&mut self, app: &App) {
        (self.cut, self.unsaved) = (cut(app), app.session.is_dirty());
        (self.marked, self.run) = (millis(SystemTime::now()), run(app));
    }

    /// Whether the last step of the talk got lost, because the app ended before the film was saved. A film that was
    /// saved after that step, or that is still open, is as it is because the person wanted it so.
    pub fn lost(&self, app: &App) -> bool {
        let saved = app.session.path().and_then(|p| std::fs::metadata(p).ok()?.modified().ok()).map_or(0, millis);
        let again = self.run != run(app) || self.project != app.session.project_id();
        self.unsaved && again && self.cut != cut(app) && saved <= self.marked
    }
}

const UNSAVED: &str = "unsaved";
const FILM: &str = "film.json";

/// Which film a folder of talks belongs to, so that a film that was moved or renamed finds its talk again.
#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Film {
    uid: String,
    path: PathBuf,
}

fn film(app: &App) -> Option<Film> {
    let path = app.session.path()?;
    Some(Film { uid: app.session.project().uid.clone(), path: path.canonicalize().unwrap_or(path) })
}

fn film_of(dir: &Path) -> Film {
    std::fs::read(dir.join(FILM)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The folder of the talk of the open project. A project without a file shares one place that the next one takes over.
pub(super) fn place(app: &App) -> PathBuf {
    let talks = app.session.folders().data.join("talks");
    match film(app) {
        Some(film) => {
            let stem: String = film.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default().chars().filter(|c| c.is_alphanumeric() || *c == '-').take(40).collect();
            talks.join(format!("{stem}-{:016x}", hash(&film.path.to_string_lossy())))
        }
        None => talks.join(UNSAVED),
    }
}

/// Finds the talk of a film that was moved or renamed outside the app, by the id inside the film. A copy has the same
/// id, so a talk is taken only when the film it was made with is no longer where it was.
fn follow(app: &App, to: &Path) {
    let Some(now) = film(app).filter(|f| !f.uid.is_empty()) else { return };
    let Some(talks) = to.parent().and_then(|t| std::fs::read_dir(t).ok()) else { return };
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = talks
        .flatten()
        .map(|f| f.path())
        .filter(|dir| {
            let was = film_of(dir);
            was.uid == now.uid && was.path != now.path && !was.path.is_file()
        })
        .filter_map(|dir| Some((std::fs::metadata(dir.join("talk.json")).or_else(|_| std::fs::metadata(dir.join(crate::director::cost::FILE))).ok()?.modified().ok()?, dir)))
        .collect();
    found.sort();
    if let Some((_, dir)) = found.pop() {
        let _ = std::fs::rename(dir, to);
    }
}

pub(super) fn load(app: &App) -> Record {
    let dir = place(app);
    if !dir.exists() {
        follow(app, &dir);
    }
    let read = |dir: &Path| std::fs::read(dir.join("talk.json")).ok().and_then(|b| serde_json::from_slice::<Record>(&b).ok());
    match read(&dir) {
        Some(record) if app.session.path().is_some() || record.project == app.session.project_id() => record,
        // The next project without a file starts afresh, with its count too.
        Some(_) if app.session.path().is_none() => {
            forget(&dir);
            let _ = std::fs::remove_file(dir.join("usage.json"));
            Record::default()
        }
        _ => Record::default(),
    }
}

/// The talk that is kept in a folder, or an empty one.
pub(super) fn load_at(dir: &Path) -> Record {
    std::fs::read(dir.join("talk.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The folder of the open film, found again when the film was moved, with a note of which film it belongs to.
pub(crate) fn film_place(app: &App) -> PathBuf {
    let dir = place(app);
    if !dir.exists() {
        follow(app, &dir);
    }
    dir
}

/// Notes which film a folder belongs to.
pub(crate) fn name_film(app: &App, dir: &Path) {
    if let Some(now) = film(app).filter(|now| *now != film_of(dir)) {
        let _ = write(&dir.join(FILM), &serde_json::to_vec(&now).unwrap_or_default());
    }
}

/// Makes the folder of a talk, and keeps other users of this computer out of it.
fn make(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Replaces a file in one step. Only the user can read it, since a talk tells what a film is about.
pub(crate) fn write(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        make(dir)?;
    }
    let part = file.with_extension("part");
    // What an earlier version left behind may be open to others.
    let _ = std::fs::remove_file(&part);
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    std::io::Write::write_all(&mut open.open(&part)?, bytes)?;
    std::fs::rename(&part, file)
}

/// The talk as another window or command left it, when it is not the one with this stamp. An empty one when it was
/// cleared there. Projects without a file share one place, where the talk of another project says nothing.
pub(super) fn newer(dir: &Path, stamp: u64) -> Option<Record> {
    if dir.ends_with(UNSAVED) {
        return None;
    }
    match std::fs::read(dir.join("talk.json")) {
        Ok(bytes) => serde_json::from_slice::<Record>(&bytes).ok().filter(|r| r.stamp != stamp),
        Err(e) => (e.kind() == std::io::ErrorKind::NotFound && stamp != 0).then(Record::default),
    }
}

/// Writes the record into a folder.
pub(super) fn save(app: &App, record: &mut Record, dir: &Path) -> Result<(), String> {
    record.version = 1;
    record.project = app.session.project_id();
    record.trim();
    let file = dir.join("talk.json");
    let was = std::mem::replace(&mut record.stamp, stamp());
    if let Err(e) = write(&file, &serde_json::to_vec(record).unwrap_or_default()) {
        record.stamp = was;
        return Err(format!("The talk could not be kept in {}: {e}.", file.display()));
    }
    if let Some(now) = film(app).filter(|now| place(app) == dir && *now != film_of(dir)) {
        let _ = write(&dir.join(FILM), &serde_json::to_vec(&now).unwrap_or_default());
    }
    Ok(())
}

/// Whether a film has a talk already. The place for projects without a file is free for the next one.
pub(super) fn taken(dir: &Path) -> bool {
    !dir.ends_with(UNSAVED) && dir.join("talk.json").exists()
}

/// After "Save as": the count goes along with the talk. The old film keeps its own talk, and a project that had no file
/// until now leaves nothing behind.
pub(super) fn moved(from: &Path, to: &Path) {
    if !to.join("usage.json").exists() {
        let _ = std::fs::read(from.join("usage.json")).and_then(|b| write(&to.join("usage.json"), &b));
    }
    if from.ends_with(UNSAVED) || !film_of(from).path.is_file() {
        forget(from);
        let _ = std::fs::remove_file(from.join("usage.json"));
    }
}

/// Held while a job works, so that a second window or command on the same film neither writes over its talk nor spends
/// beside it. False comes back when another one holds it. Projects without a file share one place, which is not held.
pub(crate) fn hold(dir: &Path) -> Result<Option<std::fs::File>, ()> {
    if dir.ends_with(UNSAVED) || make(dir).is_err() {
        return Ok(None);
    }
    let Ok(file) = std::fs::File::create(dir.join("at-work")) else { return Ok(None) };
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => Err(()),
        _ => Ok(Some(file)),
    }
}

pub(super) fn forget(dir: &Path) {
    let _ = std::fs::remove_file(dir.join("talk.json"));
}

/// Everything the built-in AI used for this project, also in talks that were cleared since.
pub(super) fn project_usage(app: &App) -> Usage {
    std::fs::read(place(app).join("usage.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub(super) fn add_project_usage(app: &App, more: &Usage) {
    let mut all = project_usage(app);
    all.add(more);
    let _ = write(&place(app).join("usage.json"), &serde_json::to_vec(&all).unwrap_or_default());
}
