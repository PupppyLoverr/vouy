//! The JSON format of the Design Tokens Community Group, with modes in `$extensions.vouy`, and Tokens Studio.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value, json};
use vds_doc::{
    Color, Document, Effect, GradientStop, LineHeight, Paint, PaintKind, Style, StyleProperty, TextCase, TextDecoration, TextStyle, VariableKind,
    VariableValue, Vec2,
};

use super::*;
use crate::ops::colors::{Oklch, from_oklch};
use crate::ops::{collections, free_name, plain_numbers};

const SCHEMA: &str = "https://www.designtokens.org/schemas/2025.10/format.json";
const MAX_CHAIN: usize = 32;
const MAX_STOPS: usize = 100;
const MAX_SHADOWS: usize = 32;

// Writing

/// The shortest number that reads back as the same one.
fn exact(x: f32) -> Value {
    if x.fract() == 0. && x.abs() < 1e9 { json!(x as i64) } else { json!(x.to_string().parse::<f64>().unwrap_or(0.)) }
}

pub fn hex(c: &Color) -> String {
    format!("#{}", c.to_hex().to_lowercase())
}

fn color(c: &Color) -> Value {
    let mut out = json!({"colorSpace": "srgb", "components": [exact(c.r), exact(c.g), exact(c.b)], "hex": hex(c)});
    if c.a != 1. {
        out["alpha"] = exact(c.a);
    }
    out
}

fn px(x: f32) -> Value {
    json!({"value": exact(x), "unit": "px"})
}

/// Names cannot start with `$` or hold what references are made of.
fn token_name(name: &str) -> String {
    let name = name.replace(['{', '}', '.'], "-");
    match name.strip_prefix('$') {
        Some(rest) => format!("-{rest}"),
        None => name,
    }
}

/// The type and value of a style, and what the format has no place for. `None` when it cannot be shown.
pub(crate) fn style_value(s: &Style) -> Option<(&'static str, Value, Value)> {
    match s {
        Style::Text(t) => {
            let ratio = match t.line_height {
                LineHeight::Auto => 1.2,
                LineHeight::Pixels(p) => p / t.font_size.max(0.01),
                LineHeight::Percent(p) => p / 100.,
            };
            let value = json!({"fontFamily": t.font_family, "fontSize": px(t.font_size), "fontWeight": t.font_weight,
                "letterSpacing": px(t.letter_spacing), "lineHeight": exact((ratio * 1e4).round() / 1e4)});
            let more = json!({"line_height": t.line_height, "italic": t.italic, "case": t.case, "decoration": t.decoration,
                "paragraph_spacing": exact(t.paragraph_spacing)});
            Some(("typography", value, more))
        }
        Style::Fill(paints) => {
            let mut shown = paints.iter().filter(|p| p.visible);
            let (Some(p), None) = (shown.next(), shown.next()) else { return None };
            let faded = |c: &Color| c.with_alpha(c.a * p.opacity);
            let (kind, handles, stops) = match &p.kind {
                PaintKind::Solid(c) => return Some(("color", color(&faded(c)), Value::Null)),
                PaintKind::LinearGradient { handles, stops } => ("linear", handles, stops),
                PaintKind::RadialGradient { handles, stops } => ("radial", handles, stops),
                PaintKind::AngularGradient { handles, stops } => ("angular", handles, stops),
                PaintKind::DiamondGradient { handles, stops } => ("diamond", handles, stops),
                PaintKind::Image { .. } => return None,
            };
            let stops: Vec<Value> = stops.iter().map(|s| json!({"color": color(&faded(&s.color)), "position": exact(s.pos)})).collect();
            let handles: Vec<Value> = handles.iter().map(|h| json!([exact(h.x), exact(h.y)])).collect();
            Some(("gradient", json!(stops), json!({"gradient": kind, "handles": handles})))
        }
        Style::Effect(effects) => {
            let one = |e: &Effect| {
                let (c, offset, radius, spread, inset) = match e {
                    Effect::DropShadow { color, offset, radius, spread, visible: true, .. } => (color, offset, radius, spread, false),
                    Effect::InnerShadow { color, offset, radius, spread, visible: true } => (color, offset, radius, spread, true),
                    _ => return None,
                };
                Some(json!({"color": color(c), "offsetX": px(offset.x), "offsetY": px(offset.y), "blur": px(*radius), "spread": px(*spread), "inset": inset}))
            };
            let list: Vec<Value> = effects.iter().filter_map(one).collect();
            (!list.is_empty()).then(|| ("shadow", json!(list), Value::Null))
        }
        Style::Grid(_) => None,
    }
}

fn group(name: &str) -> &'static str {
    match name {
        "text" => "Text styles",
        "stroke" => "Stroke styles",
        "effect" => "Effect styles",
        _ => "Color styles",
    }
}

fn property_name(p: StyleProperty) -> &'static str {
    match p {
        StyleProperty::Text => "text",
        StyleProperty::Stroke => "stroke",
        StyleProperty::Effect => "effect",
        _ => "fill",
    }
}

/// Gives each name a path of its own below `root`. A name can be a token or a group, not both.
fn paths<'a>(root: &str, names: impl Iterator<Item = (&'a str, &'a str)> + Clone) -> BTreeMap<&'a str, Vec<String>> {
    let split = |name: &str| -> Vec<String> { std::iter::once(root.to_string()).chain(name.split('/').map(token_name)).collect() };
    let mut groups: HashSet<Vec<String>> = HashSet::new();
    for (_, name) in names.clone() {
        let path = split(name);
        groups.extend((1..path.len()).map(|i| path[..i].to_vec()));
    }
    let mut taken: HashSet<Vec<String>> = HashSet::new();
    let mut out = BTreeMap::new();
    for (id, name) in names {
        let mut path = split(name);
        let leaf = path.pop().filter(|l| !l.is_empty()).unwrap_or_else(|| "token".into());
        for i in 1.. {
            path.push(if i == 1 { leaf.clone() } else { format!("{leaf}-{i}") });
            if !groups.contains(&path) && taken.insert(path.clone()) {
                break;
            }
            path.pop();
        }
        out.insert(id, path);
    }
    out
}

fn put(root: &mut Map<String, Value>, path: &[String], token: Value) {
    let Some((leaf, groups)) = path.split_last() else { return };
    let mut at = root;
    for g in groups {
        let next = at.entry(g.clone()).or_insert_with(|| json!({}));
        let Value::Object(next) = next else { return };
        at = next;
    }
    at.insert(leaf.clone(), token);
}

fn described(token: &mut Value, description: &str, more: Map<String, Value>) {
    if !description.is_empty() {
        token["$description"] = json!(description);
    }
    if !more.is_empty() {
        token["$extensions"] = json!({"vouy": more});
    }
}

pub fn export(doc: &Document, notes: &mut Notes) -> String {
    let plain = plain_numbers(doc);
    let all = collections(doc);
    let mut roots = HashSet::new();
    let mut root = Map::new();
    root.insert("$schema".into(), json!(SCHEMA));
    let mut place: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let members = |c: &'_ vds_doc::VariableCollection| c.variables.iter().filter_map(|id| doc.variables.get(id)).collect::<Vec<_>>();
    for c in &all {
        let name = free_name(token_name(&c.name), &mut roots);
        let own = members(c);
        let default = c.modes.iter().find(|m| m.id == c.default_mode).map(|m| m.name.as_str()).unwrap_or_default();
        let modes: Vec<&str> = c.modes.iter().map(|m| m.name.as_str()).collect();
        let order: Vec<&str> = own.iter().map(|v| v.name.as_str()).collect();
        root.insert(name.clone(), json!({"$extensions": {"vouy": {"collection": c.name, "modes": modes, "default": default, "order": order}}}));
        place.extend(paths(&name, own.iter().map(|v| (v.id.as_str(), v.name.as_str()))));
    }
    for c in &all {
        for v in members(c) {
            let Some(path) = place.get(v.id.as_str()) else { continue };
            let is_plain = plain.contains(v.id.as_str());
            let show = |x: &VariableValue| match x {
                VariableValue::Color(c) => color(c),
                VariableValue::Number(x) if is_plain => exact(*x),
                VariableValue::Number(x) => px(*x),
                VariableValue::String(s) => json!(s),
                VariableValue::Boolean(b) => json!(b),
                VariableValue::Alias(id) => place.get(id.as_str()).map_or(Value::Null, |p| json!(format!("{{{}}}", p.join(".")))),
            };
            let kind = match v.kind {
                VariableKind::Color => "color",
                VariableKind::Number if is_plain => "number",
                VariableKind::Number => "dimension",
                VariableKind::String => "string",
                VariableKind::Boolean => "boolean",
            };
            let value = |mode: &str| v.values.get(mode).or_else(|| v.values.get(&c.default_mode)).map_or(Value::Null, show);
            let mut token = json!({"$type": kind, "$value": value(&c.default_mode)});
            let mut more = Map::new();
            if c.modes.len() > 1 {
                // A list, because their order counts.
                let modes: Vec<Value> = c.modes.iter().map(|m| json!({"mode": m.name, "$value": value(&m.id)})).collect();
                more.insert("modes".into(), json!(modes));
            }
            if path[1..].join("/") != v.name {
                more.insert("name".into(), json!(v.name));
            }
            if !v.scopes.is_empty() {
                more.insert("scopes".into(), json!(v.scopes));
            }
            described(&mut token, &v.description, more);
            put(&mut root, path, token);
        }
    }
    styles(doc, &mut root, &mut roots, notes);
    serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default() + "\n"
}

fn styles(doc: &Document, root: &mut Map<String, Value>, roots: &mut HashSet<String>, notes: &mut Notes) {
    let mut keys: Vec<&String> = doc.styles.keys().collect();
    keys.sort_by_cached_key(|k| (doc.style_name(k).to_lowercase(), (*k).clone()));
    for property in ["fill", "stroke", "text", "effect"] {
        let own: Vec<&String> = keys
            .iter()
            .copied()
            .filter(|k| !matches!(doc.styles[*k], Style::Grid(_)) && property_name(vds_doc::style_property(doc, k)) == property)
            .filter(|k| {
                let shown = style_value(&doc.styles[*k]).is_some();
                if !shown {
                    notes.add(format!("The style {} is left out. It has a picture, several fills, or an effect that is no shadow.", brief(doc.style_name(k))));
                }
                shown
            })
            .collect();
        if own.is_empty() {
            continue;
        }
        let name = free_name(group(property).into(), roots);
        root.insert(name.clone(), json!({"$extensions": {"vouy": {"styles": property}}}));
        for (key, path) in paths(&name, own.iter().map(|k| (k.as_str(), doc.style_name(k)))) {
            let Some((kind, value, extra)) = doc.styles.get(key).and_then(style_value) else { continue };
            if let Some(Style::Effect(all)) = doc.styles.get(key)
                && value.as_array().is_some_and(|v| v.len() < all.len())
            {
                notes.add(format!("Of the style {} only the shadows that show are in the file.", brief(doc.style_name(key))));
            }
            let mut token = json!({"$type": kind, "$value": value});
            let mut more = Map::new();
            if path[1..].join("/") != doc.style_name(key) {
                more.insert("name".into(), json!(doc.style_name(key)));
            }
            if !extra.is_null() {
                more.insert("style".into(), extra);
            }
            described(&mut token, doc.style_meta.get(key).map_or("", |m| m.description.as_str()), more);
            put(root, &path, token);
        }
    }
}

// Reading

/// A token before its value is understood.
struct Leaf<'a> {
    path: Vec<String>,
    kind: String,
    value: &'a Value,
    more: &'a Value,
    description: Option<String>,
}

struct Source<'a> {
    leaves: Vec<Leaf<'a>>,
    /// The place of each token by its path with dots.
    places: HashMap<String, usize>,
}

pub fn read(text: &str) -> Result<Tokens, TokenError> {
    let root: Value = serde_json::from_str(text).map_err(|e| match e.to_string().contains("recursion limit") {
        true => TokenError::TooDeep,
        false => TokenError::Broken(format!("The JSON has a mistake in line {}.", e.line())),
    })?;
    let Value::Object(root) = &root else { return Err(TokenError::Broken("The file has a list where groups of tokens belong.".into())) };
    let mut leaves = Vec::new();
    walk(root, &mut Vec::new(), "", &mut leaves)?;
    let studio = root.contains_key("$themes") || root.contains_key("$metadata");
    let mut places = HashMap::new();
    for (i, l) in leaves.iter().enumerate() {
        places.insert(l.path.join("."), i);
    }
    if studio {
        // References of Tokens Studio leave the set out. Later sets win there.
        for (i, l) in leaves.iter().enumerate() {
            places.entry(l.path[1..].join(".")).and_modify(|at| *at = (*at).max(i)).or_insert(i);
        }
    }
    let source = Source { leaves, places };
    build(root, &source, studio)
}

fn walk<'a>(o: &'a Map<String, Value>, path: &mut Vec<String>, kind: &str, out: &mut Vec<Leaf<'a>>) -> Result<(), TokenError> {
    if path.len() > MAX_DEPTH {
        return Err(TokenError::TooDeep);
    }
    let own = o.get("$type").or_else(|| o.get("type").filter(|_| o.contains_key("value"))).and_then(Value::as_str);
    let kind = own.unwrap_or(kind).to_string();
    if let Some(value) = o.get("$value").or_else(|| o.get("value").filter(|_| own.is_some())).filter(|_| !path.is_empty()) {
        if out.len() >= MAX_TOKENS {
            return Err(TokenError::TooMany);
        }
        let description = o.get("$description").or_else(|| o.get("description")).and_then(Value::as_str).map(String::from);
        out.push(Leaf { path: path.clone(), kind, value, more: o.get("$extensions").unwrap_or(&Value::Null), description });
        return Ok(());
    }
    for (name, inner) in o.iter().filter(|(name, _)| !name.starts_with('$') || *name == "$root") {
        if let Value::Object(inner) = inner {
            path.push(name.clone());
            walk(inner, path, &kind, out)?;
            path.pop();
        }
    }
    Ok(())
}

/// The path in a reference such as `{brand.accent}`.
fn reference(v: &Value) -> Option<&str> {
    let inner = v.as_str()?.trim().strip_prefix('{')?.strip_suffix('}')?;
    (!inner.contains(['{', '}'])).then(|| inner.trim())
}

impl<'a> Source<'a> {
    fn find(&self, path: &str) -> Option<usize> {
        self.places.get(path).copied()
    }

    /// Follows references to a plain value and the type it has.
    fn settle(&self, value: &'a Value, kind: &str) -> Result<(&'a Value, String), TokenError> {
        let (mut value, mut kind) = (value, kind.to_string());
        let mut seen = Vec::new();
        while let Some(path) = reference(value) {
            let Some(at) = self.find(path) else { break };
            if seen.contains(&at) {
                return Err(self.circle(&seen));
            }
            if seen.len() > MAX_CHAIN {
                return Err(TokenError::Broken(format!("More than {MAX_CHAIN} tokens follow each other in a row.")));
            }
            seen.push(at);
            let next = &self.leaves[at];
            value = next.value;
            if kind.is_empty() {
                kind.clone_from(&next.kind);
            }
        }
        Ok((value, kind))
    }

    fn circle(&self, ids: &[usize]) -> TokenError {
        TokenError::Circle(ids.iter().take(6).map(|i| brief(&self.leaves[*i].path.join("."))).collect::<Vec<_>>().join(", "))
    }

    /// A part of a value made of several, such as the size in a text style.
    fn part(&self, of: &'a Value, key: &str) -> Result<&'a Value, TokenError> {
        self.settle(&of[key], "").map(|v| v.0)
    }
}

/// The values for modes that a token names, in order.
fn modes_of(more: &Value) -> Vec<(String, &Value)> {
    if let Some(list) = more["vouy"]["modes"].as_array() {
        return list.iter().filter_map(|m| Some((m["mode"].as_str()?.to_string(), m.get("$value")?))).collect();
    }
    let known = [&more["vouy"]["modes"], &more["com.figma"]["modes"], &more["modes"], &more["mode"]];
    let named = known.into_iter().find_map(Value::as_object);
    named.into_iter().flatten().map(|(k, v)| (k.clone(), v.get("$value").unwrap_or(v))).collect()
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

fn build(root: &Map<String, Value>, source: &Source, studio: bool) -> Result<Tokens, TokenError> {
    let mut notes = Notes::default();
    let ours = |v: &Value| v["$extensions"]["vouy"]["collection"].is_string();
    let grouped = root.values().any(ours) || source.leaves.iter().any(|l| l.more["vouy"]["modes"].is_object());
    let mut out = Tokens::default();
    // The set of each top group.
    let mut sets: BTreeMap<&str, usize> = BTreeMap::new();
    let mut orders: Vec<HashMap<String, usize>> = Vec::new();
    for (name, v) in root.iter().filter(|(name, _)| !name.starts_with('$')) {
        let more = &v["$extensions"]["vouy"];
        if more["styles"].is_string() || !v.is_object() || (!(grouped || studio) && !out.sets.is_empty()) {
            continue;
        }
        let mut set = Set::default();
        if grouped || studio {
            set.name = Some(more["collection"].as_str().unwrap_or(name).to_string());
            sets.insert(name, out.sets.len());
        }
        let mut seen = HashSet::new();
        set.modes = texts(&more["modes"]).into_iter().filter(|m| seen.insert(m.clone())).map(Some).collect();
        set.default = set.modes.iter().position(|m| m.as_deref() == more["default"].as_str()).unwrap_or(0);
        orders.push(texts(&more["order"]).into_iter().enumerate().map(|(i, n)| (n, i)).collect());
        out.sets.push(set);
    }
    if out.sets.is_empty() {
        out.sets.push(Set::default());
        orders.push(HashMap::new());
    }
    let set_of = |l: &Leaf| if grouped || studio { sets.get(l.path[0].as_str()).copied() } else { Some(0) };
    for l in &source.leaves {
        let Some(at) = set_of(l) else { continue };
        for (mode, _) in modes_of(l.more) {
            if !out.sets[at].modes.iter().any(|m| m.as_ref() == Some(&mode)) {
                out.sets[at].modes.push(Some(mode));
            }
        }
        if out.sets[at].modes.len() > crate::ops::MAX_MODES {
            return Err(TokenError::Broken(format!("A collection can have {} modes.", crate::ops::MAX_MODES)));
        }
    }
    out.sets.iter_mut().filter(|s| s.modes.is_empty()).for_each(|s| s.modes.push(None));

    // First what the tokens are, so that references can name a place.
    let mut kinds: Vec<Option<(usize, VariableKind)>> = Vec::new();
    for l in &source.leaves {
        let styled = root.get(l.path[0].as_str()).and_then(|g| g["$extensions"]["vouy"]["styles"].as_str());
        let label = brief(&l.path.join("."));
        let (settled, kind) = source.settle(l.value, &l.kind)?;
        if let Some(property) = styled.or(match kind.as_str() {
            "typography" => Some("text"),
            "shadow" | "boxShadow" => Some("effect"),
            "gradient" => Some("fill"),
            _ => None,
        }) {
            kinds.push(None);
            match style(source, l, settled, &kind, property)? {
                Some(s) => out.styles.push(s),
                None => notes.add(format!("{label} is left out. Its value cannot be read as a style.")),
            }
            continue;
        }
        let found = kind_of(&kind, settled).and_then(|k| Some((set_of(l)?, k)));
        if found.is_none() {
            let what = if kind.is_empty() { "It has no type.".into() } else { format!("The type {} is not supported.", brief(&kind)) };
            notes.add(format!("{label} is left out. {what}"));
        }
        kinds.push(found);
    }
    let mut place: Vec<Option<(usize, usize)>> = vec![None; source.leaves.len()];
    let mut lists: Vec<Vec<usize>> = vec![Vec::new(); out.sets.len()];
    let names: Vec<String> = source.leaves.iter().map(|l| name_of(l, usize::from(grouped || studio))).collect();
    for (i, k) in kinds.iter().enumerate() {
        if let Some((set, _)) = k {
            lists[*set].push(i);
        }
    }
    for (set, list) in lists.iter_mut().enumerate() {
        list.sort_by_key(|i| orders[set].get(&names[*i]).copied().unwrap_or(usize::MAX));
        list.iter().enumerate().for_each(|(n, i)| place[*i] = Some((set, n)));
    }
    for (set, list) in lists.iter().enumerate() {
        for i in list {
            let l = &source.leaves[*i];
            let Some((_, kind)) = kinds[*i] else { continue };
            let label = brief(&l.path.join("."));
            let mut give = |v: &Value| -> Option<Given> {
                if let Some(path) = reference(v) {
                    return match source.find(path) {
                        Some(to) => {
                            let same = kinds[to].is_some_and(|k| k.1 == kind);
                            if !same {
                                notes.add(format!("{label} follows {}, which is another type or left out.", brief(path)));
                            }
                            place[to].filter(|_| same).map(|(s, t)| Given::Token(s, t))
                        }
                        None => Some(Given::Outside(path.replace('.', "/"))),
                    };
                }
                let value = literal(kind, v);
                if value.is_none() {
                    notes.add(format!("{label} has a value that cannot be read: {}.", brief(&v.to_string())));
                }
                value.map(Given::Value)
            };
            let mut values = vec![None; out.sets[set].modes.len()];
            for (mode, v) in modes_of(l.more) {
                // Two modes can have the same name. The first one counts.
                if let Some(at) = out.sets[set].modes.iter().position(|m| m.as_ref() == Some(&mode)).filter(|at| values[*at].is_none()) {
                    values[at] = give(v);
                }
            }
            let default = out.sets[set].default;
            if values[default].is_none() {
                values[default] = give(l.value);
            }
            let scopes = l.more["vouy"]["scopes"].is_array().then(|| texts(&l.more["vouy"]["scopes"]));
            out.sets[set].tokens.push(Token { name: names[*i].clone(), kind, values, description: l.description.clone(), scopes, whole: true });
        }
    }
    out.notes = notes.done();
    Ok(out)
}

fn name_of(l: &Leaf, skip: usize) -> String {
    if let Some(name) = l.more["vouy"]["name"].as_str() {
        return name.into();
    }
    let parts: Vec<&str> = l.path.iter().skip(skip).map(String::as_str).filter(|p| *p != "$root").collect();
    if parts.is_empty() { l.path.first().cloned().unwrap_or_default() } else { parts.join("/") }
}

fn kind_of(kind: &str, value: &Value) -> Option<VariableKind> {
    Some(match kind {
        "color" => VariableKind::Color,
        "dimension" | "number" | "fontWeight" | "fontWeights" | "fontSize" | "fontSizes" | "lineHeight" | "lineHeights" | "letterSpacing" | "opacity"
        | "spacing" | "sizing" | "borderRadius" | "borderWidth" | "paragraphSpacing" => VariableKind::Number,
        "string" | "text" | "fontFamily" | "fontFamilies" => VariableKind::String,
        "boolean" => VariableKind::Boolean,
        "" => match value {
            Value::Bool(_) => VariableKind::Boolean,
            Value::Number(_) => VariableKind::Number,
            Value::String(s) if css::color(s).is_some() => VariableKind::Color,
            _ => return None,
        },
        _ => return None,
    })
}

fn literal(kind: VariableKind, v: &Value) -> Option<VariableValue> {
    Some(match kind {
        VariableKind::Color => VariableValue::Color(read_color(v)?),
        VariableKind::Number => VariableValue::Number(read_number(v)?),
        VariableKind::String => VariableValue::String(match v {
            Value::Array(_) => texts(v).join(", "),
            Value::Number(n) => n.to_string(),
            _ => v.as_str().filter(|s| !(s.contains('{') && s.contains('}')))?.into(),
        }),
        VariableKind::Boolean => VariableValue::Boolean(match v.as_str() {
            Some("true") => true,
            Some("false") => false,
            _ => v.as_bool()?,
        }),
    })
}

fn number(v: &Value) -> Option<f32> {
    Some(v.as_f64()? as f32).filter(|x| x.is_finite())
}

fn read_number(v: &Value) -> Option<f32> {
    if let Some(s) = v.as_str() {
        return css::length(s).or_else(|| weight(s));
    }
    let Some(inner) = v.get("value") else { return number(v) };
    let x = number(inner)?;
    match v["unit"].as_str() {
        Some("px") | None => Some(x),
        Some("rem") => Some(x * 16.),
        _ => None,
    }
}

/// The names that the format has for font weights.
fn weight(name: &str) -> Option<f32> {
    Some(match name.to_ascii_lowercase().replace([' ', '_'], "-").as_str() {
        "thin" | "hairline" => 100.,
        "extra-light" | "ultra-light" | "extralight" => 200.,
        "light" => 300.,
        "normal" | "regular" | "book" => 400.,
        "medium" => 500.,
        "semi-bold" | "demi-bold" | "semibold" => 600.,
        "bold" => 700.,
        "extra-bold" | "ultra-bold" | "extrabold" => 800.,
        "black" | "heavy" => 900.,
        _ => return None,
    })
}

fn read_color(v: &Value) -> Option<Color> {
    if let Some(s) = v.as_str() {
        return css::color(s);
    }
    let alpha = v.get("alpha").map_or(Some(1.), number)?.clamp(0., 1.);
    let parts: Vec<f32> = v["components"].as_array()?.iter().map(|c| if c == "none" { Some(0.) } else { number(c) }).collect::<Option<_>>()?;
    let by_hex = || v["hex"].as_str().and_then(css::color).map(|c| c.with_alpha(alpha));
    let &[a, b, c] = parts.as_slice() else { return by_hex() };
    match v["colorSpace"].as_str() {
        Some("srgb") => Some(Color { r: a.clamp(0., 1.), g: b.clamp(0., 1.), b: c.clamp(0., 1.), a: alpha }),
        Some("hsl") => Some(css::hsl(a / 360., b / 100., c / 100.).with_alpha(alpha)),
        Some("oklch") => Some(from_oklch(Oklch { l: a, c: b.max(0.), h: c.to_radians() }).with_alpha(alpha)),
        _ => by_hex(),
    }
}

/// A length in a style, within what the app can draw.
fn within(v: Option<f32>, low: f32, high: f32) -> Option<f32> {
    v.filter(|x| (low..=high).contains(x))
}

fn style(source: &Source, l: &Leaf, value: &Value, kind: &str, property: &str) -> Result<Option<StyleToken>, TokenError> {
    let own = &l.more["vouy"]["style"];
    let made = match (property, kind) {
        ("text", _) => text_style(source, value, own)?.map(Style::Text),
        ("effect", _) => shadows(source, value)?.map(Style::Effect),
        (_, "gradient") => gradient(source, value, own)?.map(|p| Style::Fill(vec![p])),
        _ => read_color(value).map(|c| Style::Fill(vec![Paint::solid(c)])),
    };
    let property = match property {
        "text" => StyleProperty::Text,
        "effect" => StyleProperty::Effect,
        "stroke" => StyleProperty::Stroke,
        _ => StyleProperty::Fill,
    };
    let skip = usize::from(l.path.len() > 1 && l.path[0] == group(property_name(property)));
    Ok(made.map(|style| StyleToken { name: name_of(l, skip), property, style, description: l.description.clone() }))
}

fn text_style(source: &Source, v: &Value, own: &Value) -> Result<Option<TextStyle>, TokenError> {
    if !v.is_object() {
        return Ok(None);
    }
    let family = source.part(v, "fontFamily")?;
    let family = family.as_str().map(String::from).or_else(|| texts(family).into_iter().next()).unwrap_or_else(|| "Inter".into());
    let family = family.split(',').next().unwrap_or_default().trim().trim_matches(['"', '\'']).to_string();
    let given = |key: &str, low: f32, high: f32, usual: f32| -> Result<Option<f32>, TokenError> {
        let part = source.part(v, key)?;
        Ok(if part.is_null() { Some(usual) } else { within(read_number(part), low, high) })
    };
    let size = given("fontSize", 1., 10_000., 16.)?;
    let weight = given("fontWeight", 1., 1000., 400.)?;
    let spacing = given("letterSpacing", -1000., 1000., 0.)?;
    let leading = source.part(v, "lineHeight")?;
    let (Some(size), Some(weight), Some(spacing)) = (size, weight, spacing) else { return Ok(None) };
    if family.is_empty() || family.chars().count() > 200 {
        return Ok(None);
    }
    let kept: Option<LineHeight> = serde_json::from_value(own["line_height"].clone()).ok();
    let line_height = match (leading, within(read_number(leading), 0., 10_000.)) {
        (_, None) => LineHeight::Auto,
        (Value::Number(_), Some(ratio)) => {
            let now = kept.and_then(|h| style_value(&Style::Text(TextStyle { font_size: size, line_height: h, ..Default::default() })));
            let same = now.and_then(|n| number(&n.1["lineHeight"])).is_some_and(|n| (n - ratio).abs() < 1e-3);
            kept.filter(|_| same).unwrap_or(LineHeight::Percent((ratio * 1e4).round() / 100.))
        }
        (Value::String(s), Some(x)) if s.trim().ends_with('%') => LineHeight::Percent(x),
        (_, Some(x)) => LineHeight::Pixels(x),
    };
    Ok(Some(TextStyle {
        font_family: family,
        font_weight: weight.round() as u16,
        italic: own["italic"] == true,
        font_size: size,
        line_height,
        letter_spacing: spacing,
        paragraph_spacing: within(number(&own["paragraph_spacing"]), 0., 10_000.).unwrap_or(0.),
        case: serde_json::from_value(own["case"].clone()).unwrap_or(TextCase::Original),
        decoration: serde_json::from_value(own["decoration"].clone()).unwrap_or(TextDecoration::None),
        ..Default::default()
    }))
}

fn shadows(source: &Source, v: &Value) -> Result<Option<Vec<Effect>>, TokenError> {
    let list = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![v],
        _ => return Ok(None),
    };
    let mut out = Vec::new();
    for s in &list {
        let (s, _) = source.settle(s, "")?;
        let far = |a: &str, b: &str| -> Result<Option<f32>, TokenError> {
            let part = source.part(s, if s.get(a).is_some() { a } else { b })?;
            Ok(if part.is_null() { Some(0.) } else { within(read_number(part), -1e6, 1e6) })
        };
        let (x, y, blur, spread) = (far("offsetX", "x")?, far("offsetY", "y")?, far("blur", "blur")?, far("spread", "spread")?);
        let color = read_color(source.part(s, "color")?);
        let (Some(x), Some(y), Some(radius), Some(spread), Some(color)) = (x, y, blur.filter(|b| (0. ..=vds_doc::MAX_BLUR).contains(b)), spread, color) else {
            return Ok(None);
        };
        let offset = Vec2::new(x, y);
        out.push(match s["inset"] == true || s["type"] == "innerShadow" {
            true => Effect::InnerShadow { color, offset, radius, spread, visible: true },
            false => Effect::DropShadow { color, offset, radius, spread, visible: true, show_behind: false },
        });
    }
    Ok((1..=MAX_SHADOWS).contains(&out.len()).then_some(out))
}

fn gradient(source: &Source, v: &Value, own: &Value) -> Result<Option<Paint>, TokenError> {
    let Some(list) = v.as_array().filter(|l| (2..=MAX_STOPS).contains(&l.len())) else { return Ok(None) };
    let mut stops = Vec::new();
    for s in list {
        let (s, _) = source.settle(s, "")?;
        let (Some(color), Some(pos)) = (read_color(source.part(s, "color")?), number(source.part(s, "position")?)) else { return Ok(None) };
        stops.push(GradientStop { pos: pos.clamp(0., 1.), color });
    }
    let point = |h: &Value| Some(Vec2::new(within(number(&h[0]), -100., 100.)?, within(number(&h[1]), -100., 100.)?));
    let given = own["handles"].as_array().and_then(|h| h.iter().map(point).collect::<Option<Vec<_>>>());
    let handles: [Vec2; 3] = given.and_then(|h| h.try_into().ok()).unwrap_or([Vec2::new(0.5, 0.), Vec2::new(0.5, 1.), Vec2::new(0., 0.)]);
    let kind = match own["gradient"].as_str() {
        Some("radial") => PaintKind::RadialGradient { handles, stops },
        Some("angular") => PaintKind::AngularGradient { handles, stops },
        Some("diamond") => PaintKind::DiamondGradient { handles, stops },
        _ => PaintKind::LinearGradient { handles, stops },
    };
    Ok(Some(Paint { kind, ..Paint::solid(Color::BLACK) }))
}
