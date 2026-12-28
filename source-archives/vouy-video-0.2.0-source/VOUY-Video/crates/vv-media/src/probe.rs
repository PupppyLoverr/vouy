//! What a file holds.

mod recording;

pub use recording::describe as read_recording;

use crate::convert::Picture;
use crate::{MediaError, Result, ffi, log};
use std::ffi::CString;
use std::path::Path;
use vv_core::{MediaInfo, MediaKind, Rate};

/// An open file with a decoder for one of its streams.
pub(crate) struct Input {
    pub ptr: *mut ffi::In,
}

// Only one thread uses it at a time because every call needs `&mut`.
unsafe impl Send for Input {}

impl Drop for Input {
    fn drop(&mut self) {
        unsafe { ffi::vv_in_free(self.ptr) }
    }
}

pub(crate) enum Want {
    Video = 0,
    Audio = 1,
    Look = 2,
}

/// A path as FFmpeg wants it. The prefix stops names with a colon from being read as an address.
pub(crate) fn c_path(path: &Path) -> std::result::Result<CString, String> {
    #[cfg(unix)]
    let bytes = {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    };
    #[cfg(not(unix))]
    let bytes = path.to_str().ok_or("The file name has characters that cannot be read.")?.as_bytes().to_vec();
    let mut all = b"file:".to_vec();
    all.extend(bytes);
    CString::new(all).map_err(|_| "The file name has a zero character in it.".into())
}

/// Whether a path names a row of numbered pictures, such as `shot_%05d.png`.
pub fn is_pattern(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut rest = name.as_str();
    while let Some(i) = rest.find('%') {
        rest = &rest[i + 1..];
        let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if digits.starts_with('d') {
            return true;
        }
    }
    false
}

/// Says early and plainly why a file cannot be read.
fn check(path: &Path) -> std::result::Result<u64, String> {
    if is_pattern(path) && !path.exists() {
        return Ok(0);
    }
    let meta = std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "There is no such file.".to_string(),
        std::io::ErrorKind::PermissionDenied => "You do not have permission to read it.".to_string(),
        _ => format!("{e}."),
    })?;
    if meta.is_dir() {
        return Err("It is a folder, not a file.".into());
    }
    if !meta.is_file() {
        return Err("It is not a normal file.".into());
    }
    if meta.len() == 0 {
        return Err("The file is empty.".into());
    }
    Ok(meta.len())
}

pub(crate) fn open_error(path: &Path, reason: String) -> MediaError {
    MediaError::Open { path: path.display().to_string(), reason }
}

pub(crate) fn read_error(path: &Path, reason: String) -> MediaError {
    MediaError::Read { path: path.display().to_string(), reason }
}

impl Input {
    pub fn open(path: &Path, want: Want, threads: u32) -> Result<Input> {
        log::init();
        check(path).map_err(|r| open_error(path, r))?;
        let c = c_path(path).map_err(|r| open_error(path, r))?;
        let mut ptr = std::ptr::null_mut();
        let what = want as i32;
        let r = unsafe { ffi::vv_in_open(c.as_ptr(), what, threads.min(64) as i32, &mut ptr) };
        if r < 0 || ptr.is_null() {
            let reason = match what {
                0 if log::is(r, log::Code::NoStream) => "It has no picture.".to_string(),
                1 if log::is(r, log::Code::NoStream) => "It has no sound.".to_string(),
                _ => log::reason(r),
            };
            return Err(open_error(path, reason));
        }
        Ok(Input { ptr })
    }

    /// The next decoded picture. None at the end.
    pub fn next_picture(&mut self) -> std::result::Result<Option<Picture>, String> {
        let mut f = std::ptr::null_mut();
        match unsafe { ffi::vv_in_next(self.ptr, &mut f) } {
            0 => Ok(None),
            r if r < 0 || f.is_null() => Err(log::reason(r)),
            _ => Ok(Some(unsafe { Picture::new(f, self.ptr) })),
        }
    }

    pub fn raw_info(&mut self, first: Option<&Picture>) -> ffi::Info {
        let mut o = std::mem::MaybeUninit::<ffi::Info>::zeroed();
        unsafe {
            ffi::vv_in_info(self.ptr, first.map_or(std::ptr::null(), |p| p.ptr()), o.as_mut_ptr());
            o.assume_init()
        }
    }
}

fn container(names: &str, path: &Path) -> String {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut list = names.split(',');
    if list.clone().any(|n| n == ext) {
        return ext;
    }
    let first = list.next().unwrap_or("");
    match first {
        "matroska" if ext == "webm" => "webm".into(),
        "image2" => ext,
        f => f.trim_end_matches("_pipe").to_string(),
    }
}

pub(crate) fn media_info(raw: &ffi::Info, path: &Path) -> MediaInfo {
    let rate = if raw.rate_num > 0 && raw.rate_den > 0 { snap(raw.rate_num as u32, raw.rate_den as u32) } else { Rate::default() };
    let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let bit_rate = if raw.bit_rate > 0 {
        raw.bit_rate as u64
    } else if raw.duration > 0.0 {
        (size_bytes as f64 * 8.0 / raw.duration) as u64
    } else {
        0
    };
    MediaInfo {
        duration: raw.duration,
        width: raw.width.max(0) as u32,
        height: raw.height.max(0) as u32,
        rate,
        rotation: raw.rotation,
        has_video: raw.has_video != 0,
        has_audio: raw.has_audio != 0,
        has_alpha: raw.has_alpha != 0,
        channels: raw.channels.max(0) as u32,
        sample_rate: raw.sample_rate.max(0) as u32,
        video_codec: log::text(&raw.video_codec),
        audio_codec: log::text(&raw.audio_codec),
        pixel_format: log::text(&raw.pixel_format),
        color_primaries: log::text(&raw.primaries),
        color_transfer: log::text(&raw.transfer),
        color_space: log::text(&raw.space),
        full_range: raw.full_range != 0,
        bit_rate,
        container: container(&log::text(&raw.container), path),
        size_bytes,
        start: None,
        recorded: None,
        reel: None,
    }
}

/// Exact fractions for the usual rates, also when a file only gives an average such as 29.98.
fn snap(num: u32, den: u32) -> Rate {
    const USUAL: [(u32, u32); 16] = [
        (24000, 1001),
        (24, 1),
        (25, 1),
        (30000, 1001),
        (30, 1),
        (48000, 1001),
        (48, 1),
        (50, 1),
        (60000, 1001),
        (60, 1),
        (100, 1),
        (120000, 1001),
        (120, 1),
        (15, 1),
        (12, 1),
        (240, 1),
    ];
    let fps = num as f64 / den as f64;
    let near = |limit: f64| {
        let best = USUAL.iter().min_by(|a, b| {
            let d = |r: &(u32, u32)| (r.0 as f64 / r.1 as f64 - fps).abs();
            d(a).total_cmp(&d(b))
        })?;
        let v = best.0 as f64 / best.1 as f64;
        ((v - fps).abs() <= v * limit).then_some(Rate::new(best.0, best.1))
    };
    near(0.0004).unwrap_or_else(|| {
        // Short fractions such as 25/2 are meant as they are. Long ones are averages.
        if num <= 1000 && den <= 1001 { Rate::new(num, den) } else { near(0.004).unwrap_or_else(|| Rate::from_fps(fps)) }
    })
}

/// Pictures per second over the whole of an animated GIF. Each picture has its own length, so the first few say little.
pub(crate) fn even_rate(path: &Path, info: &MediaInfo) -> Option<Rate> {
    if !matches!(info.container.as_str(), "gif" | "apng") || info.duration <= 0.0 {
        return None;
    }
    let input = Input::open(path, Want::Look, 1).ok()?;
    let count = unsafe { ffi::vv_in_count(input.ptr, 100_000) };
    let rate = Rate::from_fps((count as f64 / info.duration * 1000.0).round() / 1000.0);
    (count > 1).then_some(rate)
}

/// Finds out what a file holds without decoding all of it. Width and height are for the upright picture with square pixels.
pub fn probe(path: &Path) -> Result<(MediaKind, MediaInfo)> {
    let mut input = Input::open(path, Want::Look, 1)?;
    let raw = input.raw_info(None);
    if raw.has_video == 0 && raw.has_audio == 0 {
        let reason = if raw.has_cover != 0 { "It holds only a cover picture." } else { "It has no picture or sound that this version can read." };
        return Err(open_error(path, reason.into()));
    }
    let maybe_still = raw.has_video != 0 && raw.has_audio == 0 && unsafe { ffi::vv_in_is_still_format(input.ptr) } != 0;
    let still = raw.still != 0 || (maybe_still && unsafe { ffi::vv_in_count(input.ptr, 2) } < 2);
    drop(input);
    if !still {
        let mut info = media_info(&raw, path);
        info.rate = even_rate(path, &info).unwrap_or(info.rate);
        if !is_pattern(path) {
            recording::describe(path, &mut info);
        }
        let kind = if info.has_video { MediaKind::Video } else { MediaKind::Audio };
        if info.has_video && (info.width < 1 || info.height < 1 || info.video_codec == "none") {
            return Err(open_error(path, "Its picture format is not known.".into()));
        }
        return Ok((kind, info));
    }
    // Stills keep their rotation and transparency inside the picture data, so decode it.
    let mut input = Input::open(path, Want::Video, 1)?;
    let first = input.next_picture().map_err(|r| open_error(path, r))?.ok_or_else(|| open_error(path, "The file is damaged.".into()))?;
    let raw = input.raw_info(Some(&first));
    let mut info = media_info(&raw, path);
    (info.width, info.height) = (first.upright().0 as u32, first.upright().1 as u32);
    info.duration = 0.0;
    info.bit_rate = 0;
    info.has_audio = false;
    Ok((MediaKind::Image, info))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_snap() {
        assert_eq!(snap(24000, 1001), Rate::new(24000, 1001));
        assert_eq!(snap(2997, 100), Rate::new(30000, 1001));
        assert_eq!(snap(359100, 11987), Rate::new(30000, 1001));
        assert_eq!(snap(25, 2), Rate::new(25, 2));
        assert_eq!(snap(1, 1), Rate::new(1, 1));
        assert_eq!(snap(19001, 1000), Rate::new(19001, 1000));
    }

    #[test]
    fn patterns() {
        assert!(is_pattern(Path::new("/a/shot_%05d.png")));
        assert!(!is_pattern(Path::new("/a/100% done.png")));
        assert!(!is_pattern(Path::new("/a%05d/x.png")));
    }
}
