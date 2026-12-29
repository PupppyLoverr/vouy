//! Custom properties of CSS and the theme block of Tailwind 4, written and read.

use std::collections::{HashMap, HashSet};

use vds_doc::{Color, Document, Effect, LineHeight, Style, TextStyle, VariableKind, VariableValue};
use vds_export::{css_color, font_family_css};

use super::*;
use crate::ops::colors::{Oklch, from_oklch};
use crate::ops::{css_blocks, free_name, slug};

/// Stands before the block with the styles, which hold more than one value.
const STYLES: &str = "Text, color and effect styles. An import leaves this block out.";

// Writing

fn num(x: f32) -> String {
    let x = (f64::from(x) * 1000.).round() / 1000.;
    format!("{}", if x == 0. { 0. } else { x })
}

/// What a number is for, as far as its name says it, in the words of Tailwind.
fn purpose(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    Some(match () {
        _ if has(&["radius", "corner", "rounded"]) => "radius",
        _ if has(&["weight"]) => "font-weight",
        _ if has(&["leading", "line-height", "line height"]) => "leading",
        _ if has(&["tracking", "letter"]) => "tracking",
        _ if has(&["opacity"]) => "opacity",
        _ if has(&["font", "text", "type"]) => "text",
        _ if has(&["spac", "gap", "padding", "gutter"]) => "spacing",
        _ => return None,
    })
}

/// Whether the name of a variable says that it is for this property.
pub fn suits(name: &str, key: &str) -> bool {
    let wanted = match key {
        "fontSize" => "text",
        k if k.ends_with("Radius") => "radius",
        _ => "spacing",
    };
    purpose(name) == Some(wanted)
}

/// What Tailwind calls the kind of size that a number is for, from its scopes, its uses and its name.
fn namespaces(doc: &Document) -> HashMap<&str, &'static str> {
    let by_key = |key: &str| match key {
        "CORNER_RADIUS" => "radius",
        "FONT_SIZE" | "fontSize" => "text",
        "FONT_WEIGHT" | "fontWeight" => "font-weight",
        "LINE_HEIGHT" | "lineHeight" => "leading",
        "LETTER_SPACING" | "letterSpacing" => "tracking",
        "OPACITY" | "opacity" => "opacity",
        k if k.ends_with("Radius") => "radius",
        _ => "spacing",
    };
    let mut used: HashMap<&str, &'static str> = HashMap::new();
    for n in doc.nodes.values() {
        for (key, id) in &n.variables.bindings {
            used.entry(id).or_insert_with(|| by_key(key));
        }
    }
    let one = |v: &'_ Variable| match v.kind {
        VariableKind::Color => "color",
        VariableKind::Number => match v.scopes.first().filter(|s| *s != "ALL_SCOPES") {
            Some(s) => by_key(s),
            None => used.get(v.id.as_str()).copied().unwrap_or_else(|| purpose(&v.name).unwrap_or("spacing")),
        },
        _ => "",
    };
    doc.variables.iter().map(|(id, v)| (id.as_str(), one(v))).collect()
}

/// The name of each variable in a theme block, by its id.
pub fn theme_names(doc: &Document) -> HashMap<&str, String> {
    let spaces = namespaces(doc);
    let name = |v: &Variable| {
        let plain = property(v);
        match spaces.get(v.id.as_str()) {
            Some(space) if !space.is_empty() && !plain.starts_with(&format!("--{space}-")) => format!("--{space}-{}", plain.trim_start_matches('-')),
            _ => plain,
        }
    };
    doc.variables.iter().map(|(id, v)| (id.as_str(), name(v))).collect()
}

fn shadow(all: &[Effect]) -> String {
    let one = |e: &Effect| {
        let (c, o, r, s, inset) = match e {
            Effect::DropShadow { color, offset, radius, spread, visible: true, .. } => (color, offset, radius, spread, ""),
            Effect::InnerShadow { color, offset, radius, spread, visible: true } => (color, offset, radius, spread, "inset "),
            _ => return None,
        };
        Some(format!("{inset}{}px {}px {}px {}px {}", num(o.x), num(o.y), num(*r), num(*s), css_color(c, 1.)))
    };
    all.iter().filter_map(one).collect::<Vec<_>>().join(", ")
}

pub fn export(doc: &Document, tailwind: bool, notes: &mut Notes) -> String {
    let names = if tailwind { theme_names(doc) } else { HashMap::new() };
    let property = |v: &Variable| names.get(v.id.as_str()).cloned().unwrap_or_else(|| property(v));
    let head = if tailwind { "@theme" } else { ":root" };
    let mut out = if doc.variables.is_empty() { String::new() } else { css_blocks(doc, head, &property) };
    let switches = doc.variables.values().filter(|v| v.kind == VariableKind::Boolean).count();
    if switches > 0 {
        notes.add(format!("CSS has no value for on and off. Left out: {switches}."));
    }
    let mut taken: HashSet<String> = doc.variables.values().map(property).collect();
    let mut keys: Vec<&String> = doc.styles.keys().collect();
    keys.sort_by_cached_key(|k| (doc.style_name(k).to_lowercase(), (*k).clone()));
    let mut lines = String::new();
    for key in keys {
        let name = slug(doc.style_name(key), "style");
        let mut add = |space: &str, parts: Vec<(&str, String)>| {
            let base = free_name(format!("--{space}-{name}"), &mut taken);
            for (part, value) in parts {
                lines.push_str(&format!("  {base}{part}: {value};\n"));
            }
        };
        match &doc.styles[key] {
            Style::Text(t) if tailwind => add("text", type_parts(t)),
            Style::Text(t) => {
                let leading = match t.line_height {
                    LineHeight::Auto => "normal".into(),
                    LineHeight::Pixels(p) => format!("{}px", num(p)),
                    LineHeight::Percent(p) => num(p / 100.),
                };
                let slant = if t.italic { "italic " } else { "" };
                let font = format!("{slant}{} {}px/{leading} {}", t.font_weight, num(t.font_size), font_family_css(&t.font_family));
                add("font", vec![("", font), ("-tracking", format!("{}px", num(t.letter_spacing)))]);
            }
            Style::Fill(paints) => {
                let mut shown = paints.iter().filter(|p| p.visible);
                match (shown.next(), shown.next()) {
                    (Some(p), None) if !matches!(p.kind, vds_doc::PaintKind::Image { .. }) => {
                        let css = vds_export::paint_css(p, vds_doc::Vec2::new(100., 100.));
                        let space = if matches!(p.kind, vds_doc::PaintKind::Solid(_)) { "color" } else { "background-image" };
                        add(space, vec![("", css)]);
                    }
                    _ => notes.add(format!("The style {} is left out. It has a picture or several fills.", brief(doc.style_name(key)))),
                }
            }
            Style::Effect(all) => match shadow(all) {
                s if s.is_empty() => notes.add(format!("The style {} is left out. It has no shadow.", brief(doc.style_name(key)))),
                s => add("shadow", vec![("", s)]),
            },
            Style::Grid(_) => {}
        }
    }
    if !lines.is_empty() {
        let gap = if out.is_empty() { "" } else { "\n" };
        out.push_str(&format!("{gap}/* {STYLES} */\n{head} {{\n{lines}}}\n"));
    }
    out
}

fn type_parts(t: &TextStyle) -> Vec<(&'static str, String)> {
    let mut out = vec![("", format!("{}px", num(t.font_size)))];
    match t.line_height {
        LineHeight::Auto => {}
        LineHeight::Pixels(p) => out.push(("--line-height", format!("{}px", num(p)))),
        LineHeight::Percent(p) => out.push(("--line-height", num(p / 100.))),
    }
    if t.letter_spacing != 0. {
        out.push(("--letter-spacing", format!("{}px", num(t.letter_spacing))));
    }
    out.push(("--font-weight", t.font_weight.to_string()));
    out
}

// Reading

/// A length in pixels, or a plain number. Percent keep their number.
pub fn length(text: &str) -> Option<f32> {
    let text = text.trim();
    let (body, factor) = match text {
        t if t.ends_with("px") => (&t[..t.len() - 2], 1.),
        t if t.ends_with("rem") => (&t[..t.len() - 3], 16.),
        t if t.ends_with('%') => (&t[..t.len() - 1], 1.),
        t => (t, 1.),
    };
    // Rust also reads words such as "inf" as numbers.
    let plain = !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E'));
    let x = body.parse::<f32>().ok().filter(|_| plain)? * factor;
    x.is_finite().then_some(x)
}

pub fn hsl(h: f32, s: f32, l: f32) -> Color {
    let (h, s, l) = (h.rem_euclid(1.) * 12., s.clamp(0., 1.), l.clamp(0., 1.));
    let part = |n: f32| {
        let k = (n + h) % 12.;
        l - s * l.min(1. - l) * (k - 3.).min(9. - k).clamp(-1., 1.)
    };
    Color { r: part(0.), g: part(8.), b: part(4.), a: 1. }
}

pub fn color(text: &str) -> Option<Color> {
    let text = text.trim().to_ascii_lowercase();
    match text.as_str() {
        "white" => return Some(Color::WHITE),
        "black" => return Some(Color::BLACK),
        "transparent" => return Some(Color::TRANSPARENT),
        t if t.len() > 100 => return None,
        _ => {}
    }
    if let Some(hex) = text.strip_prefix('#') {
        return hex.bytes().all(|b| b.is_ascii_hexdigit()).then(|| Color::from_hex(hex)).flatten();
    }
    let (name, rest) = text.split_once('(')?;
    let parts: Vec<&str> = rest.strip_suffix(')')?.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    // A share of 1. Percent count in hundredths, other numbers of `whole`.
    let part = |i: usize, whole: f32| -> Option<f32> {
        let p = parts[i];
        if p == "none" {
            return Some(0.);
        }
        Some(length(p.trim_end_matches("deg"))? / if p.ends_with('%') { 100. } else { whole })
    };
    let alpha = if parts.len() == 4 { part(3, 1.)?.clamp(0., 1.) } else { 1. };
    let share = |i: usize, whole: f32| part(i, whole).map(|v| v.clamp(0., 1.));
    Some(match name.trim() {
        "rgb" | "rgba" => Color { r: share(0, 255.)?, g: share(1, 255.)?, b: share(2, 255.)?, a: alpha },
        "hsl" | "hsla" => hsl(part(0, 360.)?, share(1, 100.)?, share(2, 100.)?).with_alpha(alpha),
        "oklch" => {
            let chroma = if parts[1].ends_with('%') { part(1, 1.)? * 0.4 } else { part(1, 1.)? };
            from_oklch(Oklch { l: share(0, 1.)?, c: chroma.clamp(0., 1.), h: (part(2, 1.)?).to_radians() }).with_alpha(alpha)
        }
        _ => return None,
    })
}

/// The text between quotes, without its escapes.
fn quoted(text: &str) -> Option<String> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut out = String::new();
    let mut chars = text[1..].chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c == quote => return chars.next().is_none().then_some(out),
            '\\' => {
                let mut code = String::new();
                while code.len() < 6
                    && let Some(d) = chars.next_if(char::is_ascii_hexdigit)
                {
                    code.push(d);
                }
                if code.is_empty() {
                    out.extend(chars.next());
                } else {
                    out.push(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32).unwrap_or('\u{fffd}'));
                    chars.next_if(|c| c.is_whitespace());
                }
            }
            c => out.push(c),
        }
    }
    None
}

/// Where a rule applies: to everything, or to a mode by an attribute and its value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Place {
    Everywhere,
    Mode(String, String),
}

/// `None` for rules that say nothing about modes, such as those for a class.
fn place(head: &str) -> Option<Place> {
    let head = head.trim();
    let lower = head.to_ascii_lowercase();
    if lower.starts_with("@theme") || lower.starts_with("@layer") {
        return Some(Place::Everywhere);
    }
    if lower.starts_with("@media") {
        let plain: String = lower.split_whitespace().collect();
        let scheme = plain.strip_prefix("@media(prefers-color-scheme:")?.strip_suffix(')')?;
        return matches!(scheme, "dark" | "light").then(|| Place::Mode("theme".into(), scheme.into()));
    }
    head.split(',').find_map(|one| {
        let one = one.trim();
        let rest = [":root", ":host", "html", "body"].into_iter().find_map(|r| one.strip_prefix(r));
        match rest.unwrap_or(one).trim() {
            "" if rest.is_some() => Some(Place::Everywhere),
            ".dark" => Some(Place::Mode("theme".into(), "dark".into())),
            ".light" => Some(Place::Mode("theme".into(), "light".into())),
            other => {
                let (name, value) = other.strip_prefix("[data-")?.strip_suffix(']')?.split_once('=')?;
                let value = value.trim().trim_matches(['"', '\'']);
                let sound = |s: &str| !s.is_empty() && s.chars().count() <= 200 && !s.contains([']', '[', '"']);
                (sound(name) && sound(value)).then(|| Place::Mode(name.trim().into(), value.into()))
            }
        }
    })
}

struct Line {
    place: Place,
    name: String,
    value: String,
}

/// The custom properties of a style sheet and where they apply.
fn lines(text: &str, notes: &mut Notes) -> Result<Vec<Line>, TokenError> {
    let mut out: Vec<Line> = Vec::new();
    // For each open block where it applies, and whether it holds the styles.
    let mut open: Vec<(Option<Place>, bool)> = Vec::new();
    let (mut buf, mut round, mut styles) = (String::new(), 0usize, false);
    let mut other = 0usize;
    let mut chars = text.chars().peekable();
    let broken = |why: &str| Err(TokenError::Broken(why.into()));
    let mut take = |buf: &mut String, open: &[(Option<Place>, bool)]| -> Result<(), TokenError> {
        let line = std::mem::take(buf);
        let Some((name, value)) = line.trim().split_once(':').filter(|(n, _)| n.starts_with("--")) else { return Ok(()) };
        if open.iter().any(|o| o.1) {
            return Ok(());
        }
        if open.is_empty() || open.iter().any(|o| o.0.is_none()) {
            other += 1;
            return Ok(());
        }
        if out.len() >= MAX_TOKENS {
            return Err(TokenError::TooMany);
        }
        let place = open.iter().filter_map(|o| o.0.clone()).rfind(|p| *p != Place::Everywhere).unwrap_or(Place::Everywhere);
        out.push(Line { place, name: name.trim().into(), value: value.trim().trim_end_matches("!important").trim().into() });
        Ok(())
    };
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let (mut said, mut last, mut closed) = (String::new(), ' ', false);
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        closed = true;
                        break;
                    }
                    said.push(c);
                    last = c;
                }
                if !closed {
                    return broken("A comment has no end.");
                }
                styles |= said.trim_end_matches('*').trim() == STYLES;
            }
            '"' | '\'' => {
                buf.push(c);
                let mut closed = false;
                while let Some(d) = chars.next() {
                    buf.push(d);
                    if d == '\\' {
                        buf.extend(chars.next());
                    } else if d == c {
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return broken("A text has no closing quote.");
                }
            }
            '(' | ')' => {
                round = if c == '(' { round + 1 } else { round.saturating_sub(1) };
                buf.push(c);
            }
            '{' if round == 0 => {
                if open.len() >= MAX_DEPTH {
                    return Err(TokenError::TooDeep);
                }
                open.push((place(&buf), std::mem::take(&mut styles)));
                buf.clear();
            }
            '}' if round == 0 => {
                take(&mut buf, &open)?;
                if open.pop().is_none() {
                    return broken("A closing brace has no partner.");
                }
            }
            ';' if round == 0 => take(&mut buf, &open)?,
            c => buf.push(c),
        }
    }
    if !open.is_empty() {
        return broken("A block has no closing brace.");
    }
    if other > 0 {
        notes.add(format!("Properties in rules for single elements are left out: {other}."));
    }
    Ok(out)
}

/// What a value is before references are followed.
enum Raw {
    Plain(VariableValue),
    /// The name in `var()`.
    Ref(String),
}

fn raw(value: &str) -> Option<Raw> {
    if let Some(inner) = value.strip_prefix("var(").and_then(|v| v.strip_suffix(')')) {
        let name = inner.split(',').next().unwrap_or_default().trim();
        let sound = name.starts_with("--") && !name.contains(['(', ')', ' ']);
        return sound.then(|| Raw::Ref(name.into()));
    }
    if let Some(c) = color(value) {
        return Some(Raw::Plain(VariableValue::Color(c)));
    }
    if let Some(x) = length(value).filter(|_| !value.ends_with('%')) {
        return Some(Raw::Plain(VariableValue::Number(x)));
    }
    if let Some(s) = quoted(value) {
        return Some(Raw::Plain(VariableValue::String(s)));
    }
    // A list of fonts.
    let fonts = value.contains(',') && value.starts_with(|c: char| c.is_alphabetic() || matches!(c, '"' | '\'' | '-')) && !value.contains(['(', '#']);
    fonts.then(|| Raw::Plain(VariableValue::String(value.into())))
}

pub fn read(text: &str) -> Result<Tokens, TokenError> {
    let mut notes = Notes::default();
    let all = lines(text, &mut notes)?;
    // The names in the order they appear, each with its values. The last one of a place counts.
    let mut order: Vec<&str> = Vec::new();
    let mut values: HashMap<&str, Vec<(&Place, &str)>> = HashMap::new();
    let mut modes: Vec<(&str, Vec<Option<String>>)> = Vec::new();
    for l in &all {
        if l.name.contains('*') || l.name.len() < 3 {
            continue;
        }
        let own = values.entry(&l.name).or_insert_with(|| {
            order.push(&l.name);
            Vec::new()
        });
        match own.iter_mut().find(|(p, _)| *p == &l.place) {
            Some(v) => v.1 = &l.value,
            None => own.push((&l.place, &l.value)),
        }
        if let Place::Mode(attribute, mode) = &l.place {
            let at = modes.iter().position(|m| m.0 == attribute).unwrap_or_else(|| {
                modes.push((attribute, vec![None]));
                modes.len() - 1
            });
            if !modes[at].1.iter().any(|m| m.as_ref() == Some(mode)) {
                modes[at].1.push(Some(mode.clone()));
            }
        }
        if modes.iter().any(|m| m.1.len() > crate::ops::MAX_MODES) || modes.len() > crate::ops::MAX_COLLECTIONS {
            return Err(TokenError::Broken("It has too many modes.".into()));
        }
    }
    // What a mode repeats without a change says nothing. Properties that point at others are often repeated.
    for own in values.values_mut() {
        if let Some(usual) = own.iter().find(|(p, _)| **p == Place::Everywhere).map(|v| v.1) {
            own.retain(|(p, v)| **p == Place::Everywhere || *v != usual);
        }
    }
    let kind_of = |name: &str| -> Result<Option<VariableKind>, TokenError> {
        let mut seen: Vec<&str> = Vec::new();
        let mut at = name.to_string();
        while let Some((name, own)) = values.get_key_value(at.as_str()) {
            if seen.contains(name) || seen.len() > MAX_DEPTH {
                return Err(TokenError::Circle(seen.iter().take(6).map(|n| brief(n)).collect::<Vec<_>>().join(", ")));
            }
            seen.push(name);
            match own.first().and_then(|(_, v)| raw(v)) {
                Some(Raw::Plain(v)) => return Ok(vds_doc::value_kind(&v)),
                Some(Raw::Ref(to)) => at = to,
                None => return Ok(None),
            }
        }
        Ok(None)
    };
    let mut sets = vec![Set { modes: vec![None], ..Default::default() }];
    sets.extend(modes.iter().map(|(attribute, modes)| Set { name: Some((*attribute).into()), modes: modes.clone(), ..Default::default() }));
    let mut places: HashMap<&str, (usize, usize, VariableKind)> = HashMap::new();
    let mut kept = Vec::new();
    for name in order {
        let own = &values[name];
        let set = own.iter().find_map(|(p, _)| match p {
            Place::Mode(a, _) => modes.iter().position(|m| m.0 == a).map(|i| i + 1),
            Place::Everywhere => None,
        });
        let set = set.unwrap_or(0);
        match kind_of(name)? {
            Some(kind) => {
                let at = sets[set].tokens.len();
                places.insert(name, (set, at, kind));
                let name_in = match name[2..].strip_prefix("color-").filter(|r| kind == VariableKind::Color && !r.is_empty()) {
                    Some(rest) => format!("color/{rest}"),
                    None => name[2..].into(),
                };
                let values = vec![None; sets[set].modes.len()];
                sets[set].tokens.push(Token { name: name_in, kind, values, description: None, scopes: None, whole: true });
                kept.push(name);
            }
            None => notes.add(format!("{} is left out. Its value cannot be read: {}.", brief(name), brief(own.first().map_or("", |v| v.1)))),
        }
    }
    for name in kept {
        let (set, at, kind) = places[name];
        for (p, value) in &values[name] {
            let slot = match p {
                Place::Everywhere => Some(0),
                Place::Mode(a, mode) if modes.get(set.wrapping_sub(1)).is_some_and(|m| m.0 == a) => {
                    sets[set].modes.iter().position(|m| m.as_ref() == Some(mode))
                }
                Place::Mode(..) => None,
            };
            let Some(slot) = slot else {
                notes.add(format!("{} changes in modes of several kinds. Only the first kind is taken.", brief(name)));
                sets[set].tokens[at].whole = false;
                continue;
            };
            let given = match raw(value) {
                Some(Raw::Plain(v)) if vds_doc::value_kind(&v) == Some(kind) => Some(Given::Value(v)),
                Some(Raw::Ref(to)) => match places.get(to.as_str()) {
                    Some((s, t, k)) if *k == kind => Some(Given::Token(*s, *t)),
                    Some(_) => None,
                    None => Some(Given::Outside(to)),
                },
                _ => None,
            };
            if given.is_none() {
                notes.add(format!("{} has a value that cannot be used: {}.", brief(name), brief(value)));
                sets[set].tokens[at].whole = false;
            }
            sets[set].tokens[at].values[slot] = given;
        }
    }
    Ok(Tokens { sets, styles: Vec::new(), notes: notes.done(), css: true })
}
