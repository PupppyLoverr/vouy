//! Finds links, tags, headings and to-dos in Markdown text without building a
//! document tree, so that it is cheap enough to run on every save.

use std::collections::HashSet;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    /// Byte offset of the line in the text.
    pub at: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WikiLink {
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
    /// The whole `[[...]]` in the text.
    pub span: Range<usize>,
}

/// One line of text, with its byte offset and whether it is inside a fenced
/// code block. Fence lines themselves count as code.
pub struct Line<'a> {
    pub text: &'a str,
    pub at: usize,
    pub code: bool,
}

pub fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    let mut at = 0;
    let mut fence: Option<(char, usize)> = None;
    text.split_inclusive('\n').map(move |raw| {
        let start = at;
        at += raw.len();
        let line = raw.trim_end_matches(['\n', '\r']);
        let mark = fence_mark(line);
        let code = match (fence, mark) {
            (None, Some(open)) => {
                fence = Some(open);
                true
            }
            (Some((c, n)), Some((mc, mn))) if c == mc && mn >= n && line.trim().chars().all(|x| x == c) => {
                fence = None;
                true
            }
            (open, _) => open.is_some(),
        };
        Line { text: line, at: start, code }
    })
}

fn fence_mark(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let c = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = trimmed.chars().take_while(|x| *x == c).count();
    (n >= 3).then_some((c, n))
}

pub fn heading_level(line: &str) -> Option<u8> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    let rest = &line[level..];
    ((1..=6).contains(&level) && (rest.is_empty() || rest.starts_with([' ', '\t']))).then_some(level as u8)
}

pub fn headings(text: &str) -> Vec<Heading> {
    lines(text)
        .filter(|l| !l.code)
        .filter_map(|l| {
            let level = heading_level(l.text)?;
            let text = l.text[level as usize..].trim().trim_end_matches('#').trim_end().to_string();
            Some(Heading { level, text, at: l.at })
        })
        .collect()
}

pub fn wiki_links(text: &str) -> Vec<WikiLink> {
    let mut out = Vec::new();
    for line in lines(text).filter(|l| !l.code) {
        let mut code = CodeSpans::new(line.text);
        let (mut from, mut close) = (0, 0);
        while let Some(open) = line.text[from..].find("[[") {
            let start = from + open;
            if close < start + 2 {
                let Some(len) = line.text[start + 2..].find("]]") else { break };
                close = start + 2 + len;
            }
            let inner = &line.text[start + 2..close];
            let end = close + 2;
            from = end;
            if inner.contains("[[") || code.holds(start) {
                from = start + 2;
                continue;
            }
            let (link, alias) = match inner.split_once('|') {
                Some((link, alias)) => (link, Some(alias.trim().to_string())),
                None => (inner, None),
            };
            // In a table the bar is written as `\|`.
            let link = link.strip_suffix('\\').unwrap_or(link);
            let (target, heading) = match link.split_once('#') {
                Some((target, heading)) => (target, Some(heading.trim().to_string())),
                None => (link, None),
            };
            if !target.trim().is_empty() {
                out.push(WikiLink {
                    target: target.trim().to_string(),
                    heading,
                    alias,
                    span: line.at + start..line.at + end,
                });
            }
        }
    }
    out
}

/// Tells places in backticks from others. Ask from the left to the right, so
/// that a long line is read once.
struct CodeSpans<'a> {
    line: &'a str,
    read: usize,
    open: bool,
    last: Option<usize>,
}

impl<'a> CodeSpans<'a> {
    fn new(line: &'a str) -> Self {
        Self { line, read: 0, open: false, last: line.rfind('`') }
    }

    fn holds(&mut self, at: usize) -> bool {
        let ticks = self.line[self.read..at].bytes().filter(|b| *b == b'`').count();
        self.open ^= ticks % 2 == 1;
        self.read = at;
        self.open && self.last.is_some_and(|last| last >= at)
    }
}

/// Hashtags in the text, without the `#`, in order and without repeats.
pub fn hashtags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for line in lines(text).filter(|l| !l.code) {
        let mut code = CodeSpans::new(line.text);
        let mut before = ' ';
        for (i, c) in line.text.char_indices() {
            if c == '#' && (before.is_whitespace() || before == '(') && !code.holds(i) {
                let rest = &line.text[i + 1..];
                let len = rest.find(|c: char| !(c.is_alphanumeric() || "-_/".contains(c))).unwrap_or(rest.len());
                let tag = rest[..len].trim_end_matches(['/', '-']);
                if crate::tasks::is_tag(tag) && seen.insert(tag.to_ascii_lowercase()) {
                    out.push(tag.to_string());
                }
            }
            before = c;
        }
    }
    out
}

/// A `- [ ]` line: where its bracket is, whether it is ticked, and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoLine {
    /// Byte offset of the character between the brackets.
    pub mark: usize,
    pub done: bool,
    pub text: String,
}

pub fn todo_line(line: &str, at: usize) -> Option<TodoLine> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let after = list_marker(trimmed)?;
    let rest = &trimmed[after..];
    let state = rest.strip_prefix('[')?.chars().next()?;
    let done = match state {
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    let text = rest[2..].strip_prefix(']')?;
    if !(text.is_empty() || text.starts_with(' ')) {
        return None;
    }
    Some(TodoLine { mark: at + indent + after + 1, done, text: text.trim().to_string() })
}

/// The length of a list marker and the space after it: `- `, `* `, `1. `.
pub fn list_marker(trimmed: &str) -> Option<usize> {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return Some(2);
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &trimmed[digits..];
    ((1..=9).contains(&digits) && (rest.starts_with(". ") || rest.starts_with(") "))).then_some(digits + 2)
}

pub fn todos(text: &str) -> Vec<TodoLine> {
    lines(text).filter(|l| !l.code).filter_map(|l| todo_line(l.text, l.at)).collect()
}

/// A heading as it is written after `#` in a web address.
pub fn slug(heading: &str) -> String {
    let mark = |c: char| if c.is_whitespace() { '-' } else { c };
    let heading = heading.trim().chars().flat_map(char::to_lowercase).map(mark);
    heading.filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-')).collect()
}

pub fn word_count(text: &str) -> usize {
    text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count()
}

/// The first lines as plain words, for lists. Items and headings that end
/// without a mark are set apart by a dot.
pub fn excerpt(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut goes_on = false;
    for line in lines(text) {
        let plain = plain_line(line.text);
        if plain.is_empty() {
            goes_on = false;
            continue;
        }
        let start = line.text.trim();
        let alone = heading_level(start).is_some() || start.starts_with('|');
        let begins = alone || list_marker(start).is_some();
        if out.ends_with(char::is_alphanumeric) && (begins || !goes_on) {
            out.push_str(" ·");
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&plain);
        goes_on = !alone;
        if out.chars().count() >= max_chars {
            let cut: String = out.chars().take(max_chars).collect();
            return cut.trim_end_matches([' ', '·']).to_string();
        }
    }
    out
}

/// One line without its Markdown marks.
pub fn plain_line(line: &str) -> String {
    let mut text = line.trim();
    text = text.trim_start_matches('>').trim_start();
    if let Some(level) = heading_level(text) {
        text = text[level as usize..].trim();
    }
    if let Some(todo) = todo_line(text, 0) {
        return plain_inline(&todo.text);
    }
    if let Some(skip) = list_marker(text) {
        text = text[skip..].trim_start();
    }
    if text.len() >= 3 && (text.chars().all(|c| "-*_ ".contains(c)) || fence_mark(text).is_some()) {
        return String::new();
    }
    if text.starts_with('|') {
        if text.chars().all(|c| "|-: ".contains(c)) {
            return String::new();
        }
        let text = text.replace("\\|", "\0");
        let cells = text.split('|').map(|cell| plain_inline(cell.replace('\0', "|").trim()));
        return cells.filter(|cell| !cell.is_empty()).collect::<Vec<_>>().join(" · ");
    }
    plain_inline(text)
}

fn plain_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // An end that is not found once is not further on either.
    let (mut pages, mut links) = (true, true);
    while let Some(c) = rest.chars().next() {
        if let Some(inner) = rest.strip_prefix("[[").filter(|_| pages) {
            if let Some(end) = inner.find("]]") {
                let link = &inner[..end];
                out.push_str(link.split_once('|').map_or(link, |(_, alias)| alias));
                rest = &inner[end + 2..];
                continue;
            }
            pages = false;
        }
        let image = rest.strip_prefix("![");
        if let Some(inner) = image.or_else(|| rest.strip_prefix('[')).filter(|_| links) {
            let end = inner.find("](").and_then(|mid| Some((mid, mid + inner[mid..].find(')')?)));
            if let Some((mid, end)) = end {
                out.push_str(&inner[..mid]);
                rest = &inner[end + 1..];
                continue;
            }
            links = false;
        }
        if !matches!(c, '*' | '`') {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out.replace("~~", "").replace("__", "").trim().to_string()
}

/// Rewrites every `[[old]]` link, keeping its heading and alias. Returns
/// `None` when nothing links to `old`.
pub fn retarget_links(text: &str, old: &str, new: &str) -> Option<String> {
    let links: Vec<_> = wiki_links(text).into_iter().filter(|l| same_title(&l.target, old)).collect();
    if links.is_empty() {
        return None;
    }
    let mut out = text.to_string();
    for link in links.into_iter().rev() {
        let heading = link.heading.map(|h| format!("#{h}")).unwrap_or_default();
        let bar = if text[link.span.clone()].contains("\\|") { "\\|" } else { "|" };
        let alias = link.alias.map(|a| format!("{bar}{a}")).unwrap_or_default();
        out.replace_range(link.span, &format!("[[{new}{heading}{alias}]]"));
    }
    Some(out)
}

pub fn same_title(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

pub fn to_html(text: &str) -> String {
    use pulldown_cmark::{Options, Parser, html};
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_WIKILINKS;
    let mut out = String::with_capacity(text.len() * 3 / 2);
    html::push_html(&mut out, Parser::new_ext(text, options));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_headings_outside_code() {
        let text = "# One\ntext\n```\n# not\n```\n## Two ##\n#tag\n";
        let found: Vec<_> = headings(text).into_iter().map(|h| (h.level, h.text)).collect();
        assert_eq!(found, [(1, "One".into()), (2, "Two".into())]);
    }

    #[test]
    fn finds_links_with_parts() {
        let text = "See [[Plan#Next|the plan]] and [[Other]].\n`[[code]]` [[]] [[open";
        let links = wiki_links(text);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].target, "Plan");
        assert_eq!(links[0].heading.as_deref(), Some("Next"));
        assert_eq!(links[0].alias.as_deref(), Some("the plan"));
        assert_eq!(&text[links[1].span.clone()], "[[Other]]");
    }

    #[test]
    fn retargets_only_matching_links() {
        let text = "[[plan]] [[Plan#A|b]] [[Planet]] `[[Plan]]`";
        assert_eq!(retarget_links(text, "Plan", "Q1").unwrap(), "[[Q1]] [[Q1#A|b]] [[Planet]] `[[Plan]]`");
        assert_eq!(retarget_links(text, "Nothing", "Q1"), None);
        let table = "| [[Plan#A\\|b]] |";
        assert_eq!(wiki_links(table)[0].heading.as_deref(), Some("A"));
        assert_eq!(retarget_links(table, "Plan", "Q1").unwrap(), "| [[Q1#A\\|b]] |");
    }

    #[test]
    fn finds_tags_but_not_headings_or_numbers() {
        let text = "# Title\n#home and (#work/deep) #42 a#b #Home\n```\n#code\n```\n";
        assert_eq!(hashtags(text), ["home", "work/deep"]);
    }

    #[test]
    fn finds_todos_in_any_list_and_where_their_mark_is() {
        let text = "- [ ] one\n  * [x] two\n- [?] odd\n1. [ ] three";
        let found = todos(text);
        assert_eq!(
            found.iter().map(|t| (t.done, t.text.as_str())).collect::<Vec<_>>(),
            [(false, "one"), (true, "two"), (false, "three")]
        );
        assert_eq!(found.iter().map(|t| &text[t.mark..t.mark + 1]).collect::<Vec<_>>(), [" ", "x", " "]);
    }

    #[test]
    fn a_heading_in_an_address_has_only_letters_digits_and_dashes() {
        assert_eq!(slug(" What's *new* in 2.0? "), "whats-new-in-20");
    }

    #[test]
    fn excerpts_read_as_plain_words() {
        let text = "# Hello\n\n- [ ] **bold** [link](http://x) [[Note|alias]]\n---\n> quote";
        assert_eq!(excerpt(text, 200), "Hello · bold link alias · quote");
        assert_eq!(excerpt("日本語テキスト", 3), "日本語");
        let text = "One line that\ngoes on.\nAnd ends\n\n- milk\n- eggs,\n- 2 kg *flour*\n";
        assert_eq!(excerpt(text, 200), "One line that goes on. And ends · milk · eggs, 2 kg flour");
        assert_eq!(excerpt("- a\n- b\n", 4), "a");
        let table = "| Name | [[Plan\\|the plan]] |\n| --- | :-: |\n| **A** | 1 |\n";
        assert_eq!(excerpt(table, 200), "Name · the plan · A · 1");
    }

    #[test]
    fn a_very_long_line_is_read_in_one_go() {
        let tags: String = (0..100_000).map(|n| format!("#a{n} ")).collect();
        let many = |part: &str| part.repeat(600_000 / part.len());
        let texts =
            [many("["), many("[["), many("[[") + "]]", many("[[a]]"), many("[a]("), many("#a "), many("`[[a]] "), tags];
        let began = std::time::Instant::now();
        for text in &texts {
            assert!(!excerpt(text, 160).is_empty());
            wiki_links(text);
            hashtags(text);
        }
        assert!(began.elapsed().as_secs() < 10, "{:?}", began.elapsed());
        assert_eq!(
            (hashtags(&texts[7]).len(), wiki_links(&texts[3]).len(), wiki_links(&texts[2]).len()),
            (100_000, 120_000, 0)
        );
        assert_eq!(plain_line("[[a [b [c](d) `x` [[e]] [f"), "a [b [c](d) `x` [[e [f");
        assert_eq!(hashtags("#a `x #c #d` #e `x #f"), ["a", "e", "f"]);
    }

    #[test]
    fn exports_html() {
        let html = to_html("# A\n\n- [x] b\n\n<script>");
        assert!(html.contains("<h1>A</h1>") && html.contains("checkbox"));
    }
}
