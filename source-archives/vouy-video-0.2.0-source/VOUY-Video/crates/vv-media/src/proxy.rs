use crate::convert::Converter;
use crate::encode::{Sink, check_folder, new_sink, part_name, write_error};
use crate::probe::{Input, Want, read_error};
use crate::{AudioReader, ColorMode, Encoder, ExportSettings, MediaError, ReadOptions, Result, VideoCodec, VideoReader, curves, ffi, log};
use std::ffi::{CString, c_char};
use std::path::{Path, PathBuf};
use vv_core::MediaInfo;
use vv_frame::Frame;

const SOUND_RATE: u32 = 48_000;

/// Reads only the full pictures of a film, the ones that need no other picture before them. They lie seconds apart in many
/// files, and one costs about the same wherever it is.
pub struct KeyReader {
    path: PathBuf,
    input: Input,
    converter: Converter,
    zero: i64,
    tick: f64,
}

impl KeyReader {
    pub fn open(path: &Path) -> Result<Self> {
        let input = Input::open(path, Want::Video, 1)?;
        let (mut num, mut den) = (0, 1);
        let zero = unsafe {
            ffi::vv_in_time_base(input.ptr, &mut num, &mut den);
            ffi::vv_in_zero(input.ptr)
        };
        let tick = if num > 0 && den > 0 { num as f64 / den as f64 } else { 1e-3 };
        Ok(KeyReader { path: path.to_path_buf(), input, converter: Converter::new(1), zero, tick })
    }

    /// About where the last full picture at or before `seconds` is, from the index of the file and without decoding. It can be
    /// a few pictures early. None when the file has no index that reaches there.
    pub fn before(&self, seconds: f64) -> Option<f64> {
        let k = unsafe { ffi::vv_in_keyframe(self.input.ptr, self.zero + (seconds / self.tick) as i64) };
        (k != ffi::NO_PTS).then(|| ((k - self.zero) as f64 * self.tick).max(0.0))
    }

    /// The full picture at or before `seconds`, and its time. In some files it is one just after.
    pub fn picture(&mut self, seconds: f64, max: (usize, usize)) -> Result<Option<(Frame, f64)>> {
        if unsafe { ffi::vv_in_rewind_only(self.input.ptr) } != 0 {
            return Ok(None);
        }
        unsafe { ffi::vv_in_seek(self.input.ptr, self.zero + (seconds / self.tick) as i64) };
        let fail = |r: String| read_error(&self.path, r);
        let Some(p) = self.input.next_picture().map_err(fail)? else { return Ok(None) };
        let at = (p.pic.pts - self.zero) as f64 * self.tick;
        Ok(Some((self.converter.frame(&p, Some(max), ColorMode::Rec709).map_err(fail)?, at)))
    }
}

/// Makes a small, easy to decode copy for editing. `height` is the short side of the picture, so a
/// phone film held upright keeps its detail. Pictures keep their exact times and colour, HDR included.
///
/// The copy is H.264 in MP4 with a keyframe at least twice a second. Films with transparency become
/// ProRes 4444 inside a QuickTime file, whatever the ending of `target`, because H.264 has no transparency.
pub fn make_proxy(source: &Path, target: &Path, height: u32, progress: &dyn Fn(f64) -> bool) -> Result<()> {
    check_folder(target)?;
    if source == target || source.canonicalize().ok().is_some_and(|s| target.canonicalize().ok() == Some(s)) {
        return Err(write_error(target, "The copy cannot replace the original file.".into()));
    }
    let height = if height == 0 { 540 } else { height.clamp(64, 4320) };
    let part = part_name(target);
    let mut reader = VideoReader::open(source, ReadOptions::default())?;
    let info = reader.info().clone();
    let made = if info.has_alpha {
        with_alpha(&mut reader, &info, source, &part, height, progress)
    } else {
        plain(&mut reader, &info, source, &part, height, progress)
    };
    drop(reader);
    if let Err(e) = made.and_then(|_| std::fs::rename(&part, target).map_err(|e| write_error(target, format!("{e}.")))) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(())
}

fn small(w: u32, h: u32, short: u32) -> (u32, u32) {
    let k = (short as f64 / w.min(h).max(1) as f64).min(1.0);
    let even = |v: u32| (((v as f64 * k) / 2.0).round() as u32 * 2).max(16);
    (even(w), even(h))
}

fn sound(source: &Path, info: &MediaInfo) -> Option<AudioReader> {
    if info.has_audio { AudioReader::open(source, SOUND_RATE).ok() } else { None }
}

fn plain(reader: &mut VideoReader, info: &MediaInfo, source: &Path, part: &Path, short: u32, progress: &dyn Fn(f64) -> bool) -> Result<()> {
    let hdr = matches!(info.color_transfer.as_str(), "smpte2084" | "arib-std-b67");
    let (first, _) = reader.picture(0.0)?;
    let p = first.pic;
    // Pixels are made square but the picture is not turned. The rotation is stored in the file instead.
    let (uw, uh) = first.upright();
    let (w, h) = small(uw as u32, uh as u32, short);
    let (w, h) = if p.transpose != 0 { (h, w) } else { (w, h) };
    let one = 1 << 16;
    let turn: [i32; 9] = match (p.transpose != 0, p.flip_x != 0, p.flip_y != 0) {
        (false, x, y) => [if x { -one } else { one }, 0, 0, 0, if y { -one } else { one }, 0, 0, 0, 1 << 30],
        (true, x, y) => [0, if y { -one } else { one }, 0, if x { -one } else { one }, 0, 0, 0, 0, 1 << 30],
    };
    let turned = p.transpose != 0 || p.flip_x != 0 || p.flip_y != 0;
    let sink = new_sink(part, part, "mp4", &[("movflags".into(), "+faststart+write_colr".into())], &[])?;
    let (name, format) = (c"libx264", if hdr { c"yuv420p10le" } else { c"yuv420p" });
    let words: Vec<CString> = ["preset", "superfast", "crf", "20", "tune", "fastdecode"].iter().map(|s| CString::new(*s).unwrap_or_default()).collect();
    let options: Vec<*const c_char> = words.iter().map(|w| w.as_ptr()).chain([std::ptr::null()]).collect();
    // A fine clock keeps uneven pictures where they were.
    let (tb_num, tb_den) = (1, 90_000);
    let v = ffi::VideoOut {
        encoder: name.as_ptr(),
        pix_fmt: format.as_ptr(),
        options: options.as_ptr(),
        width: w as i32,
        height: h as i32,
        rate_num: info.rate.num as i32,
        rate_den: info.rate.den.max(1) as i32,
        tb_num,
        tb_den,
        gop: ((info.rate.fps() / 2.0).round() as i32).clamp(1, 30),
        b_frames: 0,
        threads: 0,
        bit_rate: 0,
        qscale: 0,
        full: (p.full != 0) as i32,
        matrix: if p.rgb != 0 { curves::MAT_709 } else { curves::guess_matrix(p.matrix, p.primaries, p.transfer, p.w, p.h) },
        transfer: p.transfer,
        primaries: p.primaries,
        hdr10: 0,
        sar_num: 1,
        sar_den: 1,
        matrix3x3: if turned { turn.as_ptr() } else { std::ptr::null() },
    };
    let fail = |r: i32| write_error(part, log::reason(r));
    let r = unsafe { ffi::vv_out_add_video(sink.ptr, &v) };
    if r < 0 {
        return Err(fail(r));
    }
    let mut audio = sound(source, info);
    if audio.is_some() {
        let a = ffi::AudioOut { encoder: c"aac".as_ptr(), in_rate: SOUND_RATE as i32, out_rate: SOUND_RATE as i32, bits: 0, bit_rate: 192_000 };
        let r = unsafe { ffi::vv_out_add_audio(sink.ptr, &a) };
        if r < 0 {
            return Err(fail(r));
        }
    }
    let r = unsafe { ffi::vv_out_start(sink.ptr) };
    if r < 0 {
        return Err(fail(r));
    }
    let mut scaler = Converter::new(std::thread::available_parallelism().map_or(4, |n| n.get().min(4)) as i32);
    let kind = if hdr { 7 } else { 6 };
    let mut time = 0.0;
    let mut wrote = 0i64;
    let mut last = -1i64;
    loop {
        let (start, long) = reader.timing(time)?;
        let ticks = (start * tb_den as f64).round() as i64;
        if ticks <= last {
            break;
        }
        last = ticks;
        let (picture, _) = reader.picture(time)?;
        let s = scaler.scale(picture, w as usize, h as usize, kind).map_err(|r| crate::probe::read_error(source, r))?;
        let r = unsafe { ffi::vv_out_send_frame(sink.ptr, s.ptr(), ticks) };
        if r < 0 {
            return Err(fail(r));
        }
        if let Some(a) = &mut audio {
            pour(a, &sink, &mut wrote, ((start + long) * SOUND_RATE as f64) as i64)?;
        }
        if !progress((start / info.duration.max(1e-6)).clamp(0.0, 1.0)) {
            return Err(MediaError::Cancelled);
        }
        time = start + long.max(1e-4);
    }
    if let Some(a) = &mut audio {
        let all = a.len();
        pour(a, &sink, &mut wrote, all)?;
    }
    let r = unsafe { ffi::vv_out_finish(sink.ptr, SOUND_RATE as i32) };
    if r < 0 {
        return Err(fail(r));
    }
    progress(1.0);
    Ok(())
}

fn pour(a: &mut AudioReader, sink: &Sink, wrote: &mut i64, until: i64) -> Result<()> {
    let until = until.min(a.len());
    let mut buf = vec![0.0f32; 16384];
    while *wrote < until {
        let n = (until - *wrote).min(8192);
        a.read(*wrote, &mut buf[..n as usize * 2])?;
        let r = unsafe { ffi::vv_out_audio(sink.ptr, buf.as_ptr(), n as i32) };
        if r < 0 {
            return Err(MediaError::Unsupported(log::reason(r)));
        }
        *wrote += n;
    }
    Ok(())
}

fn with_alpha(reader: &mut VideoReader, info: &MediaInfo, source: &Path, part: &Path, short: u32, progress: &dyn Fn(f64) -> bool) -> Result<()> {
    let (w, h) = small(info.width, info.height, short);
    // The encoder picks the container by name, so it works on a .mov name that is moved afterwards.
    let mov = part.with_extension("mov");
    let settings = ExportSettings {
        video: Some(VideoCodec::ProRes),
        profile: "4444".into(),
        keep_alpha: true,
        audio: info.has_audio.then_some(crate::AudioCodec::Pcm16),
        ..Default::default()
    };
    let mut e = Encoder::create(&mov, &settings, w, h, info.rate, SOUND_RATE)?;
    let mut audio = sound(source, info);
    let frames = info.rate.frames(info.duration).max(1);
    let mut buf = vec![];
    for n in 0..frames {
        let f = reader.frame(info.rate.seconds(n), Some((w as usize, h as usize)), ColorMode::Rec709)?;
        if f.size() == (w as usize, h as usize) {
            e.video(&f)?
        } else {
            e.video(&f.resized(w as usize, h as usize))?
        }
        if let Some(a) = &mut audio {
            let (from, to) = (info.rate.sample(n, SOUND_RATE), info.rate.sample(n + 1, SOUND_RATE));
            buf.resize((to - from) as usize * 2, 0.0);
            a.read(from, &mut buf)?;
            e.audio(&buf)?;
        }
        if !progress(n as f64 / frames as f64) {
            return Err(MediaError::Cancelled);
        }
    }
    e.finish()?;
    progress(1.0);
    std::fs::rename(&mov, part).map_err(|e| write_error(part, format!("{e}.")))
}
