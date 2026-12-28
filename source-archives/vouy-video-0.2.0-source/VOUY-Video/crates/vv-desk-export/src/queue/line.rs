//! The line of films. The engine writes them one after the other. It also keeps the films that were only added to the queue;
//! their order, which the user can change, stands here until the queue is started.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, Global, RenderImage};
use vv_engine::media_io::is_pattern;
use vv_engine::render::Options;
use vv_engine::{ExportJob, ExportRequest, ExportState, Held, More, Parts, Session};

use crate::export::plan::{Learnt, guess_bytes, lesson, picture_size};
use crate::prefs;
use crate::state::{AppEvent, app};
use crate::ui::{Tone, drop_picture, has_message, to_image, toast, toast_with, untoast};

/// A film that was added and not started. The engine holds it with the project as it was then.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    /// The number of its export.
    pub id: u64,
    pub request: ExportRequest,
    /// Why it could not start.
    pub error: Option<String>,
}

pub struct Line {
    pub waiting: Vec<Waiting>,
    /// Waiting films start by themselves when their turn comes.
    pub on: bool,
    pictures: HashMap<String, Option<Arc<RenderImage>>>,
    told: HashSet<u64>,
    /// When a film was finished, for "written at 14:02".
    written: HashMap<u64, jiff::Timestamp>,
}

/// The name in the settings for what finished exports taught.
pub const LEARNT: &str = "export.learnt";

struct Current(Entity<Line>);

impl Global for Current {}

/// The last export of another film or of an earlier run. "Export again" would write the open film over its file.
struct Before(u64);

impl Global for Before {}

/// True when the export was asked for while the film that is open now was open.
pub fn of_this_film(id: u64, cx: &App) -> bool {
    cx.try_global::<Before>().is_none_or(|b| id > b.0)
}

/// An export that the program left when it was closed. It waits for a click.
pub fn unfinished(job: &ExportJob) -> bool {
    job.held == Some(Held::Left)
}

/// It is written now, or will be without another click.
fn open_now(job: &ExportJob) -> bool {
    !job.state.is_over() && job.held.is_none()
}

/// True when nothing is being written and nothing is about to be.
pub fn at_rest(session: &Session) -> bool {
    !session.exports().iter().any(open_now)
}

/// "3 of 41 parts are new", and which look makes them so. Nothing when every part is new, as in a first export.
pub fn parts_said(p: &Parts, over: bool) -> Option<String> {
    if let Some(why) = &p.whole {
        return Some(why.clone());
    }
    if let Some(why) = &p.because {
        return Some(why.clone());
    }
    let (new, are) = (p.all.saturating_sub(p.kept), if over { "were" } else { "are" });
    match (p.kept, new) {
        (0, _) => None,
        (_, 0) => Some("No part is new".into()),
        (_, 1) => Some(format!("1 of {} parts {} new", p.all, if over { "was" } else { "is" })),
        _ => Some(format!("{new} of {} parts {are} new", p.all)),
    }
}

/// Says once, when the first film is open, that exports of the last run are not finished. None of them begins here.
pub fn begin(cx: &mut App) {
    let mut told = false;
    cx.subscribe(&app(cx), move |state, e: &AppEvent, cx| {
        if !matches!(e, AppEvent::Opened) {
            return;
        }
        let first = !std::mem::replace(&mut told, true);
        let session = state.read(cx).session.clone();
        // The list may still be read from the drive.
        cx.set_global(Before(u64::MAX));
        let jobs = cx.background_executor().spawn(async move { session.exports() });
        cx.spawn(async move |cx| {
            let jobs = jobs.await;
            cx.update(|cx| cx.set_global(Before(jobs.iter().map(|j| j.id).max().unwrap_or(0))));
            if !first || !jobs.iter().any(|j| j.held.is_some()) {
                return;
            }
            // What the film itself has to say, such as files that are gone, comes first.
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if !cx.update(|cx| has_message(cx)) {
                    break;
                }
            }
            cx.update(|cx| {
                let s = app(cx).read(cx);
                // The queue says it itself while it is open.
                if s.frame.tool.as_deref() == Some("export") {
                    return;
                }
                let jobs = s.session.exports();
                if let Some(text) = left_words(&jobs) {
                    toast_with(Tone::Info, text, "Show", |_, cx| app(cx).update(cx, |s, cx| s.show_tool("export", cx)), cx);
                }
            });
        })
        .detach();
    })
    .detach();
}

fn left_words(jobs: &[ExportJob]) -> Option<String> {
    let of = |h: Held| jobs.iter().filter(|j| j.held == Some(h)).collect::<Vec<_>>();
    match (&of(Held::Left)[..], &of(Held::New)[..]) {
        ([], []) => None,
        ([one], _) => Some(format!("The export of {} is not finished.", one.name)),
        ([], [one]) => Some(format!("{} waits in the export queue.", one.name)),
        ([], many) => Some(format!("{} films wait in the export queue.", many.len())),
        (many, _) => Some(format!("{} exports are not finished.", many.len())),
    }
}

/// The files of films in the queue that are not written yet. Their names are taken too.
pub fn promised(cx: &App) -> Vec<PathBuf> {
    app(cx).read(cx).session.exports().into_iter().filter(|j| !j.state.is_over()).map(|j| j.request.path).collect()
}

/// True when a film was added and not started.
pub fn waits(cx: &App) -> bool {
    app(cx).read(cx).session.exports().iter().any(|j| j.held == Some(Held::New))
}

/// The queue. It is made the first time something asks for it and lives as long as the app.
pub fn line(cx: &mut App) -> Entity<Line> {
    if let Some(l) = cx.try_global::<Current>() {
        return l.0.clone();
    }
    let l = cx.new(Line::new);
    cx.set_global(Current(l.clone()));
    l
}

/// Moves the item with this id so that it stands before `before`, or at the end.
pub fn reorder(list: &mut Vec<Waiting>, id: u64, before: Option<u64>) {
    if Some(id) == before {
        return;
    }
    let Some(at) = list.iter().position(|w| w.id == id) else { return };
    let item = list.remove(at);
    let to = before.and_then(|b| list.iter().position(|w| w.id == b)).unwrap_or(list.len());
    list.insert(to, item);
}

/// Takes in what the engine holds and lets go of what it holds no more. The order of the others stays.
fn sync(list: &mut Vec<Waiting>, jobs: &[ExportJob]) {
    let held = |j: &&ExportJob| j.held == Some(Held::New);
    list.retain(|w| jobs.iter().filter(held).any(|j| j.id == w.id) || w.error.is_some() && jobs.iter().any(|j| j.id == w.id));
    for j in jobs.iter().filter(held) {
        if !list.iter().any(|w| w.id == j.id) {
            list.push(Waiting { id: j.id, request: j.request.clone(), error: None });
        }
    }
}

/// The key of a film's picture. It stays the same when the film goes from the list to the engine.
fn key(r: &ExportRequest) -> String {
    format!("{} {:?}", r.path.display(), r.range)
}

/// What is said when a film is finished. A film with a hole in it is not simply ready.
fn finished(job: &ExportJob) -> (Tone, String) {
    let note = job.note.trim();
    if note.is_empty() { (Tone::Good, format!("{} is ready.", job.name)) } else { (Tone::Warn, format!("{} was written, but look at it. {note}", job.name)) }
}

/// What is said when an export did not work.
fn failed(job: &ExportJob) -> String {
    format!("{} was not exported. {}", job.name, plain(job.error.as_deref().unwrap_or("Something went wrong.")))
}

/// An error in words that say what to do.
pub fn plain(error: &str) -> String {
    let e = error.to_lowercase();
    let help = if e.contains("no space left") || e.contains("disk full") {
        "The disk is full. Free some space or choose another folder, then try again."
    } else if e.contains("permission denied") || e.contains("access is denied") {
        "The app may not write to this folder. Choose another one."
    } else if e.contains("read-only") {
        "This disk is read only. Choose another folder."
    } else if e.contains("does not exist") && e.contains("sequence") {
        "The sequence was deleted before its turn came."
    } else {
        return error.trim().to_string();
    };
    help.into()
}

impl Line {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.subscribe(&app(cx), |l: &mut Self, _, e: &AppEvent, cx| match e {
            AppEvent::Export(job) => l.follow(job, cx),
            AppEvent::Opened => l.sync(cx),
            _ => {}
        })
        .detach();
        let mut l = Self { waiting: vec![], on: false, pictures: HashMap::new(), told: HashSet::new(), written: HashMap::new() };
        l.sync(cx);
        l
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        sync(&mut self.waiting, &app(cx).read(cx).session.exports());
        cx.notify();
    }

    /// Everything the engine has, without what was only added.
    pub fn jobs(&self, cx: &App) -> Vec<ExportJob> {
        app(cx).read(cx).session.exports().into_iter().filter(|j| !self.waiting.iter().any(|w| w.id == j.id) && j.held != Some(Held::New)).collect()
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.waiting.is_empty() && self.jobs(cx).is_empty()
    }

    /// Films that are being written or will be.
    pub fn open(&self, cx: &App) -> usize {
        self.waiting.iter().filter(|w| w.error.is_none()).count() + self.jobs(cx).iter().filter(|j| !j.state.is_over()).count()
    }

    /// Starts a film now, or right after the one that is being written. It shows the project as it is now.
    pub fn start(&mut self, request: ExportRequest, cx: &mut Context<Self>) -> Result<u64, String> {
        self.picture(&request, cx);
        let r = app(cx).read(cx).session.export(request);
        cx.notify();
        r
    }

    /// Adds a film to the end of the list. It starts with the queue and shows the project as it is now.
    pub fn add(&mut self, request: ExportRequest, cx: &mut Context<Self>) -> Result<u64, String> {
        self.picture(&request, cx);
        let session = app(cx).read(cx).session.clone();
        let r = session.export_with(session.project(), request, More { held: true, ..Default::default() });
        self.sync(cx);
        self.feed(cx);
        r
    }

    pub fn run(&mut self, on: bool, cx: &mut Context<Self>) {
        self.on = on;
        let session = app(cx).read(cx).session.clone();
        let jobs = session.exports();
        // What an earlier run left goes on from here only when there is nothing else that the click can mean.
        let left = on && self.waiting.is_empty() && !jobs.iter().any(open_now);
        for j in jobs {
            match j.state {
                _ if j.held.is_some() => {
                    if left && unfinished(&j) {
                        self.go_on(&j, cx);
                    }
                }
                ExportState::Running if !on => session.pause_export(j.id, true),
                ExportState::Paused if on => session.pause_export(j.id, false),
                _ => {}
            }
        }
        self.feed(cx);
        cx.notify();
    }

    /// Lets an export go on that was paused, or that an earlier run left.
    pub fn go_on(&mut self, job: &ExportJob, cx: &mut Context<Self>) {
        let session = app(cx).read(cx).session.clone();
        if unfinished(job) {
            if let Err(e) = session.resume_export(job.id) {
                toast(Tone::Bad, plain(&e), cx);
            }
        } else {
            session.pause_export(job.id, false);
        }
        cx.notify();
    }

    /// Hands the next film to the engine when it has nothing to do.
    fn feed(&mut self, cx: &mut Context<Self>) {
        let session = app(cx).read(cx).session.clone();
        while self.on && at_rest(&session) {
            let Some(at) = self.waiting.iter().position(|w| w.error.is_none()) else {
                self.on = false;
                break;
            };
            match session.resume_export(self.waiting[at].id) {
                Ok(()) => _ = self.waiting.remove(at),
                Err(e) => self.waiting[at].error = Some(e),
            }
        }
        cx.notify();
    }

    fn follow(&mut self, job: &ExportJob, cx: &mut Context<Self>) {
        if of_this_film(job.id, cx) && !self.pictures.contains_key(&key(&job.request)) {
            self.picture(&job.request, cx);
        }
        if job.state.is_over() && self.told.insert(job.id) {
            match job.state {
                ExportState::Done => {
                    if of_this_film(job.id, cx) {
                        self.learn(job, cx);
                    }
                    self.written.insert(job.id, jiff::Timestamp::now());
                    let path = job.request.path.clone();
                    let (tone, text) = finished(job);
                    // The queue of the open tool says it, and a message would lie over its buttons.
                    let seen = tone == Tone::Good && app(cx).read(cx).frame.tool.as_deref() == Some("export");
                    if !seen {
                        toast_with(tone, text, "Show in folder", move |_, cx| show(&path, cx), cx);
                    }
                }
                ExportState::Failed => {
                    toast(Tone::Bad, failed(job), cx)
                }
                _ => {}
            }
            self.feed(cx);
        }
        self.sync(cx);
    }

    /// The time of day a film was finished.
    pub fn written_at(&self, id: u64) -> Option<String> {
        let at = self.written.get(&id)?;
        Some(at.to_zoned(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string())
    }

    fn learn(&self, job: &ExportJob, cx: &mut Context<Self>) {
        let s = &job.request.settings;
        let (Some(q), Some([a, b])) = (app(cx).read(cx).project.sequence(job.request.sequence).map(|q| q.settings.clone()), job.request.range) else { return };
        let seconds = q.rate.seconds(b - a);
        // Short films say more about starting up than about speed.
        if seconds < 2. || job.took < 1. || s.video.is_none() {
            return;
        }
        let (w, h) = picture_size(s, &q);
        let speed = job.frames as f64 * w as f64 * h as f64 / 1e6 / job.took;
        let size = job.size_bytes as f64 / guess_bytes(s, &q, seconds, None).max(1.);
        let mut all: BTreeMap<String, Learnt> = prefs::get(cx).note(LEARNT).unwrap_or_default();
        let old = all.get(&lesson(s)).copied();
        let mix = |old: Option<f64>, new: f64| old.map_or(new, |o| o * 0.5 + new * 0.5);
        all.insert(lesson(s), Learnt { speed: mix(old.map(|o| o.speed), speed), size: mix(old.map(|o| o.size), size.clamp(0.02, 20.)) });
        prefs::set(cx, |p| p.remember(LEARNT, all));
    }

    /// Stops a film that is written, or takes one off the list.
    pub fn stop(&mut self, job: &ExportJob, cx: &mut Context<Self>) {
        app(cx).read(cx).session.cancel_export(job.id);
        if unfinished(job) {
            self.hide(job.id, cx);
        }
        cx.notify();
    }

    pub fn hide(&mut self, id: u64, cx: &mut Context<Self>) {
        app(cx).read(cx).session.forget_export(id);
        cx.notify();
    }

    pub fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        app(cx).read(cx).session.cancel_export(id);
        self.waiting.retain(|w| w.id != id);
        self.hide(id, cx);
    }

    pub fn move_to(&mut self, id: u64, before: Option<u64>, cx: &mut Context<Self>) {
        reorder(&mut self.waiting, id, before);
        cx.notify();
    }

    pub fn shift(&mut self, id: u64, by: isize, cx: &mut Context<Self>) {
        let Some(at) = self.waiting.iter().position(|w| w.id == id) else { return };
        let to = (at as isize + by).clamp(0, self.waiting.len() as isize - 1) as usize;
        let w = self.waiting.remove(at);
        self.waiting.insert(to, w);
        cx.notify();
    }

    /// Writes a film again that was stopped or did not work.
    pub fn retry(&mut self, job: &ExportJob, cx: &mut Context<Self>) {
        // One of another film goes on with the film it was asked for.
        if !of_this_film(job.id, cx) {
            self.told.remove(&job.id);
            match app(cx).read(cx).session.resume_export(job.id) {
                Ok(()) => untoast(&failed(job), cx),
                Err(e) => toast(Tone::Bad, plain(&e), cx),
            }
            return cx.notify();
        }
        let request = ExportRequest { overwrite: true, ..job.request.clone() };
        match self.start(request, cx) {
            Ok(_) => {
                untoast(&failed(job), cx);
                self.hide(job.id, cx)
            }
            Err(e) => toast(Tone::Bad, plain(&e), cx),
        }
    }

    /// Lets a waiting film go now, or tries again one that could not start.
    pub fn retry_waiting(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(at) = self.waiting.iter().position(|w| w.id == id) else { return };
        match app(cx).read(cx).session.resume_export(id) {
            Ok(()) => _ = self.waiting.remove(at),
            Err(e) => self.waiting[at].error = Some(e),
        }
        cx.notify();
    }

    /// Takes everything off the list that is over.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        app(cx).read(cx).session.clear_exports();
        let bad: Vec<u64> = self.waiting.iter().filter(|w| w.error.is_some()).map(|w| w.id).collect();
        bad.into_iter().for_each(|id| self.remove(id, cx));
        let there: HashSet<String> = self.waiting.iter().map(|w| key(&w.request)).chain(self.jobs(cx).iter().map(|j| key(&j.request))).collect();
        let gone: Vec<String> = self.pictures.keys().filter(|k| !there.contains(*k)).cloned().collect();
        for k in gone {
            if let Some(Some(image)) = self.pictures.remove(&k) {
                drop_picture(image, cx);
            }
        }
        cx.notify();
    }

    pub fn image(&self, r: &ExportRequest) -> Option<Arc<RenderImage>> {
        self.pictures.get(&key(r)).cloned().flatten()
    }

    /// Draws a small picture from the first third of the film.
    fn picture(&mut self, r: &ExportRequest, cx: &mut Context<Self>) {
        if r.settings.video.is_none() || self.pictures.contains_key(&key(r)) {
            return;
        }
        let (k, sequence) = (key(r), r.sequence);
        self.pictures.insert(k.clone(), None);
        let session: Arc<Session> = app(cx).read(cx).session.clone();
        let Some(q) = session.project().sequence(sequence).cloned() else { return };
        let [a, b] = r.range.unwrap_or([0, q.duration()]);
        let options = Options { scale: 180. / q.settings.height.max(1) as f32, draft: true, transparent: false, sdr_preview: true };
        cx.spawn(async move |me, cx| {
            let frame = cx.background_executor().spawn(async move { session.render_frame(sequence, a + (b - a) / 3, options) }).await;
            me.update(cx, |l, cx| {
                l.pictures.insert(k, to_image(&frame));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// Shows a finished file in the file manager. A numbered sequence shows its folder.
pub fn show(path: &Path, cx: &App) {
    cx.reveal_path(shown(path));
}

fn shown(path: &Path) -> &Path {
    if is_pattern(path) { path.parent().unwrap_or(path) } else { path }
}

/// Opens a finished file in the program the system uses for it.
pub fn play(path: &Path, cx: &App) {
    if is_pattern(path) {
        return show(path, cx);
    }
    cx.open_with_system(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(id: u64) -> Waiting {
        let request = ExportRequest {
            sequence: 1,
            path: format!("/x/{id}.mp4").into(),
            settings: Default::default(),
            range: None,
            burn_captions: true,
            caption_files: vec![],
            loudness: None,
            overwrite: false,
        };
        Waiting { id, request, error: None }
    }

    #[test]
    fn a_finished_film_with_a_hole_is_told_plainly() {
        let job = |note: &str| ExportJob {
            id: 1,
            name: "Film.mp4".into(),
            request: w(1).request,
            state: ExportState::Done,
            frame: 1,
            frames: 1,
            speed: 0.,
            seconds_left: None,
            error: None,
            size_bytes: 1,
            note: note.into(),
            took: 1.,
            held: None,
        };
        assert_eq!(finished(&job("")).1, "Film.mp4 is ready.");
        let (tone, text) = finished(&job("lake.mov was missing. Its place in the film is black."));
        assert!(tone == Tone::Warn && text.contains("lake.mov was missing"), "{text}");
    }

    #[test]
    fn parts_are_told_in_a_few_words() {
        let p = |all, kept| Parts { all, kept, ..Default::default() };
        assert_eq!(parts_said(&p(41, 38), false).as_deref(), Some("3 of 41 parts are new"));
        assert_eq!(parts_said(&p(41, 40), true).as_deref(), Some("1 of 41 parts was new"));
        assert_eq!(parts_said(&p(41, 41), true).as_deref(), Some("No part is new"));
        assert_eq!(parts_said(&p(41, 0), false), None, "a first export");
        let look = Parts { because: Some("The look 'Grain' moves over the whole film, so 30 parts are new.".into()), ..p(41, 11) };
        assert!(parts_said(&look, true).unwrap().contains("Grain"));
    }

    #[test]
    fn what_the_last_run_left_waits_for_a_click() {
        use vv_core::edit::{NewClip, Placement};
        use vv_core::model::{Content, TrackKind};
        let dir = std::env::temp_dir().join(format!("vv-queue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let open = || {
            let s = Session::new(vv_engine::Folders::inside(&dir.join("home")));
            s.set_auto_analyse(false);
            s
        };
        let s = open();
        let track = s.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let clip = NewClip { duration: Some(9000), ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
        s.apply("user", vv_core::Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
        let ask = |name: &str| s.export(ExportRequest { sequence: s.project().active_sequence, path: dir.join(name), ..w(1).request }).unwrap();
        let (one, _) = (ask("one.mp4"), ask("two.mp4"));
        let request = ExportRequest { sequence: s.project().active_sequence, path: dir.join("three.mp4"), ..w(1).request };
        s.export_with(s.project(), request, More { held: true, ..Default::default() }).unwrap();
        while s.exports()[0].state == ExportState::Waiting {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        s.pause_export(one, true);
        assert!(!unfinished(&s.exports()[0]), "the person paused it in this run");
        assert!(!at_rest(&s));
        drop(s);

        // A thread of the first run may hold its exports for a moment longer.
        let s = (0..50).map(|_| open()).find(|s| {
            let there = !s.exports().is_empty();
            if !there {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            there
        });
        let s = s.expect("the exports of the first run");
        let left = s.exports();
        let mut waiting = vec![];
        sync(&mut waiting, &left);
        assert!(left.len() == 3 && left[..2].iter().all(unfinished) && !unfinished(&left[2]), "{left:?}");
        assert_eq!(waiting.iter().map(|w| w.id).collect::<Vec<_>>(), [left[2].id], "the one that was only added waits again");
        assert_eq!(left_words(&left[2..]).as_deref(), Some("three.mp4 waits in the export queue."));
        assert_eq!(left_words(&left).as_deref(), Some("2 exports are not finished."));
        assert!(at_rest(&s), "they hold up nothing that is new");
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(s.exports().iter().all(|j| j.held.is_some()), "nothing goes on by itself");
        s.resume_export(left[1].id).unwrap();
        let now = s.exports();
        assert!(unfinished(&now[0]) && !unfinished(&now[1]), "only the one that was clicked");
        s.cancel_export(left[1].id);
        s.cancel_export(left[2].id);
        sync(&mut waiting, &s.exports());
        assert!(waiting.is_empty(), "{waiting:?}");
        drop(s);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_percent_sign_in_a_name_is_not_a_sequence() {
        assert_eq!(shown(Path::new("/x/100% done.mp4")), Path::new("/x/100% done.mp4"));
        assert_eq!(shown(Path::new("/x/shot_%05d.png")), Path::new("/x"));
    }

    #[test]
    fn films_change_places() {
        let mut v = vec![w(1), w(2), w(3)];
        let ids = |v: &Vec<Waiting>| v.iter().map(|w| w.id).collect::<Vec<_>>();
        reorder(&mut v, 3, Some(1));
        assert_eq!(ids(&v), [3, 1, 2]);
        reorder(&mut v, 3, None);
        assert_eq!(ids(&v), [1, 2, 3]);
        reorder(&mut v, 1, Some(3));
        assert_eq!(ids(&v), [2, 1, 3]);
        reorder(&mut v, 1, Some(1));
        reorder(&mut v, 9, Some(1));
        assert_eq!(ids(&v), [2, 1, 3]);
    }

    #[test]
    fn errors_say_what_to_do() {
        assert!(plain("Could not write: No space left on device (os error 28)").starts_with("The disk is full"));
        assert_eq!(plain("  Something else. "), "Something else.");
    }
}
