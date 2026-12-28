//! Writes films. Exports run one after the other on a snapshot of the project, so editing can go on.

mod kept;

use crate::cache::{MediaCache, Sound, View};
use crate::parts::{Broken, LIMIT, Part, PartFile, Parts, Plan, Planner, Room, Store};
use crate::session::{Core, Event, Folders, Session};
use kept::{Keeper, Kept};
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use rayon::prelude::*;
use vv_audio::Mixer;
use vv_audio::effects::Processor;
use vv_audio::loudness::{Loudness, Meter};
use vv_audio::SoundSource;
use vv_audio::output::Guard;
use vv_core::{ColorMode, Content, Effect, Id, MediaItem, ParamMap, Project, Rate, Sequence, TrackKind};
use vv_frame::Frame;
use vv_media::{AudioCodec, AudioReader, Encoder, ExportSettings, PartEncoder, VideoCodec};
use vv_render::track::CameraPath;
use vv_render::{Lut, Options, Renderer, Sources};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportRequest {
    pub sequence: Id,
    pub path: PathBuf,
    pub settings: ExportSettings,
    /// Sequence frames, the end not included. None exports the marked range or everything.
    #[serde(default)]
    pub range: Option<[i64; 2]>,
    /// Draw visible caption tracks into the picture.
    #[serde(default = "yes")]
    pub burn_captions: bool,
    /// Also write captions next to the film: srt, vtt or ass.
    #[serde(default)]
    pub caption_files: Vec<String>,
    /// Bring the whole film to this loudness, in LUFS.
    #[serde(default)]
    pub loudness: Option<f64>,
    #[serde(default)]
    pub overwrite: bool,
}

fn yes() -> bool {
    true
}

impl ExportRequest {
    /// Files that are there now and that this export would write over: the film, a picture of the same numbered row, captions next to it.
    pub fn replaces(&self, project: &Project) -> Vec<PathBuf> {
        let mut all = vec![self.path.clone()];
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some((start, end)) = name.split_once('%').and_then(|(a, b)| Some((a, b.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix('d')?))) {
            let is_one = |n: &str| n.strip_prefix(start).and_then(|n| n.strip_suffix(end)).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            let files = self.path.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten();
            all.extend(files.map(|f| f.path()).find(|f| f.file_name().is_some_and(|n| is_one(&n.to_string_lossy()))));
        }
        let tracks = project.sequence(self.sequence).map_or(0, |s| caption_tracks(s).count());
        for ext in &self.caption_files {
            all.extend((0..tracks).map(|i| caption_file(&self.path, ext, i)));
        }
        all.retain(|f| f.exists());
        all
    }
}

fn caption_tracks(s: &vv_core::Sequence) -> impl Iterator<Item = &Arc<vv_core::Track>> {
    s.tracks.iter().filter(|t| t.kind == TrackKind::Caption && !t.clips.is_empty())
}

fn caption_file(film: &Path, ext: &str, track: usize) -> PathBuf {
    if track == 0 { film.with_extension(ext) } else { film.with_extension(format!("{}.{ext}", track + 1)) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportState {
    Waiting,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl ExportState {
    pub fn is_over(self) -> bool {
        matches!(self, ExportState::Done | ExportState::Failed | ExportState::Cancelled)
    }
}

/// Why an export waits for `resume_export`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// It was put on the list and not started yet.
    New,
    /// An earlier run of the program left it unfinished.
    Left,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExportJob {
    pub id: u64,
    pub name: String,
    pub request: ExportRequest,
    pub state: ExportState,
    pub frame: i64,
    pub frames: i64,
    /// Rendered frames per second.
    pub speed: f64,
    pub seconds_left: Option<f64>,
    pub error: Option<String>,
    pub size_bytes: u64,
    /// What it is doing, such as "Measuring loudness". When it is done, what the user should know about the film.
    pub note: String,
    /// Wall time it took, in seconds.
    pub took: f64,
    /// It is paused and goes on only when somebody says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<Held>,
}

/// What an export says that waits to be started.
const NOT_STARTED: &str = "It is on the list and not started.";

/// How the note of an export begins that has stood still for too long.
const STILL: &str = "No progress for ";

impl ExportJob {
    /// Says what the export waits for when it has stood still for a minute or more.
    pub fn stuck(&self) -> Option<&str> {
        (self.state == ExportState::Running && self.note.starts_with(STILL)).then_some(&self.note)
    }
}

/// Says which export keeps a file to itself, and the way out.
fn taken(j: &ExportJob) -> String {
    let (id, name) = (j.id, &j.name);
    match (j.held, j.state) {
        (Some(Held::New), _) => format!("An export to '{name}' is on the list and not started (job {id}). Start or cancel it first."),
        (Some(Held::Left), _) => format!("An export to '{name}' is paused since the program was closed (job {id}). Resume or cancel it first."),
        (None, ExportState::Paused) => format!("An export to '{name}' is paused (job {id}). Resume or cancel it first."),
        _ => format!("Another export already writes to '{name}' (job {id})."),
    }
}

/// Whether two states of a project show the same film in this sequence.
fn same_film(a: &Project, b: &Project, sequence: Id) -> bool {
    let same = |x: &MediaItem, y: &MediaItem| (x.id, &x.path, x.kind, &x.info, &x.input, x.offset) == (y.id, &y.path, y.kind, &y.info, &y.input, y.offset);
    a.print_of(sequence) == b.print_of(sequence) && a.multicams == b.multicams && a.media.len() == b.media.len() && a.media.iter().zip(&b.media).all(|(x, y)| same(x, y))
}

/// How long an export may stand still.
#[derive(Clone, Copy)]
struct Patience {
    /// Before it says so.
    tell: Duration,
    /// Before the queue gives it up and goes on.
    leave: Duration,
    /// After it was stopped, before the queue goes on without it.
    stop: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Patience { tell: Duration::from_secs(60), leave: Duration::from_secs(600), stop: Duration::from_secs(3) }
    }
}

#[derive(Default)]
struct Flags {
    cancel: AtomicBool,
    pause: AtomicBool,
    /// The queue went on without it.
    left: AtomicBool,
}

impl Flags {
    fn ends(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.left.load(Ordering::Relaxed)
    }
}

/// What an export is asked for beyond its request.
#[derive(Clone, Debug, Default)]
pub struct More {
    /// Make every part again.
    pub fresh: bool,
    /// The agent that asks. Empty for the person.
    pub asked_by: String,
    /// Put it on the list and let it wait for `resume_export`, also after a restart.
    pub held: bool,
}

struct Item {
    job: ExportJob,
    project: Arc<Project>,
    flags: Arc<Flags>,
    parts: Parts,
    /// Parts it had made when it was last let go on.
    before: usize,
    more: More,
    /// What stands on disk about it, with the lock on its folder. None when nothing could be written there.
    kept: Option<(Kept, std::fs::File)>,
    saved: Instant,
}

#[derive(Default)]
struct State {
    next: u64,
    items: Vec<Item>,
    closing: bool,
    /// The exports of the last run are in the list.
    ready: bool,
    /// How many of them could not be read.
    broken: usize,
    keeper: Option<Keeper>,
}

pub struct Queue {
    state: Mutex<State>,
    changed: Condvar,
    core: Weak<Core>,
    patience: Patience,
    /// Where the queue is written down.
    dir: PathBuf,
    /// The kept parts. None writes every film in one piece.
    store: Option<Store>,
}

impl Queue {
    pub(crate) fn start(core: &Arc<Core>, folders: &Folders) -> Arc<Queue> {
        let patience = Patience::default();
        #[cfg(test)]
        let patience = tests::PATIENCE.get().unwrap_or(patience);
        let dir = folders.data.join("exports");
        // Most starts have nothing to come back to.
        let state = State { ready: !dir.is_dir(), ..Default::default() };
        let store = Some(Store::new(folders.cache.join("parts")));
        let q = Arc::new(Queue { state: Mutex::new(state), changed: Condvar::new(), core: Arc::downgrade(core), patience, dir, store });
        let me = q.clone();
        std::thread::Builder::new().name("export".into()).spawn(move || me.run()).expect("starting the export thread");
        q
    }

    pub(crate) fn close(&self) {
        let mut s = self.state.lock();
        s.closing = true;
        for i in &s.items {
            i.flags.cancel.store(true, Ordering::Relaxed);
        }
        let keeper = s.keeper.take();
        drop(s);
        self.changed.notify_all();
        if let Some(k) = keeper {
            k.close();
        }
        // From here on another program may take them.
        self.state.lock().items.iter_mut().for_each(|i| i.kept = None);
    }

    /// The state, once the exports of the last run are in it.
    fn known(&self) -> parking_lot::MutexGuard<'_, State> {
        let mut s = self.state.lock();
        while !s.ready && !s.closing {
            self.changed.wait_for(&mut s, Duration::from_millis(200));
        }
        s
    }

    /// Brings back what the last run left. Nothing begins by itself.
    fn restore(&self) {
        let r = kept::restore(&self.dir);
        let mut s = self.state.lock();
        s.broken = r.broken;
        for f in r.found {
            s.next += 1;
            let k = &f.kept;
            let over = k.state.is_over();
            let held = if over { None } else { Some(if k.held { Held::New } else { Held::Left }) };
            let job = ExportJob {
                id: s.next,
                name: k.request.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                request: k.request.clone(),
                state: if over { k.state } else { ExportState::Paused },
                frame: if k.state == ExportState::Done { k.frames } else { k.frame },
                frames: k.frames,
                speed: 0.0,
                seconds_left: None,
                error: k.error.clone(),
                size_bytes: k.size_bytes,
                note: match held {
                    None => k.note.clone(),
                    Some(Held::New) => NOT_STARTED.into(),
                    Some(Held::Left) => "The program was closed before this export was done. It goes on when you say so.".into(),
                },
                took: k.took,
                held,
            };
            let more = More { fresh: k.fresh, asked_by: k.asked_by.clone(), held: k.held };
            let project = f.project.unwrap_or_else(|| Arc::new(Project::new("")));
            s.items.push(Item { job, project, flags: Arc::default(), parts: k.parts.clone(), before: 0, more, kept: Some((f.kept, f.lock)), saved: Instant::now() });
        }
        s.ready = true;
        drop(s);
        self.changed.notify_all();
    }

    /// Writes down where an export stands. A film comes with it the first time.
    fn keep(&self, s: &mut State, at: usize, film: bool) {
        if s.closing {
            return;
        }
        let i = &mut s.items[at];
        let Some((k, _)) = &mut i.kept else { return };
        k.state = i.job.state;
        k.held = i.job.held == Some(Held::New);
        k.request = i.job.request.clone();
        (k.frame, k.frames, k.parts) = (i.job.frame, i.job.frames, i.parts.clone());
        (k.error, k.size_bytes, k.took) = (i.job.error.clone(), i.job.size_bytes, i.job.took);
        k.note = if i.job.state.is_over() { i.job.note.clone() } else { String::new() };
        i.saved = Instant::now();
        let (k, project) = (k.clone(), film.then(|| i.project.clone()));
        if s.keeper.is_none() {
            s.keeper = Keeper::start(self.dir.clone());
        }
        let Some(keeper) = &s.keeper else { return };
        if k.state == ExportState::Cancelled {
            s.items[at].kept = None;
            s.keeper.iter().for_each(|x| x.remove(k.id.clone()));
        } else {
            keeper.save(k, project);
        }
    }

    pub(crate) fn add(&self, mut request: ExportRequest, project: Arc<Project>, more: More) -> Result<u64, String> {
        let seq = project.sequence(request.sequence).ok_or("That sequence does not exist.")?;
        if request.path.file_name().is_none() {
            return Err("Choose a file name for the export.".into());
        }
        request.path = std::path::absolute(&request.path).map_err(|e| e.to_string())?;
        request.range = Some(stretch(&request, seq).ok_or("There is nothing to export in that range. Add clips or change the marks.")?);
        if request.settings.video.is_none() && request.settings.audio.is_none() {
            return Err("Choose picture, sound or both.".into());
        }
        // Only a file that is there can be one of the project, and asking for each of them can hang on a drive that is gone.
        let target = std::fs::canonicalize(&request.path).ok();
        if target.is_some() && project.media.iter().any(|m| std::fs::canonicalize(&m.path).ok() == target) {
            return Err("That file is used in the project. Choose another name.".into());
        }
        let replaces = request.replaces(&project);
        if !request.overwrite
            && let Some(f) = replaces.first()
        {
            return Err(format!("'{}' already exists. Choose another name or allow overwriting.", f.display()));
        }
        let mut s = self.known();
        if let Some(i) = s.items.iter_mut().find(|i| !i.job.state.is_over() && i.job.request.path == request.path) {
            // The same film asked for again goes on where the closed program left it.
            let same = ExportRequest { overwrite: i.job.request.overwrite, ..request.clone() } == i.job.request && same_film(&i.project, &project, request.sequence);
            if !(same && i.job.held == Some(Held::Left) && !more.fresh && !more.held) {
                return Err(taken(&i.job));
            }
            // Whoever asks now has said yes to what is there now.
            i.job.request.overwrite |= request.overwrite;
            if let Some((k, _)) = &mut i.kept {
                k.replaces.extend(replaces);
            }
            let id = i.job.id;
            drop(s);
            return self.resume(id).map(|_| id);
        }
        s.next += 1;
        let id = s.next;
        let job = ExportJob {
            id,
            name: request.path.file_name().unwrap().to_string_lossy().into_owned(),
            state: if more.held { ExportState::Paused } else { ExportState::Waiting },
            frame: 0,
            frames: out_frames(&request, seq.settings.rate),
            speed: 0.0,
            seconds_left: None,
            error: None,
            size_bytes: 0,
            note: if more.held { NOT_STARTED.into() } else { String::new() },
            took: 0.0,
            held: more.held.then_some(Held::New),
            request,
        };
        let kept = kept::take(&self.dir).map(|(id, lock)| {
            let k = Kept {
                id,
                request: job.request.clone(),
                state: job.state,
                added: kept::now(),
                asked_by: more.asked_by.clone(),
                fresh: more.fresh,
                held: more.held,
                replaces,
                begun: false,
                written: None,
                film: String::new(),
                frame: 0,
                frames: job.frames,
                parts: Parts::default(),
                error: None,
                note: String::new(),
                size_bytes: 0,
                took: 0.0,
            };
            (k, lock)
        });
        s.items.push(Item { job: job.clone(), project, flags: Arc::default(), parts: Parts::default(), before: 0, more, kept, saved: Instant::now() });
        let at = s.items.len() - 1;
        self.keep(&mut s, at, true);
        drop(s);
        self.changed.notify_all();
        self.send(job);
        Ok(id)
    }

    fn send(&self, job: ExportJob) {
        if let Some(c) = self.core.upgrade() {
            c.bus.send(&Event::Export { job });
        }
    }

    pub(crate) fn list(&self) -> Vec<ExportJob> {
        self.known().items.iter().map(|i| i.job.clone()).collect()
    }

    fn parts(&self, id: u64) -> Option<Parts> {
        self.known().items.iter().find(|i| i.job.id == id).map(|i| i.parts.clone())
    }

    /// Lets an export go on that came back from an earlier run, that failed or that was paused.
    fn resume(&self, id: u64) -> Result<(), String> {
        let s = self.known();
        let i = s.items.iter().find(|i| i.job.id == id).ok_or("There is no export with that number.")?;
        if i.job.held.is_none() && i.job.state != ExportState::Failed {
            drop(s);
            self.pause(id, false);
            return Ok(());
        }
        let r = &i.job.request;
        if let Some(o) = s.items.iter().find(|o| o.job.id != id && !o.job.state.is_over() && o.job.request.path == r.path) {
            return Err(taken(&o.job));
        }
        // A yes to writing over files counts for those that were there then, and for what this export wrote itself.
        if let Some((k, _)) = &i.kept
            && let Some(f) = r.replaces(&i.project).into_iter().find(|f| !k.replaces.contains(f) && !(k.begun && (*f != r.path || k.written.is_some() && kept::stamp(f) == k.written)))
        {
            return Err(format!("'{}' is there now and was not when this export was asked for. Move it, or export again and allow overwriting.", f.display()));
        }
        drop(s);
        self.update(id, |i| {
            i.job.held = None;
            i.before = 0;
            i.flags = Arc::default();
            i.job.state = ExportState::Waiting;
            i.job.error = None;
            i.job.note.clear();
        });
        Ok(())
    }

    pub(crate) fn cancel(&self, id: u64) {
        self.update(id, |i| {
            i.flags.cancel.store(true, Ordering::Relaxed);
            if i.job.state == ExportState::Waiting || i.job.held.is_some() {
                i.job.held = None;
                i.job.state = ExportState::Cancelled;
            }
        });
    }

    pub(crate) fn pause(&self, id: u64, paused: bool) {
        if self.known().items.iter().any(|i| i.job.id == id && i.job.held.is_some()) {
            if !paused && let Err(e) = self.resume(id) {
                self.update(id, |i| {
                    i.job.held = None;
                    i.job.state = ExportState::Failed;
                    i.job.error = Some(e);
                });
            }
            return;
        }
        self.update(id, |i| {
            if matches!(i.job.state, ExportState::Running | ExportState::Paused) {
                if !paused && i.job.state == ExportState::Paused {
                    // What was made before the stop is there already.
                    i.before += i.parts.made;
                    i.parts.kept += std::mem::take(&mut i.parts.made);
                }
                i.flags.pause.store(paused, Ordering::Relaxed);
                i.job.state = if paused { ExportState::Paused } else { ExportState::Running };
            }
        });
    }

    /// Forgets the export with this number, or all of them, where they are over.
    pub(crate) fn clear(&self, one: Option<u64>) {
        let mut s = self.known();
        let (over, rest) = std::mem::take(&mut s.items).into_iter().partition(|i: &Item| i.job.state.is_over() && one.is_none_or(|id| i.job.id == id));
        s.items = rest;
        for i in over {
            // The lock goes first, because Windows removes no open file.
            let Some((k, lock)) = i.kept else { continue };
            drop(lock);
            if s.keeper.is_none() {
                s.keeper = Keeper::start(self.dir.clone());
            }
            s.keeper.iter().for_each(|x| x.remove(k.id.clone()));
        }
    }

    fn update(&self, id: u64, f: impl FnOnce(&mut Item)) {
        let mut s = self.state.lock();
        let Some(at) = s.items.iter().position(|i| i.job.id == id) else { return };
        let i = &mut s.items[at];
        let before = (i.job.state, i.parts.made);
        f(i);
        let job = i.job.clone();
        let moved = i.parts.made != before.1 && (before.1 == 0 || i.saved.elapsed() > Duration::from_secs(10));
        if moved || job.state != before.0 {
            self.keep(&mut s, at, false);
        }
        drop(s);
        self.changed.notify_all();
        self.send(job);
    }

    pub(crate) fn wait(&self, id: u64, progress: &dyn Fn(&ExportJob) -> bool) -> Option<ExportJob> {
        loop {
            let job = {
                let mut s = self.state.lock();
                let find = |s: &State| s.items.iter().find(|i| i.job.id == id).map(|i| i.job.clone());
                let job = find(&s)?;
                if !job.state.is_over() {
                    self.changed.wait_for(&mut s, Duration::from_millis(200));
                }
                find(&s)?
            };
            if !progress(&job) {
                self.cancel(id);
            }
            if job.state.is_over() {
                return Some(job);
            }
        }
    }

    fn run(self: Arc<Self>) {
        if !self.state.lock().ready {
            self.restore();
        }
        loop {
            let (job, more, again, project, flags) = {
                let mut s = self.state.lock();
                loop {
                    if s.closing {
                        return;
                    }
                    if let Some(at) = s.items.iter().position(|i| i.job.state == ExportState::Waiting) {
                        let i = &mut s.items[at];
                        i.job.state = ExportState::Running;
                        if let Some((k, _)) = &mut i.kept {
                            k.begun = true;
                        }
                        let (job, mut more, project, flags) = (i.job.clone(), i.more.clone(), i.project.clone(), i.flags.clone());
                        // An export that goes on has thrown the old parts away already. Those that are there are its own.
                        more.fresh &= i.parts.kept + i.parts.made == 0;
                        self.keep(&mut s, at, false);
                        let r = &job.request;
                        let again = s.items.iter().any(|o| o.job.state == ExportState::Done && o.job.request.path == r.path && o.job.request.sequence == r.sequence);
                        break (job, more, again, project, flags);
                    }
                    self.changed.wait(&mut s);
                }
            };
            self.send(job.clone());
            let Some(core) = self.core.upgrade() else { return };
            // The film gets readers and a memory of its own, so one that hangs holds up nothing else.
            core.exact.clear();
            core.cache.rest();
            let watch = Watch::new(project.clone(), job.request.sequence, core.cache.clone());
            core.exporting.fetch_add(1, Ordering::Relaxed);
            drop(core);
            let began = Instant::now();
            let (tx, rx) = channel();
            let (me, seen, stop, asked) = (self.clone(), watch.clone(), flags.clone(), job.clone());
            // A read that never returns cannot be ended, only left behind. That is why the work has a thread of its own.
            let started = std::thread::Builder::new().name("film".into()).spawn(move || {
                let result = me.write(&asked, &more, again, project, &seen, &stop);
                let _ = tx.send(result);
                drop(seen);
                vv_frame::free_buffers();
            });
            let result = match started {
                Ok(_) => self.guard(&job, &watch, &flags, &rx),
                Err(e) => Err(format!("Could not start the export: {e}")),
            };
            if let Some(core) = self.core.upgrade() {
                core.exporting.fetch_sub(1, Ordering::Relaxed);
            }
            self.update(job.id, |i| {
                i.job.took = began.elapsed().as_secs_f64();
                i.job.seconds_left = None;
                match result {
                    Ok((note, bytes)) => {
                        i.job.state = ExportState::Done;
                        i.job.frame = i.job.frames;
                        i.job.note = note;
                        i.job.size_bytes = bytes;
                    }
                    Err(_) if flags.cancel.load(Ordering::Relaxed) => i.job.state = ExportState::Cancelled,
                    Err(e) => {
                        i.job.state = ExportState::Failed;
                        i.job.error = Some(e);
                    }
                }
            });
        }
    }

    /// Waits for a film. When nothing moves it says so, and it goes on without a film that was stopped or never moves again.
    fn guard(&self, job: &ExportJob, watch: &Watch, flags: &Flags, done: &Receiver<Done>) -> Done {
        let (mut told, mut stopped, mut before) = (0, None, String::new());
        loop {
            match done.recv_timeout(Duration::from_millis(100)) {
                Ok(r) => return r,
                Err(RecvTimeoutError::Disconnected) => return Err("Something went wrong inside the app.".into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if flags.cancel.load(Ordering::Relaxed) {
                if stopped.get_or_insert_with(Instant::now).elapsed() > self.patience.stop {
                    watch.leave();
                    return Err("Cancelled".into());
                }
                continue;
            }
            if flags.pause.load(Ordering::Relaxed) {
                watch.moved();
            }
            let still = watch.moved.lock().elapsed();
            if still > self.patience.leave {
                flags.left.store(true, Ordering::Relaxed);
                watch.leave();
                return Err(watch.given_up(still));
            }
            let times = (still.as_secs_f64() / self.patience.tell.as_secs_f64()) as u32;
            if times != told {
                told = times;
                let still = (times > 0).then(|| watch.stands_still(self.patience.tell * times));
                self.update(job.id, |i| {
                    let said = i.job.note.starts_with(STILL);
                    match still {
                        Some(now) => {
                            let last = std::mem::replace(&mut i.job.note, now);
                            if !said {
                                before = last;
                            }
                        }
                        None if said => i.job.note = std::mem::take(&mut before),
                        None => {}
                    }
                });
            }
        }
    }

    /// Changes a job from the thread that makes its film, which may have been left behind.
    fn report(&self, id: u64, f: impl FnOnce(&mut ExportJob)) {
        self.update(id, |i| {
            if !i.job.state.is_over() {
                f(&mut i.job);
            }
        });
    }

    /// The film has its name now, but what is still to be measured takes a while. If the program ends meanwhile, this export
    /// knows its own file again and may write it once more.
    fn wrote(&self, job: &ExportJob) {
        let stamp = kept::stamp(&job.request.path);
        let mut s = self.state.lock();
        let Some(at) = s.items.iter().position(|i| i.job.id == job.id) else { return };
        if let Some((k, _)) = &mut s.items[at].kept {
            k.written = stamp;
        }
        self.keep(&mut s, at, false);
    }

    /// Returns what the user should know about the finished film, if anything, and its size.
    fn write(&self, job: &ExportJob, more: &More, again: bool, project: Arc<Project>, watch: &Arc<Watch>, flags: &Flags) -> Done {
        let r = &job.request;
        if let Some(d) = r.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("Could not create the folder '{}': {e}", d.display()))?;
        }
        let project = prepare(&project, r);
        for ext in &r.caption_files {
            write_captions(&project, r.sequence, &r.path, ext)?;
        }
        let mut note = String::new();
        let all = std::thread::available_parallelism().map_or(2, |n| n.get());
        let hands = || if self.core.upgrade().is_some_and(|c| c.plays()) { all.div_ceil(2) } else { all };
        if r.settings.audio.is_some_and(|a| r.loudness.is_some() || loses(a)) {
            self.report(job.id, |j| j.note = "Measuring loudness".into());
        }
        let gain = match r.loudness.filter(|_| r.settings.audio.is_some()) {
            Some(target) => {
                let ceiling = if r.settings.audio.is_some_and(loses) { FIRST_CEILING } else { PEAK };
                let (gain, got) = settle(watch, &project, r, flags, &hands, loudness_gain(watch, &project, r, target, ceiling, flags, &hands)?)?;
                if (got - target).abs() > 0.5 {
                    note = format!("The sound reached {got:.1} LUFS, not {target:.1}. It is very quiet, or has sharp peaks. A compressor on the master helps.");
                }
                gain
            }
            None => settle(watch, &project, r, flags, &hands, (Gain::none(), 0.0))?.0,
        };
        self.report(job.id, |j| j.note = "Rendering".into());
        // The encoder gives the film its name when it is whole, so a stopped export never leaves a broken one.
        let tell = |t: Told| {
            self.update(job.id, |i| {
                if i.job.state.is_over() {
                    return;
                }
                (i.job.frame, i.job.speed, i.job.seconds_left, i.job.size_bytes) = (t.frame, t.speed, t.left, t.bytes);
                if let Some(n) = t.note
                    && !i.job.note.starts_with(STILL)
                {
                    i.job.note = n;
                }
                if let Some(mut p) = t.parts {
                    let n = i.before.min(p.made);
                    (p.kept, p.made) = (p.kept + n, p.made - n);
                    i.parts = p;
                }
            });
        };
        let s = project.sequence(r.sequence).ok_or("That sequence does not exist.")?;
        let film = Filming { watch, project: &project, r, shape: Shape::of(s, r), flags, tell: &tell, told: Mutex::new(Instant::now() - Duration::from_secs(1)) };
        let store = self.store.as_ref();
        let told = match store {
            Some(store) => film.in_parts(gain, store, more.fresh, again)?,
            None => None,
        };
        match told {
            Some(n) if n.is_empty() => {}
            Some(n) => note = format!("{n} {note}").trim_end().into(),
            None => film.in_one_piece(gain)?,
        }
        self.wrote(job);
        if r.settings.audio.is_some_and(loses)
            && let Some(l) = measured(&r.path, s.settings.sample_rate, watch, flags).filter(|l| l.true_peak > PEAK + 0.05)
        {
            note = format!("{note} The peaks reach {:.1} dBTP once the sound is encoded. Another format or sound bit rate can help.", l.true_peak).trim_start().into();
        }
        if let Some(left_out) = watch.left_out() {
            note = format!("{left_out} {note}").trim_end().into();
        }
        Ok((note, std::fs::metadata(&r.path).map_or(0, |m| m.len())))
    }
}

type Done = Result<(String, u64), String>;

/// A step of an export that has begun and not ended.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// Drawing a frame of the sequence.
    Draw(i64),
    /// Mixing the sound of a frame of the sequence.
    Mix(i64),
    Read(Id),
    Write,
}

/// Follows what an export does, so that one that stands still can say where. It hands out its pictures and sounds.
struct Watch {
    project: Arc<Project>,
    sequence: Id,
    view: View,
    sound: Sound,
    /// Knows the camera paths.
    shared: Arc<MediaCache>,
    moved: Mutex<Instant>,
    steps: Mutex<(u64, Vec<(u64, Step)>)>,
    /// The unfinished film.
    part: Mutex<Option<PathBuf>>,
    /// Media that could not be read.
    missed: Mutex<BTreeSet<Id>>,
}

struct Doing<'a> {
    watch: &'a Watch,
    number: u64,
}

impl Drop for Doing<'_> {
    fn drop(&mut self) {
        let mut s = self.watch.steps.lock();
        let Some(i) = s.1.iter().position(|x| x.0 == self.number) else { return };
        s.1.remove(i);
        self.watch.moved();
    }
}

impl Watch {
    fn new(project: Arc<Project>, sequence: Id, shared: Arc<MediaCache>) -> Arc<Watch> {
        // An export hardly comes back to a picture. A dozen in the size of the film are enough for every layer of a few frames.
        let size = project.sequence(sequence).map_or(1920 * 1080, |s| s.settings.width as usize * s.settings.height as usize);
        let cache = shared.beside((size * 16 * 12).clamp(128 << 20, crate::cache::memory().max(128 << 20)), 0);
        Arc::new(Watch {
            project,
            sequence,
            view: View { cache: cache.clone(), exact: true },
            sound: Sound(cache),
            shared,
            moved: Mutex::new(Instant::now()),
            steps: Mutex::default(),
            part: Mutex::default(),
            missed: Mutex::default(),
        })
    }

    fn moved(&self) {
        *self.moved.lock() = Instant::now();
    }

    fn begin(&self, step: Step) -> Doing<'_> {
        let mut s = self.steps.lock();
        s.0 += 1;
        let number = s.0;
        s.1.push((number, step));
        Doing { watch: self, number }
    }

    /// The film is stopped while its thread still waits for something. The thread cleans up when it wakes, which may be never.
    fn leave(&self) {
        if let Some(part) = self.part.lock().take() {
            let _ = std::thread::Builder::new().name("remove".into()).spawn(move || std::fs::remove_file(part));
        }
    }

    /// What is waited for: a file or the clip on screen, and the time in the film.
    fn place(&self) -> String {
        let steps: Vec<Step> = self.steps.lock().1.iter().map(|s| s.1).collect();
        let Some(s) = self.project.sequence(self.sequence) else { return String::new() };
        let mut frames: Vec<i64> = steps.iter().filter_map(|s| if let Step::Draw(f) | Step::Mix(f) = s { Some(*f) } else { None }).collect();
        frames.sort();
        let clips = || s.tracks.iter().rev().flat_map(|t| t.clips.iter());
        let time = |f: i64| s.settings.rate.timecode(f);
        if let Some(media) = steps.iter().find_map(|s| if let Step::Read(m) = s { Some(*m) } else { None }) {
            // Sound is read in stretches, so the clip may begin a little after the frame.
            let from = frames.first().copied().unwrap_or(0);
            let uses = clips().filter(|c| c.end() > from && matches!(c.content, Content::Media { media: m } if m == media)).min_by_key(|c| c.start);
            let name = || self.project.media(media).map(|m| m.name.clone()).unwrap_or_default();
            let (name, frame) = uses.map_or_else(|| (name(), from), |c| (c.name.clone(), c.start.max(from)));
            return format!("It waits for the file of '{name}' at {}.", time(frame));
        }
        match frames.first() {
            Some(f) => match clips().find(|c| c.start <= *f && *f < c.end() && c.enabled) {
                Some(c) => format!("It works on '{}' at {}.", c.name, time(*f)),
                None => format!("It works at {}.", time(*f)),
            },
            None if steps.contains(&Step::Write) => "It waits for the drive the film is written to.".into(),
            None => String::new(),
        }
    }

    /// What the person should know about a film that was made without some of its files.
    fn left_out(&self) -> Option<String> {
        let missed = self.missed.lock();
        let first = self.project.media(*missed.first()?).map(|m| m.name.clone()).unwrap_or_default();
        Some(match missed.len() - 1 {
            0 => format!("The file of '{first}' could not be read, so it is missing in the film."),
            n => format!("The files of '{first}' and {n} more could not be read, so they are missing in the film."),
        })
    }

    fn stands_still(&self, long: Duration) -> String {
        format!("{STILL}{}. {} You can wait or stop it.", span(long), self.place()).replace("  ", " ")
    }

    fn given_up(&self, long: Duration) -> String {
        format!("Given up after {} without progress. {} Check that the drive is connected, then export again.", span(long), self.place()).replace("  ", " ")
    }
}

fn span(d: Duration) -> String {
    match d.as_secs() / 60 {
        0 => format!("{} seconds", d.as_secs()),
        1 => "a minute".into(),
        n => format!("{n} minutes"),
    }
}

impl Sources for Watch {
    fn picture(&self, media: &MediaItem, seconds: f64, max: (usize, usize), mode: ColorMode) -> Option<Arc<Frame>> {
        let _doing = self.begin(Step::Read(media.id));
        #[cfg(test)]
        tests::hold(&media.path);
        let picture = self.view.picture(media, seconds, max, mode);
        if picture.is_none() && media.kind != vv_core::MediaKind::Audio {
            self.missed.lock().insert(media.id);
        }
        picture
    }

    fn lut(&self, path: &str) -> Option<Arc<Lut>> {
        self.view.lut(path)
    }

    fn subject(&self, media: &MediaItem, seconds: f64, max: (usize, usize)) -> Option<Arc<Frame>> {
        let _doing = self.begin(Step::Read(media.id));
        self.view.subject(media, seconds, max)
    }

    fn spectrum(&self, project: &Project, sequence: Id, seconds: f64, bands: usize) -> Vec<f32> {
        self.view.spectrum(project, sequence, seconds, bands)
    }

    fn stabilization(&self, media: &MediaItem) -> Option<Arc<CameraPath>> {
        self.shared.camera_path(Path::new(&media.path))
    }
}

/// The sound of a film, read under watch.
struct Heard(Arc<Watch>);

impl SoundSource for Heard {
    fn read(&self, media: &MediaItem, start: i64, rate: u32, out: &mut [f32]) {
        let _doing = self.0.begin(Step::Read(media.id));
        #[cfg(test)]
        tests::hold(&media.path);
        if !self.0.view.cache.exists(Path::new(&media.path)) {
            self.0.missed.lock().insert(media.id);
        }
        self.0.sound.read(media, start, rate, out);
    }
}

/// The named markers of a range as chapters, in seconds from its start.
pub fn chapters(s: &Sequence, [from, to]: [i64; 2]) -> Vec<(f64, String)> {
    let mut v: Vec<_> = s.markers.iter().filter(|m| (from..to).contains(&m.frame) && !m.name.trim().is_empty()).collect();
    v.sort_by_key(|m| m.frame);
    v.into_iter().map(|m| (s.settings.rate.seconds(m.frame - from), m.name.clone())).collect()
}

fn out_frames(r: &ExportRequest, rate: vv_core::Rate) -> i64 {
    let [a, b] = r.range.unwrap_or_default();
    match r.settings.rate.filter(|x| *x != rate) {
        Some(out) => (out.frames(rate.seconds(b - a))).max(1),
        None => b - a,
    }
}

/// The project as the film shows it: its colour mode, and captions only when asked.
fn prepare(project: &Arc<Project>, r: &ExportRequest) -> Arc<Project> {
    let Some(s) = project.sequence(r.sequence) else { return project.clone() };
    let convert = s.settings.color == ColorMode::Rec709 && r.settings.color != ColorMode::Rec709;
    let hide = !r.burn_captions && s.tracks.iter().any(|t| t.kind == TrackKind::Caption && !t.hidden);
    if !convert && !hide {
        return project.clone();
    }
    let mut p = (**project).clone();
    if let Some(s) = p.sequences.iter_mut().find(|s| s.id == r.sequence) {
        let s = Arc::make_mut(s);
        if convert {
            s.settings.color = r.settings.color;
        }
        if hide {
            for t in s.tracks.iter_mut().filter(|t| t.kind == TrackKind::Caption) {
                Arc::make_mut(t).hidden = true;
            }
        }
    }
    Arc::new(p)
}

fn write_captions(project: &Project, sequence: Id, path: &Path, ext: &str) -> Result<(), String> {
    let s = project.sequence(sequence).ok_or("That sequence does not exist.")?;
    for (i, t) in caption_tracks(s).enumerate() {
        let text = vv_interchange::write_captions(project, sequence, t.id, ext).map_err(|e| e.to_string())?;
        let name = caption_file(path, ext, i);
        vv_core::persist::write_atomic(&name, text.as_bytes()).map_err(|e| format!("Could not write '{}': {e}", name.display()))?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Gain {
    level: f32,
    /// Hold true peaks under this level, in dB.
    ceiling: Option<f64>,
}

impl Gain {
    fn none() -> Self {
        Gain { level: 1.0, ceiling: None }
    }
}

fn factor(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

/// Highest true peak of a finished film, in dBTP. Players and platforms ask for it.
const PEAK: f64 = -1.0;

/// Where peaks are held at first when the encoder throws sound away. They grow on their way through it.
const FIRST_CEILING: f64 = -2.5;

/// A ceiling is not lowered under this.
const LOWEST_CEILING: f64 = -4.5;

/// Whether what comes out of this codec is not what went in.
fn loses(codec: AudioCodec) -> bool {
    !matches!(codec, AudioCodec::Flac | AudioCodec::Pcm16 | AudioCodec::Pcm24)
}

/// Sound as it goes to the encoder: with its gain, and held under its ceiling or folded where it is over full scale.
struct Finish {
    gain: Gain,
    ceiling: Option<Ceiling>,
    /// Without a ceiling the mix may go over full scale.
    guard: Guard,
}

impl Finish {
    fn new(gain: Gain, rate: u32) -> Finish {
        Finish { gain, ceiling: gain.ceiling.map(|c| Ceiling::new(c, rate)), guard: Guard::new() }
    }

    fn run(&mut self, b: &mut Vec<f32>) {
        for x in b.iter_mut() {
            *x *= self.gain.level;
        }
        match &mut self.ceiling {
            Some(c) => c.run(b),
            None => {
                self.guard.apply(b);
            }
        }
    }
}

/// Lowers the ceiling until the coded sound keeps under [`PEAK`]. How much an encoder adds depends on the sound, so the sound
/// goes through it once, is read back and measured. `now` is the gain with the loudness it gives.
fn settle(watch: &Arc<Watch>, project: &Project, r: &ExportRequest, flags: &Flags, hands: &(dyn Fn() -> usize + Sync), mut now: (Gain, f64)) -> Result<(Gain, f64), String> {
    if !r.settings.audio.is_some_and(loses) {
        return Ok(now);
    }
    // The noise that some encoders leave to the player differs a little from one reading to the next.
    let holds = |peak: f64| peak <= PEAK - 0.02;
    // Without room for the trial the film is still made, with the ceiling it has.
    let Some((mut sent, mut came)) = coded(watch, project, r, now.0, flags, hands)? else { return Ok(now) };
    let whole = came.integrated;
    let mut best = (came.true_peak, now);
    for _ in 0..3 {
        // Encoders can burst on noise whatever its level. A film is not made much quieter for that.
        let had = now.0.ceiling.unwrap_or(0.0);
        if holds(came.true_peak) || had <= LOWEST_CEILING {
            break;
        }
        let high = sent.min(had);
        now.0.ceiling = Some((high - (came.true_peak - PEAK) - 0.15).max(LOWEST_CEILING));
        let Some(next) = coded(watch, project, r, now.0, flags, hands)? else { break };
        (sent, came) = next;
        // The first guess can go lower than it must. One step back up, and what holds is taken.
        let room = PEAK - came.true_peak;
        if room > 0.5 {
            let up = Gain { ceiling: now.0.ceiling.map(|c| (c + (room - 0.2) * 0.8).min(high - 0.1)), ..now.0 };
            if let Some((_, l)) = coded(watch, project, r, up, flags, hands)?.filter(|t| holds(t.1.true_peak)) {
                (now.0, came) = (up, l);
            }
        }
        if came.true_peak < best.0 {
            best = (came.true_peak, (now.0, now.1 + came.integrated - whole));
        }
    }
    Ok(best.1)
}

/// A file that goes when it is no longer used.
struct Trial(PathBuf);

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The true peak of the film's sound before the encoder, and how it measures behind it. None when the trial could not be written.
fn coded(watch: &Arc<Watch>, project: &Project, r: &ExportRequest, gain: Gain, flags: &Flags, hands: &(dyn Fn() -> usize + Sync)) -> Result<Option<(f64, Loudness)>, String> {
    static N: AtomicU64 = AtomicU64::new(0);
    let s = project.sequence(r.sequence).ok_or("That sequence does not exist.")?;
    let rate = s.settings.sample_rate;
    let [a, b] = r.range.unwrap_or_default();
    let total = s.settings.rate.sample(b, rate) - s.settings.rate.sample(a, rate);
    if total <= 0 {
        return Ok(None);
    }
    let trial = Trial(std::env::temp_dir().join(format!("vouy-video-sound-{}-{}.mka", std::process::id(), N.fetch_add(1, Ordering::Relaxed))));
    let settings = ExportSettings { video: None, metadata: vec![], chapters: vec![], ..r.settings.clone() };
    let Ok(mut enc) = Encoder::create(&trial.0, &settings, 16, 16, s.settings.rate, rate) else { return Ok(None) };
    let (mut finish, mut before, mut left, mut wrote) = (Finish::new(gain, rate), Meter::new(rate), total * 2, true);
    let mut put = |b: &mut Vec<f32>| {
        finish.run(b);
        b.truncate(left.max(0) as usize);
        left -= b.len() as i64;
        before.push(b);
        let _doing = watch.begin(Step::Write);
        wrote = wrote && enc.audio(b).is_ok();
    };
    hear(watch, project, r, flags, hands, &mut |b| put(&mut b.to_vec()))?;
    // The limiter is a little behind.
    put(&mut vec![0.0; rate as usize / 5 * 2]);
    if !wrote || enc.finish().is_err() {
        return Ok(None);
    }
    // Lets the last samples through the peak filter.
    before.push(&[0.0; 256]);
    let after = measured(&trial.0, rate, watch, flags);
    if flags.ends() {
        return Err("Cancelled".into());
    }
    Ok(after.map(|l| (before.result().true_peak, l)))
}

/// How the sound of a finished file measures.
fn measured(path: &Path, rate: u32, watch: &Arc<Watch>, flags: &Flags) -> Option<Loudness> {
    let mut reader = AudioReader::open(path, rate).ok()?;
    let (mut meter, mut at) = (Meter::new(rate), 0);
    let mut buf = vec![0.0; 65536 * 2];
    while at < reader.len() {
        if flags.ends() {
            return None;
        }
        let _doing = watch.begin(Step::Write);
        let n = (reader.len() - at).min(65536) as usize;
        reader.read(at, &mut buf[..n * 2]).ok()?;
        meter.push(&buf[..n * 2]);
        at += n as i64;
    }
    meter.push(&[0.0; 256]);
    Some(meter.result())
}

/// Mixes the sound of the film on several threads and hands it over in order.
fn hear(watch: &Arc<Watch>, project: &Project, r: &ExportRequest, flags: &Flags, hands: &(dyn Fn() -> usize + Sync), each: &mut dyn FnMut(&[f32])) -> Result<(), String> {
    let s = project.sequence(r.sequence).ok_or("That sequence does not exist.")?;
    let rate = s.settings.sample_rate;
    let [a, b] = r.range.unwrap_or_default();
    let (start, end) = (s.settings.rate.sample(a, rate), s.settings.rate.sample(b, rate));
    let source: Arc<dyn SoundSource> = Arc::new(Heard(watch.clone()));
    let mix = |mixer: &mut Mixer, at: i64, out: &mut [f32]| {
        let _doing = watch.begin(Step::Mix(s.settings.rate.frames_floor(at as f64 / rate as f64)));
        mixer.render(project, r.sequence, at, out);
        !flags.ends()
    };
    let whole = vv_audio::whole::hear_with(project, r.sequence, start..end, hands, &source, &mix, &mut |b| {
        each(b);
        true
    });
    if whole { Ok(()) } else { Err("Cancelled".into()) }
}

/// The gain that brings the film to its target with its peaks under a ceiling, and the loudness it reaches.
fn loudness_gain(watch: &Arc<Watch>, project: &Project, r: &ExportRequest, target: f64, ceiling: f64, flags: &Flags, hands: &(dyn Fn() -> usize + Sync)) -> Result<(Gain, f64), String> {
    let s = project.sequence(r.sequence).ok_or("That sequence does not exist.")?;
    let rate = s.settings.sample_rate;
    let hear = |each: &mut dyn FnMut(&[f32])| hear(watch, project, r, flags, hands, each);
    let mut meter = Meter::new(rate);
    hear(&mut |b| meter.push(b))?;
    let m = meter.result();
    if !m.integrated.is_finite() || m.integrated <= -69.0 {
        // Silence has no loudness to bring anywhere.
        return Ok((Gain::none(), target));
    }
    let db = (target - m.integrated).clamp(-40.0, 30.0);
    if m.true_peak + db <= ceiling {
        return Ok((Gain { level: factor(db), ceiling: None }, m.integrated + db));
    }
    // The limiter takes loudness away again. Several gains are tried at once, and the right one lies between two of them.
    // Sound with sharp peaks over a quiet rest needs the second row.
    let mut found: Vec<(f64, f64)> = vec![];
    for more in [[0.0, 1.0, 2.0, 3.5, 5.0, 7.0], [9.0, 11.0, 13.5, 16.0, 19.0, 22.0]] {
        let mut tries: Vec<_> = more.iter().map(|more| (factor(db + more), Ceiling::new(ceiling, rate), Meter::new(rate))).collect();
        hear(&mut |b| {
            tries.par_iter_mut().for_each(|(level, limiter, meter)| {
                let mut b: Vec<f32> = b.iter().map(|x| x * *level).collect();
                limiter.run(&mut b);
                meter.push(&b);
            })
        })?;
        found.extend(more.iter().zip(&tries).map(|(more, t)| (*more, t.2.result().integrated)));
        if found.last().is_some_and(|f| f.1 >= target) {
            break;
        }
    }
    let (more, got) = meeting(&found, target);
    Ok((Gain { level: factor(db + more), ceiling: Some(ceiling) }, got))
}

/// Takes gains with the loudness they gave, and finds the gain between two of them that meets the target. When none does,
/// more gain only squashes the sound, so it is the least that comes close to the loudest.
fn meeting(tries: &[(f64, f64)], target: f64) -> (f64, f64) {
    let Some(i) = tries.iter().position(|t| t.1 >= target) else {
        let best = tries.iter().fold(f64::MIN, |m, t| m.max(t.1));
        return tries.iter().copied().find(|t| t.1 >= best - 0.5).unwrap_or((0.0, target));
    };
    if i == 0 {
        return tries[0];
    }
    let (a, b) = (tries[i - 1], tries[i]);
    (a.0 + (b.0 - a.0) * ((target - a.1) / (b.1 - a.1).max(1e-6)).clamp(0.0, 1.0), target)
}

/// The true peak limiter at the end of the mix. It leaves out its own delay, so that sound and picture stay together.
struct Ceiling {
    limiter: Box<dyn Processor>,
    params: ParamMap,
    skip: usize,
}

impl Ceiling {
    fn new(db: f64, rate: u32) -> Self {
        let params: ParamMap = [("ceiling".to_string(), db.into())].into();
        let effect = Effect { id: 0, kind: "limiter".into(), enabled: true, params: params.clone(), masks: vec![] };
        let limiter = vv_audio::effects::create(&effect, rate).expect("the limiter is built in");
        Ceiling { skip: limiter.latency() * 2, limiter, params }
    }

    fn run(&mut self, block: &mut Vec<f32>) {
        self.limiter.process(block, None, &self.params, 0.0, 30.0);
        let n = self.skip.min(block.len());
        self.skip -= n;
        block.drain(..n);
    }
}

struct Mix {
    mixer: Mixer,
    finish: Finish,
    /// Next sample to mix.
    at: i64,
    ready: Vec<f32>,
}

impl Mix {
    /// Stereo sound of the next `n` samples, after gain.
    fn take(&mut self, project: &Project, sequence: Id, n: usize) -> Vec<f32> {
        while self.ready.len() < n * 2 {
            let mut b = vec![0.0; (n * 2 - self.ready.len()).max(2048)];
            self.mixer.render(project, sequence, self.at, &mut b);
            self.at += b.len() as i64 / 2;
            self.finish.run(&mut b);
            self.ready.extend(b);
        }
        self.ready.drain(..n * 2).collect()
    }
}

/// Fits a rendered picture into the output size with the background around it.
fn place(f: Frame, w: usize, h: usize, background: [f32; 4]) -> Frame {
    if f.size() == (w, h) {
        return f;
    }
    if f.width().abs_diff(w) <= 2 && f.height().abs_diff(h) <= 2 {
        return f.resized(w, h);
    }
    let mut out = Frame::filled(w, h, background);
    let (x0, y0) = (w.saturating_sub(f.width()) / 2, h.saturating_sub(f.height()) / 2);
    for y in 0..f.height().min(h) {
        let n = f.width().min(w);
        out.pixels_mut()[(y + y0) * w + x0..][..n].copy_from_slice(&f.row(y)[..n]);
    }
    out
}

/// Size, rate and place of a film.
struct Shape {
    w: u32,
    h: u32,
    rate: Rate,
    /// Of the sequence.
    own: Rate,
    sample_rate: u32,
    frames: i64,
    /// First frame of the sequence.
    first: i64,
    /// Samples of sound.
    total: i64,
    background: [f32; 4],
    options: Options,
}

impl Shape {
    fn of(s: &Sequence, r: &ExportRequest) -> Shape {
        let set = &r.settings;
        let (sw, sh) = (s.settings.width, s.settings.height);
        let (mut w, mut h) = match (set.width, set.height) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, (w as f64 * sh as f64 / sw as f64).round() as u32),
            (None, Some(h)) => ((h as f64 * sw as f64 / sh as f64).round() as u32, h),
            (None, None) => (sw, sh),
        };
        if !matches!(set.video, Some(VideoCodec::Png | VideoCodec::Gif | VideoCodec::Ffv1)) {
            (w, h) = (w.max(2) & !1, h.max(2) & !1);
        }
        let own = s.settings.rate;
        let [first, end] = r.range.unwrap_or_default();
        let sample_rate = s.settings.sample_rate;
        Shape {
            w,
            h,
            rate: set.rate.unwrap_or(own),
            own,
            sample_rate,
            frames: out_frames(r, own),
            first,
            total: (own.seconds(end - first) * sample_rate as f64).round() as i64,
            background: if set.keep_alpha { [0.0; 4] } else { vv_core::value::parse_color(&s.settings.background).map_or([0.0, 0.0, 0.0, 1.0], |c| [c[0], c[1], c[2], 1.0]) },
            options: Options {
                scale: (w as f32 / sw as f32).min(h as f32 / sh as f32),
                draft: false,
                transparent: set.keep_alpha,
                sdr_preview: set.color == ColorMode::Rec709 && s.settings.color != ColorMode::Rec709,
            },
        }
    }

    /// The sample where picture `at` begins.
    fn sample(&self, at: i64) -> i64 {
        ((self.rate.seconds(at) * self.sample_rate as f64).round() as i64).min(self.total)
    }
}

/// How far a film is.
#[derive(Default)]
struct Told {
    frame: i64,
    /// Pictures per second.
    speed: f64,
    left: Option<f64>,
    bytes: u64,
    note: Option<String>,
    parts: Option<Parts>,
}

/// Everything the work on one film needs.
struct Filming<'a> {
    watch: &'a Arc<Watch>,
    project: &'a Arc<Project>,
    r: &'a ExportRequest,
    shape: Shape,
    flags: &'a Flags,
    tell: &'a (dyn Fn(Told) + Sync),
    told: Mutex<Instant>,
}

/// The sound of a film on its way into the file.
struct Score {
    mix: Mix,
    sent: i64,
}

/// Why a film cannot be put together from its parts.
enum Apart {
    /// Some parts are damaged.
    Broken,
    /// They do not fit.
    Whole(&'static str),
    Stop(String),
}

impl From<String> for Apart {
    fn from(e: String) -> Self {
        Apart::Stop(e)
    }
}

const TOO_FULL: &str = "Written in one piece, because the drive has no room for parts.";
const NO_FIT: &str = "Written in one piece, because this format cannot be joined.";

impl Filming<'_> {
    fn hold(&self) -> Result<(), String> {
        while self.flags.pause.load(Ordering::Relaxed) && !self.flags.ends() {
            std::thread::sleep(Duration::from_millis(50));
        }
        if self.flags.ends() { Err("Cancelled".into()) } else { Ok(()) }
    }

    fn tell(&self, t: impl FnOnce() -> Told) {
        let mut last = self.told.lock();
        if last.elapsed() > Duration::from_millis(150) {
            *last = Instant::now();
            (self.tell)(t());
        }
    }

    fn encoder(&self) -> Result<Encoder, String> {
        let (r, s) = (self.r, &self.shape);
        let _doing = self.watch.begin(Step::Write);
        let enc = Encoder::create(&r.path, &r.settings, s.w, s.h, s.rate, s.sample_rate).map_err(|e| e.to_string())?;
        *self.watch.part.lock() = enc.unfinished().map(Path::to_path_buf);
        Ok(enc)
    }

    fn score(&self, gain: Gain) -> Score {
        let (s, rate) = (&self.shape, self.shape.sample_rate);
        let mixer = Mixer::new(Arc::new(Heard(self.watch.clone())));
        Score { mix: Mix { mixer, finish: Finish::new(gain, rate), at: s.own.sample(s.first, rate), ready: vec![] }, sent: 0 }
    }

    /// Writes the sound up to a sample.
    fn sound(&self, enc: &mut Encoder, score: &mut Score, until: i64) -> Result<(), String> {
        if self.r.settings.audio.is_some() && until > score.sent {
            let doing = self.watch.begin(Step::Mix(self.shape.first + self.shape.own.frames_floor(score.sent as f64 / self.shape.sample_rate as f64)));
            let data = score.mix.take(self.project, self.r.sequence, (until - score.sent) as usize);
            drop(doing);
            let _doing = self.watch.begin(Step::Write);
            enc.audio(&data).map_err(|e| e.to_string())?;
            score.sent = until;
        }
        Ok(())
    }

    /// Draws pictures of the film, given by their numbers, and hands them over in that order with their places in the list.
    /// `each` gets None when the work was stopped, and lets go of its files then: this waits for pictures that may never come.
    fn draw(&self, list: &[i64], each: &mut dyn FnMut(Option<(usize, Frame)>) -> Result<(), String>) -> Result<(), String> {
        let (watch, r, shape, count) = (self.watch, self.r, &self.shape, list.len() as i64);
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 6) / 2 + 1;
        let ahead = workers as i64 * 3;
        let renderer = Renderer::with_memory(watch.clone(), crate::cache::memory() / 4);
        let next = AtomicI64::new(0);
        let written = AtomicI64::new(0);
        let stop = AtomicBool::new(false);
        let room = (Mutex::new(()), Condvar::new());
        std::thread::scope(|scope| {
            let (tx, rx) = channel::<(i64, Frame)>();
            for _ in 0..workers {
                let tx = tx.clone();
                let (next, written, stop, room, renderer) = (&next, &written, &stop, &room, &renderer);
                scope.spawn(move || {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= count {
                            return;
                        }
                        let mut g = room.0.lock();
                        while i - written.load(Ordering::Relaxed) > ahead && !stop.load(Ordering::Relaxed) {
                            room.1.wait_for(&mut g, Duration::from_millis(100));
                        }
                        drop(g);
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let at = crate::parts::plan::shows(r, shape.own, shape.rate, list[i as usize]);
                        let doing = watch.begin(Step::Draw(at));
                        let f = renderer.render(self.project, r.sequence, at, shape.options);
                        drop(doing);
                        if tx.send((i, place(f, shape.w as usize, shape.h as usize, shape.background))).is_err() {
                            return;
                        }
                    }
                });
            }
            drop(tx);
            let mut early: BTreeMap<i64, Frame> = BTreeMap::new();
            let mut run = || -> Result<(), String> {
                let mut at = 0;
                while at < count {
                    self.hold()?;
                    let f = match early.remove(&at) {
                        Some(f) => f,
                        None => match rx.recv_timeout(Duration::from_millis(200)) {
                            Ok((i, f)) if i == at => f,
                            Ok((i, f)) => {
                                early.insert(i, f);
                                continue;
                            }
                            Err(RecvTimeoutError::Timeout) => continue,
                            Err(_) => return Err("Rendering stopped early.".into()),
                        },
                    };
                    each(Some((at as usize, f)))?;
                    at += 1;
                    written.store(at, Ordering::Relaxed);
                    room.1.notify_all();
                }
                Ok(())
            };
            let done = run();
            stop.store(true, Ordering::Relaxed);
            room.1.notify_all();
            if done.is_err() {
                let _ = each(None);
            }
            done
        })
    }

    /// Writes picture and sound in one go.
    fn in_one_piece(&self, gain: Gain) -> Result<(), String> {
        let shape = &self.shape;
        let mut score = self.score(gain);
        let mut enc = Some(self.encoder()?);
        let began = Instant::now();
        let tell = |frame: i64, bytes: u64| {
            self.tell(|| {
                let speed = frame as f64 / began.elapsed().as_secs_f64().max(1e-3);
                Told { frame, speed, left: (speed > 0.0).then(|| (shape.frames - frame) as f64 / speed), bytes, ..Default::default() }
            })
        };
        if self.r.settings.video.is_none() {
            let mut enc = enc.take().expect("just made");
            let mut at = 0;
            while at < shape.total {
                self.hold()?;
                at = (at + shape.sample_rate as i64 / 2).min(shape.total);
                self.sound(&mut enc, &mut score, at)?;
                tell((at as f64 / shape.total as f64 * shape.frames as f64) as i64, enc.bytes_written());
            }
            return finish(enc, self.watch);
        }
        let list: Vec<i64> = (0..shape.frames).collect();
        self.draw(&list, &mut |f| {
            let (Some((i, f)), Some(e)) = (f, enc.as_mut()) else {
                // Dropping it removes the unfinished film.
                enc = None;
                return Ok(());
            };
            let doing = self.watch.begin(Step::Write);
            e.video(&f).map_err(|e| e.to_string())?;
            drop(doing);
            let at = i as i64 + 1;
            self.sound(e, &mut score, shape.sample(at))?;
            tell(at, e.bytes_written());
            if at == shape.frames { self.sound(e, &mut score, shape.total) } else { Ok(()) }
        })?;
        finish(enc.take().ok_or("Cancelled")?, self.watch)
    }

    /// Makes the parts that are not there and puts the film together. Returns what the person should know, or None when the
    /// film has to be written in one piece.
    fn in_parts(&self, gain: Gain, store: &Store, fresh: bool, again: bool) -> Result<Option<String>, String> {
        let (r, shape) = (self.r, &self.shape);
        let probe = PartEncoder::create(&r.path, &r.settings, shape.w, shape.h, shape.rate, None).ok();
        let (name, head) = probe.map_or((None, vec![]), |p| (Some(p.encoder_name().to_string()), p.head()));
        let camera = |path: &Path| self.watch.shared.camera_path(path);
        let planner = || Planner { project: self.project, request: r, size: (shape.w, shape.h), rate: shape.rate, frames: shape.frames, camera: &camera, stamps: Default::default(), heard: Default::default() };
        let whole = |why: &str| (self.tell)(Told { parts: Some(Parts { whole: Some(why.into()), ..Default::default() }), note: Some("Rendering".into()), ..Default::default() });
        let mut look = planner();
        let mut plan = look.plan(name.as_deref());
        if let Some(why) = plan.whole {
            whole(why);
            return Ok(None);
        }
        if fresh {
            plan.parts.iter().for_each(|p| store.remove(&p.print));
        }
        let names = |plan: &Plan| plan.parts.iter().map(|p| p.print).collect::<BTreeSet<_>>();
        store.tidy(LIMIT, &names(&plan));
        let there = |plan: &Plan| plan.parts.iter().filter(|p| store.size(&p.print).is_some()).count();
        let mut parts = Parts { all: plan.parts.len(), kept: there(&plan), ..Default::default() };
        if again && parts.kept * 2 < parts.all && !fresh {
            parts.because = blame(&look, &parts);
        }
        let mut notes: Vec<String> = vec![];
        let mut lean = false;
        for round in 0.. {
            if round > 8 {
                return Err("The parts of the film do not stay whole on the drive.".into());
            }
            let missing: Vec<&Part> = plan.parts.iter().filter(|p| store.size(&p.print).is_none()).collect();
            if missing.is_empty() {
                if lean {
                    parts.kept = parts.kept.saturating_sub(self.damaged(store, &plan, &head, &mut notes));
                    lean = there(&plan) == plan.parts.len();
                    if !lean {
                        continue;
                    }
                }
                match self.join(gain, store, &plan, &head, &parts, lean) {
                    Ok(()) => break,
                    Err(Apart::Broken) => parts.kept = parts.kept.saturating_sub(self.damaged(store, &plan, &head, &mut notes)),
                    Err(Apart::Whole(why)) => {
                        whole(why);
                        return Ok(None);
                    }
                    Err(Apart::Stop(e)) => return Err(e),
                }
                continue;
            }
            match self.make(store, &plan, &missing, &head, &mut parts) {
                Ok(l) => lean = l,
                Err(Apart::Whole(why)) => {
                    whole(why);
                    return Ok(None);
                }
                Err(Apart::Broken) => return Err("The parts of the film could not be written.".into()),
                Err(Apart::Stop(e)) => return Err(e),
            }
            // A file that changed meanwhile has another print now, and what was drawn from it is not in the plan any more.
            let now = planner();
            let then = now.plan(name.as_deref());
            let changed = crate::parts::plan::changed(&look.stamps.lock(), &now.stamps.lock());
            if let Some(first) = changed.first() {
                changed.iter().for_each(|f| self.watch.view.cache.forget(f));
                let file = first.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if round > 5 {
                    return Err(format!("'{file}' keeps changing. Export again when it is finished."));
                }
                let n = then.parts.iter().filter(|p| store.size(&p.print).is_none()).count();
                let made = if n == 1 { "1 part was made again".to_string() } else { format!("{n} parts were made again") };
                notes.push(format!("'{file}' changed while the film was written. {made}."));
            }
            (look, plan) = (now, then);
        }
        // A file that could not be read this time may be there the next time.
        let missed = self.watch.missed.lock().clone();
        for p in plan.parts.iter().filter(|p| !p.media.is_disjoint(&missed)) {
            store.remove(&p.print);
        }
        // Files that are gone are part of the print, so a kept part can lack them as well.
        let gone = |m: &Id| self.project.media(*m).is_some_and(|m| !Path::new(&m.path).exists());
        self.watch.missed.lock().extend(plan.parts.iter().flat_map(|p| &p.media).filter(|m| gone(m)));
        store.tidy(LIMIT, &names(&plan));
        Ok(Some(notes.join(" ")))
    }

    /// Reads all parts and removes the damaged ones. Returns how many those were.
    fn damaged(&self, store: &Store, plan: &Plan, head: &[u8], notes: &mut Vec<String>) -> usize {
        let _doing = self.watch.begin(Step::Write);
        let bad: Vec<usize> = (plan.parts.par_iter().enumerate())
            .filter(|(_, p)| {
                let read = || {
                    let mut r = store.open(&p.print, head)?;
                    let mut n = 0;
                    while r.next()?.is_some() {
                        self.watch.moved();
                        n += 1;
                    }
                    if n == p.frames[1] - p.frames[0] { Ok(()) } else { Err(Broken) }
                };
                read().is_err()
            })
            .map(|(i, _)| i)
            .collect();
        bad.iter().for_each(|i| store.remove(&plan.parts[*i].print));
        match bad[..] {
            [] => {}
            [one] => notes.push(format!("Part {} was damaged and was made again.", one + 1)),
            [first, ..] => notes.push(format!("{} parts were damaged and were made again. The first is part {}.", bad.len(), first + 1)),
        }
        bad.len()
    }

    /// Makes parts. Returns whether each of them has to go as soon as it lies in the film.
    fn make(&self, store: &Store, plan: &Plan, missing: &[&Part], head: &[u8], parts: &mut Parts) -> Result<bool, Apart> {
        let (r, shape) = (self.r, &self.shape);
        let list: Vec<i64> = missing.iter().flat_map(|p| p.frames[0]..p.frames[1]).collect();
        let long = |p: &Part| p.frames[1] - p.frames[0];
        // Bytes and pictures of the parts that are there, and the largest one.
        let mut there = (0u64, 0i64, 0u64);
        for p in &plan.parts {
            if let Some(n) = store.size(&p.print) {
                there = (there.0 + n, there.1 + long(p), there.2.max(n));
            }
        }
        let before = shape.frames - list.len() as i64;
        let sound = if r.settings.audio.is_some() { (shape.total as f64 / shape.sample_rate as f64 * r.settings.audio_bitrate as f64 / 8.0) as u64 } else { 0 };
        let folder = r.path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let same = crate::parts::same_drive(store.dir(), &folder);
        let (lean, count, why) = (AtomicBool::new(false), std::sync::atomic::AtomicUsize::new(0), Mutex::new(None::<Apart>));
        let first = parts.kept + parts.made;
        let (all, old) = (parts.all, parts.kept);
        let say = |n: usize| match old {
            0 => format!("Part {} of {all}.", (first + n + 1).min(all)),
            _ => format!("Part {} of {all}. {old} kept from before.", (first + n + 1).min(all)),
        };
        let state = |n: usize| Parts { made: parts.made + n, ..parts.clone() };
        (self.tell)(Told { frame: before, bytes: there.0, note: Some(say(0)), parts: Some(state(0)), ..Default::default() });
        let full = |e: std::io::Error, n: usize| {
            Apart::Stop(match crate::parts::store::is_full(&e) {
                true => format!("The disk is full. {} parts are kept. Make room, then export again.", first + n),
                false => format!("Could not write to '{}': {e}", store.dir().display()),
            })
        };
        let began = Instant::now();
        let result = std::thread::scope(|scope| {
            // The last pictures of a part come out slowly. The next part begins meanwhile.
            let (tx, rx) = std::sync::mpsc::sync_channel::<(PartEncoder, PartFile)>(0);
            let (lean, count, why, full, folder) = (&lean, &count, &why, &full, &folder);
            let closer = scope.spawn(move || {
                for (n, (enc, mut file)) in rx.into_iter().enumerate() {
                    let doing = self.watch.begin(Step::Write);
                    let done = enc.finish().map_err(|e| Apart::Stop(e.to_string())).and_then(|(rest, light)| {
                        rest.iter().try_for_each(|p| file.write(p)).and_then(|_| file.finish(light)).map_err(|e| full(e, n))
                    });
                    drop(doing);
                    let done = done.and_then(|bytes| {
                        count.store(n + 1, Ordering::Relaxed);
                        there = (there.0 + bytes, there.1 + long(missing[n]), there.2.max(bytes));
                        let film = (there.0 as f64 / there.1.max(1) as f64 * shape.frames as f64) as u64 + sound;
                        match crate::parts::room(film, there.0, there.2, free(store.dir()), free(folder), same) {
                            Room::Keep => lean.store(false, Ordering::Relaxed),
                            Room::Lean => lean.store(true, Ordering::Relaxed),
                            Room::Whole => return Err(Apart::Whole(TOO_FULL)),
                            Room::None(need, free) => return Err(Apart::Stop(crate::parts::too_small(need, free))),
                        }
                        Ok(())
                    });
                    if let Err(e) = done {
                        *why.lock() = Some(e);
                        return;
                    }
                }
            });
            let mut open: Option<(PartEncoder, PartFile)> = None;
            let mut turn = missing.iter();
            let mut left = 0;
            let mut bytes = there.0;
            let drawn = self.draw(&list, &mut |f| {
                let Some((i, f)) = f else {
                    open = None;
                    return Ok(());
                };
                let gone = || "The parts could not be written.".to_string();
                let doing = self.watch.begin(Step::Write);
                if left == 0 {
                    let p = turn.next().ok_or_else(gone)?;
                    left = long(p);
                    let enc = PartEncoder::create(&r.path, &r.settings, shape.w, shape.h, shape.rate, Some(gop(&r.settings, shape.rate, left))).map_err(|e| e.to_string())?;
                    if enc.head() != head {
                        *why.lock() = Some(Apart::Whole(NO_FIT));
                        return Err(gone());
                    }
                    let file = store.create(p.print, head).map_err(|e| {
                        *why.lock() = Some(full(e, count.load(Ordering::Relaxed)));
                        gone()
                    })?;
                    open = Some((enc, file));
                }
                let Some((enc, file)) = &mut open else { return Err(gone()) };
                enc.video(&f).map_err(|e| e.to_string())?;
                let size = file.bytes;
                enc.ready().iter().try_for_each(|p| file.write(p)).map_err(|e| {
                    *why.lock() = Some(full(e, count.load(Ordering::Relaxed)));
                    gone()
                })?;
                bytes += file.bytes - size;
                left -= 1;
                if left == 0 {
                    let _ = open.take().map(|o| tx.send(o));
                }
                drop(doing);
                if why.lock().is_some() {
                    return Err(gone());
                }
                self.tell(|| {
                    let (n, made) = (count.load(Ordering::Relaxed), i as i64 + 1);
                    let speed = made as f64 / began.elapsed().as_secs_f64().max(1e-3);
                    Told { frame: before + made, speed, left: Some((shape.frames - before - made) as f64 / speed), bytes, note: Some(say(n)), parts: Some(state(n)) }
                });
                Ok(())
            });
            drop(tx);
            let _ = closer.join();
            drawn
        });
        parts.made += count.load(Ordering::Relaxed);
        (self.tell)(Told { frame: before + list.len() as i64, parts: Some(parts.clone()), ..Default::default() });
        if let Some(e) = why.into_inner() {
            return Err(e);
        }
        result?;
        Ok(lean.into_inner())
    }

    /// Writes the finished parts one after the other into the film, with the sound beside them.
    fn join(&self, gain: Gain, store: &Store, plan: &Plan, head: &[u8], parts: &Parts, lean: bool) -> Result<(), Apart> {
        let shape = &self.shape;
        let film = plan.parts.iter().filter_map(|p| store.size(&p.print)).sum::<u64>();
        let folder = self.r.path.parent().unwrap_or(Path::new("."));
        if !lean && free(folder).is_some_and(|f| f < film) {
            return Err(Apart::Stop(crate::parts::too_small(film, free(folder).unwrap_or(0))));
        }
        let mut enc = self.encoder()?;
        if enc.head() != head {
            return Err(Apart::Whole(NO_FIT));
        }
        let mut score = self.score(gain);
        let began = Instant::now();
        let mut at = 0;
        for p in &plan.parts {
            let mut read = store.open(&p.print, head).map_err(|_| Apart::Broken)?;
            while let Some(packet) = read.next().map_err(|_| Apart::Broken)? {
                self.hold()?;
                let doing = self.watch.begin(Step::Write);
                enc.packet(&packet, p.frames[0]).map_err(|e| e.to_string())?;
                drop(doing);
                at += 1;
                self.sound(&mut enc, &mut score, shape.sample(at))?;
                self.tell(|| {
                    let speed = at as f64 / began.elapsed().as_secs_f64().max(1e-3);
                    let note = Some(format!("Putting the parts together, {} %.", at * 100 / shape.frames.max(1)));
                    Told { frame: shape.frames, speed, left: Some((shape.frames - at) as f64 / speed), bytes: enc.bytes_written(), note, parts: Some(parts.clone()) }
                });
            }
            if at != p.frames[1] {
                return Err(Apart::Broken);
            }
            enc.brightest(read.light);
            drop(read);
            if lean {
                store.remove(&p.print);
            }
        }
        self.sound(&mut enc, &mut score, shape.total)?;
        finish(enc, self.watch)?;
        Ok(())
    }
}

/// The frames of the sequence that are asked for: a range, or else the marks. None when nothing lies there.
fn stretch(r: &ExportRequest, s: &Sequence) -> Option<[i64; 2]> {
    let marked = [s.mark_in.unwrap_or(0), s.mark_out.unwrap_or(s.duration())];
    let r = r.range.unwrap_or(marked).map(|f| f.clamp(0, s.duration()));
    (r[1] > r[0]).then_some(r)
}

/// Why many parts are new although little changed.
fn blame(look: &Planner, parts: &Parts) -> Option<String> {
    look.moving_look().map(|l| format!("The look '{l}' moves over the whole film, so {} parts are new.", parts.all - parts.kept))
}

/// Bytes that are free for this program where `dir` is. None when the system does not say.
fn free(dir: &Path) -> Option<u64> {
    #[cfg(test)]
    if let Some(f) = tests::FREE.lock().iter().find(|f| dir.starts_with(&f.0)) {
        let parts = Folders::inside(&f.0.join("home")).cache.join("parts");
        let there = std::fs::read_dir(parts).into_iter().flatten().flatten().filter_map(|x| x.metadata().ok()).map(|m| m.len()).sum();
        return Some(f.1.saturating_sub(there));
    }
    crate::parts::free_space(dir)
}

/// The most pictures between two full ones, for a part of `long` pictures. The next part begins with a full picture that
/// H.264 numbers from zero again, so the last one of this part should not be full.
fn gop(set: &ExportSettings, rate: Rate, long: i64) -> i64 {
    let mut g = ((set.keyframe_interval.max(0.0) * rate.fps()).round() as i64).clamp(1, 100_000);
    while g > 2 && long > 1 && (long - 1) % g == 0 {
        g -= 1;
    }
    g
}

impl Session {
    /// Adds a film to the queue with more to say about how it is made.
    pub fn export_with(&self, project: Arc<Project>, request: ExportRequest, more: More) -> Result<u64, String> {
        self.queue.add(request, project, more)
    }

    /// What an export would find: how many parts it has and how many of them are kept, or why it is written in one piece.
    /// Nothing is written and nothing begins. It reads the state of every file in the film, so it is no work for the thread of a window.
    pub fn parts_ahead(&self, project: &Arc<Project>, request: &ExportRequest) -> Parts {
        let mut r = request.clone();
        let Some(range) = project.sequence(r.sequence).and_then(|s| stretch(&r, s)) else { return Parts::default() };
        r.range = Some(range);
        let project = prepare(project, &r);
        let (Some(s), Some(store)) = (project.sequence(r.sequence), &self.queue.store) else { return Parts::default() };
        let shape = Shape::of(s, &r);
        let probe = PartEncoder::create(&r.path, &r.settings, shape.w, shape.h, shape.rate, None).ok();
        let camera = |path: &Path| self.core().cache.camera_path(path);
        let look = Planner { project: &project, request: &r, size: (shape.w, shape.h), rate: shape.rate, frames: shape.frames, camera: &camera, stamps: Default::default(), heard: Default::default() };
        let plan = look.plan(probe.as_ref().map(|p| p.encoder_name()));
        if let Some(why) = plan.whole {
            return Parts { whole: Some(why.into()), ..Default::default() };
        }
        let kept = plan.parts.iter().filter(|p| store.size(&p.print).is_some()).count();
        let mut parts = Parts { all: plan.parts.len(), kept, ..Default::default() };
        if kept * 2 < parts.all {
            parts.because = blame(&look, &parts);
        }
        parts
    }

    /// How many finished parts of films are kept, and their bytes.
    pub fn parts_space(&self) -> (usize, u64) {
        self.queue.store.as_ref().map_or((0, 0), Store::space)
    }

    /// Removes the kept parts and gives how many could not be removed. An export that has begun needs them, so it says no then.
    pub fn clear_parts(&self) -> Result<usize, String> {
        if self.queue.known().items.iter().any(|i| !i.job.state.is_over() && i.job.held != Some(Held::New)) {
            return Err("An export is not finished and needs its parts.".into());
        }
        Ok(self.queue.store.as_ref().map_or(0, Store::clear))
    }

    /// Takes one export that is over off the list. Its file stays.
    pub fn forget_export(&self, id: u64) {
        self.queue.clear(Some(id));
    }

    /// How many parts an export has, and how many of them were kept from before.
    pub fn export_parts(&self, id: u64) -> Option<Parts> {
        self.queue.parts(id)
    }

    /// Lets an export go on: one that was paused, that failed, or that an earlier run of the program left unfinished.
    pub fn resume_export(&self, id: u64) -> Result<(), String> {
        self.queue.resume(id)
    }

    /// What to say about exports of an earlier run that could not be read.
    pub fn exports_left_out(&self) -> Option<String> {
        match self.queue.known().broken {
            0 => None,
            1 => Some("One export could not be read and was left out.".into()),
            n => Some(format!("{n} exports could not be read and were left out.")),
        }
    }
}

/// Closes the film. Putting its index first moves the whole file, which can take long, so a file that changes counts as progress.
fn finish(enc: Encoder, watch: &Arc<Watch>) -> Result<(), String> {
    let _doing = watch.begin(Step::Write);
    let over = Arc::new(AtomicBool::new(false));
    if let Some(part) = enc.unfinished().map(Path::to_path_buf) {
        let (over, watch) = (over.clone(), watch.clone());
        let look = move || std::fs::metadata(&part).ok().map(|m| (m.len(), m.modified().ok()));
        let _ = std::thread::Builder::new().name("finish".into()).spawn(move || {
            let mut last = look();
            while !over.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
                let now = look();
                if now != last {
                    last = now;
                    watch.moved();
                }
            }
        });
    }
    let done = enc.finish().map_err(|e| e.to_string());
    over.store(true, Ordering::Relaxed);
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Folders, NewProject, Session};
    use std::cell::Cell;
    use vv_core::edit::Placement;
    use vv_core::{Command, Rate, SequenceSettings};

    thread_local! {
        /// For the sessions this thread starts.
        pub static PATIENCE: Cell<Option<Patience>> = const { Cell::new(None) };
    }

    /// Bytes that are free in some folders before a part lies there, as far as the test is concerned.
    pub static FREE: Mutex<Vec<(PathBuf, u64)>> = Mutex::new(vec![]);

    type Gate = Arc<(Mutex<bool>, Condvar)>;

    /// Files whose readers hang until their gate opens.
    static HELD: Mutex<Vec<(String, Gate)>> = Mutex::new(vec![]);

    pub fn hold(path: &str) {
        let Some(gate) = HELD.lock().iter().find(|h| path.contains(&h.0)).map(|h| h.1.clone()) else { return };
        let mut open = gate.0.lock();
        while !*open {
            gate.1.wait(&mut open);
        }
    }

    fn hang(name: &str) -> Gate {
        let gate = Gate::default();
        HELD.lock().push((name.into(), gate.clone()));
        gate
    }

    fn open(gate: &Gate) {
        *gate.0.lock() = true;
        gate.1.notify_all();
    }

    struct Room {
        dir: PathBuf,
        session: Arc<Session>,
    }

    impl Room {
        fn new(name: &str, patience: Patience) -> Room {
            let dir = std::env::temp_dir().join(format!("vv-export-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            // SAFETY: every test sets the same value.
            unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
            PATIENCE.set(Some(patience));
            let session = Session::new(Folders::inside(&dir.join("home")));
            session.set_auto_analyse(false);
            Room { dir, session }
        }

        /// Ten frames of grey with a tone.
        fn media(&self, name: &str) -> PathBuf {
            let path = self.dir.join(name);
            let settings = ExportSettings { audio: Some(AudioCodec::Aac), ..Default::default() };
            let mut e = Encoder::create(&path, &settings, 64, 48, Rate::new(25, 1), 48000).unwrap();
            for i in 0..10 {
                e.video(&Frame::filled(64, 48, [0.1 * i as f32, 0.3, 0.3, 1.0])).unwrap();
                e.audio(&(0..1920).flat_map(|n| [(n as f32 * 0.1).sin() * 0.3; 2]).collect::<Vec<_>>()).unwrap();
            }
            e.finish().unwrap();
            path
        }

        /// A new project with these files one after the other, sent to the queue.
        fn film(&self, files: &[&Path], to: &str, settings: ExportSettings) -> u64 {
            let sequence = SequenceSettings { width: 64, height: 48, rate: Rate::new(25, 1), ..Default::default() };
            self.session.create(NewProject { name: to.into(), settings: sequence });
            for f in files {
                let media = self.session.import("test", &[f.to_path_buf()], None).added[0];
                let add = Command::AddMediaClip { media, video_track: None, audio_track: None, start: 0, src_in: 0.0, src_out: None, placement: Placement::Append };
                self.session.apply("test", add).unwrap();
            }
            let sequence = self.session.project().active_sequence;
            let request =
                ExportRequest { sequence, path: self.dir.join(to), settings, range: None, burn_captions: true, caption_files: vec![], loudness: None, overwrite: true };
            self.session.export(request).unwrap()
        }

        fn job(&self, id: u64) -> ExportJob {
            self.session.exports().into_iter().find(|j| j.id == id).unwrap()
        }

        fn over(&self, id: u64) -> ExportJob {
            self.session.wait_export(id, &|_| true).unwrap()
        }

        fn stuck(&self, id: u64) -> String {
            let began = Instant::now();
            loop {
                if let Some(s) = self.job(id).stuck() {
                    return s.to_string();
                }
                assert!(began.elapsed() < Duration::from_secs(20), "it never said that it stands still: {:?}", self.job(id));
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn files(&self, name: &str) -> Vec<String> {
            let all = std::fs::read_dir(&self.dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
            all.filter(|n| n.contains(name)).collect()
        }
    }

    impl Drop for Room {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const SHORT: Patience = Patience { tell: Duration::from_millis(1500), leave: Duration::from_secs(600), stop: Duration::from_millis(500) };

    fn silent() -> ExportSettings {
        ExportSettings { audio: None, ..Default::default() }
    }

    /// The reader of the second clip hangs, as it does on a drive that went to sleep or a network that is gone.
    #[test]
    fn an_export_that_stands_still_names_the_clip_and_can_be_stopped() {
        let room = Room::new("still", SHORT);
        let (good, bad) = (room.media("good.mp4"), room.media("hanging-interview.mp4"));
        let gate = hang("hanging-interview");
        let first = room.film(&[&good, &bad], "first.mp4", silent());
        let second = room.film(&[&good], "second.mp4", silent());
        let said = room.stuck(first);
        println!("{said}");
        assert!(said.starts_with("No progress for ") && said.contains("the file of 'hanging-interview.mp4' at 00:00:00:10."), "{said}");
        assert_eq!((room.job(first).state, room.job(second).state), (ExportState::Running, ExportState::Waiting));
        assert_eq!(room.files("first"), ["first.mp4.part"]);
        let asked = Instant::now();
        room.session.cancel_export(first);
        assert_eq!(room.over(first).state, ExportState::Cancelled);
        assert!(asked.elapsed() < Duration::from_secs(5), "stopping took {:?}", asked.elapsed());
        let done = room.over(second);
        assert_eq!(done.state, ExportState::Done, "{:?}", done.error);
        // The same film again, while the reader of the first one still hangs.
        HELD.lock().retain(|h| h.0 != "hanging-interview");
        let again = room.film(&[&good, &bad], "first.mp4", silent());
        let done = room.over(again);
        assert_eq!(done.state, ExportState::Done, "{:?}", done.error);
        open(&gate);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(room.files("first"), ["first.mp4"], "the one that was left behind touched the new film");
        assert_eq!(vv_media::probe(&room.dir.join("first.mp4")).unwrap().1.duration, 0.8);
        assert_eq!(room.job(first).state, ExportState::Cancelled);
    }

    #[test]
    fn a_queue_with_nobody_there_goes_on_by_itself() {
        let room = Room::new("alone", Patience { tell: Duration::from_millis(700), leave: Duration::from_millis(2500), ..SHORT });
        let (good, bad) = (room.media("good.mp4"), room.media("hanging-sound.mp4"));
        let gate = hang("hanging-sound");
        let sound = ExportSettings { video: None, audio: Some(AudioCodec::Pcm16), ..Default::default() };
        let first = room.film(&[&good, &bad], "first.wav", sound);
        let second = room.film(&[&good], "second.mp4", ExportSettings { audio: Some(AudioCodec::Aac), ..Default::default() });
        let failed = room.over(first);
        assert_eq!(failed.state, ExportState::Failed);
        let why = failed.error.unwrap();
        println!("{why}");
        assert!(why.starts_with("Given up after 2 seconds without progress.") && why.contains("the file of 'hanging-sound.mp4' at 00:00:00:10."), "{why}");
        let done = room.over(second);
        assert_eq!(done.state, ExportState::Done, "{:?}", done.error);
        open(&gate);
    }

    #[test]
    fn a_paused_export_does_not_stand_still() {
        let room = Room::new("paused", Patience { tell: Duration::from_millis(300), leave: Duration::from_millis(900), ..SHORT });
        let bad = room.media("hanging-pause.mp4");
        let gate = hang("hanging-pause");
        let id = room.film(&[&bad], "paused.mp4", silent());
        while room.job(id).state == ExportState::Waiting {
            std::thread::sleep(Duration::from_millis(5));
        }
        room.session.pause_export(id, true);
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!((room.job(id).state, room.job(id).stuck()), (ExportState::Paused, None));
        open(&gate);
        room.session.pause_export(id, false);
        assert_eq!(room.over(id).state, ExportState::Done);
    }

    #[test]
    fn a_film_without_some_of_its_files_says_so() {
        let room = Room::new("missing", SHORT);
        let files = ["good.mp4", "moved.mp4", "lost.mp4"].map(|n| room.media(n));
        let first = room.film(&[&files[0], &files[1], &files[2]], "film.mp4", ExportSettings { audio: Some(AudioCodec::Aac), ..Default::default() });
        assert_eq!(room.over(first).note, "");
        let again = room.job(first).request;
        for (gone, note) in [(1, "The file of 'moved.mp4' could not be read, so it is missing in the film."), (2, "The files of 'moved.mp4' and 1 more could not be read, so they are missing in the film.")] {
            std::fs::remove_file(&files[gone]).unwrap();
            let done = room.over(room.session.export(again.clone()).unwrap());
            assert_eq!((done.state, done.note.as_str()), (ExportState::Done, note));
        }
    }

    #[test]
    fn time_spans_read_well() {
        assert_eq!([30, 60, 119, 120, 600].map(|s| span(Duration::from_secs(s))), ["30 seconds", "a minute", "a minute", "2 minutes", "10 minutes"]);
    }

    #[test]
    fn ceiling_holds_peaks_and_keeps_time() {
        let mut c = Ceiling::new(-2.0, 48000);
        // It ends softly: a tone that is cut off has a peak of its own.
        let wave = |i: usize| (i as f32 * 0.05).sin() * if i > 20000 { 1.6 } else { 0.4 } * ((48000 - i) as f32 / 2000.0).min(1.0);
        let mut out = vec![];
        for block in 0..24 {
            let mut b: Vec<f32> = (block * 2000..(block + 1) * 2000).flat_map(|i| [wave(i), 0.0]).collect();
            c.run(&mut b);
            out.extend(b);
        }
        let peak = vv_audio::loudness::measure(&out, 48000).true_peak;
        assert!((-2.3..=-1.95).contains(&peak), "{peak}");
        assert!((1000..19000).all(|i| (out[i * 2] - wave(i)).abs() < 1e-3), "quiet sound stays as it is, where it is");
    }

    #[test]
    fn the_gain_that_meets_the_target_lies_between_two_tries() {
        assert_eq!(meeting(&[(0.0, -15.0), (1.0, -14.5), (3.0, -13.5)], -14.0), (2.0, -14.0));
        assert_eq!(meeting(&[(0.0, -13.9), (1.0, -13.0)], -14.0), (0.0, -13.9));
        // Out of reach. The last 15 dB would only squash the sound.
        assert_eq!(meeting(&[(0.0, -20.0), (7.0, -18.0), (22.0, -17.8)], -14.0), (7.0, -18.0));
    }

    #[test]
    fn pictures_are_centred() {
        let f = place(Frame::filled(4, 2, [1.0; 4]), 4, 8, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(f.at(0, 2), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(f.at(0, 3), [1.0; 4]);
        assert_eq!(f.at(3, 4), [1.0; 4]);
        assert_eq!(f.at(0, 5), [0.0, 0.0, 0.0, 1.0]);
    }

    /// A film of coloured noise, 60 seconds long with a cut every 6 seconds.
    fn drawn() -> Arc<Project> {
        let mut p = Project::new("Test");
        let s = Arc::make_mut(&mut p.sequences[0]);
        s.settings = SequenceSettings { width: 160, height: 90, rate: Rate::new(25, 1), ..Default::default() };
        s.tracks.clear();
        let mut t = vv_core::Track::new(50, TrackKind::Video, "");
        t.clips = (0..10).map(|i| Arc::new(vv_core::Clip::new(100 + i, "", Content::Generator { kind: "noise".into() }, i as i64 * 150, 150))).collect();
        s.tracks.push(Arc::new(t));
        Arc::new(p)
    }

    #[test]
    fn a_drive_that_is_nearly_full() {
        let room = Room::new("full", Patience::default());
        let p = drawn();
        let r = |name: &str| ExportRequest {
            sequence: p.sequences[0].id,
            path: room.dir.join(name),
            settings: ExportSettings { video: Some(VideoCodec::ProRes), audio: None, ..Default::default() },
            range: None,
            burn_captions: true,
            caption_files: vec![],
            loudness: None,
            overwrite: true,
        };
        let parts = Folders::inside(&room.dir.join("home")).cache.join("parts");
        let there = || std::fs::read_dir(&parts).map_or(0, |d| d.count());
        let run = |name: &str, free: u64| {
            FREE.lock().retain(|f| f.0 != room.dir);
            FREE.lock().push((room.dir.clone(), free));
            let id = room.session.export_project(p.clone(), r(name)).unwrap();
            (room.over(id), room.session.export_parts(id).unwrap())
        };
        // Nothing fits, and that is said after the first part and not at the end.
        let (job, _) = run("a.mov", 3 << 20);
        let e = job.error.unwrap_or_default();
        assert!(job.state == ExportState::Failed && e.starts_with("This needs ") && e.contains(" MB. ") && e.ends_with(" are free."), "{e}");
        assert!((1..=4).contains(&there()) && !room.dir.join("a.mov").exists(), "{} parts", there());
        let first = there();
        // Enough for all parts and a little more. They go one after the other as the film grows.
        let size = std::fs::read_dir(&parts).unwrap().flatten().map(|f| f.metadata().unwrap().len()).sum::<u64>() / first as u64 * 11;
        let (job, lean) = run("b.mov", size + size / 2);
        assert_eq!(job.state, ExportState::Done, "{:?}", job.error);
        assert_eq!((lean.kept, lean.made, there()), (first, lean.all - first, 0));
        // Room enough. The parts stay, and the film is the same.
        let (job, rich) = run("c.mov", 1 << 40);
        assert_eq!((job.state, there(), rich.made), (ExportState::Done, rich.all, rich.all));
        assert!(std::fs::read(room.dir.join("b.mov")).unwrap() == std::fs::read(room.dir.join("c.mov")).unwrap());
        FREE.lock().retain(|f| f.0 != room.dir);
    }

    #[test]
    fn what_cannot_be_joined_says_why() {
        let room = Room::new("whole", Patience::default());
        let p = drawn();
        let mut said = vec![];
        for (name, change) in [
            ("a.gif", (|s| s.video = Some(VideoCodec::Gif)) as fn(&mut ExportSettings)),
            ("b.mp4", |s| s.video_bitrate = Some(400_000)),
            ("c-%04d.png", |s| s.video = Some(VideoCodec::Png)),
            ("d.wav", |s| (s.video, s.audio) = (None, Some(AudioCodec::Pcm16))),
        ] {
            let mut settings = ExportSettings { audio: None, speed: "ultrafast".into(), ..Default::default() };
            change(&mut settings);
            let r = ExportRequest { sequence: p.sequences[0].id, path: room.dir.join(name), settings, range: Some([0, 600]), burn_captions: true, caption_files: vec![], loudness: None, overwrite: true };
            let id = room.session.export_project(p.clone(), r).unwrap();
            let job = room.over(id);
            assert_eq!(job.state, ExportState::Done, "{name}: {:?}", job.error);
            said.push(room.session.export_parts(id).unwrap().whole.unwrap_or_default());
        }
        let because = |w: &str| format!("Written in one piece, because {w}.");
        assert_eq!(said, [because("this format cannot be joined"), because("its bit rate is an average over the whole film"), because("this format cannot be joined"), "Only sound is written.".into()]);
        assert!(!Folders::inside(&room.dir.join("home")).cache.join("parts").exists());
    }
}
