//! The director: the built-in AI makes a whole film, stage by stage. The order of the stages, where the person is asked,
//! what is spent and what is kept are decided here and not by the model. Each piece of the work is a talk of its own.

pub mod cost;
mod scene;
mod stages;

pub use cost::StopAt;

use crate::App;
use crate::assistant::run::{Desk, Talk};
use crate::assistant::{self, Controls, Ending, Limits, WHO, talk};
use cost::{Ledger, Purse};
use stages::Piece;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vv_ai::Focus;
use vv_connect::ai::{Entry, Protocol, Usage, thousands};
use vv_core::control::{Asks, FILM_STAGES, Part};
use vv_core::editor::PERSON;
use vv_core::papers::*;
use vv_core::{Command, Id, Project};
use vv_mcp::{CallContext, ToolResult};

/// What happens while a film is made, for whoever shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Stage { stage: u8, name: String },
    /// Scene `number` of `of` begins.
    Scene { card: Id, name: String, number: usize, of: usize },
    Talk(assistant::Event),
    Note(String),
}

/// How a call to [`Director::start`] or [`Director::resume`] ended.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    /// The film is cut and the person's again.
    Done(String),
    /// The person has to answer: `Session::approve_question` or `Session::send_back`, then `resume`.
    Yes { question: u64, text: String },
    /// The app stopped by its own rules. `resume` with a new `StopAt` goes on.
    Asks(assistant::Question),
    Paused,
    Stopped,
    /// Something failed. What was made before it stays, and `resume` tries that piece again.
    Failed { stage: u8, card: Option<Id>, text: String },
}

pub type On<'a> = &'a (dyn Fn(Event) + Sync);
type Go<T> = Result<T, End>;

/// Requests that one piece may take before the app asks.
const PIECE: u32 = 60;
/// Files that one talk looks at.
const LOT: usize = 24;
/// A piece that takes longer than this asks.
const MINUTES: u32 = 240;

pub struct Director {
    app: Arc<App>,
    entry: Entry,
    dir: PathBuf,
    purse: Option<Arc<Purse>>,
}

/// One run of the work, with what stops it and whoever watches.
struct Work<'a> {
    app: &'a Arc<App>,
    entry: &'a Entry,
    purse: &'a Arc<Purse>,
    controls: &'a Controls,
    on: On<'a>,
}

fn failed(stage: u8, card: Option<Id>, text: impl Into<String>) -> End {
    End::Failed { stage, card, text: text.into() }
}

fn papers(p: &Project) -> Papers {
    p.papers.as_deref().cloned().unwrap_or_default()
}

impl Director {
    pub fn open(app: Arc<App>, entry: Entry) -> Director {
        let dir = talk::film_place(&app);
        Director { app, entry, dir, purse: None }
    }

    /// Another service or model from the next request on.
    pub fn set_entry(&mut self, entry: Entry) {
        self.entry = entry;
    }

    /// Begins a film from the person's words and hands the whole film over. A click of the person.
    pub fn start(&mut self, request: &str, asks: Asks, stop: StopAt, controls: &Controls, on: On) -> End {
        if request.trim().is_empty() {
            return failed(1, None, "Write first what the film is to be.");
        }
        let _held = match self.ready(&stop) {
            Ok(held) => held,
            Err(why) => return failed(1, None, why),
        };
        let s = &self.app.session;
        if let Err(e) = s.hand_over(WHO, Part::Film, None, asks, request.trim()) {
            return failed(1, None, e.to_string());
        }
        s.set_run(PERSON, Run::default());
        let words = Command::treatment(TreatmentPatch::default(), 0).by_app(ByApp { request: Some(request.trim().into()), ..Default::default() });
        if let Err(e) = s.note_paper(PERSON, words) {
            return failed(1, None, e.to_string());
        }
        let began = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let ledger = Ledger { began, request: request.trim().into(), asks, stop, used: Usage::default(), requests: 0, millis: 0, finished: vec![], ended: false };
        let purse = Arc::new(Purse::new(&self.dir, ledger));
        if let Err(e) = purse.change(|_| ()) {
            return failed(1, None, format!("The work cannot be kept in the data folder: {e}"));
        }
        talk::name_film(&self.app, &self.dir);
        self.purse = Some(purse);
        self.work(controls, on)
    }

    /// Goes on with the film after a pause, a stop, a question, a failure or a restart. A click of the person: when nobody
    /// holds the film it is handed over again. It answers no question in their name.
    pub fn resume(&mut self, stop: Option<StopAt>, controls: &Controls, on: On) -> End {
        let at = papers(&self.app.session.project()).run;
        let stage = at.stage.max(1);
        let _held = match self.ready(stop.as_ref().unwrap_or(&StopAt::usual(&self.entry))) {
            Ok(held) => held,
            Err(why) => return failed(stage, at.card, why),
        };
        let Some(ledger) = Purse::read(&self.dir).filter(|l| !l.ended) else {
            return failed(stage, None, "No film was begun here that could go on. Start one.");
        };
        let purse = Arc::new(Purse::new(&self.dir, ledger.clone()));
        if let Some(stop) = stop
            && let Err(e) = purse.change(|l| l.stop = stop)
        {
            return failed(stage, None, format!("The work cannot be kept in the data folder: {e}"));
        }
        self.purse = Some(purse);
        if self.app.session.job_of(WHO).is_none()
            && let Err(e) = self.app.session.hand_over(WHO, Part::Film, None, ledger.asks, &ledger.request)
        {
            return failed(stage, None, e.to_string());
        }
        self.work(controls, on)
    }

    /// What has to be so before a request may leave, and the lock: one film is worked on once at a time.
    fn ready(&mut self, stop: &StopAt) -> Result<std::fs::File, String> {
        if self.app.session.path().is_none() {
            return Err("Save the film first. The work is kept with its file.".into());
        }
        // The film can have got another file since.
        self.dir = talk::film_place(&self.app);
        if self.entry.connection.protocol == Protocol::VouyApp {
            return Err(format!("{} works in its own way, and its requests cannot be counted here. Choose a connection where the app asks the model itself.", self.entry.connection.name));
        }
        if !stop.hours.is_finite() || stop.hours <= 0.0 || stop.requests == 0 {
            return Err("Set how many hours and requests the work may take.".into());
        }
        // Missing prices are a question that the work itself asks.
        self.entry.ready_with(&stop.budget)?;
        match talk::hold(&self.dir) {
            Ok(Some(held)) => Ok(held),
            Ok(None) => Err("The work cannot be kept in the data folder.".into()),
            Err(()) => Err("The built-in AI already works on this film. Wait until it is done, or stop it there.".into()),
        }
    }

    fn work(&self, controls: &Controls, on: On) -> End {
        let purse = self.purse.as_ref().expect("a purse is made first");
        purse.clock(true);
        let w = Work { app: &self.app, entry: &self.entry, purse, controls, on };
        let end = w.film();
        // Whatever ended it, the hand-over is whole again.
        let _ = self.app.session.keep_within(WHO, None, None);
        purse.clock(false);
        w.save();
        end
    }
}

impl Work<'_> {
    fn project(&self) -> Arc<Project> {
        self.app.session.project()
    }

    fn papers(&self) -> Papers {
        papers(&self.project())
    }

    fn note(&self, text: impl Into<String>) {
        (self.on)(Event::Note(text.into()));
    }

    /// The film file is written, so that a sudden end of the app loses no scene.
    fn save(&self) {
        if let Err(e) = crate::assistant::run::write_film(self.app) {
            self.note(format!("The film file was not written: {e}"));
        }
    }

    fn may_go(&self) -> Go<()> {
        if self.controls.stopped() {
            return Err(End::Stopped);
        }
        if self.controls.paused() { Err(End::Paused) } else { Ok(()) }
    }

    fn film(&self) -> End {
        let s = &self.app.session;
        if let Err(e) = s.keep_within(WHO, None, None).and_then(|()| s.tell_film(WHO)) {
            return failed(self.papers().run.stage.max(1), None, e.to_string());
        }
        let mut told = 0;
        loop {
            if let Err(end) = self.may_go() {
                return end;
            }
            let Some(job) = s.job_of(WHO).filter(|j| j.film) else {
                if self.papers().run.stages.iter().any(|e| e.stage == 6) {
                    return self.ended();
                }
                self.note("The person took the film back.");
                return End::Stopped;
            };
            if s.waits(WHO) {
                let q = s.control_view().of(WHO).and_then(|a| a.question.clone()).filter(|q| q.gate);
                return q.map_or(End::Paused, |q| End::Yes { question: q.id, text: q.text });
            }
            let stage = job.stage().0.clamp(1, 6) as u8;
            if stage != told {
                told = stage;
                (self.on)(Event::Stage { stage, name: FILM_STAGES[usize::from(stage) - 1].0.into() });
            }
            let done = match stage {
                1 => self.understand(),
                2 => self.treatment(),
                3 => self.script(),
                4 => self.edit(),
                5 => self.review(),
                _ => self.fix(),
            };
            // The treatment was changed on the way. That is a question and no fault.
            if self.asked().is_some() && matches!(done, Ok(()) | Err(End::Failed { .. })) {
                self.save();
                continue;
            }
            if let Err(end) = done {
                return end;
            }
            if s.job_of(WHO).is_none() {
                continue;
            }
            if let Err(e) = s.stage_done(WHO) {
                return failed(stage, None, e.to_string());
            }
            self.save();
        }
    }

    /// The person's yes that is waited for now.
    fn asked(&self) -> Option<End> {
        let q = self.app.session.control_view().of(WHO)?.question.clone().filter(|q| q.gate)?;
        Some(End::Yes { question: q.id, text: q.text })
    }

    /// A piece that ended with a changed treatment, which then got the yes. It is not done twice.
    fn agreed(&self, name: &str) -> bool {
        let p = self.papers();
        let rev = p.treatment.mark.rev;
        p.run.stages.iter().any(|e| e.stage == 2 && e.treatment == Some(rev)) && self.is_finished(&format!("{name}@{rev}"))
    }

    fn ended(&self) -> End {
        self.finish("film");
        if let Err(e) = self.purse.change(|l| l.ended = true) {
            self.note(format!("The end of the work was not kept: {e}"));
        }
        let papers = self.papers();
        let left = papers.findings.iter().filter(|f| matches!(f.state, FindingState::Open | FindingState::Left)).count();
        let l = self.purse.ledger();
        End::Done(format!(
            "The film is cut: {} scene{}. {} It took {} requests and {} tokens, cost: {}.",
            papers.scenes.len(),
            if papers.scenes.len() == 1 { "" } else { "s" },
            match left {
                0 => "The checks of the app found nothing that is still open.".into(),
                1 => "One finding is left for you.".into(),
                n => format!("{n} findings are left for you."),
            },
            l.requests,
            thousands(l.used.tokens()),
            cost::words(self.entry, &l.used),
        ))
    }

    fn is_finished(&self, name: &str) -> bool {
        self.purse.ledger().finished.iter().any(|n| n == name)
    }

    fn finish(&self, name: &str) {
        if !self.is_finished(name)
            && let Err(e) = self.purse.change(|l| l.finished.push(name.into()))
        {
            self.note(format!("The step was not kept as done: {e}"));
        }
    }

    /// One talk about one piece, until the model says that it is done. A talk that was cut off goes on where it was.
    fn talk(&self, name: &str, stage: u8, card: Option<Id>, piece: &Piece, task: &str) -> Go<String> {
        self.may_go()?;
        let place = Path::new("director").join(self.purse.ledger().began.to_string()).join(name);
        let desk = Desk { place, system: piece.system(self.entry.connection.sees()), tools: piece.tools, purse: self.purse.clone() };
        let mut t = Talk::open_at(self.app.clone(), self.entry.clone(), desk);
        t.save_each_step(true);
        let limits = Limits { budget: self.purse.ledger().stop.budget, steps: PIECE, minutes: MINUTES };
        let tell = |e: assistant::Event| (self.on)(Event::Talk(e));
        let ending = if t.waiting().is_some() {
            t.resume(Some(limits), self.controls, &tell)
        } else {
            let p = self.project();
            let sequence = Some(papers(&p).sequence).filter(|id| p.sequence(*id).is_some()).unwrap_or(p.active().id);
            t.say(task, &Focus { sequence, ..Default::default() }, limits, self.controls, &tell)
        };
        match ending {
            Ending::Done(text) => match self.asked() {
                Some(yes) => {
                    if stage < 4 {
                        self.finish(&format!("{name}@{}", self.papers().treatment.mark.rev));
                    }
                    Err(yes)
                }
                None => Ok(text),
            },
            Ending::Paused => Err(End::Paused),
            Ending::Stopped => Err(End::Stopped),
            Ending::Asks(q) => Err(End::Asks(q)),
            Ending::Failed(text) => Err(failed(stage, card, text)),
        }
    }

    /// A tool that the app itself uses.
    fn tool(&self, name: &str, arguments: Value) -> Go<ToolResult> {
        let mut cx = CallContext::detached();
        cx.cancelled = self.controls.cancel();
        let result = self.app.call(WHO, name, &arguments, &cx);
        if self.controls.stopped() { Err(End::Stopped) } else { Ok(result) }
    }

    /// Something that the app itself found out, written into a card.
    fn write(&self, card: CardPatch, app: ByApp) -> Result<(), String> {
        self.app.session.note_paper(WHO, Command::card(card, 0).by_app(app)).map(drop).map_err(|e| e.to_string())
    }

    fn at_card(&self, card: Option<Id>) {
        let mut run = self.papers().run;
        if run.card != card {
            run.card = card;
            self.app.session.set_run(WHO, run);
        }
    }

    fn understand(&self) -> Go<()> {
        let p = self.project();
        let bare: Vec<Id> = p.media.iter().filter(|m| m.analysis.is_none()).map(|m| m.id).collect();
        if !bare.is_empty() {
            let r = self.tool("media_analyse", json!({ "media": bare }))?;
            if r.is_error {
                self.note(format!("Not every file could be measured. {}", said(&r)));
            }
        }
        for m in p.media.iter().filter(|m| m.info.has_audio && m.transcript.is_none()) {
            self.may_go()?;
            let r = self.tool("media_transcribe", json!({ "media": m.id }))?;
            if r.is_error {
                self.note(format!("What is said in the footage was not written down. {}", said(&r)));
                break;
            }
        }
        let papers = self.papers();
        let open: Vec<Id> = p.media.iter().map(|m| m.id).filter(|id| !papers.footage.iter().any(|c| c.media == *id && c.worth != Worth::NotLooked)).collect();
        for lot in open.chunks(LOT) {
            let name = format!("files-{}", lot[0]);
            if !self.is_finished(&name) {
                self.talk(&name, 1, None, &stages::UNDERSTAND, &stages::understand(&self.project(), lot))?;
                self.finish(&name);
            }
        }
        Ok(())
    }

    fn treatment(&self) -> Go<()> {
        let request = self.purse.ledger().request;
        let write = |wish: &str| self.talk("treatment", 2, None, &stages::TREATMENT, &stages::treat(&self.project(), &request, wish));
        if !self.agreed("treatment") {
            write("")?;
        }
        let whole = |p: &Papers| p.treatment.seconds > 0.0 && !p.treatment.says.trim().is_empty();
        if !whole(&self.papers()) {
            write("The treatment is not complete yet: it needs says, what the film says, and seconds, its length.")?;
        }
        Ok(())
    }

    fn script(&self) -> Go<()> {
        let before = self.papers();
        let talk = |task: &str| self.talk("script", 3, None, &stages::SCRIPT, task).map(drop);
        let mut done = if self.agreed("script") { Ok(()) } else { talk(&stages::script(&self.project())) };
        if let (Ok(()), Some(why)) = (&done, short(&self.papers())) {
            done = talk(&format!("{why}\n\n{}", stages::script(&self.project())));
        }
        // A scene that was cut from a card that says something else now is cut again.
        for c in self.papers().scenes.iter().filter(|c| c.state > SceneState::Laid) {
            let plan = |c: &SceneCard| (c.purpose.clone(), c.seconds, c.words.clone(), c.shots.iter().map(|s| (s.text.clone(), s.from, s.body.clone())).collect::<Vec<_>>());
            if before.scene(c.id).is_some_and(|old| plan(old) != plan(c)) {
                let _ = self.state(c.id, SceneState::Laid);
            }
        }
        done
    }

    fn state(&self, id: Id, state: SceneState) -> Result<(), String> {
        self.write(CardPatch::Scene(SceneCardPatch { id, state: Some(state), ..Default::default() }), ByApp::default())
    }
}

/// What the scene cards still lack.
fn short(p: &Papers) -> Option<String> {
    if p.scenes.is_empty() {
        return Some("There are no scene cards yet. Write one for each scene with paper_edit.".into());
    }
    if p.scenes.iter().any(|c| c.seconds <= 0.0) {
        return Some("Some scene cards have no length yet. Give each its seconds.".into());
    }
    let (all, wanted) = (p.seconds(), p.treatment.seconds);
    ((all - wanted).abs() > wanted * 0.1).then(|| format!("The scene cards are {all:.0} seconds long together, and the film is to be {wanted:.0}. Change their lengths."))
}

/// The words of a result.
fn said(r: &ToolResult) -> String {
    let text = r.content.iter().find_map(|c| if let vv_mcp::Content::Text(t) = c { Some(t.as_str()) } else { None });
    crate::describe::clip_text(text.unwrap_or_default(), 400)
}

/// How far a scene is, for whoever shows the work.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneAt {
    pub card: Id,
    pub name: String,
    pub seconds: f64,
    pub state: SceneState,
    /// The kept version of this scene.
    pub version: Option<u64>,
}

/// Where the work on the open film stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    /// 1 to 6.
    pub stage: u8,
    pub stage_name: String,
    /// The scene that it works on.
    pub card: Option<Id>,
    pub scenes: Vec<SceneAt>,
    pub used: Usage,
    pub requests: u32,
    /// Seconds of work.
    pub seconds: u64,
    pub stop: StopAt,
    /// The person's yes is waited for.
    pub waits: bool,
    pub done: bool,
    /// One sentence for the person.
    pub text: String,
}

/// Where the work on the open film stands. None when the built-in AI never began one here.
pub fn standing(app: &App) -> Option<Standing> {
    let l = Purse::read(&talk::film_place(app))?;
    let papers = papers(&app.session.project());
    let stage = papers.run.stage.clamp(1, 6);
    let of = papers.scenes.len();
    let name = FILM_STAGES[usize::from(stage) - 1].0;
    let ready = papers.scenes.iter().filter(|c| c.state >= SceneState::Cut).count();
    let at = match papers.run.card.and_then(|id| papers.scenes.iter().position(|c| c.id == id)) {
        Some(n) => format!("scene {} of {of} of this film", n + 1),
        None if stage == 4 && ready < of => format!("scene {} of {of} of this film", ready + 1),
        None => format!("stage {stage} of 6 of this film, '{name}'"),
    };
    // The hand-over itself does not outlive the app. The question does, and `resume` asks it again.
    let unread = stage == 3 && l.asks != Asks::Never && papers.run.stages.iter().any(|e| e.stage == 2 && !e.asked);
    let waits = !l.ended && (app.session.waits(WHO) || unread);
    let text = if l.ended {
        "The built-in AI has made this film.".into()
    } else if unread {
        "The built-in AI planned this film and waits for your yes to the treatment. Go on?".into()
    } else {
        format!("The built-in AI was at {at}. Go on?")
    };
    Some(Standing {
        stage,
        stage_name: name.into(),
        card: papers.run.card,
        scenes: papers.scenes.iter().map(|c| SceneAt { card: c.id, name: c.name.clone(), seconds: c.seconds, state: c.state, version: c.version }).collect(),
        used: l.used,
        requests: l.requests,
        seconds: l.millis / 1000,
        stop: l.stop,
        waits,
        done: l.ended,
        text,
    })
}

/// About what a film takes, before it begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub requests: (u32, u32),
    pub tokens: (u64, u64),
    pub text: String,
}

/// A range, not a promise: a model that tries things twice takes more.
pub fn estimate(app: &App, entry: &Entry, seconds: f64) -> Estimate {
    let p = app.session.project();
    let known = papers(&p).scenes.iter().filter(|c| c.state < SceneState::Cut).count() as u32;
    let scenes = if known > 0 { known } else { (seconds.max(1.0) / 10.0).ceil() as u32 };
    let lots = p.media.len().div_ceil(LOT) as u32;
    let requests = (lots * 6 + 8 + scenes * 4 + 2, lots * 30 + 30 + scenes * 20 + 20);
    let tokens = (u64::from(requests.0) * 12_000, u64::from(requests.1) * 35_000);
    let c = &entry.connection;
    let cost = if c.local() && !c.prices.known() {
        " The model is on this computer, so it costs nothing.".into()
    } else if c.prices.known() {
        let of = |t: u64| Usage { input: t * 49 / 50, output: t / 50, ..Default::default() }.cost_text(&c.prices);
        format!(" At the prices of {} that is {} to {}, less when it reads parts again at a lower price.", c.name, of(tokens.0), of(tokens.1))
    } else {
        format!(" The prices of {} are not known.", c.name)
    };
    let text = format!("An estimate: {} to {} requests, {} to {} tokens.{cost}", requests.0, requests.1, thousands(tokens.0), thousands(tokens.1));
    Estimate { requests, tokens, text }
}
