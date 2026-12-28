//! The talk with the built-in AI as the window holds it: what is shown, what runs, and what waits for the person.
//!
//! The engine keeps the talk itself (`vv_tools::assistant::Talk`). While a job runs it is on a thread of its own and
//! tells what happens; when the job ends it comes back, and the lines it kept replace what was heard on the way.

pub mod film;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui::{App, AppContext, Context, Entity, Global, Image, ImageFormat};
use serde_json::Value;
use vv_ai::Focus;
use vv_connect::ai::{Entry, Part, Turn, Usage};
use vv_tools::assistant::{Controls, Ending, Event, Limits, Line, Question, Talk};
use vv_tools::director::{self, Director, Standing};

use crate::agents;
use crate::connections::own;
use crate::state::{AppEvent, app};

/// How long the window gathers what it hears before it draws again.
const GATHER: Duration = Duration::from_millis(50);

/// The step that runs now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Working {
    pub call: u64,
    pub part: f64,
    pub note: String,
}

/// Everything the panel draws. There is no window and no service in here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub lines: Vec<Line>,
    /// How much was heard, so that the window knows when there is more.
    pub heard: u64,
    /// Words of the answer that is still coming.
    pub coming: String,
    pub running: bool,
    /// Since when the service owes an answer.
    pub asked: Option<Instant>,
    /// Pause was pressed, and the running step still has to end.
    pub pausing: bool,
    pub stopping: bool,
    pub working: Option<Working>,
    /// The app stopped the job by a rule and asks.
    pub asks: Option<Question>,
    /// A job that can go on, with its limits.
    pub waits: Option<Limits>,
    /// The person paused it, so nothing went wrong.
    pub paused: bool,
    /// Why nothing was sent. The talk itself does not hold this.
    pub refused: Option<String>,
    /// The last request, the running or last job, this talk, and all talks of the film.
    pub last: Option<Usage>,
    pub job: Usage,
    pub talk: Usage,
    pub film: Usage,
}

impl Shown {
    /// Takes over what the engine kept.
    pub fn settle(&mut self, talk: &Talk) {
        self.lines = talk.lines().to_vec();
        self.coming.clear();
        self.working = None;
        self.waits = talk.waiting();
        self.last = talk.requests().last().map(|r| r.usage);
        self.talk = talk.usage();
        self.film = talk.project_usage();
        (self.running, self.pausing, self.stopping) = (false, false, false);
    }

    /// A job begins, with the words of the person if there are any.
    pub fn begin(&mut self, request: Option<&str>) {
        if let Some(text) = request {
            self.lines.push(Line::Person { text: text.trim().to_owned() });
            self.job = Usage::default();
        }
        (self.asks, self.waits, self.refused) = (None, None, None);
        (self.running, self.pausing, self.stopping) = (true, false, false);
        self.asked = Some(Instant::now());
        self.coming.clear();
    }

    fn end_words(&mut self) {
        let text = std::mem::take(&mut self.coming);
        if !text.trim().is_empty() {
            self.lines.push(Line::Assistant { text });
        }
    }

    pub fn hear(&mut self, e: Event) {
        self.heard += 1;
        match e {
            Event::Text(t) => {
                if !self.coming.is_empty() || !t.trim().is_empty() {
                    self.coming.push_str(&t);
                }
            }
            Event::Began { call, tool, title, arguments } => {
                self.end_words();
                self.working = Some(Working { call, ..Default::default() });
                self.lines.push(Line::Step { call, tool, title, arguments, failed: None, summary: String::new(), pictures: 0 });
            }
            Event::Working { call, part, note } => self.working = Some(Working { call, part, note }),
            Event::Ended { call, failed, summary, pictures } => {
                self.asked = Some(Instant::now());
                if self.working.as_ref().is_some_and(|w| w.call == call) {
                    self.working = None;
                }
                let step = self.lines.iter_mut().rev().find(|l| matches!(l, Line::Step { call: c, .. } if *c == call));
                if let Some(Line::Step { failed: f, summary: s, pictures: p, .. }) = step {
                    (*f, *s, *p) = (Some(failed), summary, pictures);
                }
            }
            Event::Spent { request, job, .. } => {
                self.last = Some(request);
                self.job = job;
                self.talk.add(&request);
                self.film.add(&request);
            }
            Event::Note(text) => {
                self.end_words();
                self.lines.push(Line::Note { text });
            }
        }
    }

    /// The job ended. The lines are those of the engine already, so only what is not in them is kept here.
    pub fn end(&mut self, ending: Ending) {
        self.paused = matches!(ending, Ending::Paused);
        match ending {
            Ending::Asks(q) => self.asks = Some(q),
            // A job that never began left no line that says why.
            Ending::Failed(why) if !matches!(self.lines.last(), Some(Line::Note { text }) if *text == why) => self.refused = Some(why),
            _ => {}
        }
    }

    /// For how long the service has not answered, once that is worth a word.
    pub fn thinks_for(&self) -> Option<Duration> {
        const LONG: Duration = Duration::from_secs(20);
        self.asked.filter(|_| self.running && self.working.is_none() && self.coming.is_empty()).map(|t| t.elapsed()).filter(|d| *d >= LONG)
    }

    /// The program closed in the middle of the last job. A job that waits for another reason has that as its last line.
    pub fn cut_off(&self) -> bool {
        self.waits.is_some() && !self.running && self.asks.is_none() && !matches!(self.lines.last(), None | Some(Line::Note { .. }))
    }

    /// Whether the newest step is one that opens a film.
    fn opens_a_film(&self) -> bool {
        let last = self.lines.iter().rev().find_map(|l| if let Line::Step { tool, .. } = l { Some(tool.as_str()) } else { None });
        matches!(last, Some("project_open" | "project_create"))
    }
}

const ROUND: u64 = 10_000;

/// Limits with which a job can go on after a question of the app: the limit it hit, raised by as much again.
pub fn raised(q: &Question, now: Limits, usual: Limits) -> Limits {
    let mut l = now;
    match q {
        Question::Budget { used, next, .. } => {
            let more = usual.budget.tokens.unwrap_or(own::SUGGESTED);
            match (l.budget.tokens, l.budget.money) {
                (None, Some(money)) => l.budget.money = Some(money + usual.budget.money.unwrap_or(money).max(money)),
                // A round number: nobody asks for 888,784 tokens.
                (tokens, _) => l.budget.tokens = Some((tokens.unwrap_or(0).max(used.tokens() + next) + more).next_multiple_of(ROUND.min(more).max(1))),
            }
        }
        Question::NoPrices { .. } => {
            l.budget.tokens = Some(usual.budget.tokens.unwrap_or(own::SUGGESTED));
            l.budget.money = None;
        }
        Question::Steps { done, .. } => l.steps = (*done).max(l.steps) + usual.steps,
        Question::Time { minutes } => l.minutes = (*minutes).max(l.minutes) + usual.minutes,
        Question::Repeats { .. } => {}
    }
    l
}

/// Pairs the steps with the pictures in their answers. Both stand in the same order; an answer without a step is one
/// that was never run, and steps before the last summary have no answer any more.
fn pair(lines: &[Line], turns: &[Turn]) -> HashMap<u64, Vec<(String, String)>> {
    let answers: Vec<_> = turns.iter().flat_map(|t| &t.parts).rev().filter_map(|p| if let Part::Result { tool, content, .. } = p { Some((tool, content)) } else { None }).collect();
    let starts = |c: &[Part], with: &str| matches!(c.first(), Some(Part::Text { text }) if text.starts_with(with));
    let (mut at, mut out) = (0, HashMap::new());
    for line in lines.iter().rev() {
        let Line::Step { call, tool, failed, .. } = line else { continue };
        // A step without an end has an answer only when the app was closed in the middle of it.
        let fits = |c: &[Part]| starts(c, "This step was interrupted") == failed.is_none() && !starts(c, "This step did not run");
        let Some(found) = answers[at..].iter().position(|(t, c)| *t == tool && fits(c)) else { continue };
        let content = answers[at + found].1;
        at += found + 1;
        let pictures: Vec<_> = content.iter().filter_map(|p| if let Part::Picture { data, mime, .. } = p { Some((mime.clone(), data.clone())) } else { None }).collect();
        if !pictures.is_empty() {
            out.insert(*call, pictures);
        }
    }
    out
}

/// Where the engine keeps the talk of a film.
// NEXT: ask the engine for this, as soon as it tells the place of a talk or hands out whole answers and pictures.
fn place(data: &Path, film: Option<PathBuf>) -> PathBuf {
    let talks = data.join("talks");
    let Some(path) = film else { return talks.join("unsaved") };
    let full = path.canonicalize().unwrap_or(path);
    let stem: String = full.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default().chars().filter(|c| c.is_alphanumeric() || *c == '-').take(40).collect();
    let hash = full.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    talks.join(format!("{stem}-{hash:016x}"))
}

/// Bytes from text in base 64, as the talk keeps pictures.
fn decoded(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=' && !c.is_ascii_whitespace()) {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Some(out)
}

fn picture((mime, data): &(String, String)) -> Option<Arc<Image>> {
    Some(Arc::new(Image::from_bytes(ImageFormat::from_mime_type(mime)?, decoded(data)?)))
}

enum What {
    Say(String, Box<Focus>, Limits),
    GoOn(Option<Limits>),
    Leave,
}

enum News {
    Event(Event),
    End(Ending, Box<Talk>),
    Film(director::Event),
    FilmEnd(director::End, Box<Director>),
}

pub struct Room {
    pub shown: Shown,
    /// None while a job runs, and while no connection was ever chosen.
    talk: Option<Talk>,
    entry: Option<Entry>,
    controls: Arc<Controls>,
    /// The pictures the AI looked at, by the number of the step.
    pictures: HashMap<u64, Vec<Arc<Image>>>,
    /// The person opened another film while a job ran. The engine keeps the talk with its own film.
    left: bool,
    at: PathBuf,
    turn: u64,
    /// The limits of the job that runs or ran last.
    with: Option<Limits>,
    /// Limits for the job that asks, as the person set them now.
    pub next: Option<Limits>,
    /// Resume was pressed while the running step still had to end for the pause.
    again: bool,
    /// Goes up with each request and each other film: then the end of the talk comes into view.
    pub fresh: u64,
    /// The job that runs or ran last makes a whole film in stages. Pause and limits go to it then.
    pub film: bool,
    /// Where the film stands that was begun, also before a restart.
    pub standing: Option<Standing>,
    director: Option<Director>,
}

struct Handle(Entity<Room>);

impl Global for Handle {}

/// The one talk of the window.
pub fn room(cx: &mut App) -> Entity<Room> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let room = cx.new(Room::new);
    cx.set_global(Handle(room.clone()));
    room
}

impl Room {
    fn new(cx: &mut Context<Self>) -> Self {
        let state = app(cx);
        cx.subscribe(&state, |r, _, e, cx| match e {
            AppEvent::Opened => r.other_film(cx),
            AppEvent::Saved(_) => {
                if let Some(Err(why)) = r.talk.as_mut().map(Talk::keep) {
                    crate::commands::complain(why, cx);
                }
                r.at = Self::here(cx);
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let links = own::links(cx);
        cx.observe(&links, |r, _, cx| r.follow(cx)).detach();
        let mut room = Self {
            shown: Shown::default(),
            talk: None,
            entry: None,
            controls: Arc::default(),
            pictures: HashMap::new(),
            left: false,
            at: Self::here(cx),
            turn: 0,
            with: None,
            next: None,
            again: false,
            fresh: 0,
            film: false,
            standing: None,
            director: None,
        };
        room.follow(cx);
        room.look_at_film(cx);
        room
    }

    fn here(cx: &mut App) -> PathBuf {
        let session = app(cx).read(cx).session.clone();
        place(&session.folders().data, session.path())
    }

    /// The connection that answers, or None while no one was chosen.
    pub fn entry(&self) -> Option<&Entry> {
        self.entry.as_ref()
    }

    /// Takes the connection that is chosen now. A running job keeps the one it began with.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let now = own::answers(cx);
        if now != self.entry {
            self.entry = now;
            self.shown.refused = None;
        }
        match (&self.entry, &mut self.talk) {
            (Some(e), Some(talk)) => talk.set_entry(e.clone()),
            (Some(e), None) if !self.shown.running => {
                let talk = Talk::open(agents::app(cx), e.clone());
                self.shown.settle(&talk);
                self.talk = Some(talk);
                self.read(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Another film is open now, with a talk of its own.
    fn other_film(&mut self, cx: &mut Context<Self>) {
        self.at = Self::here(cx);
        if self.shown.running {
            // A job may open a film itself, and then its talk goes on there.
            if !self.shown.opens_a_film() {
                self.controls.stop();
                self.shown.stopping = true;
                self.left = true;
            }
            return cx.notify();
        }
        self.forget(cx);
    }

    /// Lets go of the talk that is shown and takes the one of the film that is open.
    fn forget(&mut self, cx: &mut Context<Self>) {
        (self.talk, self.with, self.next, self.left, self.again) = (None, None, None, false, false);
        (self.director, self.film) = (None, false);
        self.fresh += 1;
        self.pictures.clear();
        self.shown = Shown::default();
        self.follow(cx);
        self.look_at_film(cx);
    }

    pub fn limits(&self) -> Option<Limits> {
        self.entry.as_ref().map(Limits::of)
    }

    /// What the job may use: the person can have given it more than the connection gives to every job.
    pub fn allowed(&self) -> Option<Limits> {
        self.shown.waits.or(self.with).or(self.limits())
    }

    /// Whether a request can begin now, or why not. Asked before a part of the film is handed over for it.
    pub fn may_begin(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.entry.is_none() {
            return Err("Connect a model first, in Settings, Connections.".into());
        }
        if self.shown.running {
            return Err("It still works on the last request.".into());
        }
        if self.can_begin(cx) { Ok(()) } else { Err(self.shown.refused.clone().unwrap_or_default()) }
    }

    /// Sends a request. The part of the film was handed over before.
    pub fn say(&mut self, request: &str, focus: Focus, cx: &mut Context<Self>) -> bool {
        let Some(limits) = self.limits() else { return false };
        if request.trim().is_empty() || self.shown.running || !self.can_begin(cx) {
            return false;
        }
        self.with = Some(limits);
        self.film = false;
        self.shown.begin(Some(request));
        self.run(What::Say(request.to_owned(), Box::new(focus), limits), cx);
        true
    }

    /// The person let it go on after a pause, or handed a part back. The job that waits goes on, or the AI hears that it
    /// may.
    pub fn after_pause(&mut self, cx: &mut Context<Self>) {
        if self.shown.running {
            self.again = self.shown.pausing;
            self.shown.stopping &= !self.again;
        } else if self.film {
            cx.defer(crate::control::film::on);
        } else if self.shown.waits.is_some() {
            self.go_on(self.next, cx);
        } else {
            let focus = app(cx).read(cx).focus();
            self.say("Go on.", focus, cx);
        }
    }

    /// Goes on with the job that waits. New limits replace those it had.
    pub fn go_on(&mut self, limits: Option<Limits>, cx: &mut Context<Self>) {
        if self.film {
            return cx.defer(crate::control::film::past_limit);
        }
        if self.shown.running || !self.can_begin(cx) {
            return;
        }
        self.with = limits.or(self.shown.waits);
        self.shown.begin(None);
        self.run(What::GoOn(limits), cx);
    }

    /// Whether the connection may be used now. If not, the reason shows where the answer would.
    fn can_begin(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(e) = &self.entry else { return false };
        self.shown.refused = e.ready().err();
        cx.notify();
        self.shown.refused.is_none()
    }

    fn run(&mut self, what: What, cx: &mut Context<Self>) {
        let Some(mut talk) = self.talk.take() else { return };
        self.turn += 1;
        self.fresh += 1;
        self.controls = Arc::default();
        if matches!(what, What::Leave) {
            self.controls.stop();
            self.shown.stopping = true;
        }
        let controls = self.controls.clone();
        let (tx, rx) = futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            let on = |e| _ = tx.unbounded_send(News::Event(e));
            let ending = match what {
                What::Say(text, focus, limits) => talk.say(&text, &focus, limits, &controls, &on),
                What::GoOn(limits) => talk.resume(limits, &controls, &on),
                What::Leave => talk.resume(None, &controls, &on),
            };
            tx.unbounded_send(News::End(ending, Box::new(talk))).ok();
        });
        self.listen(rx, cx);
    }

    /// Follows the job that was just begun until it ends.
    fn listen(&mut self, mut rx: futures::channel::mpsc::UnboundedReceiver<News>, cx: &mut Context<Self>) {
        let turn = self.turn;
        // The time that it waits for the service is counted in sight.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let goes_on = this.update(cx, |r, cx| {
                    if r.shown.thinks_for().is_some() {
                        cx.notify();
                    }
                    r.turn == turn && r.shown.running
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                let Some(first) = rx.next().await else {
                    // The thread went away without an answer.
                    this.update(cx, |r, cx| r.lost(turn, cx)).ok();
                    return;
                };
                let mut batch = vec![first];
                while let Ok(n) = rx.try_recv() {
                    batch.push(n);
                }
                let ended = batch.iter().any(|n| matches!(n, News::End(..) | News::FilmEnd(..)));
                if this.update(cx, |r, cx| r.take(batch, cx)).is_err() || ended {
                    return;
                }
                cx.background_executor().timer(GATHER).await;
            }
        })
        .detach();
        cx.notify();
    }

    fn take(&mut self, batch: Vec<News>, cx: &mut Context<Self>) {
        let mut look = false;
        for news in batch {
            match news {
                News::Event(e) => {
                    look |= matches!(e, Event::Ended { pictures, .. } if pictures > 0);
                    self.shown.hear(e);
                }
                News::Film(e) => self.hear_film(e, cx),
                News::FilmEnd(end, director) => self.film_ended(end, *director, cx),
                News::End(ending, talk) => {
                    self.ended(ending, *talk, cx);
                    look = true;
                }
            }
        }
        if look {
            self.read_soon(cx);
        }
        cx.notify();
    }

    /// The engine keeps the talk right after it told of a step, so the pictures are there a moment later.
    fn read_soon(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            this.update(cx, |r, cx| r.read(cx)).ok();
        })
        .detach();
    }

    fn ended(&mut self, ending: Ending, mut talk: Talk, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.left) {
            return self.forget(cx);
        }
        own::job_ended(cx);
        // Another connection may have been chosen while this one worked.
        if let Some(e) = &self.entry {
            talk.set_entry(e.clone());
        }
        self.shown.settle(&talk);
        self.next = match &ending {
            Ending::Asks(q) => self.shown.waits.map(|now| raised(q, now, Limits::of(talk.entry()))),
            _ => None,
        };
        self.shown.end(ending.clone());
        self.talk = Some(talk);
        if std::mem::take(&mut self.again) && matches!(ending, Ending::Paused) {
            return self.go_on(None, cx);
        }
        let waits = self.shown.waits.is_some();
        // The hand-over reads this room, which is still busy with this change.
        cx.defer(move |cx| crate::control::talk_ended(&ending, waits, cx));
    }

    fn lost(&mut self, turn: u64, cx: &mut Context<Self>) {
        if turn != self.turn || !self.shown.running {
            return;
        }
        self.shown = Shown::default();
        self.follow(cx);
        if self.film {
            self.look_at_film(cx);
            cx.defer(|cx| crate::control::film::ended(&director::End::Paused, cx));
        } else {
            cx.defer(|cx| crate::control::talk_ended(&Ending::Stopped, false, cx));
        }
        self.shown.refused = Some("The job ended by a fault of this program. What it had done is still in the film. Look at it, then ask again.".into());
        cx.notify();
    }

    /// Pauses when the running step has ended.
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if self.shown.running && !self.shown.pausing {
            self.again = false;
            self.controls.pause();
            self.shown.pausing = true;
            cx.notify();
        }
    }

    /// The part went back to the person. An answer on its way is not waited for, and a running step is. The job can still
    /// go on when the part is handed back.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.shown.running && !self.shown.stopping {
            self.again = false;
            self.controls.leave();
            (self.shown.pausing, self.shown.stopping) = (true, true);
            cx.notify();
        }
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.shown.running {
            self.controls.stop();
            self.shown.stopping = true;
            cx.notify();
        }
    }

    /// The job that waits is given up. What it did stays in the film.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if self.shown.running {
            return;
        }
        (self.shown.asks, self.shown.waits, self.shown.refused) = (None, None, None);
        if !self.film && self.entry.as_ref().is_some_and(|e| e.ready().is_ok()) {
            // The engine drops a waiting job that is stopped before it goes on. Nothing is sent for that.
            self.shown.begin(None);
            self.run(What::Leave, cx);
        }
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.shown.running {
            return;
        }
        if let Some(talk) = &mut self.talk {
            talk.clear();
            self.shown = Shown::default();
            self.shown.settle(talk);
        }
        self.pictures.clear();
        cx.notify();
    }

    /// What a usage cost, in words. Unknown stays "unknown".
    pub fn cost(&self, u: &Usage) -> String {
        match (&self.talk, &self.entry) {
            (Some(talk), _) => talk.cost(u),
            (None, Some(e)) if e.connection.local() && !e.connection.prices.known() => "nothing: the address is on this computer".into(),
            (None, Some(e)) => u.cost_text(&e.connection.prices),
            _ => "unknown".into(),
        }
    }

    /// The pictures the AI looked at in this step.
    pub fn pictures_of(&self, call: u64) -> Vec<Arc<Image>> {
        self.pictures.get(&call).cloned().unwrap_or_default()
    }

    /// Reads the pictures of the steps from where the engine keeps the talk.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (file, lines) = (self.at.join("talk.json"), self.shown.lines.clone());
        let known: HashSet<u64> = self.pictures.keys().copied().collect();
        let at = self.at.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let record: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok())?;
                    let turns: Vec<Turn> = serde_json::from_value(record["turns"].clone()).ok()?;
                    let all = pair(&lines, &turns).into_iter().filter(|(call, _)| !known.contains(call));
                    Some(all.map(|(call, data)| (call, data.iter().filter_map(picture).collect::<Vec<_>>())).collect::<Vec<_>>())
                })
                .await;
            this.update(cx, |r, cx| {
                if r.at == at {
                    r.pictures.extend(found.unwrap_or_default());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vv_connect::ai::{Budget, Role};

    fn began(call: u64, tool: &str) -> Event {
        Event::Began { call, tool: tool.into(), title: tool.into(), arguments: json!({}) }
    }

    #[test]
    fn what_is_heard_becomes_lines() {
        let mut s = Shown::default();
        s.begin(Some(" Make it shorter \n"));
        assert!(s.running && matches!(&s.lines[0], Line::Person { text } if text == "Make it shorter"));
        for e in [Event::Text("\n".into()), Event::Text("I will ".into()), Event::Text("look.".into())] {
            s.hear(e);
        }
        assert_eq!((s.coming.as_str(), s.lines.len()), ("I will look.", 1), "words that come are not a line yet");
        s.hear(began(1, "timeline_get"));
        s.hear(Event::Working { call: 1, part: 0.5, note: "Half".into() });
        assert_eq!(s.working.as_ref().map(|w| w.part), Some(0.5));
        assert!(matches!(&s.lines[2], Line::Step { failed: None, .. }) && s.coming.is_empty());
        s.hear(Event::Ended { call: 1, failed: true, summary: "There is no clip 9.".into(), pictures: 0 });
        assert!(matches!(&s.lines[2], Line::Step { failed: Some(true), summary, .. } if summary.contains("no clip")) && s.working.is_none());
        let usage = Usage { input: 10, output: 2, requests: 1, ..Default::default() };
        s.hear(Event::Spent { request: usage, job: usage, cost: "unknown".into() });
        assert_eq!((s.last, s.job, s.talk.tokens()), (Some(usage), usage, 12));
        s.hear(Event::Note("The talk got long.".into()));
        assert!(matches!(s.lines.last(), Some(Line::Note { .. })));
    }

    #[test]
    fn a_job_that_never_began_says_why_once() {
        let mut s = Shown::default();
        s.end(Ending::Failed("No budget yet.".into()));
        assert_eq!(s.refused.as_deref(), Some("No budget yet."));
        let mut s = Shown { lines: vec![Line::Note { text: "It broke off.".into() }], ..Default::default() };
        s.end(Ending::Failed("It broke off.".into()));
        assert_eq!(s.refused, None, "the line above says it already");
        s.end(Ending::Asks(Question::Steps { done: 3, limit: 3 }));
        assert!(s.asks.is_some());
        s.begin(None);
        assert!(s.asks.is_none() && s.running);
        assert!(!s.opens_a_film());
        s.hear(began(1, "project_open"));
        s.hear(Event::Ended { call: 1, failed: false, summary: String::new(), pictures: 0 });
        assert!(s.opens_a_film(), "the job went to another film by itself, so it is not stopped");
    }

    #[test]
    fn a_question_offers_limits_that_let_the_job_go_on() {
        let usual = Limits { budget: Budget { tokens: Some(1000), money: None }, steps: 60, minutes: 30 };
        let used = Usage { input: 900, ..Default::default() };
        let ask = Question::Budget { used, cost: "unknown".into(), next: 5000, limits: usual };
        assert_eq!(raised(&ask, usual, usual).budget.tokens, Some(7000), "more than it has used and needs next, in a round number");
        let money = Limits { budget: Budget { tokens: None, money: Some(0.5) }, ..usual };
        assert_eq!(raised(&ask, money, money).budget.money, Some(1.0));
        assert_eq!(raised(&Question::Steps { done: 60, limit: 60 }, usual, usual).steps, 120);
        assert_eq!(raised(&Question::Time { minutes: 30 }, usual, usual).minutes, 60);
        assert_eq!(raised(&Question::Repeats { tool: "x".into(), times: 5 }, usual, usual), usual);
        let none = Limits { budget: Budget { tokens: None, money: Some(1.) }, ..usual };
        assert!(raised(&Question::NoPrices { connection: "x".into() }, none, none).budget.tokens.is_some());
    }

    #[test]
    fn every_step_finds_its_own_answer() {
        let step = |call, tool: &str, failed| Line::Step { call, tool: tool.into(), title: String::new(), arguments: json!({}), failed, summary: String::new(), pictures: 0 };
        let result = |tool: &str, text: &str, picture: bool| {
            let mut content = vec![Part::text(text)];
            if picture {
                content.push(serde_json::from_value(json!({"type": "picture", "mime": "image/png", "data": "QUJD", "width": 1, "height": 1})).unwrap());
            }
            Part::Result { id: "x".into(), tool: tool.into(), failed: false, content }
        };
        let turns = [Turn { role: Role::User, parts: vec![result("b", "<material from=\"b\">\nsecond <\\/material>\n</material>", false), result("c", "look", true)] }, Turn { role: Role::User, parts: vec![result("d", "never run", false)] }];
        // The first step is older than the last summary, and the last one still runs.
        let lines = [step(1, "a", Some(false)), Line::Note { text: "x".into() }, step(2, "b", Some(true)), step(3, "c", Some(false)), step(4, "e", None)];
        let found = pair(&lines, &turns);
        assert_eq!(found, HashMap::from([(3, vec![("image/png".into(), "QUJD".into())])]), "only the step that looked has a picture");
        assert_eq!((decoded("QUJD"), decoded("QUI="), decoded("not base 64!")), (Some(b"ABC".to_vec()), Some(b"AB".to_vec()), None));
    }

    #[test]
    fn the_place_of_a_talk_follows_the_file() {
        let data = Path::new("/data");
        assert_eq!(place(data, None), Path::new("/data/talks/unsaved"));
        let a = place(data, Some("/nowhere/My film 1.vvproj".into()));
        assert!(a.file_name().unwrap().to_string_lossy().starts_with("Myfilm1-") && a != place(data, Some("/elsewhere/My film 1.vvproj".into())));
    }
}
