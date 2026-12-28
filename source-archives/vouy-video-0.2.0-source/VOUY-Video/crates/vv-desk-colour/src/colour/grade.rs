//! What a grade is: the colour effects of a clip, in an order that works. Everything here is plain data, so it can be
//! tested without a window.

use std::ops::Range;
use std::sync::Arc;

use gpui::{App, Global};
use vv_core::edit::Target;
use vv_core::model::{Clip, Content, Effect, TrackKind};
use vv_core::registry;
use vv_core::{Command, Id, Param, ParamMap, Project, Value};

use super::super::looks::store::{self, Stack};
use crate::state::{AppState, app};
use crate::ui::Phase;

/// The effects the panel works with, in the order they should run: clean, balance, shape, look, match, finish.
pub const ORDER: [&str; 13] =
    ["denoise", "color", "wheels", "curves", "hue_curves", "qualifier", "lut", "match", "sharpen", "halation", "glow", "vignette", "film_grain"];

/// Effects with this rank and above come after a look.
const AFTER_LOOK: usize = 7;

/// The finishing effects, as far as the registry has them.
pub const DETAIL: [&str; 6] = ["denoise", "sharpen", "film_grain", "glow", "halation", "vignette"];

fn rank(kind: &str) -> Option<usize> {
    ORDER.iter().position(|k| *k == kind)
}

/// True for effects that belong to the grade of a clip, and are copied, bypassed and saved with it.
pub fn is_part(kind: &str) -> bool {
    rank(kind).is_some() || vv_engine::render::effects::is_color(kind)
}

/// A look that was applied to a clip and not changed since.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub look: String,
    pub name: String,
    /// 0 to 1.
    pub strength: f64,
    pub range: Range<usize>,
    /// Saved by the user. The sections show and edit the settings of such a look, since they came from there.
    pub own: bool,
}

/// The effect of this kind that the panel shows and changes. Effects that came with a built-in look are left alone, so
/// that the look can be exchanged later and the corrections stay.
pub fn find<'a>(clip: &'a Clip, run: Option<&Run>, kind: &str) -> Option<&'a Effect> {
    let hidden = run.filter(|r| !r.own).map(|r| r.range.clone()).unwrap_or(0..0);
    clip.effects.iter().enumerate().find(|(i, e)| e.kind == kind && !hidden.contains(i)).map(|(_, e)| e)
}

/// Where a new effect of this kind goes in the list of the clip.
pub fn slot(clip: &Clip, run: Option<&Run>, kind: &str) -> usize {
    // The screen is taken out before anything changes its colour.
    if kind == "chroma_key" {
        return 0;
    }
    let mine = rank(kind).unwrap_or(ORDER.len());
    let hidden = run.map(|r| r.range.clone()).unwrap_or(0..0);
    let ranked = || clip.effects.iter().enumerate().filter(|(i, _)| !hidden.contains(i)).filter_map(|(i, e)| Some((i, rank(&e.kind)?)));
    let after = ranked().filter(|(_, r)| *r <= mine).map(|(i, _)| i + 1).max();
    let before = ranked().filter(|(_, r)| *r > mine).map(|(i, _)| i).min();
    let at = after.or(before).unwrap_or(clip.effects.len());
    match run {
        Some(r) if mine < AFTER_LOOK => at.min(r.range.start),
        Some(r) => at.max(r.range.end),
        None => at,
    }
}

/// The commands that give settings of an effect new values. The effect is made when the clip has none of its kind.
/// `frame` is the frame of the clip at the playhead, where settings with keyframes get a key.
pub fn set(clip: &Clip, run: Option<&Run>, kind: &str, values: &[(&str, Value)], frame: i64) -> Vec<Command> {
    let Some(e) = find(clip, run, kind) else {
        let params: ParamMap = values.iter().map(|(k, v)| (k.to_string(), Param::from(v.clone()))).collect();
        return vec![Command::AddEffect { target: Target::Clip { id: clip.id }, kind: kind.into(), params, index: Some(slot(clip, run, kind)) }];
    };
    let mut out: Vec<Command> = values
        .iter()
        .map(|(k, v)| {
            let path = format!("fx.{}.{k}", e.id);
            if e.params.get(*k).is_some_and(|p| !p.keys.is_empty()) {
                Command::SetKey { clip: clip.id, path, frame: frame.clamp(0, (clip.duration - 1).max(0)), value: v.clone(), ease: None }
            } else {
                Command::SetParam { clip: clip.id, path, value: v.clone() }
            }
        })
        .collect();
    if !e.enabled {
        out.push(Command::EnableEffect { effect: e.id, enabled: true });
    }
    out
}

/// Removes the effects of these kinds, but not those of a built-in look.
pub fn reset(clip: &Clip, run: Option<&Run>, kinds: &[&str]) -> Vec<Command> {
    let hidden = run.filter(|r| !r.own).map(|r| r.range.clone()).unwrap_or(0..0);
    clip.effects
        .iter()
        .enumerate()
        .filter(|(i, e)| kinds.contains(&e.kind.as_str()) && !hidden.contains(i))
        .map(|(_, e)| Command::RemoveEffect { effect: e.id })
        .collect()
}

/// The whole grade of a clip, look included.
pub fn parts(clip: &Clip) -> Vec<&Effect> {
    let run = store::run_of(clip);
    clip.effects.iter().enumerate().filter(|(i, e)| is_part(&e.kind) || run.as_ref().is_some_and(|r| r.range.contains(i))).map(|(_, e)| e).collect()
}

pub fn copy(clip: &Clip) -> Stack {
    parts(clip).into_iter().filter(|e| e.enabled).map(|e| (e.kind.clone(), e.params.clone())).collect()
}

/// Gives a clip another grade in place of its own.
pub fn paste(stack: &Stack, onto: &Clip) -> Vec<Command> {
    let mut out: Vec<Command> = parts(onto).into_iter().map(|e| Command::RemoveEffect { effect: e.id }).collect();
    out.extend(stack.iter().enumerate().map(|(i, (kind, params))| Command::AddEffect {
        target: Target::Clip { id: onto.id },
        kind: kind.clone(),
        params: params.clone(),
        index: Some(i),
    }));
    out
}

/// Switches the whole grade off, or on again when nothing of it is on.
pub fn bypass(clips: &[Arc<Clip>]) -> Vec<Command> {
    let all: Vec<&Effect> = clips.iter().flat_map(|c| parts(c)).collect();
    let on = !all.iter().any(|e| e.enabled);
    all.into_iter().filter(|e| e.enabled != on).map(|e| Command::EnableEffect { effect: e.id, enabled: on }).collect()
}

/// True when the clip has a grade and all of it is off.
pub fn is_bypassed(clip: &Clip) -> bool {
    let p = parts(clip);
    !p.is_empty() && p.iter().all(|e| !e.enabled)
}

/// True when the effect differs from one that was just added.
pub fn is_changed(e: &Effect) -> bool {
    let Some(def) = registry::effect(&e.kind) else { return true };
    // These do something as soon as they are there.
    if !["color", "wheels", "curves", "hue_curves"].contains(&e.kind.as_str()) {
        return true;
    }
    def.params.iter().any(|p| e.params.get(p.key).is_some_and(|v| !v.keys.is_empty() || v.expr.is_some() || !same(&v.value, &p.default_value())))
}

/// Compares values, so that a colour as text equals the same colour as numbers.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(a), Value::Num(b)) => (a - b).abs() < 1e-6,
        (Value::Vec(a), Value::Vec(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6),
        (Value::Text(_), Value::Vec(_)) | (Value::Vec(_), Value::Text(_)) => a.color().iter().zip(b.color()).all(|(a, b)| (a - b).abs() < 1e-4),
        _ => a == b,
    }
}

/// The project with some effects of these clips off: those that `off` names.
pub fn without(project: &Project, clips: &[Id], off: fn(&Clip) -> Vec<Id>) -> Project {
    let mut p = project.clone();
    let all = clips.iter().filter_map(|id| project.active().find_clip(*id)).flat_map(|(_, c)| off(c));
    for effect in all {
        vv_core::ops::apply(&mut p, &Command::EnableEffect { effect, enabled: false }).ok();
    }
    p
}

/// The project as this effect of the clip gets to see it: the effect and all that follow it are off, and so are the
/// tracks above. With `alone` the tracks below are off too, unless the clip works on them.
pub fn input_of(project: &Project, clip: Id, kind: &str, alone: bool) -> Project {
    let mut p = project.clone();
    let Some((_, c)) = project.active().find_clip(clip) else { return p };
    let run = store::run_of(c);
    let from = find(c, run.as_ref(), kind).and_then(|e| c.effects.iter().position(|x| x.id == e.id)).unwrap_or_else(|| slot(c, run.as_ref(), kind));
    for e in &c.effects[from.min(c.effects.len())..] {
        vv_core::ops::apply(&mut p, &Command::EnableEffect { effect: e.id, enabled: false }).ok();
    }
    let alone = alone && !matches!(c.content, Content::Adjustment);
    let active = p.active_sequence;
    if let Some(s) = p.sequences.iter_mut().find(|s| s.id == active) {
        let s = Arc::make_mut(s);
        let at = s.tracks.iter().position(|t| t.clips.iter().any(|c| c.id == clip)).unwrap_or(0);
        for (i, t) in s.tracks.iter_mut().enumerate() {
            if t.kind == TrackKind::Caption || (t.kind == TrackKind::Video && (i > at || alone && i < at)) {
                Arc::make_mut(t).hidden = true;
            }
        }
    }
    p
}

pub(super) fn can_grade(c: &Clip) -> bool {
    !matches!(c.content, Content::Camera | Content::Null)
}

/// The clips a change goes to, the shown one first: the selected clips, or the topmost one at the playhead.
pub fn targets(s: &AppState) -> Vec<Arc<Clip>> {
    let mut out: Vec<Arc<Clip>> = s.selected_clips().into_iter().filter(|(t, c)| t.kind == TrackKind::Video && can_grade(c)).map(|(_, c)| c.clone()).collect();
    // The one in the picture is shown, so that the controls and what they do belong together.
    let at = s.playhead();
    let first = out.iter().rposition(|c| c.start <= at && at < c.start + c.duration);
    let first = first.or_else(|| s.primary().and_then(|(_, c)| out.iter().position(|x| x.id == c.id)));
    if let Some(i) = first {
        out.swap(0, i);
    }
    if out.is_empty() {
        out.extend(under(s));
    }
    out
}

/// The topmost clip with a picture of its own at the playhead, or else the look there. Titles and shapes are passed over,
/// and a look over the whole film never hides the clip under it.
pub fn under(s: &AppState) -> Option<Arc<Clip>> {
    let shown = |c: &Clip| c.enabled && !matches!(c.content, Content::Generator { .. } | Content::Caption { .. }) && can_grade(c);
    let tracks = s.sequence().tracks.iter().rev().filter(|t| t.kind == TrackKind::Video && !t.hidden);
    let mut look = None;
    for c in tracks.filter_map(|t| t.clip_at(s.playhead())).filter(|c| shown(c)) {
        if !matches!(c.content, Content::Adjustment) {
            return Some(c.clone());
        }
        look = look.or(Some(c));
    }
    look.cloned()
}

/// The other clips made from the same file.
pub fn same_source(s: &AppState, clip: &Clip) -> Vec<Arc<Clip>> {
    let Content::Media { media } = &clip.content else { return vec![] };
    let of = |c: &Clip| matches!(&c.content, Content::Media { media: m } if m == media) && c.id != clip.id;
    s.sequence().tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.locked).flat_map(|t| t.clips.iter().filter(|c| of(c)).cloned()).collect()
}

/// The project before the drag that is going on. Every step of a drag starts again from there.
#[derive(Default)]
struct Hold(Option<(String, Arc<Project>)>);

impl Global for Hold {}

/// Tells whether two things are the very same one. It keeps its own alive, since a freed address is soon used again.
#[derive(Clone)]
pub struct Same<T>(pub Arc<T>);

impl<T> PartialEq for Same<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Works in the background, then goes on with the result. Unlike in `AppState::run` the state is free then.
pub fn work<T: Send + 'static>(cx: &mut App, work: impl FnOnce(&vv_engine::Session) -> T + Send + 'static, then: impl FnOnce(T, &mut App) + 'static) {
    app(cx).update(cx, |s, cx| s.run(work, move |_, out, cx| cx.defer(move |cx| then(out, cx)), cx));
}

/// Changes all target clips as one step called `label`. `f` gets each clip as it was before the drag.
pub fn slide(label: &str, phase: Phase, cx: &mut App, f: impl Fn(&Clip, Option<&Run>, i64) -> Vec<Command>) {
    let state = app(cx);
    let s = state.read(cx);
    let now = s.project.clone();
    let ids: Vec<Id> = targets(s).iter().map(|c| c.id).collect();
    let head = s.playhead();
    let hold = cx.default_global::<Hold>();
    if hold.0.as_ref().is_none_or(|h| h.0 != label) {
        hold.0 = Some((label.into(), now));
    }
    let base = hold.0.as_ref().map(|h| h.1.clone()).expect("it was just set");
    if phase != Phase::Live {
        hold.0 = None;
    }
    let list = ids
        .iter()
        .filter_map(|id| base.active().find_clip(*id))
        .flat_map(|(_, c)| {
            let run = store::run_of(c);
            f(c, run.as_ref(), head - c.start)
        })
        .collect();
    state.update(cx, |s, cx| _ = s.slide(label, list, phase, cx));
}

/// Sets one value of one effect on all target clips.
pub fn change(kind: &'static str, key: &str, value: Value, phase: Phase, cx: &mut App) {
    let name = registry::effect(kind).and_then(|d| d.param(key)).map_or("colour".into(), |p| p.name.to_lowercase());
    let name = match key {
        "master" if kind == "curves" => "the brightness curve".into(),
        "red" | "green" | "blue" if kind == "curves" => format!("the {key} curve"),
        _ => name,
    };
    let key = key.to_string();
    slide(&format!("Change {name}"), phase, cx, move |c, run, frame| set(c, run, kind, &[(&key, value.clone())], frame));
}

/// How many digits a number needs, from its range: a step with Ctrl held must be seen.
pub fn decimals(min: f64, max: f64) -> usize {
    match max - min {
        r if r <= 20. => 3,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(kinds: &[&str]) -> Clip {
        let effects: Vec<_> = kinds.iter().enumerate().map(|(i, k)| serde_json::json!({ "id": 10 + i, "kind": k })).collect();
        serde_json::from_value(serde_json::json!({ "id": 1, "name": "A", "start": 0, "duration": 50, "content": { "type": "adjustment" }, "effects": effects }))
            .unwrap()
    }

    #[test]
    fn new_effects_find_their_place() {
        let c = clip(&["gaussian_blur", "color", "film_grain"]);
        assert_eq!(slot(&c, None, "wheels"), 2);
        assert_eq!(slot(&c, None, "denoise"), 1);
        assert_eq!(slot(&c, None, "vignette"), 2);
        assert_eq!(slot(&clip(&["gaussian_blur"]), None, "color"), 1);
        assert_eq!(slot(&clip(&[]), None, "color"), 0);
    }

    #[test]
    fn corrections_go_before_a_look_and_finishing_after_it() {
        let c = clip(&["color", "glow"]);
        let run = Run { look: "x".into(), name: "X".into(), strength: 1., range: 0..2, own: false };
        assert_eq!(slot(&c, Some(&run), "color"), 0);
        assert_eq!(slot(&c, Some(&run), "film_grain"), 2);
        assert!(find(&c, Some(&run), "color").is_none(), "the look keeps its own effect");
        assert!(find(&c, Some(&Run { own: true, ..run }), "color").is_some());
    }

    #[test]
    fn an_effect_is_made_once() {
        let c = clip(&[]);
        assert!(matches!(&set(&c, None, "color", &[("exposure", Value::Num(1.))], 0)[..], [Command::AddEffect { kind, .. }] if kind == "color"));
        let c = clip(&["color"]);
        assert!(matches!(&set(&c, None, "color", &[("exposure", Value::Num(1.))], 0)[..], [Command::SetParam { path, .. }] if path == "fx.10.exposure"));
    }

    #[test]
    fn keyed_settings_get_a_key() {
        let mut c = clip(&["color"]);
        let p: Param = serde_json::from_value(serde_json::json!({ "value": 0.0, "keys": [{ "t": 0, "v": 0.0 }] })).unwrap();
        c.effects[0].params.insert("exposure".into(), p);
        assert!(matches!(&set(&c, None, "color", &[("exposure", Value::Num(1.))], 80)[..], [Command::SetKey { frame: 49, .. }]));
    }

    #[test]
    fn a_pasted_grade_replaces_the_old_one() {
        let stack = copy(&clip(&["color", "gaussian_blur", "vignette"]));
        assert_eq!(stack.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["color", "vignette"]);
        let list = paste(&stack, &clip(&["wheels", "gaussian_blur"]));
        assert!(matches!(list[0], Command::RemoveEffect { effect: 10 }));
        assert_eq!(list.len(), 3, "the blur is no part of the grade and stays");
    }

    #[test]
    fn values_compare_across_forms() {
        assert!(same(&Value::Text("#ff0000".into()), &Value::Vec(vec![1., 0., 0., 1.])));
        assert!(!same(&Value::Num(1.), &Value::Num(1.1)));
    }

    #[test]
    fn untouched_effects_do_not_count() {
        let mut c = clip(&["color", "vignette"]);
        assert!(!is_changed(&c.effects[0]));
        assert!(is_changed(&c.effects[1]));
        c.effects[0].params.insert("exposure".into(), Param::from(Value::Num(0.5)));
        assert!(is_changed(&c.effects[0]));
    }
}
