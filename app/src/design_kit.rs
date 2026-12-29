//! Finished page parts and looks. The agent names them and sends only the
//! words; the code goes straight into the project. Parts live in
//! `assets/kit/parts`, one file each: a line of facts, styles, markup, script.

use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use regex::{Captures, Regex};
use serde_json::{Value, json};

pub struct Look {
    pub id: String,
    pub name: String,
    pub about: String,
    pub paper: String,
    pub ink: String,
    pub accent: String,
    raw: Value,
}

pub struct Part {
    pub id: String,
    pub name: String,
    pub group: String,
    pub about: String,
    facts: Value,
    css: String,
    html: String,
    js: String,
}

fn asset(name: &str) -> String {
    crate::assets::Assets::get(&format!("kit/{name}")).map(|f| String::from_utf8_lossy(&f.data).replace("\r\n", "\n")).unwrap_or_default()
}

pub fn looks() -> &'static [Look] {
    static LOOKS: LazyLock<Vec<Look>> = LazyLock::new(|| {
        let all: Vec<Value> = serde_json::from_str(&asset("looks.json")).unwrap_or_default();
        all.into_iter()
            .map(|raw| {
                let t = |k: &str| raw[k].as_str().unwrap_or_default().to_string();
                Look { id: t("id"), name: t("name"), about: t("about"), paper: t("paper"), ink: t("ink"), accent: t("accent"), raw }
            })
            .collect()
    });
    &LOOKS
}

pub fn parts() -> &'static [Part] {
    static PARTS: LazyLock<Vec<Part>> = LazyLock::new(|| {
        let mut names: Vec<String> = crate::assets::Assets::iter().filter_map(|p| p.strip_prefix("kit/parts/")?.strip_suffix(".html").map(str::to_string)).collect();
        names.sort();
        names.into_iter().filter_map(|id| read_part(&id, &asset(&format!("parts/{id}.html")))).collect()
    });
    &PARTS
}

fn read_part(id: &str, text: &str) -> Option<Part> {
    let (first, rest) = text.split_once('\n')?;
    let facts: Value = serde_json::from_str(first).ok()?;
    let between = |a: &str, b: &str| rest.split_once(a).and_then(|(_, r)| r.rsplit_once(b)).map(|(m, _)| m.trim().to_string()).unwrap_or_default();
    let html = rest.split_once("</style>").map_or(rest, |r| r.1);
    let html = html.split("\n<script>").next().unwrap_or_default().trim().to_string();
    let t = |k: &str| facts[k].as_str().unwrap_or_default().to_string();
    Some(Part { id: id.into(), name: t("name"), group: t("group"), about: t("about"), css: between("<style>", "</style>"), js: between("<script>", "</script>"), html, facts })
}

fn look(id: &str) -> Result<&'static Look, String> {
    let id = id.trim().to_lowercase();
    looks().iter().find(|l| l.id == id).ok_or_else(|| format!("No look '{id}'. Pick one: {}.", looks().iter().map(|l| l.id.as_str()).collect::<Vec<_>>().join(", ")))
}

fn part(id: &str) -> Result<&'static Part, String> {
    parts().iter().find(|p| p.id == id).ok_or_else(|| format!("No part '{id}'. They are: {}.", parts().iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ")))
}

impl Part {
    fn names(&self, key: &str) -> Vec<&str> {
        self.facts[key].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
    }

    fn list(&self, name: &str) -> Option<Vec<&str>> {
        Some(self.facts["lists"][name].as_array()?.iter().filter_map(Value::as_str).collect())
    }

    fn lists(&self) -> Vec<&str> {
        self.facts["lists"].as_object().into_iter().flatten().map(|(k, _)| k.as_str()).collect()
    }

    /// The sample words, for previews only.
    pub fn sample(&self) -> Value {
        self.facts["sample"].clone()
    }

    /// One line for the agent: what to send. `!` marks what it needs.
    fn line(&self) -> String {
        let needs = self.names("needs");
        let mut say: Vec<String> = needs.iter().chain(self.names("may").iter()).filter(|n| self.list(n).is_none() && !n.starts_with("art")).map(|n| if needs.contains(n) { format!("{n}!") } else { n.to_string() }).collect();
        if self.html.contains("{{img:art}}") && self.facts["art"].is_string() {
            say.push("art".into());
        }
        for l in self.lists() {
            say.push(format!("{l}{} rows ({})", if needs.contains(&l) { "!" } else { "" }, self.list(l).unwrap_or_default().join(" | ")));
        }
        format!("{}: {}. {}", self.id, self.about, say.join(" "))
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// "Book a table > #visit" is a label and where it goes.
fn link(s: &str) -> (&str, &str) {
    s.rsplit_once(" > ").map_or((s.trim(), "#"), |(a, b)| (a.trim(), b.trim()))
}

fn safe_link(to: &str) -> &str {
    let scheme = to.split(['/', '?', '#']).next().unwrap_or_default().split_once(':').map(|s| s.0.trim().to_lowercase());
    match scheme.as_deref() {
        None | Some("http" | "https" | "mailto" | "tel") => to,
        _ => "#",
    }
}

fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// An image's path, or words the look draws in its own material.
fn picture(v: Option<&str>, or: &str) -> String {
    let v = v.unwrap_or(or).trim();
    let first = v.split('|').next().unwrap_or(v).trim();
    let file = [".jpg", ".jpeg", ".png", ".webp", ".avif", ".gif", ".svg"].iter().any(|e| first.to_lowercase().ends_with(e));
    if file || !first.contains(char::is_whitespace) && first.contains('/') || first.starts_with("http") {
        let (src, alt) = v.split_once('|').map_or((v, ""), |(a, b)| (a.trim(), b.trim()));
        return format!("<img src=\"{}\" alt=\"{}\" loading=\"lazy\">", escape(safe_link(src)), escape(alt));
    }
    // A description is not a name to spell out: it gets one of the look's sculptures.
    drawn("art", if v.chars().count() > 14 || v.split_whitespace().count() > 2 { "" } else { v })
}

/// The same picture for wide and tall screens. `dress` gives them their files.
fn drawn(kind: &str, words: &str) -> String {
    let words: String = words.chars().filter(|c| *c != '|' && !c.is_control()).take(16).collect();
    ["w", "t"].map(|c| format!("<img class=\"{c}\" data-draw=\"{kind}|{}\" alt=\"\">", escape(words.trim()))).concat()
}

fn fill(html: &str, get: &dyn Fn(&str) -> Option<String>, or: &dyn Fn(&str) -> String) -> String {
    static IF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\{\{\?([\w]+)\}\}(.*?)\{\{/\?([\w]+)\}\}").unwrap());
    static SLOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{(scene:|img:|open:)?([\w-]+)(@)?\}\}").unwrap());
    let html = IF.replace_all(html, |c: &Captures| if get(&c[1]).is_some() { c[2].to_string() } else { String::new() });
    SLOT.replace_all(&html, |c: &Captures| {
        let v = get(&c[2]);
        match c.get(1).map(|m| m.as_str()) {
            Some("scene:") => String::new(),
            Some("open:") => drawn(&c[2], &get("word").unwrap_or_default()),
            Some(_) => picture(v.as_deref(), &or(&c[2])),
            None if c.get(3).is_some() => escape(safe_link(link(&v.unwrap_or_default()).1)),
            None => {
                let v = v.unwrap_or_default();
                escape(if v.contains(" > ") { link(&v).0 } else { &v })
            }
        }
    })
    .into_owned()
}

fn input(kind: &str) -> String {
    match kind {
        "long" => "<textarea name=\"FIELD\" rows=\"4\"></textarea>".into(),
        k => {
            let k = if ["email", "tel", "number", "date", "time", "url", "password"].contains(&k) { k } else { "text" };
            format!("<input name=\"FIELD\" type=\"{k}\" required>")
        }
    }
}

/// The part's markup with the words in place.
fn render(p: &Part, say: &Value) -> Result<String, String> {
    let lists = p.lists();
    let mut known: Vec<&str> = [p.names("needs"), p.names("may"), lists.clone(), vec!["id", "part", "art", "anchor", "field", "text", "title"]].concat();
    known.sort();
    let extra: Vec<&str> = say.as_object().into_iter().flatten().map(|(k, _)| k.as_str()).filter(|k| !known.contains(k)).collect();
    if !extra.is_empty() {
        return Err(format!("{} has no {}. Send: {}", p.id, extra.join(", "), p.line()));
    }
    let missing: Vec<&str> = p.names("needs").into_iter().filter(|n| if lists.contains(n) { say[*n].as_array().is_none_or(Vec::is_empty) } else { text_of(&say[*n]).is_none() }).collect();
    if !missing.is_empty() {
        return Err(format!("{} still needs {}. Send: {}", p.id, missing.join(", "), p.line()));
    }
    let mut html = p.html.clone();
    for name in &lists {
        let (open, close) = (format!("{{{{#{name}}}}}"), format!("{{{{/{name}}}}}"));
        let Some((head, rest)) = html.split_once(&open).map(|(a, b)| (a.to_string(), b.to_string())) else { continue };
        let Some((row, tail)) = rest.split_once(&close) else { continue };
        let fields = p.list(name).unwrap_or_default();
        let mut rows = String::new();
        for (i, item) in say[*name].as_array().into_iter().flatten().enumerate() {
            let cells: Vec<String> = match item {
                Value::Object(o) => fields.iter().map(|f| o.get(*f).and_then(text_of).unwrap_or_default()).collect(),
                Value::Array(a) => a.iter().map(|v| text_of(v).unwrap_or_default()).collect(),
                v => {
                    let all = text_of(v).unwrap_or_default();
                    if fields.len() == 1 {
                        vec![all]
                    } else {
                        let mut cells: Vec<String> = all.splitn(fields.len(), '|').map(|s| s.trim().to_string()).collect();
                        // The figure goes under its name, whichever came first.
                        let figure = |c: &str| c.starts_with(|c: char| c.is_ascii_digit() || "$€£".contains(c));
                        if fields[..2] == ["name", "value"] && cells.len() > 1 && figure(&cells[0]) && !figure(&cells[1]) { cells.swap(0, 1); }
                        cells
                    }
                }
            };
            let get = |k: &str| match k {
                "i" => Some(i.to_string()),
                "field" => Some((i % 3 + 1).to_string()),
                _ => fields.iter().position(|f| *f == k).and_then(|n| cells.get(n)).filter(|s| !s.is_empty()).cloned(),
            };
            let row = if row.contains("{{field-input}}") {
                let label = get("label").unwrap_or_default();
                row.replace("{{field-input}}", &input(&get("type").unwrap_or_default()).replace("FIELD", &escape(&label.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-"))))
            } else {
                row.to_string()
            };
            // A row without a picture gets the first letter of its name, made in the look's material.
            let letter = cells.first().and_then(|c| c.chars().find(|c| c.is_alphanumeric())).map(String::from).unwrap_or_default();
            rows.push_str(&fill(&row, &get, &|_| letter.clone()));
        }
        html = format!("{head}{rows}{tail}");
    }
    let html = fill(&html, &|k| text_of(&say[k]), &|_| String::new());
    // The first tag says which part it is, where links find it and its colour.
    let end = html.find([' ', '>']).unwrap_or(0);
    let mut tag = format!(" data-part=\"{}\" data-name=\"{}\"", p.id, escape(&p.name));
    if let Some(a) = text_of(&say["anchor"]) {
        tag.push_str(&format!(" id=\"{}\"", escape(a.trim_start_matches('#'))));
    }
    let mut html = format!("{}{tag}{}", &html[..end], &html[end..]);
    if let Some(f) = say["field"].as_u64().filter(|f| *f < 4) {
        static FIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(<[^>]*?) data-field="\d""#).unwrap());
        html = if FIELD.is_match(&html) { FIELD.replace(&html, format!("${{1}} data-field=\"{f}\"")).into_owned() } else { html.replacen(" data-name", &format!(" data-field=\"{f}\" data-name"), 1) };
    }
    Ok(tidy(&html))
}

const VOID: [&str; 3] = ["img", "input", "br"];

struct Tag<'a> {
    name: &'a str,
    close: bool,
}

fn tag_of(s: &str) -> Tag<'_> {
    let close = s.starts_with("</");
    let s = s.trim_start_matches("</").trim_start_matches('<');
    Tag { name: s.split([' ', '>', '/']).next().unwrap_or_default(), close }
}

/// Tags and the text between them. Attribute values never hold a bare `>`.
fn pieces(html: &str) -> Vec<&str> {
    static PIECE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>|[^<]+").unwrap());
    PIECE.find_iter(html).map(|m| m.as_str()).collect()
}

/// One block per line, indented, so the code reads as if written by hand.
fn tidy(html: &str) -> String {
    const INLINE: [&str; 6] = ["span", "b", "a", "i", "button", "br"];
    const LEAF: [&str; 12] = ["h1", "h2", "h3", "p", "dt", "dd", "summary", "textarea", "address", "footer-text", "label", "li-text"];
    let (mut out, mut depth, mut leaf) = (String::new(), 0usize, 0usize);
    let all = pieces(html);
    for (idx, piece) in all.iter().enumerate() {
        if !piece.starts_with('<') {
            if !piece.trim().is_empty() {
                out.push_str(piece);
            } else if leaf > 0 && !piece.is_empty() {
                let prev_inline_close = out.ends_with('>') && out.rfind('<').is_some_and(|i| {
                    let t = tag_of(&out[i..]);
                    t.close && INLINE.contains(&t.name)
                });
                let prev_text = !out.is_empty() && !out.ends_with('>') && !out.ends_with(char::is_whitespace);
                let next_close_leaf = all.get(idx + 1).is_some_and(|n| {
                    n.starts_with('<') && {
                        let t = tag_of(n);
                        t.close && LEAF.contains(&t.name)
                    }
                });
                if (prev_inline_close || prev_text) && !next_close_leaf {
                    out.push(' ');
                }
            }
            continue;
        }
        let t = tag_of(piece);
        let (inline, is_leaf) = (INLINE.contains(&t.name), LEAF.contains(&t.name));
        if t.close {
            if is_leaf { leaf = leaf.saturating_sub(1); }
            else if !inline {
                depth = depth.saturating_sub(1);
                if leaf == 0 && !out.ends_with('>') || leaf == 0 && !out.ends_with(&format!("<{}>", t.name)) && !ends_open(&out) { out.push('\n'); out.push_str(&"  ".repeat(depth)); }
            }
            out.push_str(piece);
            continue;
        }
        if leaf == 0 && !out.is_empty() && !(inline && !out.ends_with('>')) { out.push('\n'); out.push_str(&"  ".repeat(depth)); }
        out.push_str(piece);
        if is_leaf { leaf += 1; } else if !inline && !VOID.contains(&t.name) { depth += 1; }
    }
    out
}

/// Whether the last tag written is still open and empty.
fn ends_open(s: &str) -> bool {
    s.ends_with('>') && s.rfind('<').is_some_and(|i| !s[i..].starts_with("</") && !VOID.contains(&tag_of(&s[i..]).name))
}

fn look_css(l: &Look) -> String {
    let v = &l.raw;
    let s = |k: &str| v[k].as_str().unwrap_or_default();
    let (k, r) = (v["scale"].as_f64().unwrap_or(1.), v["radius"].as_u64().unwrap_or(24));
    let at = |list: &str, i: usize| v[list][i].as_str().unwrap_or_default().to_string();
    let mut css = format!(
        "/* look: {} */\n:root {{\n  --paper: {}; --ink: {}; --muted: {}; --accent: {}; --on-accent: {};\n",
        l.id, l.paper, l.ink, s("muted"), l.accent, s("on")
    );
    for i in 0..3 {
        css.push_str(&format!("  --f{0}: {1}; --f{0}-ink: {2};\n", i + 1, v["fields"][i][0].as_str().unwrap_or_default(), v["fields"][i][1].as_str().unwrap_or_default()));
    }
    css.push_str(&format!("  --s1: {}; --s2: {}; --s3: {}; --s4: {};\n", at("scene", 0), at("scene", 1), at("scene", 2), at("scene", 3)));
    css.push_str(&format!("  --display: {}; --body: {};\n  --weight: {}; --track: {}; --lead: {}; --case: {};\n", s("display"), s("body"), v["weight"], s("track"), s("lead"), s("case")));
    css.push_str(&format!(
        "  --h1: clamp({:.0}px, {:.2}vw, {:.0}px); --h2: clamp({:.0}px, {:.2}vw, {:.0}px); --h3: clamp(23px, 2vw, 34px);\n  --edge: clamp(18px, 3vw, 56px); --r: {r}px; --pill: {}px;\n",
        (50. * k.min(1.15)).max(42.), 9.4 * k, 186. * k, (36. * k.min(1.15)).max(32.), 5.4 * k, 104. * k, if r <= 6 { r } else { 999 }
    ));
    let m = &v["motion"];
    let pick = |keys: &[&str]| keys.iter().find_map(|k| { let x = &m[*k]; (!x.is_null()).then_some(x) });
    let in_y = pick(&["y", "in-y", "in_y"]).and_then(|x| x.as_str().map(str::to_string).or_else(|| x.as_f64().map(|n| format!("{n}px")))).unwrap_or_else(|| "28px".into());
    let in_scale = pick(&["scale", "in-scale", "in_scale"]).and_then(|x| x.as_str().map(str::to_string).or_else(|| x.as_f64().map(|n| n.to_string()))).unwrap_or_else(|| "1".into());
    let in_ease = pick(&["ease", "in-ease", "in_ease"]).and_then(Value::as_str).unwrap_or("cubic-bezier(.22,1,.36,1)");
    let in_ms = pick(&["ms", "in-ms", "in_ms"]).and_then(|x| x.as_str().map(str::to_string).or_else(|| x.as_u64().map(|n| format!("{n}ms"))).or_else(|| x.as_f64().map(|n| format!("{n}ms")))).unwrap_or_else(|| "900ms".into());
    css.push_str(&format!("  --in-y: {in_y}; --in-scale: {in_scale}; --in-ease: {in_ease}; --in-ms: {in_ms};\n"));
    if let Some(stagger) = pick(&["stagger", "in-stagger", "in_stagger"]).and_then(|x| x.as_str().map(str::to_string).or_else(|| x.as_u64().map(|n| format!("{n}ms")))) {
        css.push_str(&format!("  --in-stagger: {stagger};\n"));
    }
    css.push_str("}\n/* end look */\n");
    css
}

/// The look's own first screen: styles and script around one shared markup.
fn opening(l: &Look) -> (String, String) {
    let text = asset(&format!("openings/{}.html", l.id));
    let between = |a: &str, b: &str| text.split_once(a).and_then(|(_, r)| r.rsplit_once(b)).map(|(m, _)| m.trim().to_string()).unwrap_or_default();
    (format!("/* opening */\n{}\n/* end opening */", between("<style>", "</style>")), format!("// opening\nPARTS['opening'] = (root, kit) => {{\n{}\n}};\n// end opening", between("<script>", "</script>")))
}

fn part_css(l: &Look, p: &Part) -> String {
    let own = if p.id == "opening" { format!("{}\n", opening(l).0) } else { String::new() };
    format!("\n/* {} */\n{}\n{own}", p.id, p.css)
}

fn css_for(l: &Look, used: &[&Part]) -> String {
    format!("{}\n{}{}", look_css(l), asset("base.css"), used.iter().map(|p| part_css(l, p)).collect::<String>())
}

const JS_END: &str = "\nwindow.__site = { start };\nif (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', () => start()); else start();\n})();\n";

fn part_js(l: &Look, p: &Part) -> String {
    if p.id == "opening" { format!("\n{}\n", opening(l).1) } else if p.js.is_empty() { String::new() } else { format!("\n// {0}\nPARTS['{0}'] = (root, kit) => {{\n{1}\n}};\n", p.id, p.js) }
}

fn js_for(l: &Look, used: &[&Part]) -> String {
    format!("(() => {{\n{}{}{JS_END}", asset("kit.js"), used.iter().map(|p| part_js(l, p)).collect::<String>())
}

/// Every wanted part once, in order.
fn once<'a>(all: &[(&'a Part, Value)]) -> Vec<&'a Part> {
    let mut used: Vec<&Part> = vec![];
    for (p, _) in all {
        if !used.iter().any(|u| u.id == p.id) { used.push(p); }
    }
    used
}

fn font_files(l: &Look) -> Vec<String> {
    l.raw["fonts"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_string)).collect()
}

fn fonts(l: &Look) -> String {
    font_files(l).iter().map(|f| format!("<link rel=\"stylesheet\" data-look href=\"{}\">", f.replace('&', "&amp;"))).collect::<Vec<_>>().join("\n")
}

/// Up to three words, one under the other where that makes them bigger.
fn stacked(words: &str, tall: bool, upper: bool) -> String {
    let words = if upper { words.to_uppercase() } else { words.to_string() };
    let all: Vec<&str> = words.split_whitespace().take(3).collect();
    let long = all.join(" ").chars().count();
    all.join(if long > if tall { 6 } else { 11 } { "\n" } else { " " })
}

/// Gives every drawn picture its file and says which ones still have to be made.
fn dress(html: &str, l: &Look, prefix: &str, art: &Path, small: bool) -> (String, Vec<crate::atelier::Job>) {
    static DRAWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<img class="(w|t)" data-draw="(\w+)\|([^"]*)"[^>]*>"#).unwrap());
    static FIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#" data-field="(\d)""#).unwrap());
    let set = &l.raw["set"];
    let props: Vec<&str> = l.raw["props"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s| !s.is_empty()).collect();
    let rgb = |c: &str| json!([1, 3, 5].map(|i| (u8::from_str_radix(c.get(i..i + 2).unwrap_or("88"), 16).unwrap_or(136) as f64 / 255. * 1000.).round() / 1000.));
    let far = |a: &str, b: &str| [1, 3, 5].iter().map(|i| { let v = |c: &str| u8::from_str_radix(c.get(*i..i + 2).unwrap_or("88"), 16).unwrap_or(136) as i32; (v(a) - v(b)).abs() }).sum::<i32>() > 70;
    let mut jobs: Vec<crate::atelier::Job> = vec![];
    let html = DRAWN.replace_all(html, |c: &Captures| {
        let (class, kind, words) = (&c[1], &c[2], c[3].replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\""));
        let opening = kind != "art";
        let tag = |more: &str| format!("<img class=\"{class}\" data-draw=\"{kind}|{}\"{more} alt=\"\">", &c[3]);
        if kind == "cut" && !set["cut"].as_bool().unwrap_or(false) { return tag("") }
        let tall = class == "t" && !small;
        let shape = &set[if tall { "tall" } else { "wide" }];
        let before = &html[..c.get(0).unwrap().start()];
        let part = &before[before.rfind("data-part=").and_then(|i| before[..i].rfind('<')).unwrap_or(0)..];
        let holder = &part[part.rfind("<div class=\"art\"").unwrap_or(part.len())..];
        let said = |k: &str| -> Option<Vec<f64>> { let at = holder.find(&format!(" {k}=\""))? + k.len() + 3; Some(holder[at..].split('"').next()?.split(',').filter_map(|v| v.trim().parse().ok()).collect()) };
        let auto_art = !opening && words.chars().count() <= 1;
        let slot = before.matches("<div class=\"art\"").count().saturating_sub(1);
        let sculpt = if auto_art && !props.is_empty() {
            Some((props[slot % props.len()], false))
        } else if opening || auto_art {
            set["art"].as_str().map(|s| (s, true))
        } else {
            None
        };
        let row = !opening && !words.is_empty() && said("data-shift").is_none();
        let (mut w, mut h) = if row { (1000, 1000) } else if opening && !tall { (1920, 1200) } else if opening { (900, 1500) } else if tall { (780, 1126) } else { (1280, 800) };
        if opening { w = shape["w"].as_u64().unwrap_or(w); h = shape["h"].as_u64().unwrap_or(h); }
        let (mut at, mut zoom) = ([0f64, 0.], 1f64);
        if opening {
            if let Some(a) = shape["at"].as_array() { at = [a[0].as_f64().unwrap_or(0.), a[1].as_f64().unwrap_or(0.)]; }
            zoom = shape["zoom"].as_f64().unwrap_or(1.);
        } else {
            let shift = if tall { said("data-shift-small") } else { said("data-shift") }.filter(|s| s.len() == 2).unwrap_or(vec![0., 0.]);
            let min = w.min(h) as f64;
            at = [shift[0] * w as f64 / min, shift[1] * h as f64 / min];
            if sculpt.is_none() { zoom = if shift == [0., 0.] { 0.86 } else { 0.7 }; }
        }
        let mut hue: Vec<Value> = if opening { set["hue"].as_array().into_iter().flatten().map(|c| rgb(c.as_str().unwrap_or("#888888"))).collect() } else {
            let field = FIELD.captures_iter(part).last().and_then(|c| c[1].parse::<usize>().ok()).unwrap_or(0);
            let ground = if field == 0 { l.paper.as_str() } else { l.raw["fields"][field - 1][0].as_str().unwrap_or(&l.paper) };
            // Nothing may vanish into the colour behind it.
            let mut rest: Vec<&str> = l.raw["scene"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|c| far(c, ground)).collect();
            for spare in [l.paper.as_str(), l.ink.as_str(), l.accent.as_str(), "#f7e3c0"] { if rest.len() < 4 && far(spare, ground) { rest.push(spare); } }
            std::iter::once(ground).chain(rest.into_iter().take(4)).map(rgb).collect()
        };
        if !opening && sculpt.is_some() && hue.len() > 1 {
            let rot = slot % (hue.len() - 1);
            hue[1..].rotate_left(rot);
        }
        let word = &l.raw["word"];
        let mut ask = json!({"w": if small { w / 2 } else { w }, "h": if small { h / 2 } else { h }, "hue": hue, "at": at, "zoom": zoom, "passes": if small { 24 } else { 30 }});
        let name = match sculpt {
            Some((s, from_set)) => {
                ask["art"] = json!(s);
                if from_set { ask["set"] = shape["set"].clone(); }
                if !opening {
                    const TURNS: [f64; 6] = [0.0, 0.35, -0.35, 0.6, -0.55, 0.2];
                    ask["turn"] = json!(TURNS[slot % TURNS.len()]);
                }
                s.to_string()
            }
            None => {
                let signs = l.raw["signs"].as_array().cloned().unwrap_or_default();
                // A sign alone is one letter, so it is drawn smaller and the material shows.
                if words.is_empty() || (!opening && words.chars().count() == 1) { ask["zoom"] = json!(zoom * 0.55); }
                let words = if words.is_empty() { signs.get(slot % signs.len().max(1)).and_then(Value::as_str).unwrap_or("&").to_string() } else { words };
                for k in ["art", "font", "lead", "cells", "least"] { if !word[k].is_null() { ask[k] = word[k].clone(); } }
                ask["words"] = json!(stacked(&words, tall, word["upper"].as_bool().unwrap_or(false)));
                words
            }
        };
        if opening && set["cut"].as_bool().unwrap_or(false) { ask["cut"] = json!(true); }
        use sha2::Digest;
        let sum: String = sha2::Sha256::digest(format!("{ask}{}", asset("atelier.js").len()).as_bytes()).iter().take(4).map(|b| format!("{b:02x}")).collect();
        let slug: String = name.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let file = format!("{}-{sum}", if slug.is_empty() { "art" } else { &slug });
        if !jobs.iter().any(|j| j.out.ends_with(&file)) { jobs.push(crate::atelier::Job { ask, out: art.join(&file) }); }
        let lazy = if opening { "" } else { " loading=\"lazy\"" };
        let mask = if kind == "cut" { format!(" style=\"-webkit-mask:url({prefix}{file}-cut.png) center/cover;mask:url({prefix}{file}-cut.png) center/cover\"") } else { String::new() };
        tag(&format!(" src=\"{prefix}{file}.jpg\"{lazy}{mask}"))
    }).into_owned();
    (html, jobs)
}

fn head(l: &Look, title: &str, about: &str) -> String {
    let about = if about.is_empty() { String::new() } else { format!("\n<meta name=\"description\" content=\"{}\">", escape(about)) };
    format!("<!doctype html>\n<html lang=\"en\" data-look=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">\n<title>{}</title>{about}\n<meta name=\"theme-color\" content=\"{}\">\n{}", escape(&l.id), escape(title), l.paper, fonts(l))
}

pub struct Sheet {
    pub html: String,
    pub jobs: Vec<crate::atelier::Job>,
    pub fonts: Vec<String>,
}

/// A whole page in one file for previews. Its pictures go into `art` beside it.
pub fn page(look_id: &str, wanted: &[(String, Value)], title: &str, dir: &Path) -> Result<Sheet, String> {
    let l = look(look_id)?;
    let all = wanted.iter().map(|(id, say)| Ok((part(id)?, say.clone()))).collect::<Result<Vec<_>, String>>()?;
    let body = all.iter().map(|(p, say)| render(p, say)).collect::<Result<Vec<_>, _>>()?.join("\n\n");
    let used = once(&all);
    let (body, jobs) = dress(&body, l, "art/", &dir.join("art"), true);
    let html = format!("{}\n<style>\n{}</style>\n</head>\n<body id=\"top\">\n{body}\n<script>\n{}</script>\n</body>\n</html>\n", head(l, title, ""), css_for(l, &used), js_for(l, &used));
    Ok(Sheet { html, jobs, fonts: font_files(l) })
}

static OPENED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// A page that was just made and is worth showing.
pub fn take_opened() -> Option<PathBuf> {
    OPENED.lock().ok()?.take()
}

fn recent_file() -> PathBuf {
    if cfg!(test) { return std::env::temp_dir().join(format!("vouy-looks-{}.json", std::process::id())) }
    crate::config::dir().join("design-looks.json")
}

fn recent() -> Vec<String> {
    std::fs::read_to_string(recent_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn remember(id: &str) {
    let mut all = recent();
    all.retain(|l| l != id);
    all.insert(0, id.into());
    all.truncate(5);
    let _ = std::fs::write(recent_file(), json!(all).to_string());
}

/// Fresh looks first, the ones used lately last.
fn ordered(used: &[String]) -> Vec<&'static Look> {
    let mut all: Vec<&Look> = looks().iter().collect();
    all.sort_by_key(|l| used.iter().position(|u| *u == l.id).map_or(0, |i| used.len() - i));
    all
}

/// A path inside the project, or why not.
fn inside(cwd: &str, p: &str) -> Result<PathBuf, String> {
    let root = Path::new(cwd);
    let given = Path::new(p);
    let rel = if given.is_absolute() { given.strip_prefix(root).map_err(|_| format!("{p} is outside this project."))? } else { given };
    if rel.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(format!("{p} is outside this project."));
    }
    let full = root.join(rel);
    // A link inside the project may still lead out of it.
    let near = full.ancestors().find(|a| a.exists()).and_then(|a| a.canonicalize().ok());
    match (near, root.canonicalize().ok()) {
        (Some(a), Some(r)) if !a.starts_with(&r) => Err(format!("{p} is outside this project.")),
        _ => Ok(full),
    }
}

fn save(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// A page as plain text: `# part`, then `name: words`, and `- row` under a list.
fn read_page(text: &str) -> Vec<Value> {
    const SCHEMA_WORDS: [&str; 19] = ["label", "name", "note", "side", "q", "a", "w", "value", "text", "price", "art", "day", "time", "place", "title", "type", "x", "y", "state"];
    let mut out: Vec<serde_json::Map<String, Value>> = vec![];
    let mut last = String::new();
    static ROWS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([a-z]{2,16})!? rows!?:").unwrap());
    let is_schema = |groups: &[Value], fields: &[&str]| -> bool {
        !groups.is_empty() && groups.iter().all(|g| {
            let tokens: Vec<&str> = g.as_str().unwrap_or_default().split('|').map(str::trim).collect();
            !tokens.is_empty() && tokens.iter().all(|t| !t.is_empty() && (fields.contains(t) || (tokens.len() > 1 && SCHEMA_WORDS.contains(t))))
        })
    };
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !line.chars().any(char::is_alphanumeric) { continue; }
        // `# end-opening` only closes what is open. `# end-name` is a part.
        let bare = line.trim_start_matches(['#', ' ', '/']);
        if line.starts_with(['#', '/']) && (bare == "end" || bare.starts_with("end-") && part(bare).is_err()) { continue; }
        if let Some(rest) = line.strip_prefix("end-") {
            let cur = out.last().and_then(|m| m.get("id")).and_then(Value::as_str);
            if rest == "opening" || part(rest).is_ok() || cur.is_some_and(|id| id == rest) { continue; }
        }
        let line = &*ROWS.replace(line, "$1:");
        // `id: work` names the place for links, never the part.
        let anchored = line.strip_prefix("id:").map(|v| format!("anchor: {}", v.trim().trim_start_matches('#').to_lowercase().replace(' ', "-")));
        let line = anchored.as_deref().unwrap_or(line);
        // `#1048 | Birthday cake` is a row about order 1048, not a part.
        if let Some(id) = line.strip_prefix('#').map(|l| l.trim_start_matches('#').trim()).filter(|l| l.starts_with(char::is_alphabetic) && !l.contains('|')) {
            out.push([("id".to_string(), json!(id.split_whitespace().next()))].into_iter().collect());
            last.clear();
            continue;
        }
        let Some(now) = out.last_mut() else { continue };
        // `word! Pip`, `text Two hours free`, `links rows (Menu) (Visit)`, or the name alone with its words below.
        static GROUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]*(?:\([^()]*\)[^()]*)*)\)").unwrap());
        static BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([a-z]{2,16})(!)?(?: rows\b)?(!)?\s*(:)?\s*(.*)$").unwrap());
        let owner = now["id"].as_str().map(|i| if i.starts_with("open") { "opening" } else { i }).and_then(|i| part(i).ok());
        let known = |k: &str| k == "anchor" || k == "field" || k == "art" || owner.is_some_and(|p| p.names("needs").contains(&k) || p.names("may").contains(&k) || p.lists().contains(&k));
        if let Some(c) = BARE.captures(line).filter(|c| known(&c[1]) && c.get(4).is_none() && !line.contains('[')) {
            let (key, rest) = (c[1].to_string(), c[5].trim());
            let named = c.get(2).or(c.get(3)).is_some() || line.contains(" rows") || rest.is_empty() || rest.starts_with('(') || !now.contains_key(&key) && !(now.get(&last).is_none() && !last.is_empty());
            if named {
                last = key;
                let rest_trim = rest.trim_end_matches(':').trim();
                let groups: Vec<Value> = if rest_trim.starts_with('(') && rest_trim.ends_with(')') { GROUP.captures_iter(rest_trim).map(|r| json!(r[1].trim())).collect() } else { vec![] };
                let schema_hdr = owner.and_then(|p| p.list(&last)).is_some_and(|fields| is_schema(&groups, &fields));
                if schema_hdr {
                    // Copied column names like `links rows (label)` or `items! rows (q | a)` are only a field header.
                } else if !groups.is_empty() { now.insert(last.clone(), json!(groups)); }
                else if !rest.is_empty() { now.insert(last.clone(), if last == "field" { rest.parse::<u64>().map_or(json!(rest), |n| json!(n)) } else { json!(rest) }); }
                continue;
            }
        }
        // `rows![a | b | c | d]` holds the rows; `rows![name|note]: a | b` only repeats the names.
        static BRACKET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([a-z]{2,16})!?:? ?\[(.*?)\]:?\s*(.*)$").unwrap());
        if let Some(c) = BRACKET.captures(line) {
            last = c[1].to_string();
            let names = c[2].split('|').all(|w| !w.trim().is_empty() && w.trim().chars().all(|c| c.is_ascii_lowercase()));
            let v = if c[3].is_empty() && !names { c[2].trim().to_string() } else { c[3].trim().to_string() };
            if !v.is_empty() { now.insert(last.clone(), json!(v)); }
        } else if let Some(row) = line.strip_prefix("- ").filter(|_| !last.is_empty()) {
            match now.get_mut(&last) {
                Some(Value::Array(l)) => l.push(json!(row.trim())),
                Some(first) => { *first = json!([first.clone(), row.trim()]); }
                None => { now.insert(last.clone(), json!([row.trim()])); }
            }
        } else if let Some((k, v)) = line.split_once(':').map(|(k, v)| (k.trim_end_matches('!'), v)).filter(|(k, _)| k.len() < 16 && k.chars().all(|c| c.is_ascii_lowercase())) {
            last = k.to_string();
            let v = v.trim();
            let schema_hdr = v.starts_with('(') && v.ends_with(')') && owner.and_then(|p| p.list(&last)).is_some_and(|fields| {
                let groups: Vec<Value> = GROUP.captures_iter(v).map(|r| json!(r[1].trim())).collect();
                is_schema(&groups, &fields)
            });
            if !v.is_empty() && !schema_hdr { now.insert(last.clone(), if k == "field" { v.parse::<u64>().map_or(json!(v), |n| json!(n)) } else { json!(v) }); }
        } else if !last.is_empty() {
            let rows = owner.is_some_and(|p| p.lists().contains(&last.as_str()));
            match now.get_mut(&last) {
                None => { now.insert(last.clone(), if rows { json!([line]) } else { json!(line) }); }
                Some(Value::Array(l)) => l.push(json!(line)),
                Some(first) if rows => { *first = json!([first.clone(), line]); }
                Some(Value::String(t)) => { t.push(' '); t.push_str(line); }
                _ => {}
            }
        }
    }
    out.into_iter().map(Value::Object).collect()
}

/// Rows that came on one line, cut back into rows.
fn rows(text: &str, fields: usize) -> Vec<Value> {
    let cells: Vec<&str> = text.split('|').map(str::trim).collect();
    let n = fields.max(1);
    // `Work | #work` means the same as `Work > #work`.
    if let (1, [name, to]) = (n, &cells[..]) {
        if to.starts_with(['#', '/']) || to.starts_with("http") || to.starts_with("mailto:") { return vec![json!(format!("{name} > {to}"))]; }
    }
    let links: Vec<&str> = text.split(", ").collect();
    if n == 1 && links.len() > 1 && links.iter().all(|l| l.contains(" > ")) { return links.iter().map(|l| json!(l.trim())).collect() }
    // Rows split by commas: the last cell of one and the first of the next share a cell.
    if n > 1 && cells.len() > n && (cells.len() - 1) % (n - 1) == 0 && (n - 1..cells.len() - 1).step_by(n - 1).all(|i| cells[i].contains(", ")) {
        let (mut out, mut row) = (vec![], vec![]);
        for (i, cell) in cells.iter().enumerate() {
            if i > 0 && i % (n - 1) == 0 && i + 1 < cells.len() {
                let (end, next) = cell.split_once(", ").unwrap_or((cell, ""));
                row.push(end);
                out.push(json!(row.join(" | ")));
                row = vec![next];
            } else { row.push(cell); }
        }
        out.push(json!(row.join(" | ")));
        return out;
    }
    if cells.len() > n && cells.len() % n == 0 { cells.chunks(n).map(|c| json!(c.join(" | "))).collect() } else { vec![json!(text)] }
}

/// Leaves out what does not fit and says so, so one slip never costs the whole page.
fn usable(a: &Value) -> Result<(Vec<(&'static Part, Value)>, String), String> {
    let list = match &a["parts"] {
        Value::Array(l) if !l.is_empty() => l.clone(),
        _ => match a["page"].as_str().or(a["parts"].as_str()) { Some(t) => read_page(t), None => return wanted(a).map(|l| (l, String::new())) },
    };
    let (mut good, mut notes) = (vec![], vec![]);
    for v in &list {
        let (p, mut say) = match wanted(&json!({"parts": [v]})) { Ok(mut l) => l.remove(0), Err(e) => { notes.push(e); continue } };
        let known: Vec<&str> = [p.names("needs"), p.names("may"), p.lists(), vec!["id", "part", "art", "anchor", "field", "text", "title"]].concat();
        if let Some(o) = say.as_object_mut() {
            let extra: Vec<String> = o.keys().filter(|k| !known.contains(&k.as_str())).cloned().collect();
            for k in &extra { o.remove(k); }
            if !extra.is_empty() { notes.push(format!("{} has no {}, so it was left out.", p.id, extra.join(", "))) }
            for l in p.lists() {
                let n = p.list(l).map_or(1, |f| f.len());
                match o.get_mut(l) {
                    Some(v @ Value::String(_)) => { let all = rows(v.as_str().unwrap_or_default(), n); *v = json!(all); }
                    Some(Value::Array(all)) => if let Some(first) = all.first().and_then(Value::as_str).map(|f| rows(f, n)) { all.splice(..1, first); },
                    _ => {}
                }
            }
            // A link without words would show its address.
            let bare: Vec<String> = o.iter().filter(|(k, v)| *k != "anchor" && v.as_str().is_some_and(|t| t.starts_with('#') && !t.contains(' '))).map(|(k, _)| k.clone()).collect();
            for k in bare { o.remove(&k); notes.push(format!("{}'s {k} had an address but no words, so it was left out.", p.id)); }
        }
        match render(p, &say) { Ok(_) => good.push((p, say)), Err(e) => notes.push(format!("Not built: {e}")) }
    }
    if good.is_empty() { return Err(if notes.is_empty() { "Send page: \"# opening\\ntitle: ...\\nword: ...\".".into() } else { notes.join(" ") }) }
    Ok((good, notes.iter().map(|n| format!(" {n}")).collect()))
}

fn wanted(a: &Value) -> Result<Vec<(&'static Part, Value)>, String> {
    let list = match &a["parts"] {
        Value::Array(l) => l.clone(),
        _ if a["part"].is_object() => vec![a["part"].clone()],
        _ => return Err("Send parts: a list like {\"id\": \"opening\", \"title\": \"...\", \"word\": \"...\"}.".into()),
    };
    if list.is_empty() { return Err("Send at least one part.".into()) }
    list.iter().map(|v| {
        let id = v["id"].as_str().or(v["part"].as_str()).or(v.as_str()).unwrap_or_default();
        // `end` or `menu` alone still says which part is meant.
        let near = || parts().iter().find(|p| !id.is_empty() && (p.id.starts_with(&format!("{id}-")) || p.id.ends_with(&format!("-{id}"))));
        let p = if id.starts_with("open") { part("opening")? } else { part(id).or_else(|e| near().ok_or(e))? };
        let mut say = if v.is_object() { v.clone() } else { json!({}) };
        if p.id == "opening" && text_of(&say["word"]).is_none() && let Some(first) = text_of(&say["title"]).and_then(|t| t.split_whitespace().next().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())) {
            say["word"] = json!(first);
        }
        Ok((p, say))
    }).collect()
}

fn is_react(cwd: &str) -> bool {
    std::fs::read_to_string(Path::new(cwd).join("package.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|p| p["dependencies"]["react"].is_string())
}

/// Gives every link a place: a section named like it, one that talks about it, or the end of the page.
fn connect(html: &str) -> String {
    static TO: LazyLock<Regex> = LazyLock::new(|| Regex::new("href=\"#([^\"]*)\"").unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new("<[a-z]+(?: [^>]*?)? data-part=\"([^\"]+)\"[^>]*>").unwrap());
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(" id=\"([^\"]+)\"").unwrap());
    let mut html = html.to_string();
    let mut asked: Vec<String> = TO.captures_iter(&html).map(|c| c[1].to_string()).filter(|a| a != "top" && (a.is_empty() || !html.contains(&format!(" id=\"{a}\"")))).collect();
    asked.sort();
    asked.dedup();
    for a in asked {
        let tags: Vec<(std::ops::Range<usize>, String)> = TAG.captures_iter(&html).map(|c| (c.get(0).unwrap().range(), c[1].to_string())).collect();
        let kind = |i: usize| tags[i].1.split_once('-').map_or("", |k| k.0);
        let text = |i: usize| html[tags[i].0.end..tags.get(i + 1).map_or(html.len(), |t| t.0.start)].to_lowercase();
        let all = || (0..tags.len()).filter(|i| kind(*i) != "nav");
        let word = a.to_lowercase().replace('-', " ");
        let end = all().rfind(|i| matches!(kind(*i), "end" | "act"));
        let Some(i) = (if a.is_empty() { end } else {
            all().find(|i| tags[*i].1.ends_with(&format!("-{a}"))).or_else(|| all().find(|i| *i > 1 && text(*i).contains(&word))).or(end)
        }) else { continue };
        let open = &html[tags[i].0.clone()];
        let (from, to) = (format!("href=\"#{a}\""), ID.captures(open).map(|c| c[1].to_string()));
        match to {
            Some(id) => html = html.replace(&from, &format!("href=\"#{id}\"")),
            None => {
                let id = if a.is_empty() { "end".to_string() } else { a.clone() };
                let at = tags[i].0.start + open.find(" data-part").unwrap_or(0);
                html.insert_str(at, &format!(" id=\"{id}\""));
                html = html.replace(&from, &format!("href=\"#{id}\""));
            }
        }
    }
    html
}

fn lost_links(html: &str) -> String {
    static TO: LazyLock<Regex> = LazyLock::new(|| Regex::new("href=\"#([^\"]+)\"").unwrap());
    let mut lost: Vec<&str> = TO.captures_iter(html).filter_map(|c| c.get(1)).map(|m| m.as_str()).filter(|a| *a != "top" && !html.contains(&format!(" id=\"{a}\""))).collect();
    lost.sort();
    lost.dedup();
    if lost.is_empty() { String::new() } else { format!(" Links to #{} lead nowhere: give those sections an anchor.", lost.join(", #")) }
}

/// A page needs a beginning, a middle and an end. A tool does not.
fn lacks(html: &str) -> String {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new("data-part=\"([^\"]+)\"").unwrap());
    let groups: Vec<&str> = ID.captures_iter(html).filter_map(|c| part(c.get(1)?.as_str()).ok()).map(|p| p.group.as_str()).filter(|g| *g != "menu").collect();
    if groups.contains(&"app") { return String::new() }
    let mut out = vec![];
    if !groups.contains(&"opening") && groups.first() != Some(&"type") { out.push("an opening".to_string()) }
    let has_end = groups.contains(&"ending");
    let count = groups.iter().filter(|g| **g != "ending").count() + usize::from(has_end);
    if count < 5 { out.push(format!("{} more moments of different kinds, such as a story, something to pick or turn, or giant words", 5 - count)) }
    if !has_end { out.push("an ending".into()) }
    if out.is_empty() { return String::new() }
    format!(" THIN PAGE, not ready to show: it still needs {}. Send only those with action=add (after=part to place them), before anything else.", out.join(", "))
}

fn start(a: &Value, cwd: &str) -> Result<String, String> {
    let l = look(a["look"].as_str().unwrap_or_default())?;
    let (mut all, notes) = usable(a)?;
    // Never stack two footers: if both end-name and end-grass are present, keep only the last one.
    if let Some(keep) = all.iter().rposition(|(p, _)| matches!(p.id.as_str(), "end-name" | "end-grass")) {
        let mut idx = 0usize;
        all.retain(|(p, _)| {
            let cur = idx;
            idx += 1;
            !matches!(p.id.as_str(), "end-name" | "end-grass") || cur == keep
        });
    }
    // The menu lies on the opening, and the page ends with its ending.
    all.sort_by_key(|(p, _)| match p.group.as_str() { "menu" => 0, "opening" => 1, "ending" if p.id == "end-call" => 3, "ending" => 4, _ => 2 });
    let sections = all.iter().map(|(p, say)| render(p, say)).collect::<Result<Vec<_>, _>>()?;
    let sections: Vec<String> = connect(&sections.join("\u{1}")).split('\u{1}').map(str::to_string).collect();
    let used = once(&all);
    let title = a["title"].as_str().unwrap_or("Untitled");
    let react = match a["format"].as_str() { Some(f) => f == "react", None => is_react(cwd) && !a["file"].as_str().is_some_and(|f| f.ends_with(".html")) };
    let near = a["file"].as_str().filter(|f| f.ends_with(".html")).and_then(|f| Path::new(f).parent()).map(|d| d.to_string_lossy().replace('\\', "/")).filter(|d| !d.is_empty());
    // A React project serves pictures from `public`.
    let (prefix, art) = if react { ("/site/", "public/site".to_string()) } else { ("art/", near.map_or("art".to_string(), |d| format!("{d}/art"))) };
    let (body, jobs) = dress(&sections.join("\u{1}"), l, prefix, &inside(cwd, &art)?, false);
    let sections: Vec<String> = body.split('\u{1}').map(str::to_string).collect();
    let body = sections.join("\n\n");
    let mut files: Vec<(String, String)> = vec![];
    let shown;
    if react {
        let dir = a["file"].as_str().filter(|f| !f.ends_with(".html")).unwrap_or(if Path::new(cwd).join("src").is_dir() { "src/site" } else { "components/site" }).trim_end_matches('/').to_string();
        let mut names: Vec<String> = vec![];
        for ((p, _), html) in all.iter().zip(&sections) {
            let mut name = component(&p.id);
            if names.contains(&name) { name = format!("{name}{}", names.len() + 1); }
            files.push((format!("{dir}/{name}.tsx"), format!("export function {name}() {{\n  return (\n{}\n  );\n}}\n", jsx(html).lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n"))));
            names.push(name);
        }
        let imports: String = names.iter().map(|n| format!("import {{ {n} }} from \"./{n}\";\n")).collect();
        let tags: String = names.iter().map(|n| format!("      <{n} />\n")).collect();
        files.push((format!("{dir}/Page.tsx"), format!("\"use client\";\n\nimport {{ useEffect }} from \"react\";\nimport \"./site.css\";\n{imports}\nexport default function Page() {{\n  useEffect(() => {{\n    let off: (() => void) | undefined;\n    // @ts-expect-error plain script\n    import(\"./site.js\").then(() => {{ off = (window as any).__site.start(); }});\n    return () => off?.();\n  }}, []);\n  return (\n    <>\n{tags}    </>\n  );\n}}\n")));
        files.push((format!("{dir}/site.css"), format!("{}{}", font_files(l).iter().map(|f| format!("@import url(\"{f}\");\n")).collect::<String>(), css_for(l, &used))));
        files.push((format!("{dir}/site.js"), js_for(l, &used)));
        shown = format!("{dir}/Page.tsx");
    } else {
        let file = a["file"].as_str().unwrap_or("index.html").to_string();
        let dir = Path::new(&file).parent().map(|d| d.to_string_lossy().replace('\\', "/")).filter(|d| !d.is_empty()).map(|d| d + "/").unwrap_or_default();
        files.push((format!("{dir}css/site.css"), css_for(l, &used)));
        files.push((format!("{dir}js/site.js"), js_for(l, &used)));
        files.push((file.clone(), format!("{}\n<link rel=\"stylesheet\" href=\"css/site.css\">\n</head>\n<body id=\"top\">\n{body}\n\n<script src=\"js/site.js\"></script>\n</body>\n</html>\n", head(l, title, a["description"].as_str().unwrap_or_default()))));
        shown = file;
    }
    let paths = files.iter().map(|(p, t)| Ok((inside(cwd, p)?, t))).collect::<Result<Vec<_>, String>>()?;
    let taken: Vec<String> = paths.iter().filter(|(p, _)| p.exists()).map(|(p, _)| p.strip_prefix(cwd).unwrap_or(p).display().to_string()).collect();
    // A page made only of ready parts can be made again. Anything written by hand is kept.
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new("<(?:section|article|header|main|footer)(?: [^>]*)?>").unwrap());
    let ours = |t: &str| t.contains("js/site.js") && !t.contains("<style") && BLOCK.find_iter(t).all(|m| m.as_str().contains("data-part=") || !m.as_str().starts_with("<section") && !m.as_str().starts_with("<main"));
    let only_ours = !react && paths.last().and_then(|p| std::fs::read_to_string(&p.0).ok()).is_some_and(|t| ours(&t));
    if !taken.is_empty() && !only_ours {
        return Err(format!("{} already there, so nothing was written. Use action=add to grow that page, or another file.", taken.join(", ")));
    }
    for (p, t) in &paths { save(p, t)?; }
    remember(&l.id);
    crate::atelier::draw_later(jobs, font_files(l));
    if !react && let Ok(mut o) = OPENED.lock() { *o = paths.last().map(|p| p.0.clone()); }
    // An app screen is whole as it is. A page still gets one idea of its own.
    let next = if used.iter().any(|p| p.group == "app") {
        " This screen is complete and its menu, chart and list already work: change words or add rows in place, never rewrite it."
    } else {
        " Every section works and moves by itself. Change words with small edits, never rewrite the page. Only if you have a strong idea no other project could use, add one <section class=\"pad in\" data-field=\"1\"> of your own."
    };
    Ok(format!(
        "Built {shown} in {}: {}. It works on phones and honours reduced motion. Its pictures are finished art drawn into {art}, not placeholders: do not make others, swap one only for a photo the user gave.{}{notes}{}{next} Then look once with preview_audit, which waits for the pictures.",
        l.name, used.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", "), lost_links(&body), lacks(&body)
    ))
}

/// Where the element that starts at `at` ends.
fn end_of(html: &str, at: usize) -> Option<usize> {
    let name = tag_of(&html[at..]).name;
    let (mut depth, mut i) = (0i32, at);
    for piece in pieces(&html[at..]) {
        if piece.starts_with('<') && !piece.starts_with("<!") {
            let t = tag_of(piece);
            if t.name == name { depth += if t.close { -1 } else { 1 }; }
        }
        i += piece.len();
        if depth == 0 { return Some(i) }
    }
    None
}

/// Where the page's part `id` starts.
fn start_of(html: &str, id: &str) -> Option<usize> {
    let at = html.find(&format!("data-part=\"{id}\""))?;
    html[..at].rfind('<')
}

fn add(a: &Value, cwd: &str) -> Result<String, String> {
    let name = a["file"].as_str().unwrap_or("index.html");
    let file = inside(cwd, name)?;
    let mut html = std::fs::read_to_string(&file).map_err(|_| format!("{name} was not found. Use action=start for a new page."))?;
    let dir = file.parent().unwrap_or(Path::new(cwd)).to_path_buf();
    let (css_at, js_at) = (dir.join("css/site.css"), dir.join("js/site.js"));
    let (Ok(mut css), Ok(mut js)) = (std::fs::read_to_string(&css_at), std::fs::read_to_string(&js_at)) else {
        return Err(format!("{name} was not made with action=start, so its styles do not fit these parts."));
    };
    let l = look(css.split_once("/* look: ").and_then(|r| r.1.split_whitespace().next()).unwrap_or_default())?;
    let (all, notes) = usable(a)?;
    let mut fresh = vec![];
    for (p, say) in &all {
        let one = render(p, say)?;
        // The same part sent again is a better version of it, not a second one.
        match start_of(&html, &p.id).and_then(|s| Some((s, end_of(&html, s)?))) {
            Some((s, e)) => html.replace_range(s..e, &one),
            None => fresh.push(one),
        }
    }
    let new = fresh.join("\n\n");
    let at = match a["after"].as_str() {
        Some(id) if start_of(&html, id).is_some() => start_of(&html, id).and_then(|s| end_of(&html, s)).ok_or_else(|| format!("{name} has no part '{id}'."))?,
        _ => ["end-name", "end-grass", "end-call"].iter().filter_map(|id| start_of(&html, id)).min().or_else(|| html.find("<script")).ok_or_else(|| format!("{name} has no place for a new part."))?,
    };
    if new.is_empty() {} else if a["after"].as_str().is_some_and(|id| start_of(&html, id).is_some()) { html.insert_str(at, &format!("\n\n{new}")) } else { html.insert_str(at, &format!("{new}\n\n")) }
    for p in once(&all) {
        if !css.contains(&format!("/* {} */", p.id)) { css.push_str(&part_css(l, p)); }
        if (!p.js.is_empty() || p.id == "opening") && !js.contains(&format!("PARTS['{}'] =", p.id)) {
            let end = js.find("\nwindow.__site").ok_or("js/site.js was changed, so the new part's script has no place.")?;
            js.insert_str(end, &part_js(l, p));
        }
    }
    let (dressed, jobs) = dress(&connect(&html), l, "art/", &dir.join("art"), false);
    html = dressed;
    save(&css_at, &css)?;
    save(&js_at, &js)?;
    save(&file, &html)?;
    crate::atelier::draw_later(jobs, font_files(l));
    Ok(format!("Added {} to {name}.{}{notes}{}", once(&all).iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", "), lost_links(&html), lacks(&html)))
}

fn change_look(a: &Value, cwd: &str) -> Result<String, String> {
    static LOOK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)/\* look: .*?/\* end look \*/\n?").unwrap());
    static FONTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:<link rel="stylesheet" data-look href="[^"]*">\s*?\n?)+"#).unwrap());
    let l = look(a["look"].as_str().unwrap_or_default())?;
    let name = a["file"].as_str().unwrap_or("index.html");
    let file = inside(cwd, name)?;
    let html = std::fs::read_to_string(&file).map_err(|_| format!("{name} was not found."))?;
    let css_at = file.parent().unwrap_or(Path::new(cwd)).join("css/site.css");
    let css = std::fs::read_to_string(&css_at).map_err(|_| format!("{name} was not made with action=start."))?;
    if !LOOK.is_match(&css) { return Err("The look was edited out of css/site.css. Change the colours there.".into()) }
    static FIRST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)/\* opening \*/\n.*?/\* end opening \*/").unwrap());
    static MOVES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)// opening\n.*?// end opening").unwrap());
    let js_at = css_at.with_file_name("../js/site.js");
    let js_at = js_at.canonicalize().unwrap_or(js_at);
    let js = std::fs::read_to_string(&js_at).map_err(|_| "js/site.js was not found.")?;
    let (style, script) = opening(l);
    let css = LOOK.replace(&css, regex::NoExpand(&look_css(l))).into_owned();
    save(&css_at, &FIRST.replace(&css, regex::NoExpand(&style)))?;
    save(&js_at, &MOVES.replace(&js, regex::NoExpand(&script)))?;
    static HTML_LOOK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(<html\b[^>]*?)\s+data-look="[^"]*""#).unwrap());
    let html = HTML_LOOK.replace(&html, format!("$1 data-look=\"{}\"", escape(&l.id))).into_owned();
    let (html, jobs) = dress(&FONTS.replace(&html, regex::NoExpand(&format!("{}\n", fonts(l)))), l, "art/", &file.parent().unwrap_or(Path::new(cwd)).join("art"), false);
    save(&file, &html)?;
    crate::atelier::draw_later(jobs, font_files(l));
    remember(&l.id);
    Ok(format!("{name} now wears {}.", l.name))
}

fn component(id: &str) -> String {
    id.split('-').map(|w| w[..1].to_uppercase() + &w[1..]).collect()
}

/// `-webkit-mask` is `WebkitMask` in React. Variables keep their name.
fn style_name(k: &str) -> String {
    if k.starts_with("--") { return k.into() }
    k.split('-').enumerate().map(|(i, w)| if i == 0 { w.to_string() } else { w[..1].to_uppercase() + &w[1..] }).collect()
}

fn jsx(html: &str) -> String {
    static ATTR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([\w-]+)(?:="([^"]*)")?"#).unwrap());
    pieces(html)
        .into_iter()
        .map(|p| {
            if !p.starts_with('<') { return p.replace('{', "&#123;").replace('}', "&#125;") }
            let t = tag_of(p);
            if t.close { return p.to_string() }
            let attrs: String = ATTR.captures_iter(p[1 + t.name.len()..].trim_end_matches('>')).map(|c| {
                let v = c.get(2).map(|m| m.as_str());
                match (&c[1], v) {
                    ("style", Some(v)) => format!(" style={{{{ {} }} as React.CSSProperties}}", v.split(';').filter_map(|s| s.split_once(':')).map(|(k, v)| format!("{:?}: {:?}", style_name(k.trim()), v.trim())).collect::<Vec<_>>().join(", ")),
                    (k, v) => {
                        let k = match k { "class" => "className", "for" => "htmlFor", "tabindex" => "tabIndex", "novalidate" => "noValidate", k => k };
                        match (k, v) {
                            ("tabIndex" | "rows", Some(v)) => format!(" {k}={{{v}}}"),
                            (_, Some(v)) => format!(" {k}=\"{v}\""),
                            (_, None) => format!(" {k}"),
                        }
                    }
                }
            }).collect();
            format!("<{}{attrs}{}>", t.name, if VOID.contains(&t.name) { " /" } else { "" })
        })
        .collect()
}

pub fn run(a: &Value, cwd: &str) -> Result<String, String> {
    let has = |hay: &str| a["query"].as_str().is_none_or(|q| q.to_lowercase().split_whitespace().any(|w| hay.to_lowercase().contains(w)));
    match a["action"].as_str().unwrap_or("parts") {
        "looks" => {
            let used = recent();
            let all = ordered(&used);
            let some: Vec<_> = all.iter().filter(|l| has(&l.about)).collect();
            let some = if some.is_empty() { all.iter().collect() } else { some };
            let looks = some.iter().map(|l| format!("{}: {}{}", l.id, l.about, if used.contains(&l.id) { " (used lately, prefer another)" } else { "" })).collect::<Vec<_>>().join("\n");
            Ok(if a["query"].is_string() { looks } else { format!("LOOKS\n{looks}\n\nPARTS\n{}", run(&json!({"action": "parts"}), cwd)?) })
        }
        "parts" => {
            let mut out = String::from("Send page as text, like this:\n# info-menu\nanchor: menu\ntitle: On the counter\nitems:\n- Flat white | steamed milk | 3.20\n- Filter | brewed fresh | 3.00\n# end-name\nbrand: Fennel\nAlways \"name: words\", and every row on its own line. ! is needed. A link is \"Label > #anchor\". anchor names a section for links; field 0 to 3 sets its colour. Words show on the page exactly as written.\n");
            out.push_str("art is an image path with \"| alt\", or up to 8 letters that get made in the look's own material. Leave it out and a fitting picture is made.\n");
            for p in parts().iter().filter(|p| has(&format!("{} {} {}", p.id, p.group, p.about))) { out.push_str(&p.line()); out.push('\n'); }
            Ok(out)
        }
        "start" => start(a, cwd),
        "add" => add(a, cwd),
        "look" => change_look(a, cwd),
        other => Err(format!("No action '{other}'. Use looks, parts, start, add or look.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("vouy-kit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap().to_string_lossy().to_string()
    }

    fn everything() -> Vec<(String, Value)> {
        parts().iter().map(|p| (p.id.clone(), p.sample())).collect()
    }

    #[test]
    fn copy_is_escaped() {
        let html = render(part("opening").unwrap(), &json!({"word": "A", "title": "<img src=x onerror=alert(1)> & \"co\"", "action": "Go > javascript:alert(1)"})).unwrap();
        assert!(html.contains("&lt;img src=x onerror=alert(1)&gt; &amp; &quot;co&quot;"));
        assert!(!html.contains("<img src") && !html.contains("javascript:") && html.contains("href=\"#\""));
    }

    #[test]
    fn missing_and_unknown_words_are_named() {
        let e = render(part("opening").unwrap(), &json!({})).unwrap_err();
        assert!(e.contains("needs title"), "{e}");
        assert!(render(part("opening").unwrap(), &json!({"title": "a", "headline": "b"})).unwrap_err().contains("no headline"));
    }

    #[test]
    fn every_part_fits_every_look() {
        assert_eq!((looks().len(), parts().len()), (15, 29));
        for l in looks() {
            let html = page(&l.id, &everything(), "All", Path::new("/x")).unwrap().html;
            assert!(!html.contains("{{"), "{}", l.id);
        }
        for p in parts() {
            assert!(!p.name.is_empty() && !p.css.is_empty() && p.html.starts_with('<'), "{}", p.id);
            let html = render(p, &p.sample()).unwrap();
            assert_eq!(end_of(&html, 0), Some(html.len()), "{} does not close", p.id);
        }
    }

    #[test]
    fn looks_can_be_read() {
        let lum = |h: &str| { let c = |i: usize| { let v = u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f64 / 255.; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }; 0.2126 * c(1) + 0.7152 * c(3) + 0.0722 * c(5) };
        let contrast = |a: &str, b: &str| { let (a, b) = (lum(a), lum(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) };
        for l in looks() {
            let s = |k: &str| l.raw[k].as_str().unwrap();
            let mut pairs = vec![(s("ink"), s("paper")), (s("muted"), s("paper")), (s("on"), s("accent"))];
            pairs.extend((0..3).map(|i| (l.raw["fields"][i][0].as_str().unwrap(), l.raw["fields"][i][1].as_str().unwrap())));
            for (a, b) in pairs { assert!(contrast(a, b) >= 4.5, "{} {a} on {b}: {:.2}", l.id, contrast(a, b)); }
        }
    }

    #[test]
    fn a_page_is_made_grown_and_restyled() {
        let d = folder("page");
        let ask = json!({"look": "lima", "title": "Boats", "parts": [{"id": "opening", "title": "Out by nine", "action": "Book > #book"}, {"id": "end-name", "brand": "Boats"}]});
        let said = start(&ask, &d).unwrap();
        assert!(!said.contains("lead nowhere") && said.len() < 1100, "{said}");
        assert!(start(&ask, &d).is_ok());
        let at = Path::new(&d).join("index.html");
        let made = std::fs::read_to_string(&at).unwrap();
        std::fs::write(&at, made.replace("</body>", "<section>mine</section></body>")).unwrap();
        assert!(start(&ask, &d).unwrap_err().contains("already there"));
        std::fs::write(&at, made).unwrap();
        add(&json!({"parts": [{"id": "act-form", "anchor": "book", "title": "Book", "action": "Send", "fields": ["Name | text"]}]}), &d).unwrap();
        let html = std::fs::read_to_string(Path::new(&d).join("index.html")).unwrap();
        assert!(html.find("act-form").unwrap() < html.find("end-name").unwrap() && html.contains("id=\"book\""));
        add(&json!({"after": "opening", "parts": [{"id": "type-band", "words": ["a"]}]}), &d).unwrap();
        let html = std::fs::read_to_string(Path::new(&d).join("index.html")).unwrap();
        assert!(html.find("type-band").unwrap() < html.find("act-form").unwrap());
        change_look(&json!({"look": "valley"}), &d).unwrap();
        let css = std::fs::read_to_string(Path::new(&d).join("css/site.css")).unwrap();
        assert!(css.contains("look: valley") && !css.contains("look: lima") && css.contains(".act-form"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn paths_stay_inside() {
        let d = folder("inside");
        for p in ["../x.html", "/etc/x.html", "a/../../x.html"] { assert!(inside(&d, p).is_err(), "{p}"); }
        assert!(inside(&d, "web/index.html").is_ok());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn react_export_is_valid_shape() {
        let d = folder("react");
        std::fs::write(Path::new(&d).join("package.json"), r#"{"dependencies":{"react":"19"}}"#).unwrap();
        start(&json!({"look": "keys", "parts": [{"id": "act-form", "title": "A {b}", "action": "Go", "fields": ["Name | text"]}]}), &d).unwrap();
        let t = std::fs::read_to_string(Path::new(&d).join("components/site/ActForm.tsx")).unwrap();
        assert!(t.contains("className=") && t.contains("noValidate") && t.contains("A &#123;b&#125;") && t.contains(" required />") && !t.contains("class="), "{t}");
        let _ = std::fs::remove_dir_all(d);
    }

    /// The kit has to pass the same check as everyone else's work.
    #[test]
    fn no_part_looks_generated() {
        let mut bad = vec![];
        for p in parts() {
            let d = folder(&format!("slop-{}", p.id));
            save(&Path::new(&d).join("index.html"), &page("lima", &[(p.id.clone(), p.sample())], "x", Path::new(&d)).unwrap().html).unwrap();
            let said = crate::toolkit::design::slop_check(Path::new(&d)).unwrap();
            if !said.contains("nothing that looks generated") { bad.push(format!("{}: {said}", p.id)) }
            let _ = std::fs::remove_dir_all(d);
        }
        assert!(bad.is_empty(), "{}", bad.join("\n\n"));
    }

    #[test]
    fn a_page_can_be_plain_text() {
        let d = folder("text");
        let said = start(&json!({"look": "keys", "title": "Pip", "page": "# nav-plain\nbrand: Pip\nlinks:\n- How > #how\n\n# opening\ntitle: Your week: sorted\naction: Download > #get\nmood: happy\n\n# info-facts\nanchor: how\nfield: 2\nitems:\n- 1 | calendar, free\n- 6 | euros for all\n\n# story-ink\n\n# nonsense\ntitle: x"}), &d).unwrap();
        let html = std::fs::read_to_string(Path::new(&d).join("index.html")).unwrap();
        assert!(html.contains("Your week: sorted") && html.contains("euros for all") && html.contains("id=\"how\"") && !html.contains("happy"), "{html}");
        assert!(said.contains("no mood") && said.contains("Not built: story-ink") && said.contains("nonsense"), "{said}");
        assert!(said.contains("THIN PAGE") && said.contains("3 more moments") && said.contains("an ending") && !said.contains("an opening"), "{said}");
        let said = add(&json!({"page": "# end-grass\nbrand: Pip"}), &d).unwrap();
        assert!(said.contains("2 more moments") && !said.contains("an ending"), "{said}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn every_way_to_write_a_list_is_understood() {
        let d = folder("lists");
        let page = "# nav-plain\nbrand: Fennel\nlinks: Menu > #menu | Visit > #visit | Roast > #tuesday\naction: Directions\n# opening\ntitle: Hello\naction: See it > #menu\nmore: #week\n# info-menu\ntitle: The menu\nitems: Flat white | Milk | 3.20\n- Filter | Fresh | 3.00\n# info-facts\nitems![1 | calendar | 6 | euros]\n# story-ink\ntext: Tuesday is roast day.\n# end-name\nbrand: Fennel";
        let said = start(&json!({"look": "keys", "title": "T", "page": page}), &d).unwrap();
        let read = || std::fs::read_to_string(Path::new(&d).join("index.html")).unwrap();
        let html = read();
        assert!(html.contains("Flat white") && html.contains("Filter") && html.matches("class=\"big num\"").count() == 2, "{html}");
        for a in ["menu", "visit", "tuesday"] { assert!(html.contains(&format!("href=\"#{a}\"")) && html.contains(&format!("id=\"{a}\"")) || a == "visit" && !html.contains("#visit"), "{a} {html}"); }
        assert!(!html.contains("href=\"#\"") && !html.contains("#week") && !said.contains("lead nowhere") && said.contains("no words"), "{said}");
        add(&json!({"page": "# info-facts\nitems:\n- 9 | lives"}), &d).unwrap();
        let html = read();
        assert!(html.matches("data-part=\"info-facts\"").count() == 1 && html.contains("lives") && !html.contains("euros"), "{html}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn loose_page_text_is_understood() {
        for page in ["# nav-plain\nbrand! Fennel\nlinks rows (Menu) (Visit)\naction Get directions\n# opening\nword! FENNEL\ntitle! Coffee, roasted here.\ntext Rua da Boavista 88: open daily.\n# info-menu\nanchor: menu\ntitle On the counter\nitems! rows (Flat white | milk | 3.20) (Filter | fresh | 3.00)\n# end-name\nbrand! Fennel",
                     "# nav-plain\nbrand!\nFennel\naction\nGet directions\nlinks\nMenu\nVisit\n# opening\nword!\nFENNEL\ntitle!\nCoffee, roasted here.\ntext\nRua da Boavista 88: open daily.\n# info-menu\nanchor\nmenu\ntitle\nOn the counter\nitems!\nFlat white | milk | 3.20\nFilter | fresh | 3.00\n# end-name\nbrand!\nFennel"] {
            let (all, notes) = usable(&json!({"page": page})).unwrap();
            let of = |id: &str| all.iter().find(|(p, _)| p.id == id).unwrap_or_else(|| panic!("{id} {notes}")).1.clone();
            assert_eq!((of("nav-plain")["links"].clone(), of("nav-plain")["action"].clone()), (json!(["Menu", "Visit"]), json!("Get directions")), "{notes}");
            assert_eq!((of("opening")["word"].clone(), of("opening")["title"].clone()), (json!("FENNEL"), json!("Coffee, roasted here.")));
            assert_eq!(of("opening")["text"], json!("Rua da Boavista 88: open daily."));
            assert_eq!(of("info-menu")["items"].as_array().unwrap().len(), 2, "{notes}");
        }
    }

    #[test]
    fn a_dashboard_keeps_its_rows() {
        let d = folder("board");
        let page = "# app-board\nbrand: Crumb\ntitle!: Good morning\nvalue!: $1,284\nmenu rows: Overview | Orders\npoints rows: Mon | 980\nTue | 1120\nnumbers rows:\n- 18 | Orders today | Up 12%\nrows rows: #1048 | Birthday cake | urgent | 25 min\n#1051 | Two loaves | waiting | Pending\n# end-name\nbrand: Crumb\nlinks rows\n- Work | mailto:a@b.pt";
        run(&json!({"action":"start","look":"keys","title":"Crumb","page":page}), &d).unwrap();
        let html = std::fs::read_to_string(Path::new(&d).join("index.html")).unwrap().lines().map(str::trim).collect::<String>();
        for want in ["Overview", "data-y=\"980\"", "data-y=\"1120\"", "#1048", "#1051", "Orders today</span><span class=\"v num\">18", "href=\"mailto:a@b.pt\""] { assert!(html.contains(want), "{want}"); }
    }

    #[test]
    fn closers_anchors_and_descriptions_are_understood() {
        let d = folder("closers");
        let page = "# nav-plain\nbrand: Lume\n# end-nav\n# opening\ntitle!: Lamps, made by hand\nword!: Lume\n# end-opening\n# show-wall\nid: Our work\nitems! rows:\n- Lobby | Porto | A light-filled lobby shaped by stone, linen and quiet ritual.\n- Lamp | 2024 | photos/lamp.jpg\n- Hall | 2023 | A place, open.\n# end-show-wall\n# end-name\nbrand: Lume\n# end-end-name\n!";
        let said = run(&json!({"action":"start","look":"settle","title":"Lume","page":page}), &d).unwrap();
        assert!(!said.contains("No part") && !said.contains("Not built"), "{said}");
        let html = std::fs::read_to_string(Path::new(&d).join("index.html")).unwrap();
        assert!(html.contains("id=\"our-work\"") && html.contains("src=\"photos/lamp.jpg\"") && !html.contains("src=\"A "), "{html}");
    }

    #[test]
    fn copied_names_and_commas_are_understood() {
        let page = "# nav-plain\nbrand!: Marta\nlinks[label]: Work > #work, About > #about\n# show-wall\n title: Work\nitems![name|note|art]: Hotel | Lobby, Porto | arches, Ovo | Bottles | bottles, Side A | Shop | vinyl\n# info-visit\ntitle!: Come by\nhours[Date|14 March]\n# info-times\nitems![time|name|place|text]\n- 20:00 | Ana | One | First.\n- 21:30 | Kemi | Two | Second.";
        let (all, notes) = usable(&json!({"page": page})).unwrap();
        let of = |id: &str, l: &str| all.iter().find(|(p, _)| p.id == id).unwrap_or_else(|| panic!("{id} {notes}")).1[l].clone();
        assert_eq!(of("nav-plain", "links"), json!(["Work > #work", "About > #about"]));
        assert_eq!(of("show-wall", "items"), json!(["Hotel | Lobby, Porto | arches", "Ovo | Bottles | bottles", "Side A | Shop | vinyl"]));
        assert_eq!(of("info-visit", "hours"), json!(["Date|14 March"]));
        assert_eq!(of("info-times", "items").as_array().unwrap().len(), 2);
    }

    #[test]
    fn whole_pages_and_tools_are_left_alone() {
        let html = |ids: &[&str]| ids.iter().map(|id| render(part(id).unwrap(), &part(id).unwrap().sample()).unwrap()).collect::<String>();
        assert_eq!(lacks(&html(&["nav-plain", "opening", "story-ink", "info-menu", "type-band", "end-grass"])), "");
        assert_eq!(lacks(&html(&["app-board"])), "");
    }

    #[test]
    fn closing_tags_punctuation_and_schema_headers_are_skipped() {
        let launch_start = "# nav-plain\nbrand: Pip\nlinks rows (label)\n- How it works\n- Pricing\nend-nav-plain\n# opening\nword: Pip\n title! Make room for your week.\ntext: Pip reads your calendar and moves the little things out of the way, so you get time back.\naction: Download for Mac\nmore: Free for one calendar · €6/month for all\nend-opening\n# show-screen\ntitle!: A week with a little breathing room\ntext: Pip finds the small, movable things and fits them around what matters.\naction: Download for Mac\nmore: Your calendar stays yours.\nscreen: Your week\nrows! rows (name | note | side)\n- Team sync | 10:00 · 30 min | moved\n- Focus time | 11:00 · 2 hours | kept\n- Pick up parcel | Before 18:00 | fitted in\n- Project review | 15:30 · 1 hour | kept\nend-show-screen\n# end-call\ntitle!: Free time, found.\naction!: Download Pip for Mac\ntext: One calendar is free. All your calendars are €6 a month.\nend-end-call";
        let (all, notes) = usable(&json!({"page": launch_start})).unwrap();
        let of = |id: &str| all.iter().find(|(p, _)| p.id == id).unwrap_or_else(|| panic!("{id} {notes}")).1.clone();
        assert_eq!(of("nav-plain")["links"], json!(["How it works", "Pricing"]));
        assert_eq!(of("opening")["more"], json!("Free for one calendar · €6/month for all"));
        assert_eq!(of("show-screen")["rows"].as_array().unwrap().len(), 4);
        assert_eq!(of("show-screen")["rows"][0], json!("Team sync | 10:00 · 30 min | moved"));
        assert_eq!(of("end-call")["text"], json!("One calendar is free. All your calendars are €6 a month."));

        let launch_add = "# info-questions\ntitle: The simple version\nitems! rows (q | a)\n- What does Pip do? | It reads your calendar.\n- What does free include? | One calendar, free.\n- Does it change events? | No.\nend-info-questions\n# type-band\nwords! rows (w)\n- A little space goes a long way\nend-type-band";
        let (all, notes) = usable(&json!({"page": launch_add})).unwrap();
        let of = |id: &str| all.iter().find(|(p, _)| p.id == id).unwrap_or_else(|| panic!("{id} {notes}")).1.clone();
        assert_eq!(of("info-questions")["items"].as_array().unwrap().len(), 3);
        assert_eq!(of("info-questions")["items"][0], json!("What does Pip do? | It reads your calendar."));
        assert_eq!(of("type-band")["words"], json!(["A little space goes a long way"]));

        let store = "# end-grass\nbrand: Lume\ntext: Considered light, made slowly.\nlinks rows:\n- Lamps > #lamps\n- Basket > #basket\n!\n---\n...\n# story-path\ntitle: From the workbench\nstops rows:\n- Shape | Drawn by hand. | SHAPE\n- Light | Made to live with. | LIGHT\n!";
        let (all, notes) = usable(&json!({"page": store})).unwrap();
        let of = |id: &str| all.iter().find(|(p, _)| p.id == id).unwrap_or_else(|| panic!("{id} {notes}")).1.clone();
        assert_eq!(of("end-grass")["links"], json!(["Lamps > #lamps", "Basket > #basket"]));
        assert_eq!(of("story-path")["stops"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn tidy_preserves_space_between_inline_tags() {
        let out = tidy("<p class=\"num\" aria-live=\"polite\"><b>Basket</b> <span class=\"count\">0</span></p>");
        assert!(out.contains("<b>Basket</b> <span class=\"count\">0</span>"), "{out}");
        let nested = tidy("<section><p><a>One</a> <i>Two</i> <span>Three</span> </p></section>");
        assert!(nested.contains("<a>One</a> <i>Two</i> <span>Three</span></p>"), "{nested}");
    }

    #[test]
    fn multiple_endings_do_not_bypass_thin_page_and_deduplicate_footers() {
        let html = |ids: &[&str]| ids.iter().map(|id| render(part(id).unwrap(), &part(id).unwrap().sample()).unwrap()).collect::<String>();
        let thin = lacks(&html(&["opening", "show-shelf", "end-call", "end-name", "end-grass"]));
        assert!(thin.contains("THIN PAGE") && thin.contains("2 more moments") && !thin.contains("an ending"), "{thin}");

        let d = folder("dedup-footer");
        let page = "# opening\ntitle: Lamps\nword: Lume\n# end-name\nbrand: Lume\n# show-shelf\ntitle: Four lamps\nbasket: Basket\nitems:\n- Bola | Rounded | €140 | BOLA\n# end-call\ntitle: Made by hand\naction: Choose\n# end-grass\nbrand: Lume\ntext: Slowly made.";
        let said = start(&json!({"look": "grain", "title": "Lume", "page": page}), &d).unwrap();
        let built = std::fs::read_to_string(Path::new(&d).join("index.html")).unwrap();
        assert!(built.contains("data-part=\"end-call\""), "{built}");
        assert!(built.contains("data-part=\"end-grass\""), "{built}");
        assert!(!built.contains("data-part=\"end-name\""), "{built}");
        assert!(built.contains("data-look=\"grain\""), "{built}");
        assert!(said.contains("THIN PAGE") && said.contains("2 more moments"), "{said}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn dress_applies_zoom_sculpt_fallback_and_look_motion() {
        let base = look("keys").unwrap();
        // Without props or set.art, empty/single-letter fallback applies zoom * 0.55.
        let mut plain_raw = base.raw.clone();
        if let Some(o) = plain_raw.as_object_mut() { o.remove("props"); }
        if let Some(s) = plain_raw["set"].as_object_mut() { s.remove("art"); }
        let plain = Look { id: "plain".into(), name: "Plain".into(), about: String::new(), paper: base.paper.clone(), ink: base.ink.clone(), accent: base.accent.clone(), raw: plain_raw };
        let wall = render(part("show-wall").unwrap(), &json!({"title": "Work", "items": ["Hotel | Porto", "Ovo | Lisbon"]})).unwrap();
        let (_, jobs) = dress(&wall, &plain, "art/", Path::new("/tmp"), false);
        assert!(!jobs.is_empty());
        assert!((jobs[0].ask["zoom"].as_f64().unwrap() - 0.86 * 0.55).abs() < 1e-6, "{}", jobs[0].ask);

        // With props + motion configured on a look, auto-letter slots cycle 3D props with turn + rotated hue,
        // while explicit multi-character words keep word rendering, and look_css emits motion variables.
        let mut raw = base.raw.clone();
        raw["props"] = json!(["totem", "jelly"]);
        raw["motion"] = json!({"y": "18px", "scale": 0.96, "ease": "cubic-bezier(.16,1,.3,1)", "ms": 640});
        let custom = Look { id: "custom".into(), name: "Custom".into(), about: String::new(), paper: base.paper.clone(), ink: base.ink.clone(), accent: base.accent.clone(), raw };
        let css = look_css(&custom);
        assert!(css.contains("--in-y: 18px;") && css.contains("--in-scale: 0.96;") && css.contains("--in-ease: cubic-bezier(.16,1,.3,1);") && css.contains("--in-ms: 640ms;"), "{css}");

        let mixed = render(part("show-wall").unwrap(), &json!({"title": "Work", "items": ["Hotel | Porto", "Ovo | Lisbon", "Bola | Lamp | BOLA"]})).unwrap();
        let (_, jobs) = dress(&mixed, &custom, "art/", Path::new("/tmp"), false);
        assert_eq!(jobs[0].ask["art"], json!("totem"));
        assert!(jobs[0].ask["turn"].is_number());
        assert_eq!(jobs[1].ask["art"], json!("jelly"));
        assert_ne!(jobs[0].ask["turn"], jobs[1].ask["turn"]);
        assert_eq!(jobs[0].ask["hue"][0], jobs[1].ask["hue"][0]);
        assert_ne!(jobs[0].ask["hue"][1], jobs[1].ask["hue"][1]);
        assert_eq!(jobs[2].ask["words"], json!("BOLA"));
    }

    #[test]
    fn recent_looks_go_last() {
        let all = ordered(&["lima".into(), "keys".into()]);
        assert_eq!(all.last().unwrap().id, "lima");
        assert_eq!(all[all.len() - 2].id, "keys");
    }

    #[test]
    fn the_list_is_short() {
        let text = run(&json!({"action": "parts"}), ".").unwrap();
        assert!(text.len() < 6800, "{}", text.len());
    }

    /// `VOUY_SITES=folder cargo test one_site_a_look -- --ignored` builds a real site in every look, with its phone pictures.
    #[test]
    #[ignore]
    fn one_site_a_look() {
        let (out, name, only) = (std::env::var("VOUY_SITES").unwrap(), std::env::var("VOUY_NAME").unwrap_or("Fennel".into()), std::env::var("VOUY_ONLY").unwrap_or_default());
        for l in looks().iter().filter(|l| only.is_empty() || only.split(',').any(|o| o == l.id)) {
            let d = Path::new(&out).join(&l.id);
            let _ = std::fs::remove_file(d.join("index.html"));
            std::fs::create_dir_all(&d).unwrap();
            let d = d.canonicalize().unwrap();
            for f in ["css/site.css", "js/site.js"] { let _ = std::fs::remove_file(d.join(f)); }
            run(&json!({"action": "start", "look": l.id, "title": name, "page": "# nav-plain\nbrand: Fennel\naction: Book a table\nlinks:\n- Menu\n- Visit\n# opening\nword: Fennel\ntitle: Made slowly, on purpose\ntext: Three things worth crossing town for, and a table by the window.\naction: Book a table\nmore: See what is on\n# end-name\nbrand: Fennel".replace("Fennel", &name)}), &d.to_string_lossy()).unwrap();
        }
        crate::atelier::settle();
    }

    /// `VOUY_SENT=folder cargo test replay -- --ignored --nocapture` answers recorded pages again.
    #[test]
    #[ignore]
    fn replay() {
        for e in std::fs::read_dir(std::env::var("VOUY_SENT").unwrap()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")) {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
            let d = folder("replay");
            for ask in v["sent"].as_array().into_iter().flatten().filter(|a| a["action"] == "start" || a["action"] == "add") {
                println!("{} {}\n   {}\n", e.file_name().to_string_lossy(), ask["action"], run(ask, &d).unwrap_or_else(|e| format!("ERROR {e}")));
            }
        }
    }

    /// `VOUY_KIT_OUT=folder cargo test kit_pages -- --ignored` writes a page per look and part.
    #[test]
    #[ignore]
    fn kit_pages() {
        let out = PathBuf::from(std::env::var("VOUY_KIT_OUT").unwrap());
        let mut jobs = vec![];
        for (i, p) in parts().iter().enumerate() {
            let s = page(&looks()[i % looks().len()].id, &[(p.id.clone(), p.sample())], &p.name, &out).unwrap();
            save(&out.join(format!("part-{}.html", p.id)), &s.html).unwrap();
            jobs.push((s.jobs, s.fonts));
        }
        for l in looks() {
            let all: Vec<(String, Value)> = ["nav-plain", "opening", "story-ink", "show-rail", "info-menu", "end-name"].iter().map(|id| (id.to_string(), part(id).unwrap().sample())).collect();
            let s = page(&l.id, &all, &l.name, &out).unwrap();
            save(&out.join(format!("look-{}.html", l.id)), &s.html).unwrap();
            jobs.push((s.jobs, s.fonts));
        }
        for (j, f) in jobs { crate::atelier::draw_later(j, f); }
        crate::atelier::settle();
    }
}
