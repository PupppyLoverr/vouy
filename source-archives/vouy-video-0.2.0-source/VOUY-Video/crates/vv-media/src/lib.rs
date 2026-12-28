//! Reads and writes media through FFmpeg, linked into the app.

mod about;
mod audio;
mod chapters;
mod convert;
mod curves;
mod encode;
mod ffi;
mod gif;
mod image;
mod log;
mod pack;
mod peaks;
mod presets;
mod probe;
mod proxy;
mod video;

pub use about::about;
pub use audio::AudioReader;
pub use encode::{Encoder, Packet, PartEncoder, check_settings, settings_for};
pub use image::{encode_image, read_image, write_image};
pub use peaks::{Peaks, read_peaks};
pub use presets::{ExportPreset, export_presets};
pub use probe::{is_pattern, probe, read_recording};
pub use proxy::{KeyReader, make_proxy};
pub use video::VideoReader;

use serde::{Deserialize, Serialize};
use vv_core::{ColorMode, Rate};

#[derive(Debug, Clone, thiserror::Error)]
pub enum MediaError {
    #[error("Could not open '{path}': {reason}")]
    Open { path: String, reason: String },
    #[error("Could not read '{path}': {reason}")]
    Read { path: String, reason: String },
    #[error("Could not write '{path}': {reason}")]
    Write { path: String, reason: String },
    #[error("{0}")]
    Unsupported(String),
    #[error("Cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, MediaError>;

#[derive(Clone, Copy, Debug, Default)]
pub struct ReadOptions {
    /// 0 picks a number from the machine.
    pub threads: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    H264,
    Vp9,
    ProRes,
    DnxHr,
    Ffv1,
    Mjpeg,
    Gif,
    /// Numbered PNG files.
    Png,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCodec {
    Aac,
    Opus,
    Mp3,
    Flac,
    Pcm16,
    Pcm24,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    /// None for sound only.
    pub video: Option<VideoCodec>,
    pub audio: Option<AudioCodec>,
    /// Output size. None keeps the sequence size.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// None keeps the sequence rate.
    pub rate: Option<Rate>,
    /// Constant quality, 0 (best) to 51. Used when `video_bitrate` is None.
    pub quality: u8,
    /// Bits per second.
    pub video_bitrate: Option<u64>,
    pub audio_bitrate: u64,
    /// "ultrafast" to "veryslow" for H.264.
    pub speed: String,
    /// 8 or 10.
    pub bit_depth: u8,
    pub color: ColorMode,
    /// ProRes: proxy, lt, standard, hq, 4444. DNxHR: lb, sq, hq, hqx, 444.
    pub profile: String,
    pub keep_alpha: bool,
    /// Use a graphics card or system encoder when one works, otherwise software.
    pub hardware: bool,
    /// Seconds between keyframes.
    pub keyframe_interval: f64,
    /// Title, artist, comment and so on.
    pub metadata: Vec<(String, String)>,
    /// Chapter marks: seconds and title.
    pub chapters: Vec<(f64, String)>,
    /// Colours that are too bright or too strong for the film keep their hue and lose brightness and strength. Otherwise each channel is cut.
    /// The picture that is handed to the codec lies within 16 to 235, and 16 to 240 for colour. Not for HDR or GIF.
    pub limit_levels: bool,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            video: Some(VideoCodec::H264),
            audio: Some(AudioCodec::Aac),
            width: None,
            height: None,
            rate: None,
            quality: 18,
            video_bitrate: None,
            audio_bitrate: 256_000,
            speed: "medium".into(),
            bit_depth: 8,
            color: ColorMode::Rec709,
            profile: String::new(),
            keep_alpha: false,
            hardware: false,
            keyframe_interval: 2.0,
            metadata: vec![],
            chapters: vec![],
            limit_levels: false,
        }
    }
}
