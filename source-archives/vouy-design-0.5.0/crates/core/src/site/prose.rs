//! Markdown as elements: headings, paragraphs, lists, quotes, links, bold, italic, code and pictures. HTML in it stays text.

use super::edit::contact;
use super::html::{El, Kid, escape};
use crate::ops::prototype::web_address;

const MAX_DEPTH: usize = 6;

/// The address, width and height of a picture on the page.
pub type Shown = (String, u32, u32);
type Find<'a> = &'a mut dyn FnMut(&str) -> Option<Shown>;

/// The elements of a text.
pub fn elements(text: &str, find: Find) -> Vec<Kid> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = blocks(&lines, find, 0);
    contents(&mut out);
    out
}

/// Fills each `[toc]` with links to the headings of the text.
fn contents(kids: &mut [Kid]) {
    if !kids.iter().any(|k| matches!(k, Kid::El(e) if e.tag == "nav")) {
        return;
    }
    let mut used = std::collections::HashSet::new();
    let mut items = Vec::new();
    for k in kids.iter_mut() {
        let Kid::El(e) = k else { continue };
        if !matches!(e.tag, "h2" | "h3") {
            continue;
        }
        let mut text = String::new();
        e.kids.iter().for_each(|k| words(k, &mut text));
        let base = match super::plan::kebab(&text) {
            s if s.is_empty() => "s-part".to_string(),
            s => format!("s-{s}"),
        };
        let id = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base}-{i}"))).find(|s| used.insert(s.clone())).unwrap_or_default();
        e.attr("id", id.clone());
        let mut a = El::new("a");
        a.attr("href", format!("#{id}"));
        a.kids = vec![Kid::Text(text)];
        let mut li = El::new("li");
        if e.tag == "h3" {
            li.class = "toc-sub".into();
        }
        li.kids = vec![Kid::El(a)];
        items.push(Kid::El(li));
    }
    for k in kids {
        if let Kid::El(e) = k
            && e.tag == "nav"
        {
            e.class = "toc".into();
            e.attr("aria-label", "Contents");
            e.kids = vec![el("ul", items.clone())];
        }
    }
}

/// The text without its marks, for places that take no elements.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    elements(text, &mut |_| None).iter().for_each(|k| words(k, &mut out));
    let out = out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    out.trim().to_string()
}

fn words(k: &Kid, out: &mut String) {
    match k {
        Kid::Text(t) => out.push_str(t),
        Kid::El(e) if e.tag == "nav" => {}
        Kid::El(e) => {
            e.kids.iter().for_each(|k| words(k, out));
            if matches!(e.tag, "p" | "h2" | "h3" | "h4" | "li" | "pre") && !out.ends_with('\n') {
                out.push('\n');
            }
        }
    }
}

/// The paths of the pictures in a text.
pub fn pictures(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    elements(text, &mut |path| {
        if !out.iter().any(|p| p == path) {
            out.push(path.to_string());
        }
        None
    });
    out
}

/// An address that is safe in a link: on the web, a mail address or number, or a place on this site.
pub fn href(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some(u) = web_address(url) {
        return Some(u.into());
    }
    let near = !url.is_empty() && !url.starts_with("//") && url.len() <= 500 && url.chars().all(|c| c.is_ascii_alphanumeric() || "/._-#".contains(c));
    contact(url).or_else(|| near.then(|| url.to_string()))
}

fn el(tag: &'static str, kids: Vec<Kid>) -> Kid {
    let mut e = El::new(tag);
    e.kids = kids;
    Kid::El(e)
}

fn indent(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// Whether the line is an item, with its kind and its text.
fn item(line: &str) -> Option<(bool, &str)> {
    let s = line.trim_start();
    if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| s.strip_prefix(m)) {
        return Some((false, rest));
    }
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &s[digits..];
    (1..=9).contains(&digits).then(|| rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))).flatten().map(|r| (true, r))
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let s = line.trim();
    let level = s.bytes().take_while(|b| *b == b'#').count();
    let rest = s[level..].strip_prefix(' ')?;
    (1..=6).contains(&level).then(|| (level, rest.trim_end_matches('#').trim()))
}

fn rule(line: &str) -> bool {
    let s: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    s.len() >= 3 && ['-', '*', '_'].iter().any(|m| s.chars().all(|c| c == *m))
}

fn fence(line: &str) -> Option<&'static str> {
    ["```", "~~~"].into_iter().find(|f| line.trim_start().starts_with(f))
}

fn starts(line: &str) -> bool {
    line.trim().is_empty()
        || line.trim().eq_ignore_ascii_case("[toc]")
        || fence(line).is_some()
        || heading(line).is_some()
        || rule(line)
        || item(line).is_some()
        || line.trim_start().starts_with('>')
}

fn blocks(lines: &[&str], find: Find, depth: usize) -> Vec<Kid> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        let deep = depth >= MAX_DEPTH;
        if line.trim().is_empty() {
            at += 1;
        } else if depth == 0 && line.trim().eq_ignore_ascii_case("[toc]") {
            out.push(Kid::El(El::new("nav")));
            at += 1;
        } else if let Some(mark) = fence(line) {
            let end = (at + 1..lines.len()).find(|i| lines[*i].trim() == mark).unwrap_or(lines.len());
            let code = lines[at + 1..end].iter().map(|l| escape(&l.replace('\t', "    "))).collect::<Vec<_>>().join("\n");
            out.push(el("pre", vec![el("code", vec![Kid::Text(code)])]));
            at = end + 1;
        } else if let Some((level, words)) = heading(line) {
            // The title of the page is the first heading.
            out.push(el(["h2", "h2", "h3", "h4"][(level - 1).min(3)], inline(words, find, 0)));
            at += 1;
        } else if rule(line) {
            out.push(Kid::El(El::new("hr")));
            at += 1;
        } else if line.trim_start().starts_with('>') && !deep {
            let end = (at..lines.len()).find(|i| !lines[*i].trim_start().starts_with('>')).unwrap_or(lines.len());
            let inside: Vec<&str> = lines[at..end].iter().map(|l| l.trim_start()[1..].trim_start_matches(' ')).collect();
            out.push(el("blockquote", blocks(&inside, find, depth + 1)));
            at = end;
        } else if let Some((numbered, _)) = item(line).filter(|_| !deep) {
            let first = indent(line);
            let mut items = Vec::new();
            while at < lines.len() && indent(lines[at]) <= first + 1 {
                let Some((_, words)) = item(lines[at]).filter(|i| i.0 == numbered) else { break };
                at += 1;
                let from = at;
                while at < lines.len() && (indent(lines[at]) > first + 1 && !lines[at].trim().is_empty() || !starts(lines[at])) {
                    at += 1;
                }
                let inside = &lines[from..at];
                let own = inside.iter().position(|l| starts(l)).unwrap_or(inside.len());
                let words = std::iter::once(words).chain(inside[..own].iter().map(|l| l.trim())).collect::<Vec<_>>().join(" ");
                let mut kids = inline(&words, find, 0);
                kids.extend(blocks(&inside[own..], find, depth + 1));
                items.push(el("li", kids));
                let next = (at..lines.len()).find(|i| !lines[*i].trim().is_empty()).unwrap_or(lines.len());
                if next > at && next < lines.len() && item(lines[next]).is_some_and(|i| i.0 == numbered) && indent(lines[next]) <= first + 1 {
                    at = next;
                }
            }
            let mut list = El::new(if numbered { "ol" } else { "ul" });
            list.class = "list".into();
            list.kids = items;
            out.push(Kid::El(list));
        } else {
            let end = (at + 1..lines.len()).find(|i| starts(lines[*i])).unwrap_or(lines.len());
            let words = lines[at..end].iter().map(|l| l.trim_start()).collect::<Vec<_>>().join("\n");
            let kids = inline(words.trim_end(), find, 0);
            match kids.as_slice() {
                [] => {}
                [Kid::El(e)] if e.tag == "img" => out.extend(kids),
                _ => out.push(el("p", kids)),
            }
            at = end;
        }
    }
    out
}

/// `[words](address)` at the start of `s`, with what follows it.
fn link(s: &str) -> Option<(&str, &str, &str)> {
    let mut open = 0;
    let end = s.char_indices().take(2000).find_map(|(i, c)| {
        open += i32::from(c == '[') - i32::from(c == ']');
        (open == 0).then_some(i)
    })?;
    let rest = s[end + 1..].strip_prefix('(')?;
    let close = rest.char_indices().take(3000).find(|(_, c)| *c == ')').map(|x| x.0)?;
    // A title after the address is left out.
    let url = rest[..close].split_whitespace().next().unwrap_or_default();
    Some((&s[1..end], url, &rest[close + 1..]))
}

const MAX_PLAIN: usize = 200;

fn inline(s: &str, find: Find, depth: usize) -> Vec<Kid> {
    let mut out: Vec<Kid> = Vec::new();
    let mut text = String::new();
    let mut rest = s;
    // Marks without a second one are only looked for once.
    let mut alone: Vec<&str> = Vec::new();
    // Brackets without an address behind them. After many of them the rest is taken as words.
    let mut plain = 0;
    fn flush(text: &mut String, out: &mut Vec<Kid>) {
        if !text.is_empty() {
            out.push(Kid::Text(escape(&std::mem::take(text))));
        }
    }
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if c == '\\'
            && let Some(next) = after.chars().next().filter(char::is_ascii_punctuation)
        {
            text.push(next);
            before = next;
            rest = &after[1..];
            continue;
        }
        if c == '\n' {
            if text.ends_with("  ") {
                text.truncate(text.trim_end().len());
                flush(&mut text, &mut out);
                out.push(Kid::El(El::new("br")));
            } else {
                text.push(' ');
            }
            (before, rest) = (' ', after);
            continue;
        }
        if c == '`'
            && let Some(end) = after.find('`').filter(|e| *e > 0)
        {
            flush(&mut text, &mut out);
            out.push(el("code", vec![Kid::Text(escape(&after[..end]))]));
            (before, rest) = ('`', &after[end + 1..]);
            continue;
        }
        if c == '!'
            && after.starts_with('[')
            && plain < MAX_PLAIN
            && let Some((alt, path, more)) = link(after)
        {
            flush(&mut text, &mut out);
            match find(path) {
                Some((src, w, h)) => {
                    let mut img = El::new("img");
                    img.attr("src", src);
                    img.attr("alt", alt);
                    img.attr("width", w.to_string());
                    img.attr("height", h.to_string());
                    img.attr("loading", "lazy");
                    out.push(Kid::El(img));
                }
                None => text.push_str(alt),
            }
            (before, rest) = (')', more);
            continue;
        }
        if c == '['
            && plain < MAX_PLAIN
            && let Some((words, url, more)) = link(rest)
        {
            flush(&mut text, &mut out);
            let kids = if depth < MAX_DEPTH { inline(words, find, MAX_DEPTH) } else { vec![Kid::Text(escape(words))] };
            match href(url) {
                Some(to) => {
                    let mut a = El::new("a");
                    if to.contains("://") {
                        a.attr("rel", "noopener noreferrer");
                    }
                    a.attr("href", to);
                    a.kids = kids;
                    out.push(Kid::El(a));
                }
                None => out.extend(kids),
            }
            (before, rest) = (')', more);
            continue;
        }
        plain += usize::from(c == '[');
        let mark = ["**", "__", "*", "_"].into_iter().find(|m| rest.starts_with(m));
        if let Some(m) = mark.filter(|m| depth < MAX_DEPTH && !alone.contains(m)) {
            let inside = &rest[m.len()..];
            // An underscore in a word is a part of it.
            let opens = inside.starts_with(|c: char| !c.is_whitespace()) && (m.starts_with('*') || !before.is_alphanumeric());
            let end = if opens { inside.find(m).filter(|e| *e > 0) } else { None };
            if let Some(end) = end {
                flush(&mut text, &mut out);
                out.push(el(if m.len() == 2 { "strong" } else { "em" }, inline(&inside[..end], find, depth + 1)));
                (before, rest) = ('*', &inside[end + m.len()..]);
                continue;
            }
            if opens && !inside.contains(m) {
                alone.push(m);
            }
            text.push_str(m);
            (before, rest) = ('*', inside);
            continue;
        }
        text.push(c);
        (before, rest) = (c, after);
    }
    flush(&mut text, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(s: &str) -> String {
        let mut body = El::new("div");
        body.kids = elements(s, &mut |p| (p == "a.png").then(|| ("assets/a.png".into(), 4, 3)));
        let mut out = String::new();
        body.write(0, &mut out);
        out.lines().map(str::trim).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn markdown_becomes_elements() {
        let out = html(
            "# Top\n\nOne **bold** and *it* with `a<b`.\nSame line.\n\n- a\n- b\n  - c\n\n1. x\n2. y\n\n```rust\nfn a() {\n    1 < 2\n}\n```\n\n![A <b>](a.png)\n",
        );
        for part in [
            "<h2>Top</h2>",
            "<p>One <strong>bold</strong> and <em>it</em> with <code>a&lt;b</code>. Same line.</p>",
            "<li>a</li>",
            "<ol class=\"list\">",
            "<li>c</li>",
            "1 &lt; 2",
            "<img src=\"assets/a.png\" alt=\"A &lt;b&gt;\" width=\"4\" height=\"3\"",
        ] {
            assert!(out.contains(part), "{part} is not in {out}");
        }
        assert_eq!(plain("# Top\n\nOne **bold** & <b>\n"), "Top\nOne bold & <b>");
        assert_eq!(plain("snake_case_name and 2 * 3"), "snake_case_name and 2 * 3");
        assert_eq!(pictures("![x](a.png) and ![y](b/c.jpg)"), ["a.png", "b/c.jpg"]);
    }

    #[test]
    fn nothing_gets_out_of_the_text() {
        let out = html(
            "<script>alert(1)</script> [x](javascript:alert) [y](JaVaScript:alert(1)) [z](//evil.com) [q](data:text/html,x) [ok](https://a.com/?b=1&c=2) [m](mailto:a@b.c) [in](/about.html)",
        );
        assert!(
            !out.contains("<script") && !out.to_lowercase().contains("href=\"javascript") && !out.contains("href=\"//") && !out.contains("href=\"data"),
            "{out}"
        );
        assert!(out.contains("href=\"https://a.com/?b=1&amp;c=2\"") && out.contains("href=\"mailto:a@b.c\"") && out.contains("href=\"/about.html\""), "{out}");
    }

    #[test]
    fn hostile_text_is_read_in_a_moment() {
        let start = std::time::Instant::now();
        for s in ["*", "_a", "**a", "[", "![", "> ", "`", "- ", "  - x\n", "[a](", "\\"] {
            elements(&s.repeat(200_000 / s.len()), &mut |_| None);
        }
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
