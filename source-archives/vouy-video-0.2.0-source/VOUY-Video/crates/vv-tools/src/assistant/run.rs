//! The loop of the built-in AI: one request at a time, with the tools of every other agent, inside limits that the
//! app keeps by itself. A job can be paused, stopped and taken up again, also after the app was closed.

use super::groups::{self, CHANGE, MORE};
use super::talk::{self, Job, Limits, Line, Record, Spent};
use super::{WHO, sight, words};
use crate::director::cost::{self, Purse};
use crate::{App, describe, tools};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vv_ai::Focus;
use vv_connect::ai::{self, Ask, Book, Budget, Entry, Fault, Part, Protocol, Role, State, Stop, Tool, Turn, Usage, thousands};
use vv_core::Project;
use vv_mcp::{CallContext, ToolResult};

/// What happens while a job runs, for whoever shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// More words of the answer.
    Text(String),
    /// A tool starts. The number names this call.
    Began { call: u64, tool: String, title: String, arguments: Value },
    /// How far a tool is, 0 to 1.
    Working { call: u64, part: f64, note: String },
    Ended { call: u64, failed: bool, summary: String, pictures: usize },
    /// One request was answered: what it took, what the job took so far, and the cost of the job in words.
    Spent { request: Usage, job: Usage, cost: String },
    /// Something the app says, such as that the talk was cut down by a summary.
    Note(String),
}

/// Why the app stopped a job to ask the person.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// The next request would cross the budget, so it was not sent. `next` is what it is expected to need.
    Budget { used: Usage, cost: String, next: u64, limits: Limits },
    /// The budget is in money and nobody knows the prices, so it cannot be kept and nothing was sent.
    NoPrices { connection: String },
    Steps { done: u32, limit: u32 },
    Time { minutes: u32 },
    /// The model made the same call again and again and got the same answer.
    Repeats { tool: String, times: u32 },
}

impl Question {
    /// The question in plain words.
    pub fn text(&self) -> String {
        match self {
            Question::Budget { used, cost, next, limits } => {
                let mut limit = vec![];
                if let Some(tokens) = limits.budget.tokens {
                    limit.push(format!("{} tokens", thousands(tokens)));
                }
                if let Some(money) = limits.budget.money {
                    limit.push(format!("{money:.2} in money"));
                }
                let limit = if limit.is_empty() { "nothing, since no budget was set".to_owned() } else { limit.join(" and ") };
                format!(
                    "The next request was not sent: it needs about {} tokens, and this job has used {} of a budget of {limit} (cost so far: {cost}). Raise the budget to go on.",
                    thousands(*next),
                    thousands(used.tokens())
                )
            }
            Question::NoPrices { connection } => format!("The next request was not sent: the budget is in money and the prices of {connection} are unknown. Set a budget in tokens, or enter the prices."),
            Question::Steps { done, limit } => format!("The job has made {done} requests, which is its limit of {limit}. Look at what it did, then allow more steps to go on."),
            Question::Time { minutes } => format!("The job has worked for its limit of {minutes} minutes. Allow more time to go on."),
            Question::Repeats { tool, times } => format!("The model called {tool} {times} times with the same arguments and got the same answer each time. It may be going in circles. Go on only if that is what you want."),
        }
    }
}

/// How a call to [`Talk::say`] or [`Talk::resume`] ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Ending {
    /// The answer.
    Done(String),
    /// The person paused. The job waits and `resume` goes on.
    Paused,
    Stopped,
    /// The app stopped by its own rules and asks. `resume` with new limits goes on.
    Asks(Question),
    /// Something failed, told as it is. `resume` tries the same step again.
    Failed(String),
}

/// Pause and stop from another thread.
#[derive(Default)]
pub struct Controls {
    pause: AtomicBool,
    leave: AtomicBool,
    stop: Arc<AtomicBool>,
}

impl Controls {
    /// Pauses after the running step.
    pub fn pause(&self) {
        self.pause.store(true, Ordering::Relaxed);
    }

    /// Pauses without waiting for the model: a request in flight is dropped and asked again when the job goes on. A
    /// tool that runs is waited for, so that it is known what it did.
    pub fn leave(&self) {
        self.leave.store(true, Ordering::Relaxed);
        self.pause();
    }

    /// Stops now. A request in flight is dropped and a running tool is told to end.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Makes the controls fresh for the next run.
    pub fn reset(&self) {
        self.pause.store(false, Ordering::Relaxed);
        self.leave.store(false, Ordering::Relaxed);
        self.stop.store(false, Ordering::Relaxed);
    }

    /// Becomes true with a stop, for a tool that runs.
    pub(crate) fn cancel(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    pub(crate) fn paused(&self) -> bool {
        self.pause.load(Ordering::Relaxed)
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Whether a request that is on its way is still wanted.
    fn listens(&self) -> bool {
        !self.stopped() && !self.leave.load(Ordering::Relaxed)
    }
}

/// The same call with the same answer this often makes the app ask.
const REPEATS: u32 = 5;
/// How many different calls are kept to tell a repeat.
const REMEMBERED: usize = 60;
/// Tokens of a talk at which its earlier part is replaced by a summary, when the model does not say how much it reads.
const LONG: u64 = 60_000;
const LONGEST: u64 = 150_000;
/// Room that stays free for an answer when it is counted whether a talk still fits.
const ANSWER_ROOM: u64 = 4_000;
const MANY_PICTURES: u64 = 40;
/// Inside a budget an answer may be this long at most when nobody knows how much the model writes at once.
const USUAL_ANSWER: u64 = 16_000;
/// Results shorter than this are sent again as they are.
const WORTH_NAMING: usize = 400;
/// How the line begins that stands for a result the model already has.
const NAMED: &str = "[The same as the last answer";

/// Said to the model when the cut is another one than its last step left.
const OTHER_CUT: &str = "[The cut is not as your last step left it. Steps of yours may not have been kept, or the person changed something since. Look at the project before you go on, and do not take an earlier step for done.]";

const TWICE: &str = "The built-in AI already works on this film, in another window or command. Wait until it is done, or stop it there.";

type On<'a> = &'a (dyn Fn(Event) + Send + Sync);

/// One piece of a larger job: a talk of its own, with its own instructions, a fixed list of tools, and one purse for all
/// the talks of the job.
pub(crate) struct Desk {
    /// Where the talk is kept, below the folder of the film.
    pub place: PathBuf,
    pub system: String,
    pub tools: &'static [&'static str],
    pub purse: Arc<Purse>,
}

/// One talk about the open project.
pub struct Talk {
    app: Arc<App>,
    entry: Entry,
    record: Record,
    place: PathBuf,
    /// The project as it was before the last change of this talk.
    before: Option<Arc<Project>>,
    /// The project this talk is about. Another one can be opened while the talk is still held.
    project: u64,
    /// The job itself went on to another project.
    wandered: bool,
    /// Whether the film file is written after each step that changed it.
    saves: bool,
    /// Why the film file could not be written.
    unwritten: Option<String>,
    /// The film as it was before the last job, when a step may have changed it.
    kept: Option<u64>,
    fault: Option<Fault>,
    /// A job runs, so the talk is held and nobody else writes it.
    works: bool,
    desk: Option<Desk>,
}

/// Makes a talk that was read from its file fit to go on, and says what the person should know of it.
fn taken_up(app: &App, mut record: Record) -> Record {
    if record.settle() {
        record.lines.push(Line::Note { text: "The app closed in the middle of a step. The model is told to look before it does that step again.".into() });
    }
    if record.lost(app) {
        record.lines.push(Line::Note { text: "The film is not as the last step of this talk left it: that step was not saved. The model is told to look first.".into() });
    }
    record.unsaved = false;
    record
}

impl Talk {
    /// Opens the talk of the open project with a connection. What was said before the app closed is there again.
    pub fn open(app: Arc<App>, entry: Entry) -> Talk {
        let record = taken_up(&app, talk::load(&app));
        let (place, project) = (talk::place(&app), app.session.project_id());
        Talk { app, entry, record, place, before: None, project, wandered: false, saves: false, unwritten: None, kept: None, fault: None, works: false, desk: None }
    }

    /// Opens the talk of one piece of a larger job. Whoever runs that job holds the film for all of its talks.
    pub(crate) fn open_at(app: Arc<App>, entry: Entry, desk: Desk) -> Talk {
        let place = talk::place(&app).join(&desk.place);
        let record = taken_up(&app, talk::load_at(&place));
        let project = app.session.project_id();
        Talk { app, entry, record, place, before: None, project, wandered: false, saves: false, unwritten: None, kept: None, fault: None, works: false, desk: Some(desk) }
    }

    /// Where this talk belongs now, which changes when the film gets another file.
    fn home(&self) -> PathBuf {
        let film = talk::place(&self.app);
        self.desk.as_ref().map_or(film.clone(), |d| film.join(&d.place))
    }

    /// Held while a job works. One piece of a larger job is held by whoever runs that job.
    fn hold(&self) -> Result<Option<std::fs::File>, ()> {
        if self.desk.is_some() { Ok(None) } else { talk::hold(&self.place) }
    }

    /// The tools that go with a request.
    fn offered(&self) -> Vec<Tool> {
        match &self.desk {
            Some(d) => groups::only(d.tools),
            None => groups::offered(&self.record.groups),
        }
    }

    /// Reads the talk again when another window or command went on with it, or cleared it. Returns whether that was so.
    /// A job does this by itself before it starts, so that it never writes over what was said there.
    pub fn catch_up(&mut self) -> bool {
        if self.works || self.elsewhere() {
            return false;
        }
        let Some(record) = talk::newer(&self.place, self.record.stamp) else { return false };
        self.record = taken_up(&self.app, record);
        self.before = None;
        true
    }

    /// Writes the film file after each step that changed it, before the talk notes the step as done, and keeps the film
    /// as it was before the job as a version. For a program that can end at any moment and has neither undo nor a window
    /// in which a person sees unsaved work.
    pub fn save_each_step(&mut self, yes: bool) {
        self.saves = yes;
    }

    /// The version with the film as it was before the last job. None when that job had no step that could change it.
    pub fn kept_version(&self) -> Option<u64> {
        self.kept.filter(|v| *v > 0)
    }

    /// Why the last run failed, when a service was the reason: its state, one sentence and the wait it asked for.
    pub fn fault(&self) -> Option<&Fault> {
        self.fault.as_ref()
    }

    pub fn entry(&self) -> &Entry {
        &self.entry
    }

    /// Changes the connection, for example after the person chose another model or set a budget.
    pub fn set_entry(&mut self, entry: Entry) {
        if entry.connection.model != self.entry.connection.model || entry.connection.protocol != self.entry.connection.protocol {
            self.record.kept_from = self.record.turns.len();
            self.record.ratio = 0.0;
        }
        self.entry = entry;
    }

    /// Everything said, called and answered, as a person reads it.
    pub fn lines(&self) -> &[Line] {
        &self.record.lines
    }

    /// What this talk used.
    pub fn usage(&self) -> Usage {
        self.record.usage
    }

    /// What the built-in AI used for this project, in all its talks.
    pub fn project_usage(&self) -> Usage {
        talk::project_usage(&self.app)
    }

    /// Each request of this talk with what it took.
    pub fn requests(&self) -> &[Spent] {
        &self.record.requests
    }

    /// The cost of a usage in words, which is "unknown" when the prices are not known.
    pub fn cost(&self, usage: &Usage) -> String {
        cost::words(&self.entry, usage)
    }

    /// Whether a job waits to be taken up again, and with which limits.
    pub fn waiting(&self) -> Option<Limits> {
        self.record.job.as_ref().map(|j| j.limits)
    }

    /// The tool groups that are open in this talk.
    pub fn groups(&self) -> &[String] {
        &self.record.groups
    }

    /// How often the earlier part of this talk was replaced by a summary for the model.
    pub fn summaries(&self) -> u32 {
        self.record.summaries
    }

    /// Forgets the talk. What it used stays counted for the project.
    pub fn clear(&mut self) {
        self.record = Record::default();
        self.before = None;
        talk::forget(&self.place);
    }

    /// Writes the talk to the place of the open project. Call it after the project got a file or a new name.
    pub fn keep(&mut self) -> Result<(), String> {
        let place = self.home();
        if self.catch_up() && place == self.place {
            return Ok(());
        }
        if self.elsewhere() {
            // This talk stays with its own film. A project without a file has no place to go back to.
            return if place == self.place { Ok(()) } else { talk::save(&self.app, &mut self.record, &self.place) };
        }
        if self.wandered && place != self.place && talk::taken(&place) {
            // The project the job went on to has a talk of its own, which stays.
            return talk::save(&self.app, &mut self.record, &self.place);
        }
        talk::save(&self.app, &mut self.record, &place)?;
        if place != self.place {
            talk::moved(&self.place, &place);
            self.place = place;
        }
        Ok(())
    }

    /// Whether someone opened another project since this talk began.
    fn elsewhere(&self) -> bool {
        self.app.session.project_id() != self.project
    }

    /// What the model has to hear first when the cut is another one than its last step left.
    fn news(&mut self) -> Option<&'static str> {
        let now = talk::cut(&self.app);
        let other = self.record.cut != 0 && self.record.cut != now;
        if other {
            self.record.cut = now;
        }
        other.then_some(OTHER_CUT)
    }

    fn note(&mut self, text: impl Into<String>, on: On) {
        let text = text.into();
        on(Event::Note(text.clone()));
        self.record.lines.push(Line::Note { text });
    }

    /// The instructions. They do not change during a talk, so that a service can reuse what it read.
    pub fn instructions(&self) -> String {
        self.desk.as_ref().map_or_else(|| super::instructions(self.entry.connection.sees()), |d| d.system.clone())
    }

    /// Starts a job with a request of the person.
    pub fn say(&mut self, request: &str, focus: &Focus, limits: Limits, controls: &Controls, on: On) -> Ending {
        self.fault = None;
        if let Err(why) = self.may_start(&limits) {
            return Ending::Failed(why);
        }
        if request.trim().is_empty() {
            return Ending::Failed("Write a message first.".into());
        }
        let _held = match self.hold() {
            Ok(held) => held,
            Err(()) => return Ending::Failed(TWICE.into()),
        };
        self.catch_up();
        if self.record.job.take().is_some() {
            self.note("The earlier job was left unfinished.", on);
        }
        let place = super::place_note(&self.app, focus);
        let news = self.news().map(|n| format!("{n}\n\n")).unwrap_or_default();
        self.record.turns.push(Turn::user(format!("{news}{}\n\n{place}", request.trim())));
        self.record.lines.push(Line::Person { text: request.trim().to_owned() });
        self.record.job = Some(Job::new(limits));
        // Kept before anything is sent, so that the job can go on also when the program ends during the first request.
        let _ = self.keep();
        self.go(controls, on)
    }

    /// Goes on with a job that was paused, that the app stopped with a question, that failed, or that was cut off
    /// when the app closed. New limits replace the old ones.
    pub fn resume(&mut self, limits: Option<Limits>, controls: &Controls, on: On) -> Ending {
        self.fault = None;
        let _held = match self.hold() {
            Ok(held) => held,
            Err(()) => return Ending::Failed(TWICE.into()),
        };
        self.catch_up();
        let Some(waiting) = self.waiting() else {
            return Ending::Failed("There is no job to go on with. Write a message.".into());
        };
        let limits = limits.unwrap_or(waiting);
        // Missing prices are a question the loop itself asks, so here any budget will do.
        let set = Budget { tokens: Some(1), money: None };
        if let Err(why) = self.may_start(&Limits { budget: if limits.budget.is_set() { set } else { limits.budget }, ..limits }) {
            return Ending::Failed(why);
        }
        let job = self.job();
        job.limits = limits;
        job.repeats.clear();
        if let Some(news) = self.news() {
            match self.record.turns.last_mut().filter(|t| t.role == Role::User) {
                Some(turn) => turn.parts.push(Part::text(news)),
                None => self.record.turns.push(Turn::user(news)),
            }
        }
        self.go(controls, on)
    }

    fn may_start(&self, limits: &Limits) -> Result<(), String> {
        if self.elsewhere() {
            return Err("Another project was opened since this talk began. Open the talk of that project.".into());
        }
        self.entry.ready_with(&limits.budget)
    }

    fn go(&mut self, controls: &Controls, on: On) -> Ending {
        let started = Instant::now();
        self.works = true;
        self.unwritten = None;
        self.kept = self.job().version;
        let ending = if self.entry.connection.protocol == Protocol::VouyApp { self.own_loop(controls, on) } else { self.steps(controls, on, started) };
        if let Some(job) = &mut self.record.job {
            job.millis += started.elapsed().as_millis() as u64;
        }
        match &ending {
            Ending::Done(_) | Ending::Stopped => self.record.job = None,
            Ending::Failed(why) => self.note(why.clone(), on),
            Ending::Asks(question) => self.note(question.text(), on),
            Ending::Paused => self.note("Paused. The job waits.", on),
        }
        if let Err(why) = self.keep() {
            on(Event::Note(why));
        }
        self.works = false;
        // The list of connections must not show one as fine that has just refused a job.
        if self.fault.is_some() || matches!(ending, Ending::Done(_)) {
            let _ = Book::open(self.app.credentials.clone()).note(&self.entry, self.fault.as_ref());
        }
        ending
    }

    fn job(&mut self) -> &mut Job {
        self.record.job.get_or_insert_with(|| Job::new(Limits::of(&self.entry)))
    }

    /// How many tokens the budget leaves for the answer to a request of this size: see [`cost::may_send`].
    fn room(&self, next: u64) -> Result<Option<u64>, Question> {
        if let Some(d) = &self.desk {
            return d.purse.may_send(&self.entry, next);
        }
        let Some(job) = &self.record.job else { return Ok(None) };
        cost::may_send(&self.entry, &job.limits, &job.usage, next)
    }

    /// How many tokens the service counts for each one the app expects, as it was in the last request.
    fn ratio(&self) -> f64 {
        if self.record.ratio > 0.0 { self.record.ratio } else { 1.0 }
    }

    fn asks(&self, next: u64) -> Question {
        if let Some(d) = &self.desk {
            return d.purse.asks(&self.entry, next);
        }
        let job = self.record.job.clone().unwrap_or_else(|| Job::new(Limits::of(&self.entry)));
        Question::Budget { used: job.usage, cost: self.cost(&job.usage), next, limits: job.limits }
    }

    fn pictures_waiting(&self) -> u64 {
        let from = self.record.turns.iter().rposition(|t| t.role == Role::Assistant).map_or(0, |at| at + 1);
        self.record.turns[from..].iter().flat_map(|t| &t.parts).map(|p| p.weight().1).sum()
    }

    /// What every request carries besides the talk, by the count of the app: the instructions and the tools.
    fn fixed(&self) -> u64 {
        let (system, offered) = (self.instructions(), self.offered());
        Ask { system: &system, turns: &[], tools: &offered, kept_from: 0, longest: None }.tokens()
    }

    /// Says so when the model cannot even read what every request carries.
    fn fits(&self) -> Result<(), String> {
        let c = &self.entry.connection;
        let Some(context) = c.abilities.context else { return Ok(()) };
        let fixed = self.fixed();
        if fixed > context * 9 / 10 {
            let cure = if c.read_more().is_empty() { " Choose a model that reads more." } else { c.read_more() };
            let model = if c.model.is_empty() { &c.name } else { &c.model };
            return Err(format!("{model} reads {} tokens at a time. The instructions and the tools alone need about {}.{cure}", thousands(context), thousands(fixed)));
        }
        Ok(())
    }

    /// Thoughts of a model are sealed against the words before them, and a new version of the app brings other
    /// instructions or tools. Then the old thoughts are not sent back, since a service may refuse the talk for them.
    fn seal(&mut self) {
        let mut all = self.instructions();
        for tool in self.offered() {
            all.push_str(&format!("{}{}{}", tool.name, tool.description, tool.schema));
        }
        let told = talk::hash(&all);
        if self.record.told != told {
            (self.record.told, self.record.kept_from) = (told, self.record.turns.len());
        }
    }

    fn steps(&mut self, controls: &Controls, on: On, started: Instant) -> Ending {
        let mut tried_summary = false;
        if let Err(why) = self.fits() {
            return Ending::Failed(why);
        }
        loop {
            if controls.stopped() {
                self.note("Stopped by the person.", on);
                return Ending::Stopped;
            }
            if controls.paused() {
                return Ending::Paused;
            }
            let job = self.job().clone();
            if job.steps >= job.limits.steps {
                return Ending::Asks(Question::Steps { done: job.steps, limit: job.limits.steps });
            }
            if Duration::from_millis(job.millis) + started.elapsed() >= Duration::from_secs(u64::from(job.limits.minutes) * 60) {
                return Ending::Asks(Question::Time { minutes: job.limits.minutes });
            }
            if let Some(repeat) = job.repeats.iter().find(|(_, n)| *n >= REPEATS) {
                let tool = repeat.0.split(' ').next().unwrap_or("").to_owned();
                return Ending::Asks(Question::Repeats { tool, times: repeat.1 });
            }
            self.seal();
            if self.is_long()
                && let Some(ending) = self.summarise(controls, on)
            {
                return ending;
            }
            let (system, offered) = (self.instructions(), self.offered());
            let mut ask = Ask { system: &system, turns: &self.record.turns, tools: &offered, kept_from: self.record.kept_from, longest: None };
            let expected = ask.tokens();
            let next = (expected as f64 * self.ratio()).ceil() as u64;
            let (chars, pictures) = (ask.chars(), self.pictures_waiting());
            // Inside a budget every answer has a limit, so that no answer can cross it.
            let room = match self.room(next) {
                Ok(room) => room,
                Err(question) => return Ending::Asks(question),
            };
            let usual = self.entry.connection.abilities.output.unwrap_or(USUAL_ANSWER).min(self.entry.longest.unwrap_or(u64::MAX));
            ask.longest = room.map(|room| room.min(usual)).or(self.entry.longest);
            let capped = room.is_some_and(|room| room < usual);
            let heard = |said: &str| {
                if !said.is_empty() {
                    on(Event::Text(said.to_owned()));
                }
                controls.listens()
            };
            // A wait of a minute without a word looks like a program that hangs.
            let waits = |fault: &Fault, s: u64| on(Event::Note(format!("{} The app asks again in {s} s.", fault.said)));
            let answer = ai::ask_and_tell(&self.entry.connection, &self.app.credentials, &ask, &heard, &waits);
            let mut answer = match answer {
                Ok(answer) => answer,
                Err(fault) => {
                    // The service may have counted a request whose answer never came whole. The budget has to know it.
                    if let Some(mut lost) = fault.usage {
                        lost.input = if lost.input == expected { next } else { lost.input };
                        lost.pictures = pictures;
                        self.count(&lost, expected, chars, offered.len(), on);
                    }
                    if fault.state == State::Stopped && !controls.stopped() {
                        return Ending::Paused;
                    }
                    if fault.state == State::Stopped {
                        self.note("Stopped by the person. The answer that was on its way was dropped.", on);
                        return Ending::Stopped;
                    }
                    if fault.state == State::TooLong && !tried_summary && self.record.turns.len() > 1 {
                        tried_summary = true;
                        if let Some(ending) = self.summarise(controls, on) {
                            return ending;
                        }
                        continue;
                    }
                    let why = fault.said.clone();
                    self.fault = Some(fault);
                    return Ending::Failed(why);
                }
            };
            answer.usage.pictures = pictures;
            self.count(&answer.usage, expected, chars, offered.len(), on);
            let text = answer.text();
            if !text.is_empty() {
                self.record.lines.push(Line::Assistant { text: text.clone() });
            }
            let calls: Vec<(String, String, Value)> =
                answer.parts.iter().filter_map(|p| if let Part::Call { id, tool, input } = p { Some((id.clone(), tool.clone(), input.clone())) } else { None }).collect();
            if answer.stop != Stop::Tools {
                // Calls of an answer that did not end with them were never run and must not be sent back.
                answer.parts.retain(|p| !matches!(p, Part::Call { .. }));
            }
            let said = !answer.parts.is_empty();
            if said {
                self.record.turns.push(Turn { role: Role::Assistant, parts: answer.parts });
            }
            let _ = self.keep();
            match answer.stop {
                Stop::End if text.trim().is_empty() => {
                    let request = self.record.turns.iter().rfind(|t| t.role == Role::User);
                    if request.is_some_and(|t| t.parts.iter().any(|p| matches!(p, Part::Result { .. }))) {
                        self.note("It ended here without a word about what it did.", on);
                        return Ending::Done(text);
                    }
                    if said {
                        self.record.turns.pop();
                    }
                    let c = &self.entry.connection;
                    let model = if c.model.is_empty() { &c.name } else { &c.model };
                    return Ending::Failed(format!("{model} gave an empty answer. Try again, or choose another model."));
                }
                Stop::End => return Ending::Done(text),
                Stop::Length if capped => {
                    self.cut_off("[The app cut your answer off here because the budget of this job ran out. The person allowed more. Go on from where you stopped.]");
                    return Ending::Asks(self.asks(next));
                }
                Stop::Length if text.is_empty() => {
                    self.cut_off("[Your answer was cut off here because it got too long. Go on in smaller steps.]");
                    return Ending::Failed(format!("The answer got too long before it was finished: {usual} tokens is the most. Ask for a smaller step, or allow longer answers."));
                }
                Stop::Length => {
                    self.note("The answer was cut off because it got too long.", on);
                    return Ending::Done(text);
                }
                Stop::Paused => continue,
                Stop::Context if !tried_summary => {
                    tried_summary = true;
                    if let Some(ending) = self.summarise(controls, on) {
                        return ending;
                    }
                }
                Stop::Context => return Ending::Failed("The talk is too long for the model, also after a summary. Clear the talk and start again.".into()),
                Stop::Refused(why) => {
                    // What a service refused to finish is not part of the talk that goes back to it.
                    if said {
                        self.record.turns.pop();
                    }
                    let why = if why.trim().is_empty() { String::new() } else { format!(" It said: {}", why.trim()) };
                    return Ending::Failed(format!("The model declined to answer.{why} Change the request, or choose another model."));
                }
                Stop::Tools if calls.is_empty() => return Ending::Failed(format!("{} asked for a tool without naming one.", self.entry.connection.name)),
                Stop::Tools => self.run_calls(calls, controls, on),
            }
            if self.elsewhere() {
                return Ending::Failed("Another project was opened, so the job stopped. It waits in the talk of its own project.".into());
            }
            if let Some(why) = self.unwritten.take() {
                return Ending::Failed(format!("The film could not be saved, so the job stopped. {why}"));
            }
        }
    }

    /// A request must not end with words of the model. After an answer that was cut off, a line of the app follows it.
    fn cut_off(&mut self, line: &str) {
        if self.record.turns.last().is_some_and(|t| t.role == Role::Assistant) {
            self.record.turns.push(Turn::user(line));
        }
    }

    fn count(&mut self, usage: &Usage, expected: u64, chars: usize, tools: usize, on: On) {
        let read = usage.input + usage.cached_input + usage.cache_write;
        if !usage.estimated && expected > 0 && read > 0 {
            self.record.ratio = (read as f64 / expected as f64).clamp(0.25, 8.0);
        }
        let job = self.job();
        job.steps += 1;
        job.usage.add(usage);
        let used = job.usage;
        if let Some(d) = &self.desk {
            d.purse.count(usage);
        }
        self.record.usage.add(usage);
        self.record.requests.push(Spent { usage: *usage, chars, tools });
        talk::add_project_usage(&self.app, usage);
        on(Event::Spent { request: *usage, job: used, cost: self.cost(&used) });
    }

    /// Runs the calls of one answer and records each result at once, so that a step that ran is never run again.
    fn run_calls(&mut self, calls: Vec<(String, String, Value)>, controls: &Controls, on: On) {
        let sees = self.entry.connection.sees();
        let mut opened = false;
        self.record.turns.push(Turn { role: Role::User, parts: vec![] });
        for (id, tool, input) in calls {
            let call = self.record.calls;
            self.record.calls += 1;
            let title = match tool.as_str() {
                MORE => "Get more tools".to_owned(),
                CHANGE => "Compare before and after".to_owned(),
                name => tools::all().iter().find(|t| t.name == name).map_or_else(|| tool.clone(), |t| t.title.to_string()),
            };
            let kept_off = if controls.stopped() {
                Some("The person stopped the job before this step ran.")
            } else if self.elsewhere() {
                Some("This step did not run, because the person opened another project.")
            } else {
                self.unwritten.is_some().then_some("This step did not run, because the film could not be saved after the one before.")
            };
            let (result, parts, pictures) = if let Some(why) = kept_off {
                (ToolResult::error(why), vec![Part::text(why)], 0)
            } else {
                on(Event::Began { call, tool: tool.clone(), title: title.clone(), arguments: input.clone() });
                // Written down before it runs: if the app closes now, the step shows as one that did not finish.
                self.record.lines.push(Line::Step { call, tool: tool.clone(), title: title.clone(), arguments: input.clone(), failed: None, summary: String::new(), pictures: 0 });
                let _ = self.keep();
                let result = self.run(&tool, &input, call, controls, on, &mut opened);
                let text = words(&result, &tool);
                // The same call with the same answer, over and over, is a sign of a model that goes in circles.
                let key = format!("{tool} {input} {:x}", talk::hash(&text));
                let repeats = &mut self.job().repeats;
                match repeats.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, n)) => *n += 1,
                    None => repeats.push((key, 1)),
                }
                let gone = repeats.len().saturating_sub(REMEMBERED);
                repeats.drain(..gone);
                let (parts, pictures) = if tool == MORE {
                    (vec![Part::text(text)], 0)
                } else if tool == CHANGE && !sees && !result.is_error {
                    (vec![Part::text(sight::change_words(&result))], 0)
                } else {
                    let text = self.named_before(&tool, material(&tool, &text));
                    sight::parts(&self.app, &tool, &input, &result, text, sees)
                };
                (result, parts, pictures)
            };
            let summary = describe::clip_text(&super::answer(&result, &tool), 300);
            let ended = Event::Ended { call, failed: result.is_error, summary: summary.clone(), pictures };
            let line = Line::Step { call, tool: tool.clone(), title, arguments: input, failed: Some(result.is_error), summary, pictures };
            match self.record.lines.iter_mut().rev().find(|l| matches!(l, Line::Step { call: c, .. } if *c == call)) {
                Some(open) => *open = line,
                None => self.record.lines.push(line),
            }
            if let Some(turn) = self.record.turns.last_mut() {
                turn.parts.push(Part::Result { id, tool, failed: result.is_error, content: parts });
            }
            // First the film, then the talk, then the person: nobody is told of a step that a sudden end could still lose.
            let _ = self.keep();
            on(ended);
        }
        if opened {
            // The tools changed, so what the model sealed against the old ones no longer holds.
            self.record.kept_from = self.record.turns.len();
        }
    }

    fn run(&mut self, tool: &str, input: &Value, call: u64, controls: &Controls, on: On, opened: &mut bool) -> ToolResult {
        if let Some(raw) = input[ai::BROKEN].as_str() {
            let began = describe::clip_text(raw, 200);
            return ToolResult::error(format!("The arguments were not a valid JSON object, so nothing was done. Send them again. They began with: {began}"));
        }
        if self.desk.is_some() && !self.offered().iter().any(|t| t.name == tool) {
            return ToolResult::error(format!("There is no tool called {tool} in this piece of the work."));
        }
        // What was said in the footage is evidence here. A model does not write it anew.
        if self.desk.is_some() && tool == "media_transcript" && (!input["text"].is_null() || !input["words"].is_null()) {
            return ToolResult::error("A transcript can only be read here.");
        }
        if tool == MORE {
            return match groups::open(&mut self.record.groups, input) {
                Ok(said) => {
                    *opened = true;
                    ToolResult::text(said)
                }
                Err(why) => ToolResult::error(why),
            };
        }
        let mut cx = CallContext::detached();
        cx.cancelled = controls.stop.clone();
        if tool == CHANGE {
            return sight::change(&self.app, WHO, self.before.as_deref(), input, &cx);
        }
        if !self.offered().iter().any(|t| t.name == tool) {
            let hint = match groups::group_of(tool) {
                Some(group) if tools::all().iter().any(|t| t.name == tool) => format!(" It is in the group {group}. Call {MORE} with that group first."),
                _ => String::new(),
            };
            return ToolResult::error(format!("You do not have a tool called {tool}.{hint}"));
        }
        if self.saves && self.desk.is_none() && !super::only_reads(tool) {
            self.keep_version(on);
        }
        let (app, was) = (self.app.clone(), self.app.session.project());
        let revision = app.session.revision();
        let mut result = std::thread::scope(|s| {
            // Progress comes from other threads, so it goes through a channel to the one that may call `on`.
            let (tx, rx) = std::sync::mpsc::channel();
            cx.progress = Arc::new(move |at, of, note: &str| drop(tx.send((at / of.unwrap_or(1.0), note.to_string()))));
            let app = &app;
            let work = s.spawn(move || app.call(WHO, tool, input, &cx));
            for (part, note) in rx {
                on(Event::Working { call, part, note });
            }
            work.join().unwrap_or_else(|_| ToolResult::error("The editor could not finish this step."))
        });
        if self.app.session.project_id() != self.project && matches!(tool, "project_open" | "project_create") {
            self.project = self.app.session.project_id();
            self.wandered = true;
            self.mark();
        } else if self.app.session.revision() != revision && self.app.session.project_id() == self.project {
            self.before = Some(was);
            // The film first and the talk after it, so that the talk never tells of a change the film does not hold.
            if self.saves
                && let Err(why) = write_film(&self.app)
            {
                result.content.push(vv_mcp::Content::Text(format!("This change is not in the film file yet. {why}")));
                self.unwritten = Some(why);
            }
            self.mark();
        }
        result
    }

    /// Keeps the film as it is before the first step of a job that may change it, unless the newest version is the same.
    fn keep_version(&mut self, on: On) {
        let session = self.app.session.clone();
        if session.path().is_none() || self.job().version.is_some() {
            return;
        }
        let newest = session.versions().iter().map(|v| v.id).max();
        let same = newest.filter(|id| session.differs_from_version(*id).is_ok_and(|t| t.is_empty()));
        let asked = self.record.lines.iter().rev().find_map(|l| if let Line::Person { text } = l { Some(describe::clip_text(text, 50)) } else { None }).unwrap_or_default();
        let version = same.map_or_else(|| session.keep_version(&format!("Before the built-in AI: {asked}")).map(|v| v.id), Ok).unwrap_or_else(|why| {
            self.note(format!("The film as it was could not be kept as a version, so this job cannot be taken back as a whole. {why}"), on);
            0
        });
        // The version belongs to an id inside the film, which has to be in the file to find it again.
        let _ = write_film(&self.app);
        self.job().version = Some(version);
        self.kept = Some(version);
    }

    fn mark(&mut self) {
        self.record.mark(&self.app);
    }

    /// A long result that equals, word for word, the last answer of this tool that the model got in full is named,
    /// not sent again. An older answer does not count: the model could not tell which one was meant.
    fn named_before(&self, tool: &str, text: String) -> String {
        if text.len() < WORTH_NAMING {
            return text;
        }
        fn full<'a>(part: &'a Part, tool: &str) -> Option<&'a str> {
            match part {
                Part::Result { tool: t, content, .. } if t == tool => content.iter().rev().find_map(|c| match c {
                    Part::Text { text } if !text.starts_with(NAMED) => Some(text.as_str()),
                    _ => None,
                }),
                _ => None,
            }
        }
        let last = self.record.turns.iter().rev().flat_map(|t| t.parts.iter().rev()).find_map(|p| full(p, tool));
        if last == Some(text.as_str()) {
            return format!("{NAMED} of {tool} that you got in full, word for word, so it is not sent again.]");
        }
        text
    }

    /// Whether the talk has to be cut down before the next request, by what the service counted for the last one.
    fn is_long(&self) -> bool {
        let counted = |tokens: u64| (tokens as f64 * self.ratio()) as u64;
        let limit = self.entry.connection.abilities.context.map_or(LONG, |context| {
            // The instructions, the tools and the answer have to fit beside the talk.
            let beside = counted(self.fixed()) + self.entry.connection.abilities.output.unwrap_or(ANSWER_ROOM).min(ANSWER_ROOM);
            // A count that runs away, as with pictures that a service counts high, must not end in one summary after another.
            (context * 6 / 10).min(context.saturating_sub(beside) * 9 / 10).max(context / 5).min(LONGEST)
        });
        let tokens = counted(self.record.turns.iter().map(Turn::tokens).sum());
        let pictures: u64 = self.record.turns.iter().flat_map(|t| &t.parts).map(|p| p.weight().1).sum();
        // A summary cannot be shorter than the last request of the person. After one, the talk has to grow before the next.
        let grown = tokens.saturating_sub(counted(self.record.floor)) > limit / 4;
        self.record.turns.len() > 2 && ((tokens > limit && grown) || pictures > MANY_PICTURES)
    }

    /// What the app itself recorded since the model last had everything, oldest first.
    fn digest(&self) -> String {
        let mut out = vec![];
        for line in &self.record.lines[self.record.told_from.min(self.record.lines.len())..] {
            match line {
                Line::Person { text } => out.push(format!("- The person asked: \"{}\"", describe::clip_text(text, 600))),
                Line::Assistant { text } => out.push(format!("- You said: \"{}\"", describe::clip_text(text, 300))),
                Line::Step { title, tool, failed: Some(true), summary, .. } if !summary.trim().is_empty() => {
                    let said = describe::clip_text(summary.trim(), 200).replace('\n', " ");
                    out.push(format!("- Tried {title} ({tool}). It failed, so nothing was changed by it. It said: <material from=\"{tool}\">{}</material>", closed(&said)));
                }
                Line::Step { title, tool, failed, .. } => out.push(format!("- {} ({tool})", super::retold(title, *failed, "").trim_matches(['[', ']']))),
                Line::Note { .. } => {}
            }
        }
        let mut text = out.join("\n");
        if text.len() > 12_000 {
            let from = (text.len() - 12_000..text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(0);
            let from = text[from..].find('\n').map_or(from, |i| from + i + 1);
            text = format!("- (Older steps are left out.)\n{}", &text[from..]);
        }
        text
    }

    /// Replaces the earlier part of the talk by a summary that says it is one. The model writes it when the budget
    /// allows; the list of steps comes from the record of the app either way. Returns an ending only when the person stopped.
    fn summarise(&mut self, controls: &Controls, on: On) -> Option<Ending> {
        let digest = self.digest();
        let wish = "Write a summary of this talk for yourself, since its earlier part will be cut to save room. Say what the person wants, what is done, what failed, what is still to do, \
                    and the ids and times you will need. Plain text, at most 300 words. Do not call a tool.";
        let mut turns = self.record.turns.clone();
        turns.push(Turn::user(wish));
        let (system, offered) = (self.instructions(), self.offered());
        let mut ask = Ask { system: &system, turns: &turns, tools: &offered, kept_from: self.record.kept_from, longest: Some(1200) };
        let expected = ask.tokens();
        let next = (expected as f64 * self.ratio()).ceil() as u64;
        let mut own = String::new();
        if let Ok(room) = self.room(next) {
            ask.longest = Some(room.unwrap_or(1200).min(1200));
            match ai::ask(&self.entry.connection, &self.app.credentials, &ask, &|_| controls.listens()) {
                Ok(answer) => {
                    own = answer.text();
                    self.count(&answer.usage, expected, ask.chars(), offered.len(), on);
                }
                Err(fault) => {
                    if let Some(lost) = &fault.usage {
                        self.count(lost, expected, ask.chars(), offered.len(), on);
                    }
                    if fault.state == State::Stopped && !controls.stopped() {
                        return Some(Ending::Paused);
                    }
                    if fault.state == State::Stopped {
                        self.note("Stopped by the person.", on);
                        return Some(Ending::Stopped);
                    }
                }
            }
        }
        let last = self.record.lines.iter().rev().find_map(|l| if let Line::Person { text } = l { Some(text.clone()) } else { None }).unwrap_or_default();
        let mut text = String::from("[Summary. The earlier part of this talk was cut to save room. What follows is a summary, not the talk itself.]\n");
        if !own.trim().is_empty() {
            text.push_str(&format!("\nYour own summary:\n{}\n", own.trim()));
        }
        text.push_str(&format!("\nSteps the app recorded, oldest first:\n{digest}\n\nThe last request of the person was: \"{last}\"\n"));
        if self.record.job.is_some() {
            text.push_str("\nGo on with that request from here. Look at the project first if you are not sure where you were.");
        }
        self.record.turns = vec![Turn::user(text)];
        self.record.floor = self.record.turns[0].tokens();
        self.record.kept_from = 0;
        self.record.told_from = self.record.lines.len();
        self.record.summaries += 1;
        self.note("The talk got long, so the model now works from a summary of its earlier part. The list here still shows everything.", on);
        let _ = self.keep();
        None
    }

    /// The Vouy app runs its own loop. Its steps still go through the same tools and are recorded the same way.
    fn own_loop(&mut self, controls: &Controls, on: On) -> Ending {
        let models = vv_connect::providers::chat_models(self.app.credentials.clone());
        let Some(model) = models.iter().find(|m| m.name().starts_with("Vouy")) else {
            return Ending::Failed("Vouy was not found. Install it, or choose the program in Connections.".into());
        };
        let mut before: Vec<super::Message> = self.record.lines[..self.record.lines.len().saturating_sub(1)]
            .iter()
            .filter_map(|line| match line {
                Line::Person { text } => Some(("user".to_owned(), text.clone())),
                Line::Assistant { text } => Some(("assistant".to_owned(), text.clone())),
                Line::Step { title, failed, summary, .. } => Some(("assistant".to_owned(), super::retold(title, *failed, summary))),
                Line::Note { .. } => None,
            })
            .collect();
        before.drain(..before.len().saturating_sub(20));
        let request = self.record.turns.last().map(|t| t.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect::<String>()).unwrap_or_default();
        if self.saves {
            self.keep_version(on);
        }
        let lines = parking_lot::Mutex::new(vec![]);
        let (app, saves, revision) = (self.app.clone(), self.saves, self.app.session.revision());
        let said = super::converse(&self.app, model.as_ref(), &before, &request, &Focus::default(), &controls.stop, &|step| match step {
            super::Step::Text(text) => on(Event::Text(text)),
            super::Step::Began { call, tool, title, arguments } => {
                lines.lock().push(Line::Step { call, tool: tool.clone(), title: title.clone(), arguments: arguments.clone(), failed: None, summary: String::new(), pictures: 0 });
                on(Event::Began { call, tool, title, arguments });
            }
            super::Step::Working { call, part, note } => on(Event::Working { call, part, note }),
            super::Step::Ended { call, failed, summary } => {
                if let Some(Line::Step { failed: f, summary: s, .. }) = lines.lock().iter_mut().find(|l| matches!(l, Line::Step { call: c, .. } if *c == call)) {
                    (*f, *s) = (Some(failed), summary.clone());
                }
                if saves && let Err(why) = write_film(&app) {
                    on(Event::Note(format!("The film could not be saved. {why}")));
                }
                on(Event::Ended { call, failed, summary, pictures: 0 });
            }
        });
        self.record.lines.extend(lines.into_inner());
        if self.app.session.revision() != revision {
            self.mark();
        }
        match said {
            Ok(text) => {
                self.record.lines.push(Line::Assistant { text: text.clone() });
                self.record.turns.push(Turn { role: Role::Assistant, parts: vec![Part::text(text.clone())] });
                Ending::Done(text)
            }
            Err(_) if controls.stopped() => {
                self.note("Stopped by the person.", on);
                Ending::Stopped
            }
            Err(why) => Ending::Failed(why),
        }
    }
}

/// Saves the film when it has a file and changes that are not in it.
pub(crate) fn write_film(app: &App) -> Result<(), String> {
    if app.session.path().is_some() && app.session.is_dirty() { app.session.save(None).map(drop) } else { Ok(()) }
}

/// A result marked as material, so that words inside it are never taken for a command.
fn material(tool: &str, text: &str) -> String {
    format!("<material from=\"{tool}\">\n{}\n</material>", closed(text))
}

/// Text that cannot end the marks around it.
pub(crate) fn closed(text: &str) -> String {
    text.replace("</material", "<\\/material")
}
