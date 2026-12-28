//! What an AI does in the film right now, as every view of the window reads it.
//!
//! Views call [`current`] and read nothing else about an AI. Every number they show is counted from that value by the
//! functions here; none is kept as a number. In the running program the value is filled from the engine, by
//! `vv_desk_ai::control::live`. The made-up ones of [`fixture`], which name places of the film in [`film`], are for the
//! design pictures and the tests and are shown only when they are asked for by name.

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use gpui::{App, Global};
use serde_json::json;
use vv_core::edit::{CaptionLine, NewClip, Placement, TrackPatch};
use vv_core::model::{Chapter, Clip, Content, Scene, Sequence, SequenceSettings, TrackRole};
use vv_core::{Command, Id, ParamMap, Project, Rate};

use crate::names::length_name;
use crate::script::{Script, params};

/// Every AI that has a part of the film, and what changed while the person was not looking.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiView {
    pub agents: Vec<AgentAtWork>,
    pub since: Option<Since>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentAtWork {
    /// The hand-over. A new one has a new id.
    pub id: Id,
    /// The name the engine knows it by, for the acts on it. Never shown. Empty in the made-up states.
    pub who: String,
    /// "Claude" for the built-in AI, its own name for an agent from outside.
    pub name: String,
    /// True for an agent from outside that has no key: anyone can take its name.
    pub unproven: bool,
    /// An agent from outside whose program is closed or not here yet. Its part stays its own.
    pub away: bool,
    pub state: WorkState,
    /// The part the person handed over.
    pub gets: Area,
    /// What the person took back of it by editing there.
    pub taken: Vec<Taken>,
    pub asks: Asks,
    /// What the person wrote at the hand-over.
    pub request: String,
    pub steps: Vec<Step>,
    /// It has not told its plan yet. Until it has, and the person said yes, it changes nothing.
    pub plans: bool,
    /// It makes the film in stages, from a treatment to the scenes.
    pub film: bool,
    pub question: Option<Question>,
    pub now: Option<Now>,
    /// Notes at frames that it holds, in the order of time.
    pub notes: Vec<Note>,
    pub planned: Vec<Planned>,
    /// Clips it made or changed that are still in the film.
    pub made: Vec<Id>,
    /// How many changes it made since it got the part.
    pub changes: usize,
}

/// A stretch inside a part that is the person's again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    /// None for all tracks, as when the person edited in a scene.
    pub track: Option<Id>,
    pub start: i64,
    pub end: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkState {
    #[default]
    Editing,
    Paused,
    /// It waits for an answer of the person.
    Asking,
    /// It has finished. The part is the person's again.
    Done,
}

/// A part of the film that an AI can get.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Area {
    #[default]
    Film,
    Scene(Id),
    /// These tracks for all of their time.
    Tracks(Vec<Id>),
    /// Every track from `start` up to `end`.
    Range { start: i64, end: i64 },
    /// These tracks from `start` up to `end`. An agent can ask for it; the sheet does not offer it by itself.
    TracksInRange { tracks: Vec<Id>, start: i64, end: i64 },
    /// A part of a sequence that is not open, in words: "scene 3 of Trailer". Nothing of it is in the open one.
    Elsewhere(String),
}

/// The four choices of "It gets", without the part itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gets {
    #[default]
    Film,
    Scene,
    Tracks,
    Range,
}

/// How often an AI stops to ask: the three choices of "It asks".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asks {
    EveryStage,
    #[default]
    StartAndEnd,
    Never,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub state: StepState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Now,
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    pub answers: Vec<String>,
    pub about: About,
}

/// What a question is about. The acts on the AI need it; a view shows the words and the answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum About {
    /// Its own question. It goes on beside it.
    #[default]
    Work,
    /// The plan or the next stage: its next change waits for the answer.
    Stage,
    /// The treatment of a film, by the number of the question: nothing is cut before the yes to it.
    Treatment(u64),
    /// Something outside the film, by the number of the question of permission.
    Outside(u64),
    /// The app stopped it at a limit of the person.
    Limit,
}

/// Where an AI edits at this moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    pub frame: i64,
    pub track: Id,
    pub clip: Option<Id>,
    /// A few words, such as the name of the clip.
    pub label: String,
}

/// Words of the person pinned to a frame, with the answer of the AI that read them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: Id,
    pub frame: i64,
    pub text: String,
    pub answer: Option<String>,
}

/// A clip an AI means to make. It is not in the film.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub track: Id,
    pub start: i64,
    pub duration: i64,
    pub name: String,
}

/// What an AI changed since a hand-over.
#[derive(Clone, Debug, PartialEq)]
pub struct Since {
    /// The hand-over, for the acts on its changes.
    pub job: Id,
    /// The name of the AI.
    pub who: String,
    /// The time of day of the hand-over or of the last look: "14:06".
    pub from: String,
    pub minutes: u32,
    pub changes: Vec<Change>,
    /// The changes it was sure about, counted by kind, most first. [`Since::measure`] counts them.
    pub measured: Vec<(String, u32)>,
    /// Scenes the person edited in that time. The AI left them alone.
    pub untouched: Vec<Id>,
    /// True while the AI still holds the part.
    pub working: bool,
}

/// One change of an AI, in one scene or outside all scenes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: Id,
    pub scene: Option<Id>,
    /// The frames it touched. Both are 0 for a change without a place in the open sequence, such as an import.
    pub start: i64,
    pub end: i64,
    /// The kind of change, or a few words for one it was not sure about.
    pub what: String,
    pub why: String,
    pub unsure: bool,
    pub verdict: Verdict,
}

/// What the person said about a change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Verdict {
    #[default]
    Open,
    Kept,
    Undone,
    Asked,
}

impl Asks {
    pub const ALL: [Asks; 3] = [Asks::EveryStage, Asks::StartAndEnd, Asks::Never];

    /// The choice as every place writes it.
    pub fn words(self) -> &'static str {
        match self {
            Asks::EveryStage => "At every stage",
            Asks::StartAndEnd => "At the start and the end",
            Asks::Never => "Never",
        }
    }
}

impl Gets {
    pub const ALL: [Gets; 4] = [Gets::Film, Gets::Scene, Gets::Tracks, Gets::Range];

    /// The choice as every place writes it.
    pub fn words(self) -> &'static str {
        match self {
            Gets::Film => "The whole film",
            Gets::Scene => "This scene",
            Gets::Tracks => "These tracks",
            Gets::Range => "This range",
        }
    }
}

fn count(n: usize, noun: &str) -> String {
    if n == 1 { format!("1 {noun}") } else { format!("{n} {noun}s") }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// "12:35" for a frame. The seconds are not rounded up, so that the minute a range starts in is the minute shown.
fn clock(s: &Sequence, frame: i64) -> String {
    length_name(s.settings.rate.seconds(frame).floor())
}

/// The last frame of the film and one more: the end of its last clip or of its last scene.
fn film_end(s: &Sequence) -> i64 {
    s.duration().max(s.scenes.last().map_or(0, Scene::end))
}

/// "2 tracks: Main, Second camera".
/// One track by its name, as far as a tab has room for it, and more of them counted.
fn held(tracks: &[Id], s: &Sequence) -> String {
    const LONG: usize = 24;
    match tracks {
        [one] => s.track(*one).map(|t| t.name.trim()).filter(|n| !n.is_empty()).map_or_else(
            || count(1, "track"),
            |n| if n.chars().count() > LONG { format!("{}\u{2026}", n.chars().take(LONG - 1).collect::<String>().trim_end()) } else { n.to_owned() },
        ),
        _ => count(tracks.len(), "track"),
    }
}

fn named(tracks: &[Id], s: &Sequence) -> String {
    let names: Vec<&str> = tracks.iter().filter_map(|t| s.track(*t)).map(|t| t.name.as_str()).collect();
    format!("{}: {}", count(tracks.len(), "track"), names.join(", "))
}

impl Area {
    pub fn gets(&self) -> Gets {
        match self {
            Area::Film => Gets::Film,
            Area::Scene(_) => Gets::Scene,
            Area::Tracks(_) => Gets::Tracks,
            Area::Range { .. } | Area::TracksInRange { .. } => Gets::Range,
            Area::Elsewhere(_) => Gets::Film,
        }
    }

    /// The part inside a sentence: "the whole film", "scene 33", "Music 2", "2 tracks", "12:35 to 12:42".
    pub fn words(&self, s: &Sequence) -> String {
        match self {
            Area::Film => "the whole film".into(),
            Area::Scene(id) => s.scene_number(*id).map_or_else(|| "a scene that is gone".into(), |n| format!("scene {n}")),
            Area::Tracks(tracks) => held(tracks, s),
            Area::Range { start, end } => format!("{} to {}", clock(s, *start), clock(s, *end)),
            Area::TracksInRange { tracks, start, end } => format!("{} from {} to {}", held(tracks, s), clock(s, *start), clock(s, *end)),
            Area::Elsewhere(words) => words.clone(),
        }
    }

    /// The part as a label, such as the value of the row "Holds": "Scene 33".
    pub fn label(&self, s: &Sequence) -> String {
        capital(&self.words(s))
    }

    /// What the part is in this film, for the line under the choice in the hand-over sheet: "Scene 21, Osprey, 0:36".
    pub fn means(&self, s: &Sequence) -> String {
        let rate = s.settings.rate;
        match self {
            Area::Film => format!("{}, {}", length_name(rate.seconds(film_end(s))), count(s.tracks.len(), "track")),
            Area::Scene(id) => match s.scene(*id) {
                Some(x) => format!("{}, {}, {}", self.label(s), x.name, length_name(rate.seconds(x.duration))),
                None => self.label(s),
            },
            Area::Tracks(tracks) => named(tracks, s),
            Area::Range { start, end } => format!("{} to {}", rate.timecode(*start), rate.timecode(*end)),
            Area::TracksInRange { tracks, start, end } => format!("{}, {} to {}", named(tracks, s), rate.timecode(*start), rate.timecode(*end)),
            Area::Elsewhere(_) => self.label(s),
        }
    }

    /// The frames from the first of the part up to the one after its last. None for a scene that is gone.
    pub fn span(&self, s: &Sequence) -> Option<(i64, i64)> {
        match self {
            Area::Film | Area::Tracks(_) => Some((0, film_end(s))),
            Area::Scene(id) => s.scene(*id).map(|x| (x.start, x.end())),
            Area::Range { start, end } | Area::TracksInRange { start, end, .. } => Some((*start, *end)),
            Area::Elsewhere(_) => None,
        }
    }

    /// The tracks it is limited to. None for all of them.
    pub fn tracks(&self) -> Option<&[Id]> {
        match self {
            Area::Tracks(t) | Area::TracksInRange { tracks: t, .. } => Some(t),
            _ => None,
        }
    }

    /// True when this frame belongs to the part on some track.
    pub fn has_frame(&self, s: &Sequence, frame: i64) -> bool {
        match self {
            Area::Film | Area::Tracks(_) => true,
            Area::Scene(id) => s.scene(*id).is_some_and(|x| x.contains(frame)),
            Area::Range { start, end } | Area::TracksInRange { start, end, .. } => (*start..*end).contains(&frame),
            Area::Elsewhere(_) => false,
        }
    }

    /// True when this frame of this track belongs to the part.
    pub fn covers(&self, s: &Sequence, track: Id, frame: i64) -> bool {
        self.tracks().is_none_or(|t| t.contains(&track)) && self.has_frame(s, frame)
    }

    /// The scenes the part reaches into, in the order of time.
    pub fn scenes(&self, s: &Sequence) -> Vec<Id> {
        match self.span(s) {
            Some((a, b)) => s.scenes.iter().filter(|x| x.start < b && a < x.end()).map(|x| x.id).collect(),
            None => vec![],
        }
    }

    /// True when the two parts share a frame of a track. Two AIs never hold such parts.
    pub fn meets(&self, other: &Area, s: &Sequence) -> bool {
        let (Some(a), Some(b)) = (self.span(s), other.span(s)) else { return false };
        let whole = |x: &Area| matches!(x, Area::Tracks(_));
        let share = match (self.tracks(), other.tracks()) {
            (Some(x), Some(y)) => x.iter().any(|t| y.contains(t)),
            (Some(x), None) | (None, Some(x)) => !x.is_empty(),
            (None, None) => true,
        };
        share && if whole(self) && whole(other) { true } else if whole(self) || whole(other) { a.0 < a.1 && b.0 < b.1 } else { a.0 < b.1 && b.0 < a.1 }
    }
}

impl AgentAtWork {
    /// What it does, as the switch says it: "Claude edits scene 33", "Claude is paused", "Claude asks", "Claude is
    /// done. Look".
    pub fn says(&self, s: &Sequence) -> String {
        match self.state {
            WorkState::Editing | WorkState::Asking if self.away => format!("{} is not connected", self.first()),
            // Nobody can edit a scene that was deleted.
            WorkState::Editing if self.gone(s) => format!("{} holds {}", self.first(), self.gets.words(s)),
            WorkState::Editing if self.plans || self.writes() => format!("{} plans {}", self.first(), self.gets.words(s)),
            WorkState::Editing => format!("{} edits {}", self.first(), self.gets.words(s)),
            WorkState::Paused => format!("{} is paused", self.first()),
            WorkState::Asking => format!("{} asks", self.first()),
            WorkState::Done => format!("{} is done. Look", self.first()),
        }
    }

    /// It is at the first two stages of a film, where it writes and cuts nothing.
    pub fn writes(&self) -> bool {
        self.film && self.step().is_none_or(|(at, _)| at <= 2)
    }

    /// True when the scene it got is not in the film any more.
    pub fn gone(&self, s: &Sequence) -> bool {
        matches!(self.gets, Area::Scene(id) if s.scene(id).is_none())
    }

    /// The words of the tab at its part: "Claude, scene 33".
    pub fn tab(&self, s: &Sequence) -> String {
        format!("{}, {}", self.first(), self.gets.words(s))
    }

    /// Its name at the start of a sentence: "The AI" while no family is known.
    pub fn first(&self) -> &str {
        if self.name == NOBODY { "The AI" } else { &self.name }
    }

    /// True when it holds this frame of this track, without what the person took back.
    pub fn covers(&self, s: &Sequence, track: Id, frame: i64) -> bool {
        self.holds() && self.gets.covers(s, track, frame) && !self.taken.iter().any(|t| t.track.is_none_or(|x| x == track) && (t.start..t.end).contains(&frame))
    }

    /// True when it holds this frame on some track. A stretch of one track that the person took back leaves the others.
    pub fn has_frame(&self, s: &Sequence, frame: i64) -> bool {
        self.holds() && self.gets.has_frame(s, frame) && !self.taken.iter().any(|t| t.track.is_none() && (t.start..t.end).contains(&frame))
    }

    /// The stretches its line is drawn over, first to last: the part, cut around what the person took back. Empty once it
    /// has finished.
    pub fn stretches(&self, s: &Sequence) -> Vec<(i64, i64)> {
        self.left(s, |_| true)
    }

    fn left(&self, s: &Sequence, cuts: fn(&Taken) -> bool) -> Vec<(i64, i64)> {
        let Some(span) = self.gets.span(s).filter(|_| self.holds()) else { return vec![] };
        let mut left = vec![span];
        for t in self.taken.iter().filter(|t| cuts(t)) {
            left = left.into_iter().flat_map(|(a, b)| [(a, b.min(t.start)), (a.max(t.end), b)]).filter(|(a, b)| a < b).collect();
        }
        left
    }

    /// The scenes it still holds something of, in the order of time.
    pub fn scenes(&self, s: &Sequence) -> Vec<Id> {
        let held = self.left(s, |t| t.track.is_none());
        s.scenes.iter().filter(|x| held.iter().any(|(a, b)| x.start < *b && *a < x.end())).map(|x| x.id).collect()
    }

    /// False once it has finished: the part is the person's again.
    pub fn holds(&self) -> bool {
        self.state != WorkState::Done
    }

    /// True while its place in time can change. A paused or asking AI stays where it stopped.
    pub fn moving(&self) -> bool {
        self.state == WorkState::Editing && self.now.is_some()
    }

    /// The place of the step it is at, and how many steps there are: (5, 9) for "5 of 9".
    pub fn step(&self) -> Option<(usize, usize)> {
        self.steps.iter().position(|x| x.state == StepState::Now).map(|i| (i + 1, self.steps.len()))
    }

    /// How many steps are done, or are to come.
    pub fn steps_in(&self, state: StepState) -> usize {
        self.steps.iter().filter(|x| x.state == state).count()
    }
}

impl AiView {
    /// The AI that finished last, while its changes are the ones that Since opens with.
    pub fn done(&self) -> Option<&AgentAtWork> {
        self.agents.last().filter(|a| !a.holds() && self.since.as_ref().is_none_or(|s| s.job == a.id))
    }

    pub fn agent(&self, id: Id) -> Option<&AgentAtWork> {
        self.agents.iter().find(|a| a.id == id)
    }

    /// The right half of the switch. None when nothing is handed over.
    pub fn says(&self, s: &Sequence) -> Option<String> {
        match self.agents.as_slice() {
            [] => None,
            [one] => Some(one.says(s)),
            all => Some(format!("{} AIs edit", all.len())),
        }
    }

    /// The AI that holds this frame of this track.
    pub fn holder(&self, s: &Sequence, track: Id, frame: i64) -> Option<&AgentAtWork> {
        self.agents.iter().find(|a| a.covers(s, track, frame))
    }

    /// The AI that holds this frame on some track. It reads a note that is pinned there.
    pub fn holder_at(&self, s: &Sequence, frame: i64) -> Option<&AgentAtWork> {
        self.agents.iter().find(|a| a.has_frame(s, frame))
    }

    /// The AI that was handed this track as a track.
    pub fn holder_of_track(&self, track: Id) -> Option<&AgentAtWork> {
        self.agents.iter().find(|a| a.holds() && a.gets.tracks().is_some_and(|t| t.contains(&track)))
    }

    /// The AI whose part reaches into this scene.
    pub fn holder_of_scene(&self, s: &Sequence, scene: Id) -> Option<&AgentAtWork> {
        self.agents.iter().find(|a| a.scenes(s).contains(&scene))
    }

    /// The AI that made or changed this clip.
    pub fn maker(&self, clip: Id) -> Option<&AgentAtWork> {
        self.agents.iter().find(|a| a.made.contains(&clip))
    }

    /// The AI that edits this clip at this moment.
    pub fn editor(&self, clip: Id) -> Option<&AgentAtWork> {
        self.agents.iter().find(|a| a.now.as_ref().is_some_and(|n| n.clip == Some(clip)))
    }

    /// Every note in the order of time, with the AI that reads it.
    pub fn notes(&self) -> Vec<(&AgentAtWork, &Note)> {
        let mut all: Vec<(&AgentAtWork, &Note)> = self.agents.iter().flat_map(|a| a.notes.iter().map(move |n| (a, n))).collect();
        all.sort_by_key(|(_, n)| n.frame);
        all
    }

    /// How many choices of an AI still wait for the person's word. At none, the switch is the person's again.
    pub fn open(&self) -> usize {
        self.since.as_ref().map_or(0, |x| x.open().count())
    }

    /// Everything in this value that does not add up for this film, in plain words. Empty for a value that can be
    /// shown.
    pub fn faults(&self, s: &Sequence) -> Vec<String> {
        let mut out = vec![];
        let end = film_end(s);
        let clip = |id: Id| s.find_clip(id);
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut notes = BTreeSet::new();
        for a in &self.agents {
            let mut say = |what: String| out.push(format!("{}: {what}", a.name));
            if a.name.trim().is_empty() || !names.insert(a.name.as_str()) || !ids.insert(a.id) {
                say("its name or its id is empty or taken".into());
            }
            match &a.gets {
                Area::Scene(id) if s.scene(*id).is_none() => say("its scene is not in the film".into()),
                Area::Tracks(t) if t.is_empty() || t.iter().collect::<BTreeSet<_>>().len() < t.len() || t.iter().any(|t| s.track(*t).is_none()) => {
                    say("its tracks are none, are named twice or are not in the film".into())
                }
                Area::Range { start, end } | Area::TracksInRange { start, end, .. } if *start < 0 || start >= end => say("its range has no frame".into()),
                _ => {}
            }
            let order: Vec<u8> = a.steps.iter().map(|x| x.state as u8).collect();
            if order.windows(2).any(|w| w[0] > w[1]) || a.steps_in(StepState::Now) > 1 {
                say("its steps are not in the order done, now, next".into());
            }
            if a.steps.iter().any(|x| x.name.trim().is_empty()) {
                say("a step has no name".into());
            }
            let at_a_step = a.steps.is_empty() || a.step().is_some();
            if (a.holds() && !at_a_step) || (!a.holds() && a.steps_in(StepState::Done) < a.steps.len()) {
                say("its steps do not fit its state".into());
            }
            if a.question.is_some() != (a.state == WorkState::Asking) {
                say("it asks without a question, or has a question and does not ask".into());
            }
            if a.question.as_ref().is_some_and(|q| q.text.trim().is_empty() || q.answers.iter().any(|x| x.trim().is_empty())) {
                say("its question or an answer is empty".into());
            }
            if !a.holds() && (a.now.is_some() || !a.planned.is_empty()) {
                say("it has finished and still has a place or plans".into());
            }
            if let Some(n) = &a.now {
                let on_clip = n.clip.is_none_or(|id| clip(id).is_some_and(|(t, c)| t.id == n.track && c.contains(n.frame)));
                if s.track(n.track).is_none() || !a.gets.covers(s, n.track, n.frame) || !on_clip {
                    say("its place is outside its part, or not on the clip it names".into());
                }
            }
            if a.made.iter().collect::<BTreeSet<_>>().len() < a.made.len() {
                say("a clip it made is listed twice".into());
            }
            for id in &a.made {
                match clip(*id) {
                    None => say(format!("the clip {id} it made is not in the film")),
                    Some((t, c)) if !(c.start..c.end()).any(|f| a.gets.covers(s, t.id, f)) => say(format!("the clip '{}' it made is outside its part", c.name)),
                    _ => {}
                }
            }
            for p in &a.planned {
                let inside = p.duration >= 1 && p.start >= 0 && a.gets.covers(s, p.track, p.start) && a.gets.covers(s, p.track, p.start + p.duration - 1);
                if s.track(p.track).is_none() || !inside {
                    say(format!("the clip '{}' it plans is outside its part", p.name));
                }
            }
            for n in &a.notes {
                if !notes.insert(n.id) || !(0..end).contains(&n.frame) || !a.gets.has_frame(s, n.frame) || n.text.trim().is_empty() {
                    say(format!("the note at frame {} is empty, listed twice or outside its part", n.frame));
                }
            }
            if a.notes.windows(2).any(|w| w[0].frame > w[1].frame) {
                say("its notes are not in the order of time".into());
            }
        }
        let holding: Vec<&AgentAtWork> = self.agents.iter().filter(|a| a.holds()).collect();
        for (i, a) in holding.iter().enumerate() {
            for b in &holding[i + 1..] {
                if a.gets.meets(&b.gets, s) {
                    out.push(format!("{} and {} hold the same part", a.name, b.name));
                }
            }
        }
        if let Some(x) = &self.since {
            let mut say = |what: String| out.push(format!("Since: {what}"));
            if x.who.trim().is_empty() || x.from.trim().is_empty() {
                say("the name of the AI or the time is missing".into());
            }
            if x.changes.iter().map(|c| c.id).collect::<BTreeSet<_>>().len() < x.changes.len() {
                say("two changes have the same id".into());
            }
            for c in &x.changes {
                if c.start < 0 || c.start >= c.end || c.end > end {
                    say(format!("the change {} is not inside the film", c.id));
                }
                let fits = match c.scene {
                    Some(id) => s.scene(id).is_some_and(|sc| sc.start <= c.start && c.end <= sc.end()),
                    None => s.scenes_in(c.start, c.end).is_empty(),
                };
                if !fits {
                    say(format!("the change {} does not lie inside its scene", c.id));
                }
                if c.what.trim().is_empty() || (c.unsure && c.why.trim().is_empty()) {
                    say(format!("the change {} has no name, or it was not sure and does not say why", c.id));
                }
            }
            if x.measured != Since::measure(&x.changes) {
                say("the counts by kind are not those of the changes".into());
            }
            let edited: BTreeSet<Id> = x.untouched.iter().copied().collect();
            if edited.len() < x.untouched.len() || edited.iter().any(|id| s.scene(*id).is_none()) {
                say("a scene the person edited is listed twice or is not in the film".into());
            }
            if x.changes.iter().any(|c| c.scene.is_some_and(|id| edited.contains(&id))) {
                say("a change lies in a scene the person edited".into());
            }
        }
        out
    }
}

impl Since {
    /// Counts the changes the AI was sure about by kind, most first.
    pub fn measure(changes: &[Change]) -> Vec<(String, u32)> {
        let mut kinds: Vec<(String, u32)> = vec![];
        for c in changes.iter().filter(|c| !c.unsure) {
            match kinds.iter_mut().find(|k| k.0 == c.what) {
                Some(k) => k.1 += 1,
                None => kinds.push((c.what.clone(), 1)),
            }
        }
        kinds.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        kinds
    }

    /// The scenes with a change, in the order of time.
    pub fn scenes(&self) -> Vec<Id> {
        let mut by_time: Vec<&Change> = self.changes.iter().filter(|c| c.scene.is_some()).collect();
        by_time.sort_by_key(|c| c.start);
        let mut out: Vec<Id> = vec![];
        for id in by_time.iter().filter_map(|c| c.scene) {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    pub fn in_scene(&self, scene: Id) -> impl Iterator<Item = &Change> {
        self.changes.iter().filter(move |c| c.scene == Some(scene))
    }

    /// The choices it was not sure about.
    pub fn unsure(&self) -> impl Iterator<Item = &Change> {
        self.changes.iter().filter(|c| c.unsure)
    }

    /// The choices it was not sure about that the person has not answered.
    pub fn open(&self) -> impl Iterator<Item = &Change> {
        self.unsure().filter(|c| c.verdict == Verdict::Open)
    }

    /// The changes that were not undone: what "Undo all" would undo, and what is played.
    pub fn standing(&self) -> impl Iterator<Item = &Change> {
        self.changes.iter().filter(|c| c.verdict != Verdict::Undone)
    }

    /// The stretches of "Play what changed": every change that stands, with 2 s before and after it, joined where
    /// they meet.
    pub fn play(&self, s: &Sequence) -> Vec<(i64, i64)> {
        let (margin, end) = (s.settings.rate.frames(2.), film_end(s));
        let mut spans: Vec<(i64, i64)> = self.standing().map(|c| ((c.start - margin).max(0), (c.end + margin).min(end))).filter(|(a, b)| a < b).collect();
        spans.sort_unstable();
        let mut out: Vec<(i64, i64)> = vec![];
        for (a, b) in spans {
            match out.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }

    /// The length of that play in frames.
    pub fn play_frames(&self, s: &Sequence) -> i64 {
        self.play(s).iter().map(|(a, b)| b - a).sum()
    }
}

enum Shown {
    Fixture(String),
    Value(Arc<AiView>),
}

impl Global for Shown {}

/// What the views show of the AIs in the open film.
pub fn current(cx: &App) -> Arc<AiView> {
    match cx.try_global::<Shown>() {
        Some(Shown::Fixture(_)) => of(crate::state::app(cx).read(cx).sequence(), cx),
        Some(Shown::Value(view)) => view.clone(),
        None => Arc::default(),
    }
}

/// The same for code that already holds the shared state, where [`current`] cannot read it: pass its open sequence.
pub fn of(s: &Sequence, cx: &App) -> Arc<AiView> {
    match cx.try_global::<Shown>() {
        None => Arc::default(),
        Some(Shown::Value(view)) => view.clone(),
        Some(Shown::Fixture(name)) => fixture_in(name, s).map(Arc::new).unwrap_or_default(),
    }
}

/// Shows one of [`FIXTURES`] from now on. False for a name that is none of them. The fixtures name places of the film
/// "Borrowed light": while a film is open that does not fit, nobody edits.
pub fn choose(name: &str, cx: &mut App) -> bool {
    let known = FIXTURES.contains(&first_word(name));
    if known {
        cx.set_global(Shown::Fixture(first_word(name).into()));
        cx.set_global(BuiltIn("Claude".into()));
        cx.refresh_windows();
    }
    known
}

/// Shows this value from now on, whatever film is open. A made-up state that was chosen by its name stays.
pub fn show(view: AiView, cx: &mut App) {
    let same = match cx.try_global::<Shown>() {
        Some(Shown::Fixture(_)) => true,
        Some(Shown::Value(old)) => **old == view,
        None => view == AiView::default(),
    };
    if !same {
        cx.set_global(Shown::Value(Arc::new(view)));
        cx.refresh_windows();
    }
}

/// True while a made-up state is shown, as in the design pictures.
pub fn made_up(cx: &App) -> bool {
    matches!(cx.try_global::<Shown>(), Some(Shown::Fixture(_)))
}

/// The built-in AI while no model is connected, or one of a family that is not known.
const NOBODY: &str = "the AI";

struct BuiltIn(gpui::SharedString);

impl Global for BuiltIn {}

/// What the built-in AI is called: by the family of its model (9.1), or "the AI" while none is connected.
pub fn built_in(cx: &App) -> gpui::SharedString {
    cx.try_global::<BuiltIn>().map_or_else(|| NOBODY.into(), |n| n.0.clone())
}

/// The same at the start of a sentence: "The AI".
pub fn built_in_first(cx: &App) -> gpui::SharedString {
    let name = built_in(cx);
    if name.as_ref() == NOBODY { "The AI".into() } else { name }
}

/// Tells the window which model the built-in AI works with. None while nothing is connected.
pub fn set_built_in(model: Option<&str>, cx: &mut App) {
    let name = model.and_then(family).unwrap_or(NOBODY);
    if built_in(cx).as_ref() != name {
        cx.set_global(BuiltIn(name.into()));
        cx.refresh_windows();
    }
}

/// The name people know a model by, from its id: "anthropic/claude-sonnet-5" is Claude. None for one that is not known.
pub fn family(model: &str) -> Option<&'static str> {
    const KNOWN: [(&str, &str); 14] = [
        ("claude", "Claude"),
        ("gpt", "GPT"),
        ("gemini", "Gemini"),
        ("gemma", "Gemma"),
        ("grok", "Grok"),
        ("deepseek", "DeepSeek"),
        ("llama", "Llama"),
        ("mistral", "Mistral"),
        ("magistral", "Mistral"),
        ("ministral", "Mistral"),
        ("qwen", "Qwen"),
        ("glm", "GLM"),
        ("kimi", "Kimi"),
        ("minimax", "MiniMax"),
    ];
    let id = model.to_ascii_lowercase();
    // Words, not letters: "ollama/phi" is not Llama.
    let words: Vec<&str> = id.split(|c: char| !c.is_ascii_alphabetic()).collect();
    KNOWN.iter().find(|(key, _)| words.contains(key)).map(|(_, name)| *name)
}

/// The made-up states of stage 1: nobody; Claude edits scene 33 at step 5 of 9; the same paused, with a note that has
/// no answer yet; the same asking; Claude is done with the whole film and Since lists 143 changes; the same after the
/// person answered some; Claude and Codex edit; Claude edits two tracks; Claude edits a range.
pub const FIXTURES: [&str; 9] = ["nobody", "edits", "paused", "asks", "done", "looked", "two", "tracks", "range"];

/// Only the first word of a name counts, so "edits scene 33" and "done, with since" name fixtures too.
fn first_word(name: &str) -> &str {
    name.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default()
}

/// A fixture by its name, with the ids of the film of [`film`].
pub fn fixture(name: &str) -> Option<AiView> {
    fixture_in(name, film::project()?.active())
}

/// True when a film has the scenes of [`film`] at the same frames. The fixtures need that.
pub fn fits(s: &Sequence) -> bool {
    s.settings.rate == film::RATE && s.scenes.iter().map(|x| (x.start, x.duration)).eq(film::scenes().map(|x| (x.start, x.duration)))
}

/// A fixture with the ids of this film: scenes by their number, tracks by their group and name, clips by their
/// frame. None for a name that is not known, or for a film that does not fit.
pub fn fixture_in(name: &str, s: &Sequence) -> Option<AiView> {
    let name = first_word(name);
    if name == "nobody" {
        return Some(AiView::default());
    }
    if !fits(s) {
        return None;
    }
    let p = Places(s);
    let walkers = |state: WorkState| AiView { agents: vec![walkers(&p, state)], since: Some(walkers_since(&p)) };
    Some(match name {
        "edits" => walkers(WorkState::Editing),
        "paused" => walkers(WorkState::Paused),
        "asks" => walkers(WorkState::Asking),
        "done" | "looked" => {
            let mut since = whole_film_since(&p);
            let answers = [(false, Verdict::Asked), (false, Verdict::Undone), (true, Verdict::Kept), (true, Verdict::Undone)];
            for (unsure, verdict) in answers.into_iter().filter(|_| name == "looked") {
                if let Some(c) = since.changes.iter_mut().find(|c| c.unsure == unsure && c.verdict == Verdict::Open) {
                    c.verdict = verdict;
                }
            }
            AiView { agents: vec![whole_film(&p, &since)], since: Some(since) }
        }
        "two" => {
            let mut view = walkers(WorkState::Editing);
            let steps = ["Read the range", "Steady the shot", "Trim to the turn", "Hand back"];
            view.agents.push(osprey(&p, 2, "Codex", Asks::Never, "Steady the osprey and trim the shot to its turn.", steps));
            view
        }
        "range" => {
            let steps = ["Look at the range", "Trim to the turn", "Check the cut", "Hand back"];
            AiView { agents: vec![osprey(&p, 1, "Claude", Asks::EveryStage, "Trim this shot to the turn of the osprey.", steps)], since: None }
        }
        "tracks" => AiView { agents: vec![voice(&p)?], since: None },
        _ => return None,
    })
}

/// Finds the places a fixture names in a film that fits.
struct Places<'a>(&'a Sequence);

impl<'a> Places<'a> {
    fn scene(&self, number: usize) -> &'a Scene {
        &self.0.scenes[number - 1]
    }

    /// The track of this group with this name, or else the one with a clip at this frame, or else the first.
    fn track(&self, role: TrackRole, name: &str, frame: i64) -> Option<Id> {
        let of = || self.0.tracks.iter().filter(move |t| t.group() == role);
        of().find(|t| t.name == name).or_else(|| of().find(|t| t.clips.iter().any(|c| c.contains(frame)))).or_else(|| of().next()).map(|t| t.id)
    }

    fn clip(&self, track: Option<Id>, frame: i64) -> Option<&'a Clip> {
        self.0.track(track?)?.clips.iter().find(|c| c.contains(frame)).map(|c| &**c)
    }
}

fn fr(seconds: f64) -> i64 {
    film::RATE.frames(seconds)
}

fn steps<const N: usize>(names: [&str; N], at: usize) -> Vec<Step> {
    let state = |i: usize| if i + 1 < at { StepState::Done } else if i + 1 == at { StepState::Now } else { StepState::Next };
    names.iter().enumerate().map(|(i, name)| Step { name: name.to_string(), state: if at == 0 { StepState::Done } else { state(i) } }).collect()
}

/// The nine shots of scene 33, from and to in seconds. The first five are in the film, the others are planned.
const SHOTS: [(&str, f64, f64); 9] = [
    ("Dune, wide", 1182.0, 1188.4),
    ("Walkers, close", 1188.4, 1193.2),
    ("Dry river", 1193.2, 1198.6),
    ("Slope, shadow", 1198.6, 1203.0),
    ("Walkers, far", 1203.0, 1207.2),
    ("Sand, close", 1207.2, 1212.0),
    ("Footprints", 1212.0, 1216.0),
    ("Last walker", 1216.0, 1219.4),
    ("Into colour", 1219.4, 1223.0),
];
const SHOTS_IN: usize = 5;

/// The spoken lines of scenes 33 and 34, from and to in seconds. The first four belong to scene 33.
const LINES: [(&str, f64, f64); 6] = [
    ("Some places get more than they can keep.", 1184.0, 1187.2),
    ("There, light is a weight.", 1190.0, 1192.6),
    ("You carry it on your shoulders, up a hill that moves.", 1202.8, 1206.9),
    ("And at the bottom, someone has turned it into colour.", 1213.4, 1218.9),
    ("Saffron, paprika, turmeric.", 1224.6, 1228.6),
    ("Colour, sold by the gram.", 1231.4, 1235.2),
];
const LINES_IN_33: usize = 4;

/// The steps of Claude in scene 33.
const WALKERS_STEPS: [&str; 9] = [
    "Read the scene",
    "Place the voice",
    "Place the captions",
    "Choose 9 shots of 64",
    "Put the shots in",
    "Cut them to the voice",
    "Wind and steps",
    "Match colour to scene 32",
    "Check it, then hand back",
];

/// The frame in the middle of a shot or a line.
fn middle(of: &(&str, f64, f64)) -> i64 {
    fr((of.1 + of.2) / 2.)
}

/// Claude in scene 33, "Walkers", at step 5 of 9: five of nine shots are in.
fn walkers(p: &Places, state: WorkState) -> AgentAtWork {
    let scene = p.scene(33);
    let main = p.track(TrackRole::Picture, "Main", middle(&SHOTS[0]));
    let mut made: Vec<Id> = vec![];
    let mut mark = |clip: Option<&Clip>| made.extend(clip.map(|c| c.id).filter(|id| !made.contains(id)));
    SHOTS[..SHOTS_IN].iter().for_each(|shot| mark(p.clip(main, middle(shot))));
    for (role, name) in [(TrackRole::Caption, "English"), (TrackRole::Voice, "Narration")] {
        let track = p.track(role, name, middle(&LINES[0]));
        LINES[..LINES_IN_33].iter().for_each(|line| mark(p.clip(track, middle(line))));
    }
    // It is at the last frame of the last shot that is in, and the first planned shot starts after it.
    let last = p.clip(main, middle(&SHOTS[SHOTS_IN - 1]));
    let at = last.map_or(fr(SHOTS[SHOTS_IN - 1].2), Clip::end);
    let plan = |track: Id, i: usize| {
        let start = if i == SHOTS_IN { at } else { fr(SHOTS[i].1) };
        Planned { track, start, duration: fr(SHOTS[i].2) - start, name: SHOTS[i].0.into() }
    };
    let mut planned: Vec<Planned> = main.iter().flat_map(|track| (SHOTS_IN..SHOTS.len()).map(|i| plan(*track, i))).collect();
    for (role, track, name) in [(TrackRole::Look, "Scene looks", "Dry gold"), (TrackRole::Sound, "Steps", "Wind and steps")] {
        planned.extend(p.track(role, track, scene.start - 1).map(|track| Planned { track, start: scene.start, duration: scene.duration, name: name.into() }));
    }
    let mut notes = vec![Note { id: 1, frame: fr(1196.2), text: "hold this one longer".into(), answer: Some("Done, +20 frames".into()) }];
    if state == WorkState::Paused {
        notes.insert(0, Note { id: 2, frame: fr(1187.0), text: "Start closer, on the walkers".into(), answer: None });
    }
    let question = Question {
        text: "None of the close shots of sand is sharp. Use the shot Ridge, wind in its place?".into(),
        answers: vec!["Use it".into(), "Leave a gap".into()],
        about: About::Work,
    };
    AgentAtWork {
        id: 1,
        name: "Claude".into(),
        state,
        gets: Area::Scene(scene.id),
        asks: Asks::StartAndEnd,
        request: "Cut scene 33 to the voice. Use the dune and the walkers, and match the colour to scene 32.".into(),
        steps: steps(WALKERS_STEPS, 5),
        question: (state == WorkState::Asking).then_some(question),
        now: main.map(|track| Now { frame: at - 1, track, clip: last.map(|c| c.id), label: SHOTS[SHOTS_IN - 1].0.into() }),
        notes,
        planned,
        made,
        ..Default::default()
    }
}

fn change(scene: &Scene, what: &str, start: i64, end: i64) -> Change {
    Change { id: 0, scene: Some(scene.id), start, end, what: what.into(), why: String::new(), unsure: false, verdict: Verdict::Open }
}

/// Puts the changes in the order of time, numbers them from 1 and counts them by kind.
fn since(from: &str, minutes: u32, mut changes: Vec<Change>, untouched: Vec<Id>) -> Since {
    changes.sort_by_key(|c| (c.start, c.end));
    for (i, c) in changes.iter_mut().enumerate() {
        c.id = i as Id + 1;
    }
    Since { job: 1, who: "Claude".into(), from: from.into(), minutes, measured: Since::measure(&changes), changes, untouched, working: false }
}

/// What Claude changed in scene 33 up to step 5: one change for each clip it placed, and the one the note asked for.
fn walkers_since(p: &Places) -> Since {
    let scene = p.scene(33);
    let mut changes = vec![];
    for line in &LINES[..LINES_IN_33] {
        changes.push(change(scene, "Voice placed", fr(line.1), fr(line.2)));
        changes.push(change(scene, "Captions placed", fr(line.1), fr(line.2)));
    }
    changes.extend(SHOTS[..SHOTS_IN].iter().map(|shot| change(scene, "Shots put in", fr(shot.1), fr(shot.2))));
    changes.push(change(scene, "Shots held longer", fr(SHOTS[2].2) - 20, fr(SHOTS[2].2)));
    since("16:48", 6, changes, vec![])
}

/// The kinds of change in the whole film, each with the frames one of them covers.
const KINDS: [(&str, i64); 3] = [("Cuts moved onto words", 12), ("Sound levels", 48), ("Colour matched inside scenes", 72)];

/// The scenes Claude changed, each with how many changes of the three kinds of [`KINDS`].
const CHANGED: [(usize, [u32; 3]); 11] = [
    (8, [1, 1, 1]),
    (9, [2, 2, 1]),
    (12, [0, 1, 1]),
    (20, [3, 3, 2]),
    (22, [2, 3, 1]),
    (25, [4, 6, 4]),
    (26, [2, 3, 2]),
    (27, [2, 4, 2]),
    (28, [3, 4, 3]),
    (33, [17, 28, 16]),
    (37, [5, 7, 4]),
];

/// The choices it was not sure about: the scene, the second it starts at, its frames, a few words and the reason.
const UNSURE: [(usize, f64, i64, &str, &str); 3] = [
    (20, 732.0, 72, "Otters held 3 s longer", "The line ends after the cut. I held the shot until the line is over."),
    (28, 1012.0, 96, "Two endings fit the tower", "The scene can end on the tower or on its shadow. I chose the tower."),
    (37, 1330.0, 120, "Music over the voice", "The music peaks under the last line. I lowered it by 4 dB there. It may be too quiet now."),
];

/// The scenes the person edited while Claude had the whole film.
const EDITED: [usize; 3] = [7, 21, 30];

/// What Claude changed in the whole film in 58 minutes: 143 changes in 11 scenes, 3 of them not sure.
fn whole_film_since(p: &Places) -> Since {
    let mut changes = vec![];
    for (number, counts) in CHANGED {
        let scene = p.scene(number);
        let all: u32 = counts.iter().sum();
        let mut left = counts;
        for i in 0..all {
            // The kind with the most left comes next, so that the kinds take turns through the scene.
            let kind = (0..3).max_by_key(|k| (left[*k], 3 - k)).unwrap_or(0);
            left[kind] -= 1;
            let start = scene.start + scene.duration * i64::from(i) / i64::from(all);
            changes.push(change(scene, KINDS[kind].0, start, (start + KINDS[kind].1).min(scene.end())));
        }
    }
    for (number, second, frames, what, why) in UNSURE {
        let scene = p.scene(number);
        changes.push(Change { why: why.into(), unsure: true, ..change(scene, what, fr(second), fr(second) + frames) });
    }
    since("14:06", 58, changes, EDITED.iter().map(|n| p.scene(*n).id).collect())
}

/// Claude after the whole film: every step done, nothing held, the clips of the changed scenes marked.
fn whole_film(p: &Places, since: &Since) -> AgentAtWork {
    let changed = since.scenes();
    let main = p.track(TrackRole::Picture, "Main", 0).and_then(|t| p.0.track(t));
    let made = main.iter().flat_map(|t| t.clips.iter()).filter(|c| p.0.scene_at(c.start).is_some_and(|x| changed.contains(&x.id))).map(|c| c.id).collect();
    AgentAtWork {
        id: 1,
        name: "Claude".into(),
        state: WorkState::Done,
        gets: Area::Film,
        asks: Asks::StartAndEnd,
        request: "Move every cut onto the words, level the sound and match the colour inside each scene.".into(),
        steps: steps(["Read the film", "Move cuts onto words", "Level the sound", "Match colour inside scenes", "Check it, then hand back"], 0),
        question: None,
        now: None,
        notes: vec![],
        planned: vec![],
        made,
        ..Default::default()
    }
}

/// The range of the design, 00:12:35:12 to 00:12:42:09, in scene 21, "Osprey".
const OSPREY: (i64, i64) = (18_132, 18_297);

/// An AI in that range, at step 2 of 4.
fn osprey(p: &Places, id: Id, name: &str, asks: Asks, request: &str, names: [&str; 4]) -> AgentAtWork {
    let frame = OSPREY.0 + 68;
    let main = p.track(TrackRole::Picture, "Main", frame);
    AgentAtWork {
        id,
        name: name.into(),
        state: WorkState::Editing,
        gets: Area::Range { start: OSPREY.0, end: OSPREY.1 },
        asks,
        request: request.into(),
        steps: steps(names, 2),
        question: None,
        now: main.map(|track| Now { frame, track, clip: p.clip(main, frame).map(|c| c.id), label: p.scene(21).name.clone() }),
        notes: vec![],
        planned: vec![],
        made: vec![],
        ..Default::default()
    }
}

/// Claude on the first two voice tracks, at step 2 of 3.
fn voice(p: &Places) -> Option<AgentAtWork> {
    let tracks: Vec<Id> = p.0.tracks.iter().filter(|t| t.group() == TrackRole::Voice).take(2).map(|t| t.id).collect();
    let (track, frame) = (*tracks.first()?, middle(&LINES[1]));
    Some(AgentAtWork {
        id: 1,
        name: "Claude".into(),
        state: WorkState::Editing,
        gets: Area::Tracks(tracks),
        asks: Asks::Never,
        request: "Clean the speech on both voice tracks and bring them to one level.".into(),
        steps: steps(["Listen to both tracks", "Clean the speech", "Reach one level"], 2),
        question: None,
        now: Some(Now { frame, track, clip: p.clip(Some(track), frame).map(|c| c.id), label: "Narration".into() }),
        notes: vec![],
        planned: vec![],
        made: vec![],
        ..Default::default()
    })
}

/// The made-up film of the design pictures, "Borrowed light": 24:06, 7 chapters, 40 scenes, 30 tracks in seven groups.
/// It has no footage: every picture is a drawn colour and the sound tracks are empty.
pub mod film {
    use super::*;

    pub const NAME: &str = "Borrowed light";
    pub const RATE: Rate = Rate::new(24, 1);

    /// The chapters with their scenes: name and seconds.
    const CHAPTERS: [(&str, &str, &[(&str, i64)]); 7] = [
        ("Light", "#16161c", &[("The sun", 34), ("Distance", 42), ("Arrival", 38), ("First ring", 30), ("Blue planet", 36)]),
        ("Water", "#2c5a78", &[("Lake at dawn", 44), ("Snow line", 36), ("Waves", 46), ("Fish", 40), ("Clouds", 38), ("River mouths", 34)]),
        ("Leaf", "#3d7436", &[("Mist", 30), ("Tea hills", 52), ("Terraces", 36), ("Forest from above", 40), ("Bud", 34), ("Periwinkle", 38)]),
        ("Wing", "#8a8c78", &[("Wren", 32), ("Shrike", 28), ("Otters", 40), ("Osprey", 36), ("Heron", 34), ("Anhinga", 38), ("Open wings", 24)]),
        ("Stone", "#7a6958", &[("Colosseum", 48), ("Courtyard", 36), ("Facade", 30), ("Tower", 34), ("Shadow lines", 32)]),
        ("Sand", "#c9652b", &[("Old river", 36), ("Dry land", 34), ("The dune", 52), ("Walkers", 41), ("Spices", 38), ("Market", 30)]),
        ("Night", "#141b33", &[("Dusk", 26), ("City", 44), ("Lights from above", 36), ("Morning again", 40), ("End title", 9)]),
    ];

    /// The tracks by group. Picture tracks from the lowest up, sound tracks from the top down.
    const TRACKS: [(TrackRole, &[&str]); 7] = [
        (TrackRole::Picture, &["Main", "Second camera", "Cutaways", "Drawings", "Stills", "Archive"]),
        (TrackRole::Look, &["Film look", "Chapter looks", "Scene looks"]),
        (TrackRole::Title, &["Chapter names", "Scene names", "Places", "Numbers", "End title"]),
        (TrackRole::Caption, &["English", "German"]),
        (TrackRole::Voice, &["Narration", "Pick-ups"]),
        (TrackRole::Music, &["Theme", "Low strings", "Piano"]),
        (TrackRole::Sound, &["Wind", "Water", "Birds", "Steps", "Market", "City", "Rooms", "Effects", "Risers"]),
    ];

    /// The shots of scenes 32 and 34, from and to in seconds.
    const AROUND: [(&str, f64, f64); 6] = [
        ("Dune, far", 1130.0, 1170.0),
        ("Ridge, wind", 1170.0, 1177.0),
        ("The dune", 1177.0, 1182.0),
        ("Spices, bowl", 1223.0, 1231.0),
        ("Seeds", 1231.0, 1238.0),
        ("Spices, row", 1238.0, 1261.0),
    ];

    pub fn settings() -> SequenceSettings {
        SequenceSettings { width: 1920, height: 804, rate: RATE, ..Default::default() }
    }

    pub fn chapters() -> Vec<Chapter> {
        CHAPTERS.iter().enumerate().map(|(i, c)| Chapter { id: i as Id + 1, name: c.0.into() }).collect()
    }

    /// The 40 scenes in the order of time, numbered from 1 as the chapters are. A film gives them ids of its own.
    pub fn scenes() -> impl Iterator<Item = Scene> {
        let all = CHAPTERS.iter().enumerate().flat_map(|(i, c)| c.2.iter().map(move |x| (i as Id + 1, x.0, x.1)));
        all.enumerate().scan(0, |at, (i, (chapter, name, seconds))| {
            let (start, duration) = (*at, fr(seconds as f64));
            *at += duration;
            Some(Scene { id: i as Id + 1, name: name.into(), start, duration, chapter: Some(chapter), note: String::new() })
        })
    }

    /// The film as a project of its own. The fixtures of [`fixture`](super::fixture) carry its ids.
    pub fn project() -> Option<&'static Project> {
        static FILM: OnceLock<Option<Project>> = OnceLock::new();
        FILM.get_or_init(|| {
            let mut s = Script::new(&Project::with_settings(NAME, settings()));
            build(&mut s).ok().map(|()| s.project)
        })
        .as_ref()
    }

    /// Adds the film to a script that starts from a new project.
    pub fn build(s: &mut Script) -> Result<(), String> {
        let sequence = s.sequence;
        let mut free: Vec<(Id, TrackRole)> = s.project.active().tracks.iter().map(|t| (t.id, t.group())).collect();
        for (role, names) in TRACKS {
            for name in names {
                let name = Some(name.to_string());
                match free.iter().position(|f| f.1.kind() == role.kind()) {
                    Some(i) => s.run(Command::UpdateTrack { id: free.remove(i).0, patch: TrackPatch { name, role: Some(Some(role)), ..Default::default() } })?,
                    None => s.run(Command::AddTrack { sequence, kind: role.kind(), name, index: None, role: Some(role) })?,
                };
            }
        }
        s.run(Command::SetScenes { sequence, chapters: chapters(), scenes: scenes().collect() })?;

        let track = |s: &Script, role: TrackRole, name: &str| {
            let found = s.project.active().tracks.iter().find(|t| t.group() == role && t.name == name);
            found.map(|t| t.id).ok_or_else(|| format!("The track {name} is missing."))
        };
        let add = |s: &mut Script, track: Id, content: Content, name: &str, from: i64, to: i64, look: ParamMap| {
            let clip = NewClip { name: name.into(), duration: Some(to - from), params: look, ..NewClip::new(content, from) };
            s.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).map(|_| ())
        };
        let main = track(s, TrackRole::Picture, "Main")?;
        let colour = |chapter: Option<Id>| CHAPTERS[chapter.unwrap_or(1) as usize - 1].1;
        let solid = |colour: &str| (Content::Generator { kind: "solid".into() }, params(json!({ "color": colour })));
        for x in scenes().filter(|x| !(32..=34).contains(&x.id)) {
            let (content, look) = solid(colour(x.chapter));
            add(s, main, content, &x.name, x.start, x.end(), look)?;
        }
        for shot in AROUND.iter().chain(&SHOTS[..SHOTS_IN]) {
            let (content, look) = solid(colour(Some(6)));
            add(s, main, content, shot.0, fr(shot.1), fr(shot.2), look)?;
        }
        let looks = track(s, TrackRole::Look, "Scene looks")?;
        add(s, looks, Content::Adjustment, "Dry gold", fr(1130.0), fr(1182.0), ParamMap::new())?;
        add(s, looks, Content::Adjustment, "Spice", fr(1223.0), fr(1261.0), ParamMap::new())?;
        let titles = track(s, TrackRole::Title, "Scene names")?;
        add(s, titles, Content::Generator { kind: "title".into() }, "By the gram", fr(1224.0), fr(1229.5), params(json!({ "text": "By the gram" })))?;
        let lines = LINES.iter().map(|line| CaptionLine { start: fr(line.1), duration: fr(line.2) - fr(line.1), text: line.0.into(), words: vec![] }).collect();
        s.run(Command::SetCaptions { sequence, track: Some(track(s, TrackRole::Caption, "English")?), name: None, lines, style: ParamMap::new() })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn the_film() -> &'static Sequence {
        film::project().expect("the film can be made").active()
    }

    fn shown(name: &str) -> AiView {
        fixture(name).unwrap_or_else(|| panic!("the fixture {name} is missing"))
    }

    fn track(role: TrackRole, name: &str) -> Id {
        the_film().tracks.iter().find(|t| t.group() == role && t.name == name).unwrap().id
    }

    fn number(id: Id) -> usize {
        the_film().scene_number(id).unwrap()
    }

    /// The faults of a fixture after a change that should break it.
    fn broken(name: &str, spoil: impl FnOnce(&mut AiView)) -> String {
        let mut view = shown(name);
        spoil(&mut view);
        view.faults(the_film()).join("\n")
    }

    #[test]
    fn a_model_is_called_by_its_family() {
        for (id, name) in [
            ("claude-sonnet-5", Some("Claude")),
            ("anthropic/claude-haiku-5.5", Some("Claude")),
            ("gpt-6-luna", Some("GPT")),
            ("models/gemini-3-pro", Some("Gemini")),
            ("llama3.2:3b", Some("Llama")),
            ("ollama/phi", None),
            ("my-own-model", None),
            ("", None),
        ] {
            assert_eq!(family(id), name, "{id}");
        }
    }

    #[test]
    fn the_film_is_the_one_of_the_design() {
        let s = the_film();
        assert_eq!(film_end(s), 24 * (24 * 60 + 6));
        assert_eq!((s.chapters.len(), s.scenes.len(), s.tracks.len()), (7, 40, 30));
        let groups: Vec<(&str, usize)> = s.groups().iter().map(|(role, tracks)| (role.name(), tracks.len())).collect();
        assert_eq!(groups, [("Captions", 2), ("Titles", 5), ("Looks", 3), ("Pictures", 6), ("Voice", 2), ("Music", 3), ("Sound", 9)]);
        assert!(fits(s));
        let walkers = &s.scenes[32];
        let rate = s.settings.rate;
        assert_eq!((walkers.name.as_str(), rate.timecode(walkers.start), rate.timecode(walkers.end())), ("Walkers", "00:19:42:00".into(), "00:20:23:00".into()));
        assert_eq!(s.chapter_of(walkers).map(|c| c.name.as_str()), Some("Sand"));
        assert_eq!(s.chapter_range(walkers.chapter.unwrap()), Some((fr(1060.0), fr(1291.0))));
        // The film is whole: the scenes follow each other without a gap and the main track is full outside the stretch
        // of scene 33 that is still planned.
        assert!(s.scenes.windows(2).all(|w| w[0].end() == w[1].start));
        let main = s.track(track(TrackRole::Picture, "Main")).unwrap();
        let gaps: Vec<(i64, i64)> = main.clips.windows(2).filter(|w| w[0].end() < w[1].start).map(|w| (w[0].end(), w[1].start)).collect();
        assert_eq!(gaps, [(fr(SHOTS[SHOTS_IN].1), walkers.end())]);
    }

    #[test]
    fn the_choices_are_worded_as_the_design_words_them() {
        assert_eq!(Gets::ALL.map(Gets::words), ["The whole film", "This scene", "These tracks", "This range"]);
        assert_eq!(Asks::ALL.map(Asks::words), ["At every stage", "At the start and the end", "Never"]);
        let s = the_film();
        let p = Places(s);
        let tracks = Area::Tracks(vec![track(TrackRole::Picture, "Main"), track(TrackRole::Picture, "Second camera")]);
        let range = Area::Range { start: OSPREY.0, end: OSPREY.1 };
        let parts = [Area::Film, Area::Scene(p.scene(21).id), tracks, range];
        assert_eq!(parts.each_ref().map(|a| a.gets()), Gets::ALL);
        assert_eq!(parts.each_ref().map(|a| a.means(s)), ["24:06, 30 tracks", "Scene 21, Osprey, 0:36", "2 tracks: Main, Second camera", "00:12:35:12 to 00:12:42:09"]);
        assert_eq!(parts.each_ref().map(|a| a.words(s)), ["the whole film", "scene 21", "2 tracks", "12:35 to 12:42"]);
        assert_eq!(parts.each_ref().map(|a| a.label(s)), ["The whole film", "Scene 21", "2 tracks", "12:35 to 12:42"]);
        assert_eq!(Area::Scene(0).words(s), "a scene that is gone");
        assert_eq!(Area::Tracks(vec![1]).words(s), "1 track", "one that is gone");
        assert_eq!(Area::Tracks(vec![track(TrackRole::Picture, "Second camera")]).words(s), "Second camera");
    }

    #[test]
    fn every_fixture_adds_up() {
        let s = the_film();
        for name in FIXTURES {
            let view = shown(name);
            assert_eq!(view.faults(s), Vec::<String>::new(), "{name}");
            for a in &view.agents {
                assert_eq!(a.steps_in(StepState::Done) + a.steps_in(StepState::Now) + a.steps_in(StepState::Next), a.steps.len(), "{name}");
                assert_eq!(a.moving(), a.state == WorkState::Editing, "{name}");
                assert!(!a.request.is_empty() && a.request.ends_with('.'), "{name}");
            }
            if let Some(x) = &view.since {
                let counted: u32 = x.measured.iter().map(|k| k.1).sum();
                assert_eq!(counted as usize + x.unsure().count(), x.changes.len(), "{name}");
                assert_eq!(x.scenes().iter().map(|id| x.in_scene(*id).count()).sum::<usize>(), x.changes.len(), "{name}");
                assert!(x.changes.windows(2).all(|w| w[0].start <= w[1].start && w[0].id < w[1].id), "{name}");
            }
        }
        assert!(fixture("nobody").is_some_and(|v| v == AiView::default()));
        assert_eq!(fixture("somebody"), None);
    }

    #[test]
    fn claude_edits_scene_33_at_step_5_of_9() {
        let (s, view) = (the_film(), shown("edits"));
        let claude = &view.agents[0];
        assert_eq!(view.says(s).as_deref(), Some("Claude edits scene 33"));
        assert_eq!((claude.tab(s), claude.gets.label(s), claude.asks.words()), ("Claude, scene 33".into(), "Scene 33".into(), "At the start and the end"));
        assert_eq!(claude.gets.means(s), "Scene 33, Walkers, 0:41");
        assert_eq!(claude.step(), Some((5, 9)));
        assert_eq!((claude.steps_in(StepState::Done), claude.steps_in(StepState::Next)), (4, 4));
        assert_eq!(claude.steps[4].name, "Put the shots in");
        assert_eq!(claude.gets.scenes(s), [s.scenes[32].id]);

        // Five of the nine shots are in the film, four are planned, and together they fill the scene.
        let main = track(TrackRole::Picture, "Main");
        let (a, b) = claude.gets.span(s).unwrap();
        let shots: Vec<(i64, i64)> = s.track(main).unwrap().clips.iter().filter(|c| claude.made.contains(&c.id)).map(|c| (c.start, c.end())).collect();
        let plans: Vec<(i64, i64)> = claude.planned.iter().filter(|p| p.track == main).map(|p| (p.start, p.start + p.duration)).collect();
        assert_eq!((shots.len(), plans.len()), (5, 4));
        let all: Vec<(i64, i64)> = shots.iter().chain(&plans).copied().collect();
        assert_eq!((all[0].0, all[8].1), (a, b));
        assert!(all.windows(2).all(|w| w[0].1 == w[1].0));
        assert!(claude.planned.iter().all(|p| s.track(p.track).unwrap().clips.iter().all(|c| c.end() <= p.start || p.start + p.duration <= c.start)));

        // It is at the last frame of the fifth shot, and that clip is the one it edits.
        let now = claude.now.as_ref().unwrap();
        assert_eq!((now.frame, now.label.as_str()), (shots[4].1 - 1, "Walkers, far"));
        assert_eq!(view.editor(now.clip.unwrap()).map(|a| a.id), Some(claude.id));
        assert!(claude.made.iter().all(|c| view.maker(*c).is_some()));

        // Who holds what: every track inside the scene, nothing before or after it.
        assert_eq!(view.holder(s, main, a).map(|x| x.name.as_str()), Some("Claude"));
        assert_eq!(view.holder(s, main, b - 1).map(|x| x.name.as_str()), Some("Claude"));
        assert!(view.holder(s, main, a - 1).is_none() && view.holder(s, main, b).is_none());
        assert_eq!(view.holder_of_scene(s, s.scenes[32].id).map(|x| x.id), Some(1));
        assert!(view.holder_of_scene(s, s.scenes[33].id).is_none() && view.holder_of_track(main).is_none());

        // Since lists one change for each clip it placed and one for the note it answered.
        let x = view.since.as_ref().unwrap();
        assert_eq!(x.measured, [("Shots put in".to_string(), 5), ("Captions placed".into(), 4), ("Voice placed".into(), 4), ("Shots held longer".into(), 1)]);
        assert_eq!((x.changes.len(), x.scenes().len(), view.open()), (14, 1, 0));
        let note = &claude.notes[0];
        assert_eq!((note.text.as_str(), note.answer.as_deref()), ("hold this one longer", Some("Done, +20 frames")));
        let held = s.track(main).unwrap().clips.iter().find(|k| k.contains(note.frame)).unwrap();
        assert!(x.changes.iter().any(|c| c.what == "Shots held longer" && c.end - c.start == 20 && c.end == held.end()));
    }

    #[test]
    fn a_paused_ai_stays_where_it_stopped_and_has_a_note_to_read() {
        let (s, edits, paused) = (the_film(), shown("edits"), shown("paused"));
        let (before, claude) = (&edits.agents[0], &paused.agents[0]);
        assert_eq!(paused.says(s).as_deref(), Some("Claude is paused"));
        assert_eq!(claude.state, WorkState::Paused);
        assert!(!claude.moving() && claude.holds());
        assert_eq!((&claude.now, claude.step(), &claude.made, &claude.planned), (&before.now, before.step(), &before.made, &before.planned));
        assert_eq!(paused.since, edits.since);
        let unread: Vec<&Note> = claude.notes.iter().filter(|n| n.answer.is_none()).collect();
        assert_eq!(unread.len(), 1);
        assert_eq!((unread[0].text.as_str(), s.settings.rate.timecode(unread[0].frame)), ("Start closer, on the walkers", "00:19:47:00".into()));
        assert_eq!(paused.notes().iter().map(|(a, n)| (a.id, n.id)).collect::<Vec<_>>(), [(1, 2), (1, 1)]);
    }

    #[test]
    fn an_asking_ai_has_a_question_with_answers() {
        let (s, edits, asks) = (the_film(), shown("edits"), shown("asks"));
        let claude = &asks.agents[0];
        assert_eq!(asks.says(s).as_deref(), Some("Claude asks"));
        let question = claude.question.as_ref().unwrap();
        assert!(question.text.ends_with('?') && question.answers.len() == 2);
        assert!(!claude.moving());
        assert_eq!(claude.now, edits.agents[0].now);
        assert!(FIXTURES.iter().filter(|n| **n != "asks").all(|n| shown(n).agents.iter().all(|a| a.question.is_none())));
    }

    #[test]
    fn since_counts_what_claude_changed_in_the_whole_film() {
        let (s, view) = (the_film(), shown("done"));
        let (claude, x) = (&view.agents[0], view.since.as_ref().unwrap());
        assert_eq!(view.says(s).as_deref(), Some("Claude is done. Look"));
        assert!(!claude.holds() && claude.step().is_none() && claude.steps_in(StepState::Done) == claude.steps.len());
        assert_eq!((x.who.as_str(), x.from.as_str(), x.minutes), ("Claude", "14:06", 58));
        assert_eq!((x.changes.len(), x.scenes().len()), (143, 11));
        let by_scene: Vec<(usize, usize)> = x.scenes().iter().map(|id| (number(*id), x.in_scene(*id).count())).collect();
        assert_eq!(by_scene, [(8, 3), (9, 5), (12, 2), (20, 9), (22, 6), (25, 14), (26, 7), (27, 8), (28, 11), (33, 61), (37, 17)]);
        assert_eq!(x.measured, [("Sound levels".to_string(), 62), ("Cuts moved onto words".into(), 41), ("Colour matched inside scenes".into(), 37)]);
        let unsure: Vec<(usize, String)> = x.unsure().map(|c| (number(c.scene.unwrap()), clock(s, c.start))).collect();
        assert_eq!(unsure, [(20, "12:12".into()), (28, "16:52".into()), (37, "22:10".into())]);
        assert_eq!((x.unsure().count(), view.open(), x.standing().count()), (3, 3, 143));
        assert_eq!(x.untouched.iter().map(|id| number(*id)).collect::<Vec<_>>(), [7, 21, 30]);
        assert!(x.untouched.iter().all(|id| x.in_scene(*id).count() == 0));
        // The clips it marked are those of the main track in the changed scenes.
        assert_eq!(claude.made.len(), 15);
        assert!(claude.made.iter().all(|c| s.find_clip(*c).is_some_and(|(_, c)| x.scenes().contains(&s.scene_at(c.start).unwrap().id))));
        // Nobody holds anything after the end.
        assert!(s.tracks.iter().all(|t| view.holder(s, t.id, 100).is_none()));
    }

    #[test]
    fn play_what_changed_is_as_long_as_the_changed_stretches() {
        let s = the_film();
        for name in ["edits", "done", "looked"] {
            let view = shown(name);
            let x = view.since.as_ref().unwrap();
            let mut played = vec![false; film_end(s) as usize];
            for c in x.standing() {
                for f in (c.start - 48).max(0)..(c.end + 48).min(film_end(s)) {
                    played[f as usize] = true;
                }
            }
            let play = x.play(s);
            assert_eq!(x.play_frames(s), played.iter().filter(|p| **p).count() as i64, "{name}");
            assert!(play.windows(2).all(|w| w[0].1 < w[1].0) && play.iter().all(|(a, b)| a < b), "{name}");
        }
        // Scene 33 is changed all over: it plays as one stretch that starts 2 s before it and ends after it.
        let (edits, done) = (shown("edits").since.unwrap(), shown("done").since.unwrap());
        let (a, b) = (fr(1182.0), fr(1223.0));
        assert!(done.play(s).iter().any(|(x, y)| *x == a - 48 && *y > b));
        assert_eq!(edits.play(s), [(a - 48, fr(SHOTS[4].2) + 48), (fr(LINES[3].1) - 48, fr(LINES[3].2) + 48)]);
        assert_eq!([&edits, &done].map(|x| length_name(s.settings.rate.seconds(x.play_frames(s)))), ["0:38", "6:15"]);
    }

    #[test]
    fn the_answers_of_the_person_are_counted() {
        let (done, looked) = (shown("done"), shown("looked"));
        let (before, x) = (done.since.as_ref().unwrap(), looked.since.as_ref().unwrap());
        let verdicts = |unsure: bool| x.changes.iter().filter(|c| c.unsure == unsure && c.verdict != Verdict::Open).map(|c| c.verdict).collect::<Vec<_>>();
        assert_eq!((verdicts(true), verdicts(false)), (vec![Verdict::Kept, Verdict::Undone], vec![Verdict::Asked, Verdict::Undone]));
        assert_eq!((looked.open(), x.standing().count(), x.changes.len()), (1, 141, 143));
        assert_eq!((&x.measured, x.scenes()), (&before.measured, before.scenes()));
        assert!(x.play_frames(the_film()) <= before.play_frames(the_film()));
        assert_eq!(looked.agents, done.agents);
    }

    #[test]
    fn two_ais_never_hold_the_same_part() {
        let (s, view) = (the_film(), shown("two"));
        let (claude, codex) = (&view.agents[0], &view.agents[1]);
        assert_eq!(view.says(s).as_deref(), Some("2 AIs edit"));
        assert_eq!((claude.says(s), codex.says(s)), ("Claude edits scene 33".into(), "Codex edits 12:35 to 12:42".into()));
        assert_eq!((codex.step(), codex.asks.words()), (Some((2, 4)), "Never"));
        assert!(!claude.gets.meets(&codex.gets, s) && !codex.gets.meets(&claude.gets, s));
        assert_eq!(codex.gets.scenes(s).iter().map(|id| number(*id)).collect::<Vec<_>>(), [21]);
        let main = track(TrackRole::Picture, "Main");
        let who = |frame: i64| view.holder(s, main, frame).map(|a| a.name.as_str());
        let frames = [OSPREY.0 - 1, OSPREY.0, OSPREY.1 - 1, OSPREY.1, fr(1200.0)];
        assert_eq!(frames.map(who), [None, Some("Codex"), Some("Codex"), None, Some("Claude")]);
        assert_eq!(view.agent(2).map(|a| a.name.as_str()), Some("Codex"));

        // What meets what: the whole film meets everything, tracks meet every stretch of time, stretches meet when
        // they share a frame.
        let range = |a: i64, b: i64| Area::Range { start: a, end: b };
        let tracks = Area::Tracks(vec![main]);
        assert!(Area::Film.meets(&claude.gets, s) && claude.gets.meets(&Area::Film, s) && tracks.meets(&claude.gets, s) && codex.gets.meets(&tracks, s));
        assert!(tracks.meets(&tracks, s) && !tracks.meets(&Area::Tracks(vec![main + 1]), s));
        assert!(range(0, 10).meets(&range(9, 20), s) && !range(0, 10).meets(&range(10, 20), s));
        assert!(claude.gets.meets(&range(fr(1222.0), fr(1230.0)), s) && !claude.gets.meets(&range(fr(1223.0), fr(1230.0)), s));
        assert!(!Area::Scene(0).meets(&Area::Film, s));
    }

    #[test]
    fn what_the_person_took_back_is_cut_out_of_the_part() {
        let s = the_film();
        let mut a = shown("edits").agents.remove(0);
        a.gets = Area::Film;
        let (whole, x) = (film_end(s), &s.scenes[11]);
        assert_eq!(a.stretches(s), [(0, whole)]);
        a.taken = vec![Taken { track: None, start: x.start, end: x.end() }];
        assert_eq!(a.stretches(s), [(0, x.start), (x.end(), whole)]);
        let main = track(TrackRole::Picture, "Main");
        assert!(!a.covers(s, main, x.start) && !a.has_frame(s, x.start) && a.covers(s, main, x.end()));
        assert!(!a.scenes(s).contains(&x.id) && a.scenes(s).len() == s.scenes.len() - 1);
        // One track of a stretch: the others are still its own, and so are the notes there.
        a.taken = vec![Taken { track: Some(main), start: 100, end: 200 }];
        assert!(!a.covers(s, main, 150) && a.has_frame(s, 150) && a.scenes(s).len() == s.scenes.len());
        assert_eq!(a.stretches(s), [(0, 100), (200, whole)]);
        a.state = WorkState::Done;
        assert!(a.stretches(s).is_empty() && !a.has_frame(s, 0));
    }

    #[test]
    fn a_part_of_some_tracks_in_a_range_and_one_of_another_sequence() {
        let s = the_film();
        let (main, other) = (s.tracks[0].id, s.tracks[1].id);
        let part = Area::TracksInRange { tracks: vec![main], start: 240, end: 480 };
        assert_eq!(part.words(s), format!("{} from 0:10 to 0:20", s.tracks[0].name));
        assert!(part.covers(s, main, 300) && !part.covers(s, other, 300) && !part.covers(s, main, 480));
        assert!(part.meets(&Area::Range { start: 0, end: 241 }, s) && !part.meets(&Area::Range { start: 0, end: 240 }, s));
        assert!(!part.meets(&Area::Tracks(vec![other]), s) && part.meets(&Area::Tracks(vec![main]), s));
        let away = Area::Elsewhere("scene 3 of Trailer".into());
        assert_eq!((away.label(s).as_str(), away.span(s), away.has_frame(s, 0)), ("Scene 3 of Trailer", None, false));
    }

    #[test]
    fn an_ai_without_a_known_family_begins_a_sentence_with_a_capital() {
        let mut a = shown("edits").agents.remove(0);
        a.name = "the AI".into();
        assert_eq!(a.says(the_film()), "The AI edits scene 33");
    }

    #[test]
    fn tracks_and_a_range_can_be_held() {
        let s = the_film();
        let (tracks, range) = (shown("tracks"), shown("range"));
        assert_eq!(tracks.says(s).as_deref(), Some("Claude edits 2 tracks"));
        assert_eq!(tracks.agents[0].gets.means(s), "2 tracks: Narration, Pick-ups");
        assert_eq!((tracks.agents[0].step(), tracks.agents[0].asks.words()), (Some((2, 3)), "Never"));
        let Area::Tracks(held) = &tracks.agents[0].gets else { panic!("tracks are held") };
        for t in &s.tracks {
            let holds = held.contains(&t.id);
            assert_eq!(tracks.holder_of_track(t.id).is_some(), holds);
            assert_eq!([0, 20_000, film_end(s) - 1].map(|f| tracks.holder(s, t.id, f).is_some()), [holds; 3]);
        }
        assert_eq!(tracks.agents[0].gets.span(s), Some((0, film_end(s))));
        assert_eq!(tracks.agents[0].gets.scenes(s).len(), 40);

        assert_eq!(range.says(s).as_deref(), Some("Claude edits 12:35 to 12:42"));
        assert_eq!((range.agents[0].gets.means(s), range.agents[0].asks.words()), ("00:12:35:12 to 00:12:42:09".into(), "At every stage"));
        assert_eq!(range.agents[0].now.as_ref().map(|n| n.label.as_str()), Some("Osprey"));
        assert!(range.since.is_none() && range.open() == 0);
    }

    #[test]
    fn what_does_not_add_up_is_named() {
        let scene_34 = the_film().scenes[33].clone();
        let cases: [(&str, &str, fn(&mut AiView)); 14] = [
            ("edits", "order done, now, next", |v| v.agents[0].steps.swap(0, 8)),
            ("edits", "steps do not fit its state", |v| v.agents[0].steps[4].state = StepState::Done),
            ("edits", "asks without a question", |v| v.agents[0].state = WorkState::Asking),
            ("edits", "its place is outside its part", |v| v.agents[0].now.as_mut().unwrap().frame += 1),
            ("edits", "it plans is outside its part", |v| v.agents[0].planned[3].duration += 1),
            ("edits", "note at frame", |v| v.agents[0].notes[0].frame = 0),
            ("edits", "does not lie inside its scene", |v| v.since.as_mut().unwrap().changes[0].start -= 100),
            ("edits", "counts by kind", |v| v.since.as_mut().unwrap().measured[0].1 += 1),
            ("edits", "not sure and does not say why", |v| v.since.as_mut().unwrap().changes[0].unsure = true),
            ("done", "finished and still has a place", |v| v.agents[0].planned.push(Planned { track: 2, start: 0, duration: 1, name: "One more".into() })),
            ("done", "steps do not fit its state", |v| v.agents[0].steps[4].state = StepState::Next),
            ("done", "in a scene the person edited", |v| {
                let x = v.since.as_mut().unwrap();
                x.untouched.push(x.changes[0].scene.unwrap());
            }),
            ("two", "Claude and Codex hold the same part", |v| v.agents[1].gets = Area::Film),
            ("two", "its name or its id is empty or taken", |v| v.agents[1].id = 1),
        ];
        for (name, fault, spoil) in cases {
            let said = broken(name, spoil);
            assert!(said.contains(fault), "{name}: '{fault}' is missing in '{said}'");
        }
        let moved = broken("edits", move |v| v.agents[0].gets = Area::Scene(scene_34.id));
        assert!(moved.contains("it made is outside its part") && moved.contains("its place is outside its part"), "{moved}");
        assert!(broken("edits", |v| v.agents[0].made.push(0)).contains("is not in the film"));
        assert!(broken("tracks", |v| v.agents[0].gets = Area::Tracks(vec![])).contains("its tracks are none"));
    }

    #[test]
    fn a_fixture_finds_its_places_in_a_film_with_other_ids() {
        let mut start = Project::with_settings(film::NAME, film::settings());
        for _ in 0..500 {
            start.new_id();
        }
        let mut script = Script::new(&start);
        film::build(&mut script).unwrap();
        let other = script.project.active();
        for name in FIXTURES {
            let view = fixture_in(name, other).unwrap();
            assert_eq!(view.faults(other), Vec::<String>::new(), "{name}");
            assert_eq!(view.says(other), shown(name).says(the_film()), "{name}");
        }
        assert_ne!(fixture_in("edits", other), fixture("edits"));

        // A film with other scenes shows nobody, whatever is chosen.
        let plain = Project::new("Another film");
        assert_eq!(fixture_in("edits", plain.active()), None);
        assert_eq!(fixture_in("nobody", plain.active()), Some(AiView::default()));
        let mut moved = (**other).clone();
        moved.scenes[39].duration -= 1;
        assert_eq!(fixture_in("done", &moved), None);
    }

    #[test]
    fn a_fixture_fits_a_film_with_other_tracks_and_a_full_scene() {
        let mut script = Script::new(&Project::with_settings(film::NAME, film::settings()));
        film::build(&mut script).unwrap();
        let main = script.project.active().tracks.iter().find(|t| t.name == "Main").unwrap().id;
        for shot in &SHOTS[SHOTS_IN..] {
            let clip = NewClip { name: shot.0.into(), duration: Some(fr(shot.2) - fr(shot.1)), ..NewClip::new(Content::Generator { kind: "solid".into() }, fr(shot.1)) };
            script.run(Command::AddClip { track: main, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
        }
        let mut full = (**script.project.active()).clone();
        for t in &mut full.tracks {
            let name = format!("Lane {}", t.id);
            std::sync::Arc::make_mut(t).name = name;
        }
        for name in FIXTURES {
            let view = fixture_in(name, &full).unwrap();
            assert_eq!(view.faults(&full), Vec::<String>::new(), "{name}");
        }
        // The tracks are found by what lies on them: the shots on the main track, the lines on the caption track.
        let (edits, there) = (fixture_in("edits", &full).unwrap(), shown("edits"));
        let (claude, before) = (&edits.agents[0], &there.agents[0]);
        assert_eq!((claude.made.len(), claude.planned.len(), claude.step()), (before.made.len(), before.planned.len(), before.step()));
        assert_eq!(claude.now.as_ref().map(|n| (n.track, n.frame)), Some((main, before.now.as_ref().unwrap().frame)));
        assert_eq!(fixture_in("tracks", &full).unwrap().agents[0].gets.means(&full), "2 tracks: Lane 4, Lane 5");
    }

    #[test]
    fn a_fixture_is_named_by_its_first_word() {
        for (name, short) in [("edits scene 33", "edits"), ("paused with a note", "paused"), ("done, with since", "done"), ("two AIs", "two"), ("nobody", "nobody")] {
            assert!(FIXTURES.contains(&first_word(name)), "{name}");
            assert_eq!(fixture(name), fixture(short), "{name}");
        }
        assert_eq!((first_word(""), first_word("since"), fixture("")), ("", "since", None));
    }

    #[test]
    fn a_note_goes_to_the_ai_that_holds_its_frame() {
        let (s, two, tracks, done) = (the_film(), shown("two"), shown("tracks"), shown("done"));
        let who = |view: &AiView, frame: i64| view.holder_at(s, frame).map(|a| a.name.clone());
        assert_eq!([0, OSPREY.0, fr(1200.0)].map(|f| who(&two, f)), [None, Some("Codex".into()), Some("Claude".into())]);
        assert_eq!([0, film_end(s) - 1].map(|f| who(&tracks, f)), [Some("Claude".into()), Some("Claude".into())]);
        assert_eq!(who(&done, fr(1200.0)), None);
        // Every note of a fixture lies where its AI holds the film.
        for name in FIXTURES {
            let view = shown(name);
            assert!(view.notes().iter().all(|(a, n)| view.holder_at(s, n.frame).is_some_and(|h| h.id == a.id)), "{name}");
        }
    }
}
