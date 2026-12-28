//! Finds things in footage on this machine and plans edits. Nothing here changes a project:
//! planners return a [`Plan`] that the engine applies as one undo step.

pub mod assistant;
pub mod faces;
pub mod matte;
pub mod models;
pub mod planners;
pub mod reframe;
pub mod search;
pub mod shots;
pub mod speech;
pub mod table;
pub mod voice;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use vv_core::{Command, Id, MediaItem, Project};

#[derive(Debug, Clone, thiserror::Error)]
pub enum AiError {
    #[error("{0}")]
    Invalid(String),
    /// The caller can offer the download, with its size.
    #[error("This needs the {name} model ({megabytes:.0} MB). Download it first.")]
    ModelMissing { id: String, name: String, megabytes: f64 },
    #[error("{0}")]
    Failed(String),
    #[error("Cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, AiError>;

/// Called with 0 to 1 and a short note. Returns false to stop.
pub type Progress<'a> = &'a (dyn Fn(f64, &str) -> bool + Sync);

/// One line of a plan the user can read and switch off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub title: String,
    pub reason: String,
    /// 0 to 1.
    pub confidence: f32,
    /// Sequence frames this step touches, for showing it on the timeline.
    pub at: Option<[i64; 2]>,
    pub commands: Vec<Command>,
    /// Later steps need this one, so it cannot be switched off alone.
    pub required: bool,
}

/// Edits that turn a project into the result. Commands were tried on a copy of the project, so their ids fit
/// as long as the project has not changed since.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub title: String,
    pub summary: String,
    pub steps: Vec<Step>,
    /// What could not be done, and why.
    pub warnings: Vec<String>,
    /// `Project::next_id` when the plan was made.
    pub base_next_id: Id,
    /// What a sketched plan has not made yet. [`finish`] makes it before the plan is applied.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub later: Vec<Later>,
}

/// Work that a sketched plan leaves until somebody wants it applied.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Later {
    /// A file the plan names by `path` that does not exist yet.
    Asset { path: String, request: AssetRequest },
    /// The gain of the loudness effect on this sequence, which needs the finished mix.
    Loudness { sequence: Id },
}

impl Plan {
    pub fn commands(&self) -> Vec<Command> {
        self.steps.iter().flat_map(|s| s.commands.clone()).collect()
    }
}

/// Something a planner wants from the built-in library or a generator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssetRequest {
    /// Library id, such as "sound/whoosh-soft".
    Library { id: String },
    /// A library sound that the app makes itself, at another length.
    Made { id: String, seconds: f64 },
    Music { spec: vv_audio::synth::MusicSpec },
    /// Speech from text with a local voice. Speed 1 is the voice's own pace.
    Speech {
        text: String,
        voice: String,
        #[serde(default)]
        speed: Option<f64>,
    },
}

/// What planners can use from the engine.
pub trait Toolbox: Sync {
    /// Makes the file if needed and describes it as a media item with `id` 0, ready for `Command::AddMedia`.
    fn asset(&self, request: &AssetRequest) -> Result<MediaItem>;
    /// Describes what `asset` would return without making the file, where that can be known beforehand. A later call of `asset` with the
    /// same request makes the file at the same path. None means that the asset has to be made to be known.
    fn outline(&self, request: &AssetRequest) -> Option<MediaItem> {
        let _ = request;
        None
    }
    /// Library ids and names that match words, best first. `kind` is sound, music, title, look, motion, transition, lut or template.
    fn find(&self, kind: &str, words: &str) -> Vec<(String, String)>;
    /// Mono sound of a media item at 16 kHz.
    fn sound(&self, media: &MediaItem) -> Result<Vec<f32>>;
    /// Folder with downloaded models.
    fn models(&self) -> PathBuf;
    /// Plays the finished mix of a sequence in blocks of stereo at its own sample rate. False when there is no mixer.
    fn hear(&self, project: &Project, sequence: Id, each: &mut dyn FnMut(&[f32])) -> bool {
        let _ = (project, sequence, each);
        false
    }
    /// What was seen in a media item before, for keeping people in view.
    fn seen(&self, media: &MediaItem) -> Option<reframe::Seen> {
        let _ = media;
        None
    }
    fn keep_seen(&self, media: &MediaItem, seen: &reframe::Seen) {
        let _ = (media, seen);
    }
    /// Parts of a file with speech or silence, as they were found before. `what` names what was asked.
    fn heard(&self, media: &MediaItem, what: &str) -> Option<Vec<[f64; 2]>> {
        let _ = (media, what);
        None
    }
    fn keep_heard(&self, media: &MediaItem, what: &str, found: &[[f64; 2]]) {
        let _ = (media, what, found);
    }
    /// The file to look at when a small picture is enough: a light copy when there is one.
    fn quick(&self, media: &MediaItem) -> PathBuf {
        PathBuf::from(&media.path)
    }
    /// Called on every thread of long work, so that it lets the window go first.
    fn step_back(&self) {}
    /// How many threads long work may use now. Fewer while something plays.
    fn hands(&self) -> usize {
        std::thread::available_parallelism().map_or(2, |n| n.get())
    }
}

/// Where the user is in the project when they ask for something.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Focus {
    pub sequence: Id,
    pub playhead: i64,
    pub clips: Vec<Id>,
    /// Chosen media in the browser.
    pub media: Vec<Id>,
    pub range: Option<[i64; 2]>,
}

/// Checks a plan against a project by running it on a copy.
pub fn check(project: &Project, plan: &Plan) -> Result<Project> {
    let mut e = vv_core::Editor::new(project.clone());
    for (i, c) in plan.commands().into_iter().enumerate() {
        e.apply(c).map_err(|x| AiError::Failed(format!("Step {} of the plan failed: {x}", i + 1)))?;
    }
    Ok((**e.project()).clone())
}

/// Makes what a sketched plan left for later: composes its music and measures its mix. Steps, ids and times stay as they are, so the
/// plan that was shown is the plan that is applied. `keep` names the steps that will be applied; None is all of them.
pub fn finish(project: &Project, plan: &mut Plan, keep: Option<&[usize]>, tools: &dyn Toolbox, progress: Progress) -> Result<()> {
    let later = std::mem::take(&mut plan.later);
    let kept: Vec<bool> = plan.steps.iter().enumerate().map(|(i, s)| s.required || keep.is_none_or(|k| k.contains(&i))).collect();
    let count = later.len().max(1) as f64;
    for (i, l) in later.iter().enumerate() {
        let part = i as f64 / count;
        let going = match l {
            Later::Asset { path, request } => {
                let named = |s: &Step| s.commands.iter().any(|c| matches!(c, Command::AddMedia { item } if item.path == *path));
                if !plan.steps.iter().zip(&kept).any(|(s, on)| *on && named(s)) {
                    continue;
                }
                let note = match request {
                    AssetRequest::Music { spec } => format!("Composing {} of music", planners::kit::clock(spec.seconds)),
                    _ => "Making a sound".into(),
                };
                let going = progress(part, &note);
                if going {
                    let made = tools.asset(request).map_err(|e| AiError::Failed(format!("The music could not be made, so nothing was changed. {e}")))?;
                    for c in plan.steps.iter_mut().flat_map(|s| s.commands.iter_mut()) {
                        if let Command::AddMedia { item } = c
                            && item.path == *path
                        {
                            **item = MediaItem { id: item.id, bin: item.bin, ..made.clone() };
                        }
                    }
                }
                going
            }
            Later::Loudness { sequence } => {
                let going = progress(part, "Measuring the loudness of the mix");
                if going {
                    let mut done = check(project, plan)?;
                    // The mix is measured as it is before the master effects, which is where the gain goes.
                    if let Some(s) = done.sequences.iter_mut().find(|s| s.id == *sequence) {
                        std::sync::Arc::make_mut(s).master.effects.retain(|e| !matches!(e.kind.as_str(), "loudness" | "limiter"));
                    }
                    if let Some(s) = done.sequence(*sequence) {
                        let gain = planners::loudness_gain(&done, s, tools);
                        for c in plan.steps.iter_mut().flat_map(|s| s.commands.iter_mut()) {
                            if let Command::AddEffect { target: vv_core::edit::Target::Master { id }, kind, params, .. } = c
                                && id == sequence
                                && kind == "loudness"
                            {
                                params.insert("gain".into(), vv_core::Value::Num(gain).into());
                            }
                        }
                    }
                }
                going
            }
        };
        if !going {
            plan.later = later;
            return Err(AiError::Cancelled);
        }
    }
    progress(1.0, "Ready");
    Ok(())
}
