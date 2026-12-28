//! Long work beside a window: how many threads it may take, readers and pictures of its own, and jobs that a later call
//! picks up again.

use crate::cache::{Sound, View};
use crate::jobs::{Ask, step_back};
use crate::session::{Core, Session};
use crate::{JobHandle, JobId, JobInfo};
use parking_lot::Mutex;
use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vv_core::{Analysis, Id, Project};
use vv_frame::Frame;
use vv_render::{Options, Renderer};

/// Pictures that long work keeps at a time. It hardly comes back to one.
const PICTURES: usize = 128 << 20;
const LAYERS: usize = 64 << 20;

struct Kept {
    kind: String,
    key: String,
    project: Arc<Project>,
    job: JobId,
}

/// Jobs whose result somebody still has to fetch.
#[derive(Default)]
pub(crate) struct Long {
    jobs: Mutex<Vec<Kept>>,
    /// Files that calls waited for since all that was asked for was known.
    studied: Mutex<Vec<Id>>,
    /// What was heard in files that nobody analysed.
    heard: Mutex<Vec<(String, Arc<Analysis>)>>,
}

/// Draws frames for long work with readers of its own, so that the window never waits for them.
pub struct Beside(Renderer);

impl Beside {
    /// One frame as the finished film shows it.
    pub fn render(&self, project: &Project, sequence: Id, frame: i64, options: Options) -> Frame {
        self.0.render(project, sequence, frame, options)
    }
}

impl Core {
    /// Threads that long work may take now. Playback keeps half of the computer, a film that is written nearly all.
    pub(crate) fn hands(&self) -> usize {
        let all = std::thread::available_parallelism().map_or(2, |n| n.get());
        let part = if self.exporting.load(Ordering::Relaxed) > 0 { 4 } else { 1 + self.plays() as usize };
        (all / part).max(1)
    }

    /// Mixes part of a sequence on several threads and hands it over in order, in samples. False when it ended early.
    pub(crate) fn hear(&self, project: &Project, sequence: Id, span: std::ops::Range<i64>, each: &mut dyn FnMut(&[f32]) -> bool) -> bool {
        let source: Arc<dyn vv_audio::SoundSource> = Arc::new(Sound(self.cache.clone()));
        thread_local!(static BACK: Cell<bool> = const { Cell::new(false) });
        let render = |m: &mut vv_audio::Mixer, at: i64, out: &mut [f32]| {
            // Only threads that were made for this mix. The thread of the caller goes on with other things.
            if !BACK.replace(true) && std::thread::current().name().is_some_and(|n| n.starts_with("mix-")) {
                step_back();
            }
            m.render(project, sequence, at, out);
            true
        };
        vv_audio::whole::hear_with(project, sequence, span, &|| self.hands(), &source, &render, each)
    }
}

impl Session {
    /// Threads that long work may take now: fewer while something plays or a film is written.
    pub fn hands(&self) -> usize {
        self.core().hands()
    }

    /// Mixes the frames from `span[0]` up to `span[1]` and hands the sound over in order, stereo at the sequence's rate.
    /// Blocks. `each` says whether to go on. False when it ended early.
    pub fn hear(&self, project: &Project, sequence: Id, span: [i64; 2], each: &mut dyn FnMut(&[f32]) -> bool) -> bool {
        let Some(s) = project.sequence(sequence) else { return false };
        let at = |f: i64| s.settings.rate.sample(f, s.settings.sample_rate);
        self.core().hear(project, sequence, at(span[0])..at(span[1]), each)
    }

    /// The mix of a few frames of any state of the film.
    pub fn sound_of(&self, project: &Project, sequence: Id, span: [i64; 2]) -> Vec<f32> {
        let mut out = vec![];
        self.hear(project, sequence, span, &mut |b| {
            out.extend_from_slice(b);
            true
        });
        out
    }

    /// Something to draw many frames with, in the full quality of the film. One decoder thread is enough where every thread
    /// has a part of its own.
    pub fn beside(&self) -> Beside {
        Beside(Renderer::with_memory(Arc::new(View { cache: self.cache().beside(PICTURES, 1), exact: true }), LAYERS))
    }

    /// Starts long work whose result a later call can fetch, or joins it. `key` holds what was asked besides the kind of
    /// work, and `same` says whether the work was begun for the film as it is now. Work that is done waits for
    /// [`Session::take_long_job`].
    pub fn long_job(
        &self,
        title: &str,
        kind: &str,
        key: &str,
        project: &Arc<Project>,
        same: &dyn Fn(&Project) -> bool,
        work: impl FnOnce(&JobHandle) -> Result<serde_json::Value, String> + Send + 'static,
    ) -> JobId {
        let mut kept = self.long.jobs.lock();
        let jobs = self.jobs.list();
        let state = |id: JobId| jobs.iter().find(|j| j.id == id).map(|j| j.state);
        kept.retain(|k| matches!(state(k.job), Some(s) if !s.is_over() || s == crate::JobState::Done));
        if let Some(k) = kept.iter().find(|k| k.kind == kind && k.key == key && (Arc::ptr_eq(&k.project, project) || same(&k.project))) {
            return k.job;
        }
        // The film changed, so nobody asks for what was begun before.
        for k in kept.extract_if(.., |k| k.kind == kind && k.key == key) {
            self.jobs.cancel(k.job);
        }
        let job = self.jobs.start(Ask { title: title.into(), kind, ..Default::default() }, work);
        kept.push(Kept { kind: kind.into(), key: key.into(), project: project.clone(), job });
        if kept.len() > 8 {
            kept.remove(0);
        }
        job
    }

    /// The result of this job was given to someone. The next call for the same work starts anew.
    pub fn take_long_job(&self, job: JobId) {
        self.long.jobs.lock().retain(|k| k.job != job);
    }

    /// Analyses what planners need and is not known yet, and waits until a moment at most. When that is over, the job at work
    /// comes back as the error, with the progress of all of them, and the jobs go on. None means that the caller stopped it.
    pub fn study(&self, media: &[Id], until: Option<Instant>, progress: &dyn Fn(f64, &str) -> bool) -> Result<(), Option<JobInfo>> {
        let p = self.project();
        let mut todo: Vec<Id> = vec![];
        for id in media {
            if !todo.contains(id) && p.media(*id).is_some_and(|m| m.analysis.is_none() && Path::new(&m.path).is_file()) {
                todo.push(*id);
            }
        }
        if todo.is_empty() {
            return Ok(());
        }
        // Files that an earlier call waited for count as well, or the progress would fall back with every call.
        let round = {
            let mut r = self.long.studied.lock();
            if r.iter().all(|id| p.media(*id).is_none_or(|m| m.analysis.is_some())) {
                r.clear();
            }
            let new: Vec<Id> = todo.iter().filter(|id| !r.contains(id)).copied().collect();
            r.extend(new);
            r.clone()
        };
        let jobs: Vec<(Id, JobId)> = todo.iter().map(|id| (*id, self.analyse(*id))).collect();
        // Several files are read at once, and a long one takes longer.
        let part = || {
            let list = self.jobs();
            let (mut done, mut all) = (0.0, 0.0);
            for id in &round {
                let weight = p.media(*id).map_or(0.0, |m| m.info.duration.max(1.0));
                let job = jobs.iter().find(|j| j.0 == *id).and_then(|j| list.iter().find(|l| l.id == j.1));
                done += weight * job.map_or(1.0, |j| if j.state.is_over() { 1.0 } else { j.progress });
                all += weight;
            }
            if all > 0.0 { (done / all).clamp(0.0, 1.0) } else { 0.0 }
        };
        for (i, (_, j)) in jobs.iter().enumerate() {
            let go = std::cell::Cell::new(true);
            let last = self.wait_job_until(*j, until, &|x| {
                go.set(progress(part(), &x.title));
                go.get()
            });
            if !go.get() {
                jobs[i..].iter().for_each(|j| self.cancel_job(j.1));
                return Err(None);
            }
            if let Some(mut j) = last.filter(|j| !j.state.is_over()) {
                j.progress = part();
                return Err(Some(j));
            }
        }
        Ok(())
    }

    /// Loudness, pauses and beats of a media item. For a video that nobody analysed only its sound is read, which takes a
    /// fraction of the time; the findings then stay in the cache folder and not in the project. Blocks.
    pub fn listen(&self, media: Id, progress: &dyn Fn(f64) -> bool) -> Result<Arc<Analysis>, String> {
        let p = self.project();
        let m = p.media(media).ok_or("That media item does not exist.")?;
        if let Some(a) = &m.analysis {
            return Ok(a.clone());
        }
        let key = crate::cache::file_key(Path::new(&m.path));
        if let Some(a) = self.long.heard.lock().iter().find(|h| h.0 == key).map(|h| h.1.clone()) {
            return Ok(a);
        }
        if !m.info.has_audio {
            return Err(format!("'{}' has no sound.", m.name));
        }
        let mut a = Analysis::default();
        self.core().hear_file(m, &mut a, progress)?;
        let a = Arc::new(a);
        let mut heard = self.long.heard.lock();
        heard.push((key, a.clone()));
        if heard.len() > 32 {
            heard.remove(0);
        }
        Ok(a)
    }

    /// Does `count` pieces of work on several threads of their own, with no more of them at work than [`Session::hands`]
    /// allows. The results come in order, without the pieces that gave none.
    pub fn spread<T: Send>(&self, count: usize, work: &(dyn Fn(usize) -> Option<T> + Sync)) -> Vec<T> {
        let (next, made) = (AtomicUsize::new(0), Mutex::new(vec![]));
        let run = |me: usize| {
            loop {
                while me > 0 && me >= self.hands() && next.load(Ordering::Relaxed) < count {
                    std::thread::sleep(Duration::from_millis(50));
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= count {
                    return;
                }
                if let Some(t) = work(i) {
                    made.lock().push((i, t));
                }
            }
        };
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8).min(count);
        std::thread::scope(|s| {
            for me in 0..threads {
                let run = &run;
                s.spawn(move || {
                    step_back();
                    run(me);
                });
            }
        });
        let mut made = made.into_inner();
        made.sort_by_key(|m| m.0);
        made.into_iter().map(|m| m.1).collect()
    }

    /// Like [`Session::wait_job`], but not longer than `until`. A job that is not over by then goes on.
    pub fn wait_job_until(&self, id: JobId, until: Option<Instant>, progress: &dyn Fn(&JobInfo) -> bool) -> Option<JobInfo> {
        self.jobs.wait_until(id, until, progress)
    }
}
