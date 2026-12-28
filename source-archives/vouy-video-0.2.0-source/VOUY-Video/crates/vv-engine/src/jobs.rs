//! Work that runs in the background: analysis, light copies, transcripts, downloads.
//!
//! A job is asked for by someone, or it starts by itself. What started by itself waits while a brake is on, also when it is
//! half done, and goes on afterwards. As soon as someone waits for it, it counts as asked for.

use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vv_core::Id;

pub type JobId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// In the queue, or held back. The note says what it waits for.
    Waiting,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn is_over(self) -> bool {
        matches!(self, JobState::Done | JobState::Failed | JobState::Cancelled)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JobInfo {
    pub id: JobId,
    /// Such as "Listening to interview.mp4".
    pub title: String,
    /// proxy, analyse, transcribe, download, stabilise, track, sync, generate, look, check.
    pub kind: String,
    pub state: JobState,
    /// 0 to 1.
    pub progress: f64,
    pub note: String,
    pub error: Option<String>,
    /// Ids or other facts the job produced.
    pub result: serde_json::Value,
    /// Who asked for it: "user", "assistant" or an agent's name. Empty when that is not known.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub who: String,
    /// The media item it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<Id>,
    /// It started by itself. It waits while a film is exported and while playback cannot keep up.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
}

/// What a new job is about.
#[derive(Default)]
pub(crate) struct Ask<'a> {
    pub title: String,
    pub kind: &'a str,
    pub who: &'a str,
    pub media: Option<Id>,
    /// Nobody asked for it and nobody waits for it.
    pub automatic: bool,
}

/// Handed to a running job.
pub struct JobHandle {
    id: JobId,
    flags: Arc<Flags>,
    runner: Arc<Shared>,
}

impl JobHandle {
    /// Returns false when the job should stop. Does not return while the job is held back.
    pub fn progress(&self, part: f64, note: &str) -> bool {
        self.rest();
        let stop = self.flags.cancelled.load(Ordering::Relaxed);
        let mut send = None;
        {
            let mut s = self.runner.state.lock();
            if let Some(j) = s.list.iter_mut().find(|j| j.id == self.id) {
                let part = part.clamp(0.0, 1.0);
                if (part - j.progress).abs() >= 0.01 || part >= 1.0 && j.progress < 1.0 || j.note != note {
                    j.progress = part;
                    j.note = note.into();
                    send = Some(j.clone());
                }
            }
        }
        if let Some(j) = send {
            self.runner.changed.notify_all();
            (self.runner.notify)(&j);
        }
        !stop
    }

    /// Whether someone asked for the job or waits for it now.
    pub fn asked(&self) -> bool {
        self.flags.wanted.load(Ordering::Relaxed)
    }

    /// Waits while the brake is on, unless someone waits for this job.
    fn rest(&self) {
        loop {
            let mut s = self.runner.state.lock();
            let why = s.brake.filter(|_| !s.closing && !self.flags.wanted.load(Ordering::Relaxed) && !self.flags.cancelled.load(Ordering::Relaxed));
            let Some(j) = s.list.iter_mut().find(|j| j.id == self.id) else { return };
            // Several threads of one job may come here. The first one tells.
            let told = match why {
                Some(why) if j.state != JobState::Waiting || j.note != why => {
                    (j.state, j.note) = (JobState::Waiting, why.into());
                    j.clone()
                }
                Some(_) => {
                    self.runner.changed.wait(&mut s);
                    continue;
                }
                None if j.state == JobState::Waiting => {
                    (j.state, j.note) = (JobState::Running, String::new());
                    j.clone()
                }
                None => return,
            };
            drop(s);
            self.runner.changed.notify_all();
            (self.runner.notify)(&told);
        }
    }
}

type Work = Box<dyn FnOnce(&JobHandle) -> Result<serde_json::Value, String> + Send>;

#[derive(Default)]
struct Flags {
    cancelled: AtomicBool,
    /// Someone asked for the job or waits for it.
    wanted: AtomicBool,
}

struct Waiting {
    id: JobId,
    flags: Arc<Flags>,
    /// Jobs that started by themselves go in this order.
    rank: u8,
    work: Work,
}

impl Waiting {
    fn wanted(&self) -> bool {
        self.flags.wanted.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
struct State {
    next: JobId,
    list: Vec<JobInfo>,
    queue: VecDeque<Waiting>,
    flags: Vec<(JobId, Arc<Flags>)>,
    /// Why jobs that nobody waits for are held back.
    brake: Option<&'static str>,
    closing: bool,
}

impl State {
    /// Jobs at work now. The ones that are held back do not count.
    fn busy(&self) -> usize {
        self.list.iter().filter(|j| j.state == JobState::Running).count()
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    notify: Box<dyn Fn(&JobInfo) + Send + Sync>,
}

pub struct Jobs {
    shared: Arc<Shared>,
}

impl Jobs {
    /// `workers` threads do what someone asked for. `spare` more do what started by itself, and they give way to everything
    /// else on the computer. No more than `workers` jobs run at once when some of them started by themselves.
    pub fn new(workers: usize, spare: usize, notify: impl Fn(&JobInfo) + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared { state: Mutex::default(), changed: Condvar::new(), notify: Box::new(notify) });
        for i in 0..workers + spare {
            let s = shared.clone();
            std::thread::Builder::new().name(format!("job-{i}")).spawn(move || work(s, i < workers, workers)).expect("starting a worker thread");
        }
        Jobs { shared }
    }

    pub fn start(&self, ask: Ask, work: impl FnOnce(&JobHandle) -> Result<serde_json::Value, String> + Send + 'static) -> JobId {
        let Ask { title, kind, who, media, automatic } = ask;
        let info = {
            let mut s = self.shared.state.lock();
            s.next += 1;
            let id = s.next;
            let note = s.brake.filter(|_| automatic).unwrap_or_default().to_string();
            let info =
                JobInfo { id, title, kind: kind.into(), state: JobState::Waiting, progress: 0.0, note, error: None, result: serde_json::Value::Null, who: who.into(), media, automatic };
            s.list.push(info.clone());
            if s.list.len() > 200
                && let Some(i) = s.list.iter().position(|j| j.state.is_over())
            {
                s.list.remove(i);
            }
            let flags = Arc::new(Flags { wanted: (!automatic).into(), ..Default::default() });
            s.flags.push((id, flags.clone()));
            // A light copy helps at once. Measuring can wait.
            let w = Waiting { id, flags, rank: u8::from(kind != "proxy"), work: Box::new(work) };
            let at = s.queue.iter().position(|q| !q.wanted() && (!automatic || q.rank > w.rank)).unwrap_or(s.queue.len());
            s.queue.insert(at, w);
            info
        };
        self.shared.changed.notify_all();
        (self.shared.notify)(&info);
        info.id
    }

    pub fn list(&self) -> Vec<JobInfo> {
        self.shared.state.lock().list.clone()
    }

    /// The job of this kind for a media item that is not over yet, so that the same work is not done twice.
    pub fn under_way(&self, kind: &str, media: Id) -> Option<JobId> {
        let s = self.shared.state.lock();
        let goes_on = |id: JobId| s.flags.iter().any(|f| f.0 == id && !f.1.cancelled.load(Ordering::Relaxed));
        s.list.iter().find(|j| j.kind == kind && j.media == Some(media) && !j.state.is_over() && goes_on(j.id)).map(|j| j.id)
    }

    /// Someone waits for this job now, so it is not held back any more.
    pub fn want(&self, id: JobId) {
        {
            let mut s = self.shared.state.lock();
            let Some(f) = s.flags.iter().find(|f| f.0 == id).map(|f| f.1.clone()) else { return };
            if f.wanted.swap(true, Ordering::Relaxed) {
                return;
            }
            if let Some(w) = s.queue.iter().position(|q| q.id == id).and_then(|i| s.queue.remove(i)) {
                let at = s.queue.iter().position(|q| !q.wanted()).unwrap_or(s.queue.len());
                s.queue.insert(at, w);
            }
        }
        self.shared.changed.notify_all();
    }

    /// Holds back every job that nobody waits for, with the reason that is shown for it. None lets them go on.
    pub fn brake(&self, why: Option<&'static str>) {
        let mut told = vec![];
        {
            let mut s = self.shared.state.lock();
            if s.brake == why {
                return;
            }
            s.brake = why;
            // The ones at work tell it themselves as soon as they have stopped.
            let State { queue, list, .. } = &mut *s;
            for q in queue.iter().filter(|q| !q.wanted()) {
                if let Some(j) = list.iter_mut().find(|j| j.id == q.id) {
                    j.note = why.unwrap_or_default().into();
                    told.push(j.clone());
                }
            }
        }
        self.shared.changed.notify_all();
        for j in &told {
            (self.shared.notify)(j);
        }
    }

    pub fn cancel(&self, id: JobId) {
        let mut send = None;
        {
            let mut s = self.shared.state.lock();
            if let Some((_, f)) = s.flags.iter().find(|f| f.0 == id) {
                f.cancelled.store(true, Ordering::Relaxed);
            }
            if let Some(i) = s.queue.iter().position(|q| q.id == id) {
                s.queue.remove(i);
                s.flags.retain(|f| f.0 != id);
                if let Some(j) = s.list.iter_mut().find(|j| j.id == id) {
                    j.state = JobState::Cancelled;
                    send = Some(j.clone());
                }
            }
        }
        self.shared.changed.notify_all();
        if let Some(j) = send {
            (self.shared.notify)(&j);
        }
    }

    /// Stops a job that started by itself, unless someone waits for it by now.
    pub fn cancel_unwanted(&self, id: JobId) {
        let wanted = self.shared.state.lock().flags.iter().any(|f| f.0 == id && f.1.wanted.load(Ordering::Relaxed));
        if !wanted {
            self.cancel(id);
        }
    }

    pub fn cancel_all(&self) {
        for j in self.list().iter().filter(|j| !j.state.is_over()) {
            self.cancel(j.id);
        }
    }

    pub fn wait(&self, id: JobId, progress: &dyn Fn(&JobInfo) -> bool) -> Option<JobInfo> {
        self.wait_until(id, None, progress)
    }

    /// Like `wait`, until a moment at most. A job that is not over by then goes on.
    pub fn wait_until(&self, id: JobId, until: Option<std::time::Instant>, progress: &dyn Fn(&JobInfo) -> bool) -> Option<JobInfo> {
        self.want(id);
        let mut last = None;
        loop {
            let j = {
                let mut s = self.shared.state.lock();
                let mut j = s.list.iter().find(|j| j.id == id).cloned()?;
                if !j.state.is_over() && last.as_ref() == Some(&j) {
                    self.shared.changed.wait_for(&mut s, std::time::Duration::from_millis(100));
                    j = s.list.iter().find(|j| j.id == id).cloned()?;
                }
                j
            };
            if !progress(&j) {
                self.cancel(id);
            }
            if j.state.is_over() || until.is_some_and(|t| std::time::Instant::now() >= t) {
                return Some(j);
            }
            last = Some(j);
        }
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        let mut s = self.shared.state.lock();
        s.closing = true;
        s.queue.clear();
        for f in &s.flags {
            f.1.cancelled.store(true, Ordering::Relaxed);
        }
        drop(s);
        self.shared.changed.notify_all();
    }
}

/// One thread. It takes what someone asked for, or what started by itself, so a long analysis never blocks what the person
/// asked for.
fn work(shared: Arc<Shared>, asked: bool, most: usize) {
    if !asked {
        give_way();
    }
    loop {
        let (w, info) = {
            let mut s = shared.state.lock();
            loop {
                if s.closing {
                    return;
                }
                let free = asked || s.brake.is_none() && s.busy() < most;
                if let Some(i) = s.queue.iter().position(|q| q.wanted() == asked).filter(|_| free) {
                    let w = s.queue.remove(i).unwrap();
                    let Some(j) = s.list.iter_mut().find(|j| j.id == w.id) else { continue };
                    (j.state, j.note) = (JobState::Running, String::new());
                    break (w, j.clone());
                }
                shared.changed.wait(&mut s);
            }
        };
        shared.changed.notify_all();
        (shared.notify)(&info);
        let handle = JobHandle { id: w.id, flags: w.flags.clone(), runner: shared.clone() };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (w.work)(&handle))).unwrap_or_else(|_| Err("Something went wrong inside the app.".into()));
        let done = {
            let mut s = shared.state.lock();
            s.flags.retain(|f| f.0 != w.id);
            let Some(j) = s.list.iter_mut().find(|j| j.id == w.id) else { continue };
            match r {
                _ if w.flags.cancelled.load(Ordering::Relaxed) => j.state = JobState::Cancelled,
                Ok(v) => {
                    j.state = JobState::Done;
                    j.progress = 1.0;
                    j.result = v;
                }
                Err(e) => {
                    j.state = JobState::Failed;
                    j.error = Some(e);
                }
            }
            j.clone()
        };
        shared.changed.notify_all();
        (shared.notify)(&done);
    }
}

/// Lets every other thread of the computer go first. Decoders and encoders that this thread starts do the same on Linux.
/// It cannot be taken back, so a thread that did it only takes jobs that nobody waits for.
fn give_way() {
    lower(10);
}

/// The same by half, for a thread of its own that does long work somebody waits for: the window goes first, and other
/// programs do not stop it.
pub(crate) fn step_back() {
    lower(4);
}

fn lower(by: std::ffi::c_int) {
    use std::ffi::c_int;
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn setpriority(which: c_int, who: u32, priority: c_int) -> c_int;
        }
        // SAFETY: plain numbers. 0 is the calling thread, and a failure changes nothing.
        unsafe { setpriority(0, 0, by) };
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative: c_int) -> c_int;
        }
        // SAFETY: plain numbers. 0x11 is QOS_CLASS_UTILITY, 0x15 the default class, and a failure changes nothing.
        unsafe { pthread_set_qos_class_self_np(if by < 10 { 0x15 } else { 0x11 }, 0) };
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: c_int) -> c_int;
        }
        // SAFETY: the handle stands for the calling thread and needs no closing. -2 is THREAD_PRIORITY_LOWEST, -1 below normal.
        unsafe { SetThreadPriority(GetCurrentThread(), if by < 10 { -1 } else { -2 }) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    fn asked<'a>(title: &str, kind: &'a str) -> Ask<'a> {
        Ask { title: title.into(), kind, who: "user", ..Default::default() }
    }

    fn by_itself<'a>(title: &str, kind: &'a str) -> Ask<'a> {
        Ask { title: title.into(), kind, automatic: true, ..Default::default() }
    }

    fn until(what: &str, f: impl Fn() -> bool) {
        let began = Instant::now();
        while !f() {
            assert!(began.elapsed() < Duration::from_secs(10), "{what} took too long");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn jobs_run_report_and_cancel() {
        let seen = Arc::new(Mutex::new(vec![]));
        let s = seen.clone();
        let jobs = Jobs::new(2, 2, move |j| s.lock().push((j.id, j.state)));
        let a = jobs.start(asked("a", "x"), |h| {
            h.progress(0.5, "half");
            Ok(serde_json::json!(7))
        });
        assert_eq!(jobs.wait(a, &|_| true).unwrap().result, 7);
        let b = jobs.start(by_itself("b", "x"), |_| panic!("boom"));
        assert_eq!(jobs.wait(b, &|_| true).unwrap().state, JobState::Failed);
        let c = jobs.start(asked("c", "x"), |h| {
            while h.progress(0.1, "") {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err("stopped".into())
        });
        jobs.cancel(c);
        assert_eq!(jobs.wait(c, &|_| true).unwrap().state, JobState::Cancelled);
        assert!(seen.lock().contains(&(a, JobState::Done)));
    }

    /// Counts its steps until it is told to end.
    fn counting(n: &Arc<AtomicUsize>, end: &Arc<AtomicBool>) -> impl FnOnce(&JobHandle) -> Result<serde_json::Value, String> + Send + 'static {
        let (n, end) = (n.clone(), end.clone());
        move |h| {
            while !end.load(Ordering::Relaxed) && h.progress(0.5, "at work") {
                n.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(serde_json::Value::Null)
        }
    }

    #[test]
    fn what_nobody_waits_for_stops_and_goes_on() {
        let jobs = Jobs::new(3, 2, |_| {});
        let (n, end) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let state = |id: JobId| jobs.list().into_iter().find(|j| j.id == id).unwrap();
        let own: Vec<JobId> = (0..3).map(|i| jobs.start(by_itself(&format!("own {i}"), "analyse"), counting(&n, &end))).collect();
        until("work", || n.load(Ordering::Relaxed) > 5);
        until("two at once", || own.iter().filter(|j| state(**j).state == JobState::Running).count() == 2);

        jobs.brake(Some("Waits for the export"));
        until("a stop", || own.iter().all(|j| state(*j).state == JobState::Waiting && state(*j).note == "Waits for the export"));
        let before = n.load(Ordering::Relaxed);
        // What the person asks for starts at once, also more than one, and is not slowed down by the ones that wait.
        let (m, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let asked: Vec<JobId> = (0..3).map(|i| jobs.start(asked(&format!("asked {i}"), "analyse"), counting(&m, &stop))).collect();
        until("asked work", || asked.iter().all(|j| state(*j).state == JobState::Running));
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(n.load(Ordering::Relaxed), before, "held back work did not move");
        stop.store(true, Ordering::Relaxed);
        until("the end of asked work", || asked.iter().all(|j| state(*j).state == JobState::Done));

        // Someone begins to wait for one of them, so that one goes on alone.
        jobs.want(own[2]);
        until("the wanted one", || n.load(Ordering::Relaxed) > before + 5);
        assert_eq!(own.iter().map(|j| state(*j).state).collect::<Vec<_>>(), [JobState::Waiting, JobState::Waiting, JobState::Running]);
        // A job that is held back can be stopped.
        jobs.cancel(own[0]);
        until("a stopped job", || state(own[0]).state == JobState::Cancelled);

        jobs.brake(None);
        until("going on", || state(own[1]).state == JobState::Running && state(own[1]).note == "at work");
        end.store(true, Ordering::Relaxed);
        until("the end", || own[1..].iter().all(|j| state(*j).state == JobState::Done));
    }

    #[test]
    fn light_copies_come_before_measuring_and_what_is_asked_for_before_both() {
        let order = Arc::new(Mutex::new(vec![]));
        let jobs = Jobs::new(1, 1, |_| {});
        jobs.brake(Some("Waits"));
        let note = |what: &'static str| {
            let o = order.clone();
            move |_: &JobHandle| {
                o.lock().push(what);
                Ok(serde_json::Value::Null)
            }
        };
        jobs.start(by_itself("m", "analyse"), note("measure"));
        jobs.start(by_itself("c", "proxy"), note("copy"));
        let last = jobs.start(by_itself("s", "search"), note("search"));
        let asked = jobs.start(Ask { who: "Scout", ..asked("a", "analyse") }, note("asked"));
        assert_eq!(jobs.wait(asked, &|_| true).unwrap().who, "Scout");
        jobs.brake(None);
        until("the rest", || jobs.list().iter().find(|j| j.id == last).unwrap().state == JobState::Done);
        assert_eq!(*order.lock(), ["asked", "copy", "measure", "search"]);
    }

    #[test]
    fn closing_does_not_wait_for_held_work() {
        let jobs = Jobs::new(1, 1, |_| {});
        let (n, end) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let over = Arc::new(AtomicBool::new(false));
        let (work, o) = (counting(&n, &end), over.clone());
        jobs.start(by_itself("own", "analyse"), move |h| {
            let r = work(h);
            o.store(true, Ordering::Relaxed);
            r
        });
        until("work", || n.load(Ordering::Relaxed) > 0);
        jobs.brake(Some("Waits"));
        drop(jobs);
        until("the end", || over.load(Ordering::Relaxed));
    }
}
