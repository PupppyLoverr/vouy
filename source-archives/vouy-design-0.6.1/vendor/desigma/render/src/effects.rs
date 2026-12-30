//! Drop shadows and inner shadows, computed on small
//! region pixmaps around the node and composited onto the target.

use crate::blur::{gaussian_blur_at, Edges};
use crate::paint::sk_color;
use vds_doc as d;
use std::cell::Cell;
use tiny_skia as sk;

/// Draws the node silhouette into a pixmap: `(pixmap, dx, dy, grow, opaque)`.
/// `dx, dy` translate in device pixels after the node transform, `grow` expands
/// (positive) or erodes (negative) the shape in local units, `opaque` ignores
/// fill alpha.
pub type Sil<'a> = &'a dyn Fn(&mut sk::Pixmap, f32, f32, f32, bool);

const MAX_REGION_PIXELS: u64 = 48_000_000;

thread_local! {
    /// Absolute device position of the current render target's pixel (0, 0):
    /// lets large blurs anchor their reduced-resolution grid to absolute
    /// pixels, so tiles and full renders agree exactly.
    static GRID_ORIGIN: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}

/// Sets the grid origin for renders on this thread from the root transform
/// (page space to target pixels).
pub(crate) fn set_grid_origin(ts: &sk::Transform) {
    let o = (-ts.tx.round(), -ts.ty.round());
    let clamp = |v: f32| if v.is_finite() { v.clamp(-1.0e9, 1.0e9) as i32 } else { 0 };
    GRID_ORIGIN.with(|g| g.set((clamp(o.0), clamp(o.1))));
}

/// Runs `f` with pixel (0, 0) at the absolute position `at`.
pub(crate) fn with_grid<T>(at: (i32, i32), f: impl FnOnce() -> T) -> T {
    let before = GRID_ORIGIN.with(|g| g.replace(at));
    let out = f();
    GRID_ORIGIN.with(|g| g.set(before));
    out
}

/// Absolute grid position of the target pixel `(x, y)`.
pub(crate) fn grid_pos(x: i32, y: i32) -> (i32, i32) {
    let (gx, gy) = GRID_ORIGIN.with(|g| g.get());
    (gx.wrapping_add(x), gy.wrapping_add(y))
}

/// Device-space bounding box (x0, y0, x1, y1).
pub type BBox = (f32, f32, f32, f32);

/// Integer region around `bbox` grown by `margin`, limited to the target
/// expanded by `margin`.
pub(crate) fn region(bbox: BBox, margin: f32, tw: u32, th: u32) -> Option<(i32, i32, u32, u32)> {
    let x0 = ((bbox.0 - margin).floor() as i32).max(-(margin.ceil() as i32));
    let y0 = ((bbox.1 - margin).floor() as i32).max(-(margin.ceil() as i32));
    let x1 = ((bbox.2 + margin).ceil() as i32).min(tw as i32 + margin.ceil() as i32);
    let y1 = ((bbox.3 + margin).ceil() as i32).min(th as i32 + margin.ceil() as i32);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    if (w as u64) * (h as u64) > MAX_REGION_PIXELS {
        return None;
    }
    Some((x0, y0, w, h))
}

fn colorize(pm: &mut sk::Pixmap, color: sk::Color) {
    let mut p = sk::Paint { blend_mode: sk::BlendMode::SourceIn, ..Default::default() };
    p.set_color(color);
    if let Some(r) = sk::Rect::from_xywh(0.0, 0.0, pm.width() as f32, pm.height() as f32) {
        pm.fill_rect(r, &p, sk::Transform::identity(), None);
    }
}

pub(crate) fn composite(target: &mut sk::Pixmap, x: i32, y: i32, pm: &sk::Pixmap, blend: sk::BlendMode, clip: Option<&sk::Mask>) {
    let pp = sk::PixmapPaint { blend_mode: blend, ..Default::default() };
    target.draw_pixmap(x, y, pm.as_ref(), &pp, sk::Transform::identity(), clip);
}

#[allow(clippy::too_many_arguments)]
pub fn drop_shadow(
    target: &mut sk::Pixmap,
    clip: Option<&sk::Mask>,
    bbox: BBox,
    scale: f32,
    color: &d::Color,
    offset: d::Vec2,
    radius: f32,
    spread: f32,
    show_behind: bool,
    alpha: f32,
    sil: Sil,
) {
    drop_shadow_with(
        &|pm, s, o| gaussian_blur_at(pm, s, o, Edges::Margined),
        target,
        clip,
        bbox,
        scale,
        color,
        offset,
        radius,
        spread,
        show_behind,
        alpha,
        sil,
    );
}

/// Blur function: `(pixmap, sigma, absolute origin of pixel (0, 0))`.
pub(crate) type BlurFn<'a> = &'a dyn Fn(&mut sk::Pixmap, f32, (i32, i32));

/// [`drop_shadow`] with an explicit blur (tests compare against the reference).
#[allow(clippy::too_many_arguments)]
pub(crate) fn drop_shadow_with(
    blur: BlurFn,
    target: &mut sk::Pixmap,
    clip: Option<&sk::Mask>,
    bbox: BBox,
    scale: f32,
    color: &d::Color,
    offset: d::Vec2,
    radius: f32,
    spread: f32,
    show_behind: bool,
    alpha: f32,
    sil: Sil,
) {
    let sigma = radius.max(0.0).min(d::MAX_BLUR) * scale / 2.0;
    let (ox, oy) = (offset.x * scale, offset.y * scale);
    let margin = 3.0 * sigma + ox.abs() + oy.abs() + (spread * scale).max(0.0) + 2.0;
    let Some((rx, ry, rw, rh)) = region(bbox, margin, target.width(), target.height()) else { return };
    let Some(mut pm) = sk::Pixmap::new(rw, rh) else { return };
    sil(&mut pm, -(rx as f32) + ox, -(ry as f32) + oy, spread, false);
    blur(&mut pm, sigma, grid_pos(rx, ry));
    colorize(&mut pm, sk_color(color, alpha));
    if !show_behind {
        if let Some(mut knock) = sk::Pixmap::new(rw, rh) {
            sil(&mut knock, -(rx as f32), -(ry as f32), 0.0, true);
            composite(&mut pm, 0, 0, &knock, sk::BlendMode::DestinationOut, None);
        }
    }
    composite(target, rx, ry, &pm, sk::BlendMode::SourceOver, clip);
}

/// From this blur on (standard deviation in pixels) a shadow is worked out with fewer pixels.
const WIDE: f32 = 64.0;

/// Whether [`wide_shadow`] draws a shadow with this blur.
pub fn is_wide(radius: f32, scale: f32) -> bool {
    radius.min(d::MAX_BLUR) * scale / 2.0 >= WIDE && !crate::blur::reference_mode()
}

/// What a [`wide_shadow`] does with the layer itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Drop { show_behind: bool },
    Inner,
}

/// Draws the node through a further transform of the target: `(pixmap, transform, grow, opaque)`.
pub type SilAt<'a> = &'a dyn Fn(&mut sk::Pixmap, sk::Transform, f32, bool);

/// A shadow with a large blur. Its outline is drawn and blurred on a coarse grid that is fixed to
/// absolute pixels, so the time does not grow with the blur and tiles fit each other.
#[allow(clippy::too_many_arguments)]
pub fn wide_shadow(
    target: &mut sk::Pixmap,
    clip: Option<&sk::Mask>,
    bbox: BBox,
    scale: f32,
    color: &d::Color,
    offset: d::Vec2,
    radius: f32,
    spread: f32,
    kind: Kind,
    alpha: f32,
    sil: SilAt,
) {
    let sigma = radius.clamp(0.0, d::MAX_BLUR) * scale / 2.0;
    let k = (sigma / 32.0).log2().ceil().max(0.0).exp2();
    let small = sigma / k;
    let (ox, oy) = (offset.x * scale, offset.y * scale);
    let grow = if kind == Kind::Inner { -spread } else { spread };
    let reach = 3.0 * sigma + (spread * scale).abs() + 2.0 * k;
    let (tw, th) = (target.width() as f32, target.height() as f32);
    // The part of the target the shadow can touch.
    let touched = match kind {
        Kind::Drop { .. } => (bbox.0 + ox - reach, bbox.1 + oy - reach, bbox.2 + ox + reach, bbox.3 + oy + reach),
        Kind::Inner => bbox,
    };
    let (x0, y0) = (touched.0.floor().max(0.0), touched.1.floor().max(0.0));
    let (x1, y1) = (touched.2.ceil().min(tw), touched.3.ceil().min(th));
    if x1 <= x0 || y1 <= y0 || !(small.is_finite() && ox.is_finite() && oy.is_finite() && reach.is_finite()) {
        return;
    }
    let (gx, gy) = grid_pos(0, 0);
    let (gx, gy) = (gx as f32, gy as f32);
    // What is drawn there comes from no further away than this.
    let room = 4.0 * small + 8.0;
    let (cx, cy) = (((x0 + gx) / k - room).floor(), ((y0 + gy) / k - room).floor());
    let (cw, ch) = ((((x1 + gx) / k + room).ceil() - cx) as u32, (((y1 + gy) / k + room).ceil() - cy) as u32);
    let Some(mut pm) = sk::Pixmap::new(cw, ch) else { return };
    let coarse = sk::Transform::from_row(1.0 / k, 0.0, 0.0, 1.0 / k, (ox + gx) / k - cx, (oy + gy) / k - cy);
    if kind == Kind::Inner {
        pm.fill(sk::Color::BLACK);
        let Some(mut hole) = sk::Pixmap::new(cw, ch) else { return };
        sil(&mut hole, coarse, grow, false);
        composite(&mut pm, 0, 0, &hole, sk::BlendMode::DestinationOut, None);
    } else {
        sil(&mut pm, coarse, grow, false);
    }
    gaussian_blur_at(&mut pm, small, (cx as i32, cy as i32), Edges::Margined);
    colorize(&mut pm, sk_color(color, alpha));
    let Some(mut full) = sk::Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else { return };
    let up = sk::Transform::from_row(k, 0.0, 0.0, k, cx * k - gx - x0, cy * k - gy - y0);
    let smooth = sk::PixmapPaint { quality: sk::FilterQuality::Bilinear, ..Default::default() };
    full.draw_pixmap(0, 0, pm.as_ref(), &smooth, up, None);
    let cut = match kind {
        Kind::Drop { show_behind: true } => None,
        Kind::Drop { .. } => Some((true, sk::BlendMode::DestinationOut)),
        Kind::Inner => Some((false, sk::BlendMode::DestinationIn)),
    };
    if let Some((opaque, blend)) = cut {
        let Some(mut shape) = sk::Pixmap::new(full.width(), full.height()) else { return };
        sil(&mut shape, sk::Transform::from_translate(-x0, -y0), 0.0, opaque);
        composite(&mut full, 0, 0, &shape, blend, None);
    }
    composite(target, x0 as i32, y0 as i32, &full, sk::BlendMode::SourceOver, clip);
}

#[allow(clippy::too_many_arguments)]
pub fn inner_shadow(
    target: &mut sk::Pixmap,
    clip: Option<&sk::Mask>,
    bbox: BBox,
    scale: f32,
    color: &d::Color,
    offset: d::Vec2,
    radius: f32,
    spread: f32,
    alpha: f32,
    sil: Sil,
) {
    let sigma = radius.max(0.0).min(d::MAX_BLUR) * scale / 2.0;
    let (ox, oy) = (offset.x * scale, offset.y * scale);
    let margin = 3.0 * sigma + ox.abs() + oy.abs() + (spread * scale).abs() + 2.0;
    // only the node itself matters: don't extend the region past the target
    let Some((rx, ry, rw, rh)) = region(bbox, margin, target.width(), target.height()) else { return };
    let Some(mut pm) = sk::Pixmap::new(rw, rh) else { return };
    pm.fill(sk::Color::BLACK);
    if let Some(mut hole) = sk::Pixmap::new(rw, rh) {
        sil(&mut hole, -(rx as f32) + ox, -(ry as f32) + oy, -spread, false);
        composite(&mut pm, 0, 0, &hole, sk::BlendMode::DestinationOut, None);
    }
    gaussian_blur_at(&mut pm, sigma, grid_pos(rx, ry), Edges::Margined);
    colorize(&mut pm, sk_color(color, alpha));
    if let Some(mut shape) = sk::Pixmap::new(rw, rh) {
        sil(&mut shape, -(rx as f32), -(ry as f32), 0.0, false);
        composite(&mut pm, 0, 0, &shape, sk::BlendMode::DestinationIn, None);
    }
    composite(target, rx, ry, &pm, sk::BlendMode::SourceOver, clip);
}
