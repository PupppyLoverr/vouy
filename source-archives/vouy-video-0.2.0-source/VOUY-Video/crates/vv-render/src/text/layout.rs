//! Turns text into placed glyphs: mixed scripts, both directions, wrapping and alignment.

use super::Cache;
use super::fonts::{self, Choice};
use harfrust::{Direction, Feature, ShapeOptions, UnicodeBuffer};
use skrifa::Tag;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, LazyLock};
use unicode_bidi::{BidiInfo, Level};
use unicode_linebreak::BreakOpportunity;
use unicode_properties::emoji::{EmojiStatus, UnicodeEmoji};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct Spec {
    pub text: String,
    pub font: String,
    pub weight: f32,
    pub italic: bool,
    pub size: f32,
    /// Thousandths of the size.
    pub tracking: f32,
    /// Extra room between words, as a share of the size.
    pub space: f32,
    pub line_height: f32,
    pub align: Align,
    /// 0 keeps lines as typed.
    pub wrap: f32,
    /// Make lines of about the same length.
    pub balance: bool,
    /// Digits of one width.
    pub tabular: bool,
    /// The block is at least this wide.
    pub min_width: f32,
    /// Byte ranges that count as one word. Empty splits at spaces.
    pub words: Vec<Range<usize>>,
}

#[derive(Clone, Debug)]
pub struct Glyph {
    /// Index into `Layout::faces`.
    pub face: usize,
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// The smallest part that can move on its own: a letter, a ligature or an emoji.
#[derive(Clone, Debug)]
pub struct Cluster {
    pub glyphs: Range<usize>,
    pub x0: f32,
    pub x1: f32,
    pub line: usize,
    pub word: usize,
    /// Joined to its neighbours, as in Arabic.
    pub joined: bool,
    pub small: bool,
    pub rtl: bool,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub x0: f32,
    pub x1: f32,
    pub base: f32,
    /// A box around the capitals with the same space above and below.
    pub top: f32,
    pub bottom: f32,
    /// The highest and lowest ink.
    pub ink: [f32; 2],
}

/// Placed text in sequence pixels, around the middle of the block.
pub struct Layout {
    pub faces: Vec<Choice>,
    pub glyphs: Vec<Glyph>,
    /// Visible parts in reading order.
    pub clusters: Vec<Cluster>,
    pub lines: Vec<Line>,
    pub words: usize,
    pub size: f32,
    pub cap: f32,
    pub bounds: [f32; 4],
}

type Key = (String, String, [u32; 7], Align, bool, bool, bool, Vec<Range<usize>>, u32);

pub fn layout(s: &Spec) -> Arc<Layout> {
    static CACHE: LazyLock<Cache<Key, Arc<Layout>>> = LazyLock::new(|| Cache::new(400));
    let n = [s.weight, s.size, s.tracking, s.line_height, s.wrap, s.min_width, s.space].map(f32::to_bits);
    let key = (s.text.clone(), s.font.clone(), n, s.align, s.italic, s.balance, s.tabular, s.words.clone(), fonts::generation());
    CACHE.get(key, || Arc::new(build(s)))
}

struct Piece {
    text: Range<usize>,
    advance: f32,
    /// Face, glyph and place from the left of the piece on the baseline.
    glyphs: Vec<Glyph>,
    level: Level,
    space: bool,
    joined: bool,
}

fn joins(s: Script) -> bool {
    matches!(
        s,
        Script::Arabic | Script::Syriac | Script::Nko | Script::Mongolian | Script::Mandaic | Script::Manichaean | Script::Adlam | Script::Hanifi_Rohingya
    )
}

fn wide(c: char) -> bool {
    matches!(c.script(), Script::Han | Script::Hiragana | Script::Katakana | Script::Bopomofo)
}

fn is_emoji(g: &str) -> bool {
    let mut it = g.chars();
    let Some(c) = it.next() else { return false };
    if g.contains('\u{FE0E}') {
        return false;
    }
    g.contains('\u{FE0F}')
        || g.contains('\u{20E3}')
        || matches!(
            c.emoji_status(),
            EmojiStatus::EmojiPresentation
                | EmojiStatus::EmojiPresentationAndModifierBase
                | EmojiStatus::EmojiPresentationAndEmojiComponent
                | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
        )
}

struct Shaper<'a> {
    spec: &'a Spec,
    main: Choice,
    faces: Vec<Choice>,
    index: HashMap<u32, usize>,
    japanese: bool,
}

impl Shaper<'_> {
    fn slot(&mut self, c: Choice) -> usize {
        let n = self.faces.len();
        let i = *self.index.entry(c.face.key).or_insert(n);
        if i == n {
            self.faces.push(c);
        }
        i
    }

    fn face_for(&mut self, g: &str, script: Script) -> usize {
        let plain = |c: char| {
            matches!(c, '\u{200B}'..='\u{200F}' | '\u{FE00}'..='\u{FE0F}' | '\u{2060}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') || c.is_control()
        };
        let first = g.chars().next().unwrap_or(' ');
        if is_emoji(g)
            && let Some(face) = fonts::emoji(first)
        {
            return self.slot(Choice { weight: 0, slant: false, face });
        }
        if g.chars().all(|c| plain(c) || c.is_whitespace() || self.main.face.has(c)) {
            return self.slot(self.main.clone());
        }
        let odd = g.chars().find(|c| !plain(*c) && !self.main.face.has(*c)).unwrap_or(first);
        match fonts::fallback(odd, self.japanese, self.spec.weight >= 600.0) {
            Some(face) => {
                let slant = self.spec.italic && matches!(script, Script::Latin | Script::Greek | Script::Cyrillic);
                self.slot(Choice { weight: face.weight(self.spec.weight), slant, face })
            }
            None => self.slot(self.main.clone()),
        }
    }

    fn paragraph(&mut self, text: &str, offset: usize) -> Vec<Piece> {
        let bidi = BidiInfo::new(text, None);
        let mut scripts: Vec<Script> = vec![];
        let graphemes: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
        for (_, g) in &graphemes {
            let s = g.chars().map(|c| c.script()).find(|s| !matches!(s, Script::Common | Script::Inherited));
            scripts.push(s.unwrap_or_else(|| scripts.last().copied().unwrap_or(Script::Common)));
        }
        if let Some(s) = scripts.iter().copied().find(|s| *s != Script::Common) {
            scripts.iter_mut().take_while(|x| **x == Script::Common).for_each(|x| *x = s);
        }
        let mut runs: Vec<(Range<usize>, usize, Script, Level)> = vec![];
        for ((at, g), script) in graphemes.iter().zip(&scripts) {
            let face = self.face_for(g, *script);
            let level = bidi.levels[*at];
            match runs.last_mut() {
                Some(r) if r.1 == face && r.2 == *script && r.3 == level => r.0.end = at + g.len(),
                _ => runs.push((*at..at + g.len(), face, *script, level)),
            }
        }
        let mut out = vec![];
        for (range, face, script, level) in runs {
            self.run(text, range, face, script, level, offset, &mut out);
        }
        out.sort_by_key(|p| p.text.start);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn run(&self, text: &str, range: Range<usize>, slot: usize, script: Script, level: Level, offset: usize, out: &mut Vec<Piece>) {
        let c = &self.faces[slot];
        let font = c.face.font();
        let inst = c.face.instance(c.weight);
        let shaper = c.face.shaper.shaper(&font).instance(Some(&inst.shape)).build();
        let part = &text[range.clone()];
        let mut b = UnicodeBuffer::new();
        b.push_str(part);
        b.set_pre_context(&text[..range.start]);
        b.set_post_context(&text[range.end..]);
        b.set_direction(if level.is_rtl() { Direction::RightToLeft } else { Direction::LeftToRight });
        if let Ok(tag) = script.short_name().as_bytes().try_into().map(|t: &[u8; 4]| Tag::new(t))
            && let Some(s) = harfrust::Script::from_iso15924_tag(tag)
        {
            b.set_script(s);
        }
        b.guess_segment_properties();
        let joined = joins(script);
        let mut features = vec![];
        if self.spec.tracking != 0.0 && !joined {
            features.extend([b"liga", b"clig"].map(|t| Feature::new(Tag::new(t), 0, ..)));
        }
        if self.spec.tabular {
            features.extend([b"tnum", b"lnum"].map(|t| Feature::new(Tag::new(t), 1, ..)));
        }
        let shaped = shaper.shape(b, ShapeOptions::new().features(&features));
        let k = self.spec.size / c.face.upem;
        let (info, pos) = (shaped.glyph_infos(), shaped.glyph_positions());
        let mut starts: Vec<usize> = info.iter().map(|i| i.cluster as usize).collect();
        starts.sort_unstable();
        starts.dedup();
        let mut i = 0;
        while i < info.len() {
            let start = info[i].cluster as usize;
            let next = starts.iter().copied().find(|s| *s > start).unwrap_or(part.len());
            let src = &part[start..next];
            let (mut x, mut glyphs) = (0.0, vec![]);
            while i < info.len() && info[i].cluster as usize == start {
                let p = &pos[i];
                glyphs.push(Glyph { face: slot, id: info[i].glyph_id, x: x + p.x_offset as f32 * k, y: -(p.y_offset as f32) * k });
                x += p.x_advance as f32 * k;
                i += 1;
            }
            let space = src.chars().all(|c| c.is_whitespace() || c.is_control() || c == '\u{200B}');
            if space {
                x += self.spec.space * self.spec.size;
                glyphs.clear();
            }
            out.push(Piece { text: offset + range.start + start..offset + range.start + next, advance: x, glyphs, level, space, joined });
        }
    }
}

fn build(s: &Spec) -> Layout {
    let main = fonts::choose(&s.font, s.weight, s.italic);
    let cap = main.face.cap * s.size;
    let japanese = s.text.chars().any(|c| matches!(c.script(), Script::Hiragana | Script::Katakana));
    let mut sh = Shaper { spec: s, main: main.clone(), faces: vec![main], index: HashMap::new(), japanese };
    sh.index.insert(sh.main.face.key, 0);
    let track = s.tracking / 1000.0 * s.size;

    // Lines of pieces, in reading order.
    let mut lines: Vec<(Vec<Piece>, bool)> = vec![];
    let mut offset = 0;
    for para in s.text.split('\n') {
        let clean = para.strip_suffix('\r').unwrap_or(para);
        let pieces = sh.paragraph(clean, offset);
        let rtl = BidiInfo::new(clean, None).paragraphs.first().is_some_and(|p| p.level.is_rtl());
        if s.wrap > 0.0 {
            let breaks: Vec<usize> = unicode_linebreak::linebreaks(clean).filter(|b| b.1 == BreakOpportunity::Allowed).map(|b| b.0 + offset).collect();
            let mut width = s.wrap;
            let ends = wrap(&pieces, &breaks, width, track);
            if s.balance && ends.len() > 1 {
                let (mut lo, mut hi) = (s.wrap * 0.4, s.wrap);
                for _ in 0..12 {
                    let mid = (lo + hi) * 0.5;
                    let widest = pieces_fit(&pieces, &breaks, mid, track);
                    if widest && wrap(&pieces, &breaks, mid, track).len() <= ends.len() { hi = mid } else { lo = mid }
                }
                width = hi;
            }
            let mut rest = pieces.into_iter();
            let mut from = 0;
            for end in wrap(rest.as_slice(), &breaks, width, track) {
                lines.push((rest.by_ref().take(end - from).collect(), rtl));
                from = end;
            }
        } else {
            lines.push((pieces, rtl));
        }
        offset += para.len() + 1;
    }

    let gap = s.size * s.line_height;
    let block = cap + gap * (lines.len() - 1) as f32;
    let margin = 0.25 * s.size;
    let mut out = Layout { faces: vec![], glyphs: vec![], clusters: vec![], lines: vec![], words: 0, size: s.size, cap, bounds: [0.0; 4] };
    let widths: Vec<f32> = lines.iter().map(|(l, _)| width_of(l, track)).collect();
    let content = widths.iter().copied().fold(0.0, f32::max);
    let full = if s.wrap > 0.0 && !s.balance { s.wrap.max(content) } else { content }.max(s.min_width);
    let mut placed: Vec<(usize, Cluster, bool)> = vec![];
    for (n, (mut pieces, _)) in lines.into_iter().enumerate() {
        let base = -block * 0.5 + cap + gap * n as f32;
        let used = pieces.iter().rposition(|p| !p.space).map_or(0, |i| i + 1);
        pieces.truncate(used);
        let left = match s.align {
            Align::Left => -full * 0.5,
            Align::Center => -widths[n] * 0.5,
            Align::Right => full * 0.5 - widths[n],
        };
        let levels: Vec<Level> = pieces.iter().map(|p| p.level).collect();
        let mut x = left;
        let mut ink = [base - cap, base];
        for i in BidiInfo::reorder_visual(&levels) {
            let p = &pieces[i];
            let first = out.glyphs.len();
            for g in &p.glyphs {
                let c = &sh.faces[g.face];
                if !c.face.color {
                    let e = super::raster::extent(&c.face.outline(g.id, c.weight).path);
                    ink = [ink[0].min(base + g.y + e[1] * s.size), ink[1].max(base + g.y + e[3] * s.size)];
                } else {
                    ink = [ink[0].min(base - s.size), ink[1].max(base + 0.25 * s.size)];
                }
                out.glyphs.push(Glyph { x: x + g.x, y: base + g.y, ..g.clone() });
            }
            if !p.space {
                let src = &s.text[p.text.clone()];
                let c = Cluster {
                    glyphs: first..out.glyphs.len(),
                    x0: x,
                    x1: x + p.advance,
                    line: n,
                    word: 0,
                    joined: p.joined,
                    small: src.chars().any(|c| c.is_lowercase()),
                    rtl: p.level.is_rtl(),
                };
                placed.push((p.text.start, c, src.chars().next().is_some_and(wide)));
            }
            x += p.advance + if p.joined { 0.0 } else { track };
        }
        out.lines.push(Line { x0: left, x1: left + widths[n], base, top: base - cap - margin, bottom: base + margin, ink });
    }
    placed.sort_by_key(|p| p.0);
    let mut word = 0;
    for i in 0..placed.len() {
        let at = placed[i].0;
        if !s.words.is_empty() {
            word = s.words.partition_point(|r| r.end <= at).min(s.words.len() - 1);
        } else if i > 0 {
            let split = s.text[placed[i - 1].0..at].chars().any(char::is_whitespace) || placed[i].2 || placed[i - 1].2;
            word += usize::from(split);
        }
        placed[i].1.word = word;
    }
    out.words = if s.words.is_empty() { word + usize::from(!placed.is_empty()) } else { s.words.len() };
    out.clusters = placed.into_iter().map(|p| p.1).collect();
    out.faces = sh.faces;
    let (top, bottom) = (out.lines[0].top, out.lines[out.lines.len() - 1].bottom);
    out.bounds = [-full * 0.5, top, full * 0.5, bottom];
    out
}

/// Width without the spaces at the end.
fn width_of(p: &[Piece], track: f32) -> f32 {
    let n = p.iter().rposition(|p| !p.space).map_or(0, |i| i + 1);
    let gaps = p[..n].iter().rev().skip(1).filter(|p| !p.joined).count();
    p[..n].iter().map(|p| p.advance).sum::<f32>() + gaps as f32 * track
}

/// Whether no word is wider than a line.
fn pieces_fit(p: &[Piece], breaks: &[usize], width: f32, track: f32) -> bool {
    let mut from = 0;
    (1..=p.len()).all(|i| {
        let stop = i == p.len() || breaks.binary_search(&p[i].text.start).is_ok();
        if stop {
            let ok = width_of(&p[from..i], track) <= width;
            from = i;
            return ok;
        }
        true
    })
}

/// Index after the last piece of every line. Words that are too long are split.
fn wrap(p: &[Piece], breaks: &[usize], width: f32, track: f32) -> Vec<usize> {
    let mut ends = vec![];
    let (mut from, mut good) = (0, 0);
    let mut i = 0;
    while i < p.len() {
        if i > from && breaks.binary_search(&p[i].text.start).is_ok() {
            good = i;
        }
        if !p[i].space && i > from && width_of(&p[from..=i], track) > width + 0.01 {
            let cut = if good > from { good } else { i };
            ends.push(cut);
            from = cut;
            good = cut;
            i = cut;
            continue;
        }
        i += 1;
    }
    ends.push(p.len());
    ends
}

/// A plain layout for labels in charts and frames.
pub fn label(text: &str, size: f32, weight: f32, align: Align) -> Arc<Layout> {
    layout(&Spec {
        text: text.into(),
        font: "Geist".into(),
        weight,
        italic: false,
        size,
        tracking: 0.0,
        space: 0.0,
        line_height: 1.2,
        align,
        wrap: 0.0,
        balance: false,
        tabular: true,
        min_width: 0.0,
        words: vec![],
    })
}
