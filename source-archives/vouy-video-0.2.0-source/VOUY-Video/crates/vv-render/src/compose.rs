//! Builds a frame: looks up the clips at a moment, places them and stacks them.

mod cache;
mod draw;
mod geom;
mod layer;
mod mask;
mod still;

use crate::blend::{self, Math};
use crate::transitions::{self, TransitionContext};
use crate::{Params, Sources};
use cache::Cache;
use draw::{Canvas, Cut, Draw, Picture};
use geom::Map;
use layer::{Layer, Placed, Source};
use rayon::prelude::*;
use std::sync::Arc;
use vv_core::registry;
use vv_core::{Blend, Clip, ColorMode, Content, Id, MediaKind, Project, Sequence, Track, TrackKind, Transition};
use vv_frame::{Frame, Px};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Output pixels per sequence pixel. 1.0 is full size.
    pub scale: f32,
    /// Skip costly work such as motion blur and optical flow while scrubbing or playing.
    pub draft: bool,
    /// Leave empty areas transparent instead of filling the background colour.
    pub transparent: bool,
    /// Turn HDR sequences into SDR for a normal screen.
    pub sdr_preview: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { scale: 1.0, draft: false, transparent: false, sdr_preview: false }
    }
}

/// A clip's outline on screen, in sequence pixels from the centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipBox {
    /// Top left, top right, bottom right, bottom left.
    pub corners: [[f64; 2]; 4],
    pub anchor: [f64; 2],
    /// Size of the layer before the transform, in sequence pixels.
    pub size: [f64; 2],
}

/// Draws frames. One renderer can serve several threads.
pub struct Renderer {
    sources: Arc<dyn Sources>,
    cache: Cache,
}

impl Renderer {
    pub fn new(sources: Arc<dyn Sources>) -> Self {
        Renderer::with_memory(sources, cache::LIMIT)
    }

    /// `bytes` is the most memory that finished layers may keep. One 4K layer needs 133 MB.
    pub fn with_memory(sources: Arc<dyn Sources>, bytes: usize) -> Self {
        Renderer { sources, cache: Cache::new(bytes) }
    }

    /// One frame of a sequence. Never fails: missing media shows a plain card that says so.
    pub fn render(&self, project: &Project, sequence: Id, frame: i64, options: Options) -> Frame {
        let Some(s) = project.sequence(sequence) else {
            let k = options.scale as f64;
            return Frame::filled((1920.0 * k).round() as usize, (1080.0 * k).round() as usize, [0.0, 0.0, 0.0, if options.transparent { 0.0 } else { 1.0 }]);
        };
        let env = Env::new(self, project, s, options);
        let mut f = env.tracks(frame, usize::MAX).into_frame();
        if options.sdr_preview && env.mode != ColorMode::Rec709 {
            blend::hdr_to_sdr(&mut f);
        }
        f
    }

    /// One clip alone, after its effects and before its transform. For thumbnails and the node editor.
    pub fn render_clip(&self, project: &Project, clip: Id, frame: i64, options: Options) -> Option<Frame> {
        let (s, t, c) = project.find_clip(clip)?;
        let env = Env::new(self, project, s, options);
        if !env.has_picture(c) {
            return None;
        }
        let frame = frame.clamp(c.start, (c.end() - 1).max(c.start));
        let order = env.order.iter().position(|o| o.id == t.id).unwrap_or(0);
        let placed = Placed { on_sequence: Map::IDENTITY, on_canvas: env.to_canvas(), three_d: false, moving: false, depth: 0.0, plane: Default::default(), blur: 0.0 };
        let below = (matches!(c.content, Content::Adjustment) || c.graph.is_some()).then(|| Arc::new(env.tracks(frame, order).into_frame()));
        let source = match (&c.content, &below) {
            (Content::Adjustment, Some(b)) => Source::Below { frame: b.clone(), order },
            _ => Source::of(&env, c),
        };
        let l = Layer::new(&env, c, Some(&t.style), source, (frame - c.start) as f64, &placed, below.as_deref());
        let mut p = layer::unflip((*l.picture()).clone());
        if l.late_cut().is_some() {
            p = l.crop_picture(p);
        }
        if let Some(m) = l.canvas_matte() {
            let mut f = Canvas::new(env.out, [0.0; 4]);
            let maps = [placed.on_canvas];
            draw::draw(
                &mut f,
                &Draw {
                    picture: &p,
                    cut: None,
                    maps: &maps,
                    snap: true,
                    opacity: 1.0,
                    blend: Blend::Normal,
                    math: env.math,
                    matte: Some(&m),
                    draft: env.draft,
                },
            );
            p.frame = Arc::new(f.into_frame());
            p.origin = [-env.size[0] / 2.0, -env.size[1] / 2.0];
            p.density = env.scale;
        }
        // Leave out the border that shadows and glows were given.
        let [x0, y0, x1, y1] = p.pixels([-l.size[0] / 2.0, -l.size[1] / 2.0, l.size[0] / 2.0, l.size[1] / 2.0]).map(|v| v.round() as i64);
        let (w, h) = ((x1 - x0).max(1) as usize, (y1 - y0).max(1) as usize);
        let mut f = if (x0, y0) == (0, 0) && (w, h) == p.frame.size() {
            Arc::try_unwrap(p.frame).unwrap_or_else(|f| (*f).clone())
        } else {
            Frame::from_fn(w, h, |x, y| p.frame.inside(x0 + x as i64, y0 + y as i64))
        };
        if options.sdr_preview && env.mode != ColorMode::Rec709 {
            blend::hdr_to_sdr(&mut f);
        }
        Some(f)
    }

    /// Where a clip is drawn at a sequence frame, for handles over the preview.
    pub fn clip_box(&self, project: &Project, clip: Id, frame: i64) -> Option<ClipBox> {
        let (s, t, c) = project.find_clip(clip)?;
        if !c.contains(frame) || matches!(c.content, Content::Camera) || t.kind == TrackKind::Audio {
            return None;
        }
        let env = Env::new(self, project, s, Options::default());
        let order = env.order.iter().position(|o| o.id == t.id).unwrap_or(0);
        let at = (frame - c.start) as f64;
        let placed = env.place(order, c, frame as f64);
        let r = if matches!(c.content, Content::Null) {
            [-50.0, -50.0, 50.0, 50.0]
        } else {
            Layer::new(&env, c, Some(&t.style), Source::of(&env, c), at, &placed, None).content_box()
        };
        let m = &placed.on_sequence;
        let corner = |x: f64, y: f64| m.apply(x, y);
        let anchor = registry::TRANSFORM.value(&c.transform, "anchor", at, env.fps).point();
        Some(ClipBox {
            corners: [corner(r[0], r[1])?, corner(r[2], r[1])?, corner(r[2], r[3])?, corner(r[0], r[3])?],
            anchor: m.apply(anchor[0], anchor[1])?,
            size: [r[2] - r[0], r[3] - r[1]],
        })
    }

    /// Where a point of the picture, in sequence pixels from the centre, lies on the layer of a clip: parts of its width and
    /// height from the top left, as masks and crops count them. Below 0 or above 1 is outside the layer.
    pub fn on_layer(&self, project: &Project, clip: Id, frame: i64, point: [f64; 2]) -> Option<[f64; 2]> {
        let (s, t, c) = project.find_clip(clip)?;
        if !c.contains(frame) || matches!(c.content, Content::Camera | Content::Null) || t.kind == TrackKind::Audio {
            return None;
        }
        let env = Env::new(self, project, s, Options::default());
        let order = env.order.iter().position(|o| o.id == t.id).unwrap_or(0);
        let placed = env.place(order, c, frame as f64);
        let size = Layer::new(&env, c, Some(&t.style), Source::of(&env, c), (frame - c.start) as f64, &placed, None).size;
        let [x, y, w] = placed.on_sequence.invert()?.raw(point[0], point[1]);
        (w.abs() > 1e-9).then(|| [x / w / size[0] + 0.5, y / w / size[1] + 0.5])
    }

    /// The topmost clip under a point, in sequence pixels from the centre.
    pub fn clip_at(&self, project: &Project, sequence: Id, frame: i64, point: [f64; 2]) -> Option<Id> {
        self.hits(project, sequence, frame, point, 1).first().copied()
    }

    /// Every clip under a point, topmost first. Adjustment clips are left out, because they cover everything.
    /// Text counts inside its whole box, pictures and shapes where they are visible.
    pub fn clips_at(&self, project: &Project, sequence: Id, frame: i64, point: [f64; 2]) -> Vec<Id> {
        self.hits(project, sequence, frame, point, usize::MAX)
    }

    fn hits(&self, project: &Project, sequence: Id, frame: i64, point: [f64; 2], limit: usize) -> Vec<Id> {
        let Some(s) = project.sequence(sequence) else { return vec![] };
        // A small picture is enough to tell holes from content.
        let scale = (480.0 / s.settings.width.max(s.settings.height).max(1) as f32).min(1.0);
        let env = Env::new(self, project, s, Options { scale, draft: true, ..Default::default() });
        let mut out = vec![];
        for item in env.sorted(env.items(frame, usize::MAX), frame).into_iter().rev() {
            let clips: Vec<&Clip> = match item.show {
                Show::Clip(c) => vec![c],
                Show::Transition(_, _, l, r) => [r, l].into_iter().flatten().collect(),
            };
            for c in clips {
                if env.touches(item.order, item.track, c, frame, point) {
                    out.push(c.id);
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// Forgets cached pictures.
    pub fn clear(&self) {
        self.cache.clear();
    }
}

/// What a track shows at a frame.
enum Show<'a> {
    Clip(&'a Clip),
    /// The transition, how far it is, and the clips on its left and right.
    Transition(&'a Transition, f64, Option<&'a Clip>, Option<&'a Clip>),
}

struct Item<'a> {
    order: usize,
    track: &'a Track,
    show: Show<'a>,
}

/// Everything that stays the same while one frame is drawn.
pub(crate) struct Env<'a> {
    renderer: &'a Renderer,
    project: &'a Project,
    seq: &'a Sequence,
    fps: f64,
    /// Sequence size in its own pixels.
    size: [f64; 2],
    /// Canvas pixels per sequence pixel.
    scale: [f64; 2],
    out: (usize, usize),
    mode: ColorMode,
    math: Math,
    draft: bool,
    ground: Px,
    /// Drawn tracks from bottom to top: pictures, then captions.
    order: Vec<&'a Arc<Track>>,
    /// Sequences this one is nested in.
    path: Vec<Id>,
    /// Clips whose mattes are being drawn right now.
    mattes: Vec<Id>,
}

impl<'a> Env<'a> {
    fn new(renderer: &'a Renderer, project: &'a Project, seq: &'a Sequence, o: Options) -> Env<'a> {
        let s = &seq.settings;
        let ground = if o.transparent { [0.0; 4] } else { ground(&s.background, s.color) };
        Env::with(renderer, project, seq, o.scale as f64, s.color, o.draft, ground)
    }

    fn with(renderer: &'a Renderer, project: &'a Project, seq: &'a Sequence, scale: f64, mode: ColorMode, draft: bool, ground: Px) -> Env<'a> {
        let s = &seq.settings;
        let size = [s.width.max(1) as f64, s.height.max(1) as f64];
        let scale = if scale.is_finite() { scale.clamp(1e-3, 16.0) } else { 1.0 };
        let out = ((size[0] * scale).round().max(1.0) as usize, (size[1] * scale).round().max(1.0) as usize);
        let (pictures, captions): (Vec<_>, Vec<_>) = seq.visible_tracks().partition(|t| t.kind == TrackKind::Video);
        Env {
            renderer,
            project,
            seq,
            fps: s.rate.fps(),
            size,
            scale: [out.0 as f64 / size[0], out.1 as f64 / size[1]],
            out,
            mode,
            math: Math { linear: s.linear_blending, hdr: mode != ColorMode::Rec709 },
            draft,
            ground,
            order: pictures.into_iter().chain(captions).collect(),
            path: vec![],
            mattes: vec![],
        }
    }

    /// The same settings for a sequence nested in this one. Its empty areas stay clear.
    fn inside<'b>(&'b self, s: &'b Sequence, scale: f64) -> Env<'b> {
        let mut path = self.path.clone();
        path.push(self.seq.id);
        Env { path, mattes: vec![], ..Env::with(self.renderer, self.project, s, scale, self.mode, self.draft, [0.0; 4]) }
    }

    fn to_canvas(&self) -> Map {
        Map::place(self.scale[0], self.scale[1], self.out.0 as f64 / 2.0, self.out.1 as f64 / 2.0)
    }

    /// Where a clip lands at a sequence frame, which may lie between two frames.
    fn place(&self, order: usize, clip: &Clip, frame: f64) -> Placed {
        let w = geom::world(self.seq, clip, frame);
        let mut plane = Default::default();
        let (on_sequence, depth, blur, moving) = if w.three_d {
            let camera =
                self.order.iter().skip(order + 1).find_map(|t| t.clip_at(frame.floor() as i64).filter(|c| c.enabled && matches!(c.content, Content::Camera)));
            let camera = geom::camera(self.seq, camera.map(|c| &**c), frame);
            let anchor = registry::TRANSFORM.value(&clip.transform, "anchor", frame - clip.start as f64, self.fps).point();
            let depth = camera.depth(w.matrix.apply([anchor[0], anchor[1], 0.0]));
            plane = camera.plane(&w.matrix);
            (camera.view(&w.matrix), depth, camera.blur(depth), w.moving || camera.moving)
        } else {
            (w.matrix.front(), 0.0, 0.0, w.moving)
        };
        Placed { on_canvas: self.to_canvas().after(&on_sequence), on_sequence, three_d: w.three_d, moving, depth, plane, blur }
    }

    fn has_picture(&self, clip: &Clip) -> bool {
        let sound = matches!(&clip.content, Content::Media { media } if self.project.media(*media).is_some_and(|m| m.kind == MediaKind::Audio));
        !sound && !geom::invisible(&clip.content)
    }

    /// What is on screen at a frame on the tracks below `upto`.
    fn items(&self, frame: i64, upto: usize) -> Vec<Item<'a>> {
        let mut out = vec![];
        for (order, track) in self.order.iter().enumerate().take(upto) {
            let track: &'a Track = track;
            let find = |id: Option<Id>| id.and_then(|id| track.clips.iter().find(|c| c.id == id)).map(|c| &**c).filter(|c| c.enabled);
            let show = match track.transition_at(frame) {
                Some((t, p)) => {
                    let (l, r) = (find(t.left), find(t.right));
                    if l.is_none() && r.is_none() {
                        continue;
                    }
                    Show::Transition(t, if t.duration <= 1 { 0.5 } else { p }, l, r)
                }
                None => match track.clip_at(frame).filter(|c| c.enabled && self.has_picture(c)) {
                    Some(c) => Show::Clip(c),
                    None => continue,
                },
            };
            out.push(Item { order, track, show });
        }
        out
    }

    /// Puts neighbouring clips with depth in order from far to near.
    fn sorted(&self, items: Vec<Item<'a>>, frame: i64) -> Vec<Item<'a>> {
        let placed = |i: &Item| match i.show {
            Show::Clip(c) if !matches!(c.content, Content::Adjustment) => Some(self.place(i.order, c, frame as f64)).filter(|p| p.three_d),
            _ => None,
        };
        let mut out = Vec::with_capacity(items.len());
        let mut group: Vec<(Placed, Item)> = vec![];
        for i in items {
            match placed(&i) {
                Some(p) => group.push((p, i)),
                None => {
                    out.extend(far_to_near(std::mem::take(&mut group)));
                    out.push(i);
                }
            }
        }
        out.extend(far_to_near(group));
        out
    }

    /// Everything on the tracks below `upto` at a frame.
    fn tracks(&self, frame: i64, upto: usize) -> Canvas {
        let mut canvas = Canvas::new(self.out, self.ground);
        let items = self.items(frame, upto);
        let first = items.iter().rposition(|i| self.hides_all(i, frame)).unwrap_or(0);
        let items = self.sorted(items.into_iter().skip(first).collect(), frame);
        for i in &items {
            match i.show {
                Show::Clip(c) => self.clip(&mut canvas, i.order, i.track, c, frame, None),
                Show::Transition(t, p, l, r) => self.transition(&mut canvas, i, t, p, l, r, frame),
            }
        }
        canvas
    }

    /// Whether nothing below this clip can be seen.
    fn hides_all(&self, i: &Item, frame: i64) -> bool {
        let Show::Clip(c) = i.show else { return false };
        if c.blend != Blend::Normal || c.graph.is_some() || c.three_d || c.motion_blur || c.masks.iter().any(|m| m.enabled && m.cuts_layer) {
            return false;
        }
        if !c.effects.iter().all(|e| !e.enabled || still::keeps_opaque(&e.kind)) {
            return false;
        }
        let at = (frame - c.start) as f64;
        let shape = geom::shape(c, at, self.fps);
        if shape.opacity < 1.0 || shape.radius > 0.0 || shape.crop != [0.0; 4] {
            return false;
        }
        let source = Source::of(self, c);
        let full = match &source {
            Source::Media { item, .. } => !item.info.has_alpha && matches!(item.kind, MediaKind::Video | MediaKind::Image),
            Source::Generator { kind: "solid", .. } => {
                registry::generator("solid").is_some_and(|d| d.value(&c.params, "color", at, self.fps).color()[3] >= 1.0)
            }
            _ => false,
        };
        if !full {
            return false;
        }
        let placed = self.place(i.order, c, frame as f64);
        let size = if matches!(source, Source::Media { .. }) { geom::fitted(shape.fit, source.natural(self), self.size) } else { self.size };
        let Some(back) = placed.on_sequence.invert().filter(|_| !placed.three_d) else { return false };
        let (w, h) = (self.size[0] / 2.0, self.size[1] / 2.0);
        // A rim of half a canvas pixel is allowed for layers that stand still, because those line up with whole pixels.
        let slack = if placed.moving { 1e-6 } else { 0.49 / self.scale[0] };
        [(-w, -h), (w, -h), (w, h), (-w, h)].iter().all(|p| {
            let q = back.raw(p.0, p.1);
            let k = back.stretch(0.0, 0.0);
            let turned = placed.on_sequence.0[0][1] != 0.0 || placed.on_sequence.0[1][0] != 0.0;
            let slack = if turned { [-k[0], -k[1]] } else { [slack * k[0], slack * k[1]] };
            q[0].abs() <= size[0] / 2.0 + slack[0] && q[1].abs() <= size[1] / 2.0 + slack[1]
        })
    }

    /// Draws one clip onto the canvas.
    fn clip(&self, canvas: &mut Canvas, order: usize, track: &Track, clip: &Clip, frame: i64, blend: Option<Blend>) {
        if !self.has_picture(clip) {
            return;
        }
        if matches!(clip.content, Content::Adjustment) {
            return self.adjust(canvas, order, clip, frame);
        }
        let at = (frame - clip.start) as f64;
        let blend = blend.unwrap_or(clip.blend);
        let opacity = geom::shape(clip, at, self.fps).opacity;
        if opacity <= 0.0 {
            return;
        }
        let placed = self.place(order, clip, frame as f64);
        // The backdrop node is the only thing that looks at the canvas while a layer is made.
        let below = clip.graph.as_ref().filter(|g| g.nodes.iter().any(|n| n.kind == vv_core::NodeKind::Backdrop)).map(|_| canvas.frame().clone());
        let l = Layer::new(self, clip, Some(&track.style), Source::of(self, clip), at, &placed, below.as_ref());
        let cut = l.cut();
        let reach = l.reach();
        let maps = self.motion(order, clip, frame, &placed, cut);
        let wide = [cut.rect[0] - reach, cut.rect[1] - reach, cut.rect[2] + reach, cut.rect[3] + reach];
        if !blend::cuts_below(blend) && !maps.iter().any(|m| self.visible(m, wide)) {
            return;
        }
        let picture = l.picture();
        let matte = l.canvas_matte();
        draw::draw(
            canvas,
            &Draw {
                picture: &picture,
                cut: l.late_cut(),
                maps: &maps,
                snap: !placed.moving,
                opacity,
                blend,
                math: self.math,
                matte: matte.as_ref(),
                draft: self.draft,
            },
        );
    }

    fn visible(&self, m: &Map, r: [f64; 4]) -> bool {
        let p = geom::project(m, r);
        let over = |c: usize, n: usize| p.iter().any(|p| p[c] > -1.0) && p.iter().any(|p| p[c] < n as f64 + 1.0);
        p.len() > 2 && over(0, self.out.0) && over(1, self.out.1)
    }

    /// The places a clip passes while the shutter is open. One place without motion blur.
    fn motion(&self, order: usize, clip: &Clip, frame: i64, placed: &Placed, cut: Cut) -> Vec<Map> {
        if !clip.motion_blur || self.draft || !placed.moving {
            return vec![placed.on_canvas];
        }
        // A 180 degree shutter is open for half a frame.
        const OPEN: f64 = 0.5;
        let place = |t: f64| self.place(order, clip, frame as f64 + (t - 0.5) * OPEN).on_canvas;
        let r = cut.rect;
        let points = [(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3])];
        let mut far = 0.0f64;
        let mut last = place(0.0);
        for t in [0.5, 1.0] {
            let next = place(t);
            for p in points {
                if let (Some(a), Some(b)) = (last.apply(p.0, p.1), next.apply(p.0, p.1)) {
                    far = far.max((b[0] - a[0]).hypot(b[1] - a[1]));
                }
            }
            last = next;
        }
        if far < 0.35 {
            return vec![placed.on_canvas];
        }
        // A moment for every 2.5 pixels of the way. A slow drift needs two.
        let n = (far * 2.0 / 2.5).ceil().clamp(2.0, 64.0) as usize;
        (0..n).map(|i| place((i as f64 + 0.5) / n as f64)).collect()
    }

    /// Runs an adjustment clip's effects on everything below it.
    fn adjust(&self, canvas: &mut Canvas, order: usize, clip: &Clip, frame: i64) {
        let at = (frame - clip.start) as f64;
        let ground = canvas.ground();
        let base = Arc::new(std::mem::replace(canvas, Canvas::new(self.out, ground)).into_frame());
        let placed = self.place(order, clip, frame as f64);
        let l = Layer::new(self, clip, None, Source::Below { frame: base.clone(), order }, at, &placed, None);
        let opacity = l.shape.opacity;
        let idle = l.effects().is_empty() && clip.graph.is_none();
        if opacity <= 0.0 || idle && clip.blend == Blend::Normal {
            *canvas = Canvas::from_frame(take(l, base), ground);
            return;
        }
        let result = l.picture();
        // Where the adjustment shows: its box and masks, placed like any other layer.
        let cut = l.cut();
        let full = cut.radius <= 0.0 && l.shape.crop == [0.0; 4] && placed.on_sequence == Map::IDENTITY;
        let masked = clip.masks.iter().any(|m| m.enabled && m.cuts_layer);
        let limit = (!full || masked).then(|| {
            let (w, h) = self.out;
            let white = Picture {
                frame: Arc::new(Frame::filled(w, h, [1.0; 4])),
                origin: [-self.size[0] / 2.0, -self.size[1] / 2.0],
                density: self.scale,
                flip: [false; 2],
                opaque: true,
                ink: None,
            };
            let matte = l.canvas_matte();
            let shape = l.masked(white, at);
            let mut c = Canvas::new(self.out, [0.0; 4]);
            let maps = [placed.on_canvas];
            draw::draw(
                &mut c,
                &Draw {
                    picture: &shape,
                    cut: Some(cut),
                    maps: &maps,
                    snap: !placed.moving,
                    opacity: 1.0,
                    blend: Blend::Normal,
                    math: Math::default(),
                    matte: matte.as_ref(),
                    draft: self.draft,
                },
            );
            c.into_frame()
        });
        let mut out = take(l, base);
        let (blend, math) = (clip.blend, self.math);
        out.rows_mut().for_each_init(Vec::new, |tmp: &mut Vec<Px>, (y, row)| {
            let top = result.frame.row(y);
            let limit = limit.as_ref().map(|l| l.row(y));
            if blend == Blend::Normal {
                // The result already contains what was below, so it takes its place.
                for (x, (o, t)) in row.iter_mut().zip(top).enumerate() {
                    let k = opacity * limit.map_or(1.0, |l| l[x][3]);
                    for c in 0..4 {
                        o[c] += (t[c] - o[c]) * k;
                    }
                }
            } else {
                tmp.clear();
                tmp.extend(top.iter().enumerate().map(|(x, t)| {
                    let k = limit.map_or(1.0, |l| l[x][3]);
                    t.map(|v| v * k)
                }));
                blend::row(blend, row, tmp, opacity, math, 0, y);
            }
        });
        *canvas = Canvas::from_frame(out, ground);
    }

    #[allow(clippy::too_many_arguments)]
    fn transition(&self, canvas: &mut Canvas, i: &Item, t: &Transition, progress: f64, left: Option<&Clip>, right: Option<&Clip>, frame: i64) {
        let Some(def) = registry::transition(&t.kind).or_else(|| registry::transition("cross_dissolve")) else { return };
        let adjusts = |c: Option<&Clip>| c.is_some_and(|c| matches!(c.content, Content::Adjustment));
        let on_canvas = adjusts(left) || adjusts(right);
        // Adjustment clips change what is below, so the two sides are whole pictures instead of layers.
        let base = on_canvas.then(|| canvas.frame().clone());
        let side = |c: Option<&Clip>| {
            let mut f = match &base {
                Some(b) => Canvas::from_frame(b.clone(), canvas.ground()),
                None => Canvas::new(self.out, [0.0; 4]),
            };
            if let Some(c) = c {
                self.clip(&mut f, i.order, i.track, c, frame, (!on_canvas).then_some(Blend::Normal));
            }
            f.into_frame()
        };
        let (from, to) = rayon::join(|| side(left), || side(right));
        let start = i.track.transition_span(t).map_or(0, |s| s.0);
        let cx = TransitionContext {
            params: Params::new(def, &t.params, (frame - start) as f64, self.fps),
            scale: self.scale[0] as f32,
            fps: self.fps,
            duration: t.duration as f64,
            seed: (t.id as u32).wrapping_mul(2_654_435_761),
            draft: self.draft,
        };
        let mixed = transitions::apply(&t.kind, &from, &to, t.ease.at(progress) as f32, &cx);
        if on_canvas {
            let ground = canvas.ground();
            *canvas = Canvas::from_frame(mixed, ground);
            return;
        }
        let blend = match (left, right) {
            (Some(l), Some(r)) if progress >= 0.5 && l.blend != r.blend => r.blend,
            (Some(c), _) | (None, Some(c)) => c.blend,
            _ => Blend::Normal,
        };
        if blend::cuts_below(blend) {
            draw::cut_below(canvas, blend, &mixed, 1.0);
        } else {
            blend::layer_with(blend, canvas.frame(), &mixed, 1.0, self.math);
        }
    }

    /// A clip drawn alone on an empty canvas, for mattes. Works for hidden tracks and disabled clips, so that a matte need not be visible.
    fn matte(&self, clip: Id, frame: i64) -> Option<Frame> {
        let (track, c) = self.seq.find_clip(clip)?;
        if self.mattes.contains(&clip) || self.mattes.len() > 8 || matches!(c.content, Content::Adjustment) || !self.has_picture(c) {
            return None;
        }
        let mut canvas = Canvas::new(self.out, [0.0; 4]);
        if c.contains(frame) {
            let mut mattes = self.mattes.clone();
            mattes.push(clip);
            let env = Env { path: self.path.clone(), mattes, order: self.order.clone(), ground: [0.0; 4], ..*self };
            let order = self.order.iter().position(|t| t.id == track.id).unwrap_or(0);
            env.clip(&mut canvas, order, track, c, frame, Some(Blend::Normal));
        }
        Some(canvas.into_frame())
    }

    fn touches(&self, order: usize, track: &Track, clip: &Clip, frame: i64, point: [f64; 2]) -> bool {
        if matches!(clip.content, Content::Adjustment) || !self.has_picture(clip) {
            return false;
        }
        let at = (frame - clip.start) as f64;
        let placed = self.place(order, clip, frame as f64);
        let Some(back) = placed.on_sequence.invert() else { return false };
        let q = back.raw(point[0], point[1]);
        let (x, y) = (q[0] / q[2], q[1] / q[2]);
        if q[2] == 0.0 || placed.on_sequence.raw(x, y)[2] < geom::NEAR {
            return false;
        }
        let l = Layer::new(self, clip, Some(&track.style), Source::of(self, clip), at, &placed, None);
        if l.shape.opacity <= 0.0 {
            return false;
        }
        let r = l.content_box();
        // Thin things are hard to hit, so allow a few pixels around them.
        let near = 6.0 / placed.on_sequence.stretch(x, y).iter().fold(1e-6, |a: f64, b| a.max(*b));
        if x < r[0] - near || x > r[2] + near || y < r[1] - near || y > r[3] + near {
            return false;
        }
        if matches!(l.source, Source::Generator { kind: "title" | "counter" | "caption", .. }) {
            return true;
        }
        let p = l.picture();
        let m = p.to_layer().invert().unwrap_or(Map::IDENTITY);
        let c = m.raw(x, y);
        let step = near * 0.7;
        let cut = l.cut().rect;
        let hit = |dx: f64, dy: f64| {
            let (lx, ly) = (x + dx, y + dy);
            if l.late_cut().is_some() && (lx < cut[0] || lx > cut[2] || ly < cut[1] || ly > cut[3]) {
                return false;
            }
            p.frame.sample_inside((c[0] + dx * m.0[0][0]) as f32, (c[1] + dy * m.0[1][1]) as f32)[3] > 0.08
        };
        hit(0.0, 0.0) || [(-step, 0.0), (step, 0.0), (0.0, -step), (0.0, step)].iter().any(|d| hit(d.0, d.1))
    }
}

/// Gets the canvas back from a layer that was made from it, without a copy when nobody else holds it.
fn take(l: Layer, base: Arc<Frame>) -> Frame {
    drop(l);
    Arc::try_unwrap(base).unwrap_or_else(|f| (*f).clone())
}

/// The background colour as a premultiplied pixel in the values of the sequence.
fn ground(text: &str, mode: ColorMode) -> Px {
    use vv_frame::color::{REC709_TO_REC2020, from_linear, mul, to_linear};
    let [r, g, b, a] = vv_core::value::parse_color(text).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let c = if mode == ColorMode::Rec709 { [r, g, b] } else { mul(&REC709_TO_REC2020, [r, g, b].map(to_linear)).map(from_linear) };
    vv_frame::premultiply(c, a)
}

/// Layers are sorted by the distance of their centres. Those that lie parallel are sorted by their planes instead: a small one in front of a
/// large one stays in front when the camera turns, although its own centre may be farther away.
fn far_to_near<T>(list: Vec<(Placed, T)>) -> impl Iterator<Item = T> {
    let mut list: Vec<(Placed, usize, T)> = list.into_iter().enumerate().map(|(at, (p, t))| (p, at, t)).collect();
    list.sort_by(|a, b| b.0.depth.total_cmp(&a.0.depth));
    let mut done = vec![false; list.len()];
    let mut order: Vec<usize> = (0..list.len()).collect();
    for i in 0..list.len() {
        if done[i] {
            continue;
        }
        let face = list[i].0.plane.0;
        let slots: Vec<usize> = (i..list.len()).filter(|k| !done[*k] && list[*k].0.plane.0.iter().zip(face).map(|(a, b)| a * b).sum::<f64>() > 0.99995).collect();
        let mut turn = slots.clone();
        // Layers in one plane keep the order of their tracks.
        turn.sort_by_key(|k| (-(list[*k].0.plane.1 * 1e4).round() as i64, list[*k].1));
        for (slot, k) in slots.iter().zip(turn) {
            done[*slot] = true;
            order[*slot] = k;
        }
    }
    let mut list: Vec<Option<T>> = list.into_iter().map(|p| Some(p.2)).collect();
    order.into_iter().filter_map(move |k| list[k].take())
}
