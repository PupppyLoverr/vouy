use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock, OnceLock};

use unicode_linebreak::{BreakOpportunity, linebreaks};

use super::out::{Chip, Color, Face, Ink, Run};

static FONTS: [&[u8]; 6] = [
    include_bytes!("../../../../app/assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../../../../app/assets/fonts/Geist-Medium.ttf"),
    include_bytes!("../../../../app/assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../../../../app/assets/fonts/Geist-Bold.ttf"),
    include_bytes!("../../../../app/assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../../../../app/assets/fonts/GeistMono-Medium.ttf"),
];

static FACES: LazyLock<Vec<rustybuzz::Face<'static>>> =
    LazyLock::new(|| FONTS.iter().filter_map(|b| rustybuzz::Face::from_slice(b, 0)).collect());

pub const UP: f32 = 1.005;
pub const DOWN: f32 = 0.295;
const KEEP: usize = 6000;
const PART: usize = 96;
const GLYPHS: usize = 400_000;

pub type Ruler = dyn Fn(&str, Face, f32) -> f32 + Send + Sync;
static RULER: OnceLock<Box<Ruler>> = OnceLock::new();

pub fn set_ruler(ruler: Box<Ruler>) {
    let _ = RULER.set(ruler);
}

pub fn font_files() -> Vec<Vec<u8>> {
    FONTS.iter().map(|f| f.to_vec()).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrap {
    #[default]
    Pretty,
    Plain,
    Balance,
    Never,
    Hug,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Back {
    pub color: Color,
    pub radius: f32,
    pub pad: f32,
    pub up: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    pub ink: Ink,
    pub back: Option<Back>,
}

#[derive(Clone, Copy)]
struct Glyph {
    at: usize,
    wide: f32,
    miss: bool,
}

type Shaped = Arc<Vec<Glyph>>;

#[derive(Clone)]
struct Step {
    piece: usize,
    at: usize,
    end: usize,
    x: f32,
}

#[derive(Clone)]
struct Chunk {
    steps: std::ops::Range<usize>,
    wide: f32,
    tail: f32,
    hard: bool,
}

pub struct Para {
    pieces: Vec<Piece>,
    steps: Vec<Step>,
    chunks: Vec<Chunk>,
    pub line: f32,
    pub align: Align,
    pub wrap: Wrap,
    pub most: usize,
    pub longest: f32,
    pub widest: f32,
}

pub struct Set {
    pub runs: Vec<Run>,
    pub chips: Vec<Chip>,
    pub w: f32,
    pub h: f32,
}

#[derive(Default)]
pub struct Shaper {
    shaped: HashMap<u64, Shaped>,
    held: usize,
    plans: HashMap<(usize, rustybuzz::Direction, rustybuzz::Script, bool), rustybuzz::ShapePlan>,
}

fn features(ink: &Ink) -> Vec<rustybuzz::Feature> {
    if ink.tabular { vec![rustybuzz::Feature::new(rustybuzz::ttf_parser::Tag::from_bytes(b"tnum"), 1, ..)] } else { Vec::new() }
}

impl Shaper {
    fn shape(&mut self, text: &str, ink: &Ink) -> Shaped {
        if text.len() > PART * 2 {
            let mut all = Vec::with_capacity(text.len());
            let mut from = 0;
            while from < text.len() {
                let mut to = (from + PART).min(text.len());
                while to < text.len() && !(text.is_char_boundary(to) && text[..to].ends_with([' ', '\n'])) {
                    to += 1;
                }
                all.extend(self.shape_one(&text[from..to], ink).iter().map(|g| Glyph { at: g.at + from, ..*g }));
                from = to;
            }
            return Arc::new(all);
        }
        self.shape_one(text, ink)
    }

    fn shape_one(&mut self, text: &str, ink: &Ink) -> Shaped {
        let mut h = DefaultHasher::new();
        (text, ink.face, ink.tabular).hash(&mut h);
        let key = h.finish();
        if let Some(found) = self.shaped.get(&key) {
            return found.clone();
        }
        if self.shaped.len() > KEEP || self.held > GLYPHS {
            self.shaped.clear();
            self.held = 0;
        }
        let face = &FACES[ink.face as usize];
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let (direction, script) = (buffer.direction(), buffer.script());
        let plan = self.plans.entry((ink.face as usize, direction, script, ink.tabular)).or_insert_with(|| {
            let known = (script != rustybuzz::script::UNKNOWN).then_some(script);
            rustybuzz::ShapePlan::new(face, direction, known, None, &features(ink))
        });
        let done = rustybuzz::shape_with_plan(face, plan, buffer);
        let mut glyphs: Vec<Glyph> = Vec::with_capacity(text.len());
        for (info, pos) in done.glyph_infos().iter().zip(done.glyph_positions()) {
            let at = info.cluster as usize;
            let wide = pos.x_advance as f32 / 1000.;
            let miss = info.glyph_id == 0 && !text[at..].starts_with(['\n', '\t', '\u{200b}']);
            match glyphs.last_mut() {
                Some(g) if g.at == at => {
                    g.wide += wide;
                    g.miss |= miss;
                }
                _ => glyphs.push(Glyph { at, wide, miss }),
            }
        }
        glyphs.sort_by_key(|g| g.at);
        glyphs.dedup_by(|b, a| {
            let same = a.at == b.at;
            if same {
                a.wide += b.wide;
                a.miss |= b.miss;
            }
            same
        });
        for i in 0..glyphs.len() {
            let end = glyphs.get(i + 1).map_or(text.len(), |g| g.at);
            let part = &text[glyphs[i].at..end];
            if part.starts_with(['\n', '\u{200b}']) {
                glyphs[i].wide = 0.;
            } else if glyphs[i].miss {
                glyphs[i].wide = RULER.get().map_or_else(|| guess(part), |r| r(part, ink.face, 100.) / 100.);
            }
        }
        let shaped = Arc::new(glyphs);
        self.held += shaped.len();
        self.shaped.insert(key, shaped.clone());
        shaped
    }

    pub fn para(&mut self, pieces: Vec<Piece>, line: f32, align: Align, wrap: Wrap, most: usize) -> Para {
        let whole: String = pieces.iter().map(|p| p.text.as_str()).collect();
        let mut steps = Vec::new();
        let mut base = 0;
        for (n, piece) in pieces.iter().enumerate() {
            let shaped = self.shape(&piece.text, &piece.ink);
            let last = shaped.len();
            for (i, g) in shaped.iter().enumerate() {
                let end = shaped.get(i + 1).map_or(piece.text.len(), |g| g.at);
                let mut x = g.wide * piece.ink.size;
                if x > 0. || !piece.text[g.at..end].starts_with(['\n', '\u{200b}']) {
                    x += piece.ink.track;
                }
                if let Some(back) = &piece.back {
                    x += if i == 0 { back.pad } else { 0. } + if i + 1 == last { back.pad } else { 0. };
                }
                steps.push(Step { piece: n, at: base + g.at, end: base + end, x });
            }
            base += piece.text.len();
        }
        let mut chunks = Vec::new();
        let mut from = 0;
        if wrap == Wrap::Never && !whole.contains('\n') {
            if !steps.is_empty() {
                chunks.push(chunk(&whole, &steps, 0..steps.len(), false));
            }
        } else {
            for (at, kind) in linebreaks(&whole) {
                let to = steps.partition_point(|s| s.at < at);
                if to > from {
                    chunks.push(chunk(&whole, &steps, from..to, kind == BreakOpportunity::Mandatory && at < whole.len()));
                    from = to;
                }
            }
        }
        let mut widest = 0f32;
        let mut now = 0f32;
        let mut tail = 0f32;
        for c in &chunks {
            now += tail + c.wide;
            tail = c.tail;
            widest = widest.max(now);
            if c.hard {
                now = 0.;
                tail = 0.;
            }
        }
        let longest = if wrap == Wrap::Never { widest } else { chunks.iter().map(|c| c.wide).fold(0., f32::max) };
        Para { pieces, steps, chunks, line, align, wrap, most, longest, widest: (widest * 64.).ceil() / 64. }
    }
}

fn guess(part: &str) -> f32 {
    let c = part.chars().next().unwrap_or(' ');
    if c as u32 >= 0x2e80 { 1. } else { 0.6 }
}

fn chunk(whole: &str, steps: &[Step], range: std::ops::Range<usize>, hard: bool) -> Chunk {
    let mut wide = 0.;
    let mut tail = 0.;
    for s in &steps[range.clone()] {
        if whole[s.at..s.end].starts_with([' ', '\n', '\t']) {
            tail += s.x;
        } else {
            wide += tail + s.x;
            tail = 0.;
        }
    }
    Chunk { steps: range, wide, tail, hard }
}

#[derive(Clone, Debug)]
struct Row {
    steps: std::ops::Range<usize>,
    wide: f32,
    hard: bool,
}

impl Para {
    fn greedy(&self, width: f32) -> Vec<Row> {
        let limit = width + 0.02;
        let mut rows: Vec<Row> = Vec::new();
        let mut now: Option<(Row, f32)> = None;
        for c in &self.chunks {
            if let Some((row, tail)) = &mut now {
                if row.wide + *tail + c.wide <= limit {
                    row.wide += *tail + c.wide;
                    row.steps.end = c.steps.end;
                    *tail = c.tail;
                    row.hard = c.hard;
                    if c.hard {
                        rows.push(now.take().unwrap().0);
                    }
                    continue;
                }
                rows.push(now.take().unwrap().0);
            }
            if c.wide > limit && self.wrap != Wrap::Never {
                let mut row = Row { steps: c.steps.start..c.steps.start, wide: 0., hard: false };
                for i in c.steps.clone() {
                    let x = self.steps[i].x;
                    if row.wide + x > limit && !row.steps.is_empty() {
                        rows.push(row);
                        row = Row { steps: i..i, wide: 0., hard: false };
                    }
                    row.wide += x;
                    row.steps.end = i + 1;
                }
                row.hard = c.hard;
                now = Some((row, 0.));
            } else {
                now = Some((Row { steps: c.steps.clone(), wide: c.wide, hard: c.hard }, c.tail));
            }
            if c.hard {
                rows.push(now.take().unwrap().0);
            }
        }
        if let Some((row, _)) = now {
            rows.push(row);
        }
        rows
    }

    fn rows(&self, width: f32) -> Vec<Row> {
        let rows = self.greedy(width);
        let paragraphs = self.chunks.iter().filter(|c| c.hard).count();
        match self.wrap {
            Wrap::Balance if rows.len() > 1 && rows.len() <= 10 && paragraphs == 0 => {
                let (mut low, mut high) = (self.widest / rows.len() as f32, width);
                for _ in 0..12 {
                    let mid = (low + high) / 2.;
                    if self.longest <= mid && self.greedy(mid).len() <= rows.len() { high = mid } else { low = mid }
                }
                self.greedy(high)
            }
            Wrap::Pretty | Wrap::Hug if rows.len() > 1 => self.pretty(rows, width),
            _ => rows,
        }
    }

    fn pretty(&self, rows: Vec<Row>, width: f32) -> Vec<Row> {
        let mut out: Vec<Row> = Vec::new();
        let mut part: Vec<Row> = Vec::new();
        for row in rows {
            let hard = row.hard;
            part.push(row);
            if hard {
                out.extend(self.settle(std::mem::take(&mut part), width));
            }
        }
        out.extend(self.settle(part, width));
        out
    }

    fn settle(&self, rows: Vec<Row>, width: f32) -> Vec<Row> {
        let count = rows.len();
        let alone = |r: &Row| self.chunks.iter().filter(|c| c.steps.start >= r.steps.start && c.steps.end <= r.steps.end).count() == 1;
        if count < 2 || rows[count - 1].wide >= width / 3. || !alone(&rows[count - 1]) {
            return rows;
        }
        let from = count.saturating_sub(4);
        let start = rows[from].steps.start;
        let end = rows[count - 1].steps.end;
        let chunks: Vec<&Chunk> = self.chunks.iter().filter(|c| c.steps.start >= start && c.steps.end <= end).collect();
        if chunks.first().is_none_or(|c| c.steps.start != start) {
            return rows;
        }
        let n = chunks.len();
        let lines = count - from;
        let limit = width + 0.02;
        let mut best = vec![vec![(f32::INFINITY, 0usize); n + 1]; lines + 1];
        best[0][0] = (0., 0);
        for l in 1..=lines {
            for i in 1..=n {
                let mut wide = 0.;
                for j in (0..i).rev() {
                    wide += chunks[j].wide + if j + 1 < i { chunks[j].tail } else { 0. };
                    if wide > limit {
                        break;
                    }
                    let last = i == n;
                    if last && i - j < 2 {
                        continue;
                    }
                    let slack = (width - wide) / width;
                    let cost = if last { 0. } else { slack * slack };
                    let total = best[l - 1][j].0 + cost;
                    if total < best[l][i].0 {
                        best[l][i] = (total, j);
                    }
                }
            }
        }
        if !best[lines][n].0.is_finite() {
            return rows;
        }
        let mut cuts = Vec::new();
        let mut i = n;
        for l in (1..=lines).rev() {
            let j = best[l][i].1;
            cuts.push((j, i));
            i = j;
        }
        cuts.reverse();
        let hard = rows[count - 1].hard;
        let mut out = rows;
        out.truncate(from);
        for (a, b) in cuts {
            let wide = (a..b).map(|k| chunks[k].wide + if k + 1 < b { chunks[k].tail } else { 0. }).sum();
            out.push(Row { steps: chunks[a].steps.start..chunks[b - 1].steps.end, wide, hard: hard && b == n });
        }
        out
    }

    pub fn count(&self, width: f32) -> usize {
        self.greedy(width).len().min(self.most).max(1)
    }

    pub fn size(&self, width: Option<f32>) -> (f32, f32) {
        match width {
            Some(w) if w + 0.02 < self.widest || self.chunks.iter().any(|c| c.hard) => {
                let rows = self.rows(w.max(1.));
                let cut = rows.len() > self.most;
                let wide = rows.iter().take(self.most).map(|r| r.wide).fold(0., f32::max);
                let wide = if self.wrap == Wrap::Never || cut { self.widest.min(w) } else { wide };
                (((wide * 64.).ceil() / 64.).min(w.max(0.)), rows.len().min(self.most).max(1) as f32 * self.line)
            }
            _ => (self.widest, self.chunks.iter().filter(|c| c.hard).count().saturating_add(1).min(self.most) as f32 * self.line),
        }
    }

    pub fn baseline(&self) -> f32 {
        let size = self.pieces.iter().map(|p| p.ink.size).fold(0., f32::max);
        baseline(size, self.line)
    }

    pub fn place(&self, width: f32, shaper: &mut Shaper) -> Set {
        let mut rows = self.rows(width.max(1.));
        let whole: String = self.pieces.iter().map(|p| p.text.as_str()).collect();
        let cut = rows.len() > self.most || (self.wrap == Wrap::Never && rows.first().is_some_and(|r| r.wide > width + 0.5));
        rows.truncate(self.most);
        let mut starts = Vec::with_capacity(self.pieces.len());
        let mut at = 0;
        for p in &self.pieces {
            starts.push(at);
            at += p.text.len();
        }
        let mut set = Set { runs: Vec::new(), chips: Vec::new(), w: width, h: rows.len().max(1) as f32 * self.line };
        let total = rows.len();
        let rtl = leftward(&whole);
        for (n, row) in rows.iter().enumerate() {
            let mut steps: Vec<Step> = self.steps[row.steps.clone()].to_vec();
            let mut dots = false;
            if cut && n + 1 == total {
                let mut wide: f32 = steps.iter().map(|s| s.x).sum();
                if self.wrap != Wrap::Never {
                    let mut end = row.steps.end;
                    while end < self.steps.len() && wide <= width {
                        wide += self.steps[end].x;
                        steps.push(self.steps[end].clone());
                        end += 1;
                    }
                }
                let last = &self.pieces[steps.last().map_or(0, |s| s.piece)].ink;
                let mark = shaper.shape("\u{2026}", last).iter().map(|g| g.wide).sum::<f32>() * last.size + last.track;
                while wide + mark > width && let Some(s) = steps.pop() {
                    wide -= s.x;
                }
                while steps.last().is_some_and(|s| whole[s.at..s.end].starts_with(' ')) && self.wrap != Wrap::Never {
                    steps.pop();
                }
                dots = true;
            } else {
                while steps.last().is_some_and(|s| whole[s.at..s.end].starts_with([' ', '\n'])) {
                    steps.pop();
                }
            }
            let wide: f32 = if dots { width } else { steps.iter().map(|s| s.x).sum() };
            let mut x = match self.align {
                Align::Left if rtl => width,
                Align::Left => 0.,
                Align::Center if rtl => (width + wide) / 2.,
                Align::Center => (width - wide) / 2.,
                Align::Right if rtl => width,
                Align::Right => width - wide,
            };
            let y = n as f32 * self.line + self.baseline();
            let mut i = 0;
            while i < steps.len() {
                let piece = steps[i].piece;
                let mut j = i;
                let mut run = 0.;
                while j < steps.len() && steps[j].piece == piece {
                    run += steps[j].x;
                    j += 1;
                }
                let p = &self.pieces[piece];
                let mut text = whole[steps[i].at..steps[j - 1].end].trim_end_matches('\n').to_string();
                if dots && j == steps.len() {
                    text.push('\u{2026}');
                }
                if rtl {
                    x -= run;
                }
                let mut pad = 0.;
                if let Some(back) = &p.back {
                    let (up, down) = ((p.ink.size * UP).round(), (p.ink.size * DOWN).round());
                    if steps[i].at == starts[piece] {
                        pad = back.pad;
                    }
                    set.chips.push(Chip { x, y: y - up - back.up, w: run, h: up + down + back.up * 2., radius: back.radius, color: back.color });
                }
                if !text.is_empty() {
                    set.runs.push(Run { x: x + pad, y, w: run, text, ink: piece as u16 });
                }
                if !rtl {
                    x += run;
                }
                i = j;
            }
            if dots && steps.is_empty() {
                set.runs.push(Run { x: 0., y, w: width, text: "\u{2026}".into(), ink: 0 });
            }
        }
        set
    }

    pub fn inks(&self) -> Vec<Ink> {
        self.pieces.iter().map(|p| p.ink.clone()).collect()
    }
}

pub fn piece_at(runs: &[Run], inks: &[Ink], x: f32, y: f32) -> Option<usize> {
    let far = |r: &Run| {
        let size = inks.get(usize::from(r.ink)).map_or(16., |i| i.size);
        let (top, bottom) = (r.y - size * UP - 4., r.y + size * DOWN + 4.);
        let dy = (top - y).max(y - bottom).max(0.);
        let dx = (r.x - x).max(x - r.x - r.w).max(0.);
        dy * 4. + dx
    };
    let best = runs.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
    (far(best) <= 22.).then_some(usize::from(best.ink))
}

fn leftward(text: &str) -> bool {
    text.chars().find(|c| c.is_alphabetic()).is_some_and(|c| matches!(c, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}'))
}

pub fn baseline(size: f32, line: f32) -> f32 {
    let (up, down) = ((size * UP).round(), (size * DOWN).round());
    up + ((line - up - down) / 2.).floor()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::out::hex;

    fn ink(size: f32) -> Ink {
        Ink { face: Face::Regular, size, track: -0.16, color: hex(0), italic: false, under: false, strike: false, tabular: false }
    }

    fn para(text: &str, wrap: Wrap, most: usize) -> (Para, Shaper) {
        let mut s = Shaper::default();
        let p = s.para(vec![Piece { text: text.into(), ink: ink(17.), back: None }], 26., Align::Left, wrap, most);
        (p, s)
    }

    #[test]
    fn a_tap_finds_its_piece() {
        let mut s = Shaper::default();
        let pieces = ["See ", "one", " and ", "two", " here."].iter().map(|t| Piece { text: (*t).into(), ink: ink(17.), back: None }).collect();
        let p = s.para(pieces, 26., Align::Left, Wrap::Pretty, 99);
        let set = p.place(400., &mut s);
        let two = set.runs.iter().find(|r| r.ink == 3).map(|r| r.x + r.w / 2.).unwrap_or(0.);
        let one = set.runs.iter().find(|r| r.ink == 1).map(|r| r.x + 2.).unwrap_or(0.);
        assert_eq!(piece_at(&set.runs, &p.inks(), two, 13.), Some(3));
        assert_eq!(piece_at(&set.runs, &p.inks(), one, 13.), Some(1));
        assert_eq!(piece_at(&set.runs, &p.inks(), two, 200.), None);
    }

    #[test]
    fn pretty_moves_one_word_to_a_lone_last_word() {
        let lines = |text: &str, width: f32| {
            let (p, mut s) = para(text, Wrap::Pretty, 99);
            p.place(width, &mut s).runs.iter().map(|r| r.text.split_whitespace().count()).collect::<Vec<_>>()
        };
        let (p, _) = para("Tasks that run on a schedule, even when your", Wrap::Plain, 99);
        let w = p.widest + 4.;
        let (plain, mut s) = para("Tasks that run on a schedule, even when your phone", Wrap::Plain, 99);
        assert_eq!(plain.place(w, &mut s).runs.len(), 2);
        assert_eq!(lines("Tasks that run on a schedule, even when your phone", w), vec![8, 2]);
        assert_eq!(lines("Tasks that run on a schedule, even when your phone is off.", w), vec![9, 3]);
    }

    #[test]
    fn wraps_and_counts() {
        let (p, mut s) = para("The button shrinks slightly when you press it and springs back.", Wrap::Plain, 99);
        let (w, h) = p.size(Some(200.));
        assert!(w <= 200. && h >= 52.);
        let set = p.place(200., &mut s);
        assert_eq!(set.runs.len() as f32 * 26., h);
        let all: Vec<_> = set.runs.iter().map(|r| r.text.trim()).collect();
        assert_eq!(all.join(" "), "The button shrinks slightly when you press it and springs back.");
    }

    #[test]
    fn cuts_with_dots() {
        let (p, mut s) = para("A very long title that can never fit", Wrap::Never, 1);
        let set = p.place(90., &mut s);
        assert_eq!(set.runs.len(), 1);
        assert!(set.runs[0].text.ends_with('\u{2026}'));
        let (p, mut s) = para("Short", Wrap::Never, 1);
        assert_eq!(p.place(90., &mut s).runs[0].text, "Short");
    }

    #[test]
    fn keeps_line_breaks_and_long_words() {
        let (p, mut s) = para("one\ntwo\n\nthree", Wrap::Pretty, 99);
        assert_eq!(p.size(Some(300.)).1, 104.);
        assert_eq!(p.place(300., &mut s).h, 104.);
        let (p, _) = para("averyveryveryveryverylongwordwithoutanyspaces", Wrap::Pretty, 99);
        assert!(p.size(Some(80.)).0 <= 80.);
    }

    #[test]
    fn a_line_of_a_hundred_thousand_letters_is_quick() {
        let began = std::time::Instant::now();
        for (text, wrap) in [("let a = 1; ".repeat(9_100), Wrap::Never), ("漢字".repeat(50_000), Wrap::Plain), ("x".repeat(100_000), Wrap::Pretty)] {
            let (p, mut s) = para(&text, wrap, 3);
            let set = p.place(350., &mut s);
            assert!(set.runs.last().is_some_and(|r| r.text.ends_with('\u{2026}')));
        }
        assert!(began.elapsed().as_secs_f32() < 5., "{:?}", began.elapsed());
    }

    #[test]
    fn kept_widths_stay_small() {
        let mut s = Shaper::default();
        for n in 0..60 {
            s.para(vec![Piece { text: format!("{n} {}", "word ".repeat(10_000)), ink: ink(17.), back: None }], 26., Align::Left, Wrap::Plain, 1);
            let held: usize = s.shaped.values().map(|g| g.len()).sum();
            assert!(held <= GLYPHS + 60_000, "{held} widths kept");
        }
    }

    #[test]
    fn right_to_left_words_start_at_the_right() {
        let (p, mut s) = para("שלום עולם, מה שלומך היום?", Wrap::Plain, 3);
        let set = p.place(350., &mut s);
        let r = &set.runs[0];
        assert!((r.x + r.w - 350.).abs() < 0.5, "{} {}", r.x, r.w);
        let (p, mut s) = para("مرحبا 123 hello", Wrap::Plain, 3);
        let r = &p.place(350., &mut s).runs[0];
        assert!((r.x + r.w - 350.).abs() < 0.5);
        let (p, mut s) = para("hello שלום", Wrap::Plain, 3);
        assert_eq!(p.place(350., &mut s).runs[0].x, 0.);
        let mut s = Shaper::default();
        let p = s.para(vec![Piece { text: "שלום ".into(), ink: ink(17.), back: None }, Piece { text: "עולם".into(), ink: ink(17.), back: None }], 26., Align::Left, Wrap::Plain, 3);
        let set = p.place(350., &mut s);
        assert!(set.runs[0].x > set.runs[1].x, "{} {}", set.runs[0].x, set.runs[1].x);
        assert!((set.runs[0].x + set.runs[0].w - 350.).abs() < 0.5);
    }

    #[test]
    fn emoji_and_flags_are_never_cut_in_half() {
        for text in ["👨‍👩‍👧‍👦".repeat(40), "🇯🇵🇫🇷🇩🇪".repeat(30), "👍🏽 ok ".repeat(40), "e\u{301}".repeat(200)] {
            for wrap in [Wrap::Plain, Wrap::Pretty] {
                let (p, mut s) = para(&text, wrap, 1000);
                for r in p.place(60., &mut s).runs {
                    let t = r.text.trim();
                    assert!(!t.starts_with(['\u{200d}', '\u{301}']) && !t.ends_with('\u{200d}'), "{t:?}");
                    assert!(!t.starts_with(|c: char| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)), "{t:?}");
                    assert_eq!(t.chars().filter(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(c)).count() % 2, 0, "{t:?}");
                }
            }
        }
    }
}
