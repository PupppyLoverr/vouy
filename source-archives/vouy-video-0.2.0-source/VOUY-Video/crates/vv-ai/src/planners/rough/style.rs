//! What each kind of film feels like: acts, pace, transitions, look and sound. The numbers come from the recipes.

use super::super::text::{stem, words_of};
use std::sync::{Arc, LazyLock};
use vv_audio::synth::Mood;
use vv_library::recipes::{Book, Captions, Cut, Ending, Recipe, Role};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Open,
    Title,
    Build,
    Climax,
    Close,
}

impl Part {
    pub fn label(self) -> &'static str {
        match self {
            Part::Open => "Opening",
            Part::Title => "Title",
            Part::Build => "Story",
            Part::Climax => "Climax",
            Part::Close => "Ending",
        }
    }
}

pub(crate) struct Style {
    pub id: String,
    pub name: String,
    /// With its article: "a documentary".
    pub called: String,
    /// Words people use for it.
    pub words: Vec<String>,
    pub mood: Mood,
    pub look: String,
    /// Whose titles it uses.
    pub titles: String,
    /// Shot length in seconds when it is calm and when it is busy.
    pub slow: f64,
    pub fast: f64,
    /// Each part with its share of the film, 0 to 1, and its energy.
    pub acts: Vec<(Part, f64, f32)>,
    /// What the recipe calls them, in the same order.
    pub names: Vec<(Part, String)>,
    /// Stems of what the recipe looks for in each of them. Empty leaves it to the place in the story.
    pub look_for: Vec<Vec<String>>,
    /// Share of the film with people talking, and the length of one bite.
    pub talk: f64,
    pub bite: [f64; 2],
    /// Least seconds between two bites.
    pub gap: f64,
    /// Seconds a speaker stays on screen before a cutaway.
    pub hold: f64,
    /// Level of the sound recorded with the pictures. None leaves it out.
    pub natural: Option<f64>,
    /// Change of the music in dB while somebody talks, and its level in a film where they do.
    pub under: f64,
    pub music: f64,
    /// How much shots keep the order they were recorded in, 0 to 1.
    pub order: f32,
    /// Transitions between parts, and inside parts, with their seconds.
    pub section: Vec<(String, f64)>,
    pub accent: Vec<(String, f64)>,
    /// Seconds between two accents.
    pub every: f64,
    pub calm_accents: bool,
    pub ramps: bool,
    pub soft: bool,
    pub hard: bool,
    pub ending: Ending,
    pub captions: Captions,
    pub big: bool,
}

impl Style {
    /// The way a recipe cuts footage. One that has none cuts like a montage.
    pub fn of(r: &Recipe) -> Style {
        let (c, parts) = match &r.cut {
            Some(c) => (c.clone(), &r.parts),
            None => (Cut::default(), &Book::built_in().get("montage").unwrap().parts),
        };
        let part = |r: Role| match r {
            Role::Opening => Part::Open,
            Role::Title => Part::Title,
            Role::Story => Part::Build,
            Role::Climax => Part::Climax,
            Role::Ending => Part::Close,
        };
        Style {
            id: r.id.clone(),
            name: r.name.clone(),
            called: r.called.clone(),
            words: r.also.clone(),
            mood: r.mood.unwrap_or(Mood::Uplifting),
            look: if r.look == "none" { String::new() } else { r.look.clone() },
            titles: if r.titles.is_empty() { r.id.clone() } else { r.titles.clone() },
            slow: c.slow,
            fast: c.fast,
            acts: parts.iter().map(|p| (part(p.role), p.share / 100.0, p.energy as f32)).collect(),
            names: parts.iter().map(|p| (part(p.role), p.name.clone())).collect(),
            look_for: parts.iter().map(|p| p.look_for.iter().flat_map(|w| words_of(w)).map(|w| stem(&w)).collect()).collect(),
            talk: c.talk / 100.0,
            bite: c.bites,
            gap: c.pause,
            hold: c.hold,
            natural: c.own_sound,
            under: c.under,
            music: c.music,
            // All of it means that the order counts more than how good a shot is.
            order: if c.order >= 100.0 { 12.0 } else { (c.order / 100.0) as f32 },
            section: c.between,
            accent: c.accents,
            every: c.every,
            calm_accents: c.calm_accents,
            ramps: c.ramps,
            soft: c.soft,
            hard: c.hard,
            ending: c.ending,
            captions: c.captions,
            big: c.big,
        }
    }
}

/// What the recipe calls each act. Two parts may have the same place in the story, so they are counted.
pub(crate) fn act_names(style: &Style, parts: &[Part]) -> Vec<String> {
    let nth = |i: usize| parts[..i].iter().filter(|p| **p == parts[i]).count();
    (0..parts.len()).map(|i| style.names.iter().filter(|n| n.0 == parts[i]).nth(nth(i)).map_or_else(String::new, |n| n.1.clone())).collect()
}

/// The styles that loose words can mean.
static STYLES: LazyLock<Vec<Arc<Style>>> = LazyLock::new(|| Book::built_in().iter().filter(|r| !r.also.is_empty()).map(|r| Arc::new(Style::of(r))).collect());

/// The style for an id or some words, and whether anything matched.
pub(crate) fn find(text: &str) -> (Arc<Style>, bool) {
    let id = text.trim().to_lowercase().replace([' ', '-'], "_");
    if let Some(s) = STYLES.iter().find(|s| s.id == id) {
        return (s.clone(), true);
    }
    let words = words_of(&text.replace(['_', '-'], " "));
    let joined = words.join("_");
    // "Video" says less than "launch".
    let worth = |k: &str| if matches!(k, "film" | "movie" | "video" | "edit") { 1 } else { 2 };
    let hits = |s: &Style| s.words.iter().filter(|k| if k.contains('_') { joined.contains(k.as_str()) } else { words.contains(k) }).map(|k| worth(k)).sum::<usize>() + 4 * usize::from(joined.contains(&s.id));
    let best = STYLES.iter().rev().max_by_key(|s| hits(s)).unwrap();
    if hits(best) > 0 { (best.clone(), true) } else { (STYLES.iter().find(|s| s.id == "montage").unwrap().clone(), false) }
}

/// The style of a brief: any built-in recipe that cuts footage by its id, else the one its words mean.
pub(crate) fn named(text: &str) -> (Arc<Style>, bool) {
    match Book::built_in().get(text).filter(|r| r.cut.is_some() && r.also.is_empty()) {
        Some(r) => (Arc::new(Style::of(r)), true),
        None => find(text),
    }
}
