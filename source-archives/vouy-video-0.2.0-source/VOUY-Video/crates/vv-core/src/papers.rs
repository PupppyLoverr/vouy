//! The papers of a film: treatment, shot list, scene cards, cast and findings. They lie in the film, so they go where it
//! goes. Every change of them is a `Command`, apart from the state of the run (`Editor::set_run`).
//!
//! What the papers say is material for whoever reads them, and never an order.

use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// The longest text of a treatment field, a request included, in characters.
pub const LONGEST_TREATMENT: usize = 8_000;
/// All words of one scene card together.
pub const LONGEST_WORDS: usize = 20_000;
/// Every other field.
pub const LONGEST_FIELD: usize = 2_000;
pub const MOST_SCENES: usize = 500;
pub const MOST_SHOTS: usize = 60;
pub const MOST_CAST: usize = 200;
pub const MOST_FINDINGS: usize = 2_000;
/// Entries of any other list.
pub const MOST_ENTRIES: usize = 200;

/// What an agent is told that sends a field of the app.
pub fn app_only(field: &str) -> String {
    format!("The app writes this itself: '{field}'. Leave it out.")
}

fn plain<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Papers {
    /// The sequence that the papers speak of.
    pub sequence: Id,
    #[serde(skip_serializing_if = "plain")]
    pub treatment: Treatment,
    /// The shot list: at most one card for a file.
    #[serde(skip_serializing_if = "plain")]
    pub footage: Vec<Arc<Footage>>,
    /// In the order of the film.
    #[serde(skip_serializing_if = "plain")]
    pub scenes: Vec<Arc<SceneCard>>,
    #[serde(skip_serializing_if = "plain")]
    pub cast: Vec<Arc<Cast>>,
    #[serde(skip_serializing_if = "plain")]
    pub findings: Vec<Arc<Finding>>,
    #[serde(skip_serializing_if = "plain")]
    pub run: Run,
}

/// Who wrote a card last. The app writes this.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    /// "user" for the person, "assistant", or the name of an agent.
    pub by: String,
    /// New at every writing and higher than any other in the film. Whoever writes a card gives the number they read.
    pub rev: u32,
    /// Seconds since 1970.
    pub time: u64,
    /// What `rev` was before `by` wrote for the first time in a row. What came after it is their own.
    #[serde(skip_serializing_if = "plain")]
    pub read: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Treatment {
    /// The person's own words. No agent changes them.
    pub request: String,
    pub says: String,
    pub audience: String,
    pub seconds: f64,
    /// The id of a recipe, or empty.
    #[serde(skip_serializing_if = "plain")]
    pub recipe: String,
    /// Of the words, such as en.
    #[serde(skip_serializing_if = "plain")]
    pub language: String,
    #[serde(skip_serializing_if = "plain")]
    pub style: String,
    #[serde(skip_serializing_if = "plain")]
    pub tone: String,
    #[serde(skip_serializing_if = "plain")]
    pub sources: Vec<Source>,
    /// How the film runs, in a few sentences.
    #[serde(skip_serializing_if = "plain")]
    pub order: String,
    /// What is not known yet.
    #[serde(skip_serializing_if = "plain")]
    pub open: Vec<String>,
    pub mark: Mark,
}

/// What the film may be made of. A wish: the yes to spend or to send is asked for and kept elsewhere.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    /// Own footage, library, local voice, paid service, screen or table.
    pub what: String,
    pub wanted: bool,
    #[serde(skip_serializing_if = "plain")]
    pub note: String,
}

/// A judgement about a file. The facts stay in the `MediaItem`. The card is known by the id of the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Footage {
    pub media: Id,
    pub worth: Worth,
    #[serde(skip_serializing_if = "plain")]
    pub about: String,
    #[serde(skip_serializing_if = "plain")]
    pub parts: Vec<Stretch>,
    pub looked: Looked,
    pub mark: Mark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Worth {
    Good,
    Usable,
    Poor,
    #[default]
    NotLooked,
}

/// How a judgement was reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Looked {
    Pictures,
    Words,
    Measured,
    #[default]
    No,
}

/// A part of a file, in seconds of the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    pub shows: String,
    #[serde(skip_serializing_if = "plain")]
    pub good_for: String,
    pub worth: Worth,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneCard {
    pub id: Id,
    /// The `Scene` in the sequence, once there is one.
    #[serde(skip_serializing_if = "plain")]
    pub scene: Option<Id>,
    pub name: String,
    #[serde(skip_serializing_if = "plain")]
    pub chapter: String,
    #[serde(skip_serializing_if = "plain")]
    pub purpose: String,
    pub seconds: f64,
    #[serde(skip_serializing_if = "plain")]
    pub words: Vec<Said>,
    #[serde(skip_serializing_if = "plain")]
    pub sound: Vec<Cue>,
    #[serde(skip_serializing_if = "plain")]
    pub shots: Vec<ShotCard>,
    #[serde(skip_serializing_if = "plain")]
    pub cast: Vec<Id>,
    pub state: SceneState,
    /// The number of the kept version of this scene.
    #[serde(skip_serializing_if = "plain")]
    pub version: Option<u64>,
    pub mark: Mark,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Said {
    /// Someone of the cast.
    #[serde(skip_serializing_if = "plain")]
    pub who: Option<Id>,
    pub text: String,
    pub how: How,
    /// The places where these words are said in the footage, the chosen one first. None for a narration.
    #[serde(skip_serializing_if = "plain")]
    pub takes: Vec<Quote>,
    /// Why the first take was chosen.
    #[serde(skip_serializing_if = "plain")]
    pub why: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    #[default]
    Narration,
    /// Said by someone in the footage. No voice is made for it.
    Dialogue,
    OnScreen,
}

/// Seconds of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quote {
    pub media: Id,
    pub from: f64,
    pub to: f64,
}

/// One piece of music or room sound, in seconds of the scene.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cue {
    pub from: f64,
    pub to: f64,
    pub mood: String,
    #[serde(skip_serializing_if = "plain")]
    pub theme: String,
    #[serde(skip_serializing_if = "plain")]
    pub media: Option<Id>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneState {
    #[default]
    Planned,
    /// Its shots stand on the timeline.
    Laid,
    Cut,
    Reviewed,
    Done,
}

/// A planned picture. The only stored list of shots and cards: a shot with a `body` is drawn, one with `from` shows footage,
/// one with neither is empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShotCard {
    /// 0 for a new one.
    pub id: Id,
    /// The words that it goes with.
    pub text: String,
    /// Wide, medium, close and so on.
    #[serde(skip_serializing_if = "plain")]
    pub size: String,
    #[serde(skip_serializing_if = "plain")]
    pub movement: String,
    pub seconds: f64,
    #[serde(skip_serializing_if = "plain")]
    pub cast: Vec<Id>,
    /// What a service would be asked for.
    #[serde(skip_serializing_if = "plain")]
    pub prompt: String,
    #[serde(skip_serializing_if = "plain")]
    pub body: Option<Body>,
    #[serde(skip_serializing_if = "plain")]
    pub from: Option<Taken>,
    /// What the footage shows that makes it right. Needed with `from`.
    #[serde(skip_serializing_if = "plain")]
    pub reason: String,
    /// The clip on the timeline.
    #[serde(skip_serializing_if = "plain")]
    pub clip: Option<Id>,
}

/// A place in a file, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Taken {
    pub media: Id,
    pub at: f64,
}

/// What a drawn card shows. The words of a statement or a quote are the `text` of its shot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Body {
    Statement,
    List { items: Vec<String> },
    Step { n: u32 },
    /// As it is written on the screen: "12,400", "Visitors a year".
    Number { value: String, #[serde(default)] label: String },
    Quote { #[serde(default)] who: String },
    Compare { left: String, right: String },
    Chart { chart: Chart },
    /// Without `media` the card says which picture is missing. `crop` is x, y, width and height, 0 to 1.
    Picture { #[serde(default)] media: Option<Id>, #[serde(default)] crop: Option<[f64; 4]> },
    Map { places: Vec<String> },
    End { #[serde(default)] call: String, #[serde(default)] handle: String },
}

/// The numbers of a chart, as they were read from a table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub form: ChartForm,
    #[serde(skip_serializing_if = "plain")]
    pub title: String,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    /// Such as % or $.
    #[serde(skip_serializing_if = "plain")]
    pub unit: String,
    /// The label that stands out, counted from 0.
    #[serde(skip_serializing_if = "plain")]
    pub highlight: Option<usize>,
    /// Where the numbers come from.
    #[serde(skip_serializing_if = "plain")]
    pub source: String,
    /// The place of each label in time, in days, when the steps are uneven.
    #[serde(skip_serializing_if = "plain")]
    pub at: Vec<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartForm {
    #[default]
    Bars,
    Line,
    Ring,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Series {
    #[serde(skip_serializing_if = "plain")]
    pub name: String,
    /// One for each label.
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cast {
    pub id: Id,
    pub what: CastKind,
    pub name: String,
    /// Other names for the same.
    #[serde(skip_serializing_if = "plain")]
    pub also: Vec<String>,
    /// The description that goes into every prompt.
    #[serde(skip_serializing_if = "plain")]
    pub looks: String,
    /// Media items.
    #[serde(skip_serializing_if = "plain")]
    pub pictures: Vec<Id>,
    #[serde(skip_serializing_if = "plain")]
    pub voice: Option<Voice>,
    pub mark: Mark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CastKind {
    #[default]
    Person,
    Place,
    Thing,
    Look,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    pub id: String,
    /// The number of a `Consent`. It opens nothing by itself.
    #[serde(skip_serializing_if = "plain")]
    pub consent: Option<Id>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Finding {
    pub id: Id,
    /// The scene card it belongs to.
    #[serde(skip_serializing_if = "plain")]
    pub card: Option<Id>,
    /// Seconds of the film.
    pub from: f64,
    pub to: f64,
    /// One word for the sort of fault, such as loudness or flash.
    pub kind: String,
    pub text: String,
    pub weight: Weight,
    pub found: Found,
    /// Who found it.
    pub by: String,
    /// Whoever judged it also cut it.
    #[serde(skip_serializing_if = "plain")]
    pub also_edited: bool,
    #[serde(skip_serializing_if = "plain")]
    pub fix: String,
    pub state: FindingState,
    #[serde(skip_serializing_if = "plain")]
    pub before: Option<f64>,
    #[serde(skip_serializing_if = "plain")]
    pub after: Option<f64>,
    #[serde(skip_serializing_if = "plain")]
    pub round: u8,
    /// Why it was left.
    #[serde(skip_serializing_if = "plain")]
    pub why: String,
    pub mark: Mark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    Must,
    #[default]
    Should,
    Taste,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
    Measured,
    #[default]
    Critic,
    Person,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingState {
    #[default]
    Open,
    Fixed,
    Left,
    /// By the person.
    Refused,
}

/// Where the work stands. No command changes it: see `Editor::set_run`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    /// 1 to 6. 0 before the first.
    pub stage: u8,
    #[serde(skip_serializing_if = "plain")]
    pub card: Option<Id>,
    pub who: String,
    /// Seconds since 1970.
    pub began: u64,
    #[serde(skip_serializing_if = "plain")]
    pub stages: Vec<StageEnd>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StageEnd {
    pub stage: u8,
    pub who: String,
    pub time: u64,
    /// The person was asked and said yes.
    pub asked: bool,
    #[serde(skip_serializing_if = "plain")]
    pub version: Option<u64>,
    /// The `rev` of the treatment that got the yes.
    #[serde(skip_serializing_if = "plain")]
    pub treatment: Option<u32>,
}

/// One card of any kind.
#[derive(Clone, Copy, Debug)]
pub enum Card<'a> {
    Footage(&'a Footage),
    Scene(&'a SceneCard),
    /// With the scene card that holds it.
    Shot(&'a SceneCard, &'a ShotCard),
    Cast(&'a Cast),
    Finding(&'a Finding),
}

impl Papers {
    /// Nothing is written on them.
    pub fn is_empty(&self) -> bool {
        plain(&self.treatment) && self.footage.is_empty() && self.scenes.is_empty() && self.cast.is_empty() && self.findings.is_empty() && plain(&self.run)
    }

    /// A card by its id. The one of a file has the id of the file.
    pub fn card(&self, id: Id) -> Option<Card<'_>> {
        let shot = || self.scenes.iter().find_map(|c| c.shots.iter().find(|s| s.id == id).map(|s| Card::Shot(c, s)));
        let scene = self.scenes.iter().find(|c| c.id == id).map(|c| Card::Scene(c));
        scene.or_else(shot).or_else(|| self.footage.iter().find(|c| c.media == id).map(|c| Card::Footage(c))).or_else(|| self.cast.iter().find(|c| c.id == id).map(|c| Card::Cast(c))).or_else(|| self.findings.iter().find(|c| c.id == id).map(|c| Card::Finding(c)))
    }

    pub fn scene(&self, id: Id) -> Option<&Arc<SceneCard>> {
        self.scenes.iter().find(|c| c.id == id)
    }

    /// The card of a scene of the sequence.
    pub fn of_scene(&self, scene: Id) -> Option<&Arc<SceneCard>> {
        self.scenes.iter().find(|c| c.scene == Some(scene))
    }

    /// The length of all scene cards together.
    pub fn seconds(&self) -> f64 {
        self.scenes.iter().map(|c| c.seconds).sum()
    }

    /// The highest `rev` on any card.
    pub fn newest(&self) -> u32 {
        let marks = self.footage.iter().map(|c| &c.mark).chain(self.scenes.iter().map(|c| &c.mark)).chain(self.cast.iter().map(|c| &c.mark)).chain(self.findings.iter().map(|c| &c.mark));
        marks.map(|m| m.rev).max().unwrap_or(0).max(self.treatment.mark.rev)
    }

    /// The ids that the papers gave out themselves. The cards of files have none.
    pub(crate) fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        self.scenes.iter().flat_map(|c| std::iter::once(c.id).chain(c.shots.iter().map(|s| s.id))).chain(self.cast.iter().map(|c| c.id)).chain(self.findings.iter().map(|c| c.id))
    }
}

/// The papers with every name of a thing that the film does not hold any more taken out, or None when all is there. A card
/// whose scene is gone is planned again. A shot whose clip is gone has none.
pub(crate) fn repaired(papers: &Papers, p: &Project) -> Option<Papers> {
    let media: HashSet<Id> = p.media.iter().map(|m| m.id).collect();
    let film = p.sequence(papers.sequence).map_or(p.active_sequence, |s| s.id);
    let scenes: HashSet<Id> = p.sequence(film).into_iter().flat_map(|s| &s.scenes).map(|x| x.id).collect();
    let mut lost: HashSet<Id> = papers.scenes.iter().flat_map(|c| &c.shots).filter_map(|s| s.clip).collect();
    if !lost.is_empty() {
        p.sequences.iter().flat_map(|s| s.clips()).for_each(|(_, c)| {
            lost.remove(&c.id);
        });
    }
    let cast: HashSet<Id> = papers.cast.iter().map(|c| c.id).collect();
    let cards: HashSet<Id> = papers.scenes.iter().map(|c| c.id).collect();
    let has = |id: Option<Id>, of: &HashSet<Id>| id.is_none_or(|id| of.contains(&id));
    let shown = |s: &ShotCard| s.from.is_none_or(|t| media.contains(&t.media)) && !matches!(s.body, Some(Body::Picture { media: Some(m), .. }) if !media.contains(&m));

    let shot_is_right = |s: &ShotCard| !s.clip.is_some_and(|c| lost.contains(&c)) && shown(s) && s.cast.iter().all(|c| cast.contains(c));
    let card_is_right = |c: &SceneCard| {
        has(c.scene, &scenes)
            && c.shots.iter().all(shot_is_right)
            && c.words.iter().all(|w| has(w.who, &cast) && w.takes.iter().all(|t| media.contains(&t.media)))
            && c.sound.iter().all(|s| has(s.media, &media))
            && c.cast.iter().all(|x| cast.contains(x))
    };
    let person_is_right = |c: &Cast| c.pictures.iter().all(|m| media.contains(m));
    let right = papers.sequence == film
        && papers.footage.iter().all(|c| media.contains(&c.media))
        && papers.scenes.iter().all(|c| card_is_right(c))
        && papers.cast.iter().all(|c| person_is_right(c))
        && papers.findings.iter().all(|f| has(f.card, &cards));
    if right {
        return None;
    }
    let mut q = papers.clone();
    q.sequence = film;
    q.footage.retain(|c| media.contains(&c.media));
    for c in q.scenes.iter_mut().filter(|c| !card_is_right(c)) {
        let c = Arc::make_mut(c);
        if !has(c.scene, &scenes) {
            (c.scene, c.state) = (None, SceneState::Planned);
        }
        c.cast.retain(|x| cast.contains(x));
        for w in &mut c.words {
            w.who = w.who.filter(|x| cast.contains(x));
            w.takes.retain(|t| media.contains(&t.media));
        }
        for s in &mut c.sound {
            s.media = s.media.filter(|m| media.contains(m));
        }
        for s in &mut c.shots {
            s.clip = s.clip.filter(|c| !lost.contains(c));
            s.from = s.from.filter(|t| media.contains(&t.media));
            s.cast.retain(|x| cast.contains(x));
            if let Some(Body::Picture { media: m, .. }) = &mut s.body {
                *m = m.filter(|m| media.contains(m));
            }
        }
    }
    for c in q.cast.iter_mut().filter(|c| !person_is_right(c)) {
        Arc::make_mut(c).pictures.retain(|m| media.contains(m));
    }
    for f in q.findings.iter_mut().filter(|f| !has(f.card, &cards)) {
        Arc::make_mut(f).card = None;
    }
    Some(q)
}

/// The papers as they would be in this film: see `repaired`.
pub(crate) fn settled(papers: Option<&Papers>, p: &Project) -> Papers {
    papers.map(|x| repaired(x, p).unwrap_or_else(|| x.clone())).unwrap_or_default()
}

// What a command may say about the papers. Fields left out stay as they are.

/// Reads a field that is there as "set this", also when its value is null.
fn given<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// Fields that no card knows. They are refused by name, so nobody believes that they were written.
pub type Others = BTreeMap<String, serde_json::Value>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TreatmentPatch {
    /// For the person only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub says: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audience: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipe: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<Source>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<Vec<String>>,
    #[serde(flatten)]
    pub others: Others,
}

/// A card to write. `which` is footage, scene, shot, cast or finding.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "which", rename_all = "snake_case")]
pub enum CardPatch {
    Footage(FootagePatch),
    Scene(SceneCardPatch),
    Shot(ShotPatch),
    Cast(CastPatch),
    Finding(FindingPatch),
}

/// The card of a file. `media` is its id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FootagePatch {
    pub media: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worth: Option<Worth>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<Stretch>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looked: Option<Looked>,
    #[serde(flatten)]
    pub others: Others,
}

/// `id` 0 makes a new card, at the end or ahead of another.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneCardPatch {
    pub id: Id,
    /// Where a new card goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ahead_of: Option<Id>,
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub scene: Option<Option<Id>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<Said>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<Vec<Cue>>,
    /// Replaces all shots. One with id 0 is new.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shots: Option<Vec<ShotCard>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast: Option<Vec<Id>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<SceneState>,
    #[serde(flatten)]
    pub others: Others,
}

/// One shot of a scene card. `seen` counts for that card.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShotPatch {
    /// 0 makes a new one on the scene card `card`.
    pub id: Id,
    /// The scene card, for a new shot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card: Option<Id>,
    /// Its place among the shots, from 0. The end when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast: Option<Vec<Id>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub body: Option<Option<Body>>,
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub from: Option<Option<Taken>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub clip: Option<Option<Id>>,
    #[serde(flatten)]
    pub others: Others,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CastPatch {
    /// 0 for a new one.
    pub id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub what: Option<CastKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looks: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pictures: Option<Vec<Id>>,
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub voice: Option<Option<Voice>>,
    #[serde(flatten)]
    pub others: Others,
}

/// Of a finding that someone else made, only `state`, `why` and `fix` can be changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FindingPatch {
    /// 0 for a new one.
    pub id: Id,
    /// The scene card it belongs to.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub card: Option<Option<Id>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<Weight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// Open, fixed, or left with a reason in `why`. Refused is the person's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<FindingState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(flatten)]
    pub others: Others,
}

/// Who runs a command that writes the papers. The editor fills it in, so leave it at its default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sign {
    pub who: String,
    /// Seconds since 1970.
    pub time: u64,
    /// The first `rev` that is free.
    pub rev: u32,
}

/// What only the app writes. It is no part of the JSON of a command, so no agent can send it. With it, a card is written
/// whatever `seen` says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ByApp {
    /// The person's words, for a treatment.
    pub request: Option<String>,
    /// The kept version of a scene.
    pub version: Option<Option<u64>>,
    /// A new finding was measured.
    pub measured: bool,
    pub before: Option<f64>,
    pub after: Option<f64>,
    pub round: Option<u8>,
    /// The person has edited the place of a finding, so it is refused in their name.
    pub refused: bool,
}
