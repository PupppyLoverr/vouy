//! What an export writes: formats, file names, ranges and the numbers shown before it runs. Nothing here needs a window.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vv_core::model::{ColorMode, Sequence, SequenceSettings, TrackKind};
use vv_engine::ExportRequest;
use vv_engine::ai::planners::Issue;
use vv_engine::media_io::{AudioCodec, ExportPreset, ExportSettings, VideoCodec, export_presets};

/// Presets by what they are for. A preset that is in none of these shows under "Web", so new ones never get lost.
pub const GROUPS: [(&str, &[&str]); 7] = [
    ("YouTube", &["web-1080", "web-4k", "web-720", "hdr10", "hlg"]),
    ("Social", &["vertical-1080", "portrait-1350", "square-1080"]),
    ("Web", &["sequence", "small", "draft", "webm"]),
    ("Master", &["prores-hq", "prores-422", "dnxhr-hq", "dnxhr-hqx", "ffv1"]),
    ("Alpha", &["prores-4444", "webm-alpha", "png-sequence"]),
    ("GIF", &["gif"]),
    ("Sound", &["audio-wav", "audio-flac", "audio-mp3", "audio-m4a", "audio-opus"]),
];

/// The few formats most films need: id, preset, file name when the plain one is taken, and what it is in a word.
pub const SHORT: [(&str, &str, &str, &str); 6] = [
    ("web", "web-1080", "web", "H.264"),
    ("web-wide", "web-4k", "web wide", "H.264"),
    ("phone", "vertical-1080", "phone", "1080 \u{d7} 1920"),
    ("master", "prores-422", "master", "ProRes 422"),
    ("sound", "audio-wav", "sound", "WAV"),
    ("loop", "gif", "loop", "GIF"),
];

/// One of [`SHORT`] for a film. A format is named by its use and its width, and it keeps the shape of the film.
pub fn short(id: &str, q: &SequenceSettings) -> Option<Format> {
    let mut f = preset(SHORT.iter().find(|s| s.0 == id)?.1)?;
    let wide = |landscape: u32| if q.height > q.width { landscape * 9 / 16 } else { landscape };
    f.id = id.into();
    f.name = match id {
        "web" | "web-wide" => {
            let w = wide(if id == "web" { 1920 } else { 3840 });
            (f.settings.width, f.settings.height) = (Some(w), None);
            format!("Web, {w} wide")
        }
        "phone" => "Phone, upright".into(),
        "master" => "Master".into(),
        "sound" => "Sound only".into(),
        _ => "Short loop".into(),
    };
    Some(f)
}

/// The shape of the film changed: the short formats that were left as they are follow it.
pub fn settle(f: &mut Format, q: &SequenceSettings) {
    let Some(new) = short(&f.id, q) else { return };
    if matches!((f.settings.width, f.settings.height), (Some(1920 | 3840 | 1080 | 2160), None)) && matches!(f.id.as_str(), "web" | "web-wide") {
        (f.settings.width, f.name) = (new.settings.width, new.name);
    }
}

/// A format as it was before anybody changed it.
pub fn original(id: &str, q: &SequenceSettings) -> Option<Format> {
    short(id, q).or_else(|| preset(id))
}

/// The name of a built-in format without a height, which the film may not have.
pub fn display(f: &Format) -> String {
    match f.id.as_str() {
        "web-1080" => "Web, 1920 \u{d7} 1080".into(),
        "web-720" => "Web, 1280 \u{d7} 720".into(),
        "web-4k" => "Web, 3840 \u{d7} 2160".into(),
        _ => f.name.clone(),
    }
}

/// The place after the built-in groups holds the user's own presets.
pub const OWN: usize = GROUPS.len();

pub fn presets_of(group: usize) -> Vec<&'static ExportPreset> {
    let Some((name, ids)) = GROUPS.get(group) else { return vec![] };
    let mut v: Vec<&ExportPreset> = ids.iter().filter_map(|id| export_presets().iter().find(|p| p.id == *id)).collect();
    if *name == "Web" {
        v.extend(export_presets().iter().filter(|p| !GROUPS.iter().any(|g| g.1.contains(&p.id))));
    }
    v
}

pub fn group_of(id: &str) -> usize {
    if id.starts_with("own:") {
        return OWN;
    }
    GROUPS.iter().position(|g| g.1.contains(&id)).unwrap_or(2)
}

/// One file format of an export, with its settings. Also how the user's own presets are kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Format {
    pub id: String,
    pub name: String,
    pub extension: String,
    pub settings: ExportSettings,
}

impl From<&ExportPreset> for Format {
    fn from(p: &ExportPreset) -> Self {
        Format { id: p.id.into(), name: p.name.into(), extension: p.extension.into(), settings: p.settings.clone() }
    }
}

pub fn preset(id: &str) -> Option<Format> {
    export_presets().iter().find(|p| p.id == id).map(Format::from)
}

/// The size of the file's picture, found the way the engine does.
pub fn picture_size(s: &ExportSettings, q: &SequenceSettings) -> (u32, u32) {
    let (sw, sh) = (q.width as f64, q.height as f64);
    match (s.width, s.height) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, (w as f64 * sh / sw).round() as u32),
        (None, Some(h)) => ((h as f64 * sw / sh).round() as u32, h),
        (None, None) => (q.width, q.height),
    }
}

pub fn codec_name(s: &ExportSettings) -> String {
    match (s.video, s.audio) {
        (Some(v), _) => v.name().into(),
        (None, Some(a)) => a.name().into(),
        _ => "Nothing".into(),
    }
}

/// Size and codec in a few words, for a card.
pub fn facts(f: &Format, q: &SequenceSettings) -> String {
    let s = &f.settings;
    match s.video {
        Some(v) => {
            let (w, h) = picture_size(s, q);
            format!("{w} \u{d7} {h}  {}", v.name())
        }
        None => match s.audio {
            Some(AudioCodec::Aac | AudioCodec::Opus | AudioCodec::Mp3) => format!("{} kb/s", s.audio_bitrate / 1000),
            _ => "No loss".into(),
        },
    }
}

/// True when the picture of the file has another shape than the sequence, so that bars are added.
pub fn has_bars(s: &ExportSettings, q: &SequenceSettings) -> bool {
    let (w, h) = picture_size(s, q);
    s.video.is_some() && (w as f64 / h.max(1) as f64 / (q.width as f64 / q.height.max(1) as f64) - 1.).abs() > 0.02
}

/// Which settings of a codec can be changed.
pub fn takes_quality(v: VideoCodec) -> bool {
    matches!(v, VideoCodec::H264 | VideoCodec::Vp9 | VideoCodec::Mjpeg)
}

/// The profiles of a codec: its name in the settings and a label.
pub fn profiles(v: VideoCodec) -> &'static [(&'static str, &'static str)] {
    match v {
        VideoCodec::ProRes => &[("proxy", "422 Proxy"), ("lt", "422 LT"), ("standard", "422"), ("hq", "422 HQ"), ("4444", "4444")],
        VideoCodec::DnxHr => &[("lb", "LB, small"), ("sq", "SQ"), ("hq", "HQ"), ("hqx", "HQX, 10 bit"), ("444", "444")],
        _ => &[],
    }
}

/// The codecs a kind of file can hold, best first.
pub fn codecs(extension: &str) -> (&'static [VideoCodec], &'static [AudioCodec]) {
    use {AudioCodec::*, VideoCodec::*};
    match extension {
        "mp4" | "m4v" => (&[H264, Vp9], &[Aac, Opus, Mp3, Flac]),
        "mov" => (&[ProRes, H264, DnxHr, Mjpeg, Png], &[Pcm24, Pcm16, Aac]),
        "mkv" => (&[H264, Vp9, Ffv1, ProRes, Mjpeg], &[Aac, Opus, Flac, Mp3, Pcm24, Pcm16]),
        "webm" => (&[Vp9], &[Opus]),
        "mxf" => (&[DnxHr], &[Pcm24, Pcm16]),
        "gif" => (&[Gif], &[]),
        "png" => (&[Png], &[]),
        "wav" => (&[], &[Pcm24, Pcm16]),
        "flac" => (&[], &[Flac]),
        "mp3" => (&[], &[Mp3]),
        "m4a" => (&[], &[Aac]),
        "ogg" | "opus" => (&[], &[Opus]),
        _ => (&[], &[]),
    }
}

/// Codecs that can hold more than 8 bits, and with them HDR.
pub fn goes_deep(v: VideoCodec) -> bool {
    matches!(v, VideoCodec::H264 | VideoCodec::Vp9 | VideoCodec::ProRes | VideoCodec::DnxHr | VideoCodec::Ffv1)
}

/// Bits per second of the picture. A rough guess: real films differ by half or double.
fn picture_bits(s: &ExportSettings, w: f64, h: f64, fps: f64) -> f64 {
    let Some(v) = s.video else { return 0. };
    if takes_quality(v)
        && let Some(b) = s.video_bitrate
    {
        return b as f64;
    }
    let step = 2_f64.powf((23. - s.quality as f64) / 6.);
    let per_pixel = match v {
        VideoCodec::H264 => 0.085 * step,
        VideoCodec::Vp9 => 0.06 * step,
        VideoCodec::Mjpeg => 0.9 * step.sqrt(),
        VideoCodec::ProRes => match s.profile.as_str() {
            "proxy" => 0.73,
            "lt" => 1.64,
            "standard" => 2.36,
            "4444" => 5.3,
            _ => 3.54,
        },
        VideoCodec::DnxHr => match s.profile.as_str() {
            "lb" => 0.74,
            "sq" => 2.35,
            "444" => 7.1,
            _ => 3.55,
        },
        VideoCodec::Ffv1 => {
            if s.bit_depth > 8 {
                13.
            } else {
                9.
            }
        }
        VideoCodec::Gif => 3.2,
        VideoCodec::Png => 11.,
    };
    w * h * fps * per_pixel
}

fn sound_bits(s: &ExportSettings, sample_rate: u32) -> f64 {
    let whole = sample_rate as f64 * 2.;
    match s.audio {
        None => 0.,
        Some(AudioCodec::Pcm16) => whole * 16.,
        Some(AudioCodec::Pcm24) => whole * 24.,
        Some(AudioCodec::Flac) => whole * 13.,
        Some(_) => s.audio_bitrate as f64,
    }
}

/// What finished exports taught about this machine and this user's films, by codec.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Learnt {
    /// Millions of pixels written in a second.
    pub speed: f64,
    /// Real size against the guess.
    pub size: f64,
}

/// The name under which [`Learnt`] is kept.
pub fn lesson(s: &ExportSettings) -> String {
    match s.video {
        Some(v @ (VideoCodec::H264 | VideoCodec::Vp9)) => format!("{} {}{}", v.name(), s.speed, if s.hardware { " hardware" } else { "" }),
        Some(v) => v.name().into(),
        None => "sound".into(),
    }
}

/// The guessed size of the file in bytes.
pub fn guess_bytes(s: &ExportSettings, q: &SequenceSettings, seconds: f64, learnt: Option<Learnt>) -> f64 {
    let (w, h) = picture_size(s, q);
    let fps = s.rate.unwrap_or(q.rate).fps();
    let factor = learnt.map(|l| l.size).filter(|f| *f > 0. && s.video_bitrate.is_none()).unwrap_or(1.);
    (picture_bits(s, w as f64, h as f64, fps) * factor + sound_bits(s, q.sample_rate)) * seconds / 8.
}

/// The guessed time to write it. `frame_seconds` is how long one full frame takes to draw here, when that was measured.
pub fn guess_seconds(s: &ExportSettings, q: &SequenceSettings, seconds: f64, learnt: Option<Learnt>, frame_seconds: Option<f64>) -> Option<f64> {
    if s.video.is_none() {
        return Some((seconds / 60.).max(1.));
    }
    let (w, h) = picture_size(s, q);
    let frames = seconds * s.rate.unwrap_or(q.rate).fps();
    let mega = w as f64 * h as f64 / 1e6;
    if let Some(l) = learnt.filter(|l| l.speed > 0.) {
        return Some(frames * mega / l.speed);
    }
    let part = mega / (q.width as f64 * q.height as f64 / 1e6).max(0.01);
    // Several frames are drawn at once, and the codec works next to them.
    frame_seconds.map(|f| frames * (f * part.min(1.5) / 1.6).max(mega / 90.))
}

/// "1.2 GB", "34 MB" or "820 KB".
pub fn bytes_name(b: f64) -> String {
    match b {
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b if b >= 10e6 => format!("{:.0} MB", b / 1e6),
        b if b >= 1e6 => format!("{:.1} MB", b / 1e6),
        b if b >= 1e3 => format!("{:.0} KB", b / 1e3),
        b => format!("{b:.0} bytes"),
    }
}

pub use crate::names::time_name;

/// How good a constant quality number looks.
pub fn quality_word(q: u8) -> &'static str {
    match q {
        0..=14 => "Best",
        15..=18 => "High",
        19..=22 => "Good",
        23..=27 => "Fair",
        _ => "Rough",
    }
}

/// Which part of the film is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Span {
    #[default]
    Film,
    Marked,
    Markers,
    Scenes,
}

/// The parts of the film that become files: a name for all but the whole film, and the frames.
pub fn parts(s: &Sequence, span: Span) -> Vec<(Option<String>, [i64; 2])> {
    let end = s.duration();
    match span {
        Span::Film if end > 0 => vec![(None, [0, end])],
        Span::Marked => {
            let r = [s.mark_in.unwrap_or(0).max(0), s.mark_out.unwrap_or(end).min(end)];
            if (s.mark_in.is_some() || s.mark_out.is_some()) && r[1] > r[0] { vec![(None, r)] } else { vec![] }
        }
        Span::Markers => {
            let mut all: Vec<_> = s.markers.iter().filter(|m| m.frame < end).collect();
            all.sort_by_key(|m| m.frame);
            // A marker with a length is a range. One without lasts until the next.
            let stop = |i: usize| if all[i].duration > 0 { all[i].frame + all[i].duration } else { all.get(i + 1).map_or(end, |n| n.frame) };
            named((0..all.len()).map(|i| (all[i].name.as_str(), [all[i].frame.max(0), stop(i).min(end)])), "Part")
        }
        Span::Scenes => named(s.scenes.iter().map(|x| (x.name.as_str(), [x.start.max(0), (x.start + x.duration).min(end)])), "Scene"),
        _ => vec![],
    }
}

/// Gives each stretch a name that no other has. One without a name gets its number.
fn named<'a>(all: impl Iterator<Item = (&'a str, [i64; 2])>, word: &str) -> Vec<(Option<String>, [i64; 2])> {
    let mut used: std::collections::HashSet<String> = Default::default();
    all.enumerate()
        .filter(|(_, (_, r))| r[1] > r[0])
        .map(|(i, (name, range))| {
            let name = clean(name);
            let mut name = if name.is_empty() { format!("{word} {}", i + 1) } else { name };
            if used.contains(&name) {
                name = format!("{name} {}", i + 1);
            }
            used.insert(name.clone());
            (Some(name), range)
        })
        .collect()
}

/// Takes out signs that a file system does not like.
pub fn clean(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|%".contains(c) { '-' } else { c }).collect();
    s.trim().trim_matches('.').trim().to_string()
}

/// A path that nothing uses yet: "Film.mp4", then "Film 2.mp4".
pub fn free(path: PathBuf, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    if !taken(&path) {
        return path;
    }
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    (2..).map(|n| path.with_file_name(format!("{stem} {n}{ext}"))).find(|p| !taken(p)).unwrap_or(path)
}

/// Everything the page knows about an export apart from the formats.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub folder: PathBuf,
    pub name: String,
    pub span: Span,
    pub burn: bool,
    pub caption_files: Vec<String>,
    pub loudness: Option<f64>,
    /// Write over files with the same name. Otherwise a number is added.
    pub replace: bool,
    pub metadata: Vec<(String, String)>,
    /// Markers become chapters.
    pub chapters: bool,
}

/// One request for each format and part. `taken` says whether a file is there already.
pub fn requests(p: &Plan, formats: &[Format], s: &Sequence, taken: &dyn Fn(&Path) -> bool) -> Vec<ExportRequest> {
    let base = Some(clean(&p.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Film".into());
    let mut out: Vec<ExportRequest> = vec![];
    for (part, range) in parts(s, p.span) {
        for f in formats {
            let mut stem = part.as_ref().map_or_else(|| base.clone(), |n| format!("{base} - {n}"));
            // Formats with the same ending would write the same file.
            if formats.iter().filter(|x| x.extension == f.extension).count() > 1 {
                stem = match SHORT.iter().find(|x| x.0 == f.id) {
                    Some(x) => format!("{stem}, {}", x.2),
                    None => format!("{stem} {}", clean(&f.name.replace(':', "x"))),
                };
            }
            let numbered = f.settings.video == Some(VideoCodec::Png) && f.extension == "png";
            let free_of = |path: &Path| out.iter().any(|r| r.path == *path) || (!p.replace && taken(path));
            let path = if numbered {
                let folder = free(p.folder.join(&stem), &free_of);
                folder.join(format!("{stem} %05d.png"))
            } else {
                let plain = p.folder.join(format!("{stem}.{}", f.extension));
                // The use of the format says more than a number.
                let word = SHORT.iter().find(|x| x.0 == f.id && !stem.ends_with(&format!(", {}", x.2)));
                let worded = word.map(|x| p.folder.join(format!("{stem}, {}.{}", x.2, f.extension))).filter(|w| free_of(&plain) && !free_of(w));
                worded.unwrap_or_else(|| free(plain, &free_of))
            };
            let mut settings = f.settings.clone();
            settings.metadata = p.metadata.iter().filter(|(_, v)| !v.trim().is_empty()).cloned().collect();
            if p.chapters && settings.video.is_some() {
                settings.chapters = vv_engine::chapters(s, range);
            }
            let caption_files = if settings.video.is_some() { p.caption_files.clone() } else { vec![] };
            out.push(ExportRequest {
                sequence: s.id,
                path,
                settings,
                range: Some(range),
                burn_captions: p.burn,
                caption_files,
                loudness: p.loudness,
                overwrite: p.replace,
            });
        }
    }
    out
}

/// Captions that reach into the outer edge of the picture, where old screens cut and apps put their buttons.
pub fn captions_outside(s: &Sequence) -> Vec<Issue> {
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    // Text sizes are meant for a picture with 1080 lines on its short side.
    let unit = w.min(h) / 1080.;
    // Phone apps cover much more of a tall picture.
    let (top, bottom) = if h > w * 1.4 { (0.08, 0.84) } else { (0.05, 0.95) };
    let mut out = vec![];
    for t in s.tracks.iter().filter(|t| t.kind == TrackKind::Caption && !t.hidden) {
        for c in t.clips.iter().filter(|c| c.enabled) {
            let get = |key: &str| c.params.get(key).or_else(|| t.style.get(key)).map(|p| p.at(0., s.settings.rate.fps()));
            let y = get("place").map_or(0.86, |v| v.point()[1]);
            let size = get("size").map_or(54., |v| v.num()) * unit;
            let text = get("text").map(|v| v.text()).unwrap_or_default();
            let across = (w * 0.88 / (size * 0.52)).max(4.);
            let lines = text.lines().map(|l| (l.chars().count() as f64 / across).ceil().max(1.)).sum::<f64>().max(1.);
            let half = lines * size * 1.2 / 2. / h;
            if y - half < top || y + half > bottom {
                let at = s.settings.rate.timecode(c.start);
                out.push(Issue {
                    frame: c.start,
                    kind: "caption_outside".into(),
                    message: format!("The caption at {at} reaches over the edge of the safe area."),
                    serious: false,
                });
            }
        }
    }
    out
}

/// What stands in the way of this export, in one sentence.
pub fn trouble(p: &Plan, formats: &[Format], s: &Sequence) -> Option<String> {
    if s.duration() == 0 {
        return Some("The timeline is empty. Add clips first.".into());
    }
    if formats.is_empty() {
        return Some("Choose a format.".into());
    }
    if parts(s, p.span).is_empty() {
        return Some(match p.span {
            Span::Markers => "There are no markers. Press M in the timeline to add one.".into(),
            Span::Scenes => "The film has no scenes.".into(),
            _ => "No range is marked. Press I and O in the timeline to mark one.".to_string(),
        });
    }
    if let Some(f) = formats.iter().find(|f| f.settings.video.is_none() && f.settings.audio.is_none()) {
        return Some(format!("{} has neither picture nor sound. Turn one of them on.", f.name));
    }
    if let Some(f) = formats.iter().find(|f| f.settings.color != ColorMode::Rec709 && !f.settings.video.is_some_and(goes_deep)) {
        return Some(format!("{} cannot hold HDR. Choose Rec. 709 or another codec.", f.name));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::model::Marker;
    use vv_core::{Project, Rate};

    fn film() -> Sequence {
        let mut p = Project::with_settings("Film", SequenceSettings { rate: Rate::new(25, 1), ..Default::default() });
        let id = p.active_sequence;
        let track = p.sequence(id).unwrap().tracks_of(TrackKind::Video).next().unwrap().id;
        let clip =
            vv_core::edit::NewClip { duration: Some(250), ..vv_core::edit::NewClip::new(vv_core::model::Content::Generator { kind: "solid".into() }, 0) };
        vv_core::ops::apply(&mut p, &vv_core::Command::AddClip { track, clip: Box::new(clip), placement: Default::default() }).unwrap();
        Sequence::clone(p.sequence(id).unwrap())
    }

    fn marker(id: u64, frame: i64, duration: i64, name: &str) -> Marker {
        Marker { id, frame, duration, name: name.into(), note: String::new(), color: 1 }
    }

    #[test]
    fn every_preset_has_a_group() {
        let all: Vec<_> = (0..OWN).flat_map(presets_of).map(|p| p.id).collect();
        assert_eq!(all.len(), export_presets().len());
        assert!(export_presets().iter().all(|p| all.contains(&p.id)));
        assert_eq!(group_of("own:Mine"), OWN);
        for p in export_presets() {
            let (v, a) = codecs(p.extension);
            assert!(p.settings.video.is_none_or(|c| v.contains(&c)), "{}", p.id);
            assert!(p.settings.audio.is_none_or(|c| a.contains(&c)), "{}", p.id);
        }
    }

    #[test]
    fn markers_cut_the_film_into_parts() {
        let mut s = film();
        assert!(parts(&s, Span::Markers).is_empty() && parts(&s, Span::Marked).is_empty());
        s.markers = vec![marker(9, 100, 0, "Talk: one"), marker(8, 20, 30, "Intro"), marker(7, 200, 0, "Intro")];
        let p = parts(&s, Span::Markers);
        assert_eq!(p[0], (Some("Intro".into()), [20, 50]));
        assert_eq!(p[1], (Some("Talk- one".into()), [100, 200]));
        assert_eq!(p[2], (Some("Intro 3".into()), [200, 250]));
        s.mark_in = Some(50);
        assert_eq!(parts(&s, Span::Marked), [(None, [50, 250])]);
    }

    #[test]
    fn names_never_clash() {
        let s = film();
        let plan = Plan { folder: "/x".into(), name: "My: film".into(), ..Default::default() };
        let two = [preset("web-1080").unwrap(), preset("web-720").unwrap(), preset("webm").unwrap()];
        let names = |v: Vec<ExportRequest>| v.iter().map(|r| r.path.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(names(requests(&plan, &two, &s, &|_| false)), ["/x/My- film Web 1080p.mp4", "/x/My- film Web 720p.mp4", "/x/My- film.webm"]);
        let there = |p: &Path| p == Path::new("/x/My- film.webm");
        assert_eq!(names(requests(&plan, &two[2..], &s, &there)), ["/x/My- film 2.webm"]);
        let over = Plan { replace: true, ..plan.clone() };
        assert_eq!(names(requests(&over, &two[2..], &s, &there)), ["/x/My- film.webm"]);
        assert_eq!(names(requests(&plan, &[preset("png-sequence").unwrap()], &s, &|_| false)), ["/x/My- film/My- film %05d.png"]);
    }

    #[test]
    fn the_short_formats_follow_the_shape_of_the_film() {
        let wide = SequenceSettings { width: 1920, height: 804, ..Default::default() };
        let tall = SequenceSettings { width: 1080, height: 1920, ..Default::default() };
        assert!(SHORT.iter().all(|s| short(s.0, &wide).is_some()));
        let mut f = short("web", &wide).unwrap();
        assert_eq!((f.name.as_str(), picture_size(&f.settings, &wide), has_bars(&f.settings, &wide)), ("Web, 1920 wide", (1920, 804), false));
        settle(&mut f, &tall);
        assert_eq!((f.name.as_str(), picture_size(&f.settings, &tall)), ("Web, 1080 wide", (1080, 1920)));
        // A size somebody chose stays.
        f.settings.width = Some(640);
        settle(&mut f, &wide);
        assert_eq!(f.settings.width, Some(640));
    }

    #[test]
    fn a_taken_name_gets_the_use_of_the_format() {
        let s = film();
        let plan = Plan { folder: "/x".into(), name: "Film".into(), ..Default::default() };
        let phone = [short("phone", &s.settings).unwrap()];
        let path = |taken: &[&str]| requests(&plan, &phone, &s, &|p| taken.iter().any(|t| p == Path::new(t)))[0].path.display().to_string();
        assert_eq!(path(&[]), "/x/Film.mp4");
        assert_eq!(path(&["/x/Film.mp4"]), "/x/Film, phone.mp4");
        assert_eq!(path(&["/x/Film.mp4", "/x/Film, phone.mp4"]), "/x/Film 2.mp4");
    }

    #[test]
    fn each_scene_becomes_a_file() {
        let mut s = film();
        assert!(parts(&s, Span::Scenes).is_empty());
        let scene = |id, start, duration, name: &str| vv_core::model::Scene { id, start, duration, name: name.into(), chapter: None, note: String::new() };
        s.scenes = vec![scene(1, 0, 100, "Lake"), scene(2, 100, 50, ""), scene(3, 150, 400, "Lake")];
        assert_eq!(parts(&s, Span::Scenes), [(Some("Lake".into()), [0, 100]), (Some("Scene 2".into()), [100, 150]), (Some("Lake 3".into()), [150, 250])]);
    }

    #[test]
    fn guesses_are_sane() {
        let q = SequenceSettings { rate: Rate::new(25, 1), ..Default::default() };
        let mb = |id: &str| guess_bytes(&preset(id).unwrap().settings, &q, 60., None) / 1e6;
        assert!((20. ..90.).contains(&mb("web-1080")), "{}", mb("web-1080"));
        assert!((1200. ..1700.).contains(&mb("prores-hq")), "{}", mb("prores-hq"));
        assert!(mb("small") < mb("web-720") && mb("web-4k") > mb("web-1080"));
        assert!((16. ..18.).contains(&mb("audio-wav")));
        let s = preset("web-1080").unwrap().settings;
        assert_eq!(guess_seconds(&s, &q, 60., None, None), None);
        let slow = guess_seconds(&s, &q, 60., Some(Learnt { speed: 31.104, size: 1. }), None).unwrap();
        assert!((slow - 100.).abs() < 0.1, "{slow}");
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!([bytes_name(1.25e9), bytes_name(34.4e6), bytes_name(1.23e6), bytes_name(900.)], ["1.2 GB", "34 MB", "1.2 MB", "900 bytes"]);
        assert_eq!(
            [time_name(7.6), time_name(80.), time_name(120.), time_name(1500.), time_name(7500.)],
            ["7 s", "1 min 20 s", "2 min", "25 min", "2 h 5 min"]
        );
    }

    #[test]
    fn low_captions_are_found() {
        let mut p = Project::with_settings("Film", film().settings.clone());
        let line = |start| vv_core::edit::CaptionLine { start, duration: 40, text: "Two short words".into(), words: vec![] };
        let style: vv_core::ParamMap = [("place".to_string(), vv_core::Value::from([0.5, 0.97]).into())].into_iter().collect();
        let set = |style| vv_core::Command::SetCaptions { sequence: p.active_sequence, track: None, name: None, lines: vec![line(0), line(60)], style };
        let mut q = p.clone();
        vv_core::ops::apply(&mut q, &set(style)).unwrap();
        assert_eq!(captions_outside(q.active()).iter().map(|i| i.frame).collect::<Vec<_>>(), [0, 60]);
        let c = set(Default::default());
        vv_core::ops::apply(&mut p, &c).unwrap();
        assert!(captions_outside(p.active()).is_empty());
    }

    #[test]
    fn shapes_are_compared() {
        let q = SequenceSettings::default();
        assert!(!has_bars(&preset("web-4k").unwrap().settings, &q));
        assert!(has_bars(&preset("vertical-1080").unwrap().settings, &q));
        assert!(!has_bars(&preset("audio-wav").unwrap().settings, &q));
    }
}
