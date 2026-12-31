use std::path::Path;

use serde_json::{Value, json};

use super::ext;

const SHAPES: [&str; 9] = ["rect", "circle", "ellipse", "path", "polygon", "polyline", "line", "text", "image"];
const HIDDEN: [&str; 10] = ["defs", "clippath", "mask", "lineargradient", "radialgradient", "pattern", "symbol", "style", "script", "metadata"];

struct Tag {
    name: String,
    start: usize,
    end: usize,
    closing: bool,
    alone: bool,
}

fn tags(s: &str) -> Vec<Tag> {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while let Some(off) = s[i..].find('<') {
        let start = i + off;
        if s[start..].starts_with("<!--") {
            i = s[start..].find("-->").map_or(s.len(), |e| start + e + 3);
            continue;
        }
        if s[start..].starts_with("<![CDATA[") {
            i = s[start..].find("]]>").map_or(s.len(), |e| start + e + 3);
            continue;
        }
        let mut j = start + 1;
        let mut quote = 0u8;
        while j < b.len() && (quote != 0 || b[j] != b'>') {
            if quote == 0 && (b[j] == b'"' || b[j] == b'\'') {
                quote = b[j];
            } else if b[j] == quote {
                quote = 0;
            }
            j += 1;
        }
        if j >= b.len() {
            break;
        }
        let inner = &s[start + 1..j];
        let closing = inner.starts_with('/');
        let name: String = inner.trim_start_matches('/').chars().take_while(|c| c.is_alphanumeric() || *c == ':' || *c == '-').collect();
        if !name.is_empty() && !inner.starts_with('?') && !inner.starts_with('!') {
            out.push(Tag { name: name.to_lowercase(), start, end: j + 1, closing, alone: inner.ends_with('/') });
        }
        i = j + 1;
    }
    out
}

fn attr<'a>(tag: &'a str, key: &str) -> Option<(usize, &'a str)> {
    let b = tag.as_bytes();
    let mut from = 0;
    while let Some(off) = tag[from..].find(key) {
        let at = from + off;
        from = at + key.len();
        let before_ok = at > 0 && b[at - 1].is_ascii_whitespace();
        let rest = tag[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let rest = rest[1..].trim_start();
        let q = rest.chars().next()?;
        if q != '"' && q != '\'' {
            continue;
        }
        let begin = tag.len() - rest.len() + 1;
        let end = tag[begin..].find(q)? + begin;
        return Some((begin, &tag[begin..end]));
    }
    None
}

fn style_fill(tag: &str) -> Option<String> {
    let (_, style) = attr(tag, "style")?;
    style.split(';').find_map(|p| p.split_once(':').filter(|(k, _)| k.trim() == "fill").map(|(_, v)| v.trim().to_string()))
}

fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in s.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&").split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Layer {
    tag: String,
    open: (usize, usize),
    inner: Option<(usize, usize)>,
}

fn layers(s: &str) -> Vec<Layer> {
    let all = tags(s);
    let (mut out, mut hidden) = (vec![], 0usize);
    for (n, t) in all.iter().enumerate() {
        if HIDDEN.contains(&t.name.as_str()) && !t.alone {
            if t.closing { hidden = hidden.saturating_sub(1) } else { hidden += 1 }
            continue;
        }
        if hidden > 0 || t.closing || !SHAPES.contains(&t.name.as_str()) {
            continue;
        }
        let inner = (t.name == "text" && !t.alone).then(|| {
            let mut depth = 0;
            all[n + 1..].iter().find(|c| {
                if c.name == "text" {
                    if c.closing && depth == 0 {
                        return true;
                    }
                    depth += if c.closing { -1 } else { 1 };
                }
                false
            }).map(|c| (t.end, c.start))
        }).flatten();
        out.push(Layer { tag: t.name.clone(), open: (t.start, t.end), inner });
    }
    out
}

fn size(s: &str) -> (Option<f64>, Option<f64>) {
    let Some(root) = tags(s).into_iter().find(|t| t.name == "svg" && !t.closing) else { return (None, None) };
    let head = &s[root.start..root.end];
    let number = |k: &str| attr(head, k).and_then(|(_, v)| v.trim_end_matches("px").parse::<f64>().ok());
    let view: Vec<f64> = attr(head, "viewBox").map(|(_, v)| v.split([' ', ',']).filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
    let (vw, vh) = if view.len() == 4 { (Some(view[2]), Some(view[3])) } else { (None, None) };
    (number("width").or(vw), number("height").or(vh))
}

pub fn read(path: &Path, text: &str) -> Value {
    if ext(path) != "svg" {
        return json!({"format": "html", "html": text});
    }
    let list: Vec<Value> = layers(text)
        .iter()
        .enumerate()
        .take(2_000)
        .map(|(n, l)| {
            let head = &text[l.open.0..l.open.1];
            let fill = attr(head, "fill").map(|(_, v)| v.to_string()).or_else(|| style_fill(head));
            let mut v = json!({"layer": n, "tag": l.tag, "fill": fill});
            if let Some((a, b)) = l.inner {
                v["text"] = json!(plain(&text[a..b]));
            }
            if let Some((_, id)) = attr(head, "id") {
                v["id"] = json!(id);
            }
            v
        })
        .collect();
    let (w, h) = size(text);
    json!({"format": "svg", "svg": text, "width": w.unwrap_or(0.), "height": h.unwrap_or(0.), "layers": list})
}

fn without(s: &str, tag: &str) -> String {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find(&open) {
        out.push_str(&rest[..i]);
        rest = rest[i..].find(&close).map_or("", |e| &rest[i + e + close.len()..]);
    }
    out.push_str(rest);
    out
}

pub fn page_words(html: &str) -> String {
    let body = html.find("<body").map_or(html, |i| &html[i..]);
    let body = without(&without(body, "script"), "style");
    body.split('\n').map(plain).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n\n")
}

fn safe_colour(c: &str) -> bool {
    let c = c.trim();
    !c.is_empty() && c.len() <= 40 && c.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '#' | '(' | ')' | ',' | '.' | ' ' | '%'))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn edit(text: &str, ask: &Value) -> Result<String, String> {
    let n = ask["layer"].as_u64().ok_or("Say which part to change.")? as usize;
    let all = layers(text);
    let l = all.get(n).ok_or("That part is not there anymore. Open the design again.")?;
    let (words, fill) = (ask["text"].as_str(), ask["fill"].as_str());
    if words.is_none() && fill.is_none() {
        return Err("Say what to change: its words or its colour.".into());
    }
    let mut out = text.to_string();
    let mut shift: isize = 0;
    if let Some(c) = fill {
        if !safe_colour(c) {
            return Err("That is not a colour.".into());
        }
        let head = &text[l.open.0..l.open.1];
        let (at, old_len, new) = if let Some((i, v)) = attr(head, "fill") {
            (l.open.0 + i, v.len(), c.trim().to_string())
        } else if let Some((i, style)) = attr(head, "style").filter(|(_, s)| s.contains("fill")) {
            let parts: Vec<String> = style.split(';').map(|p| match p.split_once(':') {
                Some((k, _)) if k.trim() == "fill" => format!("{}:{}", k, c.trim()),
                _ => p.to_string(),
            }).collect();
            (l.open.0 + i, style.len(), parts.join(";"))
        } else {
            let close = if head.ends_with("/>") { head.len() - 2 } else { head.len() - 1 };
            (l.open.0 + close, 0, format!(" fill=\"{}\"", c.trim()))
        };
        out.replace_range(at..at + old_len, &new);
        shift = new.len() as isize - old_len as isize;
    }
    if let Some(w) = words {
        let (a, b) = l.inner.ok_or("Only words can be changed in that part.")?;
        let (a, b) = ((a as isize + if l.open.0 < a { shift } else { 0 }) as usize, (b as isize + shift) as usize);
        out.replace_range(a..b, &esc(w));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const POSTER: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 800 1120\"><defs><linearGradient id=\"g\"><stop/></linearGradient><rect id=\"hidden\"/></defs><!-- <rect/> --><rect width=\"800\" height=\"1120\" fill=\"#ff5a36\"/><text x=\"60\" style=\"font-size:180px;fill:#ffe6d5\">Open <tspan>all</tspan> night</text><circle cx=\"640\" cy=\"1160\" r=\"250\"/></svg>";

    #[test]
    fn layers_are_the_shapes_and_words_in_order() {
        let v = read(Path::new("p.svg"), POSTER);
        assert_eq!((v["width"].as_f64(), v["height"].as_f64()), (Some(800.), Some(1120.)));
        let l = v["layers"].as_array().unwrap();
        assert_eq!(l.len(), 3);
        assert_eq!((l[0]["tag"].as_str(), l[0]["fill"].as_str()), (Some("rect"), Some("#ff5a36")));
        assert_eq!((l[1]["text"].as_str(), l[1]["fill"].as_str()), (Some("Open all night"), Some("#ffe6d5")));
        assert_eq!(l[2]["fill"], Value::Null);
        assert_eq!(read(Path::new("p.html"), "<p>x</p>")["format"], "html");
    }

    #[test]
    fn words_and_colours_change_in_place() {
        let a = edit(POSTER, &json!({"layer": 1, "text": "Open late & <loud>", "fill": "#ffffff"})).unwrap();
        assert!(a.contains("style=\"font-size:180px;fill:#ffffff\">Open late &amp; &lt;loud&gt;</text>"), "{a}");
        let b = edit(POSTER, &json!({"layer": 2, "fill": "#2255ff"})).unwrap();
        assert!(b.contains("<circle cx=\"640\" cy=\"1160\" r=\"250\" fill=\"#2255ff\"/>"));
        let c = edit(POSTER, &json!({"layer": 0, "fill": "blue"})).unwrap();
        assert!(c.contains("fill=\"blue\"/>"));
        assert!(edit(POSTER, &json!({"layer": 0, "fill": "\"><script>"})).is_err());
        assert!(edit(POSTER, &json!({"layer": 0, "text": "x"})).is_err());
        assert!(edit(POSTER, &json!({"layer": 9, "fill": "red"})).is_err());
    }

    #[test]
    fn a_page_reads_as_its_words() {
        assert_eq!(page_words("<html><head><title>t</title></head><body><h1>Notes</h1>\n<script>x()</script><p>Write it down.</p></body>"), "Notes\n\nWrite it down.");
    }
}
