//! Turns what was written into plain tags: other names, ready parts such as `button`, and sizes
//! that everybody means but nobody writes.

use std::collections::BTreeMap;
use std::ops::Range;

use vds_doc::Color;

use super::attrs::{self, TAGS};
use super::parse::{Child, Element, unmark};
use super::values::{Read, flag, range, split};
use super::{MarkupError, hint, icons};
use crate::review::contrast;

/// A plain tag with checked names of attributes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Piece {
    pub tag: String,
    pub id: Option<Id>,
    pub attrs: Vec<(String, Option<String>)>,
    pub kids: Vec<Piece>,
    pub text: Option<Inline>,
    pub raw: Option<String>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Id {
    /// A layer of the document.
    Layer(u64),
    /// A name for a new layer, given back with its id.
    Handle(String),
}

pub type Styles = Vec<(String, String)>;

/// The content of a text, and the parts of it that look different.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inline {
    pub content: String,
    pub spans: Vec<(Range<usize>, Styles)>,
}

/// Name, line, and values: for every mode, or by the name of a mode.
type NewVar = (String, usize, Vec<(Option<String>, String)>);

/// Variables that the markup brings along.
#[derive(Clone, Debug, PartialEq)]
pub struct Vars {
    pub collection: String,
    /// Variables that are there already stay as they are.
    pub keep: bool,
    pub list: Vec<NewVar>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plain {
    pub vars: Vec<Vars>,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    None,
    Row,
    Col,
}

impl Piece {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| a.1.as_deref().unwrap_or("true"))
    }

    pub fn has(&self, name: &str) -> bool {
        self.attrs.iter().any(|a| a.0 == name)
    }

    fn put(&mut self, name: &str, value: &str) {
        if !self.has(name) {
            self.attrs.push((name.into(), Some(value.into())));
        }
    }

    fn take(&mut self, name: &str) -> Option<String> {
        let at = self.attrs.iter().position(|a| a.0 == name)?;
        Some(self.attrs.remove(at).1.unwrap_or_else(|| "true".into()))
    }

    pub fn is_on(&self, name: &str) -> bool {
        self.attrs.iter().find(|a| a.0 == name).is_some_and(|a| flag(a.1.as_deref()).unwrap_or(false))
    }

    pub fn is_old(&self) -> bool {
        matches!(self.id, Some(Id::Layer(_)))
    }

    /// How the kids of this tag are placed. A component is a row unless it says otherwise.
    pub fn flow(&self) -> Flow {
        match self.tag.as_str() {
            "row" => Flow::Row,
            "col" => Flow::Col,
            "component" => match self.attr("dir") {
                Some("col" | "column" | "vertical") => Flow::Col,
                Some("none") => Flow::None,
                _ => Flow::Row,
            },
            _ => Flow::None,
        }
    }
}

const SPECIAL: [&str; 7] = ["button", "input", "image", "svg", "grid", "divider", "spacer"];
const OTHER_TAGS: [(&str, &str); 24] = [
    ("column", "col"),
    ("vstack", "col"),
    ("stack", "col"),
    ("hstack", "row"),
    ("box", "frame"),
    ("rectangle", "rect"),
    ("circle", "ellipse"),
    ("oval", "ellipse"),
    ("img", "image"),
    ("photo", "image"),
    ("label", "text"),
    ("p", "text"),
    ("a", "text"),
    ("b", "text"),
    ("strong", "text"),
    ("span", "text"),
    ("vector", "path"),
    ("hr", "divider"),
    ("screen", "frame"),
    ("use", "instance"),
    ("component-set", "set"),
    ("textfield", "input"),
    ("separator", "divider"),
    ("textarea", "input"),
];

/// `known` gives the colours of a variable of the document, one for each mode, for ready parts.
/// With `patch`, layers with an id only take the attributes that are written.
pub fn plain(source: Vec<Element>, patch: bool, flow: Flow, known: &dyn Fn(&str) -> Option<Vec<Color>>) -> Result<Plain, MarkupError> {
    let mut out = Plain::default();
    for e in &source {
        if matches!(e.tag.as_str(), "vars" | "theme") {
            out.vars.push(vars(e)?);
        }
    }
    let own: BTreeMap<String, (bool, Vec<Color>)> = out
        .vars
        .iter()
        .flat_map(|v| v.list.iter().map(|l| (l.0.clone(), (v.keep, l.2.iter().filter_map(|(_, c)| super::values::color(c).ok()).collect()))))
        .collect();
    let known = |name: &str| match (own.get(name), known(name)) {
        (Some((true, _)), Some(there)) => Some(there),
        (Some((_, list)), _) => Some(list.clone()),
        (None, there) => there,
    };
    let maker = Maker { patch, known: &known };
    for e in source.into_iter().filter(|e| !matches!(e.tag.as_str(), "vars" | "theme")) {
        out.pieces.push(maker.piece(e, flow)?);
    }
    Ok(out)
}

fn vars(e: &Element) -> Result<Vars, MarkupError> {
    let wrong = |line, m: String| Err(MarkupError::new(line, m));
    let mut out = Vars { collection: "Theme".into(), keep: false, list: Vec::new() };
    for a in &e.attrs {
        match (a.name.as_str(), &a.value) {
            ("collection" | "name", Some(v)) => out.collection = v.clone(),
            ("keep", v) => out.keep = flag(v.as_deref()).map_err(|m| MarkupError::new(e.line, m))?,
            (name, _) => return wrong(e.line, format!("<vars> has no attribute \"{name}\". It takes collection and keep.")),
        }
    }
    for c in &e.children {
        let var = match c {
            Child::Element(v) if v.tag == "var" => v,
            Child::Element(v) => return wrong(v.line, format!("<vars> holds <var name=\"ink\" light=\"#111111\" dark=\"#FFFFFF\"/>, not <{}>.", v.tag)),
            Child::Text(_, line) => return wrong(*line, "<vars> holds <var> tags, no text.".into()),
        };
        let mut name = None;
        let mut values = Vec::new();
        for a in &var.attrs {
            let Some(value) = a.value.clone() else { return wrong(var.line, format!("\"{}\" of <var> has no value.", a.name)) };
            match a.name.as_str() {
                "name" => name = Some(value),
                "value" => values.push((None, value)),
                mode => values.push((Some(mode.to_string()), value)),
            }
        }
        let Some(name) = name.map(|n| n.trim_start_matches('$').to_string()).filter(|n| !n.trim().is_empty()) else {
            return wrong(var.line, "<var> needs a name.".into());
        };
        if values.is_empty() {
            return wrong(var.line, format!("The variable \"{name}\" needs a value, or one for each mode, like light=\"#FFFFFF\" dark=\"#111111\"."));
        }
        out.list.push((name, var.line, values));
    }
    Ok(out)
}

struct Maker<'a> {
    patch: bool,
    known: &'a dyn Fn(&str) -> Option<Vec<Color>>,
}

impl Maker<'_> {
    /// The first of the variables that is there, or a plain colour.
    fn color(&self, names: &[&str], plain: &str) -> String {
        names.iter().find(|n| (self.known)(n).is_some()).map_or_else(|| plain.into(), |n| format!("${n}"))
    }

    /// Black or white, whichever can be read better on a colour in all of its modes.
    fn ink_on(&self, fill: &str) -> &'static str {
        let backs = fill.strip_prefix('$').and_then(|n| (self.known)(n)).unwrap_or_default();
        ink_on(&backs)
    }

    fn piece(&self, e: Element, around: Flow) -> Result<Piece, MarkupError> {
        let line = e.line;
        let wrong = |m: String| MarkupError::new(line, m);
        let tag = OTHER_TAGS.iter().find(|(a, _)| *a == e.tag).map_or(e.tag.as_str(), |(_, t)| t).to_string();
        if !TAGS.contains(&tag.as_str()) && !SPECIAL.contains(&tag.as_str()) {
            let why = match tag.as_str() {
                "div" | "main" | "header" | "footer" | "nav" | "ul" | "li" | "card" | "form" | "article" => " Use row or col.".into(),
                "h1" | "h2" | "h3" | "h4" => " Use <text size=32 weight=700>.".into(),
                "prop" => " It belongs into an instance.".into(),
                "var" => " It belongs into <vars>.".into(),
                t => hint(t, TAGS.into_iter().chain(SPECIAL)),
            };
            return Err(wrong(format!("There is no tag <{}>.{why}", e.tag)));
        }
        let mut out = Piece { tag: tag.clone(), line, raw: e.raw, ..Default::default() };
        for a in e.attrs {
            let name = attrs::canonical(&tag, &a.name);
            match (name.as_str(), &a.value) {
                ("id", Some(v)) => {
                    out.id = Some(match v.trim_start_matches('#').parse::<u64>() {
                        Ok(id) => Id::Layer(id),
                        Err(_) => Id::Handle(v.clone()),
                    });
                    continue;
                }
                // Tailwind habits: <col fill>, <row hug>.
                ("fill" | "hug", None) => {
                    out.put("w", &name);
                    if name == "hug" {
                        out.put("h", "hug");
                    }
                    continue;
                }
                _ => {}
            }
            if out.has(&name) {
                return Err(wrong(format!("<{tag}> has \"{name}\" twice. \"{}\" is another name for it.", a.name)));
            }
            out.attrs.push((name, a.value));
        }
        match tag.as_str() {
            "text" => {
                out.text = Some(inline(&e.children)?);
                // <b> outside of a text is a bold text.
                match e.tag.as_str() {
                    "b" | "strong" => out.put("weight", "700"),
                    _ => {}
                }
            }
            "button" => {
                let text = inline(&e.children)?;
                self.button(&mut out, text)?;
            }
            "input" => {
                let text = inline(&e.children)?;
                self.input(&mut out, text, around)?;
            }
            "svg" => {}
            _ => {
                let kids = self.kids(&mut out, e.children)?;
                out.kids = kids;
            }
        }
        match tag.as_str() {
            "grid" => self.grid(&mut out)?,
            "divider" => {
                out.tag = "rect".into();
                let upright = out.take("vertical").is_some() || around == Flow::Row;
                let (thin, long) = if upright { ("w", "h") } else { ("h", "w") };
                out.put(thin, "1");
                out.put(long, if around == Flow::None { "100" } else { "fill" });
                let color = out.take("color").unwrap_or_else(|| self.color(&["line", "border"], "#E5E5E5"));
                out.put("fill", &color);
                out.put("name", "Divider");
            }
            "spacer" => {
                out.tag = "frame".into();
                let size = out.take("size");
                let (along, across) = if around == Flow::Row { ("w", "h") } else { ("h", "w") };
                out.put(along, size.as_deref().unwrap_or(if around == Flow::None { "0" } else { "fill" }));
                out.put(across, "1");
                out.put("name", "Spacer");
            }
            _ => {}
        }
        if out.raw.is_some() {
            // The first tag of a drawing also has attributes that are only for SVG. They stay in its source.
            let known = attrs::known("svg");
            out.attrs.retain(|a| known.contains(&a.0.as_str()));
        }
        self.sizes(&mut out, around).map_err(wrong)?;
        if around != Flow::None && !out.is_on("absolute") && !(self.patch && out.is_old()) && (out.has("x") || out.has("y")) {
            return Err(wrong(attrs::FLOWS.into()));
        }
        self.check(&out)?;
        Ok(out)
    }

    fn kids(&self, out: &mut Piece, children: Vec<Child>) -> Result<Vec<Piece>, MarkupError> {
        let holds = matches!(out.tag.as_str(), "frame" | "row" | "col" | "component" | "set" | "group" | "section" | "boolean" | "instance" | "grid");
        let flow = if out.tag == "grid" { Flow::Row } else { out.flow() };
        let mut kids = Vec::new();
        for c in children {
            match c {
                Child::Element(p) if p.tag == "prop" && out.tag == "instance" => kids.push(prop(p)?),
                Child::Element(e) if holds => kids.push(self.piece(e, flow)?),
                Child::Element(e) => return Err(MarkupError::new(e.line, format!("<{}> cannot hold <{}>.", out.tag, e.tag))),
                Child::Text(t, line) if holds => {
                    let text = inline(&[Child::Text(t, line)])?;
                    kids.push(Piece { tag: "text".into(), text: Some(text), line, ..Default::default() });
                }
                Child::Text(_, line) => return Err(MarkupError::new(line, format!("<{}> cannot hold text. Use <text>.", out.tag))),
            }
        }
        Ok(kids)
    }

    /// Settles short forms, and gives a size to what would otherwise be squeezed.
    fn sizes(&self, out: &mut Piece, around: Flow) -> Read<()> {
        if out.tag != "text"
            && let Some(size) = out.take("size")
        {
            let (w, h) = size.split_once([' ', 'x']).unwrap_or((&size, &size));
            out.put("w", w.trim());
            out.put("h", h.trim());
        }
        if out.tag == "icon" && out.has("w") != out.has("h") {
            let side = out.attr("w").or(out.attr("h")).unwrap_or("24").to_string();
            out.put("w", &side);
            out.put("h", &side);
        }
        if out.tag == "row" || out.tag == "col" || out.tag == "component" {
            if out.attr("align") == Some("stretch") {
                out.take("align");
                let across = if out.flow() == Flow::Row { "h" } else { "w" };
                out.kids.iter_mut().filter(|k| !k.is_on("absolute")).for_each(|k| k.put(across, "fill"));
            }
            if matches!(out.attr("justify"), Some("space-between")) {
                out.take("justify");
                out.put("justify", "between");
            }
        }
        let patched = self.patch && out.is_old();
        if !patched {
            fold_padding(out)?;
        }
        let flow = out.flow();
        if patched || around == Flow::None || flow == Flow::None || out.is_on("absolute") {
            return Ok(());
        }
        let fills = |side: &str, along: bool| {
            out.kids.iter().any(|k| {
                !k.is_on("absolute") && (matches!(k.attr(side), Some("fill" | "full" | "100%")) || (along && k.attr("grow").is_some_and(|g| g != "0")))
            })
        };
        let wide = fills("w", flow == Flow::Row) || (flow == Flow::Row && (out.attr("justify") == Some("between") || out.is_on("wrap")));
        let high = flow == Flow::Col && fills("h", true);
        if wide {
            out.put("w", "fill");
        }
        if high {
            out.put("h", "fill");
        }
        Ok(())
    }

    fn check(&self, out: &Piece) -> Result<(), MarkupError> {
        let mut known = attrs::known(&out.tag);
        match out.tag.as_str() {
            "image" => known.extend(["src", "fit", "radius", "border", "smooth"]),
            "prop" => return Ok(()),
            "svg" => known.extend(["src", "radius"]),
            _ => {}
        }
        match out.attrs.iter().find(|a| !known.contains(&a.0.as_str())) {
            Some((name, _)) => Err(MarkupError::new(out.line, attrs::unknown(&out.tag, name))),
            None => Ok(()),
        }
    }

    fn button(&self, out: &mut Piece, text: Inline) -> Result<(), MarkupError> {
        out.tag = "row".into();
        let line = out.line;
        let fail = |m: String| MarkupError::new(line, m);
        let small = out.take("size").unwrap_or_else(|| "md".into());
        let (h, px, size) = match small.as_str() {
            "sm" => ("36", "14", "14"),
            "md" => ("44", "20", "15"),
            "lg" => ("52", "24", "16"),
            other => return Err(fail(format!("A button has no size \"{other}\". Use sm, md or lg, or w and h."))),
        };
        let variant = out.take("variant").unwrap_or_else(|| "primary".into());
        let ink = self.color(&["ink", "text", "foreground"], "#111111");
        let color = match variant.as_str() {
            "primary" => {
                let fill = self.color(&["accent", "primary", "ink"], "#111111");
                let on = if fill == "$ink" { self.color(&["surface", "bg"], "#FFFFFF") } else { self.color(&["on-accent", "on-primary"], self.ink_on(&fill)) };
                out.put("fill", &fill);
                on
            }
            "secondary" | "outline" => {
                let line = format!("1 {}", self.color(&["line", "border"], "#E5E5E5"));
                out.put("border", &line);
                ink
            }
            "ghost" | "plain" => ink,
            other => return Err(fail(format!("A button has no variant \"{other}\". Use primary, secondary or ghost."))),
        };
        let color = out.take("color").unwrap_or(color);
        let weight = out.take("weight").unwrap_or_else(|| "600".into());
        for (name, value) in [("h", h), ("px", px), ("gap", "8"), ("align", "center"), ("justify", "center"), ("radius", "10")] {
            if name != "px" || !out.has("p") {
                out.put(name, value);
            }
        }
        let name = if text.content.is_empty() { "Button".into() } else { format!("Button {}", text.content.lines().next().unwrap_or_default()) };
        out.put("name", name.chars().take(60).collect::<String>().trim());
        let icon = |name: String| part("icon", line, &[("name", &name), ("size", "18"), ("color", &color)]);
        let (before, after) = (out.attr("icon").map(String::from), out.attr("icon-end").map(String::from));
        let mut kids: Vec<Piece> = before.map(icon).into_iter().collect();
        if !text.content.is_empty() {
            let label = part("text", out.line, &[("size", size), ("weight", &weight), ("color", &color)]);
            kids.push(Piece { text: Some(text), ..label });
        }
        kids.extend(after.map(icon));
        out.attrs.retain(|a| !matches!(a.0.as_str(), "icon" | "icon-end"));
        for k in &mut kids {
            self.sizes(k, Flow::Row).map_err(|m| MarkupError::new(k.line, m))?;
        }
        out.kids = kids;
        Ok(())
    }

    fn input(&self, out: &mut Piece, text: Inline, around: Flow) -> Result<(), MarkupError> {
        out.tag = "row".into();
        let line = out.line;
        let value = out.take("value").or(Some(text.content).filter(|t| !t.is_empty()));
        let label = out.take("label");
        let hint = out.take("placeholder").unwrap_or_else(|| "Type here".into());
        let muted = self.color(&["muted", "ink-2", "secondary"], "#767676");
        let ink = self.color(&["ink", "text", "foreground"], "#111111");
        let color = if value.is_some() { ink.clone() } else { muted.clone() };
        let icon = out.take("icon");
        let border = format!("1 {}", self.color(&["line", "border"], "#D9D9D9"));
        let fill = self.color(&["surface", "bg"], "#FFFFFF");
        out.put("w", if around == Flow::None { "320" } else { "fill" });
        for (name, v) in [("h", "48"), ("px", "14"), ("gap", "10"), ("align", "center"), ("radius", "10"), ("border", &border), ("fill", &fill)] {
            if name != "px" || !out.has("p") {
                out.put(name, v);
            }
        }
        out.put("name", &label.clone().unwrap_or_else(|| "Input".into()));
        let mut kids: Vec<Piece> = icon.map(|i| part("icon", line, &[("name", &i), ("size", "20"), ("color", &muted)])).into_iter().collect();
        let words = part("text", line, &[("size", "15"), ("w", "fill"), ("lines", "1"), ("color", &color)]);
        kids.push(Piece { text: Some(Inline { content: value.unwrap_or(hint), spans: Vec::new() }), ..words });
        for k in &mut kids {
            self.sizes(k, Flow::Row).map_err(|m| MarkupError::new(line, m))?;
        }
        out.kids = kids;
        if let Some(label) = label {
            let width = out.take("w").unwrap_or_default();
            let mut field = std::mem::take(out);
            field.put("w", "fill");
            fold_padding(&mut field).map_err(|m| MarkupError::new(line, m))?;
            let title = part("text", line, &[("size", "13"), ("weight", "500"), ("color", &ink)]);
            let title = Piece { text: Some(Inline { content: label.clone(), spans: Vec::new() }), ..title };
            *out = part("col", line, &[("name", &format!("Field {label}")), ("w", &width), ("gap", "6")]);
            out.id = field.id.take();
            out.kids = vec![title, field];
        }
        Ok(())
    }

    /// A column of rows with cells of the same width.
    fn grid(&self, out: &mut Piece) -> Result<(), MarkupError> {
        let line = out.line;
        let fail = |m: String| MarkupError::new(line, m);
        if out.is_old() {
            return Err(fail("A grid is written as rows. Change the rows and what is in them.".into()));
        }
        let cols = out.take("cols").ok_or_else(|| fail("A grid needs cols, like <grid cols=3 gap=16>.".into()))?;
        let cols = range(&cols, 1., 24.).map_err(|m| fail(format!("cols of <grid>: {m}.")))? as usize;
        out.tag = "col".into();
        out.put("w", "fill");
        out.put("name", "Grid");
        let gap = out.attr("gap").unwrap_or("0").to_string();
        let row_gap = out.take("row-gap").unwrap_or_else(|| gap.clone());
        out.take("gap");
        out.put("gap", &row_gap);
        let mut cells = std::mem::take(&mut out.kids).into_iter().peekable();
        while cells.peek().is_some() {
            let mut row = part("row", out.line, &[("w", "fill"), ("gap", &gap)]);
            for _ in 0..cols {
                let mut cell = cells.next().unwrap_or_else(|| part("frame", out.line, &[("name", "Empty cell"), ("h", "1")]));
                cell.put("w", "fill");
                // Cells beside each other end at the same height.
                if matches!(cell.tag.as_str(), "row" | "col" | "component") && cell.attr("h").is_none() {
                    cell.put("h", "fill");
                }
                row.kids.push(cell);
            }
            out.kids.push(row);
        }
        Ok(())
    }
}

pub(crate) fn ink_on(backs: &[Color]) -> &'static str {
    let least = |ink: Color| backs.iter().map(|b| contrast(&ink, b)).fold(21., f32::min);
    // White is the habit on colours in the middle, so it only gives way where it is hard to read.
    if least(Color::WHITE) < 3. && least(Color::rgb(14, 14, 16)) > least(Color::WHITE) { "#0E0E10" } else { "#FFFFFF" }
}

fn part(tag: &str, line: usize, attrs: &[(&str, &str)]) -> Piece {
    Piece { tag: tag.into(), line, attrs: attrs.iter().map(|(n, v)| (n.to_string(), Some(v.to_string()))).collect(), ..Default::default() }
}

fn prop(e: Element) -> Result<Piece, MarkupError> {
    let mut out = Piece { tag: "prop".into(), line: e.line, ..Default::default() };
    for a in e.attrs {
        if !matches!(a.name.as_str(), "name" | "value") {
            return Err(MarkupError::new(e.line, format!("<prop> has no attribute \"{}\". It takes name and value.", a.name)));
        }
        out.attrs.push((a.name, a.value));
    }
    if out.attr("name").is_none() || out.attr("value").is_none() {
        return Err(MarkupError::new(e.line, "<prop> needs a name and a value."));
    }
    Ok(out)
}

fn fold_padding(out: &mut Piece) -> Read<()> {
    const NAMES: [&str; 7] = ["p", "px", "py", "pt", "pr", "pb", "pl"];
    if !NAMES[1..].iter().any(|n| out.has(n)) {
        return Ok(());
    }
    let mut sides: [String; 4] = std::array::from_fn(|_| "0".into());
    // The general one first, whatever the order in the text.
    for (name, at) in NAMES.iter().zip([&[0, 1, 2, 3][..], &[1, 3], &[0, 2], &[0], &[1], &[2], &[3]]) {
        let Some(value) = out.take(name) else { continue };
        let parts = split(&value, ' ');
        let picked = match (at.len(), &parts[..]) {
            (4, [a]) => [a, a, a, a],
            (4, [a, b]) => [a, b, a, b],
            (4, [a, b, c]) => [a, b, c, b],
            (4, [a, b, c, d]) => [a, b, c, d],
            (_, [a]) => [a, a, a, a],
            _ => return Err(format!("\"{name}\" is \"{value}\", which must be one number")),
        };
        at.iter().for_each(|i| sides[*i] = picked[*i].to_string());
    }
    out.put("p", &sides.join(" "));
    Ok(())
}

const SPANS: [(&str, &str, &str); 9] = [
    ("b", "weight", "700"),
    ("strong", "weight", "700"),
    ("i", "italic", "true"),
    ("em", "italic", "true"),
    ("u", "underline", "true"),
    ("s", "strike", "true"),
    ("a", "", ""),
    ("span", "", ""),
    ("text", "", ""),
];
const SPAN_ATTRIBUTES: [&str; 11] = ["color", "size", "weight", "italic", "font", "leading", "tracking", "underline", "strike", "case", "to"];

/// The words of a text with their spans. Spaces are those of HTML: a run of them is one, and
/// none are left at the ends. `<br/>` starts a line.
pub fn inline(children: &[Child]) -> Result<Inline, MarkupError> {
    fn walk(children: &[Child], styles: &Styles, out: &mut Inline) -> Result<(), MarkupError> {
        for c in children {
            match c {
                Child::Text(t, _) => {
                    let from = out.content.len();
                    for ch in t.chars() {
                        if !matches!(ch, ' ' | '\n' | '\t' | '\r') {
                            out.content.push(ch);
                        } else if !out.content.is_empty() && !out.content.ends_with([' ', '\n']) {
                            out.content.push(' ');
                        }
                    }
                    let to = out.content.len();
                    if to > from && !styles.is_empty() {
                        out.spans.push((from..to, styles.clone()));
                    }
                }
                Child::Element(e) if e.tag == "br" => {
                    while out.content.ends_with(' ') {
                        out.content.pop();
                    }
                    let at = out.content.len();
                    out.spans.iter_mut().for_each(|s| s.0.end = s.0.end.min(at));
                    out.content.push('\n');
                    if !styles.is_empty() {
                        out.spans.push((at..at + 1, styles.clone()));
                    }
                }
                Child::Element(e) => {
                    let Some((_, name, value)) = SPANS.iter().find(|s| s.0 == e.tag) else {
                        return Err(MarkupError::new(e.line, format!("A text holds words, <br/>, <b>, <i>, <u>, <s> and <span>, not <{}>.", e.tag)));
                    };
                    let mut own = styles.clone();
                    if !name.is_empty() {
                        own.push((name.to_string(), value.to_string()));
                    }
                    for a in &e.attrs {
                        let name = attrs::canonical("text", &a.name);
                        if !SPAN_ATTRIBUTES.contains(&name.as_str()) {
                            return Err(MarkupError::new(e.line, format!("<{}> has no attribute \"{}\".{}", e.tag, a.name, hint(&name, SPAN_ATTRIBUTES))));
                        }
                        if name != "to" {
                            own.push((name, a.value.clone().unwrap_or_else(|| "true".into())));
                        }
                    }
                    walk(&e.children, &own, out)?;
                }
            }
        }
        Ok(())
    }
    let mut out = Inline::default();
    walk(children, &Vec::new(), &mut out)?;
    out.content.truncate(out.content.trim_end_matches(' ').len());
    // Marked spaces become real ones, and the spans move along.
    let place = |at: usize| unmark(out.content.get(..at).unwrap_or(&out.content)).len();
    let spans = out.spans.iter().map(|(r, s)| (place(r.start)..place(r.end), s.clone())).filter(|(r, _)| !r.is_empty()).collect();
    Ok(Inline { spans, content: unmark(&out.content) })
}

/// The names that ready parts take besides those of rows, for messages and the guide.
pub fn icon_names() -> String {
    icons::names().join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    fn made(text: &str) -> Piece {
        plain(parse(text).unwrap(), false, Flow::None, &|_| None).unwrap().pieces.remove(0)
    }

    fn fails(text: &str) -> String {
        plain(parse(text).unwrap(), false, Flow::None, &|_| None).unwrap_err().to_string()
    }

    #[test]
    fn short_forms_become_plain_ones() {
        let p = made("<col padding=8 px=24 pb=$space spacing=4><rect size=20/><row><text w=fill>a</text></row><row justify=between/></col>");
        assert_eq!((p.attr("p"), p.attr("gap")), (Some("8 24 $space 24"), Some("4")));
        assert_eq!((p.kids[0].attr("w"), p.kids[0].attr("h")), (Some("20"), Some("20")));
        assert_eq!((p.kids[1].attr("w"), p.kids[2].attr("w"), p.attr("w")), (Some("fill"), Some("fill"), None));
    }

    #[test]
    fn grids_fill_their_last_row() {
        let p = made("<grid cols=2 gap=16><rect h=10/><rect h=10/><rect h=10/></grid>");
        assert_eq!((p.tag.as_str(), p.kids.len(), p.kids[1].kids.len()), ("col", 2, 2));
        assert_eq!(p.kids[1].kids[1].attr("name"), Some("Empty cell"));
        assert!(p.kids.iter().flat_map(|r| &r.kids).all(|c| c.attr("w") == Some("fill")));
    }

    #[test]
    fn words_keep_the_spaces_that_count() {
        let t = |s: &str| made(&format!("<text>{s}</text>")).text.unwrap();
        assert_eq!(t("\n  Hello\n   big  <b>world</b> \n").content, "Hello big world");
        assert_eq!(t("a<br/> b &#32; c").content, "a\nb  \u{20}c");
        let bold = t("é&#32;&#32;<b>x</b> y");
        assert_eq!((bold.content.as_str(), bold.spans[0].0.clone()), ("é  x y", 4..5));
    }

    #[test]
    fn mistakes_come_with_a_way_out() {
        assert_eq!(fails("<col>\n<txt>a</txt></col>"), "Line 2: There is no tag <txt>. Did you mean \"text\"?");
        assert!(fails("<div/>").contains("row or col"));
        assert_eq!(fails("<col raduis=4/>"), "Line 1: <col> has no attribute \"raduis\". Did you mean \"radius\"?");
        assert!(fails("<button size=huge>a</button>").contains("sm, md or lg"));
        assert!(fails("<grid><rect/></grid>").contains("cols"));
        assert!(fails("<text><row/></text>").contains("not <row>"));
        assert!(fails("<col p=8 padding=9/>").contains("twice"));
    }
}
