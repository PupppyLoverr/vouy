//! The picture that a design is rebuilt from: a file or base64 data.

use std::io::Cursor;

use base64::Engine;
use image::metadata::Orientation;
use image::{ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};

use crate::ops::{MAX_IMAGE_BYTES, MAX_IMAGE_SIDE};
use crate::tools::{ToolError, Workspace};

pub const EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
/// Measuring needs about 25 bytes for each pixel.
pub const MAX_PIXELS: u64 = 24_000_000;
/// Base64 has 4 characters for 3 bytes. The rest of a message must fit too.
pub const MAX_DATA: usize = 28 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Picture {
    /// The file as it was given.
    pub bytes: Vec<u8>,
    pub format: ImageFormat,
    /// Upright pixels.
    pub image: RgbaImage,
    /// Whether `bytes` hold the pixels in another orientation than `image`.
    pub turned: bool,
    /// Whether the file format changes colours a little.
    pub lossy: bool,
}

/// Reads the picture from `source`, a path in the workspace, or from `data`, base64 with or without `data:...;base64,` in front.
pub fn load(space: &Workspace, source: Option<&str>, data: Option<&str>) -> Result<Picture, ToolError> {
    let bytes = match (source, data) {
        (Some(path), None) => space.read(path, &EXTENSIONS, MAX_IMAGE_BYTES)?,
        (None, Some(data)) => {
            if data.len() > MAX_DATA {
                return Err(ToolError("The data is larger than 28 MB. Save the picture as a file and give its path as source.".into()));
            }
            let plain = if data.starts_with("data:") { data.split_once(',').map_or("", |(_, d)| d) } else { data };
            let packed: Vec<u8> = plain.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
            base64::engine::general_purpose::STANDARD.decode(packed).map_err(|_| ToolError("\"data\" is not base64.".into()))?
        }
        _ => return Err(ToolError("Give either \"source\", the path of a picture, or \"data\", the picture as base64.".into())),
    };
    decode(bytes)
}

pub fn decode(bytes: Vec<u8>) -> Result<Picture, ToolError> {
    let unreadable = || ToolError("The picture cannot be read.".into());
    let reader = || ImageReader::new(Cursor::new(&bytes)).with_guessed_format().map_err(|_| unreadable());
    let format = reader()?.format().filter(|f| matches!(f, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP));
    let format = format.ok_or_else(|| ToolError("Only PNG, JPEG and WebP pictures can be used.".into()))?;
    let (w, h) = reader()?.into_dimensions().map_err(|_| unreadable())?;
    if w == 0 || h == 0 {
        return Err(ToolError("The picture is empty.".into()));
    }
    if w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(ToolError(format!("The picture is too large: {w} by {h} pixels. It may have 24 million pixels.")));
    }
    let mut reader = reader()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| unreadable())?;
    let turn = decoder.orientation().map_err(|_| unreadable())?;
    let mut image = image::DynamicImage::from_decoder(decoder).map_err(|_| unreadable())?;
    image.apply_orientation(turn);
    let lossy = format == ImageFormat::Jpeg || (format == ImageFormat::WebP && bytes.windows(4).take(64).any(|b| b == b"VP8 "));
    Ok(Picture { image: image.into_rgba8(), bytes, format, turned: turn != Orientation::NoTransforms, lossy })
}

pub fn png(image: &RgbaImage) -> Result<Vec<u8>, ToolError> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png).map_err(|_| ToolError("The picture could not be written.".into()))?;
    Ok(out.into_inner())
}
