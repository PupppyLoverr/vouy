//! Edit plans made without any network.
//!
//! Steps that are not `required` can be switched off one by one. No step uses ids made by an optional step.

pub(crate) mod angles;
pub(crate) mod board;
pub(crate) mod broll;
pub mod cards;
pub mod charts;
pub(crate) mod check;
pub(crate) mod footage;
pub(crate) mod kit;
pub(crate) mod lay;
pub(crate) mod listen;
pub(crate) mod look;
pub(crate) mod moments;
pub(crate) mod music;
pub(crate) mod presets;
pub mod publish;
pub(crate) mod quotes;
pub(crate) mod rough;
pub(crate) mod sound;
pub(crate) mod talk;
pub(crate) mod text;
pub(crate) mod titles;
pub mod zoom;

pub use angles::switch_speakers;
pub use board::{BoardShot, board_counts, script_cards, storyboard, storyboard_plan};
pub use broll::b_roll;
pub use check::{Issue, check_film};
pub use lay::{Laid, LayScene, lay_scene};
pub use look::match_color;
pub use moments::highlights;
pub use music::{cut_to_beat, duck_music};
pub use presets::{Layers, Presets, set_presets};
pub use quotes::{Line, alike, best_quotes, find_line, said_at};
pub use rough::{footage_note, rough_cut};
pub(crate) use rough::loudness_gain;
pub use sound::sound_design;
pub use talk::{clean_speech, delete_words, hide_jump_cuts, move_words};

use serde::{Deserialize, Serialize};
use vv_core::Id;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CleanSpeech {
    pub silences: bool,
    pub fillers: bool,
    /// Keep only the last of several takes of a sentence.
    pub retakes: bool,
    pub rules: vv_audio::analysis::SilenceRules,
}

impl Default for CleanSpeech {
    fn default() -> Self {
        CleanSpeech { silences: true, fillers: true, retakes: false, rules: Default::default() }
    }
}

/// What kind of film to make.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brief {
    /// documentary, trailer, vlog, music_video, social, montage, interview, product.
    pub style: String,
    pub seconds: f64,
    pub title: String,
    pub mood: Option<vv_audio::synth::Mood>,
    /// Media to use. Empty uses everything with a picture.
    pub media: Vec<Id>,
    /// A media item to use as music. None makes original music.
    pub music: Option<Id>,
    pub add_music: bool,
    pub sound_design: bool,
    pub grade: bool,
    pub titles: bool,
    pub transitions: bool,
    pub captions: bool,
    /// Narration text, one paragraph per idea. Spoken when a voice is installed, otherwise shown as titles.
    pub script: String,
    /// What the film is about, as name and value: a price, a place, the name of a reporter. Shown as they are given.
    pub facts: Vec<(String, String)>,
    pub seed: u64,
    /// Plan only: music is described but not composed, and the mix is not measured. `vv_ai::finish` does both before the plan is applied.
    pub sketch: bool,
}

impl Default for Brief {
    fn default() -> Self {
        Brief {
            style: "montage".into(),
            seconds: 60.0,
            title: String::new(),
            mood: None,
            media: vec![],
            music: None,
            add_music: true,
            sound_design: true,
            grade: true,
            titles: true,
            transitions: true,
            captions: false,
            script: String::new(),
            facts: vec![],
            seed: 1,
            sketch: false,
        }
    }
}

