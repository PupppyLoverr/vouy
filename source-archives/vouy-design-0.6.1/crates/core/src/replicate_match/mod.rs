//! Measures how close a design is to a picture of the original, and fits layers to it.
//!
//! Everything here works in the pixels of the original. `Picture::scale` turns units of the frame into them.

mod fit;
mod nudge;
mod score;
mod sheet;

use std::io::Cursor;

use image::{ImageFormat, ImageReader, Limits};
use vds_doc::{Document, NodeId, NodeKind, Rect};
use vds_engine::util;

pub use fit::{Ask, Fit, Found, all_families, apply_fit, evened, fit_text};
pub use nudge::{Nudged, apply_nudge, nudge};
pub use score::{Hint, Region, Score, regions, score};
pub use sheet::side_by_side;

use crate::editor::{EditError, EditResult};

/// Bytes of a picture that arrives inside a call, before it is decoded.
pub const MAX_DATA: usize = 12 * 1024 * 1024;
const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 32_000_000;
/// A difference up to this in every channel is hard to see.
pub const NEAR: u8 = 8;

type Pixel = [u8; 4];

/// Pixels with straight alpha.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Pixel>,
}

/// A part of a picture: left, top, right and bottom, without the last ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Area {
    pub fn w(&self) -> usize {
        self.x1 - self.x0
    }

    pub fn h(&self) -> usize {
        self.y1 - self.y0
    }

    pub fn size(&self) -> usize {
        self.w() * self.h()
    }

    /// The pixels that `r` touches, as far as they are in a picture of `w` by `h`.
    pub fn around(r: &Rect, w: usize, h: usize) -> Option<Self> {
        let edge = |v: f32, max: usize| v.clamp(0., max as f32) as usize;
        // Sizes that went through a scale are off by a rounding error.
        let (x0, y0) = (edge((r.x + 0.01).floor(), w), edge((r.y + 0.01).floor(), h));
        let (x1, y1) = (edge((r.x + r.w - 0.01).ceil(), w), edge((r.y + r.h - 0.01).ceil(), h));
        (x1 > x0 && y1 > y0).then_some(Self { x0, y0, x1, y1 })
    }

    fn grown(&self, by: usize, w: usize, h: usize) -> Self {
        Self { x0: self.x0.saturating_sub(by), y0: self.y0.saturating_sub(by), x1: (self.x1 + by).min(w), y1: (self.y1 + by).min(h) }
    }

    fn overlap(&self, o: &Self) -> usize {
        self.x1.min(o.x1).saturating_sub(self.x0.max(o.x0)) * self.y1.min(o.y1).saturating_sub(self.y0.max(o.y0))
    }

    pub fn joined(&self, o: &Self) -> Self {
        Self { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }

    pub fn rect(&self, scale: f32) -> Rect {
        Rect::new(self.x0 as f32 / scale, self.y0 as f32 / scale, self.w() as f32 / scale, self.h() as f32 / scale)
    }
}

impl Picture {
    /// Reads a PNG, JPEG or WebP file.
    pub fn read(bytes: &[u8]) -> EditResult<Self> {
        let bad = |why: &str| EditError::invalid(format!("The original cannot be read: {why}"));
        let reader = || ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| bad("it is no picture."));
        let format = reader()?.format();
        if !matches!(format, Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)) {
            return Err(bad("it is not a PNG, JPEG or WebP picture."));
        }
        let (w, h) = reader()?.into_dimensions().map_err(|e| bad(&format!("{e}.")))?;
        if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
            return Err(bad(&format!("it has {w} by {h} pixels. At most 32 million are allowed, and {MAX_SIDE} on a side.")));
        }
        let mut reader = reader()?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_SIDE);
        limits.max_image_height = Some(MAX_SIDE);
        limits.max_alloc = Some(MAX_PIXELS * 16);
        reader.limits(limits);
        let made = reader.decode().map_err(|e| bad(&format!("{e}.")))?.to_rgba8();
        Ok(Self { w: made.width() as usize, h: made.height() as usize, px: made.pixels().map(|p| p.0).collect() })
    }

    pub fn whole(&self) -> Area {
        Area { x0: 0, y0: 0, x1: self.w, y1: self.h }
    }

    pub fn at(&self, x: usize, y: usize) -> Pixel {
        self.px[y * self.w + x]
    }

    fn row(&self, y: usize, a: &Area) -> &[Pixel] {
        &self.px[y * self.w + a.x0..y * self.w + a.x1]
    }
}

/// The app rounds a width up to whole pixels. A usual scale that explains the width keeps edges sharp.
fn usual_scale(frame: f32, original: f32) -> f32 {
    let off = |s: &f32| (frame * s - original).abs();
    [0.5, 1., 1.5, 2., 3., 4.].into_iter().find(|s| off(s) < 1. && off(s) < original * 0.01).unwrap_or(original / frame)
}

/// Pixels of the original for one unit of the frame.
pub fn scale_of(doc: &Document, frame: NodeId, original: &Picture) -> EditResult<f32> {
    let n = doc.get(frame).ok_or_else(|| EditError::invalid("There is no such frame."))?;
    if matches!(n.kind, NodeKind::Page { .. }) {
        return Err(EditError::invalid("That is a page. Name the frame that stands for the picture."));
    }
    if n.size.x < 1. || n.size.y < 1. {
        return Err(EditError::invalid("This layer has no area to compare."));
    }
    let scale = usual_scale(n.size.x, original.w as f32);
    let (w, h) = (n.size.x * scale, n.size.y * scale);
    if !(0.05..=16.).contains(&scale) || h > MAX_SIDE as f32 || f64::from(w) * f64::from(h) > 2. * MAX_PIXELS as f64 {
        return Err(EditError::invalid(format!(
            "The frame is {} by {} and the original {} by {} pixels. That does not fit together.",
            n.size.x, n.size.y, original.w, original.h
        )));
    }
    Ok(scale)
}

/// The frame as the app draws it, cut or filled up with nothing to the size of the original.
pub fn draw(doc: &Document, frame: NodeId, scale: f32, w: usize, h: usize) -> EditResult<Picture> {
    let drawn = vds_render::render_node(doc, frame, scale).ok_or_else(|| EditError::invalid("The frame could not be drawn."))?;
    let mut px = vec![[0; 4]; w * h];
    let (dw, dh) = (drawn.width() as usize, drawn.height() as usize);
    let all = drawn.pixels();
    for y in 0..h.min(dh) {
        for x in 0..w.min(dw) {
            let c = all[y * dw + x].demultiply();
            px[y * w + x] = [c.red(), c.green(), c.blue(), c.alpha()];
        }
    }
    Ok(Picture { w, h, px })
}

/// A visible layer in the frame, back to front.
#[derive(Clone, Debug)]
pub struct Part {
    pub id: NodeId,
    pub rect: Rect,
    pub text: bool,
    pub holds: bool,
}

/// The box of a layer in pixels of the original.
pub fn box_of(doc: &Document, frame: NodeId, id: NodeId, scale: f32) -> Option<Rect> {
    let n = doc.get(id)?;
    let m = doc.world_transform(frame).invert()? * doc.world_transform(id);
    let r = util::aabb_of(&util::rect_corners(&n.local_bounds()).map(|p| m.apply(p)));
    Some(Rect::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale))
}

pub fn parts(doc: &Document, frame: NodeId, scale: f32) -> Vec<Part> {
    let mut out = Vec::new();
    let mut open = vec![frame];
    while let Some(id) = open.pop() {
        let Some(n) = doc.get(id).filter(|n| n.visible || n.id == frame) else { continue };
        if let Some(rect) = box_of(doc, frame, id, scale) {
            out.push(Part { id, rect, text: matches!(n.kind, NodeKind::Text(_)), holds: !n.children.is_empty() });
        }
        open.extend(n.children.iter().rev());
    }
    out
}

/// The pixel on white, as the eye has it.
fn seen(p: Pixel) -> [u8; 3] {
    let a = u32::from(p[3]);
    if a == 255 {
        return [p[0], p[1], p[2]];
    }
    [0, 1, 2].map(|i| ((u32::from(p[i]) * a + 255 * (255 - a) + 127) / 255) as u8)
}

fn luma(p: Pixel) -> u8 {
    let [r, g, b] = seen(p).map(u32::from);
    ((r * 299 + g * 587 + b * 114 + 500) / 1000) as u8
}

/// The largest difference of a channel. Transparent pixels are all the same, and never the same as white.
fn distance(a: Pixel, b: Pixel) -> u8 {
    if a == b || (a[3] == 0 && b[3] == 0) {
        return 0;
    }
    let (s, t) = (seen(a), seen(b));
    let most = (0..3).map(|i| s[i].abs_diff(t[i])).max().unwrap_or(0);
    // Colours that differ only below a rounding step still are not equal.
    most.max(a[3].abs_diff(b[3])).max(1)
}
