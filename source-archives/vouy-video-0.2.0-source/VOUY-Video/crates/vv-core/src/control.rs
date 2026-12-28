//! Who holds the film. The person may always edit everything. The assistant and agents change only the part that the person
//! handed to them, and only while they are not paused and not waiting for a yes. Nothing here reads a clock in a rule or
//! asks a model: the editor calls `judge` before every change that is not the person's and `landed` after every change.

use crate::editor::{EditError, EditResult, PERSON};
use crate::model::*;
use crate::papers::{FindingState, SceneState, Source, Weight};
use crate::query::merge_ranges;
use crate::touch::{PaperTouch, Rect, Touch};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;

mod back;
mod film;
mod grown;
pub use film::{Agreed, FILM_STAGES};
use grown::Grown;

/// The name under which the built-in assistant edits.
pub const ASSISTANT: &str = "assistant";

const ALL: (i64, i64) = (i64::MIN, i64::MAX);
/// Ended hand-overs that stay in memory for the page Since.
const JOBS_KEPT: usize = 24;
/// Changes of one hand-over that stay listed. The film as it was is kept anyway, so older ones can still go back with it.
pub const CHANGES_KEPT: usize = 5000;
/// Sentences that wait for an agent's next answer.
const INBOX: usize = 40;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Someone who is not the person: the built-in assistant or a program that connected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Agent {
    pub id: u64,
    /// Unique. Steps, locks and notes carry it.
    pub name: String,
    /// 1 to 8, in the order agents were first seen.
    pub colour: u8,
    /// True when a key proved who it is. A name alone proves nothing: anyone can claim one.
    pub proven: bool,
    pub connected: bool,
    #[serde(skip)]
    key: Option<String>,
    #[serde(skip)]
    inbox: Vec<String>,
    /// The person said "not now", so its next try does not ask again.
    #[serde(skip)]
    declined: bool,
    #[serde(skip)]
    working: Option<Id>,
    /// The person named it before it came, and it has no key yet.
    #[serde(skip)]
    expected: bool,
}

/// The agent that a person means by a name. An unknown name gives the ones that are known, so that a slip of the pen makes
/// no new agent.
pub fn find<'a>(known: &'a [Agent], name: &str) -> EditResult<&'a Agent> {
    let name = name.trim();
    if let Some(a) = known.iter().find(|a| a.name == name).or_else(|| known.iter().find(|a| a.name.eq_ignore_ascii_case(name))) {
        return Ok(a);
    }
    let names: Vec<String> = known.iter().map(|a| if a.connected { a.name.clone() } else { format!("{} (not connected)", a.name) }).collect();
    Err(EditError::Invalid(format!("No agent is called '{name}'. Known: {}.", names.join(", "))))
}

/// A part of the film that can be handed over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum Part {
    Film,
    /// Follows the scene when it moves or changes its length.
    Scene { scene: Id },
    /// These tracks for all of their time.
    Tracks { tracks: Vec<Id> },
    /// Every track between two frames.
    Range { start: i64, end: i64 },
    TracksInRange { tracks: Vec<Id>, start: i64, end: i64 },
}

/// How often an agent stops for the person's yes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asks {
    EveryStage,
    #[default]
    StartAndEnd,
    Never,
}

impl Asks {
    pub fn words(self) -> &'static str {
        match self {
            Asks::EveryStage => "at every stage",
            Asks::StartAndEnd => "at the start and the end",
            Asks::Never => "never",
        }
    }
}

/// The kind of part the person usually hands over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gets {
    #[default]
    Film,
    Scene,
    Tracks,
    Range,
}

/// The person's settings for a hand-over that they did not spell out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Defaults {
    pub gets: Gets,
    pub asks: Asks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageState {
    Done,
    Now,
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    pub name: String,
    pub state: StageState,
    /// Only papers are written in it, before the person's yes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paper: bool,
}

/// Who can answer a question.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// A server that runs alone. Nothing is held and nothing asks.
    #[default]
    Nobody,
    /// A command line: the rules hold as in a window, and the person answers with the next command.
    Command,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    Editing,
    Paused,
    /// It waits for the person: for a yes to go on, or for an answer to its own question.
    Asking,
    Done,
    TakenBack,
}

/// Where an agent works at this moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Now {
    pub sequence: Id,
    pub frame: i64,
    pub track: Id,
    pub clip: Option<Id>,
    /// A few words.
    pub label: String,
}

/// A clip that an agent means to make. It is not part of the film.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planned {
    pub sequence: Id,
    pub track: Id,
    pub start: i64,
    pub duration: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    pub id: u64,
    pub text: String,
    pub answers: Vec<String>,
    /// True for the yes that the agent's next change waits for. The other kind is a question of its own.
    pub gate: bool,
    /// The yes is to this `rev` of the treatment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub treatment: Option<u32>,
}

/// What the person said about one change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    #[default]
    Open,
    Kept,
    Undone,
    Asked,
}

/// One change by an agent in one scene, or outside all scenes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub id: u64,
    /// The undo step it came with.
    pub step: u64,
    pub time: u64,
    /// The kind of change: the name of the step, such as "Trim".
    pub what: String,
    /// 0 when the change has no place in a sequence, such as an import.
    pub sequence: Id,
    pub scene: Option<Id>,
    pub tracks: Vec<Id>,
    /// The frames that changed, as they lie now.
    pub ranges: Vec<(i64, i64)>,
    #[serde(default)]
    pub unsure: bool,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub verdict: Verdict,
    /// A ripple edit moved this time since the hand-over, so the frames no longer match the version.
    #[serde(default)]
    pub moved: bool,
    /// How many frames everything after this change moved with it. 0 when nothing did.
    #[serde(default, skip_serializing_if = "still")]
    pub moved_by: i64,
}

fn still(n: &i64) -> bool {
    *n == 0
}

/// Something inside a held part that the person edited. It is theirs again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "hole", rename_all = "snake_case")]
pub enum Hole {
    Scene { scene: Id },
    Rect { sequence: Id, track: Id, start: i64, end: i64 },
}

/// An agent asks for a part. The person answers with a hand-over or with "not now".
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Request {
    pub agent: u64,
    pub who: String,
    pub proven: bool,
    pub part: Part,
    pub sequence: Id,
    pub asks: Asks,
    /// What the agent said it wants to do, if it said so.
    pub words: String,
    pub time: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Gate {
    #[default]
    Open,
    /// The first change waits for a yes to the plan.
    Start,
    /// A stage was marked done and the next change waits for a yes.
    Stage,
    /// Papers and new media pass. The cut waits for a yes to the treatment.
    Papers,
}

/// One hand-over, from the moment the person gives a part until it ends.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: u64,
    pub who: String,
    /// The sequence that tracks and ranges of the part belong to.
    pub sequence: Id,
    pub part: Part,
    pub asks: Asks,
    /// What the person wrote when they handed it over.
    pub request: String,
    pub began: u64,
    #[serde(default)]
    pub ended: Option<u64>,
    /// The agent finished by itself.
    #[serde(default)]
    pub done: bool,
    /// The person took the part back.
    #[serde(default)]
    pub taken: bool,
    #[serde(default)]
    pub stages: Vec<Stage>,
    #[serde(default)]
    pub changes: Vec<Change>,
    /// Where the person edited since the hand-over.
    #[serde(default)]
    pub person: Vec<Rect>,
    #[serde(default)]
    pub holes: Vec<Hole>,
    /// The kept version that holds the film as it was at the hand-over.
    #[serde(default)]
    pub version: Option<u64>,
    /// How many changes the person has looked at.
    #[serde(default)]
    pub looked: usize,
    /// How many of the oldest changes are no longer listed, because the list is kept to a length.
    #[serde(default)]
    pub dropped: usize,
    /// The plan is a film, with its six stages.
    #[serde(default)]
    pub film: bool,
    /// The treatment that the person said yes to. It is kept here and never read from the film, where anyone could write it.
    #[serde(default)]
    pub agreed: Option<Agreed>,
    /// The film as it was at the hand-over.
    #[serde(skip)]
    pub base: Option<Arc<Project>>,
    #[serde(skip)]
    pub paused: bool,
    #[serde(skip)]
    gate: Gate,
    #[serde(skip)]
    question: Option<Question>,
    /// The treatment as the question that stands now shows it.
    #[serde(skip)]
    offered: Option<Agreed>,
    /// The app narrows a large part to the piece that is worked on now.
    #[serde(skip)]
    within: Option<(Part, Id)>,
    /// Nobody was there to hand it over. It ends when a person comes.
    #[serde(skip)]
    alone: bool,
    #[serde(skip)]
    now: Option<Now>,
    #[serde(skip)]
    planned: Vec<Planned>,
    /// Clips the person changed inside the part.
    #[serde(skip)]
    hands: BTreeSet<Id>,
    /// Clips the agent made or changed.
    #[serde(skip)]
    made: BTreeSet<Id>,
    #[serde(skip)]
    made_tracks: BTreeSet<Id>,
    #[serde(skip)]
    made_sequences: BTreeSet<Id>,
    /// Sequences whose last clip the agent removed. It may show them again, as when it takes that step back.
    #[serde(skip)]
    freed: BTreeSet<Id>,
}

impl Job {
    pub fn state(&self) -> WorkState {
        if self.taken {
            WorkState::TakenBack
        } else if self.done || self.ended.is_some() {
            WorkState::Done
        } else if self.paused {
            WorkState::Paused
        } else if matches!(self.gate, Gate::Start | Gate::Stage) || self.question.is_some() {
            WorkState::Asking
        } else {
            WorkState::Editing
        }
    }

    pub fn live(&self) -> bool {
        self.ended.is_none()
    }

    /// 1-based number of the stage it is at, and how many there are.
    pub fn stage(&self) -> (usize, usize) {
        let at = self.stages.iter().position(|s| s.state != StageState::Done).map_or(self.stages.len(), |i| i + 1);
        (at, self.stages.len())
    }
}

/// A stretch that an agent holds now, for drawing. No tracks means every track. `end` is `i64::MAX` when it runs to the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Piece {
    pub sequence: Id,
    pub tracks: Vec<Id>,
    pub start: i64,
    pub end: i64,
}

/// An agent with a hand-over, as a window shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AtWork {
    pub agent: u64,
    pub job: u64,
    pub name: String,
    pub colour: u8,
    pub proven: bool,
    pub state: WorkState,
    /// What the person handed over.
    pub gets: Part,
    pub sequence: Id,
    /// The same in words: "scene 12, 'Walkers' (00:00:50:00 to 00:01:10:00)".
    pub holds: String,
    /// What it holds now, without the scenes the person took back.
    pub pieces: Vec<Piece>,
    /// Stretches of single tracks inside the pieces that the person took back.
    pub taken: Vec<Rect>,
    pub asks: Asks,
    pub request: String,
    pub film: bool,
    pub steps: Vec<Stage>,
    pub question: Option<Question>,
    pub now: Option<Now>,
    /// Notes at frames that it holds.
    pub notes: Vec<Note>,
    pub planned: Vec<Planned>,
    /// Clips it made or changed that are still in the film.
    pub made: Vec<Id>,
    pub began: u64,
    pub changes: usize,
}

/// Everything a window needs to draw who holds what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct View {
    /// False when no person is there, as in a server that runs alone. Then nothing is held and nothing asks.
    pub present: bool,
    pub agents: Vec<AtWork>,
    pub requests: Vec<Request>,
    pub known: Vec<Agent>,
    /// The latest hand-over with changes the person has not looked at.
    pub since: Option<u64>,
    pub revision: u64,
}

impl View {
    /// The entry of one agent: its live hand-over, or else its latest one that is done and not looked at yet.
    pub fn of(&self, who: &str) -> Option<&AtWork> {
        self.agents.iter().filter(|a| a.name == who).max_by_key(|a| (a.state != WorkState::Done, a.job))
    }
}

/// What an agent changed since a hand-over began.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Since {
    pub job: u64,
    pub who: String,
    /// Seconds since 1970: the hand-over, and its end or its latest change.
    pub from: u64,
    pub until: u64,
    pub working: bool,
    pub changes: Vec<Change>,
    /// How many changes of each kind the agent was sure about, most first.
    pub measured: Vec<(String, u32)>,
    /// Scenes the person edited in that time.
    pub untouched: Vec<Id>,
    pub version: Option<u64>,
    pub looked: usize,
    /// How many older changes are no longer listed.
    pub dropped: usize,
}

impl Since {
    /// The stretches to play for "play what changed", each with `margin` frames before and after.
    pub fn play_ranges(&self, sequence: Id, margin: i64) -> Vec<(i64, i64)> {
        let r = self.changes.iter().filter(|c| c.sequence == sequence && c.verdict != Verdict::Undone).flat_map(|c| c.ranges.iter());
        merge_ranges(r.map(|(a, b)| ((a - margin).max(0), b.saturating_add(margin))).collect(), 0)
    }

    /// Scenes with a change that was not taken back.
    pub fn scenes(&self) -> Vec<Id> {
        let mut v: Vec<Id> = self.changes.iter().filter(|c| c.verdict != Verdict::Undone).filter_map(|c| c.scene).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

fn subtract(a: Vec<(i64, i64)>, b: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = a;
    for &(s, e) in b {
        out = out.into_iter().flat_map(|(x, y)| [(x, y.min(s)), (x.max(e), y)]).filter(|(x, y)| x < y).collect();
    }
    out
}

fn covers(spans: &[(i64, i64)], start: i64, end: i64) -> bool {
    merge_ranges(spans.to_vec(), 0).iter().any(|(a, b)| *a <= start && end <= *b)
}

fn meets(spans: &[(i64, i64)], start: i64, end: i64) -> bool {
    spans.iter().any(|(a, b)| *a < end && start < *b)
}

fn timecode(p: &Project, sequence: Id, frame: i64) -> String {
    p.sequence(sequence).map_or_else(|| frame.to_string(), |s| s.settings.rate.timecode(frame.max(0)))
}

fn track_name(p: &Project, sequence: Id, track: Id) -> String {
    p.sequence(sequence).and_then(|s| s.track(track)).map_or_else(|| "a new track".into(), |t| format!("track '{}'", t.name))
}

fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A part in words, as it is in this film now.
pub fn words(part: &Part, sequence: Id, p: &Project) -> String {
    let names = |tracks: &[Id]| {
        let n: Vec<String> = tracks.iter().filter_map(|t| p.sequence(sequence).and_then(|s| s.track(*t)).map(|t| t.name.clone())).collect();
        format!("{} track{}: {}", tracks.len(), if tracks.len() == 1 { "" } else { "s" }, n.join(", "))
    };
    match part {
        Part::Film => "the whole film".into(),
        Part::Scene { scene } => match p.sequences.iter().find_map(|s| s.scene(*scene).map(|x| (s, x))) {
            Some((s, x)) => format!("scene {}, '{}' ({} to {})", s.scene_number(x.id).unwrap_or(0), x.name, s.settings.rate.timecode(x.start), s.settings.rate.timecode(x.end())),
            None => "a scene that is not in the film any more".into(),
        },
        Part::Tracks { tracks } => names(tracks),
        Part::Range { start, end } => format!("{} to {}", timecode(p, sequence, *start), timecode(p, sequence, *end)),
        Part::TracksInRange { tracks, start, end } => format!("{} from {} to {}", names(tracks), timecode(p, sequence, *start), timecode(p, sequence, *end)),
    }
}

/// The frames of one track that a part covers. Without a track: the frames at which it covers anything.
fn part_spans(part: &Part, home: Id, p: &Project, sequence: Id, track: Option<Id>) -> Vec<(i64, i64)> {
    let on = |tracks: &[Id]| sequence == home && track.is_none_or(|t| tracks.contains(&t));
    match part {
        Part::Film => vec![ALL],
        Part::Scene { scene } => p.sequence(sequence).and_then(|s| s.scene(*scene)).map(|x| vec![(x.start, x.end())]).unwrap_or_default(),
        Part::Tracks { tracks } if on(tracks) => vec![ALL],
        Part::Range { start, end } if sequence == home => vec![(*start, *end)],
        Part::TracksInRange { tracks, start, end } if on(tracks) => vec![(*start, *end)],
        _ => vec![],
    }
}

/// True when two parts share a frame of a track.
fn overlap(a: (&Part, Id), b: (&Part, Id), p: &Project) -> bool {
    if matches!(a.0, Part::Film) || matches!(b.0, Part::Film) {
        return true;
    }
    p.sequences.iter().any(|s| {
        s.tracks.iter().any(|t| {
            let x = part_spans(a.0, a.1, p, s.id, Some(t.id));
            part_spans(b.0, b.1, p, s.id, Some(t.id)).iter().any(|(c, d)| meets(&x, *c, *d))
        })
    })
}

pub struct Control {
    reach: Reach,
    defaults: Defaults,
    agents: Vec<Agent>,
    jobs: Vec<Job>,
    requests: Vec<Request>,
    next: u64,
    revision: u64,
    /// The change that `judge` let through last, when it made its part longer or shorter.
    grown: Option<Grown>,
    /// Steps of the person that took changes back, and whether one is being made.
    gone: Vec<back::Gone>,
    taking: bool,
}

impl Default for Control {
    fn default() -> Self {
        let assistant = Agent { id: 1, name: ASSISTANT.into(), colour: 1, proven: true, connected: true, key: None, inbox: vec![], declined: false, working: None, expected: false };
        Control { reach: Reach::Nobody, defaults: Defaults::default(), agents: vec![assistant], jobs: vec![], requests: vec![], next: 2, revision: 0, grown: None, gone: vec![], taking: false }
    }
}

impl Control {
    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next - 1
    }

    /// Changes whenever anything a window shows from here may have changed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Says whether a person is there. Without one nothing is held and nothing asks: whoever started the program holds the film.
    pub fn set_present(&mut self, present: bool) {
        self.set_reach(if present { Reach::Window } else { Reach::Nobody });
    }

    /// Says how a person can be asked.
    pub fn set_reach(&mut self, reach: Reach) {
        self.revision += u64::from(self.reach != reach);
        if self.reach == Reach::Nobody && reach != Reach::Nobody {
            let alone: Vec<String> = self.jobs.iter().filter(|j| j.live() && j.alone).map(|j| j.who.clone()).collect();
            for who in alone {
                self.end(&who, true);
            }
        }
        self.reach = reach;
    }

    pub fn reach(&self) -> Reach {
        self.reach
    }

    pub fn present(&self) -> bool {
        self.reach != Reach::Nobody
    }

    pub fn set_defaults(&mut self, defaults: Defaults) {
        self.defaults = defaults;
        self.revision += 1;
    }

    pub fn defaults(&self) -> Defaults {
        self.defaults
    }

    // Who

    /// The one way in for an agent. `key` names a key that the caller has checked; it is never the secret itself. With a key the
    /// agent is the one that key belongs to, whatever name it claims. A key that is new here takes up the agent that the person
    /// expected under that name, so `name` is the one the person gave to the key. Without a key it is only a name: it shares
    /// what others under that bare name do.
    pub fn admit(&mut self, name: &str, key: Option<&str>) -> Agent {
        self.enter(name, key, key.is_some())
    }

    /// The way in for an agent that showed no key of its own. `session` tells one connection from another, so two that give
    /// the same name are two agents. It proves nothing about who they are.
    pub fn admit_session(&mut self, name: &str, session: &str) -> Agent {
        self.enter(name, Some(session), false)
    }

    fn enter(&mut self, name: &str, key: Option<&str>, proven: bool) -> Agent {
        let found = match key {
            Some(k) => self.agents.iter().position(|a| a.key.as_deref() == Some(k)).or_else(|| {
                let i = self.agents.iter().position(|a| proven && a.expected && a.name == name.trim())?;
                (self.agents[i].key, self.agents[i].proven) = (Some(k.into()), true);
                Some(i)
            }),
            None => self.agents.iter().position(|a| a.key.is_none() && a.id != 1 && a.name == name.trim()),
        };
        let i = found.unwrap_or_else(|| {
            let (id, name) = (self.id(), self.free_name(name));
            let colour = (self.agents.len() % 8) as u8 + 1;
            self.agents.push(Agent { id, name, colour, proven, connected: false, key: key.map(String::from), inbox: vec![], declined: false, working: None, expected: false });
            self.agents.len() - 1
        });
        (self.agents[i].connected, self.agents[i].expected) = (true, false);
        self.revision += 1;
        self.agents[i].clone()
    }

    /// Makes an agent known before it connects, so that the person can hand it a part.
    pub fn expect(&mut self, name: &str, key: Option<&str>) -> Agent {
        let a = self.admit(name, key);
        if let Some(x) = self.agents.iter_mut().find(|x| x.id == a.id) {
            (x.connected, x.expected) = (false, key.is_none());
        }
        Agent { connected: false, ..a }
    }

    /// Gives an agent the colour that the person chose for it.
    pub fn paint(&mut self, who: &str, colour: u8) {
        if let Some(a) = self.agents.iter_mut().find(|a| a.name == who && a.id != 1 && a.colour != colour) {
            a.colour = colour.clamp(1, 8);
            self.revision += 1;
        }
    }

    /// A name that no other agent has and that cannot be mistaken for the person or the assistant.
    fn free_name(&self, name: &str) -> String {
        let plain = name.trim().to_lowercase();
        let base = if plain.is_empty() || [PERSON, ASSISTANT, "the person", "person", "you"].contains(&plain.as_str()) { "Agent".to_string() } else { name.trim().to_string() };
        let taken = |n: &str| self.agents.iter().any(|a| a.name.eq_ignore_ascii_case(n));
        if !taken(&base) {
            return base;
        }
        (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or(base)
    }

    pub fn gone(&mut self, who: &str) {
        if let Some(a) = self.agents.iter_mut().find(|a| a.name == who && a.id != 1) {
            a.connected = false;
            self.revision += 1;
        }
    }

    pub fn agent(&self, who: &str) -> Option<&Agent> {
        self.agents.iter().find(|a| a.name == who)
    }

    pub fn agents(&self) -> &[Agent] {
        &self.agents
    }

    /// A name that edits without having been admitted counts as a bare name.
    fn know(&mut self, who: &str) -> usize {
        match self.agents.iter().position(|a| a.name == who) {
            Some(i) => i,
            None => {
                let (id, colour) = (self.id(), (self.agents.len() % 8) as u8 + 1);
                self.agents.push(Agent { id, name: who.into(), colour, proven: false, connected: true, key: None, inbox: vec![], declined: false, working: None, expected: false });
                self.agents.len() - 1
            }
        }
    }

    fn tell(&mut self, who: &str, text: String) {
        let i = self.know(who);
        let inbox = &mut self.agents[i].inbox;
        inbox.push(text);
        if inbox.len() > INBOX {
            inbox.remove(0);
        }
    }

    /// What happened since the agent's last answer, in plain words. Each sentence is given once.
    pub fn take_messages(&mut self, who: &str) -> Vec<String> {
        self.agents.iter_mut().find(|a| a.name == who).map(|a| std::mem::take(&mut a.inbox)).unwrap_or_default()
    }

    /// The sequence an agent works in when it names none. An agent never changes which sequence the person looks at.
    pub fn working_sequence(&self, who: &str, p: &Project) -> Id {
        self.agent(who).and_then(|a| a.working).filter(|s| p.sequence(*s).is_some()).unwrap_or(p.active_sequence)
    }

    pub(crate) fn set_working(&mut self, who: &str, sequence: Id) {
        let i = self.know(who);
        self.agents[i].working = Some(sequence);
    }

    // Hand-overs

    fn live(&self, who: &str) -> Option<usize> {
        self.jobs.iter().position(|j| j.who == who && j.live())
    }

    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }

    pub fn job(&self, id: u64) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }

    /// The live hand-over of an agent.
    pub fn job_of(&self, who: &str) -> Option<&Job> {
        self.live(who).map(|i| &self.jobs[i])
    }

    /// Checks a part against the film and finds the sequence it belongs to.
    fn settle(&self, p: &Project, part: Part, sequence: Option<Id>) -> EditResult<(Part, Id)> {
        let home = sequence.unwrap_or(p.active_sequence);
        if p.sequence(home).is_none() {
            return Err(EditError::NotFound { what: "sequence", id: home });
        }
        let tracks_of = |tracks: &[Id]| -> EditResult<(Vec<Id>, Id)> {
            let mut t = tracks.to_vec();
            t.sort_unstable();
            t.dedup();
            let first = *t.first().ok_or_else(|| EditError::Invalid("Name at least one track to hand over.".into()))?;
            let s = if sequence.is_some() { p.sequence(home) } else { p.sequences.iter().find(|s| s.track(first).is_some()) }.ok_or(EditError::NotFound { what: "track", id: first })?;
            match t.iter().find(|x| s.track(**x).is_none()) {
                Some(x) => Err(EditError::NotFound { what: "track", id: *x }),
                None => Ok((t, s.id)),
            }
        };
        let ordered = |start: i64, end: i64| if start < end && start >= 0 { Ok(()) } else { Err(EditError::Invalid("A range needs a start at or after 0 and an end after its start.".into())) };
        Ok(match part {
            Part::Film => (Part::Film, home),
            Part::Scene { scene } => match p.sequences.iter().find(|s| s.scene(scene).is_some()) {
                Some(s) => (Part::Scene { scene }, s.id),
                None => return Err(EditError::NotFound { what: "scene", id: scene }),
            },
            Part::Tracks { tracks } => {
                let (tracks, s) = tracks_of(&tracks)?;
                (Part::Tracks { tracks }, s)
            }
            Part::Range { start, end } => {
                ordered(start, end)?;
                (Part::Range { start, end }, home)
            }
            Part::TracksInRange { tracks, start, end } => {
                ordered(start, end)?;
                let (tracks, s) = tracks_of(&tracks)?;
                (Part::TracksInRange { tracks, start, end }, s)
            }
        })
    }

    /// The person hands a part of the film to an agent, also to one that has not connected yet. The film as it is now is
    /// kept in the hand-over. A hand-over the agent had before ends. Returns the id of the hand-over.
    pub fn hand_over(&mut self, p: &Arc<Project>, who: &str, part: Part, sequence: Option<Id>, asks: Asks, request: &str) -> EditResult<u64> {
        if who == PERSON {
            return Err(EditError::Invalid("The person holds everything that is not handed over. Name the assistant or an agent.".into()));
        }
        let (part, home) = self.settle(p, part, sequence)?;
        if let Some(j) = self.jobs.iter().find(|j| j.live() && j.who != who && overlap((&part, home), (&j.part, j.sequence), p)) {
            return Err(EditError::Invalid(format!("{} holds {}. Two agents never hold the same part: take that back first, or hand over a part that does not meet it.", j.who, words(&j.part, j.sequence, p))));
        }
        self.end(who, false);
        let i = self.know(who);
        self.agents[i].declined = false;
        self.requests.retain(|r| r.who != who);
        let id = self.id();
        let gate = if asks == Asks::Never { Gate::Open } else { Gate::Start };
        self.jobs.push(Job {
            id,
            who: who.into(),
            sequence: home,
            part,
            asks,
            request: request.trim().into(),
            began: now(),
            ended: None,
            done: false,
            taken: false,
            stages: vec![],
            changes: vec![],
            person: vec![],
            holes: vec![],
            version: None,
            looked: 0,
            dropped: 0,
            film: false,
            agreed: None,
            base: Some(p.clone()),
            paused: false,
            gate,
            question: None,
            offered: None,
            within: None,
            alone: false,
            now: None,
            planned: vec![],
            hands: BTreeSet::new(),
            made: BTreeSet::new(),
            made_tracks: BTreeSet::new(),
            made_sequences: BTreeSet::new(),
            freed: BTreeSet::new(),
        });
        let job = self.jobs.last().unwrap();
        let mut text = format!("The person handed you {}. They want to be asked {}.", words(&job.part, home, p), asks.words());
        if gate == Gate::Start {
            text.push_str(" Tell your plan as a short list of stages; your first change waits for their yes.");
        }
        if !job.request.is_empty() {
            text.push_str(&format!(" They wrote: \"{}\"", job.request));
        }
        self.tell(who, text);
        self.forget_old();
        self.revision += 1;
        Ok(id)
    }

    fn forget_old(&mut self) {
        while self.jobs.iter().filter(|j| !j.live()).count() > JOBS_KEPT {
            let i = self.jobs.iter().position(|j| !j.live()).unwrap();
            self.jobs.remove(i);
        }
    }

    fn end(&mut self, who: &str, taken: bool) -> Option<usize> {
        let i = self.live(who)?;
        let j = &mut self.jobs[i];
        (j.ended, j.done, j.taken, j.paused, j.gate) = (Some(now()), !taken, taken, false, Gate::Open);
        (j.question, j.now, j.within) = (None, None, None);
        // Drafts are not part of the film. They go with the hand-over; what was made stays.
        j.planned.clear();
        self.revision += 1;
        Some(i)
    }

    /// An agent asks for a part, or for another one than it holds. The person answers with `hand_over` or `refuse`.
    pub fn ask_for(&mut self, p: &Project, who: &str, part: Part, sequence: Option<Id>, words: &str) -> EditResult<()> {
        let (part, home) = self.settle(p, part, sequence)?;
        let i = self.know(who);
        let a = &self.agents[i];
        let r = Request { agent: a.id, who: who.into(), proven: a.proven, part, sequence: home, asks: self.defaults.asks, words: words.trim().into(), time: now() };
        self.requests.retain(|r| r.who != who);
        self.requests.push(r);
        self.revision += 1;
        Ok(())
    }

    pub fn requests(&self) -> &[Request] {
        &self.requests
    }

    /// The person's "not now" to an agent that asked for a part. It is not asked again until the agent asks by itself.
    pub fn refuse(&mut self, who: &str) {
        self.requests.retain(|r| r.who != who);
        let i = self.know(who);
        self.agents[i].declined = true;
        self.tell(who, "The person did not hand you a part of the film now. Wait until they do.".into());
        self.revision += 1;
    }

    /// The agent's changes are refused until `resume`. Nothing is lost.
    pub fn pause(&mut self, who: &str) -> bool {
        let Some(i) = self.live(who) else { return false };
        if !self.jobs[i].paused {
            self.jobs[i].paused = true;
            self.tell(who, "The person paused you. Your changes are refused until they resume. Nothing is lost.".into());
            self.revision += 1;
        }
        true
    }

    pub fn resume(&mut self, who: &str) -> bool {
        let Some(i) = self.live(who) else { return false };
        if self.jobs[i].paused {
            self.jobs[i].paused = false;
            self.tell(who, "The person resumed you. Go on.".into());
            self.revision += 1;
        }
        true
    }

    /// The part is the person's again. What the agent finished stays in the film; its drafts go. Returns a sentence for the person.
    pub fn take_back(&mut self, who: &str, p: &Project) -> Option<String> {
        let i = self.end(who, true)?;
        let j = &self.jobs[i];
        let held = words(&j.part, j.sequence, p);
        let (at, of) = j.stage();
        let stopped = if of > 0 && at <= of { format!(" {who} stopped at stage {at} of {of}.") } else { String::new() };
        self.tell(who, format!("The person took {held} back. What you finished stays in the film. You hold nothing now."));
        let mut held = held;
        if let Some(first) = held.get(..1).map(|c| c.to_uppercase()) {
            held.replace_range(..1, &first);
        }
        Some(format!("{held} is yours again.{stopped}"))
    }

    /// One act that takes everything back from everyone.
    pub fn take_back_all(&mut self, p: &Project) -> Vec<String> {
        let who: Vec<String> = self.jobs.iter().filter(|j| j.live()).map(|j| j.who.clone()).collect();
        self.requests.clear();
        self.revision += 1;
        who.iter().filter_map(|w| self.take_back(w, p)).collect()
    }

    /// Gives a part that was taken back to the same agent again, with what the person edited in it. While the agent
    /// still works on the rest, it gets what the person took out of its part.
    pub fn hand_back(&mut self, who: &str, p: &Project) -> EditResult<u64> {
        if let Some(i) = self.live(who) {
            let j = &mut self.jobs[i];
            if j.holes.is_empty() {
                return Err(EditError::Invalid(format!("{who} holds a part already.")));
            }
            j.holes.clear();
            j.hands.clear();
            let held = words(&self.jobs[i].part, self.jobs[i].sequence, p);
            self.tell(who, format!("The person handed back what they took of {held}. All of it is yours again."));
            self.revision += 1;
            return Ok(self.jobs[i].id);
        }
        let Some(i) = self.jobs.iter().rposition(|j| j.who == who && j.taken) else { return Err(EditError::Invalid(format!("Nothing was taken back from {who}."))) };
        let (part, home) = (self.jobs[i].part.clone(), self.jobs[i].sequence);
        if let Some(o) = self.jobs.iter().find(|o| o.live() && overlap((&part, home), (&o.part, o.sequence), p)) {
            return Err(EditError::Invalid(format!("{} holds {} now, and two agents never hold the same part.", o.who, words(&o.part, o.sequence, p))));
        }
        let id = self.id();
        let j = &mut self.jobs[i];
        (j.ended, j.taken, j.done) = (None, false, false);
        j.holes.clear();
        j.hands.clear();
        if j.film && j.asks != Asks::Never && !j.agreed.as_ref().is_some_and(|a| a.same(&Agreed::of(p))) {
            // The cut still waits for a yes to the treatment.
            j.gate = Gate::Papers;
            if j.stages.get(1).is_some_and(|s| s.state == StageState::Done) {
                j.offer(who, p, id);
            }
        }
        let held = words(&part, home, p);
        self.tell(who, format!("The person handed {held} back to you. Go on."));
        self.revision += 1;
        Ok(self.jobs[i].id)
    }

    /// The person's yes that an agent's next change waits for.
    pub fn approve(&mut self, who: &str) -> bool {
        self.approve_question(who, None)
    }

    /// The person's yes to one question. False when another one stands now, so that nobody says yes to what they did not see.
    pub fn approve_question(&mut self, who: &str, question: Option<u64>) -> bool {
        let Some(i) = self.live(who) else { return false };
        let j = &mut self.jobs[i];
        let asked = j.question.as_ref().filter(|q| q.gate);
        if j.gate == Gate::Open || j.gate == Gate::Papers && asked.is_none() || question.is_some_and(|id| asked.is_none_or(|q| q.id != id)) {
            return false;
        }
        if j.gate == Gate::Papers {
            j.agreed = j.offered.take();
        }
        // The stage after "Understand" writes papers only.
        j.gate = if j.gate == Gate::Stage && j.film && j.agreed.is_none() { Gate::Papers } else { Gate::Open };
        if j.question.as_ref().is_some_and(|q| q.gate) {
            j.question = None;
        }
        j.begin_next();
        self.tell(who, "The person said yes. Go on.".into());
        self.revision += 1;
        true
    }

    pub fn set_asks(&mut self, who: &str, asks: Asks) -> bool {
        let Some(i) = self.live(who) else { return false };
        let j = &mut self.jobs[i];
        j.asks = asks;
        if asks == Asks::Never && j.gate != Gate::Open {
            if j.gate == Gate::Papers {
                (j.gate, j.offered) = (Gate::Open, None);
                j.question.take_if(|q| q.gate);
                j.begin_next();
                self.tell(who, "The person does not want to be asked. Go on.".into());
                self.revision += 1;
                return true;
            }
            return self.approve(who);
        }
        self.tell(who, format!("The person now wants to be asked {}.", asks.words()));
        self.revision += 1;
        true
    }

    // What an agent tells

    fn mine(&mut self, who: &str) -> EditResult<&mut Job> {
        match self.live(who) {
            Some(i) => Ok(&mut self.jobs[i]),
            None => Err(EditError::Outside("You hold no part of the film, so there is nothing to report on. Ask for a part with work_ask, or tell your plan first when no person is there.".into())),
        }
    }

    /// The agent's plan as a short list of stages. Telling it again replaces the stages that are not done.
    pub fn tell_stages(&mut self, who: &str, names: &[String]) -> EditResult<()> {
        let id = self.id();
        let j = self.mine(who)?;
        let names: Vec<String> = names.iter().map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
        if names.is_empty() || names.len() > 24 {
            return Err(EditError::Invalid("A plan has 1 to 24 stages, each with a few words.".into()));
        }
        let open: Vec<&String> = j.stages.iter().filter(|s| s.state != StageState::Done).map(|s| &s.name).collect();
        // The person's yes was to the plan they saw. Another plan is asked about again.
        let other = j.gate == Gate::Open && j.asks != Asks::Never && !open.is_empty() && !open.iter().copied().eq(names.iter());
        j.stages.retain(|s| s.state == StageState::Done);
        j.stages.extend(names.iter().map(|n| Stage { name: n.clone(), state: StageState::Next, paper: false }));
        j.film = false;
        if j.gate == Gate::Papers {
            j.gate = Gate::Start;
        }
        let list = format!("{} stage{}: {}", names.len(), if names.len() == 1 { "" } else { "s" }, names.join(", "));
        if other {
            j.gate = Gate::Start;
            j.question = Some(Question { id, text: format!("{who} changed its plan to {list}. Go on?"), answers: vec!["Go on".into(), "Not yet".into()], gate: true, treatment: None });
        } else if j.gate == Gate::Open {
            if let Some(s) = j.stages.iter_mut().find(|s| s.state == StageState::Next) {
                s.state = StageState::Now;
            }
        } else {
            j.question = Some(Question { id, text: format!("{who} plans {list}. Start?"), answers: vec!["Start".into(), "Not yet".into()], gate: true, treatment: None });
        }
        self.revision += 1;
        Ok(())
    }

    /// Marks the stage the agent is at as done. After the last one the hand-over ends and the part is the person's again.
    /// Returns true when the next change now waits for the person's yes.
    pub fn stage_done(&mut self, who: &str) -> EditResult<bool> {
        self.stage_ends(who, None)
    }

    fn stage_ends(&mut self, who: &str, film: Option<&Project>) -> EditResult<bool> {
        let id = self.id();
        let j = self.mine(who)?;
        if j.gate == Gate::Papers && j.question.as_ref().is_some_and(|q| q.gate) {
            return Err(EditError::Waits("The treatment waits for the person's yes, so the next stage has not begun.".into()));
        }
        if j.gate == Gate::Start {
            return Err(EditError::Waits("Your plan waits for the person's yes, so no stage has begun.".into()));
        }
        if j.gate == Gate::Stage {
            return Err(EditError::Waits("The next stage waits for the person's yes, so it has not begun and cannot be done.".into()));
        }
        let Some(i) = j.stages.iter().position(|s| s.state != StageState::Done) else { return Err(EditError::Invalid("Tell your stages first. There is none to mark as done.".into())) };
        if j.film {
            let Some(p) = film else { return Err(EditError::Invalid("A stage of a film ends with its papers. Use stage_done of the open film.".into())) };
            film::complete(j, i, p)?;
        }
        j.stages[i].state = StageState::Done;
        if let Some(p) = film.filter(|p| j.film && i == 1 && j.asks != Asks::Never && !j.agreed.as_ref().is_some_and(|a| a.same(&Agreed::of(p)))) {
            j.offer(who, p, id);
            self.revision += 1;
            return Ok(true);
        }
        if j.film && i == 1 {
            j.gate = Gate::Open;
        }
        let (name, n) = (j.stages[i].name.clone(), j.stages.len());
        if i + 1 == n {
            self.end(who, false);
            return Ok(true);
        }
        let waits = j.asks == Asks::EveryStage;
        if waits {
            j.gate = Gate::Stage;
            let text = format!("Stage {} of {n} is done: {name}. Go on with '{}'?", i + 1, j.stages.iter().find(|s| s.state != StageState::Done).map_or("", |s| &s.name));
            j.question = Some(Question { id, text, answers: vec!["Go on".into(), "Stop here".into()], gate: true, treatment: None });
        } else {
            j.begin_next();
        }
        self.revision += 1;
        Ok(waits)
    }

    /// The agent says that it has finished. The part is the person's again.
    pub fn finish(&mut self, who: &str) -> EditResult<()> {
        self.mine(who)?;
        self.end(who, false);
        Ok(())
    }

    /// Where the agent works now. Each change also sets this.
    pub fn set_now(&mut self, who: &str, now: Option<Now>) -> EditResult<()> {
        self.mine(who)?.now = now;
        self.revision += 1;
        Ok(())
    }

    /// The clips the agent means to make, as drafts. They replace the drafts it told before and may lie anywhere.
    pub fn plan_clips(&mut self, who: &str, planned: Vec<Planned>) -> EditResult<()> {
        if planned.len() > 2000 || planned.iter().any(|d| d.duration < 1 || d.start < 0) {
            return Err(EditError::Invalid("Up to 2000 planned clips, each with a start at or after 0 and a length of at least one frame.".into()));
        }
        self.mine(who)?.planned = planned;
        self.revision += 1;
        Ok(())
    }

    /// A question of the agent for the person, with offered answers. Its changes do not wait for the answer.
    pub fn ask(&mut self, who: &str, text: &str, answers: &[String]) -> EditResult<u64> {
        let id = self.id();
        let j = self.mine(who)?;
        if text.trim().is_empty() {
            return Err(EditError::Invalid("A question needs words.".into()));
        }
        if j.question.as_ref().is_some_and(|q| q.gate) {
            return Err(EditError::Waits("The person has not answered your last question yet: the one about going on.".into()));
        }
        j.question = Some(Question { id, text: text.trim().into(), answers: answers.to_vec(), gate: false, treatment: None });
        self.revision += 1;
        Ok(id)
    }

    /// The person's answer to an agent's own question.
    pub fn answer(&mut self, who: &str, text: &str) -> bool {
        let Some(i) = self.live(who) else { return false };
        let Some(q) = self.jobs[i].question.take_if(|q| !q.gate) else { return false };
        self.tell(who, format!("You asked: \"{}\" The person answered: \"{}\"", q.text, text.trim()));
        self.revision += 1;
        true
    }

    /// Says why a change was made, and whether the agent is not sure about it. Without `change` it is the agent's latest step.
    pub fn remark(&mut self, who: &str, change: Option<u64>, unsure: bool, why: &str) -> EditResult<()> {
        let Some(j) = self.jobs.iter_mut().rev().find(|j| j.who == who && !j.changes.is_empty()) else { return Err(EditError::Invalid("You have made no change yet to say something about.".into())) };
        let step = j.changes.last().map(|c| c.step);
        let mut found = false;
        for c in j.changes.iter_mut().filter(|c| change.map_or(Some(c.step) == step, |id| c.id == id)) {
            (c.unsure, c.why, found) = (unsure, why.trim().into(), true);
        }
        self.revision += 1;
        if found { Ok(()) } else { Err(EditError::NotFound { what: "change", id: change.unwrap_or(0) }) }
    }

    // The rules

    /// What a hand-over holds on one track, after what the person took back and what an older hand-over holds.
    fn held(&self, i: usize, p: &Project, sequence: Id, track: Option<Id>) -> Vec<(i64, i64)> {
        let j = &self.jobs[i];
        let mut out = part_spans(&j.part, j.sequence, p, sequence, track);
        if out.is_empty() {
            return out;
        }
        let mut cut: Vec<(i64, i64)> = vec![];
        for h in &j.holes {
            match h {
                Hole::Scene { scene } => cut.extend(p.sequence(sequence).and_then(|s| s.scene(*scene)).map(|x| (x.start, x.end()))),
                Hole::Rect { sequence: s, track: t, start, end } if *s == sequence && track == Some(*t) => cut.push((*start, *end)),
                _ => {}
            }
        }
        for o in self.jobs.iter().filter(|o| o.live() && o.id < j.id) {
            cut.extend(part_spans(&o.part, o.sequence, p, sequence, track));
        }
        out = subtract(out, &cut);
        out
    }

    /// True while `who` cannot change the film and only the person can change that: by handing over the part it asked for,
    /// by a yes to go on, or by ending a pause. False while the agent itself has to tell its plan first.
    pub fn waits(&self, who: &str) -> bool {
        match self.live(who) {
            Some(i) => {
                let j = &self.jobs[i];
                j.paused || j.gate == Gate::Stage || j.gate == Gate::Start && !j.stages.is_empty() || j.gate == Gate::Papers && j.question.as_ref().is_some_and(|q| q.gate)
            }
            None => self.requests.iter().any(|r| r.who == who),
        }
    }

    /// What the person asked an agent for with the hand-over it has now.
    pub(crate) fn request_of(&self, who: &str) -> Option<String> {
        self.live(who).map(|i| self.jobs[i].request.clone()).filter(|r| !r.trim().is_empty())
    }

    /// The frames that an agent changed in all its hand-overs, without what went back.
    pub(crate) fn changed_by(&self, who: &str, sequence: Id) -> Vec<(i64, i64)> {
        self.jobs.iter().filter(|j| j.who == who).flat_map(|j| &j.changes).filter(|c| c.sequence == sequence && c.verdict != Verdict::Undone).flat_map(|c| c.ranges.iter().copied()).collect()
    }

    /// What an agent holds, in one phrase.
    pub fn holds(&self, who: &str, p: &Project) -> String {
        match self.live(who) {
            Some(i) => self.describe(i, p),
            None => "no part of the film".into(),
        }
    }

    fn describe(&self, i: usize, p: &Project) -> String {
        let j = &self.jobs[i];
        let mut text = words(&j.part, j.sequence, p);
        if !j.holes.is_empty() {
            text.push_str(&format!(", without {} that the person edited since", if j.holes.len() == 1 { "one place".to_string() } else { format!("{} places", j.holes.len()) }));
        }
        text
    }

    /// Says whether a change by someone who is not the person may land. `dry` is for a trial that changes nothing: it is only
    /// checked against the part, and it raises no question.
    pub fn judge(&mut self, who: &str, touch: &Touch, before: &Project, dry: bool) -> EditResult<()> {
        self.grown = None;
        let narrowed = self.live(who).is_some_and(|i| self.jobs[i].within.is_some());
        if who == PERSON || !(self.present() || narrowed) || touch.is_empty() {
            return Ok(());
        }
        let a = self.know(who);
        let Some(i) = self.live(who) else { return Err(self.nothing(a, touch, before, dry)) };
        let j = &self.jobs[i];
        if !dry {
            if j.paused {
                return Err(EditError::Paused("The person paused you, so nothing was changed. Nothing is lost. Go on when they resume.".into()));
            }
            match j.gate {
                Gate::Start if j.stages.is_empty() => {
                    return Err(EditError::Waits(format!("The person wants to be asked {}. Tell your plan first, as a short list of stages. Your first change then waits for their yes. Nothing was changed.", j.asks.words())));
                }
                Gate::Start => return Err(EditError::Waits("Your plan waits for the person's yes, so nothing was changed. Try again after they answer.".into())),
                Gate::Stage => {
                    let (at, of) = j.stage();
                    return Err(EditError::Waits(format!("You finished stage {} of {of} and the person wants to be asked at every stage. The next change waits for their yes, so nothing was changed.", at.saturating_sub(1))));
                }
                Gate::Papers if !film::papers_only(touch) => {
                    return Err(EditError::Waits("The person has not agreed to the treatment yet, so the cut stays as it is. Papers may be written, and files may be brought in.".into()));
                }
                Gate::Papers | Gate::Open => {}
            }
        }
        let Some((part, home)) = self.jobs[i].within.clone() else { return self.measure(i, touch, before, dry) };
        // For this one question the hand-over is only as large as the piece that is worked on now.
        let j = &mut self.jobs[i];
        let own = (std::mem::replace(&mut j.part, part.clone()), std::mem::replace(&mut j.sequence, home));
        let out = self.measure(i, touch, before, dry);
        (self.jobs[i].part, self.jobs[i].sequence) = own;
        out.map_err(|e| match e {
            EditError::Outside(why) => EditError::Outside(format!("You work on {} now, and nothing else may change with it. {why}", words(&part, home, before))),
            e => e,
        })
    }

    /// Holds a change against the part of one hand-over.
    fn measure(&mut self, i: usize, touch: &Touch, before: &Project, dry: bool) -> EditResult<()> {
        let refused = match self.inside(i, touch, before, None) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        let grown = self.grows(i, touch, before).unwrap_or(Err(refused))?;
        self.grown = Some(grown).filter(|_| !dry);
        Ok(())
    }

    /// The refusal for an agent that holds nothing. Its first try raises one question for the person.
    fn nothing(&mut self, a: usize, touch: &Touch, p: &Project, dry: bool) -> EditError {
        let who = self.agents[a].name.clone();
        let last = self.jobs.iter().rev().find(|j| j.who == who);
        if let Some(j) = last.filter(|j| j.taken) {
            return EditError::Outside(format!("The person took {} back, so you hold no part of the film and nothing was changed. Ask for a part if there is more to do.", words(&j.part, j.sequence, p)));
        }
        if self.agents[a].declined {
            return EditError::Outside("The person did not hand you a part of the film, so nothing was changed. Wait until they do.".into());
        }
        let wanted = last.map(|j| (j.part.clone(), j.sequence, j.asks)).filter(|(part, home, _)| self.settle(p, part.clone(), Some(*home)).is_ok());
        let finished = wanted.is_some();
        let (part, home, asks) = wanted.unwrap_or_else(|| {
            let (part, home) = self.propose(&who, touch, p);
            (part, home, self.defaults.asks)
        });
        let held = words(&part, home, p);
        if !dry && !self.requests.iter().any(|r| r.who == who) {
            let agent = &self.agents[a];
            self.requests.push(Request { agent: agent.id, who: who.clone(), proven: agent.proven, part, sequence: home, asks, words: String::new(), time: now() });
            self.revision += 1;
        }
        if dry {
            EditError::Waits(format!("You hold no part of the film{}. The real change would ask the person to hand you {held} first. Nothing was changed.", if finished { " any more" } else { " yet" }))
        } else if finished {
            EditError::Waits(format!("Your work is finished and its part is the person's again. They were asked to hand you {held} once more. Nothing was changed. Try again after they answer."))
        } else {
            EditError::Waits(format!("You hold no part of the film yet. The person was asked to hand you {held}. Nothing was changed. Try again after they answer."))
        }
    }

    /// The part to ask for when an agent just began to edit: what the person usually hands over, around what it tried to change.
    fn propose(&self, who: &str, touch: &Touch, p: &Project) -> (Part, Id) {
        if self.defaults.gets == Gets::Scene
            && let Some((scene, home)) = grown::scene_that_grows(who, touch, p)
        {
            return (Part::Scene { scene }, home);
        }
        let home = touch.rects.first().map(|r| r.sequence).or(touch.frames.first().map(|f| f.0)).or(touch.said.first().map(|n| n.0)).unwrap_or(p.active_sequence);
        let plain = touch.whole.is_empty() && touch.tracks.is_empty() && touch.sequences() == [home];
        let ranges = touch.ranges(home);
        let span = ranges.first().zip(ranges.last()).map(|(a, b)| (a.0.max(0), b.1));
        let scene = span.and_then(|(a, b)| p.sequence(home)?.scene_at(a).filter(|x| b <= x.end())).map(|x| x.id);
        let mut tracks: Vec<Id> = touch.rects.iter().map(|r| r.track).collect();
        tracks.sort_unstable();
        tracks.dedup();
        let part = match (self.defaults.gets, span, scene) {
            (Gets::Film, ..) | (_, None, _) => Part::Film,
            _ if !plain => Part::Film,
            (Gets::Scene, _, Some(scene)) => Part::Scene { scene },
            (Gets::Tracks, ..) if !tracks.is_empty() && touch.new_tracks.is_empty() && touch.frames.is_empty() && touch.said.is_empty() => Part::Tracks { tracks },
            (_, Some((start, end)), _) => Part::Range { start, end },
        };
        (part, home)
    }

    /// `grown` is a sequence in which the held stretch up to a frame now runs to another one.
    fn inside(&self, i: usize, touch: &Touch, p: &Project, grown: Option<(Id, i64, i64)>) -> EditResult<()> {
        let j = &self.jobs[i];
        let held = |sequence: Id, track: Option<Id>| {
            let mut v = self.held(i, p, sequence, track);
            if let Some((_, was, now)) = grown.filter(|g| g.0 == sequence) {
                v.iter_mut().filter(|r| r.1 == was).for_each(|r| r.1 = now.max(was));
            }
            v
        };
        let film = matches!(j.part, Part::Film);
        let no = |what: String| Err(EditError::Outside(format!("You hold {}. This would change {what}, which is outside it, so nothing was changed.", self.describe(i, p))));
        if let Some(w) = touch.whole.first().filter(|_| !film) {
            return no(w.clone());
        }
        if let Some(n) = touch.nests.iter().find(|n| !film && !j.made_sequences.contains(n) && !j.freed.contains(n)) {
            let name = p.sequence(*n).map_or_else(String::new, |s| format!(" '{}'", s.name));
            return Err(EditError::Outside(format!("You hold {}. No clip shows the sequence{name} yet and you did not make it, so you cannot put it into a clip: what is inside it would count as yours from then on. Nothing was changed. The person can do it.", self.describe(i, p))));
        }
        for (s, t) in &touch.tracks {
            let whole_track = matches!(&j.part, Part::Tracks { tracks } if *s == j.sequence && tracks.contains(t));
            if !(film || whole_track || j.made_tracks.contains(t) || j.made_sequences.contains(s)) {
                return no(format!("the settings of {}", track_name(p, *s, *t)));
            }
        }
        // What lies on no track, such as a marker, belongs to a part that holds every track at that time.
        let every_track = |s: Id| match &j.part {
            Part::Film => true,
            Part::Scene { scene } => p.sequence(s).is_some_and(|q| q.scene(*scene).is_some()),
            Part::Range { .. } => s == j.sequence,
            _ => false,
        };
        for (s, _) in &touch.new_tracks {
            if !(every_track(*s) || j.made_sequences.contains(s)) {
                return no("the list of tracks, by adding a track".into());
            }
        }
        if let Some(c) = touch.clips.iter().find(|c| j.hands.contains(c)) {
            let name = p.find_clip(*c).map_or_else(String::new, |(_, _, c)| format!(" '{}'", c.name));
            return Err(EditError::Outside(format!("The person changed the clip{name} after you, so it is theirs again and nothing was changed. You hold {}.", self.describe(i, p))));
        }
        for r in touch.rects.iter().copied().chain(touch.moved.iter().map(|m| m.rect())) {
            if !j.made_sequences.contains(&r.sequence) && !covers(&held(r.sequence, Some(r.track)), r.start, r.end) {
                return no(format!("{} from {} to {}", track_name(p, r.sequence, r.track), timecode(p, r.sequence, r.start), timecode(p, r.sequence, r.end)));
            }
        }
        for (s, start, end) in &touch.frames {
            if !(j.made_sequences.contains(s) || every_track(*s) && covers(&held(*s, None), *start, *end)) {
                return no(format!("a marker or the name of a scene at {}", timecode(p, *s, *start)));
            }
        }
        // A note can be written and answered by whoever holds anything at its frame.
        for (s, frame) in &touch.said {
            if !(j.made_sequences.contains(s) || meets(&held(*s, None), *frame, *frame + 1)) {
                return no(format!("a note at {}", timecode(p, *s, *frame)));
            }
        }
        for x in touch.papers.iter().filter(|_| !film) {
            match x {
                PaperTouch::Card { at: (s, start, end), .. } if every_track(*s) && covers(&held(*s, None), *start, *end) => {}
                PaperTouch::Card { name, .. } | PaperTouch::Whole(name) => return no(name.clone()),
            }
        }
        Ok(())
    }

    /// Called after every change that landed. `step` is the number of its undo step.
    pub(crate) fn landed(&mut self, who: &str, step: u64, label: &str, touch: &Touch, after: &Project) {
        self.reads_treatment(who, touch, after);
        if !self.present() || touch.is_empty() {
            return;
        }
        let grown = self.grown.take().filter(|_| who != PERSON);
        self.shifted(who, touch, grown.as_ref(), after);
        if who == PERSON {
            self.by_hand(touch, after);
        } else if let Some(i) = self.live(who) {
            self.record(i, step, label, grown.as_ref().map_or(touch, |g| &g.touch), after);
            for c in self.jobs[i].changes.iter_mut().rev().take_while(|c| c.step == step) {
                c.moved_by = grown.as_ref().map(|g| g.by).or(touch.shift(c.sequence).map(|m| m.1)).unwrap_or(0);
            }
        }
        self.revision += 1;
    }

    /// Keeps stored frames in step with a ripple edit. A part given as a range follows its footage, and whoever holds a part
    /// that moved is told.
    fn shifted(&mut self, who: &str, touch: &Touch, grown: Option<&Grown>, after: &Project) {
        let mut told: Vec<(String, String)> = vec![];
        if let Some(g) = grown {
            self.regrow(who, g);
        }
        for s in touch.moved.iter().map(|m| m.sequence).chain(grown.filter(|g| g.by != 0).map(|g| g.sequence)).collect::<BTreeSet<Id>>() {
            let own = grown.filter(|g| g.sequence == s && g.by != 0);
            let (from, delta) = match (touch.shift(s), own) {
                (m, Some(g)) => (m.map_or(g.end, |m| m.0).clamp(g.start, g.end), g.by),
                (Some(m), None) => m,
                _ => continue,
            };
            let to = from.saturating_add(delta);
            // What lay in a stretch that was cut out now lies at the cut.
            let map = |x: i64| if x >= from { x.saturating_add(delta) } else if x > to { to } else { x };
            let by_person = who == PERSON;
            for j in &mut self.jobs {
                for c in j.changes.iter_mut().filter(|c| c.sequence == s && c.ranges.iter().any(|r| r.1 > from.min(to))) {
                    c.moved = true;
                    c.ranges = c.ranges.iter().map(|(a, b)| (map(*a), map(*b))).filter(|(a, b)| a < b).collect();
                }
                for r in j.person.iter_mut().filter(|r| r.sequence == s) {
                    (r.start, r.end) = (map(r.start), map(r.end));
                }
                if !j.live() {
                    continue;
                }
                // Everything after a part that grew moves, and a part begins there even where no clip does.
                let edge = |x: i64| match own {
                    Some(g) if x >= g.end => x.saturating_add(delta),
                    Some(g) if x <= g.start => x,
                    _ => map(x),
                };
                for h in &mut j.holes {
                    if let Hole::Rect { sequence, start, end, .. } = h
                        && *sequence == s
                    {
                        (*start, *end) = (edge(*start), edge(*end));
                    }
                }
                j.planned.iter_mut().filter(|d| d.sequence == s).for_each(|d| d.start = map(d.start));
                if let Some(n) = j.now.as_mut().filter(|n| n.sequence == s) {
                    n.frame = map(n.frame);
                }
                if j.sequence != s || !(by_person || own.is_some() && j.who != who) {
                    continue;
                }
                if let Part::Range { start, end } | Part::TracksInRange { start, end, .. } = &mut j.part {
                    (*start, *end) = (edge(*start), edge(*end).max(edge(*start)));
                }
                let time = |x: i64| timecode(after, s, x);
                if by_person {
                    told.push((j.who.clone(), format!("The person moved everything after {} by {delta} frames. Read the timeline again before you go on.", time(from.min(to)))));
                } else if let Some(g) = own.filter(|g| part_spans(&j.part, j.sequence, after, s, None).iter().any(|r| r.1 > g.end + g.by)) {
                    let how = if delta > 0 { "longer" } else { "shorter" };
                    told.push((j.who.clone(), format!("{who} made its part {} frames {how}, so your part and everything after {} moved by {delta} frames. Read the timeline again before you go on.", delta.abs(), time(g.end + g.by))));
                }
            }
        }
        for (who, text) in told {
            self.tell(&who, text);
        }
    }

    /// The person edited. What their hand touched inside a held part is theirs again: the scene around it where the film has
    /// scenes, otherwise the clips and the time they cover. Notes go to whoever holds their frame.
    fn by_hand(&mut self, touch: &Touch, after: &Project) {
        let mut told: Vec<(String, String)> = vec![];
        let mut ended: Vec<String> = vec![];
        for i in 0..self.jobs.len() {
            // Also for a hand-over that has ended: its changes must not go back over what the person did later.
            let j = &mut self.jobs[i];
            if !self.taking {
                j.person.extend(touch.rects.iter().copied());
            }
            if j.person.len() > 4000 {
                j.person.drain(..2000);
            }
            if !j.live() {
                continue;
            }
            for (s, n) in &touch.notes {
                if let Some(note) = after.sequence(*s).and_then(|q| q.note(*n)).filter(|x| meets(&self.held(i, after, *s, None), x.frame, x.frame + 1)) {
                    told.push((self.jobs[i].who.clone(), format!("The person left a note at {}: \"{}\" (note {}). Answer it under the note.", timecode(after, *s, note.frame), note.text, note.id)));
                }
            }
            let mut holes: Vec<Hole> = vec![];
            let mut named: Vec<String> = vec![];
            for r in &touch.rects {
                let held = self.held(i, after, r.sequence, Some(r.track));
                if !meets(&held, r.start, r.end) {
                    continue;
                }
                let mut rest = vec![(r.start, r.end)];
                for x in after.sequence(r.sequence).map(|q| q.scenes_in(r.start, r.end)).unwrap_or_default() {
                    rest = subtract(rest, &[(x.start, x.end())]);
                    let h = Hole::Scene { scene: x.id };
                    if meets(&held, x.start, x.end()) && !holes.contains(&h) {
                        named.push(words(&Part::Scene { scene: x.id }, r.sequence, after));
                        holes.push(h);
                    }
                }
                for (start, end) in rest.into_iter().filter(|(a, b)| meets(&held, *a, *b)) {
                    let h = Hole::Rect { sequence: r.sequence, track: r.track, start, end };
                    if holes.contains(&h) {
                        continue;
                    }
                    named.push(format!("{} from {} to {}", track_name(after, r.sequence, r.track), timecode(after, r.sequence, start), timecode(after, r.sequence, end)));
                    holes.push(h);
                }
            }
            let j = &mut self.jobs[i];
            if holes.is_empty() {
                continue;
            }
            j.hands.extend(touch.clips.iter().copied());
            j.planned.retain(|d| !touch.rects.iter().any(|r| r.sequence == d.sequence && r.track == d.track && r.start < d.start + d.duration && d.start < r.end));
            let all = matches!(&j.part, Part::Scene { scene } if holes.contains(&Hole::Scene { scene: *scene }));
            j.holes.extend(holes);
            let who = j.who.clone();
            if all {
                ended.push(who.clone());
                told.push((who, format!("The person edited {}. It is theirs again. What you finished stays in the film. You hold nothing now.", list(&named))));
            } else {
                named.truncate(6);
                told.push((who, format!("The person edited {}. That is theirs again. You still hold {}.", list(&named), self.describe(i, after))));
            }
        }
        for who in ended {
            self.end(&who, true);
        }
        for (who, text) in told {
            self.tell(&who, text);
        }
    }

    /// Writes an agent's change into its hand-over: one entry for each scene it touched, and one for what lies outside all scenes.
    fn record(&mut self, i: usize, step: u64, label: &str, touch: &Touch, after: &Project) {
        let time = now();
        let mut changes: Vec<Change> = vec![];
        let mut add = |sequence: Id, scene: Option<Id>, ranges: Vec<(i64, i64)>| {
            let mut tracks: Vec<Id> = touch.rects.iter().filter(|r| r.sequence == sequence && meets(&ranges, r.start, r.end)).map(|r| r.track).collect();
            if ranges.is_empty() {
                // A change with a place goes back track by track, so there a track that only got other settings is not named.
                tracks.extend(touch.tracks.iter().chain(&touch.new_tracks).filter(|t| t.0 == sequence).map(|t| t.1));
            }
            tracks.sort_unstable();
            tracks.dedup();
            changes.push(Change { id: 0, step, time, what: label.into(), sequence, scene, tracks, ranges, unsure: false, why: String::new(), verdict: Verdict::Open, moved: false, moved_by: 0 });
        };
        let sequences = touch.sequences();
        for s in &sequences {
            let mut rest = touch.ranges(*s);
            let all = rest.clone();
            for x in after.sequence(*s).map(|q| q.scenes.iter().filter(|x| meets(&all, x.start, x.end())).collect::<Vec<_>>()).unwrap_or_default() {
                let inside: Vec<(i64, i64)> = all.iter().map(|(a, b)| ((*a).max(x.start), (*b).min(x.end()))).filter(|(a, b)| a < b).collect();
                rest = subtract(rest, &[(x.start, x.end())]);
                add(*s, Some(x.id), inside);
            }
            if !rest.is_empty() || all.is_empty() {
                add(*s, None, rest);
            }
        }
        if sequences.is_empty() {
            add(0, None, vec![]);
        }
        for c in &mut changes {
            c.id = self.id();
        }
        let j = &mut self.jobs[i];
        j.made.extend(touch.clips.iter().copied());
        j.made_tracks.extend(touch.new_tracks.iter().map(|t| t.1));
        j.made_sequences.extend(touch.new_sequences.iter().copied());
        j.freed.extend(touch.unshown.iter().copied());
        j.planned.retain(|d| !touch.rects.iter().any(|r| r.sequence == d.sequence && r.track == d.track && r.start < d.start + d.duration && d.start < r.end));
        if let Some(r) = touch.rects.first() {
            let clip = touch.clips.iter().copied().find(|c| after.sequence(r.sequence).is_some_and(|s| s.find_clip(*c).is_some()));
            // The person is shown the clip it works on. What it did to it stands in the list of changes.
            let name = clip.and_then(|c| after.sequence(r.sequence)?.find_clip(c)).map(|(_, c)| c.name.trim()).filter(|n| !n.is_empty());
            let label = name.unwrap_or(label).into();
            j.now = Some(Now { sequence: r.sequence, frame: r.start.max(0), track: r.track, clip, label });
        }
        j.changes.extend(changes);
        if j.changes.len() > CHANGES_KEPT {
            let gone = j.changes.len() - CHANGES_KEPT * 4 / 5;
            j.changes.drain(..gone);
            (j.dropped, j.looked) = (j.dropped + gone, j.looked.saturating_sub(gone));
        }
    }

    /// Called after an undo or a redo changed the film. A step of an agent that went back is marked in its hand-over.
    pub(crate) fn took_back(&mut self, who: &str, step: u64, back: bool, touch: &Touch, after: &Project) {
        self.taking = who == PERSON && self.turned(step, back);
        self.reads_treatment(who, touch, after);
        if self.present() && !touch.is_empty() {
            let grown = self.grown.take().filter(|_| who != PERSON);
            self.shifted(who, touch, grown.as_ref(), after);
            if who == PERSON {
                self.by_hand(touch, after);
            }
        }
        for c in self.jobs.iter_mut().flat_map(|j| j.changes.iter_mut()).filter(|c| c.step == step && who != PERSON) {
            c.verdict = if back { Verdict::Undone } else { Verdict::Open };
        }
        self.taking = false;
        self.revision += 1;
    }

    // What a window shows

    /// The state for every view that shows an agent at work.
    pub fn view(&self, p: &Project) -> View {
        let mut agents = vec![];
        for (i, j) in self.jobs.iter().enumerate().filter(|(_, j)| j.live() || j.done && j.looked < j.changes.len().max(1)) {
            let Some(a) = self.agent(&j.who) else { continue };
            let scenes: Vec<(i64, i64)> = j.holes.iter().filter_map(|h| if let Hole::Scene { scene } = h { p.sequence(j.sequence)?.scene(*scene).map(|x| (x.start, x.end())) } else { None }).collect();
            let tracks = match &j.part {
                Part::Tracks { tracks } | Part::TracksInRange { tracks, .. } => tracks.clone(),
                _ => vec![],
            };
            let whole = if j.live() { part_spans(&j.part, j.sequence, p, j.sequence, tracks.first().copied()) } else { vec![] };
            let pieces = subtract(whole, &scenes).into_iter().filter(|(_, b)| *b > 0).map(|(a, b)| Piece { sequence: j.sequence, tracks: tracks.clone(), start: a.max(0), end: b }).collect();
            let taken = j.holes.iter().filter_map(|h| if let Hole::Rect { sequence, track, start, end } = h { Some(Rect { sequence: *sequence, track: *track, start: *start, end: *end }) } else { None }).collect();
            let notes = p.sequences.iter().flat_map(|s| s.notes.iter().filter(|n| j.live() && meets(&self.held(i, p, s.id, None), n.frame, n.frame + 1)).cloned()).collect();
            agents.push(AtWork {
                agent: a.id,
                job: j.id,
                name: a.name.clone(),
                colour: a.colour,
                proven: a.proven,
                state: j.state(),
                gets: j.part.clone(),
                sequence: j.sequence,
                holds: words(&j.part, j.sequence, p),
                pieces,
                taken,
                asks: j.asks,
                request: j.request.clone(),
                film: j.film,
                steps: j.stages.clone(),
                question: j.question.clone(),
                now: j.now.clone(),
                notes,
                planned: j.planned.clone(),
                made: j.made.iter().copied().filter(|c| p.find_clip(*c).is_some()).collect(),
                began: j.began,
                changes: j.changes.len(),
            });
        }
        let since = self.jobs.iter().rev().find(|j| j.looked < j.changes.len()).map(|j| j.id);
        View { present: self.present(), agents, requests: self.requests.clone(), known: self.agents.clone(), since, revision: self.revision }
    }

    /// What an agent changed in one hand-over, for "what did it do while I was away".
    pub fn since(&self, job: u64, p: &Project) -> Option<Since> {
        let j = self.job(job)?;
        let mut kinds: Vec<(String, u32)> = vec![];
        for c in j.changes.iter().filter(|c| !c.unsure && c.verdict != Verdict::Undone) {
            match kinds.iter_mut().find(|k| k.0 == c.what) {
                Some(k) => k.1 += 1,
                None => kinds.push((c.what.clone(), 1)),
            }
        }
        kinds.sort_by(|a, b| b.1.cmp(&a.1));
        let mut untouched: Vec<Id> = j.holes.iter().filter_map(|h| if let Hole::Scene { scene } = h { Some(*scene) } else { None }).collect();
        // One where the person only took a change of the agent back was touched all the same.
        untouched.retain(|x| !j.changes.iter().any(|c| c.scene == Some(*x)));
        for r in &j.person {
            untouched.extend(p.sequence(r.sequence).map(|s| s.scenes_in(r.start, r.end)).unwrap_or_default().iter().map(|x| x.id));
        }
        untouched.sort_unstable();
        untouched.dedup();
        let until = j.ended.or(j.changes.last().map(|c| c.time)).unwrap_or(j.began);
        Some(Since { job, who: j.who.clone(), from: j.began, until, working: j.live(), changes: j.changes.clone(), measured: kinds, untouched, version: j.version, looked: j.looked, dropped: j.dropped })
    }

    /// The person has looked at what a hand-over changed.
    pub fn looked(&mut self, job: u64) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == job) {
            j.looked = j.changes.len().max(1);
            self.revision += 1;
        }
    }

    pub fn change(&self, id: u64) -> Option<(&Job, &Change)> {
        self.jobs.iter().find_map(|j| j.changes.iter().find(|c| c.id == id).map(|c| (j, c)))
    }

    /// The person's word on one change: kept, or asked about. Taking it back goes through the editor.
    pub fn set_verdict(&mut self, change: u64, verdict: Verdict) -> bool {
        let found = self.jobs.iter_mut().flat_map(|j| j.changes.iter_mut()).find(|c| c.id == change).map(|c| c.verdict = verdict).is_some();
        self.revision += u64::from(found);
        found
    }

    /// Why one change cannot go back to the version alone, if it cannot.
    pub(crate) fn alone(&self, change: u64, p: &Project) -> EditResult<()> {
        self.can_go_back(change, p, false)
    }

    /// The same when every change of the hand-over goes back in one step: then changes of it may lie on each other.
    pub(crate) fn can_go_back(&self, change: u64, p: &Project, together: bool) -> EditResult<()> {
        let Some((j, c)) = self.change(change) else { return Err(EditError::NotFound { what: "change", id: change }) };
        let no = |why: String| Err(EditError::Invalid(format!("'{}' cannot be taken back alone: {why}", c.what)));
        if c.verdict == Verdict::Undone {
            return no("it is taken back already.".into());
        }
        if c.ranges.is_empty() || c.tracks.is_empty() {
            return no("it has no place on a track. Bring back the whole version to undo it.".into());
        }
        if c.moved {
            return no("a ripple edit moved this part of the film since, so the frames no longer match the version. Bring back the part from the version by hand.".into());
        }
        let hits = |r: &Rect| r.sequence == c.sequence && c.tracks.contains(&r.track) && meets(&c.ranges, r.start, r.end);
        if j.person.iter().any(hits) {
            return no(format!("you edited there yourself since {} began. Bring back the part from the version by hand: that takes your own edit there back too.", j.who));
        }
        // The place goes back as a whole. Another change of the same hand-over that lies only partly on it would lose a part.
        let within = |x: &Change, y: &Change| x.tracks.iter().all(|t| y.tracks.contains(t)) && x.ranges.iter().all(|r| covers(&y.ranges, r.0, r.1));
        let partly = |x: &&Change| x.id != c.id && x.verdict != Verdict::Undone && x.sequence == c.sequence && x.tracks.iter().any(|t| c.tracks.contains(t)) && x.ranges.iter().any(|r| meets(&c.ranges, r.0, r.1)) && !within(x, c);
        if let Some(x) = j.changes.iter().find(partly).filter(|_| !together) {
            let next = if within(c, x) { "Take that one back: this one goes with it." } else { "Take back all of this hand-over, or bring back the part from the version by hand." };
            return no(format!("'{}' by {} lies partly on the same place ({}), and a part of it would go back too. {next}", x.what, j.who, timecode(p, c.sequence, c.ranges[0].0)));
        }
        for o in self.jobs.iter().filter(|o| o.id > j.id) {
            let later = o.changes.iter().filter(|x| x.verdict != Verdict::Undone && x.sequence == c.sequence);
            if later.flat_map(|x| x.ranges.iter().map(move |r| (x, r))).any(|(x, r)| meets(&c.ranges, r.0, r.1) && x.tracks.iter().any(|t| c.tracks.contains(t))) {
                return no(format!("{} changed the same place in a later hand-over ({}).", o.who, timecode(p, c.sequence, c.ranges[0].0)));
            }
        }
        Ok(())
    }

    /// Marks the changes of one step as taken back.
    pub(crate) fn step_went_back(&mut self, step: u64) {
        self.jobs.iter_mut().flat_map(|j| j.changes.iter_mut()).filter(|c| c.step == step).for_each(|c| c.verdict = Verdict::Undone);
        self.revision += 1;
    }

    /// Marks changes as taken back after their part came back from the version.
    pub(crate) fn went_back(&mut self, job: u64, sequence: Id, tracks: &[Id], ranges: &[(i64, i64)], first: u64) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == job) {
            for c in j.changes.iter_mut().filter(|c| c.sequence == sequence && !c.ranges.is_empty()) {
                let inside = c.tracks.iter().all(|t| tracks.contains(t)) && c.ranges.iter().all(|r| covers(ranges, r.0, r.1));
                if c.id == first || inside {
                    c.verdict = Verdict::Undone;
                }
            }
        }
        self.revision += 1;
    }

    // Keeping hand-overs beyond a restart

    /// Sets the kept version of a hand-over once it is written.
    pub fn set_version(&mut self, job: u64, version: u64) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == job) {
            j.version = Some(version);
        }
    }

    pub fn set_base(&mut self, job: u64, base: Arc<Project>) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == job) {
            j.base = Some(base);
        }
    }

    /// Puts back hand-overs that were written down before a restart. They are ended: after a restart nothing is held.
    pub fn remember(&mut self, mut past: Vec<Job>) {
        past.sort_by_key(|j| j.id);
        for mut j in past {
            if self.jobs.iter().any(|o| o.id == j.id) {
                continue;
            }
            if j.ended.is_none() {
                (j.ended, j.taken) = (Some(j.changes.last().map_or(j.began, |c| c.time)), !j.done);
            }
            self.next = self.next.max(j.id + 1).max(j.changes.iter().map(|c| c.id + 1).max().unwrap_or(0));
            self.jobs.insert(self.jobs.iter().position(|o| o.id > j.id).unwrap_or(self.jobs.len()), j);
        }
        self.forget_old();
        self.revision += 1;
    }

    /// Starts over for another film. Agents stay known.
    pub fn reset(&mut self) {
        self.jobs.clear();
        self.requests.clear();
        for a in &mut self.agents {
            (a.declined, a.working) = (false, None);
            a.inbox.clear();
        }
        self.revision += 1;
    }
}
