use core_model::tasks::is_tag;
use std::ops::Range;

/// What a line is, apart from the words in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Heading(u8),
    Bullet,
    /// The place in its list, counted from the number of the first item.
    Number(u32),
    Todo(bool),
    Rule,
    /// The line that opens or closes a block of code.
    Fence,
    Code,
    Row,
    /// The line of dashes under the head of a table.
    RowRule,
    /// Nothing but one image.
    Image,
}

impl Kind {
    pub fn is_list(self) -> bool {
        matches!(self, Self::Bullet | Self::Number(_) | Self::Todo(_))
    }

    pub fn is_code(self) -> bool {
        matches!(self, Self::Fence | Self::Code)
    }
}

/// How one line is built. Offsets count from its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// Where the words start, after the indent and the marks.
    pub prefix: usize,
    /// Where the marks of quotes end.
    pub quote_end: usize,
    /// How many quotes the line is in.
    pub quotes: u8,
    /// How many list items the line is in, without itself.
    pub level: u8,
    /// The column of the list mark, or of the words when there is none.
    pub column: usize,
    /// The character between the brackets of a to-do.
    pub mark: usize,
}

const DEPTH: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Fence {
    sign: u8,
    len: usize,
    quotes: u8,
}

/// What a line has to know about the lines above it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    fence: Option<Fence>,
    quotes: u8,
    depth: usize,
    /// The column where the words of each open list item start.
    columns: [usize; DEPTH],
    numbers: [u32; DEPTH + 1],
}

impl State {
    pub fn in_code(&self) -> bool {
        self.fence.is_some()
    }

    /// Closes the list items that a line at `column` is not in.
    fn close(&mut self, column: usize) {
        while self.depth > 0 && self.columns[self.depth - 1] > column {
            self.depth -= 1;
            self.numbers[self.depth + 1] = 0;
        }
    }

    fn open(&mut self, column: usize) {
        if self.depth < DEPTH {
            self.columns[self.depth] = column;
            self.depth += 1;
            self.numbers[self.depth] = 0;
        }
    }

    /// The column where the words of the innermost open item start.
    pub fn column(&self) -> usize {
        self.depth.checked_sub(1).map_or(0, |last| self.columns[last])
    }
}

/// The bytes and columns of the spaces that a text starts with.
pub fn indent(text: &str, from: usize) -> (usize, usize) {
    let mut column = from;
    for (i, b) in text.bytes().enumerate() {
        match b {
            b' ' => column += 1,
            b'\t' => column += 4 - column % 4,
            _ => return (i, column - from),
        }
    }
    (text.len(), column - from)
}

/// The bytes that `columns` columns of spaces take, as far as there are any.
pub fn bytes_of_columns(text: &str, columns: usize) -> usize {
    let mut column = 0;
    for (i, b) in text.bytes().enumerate() {
        if column >= columns {
            return i;
        }
        match b {
            b' ' => column += 1,
            b'\t' => column += 4 - column % 4,
            _ => return i,
        }
    }
    text.len()
}

pub fn quote_marks(text: &str, most: u8) -> (usize, u8) {
    let (mut end, mut count) = (0, 0);
    while count < most {
        let (spaces, columns) = indent(&text[end..], 0);
        if columns > 3 || !text[end + spaces..].starts_with('>') {
            break;
        }
        end += spaces + 1;
        end += usize::from(text[end..].starts_with(' '));
        count += 1;
    }
    (end, count)
}

fn fence_mark(text: &str) -> Option<(u8, usize)> {
    let sign = text.bytes().next().filter(|b| matches!(b, b'`' | b'~'))?;
    let len = text.bytes().take_while(|b| *b == sign).count();
    (len >= 3 && !(sign == b'`' && text[len..].contains('`'))).then_some((sign, len))
}

fn is_rule(text: &str) -> bool {
    let sign = text.bytes().next().unwrap_or(0);
    matches!(sign, b'-' | b'*' | b'_')
        && text.bytes().all(|b| b == sign || b == b' ' || b == b'\t')
        && text.bytes().filter(|b| *b == sign).count() >= 3
}

fn heading(text: &str) -> Option<u8> {
    let level = text.bytes().take_while(|b| *b == b'#').count();
    let spaced = text[level..].starts_with([' ', '\t']);
    ((1..=6).contains(&level) && spaced).then_some(level as u8)
}

fn row(text: &str) -> Option<Kind> {
    let text = text.trim_end();
    if !text.starts_with('|') || text[1..].matches('|').count() == 0 {
        return None;
    }
    let dashes = text.contains('-') && text.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '));
    Some(if dashes { Kind::RowRule } else { Kind::Row })
}

/// The length of a list mark, without the space after it, and its number.
fn list_mark(text: &str) -> Option<(usize, Option<u32>)> {
    let spaced = |len: usize| text[len..].starts_with([' ', '\t']);
    if text.starts_with(['-', '*', '+']) {
        return spaced(1).then_some((1, None));
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let number = text[..digits].parse().ok().filter(|_| digits <= 9)?;
    (text[digits..].starts_with(['.', ')']) && spaced(digits + 1)).then_some((digits + 1, Some(number)))
}

/// Reads one line and what the next one has to know.
pub fn read(text: &str, before: State) -> (Line, State) {
    let mut state = before;
    if let Some(fence) = state.fence {
        let (at, quotes) = quote_marks(text, fence.quotes);
        if quotes == fence.quotes {
            let rest = text[at..].trim();
            let ends = fence_mark(rest).is_some_and(|(sign, len)| sign == fence.sign && len >= fence.len)
                && rest.bytes().all(|b| b == fence.sign);
            if ends {
                state.fence = None;
            }
            let inside = at + bytes_of_columns(&text[at..], state.column());
            let kind = if ends { Kind::Fence } else { Kind::Code };
            let (level, column) = (state.depth as u8, state.column());
            return (Line { kind, prefix: inside, quote_end: at, quotes, level, column, mark: 0 }, state);
        }
        state = State::default();
    }
    let (quote_end, quotes) = quote_marks(text, u8::MAX);
    if quotes != state.quotes {
        state = State { quotes, ..State::default() };
    }
    let words = &text[quote_end..];
    let (spaces, column) = indent(words, 0);
    let rest = &words[spaces..];
    let mut line =
        Line { kind: Kind::Text, prefix: quote_end, quote_end, quotes, level: state.depth as u8, column, mark: 0 };
    if rest.is_empty() {
        return (line, state);
    }
    state.close(column);
    line.level = state.depth as u8;
    let number = std::mem::take(&mut state.numbers[state.depth]);
    if column - state.column() > 3 {
        line.prefix = quote_end + bytes_of_columns(words, state.column());
        return (line, state);
    }
    line.prefix = quote_end + if state.depth > 0 { spaces } else { 0 };
    if let Some((sign, len)) = fence_mark(rest) {
        state.fence = Some(Fence { sign, len, quotes });
        line.kind = Kind::Fence;
    } else if is_rule(rest) {
        line.kind = Kind::Rule;
    } else if let Some(level) = heading(rest) {
        line.kind = Kind::Heading(level);
        line.prefix = quote_end + spaces + level as usize + 1;
    } else if let Some((mark, written)) = list_mark(rest) {
        let (gap, wide) = indent(&rest[mark..], column + mark);
        let gap = if gap == rest.len() - mark || wide > 4 { (1, 1) } else { (gap, wide) };
        line.prefix = quote_end + spaces + mark + gap.0;
        let depth = state.depth;
        line.kind = match written {
            None => Kind::Bullet,
            Some(first) => {
                let next = if number == 0 { first } else { number };
                state.numbers[depth] = next.saturating_add(1);
                Kind::Number(next)
            }
        };
        state.open(column + mark + gap.1);
        if let Some(todo) = core_model::markdown::todo_line(rest, 0) {
            line.kind = Kind::Todo(todo.done);
            line.mark = quote_end + spaces + todo.mark;
            line.prefix = line.mark + 2;
            line.prefix += usize::from(text[line.prefix..].starts_with(' '));
        }
    } else if let Some(kind) = row(rest) {
        line.kind = kind;
    } else if is_image(rest.trim_end()) {
        line.kind = Kind::Image;
    }
    (line, state)
}

fn is_image(text: &str) -> bool {
    text.starts_with("![") && link(text, 1, 0).is_some_and(|mark| mark.whole.end == text.len())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Strong,
    Emphasis,
    Strike,
    Code,
    Link,
    /// A `[[title]]`.
    Page,
    Image,
    Url,
    Tag,
    /// A sign with a backslash before it.
    Plain,
}

/// A part of a line that looks different. What is in `whole` but not in
/// `inner` are the signs that make it so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub look: Look,
    pub whole: Range<usize>,
    pub inner: Range<usize>,
    /// The address or the title that a link goes to.
    pub to: Range<usize>,
}

impl Mark {
    fn new(look: Look, whole: Range<usize>, inner: Range<usize>) -> Self {
        Self { look, whole, to: inner.clone(), inner }
    }

    pub fn is_link(&self) -> bool {
        matches!(self.look, Look::Link | Look::Page | Look::Url | Look::Image)
    }
}

/// A run of `*`, `_` or `~` that may start or end something.
struct Signs {
    sign: u8,
    at: usize,
    len: usize,
    length: usize,
    opens: bool,
    closes: bool,
}

/// Finds everything that looks different in one line, in order.
pub fn marks(text: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    scan(text, 0..text.len(), &mut out);
    out.sort_by_key(|m| (m.whole.start, usize::MAX - m.whole.end));
    out
}

fn scan(text: &str, range: Range<usize>, out: &mut Vec<Mark>) {
    let bytes = text.as_bytes();
    let mut signs: Vec<Signs> = Vec::new();
    let mut at = range.start;
    while at < range.end {
        let next = match bytes[at] {
            b'\\' if bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) => {
                out.push(Mark::new(Look::Plain, at..at + 2, at + 1..at + 2));
                Some(at + 2)
            }
            b'`' => Some(code(text, at, range.end, out)),
            b'!' if bytes.get(at + 1) == Some(&b'[') => link(&text[..range.end], at + 1, at).map(|mark| {
                let end = mark.whole.end;
                out.push(mark);
                end
            }),
            b'[' => bracket(&text[..range.end], at, out),
            b'<' => angle(&text[..range.end], at, out),
            b'#' => tag(&text[range.start..range.end], at - range.start).map(|len| {
                out.push(Mark::new(Look::Tag, at..at + 1 + len, at..at + 1 + len));
                at + 1 + len
            }),
            b'h' => url(&text[range.start..range.end], at - range.start).map(|len| {
                out.push(Mark::new(Look::Url, at..at + len, at..at + len));
                at + len
            }),
            sign @ (b'*' | b'_' | b'~') => {
                let run = run_of(text, at, range.end, sign);
                signs.extend(run);
                Some(at + bytes[at..range.end].iter().take_while(|b| **b == sign).count())
            }
            _ => None,
        };
        at = next.unwrap_or(at + 1);
    }
    pair(&mut signs, out);
}

fn run_of(text: &str, at: usize, end: usize, sign: u8) -> Option<Signs> {
    let len = text.as_bytes()[at..end].iter().take_while(|b| **b == sign).count();
    if sign == b'~' && len != 2 {
        return None;
    }
    let before = text[..at].chars().next_back().unwrap_or(' ');
    let after = text[at + len..].chars().next().unwrap_or(' ');
    let is_sign = |c: char| !c.is_alphanumeric() && !c.is_whitespace() && (c.is_ascii() || is_punctuation(c));
    let left = !after.is_whitespace() && (!is_sign(after) || before.is_whitespace() || is_sign(before));
    let right = !before.is_whitespace() && (!is_sign(before) || after.is_whitespace() || is_sign(after));
    let (opens, closes) = match sign {
        b'_' => (left && (!right || is_sign(before)), right && (!left || is_sign(after))),
        _ => (left, right),
    };
    Some(Signs { sign, at, len, length: len, opens, closes })
}

fn is_punctuation(c: char) -> bool {
    matches!(c, '\u{a1}'..='\u{bf}' | '\u{2010}'..='\u{205e}' | '\u{3001}'..='\u{3030}' | '\u{ff01}'..='\u{ff0f}')
}

/// Pairs the runs the way CommonMark does.
fn pair(signs: &mut [Signs], out: &mut Vec<Mark>) {
    let mut floor = [0usize; 18];
    let mut open: Vec<usize> = Vec::new();
    for closer in 0..signs.len() {
        while signs[closer].closes && signs[closer].len > 0 {
            let (sign, opens, length) = (signs[closer].sign, signs[closer].opens, signs[closer].length);
            let which = match sign {
                b'*' => 0,
                b'_' => 1,
                _ => 2,
            };
            let key = which * 6 + usize::from(opens) * 3 + length % 3;
            let found = open.iter().rposition(|&i| {
                let opener = &signs[i];
                let odd = (opener.closes || opens) && (opener.length + length).is_multiple_of(3);
                i >= floor[key]
                    && opener.sign == sign
                    && (!odd || (opener.length.is_multiple_of(3) && length.is_multiple_of(3)) || sign == b'~')
            });
            let Some(place) = found else {
                floor[key] = closer;
                break;
            };
            let opener = open[place];
            open.truncate(place + 1);
            let len = if signs[opener].len >= 2 && signs[closer].len >= 2 { 2 } else { 1 };
            let look = match (sign, len) {
                (b'~', _) => Look::Strike,
                (_, 2) => Look::Strong,
                _ => Look::Emphasis,
            };
            let start = signs[opener].at + signs[opener].len - len;
            let end = signs[closer].at;
            out.push(Mark::new(look, start..end + len, start + len..end));
            signs[opener].len -= len;
            signs[closer].len -= len;
            signs[closer].at += len;
            if signs[opener].len == 0 {
                open.pop();
            }
        }
        if signs[closer].opens && signs[closer].len > 0 {
            open.push(closer);
        }
    }
}

fn code(text: &str, at: usize, end: usize, out: &mut Vec<Mark>) -> usize {
    let bytes = &text.as_bytes()[..end];
    let len = bytes[at..].iter().take_while(|b| **b == b'`').count();
    let mut next = at + len;
    while let Some(found) = bytes[next..].iter().position(|b| *b == b'`') {
        let start = next + found;
        let run = bytes[start..].iter().take_while(|b| **b == b'`').count();
        if run == len {
            out.push(Mark::new(Look::Code, at..start + len, at + len..start));
            return start + len;
        }
        next = start + run;
    }
    at + len
}

/// A link that starts at `at`, either `[[page]]` or `[words](address)`.
fn bracket(text: &str, at: usize, out: &mut Vec<Mark>) -> Option<usize> {
    if text[at..].starts_with("[[") {
        let inner = at + 2;
        let len = text[inner..].find("]]")?;
        let words = &text[inner..inner + len];
        let title = words.split(['|', '#']).next().unwrap_or("");
        if words.contains("[[") || title.trim().is_empty() {
            return None;
        }
        let shown = words.find('|').map_or(inner, |bar| inner + bar + 1);
        let mut mark = Mark::new(Look::Page, at..inner + len + 2, shown..inner + len);
        // In a table the bar is written as `\|`.
        let to = words.split('|').next().unwrap_or("");
        mark.to = inner..inner + to.strip_suffix('\\').unwrap_or(to).len();
        let end = mark.whole.end;
        out.push(mark);
        return Some(end);
    }
    let mark = link(text, at, at)?;
    let (inner, end) = (mark.inner.clone(), mark.whole.end);
    out.push(mark);
    scan(text, inner, out);
    Some(end)
}

/// `[words](address "title")` with the bracket at `open`, as part of
/// something that starts at `start`.
fn link(text: &str, open: usize, start: usize) -> Option<Mark> {
    let bytes = text.as_bytes();
    let mut depth = 0;
    let mut at = open;
    let close = loop {
        match bytes.get(at)? {
            b'\\' => at += 1,
            b'[' => depth += 1,
            b']' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break at;
        }
        at += 1;
    };
    if bytes.get(close + 1) != Some(&b'(') {
        return None;
    }
    let spaces = |at: usize| at + text[at..].bytes().take_while(|b| *b == b' ').count();
    let from = spaces(close + 2);
    let (to, mut at) = if bytes.get(from) == Some(&b'<') {
        let end = from + text[from..].find('>')?;
        (from + 1..end, end + 1)
    } else {
        let end = from + address(&text[from..])?;
        (from..end, end)
    };
    at = spaces(at);
    if let Some(quote) = bytes.get(at).filter(|b| matches!(b, b'"' | b'\'')) {
        at = spaces(at + 2 + text[at + 1..].find(char::from(*quote))?);
    }
    if bytes.get(at) != Some(&b')') {
        return None;
    }
    let look = if start < open { Look::Image } else { Look::Link };
    Some(Mark { look, whole: start..at + 1, inner: open + 1..close, to })
}

/// The length of an address up to the space or bracket after it.
fn address(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, b) in text.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' if depth == 0 => return Some(i),
            b')' => depth -= 1,
            b' ' => return Some(i),
            _ => {}
        }
    }
    None
}

fn angle(text: &str, at: usize, out: &mut Vec<Mark>) -> Option<usize> {
    let len = text[at + 1..].find('>')?;
    let words = &text[at + 1..at + 1 + len];
    let (scheme, rest) = words.split_once(':')?;
    let named = scheme.len() >= 2 && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    if !named || rest.is_empty() || words.contains(char::is_whitespace) {
        return None;
    }
    out.push(Mark::new(Look::Url, at..at + len + 2, at + 1..at + 1 + len));
    Some(at + len + 2)
}

fn url(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at..];
    let head = ["https://", "http://"].into_iter().find(|head| rest.starts_with(head))?;
    if text[..at].ends_with(char::is_alphanumeric) {
        return None;
    }
    let mut len = rest.find(|c: char| c.is_whitespace() || "<>\"`".contains(c)).unwrap_or(rest.len());
    while let Some(last) = rest[..len].chars().next_back() {
        let lone = last == ')' && rest[..len].matches('(').count() < rest[..len].matches(')').count();
        if !(lone || ".,;:!?'*_~]".contains(last)) {
            break;
        }
        len -= last.len_utf8();
    }
    (len > head.len()).then_some(len)
}

fn tag(text: &str, at: usize) -> Option<usize> {
    let before = text[..at].chars().next_back().unwrap_or(' ');
    if !(before.is_whitespace() || before == '(') {
        return None;
    }
    let rest = &text[at + 1..];
    let len = rest.find(|c: char| !(c.is_alphanumeric() || "-_/".contains(c))).unwrap_or(rest.len());
    let tag = rest[..len].trim_end_matches(['/', '-']);
    is_tag(tag).then_some(tag.len())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub strong: bool,
    pub emphasis: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    pub tag: bool,
    /// One of the signs, not one of the words.
    pub sign: bool,
}

/// Cuts a line into parts of one style. `shown` tells of each mark, by its
/// place in `marks`, if its signs can be seen. Parts that cannot be seen are
/// left out.
pub fn parts(len: usize, marks: &[Mark], shown: &dyn Fn(usize) -> bool) -> Vec<(Range<usize>, Style)> {
    const HIDDEN: usize = 6;
    const SIGN: usize = 7;
    let mut turns: Vec<(usize, usize, i32)> = Vec::with_capacity(marks.len() * 6);
    let mut add = |range: Range<usize>, what: usize| {
        if !range.is_empty() {
            turns.push((range.start, what, 1));
            turns.push((range.end, what, -1));
        }
    };
    for (i, mark) in marks.iter().enumerate() {
        let what = match mark.look {
            Look::Strong => Some(0),
            Look::Emphasis => Some(1),
            Look::Strike => Some(2),
            Look::Code => Some(3),
            Look::Link | Look::Page | Look::Url | Look::Image => Some(4),
            Look::Tag => Some(5),
            Look::Plain => None,
        };
        if let Some(what) = what {
            add(mark.inner.clone(), what);
        }
        let signs = if shown(i) { SIGN } else { HIDDEN };
        add(mark.whole.start..mark.inner.start, signs);
        add(mark.inner.end..mark.whole.end, signs);
    }
    turns.sort_unstable();
    let mut counts = [0i32; 8];
    let mut out: Vec<(Range<usize>, Style)> = Vec::new();
    let mut from = 0;
    let mut push = |range: Range<usize>, counts: &[i32; 8]| {
        if range.is_empty() || counts[HIDDEN] > 0 {
            return;
        }
        let on = |i: usize| counts[i] > 0;
        let style = Style {
            strong: on(0),
            emphasis: on(1),
            strike: on(2),
            code: on(3),
            link: on(4),
            tag: on(5),
            sign: on(SIGN),
        };
        match out.last_mut() {
            Some((last, same)) if *same == style && last.end == range.start => last.end = range.end,
            _ => out.push((range, style)),
        }
    };
    for (at, what, step) in turns {
        push(from..at, &counts);
        from = at;
        counts[what] += step;
    }
    push(from..len, &counts);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(Kind, u8, String)> {
        let mut state = State::default();
        text.split('\n')
            .map(|line| {
                let (read, next) = read(line, state);
                state = next;
                (read.kind, read.level, line[read.prefix..].to_string())
            })
            .collect()
    }

    fn found(text: &str) -> Vec<(Look, String)> {
        marks(text).into_iter().map(|m| (m.look, text[m.inner].to_string())).collect()
    }

    fn seen(text: &str) -> String {
        parts(text.len(), &marks(text), &|_| false).into_iter().map(|(range, _)| &text[range]).collect()
    }

    #[test]
    fn nested_lists_get_their_level_from_the_items_above() {
        use Kind::{Bullet, Number, Text, Todo};
        let text = "- a\n  - b\n    more\n    - [x] c\n- d\n\n  far\nend\n    1. x";
        let want = [
            (Bullet, 0, "a"),
            (Bullet, 1, "b"),
            (Text, 2, "more"),
            (Todo(true), 2, "c"),
            (Bullet, 0, "d"),
            (Text, 1, ""),
            (Text, 1, "far"),
            (Text, 0, "end"),
            (Text, 0, "    1. x"),
        ];
        let got = kinds(text);
        assert_eq!(got.len(), want.len());
        for (got, (kind, level, rest)) in got.iter().zip(want) {
            assert_eq!((got.0, got.1, got.2.as_str()), (kind, level, rest));
        }
        assert_eq!(kinds("1. a\n    - b\n    - c\n2. d").iter().map(|k| k.1).collect::<Vec<_>>(), [0, 1, 1, 0]);
        assert_eq!(kinds("- a\n\t- b\n\t\t- c").iter().map(|k| k.1).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(kinds("-   wide\n1.  item")[1], (Number(1), 0, "item".into()));
    }

    #[test]
    fn numbers_count_on_whatever_the_file_says() {
        let numbers = |text: &str| -> Vec<u32> {
            kinds(text).into_iter().filter_map(|k| if let Kind::Number(n) = k.0 { Some(n) } else { None }).collect()
        };
        assert_eq!(numbers("1. a\n1. b\n1. c"), [1, 2, 3]);
        assert_eq!(numbers("3. a\n   1. x\n   2. y\n4. b\n   1. z"), [3, 1, 2, 4, 1]);
        assert_eq!(numbers("1. a\n\n1. b\n\ntext\n\n1. c"), [1, 2, 1]);
    }

    #[test]
    fn code_is_left_alone_until_its_fence_closes() {
        use Kind::{Code, Fence, Heading, Text};
        let got: Vec<Kind> = kinds("```rust\n# no\n~~~\n``\n````\n# yes\n`a` ``` b").into_iter().map(|k| k.0).collect();
        assert_eq!(got, [Fence, Code, Code, Code, Fence, Heading(1), Text]);
        let quoted: Vec<Kind> = kinds("> ```\n> code\nout").into_iter().map(|k| k.0).collect();
        assert_eq!(quoted, [Fence, Code, Text]);
        assert_eq!(kinds("- a\n  ```\n    x")[2].2, "  x");
    }

    #[test]
    fn other_lines_are_told_apart() {
        let kind = |text: &str| kinds(text)[0].0;
        assert_eq!(kind("---"), Kind::Rule);
        assert_eq!(kind("* * *"), Kind::Rule);
        assert_eq!(kind("--"), Kind::Text);
        assert_eq!(kind("####### x"), Kind::Text);
        assert_eq!(kind("#tag"), Kind::Text);
        assert_eq!(kind("| a | b |"), Kind::Row);
        assert_eq!(kind("|---|:-:|"), Kind::RowRule);
        assert_eq!(kind("![a](b.png) "), Kind::Image);
        assert_eq!(kind("![a](b.png) and"), Kind::Text);
        assert_eq!(kind("- [ ]"), Kind::Todo(false));
        assert_eq!(kind("- [ ]x"), Kind::Bullet);
        assert_eq!(kinds("> > deep")[0].2, "deep");
        assert_eq!(kinds("> # head")[0], (Kind::Heading(1), 0, "head".into()));
    }

    #[test]
    fn marks_are_paired_like_other_readers_do() {
        use Look::{Emphasis, Strike, Strong};
        assert_eq!(found("**a** *b* ~~c~~"), [(Strong, "a".into()), (Emphasis, "b".into()), (Strike, "c".into())]);
        assert_eq!(found("***a***"), [(Emphasis, "**a**".into()), (Strong, "a".into())]);
        assert_eq!(found("snake_case_name 2*3*4"), [(Emphasis, "3".into())]);
        assert_eq!(found("** a** *b"), []);
        assert_eq!(found("**a*"), [(Emphasis, "a".into())]);
        assert_eq!(found("*a **b** c*"), [(Emphasis, "a **b** c".into()), (Strong, "b".into())]);
        assert_eq!(found(r"\*a\*").len(), 2);
        assert_eq!(seen(r"\*a\*"), "*a*");
        assert_eq!(seen("**bold**, *it* and `co*de*`"), "bold, it and co*de*");
        assert_eq!(seen("👩‍👩‍👧**é**👍🏽"), "👩‍👩‍👧é👍🏽");
    }

    #[test]
    fn a_page_link_in_a_table_goes_to_the_page() {
        let text = r"| [[Plan#A\|the plan]] |";
        let mark = &marks(text)[0];
        assert_eq!((&text[mark.to.clone()], &text[mark.inner.clone()]), ("Plan#A", "the plan"));
    }

    #[test]
    fn links_are_found_with_where_they_go() {
        let text = "[a *b*](https://x.y/z_(1) \"t\") ![pic](attachments/p%20q.png) [[Plan#Next|the plan]] [[Home]]";
        let all = marks(text);
        let goes: Vec<_> =
            all.iter().filter(|m| m.is_link()).map(|m| (m.look, &text[m.inner.clone()], &text[m.to.clone()])).collect();
        assert_eq!(
            goes,
            [
                (Look::Link, "a *b*", "https://x.y/z_(1)"),
                (Look::Image, "pic", "attachments/p%20q.png"),
                (Look::Page, "the plan", "Plan#Next"),
                (Look::Page, "Home", "Home"),
            ]
        );
        assert_eq!(seen(text), "a b pic the plan Home");
        assert_eq!(found("see https://a.b/c_d_e. (http://x.y)").len(), 2);
        assert_eq!(found("see https://a.b/c_d_e.")[0].1, "https://a.b/c_d_e");
        assert_eq!(found("<https://a.b>")[0], (Look::Url, "https://a.b".into()));
        assert_eq!(found("a [ ] b [x] <b> [[]] [[a [[b]]").iter().filter(|m| m.0 != Look::Page).count(), 0);
        assert_eq!(
            found("#home a#b (#work/deep) #42"),
            [(Look::Tag, "#home".into()), (Look::Tag, "#work/deep".into())]
        );
    }

    #[test]
    fn odd_lines_never_break_the_reader() {
        let bits = [
            "*", "**", "_", "`", "``", "[", "]", "(", ")", "!", "[[", "]]", "\\", "é", " ", "a", "~~", "#", "<", ">",
            "|", "👍🏽",
        ];
        let mut seed = 7u64;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..(seed % 14) {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                text.push_str(bits[(seed >> 33) as usize % bits.len()]);
            }
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407) >> 3;
            let marks = marks(&text);
            for mark in &marks {
                assert!(mark.whole.start <= mark.inner.start && mark.inner.end <= mark.whole.end, "{text}");
                assert!(text.get(mark.whole.clone()).is_some() && text.get(mark.inner.clone()).is_some());
                assert!(text.get(mark.to.clone()).is_some());
            }
            let all: String = parts(text.len(), &marks, &|_| true).into_iter().map(|(r, _)| &text[r]).collect();
            assert_eq!(all, text);
            let (line, _) = read(&text, State::default());
            assert!(text.is_char_boundary(line.prefix));
        }
    }
}
