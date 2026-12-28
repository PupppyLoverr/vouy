//! The board titles are laid out on: sizes that follow the frame, text that shrinks to fit, and shapes that grow and leave.

use crate::Layer;
use crate::kit::{expr, keys};
use vv_core::edit::NewClip;
use vv_core::value::parse_color;
use vv_core::{Blend, Content, Ease, Param, ParamMap};

pub(crate) const GLIDE: Ease = Ease::Bezier([0.16, 1.0, 0.3, 1.0]);
pub(crate) const LEAVE: Ease = Ease::Bezier([0.7, 0.0, 0.84, 0.0]);
pub(crate) const SMOOTH: Ease = Ease::Bezier([0.65, 0.0, 0.35, 1.0]);
pub(crate) const OVER: Ease = Ease::Bezier([0.34, 1.56, 0.64, 1.0]);

pub(crate) const SANS: &str = "Geist";
pub(crate) const MONO: &str = "Geist Mono";
pub(crate) const SERIF: &str = "Instrument Serif";
pub(crate) const ANTON: &str = "Anton";
pub(crate) const BEBAS: &str = "Bebas Neue";
pub(crate) const PLAYFAIR: &str = "Playfair Display";
pub(crate) const SPACE: &str = "Space Grotesk";
pub(crate) const OSWALD: &str = "Oswald";
pub(crate) const HAND: &str = "Caveat";
pub(crate) const SYNE: &str = "Syne";
const FAMILIES: [&str; 10] = [SANS, MONO, SERIF, ANTON, BEBAS, PLAYFAIR, SPACE, OSWALD, HAND, SYNE];

/// The built-in family of this name.
pub(crate) fn family(name: &str) -> Option<&'static str> {
    FAMILIES.into_iter().find(|f| f.eq_ignore_ascii_case(name.trim()))
}

/// Made by scripts/letter_widths.py for these weights. Bold letters widen unevenly, so two would not do.
static WIDTHS: &[u8; 3800] = include_bytes!("../data/widths.bin");
const WEIGHTS: [f64; 4] = [400.0, 600.0, 700.0, 800.0];

/// Width of one letter in ems.
fn letter(font: &str, weight: f64, c: char) -> f64 {
    let Some(i) = (c as usize).checked_sub(32).filter(|i| *i < 95) else {
        return match c as u32 {
            0..=0x2ff => 0.62,
            0x300..=0x36f => 0.0,
            0x2e80.. => 1.0,
            _ => 0.66,
        };
    };
    let family = FAMILIES.iter().position(|n| *n == font).unwrap_or(0);
    let at = |w: usize| WIDTHS[(family * 4 + w) * 95 + i] as f64 / 120.0;
    let w = WEIGHTS[1..3].iter().filter(|w| **w <= weight).count();
    let k = ((weight - WEIGHTS[w]) / (WEIGHTS[w + 1] - WEIGHTS[w])).clamp(0.0, 1.0);
    at(w) * (1.0 - k) + at(w + 1) * k
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    Left,
    Center,
    Right,
}

/// A piece of text. Sizes are in units of a frame whose short side is 1080.
#[derive(Clone)]
pub(crate) struct Text {
    pub text: String,
    pub font: &'static str,
    pub weight: f64,
    pub italic: bool,
    pub size: f64,
    pub tracking: f64,
    pub lead: f64,
    pub upper: bool,
    pub color: String,
    pub side: Side,
    /// Pixels from the middle of the frame: the left edge, middle or right edge, by `side`.
    pub x: f64,
    /// Middle of the block.
    pub y: f64,
    /// Pixels it may be wide.
    pub max: f64,
    pub lines: usize,
    pub enter: &'static str,
    pub leave: &'static str,
    pub by: &'static str,
    pub order: &'static str,
    /// Seconds.
    pub time: f64,
    pub out: f64,
    pub overlap: f64,
    pub from: f64,
    /// Seconds before the end of the title at which it is gone.
    pub early: f64,
    pub shadow: bool,
    pub more: ParamMap,
}

/// Text after fitting: size in pixels and the room it takes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fit {
    pub size: f64,
    pub w: f64,
    pub h: f64,
    pub lines: usize,
    /// Where the renderer may break lines. 0 for never.
    pub wrap: f64,
}

pub(crate) struct Stage<'a> {
    pub w: f64,
    pub h: f64,
    /// Pixels per unit: 1 when the short side is 1080.
    pub u: f64,
    pub fps: f64,
    pub len: i64,
    /// How much a short title presses its timing together.
    pub press: f64,
    pub get: &'a dyn Fn(&str) -> String,
    pub out: Vec<Layer>,
}

pub(crate) fn text(s: impl Into<String>, font: &'static str, size: f64) -> Text {
    Text {
        text: s.into(),
        font,
        weight: 600.0,
        italic: false,
        size,
        tracking: 0.0,
        lead: 1.15,
        upper: false,
        color: "#ffffff".into(),
        side: Side::Center,
        x: 0.0,
        y: 0.0,
        max: f64::MAX,
        lines: 2,
        enter: "fade",
        leave: "fade",
        by: "all",
        order: "forward",
        time: 0.7,
        out: 0.45,
        overlap: 70.0,
        from: 0.0,
        early: 0.0,
        shadow: true,
        more: ParamMap::new(),
    }
}

impl Text {
    pub fn weight(mut self, w: f64) -> Self {
        self.weight = w;
        self
    }
    pub fn color(mut self, c: impl Into<String>) -> Self {
        self.color = c.into();
        self
    }
    pub fn at(mut self, x: f64, y: f64) -> Self {
        (self.x, self.y) = (x, y);
        self
    }
    pub fn left(mut self) -> Self {
        self.side = Side::Left;
        self
    }
    pub fn right(mut self) -> Self {
        self.side = Side::Right;
        self
    }
    pub fn upper(mut self) -> Self {
        self.upper = true;
        self
    }
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    pub fn spaced(mut self, t: f64) -> Self {
        self.tracking = t;
        self
    }
    pub fn lead(mut self, t: f64) -> Self {
        self.lead = t;
        self
    }
    pub fn within(mut self, max: f64, lines: usize) -> Self {
        (self.max, self.lines) = (max, lines);
        self
    }
    /// How it enters: name, by which part, seconds, and when it starts.
    pub fn enter(mut self, kind: &'static str, by: &'static str, time: f64, from: f64) -> Self {
        (self.enter, self.by, self.time, self.from) = (kind, by, time, from);
        self
    }
    pub fn leave(mut self, kind: &'static str, time: f64) -> Self {
        (self.leave, self.out) = (kind, time);
        self
    }
    pub fn order(mut self, o: &'static str) -> Self {
        self.order = o;
        self
    }
    pub fn overlap(mut self, o: f64) -> Self {
        self.overlap = o;
        self
    }
    pub fn plain(mut self) -> Self {
        self.shadow = false;
        self
    }
    pub fn with(mut self, more: ParamMap) -> Self {
        self.more.extend(more);
        self
    }

    fn em(&self, s: &str) -> f64 {
        let s = if self.upper { s.to_uppercase() } else { s.into() };
        s.chars().map(|c| letter(self.font, self.weight, c) + self.tracking / 1000.0).sum::<f64>() * 1.015
    }

    /// Width on one line, in ems.
    pub fn width(&self, s: &str) -> f64 {
        self.em(s)
    }

    /// Lines and the widest one when wrapped at `max` ems.
    fn wrap(&self, max: f64) -> (usize, f64) {
        let space = self.em(" ");
        let (mut n, mut widest) = (0, 0.0f64);
        for para in self.text.split('\n') {
            n += 1;
            let mut x = 0.0;
            for word in para.split_whitespace() {
                let w = self.em(word);
                if x > 0.0 && x + space + w > max {
                    n += 1;
                    x = 0.0;
                }
                x += if x > 0.0 { space + w } else { w };
                widest = widest.max(x);
            }
        }
        (n, widest)
    }

    /// The narrowest width that still takes this many lines, so that no word is left alone on the last one.
    fn even(&self, lines: usize, max: f64) -> f64 {
        let (mut low, mut high) = (0.0, max);
        for _ in 0..14 {
            let mid = (low + high) / 2.0;
            let (n, w) = self.wrap(mid);
            if n <= lines && w <= mid { high = mid } else { low = mid }
        }
        high
    }

    /// Finds the largest size up to the wanted one at which the text keeps to its lines.
    pub fn fit(&self, u: f64) -> Fit {
        let mut size = self.size * u;
        let least = size * 0.2;
        loop {
            let (lines, w) = self.wrap(self.max / size);
            if (lines <= self.lines && w * size <= self.max) || size <= least {
                let cap = 0.72 * size;
                let (wrap, w) = if self.max == f64::MAX {
                    (0.0, w)
                } else if lines <= self.text.split('\n').count() {
                    // A little slack, so that a small error in the measured width never breaks a line.
                    (self.max.max(w * size + 2.0) * 1.05, w)
                } else {
                    let wrap = (self.even(lines, self.max / size) * 1.03 * size).min(self.max);
                    (wrap, self.wrap(wrap / size).1)
                };
                return Fit { size, w: (w * size).min(self.max), h: cap + (lines - 1) as f64 * self.lead * size, lines, wrap };
            }
            size *= 0.96;
        }
    }
}

/// Readable text on a colour: near black or white.
pub(crate) fn ink_on(color: &str) -> &'static str {
    let c = parse_color(color).unwrap_or([1.0; 4]);
    if 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] > 0.56 { "#101113" } else { "#ffffff" }
}

/// The same colour with another opacity.
pub(crate) fn alpha(color: &str, a: f64) -> String {
    let c = parse_color(color).unwrap_or([1.0; 4]);
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]), b(a as f32))
}

pub(crate) fn shade(color: &str, k: f64) -> String {
    let c = parse_color(color).unwrap_or([1.0; 4]);
    let b = |v: f32| ((v as f64 * k).clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// Where a shape grows from.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Grow {
    Left,
    Right,
    Top,
    Bottom,
    /// Only fades.
    Fade,
    Pop,
    /// Opens sideways from the middle.
    Wide,
}

impl Stage<'_> {
    /// Frames for a time in seconds, pressed together in a short title.
    pub fn t(&self, seconds: f64) -> i64 {
        (seconds * self.fps * self.press).round() as i64
    }
    pub fn text(&self, key: &str) -> String {
        (self.get)(key)
    }
    pub fn color(&self, key: &str) -> String {
        (self.get)(key)
    }
    pub fn tall(&self) -> bool {
        self.h > self.w * 1.2
    }
    /// Widest a line should be.
    pub fn safe_w(&self) -> f64 {
        self.w * 0.84
    }
    pub fn left(&self) -> f64 {
        -self.w * 0.5 + self.w * 0.07
    }
    /// Baseline area for lower thirds. Vertical video keeps the bottom free for the app's own buttons.
    pub fn low(&self) -> f64 {
        if self.tall() { self.h * 0.2 } else { self.h * 0.315 }
    }

    /// Adds a clip on its own track above the others. Frames.
    pub fn add(&mut self, name: &str, kind: &str, params: ParamMap, transform: ParamMap, from: i64, to: i64) -> &mut NewClip {
        let track = self.out.iter().map(|l| l.track + 1).max().unwrap_or(0);
        self.add_on(track, name, kind, params, transform, from, to)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_on(&mut self, track: usize, name: &str, kind: &str, params: ParamMap, transform: ParamMap, from: i64, to: i64) -> &mut NewClip {
        let from = from.clamp(0, self.len - 1);
        let to = to.clamp(from + 1, self.len);
        let clip = NewClip {
            name: name.into(),
            start: from,
            duration: Some(to - from),
            params,
            transform,
            ..NewClip::new(Content::Generator { kind: kind.into() }, from)
        };
        self.out.push(Layer { track, clip });
        &mut self.out.last_mut().expect("just added").clip
    }

    /// Parameters of a title from a piece of text.
    pub fn params(&self, t: &Text, f: Fit, frames: i64) -> (ParamMap, [f64; 2]) {
        // A left or right edge needs a box to lean on.
        let half = if f.wrap > 0.0 { f.wrap } else { f.w } / 2.0;
        let x = match t.side {
            Side::Left => t.x + half,
            Side::Center => t.x,
            Side::Right => t.x - half,
        };
        let room = frames as f64;
        let time_in = (self.t(t.time) as f64).min(room * 0.45).max(1.0);
        let time_out = (self.t(t.out) as f64).min(room * 0.35).max(1.0);
        let mut p = crate::kit::map! {
            text: t.text.as_str(), font: t.font, weight: t.weight, italic: t.italic, size: f.size, tracking: t.tracking, line_height: t.lead,
            align: match t.side { Side::Left => "left", Side::Center => "center", Side::Right => "right" },
            case: if t.upper { "upper" } else { "none" },
            wrap: f.wrap, color: t.color.as_str(),
            anim_in: t.enter, anim_out: t.leave, anim_by: t.by, anim_order: t.order, anim_in_time: time_in, anim_out_time: time_out, anim_overlap: t.overlap,
        };
        if t.shadow {
            // Small letters need a tighter and darker shadow to stay readable on a bright picture.
            let (color, blur, down) = if f.size > 60.0 * self.u { ("#00000080", 22.0, 3.0) } else { ("#000000d0", 9.0, 1.5) };
            p.extend(crate::kit::map! { shadow_color: color, shadow_blur: blur * self.u, shadow_offset: [0.0, down * self.u] });
        } else {
            p.insert("shadow_color".into(), Param::from("#00000000"));
        }
        p.extend(t.more.clone());
        (p, [x, t.y])
    }

    /// Adds a piece of text and returns the room it takes.
    pub fn write(&mut self, t: &Text) -> Fit {
        let from = self.t(t.from);
        // Text on a card leaves before the card closes.
        let early = if t.early == 0.0 && !t.shadow { 0.18 } else { t.early };
        let to = self.len - self.t(early);
        self.write_span(None, t, from, to)
    }

    pub fn write_span(&mut self, track: Option<usize>, t: &Text, from: i64, to: i64) -> Fit {
        let f = t.fit(self.u);
        if t.text.trim().is_empty() {
            return Fit { h: 0.0, w: 0.0, ..f };
        }
        let (from, to) = (from.clamp(0, self.len - 1), to.min(self.len));
        let (p, at) = self.params(t, f, (to - from).max(1));
        let name = t.text.lines().next().unwrap_or("Text").chars().take(32).collect::<String>();
        let track = track.unwrap_or_else(|| self.out.iter().map(|l| l.track + 1).max().unwrap_or(0));
        self.add_on(track, &name, "title", p, crate::kit::map! { position: at }, from, to);
        f
    }

    /// A rectangle that grows in and shrinks away. `at` is its middle, sizes in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn block(&mut self, name: &str, at: [f64; 2], size: [f64; 2], radius: f64, color: &str, grow: Grow, from: f64, time: f64) -> &mut NewClip {
        let p = crate::kit::map! { color: color, size: size, radius: radius };
        self.shape(name, "rectangle", p, at, size, grow, from, time, 0.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shape(
        &mut self,
        name: &str,
        kind: &str,
        params: ParamMap,
        at: [f64; 2],
        size: [f64; 2],
        grow: Grow,
        from: f64,
        time: f64,
        early: f64,
    ) -> &mut NewClip {
        let (a, b) = (self.t(from).min(self.len - 1), (self.len - self.t(early)).max(2));
        let transform = self.grow(at, size, grow, b - a, time);
        self.add(name, kind, params, transform, a, b)
    }

    /// Transform that opens from one side and closes to it again.
    pub fn grow(&self, at: [f64; 2], size: [f64; 2], grow: Grow, frames: i64, time: f64) -> ParamMap {
        let len = frames.max(1);
        let tin = self.t(time).clamp(1, (len / 2).max(1));
        let tout = self.t(time * 0.6).clamp(1, (len / 3).max(1));
        let end = (len - 1).max(tin);
        let start_out = (end - tout).max(tin);
        let [w, h] = size;
        let (anchor, zero) = match grow {
            Grow::Left => ([-w / 2.0, 0.0], [0.0, 100.0]),
            Grow::Right => ([w / 2.0, 0.0], [0.0, 100.0]),
            Grow::Top => ([0.0, -h / 2.0], [100.0, 0.0]),
            Grow::Bottom => ([0.0, h / 2.0], [100.0, 0.0]),
            Grow::Wide => ([0.0, 0.0], [0.0, 100.0]),
            Grow::Pop => ([0.0, 0.0], [0.0, 0.0]),
            Grow::Fade => ([0.0, 0.0], [100.0, 100.0]),
        };
        let mut m = crate::kit::map! { position: [at[0] + anchor[0], at[1] + anchor[1]], anchor: anchor };
        if grow == Grow::Fade {
            m.insert("opacity".into(), keys(&[(0, 0.0, Ease::EaseOut), (tin, 100.0, Ease::Hold), (start_out, 100.0, Ease::EaseIn), (end, 0.0, Ease::Linear)]));
        } else {
            let ease = if grow == Grow::Pop { OVER } else { GLIDE };
            m.insert(
                "scale".into(),
                keys(&[(0, zero, ease), (tin, [100.0, 100.0], Ease::Hold), (start_out, [100.0, 100.0], LEAVE), (end, zero, Ease::Linear)]),
            );
        }
        m
    }

    /// A background over the whole frame that fades in and out.
    pub fn back(&mut self, name: &str, kind: &str, params: ParamMap, fade: f64) -> &mut NewClip {
        let len = self.len;
        let t = self.t(fade).clamp(1, (len / 3).max(1));
        let transform = if fade > 0.0 {
            let mut m = ParamMap::new();
            m.insert(
                "opacity".into(),
                keys(&[(0, 0.0, Ease::EaseOut), (t, 100.0, Ease::Hold), ((len - 1 - t).max(t), 100.0, Ease::EaseIn), ((len - 1).max(t), 0.0, Ease::Linear)]),
            );
            m
        } else {
            ParamMap::new()
        };
        self.add(name, kind, params, transform, 0, len)
    }

    /// A parameter that runs from one value to another over part of the clip.
    pub fn run(&self, from: f64, to: f64, start: f64, time: f64, ease: Ease) -> Param {
        let a = self.t(start);
        keys(&[(a, from, ease), (a + self.t(time).max(1), to, Ease::Linear)])
    }
}

/// Blinks with `rate` turns a second.
pub(crate) fn blink(rate: f64) -> Param {
    expr(100.0, format!("value * (0.35 + 0.65 * (0.5 + 0.5 * cos(time * {:.3})))", rate * std::f64::consts::TAU))
}

pub(crate) fn add_light(c: &mut NewClip) {
    c.blend = Blend::Add;
}

/// Colour fields fall back to their default when the text is no colour.
pub(crate) fn is_color(s: &str) -> bool {
    parse_color(s).is_some()
}
