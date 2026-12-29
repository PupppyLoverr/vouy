//! Names of properties and values in plain words.

use serde_json::Value;
use vds_doc::{Color, Node, NodeKind};

const MAX_SHOWN: usize = 80;

/// What a layer is and what it is called.
pub fn title(n: &Node) -> String {
    let kind = match &n.kind {
        NodeKind::BooleanOp(_) => "Boolean",
        k => k.default_name(),
    };
    format!("{kind} \"{}\"", short(&n.name))
}

pub(super) fn lower(title: &str) -> String {
    let mut chars = title.chars();
    chars.next().map_or_else(String::new, |c| c.to_lowercase().chain(chars).collect())
}

fn short(text: &str) -> String {
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_SHOWN + 1).collect();
    if line.chars().count() > MAX_SHOWN { line.chars().take(MAX_SHOWN).chain("...".chars()).collect() } else { line }
}

/// A path like `kind/style/font_size` as `font size`.
pub(super) fn property(path: &str) -> String {
    let parts: Vec<&str> =
        path.split('/').filter(|p| !matches!(*p, "kind" | "style" | "frame" | "auto_layout" | "props" | "component" | "prototype")).collect();
    let last = match parts.last().copied().unwrap_or(path) {
        "content" => "text",
        "transform" => "place",
        "fills" => "fill",
        "tx" => "x",
        "ty" => "y",
        "blend" => "blend mode",
        "corner_radii" => "corner radius",
        "layout_child" => "sizing",
        "item_spacing" => "gap",
        "clips_content" => "clip content",
        "is_mask" => "mask",
        "parent" => "place in the layers",
        "order" => "order of the layers inside",
        "loop" => "place in the layers",
        "removed" => "removed or changed",
        "network" | "paths" => "shape",
        "reactions" => "interactions",
        "library_page" => "copies from libraries",
        other => other,
    };
    let before =
        parts.len().checked_sub(2).map(|i| parts[i]).filter(|p| matches!(*p, "stroke" | "values" | "bindings" | "modes" | "style_refs" | "tracks" | "clips"));
    let name = match before {
        Some("bindings") => format!("variable of {last}"),
        Some("style_refs") => format!("{last} style"),
        Some("values") => format!("value of {last}"),
        Some("modes") => format!("mode of {last}"),
        Some("tracks" | "clips") => format!("animation {last}"),
        Some("stroke") => format!("stroke {last}"),
        _ => last.to_string(),
    };
    short(&name.replace('_', " "))
}

fn number(v: f64) -> String {
    let text = format!("{:.2}", v);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

fn color(v: &Value) -> Option<String> {
    let c: Color = v.get("r").and_then(|_| serde_json::from_value(v.clone()).ok())?;
    let see = if c.a < 0.999 { format!(" at {}%", number(f64::from(c.a) * 100.)) } else { String::new() };
    Some(format!("#{}{see}", c.to_hex()))
}

fn paint(v: &Value) -> Option<String> {
    let kind = v.get("kind")?.as_object()?;
    let (name, inside) = kind.iter().next()?;
    let mut out = match name.as_str() {
        "Solid" => color(inside)?,
        other => spaced(other),
    };
    if let Some(o) = v.get("opacity").and_then(Value::as_f64).filter(|o| *o < 0.999) {
        out.push_str(&format!(" at {}%", number(o * 100.)));
    }
    if v.get("visible") == Some(&Value::Bool(false)) {
        out.push_str(" hidden");
    }
    Some(out)
}

/// `LinearGradient` as `linear gradient`.
fn spaced(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// A value for a sentence. `name` is the last part of its path.
pub(super) fn show(name: &str, v: &Value) -> String {
    match v {
        Value::Null => "none".into(),
        Value::Bool(b) => if *b { "on" } else { "off" }.into(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), number),
        // Variants of enums come without quotes, words of the user with them.
        Value::String(s) if matches!(name, "content" | "name" | "description" | "text" | "address" | "family") => format!("\"{}\"", short(s)),
        Value::String(s) => short(&if s.chars().all(|c| c.is_ascii_alphabetic()) { spaced(s) } else { s.clone() }),
        Value::Array(all) if all.is_empty() => "none".into(),
        Value::Array(all) => {
            let parts: Option<Vec<String>> = all
                .iter()
                .map(|v| match v {
                    Value::Number(_) => Some(show("", v)),
                    Value::String(_) => Some(show(name, v)),
                    v => paint(v),
                })
                .collect();
            match parts {
                Some(parts) if parts.len() > 1 && all.iter().all(Value::is_number) && parts.iter().all(|p| *p == parts[0]) => parts[0].clone(),
                Some(parts) => short(&parts.join(if all.iter().all(Value::is_number) { " " } else { ", " })),
                None if all.len() == 1 => "1 entry".into(),
                None => format!("{} entries", all.len()),
            }
        }
        Value::Object(fields) => {
            if let Some(c) = color(v).or_else(|| paint(v)) {
                return c;
            }
            let get = |k: &str| fields.get(k).and_then(Value::as_f64).map(number);
            if let (Some(x), Some(y)) = (get("tx").or(get("x")), get("ty").or(get("y"))) {
                return format!("{x}, {y}");
            }
            match fields.iter().next() {
                Some((kind, inside)) if fields.len() == 1 => match show("", inside) {
                    text if !inside.is_object() && !inside.is_array() || inside.get("r").is_some() => text,
                    _ => spaced(kind),
                },
                _ => "set".into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_read_like_words() {
        assert_eq!(show("opacity", &json!(0.5)), "0.5");
        assert_eq!(show("content", &json!("Hi\nyou")), "\"Hi you\"");
        assert_eq!(show("blend", &json!("ColorBurn")), "color burn");
        assert_eq!(show("fills", &serde_json::to_value([vds_doc::Paint::solid(Color::rgb(255, 0, 0))]).unwrap()), "#FF0000");
        assert_eq!(show("corner_radii", &json!([4., 4., 4., 4.])), "4");
        assert_eq!(show("x", &json!({"Number": 4.0})), "4");
        assert_eq!(property("kind/Text/style/font_size"), "font size");
        assert_eq!(property("stroke/weight"), "stroke weight");
    }
}
