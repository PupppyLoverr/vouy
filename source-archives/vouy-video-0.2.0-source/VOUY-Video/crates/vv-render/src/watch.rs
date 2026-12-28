//! Looks at rendered frames of a sequence for faults that the timeline alone does not show:
//! black frames, one wrong frame at a cut, frames shown twice, and gaps that the picture gives away.
//!
//! It samples: six frames around every cut, and one frame at a coarse step elsewhere, all at a small size.
//! The report says how much that was.

use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use vv_core::{Clip, Content, FrameFill, Id, MediaKind, Param, Project, Rate, Sequence, SequenceSettings, Track, TrackKind};
use vv_frame::Frame;

/// How much may be looked at.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Most frames to render.
    pub frames: usize,
    /// Seconds between looks away from cuts.
    pub step: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { frames: 2400, step: 1.0 }
    }
}

/// The scale at which frames are looked at: the long side becomes about 160 pixels.
pub fn scale(s: &SequenceSettings) -> f32 {
    (160.0 / s.width.max(s.height).max(1) as f32).min(1.0)
}

/// What one frame looks like, small enough to keep for every frame that was looked at.
#[derive(Clone, Debug)]
pub struct Look {
    /// Mean light, 0 to 1.
    pub mean: f32,
    /// The brightest and the darkest cell.
    pub top: f32,
    pub low: f32,
    cells: Vec<f32>,
    /// The colour of every cell, and how many cells lie in a row.
    tints: Vec<[f32; 3]>,
    across: usize,
    /// Black bars above, below, left and right, as parts of the height and the width.
    pub bars: [f32; 4],
}

impl Look {
    pub fn of(f: &Frame) -> Look {
        let (w, h) = f.size();
        let block = w.max(h).div_ceil(48).max(1);
        let (cw, ch) = (w.div_ceil(block), h.div_ceil(block));
        let mut sums = vec![0.0f32; cw * ch];
        let mut counts = vec![0u32; cw * ch];
        let mut tints = vec![[0.0f32; 3]; cw * ch];
        for y in 0..h {
            for (x, p) in f.row(y).iter().enumerate() {
                let v = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
                let i = y / block * cw + x / block;
                sums[i] += if v.is_finite() { v.clamp(0.0, 4.0) } else { 0.0 };
                for k in 0..3 {
                    tints[i][k] += if p[k].is_finite() { p[k].clamp(0.0, 1.0) } else { 0.0 };
                }
                counts[i] += 1;
            }
        }
        let mean = sums.iter().sum::<f32>() / (w * h).max(1) as f32;
        for (t, n) in tints.iter_mut().zip(&counts) {
            *t = t.map(|v| v / (*n).max(1) as f32);
        }
        let cells: Vec<f32> = sums.iter().zip(&counts).map(|(s, n)| s / (*n).max(1) as f32).collect();
        Look { mean, top: cells.iter().copied().fold(0.0, f32::max), low: cells.iter().copied().fold(f32::MAX, f32::min), cells, tints, across: cw, bars: bars(f) }
    }

    /// Black or nearly black all over, or one flat dark grey, as a grade makes of nothing. A night sky with stars is not.
    pub fn black(&self) -> bool {
        self.mean < 0.012 && self.top < 0.05 || self.mean < 0.08 && self.top - self.low < 0.008
    }

    /// Mean difference to another frame, 0 to 1.
    pub fn unlike(&self, o: &Look) -> f32 {
        if self.cells.len() != o.cells.len() || self.cells.is_empty() {
            return 1.0;
        }
        self.cells.iter().zip(&o.cells).map(|(a, b)| (a - b).abs()).sum::<f32>() / self.cells.len() as f32
    }

    /// How far another frame shows the same things, also when they moved: the best match of light and colour over all
    /// moves of up to a sixth of the frame. 1 is the same picture. `third` is a frame from the other side of the cut: what stands still in all three, such as bars or
    /// a title, lies over the shots and says nothing about them.
    pub fn akin(&self, o: &Look, third: &Look) -> f32 {
        if self.tints.len() != o.tints.len() || self.tints.is_empty() || self.across != o.across {
            return 0.0;
        }
        if third.cells.len() != self.cells.len() {
            return 0.0;
        }
        let still: Vec<bool> = (0..self.cells.len()).map(|i| (self.cells[i] - o.cells[i]).abs() < 0.012 && (self.cells[i] - third.cells[i]).abs() < 0.012 && (o.cells[i] - third.cells[i]).abs() < 0.012).collect();
        let (w, h) = (self.across as i64, (self.tints.len() / self.across) as i64);
        let mut best = 0.0f32;
        for dy in -h / 6..=h / 6 {
            for dx in -w / 6..=w / 6 {
                let (mut a, mut b) = (vec![], vec![]);
                for r in 0..h - dy.abs() {
                    for c in 0..w - dx.abs() {
                        let at = |sx: i64, sy: i64| ((r + sy) * w + c + sx) as usize;
                        let (i, j) = (at(dx.max(0), dy.max(0)), at((-dx).max(0), (-dy).max(0)));
                        if !still[i] && !still[j] {
                            a.push(self.tints[i]);
                            b.push(o.tints[j]);
                        }
                    }
                }
                if a.len() * 6 < self.cells.len() {
                    continue;
                }
                let mean = |v: &[[f32; 3]]| [0, 1, 2].map(|k| v.iter().map(|c| c[k]).sum::<f32>() / v.len() as f32);
                let (ma, mb) = (mean(&a), mean(&b));
                let (mut ab, mut aa, mut bb) = (0.0f32, 0.0f32, 0.0f32);
                for (x, y) in a.iter().zip(&b) {
                    for k in 0..3 {
                        let (x, y) = (x[k] - ma[k], y[k] - mb[k]);
                        ab += x * y;
                        aa += x * x;
                        bb += y * y;
                    }
                }
                best = best.max(ab / (aa * bb + 1e-9).sqrt());
            }
        }
        best
    }
}

/// Frames that match this well are one shot, moved a little. Two shots of a film rarely come over 0.6.
const AKIN: f32 = 0.92;

/// How much of the frame is one flat black above, below, left and right. Nothing when all of it is.
pub fn bars(f: &Frame) -> [f32; 4] {
    let (w, h) = f.size();
    let flat = |line: &mut dyn Iterator<Item = [f32; 4]>| {
        let (mut sum, mut n, mut low, mut top) = (0.0f32, 0, f32::MAX, f32::MIN);
        for p in line {
            let v = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
            (sum, n, low, top) = (sum + v, n + 1, low.min(v), top.max(v));
        }
        n > 0 && sum / (n as f32) < 0.1 && top - low < 0.045
    };
    let row = |y: usize| flat(&mut f.row(y).iter().copied());
    let above = (0..h).take_while(|y| row(*y)).count();
    if above == h {
        return [0.0; 4];
    }
    let below = (0..h).rev().take_while(|y| row(*y)).count();
    let column = |x: usize| flat(&mut (above..h - below).map(|y| f.at(x, y)));
    let left = (0..w).take_while(|x| column(*x)).count();
    let right = (0..w - left).rev().map(|x| x + left).take_while(|x| column(*x)).count();
    [above as f32 / h as f32, below as f32 / h as f32, left as f32 / w as f32, right as f32 / w as f32]
}

/// Bars lie in pairs of the same width. What is wider on one side is dark picture.
pub fn pairs(b: [f32; 4]) -> [f32; 2] {
    let pair = |x: f32, y: f32| if (x - y).abs() <= 0.02 && x.min(y) >= 0.03 { x.min(y) } else { 0.0 };
    [pair(b[0], b[1]), pair(b[2], b[3])]
}

/// How words stand out from what is around them in a finished frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stands {
    /// Part of the letters that hardly stand out, 0 to 1.
    pub lost: f32,
    /// Contrast of those letters, or of all when none are lost. 1 is no contrast, 21 is black on white.
    pub contrast: f32,
    /// The letters are light, and so is their ground when it is close to them.
    pub pale: bool,
}

/// Contrast under which letters are hard to read, even large ones.
const FAINT: f32 = 1.8;

/// Judges words of one colour. `film` is the finished frame, and `alone` has only the words on nothing, which tells where the
/// letters are. `other` is the film with the words in another colour: where it is the same as the film, something hides them.
pub fn stands_out(film: &Frame, alone: &Frame, other: Option<&Frame>, color: [f32; 3]) -> Option<Stands> {
    let (w, h) = film.size();
    if alone.size() != (w, h) {
        return None;
    }
    let mut ink = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let c = alone.at(x, y);
            ink[y * w + x] = c[3] > 0.8 && (0..3).all(|k| (c[k] / c[3] - color[k]).abs() < 0.2);
        }
    }
    let all = ink.iter().filter(|i| **i).count();
    if let Some(o) = other.filter(|o| o.size() == (w, h)) {
        for y in 0..h {
            for x in 0..w {
                let (a, b) = (film.at(x, y), o.at(x, y));
                ink[y * w + x] &= (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>() > 0.3;
            }
        }
    }
    let left = ink.iter().filter(|i| **i).count();
    // Words that lie mostly behind something are no words to read.
    if left < 40 || left * 2 < all {
        return None;
    }
    // Red, green and lightness, all as light.
    let light = |p: [f32; 4]| {
        let l = [0, 1, 2].map(|k| p[k].clamp(0.0, 1.0).powf(2.4));
        [l[0], l[1], 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]]
    };
    let add = |to: &mut [f32; 3], l: [f32; 3]| (0..3).for_each(|k| to[k] += l[k]);
    let near = |x: usize, y: usize, r: usize| (y.saturating_sub(r)..(y + r + 1).min(h)).any(|j| ink[j * w + x.saturating_sub(r)..j * w + (x + r + 1).min(w)].iter().any(|i| *i));
    // Each patch of the frame is judged by itself, since a word can lie half on the sky and half on a hill.
    const PATCH: usize = 24;
    let (mut all, mut lost, mut ratios, mut faint, mut paler) = (0usize, 0usize, 0.0f32, 0.0f32, 0usize);
    for py in (0..h).step_by(PATCH) {
        for px in (0..w).step_by(PATCH) {
            let (mut a, mut n, mut b, mut m, mut far, mut o) = ([0.0f32; 3], 0usize, [0.0f32; 3], 0usize, [0.0f32; 3], 0usize);
            let patch = || (py..(py + PATCH).min(h)).flat_map(|y| (px..(px + PATCH).min(w)).map(move |x| (x, y)));
            if patch().filter(|(x, y)| ink[y * w + x]).count() < 6 {
                continue;
            }
            for (x, y) in patch() {
                if ink[y * w + x] {
                    add(&mut a, light(film.at(x, y)));
                    n += 1;
                } else if near(x, y, 5) && !near(x, y, 1) {
                    add(&mut b, light(film.at(x, y)));
                    m += 1;
                } else if !near(x, y, 7) {
                    add(&mut far, light(film.at(x, y)));
                    o += 1;
                }
            }
            // A patch inside a big letter has no ground.
            if m < 6 {
                continue;
            }
            let a = a.map(|v| v / n as f32);
            // Red words on a grey picture differ in colour and not in lightness, and are read well. Two pale colours are not.
            let against = |b: [f32; 3], n: usize| {
                let r = [0, 1, 2].map(|k| (a[k].max(b[k] / n as f32) + 0.05) / (a[k].min(b[k] / n as f32) + 0.05));
                if a[2].max(b[2] / n as f32) < 0.4 { r[0].max(r[1]).max(r[2]) } else { r[2] }
            };
            // Letters made of dots or with a glow have their own light around them, and stand out from what lies further away.
            let ratio = against(b, m).max(if o >= 24 { against(far, o) } else { 1.0 });
            all += n;
            ratios += ratio * n as f32;
            paler += if a[2] > 0.18 { n } else { 0 };
            if ratio < FAINT {
                lost += n;
                faint += ratio * n as f32;
            }
        }
    }
    (all > 0).then(|| Stands { lost: lost as f32 / all as f32, contrast: if lost > 0 { faint / lost as f32 } else { ratios / all as f32 }, pale: paler * 2 >= all })
}

/// An empty picture of this many seconds inside a film is a missing shot, unless something says that it is meant.
pub const MISSING_SHOT: f64 = 2.0;

/// Whether a marker at the frames `[a, b)` says that an empty picture there is meant.
pub fn black_is_marked(s: &Sequence, a: i64, b: i64) -> bool {
    let says = |t: &str| t.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w.to_lowercase().as_str(), "black" | "blackout" | "blank" | "empty" | "pause" | "silence" | "dark"));
    s.markers.iter().any(|m| m.frame < b && m.frame + m.duration.max(1) > a && (says(&m.name) || says(&m.note)))
}

/// One fault in the picture.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fault {
    pub frame: i64,
    /// black, flash_frame, repeated_frame, frozen or gap.
    pub kind: &'static str,
    pub message: String,
    /// Viewers will notice it.
    pub serious: bool,
    /// How many frames it lasts.
    pub frames: i64,
}

/// What was looked at and what was found.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub faults: Vec<Fault>,
    /// Frames that were rendered.
    pub frames: usize,
    /// Size of the rendered frames.
    pub size: (usize, usize),
    /// Cuts that were looked at, and all cuts of the film, with those inside nested sequences.
    pub cuts: usize,
    pub cuts_in_film: usize,
    /// Seconds between looks away from cuts.
    pub step: f64,
    /// The black bars of every frame that was looked at, see [`pairs`]. None for a black frame.
    #[serde(skip)]
    pub bars: Vec<(i64, Option<[f32; 2]>)>,
}

/// A clip that draws a picture of its own.
fn draws(c: &Clip) -> bool {
    c.enabled && !matches!(c.content, Content::Adjustment | Content::Camera | Content::Null | Content::Caption { .. })
}

fn shown(s: &Sequence) -> impl Iterator<Item = &std::sync::Arc<Track>> {
    s.visible_tracks().filter(|t| t.kind == TrackKind::Video)
}

/// How a clip shows another sequence, at any speed and backwards.
struct Through<'a> {
    shows: &'a Sequence,
    start: i64,
    frames: i64,
    map: vv_core::TimeMap,
    backwards: bool,
}

impl<'a> Through<'a> {
    fn of(p: &'a Project, c: &Clip, rate: Rate) -> Option<Through<'a>> {
        let Content::Sequence { sequence } = c.content else { return None };
        let shows = p.sequence(sequence).filter(|_| c.enabled)?;
        Some(Through { shows, start: c.start, frames: c.duration, map: c.time_map(rate), backwards: c.speed.reverse })
    }

    /// The frame of the inner sequence that is seen at a frame of the outer one. It is the one that the renderer takes.
    fn at(&self, frame: i64) -> i64 {
        (self.map.at((frame - self.start) as f64) * self.shows.settings.rate.fps() + 0.02).floor() as i64
    }

    /// The first outer frame that lies behind a cut at `edge`, when the cut is inside the clip.
    fn cut(&self, edge: i64) -> Option<i64> {
        let past = |f: i64| if self.backwards { self.at(f) < edge } else { self.at(f) >= edge };
        let (mut no, mut yes) = (self.start, self.start + self.frames - 1);
        if past(no) || !past(yes) {
            return None;
        }
        while yes - no > 1 {
            let mid = no + (yes - no) / 2;
            if past(mid) { yes = mid } else { no = mid }
        }
        Some(yes)
    }

    /// The inner frames that pass while the outer frames `[a, b)` are seen, in the order of the inner sequence.
    fn part(&self, a: i64, b: i64) -> (i64, i64) {
        let (x, y) = (self.at(a), self.at((b - 1).max(a)));
        (x.min(y), x.max(y) + 1)
    }
}

/// The sequence that a clip shows, and the frame of it that is seen at a frame of the clip's own sequence.
fn nested<'a>(p: &'a Project, c: &Clip, rate: Rate, frame: i64) -> Option<(&'a Sequence, i64)> {
    let t = Through::of(p, c, rate)?;
    Some((t.shows, t.at(frame)))
}

/// Frames where a clip or a transition starts or ends, with true for those inside nested sequences.
pub fn cuts(p: &Project, s: &Sequence) -> Vec<(i64, bool)> {
    let end = s.duration();
    let mut found: BTreeMap<i64, bool> = BTreeMap::new();
    let mut add = |f: i64, inner: bool| {
        if f > 0 && f < end {
            let e = found.entry(f).or_insert(inner);
            *e = *e && inner;
        }
    };
    for t in shown(s) {
        for c in t.clips.iter().filter(|c| c.enabled) {
            add(c.start, false);
            add(c.end(), false);
            inside(p, c, s.settings.rate, &Some, 1, &mut |f| add(f, true));
        }
        for (a, b) in t.transitions.iter().filter_map(|x| t.transition_span(x)) {
            add(a, false);
            add(b, false);
        }
    }
    found.into_iter().collect()
}

/// Cuts of the sequence that a clip shows, as frames of the outermost sequence. `out` finds them from frames of the clip's own.
fn inside(p: &Project, c: &Clip, rate: Rate, out: &dyn Fn(i64) -> Option<i64>, depth: usize, add: &mut dyn FnMut(i64)) {
    let Some(t) = Through::of(p, c, rate).filter(|_| depth <= 3) else { return };
    let map = |edge: i64| t.cut(edge).and_then(out);
    let mut last = None;
    for track in shown(t.shows) {
        for x in track.clips.iter().filter(|x| x.enabled) {
            for e in [x.start, x.end()] {
                // Most clips start where another ends.
                if last.replace(e) != Some(e)
                    && let Some(f) = map(e)
                {
                    add(f);
                }
            }
            inside(p, x, t.shows.settings.rate, &map, depth + 1, add);
        }
    }
}

/// The clip on the highest track that ends, or starts, at a frame.
fn edge(s: &Sequence, frame: i64, ends: bool) -> Option<&Clip> {
    shown(s).filter_map(|t| t.clips.iter().find(|c| draws(c) && if ends { c.end() == frame } else { c.start == frame })).last().map(|c| &**c)
}

/// The same, also for a cut that lies inside a nested sequence.
fn cut_clip<'a>(p: &'a Project, s: &'a Sequence, frame: i64, ends: bool, depth: usize) -> Option<&'a Clip> {
    if let Some(c) = edge(s, frame, ends) {
        return Some(c);
    }
    let on = if ends { frame - 1 } else { frame };
    let inner = |c: &Clip| {
        let t = Through::of(p, c, s.settings.rate).filter(|_| c.start < frame && c.end() > frame)?;
        // Played fast, some inner frames pass between two outer ones. Played backwards, what starts there ends here.
        let (a, b) = (t.at(frame - 1), t.at(frame));
        let ends = ends != t.backwards;
        (a.min(b) + 1..=a.max(b)).take(16).filter_map(|e| cut_clip(p, t.shows, e, ends, depth + 1)).next()
    };
    shown(s).filter(|_| depth < 3).filter_map(|t| t.clip_at(on)).filter_map(|c| inner(c)).last()
}

fn footage(p: &Project, c: &Clip) -> bool {
    match &c.content {
        Content::Media { media } => p.media(*media).is_some_and(|m| m.kind == MediaKind::Video),
        Content::Multicam { .. } => true,
        _ => false,
    }
}

/// Frames repeat by design: a freeze, slow motion, or a source with fewer frames a second than the sequence.
fn holds(p: &Project, c: &Clip, rate: Rate) -> bool {
    let slow = match &c.content {
        Content::Media { media } => p.media(*media).is_some_and(|m| m.kind == MediaKind::Video && m.info.rate.fps() * c.speed.rate < rate.fps() * 0.99),
        Content::Sequence { sequence } => p.sequence(*sequence).is_some_and(|n| n.settings.rate.fps() * c.speed.rate < rate.fps() * 0.99),
        _ => c.speed.rate < 0.99,
    };
    c.speed.freeze || slow || c.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty())
}

/// Something that is shown at a frame holds its frames by design, also inside nested sequences.
fn holding(p: &Project, s: &Sequence, frame: i64, depth: usize) -> bool {
    let rate = s.settings.rate;
    shown(s).filter_map(|t| t.clip_at(frame)).any(|c| c.enabled && (holds(p, c, rate) || depth < 3 && nested(p, c, rate, frame).is_some_and(|(n, i)| holding(p, n, i, depth + 1))))
}

/// A clip that goes on after the last frame of its source.
fn outruns(p: &Project, c: &Clip, rate: Rate) -> bool {
    let Content::Media { media } = c.content else { return false };
    let Some(m) = p.media(media).filter(|m| m.kind == MediaKind::Video && m.info.duration > 0.0) else { return false };
    let map = c.time_map(rate);
    let reach = map.at(0.0).max(map.at((c.duration - 1).max(0) as f64));
    reach >= m.info.duration + 0.5 / m.info.rate.fps().max(1.0)
}

/// A setting of the clip moves fast at a frame: a pop, a whip or a quick fade.
fn animated(c: &Clip, frame: i64, fps: f64) -> bool {
    let local = (frame - c.start) as f64;
    let fast = |q: &Param| {
        let keys: Vec<Vec<f64>> = q.keys.iter().map(|k| k.v.list()).collect();
        let width = keys.iter().map(Vec::len).min().unwrap_or(0);
        let range = (0..width).map(|i| keys.iter().map(|k| k[i]).fold(f64::MIN, f64::max) - keys.iter().map(|k| k[i]).fold(f64::MAX, f64::min)).fold(0.0, f64::max);
        let step = |a: f64, b: f64| q.at(a, fps).list().iter().zip(q.at(b, fps).list()).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
        keys.len() >= 2 && range > 0.0 && step(local - 1.0, local).max(step(local, local + 1.0)) > 0.03 * range
    };
    [&c.transform, &c.params].into_iter().chain(c.effects.iter().map(|e| &e.params)).chain(c.masks.iter().map(|m| &m.params)).flat_map(|m| m.values()).any(fast)
}

/// One frame that stands out is meant: it is the first or last frame of a clip that pops, whips or lasts a few frames only, or a
/// transition runs there.
fn meant(p: &Project, s: &Sequence, frame: i64, depth: usize) -> bool {
    let rate = s.settings.rate;
    let brief = rate.frames(0.15).max(3);
    shown(s).any(|t| {
        t.transition_at(frame).is_some()
            || t.clip_at(frame).is_some_and(|c| {
                let at_edge = c.start == frame || c.end() == frame + 1;
                c.enabled && (c.duration <= brief || at_edge && animated(c, frame, rate.fps()) || depth < 3 && nested(p, c, rate, frame).is_some_and(|(n, i)| meant(p, n, i, depth + 1)))
            })
    })
}

fn plural(n: i64, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// `'a', 'b' and 'c'`, and no more than three names.
fn names(clips: &[&Clip]) -> String {
    let mut v: Vec<String> = clips.iter().take(3).map(|c| format!("'{}'", c.name)).collect();
    if clips.len() > 3 {
        v.push(format!("{} more", clips.len() - 3));
    }
    match v.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => v.concat(),
    }
}

/// A picture that fills the frame, or was meant to: footage, a photo, a sequence, a drawn background. Text and shapes lie on it.
fn fills(p: &Project, c: &Clip) -> bool {
    draws(c) && !c.is_graphic() && p.title_of(c).is_none()
}

/// Whether only the background is there, also inside nested sequences. What lies over the hole and goes on on both sides, such
/// as bars, does not fill it: were it a whole picture, nothing would be seen of the hole.
fn empty(p: &Project, s: &Sequence, frame: i64, depth: usize) -> bool {
    let hollow = |c: &Clip| depth < 3 && nested(p, c, s.settings.rate, frame).is_some_and(|(n, i)| empty(p, n, i, depth + 1));
    let tracks: Vec<_> = shown(s).map(|t| (t, t.clip_at(frame).filter(|c| fills(p, c)))).collect();
    let edge = |t: &Track| t.clips.iter().any(|c| fills(p, c) && ((frame - 3..=frame).contains(&c.end()) || (frame + 1..=frame + 3).contains(&c.start)));
    let top = tracks.iter().rposition(|(t, c)| c.map_or_else(|| edge(t), |c| hollow(c))).map_or(tracks.len(), |i| i + 1);
    tracks[..top].iter().filter_map(|t| t.1).all(|c| hollow(c))
}

/// Which clips leave the frames `[a, b)` empty, as far as the timeline tells, also inside nested sequences. `of` chooses the clips.
fn hole(p: &Project, s: &Sequence, a: i64, b: i64, depth: usize, of: &dyn Fn(&Clip) -> bool) -> Option<String> {
    let all = || shown(s).flat_map(|t| t.clips.iter()).map(|c| &**c).filter(|c| of(c));
    let ended: Vec<&Clip> = all().filter(|c| c.end() == a).collect();
    let next: Vec<&Clip> = all().filter(|c| c.start == b).collect();
    let verb = if ended.len() == 1 { "ends" } else { "end" };
    let early = plural(b - a, "frame", "frames");
    match (ended.is_empty(), next.as_slice()) {
        (false, [y]) => return Some(format!("{} {verb} {early} before '{}' starts", names(&ended), y.name)),
        (false, [_, ..]) => return Some(format!("{} {verb} {early} before the next clips start", names(&ended))),
        (false, []) if depth > 0 && s.duration() == b => return Some(format!("{} {verb} {early} before the sequence does", names(&ended))),
        _ => {}
    }
    let rate = s.settings.rate;
    let inner = |c: &Clip| {
        let t = Through::of(p, c, rate)?;
        let (i, j) = t.part(a, b);
        let found = hole(p, t.shows, i, j, depth + 1, of).or_else(|| {
            // At another speed the outer frames show the hole in part or a little more than it.
            if c.speed.is_normal() {
                return None;
            }
            let near = || shown(t.shows).flat_map(|t| t.clips.iter()).map(|c| &**c).filter(|c| of(c));
            let from = near().map(Clip::end).filter(|e| (i - 8..j).contains(e)).max()?;
            let to = near().map(|c| c.start).filter(|e| *e > from && *e <= j + 8).min()?;
            hole(p, t.shows, from, to, depth + 1, of)
        })?;
        Some(format!("inside '{}', {found}", c.name))
    };
    shown(s).filter(|_| depth < 3).filter_map(|t| t.clip_at(a)).filter(|c| draws(c)).filter_map(|c| inner(c)).last()
}

/// How many frames in a row show one frame of a slowed sequence.
fn stands(p: &Project, s: &Sequence, frame: i64) -> i64 {
    let slow = |c: &Clip| {
        let t = Through::of(p, c, s.settings.rate)?;
        let step = t.map.rate_at((frame - c.start) as f64).abs() * t.shows.settings.rate.fps() / s.settings.rate.fps();
        (step > 0.05).then(|| (1.0 / step - 1e-6).ceil() as i64)
    };
    shown(s).filter_map(|t| t.clip_at(frame)).filter_map(|c| slow(c)).max().unwrap_or(1).clamp(1, 12)
}

/// Frames next to a cut that show a mix of two inner ones, because a slowed sequence fills the frames between.
fn mixed(p: &Project, s: &Sequence, frame: i64) -> i64 {
    let fills = shown(s).filter_map(|t| t.clip_at(frame)).any(|c| c.speed.fill != FrameFill::Nearest && matches!(c.content, Content::Sequence { .. }));
    if fills { stands(p, s, frame) - 1 } else { 0 }
}

/// The file that the lowest footage at a frame comes from, and the second of it that is seen.
fn footage_at(p: &Project, s: &Sequence, frame: i64, depth: usize) -> Option<(Id, f64)> {
    let rate = s.settings.rate;
    shown(s).filter_map(|t| t.clip_at(frame)).filter(|c| draws(c)).find_map(|c| match &c.content {
        Content::Media { media } => p.media(*media).filter(|m| m.kind == MediaKind::Video).map(|m| (m.id, c.time_map(rate).at((frame - c.start) as f64))),
        Content::Sequence { .. } if depth < 3 => nested(p, c, rate, frame).and_then(|(n, i)| footage_at(p, n, i, depth + 1)),
        _ => None,
    })
}

/// The files whose pictures are seen at a frame, with the second of each that is seen.
pub fn files_at(p: &Project, s: &Sequence, frame: i64) -> Vec<(Id, f64)> {
    fn go(p: &Project, s: &Sequence, frame: i64, depth: usize, v: &mut Vec<(Id, f64)>) {
        let rate = s.settings.rate;
        for c in shown(s).filter_map(|t| t.clip_at(frame)).filter(|c| draws(c)) {
            match &c.content {
                Content::Media { media } => v.push((*media, c.time_map(rate).at((frame - c.start) as f64))),
                Content::Sequence { .. } if depth < 3 => {
                    if let Some((n, i)) = nested(p, c, rate, frame) {
                        go(p, n, i, depth + 1, v);
                    }
                }
                _ => {}
            }
        }
    }
    let mut v = vec![];
    go(p, s, frame, 0, &mut v);
    v
}

/// `1:06.875`, exact to the frame.
pub fn place(rate: Rate, frame: i64) -> String {
    let t = rate.seconds(frame.max(0));
    let m = (t / 60.0).floor();
    format!("{}:{:06.3}", m as i64, t - m * 60.0)
}

struct Seen<'a> {
    looks: BTreeMap<i64, Look>,
    render: &'a (dyn Fn(i64) -> Frame + Sync),
    end: i64,
    size: (usize, usize),
}

impl Seen<'_> {
    fn look(&mut self, f: i64) -> &Look {
        let f = f.clamp(0, self.end - 1);
        if !self.looks.contains_key(&f) {
            let pic = (self.render)(f);
            self.size = pic.size();
            self.looks.insert(f, Look::of(&pic));
        }
        &self.looks[&f]
    }

    fn black(&mut self, f: i64) -> bool {
        self.look(f).black()
    }

    fn unlike(&mut self, a: i64, b: i64) -> f32 {
        let x = self.look(a).clone();
        x.unlike(self.look(b))
    }

    fn akin(&mut self, a: i64, b: i64, third: i64) -> f32 {
        let (x, y) = (self.look(a).clone(), self.look(b).clone());
        x.akin(&y, self.look(third))
    }

    /// How much the picture moves from a frame on, one way or the other. Footage with fewer frames a second than the film
    /// shows some of them twice, and that is no rest. Grain laid over the film makes the two differ a little.
    fn pace(&mut self, f: i64, way: i64, cut: &dyn Fn(i64) -> bool) -> f32 {
        let first = self.unlike(f, f + way);
        let (a, b) = (f + way, f + 2 * way);
        if !(1..self.end - 1).contains(&b) || cut(a.max(b)) {
            return first;
        }
        let second = self.unlike(a, b);
        if first < 0.3 * second { second } else { first }
    }

    fn mean(&mut self, f: i64) -> f32 {
        self.look(f).mean
    }

    /// The first frame after `no` for which `is` holds, when it does not hold at `no` and holds at `yes`.
    fn first(&mut self, mut no: i64, mut yes: i64, is: &dyn Fn(&mut Self, i64) -> bool) -> i64 {
        while (yes - no).abs() > 1 {
            let mid = no + (yes - no) / 2;
            if is(self, mid) { yes = mid } else { no = mid }
        }
        yes
    }
}

/// Renders samples of a sequence through `render` and reports what looks wrong. None when `go_on` said stop.
/// `render` gets a frame number and returns the finished picture at a small size, see [`scale`].
pub fn film(p: &Project, sequence: Id, limits: Limits, render: &(dyn Fn(i64) -> Frame + Sync), go_on: &(dyn Fn(f64) -> bool + Sync)) -> Option<Report> {
    film_with(p, sequence, limits, &|| usize::MAX, render, go_on)
}

/// Frames that one thread draws in one go.
const TOGETHER: usize = 24;

/// Like [`film`]. `hands` says how many threads may draw at the moment, so that something in front can have the rest.
pub fn film_with(
    p: &Project,
    sequence: Id,
    limits: Limits,
    hands: &(dyn Fn() -> usize + Sync),
    render: &(dyn Fn(i64) -> Frame + Sync),
    go_on: &(dyn Fn(f64) -> bool + Sync),
) -> Option<Report> {
    let Some(s) = p.sequence(sequence) else { return Some(Report::default()) };
    let (end, rate) = (s.duration(), s.settings.rate);
    if end == 0 {
        return Some(Report::default());
    }
    let all = cuts(p, s);
    // Cuts of the sequence itself come first when there are too many.
    let room = (limits.frames.max(40) * 3 / 4 / 6).max(1);
    let thin = |v: Vec<i64>, n: usize| -> Vec<i64> {
        if v.len() <= n { v } else { (0..n).map(|i| v[i * v.len() / n]).collect() }
    };
    let part = |inner: bool| all.iter().filter(|c| c.1 == inner).map(|c| c.0).collect::<Vec<i64>>();
    let own = thin(part(false), room);
    let mut kept = thin(part(true), room - own.len());
    kept.extend(&own);
    kept.sort();
    let left = limits.frames.max(40).saturating_sub(kept.len() * 6).max(10) as i64 - 1;
    let step = rate.frames(limits.step).max(1).max((end + left - 1) / left);
    let mut wanted: Vec<i64> = kept.iter().flat_map(|c| c - 3..c + 3).chain((0..end).step_by(step as usize)).chain([end - 1]).map(|f| f.clamp(0, end - 1)).collect();
    wanted.sort();
    wanted.dedup();
    let (done, stop, size) = (AtomicUsize::new(0), AtomicBool::new(false), parking_lot::Mutex::new((0, 0)));
    let total = wanted.len();
    // Frames that come from one part of a file are drawn one after another, wherever the film shows them. A decoder then goes
    // through the file once instead of jumping back and forth.
    wanted.sort_by_cached_key(|f| footage_at(p, s, *f, 0).map_or((0, 0), |(m, t)| (m, (t * 1000.0) as i64)));
    let (next, looks) = (AtomicUsize::new(0), parking_lot::Mutex::new(BTreeMap::new()));
    let work = |me: usize| {
        loop {
            // Threads over the number allowed now stand aside until the next look.
            while me > 0 && me >= hands() && next.load(Ordering::Relaxed) < total && !stop.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let from = next.fetch_add(TOGETHER, Ordering::Relaxed);
            for f in wanted.iter().skip(from).take(TOGETHER) {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let pic = render(*f);
                *size.lock() = pic.size();
                looks.lock().insert(*f, Look::of(&pic));
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n % 16 == 0 && !go_on(n as f64 / total as f64) {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            if from >= total {
                return;
            }
        }
    };
    // Threads of its own, so that the picture in front does not wait behind a hundred frames of a film.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
    match rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("watch-{i}")).build() {
        Ok(pool) => drop(pool.broadcast(|c| work(c.index()))),
        Err(_) => work(0),
    }
    let looks = looks.into_inner();
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let mut seen = Seen { looks, render, end, size: size.into_inner() };
    let mut faults = vec![];
    let dark = black_runs(p, s, &mut seen, &mut faults);
    let in_black = |f: i64| dark.iter().any(|(a, b)| f >= *a - 1 && f <= *b);
    flashes(p, s, &kept, &all, &mut seen, &in_black, &mut faults);
    repeats(p, s, &kept, &mut seen, &in_black, &mut faults);
    bare(p, s, &kept, &mut seen, &mut faults);
    slivers(p, s, &mut seen, &mut faults);
    faults.sort_by(|a, b| a.frame.cmp(&b.frame).then(b.serious.cmp(&a.serious)));
    let bars = seen.looks.iter().map(|(f, l)| (*f, (!l.black()).then(|| pairs(l.bars)))).collect();
    Some(Report { faults, bars, frames: seen.looks.len(), size: seen.size, cuts: kept.len(), cuts_in_film: all.len(), step: rate.seconds(step) })
}

/// Black that starts and ends with a hard cut inside the film. Returns every such run as `[start, end)`.
fn black_runs(p: &Project, s: &Sequence, seen: &mut Seen, faults: &mut Vec<Fault>) -> Vec<(i64, i64)> {
    let rate = s.settings.rate;
    let frames: Vec<(i64, bool)> = seen.looks.iter().map(|(f, l)| (*f, l.black())).collect();
    let mut runs = vec![];
    let mut i = 0;
    while i < frames.len() {
        if !frames[i].1 {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < frames.len() && frames[j + 1].1 {
            j += 1;
        }
        // Black at the very start or end of a film is normal.
        if i > 0 && j + 1 < frames.len() {
            let a = seen.first(frames[i - 1].0, frames[i].0, &|s, f| s.black(f));
            let b = seen.first(frames[j].0, frames[j + 1].0, &|s, f| !s.black(f));
            // A fade gets darker frame by frame, so its last frame is dim or much darker than the one before. A cut is neither.
            let dark = seen.mean(a);
            let hard = |seen: &mut Seen, near: i64, next: i64| {
                let (m, n) = (seen.mean(near), seen.mean(next));
                m >= 0.02 && m >= dark + 0.015 && m >= 0.75 * n
            };
            let soft = mixed(p, s, a);
            if hard(seen, a - 1 - soft, a - 2 - soft) && hard(seen, b + soft, b + 1 + soft) {
                let n = b - a;
                let short = n <= rate.frames(0.5).max(2);
                let many = plural(n, "black frame", "black frames");
                // A black card that someone laid there starts or ends with the black.
                let solid = |c: &&Clip| matches!(&c.content, Content::Generator { kind } if kind == "solid");
                let card = shown(s).filter_map(|t| t.clip_at(a)).map(|c| &**c).find(|c| draws(c) && solid(c) && c.end() >= b && (c.end() == b || c.start == a));
                let (message, serious) = match (card, short) {
                    (Some(c), _) => (format!("{many} at {}, drawn by '{}'. Check that this is meant.", place(rate, a), c.name), false),
                    // Nobody laid black there and nothing says that it is meant, so a shot is missing.
                    (None, false) if rate.seconds(n) >= MISSING_SHOT - 1e-6 && !black_is_marked(s, a, b) && hole(p, s, a, b, 0, &draws).is_some() => {
                        let h = hole(p, s, a, b, 0, &draws).unwrap_or_default();
                        (format!("Nothing is on screen for {:.1} s at {}: {h}. A shot is missing. If the black is meant, put a marker named 'black' there.", rate.seconds(n), place(rate, a)), true)
                    }
                    (None, false) => (format!("The picture cuts to black for {:.1} s at {} and cuts back. Check that this is meant.", rate.seconds(n), place(rate, a)), false),
                    (None, true) => match hole(p, s, a, b, 0, &draws) {
                        Some(h) => (format!("{many} at {}: {h}. Close the hole: let the clip before run longer, or start the next one earlier.", place(rate, a)), true),
                        None => (format!("{many} at {}. No clip edge explains it. Look at what is shown there.", place(rate, a)), true),
                    },
                };
                faults.push(Fault { frame: a, kind: "black", message, serious, frames: n });
                runs.push((a, b));
            }
        }
        i = j + 1;
    }
    runs
}

/// One frame that is unlike both neighbours.
fn flashes(p: &Project, s: &Sequence, kept: &[i64], all: &[(i64, bool)], seen: &mut Seen, in_black: &dyn Fn(i64) -> bool, faults: &mut Vec<Fault>) {
    const STRONG: f32 = 0.03;
    let rate = s.settings.rate;
    let mut told = -10;
    for c in kept {
        for f in c - 2..c + 2 {
            if f < 1 || f + 1 >= seen.end || f <= told || in_black(f) || seen.black(f) {
                continue;
            }
            let d1 = seen.unlike(f - 1, f);
            if d1 < STRONG {
                continue;
            }
            // In a slowed sequence one frame stands for some of the film's.
            let (mut g, most) = (f, f + stands(p, s, f) - 1);
            while g < most && g + 2 < seen.end && seen.unlike(g, g + 1) < 1e-3 {
                g += 1;
            }
            let d2 = seen.unlike(g, g + 1);
            if d2 < STRONG {
                continue;
            }
            let across = seen.unlike(f - 1, g + 1);
            // A frame that lies between its neighbours is a step of a quick fade or move, not a wrong frame. A hole in the
            // picture is wrong whatever its light, and shows a background that is darker than one shot and lighter than the other.
            if across > 0.9 * (d1 + d2) && hole(p, s, f, g + 1, 0, &|c| fills(p, c)).is_none() {
                continue;
            }
            let alike = across < 0.35 * d1.min(d2);
            let cut = |at: i64| all.binary_search_by_key(&at, |c| c.0).is_ok();
            let calm = f >= 2 && g + 2 < seen.end && seen.pace(f - 1, -1, &cut) < 0.4 * d1 && seen.pace(g + 1, 1, &cut) < 0.4 * d2;
            if !alike && !calm || meant(p, s, f, 0) {
                continue;
            }
            // A camera that rests and starts to move in the last frame shows the same things in another place. The frame of
            // another shot does not.
            if !alike && hole(p, s, f, g + 1, 0, &|c| fills(p, c)).is_none() && (!cut(f) && seen.akin(f - 1, f, g + 1) >= AKIN || !cut(g + 1) && seen.akin(g, g + 1, f - 1) >= AKIN) {
                continue;
            }
            told = g;
            let n = g - f + 1;
            let source = |c: &Clip, what: &str| if footage(p, c) && !alike { format!(" Its source may {what}.") } else { String::new() };
            let what = match (hole(p, s, f, g + 1, 0, &draws), edge(s, f, false), edge(s, g + 1, true)) {
                (Some(h), ..) => format!(": {h}. Close the hole."),
                (_, Some(y), _) => format!(". It is the first frame of '{}'.{}", y.name, source(y, "start one frame early, in another shot")),
                (_, _, Some(x)) => format!(". It is the last frame of '{}'.{}", x.name, source(x, "run one frame into another shot")),
                _ => ".".into(),
            };
            let at = place(rate, f);
            let message = if n == 1 { format!("One frame at {at} is unlike the frames before and after it{what}") } else { format!("{n} frames at {at} are unlike the frames before and after them{what}") };
            faults.push(Fault { frame: f, kind: "flash_frame", message, serious: true, frames: n });
        }
    }
}

/// A frame of footage shown twice next to a cut, and footage that is over before its clip and stands still.
fn repeats(p: &Project, s: &Sequence, kept: &[i64], seen: &mut Seen, in_black: &dyn Fn(i64) -> bool, faults: &mut Vec<Fault>) {
    const MOVES: f32 = 0.0015;
    let rate = s.settings.rate;
    for &c in kept {
        if c < 4 || c + 4 > seen.end || (c - 4..c + 4).any(|f| in_black(f) || seen.looks.get(&f).is_some_and(|l| l.black())) {
            continue;
        }
        // The pair next to the cut, the frame before the pair and the one before that, and the side.
        for (a, b, far, further, before) in [(c - 2, c - 1, c - 3, c - 4, true), (c + 1, c, c + 2, c + 3, false)] {
            let Some(x) = cut_clip(p, s, c, before, 0).filter(|x| footage(p, x)) else { continue };
            if holding(p, s, if before { c - 1 } else { c }, 0) {
                continue;
            }
            let (same, moved) = (seen.unlike(a, b), seen.unlike(far, a));
            if moved >= MOVES && same < 0.08 * moved {
                // Every other frame alike means the source was made that way.
                if seen.unlike(further, far) < 0.08 * moved {
                    continue;
                }
                let which = if before { "last frame of '{}' before" } else { "first frame of '{}' after" }.replace("{}", &x.name);
                faults.push(Fault { frame: if before { c - 1 } else { c }, kind: "repeated_frame", message: format!("The {which} the cut at {} is shown twice.", place(rate, c)), serious: true, frames: 1 });
            } else if same < 1e-4 && moved < 1e-4 && x.end() - x.start > 4 && edge(s, c, before).is_some_and(|e| e.id == x.id) && outruns(p, x, rate) {
                // The source is over and its last frame is held. Find out since when, by looking further and further into the clip.
                let last = if before { c - 1 } else { c };
                let reach = |k: i64| if before { last - k } else { last + k };
                let within = |f: i64| f >= x.start && f < x.end();
                let mut k = 4;
                while within(reach(k)) && seen.unlike(reach(k), last) < 1e-4 {
                    k *= 2;
                }
                if !within(reach(k)) {
                    k = if before { last - x.start } else { x.end() - 1 - last };
                    if seen.unlike(reach(k), last) < 1e-4 {
                        continue;
                    }
                }
                let turn = seen.first(reach(k), last, &|s, f| s.unlike(f, last) < 1e-4);
                let n = (turn - last).abs() + 1;
                let (which, place) = (if before { "last" } else { "first" }, place(rate, turn.min(last)));
                let message = format!("'{}' stands still for its {which} {} at {place}: its source is over before the clip is. Trim the clip to the source.", x.name, plural(n, "frame", "frames"));
                faults.push(Fault { frame: turn.min(last), kind: "frozen", message, serious: true, frames: n });
            }
        }
    }
}

/// Two or three frames at a cut that show the background because no picture lies there. Clips on two tracks can leave them.
fn bare(p: &Project, s: &Sequence, kept: &[i64], seen: &mut Seen, faults: &mut Vec<Fault>) {
    let rate = s.settings.rate;
    for w in kept.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = b - a;
        if n < 2 || n > rate.frames(0.12).max(2) || a < 2 || b + 1 >= seen.end || faults.iter().any(|f| f.frame < b && f.frame + f.frames > a) {
            continue;
        }
        let Some(h) = hole(p, s, a, b, 0, &|c| fills(p, c)).filter(|_| (a..b).all(|f| empty(p, s, f, 0))) else { continue };
        let (d1, d2) = (seen.unlike(a - 1, a), seen.unlike(b - 1, b));
        // The picture stands still in the hole and jumps on both sides of it, more than it moves anyway.
        let still = (a..b - 1).all(|f| seen.unlike(f, f + 1) < 0.25 * d1.min(d2));
        let calm = seen.unlike(a - 2, a - 1) < 0.4 * d1 && seen.unlike(b, b + 1) < 0.4 * d2;
        if d1 < 0.03 || d2 < 0.03 || !still || !calm || (a..b).any(|f| meant(p, s, f, 0)) {
            continue;
        }
        let message = format!("{} at {} show the background: {h}. Close the hole.", plural(n, "frame", "frames"), place(rate, a));
        faults.push(Fault { frame: a, kind: "gap", message, serious: true, frames: n });
    }
}

/// A shot ends over a whole picture and words come in on that picture a little later, or the other way round. Nothing is missing then.
fn stays(p: &Project, s: &Sequence, on: &Track, first: &Clip, second: &Clip) -> bool {
    let (a, b) = (first.end(), second.start);
    let plain = |key: &str, v: &vv_core::Value| match (key, v) {
        ("fit", _) => true,
        ("scale", vv_core::Value::Vec(v)) => v.iter().all(|x| *x >= 100.0),
        ("scale" | "opacity", v) => v.num() >= 100.0,
        (_, vv_core::Value::Vec(v)) => v.iter().all(|x| *x == 0.0),
        (_, v) => v.num() == 0.0,
    };
    let whole = |c: &Clip| fills(p, c) && c.masks.is_empty() && c.blend == vv_core::Blend::Normal && c.transform.iter().all(|(k, v)| v.keys.is_empty() && v.expr.is_none() && plain(k, &v.value));
    let goes_on = |c: &Clip| if fills(p, first) { c.start <= a && c.end() > b } else { c.start < a && c.end() >= b };
    fills(p, first) != fills(p, second) && (a..b).all(|f| !empty(p, s, f, 0)) && shown(s).any(|t| t.id != on.id && t.clip_at(a).is_some_and(|c| whole(c) && goes_on(c)))
}

/// Two clips on one track with one or two empty frames between them.
fn slivers(p: &Project, s: &Sequence, seen: &mut Seen, faults: &mut Vec<Fault>) {
    let rate = s.settings.rate;
    for t in shown(s) {
        let clips: Vec<&Clip> = t.clips.iter().map(|c| &**c).filter(|c| draws(c)).collect();
        for w in clips.windows(2) {
            let (a, b) = (w[0].end(), w[1].start);
            let n = b - a;
            // Clips of a few frames with holes between them are a strobe that someone built.
            let strobe = w.iter().all(|c| c.duration <= rate.frames(0.15).max(3));
            if n < 1 || n > rate.frames(0.12).max(2) || a < 2 || strobe || faults.iter().any(|f| f.frame >= a - 1 && f.frame <= b) {
                continue;
            }
            if stays(p, s, t, w[0], w[1]) {
                continue;
            }
            // The picture jumps at the hole, more than it moves anyway.
            let (jump, moves) = (seen.unlike(a - 1, a), seen.unlike(a - 2, a - 1));
            let visible = jump >= 0.02 && jump > 3.0 * moves;
            if !visible && seen.black(a) {
                // Faded out on both sides: there is nothing to see.
                continue;
            }
            let tail = if visible { "The picture changes for that moment." } else { "Other layers cover it now." };
            let message = format!("'{}' and '{}' on track '{}' leave {} at {}. {tail}", w[0].name, w[1].name, t.name, plural(n, "empty frame", "empty frames"), place(rate, a));
            faults.push(Fault { frame: a, kind: "gap", message, serious: visible, frames: n });
        }
    }
}
