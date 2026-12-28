use crate::cache::{MediaCache, Preview, View};
use crate::export::Queue;
use crate::jobs::{Ask, JobHandle, Jobs};
use crate::media::{self, Thumbs};
use crate::toolbox::Tools;
use crate::{ExportJob, ExportRequest, JobId, JobInfo, Player};
use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vv_ai::{Focus, Plan};
use vv_core::edit::{MaskPatch, MediaPatch, Target};
use vv_core::editor::{EditError, EditResult, PERSON};
use vv_core::persist::{self, Autosave};
use crate::copies::Copies;
use vv_core::{Analysis, Angle, ColorMode, Command, Id, MediaItem, MediaKind, Outcome, Project, SequenceSettings};
use vv_frame::Frame;
use vv_media::{ReadOptions, VideoReader};
use vv_render::Renderer;
use vv_render::track::{CameraPath, PointTracker};

/// Where the app keeps things that are not projects.
#[derive(Clone, Debug)]
pub struct Folders {
    /// Settings, credentials, the recent list.
    pub config: PathBuf,
    /// Previews, peaks, analysis. Safe to delete.
    pub cache: PathBuf,
    /// Downloaded models, library files, autosaves.
    pub data: PathBuf,
}

impl Folders {
    /// The usual folders of this system. `VOUY_VIDEO_HOME` puts everything in one place.
    pub fn standard() -> Self {
        if let Some(h) = std::env::var_os("VOUY_VIDEO_HOME") {
            return Folders::inside(Path::new(&h));
        }
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = env("HOME").or_else(|| env("USERPROFILE")).unwrap_or_else(std::env::temp_dir);
        const NAME: &str = "vouy-video";
        if cfg!(target_os = "macos") {
            let l = home.join("Library");
            Folders { config: l.join("Application Support").join(NAME), cache: l.join("Caches").join(NAME), data: l.join("Application Support").join(NAME).join("data") }
        } else if cfg!(windows) {
            let local = env("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData/Local")).join(NAME);
            Folders { config: env("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming")).join(NAME), cache: local.join("cache"), data: local.join("data") }
        } else {
            Folders {
                config: env("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join(NAME),
                cache: env("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")).join(NAME),
                data: env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")).join(NAME),
            }
        }
    }

    pub fn inside(root: &Path) -> Self {
        Folders { config: root.join("config"), cache: root.join("cache"), data: root.join("data") }
    }

    pub fn models(&self) -> PathBuf {
        self.data.join("models")
    }

    pub fn library(&self) -> PathBuf {
        self.data.join("library")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The project changed. `who` is "user", "assistant" or an agent's name.
    Project { revision: u64, who: String, label: String },
    /// Another project was opened.
    Opened,
    Saved { path: PathBuf },
    /// A background job started, moved on or ended.
    Job { job: JobInfo },
    Export { job: ExportJob },
    /// Thumbnails, peaks or analysis of a media item are ready.
    Media { media: Id },
    /// A new preview picture is ready.
    Picture { frame: i64 },
    Playing { playing: bool },
    /// Files that the film shows went away or came back. All that are missing now, as `Session::missing` gives them.
    Missing { media: Vec<Id> },
    /// Something an agent wants the user to look at.
    Focus { focus: Focus },
    /// Who holds which part of the film changed, or what an agent shows about its work. Read it with `Session::control_view`.
    Control { revision: u64 },
}

#[derive(Clone, Debug, Default)]
pub struct NewProject {
    pub name: String,
    pub settings: SequenceSettings,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum OpenError {
    #[error("{0}")]
    Load(String),
    #[error("The project has unsaved changes.")]
    Unsaved,
    #[error("The open project changed in the meantime, so it was not replaced. Look at it again before you ask once more.")]
    Changed,
}

/// The open project as someone saw it. Work that waited for an answer uses it to act on that project only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Seen {
    /// Another number for every project that is opened or made.
    pub project: u64,
    pub revision: u64,
}

/// Files that were imported and files that were not, with the reason.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ImportOutcome {
    pub added: Vec<Id>,
    /// Already in the project.
    pub existing: Vec<Id>,
    pub failed: Vec<(PathBuf, String)>,
}

type Listener = Arc<dyn Fn(&Event) + Send + Sync>;

#[derive(Default)]
pub(crate) struct Bus {
    list: Mutex<Vec<(u64, Listener)>>,
    next: AtomicU64,
}

impl Bus {
    pub fn send(&self, e: &Event) {
        let list: Vec<Listener> = self.list.lock().iter().map(|l| l.1.clone()).collect();
        for l in list {
            l(e);
        }
    }
}

/// Stops the subscription when dropped.
pub struct Subscription {
    bus: Weak<Bus>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(b) = self.bus.upgrade() {
            b.list.lock().retain(|l| l.0 != self.id);
        }
    }
}

/// The parts that background threads share.
pub(crate) struct Core {
    pub editor: Mutex<vv_core::Editor>,
    pub path: Mutex<Option<PathBuf>>,
    pub cache: Arc<MediaCache>,
    pub preview: Preview,
    pub exact: Renderer,
    pub bus: Arc<Bus>,
    pub player: Mutex<crate::playback::WeakPlayer>,
    /// Films that are being written now.
    pub exporting: AtomicUsize,
    snapshot: RwLock<Arc<Project>>,
    /// Changes when another project is opened, so late results of old jobs are dropped.
    epoch: AtomicU64,
    closing: AtomicBool,
    session: String,
    /// Locked while copies are written or removed, so that a late copy of one project never stands for another.
    autosave: Mutex<Copies>,
    /// The project file as this session last read or wrote it, for the copies of unsaved work.
    base: Mutex<Option<u64>>,
    pub versions: crate::versions::Versions,
    pub held: crate::holders::Known,
    /// Media items without their file, and the number of the project they belong to.
    pub missing: Mutex<(u64, Vec<Id>)>,
    /// Tells other windows that this one is open, so they do not offer its copies as lost work.
    _open: Option<persist::Running>,
}

impl Core {
    pub fn project(&self) -> Arc<Project> {
        self.snapshot.read().clone()
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }

    /// The name of this session among the copies of unsaved work.
    pub fn session(&self) -> &str {
        &self.session
    }

    /// Whether the program that a session belongs to still runs.
    pub fn runs(&self, session: &str) -> bool {
        self.autosave.lock().is_running(session)
    }

    /// The film and what agents changed in it, both of one moment.
    fn with_jobs(&self) -> (Arc<Project>, Vec<vv_core::control::Job>) {
        let e = self.editor.lock();
        (e.project().clone(), e.control().jobs().to_vec())
    }

    /// Stores facts about media that undo should not take back.
    ///
    /// `path` is the file that was looked at. After an undo and a new import the same id can belong to another one.
    pub fn learn(&self, epoch: u64, media: Id, path: &str, patch: MediaPatch) -> bool {
        let ok = {
            let mut e = self.editor.lock();
            let same = self.epoch.load(Ordering::Relaxed) == epoch && e.project().media(media).is_some_and(|m| m.path == path);
            if !same || e.amend(&Command::UpdateMedia { id: media, patch: Box::new(patch) }).is_err() {
                false
            } else {
                *self.snapshot.write() = e.project().clone();
                true
            }
        };
        if ok {
            self.bus.send(&Event::Media { media });
        }
        ok
    }
}

#[derive(Serialize, Deserialize)]
struct RecentEntry {
    path: PathBuf,
    name: String,
    time: u64,
}

/// Tells whether a file changed since it was last read or written here.
fn fingerprint(path: &Path) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::fs::read(path).ok()?.hash(&mut h);
    Some(h.finish())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// One open project. Share it with `Arc`. Every method may be called from any thread; long ones say so.
pub struct Session {
    core: Arc<Core>,
    folders: Folders,
    player: Player,
    pub(crate) jobs: Jobs,
    /// Small work that is not worth a line in the job list.
    pub(crate) quiet: Jobs,
    pub(crate) light: crate::light::Light,
    pub(crate) long: crate::long::Long,
    pub(crate) queue: Arc<Queue>,
    thumbs: Arc<Thumbs>,
    peaks: Mutex<HashMap<PathBuf, Option<Arc<vv_media::Peaks>>>>,
    tools: Tools,
    auto: AtomicBool,
    /// The project file as this session last read or wrote it. None when nobody knows. Locked for a whole save.
    on_disk: Mutex<Option<u64>>,
    desk: crate::claims::Desk,
    me: Weak<Session>,
}

impl Session {
    pub fn new(folders: Folders) -> Arc<Session> {
        let bus = Arc::new(Bus::default());
        let cache = MediaCache::new(folders.cache.join("camera"));
        let project = vv_core::Editor::new(Project::new("Untitled"));
        let snapshot = project.project().clone();
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let session = format!("{}-{}-{}", std::process::id(), now(), COUNT.fetch_add(1, Ordering::Relaxed));
        let copies = Copies::new(folders.data.join("autosave"));
        let core = Arc::new(Core {
            editor: Mutex::new(project),
            path: Mutex::new(None),
            preview: Preview::new(&cache),
            exact: Renderer::with_memory(Arc::new(View { cache: cache.clone(), exact: true }), crate::cache::memory() / 4),
            cache,
            bus: bus.clone(),
            player: Mutex::default(),
            exporting: AtomicUsize::new(0),
            snapshot: RwLock::new(snapshot),
            epoch: AtomicU64::new(1),
            closing: AtomicBool::new(false),
            _open: copies.begin(&session),
            session,
            autosave: Mutex::new(copies),
            base: Mutex::default(),
            versions: crate::versions::Versions::new(folders.data.join("versions")),
            held: Default::default(),
            missing: Mutex::default(),
        });
        let player = Player::start(&core);
        *core.player.lock() = player.weak();
        let thumbs = Thumbs::start(&core, folders.cache.join("stills"));
        let queue = Queue::start(&core, &folders);
        let b = bus.clone();
        // A computer with few cores measures one file at a time, so that the rest stays quick.
        let spare = if std::thread::available_parallelism().map_or(4, |n| n.get()) > 6 { 2 } else { 1 };
        let jobs = Jobs::new(3, spare, move |j| b.send(&Event::Job { job: j.clone() }));
        let tools = Tools { core: Arc::downgrade(&core), library: folders.library(), models: folders.models() };
        let desk = crate::claims::Desk::new(&folders.data, &core.session);
        let s = Arc::new_cyclic(|me| Session {
            desk,
            core,
            folders,
            player,
            jobs,
            quiet: Jobs::new(2, 1, |_| {}),
            light: Default::default(),
            long: Default::default(),
            queue,
            thumbs,
            peaks: Mutex::default(),
            tools,
            auto: AtomicBool::new(false),
            on_disk: Mutex::default(),
            me: me.clone(),
        });
        let me = Arc::downgrade(&s);
        s.core.cache.on_matte(Arc::new(move |_| {
            if let Some(s) = me.upgrade() {
                s.player.refresh();
            }
        }));
        let core = Arc::downgrade(&s.core);
        std::thread::Builder::new().name("mattes".into()).spawn(move || while let Some(c) = core.upgrade().filter(|c| !c.closing.load(Ordering::Relaxed)) {
            if !c.cache.work_matte() {
                let cache = c.cache.clone();
                drop(c);
                cache.wait_matte(Duration::from_secs(1));
            }
        }).expect("starting a thread");
        let (wake, woken) = std::sync::mpsc::channel();
        bus.list.lock().push((u64::MAX, Arc::new(move |e: &Event| {
            if matches!(e, Event::Export { .. } | Event::Playing { .. }) {
                let _ = wake.send(());
            }
        })));
        let me = Arc::downgrade(&s);
        std::thread::Builder::new().name("watch".into()).spawn(move || crate::light::watch(me, woken)).expect("starting a thread");
        let me = Arc::downgrade(&s);
        std::thread::Builder::new().name("missing".into()).spawn(move || crate::missing::watch(me)).expect("starting a thread");
        let core = Arc::downgrade(&s.core);
        std::thread::Builder::new().name("autosave".into()).spawn(move || autosave(core)).expect("starting a thread");
        s
    }

    /// Calls `f` for every event, on the thread that caused it. Keep it short. Dropping the guard stops it.
    pub fn subscribe(&self, f: impl Fn(&Event) + Send + Sync + 'static) -> Subscription {
        let bus = &self.core.bus;
        let id = bus.next.fetch_add(1, Ordering::Relaxed);
        bus.list.lock().push((id, Arc::new(f)));
        Subscription { bus: Arc::downgrade(bus), id }
    }

    /// Tells every window and agent something, such as where to look.
    pub fn send(&self, event: Event) {
        self.core.bus.send(&event);
    }

    pub fn folders(&self) -> &Folders {
        &self.folders
    }

    pub(crate) fn me(&self) -> Weak<Session> {
        self.me.clone()
    }

    pub(crate) fn core(&self) -> &Arc<Core> {
        &self.core
    }

    pub(crate) fn cache(&self) -> &Arc<MediaCache> {
        &self.core.cache
    }

    /// Gives back the memory of pictures and sound. The standing picture stays as it is.
    pub(crate) fn sleep(&self) {
        self.core.preview.clear();
        self.core.exact.clear();
        self.core.cache.sleep();
        self.thumbs.sleep();
    }

    /// Work that nobody waits for stands still for this reason. None lets it go on.
    pub(crate) fn hold_back(&self, why: Option<&'static str>) {
        self.jobs.brake(why);
        self.quiet.brake(why);
    }

    #[cfg(test)]
    pub(crate) fn core_preview(&self) -> &Preview {
        &self.core.preview
    }

    pub fn player(&self) -> &Player {
        &self.player
    }

    // Project

    pub fn project(&self) -> Arc<Project> {
        self.core.project()
    }

    pub fn revision(&self) -> u64 {
        self.core.editor.lock().revision()
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.core.path.lock().clone()
    }

    pub fn is_dirty(&self) -> bool {
        self.core.editor.lock().is_dirty()
    }

    /// A number that changes whenever another project is opened or made.
    pub fn project_id(&self) -> u64 {
        self.core.epoch.load(Ordering::Relaxed)
    }

    /// Which project is open and how far it is.
    pub fn seen(&self) -> Seen {
        let e = self.core.editor.lock();
        Seen { project: self.core.epoch.load(Ordering::Relaxed), revision: e.revision() }
    }

    /// True while the person drags something in the window.
    pub fn in_gesture(&self) -> bool {
        self.core.editor.lock().in_gesture()
    }

    /// Replaces the open project. Ask about unsaved changes first with [`Session::is_dirty`].
    pub fn create(&self, new: NewProject) {
        let _ = self.create_at(new, None);
    }

    /// Like `create`, but only when the open project is still the one that was seen, unchanged.
    pub fn create_at(&self, new: NewProject, seen: Option<Seen>) -> Result<(), OpenError> {
        let name = if new.name.trim().is_empty() { "Untitled".into() } else { new.name };
        self.replace(Project::with_settings(name, new.settings), vec![], None, false, seen)
    }

    /// `jobs` is what agents did in the film that comes in.
    fn replace(&self, project: Project, jobs: Vec<vv_core::control::Job>, path: Option<PathBuf>, dirty: bool, seen: Option<Seen>) -> Result<(), OpenError> {
        if seen.is_some_and(|s| s != self.seen()) {
            return Err(OpenError::Changed);
        }
        self.player.pause();
        self.jobs.cancel_all();
        let old = {
            let mut e = self.core.editor.lock();
            if seen.is_some_and(|s| s != Seen { project: self.core.epoch.load(Ordering::Relaxed), revision: e.revision() }) {
                return Err(OpenError::Changed);
            }
            // Agents, the person's settings and whether a person is there stay. What was held of the old film does not.
            let mut control = std::mem::take(e.control_mut());
            control.reset();
            control.remember(jobs);
            let old = e.project().uid.clone();
            *e = vv_core::Editor::new(project);
            *e.control_mut() = control;
            if dirty {
                e.mark_dirty();
            }
            self.core.epoch.fetch_add(1, Ordering::Relaxed);
            *self.core.path.lock() = path.clone();
            *self.core.snapshot.write() = e.project().clone();
            old
        };
        self.core.let_go(&old);
        self.know(&mut self.on_disk.lock(), None);
        self.desk.note(path.as_deref());
        self.core.autosave.lock().clear(&self.core.session);
        self.core.cache.clear();
        self.core.preview.clear();
        self.core.exact.clear();
        self.player.seek(0);
        self.player.refresh();
        self.core.bus.send(&Event::Opened);
        self.lighten(None, false);
        Ok(())
    }

    /// Opens a project file and replaces the open one.
    pub fn open(&self, path: &Path) -> Result<(), OpenError> {
        self.open_at(path, None)
    }

    /// Like `open`, but only when the open project is still the one that was seen, unchanged.
    pub fn open_at(&self, path: &Path, seen: Option<Seen>) -> Result<(), OpenError> {
        let path = std::path::absolute(path).map_err(|e| OpenError::Load(e.to_string()))?;
        let read = fingerprint(&path);
        let p = persist::load(&path).map_err(|e| OpenError::Load(e.to_string()))?;
        let (name, uid) = (p.name.clone(), p.uid.clone());
        let jobs = self.core.versions.read_journal(&uid, Some((&path, read)));
        self.replace(p, jobs, Some(path.clone()), false, seen)?;
        self.know(&mut self.on_disk.lock(), read);
        self.give_back();
        self.read_recordings();
        self.remember(&path, &name);
        if self.poster(&path).is_none() {
            self.make_poster(&path, self.core.snapshot.read().clone());
        }
        Ok(())
    }

    /// Reads the timecode, the date and the reel of files that came into the film before these were looked for. What is
    /// found counts as learnt: no undo step, and nothing changes when nothing is new. It waits a moment, so that whoever
    /// opened the film finds them there. A slow disk is read on in the background.
    fn read_recordings(&self) {
        let unread = |m: &&Arc<vv_core::MediaItem>| m.kind != MediaKind::Image && m.info.start.is_none() && m.info.recorded.is_none() && m.info.reel.is_none();
        let old: Vec<_> = self.project().media.iter().filter(unread).cloned().collect();
        if old.is_empty() {
            return;
        }
        let (core, epoch) = (self.core.clone(), self.core.epoch());
        let (done, ready) = std::sync::mpsc::channel();
        self.quiet.start(Ask { title: "Timecode".into(), kind: "recording", ..Default::default() }, move |h| {
            for m in &old {
                let path = Path::new(&m.path);
                let mut info = m.info.clone();
                if h.progress(0.0, "") && path.is_file() {
                    vv_media::read_recording(path, &mut info);
                }
                if info != m.info {
                    core.learn(epoch, m.id, &m.path, MediaPatch { info: Some(info), ..Default::default() });
                }
            }
            let _ = done.send(());
            Ok(Json::Null)
        });
        let _ = ready.recv_timeout(Duration::from_millis(250));
    }

    /// Opens a timeline of another editor as a new project: FCPXML, Final Cut or Premiere XML, OTIO or EDL.
    pub fn open_timeline(&self, path: &Path) -> Result<vv_interchange::Report, OpenError> {
        self.open_timeline_at(path, None)
    }

    /// Like `open_timeline`, but only when the open project is still the one that was seen, unchanged.
    pub fn open_timeline_at(&self, path: &Path, seen: Option<Seen>) -> Result<vv_interchange::Report, OpenError> {
        let text = std::fs::read(path).map_err(|e| OpenError::Load(format!("Could not read '{}': {e}", path.display())))?;
        let (mut p, mut report) = vv_interchange::import(&vv_interchange::decode(&text), path).map_err(|e| OpenError::Load(e.to_string()))?;
        for m in &mut p.media {
            let file = PathBuf::from(&m.path);
            if file.is_file()
                && let Ok(d) = media::describe(&file)
            {
                let m = Arc::make_mut(m);
                m.kind = d.kind;
                m.info = d.info;
            } else {
                report.changed.push(format!("'{}' was not found. Relink it in the media panel.", m.name));
            }
        }
        self.replace(p, vec![], None, true, seen)?;
        Ok(report)
    }

    /// Keeps in mind what the project file is like, here and for the copies of unsaved work.
    fn know(&self, on_disk: &mut Option<u64>, now: Option<u64>) {
        *on_disk = now;
        *self.core.base.lock() = now;
    }

    /// Says that this session is a window of the app. Other copies of the app then leave the project file alone that it has
    /// open.
    pub fn set_window(&self) {
        self.desk.set_window(self.path().as_deref());
    }

    /// The other windows of the app that are open now.
    pub fn other_windows(&self) -> Vec<crate::Window> {
        self.desk.others()
    }

    /// The name of this session among the copies of unsaved work: their files begin with it.
    pub fn name(&self) -> &str {
        &self.core.session
    }

    /// None saves to the current file, unless somebody else changed it in the meantime.
    pub fn save(&self, path: Option<&Path>) -> Result<PathBuf, String> {
        self.save_project(None, path)
    }

    /// Like `save`, but only the project with this number. For work that asked a question first: by the time of the answer
    /// another project may be open, and that one must never be written over the file.
    pub fn save_project(&self, project: Option<u64>, path: Option<&Path>) -> Result<PathBuf, String> {
        let other = || "Another project was opened in the meantime, so nothing was saved.".to_string();
        if project.is_some_and(|p| p != self.project_id()) {
            return Err(other());
        }
        let mut on_disk = self.on_disk.lock();
        // Nobody chose to replace the file when a copy without a window names its own one.
        let window = self.desk.is_window();
        let own = path.is_none() || !window && path.zip(self.path()).is_some_and(|(a, b)| canonical(a) == canonical(&b));
        let path = match path {
            Some(p) => {
                let mut p = std::path::absolute(p).map_err(|e| e.to_string())?;
                if p.extension().is_none_or(|e| e != persist::EXTENSION) {
                    let name = p.file_name().ok_or("Choose a file name.")?.to_string_lossy().into_owned();
                    p.set_file_name(format!("{name}.{}", persist::EXTENSION));
                }
                p
            }
            None => self.path().ok_or("Choose where to save the project.")?,
        };
        // From here to the end of the save, no other copy of the app writes this file.
        let _turn = self.desk.turn(&path);
        if !(own && window) && self.desk.taken(&path) {
            return Err(format!("'{}' is open in a window of V-O-U-Y VIDEO, so nothing was written to it. Save under another name, or work in that window.", path.display()));
        }
        if own && let (Some(was), Some(is)) = (*on_disk, fingerprint(&path)) && was != is {
            return Err(format!("'{}' was changed by another program or window since it was opened here. Save under another name, so that neither version is lost.", path.display()));
        }
        if self.project().name == "Untitled"
            && let Some(name) = path.file_stem().map(|s| s.to_string_lossy().into_owned())
        {
            let mut e = self.core.editor.lock();
            if project.is_none_or(|p| p == self.core.epoch.load(Ordering::Relaxed)) {
                let _ = e.amend(&Command::RenameProject { name });
                *self.core.snapshot.write() = e.project().clone();
            }
        }
        let (project, jobs, revision) = {
            let e = self.core.editor.lock();
            // Another project comes in under this lock, so from here on the copy in hand is the one that was asked for.
            if project.is_some_and(|p| p != self.core.epoch.load(Ordering::Relaxed)) {
                return Err(other());
            }
            (e.project().clone(), e.control().jobs().to_vec(), e.revision())
        };
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("Could not create the folder '{}': {e}", d.display()))?;
        }
        // What agents changed is written down with the film it belongs to, whenever the program ends.
        let _ = self.core.versions.write_next(&project.uid, &path, fingerprint(&path), &jobs);
        let saved = persist::save(&project, &path);
        self.core.versions.settle(&project.uid, &jobs, saved.is_ok());
        saved.map_err(|e| format!("Could not save to '{}': {e}", path.display()))?;
        self.know(&mut on_disk, fingerprint(&path));
        drop(on_disk);
        self.desk.note(Some(&path));
        let copies = self.core.autosave.lock();
        let clean = {
            let mut e = self.core.editor.lock();
            if e.revision() == revision {
                e.mark_saved();
            }
            *self.core.path.lock() = Some(path.clone());
            !e.is_dirty()
        };
        // Copies of an edit that came in during the save are still needed.
        if clean {
            copies.clear(&self.core.session);
        }
        drop(copies);
        self.remember(&path, &project.name);
        self.make_poster(&path, project);
        self.core.bus.send(&Event::Saved { path: path.clone() });
        Ok(path)
    }

    fn recent_file(&self) -> PathBuf {
        self.folders.config.join("recent.json")
    }

    fn read_recent(&self) -> Vec<RecentEntry> {
        std::fs::read(self.recent_file()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
    }

    fn remember(&self, path: &Path, name: &str) {
        let mut list = self.read_recent();
        list.retain(|r| r.path != path);
        list.insert(0, RecentEntry { path: path.to_path_buf(), name: name.into(), time: now() });
        list.truncate(40);
        let _ = std::fs::create_dir_all(&self.folders.config);
        if let Ok(d) = serde_json::to_vec_pretty(&list) {
            let _ = persist::write_atomic(&self.recent_file(), &d);
        }
    }

    /// Projects opened lately, newest first: path, name, seconds since 1970. Deleted ones are left out.
    pub fn recent(&self) -> Vec<(PathBuf, String, u64)> {
        self.read_recent().into_iter().filter(|r| r.path.is_file()).map(|r| (r.path, r.name, r.time)).collect()
    }

    pub fn forget_recent(&self, path: &Path) {
        let mut list = self.read_recent();
        list.retain(|r| r.path != path);
        if let Ok(d) = serde_json::to_vec_pretty(&list) {
            let _ = persist::write_atomic(&self.recent_file(), &d);
        }
    }

    fn poster_file(&self, project: &Path) -> PathBuf {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        project.hash(&mut h);
        self.folders.cache.join("posters").join(format!("{:016x}.jpg", h.finish()))
    }

    /// A picture of a saved project for the start page.
    pub fn poster(&self, project: &Path) -> Option<PathBuf> {
        Some(self.poster_file(project)).filter(|p| p.is_file())
    }

    fn make_poster(&self, path: &Path, project: Arc<Project>) {
        let (file, core) = (self.poster_file(path), Arc::downgrade(&self.core));
        self.quiet.start(Ask { title: "Poster".into(), kind: "poster", ..Default::default() }, move |_| {
            let core = core.upgrade().ok_or("closed")?;
            let s = project.active();
            if s.duration() == 0 {
                return Ok(Json::Null);
            }
            let options = vv_render::Options { scale: (480.0 / s.settings.width as f32).min(1.0), draft: true, transparent: false, sdr_preview: true };
            let f = core.preview.render(&project, s.id, s.duration() / 3, options);
            let data = vv_media::encode_image(&f, "jpg", 85).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
            persist::write_atomic(&file, &data).map_err(|e| e.to_string())?;
            Ok(Json::Null)
        });
    }

    /// Unsaved work left by a crash. Leaves out copies of windows that are still open.
    pub fn leftovers(&self) -> Vec<persist::Recovered> {
        self.core
            .autosave
            .lock()
            .leftovers()
            .into_iter()
            .filter(|r| !r.file.file_name().unwrap_or_default().to_string_lossy().starts_with(&self.core.session))
            .collect()
    }

    pub fn recover(&self, file: &Path) -> Result<(), OpenError> {
        self.recover_at(file, None)
    }

    /// Like `recover`, but only when the open project is still the one that was seen, unchanged.
    pub fn recover_at(&self, file: &Path, seen: Option<Seen>) -> Result<(), OpenError> {
        let (p, original, base) = Autosave::recover_on(file).map_err(|e| OpenError::Load(e.to_string()))?;
        let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let disk = original.as_deref().and_then(fingerprint);
        // Copies of older versions do not say what they began with. Then the times tell.
        let newer = if base.is_some() { disk.is_some() && disk != base } else { original.as_deref().and_then(time).zip(time(file)).is_some_and(|(o, c)| o > c) };
        // Copies of older versions have no list of their own. Then the one of the saved film is the nearest.
        let jobs = self.core.autosave.lock().jobs(file).unwrap_or_else(|| self.core.versions.read_journal(&p.uid, original.as_deref().map(|o| (o, disk))));
        self.replace(p, jobs, original, true, seen)?;
        self.give_back();
        self.read_recordings();
        // When the project was saved after this copy was made, a plain save must not write over it.
        self.know(&mut self.on_disk.lock(), if newer { Some(0) } else { disk });
        // The old copy goes when the new one is on the disk, not before.
        if self.keep_unsaved().is_ok() {
            self.discard(file);
        }
        Ok(())
    }

    /// Writes a copy of unsaved work at once, for a program that is about to end. It is offered like work after a crash.
    pub fn keep_unsaved(&self) -> std::io::Result<()> {
        if self.is_dirty() {
            let copies = self.core.autosave.lock();
            let (project, jobs) = self.core.with_jobs();
            copies.write(&self.core.session, &project, &jobs, self.path().as_deref(), *self.core.base.lock())?;
        }
        Ok(())
    }

    /// Deletes a leftover copy and its older versions.
    pub fn discard(&self, file: &Path) {
        if let Some(session) = file.file_name().and_then(|n| n.to_str()).and_then(|n| n.rsplit_once('_')).map(|n| n.0) {
            self.core.autosave.lock().clear(session);
        }
    }

    // Editing. `who` is "user", "assistant" or an agent's name.

    fn changed(&self, who: &str, revision: u64, label: String) {
        self.player.edited();
        self.core.bus.send(&Event::Project { revision, who: who.into(), label });
    }

    fn edit<T>(&self, who: &str, f: impl FnOnce(&mut vv_core::Editor) -> EditResult<T>) -> EditResult<T> {
        self.held(who, |e| {
            e.set_author(who);
            if who == vv_core::editor::PERSON { f(e) } else { e.under_gesture(f) }
        })
    }

    /// Runs `f` on the editor and tells everyone what changed by it: the film, who holds it, or both. A refused change can
    /// still change who holds what, as when an agent's first try raises a question for the person.
    pub(crate) fn held<T>(&self, who: &str, f: impl FnOnce(&mut vv_core::Editor) -> T) -> T {
        let (out, film, control) = {
            let mut e = self.core.editor.lock();
            let before = (e.revision(), e.control().revision(), e.steps_made());
            let out = f(&mut e);
            *self.core.snapshot.write() = e.project().clone();
            // A change that is no step, such as the id a film gets with its first version, has no name.
            let label = if e.steps_made() == before.2 { String::new() } else { e.history().0.last().map(|l| l.to_string()).unwrap_or_default() };
            let film = (e.revision() != before.0).then(|| (e.revision(), label));
            (out, film, (e.control().revision() != before.1).then(|| e.control().revision()))
        };
        if let Some((revision, label)) = film {
            self.changed(who, revision, label);
        }
        if let Some(revision) = control {
            self.core.bus.send(&Event::Control { revision });
        }
        out
    }

    pub(crate) fn core_editor(&self) -> parking_lot::MutexGuard<'_, vv_core::Editor> {
        self.core.editor.lock()
    }

    pub fn apply(&self, who: &str, command: Command) -> EditResult<Outcome> {
        self.edit(who, |e| e.apply(command))
    }

    /// All commands become one undo step, or none run.
    pub fn apply_all(&self, who: &str, label: &str, commands: Vec<Command>) -> EditResult<Outcome> {
        self.edit(who, |e| {
            e.transact(label, |t| {
                for c in commands {
                    t.apply(c)?;
                }
                Ok(t.outcome().clone())
            })
        })
    }

    /// Like `apply_all`, but only when the project is still at `revision`. For agents that looked at it earlier.
    pub fn apply_at(&self, who: &str, label: &str, commands: Vec<Command>, revision: u64) -> EditResult<Outcome> {
        self.edit(who, |e| {
            if e.revision() != revision {
                return Err(EditError::Invalid(format!("The project changed since revision {revision}. It is now at revision {}. Read it again before you edit.", e.revision())));
            }
            e.transact(label, |t| {
                for c in commands {
                    t.apply(c)?;
                }
                Ok(t.outcome().clone())
            })
        })
    }

    /// Tries commands on a copy and returns the result without changing anything.
    pub fn preview(&self, commands: &[Command]) -> EditResult<(Project, Outcome)> {
        let mut e = vv_core::Editor::new((*self.project()).clone());
        let out = e.transact("Preview", |t| {
            for c in commands {
                t.apply(c.clone())?;
            }
            Ok(t.outcome().clone())
        })?;
        Ok(((**e.project()).clone(), out))
    }

    pub fn begin_gesture(&self, label: &str) {
        self.core.editor.lock().begin_gesture(label);
    }

    /// Runs commands from the state at the start of the gesture, for live dragging.
    pub fn gesture(&self, commands: &[Command]) -> EditResult<Outcome> {
        let (out, revision) = {
            let mut e = self.core.editor.lock();
            let out = e.gesture(commands);
            *self.core.snapshot.write() = e.project().clone();
            (out, e.revision())
        };
        self.changed("user", revision, String::new());
        out
    }

    pub fn end_gesture(&self) {
        let _ = self.edit("user", |e| {
            e.end_gesture();
            Ok(())
        });
    }

    pub fn cancel_gesture(&self) {
        let revision = {
            let mut e = self.core.editor.lock();
            e.cancel_gesture();
            *self.core.snapshot.write() = e.project().clone();
            e.revision()
        };
        self.changed("user", revision, String::new());
    }

    fn step(&self, who: &str, f: impl FnOnce(&mut vv_core::Editor) -> EditResult<Option<String>>, word: &str) -> EditResult<Option<String>> {
        let (label, revision, control) = {
            let mut e = self.core.editor.lock();
            let before = e.control().revision();
            let Some(label) = f(&mut e)? else { return Ok(None) };
            *self.core.snapshot.write() = e.project().clone();
            (label, e.revision(), (e.control().revision() != before).then(|| e.control().revision()))
        };
        self.changed(who, revision, format!("{word} {label}"));
        if let Some(revision) = control {
            self.core.bus.send(&Event::Control { revision });
        }
        Ok(Some(label))
    }

    /// The person's undo: takes back the latest step that the person made. None when there is none, or when it cannot go
    /// back alone: `undo_as("user")` says why.
    pub fn undo(&self) -> Option<String> {
        self.undo_as(vv_core::editor::PERSON).ok().flatten()
    }

    pub fn redo(&self) -> Option<String> {
        self.redo_as(vv_core::editor::PERSON).ok().flatten()
    }

    /// Takes back the latest step that `who` made. Steps of others stay. Refused with a sentence when a later step of
    /// someone else changed the same part.
    pub fn undo_as(&self, who: &str) -> EditResult<Option<String>> {
        self.step(who, |e| e.undo_by(who), "Undo")
    }

    pub fn redo_as(&self, who: &str) -> EditResult<Option<String>> {
        self.step(who, |e| e.redo_by(who), "Redo")
    }

    /// Undo labels oldest first, then redo labels.
    pub fn history(&self) -> (Vec<String>, Vec<String>) {
        let e = self.core.editor.lock();
        let (u, r) = e.history();
        (u.into_iter().map(String::from).collect(), r.into_iter().map(String::from).collect())
    }

    /// Like `history`, with who made each step and when.
    pub fn steps(&self) -> (Vec<vv_core::StepInfo>, Vec<vv_core::StepInfo>) {
        self.core.editor.lock().steps()
    }

    // Media

    /// Reads file details and adds them. Folders are searched. Blocks while files are probed.
    pub fn import(&self, who: &str, paths: &[PathBuf], bin: Option<Id>) -> ImportOutcome {
        let mut files = vec![];
        for p in paths {
            if p.is_dir() { files.extend(media::walk(p)) } else { files.push(p.clone()) }
        }
        let mut out = ImportOutcome::default();
        let project = self.project();
        let known: HashMap<PathBuf, Id> = project.media.iter().map(|m| (canonical(Path::new(&m.path)), m.id)).collect();
        let mut seen = HashSet::new();
        files.retain(|f| {
            let c = canonical(f);
            if let Some(id) = known.get(&c) {
                out.existing.push(*id);
                return false;
            }
            seen.insert(c)
        });
        let found: Vec<(PathBuf, Result<MediaItem, String>)> = files.into_par_iter().map(|f| (f.clone(), media::describe(&f))).collect();
        let mut commands = vec![];
        for (path, r) in found {
            match r {
                Ok(mut m) => {
                    m.bin = bin;
                    commands.push(Command::AddMedia { item: Box::new(m) });
                }
                Err(e) => out.failed.push((path, e)),
            }
        }
        if commands.is_empty() {
            return out;
        }
        let n = commands.len();
        match self.apply_all(who, &if n == 1 { "Import 1 file".into() } else { format!("Import {n} files") }, commands) {
            Ok(o) => out.added = o.created,
            Err(e) => out.failed.extend(paths.iter().map(|p| (p.clone(), e.to_string()))),
        }
        for id in &out.added {
            self.read_peaks(*id, true);
            if self.auto.load(Ordering::Relaxed) {
                self.start_analysis(*id, "", true);
            }
        }
        if !out.added.is_empty() {
            self.lighten(Some(out.added.clone()), false);
        }
        out
    }

    /// Finds shots, faces and beats by itself after every import.
    pub fn set_auto_analyse(&self, on: bool) {
        self.auto.store(on, Ordering::Relaxed);
    }

    /// Settings that fit a media item, for a sequence that takes its shape from the first clip.
    pub fn settings_for(&self, media: Id) -> Option<SequenceSettings> {
        let p = self.project();
        let m = p.media(media).filter(|m| m.kind != MediaKind::Audio)?;
        let (width, height, rate) = media::fitting(&m.info);
        let base = &p.active().settings;
        let rate = if m.kind == MediaKind::Image { base.rate } else { rate };
        let color = match m.info.color_transfer.as_str() {
            "smpte2084" => ColorMode::Hdr10,
            "arib-std-b67" => ColorMode::Hlg,
            _ => ColorMode::Rec709,
        };
        Some(SequenceSettings { width, height, rate, color, ..base.clone() })
    }

    /// A small picture of a media item for the browser, from the quarter of a second after `seconds`. None until it is ready;
    /// an `Event::Media` follows. For the pictures along a clip use `media::moment` and `thumbnail_at`.
    pub fn thumbnail(&self, media: Id, seconds: f64, height: usize) -> Option<Arc<Frame>> {
        let p = self.project();
        let m = p.media(media)?;
        self.thumbs.get(m, &media::Moment::near(m, seconds), height)
    }

    /// The small picture for a moment that `media::moment` gave. None until it is ready; an `Event::Media` follows.
    pub fn thumbnail_at(&self, moment: &media::Moment, height: usize) -> Option<Arc<Frame>> {
        self.thumbs.get(self.project().media(moment.media)?, moment, height)
    }

    /// Waveform data. None until it is ready; an `Event::Media` follows.
    pub fn peaks(&self, media: Id) -> Option<Arc<vv_media::Peaks>> {
        self.read_peaks(media, false)
    }

    fn read_peaks(&self, media: Id, automatic: bool) -> Option<Arc<vv_media::Peaks>> {
        let p = self.project();
        let m = p.media(media).filter(|m| m.info.has_audio)?;
        let path = PathBuf::from(&m.path);
        let mut known = self.peaks.lock();
        if let Some(p) = known.get(&path) {
            if p.is_none() && !automatic
                && let Some(j) = self.quiet.under_way("waveform", media)
            {
                self.quiet.want(j);
            }
            return p.clone();
        }
        if !path.is_file() {
            return None;
        }
        known.insert(path.clone(), None);
        drop(known);
        let (me, dir) = (self.me.clone(), self.folders.cache.join("peaks"));
        self.quiet.start(Ask { title: "Waveform".into(), kind: "waveform", media: Some(media), automatic, ..Default::default() }, move |h| {
            let p = Arc::new(media::peaks(&path, &dir, &|x| h.progress(x, ""))?);
            if let Some(s) = me.upgrade() {
                s.peaks.lock().insert(path, Some(p));
                s.core.bus.send(&Event::Media { media });
            }
            Ok(Json::Null)
        });
        None
    }

    /// Points offline media at a new file, or searches a folder for every offline item. Returns how many were found.
    pub fn relink(&self, media: Option<Id>, path: &Path) -> Result<usize, String> {
        self.relink_as(PERSON, media, path)
    }

    /// Like `relink`, for whoever asked. Refused when `who` may not change the media of the film. It is no undo step: a file
    /// that was found stays found.
    pub fn relink_as(&self, who: &str, media: Option<Id>, path: &Path) -> Result<usize, String> {
        let p = self.project();
        if who != vv_core::editor::PERSON
            && let Some(m) = p.media.iter().find(|m| media.is_none_or(|id| id == m.id))
        {
            let trial = Command::UpdateMedia { id: m.id, patch: Box::new(MediaPatch { path: Some(format!("{}.other", m.path)), ..Default::default() }) };
            self.judge(who, &[trial]).map_err(|e| e.to_string())?;
        }
        let epoch = self.core.epoch.load(Ordering::Relaxed);
        let mut found: Vec<(Id, PathBuf)> = vec![];
        if path.is_dir() {
            let mut named: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for f in media::walk(path) {
                named.entry(file_name(&f.to_string_lossy()).to_lowercase()).or_default().push(f);
            }
            let used: HashSet<&Path> = p.media.iter().map(|m| Path::new(&m.path)).collect();
            let mut pairs = vec![];
            for m in p.media.iter().filter(|m| media.is_none_or(|id| id == m.id) && !Path::new(&m.path).is_file()) {
                let same_name = named.get(&file_name(&m.path).to_lowercase()).into_iter().flatten();
                // A file that another item shows is only right when it is the same one.
                pairs.extend(same_name.map(|f| (likeness(m, f), m, f)).filter(|(l, _, f)| l.0 || !used.contains(f.as_path())));
            }
            // Cameras give every card the same file names, so the best match gets the file.
            pairs.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, m, f) in pairs {
                if !found.iter().any(|(i, g)| *i == m.id || g == f && p.media(*i).is_some_and(|o| o.path != m.path)) {
                    found.push((m.id, f.clone()));
                }
            }
        } else {
            found.push((media.ok_or("Choose which media item this file belongs to.")?, path.to_path_buf()));
        }
        let trial = found.iter().map(|(id, f)| Command::UpdateMedia { id: *id, patch: Box::new(MediaPatch { path: Some(f.to_string_lossy().into_owned()), ..Default::default() }) }).collect();
        self.may(who, trial).map_err(|e| e.to_string())?;
        let (mut n, mut trouble) = (0, None);
        for (id, f) in found {
            let m = p.media(id).ok_or("That media item does not exist.")?;
            let d = match media::describe(&f) {
                Ok(d) if d.kind != m.kind && !(m.info.width == 0 && m.info.duration == 0.0) => Err(format!("'{}' is not the same kind of file as '{}'.", f.display(), m.name)),
                d => d,
            };
            let d = match d {
                Ok(d) => d,
                Err(e) => {
                    trouble.get_or_insert(e);
                    continue;
                }
            };
            let patch = MediaPatch { path: Some(d.path.clone()), info: Some(d.info), proxy: Some(String::new()), ..Default::default() };
            self.core.cache.forget(Path::new(&m.path));
            self.core.cache.forget(&f);
            if self.core.learn(epoch, id, &m.path, patch) {
                n += 1;
            }
        }
        if let Some(e) = trouble.filter(|_| n == 0) {
            return Err(e);
        }
        self.thumbs.retry();
        self.peaks.lock().clear();
        self.player.refresh();
        self.changed(who, self.revision(), "Relink".into());
        self.lighten(None, false);
        Ok(n)
    }

    pub fn is_offline(&self, media: Id) -> bool {
        self.project().media(media).is_some_and(|m| !self.core.cache.exists(Path::new(&m.path)))
    }

    // Pictures

    /// Renders one frame now. Blocks until it is done. Draft uses proxies and unfinished cut-outs.
    pub fn render_frame(&self, sequence: Id, frame: i64, options: vv_render::Options) -> Frame {
        self.render_project(&self.project(), sequence, frame, options)
    }

    /// Renders a frame of any project state, such as the result of a plan that is not applied yet.
    pub fn render_project(&self, project: &Project, sequence: Id, frame: i64, options: vv_render::Options) -> Frame {
        if options.draft { self.core.preview.render(project, sequence, frame, options) } else { self.core.exact.render(project, sequence, frame, options) }
    }

    /// Writes one frame as a picture file.
    pub fn save_still(&self, sequence: Id, frame: i64, path: &Path) -> Result<(), String> {
        let hdr = self.project().sequence(sequence).is_some_and(|s| s.settings.color != ColorMode::Rec709);
        let f = self.render_frame(sequence, frame, vv_render::Options { sdr_preview: hdr, ..Default::default() });
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        vv_media::write_image(path, &f).map_err(|e| e.to_string())
    }

    pub fn clip_box(&self, clip: Id, frame: i64) -> Option<vv_render::ClipBox> {
        self.core.preview.clip_box(&self.project(), clip, frame)
    }

    /// Where a point of the picture, in sequence pixels from the centre, lies on a clip: parts of its width and height from
    /// the top left, as masks and crops count them. Below 0 or above 1 is outside the clip.
    pub fn point_on_clip(&self, clip: Id, frame: i64, point: [f64; 2]) -> Option<[f64; 2]> {
        self.core.preview.on_layer(&self.project(), clip, frame, point)
    }

    pub fn clip_under(&self, sequence: Id, frame: i64, point: [f64; 2]) -> Option<Id> {
        self.core.preview.clip_at(&self.project(), sequence, frame, point)
    }

    /// Mixes part of a sequence. Blocks until it is done. Stereo at the sequence's rate.
    pub fn render_sound(&self, sequence: Id, from: i64, to: i64) -> Vec<f32> {
        let p = self.project();
        let Some(s) = p.sequence(sequence) else { return vec![] };
        let (a, b) = (s.settings.rate.sample(from, s.settings.sample_rate), s.settings.rate.sample(to, s.settings.sample_rate));
        let mut out = vec![0.0; (b - a).max(0) as usize * 2];
        let mut mixer = vv_audio::Mixer::new(Arc::new(crate::cache::Sound(self.core.cache.clone())));
        for (i, c) in out.chunks_mut(8192).enumerate() {
            mixer.render(&p, sequence, a + i as i64 * 4096, c);
        }
        out
    }

    // Background jobs. Each returns at once; follow it with events or `jobs`.

    pub fn jobs(&self) -> Vec<JobInfo> {
        self.jobs.list()
    }

    pub fn cancel_job(&self, id: JobId) {
        self.jobs.cancel(id);
    }

    /// Waits for a job. For scripts and tools, not for the window thread.
    pub fn wait_job(&self, id: JobId, progress: &dyn Fn(&JobInfo) -> bool) -> Option<JobInfo> {
        self.jobs.wait(id, progress)
    }

    /// Runs any work as a job, such as a generation with a provider.
    pub fn run_job(&self, title: &str, kind: &str, work: impl FnOnce(&JobHandle) -> Result<Json, String> + Send + 'static) -> JobId {
        self.jobs.start(Ask { title: title.into(), kind, ..Default::default() }, work)
    }

    /// Like `run_job`, for work that nobody asked for and nobody waits for, such as reading a film for the search. It runs
    /// after everything else, and it stands still inside `JobHandle::progress` while a film is exported and while playback
    /// drops pictures. When someone waits for it with `wait_job`, it goes on at once. Asking again for the same kind of work
    /// on the same media item returns the job that is under way.
    pub fn run_spare_job(&self, title: &str, kind: &str, media: Option<Id>, work: impl FnOnce(&JobHandle) -> Result<Json, String> + Send + 'static) -> JobId {
        if let Some(j) = media.and_then(|m| self.jobs.under_way(kind, m)) {
            return j;
        }
        self.jobs.start(Ask { title: title.into(), kind, media, automatic: true, ..Default::default() }, work)
    }

    /// Someone asks for work on a media item. When it goes on already, that job is theirs from now on.
    pub(crate) fn join(&self, kind: &str, media: Id) -> Option<JobId> {
        let j = self.jobs.under_way(kind, media)?;
        self.jobs.want(j);
        Some(j)
    }

    /// `ask.title` is what is done. The name of the media item is put behind it.
    pub(crate) fn media_job(&self, ask: Ask, work: impl FnOnce(&Arc<Core>, &MediaItem, u64, &JobHandle) -> Result<Json, String> + Send + 'static) -> JobId {
        let item = self.project().media(ask.media.unwrap_or(0)).cloned();
        let core = Arc::downgrade(&self.core);
        let epoch = self.core.epoch.load(Ordering::Relaxed);
        let title = format!("{} {}", ask.title, item.as_ref().map_or("", |m| &m.name)).trim().to_string();
        self.jobs.start(Ask { title, ..ask }, move |h| {
            let core = core.upgrade().ok_or("The project was closed.")?;
            let item = item.ok_or("That media item does not exist.")?;
            if !Path::new(&item.path).is_file() {
                return Err(format!("'{}' is offline. Relink it first.", item.name));
            }
            work(&core, &item, epoch, h)
        })
    }

    /// Shots, faces, silences, loudness and beats.
    pub fn analyse(&self, media: Id) -> JobId {
        self.join("analyse", media).unwrap_or_else(|| self.start_analysis(media, "", false))
    }

    fn start_analysis(&self, media: Id, who: &str, automatic: bool) -> JobId {
        self.media_job(Ask { title: "Analyse".into(), kind: "analyse", who, media: Some(media), automatic }, move |core, m, epoch, h| {
            let mut a = m.analysis.as_deref().cloned().unwrap_or_default();
            let path = Path::new(&m.path);
            let picture = m.kind != MediaKind::Audio;
            let part = if picture && m.info.has_audio { 0.7 } else { 1.0 };
            if picture {
                a.shots = vv_ai::shots::analyse(path, &|p, note| h.progress(p * part, note)).map_err(|e| e.to_string())?;
            }
            if m.info.has_audio {
                let base = if picture { part } else { 0.0 };
                core.hear_file(m, &mut a, &|p| h.progress(base + p * (1.0 - base), "Listening"))?;
            }
            let shots = a.shots.len();
            core.learn(epoch, media, &m.path, MediaPatch { analysis: Some(a.into()), ..Default::default() });
            Ok(json!({ "media": media, "shots": shots }))
        })
    }

    /// Analyses what planners need and is not known yet. Blocks. Returns false when stopped.
    pub fn ensure_analysis(&self, media: &[Id], progress: &dyn Fn(f64, &str) -> bool) -> bool {
        self.study(media, None, progress).is_ok()
    }

    /// The file a clip shows, the clip, the rate of its sequence, and the seconds the file is ahead of the clip's own time.
    fn clip_media(&self, clip: Id) -> Option<(Arc<MediaItem>, vv_core::Clip, vv_core::Rate, f64)> {
        let p = self.project();
        let (s, _, c) = p.find_clip(clip)?;
        let (id, offset) = media::source(&p, &c.content)?;
        Some((p.media(id)?.clone(), (**c).clone(), s.settings.rate, offset))
    }

    /// Asks before long work whether `who` may make such a change at the end of it. An agent that may not is told why, and
    /// the person gets its question, as with a change that is refused.
    fn may(&self, who: &str, commands: Vec<Command>) -> EditResult<()> {
        if who == PERSON {
            return Ok(());
        }
        self.edit(who, |e| {
            let before = e.project().clone();
            let mut trial = vv_core::Editor::new((*before).clone());
            let out = trial.transact("Try", |t| {
                for c in commands {
                    t.apply(c.signed(who))?;
                }
                Ok(t.outcome().clone())
            })?;
            let touch = vv_core::touch::between(&before, trial.project(), who, out.rippled);
            e.control_mut().judge(who, &touch, &before, false)
        })
    }

    /// Measures the camera shake of a clip and adds the stabiliser to it.
    pub fn stabilise(&self, clip: Id) -> JobId {
        self.start_stabilise(PERSON, clip)
    }

    /// Like `stabilise`, for whoever asked: "user", "assistant" or an agent's name. The change at the end carries that name,
    /// so `undo_as` takes it back. Refused before the measuring starts when `who` may not change the clip.
    pub fn stabilise_as(&self, who: &str, clip: Id) -> EditResult<JobId> {
        self.may_stabilise(who, clip)?;
        Ok(self.start_stabilise(who, clip))
    }

    fn may_stabilise(&self, who: &str, clip: Id) -> EditResult<()> {
        // One more stabiliser stands for the change, also on a clip that has one: its picture changes with the measuring.
        self.may(who, vec![Command::AddEffect { target: Target::Clip { id: clip }, kind: "stabilize".into(), params: Default::default(), index: Some(0) }])
    }

    fn start_stabilise(&self, who: &str, clip: Id) -> JobId {
        let found = self.clip_media(clip);
        let who = who.to_string();
        let me = self.me.clone();
        let media = found.as_ref().map_or(0, |f| f.0.id);
        self.media_job(Ask { title: "Stabilise".into(), kind: "stabilise", who: &who.clone(), media: Some(media), automatic: false }, move |core, m, _, h| {
            let (_, c, rate, offset) = found.ok_or("Choose a clip with video.")?;
            let fps = m.info.rate.fps();
            let start = c.src_in + offset;
            let from = (start * fps).floor().max(0.0) as usize;
            let to = ((start + c.source_span(rate)).min(m.info.duration) * fps).ceil() as usize;
            let path = Path::new(&m.path);
            let old = core.cache.camera_path(path);
            let mut moves = steps_of(old.as_deref(), to.max(from + 1));
            let mut r = VideoReader::open(path, ReadOptions::default()).map_err(|e| e.to_string())?;
            let mut before: Option<Arc<Frame>> = None;
            for i in from..to {
                let f = r.frame((i as f64 + 0.5) / fps, Some((640, 360)), ColorMode::Rec709).map_err(|e| e.to_string())?;
                moves[i] = before.map_or([0.0, 0.0, 0.0, 1.0], |b| vv_render::track::camera_step(&b, &f));
                before = Some(f);
                if !h.progress((i - from) as f64 / (to - from).max(1) as f64, "Following the camera") {
                    return Err("Cancelled".into());
                }
            }
            let s = me.upgrade().ok_or("The project was closed.")?;
            // The person may have taken the part back in the meantime.
            s.may_stabilise(&who, c.id).map_err(|e| e.to_string())?;
            core.cache.set_camera_path(path, add_up(fps, &moves)).map_err(|e| e.to_string())?;
            if s.project().find_clip(c.id).is_some_and(|(_, _, c)| c.effects.iter().any(|e| e.kind == "stabilize")) {
                s.player.refresh();
                s.changed(&who, s.revision(), String::new());
            } else {
                s.apply(&who, Command::AddEffect { target: Target::Clip { id: c.id }, kind: "stabilize".into(), params: Default::default(), index: Some(0) }).map_err(|e| e.to_string())?;
            }
            Ok(json!({ "clip": c.id }))
        })
    }

    /// Follows a point or area of a clip and writes keyframes. `center` and `size` are 0 to 1 across the picture.
    /// `target` is the id of another clip that should move along, or `mask.<id>` on the followed clip.
    pub fn track(&self, clip: Id, frame: i64, center: [f64; 2], size: [f64; 2], target: String) -> JobId {
        self.start_track(PERSON, clip, frame, center, size, target)
    }

    /// Like `track`, for whoever asked. The keyframes carry that name. Refused before the following starts when `who` may not
    /// change what should follow.
    pub fn track_as(&self, who: &str, clip: Id, frame: i64, center: [f64; 2], size: [f64; 2], target: String) -> EditResult<JobId> {
        if let Some((follows, path)) = followed(clip, &target).filter(|_| who != PERSON) {
            // Two keyframes with other values than now stand for the ones that will be found.
            let p = self.project();
            let (sequence, _, c) = p.find_clip(follows).ok_or(EditError::NotFound { what: "clip", id: follows })?;
            let now = vv_core::ops::read_param(c, &path).map_or([0.0; 2], |p| p.at(0.0, sequence.settings.rate.fps()).point());
            let key = |frame: i64, by: f64| Command::SetKey { clip: follows, path: path.clone(), frame, value: [now[0] + by, now[1] + by].into(), ease: None };
            self.may(who, vec![Command::ClearKeys { clip: follows, path: path.clone() }, key(0, 0.1), key(c.duration - 1, 0.2)])?;
        }
        Ok(self.start_track(who, clip, frame, center, size, target))
    }

    fn start_track(&self, who: &str, clip: Id, frame: i64, center: [f64; 2], size: [f64; 2], target: String) -> JobId {
        let found = self.clip_media(clip);
        let who = who.to_string();
        let me = self.me.clone();
        let media = found.as_ref().map_or(0, |f| f.0.id);
        self.media_job(Ask { title: "Follow in".into(), kind: "track", who: &who.clone(), media: Some(media), automatic: false }, move |_, m, _, h| {
            let (_, c, rate, offset) = found.ok_or("Choose a clip with video.")?;
            let at = frame - c.start;
            if at < 0 || at >= c.duration {
                return Err("Move the playhead over the clip first.".into());
            }
            let map = c.time_map(rate);
            let mut r = VideoReader::open(Path::new(&m.path), ReadOptions::default()).map_err(|e| e.to_string())?;
            let mut read = |local: i64| r.frame(map.at(local as f64) + offset, Some((960, 540)), ColorMode::Rec709).map_err(|e| e.to_string());
            let (center, size) = (center.map(|v| v as f32), size.map(|v| v as f32));
            let mut path: Vec<(i64, [f64; 2])> = vec![(at, center.map(f64::from))];
            let mut sures: Vec<(i64, f32)> = vec![(at, 1.0)];
            let first = read(at)?;
            let mut lost = None;
            let mut done = 0;
            let mut walk = |locals: Vec<i64>, path: &mut Vec<(i64, [f64; 2])>, read: &mut dyn FnMut(i64) -> Result<Arc<Frame>, String>| -> Result<(), String> {
                let mut t = PointTracker::new(&first, center, size);
                for l in locals {
                    let (p, sure) = t.next(&*read(l)?);
                    if sure < 0.25 {
                        lost = Some(l);
                        break;
                    }
                    path.push((l, p.map(f64::from)));
                    sures.push((l, sure));
                    done += 1;
                    if !h.progress(done as f64 / c.duration as f64, "Following") {
                        return Err("Cancelled".into());
                    }
                }
                Ok(())
            };
            walk((at + 1..c.duration).collect(), &mut path, &mut read)?;
            walk((0..at).rev().collect(), &mut path, &mut read)?;
            path.sort_by_key(|p| p.0);
            let s = me.upgrade().ok_or("The project was closed.")?;
            let p = s.project();
            let mut commands = vec![];
            let keys;
            let (id, name) = followed(c.id, &target).ok_or("Choose what should follow: a clip or a mask.")?;
            if target.starts_with("mask.") {
                commands.push(Command::ClearKeys { clip: id, path: name.clone() });
                for (l, v) in simplify(&path, 0.0008) {
                    commands.push(Command::SetKey { clip: id, path: name.clone(), frame: l, value: v.into(), ease: None });
                }
                keys = commands.len() - 1;
                let mask = target["mask.".len()..].parse().map_err(|_| "Choose what should follow: a clip or a mask.")?;
                commands.push(Command::UpdateMask { id: mask, patch: MaskPatch { sure: Some(sures), ..Default::default() } });
            } else {
                let (_, _, t) = p.find_clip(id).ok_or("The clip that should follow does not exist.")?;
                let on_screen: Vec<(i64, [f64; 2])> = path
                    .iter()
                    .filter_map(|(l, v)| {
                        let b = s.clip_box(c.id, c.start + l)?;
                        let mix = |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                        Some((c.start + l - t.start, mix(mix(b.corners[0], b.corners[1], v[0]), mix(b.corners[3], b.corners[2], v[0]), v[1])))
                    })
                    .filter(|(l, _)| (0..t.duration).contains(l))
                    .collect();
                let origin = on_screen.iter().min_by_key(|(l, _)| (l + t.start - frame).abs()).ok_or("The clips do not overlap in time.")?.1;
                let now = vv_core::ops::read_param(t, &name).map_or([0.0; 2], |p| p.at((frame - t.start) as f64, rate.fps()).point());
                commands.push(Command::ClearKeys { clip: id, path: name.clone() });
                for (l, v) in simplify(&on_screen, 0.6) {
                    commands.push(Command::SetKey { clip: id, path: name.clone(), frame: l, value: [now[0] + v[0] - origin[0], now[1] + v[1] - origin[1]].into(), ease: None });
                }
                keys = commands.len() - 1;
            }
            s.apply_all(&who, "Follow", commands).map_err(|e| e.to_string())?;
            Ok(json!({ "keys": keys, "lost_at": lost.map(|l| c.start + l) }))
        })
    }

    /// Lines up media by sound and makes a multicam.
    pub fn sync_multicam(&self, name: &str, media: Vec<Id>) -> JobId {
        self.start_sync(PERSON, name, media)
    }

    /// Like `sync_multicam`, for whoever asked. The multicam carries that name. Refused before the sound is read when `who`
    /// may not add one.
    pub fn sync_multicam_as(&self, who: &str, name: &str, media: Vec<Id>) -> EditResult<JobId> {
        let p = self.project();
        let angles: Vec<Angle> = media.iter().filter_map(|id| p.media(*id)).map(|m| Angle { name: m.name.clone(), media: m.id, offset: 0.0, sure: None }).collect();
        if angles.len() > 1 {
            self.may(who, vec![Command::AddMulticam { name: "Multicam".into(), angles, audio_angle: None }])?;
        }
        Ok(self.start_sync(who, name, media))
    }

    fn start_sync(&self, who: &str, name: &str, media: Vec<Id>) -> JobId {
        let (me, name, p, by) = (self.me.clone(), name.to_string(), self.project(), who.to_string());
        self.jobs.start(Ask { title: format!("Sync {}", if name.is_empty() { "cameras" } else { &name }), kind: "sync", who, ..Default::default() }, move |h| {
            let stands = crate::cameras::stand(&p, &media, h)?;
            let angles = stands.iter().zip(crate::cameras::offsets(&stands, None)).map(|(c, offset)| Angle { name: c.name.clone(), media: c.media, offset, sure: c.certain() }).collect();
            let audio_angle = crate::cameras::sound_from(&stands);
            let s = me.upgrade().ok_or("The project was closed.")?;
            let out = s.apply(&by, Command::AddMulticam { name: if name.is_empty() { "Multicam".into() } else { name }, angles, audio_angle }).map_err(|e| e.to_string())?;
            let starts: Vec<f64> = stands.iter().map(|c| c.start).collect();
            let notes: Vec<String> = stands.iter().filter_map(|c| c.doubt()).collect();
            Ok(json!({ "multicam": out.first(), "offsets": starts, "notes": notes, "cameras": stands }))
        })
    }

    pub fn install_model(&self, id: &str) -> JobId {
        let (dir, id) = (self.folders.models(), id.to_string());
        let name = vv_ai::models::catalog().iter().find(|m| m.id == id).map_or(id.as_str(), |m| m.name).to_string();
        self.jobs.start(Ask { title: format!("Download {name}"), kind: "download", ..Default::default() }, move |h| {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            vv_ai::models::install(&dir, &id, &|p, n| h.progress(p, n)).map_err(|e| e.to_string())?;
            Ok(json!({ "model": id }))
        })
    }

    /// Copies every used file next to a copy of the project, so the folder can move to another machine.
    pub fn collect(&self, folder: PathBuf) -> JobId {
        let p = self.project();
        self.jobs.start(Ask { title: "Collect files".into(), kind: "collect", ..Default::default() }, move |h| {
            let dir = folder.join("Media");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let mut copy = (*p).clone();
            let total: u64 = p.media.iter().map(|m| m.info.size_bytes.max(1)).sum();
            let (mut done, mut missing) = (0u64, vec![]);
            // Media that is in that folder already keeps its name, so that no copy is written over it.
            let here = canonical(&dir);
            let mut names: HashSet<String> = p.media.iter().filter(|m| canonical(Path::new(&m.path)).parent() == Some(here.as_path())).map(|m| file_name(&m.path).to_lowercase()).collect();
            for m in &mut copy.media {
                if !h.progress(done as f64 / total as f64, &m.name) {
                    return Err("Cancelled".into());
                }
                done += m.info.size_bytes.max(1);
                let from = PathBuf::from(&m.path);
                if !from.is_file() {
                    missing.push(m.name.clone());
                    continue;
                }
                let mut name = file_name(&m.path);
                let stays = canonical(&from).parent() == Some(here.as_path());
                if !stays && !names.insert(name.to_lowercase()) {
                    name = format!("{}-{name}", m.id);
                    names.insert(name.to_lowercase());
                }
                let to = copy_into(&from, &dir, &name, m.id).map_err(|e| format!("Could not copy '{}': {e}", m.name))?;
                let m = Arc::make_mut(m);
                m.path = to.to_string_lossy().into_owned();
                m.proxy = None;
            }
            let safe: String = p.name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect();
            let safe = if safe.trim().is_empty() { "Project" } else { safe.trim() };
            // A project that is already there stays as it is.
            let names = std::iter::once(safe.to_string()).chain((2..).map(|n| format!("{safe} {n}")));
            let file = names.map(|n| folder.join(format!("{n}.{}", persist::EXTENSION))).find(|f| !f.exists()).ok_or("Choose another folder.")?;
            persist::save(&copy, &file).map_err(|e| e.to_string())?;
            Ok(json!({ "project": file, "missing": missing }))
        })
    }

    // Assistant

    pub fn toolbox(&self) -> &dyn vv_ai::Toolbox {
        &self.tools
    }

    /// Applies a plan as one undo step. `keep` picks steps by index; None applies all.
    pub fn apply_plan(&self, who: &str, plan: &Plan, keep: Option<&[usize]>) -> EditResult<Outcome> {
        let project = self.project();
        if project.next_id != plan.base_next_id {
            return Err(EditError::Invalid("The project changed since this plan was made. Make the plan again.".into()));
        }
        let kept = |i: usize| keep.is_none_or(|k| k.contains(&i)) || plan.steps[i].required;
        // Ids that each step starts with when all steps run. Left-out steps leave holes, so later ones still fit.
        let mut starts = vec![];
        let mut probe = vv_core::Editor::new((*project).clone());
        probe.transact("Try", |t| {
            for s in &plan.steps {
                starts.push(t.project().next_id);
                for c in &s.commands {
                    t.apply(c.clone())?;
                }
            }
            Ok(())
        })?;
        let label = if plan.title.is_empty() { "Assistant edit" } else { &plan.title };
        self.edit(who, |e| {
            if e.project().next_id != plan.base_next_id {
                return Err(EditError::Invalid("The project changed since this plan was made. Make the plan again.".into()));
            }
            e.transact(label, |t| {
                for (i, s) in plan.steps.iter().enumerate().filter(|(i, _)| kept(*i)) {
                    t.reserve_ids(starts[i]);
                    for c in &s.commands {
                        t.apply(c.clone()).map_err(|x| EditError::Invalid(format!("'{}' could not be done without the steps you left out. {x}", s.title)))?;
                    }
                }
                Ok(t.outcome().clone())
            })
        })
    }

    // Export

    /// Adds a film to the queue, made from the project as it is now.
    pub fn export(&self, request: ExportRequest) -> Result<u64, String> {
        self.queue.add(request, self.project(), Default::default())
    }

    /// Exports a project as it was at some earlier moment, for a queue that holds films back.
    pub fn export_project(&self, project: Arc<Project>, request: ExportRequest) -> Result<u64, String> {
        self.queue.add(request, project, Default::default())
    }

    pub fn exports(&self) -> Vec<ExportJob> {
        self.queue.list()
    }

    pub fn cancel_export(&self, id: u64) {
        self.queue.cancel(id);
    }

    pub fn pause_export(&self, id: u64, paused: bool) {
        self.queue.pause(id, paused);
    }

    /// Forgets finished exports. Files stay.
    pub fn clear_exports(&self) {
        self.queue.clear(None);
    }

    pub fn wait_export(&self, id: u64, progress: &dyn Fn(&ExportJob) -> bool) -> Option<ExportJob> {
        self.queue.wait(id, progress)
    }

    /// Writes a sequence for another editor and says what will be lost.
    pub fn export_timeline(&self, format: vv_interchange::Format, sequence: Id, path: &Path) -> Result<vv_interchange::Report, String> {
        self.export_timeline_for(format, vv_interchange::Target::Any, sequence, path)
    }

    /// Like `export_timeline`, written the way one program reads it.
    pub fn export_timeline_for(&self, format: vv_interchange::Format, target: vv_interchange::Target, sequence: Id, path: &Path) -> Result<vv_interchange::Report, String> {
        let (text, report) = vv_interchange::export_for(format, target, &self.project(), sequence).map_err(|e| e.to_string())?;
        persist::write_atomic(path, text.as_bytes()).map_err(|e| format!("Could not write '{}': {e}", path.display()))?;
        Ok(report)
    }

    /// Reads a caption file onto a new caption track.
    pub fn import_captions(&self, who: &str, sequence: Id, path: &Path) -> Result<Outcome, String> {
        let p = self.project();
        let s = p.sequence(sequence).ok_or("That sequence does not exist.")?;
        let text = std::fs::read(path).map_err(|e| format!("Could not read '{}': {e}", path.display()))?;
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let lines = vv_interchange::read_captions(&vv_interchange::decode(&text), &ext, s.settings.rate).map_err(|e| e.to_string())?;
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned());
        self.apply(who, Command::SetCaptions { sequence, track: None, name, lines, style: Default::default() }).map_err(|e| e.to_string())
    }

    pub fn export_captions(&self, sequence: Id, track: Id, path: &Path) -> Result<(), String> {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "srt".into());
        let text = vv_interchange::write_captions(&self.project(), sequence, track, &ext).map_err(|e| e.to_string())?;
        persist::write_atomic(path, text.as_bytes()).map_err(|e| format!("Could not write '{}': {e}", path.display()))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.core.closing.store(true, Ordering::Relaxed);
        self.core.note_holders();
        self.player.close();
        self.queue.close();
        self.thumbs.close();
        if !self.core.editor.lock().is_dirty() {
            self.core.autosave.lock().clear(&self.core.session);
        }
    }
}

/// Writes a copy a few seconds after each burst of changes, and who holds a part as soon as that changes.
fn autosave(core: Weak<Core>) {
    let mut done = (0, 0);
    loop {
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(250));
            match core.upgrade() {
                Some(c) if !c.closing.load(Ordering::Relaxed) => c.note_holders(),
                _ => return,
            }
        }
        let Some(c) = core.upgrade() else { return };
        let copies = c.autosave.lock();
        let (project, jobs, path, state) = {
            let e = c.editor.lock();
            // Each project counts its revisions from one.
            let state = (c.epoch.load(Ordering::Relaxed), e.revision());
            if e.in_gesture() || !e.is_dirty() || state == done {
                continue;
            }
            (e.project().clone(), e.control().jobs().to_vec(), c.path.lock().clone(), state)
        };
        if copies.write(&c.session, &project, &jobs, path.as_deref(), *c.base.lock()).is_ok() {
            done = state;
        }
    }
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// How well a file fits an offline item of the same name: by its size, then by the folders it lies in.
fn likeness(m: &MediaItem, file: &Path) -> (bool, usize) {
    let there = file.to_string_lossy();
    let parts = |p: &str| p.rsplit(['/', '\\']).map(str::to_lowercase).collect::<Vec<_>>();
    let same = parts(&m.path).iter().zip(&parts(&there)).take_while(|(a, b)| a == b).count();
    let size = m.info.size_bytes > 0 && std::fs::metadata(file).is_ok_and(|d| d.len() == m.info.size_bytes);
    (size, same)
}

/// Copies a file into a folder without touching what is there. Returns where it is: under its own name, or another one when
/// that is taken by a different file.
fn copy_into(from: &Path, dir: &Path, name: &str, id: Id) -> std::io::Result<PathBuf> {
    let names = std::iter::once(name.to_string()).chain(std::iter::once(format!("{id}-{name}"))).chain((2..).map(|n| format!("{id}-{n}-{name}")));
    for name in names {
        let to = dir.join(&name);
        if to.exists() {
            if canonical(from) == canonical(&to) || same_bytes(from, &to)? {
                return Ok(to);
            }
            continue;
        }
        let part = dir.join(format!("{name}.part"));
        let done = std::fs::copy(from, &part).and_then(|_| std::fs::rename(&part, &to));
        if let Err(e) = done {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        return Ok(to);
    }
    unreachable!("the names never end")
}

fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    if std::fs::metadata(a)?.len() != std::fs::metadata(b)?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut x, mut y) = (vec![], vec![]);
    loop {
        x.clear();
        y.clear();
        (&mut a).take(1 << 20).read_to_end(&mut x)?;
        (&mut b).take(1 << 20).read_to_end(&mut y)?;
        if x != y || x.is_empty() {
            return Ok(x == y);
        }
    }
}

/// The clip that follows, and what of it moves: a mask of the followed clip, or the place of another clip.
fn followed(clip: Id, target: &str) -> Option<(Id, String)> {
    match target.strip_prefix("mask.") {
        Some(mask) => Some((clip, format!("mask.{mask}.center"))),
        None => Some((target.parse().ok()?, "transform.position".into())),
    }
}

/// The last part of a path from any system.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// Loudness, pauses and beats of a file. Reads in blocks, so long files need little memory for loudness.
pub(crate) fn listen(path: &Path, a: &mut Analysis, progress: &dyn Fn(f64) -> bool) -> Result<(), String> {
    const RATE: u32 = 48000;
    let mut r = vv_media::AudioReader::open(path, RATE).map_err(|e| e.to_string())?;
    let len = r.len();
    let mut meter = vv_audio::loudness::Meter::new(RATE);
    let mut mono = Vec::with_capacity(len.max(0) as usize / 3);
    let mut buf = vec![0.0; RATE as usize * 2 * 5];
    let mut at = 0;
    while at < len {
        r.read(at, &mut buf).map_err(|e| e.to_string())?;
        let n = ((len - at) as usize).min(buf.len() / 2);
        meter.push(&buf[..n * 2]);
        // 16 kHz is enough for pauses and beats.
        mono.extend(buf[..n * 2].chunks_exact(6).map(|c| c.iter().sum::<f32>() / 6.0));
        at += n as i64;
        if !progress(at as f64 / len as f64 * 0.8) {
            return Err("Cancelled".into());
        }
    }
    let loud = meter.result().integrated;
    a.loudness = loud.is_finite().then_some(loud);
    a.silences = vv_audio::analysis::silences(&mono, RATE / 3, &Default::default());
    if len < 20 * 60 * RATE as i64 {
        let b = vv_audio::analysis::beats(&mono, RATE / 3);
        // The number is kept in any case, so that nobody has to guess why there are no beats.
        a.beat_confidence = Some(b.confidence);
        if b.confidence > 0.2 && !b.beats.is_empty() {
            a.bpm = Some(b.bpm);
            a.beats = b.beats;
            a.downbeats = b.downbeats;
        }
    }
    progress(1.0);
    Ok(())
}

/// Turns summed camera motion back into the motion of each frame.
fn steps_of(path: Option<&CameraPath>, len: usize) -> Vec<[f32; 4]> {
    let mut out = vec![[0.0, 0.0, 0.0, 1.0]; len];
    let Some(p) = path else { return out };
    out.resize(len.max(p.steps.len()), [0.0, 0.0, 0.0, 1.0]);
    let mut before = [0.0, 0.0, 0.0, 1.0];
    for (o, s) in out.iter_mut().zip(&p.steps) {
        *o = [s[0] - before[0], s[1] - before[1], s[2] - before[2], s[3] / before[3].max(1e-6)];
        before = *s;
    }
    out
}

fn add_up(fps: f64, moves: &[[f32; 4]]) -> CameraPath {
    let mut sum = [0.0, 0.0, 0.0, 1.0];
    let steps = moves
        .iter()
        .map(|m| {
            sum = [sum[0] + m[0], sum[1] + m[1], sum[2] + m[2], sum[3] * m[3]];
            sum
        })
        .collect();
    CameraPath { fps, steps }
}

/// Drops keyframes that a straight line between their neighbours already gives.
fn simplify(path: &[(i64, [f64; 2])], reach: f64) -> Vec<(i64, [f64; 2])> {
    if path.len() < 3 {
        return path.to_vec();
    }
    let mut keep = vec![false; path.len()];
    keep[0] = true;
    keep[path.len() - 1] = true;
    let mut todo = vec![(0, path.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let (pa, pb) = (path[a], path[b]);
        let worst = (a + 1..b)
            .map(|i| {
                let t = (path[i].0 - pa.0) as f64 / (pb.0 - pa.0) as f64;
                let d = [0, 1].map(|k| path[i].1[k] - (pa.1[k] + (pb.1[k] - pa.1[k]) * t));
                (i, d[0].hypot(d[1]))
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = worst
            && d > reach
        {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    path.iter().zip(keep).filter(|k| k.1).map(|k| *k.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_motion_needs_two_keys() {
        let line: Vec<_> = (0..50).map(|i| (i, [i as f64, 2.0 * i as f64])).collect();
        assert_eq!(simplify(&line, 0.1).len(), 2);
        let bend: Vec<_> = (0..50).map(|i| (i, [i as f64, (i as f64 - 25.0).abs()])).collect();
        assert_eq!(simplify(&bend, 0.1).iter().map(|k| k.0).collect::<Vec<_>>(), [0, 25, 49]);
    }

    #[test]
    fn camera_motion_splits_and_joins() {
        let m = vec![[0.0, 0.0, 0.0, 1.0], [0.1, 0.0, 0.01, 1.1], [0.1, -0.2, 0.0, 0.9]];
        let p = add_up(30.0, &m);
        let back = steps_of(Some(&p), 5);
        assert_eq!(back.len(), 5);
        for (a, b) in m.iter().zip(&back) {
            assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6));
        }
    }
}
