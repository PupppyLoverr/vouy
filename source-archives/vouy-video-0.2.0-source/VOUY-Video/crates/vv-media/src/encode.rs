//! Writes films, sound files, GIFs and picture sequences.

use crate::curves::{MAT_601, MAT_709, MAT_2020, MAT_RGB, PRI_709, PRI_2020, TRC_709, TRC_HLG, TRC_PQ, TRC_SRGB};
use crate::ffi::{self, Pic};
use crate::gif::GifWriter;
use crate::pack::{Light, Packer, Target};
use crate::probe::{c_path, is_pattern};
use crate::{AudioCodec, ExportSettings, MediaError, Result, VideoCodec, chapters, log};
use std::ffi::{CString, c_char, c_int, c_void};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use vv_core::{ColorMode, Rate};
use vv_frame::Frame;

/// What a file ending can hold.
struct Container {
    muxer: &'static str,
    name: &'static str,
    video: &'static [VideoCodec],
    audio: &'static [AudioCodec],
    options: &'static [(&'static str, &'static str)],
    /// Chapters can be written at the end, when the length is known.
    late_chapters: bool,
}

const FAST: &[(&str, &str)] = &[("movflags", "+faststart+write_colr")];
const PCM: &[AudioCodec] = &[AudioCodec::Pcm16, AudioCodec::Pcm24];

fn container(path: &Path) -> Result<Container> {
    use AudioCodec::*;
    use VideoCodec::*;
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if is_pattern(path) {
        if ext != "png" {
            return Err(MediaError::Unsupported("Picture sequences are written as PNG. Use a name such as frame_%05d.png.".into()));
        }
        return Ok(Container { muxer: "image2", name: "PNG sequences", video: &[Png], audio: &[], options: &[], late_chapters: false });
    }
    let film = |muxer, name, video, audio, options, late_chapters| Container { muxer, name, video, audio, options, late_chapters };
    Ok(match ext.as_str() {
        "mp4" | "m4v" => film("mp4", "MP4 files", &[H264, Vp9], &[Aac, Mp3, Opus, Flac], FAST, false),
        "mov" => film("mov", "MOV files", &[H264, ProRes, DnxHr, Mjpeg, Png], &[Aac, Mp3, Pcm16, Pcm24], FAST, false),
        "mkv" => film("matroska", "MKV files", &[H264, Vp9, ProRes, DnxHr, Ffv1, Mjpeg, Png], &[Aac, Opus, Mp3, Flac, Pcm16, Pcm24], &[], true),
        "webm" => film("webm", "WebM files", &[Vp9], &[Opus], &[("cues_to_front", "1")], true),
        "mxf" => film("mxf", "MXF files", &[DnxHr, ProRes, H264, Ffv1], PCM, &[], false),
        "avi" => film("avi", "AVI files", &[H264, Mjpeg, Ffv1], &[Mp3, Aac, Pcm16, Pcm24], &[], false),
        "ts" | "mts" | "m2ts" => film("mpegts", "MPEG-TS files", &[H264], &[Aac, Mp3, Opus], &[], false),
        "gif" => film("gif", "GIF files", &[Gif], &[], &[], false),
        "wav" => film("wav", "WAV files", &[], PCM, &[("rf64", "auto")], false),
        "aif" | "aiff" => film("aiff", "AIFF files", &[], PCM, &[], false),
        "mp3" => film("mp3", "MP3 files", &[], &[Mp3], &[("id3v2_version", "3")], false),
        "flac" => film("flac", "FLAC files", &[], &[Flac], &[], false),
        "m4a" => film("ipod", "M4A files", &[], &[Aac], FAST, false),
        "aac" => film("adts", "AAC files", &[], &[Aac], &[], false),
        "ogg" | "oga" => film("ogg", "OGG files", &[], &[Opus, Flac], &[], false),
        "opus" => film("opus", "Opus files", &[], &[Opus], &[], false),
        "mka" => film("matroska", "MKA files", &[], &[Aac, Opus, Mp3, Flac, Pcm16, Pcm24], &[], true),
        "png" => return Err(MediaError::Unsupported("Give the PNG sequence a numbered name such as frame_%05d.png.".into())),
        "" => return Err(MediaError::Unsupported("The file name needs an ending such as .mp4, .mov or .wav.".into())),
        e => {
            return Err(MediaError::Unsupported(format!(
                "Files ending in .{e} cannot be written. Use mp4, mov, mkv, webm, mxf, avi, ts, gif, wav, aiff, mp3, flac, m4a, ogg or a numbered PNG name."
            )));
        }
    })
}

impl VideoCodec {
    pub fn name(self) -> &'static str {
        match self {
            VideoCodec::H264 => "H.264",
            VideoCodec::Vp9 => "VP9",
            VideoCodec::ProRes => "ProRes",
            VideoCodec::DnxHr => "DNxHR",
            VideoCodec::Ffv1 => "FFV1",
            VideoCodec::Mjpeg => "Motion JPEG",
            VideoCodec::Gif => "GIF",
            VideoCodec::Png => "PNG",
        }
    }
}

impl AudioCodec {
    pub fn name(self) -> &'static str {
        match self {
            AudioCodec::Aac => "AAC",
            AudioCodec::Opus => "Opus",
            AudioCodec::Mp3 => "MP3",
            AudioCodec::Flac => "FLAC",
            AudioCodec::Pcm16 => "PCM 16-bit",
            AudioCodec::Pcm24 => "PCM 24-bit",
        }
    }
}

fn listed<T: Copy>(all: &[T], name: impl Fn(T) -> &'static str) -> String {
    match all {
        [] => String::new(),
        [one] => name(*one).into(),
        [most @ .., last] => format!("{} or {}", most.iter().map(|c| name(*c)).collect::<Vec<_>>().join(", "), name(*last)),
    }
}

fn plan(path: &Path, settings: &ExportSettings) -> Result<(Container, Vec<String>)> {
    let c = container(path)?;
    let mut notes = vec![];
    match settings.video {
        Some(_) if c.video.is_empty() => {
            return Err(MediaError::Unsupported(format!("{} hold sound only. Turn the picture off, or save as mp4, mov or mkv.", c.name)));
        }
        Some(v) if !c.video.contains(&v) => {
            return Err(MediaError::Unsupported(format!(
                "{} cannot hold {}. Use {} here, or save as another type.",
                c.name,
                v.name(),
                listed(c.video, VideoCodec::name)
            )));
        }
        _ => {}
    }
    match settings.audio {
        // GIF and picture sequences never have sound, so this needs no decision from anybody.
        Some(_) if c.audio.is_empty() && settings.video.is_some() => notes.push(format!("{} have no sound, so only the picture was written.", c.name)),
        Some(a) if !c.audio.contains(&a) => {
            return Err(MediaError::Unsupported(format!(
                "{} cannot hold {} sound. Use {} here, or save as another type.",
                c.name,
                a.name(),
                listed(c.audio, AudioCodec::name)
            )));
        }
        _ => {}
    }
    if settings.video.is_none() && (settings.audio.is_none() || c.audio.is_empty()) {
        return Err(MediaError::Unsupported("There is nothing to write. Turn on the picture or the sound.".into()));
    }
    Ok((c, notes))
}

/// Tells whether these settings can be written to this file, before any work is done.
pub fn check_settings(path: &Path, settings: &ExportSettings) -> Result<()> {
    plan(path, settings).map(|_| ())
}

/// Settings that suit a file ending, for callers that only have a name.
pub fn settings_for(path: &Path) -> Result<ExportSettings> {
    let c = container(path)?;
    let audio = c.audio.first().copied().map(|a| if a == AudioCodec::Pcm16 { AudioCodec::Pcm24 } else { a });
    let video = match c.muxer {
        "mov" => Some(VideoCodec::H264),
        _ => c.video.first().copied(),
    };
    Ok(ExportSettings { video, audio: if c.muxer == "mov" { Some(AudioCodec::Aac) } else { audio }, ..Default::default() })
}

/// Strings for a C call that takes name, value, name, value, null.
struct Pairs {
    _keep: Vec<CString>,
    ptrs: Vec<*const c_char>,
}

impl Pairs {
    fn new(items: &[(String, String)]) -> Self {
        let keep: Vec<CString> = items.iter().flat_map(|(k, v)| [k, v]).map(|s| CString::new(s.replace('\0', "")).unwrap_or_default()).collect();
        let ptrs = keep.iter().map(|s| s.as_ptr()).chain([std::ptr::null()]).collect();
        Pairs { _keep: keep, ptrs }
    }
}

fn owned(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// One way to encode the picture.
struct Attempt {
    encoder: &'static str,
    pix_fmt: &'static str,
    options: Vec<(String, String)>,
    bit_rate: i64,
    qscale: i32,
    gop: i32,
}

struct Tags {
    full: bool,
    matrix: i32,
    transfer: i32,
    primaries: i32,
}

/// Bits per second that look like a constant quality, for hardware that only takes a rate.
fn matching_rate(w: u32, h: u32, fps: f64, quality: u8) -> i64 {
    (w as f64 * h as f64 * fps * 0.11 * 2f64.powf((23.0 - quality as f64) / 6.0)).clamp(200e3, 400e6) as i64
}

fn hardware(settings: &ExportSettings, w: u32, h: u32, fps: f64, gop: i32) -> Vec<Attempt> {
    let rate = settings.video_bitrate.map_or_else(|| matching_rate(w, h, fps, settings.quality), |b| b as i64);
    let make = |encoder, pix_fmt, options: &[(&str, &str)], bit_rate| Attempt { encoder, pix_fmt, options: owned(options), bit_rate, qscale: 0, gop };
    match settings.video {
        Some(VideoCodec::H264) if settings.bit_depth <= 8 && settings.color == ColorMode::Rec709 => {
            let cq = settings.quality.clamp(1, 51).to_string();
            let nv = if settings.video_bitrate.is_some() {
                make("h264_nvenc", "yuv420p", &[("preset", "p5"), ("rc", "vbr"), ("profile", "high")], rate)
            } else {
                make("h264_nvenc", "yuv420p", &[("preset", "p5"), ("rc", "vbr"), ("cq", &cq), ("profile", "high")], 0)
            };
            if cfg!(target_os = "macos") {
                vec![make("h264_videotoolbox", "yuv420p", &[("allow_sw", "0"), ("profile", "high")], rate)]
            } else if cfg!(windows) {
                vec![nv, make("h264_mf", "yuv420p", &[("hw_encoding", "1")], rate)]
            } else {
                vec![nv]
            }
        }
        _ => vec![],
    }
}

fn software(settings: &ExportSettings, w: u32, h: u32, gop: i32, alpha: bool, notes: &mut Vec<String>) -> Result<Attempt> {
    let deep = settings.bit_depth > 8 || settings.color != ColorMode::Rec709;
    let rate = settings.video_bitrate.map_or(0, |b| b.min(4_000_000_000) as i64);
    let speed = settings.speed.to_ascii_lowercase();
    const SPEEDS: [&str; 9] = ["ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow"];
    let rank = SPEEDS.iter().position(|s| *s == speed).unwrap_or(5);
    let profile = settings.profile.to_ascii_lowercase().replace([' ', '-', '_'], "");
    let bad = |list: &str| MediaError::Unsupported(format!("There is no profile called '{}'. Use {list}.", settings.profile));
    let pairs = |items: &[(&str, String)]| items.iter().map(|(a, b)| (a.to_string(), b.clone())).collect::<Vec<_>>();
    let codec = settings.video.unwrap_or(VideoCodec::H264);
    Ok(match codec {
        VideoCodec::H264 => {
            let mut options = pairs(&[("preset", SPEEDS[rank].into())]);
            if rate == 0 {
                // 0 would switch to a lossless profile that most players cannot show.
                options.push(("crf".into(), settings.quality.clamp(1, 51).to_string()));
            }
            Attempt { encoder: "libx264", pix_fmt: if deep { "yuv420p10le" } else { "yuv420p" }, options, bit_rate: rate, qscale: 0, gop }
        }
        VideoCodec::Vp9 => {
            let (deadline, cpu) = match rank {
                0 => ("realtime", 8),
                1 => ("realtime", 6),
                r => ("good", 7 - r.min(7) as i32),
            };
            let columns = (w.max(256) / 256).ilog2().min(4);
            let mut options = pairs(&[
                ("deadline", deadline.into()),
                ("cpu-used", cpu.min(5 + (rank < 2) as i32 * 3).to_string()),
                ("row-mt", "1".into()),
                ("tile-columns", columns.to_string()),
            ]);
            if rate == 0 {
                options.push(("crf".into(), (settings.quality.min(51) as u32 * 63 / 51).to_string()));
            }
            if alpha {
                options.push(("auto-alt-ref".into(), "0".into()));
            }
            let pix_fmt = match (alpha, deep) {
                (true, _) => "yuva420p",
                (_, true) => "yuv420p10le",
                _ => "yuv420p",
            };
            if alpha && deep {
                if settings.color != ColorMode::Rec709 {
                    return Err(MediaError::Unsupported("VP9 cannot store HDR and transparency together. Use ProRes 4444, or turn one of them off.".into()));
                }
                notes.push("VP9 stores transparency with 8 bits, so 8 bits were used.".into());
            }
            Attempt { encoder: "libvpx-vp9", pix_fmt, options, bit_rate: rate, qscale: 0, gop }
        }
        VideoCodec::ProRes => {
            let wanted = match profile.as_str() {
                "" if alpha => "4444",
                "" => "hq",
                "422hq" => "hq",
                "422" => "standard",
                "422lt" => "lt",
                "422proxy" => "proxy",
                "4444hq" => "4444xq",
                p @ ("proxy" | "lt" | "standard" | "hq" | "4444" | "4444xq") => p,
                _ => return Err(bad("proxy, lt, standard, hq, 4444 or 4444xq")),
            };
            let four = wanted.starts_with("4444");
            if alpha && !four {
                notes.push("Only ProRes 4444 keeps transparency, so 4444 was used.".into());
            }
            let name = if alpha && !four { "4444" } else { wanted };
            let pix_fmt = match (alpha, name.starts_with("4444")) {
                (true, _) => "yuva444p10le",
                (_, true) => "yuv444p10le",
                _ => "yuv422p10le",
            };
            let options = pairs(&[("profile", name.into()), ("vendor", "apl0".into()), ("alpha_bits", if alpha { "16" } else { "0" }.into())]);
            Attempt { encoder: "prores_ks", pix_fmt, options, bit_rate: 0, qscale: 0, gop: 0 }
        }
        VideoCodec::DnxHr => {
            let wanted = match profile.as_str() {
                "" if deep => "hqx",
                "" => "hq",
                p @ ("lb" | "sq" | "hq" | "hqx" | "444") => p,
                _ => return Err(bad("lb, sq, hq, hqx or 444")),
            };
            if settings.color != ColorMode::Rec709 && !matches!(wanted, "hqx" | "444") {
                return Err(MediaError::Unsupported("HDR needs 10 bits. Use the DNxHR profile hqx or 444.".into()));
            }
            if w < 256 || h < 120 {
                return Err(MediaError::Unsupported("DNxHR pictures must be at least 256 x 120.".into()));
            }
            let pix_fmt = match wanted {
                "444" => "yuv444p10le",
                "hqx" => "yuv422p10le",
                _ => "yuv422p",
            };
            Attempt { encoder: "dnxhd", pix_fmt, options: pairs(&[("profile", format!("dnxhr_{wanted}"))]), bit_rate: 0, qscale: 0, gop: 0 }
        }
        VideoCodec::Ffv1 => {
            let pix_fmt = match (alpha, deep) {
                (true, true) => "gbrap10le",
                (false, true) => "gbrp10le",
                (true, false) => "bgra",
                (false, false) => "bgr0",
            };
            let options = pairs(&[("level", "3".into()), ("slices", if h >= 720 { "16" } else { "4" }.into()), ("slicecrc", "1".into())]);
            Attempt { encoder: "ffv1", pix_fmt, options, bit_rate: 0, qscale: 0, gop: 1 }
        }
        VideoCodec::Mjpeg => {
            let q = 1.5 + (settings.quality.min(51) as f64 / 51.0).powf(1.9) * 20.0;
            Attempt { encoder: "mjpeg", pix_fmt: "yuvj422p", options: vec![], bit_rate: 0, qscale: q.round() as i32, gop: 0 }
        }
        VideoCodec::Png => {
            let pix_fmt = match (alpha, deep) {
                (true, true) => "rgba64be",
                (false, true) => "rgb48be",
                (true, false) => "rgba",
                (false, false) => "rgb24",
            };
            Attempt { encoder: "png", pix_fmt, options: pairs(&[("compression_level", "5".into()), ("pred", "mixed".into())]), bit_rate: 0, qscale: 0, gop: 0 }
        }
        VideoCodec::Gif => return Err(MediaError::Unsupported("GIF is written by its own encoder.".into())),
    })
}

/// Raw access to one output file.
pub(crate) struct Sink {
    pub ptr: *mut ffi::Out,
}

unsafe impl Send for Sink {}

impl Drop for Sink {
    fn drop(&mut self) {
        unsafe { ffi::vv_out_free(self.ptr) }
    }
}

enum Way {
    Ffmpeg(Sink),
    Gif { writer: Option<GifWriter<BufWriter<File>>>, last: Option<u64> },
}

/// Writes a file. The container follows the extension: mp4, mov, mkv, webm, gif, wav, mp3, flac, m4a, ogg, mxf, or a name with `%05d.png`.
///
/// The file gets its final name when `finish` succeeds. Until then it ends in `.part`, and it is removed if the encoder is dropped.
pub struct Encoder {
    path: PathBuf,
    part: Option<PathBuf>,
    way: Way,
    packer: Option<Packer>,
    size: (usize, usize),
    rate: Rate,
    sample_rate: u32,
    has_audio: bool,
    frames: i64,
    samples: i64,
    light: Light,
    hdr10: bool,
    late_chapters: bool,
    chapters: Vec<(f64, String)>,
    notes: Vec<String>,
    encoder: String,
    muxer: &'static str,
    done: bool,
}

/// A finished picture out of an encoder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    /// Its place in the part in the order of watching. The packets come in the order of decoding.
    pub shown: i64,
    /// Needs no other picture.
    pub key: bool,
    pub data: Vec<u8>,
    /// What travels beside it, such as the transparency of VP9.
    pub beside: Vec<u8>,
}

/// Encodes some pictures of a film without a file. `Encoder::packet` puts them into one later, together with others that
/// were made with the same settings.
pub struct PartEncoder {
    enc: Encoder,
    // The C side holds a pointer to it.
    got: Box<Vec<Packet>>,
    given: i64,
}

extern "C" fn take(user: *mut c_void, data: *const u8, size: c_int, side: *const u8, side_size: c_int, pts: i64, key: c_int) {
    let copy = |p: *const u8, n: c_int| if p.is_null() || n <= 0 { vec![] } else { unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec() };
    // SAFETY: `user` is the list of a `PartEncoder`, which lives longer than its encoder and is used by one thread at a time.
    let got = unsafe { &mut *user.cast::<Vec<Packet>>() };
    got.push(Packet { shown: pts, key: key != 0, data: copy(data, size), beside: copy(side, side_size) });
}

impl PartEncoder {
    /// `path` is the film this belongs to. Only its ending counts, and nothing is written there. `gop` is the most pictures
    /// between two full ones; None leaves it to the settings.
    pub fn create(path: &Path, settings: &ExportSettings, width: u32, height: u32, rate: Rate, gop: Option<i64>) -> Result<Self> {
        let mut settings = settings.clone();
        settings.audio = None;
        if let Some(g) = gop {
            settings.keyframe_interval = g as f64 / rate.fps().max(0.01);
        }
        let (c, mut notes) = plan(path, &settings)?;
        if matches!(settings.video, None | Some(VideoCodec::Gif)) || c.muxer == "image2" {
            return Err(MediaError::Unsupported("This kind of file is written in one piece.".into()));
        }
        let mut enc = Encoder::empty(path, None, &settings, c.muxer, width, height, rate, 48_000);
        let sink = new_sink(path, path, c.muxer, &[], &[])?;
        enc.open_video(&sink, &settings, width, height, c.muxer, &mut notes)?;
        enc.notes = notes;
        let mut got = Box::<Vec<Packet>>::default();
        unsafe { ffi::vv_out_take(sink.ptr, take, (&raw mut *got).cast()) };
        enc.way = Way::Ffmpeg(sink);
        Ok(PartEncoder { enc, got, given: 0 })
    }

    /// Name of the encoder in use, such as "libx264".
    pub fn encoder_name(&self) -> &str {
        &self.enc.encoder
    }

    /// What a player must know before the first picture. Only parts with the same one fit together.
    pub fn head(&self) -> Vec<u8> {
        self.enc.head()
    }

    pub fn video(&mut self, frame: &Frame) -> Result<()> {
        self.enc.video(frame)
    }

    /// The pictures that are finished by now, each of them once. Taking them away keeps the memory small.
    pub fn ready(&mut self) -> Vec<Packet> {
        let got = std::mem::take(&mut *self.got);
        self.given += got.len() as i64;
        got
    }

    /// The other pictures in the order they are decoded, with the brightest pixel and the brightest average in nits for HDR10.
    pub fn finish(mut self) -> Result<(Vec<Packet>, [f32; 2])> {
        if let Way::Ffmpeg(sink) = &self.enc.way {
            let r = unsafe { ffi::vv_out_flush(sink.ptr) };
            if r < 0 {
                return Err(write_error(&self.enc.path, log::reason(r)));
            }
        }
        let rest = self.ready();
        if self.given != self.enc.frames {
            return Err(write_error(&self.enc.path, format!("{} pictures went in and {} came out.", self.enc.frames, self.given)));
        }
        Ok((rest, [self.enc.light.peak, self.enc.light.average]))
    }
}

pub(crate) fn write_error(path: &Path, reason: String) -> MediaError {
    MediaError::Write { path: path.display().to_string(), reason }
}

/// A temporary name in the same folder, so that the last step is only a rename.
pub(crate) fn part_name(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

/// Unfinished films of this program. An export that hangs and was left behind keeps its name until it ends.
static OPEN: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);

fn open_films() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

fn claim(path: &Path) -> PathBuf {
    let mut open = open_films();
    let mut part = part_name(path);
    let mut n = 1;
    while open.contains(&part) {
        n += 1;
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{n}.part"));
        part = path.with_file_name(name);
    }
    open.push(part.clone());
    part
}

pub(crate) fn check_folder(path: &Path) -> Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if !dir.is_dir() {
        return Err(write_error(path, "The folder does not exist. Create it or choose another one.".into()));
    }
    if path.is_dir() {
        return Err(write_error(path, "There is already a folder with this name.".into()));
    }
    Ok(())
}

pub(crate) fn new_sink(path: &Path, target: &Path, muxer: &str, options: &[(String, String)], metadata: &[(String, String)]) -> Result<Sink> {
    log::init();
    let (c, m) = (c_path(target).map_err(|r| write_error(path, r))?, CString::new(muxer).unwrap_or_default());
    let (o, d) = (Pairs::new(options), Pairs::new(metadata));
    let mut ptr = std::ptr::null_mut();
    let r = unsafe { ffi::vv_out_new(c.as_ptr(), m.as_ptr(), o.ptrs.as_ptr(), d.ptrs.as_ptr(), &mut ptr) };
    if r < 0 { Err(write_error(path, log::reason(r))) } else { Ok(Sink { ptr }) }
}

impl Encoder {
    #[allow(clippy::too_many_arguments)]
    fn empty(path: &Path, part: Option<PathBuf>, settings: &ExportSettings, muxer: &'static str, width: u32, height: u32, rate: Rate, sample_rate: u32) -> Self {
        Encoder {
            path: path.to_path_buf(),
            part,
            way: Way::Gif { writer: None, last: None },
            packer: None,
            size: (width as usize, height as usize),
            rate,
            sample_rate,
            has_audio: false,
            frames: 0,
            samples: 0,
            light: Light::default(),
            hdr10: settings.video.is_some() && settings.color == ColorMode::Hdr10,
            late_chapters: false,
            chapters: vec![],
            notes: vec![],
            encoder: String::new(),
            muxer,
            done: false,
        }
    }

    /// `width`, `height`, `rate` and `sample_rate` describe what will be sent. Frames must already have the output size
    /// and hold working colour for `settings.color`.
    pub fn create(path: &Path, settings: &ExportSettings, width: u32, height: u32, rate: Rate, sample_rate: u32) -> Result<Self> {
        let (c, mut notes) = plan(path, settings)?;
        let has_video = settings.video.is_some();
        if has_video && (width == 0 || height == 0 || width > 32768 || height > 32768) {
            return Err(MediaError::Unsupported(format!("The picture size {width} x {height} cannot be written.")));
        }
        if rate.num == 0 || rate.den == 0 || !(0.01..=1000.0).contains(&rate.fps()) {
            return Err(MediaError::Unsupported("The frame rate must be between 0.01 and 1000.".into()));
        }
        let has_audio = settings.audio.is_some() && !c.audio.is_empty();
        if has_audio && !(1000..=768_000).contains(&sample_rate) {
            return Err(MediaError::Unsupported(format!("The sound rate {sample_rate} Hz cannot be written.")));
        }
        check_folder(path)?;
        let sequence = c.muxer == "image2";
        let part = (!sequence).then(|| claim(path));
        let target = part.clone().unwrap_or_else(|| path.to_path_buf());
        let mut e = Encoder::empty(path, part, settings, c.muxer, width, height, rate, sample_rate);
        e.has_audio = has_audio;
        e.late_chapters = c.late_chapters;
        e.chapters = settings.chapters.iter().filter(|(t, _)| t.is_finite() && *t >= 0.0).cloned().collect();
        e.chapters.sort_by(|a, b| a.0.total_cmp(&b.0));
        if settings.video == Some(VideoCodec::Gif) {
            if settings.color != ColorMode::Rec709 {
                return Err(MediaError::Unsupported("GIF cannot store HDR. Set the colour to Rec.709.".into()));
            }
            let file = File::create(&target).map_err(|x| write_error(path, format!("{x}.")))?;
            let comment =
                settings.metadata.iter().find(|(k, _)| k == "comment").or(settings.metadata.iter().find(|(k, _)| k == "title")).map_or("", |(_, v)| v);
            let w = GifWriter::new(BufWriter::new(file), width as usize, height as usize, settings.keep_alpha, comment)
                .map_err(|x| write_error(path, format!("{x}.")))?;
            if rate.fps() > 50.0 {
                notes.push("GIF shows at most 50 pictures a second, so some were left out.".into());
            }
            e.way = Way::Gif { writer: Some(w), last: None };
            e.encoder = "gif".into();
            e.notes = notes;
            return Ok(e);
        }
        let mut options = owned(c.options);
        if !e.chapters.is_empty() {
            // Moving the index to the front damages a file whose chapters are written at the end.
            options.retain(|(k, _)| k != "cues_to_front");
        }
        if sequence {
            options.push(("start_number".into(), "1".into()));
        }
        let sink = new_sink(path, &target, c.muxer, &options, &settings.metadata)?;
        if has_video {
            e.open_video(&sink, settings, width, height, c.muxer, &mut notes)?;
        }
        if has_audio {
            e.open_audio(&sink, settings, c.muxer)?;
        }
        let early = matches!(c.muxer, "mp4" | "mov" | "ipod" | "mp3" | "ogg" | "opus" | "flac");
        if !e.chapters.is_empty() && early {
            e.write_chapters(&sink, 0.0)?;
        } else if !e.chapters.is_empty() && !e.late_chapters {
            notes.push(format!("{} have no chapters, so they were left out.", c.name));
            e.chapters.clear();
        }
        let r = unsafe { ffi::vv_out_start(sink.ptr) };
        e.way = Way::Ffmpeg(sink);
        if r < 0 {
            return Err(write_error(path, log::reason(r)));
        }
        e.notes = notes;
        Ok(e)
    }

    fn open_video(&mut self, sink: &Sink, s: &ExportSettings, width: u32, height: u32, muxer: &str, notes: &mut Vec<String>) -> Result<()> {
        let codec = s.video.unwrap_or(VideoCodec::H264);
        let hdr = s.color != ColorMode::Rec709;
        if hdr && codec == VideoCodec::Mjpeg {
            return Err(MediaError::Unsupported("Motion JPEG cannot store HDR. Use H.264, VP9, ProRes, DNxHR or FFV1.".into()));
        }
        if hdr && s.bit_depth < 10 && matches!(codec, VideoCodec::H264 | VideoCodec::Vp9 | VideoCodec::Ffv1 | VideoCodec::Png) {
            notes.push("HDR needs 10 bits, so 10 bits were used.".into());
        }
        let can_alpha =
            matches!(codec, VideoCodec::Vp9 | VideoCodec::ProRes | VideoCodec::Ffv1 | VideoCodec::Png) && !(codec == VideoCodec::Vp9 && muxer == "mp4");
        let alpha = s.keep_alpha && can_alpha;
        if s.keep_alpha && !alpha {
            notes.push(format!("{} cannot store transparency here, so the picture was placed on black.", codec.name()));
        }
        let gop = (s.keyframe_interval.clamp(0.0, 600.0) * self.rate.fps()).round().max(1.0) as i32;
        // Half size chroma needs even sizes.
        let even = matches!(codec, VideoCodec::H264 | VideoCodec::Vp9 | VideoCodec::ProRes | VideoCodec::DnxHr | VideoCodec::Mjpeg);
        let (w, h) = if even { (width.next_multiple_of(2), height.next_multiple_of(2)) } else { (width, height) };
        if (w, h) != (width, height) {
            notes.push(format!("{} needs even sizes, so the picture was written as {w} x {h}.", codec.name()));
        }
        let mut ways = if s.hardware { hardware(s, w, h, self.rate.fps(), gop) } else { vec![] };
        let hard = ways.len();
        ways.push(software(s, w, h, gop, alpha, notes)?);
        let mut why = String::new();
        for (i, a) in ways.iter().enumerate() {
            let tags = match (Target::of(a.pix_fmt), s.color) {
                (Target::Yuv, _) if codec == VideoCodec::Mjpeg => Tags { full: true, matrix: MAT_601, transfer: TRC_709, primaries: PRI_709 },
                (t, ColorMode::Rec709) => Tags {
                    full: t != Target::Yuv,
                    matrix: if t == Target::Yuv { MAT_709 } else { MAT_RGB },
                    transfer: if codec == VideoCodec::Png { TRC_SRGB } else { TRC_709 },
                    primaries: PRI_709,
                },
                (t, mode) => Tags {
                    full: t != Target::Yuv,
                    matrix: if t == Target::Yuv { MAT_2020 } else { MAT_RGB },
                    transfer: if mode == ColorMode::Hdr10 { TRC_PQ } else { TRC_HLG },
                    primaries: PRI_2020,
                },
            };
            let (name, format, options) = (CString::new(a.encoder).unwrap_or_default(), CString::new(a.pix_fmt).unwrap_or_default(), Pairs::new(&a.options));
            let v = ffi::VideoOut {
                encoder: name.as_ptr(),
                pix_fmt: format.as_ptr(),
                options: options.ptrs.as_ptr(),
                width: w as i32,
                height: h as i32,
                rate_num: self.rate.num as i32,
                rate_den: self.rate.den as i32,
                tb_num: self.rate.den as i32,
                tb_den: self.rate.num as i32,
                gop: a.gop,
                // AVI has no place for the showing order, and MXF loses it for H.264.
                b_frames: if matches!(muxer, "avi" | "mxf") { 0 } else { -1 },
                threads: 0,
                bit_rate: a.bit_rate,
                qscale: a.qscale,
                full: tags.full as i32,
                matrix: tags.matrix,
                transfer: tags.transfer,
                primaries: tags.primaries,
                hdr10: self.hdr10 as i32,
                sar_num: 1,
                sar_den: 1,
                matrix3x3: std::ptr::null(),
            };
            let r = unsafe { ffi::vv_out_add_video(sink.ptr, &v) };
            if r < 0 {
                why = log::reason(r);
                continue;
            }
            if i >= hard && s.hardware {
                let because = if hard == 0 {
                    "no graphics card encoder handles this format".to_string()
                } else {
                    "no graphics card encoder could be started".to_string()
                };
                notes.push(format!("The film was encoded in software because {because}."));
            }
            self.encoder = a.encoder.into();
            self.packer = Some(Packer {
                target: Target::of(a.pix_fmt),
                mode: s.color,
                alpha,
                matrix: tags.matrix,
                full: tags.full,
                dither: matches!(a.pix_fmt, "yuv420p" | "yuv422p" | "yuva420p" | "yuvj422p"),
                light: self.hdr10,
                limit: s.limit_levels,
            });
            return Ok(());
        }
        Err(write_error(&self.path, why))
    }

    fn open_audio(&mut self, sink: &Sink, s: &ExportSettings, muxer: &str) -> Result<()> {
        let codec = s.audio.unwrap_or(AudioCodec::Aac);
        let big = muxer == "aiff";
        let bits = |low: u64, high: u64| s.audio_bitrate.clamp(low, high) as i64;
        let near = |rates: &[u32]| rates.iter().copied().find(|r| *r == self.sample_rate).unwrap_or(48_000);
        const AAC: &[u32] = &[96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000];
        let (encoder, rate, depth, bit_rate) = match codec {
            AudioCodec::Aac => ("aac", near(AAC), 0, bits(32_000, 512_000)),
            AudioCodec::Opus => ("libopus", 48_000, 0, bits(8_000, 510_000)),
            AudioCodec::Mp3 => ("libmp3lame", near(&[48000, 44100, 32000, 24000, 22050, 16000]), 0, bits(32_000, 320_000)),
            AudioCodec::Flac => ("flac", self.sample_rate, 24, 0),
            AudioCodec::Pcm16 => (if big { "pcm_s16be" } else { "pcm_s16le" }, self.sample_rate, 16, 0),
            AudioCodec::Pcm24 => (if big { "pcm_s24be" } else { "pcm_s24le" }, self.sample_rate, 24, 0),
        };
        let rate = if muxer == "mxf" { 48_000 } else { rate };
        let name = CString::new(encoder).unwrap_or_default();
        let a = ffi::AudioOut { encoder: name.as_ptr(), in_rate: self.sample_rate as i32, out_rate: rate as i32, bits: depth, bit_rate };
        let r = unsafe { ffi::vv_out_add_audio(sink.ptr, &a) };
        if r < 0 { Err(write_error(&self.path, log::reason(r))) } else { Ok(()) }
    }

    fn write_chapters(&self, sink: &Sink, end: f64) -> Result<()> {
        let times: Vec<f64> = self.chapters.iter().map(|c| c.0).collect();
        let titles: Vec<CString> = self.chapters.iter().map(|c| CString::new(c.1.replace('\0', "")).unwrap_or_default()).collect();
        let ptrs: Vec<*const c_char> = titles.iter().map(|t| t.as_ptr()).collect();
        let r = unsafe { ffi::vv_out_chapters(sink.ptr, times.as_ptr(), ptrs.as_ptr(), times.len() as i32, end) };
        if r < 0 { Err(write_error(&self.path, log::reason(r))) } else { Ok(()) }
    }

    /// Things the user should know, such as a fall back to software encoding.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Name of the encoder in use, such as "libx264".
    pub fn encoder_name(&self) -> &str {
        &self.encoder
    }

    /// The file that is being written, until `finish` gives it its name. A row of pictures has none.
    pub fn unfinished(&self) -> Option<&Path> {
        self.part.as_deref()
    }

    /// Size of the file so far.
    pub fn bytes_written(&self) -> u64 {
        match &self.way {
            Way::Ffmpeg(s) => unsafe { ffi::vv_out_bytes(s.ptr) }.max(0) as u64,
            Way::Gif { writer, .. } => writer.as_ref().map_or(0, |w| w.bytes()),
        }
    }

    pub fn video(&mut self, frame: &Frame) -> Result<()> {
        if frame.size() != self.size {
            return Err(MediaError::Unsupported(format!(
                "The picture is {} x {} but the film is {} x {}.",
                frame.width(),
                frame.height(),
                self.size.0,
                self.size.1
            )));
        }
        let n = self.frames;
        self.frames += 1;
        match &mut self.way {
            Way::Gif { writer, last } => {
                let at = (self.rate.seconds(n) * 100.0).round() as u64;
                if last.is_some_and(|l| at < l + 2) {
                    return Ok(());
                }
                *last = Some(at);
                writer.as_mut().map_or(Ok(()), |w| w.add(frame, at)).map_err(|e| write_error(&self.path, log::io(&e)))
            }
            Way::Ffmpeg(sink) => {
                let Some(packer) = &self.packer else {
                    return Err(MediaError::Unsupported("This file has no picture.".into()));
                };
                let mut pic = std::mem::MaybeUninit::<Pic>::zeroed();
                let r = unsafe { ffi::vv_out_picture(sink.ptr, pic.as_mut_ptr()) };
                if r < 0 {
                    return Err(write_error(&self.path, log::reason(r)));
                }
                let pic = unsafe { pic.assume_init() };
                let l = packer.pack(frame, &pic);
                self.light = Light { peak: self.light.peak.max(l.peak), average: self.light.average.max(l.average) };
                let r = unsafe { ffi::vv_out_send(sink.ptr, n) };
                if r < 0 { Err(write_error(&self.path, log::reason(r))) } else { Ok(()) }
            }
        }
    }

    /// What a player must know before the first picture. Empty for formats that say it in each picture.
    pub fn head(&self) -> Vec<u8> {
        let Way::Ffmpeg(sink) = &self.way else { return vec![] };
        let mut data = std::ptr::null();
        let n = unsafe { ffi::vv_out_head(sink.ptr, &mut data) };
        if data.is_null() || n <= 0 { vec![] } else { unsafe { std::slice::from_raw_parts(data, n as usize) }.to_vec() }
    }

    /// Writes a picture that a `PartEncoder` with the same settings finished, in place of `video`. `before` is how many
    /// pictures of the film lie before that part.
    pub fn packet(&mut self, p: &Packet, before: i64) -> Result<()> {
        let Way::Ffmpeg(sink) = &self.way else { return Err(MediaError::Unsupported("This kind of file is written in one piece.".into())) };
        if self.packer.is_none() {
            return Err(MediaError::Unsupported("This file has no picture.".into()));
        }
        let place = self.frames;
        self.frames += 1;
        let (data, beside) = (&p.data, &p.beside);
        let r = unsafe {
            ffi::vv_out_packet(sink.ptr, data.as_ptr(), data.len() as c_int, beside.as_ptr(), beside.len() as c_int, before + p.shown, place, p.key as c_int)
        };
        if r < 0 { Err(write_error(&self.path, log::reason(r))) } else { Ok(()) }
    }

    /// The brightest pixel and average of finished pictures, for HDR10.
    pub fn brightest(&mut self, [peak, average]: [f32; 2]) {
        self.light = Light { peak: self.light.peak.max(peak), average: self.light.average.max(average) };
    }

    /// Interleaved stereo.
    pub fn audio(&mut self, samples: &[f32]) -> Result<()> {
        if !self.has_audio {
            return Ok(());
        }
        let Way::Ffmpeg(sink) = &self.way else { return Ok(()) };
        for part in samples[..samples.len() & !1].chunks(1 << 16) {
            let n = part.len() / 2;
            self.samples += n as i64;
            let r = unsafe { ffi::vv_out_audio(sink.ptr, part.as_ptr(), n as i32) };
            if r < 0 {
                return Err(write_error(&self.path, log::reason(r)));
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        if self.packer.is_some() && self.frames == 0 {
            return Err(write_error(&self.path, "No pictures were sent.".into()));
        }
        let end = self.rate.seconds(self.frames).max(self.samples as f64 / self.sample_rate.max(1) as f64);
        match &mut self.way {
            Way::Gif { writer, .. } => {
                if self.frames == 0 {
                    return Err(write_error(&self.path, "No pictures were sent.".into()));
                }
                if let Some(w) = writer.take() {
                    w.finish((self.rate.seconds(self.frames) * 100.0).round() as u64).map_err(|e| write_error(&self.path, log::io(&e)))?;
                }
            }
            Way::Ffmpeg(sink) => {
                let ptr = sink.ptr;
                if self.hdr10 && self.light.peak > 0.0 {
                    unsafe { ffi::vv_out_light(ptr, self.light.peak.round() as i32, self.light.average.round() as i32) };
                }
                if self.late_chapters && !self.chapters.is_empty() {
                    let Way::Ffmpeg(sink) = &self.way else { unreachable!() };
                    self.write_chapters(sink, end)?;
                }
                let r = unsafe { ffi::vv_out_finish(ptr, self.sample_rate as i32) };
                if r < 0 {
                    return Err(write_error(&self.path, log::reason(r)));
                }
            }
        }
        // Closes the file, which Windows needs before a rename.
        self.way = Way::Gif { writer: None, last: None };
        if let (Some(part), Some(last)) = (&self.part, self.chapters.last()) {
            match self.muxer {
                "mp4" | "mov" | "ipod" => chapters::stretch(part, last.0, end),
                "mp3" => chapters::stretch_id3(part, end),
                _ => Ok(()),
            }
            .map_err(|e| write_error(&self.path, log::io(&e)))?;
        }
        if let Some(part) = &self.part {
            std::fs::rename(part, &self.path).map_err(|e| write_error(&self.path, log::io(&e)))?;
        }
        self.done = true;
        Ok(())
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if !self.done {
            self.way = Way::Gif { writer: None, last: None };
        }
        if let Some(part) = &self.part {
            if !self.done {
                let _ = std::fs::remove_file(part);
            }
            open_films().retain(|p| p != part);
        }
    }
}
