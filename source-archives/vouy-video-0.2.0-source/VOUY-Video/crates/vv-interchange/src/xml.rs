//! A small element tree over quick-xml, and a writer that keeps the order of children.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

const MAX_DEPTH: usize = 200;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct El {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<El>,
    /// All text inside this element, without the text of its children.
    pub text: String,
    /// Text runs with the number of children that came before each one.
    pub runs: Vec<(usize, String)>,
}

impl El {
    pub fn new(name: &str) -> El {
        El { name: name.into(), ..El::default() }
    }

    /// An element that holds only text.
    pub fn leaf(name: &str, text: impl ToString) -> El {
        El { name: name.into(), text: text.to_string(), ..El::default() }
    }

    pub fn set(mut self, key: &str, value: impl ToString) -> El {
        self.attrs.push((key.into(), value.to_string()));
        self
    }

    pub fn set_if(self, on: bool, key: &str, value: impl ToString) -> El {
        if on { self.set(key, value) } else { self }
    }

    pub fn with(mut self, child: El) -> El {
        self.children.push(child);
        self
    }

    pub fn add(&mut self, child: El) -> &mut El {
        self.children.push(child);
        self
    }

    pub fn add_leaf(&mut self, name: &str, text: impl ToString) -> &mut El {
        self.add(El::leaf(name, text))
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn child(&self, name: &str) -> Option<&El> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a El> {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Follows a path such as `media/video/track`.
    pub fn at(&self, path: &str) -> Option<&El> {
        path.split('/').try_fold(self, |e, n| e.child(n))
    }

    /// Trimmed text of a child. Empty counts as absent.
    pub fn value(&self, path: &str) -> Option<&str> {
        self.at(path).map(|e| e.text.trim()).filter(|t| !t.is_empty())
    }

    /// Visits this element and everything below it.
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a El)) {
        f(self);
        self.children.iter().for_each(|c| c.walk(f));
    }

    /// Text of this element and its children, in reading order.
    pub fn full_text(&self) -> String {
        let mut out = String::new();
        let mut runs = self.runs.iter().peekable();
        for i in 0..=self.children.len() {
            while let Some((_, t)) = runs.next_if(|(at, _)| *at == i) {
                out.push_str(t);
            }
            if let Some(c) = self.children.get(i) {
                out.push_str(&c.full_text());
            }
        }
        out
    }

    pub fn write(&self, out: &mut String, depth: usize) {
        let pad = "    ".repeat(depth);
        out.push_str(&pad);
        out.push('<');
        out.push_str(&self.name);
        for (k, v) in &self.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            escape(v, true, out);
            out.push('"');
        }
        if self.children.is_empty() && self.text.is_empty() {
            out.push_str("/>\n");
            return;
        }
        out.push('>');
        escape(&self.text, false, out);
        if !self.children.is_empty() {
            // Mixed content must not gain white space.
            let inline = !self.text.is_empty() || self.name == "text";
            if inline {
                for c in &self.children {
                    let mut s = String::new();
                    c.write(&mut s, 0);
                    out.push_str(s.trim_end_matches('\n'));
                }
            } else {
                out.push('\n');
                self.children.iter().for_each(|c| c.write(out, depth + 1));
                out.push_str(&pad);
            }
        }
        out.push_str("</");
        out.push_str(&self.name);
        out.push_str(">\n");
    }

    /// The whole document.
    pub fn document(&self, doctype: &str) -> String {
        let mut s = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE {doctype}>\n");
        self.write(&mut s, 0);
        s
    }
}

fn escape(t: &str, attribute: bool, out: &mut String) {
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\n' | '\t' if attribute => out.push_str(&format!("&#{};", c as u32)),
            '\r' => out.push_str("&#13;"),
            // Not allowed in XML 1.0, not even escaped.
            '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
}

fn open(e: &BytesStart, at: impl Fn() -> String) -> Result<El, String> {
    let mut el = El::new(&String::from_utf8_lossy(e.name().as_ref()));
    for a in e.attributes().with_checks(false) {
        let a = a.map_err(|x| format!("{x} {}", at()))?;
        let raw = String::from_utf8_lossy(&a.value).into_owned();
        let value = a.normalized_value(XmlVersion::Implicit1_0).map(|v| v.into_owned()).unwrap_or(raw);
        el.attrs.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), value));
    }
    Ok(el)
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => None,
    }
}

/// Reads a document. Entities from a DTD are never expanded.
pub fn parse(text: &str) -> Result<El, String> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let mut reader = Reader::from_str(text);
    reader.config_mut().check_end_names = true;
    let mut stack: Vec<El> = vec![];
    let mut root: Option<El> = None;
    let line = |pos: u64| format!("on line {}", text.as_bytes()[..(pos as usize).min(text.len())].iter().filter(|b| **b == b'\n').count() + 1);
    let push_text = |stack: &mut Vec<El>, t: &str| {
        if let Some(top) = stack.last_mut() {
            top.text.push_str(t);
            let n = top.children.len();
            match top.runs.last_mut() {
                Some((at, s)) if *at == n => s.push_str(t),
                _ => top.runs.push((n, t.into())),
            }
        }
    };
    loop {
        let event = reader.read_event().map_err(|e| format!("{e} ({})", line(reader.error_position())))?;
        let pos = reader.buffer_position();
        let mut close = false;
        match event {
            Event::Start(e) => {
                if stack.is_empty() && root.is_some() {
                    return Err(format!("it has a second top element {}", line(pos)));
                }
                if stack.len() >= MAX_DEPTH {
                    return Err(format!("it is nested too deeply {}", line(pos)));
                }
                stack.push(open(&e, || line(pos))?);
            }
            Event::Empty(e) => {
                if stack.is_empty() && root.is_some() {
                    return Err(format!("it has a second top element {}", line(pos)));
                }
                stack.push(open(&e, || line(pos))?);
                close = true;
            }
            Event::End(_) => close = true,
            Event::Text(t) => {
                let t = t.decode().map_err(|e| e.to_string())?;
                push_text(&mut stack, &t.replace("\r\n", "\n"));
            }
            Event::CData(t) => push_text(&mut stack, &String::from_utf8_lossy(&t)),
            Event::GeneralRef(r) => {
                let name = String::from_utf8_lossy(&r).into_owned();
                let c = r.resolve_char_ref().ok().flatten().or_else(|| entity(&name));
                match c {
                    Some(c) => push_text(&mut stack, c.encode_utf8(&mut [0; 4])),
                    None => push_text(&mut stack, &format!("&{name};")),
                }
            }
            Event::Eof => break,
            _ => {}
        }
        if close {
            let Some(done) = stack.pop() else { return Err(format!("a tag closes that was never opened {}", line(pos))) };
            match stack.last_mut() {
                Some(p) => p.children.push(done),
                None => root = Some(done),
            }
        }
    }
    if let Some(e) = stack.last() {
        return Err(format!("the file ends inside <{}>", e.name));
    }
    root.ok_or_else(|| "it has no content".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_reads_back() {
        let nasty = "Tom & \"Jerry\" <b>'x'</b> 漢字 🎬\nline\ttab";
        let e = El::new("a").set("name", nasty).with(El::leaf("b", nasty)).with(El::leaf("c", "bell\u{7}"));
        let doc = e.document("a");
        let back = parse(&doc).unwrap();
        assert_eq!(back.attr("name"), Some(nasty));
        assert_eq!(back.value("b"), Some(nasty));
        assert_eq!(back.value("c"), Some("bell"));
    }

    #[test]
    fn mixed_text_keeps_its_order() {
        let e = parse("<text>one <s>two</s> three<s/>&amp;<![CDATA[<4>]]>&#8364;</text>").unwrap();
        assert_eq!(e.full_text(), "one two three&<4>€");
    }

    #[test]
    fn explains_broken_files() {
        for (t, want) in
            [("<a><b></a>", ""), ("<a>", "ends inside <a>"), ("", "no content"), ("<a/><b/>", "second top element"), ("</a>", ""), ("<a b=c/>", "")]
        {
            let e = parse(t).unwrap_err();
            assert!(e.contains(want), "{t}: {e}");
        }
        let deep = "<a>".repeat(5000);
        assert!(parse(&deep).unwrap_err().contains("too deeply"));
        let bomb = "<!DOCTYPE a [<!ENTITY x \"yyyy\"><!ENTITY z \"&x;&x;\">]><a>&z;</a>";
        assert_eq!(parse(bomb).unwrap().text, "&z;");
    }
}
