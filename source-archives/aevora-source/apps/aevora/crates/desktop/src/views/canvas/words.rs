use crate::fonts::{MEDIUM, REGULAR, SEMIBOLD, Weight, mono};
use crate::theme::theme;
use core_model::canvas::{Kind, Node, ShapeKind, TextAlign, mind, route, svg};
use core_model::projects::Tint;
use core_model::{Id, markdown};
use eframe::egui;
use egui::text::{CCursor, CharIndex, LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, Galley, Stroke, Vec2, vec2};
use std::collections::HashMap;
use std::sync::Arc;

/// The room between the edge of a card and its words.
pub const PAD: (f64, f64) = (15.0, 12.0);
/// Where words begin that stand beside a sign.
pub const ASIDE: f64 = 37.0;
/// From one line to the next in the title and in the text of a card, and the
/// room between the two.
pub const HEAD: f64 = 20.0;
pub const BODY: f64 = 19.0;
pub const UNDER: f64 = 3.0;
/// How far the words of a to-do are from where its box begins.
const INDENT: f64 = 1.6;
const MOST_KEPT: usize = 4_000;

/// How a text on the canvas looks at zoom 1.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub font: f64,
    /// From one line to the next.
    pub line: f64,
    pub weight: Weight,
    pub color: Color32,
    /// Where the lines stand in their column.
    pub align: Align,
    /// Markdown is read, not shown as it is typed.
    pub rich: bool,
    /// Struck through, because it is done.
    pub strike: bool,
}

/// Where a text of an object goes, from the upper left corner of the object.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub style: Style,
}

impl Slot {
    /// Where the lines start, have their middle or end, as they are aligned.
    pub fn anchor(&self) -> f64 {
        self.x + self.width * f64::from(self.style.align.to_factor())
    }

    pub fn rows(&self) -> usize {
        ((self.height + 1.0) / self.style.line).floor().max(1.0) as usize
    }
}

/// Which text of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Title,
    Text,
    /// The words on a connector.
    Label,
}

pub fn style(font: f64, weight: Weight, color: Color32) -> Style {
    Style { font, line: svg::line_height(font), weight, color, align: Align::LEFT, rich: false, strike: false }
}

/// A text ready to be painted. `at` counts in canvas units at zoom 1.
pub struct Block {
    pub at: Vec2,
    pub galley: Arc<Galley>,
    /// Boxes in front of to-dos, from `at`, in the size the text was made at.
    pub boxes: Vec<(egui::Rect, bool)>,
}

struct Set {
    key: u64,
    used: u64,
    blocks: Vec<Block>,
}

/// Where the title and the text of an object go.
pub type Slots = [Option<Slot>; 2];

struct Place {
    key: u64,
    used: u64,
    slots: Slots,
}

/// Texts that were laid out before. They stay valid until the atlas of the
/// font is cleared.
#[derive(Default)]
pub struct Words {
    sets: HashMap<Id, Set>,
    places: HashMap<Id, Place>,
    frame: u64,
    fill: f32,
    pixels: f32,
}

impl Words {
    pub fn begin(&mut self, ctx: &egui::Context) {
        let fill = ctx.fonts(|f| f.font_atlas_fill_ratio());
        let pixels = ctx.pixels_per_point();
        if fill < self.fill || pixels != self.pixels {
            self.sets.clear();
            self.places.clear();
        }
        (self.fill, self.pixels) = (fill, pixels);
        self.frame += 1;
        if self.sets.len() > MOST_KEPT {
            let old = self.frame.saturating_sub(2);
            self.sets.retain(|_, set| set.used >= old);
        }
        if self.places.len() > MOST_KEPT {
            let old = self.frame.saturating_sub(2);
            self.places.retain(|_, place| place.used >= old);
        }
    }

    /// The same as [`slot`] for both texts of an object, but remembered.
    pub fn slots(&mut self, ctx: &egui::Context, node: &Node, level: usize) -> Slots {
        let title = if let Kind::Card { title, .. } = &node.kind { title.as_str() } else { "" };
        let size = (node.w.to_bits(), node.h.to_bits());
        let key = egui::util::hash((node.rev, size, level, theme().dark, title, node.kind.text(), node.tint.label()));
        let frame = self.frame;
        match self.places.get_mut(&node.id).filter(|place| place.key == key) {
            Some(place) => {
                place.used = frame;
                place.slots
            }
            None => {
                let slots = [Part::Title, Part::Text].map(|part| slot(ctx, node, part, level));
                self.places.insert(node.id.clone(), Place { key, used: frame, slots });
                slots
            }
        }
    }

    /// The first text of an object that was drawn before.
    pub fn known(&self, id: &Id) -> Option<Slot> {
        self.places.get(id)?.slots[0]
    }

    pub fn get(&mut self, id: &Id, key: u64, make: impl FnOnce() -> Vec<Block>) -> &[Block] {
        let frame = self.frame;
        if self.sets.get(id).is_none_or(|set| set.key != key) {
            self.sets.insert(id.clone(), Set { key, used: frame, blocks: make() });
        }
        match self.sets.get_mut(id) {
            Some(set) => {
                set.used = frame;
                &set.blocks
            }
            None => &[],
        }
    }
}

/// Lays out `text` at `zoom`, `width` wide and cut after `rows` lines.
pub fn lay(ctx: &egui::Context, text: &str, style: &Style, width: f64, rows: usize, zoom: f64) -> Block {
    let (mut job, todos) = if style.rich { read(text, style, zoom) } else { (plain(text, style, zoom), Vec::new()) };
    // A little more than the box, so that rounding does not break a line that just fits.
    job.wrap = TextWrapping { max_width: (width * zoom) as f32 + 0.75, max_rows: rows.max(1), ..Default::default() };
    job.halign = style.align;
    let galley = ctx.fonts_mut(|f| f.layout_job(job));
    let side = (style.font * zoom) as f32;
    let boxes = todos
        .into_iter()
        .filter(|(at, _)| *at < galley.end().index.0)
        .map(|(at, done)| {
            let place = galley.pos_from_cursor(CCursor::new(CharIndex(at)));
            let left = place.min.x - (style.font * zoom * INDENT) as f32;
            let center = egui::pos2(left + side / 2.0, place.center().y);
            (egui::Rect::from_center_size(center, Vec2::splat(side)), done)
        })
        .collect();
    Block { at: Vec2::ZERO, galley, boxes }
}

/// The height of `text` at zoom 1.
pub fn height(ctx: &egui::Context, text: &str, style: &Style, width: f64) -> f64 {
    let rows = lay(ctx, text, style, width, usize::MAX, 1.0).galley.rows.len().max(1);
    rows as f64 * style.line
}

/// The width of the longest line of `text` at zoom 1, unbroken.
pub fn width(ctx: &egui::Context, text: &str, style: &Style) -> f64 {
    let style = Style { align: Align::LEFT, ..*style };
    f64::from(lay(ctx, text, &style, 1.0e6, usize::MAX, 1.0).galley.size().x)
}

fn format(style: &Style, zoom: f64) -> TextFormat {
    TextFormat {
        font_id: style.weight.at((style.font * zoom) as f32),
        color: style.color,
        line_height: Some((style.line * zoom) as f32),
        valign: Align::Center,
        strikethrough: if style.strike { Stroke::new(1.0, style.color) } else { Stroke::NONE },
        ..Default::default()
    }
}

pub fn plain(text: &str, style: &Style, zoom: f64) -> LayoutJob {
    LayoutJob::single_section(text.to_string(), format(style, zoom))
}

/// Markdown as it reads. The second part names the characters that follow the
/// box of a to-do.
fn read(text: &str, style: &Style, zoom: f64) -> (LayoutJob, Vec<(usize, bool)>) {
    let t = theme();
    let base = format(style, zoom);
    let size = (style.font * zoom) as f32;
    let heavy = SEMIBOLD;
    let mut job = LayoutJob::default();
    let mut todos = Vec::new();
    for (n, line) in markdown::lines(text).enumerate() {
        if n > 0 {
            job.append("\n", 0.0, base.clone());
        }
        if line.code {
            let is_fence = line.text.trim_start().starts_with("```") || line.text.trim_start().starts_with("~~~");
            if !is_fence {
                job.append(line.text, 0.0, TextFormat { font_id: mono(size * 0.9), ..base.clone() });
            }
            continue;
        }
        let trimmed = line.text.trim_start();
        let indent = (line.text.len() - trimmed.len()).min(12) as f32 * size * 0.3;
        if let Some(level) = markdown::heading_level(line.text) {
            let grow = if level == 1 { 1.12 } else { 1.0 };
            let bold = TextFormat { font_id: heavy.at(size * grow), color: t.text, ..base.clone() };
            inline(line.text[usize::from(level)..].trim(), &bold, 0.0, &mut job);
        } else if let Some(todo) = markdown::todo_line(line.text, 0) {
            todos.push((job.text.chars().count(), todo.done));
            let look = if todo.done {
                TextFormat { color: t.faint, strikethrough: Stroke::new(1.0, t.faint), ..base.clone() }
            } else {
                base.clone()
            };
            inline(if todo.text.is_empty() { " " } else { &todo.text }, &look, indent + size * INDENT as f32, &mut job);
        } else if let Some(mark) = markdown::list_marker(trimmed) {
            let (head, rest) = trimmed.split_at(mark.min(trimmed.len()));
            let sign = if head.starts_with(|c: char| c.is_ascii_digit()) { head.trim_end() } else { "•" };
            job.append(sign, indent, TextFormat { color: t.faint, ..base.clone() });
            inline(rest.trim_start(), &base, size * 0.5, &mut job);
        } else if let Some(quote) = trimmed.strip_prefix("> ") {
            inline(quote, &TextFormat { color: t.faint, ..base.clone() }, size * 0.7, &mut job);
        } else {
            inline(line.text, &base, 0.0, &mut job);
        }
    }
    (job, todos)
}

fn push(job: &mut LayoutJob, lead: &mut f32, text: &str, format: TextFormat) {
    if !text.is_empty() {
        job.append(text, std::mem::take(lead), format);
    }
}

#[derive(Clone, Copy, Default)]
struct Marks {
    bold: bool,
    italic: bool,
    strike: bool,
}

impl Marks {
    fn on(self, base: &TextFormat) -> TextFormat {
        let mut out = base.clone();
        if self.bold {
            out.font_id = SEMIBOLD.at(base.font_id.size);
        }
        out.italics |= self.italic;
        self.struck(out, base)
    }

    fn struck(self, mut out: TextFormat, base: &TextFormat) -> TextFormat {
        if self.strike {
            out.strikethrough = Stroke::new(1.0, base.color);
        }
        out
    }
}

fn inline(line: &str, base: &TextFormat, mut lead: f32, job: &mut LayoutJob) {
    let t = theme();
    let mut marks = Marks::default();
    let (mut from, mut at) = (0, 0);
    while let Some(rest) = line.get(at..).filter(|r| !r.is_empty()) {
        let after = |mark: &str| rest.get(mark.len()..).unwrap_or("");
        let opens = |mark: &str| {
            let next = after(mark);
            next.contains(mark) && !next.starts_with(char::is_whitespace) && !next.starts_with(mark)
        };
        let before_word = !line[..at].ends_with(char::is_alphanumeric);
        let flush = |job: &mut LayoutJob, lead: &mut f32, marks: Marks| {
            push(job, lead, line.get(from..at).unwrap_or(""), marks.on(base));
        };
        if rest.starts_with('`')
            && let Some(len) = after("`").find('`')
        {
            flush(job, &mut lead, marks);
            let look = TextFormat { font_id: mono(base.font_id.size * 0.92), background: t.hover, ..base.clone() };
            push(job, &mut lead, &after("`")[..len], look);
            at += len + 2;
            from = at;
            continue;
        }
        if let Some((shown, len)) = link(rest) {
            flush(job, &mut lead, marks);
            push(job, &mut lead, shown, TextFormat { color: t.link, ..marks.on(base) });
            at += len;
            from = at;
            continue;
        }
        let double = ["**", "__"].into_iter().find(|m| rest.starts_with(m));
        if let Some(mark) = double.filter(|m| marks.bold || opens(m)) {
            flush(job, &mut lead, marks);
            marks.bold = !marks.bold;
            at += mark.len();
            from = at;
            continue;
        }
        if rest.starts_with("~~") && (marks.strike || opens("~~")) {
            flush(job, &mut lead, marks);
            marks.strike = !marks.strike;
            at += 2;
            from = at;
            continue;
        }
        let single = ["*", "_"].into_iter().find(|m| rest.starts_with(m));
        if double.is_none()
            && let Some(mark) = single.filter(|m| marks.italic || (opens(m) && (*m == "*" || before_word)))
        {
            flush(job, &mut lead, marks);
            marks.italic = !marks.italic;
            at += mark.len();
            from = at;
            continue;
        }
        at += double.map_or_else(|| rest.chars().next().map_or(1, char::len_utf8), str::len);
    }
    push(job, &mut lead, line.get(from..).unwrap_or(""), marks.on(base));
}

/// The words of a link at the start of `text`, and how long the link is.
fn link(text: &str) -> Option<(&str, usize)> {
    if let Some(inner) = text.strip_prefix("[[") {
        let len = inner.find("]]")?;
        let words = inner[..len].split('|').next_back()?.trim();
        return (!words.is_empty()).then_some((words, len + 4));
    }
    let lead = if text.starts_with("![") { 2 } else { 1 };
    let inner = text.strip_prefix("![").or_else(|| text.strip_prefix('['))?;
    let words = inner.find("](")?;
    let end = inner[words..].find(')')?;
    let shown = &inner[..words];
    (!shown.is_empty() && !shown.contains('[')).then_some((shown, lead + words + end + 1))
}

fn aligned(node: &Node) -> Align {
    match node.text_align() {
        TextAlign::Left => Align::LEFT,
        TextAlign::Center => Align::Center,
        TextAlign::Right => Align::RIGHT,
    }
}

/// Where the text of `node` goes. `level` is the place of a topic in its map.
pub fn slot(ctx: &egui::Context, node: &Node, part: Part, level: usize) -> Option<Slot> {
    let t = theme();
    let inner = |width: f64| (node.w - 2.0 * width).max(8.0);
    let ink = |tinted: Color32| if node.tint == Tint::Neutral { t.text } else { tinted };
    let align = aligned(node);
    match (&node.kind, part) {
        (Kind::Card { .. }, Part::Title) => Some(card(ctx, node, align)[0]),
        (Kind::Card { .. }, Part::Text) => Some(card(ctx, node, align)[1]),
        (Kind::Sticky { text }, Part::Text) => {
            let roomy = sticky(node, true);
            let fits = height(ctx, text, &roomy.style, roomy.width) <= roomy.height + 1.0;
            Some(if fits { roomy } else { sticky(node, false) })
        }
        (Kind::Text { size, .. }, Part::Text) => {
            let heavy = size.points() >= 28.0;
            let weight = if heavy { SEMIBOLD } else { REGULAR };
            let style = Style { align, ..style(size.points(), weight, ink(t.tint(node.tint).text)) };
            Some(Slot { x: 0.0, y: 0.0, width: node.w, height: f64::MAX, style })
        }
        (Kind::Shape { shape, text, .. }, Part::Text) => {
            let style = Style { align, ..style(15.0, REGULAR, t.text) };
            let margins = svg::shape_margins(node.text_align());
            Some(middle(ctx, node, text, style, |tall| route::room(*shape, node.w, node.h, tall) - margins, *shape))
        }
        (Kind::Topic { text, .. }, Part::Text) => {
            let across = if level > 1 { 8.0 } else { mind::topic_padding(level).0 - 2.0 };
            let style = Style { align, ..topic(level, topic_ink(level, node.tint)) };
            Some(middle(ctx, node, text, style, |_| node.w - 2.0 * across, ShapeKind::Rectangle))
        }
        (Kind::Group { .. }, Part::Title) => {
            let Kind::Group { title } = &node.kind else { return None };
            let style = Style { line: 18.0, ..style(12.5, MEDIUM, t.tint(node.tint).text) };
            let width = width(ctx, title, &style).ceil().max(24.0).min(inner(7.0).max(60.0));
            Some(Slot { x: 7.0, y: 2.0 - super::scene::CHIP_UP - super::scene::CHIP, width, height: style.line, style })
        }
        (Kind::Link { .. }, Part::Title) => {
            let style = Style { line: HEAD, ..style(14.0, MEDIUM, t.text) };
            let y = if node.h < 44.0 { (node.h - HEAD) / 2.0 } else { node.h / 2.0 - 20.0 };
            Some(Slot { y, ..beside(node, style) })
        }
        _ => None,
    }
}

/// One line of words beside a sign.
pub fn beside(node: &Node, style: Style) -> Slot {
    Slot { x: ASIDE, y: 0.0, width: (node.w - ASIDE - PAD.0).max(8.0), height: style.line, style }
}

/// The letters of a topic by its place in the map.
fn topic(level: usize, color: Color32) -> Style {
    match level {
        0 => Style { line: 28.0, ..style(22.0, SEMIBOLD, color) },
        1 => style(15.0, MEDIUM, color),
        _ => style(14.0, REGULAR, color),
    }
}

/// The size of a topic whose words get the whole width there is. There is room
/// for the letters of an exported picture too, which are not the same.
pub fn topic_size(ctx: &egui::Context, text: &str, level: usize) -> (f64, f64) {
    let (least, most) = mind::topic_widths(level);
    let (across, down) = match level {
        0 => (28.0, 18.0),
        1 => (19.0, 10.0),
        _ => mind::topic_padding(level),
    };
    let own = topic(level, Color32::PLACEHOLDER);
    let exported = style(mind::topic_font(level), if level < 2 { SEMIBOLD } else { REGULAR }, Color32::PLACEHOLDER);
    let (tight, _) = mind::topic_padding(level);
    let wide = |style: &Style, pad: f64| (width(ctx, text, style).ceil() + 2.0 + 2.0 * pad).ceil();
    let w = wide(&own, across).max(wide(&exported, tight)).clamp(least, most);
    (w, height(ctx, text, &own, w - 2.0 * tight + 4.0) + 2.0 * down)
}

/// The place of the words on a sticky note. An older note that is full of
/// words has them closer together, so that all of them stay on it.
pub fn sticky(node: &Node, roomy: bool) -> Slot {
    let (font, line, weight, across, down) =
        if roomy { (14.0, 19.0, MEDIUM, 12.0, 11.0) } else { (13.0, 17.0, MEDIUM, 12.0, 7.0) };
    let ink = style(font, weight, theme().sticky(node.tint).1);
    let style = Style { line, rich: true, align: aligned(node), ..ink };
    let width = (node.w - 2.0 * across).max(8.0);
    Slot { x: across, y: down, width, height: node.h - 2.0 * down + 2.0, style }
}

/// The title and the text of a card. They stand closer together when the text
/// would not fit otherwise.
fn card(ctx: &egui::Context, node: &Node, align: Align) -> [Slot; 2] {
    let t = theme();
    let Kind::Card { title, text } = &node.kind else { return [0.0, 0.0].map(|_| sticky(node, true)) };
    let width = (node.w - 2.0 * PAD.0).max(8.0);
    let head = Style { line: HEAD, align, ..style(14.0, MEDIUM, t.text) };
    let make = |(top, gap, end, line): (f64, f64, f64, f64)| {
        let tall = (node.h - top - 8.0).min(3.0 * head.line).max(head.line);
        let title_slot = Slot { x: PAD.0, y: top, width, height: tall, style: head };
        let used = if title.trim().is_empty() { 0.0 } else { height(ctx, title, &head, width).min(tall) + gap };
        let body = Style { line, rich: true, align, ..style(13.0, REGULAR, t.soft) };
        let y = top + used;
        let text_slot = Slot { x: PAD.0, y, width, height: node.h - y - end, style: body };
        let needed = if text.trim().is_empty() { 0.0 } else { height(ctx, text, &body, width) };
        ([title_slot, text_slot], needed <= text_slot.height + 1.0)
    };
    let (roomy, fits) = make((PAD.1, UNDER, 9.0, BODY));
    if fits {
        return roomy;
    }
    let (tight, fits) = make((8.0, 1.0, 4.0, 17.0));
    if fits { tight } else { roomy }
}

/// The color of the words on a topic. The central one is dark.
pub fn topic_ink(level: usize, tint: Tint) -> Color32 {
    let t = theme();
    match level {
        0 => t.canvas,
        1 => t.tint(tint).text,
        _ => t.text,
    }
}

/// Text in the middle of an object. A shape gets wider or narrower with the
/// height of its text, so the smallest number of lines that holds it is taken.
fn middle(
    ctx: &egui::Context,
    node: &Node,
    text: &str,
    style: Style,
    room: impl Fn(f64) -> f64,
    shape: ShapeKind,
) -> Slot {
    let step = style.line;
    let most = ((node.h - 6.0) / step).floor().clamp(1.0, 60.0) as usize;
    let rows_at = |width: f64| lay(ctx, text, &style, width, usize::MAX, 1.0).galley.rows.len().max(1);
    let even = matches!(shape, ShapeKind::Rectangle | ShapeKind::Rounded);
    let lines = if even {
        rows_at(room(step).max(8.0)).min(most)
    } else {
        (1..=most).find(|n| rows_at(room(*n as f64 * step).max(8.0)) <= *n).unwrap_or(most)
    };
    let (tall, width) = (lines as f64 * step, room(lines as f64 * step).max(8.0));
    Slot { x: (node.w - width) / 2.0, y: (node.h - tall) / 2.0, width, height: tall, style }
}

/// The blocks of one object, from its texts and slots.
pub fn blocks(ctx: &egui::Context, texts: &[(&str, Slot)], zoom: f64) -> Vec<Block> {
    texts
        .iter()
        .filter(|(text, slot)| !text.trim().is_empty() && slot.height > 6.0)
        .map(|(text, slot)| {
            let mut block = lay(ctx, text, &slot.style, slot.width, slot.rows(), zoom);
            block.at = vec2(slot.anchor() as f32, slot.y as f32);
            block
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::text::LayoutSection;

    fn pieces(job: &LayoutJob) -> Vec<(&str, &LayoutSection)> {
        job.sections.iter().map(|s| (&job.text[s.byte_range.start.0..s.byte_range.end.0], s)).collect()
    }

    fn look() -> Style {
        Style { rich: true, ..style(14.0, REGULAR, Color32::WHITE) }
    }

    fn shown(text: &str) -> String {
        read(text, &look(), 1.0).0.text
    }

    #[test]
    fn marks_are_read_and_not_shown() {
        assert_eq!(shown("a **bold** and *thin* `code` ~~old~~"), "a bold and thin code old");
        assert_eq!(shown("# Head\n- one\n1. two"), "Head\n•one\n1.two");
        assert_eq!(shown("[Site](https://a.org) and [[Note|words]]"), "Site and words");
    }

    #[test]
    fn marks_without_an_end_stay_as_typed() {
        for text in ["2 * 3 * 4", "a ** b", "snake_case_name", "** open", "`", "[x", "[[", "~~", "a_b_c"] {
            assert_eq!(shown(text), text);
        }
    }

    #[test]
    fn bold_words_get_the_heavier_font() {
        let (job, _) = read("x **y** z", &look(), 1.0);
        let weights: Vec<_> = pieces(&job).iter().map(|(t, s)| (*t, s.format.font_id.family.clone())).collect();
        assert_eq!(weights[1], ("y", SEMIBOLD.family()));
        assert_eq!(weights[2], (" z", REGULAR.family()));
    }

    #[test]
    fn a_todo_leaves_room_for_its_box() {
        let (job, todos) = read("Buy\n- [x] milk\n- [ ] bread", &look(), 1.0);
        assert_eq!(job.text, "Buy\nmilk\nbread");
        assert_eq!(todos, vec![(4, true), (9, false)]);
    }

    #[test]
    fn code_blocks_are_shown_as_written() {
        assert_eq!(shown("```\nlet **x** = 1;\n```"), "\nlet **x** = 1;\n");
    }
}
