//! How wide words are, asked from the renderer, so that every line is right before it is set.

use super::board::Rect;
use super::theme::Face;
use std::sync::{Arc, LazyLock};
use vv_core::{MediaItem, ParamMap, Project, registry};
use vv_render::generators::{GeneratorContext, bounds};
use vv_render::{Params, Sources};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Side {
    Left,
    Center,
    Right,
}

/// A word as it is set, from the middle of its block.
#[derive(Clone, Debug)]
pub(crate) struct Placed {
    pub text: String,
    pub x: f64,
    /// Middle of the capitals of its line.
    pub y: f64,
    pub line: usize,
}

/// Text that was measured and fits.
#[derive(Clone, Debug)]
pub(crate) struct Block {
    pub text: String,
    pub face: Face,
    pub size: f64,
    pub words: Vec<Placed>,
    /// The ink, from the middle of the block.
    pub ink: Rect,
    pub cap: f64,
    /// The width at which the renderer breaks lines, for scripts that cannot be set word by word.
    pub whole: Option<f64>,
    pub side: Side,
}

struct Nothing;

impl Sources for Nothing {
    fn picture(&self, _: &MediaItem, _: f64, _: (usize, usize), _: vv_core::ColorMode) -> Option<Arc<vv_frame::Frame>> {
        None
    }
    fn lut(&self, _: &str) -> Option<Arc<vv_render::Lut>> {
        None
    }
}

/// Width and height of a box around text at some size, with a quarter of the size as air above and below.
fn size_of(text: &str, face: &Face, size: f64, wrap: f64) -> [f64; 2] {
    let mut map = ParamMap::new();
    for (k, v) in [("text", text.into()), ("font", face.family.as_str().into()), ("weight", face.weight.into()), ("tracking", face.tracking.into()), ("line_height", face.lead.into()), ("size", vv_core::Value::Num(size)), ("wrap", wrap.into())] {
        map.insert(k.into(), v.into());
    }
    size_as_drawn("title", &map)
}

/// Width and height of the box of a generator, as the renderer has it.
pub(crate) fn size_as_drawn(kind: &str, map: &ParamMap) -> [f64; 2] {
    box_as_drawn(kind, map).map_or([0.0; 2], |b| [b[2], b[3]])
}

/// The box of a generator as x, y, width and height from its middle. None for one that fills the frame.
pub(crate) fn box_as_drawn(kind: &str, map: &ParamMap) -> Option<[f64; 4]> {
    static EMPTY: LazyLock<Project> = LazyLock::new(|| Project::new("Measure"));
    let Some(def) = registry::generator(kind) else { return None };
    let cx = GeneratorContext {
        params: Params::new(def, map, 0.0, 30.0),
        scale: 1.0,
        seconds: 0.0,
        frame: 0.0,
        fps: 30.0,
        duration: 100.0,
        seed: 1,
        draft: false,
        sources: &Nothing,
        project: &EMPTY,
        sequence: 0,
        sequence_seconds: 0.0,
        words: &[],
    };
    bounds(kind, &cx, 1920.0, 1080.0)
}

const EM: f64 = 200.0;

/// Lines of words no wider than `room`, in ems.
fn wrap(widths: &[f64], space: f64, room: f64) -> Vec<std::ops::Range<usize>> {
    let (mut out, mut from, mut x) = (vec![], 0, 0.0);
    for (i, w) in widths.iter().enumerate() {
        if i > from && x + space + w > room + 1e-9 {
            out.push(from..i);
            (from, x) = (i, *w);
        } else {
            x += w + if i > from { space } else { 0.0 };
        }
    }
    out.push(from..widths.len());
    out
}

/// Letters that are set as one piece: from right to left, or without spaces.
fn as_one(text: &str) -> (bool, bool) {
    let rtl = text.chars().any(|c| matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc));
    let dense = text.chars().any(|c| matches!(c as u32, 0xe00..=0xeff | 0x1000..=0x109f | 0x1780..=0x17ff | 0x3040..=0x30ff | 0x3400..=0x9fff | 0xf900..=0xfaff));
    (rtl || dense, rtl)
}

/// The largest size at which text stands in a box, and where every word is then. `most` is a size in pixels.
pub(crate) fn fit(text: &str, face: &Face, room: [f64; 2], most: f64, lines: usize, side: Side) -> Block {
    let words: Vec<&str> = text.split_whitespace().collect();
    let text = words.join(" ");
    let em = |t: &str| size_of(t, face, EM, 0.0)[0] / EM;
    let cap = (size_of("H", face, EM, 0.0)[1] / EM - 0.5).max(0.3);
    let deep = if text.contains(['g', 'j', 'p', 'q', 'y', ',', ';', 'ç', 'Q']) { 0.24 } else { 0.02 };
    let high = |n: usize| cap + (n as f64 - 1.0) * face.lead + 0.05 + deep;
    let (one, rtl) = as_one(&text);
    if one {
        let count = |size: f64| (((size_of(&text, face, size, room[0])[1] / size - 0.5 - cap) / face.lead).round() as usize) + 1;
        let size = largest(most, |s| count(s) <= lines.max(1) + 1 && s * high(count(s)) <= room[1]);
        let (n, half) = (count(size), room[0] / 2.0);
        let wide = if n == 1 { em(&text) * size } else { room[0] };
        let side = if rtl && side == Side::Left { Side::Right } else { side };
        let (x0, x1) = match side {
            Side::Left => (-half, -half + wide),
            Side::Center => (-wide / 2.0, wide / 2.0),
            Side::Right => (half - wide, half),
        };
        let block = size * (cap + (n as f64 - 1.0) * face.lead);
        return Block { text, face: face.clone(), size, words: vec![], ink: Rect::new(x0, -block / 2.0 - 0.05 * size, x1, block / 2.0 + deep * size), cap: cap * size, whole: Some(room[0]), side };
    }
    let widths: Vec<f64> = words.iter().map(|w| em(w)).collect();
    let space = (em("n n") - 2.0 * em("n")).max(0.0);
    let widest = widths.iter().copied().fold(0.0, f64::max);
    let size = largest(most, |s| {
        let n = wrap(&widths, space, room[0] / s).len();
        widest * s <= room[0] && n <= lines.max(1) && s * high(n) <= room[1]
    });
    // Lines of about the same length, without one word alone at the end.
    let n = wrap(&widths, space, room[0] / size).len();
    let (mut lo, mut hi) = (widest, room[0] / size);
    for _ in 0..16 {
        let mid = (lo + hi) / 2.0;
        if wrap(&widths, space, mid).len() <= n { hi = mid } else { lo = mid }
    }
    let rows = wrap(&widths, space, hi);
    let long: Vec<f64> = rows.iter().map(|r| widths[r.clone()].iter().sum::<f64>() + space * (r.len() as f64 - 1.0)).collect();
    let full = long.iter().copied().fold(0.0, f64::max);
    let block = cap + (rows.len() as f64 - 1.0) * face.lead;
    let mut placed = vec![];
    for (line, r) in rows.iter().enumerate() {
        let mut x = match side {
            Side::Left => -full / 2.0,
            Side::Center => -long[line] / 2.0,
            Side::Right => full / 2.0 - long[line],
        };
        for i in r.clone() {
            let y = -block / 2.0 + cap / 2.0 + line as f64 * face.lead;
            placed.push(Placed { text: words[i].into(), x: x * size, y: y * size, line });
            x += widths[i] + space;
        }
    }
    let ink = Rect::new(-full / 2.0, -block / 2.0 - 0.05, full / 2.0, block / 2.0 + deep);
    Block { text, face: face.clone(), size, words: placed, ink: Rect::new(ink.x0 * size, ink.y0 * size, ink.x1 * size, ink.y1 * size), cap: cap * size, whole: None, side }
}

fn largest(most: f64, ok: impl Fn(f64) -> bool) -> f64 {
    if ok(most) {
        return most;
    }
    let (mut lo, mut hi) = (4.0, most.max(5.0));
    for _ in 0..13 {
        let mid = (lo + hi) / 2.0;
        if ok(mid) { lo = mid } else { hi = mid }
    }
    (lo * 2.0).floor() / 2.0
}

/// How wide a text is at a size.
pub(crate) fn width(text: &str, face: &Face, size: f64) -> f64 {
    size_of(text, face, EM, 0.0)[0] / EM * size
}
