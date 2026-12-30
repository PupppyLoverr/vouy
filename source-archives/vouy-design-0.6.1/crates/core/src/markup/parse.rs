//! Text to a tree of tags. Knows nothing about what the tags mean.

use super::{MAX_DEPTH, MAX_LAYERS, MAX_SOURCE, MarkupError};

#[derive(Clone, Debug, PartialEq)]
pub struct Attr {
    pub name: String,
    /// `None` for a name without a value, as in `absolute`.
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub tag: String,
    pub attrs: Vec<Attr>,
    pub children: Vec<Child>,
    /// The source of an `svg` element, tags included.
    pub raw: Option<String>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Child {
    Element(Element),
    /// Text with its line, spaces as in HTML.
    Text(String, usize),
}

/// Tags that never hold anything, so that `<rect>` needs no end.
const VOID: [&str; 15] = ["rect", "ellipse", "image", "icon", "line", "divider", "spacer", "var", "prop", "path", "br", "input", "polygon", "star", "img"];
/// Tags whose inner spaces belong to the text.
const INLINE: [&str; 11] = ["text", "span", "b", "i", "u", "s", "a", "button", "strong", "em", "label"];

struct Reader<'a> {
    text: &'a str,
    pos: usize,
    line: usize,
    count: usize,
}

pub fn parse(source: &str) -> Result<Vec<Element>, MarkupError> {
    if source.len() > MAX_SOURCE {
        return Err(MarkupError::new(1, format!("The markup is longer than {} KB.", MAX_SOURCE / 1024)));
    }
    let mut r = Reader { text: source, pos: 0, line: 1, count: 0 };
    let mut open: Vec<Element> = vec![Element::default()];
    while !r.rest().is_empty() {
        if !r.rest().starts_with('<') {
            let line = r.line;
            let end = r.rest().find('<').unwrap_or(r.rest().len());
            let text = r.take(end);
            let inline = open.last().is_some_and(|e| INLINE.contains(&e.tag.as_str()));
            if inline || !text.trim().is_empty() {
                let text = decode(text, line)?;
                push(&mut open, Child::Text(text, line));
            }
            continue;
        }
        if r.rest().starts_with("<!--") {
            let line = r.line;
            let end = r.rest().find("-->").ok_or_else(|| MarkupError::new(line, "This comment has no end. It needs \"-->\"."))?;
            r.take(end + 3);
            continue;
        }
        if r.rest().starts_with("<!") || r.rest().starts_with("<?") {
            let line = r.line;
            let end = r.rest().find('>').ok_or_else(|| MarkupError::new(line, "This tag has no end."))?;
            r.take(end + 1);
            continue;
        }
        if r.rest().starts_with("</") {
            r.close(&mut open)?;
            continue;
        }
        r.open(&mut open)?;
    }
    if open.len() > 1 {
        let last = &open[open.len() - 1];
        return Err(MarkupError::new(last.line, format!("<{0}> is not closed. It needs </{0}>.", last.tag)));
    }
    let root = open.pop().unwrap_or_default();
    let mut out = Vec::new();
    for child in root.children {
        match child {
            Child::Element(e) => out.push(e),
            Child::Text(text, line) => return Err(MarkupError::new(line, format!("\"{}\" is outside of any tag. Put it in <text>.", short(&text)))),
        }
    }
    if out.is_empty() { Err(MarkupError::new(1, "The markup is empty. It needs at least one tag, such as <col>.")) } else { Ok(out) }
}

fn push(open: &mut [Element], child: Child) {
    if let Some(e) = open.last_mut() {
        e.children.push(child);
    }
}

pub fn short(text: &str) -> String {
    let text = text.trim();
    let mut out: String = text.chars().take(30).collect();
    if out.len() < text.len() {
        out.push_str("...");
    }
    out
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    fn take(&mut self, len: usize) -> &'a str {
        let out = &self.text[self.pos..self.pos + len];
        self.line += out.bytes().filter(|b| *b == b'\n').count();
        self.pos += len;
        out
    }

    fn spaces(&mut self) {
        let rest = self.rest();
        self.take(rest.len() - rest.trim_start().len());
    }

    fn name(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.' | '@'))).unwrap_or(rest.len());
        self.take(end)
    }

    fn close(&mut self, open: &mut Vec<Element>) -> Result<(), MarkupError> {
        let line = self.line;
        self.take(2);
        let tag = self.name().to_ascii_lowercase();
        self.spaces();
        if !self.rest().starts_with('>') {
            return Err(MarkupError::new(line, format!("</{tag} needs a \">\".")));
        }
        self.take(1);
        if VOID.contains(&tag.as_str()) {
            return Ok(());
        }
        let top = open.last().filter(|_| open.len() > 1);
        match top {
            Some(e) if e.tag == tag => {}
            Some(e) => {
                return Err(MarkupError::new(line, format!("</{tag}> does not fit. <{0}> from line {1} is still open and needs </{0}>.", e.tag, e.line)));
            }
            None => return Err(MarkupError::new(line, format!("</{tag}> closes nothing."))),
        }
        if let Some(done) = open.pop() {
            push(open, Child::Element(done));
        }
        Ok(())
    }

    fn open(&mut self, open: &mut Vec<Element>) -> Result<(), MarkupError> {
        let line = self.line;
        self.take(1);
        let tag = self.name().to_ascii_lowercase();
        if tag.is_empty() {
            return Err(MarkupError::new(line, "\"<\" needs the name of a tag after it. In a text write &lt;."));
        }
        self.count += 1;
        if self.count > MAX_LAYERS {
            return Err(MarkupError::new(line, format!("The markup has more than {MAX_LAYERS} tags. Write it in parts.")));
        }
        let mut e = Element { tag, line, ..Default::default() };
        let mut done = false;
        loop {
            self.spaces();
            let rest = self.rest();
            if rest.starts_with("/>") {
                self.take(2);
                done = true;
                break;
            }
            if rest.starts_with('>') {
                self.take(1);
                break;
            }
            if rest.is_empty() {
                return Err(MarkupError::new(line, format!("<{} has no end. It needs a \">\".", e.tag)));
            }
            if e.attrs.len() >= MAX_ATTRIBUTES {
                return Err(MarkupError::new(self.line, format!("<{}> has more than {MAX_ATTRIBUTES} attributes.", e.tag)));
            }
            let attr = self.attr(&e.tag)?;
            if e.attrs.iter().any(|a| a.name == attr.name) {
                return Err(MarkupError::new(self.line, format!("<{}> has \"{}\" twice.", e.tag, attr.name)));
            }
            e.attrs.push(attr);
        }
        if e.tag == "svg" && !done {
            let end = self.rest().find("</svg>").ok_or_else(|| MarkupError::new(line, "<svg> is not closed. It needs </svg>."))?;
            let inside = self.take(end + 6);
            e.raw = Some(format!("{}{inside}", svg_head(&e.attrs)));
            done = true;
        }
        if done || VOID.contains(&e.tag.as_str()) {
            push(open, Child::Element(e));
        } else if open.len() > MAX_DEPTH {
            return Err(MarkupError::new(line, format!("The tags are nested more than {MAX_DEPTH} deep.")));
        } else {
            open.push(e);
        }
        Ok(())
    }

    fn attr(&mut self, tag: &str) -> Result<Attr, MarkupError> {
        let line = self.line;
        let name = self.name().to_ascii_lowercase();
        if name.is_empty() {
            let found = self.rest().chars().next().unwrap_or(' ');
            return Err(MarkupError::new(line, format!("<{tag}> has \"{found}\" where the name of an attribute was expected.")));
        }
        self.spaces();
        if !self.rest().starts_with('=') {
            return Ok(Attr { name, value: None });
        }
        self.take(1);
        self.spaces();
        let rest = self.rest();
        let value = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let end = rest[1..].find(q).ok_or_else(|| MarkupError::new(line, format!("The value of \"{name}\" has no closing {q}.")))?;
                let value = self.take(end + 2);
                &value[1..=end]
            }
            // JSX: gap={16}
            Some('{') => {
                let end = rest.find('}').ok_or_else(|| MarkupError::new(line, format!("The value of \"{name}\" has no closing }}.")))?;
                let value = self.take(end + 1);
                value[1..end].trim().trim_matches(['"', '\''])
            }
            _ => {
                let end = rest.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(rest.len());
                let end = if rest[..end].ends_with('/') && rest[end..].starts_with('>') { end - 1 } else { end };
                self.take(end)
            }
        };
        Ok(Attr { name, value: Some(unmark(&decode(value, line)?)) })
    }
}

/// The first tag of a drawing, with the quotes and capitals that SVG insists on.
fn svg_head(attrs: &[Attr]) -> String {
    let mut out = "<svg".to_string();
    for a in attrs {
        let name = match a.name.as_str() {
            "viewbox" => "viewBox",
            "preserveaspectratio" => "preserveAspectRatio",
            name => name,
        };
        let value = a.value.as_deref().unwrap_or_default().replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
        out.push_str(&format!(" {name}=\"{value}\""));
    }
    out + ">"
}

const ENTITIES: [(&str, &str); 16] = [
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", "\u{a0}"),
    ("copy", "\u{a9}"),
    ("middot", "\u{b7}"),
    ("bull", "\u{2022}"),
    ("hellip", "\u{2026}"),
    ("ndash", "\u{2013}"),
    ("mdash", "\u{2014}"),
    ("larr", "\u{2190}"),
    ("rarr", "\u{2192}"),
    ("times", "\u{d7}"),
    ("euro", "\u{20ac}"),
];

/// Resolves entities. An "&" that starts none is itself.
fn decode(text: &str, line: usize) -> Result<String, MarkupError> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let end = rest.bytes().take(10).position(|b| b == b';');
        let Some(name) = end.map(|e| &rest[..e]) else {
            out.push('&');
            continue;
        };
        if let Some(code) = name.strip_prefix('#') {
            let code = code.strip_prefix(['x', 'X']).map_or_else(|| code.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
            let c = code.and_then(char::from_u32).filter(|c| *c == '\n' || *c == '\t' || !c.is_control());
            // Marked, so that spaces written this way are kept.
            match c.ok_or_else(|| MarkupError::new(line, format!("&{name}; is not a character.")))? {
                ' ' => out.push(KEPT_SPACE),
                '\n' => out.push(KEPT_LINE),
                '\t' => out.push(KEPT_TAB),
                c => out.push(c),
            }
        } else if let Some((_, c)) = ENTITIES.iter().find(|(n, _)| *n == name) {
            out.push_str(c);
        } else {
            out.push('&');
            continue;
        }
        rest = &rest[name.len() + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// More than any tag has a use for.
const MAX_ATTRIBUTES: usize = 200;

pub const KEPT_SPACE: char = '\u{fdd0}';
pub const KEPT_LINE: char = '\u{fdd1}';
pub const KEPT_TAB: char = '\u{fdd2}';

pub fn unmark(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            KEPT_SPACE => ' ',
            KEPT_LINE => '\n',
            KEPT_TAB => '\t',
            c => c,
        })
        .collect()
}

/// The inverse of [`decode`] for a value in double quotes.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The inverse of [`decode`] for text between tags, where runs of spaces would become one.
pub fn escape(text: &str, first: bool, last: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space_before = first;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        // Spaces before a new line or at the end would go.
        let ends = chars.peek().map_or(last, |next| *next == '\n');
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push_str("<br/>"),
            ' ' if space_before || ends => out.push_str("&#32;"),
            '\t' => out.push_str("&#9;"),
            c if c.is_control() => {}
            c if c.is_whitespace() && c != ' ' && c != '\u{a0}' => out.push_str(&format!("&#{};", u32::from(c))),
            c => out.push(c),
        }
        space_before = c == ' ' || c == '\n';
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fails(text: &str) -> String {
        parse(text).unwrap_err().to_string()
    }

    #[test]
    fn reads_tags_attributes_and_text() {
        let e = parse("<col p=24 gap='8' name=\"A &amp; B\" clip>\n <rect w=10>\n <text>Hi &lt;you></text><!-- no --></col>").unwrap();
        assert_eq!(e.len(), 1);
        let value = |i: usize| e[0].attrs[i].value.as_deref();
        assert_eq!([value(0), value(1), value(2), value(3)], [Some("24"), Some("8"), Some("A & B"), None]);
        let [Child::Element(rect), Child::Element(text)] = e[0].children.as_slice() else { panic!("{e:?}") };
        assert_eq!((rect.tag.as_str(), rect.line, text.line), ("rect", 2, 3));
        assert_eq!(text.children, [Child::Text("Hi <you>".into(), 3)]);
    }

    #[test]
    fn unquoted_values_may_touch_the_end() {
        let e = parse("<rect w=10 h=4/><rect fill=#fff></rect><col gap={12}></col>").unwrap();
        assert_eq!(e.iter().map(|e| e.attrs.last().unwrap().value.clone().unwrap()).collect::<Vec<_>>(), ["4", "#fff", "12"]);
    }

    #[test]
    fn svg_is_kept_as_it_is() {
        let e = parse("<row><svg viewBox=\"0 0 1 1\"><path d=\"M0 0\"></path></svg></row>").unwrap();
        let Child::Element(svg) = &e[0].children[0] else { panic!() };
        assert_eq!(svg.raw.as_deref(), Some("<svg viewBox=\"0 0 1 1\"><path d=\"M0 0\"></path></svg>"));
    }

    #[test]
    fn mistakes_name_their_line() {
        assert_eq!(fails("<col>\n<row>\n</col>"), "Line 3: </col> does not fit. <row> from line 2 is still open and needs </row>.");
        assert_eq!(fails("<col>"), "Line 1: <col> is not closed. It needs </col>.");
        assert_eq!(fails("</col>"), "Line 1: </col> closes nothing.");
        assert_eq!(fails("<col p=\"1>"), "Line 1: The value of \"p\" has no closing \".");
        assert_eq!(fails("<col p=1 p=2/>"), "Line 1: <col> has \"p\" twice.");
        assert!(fails("hello").contains("outside of any tag"));
        assert!(fails("").contains("empty"));
        assert!(fails(&"<col>".repeat(MAX_DEPTH + 5)).contains("deep"));
        assert!(fails(&"<rect/>".repeat(MAX_LAYERS + 1)).contains("in parts"));
        assert!(fails("<text>&#0;</text>").contains("not a character"));
    }

    #[test]
    fn any_text_is_refused_or_read() {
        let parts = ["<", ">", "/", "col", " ", "=", "\"", "'", "&", "#", ";", "é", "<!--", "-->", "svg", "\n", "{", "}", "</", "text"];
        let mut seed = 7_u64;
        for _ in 0..3000 {
            let text: String = (0..12)
                .map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    parts[(seed >> 33) as usize % parts.len()]
                })
                .collect();
            let _ = parse(&text);
        }
    }
}
