//! Numbers, colours, paints and shadows as they are written in attributes.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};
use vds_doc::{Color, Document, Effect, ImageScaleMode, Paint, PaintKind, VariableKind, VariableValue, Vec2};

use super::hint;
use crate::ops::GLASS_PRESETS;
use crate::tools::look;

pub type Read<T> = Result<T, String>;

const BIG: f32 = 100_000.;

/// The variables of a document by name and id, as attributes name them.
#[derive(Default)]
pub struct Names {
    by_name: HashMap<String, Vec<String>>,
    /// Name and kind.
    by_id: HashMap<String, (String, VariableKind)>,
    /// Name of a mode, or "Collection:Mode", to both ids.
    modes: BTreeMap<String, Vec<(String, String)>>,
    /// Colours in the first mode, for the parts of a text, which cannot follow a variable.
    colors: HashMap<String, Color>,
}

impl Names {
    pub fn of(doc: &Document) -> Self {
        let mut out = Self::default();
        for v in doc.variables.values() {
            out.by_name.entry(v.name.clone()).or_default().push(v.id.clone());
            out.by_id.insert(v.id.clone(), (v.name.clone(), v.kind));
            if let Some(VariableValue::Color(c)) = doc.pages.first().and_then(|p| doc.resolve_variable(*p, &v.id)) {
                out.colors.insert(v.id.clone(), c);
            }
        }
        for c in doc.variable_collections.values() {
            for m in &c.modes {
                for name in [m.name.clone(), format!("{}:{}", c.name, m.name)] {
                    out.modes.entry(name).or_default().push((c.id.clone(), m.id.clone()));
                }
            }
        }
        out
    }

    pub fn color(&self, id: &str) -> Option<Color> {
        self.colors.get(id).copied()
    }

    fn find(&self, name: &str) -> Option<&str> {
        if self.by_id.contains_key(name) {
            return self.by_id.get_key_value(name).map(|(id, _)| id.as_str());
        }
        self.by_name.get(name).filter(|ids| ids.len() == 1).map(|ids| ids[0].as_str())
    }

    /// The id of a variable written as `$name` or `${name}`.
    pub fn variable(&self, text: &str, kind: VariableKind) -> Read<String> {
        let name = text.trim_start_matches('$').trim_start_matches('{').trim_end_matches('}');
        if self.by_name.get(name).is_some_and(|ids| ids.len() > 1) {
            return Err(format!("several variables are called \"{name}\". Write the id of one, like ${{{}}}", self.by_name[name][0]));
        }
        let id = self.find(name).ok_or_else(|| {
            let all = self.by_name.keys().map(String::as_str);
            format!("there is no variable \"${name}\".{} Make it with <vars>", hint(name, all))
        })?;
        if self.by_id[id].1 != kind {
            let word = |k| match k {
                VariableKind::Color => "color",
                VariableKind::Number => "number",
                VariableKind::String => "text",
                VariableKind::Boolean => "boolean",
            };
            return Err(format!("\"${name}\" is a {} variable, and this needs a {} variable", word(self.by_id[id].1), word(kind)));
        }
        Ok(id.to_string())
    }

    /// How a variable is written, `None` when it is gone.
    pub fn show(&self, id: &str) -> Option<String> {
        let (name, _) = self.by_id.get(id)?;
        let unique = self.by_name.get(name).is_some_and(|ids| ids.len() == 1) && !self.by_id.contains_key(name);
        let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '.'));
        let tail_is_number = name.rsplit_once('/').is_some_and(|(_, t)| t.parse::<f32>().is_ok());
        Some(match unique {
            true if plain(name) && !tail_is_number => format!("${name}"),
            true if !name.contains(['}', ',']) => format!("${{{name}}}"),
            _ => format!("${{{id}}}"),
        })
    }

    /// The collection and mode that a `mode` attribute names.
    pub fn mode(&self, name: &str) -> Read<(String, String)> {
        let loose = || self.modes.iter().filter(|m| m.0.eq_ignore_ascii_case(name)).flat_map(|m| m.1).cloned().collect();
        let found: Option<Vec<_>> = self.modes.get(name).cloned().or_else(|| Some(loose()).filter(|l: &Vec<_>| !l.is_empty()));
        match found.as_deref() {
            Some([one]) => Ok(one.clone()),
            Some(_) => {
                let end = format!(":{name}").to_lowercase();
                let all: Vec<&str> = self.modes.keys().filter(|k| k.to_lowercase().ends_with(&end)).map(String::as_str).collect();
                Err(format!("several collections have a mode \"{name}\". Write one of these: {}", all.join(", ")))
            }
            None => Err(format!("there is no mode \"{name}\".{}", hint(name, self.modes.keys().map(String::as_str)))),
        }
    }
}

/// Three decimals, whole numbers without a point.
pub fn show_number(v: f32) -> String {
    look::number(v).to_string()
}

/// A number, `px` allowed.
pub fn number(text: &str) -> Read<f32> {
    let t = text.trim();
    let t = t.strip_suffix("px").unwrap_or(t).trim();
    t.parse::<f32>().ok().filter(|v| v.is_finite() && v.abs() <= BIG).ok_or_else(|| format!("\"{text}\" is not a number"))
}

pub fn range(text: &str, min: f32, max: f32) -> Read<f32> {
    let v = number(text)?;
    if (min..=max).contains(&v) { Ok(v) } else { Err(format!("{} is out of range, from {} to {}", show_number(v), show_number(min), show_number(max))) }
}

/// `true` for a bare attribute.
pub fn flag(text: Option<&str>) -> Read<bool> {
    match text {
        None | Some("true" | "1" | "yes" | "on" | "") => Ok(true),
        Some("false" | "0" | "no" | "off" | "none") => Ok(false),
        Some(other) => Err(format!("\"{other}\" is neither true nor false")),
    }
}

/// Splits at `sep` outside of brackets.
pub fn split(text: &str, sep: char) -> Vec<&str> {
    let (mut out, mut depth, mut from) = (Vec::new(), 0_usize, 0);
    for (i, c) in text.char_indices() {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            c if depth == 0 && (c == sep || (sep == ' ' && c.is_whitespace())) => {
                out.push(text[from..i].trim());
                from = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(text[from..].trim());
    out.retain(|s| !s.is_empty());
    out
}

const COLORS: [(&str, &str); 3] = [("white", "#FFFFFF"), ("black", "#000000"), ("transparent", "#00000000")];

/// `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb()`, `rgba()`, `white`, `black`, `transparent`, and any of them with `/50` for the opacity in percent.
pub fn color(text: &str) -> Read<Color> {
    let text = text.trim();
    let wrong = || format!("\"{text}\" is not a color. Write it like #1E90FF, #1E90FF80, white or $name");
    if let Some((base, percent)) = text.rsplit_once('/')
        && !text.contains('(')
    {
        let c = color(base)?;
        return Ok(c.with_alpha(c.a * range(percent, 0., 100.)? / 100.));
    }
    if let Some((_, hex)) = COLORS.iter().find(|(n, _)| n.eq_ignore_ascii_case(text)) {
        return Color::from_hex(hex).ok_or_else(wrong);
    }
    if let Some(inner) = text.strip_prefix("rgba(").or(text.strip_prefix("rgb(")).and_then(|t| t.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
        let byte = |i: usize| range(parts.get(i).copied().unwrap_or_default(), 0., 255.).map(|v| v / 255.);
        let alpha = match parts.get(3) {
            None => 1.,
            Some(p) => match p.strip_suffix('%') {
                Some(p) => range(p, 0., 100.)? / 100.,
                None => range(p, 0., 1.)?,
            },
        };
        return if parts.len() == 3 || parts.len() == 4 { Ok(Color { r: byte(0)?, g: byte(1)?, b: byte(2)?, a: alpha }) } else { Err(wrong()) };
    }
    text.strip_prefix('#').filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit())).and_then(Color::from_hex).ok_or_else(wrong)
}

pub fn show_color(c: &Color, opacity: f32) -> String {
    look::hex(c, opacity)
}

/// One entry of a fill or a border, and the variable that sets its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintIn {
    pub paint: Paint,
    pub variable: Option<String>,
}

/// Reads paints, back to front, separated by commas. Entries that are written like one of `now`
/// are that one, so nothing that this text cannot say is lost.
pub fn paints(text: &str, names: &Names, now: &[(String, Paint)]) -> Read<Vec<PaintIn>> {
    if text.trim() == "none" || text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let items = split(text, ',');
    if items.len() > 20 {
        return Err("a layer takes at most 20 paints here".into());
    }
    items.into_iter().map(|t| paint(t, names, now)).collect()
}

fn paint(text: &str, names: &Names, now: &[(String, Paint)]) -> Read<PaintIn> {
    let same = now.iter().find(|(t, _)| t == text).map(|(_, p)| p);
    let (body, visible) = match text.strip_suffix(" off") {
        Some(b) => (b.trim(), false),
        None => (text, true),
    };
    let done = |paint: Paint, variable: Option<String>| Ok(PaintIn { paint: same.cloned().unwrap_or(Paint { visible, ..paint }), variable });
    if body.starts_with('$') {
        let whole = names.variable(body, VariableKind::Color);
        let (id, opacity) = match (whole, body.rsplit_once('/')) {
            (Err(_), Some((base, percent))) if percent.parse::<f32>().is_ok() => (names.variable(base, VariableKind::Color)?, range(percent, 0., 100.)? / 100.),
            (whole, _) => (whole?, 1.),
        };
        return done(Paint { opacity, ..Paint::solid(Color::BLACK) }, Some(id));
    }
    let Some((kind, inner)) = body.split_once('(').filter(|(k, _)| !k.starts_with("rgb")) else {
        return done(Paint::solid(color(body)?), None);
    };
    let inner = inner.strip_suffix(')').ok_or_else(|| format!("\"{body}\" needs a \")\""))?;
    if kind == "image" {
        let paint = same.cloned().map_or_else(|| image(inner), Ok)?;
        return done(paint, None);
    }
    if !["linear", "radial", "angular", "diamond"].contains(&kind) {
        return Err(format!("\"{kind}\" is not a paint. Use a color, linear(), radial(), angular() or diamond()"));
    }
    let mut parts = split(inner, ',');
    let mut value = json!({"type": kind});
    let first = parts.first().copied().unwrap_or_default();
    if let Some(points) = first.strip_prefix("from ") {
        let numbers = points.split_whitespace().filter(|w| *w != "to").map(|w| range(w, -10., 10.)).collect::<Read<Vec<f32>>>()?;
        let [a, b, c, d] = numbers[..] else { return Err(format!("\"{first}\" must be like \"from 0 0 to 1 1\"")) };
        (value["from"], value["to"]) = (json!([a, b]), json!([c, d]));
        parts.remove(0);
    } else if let Ok(angle) = number(first.trim_end_matches("deg")) {
        value["angle"] = json!(angle);
        parts.remove(0);
    }
    if parts.len() < 2 || parts.len() > 64 {
        return Err(format!("\"{kind}\" needs 2 to 64 colors, like {kind}(90, #FFFFFF, #1E90FF)"));
    }
    let count = parts.len() as f32 - 1.;
    let mut stops = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let (c, at) = match part.rsplit_once(' ').filter(|(_, at)| at.ends_with('%')) {
            Some((c, at)) => (c, range(at.trim_end_matches('%'), 0., 100.)? / 100.),
            None => (*part, i as f32 / count),
        };
        stops.push(json!({"at": at, "color": show_color(&color(c)?, 1.)}));
    }
    value["stops"] = Value::Array(stops);
    let mut made = look::paints(&value, "fill").map_err(|e| e.0)?;
    done(made.remove(0), None)
}

fn image(inner: &str) -> Read<Paint> {
    let (name, mode) = inner.split_once(' ').unwrap_or((inner, "cover"));
    let scale_mode = fit(mode.trim())?;
    Ok(Paint { kind: PaintKind::Image { image_ref: name.trim().into(), scale_mode, props: Default::default() }, ..Paint::solid(Color::WHITE) })
}

pub fn fit(name: &str) -> Read<ImageScaleMode> {
    Ok(match name {
        "cover" | "fill" => ImageScaleMode::Fill,
        "contain" | "fit" => ImageScaleMode::Fit,
        "crop" => ImageScaleMode::Crop,
        "tile" => ImageScaleMode::Tile,
        other => return Err(format!("\"{other}\" is not a way to fit a picture. Use cover, contain or tile")),
    })
}

/// Each paint as text. `variable` gives the variable that the paint at an index follows.
pub fn show_paints(list: &[Paint], names: &Names, variable: impl Fn(usize) -> Option<String>) -> Vec<(String, Paint)> {
    let one = |(i, p): (usize, &Paint)| {
        let bound = variable(i).and_then(|id| names.show(&id)).filter(|_| matches!(p.kind, PaintKind::Solid(_)));
        let mut text = match bound {
            Some(name) if p.opacity >= 0.9995 => name,
            Some(name) => format!("{name}/{}", show_number(p.opacity * 100.)),
            None => show_paint(p),
        };
        if !p.visible {
            text.push_str(" off");
        }
        (text, p.clone())
    };
    list.iter().enumerate().map(one).collect()
}

fn show_paint(p: &Paint) -> String {
    if let PaintKind::Image { image_ref, scale_mode, .. } = &p.kind {
        let mode = match scale_mode {
            ImageScaleMode::Fill => "",
            ImageScaleMode::Fit => " contain",
            ImageScaleMode::Crop => " crop",
            ImageScaleMode::Tile => " tile",
        };
        return format!("image({image_ref}{mode})");
    }
    let shown = look::show_paints(std::slice::from_ref(&Paint { visible: true, ..p.clone() }));
    if let Some(color) = shown.as_str() {
        return color.into();
    }
    let kind = shown["type"].as_str().unwrap_or("linear");
    let point = |key: &str| Vec2::new(shown[key][0].as_f64().unwrap_or_default() as f32, shown[key][1].as_f64().unwrap_or_default() as f32);
    let (from, to) = (point("from"), point("to"));
    // An angle, when it says the same as the two points.
    let angle = (to.y - from.y).atan2(to.x - from.x).to_degrees().round();
    let by_angle = look::paints(&json!({"type": kind, "angle": angle, "stops": shown["stops"]}), "fill").map(|p| look::show_paints(&p));
    let mut parts = vec![match by_angle {
        Ok(v) if v["from"] == shown["from"] && v["to"] == shown["to"] => show_number(angle),
        _ => format!("from {} {} to {} {}", show_number(from.x), show_number(from.y), show_number(to.x), show_number(to.y)),
    }];
    let stops = shown["stops"].as_array().map(Vec::as_slice).unwrap_or_default();
    for (i, stop) in stops.iter().enumerate() {
        let at = stop["at"].as_f64().unwrap_or_default() as f32;
        let even = i as f32 / (stops.len() as f32 - 1.).max(1.);
        let color = stop["color"].as_str().unwrap_or_default();
        parts.push(if (at - even).abs() < 0.0006 { color.into() } else { format!("{color} {}%", show_number(at * 100.)) });
    }
    format!("{kind}({})", parts.join(", "))
}

const SHADOWS: [(&str, &str); 4] = [
    ("sm", "0 1 2 #0000000F, 0 1 3 #0000001A"),
    ("md", "0 2 4 #0000000D, 0 4 12 #00000014"),
    ("lg", "0 4 8 #0000000D, 0 12 32 #0000001F"),
    ("xl", "0 8 16 #0000000F, 0 24 64 #00000029"),
];

/// `x y blur [spread] color`, several with commas, `inner` in front for one inside, or sm, md, lg and xl.
pub fn shadows(text: &str) -> Read<Vec<Effect>> {
    let text = SHADOWS.iter().find(|(n, _)| *n == text.trim()).map_or(text, |(_, s)| s);
    if text.trim() == "none" {
        return Ok(Vec::new());
    }
    let items = split(text, ',');
    if items.len() > 8 {
        return Err("a layer takes at most 8 shadows here".into());
    }
    let wrong = |t: &str| format!("\"{t}\" is not a shadow. Write x y blur color, like \"0 4 16 #00000020\", or sm, md, lg or xl");
    let one = |item: &str| {
        let words = split(item, ' ');
        let (inner, words) = if words.first() == Some(&"inner") { (true, &words[1..]) } else { (false, &words[..]) };
        let (last, numbers) = words.split_last().ok_or_else(|| wrong(item))?;
        let n = numbers.iter().map(|w| number(w)).collect::<Read<Vec<f32>>>().map_err(|_| wrong(item))?;
        let (offset, radius, spread) = match n[..] {
            [x, y, blur] => (Vec2::new(x, y), blur, 0.),
            [x, y, blur, spread] => (Vec2::new(x, y), blur, spread),
            _ => return Err(wrong(item)),
        };
        if !(0. ..=1000.).contains(&radius) || spread.abs() > 1000. || offset.x.abs() > 10_000. || offset.y.abs() > 10_000. {
            return Err(format!("the numbers of the shadow \"{item}\" are too large"));
        }
        let color = color(last)?;
        Ok(match inner {
            true => Effect::InnerShadow { color, offset, radius, spread, visible: true },
            false => Effect::DropShadow { color, offset, radius, spread, visible: true, show_behind: false },
        })
    };
    items.into_iter().map(one).collect()
}

pub fn show_shadows(effects: &[Effect]) -> String {
    let one = |e: &Effect| {
        let (inner, color, offset, radius, spread) = match e {
            Effect::DropShadow { color, offset, radius, spread, visible: true, .. } => ("", color, offset, radius, spread),
            Effect::InnerShadow { color, offset, radius, spread, visible: true } => ("inner ", color, offset, radius, spread),
            _ => return None,
        };
        let spread = if *spread == 0. { String::new() } else { format!(" {}", show_number(*spread)) };
        Some(format!("{inner}{} {} {}{spread} {}", show_number(offset.x), show_number(offset.y), show_number(*radius), show_color(color, 1.)))
    };
    let all: Vec<String> = effects.iter().filter_map(one).collect();
    let text = all.join(", ");
    match SHADOWS.iter().find(|(_, s)| *s == text) {
        Some((name, _)) => name.to_string(),
        None if text.is_empty() => "none".into(),
        None => text,
    }
}

/// A preset, or its seven numbers: light angle, light, refraction, depth, dispersion, frost, splay.
/// Two more may follow: adapt and the tint as `#RRGGBBAA`.
pub fn glass(text: &str) -> Read<Option<vds_doc::GlassEffect>> {
    if text == "none" {
        return Ok(None);
    }
    if let Some(p) = GLASS_PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(text)) {
        return Ok(Some(p.glass.clone()));
    }
    let wrong = || format!("\"{text}\" is not a glass. Use clear, frosted, thick, bubble, prism, subtle, pill, dark or none");
    let mut parts = split(text, ' ');
    let mut toned = None;
    if parts.len() == 9 {
        let tint = parts.pop().and_then(Color::from_hex).ok_or_else(wrong)?;
        let adapt = parts.pop().map(number).ok_or_else(wrong)??;
        toned = Some((adapt, tint));
    }
    let n = parts.into_iter().map(number).collect::<Read<Vec<f32>>>();
    let Ok([light_angle, light_intensity, refraction, depth, dispersion, frost, splay]) = n.map(|n| <[f32; 7]>::try_from(n).unwrap_or([f32::NAN; 7])) else {
        return Err(wrong());
    };
    if light_angle.is_nan() {
        return Err("glass takes a preset or seven numbers".into());
    }
    let mut glass = vds_doc::GlassEffect { light_angle, light_intensity, refraction, depth, dispersion, frost, splay, ..Default::default() };
    (glass.adapt, glass.tint) = toned.unwrap_or((0., glass.tint));
    Ok(Some(glass.clamped()))
}

pub fn show_glass(g: &vds_doc::GlassEffect) -> String {
    let numbers = |g: &vds_doc::GlassEffect| {
        let text = [g.light_angle, g.light_intensity, g.refraction, g.depth, g.dispersion, g.frost, g.splay].map(show_number).join(" ");
        if g.adapt > 0. || g.tint.a > 0. { format!("{text} {} {}", show_number(g.adapt), crate::tools::effects::hex(g.tint)) } else { text }
    };
    let text = numbers(g);
    GLASS_PRESETS.iter().find(|p| numbers(&p.glass) == text).map_or(text, |p| p.name.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(text: &str) -> String {
        let names = Names::default();
        let list: Vec<Paint> = paints(text, &names, &[]).unwrap().into_iter().map(|p| p.paint).collect();
        show_paints(&list, &names, |_| None).into_iter().map(|p| p.0).collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn paints_come_back_as_they_were() {
        for text in [
            "#FF0000",
            "#FF000080 off",
            "#FF0000, linear(90, #FFFFFF, #000000)",
            "linear(45, #FFFFFF, #FF0000 20%, #000000)",
            "radial(from 0.2 0.3 to 0.9 1, #FFFFFF, #000000)",
            "image(abc contain)",
        ] {
            assert_eq!(round(text), text);
        }
        assert_eq!(round("white/50"), "#FFFFFF80");
        assert_eq!(round("rgba(255, 0, 0, 0.5)"), "#FF000080");
        assert_eq!(round("linear(#fff, #000)"), "linear(90, #FFFFFF, #000000)");
        assert_eq!(round("none"), "");
    }

    #[test]
    fn wrong_values_say_what_is_right() {
        let names = Names::default();
        let fails = |t: &str| paints(t, &names, &[]).unwrap_err();
        assert!(fails("blu").contains("not a color"));
        assert!(fails("$ink").contains("<vars>"));
        assert!(fails("conic(#fff, #000)").contains("linear()"));
        assert!(fails("linear(90, #fff)").contains("2 to 64"));
        assert!(shadows("big").unwrap_err().contains("0 4 16"));
        assert!(glass("ice").unwrap_err().contains("frosted"));
        assert!(number("1e30").is_err() && number("NaN").is_err() && number("12px") == Ok(12.));
    }

    #[test]
    fn shadows_come_back() {
        for text in ["sm", "xl", "none", "0 4 16 #00000020", "inner 1 2 3 4 #FFFFFF, 0 0 8 #000000"] {
            assert_eq!(show_shadows(&shadows(text).unwrap()), text);
        }
        for p in &GLASS_PRESETS {
            assert_eq!(show_glass(&glass(&p.name.to_lowercase()).unwrap().unwrap()), p.name.to_lowercase());
        }
    }
}
