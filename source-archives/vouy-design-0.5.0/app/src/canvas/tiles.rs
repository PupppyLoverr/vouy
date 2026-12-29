//! Carries the tiles of the shared renderer to the GPU. Export uses the same renderer, so both show the same picture.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Bounds, Corners, Pixels, Point, RenderImage, Window, point, px, size};
use vouy_design_core::Editor;
use vouy_design_core::canvas::view::View;
use vouy_design_core::doc::{Color, Document, NodeId, Vec2};
use vouy_design_core::kernel;
use vouy_design_core::render::{TILE_SIZE, Tile, TileBudget, TileCache, TileKey, Viewport};

/// The only copy of a tile in memory. The cache of the renderer knows that it exists.
struct Uploaded {
    version: u64,
    image: Arc<RenderImage>,
}

pub struct Tiles {
    pub vision: crate::extra::vision::Vision,
    /// The corners of the window, which the tiles in them follow.
    pub round: Pixels,
    cache: TileCache,
    images: HashMap<TileKey, Uploaded>,
    stale: Vec<Arc<RenderImage>>,
    /// Draws every tile at once, for pictures that must not come in parts.
    whole: bool,
    last: Option<Last>,
}

/// Where the last picture was drawn, in pixels of the screen.
struct Last {
    dpr: f32,
    scale: f32,
    origin: (f32, f32),
    shift: (f32, f32),
}

const FRAME_BUDGET: Duration = Duration::from_millis(9);

fn cache() -> TileCache {
    let mut cache = TileCache::new();
    cache.drafts = true;
    cache.hand_over = true;
    cache.follow_view = true;
    cache
}

impl Tiles {
    pub fn new() -> Self {
        Self { vision: Default::default(), round: px(0.), cache: cache(), images: HashMap::new(), stale: Vec::new(), whole: false, last: None }
    }

    pub fn whole() -> Self {
        Self { whole: true, ..Self::new() }
    }

    /// Takes the pictures of tiles that are no longer drawn, to free them with the next frame.
    pub fn discard(&mut self, old: Self) {
        self.stale.extend(old.images.into_values().map(|up| up.image).chain(old.stale));
    }

    /// Forgets every tile. Another document may use the same ids and revisions.
    pub fn reset(&mut self) {
        self.cache = cache();
        self.stale.extend(self.images.drain().map(|(_, up)| up.image));
    }

    /// Asks the editor which layers changed since the last picture, so that not all are compared.
    pub fn follow_edits(&mut self, ed: &Editor) {
        if let Some(from) = self.cache.rev()
            && let Some(ids) = ed.touched_since(from)
        {
            self.cache.hint(from, ids.clone());
        }
    }

    /// Paints the page into `area`, and returns whether some tiles are still to come.
    pub fn paint(&mut self, doc: &Document, page: NodeId, view: &View, rev: u64, area: Bounds<Pixels>, window: &mut Window) -> bool {
        for image in self.stale.drain(..) {
            let _ = window.drop_image(image);
        }
        let dpr = window.scale_factor();
        let scale = view.zoom * dpr;
        let snap = |v: Pixels| (f32::from(v) * dpr).round();
        let origin = (snap(area.origin.x), snap(area.origin.y));
        let shift = ((view.offset.x * scale).round(), (view.offset.y * scale).round());
        let viewport = Viewport { offset: Vec2::new(shift.0 / scale, shift.1 / scale), zoom: view.zoom, dpr };
        let pixels = ((f32::from(area.size.width) * dpr).ceil().max(1.) as u32, (f32::from(area.size.height) * dpr).ceil().max(1.) as u32);
        let shown =
            self.cache.render_tiles(doc, page, &viewport, pixels, rev, if self.whole { TileBudget::unlimited() } else { TileBudget::time(FRAME_BUDGET) });

        self.last = Some(Last { dpr, scale: shown.scale, origin, shift });
        let more = shown.pending() > 0;
        let mut lost = false;
        for (tile, under) in shown.fallback.into_iter().map(|t| (t, true)).chain(shown.tiles.into_iter().map(|t| (t, false))) {
            let ratio = if under { shown.scale / tile.key.scale() } else { 1. };
            let (x, y) = tile.key.device_origin();
            let at = point(px((origin.0 + x as f32 * ratio - shift.0) / dpr), px((origin.1 + y as f32 * ratio - shift.1) / dpr));
            let edge = px(TILE_SIZE as f32 * ratio / dpr);
            let bounds = Bounds::new(at, size(edge, edge));
            let key = tile.key;
            match self.upload(tile, window) {
                Some(image) => {
                    let (part, corners) = rounded(bounds, area, self.round);
                    let _ = window.paint_image(part, bounds, corners, image, 0, false);
                }
                None => {
                    self.cache.forget(&key);
                    lost = true;
                }
            }
        }
        self.follow();
        more || lost
    }

    /// Frees the pictures of tiles that the cache dropped, with the next frame. This one may show them.
    fn follow(&mut self) {
        let gone = self.images.extract_if(|key, _| !self.cache.contains(key));
        self.stale.extend(gone.map(|(_, up)| up.image));
    }

    /// The color that is on the screen `right` and `down` pixels from a point of the window.
    pub fn color_at(&self, at: Point<Pixels>, right: i32, down: i32) -> Option<Color> {
        let last = self.last.as_ref()?;
        let edge = TILE_SIZE as i32;
        let place =
            |v: Pixels, origin: f32, shift: f32, by: i32| ((f32::from(v) * last.dpr).floor() as i32).saturating_add(by).saturating_add((shift - origin) as i32);
        let (x, y) = (place(at.x, last.origin.0, last.shift.0, right), place(at.y, last.origin.1, last.shift.1, down));
        let key = TileKey { scale_bits: last.scale.to_bits(), x: x.div_euclid(edge), y: y.div_euclid(edge) };
        let image = &self.images.get(&key)?.image;
        // A draft has fewer pixels for the same area.
        let size = image.size(0);
        let pixel = |v: i32, count: i32| (v.rem_euclid(edge) * count / edge) as usize;
        let i = (pixel(y, size.height.0) * size.width.0 as usize + pixel(x, size.width.0)) * 4;
        let p = image.as_bytes(0)?.get(i..i + 4)?;
        let alpha = p[3] as f32;
        (alpha > 0.).then(|| Color { r: (p[2] as f32 / alpha).min(1.), g: (p[1] as f32 / alpha).min(1.), b: (p[0] as f32 / alpha).min(1.), a: 1. })
    }

    /// Keeps only what is on the screen now.
    pub fn trim(&mut self, window: &mut Window) {
        self.cache.trim();
        self.follow();
        for image in self.stale.drain(..) {
            let _ = window.drop_image(image);
        }
    }

    /// Bytes of all tiles in memory.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.images.values().filter_map(|up| up.image.as_bytes(0)).map(<[u8]>::len).sum()
    }

    /// The picture of a tile, made from its pixels when they are new.
    fn upload(&mut self, tile: Tile, window: &mut Window) -> Option<Arc<RenderImage>> {
        if let Some(up) = self.images.get(&tile.key).filter(|up| up.version == tile.version) {
            return Some(up.image.clone());
        }
        let (width, height) = (tile.pixmap.width(), tile.pixmap.height());
        if width == 1 {
            return None;
        }
        let mut pixels = Arc::try_unwrap(tile.pixmap).unwrap_or_else(|shared| (*shared).clone()).take();
        crate::extra::vision::see(&mut pixels, self.vision);
        kernel::swap_red_blue(&mut pixels);
        let image = Arc::new(RenderImage::new([image::Frame::new(image::RgbaImage::from_raw(width, height, pixels)?)]));
        if let Some(old) = self.images.insert(tile.key, Uploaded { version: tile.version, image: image.clone() }) {
            let _ = window.drop_image(old.image);
        }
        Some(image)
    }
}

/// The part of a tile inside `area`, with the corners of `area` that are in it.
fn rounded(tile: Bounds<Pixels>, area: Bounds<Pixels>, round: Pixels) -> (Bounds<Pixels>, Corners<Pixels>) {
    if round <= px(0.) {
        return (tile, Corners::default());
    }
    let part = tile.intersect(&area);
    let (left, right) = (part.left() == area.left(), part.right() == area.right());
    let (top, bottom) = (part.top() == area.top(), part.bottom() == area.bottom());
    let corner = |on: bool| if on { round } else { px(0.) };
    let corners =
        Corners { top_left: corner(top && left), top_right: corner(top && right), bottom_right: corner(bottom && right), bottom_left: corner(bottom && left) };
    (if corners == Corners::default() { tile } else { part }, corners)
}
