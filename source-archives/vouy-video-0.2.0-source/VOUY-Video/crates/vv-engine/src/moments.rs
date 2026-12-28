//! Finds moments in the footage and the film of the open project.
//!
//! [`Finder`] keeps an [`vv_ai::search::Index`] up to date on a thread of its own: it follows every change of the project, reads the
//! words of new transcripts and the shots of new analyses, and keeps the words in the cache folder. A search never waits for it.
//! It answers with what is known and says how much is still to come.

use crate::session::{Event, Session, Subscription};
use crate::{JobInfo, JobState};
use parking_lot::{Condvar, Mutex, RwLock};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};
use vv_ai::search::{Found, Index, Page, Reading, print};
pub use vv_ai::search::{Counts, Moment, MomentKind, Place};
use vv_core::{MediaItem, MediaKind, Project};

/// What a search may spend on files that were not read yet, so that new words are found at once and typing stays quick.
const AT_ONCE: Duration = Duration::from_millis(12);
/// Words that are read in about a millisecond.
const FEW: usize = 3000;
/// Pages kept in the cache folder. A page of an hour of speech takes about 100 kB.
const KEPT: usize = 1000;

/// How much of the project a search cannot know yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Coming {
    /// Files whose words and shots are known but not in the search yet. That takes seconds at most; ask again soon.
    pub reading: usize,
    /// Files that are being looked at or listened to now, or wait for it.
    pub measuring: usize,
    /// How far those are together, 0 to 1.
    pub part: f64,
    /// Files with a picture that nobody looked at, and nobody is about to.
    pub unseen: usize,
    /// Files with sound whose words are not written down, and nobody is about to.
    pub unheard: usize,
}

impl Coming {
    /// True when the answer can change without anybody doing something.
    pub fn more(&self) -> bool {
        self.reading + self.measuring > 0
    }

    fn of(project: &Project, jobs: &[JobInfo], reading: usize) -> Coming {
        let open: Vec<&JobInfo> = jobs.iter().filter(|j| matches!(j.kind.as_str(), "analyse" | "transcribe") && !j.state.is_over()).collect();
        let busy = |kind: &str, m: &MediaItem| open.iter().any(|j| j.kind == kind && j.media == Some(m.id));
        let mut c = Coming { reading, ..Default::default() };
        for m in &project.media {
            let (look, hear) = (busy("analyse", m), busy("transcribe", m));
            c.measuring += usize::from(look || hear);
            c.unseen += usize::from(m.kind != MediaKind::Audio && m.analysis.is_none() && !look);
            c.unheard += usize::from(m.info.has_audio && m.transcript.is_none() && !hear);
        }
        let parts: Vec<f64> = open.iter().map(|j| if j.state == JobState::Running { j.progress } else { 0.0 }).collect();
        c.part = if parts.is_empty() { 1.0 } else { parts.iter().sum::<f64>() / parts.len() as f64 };
        c
    }
}

/// What a search found, and what it could not know yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Moments {
    /// Best first. At most the asked number of each kind.
    pub moments: Vec<Moment>,
    /// How many there are of each kind in all.
    pub counts: Counts,
    pub coming: Coming,
}

#[derive(Default)]
struct Desk {
    /// Something changed since the thread looked last.
    stale: bool,
    closing: bool,
}

struct Shared {
    index: RwLock<Index>,
    desk: Mutex<Desk>,
    wake: Condvar,
    folder: PathBuf,
}

impl Shared {
    fn stale(&self) {
        self.desk.lock().stale = true;
        self.wake.notify_all();
    }
}

/// Belongs to the subscription of a session, so it is dropped with it and ends the thread.
struct Bell(Arc<Shared>);

impl Drop for Bell {
    fn drop(&mut self) {
        self.0.desk.lock().closing = true;
        self.0.wake.notify_all();
    }
}

/// Keeps the search of one session ready.
pub struct Finder {
    shared: Arc<Shared>,
    session: Weak<Session>,
    _events: Subscription,
}

static ALL: Mutex<Vec<Arc<Finder>>> = Mutex::new(vec![]);

impl Finder {
    /// The finder of a session. The first call starts it, so call it when a window opens and the words are ready when they
    /// are asked for.
    pub fn of(session: &Arc<Session>) -> Arc<Finder> {
        let mut all = ALL.lock();
        if let Some(f) = all.iter().find(|f| std::ptr::eq(f.session.as_ptr(), Arc::as_ptr(session))) {
            return f.clone();
        }
        let shared = Arc::new(Shared {
            index: RwLock::default(),
            desk: Mutex::new(Desk { stale: true, closing: false }),
            wake: Condvar::new(),
            folder: session.folders().cache.join("moments"),
        });
        let bell = Bell(shared.clone());
        let events = session.subscribe(move |e| {
            if matches!(e, Event::Project { .. } | Event::Media { .. } | Event::Opened) {
                bell.0.stale();
            }
        });
        let f = Arc::new(Finder { shared: shared.clone(), session: Arc::downgrade(session), _events: events });
        let (s, me) = (Arc::downgrade(session), Arc::downgrade(&f));
        std::thread::Builder::new()
            .name("moments".into())
            .spawn(move || {
                work(&shared, &s);
                ALL.lock().retain(|f| !std::ptr::eq(Arc::as_ptr(f), me.as_ptr()));
            })
            .expect("starting a thread");
        all.push(f.clone());
        f
    }

    /// The best moments for what a person typed. Takes a few milliseconds and never waits for work in the background.
    pub fn find(&self, query: &str, limit: usize) -> Moments {
        let Some(session) = self.session.upgrade() else { return Moments::default() };
        let project = session.project();
        let left = self.catch_up(&project);
        let Found { moments, counts } = self.shared.index.read().find(query, limit);
        Moments { moments, counts, coming: Coming::of(&project, &session.jobs(), left) }
    }

    /// How much is still to come, without a search.
    pub fn coming(&self) -> Coming {
        let Some(session) = self.session.upgrade() else { return Coming::default() };
        let project = session.project();
        let left = self.catch_up(&project);
        Coming::of(&project, &session.jobs(), left)
    }

    /// Takes over a change that the thread has not come to yet, as far as it is small. Returns how many files are left.
    fn catch_up(&self, project: &Arc<Project>) -> usize {
        let began = Instant::now();
        let known = {
            let index = self.shared.index.read();
            index.knows(project).then(|| index.waiting())
        };
        let mut todo = known.unwrap_or_else(|| self.shared.index.write().follow(project));
        let mut left = todo.len();
        todo.retain(|m| m.transcript.as_ref().is_none_or(|t| t.words.len() < FEW));
        for m in todo {
            if began.elapsed() > AT_ONCE {
                break;
            }
            let r = Reading::of(&m, None);
            self.shared.index.write().put(r);
            left -= 1;
        }
        if left > 0 {
            self.shared.stale();
        }
        left
    }
}

impl Session {
    /// Searches the footage and the film: what is said, how shots look, names, and what is written in the film.
    ///
    /// At most `limit` moments of each kind, best first. It takes a few milliseconds, also while files are still being measured.
    pub fn moments(&self, query: &str, limit: usize) -> Moments {
        self.me().upgrade().map_or_else(Moments::default, |s| Finder::of(&s).find(query, limit))
    }
}

/// Follows the project until the session is gone.
fn work(shared: &Shared, session: &Weak<Session>) {
    loop {
        {
            let mut d = shared.desk.lock();
            while !d.stale && !d.closing {
                shared.wake.wait(&mut d);
            }
            if d.closing {
                return;
            }
            d.stale = false;
        }
        let Some(project) = session.upgrade().map(|s| s.project()) else { return };
        let todo = shared.index.write().follow(&project);
        let mut made = 0;
        for m in todo {
            if shared.desk.lock().closing {
                return;
            }
            let (r, new) = read(&m, &shared.folder);
            shared.index.write().put(r);
            made += usize::from(new);
        }
        if made > 0 {
            tidy(&shared.folder);
        }
        // While something is dragged the project changes with every movement of the hand.
        let mut d = shared.desk.lock();
        if !d.closing {
            shared.wake.wait_for(&mut d, Duration::from_millis(120));
        }
    }
}

/// Reads one file, with the words from the cache folder when they are kept there. True when they were not.
fn read(m: &Arc<MediaItem>, folder: &Path) -> (Reading, bool) {
    // Short ones are read as quickly as a file.
    let Some(t) = m.transcript.as_ref().filter(|t| t.words.len() >= FEW / 4) else { return (Reading::of(m, None), false) };
    let file = folder.join(format!("{:016x}.words", print(t)));
    let kept = std::fs::read(&file).ok().and_then(|d| Page::from_bytes(&d));
    let new = kept.is_none();
    let r = Reading::of(m, kept);
    if new && let Some(p) = r.page() {
        let _ = vv_core::persist::write_atomic(&file, &p.to_bytes());
    }
    (r, new)
}

/// Removes the oldest pages when there are too many.
fn tidy(folder: &Path) {
    let Ok(list) = std::fs::read_dir(folder) else { return };
    let mut files: Vec<(SystemTime, PathBuf)> =
        list.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "words")).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if files.len() > KEPT {
        files.sort();
        for (_, f) in &files[..files.len() - KEPT * 3 / 4] {
            let _ = std::fs::remove_file(f);
        }
    }
}
