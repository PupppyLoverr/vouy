//! Elements, and the text of a page. Everything from the document is escaped here.

use std::borrow::Cow;

/// What is inside an element.
#[derive(Clone, Debug)]
pub enum Kid {
    El(El),
    /// Text that is escaped already.
    Text(String),
}

#[derive(Clone, Debug, Default)]
pub struct El {
    pub tag: &'static str,
    pub class: String,
    pub attrs: Vec<(Cow<'static, str>, String)>,
    pub kids: Vec<Kid>,
}

impl El {
    pub fn new(tag: &'static str) -> Self {
        Self { tag, ..Default::default() }
    }

    pub fn attr(&mut self, name: impl Into<Cow<'static, str>>, value: impl Into<String>) {
        let (name, value) = (name.into(), value.into());
        match self.attrs.iter_mut().find(|a| a.0 == name) {
            Some(a) => a.1 = value,
            None => self.attrs.push((name, value)),
        }
    }

    pub fn write(&self, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth.min(40));
        out.push_str(&pad);
        self.open(out);
        if is_void(self.tag) {
            out.push('\n');
            return;
        }
        if self.kids.iter().any(|k| matches!(k, Kid::El(e) if !is_inline(e.tag))) {
            out.push('\n');
            for k in &self.kids {
                match k {
                    Kid::El(e) => e.write(depth + 1, out),
                    Kid::Text(t) => out.push_str(&format!("{pad}  {t}\n")),
                }
            }
            out.push_str(&pad);
        } else {
            self.kids.iter().for_each(|k| k.inline(out));
        }
        out.push_str(&format!("</{}>\n", self.tag));
    }

    fn open(&self, out: &mut String) {
        out.push_str(&format!("<{}", self.tag));
        if !self.class.is_empty() {
            out.push_str(&format!(" class=\"{}\"", self.class));
        }
        for (name, value) in &self.attrs {
            match value.is_empty() && !matches!(name.as_ref(), "alt" | "href") {
                true => out.push_str(&format!(" {name}")),
                false => out.push_str(&format!(" {name}=\"{}\"", escape(value))),
            }
        }
        out.push('>');
    }
}

impl Kid {
    fn inline(&self, out: &mut String) {
        match self {
            Kid::Text(t) => out.push_str(t),
            Kid::El(e) => {
                e.open(out);
                if !is_void(e.tag) {
                    e.kids.iter().for_each(|k| k.inline(out));
                    out.push_str(&format!("</{}>", e.tag));
                }
            }
        }
    }
}

fn is_void(tag: &str) -> bool {
    matches!(tag, "input" | "img" | "br" | "source" | "hr")
}

fn is_inline(tag: &str) -> bool {
    matches!(tag, "span" | "a" | "br" | "strong" | "em" | "code")
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Text with line breaks.
pub fn lines(s: &str) -> String {
    s.split(['\n', '\u{2028}']).map(escape).collect::<Vec<_>>().join("<br>")
}

/// What the head of a page says.
pub struct Head {
    pub language: String,
    pub title: String,
    pub description: String,
    /// The full address, when the site has one.
    pub address: Option<String>,
    pub share: Option<String>,
    pub icon: Option<String>,
    pub site: String,
    pub color: Option<String>,
    pub dark: bool,
    pub script: bool,
    /// The way from this page back to the folder of the site, such as `../`.
    pub up: String,
    /// The places that forms on this page may send to, as a policy names them.
    pub sends: String,
    /// Title and path of each feed.
    pub feeds: Vec<(String, String)>,
    pub noindex: bool,
    /// The language and full address of this page and its translations.
    pub alternates: Vec<(String, String)>,
}

/// Only files of the site.
const POLICY: &str = "default-src 'none'; img-src 'self' data:; style-src 'self'; font-src 'self'; base-uri 'none'; form-action";

/// Menus, search, filters, pages of lists and larger pictures. It only reads and changes the page it is on.
pub const SCRIPT: &str = include_str!("site.js");

pub fn page(h: &Head, body: &El) -> String {
    let mut out = format!("<!doctype html>\n<html lang=\"{}\">\n<head>\n", escape(&h.language));
    let mut line = |s: String| out.push_str(&format!("  {s}\n"));
    line("<meta charset=\"utf-8\">".into());
    line("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">".into());
    line(format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY} {}{}\">",
        if h.sends.is_empty() { "'none'".into() } else { escape(&h.sends) },
        if h.script { "; script-src 'self'" } else { "" }
    ));
    line(format!("<title>{}</title>", escape(&h.title)));
    let meta = |kind: &str, name: &str, value: &str| format!("<meta {kind}=\"{name}\" content=\"{}\">", escape(value));
    if !h.description.is_empty() {
        line(meta("name", "description", &h.description));
    }
    line(meta("property", "og:title", &h.title));
    line(meta("property", "og:type", "website"));
    if !h.site.is_empty() {
        line(meta("property", "og:site_name", &h.site));
    }
    if !h.description.is_empty() {
        line(meta("property", "og:description", &h.description));
    }
    if let Some(a) = &h.address {
        line(meta("property", "og:url", a));
        line(format!("<link rel=\"canonical\" href=\"{}\">", escape(a)));
    }
    if let Some(s) = &h.share {
        line(meta("property", "og:image", s));
        line(meta("name", "twitter:card", "summary_large_image"));
    } else {
        line(meta("name", "twitter:card", "summary"));
    }
    if h.noindex {
        line(meta("name", "robots", "noindex"));
    }
    for (language, address) in &h.alternates {
        line(format!("<link rel=\"alternate\" hreflang=\"{}\" href=\"{}\">", escape(language), escape(address)));
    }
    if h.dark {
        line(meta("name", "color-scheme", "light dark"));
    }
    if let Some(c) = &h.color {
        line(meta("name", "theme-color", c));
    }
    if let Some(i) = &h.icon {
        line(format!("<link rel=\"icon\" href=\"{}{}\">", h.up, escape(i)));
    }
    for (title, path) in &h.feeds {
        line(format!("<link rel=\"alternate\" type=\"application/rss+xml\" title=\"{}\" href=\"{}{}\">", escape(title), h.up, escape(path)));
    }
    line(format!("<link rel=\"stylesheet\" href=\"{}site.css\">", h.up));
    if h.script {
        line(format!("<script src=\"{}site.js\" defer></script>", h.up));
    }
    out.push_str("</head>\n");
    body.write(0, &mut out);
    out.push_str("</html>\n");
    out
}
