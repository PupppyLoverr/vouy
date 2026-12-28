//! Writing down speech and turning it into captions: the download of a speech model, the listening and the result.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{Context, EventEmitter};
use vv_core::captions::{self, LineRules};
use vv_core::edit::TrackPatch;
use vv_core::model::{Content, MediaKind, Project, Sequence, TrackKind};
use vv_core::{Command, Id, query};
use vv_engine::ai::speech::{self, Offer, Tongue};
use vv_engine::ai::models;
use vv_engine::{JobId, JobInfo, JobState, Session};

use crate::prefs;
use crate::state::{AppEvent, AppState, app};
use crate::ui::{Tone, toast};

pub fn languages() -> &'static [(&'static str, &'static str)] {
    speech::LANGUAGES
}

pub fn language_name(code: &str) -> Option<&'static str> {
    languages().iter().find(|l| l.0 == code).map(|l| l.1)
}

/// What the choice of the language says when the program finds it.
pub const FIND_IT: &str = "Find it";

/// The model that has to be fetched before this language can be written. `None` when one is there that is good enough.
/// `better` asks for the one with fewer mistakes.
pub fn missing(models: &Path, code: &str, better: bool) -> Option<&'static str> {
    let there = |id: &str| models::installed(models, id);
    match (better, code) {
        (true, "en") if !there("whisper-turbo") && !there("whisper-base.en") => Some("whisper-base.en"),
        (true, _) if code != "en" && !there("whisper-turbo") => Some("whisper-turbo"),
        (true, _) => None,
        _ => speech::model_for(models, code).ok().filter(|id| !there(id)),
    }
}

/// A model as a thing to fetch, with its size.
pub fn offer(id: &str) -> Option<Offer> {
    models::catalog().iter().find(|m| m.id == id).map(|m| Offer { id: m.id, name: m.name, megabytes: m.megabytes })
}

/// "German, 94 % sure".
pub fn sure(t: &Tongue) -> String {
    format!("{}, {:.0} % sure", t.name, t.sure * 100.)
}

/// Media whose speech is heard in the sequence and not written down yet. Library sounds are left out.
pub fn unheard(p: &Project, s: &Sequence, library: &str) -> Vec<Id> {
    let mut out: Vec<Id> = vec![];
    for t in s.audible_tracks() {
        for c in t.clips.iter().filter(|c| c.enabled) {
            let Content::Media { media } = c.content else { continue };
            let Some(m) = p.media(media) else { continue };
            // Nobody speaks to a clear beat. Songs can still be written down one by one in the media browser.
            let song = m.analysis.as_ref().and_then(|a| a.beat_confidence).is_some_and(|c| c > 0.6);
            if m.info.has_audio && m.kind != MediaKind::Image && m.transcript.is_none() && !song && !m.path.starts_with(library) && !out.contains(&media) {
                out.push(media);
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Idle,
    /// The languages are being found.
    Find,
    /// A model is on its way.
    Download(JobId),
    /// A file is being listened to.
    Listen(JobId),
}

/// What to do when all is written down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Nothing,
    Captions { social: bool },
}

/// The languages of one file, the one with most speech first.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub media: Id,
    pub name: String,
    pub tongues: Vec<Tongue>,
}

pub struct Making {
    pub stage: Stage,
    pub progress: f32,
    pub note: String,
    pub error: Option<String>,
    /// The code of the spoken language, or nothing when it is to be found.
    pub language: String,
    pub better: bool,
    /// A model that is needed and that the person has not said yes to.
    pub offer: Option<Offer>,
    pub heard: Vec<Heard>,
    /// What was left out, in the words of the speech model.
    pub left: Vec<String>,
    queue: VecDeque<Id>,
    /// Files done and in total.
    pub count: (usize, usize),
    pub then: Then,
    stop: Arc<AtomicBool>,
}

/// New captions are there, on this track.
pub struct Made(pub Id);

impl EventEmitter<Made> for Making {}

const LANGUAGE: &str = "captions.language";
const BETTER: &str = "captions.better";

impl Making {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.subscribe(&app(cx), |m: &mut Self, _, e: &AppEvent, cx| match e {
            AppEvent::Job(j) => m.follow(j, cx),
            AppEvent::Opened => {
                m.queue.clear();
                m.heard.clear();
                m.left.clear();
                (m.stage, m.error, m.offer) = (Stage::Idle, None, None);
                m.stop.store(true, Ordering::Relaxed);
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let language = prefs::get(cx).note(LANGUAGE).filter(|l: &String| language_name(l).is_some()).unwrap_or_default();
        let better = prefs::get(cx).note(BETTER).unwrap_or_default();
        Self {
            stage: Stage::Idle,
            progress: 0.,
            note: String::new(),
            error: None,
            language,
            better,
            offer: None,
            heard: vec![],
            left: vec![],
            queue: VecDeque::new(),
            count: (0, 0),
            then: Then::Nothing,
            stop: Arc::default(),
        }
    }

    pub fn busy(&self) -> bool {
        self.stage != Stage::Idle
    }

    pub fn set_language(&mut self, code: &str, cx: &mut Context<Self>) {
        self.language = code.into();
        (self.offer, self.error) = (None, None);
        prefs::set(cx, |p| p.remember(LANGUAGE, code));
        cx.notify();
    }

    pub fn set_better(&mut self, on: bool, cx: &mut Context<Self>) {
        self.better = on;
        self.offer = None;
        prefs::set(cx, |p| p.remember(BETTER, on));
        cx.notify();
    }

    /// The model that has to be fetched first, as far as that is known before anybody listened.
    pub fn needs(&self, session: &Session) -> Option<Offer> {
        if self.language.is_empty() {
            return self.offer.clone();
        }
        missing(&session.folders().models(), &self.language, self.better).and_then(offer)
    }

    /// The sizes of the models of which one will be needed whatever language is found. Empty when one is there, or when
    /// it is known which one it is.
    pub fn needs_later(&self, session: &Session) -> Vec<f64> {
        if !self.language.is_empty() || self.offer.is_some() {
            return vec![];
        }
        let folder = session.folders().models();
        // English has a small model of its own, and every other language shares one.
        ["en", "de"].map(|code| missing(&folder, code, self.better).and_then(offer).map(|o| o.megabytes)).into_iter().collect::<Option<Vec<_>>>().unwrap_or_default()
    }

    /// Writes down what is said in the film, and makes captions of it when asked. `yes` is the person's word that a
    /// model may be fetched, and its size was shown. Without it a missing one is only named.
    pub fn start(&mut self, then: Then, yes: bool, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let s = app(cx).read(cx);
        let (session, project) = (s.session.clone(), s.project.clone());
        let library = session.folders().library().display().to_string();
        let queue = unheard(&project, s.sequence(), &library);
        (self.error, self.progress, self.then) = (None, 0., then);
        self.queue = queue.into();
        self.count = (0, self.queue.len());
        if self.queue.is_empty() {
            return self.finish(cx);
        }
        if let Some(o) = self.needs(&session) {
            self.offer = Some(o.clone());
            if yes {
                self.note = format!("Fetching {}", o.name);
                self.offer = None;
                self.stage = Stage::Download(session.install_model(o.id));
            }
            return cx.notify();
        }
        let new: Vec<(Id, String, String)> = self
            .queue
            .iter()
            .filter(|id| self.language.is_empty() && !self.heard.iter().any(|h| h.media == **id))
            .filter_map(|id| project.media(*id).map(|m| (*id, m.name.clone(), m.path.clone())))
            .collect();
        if new.is_empty() { self.next(cx) } else { self.find(new, cx) }
    }

    /// Finds the languages of some files. Nothing is fetched for that.
    fn find(&mut self, files: Vec<(Id, String, String)>, cx: &mut Context<Self>) {
        self.stage = Stage::Find;
        self.note = "Finding the language".into();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        cx.notify();
        cx.spawn(async move |me, cx| {
            let n = files.len();
            for (i, (media, name, path)) in files.into_iter().enumerate() {
                let halt = stop.clone();
                let found = cx.background_executor().spawn(async move {
                    let mono = vv_engine::media::mono(Path::new(&path), 16_000, &|_| !halt.load(Ordering::Relaxed))?;
                    speech::find_language(&mono, &|_, _| !halt.load(Ordering::Relaxed)).map_err(|e| e.to_string())
                });
                let found = found.await;
                let go_on = me.update(cx, |m, cx| {
                    if stop.load(Ordering::Relaxed) {
                        return false;
                    }
                    m.progress = (i + 1) as f32 / n as f32;
                    // A file that cannot be read is told about when it is written down.
                    m.heard.push(Heard { media, name, tongues: found.unwrap_or_default() });
                    cx.notify();
                    true
                });
                if !go_on.unwrap_or(false) {
                    return;
                }
            }
            me.update(cx, |m, cx| m.found(cx)).ok();
        })
        .detach();
    }

    /// The languages are known. A model that is missing for one of them waits for a yes.
    fn found(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Idle;
        let models = app(cx).read(cx).session.folders().models();
        let queue = &self.queue;
        let first = self.heard.iter().filter(|h| queue.contains(&h.media)).filter_map(|h| h.tongues.first());
        self.offer = first.filter_map(|t| missing(&models, t.code, self.better)).next().and_then(offer);
        if self.offer.is_some() {
            return cx.notify();
        }
        self.next(cx);
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        let state = app(cx);
        let s = state.read(cx);
        while let Some(id) = self.queue.pop_front() {
            if let Some(m) = s.project.media(id) {
                self.note = format!("Listening to {}", m.name);
                self.progress = 0.;
                let language = (!self.language.is_empty()).then(|| self.language.clone());
                self.stage = Stage::Listen(s.session.transcribe(id, language));
                return cx.notify();
            }
        }
        self.finish(cx);
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Idle;
        cx.notify();
        let Then::Captions { social } = self.then else { return };
        let code = if self.language.is_empty() { self.heard.iter().flat_map(|h| h.tongues.first()).map(|t| t.code).next().unwrap_or_default() } else { &self.language };
        let name = language_name(code).unwrap_or("Captions").to_string();
        match app(cx).update(cx, |s, cx| make_captions(s, name, social, cx)) {
            Ok(track) => cx.emit(Made(track)),
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }

    fn follow(&mut self, j: &JobInfo, cx: &mut Context<Self>) {
        let (Stage::Download(id) | Stage::Listen(id)) = self.stage else { return };
        if j.id != id {
            return;
        }
        self.progress = j.progress as f32;
        match j.state {
            JobState::Done if matches!(self.stage, Stage::Download(_)) => {
                self.stage = Stage::Idle;
                self.start(self.then, false, cx);
            }
            JobState::Done => {
                self.count.0 += 1;
                let note = j.result.get("note").and_then(|n| n.as_str()).filter(|n| !n.is_empty());
                if let Some(n) = note.filter(|n| !self.left.iter().any(|l| l == n)) {
                    self.left.push(n.into());
                }
                // The words arrive in the project a moment after the job is over.
                self.next(cx);
            }
            JobState::Failed | JobState::Cancelled => {
                self.stage = Stage::Idle;
                self.queue.clear();
                self.error = j.error.clone().filter(|_| j.state == JobState::Failed);
            }
            _ => {}
        }
        cx.notify();
    }

    /// How far the work is, over all files.
    pub fn whole(&self) -> f32 {
        match self.stage {
            Stage::Listen(_) => (self.count.0 as f32 + self.progress) / self.count.1.max(1) as f32,
            _ => self.progress,
        }
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.queue.clear();
        self.stop.store(true, Ordering::Relaxed);
        if let Stage::Download(id) | Stage::Listen(id) = self.stage {
            app(cx).read(cx).session.cancel_job(id);
        }
        self.stage = Stage::Idle;
        cx.notify();
    }
}

/// Puts what is said onto a new caption track. Other captions are hidden, so that two lines never lie on each other.
pub fn make_captions(s: &mut AppState, name: String, social: bool, cx: &mut Context<AppState>) -> Result<Id, String> {
    let project = s.session.project();
    let Some(q) = project.sequence(project.active_sequence) else { return Err("There is no open film.".into()) };
    let rules = if social { LineRules::social() } else { LineRules::default() };
    let lines = query::caption_lines(&project, q, &rules);
    if lines.is_empty() {
        return Err("No speech was found in this film.".into());
    }
    let n = lines.len();
    let id = project.next_id;
    let taken = |n: &str| q.tracks.iter().any(|t| t.name == n);
    let name = if taken(&name) { (2..).map(|i| format!("{name} {i}")).find(|n| !taken(n)).unwrap_or(name) } else { name };
    let mut commands = vec![Command::SetCaptions { sequence: q.id, track: None, name: Some(name), lines, style: captions::style(social) }];
    let hide = |id| Command::UpdateTrack { id, patch: TrackPatch { hidden: Some(true), ..Default::default() } };
    commands.extend(q.tracks_of(TrackKind::Caption).filter(|t| !t.hidden).map(|t| hide(t.id)));
    let hidden = commands.len() > 1;
    s.edit_all("Make captions", commands, cx).ok_or("The captions could not be added.")?;
    let made = if n == 1 { "One caption was made.".to_string() } else { format!("{n} captions were made.") };
    toast(Tone::Good, if hidden { format!("{made} The other captions are hidden now.") } else { made }, cx);
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_is_offered_a_model_that_can_write_it() {
        let none = std::env::temp_dir().join("vouy-words-no-models");
        for (code, better) in [("en", false), ("en", true), ("de", false), ("ar", false), ("fa", false), ("ja", true)] {
            let o = missing(&none, code, better).and_then(offer).unwrap_or_else(|| panic!("nothing is offered for {code}"));
            assert!(o.megabytes > 50., "{code} says how large its model is");
            assert!(models::catalog().iter().any(|m| m.id == o.id && m.kind == "speech_to_text"));
        }
        // The small model writes most words of Persian wrong, so it is not offered.
        assert_eq!(missing(&none, "fa", false), Some("whisper-turbo"));
        assert_eq!((language_name("de"), language_name("xx")), (Some("German"), None));
    }

    #[test]
    fn how_sure_is_said_in_percent() {
        let t = Tongue { code: "de", name: "German", sure: 0.943, parts: vec![], written: false };
        assert_eq!(sure(&t), "German, 94 % sure");
    }
}
