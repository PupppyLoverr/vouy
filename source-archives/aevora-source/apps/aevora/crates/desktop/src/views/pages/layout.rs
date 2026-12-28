use super::doc::Doc;
use super::highlight::{Kind, Line, Look, Mark, Style, marks, parts};
use crate::fonts::{MEDIUM, REGULAR, SEMIBOLD, Weight, mono};
use crate::theme::Theme;
use eframe::egui;
use egui::text::{LayoutJob, LayoutSection, TextFormat, TextWrapping};
use egui::{Color32, CornerRadius, Stroke, Vec2};
use std::ops::Range;

pub const SIZE: f32 = 15.5;
pub const LINE: f32 = 25.0;
/// How far each level of a list moves in.
pub const STEP: f32 = 22.0;
/// How far the words of a to-do stand from the left of its box.
pub const TODO: f32 = 27.0;
/// How far each quote moves in.
pub const QUOTE: f32 = 17.0;
/// The space over a heading and under it.
const OVER: f32 = 28.0;
const UNDER: f32 = 6.0;
/// The height of an empty line between two others. With it a heading gets the
/// same space as without.
const EMPTY: f32 = 10.0;
/// The space between the columns of a table.
const BETWEEN: f32 = 24.0;
/// The space over and under the words of a table, and under the names of its
/// columns.
const CELL: f32 = 8.0;
const NAMES: f32 = 6.0;
/// The space left and right of the words of a table.
pub const TABLE_PAD: f32 = 12.0;
/// The space left of the text in which the marks of a heading hang.
pub const MARGIN: f32 = 34.0;
/// The space left and right of code.
pub const CODE_PAD: f32 = 12.0;
/// Lines longer than this are shown without styles.
const MOST_STYLED: usize = 16 * 1024;

/// What lines are laid out for. With another one all have to be laid out again.
#[derive(Clone, Copy, PartialEq)]
pub struct Paper {
    pub width: f32,
    /// How far the marks of a heading may stand to the left of the text.
    pub hang: f32,
    pub theme: Theme,
    pub points: f32,
}

/// How a line was drawn last. Lines that are far away keep only their height.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub height: f32,
    pub measured: bool,
    pub laid: Option<Box<Laid>>,
}

impl Shape {
    pub fn forget(&mut self) {
        self.measured = false;
        self.laid = None;
    }
}

/// Text that stands in for text of the file, with where it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    seen: usize,
    source: usize,
    len: usize,
}

/// What there is to know about a line apart from its text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// Where the cursor or an end of the selection is, from the line's start.
    pub points: Vec<usize>,
    /// Text that an input method is still working on, and where.
    pub composing: Option<(usize, String)>,
    /// Where the columns of the table are that the line is a part of.
    pub columns: Vec<Column>,
}

/// A column of a table, from the left of the line's words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub x: f32,
    pub width: f32,
}

/// One line, ready to draw. Offsets count from the start of the line.
#[derive(Clone, Debug)]
pub struct Laid {
    pub seen: Seen,
    pub job: LayoutJob,
    runs: Vec<Run>,
    /// Where the words start in the line.
    prefix: usize,
    len: usize,
    /// The marks before the words, when they can be seen.
    pub head: Option<LayoutJob>,
    /// Where the words start from the left.
    pub x: f32,
    pub above: f32,
    pub below: f32,
    pub marks: Vec<Mark>,
    shown: Vec<bool>,
    /// The only image of the line.
    pub image: Option<Mark>,
    /// Whether the words are left out because the image is there.
    pub bare: bool,
    /// The line under the names of columns, which is low without the cursor.
    pub ruled: bool,
    /// The cells of a row of a table, which are laid out on their own.
    pub cells: Vec<Cell>,
}

/// One cell of a row of a table.
#[derive(Clone, Debug)]
pub struct Cell {
    /// What stands between its bars.
    pub range: Range<usize>,
    pub laid: Laid,
}

impl Laid {
    /// The byte of the visible text that shows `at`.
    pub fn to_seen(&self, at: usize) -> usize {
        let after = self.runs.partition_point(|run| run.source <= at);
        let Some(run) = after.checked_sub(1).map(|i| self.runs[i]) else { return 0 };
        run.seen + (at - run.source).min(run.len)
    }

    /// The place in the line that a byte of the visible text shows. Between two
    /// styles it goes with the letter before it.
    pub fn to_source(&self, seen: usize) -> usize {
        if seen >= self.job.text.len() {
            return self.len;
        }
        let after = self.runs.partition_point(|run| run.seen < seen);
        match after.checked_sub(1).map(|i| self.runs[i]) {
            Some(run) => run.source + (seen - run.seen).min(run.len),
            None => self.prefix,
        }
    }

    /// Gives a part of the line another color, with a line through what is gone.
    pub fn recolor(&mut self, range: &Range<usize>, color: Color32, gone: bool) {
        for cell in &mut self.cells {
            if range.start < cell.range.end && cell.range.start < range.end {
                cell.laid.recolor(range, color, gone);
            }
        }
        let (from, to) = (self.to_seen(range.start), self.to_seen(range.end));
        for section in std::mem::take(&mut self.job.sections) {
            let (start, end) = (section.byte_range.start.0, section.byte_range.end.0);
            let cuts = [start, from.clamp(start, end), to.clamp(start, end), end];
            for (i, cut) in cuts.windows(2).enumerate().filter(|(_, cut)| cut[0] < cut[1]) {
                let mut part = section.clone();
                part.byte_range = egui::text::ByteIndex(cut[0])..egui::text::ByteIndex(cut[1]);
                if cut[0] > start {
                    part.leading_space = 0.0;
                }
                if i == 1 {
                    part.format.color = color;
                    if gone {
                        part.format.strikethrough = Stroke::new(1.0, color);
                    }
                }
                self.job.sections.push(part);
            }
            if start == end {
                self.job.sections.push(section);
            }
        }
    }

    pub fn head_start(&self) -> usize {
        self.prefix
    }

    /// The part of the line that shows `at`: a cell in a table, else all of it.
    pub fn part_of(&self, at: usize) -> &Laid {
        let cell = self.cells.iter().find(|cell| at <= cell.range.end).or(self.cells.last());
        cell.map_or(self, |cell| &cell.laid)
    }

    /// The part of the line that stands nearest to `x`, and the places in it.
    pub fn part_at(&self, x: f32) -> (&Laid, Range<usize>) {
        let after = self.cells.partition_point(|cell| cell.laid.x - BETWEEN / 2.0 <= x);
        match self.cells.get(after.saturating_sub(1)) {
            Some(cell) => (&cell.laid, cell.range.clone()),
            None => (self, 0..self.len),
        }
    }

    pub fn parts(&self) -> impl Iterator<Item = &Laid> {
        let whole = self.cells.is_empty().then_some(self);
        whole.into_iter().chain(self.cells.iter().map(|cell| &cell.laid))
    }

    /// Whether the cursor being at `points` shows other marks than now.
    pub fn is_stale(&self, seen: &Seen) -> bool {
        self.seen.composing != seen.composing
            || self.seen.columns != seen.columns
            || (!self.cells.is_empty() && self.seen.points != seen.points)
            || (self.ruled && self.seen.points.is_empty() != seen.points.is_empty())
            || (self.seen.points != seen.points
                && (shows(&self.marks, seen) != self.shown
                    || self.image.is_some() && self.seen.points.is_empty() != seen.points.is_empty()
                    || shows_head(self.prefix, true, seen) != shows_head(self.prefix, true, &self.seen)
                    || shows_head(self.prefix, false, seen) != shows_head(self.prefix, false, &self.seen)))
    }
}

/// Which marks have the cursor in or next to them.
fn shows(marks: &[Mark], seen: &Seen) -> Vec<bool> {
    marks.iter().map(|m| seen.points.iter().any(|at| m.whole.start <= *at && *at <= m.whole.end)).collect()
}

/// The marks of a heading show while the cursor is anywhere in it, others only
/// while it is in them.
fn shows_head(prefix: usize, heading: bool, seen: &Seen) -> bool {
    prefix > 0 && seen.points.iter().any(|at| heading || *at < prefix)
}

/// Which letters a line is written with.
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Text,
    Heading,
    /// The names of the columns of a table.
    Names,
    Mono,
}

/// The look of the words of a line, before bold and the like.
struct Base {
    size: f32,
    line: f32,
    above: f32,
    below: f32,
    face: Face,
    color: Color32,
}

impl Base {
    fn new(line: &Line, t: &Theme) -> Self {
        let mut base = Self { size: SIZE, line: LINE, above: 0.0, below: 0.0, face: Face::Text, color: t.text };
        match line.kind {
            Kind::Heading(level) => {
                base.face = Face::Heading;
                (base.size, base.line) = match level {
                    1 => (24.0, 32.0),
                    2 => (20.0, 28.0),
                    3 => (17.0, 25.0),
                    4 => (SIZE, LINE),
                    _ => (14.0, 22.0),
                };
                base.color = if level > 4 { t.soft } else { t.text };
            }
            Kind::Code => (base.size, base.line, base.face) = (13.0, 21.0, Face::Mono),
            Kind::Fence => (base.size, base.line, base.face) = (12.5, 17.0, Face::Mono),
            Kind::RowRule => (base.size, base.line, base.face) = (12.5, 24.0, Face::Mono),
            Kind::Row => (base.size, base.line) = (14.0, 20.0),
            Kind::Text if line.quotes > 0 => base.color = t.soft,
            _ => {}
        }
        base
    }

    fn weight(&self, style: Style) -> Weight {
        match (self.face, style.strong) {
            (Face::Heading, _) | (_, true) => SEMIBOLD,
            (Face::Names, _) => MEDIUM,
            _ => REGULAR,
        }
    }
}

fn is_heading(kind: Kind) -> bool {
    matches!(kind, Kind::Heading(_))
}

/// Whether there is nothing in a line that stands between others.
pub fn is_empty(doc: &Doc, at: usize) -> bool {
    at > 0
        && at + 1 < doc.lines().len()
        && doc.line(at).kind == Kind::Text
        && doc.text()[doc.words(at)..doc.buffer().end(at)].trim().is_empty()
}

/// Gives a line its space to the lines around it.
fn space(base: &mut Base, doc: &Doc, at: usize) {
    let kind = doc.line(at).kind;
    if is_empty(doc, at) {
        base.line = if is_heading(doc.line(at - 1).kind) { UNDER } else { EMPTY };
        return;
    }
    match kind {
        Kind::Heading(level) => {
            let over = if level < 4 { OVER } else { EMPTY };
            base.above = match at {
                0 => 0.0,
                _ if is_empty(doc, at - 1) => (over - EMPTY).max(0.0),
                _ => over,
            };
            let ends = at + 1 >= doc.lines().len() || is_empty(doc, at + 1);
            base.below = if ends { 0.0 } else { UNDER };
        }
        Kind::Row if is_head(doc, at) => (base.above, base.below) = (NAMES, NAMES),
        Kind::Row => (base.above, base.below) = (CELL, CELL),
        kind if kind.is_list() => (base.above, base.below) = (2.5, 2.5),
        _ => {}
    }
}

/// Whether a row names the columns of its table.
pub fn is_head(doc: &Doc, at: usize) -> bool {
    doc.line(at).kind == Kind::Row
        && at + 1 < doc.lines().len()
        && doc.line(at + 1).kind == Kind::RowRule
        && (at == 0 || !matches!(doc.line(at - 1).kind, Kind::Row | Kind::RowRule))
}

fn format(base: &Base, style: Style, t: &Theme) -> TextFormat {
    let code = style.code && base.face != Face::Mono;
    let font = match (base.face, code) {
        (Face::Mono, _) => mono(base.size),
        (_, true) => mono(base.size * 0.87),
        _ => base.weight(style).at(base.size),
    };
    let color = if style.sign {
        t.faint
    } else if style.tag || (style.link && base.face != Face::Mono) {
        t.accent_text
    } else {
        base.color
    };
    TextFormat {
        font_id: font,
        line_height: Some(base.line),
        extra_letter_spacing: if base.face == Face::Heading && !code { -0.2 } else { 0.0 },
        color,
        italics: style.emphasis,
        background: if style.code && !style.sign { t.code } else { Color32::TRANSPARENT },
        expand_bg: 2.0,
        background_corner_radius: CornerRadius::same(5),
        strikethrough: if style.strike { Stroke::new(1.0, color) } else { Stroke::NONE },
        ..Default::default()
    }
}

fn wrap(width: f32) -> TextWrapping {
    TextWrapping { max_width: width.max(40.0), ..Default::default() }
}

struct Builder {
    job: LayoutJob,
    runs: Vec<Run>,
}

impl Builder {
    fn push(&mut self, text: &str, source: usize, lead: f32, format: TextFormat) {
        let last = self.job.sections.last().map(|last| &last.format);
        // Slanted letters lean over what follows them.
        let leans = last.is_some_and(|last| last.italics) && !format.italics;
        let lead = if leans { lead + format.font_id.size * 0.14 } else { lead };
        // The soft fill of code reaches a little over its letters.
        let beside_code = last
            .is_some_and(|last| last.background != format.background && last.font_id.family != format.font_id.family);
        let lead = if beside_code { lead + 3.0 } else { lead };
        let seen = self.job.text.len();
        self.own(text, lead, format);
        match self.runs.last_mut() {
            Some(last) if last.source + last.len == source && last.seen + last.len == seen => last.len += text.len(),
            _ => self.runs.push(Run { seen, source, len: text.len() }),
        }
    }

    /// Text that is not from the file.
    fn own(&mut self, text: &str, lead: f32, format: TextFormat) {
        let from = self.job.text.len();
        self.job.text.push_str(text);
        let range = egui::text::ByteIndex(from)..egui::text::ByteIndex(self.job.text.len());
        let mut section = LayoutSection::new(range, format);
        section.leading_space = lead;
        self.job.sections.push(section);
    }
}

/// How far the words of a line stand from the left.
pub fn left_of(line: &Line) -> f32 {
    let own = match line.kind {
        Kind::Todo(_) => TODO,
        kind if kind.is_list() => STEP,
        _ => 0.0,
    };
    let pad = if line.kind.is_code() { CODE_PAD } else { 0.0 };
    f32::from(line.quotes) * QUOTE + f32::from(line.level.min(8)) * STEP + own + pad
}

/// The marks in a part of a line, by their places in the line.
fn marks_in(text: &str, range: Range<usize>) -> Vec<Mark> {
    let mut found = marks(&text[range.clone()]);
    for mark in &mut found {
        for place in [&mut mark.whole, &mut mark.inner, &mut mark.to] {
            *place = place.start + range.start..place.end + range.start;
        }
    }
    found
}

/// Writes a part of a line with its styles.
struct Words<'a> {
    text: &'a str,
    range: Range<usize>,
    marks: &'a [Mark],
    shown: &'a [bool],
    composing: Option<&'a (usize, String)>,
    /// Everything in it is a mark.
    quiet: bool,
}

impl Words<'_> {
    fn write(&self, out: &mut Builder, base: &Base, t: &Theme) {
        let Self { text, range, marks, shown, .. } = self;
        let near = |place: &Range<usize>| place.start - range.start..place.end - range.start;
        let relative: Vec<Mark> = marks
            .iter()
            .map(|m| Mark { look: m.look, whole: near(&m.whole), inner: near(&m.inner), to: 0..0 })
            .collect();
        for (part, mut style) in parts(range.len(), &relative, &|i| shown[i]) {
            style.sign |= self.quiet;
            let source = part.start + range.start..part.end + range.start;
            let mut from = source.start;
            if let Some((place, typed)) = self.composing.filter(|(p, _)| source.contains(p)) {
                out.push(&text[from..*place], from, 0.0, format(base, style, t));
                out.own(typed, 0.0, composing(base, style, t));
                from = *place;
            }
            if from < source.end {
                out.push(&text[from..source.end], from, 0.0, format(base, style, t));
            }
        }
        if let Some((place, typed)) = self.composing.filter(|(p, _)| *p >= range.end || range.is_empty()) {
            out.runs.push(Run { seen: out.job.text.len(), source: *place, len: 0 });
            out.own(typed, 0.0, composing(base, Style::default(), t));
        }
        if out.job.sections.is_empty() {
            out.push("", range.start, 0.0, format(base, Style::default(), t));
        }
    }
}

fn builder(width: f32) -> Builder {
    let job = LayoutJob { wrap: wrap(width), keep_trailing_whitespace: true, ..Default::default() };
    Builder { job, runs: Vec::new() }
}

/// Lays out one line. `has` tells if an image is there to be shown.
pub fn lay(doc: &Doc, at: usize, seen: Seen, paper: &Paper, has: &dyn Fn(&str) -> bool) -> Laid {
    let t = &paper.theme;
    let (text, line) = (doc.buffer().line(at), doc.line(at));
    let mut base = Base::new(line, t);
    space(&mut base, doc, at);
    if line.kind == Kind::Row {
        return lay_row(doc, at, seen, &base, t);
    }
    let words = line.prefix..text.len();
    let plain = line.kind.is_code() || matches!(line.kind, Kind::Rule | Kind::RowRule) || words.len() > MOST_STYLED;
    let found = if plain { Vec::new() } else { marks_in(text, words.clone()) };
    let shown = shows(&found, &seen);
    let image = found.first().filter(|m| line.kind == Kind::Image && m.look == Look::Image).cloned();
    let bare = seen.points.is_empty() && image.as_ref().is_some_and(|m| has(&text[m.to.clone()]));
    let mut x = left_of(line);
    let heading = is_heading(line.kind);
    let head = shows_head(line.prefix, heading, &seen).then(|| {
        let marks = &text[..line.prefix];
        let color = t.faint;
        let format = TextFormat { font_id: mono(12.0), line_height: Some(base.line), color, ..Default::default() };
        x = x.max(marks.chars().count() as f32 * 7.2 - if heading { paper.hang } else { 0.0 });
        LayoutJob { wrap: wrap(f32::INFINITY), ..LayoutJob::single_section(marks.into(), format) }
    });
    let right = if line.kind.is_code() { CODE_PAD } else { 0.0 };
    let mut out = builder(paper.width - x - right);
    if bare {
        out.push("", line.prefix, 0.0, format(&base, Style::default(), t));
    } else {
        let quiet = matches!(line.kind, Kind::Fence | Kind::Rule | Kind::RowRule);
        let composing = seen.composing.as_ref();
        Words { text, range: words, marks: &found, shown: &shown, composing, quiet }.write(&mut out, &base, t);
    }
    Laid {
        seen,
        job: out.job,
        runs: out.runs,
        prefix: line.prefix,
        len: text.len(),
        head,
        x,
        above: base.above,
        below: base.below,
        marks: found,
        shown,
        image,
        bare,
        ruled: line.kind == Kind::RowRule,
        cells: Vec::new(),
    }
}

/// Lays out a row of a table, each cell in its column.
fn lay_row(doc: &Doc, at: usize, seen: Seen, base: &Base, t: &Theme) -> Laid {
    let (text, line) = (doc.buffer().line(at), doc.line(at));
    let x = left_of(line) + TABLE_PAD;
    let whole = cells_of(&text[line.prefix..]).into_iter();
    let ranges = whole.map(|cell| cell.start + line.prefix..cell.end + line.prefix);
    let looks = head_look(doc, at, base, t);
    let base = looks.as_ref().unwrap_or(base);
    let last = seen.columns.len().saturating_sub(1);
    let cells: Vec<Cell> = ranges
        .enumerate()
        .map(|(i, range)| {
            let column = seen.columns.get(i).copied().unwrap_or(Column { x: 0.0, width: f32::INFINITY });
            // Words may use a part of the space to the next column.
            let width = column.width + if i < last { BETWEEN - 10.0 } else { 1.0 };
            let laid = lay_cell(text, range.clone(), &seen, (x + column.x, width), base, t);
            Cell { range, laid }
        })
        .collect();
    let (prefix, len, above, below) = (line.prefix, text.len(), base.above, base.below);
    let mut out = builder(f32::INFINITY);
    out.push("", prefix, 0.0, format(base, Style::default(), t));
    let (job, runs) = (out.job, out.runs);
    let (head, marks, shown, image) = (None, Vec::new(), Vec::new(), None);
    Laid { seen, job, runs, prefix, len, head, x, above, below, marks, shown, image, bare: false, ruled: false, cells }
}

/// The names of columns are quieter.
fn head_look(doc: &Doc, at: usize, base: &Base, t: &Theme) -> Option<Base> {
    let quiet = Base { size: 13.0, face: Face::Names, color: t.muted, ..*base };
    is_head(doc, at).then_some(quiet)
}

fn lay_cell(text: &str, range: Range<usize>, seen: &Seen, (x, width): (f32, f32), base: &Base, t: &Theme) -> Laid {
    let words = &text[range.clone()];
    let start = range.start + (words.len() - words.trim_start().len());
    let first = words.chars().next().map_or(0, char::len_utf8);
    let start = if words.trim().is_empty() { range.start + first } else { start };
    let end = (range.start + words.trim_end().len()).max(start);
    let composing = seen.composing.as_ref().filter(|(at, _)| range.start <= *at && *at <= range.end);
    let start = composing.map_or(start, |(at, _)| start.min(*at));
    // Spaces after the words can be seen as far as the cursor went into them.
    let here = seen.points.iter().copied().filter(|at| range.contains(at) || *at == range.end);
    let end = here.max().map_or(end, |at| end.max(at));
    let marks = marks_in(text, start..end);
    let shown = shows(&marks, seen);
    let mut out = builder(width);
    let words = Words { text, range: start..end, marks: &marks, shown: &shown, composing, quiet: false };
    words.write(&mut out, base, t);
    let (job, runs) = (out.job, out.runs);
    let seen = Seen::default();
    Laid {
        seen,
        job,
        runs,
        prefix: start,
        len: end,
        head: None,
        x,
        above: base.above,
        below: base.below,
        marks,
        shown,
        image: None,
        bare: false,
        ruled: false,
        cells: Vec::new(),
    }
}

fn composing(base: &Base, style: Style, t: &Theme) -> TextFormat {
    TextFormat { underline: Stroke::new(1.0, t.text), ..format(base, style, t) }
}

/// The places of the bars in a row of a table.
pub fn bars(row: &str) -> Vec<usize> {
    let bytes = row.as_bytes();
    (0..bytes.len()).filter(|i| bytes[*i] == b'|' && (*i == 0 || bytes[*i - 1] != b'\\')).collect()
}

/// What stands between the bars of a row.
pub fn cells_of(row: &str) -> Vec<Range<usize>> {
    let bars = bars(row);
    let mut out: Vec<Range<usize>> = bars.windows(2).map(|pair| pair[0] + 1..pair[1]).collect();
    if let Some(last) = bars.last().filter(|last| !row[**last + 1..].trim().is_empty()) {
        out.push(last + 1..row.len());
    }
    out
}

/// The lines of the table around a line.
pub fn table_of(doc: &Doc, at: usize) -> Range<usize> {
    let is_row = |line: &usize| matches!(doc.line(*line).kind, Kind::Row | Kind::RowRule);
    let start = (0..at).rev().take_while(is_row).last().unwrap_or(at);
    start..(at..doc.lines().len()).take_while(is_row).last().map_or(at, |last| last + 1)
}

/// How many cells of a column are measured, the longest first.
const MEASURED: usize = 12;

/// Where the columns of a table stand. They fill `width`, and the longest get
/// the most of it. `measure` says how wide a text is.
pub fn columns(
    doc: &Doc,
    table: Range<usize>,
    width: f32,
    t: &Theme,
    measure: &dyn Fn(&LayoutJob) -> f32,
) -> Vec<Column> {
    // The longest cells of each column: how long they are, their line and place.
    let mut longest: Vec<Vec<(usize, usize, Range<usize>)>> = Vec::new();
    for line in table.filter(|line| doc.line(*line).kind == Kind::Row) {
        let prefix = doc.line(line).prefix;
        for (i, cell) in cells_of(&doc.buffer().line(line)[prefix..]).into_iter().enumerate() {
            if longest.len() == i {
                longest.push(Vec::new());
            }
            let cell = cell.start + prefix..cell.end + prefix;
            let length = doc.buffer().line(line)[cell.clone()].trim().chars().count();
            let place = longest[i].partition_point(|(other, ..)| *other >= length);
            if place < MEASURED {
                longest[i].insert(place, (length, line, cell));
                longest[i].truncate(MEASURED);
            }
        }
    }
    let wanted: Vec<f32> = longest
        .iter()
        .map(|cells| {
            let widths = cells.iter().map(|(_, line, cell)| {
                let base = Base::new(doc.line(*line), t);
                let base = head_look(doc, *line, &base, t).unwrap_or(base);
                let place = (0.0, f32::INFINITY);
                measure(&lay_cell(doc.buffer().line(*line), cell.clone(), &Seen::default(), place, &base, t).job)
            });
            widths.fold(16.0, f32::max).ceil()
        })
        .collect();
    share(&wanted, width - TABLE_PAD * 2.0)
}

/// Shares the width of a table among columns that want so much.
fn share(wanted: &[f32], width: f32) -> Vec<Column> {
    let free = (width - BETWEEN * (wanted.len() as f32 - 1.0)).max(wanted.len() as f32);
    let all: f32 = wanted.iter().sum();
    let widths: Vec<f32> = if all <= free {
        wanted.iter().map(|w| w * free / all.max(1.0)).collect()
    } else {
        // Narrow columns keep what they want, the others get equal parts of the rest.
        let mut sorted = wanted.to_vec();
        sorted.sort_by(f32::total_cmp);
        let mut left = free;
        let mut most = 0.0;
        for (i, w) in sorted.iter().enumerate() {
            most = left / (sorted.len() - i) as f32;
            if *w > most {
                break;
            }
            left -= w;
        }
        wanted.iter().map(|w| w.min(most)).collect()
    };
    let mut x = 0.0;
    let place = |width: f32| {
        let column = Column { x, width: width.floor() };
        x = (x + width + BETWEEN).round();
        column
    };
    widths.into_iter().map(place).collect()
}

/// A guess at the height of a line that was not laid out yet.
pub fn guess(doc: &Doc, at: usize, width: f32, t: &Theme) -> f32 {
    let line = doc.line(at);
    let mut base = Base::new(line, t);
    space(&mut base, doc, at);
    match line.kind {
        Kind::RowRule => return RULE,
        Kind::Row => return base.above + base.line + base.below,
        _ => {}
    }
    let bytes = doc.buffer().end(at).saturating_sub(doc.words(at));
    let letter = base.size * if base.face == Face::Mono { 0.6 } else { 0.5 };
    let room = (width - left_of(line)).max(80.0);
    base.above + base.line * (bytes as f32 * letter / room).ceil().max(1.0) + base.below
}

/// The height of the line under the names of columns, while the cursor is
/// somewhere else.
pub const RULE: f32 = 1.0;

/// How large to show an image, given its size in pixels.
pub fn fit(image: Vec2, width: f32) -> Vec2 {
    let most = 640.0;
    let scale = (width / image.x.max(1.0)).min(most / image.y.max(1.0)).min(1.0);
    (image * scale).max(Vec2::splat(1.0))
}

/// The number before an item of a numbered list.
pub fn number(number: u32, t: &Theme) -> LayoutJob {
    let format =
        TextFormat { font_id: REGULAR.at(SIZE), line_height: Some(LINE), color: t.muted, ..Default::default() };
    LayoutJob::single_section(format!("{number}."), format)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper() -> Paper {
        Paper { width: 700.0, hang: MARGIN, theme: Theme::dark(), points: 1.0 }
    }

    fn laid(text: &str, points: &[usize]) -> Laid {
        lay(&Doc::new(text), 0, Seen { points: points.to_vec(), ..Default::default() }, &paper(), &|_| false)
    }

    #[test]
    fn marks_hide_until_the_cursor_touches_them() {
        let text = "a **bold** and [link](https://x.y) `c`";
        assert_eq!(laid(text, &[]).job.text, "a bold and link c");
        assert_eq!(laid(text, &[0]).job.text, "a bold and link c");
        assert_eq!(laid(text, &[2]).job.text, "a **bold** and link c");
        assert_eq!(laid(text, &[10]).job.text, "a **bold** and link c");
        assert_eq!(laid(text, &[20]).job.text, "a bold and [link](https://x.y) c");
        assert!(laid(text, &[0]).is_stale(&Seen { points: vec![5], ..Default::default() }));
        assert!(!laid(text, &[0]).is_stale(&Seen { points: vec![1], ..Default::default() }));
    }

    #[test]
    fn places_go_there_and_back() {
        for text in ["a **böld** 👩‍👩‍👧 *i* x", "- [ ] a `code` b", "## [[Home]] **x**", "", "**a**", "- "]
        {
            for points in [vec![], vec![3], vec![0]] {
                let laid = laid(text, &points);
                for (seen, _) in laid.job.text.char_indices() {
                    let source = laid.to_source(seen);
                    assert!(text.is_char_boundary(source), "{text} {seen}");
                    assert_eq!(laid.to_seen(source), seen, "{text} {points:?}");
                }
                assert_eq!(laid.to_source(laid.job.text.len()), text.len());
                for (source, _) in text.char_indices() {
                    assert!(laid.job.text.is_char_boundary(laid.to_seen(source)));
                }
            }
        }
        let bold = laid("x **a** y", &[]);
        assert_eq!(bold.job.text, "x a y");
        assert_eq!((bold.to_source(2), bold.to_source(3)), (2, 5));
    }

    #[test]
    fn words_that_are_still_composed_are_shown_but_not_in_the_text() {
        for (text, at, shown) in [("a b", 2, "a 日本b"), ("", 0, "日本"), ("- ", 2, "日本"), ("ab", 2, "ab日本")]
        {
            let seen = Seen { points: vec![at], composing: Some((at, "日本".into())), ..Default::default() };
            let laid = lay(&Doc::new(text), 0, seen, &paper(), &|_| false);
            assert_eq!(laid.job.text, shown, "{text}");
        }
    }

    /// As if every letter were ten points wide.
    fn ten(job: &LayoutJob) -> f32 {
        job.text.chars().count() as f32 * 10.0
    }

    #[test]
    fn the_cells_of_a_table_stand_under_each_other() {
        let doc = Doc::new("x\n| a | **long** cell |\n|---|---|\n| wide one | b |\n| c \\| d | e |\ny");
        assert_eq!(table_of(&doc, 3), 1..5);
        let t = Theme::dark();
        let columns = columns(&doc, 1..5, 700.0, &t, &ten);
        assert_eq!(columns.iter().map(|c| c.x).collect::<Vec<_>>(), [0.0, 331.0]);
        let seen = Seen { columns, ..Default::default() };
        for (line, words) in [(1, ["a", "long cell"]), (3, ["wide one", "b"]), (4, ["c | d", "e"])] {
            let laid = lay(&doc, line, seen.clone(), &paper(), &|_| false);
            let cells: Vec<_> = laid.cells.iter().map(|c| (c.laid.x, c.laid.job.text.as_str())).collect();
            assert_eq!(cells, [(TABLE_PAD, words[0]), (TABLE_PAD + 331.0, words[1])], "bars and marks are not shown");
        }
    }

    #[test]
    fn a_table_that_wants_too_much_wraps_its_long_columns() {
        let widths = |wanted: &[f32]| share(wanted, 548.0).iter().map(|c| c.width).collect::<Vec<_>>();
        assert_eq!(widths(&[50.0, 900.0, 400.0]), [50.0, 225.0, 225.0]);
        assert_eq!(widths(&[100.0, 100.0, 50.0]), [200.0, 200.0, 100.0]);
        let last = *share(&[300.0; 9], 600.0).last().unwrap();
        assert!(last.x + last.width <= 600.0, "{last:?}");
    }

    #[test]
    fn the_cursor_in_a_cell_shows_its_marks_and_the_spaces_before_it() {
        let text = "| a | **b**   |  |";
        let doc = Doc::new(text);
        let cells = |points: &[usize]| {
            let seen = Seen { points: points.to_vec(), ..Default::default() };
            let laid = lay(&doc, 0, seen, &paper(), &|_| false);
            laid.cells.iter().map(|c| c.laid.job.text.clone()).collect::<Vec<_>>()
        };
        assert_eq!(cells(&[]), ["a", "b", ""]);
        assert_eq!(cells(&[8]), ["a", "**b**", ""]);
        assert_eq!(cells(&[13]), ["a", "b  ", ""]);
        let laid = lay(&doc, 0, Seen::default(), &paper(), &|_| false);
        assert_eq!((laid.part_of(8).to_source(0), laid.part_of(17).to_source(0)), (6, 16));
    }

    #[test]
    fn any_letters_in_a_row_can_be_shown_with_the_cursor_anywhere() {
        const PARTS: [&str; 14] =
            ["|", "| ", " |", " ", "\u{a0}", "\u{3000}", "a", "é", "👩‍👩‍👧", "**", "`", "\\|", "[[b]]", "\\"];
        let mut dice = 0x2545_F491_4F6C_DD1D_u64;
        for _ in 0..3_000 {
            let mut text = "|".to_string();
            for _ in 0..dice % 9 + 1 {
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                text += PARTS[(dice % PARTS.len() as u64) as usize];
            }
            text += "|";
            let doc = Doc::new(&text);
            for at in (0..=text.len()).filter(|at| text.is_char_boundary(*at)) {
                for composing in [None, Some((at, "日".to_string()))] {
                    let is_in_cell = cells_of(&text).iter().any(|cell| cell.start <= at && at <= cell.end);
                    let typed = composing.is_some() && is_in_cell && doc.line(0).kind == Kind::Row;
                    let seen = Seen { points: vec![at], composing, ..Default::default() };
                    let laid = lay(&doc, 0, seen, &paper(), &|_| false);
                    for part in laid.parts() {
                        assert!(part.job.text.is_char_boundary(part.to_seen(at).min(part.job.text.len())), "{text:?}");
                        for (seen, _) in part.job.text.char_indices() {
                            assert!(text.is_char_boundary(part.to_source(seen)) || typed, "{text:?} {at} {seen}");
                        }
                    }
                    let shown = laid.parts().any(|part| part.job.text.contains('日'));
                    assert!(shown || !typed, "{text:?} hides what is typed at {at}");
                }
            }
        }
    }

    #[test]
    fn a_heading_has_the_same_space_with_and_without_an_empty_line() {
        let high = |text: &str, lines: Range<usize>| {
            let doc = Doc::new(text);
            let t = Theme::dark();
            let of = |at: usize| {
                let mut base = Base::new(doc.line(at), &t);
                space(&mut base, &doc, at);
                (base.above, base.line, base.below)
            };
            (lines.clone().map(of).map(|(a, _, _)| a).sum::<f32>(), of(lines.start).1, of(lines.end - 1).2)
        };
        assert_eq!(high("a\n# b\nc", 1..2), (28.0, 32.0, 6.0));
        assert_eq!(high("a\n\n# b\n\nc", 1..3), (18.0, 10.0, 0.0));
        assert_eq!(high("a\n\n# b\n\nc", 3..4).1, 6.0);
        assert_eq!(high("# b\nc", 0..1).0, 0.0);
        assert_eq!(high("a\n", 1..2).1, LINE, "the last line is there to write in");
    }
}
