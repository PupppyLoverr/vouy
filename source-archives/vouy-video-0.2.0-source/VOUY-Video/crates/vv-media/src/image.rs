//! Stills.

use crate::curves::{MAT_601, MAT_RGB, PRI_709, TRC_SRGB};
use crate::ffi::{self, Pic};
use crate::pack::{Packer, Target};
use crate::{MediaError, ReadOptions, Result, VideoReader, log};
use std::ffi::{CString, c_void};
use std::path::Path;
use vv_core::ColorMode;
use vv_frame::Frame;

pub fn read_image(path: &Path, max: Option<(usize, usize)>, mode: ColorMode) -> Result<Frame> {
    let f = VideoReader::open(path, ReadOptions::default())?.frame(0.0, max, mode)?;
    Ok(std::sync::Arc::try_unwrap(f).unwrap_or_else(|f| (*f).clone()))
}

fn has_alpha(f: &Frame) -> bool {
    use rayon::prelude::*;
    f.pixels().par_chunks(1 << 14).any(|c| c.iter().any(|p| p[3] < 0.998))
}

extern "C" fn take(user: *mut c_void, data: *const u8, size: i64) {
    // `user` is the vector passed by `ffmpeg` below, alive for the whole call.
    unsafe { (*user.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(data, size as usize)) }
}

fn ffmpeg(f: &Frame, encoder: &str, pix_fmt: &str, qscale: i32, alpha: bool) -> std::result::Result<Vec<u8>, String> {
    log::init();
    let (name, format) = (CString::new(encoder).unwrap_or_default(), CString::new(pix_fmt).unwrap_or_default());
    let target = Target::of(pix_fmt);
    let (full, matrix) = (true, if target == Target::Yuv { MAT_601 } else { MAT_RGB });
    let (mut e, mut frame) = (std::ptr::null_mut(), std::ptr::null_mut());
    let mut pic = std::mem::MaybeUninit::<Pic>::zeroed();
    let mut out = Vec::new();
    unsafe {
        let r = ffi::vv_image_new(
            name.as_ptr(),
            format.as_ptr(),
            f.width() as i32,
            f.height() as i32,
            qscale,
            full as i32,
            matrix,
            TRC_SRGB,
            PRI_709,
            &mut e,
            &mut frame,
            pic.as_mut_ptr(),
        );
        if r < 0 {
            return Err(log::reason(r));
        }
        Packer { target, mode: ColorMode::Rec709, alpha, matrix, full, dither: false, light: false, limit: false }.pack(f, &pic.assume_init());
        let r = ffi::vv_image_encode(e, frame, take, (&raw mut out).cast());
        ffi::vv_image_free(e, frame);
        if r < 0 {
            return Err(log::reason(r));
        }
    }
    Ok(out)
}

fn webp(f: &Frame, alpha: bool) -> std::result::Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut data = f.to_rgba8();
    let kind = if alpha {
        image_webp::ColorType::Rgba8
    } else {
        data = data.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        image_webp::ColorType::Rgb8
    };
    image_webp::WebPEncoder::new(&mut out).encode(&data, f.width() as u32, f.height() as u32, kind).map_err(|e| format!("{e}."))?;
    Ok(out)
}

/// PNG, JPEG, WebP (without loss) or TIFF (16 bits) bytes in memory, for previews sent over a network. `quality` is 1 to 100 and only matters for JPEG.
pub fn encode_image(frame: &Frame, format: &str, quality: u8) -> Result<Vec<u8>> {
    let alpha = has_alpha(frame);
    let format = format.trim_start_matches('.').to_ascii_lowercase();
    let made = match format.as_str() {
        "png" => ffmpeg(frame, "png", if alpha { "rgba" } else { "rgb24" }, 0, alpha),
        "jpg" | "jpeg" => {
            let q = quality.clamp(1, 100) as f32;
            let scale = (1.0 + (100.0 - q) * 0.3).round().clamp(1.0, 31.0) as i32;
            ffmpeg(frame, "mjpeg", if q >= 90.0 { "yuvj444p" } else { "yuvj420p" }, scale, false)
        }
        "tif" | "tiff" => ffmpeg(frame, "tiff", if alpha { "rgba64le" } else { "rgb48le" }, 0, alpha),
        "webp" => webp(frame, alpha),
        f => return Err(MediaError::Unsupported(format!("Pictures cannot be saved as '{f}'. Use png, jpg, tiff or webp."))),
    };
    made.map_err(MediaError::Unsupported)
}

/// Writes PNG, JPEG, TIFF or WebP by the extension.
pub fn write_image(path: &Path, frame: &Frame) -> Result<()> {
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    if ext.is_empty() {
        return Err(MediaError::Unsupported("The picture's file name needs an ending: png, jpg, tiff or webp.".into()));
    }
    let bytes = encode_image(frame, &ext, 95)?;
    std::fs::write(path, bytes).map_err(|e| MediaError::Write { path: path.display().to_string(), reason: crate::log::io(&e) })
}
