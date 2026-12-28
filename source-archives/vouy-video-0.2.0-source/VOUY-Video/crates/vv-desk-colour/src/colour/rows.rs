//! Rows made from the registry: whatever kind of setting an effect has, it gets a control that fits.

use gpui::{AnyElement, App, IntoElement, SharedString, div, prelude::*, px};
use vv_core::registry::{ParamDef, ParamKind};
use vv_core::{Id, ParamMap, Value};

use super::grade;
use crate::asks;
use crate::theme::Sizes;
use crate::ui::{Item, Phase, color_field, h, item, number, property_row, select, toggle};

/// What a clip shows for one setting.
pub struct Shown {
    pub value: Value,
    /// It has keyframes, and whether one is at this frame.
    pub keyed: Option<bool>,
    /// Other selected clips have another value.
    pub mixed: bool,
    /// The clip and the path of the setting, once the effect is there.
    pub spot: Option<(Id, String)>,
}

/// The rows for some settings of an effect, each `high`.
pub fn of(kind: &'static str, params: &[&'static ParamDef], read: &dyn Fn(&str) -> Shown, high: f32, cx: &App) -> Vec<AnyElement> {
    params.iter().filter_map(|p| setting(kind, p, read(p.key), high, cx)).collect()
}

fn id(kind: &str, key: &str, part: &str) -> SharedString {
    format!("{kind}.{key}.{part}").into()
}

/// The word of the window for a setting (9.3).
pub fn label(kind: &str, p: &ParamDef) -> &'static str {
    match (kind, p.key) {
        ("color", "temperature") => "Warmth",
        ("qualifier", "target") => "Colour",
        ("qualifier", "show_mask") => "Show only what is picked",
        ("qualifier", "invert") => "Everything else instead",
        ("denoise", "chroma") => "In the colours",
        ("denoise", "luma") => "In the brightness",
        ("film_grain", "color") => "Coloured",
        _ => p.name.trim_end_matches(" range"),
    }
}

/// One pixel of a drag, or one arrow.
fn step(min: f64, max: f64) -> f64 {
    match max - min {
        r if r <= 2.1 => 0.01,
        r if r <= 20. => 0.02,
        _ => 1.,
    }
}

/// One setting. `None` for those that people cannot type, such as the data of a match.
fn setting(kind: &'static str, p: &'static ParamDef, now: Shown, high: f32, cx: &App) -> Option<AnyElement> {
    let key = p.key;
    let default = p.default_value();
    let changed = now.keyed.is_some() || !grade::same(&now.value, &default);
    let wide = px(if Sizes::get(cx).small { 60. } else { 68. });
    let control = match &p.kind {
        ParamKind::Number { min, max, unit, .. } => {
            // Room for the unit beside a long value.
            let unit = if matches!(*unit, "%" | "EV") { "" } else { *unit };
            number(id(kind, key, "number"), now.value.num())
                .range(*min, *max)
                .step(step(*min, *max))
                .decimals(grade::decimals(*min, *max))
                .default(default.num())
                .unit(unit)
                .mixed(now.mixed)
                .width(wide)
                .on_change(move |v, phase, _, cx| grade::change(kind, key, Value::Num(v), phase, cx))
                .into_any_element()
        }
        ParamKind::Bool { .. } => h()
            .pr(px(6.))
            .child(
                toggle(id(kind, key, "toggle"), now.value.bool())
                    .label(label(kind, p))
                    .on_change(move |on, _, cx| grade::change(kind, key, Value::Bool(on), Phase::Done, cx)),
            )
            .into_any_element(),
        ParamKind::Color { .. } => color_field(id(kind, key, "colour"), now.value.color(), move |c, phase, _, cx| {
            grade::change(kind, key, Value::Vec(c.iter().map(|v| f64::from(*v)).collect()), phase, cx)
        })
        .solid()
        .into_any_element(),
        ParamKind::Choice { options, .. } => {
            let on = options.iter().position(|o| *o == now.value.text());
            let names = options.iter().map(|o| sentence(o).into()).collect();
            let options = options.to_vec();
            select(id(kind, key, "choice"), names, on, move |i, _, cx| grade::change(kind, key, Value::Text(options[i].into()), Phase::Done, cx))
                .mixed(now.mixed)
                .into_any_element()
        }
        ParamKind::Point { min, max, .. } => {
            let at = now.value.point();
            let field = |i: usize, name: &'static str| {
                number(id(kind, key, name), at[i])
                    .range(*min, *max)
                    .step(step(*min, *max))
                    .decimals(grade::decimals(*min, *max))
                    .default(default.point()[i])
                    .mixed(now.mixed)
                    .width(px(52.))
                    .on_change(move |v, phase, _, cx| {
                        let mut to = at;
                        to[i] = v;
                        grade::change(kind, key, Value::Vec(to.to_vec()), phase, cx)
                    })
            };
            h().child(field(0, "X")).child(field(1, "Y")).into_any_element()
        }
        ParamKind::Text { .. } | ParamKind::Curve | ParamKind::File { .. } | ParamKind::Track => return None,
    };
    let row = property_row(id(kind, key, "row"), label(kind, p)).value(control).menu(keyframes(now.spot.clone(), now.keyed));
    let row = match (now.keyed, now.spot) {
        (Some(here), Some(spot)) => row.keyframe(here).on_keyframe(move |_, cx| asks::keyframes::toggle_here(Some(spot.clone()), cx)),
        _ => row,
    };
    let row = if changed { row.on_reset(move |_, cx| grade::change(kind, key, default.clone(), Phase::Done, cx)) } else { row };
    Some(lane(high, row))
}

/// A row that is as high as the tool has room for.
pub fn lane(high: f32, row: impl IntoElement) -> AnyElement {
    div().w_full().flex_none().h(px(high)).flex().items_center().child(row).into_any_element()
}

/// The menu row for a keyframe at the playhead.
pub fn keyframes(spot: Option<(Id, String)>, keyed: Option<bool>) -> Vec<Item> {
    let name = if keyed == Some(true) { "Remove this keyframe" } else { "Add a keyframe here" };
    let why = spot.is_none().then(|| "Change the value first".into());
    let add = item(name, move |_, cx| {
        if let Some(s) = spot.clone() {
            asks::keyframes::toggle_here(Some(s), cx)
        }
    });
    vec![add.off(why).into()]
}

/// "both_ways" as "Both ways".
fn sentence(s: &str) -> String {
    let s = s.replace('_', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Reads a setting of the shown clip at the playhead, and whether the others agree. `at` is the shown clip and its effect.
pub fn reader<'a>(kind: &'static str, params: Vec<Option<&'a ParamMap>>, frame: f64, fps: f64, at: Option<(Id, Id)>) -> impl Fn(&str) -> Shown + 'a {
    move |key| {
        let def = vv_core::registry::effect(kind).expect("the registry has this effect");
        let none = ParamMap::new();
        let value_of = |m: Option<&ParamMap>| def.value(m.unwrap_or(&none), key, frame, fps);
        let first = params.first().copied().flatten();
        let value = value_of(first);
        let keys = first.and_then(|m| m.get(key)).map(|p| &p.keys).filter(|k| !k.is_empty());
        Shown {
            keyed: keys.map(|k| k.iter().any(|k| k.t == frame as i64)),
            mixed: params.iter().skip(1).any(|m| !grade::same(&value_of(*m), &value)),
            value,
            spot: at.map(|(clip, effect)| (clip, format!("fx.{effect}.{key}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_read_like_words() {
        assert_eq!(sentence("cmyk"), "Cmyk");
        assert_eq!(sentence("both_ways"), "Both ways");
    }

    #[test]
    fn a_missing_effect_shows_its_defaults() {
        let read = reader("color", vec![None], 0., 24., None);
        assert_eq!(read("exposure").value, Value::Num(0.));
        let map: ParamMap = [("exposure".to_string(), vv_core::Param::from(Value::Num(1.)))].into();
        let read = reader("color", vec![Some(&map), None], 0., 24., None);
        assert!(read("exposure").mixed && !read("contrast").mixed);
    }

    #[test]
    fn a_fine_step_is_seen_in_every_number() {
        for kind in grade::ORDER.iter().filter_map(|k| vv_core::registry::effect(k)) {
            for p in &kind.params {
                if let ParamKind::Number { min, max, .. } = p.kind {
                    let shown = 10_f64.powi(-(grade::decimals(min, max) as i32));
                    assert!(step(min, max) / 10. >= shown - 1e-9, "{} of {}: Ctrl moves it by less than it shows", p.name, kind.name);
                }
            }
        }
    }
}
