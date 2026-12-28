use crate::consent::Consent;
use crate::papers::Papers;
use crate::time::Rate;
use crate::value::{Param, ParamMap, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub type Id = u64;

pub const FORMAT_VERSION: u32 = 1;

/// The format of the file of a film that holds papers or consents.
pub const PAPERS_FORMAT: u32 = 2;

/// No clip ends after this frame: 100 hours at 240 frames a second.
pub const MAX_FRAMES: i64 = 100 * 3600 * 240;

/// Times in a source are at most this many seconds away from its start.
pub const MAX_SECONDS: f64 = 1e12;

/// The longest clip with a speed curve. Its source times are summed up frame by frame.
pub const MAX_CURVE_FRAMES: i64 = 4_000_000;

fn yes() -> bool {
    true
}
fn is_true(v: &bool) -> bool {
    *v
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn is_plain(v: &Speed) -> bool {
    *v == Speed::default()
}
fn one() -> f64 {
    1.0
}
fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// A whole project. Cloning is cheap: items are shared until they change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub next_id: Id,
    pub media: Vec<Arc<MediaItem>>,
    #[serde(default)]
    pub bins: Vec<Bin>,
    pub sequences: Vec<Arc<Sequence>>,
    #[serde(default)]
    pub multicams: Vec<Arc<Multicam>>,
    pub active_sequence: Id,
    #[serde(default)]
    pub notes: String,
    /// Names the film for things kept outside its file, such as versions. Empty until one is kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uid: String,
    /// Treatment, shot list, scene cards, cast and findings. See `papers`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub papers: Option<Arc<Papers>>,
    /// Copies of what people allowed, to show them. They open nothing. See `consent`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consents: Vec<Arc<Consent>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<Arc<Brand>>,
}

/// The colours, typefaces and logo of whoever the film is for. A copy, so that a film opens on another computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brand {
    /// The folder of the kit it was copied from.
    pub id: String,
    pub name: String,
    pub colours: BrandColours,
    pub heading: BrandFont,
    pub body: BrandFont,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<BrandLogo>,
    /// The title asset used for names of people.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lower_third: String,
}

/// As #rrggbb.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrandColours {
    pub main: String,
    pub second: String,
    pub dark: String,
    pub light: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrandFont {
    pub family: String,
    /// The font file. Empty for a typeface that comes with the app.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// 100 to 900. 0 leaves it to the title.
    #[serde(skip_serializing_if = "is_no_weight")]
    pub weight: u16,
}

fn is_no_weight(v: &u16) -> bool {
    *v == 0
}

/// Picture files. An empty one is not there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrandLogo {
    pub on_light: String,
    pub on_dark: String,
    /// Free space around it, as a part of its height.
    pub space: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bin {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub parent: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaInfo {
    pub duration: f64,
    /// Size of the picture as it is seen: turned upright, with square pixels.
    pub width: u32,
    pub height: u32,
    pub rate: Rate,
    /// Clockwise degrees stored in the file: 0, 90, 180 or 270. Width and height already follow it.
    pub rotation: i32,
    pub has_video: bool,
    pub has_audio: bool,
    pub has_alpha: bool,
    pub channels: u32,
    pub sample_rate: u32,
    pub video_codec: String,
    pub audio_codec: String,
    pub pixel_format: String,
    pub color_primaries: String,
    pub color_transfer: String,
    pub color_space: String,
    pub full_range: bool,
    pub bit_rate: u64,
    pub container: String,
    pub size_bytes: u64,
    /// Timecode of the first frame.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<StartTime>,
    /// When it was recorded, as the file says: `2026-03-14T09:26:53+01:00`, without an offset when the file gives none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded: Option<String>,
    /// Name of the tape or card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reel: Option<String>,
}

/// Where a recording begins on the clock it carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartTime {
    /// Frames from zero. A sound file counts in samples.
    pub count: i64,
    /// Frames or samples per second.
    pub rate: Rate,
    /// Drop frame: some numbers are left out, so that the timecode follows the clock.
    #[serde(default, skip_serializing_if = "is_false")]
    pub drop: bool,
}

impl StartTime {
    pub fn seconds(&self) -> f64 {
        self.rate.seconds(self.count)
    }

    /// The timecode as the recording shows it. A sound file has no frames, so its timecode is counted at `rate`.
    pub fn text(&self, rate: Rate) -> String {
        if self.rate.fps() > 1000.0 {
            // A recorder rounds to samples, so a start may lie one sample before its frame.
            return rate.timecode(rate.frames_floor(self.rate.seconds(self.count + 1)));
        }
        match self.rate.nominal() {
            _ if !self.drop => Rate::new(self.rate.nominal() as u32, 1).timecode(self.count),
            n => Rate::new(n as u32 * 1000, 1001).timecode(self.count),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: Id,
    pub name: String,
    /// Absolute, or relative to the project file.
    pub path: String,
    pub kind: MediaKind,
    pub info: MediaInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bin: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// 0 to 5.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rating: u8,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub label: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<Arc<Transcript>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis: Option<Arc<Analysis>>,
    /// Where an asset came from and its licence, for credits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<Credit>,
    /// The file is still being made by a service. Written by the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<Arc<Waiting>>,
    /// How the camera coded the picture, when that is not what the file says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<InputColor>,
    /// Seconds added to every source time where the file is opened, after another recording of the same shot took its place.
    /// Written by the app.
    #[serde(default, skip_serializing_if = "is_no_time")]
    pub offset: f64,
    /// Whether a real person can be known in it. Written by the app after the person's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<Rights>,
}

fn is_no_time(v: &f64) -> bool {
    *v == 0.0
}

/// A request to a service whose file has not come yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Waiting {
    pub service: String,
    pub model: String,
    /// The number that the service gave it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    pub asked_for: AskedFor,
    /// Seconds since 1970.
    pub asked: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
    pub state: WaitState,
    /// Why it failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitState {
    #[default]
    Asked,
    Running,
    Fetching,
    Failed,
    /// It is not known whether the service took the request. It is never sent again by itself.
    Unsure,
}

/// What a service was asked to make.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AskedFor {
    /// Picture, video, voice, music or sound.
    pub what: String,
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub voice: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<SentFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentFile {
    pub role: FileRole,
    /// The media item, or 0 for a file that is not in the film.
    #[serde(default)]
    pub media: Id,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    FirstPicture,
    LastPicture,
    Likeness,
    Voice,
    Motion,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Price {
    pub amount: f64,
    /// Such as USD.
    pub currency: String,
    /// The day the price was read, as 2026-12-24.
    pub as_of: String,
}

/// How a camera coded the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputColor {
    Rec709,
    #[serde(rename = "slog3_sgamut3_cine")]
    SLog3SGamut3Cine,
    #[serde(rename = "slog3_sgamut3")]
    SLog3SGamut3,
    #[serde(rename = "logc3")]
    LogC3 { ei: u16 },
    #[serde(rename = "logc4")]
    LogC4,
    #[serde(rename = "vlog")]
    VLog,
    #[serde(rename = "canon_log2")]
    CanonLog2,
    #[serde(rename = "canon_log3")]
    CanonLog3,
    AppleLog,
    Hlg,
    Pq,
    Linear,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rights {
    pub shows: Likeness,
    /// The number of a `Consent`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent: Option<Id>,
}

/// The person's answer to "Is this a real person?", also for a voice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Likeness {
    #[default]
    NotAsked,
    RealPerson,
    /// A drawn figure or a made voice.
    Invented,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Credit {
    pub author: String,
    pub license: String,
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transcript {
    pub language: String,
    pub words: Vec<Word>,
    /// Name of the engine that wrote it, or "imported".
    pub engine: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Word {
    pub text: String,
    /// Seconds in the media, or in the clip for captions.
    pub start: f64,
    pub end: f64,
    pub confidence: f32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub speaker: String,
}

/// What the local analysers found in a media file. Times are media seconds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Analysis {
    pub shots: Vec<Shot>,
    /// Integrated loudness in LUFS.
    pub loudness: Option<f64>,
    pub silences: Vec<[f64; 2]>,
    pub beats: Vec<f64>,
    /// First beats of bars.
    pub downbeats: Vec<f64>,
    pub bpm: Option<f64>,
    /// How clear the beat is, 0 to 1. Speech and ambience stay under 0.3.
    pub beat_confidence: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shot {
    pub start: f64,
    pub end: f64,
    /// 0 to 1.
    pub brightness: f32,
    pub motion: f32,
    pub sharpness: f32,
    pub colorfulness: f32,
    /// Mean colour, 0 to 1.
    pub color: [f32; 3],
    /// Focus of interest, 0 to 1 across the frame.
    pub focus: [f32; 2],
    /// Faces as `[x, y, w, h]`, 0 to 1.
    pub faces: Vec<[f32; 4]>,
    pub camera: String,
    pub tags: Vec<String>,
    /// 0 to 1, higher is a better pick.
    pub score: f32,
    /// A compact visual descriptor for search and matching.
    pub descriptor: Vec<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    #[default]
    Rec709,
    Hdr10,
    Hlg,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SequenceSettings {
    pub width: u32,
    pub height: u32,
    pub rate: Rate,
    pub sample_rate: u32,
    #[serde(default)]
    pub color: ColorMode,
    /// Blend in scene-linear light instead of display values.
    #[serde(default)]
    pub linear_blending: bool,
    #[serde(default = "black")]
    pub background: String,
}

fn black() -> String {
    "#000000".into()
}

impl Default for SequenceSettings {
    fn default() -> Self {
        SequenceSettings { width: 1920, height: 1080, rate: Rate::new(30, 1), sample_rate: 48000, color: ColorMode::Rec709, linear_blending: false, background: black() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    pub id: Id,
    pub name: String,
    pub settings: SequenceSettings,
    /// Bottom to top for video, top to bottom for audio. Kinds may be mixed in the list.
    pub tracks: Vec<Arc<Track>>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub mark_in: Option<i64>,
    #[serde(default)]
    pub mark_out: Option<i64>,
    /// Master bus: `volume` in dB plus effects.
    #[serde(default)]
    pub master: ChannelStrip,
    /// In the order of the first scene of each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<Chapter>,
    /// Sorted by start and never overlapping. They need not cover the film.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<Scene>,
    /// This sequence is one title: a clip that shows it is a title, and its tracks are the layers of that title.
    #[serde(default, skip_serializing_if = "is_false")]
    pub title: bool,
    /// Words pinned to frames, sorted by frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    /// Set on a copy in another shape or length: the main film it was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<Origin>,
}

/// The main film that a sequence was made from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Origin {
    pub sequence: Id,
    /// Finger print of the main film when the copy was made. See `Project::print_of`.
    pub print: String,
    /// What was made different on purpose, such as "9:16" or "15 seconds".
    pub differs: Vec<String>,
}

fn person() -> String {
    crate::editor::PERSON.into()
}
fn is_person(v: &String) -> bool {
    v == crate::editor::PERSON
}

/// Words pinned to a frame: from the person to whoever holds that part of the film, or from an agent to the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: Id,
    pub frame: i64,
    pub text: String,
    /// "user" for the person, "assistant", or the name of an agent.
    #[serde(default = "person", skip_serializing_if = "is_person")]
    pub by: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<NoteAnswer>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteAnswer {
    #[serde(default = "person", skip_serializing_if = "is_person")]
    pub by: String,
    pub text: String,
}

/// A run of neighbouring scenes with a name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chapter {
    pub id: Id,
    pub name: String,
}

/// A named range of the film, in sequence frames.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    pub id: Id,
    pub name: String,
    pub start: i64,
    /// At least 1.
    pub duration: i64,
    #[serde(default)]
    pub chapter: Option<Id>,
    #[serde(default)]
    pub note: String,
}

impl Scene {
    pub fn end(&self) -> i64 {
        self.start.saturating_add(self.duration)
    }

    pub fn contains(&self, frame: i64) -> bool {
        frame >= self.start && frame < self.end()
    }
}

/// The group a track belongs to on the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackRole {
    Caption,
    Title,
    Look,
    Picture,
    Voice,
    Music,
    Sound,
}

impl TrackRole {
    /// From the top of the timeline to the bottom.
    pub const ORDER: [TrackRole; 7] = [TrackRole::Caption, TrackRole::Title, TrackRole::Look, TrackRole::Picture, TrackRole::Voice, TrackRole::Music, TrackRole::Sound];

    /// The kind of track that can be in this group.
    pub fn kind(self) -> TrackKind {
        match self {
            TrackRole::Caption => TrackKind::Caption,
            TrackRole::Title | TrackRole::Look | TrackRole::Picture => TrackKind::Video,
            TrackRole::Voice | TrackRole::Music | TrackRole::Sound => TrackKind::Audio,
        }
    }

    /// The name of the group.
    pub fn name(self) -> &'static str {
        match self {
            TrackRole::Caption => "Captions",
            TrackRole::Title => "Titles",
            TrackRole::Look => "Looks",
            TrackRole::Picture => "Pictures",
            TrackRole::Voice => "Voice",
            TrackRole::Music => "Music",
            TrackRole::Sound => "Sound",
        }
    }

    /// The word used in files and by tools: caption, title, look, picture, voice, music or sound.
    pub fn key(self) -> &'static str {
        match self {
            TrackRole::Caption => "caption",
            TrackRole::Title => "title",
            TrackRole::Look => "look",
            TrackRole::Picture => "picture",
            TrackRole::Voice => "voice",
            TrackRole::Music => "music",
            TrackRole::Sound => "sound",
        }
    }

    pub fn from_key(key: &str) -> Option<TrackRole> {
        TrackRole::ORDER.into_iter().find(|r| r.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Audio,
    Caption,
}

/// Volume, pan and effects of a clip, a track or the master bus.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelStrip {
    /// Keys: `volume` (dB, 0 when absent) and `pan` (-1 to 1).
    pub params: ParamMap,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    pub name: String,
    /// The group of the track, when someone set it. `group` works it out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<TrackRole>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// The agent or assistant that set the lock. Empty when the person did.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub locked_by: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub solo: bool,
    /// Video and caption tracks only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Ripple edits on other tracks move this track too.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub sync: bool,
    #[serde(default = "track_height")]
    pub height: f32,
    #[serde(default)]
    pub channel: ChannelStrip,
    /// Default look for clips on a caption track. Keys of the `caption` generator.
    #[serde(default, skip_serializing_if = "ParamMap::is_empty")]
    pub style: ParamMap,
    /// Sorted by start and never overlapping.
    pub clips: Vec<Arc<Clip>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<Transition>,
}

fn track_height() -> f32 {
    64.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Media {
        media: Id,
    },
    /// Titles, shapes, solids, particles and other drawn content. See `registry::generators`.
    Generator {
        kind: String,
    },
    Sequence {
        sequence: Id,
    },
    Multicam {
        multicam: Id,
        angle: usize,
    },
    /// Applies its effects to everything below.
    Adjustment,
    /// Moves the view for clips with `three_d` on tracks below. See `registry::CAMERA`.
    Camera,
    /// Draws nothing. Used as a parent for other clips.
    Null,
    Caption {
        #[serde(default)]
        words: Vec<Word>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameFill {
    /// Repeat the nearest source frame.
    #[default]
    Nearest,
    Blend,
    OpticalFlow,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Speed {
    /// 1 is normal. Never zero or negative; use `reverse` or `freeze`.
    pub rate: f64,
    pub reverse: bool,
    /// Hold the first source frame for the whole clip.
    pub freeze: bool,
    /// Animated rate in clip frames. Replaces `rate` when it has keys.
    pub ramp: Option<Param>,
    pub fill: FrameFill,
    pub keep_pitch: bool,
}

impl Default for Speed {
    fn default() -> Self {
        Speed { rate: one(), reverse: false, freeze: false, ramp: None, fill: FrameFill::Nearest, keep_pitch: true }
    }
}

impl Speed {
    pub fn is_normal(&self) -> bool {
        self.rate == 1.0 && !self.reverse && !self.freeze && self.ramp.as_ref().is_none_or(|r| r.keys.is_empty())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Dissolve,
    Darken,
    Multiply,
    ColorBurn,
    LinearBurn,
    DarkerColor,
    Lighten,
    Screen,
    ColorDodge,
    Add,
    LighterColor,
    Overlay,
    SoftLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
    /// Keep what is below only where this layer is opaque.
    StencilAlpha,
    StencilLuma,
    SilhouetteAlpha,
    SilhouetteLuma,
}

impl Blend {
    pub const ALL: [Blend; 31] = [
        Blend::Normal, Blend::Dissolve, Blend::Darken, Blend::Multiply, Blend::ColorBurn, Blend::LinearBurn, Blend::DarkerColor,
        Blend::Lighten, Blend::Screen, Blend::ColorDodge, Blend::Add, Blend::LighterColor, Blend::Overlay, Blend::SoftLight,
        Blend::HardLight, Blend::VividLight, Blend::LinearLight, Blend::PinLight, Blend::HardMix, Blend::Difference,
        Blend::Exclusion, Blend::Subtract, Blend::Divide, Blend::Hue, Blend::Saturation, Blend::Color, Blend::Luminosity,
        Blend::StencilAlpha, Blend::StencilLuma, Blend::SilhouetteAlpha, Blend::SilhouetteLuma,
    ];

    pub fn key(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
    }

    pub fn label(self) -> String {
        let k = self.key().replace('_', " ").replace("color", "colour");
        let mut c = k.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub id: Id,
    pub kind: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default)]
    pub params: ParamMap,
    /// Limits the effect to these masks of the clip.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MaskShape {
    Rectangle,
    Ellipse,
    /// Points as `[x, y, in_x, in_y, out_x, out_y]`, 0 to 1 across the layer, tangents relative.
    Path { points: Vec<[f64; 6]>, closed: bool },
    /// The alpha or brightness of another clip in the same sequence.
    Matte { clip: Id, luma: bool },
    /// Person or subject found by the background remover.
    Subject,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskMode {
    #[default]
    Add,
    Subtract,
    Intersect,
}

/// Param keys: `center` and `size` (0 to 1 across the layer), `rotation`, `feather` (pixels),
/// `expand` (pixels), `opacity`, `roundness`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub id: Id,
    pub name: String,
    pub shape: MaskShape,
    #[serde(default)]
    pub mode: MaskMode,
    #[serde(default, skip_serializing_if = "is_false")]
    pub invert: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// When false the mask is only used by effects that name it.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub cuts_layer: bool,
    #[serde(default)]
    pub params: ParamMap,
    /// How sure the track of the mask is, from 0 to 1, by the frame of the clip. Empty when nothing was tracked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sure: Vec<(i64, f32)>,
}

/// A node graph that replaces the effect stack of a clip.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub output: Id,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: Id,
    pub kind: NodeKind,
    #[serde(default)]
    pub params: ParamMap,
    /// Ids of the nodes that feed each input.
    #[serde(default)]
    pub inputs: Vec<Option<Id>>,
    pub position: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// The clip's own picture.
    Source,
    /// Everything below the clip.
    Backdrop,
    Effect(String),
    Generator(String),
    /// Inputs: base, layer, optional matte. Params: `mode`, `mix`.
    Merge,
    /// Turns a picture into a matte. Params: `channel` (alpha, luma, red, green, blue), `invert`.
    Matte,
}

/// Param paths: `transform.*`, `content.*`, `audio.*`, `fx.<id>.*`, `audiofx.<id>.*`, `mask.<id>.*`, `node.<id>.*`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Id,
    pub name: String,
    /// Sequence frames.
    pub start: i64,
    pub duration: i64,
    pub content: Content,
    /// Seconds into the source where the clip begins.
    #[serde(default)]
    pub src_in: f64,
    #[serde(default, skip_serializing_if = "is_plain")]
    pub speed: Speed,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub label: u8,
    /// See `registry::TRANSFORM`.
    #[serde(default, skip_serializing_if = "ParamMap::is_empty")]
    pub transform: ParamMap,
    /// Settings of a generator, camera or caption.
    #[serde(default, skip_serializing_if = "ParamMap::is_empty")]
    pub params: ParamMap,
    #[serde(default)]
    pub blend: Blend,
    #[serde(default, skip_serializing_if = "is_false")]
    pub three_d: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub motion_blur: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Mask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<Arc<Graph>>,
    /// Param keys: `volume` (dB), `pan`, `fade_in` and `fade_out` (frames).
    #[serde(default)]
    pub audio: ChannelStrip,
    /// Clips with the same link are the picture and sound of one source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// Why the assistant or an agent placed this clip.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The clip that this one was cut off, and how many frames of it came before. Noise, particles and shakes go on from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_from: Option<(Id, i64)>,
    /// The library title this was drawn from, so that it can be drawn again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Arc<Made>>,
}

/// What a title was drawn from. Whether it still looks like that is found by drawing it again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Made {
    /// The id in the library.
    pub asset: String,
    /// What was filled in, by the names of the fields.
    pub fields: BTreeMap<String, String>,
    pub frames: i64,
    /// The size of the film it was drawn for.
    pub size: [u32; 2],
    /// The id of the brand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brand: Option<String>,
    /// For a title whose layers are clips of one group: the number of this layer, from 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<u16>,
}

/// A transition at a cut. With one side missing it fades from or to nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub id: Id,
    pub kind: String,
    #[serde(default)]
    pub left: Option<Id>,
    #[serde(default)]
    pub right: Option<Id>,
    pub duration: i64,
    #[serde(default)]
    pub align: Align,
    #[serde(default)]
    pub ease: crate::value::Ease,
    #[serde(default)]
    pub params: ParamMap,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Center,
    /// Starts at the cut.
    Start,
    /// Ends at the cut.
    End,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub id: Id,
    pub frame: i64,
    #[serde(default)]
    pub duration: i64,
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub color: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Multicam {
    pub id: Id,
    pub name: String,
    pub angles: Vec<Angle>,
    /// Index of the angle whose sound is used. None follows the picture.
    #[serde(default)]
    pub audio_angle: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Angle {
    pub name: String,
    pub media: Id,
    /// Media seconds that line up with the start of the multicam.
    pub offset: f64,
    /// How sure the match by sound was, from 0 to 1. None when the sound did not decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sure: Option<f32>,
}

/// A text as the name of what shows it: in one line, and cut after a whole word when it is long.
pub fn short_name(text: &str) -> String {
    const LONG: usize = 40;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= LONG {
        return line;
    }
    // One more letter shows whether a word ends exactly there.
    let head: String = line.chars().take(LONG).collect();
    let whole = head.rfind(' ').map(|i| &head[..i]).filter(|w| w.chars().count() >= LONG / 3);
    let cut = whole.map_or_else(|| line.chars().take(LONG - 1).collect(), |w| w.trim_end_matches([',', ';', ':', '-']).trim_end().to_string());
    format!("{cut}…")
}

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        Self::with_settings(name, SequenceSettings::default())
    }

    /// Starts with one sequence that has two video and two audio tracks.
    pub fn with_settings(name: impl Into<String>, settings: SequenceSettings) -> Self {
        let mut p = Project {
            version: FORMAT_VERSION,
            name: name.into(),
            next_id: 1,
            media: vec![],
            bins: vec![],
            sequences: vec![],
            multicams: vec![],
            active_sequence: 0,
            notes: String::new(),
            uid: String::new(),
            papers: None,
            consents: vec![],
            brand: None,
        };
        let seq = p.blank_sequence("Main", settings);
        p.active_sequence = seq.id;
        p.sequences.push(Arc::new(seq));
        p
    }

    pub fn new_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn blank_sequence(&mut self, name: &str, settings: SequenceSettings) -> Sequence {
        let id = self.new_id();
        let tracks = [(TrackKind::Video, "V1"), (TrackKind::Video, "V2"), (TrackKind::Audio, "A1"), (TrackKind::Audio, "A2")]
            .into_iter()
            .map(|(kind, name)| Arc::new(Track::new(self.new_id(), kind, name)))
            .collect();
        Sequence { id, name: name.into(), settings, tracks, markers: vec![], mark_in: None, mark_out: None, master: ChannelStrip::default(), chapters: vec![], scenes: vec![], title: false, notes: vec![], main: None }
    }

    pub fn media(&self, id: Id) -> Option<&Arc<MediaItem>> {
        self.media.iter().find(|m| m.id == id)
    }

    pub fn sequence(&self, id: Id) -> Option<&Arc<Sequence>> {
        self.sequences.iter().find(|s| s.id == id)
    }

    pub fn active(&self) -> &Arc<Sequence> {
        self.sequence(self.active_sequence).unwrap_or(&self.sequences[0])
    }

    /// Finger print of what a sequence shows, with the titles and compound clips inside it. Its name, its marked range, its
    /// notes and what it was made from do not count. The same on every computer.
    pub fn print_of(&self, sequence: Id) -> String {
        let mut todo = vec![sequence];
        let mut at = 0;
        // FNV-1a, 64 bit.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        while let Some(&id) = todo.get(at) {
            at += 1;
            let Some(s) = self.sequence(id) else { continue };
            todo.extend(s.nested().filter(|n| !todo.contains(n)).collect::<std::collections::BTreeSet<_>>());
            let shown = serde_json::to_vec(&(&s.settings, &s.tracks, &s.master, &s.scenes)).unwrap_or_default();
            shown.iter().for_each(|b| h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
        }
        format!("{h:016x}")
    }

    pub fn multicam(&self, id: Id) -> Option<&Arc<Multicam>> {
        self.multicams.iter().find(|m| m.id == id)
    }

    /// The sequence and track that hold a clip.
    pub fn find_clip(&self, id: Id) -> Option<(&Arc<Sequence>, &Arc<Track>, &Arc<Clip>)> {
        self.sequences.iter().find_map(|s| s.find_clip(id).map(|(t, c)| (s, t, c)))
    }

    /// Length of a clip's source in seconds, or None when it has no natural end.
    pub fn source_duration(&self, content: &Content) -> Option<f64> {
        match content {
            Content::Media { media } => self.media(*media).filter(|m| m.kind != MediaKind::Image).map(|m| m.info.duration),
            Content::Sequence { sequence } => self.sequence(*sequence).map(|s| s.settings.rate.seconds(s.duration())),
            Content::Multicam { multicam, angle } => {
                let a = self.multicam(*multicam)?.angles.get(*angle)?;
                Some((self.media(a.media)?.info.duration - a.offset).max(0.0))
            }
            _ => None,
        }
    }

    /// The sequence behind a clip that is one title.
    pub fn title_of(&self, clip: &Clip) -> Option<&Sequence> {
        match clip.content {
            Content::Sequence { sequence } => self.sequence(sequence).map(|s| &**s).filter(|s| s.title),
            _ => None,
        }
    }

    /// The words of a title: its first text layer, counted from the lowest one. Also the words of a plain text clip.
    pub fn title_text(&self, clip: &Clip) -> Option<String> {
        match self.title_of(clip) {
            Some(s) => s.clips().find_map(|(_, c)| c.text()),
            None => clip.text(),
        }
    }

    /// How many layers a title has. Every other clip is one layer.
    pub fn layer_count(&self, clip: &Clip) -> usize {
        self.title_of(clip).map_or(1, |s| s.clips().count())
    }

    /// The group that gives a clip its colour, with titles of one clip known as titles wherever they lie.
    pub fn clip_role(&self, track: &Track, clip: &Clip) -> TrackRole {
        if self.title_of(clip).is_some() { TrackRole::Title } else { clip_role(track, clip) }
    }

    /// Whether `sequence` already contains `inside`, directly or through nesting.
    pub fn contains_sequence(&self, sequence: Id, inside: Id) -> bool {
        let mut todo = vec![sequence];
        let mut seen = std::collections::HashSet::new();
        while let Some(id) = todo.pop() {
            if id == inside {
                return true;
            }
            if seen.insert(id) {
                todo.extend(self.sequence(id).into_iter().flat_map(|s| s.nested()));
            }
        }
        false
    }
}

impl Sequence {
    pub fn duration(&self) -> i64 {
        self.tracks.iter().filter_map(|t| t.clips.last()).map(|c| c.end()).max().unwrap_or(0)
    }

    pub fn track(&self, id: Id) -> Option<&Arc<Track>> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn tracks_of(&self, kind: TrackKind) -> impl DoubleEndedIterator<Item = &Arc<Track>> {
        self.tracks.iter().filter(move |t| t.kind == kind)
    }

    pub fn find_clip(&self, id: Id) -> Option<(&Arc<Track>, &Arc<Clip>)> {
        self.tracks.iter().find_map(|t| t.clips.iter().find(|c| c.id == id).map(|c| (t, c)))
    }

    pub fn clips(&self) -> impl Iterator<Item = (&Arc<Track>, &Arc<Clip>)> {
        self.tracks.iter().flat_map(|t| t.clips.iter().map(move |c| (t, c)))
    }

    /// Sequences that clips of this one show.
    pub fn nested(&self) -> impl Iterator<Item = Id> {
        self.clips().filter_map(|(_, c)| if let Content::Sequence { sequence } = c.content { Some(sequence) } else { None })
    }

    /// The scene that holds a frame.
    pub fn scene_at(&self, frame: i64) -> Option<&Scene> {
        let i = self.scenes.partition_point(|s| s.end() <= frame);
        self.scenes.get(i).filter(|s| s.start <= frame)
    }

    pub fn scene(&self, id: Id) -> Option<&Scene> {
        self.scenes.iter().find(|s| s.id == id)
    }

    pub fn note(&self, id: Id) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }

    pub fn chapter(&self, id: Id) -> Option<&Chapter> {
        self.chapters.iter().find(|c| c.id == id)
    }

    /// The number of a scene in the film, from 1.
    pub fn scene_number(&self, id: Id) -> Option<usize> {
        self.scenes.iter().position(|s| s.id == id).map(|i| i + 1)
    }

    /// Scenes that have a frame in `[start, end)`.
    pub fn scenes_in(&self, start: i64, end: i64) -> Vec<&Scene> {
        self.scenes.iter().filter(|s| s.start < end && s.end() > start).collect()
    }

    pub fn chapter_of(&self, scene: &Scene) -> Option<&Chapter> {
        scene.chapter.and_then(|id| self.chapter(id))
    }

    /// From the start of the first scene of a chapter to the end of its last, as `[start, end)`.
    pub fn chapter_range(&self, id: Id) -> Option<(i64, i64)> {
        let mut own = self.scenes.iter().filter(|s| s.chapter == Some(id));
        let first = own.next()?;
        Some((first.start, own.last().unwrap_or(first).end()))
    }

    /// The groups that have a track, from the top of the timeline down, each with the places of its tracks in `tracks`,
    /// also from the top down.
    pub fn groups(&self) -> Vec<(TrackRole, Vec<usize>)> {
        let roles: Vec<TrackRole> = self.tracks.iter().map(|t| t.group()).collect();
        TrackRole::ORDER
            .into_iter()
            .filter_map(|r| {
                let mut own: Vec<usize> = (0..roles.len()).filter(|i| roles[*i] == r).collect();
                if r.kind() != TrackKind::Audio {
                    own.reverse();
                }
                (!own.is_empty()).then_some((r, own))
            })
            .collect()
    }

    /// Places in `tracks` of the tracks that have a clip in `[start, end)`.
    pub fn tracks_used(&self, start: i64, end: i64) -> Vec<usize> {
        self.tracks.iter().enumerate().filter(|(_, t)| t.clips.get(t.clips.partition_point(|c| c.end() <= start)).is_some_and(|c| c.start < end)).map(|(i, _)| i).collect()
    }

    /// Video tracks that are drawn, after solo and hide.
    pub fn visible_tracks(&self) -> impl Iterator<Item = &Arc<Track>> {
        let solo = self.tracks_of(TrackKind::Video).any(|t| t.solo);
        self.tracks.iter().filter(move |t| match t.kind {
            TrackKind::Video => !t.hidden && (!solo || t.solo),
            TrackKind::Caption => !t.hidden,
            TrackKind::Audio => false,
        })
    }

    /// Tracks that are heard, after solo and mute. Linked sound lives on audio tracks.
    pub fn audible_tracks(&self) -> impl Iterator<Item = &Arc<Track>> {
        let solo = self.tracks_of(TrackKind::Audio).any(|t| t.solo);
        self.tracks.iter().filter(move |t| t.kind == TrackKind::Audio && !t.muted && (!solo || t.solo))
    }
}

impl Track {
    pub fn new(id: Id, kind: TrackKind, name: impl Into<String>) -> Self {
        Track {
            id,
            kind,
            name: name.into(),
            role: None,
            locked: false,
            locked_by: String::new(),
            muted: false,
            solo: false,
            hidden: false,
            sync: true,
            height: if kind == TrackKind::Caption { 36.0 } else { track_height() },
            channel: ChannelStrip::default(),
            style: ParamMap::new(),
            clips: vec![],
            transitions: vec![],
        }
    }

    /// The name for a sentence: the one somebody gave, or the group for a name such as "V1" that the app made up.
    pub fn shown_name(&self) -> &str {
        let name = self.name.trim();
        let made_up = name.strip_prefix(['V', 'A', 'C']).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if name.is_empty() || made_up { self.group().name() } else { name }
    }

    /// The group of the track: the one that was set, or else worked out from what the track holds and how it is named.
    pub fn group(&self) -> TrackRole {
        if let Some(r) = self.role.filter(|r| r.kind() == self.kind) {
            return r;
        }
        let named = |hints: &[&str]| words_hint(&self.name, hints);
        let all = |f: fn(&Clip) -> bool| !self.clips.is_empty() && self.clips.iter().all(|c| f(c));
        match self.kind {
            TrackKind::Caption => TrackRole::Caption,
            TrackKind::Video => {
                if all(Clip::is_graphic) || named(TITLE_NAMES) && self.clips.iter().all(|c| c.is_title_layer() || matches!(c.content, Content::Sequence { .. })) {
                    TrackRole::Title
                } else if all(|c| matches!(c.content, Content::Adjustment)) || self.clips.is_empty() && named(LOOK_NAMES) {
                    TrackRole::Look
                } else {
                    TrackRole::Picture
                }
            }
            TrackKind::Audio => {
                let by_clips = |hints: &[&str]| !self.clips.is_empty() && self.clips.iter().all(|c| words_hint(&c.name, hints));
                if named(VOICE_NAMES) {
                    TrackRole::Voice
                } else if named(MUSIC_NAMES) {
                    TrackRole::Music
                } else if named(SOUND_NAMES) {
                    TrackRole::Sound
                } else if by_clips(VOICE_NAMES) {
                    TrackRole::Voice
                } else if by_clips(MUSIC_NAMES) {
                    TrackRole::Music
                } else if all(|c| c.link.is_some()) {
                    // The sound that came with the pictures is most often what people say.
                    TrackRole::Voice
                } else {
                    TrackRole::Sound
                }
            }
        }
    }

    pub fn clip_at(&self, frame: i64) -> Option<&Arc<Clip>> {
        let i = self.clips.partition_point(|c| c.end() <= frame);
        self.clips.get(i).filter(|c| c.start <= frame)
    }

    pub fn is_free(&self, start: i64, end: i64, except: &[Id]) -> bool {
        !self.clips.iter().any(|c| !except.contains(&c.id) && c.start < end && c.end() > start)
    }

    /// Frames covered by a transition, as `[start, end)`.
    pub fn transition_span(&self, t: &Transition) -> Option<(i64, i64)> {
        let find = |id: Option<Id>| id.and_then(|id| self.clips.iter().find(|c| c.id == id));
        Some(match (find(t.left), find(t.right)) {
            (Some(l), Some(_)) => {
                let cut = l.end();
                match t.align {
                    Align::Center => (cut - t.duration / 2, cut - t.duration / 2 + t.duration),
                    Align::Start => (cut, cut + t.duration),
                    Align::End => (cut - t.duration, cut),
                }
            }
            (Some(l), None) => (l.end() - t.duration, l.end()),
            (None, Some(r)) => (r.start, r.start + t.duration),
            _ => return None,
        })
    }

    pub fn transition_at(&self, frame: i64) -> Option<(&Transition, f64)> {
        self.transitions.iter().find_map(|t| {
            let (a, b) = self.transition_span(t)?;
            (frame >= a && frame < b).then(|| (t, (frame - a) as f64 / (b - a).max(1) as f64))
        })
    }
}

const TITLE_NAMES: &[&str] = &["title", "text", "credit", "lower", "third", "card"];
const LOOK_NAMES: &[&str] = &["look", "adjustment", "grade", "grading", "colour", "color"];
const VOICE_NAMES: &[&str] = &["voice", "voiceover", "narration", "narrator", "dialogue", "dialog", "speech", "interview", "vo"];
const MUSIC_NAMES: &[&str] = &["music", "score", "song", "soundtrack"];
const SOUND_NAMES: &[&str] = &["sound", "sfx", "fx", "effect", "hit", "riser", "whoosh", "whooshe", "ambience", "ambient", "atmo", "atmosphere", "foley", "natural", "bed", "noise"];

/// Generators that draw the same inside a title as on a track of the film.
pub fn title_layer_kind(kind: &str) -> bool {
    !matches!(kind, "caption" | "waveform")
}

/// True when a name has one of these words, alone or with an s at its end.
fn words_hint(name: &str, hints: &[&str]) -> bool {
    let low = name.to_lowercase();
    low.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).any(|w| hints.contains(&w) || w.strip_suffix('s').is_some_and(|w| hints.contains(&w)))
}

/// The group that gives a clip its colour. A title of one clip is known by the track it lies on; `Project::clip_role`
/// knows it anywhere.
pub fn clip_role(track: &Track, clip: &Clip) -> TrackRole {
    match &clip.content {
        Content::Caption { .. } => TrackRole::Caption,
        Content::Adjustment => TrackRole::Look,
        _ if track.kind == TrackKind::Audio => track.group(),
        _ if clip.is_text() => TrackRole::Title,
        Content::Sequence { .. } if track.group() == TrackRole::Title => TrackRole::Title,
        _ => TrackRole::Picture,
    }
}

/// Seconds of source reached at each clip frame, for ramps.
#[derive(Clone, Debug)]
pub struct TimeMap {
    base: f64,
    table: Vec<f64>,
    rate: f64,
    fps: f64,
    freeze: bool,
}

impl TimeMap {
    /// Source seconds at a clip frame. `frame` may be fractional and outside the clip.
    pub fn at(&self, frame: f64) -> f64 {
        if self.freeze {
            return self.base;
        }
        if self.table.is_empty() {
            return self.base + frame / self.fps * self.rate;
        }
        let n = self.table.len() - 1;
        if frame <= 0.0 {
            return self.base + frame * (self.table[1.min(n)] - self.table[0]);
        }
        let i = frame.floor() as usize;
        if i >= n {
            return self.base + self.table[n] + (frame - n as f64) * (self.table[n] - self.table[n.saturating_sub(1)]);
        }
        let f = frame - i as f64;
        self.base + self.table[i] + (self.table[i + 1] - self.table[i]) * f
    }

    /// Playback rate at a clip frame. Negative when reversed.
    pub fn rate_at(&self, frame: f64) -> f64 {
        (self.at(frame + 0.5) - self.at(frame - 0.5)) * self.fps
    }
}

impl Clip {
    pub fn new(id: Id, name: impl Into<String>, content: Content, start: i64, duration: i64) -> Self {
        Clip {
            id,
            name: name.into(),
            start,
            duration,
            content,
            src_in: 0.0,
            speed: Speed::default(),
            enabled: true,
            label: 0,
            transform: ParamMap::new(),
            params: ParamMap::new(),
            blend: Blend::Normal,
            three_d: false,
            motion_blur: false,
            parent: None,
            effects: vec![],
            masks: vec![],
            graph: None,
            audio: ChannelStrip::default(),
            link: None,
            group: None,
            note: String::new(),
            cut_from: None,
            made: None,
        }
    }

    /// Text drawn by the clip itself: a title or a counter.
    pub fn is_text(&self) -> bool {
        matches!(&self.content, Content::Generator { kind } if kind == "title" || kind == "counter")
    }

    /// Text, shapes and figures: what a title is made of when it lies on tracks of its own.
    pub fn is_graphic(&self) -> bool {
        matches!(&self.content, Content::Generator { kind } if matches!(kind.as_str(), "title" | "counter" | "rectangle" | "ellipse" | "polygon" | "line" | "path" | "rays" | "chart" | "progress" | "frame" | "waveform"))
    }

    /// Drawn content that looks the same as a layer inside a title: text, shapes and backgrounds. A waveform does not,
    /// because it moves with the sound of the film around it.
    pub fn is_title_layer(&self) -> bool {
        matches!(&self.content, Content::Generator { kind } if title_layer_kind(kind))
    }

    /// The words of a text clip.
    pub fn text(&self) -> Option<String> {
        if !matches!(&self.content, Content::Generator { kind } if kind == "title") {
            return None;
        }
        self.params.get("text").map(|p| p.value.text())
    }

    /// The number that decides about everything random in this clip.
    pub fn pattern(&self) -> Id {
        self.cut_from.map_or(self.id, |f| f.0)
    }

    /// Frames that were cut off before this clip.
    pub fn before(&self) -> i64 {
        self.cut_from.map_or(0, |f| f.1)
    }

    pub fn end(&self) -> i64 {
        self.start.saturating_add(self.duration)
    }

    pub fn contains(&self, frame: i64) -> bool {
        frame >= self.start && frame < self.end()
    }

    pub fn time_map(&self, rate: Rate) -> TimeMap {
        let fps = rate.fps();
        let ramp = self.speed.ramp.as_ref().filter(|r| !r.keys.is_empty());
        let sign = if self.speed.reverse { -1.0 } else { 1.0 };
        let mut table = vec![];
        if let Some(r) = ramp {
            let mut acc = 0.0;
            table.reserve(self.duration.max(1) as usize + 1);
            table.push(0.0);
            for f in 0..self.duration.max(1) {
                acc += r.at(f as f64 + 0.5, fps).num().clamp(0.0, 100.0) / fps;
                table.push(acc * sign);
            }
        }
        // Reversed clips start at the far end of the source range they use.
        let base = if self.speed.reverse {
            let used = if table.is_empty() { self.duration as f64 / fps * self.speed.rate } else { -table[table.len() - 1] };
            self.src_in + used - 1.0 / fps * if table.is_empty() { self.speed.rate } else { 1.0 }
        } else {
            self.src_in
        };
        TimeMap { base, table, rate: self.speed.rate * sign, fps, freeze: self.speed.freeze }
    }

    /// Source seconds used by the clip.
    pub fn source_span(&self, rate: Rate) -> f64 {
        if self.speed.freeze {
            return 0.0;
        }
        match self.speed.ramp.as_ref().filter(|r| !r.keys.is_empty()) {
            Some(_) => {
                let mut forward = self.clone();
                forward.speed.reverse = false;
                forward.time_map(rate).at(self.duration as f64) - self.src_in
            }
            None => rate.seconds(self.duration) * self.speed.rate,
        }
    }

    pub fn is_audio_only(&self) -> bool {
        false
    }

    pub fn param(&self, map: &ParamMap, key: &str, frame: f64, fps: f64, default: impl Into<Value>) -> Value {
        map.get(key).map(|p| p.at(frame, fps)).unwrap_or_else(|| default.into())
    }

    /// Shifts every keyframe, after the head of the clip moved.
    pub fn shift_keys(&mut self, by: i64) {
        self.each_params(|m| m.values_mut().for_each(|p| p.shift(by)));
        self.masks.iter_mut().flat_map(|m| &mut m.sure).for_each(|s| s.0 = s.0.saturating_add(by));
        if let Some(r) = &mut self.speed.ramp {
            r.shift(by);
        }
    }

    /// All settings of the clip, its effects, masks and nodes.
    pub fn each_params(&mut self, mut f: impl FnMut(&mut ParamMap)) {
        f(&mut self.transform);
        f(&mut self.params);
        f(&mut self.audio.params);
        self.effects.iter_mut().chain(self.audio.effects.iter_mut()).for_each(|e| f(&mut e.params));
        self.masks.iter_mut().for_each(|m| f(&mut m.params));
        if let Some(g) = &mut self.graph {
            Arc::make_mut(g).nodes.iter_mut().for_each(|n| f(&mut n.params));
        }
    }
}
