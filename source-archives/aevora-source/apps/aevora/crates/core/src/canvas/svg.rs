use super::board::Board;
use super::mind;
use super::model::{Edge, Head, Kind, Node, Rect, ShapeKind, TextAlign, TreeDirection};
use super::route::{self, Path, Point};
use crate::Id;
use crate::markdown;
use crate::projects::Tint;
use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write};

pub const LABEL_FONT: f64 = 13.0;
/// Labels of connectors wrap at this width.
pub const LABEL_WIDTH: f64 = 180.0;
const MARGIN: f64 = 32.0;
/// How far the name of a frame begins over it.
const NAME: f64 = 30.0;
const HEAD: f64 = 12.0;
const EMPTY: Rect = Rect::new(0.0, 0.0, 400.0, 300.0);

pub struct Options<'a> {
    pub dark: bool,
    /// Only these objects, or everything. A group brings what is in it, and
    /// connectors appear when both of their objects do.
    pub only: Option<&'a [Id]>,
    /// Longest side in pixels.
    pub max_side: f64,
}

/// A picture of the canvas with its text as text. It loads nothing from
/// outside, and images appear as labelled boxes.
pub fn draw(board: &Board, options: &Options<'_>) -> String {
    let shown = shown(board, options.only);
    let levels = levels(board);
    let find = |id: &Id| board.node(id).filter(|n| shown.contains(&n.id));
    let mut edges: Vec<(&Edge, Path)> = board
        .edges()
        .filter(|e| options.only.is_none() || e.from.node().is_some() || e.to.node().is_some())
        .filter_map(|e| Some((e, route::connector(e, find)?)))
        .collect();
    edges.sort_by(|a, b| a.0.id.cmp(&b.0.id));

    let nodes: Vec<&Node> = board.nodes().filter(|n| shown.contains(&n.id)).collect();
    let boxes = nodes.iter().map(|n| drawn_box(n));
    let lines = edges.iter().map(|(e, path)| label_box(e, path).map_or(path.bounds(), |l| l.union(path.bounds())));
    let bounds = boxes.chain(lines).reduce(Rect::union).map_or(EMPTY, |b| b.grow(MARGIN));
    let (w, h) = (bounds.width().ceil(), bounds.height().ceil());
    let most = if options.max_side.is_finite() && options.max_side >= 1.0 { options.max_side } else { 4_096.0 };
    let scale = (most / w.max(h)).min(1.0);

    let theme = Theme::new(options.dark);
    let page = theme.page;
    let mut art = Art { out: String::new(), theme, x: bounds.x0, y: bounds.y0 };
    art.add(format_args!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" \
         font-family=\"system-ui, 'Segoe UI', sans-serif\">\n<title>{}</title>\n\
         <rect width=\"100%\" height=\"100%\" fill=\"{}\"/>\n",
        N((w * scale).max(1.0)),
        N((h * scale).max(1.0)),
        N(w),
        N(h),
        Plain(&board.info().title),
        page,
    ));
    let mut groups: Vec<(usize, &Node)> =
        nodes.iter().filter(|n| n.is_group()).map(|n| (group_depth(board, n), *n)).collect();
    groups.sort_by_key(|(depth, _)| *depth);
    groups.iter().for_each(|(_, group)| art.group(group));
    for child in nodes.iter().filter(|n| n.is_topic()) {
        if let Some(parent) = child.topic_parent().and_then(find) {
            let (level, direction) = levels.get(&child.id).copied().unwrap_or((2, TreeDirection::Both));
            art.branch(parent, child, level, direction);
        }
    }
    edges.iter().for_each(|(edge, path)| art.connector(edge, path));
    let children = mind::children_map(board);
    for node in nodes.iter().filter(|n| !n.is_group()) {
        art.node(node, levels.get(&node.id).copied().unwrap_or_default());
        if mind::is_closed(node) {
            art.closed_badge(board, node, &children, levels.get(&node.id).map(|l| l.1));
        }
    }
    art.out.push_str("</svg>\n");
    art.out
}

fn shown(board: &Board, only: Option<&[Id]>) -> HashSet<Id> {
    let hidden = board.hidden();
    let mut all: Vec<Id> = match only {
        Some(ids) => ids.to_vec(),
        None => board.nodes().map(|n| n.id.clone()).collect(),
    };
    for group in only.unwrap_or_default().iter().filter(|id| board.node(id).is_some_and(Node::is_group)) {
        all.extend(board.members_deep(group));
    }
    all.into_iter().filter(|id| !hidden.contains(id)).collect()
}

/// How far each topic is from its central topic, and how its map grows.
fn levels(board: &Board) -> HashMap<Id, (usize, TreeDirection)> {
    let children = mind::children_map(board);
    let mut out = HashMap::new();
    let mut open: Vec<(&Id, usize, TreeDirection)> = board
        .nodes()
        .filter_map(|n| match &n.kind {
            Kind::Topic { parent: None, layout, .. } => Some((&n.id, 0, layout.unwrap_or_default().direction)),
            _ => None,
        })
        .collect();
    while let Some((id, level, direction)) = open.pop() {
        out.insert(id.clone(), (level, direction));
        open.extend(children.get(id).into_iter().flatten().map(|c| (c, level + 1, direction)));
    }
    out
}

fn group_depth(board: &Board, node: &Node) -> usize {
    let mut depth = 0;
    let mut at = node.group.as_ref();
    while let Some(group) = at.and_then(|id| board.node(id)).filter(|_| depth < 64) {
        depth += 1;
        at = group.group.as_ref();
    }
    depth
}

/// The box of an object, larger when its text or its line runs out of it.
fn drawn_box(node: &Node) -> Rect {
    let rect = node.rect();
    match &node.kind {
        Kind::Text { text, size } => {
            let lines = fit(text, node.w, MOST_LINES, size.points(), 1.0).len() as f64;
            Rect { y1: rect.y1.max(rect.y0 + lines * line_height(size.points())), ..rect }
        }
        Kind::Ink { points, width } => {
            let points = points.iter().map(|p| ink_point(node, p)).map(|p| Rect::between(p, p));
            points.fold(rect, Rect::union).grow(ink_width(*width) / 2.0)
        }
        Kind::Group { title } if !title.trim().is_empty() => Rect { y0: rect.y0 - NAME, ..rect },
        _ => rect,
    }
}

fn ink_point(node: &Node, [x, y]: &[f32; 2]) -> Point {
    (node.x + f64::from(*x) * node.w, node.y + f64::from(*y) * node.h)
}

fn ink_width(width: f32) -> f64 {
    if width > 0.0 { f64::from(width).min(200.0) } else { 2.0 }
}

fn label_lines(edge: &Edge) -> Vec<String> {
    if edge.label.trim().is_empty() { Vec::new() } else { fit(&edge.label, LABEL_WIDTH, 4, LABEL_FONT, 1.0) }
}

fn label_box(edge: &Edge, path: &Path) -> Option<Rect> {
    let lines = label_lines(edge);
    let wide = lines.iter().map(|l| text_width(l, LABEL_FONT)).fold(0.0, f64::max) / 2.0 + 6.0;
    let tall = lines.len() as f64 * line_height(LABEL_FONT) / 2.0 + 2.0;
    let (x, y) = path.midpoint();
    (!lines.is_empty()).then(|| Rect::new(x - wide, y - tall, x + wide, y + tall))
}

// Text

const MOST_LINES: usize = 400;
const SHAPE_FONT: f64 = 15.0;
/// How much wider bold letters are.
pub const BOLD: f64 = 1.06;

/// Marks that sit on the letter before them and take no room.
fn is_joined(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{200b}'..='\u{200f}' | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
}

/// Letters that are as wide as they are high, such as Chinese and emoji.
fn is_wide(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe6f}' | '\u{ff00}'..='\u{ff60}' | '\u{ffe0}'..='\u{ffe6}' | '\u{1f300}'..='\u{1faff}'
        | '\u{20000}'..='\u{3fffd}')
}

/// The width of a letter in an ordinary sans serif font of size 1.
pub fn letter_width(c: char) -> f64 {
    match c {
        'i' | 'j' | 'l' | 'I' | '\'' | '|' | '.' | ',' | ':' | ';' | '!' => 0.28,
        ' ' | 'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '/' | '\\' | '-' | '"' | '*' => 0.38,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.9,
        'A'..='Z' | '&' | '+' | '=' | '<' | '>' | '~' => 0.69,
        c if is_joined(c) => 0.0,
        c if is_wide(c) => 1.05,
        _ => 0.58,
    }
}

/// About how wide a line of text is.
pub fn text_width(text: &str, font: f64) -> f64 {
    text.chars().map(letter_width).sum::<f64>() * font
}

pub fn line_height(font: f64) -> f64 {
    (font * 1.36).round()
}

/// Breaks text into lines of at most `width`, at spaces where there are any,
/// and says whether text is left after `most` lines. `advance` is the width
/// of a letter.
pub fn wrap(text: &str, width: f64, most: usize, advance: impl Fn(char) -> f64) -> (Vec<&str>, bool) {
    let mut out = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end();
        let (mut start, mut used) = (0, 0.0);
        let mut gap: Option<(usize, f64)> = None;
        for (at, c) in line.char_indices() {
            let step = advance(c);
            if c.is_whitespace() {
                used += step;
                gap = Some((at + c.len_utf8(), used));
                continue;
            }
            if at > start && is_wide(c) {
                gap = Some((at, used));
            }
            while used + step > width && step > 0.0 && at > start {
                let (cut, before) = gap.take().unwrap_or((at, used));
                let piece = line[start..cut].trim_end();
                if !piece.is_empty() {
                    if out.len() >= most {
                        return (out, true);
                    }
                    out.push(piece);
                }
                start = cut;
                used -= before;
            }
            used += step;
        }
        if out.len() >= most {
            return (out, true);
        }
        out.push(&line[start..]);
    }
    (out, false)
}

/// The lines that fit, with an ellipsis when that is not all of them.
fn fit(text: &str, width: f64, most: usize, font: f64, weight: f64) -> Vec<String> {
    let (lines, cut) = wrap(text, width.max(font), most.max(1), |c| letter_width(c) * font * weight);
    let mut lines: Vec<String> = lines.into_iter().map(str::to_string).collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if cut && let Some(last) = lines.last_mut() {
        last.push('…');
    }
    lines
}

/// How much of the width of a shape its text leaves free. Lines that all start
/// or end at one side need more room there.
pub fn shape_margins(align: TextAlign) -> f64 {
    if align == TextAlign::Center { 16.0 } else { 28.0 }
}

/// The lines of a text in the middle of a shape: the fewest that hold all of
/// it, or the largest block when none does.
fn fit_shape(text: &str, shape: ShapeKind, w: f64, h: f64) -> Vec<String> {
    let step = line_height(SHAPE_FONT);
    let most = (((h - 8.0) / step) as usize).clamp(1, MOST_LINES);
    let room = |lines: usize| route::room(shape, w, h, lines as f64 * step) - 12.0;
    let advance = |c| letter_width(c) * SHAPE_FONT;
    let whole = (1..=most.min(40)).find(|n| !wrap(text, room(*n).max(SHAPE_FONT), *n, advance).1);
    let area = |n: usize| n as f64 * room(n);
    let lines = whole.or_else(|| (1..=most).max_by(|a, b| area(*a).total_cmp(&area(*b)))).unwrap_or(1);
    fit(text, room(lines), lines, SHAPE_FONT, 1.0)
}

/// Markdown as it reads, line by line, up to `most` lines.
fn read_markdown(text: &str, most: usize) -> String {
    let mut out = String::new();
    for line in markdown::lines(text).take(most) {
        let trimmed = line.text.trim_start();
        if line.code {
            out.push_str(line.text);
        } else if let Some(todo) = markdown::todo_line(line.text, 0) {
            out.push_str(if todo.done { "☑ " } else { "☐ " });
            out.push_str(&markdown::plain_line(line.text));
        } else {
            if markdown::list_marker(trimmed).is_some() {
                out.push_str("• ");
            }
            out.push_str(&markdown::plain_line(line.text));
        }
        out.push('\n');
    }
    out
}

/// Text for XML. Characters that XML cannot hold are left out.
struct Plain<'a>(&'a str);

impl fmt::Display for Plain<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for c in self.0.chars() {
            match c {
                '&' => f.write_str("&amp;")?,
                '<' => f.write_str("&lt;")?,
                '>' => f.write_str("&gt;")?,
                '"' => f.write_str("&quot;")?,
                '\'' => f.write_str("&#39;")?,
                '\t' | '\n' | '\r' => f.write_char(' ')?,
                '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{fffe}' | '\u{ffff}' => {}
                c => f.write_char(c)?,
            }
        }
        Ok(())
    }
}

/// A number with at most one decimal.
struct N(f64);

impl fmt::Display for N {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let short = (self.0 * 10.0).round() / 10.0;
        write!(f, "{}", if short == 0.0 { 0.0 } else { short })
    }
}

// Colors

#[derive(Clone, Copy, Debug, PartialEq)]
struct Color(u32);

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06x}", self.0)
    }
}

impl Color {
    fn parts(self) -> [f64; 3] {
        [16, 8, 0].map(|shift| f64::from((self.0 >> shift) & 255))
    }

    fn mix(self, other: Color, part: f64) -> Color {
        let (a, b) = (self.parts(), other.parts());
        let one = |i: usize| (a[i] + (b[i] - a[i]) * part).round() as u32;
        Color(one(0) << 16 | one(1) << 8 | one(2))
    }
}

/// The colors of the app, for a picture that is seen without it.
struct Theme {
    dark: bool,
    page: Color,
    text: Color,
    muted: Color,
    surface: Color,
    line: Color,
}

/// Solid, paper, wash and text of the tints, in the order of `Tint::ALL`.
const TINTS_LIGHT: [[u32; 4]; 9] = [
    [0x71717a, 0xe9e9ed, 0xf5f5f7, 0x2c2c32],
    [0xd3453d, 0xfbe1de, 0xfdf2f1, 0x7a1d17],
    [0xd4611e, 0xfce4d3, 0xfef3eb, 0x76320a],
    [0xa87b0a, 0xfaedbe, 0xfdf8e6, 0x584000],
    [0x2f8f5b, 0xdaf0e1, 0xeff8f2, 0x14502c],
    [0x17857f, 0xd4efec, 0xecf8f7, 0x0b4b48],
    [0x3b74db, 0xdee9fc, 0xf0f5fe, 0x1b3f82],
    [0x7c5bd0, 0xe8e2fb, 0xf5f2fd, 0x43298a],
    [0xcb4780, 0xfae0eb, 0xfdf1f6, 0x7a1c4a],
];
const TINTS_DARK: [[u32; 4]; 9] = [
    [0xa1a1aa, 0x303036, 0x1f1f23, 0xe6e6ea],
    [0xf0776e, 0x4a2623, 0x2a1c1c, 0xffdad6],
    [0xf59354, 0x4a2e1d, 0x2a1f19, 0xffe1ce],
    [0xe0b84c, 0x423618, 0x272318, 0xfbe9b7],
    [0x6cc58a, 0x203f2c, 0x192520, 0xcff3da],
    [0x56c2b8, 0x1c3e3b, 0x172525, 0xcaf1ed],
    [0x7ca8f5, 0x24395f, 0x1a2334, 0xdae7ff],
    [0xab93f0, 0x392f60, 0x231f36, 0xe7e0ff],
    [0xef86ae, 0x4a2739, 0x2a1c24, 0xffdde9],
];

struct Tinted {
    solid: Color,
    paper: Color,
    wash: Color,
    text: Color,
}

impl Theme {
    fn new(dark: bool) -> Self {
        let [page, text, muted, surface, line] = if dark {
            [0x101012, 0xededf0, 0xa6a6af, 0x1d1d20, 0x38383e]
        } else {
            [0xf7f7f9, 0x18181b, 0x55555e, 0xffffff, 0xd6d6dc]
        }
        .map(Color);
        Self { dark, page, text, muted, surface, line }
    }

    fn tint(&self, tint: Tint) -> Tinted {
        let table = if self.dark { &TINTS_DARK } else { &TINTS_LIGHT };
        let [solid, paper, wash, text] = table[tint as usize].map(Color);
        Tinted { solid, paper, wash, text }
    }

    /// A line in the color of a tint, or `plain` without one.
    fn drawn(&self, tint: Tint, plain: Color) -> Color {
        if tint == Tint::Neutral { plain } else { self.tint(tint).solid }
    }

    /// The line around an object.
    fn stroke(&self, tint: Tint) -> Color {
        self.page.mix(self.drawn(tint, self.line), if tint == Tint::Neutral { 1.0 } else { 0.62 })
    }

    /// Words in the color of a tint, on the page or on its wash.
    fn ink(&self, tint: Tint) -> Color {
        if tint == Tint::Neutral { self.text } else { self.tint(tint).text }
    }

    fn wash(&self, tint: Tint) -> Color {
        if tint == Tint::Neutral { self.surface } else { self.tint(tint).wash }
    }

    /// The fill of the topic in the middle of a map, and of its words.
    fn root(&self, tint: Tint) -> (Color, Color) {
        let look = self.tint(tint);
        let fill = if tint == Tint::Neutral { self.text } else { look.solid.mix(look.text, 0.4) };
        (fill, self.page)
    }
}

// Drawing

struct Art {
    out: String,
    theme: Theme,
    /// The canvas position of the upper left corner. Taking it off keeps
    /// numbers short and exact far away from the origin.
    x: f64,
    y: f64,
}

#[derive(Clone, Copy)]
struct Style {
    font: f64,
    color: Color,
    bold: bool,
    align: TextAlign,
}

impl Art {
    fn add(&mut self, text: fmt::Arguments<'_>) {
        let _ = self.out.write_fmt(text);
    }

    fn at(&self, (x, y): Point) -> String {
        format!("{} {}", N(x - self.x), N(y - self.y))
    }

    /// Lines of text below `top`. `x` is their left edge, their middle or their
    /// right edge, as the style says.
    fn text(&mut self, lines: &[String], x: f64, top: f64, style: Style) {
        let Some(first) = lines.iter().position(|l| !l.trim().is_empty()) else { return };
        let (step, x) = (line_height(style.font), N(x - self.x));
        let base = top - self.y + step * (first as f64 + 0.5) + style.font * 0.35;
        let bold = if style.bold { " font-weight=\"600\"" } else { "" };
        let anchor = match style.align {
            TextAlign::Left => "",
            TextAlign::Center => " text-anchor=\"middle\"",
            TextAlign::Right => " text-anchor=\"end\"",
        };
        self.add(format_args!(
            "<text x=\"{x}\" y=\"{}\" font-size=\"{}\" fill=\"{}\"{bold}{anchor}>",
            N(base),
            N(style.font),
            style.color
        ));
        let mut skipped = 0;
        for (i, line) in lines.iter().enumerate().skip(first) {
            if line.trim().is_empty() {
                skipped += 1;
            } else if i == first {
                self.add(format_args!("<tspan>{}</tspan>", Plain(line)));
            } else {
                let down = N(step * f64::from(skipped + 1));
                self.add(format_args!("<tspan x=\"{x}\" dy=\"{down}\">{}</tspan>", Plain(line)));
                skipped = 0;
            }
        }
        self.out.push_str("</text>\n");
    }

    /// Lines below `top` in a column that starts at `x`, on the side that was chosen.
    fn column(&mut self, lines: &[String], (x, width): (f64, f64), top: f64, style: Style) {
        let x = match style.align {
            TextAlign::Left => x,
            TextAlign::Center => x + width / 2.0,
            TextAlign::Right => x + width,
        };
        self.text(lines, x, top, style);
    }

    /// Text in the middle of a box, as much as fits.
    fn centred(&mut self, text: &str, rect: Rect, width: f64, style: Style) {
        let step = line_height(style.font);
        let lines = fit(text, width, (rect.height() / step) as usize, style.font, if style.bold { BOLD } else { 1.0 });
        self.middle(&lines, rect, style);
    }

    fn middle(&mut self, lines: &[String], rect: Rect, style: Style) {
        let (x, y) = rect.center();
        let top = y - lines.len() as f64 * line_height(style.font) / 2.0;
        self.text(lines, x, top, Style { align: TextAlign::Center, ..style });
    }

    fn rect(&mut self, rect: Rect, radius: f64, fill: impl fmt::Display, stroke: Option<Color>) {
        self.add(format_args!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
            N(rect.x0 - self.x),
            N(rect.y0 - self.y),
            N(rect.width()),
            N(rect.height())
        ));
        if radius > 0.0 {
            self.add(format_args!(" rx=\"{}\"", N(radius)));
        }
        self.add(format_args!(" fill=\"{fill}\""));
        if let Some(stroke) = stroke {
            self.add(format_args!(" stroke=\"{stroke}\" stroke-width=\"1.5\""));
        }
        self.out.push_str("/>\n");
    }

    fn style(&self, font: f64, color: Color, bold: bool) -> Style {
        Style { font, color, bold, align: TextAlign::Left }
    }

    fn group(&mut self, node: &Node) {
        let Kind::Group { title } = &node.kind else { return };
        let look = self.theme.tint(node.tint);
        self.rect(node.rect(), route::corner(node), look.wash, Some(self.theme.stroke(node.tint)));
        let lines = fit(title, node.w - 14.0, 1, 12.5, BOLD);
        let Some(line) = lines.first().filter(|line| !line.is_empty()) else { return };
        // The name stands over the frame.
        let (width, y) = (text_width(line, 12.5) * BOLD + 14.0, node.y - NAME);
        self.rect(Rect::new(node.x, y, node.x + width, y + 22.0), 5.0, look.paper, None);
        self.text(&lines, node.x + 7.0, y + (22.0 - line_height(12.5)) / 2.0, self.style(12.5, look.text, true));
    }

    fn node(&mut self, node: &Node, at: (usize, TreeDirection)) {
        let (rect, radius) = (node.rect(), route::corner(node));
        let (text_color, muted) = (self.theme.text, self.theme.muted);
        let (wash, line) = (self.theme.wash(node.tint), self.theme.stroke(node.tint));
        match &node.kind {
            Kind::Card { title, text } => {
                self.rect(rect, radius, wash, Some(line));
                self.card(rect, "", title, &read_markdown(text, (node.h / 10.0) as usize + 2), node.text_align());
            }
            Kind::Link { url, title } => {
                self.rect(rect, radius, wash, Some(line));
                let (title, below) =
                    if title.trim().is_empty() { (url.as_str(), "") } else { (title.as_str(), url.as_str()) };
                self.card(rect, "", title, below, TextAlign::Left);
            }
            Kind::Item { target, title } => {
                self.rect(rect, radius, wash, Some(line));
                self.card(rect, target.kind.label(), title, "", TextAlign::Left);
            }
            Kind::Sticky { text } => {
                let look = self.theme.tint(node.tint);
                self.rect(rect, radius, look.paper, None);
                let lines = fit(text, node.w - 28.0, ((node.h - 24.0) / line_height(15.0)) as usize, 15.0, 1.0);
                let style = Style { align: node.text_align(), ..self.style(15.0, look.text, false) };
                self.column(&lines, (node.x + 14.0, node.w - 28.0), node.y + 12.0, style);
            }
            Kind::Text { text, size } => {
                let lines = fit(text, node.w, MOST_LINES, size.points(), 1.0);
                let style = self.style(size.points(), self.theme.ink(node.tint), false);
                self.column(&lines, (node.x, node.w), node.y, Style { align: node.text_align(), ..style });
            }
            Kind::Shape { shape, text, filled } => {
                let fill = if *filled { wash.to_string() } else { "none".into() };
                self.shape(*shape, rect, radius, &fill, self.theme.drawn(node.tint, self.theme.text));
                let margins = shape_margins(node.text_align());
                let lines = fit_shape(text, *shape, node.w - margins + 16.0, node.h);
                let tall = lines.len() as f64 * line_height(SHAPE_FONT);
                let width = (route::room(*shape, node.w, node.h, tall) - margins).max(8.0);
                let style = Style { align: node.text_align(), ..self.style(SHAPE_FONT, text_color, false) };
                let (x, y) = rect.center();
                self.column(&lines, (x - width / 2.0, width), y - tall / 2.0, style);
            }
            Kind::Image { file, alt } => {
                self.rect(rect, radius, wash, Some(line));
                self.picture_sign(rect);
                let name = if alt.trim().is_empty() { file } else { alt };
                let below = Rect { y0: rect.center().1 + 16.0_f64.min(rect.height() / 6.0), ..rect };
                self.centred(name, below, node.w - 24.0, self.style(13.0, muted, false));
            }
            Kind::Topic { text, .. } => self.topic(node, text, at),
            Kind::Ink { points, width } => self.drawing(node, points, *width),
            Kind::Group { .. } => {}
        }
    }

    /// A small line above, a title and text below, as much as fits.
    fn card(&mut self, rect: Rect, over: &str, title: &str, text: &str, align: TextAlign) {
        let (x, width) = (rect.x0 + 16.0, rect.width() - 32.0);
        let (mut y, bottom) = (rect.y0 + 13.0, rect.y1 - 10.0);
        let room = |y: f64, font: f64| ((bottom - y) / line_height(font)).max(0.0) as usize;
        for (text, font, bold, most) in
            [(over, 12.0, false, 1), (title, 15.0, true, 3), (text, 14.0, false, MOST_LINES)]
        {
            let most = most.min(room(y, font)).max(usize::from(y < rect.y0 + 14.0));
            if text.trim().is_empty() || most == 0 {
                continue;
            }
            let lines = fit(text.trim(), width, most, font, if bold { BOLD } else { 1.0 });
            let color = if bold { self.theme.text } else { self.theme.muted };
            self.column(&lines, (x, width), y, Style { align, ..self.style(font, color, bold) });
            y += lines.len() as f64 * line_height(font) + 4.0;
        }
    }

    fn shape(&mut self, shape: ShapeKind, rect: Rect, radius: f64, fill: &str, stroke: Color) {
        let (cx, cy) = rect.center();
        let inset = route::hexagon_inset(rect.width(), rect.height());
        let corners: Vec<Point> = match shape {
            ShapeKind::Rectangle | ShapeKind::Rounded => return self.rect(rect, radius, fill, Some(stroke)),
            ShapeKind::Ellipse => {
                let (x, y) = (N(cx - self.x), N(cy - self.y));
                let (rx, ry) = (N(rect.width() / 2.0), N(rect.height() / 2.0));
                self.add(format_args!(
                    "<ellipse cx=\"{x}\" cy=\"{y}\" rx=\"{rx}\" ry=\"{ry}\" fill=\"{fill}\" stroke=\"{stroke}\" \
                     stroke-width=\"1.5\"/>\n"
                ));
                return;
            }
            ShapeKind::Diamond => vec![(cx, rect.y0), (rect.x1, cy), (cx, rect.y1), (rect.x0, cy)],
            ShapeKind::Hexagon => vec![
                (rect.x0 + inset, rect.y0),
                (rect.x1 - inset, rect.y0),
                (rect.x1, cy),
                (rect.x1 - inset, rect.y1),
                (rect.x0 + inset, rect.y1),
                (rect.x0, cy),
            ],
        };
        let points = corners.into_iter().map(|p| self.at(p)).collect::<Vec<_>>().join("L");
        self.add(format_args!(
            "<path d=\"M{points}Z\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1.5\" stroke-linejoin=\"round\"/>\n"
        ));
    }

    /// Hills and a sun, where the picture would be.
    fn picture_sign(&mut self, rect: Rect) {
        let size = (rect.width().min(rect.height()) / 6.0).min(28.0);
        let (cx, cy) = (rect.center().0, rect.center().1 - size / 2.0);
        let hills = [(-1.0, 0.6), (-0.35, -0.3), (0.1, 0.25), (0.4, -0.1), (1.0, 0.6)];
        let points = hills.map(|(x, y)| self.at((cx + x * size, cy + y * size))).join("L");
        let (x, y, r) = (N(cx + size * 0.55 - self.x), N(cy - size * 0.6 - self.y), N(size * 0.16));
        let color = self.theme.muted;
        self.add(format_args!(
            "<path d=\"M{points}Z\" fill=\"{color}\"/><circle cx=\"{x}\" cy=\"{y}\" r=\"{r}\" fill=\"{color}\"/>\n"
        ));
    }

    fn topic(&mut self, node: &Node, text: &str, (level, direction): (usize, TreeDirection)) {
        let look = self.theme.tint(node.tint);
        let color = match level {
            0 => {
                let (fill, words) = self.theme.root(node.tint);
                self.rect(node.rect(), route::corner(node), fill, None);
                words
            }
            1 => {
                self.rect(node.rect(), route::corner(node), look.paper, None);
                look.text
            }
            _ => {
                let y =
                    if direction == TreeDirection::Down { node.y + mind::RULE } else { node.y + node.h - mind::RULE };
                let (from, to) = (self.at((node.x, y)), self.at((node.x + node.w, y)));
                self.add(format_args!("<path d=\"M{from}L{to}\" stroke=\"{}\" stroke-width=\"2\"/>\n", look.solid));
                self.theme.text
            }
        };
        let (across, _) = mind::topic_padding(level);
        let style = self.style(mind::topic_font(level), color, level < 2);
        self.centred(text, node.rect(), node.w - 2.0 * across + 1.0, style);
    }

    fn drawing(&mut self, node: &Node, points: &[[f32; 2]], width: f32) {
        let mut path = String::new();
        let mut last = String::new();
        for point in points {
            let at = self.at(ink_point(node, point));
            if at != last {
                path.push(if last.is_empty() { 'M' } else { 'L' });
                path.push_str(&at);
                last = at;
            }
        }
        if !path.contains('L') {
            path.push_str("h.01");
        }
        let (color, width) = (self.theme.drawn(node.tint, self.theme.text), N(ink_width(width)));
        self.add(format_args!(
            "<path d=\"{path}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{width}\" stroke-linecap=\"round\" \
             stroke-linejoin=\"round\"/>\n"
        ));
    }

    fn line(&self, path: &Path) -> String {
        let points: Vec<String> = path.points().iter().map(|p| self.at(*p)).collect();
        match &points[..] {
            [a, b, c, d] if path.is_curved() => format!("M{a}C{b} {c} {d}"),
            all => format!("M{}", all.join("L")),
        }
    }

    fn branch(&mut self, parent: &Node, child: &Node, level: usize, direction: TreeDirection) {
        let line = self.line(&mind::branch(parent.rect(), child.rect(), level, direction));
        let color = self.theme.tint(child.tint).solid;
        let width = if level == 1 { "3.5" } else { "2.5" };
        self.add(format_args!("<path d=\"{line}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{width}\"/>\n"));
    }

    fn connector(&mut self, edge: &Edge, path: &Path) {
        let color = self.theme.drawn(edge.tint, self.theme.muted);
        let line = self.line(path);
        let dashes = if edge.dashed { " stroke-dasharray=\"7 5\"" } else { "" };
        self.add(format_args!("<path d=\"{line}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\"{dashes}/>\n"));
        for (head, tip, direction) in
            [(edge.start, path.start(), path.start_direction()), (edge.end, path.end(), path.end_direction())]
        {
            match head {
                Head::None => {}
                Head::Arrow => {
                    let points = route::arrow_head(tip, direction, HEAD).map(|p| self.at(p)).join("L");
                    self.add(format_args!(
                        "<path d=\"M{points}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\" \
                         stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n"
                    ));
                }
                Head::Dot => {
                    let (x, y) = (N(tip.0 - self.x), N(tip.1 - self.y));
                    self.add(format_args!("<circle cx=\"{x}\" cy=\"{y}\" r=\"4\" fill=\"{color}\"/>\n"));
                }
            }
        }
        if let Some(label) = label_box(edge, path) {
            self.rect(label, 4.0, self.theme.page, None);
            let style = Style { align: TextAlign::Center, ..self.style(LABEL_FONT, self.theme.text, false) };
            self.text(&label_lines(edge), label.center().0, label.y0 + 2.0, style);
        }
    }

    /// How many topics a closed branch hides.
    fn closed_badge(
        &mut self,
        board: &Board,
        node: &Node,
        children: &HashMap<Id, Vec<Id>>,
        direction: Option<TreeDirection>,
    ) {
        let mut open: Vec<&Id> = children.get(&node.id).into_iter().flatten().collect();
        let mut count = 0;
        while let Some(id) = open.pop() {
            count += 1;
            open.extend(children.get(id).into_iter().flatten());
        }
        let parent = node.topic_parent().and_then(|p| board.node(p));
        let to_left = parent.is_some_and(|p| p.center().0 > node.center().0);
        let (x, y) = match direction {
            Some(TreeDirection::Down) => (node.center().0, node.y + node.h + 14.0),
            _ if to_left => (node.x - 14.0, node.center().1),
            _ => (node.x + node.w + 14.0, node.center().1),
        };
        if count > 0 {
            let (cx, cy, fill, line) = (N(x - self.x), N(y - self.y), self.theme.surface, self.theme.stroke(node.tint));
            self.add(format_args!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"10\" fill=\"{fill}\" stroke=\"{line}\"/>\n"));
            let style = Style { align: TextAlign::Center, ..self.style(10.0, self.theme.muted, false) };
            self.text(&[count.to_string()], x, y - line_height(10.0) / 2.0, style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{End, Info, Route, TextSize, TreeLayout};
    use super::*;
    use crate::{Actor, Ref, RefKind};

    const LIGHT: Options<'_> = Options { dark: false, only: None, max_side: 4_096.0 };

    fn board(fill: impl FnOnce(&mut super::super::Draft<'_>)) -> Board {
        let mut board = Board::new(Info::new("Plan & \"more\""));
        let mut draft = board.edit(Actor::Human, "Test");
        fill(&mut draft);
        draft.commit().unwrap();
        board
    }

    fn one(kind: Kind, w: f64, h: f64) -> Board {
        board(|d| drop(d.put(Node::new(kind, 0.0, 0.0).sized(w, h))))
    }

    /// Checks that tags nest, attributes are quoted and only known entities
    /// appear. Returns the names of all elements and the text between them.
    fn parse(svg: &str) -> (Vec<String>, Vec<String>) {
        let (mut open, mut names, mut texts) = (Vec::new(), Vec::new(), Vec::new());
        let mut rest = svg;
        while let Some(at) = rest.find('<') {
            let (text, tag) = rest.split_at(at);
            let end = tag.find('>').expect("every tag ends");
            let tag_text = &tag[1..end];
            assert!(!tag_text.contains('<'), "{tag_text}");
            assert!(!text.contains('>'));
            texts.push(unescape(text));
            rest = &tag[end + 1..];
            if let Some(name) = tag_text.strip_prefix('/') {
                assert_eq!(open.pop().as_deref(), Some(name));
                continue;
            }
            let body = tag_text.trim_end_matches('/');
            let name = body.split(' ').next().unwrap().to_string();
            let parts: Vec<&str> = body[name.len()..].split('"').collect();
            assert_eq!(parts.len() % 2, 1, "quotes come in pairs: {body}");
            for pair in parts.chunks_exact(2) {
                assert!(pair[0].starts_with(' ') && pair[0].ends_with('='), "{body}");
                unescape(pair[1]);
            }
            names.push(name.clone());
            if !tag_text.ends_with('/') {
                open.push(name);
            }
        }
        assert!(open.is_empty() && rest.trim().is_empty());
        texts.retain(|t| !t.trim().is_empty());
        (names, texts)
    }

    fn unescape(text: &str) -> String {
        assert!(text.chars().all(|c| c == '\n' || !c.is_control()));
        for part in text.split('&').skip(1) {
            assert!(["amp;", "lt;", "gt;", "quot;", "#39;"].iter().any(|e| part.starts_with(e)), "{text}");
        }
        text.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&amp;", "&")
    }

    fn numbers(svg: &str, name: &str) -> Vec<f64> {
        let key = format!(" {name}=\"");
        svg.split(&key).skip(1).filter_map(|p| p.split('"').next()?.parse().ok()).collect()
    }

    fn all_kinds(text: &str) -> Vec<Kind> {
        let text = text.to_string();
        let target = Ref::new(RefKind::Task, Id::new("t"));
        let mut out = vec![
            Kind::Card { title: text.clone(), text: text.clone() },
            Kind::Sticky { text: text.clone() },
            Kind::Image { file: "a'b.png".into(), alt: text.clone() },
            Kind::Link { url: "https://example.org/?a=1&b=\"2\"".into(), title: text.clone() },
            Kind::Item { target, title: text.clone() },
            Kind::Group { title: text.clone() },
            Kind::Ink { points: vec![[0.0, 0.0], [0.5, 1.0], [1.0, 0.0]], width: 3.0 },
            Kind::Topic {
                text: text.clone(),
                parent: None,
                order: 0.0,
                collapsed: false,
                left: false,
                layout: Some(TreeLayout::default()),
            },
        ];
        out.extend(TextSize::ALL.map(|size| Kind::Text { text: text.clone(), size }));
        out.extend(ShapeKind::ALL.map(|shape| Kind::Shape { shape, text: text.clone(), filled: true }));
        out
    }

    #[test]
    fn any_text_gives_valid_xml_that_runs_and_loads_nothing() {
        let nasty = "</text><script>alert('1')</script> \" & &amp; ]]> \u{0}\u{8}\u{b}\u{1f}\u{fffe}\u{85}\tz<image href=\"//x\"/>";
        let board = board(|d| {
            let ids: Vec<Id> = all_kinds(nasty)
                .into_iter()
                .enumerate()
                .map(|(i, kind)| d.put(Node::new(kind, i as f64 * 700.0, 0.0).sized(600.0, 400.0)))
                .collect();
            for (pair, tint) in ids.windows(2).zip(Tint::ALL.into_iter().cycle()) {
                let mut edge = Edge::new(End::on(pair[0].clone()), End::on(pair[1].clone()));
                (edge.label, edge.tint, edge.start) = (nasty.into(), tint, Head::Dot);
                d.put_edge(edge);
            }
        });
        for dark in [false, true] {
            let svg = draw(&board, &Options { dark, ..LIGHT });
            let (names, texts) = parse(&svg);
            let allowed = ["svg", "title", "rect", "text", "tspan", "path", "circle", "ellipse"];
            assert!(names.iter().all(|n| allowed.contains(&n.as_str())), "{names:?}");
            assert!(texts.iter().any(|t| t.contains("<script>")), "the text itself is shown");
            for word in ["href", "url(", "style", " on", "@import", "data:"] {
                let outside: String = svg.split('<').map(|t| t.split('>').next().unwrap()).collect();
                assert!(!outside.contains(word), "{word}");
            }
            assert_eq!(svg.matches("http").count(), svg.matches("http://www.w3.org/2000/svg").count() + 1);
            assert_eq!(svg, draw(&board, &Options { dark, ..LIGHT }), "the same canvas gives the same picture");
        }
    }

    #[test]
    fn an_empty_canvas_is_an_empty_page() {
        let empty = board(|_| {});
        let svg = draw(&empty, &LIGHT);
        assert_eq!(parse(&svg), (vec!["svg".into(), "title".into(), "rect".into()], vec!["Plan & \"more\"".into()]));
        assert_eq!((numbers(&svg, "width")[0], numbers(&svg, "height")[0]), (400.0, 300.0));
        for max_side in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            parse(&draw(&empty, &Options { max_side, ..LIGHT }));
        }
    }

    #[test]
    fn long_text_is_wrapped_into_lines() {
        let words = "Some words that need more than one line";
        let svg = draw(&one(Kind::Sticky { text: words.into() }, 176.0, 176.0), &LIGHT);
        let (names, texts) = parse(&svg);
        assert!(names.iter().filter(|n| *n == "tspan").count() > 1);
        assert_eq!(texts[1..].join(" "), words);
    }

    #[test]
    fn text_stays_inside_its_box() {
        let long = "Many words and averyveryverylongwordwithoutanyspaces 四个汉字四个汉字 \n\n- list\n".repeat(30);
        for (w, h) in [(40.0, 20.0), (120.0, 60.0), (300.0, 200.0), (900.0, 90.0)] {
            for kind in all_kinds(&long).into_iter().filter(|k| !matches!(k, Kind::Text { .. })) {
                let name = kind.name();
                let svg = draw(&one(kind, w, h), &LIGHT);
                parse(&svg);
                for block in svg.split("<text ").skip(1) {
                    let block = block.split("</text>").next().unwrap();
                    let block = format!(" {block}");
                    let first = numbers(&block, "y")[0];
                    let last = first + numbers(&block, "dy").iter().sum::<f64>();
                    let bottom = MARGIN + h + if h < 30.0 { 10.0 } else { 0.0 };
                    assert!(first > MARGIN && last <= bottom, "{name} {w}x{h}: {first} to {last}");
                }
            }
        }
    }

    #[test]
    fn topics_and_shapes_show_their_whole_text() {
        let words = [
            "Research",
            "Sync",
            "Review",
            "WWW",
            "MMMM mmmm",
            "Launch it now",
            "四个汉字",
            "a b c d e f g",
            "Compare what others do and write down what we like",
        ];
        for text in words {
            for level in 0..4 {
                let (w, h) = mind::topic_size(text, level);
                let width = w - 2.0 * mind::topic_padding(level).0 + 1.0;
                let font = mind::topic_font(level);
                let bold = if level < 2 { BOLD } else { 1.0 };
                let lines = fit(text, width, (h / line_height(font)) as usize, font, bold);
                assert_eq!(lines.join(" "), text, "at level {level}");
            }
        }
        for shape in ShapeKind::ALL {
            assert_eq!(fit_shape("Is it useful?", shape, 160.0, 100.0), ["Is it useful?"], "{shape:?}");
            let lines = fit_shape("Does everybody agree with it?", shape, 220.0, 140.0);
            assert_eq!(lines.join(" "), "Does everybody agree with it?", "{shape:?}");
        }
    }

    #[test]
    fn a_text_longer_than_its_box_makes_the_picture_larger() {
        let text = Kind::Text { text: "line\n".repeat(20) + "end", size: TextSize::Medium };
        let svg = draw(&one(text, 100.0, 20.0), &LIGHT);
        assert!(numbers(&svg, "height")[0] >= 21.0 * line_height(18.0));
        assert_eq!(parse(&svg).1.last().unwrap(), "end");
    }

    #[test]
    fn a_drawing_that_leaves_its_box_is_not_cut_off() {
        let kind = Kind::Ink { points: vec![[-0.5, 0.0], [1.5, 1.0]], width: 20.0 };
        let svg = draw(&one(kind, 1_000.0, 100.0), &LIGHT);
        assert_eq!(numbers(&svg, "width")[0], 2_020.0 + 2.0 * MARGIN);
        let left = MARGIN + 10.0;
        assert!(svg.contains(&format!("d=\"M{left} {left}L{} {}\"", left + 2_000.0, left + 100.0)), "{svg}");
    }

    #[test]
    fn large_pictures_are_scaled_and_far_ones_keep_exact_numbers() {
        let far = board(|d| {
            d.put(Node::new(Kind::Sticky { text: "a".into() }, 9.0e8, -9.0e8).sized(100.0, 100.0));
            d.put(Node::new(Kind::Sticky { text: "b".into() }, 9.0e8 + 9_900.0, -9.0e8).sized(100.0, 100.0));
        });
        let svg = draw(&far, &Options { max_side: 1_000.0, ..LIGHT });
        assert_eq!(numbers(&svg, "width")[0], 1_000.0);
        assert!(svg.contains("viewBox=\"0 0 10064 164\""));
        assert!(svg.contains("<rect x=\"9932\" y=\"32\" width=\"100\" height=\"100\""));
    }

    #[test]
    fn texts_stand_on_the_side_that_was_chosen() {
        let draw = |kind: &Kind, align: Option<TextAlign>| {
            let board = board(|d| {
                let id = d.put(Node::new(kind.clone(), 0.0, 0.0).sized(200.0, 100.0));
                d.update(&id, |n| n.align = align);
            });
            draw(&board, &Options { dark: false, only: None, max_side: 4_000.0 })
        };
        let card = Kind::Card { title: "Head".into(), text: "Words".into() };
        let sticky = Kind::Sticky { text: "Words".into() };
        let shape = Kind::Shape { shape: ShapeKind::Rounded, text: "Words".into(), filled: true };
        let text = Kind::Text { text: "Words".into(), size: TextSize::Small };
        for (kind, usual, inset) in [
            (card, TextAlign::Left, 16.0),
            (sticky, TextAlign::Left, 14.0),
            (shape, TextAlign::Center, 16.0),
            (text, TextAlign::Left, 0.0),
        ] {
            assert_eq!(draw(&kind, None), draw(&kind, Some(usual)), "{}", kind.name());
            let places = TextAlign::ALL.map(|align| {
                let picture = draw(&kind, Some(align));
                let anchor = [r#"text-anchor="middle""#, r#"text-anchor="end""#].map(|a| picture.contains(a));
                let x = numbers(&picture[picture.find("<text").unwrap()..], "x").first().copied().unwrap();
                (anchor, x)
            });
            assert_eq!(places.map(|p| p.0), [[false, false], [true, false], [false, true]], "{}", kind.name());
            let [left, middle, right] = places.map(|p| p.1);
            assert!((right - left - (200.0 - 2.0 * inset)).abs() < 20.0, "{}: {left} to {right}", kind.name());
            assert!((middle - (left + right) / 2.0).abs() < 0.2, "{}: {left} {middle} {right}", kind.name());
        }
    }

    #[test]
    fn only_shows_what_was_asked_for() {
        let mut ids = Vec::new();
        let board = board(|d| {
            let put = |d: &mut super::super::Draft<'_>, t: &str, x: f64| {
                d.put(Node::new(Kind::Sticky { text: t.into() }, x, 0.0))
            };
            let [a, b, c] = [("one", 0.0), ("two", 300.0), ("three", 600.0)].map(|(t, x)| put(d, t, x));
            let group = super::super::layout::group(d, &[a.clone(), b.clone()], "Both").unwrap();
            for (from, to, label) in [(&a, &b, "inside"), (&b, &c, "leaves")] {
                let mut edge = Edge::new(End::on(from.clone()), End::on(to.clone()));
                edge.label = label.into();
                d.put_edge(edge);
            }
            let mut free = Edge::new(End::Point { x: 0.0, y: 900.0 }, End::Point { x: 90.0, y: 900.0 });
            free.label = "free".into();
            d.put_edge(free);
            ids = vec![group, c, Id::new("k")];
        });
        let texts = |only: Option<&[Id]>| parse(&draw(&board, &Options { only, ..LIGHT })).1[1..].to_vec();
        assert_eq!(texts(Some(&ids[..1])), ["Both", "inside", "one", "two"]);
        assert_eq!(texts(Some(&ids[1..])), ["three"]);
        assert_eq!(texts(Some(&[])).len(), 0);
        let mut all = texts(None);
        all.sort();
        assert_eq!(all, ["Both", "free", "inside", "leaves", "one", "three", "two"]);
    }

    #[test]
    fn groups_lie_behind_and_closed_branches_show_a_number() {
        let mut inner = None;
        let board = board(|d| {
            let root = mind::from_outline(d, "# Map\n- Open\n- Closed\n  - x\n    - y\n  - z", 0.0, 0.0).unwrap();
            let closed = mind::with_branch(d, &root).into_iter().find(|t| d.node(t).unwrap().title() == "Closed");
            mind::toggle(d, &closed.unwrap());
            inner = super::super::layout::group(d, &[root], "Group");
            d.update(inner.as_ref().unwrap(), |n| n.z = 1e6);
        });
        let svg = draw(&board, &LIGHT);
        let (names, texts) = parse(&svg);
        assert_eq!(texts[1], "Group", "it comes first even when its number is high");
        assert!(texts.contains(&"3".to_string()) && !texts.contains(&"x".to_string()));
        assert_eq!(names.iter().filter(|n| *n == "path").count(), 2, "one branch for each topic in sight");
    }

    #[test]
    fn connectors_stop_at_the_border_and_have_heads() {
        let draw_with = |change: fn(&mut Edge)| {
            let board = board(|d| {
                let put = |d: &mut super::super::Draft<'_>, x: f64| {
                    d.put(Node::new(Kind::Sticky { text: String::new() }, x, 0.0).sized(100.0, 100.0))
                };
                let (a, b) = (put(d, 0.0), put(d, 300.0));
                let mut edge = Edge::new(End::on(a), End::on(b));
                edge.route = Route::Straight;
                change(&mut edge);
                d.put_edge(edge);
            });
            draw(&board, &LIGHT)
        };
        let plain = draw_with(|_| {});
        assert!(plain.contains("<path d=\"M132 82L332 82\""), "{plain}");
        assert_eq!(plain.matches("<path").count(), 2);
        assert_eq!(draw_with(|e| e.end = Head::None).matches("<path").count(), 1);
        assert!(
            draw_with(|e| (e.start, e.dashed) = (Head::Dot, true)).contains("<circle cx=\"132\" cy=\"82\" r=\"4\"")
        );
        assert!(draw_with(|e| e.dashed = true).contains("stroke-dasharray"));
        assert!(draw_with(|e| e.route = Route::Curve).contains("M132 82C"));
    }

    impl Color {
        fn brightness(self) -> f64 {
            let linear = self.parts().map(|v| {
                let v = v / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            });
            linear[0] * 0.2126 + linear[1] * 0.7152 + linear[2] * 0.0722
        }

        fn contrast(self, other: Color) -> f64 {
            let (a, b) = (self.brightness(), other.brightness());
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }
    }

    #[test]
    fn colors_can_be_read_in_light_and_dark() {
        for dark in [false, true] {
            let theme = Theme::new(dark);
            for tint in Tint::ALL {
                let look = theme.tint(tint);
                assert!(look.text.contrast(look.paper) >= 6.7, "{tint:?} {dark}");
                for area in [theme.wash(tint), theme.page] {
                    assert!(theme.text.contrast(area) >= 7.0, "{tint:?} {dark}");
                    assert!(theme.muted.contrast(area) >= 4.5, "{tint:?} {dark}");
                    assert!(theme.ink(tint).contrast(area) >= 7.0, "{tint:?} {dark}");
                }
                let (fill, words) = theme.root(tint);
                assert!(words.contrast(fill) >= 4.5, "{tint:?} {dark}");
            }
        }
    }

    #[test]
    fn wrapping_breaks_at_spaces_then_anywhere() {
        let lines = |text: &str, width: f64, most: usize| {
            let (lines, cut) = wrap(text, width, most, |c| if is_joined(c) { 0.0 } else { 1.0 });
            (lines.into_iter().map(str::to_string).collect::<Vec<_>>(), cut)
        };
        assert_eq!(lines("one two three", 7.0, 9).0, ["one two", "three"]);
        assert_eq!(lines("one two three", 7.0, 1), (vec!["one two".into()], true));
        assert_eq!(lines("abcdefgh ij", 3.0, 9).0, ["abc", "def", "gh", "ij"]);
        assert_eq!(lines("a\n\n  b  \r\nc", 9.0, 9).0, ["a", "", "  b", "c"]);
        assert_eq!(lines("", 9.0, 9).0, [""]);
        assert_eq!(lines("四个汉字", 2.0, 9).0, ["四个", "汉字"]);
        assert_eq!(lines("e\u{301}e\u{301}e\u{301}", 2.0, 9).0, ["e\u{301}e\u{301}", "e\u{301}"]);
        assert_eq!(lines("abc", 0.0, 9).0, ["a", "b", "c"], "one letter always fits");
        assert_eq!(lines("a      b", 3.0, 9).0, ["a", "b"]);
    }
}
