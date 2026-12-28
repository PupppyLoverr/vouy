//! The board a card is laid out on: a safe area, text that is measured before it is set, and layers that come and go.

use super::super::kit::keyed;
use super::super::text::norm;
use super::measure::{Block, Side};
use super::theme::{Face, Theme, Tone};
use vv_core::edit::{NewClip, TitleLayer};
use vv_core::*;

pub(crate) const GLIDE: Ease = Ease::Bezier([0.16, 1.0, 0.3, 1.0]);
pub(crate) const SMOOTH: Ease = Ease::Bezier([0.65, 0.0, 0.35, 1.0]);
pub(crate) const OVER: Ease = Ease::Bezier([0.34, 1.4, 0.64, 1.0]);

/// How much the whole card grows while it stands.
pub(crate) const PUSH: f64 = 1.03;
/// Seconds that words take to leave.
const LEAVE: f64 = 0.28;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        Rect { x0, y0, x1, y1 }
    }
    pub fn w(&self) -> f64 {
        self.x1 - self.x0
    }
    pub fn h(&self) -> f64 {
        self.y1 - self.y0
    }
    pub fn mid(&self) -> [f64; 2] {
        [(self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0]
    }
    /// The parts before and after a share of the width.
    pub fn columns(&self, at: f64, gap: f64) -> (Rect, Rect) {
        let x = self.x0 + self.w() * at;
        (Rect { x1: x - gap / 2.0, ..*self }, Rect { x0: x + gap / 2.0, ..*self })
    }
    pub fn rows(&self, at: f64, gap: f64) -> (Rect, Rect) {
        let y = self.y0 + self.h() * at;
        (Rect { y1: y - gap / 2.0, ..*self }, Rect { y0: y + gap / 2.0, ..*self })
    }
}

/// How a block is set.
pub(crate) struct Style<'a> {
    pub color: &'a str,
    pub loud: &'a str,
    /// Words in the loud colour.
    pub key: Option<std::ops::Range<usize>>,
    /// Every word comes on its own, not line by line.
    pub each: bool,
    /// Seconds at which every word is said.
    pub when: Vec<f64>,
}

pub(crate) struct Board<'a> {
    pub safe: Rect,
    pub w: f64,
    pub h: f64,
    /// Pixels for one unit of a frame whose short side is 1080.
    pub u: f64,
    pub fps: f64,
    /// Frames the card stands.
    pub len: i64,
    /// Frames it is still seen under the next one.
    pub tail: i64,
    /// Words go before the next card, because the ground stays.
    pub leave: bool,
    pub enter: &'static str,
    pub theme: &'a Theme,
    pub tone: Tone,
    /// Seconds before anything comes in.
    pub open: f64,
    /// Spoken words and when they start.
    pub heard: &'a [(String, f64)],
    cursor: usize,
    pub layers: Vec<TitleLayer>,
}

impl<'a> Board<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(size: [f64; 2], fps: f64, len: i64, tail: i64, leave: bool, open: f64, enter: &'static str, theme: &'a Theme, tone: Tone, heard: &'a [(String, f64)]) -> Self {
        let [w, h] = size;
        // Phones cover the top and the bottom of a tall picture with their own buttons.
        let [x, top, bottom] = if h > w * 1.2 { [0.085, 0.12, 0.17] } else { [0.08, 0.1, 0.1] };
        let k = 1.0 / PUSH;
        let safe = Rect::new((-0.5 + x) * w * k, (-0.5 + top) * h * k, (0.5 - x) * w * k, (0.5 - bottom) * h * k);
        let mut b = Board { safe, w, h, u: w.min(h) / 1080.0, fps, len, tail, leave, enter, theme, tone, open, heard, cursor: 0, layers: vec![] };
        let ground = b.tone.ground.clone();
        b.put("solid", [("color", ground.as_str().into())], [0.0, 0.0], 0.0, None, "Ground");
        b
    }

    pub fn tall(&self) -> bool {
        self.h > self.w * 1.2
    }

    /// The largest size a text may have. A tall frame has room for more, and small type leaves half of it empty.
    pub fn most(&self, size: f64) -> f64 {
        if self.tall() { size * 1.4 } else { size }
    }

    pub fn seconds(&self) -> f64 {
        self.len as f64 / self.fps
    }

    fn frames(&self, s: f64) -> i64 {
        (s * self.fps).round() as i64
    }

    /// The last moment at which something may still come in.
    pub fn latest(&self) -> f64 {
        (self.seconds() - LEAVE - 0.7).max(self.open)
    }

    /// When each word of a text is said. Words that are not said come with their neighbours, and without a voice all come at once.
    pub fn when(&mut self, words: &[String]) -> Vec<f64> {
        let mut at: Vec<Option<f64>> = vec![None; words.len()];
        for (i, w) in words.iter().enumerate() {
            let w = norm(w);
            if w.is_empty() {
                continue;
            }
            let near = self.heard.iter().enumerate().skip(self.cursor).take(5 + words.len()).find(|(_, h)| norm(&h.0) == w);
            if let Some((k, h)) = near {
                at[i] = Some(h.1);
                self.cursor = k + 1;
            }
        }
        let (open, latest) = (self.open, self.latest());
        if at.iter().all(Option::is_none) {
            return vec![open; words.len()];
        }
        let mut last = at.iter().flatten().next().copied().unwrap_or(open);
        at.into_iter()
            .map(|t| {
                last = t.unwrap_or(last);
                // A little ahead, so that a word stands when it is heard.
                (last - 0.12).clamp(open, latest)
            })
            .collect()
    }

    pub fn put<const N: usize>(&mut self, kind: &str, params: [(&str, Value); N], at: [f64; 2], from: f64, end: Option<f64>, name: &str) -> &mut NewClip {
        let start = self.frames(from).clamp(0, (self.len - 2).max(0));
        let whole = self.len + if self.leave { 0 } else { self.tail };
        let stop = end.map_or(whole, |e| self.frames(e).min(whole)).max(start + 1);
        let mut clip = NewClip::new(Content::Generator { kind: kind.into() }, start);
        clip.name = name.into();
        clip.duration = Some(stop - start);
        clip.params = params.into_iter().map(|(k, v)| (k.to_string(), Param::from(v))).collect();
        clip.transform.insert("position".into(), Value::from(at.map(round)).into());
        self.layers.push(TitleLayer { track: self.layers.len(), clip });
        &mut self.layers.last_mut().unwrap().clip
    }

    /// A key at some seconds after a layer came in.
    pub fn keys<const N: usize>(&self, list: [(f64, Value, Ease); N]) -> Param {
        keyed(list.map(|(t, v, e)| (self.frames(t), v, e)))
    }

    /// Lets a shape go together with the words when the ground stays.
    pub fn fade_out(&self, clip: &mut NewClip) {
        if !self.leave {
            return;
        }
        let n = clip.duration.unwrap_or(1);
        let f = self.frames(LEAVE).min(n / 2);
        let mut p = clip.transform.remove("opacity").unwrap_or(Param::from(100.0));
        p.set_key((n - f).max(0), Value::Num(100.0), Some(Ease::EaseIn));
        p.set_key(n - 1, Value::Num(0.0), Some(Ease::Linear));
        clip.transform.insert("opacity".into(), p);
    }

    /// A shape that stands from `from` on.
    pub fn shape<const N: usize>(&mut self, kind: &str, params: [(&str, Value); N], at: [f64; 2], from: f64, name: &str) -> usize {
        self.put(kind, params, at, from, None, name);
        let i = self.layers.len() - 1;
        let mut clip = std::mem::replace(&mut self.layers[i].clip, NewClip::new(Content::Null, 0));
        self.fade_out(&mut clip);
        self.layers[i].clip = clip;
        i
    }

    pub fn param(&mut self, layer: usize, key: &str, p: Param) {
        self.layers[layer].clip.params.insert(key.into(), p);
    }

    pub fn move_with(&mut self, layer: usize, key: &str, p: Param) {
        self.layers[layer].clip.transform.insert(key.into(), p);
    }

    /// Moves the layers from `first` on, so that what stands between two heights comes to the middle of a box.
    pub fn centre(&mut self, first: usize, top: f64, bottom: f64, r: &Rect) {
        let by = r.mid()[1] - (top + bottom) / 2.0;
        let down = |v: &mut Value| {
            let [x, y] = v.point();
            *v = Value::from([x, round(y + by)]);
        };
        for l in self.layers.iter_mut().skip(first) {
            if let Some(p) = l.clip.transform.get_mut("position") {
                down(&mut p.value);
                p.keys.iter_mut().for_each(|k| down(&mut k.v));
            }
        }
    }

    /// A straight bar of colour that grows from its left end, or from its top when it stands.
    pub fn rule(&mut self, r: Rect, color: &str, from: f64, time: f64, name: &str) {
        let flat = r.w() >= r.h();
        let ([cx, cy], full) = (r.mid(), [r.w(), r.h()]);
        let none = if flat { [0.5, full[1]] } else { [full[0], 0.5] };
        let start = if flat { [r.x0, cy] } else { [cx, r.y0] };
        let i = self.shape("rectangle", [("color", color.into()), ("size", Value::from(full))], [cx, cy], from, name);
        let time = time.min(self.seconds() - from).max(0.1);
        let (size, pos) = (
            self.keys([(0.0, Value::from(none), GLIDE), (time, Value::from(full), Ease::Linear)]),
            self.keys([(0.0, Value::from(start), GLIDE), (time, Value::from([cx, cy]), Ease::Linear)]),
        );
        self.param(i, "size", size);
        self.move_with(i, "position", pos);
    }

    /// One run of text whose left end, middle or right end is at a point.
    #[allow(clippy::too_many_arguments)]
    fn run(&mut self, text: &str, face: &Face, size: f64, color: &str, side: Side, wrap: f64, at: [f64; 2], from: f64, by: &str) {
        let (leave, enter) = (self.leave, self.enter);
        let time = if by == "word" { 0.5 } else { 0.62 };
        let (time, out) = (self.frames(time).max(1), self.frames(LEAVE).max(1));
        let clip = self.put("title", [("text", text.into()), ("font", face.family.as_str().into()), ("weight", face.weight.into()), ("tracking", face.tracking.into())], at, from, None, "");
        let time = time.min(clip.duration.unwrap_or(1));
        let side = match side {
            Side::Left => "left",
            Side::Center => "center",
            Side::Right => "right",
        };
        for (k, v) in [("size", Value::Num(size)), ("line_height", face.lead.into()), ("color", color.into()), ("align", side.into()), ("hold", "edge".into()), ("wrap", wrap.into())] {
            clip.params.insert(k.into(), v.into());
        }
        for (k, v) in [("anim_in", Value::from(enter)), ("anim_by", if by == "word" { "all" } else { "line" }.into()), ("anim_in_time", (time as f64).into()), ("anim_overlap", 60.0.into())] {
            clip.params.insert(k.into(), v.into());
        }
        if leave {
            clip.params.insert("anim_out".into(), Value::from(if enter == "blur" { "fade" } else { enter }).into());
            clip.params.insert("anim_out_time".into(), (out as f64).into());
        }
    }

    /// Sets a block with its middle at a point. Words of one colour that come together are one layer.
    pub fn set(&mut self, b: &Block, at: [f64; 2], style: &Style) {
        if let Some(wrap) = b.whole {
            let x = match b.side {
                Side::Left => at[0] + b.ink.x0,
                Side::Center => at[0],
                Side::Right => at[0] + b.ink.x1,
            };
            let from = style.when.first().copied().unwrap_or(self.open);
            return self.run(&b.text, &b.face, b.size, style.color, b.side, wrap, [x, at[1]], from, "line");
        }
        let loud = |i: usize| style.key.as_ref().is_some_and(|k| k.contains(&i));
        let time = |i: usize| style.when.get(i).copied().unwrap_or(self.open);
        // Lines that would come at the same moment follow each other.
        let mut runs: Vec<(usize, usize, f64)> = vec![];
        for (i, w) in b.words.iter().enumerate() {
            match runs.last_mut() {
                Some(r) if !style.each && b.words[r.0].line == w.line && loud(r.0) == loud(i) => r.1 = i + 1,
                _ => {
                    let first = b.words.iter().position(|o| o.line == w.line).unwrap_or(i);
                    let step = if style.each { 0.0 } else { 0.09 * w.line as f64 };
                    let t = if style.each { time(i) } else { time(first) };
                    let flat = !style.each && time(0) == time(b.words.len() - 1);
                    runs.push((i, i + 1, if flat { t + step } else { t }));
                }
            }
        }
        for (a, z, t) in runs {
            let text = b.words[a..z].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let color = if loud(a) { style.loud } else { style.color };
            self.run(&text, &b.face, b.size, color, Side::Left, 0.0, [at[0] + b.words[a].x, at[1] + b.words[a].y], t, if style.each { "word" } else { "line" });
        }
    }

    /// Where the middle of a block goes so that its ink starts at the left and the given height. `v` is 0 for the top, 1 for the bottom.
    pub fn place(&self, b: &Block, r: &Rect, side: Side, v: f64) -> [f64; 2] {
        let x = match (side, b.whole.is_some() && b.side == Side::Right) {
            (Side::Center, _) => r.mid()[0] - (b.ink.x0 + b.ink.x1) / 2.0,
            (Side::Left, false) => r.x0 - b.ink.x0,
            _ => r.x1 - b.ink.x1,
        };
        [x, r.y0 - b.ink.y0 + (r.h() - b.ink.h()) * v]
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
