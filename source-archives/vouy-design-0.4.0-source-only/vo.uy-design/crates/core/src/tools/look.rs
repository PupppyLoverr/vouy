//! Colours, gradients, shadows and texts as they appear in tool arguments and results.

use serde_json::{Map, Value, json};
use vds_doc::{Color, Effect, GradientStop, LineHeight, Paint, PaintKind, Vec2};

use super::ToolError;
use crate::ops::{GRADIENT_PRESETS, GradientPreset};

/// Three decimals are enough to read, and whole numbers stay whole.
pub fn number(v: f32) -> Value {
    let v = (f64::from(v) * 1000.).round() / 1000.;
    if v.fract() == 0. && v.abs() < 1e15 { json!(v as i64) } else { json!(v) }
}

fn float(v: &Value) -> f32 {
    v.as_f64().unwrap_or_default() as f32
}

pub fn color_schema() -> Value {
    json!({"type": "string", "maxLength": 9, "description": "#RGB, #RRGGBB or #RRGGBBAA"})
}

pub fn paint_schema(what: &str) -> Value {
    let point = json!({"type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "number", "minimum": -10, "maximum": 10}});
    let gradient = json!({
        "type": "object", "additionalProperties": false, "required": ["type", "stops"],
        "properties": {
            "type": {"type": "string", "enum": ["linear", "radial", "angular", "diamond"]},
            "angle": {"type": "number", "minimum": -360, "maximum": 360, "description": "Direction in degrees: 0 is left to right, 90 is top to bottom"},
            "from": point, "to": point,
            "stops": {"type": "array", "minItems": 2, "maxItems": 64, "items": {
                "type": "object", "additionalProperties": false, "required": ["at", "color"],
                "properties": {"at": {"type": "number", "minimum": 0, "maximum": 1}, "color": color_schema()}
            }}
        }
    });
    let one = |name: &str| json!({"type": "string", "maxLength": 20, "description": name});
    let presets: Vec<&str> = GRADIENT_PRESETS.iter().map(|p| p.name).collect();
    let presets = presets.join(", ");
    json!({
        "description": format!("{what}: a color like \"#1E90FF\" or \"#1E90FF80\", \"none\", a gradient, the name of a ready gradient ({presets}), or a list of these from back to front. \
            A gradient runs along angle, or from one point to another, where [0,0] is the top left of the layer and [1,1] the bottom right."),
        "anyOf": [one("Color, none or a ready gradient"), gradient, {"type": "array", "maxItems": 8, "items": {"anyOf": [one("Color"), gradient]}}]
    })
}

pub fn shadow_schema() -> Value {
    let one = json!({
        "type": "object", "additionalProperties": false, "required": ["color"],
        "properties": {
            "x": {"type": "number", "minimum": -10000, "maximum": 10000}, "y": {"type": "number", "minimum": -10000, "maximum": 10000},
            "blur": {"type": "number", "minimum": 0, "maximum": 1000}, "spread": {"type": "number", "minimum": -1000, "maximum": 1000},
            "color": color_schema(), "inner": {"type": "boolean"}
        }
    });
    json!({
        "description": "A shadow, a list of shadows, or \"none\"",
        "anyOf": [{"type": "string", "enum": ["none"]}, one, {"type": "array", "maxItems": 8, "items": one}]
    })
}

pub fn color(text: &str, at: &str) -> Result<Color, ToolError> {
    text.strip_prefix('#')
        .filter(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(Color::from_hex)
        .ok_or_else(|| ToolError(format!("\"{at}\" is \"{text}\", which is not a color. Write it like #1E90FF.")))
}

/// Reads a fill or a stroke that has the shape of [`paint_schema`].
pub fn paints(value: &Value, at: &str) -> Result<Vec<Paint>, ToolError> {
    match value {
        Value::String(s) if s == "none" => Ok(Vec::new()),
        Value::Array(items) => items.iter().enumerate().map(|(i, v)| paint(v, &format!("{at}[{i}]"))).collect(),
        Value::String(s) if GradientPreset::find(s).is_some() => Ok(GradientPreset::find(s).map(GradientPreset::paints).unwrap_or_default()),
        one => Ok(vec![paint(one, at)?]),
    }
}

fn paint(value: &Value, at: &str) -> Result<Paint, ToolError> {
    if let Value::String(text) = value {
        return Ok(Paint::solid(color(text, at)?));
    }
    let mut stops = Vec::new();
    for (i, stop) in value["stops"].as_array().into_iter().flatten().enumerate() {
        let color = color(stop["color"].as_str().unwrap_or_default(), &format!("{at}.stops[{i}].color"))?;
        stops.push(GradientStop { pos: float(&stop["at"]), color });
    }
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let point = |key: &str| value[key].as_array().map(|p| Vec2::new(float(&p[0]), float(&p[1])));
    let linear = value["type"] == "linear";
    let (from, to) = match (point("from"), point("to"), value.get("angle")) {
        (Some(from), Some(to), None) if from != to => (from, to),
        (None, None, angle) => {
            let (sin, cos) = angle.map_or(if linear { 90. } else { 0. }, float).to_radians().sin_cos();
            // Far enough for the first and the last colour to reach the corners.
            let reach = if linear { (sin.abs() + cos.abs()) / 2. } else { 0.5 };
            let from = if linear { Vec2::new(0.5 - cos * reach, 0.5 - sin * reach) } else { Vec2::new(0.5, 0.5) };
            (from, Vec2::new(0.5 + cos * reach, 0.5 + sin * reach))
        }
        _ => return Err(ToolError(format!("\"{at}\" needs either an angle, or two different points in from and to."))),
    };
    let handles = [from, to, Vec2::new(from.x - (to.y - from.y), from.y + (to.x - from.x))];
    let kind = match value["type"].as_str() {
        Some("linear") => PaintKind::LinearGradient { handles, stops },
        Some("radial") => PaintKind::RadialGradient { handles, stops },
        Some("angular") => PaintKind::AngularGradient { handles, stops },
        _ => PaintKind::DiamondGradient { handles, stops },
    };
    Ok(Paint { kind, ..Paint::solid(Color::BLACK) })
}

pub fn hex(c: &Color, opacity: f32) -> String {
    let alpha = ((c.a * opacity).clamp(0., 1.) * 255.).round() as u8;
    if alpha == 255 { format!("#{}", c.to_hex()) } else { format!("#{}{alpha:02X}", c.to_hex()) }
}

/// The visible paints in the form that [`paints`] reads. Images are shown but cannot be read back.
pub fn show_paints(paints: &[Paint]) -> Value {
    let mut shown: Vec<Value> = paints.iter().filter(|p| p.visible).map(show_paint).collect();
    match shown.len() {
        0 => json!("none"),
        1 => shown.remove(0),
        _ => Value::Array(shown),
    }
}

fn show_paint(p: &Paint) -> Value {
    let (name, handles, stops) = match &p.kind {
        PaintKind::Solid(c) => return json!(hex(c, p.opacity)),
        PaintKind::Image { image_ref, scale_mode, .. } => return json!({"type": "image", "image": image_ref, "mode": scale_mode}),
        PaintKind::LinearGradient { handles, stops } => ("linear", handles, stops),
        PaintKind::RadialGradient { handles, stops } => ("radial", handles, stops),
        PaintKind::AngularGradient { handles, stops } => ("angular", handles, stops),
        PaintKind::DiamondGradient { handles, stops } => ("diamond", handles, stops),
    };
    let point = |p: Vec2| [number(p.x), number(p.y)];
    let stops: Vec<Value> = stops.iter().map(|s| json!({"at": number(s.pos), "color": hex(&s.color, p.opacity)})).collect();
    json!({"type": name, "from": point(handles[0]), "to": point(handles[1]), "stops": stops})
}

pub fn shadows(value: &Value, at: &str) -> Result<Vec<Effect>, ToolError> {
    match value {
        Value::Array(items) => items.iter().enumerate().map(|(i, v)| shadow(v, &format!("{at}[{i}]"))).collect(),
        Value::Object(_) => Ok(vec![shadow(value, at)?]),
        _ => Ok(Vec::new()),
    }
}

fn shadow(v: &Value, at: &str) -> Result<Effect, ToolError> {
    let color = color(v["color"].as_str().unwrap_or_default(), &format!("{at}.color"))?;
    let (offset, radius, spread) = (Vec2::new(float(&v["x"]), float(&v["y"])), float(&v["blur"]), float(&v["spread"]));
    Ok(match v["inner"] == true {
        true => Effect::InnerShadow { color, offset, radius, spread, visible: true },
        false => Effect::DropShadow { color, offset, radius, spread, visible: true, show_behind: false },
    })
}

pub fn is_shadow(e: &Effect) -> bool {
    matches!(e, Effect::DropShadow { .. } | Effect::InnerShadow { .. })
}

/// Adds `shadow`, glass, blurs and the number of other effects.
pub fn show_effects(effects: &[Effect], out: &mut Map<String, Value>) {
    let mut shadows = Vec::new();
    let mut others = 0;
    for e in effects.iter().filter(|e| e.visible()) {
        match e {
            Effect::DropShadow { color, offset, radius, spread, .. } | Effect::InnerShadow { color, offset, radius, spread, .. } => shadows.push(json!({
                "x": number(offset.x), "y": number(offset.y), "blur": number(*radius), "spread": number(*spread),
                "color": hex(color, 1.), "inner": matches!(e, Effect::InnerShadow { .. })
            })),
            e if super::effects::show(e, out) => {}
            _ => others += 1,
        }
    }
    if !shadows.is_empty() {
        out.insert("shadow".into(), Value::Array(shadows));
    }
    if others > 0 {
        out.insert("other_effects".into(), json!(others));
    }
}

pub fn line_height(value: &Value) -> Result<LineHeight, ToolError> {
    let bad = || ToolError("\"line_height\" must be a number of pixels, a text like \"150%\", or \"auto\".".into());
    match value.as_str() {
        None => Ok(LineHeight::Pixels(float(value))),
        Some("auto") => Ok(LineHeight::Auto),
        Some(text) => {
            let percent: f32 = text.strip_suffix('%').and_then(|n| n.trim().parse().ok()).ok_or_else(bad)?;
            if (1. ..=1000.).contains(&percent) { Ok(LineHeight::Percent(percent)) } else { Err(bad()) }
        }
    }
}

pub fn show_line_height(v: LineHeight) -> Value {
    match v {
        LineHeight::Auto => json!("auto"),
        LineHeight::Pixels(px) => number(px),
        LineHeight::Percent(p) => json!(format!("{}%", number(p))),
    }
}

#[cfg(test)]
mod tests {
    use super::super::schema::check;
    use super::*;

    #[test]
    fn colors_are_strict() {
        assert_eq!(color("#1e90ff", "fill").unwrap(), Color::rgb(0x1E, 0x90, 0xFF));
        assert_eq!(hex(&color("#1E90FF80", "fill").unwrap(), 1.), "#1E90FF80");
        for bad in ["1E90FF", "#12", "#GGGGGG", "#+1+1+1", "red", "", "##123", "#é1"] {
            let e = color(bad, "fill").unwrap_err().to_string();
            assert!(e.contains("\"fill\""), "{e}");
        }
    }

    #[test]
    fn what_is_shown_can_be_read_back() {
        let schema = paint_schema("Fill");
        for value in [
            json!("#FF0000"),
            json!("none"),
            json!(["#FF0000", "#00FF0080"]),
            json!({"type": "linear", "angle": 45, "stops": [{"at": 1, "color": "#000"}, {"at": 0, "color": "#FFFFFF00"}]}),
            json!({"type": "radial", "from": [0.25, 0.25], "to": [1, 0.25], "stops": [{"at": 0, "color": "#000"}, {"at": 1, "color": "#FFF"}]}),
        ] {
            check(&value, &schema, "fill").unwrap();
            let once = show_paints(&paints(&value, "fill").unwrap());
            check(&once, &schema, "fill").unwrap();
            assert_eq!(show_paints(&paints(&once, "fill").unwrap()), once);
        }
        let shadow = json!([{"x": 1, "y": 2, "blur": 3, "spread": 4, "color": "#00000040", "inner": true}]);
        check(&shadow, &shadow_schema(), "shadow").unwrap();
        let mut out = Map::new();
        show_effects(&shadows(&shadow, "shadow").unwrap(), &mut out);
        assert_eq!(out["shadow"], shadow);
    }

    #[test]
    fn gradients_reach_the_edges() {
        let stops = json!([{"at": 0, "color": "#000"}, {"at": 1, "color": "#FFF"}]);
        let ends = |angle: Value| {
            let shown = show_paints(&paints(&json!({"type": "linear", "angle": angle, "stops": stops}), "fill").unwrap());
            (shown["from"].clone(), shown["to"].clone())
        };
        assert_eq!(ends(json!(0)), (json!([0, 0.5]), json!([1, 0.5])));
        assert_eq!(ends(json!(90)), (json!([0.5, 0]), json!([0.5, 1])));
        assert_eq!(ends(json!(45)), (json!([0, 0]), json!([1, 1])));
        assert!(paints(&json!({"type": "linear", "from": [0, 0], "stops": stops}), "fill").is_err());
        assert!(paints(&json!({"type": "linear", "from": [0, 0], "to": [0, 0], "stops": stops}), "fill").is_err());
    }

    #[test]
    fn line_heights() {
        assert_eq!(line_height(&json!("150%")).unwrap(), LineHeight::Percent(150.));
        assert_eq!(line_height(&json!(20)).unwrap(), LineHeight::Pixels(20.));
        assert_eq!(line_height(&json!("auto")).unwrap(), LineHeight::Auto);
        for bad in ["%", "0%", "NaN%", "big"] {
            assert!(line_height(&json!(bad)).is_err());
        }
    }
}
