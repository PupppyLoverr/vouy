//! Links and pictures in Markdown text, with their places.

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use std::borrow::Cow;
use std::fmt::Write;
use std::ops::Range;

pub(super) const SYNTAX: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_FOOTNOTES)
    .union(Options::ENABLE_WIKILINKS);

/// A link or picture as it stands in a text.
pub(super) struct RawLink {
    pub(super) span: Range<usize>,
    pub(super) content: Range<usize>,
    /// Where the address is, unless it is a `[[link]]` or `[text][name]`.
    pub(super) address: Option<Range<usize>>,
    pub(super) dest: String,
    pub(super) is_image: bool,
    pub(super) is_wiki: bool,
    /// Something inside it has a link of its own.
    pub(super) holds_image: bool,
    pub(super) in_table: bool,
}

pub(super) fn raw_links(body: &str) -> Vec<RawLink> {
    let parser = Parser::new_ext(body, SYNTAX);
    let mut out: Vec<RawLink> = Vec::new();
    for (_, definition) in parser.reference_definitions().iter() {
        let span = definition.span.clone();
        let address = body[span.clone()].find("]:").and_then(|i| address_in(body, span.start + i + 2..span.end));
        out.push(RawLink {
            content: span.start..span.start,
            span,
            address,
            dest: definition.dest.to_string(),
            is_image: false,
            is_wiki: false,
            holds_image: false,
            in_table: false,
        });
    }
    let mut open: Vec<RawLink> = Vec::new();
    let mut in_table = false;
    for (event, span) in parser.into_offset_iter() {
        match event {
            Event::Start(Tag::Link { link_type, dest_url, .. }) => {
                open.push(RawLink::new(link_type, &dest_url, span, false));
            }
            Event::Start(Tag::Image { link_type, dest_url, .. }) => {
                open.iter_mut().for_each(|l| l.holds_image = true);
                open.push(RawLink::new(link_type, &dest_url, span, true));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                let Some(mut link) = open.pop() else { continue };
                if let Some(outer) = open.last_mut() {
                    outer.content.end = outer.content.end.max(span.end);
                }
                if link.address.is_some() {
                    let rest = link.content.end..link.span.end;
                    let start = body.get(rest.clone()).and_then(|t| t.find("](")).map(|i| rest.start + i + 2);
                    link.address = start.and_then(|start| address_in(body, start..rest.end));
                }
                out.push(RawLink { in_table, ..link });
            }
            Event::Start(Tag::Table(_)) => in_table = true,
            Event::End(TagEnd::Table) => in_table = false,
            Event::Start(Tag::HtmlBlock) => html_links(body, span, &mut out),
            Event::InlineHtml(_) => {
                let before = out.len();
                html_links(body, span.clone(), &mut out);
                for link in &mut open {
                    link.content.end = link.content.end.max(span.end);
                    link.holds_image |= out.len() > before;
                }
            }
            _ => open.iter_mut().for_each(|l| l.content.end = l.content.end.max(span.end)),
        }
    }
    out
}

impl RawLink {
    fn new(link_type: LinkType, dest: &str, span: Range<usize>, is_image: bool) -> Self {
        let start = span.start + 1 + usize::from(is_image);
        let is_wiki = matches!(link_type, LinkType::WikiLink { .. });
        Self {
            content: start..start,
            address: (link_type == LinkType::Inline).then_some(start..start),
            // In a table the bar after it is written as `\|`.
            dest: dest.strip_suffix('\\').filter(|_| is_wiki).unwrap_or(dest).to_string(),
            is_image,
            is_wiki,
            holds_image: false,
            in_table: false,
            span,
        }
    }
}

/// The address at the start of `range`, up to a space or the closing bracket.
pub(super) fn address_in(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let rest = text.get(range.clone())?;
    let start = range.end - rest.trim_start().len();
    let rest = &text[start..range.end];
    if rest.starts_with('<') {
        return Some(start..start + rest.find('>')? + 1);
    }
    let (mut depth, mut escaped) = (0usize, false);
    for (i, c) in rest.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ')' => return Some(start..start + i),
            c if c.is_whitespace() => return Some(start..start + i),
            _ => {}
        }
    }
    Some(start..range.end)
}

/// Where the `>` of a tag is, or the end of the text.
fn tag_end(html: &str, tag: usize) -> usize {
    let mut quote = None;
    for (i, c) in html[tag..].char_indices() {
        match (quote, c) {
            (None, '>') => return tag + i,
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
    }
    html.len()
}

/// Finds the addresses in a piece of HTML, like `<img src="...">`.
fn html_links(body: &str, span: Range<usize>, out: &mut Vec<RawLink>) {
    let mut from = span.start;
    while let Some(tag) = body[from..span.end].find('<').map(|i| from + i + 1) {
        from = tag;
        if !body[tag..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        from = tag_end(&body[..span.end], tag);
        let Some(place) = address_of_tag(&body[tag..from]) else { continue };
        let place = tag + place.start..tag + place.end;
        out.push(RawLink {
            span: place.clone(),
            content: place.start..place.start,
            dest: body[place.clone()].replace("&amp;", "&"),
            address: Some(place),
            is_image: body[tag..].get(..3).is_some_and(|name| name.eq_ignore_ascii_case("img")),
            is_wiki: false,
            holds_image: false,
            in_table: false,
        });
    }
}

/// The value of `src` or `href` in `img alt="..." src="..."`.
fn address_of_tag(tag: &str) -> Option<Range<usize>> {
    let mut rest = &tag[tag.find(char::is_whitespace)?..];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        let end = rest.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(rest.len());
        let name = &rest[..end];
        if rest.is_empty() {
            return None;
        }
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=') else { continue };
        let value = value.trim_start();
        let start = tag.len() - value.len();
        let place = match value.chars().next().filter(|c| matches!(c, '"' | '\'')) {
            Some(quote) => start + 1..start + 1 + value[1..].find(quote)?,
            None => start..start + value.find(char::is_whitespace).unwrap_or(value.len()),
        };
        if name.eq_ignore_ascii_case("src") || name.eq_ignore_ascii_case("href") {
            return Some(place);
        }
        rest = tag[place.end..].trim_start_matches(['"', '\'']);
    }
}

pub(super) type Edits = Vec<(Range<usize>, String)>;

pub(super) fn apply(body: &str, mut edits: Edits) -> String {
    edits.sort_by_key(|(place, _)| (place.start, place.end));
    let (mut out, mut done) = (String::with_capacity(body.len()), 0);
    for (place, new) in edits {
        if place.start >= done {
            out.push_str(&body[done..place.start]);
            out.push_str(&new);
            done = place.end;
        }
    }
    out.push_str(&body[done..]);
    out
}

pub(super) fn percent_decode(text: &str) -> Cow<'_, str> {
    if !text.contains('%') {
        return Cow::Borrowed(text);
    }
    String::from_utf8(percent_bytes(text)).map_or(Cow::Borrowed(text), Cow::Owned)
}

pub(super) fn percent_bytes(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while let Some(byte) = bytes.get(i) {
        let hex = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
        if *byte == b'%'
            && let (Some(high), Some(low)) = (hex(i + 1), hex(i + 2))
        {
            out.push((high * 16 + low) as u8);
            i += 3;
        } else {
            out.push(*byte);
            i += 1;
        }
    }
    out
}

pub(super) fn percent_encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_control() || " %()<>#?\\\"[]".contains(c) {
            let _ = c.encode_utf8(&mut [0; 4]).bytes().try_for_each(|b| write!(out, "%{b:02X}"));
        } else {
            out.push(c);
        }
    }
    out
}

/// `https` of `https://...`. One letter is a Windows drive.
pub(super) fn scheme(link: &str) -> Option<&str> {
    let (scheme, rest) = link.split_once(':')?;
    let ok = scheme.len() > 1
        && !rest.starts_with(' ')
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    ok.then_some(scheme)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addresses(text: &str) -> Vec<&str> {
        let mut found: Vec<_> = raw_links(text).into_iter().filter_map(|l| l.address).collect();
        found.sort_by_key(|r| r.start);
        found.into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn finds_where_each_address_is() {
        assert_eq!(addresses("![a](b.png) [c]( d.md 'x' ) []( e )"), ["b.png", "d.md", "e"]);
        assert_eq!(addresses("[a](b_(c).png) [x](<y z.png> \"t\")"), ["b_(c).png", "<y z.png>"]);
        assert_eq!(addresses("[a](b\\)c.png) [**x](y)** ](z)](é.png)"), ["b\\)c.png", "y"]);
        assert_eq!(addresses("[![in](a.png)](b.md)"), ["a.png", "b.md"]);
        assert_eq!(addresses("[a][r] [r]\n\n[r]: c.png 'T'\n"), ["c.png"]);
        assert_eq!(addresses("```\n[a](b)\n```\n`[a](b)` \\[a](b)"), [""; 0]);
        assert_eq!(addresses("<p>\n<IMG alt=\"a>b\" SRC='x&amp;y.png'></p>"), ["x&amp;y.png"]);
        assert_eq!(addresses("<p><IMG SRC='x&amp;y.png'><img src=z.png></p>"), ["x&amp;y.png", "z.png"]);
        let text = "<p>\n <img\n\talt=\"the src='no'\"\n  src = 'x.png'\n/>\n</p>\n\nIn <a class=b HREF=\"é.pdf\">é</a> <img src>";
        assert_eq!(addresses(text), ["x.png", "é.pdf"]);
        assert_eq!(addresses("<p><img alt=\"é src=y.png <b = '\n\n<!-- <img src=a.png> --> <hr/> <"), ["a.png"]);
        assert_eq!(addresses("| a |\n|---|\n| [x](y.md) |\n"), ["y.md"]);
    }

    #[test]
    fn percent_codes_go_both_ways() {
        for name in ["a b(1).png", "100%.png", "é#?.png", "plain.png"] {
            assert_eq!(percent_decode(&percent_encode(name)), name);
        }
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        assert_eq!(percent_decode("%ff"), "%ff");
    }

    #[test]
    fn edits_keep_the_text_around_them() {
        let edits = vec![(7..8, "Y".into()), (0..1, String::new()), (0..3, "no".into())];
        assert_eq!(apply("a é b c d", edits), " é b Y d");
    }
}
