//! Original sound effects and music made in code, free to use for anything.

mod compose;
mod dsp;
mod instruments;
mod mix;
mod sfx;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

/// A sound effect recipe.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SoundRecipe {
    pub id: &'static str,
    pub name: &'static str,
    /// Whoosh, Impact, Riser, Ambience, Interface, Foley, Drone, Texture.
    pub category: &'static str,
    pub seconds: f64,
    /// The moment that should land on the cut.
    pub hit: f64,
}

pub fn sounds() -> &'static [SoundRecipe] {
    sfx::SOUNDS
}

/// Stereo at `rate`, with peaks at -3 dBFS. `seed` gives variations.
pub fn make_sound(id: &str, seconds: Option<f64>, rate: u32, seed: u64) -> Option<Vec<f32>> {
    let recipe = sounds().iter().find(|s| s.id == id)?;
    Some(sfx::make(recipe, seconds, rate.clamp(8000, 192_000), seed).into_flattened())
}

/// The moment that should land on the cut when a sound is made at another length.
pub fn sound_hit(recipe: &SoundRecipe, seconds: Option<f64>) -> f64 {
    let Some(s) = seconds.filter(|s| s.is_finite()) else { return recipe.hit };
    match recipe.category {
        // These peak a fixed time before their end or right at the start.
        "Riser" if recipe.hit > recipe.seconds * 0.5 => (s - (recipe.seconds - recipe.hit)).max(0.0),
        "Whoosh" => recipe.hit * s / recipe.seconds,
        _ if recipe.id == "hit-reverse" => (s - 0.06).max(0.0),
        _ => recipe.hit,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    Cinematic,
    Emotional,
    Uplifting,
    Tense,
    Calm,
    Electronic,
    LoFi,
    Trailer,
    Corporate,
    Playful,
}

impl Mood {
    pub const ALL: [Mood; 10] = [
        Mood::Cinematic,
        Mood::Emotional,
        Mood::Uplifting,
        Mood::Tense,
        Mood::Calm,
        Mood::Electronic,
        Mood::LoFi,
        Mood::Trailer,
        Mood::Corporate,
        Mood::Playful,
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicSpec {
    pub mood: Mood,
    pub seconds: f64,
    /// None picks one that suits the mood.
    pub bpm: Option<f64>,
    /// 0 is C, 11 is B.
    pub key: Option<u8>,
    pub seed: u64,
    /// Loudness of each part of the piece from 0 to 1, spread over its length.
    pub energy: Vec<f32>,
}

impl Default for MusicSpec {
    fn default() -> Self {
        MusicSpec { mood: Mood::Cinematic, seconds: 60.0, bpm: None, key: None, seed: 1, energy: vec![] }
    }
}

pub struct Music {
    /// Stereo.
    pub samples: Vec<f32>,
    pub bpm: f64,
    pub beats: Vec<f64>,
    pub downbeats: Vec<f64>,
    /// Start of each part and its name.
    pub sections: Vec<(f64, String)>,
}

pub fn make_music(spec: &MusicSpec, rate: u32) -> Music {
    compose::make(spec, rate.clamp(8000, 192_000))
}

/// The length, beats and parts that `make_music` gives for a spec, without the sound. `samples` stays empty.
pub fn outline_music(spec: &MusicSpec) -> (f64, Music) {
    let seconds = if spec.seconds.is_finite() { spec.seconds.clamp(1.0, 1800.0) } else { 60.0 };
    (seconds, compose::write(spec, seconds).1)
}
