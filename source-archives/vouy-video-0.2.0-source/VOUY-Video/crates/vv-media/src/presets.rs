use crate::{AudioCodec, ExportSettings, VideoCodec};
use serde::Serialize;
use std::sync::LazyLock;
use vv_core::{ColorMode, Rate};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExportPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub extension: &'static str,
    pub settings: ExportSettings,
}

fn preset(id: &'static str, name: &'static str, about: &'static str, extension: &'static str, settings: ExportSettings) -> ExportPreset {
    ExportPreset { id, name, about, extension, settings }
}

fn web(w: u32, h: u32, quality: u8) -> ExportSettings {
    ExportSettings { width: Some(w), height: Some(h), quality, audio_bitrate: 192_000, ..Default::default() }
}

fn master(video: VideoCodec, profile: &str, bit_depth: u8) -> ExportSettings {
    ExportSettings { video: Some(video), audio: Some(AudioCodec::Pcm24), profile: profile.into(), bit_depth, ..Default::default() }
}

fn sound(audio: AudioCodec, bits_per_second: u64) -> ExportSettings {
    ExportSettings { video: None, audio: Some(audio), audio_bitrate: bits_per_second, ..Default::default() }
}

static PRESETS: LazyLock<Vec<ExportPreset>> = LazyLock::new(|| {
    use AudioCodec::*;
    use VideoCodec::*;
    let base = ExportSettings::default;
    // HDR players and YouTube take VP9 with 10 bits. Hardly any of them takes H.264 with 10 bits.
    let hdr = |color| ExportSettings { video: Some(Vp9), audio: Some(Opus), bit_depth: 10, color, quality: 20, audio_bitrate: 192_000, speed: "fast".into(), ..base() };
    vec![
        preset("web-1080", "Web 1080p", "MP4 for YouTube, Vimeo and most sites", "mp4", web(1920, 1080, 18)),
        preset("web-720", "Web 720p", "Smaller MP4 for slow connections", "mp4", web(1280, 720, 21)),
        preset("web-4k", "Web 4K", "MP4 in 3840 x 2160", "mp4", web(3840, 2160, 18)),
        preset("vertical-1080", "Vertical 9:16", "MP4 for TikTok, Reels and Shorts", "mp4", web(1080, 1920, 19)),
        preset("square-1080", "Square 1:1", "MP4 for feeds", "mp4", web(1080, 1080, 19)),
        preset("portrait-1350", "Portrait 4:5", "MP4 for tall feed posts", "mp4", web(1080, 1350, 19)),
        preset("sequence", "Same as sequence", "MP4 in the size and rate of the sequence", "mp4", base()),
        preset(
            "small",
            "Small file",
            "720p MP4 for email and chat",
            "mp4",
            ExportSettings { speed: "slow".into(), audio_bitrate: 128_000, ..web(1280, 720, 27) },
        ),
        preset(
            "draft",
            "Draft",
            "Quick 540p MP4 to check an edit",
            "mp4",
            ExportSettings { speed: "ultrafast".into(), audio_bitrate: 128_000, ..web(960, 540, 26) },
        ),
        preset("hdr10", "HDR10", "10-bit WebM (VP9) with PQ and Rec.2020, for YouTube and HDR screens", "webm", hdr(ColorMode::Hdr10)),
        preset("hlg", "HLG", "10-bit WebM (VP9) that plays on HDR and ordinary screens", "webm", hdr(ColorMode::Hlg)),
        preset("prores-hq", "ProRes 422 HQ", "Master for more editing or delivery", "mov", master(ProRes, "hq", 10)),
        preset("prores-422", "ProRes 422", "Smaller master", "mov", master(ProRes, "standard", 10)),
        preset(
            "prores-4444",
            "ProRes 4444 with transparency",
            "Titles and graphics to lay over other films",
            "mov",
            ExportSettings { keep_alpha: true, ..master(ProRes, "4444", 10) },
        ),
        preset("dnxhr-hq", "DNxHR HQ", "8-bit master for Avid", "mxf", master(DnxHr, "hq", 8)),
        preset("dnxhr-hqx", "DNxHR HQX", "10-bit master", "mov", master(DnxHr, "hqx", 10)),
        preset("ffv1", "FFV1 archive", "Lossless copy for keeping", "mkv", ExportSettings { audio: Some(Flac), ..master(Ffv1, "", 10) }),
        preset(
            "webm",
            "WebM",
            "VP9 and Opus for web pages",
            "webm",
            ExportSettings { video: Some(Vp9), audio: Some(Opus), quality: 26, audio_bitrate: 160_000, speed: "fast".into(), ..base() },
        ),
        preset(
            "webm-alpha",
            "WebM with transparency",
            "Animated graphics for web pages",
            "webm",
            ExportSettings { video: Some(Vp9), audio: Some(Opus), quality: 24, audio_bitrate: 160_000, speed: "fast".into(), keep_alpha: true, ..base() },
        ),
        preset(
            "gif",
            "Animated GIF",
            "Short loop without sound",
            "gif",
            ExportSettings { video: Some(Gif), audio: None, width: Some(480), height: Some(270), rate: Some(Rate::new(15, 1)), ..base() },
        ),
        preset(
            "png-sequence",
            "PNG sequence",
            "One numbered picture for each frame",
            "png",
            ExportSettings { video: Some(Png), audio: None, keep_alpha: true, ..base() },
        ),
        preset("audio-wav", "WAV", "Sound only, without loss", "wav", sound(Pcm24, 0)),
        preset("audio-flac", "FLAC", "Sound only, without loss and smaller", "flac", sound(Flac, 0)),
        preset("audio-mp3", "MP3", "Sound only, plays everywhere", "mp3", sound(Mp3, 256_000)),
        preset("audio-m4a", "M4A", "Sound only, for phones and podcasts", "m4a", sound(Aac, 192_000)),
        preset("audio-opus", "Opus", "Sound only, small", "ogg", sound(Opus, 128_000)),
    ]
});

/// Web, vertical, 4K, HDR10, HLG, master (ProRes, DNxHR, FFV1), GIF, stills and sound-only presets.
pub fn export_presets() -> &'static [ExportPreset] {
    &PRESETS
}
