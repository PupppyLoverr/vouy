//! Controls for one setting of a clip, made from its definition. The keyframe, node and layer panels share them.

use gpui::{AnyElement, App, ElementId, IntoElement, SharedString, div, prelude::*, px};
use vv_core::registry::{ParamDef, ParamKind};
use vv_core::{Clip, Command, Id, Value};

use super::keys::{keys_of, name_of, stored, value_at};
use super::work::work;
use crate::forms;
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, NumberField, Phase, button, color_field, curve_editor, h, number, select, slider, toggle};

/// The words of a fixed choice: "slide_left" becomes "Slide left".
pub fn words(key: &str) -> SharedString {
    let s = key.replace('_', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default().into()
}

/// Colours are stored as four numbers once they are changed here, because written ones cannot blend between keyframes.
pub fn blendable(def: &ParamDef, v: Value) -> Value {
    match (&def.kind, &v) {
        (ParamKind::Color { .. }, Value::Text(_)) => Value::from(v.color().map(|x| x as f64)),
        _ => v,
    }
}

/// The clip with this id and the frame of the playhead in it: one that is worked on, also inside a title, or any other
/// clip of the open film.
pub fn find<R>(clip: Id, cx: &App, f: impl FnOnce(&Clip, i64, f64) -> R) -> Option<R> {
    let state = app(cx);
    let s = state.read(cx);
    let (w, at, fps) = (work(cx), s.playhead(), s.sequence().settings.rate.fps());
    let c = w.find(clip).or_else(|| s.sequence().find_clip(clip).map(|f| f.1))?;
    Some(f(c, at - c.start, fps))
}

/// Which value a control changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// The one at the playhead. An animated setting gets a keyframe there.
    Playhead,
    /// The one a keyframe holds, at its frame in the clip.
    Key(i64),
}

fn command(c: &Clip, path: &str, value: Value, at: At, here: i64) -> Command {
    let frame = match at {
        At::Key(t) => t,
        At::Playhead if keys_of(c, path).is_empty() => return Command::SetParam { clip: c.id, path: path.into(), value },
        At::Playhead => here.clamp(0, c.duration),
    };
    Command::SetKey { clip: c.id, path: path.into(), frame, value, ease: None }
}

/// Changes a setting while it is dragged or typed, as one step.
pub fn change_at(clip: Id, path: &str, def: &'static ParamDef, value: Value, at: At, phase: Phase, cx: &mut App) {
    let list = find(clip, cx, |c, here, _| {
        // Keys that still hold a written colour are made to blend with the new one.
        let old = keys_of(c, path).iter().filter(|k| matches!(k.v, Value::Text(_)) && matches!(def.kind, ParamKind::Color { .. }));
        let mut list: Vec<Command> =
            old.map(|k| Command::SetKey { clip, path: path.into(), frame: k.t, value: blendable(def, k.v.clone()), ease: Some(k.ease) }).collect();
        list.push(command(c, path, blendable(def, value), at, here));
        (format!("Change {}", name_of(c, path).to_lowercase()), list)
    });
    let Some((label, list)) = list else { return };
    app(cx).update(cx, |s, cx| s.slide(&label, list, phase, cx).ok());
}

pub fn change(clip: Id, path: &str, def: &'static ParamDef, value: Value, phase: Phase, cx: &mut App) {
    change_at(clip, path, def, value, At::Playhead, phase, cx);
}

/// Puts a setting back to its default. Keyframes go as well.
pub fn reset(clip: Id, path: &str, def: &'static ParamDef, cx: &mut App) {
    let c = Command::SetParam { clip, path: path.into(), value: def.default_value() };
    app(cx).update(cx, |s, cx| _ = s.edit_all(&format!("Reset {}", def.name.to_lowercase()), vec![c], cx));
}

/// The value of a setting at the playhead.
pub fn now(clip: Id, path: &str, cx: &App) -> Value {
    find(clip, cx, |c, at, fps| value_at(c, path, at as f64, fps)).unwrap_or(Value::Num(0.))
}

/// Whether a setting was changed or animated.
pub fn touched(clip: Id, path: &str, def: &ParamDef, cx: &App) -> bool {
    find(clip, cx, |c, _, _| stored(c, path).is_some_and(|p| p.animated() || p.value != def.default_value())).unwrap_or(false)
}

/// How the numbers of a setting are written: what they are multiplied with, their unit and their step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    pub factor: f64,
    pub unit: &'static str,
    pub step: f64,
    pub decimals: usize,
    pub min: f64,
    pub max: f64,
}

pub fn measure(def: &ParamDef, fps: f64) -> Measure {
    let (min, max, unit, point) = match &def.kind {
        ParamKind::Number { min, max, unit, .. } => (*min, *max, *unit, false),
        ParamKind::Point { min, max, .. } => (*min, *max, if def.key == "scale" { "%" } else { "" }, true),
        _ => (0., 1., "", false),
    };
    let share = if point { max <= 2. } else { unit.is_empty() && max - min <= 2. && max <= 1. };
    let (factor, unit) = match unit {
        _ if share => (100., "%"),
        "f" => (1. / fps.max(1.), "s"),
        u => (1., u),
    };
    let (min, max) = (min * factor, max * factor);
    let (step, decimals) = match max - min {
        s if s <= 2. => (0.01, 2),
        s if s <= 20. || unit == "s" => (0.05, 2),
        s if s <= 400. || unit == "\u{b0}" || unit == "%" => (0.5, 1),
        _ => (1., 1),
    };
    Measure { factor, unit, step, decimals, min, max }
}

/// The numbers of a setting as small fields side by side: "50, \u{2212}210". Settings that are not numbers get what
/// changes them. With `off` nothing can be changed, and it says why.
pub fn numbers(clip: Id, path: &str, def: &'static ParamDef, v: &Value, at: At, off: crate::ui::Why, cx: &App) -> AnyElement {
    let fps = app(cx).read(cx).sequence().settings.rate.fps();
    let m = measure(def, fps);
    let p: SharedString = path.to_string().into();
    let id = |part: &'static str| ElementId::from(SharedString::from(format!("{clip}/{path}/{part}/{}", at == At::Playhead)));
    let one = |part: &'static str, now: f64, first: f64, make: std::rc::Rc<dyn Fn(f64) -> Value>| -> NumberField {
        let p = p.clone();
        number(id(part), now * m.factor)
            .range(m.min, m.max)
            .step(m.step)
            .decimals(m.decimals)
            .unit(m.unit)
            .default(first * m.factor)
            .off(off.clone())
            .on_change(move |v, phase, _, cx| change_at(clip, &p, def, make(v / m.factor), at, phase, cx))
    };
    match &def.kind {
        ParamKind::Number { default, .. } => one("n", v.num(), *default, std::rc::Rc::new(Value::Num)).into_any_element(),
        ParamKind::Point { default, .. } => {
            let now = v.point();
            // Equal numbers of a size stay equal.
            if def.key == "scale" && now[0] == now[1] {
                return one("xy", now[0], default[0], std::rc::Rc::new(|v| [v, v].into())).into_any_element();
            }
            let x = one("x", now[0], default[0], std::rc::Rc::new(move |v| [v, now[1]].into())).unit("");
            let y = one("y", now[1], default[1], std::rc::Rc::new(move |v| [now[0], v].into()));
            let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
            let comma = z.body.number().on(div()).flex_none().ml(px(-6.)).text_color(t.text).child(",");
            h().flex_none().child(div().flex_none().child(x)).child(comma).child(div().flex_none().child(y)).into_any_element()
        }
        _ => control(clip, path, def, false, cx),
    }
}

/// The control for a setting. `wide` adds a slider to numbers and lets fields fill the row.
pub fn control(clip: Id, path: &str, def: &'static ParamDef, wide: bool, cx: &App) -> AnyElement {
    let t = *Theme::get(cx);
    let v = now(clip, path, cx);
    let id = |part: &'static str| ElementId::from(SharedString::from(format!("{clip}/{path}/{part}")));
    let p: SharedString = path.to_string().into();
    let one = |part: &'static str, now: f64, min: f64, max: f64, make: std::rc::Rc<dyn Fn(f64) -> Value>| {
        let p = p.clone();
        number(id(part), now).range(min, max).fit().on_change(move |v, phase, _, cx| change(clip, &p, def, make(v), phase, cx))
    };
    match &def.kind {
        ParamKind::Number { default, min, max, unit } => {
            let (min, max, default) = (*min, *max, *default);
            let field = one("n", v.num(), min, max, std::rc::Rc::new(Value::Num)).unit(*unit).default(default).width(px(if wide { 74. } else { 70. }));
            // A slider helps only where the ends of the range are worth going to.
            if wide && max - min <= 1000. {
                let p = p.clone();
                let line = slider(id("s"), v.num(), min, max)
                    .default(default)
                    .curve(if max - min > 200. && min >= 0. { 2. } else { 1. })
                    .on_change(move |v, phase, _, cx| change(clip, &p, def, Value::Num(v), phase, cx));
                let line = if min < 0. && max > 0. { line.origin(0.) } else { line };
                return h().w_full().gap(px(8.)).child(div().flex_1().min_w(px(30.)).child(line)).child(field).into_any_element();
            }
            if wide { h().w_full().justify_end().child(field).into_any_element() } else { field.into_any_element() }
        }
        ParamKind::Point { default, min, max } => {
            let now = v.point();
            let w = px(if wide { 74. } else { 70. });
            // Equal numbers of a scale stay equal.
            if def.key == "scale" && now[0] == now[1] {
                let f = one("xy", now[0], *min, *max, std::rc::Rc::new(|v| [v, v].into())).unit("%").default(default[0]).width(w);
                return h().when(wide, |d| d.w_full()).justify_end().child(f).into_any_element();
            }
            let small = *max - *min <= 10.;
            let x = one("x", now[0], *min, *max, std::rc::Rc::new(move |v| [v, now[1]].into())).prefix("X").default(default[0]).width(w);
            let y = one("y", now[1], *min, *max, std::rc::Rc::new(move |v| [now[0], v].into())).prefix("Y").default(default[1]).width(w);
            let (x, y) = if small { (x.step(0.002).decimals(3), y.step(0.002).decimals(3)) } else { (x, y) };
            h().when(wide, |d| d.w_full()).justify_end().gap(px(4.)).child(x).child(y).into_any_element()
        }
        ParamKind::Color { .. } => {
            let field = color_field(id("c"), v.color(), move |c, phase, _, cx| change(clip, &p, def, Value::from(c.map(|x| x as f64)), phase, cx));
            h().map(|d| if wide { d.w_full() } else { d.w(px(112.)) }).child(field).into_any_element()
        }
        ParamKind::Bool { .. } => {
            toggle(id("b"), v.bool()).label(def.name).on_change(move |on, _, cx| change(clip, &p, def, Value::Bool(on), Phase::Done, cx)).into_any_element()
        }
        ParamKind::Choice { options, .. } => {
            let on = options.iter().position(|o| *o == v.text());
            let list = options.iter().map(|o| Choose { label: words(o), ..Default::default() }).collect();
            let s = select(id("o"), list, on, move |i, _, cx| change(clip, &p, def, Value::from(options[i]), Phase::Done, cx));
            if wide { div().w_full().child(s.wide()).into_any_element() } else { div().w(px(112.)).child(s.wide()).into_any_element() }
        }
        ParamKind::Curve if wide => {
            let (centred, list) = (def.key.starts_with("hue_") || def.key == "luma_sat", v.list());
            let mut points: Vec<[f64; 2]> = list.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
            // A hue curve that was never touched lies flat in the middle.
            if centred && points == [[0., 0.], [1., 1.]] {
                points = vec![[0., 0.5], [1., 0.5]];
            }
            let c = curve_editor(id("k"), points, move |points, phase, _, cx| {
                change(clip, &p, def, Value::Vec(points.iter().flatten().copied().collect()), phase, cx)
            });
            div().w_full().h(px(124.)).py(px(4.)).child(c).into_any_element()
        }
        ParamKind::Text { .. } if def.key == "look" => {
            let list = vv_engine::library::search(Some(vv_engine::library::Kind::Lut), "");
            let on = list.iter().position(|a| a.id == v.text()).map_or(0, |i| i + 1);
            let ids: Vec<String> = std::iter::once(String::new()).chain(list.iter().map(|a| a.id.clone())).collect();
            let names = std::iter::once(Choose::from("None")).chain(list.iter().map(|a| Choose {
                label: a.name.clone().into(),
                group: Some(a.category.clone().into()),
                ..Default::default()
            }));
            div()
                .w_full()
                .child(
                    select(id("l"), names.collect(), Some(on), move |i, _, cx| change(clip, &p, def, ids[i].as_str().into(), Phase::Done, cx)).wide(),
                )
                .into_any_element()
        }
        ParamKind::Text { .. } => {
            let now = v.text();
            let first = now.lines().next().unwrap_or_default().to_string();
            let shown = if first.is_empty() { "Type something".to_string() } else { first };
            let b = button(id("t"), shown).wide().align_start().on_click(move |_, window, cx| {
                let (p, name) = (p.clone(), def.name);
                forms::open(name, "", forms::Fields::new().lines(name, &now), "Change", window, cx, move |v, _, cx| {
                    change(clip, &p, def, v.text(0).into(), Phase::Done, cx)
                });
            });
            div().w_full().min_w_0().child(b).into_any_element()
        }
        ParamKind::File { extensions } => {
            let extensions = extensions.to_vec();
            let name = std::path::Path::new(&v.text()).file_name().map(|n| n.to_string_lossy().to_string());
            let b = button(id("f"), name.unwrap_or_else(|| "Choose a file".into())).icon("folder-open").wide().align_start().on_click(
                move |_, window, cx| {
                    let p = p.clone();
                    crate::file_dialog::open(crate::file_dialog::Want::file("Choose a file", extensions.clone()), window, cx, move |paths, _, cx| {
                        if let Some(f) = paths.first() {
                            change(clip, &p, def, f.to_string_lossy().as_ref().into(), Phase::Done, cx);
                        }
                    });
                },
            );
            div().w_full().min_w_0().child(b).into_any_element()
        }
        _ => Sizes::get(cx).label.on(div()).max_w(px(140.)).truncate().text_color(t.dim).child(v.text()).into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::registry;

    #[test]
    fn choices_read_like_words() {
        assert_eq!(words("slide_left"), "Slide left");
        assert_eq!(words(""), "");
    }

    #[test]
    fn a_layer_of_a_title_changes_at_the_playhead_like_any_clip() {
        let (e, clip, ids) = crate::keyframes::work::tests::title();
        let w = crate::keyframes::work::gather(e.project(), &[clip]);
        let c = w.find(ids[0]).unwrap();
        let to = |path: &str, at| command(c, path, Value::Num(40.), at, 110 - c.start);
        assert!(matches!(to("transform.opacity", At::Playhead), Command::SetKey { frame: 10, .. }), "it is animated");
        assert!(matches!(to("transform.rotation", At::Playhead), Command::SetParam { .. }));
        assert!(matches!(to("transform.opacity", At::Key(15)), Command::SetKey { frame: 15, .. }));
    }

    #[test]
    fn numbers_have_the_units_of_the_right_side() {
        let of = |k: &str| measure(registry::TRANSFORM.param(k).unwrap(), 25.);
        assert_eq!((of("scale").unit, of("opacity").unit, of("position").unit, of("rotation").unit), ("%", "%", "", "\u{b0}"));
        assert_eq!(of("opacity").factor, 1.);
    }

    #[test]
    fn colours_are_made_to_blend() {
        let def = registry::generator("solid").unwrap().params.iter().find(|p| matches!(p.kind, ParamKind::Color { .. })).unwrap();
        assert_eq!(blendable(def, "#ff000080".into()).list().len(), 4);
        assert_eq!(blendable(def, [0., 1., 0., 1.].into()), Value::Vec(vec![0., 1., 0., 1.]));
    }
}
