//! The words of the film in lines and columns, without a window: which lines there are, where each word stands, and
//! which hit of a search the playhead is at.

use std::ops::Range;

use gpui::SharedString;
use vv_core::Id;
use vv_core::captions;
use vv_core::model::{Clip, Content, Sequence, Track};
use vv_core::query::SpokenWord;

use super::text::{PAUSE, caption_text, letters_a_second, norm};

/// The most words of a spoken line that has no stop and no pause.
const LONG: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub text: SharedString,
    pub start: i64,
    pub end: i64,
    /// Its place among the words that were heard, when it is one of them.
    pub heard: Option<usize>,
    /// How sure the machine was, 0 to 1. 0 when nobody can tell.
    pub sure: f32,
    /// The silence after it, in seconds, when it is long enough to matter.
    pub pause: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Head {
    Scene(SharedString),
    Speaker(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub words: Range<usize>,
    pub start: i64,
    pub end: i64,
    /// The caption it is. A line as it was heard is none.
    pub clip: Option<Id>,
    pub speaker: String,
    /// What stands above it.
    pub heads: Vec<Head>,
    /// Letters a second.
    pub speed: f64,
}

/// What the tool shows: the captions of a track, or the speech as it was heard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    pub words: Vec<Said>,
    pub lines: Vec<Line>,
}

impl Text {
    pub fn line_of(&self, word: usize) -> Option<usize> {
        let i = self.lines.partition_point(|l| l.words.start <= word).checked_sub(1)?;
        self.lines[i].words.contains(&word).then_some(i)
    }

    /// The word that is said at a frame. In a short gap it is the one before.
    pub fn word_at(&self, frame: i64, fps: f64) -> Option<usize> {
        let i = self.words.partition_point(|w| w.start <= frame).checked_sub(1)?;
        (frame < self.words[i].end + (0.35 * fps) as i64).then_some(i)
    }

    pub fn words_of(&self, r: Range<usize>) -> String {
        self.words[r].iter().map(|w| w.text.as_ref()).collect::<Vec<_>>().join(" ")
    }

    pub fn line_text(&self, line: usize) -> String {
        self.lines.get(line).map(|l| self.words_of(l.words.clone())).unwrap_or_default()
    }

    /// Everything as text, with the name of a speaker before the first of their lines.
    pub fn written(&self) -> String {
        let mut out = String::new();
        for (i, l) in self.lines.iter().enumerate() {
            let new = i == 0 || self.lines[i - 1].speaker != l.speaker;
            if i > 0 {
                out.push('\n');
            }
            if new && !l.speaker.is_empty() {
                out.push_str(&format!("{}: ", l.speaker));
            }
            out.push_str(&self.line_text(i));
        }
        out
    }
}

/// The name of the scene, when a line is the first of it. In a film with chapters it is that of the chapter, as on the
/// strip.
struct Scenes<'a> {
    of: &'a Sequence,
    last: Option<(Option<Id>, usize)>,
}

impl Scenes<'_> {
    fn new_at(&mut self, frame: i64) -> Option<Head> {
        let all = &self.of.scenes;
        let i = all.partition_point(|s| s.start <= frame).checked_sub(1).filter(|i| frame < all[*i].end());
        let i = i?;
        let chapter = all[i].chapter.and_then(|id| self.of.chapters.iter().find(|c| c.id == id));
        let now = Some(chapter.map_or((None, i), |c| (Some(c.id), 0)));
        if now == self.last {
            return None;
        }
        self.last = now;
        Some(Head::Scene(chapter.map_or(&all[i].name, |c| &c.name).clone().into()))
    }
}

/// The words of a caption with their times in it. One that was written without times gets them from its letters.
pub fn words_of(c: &Clip, seconds: f64) -> Vec<vv_core::Word> {
    match &c.content {
        Content::Caption { words } if !words.is_empty() => words.clone(),
        _ => captions::fit_words(&caption_text(c), seconds),
    }
}

pub fn of_captions(s: &Sequence, t: &Track, heard: &[SpokenWord]) -> Text {
    let rate = s.settings.rate;
    let mut out = Text::default();
    let mut scenes = Scenes { of: s, last: None };
    for c in &t.clips {
        let from = out.words.len();
        for w in words_of(c, rate.seconds(c.duration)) {
            let text = w.text.trim();
            if text.is_empty() {
                continue;
            }
            // The frame before the word begins, so that a cut there leaves it whole.
            let f = rate.frames(w.start);
            let f = if rate.seconds(f) > w.start { f - 1 } else { f };
            let start = c.start + f.clamp(0, c.duration - 1);
            let end = (c.start + rate.frames(w.end)).clamp(start + 1, c.end().max(start + 1));
            out.words.push(Said { text: text.to_string().into(), start, end, heard: None, sure: 0., pause: None });
        }
        if out.words.len() == from {
            // A caption without words is still a line that can be written in.
            out.words.push(Said { text: "\u{2026}".into(), start: c.start, end: c.end(), heard: None, sure: 0., pause: None });
        }
        let words = from..out.words.len();
        for i in from + 1..words.end {
            let gap = rate.seconds(out.words[i].start - out.words[i - 1].end);
            out.words[i - 1].pause = (gap >= PAUSE).then_some(gap);
        }
        let speed = letters_a_second(&caption_text(c), rate.seconds(c.duration));
        out.lines.push(Line { words, start: c.start, end: c.end(), clip: Some(c.id), speaker: String::new(), heads: scenes.new_at(c.start).into_iter().collect(), speed });
    }
    meet(&mut out.words, heard, rate.frames(0.5));
    out
}

/// Finds the heard word behind each word of a caption: the same letters at nearly the same time.
fn meet(words: &mut [Said], heard: &[SpokenWord], near: i64) {
    for w in words {
        let from = heard.partition_point(|h| h.start < w.start - near);
        let want = norm(&w.text);
        w.heard = (from..heard.len())
            .take_while(|i| heard[*i].start <= w.start + near)
            .filter(|i| norm(&heard[*i].text) == want)
            .min_by_key(|i| (heard[*i].start - w.start).abs());
    }
}

/// The speech as it was heard, broken at stops, pauses and speakers.
pub fn of_speech(s: &Sequence, heard: &[SpokenWord]) -> Text {
    let mut out = Text::default();
    let mut scenes = Scenes { of: s, last: None };
    for (i, w) in heard.iter().enumerate() {
        let gap = i.checked_sub(1).map(|k| w.start_seconds - heard[k].end_seconds).filter(|g| *g >= PAUSE);
        if let Some(last) = out.words.last_mut() {
            last.pause = gap;
        }
        let new = match (out.lines.last(), i.checked_sub(1).map(|k| &heard[k])) {
            (Some(l), Some(b)) => {
                let stop = b.text.trim_end().ends_with(['.', '!', '?', '…', '。', '！', '？', '؟', '۔', '।', '॥']);
                b.speaker != w.speaker || gap.is_some() || stop || l.words.len() >= LONG
            }
            _ => true,
        };
        if new {
            let mut heads: Vec<Head> = scenes.new_at(w.start).into_iter().collect();
            let other = out.lines.last().is_none_or(|l| l.speaker != w.speaker);
            if other && !w.speaker.is_empty() {
                heads.push(Head::Speaker(w.speaker.clone().into()));
            }
            out.lines.push(Line { words: i..i, start: w.start, end: w.end, clip: None, speaker: w.speaker.clone(), heads, speed: 0. });
        }
        out.words.push(Said { text: w.text.trim().to_string().into(), start: w.start, end: w.end, heard: Some(i), sure: w.confidence, pause: None });
        let l = out.lines.last_mut().unwrap();
        l.words.end = i + 1;
        l.end = l.end.max(w.end);
    }
    out
}

/// The place, counted from 1, of the last hit at or before the playhead, in the order of time.
pub fn place_of(starts: &[i64], playhead: i64) -> Option<usize> {
    let n = starts.partition_point(|s| *s <= playhead);
    (n > 0).then_some(n)
}

/// What stands beside the words that were looked for: "3 of 9".
pub fn say_hits(starts: &[i64], playhead: i64) -> String {
    match (starts.len(), place_of(starts, playhead)) {
        (0, _) => "None".into(),
        (n, Some(i)) => format!("{i} of {n}"),
        (n, None) => format!("{n} found"),
    }
}

// Where the words stand.

/// Whether a word is written from the right. `None` when it has no letters that say so.
fn from_the_right(word: &str) -> Option<bool> {
    word.chars().find_map(|c| match c as u32 {
        0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff => Some(true),
        _ if c.is_alphabetic() => Some(false),
        _ => None,
    })
}

pub fn is_from_the_right<'a>(mut words: impl Iterator<Item = &'a str>) -> bool {
    words.find_map(from_the_right).unwrap_or(false)
}

/// The order of the words of one row from the left edge to the right one. Neighbours that run the other way than the
/// line keep their own order.
pub fn order(words: &[&str], right: bool) -> Vec<usize> {
    let mut runs: Vec<(bool, Vec<usize>)> = vec![];
    for (i, w) in words.iter().enumerate() {
        let way = from_the_right(w).unwrap_or(right);
        match runs.last_mut() {
            Some(r) if r.0 == way => r.1.push(i),
            _ => runs.push((way, vec![i])),
        }
    }
    if right {
        runs.reverse();
    }
    runs.into_iter()
        .flat_map(|(way, mut r)| {
            if way {
                r.reverse();
            }
            r
        })
        .collect()
}

/// The sizes the page is set with, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// All the room there is.
    pub width: f32,
    pub height: f32,
    /// The least width of a column.
    pub least: f32,
    /// Between two columns.
    pub between: f32,
    /// The room of the time before a line.
    pub time: f32,
    pub step: f32,
    /// Between two lines.
    pub air: f32,
    /// Above a head, where it is not the first of its column.
    pub above: f32,
    /// Between two words.
    pub space: f32,
    /// How much of the next column is seen at the end, where there is one.
    pub peek: f32,
}

impl Measure {
    pub fn across(&self) -> usize {
        (((self.width + self.between) / (self.least + self.between)) as usize).max(1)
    }

    /// How wide a column is, with its time.
    pub fn column(&self) -> f32 {
        let n = self.across() as f32;
        ((self.width - self.peek - self.between * (n - 1.)) / n).max(self.least.min(self.width)).floor()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub words: Vec<Spot>,
    /// The mark of the pause after a word.
    pub pauses: Vec<(usize, Spot)>,
    /// The place of each line, and how high it is.
    pub lines: Vec<(Spot, f32)>,
    pub heads: Vec<(usize, Head, Spot)>,
    /// The lines of each column.
    pub columns: Vec<Range<usize>>,
    pub width: f32,
}

/// The mark of a pause stands off from its word by so many spaces, so that it is not read as a word.
const MARK: f32 = 3.;

/// How wide the mark of a pause is: "1.2 s".
pub fn pause_mark(seconds: f64) -> String {
    format!("{seconds:.1} s")
}

/// Sets the lines in columns that are read downward. A line is never broken over two columns, and a head never stands
/// at the foot of one.
pub fn set(t: &Text, m: &Measure, wide: &mut dyn FnMut(&str) -> f32) -> Sheet {
    let mut out = Sheet { words: vec![Spot::default(); t.words.len()], ..Sheet::default() };
    let column = m.column();
    let room = column - m.time;
    let (mut c, mut y, mut first) = (0usize, 0f32, 0usize);
    for (n, l) in t.lines.iter().enumerate() {
        // The rows of the line, with the width each has.
        let mut rows: Vec<(Range<usize>, f32)> = vec![];
        let mut widths = Vec::with_capacity(l.words.len());
        for i in l.words.clone() {
            let w = wide(&t.words[i].text);
            let p = t.words[i].pause.map_or(0., |p| m.space * MARK + wide(&pause_mark(p)));
            widths.push((w, p));
            match rows.last_mut() {
                Some(r) if r.1 + m.space + w + p <= room => (r.0.end, r.1) = (i + 1, r.1 + m.space + w + p),
                _ => rows.push((i..i + 1, w + p)),
            }
        }
        let tall = rows.len().max(1) as f32 * m.step + m.air;
        let heads = if l.heads.is_empty() { 0. } else { l.heads.len() as f32 * (m.step + m.air) + if y > 0. { m.above } else { 0. } };
        if y > 0. && y + heads + tall - m.air > m.height {
            out.columns.push(first..n);
            (c, y, first) = (c + 1, 0., n);
        }
        let left = c as f32 * (column + m.between);
        if y > 0. && !l.heads.is_empty() {
            y += m.above;
        }
        for h in &l.heads {
            out.heads.push((n, h.clone(), Spot { x: left + m.time, y, w: room }));
            y += m.step + m.air;
        }
        out.lines.push((Spot { x: left, y, w: column }, tall - m.air));
        let right = is_from_the_right(t.words[l.words.clone()].iter().map(|w| w.text.as_ref()));
        for (r, all) in rows {
            let words: Vec<&str> = t.words[r.clone()].iter().map(|w| w.text.as_ref()).collect();
            let mut x = left + m.time + if right { (room - all).max(0.) } else { 0. };
            for k in order(&words, right) {
                let i = r.start + k;
                let (w, p) = widths[i - l.words.start];
                // The mark stands on the side the reading goes on to.
                let (at, mark) = if right && p > 0. { (x + p, x) } else { (x, x + w + m.space * MARK) };
                out.words[i] = Spot { x: at, y, w };
                if p > 0. {
                    out.pauses.push((i, Spot { x: mark, y, w: p - m.space * MARK }));
                }
                x += w + p + m.space;
            }
            y += m.step;
        }
        y += m.air;
    }
    if !t.lines.is_empty() {
        out.columns.push(first..t.lines.len());
        out.width = (c + 1) as f32 * (column + m.between) - m.between;
    }
    out
}

impl Sheet {
    /// The word nearest to a point, if the point is on a line. `true` when it is on the word itself.
    pub fn word_near(&self, t: &Text, x: f32, y: f32, step: f32) -> Option<(usize, bool)> {
        let line = self.line_near(x, y)?;
        let row = |i: &usize| y >= self.words[*i].y && y < self.words[*i].y + step;
        let far = |i: usize| {
            let s = self.words[i];
            (s.x - x).max(x - s.x - s.w).max(0.)
        };
        let i = t.lines[line].words.clone().filter(row).min_by(|a, b| far(*a).total_cmp(&far(*b)))?;
        Some((i, far(i) <= 3.))
    }

    pub fn line_near(&self, x: f32, y: f32) -> Option<usize> {
        let c = self.columns.iter().find(|c| Some(c.start).is_some_and(|l| x >= self.lines[l].0.x - 6. && x < self.lines[l].0.x + self.lines[l].0.w + 6.))?;
        c.clone().find(|l| y >= self.lines[*l].0.y - 2. && y < self.lines[*l].0.y + self.lines[*l].1 + 2.)
    }

    /// The word above or below, in the same column or the next one.
    pub fn step(&self, t: &Text, word: usize, down: bool) -> Option<usize> {
        let line = t.line_of(word)?;
        let here = self.words[word];
        let rest: Vec<usize> = if down { (word + 1..t.words.len()).collect() } else { (0..word).rev().collect() };
        let column = |i: usize| t.line_of(i).map(|l| self.lines[l].0.x);
        let row = rest.into_iter().find(|i| self.words[*i].y != here.y || column(*i) != column(word)).map(|i| (i, self.words[i].y))?;
        let l = t.line_of(row.0)?;
        let (left, other) = (self.lines[line].0.x, self.lines[l].0.x);
        let near = |i: usize| ((self.words[i].x - other) - (here.x - left)).abs();
        t.lines[l].words.clone().filter(|i| self.words[*i].y == row.1).min_by(|a, b| near(*a).total_cmp(&near(*b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(text: &str, start: f64, end: f64, speaker: &str) -> SpokenWord {
        let f = |s: f64| (s * 25.).round() as i64;
        let (text, speaker) = (text.to_string(), speaker.to_string());
        SpokenWord { clip: 1, media: 2, index: 0, text, speaker, start: f(start), end: f(end), start_seconds: start, end_seconds: end, confidence: 1. }
    }

    fn film() -> Sequence {
        let p = vv_core::Project::new("Film");
        (**p.active()).clone()
    }

    fn measure(width: f32, height: f32) -> Measure {
        Measure { width, height, least: 100., between: 20., time: 20., step: 10., air: 2., above: 4., space: 4., peek: 0. }
    }

    #[test]
    fn three_of_nine_is_the_hit_at_or_before_the_playhead() {
        let starts = [10, 20, 30, 40, 50, 60, 70, 80, 90];
        assert_eq!(say_hits(&starts, 30), "3 of 9", "on the hit itself");
        assert_eq!(say_hits(&starts, 39), "3 of 9", "after it, before the next");
        assert_eq!(say_hits(&starts, 40), "4 of 9");
        assert_eq!(say_hits(&starts, 5), "9 found", "before the first there is no place");
        assert_eq!(say_hits(&starts, 900), "9 of 9");
        assert_eq!(say_hits(&[], 30), "None");
    }

    #[test]
    fn speech_is_broken_into_lines_and_its_pauses_are_marked() {
        let w = [heard("Hello", 0., 0.4, "A"), heard("there.", 0.4, 0.8, "A"), heard("Hi", 1., 1.2, "B"), heard("um", 2., 2.2, "B"), heard("so", 2.3, 2.5, "B")];
        let t = of_speech(&film(), &w);
        assert_eq!(t.lines.iter().map(|l| l.words.clone()).collect::<Vec<_>>(), [0..2, 2..3, 3..5]);
        assert!((t.words[2].pause.unwrap() - 0.8).abs() < 1e-9 && t.words[1].pause.is_none());
        assert_eq!((t.lines[0].heads.len(), t.lines[1].heads.len(), t.lines[2].heads.len()), (1, 1, 0), "a name stands where the speaker changes");
        assert_eq!(t.written(), "A: Hello there.\nB: Hi\num so");
        assert_eq!((t.word_at(3, 25.), t.word_at(45, 25.), t.line_of(4)), (Some(0), None, Some(2)));
    }

    #[test]
    fn lines_go_down_a_column_and_on_in_the_next() {
        let w: Vec<SpokenWord> = (0..12).map(|i| heard("word.", i as f64 * 0.4, i as f64 * 0.4 + 0.3, "")).collect();
        let t = of_speech(&film(), &w);
        assert_eq!(t.lines.len(), 12);
        let m = measure(220., 60.);
        let s = set(&t, &m, &mut |w| w.len() as f32 * 5.);
        assert_eq!(m.across(), 2);
        assert_eq!(s.columns, [0..5, 5..10, 10..12]);
        assert_eq!((s.words[0].x, s.words[0].y, s.words[4].y), (20., 0., 48.));
        assert_eq!((s.words[5].x, s.words[5].y), (140., 0.), "the sixth line begins the second column");
        assert_eq!(s.word_near(&t, 25., 13., 10.), Some((1, true)));
        assert_eq!((s.step(&t, 0, true), s.step(&t, 5, false), s.step(&t, 0, false)), (Some(1), Some(4), None));
    }

    #[test]
    fn a_long_line_is_wrapped_and_stays_together() {
        let w: Vec<SpokenWord> = (0..8).map(|i| heard("word", i as f64 * 0.4, i as f64 * 0.4 + 0.3, "")).collect();
        let t = of_speech(&film(), &w);
        let s = set(&t, &measure(100., 60.), &mut |_| 20.);
        assert_eq!(s.words.iter().map(|w| w.y).collect::<Vec<_>>(), [0., 0., 0., 10., 10., 10., 20., 20.]);
        assert_eq!(s.step(&t, 1, true), Some(4));
    }

    #[test]
    fn right_to_left_words_stay_whole_and_in_their_order() {
        assert_eq!(order(&["one", "two"], false), [0, 1]);
        assert_eq!(order(&["\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "\u{5e2}\u{5d5}\u{5dc}\u{5dd}"], true), [1, 0]);
        // Two English words inside a Hebrew line are read from the left.
        assert_eq!(order(&["\u{5d6}\u{5d4}", "Big", "Ben", "\u{5db}\u{5d0}\u{5df}"], true), [3, 1, 2, 0]);
        assert_eq!(order(&["the", "\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "\u{5e2}\u{5d5}\u{5dc}\u{5dd}", "sign"], false), [0, 2, 1, 3]);
        let w = [heard("\u{645}\u{631}\u{62d}\u{628}\u{627}", 0., 0.4, ""), heard("\u{628}\u{643}\u{645}", 0.5, 0.9, "")];
        let t = of_speech(&film(), &w);
        let s = set(&t, &measure(100., 60.), &mut |_| 20.);
        assert_eq!((s.words[0].x, s.words[1].x), (80., 56.), "the first word stands at the right edge");
        assert_eq!(t.words[0].text.as_ref(), "\u{645}\u{631}\u{62d}\u{628}\u{627}");
    }
}
