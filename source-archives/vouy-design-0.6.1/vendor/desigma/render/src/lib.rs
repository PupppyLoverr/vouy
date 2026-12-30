//! Renders a [`vds_doc::Document`] page into a `tiny_skia::Pixmap`.
//! CONTRACT: keep `Viewport` and `render_page` signatures stable; the app and
//! the diff harness depend on them.
//!
//! The renderer is a CPU painter built on tiny-skia (deterministic output).
//! Every node is drawn in back-to-front order with Figma semantics: fills,
//! inner shadows, strokes, then children; drop shadows and background blur
//! come first. Group effects (opacity, blend, layer blur) use full-size
//! offscreen layers.

mod blur;
pub mod board;
mod boolean;
mod cache;
mod effects;
mod fx;
mod geom;
mod index;
mod lens;
mod outline;
mod paint;
mod parts;
mod picture;
mod shadow;
#[cfg(test)]
mod shadow_tests;
mod text;
mod tiles;
pub mod vectorops;
mod washi;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use vds_doc::{resolve_node, Document, Effect, Node, NodeId, NodeKind, Vec2};
use geom::{node_shape, to_sk_transform, transformed_bounds, Shape};
pub use cache::{picture_bytes, trim_pictures};
pub use index::SceneIndex;
#[doc(hidden)]
pub use lens::cached_fields;
pub use outline::{
    adjusted_image, decoded_image, miter_outline, node_margin, node_stroke_style, outline_of, render_node_into, stroke_outline, stroke_plan, text_outlines, NodeShape,
    StrokeClip, StrokePlan, TextOutline,
};
use paint::{blend_mode, fill_paths, stroke_paths, PaintEnv};
pub use parts::{render_effect, render_paint, EffectPart};
pub use picture::adjust_pixels;
pub use vds_fonts::bundled as bundled_fonts;
pub use text::{
    available_families, face_info, glyph_shape, placed_text, FaceInfo, FaceKey, PlacedGlyph, PlacedText, font_features, font_file, font_generation, load_font_data, register_font, resolve_font, text_geometry, text_runs, GlyphRun, GlyphSpan,
    LineGeom, ResolvedFont, RunLine, TextGeometry, TextRuns,
};
pub use tiles::{Tile, TileBudget, TileCache, TileFrame, TileKey, TILE_SIZE};
pub use tiny_skia;
use tiny_skia as sk;

/// Benchmark and test hook: `false` switches blurs and shadows back to the
/// original unoptimised implementation (same API, slower).
#[doc(hidden)]
pub fn set_fast_effects(on: bool) {
    blur::set_reference_mode(!on);
}

/// Benchmark hook: blurs `pm` with the optimised or the original blur.
#[doc(hidden)]
pub fn bench_blur(pm: &mut tiny_skia::Pixmap, sigma: f32, reference: bool, margined: bool) {
    if reference {
        blur::gaussian_blur_reference(pm, sigma);
    } else {
        blur::gaussian_blur_at(pm, sigma, (0, 0), if margined { blur::Edges::Margined } else { blur::Edges::Exact });
    }
}

/// Frees what drawing kept to be fast: pictures down to `pictures` bytes, blurred shadows, the
/// shapes of glass and laid out text. All of it is made again when something is drawn.
pub fn rest(pictures: usize) {
    trim_pictures(pictures);
    shadow::clear_cache();
    lens::clear_cache();
    text::clear_layouts();
    tiles::on_every_thread(text::clear_layouts);
}

/// Number of blurred shadow masks currently cached (diagnostics).
#[doc(hidden)]
pub fn shadow_cache_len() -> usize {
    shadow::cached_patches()
}

/// Empties the shadow mask cache (diagnostics).
#[doc(hidden)]
pub fn clear_shadow_cache() {
    shadow::clear_cache();
}

/// Maps page space to device pixels: device = (page - offset) * zoom * dpr.
#[derive(Clone, Copy, Debug)]
pub struct Viewport {
    /// Page-space point shown at the top-left of the pixmap.
    pub offset: Vec2,
    pub zoom: f32,
    /// Device pixel ratio (2.0 on hi-dpi).
    pub dpr: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self { offset: Vec2::ZERO, zoom: 1.0, dpr: 1.0 }
    }
}

/// Draws `page` (background + all visible descendants) into `target`.
pub fn render_page(doc: &Document, page: NodeId, vp: &Viewport, target: &mut tiny_skia::Pixmap) {
    let bg = match doc.get(page).map(|n| &n.kind) {
        Some(NodeKind::Page { background }) => paint::sk_color(background, 1.0),
        _ => sk::Color::from_rgba8(0xF5, 0xF5, 0xF5, 0xFF),
    };
    target.fill(bg);
    let Some(p) = doc.get(page) else { return };
    let s = vp.zoom * vp.dpr;
    let ts = sk::Transform::from_row(s, 0.0, 0.0, s, -vp.offset.x * s, -vp.offset.y * s);
    effects::set_grid_origin(&ts);
    Renderer::new(doc, None, Root::Page(p, bg, ts)).draw_root(target);
}

/// Like [`render_page`], but skips subtrees that do not intersect `target`
/// using a cached spatial index. `rev` is a document revision counter: the
/// index is rebuilt only when it (or `page`) changes since the last call, so
/// callers must bump it on every document edit. Output is identical to
/// [`render_page`].
pub fn render_page_indexed(doc: &Document, page: NodeId, vp: &Viewport, target: &mut tiny_skia::Pixmap, idx: &mut SceneIndex, rev: u64) {
    idx.ensure(doc, page, rev);
    let s = vp.zoom * vp.dpr;
    let ts = sk::Transform::from_row(s, 0.0, 0.0, s, -vp.offset.x * s, -vp.offset.y * s);
    render_with_transform(doc, page, ts, target, Some(&*idx), None);
}

/// Paints `page` through `ts` (page space -> target pixels). `index`, if given,
/// must have been built for this document revision and `ts` must be a pure
/// scale + translate.
/// `wanted` tells which part (page space) of each glass and background blur is looked at.
pub(crate) fn render_with_transform(
    doc: &Document,
    page: NodeId,
    ts: sk::Transform,
    target: &mut sk::Pixmap,
    index: Option<&SceneIndex>,
    wanted: Option<&HashMap<NodeId, index::B>>,
) {
    let bg = match doc.get(page).map(|n| &n.kind) {
        Some(NodeKind::Page { background }) => paint::sk_color(background, 1.0),
        _ => sk::Color::from_rgba8(0xF5, 0xF5, 0xF5, 0xFF),
    };
    target.fill(bg);
    let Some(p) = doc.get(page) else { return };
    effects::set_grid_origin(&ts);
    let cull = index.map(|index| Cull::new(index, &ts, target.width(), target.height()));
    Renderer { wanted, ..Renderer::new(doc, cull, Root::Page(p, bg, ts)) }.draw_root(target);
}

/// Draws a single node subtree with its own top-left at (0,0); used for
/// exports and per-frame diffs.
pub fn render_node(doc: &Document, node: NodeId, scale: f32) -> Option<tiny_skia::Pixmap> {
    let n = &*resolve_node(doc, doc.get(node)?);
    let w = (n.size.x * scale).ceil().max(1.0) as u32;
    let h = (n.size.y * scale).ceil().max(1.0) as u32;
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    let ts = sk::Transform::from_scale(scale, scale);
    effects::set_grid_origin(&ts);
    let root = match &n.kind {
        NodeKind::Page { background } => Root::Page(n, paint::sk_color(background, 1.0), ts),
        _ => Root::Layer(n, ts),
    };
    if let Root::Page(_, bg, _) = root {
        pm.fill(bg);
    }
    Renderer::new(doc, None, root).draw_root(&mut pm);
    Some(pm)
}

/// The glass and the background blur of one layer without its paint, see [`render_backdrop`].
pub struct BackdropPicture {
    pub pixmap: tiny_skia::Pixmap,
    /// Position of the first pixel, in pixels from the corner of the root layer.
    pub origin: (i32, i32),
    /// False when nothing lies behind the layer, so that only the light of the glass is in the picture.
    pub has_backdrop: bool,
}

/// Draws only what the glass and background blur of `node` make of the layers below it, cut to
/// its shape. Everything is seen from `root`, a layer or a page that holds the node, at `scale`.
/// The page itself counts as transparent. With `over` the picture goes on for that many pixels
/// past the outline, for callers that clip it themselves.
pub fn render_backdrop(doc: &Document, root: NodeId, node: NodeId, scale: f32, over: u32) -> Option<BackdropPicture> {
    const MAX_SIDE: f32 = 8192.0;
    let r = &*resolve_node(doc, doc.get(root)?);
    let n = &*resolve_node(doc, doc.get(node)?);
    let mut to_root = sk::Transform::identity();
    let mut at = node;
    while at != root {
        let l = &*resolve_node(doc, doc.get(at)?);
        to_root = to_root.post_concat(to_sk_transform(&l.transform));
        at = l.parent?;
    }
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let b = transformed_bounds(&to_root, 0.0, 0.0, n.size.x, n.size.y);
    let side = (b.2 - b.0).max(b.3 - b.1);
    if !(side > 0.0 && [b.0, b.1, b.2, b.3].iter().all(|v| (v * scale).abs() < 1e8)) || side * scale > MAX_SIDE {
        return None;
    }
    // Room for what the blur and the lens read around the layer.
    let (pad, over) = (lens::NEAR as i32 + 2, over.min(16));
    let (x0, y0) = ((b.0 * scale).floor() as i32 - pad, (b.1 * scale).floor() as i32 - pad);
    let (x1, y1) = ((b.2 * scale).ceil() as i32 + pad, (b.3 * scale).ceil() as i32 + pad);
    let ts = sk::Transform::from_row(scale, 0.0, 0.0, scale, -x0 as f32, -y0 as f32);
    effects::set_grid_origin(&ts);
    let root = match r.kind {
        NodeKind::Page { .. } => Root::Page(r, sk::Color::TRANSPARENT, ts),
        _ => Root::Layer(r, ts),
    };
    let mut target = sk::Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32)?;
    let renderer = Renderer { stop: Some(node), capture: true, over, ..Renderer::new(doc, None, root) };
    renderer.draw_root(&mut target);
    let (full, has_backdrop) = renderer.captured.take()?;
    let edge = pad - over as i32;
    let cut = sk::IntRect::from_xywh(edge, edge, target.width() - 2 * edge as u32, target.height() - 2 * edge as u32)?;
    Some(BackdropPicture { pixmap: full.clone_rect(cut)?, origin: (x0 + edge, y0 + edge), has_backdrop })
}

// ---------------------------------------------------------------------------

struct Renderer<'a> {
    doc: &'a Document,
    env: PaintEnv<'a>,
    /// Skips children whose cached page-space bounds miss the drawn window.
    cull: Option<Cull<'a>>,
    root: Root<'a>,
    wanted: Option<&'a HashMap<NodeId, index::B>>,
    /// Draws only what lies below this layer.
    stop: Option<NodeId>,
    stopped: Cell<bool>,
    /// How many pictures of a backdrop this one is inside of.
    nested: u8,
    /// Keeps the glass and background blur of the `stop` layer in `captured`.
    capture: bool,
    captured: RefCell<Option<(sk::Pixmap, bool)>>,
    /// Pixels the captured picture goes past the shape.
    over: u32,
    /// Only outlines matter, so glass is solid.
    outline: bool,
}

/// What a renderer draws, and the transform it starts with.
#[derive(Clone, Copy)]
enum Root<'a> {
    Page(&'a Node, sk::Color, sk::Transform),
    Layer(&'a Node, sk::Transform),
    /// A part of a drawing that knows nothing of what is around it.
    Part,
}

#[derive(Clone, Copy)]
struct Cull<'a> {
    index: &'a SceneIndex,
    /// Visible window in page space (x0, y0, x1, y1).
    win: index::B,
}

impl<'a> Cull<'a> {
    fn new(index: &'a SceneIndex, ts: &sk::Transform, w: u32, h: u32) -> Self {
        // page-space window covered by the target (1 device px of slack)
        let (w, h) = (w as f32, h as f32);
        let win = ((-1.0 - ts.tx) / ts.sx, (-1.0 - ts.ty) / ts.sy, (w + 1.0 - ts.tx) / ts.sx, (h + 1.0 - ts.ty) / ts.sy);
        Self { index, win }
    }
}

/// What is visible underneath the layer being drawn: `None` means the draw
/// target itself is the backdrop.
type Back<'a> = Option<&'a sk::Pixmap>;

/// Composite of the parent backdrop (if any) and everything already in `target`.
fn composite_backdrop(back: Back, target: &sk::Pixmap) -> sk::Pixmap {
    let mut out = match back {
        Some(b) => b.clone(),
        None => return target.clone(),
    };
    out.draw_pixmap(0, 0, target.as_ref(), &sk::PixmapPaint::default(), sk::Transform::identity(), None);
    out
}

fn ts_scale(ts: &sk::Transform) -> f32 {
    (ts.sx * ts.sy - ts.kx * ts.ky).abs().sqrt().max(1e-6)
}

/// Mask covering `paths` (union) transformed by `ts`.
fn shape_mask(w: u32, h: u32, paths: &[(sk::Path, sk::FillRule)], ts: sk::Transform) -> Option<sk::Mask> {
    if paths.len() == 1 {
        let mut m = sk::Mask::new(w, h)?;
        m.fill_path(&paths[0].0, paths[0].1, true, ts);
        return Some(m);
    }
    let mut pm = sk::Pixmap::new(w, h)?;
    let mut p = sk::Paint::default();
    p.set_color(sk::Color::BLACK);
    for (path, rule) in paths {
        pm.fill_path(path, &p, *rule, ts, None);
    }
    Some(sk::Mask::from_pixmap(pm.as_ref(), sk::MaskType::Alpha))
}

fn mask_mul(m: &mut sk::Mask, other: &sk::Mask) {
    for (a, b) in m.data_mut().iter_mut().zip(other.data()) {
        *a = ((*a as u32 * *b as u32 + 127) / 255) as u8;
    }
}

/// Whether painting twice with `p` looks the same as painting once.
fn is_solid(p: &vds_doc::Paint) -> bool {
    p.opacity >= 1.0 && p.blend == vds_doc::BlendMode::Normal && matches!(&p.kind, vds_doc::PaintKind::Solid(c) if c.a >= 1.0)
}

type SkPaths = Vec<(sk::Path, sk::FillRule)>;

/// The shortened lines and the end marks of a stroke that has marks.
pub(crate) fn marked_shape(n: &Node, sh: &Shape) -> Option<(SkPaths, SkPaths)> {
    if sh.closed || !vectorops::has_end_marks(n) {
        return None;
    }
    let paths: Vec<vds_doc::Path> = sh.paths.iter().map(|(p, _)| vectorops::sk_to_doc(p, vds_doc::FillRule::NonZero)).collect();
    let m = vectorops::marked_lines(n, &paths)?;
    Some((geom::vector_paths(&m.lines).paths, geom::vector_paths(&m.marks).paths))
}

fn black_paint(alpha: f32) -> sk::Paint<'static> {
    let mut p = sk::Paint { anti_alias: true, ..Default::default() };
    p.set_color(sk::Color::from_rgba(0.0, 0.0, 0.0, alpha.clamp(0.0, 1.0)).unwrap_or(sk::Color::BLACK));
    p
}

impl<'a> Renderer<'a> {
    fn new(doc: &'a Document, cull: Option<Cull<'a>>, root: Root<'a>) -> Self {
        let (stopped, captured) = (Cell::new(false), RefCell::new(None));
        Self { doc, env: PaintEnv { doc }, cull, root, wanted: None, stop: None, stopped, nested: 0, capture: false, captured, over: 0, outline: false }
    }

    fn draw_root(&self, target: &mut sk::Pixmap) {
        match self.root {
            Root::Page(p, _, ts) => self.draw_children(&p.children, ts, target, None, None),
            Root::Layer(n, ts) => self.draw_node(n, ts, target, None, None),
            Root::Part => {}
        }
    }

    /// Draws everything below the layer `id` around `rect` at a smaller scale, for effects that
    /// read further than the picture being drawn reaches.
    fn far(&self, id: NodeId, rect: (i32, i32, i32, i32), reach: lens::Reach) -> Option<lens::Far> {
        /// Pixels around the part that is read, for the blurs and glasses inside of it.
        const MARGIN: i64 = 48;
        // One glass over another may need a picture inside a picture. Deeper ones are not worth it.
        if self.nested >= 2 {
            return None;
        }
        let k = reach.far_step() as i64;
        let (gx, gy) = effects::grid_pos(0, 0);
        let around = |from: i32, to: i32, grid: i32| {
            let grow = reach.total().ceil() as i64 + MARGIN * k;
            let first = (from as i64 + grid as i64 - grow).div_euclid(k);
            let end = (to as i64 + grid as i64 + grow).div_euclid(k) + 1;
            (first, (end - first) as u32, (first * k - grid as i64) as f32)
        };
        let ((ax, w, ox), (ay, h, oy)) = (around(rect.0, rect.2, gx), around(rect.1, rect.3, gy));
        if w as u64 * h as u64 > 40_000_000 {
            return None;
        }
        let small = |ts: sk::Transform| ts.post_translate(-ox, -oy).post_scale(1.0 / k as f32, 1.0 / k as f32);
        let mut pixels = sk::Pixmap::new(w, h)?;
        let (root, ts) = match self.root {
            Root::Page(p, bg, ts) => {
                pixels.fill(bg);
                (Root::Page(p, bg, small(ts)), small(ts))
            }
            Root::Layer(n, ts) => (Root::Layer(n, small(ts)), small(ts)),
            Root::Part => return None,
        };
        let cull = self.cull.map(|c| Cull::new(c.index, &ts, w, h));
        let r = Renderer { stop: Some(id), nested: self.nested + 1, ..Renderer::new(self.doc, cull, root) };
        let grid = (ax as i32, ay as i32);
        effects::with_grid(grid, || r.draw_root(&mut pixels));
        Some(lens::Far { pixels, origin: (ox, oy), step: k as f32, grid })
    }

    // ----- tree -----------------------------------------------------------

    fn draw_children(&self, children: &[NodeId], parent_ts: sk::Transform, target: &mut sk::Pixmap, clip: Option<&sk::Mask>, back: Back) {
        for (i, cid) in children.iter().enumerate() {
            if self.stopped.get() {
                return;
            }
            let Some(child) = board::get(self.doc, *cid) else { continue };
            // Variable bindings (and the mode in effect) are applied per node at draw time.
            let child = &*resolve_node(self.doc, &child);
            if let Some(c) = &self.cull {
                if !child.is_mask && !c.index.may_touch(*cid, c.win) {
                    continue;
                }
            }
            let ts = parent_ts.pre_concat(to_sk_transform(&child.transform));
            if child.is_mask {
                if !child.visible {
                    continue;
                }
                // Mask applies to this node's following siblings.
                let (w, h) = (target.width(), target.height());
                let (Some(mut layer), Some(mut mask_layer)) = (sk::Pixmap::new(w, h), sk::Pixmap::new(w, h)) else {
                    return;
                };
                let needs_back = children[i + 1..].iter().any(|c| self.doc.get(*c).is_some_and(|c| self.has_bg_blur(c)));
                let backdrop = needs_back.then(|| composite_backdrop(back, target));
                self.draw_children(&children[i + 1..], parent_ts, &mut layer, clip, backdrop.as_ref());
                if self.stopped.get() {
                    target.draw_pixmap(0, 0, layer.as_ref(), &sk::PixmapPaint::default(), sk::Transform::identity(), None);
                    return;
                }
                let mut mask_node = child.clone();
                mask_node.blend = vds_doc::BlendMode::Normal;
                // Masks use the shape's alpha regardless of its paints.
                mask_node.effects.clear();
                mask_node.stroke.paints.clear();
                if !matches!(mask_node.kind, NodeKind::Text(_) | NodeKind::Group) && !mask_node.fills.iter().any(|p| p.visible) {
                    mask_node.fills = vec![vds_doc::Paint::solid(vds_doc::Color::BLACK)];
                }
                self.draw_node(&mask_node, ts, &mut mask_layer, None, None);
                let pp = sk::PixmapPaint { blend_mode: sk::BlendMode::DestinationIn, ..Default::default() };
                layer.draw_pixmap(0, 0, mask_layer.as_ref(), &pp, sk::Transform::identity(), None);
                target.draw_pixmap(0, 0, layer.as_ref(), &sk::PixmapPaint::default(), sk::Transform::identity(), None);
                return;
            }
            self.draw_node(child, ts, target, clip, back);
        }
    }

    fn visible_fills<'n>(&self, n: &'n Node) -> Vec<&'n vds_doc::Paint> {
        match &n.kind {
            NodeKind::Text(t) => t.style.fills.iter().filter(|p| p.visible).collect(),
            _ => n.fills.iter().filter(|p| p.visible).collect(),
        }
    }

    fn visible_strokes<'n>(&self, n: &'n Node) -> Vec<&'n vds_doc::Paint> {
        if !(n.stroke.weight > 0.0 && n.stroke.weight.is_finite()) && n.stroke.side_weights.is_none() {
            return Vec::new();
        }
        n.stroke.paints.iter().filter(|p| p.visible).collect()
    }

    /// Whether `n` or any drawn descendant has a visible background blur.
    fn has_bg_blur(&self, n: &Node) -> bool {
        if !n.visible {
            return false;
        }
        index::reads_backdrop(n)
            || (Self::draws_children(n) && n.children.iter().any(|c| self.doc.get(*c).is_some_and(|c| self.has_bg_blur(c))))
    }

    fn draws_children(n: &Node) -> bool {
        !n.children.is_empty() && !matches!(n.kind, NodeKind::BooleanOp(_))
    }

    /// Extra extent (local units) around the node bounds touched by strokes/effects.
    fn margin(&self, n: &Node) -> f32 {
        index::node_margin(n)
    }

    fn bbox(&self, n: &Node, ts: &sk::Transform) -> effects::BBox {
        let m = self.margin(n);
        transformed_bounds(ts, -m, -m, n.size.x + 2.0 * m, n.size.y + 2.0 * m)
    }

    fn draw_node(&self, n: &Node, ts: sk::Transform, target: &mut sk::Pixmap, clip: Option<&sk::Mask>, back: Back) {
        if !n.visible || matches!(n.kind, NodeKind::Unknown { .. } | NodeKind::Page { .. }) {
            return;
        }
        if self.stop == Some(n.id) && !self.capture {
            self.stopped.set(true);
            return;
        }
        if board::lowers(self.doc, n) {
            // stickies, connectors, shapes with text, stamps and code blocks draw as their lowered form
            if let Some(body) = board::lower(self.doc, n) {
                self.draw_node(&body, ts, target, clip, back);
            }
            return;
        }
        let clips = n.kind.frame_props().map(|f| f.clips_content).unwrap_or(false);
        let bb = self.bbox(n, &ts);
        let has_kids = Self::draws_children(n);
        if (!has_kids || clips) && (bb.2 < 0.0 || bb.3 < 0.0 || bb.0 > target.width() as f32 || bb.1 > target.height() as f32) {
            return;
        }
        let paints = self.visible_fills(n).len() + self.visible_strokes(n).len();
        let has_effects = vds_doc::shown_effects(&n.effects).any(|e| {
            matches!(e, Effect::DropShadow { visible: true, .. } | Effect::InnerShadow { visible: true, .. } | Effect::BackgroundBlur { visible: true, .. })
                || matches!(e, Effect::Glass(g) if g.visible)
                || matches!(e, Effect::Noise(n) if n.visible)
        });
        // Texture warps the node's own pixels, so it needs them in an isolated layer.
        let textured = vds_doc::shown_effects(&n.effects).any(|e| matches!(e, Effect::Texture(t) if t.visible && t.radius > 0.0));
        let layer_blur =
            vds_doc::shown_effects(&n.effects).filter(|e| matches!(e, Effect::LayerBlur { .. })).filter_map(lens::Strength::of).max_by(|a, b| a.largest().total_cmp(&b.largest()));
        let special_blend = !matches!(n.blend, vds_doc::BlendMode::Normal | vds_doc::BlendMode::PassThrough);
        let opacity = n.opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 && !special_blend {
            return;
        }
        let need_layer = special_blend || layer_blur.is_some() || textured || (opacity < 1.0 && (has_kids || paints > 1 || has_effects));
        if !need_layer {
            self.draw_body(n, ts, target, clip, opacity, back);
            return;
        }
        let Some(mut layer) = sk::Pixmap::new(target.width(), target.height()) else { return };
        // background blur inside an isolated layer samples what is already
        // painted underneath: the parent backdrop plus the current target
        let backdrop = self.has_bg_blur(n).then(|| composite_backdrop(back, target));
        self.draw_body(n, ts, &mut layer, clip, 1.0, backdrop.as_ref());
        if self.stopped.get() {
            // What lies below a layer is seen from inside its group, before the effects of the group.
            target.draw_pixmap(0, 0, layer.as_ref(), &sk::PixmapPaint::default(), sk::Transform::identity(), None);
            return;
        }
        if let Some(strength) = layer_blur {
            let full = (0.0, 0.0, layer.width() as f32, layer.height() as f32);
            lens::layer_blur(&mut layer, if has_kids && !clips { full } else { bb }, ts, n.size, strength);
        }
        if let Some(mode) = paint::custom_blend(n.blend) {
            paint::blend_layer(target, &layer, opacity, mode);
            return;
        }
        let pp = sk::PixmapPaint { opacity, blend_mode: blend_mode(n.blend), ..Default::default() };
        target.draw_pixmap(0, 0, layer.as_ref(), &pp, sk::Transform::identity(), None);
    }

    // ----- node body ------------------------------------------------------

    /// Device rectangle, corner radius and fill alpha when the node's drop
    /// silhouette is a plain axis-aligned rounded rectangle with a single solid
    /// fill (the case the analytic shadow path handles).
    fn solid_rrect(&self, n: &Node, ts: &sk::Transform, shape: Option<&Shape>) -> Option<(shadow::RRect, f32)> {
        let sh = shape?;
        if !sh.is_rect || !sh.fillable || n.fill_geometry.is_some() || !self.visible_strokes(n).is_empty() {
            return None;
        }
        let fills = self.visible_fills(n);
        let [fill] = fills[..] else { return None };
        let vds_doc::PaintKind::Solid(c) = &fill.kind else { return None };
        let radii = if matches!(n.kind, NodeKind::Section) { [0.0; 4] } else { n.corner_radii };
        if radii.iter().any(|r| (r - radii[0]).abs() > 1e-4) || (radii[0] > 0.0 && n.corner_smoothing > 0.0) {
            return None;
        }
        let (sx, sy) = (ts.sx, ts.sy);
        if ts.kx.abs() > 1e-5 || ts.ky.abs() > 1e-5 || sx.is_nan() || sx <= 0.0 || sy.is_nan() || sy <= 0.0 || (sx - sy).abs() > 1e-4 * sx {
            return None;
        }
        let r = radii[0].max(0.0).min(n.size.x.min(n.size.y) / 2.0);
        Some((shadow::RRect { x: ts.tx, y: ts.ty, w: n.size.x * sx, h: n.size.y * sy, r: r * sx }, (c.a * fill.opacity).clamp(0.0, 1.0)))
    }

    fn draw_body(&self, n: &Node, ts: sk::Transform, target: &mut sk::Pixmap, clip: Option<&sk::Mask>, alpha: f32, back: Back) {
        self.draw_body_inner(n, ts, target, clip, alpha, back);
        for e in vds_doc::shown_effects(&n.effects) {
            let Effect::Texture(t) = e else { continue };
            if self.stopped.get() {
                return;
            }
            if !t.visible || t.radius <= 0.0 {
                continue;
            }
            let scale = ts_scale(&ts);
            let shape = node_shape(self.doc, n, 0.15 / scale);
            let text_layout = match &n.kind {
                NodeKind::Text(tp) => Some(text::layout(tp, n.size)),
                _ => None,
            };
            let sil = |pm: &mut sk::Pixmap, dx: f32, dy: f32, grow: f32, opaque: bool| {
                self.draw_silhouette(n, ts, shape.as_ref(), text_layout.as_deref(), pm, dx, dy, grow, opaque);
            };
            fx::texture(target, self.bbox(n, &ts), scale, t, &sil);
        }
    }

    fn draw_body_inner(&self, n: &Node, ts: sk::Transform, target: &mut sk::Pixmap, clip: Option<&sk::Mask>, alpha: f32, back: Back) {
        let scale = ts_scale(&ts);
        let shape = node_shape(self.doc, n, 0.15 / scale);
        let text_layout = match &n.kind {
            NodeKind::Text(t) => Some(text::layout(t, n.size)),
            _ => None,
        };
        let bb = self.bbox(n, &ts);
        let inner_bb = transformed_bounds(&ts, 0.0, 0.0, n.size.x, n.size.y);
        // Glass is a body of its own, however thin the paint on it is.
        let solid = vds_doc::shown_effects(&n.effects).any(|e| matches!(e, Effect::Glass(g) if g.visible));
        let sil = |pm: &mut sk::Pixmap, dx: f32, dy: f32, grow: f32, opaque: bool| {
            self.draw_silhouette(n, ts, shape.as_ref(), text_layout.as_deref(), pm, dx, dy, grow, opaque || solid);
        };

        let sil_at = |pm: &mut sk::Pixmap, at: sk::Transform, grow: f32, opaque: bool| {
            self.draw_silhouette(n, ts.post_concat(at), shape.as_ref(), text_layout.as_deref(), pm, 0.0, 0.0, grow, opaque || solid);
        };

        // 1. what the layer does to the things behind it
        if self.capture && self.stop == Some(n.id) {
            let Some(mut only) = sk::Pixmap::new(target.width(), target.height()) else { return };
            let below = composite_backdrop(back, target);
            let has_backdrop = lens::on_target(inner_bb, &below).is_some_and(|(x0, y0, x1, y1)| {
                (y0..y1).any(|y| below.pixels()[(y * below.width() as i32 + x0) as usize..][..(x1 - x0) as usize].iter().any(|p| p.alpha() > 0))
            });
            self.draw_behind(n, ts, shape.as_ref(), text_layout.as_deref(), &mut only, None, Some(&below));
            self.captured.replace(Some((only, has_backdrop)));
            self.stopped.set(true);
            return;
        }
        let fast_rrect = if blur::reference_mode() { None } else { self.solid_rrect(n, &ts, shape.as_ref()) };
        // A shadow that stops at the outline is drawn last, so that a blur does not pull it inside.
        for behind in [true, false] {
            for e in vds_doc::shown_effects(&n.effects) {
                let Effect::DropShadow { color, offset, radius, spread, visible: true, show_behind } = e else { continue };
                if *show_behind != behind {
                    continue;
                }
                if effects::is_wide(*radius, scale) {
                    let kind = effects::Kind::Drop { show_behind: *show_behind };
                    effects::wide_shadow(target, clip, bb, scale, color, *offset, *radius, *spread, kind, alpha, &sil_at);
                    continue;
                }
                if let Some((rr, fill_alpha)) = fast_rrect {
                    let fill_alpha = if solid { 1.0 } else { fill_alpha };
                    if shadow::drop_shadow_rrect(target, clip, rr, scale, color, *offset, *radius, *spread, *show_behind, alpha, fill_alpha, &sil) {
                        continue;
                    }
                }
                effects::drop_shadow(target, clip, bb, scale, color, *offset, *radius, *spread, *show_behind, alpha, &sil)
            }
            if behind && index::reads_backdrop(n) {
                if self.outline {
                    if solid {
                        sil(target, 0.0, 0.0, 0.0, true);
                    }
                } else {
                    self.draw_behind(n, ts, shape.as_ref(), text_layout.as_deref(), target, clip, back);
                }
            }
        }

        // 2. fills
        if let Some(tl) = &text_layout {
            self.draw_text(n, tl, ts, target, clip, alpha);
        } else if let Some(sh) = &shape {
            if sh.fillable {
                for p in self.visible_fills(n) {
                    fill_paths(&self.env, target, sh.fill_paths(), ts, n.size, p, alpha, clip);
                }
            }
        }

        // 3. inner shadows
        for e in vds_doc::shown_effects(&n.effects) {
            if let Effect::InnerShadow { color, offset, radius, spread, visible: true } = e {
                if effects::is_wide(*radius, scale) {
                    effects::wide_shadow(target, clip, bb, scale, color, *offset, *radius, *spread, effects::Kind::Inner, alpha, &sil_at);
                    continue;
                }
                effects::inner_shadow(target, clip, bb, scale, color, *offset, *radius, *spread, alpha, &sil);
            }
        }

        // 3b. noise grain over the fill
        for e in vds_doc::shown_effects(&n.effects) {
            if let Effect::Noise(nz) = e {
                if nz.visible {
                    fx::noise(target, clip, bb, scale, nz, alpha, &sil);
                }
            }
        }

        // 4. strokes
        if let Some(sh) = &shape {
            self.draw_strokes(n, sh, ts, target, clip, alpha);
        }

        // 5. children
        if Self::draws_children(n) {
            let clips = n.kind.frame_props().map(|f| f.clips_content).unwrap_or(false);
            if clips {
                let (w, h) = (target.width(), target.height());
                let Some(sh) = &shape else { return };
                let Some(mut m) = shape_mask(w, h, &sh.paths, ts) else { return };
                if let Some(c) = clip {
                    mask_mul(&mut m, c);
                }
                self.draw_children(&self.doc.paint_order(n), ts, target, Some(&m), back);
            } else {
                self.draw_children(&self.doc.paint_order(n), ts, target, clip, back);
            }
        }
    }

    /// Background blur and glass.
    #[allow(clippy::too_many_arguments)]
    fn draw_behind(
        &self,
        n: &Node,
        ts: sk::Transform,
        shape: Option<&Shape>,
        tl: Option<&text::TextLayout>,
        target: &mut sk::Pixmap,
        clip: Option<&sk::Mask>,
        back: Back,
    ) {
        let seen = match (self.wanted, self.root) {
            (Some(wanted), Root::Page(_, _, page)) => {
                let Some(b) = wanted.get(&n.id) else { return };
                let b = transformed_bounds(&page, b.0, b.1, b.2 - b.0, b.3 - b.1);
                Some((b.0 - 2.0, b.1 - 2.0, b.2 + 2.0, b.3 + 2.0))
            }
            _ => None,
        };
        let cut = lens::Cut { over: self.over, seen };
        let far = |rect: (i32, i32, i32, i32), reach: lens::Reach| self.far(n.id, rect, reach);
        let bbox = transformed_bounds(&ts, 0.0, 0.0, n.size.x, n.size.y);
        let sil = |pm: &mut sk::Pixmap, dx: f32, dy: f32, grow: f32, opaque: bool| self.draw_silhouette(n, ts, shape, tl, pm, dx, dy, grow, opaque);
        for e in vds_doc::shown_effects(&n.effects) {
            match e {
                Effect::BackgroundBlur { visible: true, .. } => {
                    let Some(strength) = lens::Strength::of(e) else { continue };
                    lens::background_blur(target, back, clip, bbox, ts, n.size, strength, &sil, cut, &far);
                }
                Effect::Glass(g) if g.visible => {
                    let glyphs: Vec<_> =
                        tl.map(|tl| tl.paths.iter().flatten().map(|p| (p.clone(), sk::FillRule::Winding)).collect()).unwrap_or_default();
                    let drawn = |pm: &mut sk::Pixmap, ts: sk::Transform| self.draw_silhouette(n, ts, shape, tl, pm, 0.0, 0.0, 0.0, true);
                    let outline = match (tl, shape) {
                        (Some(_), _) => lens::Outline::Paths(&glyphs),
                        (_, Some(sh)) if sh.fillable => lens::Outline::Paths(sh.fill_paths()),
                        _ => lens::Outline::Drawn(&drawn, (0.0, 0.0, n.size.x, n.size.y)),
                    };
                    lens::glass(target, back, clip, ts, n.size.x.min(n.size.y), g, &outline, cut, &far);
                }
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_silhouette(
        &self,
        n: &Node,
        ts: sk::Transform,
        shape: Option<&Shape>,
        tl: Option<&text::TextLayout>,
        pm: &mut sk::Pixmap,
        dx: f32,
        dy: f32,
        grow: f32,
        opaque: bool,
    ) {
        let ts2 = ts.post_translate(dx, dy);
        let fills = self.visible_fills(n);
        let strokes = self.visible_strokes(n);
        if let Some(tl) = tl {
            for (i, path) in tl.paths.iter().enumerate() {
                if let Some(path) = path {
                    let a = if opaque { 1.0 } else { tl.styles[i].fills.iter().filter(|p| p.visible).map(|p| p.opacity).fold(0.0, f32::max) };
                    pm.fill_path(path, &black_paint(a), sk::FillRule::Winding, ts2, None);
                }
            }
            return;
        }
        if let Some(sh) = shape {
            if (sh.fillable && !fills.is_empty()) || !strokes.is_empty() || (opaque && sh.fillable) {
                if sh.fillable && opaque && fills.is_empty() {
                    for (path, rule) in sh.fill_paths() {
                        pm.fill_path(path, &black_paint(1.0), *rule, ts2, None);
                    }
                } else if sh.fillable {
                    for p in &fills {
                        let a = if opaque {
                            1.0
                        } else {
                            let base = match &p.kind {
                                vds_doc::PaintKind::Solid(c) => c.a,
                                _ => 1.0,
                            };
                            base * p.opacity
                        };
                        let paint = black_paint(a);
                        for (path, rule) in sh.fill_paths() {
                            pm.fill_path(path, &paint, *rule, ts2, None);
                        }
                    }
                }
                // stroke footprint outside the fill
                let outset = match n.stroke.align {
                    vds_doc::StrokeAlign::Inside if sh.closed && sh.fillable && !fills.is_empty() => 0.0,
                    vds_doc::StrokeAlign::Outside if sh.closed => n.stroke.weight * 2.0,
                    _ => n.stroke.weight,
                };
                if let (Some(sp), false) = (&sh.stroke_paths, strokes.is_empty()) {
                    for (path, rule) in sp {
                        pm.fill_path(path, &black_paint(1.0), *rule, ts2, None);
                    }
                } else if !strokes.is_empty() && outset > 0.0 {
                    let mut st = sk::Stroke { width: outset, line_join: sk::LineJoin::Miter, ..Default::default() };
                    st.miter_limit = 4.0;
                    let marked = marked_shape(n, sh);
                    for (path, _) in marked.as_ref().map_or(&sh.paths, |(lines, _)| lines) {
                        pm.stroke_path(path, &black_paint(1.0), &st, ts2, None);
                    }
                    for (path, rule) in marked.iter().flat_map(|(_, marks)| marks) {
                        pm.fill_path(path, &black_paint(1.0), *rule, ts2, None);
                    }
                }
                if grow != 0.0 {
                    let st = sk::Stroke { width: grow.abs() * 2.0, line_join: sk::LineJoin::Miter, miter_limit: 4.0, ..Default::default() };
                    let mut p = black_paint(1.0);
                    if grow < 0.0 {
                        p.blend_mode = sk::BlendMode::Clear;
                    }
                    for (path, _) in &sh.paths {
                        pm.stroke_path(path, &p, &st, ts2, None);
                    }
                }
                return;
            }
        }
        if Self::draws_children(n) {
            // silhouettes are drawn offset from the page grid, so no culling
            Renderer { outline: true, ..Renderer::new(self.doc, None, Root::Part) }.draw_children(&n.children, ts2, pm, None, None);
        }
    }

    fn draw_text(&self, n: &Node, tl: &text::TextLayout, ts: sk::Transform, target: &mut sk::Pixmap, clip: Option<&sk::Mask>, alpha: f32) {
        for (i, path) in tl.paths.iter().enumerate() {
            let Some(path) = path else { continue };
            let paths = [(path.clone(), sk::FillRule::Winding)];
            for p in tl.styles[i].fills.iter().filter(|p| p.visible) {
                fill_paths(&self.env, target, &paths, ts, n.size, p, alpha, clip);
            }
            let strokes = self.visible_strokes(n);
            if !strokes.is_empty() {
                let st = self.make_stroke(n, n.stroke.weight);
                for p in strokes {
                    stroke_paths(&self.env, target, &paths, &st, ts, n.size, p, alpha, clip);
                }
            }
        }
    }

    fn make_stroke(&self, n: &Node, width: f32) -> sk::Stroke {
        let s = &n.stroke;
        // per-vertex caps are drawn as decorations over a butt-capped stroke
        let cap = if vectorops::vertex_caps(n).is_some() { vds_doc::StrokeCap::None } else { s.cap };
        let mut st = sk::Stroke {
            width,
            miter_limit: s.miter_limit.max(1.0),
            line_cap: match cap {
                vds_doc::StrokeCap::None => sk::LineCap::Butt,
                vds_doc::StrokeCap::Round => sk::LineCap::Round,
                vds_doc::StrokeCap::Square => sk::LineCap::Square,
            },
            line_join: match s.join {
                vds_doc::StrokeJoin::Miter => sk::LineJoin::Miter,
                vds_doc::StrokeJoin::Bevel => sk::LineJoin::Bevel,
                vds_doc::StrokeJoin::Round => sk::LineJoin::Round,
            },
            dash: None,
        };
        if !s.dashes.is_empty() && s.dashes.iter().all(|d| *d >= 0.0) && s.dashes.iter().sum::<f32>() > 0.0 {
            let mut v = s.dashes.clone();
            if v.len() % 2 == 1 {
                v.extend_from_within(..);
            }
            st.dash = sk::StrokeDash::new(v, 0.0);
        }
        st
    }

    fn draw_strokes(&self, n: &Node, sh: &Shape, ts: sk::Transform, target: &mut sk::Pixmap, clip: Option<&sk::Mask>, alpha: f32) {
        let paints = self.visible_strokes(n);
        if paints.is_empty() {
            return;
        }
        // washi tape is a patterned strip, not a line
        if let Some(vds_doc::Brush::Washi(pattern)) = n.brush {
            washi::draw(n, pattern, &sh.paths, ts, target, clip, alpha);
            return;
        }
        // precomputed outline: already expanded by weight and alignment
        if let Some(sp) = &sh.stroke_paths {
            for p in paints {
                fill_paths(&self.env, target, sp, ts, n.size, p, alpha, clip);
            }
            return;
        }
        let (tw, th) = (target.width(), target.height());
        let align = if sh.closed { n.stroke.align } else { vds_doc::StrokeAlign::Center };

        // per-side weights on rectangles
        if let (Some(sw), true) = (n.stroke.side_weights, sh.is_rect) {
            let [t, r, b, l] = sw;
            let f = match align {
                vds_doc::StrokeAlign::Inside => 0.0,
                vds_doc::StrokeAlign::Center => 0.5,
                vds_doc::StrokeAlign::Outside => 1.0,
            };
            let (w, h) = (n.size.x, n.size.y);
            let mut pb = sk::PathBuilder::new();
            let mut rect = |x: f32, y: f32, rw: f32, rh: f32| {
                if let Some(rc) = sk::Rect::from_xywh(x, y, rw, rh) {
                    pb.push_rect(rc);
                }
            };
            if t > 0.0 {
                rect(-f * l, -f * t, w + f * l + f * r, t);
            }
            if b > 0.0 {
                rect(-f * l, h - (1.0 - f) * b, w + f * l + f * r, b);
            }
            if l > 0.0 {
                rect(-f * l, -f * t, l, h + f * t + f * b);
            }
            if r > 0.0 {
                rect(w - (1.0 - f) * r, -f * t, r, h + f * t + f * b);
            }
            if let Some(path) = pb.finish() {
                let rounded = n.corner_radii.iter().any(|v| *v > 0.0);
                let paths = [(path, sk::FillRule::Winding)];
                let mask = if rounded && align == vds_doc::StrokeAlign::Inside {
                    shape_mask(tw, th, sh.fill_paths(), ts).map(|mut m| {
                        if let Some(c) = clip {
                            mask_mul(&mut m, c);
                        }
                        m
                    })
                } else {
                    None
                };
                let cl = mask.as_ref().or(clip);
                for p in paints {
                    fill_paths(&self.env, target, &paths, ts, n.size, p, alpha, cl);
                }
            }
            return;
        }

        let w = n.stroke.weight;
        if !(w > 0.0 && w.is_finite()) {
            return;
        }
        let caps = vectorops::vertex_caps(n);
        let marked = marked_shape(n, sh);
        // a line and its marks overlap, which shows through paint that is not solid
        if marked.is_some() && !(alpha >= 1.0 && paints.iter().all(|p| is_solid(p))) {
            let paths: Vec<vds_doc::Path> = sh.paths.iter().map(|(p, _)| vectorops::sk_to_doc(p, vds_doc::FillRule::NonZero)).collect();
            let outline = geom::vector_paths(&vectorops::marked_outline(&paths, &n.stroke, caps.as_deref())).paths;
            for p in paints {
                fill_paths(&self.env, target, &outline, ts, n.size, p, alpha, clip);
            }
            return;
        }
        if let Some(caps) = caps {
            let caps = geom::vector_paths(&caps).paths;
            for p in &paints {
                fill_paths(&self.env, target, &caps, ts, n.size, p, alpha, clip);
            }
        }
        let paths = marked.as_ref().map_or(&sh.paths, |(lines, _)| lines);
        if let Some((_, marks)) = &marked {
            for p in &paints {
                fill_paths(&self.env, target, marks, ts, n.size, p, alpha, clip);
            }
        }
        match align {
            vds_doc::StrokeAlign::Center => {
                let st = self.make_stroke(n, w);
                for p in paints {
                    stroke_paths(&self.env, target, paths, &st, ts, n.size, p, alpha, clip);
                }
            }
            a => {
                let Some(mut m) = shape_mask(tw, th, sh.fill_paths(), ts) else { return };
                if a == vds_doc::StrokeAlign::Outside {
                    m.invert();
                }
                if let Some(c) = clip {
                    mask_mul(&mut m, c);
                }
                let st = self.make_stroke(n, w * 2.0);
                for p in paints {
                    stroke_paths(&self.env, target, &sh.paths, &st, ts, n.size, p, alpha, Some(&m));
                }
            }
        }
    }
}
