use crate::model::*;
use crate::papers::{ByApp, CardPatch, Sign, TreatmentPatch};
use crate::time::Rate;
use crate::value::{Ease, ParamMap, Value};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// How a clip lands on a track that already has clips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// Trims or removes what is underneath.
    #[default]
    Overwrite,
    /// Splits at the position and pushes everything after it.
    Insert,
    /// Goes after the last clip of the track.
    Append,
    /// Fails if the space is taken.
    Strict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Start,
    End,
}

/// Where effects go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "on")]
pub enum Target {
    Clip { id: Id },
    ClipAudio { id: Id },
    Track { id: Id },
    Master { id: Id },
}

fn yes() -> bool {
    true
}

/// Everything needed to place a clip. Times are sequence frames unless named otherwise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewClip {
    pub content: Content,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub start: i64,
    /// Whole source, or five seconds for stills and generators, when absent.
    #[serde(default)]
    pub duration: Option<i64>,
    /// Source seconds.
    #[serde(default)]
    pub src_in: f64,
    #[serde(default)]
    pub params: ParamMap,
    #[serde(default)]
    pub transform: ParamMap,
    #[serde(default)]
    pub blend: Blend,
    #[serde(default)]
    pub speed: Option<Speed>,
    #[serde(default)]
    pub note: String,
    /// The library title it is drawn from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Arc<Made>>,
}

impl NewClip {
    pub fn new(content: Content, start: i64) -> Self {
        NewClip { content, name: String::new(), start, duration: None, src_in: 0.0, params: ParamMap::new(), transform: ParamMap::new(), blend: Blend::Normal, speed: None, note: String::new(), made: None }
    }
}

/// Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackPatch {
    pub name: Option<String>,
    pub locked: Option<bool>,
    pub muted: Option<bool>,
    pub solo: Option<bool>,
    pub hidden: Option<bool>,
    pub sync: Option<bool>,
    pub height: Option<f32>,
    pub style: Option<ParamMap>,
    /// The group of the track: caption, title, look, picture, voice, music or sound. Null lets the app work it out again.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub role: Option<Option<TrackRole>>,
}

/// Reads a field that is there as "set this", also when its value is null.
fn given<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScenePatch {
    pub name: Option<String>,
    pub start: Option<i64>,
    pub duration: Option<i64>,
    /// The id of a chapter next to the scene, or null to take the scene out of its chapter.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub chapter: Option<Option<Id>>,
    pub note: Option<String>,
}

/// One layer of a title. Layers with a higher `track` lie above. The start of its clip counts from the start of the title.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TitleLayer {
    #[serde(default)]
    pub track: usize,
    pub clip: NewClip,
}

impl TitleLayer {
    /// True when the layer looks the same inside a title as on a track of its own above the film. A layer that blends with
    /// what is below it, or that moves with the sound of the film, does not.
    pub fn keeps_look(&self) -> bool {
        self.clip.blend == Blend::Normal && matches!(&self.clip.content, Content::Generator { kind } if crate::model::title_layer_kind(kind))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipPatch {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub label: Option<u8>,
    pub blend: Option<Blend>,
    pub three_d: Option<bool>,
    pub motion_blur: Option<bool>,
    /// 0 removes the parent.
    pub parent: Option<Id>,
    pub note: Option<String>,
    pub content: Option<Content>,
    /// The library title it is drawn from, or null for none.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub made: Option<Option<Arc<Made>>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaPatch {
    pub name: Option<String>,
    pub path: Option<String>,
    /// 0 moves the item out of its bin.
    pub bin: Option<Id>,
    pub tags: Option<Vec<String>>,
    pub rating: Option<u8>,
    pub label: Option<u8>,
    /// Empty removes the proxy.
    pub proxy: Option<String>,
    pub info: Option<MediaInfo>,
    pub credit: Option<Credit>,
    pub transcript: Option<Arc<Transcript>>,
    pub analysis: Option<Arc<Analysis>>,
    /// How the camera coded the picture. Null goes back to what the file says.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub input: Option<Option<InputColor>>,
    /// What only the app writes. It is no part of the JSON, so no agent can send it.
    #[serde(skip)]
    pub app: Option<Box<MediaByApp>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaByApp {
    pub waiting: Option<Option<Arc<Waiting>>>,
    pub offset: Option<f64>,
    pub rights: Option<Option<Rights>>,
}

/// A new file from the JSON of a command. Fields that the app fills in are refused by name.
fn item_from_outside<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Box<MediaItem>, D::Error> {
    let m = Box::<MediaItem>::deserialize(d)?;
    let own = [("waiting", m.waiting.is_some()), ("offset", m.offset != 0.0), ("rights", m.rights.is_some())];
    match own.iter().find(|x| x.1) {
        Some((name, _)) => Err(serde::de::Error::custom(crate::papers::app_only(name).trim_end_matches('.'))),
        None => Ok(m),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaskPatch {
    pub name: Option<String>,
    pub shape: Option<MaskShape>,
    pub mode: Option<MaskMode>,
    pub invert: Option<bool>,
    pub enabled: Option<bool>,
    pub cuts_layer: Option<bool>,
    /// How sure its track is, from 0 to 1, by the frame of the clip. An empty list forgets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sure: Option<Vec<(i64, f32)>>,
}

/// One caption line, in sequence frames.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptionLine {
    pub start: i64,
    pub duration: i64,
    pub text: String,
    /// Word times in seconds from the start of the line.
    #[serde(default)]
    pub words: Vec<Word>,
}

/// Every change to a project. The interface, the assistant, scripts and the MCP server all use
/// these, so each one can be undone, recorded and replayed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    RenameProject { name: String },
    SetNotes { notes: String },

    AddMedia { #[serde(deserialize_with = "item_from_outside")] item: Box<MediaItem> },
    UpdateMedia { id: Id, patch: Box<MediaPatch> },
    /// Also removes clips that use it.
    RemoveMedia { id: Id },
    AddBin { name: String, #[serde(default)] parent: Option<Id> },
    RenameBin { id: Id, name: String },
    /// Items inside move to the parent bin.
    RemoveBin { id: Id },

    AddSequence { name: String, #[serde(default)] settings: Option<SequenceSettings> },
    DuplicateSequence { id: Id, #[serde(default)] name: Option<String> },
    RenameSequence { id: Id, name: String },
    RemoveSequence { id: Id },
    SetActiveSequence { id: Id },
    /// A new frame rate keeps every cut at the same time in seconds.
    SetSequenceSettings { id: Id, settings: SequenceSettings },
    SetMarks { sequence: Id, #[serde(default)] mark_in: Option<i64>, #[serde(default)] mark_out: Option<i64> },
    AddMarker { sequence: Id, frame: i64, name: String, #[serde(default)] note: String, #[serde(default)] color: u8, #[serde(default)] duration: i64 },
    UpdateMarker { id: Id, #[serde(default)] frame: Option<i64>, #[serde(default)] name: Option<String>, #[serde(default)] note: Option<String>, #[serde(default)] color: Option<u8>, #[serde(default)] duration: Option<i64> },
    RemoveMarker { id: Id },

    /// Pins words to a frame. Whoever holds that part of the film reads them at their next step. `by` is filled in by the app.
    AddNote { sequence: Id, frame: i64, text: String, #[serde(default)] by: String },
    /// Adds an answer under a note. `by` is filled in by the app.
    AnswerNote { id: Id, text: String, #[serde(default)] by: String },
    UpdateNote { id: Id, #[serde(default)] frame: Option<i64>, #[serde(default)] text: Option<String> },
    RemoveNote { id: Id },

    /// A scene is a named range of the film. Scenes never overlap and need not cover the film. A scene that lands between
    /// two scenes of one chapter belongs to that chapter.
    AddScene { sequence: Id, start: i64, duration: i64, name: String, #[serde(default)] chapter: Option<Id> },
    UpdateScene { id: Id, patch: ScenePatch },
    /// Removes the scene, not the clips in its range.
    RemoveScene { id: Id },
    /// Cuts a scene in two at a frame inside it. The second part is new.
    SplitScene { id: Id, frame: i64 },
    /// Joins a scene with the one after it. The name and the chapter of the first stay.
    JoinScenes { first: Id },
    /// Starts a chapter at a scene. It takes that scene and the ones after it, up to the next chapter or the end of the chapter it was in.
    AddChapter { sequence: Id, name: String, first_scene: Id },
    UpdateChapter { id: Id, name: String },
    /// The scenes join the chapter before them, or have none when no chapter is before them.
    RemoveChapter { id: Id },
    /// Replaces all chapters and scenes. Ids that the sequence does not have yet are numbers of your choice: a scene names its
    /// chapter by the id given in the same call, and both get real ids.
    SetScenes { sequence: Id, #[serde(default)] chapters: Vec<Chapter>, scenes: Vec<Scene> },

    /// Writes fields of the treatment. `seen` is the `rev` that was read, 0 when there was none. `app` and `sign` belong to the
    /// app and are no part of the JSON, here and below.
    SetTreatment { patch: Box<TreatmentPatch>, #[serde(default)] seen: u32, #[serde(skip)] app: Option<Box<ByApp>>, #[serde(skip)] sign: Sign },
    /// Writes one card, or makes it when it has no id. `card.which` is footage, scene, shot, cast or finding. `seen` is the
    /// `rev` that was read. For a shot that is the one of its scene card.
    SetCard { card: Box<CardPatch>, #[serde(default)] seen: u32, #[serde(skip)] app: Option<Box<ByApp>>, #[serde(skip)] sign: Sign },
    /// Takes away a card of any kind, or one shot of a scene card. The timeline stays as it is.
    RemoveCard { id: Id, #[serde(default)] seen: u32, #[serde(skip)] sign: Sign },
    /// The scene cards in a new order. Every one must be named. The timeline stays as it is.
    OrderScenes { ids: Vec<Id>, #[serde(skip)] sign: Sign },
    /// Ties the papers to another sequence, such as a new cut of the film. A card and a shot go on naming their scene and their
    /// clip where the other sequence has the same one. A card without its scene there is planned again.
    MovePapers { sequence: Id },
    /// The colours, typefaces and logo that titles take, or null for none.
    SetBrand { brand: Option<Box<Brand>> },
    /// Notes from which film a sequence was made, or null.
    SetMain { sequence: Id, main: Option<Origin> },

    /// `index` counts among tracks of the same kind. `role` is the group: caption, title, look, picture, voice, music or sound.
    AddTrack { sequence: Id, kind: TrackKind, #[serde(default)] name: Option<String>, #[serde(default)] index: Option<usize>, #[serde(default)] role: Option<TrackRole> },
    RemoveTrack { id: Id },
    MoveTrack { id: Id, index: usize },
    UpdateTrack { id: Id, patch: TrackPatch },

    AddClip { track: Id, clip: Box<NewClip>, #[serde(default)] placement: Placement },
    /// Places picture and sound of a media item, linked, on a video and an audio track.
    AddMediaClip {
        media: Id,
        #[serde(default)] video_track: Option<Id>,
        #[serde(default)] audio_track: Option<Id>,
        #[serde(default)] start: i64,
        #[serde(default)] src_in: f64,
        /// Source seconds. The rest of the source when absent.
        #[serde(default)] src_out: Option<f64>,
        #[serde(default)] placement: Placement,
    },
    RemoveClips { ids: Vec<Id>, #[serde(default)] ripple: bool, #[serde(default = "yes")] linked: bool },
    /// `track_delta` counts tracks of the same kind, up is positive for video.
    MoveClips { ids: Vec<Id>, delta: i64, #[serde(default)] track_delta: i32, #[serde(default)] placement: Placement, #[serde(default = "yes")] linked: bool },
    /// Copies clips to a new start. The earliest clip lands on `at`.
    CopyClips { ids: Vec<Id>, at: i64, #[serde(default)] track_delta: i32, #[serde(default)] placement: Placement },
    /// Cuts the given clips, or every clip under `frame` on unlocked tracks.
    Split { sequence: Id, frame: i64, #[serde(default)] ids: Vec<Id> },
    /// Moves one edge to a sequence frame. Ripple closes or opens the space after it.
    Trim { id: Id, edge: Edge, to: i64, #[serde(default)] ripple: bool, #[serde(default = "yes")] linked: bool },
    /// Moves the cut between a clip and the next one.
    Roll { left: Id, to: i64, #[serde(default = "yes")] linked: bool },
    /// Changes which part of the source shows. Seconds.
    Slip { id: Id, seconds: f64, #[serde(default = "yes")] linked: bool },
    /// Moves a clip between its neighbours, which give and take the time.
    Slide { id: Id, delta: i64, #[serde(default = "yes")] linked: bool },
    /// Removes `[from, to)` from every sync track and closes the space.
    Extract { sequence: Id, from: i64, to: i64 },
    /// Clears `[from, to)` on the given tracks, or all unlocked ones, and leaves the space.
    Lift { sequence: Id, from: i64, to: i64, #[serde(default)] tracks: Vec<Id> },
    /// Closes the empty space at `frame`.
    CloseGap { track: Id, frame: i64 },
    CloseAllGaps { track: Id },
    /// Opens empty space on every sync track.
    InsertSpace { sequence: Id, at: i64, frames: i64 },
    UpdateClips { ids: Vec<Id>, patch: Box<ClipPatch> },
    /// The clip keeps its source range and changes length, unless `keep_length`.
    SetSpeed { id: Id, speed: Speed, #[serde(default)] ripple: bool, #[serde(default)] keep_length: bool, #[serde(default = "yes")] linked: bool },
    Group { ids: Vec<Id> },
    Ungroup { ids: Vec<Id> },
    Link { ids: Vec<Id> },
    Unlink { ids: Vec<Id> },
    /// Replaces clips with one compound clip that opens as its own sequence. With `title` the clips become the layers of one title.
    Nest { ids: Vec<Id>, name: String, #[serde(default)] title: bool },
    /// Puts the clips of a compound clip or a title back on the timeline, on its own track and on tracks above it.
    Unnest { clip: Id },
    /// Places a title as one clip. Its layers lie inside it. The first id made is the clip, then the sequence that holds the layers.
    AddTitle { track: Id, start: i64, #[serde(default)] name: String, layers: Vec<TitleLayer>, #[serde(default)] placement: Placement },
    /// Changes the words of a title. Without `layer` it is the first text layer, counted from the lowest. Also works on a plain text clip.
    SetTitleText { clip: Id, text: String, #[serde(default)] layer: Option<Id> },
    /// Copies look, sound and motion settings from one clip to others.
    PasteAttributes { from: Id, to: Vec<Id>, #[serde(default)] parts: Vec<String> },

    /// See the param paths on `Clip`. Creates the param when needed.
    SetParam { clip: Id, path: String, value: Value },
    /// `frame` counts from the start of the clip.
    SetKey { clip: Id, path: String, frame: i64, value: Value, #[serde(default)] ease: Option<Ease> },
    RemoveKey { clip: Id, path: String, frame: i64 },
    MoveKey { clip: Id, path: String, from: i64, to: i64 },
    SetEase { clip: Id, path: String, #[serde(default)] frame: Option<i64>, ease: Ease },
    ClearKeys { clip: Id, path: String },
    SetExpression { clip: Id, path: String, #[serde(default)] expression: Option<String> },
    /// Same paths for a track or master strip: `volume`, `pan`, `fx.<id>.<key>`. Keys use sequence frames.
    SetStripParam { target: Target, path: String, value: Value, #[serde(default)] frame: Option<i64>, #[serde(default)] ease: Option<Ease> },

    AddEffect { target: Target, kind: String, #[serde(default)] params: ParamMap, #[serde(default)] index: Option<usize> },
    RemoveEffect { effect: Id },
    MoveEffect { effect: Id, index: usize },
    EnableEffect { effect: Id, enabled: bool },
    SetEffectMasks { effect: Id, masks: Vec<Id> },
    AddMask { clip: Id, shape: MaskShape, #[serde(default)] params: ParamMap, #[serde(default)] patch: MaskPatch },
    UpdateMask { id: Id, patch: MaskPatch },
    RemoveMask { id: Id },
    SetGraph { clip: Id, #[serde(default)] graph: Option<Arc<Graph>> },

    /// Needs at least one side. Two sides must be next to each other.
    AddTransition { track: Id, kind: String, #[serde(default)] left: Option<Id>, #[serde(default)] right: Option<Id>, duration: i64, #[serde(default)] align: Align, #[serde(default)] ease: Option<Ease>, #[serde(default)] params: ParamMap },
    UpdateTransition { id: Id, #[serde(default)] kind: Option<String>, #[serde(default)] duration: Option<i64>, #[serde(default)] align: Option<Align>, #[serde(default)] ease: Option<Ease>, #[serde(default)] params: Option<ParamMap> },
    RemoveTransition { id: Id },

    AddMulticam { name: String, angles: Vec<Angle>, #[serde(default)] audio_angle: Option<usize> },
    /// `audio_angle` names the camera that is heard. Null lets the sound follow the picture, and left out it stays as it is.
    UpdateMulticam { id: Id, #[serde(default)] angles: Option<Vec<Angle>>, #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")] audio_angle: Option<Option<usize>> },
    /// Cuts to another angle at a frame, from there to the end of the clip.
    SwitchAngle { clip: Id, frame: i64, angle: usize },

    /// Replaces the lines of a caption track, or makes a new one.
    SetCaptions { sequence: Id, #[serde(default)] track: Option<Id>, #[serde(default)] name: Option<String>, lines: Vec<CaptionLine>, #[serde(default)] style: ParamMap },
    /// Edits the text of a caption and refits its word times.
    SetCaptionText { clip: Id, text: String },

    /// Runs a command whose ripple goes on past a clip that is in the way. That clip and the ones behind it then come late, so
    /// picture and sound can get out of step. Without this a ripple stops there.
    GoOn { command: Box<Command> },
    /// Brings clips back in step with the picture or sound they are linked to, by moving the one that nothing else holds.
    PutInStep { ids: Vec<Id> },

    /// Several commands as one undo step. Stops and restores everything if one fails.
    Batch { label: String, commands: Vec<Command> },
}

impl Command {
    /// Writes the real author into commands that name one, so nobody can sign for somebody else.
    pub fn signed(self, who: &str) -> Command {
        self.signed_with(&Sign { who: who.into(), time: 0, rev: 0 })
    }

    pub(crate) fn signed_with(mut self, by_whom: &Sign) -> Command {
        match &mut self {
            Command::AddNote { by, .. } | Command::AnswerNote { by, .. } => *by = by_whom.who.clone(),
            Command::SetTreatment { sign, .. } | Command::SetCard { sign, .. } | Command::RemoveCard { sign, .. } | Command::OrderScenes { sign, .. } => *sign = by_whom.clone(),
            Command::Batch { commands, .. } => *commands = std::mem::take(commands).into_iter().map(|c| c.signed_with(by_whom)).collect(),
            Command::GoOn { command } => **command = std::mem::replace(&mut **command, Command::Batch { label: String::new(), commands: vec![] }).signed_with(by_whom),
            _ => {}
        }
        self
    }

    /// Writes a card. `seen` is the `rev` that was read, 0 for a new card.
    pub fn card(card: CardPatch, seen: u32) -> Command {
        Command::SetCard { card: Box::new(card), seen, app: None, sign: Sign::default() }
    }

    /// Writes fields of the treatment. `seen` is the `rev` that was read, 0 when there was none.
    pub fn treatment(patch: TreatmentPatch, seen: u32) -> Command {
        Command::SetTreatment { patch: Box::new(patch), seen, app: None, sign: Sign::default() }
    }

    /// The same command with what only the app may write. It is written whatever `seen` says.
    pub fn by_app(mut self, what: ByApp) -> Command {
        if let Command::SetTreatment { app, .. } | Command::SetCard { app, .. } = &mut self {
            *app = Some(Box::new(what));
        }
        self
    }

    /// What the undo menu shows.
    pub fn label(&self) -> String {
        match self {
            Command::Batch { label, .. } => return label.clone(),
            Command::GoOn { command } => return command.label(),
            Command::SetActiveSequence { .. } => return "Go to another sequence".into(),
            Command::Nest { title: true, .. } => return "Make one title".into(),
            Command::Nest { .. } => return "Put clips into a sequence".into(),
            Command::Unnest { .. } => return "Take clips out of a sequence".into(),
            Command::UpdateMulticam { .. } => return "Change cameras".into(),
            _ => {}
        }
        let v = serde_json::to_value(self).ok();
        let op = v.as_ref().and_then(|v| v.get("op")).and_then(|v| v.as_str()).unwrap_or("edit").replace('_', " ");
        let op = op.strip_prefix("update ").map_or(op.clone(), |rest| format!("change {rest}"));
        let mut c = op.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }
}

pub const COMMON_RATES: [(&str, Rate); 8] = [
    ("23.976", Rate::new(24000, 1001)),
    ("24", Rate::new(24, 1)),
    ("25", Rate::new(25, 1)),
    ("29.97", Rate::new(30000, 1001)),
    ("30", Rate::new(30, 1)),
    ("50", Rate::new(50, 1)),
    ("59.94", Rate::new(60000, 1001)),
    ("60", Rate::new(60, 1)),
];
