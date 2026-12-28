//! One clip as a picture: its content at the right moment, then its effects, masks or node graph.

use super::cache::Key;
use super::draw::{self, Cut, Picture};
use super::geom::{self, Map, Shape};
use super::mask::{self, Grid, Look, Outline, Plane};
use super::{Env, still};
use crate::blend;
use crate::effects::{self, EffectContext};
use crate::generators::{self, GeneratorContext};
use crate::{Params, flow};
use rayon::prelude::*;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vv_core::registry::{self, Def, MASK};
use vv_core::{Blend, Clip, Content, Effect, FrameFill, Graph, Id, Mask, MaskShape, MediaItem, MediaKind, NodeKind, ParamMap, Sequence, TimeMap, Word};
use vv_frame::{Frame, Px};

/// Largest drawn generator or scaled up layer, in pixels.
const MOST_PIXELS: f64 = 17e6;
/// The same for generators without fine detail, which look equal when they are scaled up.
const MOST_SOFT: f64 = 4e6;
/// How deep effects that read other moments may look through each other.
const TIME_DEPTH: u32 = 2;

/// What a clip shows.
pub enum Source<'a> {
    Media {
        item: &'a MediaItem,
        offset: f64,
    },
    Nested(&'a Sequence),
    Generator {
        kind: &'a str,
        words: &'a [Word],
    },
    /// Everything below an adjustment clip, already drawn at the clip's current frame.
    Below {
        frame: Arc<Frame>,
        order: usize,
    },
    Missing(String),
}

impl<'a> Source<'a> {
    pub fn of(env: &Env<'a>, clip: &'a Clip) -> Source<'a> {
        let missing = |what: &str| Source::Missing(what.to_string());
        match &clip.content {
            Content::Media { media } => env.project.media(*media).map_or_else(|| missing(&clip.name), |m| Source::Media { item: m, offset: 0.0 }),
            Content::Multicam { multicam, angle } => env
                .project
                .multicam(*multicam)
                .and_then(|m| m.angles.get(*angle))
                .and_then(|a| Some(Source::Media { item: env.project.media(a.media)?, offset: a.offset }))
                .unwrap_or_else(|| missing(&clip.name)),
            Content::Sequence { sequence } => match env.project.sequence(*sequence) {
                Some(s) if !env.path.contains(sequence) && *sequence != env.seq.id => Source::Nested(s),
                _ => missing(&clip.name),
            },
            Content::Generator { kind } => Source::Generator { kind, words: &[] },
            Content::Caption { words } => Source::Generator { kind: "caption", words },
            Content::Adjustment | Content::Camera | Content::Null => missing(""),
        }
    }

    /// Size in the source's own pixels.
    pub fn natural(&self, env: &Env) -> [f64; 2] {
        let or_frame = |w: u32, h: u32| if w == 0 || h == 0 { env.size } else { [w as f64, h as f64] };
        match self {
            Source::Media { item, .. } => or_frame(item.info.width, item.info.height),
            Source::Nested(s) => or_frame(s.settings.width, s.settings.height),
            _ => env.size,
        }
    }

    fn is_drawn(&self) -> bool {
        matches!(self, Source::Generator { .. } | Source::Below { .. } | Source::Missing(_))
    }
}

/// Where a layer goes on the canvas.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    /// Layer units to sequence pixels from the centre.
    pub on_sequence: Map,
    /// Layer units to canvas pixels.
    pub on_canvas: Map,
    pub three_d: bool,
    pub moving: bool,
    /// Distance from the camera, for clips with depth.
    pub depth: f64,
    /// Direction the layer faces, away from the camera, and how far its plane is from the camera along it.
    pub plane: ([f64; 3], f64),
    /// Out of focus blur in sequence pixels on screen.
    pub blur: f64,
}

/// Everything needed to make the picture of a clip.
pub struct Layer<'a> {
    pub env: &'a Env<'a>,
    pub clip: &'a Clip,
    pub source: Source<'a>,
    pub shape: Shape,
    /// Size in sequence pixels before the transform.
    pub size: [f64; 2],
    /// Clip frame being drawn.
    pub at: f64,
    params: Cow<'a, ParamMap>,
    time: TimeMap,
    /// Picture pixels wanted per layer unit.
    density: f64,
    effects: Vec<Cow<'a, Effect>>,
    margins: Vec<usize>,
    /// The layer is cut to its shape just before this effect, because that effect draws outside the layer.
    /// The number after the last effect is the blur of the camera. For graphs 0 cuts the source and 1 the result.
    /// None leaves the cut to the end.
    cut_before: Option<usize>,
    /// Blur radius from the camera's depth of field, in layer units.
    pub focus: f64,
    pub focus_moves: bool,
    /// Size of the drawn canvas, larger than the frame for titles and shapes that reach outside it.
    canvas: [f64; 2],
    map: Map,
    /// What is already drawn below, for the backdrop node.
    below: Option<&'a Frame>,
    /// Set when a card stands in for a file, so that nothing made from it is kept.
    stand_in: AtomicBool,
}

impl<'a> Layer<'a> {
    pub fn new(
        env: &'a Env<'a>,
        clip: &'a Clip,
        style: Option<&'a ParamMap>,
        source: Source<'a>,
        at: f64,
        placed: &Placed,
        below: Option<&'a Frame>,
    ) -> Layer<'a> {
        let fps = env.fps;
        let shape = geom::shape(clip, at, fps);
        let natural = source.natural(env);
        let size = if source.is_drawn() { env.size } else { geom::fitted(shape.fit, natural, env.size) };
        let params = match style.filter(|s| !s.is_empty() && matches!(clip.content, Content::Caption { .. })) {
            Some(s) => {
                let mut m = s.clone();
                m.extend(clip.params.iter().map(|(k, v)| (k.clone(), v.clone())));
                Cow::Owned(m)
            }
            None => Cow::Borrowed(&clip.params),
        };
        let mut layer = Layer {
            env,
            clip,
            source,
            shape,
            size,
            at,
            params,
            time: clip.time_map(env.seq.settings.rate),
            density: 1.0,
            effects: vec![],
            margins: vec![],
            cut_before: None,
            focus: 0.0,
            focus_moves: false,
            canvas: env.size,
            map: placed.on_canvas,
            below,
            stand_in: AtomicBool::new(false),
        };
        layer.density = layer.pick_density(placed, natural);
        if clip.graph.is_none() {
            let usable =
                |e: &&Effect| e.enabled && registry::effect(&e.kind).is_some() && !(env.draft && effects::needs_time(&e.kind) && e.kind != "posterize_time");
            layer.effects = clip.effects.iter().filter(usable).map(Cow::Borrowed).collect();
        }
        if matches!(layer.source, Source::Below { .. }) {
            layer.margins = vec![0; layer.effects.len()];
            return layer;
        }
        (layer.canvas, layer.density) = layer.pick_canvas();
        if placed.blur > 0.0 {
            // On screen pixels become layer units through the size the layer is shown at.
            let radius = (placed.blur / 2.0 / (layer.stretch(placed).max(1e-6) / env.scale[0])).min(400.0);
            layer.focus = if radius * layer.density > 0.4 { radius } else { 0.0 };
            layer.focus_moves = placed.moving;
        }
        let limit = env.size[0].max(env.size[1]);
        let cut = !layer.cutting_masks().is_empty();
        let margin = |kind: &str, params: &ParamMap| {
            let Some(def) = registry::effect(kind) else { return 0.0 };
            let p = Params::new(def, params, at, fps);
            let need = effects::margin(kind, &p).max(if cut { effects::spread(kind, &p) } else { 0.0 });
            (need as f64).clamp(0.0, limit)
        };
        match &clip.graph {
            Some(g) => {
                // One border for the whole graph, wide enough for the longest chain.
                let mut total = 0.0;
                for n in &g.nodes {
                    if let NodeKind::Effect(k) = &n.kind {
                        total += margin(k, &n.params);
                    }
                }
                layer.margins = vec![(total.min(limit * 2.0) * layer.density).ceil() as usize];
                layer.cut_before = if total > 0.0 { Some(0) } else { (layer.focus > 0.0).then_some(1) };
            }
            None => {
                layer.margins = layer.effects.iter().map(|e| (margin(&e.kind, &e.params) * layer.density).ceil() as usize).collect();
                layer.cut_before = layer.margins.iter().position(|m| *m > 0).or((layer.focus > 0.0).then_some(layer.effects.len()));
            }
        }
        layer
    }

    fn stretch(&self, placed: &Placed) -> f64 {
        let (x, y) = (self.size[0] / 2.0, self.size[1] / 2.0);
        [(-x, -y), (x, -y), (x, y), (-x, y), (0.0, 0.0)]
            .iter()
            .filter(|p| placed.on_canvas.raw(p.0, p.1)[2] >= geom::NEAR)
            .map(|p| {
                let s = placed.on_canvas.stretch(p.0, p.1);
                s[0].max(s[1])
            })
            .fold(0.0, f64::max)
    }

    /// Pixels per layer unit: just enough for the size on screen. Layers that move step between a few sizes so that caches keep working.
    fn pick_density(&self, placed: &Placed, natural: [f64; 2]) -> f64 {
        let need = self.stretch(placed).max(1e-4);
        let base = self.env.scale[0].max(self.env.scale[1]);
        if matches!(self.source, Source::Below { .. }) {
            return base;
        }
        let own = (natural[0] / self.size[0]).max(natural[1] / self.size[1]);
        let soft = matches!(self.source, Source::Generator { kind: "gradient" | "mesh" | "noise" | "solid", .. });
        let mut most = (if soft { MOST_SOFT } else { MOST_PIXELS } / (self.size[0] * self.size[1]).max(1.0)).sqrt();
        if self.env.draft {
            most = most.min(base * 1.5);
        }
        let step = |from: f64| from * 2f64.powf((2.0 * (need / from).log2() - 0.33).ceil() / 2.0);
        let want = if !placed.moving {
            need
        } else if self.source.is_drawn() || matches!(self.source, Source::Nested(_)) {
            step(base)
        } else {
            step(own)
        };
        if matches!(self.source, Source::Nested(_)) {
            most = most.min(base.max(own) * 2.0);
        }
        // Nothing is gained from media beyond its own size, unless a crisp mask or shadow is drawn on it.
        let crisp =
            !self.clip.masks.is_empty() || !self.clip.effects.iter().all(|e| effects::is_color(&e.kind)) || self.clip.graph.is_some() || placed.blur > 0.0;
        if matches!(self.source, Source::Media { .. }) && !crisp {
            most = most.min(own.max(1e-4));
        }
        want.min(most).max(1.0 / self.size[0].max(self.size[1]))
    }

    /// Titles and shapes that reach outside the frame get a larger canvas, so that moving them never shows a cut edge.
    /// Very large ones are drawn with fewer pixels per unit before anything is cut off.
    fn pick_canvas(&self) -> ([f64; 2], f64) {
        let full = self.env.size;
        let Source::Generator { kind, words } = &self.source else { return (full, self.density) };
        if !matches!(*kind, "title" | "counter" | "rectangle" | "ellipse" | "polygon" | "line" | "path" | "chart" | "progress" | "frame" | "waveform") {
            return (full, self.density);
        }
        let Some(def) = registry::generator(kind) else { return (full, self.density) };
        let Some(b) = generators::bounds(kind, &self.generator(def, &self.params, words, self.at, 1.0), full[0], full[1]) else { return (full, self.density) };
        let reach = |lo: f64, len: f64, full: f64| {
            let far = lo.abs().max((lo + len).abs());
            // Animated letters and shadows go a little further than the resting box.
            let room = (len.abs().min(full) * 0.25).max(40.0);
            if far + room * 0.2 <= full / 2.0 { full } else { ((far + room) * 2.0 / 64.0).ceil() * 64.0 }
        };
        let mut size = [reach(b[0], b[2], full[0]).max(full[0]), reach(b[1], b[3], full[1]).max(full[1])];
        let fits = (MOST_PIXELS / (size[0] * size[1])).sqrt();
        let density = self.density.min(fits.max(self.density / 3.0));
        if fits < density {
            let long = usize::from(size[1] / full[1] > size[0] / full[0]);
            let room = MOST_PIXELS / density.powi(2);
            size[long] = (room / size[1 - long]).max(full[long]);
            size[1 - long] = (room / size[long]).max(full[1 - long]).min(size[1 - long]);
        }
        (size, density)
    }

    fn generator<'b>(&'b self, def: &'static Def, params: &'b ParamMap, words: &'b [Word], at: f64, scale: f64) -> GeneratorContext<'b> {
        let env = self.env;
        GeneratorContext {
            params: Params::new(def, params, at, env.fps),
            scale: scale as f32,
            seconds: (at + self.clip.before() as f64) / env.fps,
            frame: at,
            fps: env.fps,
            duration: self.clip.duration as f64,
            seed: self.seed(),
            draft: env.draft,
            sources: &*env.renderer.sources,
            project: env.project,
            sequence: env.seq.id,
            sequence_seconds: (self.clip.start as f64 + at) / env.fps,
            words,
        }
    }

    fn seed(&self) -> u32 {
        (self.clip.pattern() as u32).wrapping_mul(2_654_435_761) ^ (self.clip.pattern() >> 32) as u32
    }

    /// The box in layer units that shows, before the transform.
    pub fn cut(&self) -> Cut {
        let c = self.shape.crop;
        if c == [0.0; 4] && self.shape.radius <= 0.0 && matches!(self.source, Source::Generator { .. }) {
            let [w, h] = self.canvas;
            return Cut { rect: [-w / 2.0, -h / 2.0, w / 2.0, h / 2.0], radius: 0.0 };
        }
        let [w, h] = self.size;
        Cut { rect: [(c[0] - 0.5) * w, (c[1] - 0.5) * h, (0.5 - c[2]) * w, (0.5 - c[3]) * h], radius: self.shape.radius }
    }

    /// The cut that is still to be made when the layer is drawn.
    pub fn late_cut(&self) -> Option<Cut> {
        self.cut_before.is_none().then(|| self.cut())
    }

    /// How far effects reach outside the layer, in layer units.
    pub fn reach(&self) -> f64 {
        (self.margins.iter().sum::<usize>() + self.focus_margin()) as f64 / self.density
    }

    fn focus_margin(&self) -> usize {
        if self.focus > 0.0 { (self.focus * self.density * 1.1).ceil() as usize + 2 } else { 0 }
    }

    fn cutting_masks(&self) -> Vec<&'a Mask> {
        self.clip.masks.iter().filter(|m| m.enabled && m.cuts_layer).collect()
    }

    /// Clip mattes that can be applied on the canvas, where they lose nothing.
    pub fn canvas_matte(&self) -> Option<Plane> {
        let masks = self.cutting_masks();
        if masks.is_empty() || self.cut_before.is_some() || !masks.iter().all(|m| matches!(m.shape, MaskShape::Matte { .. })) {
            return None;
        }
        let (w, h) = self.env.out;
        let grid = Grid { size: (w, h), origin: [-self.env.size[0] / 2.0, -self.env.size[1] / 2.0], density: self.env.scale };
        self.masks(&masks, self.at, &grid, true)
    }

    /// Whether the only cutting masks are clip mattes that are applied on the canvas.
    pub fn matte_is_late(&self) -> bool {
        self.cut_before.is_none() && self.cutting_masks().iter().all(|m| matches!(m.shape, MaskShape::Matte { .. }))
    }

    // Content

    /// The finished layer: content, effects and masks. The crop is left to the caller unless an effect needed it.
    pub fn picture(&self) -> Arc<Picture> {
        let mut key = still::key(self);
        if let Some(k) = key
            && let Some(p) = self.env.renderer.cache.get::<Picture>(k)
        {
            return p;
        }
        let mut p = match &self.clip.graph {
            Some(g) => self.graph(g, g.output, self.at, 0),
            None => self.stack(self.at, self.effects.len(), 0),
        };
        let last = if self.clip.graph.is_some() { 1 } else { self.effects.len() };
        if self.cut_before == Some(last) {
            p = self.cut_picture(p, self.at);
        } else if self.cut_before.is_none() && !self.matte_is_late() && !matches!(self.source, Source::Below { .. }) {
            p = self.mask_picture(p, self.at);
        }
        if self.focus > 0.0 {
            p = self.defocus(p);
        }
        if self.stand_in.load(Ordering::Relaxed) {
            key = None;
        }
        if key.is_some() {
            p.ink = Some(draw::ink(&p.frame));
        }
        let p = Arc::new(p);
        if let Some(k) = key {
            self.env.renderer.cache.put(k, p.clone(), p.frame.pixels().len() * 16 + 256);
        }
        p
    }

    /// The input of effect number `upto` at a clip frame, before the border that effect needs.
    fn stack(&self, at: f64, upto: usize, level: u32) -> Picture {
        let held = self.effects[..upto].iter().rposition(|e| e.kind == "posterize_time");
        let (from, mut p) = match held {
            Some(i) => (i + 1, self.stack(self.hold(&self.effects[i].params, at), i, level)),
            None => (0, self.content(at)),
        };
        let mut i = from;
        while i < upto {
            if self.cut_before == Some(i) {
                p = self.cut_picture(p, at);
            }
            let colors = self.effects[i..upto].iter().take_while(|e| effects::is_color(&e.kind) && e.masks.is_empty()).count();
            if colors > 1 {
                p = self.colors(i, i + colors, p, at);
                i += colors;
            } else {
                p = self.effect(i, p, at, level);
                i += 1;
            }
        }
        p
    }

    /// The moment shown by "Lower frame rate".
    fn hold(&self, params: &ParamMap, at: f64) -> f64 {
        let Some(def) = registry::effect("posterize_time") else { return at };
        let rate = def.value(params, "fps", at, self.env.fps).num().max(0.1);
        let step = self.env.fps / rate;
        if step <= 1.0 { at } else { (at / step + 1e-6).floor() * step }
    }

    fn media_at(&self, at: f64) -> Option<(&MediaItem, f64)> {
        match &self.source {
            Source::Media { item, offset } => Some((*item, self.source_seconds(item, *offset, at))),
            _ => None,
        }
    }

    /// Source time at a clip frame. Before the start and after the end it stays on the first and last picture.
    fn source_seconds(&self, item: &MediaItem, offset: f64, at: f64) -> f64 {
        if item.kind == MediaKind::Image {
            return 0.0;
        }
        let s = self.time.at(at) + offset;
        let half = 0.5 / item.info.rate.fps().max(1.0);
        let end = if item.info.duration > 0.0 { (item.info.duration - half).max(0.0) } else { f64::INFINITY };
        s.clamp(0.0, end)
    }

    /// The clip's own picture with mirroring done when something is drawn on it.
    fn content(&self, at: f64) -> Picture {
        let mut p = self.raw(at);
        let drawn_on =
            self.clip.graph.is_some() || self.cut_before.is_some() || !self.matte_is_late() || !self.effects.iter().all(|e| effects::is_color(&e.kind));
        if drawn_on {
            // Effects count in pixels on screen, and masks and corners should be sharp on enlarged media.
            let want = [(self.size[0] * self.density).round().max(1.0), (self.size[1] * self.density).round().max(1.0)];
            let (w, h) = (p.frame.width() as f64, p.frame.height() as f64);
            if !self.source.is_drawn() && ((want[0] - w).abs() > w * 0.01 + 1.0 || (want[1] - h).abs() > h * 0.01 + 1.0) {
                p.frame = Arc::new(draw::resample(&p.frame, want[0] as usize, want[1] as usize, p.opaque, self.env.draft));
                p.density = [want[0] / self.size[0], want[1] / self.size[1]];
            }
            p = unflip(p);
        }
        p
    }

    fn raw(&self, at: f64) -> Picture {
        let env = self.env;
        let whole = |frame: Arc<Frame>, opaque: bool| {
            let density = [frame.width() as f64 / self.size[0], frame.height() as f64 / self.size[1]];
            Picture { frame, origin: [-self.size[0] / 2.0, -self.size[1] / 2.0], density, flip: self.shape.flip, opaque, ink: None }
        };
        match &self.source {
            Source::Media { item, offset } => {
                let s = self.source_seconds(item, *offset, at);
                match self.media_picture(item, s, self.time.rate_at(at)) {
                    Some(f) => whole(f, !item.info.has_alpha),
                    None => {
                        self.stand_in.store(true, Ordering::Relaxed);
                        whole(self.card(&item.name), true).unflipped()
                    }
                }
            }
            Source::Nested(s) => whole(self.nested(s, at), false),
            Source::Generator { kind, words } => {
                let Some(def) = registry::generator(kind) else { return whole(Arc::new(Frame::new(1, 1)), false) };
                let [cw, ch] = self.canvas;
                let (w, h) = ((cw * self.density).round().max(1.0), (ch * self.density).round().max(1.0));
                let cx = self.generator(def, &self.params, words, self.drawn_frame(kind, at), self.density);
                let opaque = *kind == "solid" && cx.params.color("color")[3] >= 1.0;
                let frame = Arc::new(generators::draw(kind, w as usize, h as usize, &cx));
                Picture { frame, origin: [-cw / 2.0, -ch / 2.0], density: [w / cw, h / ch], flip: self.shape.flip, opaque, ink: None }
            }
            Source::Below { frame, order } => {
                let now = self.clip.start + self.at.floor() as i64;
                let then = self.clip.start + at.floor() as i64;
                let f = if now == then { frame.clone() } else { Arc::new(env.tracks(then, *order).into_frame()) };
                Picture { flip: [false; 2], ..whole(f, false) }
            }
            Source::Missing(name) => whole(self.card(name), true).unflipped(),
        }
    }

    /// Text that animates in and out rests on its first and last frame while a transition runs past the clip.
    fn drawn_frame(&self, kind: &str, at: f64) -> f64 {
        if matches!(kind, "title" | "counter" | "caption") { at.clamp(0.0, (self.clip.duration - 1).max(0) as f64) } else { at }
    }

    fn media_picture(&self, item: &MediaItem, seconds: f64, speed: f64) -> Option<Arc<Frame>> {
        let env = self.env;
        let nat = [item.info.width.max(1) as f64, item.info.height.max(1) as f64];
        let max = if item.info.width == 0 || item.info.height == 0 {
            env.out
        } else {
            let k = (self.size[0] * self.density / nat[0]).max(self.size[1] * self.density / nat[1]).min(1.0);
            ((nat[0] * k).round().max(1.0) as usize, (nat[1] * k).round().max(1.0) as usize)
        };
        let get = |s: f64| env.renderer.sources.picture(item, s, max, env.mode);
        if item.kind == MediaKind::Image {
            return get(0.0);
        }
        let rate = item.info.rate.fps().max(1.0);
        // Container times are rounded, so ask slightly inside the frame.
        let nearest = || get(seconds + (0.1 / rate).min(0.001));
        if env.draft {
            return nearest();
        }
        let last = if item.info.duration > 0.0 { (item.info.duration * rate - 0.5).floor().max(0.0) } else { f64::INFINITY };
        self.fill(seconds * rate, speed * rate / env.fps, last, &|i| get((i + 0.5) / rate), &nearest)
    }

    /// Makes the picture between source frames. `p` is the place in source frames and `step` the distance to the next picture.
    fn fill(&self, p: f64, step: f64, last: f64, get: &dyn Fn(f64) -> Option<Arc<Frame>>, nearest: &dyn Fn() -> Option<Arc<Frame>>) -> Option<Arc<Frame>> {
        let fill = if self.clip.speed.freeze { FrameFill::Nearest } else { self.clip.speed.fill };
        let i = (p + 0.02).floor().clamp(0.0, last);
        let part = (p - i).clamp(0.0, 1.0);
        match fill {
            FrameFill::Nearest => nearest(),
            FrameFill::Blend if step.abs() > 1.5 => {
                // Fast motion: average the frames that pass during this one.
                let n = (step.abs().round() as usize).clamp(2, 8);
                let list: Vec<Arc<Frame>> = (0..n).filter_map(|k| get((i + (k as f64 * step / n as f64).round()).clamp(0.0, last))).collect();
                average(&list)
            }
            _ if part < 0.03 => get(i),
            _ if part > 0.97 => get((i + 1.0).min(last)),
            FrameFill::OpticalFlow if step.abs() > 1.5 => get(i),
            _ => {
                let (a, b) = (get(i)?, get((i + 1.0).min(last))?);
                if a.size() != b.size() || Arc::ptr_eq(&a, &b) {
                    return Some(a);
                }
                if fill == FrameFill::OpticalFlow {
                    return Some(Arc::new(flow::interpolate(&a, &b, part as f32)));
                }
                let k = part as f32;
                let mut out = Frame::raw(a.width(), a.height());
                out.rows_mut().for_each(|(y, row)| {
                    for ((o, a), b) in row.iter_mut().zip(a.row(y)).zip(b.row(y)) {
                        for c in 0..4 {
                            o[c] = a[c] + (b[c] - a[c]) * k;
                        }
                    }
                });
                Some(Arc::new(out))
            }
        }
    }

    fn nested(&self, s: &Sequence, at: f64) -> Arc<Frame> {
        let rate = s.settings.rate.fps();
        let last = (s.duration() - 1).max(0) as f64;
        let nat = [s.settings.width.max(1) as f64, s.settings.height.max(1) as f64];
        let scale = (self.size[0] * self.density / nat[0]).max(self.size[1] * self.density / nat[1]);
        let env = self.env.inside(s, scale);
        let p = (self.time.at(at) * rate).clamp(0.0, last + 0.999);
        let get = |i: f64| Some(Arc::new(env.tracks(i as i64, usize::MAX).into_frame()));
        let nearest = || get((p + 0.02).floor().min(last));
        let out = if self.env.draft { nearest() } else { self.fill(p, self.time.rate_at(at) * rate / self.env.fps, last, &get, &nearest) };
        out.unwrap_or_else(|| Arc::new(Frame::new(env.out.0, env.out.1)))
    }

    /// Shown in place of a file that cannot be found.
    fn card(&self, name: &str) -> Arc<Frame> {
        let (w, h) = ((self.size[0] * self.density).round().max(1.0) as usize, (self.size[1] * self.density).round().max(1.0) as usize);
        let mut key = Key::new("card");
        key.add((name, w, h));
        let key = key.done();
        if let Some(f) = self.env.renderer.cache.get::<Frame>(key) {
            return f;
        }
        let band = (h as f32 / 18.0).max(2.0);
        let mut f = Frame::from_fn(w, h, |x, y| {
            let v = if ((x + y) as f32 / band) as usize % 2 == 0 { 0.115 } else { 0.135 };
            [v, v, v * 1.06, 1.0]
        });
        if let Some(def) = registry::generator("title") {
            let short = |t: &str| if t.chars().count() > 40 { t.chars().take(38).chain(['…']).collect() } else { t.to_string() };
            let mut p = ParamMap::new();
            p.insert("text".into(), if name.is_empty() { "This file is missing".into() } else { format!("This file is missing\n{}", short(name)).as_str().into() });
            p.insert("size".into(), (self.size[1].min(self.size[0] * 0.75) * 0.055).max(1.0).into());
            p.insert("weight".into(), 500.0.into());
            p.insert("color".into(), "#d4d4da".into());
            let mut cx = self.generator(def, &p, &[], 1e6, self.density);
            cx.duration = 1e9;
            cx.seed = 0;
            let text = generators::draw("title", w, h, &cx);
            if text.size() == f.size() {
                f.over(&text);
            }
        }
        let f = Arc::new(f);
        self.env.renderer.cache.put(key, f.clone(), w * h * 16);
        f
    }

    // Effects

    /// Neighbouring colour effects share one pass.
    fn colors(&self, from: usize, to: usize, input: Picture, at: f64) -> Picture {
        let input = unflip(input);
        let margin = self.margins[..from].iter().sum();
        let list: Vec<(&str, EffectContext)> = self.effects[from..to]
            .iter()
            .filter_map(|e| Some((e.kind.as_str(), self.context(registry::effect(&e.kind)?, &e.params, at, margin, &|_| None, None))))
            .collect();
        let opaque = input.opaque && self.effects[from..to].iter().all(|e| still::keeps_opaque(&e.kind));
        let owned = Arc::try_unwrap(input.frame).unwrap_or_else(|f| (*f).clone());
        Picture { frame: Arc::new(effects::apply_all(&list, owned)), opaque, ink: None, ..input }
    }

    fn context<'b>(
        &'b self,
        def: &'static Def,
        params: &'b ParamMap,
        at: f64,
        margin: usize,
        other: &'b (dyn Fn(f64) -> Option<Arc<Frame>> + Sync),
        backdrop: Option<&'b Frame>,
    ) -> EffectContext<'b> {
        let env = self.env;
        EffectContext {
            params: Params::new(def, params, at, env.fps),
            scale: self.density as f32,
            seconds: (at + self.clip.before() as f64) / env.fps,
            frame: at,
            fps: env.fps,
            seed: self.seed(),
            hdr: env.math.hdr,
            draft: env.draft,
            margin,
            sources: &*env.renderer.sources,
            media: self.media_at(at),
            other,
            backdrop,
        }
    }

    /// Blur of a layer that the camera is not focused on. It spreads past the edges.
    fn defocus(&self, p: Picture) -> Picture {
        let kind = if self.env.draft { "gaussian_blur" } else { "lens_blur" };
        let Some(def) = registry::effect(kind) else { return p };
        let mut params = ParamMap::new();
        params.insert("radius".into(), self.focus.into());
        let p = pad(p, self.focus_margin());
        let frame = Arc::try_unwrap(p.frame).unwrap_or_else(|f| (*f).clone());
        // The border counts as part of the picture here, so no margin is given.
        let frame = effects::apply(kind, frame, &self.context(def, &params, self.at, 0, &|_| None, None));
        Picture { frame: Arc::new(frame), opaque: false, ink: None, ..p }
    }

    fn effect(&self, i: usize, input: Picture, at: f64, level: u32) -> Picture {
        let e = &self.effects[i];
        let Some(def) = registry::effect(&e.kind) else { return input };
        let input = pad(input, self.margins[i]);
        let margin = self.margins[..=i].iter().sum();
        let other = |f: f64| -> Option<Arc<Frame>> {
            if level >= TIME_DEPTH || f < 0.0 || f >= self.clip.duration as f64 {
                return None;
            }
            let mut p = self.stack(f, i, level + 1);
            if self.cut_before == Some(i) {
                p = self.cut_picture(p, f);
            }
            Some(pad(p, self.margins[i]).frame)
        };
        let masks: Vec<&Mask> = self.clip.masks.iter().filter(|m| m.enabled && e.masks.contains(&m.id)).collect();
        let grid = grid_of(&input);
        let opaque = input.opaque && still::keeps_opaque(&e.kind);
        let frame = self.apply(
            &e.kind,
            def,
            &e.params,
            input.frame,
            at,
            margin,
            &other,
            (!masks.is_empty()).then_some(&|| self.masks(&masks, at, &grid, false).map(|p| self.on_canvas(p))),
        );
        Picture { frame, opaque, ink: None, ..input }
    }

    /// The picture of an adjustment clip is the canvas itself, so masks drawn on the clip have to go where the clip is.
    fn on_canvas(&self, p: Plane) -> Plane {
        if !matches!(self.source, Source::Below { .. }) || self.map == self.env.to_canvas() {
            return p;
        }
        let Some(back) = self.map.invert().map(|m| self.env.to_canvas().after(&m)) else { return p };
        let (w, h) = (p.w as i64, p.h as i64);
        Plane::from_rows(p.w, p.h, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let Some(q) = back.apply(x as f64 + 0.5, y as f64 + 0.5) else { continue };
                let (u, v) = (q[0] - 0.5, q[1] - 0.5);
                let (i, j) = (u.floor() as i64, v.floor() as i64);
                let (fu, fv) = ((u - u.floor()) as f32, (v - v.floor()) as f32);
                let at = |i: i64, j: i64| if (0..w).contains(&i) && (0..h).contains(&j) { p.v[j as usize * p.w + i as usize] } else { 0.0 };
                *o = (at(i, j) * (1.0 - fu) + at(i + 1, j) * fu) * (1.0 - fv) + (at(i, j + 1) * (1.0 - fu) + at(i + 1, j + 1) * fu) * fv;
            }
        })
    }

    /// Runs one effect on a picture, limited by a mask.
    #[allow(clippy::too_many_arguments)]
    fn apply(
        &self,
        kind: &str,
        def: &'static Def,
        params: &ParamMap,
        input: Arc<Frame>,
        at: f64,
        margin: usize,
        other: &(dyn Fn(f64) -> Option<Arc<Frame>> + Sync),
        mask: Option<&dyn Fn() -> Option<Plane>>,
    ) -> Arc<Frame> {
        let size = input.size();
        let backdrop = match &self.source {
            Source::Below { .. } => Some(input.clone()),
            _ => None,
        };
        let cx = self.context(def, params, at, margin, other, backdrop.as_deref());
        let mask = mask.and_then(|m| m());
        let before = mask.is_some().then(|| input.clone());
        let owned = Arc::try_unwrap(input).unwrap_or_else(|f| (*f).clone());
        let mut out = effects::apply(kind, owned, &cx);
        if out.size() != size {
            out = draw::resample(&out, size.0, size.1, false, false);
        }
        if let (Some(b), Some(m)) = (before, mask) {
            out.rows_mut().for_each(|(y, row)| {
                for ((o, b), m) in row.iter_mut().zip(b.row(y)).zip(m.row(y)) {
                    for c in 0..4 {
                        o[c] = b[c] + (o[c] - b[c]) * m;
                    }
                }
            });
        }
        Arc::new(out)
    }

    // Masks

    fn cut_picture(&self, p: Picture, at: f64) -> Picture {
        self.crop_picture(self.mask_picture(p, at))
    }

    /// Draws the crop and round corners into the picture itself.
    pub fn crop_picture(&self, p: Picture) -> Picture {
        let cut = self.cut();
        let [l, t, r, b] = p.pixels(cut.rect);
        let (w, h) = p.frame.size();
        let whole = |v: f64, n: f64| (v - n).abs() < 0.02;
        if cut.radius <= 0.0 && whole(l, 0.0) && whole(t, 0.0) && whole(r, w as f64) && whole(b, h as f64) {
            return p;
        }
        let shape = draw::outline(&p, cut);
        let mut f = Arc::try_unwrap(p.frame).unwrap_or_else(|f| (*f).clone());
        f.rows_mut().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let c = shape(x, y);
                if c < 1.0 {
                    *o = o.map(|v| v * c);
                }
            }
        });
        Picture { frame: Arc::new(f), opaque: false, ink: None, ..p }
    }

    /// Applies the layer masks to a picture, except clip mattes that go on the canvas.
    pub fn masked(&self, p: Picture, at: f64) -> Picture {
        if self.matte_is_late() { p } else { self.mask_picture(p, at) }
    }

    fn mask_picture(&self, p: Picture, at: f64) -> Picture {
        let masks = self.cutting_masks();
        if masks.is_empty() {
            return p;
        }
        let p = unflip(p);
        let Some(m) = self.masks(&masks, at, &grid_of(&p), false) else { return p };
        let mut f = Arc::try_unwrap(p.frame).unwrap_or_else(|f| (*f).clone());
        multiply(&mut f, &m);
        Picture { frame: Arc::new(f), opaque: false, ink: None, ..p }
    }

    /// Joins masks into one plane. None when none of them can be drawn yet.
    fn masks(&self, list: &[&Mask], at: f64, grid: &Grid, on_canvas: bool) -> Option<Plane> {
        let mut planes = vec![];
        for m in list {
            let get = |k: &str| MASK.value(&m.params, k, at, self.env.fps);
            let look = Look {
                center: get("center").point(),
                size: get("size").point(),
                rotation: get("rotation").num(),
                feather: get("feather").num(),
                expand: get("expand").num(),
                opacity: (get("opacity").num() / 100.0).clamp(0.0, 1.0) as f32,
                roundness: get("roundness").num(),
            };
            let density = (grid.density[0] * grid.density[1]).abs().sqrt();
            let plane = match &m.shape {
                MaskShape::Rectangle => Some(self.shape_plane(&Outline::Rectangle, &look, grid)),
                MaskShape::Ellipse => Some(self.shape_plane(&Outline::Ellipse, &look, grid)),
                MaskShape::Path { points, .. } => Some(self.shape_plane(&Outline::Path(points), &look, grid)),
                MaskShape::Matte { clip, luma } => self.matte_plane(*clip, *luma, at, grid, on_canvas).map(|p| Arc::new(mask::refine(p, &look, density))),
                MaskShape::Subject => self.subject_plane(at, grid).map(|p| Arc::new(mask::refine(p, &look, density))),
            };
            if let Some(p) = plane {
                planes.push((m.mode, m.invert, look.opacity, p));
            }
        }
        mask::combine(planes)
    }

    fn shape_plane(&self, outline: &Outline, look: &Look, grid: &Grid) -> Arc<Plane> {
        let mut key = Key::new("mask");
        key.nums(&look.center).nums(&look.size).nums(&[look.rotation, look.feather, look.expand, look.roundness]);
        key.nums(&self.size).add(grid.size).nums(&grid.origin).nums(&grid.density);
        match outline {
            Outline::Rectangle => key.add(0u8),
            Outline::Ellipse => key.add(1u8),
            Outline::Path(p) => {
                p.iter().for_each(|p| _ = key.nums(p));
                key.add(2u8)
            }
        };
        let key = key.done();
        let cache = &self.env.renderer.cache;
        cache.get(key).unwrap_or_else(|| {
            let p = Arc::new(mask::shape(outline, look, self.size, grid));
            cache.put(key, p.clone(), p.v.len() * 4 + 256);
            p
        })
    }

    /// Another clip, drawn where it sits in the sequence, as a mask on this layer.
    fn matte_plane(&self, clip: Id, luma: bool, at: f64, grid: &Grid, on_canvas: bool) -> Option<Plane> {
        let f = self.env.matte(clip, self.clip.start + at.floor() as i64)?;
        let read = move |p: Px| if luma { vv_frame::luma([p[0], p[1], p[2]]).clamp(0.0, 1.0) } else { p[3] };
        let (w, h) = grid.size;
        if on_canvas {
            return Some(Plane::from_rows(w, h, |y, row| row.iter_mut().zip(f.row(y)).for_each(|(o, p)| *o = read(*p))));
        }
        let m = self.map.after(&Map::place(1.0 / grid.density[0], 1.0 / grid.density[1], grid.origin[0], grid.origin[1]));
        Some(Plane::from_rows(w, h, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                *o = m.apply(x as f64 + 0.5, y as f64 + 0.5).map_or(0.0, |p| read(f.sample_inside(p[0] as f32, p[1] as f32)));
            }
        }))
    }

    fn subject_plane(&self, at: f64, grid: &Grid) -> Option<Plane> {
        let (item, seconds) = self.media_at(at)?;
        let max = ((self.size[0] * grid.density[0]).round().max(1.0) as usize, (self.size[1] * grid.density[1]).round().max(1.0) as usize);
        let f = self.env.renderer.sources.subject(item, seconds, max)?;
        let (w, h) = grid.size;
        let k = [f.width() as f64 / self.size[0], f.height() as f64 / self.size[1]];
        let flip = self.shape.flip;
        Some(Plane::from_rows(w, h, |y, row| {
            let ly = (grid.origin[1] + (y as f64 + 0.5) / grid.density[1]) * if flip[1] { -1.0 } else { 1.0 };
            for (x, o) in row.iter_mut().enumerate() {
                let lx = (grid.origin[0] + (x as f64 + 0.5) / grid.density[0]) * if flip[0] { -1.0 } else { 1.0 };
                *o = f.sample(((lx + self.size[0] / 2.0) * k[0]) as f32, ((ly + self.size[1] / 2.0) * k[1]) as f32)[3];
            }
        }))
    }

    // Node graph

    fn graph(&self, g: &Graph, output: Id, at: f64, level: u32) -> Picture {
        let mut base = self.content(at);
        if self.cut_before == Some(0) {
            base = self.cut_picture(base, at);
        }
        let base = pad(unflip(base), self.margins[0]);
        let mut done = HashMap::new();
        let frame = self.node(g, output, at, level, &base, &mut done, 0);
        Picture { frame, opaque: false, ink: None, ..base }
    }

    #[allow(clippy::too_many_arguments)]
    fn node(&self, g: &Graph, id: Id, at: f64, level: u32, base: &Picture, done: &mut HashMap<Id, Arc<Frame>>, depth: u32) -> Arc<Frame> {
        if let Some(f) = done.get(&id) {
            return f.clone();
        }
        let (w, h) = base.frame.size();
        let empty = || Arc::new(Frame::new(w, h));
        let Some(n) = g.nodes.iter().find(|n| n.id == id).filter(|_| depth < 256) else { return empty() };
        let input =
            |i: usize, done: &mut HashMap<Id, Arc<Frame>>| n.inputs.get(i).copied().flatten().map(|id| self.node(g, id, at, level, base, done, depth + 1));
        let get = |k: &str| n.params.get(k).map(|p| p.at(at, self.env.fps));
        let out = match &n.kind {
            NodeKind::Source => base.frame.clone(),
            NodeKind::Backdrop => match (&self.source, self.below) {
                (Source::Below { frame, .. }, _) => frame.clone(),
                (_, Some(b)) => Arc::new(self.backdrop(b, base)),
                _ => empty(),
            },
            NodeKind::Effect(kind) => {
                let source = n.inputs.first().copied().flatten();
                match (registry::effect(kind), source) {
                    (Some(_), Some(from)) if kind == "posterize_time" => {
                        let held = self.hold(&n.params, at);
                        if held == at { self.node(g, from, at, level, base, done, depth + 1) } else { self.graph(g, from, held, level).frame }
                    }
                    (Some(def), Some(from)) if !(self.env.draft && effects::needs_time(kind)) => {
                        let f = self.node(g, from, at, level, base, done, depth + 1);
                        let other = |f: f64| (level < TIME_DEPTH && f >= 0.0 && f < self.clip.duration as f64).then(|| self.graph(g, from, f, level + 1).frame);
                        self.apply(kind, def, &n.params, f, at, self.margins[0], &other, None)
                    }
                    (_, Some(from)) => self.node(g, from, at, level, base, done, depth + 1),
                    _ => empty(),
                }
            }
            NodeKind::Generator(kind) => match registry::generator(kind) {
                Some(def) => {
                    let m = self.margins[0];
                    let cx = self.generator(def, &n.params, &[], at, self.density);
                    let f = generators::draw(kind, w - 2 * m, h - 2 * m, &cx);
                    pad(Picture { frame: Arc::new(f), opaque: false, ink: None, ..base.clone() }, m).frame
                }
                None => empty(),
            },
            NodeKind::Merge => {
                let bottom = input(0, done).unwrap_or_else(empty);
                match input(1, done) {
                    None => bottom,
                    Some(top) => {
                        let mode = get("mode").map(|v| v.text()).unwrap_or_default();
                        let mode = Blend::ALL.into_iter().find(|b| b.key() == mode).unwrap_or_default();
                        let mix = get("mix").map_or(100.0, |v| v.num()) as f32 / 100.0;
                        let top = match input(2, done) {
                            Some(m) => {
                                let mut t = (*top).clone();
                                t.rows_mut().for_each(|(y, row)| row.iter_mut().zip(m.row(y)).for_each(|(p, m)| *p = p.map(|v| v * m[3])));
                                Arc::new(t)
                            }
                            None => top,
                        };
                        let mut out = (*bottom).clone();
                        blend::layer_with(mode, &mut out, &top, mix, self.env.math);
                        Arc::new(out)
                    }
                }
            }
            NodeKind::Matte => {
                let Some(f) = input(0, done) else { return empty() };
                let channel = get("channel").map(|v| v.text()).unwrap_or_default();
                let invert = get("invert").is_some_and(|v| v.bool());
                let mut out = (*f).clone();
                out.map(|p| {
                    let v = match channel.as_str() {
                        "luma" => vv_frame::luma([p[0], p[1], p[2]]),
                        "red" => p[0],
                        "green" => p[1],
                        "blue" => p[2],
                        _ => p[3],
                    };
                    let v = v.clamp(0.0, 1.0);
                    [if invert { 1.0 - v } else { v }; 4]
                });
                Arc::new(out)
            }
        };
        done.insert(id, out.clone());
        out
    }

    /// What is below the clip, seen through the clip's own place.
    fn backdrop(&self, below: &Frame, base: &Picture) -> Frame {
        let m = self.map.after(&base.to_layer());
        let (w, h) = base.frame.size();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
        let shift = m.0[0][0] == 1.0 && m.0[1][1] == 1.0 || near(m.0[0][0] * w as f64, w as f64) && near(m.0[1][1] * h as f64, h as f64);
        if below.size() == (w, h)
            && shift
            && near(m.0[0][2], 0.0)
            && near(m.0[1][2], 0.0)
            && near(m.0[0][1] * h as f64, 0.0)
            && near(m.0[1][0] * w as f64, 0.0)
            && m.is_flat(w.max(h) as f64)
        {
            return below.clone();
        }
        Frame::from_fn(w, h, |x, y| m.apply(x as f64 + 0.5, y as f64 + 0.5).map_or([0.0; 4], |p| below.sample_inside(p[0] as f32, p[1] as f32)))
    }

    /// Settings of the clip's content, with the caption track's style underneath.
    pub fn content_params(&self) -> &ParamMap {
        &self.params
    }

    pub fn effects(&self) -> &[Cow<'a, Effect>] {
        &self.effects
    }

    pub fn density(&self) -> f64 {
        self.density
    }

    pub fn canvas_size(&self) -> [f64; 2] {
        self.canvas
    }

    /// The box the content fills in layer units, for handles.
    pub fn content_box(&self) -> [f64; 4] {
        let c = self.cut().rect;
        let Source::Generator { kind, words } = &self.source else { return c };
        let Some(def) = registry::generator(kind) else { return c };
        let cx = self.generator(def, &self.params, words, self.drawn_frame(kind, self.at), 1.0);
        let full = [-self.size[0] / 2.0, -self.size[1] / 2.0, self.size[0] / 2.0, self.size[1] / 2.0];
        match generators::bounds(kind, &cx, self.size[0], self.size[1]) {
            Some([x, y, w, h]) if self.shape.crop == [0.0; 4] => [x, y, x + w, y + h],
            Some([x, y, w, h]) => {
                let r = [x.max(c[0]), y.max(c[1]), (x + w).min(c[2]), (y + h).min(c[3])];
                if r[2] > r[0] && r[3] > r[1] { r } else { c }
            }
            None if self.shape.crop == [0.0; 4] => full,
            None => c,
        }
    }
}

impl Picture {
    fn unflipped(self) -> Picture {
        Picture { flip: [false; 2], ..self }
    }
}

/// Multiplies a picture by a plane of the same size.
pub fn multiply(f: &mut Frame, m: &Plane) {
    f.rows_mut().for_each(|(y, row)| {
        for (o, k) in row.iter_mut().zip(m.row(y)) {
            for v in o {
                *v *= k;
            }
        }
    });
}

fn grid_of(p: &Picture) -> Grid {
    Grid { size: p.frame.size(), origin: p.origin, density: p.density }
}

fn average(list: &[Arc<Frame>]) -> Option<Arc<Frame>> {
    let first = list.first()?;
    let same: Vec<&Arc<Frame>> = list.iter().filter(|f| f.size() == first.size()).collect();
    let k = 1.0 / same.len() as f32;
    let mut out = Frame::raw(first.width(), first.height());
    out.rows_mut().for_each(|(y, row)| {
        row.fill([0.0; 4]);
        for f in &same {
            for (o, p) in row.iter_mut().zip(f.row(y)) {
                for c in 0..4 {
                    o[c] += p[c] * k;
                }
            }
        }
    });
    Some(Arc::new(out))
}

/// Does the mirroring that was left for later.
pub fn unflip(p: Picture) -> Picture {
    let [fx, fy] = p.flip;
    if !fx && !fy {
        return p;
    }
    let src = p.frame.clone();
    let mut f = Frame::raw(src.width(), src.height());
    f.rows_mut().for_each(|(y, row)| {
        let from = src.row(if fy { src.height() - 1 - y } else { y });
        if fx {
            row.iter_mut().zip(from.iter().rev()).for_each(|(o, s)| *o = *s);
        } else {
            row.copy_from_slice(from);
        }
    });
    Picture { frame: Arc::new(f), flip: [false; 2], ink: None, ..p }
}

/// Adds an empty border.
fn pad(p: Picture, m: usize) -> Picture {
    if m == 0 {
        return p;
    }
    let p = unflip(p);
    let (w, h) = p.frame.size();
    let mut f = Frame::raw(w + 2 * m, h + 2 * m);
    f.rows_mut().for_each(|(y, row)| {
        if y < m || y >= h + m {
            row.fill([0.0; 4]);
        } else {
            row[..m].fill([0.0; 4]);
            row[m..m + w].copy_from_slice(p.frame.row(y - m));
            row[m + w..].fill([0.0; 4]);
        }
    });
    let origin = std::array::from_fn(|i| p.origin[i] - m as f64 / p.density[i]);
    Picture { frame: Arc::new(f), origin, opaque: false, ink: None, ..p }
}
