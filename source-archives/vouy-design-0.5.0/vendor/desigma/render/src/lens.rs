//! The Glass effect: what lies behind a layer, seen through a thick lens with its shape.
//!
//! The bevel comes from a signed distance field of the shape. The field belongs to the layer
//! and not to the pixels being drawn (it is measured in layer space, on a grid that only
//! depends on the shape and the scale), so tiles and full renders bend the backdrop alike.

use crate::blur::{gaussian_blur_at, Edges};
use crate::effects::{composite, grid_pos, BBox};
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia as sk;
use vds_doc as d;
use vouy_design_kernel::{draw_lens, Field, Lens, Picture, LUT_STEPS};

// ---------------------------------------------------------------- reach

/// Most device pixels a layer may read around itself in the picture it is drawn into. Tiles are
/// padded by up to this much. What lies further away comes from a [`Far`] picture.
pub(crate) const NEAR: f32 = 256.0;

/// Device pixels around a pixel that a blur of `radius` (device px) reads.
pub(crate) fn blur_reach(radius: f32) -> f32 {
    if radius < 0.6 {
        2.0
    } else {
        radius * 1.6 + 10.0
    }
}

/// What a layer reads of its backdrop, in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Reach {
    pub blur: f32,
    pub shift: f32,
}

impl Reach {
    pub fn of_blur(radius: f32, scale: f32) -> Self {
        Self { blur: blur_reach(radius * scale), shift: 0.0 }
    }

    /// `side` is the smaller side of the layer: no bevel is deeper than half of it.
    pub fn of_glass(g: &d::GlassEffect, side: f32, scale: f32) -> Self {
        let g = g.clamped();
        let depth = bevel(&g, side) * scale;
        let most = lut(&g)[0].iter().fold(0.0f32, |a, b| a.max(*b));
        Self { blur: blur_reach(g.frost * scale), shift: depth * most }
    }

    /// Whether the blurred backdrop around the layer fits into the padding of a tile.
    fn is_near(&self) -> bool {
        self.blur <= NEAR
    }

    /// Longest shift that is read from the picture being drawn.
    fn near_limit(&self) -> f32 {
        if self.is_near() {
            NEAR - self.blur + 1.0
        } else {
            0.0
        }
    }

    /// Padding a tile needs for the layer.
    pub fn near(&self) -> f32 {
        if self.is_near() {
            (self.blur + self.shift).min(NEAR)
        } else {
            0.0
        }
    }

    pub fn needs_far(&self) -> bool {
        !self.is_near() || self.shift > self.near_limit() * 0.6
    }

    /// Device pixels per pixel of the far picture.
    pub fn far_step(&self) -> i32 {
        let mut k = 2;
        while (self.blur + self.shift) / k as f32 > NEAR / 2.0 && k < 1 << 12 {
            k *= 2;
        }
        k
    }

    pub fn total(&self) -> f32 {
        self.blur + self.shift
    }
}

/// Depth of the bevel: at most half the layer, and never nothing, so that there is a rim to light.
fn bevel(g: &d::GlassEffect, side: f32) -> f32 {
    g.depth.max(0.5).min(side.max(0.0) / 2.0)
}

/// The backdrop drawn small, to read far away from the pixel being drawn. Pixel (0, 0) covers
/// the target pixels from `origin`, `step` of them each way.
pub(crate) struct Far {
    pub pixels: sk::Pixmap,
    pub origin: (f32, f32),
    pub step: f32,
    /// Absolute position of pixel (0, 0), see [`grid_pos`].
    pub grid: (i32, i32),
}

/// Draws the backdrop of a layer for the target rectangle `(x0, y0, x1, y1)`.
pub(crate) type FarFn<'a> = &'a dyn Fn((i32, i32, i32, i32), Reach) -> Option<Far>;

// ---------------------------------------------------------------- optics

/// Refractive index of the glass.
const INDEX: f32 = 1.5;
/// Glass below the bevel, as a share of its depth: rays keep moving sideways in it.
const BODY: f32 = 1.45;
/// Exponent of the squircle the bevel is cut to.
const SQUIRCLE: f32 = 4.0;

/// How much further out one end of the spectrum lands at the outline and full dispersion.
const FRINGE: f32 = 0.07;

/// Sideways shift of a ray falling straight down, by the square root of its place on the bevel
/// (0 = outline, 1 = flat middle), as a share of the depth. One entry for red, green and blue.
fn lut(g: &d::GlassEffect) -> [[f32; 4]; LUT_STEPS + 1] {
    let mut out = [[0.0; 4]; LUT_STEPS + 1];
    for (i, o) in out.iter_mut().enumerate() {
        let u = i as f32 / LUT_STEPS as f32;
        let rest = 1.0 - u * u;
        let height = (1.0 - rest.powf(SQUIRCLE)).powf(1.0 / SQUIRCLE);
        let slope = if i == 0 { f32::INFINITY } else { rest.powf(SQUIRCLE - 1.0) / height.powf(SQUIRCLE - 1.0) };
        let tilt = if slope.is_finite() { slope.atan() } else { FRAC_PI_2 };
        let bent = (tilt.sin() / INDEX).asin();
        o[..3].fill((height + BODY) * (tilt - bent).tan() * g.refraction);
    }
    // A real bevel folds the picture over itself at the outline. This one never does.
    Lens::unfold(&mut out);
    // Colours part only in a thin rim, too little to fold again.
    for (i, o) in out.iter_mut().enumerate() {
        let u = i as f32 / LUT_STEPS as f32;
        let part = FRINGE * g.dispersion * (1.0 - u * u).powi(4);
        o[0] *= 1.0 - part;
        o[2] *= 1.0 + part;
    }
    out
}

// ---------------------------------------------------------------- field

/// Outline of the glass.
pub(crate) enum Outline<'a> {
    Paths(&'a [(sk::Path, sk::FillRule)]),
    /// Draws the silhouette with the given transform from layer space, inside the given box.
    Drawn(&'a dyn Fn(&mut sk::Pixmap, sk::Transform), BBox),
}

impl Outline<'_> {
    fn bounds(&self) -> Option<BBox> {
        let b = match self {
            Outline::Paths(paths) => paths.iter().map(|(p, _)| p.bounds()).fold(None, |a: Option<BBox>, b| {
                let b = (b.left(), b.top(), b.right(), b.bottom());
                Some(a.map_or(b, |a| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))))
            })?,
            Outline::Drawn(_, b) => *b,
        };
        ([b.0, b.1, b.2, b.3].iter().all(|v| v.abs() < 1e7) && b.2 > b.0 && b.3 > b.1).then_some(b)
    }

    fn mask(&self, w: u32, h: u32, ts: sk::Transform) -> Option<sk::Mask> {
        match self {
            Outline::Paths(paths) => crate::shape_mask(w, h, paths, ts),
            Outline::Drawn(draw, _) => {
                let mut pm = sk::Pixmap::new(w, h)?;
                draw(&mut pm, ts);
                Some(sk::Mask::from_pixmap(pm.as_ref(), sk::MaskType::Alpha))
            }
        }
    }
}

struct Shaped {
    field: Field,
    /// Cells per unit of the layer.
    density: f32,
    /// Layer position of the corner of the field.
    origin: (f32, f32),
}

/// Cells a field may have. More than this and the field is coarser than the pixels.
const MAX_CELLS: f32 = 500_000.0;
/// Width of the smoothing of ridges, as a share of the bevel.
const SMOOTH: f32 = 0.2;
const CACHE_BYTES: usize = 96 << 20;

#[derive(Default)]
struct Cache {
    fields: HashMap<u64, (u64, Slot)>,
    clock: u64,
}

type Slot = Arc<OnceLock<Option<Shaped>>>;

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Empties the cache. Fields that are being drawn with stay until that is done.
pub fn clear_cache() {
    cache().lock().unwrap_or_else(|e| e.into_inner()).fields = HashMap::new();
}

/// The slot for `key`. Threads that want the same field wait for the first one to fill it.
fn slot(key: u64) -> Slot {
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    c.clock += 1;
    let now = c.clock;
    if let Some((used, slot)) = c.fields.get_mut(&key) {
        *used = now;
        return slot.clone();
    }
    let size = |s: &Slot| s.get().and_then(|f| f.as_ref()).map_or(0, |f| f.field.cells.len() * 16);
    let mut bytes: usize = c.fields.values().map(|(_, s)| size(s)).sum();
    while bytes > CACHE_BYTES || c.fields.len() > 256 {
        let Some(old) = c.fields.iter().min_by_key(|(_, (used, _))| *used).map(|(k, _)| *k) else { break };
        bytes -= c.fields.remove(&old).map_or(0, |(_, s)| size(&s));
    }
    let slot = Slot::default();
    c.fields.insert(key, (now, slot.clone()));
    slot
}

struct Hash(u64);

impl Hash {
    fn add(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn number(&mut self, v: f32) {
        self.add(v.to_bits() as u64);
    }
}

fn shaped(outline: &Outline, scale: f32, depth: f32) -> Option<Slot> {
    let b = outline.bounds()?;
    let (w, h) = (b.2 - b.0, b.3 - b.1);
    // Steps of the square root of two let neighbouring zooms share a field.
    let steps = |v: f32| ((v.log2() * 2.0).round() / 2.0).exp2();
    let depth = depth.min(w.min(h) / 2.0);
    let fine = scale.max(4.0 / depth.max(1.0)).max(24.0 / w.min(h));
    let most = (MAX_CELLS / (w * h)).sqrt().min(8192.0 / w.max(h));
    let density = steps(fine).min(most);
    // On a giant layer the bevel can be thinner than a cell.
    let limit = (depth * density).max(0.75);
    if !(density.is_finite() && density > 0.0 && depth > 0.0 && limit.is_finite()) {
        return None;
    }
    let border = (limit * SMOOTH * 3.0).ceil().min(512.0) + 3.0;
    let size = |v: f32| (v * density).ceil() + 2.0 * border;
    let (fw, fh) = (size(w), size(h));
    if fw * fh > 1.6e7 {
        return None;
    }
    // Centred, so that a symmetric shape gets a symmetric field.
    let origin = ((b.0 + b.2 - fw / density) / 2.0, (b.1 + b.3 - fh / density) / 2.0);
    let ts = sk::Transform::from_row(density, 0.0, 0.0, density, -origin.0 * density, -origin.1 * density);

    let mut key = Hash(limit.to_bits() as u64);
    let mut drawn = None;
    match outline {
        Outline::Paths(paths) => {
            for (p, rule) in paths.iter() {
                key.add(*rule as u64);
                p.points().iter().for_each(|p| {
                    key.number(p.x);
                    key.number(p.y);
                });
                p.verbs().iter().for_each(|v| key.add(*v as u64));
            }
        }
        Outline::Drawn(..) => {
            let mask = outline.mask(fw as u32, fh as u32, ts)?;
            mask.data().chunks(8).for_each(|c| key.add(c.iter().fold(0, |a, b| a << 8 | *b as u64)));
            drawn = Some(mask);
        }
    }
    [density, fw, fh].iter().for_each(|v| key.number(*v));
    let slot = slot(key.0);
    slot.get_or_init(|| {
        let mask = drawn.or_else(|| outline.mask(fw as u32, fh as u32, ts))?;
        let field = Field::build(mask.data(), fw as usize, fh as usize, limit, SMOOTH)?;
        Some(Shaped { field, density, origin })
    });
    Some(slot)
}

/// Number of cached distance fields (tests).
#[doc(hidden)]
pub fn cached_fields() -> usize {
    cache().lock().map(|c| c.fields.len()).unwrap_or(0)
}

// ---------------------------------------------------------------- drawing

/// Copies the rectangle `x0..x1`, `y0..y1` of `pm`. Pixels outside repeat the nearest one, so a
/// blur does not fade out where the picture ends.
fn copy_extended(pm: &sk::Pixmap, x0: i32, y0: i32, x1: i32, y1: i32) -> Option<sk::Pixmap> {
    let mut out = sk::Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32)?;
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let (cx0, cx1) = (x0.clamp(0, w - 1), x1.clamp(1, w));
    if cx1 <= cx0 {
        return None;
    }
    let row = (x1 - x0) as usize * 4;
    let src = pm.data();
    for (y, dst) in (y0..y1).zip(out.data_mut().chunks_exact_mut(row)) {
        let line = &src[(y.clamp(0, h - 1) * w) as usize * 4..][..w as usize * 4];
        let (a, b) = ((cx0 - x0) as usize * 4, (cx1 - x0) as usize * 4);
        dst[a..b].copy_from_slice(&line[cx0 as usize * 4..cx1 as usize * 4]);
        let (first, last) = (cx0 as usize * 4, (cx1 - 1) as usize * 4);
        for px in dst[..a].chunks_exact_mut(4) {
            px.copy_from_slice(&line[first..first + 4]);
        }
        for px in dst[b..].chunks_exact_mut(4) {
            px.copy_from_slice(&line[last..last + 4]);
        }
    }
    Some(out)
}

/// What lies under the rectangle: the backdrop of an isolated layer and the layer itself.
pub(crate) fn beneath(target: &sk::Pixmap, backdrop: Option<&sk::Pixmap>, x0: i32, y0: i32, x1: i32, y1: i32) -> Option<sk::Pixmap> {
    let own = copy_extended(target, x0, y0, x1, y1)?;
    let Some(back) = backdrop else { return Some(own) };
    let mut sub = copy_extended(back, x0, y0, x1, y1)?;
    composite(&mut sub, 0, 0, &own, sk::BlendMode::SourceOver, None);
    Some(sub)
}

fn grown(b: BBox, by: f32) -> BBox {
    (b.0 - by, b.1 - by, b.2 + by, b.3 + by)
}

/// Which pixels of a glass or background blur are drawn.
#[derive(Clone, Copy, Default)]
pub(crate) struct Cut {
    /// The picture goes on for this many pixels past the shape.
    pub over: u32,
    /// The part of the target that is looked at, if not all of it.
    pub seen: Option<BBox>,
}

impl Cut {
    fn rect(&self, bbox: BBox, target: &sk::Pixmap) -> Option<(i32, i32, i32, i32)> {
        let b = grown(bbox, self.over as f32);
        let s = self.seen.unwrap_or(b);
        on_target((b.0.max(s.0), b.1.max(s.1), b.2.min(s.2), b.3.min(s.3)), target)
    }
}

/// The part `to` of a mask that covers `from`. Outlines are drawn for the whole target and cut
/// here, because the rasteriser gives curves slightly other edges in a smaller mask.
fn cut_mask(m: sk::Mask, from: (i32, i32, i32, i32), to: (i32, i32, i32, i32)) -> Option<sk::Mask> {
    if from == to {
        return Some(m);
    }
    let (w, h) = ((to.2 - to.0) as usize, (to.3 - to.1) as usize);
    let mut out = sk::Mask::new(w as u32, h as u32)?;
    for (y, row) in out.data_mut().chunks_exact_mut(w).enumerate() {
        let at = (y + (to.1 - from.1) as usize) * m.width() as usize + (to.0 - from.0) as usize;
        row.copy_from_slice(&m.data()[at..at + w]);
    }
    Some(out)
}

/// Pixel rectangle of `bbox` inside the target.
pub(crate) fn on_target(bbox: BBox, target: &sk::Pixmap) -> Option<(i32, i32, i32, i32)> {
    let x0 = (bbox.0.floor() as i32).max(0);
    let y0 = (bbox.1.floor() as i32).max(0);
    let x1 = (bbox.2.ceil() as i32).min(target.width() as i32);
    let y1 = (bbox.3.ceil() as i32).min(target.height() as i32);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

/// Makes every pixel within `by` of the shape a full part of it, so that a clip with the exact
/// outline can cut the picture.
fn bleed(cover: &mut sk::Mask, by: u32) {
    let (w, h) = (cover.width() as usize, cover.height() as usize);
    for _ in 0..by {
        let old = cover.data().to_vec();
        for (i, c) in cover.data_mut().iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let set = old[i] > 0 || (x > 0 && old[i - 1] > 0) || (x + 1 < w && old[i + 1] > 0) || (y > 0 && old[i - w] > 0) || (y + 1 < h && old[i + w] > 0);
            *c = if set { 255 } else { 0 };
        }
    }
}

/// Replaces what lies under the shape. `pixels` are already cut to `cover`.
pub(crate) fn put(target: &mut sk::Pixmap, x: i32, y: i32, pixels: &sk::Pixmap, cover: &[u8], clip: Option<&sk::Mask>) {
    let Some(mut hole) = sk::Pixmap::new(pixels.width(), pixels.height()) else { return };
    for (px, c) in hole.data_mut().chunks_exact_mut(4).zip(cover) {
        px[3] = *c;
    }
    composite(target, x, y, &hole, sk::BlendMode::DestinationOut, clip);
    // Both halves are weighted by the coverage, so they add up instead of covering each other.
    composite(target, x, y, pixels, sk::BlendMode::Plus, clip);
}

/// Draws the glass of a layer. `ts` maps the layer to `target`, `side` is the smaller side of the
/// layer, `backdrop` what lies under an isolated `target`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn glass(
    target: &mut sk::Pixmap,
    backdrop: Option<&sk::Pixmap>,
    clip: Option<&sk::Mask>,
    ts: sk::Transform,
    side: f32,
    e: &d::GlassEffect,
    outline: &Outline,
    cut: Cut,
    far: FarFn,
) {
    let e = e.clamped();
    let scale = crate::ts_scale(&ts);
    let Some(b) = outline.bounds() else { return };
    let bbox = crate::geom::transformed_bounds(&ts, b.0, b.1, b.2 - b.0, b.3 - b.1);
    let Some(rect) = cut.rect(bbox, target) else { return };
    let Some(whole) = (Cut { seen: None, ..cut }).rect(bbox, target) else { return };
    let (x0, y0, x1, y1) = rect;
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let Some(inverse) = ts.invert() else { return };
    let (ww, wh) = ((whole.2 - whole.0) as u32, (whole.3 - whole.1) as u32);
    let Some(cover) = outline.mask(ww, wh, ts.post_translate(-whole.0 as f32, -whole.1 as f32)) else { return };
    let Some(mut cover) = cut_mask(cover, whole, rect) else { return };
    bleed(&mut cover, cut.over);
    if cover.data().iter().all(|c| *c == 0) {
        return;
    }
    let depth = bevel(&e, side);
    let Some(slot) = shaped(outline, scale, depth) else { return };
    let Some(Some(shape)) = slot.get() else { return };
    let reach = Reach::of_glass(&e, side, scale);

    let pad = reach.near().ceil() as i32 + 2;
    let Some(mut near) = beneath(target, backdrop, x0 - pad, y0 - pad, x1 + pad, y1 + pad) else { return };
    let sigma = e.frost * scale / 2.0;
    if reach.is_near() {
        gaussian_blur_at(&mut near, sigma, grid_pos(x0 - pad, y0 - pad), Edges::Exact);
    }
    let mut distant = if reach.needs_far() { far(rect, reach) } else { None };
    if let Some(f) = &mut distant {
        gaussian_blur_at(&mut f.pixels, sigma / f.step, f.grid, Edges::Exact);
    }

    let k = shape.density;
    let i = inverse;
    // Target pixel to cell, from the corner of `rect`.
    let corner = |a: f32, b: f32, c: f32| a * x0 as f32 + b * y0 as f32 + c;
    let field = [i.sx * k, i.kx * k, (corner(i.sx, i.kx, i.tx) - shape.origin.0) * k, i.ky * k, i.sy * k, (corner(i.ky, i.sy, i.ty) - shape.origin.1) * k];
    let (sin, cos) = e.light_angle.to_radians().sin_cos();
    let lens = Lens {
        field,
        spread: [ts.sx / k, ts.kx / k, ts.ky / k, ts.sy / k],
        normal: [i.sx * scale, i.ky * scale, i.kx * scale, i.sy * scale],
        depth: shape.field.depth,
        rim: (0.75 + 0.035 * e.depth.min(40.0)) * k,
        pixel: k / scale,
        light: [cos, sin],
        intensity: e.light_intensity,
        splay: e.splay,
        near: [pad as f32, pad as f32],
        near_limit: reach.near_limit(),
        far: distant.as_ref().map_or([0.0; 2], |f| [(x0 as f32 - f.origin.0) / f.step, (y0 as f32 - f.origin.1) / f.step]),
        far_scale: distant.as_ref().map_or(1.0, |f| 1.0 / f.step),
        blur: sigma,
        split: (e.dispersion > 0.0 && e.refraction > 0.0) as u32,
        tint: [e.tint.r * 255.0, e.tint.g * 255.0, e.tint.b * 255.0, e.tint.a],
        adapt: if 0.2126 * e.tint.r + 0.7152 * e.tint.g + 0.0722 * e.tint.b >= 0.5 { e.adapt } else { -e.adapt },
    };
    let Some(mut out) = sk::Pixmap::new(w, h) else { return };
    fn picture(pm: &sk::Pixmap) -> Picture<'_> {
        Picture { data: pm.data(), width: pm.width() as usize, height: pm.height() as usize }
    }
    let distant = distant.as_ref().map(|f| picture(&f.pixels));
    if draw_lens(&lens, &lut(&e), cover.data(), w as usize, &shape.field, picture(&near), distant, out.data_mut()) {
        put(target, x0, y0, &out, cover.data(), clip);
    }
}

// ---------------------------------------------------------------- progressive blur

/// Where a progressive blur stands at a device pixel.
struct Ramp {
    /// `t = a x + b y + c`, before it is limited to 0..1.
    a: f32,
    b: f32,
    c: f32,
    from: f32,
    to: f32,
}

impl Ramp {
    fn new(p: &d::ProgressiveBlur, radius: f32, size: d::Vec2, ts: &sk::Transform) -> Self {
        let p = p.clamped();
        let scale = crate::ts_scale(ts) / 2.0;
        let (from, to) = (p.start_radius * scale, radius * scale);
        let (s, e) = ((p.start.x * size.x, p.start.y * size.y), (p.end.x * size.x, p.end.y * size.y));
        let (dx, dy) = (e.0 - s.0, e.1 - s.1);
        let len = dx * dx + dy * dy;
        let flat = Self { a: 0.0, b: 0.0, c: 1.0, from, to };
        let Some(i) = ts.invert().filter(|_| len > 1e-9 && len.is_finite()) else { return flat };
        let (dx, dy) = (dx / len, dy / len);
        let r = Self { a: dx * i.sx + dy * i.ky, b: dx * i.kx + dy * i.sy, c: dx * (i.tx - s.0) + dy * (i.ty - s.1), from, to };
        if [r.a, r.b, r.c].iter().all(|v| v.is_finite()) {
            r
        } else {
            flat
        }
    }

    fn sigma(&self, x: f32, y: f32) -> f32 {
        let t = (self.a * x + self.b * y + self.c).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * t
    }
}

/// Blurs `src` by an amount that changes over the picture. `(x0, y0)` is where its first pixel
/// lies on the target. Between two strengths the results are mixed by variance, and the
/// strengths are close enough that no double image shows.
fn ramp_blur(src: &sk::Pixmap, x0: i32, y0: i32, ramp: &Ramp) -> Option<sk::Pixmap> {
    let (w, h) = (src.width() as usize, src.height() as usize);
    let largest = ramp.from.max(ramp.to);
    let mut steps = vec![0.0f32];
    let mut s = 0.35f32;
    while s < largest {
        steps.push(s);
        s *= 1.45;
    }
    steps.push(largest);
    let sigma = |x: usize, y: usize| ramp.sigma((x as i32 + x0) as f32 + 0.5, (y as i32 + y0) as f32 + 0.5);
    let mut level = vec![0u8; w * h];
    let mut boxes = vec![(w, h, 0, 0); steps.len() - 1];
    for y in 0..h {
        for x in 0..w {
            let l = steps[1..steps.len() - 1].partition_point(|s| *s <= sigma(x, y));
            level[y * w + x] = l as u8;
            let b = &mut boxes[l];
            *b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
        }
    }
    let mut out = src.clone();
    for (l, (bx0, by0, bx1, by1)) in boxes.into_iter().enumerate().filter(|(_, b)| b.2 > b.0) {
        let (lo, hi) = (steps[l], steps[l + 1]);
        let pad = blur_reach(hi * 2.0).ceil() as usize;
        let (px0, py0) = (bx0.saturating_sub(pad), by0.saturating_sub(pad));
        let (px1, py1) = ((bx1 + pad).min(w), (by1 + pad).min(h));
        let part = |s: f32| -> Option<sk::Pixmap> {
            let mut pm = src.clone_rect(sk::IntRect::from_xywh(px0 as i32, py0 as i32, (px1 - px0) as u32, (py1 - py0) as u32)?)?;
            gaussian_blur_at(&mut pm, s, grid_pos(x0 + px0 as i32, y0 + py0 as i32), Edges::Exact);
            Some(pm)
        };
        let (a, b) = (part(lo)?, part(hi)?);
        let span = (hi * hi - lo * lo).max(1e-9);
        for y in by0..by1 {
            for x in bx0..bx1 {
                if level[y * w + x] as usize != l {
                    continue;
                }
                let v = sigma(x, y);
                let t = ((v * v - lo * lo) / span).clamp(0.0, 1.0);
                let at = ((y - py0) * (px1 - px0) + x - px0) * 4;
                let to = (y * w + x) * 4;
                for c in 0..4 {
                    let (p, q) = (a.data()[at + c] as f32, b.data()[at + c] as f32);
                    out.data_mut()[to + c] = (p + (q - p) * t + 0.5) as u8;
                }
            }
        }
    }
    Some(out)
}

/// Strength of a blur effect: its radius, and where it changes.
#[derive(Clone, Copy)]
pub(crate) struct Strength {
    pub radius: f32,
    pub progressive: Option<d::ProgressiveBlur>,
}

impl Strength {
    /// The strength of a visible layer blur or background blur that does something.
    pub fn of(e: &d::Effect) -> Option<Self> {
        let (d::Effect::LayerBlur { radius, progressive, .. } | d::Effect::BackgroundBlur { radius, progressive, .. }) = e else { return None };
        let radius = if radius.is_nan() { 0.0 } else { radius.clamp(0.0, d::MAX_BLUR) };
        (e.blur_radius() > 0.0).then_some(Self { radius, progressive: *progressive })
    }

    pub fn largest(&self) -> f32 {
        self.radius.max(self.progressive.map_or(0.0, |p| p.clamped().start_radius))
    }

    /// Blurs `pm`, whose first pixel lies at `(x0, y0)` of the target that `ts` draws the layer into.
    pub fn blur(&self, pm: &mut sk::Pixmap, x0: i32, y0: i32, size: d::Vec2, ts: &sk::Transform) {
        match &self.progressive {
            Some(p) => {
                if let Some(out) = ramp_blur(pm, x0, y0, &Ramp::new(p, self.radius, size, ts)) {
                    *pm = out;
                }
            }
            None => gaussian_blur_at(pm, self.radius * crate::ts_scale(ts) / 2.0, grid_pos(x0, y0), Edges::Exact),
        }
    }
}

/// Replaces the backdrop inside the shape of a layer with a blurred copy of it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn background_blur(
    target: &mut sk::Pixmap,
    backdrop: Option<&sk::Pixmap>,
    clip: Option<&sk::Mask>,
    bbox: BBox,
    ts: sk::Transform,
    size: d::Vec2,
    strength: Strength,
    sil: crate::effects::Sil,
    cut: Cut,
    far: FarFn,
) {
    let Some(rect) = cut.rect(bbox, target) else { return };
    let Some(whole) = (Cut { seen: None, ..cut }).rect(bbox, target) else { return };
    let (x0, y0, x1, y1) = rect;
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let Some(mut mask) = sk::Pixmap::new((whole.2 - whole.0) as u32, (whole.3 - whole.1) as u32) else { return };
    sil(&mut mask, -(whole.0 as f32), -(whole.1 as f32), 0.0, true);
    if whole != rect {
        let Some(part) = sk::IntRect::from_xywh(x0 - whole.0, y0 - whole.1, w, h).and_then(|r| mask.clone_rect(r)) else { return };
        mask = part;
    }
    let mut cover = sk::Mask::from_pixmap(mask.as_ref(), sk::MaskType::Alpha);
    if cut.over > 0 {
        bleed(&mut cover, cut.over);
        mask.data_mut().chunks_exact_mut(4).zip(cover.data()).for_each(|(p, c)| p[3] = *c);
    }
    let reach = Reach::of_blur(strength.largest(), crate::ts_scale(&ts));
    let mut blurred = None;
    if reach.needs_far() {
        if let Some(mut f) = far(rect, reach) {
            let small = ts.post_translate(-f.origin.0, -f.origin.1).post_scale(1.0 / f.step, 1.0 / f.step);
            crate::effects::with_grid(f.grid, || strength.blur(&mut f.pixels, 0, 0, size, &small));
            blurred = sk::Pixmap::new(w, h).map(|mut out| {
                let to = sk::Transform::from_scale(f.step, f.step).post_translate(f.origin.0 - x0 as f32, f.origin.1 - y0 as f32);
                let paint = sk::PixmapPaint { quality: sk::FilterQuality::Bilinear, ..Default::default() };
                out.draw_pixmap(0, 0, f.pixels.as_ref(), &paint, to, None);
                out
            });
        }
    }
    let mut blurred = match blurred {
        Some(b) => b,
        None => {
            let pad = reach.near().max(blur_reach(0.0)).ceil() as i32;
            let Some(mut sub) = beneath(target, backdrop, x0 - pad, y0 - pad, x1 + pad, y1 + pad) else { return };
            strength.blur(&mut sub, x0 - pad, y0 - pad, size, &ts);
            let Some(cut) = sk::IntRect::from_xywh(pad, pad, w, h).and_then(|r| sub.clone_rect(r)) else { return };
            cut
        }
    };
    composite(&mut blurred, 0, 0, &mask, sk::BlendMode::DestinationIn, None);
    put(target, x0, y0, &blurred, cover.data(), clip);
}

/// Blurs a layer in place. `bbox` holds everything the layer drew.
pub(crate) fn layer_blur(layer: &mut sk::Pixmap, bbox: BBox, ts: sk::Transform, size: d::Vec2, strength: Strength) {
    let pad = blur_reach(strength.largest() * crate::ts_scale(&ts));
    let Some((x0, y0, x1, y1)) = on_target(grown(bbox, pad), layer) else { return };
    let Some(mut sub) = sk::IntRect::from_xywh(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32).and_then(|r| layer.clone_rect(r)) else { return };
    strength.blur(&mut sub, x0, y0, size, &ts);
    composite(layer, x0, y0, &sub, sk::BlendMode::Source, None);
}
