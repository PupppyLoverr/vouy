use super::buffer::{Change, Sel, carry};
use super::doc::Doc;
use super::highlight::{Kind, Look, Mark, bytes_of_columns, indent as spaces, marks, quote_marks};
use super::layout::{bars, table_of};
use core_model::markdown;
use std::ops::Range;

type Edits = Vec<(Range<usize>, String)>;

/// Puts text in the place of what is selected.
pub fn insert(doc: &Doc, text: &str) -> Change {
    let range = doc.sel.range();
    let end = range.start + text.len();
    Change::one(range, text, Sel::at(end))
}

/// Edits that keep the same words selected.
fn around(doc: &Doc, edits: Edits) -> Change {
    keep_selected(doc, edits, true)
}

/// Edits that keep the same words selected. New signs at the ends of the
/// selection stand around it when it is to be `inside`.
fn keep_selected(doc: &Doc, edits: Edits, inside: bool) -> Change {
    let range = doc.sel.range();
    let (start, end) = if range.is_empty() {
        let at = carry(range.start, &edits, true);
        (at, at)
    } else {
        (carry(range.start, &edits, inside), carry(range.end, &edits, !inside))
    };
    let sel = if doc.sel.head < doc.sel.anchor { Sel { anchor: end, head: start } } else { Sel::of(start..end) };
    Change { edits, sel }
}

/// Whether the words of a line can look a way or be a link.
fn has_looks(doc: &Doc, line: usize) -> bool {
    !matches!(doc.line(line).kind, Kind::Fence | Kind::Code | Kind::Rule | Kind::RowRule)
}

/// The marks of a line, with places in the whole text.
pub fn marks_of(doc: &Doc, line: usize) -> Vec<Mark> {
    if !has_looks(doc, line) {
        return Vec::new();
    }
    let start = doc.words(line);
    let move_up = |r: Range<usize>| r.start + start..r.end + start;
    marks(&doc.text()[start..doc.buffer().end(line)])
        .into_iter()
        .map(|m| Mark { look: m.look, whole: move_up(m.whole), inner: move_up(m.inner), to: move_up(m.to) })
        .collect()
}

fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let part = &text[range.clone()];
    let start = range.start + part.len() - part.trim_start().len();
    start..(range.start + part.trim_end().len()).max(start)
}

/// The cells of a row, without the bars around them. Any other line is one.
fn cells(doc: &Doc, line: usize) -> Vec<Range<usize>> {
    let all = doc.words(line)..doc.buffer().end(line);
    if doc.line(line).kind != Kind::Row {
        return vec![all];
    }
    let (start, words) = (all.start, doc.text()[all].trim_end());
    let mut ends = bars(words);
    if !words.ends_with('|') {
        ends.push(words.len());
    }
    ends.windows(2).map(|pair| start + pair[0] + 1..start + pair[1]).collect()
}

/// The word that the cursor stands in, when it is not at one of its ends.
fn word_here(doc: &Doc) -> Option<Range<usize>> {
    let at = doc.sel.head;
    let word = doc.buffer().word_at(at);
    let inside = word.start < at && at < word.end;
    (inside && doc.text()[word.clone()].contains(char::is_alphanumeric)).then_some(word)
}

// Bold, italic, struck and code

fn sign_of(look: Look, text: &str) -> String {
    match look {
        Look::Strong => "**".into(),
        Look::Emphasis => "*".into(),
        Look::Strike => "~~".into(),
        _ => {
            let most = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            "`".repeat(most + 1)
        }
    }
}

/// Makes the selected words look a way, or takes that look from them when all
/// of them have it. Without a selection it takes the word around the cursor,
/// or starts an empty place to write in.
pub fn toggle(doc: &Doc, look: Look) -> Change {
    if doc.sel.is_empty() {
        return toggle_here(doc, look);
    }
    let range = doc.sel.range();
    let mut parts: Vec<(Range<usize>, Vec<Mark>)> = Vec::new();
    for line in doc.buffer().lines_of(&range).filter(|line| has_looks(doc, *line)) {
        let marks = marks_of(doc, line);
        let mut cells = cells(doc, line);
        if marks.iter().any(|m| !cells.iter().any(|cell| holds(cell, &m.whole))) {
            let all = doc.words(line)..doc.buffer().end(line);
            cells = vec![all];
        }
        for cell in cells {
            let part = range.start.max(cell.start)..range.end.min(cell.end);
            if part.start < part.end && !doc.text()[part.clone()].trim().is_empty() {
                parts.push((whole(trimmed(doc.text(), part), &marks, look), marks.clone()));
            }
        }
    }
    let has = |part: &Range<usize>, marks: &[Mark]| marks.iter().any(|m| m.look == look && holds(&m.whole, part));
    let all = parts.iter().all(|(part, marks)| has(part, marks));
    let mut edits = Edits::new();
    for (part, marks) in &parts {
        if all {
            edits.extend(take_look(doc.text(), part, marks, look));
        } else if !has(part, marks) {
            edits.extend(give_look(doc.text(), part, marks, look));
        }
    }
    // A selection with space at one end goes past the sign there, so it takes
    // the sign at the other end in too.
    let is_bare = trimmed(doc.text(), range.clone()) == range;
    keep_selected(doc, edits, all || is_bare)
}

/// A part with everything around it that would break when a sign is put into
/// it: marks that are cut in half, code, addresses, titles and tags.
fn whole(mut part: Range<usize>, marks: &[Mark], look: Look) -> Range<usize> {
    loop {
        let before = part.clone();
        for mark in marks.iter().filter(|m| m.look != look) {
            let overlaps = mark.whole.start < part.end && part.start < mark.whole.end;
            let is_one = matches!(mark.look, Look::Code | Look::Page | Look::Url | Look::Tag | Look::Plain);
            if overlaps && (is_one || !holds(&mark.inner, &part)) {
                part = part.start.min(mark.whole.start)..part.end.max(mark.whole.end);
            }
        }
        if part == before {
            return part;
        }
    }
}

fn give_look(text: &str, part: &Range<usize>, marks: &[Mark], look: Look) -> Edits {
    let mut all = part.clone();
    loop {
        let before = all.clone();
        for mark in marks.iter().filter(|m| m.look == look) {
            if mark.whole.start <= all.end && all.start <= mark.whole.end {
                all = all.start.min(mark.whole.start)..all.end.max(mark.whole.end);
            }
        }
        all = whole(all, marks, look);
        if all == before {
            break;
        }
    }
    let sign = sign_of(look, &text[all.clone()]);
    let words = &text[all.clone()];
    let space = if look == Look::Code && (words.starts_with('`') || words.ends_with('`')) { " " } else { "" };
    let mut edits = vec![(all.start..all.start, format!("{sign}{space}"))];
    for mark in marks.iter().filter(|m| m.look == look && look != Look::Code) {
        if all.start <= mark.whole.start && mark.whole.end <= all.end {
            edits.push((mark.whole.start..mark.inner.start, String::new()));
            edits.push((mark.inner.end..mark.whole.end, String::new()));
        }
    }
    edits.push((all.end..all.end, format!("{space}{sign}")));
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    edits
}

fn take_look(text: &str, part: &Range<usize>, marks: &[Mark], look: Look) -> Edits {
    let Some(mark) = marks.iter().rfind(|m| m.look == look && holds(&m.whole, part)) else {
        return Edits::new();
    };
    let sign = &text[mark.whole.start..mark.inner.start];
    let within = part.start.max(mark.inner.start)..part.end.min(mark.inner.end);
    let within = if within.start < within.end { within } else { mark.inner.clone() };
    let before = trimmed(text, mark.inner.start..within.start);
    let after = trimmed(text, within.end..mark.inner.end);
    vec![
        if before.is_empty() {
            (mark.whole.start..mark.inner.start, String::new())
        } else {
            (before.end..before.end, sign.into())
        },
        if after.is_empty() {
            (mark.inner.end..mark.whole.end, String::new())
        } else {
            (after.start..after.start, sign.into())
        },
    ]
}

fn toggle_here(doc: &Doc, look: Look) -> Change {
    let at = doc.sel.head;
    let line = doc.buffer().line_at(at);
    if doc.line(line).kind.is_code() {
        return Change { edits: Edits::new(), sel: doc.sel };
    }
    let marks = marks_of(doc, line);
    if let Some(mark) = marks.iter().rfind(|m| m.look == look && m.inner.start <= at && at <= m.inner.end) {
        if at == mark.inner.end {
            return Change { edits: Edits::new(), sel: Sel::at(mark.whole.end) };
        }
        let gone = |range: Range<usize>| (range, String::new());
        return around(doc, vec![gone(mark.whole.start..mark.inner.start), gone(mark.inner.end..mark.whole.end)]);
    }
    let sign = sign_of(look, "");
    let first = sign.chars().next().unwrap_or('*');
    let (before, after) = doc.text().split_at(at);
    let left = before.chars().rev().take_while(|c| *c == first).count();
    let right = after.chars().take_while(|c| *c == first).count();
    let paired = left == right && if look == Look::Emphasis { left % 2 == 1 } else { left >= sign.len() };
    if paired {
        return Change::one(at - sign.len()..at + sign.len(), "", Sel::at(at - sign.len()));
    }
    if let Some(word) = word_here(doc) {
        return around(doc, give_look(doc.text(), &word, &marks, look));
    }
    Change::one(at..at, sign.repeat(2), Sel::at(at + sign.len()))
}

/// Makes a link of the selected words, or of the word around the cursor, and
/// puts the cursor where its address goes. In a link it selects the address.
pub fn link(doc: &Doc) -> Change {
    let range = doc.sel.range();
    let line = doc.buffer().line_at(range.start);
    if !has_looks(doc, line) {
        return Change { edits: Edits::new(), sel: doc.sel };
    }
    let marks = marks_of(doc, line);
    let here = marks.iter().find(|m| m.is_link() && holds(&m.whole, &range));
    if let Some(mark) = here.filter(|m| m.look != Look::Url) {
        return Change { edits: Edits::new(), sel: Sel::of(mark.to.clone()) };
    }
    if let Some(mark) = here {
        let text = format!("[]({})", &doc.text()[mark.inner.clone()]);
        return Change::one(mark.whole.clone(), text, Sel::at(mark.whole.start + 1));
    }
    let range = match word_here(doc) {
        Some(word) if doc.sel.is_empty() => word,
        _ => trimmed(doc.text(), range.start..range.end.min(doc.buffer().end(line))),
    };
    let range = if range.is_empty() { range } else { whole(range, &marks, Look::Link) };
    let words = &doc.text()[range.clone()];
    if words.is_empty() || (words.starts_with("mailto:") && !words.contains(char::is_whitespace)) {
        let at = range.start + 1;
        return Change::one(range, format!("[]({words})"), Sel::at(at));
    }
    let at = range.end + 3;
    Change::one(range, format!("[{words}]()"), Sel::at(at))
}

fn holds(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

// Whole lines

/// The selected lines that can take a mark. Empty ones only when there is
/// nothing else.
fn lines_to_mark(doc: &Doc) -> Vec<usize> {
    let lines = doc.buffer().lines_of(&doc.sel.range());
    let one = lines.len() == 1;
    lines
        .filter(|line| !matches!(doc.line(*line).kind, Kind::Fence | Kind::Code | Kind::Row | Kind::RowRule))
        .filter(|line| one || doc.buffer().end(*line) > doc.words(*line))
        .collect()
}

/// Everything before the words of a line, without its quotes.
fn head(doc: &Doc, line: usize) -> Range<usize> {
    doc.buffer().start(line) + doc.line(line).quote_end..doc.words(line)
}

/// The mark of a list item, without the spaces before it.
fn list_mark(doc: &Doc, line: usize) -> Range<usize> {
    let head = head(doc, line);
    let skip = if doc.line(line).kind.is_list() { spaces(&doc.text()[head.clone()], 0).0 } else { 0 };
    head.start + skip..head.end
}

pub fn heading(doc: &Doc, level: u8) -> Change {
    let lines = lines_to_mark(doc);
    let all = lines.iter().all(|line| doc.line(*line).kind == Kind::Heading(level));
    let mark = if all { String::new() } else { format!("{} ", "#".repeat(level.into())) };
    around(doc, lines.into_iter().map(|line| (head(doc, line), mark.clone())).collect())
}

/// Makes the selected lines items of a list, or plain lines when they all are
/// such items.
pub fn list(doc: &Doc, want: Kind) -> Change {
    let same = |kind: Kind| std::mem::discriminant(&kind) == std::mem::discriminant(&want);
    let lines = lines_to_mark(doc);
    let all = lines.iter().all(|line| same(doc.line(*line).kind));
    let mut counts = [0u32; 32];
    let mut edits = Edits::new();
    for line in lines {
        let level = usize::from(doc.line(line).level).min(counts.len() - 1);
        counts[level] += 1;
        counts[level + 1..].fill(0);
        let mark = match want {
            _ if all => String::new(),
            _ if same(doc.line(line).kind) => continue,
            Kind::Number(_) => format!("{}. ", counts[level]),
            Kind::Todo(_) => "- [ ] ".into(),
            _ => "- ".into(),
        };
        edits.push((list_mark(doc, line), mark));
    }
    around(doc, edits)
}

pub fn quote(doc: &Doc) -> Change {
    let lines = doc.buffer().lines_of(&doc.sel.range());
    let all = lines.clone().all(|line| doc.line(line).quotes > 0);
    let edits = lines
        .map(|line| {
            let start = doc.buffer().start(line);
            let marks = if all { quote_marks(doc.buffer().line(line), 1).0 } else { 0 };
            (start..start + marks, if all { String::new() } else { "> ".into() })
        })
        .collect();
    around(doc, edits)
}

/// Puts the selected lines in a block of code, or takes them out of one.
pub fn code_block(doc: &Doc) -> Change {
    let lines = doc.buffer().lines_of(&doc.sel.range());
    let (first, last) = (lines.start, lines.end - 1);
    if lines.clone().all(|line| doc.line(line).kind.is_code()) {
        let open = (0..=first).rev().find(|line| doc.opens_code(*line)).unwrap_or(first);
        let close = (last.max(open + 1)..doc.lines().len()).find(|line| doc.line(*line).kind == Kind::Fence);
        let gone = |line: usize| {
            // The last line has no line break after it and takes the one before.
            let before = usize::from(line + 1 == doc.lines().len() && line > open + 1);
            (doc.buffer().start(line) - before..doc.buffer().start(line + 1), String::new())
        };
        return around(doc, std::iter::once(open).chain(close).map(gone).collect());
    }
    let (start, end) = (doc.buffer().start(first), doc.buffer().end(last));
    let words = &doc.text()[start..end];
    let longest = words.lines().map(|l| l.trim_start().bytes().take_while(|b| *b == b'`').count()).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    around(doc, vec![(start..start, format!("{fence}\n")), (end..end, format!("\n{fence}"))])
}

/// Ticks the to-dos of the selected lines, or unticks them when all are done.
/// A line that is no to-do becomes one.
pub fn tick(doc: &Doc) -> Change {
    let lines = lines_to_mark(doc);
    let todos: Vec<_> = lines.iter().filter(|line| matches!(doc.line(**line).kind, Kind::Todo(_))).collect();
    if todos.is_empty() {
        return list(doc, Kind::Todo(false));
    }
    let all = todos.iter().all(|line| doc.line(**line).kind == Kind::Todo(true));
    let edits = todos
        .into_iter()
        .filter(|line| all || doc.line(**line).kind == Kind::Todo(false))
        .map(|line| tick_line(doc, *line))
        .collect();
    around(doc, edits)
}

/// The edit that ticks or unticks the to-do in one line.
pub fn tick_line(doc: &Doc, line: usize) -> (Range<usize>, String) {
    let at = doc.buffer().start(line) + doc.line(line).mark;
    let done = doc.line(line).kind == Kind::Todo(true);
    (at..at + 1, if done { " " } else { "x" }.into())
}

/// Moves list items one step in or out, with everything under them.
pub fn indent(doc: &Doc, out: bool) -> Option<Change> {
    let lines = doc.buffer().lines_of(&doc.sel.range());
    match doc.line(lines.start).kind {
        Kind::Code => return Some(indent_code(doc, lines, out)),
        Kind::Row => return Some(next_cell(doc, out)),
        _ => {}
    }
    let Some(first) = lines.clone().find(|line| doc.line(*line).kind.is_list()) else {
        return if out { outdent(doc, lines) } else { (lines.len() == 1).then(|| insert(doc, "\t")) };
    };
    let from = doc.line(first);
    let above = (0..first)
        .rev()
        .take_while(|line| doc.line(*line).quotes == from.quotes)
        .find(|line| doc.line(*line).kind.is_list() && doc.line(*line).level < from.level + u8::from(!out))?;
    let to = match (out, doc.line(above).level == from.level) {
        (true, _) => doc.line(above).column,
        (false, true) => doc.word_column(above),
        (false, false) => return None,
    };
    let last = lines.end - 1;
    let under = |line: usize| is_blank(doc, line) || doc.line(line).level > doc.line(last).level;
    let end = (last + 1..doc.lines().len()).find(|line| !under(*line)).unwrap_or(doc.lines().len());
    let edits = (first..end)
        .filter(|line| !is_blank(doc, *line))
        .map(|line| {
            let start = doc.buffer().start(line) + doc.line(line).quote_end;
            if to >= from.column {
                return (start..start, " ".repeat(to - from.column));
            }
            let text = &doc.text()[start..doc.buffer().end(line)];
            let bytes = bytes_of_columns(text, from.column - to);
            let over = spaces(&text[..bytes], 0).1.saturating_sub(from.column - to);
            (start..start + bytes, " ".repeat(over))
        })
        .collect();
    Some(around(doc, edits))
}

fn is_blank(doc: &Doc, line: usize) -> bool {
    doc.text()[doc.buffer().start(line) + doc.line(line).quote_end..doc.buffer().end(line)].trim().is_empty()
}

fn indent_code(doc: &Doc, lines: Range<usize>, out: bool) -> Change {
    if !out && doc.sel.is_empty() {
        return insert(doc, "    ");
    }
    let edits = lines
        .filter(|line| doc.line(*line).kind == Kind::Code && !is_blank(doc, *line))
        .map(|line| {
            let start = doc.words(line);
            let less = if out { bytes_of_columns(&doc.text()[start..doc.buffer().end(line)], 4) } else { 0 };
            (start..start + less, if out { String::new() } else { "    ".into() })
        })
        .collect();
    around(doc, edits)
}

/// Takes up to four columns of space from the start of plain lines.
fn outdent(doc: &Doc, lines: Range<usize>) -> Option<Change> {
    let edits: Edits = lines
        .map(|line| {
            let start = doc.buffer().start(line) + doc.line(line).quote_end;
            (start..start + bytes_of_columns(&doc.text()[start..doc.buffer().end(line)], 4), String::new())
        })
        .filter(|(range, _)| !range.is_empty())
        .collect();
    (!edits.is_empty()).then(|| around(doc, edits))
}

/// Selects what is in the next or the last cell. After the end of the table
/// comes a new row.
fn next_cell(doc: &Doc, back: bool) -> Change {
    let from = doc.sel.range().start;
    let table = table_of(doc, doc.buffer().line_at(from));
    let rows = table.clone().filter(|line| doc.line(*line).kind == Kind::Row);
    let cells: Vec<Range<usize>> = rows.flat_map(|line| cells(doc, line)).collect();
    let here = cells.partition_point(|cell| cell.end < from);
    let to = if back { here.checked_sub(1) } else { Some(here + 1) };
    match to.map(|at| cells.get(at)) {
        Some(Some(cell)) => {
            let words = trimmed(doc.text(), cell.clone());
            let sel = if words.is_empty() { Sel::at(cell.end.min(cell.start + 1)) } else { Sel::of(words) };
            Change { edits: Edits::new(), sel }
        }
        Some(None) => new_row(doc, table.end - 1),
        None => Change { edits: Edits::new(), sel: doc.sel },
    }
}

// Enter and the keys that delete

/// A new line that goes on with the list or quote of this one. In an empty
/// item it ends the list instead.
pub fn enter(doc: &Doc) -> Change {
    let range = doc.sel.range();
    let line = doc.buffer().line_at(range.start);
    let (start, words) = (doc.buffer().start(line), doc.words(line));
    let read = doc.line(line);
    let text = doc.buffer().line(line);
    let quotes = &text[..read.quote_end];
    let some = !doc.sel.is_empty();
    if range.start < words && (some || !matches!(read.kind, Kind::Heading(_))) {
        return insert(doc, "\n");
    }
    let empty = !some && doc.text()[words..doc.buffer().end(line)].trim().is_empty();
    match read.kind {
        Kind::Fence if doc.opens_code(line) && !doc.closes_code(line) && range.start == doc.buffer().end(line) => {
            let sign = text[read.prefix..].trim_start();
            let len = sign.bytes().take_while(|b| Some(*b) == sign.bytes().next()).count();
            let lead = &text[..text.len() - sign.len()];
            let at = range.start + 1 + lead.len();
            Change::one(range, format!("\n{lead}\n{lead}{}", &sign[..len]), Sel::at(at))
        }
        Kind::Code => {
            let lead = &text[read.prefix..range.start - start];
            let lead = &lead[..spaces(lead, 0).0];
            insert(doc, &format!("\n{}{lead}", &text[..read.prefix]))
        }
        Kind::Heading(_) if !some && range.start <= words => {
            let at = range.end + 1 + quotes.len();
            Change::one(start..start, format!("{quotes}\n"), Sel::at(at))
        }
        kind if kind.is_list() && empty => {
            if let Some(change) = indent(doc, true) {
                return change;
            }
            let head = head(doc, line);
            let at = head.start;
            Change::one(head, "", Sel::at(at))
        }
        Kind::Todo(true) if !some && range.start == words => {
            let mut above = text[..read.prefix].to_string();
            above.replace_range(read.mark..read.mark + 1, " ");
            let at = words + above.len() + 1;
            Change::one(start..start, format!("{above}\n"), Sel::at(at))
        }
        kind if kind.is_list() => insert(doc, &format!("\n{}", next_mark(doc, line))),
        Kind::Row | Kind::RowRule if !some => next_row(doc, line),
        _ if empty && read.quotes > 0 => {
            let inner = quote_marks(text, read.quotes - 1).0;
            Change::one(start + inner..start + text.len(), "", Sel::at(start + inner))
        }
        Kind::Heading(_) => insert(doc, &format!("\n{quotes}")),
        _ => insert(doc, &format!("\n{}", &text[..read.prefix])),
    }
}

/// A new line in the same item, without a mark.
pub fn soft_enter(doc: &Doc) -> Change {
    let line = doc.buffer().line_at(doc.sel.range().start);
    insert(doc, &format!("\n{}", lead(doc, line)))
}

/// What a line starts with to be in the same quote and list item as this one.
fn lead(doc: &Doc, line: usize) -> String {
    let read = doc.line(line);
    let column = match read.kind.is_list() {
        true => doc.word_column(line),
        false if read.level > 0 => read.column,
        false => 0,
    };
    format!("{}{}", &doc.buffer().line(line)[..read.quote_end], " ".repeat(column))
}

fn next_mark(doc: &Doc, line: usize) -> String {
    let read = doc.line(line);
    let text = &doc.buffer().line(line)[..read.prefix];
    let mut mark = text.to_string();
    if matches!(read.kind, Kind::Todo(_)) {
        mark.replace_range(read.mark..read.mark + 1, " ");
    }
    let at = read.quote_end + spaces(&text[read.quote_end..], 0).0;
    let digits = text[at..].bytes().take_while(u8::is_ascii_digit).count();
    if let Ok(number) = text[at..at + digits].parse::<u32>() {
        mark.replace_range(at..at + digits, &number.saturating_add(1).to_string());
    }
    if !mark.ends_with([' ', '\t']) {
        mark.push(' ');
    }
    mark
}

/// A new row under this one, or the end of the table when this one is the last
/// and empty.
fn next_row(doc: &Doc, line: usize) -> Change {
    let table = table_of(doc, line);
    let is_empty = cells(doc, line).into_iter().all(|cell| doc.text()[cell].trim().is_empty());
    if is_empty && doc.line(line).kind == Kind::Row && line > table.start && line + 1 == table.end {
        // Without a blank line the words after a table are one more row of it.
        let ruled = table.clone().any(|line| doc.line(line).kind == Kind::RowRule);
        let gap = if ruled { format!("\n{}", lead(doc, line)) } else { String::new() };
        let (start, end) = (doc.words(line), doc.buffer().end(line));
        let at = start + gap.len();
        return Change::one(start..end, gap, Sel::at(at));
    }
    let head = line + 1 < table.end && doc.line(line + 1).kind == Kind::RowRule;
    new_row(doc, line + usize::from(head))
}

fn new_row(doc: &Doc, under: usize) -> Change {
    let (start, end) = (doc.words(under), doc.buffer().end(under));
    let words = doc.text()[start..end].trim_end();
    let count = bars(words).len() - usize::from(words.ends_with('|'));
    let lead = &doc.buffer().line(under)[..doc.line(under).prefix];
    let row = format!("\n{lead}|{}", "  |".repeat(count.max(1)));
    Change::one(end..end, row, Sel::at(end + lead.len() + 3))
}

/// What Backspace does. At the start of the words it takes away the mark of the
/// line first.
pub fn backspace(doc: &Doc, word: bool) -> Option<Change> {
    if !doc.sel.is_empty() {
        return Some(insert(doc, ""));
    }
    let at = doc.sel.head;
    let line = doc.buffer().line_at(at);
    let read = doc.line(line);
    let start = doc.buffer().start(line);
    if at == doc.words(line) && read.prefix > 0 && read.kind != Kind::Code {
        if read.kind.is_list()
            && read.level > 0
            && let Some(change) = indent(doc, true)
        {
            return Some(change);
        }
        let from = if read.prefix > read.quote_end {
            read.quote_end
        } else {
            quote_marks(doc.buffer().line(line), read.quotes - 1).0
        };
        return Some(Change::one(start + from..at, "", Sel::at(start + from)));
    }
    let from = if word { doc.buffer().word_left(at) } else { doc.buffer().left(at) };
    let from = if at > start { from.max(if at > doc.words(line) { doc.words(line) } else { start }) } else { from };
    (from < at).then(|| Change::one(from..at, "", Sel::at(from)))
}

/// What Delete does. The next line comes up without its mark, or as it is when
/// this one is empty.
pub fn delete(doc: &Doc, word: bool) -> Option<Change> {
    if !doc.sel.is_empty() {
        return Some(insert(doc, ""));
    }
    let at = doc.sel.head;
    let line = doc.buffer().line_at(at);
    let to = if at == doc.buffer().end(line) {
        let next = line + 1;
        if next >= doc.lines().len() {
            return None;
        }
        let start = doc.buffer().start(next);
        match doc.line(line).kind {
            _ if doc.line(next).kind.is_code() => start,
            Kind::Text if is_blank(doc, line) && doc.line(line).quotes == 0 => start,
            Kind::Text if is_blank(doc, line) => start + doc.line(next).quote_end,
            _ => doc.words(next),
        }
    } else if word {
        doc.buffer().word_right(at).min(doc.buffer().end(line))
    } else {
        doc.buffer().right(at)
    };
    Some(Change::one(at..to, "", Sel::at(at)))
}

// Things to put in

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(u8),
    Bullet,
    Number,
    Todo,
    Table,
    Code,
    Quote,
    Rule,
}

/// Puts a block in the place of `typed`, which stands at the start of a line.
pub fn block(doc: &Doc, typed: Range<usize>, block: Block) -> Change {
    let line = doc.buffer().line_at(typed.start);
    let line_mark = |mark: String| {
        let start = doc.buffer().start(line) + doc.line(line).quote_end;
        let from = if doc.line(line).kind.is_list() { list_mark(doc, line).start } else { start };
        let at = from + mark.len();
        Change::one(from..typed.end, mark, Sel::at(at))
    };
    let above_is_text = line > 0 && doc.line(line - 1).kind == Kind::Text && !is_blank(doc, line - 1);
    let lead = lead(doc, line);
    match block {
        Block::Heading(level) => line_mark(format!("{} ", "#".repeat(level.into()))),
        Block::Bullet => line_mark("- ".into()),
        Block::Number => line_mark("1. ".into()),
        Block::Todo => line_mark("- [ ] ".into()),
        Block::Quote => line_mark("> ".into()),
        Block::Code => {
            let at = typed.start + 4 + lead.len();
            Change::one(typed, format!("```\n{lead}\n{lead}```"), Sel::at(at))
        }
        Block::Rule => {
            let quotes = &doc.buffer().line(line)[..doc.line(line).quote_end];
            let gap = if above_is_text { format!("\n{quotes}") } else { String::new() };
            line_mark(format!("{gap}---\n{quotes}"))
        }
        Block::Table => {
            let rows = ["| Column 1 | Column 2 |", "| -------- | -------- |", "|          |          |"];
            let apart = |near: bool| if near { format!("\n{lead}") } else { String::new() };
            let in_item = doc.line(line).kind.is_list() || doc.line(line).level > 0;
            let above = apart(line > 0 && !in_item && !is_blank(doc, line - 1));
            let below = apart(line + 1 < doc.buffer().lines() && !is_blank(doc, line + 1));
            let first = typed.start + above.len() + 2;
            let table = rows.join(&format!("\n{lead}"));
            Change::one(typed, format!("{above}{table}{below}"), Sel::of(first..first + 8))
        }
    }
}

/// The selected lines as titles for tasks, without their marks.
pub fn task_titles(doc: &Doc) -> Vec<String> {
    let range = doc.sel.range();
    doc.buffer()
        .lines_of(&range)
        .filter(|line| !matches!(doc.line(*line).kind, Kind::Fence | Kind::RowRule | Kind::Rule | Kind::Image))
        .map(|line| markdown::plain_line(doc.buffer().line(line)))
        .filter(|title| !title.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::pages::buffer::Kind as Undo;

    /// Reads a text in which `¦` is the cursor and `‡` the other end of the
    /// selection.
    fn doc(marked: &str) -> Doc {
        let plain = marked.replace(['¦', '‡'], "");
        let mut doc = Doc::new(&plain);
        let mut head = marked.find('¦').unwrap();
        let mut anchor = marked.find('‡').unwrap_or(head);
        if anchor < head {
            head -= '‡'.len_utf8();
        } else if anchor > head {
            anchor -= '¦'.len_utf8();
        }
        doc.sel = Sel { anchor, head };
        doc
    }

    fn show(doc: &Doc) -> String {
        let mut text = doc.text().to_string();
        let (anchor, head) = (doc.sel.anchor, doc.sel.head);
        if anchor == head {
            text.insert(head, '¦');
        } else if anchor < head {
            text.insert(head, '¦');
            text.insert(anchor, '‡');
        } else {
            text.insert(anchor, '‡');
            text.insert(head, '¦');
        }
        text
    }

    /// Does something, checks the result, and that one step back restores the
    /// text byte for byte.
    #[track_caller]
    fn check(from: &str, act: impl Fn(&Doc) -> Change, to: &str) {
        let mut doc = doc(from);
        let before = doc.text().to_string();
        let change = act(&doc);
        let edited = !change.edits.is_empty();
        doc.apply(&change, Undo::Other, 0.0);
        assert_eq!(show(&doc), to);
        if edited {
            assert!(doc.step(false));
            assert_eq!(doc.text(), before);
        }
    }

    #[test]
    fn bold_goes_on_and_off() {
        let bold = |doc: &Doc| toggle(doc, Look::Strong);
        check("a ‡word¦ b", bold, "a **‡word¦** b");
        check("a **‡word¦** b", bold, "a ‡word¦ b");
        check("a ‡**word**¦ b", bold, "a ‡word¦ b");
        check("‡ word ¦b", bold, "‡ **word** ¦b");
        check("‡last line ¦and", bold, "‡**last line** ¦and");
        check("‡**last line** ¦and", bold, "‡last line ¦and");
        check("one‡ two¦", bold, "one‡ **two**¦");
        check("‡one\ntwo ¦x", bold, "‡**one**\n**two** ¦x");
        check("**one ‡two¦ three**", bold, "**one** ‡two¦ **three**");
        check("**one‡ two¦**", bold, "**one**‡ two¦");
        check("‡**one** two¦", bold, "**‡one two¦**");
        check("‡*¦*one**", bold, "¦one");
        check("**one**‡two¦", bold, "**one‡two¦**");
        check("*a ‡b* c¦ d", bold, "**‡*a b* c¦** d".replace("‡*a ", "*a ‡").as_str());
        check("- ‡one\n- two¦\n", bold, "- **‡one**\n- **two¦**\n");
        check("- **‡one**\n- **two¦**", bold, "- ‡one\n- two¦");
        check("- **‡one**\n- two¦", bold, "- **‡one**\n- **two¦**");
        check("👩‍👩‍👧 ‡é👍🏽¦ z", bold, "👩‍👩‍👧 **‡é👍🏽¦** z");
        check("``` \n‡code¦\n```", bold, "``` \n‡code¦\n```");
    }

    #[test]
    fn without_a_selection_a_look_takes_the_word_or_an_empty_place() {
        let bold = |doc: &Doc| toggle(doc, Look::Strong);
        check("a wo¦rd b", bold, "a **wo¦rd** b");
        check("a **wo¦rd** b", bold, "a wo¦rd b");
        check("a ¦", bold, "a **¦**");
        check("a **¦**", bold, "a ¦");
        check("a **b¦**", bold, "a **b**¦");
        check("**¦**", |doc| toggle(doc, Look::Emphasis), "***¦***");
        check("***¦***", |doc| toggle(doc, Look::Emphasis), "**¦**");
        check("***¦***", bold, "*¦*");
        check("a ¦", |doc| toggle(doc, Look::Code), "a `¦`");
        check("a wo¦rd", |doc| toggle(doc, Look::Strike), "a ~~wo¦rd~~");
        check("‡a ` b¦", |doc| toggle(doc, Look::Code), "``‡a ` b¦``");
        check("‡`a`¦", |doc| toggle(doc, Look::Code), "‡a¦");
    }

    #[test]
    fn a_link_asks_for_what_is_missing() {
        check("a ‡word¦", link, "a [word](¦)");
        check("‡https://a.b¦", link, "[¦](https://a.b)");
        check("¦", link, "[¦]()");
        check("[wo¦rd](https://a.b)", link, "[word](‡https://a.b¦)");
    }

    #[test]
    fn line_marks_go_on_and_off() {
        check("a¦b", |d| heading(d, 2), "## a¦b");
        check("## a¦b", |d| heading(d, 2), "a¦b");
        check("## a¦b", |d| heading(d, 1), "# a¦b");
        check("  - a¦b", |d| heading(d, 1), "  - a¦b".replace("  - ", "# ").as_str());
        check("‡a\n\nb¦", |d| list(d, Kind::Bullet), "- ‡a\n\n- b¦");
        check("- ‡a\n\n- b¦", |d| list(d, Kind::Bullet), "‡a\n\nb¦");
        check("- ‡a\n  - x\n- b¦", |d| list(d, Kind::Number(1)), "1. ‡a\n  1. x\n2. b¦");
        check("* a¦", |d| list(d, Kind::Todo(false)), "- [ ] a¦");
        check("¦", |d| list(d, Kind::Todo(false)), "- [ ] ¦");
        check("> a¦", |d| list(d, Kind::Bullet), "> - a¦");
        check("‡a\nb¦", quote, "> ‡a\n> b¦");
        check("> ‡a\n> > b¦", quote, "‡a\n> b¦");
        check("‡a\nb¦\nc", code_block, "```\n‡a\nb¦\n```\nc");
        check("```\na\nb¦\n```\nc", code_block, "a\nb¦\nc");
        check("‡x\n```\ny\n```¦", code_block, "````\n‡x\n```\ny\n```¦\n````");
        check("a\n```\nb¦\n```", code_block, "a\nb¦");
        check("a\n```\nb¦\n```\n", code_block, "a\nb¦\n");
        check("a\n```¦\n```", code_block, "a\n¦");
    }

    #[test]
    fn ticking_changes_one_letter() {
        check("- [ ] a¦", tick, "- [x] a¦");
        check("1. [X] a¦", tick, "1. [ ] a¦");
        check("‡- [x] a\n- [ ] b¦", tick, "‡- [x] a\n- [x] b¦");
        check("- a¦", tick, "- [ ] a¦");
    }

    #[test]
    fn items_move_in_and_out_with_what_is_under_them() {
        let inward = |d: &Doc| indent(d, false).unwrap();
        let outward = |d: &Doc| indent(d, true).unwrap();
        check("- a\n- b¦\n  - c\n\n    d\n- e", inward, "- a\n  - b¦\n    - c\n\n      d\n- e");
        check("- a\n  - b¦\n    - c\n- e", outward, "- a\n- b¦\n  - c\n- e");
        check("1. a\n2. b¦", inward, "1. a\n   2. b¦");
        check("- a\n\t- b¦", outward, "- a\n- b¦");
        check("- a\n- ‡b\n- c¦", inward, "- a\n  - ‡b\n  - c¦");
        check("> - a\n> - b¦", inward, "> - a\n>   - b¦");
        check("a¦b", inward, "a\t¦b");
        check("```\na¦", inward, "```\na    ¦");
        check("```\n‡a\n\n  b¦\n```", inward, "```\n    ‡a\n\n      b¦\n```");
        check("```\n    ‡a\n  b¦\n```", outward, "```\n‡a\nb¦\n```");
        assert!(indent(&doc("- a¦\n- b"), false).is_none());
        assert!(indent(&doc("- a¦\n- b"), true).is_none());
        assert!(indent(&doc("- a\n  - b¦"), false).is_none());
    }

    #[test]
    fn enter_goes_on_with_a_list_and_ends_it_when_empty() {
        check("- a¦", enter, "- a\n- ¦");
        check("- a¦b", enter, "- a\n- ¦b");
        check("- ¦ab", enter, "- \n- ¦ab");
        check("-   a¦", enter, "-   a\n-   ¦");
        check("- [x] a¦", enter, "- [x] a\n- [ ] ¦");
        check("9. a¦\n10. b", enter, "9. a\n10. ¦\n10. b");
        check("2) a¦", enter, "2) a\n3) ¦");
        check("- a\n  - b¦", enter, "- a\n  - b\n  - ¦");
        check("- a\n  - ¦", enter, "- a\n- ¦");
        check("- a\n- ¦", enter, "- a\n¦");
        check("- [ ] ¦\nx", enter, "¦\nx");
        check("> a¦", enter, "> a\n> ¦");
        check("> a\n> ¦", enter, "> a\n¦");
        check("> - a\n> - ¦", enter, "> - a\n> ¦");
        check("- a\n  more¦", enter, "- a\n  more\n  ¦");
        check("‡- a¦", enter, "\n¦");
        check("- a ‡b¦ c", enter, "- a \n- ¦ c");
        check("- a¦", soft_enter, "- a\n  ¦");
        check("1. [ ] a¦", soft_enter, "1. [ ] a\n   ¦");
        check("a¦", soft_enter, "a\n¦");
    }

    #[test]
    fn enter_fits_headings_code_and_tables() {
        check("# a¦", enter, "# a\n¦");
        check("x\n# ¦a", enter, "x\n\n# ¦a");
        check("  a¦", enter, "  a\n¦");
        check("```rust¦", enter, "```rust\n¦\n```");
        check("```rust¦\nx\n```", enter, "```rust\n¦\nx\n```");
        check("```\n    x¦\n```", enter, "```\n    x\n    ¦\n```");
        check("```\n  ¦  x\n```", enter, "```\n  \n  ¦  x\n```");
        check("| a | b¦ |\nx", enter, "| a | b |\n| ¦ |  |\nx");
        check("| a |\n|  |¦", enter, "| a |\n¦");
    }

    #[test]
    fn deleting_takes_marks_away_as_one() {
        let back = |d: &Doc| backspace(d, false).unwrap();
        check("a👩‍👩‍👧¦", back, "a¦");
        check("ae\u{301}¦", back, "a¦");
        check("x\n- ¦a", back, "x\n¦a");
        check("- a\n  - [ ] ¦b", back, "- a\n- [ ] ¦b");
        check("## ¦a", back, "¦a");
        check("> > ¦a", back, "> ¦a");
        check("> - ¦a", back, "> ¦a");
        check("x\n¦a", back, "x¦a");
        check("‡ab¦c", back, "¦c");
        check("- one two¦", |d| backspace(d, true).unwrap(), "- one ¦");
        check("- ,¦", |d| backspace(d, true).unwrap(), "- ¦");
        check("a¦\n- b", |d| delete(d, false).unwrap(), "a¦b");
        check("a¦\n    b", |d| delete(d, false).unwrap(), "a¦    b");
        check("¦one two", |d| delete(d, true).unwrap(), "¦ two");
        assert!(backspace(&doc("¦a"), false).is_none());
        assert!(delete(&doc("a¦"), false).is_none());
    }

    #[test]
    fn blocks_take_the_place_of_what_was_typed() {
        let put = |from: &str, what: Block, to: &str| {
            let at = from.find('/').unwrap();
            check(from, |d| block(d, at..d.sel.head, what), to);
        };
        put("/he¦", Block::Heading(2), "## ¦");
        put("a\n/¦b", Block::Bullet, "a\n- ¦b");
        put("- /to¦", Block::Todo, "- [ ] ¦");
        put("a\n/¦", Block::Rule, "a\n\n---\n¦");
        put("a\n\n/¦", Block::Rule, "a\n\n---\n¦");
        put("/¦", Block::Code, "```\n¦\n```");
        put("> /¦", Block::Number, "> 1. ¦");
        assert_eq!(Doc::new("| Column 1 | Column 2 |\n| -------- | -------- |").line(1).kind, Kind::RowRule);
    }

    #[test]
    fn lines_become_titles_of_tasks() {
        assert_eq!(
            task_titles(&doc("‡# Plan\n\n- [ ] **Call** [[Ada]]\n---\n1. Write¦ it")),
            ["Plan", "Call Ada", "Write it"]
        );
    }

    #[test]
    fn no_action_ever_touches_other_lines() {
        let body = "# T\r\n\nö 👩‍👩‍👧 **b** `c`\n- a\n  - [ ] b\n    1. c\n> q\n```\nx\n```\n| a | b |\n|---|---|\n";
        let actions: [fn(&Doc) -> Option<Change>; 17] = [
            |d| Some(toggle(d, Look::Strong)),
            |d| Some(toggle(d, Look::Emphasis)),
            |d| Some(toggle(d, Look::Strike)),
            |d| Some(toggle(d, Look::Code)),
            |d| Some(link(d)),
            |d| Some(heading(d, 1)),
            |d| Some(list(d, Kind::Bullet)),
            |d| Some(list(d, Kind::Todo(false))),
            |d| Some(list(d, Kind::Number(1))),
            |d| Some(tick(d)),
            |d| Some(quote(d)),
            |d| indent(d, false),
            |d| Some(enter(d)),
            |d| Some(soft_enter(d)),
            |d| backspace(d, false),
            |d| delete(d, false),
            |d| Some(insert(d, "é")),
        ];
        let text = format!("first line\n{body}last line");
        for (at, _) in text.char_indices() {
            for to in [at, at + 9, at + 40] {
                for act in actions {
                    let mut doc = Doc::new(&text);
                    doc.sel = Sel { anchor: doc.buffer().snap(at), head: doc.buffer().snap(to) };
                    let lines = doc.buffer().lines_of(&doc.sel.range());
                    let start = doc.buffer().start(lines.start);
                    let below = doc.buffer().start((lines.end + 5).min(doc.lines().len()));
                    let (above, rest) = (text[..start].to_string(), text[below..].to_string());
                    let Some(change) = act(&doc) else { continue };
                    doc.apply(&change, Undo::Other, 0.0);
                    if start > 0 && doc.text().len() >= above.len() + rest.len() {
                        let kept = &above[..above.len() - 1];
                        assert!(doc.text().starts_with(kept) && doc.text().ends_with(&rest), "{at} {to}");
                    }
                    assert!(doc.text().is_char_boundary(doc.sel.head) && doc.text().is_char_boundary(doc.sel.anchor));
                    if !change.edits.is_empty() {
                        doc.step(false);
                    }
                    assert_eq!(doc.text(), text);
                }
            }
        }
    }

    #[test]
    fn delete_on_an_empty_line_leaves_the_next_line_as_it_is() {
        let del = |d: &Doc| delete(d, false).unwrap();
        check("¦\n# T", del, "¦# T");
        check("a\n¦\n- [ ] b", del, "a\n¦- [ ] b");
        check("> ¦\n> - b", del, "> ¦- b");
        check("¦\n> b", del, "¦> b");
        check("- ¦\n- b", del, "- ¦b");
    }

    #[test]
    fn enter_puts_a_line_break_in_the_place_of_what_is_selected() {
        check("‡# Title¦", enter, "\n¦");
        check("# ‡Ti¦tle", enter, "# \n¦tle");
        check("‡# T¦itle", enter, "\n¦itle");
        check("| a ‡| b¦ |", enter, "| a \n¦ |");
        check("x\n‡| a | b |¦\ny", enter, "x\n\n¦\ny");
    }

    #[test]
    fn enter_never_breaks_a_table() {
        check("| a | b¦ |\n|---|---|\n| 1 | 2 |", enter, "| a | b |\n|---|---|\n| ¦ |  |\n| 1 | 2 |");
        check("| a |\n|---|\n|  |¦\n| 1 |", enter, "| a |\n|---|\n|  |\n| ¦ |\n| 1 |");
        check("|  |¦\n|---|", enter, "|  |\n|---|\n| ¦ |");
        check("| a \\| x | b¦ |", enter, "| a \\| x | b |\n| ¦ |  |");
        check("> | a¦ |\nx", enter, "> | a |\n> | ¦ |\nx");
    }

    #[test]
    fn enter_before_a_done_item_keeps_it_done() {
        check("- [x] ¦ab", enter, "- [ ] \n- [x] ¦ab");
        check("x\n> - [x] ¦ab", enter, "x\n> - [ ] \n> - [x] ¦ab");
    }

    #[test]
    fn tab_goes_through_the_cells_of_a_table() {
        let on = |d: &Doc| indent(d, false).unwrap();
        let back = |d: &Doc| indent(d, true).unwrap();
        check("| ¦a | b |\n|---|---|\n| 1 |  |", on, "| a | ‡b¦ |\n|---|---|\n| 1 |  |");
        check("| a | ‡b¦ |\n|---|---|\n| 1 |  |", on, "| a | b |\n|---|---|\n| ‡1¦ |  |");
        check("| a | b |\n|---|---|\n| ‡1¦ |  |", on, "| a | b |\n|---|---|\n| 1 | ¦ |");
        check("| a | b |\n|---|---|\n| 1 | ¦ |", on, "| a | b |\n|---|---|\n| 1 |  |\n| ¦ |  |");
        check("| a | b |\n|---|---|\n| ¦1 |  |", back, "| a | ‡b¦ |\n|---|---|\n| 1 |  |");
        check("| ¦a | b |", back, "| ¦a | b |");
    }

    #[test]
    fn plain_lines_lose_the_space_before_them() {
        let out = |d: &Doc| indent(d, true).unwrap();
        check("\ta¦", out, "a¦");
        check("‡      a\nb\n  c¦", out, "‡  a\nb\nc¦");
        assert!(indent(&doc("a¦"), true).is_none());
    }

    #[test]
    fn a_look_goes_around_things_that_only_work_as_a_whole() {
        let bold = |doc: &Doc| toggle(doc, Look::Strong);
        check("[[A ‡b¦]]", bold, "**[[A ‡b¦]]**");
        check("**[[A ‡b¦]]**", bold, "[[A ‡b¦]]");
        check("[[A¦b]]", bold, "**[[A¦b]]**");
        check("https://a.b/‡c¦ d", bold, "**https://a.b/‡c¦** d");
        check("`a ‡b¦`", |doc| toggle(doc, Look::Code), "`a` ‡b¦");
        check("`a ‡b¦`", bold, "**`a ‡b¦`**");
        check("[‡a¦](b)", bold, "[**‡a¦**](b)");
    }

    #[test]
    fn a_look_stays_in_its_cell_and_out_of_code_and_rules() {
        let bold = |doc: &Doc| toggle(doc, Look::Strong);
        check("| ‡a | b¦ |\n|---|---|", bold, "| **‡a** | **b¦** |\n|---|---|");
        check("‡| a |\n|---|\n| b |¦", bold, "‡| **a** |\n|---|\n| **b** |¦");
        check("‡a\n\n---\nb¦", bold, "**‡a**\n\n---\n**b¦**");
        check("```\na ¦", bold, "```\na ¦");
    }

    #[test]
    fn a_link_takes_whole_words_and_marks() {
        check("a wo¦rd", link, "a [word](¦)");
        check("‡ a ¦", link, " [a](¦) ");
        check("‡`a¦`", link, "[`a`](¦)");
        check("[[A¦b]]", link, "[[‡Ab¦]]");
        check("see https://a.b/c¦d", link, "see [¦](https://a.b/cd)");
        check("```\n‡x¦", link, "```\n‡x¦");
        check("- ‡a\n- b¦", link, "- [a](¦)\n- b");
    }

    #[test]
    fn blocks_stay_in_the_quote_or_item_they_were_asked_for_in() {
        let put = |from: &str, what: Block, to: &str| {
            let at = from.find('/').unwrap();
            check(from, |d| block(d, at..d.sel.head, what), to);
        };
        put("> /¦\nb", Block::Code, "> ```\n> ¦\n> ```\nb");
        put("- /¦\nb", Block::Code, "- ```\n  ¦\n  ```\nb");
        put("- a\n  /¦", Block::Code, "- a\n  ```\n  ¦\n  ```");
        put("> a\n> /¦", Block::Rule, "> a\n> \n> ---\n> ¦");
        put("- /¦", Block::Rule, "---\n¦");
        put("> /¦", Block::Table, "> | ‡Column 1¦ | Column 2 |\n> | -------- | -------- |\n> |          |          |");
    }

    #[test]
    fn a_table_is_a_table_for_other_programs_too() {
        for above in
            ["", "words\n", "- item\n", "- [ ] one\n- [ ] two\n", "> quote\n> ", "# Head\n", "- a\n\n", "- a\n  "]
        {
            let mut doc = doc(&format!("{above}/ta¦"));
            let change = block(&doc, above.len()..above.len() + 3, Block::Table);
            doc.apply(&change, Undo::Other, 0.0);
            let page = markdown::to_html(doc.text());
            assert!(page.contains("<table>") && page.contains("<th>Column 1</th>"), "{above:?} {page}");
            assert_eq!(&doc.text()[doc.sel.range()], "Column 1");
        }
        let table = |text: &str| {
            let page = markdown::to_html(text);
            page[..page.find("</table>").unwrap()].to_string()
        };
        let mut before = doc("/¦\nbelow");
        let change = block(&before, 0..1, Block::Table);
        before.apply(&change, Undo::Other, 0.0);
        assert!(!table(before.text()).contains("below"), "{}", before.text());
        for lead in ["", "> "] {
            let mut left = doc(&format!("{lead}| a |\n{lead}|---|\n{lead}| 1 |\n{lead}|  |¦"));
            for change in [enter, |d: &Doc| insert(d, "after")] {
                let change = change(&left);
                left.apply(&change, Undo::Other, 0.0);
            }
            assert!(!table(left.text()).contains("after"), "{}", left.text());
        }
    }

    #[test]
    fn every_action_can_be_taken_back_in_any_text() {
        const BITS: [&str; 30] = [
            "```\n",
            "~~~",
            "- ",
            "\n",
            "\n",
            "  ",
            "1. ",
            "> ",
            "a",
            "word ",
            "# ",
            "|",
            "| a |\n",
            "|---|\n",
            "**",
            "*",
            "`",
            "~~",
            "[[",
            "]]",
            "[x](y)",
            "- [ ] ",
            "- [x] ",
            "\t",
            "👩‍👩‍👧",
            "e\u{301}",
            "é",
            "\\",
            "https://a.b",
            "---\n",
        ];
        let actions: [fn(&Doc) -> Option<Change>; 18] = [
            |d| Some(toggle(d, Look::Strong)),
            |d| Some(toggle(d, Look::Emphasis)),
            |d| Some(toggle(d, Look::Strike)),
            |d| Some(toggle(d, Look::Code)),
            |d| Some(link(d)),
            |d| Some(heading(d, 2)),
            |d| Some(list(d, Kind::Bullet)),
            |d| Some(list(d, Kind::Number(1))),
            |d| Some(code_block(d)),
            |d| Some(tick(d)),
            |d| Some(quote(d)),
            |d| indent(d, false),
            |d| indent(d, true),
            |d| Some(enter(d)),
            |d| Some(soft_enter(d)),
            |d| backspace(d, false),
            |d| backspace(d, true),
            |d| delete(d, true),
        ];
        let mut seed = 11u64;
        let mut pick = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % below
        };
        for _ in 0..20_000 {
            let text: String = (0..pick(24)).map(|_| BITS[pick(BITS.len())]).collect();
            let (anchor, head, act) = (pick(text.len() + 1), pick(text.len() + 1), pick(actions.len()));
            let head = if pick(2) == 0 { anchor } else { head };
            let tried = std::panic::catch_unwind(|| {
                let mut doc = Doc::new(&text);
                let sel = Sel { anchor: doc.buffer().snap(anchor), head: doc.buffer().snap(head) };
                doc.sel = sel;
                let Some(change) = actions[act](&doc) else { return };
                doc.apply(&change, Undo::Other, 0.0);
                let after = doc.text().to_string();
                assert!(after.is_char_boundary(doc.sel.anchor) && after.is_char_boundary(doc.sel.head));
                if !change.edits.is_empty() {
                    assert!(doc.step(false));
                    assert_eq!((doc.text(), doc.sel), (text.as_str(), sel));
                    assert!(doc.step(true));
                    assert_eq!(doc.text(), after);
                }
            });
            assert!(tried.is_ok(), "action {act} from {anchor} to {head} in {text:?}");
        }
    }
}
