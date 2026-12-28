//! What a rule sheet says about one element: shorthands taken apart, values of the parent handed down.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use super::css::{Decl, Screen, Vars, fill_in};
use super::values::{self, Ctx, split};
use vds_doc::Color;

/// How browsers show elements that no rule talks about.
pub const BROWSER: &str = "
address, article, aside, blockquote, body, center, details, dd, div, dl, dt, fieldset, figcaption, figure, footer, form, h1, h2, h3, h4, h5, h6,
header, hgroup, hr, html, legend, main, menu, nav, ol, p, pre, search, section, summary, ul { display: block }
area, base, datalist, head, link, meta, noscript, param, script, style, template, title, source, track, [hidden], dialog:not([open]), input[type=hidden],
[popover] { display: none }
li { display: list-item }
body { margin: 8px }
h1 { font-size: 2em; margin: .67em 0; font-weight: 700 } h2 { font-size: 1.5em; margin: .83em 0; font-weight: 700 }
h3 { font-size: 1.17em; margin: 1em 0; font-weight: 700 } h4 { margin: 1.33em 0; font-weight: 700 }
h5 { font-size: .83em; margin: 1.67em 0; font-weight: 700 } h6 { font-size: .67em; margin: 2.33em 0; font-weight: 700 }
p, dl, ul, ol, pre, menu { margin: 1em 0 } blockquote, figure { margin: 1em 40px } dd { margin-left: 40px }
ul, ol, menu { padding-left: 40px; list-style-type: disc } ol { list-style-type: decimal } ul ul, ol ul, ul ol, ol ol { margin: 0 }
b, strong, th { font-weight: 700 } i, em, cite, var, dfn, address { font-style: italic } small { font-size: .83em } sub, sup { font-size: .75em }
u, ins { text-decoration-line: underline } s, del, strike { text-decoration-line: line-through } mark { background-color: yellow; color: black }
a[href] { color: #0000ee; text-decoration-line: underline } center, th { text-align: center } pre { white-space: pre }
pre, code, kbd, samp { font-family: monospace } hr { border-top: 1px solid gray; margin: .5em 0 }
fieldset { border: 2px solid #c0c0c0; padding: .35em .75em .625em; margin: 0 2px }
img, svg, video, canvas, iframe, object, embed { display: inline-block }
button, input, select, textarea { display: inline-block; box-sizing: border-box; font-family: sans-serif; font-size: 13.333px; font-weight: 400;
line-height: normal; letter-spacing: normal; text-align: left; color: black; border: 1px solid #767676; background-color: white; padding: 1px 2px }
button, input[type=button], input[type=submit], input[type=reset] { background-color: #efefef; border: 2px outset #b8b8b8; padding: 1px 6px; text-align: center; border-radius: 3px }
textarea { white-space: pre-wrap } placeholder { color: #757575 } option { display: block } option:not(:first-child) { display: none } input[type=checkbox], input[type=radio] { width: 13px; height: 13px; padding: 0; margin: 3px } input[type=radio] { border-radius: 50% }
table { display: table; font-weight: 400 } thead, tbody, tfoot { display: contents } tr { display: table-row } td, th { display: table-cell; padding: 1px }
caption { display: block; text-align: center }
";

const INHERITED: [&str; 15] = [
    "color",
    "font-family",
    "font-weight",
    "font-style",
    "line-height",
    "letter-spacing",
    "text-align",
    "text-transform",
    "white-space",
    "list-style-type",
    "visibility",
    "text-shadow",
    "font-feature-settings",
    "font-variant-numeric",
    "text-decoration-line",
];

#[derive(Clone)]
pub struct Style {
    map: HashMap<Rc<str>, Rc<str>>,
    pub vars: Vars,
    pub font: f32,
    pub color: Color,
}

impl Default for Style {
    fn default() -> Self {
        Self { map: HashMap::new(), vars: Rc::new(BTreeMap::new()), font: 16., color: Color::BLACK }
    }
}

impl Style {
    pub fn get(&self, name: &str) -> &str {
        self.map.get(name).map_or("", |v| v)
    }

    /// The style of an element from its declarations, the weakest first.
    pub fn compute(decls: &[Decl], parent: &Style, root: Option<f32>, screen: Screen) -> Style {
        let mut vars = parent.vars.clone();
        for d in decls.iter().filter(|d| d.name.starts_with("--")) {
            if vars.get(&d.name) == Some(&d.value) {
                continue;
            }
            // A property that is made of its own old value takes the one of the parent.
            let own = format!("var({}", d.name);
            let value = if d.value.contains(&own) { fill_in(&d.value, &parent.vars) } else { Some(d.value.clone()) };
            match value.as_deref() {
                Some("initial") | None => drop(Rc::make_mut(&mut vars).remove(&d.name)),
                Some("inherit") => {}
                Some(v) => drop(Rc::make_mut(&mut vars).insert(d.name.clone(), v.into())),
            }
        }
        let mut s = Style { map: HashMap::new(), vars, font: parent.font, color: parent.color };
        for name in INHERITED {
            if let Some(v) = parent.map.get(name) {
                s.map.insert(name.into(), v.clone());
            }
        }
        let mut size: Option<Rc<str>> = None;
        for d in decls.iter().filter(|d| !d.name.starts_with("--")) {
            let Some(value) = fill_in(&d.value, &s.vars) else { continue };
            if &*d.name == "all" {
                s.map.retain(|n, _| INHERITED.contains(&&**n));
                continue;
            }
            let map = &mut s.map;
            expand(&d.name, &value, &mut |name: &str, value: &str| {
                let kept = INHERITED.contains(&name);
                match value {
                    "inherit" => match parent.map.get(name) {
                        Some(v) => drop(map.insert(name.into(), v.clone())),
                        None => drop(map.remove(name)),
                    },
                    "unset" if kept => match parent.map.get(name) {
                        Some(v) => drop(map.insert(name.into(), v.clone())),
                        None => drop(map.remove(name)),
                    },
                    "initial" | "unset" | "revert" | "revert-layer" => drop(map.remove(name)),
                    _ if name == "font-size" => size = Some(value.into()),
                    _ => drop(map.insert(name.into(), value.into())),
                }
                if name == "font-size" && matches!(value, "inherit" | "unset") {
                    size = None;
                }
            });
        }
        let base = root.unwrap_or(16.);
        if let Some(size) = size {
            let ctx = Ctx { font: parent.font, root: base, screen };
            s.font = match &*size {
                "xx-small" => 9.,
                "x-small" => 10.,
                "small" => 13.,
                "medium" => 16.,
                "large" => 18.,
                "x-large" => 24.,
                "xx-large" => 32.,
                "smaller" => parent.font / 1.2,
                "larger" => parent.font * 1.2,
                v => values::length(v, &ctx).map_or(parent.font, |l| l.of(parent.font)),
            }
            .clamp(0., 2000.);
        }
        let ctx = Ctx { font: s.font, root: root.unwrap_or(s.font), screen };
        // Relative to the font of the element that sets them, wherever they are handed down to.
        for (name, percent) in [("letter-spacing", 0.), ("line-height", 1.)] {
            let v = s.get(name);
            if (v.ends_with("em") || v.ends_with('%') || v.starts_with("calc"))
                && let Some(l) = values::length(v, &ctx)
            {
                s.map.insert(name.into(), format!("{}px", l.px + l.share * s.font * percent).into());
            }
        }
        if let Some(c) = s.map.get("color").and_then(|c| values::color(c, parent.color)) {
            s.color = c;
        }
        let c = s.color;
        s.map.insert("color".into(), format!("rgba({} {} {} / {})", c.r * 255., c.g * 255., c.b * 255., c.a).into());
        s
    }
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

fn four(value: &str) -> Option<[&str; 4]> {
    let v = split(value, ' ');
    Some(match v.as_slice() {
        [a] => [a, a, a, a],
        [a, b] => [a, b, a, b],
        [a, b, c] => [a, b, c, b],
        [a, b, c, d] => [a, b, c, d],
        _ => return None,
    })
}

fn edge(sides: &[&str], value: &str, put: &mut dyn FnMut(&str, &str)) {
    let (mut width, mut style, mut color) = ("medium", "none", "currentcolor");
    for word in split(value, ' ') {
        match word {
            "none" | "hidden" | "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset" => style = word,
            "thin" | "medium" | "thick" => width = word,
            w if w.starts_with(|c: char| c.is_ascii_digit() || c == '.') || w.starts_with("calc") => width = word,
            _ => color = word,
        }
    }
    if matches!(value, "inherit" | "initial" | "unset" | "revert") {
        (width, style, color) = (value, value, value);
    }
    for side in sides {
        put(&format!("border-{side}-width"), width);
        put(&format!("border-{side}-style"), style);
        put(&format!("border-{side}-color"), color);
    }
}

/// Takes shorthands apart. Everything else goes through as it is.
fn expand(name: &str, value: &str, put: &mut dyn FnMut(&str, &str)) {
    let two = || {
        let v = split(value, ' ');
        let a = v.first().copied().unwrap_or("");
        (a, v.get(1).copied().unwrap_or(a))
    };
    match name {
        "margin" | "padding" | "inset" => {
            let Some(v) = four(value) else { return };
            for (side, v) in SIDES.iter().zip(v) {
                put(&if name == "inset" { side.to_string() } else { format!("{name}-{side}") }, v);
            }
        }
        "margin-inline" | "margin-block" | "padding-inline" | "padding-block" | "inset-inline" | "inset-block" => {
            let (what, axis) = name.split_once('-').unwrap_or_default();
            let (a, b) = two();
            for (side, v) in if axis == "inline" { [("left", a), ("right", b)] } else { [("top", a), ("bottom", b)] } {
                put(&if what == "inset" { side.to_string() } else { format!("{what}-{side}") }, v);
            }
        }
        "border" => edge(&SIDES, value, put),
        "border-top" | "border-right" | "border-bottom" | "border-left" => edge(&[&name[7..]], value, put),
        "border-inline" => edge(&["left", "right"], value, put),
        "border-block" => edge(&["top", "bottom"], value, put),
        "border-width" | "border-style" | "border-color" => {
            let Some(v) = four(value) else { return };
            for (side, v) in SIDES.iter().zip(v) {
                put(&format!("border-{side}-{}", &name[7..]), v);
            }
        }
        "border-radius" => {
            let Some(v) = four(value.split('/').next().unwrap_or("")) else { return };
            for (corner, v) in ["top-left", "top-right", "bottom-right", "bottom-left"].iter().zip(v) {
                put(&format!("border-{corner}-radius"), v);
            }
        }
        "background" => background(value, put),
        "flex" => {
            let (mut grow, mut shrink, mut basis) = ("0", "1", "auto");
            match value {
                "none" => shrink = "0",
                "auto" => grow = "1",
                "initial" => {}
                _ => {
                    (grow, basis) = ("1", "0px");
                    let mut numbers = 0;
                    for word in split(value, ' ') {
                        if values::number(word).is_some() && numbers < 2 {
                            if numbers == 0 {
                                grow = word
                            } else {
                                shrink = word
                            }
                            numbers += 1;
                        } else {
                            basis = word;
                        }
                    }
                }
            }
            put("flex-grow", grow);
            put("flex-shrink", shrink);
            put("flex-basis", basis);
        }
        "flex-flow" => split(value, ' ').into_iter().for_each(|w| put(if w.contains("wrap") { "flex-wrap" } else { "flex-direction" }, w)),
        "gap" | "grid-gap" => {
            let (a, b) = two();
            put("row-gap", a);
            put("column-gap", b);
        }
        "grid-row-gap" => put("row-gap", value),
        "grid-column-gap" => put("column-gap", value),
        "place-items" | "place-content" | "place-self" => {
            let (a, b) = two();
            let what = &name[6..];
            put(&format!("align-{what}"), a);
            put(&format!("justify-{what}"), b);
        }
        "grid-template" => {
            if let Some((_, columns)) = value.split_once('/') {
                put("grid-template-columns", columns.trim());
            }
        }
        "grid-column" => {
            let (a, b) = value.split_once('/').unwrap_or((value, "auto"));
            put("grid-column-start", a.trim());
            put("grid-column-end", b.trim());
        }
        "grid-row" => {
            let (a, b) = value.split_once('/').unwrap_or((value, "auto"));
            put("grid-row-start", a.trim());
            put("grid-row-end", b.trim());
        }
        "overflow" => {
            let (a, b) = two();
            put("overflow-x", a);
            put("overflow-y", b);
        }
        "text-decoration" => {
            let line = split(value, ' ').into_iter().find(|w| matches!(*w, "none" | "underline" | "line-through" | "overline" | "inherit"));
            put("text-decoration-line", line.unwrap_or("none"));
        }
        "list-style" => {
            let v = if value.contains("none") { "none" } else { split(value, ' ').into_iter().find(|w| *w != "inside" && *w != "outside").unwrap_or("disc") };
            put("list-style-type", v);
        }
        "font" => font(value, put),
        "-webkit-background-clip" => put("background-clip", value),
        "-webkit-text-fill-color" => put("text-fill", value),
        "-webkit-backdrop-filter" => put("backdrop-filter", value),
        "-webkit-line-clamp" => put("line-clamp", value),
        "word-wrap" => {}
        "inline-size" => put("width", value),
        "block-size" => put("height", value),
        "min-inline-size" => put("min-width", value),
        "max-inline-size" => put("max-width", value),
        n if n.contains("-inline-") || n.contains("-block-") => {
            let n = n.replace("-inline-start", "-left").replace("-inline-end", "-right").replace("-block-start", "-top").replace("-block-end", "-bottom");
            if !n.contains("-inline-") && !n.contains("-block-") {
                expand(n.strip_prefix("inset-").unwrap_or(&n), value, put);
            }
        }
        _ => put(name, value),
    }
}

fn font(value: &str, put: &mut dyn FnMut(&str, &str)) {
    if matches!(value, "inherit" | "initial" | "unset") {
        for n in ["font-size", "font-family", "font-weight", "font-style", "line-height"] {
            put(n, value);
        }
        return;
    }
    let value = value.replace(" / ", "/");
    let mut words = split(&value, ' ').into_iter();
    put("font-weight", "400");
    put("font-style", "normal");
    put("line-height", "normal");
    for word in words.by_ref() {
        match word {
            "italic" | "oblique" => put("font-style", "italic"),
            "bold" | "bolder" | "lighter" => put("font-weight", word),
            "normal" | "small-caps" => {}
            w if values::number(w).is_some() => put("font-weight", w),
            w => {
                let (size, line) = w.split_once('/').map_or((w, None), |(a, b)| (a, Some(b)));
                put("font-size", size);
                if let Some(line) = line {
                    put("line-height", line);
                }
                break;
            }
        }
    }
    let family: Vec<&str> = words.collect();
    if !family.is_empty() {
        put("font-family", &family.join(" "));
    }
}

fn is_picture(word: &str) -> bool {
    word.starts_with("url(") || word.contains("gradient(") || word.starts_with("image-set(")
}

fn background(value: &str, put: &mut dyn FnMut(&str, &str)) {
    let mut color = "transparent".to_string();
    let (mut images, mut places, mut sizes, mut repeats): (Vec<String>, Vec<String>, Vec<String>, Vec<String>) = Default::default();
    let mut clip = "border-box";
    if matches!(value, "inherit" | "initial" | "unset") {
        color = value.into();
    } else {
        for layer in split(value, ',') {
            let mut image = "none";
            let (mut place, mut size, mut repeat): (Vec<&str>, Vec<&str>, &str) = (Vec::new(), Vec::new(), "repeat");
            let mut after = false;
            for word in split(layer, ' ') {
                if is_picture(word) {
                    image = word;
                    continue;
                }
                match word {
                    "none" | "scroll" | "fixed" | "local" | "border-box" | "padding-box" | "content-box" => {}
                    "text" => clip = "text",
                    "repeat" | "no-repeat" | "repeat-x" | "repeat-y" | "space" | "round" => repeat = word,
                    "/" => after = true,
                    "left" | "right" | "top" | "bottom" | "center" | "cover" | "contain" | "auto" => (if after { &mut size } else { &mut place }).push(word),
                    w if w.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-')) || w.starts_with("calc(") => {
                        match w.split_once('/').filter(|_| !w.contains('(')) {
                            Some((a, b)) => {
                                place.push(a);
                                size.push(b);
                                after = true;
                            }
                            None => (if after { &mut size } else { &mut place }).push(w),
                        }
                    }
                    w => match w.split_once('/').filter(|_| !w.contains('(')) {
                        Some((a, b)) => {
                            place.push(a);
                            size.push(b);
                            after = true;
                        }
                        None => color = w.into(),
                    },
                }
            }
            images.push(image.into());
            places.push(if place.is_empty() { "0% 0%".into() } else { place.join(" ") });
            sizes.push(if size.is_empty() { "auto".into() } else { size.join(" ") });
            repeats.push(repeat.into());
        }
    }
    put("background-color", &color);
    put("background-image", if images.is_empty() { "none" } else { "" }.to_string().as_str());
    if !images.is_empty() {
        put("background-image", &images.join(", "));
    }
    put("background-position", &places.join(", "));
    put("background-size", &sizes.join(", "));
    put("background-repeat", &repeats.join(", "));
    put("background-clip", clip);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html_import::css::declarations;

    fn style(css: &str, parent: &Style) -> Style {
        Style::compute(&declarations(css), parent, Some(16.), Screen { width: 1000., height: 800. })
    }

    #[test]
    fn shorthands_come_apart() {
        let s = style(
            "margin: 1px 2px; padding-inline: 3px; border: 1px solid red; border-top: 0; flex: 2 0 10%; background: #fff url(a.png) 50% / cover no-repeat; \
             font: italic 600 20px/1.5 Inter, sans-serif; border-radius: 4px 8px; inset: 0; gap: 4px 8px",
            &Style::default(),
        );
        for (name, value) in [
            ("margin-left", "2px"),
            ("padding-right", "3px"),
            ("border-left-color", "red"),
            ("border-top-style", "none"),
            ("flex-grow", "2"),
            ("flex-basis", "10%"),
            ("background-image", "url(a.png)"),
            ("background-size", "cover"),
            ("background-color", "#fff"),
            ("font-weight", "600"),
            ("line-height", "1.5"),
            ("font-family", "Inter, sans-serif"),
            ("border-bottom-left-radius", "8px"),
            ("bottom", "0"),
            ("column-gap", "8px"),
        ] {
            assert_eq!(s.get(name), value, "{name}");
        }
        assert_eq!(s.font, 20.);
    }

    #[test]
    fn the_parent_hands_down() {
        let outer = style("--c: red; color: var(--c); font-size: 2rem; letter-spacing: 0.1em; margin: 4px", &Style::default());
        let inner = style("font-size: 0.5em; --d: calc(var(--c)); background: var(--none); border: inherit", &outer);
        assert_eq!((inner.font, inner.color.r, inner.get("margin-top")), (16., 1., ""));
        assert_eq!((inner.get("letter-spacing"), inner.get("background-color")), ("3.2px", ""));
    }
}
