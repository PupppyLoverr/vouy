//! Tiled rendering: the page is painted as 256x256 device-pixel tiles keyed by
//! (scale, tile x, tile y), re-rendered in parallel only where the document
//! changed. A tile's pixels equal the same region of a full [`crate::render_page`].
//!
//! Tile space is "device pixels at a fixed scale": tile (i, j) at scale `s`
//! covers device pixels [i*256, (i+1)*256) x [j*256, (j+1)*256) of the image
//! `page * s`, independent of any viewport offset, so panning reuses tiles.
//! `s` is `zoom * dpr` of the viewport that requested them.

use crate::index::{self, Differ, B};
use crate::{render_with_transform, SceneIndex, Viewport};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia as sk;
use vds_doc::{Document, NodeId, Rect};

/// Edge length of a tile in device pixels.
pub const TILE_SIZE: u32 = 256;

/// Minimum padding (device px) rendered around every tile and then cropped.
const EDGE_PAD: i32 = 2;

/// Most padding a tile gets. Stacked glasses can need more than a single one.
const MAX_PAD: i32 = 2 * TILE_SIZE as i32;

/// Worker pool for tile rendering. One per core (2..=8): the window thread waits
/// while they draw. Override with `VDS_TILE_THREADS`. Workers are
/// long lived, so their thread-local font systems and text layout caches
/// persist across frames.
static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();

/// Runs `f` on each thread that draws tiles, if they were started.
pub(crate) fn on_every_thread(f: fn()) {
    if let Some(pool) = POOL.get() {
        pool.broadcast(|_| f());
    }
}

fn pool() -> &'static rayon::ThreadPool {
    POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let n = std::env::var("VDS_TILE_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(cores.clamp(2, 8));
        rayon::ThreadPoolBuilder::new().num_threads(n).thread_name(|i| format!("vds-tile-{i}")).build().expect("tile thread pool")
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileKey {
    /// `f32::to_bits` of `zoom * dpr`.
    pub scale_bits: u32,
    pub x: i32,
    pub y: i32,
}

impl TileKey {
    pub fn scale(&self) -> f32 {
        f32::from_bits(self.scale_bits)
    }
    /// Top-left of the tile in device pixels of the `page * scale` image.
    pub fn device_origin(&self) -> (i32, i32) {
        (self.x * TILE_SIZE as i32, self.y * TILE_SIZE as i32)
    }
}

/// One tile ready to be drawn.
#[derive(Clone)]
pub struct Tile {
    pub key: TileKey,
    /// 256x256 premultiplied RGBA. Smaller for a draft, which covers the same area.
    /// With [`TileCache::hand_over`] one empty pixel, once this `version` was given away.
    pub pixmap: Arc<sk::Pixmap>,
    /// Changes whenever `pixmap` does; upload to the GPU only when it differs.
    pub version: u64,
    /// The document changed under this tile and a fresh render is pending.
    pub stale: bool,
}

/// Visible tiles for one frame.
#[derive(Default)]
pub struct TileFrame {
    /// `zoom * dpr` the tiles were rendered at.
    pub scale: f32,
    /// Tiles intersecting the viewport (stale ones keep their previous image).
    pub tiles: Vec<Tile>,
    /// Tiles of another scale covering the viewport, to draw (scaled) beneath
    /// `tiles` while some of them are still missing.
    pub fallback: Vec<Tile>,
    /// Visible tiles still showing out-of-date pixels.
    pub stale: usize,
    /// Visible tiles with no pixels at all yet.
    pub missing: usize,
    /// Tiles rendered by this call.
    pub rendered: usize,
    /// Off-screen tiles around the viewport still waiting to be prefetched.
    pub prefetch_pending: usize,
}

impl TileFrame {
    /// Tiles that still need rendering; the caller should repaint soon if non-zero.
    pub fn pending(&self) -> usize {
        self.stale + self.missing
    }
}

/// Limits how much rendering one `render_tiles` call may do. Work proceeds in
/// parallel batches and stops after the first batch that exceeds the budget.
#[derive(Clone, Copy, Debug)]
pub struct TileBudget {
    pub max_time: Option<Duration>,
    pub max_tiles: usize,
}

impl TileBudget {
    pub fn time(d: Duration) -> Self {
        Self { max_time: Some(d), max_tiles: usize::MAX }
    }
    pub fn tiles(n: usize) -> Self {
        Self { max_time: None, max_tiles: n }
    }
    pub fn unlimited() -> Self {
        Self { max_time: None, max_tiles: usize::MAX }
    }
}

struct Slot {
    pixmap: Option<Arc<sk::Pixmap>>,
    /// The caller has the pixels, see [`TileCache::hand_over`].
    given: bool,
    version: u64,
    dirty: bool,
    last_used: u64,
    /// The last frame that showed it.
    shown: u64,
    /// 1 for a tile in full, more for a draft with that many pixels in one.
    step: u32,
    /// Milliseconds the tile takes in full.
    cost: f32,
}

impl Slot {
    fn is_drawn(&self) -> bool {
        self.given || self.pixmap.is_some()
    }

    /// The pixels, which are kept unless they are handed over.
    fn show(&mut self, hand_over: bool, none: &Arc<sk::Pixmap>) -> Arc<sk::Pixmap> {
        if hand_over && self.pixmap.is_some() {
            self.given = true;
            return self.pixmap.take().unwrap_or_else(|| none.clone());
        }
        self.pixmap.as_ref().unwrap_or(none).clone()
    }
}

/// How long drafts stay before they are redrawn in full, so that a slow drag does not flicker.
const SETTLE: Duration = Duration::from_millis(120);

pub struct TileCache {
    slots: HashMap<TileKey, Slot>,
    index: SceneIndex,
    differ: Differ,
    page: Option<NodeId>,
    rev: Option<u64>,
    fonts: usize,
    next_version: u64,
    frame: u64,
    cur_scale: Option<u32>,
    prev_scale: Option<u32>,
    /// Extra ring of tiles around the viewport rendered when time allows.
    pub prefetch_ring: i32,
    /// Soft cap on cached tiles (256 KiB each).
    pub max_tiles: usize,
    /// Keep at most what the view, the ring around it and one more view need, whatever `max_tiles` says.
    pub follow_view: bool,
    /// Give the pixels of each version of a tile out once, with the first frame that shows it, and
    /// keep no copy. The caller keeps them for as long as [`TileCache::contains`] the key.
    pub hand_over: bool,
    /// What a tile shows whose pixels were given away.
    none: Arc<sk::Pixmap>,
    /// While changes come faster than tiles can be drawn, draw all of them at once with fewer
    /// pixels, and in full when the changes stop. Only counts with a time budget.
    pub drafts: bool,
    drafted: Option<Instant>,
    /// See [`TileCache::hint`].
    hint: Option<(u64, BTreeSet<NodeId>)>,
}

impl Default for TileCache {
    fn default() -> Self {
        Self::new()
    }
}

impl TileCache {
    pub fn new() -> Self {
        Self {
            slots: HashMap::new(),
            index: SceneIndex::new(),
            differ: Differ::default(),
            page: None,
            rev: None,
            fonts: crate::font_generation(),
            next_version: 1,
            frame: 0,
            cur_scale: None,
            prev_scale: None,
            prefetch_ring: 1,
            max_tiles: 600,
            follow_view: false,
            hand_over: false,
            none: Arc::new(sk::Pixmap::new(1, 1).expect("one pixel")),
            drafts: false,
            drafted: None,
            hint: None,
        }
    }

    /// The document revision the tiles were last compared with.
    pub fn rev(&self) -> Option<u64> {
        self.rev
    }

    /// Promises that from revision `from` to the one of the next `render_tiles` nothing but
    /// properties of `touched` layers changed, and no variable or mode. Then only these are compared.
    pub fn hint(&mut self, from: u64, touched: BTreeSet<NodeId>) {
        self.hint = Some((from, touched));
    }

    /// Marks every cached tile stale (they keep their old pixels until redrawn).
    pub fn invalidate_all(&mut self) {
        for s in self.slots.values_mut() {
            s.dirty = true;
        }
    }

    /// Marks tiles overlapping `page_rect` (page space) stale. Pass the union
    /// of the old and new bounds of every changed node.
    pub fn invalidate_rect(&mut self, page_rect: Rect) {
        self.invalidate_b((page_rect.x, page_rect.y, page_rect.x + page_rect.w, page_rect.y + page_rect.h), 1.0);
    }

    /// `pad` device pixels around a tile count as part of it.
    fn invalidate_b(&mut self, b: B, pad: f32) {
        if index::is_empty(b) {
            return;
        }
        let t = TILE_SIZE as f32;
        for (k, s) in self.slots.iter_mut() {
            if s.dirty {
                continue;
            }
            let sc = k.scale();
            let (ox, oy) = k.device_origin();
            // at least one pixel, for antialiasing at tile borders
            let tb = ((ox as f32 - pad) / sc, (oy as f32 - pad) / sc, (ox as f32 + t + pad) / sc, (oy as f32 + t + pad) / sc);
            if index::overlaps(tb, b) {
                s.dirty = true;
            }
        }
    }

    /// Drops all tiles and cached analysis.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.index.clear();
        self.differ.reset();
        self.rev = None;
        self.cur_scale = None;
        self.prev_scale = None;
    }

    /// Whether a tile (rendered or pending) is still cached.
    pub fn contains(&self, key: &TileKey) -> bool {
        self.slots.contains_key(key)
    }

    /// Forgets one tile, so that it is drawn again.
    pub fn forget(&mut self, key: &TileKey) {
        self.slots.remove(key);
    }

    /// Drops every tile that the last frame did not show.
    pub fn trim(&mut self) {
        let frame = self.frame;
        self.slots.retain(|_, s| s.shown == frame);
    }

    /// Number of cached tiles (all scales).
    pub fn cached_tiles(&self) -> usize {
        self.slots.len()
    }

    /// The scene index used for tile culling (valid after `render_tiles`).
    pub fn index(&self) -> &SceneIndex {
        &self.index
    }

    fn sync(&mut self, doc: &Document, page: NodeId, rev: u64) {
        if self.page != Some(page) {
            self.page = Some(page);
            self.differ.reset();
            self.index.clear();
            self.rev = None;
            for s in self.slots.values_mut() {
                s.dirty = true;
            }
        }
        let fonts = crate::font_generation();
        if fonts != self.fonts {
            self.fonts = fonts;
            self.invalidate_all();
        }
        if self.rev == Some(rev) {
            return;
        }
        let hint = self.hint.take().filter(|(from, _)| self.rev == Some(*from));
        self.rev = Some(rev);
        let patched = hint.as_ref().and_then(|(from, touched)| self.index.patch(doc, page, *from, rev, touched));
        let ch = match (&patched, &hint) {
            (Some(old), Some((_, touched))) => {
                debug_assert_eq!(self.index.differs(doc, page, rev), None, "the patched index");
                let ch = self.differ.diff(doc, page, old, &self.index, Some(touched));
                debug_assert_eq!(self.differ.misses(doc, &self.index), None, "the layers named in a hint");
                ch
            }
            _ => {
                let Some(old) = self.index.ensure_prev(doc, page, rev) else { return };
                self.differ.diff(doc, page, &old, &self.index, None)
            }
        };
        if ch.all {
            self.invalidate_all();
        } else {
            for r in ch.rects {
                self.invalidate_b(r, 1.0);
            }
            for r in ch.seen {
                self.invalidate_b(r, 14.0);
            }
        }
    }

    /// Returns the tiles covering `vp` (a viewport `size` device pixels wide
    /// and high), rendering missing and stale ones in parallel within
    /// `budget`. `rev` is the document revision counter: bump it on every edit.
    /// Changed regions are detected by diffing the page against the previous
    /// revision, so no explicit invalidation is needed (`invalidate_rect` is
    /// available for changes the document does not show, e.g. image bytes).
    pub fn render_tiles(&mut self, doc: &Document, page: NodeId, vp: &Viewport, size: (u32, u32), rev: u64, budget: TileBudget) -> TileFrame {
        let started = Instant::now();
        self.sync(doc, page, rev);
        self.frame += 1;
        let scale = (vp.zoom * vp.dpr).max(1e-4);
        let skey = scale.to_bits();
        if self.cur_scale != Some(skey) {
            self.prev_scale = self.cur_scale;
            self.cur_scale = Some(skey);
        }
        let t = TILE_SIZE as f32;
        let (x0, y0) = (vp.offset.x * scale, vp.offset.y * scale);
        let (x1, y1) = (x0 + size.0 as f32, y0 + size.1 as f32);
        let (tx0, ty0) = ((x0 / t).floor() as i32, (y0 / t).floor() as i32);
        let (tx1, ty1) = (((x1 - 1.0).max(x0) / t).floor() as i32, ((y1 - 1.0).max(y0) / t).floor() as i32);
        let center = ((tx0 + tx1) as f32 / 2.0, (ty0 + ty1) as f32 / 2.0);
        let key = |x: i32, y: i32| TileKey { scale_bits: skey, x, y };

        let mut visible: Vec<TileKey> = Vec::new();
        for y in ty0..=ty1 {
            for x in tx0..=tx1 {
                visible.push(key(x, y));
            }
        }
        let dist = |k: &TileKey| (k.x as f32 - center.0).powi(2) + (k.y as f32 - center.1).powi(2);
        visible.sort_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap());
        let drafted = self.draft(doc, page, &visible, budget, started.elapsed());
        let mut todo: Vec<TileKey> = visible.iter().copied().filter(|k| self.needs_render(k)).collect();
        let n_visible_todo = todo.len();
        let ring = self.prefetch_ring;
        if ring > 0 && drafted == 0 {
            let mut extra = Vec::new();
            for y in (ty0 - ring)..=(ty1 + ring) {
                for x in (tx0 - ring)..=(tx1 + ring) {
                    if x < tx0 || x > tx1 || y < ty0 || y > ty1 {
                        let k = key(x, y);
                        if let Some(s) = self.slots.get_mut(&k) {
                            s.last_used = self.frame;
                        }
                        if self.needs_render(&k) {
                            extra.push(k);
                        }
                    }
                }
            }
            extra.sort_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap());
            todo.extend(extra);
        }

        // Render in parallel batches until the budget is spent. Visible tiles
        // come first; prefetch tiles run in one small batch per call, and only
        // when the visible ones are done and time remains, so they never
        // add a frame-sized spike.
        let chunk = pool().current_num_threads().max(1);
        let ring_chunk = (chunk / 4).max(1);
        let mut rendered = 0usize;
        while rendered < todo.len() {
            if rendered >= budget.max_tiles {
                break;
            }
            let in_ring = rendered >= n_visible_todo;
            if rendered > 0 {
                if let Some(limit) = budget.max_time {
                    if started.elapsed() >= limit {
                        break;
                    }
                    if in_ring && started.elapsed() * 2 >= limit {
                        break;
                    }
                }
                if in_ring && rendered > n_visible_todo {
                    break;
                }
            }
            let step = if in_ring { ring_chunk } else { chunk.min(n_visible_todo - rendered) };
            let end = (rendered + step).min(todo.len()).min(budget.max_tiles.max(rendered + 1));
            let batch = &todo[rendered..end];
            let index = &self.index;
            let done = render_batch(doc, page, index, batch, 1);
            self.keep(done, 1);
            rendered = end;
        }

        let mut frame =
            TileFrame { scale, rendered: rendered + drafted, prefetch_pending: todo.len().saturating_sub(rendered.max(n_visible_todo)), ..Default::default() };
        for k in &visible {
            match self.slots.get_mut(k) {
                Some(s) if s.is_drawn() => {
                    s.last_used = self.frame;
                    s.shown = self.frame;
                    let stale = s.dirty || s.step > 1;
                    if stale {
                        frame.stale += 1;
                    }
                    frame.tiles.push(Tile { key: *k, pixmap: s.show(self.hand_over, &self.none), version: s.version, stale });
                }
                _ => frame.missing += 1,
            }
        }
        if frame.pending() > 0 {
            if let Some(ps) = self.prev_scale.filter(|p| *p != skey) {
                let psc = f32::from_bits(ps);
                let r = psc / scale;
                let (px0, py0, px1, py1) = (x0 * r, y0 * r, x1 * r, y1 * r);
                let (a0, b0) = ((px0 / t).floor() as i32, (py0 / t).floor() as i32);
                let (a1, b1) = (((px1 - 1.0).max(px0) / t).floor() as i32, ((py1 - 1.0).max(py0) / t).floor() as i32);
                for y in b0..=b1 {
                    for x in a0..=a1 {
                        let k = TileKey { scale_bits: ps, x, y };
                        if let Some(s) = self.slots.get_mut(&k) {
                            if s.is_drawn() {
                                s.last_used = self.frame;
                                s.shown = self.frame;
                                frame.fallback.push(Tile { key: k, pixmap: s.show(self.hand_over, &self.none), version: s.version, stale: true });
                            }
                        }
                    }
                }
            }
        }
        let area = |r: i32| ((tx1 - tx0 + 1 + 2 * r) as usize) * ((ty1 - ty0 + 1 + 2 * r) as usize);
        let most = if self.follow_view { self.max_tiles.min(area(ring.max(0)) + area(0)) } else { self.max_tiles };
        self.evict(skey, most);
        frame
    }

    fn keep(&mut self, done: Vec<(TileKey, sk::Pixmap, f32)>, step: u32) {
        for (k, pm, ms) in done {
            let version = self.next_version;
            self.next_version += 1;
            let frame = self.frame;
            let slot =
                self.slots.entry(k).or_insert(Slot { pixmap: None, given: false, version: 0, dirty: false, last_used: frame, shown: 0, step: 1, cost: 0.0 });
            slot.pixmap = Some(Arc::new(pm));
            slot.given = false;
            slot.version = version;
            slot.dirty = false;
            slot.step = step;
            slot.cost = if step > 1 { (slot.cost + ms * (step * step) as f32) / 2.0 } else { ms };
        }
    }

    /// Redraws every changed tile in view with fewer pixels when all of them in full would take
    /// far more than the budget. Returns how many.
    fn draft(&mut self, doc: &Document, page: NodeId, visible: &[TileKey], budget: TileBudget, spent: Duration) -> usize {
        let Some(limit) = budget.max_time.filter(|_| self.drafts) else { return 0 };
        let limit = limit.as_secs_f32() * 1000.0;
        let changed: Vec<TileKey> = visible.iter().copied().filter(|k| self.slots.get(k).is_some_and(|s| s.dirty && s.is_drawn())).collect();
        let total: f32 = changed.iter().map(|k| self.slots[k].cost).sum::<f32>() / pool().current_num_threads().max(1) as f32;
        let total = total + spent.as_secs_f32() * 1000.0;
        if changed.is_empty() || total <= 2.0 * limit {
            return 0;
        }
        let step = if total <= 10.0 * limit { 2 } else { 4 };
        // The coarsest drafts are drawn in blocks. What a block takes says little about one of its
        // tiles, so the measured cost of the tiles stays.
        let done = if step == 4 {
            let mut done = render_blocks(doc, page, &self.index, &changed, step);
            for (k, _, ms) in &mut done {
                *ms = self.slots.get(k).map_or(0.0, |s| s.cost) / (step * step) as f32;
            }
            done
        } else {
            render_batch(doc, page, &self.index, &changed, step)
        };
        self.keep(done, step);
        self.drafted = Some(Instant::now());
        changed.len()
    }

    fn needs_render(&self, k: &TileKey) -> bool {
        match self.slots.get(k) {
            Some(s) if s.step > 1 && !s.dirty => !self.drafted.is_some_and(|at| at.elapsed() < SETTLE),
            Some(s) => s.dirty || !s.is_drawn(),
            None => true,
        }
    }

    fn evict(&mut self, keep_scale: u32, most: usize) {
        if self.slots.len() <= most {
            return;
        }
        let mut order: Vec<(u64, TileKey)> = self
            .slots
            .iter()
            .filter(|(k, s)| s.last_used + 2 < self.frame || (k.scale_bits != keep_scale && Some(k.scale_bits) != self.prev_scale))
            .map(|(k, s)| (s.last_used, *k))
            .collect();
        order.sort();
        let excess = self.slots.len() - most;
        for (_, k) in order.into_iter().take(excess) {
            self.slots.remove(&k);
        }
    }
}

/// Tiles in parallel, each with the milliseconds it took.
fn render_batch(doc: &Document, page: NodeId, idx: &SceneIndex, batch: &[TileKey], step: u32) -> Vec<(TileKey, sk::Pixmap, f32)> {
    let one = |k: &TileKey| {
        let from = Instant::now();
        // A layer the rasteriser cannot take leaves its tiles empty and the window open.
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render_tile(doc, page, idx, *k, step)));
        let pixmap = drawn.unwrap_or_else(|_| sk::Pixmap::new(TILE_SIZE / step, TILE_SIZE / step).expect("tile size"));
        (*k, pixmap, from.elapsed().as_secs_f32() * 1000.0)
    };
    match batch {
        [only] => vec![one(only)],
        _ => pool().install(|| batch.par_iter().map(one).collect()),
    }
}

/// Draft tiles drawn as squares of up to 2 x 2, so that the room around a tile for blurs and
/// glass, and the outlines of large glass, are drawn once for several tiles.
fn render_blocks(doc: &Document, page: NodeId, idx: &SceneIndex, tiles: &[TileKey], step: u32) -> Vec<(TileKey, sk::Pixmap, f32)> {
    let mut blocks: BTreeMap<(i32, i32), Vec<TileKey>> = BTreeMap::new();
    for k in tiles {
        blocks.entry((k.x.div_euclid(2), k.y.div_euclid(2))).or_default().push(*k);
    }
    let blocks: Vec<Vec<TileKey>> = blocks.into_values().collect();
    // With few blocks, single tiles keep more threads busy.
    if blocks.len() < pool().current_num_threads() {
        return render_batch(doc, page, idx, tiles, step);
    }
    let one = |block: &Vec<TileKey>| {
        let from = Instant::now();
        let xs = block.iter().map(|k| k.x);
        let ys = block.iter().map(|k| k.y);
        let first = TileKey { x: xs.clone().min().unwrap_or(0), y: ys.clone().min().unwrap_or(0), ..block[0] };
        let across = (xs.max().unwrap_or(0) - first.x + 1, ys.max().unwrap_or(0) - first.y + 1);
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render_area(doc, page, idx, first, across, step)));
        let Ok(area) = drawn else { return render_batch(doc, page, idx, block, step) };
        let ms = from.elapsed().as_secs_f32() * 1000.0 / block.len() as f32;
        let edge = TILE_SIZE / step;
        block.iter().map(|k| (*k, crop(&area, (k.x - first.x) as u32 * edge, (k.y - first.y) as u32 * edge, edge, edge), ms)).collect()
    };
    pool().install(|| blocks.par_iter().flat_map_iter(one).collect())
}

fn crop(pm: &sk::Pixmap, x: u32, y: u32, w: u32, h: u32) -> sk::Pixmap {
    let mut out = sk::Pixmap::new(w, h).expect("tile size");
    let (src, dst) = (pm.data(), out.data_mut());
    let row = w as usize * 4;
    for at in 0..h as usize {
        let s = ((at + y as usize) * pm.width() as usize + x as usize) * 4;
        dst[at * row..(at + 1) * row].copy_from_slice(&src[s..s + row]);
    }
    out
}

/// Paints one tile. Pixels equal the matching region of a full-page render:
/// the tile is drawn with padding for effects that read neighbouring pixels
/// (blurs, shadows) and cropped. With a `step` above 1 it has one pixel for that many in a row.
fn render_tile(doc: &Document, page: NodeId, idx: &SceneIndex, k: TileKey, step: u32) -> sk::Pixmap {
    render_area(doc, page, idx, k, (1, 1), step)
}

/// `across` tiles to the right of and below `k`, in one picture.
fn render_area(doc: &Document, page: NodeId, idx: &SceneIndex, k: TileKey, across: (i32, i32), step: u32) -> sk::Pixmap {
    let edge = TILE_SIZE / step;
    let scale = k.scale() / step as f32;
    let ts_i = edge as i32;
    let (cx, cy) = (k.x * ts_i, k.y * ts_i);
    let (w, h) = (ts_i * across.0, ts_i * across.1);
    // page-space area of the tiles
    let tile_b: B = (cx as f32 / scale, cy as f32 / scale, (cx + w) as f32 / scale, (cy + h) as f32 / scale);
    let (reach, wanted) = index::padding(&idx.readers, tile_b, scale);
    // The rasteriser clips paths at the pixmap edge, which changes coverage of
    // the outermost pixels, so even plain tiles are drawn a few pixels wider.
    let pad = (reach.ceil() as i32 + EDGE_PAD).clamp(EDGE_PAD, MAX_PAD);
    let (ox, oy) = (cx - pad, cy - pad);
    let ts = sk::Transform::from_row(scale, 0.0, 0.0, scale, -(ox as f32), -(oy as f32));
    let mut pm = sk::Pixmap::new((w + 2 * pad) as u32, (h + 2 * pad) as u32).expect("tile size");
    render_with_transform(doc, page, ts, &mut pm, Some(idx), Some(&wanted));
    crop(&pm, pad as u32, pad as u32, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::{Color, Effect, GlassEffect, Node, Paint};

    #[test]
    fn drafts_in_blocks_look_like_single_tiles() {
        let mut doc = Document::new("blocks");
        let page = doc.add_page("1");
        for i in 0..200 {
            let id = doc.alloc_id();
            let mut n = Node::rectangle(id, Rect::new((i % 20) as f32 * 80.0, (i / 20) as f32 * 80.0, 50.0, 50.0));
            n.fills = vec![Paint::solid(Color::rgb((i * 53 % 255) as u8, (i * 97 % 255) as u8, 200))];
            doc.insert(page, n).unwrap();
        }
        let id = doc.alloc_id();
        let mut glass = Node::rectangle(id, Rect::new(100.0, 100.0, 1100.0, 600.0));
        glass.corner_radii = [32.0; 4];
        glass.effects = vec![Effect::Glass(GlassEffect::default())];
        doc.insert(page, glass).unwrap();
        let mut index = SceneIndex::new();
        index.ensure(&doc, page, 1);
        for step in [1, 2, 4] {
            let keys: Vec<TileKey> = (0..4).flat_map(|y| (0..6).map(move |x| TileKey { scale_bits: 1.0f32.to_bits(), x, y })).collect();
            let mut blocks = render_blocks(&doc, page, &index, &keys, step);
            blocks.sort_by_key(|(k, ..)| *k);
            let mut single = render_batch(&doc, page, &index, &keys, step);
            single.sort_by_key(|(k, ..)| *k);
            assert_eq!(blocks.len(), single.len());
            for (a, b) in blocks.iter().zip(&single) {
                let worst = a.1.data().iter().zip(b.1.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
                assert!(worst <= 2, "{:?} at step {step}: {worst}", a.0);
            }
        }
    }
}
