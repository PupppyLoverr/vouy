//! Built-in sounds, music, titles, looks, motion presets and templates. Everything is original or public domain.

pub mod arrange;
mod kit;
mod looks;
mod luts;
mod motion;
pub mod recipes;
mod search;
mod sounds;
mod stage;
mod templates;
mod titles;
mod transitions;

pub use sounds::{PACK_LICENSE, music_spec, wav};
pub use titles::{Redrawn, made, redraw, remember};

use serde::Serialize;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use vv_core::edit::NewClip;
use vv_core::{Command, Credit, Id, ParamMap, Project};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Sound,
    Music,
    Title,
    Look,
    Motion,
    Transition,
    Lut,
    Template,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Asset {
    /// Such as "sound/whoosh-soft". Stable between versions.
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub category: String,
    pub tags: Vec<String>,
    /// Length in seconds for sounds and music. A good length for titles, templates and transitions.
    pub seconds: Option<f64>,
    /// The moment inside a sound that should land on the cut.
    pub hit: f64,
    pub credit: Credit,
}

/// Everything made for this app is free to use without conditions.
pub(crate) fn ours() -> Credit {
    Credit { author: "VOUY Video".into(), license: "CC0-1.0".into(), source: "built in".into() }
}

static ASSETS: LazyLock<Vec<Asset>> = LazyLock::new(|| {
    let mut out = vec![];
    sounds::assets(&mut out);
    titles::assets(&mut out);
    looks::assets(&mut out);
    luts::assets(&mut out);
    motion::assets(&mut out);
    transitions::assets(&mut out);
    templates::assets(&mut out);
    out
});
static BY_ID: LazyLock<HashMap<&'static str, usize>> = LazyLock::new(|| ASSETS.iter().enumerate().map(|(i, a)| (a.id.as_str(), i)).collect());

pub fn assets() -> &'static [Asset] {
    &ASSETS
}

pub fn asset(id: &str) -> Option<&'static Asset> {
    BY_ID.get(id).map(|i| &ASSETS[*i])
}

/// Best matches first. Empty words list everything of the kind.
pub fn search(kind: Option<Kind>, words: &str) -> Vec<&'static Asset> {
    search::search(kind, words)
}

/// What a packed sound is and what it is good for. None for other assets.
pub fn about(id: &str) -> Option<String> {
    sounds::about(id)
}

/// Writes a sound, piece of music or LUT into `dir` once and returns the file.
pub fn write(id: &str, dir: &Path) -> io::Result<PathBuf> {
    let missing = || io::Error::new(io::ErrorKind::NotFound, format!("There is no built-in file called '{id}'. Search the library to see what is there."));
    let kind = asset(id).ok_or_else(missing)?.kind;
    match kind {
        Kind::Lut => {
            let short = id.strip_prefix("lut/").ok_or_else(missing)?;
            sounds::save(dir, &format!("{short}.cube"), || luts::cube(short).map(String::into_bytes).ok_or_else(missing))
        }
        Kind::Sound | Kind::Music => sounds::save(dir, &sounds::file_name(id).ok_or_else(missing)?, || sounds::bytes(id)),
        _ => Err(io::Error::new(io::ErrorKind::InvalidInput, format!("'{id}' is not a file. Only sounds, music and LUTs can be written."))),
    }
}

/// How a sound is made, when the app makes it itself. None for recordings, which have one length only.
pub fn recipe(id: &str) -> Option<&'static vv_audio::synth::SoundRecipe> {
    let short = id.strip_prefix("sound/")?;
    if !id.ends_with("-made") && asset(&format!("{id}-made")).is_some() {
        return None;
    }
    vv_audio::synth::sounds().iter().find(|s| s.id == short.strip_suffix("-made").unwrap_or(short))
}

/// The text of a built-in LUT as a .cube file.
pub fn cube(id: &str) -> Option<String> {
    luts::cube(id.strip_prefix("lut/").unwrap_or(id))
}

/// One layer of a title or template, placed on a track counted up from the chosen one.
#[derive(Clone, Debug)]
pub struct Layer {
    pub track: usize,
    pub clip: NewClip,
}

/// Text the user can fill in: key, label, default.
pub fn fields(id: &str) -> Vec<(String, String, String)> {
    let list = titles::fields(id).or_else(|| templates::fields(id)).unwrap_or_default();
    list.iter().map(|(k, l, d)| (k.to_string(), l.to_string(), d.to_string())).collect()
}

/// Layers of a title starting at frame 0. `values` fills the fields.
pub fn title(id: &str, project: &Project, sequence: Id, duration: i64, values: &[(String, String)]) -> Option<Vec<Layer>> {
    titles::title(id, project, sequence, duration, values)
}

/// Effects of a look, bottom of the stack first.
pub fn look(id: &str) -> Option<Vec<(String, ParamMap)>> {
    looks::look(id)
}

/// Commands that animate a clip, such as a slow push in or a bounce.
pub fn motion(id: &str, project: &Project, clip: Id) -> Option<Vec<Command>> {
    motion::motion(id, project, clip)
}

/// Kind and settings of a transition preset, and its length in frames at 30 frames per second.
pub fn transition(id: &str) -> Option<(String, ParamMap, i64)> {
    transitions::transition(id)
}

/// The id of a sound that suits a transition preset. None for quiet ones.
pub fn transition_sound(id: &str) -> Option<String> {
    transitions::sound(id)
}

/// Commands that build a whole new sequence from media and texts. Without media it draws its own backgrounds.
/// Markers called "Sound: ..." hold the id of a library sound that fits the moment.
pub fn template(id: &str, project: &Project, media: &[Id], values: &[(String, String)]) -> Option<Vec<Command>> {
    templates::template(id, project, media, values)
}
