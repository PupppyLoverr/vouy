//! Makes layers from what was measured.

use image::RgbaImage;
use vds_doc::{
    Affine, Color, Effect, GradientStop, ImageScaleMode, LineHeight, Node, NodeId, NodeKind, Paint, PaintKind, Rect, StrokeAlign, TextAlignH, TextStyle, Vec2,
};
use vds_export::export_png;

use super::layout;
use super::measure::{Fill, Measured, RegionKind, home, span};
use super::pixels::{Bounds, Pixels, diff, parts};
use super::source::{Picture, png};
use super::trace::{Traced, trace};
use super::words::{Align, Text};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::MAX_IMAGE_BYTES;
use crate::tools::ToolError;

/// Icons and photos in one draft.
pub const MAX_PICTURES: usize = 400;
/// Space around a text while it is measured.
const PAD: f32 = 40.;

/// Words for a line that was measured.
#[derive(Clone, Debug, Default)]
pub struct Words {
    /// A point in the line, or its box.
    pub at: [f32; 2],
    pub size_of_box: Option<[f32; 2]>,
    pub text: String,
    pub font: Option<String>,
    pub size: Option<f32>,
    pub weight: Option<u16>,
    pub italic: bool,
    pub color: Option<Color>,
    pub align: Option<Align>,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub name: String,
    pub at: Option<Vec2>,
    pub words: Vec<Words>,
    /// Adds the picture itself as a hidden, locked layer.
    pub original: bool,
}

#[derive(Clone, Debug)]
pub struct Drafted {
    pub root: NodeId,
    pub areas: usize,
    pub pictures: usize,
    pub texts: Vec<NodeId>,
    /// Boxes of lines that got no words.
    pub wordless: Vec<Bounds>,
    pub notes: Vec<String>,
}

fn failed(e: ToolError) -> EditError {
    EditError::invalid(e.0)
}

fn color(c: u32) -> Color {
    let [r, g, b] = parts(c);
    Color::rgb(r as u8, g as u8, b as u8)
}

fn rect(b: &Bounds, from: (i32, i32)) -> Rect {
    Rect::new((b.x0 - from.0) as f32, (b.y0 - from.1) as f32, b.w() as f32, b.h() as f32)
}

pub fn paint(fill: &Fill) -> impl Fn(&Bounds) -> Paint + '_ {
    move |b| match fill {
        Fill::Radial { center, radius, stops } => {
            let (w, h) = (b.w() as f32, b.h() as f32);
            let at = Vec2::new(center.0, center.1);
            let handles = [at, Vec2::new(center.0 + radius.0 / w, center.1), Vec2::new(center.0, center.1 + radius.1 / h)];
            let stops = stops.iter().map(|(pos, c)| GradientStop { pos: *pos, color: color(*c) }).collect();
            Paint { kind: PaintKind::RadialGradient { handles, stops }, ..Paint::solid(Color::BLACK) }
        }
        Fill::Solid(c) => Paint::solid(color(*c)),
        Fill::Linear { angle, stops } => {
            let (dx, dy) = (angle.to_radians().cos(), angle.to_radians().sin());
            let (lo, hi) = span(b, dx, dy);
            let (w, h) = (b.w() as f32, b.h() as f32);
            let (cx, cy) = (b.x0 as f32 + w / 2., b.y0 as f32 + h / 2.);
            let reach = (hi - lo) / 2.;
            let place = |x: f32, y: f32| Vec2::new((x - b.x0 as f32) / w, (y - b.y0 as f32) / h);
            let start = place(cx - dx * reach, cy - dy * reach);
            let handles = [start, place(cx + dx * reach, cy + dy * reach), place(cx - dx * reach - dy * reach, cy - dy * reach + dx * reach)];
            let stops = stops.iter().map(|(pos, c)| GradientStop { pos: *pos, color: color(*c) }).collect();
            Paint { kind: PaintKind::LinearGradient { handles, stops }, ..Paint::solid(Color::BLACK) }
        }
    }
}

fn picture_paint(image_ref: String) -> Paint {
    Paint { kind: PaintKind::Image { image_ref, scale_mode: ImageScaleMode::Fill, props: Default::default() }, ..Paint::solid(Color::WHITE) }
}

/// A part of the picture. With a radius the corners take the colours beside them, so that the layer can be round itself.
pub fn crop(image: &RgbaImage, b: &Bounds, radius: f32) -> Result<Vec<u8>, ToolError> {
    let inside = b.x0 >= 0 && b.y0 >= 0 && b.x1 > b.x0 && b.y1 > b.y0 && b.x1 <= image.width() as i32 && b.y1 <= image.height() as i32;
    if !inside {
        return Err(ToolError(format!("The part must lie inside the picture of {} by {} pixels.", image.width(), image.height())));
    }
    let (w, h) = (b.w() as u32, b.h() as u32);
    let mut out = image::imageops::crop_imm(image, b.x0 as u32, b.y0 as u32, w, h).to_image();
    let r = radius.min(b.min() as f32 / 2.);
    for y in 0..h.min(if r > 0. { h } else { 0 }) {
        let from_edge = (y.min(h - 1 - y)) as f32 + 0.5;
        if from_edge >= r {
            continue;
        }
        let gone = ((r - (r * r - (r - from_edge).powi(2)).max(0.).sqrt()).ceil() as u32 + 1).min((w - 1) / 2);
        for x in 0..gone {
            let (left, right) = (*out.get_pixel(gone, y), *out.get_pixel(w - 1 - gone, y));
            out.put_pixel(x, y, left);
            out.put_pixel(w - 1 - x, y, right);
        }
    }
    packed(out)
}

/// PNG, or JPEG when a large photo would not fit in a file as PNG.
fn packed(image: RgbaImage) -> Result<Vec<u8>, ToolError> {
    let bytes = png(&image)?;
    if bytes.len() <= MAX_IMAGE_BYTES {
        return Ok(bytes);
    }
    let mut out = Vec::new();
    let flat = image::DynamicImage::from(image).into_rgb8();
    let done = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&flat);
    done.map_err(|_| ToolError("The picture could not be written.".into()))?;
    Ok(out)
}

/// Adds a part of the picture as a layer of the same size, at `at` in its parent.
pub fn add_crop(e: &mut Editor, picture: &Picture, b: &Bounds, parent: NodeId, at: Vec2, name: &str) -> EditResult<NodeId> {
    let bytes = crop(&picture.image, b, 0.).map_err(failed)?;
    let hash = e.add_image(bytes)?.hash;
    let mut n = Node::rectangle(NodeId(0), Rect::new(at.x, at.y, b.w() as f32, b.h() as f32));
    n.name = name.into();
    n.fills = vec![picture_paint(hash)];
    e.insert(n, parent, None)
}

struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    fn add(&mut self, mut n: Node, parent: usize) -> usize {
        let at = self.nodes.len();
        n.parent = Some(self.nodes[parent].id);
        self.nodes[parent].children.push(n.id);
        self.nodes.push(n);
        at
    }
}

pub fn draft(e: &mut Editor, picture: &Picture, m: &Measured, page: NodeId, options: &Options) -> EditResult<Drafted> {
    let whole = Bounds { x0: 0, y0: 0, x1: m.w as i32, y1: m.h as i32 };
    let at = options.at.unwrap_or_else(|| {
        let used = e.doc.get(page).map(|p| p.children.clone()).unwrap_or_default();
        e.bounds_of(&used).map_or(Vec2::ZERO, |b| Vec2::new((b.x + b.w + 100.).ceil(), b.y.floor()))
    });
    let mut notes = Vec::new();
    let mut root = Node::frame(e.doc.alloc_id(), Rect::new(at.x, at.y, m.w as f32, m.h as f32));
    root.name = options.name.clone();
    root.fills = vec![paint(&m.background)(&whole)];
    if let Some(f) = root.kind.frame_props_mut() {
        f.clips_content = true;
    }
    let mut tree = Tree { nodes: vec![root] };

    let mut said = options.words.clone();
    let lines = match_words(m, &mut said, &mut notes);
    let label = |area: usize| {
        let inside: Vec<&(usize, Vec<usize>)> = lines.iter().filter(|(_, l)| l.iter().any(|i| m.texts[*i].parent == Some(area))).collect();
        (inside.len() == 1).then(|| said[inside[0].0].text.lines().next().unwrap_or_default().chars().take(40).collect::<String>())
    };
    let holds: Vec<bool> = (0..m.areas.len())
        .map(|i| {
            let mine = |p: Option<usize>| p == Some(i);
            m.areas.iter().any(|a| mine(a.parent)) || m.texts.iter().any(|t| mine(t.parent)) || m.regions.iter().any(|r| mine(r.parent))
        })
        .collect();
    // Areas and photos lie over each other by size, the rest is on top.
    enum Part {
        Area(usize),
        Photo(usize),
    }
    let mut parts: Vec<(i64, Part)> = m.areas.iter().enumerate().map(|(i, a)| (a.bounds.size(), Part::Area(i))).collect();
    let is_photo = |r: &super::Region| r.kind == RegionKind::Photo;
    parts.extend(m.regions.iter().enumerate().filter(|(_, r)| is_photo(r)).map(|(i, r)| (r.bounds.size(), Part::Photo(i))));
    parts.sort_by_key(|p| -p.0);
    let mut place = vec![0; m.areas.len()];
    let origin = |parent: Option<usize>| parent.map_or((0, 0), |a| (m.areas[a].bounds.x0, m.areas[a].bounds.y0));
    let mut pictures = 0;
    let mut left_out = 0;
    let pixels = Pixels::new(&picture.image);
    let mut add_picture = |e: &mut Editor, tree: &mut Tree, place: &[usize], r: &super::Region| -> EditResult {
        if pictures >= MAX_PICTURES {
            left_out += 1;
            return Ok(());
        }
        pictures += 1;
        if !is_photo(r)
            && let Some(t) = trace(&pixels, &r.bounds).filter(|t| alike(&pixels, t))
        {
            let mut n = Node::new(e.doc.alloc_id(), NodeKind::Vector { paths: t.paths, network: None });
            let from = origin(r.parent);
            n.transform = Affine::translate((t.bounds.x0 - from.0) as f32, (t.bounds.y0 - from.1) as f32);
            n.size = Vec2::new(t.bounds.w() as f32, t.bounds.h() as f32);
            n.name = format!("Icon {pictures}");
            n.fills = vec![Paint::solid(color(t.color))];
            tree.add(n, r.parent.map_or(0, |a| place[a]));
            return Ok(());
        }
        let bytes = crop(&picture.image, &r.bounds, r.radius).map_err(failed)?;
        let hash = e.add_image(bytes)?.hash;
        let mut n = Node::rectangle(e.doc.alloc_id(), rect(&r.bounds, origin(r.parent)));
        n.name = format!("{} {pictures}", if is_photo(r) { "Photo" } else { "Icon" });
        n.fills = vec![picture_paint(hash)];
        n.corner_radii = [r.radius; 4];
        tree.add(n, r.parent.map_or(0, |a| place[a]));
        Ok(())
    };
    let mut number = 0;
    for (_, part) in &parts {
        let i = match part {
            Part::Photo(i) => {
                add_picture(e, &mut tree, &place, &m.regions[*i])?;
                continue;
            }
            Part::Area(i) => *i,
        };
        let a = &m.areas[i];
        let b = &a.bounds;
        let r = rect(b, origin(a.parent));
        let id = e.doc.alloc_id();
        let mut n = if holds[i] { Node::frame(id, r) } else { Node::rectangle(id, r) };
        n.fills = vec![paint(&a.fill)(b)];
        n.corner_radii = a.radii;
        if let Some((width, c)) = a.border {
            n.stroke.paints = vec![Paint::solid(color(c))];
            n.stroke.weight = width as f32;
            n.stroke.align = StrokeAlign::Inside;
        }
        // The wider one lies below.
        n.effects = a
            .under
            .iter()
            .chain(&a.shadow)
            .map(|s| Effect::DropShadow {
                color: color(s.color).with_alpha((s.opacity * 100.).round() / 100.),
                offset: Vec2::new(s.x, s.y),
                radius: s.blur,
                spread: 0.,
                visible: true,
                show_behind: false,
            })
            .collect();
        number += 1;
        let wide = b.w() * 10 >= whole.w() * 9;
        let button = b.h() <= m.scale as i32 * 72 && b.w() >= b.h() && a.radii[0] > 0. || a.border.is_some() && b.h() <= m.scale as i32 * 72;
        n.name = match () {
            _ if b.min() <= 3 * m.scale as i32 && b.max() > 8 * b.min() => format!("Line {number}"),
            _ if holds[i] && button && label(i).is_some() => label(i).unwrap_or_default(),
            _ if a.parent.is_none() && wide && b.y0 == 0 && b.h() * 4 <= whole.h() => "Header".into(),
            _ if a.parent.is_none() && wide && b.y1 == whole.y1 && b.h() * 4 <= whole.h() => "Footer".into(),
            _ if a.parent.is_none() && b.h() * 10 >= whole.h() * 8 && b.w() * 5 <= whole.w() * 2 => format!("Sidebar {number}"),
            _ if !holds[i] && b.w() == b.h() && a.radii[0] * 2. >= b.w() as f32 => format!("Circle {number}"),
            _ if holds[i] && (a.radii != [0.; 4] || a.border.is_some() || a.shadow.is_some()) => format!("Card {number}"),
            _ => format!("Area {number}"),
        };
        place[i] = tree.add(n, a.parent.map_or(0, |k| place[k]));
    }
    for r in m.regions.iter().filter(|r| !is_photo(r)) {
        add_picture(e, &mut tree, &place, r)?;
    }
    if left_out > 0 {
        notes.push(format!("{left_out} small pictures were left out. Add them with crop."));
    }

    let mut texts = Vec::new();
    for (word, found) in &lines {
        let mut words = said[*word].clone();
        let mut target = found.iter().map(|i| m.texts[*i].bounds).reduce(|a, b| a.join(&b));
        // A line that was not measured, for example over a picture: size and color come from its box.
        if target.is_none()
            && let Some((ink, c)) = inked(&pixels, &words)
        {
            words.color = words.color.or(Some(color(c)));
            words.size = words.size.or(Some((ink.h() as f32 / 0.85 * 2.).round() / 2.));
            target = Some(ink);
        }
        let words = &words;
        let parent = match (found.first(), target) {
            (Some(i), _) => m.texts[*i].parent,
            _ => home(&m.areas, &Bounds { x0: words.at[0] as i32, y0: words.at[1] as i32, x1: words.at[0] as i32 + 1, y1: words.at[1] as i32 + 1 }),
        };
        let from = origin(parent);
        let first = found.first().map(|i| &m.texts[*i]);
        let style = style(words, first, found, m);
        let (style, offset) = match &target {
            Some(t) => fitted(&words.text, style, t, said[*word].size.is_none() && !found.is_empty())?,
            None => (style, Vec2::new(words.at[0], words.at[1])),
        };
        let (style, offset) = match &target {
            Some(t) if !found.is_empty() => refined(&pixels, &words.text, style, offset, t, &said[*word])?,
            _ => (style, offset),
        };
        let mut n = Node::text(e.doc.alloc_id(), Rect::new(offset.x - from.0 as f32, offset.y - from.1 as f32, 0., 0.), words.text.clone(), style);
        n.name = words.text.lines().next().unwrap_or("Text").chars().take(60).collect();
        texts.push(n.id);
        tree.add(n, parent.map_or(0, |a| place[a]));
    }
    if options.original {
        let as_it_is = !picture.turned && matches!(picture.format, image::ImageFormat::Png | image::ImageFormat::Jpeg);
        let bytes = if as_it_is { picture.bytes.clone() } else { packed(picture.image.clone()).map_err(failed)? };
        let hash = e.add_image(bytes)?.hash;
        let mut n = Node::rectangle(e.doc.alloc_id(), Rect::new(0., 0., m.w as f32, m.h as f32));
        n.name = "Original".into();
        n.fills = vec![picture_paint(hash)];
        n.visible = false;
        n.locked = true;
        tree.add(n, 0);
    }
    let taken: Vec<usize> = lines.iter().flat_map(|l| l.1.iter().copied()).collect();
    let wordless = m.texts.iter().enumerate().filter(|(i, _)| !taken.contains(i)).map(|(_, t)| t.bounds).collect();
    let root = e.insert_tree(tree.nodes, page, None)?;
    layout::arrange(e, root)?;
    Ok(Drafted { root, areas: m.areas.len(), pictures, texts, wordless, notes })
}

/// Whether the outlines, drawn on their ground, look like the picture.
fn alike(p: &Pixels, t: &Traced) -> bool {
    let b = &t.bounds;
    let back = p.px[p.index(b.x0, b.y0)];
    let mut e = Editor::blank("Icon");
    let page = e.page();
    let mut frame = Node::frame(NodeId(0), Rect::new(0., 0., b.w() as f32, b.h() as f32));
    frame.fills = vec![Paint::solid(color(back))];
    let mut n = Node::new(NodeId(0), NodeKind::Vector { paths: t.paths.clone(), network: None });
    n.size = Vec2::new(b.w() as f32, b.h() as f32);
    n.fills = vec![Paint::solid(color(t.color))];
    let Ok(frame) = e.insert(frame, page, None) else { return false };
    if e.insert(n, frame, None).is_err() {
        return false;
    }
    let Ok(image) = image::load_from_memory(&export_png(&e.doc, frame, 1.)) else { return false };
    let made = Pixels::new(&image.into_rgba8());
    if made.w != b.w() as usize || made.h != b.h() as usize {
        return false;
    }
    let (mut near, mut sum) = (0, 0);
    for y in 0..b.h() {
        for x in 0..b.w() {
            let d = diff(made.px[made.index(x, y)], p.px[p.index(b.x0 + x, b.y0 + y)]);
            if d > 64 {
                return false;
            }
            near += i64::from(d <= 24);
            sum += i64::from(d);
        }
    }
    near * 100 >= b.size() * 95 && sum <= b.size() * 8
}

/// How much a text on a plain ground differs from the picture in `b`. The layer starts at `at` in the picture.
fn off(p: &Pixels, text: &str, style: &TextStyle, at: Vec2, b: &Bounds, back: u32) -> EditResult<i64> {
    let mut e = Editor::blank("Try");
    let page = e.page();
    let mut frame = Node::frame(NodeId(0), Rect::new(0., 0., b.w() as f32, b.h() as f32));
    frame.fills = vec![Paint::solid(color(back))];
    if let Some(f) = frame.kind.frame_props_mut() {
        f.clips_content = true;
    }
    let frame = e.insert(frame, page, None)?;
    e.insert(Node::text(NodeId(0), Rect::new(at.x - b.x0 as f32, at.y - b.y0 as f32, 0., 0.), text, style.clone()), frame, None)?;
    let Ok(image) = image::load_from_memory(&export_png(&e.doc, frame, 1.)) else { return Ok(i64::MAX) };
    let made = Pixels::new(&image.into_rgba8());
    if made.w != b.w() as usize || made.h != b.h() as usize {
        return Ok(i64::MAX);
    }
    let mut sum = 0;
    for y in 0..b.h() {
        for x in 0..b.w() {
            sum += i64::from(diff(made.px[made.index(x, y)], p.px[p.index(b.x0 + x, b.y0 + y)]));
        }
    }
    Ok(sum)
}

/// Tries weights, sizes and places of half a pixel around the estimate, and keeps what looks most like the picture.
/// Only on a plain ground, and only for what was not given.
fn refined(p: &Pixels, text: &str, style: TextStyle, at: Vec2, target: &Bounds, given: &Words) -> EditResult<(TextStyle, Vec2)> {
    let b = target.grown(3);
    let b = Bounds { x0: b.x0.max(0), y0: b.y0.max(0), x1: b.x1.min(p.w as i32), y1: b.y1.min(p.h as i32) };
    if b.w() < 1 || b.h() < 1 || b.size() > 60_000 {
        return Ok((style, at));
    }
    let ring = (b.x0..b.x1).flat_map(|x| [(x, b.y0), (x, b.y1 - 1)]).chain((b.y0..b.y1).flat_map(|y| [(b.x0, y), (b.x1 - 1, y)]));
    let ring: Vec<u32> = ring.map(|(x, y)| p.px[p.index(x, y)]).collect();
    let mut seen: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    ring.iter().for_each(|c| *seen.entry(*c).or_default() += 1);
    let Some((back, count)) = seen.into_iter().max_by_key(|(c, n)| (*n, *c)) else { return Ok((style, at)) };
    if count * 10 < ring.len() * 7 {
        return Ok((style, at));
    }
    let mut best = (off(p, text, &style, at, &b, back)?, style, at);
    // It already looks right.
    if best.0 <= b.size() {
        return Ok((best.1, best.2));
    }
    let try_one = |best: &mut (i64, TextStyle, Vec2), style: TextStyle, at: Vec2| -> EditResult {
        let miss = off(p, text, &style, at, &b, back)?;
        if (miss as f64) < best.0 as f64 * 0.85 {
            *best = (miss, style, at);
        }
        Ok(())
    };
    // Where a text of another width has to start so that it keeps its middle or its end.
    let placed = |style: &TextStyle, resize: bool| -> EditResult<(TextStyle, Vec2)> { fitted(text, style.clone(), target, resize) };
    if given.weight.is_none() {
        let from = best.1.clone();
        for weight in [300, 400, 500, 600, 700, 800] {
            if weight != from.font_weight {
                let (s, at) = placed(&TextStyle { font_weight: weight, ..from.clone() }, given.size.is_none())?;
                try_one(&mut best, s, at)?;
            }
        }
    }
    if given.size.is_none() {
        let from = best.1.clone();
        let near = (from.font_size * 2.).round() / 2.;
        for size in [near - 1., near - 0.5, near, near + 0.5, near + 1., from.font_size.round()] {
            if size >= 1. && size != from.font_size {
                let (s, at) = placed(&TextStyle { font_size: size, ..from.clone() }, false)?;
                try_one(&mut best, s, at)?;
            }
        }
    }
    for step in [1., 0.5] {
        let (style, at) = (best.1.clone(), best.2);
        for (dx, dy) in [(step, 0.), (-step, 0.), (0., step), (0., -step)] {
            try_one(&mut best, style.clone(), Vec2::new(at.x + dx, at.y + dy))?;
        }
    }
    Ok((best.1, best.2))
}

/// Which measured lines each of the texts stands for.
fn match_words(m: &Measured, all: &mut [Words], notes: &mut Vec<String>) -> Vec<(usize, Vec<usize>)> {
    let mut taken = vec![false; m.texts.len()];
    let mut out = Vec::new();
    for (w, words) in all.iter_mut().enumerate() {
        // With a box, only lines in it count, and a paragraph breaks where the picture breaks it.
        let boxed = words.size_of_box.map(|s| (words.at[0] - 4., words.at[1] - 4., words.at[0] + s[0] + 4., words.at[1] + s[1] + 4.));
        let in_box = |t: &Text| {
            let (x, y) = ((t.bounds.x0 + t.bounds.x1) as f32 / 2., (t.bounds.y0 + t.bounds.y1) as f32 / 2.);
            boxed.is_none_or(|b| x >= b.0 && y >= b.1 && x <= b.2 && y <= b.3)
        };
        if boxed.is_some() && !words.text.contains('\n') {
            let mut inside: Vec<&Text> = m.texts.iter().enumerate().filter(|(i, t)| !taken[*i] && in_box(t)).map(|x| x.1).collect();
            inside.sort_by_key(|t| t.baseline);
            if inside.windows(2).all(|p| p[1].bounds.y0 >= p[0].bounds.y1 - 2) && inside.len() > 1 {
                words.text = broken(&words.text, &inside.iter().map(|t| t.bounds.w() as f32).collect::<Vec<_>>());
            }
        }
        let [x, y] = words.at;
        let [x, y] = words.size_of_box.map_or([x, y], |s| [x + s[0] / 2., y + s[1].min(s[1] / words.text.lines().count().max(1) as f32) / 2.]);
        let away = |t: &Text| {
            let b = &t.bounds;
            let dx = (b.x0 as f32 - x).max(x - b.x1 as f32).max(0.);
            let dy = (b.y0 as f32 - y).max(y - b.y1 as f32).max(0.);
            dx + dy * 2.
        };
        let free = m.texts.iter().enumerate().filter(|(i, t)| !taken[*i] && in_box(t));
        let Some((first, t)) = free.min_by(|a, b| away(a.1).total_cmp(&away(b.1))).filter(|(_, t)| away(t) <= 6. + t.bounds.h() as f32) else {
            notes.push(format!("No line of text was measured at {}, {}, so \"{}\" is there without a match.", words.at[0], words.at[1], short(&words.text)));
            out.push((w, Vec::new()));
            continue;
        };
        let mut found = vec![first];
        let rows = words.text.lines().filter(|l| !l.trim().is_empty()).count();
        let mut last = t;
        while found.len() < rows {
            let next = m.texts.iter().enumerate().filter(|(i, n)| {
                let near = n.baseline > last.baseline && n.bounds.y0 - last.bounds.y1 <= last.bounds.h() * 2;
                !taken[*i] && !found.contains(i) && near && n.parent == last.parent && n.bounds.x0 < last.bounds.x1 && last.bounds.x0 < n.bounds.x1
            });
            let Some((i, n)) = next.min_by_key(|(_, n)| n.baseline) else { break };
            found.push(i);
            last = n;
        }
        if found.len() < rows {
            notes.push(format!("\"{}\" has {rows} lines, but {} were measured there.", short(&words.text), found.len()));
        }
        found.iter().for_each(|i| taken[*i] = true);
        out.push((w, found));
    }
    out
}

/// Breaks words into lines that are as long, one to another, as the measured ones.
fn broken(text: &str, widths: &[f32]) -> String {
    let total: f32 = widths.iter().sum();
    let letters = text.chars().count() as f32;
    let mut lines = vec![String::new()];
    let mut done = 0.;
    for word in text.split_whitespace() {
        let at = lines.len() - 1;
        let due: f32 = widths[..=at.min(widths.len() - 1)].iter().sum::<f32>() / total.max(1.) * letters;
        let long = word.chars().count() as f32;
        if !lines[at].is_empty() && lines.len() < widths.len() && done + long / 2. > due {
            lines.push(word.into());
        } else {
            if !lines[at].is_empty() {
                lines[at].push(' ');
            }
            lines[at].push_str(word);
        }
        done += long + 1.;
    }
    lines.join("\n")
}

/// The box of what stands out in the box of a line, and its color.
fn inked(p: &Pixels, words: &Words) -> Option<(Bounds, u32)> {
    let [w, h] = words.size_of_box?;
    let b = Bounds { x0: words.at[0] as i32, y0: words.at[1] as i32, x1: (words.at[0] + w) as i32, y1: (words.at[1] + h) as i32 };
    let b = Bounds { x0: b.x0.max(0), y0: b.y0.max(0), x1: b.x1.min(p.w as i32), y1: b.y1.min(p.h as i32) };
    if b.w() < 2 || b.h() < 2 || words.text.contains('\n') {
        return None;
    }
    let at = |x: i32, y: i32| p.px[p.index(x, y)];
    let mut seen: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for y in b.y0..b.y1 {
        for x in b.x0..b.x1 {
            *seen.entry(at(x, y)).or_default() += 1;
        }
    }
    let back = seen.iter().max_by_key(|(c, n)| (**n, **c))?.0;
    let color = *seen.keys().max_by_key(|c| (diff(**c, *back), **c))?;
    if diff(color, *back) < 24 {
        return None;
    }
    let mut ink: Option<Bounds> = None;
    for y in b.y0..b.y1 {
        for x in b.x0..b.x1 {
            if diff(at(x, y), color) * 2 < diff(color, *back) {
                let one = Bounds { x0: x, y0: y, x1: x + 1, y1: y + 1 };
                ink = Some(ink.map_or(one, |i| i.join(&one)));
            }
        }
    }
    ink.map(|i| (i, color))
}

fn short(text: &str) -> String {
    text.lines().next().unwrap_or_default().chars().take(40).collect()
}

fn style(words: &Words, first: Option<&Text>, found: &[usize], m: &Measured) -> TextStyle {
    let mut s = TextStyle::default();
    if let Some(font) = &words.font {
        s.font_family = font.clone();
    }
    s.italic = words.italic;
    s.font_size = words.size.or(first.map(|t| t.size)).unwrap_or(16.).clamp(1., 1000.);
    s.font_weight = words.weight.or(first.map(|t| t.weight as u16)).unwrap_or(400);
    s.fills = vec![Paint::solid(words.color.or(first.map(|t| color(t.color))).unwrap_or(Color::BLACK))];
    let align = words.align.or(if found.len() > 1 { first.map(|t| t.align) } else { None });
    s.align_h = match align {
        Some(Align::Center) => TextAlignH::Center,
        Some(Align::Right) => TextAlignH::Right,
        _ => TextAlignH::Left,
    };
    if let [a, .., z] = found {
        let pitch = (m.texts[*z].baseline - m.texts[*a].baseline) as f32 / (found.len() - 1) as f32;
        s.line_height = LineHeight::Pixels((pitch * 2.).round() / 2.);
    }
    s
}

/// The box of the ink of a text whose layer starts at 0, 0.
fn ink(text: &str, style: &TextStyle) -> EditResult<Option<Bounds>> {
    let mut e = Editor::blank("Ink");
    let page = e.page();
    let black = TextStyle { fills: vec![Paint::solid(Color::BLACK)], ..style.clone() };
    let node = Node::text(NodeId(0), Rect::new(PAD, PAD, 0., 0.), text, black);
    let vds_doc::NodeKind::Text(t) = &node.kind else { return Ok(None) };
    let size = vds_engine::layout::fit_text(t, Vec2::ZERO);
    let (w, h) = ((size.x + 2. * PAD).ceil(), (size.y + 2. * PAD).ceil());
    if !(w * h <= 16_000_000. && w <= 16_000. && h <= 16_000.) {
        return Ok(None);
    }
    let frame = e.insert(Node::frame(NodeId(0), Rect::new(0., 0., w, h)), page, None)?;
    e.insert(node, frame, None)?;
    let Ok(image) = image::load_from_memory(&export_png(&e.doc, frame, 1.)) else { return Ok(None) };
    let p = Pixels::new(&image.into_rgba8());
    let mut out: Option<Bounds> = None;
    for y in 0..p.h as i32 {
        for x in 0..p.w as i32 {
            if diff(p.px[p.index(x, y)], 0xFF_FFFF) > 5 {
                let one = Bounds { x0: x, y0: y, x1: x + 1, y1: y + 1 };
                out = Some(out.map_or(one, |b| b.join(&one)));
            }
        }
    }
    let pad = PAD as i32;
    Ok(out.map(|b| Bounds { x0: b.x0 - pad, y0: b.y0 - pad, x1: b.x1 - pad, y1: b.y1 - pad }))
}

/// Finds the size at which the text is as wide as in the picture, and where the layer has to start.
fn fitted(text: &str, mut style: TextStyle, target: &Bounds, resize: bool) -> EditResult<(TextStyle, Vec2)> {
    let Some(mut now) = ink(text, &style)? else { return Ok((style, Vec2::new(target.x0 as f32, target.y0 as f32))) };
    if resize {
        let guess = style.font_size;
        let mut best = (f32::MAX, style.font_size, now);
        for _ in 0..3 {
            let wanted = (style.font_size * target.w() as f32 / now.w().max(1) as f32).clamp(guess * 0.7, guess * 1.4);
            // Sizes are nearly always whole or half.
            let near = (wanted * 2.).round() / 2.;
            let size = if (near - wanted).abs() <= 0.02 * wanted { near } else { (wanted * 10.).round() / 10. };
            let miss = |b: &Bounds| (b.w() - target.w()).abs() as f32;
            if miss(&now) < best.0 {
                best = (miss(&now), style.font_size, now);
            }
            if size == style.font_size {
                break;
            }
            style.font_size = size;
            let Some(b) = ink(text, &style)? else { break };
            now = b;
            if miss(&now) <= best.0 {
                best = (miss(&now), size, now);
            }
        }
        style.font_size = best.1;
        now = best.2;
    }
    let x = match style.align_h {
        TextAlignH::Center => ((target.x0 + target.x1 - now.x0 - now.x1) as f32 / 2.).round(),
        TextAlignH::Right => (target.x1 - now.x1) as f32,
        _ => (target.x0 - now.x0) as f32,
    };
    let y = ((target.y0 + target.y1 - now.y0 - now.y1) as f32 / 2.).round();
    Ok((style, Vec2::new(x, y)))
}
