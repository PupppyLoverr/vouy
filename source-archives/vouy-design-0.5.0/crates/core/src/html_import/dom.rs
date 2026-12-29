//! A tolerant reader for HTML. Elements stand in one list and point at each other by index.

use super::{MAX_DEPTH, MAX_ELEMENTS};

#[derive(Clone, Debug, PartialEq)]
pub enum Child {
    Element(usize),
    Text(String),
}

#[derive(Clone, Debug, Default)]
pub struct Element {
    pub tag: String,
    pub id: String,
    pub classes: Vec<String>,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Child>,
    pub parent: Option<usize>,
    /// Place among the elements of the parent, from 0, and the same among those with its tag.
    pub index: usize,
    pub index_of_type: usize,
    /// The source of an `svg` element, tags included, and the content of a `style` element.
    pub raw: String,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    pub fn elements(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.children.iter().filter_map(|c| if let Child::Element(e) = c { Some(*e) } else { None })
    }
}

#[derive(Default)]
pub struct Dom {
    /// The first one holds the whole page.
    pub all: Vec<Element>,
    pub scripts: usize,
    /// Whether a script of Tailwind CSS makes the rules for this page.
    pub tailwind: bool,
    /// Elements that did not fit into the limits.
    pub cut: usize,
}

const VOID: [&str; 14] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
const CLOSES_P: [&str; 27] = [
    "address",
    "article",
    "aside",
    "blockquote",
    "details",
    "div",
    "dl",
    "fieldset",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "ul",
];
const MAX_ATTRIBUTES: usize = 200;

/// What an opening tag ends without saying so, and the elements that stop the search for it.
fn implied(tag: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match tag {
        "li" => (&["li"], &["ul", "ol"]),
        "dt" | "dd" => (&["dt", "dd"], &["dl"]),
        "option" => (&["option"], &["select"]),
        "tr" => (&["tr"], &["table"]),
        "td" | "th" => (&["td", "th"], &["tr", "table"]),
        "tbody" | "tfoot" | "thead" => (&["thead", "tbody", "tfoot"], &["table"]),
        t if CLOSES_P.contains(&t) => (&["p"], &["button", "div", "section", "article", "li", "td", "a"]),
        _ => (&[], &[]),
    }
}

/// The place of `needle` in lower case, whatever the case in `text`.
fn find_plain(text: &str, needle: &str) -> Option<usize> {
    text.as_bytes().windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

pub fn parse(source: &str) -> Dom {
    let mut dom = Dom { all: vec![Element { tag: "html".into(), ..Default::default() }], ..Default::default() };
    let mut open = vec![0_usize];
    let mut rest = source;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            dom.text(&open, rest);
            break;
        };
        if at > 0 {
            dom.text(&open, &rest[..at]);
            rest = &rest[at..];
        }
        let past = |end: &str| rest.find(end).map_or("", |i| &rest[i + end.len()..]);
        if rest.starts_with("<!--") {
            rest = past("-->");
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = past(">");
        } else if let Some(after) = rest.strip_prefix("</") {
            let end = after.find('>').unwrap_or(after.len());
            let tag = after[..end].trim().to_ascii_lowercase();
            rest = after.get(end + 1..).unwrap_or("");
            // Not further out than the cell or list that holds it, and never the page.
            if let Some(i) = open.iter().rposition(|e| dom.all[*e].tag == tag).filter(|i| *i > 0) {
                open.truncate(i);
            }
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            rest = dom.open(&mut open, rest);
        } else {
            dom.text(&open, "<");
            rest = &rest[1..];
        }
    }
    dom
}

impl Dom {
    fn text(&mut self, open: &[usize], text: &str) {
        let Some(top) = open.last() else { return };
        let text = decode(text);
        match self.all[*top].children.last_mut() {
            Some(Child::Text(t)) => t.push_str(&text),
            _ => self.all[*top].children.push(Child::Text(text)),
        }
    }

    pub fn push(&mut self, parent: usize, mut e: Element) -> usize {
        let id = self.all.len();
        let before = self.all[parent].elements().next_back();
        e.index = before.map_or(0, |b| self.all[b].index + 1);
        // Counting by tag looks back over a bounded number of elements.
        e.index_of_type = self.all[parent].elements().rev().take(200).find(|s| self.all[*s].tag == e.tag).map_or(0, |s| self.all[s].index_of_type + 1);
        e.parent = Some(parent);
        self.all.push(e);
        self.all[parent].children.push(Child::Element(id));
        id
    }

    fn open<'a>(&mut self, open: &mut Vec<usize>, source: &'a str) -> &'a str {
        let body = &source[1..];
        let end = body.find(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).unwrap_or(body.len());
        let tag = body[..end].to_ascii_lowercase();
        let (attrs, after, closed) = attributes(&body[end..]);
        let mut rest = after;
        let mut e = Element { tag: tag.clone(), ..Default::default() };
        for (name, value) in attrs {
            match name.as_str() {
                "id" => e.id = value.trim().into(),
                "class" => e.classes = value.split_ascii_whitespace().take(300).map(String::from).collect(),
                _ => {}
            }
            e.attrs.push((name, value));
        }
        match tag.as_str() {
            "html" | "body" if self.all[0].tag == "html" => {
                let known = if tag == "html" { Some(0) } else { self.all.iter().position(|x| x.tag == "body") };
                if let Some(i) = known {
                    if self.all[i].attrs.is_empty() {
                        let x = &mut self.all[i];
                        (x.id, x.classes, x.attrs) = (e.id, e.classes, e.attrs);
                    }
                    return rest;
                }
                open.truncate(1);
            }
            "script" | "style" | "textarea" | "title" | "noscript" | "template" | "iframe" | "svg" | "math" if !closed => {
                let head = source.len() - rest.len();
                let (inside, after) = if tag == "svg" { svg_end(rest) } else { raw_end(rest, &tag) };
                rest = after;
                match tag.as_str() {
                    "script" => {
                        self.scripts += 1;
                        self.tailwind |= e.attr("src").is_some_and(|s| s.contains("tailwind"));
                        return rest;
                    }
                    "svg" => {
                        e.raw = format!("{}{inside}</svg>", &source[..head]);
                    }
                    "textarea" | "title" => e.children.push(Child::Text(decode(inside))),
                    _ => {
                        self.tailwind |= tag == "style" && (inside.contains("@tailwind ") || inside.contains("@import \"tailwindcss"));
                        e.raw = inside.into();
                    }
                }
                self.add(open, e, false);
                return rest;
            }
            _ => {}
        }
        let (ends, stops) = implied(&tag);
        if !ends.is_empty()
            && let Some(i) = open
                .iter()
                .enumerate()
                .skip(1)
                .rev()
                .take_while(|(_, x)| !stops.contains(&self.all[**x].tag.as_str()))
                .find(|(_, x)| ends.contains(&self.all[**x].tag.as_str()))
                .map(|(i, _)| i)
        {
            open.truncate(i);
        }
        let holds = !(closed && !matches!(tag.as_str(), "div" | "span" | "p" | "a")) && !VOID.contains(&tag.as_str());
        let field = if tag == "input" { shown(&e) } else { None };
        let before = self.all.len();
        self.add(open, e, holds);
        if let Some((text, hint)) = field.filter(|_| self.all.len() > before) {
            if hint {
                self.push(before, Element { tag: "placeholder".into(), children: vec![Child::Text(text)], ..Default::default() });
            } else {
                self.all[before].children.push(Child::Text(text));
            }
        }
        rest
    }

    fn add(&mut self, open: &mut Vec<usize>, e: Element, holds: bool) {
        if self.all.len() >= MAX_ELEMENTS || open.len() > MAX_DEPTH {
            self.cut += 1;
            return;
        }
        let id = self.push(open.last().copied().unwrap_or(0), e);
        if holds {
            open.push(id);
        }
    }
}

/// The text that a field shows, and whether it is only a hint.
fn shown(e: &Element) -> Option<(String, bool)> {
    let kind = e.attr("type").unwrap_or("text").to_ascii_lowercase();
    if matches!(kind.as_str(), "checkbox" | "radio" | "hidden" | "range" | "color" | "file" | "image") {
        return None;
    }
    let get = |n: &str| e.attr(n).filter(|v| !v.trim().is_empty()).map(String::from);
    let dots = |t: String| if kind == "password" { "•".repeat(t.chars().count().min(40)) } else { t };
    get("value").map(|t| (dots(t), false)).or(get("placeholder").map(|t| (t, true)))
}

fn raw_end<'a>(text: &'a str, tag: &str) -> (&'a str, &'a str) {
    let Some(at) = find_plain(text, &format!("</{tag}")) else { return (text, "") };
    let after = &text[at..];
    (&text[..at], after.find('>').map_or("", |i| &after[i + 1..]))
}

/// Looks no further than the next tag, so that many open ones do not take long.
fn closes_itself(tag: &str) -> bool {
    tag[1..].find(['<', '>']).is_some_and(|i| tag[..i + 1].ends_with('/'))
}

/// Drawings can hold drawings.
fn svg_end(text: &str) -> (&str, &str) {
    let (mut depth, mut at) = (1, 0);
    while let Some(i) = text[at..].find('<') {
        at += i;
        let here = &text[at..];
        if here.get(..5).is_some_and(|t| t.eq_ignore_ascii_case("</svg")) {
            depth -= 1;
            if depth == 0 {
                return (&text[..at], here.find('>').map_or("", |i| &here[i + 1..]));
            }
        } else if here.get(..4).is_some_and(|t| t.eq_ignore_ascii_case("<svg")) && !closes_itself(here) {
            depth += 1;
        }
        at += 1;
    }
    (text, "")
}

/// The attributes up to the end of the tag, what follows it, and whether it ended with `/>`.
pub fn attributes(text: &str) -> (Vec<(String, String)>, &str, bool) {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("/>") {
            return (out, after, true);
        }
        if let Some(after) = rest.strip_prefix('>') {
            return (out, after, false);
        }
        if rest.is_empty() {
            return (out, rest, false);
        }
        if let Some(after) = rest.strip_prefix(['/', '=']) {
            rest = after;
            continue;
        }
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/')).unwrap_or(rest.len());
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (v, next) = match after.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let inside = &after[1..];
                    let end = inside.find(q).unwrap_or(inside.len());
                    (&inside[..end], inside.get(end + 1..).unwrap_or(""))
                }
                _ => after.split_at(after.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(after.len())),
            };
            value = decode(v);
            rest = next;
        }
        if out.len() < MAX_ATTRIBUTES && !out.iter().any(|(n, _)| *n == name) {
            out.push((name, value));
        }
    }
}

const NAMED: [(&str, &str); 44] = [
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", "\u{a0}"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("hellip", "…"),
    ("mdash", "\u{2014}"),
    ("ndash", "–"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("lsaquo", "‹"),
    ("rsaquo", "›"),
    ("bull", "•"),
    ("middot", "·"),
    ("times", "×"),
    ("divide", "÷"),
    ("deg", "°"),
    ("plusmn", "±"),
    ("euro", "€"),
    ("pound", "£"),
    ("yen", "¥"),
    ("cent", "¢"),
    ("sect", "§"),
    ("para", "¶"),
    ("larr", "←"),
    ("rarr", "→"),
    ("uarr", "↑"),
    ("darr", "↓"),
    ("harr", "↔"),
    ("check", "✓"),
    ("star", "☆"),
    ("starf", "★"),
    ("hearts", "♥"),
    ("infin", "∞"),
    ("ensp", "\u{2002}"),
    ("emsp", "\u{2003}"),
];

pub fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let found = end.and_then(|end| {
            let name = &rest[1..end];
            let code = match name.strip_prefix('#') {
                Some(n) => match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => n.parse().ok(),
                },
                None => return NAMED.iter().find(|(n, _)| *n == name).map(|(_, v)| (v.to_string(), end)),
            };
            code.and_then(char::from_u32).filter(|c| !c.is_control() || *c == '\n').map(|c| (c.to_string(), end))
        });
        match found {
            Some((text, end)) => {
                out.push_str(&text);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(dom: &Dom, e: usize) -> String {
        let x = &dom.all[e];
        let inside: String = x.children.iter().map(|c| if let Child::Element(e) = c { show(dom, *e) } else { "t".into() }).collect();
        format!("{}({inside})", x.tag)
    }

    #[test]
    fn sloppy_pages_make_a_tree() {
        let dom = parse("<!doctype html><html lang=en><body><ul><li>a<li>b</ul><p>x<p>y<div>z</span></div><br><img src=a.png>");
        assert_eq!(show(&dom, 0), "html(body(ul(li(t)li(t))p(t)p(t)div(t)br()img()))");
        assert_eq!(dom.all[0].attr("lang"), Some("en"));
        assert_eq!(show(&parse("a < b <"), 0), "html(t)");
        assert_eq!(decode("a &amp; b &#x41;&nbsp;&bogus; &"), "a & b A\u{a0}&bogus; &");
    }

    #[test]
    fn raw_parts_are_kept_apart() {
        let dom = parse("<script>if (a < b) '<p>'</script><svg viewBox='0 0 1 1'><svg/><path d='M0 0'/></svg><style>a > b {}</style><p>x");
        assert_eq!((show(&dom, 0).as_str(), dom.scripts), ("html(svg()style()p(t))", 1));
        assert_eq!(dom.all[1].raw, "<svg viewBox='0 0 1 1'><svg/><path d='M0 0'/></svg>");
        assert_eq!(dom.all[2].raw, "a > b {}");
    }

    #[test]
    fn hostile_nesting_is_cut() {
        let dom = parse(&"<div>".repeat(100_000));
        assert!(dom.all.len() <= MAX_DEPTH + 2 && dom.cut > 0);
        parse(&"<svg".repeat(500_000));
        for bad in ["<", "<a", "<a b=\"", "</", "<svg", "<!--", "<svg><", "<é>", "&#xFFFFFFFF;", "<style>é"] {
            parse(bad);
        }
    }
}
