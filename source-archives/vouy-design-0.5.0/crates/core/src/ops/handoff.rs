//! What a developer needs from a design: code, tokens, distances, colors and fonts.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Map, Value, json};
use vds_doc::{
    Color, Document, Effect, GradientStop, Node, NodeId, NodeKind, Paint, PaintKind, Rect, Variable, VariableCollection, VariableKind, VariableValue, Vec2,
};
use vds_export::{
    Assets, ReactOptions, css_color, css_for, css_variable_reference, export_svg, html_with, picture_name, react_kit, react_named, swiftui_kit, tailwind_with,
    vector_assets,
};

use super::*;
use crate::editor::{EditResult, Editor};

/// The kinds of code for a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// The declarations of the layer itself, one per line.
    Css,
    /// HTML of the layer and all in it, with inline styles.
    Html,
    /// The same with Tailwind classes.
    Tailwind,
    /// A React component with inline styles.
    React,
    /// A React component with Tailwind classes.
    ReactTailwind,
    /// React with a function for every component that is used. It imports the variables as `tokens.css`.
    ReactKit,
    /// The same with Tailwind classes.
    TailwindKit,
    /// SwiftUI views for the layers and their components, with the variables.
    SwiftUi,
}

/// The distance between two edges, in page units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Distance {
    pub axis: Axis,
    pub from: Vec2,
    pub to: Vec2,
    pub length: f32,
    /// A thin line that leads from the other layer to `to`, when that point is not on its edge.
    pub lead: Option<[Vec2; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsedColor {
    pub color: Color,
    /// The variable that the color comes from.
    pub variable: Option<String>,
    /// The layers that use it, each once.
    pub layers: Vec<NodeId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsedFont {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub size: f32,
    pub layers: Vec<NodeId>,
}

impl Editor {
    /// Code for a layer. Bound properties refer to the custom properties of [`Editor::tokens_css`].
    pub fn code(&self, id: NodeId, code: Code) -> EditResult<String> {
        self.code_of(&[id], code)
    }

    /// Code for several layers one after the other, each under its name.
    pub fn code_of(&self, ids: &[NodeId], code: Code) -> EditResult<String> {
        check_layers(&self.doc, ids)?;
        Ok(code_of(&self.doc, ids, code))
    }

    /// The variables as CSS custom properties: default modes in `:root`, and a block such as
    /// `[data-theme="dark"]` for every other mode. Boolean variables have no CSS form.
    pub fn tokens_css(&self) -> String {
        tokens_css(&self.doc)
    }

    /// The variables as JSON in the format of the Design Tokens Community Group. Values of other
    /// modes are in `$extensions.vouy.modes`.
    pub fn tokens_json(&self) -> String {
        serde_json::to_string_pretty(&tokens_json(&self.doc)).unwrap_or_default()
    }

    /// The distances to show between the selected layers and the one under the pointer. Give the
    /// frame around the selection when the pointer is on nothing.
    pub fn distances(&self, ids: &[NodeId], to: NodeId) -> Vec<Distance> {
        let shown = self.doc.get(to).is_some_and(|n| !matches!(n.kind, NodeKind::Page { .. })) && !ids.contains(&to);
        match (self.bounds_of(ids), self.bounds(to).filter(|_| shown)) {
            (Some(a), Some(b)) => distances(&a, &b),
            _ => Vec::new(),
        }
    }

    /// The colors of fills, strokes, gradients, texts and shadows in these layers and all below them, most used first.
    pub fn used_colors(&self, ids: &[NodeId]) -> Vec<UsedColor> {
        let mut out: Vec<UsedColor> = Vec::new();
        let mut known: HashMap<([u32; 4], Option<String>), usize> = HashMap::new();
        for n in below(&self.doc, ids).iter().filter_map(|id| self.doc.get(*id)) {
            // Text runs repeat what the text has, so each layer counts once.
            each_color(n, &mut |color, key| {
                let variable = key.and_then(|k| n.variables.bindings.get(&k)).filter(|v| self.doc.variables.contains_key(*v)).cloned();
                let at = *known.entry((bits(&color), variable.clone())).or_insert_with(|| {
                    out.push(UsedColor { color, variable, layers: Vec::new() });
                    out.len() - 1
                });
                if out[at].layers.last() != Some(&n.id) {
                    out[at].layers.push(n.id);
                }
            });
        }
        out.sort_by_key(|c| std::cmp::Reverse(c.layers.len()));
        out
    }

    /// The fonts of the texts in these layers and all below them, most used first.
    pub fn used_fonts(&self, ids: &[NodeId]) -> Vec<UsedFont> {
        let mut out: Vec<UsedFont> = Vec::new();
        let mut known = HashMap::new();
        for n in below(&self.doc, ids).iter().filter_map(|id| self.doc.get(*id)) {
            let Some(t) = n.kind.any_text() else { continue };
            // The base style shows only where no run covers it.
            let covered: usize = t.runs.iter().map(|r| r.end.saturating_sub(r.start)).sum();
            let base = (covered < t.content.len() || t.runs.is_empty()).then_some(&t.style);
            for s in base.into_iter().chain(t.runs.iter().map(|r| &r.style)) {
                let at = *known.entry((s.font_family.clone(), s.font_weight, s.italic, s.font_size.to_bits())).or_insert_with(|| {
                    out.push(UsedFont { family: s.font_family.clone(), weight: s.font_weight, italic: s.italic, size: s.font_size, layers: Vec::new() });
                    out.len() - 1
                });
                if !out[at].layers.contains(&n.id) {
                    out[at].layers.push(n.id);
                }
            }
        }
        out.sort_by_key(|f| std::cmp::Reverse(f.layers.len()));
        out
    }

    /// Replaces a color everywhere in these layers and all below them. Colors that come from a variable stay.
    pub fn replace_color(&mut self, ids: &[NodeId], from: Color, to: Color) -> EditResult {
        self.transact(|doc, tx| {
            check_color(&to)?;
            check_layers(doc, ids)?;
            recolor(doc, &mut tx.ed, ids, from, to);
            Ok(())
        })?;
        Ok(())
    }
}

/// The files behind the `/assets/` addresses in the code of these layers: shapes as SVG, and the pictures of fills as they are.
pub fn code_assets(doc: &Document, ids: &[NodeId]) -> Vec<(String, Vec<u8>)> {
    let assets = Assets::of(doc, ids);
    let mut out: Vec<(String, Vec<u8>)> =
        assets.files.iter().map(|(name, id)| (name.clone(), export_svg(doc, *id, &Default::default()).into_bytes())).collect();
    let shapes: HashSet<NodeId> = ids.iter().flat_map(|id| vector_assets(doc, *id)).collect();
    let mut names = HashSet::new();
    let mut left: Vec<NodeId> = ids.iter().rev().copied().collect();
    while let Some(n) = left.pop().and_then(|id| doc.get(id)) {
        if shapes.contains(&n.id) || !(n.visible || ids.contains(&n.id)) {
            continue;
        }
        let fills = if let NodeKind::Text(t) = &n.kind { &t.style.fills } else { &n.fills };
        for p in fills.iter().chain(&n.stroke.paints).filter(|p| p.visible) {
            if let PaintKind::Image { image_ref, .. } = &p.kind
                && let Some(data) = doc.images.get(image_ref)
            {
                let name = picture_name(doc, n, image_ref);
                if names.insert(name.clone()) {
                    out.push((name, data.to_vec()));
                }
            }
        }
        left.extend(n.children.iter().rev());
    }
    out
}

pub(crate) fn code_of(doc: &Document, ids: &[NodeId], code: Code) -> String {
    let assets = if code == Code::Css { Assets::of(doc, &[]) } else { Assets::of(doc, ids) };
    match code {
        Code::ReactKit => return react_kit(doc, ids, false, &assets),
        Code::TailwindKit => return react_kit(doc, ids, true, &assets),
        Code::SwiftUi => return swiftui_kit(doc, ids, &assets),
        _ => {}
    }
    let one = |id: &NodeId| {
        let text = match code {
            Code::Css => css_for(doc, *id),
            Code::Html => html_with(doc, *id, &assets),
            Code::Tailwind => tailwind_with(doc, *id, &assets),
            Code::React => react_named(doc, *id, &ReactOptions { tailwind: false }, &assets),
            Code::ReactTailwind => react_named(doc, *id, &ReactOptions { tailwind: true }, &assets),
            Code::ReactKit | Code::TailwindKit | Code::SwiftUi => String::new(),
        };
        let name = doc.get(*id).map_or("", |n| n.name.as_str()).replace(['*', '<', '>', '\n', '\r'], " ");
        match (ids.len(), code) {
            (1, _) => text,
            (_, Code::Html | Code::Tailwind) => format!("<!-- {name} -->\n{text}"),
            _ => format!("/* {name} */\n{text}"),
        }
    };
    ids.iter().map(one).collect::<Vec<_>>().join(if code == Code::Css { "\n\n" } else { "\n" })
}

fn check_color(c: &Color) -> EditResult {
    match [c.r, c.g, c.b, c.a].iter().all(|v| v.is_finite()) {
        true => Ok(()),
        false => Err(EditError::invalid("This is not a color.")),
    }
}

fn bits(c: &Color) -> [u32; 4] {
    [c.r, c.g, c.b, c.a].map(f32::to_bits)
}

/// The layers and all below them, each once.
fn below(doc: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids {
        if !seen.contains(id) {
            doc.walk(*id, |n, _| out.extend(seen.insert(n.id).then_some(n.id)));
        }
    }
    out
}

fn each_color(n: &Node, f: &mut impl FnMut(Color, Option<String>)) {
    let text = n.kind.any_text();
    let fills = if let NodeKind::Text(t) = &n.kind { &t.style.fills } else { &n.fills };
    for (list, paints) in [("fills", fills), ("strokes", &n.stroke.paints)] {
        for (i, p) in paints.iter().enumerate() {
            match &p.kind {
                PaintKind::Solid(c) => f(*c, Some(format!("{list}/{i}"))),
                k => stops(k).iter().for_each(|s| f(s.color, None)),
            }
        }
    }
    let label = text.filter(|_| !matches!(n.kind, NodeKind::Text(_))).map(|t| &t.style.fills);
    for p in label.into_iter().chain(text.into_iter().flat_map(|t| &t.runs).map(|r| &r.style.fills)).flatten() {
        match &p.kind {
            PaintKind::Solid(c) => f(*c, None),
            k => stops(k).iter().for_each(|s| f(s.color, None)),
        }
    }
    for e in &n.effects {
        if let Effect::DropShadow { color, .. } | Effect::InnerShadow { color, .. } = e {
            f(*color, None);
        }
    }
}

fn stops(k: &PaintKind) -> &[GradientStop] {
    match k {
        PaintKind::LinearGradient { stops, .. }
        | PaintKind::RadialGradient { stops, .. }
        | PaintKind::AngularGradient { stops, .. }
        | PaintKind::DiamondGradient { stops, .. } => stops,
        _ => &[],
    }
}

fn paint_colors(p: &mut Paint) -> Vec<&mut Color> {
    match &mut p.kind {
        PaintKind::Solid(c) => vec![c],
        PaintKind::LinearGradient { stops, .. }
        | PaintKind::RadialGradient { stops, .. }
        | PaintKind::AngularGradient { stops, .. }
        | PaintKind::DiamondGradient { stops, .. } => stops.iter_mut().map(|s| &mut s.color).collect(),
        PaintKind::Image { .. } => Vec::new(),
    }
}

/// [`Editor::replace_color`] for a preview: call it in [`Editor::preview`] with the color from before the drag.
pub fn recolor(doc: &mut Document, ed: &mut Edit, ids: &[NodeId], from: Color, to: Color) {
    if check_color(&to).is_err() {
        return;
    }
    let from = bits(&from);
    for id in below(doc, ids) {
        let mut has = false;
        if let Some(n) = doc.get(id) {
            each_color(n, &mut |c, _| has |= bits(&c) == from);
        }
        let Some(n) = ed.node(doc, id).filter(|_| has) else { continue };
        let before = n.clone();
        let mut change = |c: &mut Color| {
            if bits(c) == from {
                *c = to;
            }
        };
        let bound = |list: &str, i: usize| before.variables.bindings.contains_key(&format!("{list}/{i}"));
        let own_text = matches!(n.kind, NodeKind::Text(_));
        for (i, p) in n.fills.iter_mut().enumerate() {
            if own_text || !bound("fills", i) {
                paint_colors(p).into_iter().for_each(&mut change);
            }
        }
        for (i, p) in n.stroke.paints.iter_mut().enumerate() {
            if !bound("strokes", i) {
                paint_colors(p).into_iter().for_each(&mut change);
            }
        }
        if let Some(t) = n.kind.any_text_mut() {
            for (i, p) in t.style.fills.iter_mut().enumerate() {
                if !own_text || !bound("fills", i) {
                    paint_colors(p).into_iter().for_each(&mut change);
                }
            }
            t.runs.iter_mut().flat_map(|r| &mut r.style.fills).for_each(|p| paint_colors(p).into_iter().for_each(&mut change));
        }
        for e in &mut n.effects {
            if let Effect::DropShadow { color, .. } | Effect::InnerShadow { color, .. } = e {
                change(color);
            }
        }
        unlink_changed(&before, n);
    }
}

// Distances

/// The distances from box `a` to box `b`. Next to each other they have one for each direction in
/// which there is a gap. Otherwise there is one for each side.
pub fn distances(a: &Rect, b: &Rect) -> Vec<Distance> {
    const NONE: f32 = 0.01;
    // Along the axis, then across it.
    let one = |axis: Axis| -> Vec<Distance> {
        let flip = |r: &Rect| if axis == Axis::Horizontal { (r.x, r.x + r.w, r.y, r.y + r.h) } else { (r.y, r.y + r.h, r.x, r.x + r.w) };
        let point = |along: f32, at: f32| if axis == Axis::Horizontal { Vec2::new(along, at) } else { Vec2::new(at, along) };
        let ((a0, a1, a2, a3), (b0, b1, b2, b3)) = (flip(a), flip(b));
        let (lo, hi) = (a2.max(b2), a3.min(b3));
        let overlaps = lo <= hi;
        let at = if overlaps { (lo + hi) / 2. } else { (a2 + a3) / 2. };
        let line = |from: f32, to: f32| {
            let corner = if at < b2 { b2 } else { b3 };
            let lead = (!overlaps).then(|| [point(to, corner), point(to, at)]);
            Distance { axis, from: point(from, at), to: point(to, at), length: (to - from).abs(), lead }
        };
        if b0 >= a1 {
            vec![line(a1, b0)]
        } else if a0 >= b1 {
            vec![line(a0, b1)]
        } else {
            vec![line(a0, b0), line(a1, b1)]
        }
    };
    let (x, y) = (one(Axis::Horizontal), one(Axis::Vertical));
    let keep = match (x.len(), y.len()) {
        (1, 2) => x,
        (2, 1) => y,
        _ => x.into_iter().chain(y).collect(),
    };
    keep.into_iter().filter(|d| d.length > NONE && d.length.is_finite()).collect()
}

// Tokens

fn number(x: f32) -> String {
    let x = (f64::from(x) * 1000.).round() / 1000.;
    format!("{}", if x == 0. { 0. } else { x })
}

pub(crate) fn slug(name: &str, fallback: &str) -> String {
    let mapped: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let parts: Vec<&str> = mapped.split('-').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() { fallback.into() } else { parts.join("-") }
}

pub(crate) fn free(name: String, taken: &mut HashSet<String>) -> String {
    let mut names = std::iter::once(name.clone()).chain((2..).map(|i| format!("{name}-{i}")));
    names.find(|n| taken.insert(n.clone())).unwrap_or(name)
}

pub(crate) fn collections(doc: &Document) -> Vec<&VariableCollection> {
    let mut out: Vec<_> = doc.variable_collections.values().collect();
    out.sort_by_cached_key(|c| (c.name.to_lowercase(), c.id.clone()));
    out
}

fn members<'a>(doc: &'a Document, c: &'a VariableCollection) -> impl Iterator<Item = &'a Variable> {
    c.variables.iter().filter_map(|id| doc.variables.get(id))
}

fn value_in<'a>(v: &'a Variable, c: &VariableCollection, mode: &str) -> Option<&'a VariableValue> {
    v.values.get(mode).or_else(|| v.values.get(&c.default_mode))
}

/// Numbers that are used for nothing but opacity and font weight, which take no unit.
pub(crate) fn plain_numbers(doc: &Document) -> HashSet<&str> {
    const PLAIN: [&str; 4] = ["opacity", "fontWeight", "OPACITY", "FONT_WEIGHT"];
    let mut uses: HashMap<&str, bool> = HashMap::new();
    for n in doc.nodes.values() {
        for (key, id) in &n.variables.bindings {
            let mut id = id.as_str();
            // A layer uses what its variable points at too.
            for _ in 0..16 {
                *uses.entry(id).or_insert(true) &= PLAIN.contains(&key.as_str());
                let Some(v) = doc.variables.get(id) else { break };
                let Some(VariableValue::Alias(next)) = v.values.values().find(|x| matches!(x, VariableValue::Alias(_))) else { break };
                id = next;
            }
        }
    }
    let by_scope = |v: &Variable| !v.scopes.is_empty() && v.scopes.iter().all(|s| PLAIN.contains(&s.as_str()));
    doc.variables.values().filter(|v| uses.get(v.id.as_str()).copied().unwrap_or_else(|| by_scope(v))).map(|v| v.id.as_str()).collect()
}

pub(crate) fn css_text(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c.is_control() => out.push_str(&format!("\\{:x} ", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

/// The collection, its attribute in HTML, and the id and value of each mode.
pub(crate) type ModeAttribute = (String, String, Vec<(String, String)>);

/// The attribute of each collection and its value for each mode, as [`tokens_css`] writes them: the
/// ids of the collection and the modes, and the names.
pub(crate) fn mode_attributes(doc: &Document) -> Vec<ModeAttribute> {
    let mut names = HashSet::new();
    let attribute = |c: &VariableCollection| {
        let name = free(slug(&c.name, "mode"), &mut names);
        let mut modes = HashSet::new();
        let modes = c.modes.iter().filter(|m| m.id != c.default_mode).map(|m| (m.id.clone(), free(slug(&m.name, "mode"), &mut modes))).collect();
        (c.id.clone(), name, modes)
    };
    collections(doc).into_iter().map(attribute).collect()
}

pub(crate) fn tokens_css(doc: &Document) -> String {
    css_blocks(doc, ":root", &|v| css_variable_reference(v).trim_start_matches("var(").trim_end_matches(')').to_string())
}

/// The variables as custom properties with the names of `property`, the default modes in `head`.
pub(crate) fn css_blocks(doc: &Document, head: &str, property: &dyn Fn(&Variable) -> String) -> String {
    let all = collections(doc);
    let plain = plain_numbers(doc);
    let mut owner: HashMap<String, &str> = HashMap::new();
    let mut skipped = Vec::new();
    for c in &all {
        for v in members(doc, c).filter(|v| v.kind != VariableKind::Boolean) {
            let name = property(v);
            if *owner.entry(name.clone()).or_insert(&v.id) != v.id {
                skipped.push(format!("  /* {} in {} has the same name as another variable: {name} */\n", comment(&v.name), comment(&c.name)));
            }
        }
    }
    let line = |v: &Variable, value: &VariableValue| -> Option<String> {
        let name = property(v);
        if owner.get(&name) != Some(&v.id.as_str()) {
            return None;
        }
        let value = match value {
            VariableValue::Color(c) => css_color(c, 1.),
            VariableValue::Number(x) if plain.contains(v.id.as_str()) => number(*x),
            VariableValue::Number(x) => format!("{}px", number(*x)),
            VariableValue::String(s) => css_text(s),
            VariableValue::Boolean(_) => return None,
            VariableValue::Alias(id) => format!("var({})", property(doc.variables.get(id)?)),
        };
        Some(format!("  {name}: {value};\n"))
    };
    let mut out = format!("{head} {{\n");
    for c in &all {
        for v in members(doc, c) {
            out.extend(value_in(v, c, &c.default_mode).and_then(|x| line(v, x)));
        }
    }
    out.extend(skipped);
    out.push_str("}\n");
    let mut names = HashSet::new();
    for c in &all {
        let attribute = free(slug(&c.name, "mode"), &mut names);
        let mut modes = HashSet::new();
        for mode in c.modes.iter().filter(|m| m.id != c.default_mode) {
            let selector = format!("[data-{attribute}=\"{}\"]", free(slug(&mode.name, "mode"), &mut modes));
            let mut changed: BTreeSet<&str> = BTreeSet::new();
            let mut lines = String::new();
            for v in members(doc, c) {
                let now = value_in(v, c, &mode.id);
                if now != value_in(v, c, &c.default_mode) {
                    changed.insert(&v.id);
                    lines.extend(now.and_then(|x| line(v, x)));
                }
            }
            // A property that points at another one is worked out where it is declared, so what
            // points at a changed value has to be declared again.
            loop {
                let before = changed.len();
                for c2 in &all {
                    for v in members(doc, c2).filter(|v| v.kind != VariableKind::Boolean) {
                        let mode2 = if c2.id == c.id { &mode.id } else { &c2.default_mode };
                        let Some(x @ VariableValue::Alias(to)) = value_in(v, c2, mode2) else { continue };
                        if changed.contains(to.as_str()) && changed.insert(&v.id) {
                            lines.extend(line(v, x));
                        }
                    }
                }
                if changed.len() == before {
                    break;
                }
            }
            if !lines.is_empty() {
                out.push_str(&format!("\n{selector} {{\n{lines}}}\n"));
            }
        }
    }
    out
}

fn comment(s: &str) -> String {
    s.replace("*/", "* /")
}

/// Names cannot start with `$` or hold what references are made of.
fn token_name(name: &str) -> String {
    let name = name.replace(['{', '}', '.'], "-");
    match name.strip_prefix('$') {
        Some(rest) => format!("-{rest}"),
        None => name,
    }
}

fn tokens_json(doc: &Document) -> Value {
    // Every token first gets a path of its own, for the references. A name can be a token or a
    // folder, not both.
    let mut paths: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut tokens: HashSet<Vec<String>> = HashSet::new();
    let mut folders: HashSet<Vec<String>> = HashSet::new();
    let mut roots = HashSet::new();
    for c in collections(doc) {
        let root = free(token_name(&c.name), &mut roots);
        let split = |v: &Variable| -> Vec<String> { std::iter::once(root.clone()).chain(v.name.split('/').map(token_name)).collect() };
        for v in members(doc, c) {
            let path = split(v);
            folders.extend((1..path.len()).map(|i| path[..i].to_vec()));
        }
        for v in members(doc, c) {
            let mut path = split(v);
            let leaf = path.pop().unwrap_or_default();
            let names = std::iter::once(leaf.clone()).chain((2..).map(|i| format!("{leaf}-{i}")));
            for name in names {
                path.push(name);
                if !folders.contains(&path) && tokens.insert(path.clone()) {
                    break;
                }
                path.pop();
            }
            paths.insert(&v.id, path);
        }
    }
    let value = |x: &VariableValue| match x {
        VariableValue::Color(c) => {
            let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
            let hex = format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b));
            json!(if byte(c.a) == 255 { hex } else { format!("{hex}{:02x}", byte(c.a)) })
        }
        VariableValue::Number(x) => json!((f64::from(*x) * 1000.).round() / 1000.),
        VariableValue::String(s) => json!(s),
        VariableValue::Boolean(b) => json!(b),
        VariableValue::Alias(id) => paths.get(id.as_str()).map_or(Value::Null, |p| json!(format!("{{{}}}", p.join(".")))),
    };
    let mut root = Map::new();
    for c in collections(doc) {
        for v in members(doc, c) {
            let Some((leaf, folders)) = paths.get(v.id.as_str()).and_then(|p| p.split_last()) else { continue };
            let mut token = Map::new();
            let kind = match v.kind {
                VariableKind::Color => "color",
                VariableKind::Number => "number",
                VariableKind::String => "string",
                VariableKind::Boolean => "boolean",
            };
            token.insert("$type".into(), json!(kind));
            token.insert("$value".into(), value_in(v, c, &c.default_mode).map_or(Value::Null, value));
            if !v.description.is_empty() {
                token.insert("$description".into(), json!(v.description));
            }
            if c.modes.len() > 1 {
                let mut names = HashSet::new();
                let modes: Map<String, Value> =
                    c.modes.iter().map(|m| (free(m.name.clone(), &mut names), value_in(v, c, &m.id).map_or(Value::Null, value))).collect();
                token.insert("$extensions".into(), json!({"vouy": {"modes": modes}}));
            }
            let mut at = &mut root;
            for folder in folders {
                let next = at.entry(folder.clone()).or_insert_with(|| json!({}));
                if !next.is_object() {
                    *next = json!({});
                }
                let Value::Object(next) = next else { unreachable!() };
                at = next;
            }
            at.insert(leaf.clone(), Value::Object(token));
        }
    }
    Value::Object(root)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    fn lengths(d: &[Distance]) -> Vec<f32> {
        d.iter().map(|d| d.length).collect()
    }

    #[test]
    fn distances_between_boxes() {
        let r = Rect::new;
        let outer = r(0., 0., 100., 100.);
        let inner = r(10., 20., 30., 40.);
        assert_eq!(lengths(&distances(&inner, &outer)), [10., 60., 20., 40.]);
        assert_eq!(lengths(&distances(&outer, &inner)), [10., 60., 20., 40.]);
        assert_eq!(distances(&inner, &outer)[0].from, Vec2::new(10., 40.));
        // Side by side: one gap, at the middle of what they share.
        let right = distances(&r(0., 0., 10., 10.), &r(30., 4., 10., 10.));
        assert_eq!((right.len(), right[0].length, right[0].from, right[0].lead), (1, 20., Vec2::new(10., 7.), None));
        // Apart in both directions: two gaps, with lines that lead to the other box.
        let far = distances(&r(0., 0., 10., 10.), &r(30., 50., 10., 10.));
        assert_eq!(lengths(&far), [20., 40.]);
        assert_eq!((far[0].to, far[0].lead), (Vec2::new(30., 5.), Some([Vec2::new(30., 50.), Vec2::new(30., 5.)])));
        assert_eq!((far[1].from, far[1].to), (Vec2::new(5., 10.), Vec2::new(5., 50.)));
        // Part way over each other: one for each side.
        assert_eq!(lengths(&distances(&r(0., 0., 10., 10.), &r(5., 5., 10., 10.))), [5.; 4]);
        assert!(distances(&outer, &outer).is_empty());
        assert!(distances(&outer, &r(f32::NAN, 0., 1., 1.)).iter().all(|d| d.length.is_finite()));
    }

    #[test]
    fn distances_of_layers() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 100., 100., 100.);
        let a = rect(&mut e, f, 10., 10., 20., 20.);
        assert_eq!(lengths(&e.distances(&[a], f)), [10., 70., 10., 70.]);
        assert!(e.distances(&[a], a).is_empty() && e.distances(&[a], page).is_empty() && e.distances(&[], f).is_empty());
    }

    #[test]
    fn colors_and_fonts_in_use() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 50., 50.);
        let (red, blue) = (Color::rgb(255, 0, 0), Color::rgb(0, 0, 255));
        let ids: Vec<NodeId> = (0..3).map(|_| rect(&mut e, f, 0., 0., 5., 5.)).collect();
        e.edit_nodes(&[f], |n| n.fills = vec![Paint::solid(blue)]).unwrap();
        e.edit_nodes(&ids, |n| n.fills = vec![Paint::solid(red)]).unwrap();
        let t = text(&mut e, f, "Hi");
        let coll = e.add_variable_collection("C").unwrap();
        let v = e.add_variable(&coll, "red", VariableKind::Color, Some(VariableValue::Color(red))).unwrap();
        e.bind(&ids[2..], "fills/0", &v).unwrap();
        let used = e.used_colors(&[f, ids[0]]);
        let find = |c: Color, v: Option<&String>| used.iter().find(|u| u.color == c && u.variable.as_ref() == v).map(|u| u.layers.clone());
        assert_eq!(find(red, None), Some(ids[..2].to_vec()));
        assert_eq!((find(red, Some(&v)), find(blue, None)), (Some(vec![ids[2]]), Some(vec![f])));
        let fonts = e.used_fonts(&[f]);
        assert_eq!((fonts.len(), fonts[0].layers.as_slice()), (1, [t].as_slice()));
        let green = Color::rgb(0, 255, 0);
        one_step(&mut e, |e| {
            e.preview(|doc, ed| recolor(doc, ed, &[f], red, blue));
            e.preview(|doc, ed| recolor(doc, ed, &[f], red, green));
            e.commit_live();
        });
        assert_eq!(e.node(ids[0]).unwrap().fills, [Paint::solid(green)]);
        assert_eq!((e.node(ids[2]).unwrap().fills.clone(), e.bindings(ids[2]).len()), (vec![Paint::solid(red)], 1));
        one_step(&mut e, |e| e.replace_color(&[f], green, red).unwrap());
        refused(&mut e, |e| e.replace_color(&[f], red, Color { r: f32::NAN, ..red }));
    }

    #[test]
    fn code_refers_to_the_tokens() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 10., 10.);
        let c = e.add_variable_collection("Theme").unwrap();
        let light = e.doc.variable_collections[&c].default_mode.clone();
        let dark = e.add_variable_mode(&c, "Dark").unwrap();
        let mut add = |name: &str, kind, value| e.add_variable(&c, name, kind, Some(value)).unwrap();
        let brand = add("Brand/Main", VariableKind::Color, VariableValue::Color(Color::rgb(255, 0, 0)));
        let link = add("link", VariableKind::Color, VariableValue::Alias(brand.clone()));
        let half = add("half", VariableKind::Number, VariableValue::Number(50.));
        let gap = add("gap", VariableKind::Number, VariableValue::Number(8.5));
        add("word", VariableKind::String, VariableValue::String("a \"b\"\n".into()));
        add("on", VariableKind::Boolean, VariableValue::Boolean(true));
        add("Brand", VariableKind::Color, VariableValue::Color(Color { a: 0.5, ..Color::rgb(0, 0, 0) }));
        e.set_variable(&brand, &dark, VariableValue::Color(Color::rgb(0, 0, 255))).unwrap();
        e.bind(&[r], "fills/0", &link).unwrap();
        e.bind(&[r], "opacity", &half).unwrap();
        e.bind(&[r], "width", &gap).unwrap();
        let css = e.code(r, Code::Css).unwrap();
        for part in ["background: var(--color-link);", "opacity: calc(var(--half) / 100);", "width: var(--gap);"] {
            assert!(css.contains(part), "{css}");
        }
        let tokens = e.tokens_css();
        let expected = ":root {\n  --brand-main: #F00;\n  --color-link: var(--brand-main);\n  --half: 50;\n  --gap: 8.5px;\n  --word: \"a \\\"b\\\"\\a \";\n  \
                        --color-brand: rgba(0, 0, 0, 0.5);\n}\n\n[data-theme=\"dark\"] {\n  --brand-main: #00F;\n  --color-link: var(--brand-main);\n}\n";
        assert_eq!(tokens, expected);
        let json: Value = serde_json::from_str(&e.tokens_json()).unwrap();
        assert_eq!(json["Theme"]["Brand"]["Main"]["$value"], "#ff0000");
        assert_eq!(json["Theme"]["Brand"]["Main"]["$extensions"]["vouy"]["modes"]["Dark"], "#0000ff");
        assert_eq!(
            json["Theme"]["link"],
            json!({"$type": "color", "$value": "{Theme.Brand.Main}", "$extensions": {"vouy": {"modes": {"Mode 1": "{Theme.Brand.Main}", "Dark": "{Theme.Brand.Main}"}}}})
        );
        assert_eq!(json["Theme"]["Brand-2"]["$value"], "#00000080");
        assert_eq!(json["Theme"]["on"]["$value"], true);
        for code in [Code::Html, Code::Tailwind, Code::React, Code::ReactTailwind] {
            assert!(!e.code(r, code).unwrap().is_empty());
        }
        let other = rect(&mut e, page, 20., 0., 10., 10.);
        e.rename(other, "A **// --> b").unwrap();
        let both = e.code_of(&[r, other], Code::Css).unwrap();
        assert!(both.contains("\n\n/* A   // --  b */\n") && both.matches("*/").count() == 2, "{both}");
        assert!(e.code_of(&[r, other], Code::Html).unwrap().contains("<!-- A   // --  b -->\n<div"));
        assert!(e.code(page, Code::Css).is_err() && e.code(NodeId(999), Code::Css).is_err());
        assert!(e.variable_value(&brand, &light).is_some());
        assert_eq!((editor().tokens_css().as_str(), editor().tokens_json().as_str()), (":root {\n}\n", "{}"));
    }

    #[test]
    fn variables_with_the_same_css_name_are_noted() {
        let mut e = editor();
        for name in ["A", "B"] {
            let c = e.add_variable_collection(name).unwrap();
            e.add_variable(&c, "size", VariableKind::Number, None).unwrap();
        }
        let css = e.tokens_css();
        assert_eq!(css.matches("--size: 0px;").count(), 1);
        assert!(css.contains("/* size in B has the same name as another variable: --size */"));
    }
}
