//! Glass and blurs as they appear in tool arguments and results.

use serde_json::{Map, Value, json};
use vds_doc::{Color, Effect, GlassEffect, MAX_BLUR, ProgressiveBlur, Vec2};

use super::look::{color, number};
use super::operation::range;
use crate::ops::GLASS_PRESETS;

/// The fields of glass: name, largest value, what it does.
const GLASS: [(&str, f64, &str); 8] = [
    ("light_angle", 360., "Degrees the light comes from: 0 is right, 90 below, 225 the upper left"),
    ("light", 1., "Strength of the light on the rim"),
    ("refraction", 1., "How strongly the rim bends what is behind"),
    ("depth", 1000., "Width of the bent rim"),
    ("dispersion", 1., "How far the colors come apart"),
    ("frost", 1000., "Blur of what is behind"),
    ("splay", 1., "How far the light spreads from the rim"),
    ("adapt", 1., "Keeps what is behind light enough for dark text, or with a dark tint dark enough for light text"),
];

fn slots(g: &mut GlassEffect) -> [&mut f32; 8] {
    [&mut g.light_angle, &mut g.light_intensity, &mut g.refraction, &mut g.depth, &mut g.dispersion, &mut g.frost, &mut g.splay, &mut g.adapt]
}

pub fn glass_schema() -> Value {
    let mut names: Vec<&str> = GLASS_PRESETS.iter().map(|p| p.name).collect();
    names.push("none");
    let mut fields: Map<String, Value> = GLASS.iter().map(|(name, max, what)| (name.to_string(), range(0., *max, what))).collect();
    fields.insert("tint".into(), json!({"type": "string", "description": "Color of the glass like #0A0A0F59, the last two digits its strength"}));
    fields.insert("preset".into(), json!({"type": "string", "enum": &names[..names.len() - 1], "description": "Values to start from"}));
    json!({
        "description": "Bends and blurs what is behind the layer: a preset, \"none\", or single values. The fill is painted on top, so use one that is mostly transparent",
        "anyOf": [{"type": "string", "enum": names}, {"type": "object", "additionalProperties": false, "properties": fields}]
    })
}

pub fn blur_schema(what: &str) -> Value {
    let radius = |text: &str| range(0., f64::from(MAX_BLUR), text);
    let point = json!({"type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "number", "minimum": -10, "maximum": 10}});
    json!({
        "description": format!("{what}. 0 takes it away. An object makes a blur that grows from start_radius at from to radius at to, where [0,0] is the top left of the layer and [1,1] the bottom right"),
        "anyOf": [radius("Radius"), {"type": "object", "additionalProperties": false, "required": ["radius"], "properties": {
            "radius": radius("Radius at the end"), "start_radius": radius("Radius at the start, 0 if left out"), "from": point, "to": point
        }}]
    })
}

pub type Blur = (f32, Option<ProgressiveBlur>);

fn float(v: &Value) -> f32 {
    v.as_f64().unwrap_or_default() as f32
}

/// Values that are left out stay as they are on the layer.
pub fn glass(value: &Value, now: Option<&GlassEffect>) -> Option<GlassEffect> {
    let preset = |name: &Value| GLASS_PRESETS.iter().find(|p| *name == p.name).map(|p| p.glass.clone());
    if value.is_string() {
        return preset(value);
    }
    let mut out = preset(&value["preset"]).or(now.cloned()).unwrap_or_default();
    out.visible = true;
    for (slot, (name, ..)) in slots(&mut out).into_iter().zip(GLASS) {
        if let Some(v) = value[name].as_f64() {
            *slot = v as f32;
        }
    }
    if let Some(c) = value["tint"].as_str().and_then(|t| color(t, "tint").ok()) {
        out.tint = c;
    }
    Some(out)
}

pub fn blur(value: &Value) -> Blur {
    if value.is_number() {
        return (float(value), None);
    }
    let point = |key: &str, default: Vec2| value[key].as_array().map_or(default, |p| Vec2::new(float(&p[0]), float(&p[1])));
    let down = ProgressiveBlur::DOWN;
    let progressive = ProgressiveBlur { start: point("from", down.start), end: point("to", down.end), start_radius: float(&value["start_radius"]) };
    (float(&value["radius"]), Some(progressive))
}

pub fn show_glass(g: &GlassEffect) -> Value {
    let mut g = g.clone();
    let tint = hex(g.tint);
    let mut out: Map<String, Value> = slots(&mut g).into_iter().zip(GLASS).map(|(v, (name, ..))| (name.to_string(), number(*v))).collect();
    out.insert("tint".into(), tint.into());
    out.into()
}

pub fn hex(c: Color) -> String {
    format!("#{}{:02X}", c.to_hex(), (c.a.clamp(0., 1.) * 255.).round() as u8)
}

fn show_blur(radius: f32, progressive: &Option<ProgressiveBlur>) -> Value {
    let point = |p: Vec2| [number(p.x), number(p.y)];
    match progressive {
        None => number(radius),
        Some(p) => json!({"radius": number(radius), "start_radius": number(p.start_radius), "from": point(p.start), "to": point(p.end)}),
    }
}

/// Adds glass and blurs in the form that they are read, and says whether `e` is one of them.
pub fn show(e: &Effect, out: &mut Map<String, Value>) -> bool {
    let (key, value) = match e {
        Effect::Glass(g) => ("glass", show_glass(g)),
        Effect::LayerBlur { radius, progressive, .. } => ("blur", show_blur(*radius, progressive)),
        Effect::BackgroundBlur { radius, progressive, .. } => ("background_blur", show_blur(*radius, progressive)),
        _ => return false,
    };
    out.insert(key.into(), value);
    true
}
