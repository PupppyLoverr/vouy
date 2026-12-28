//! Where a setting lives, how it is read for several clips at once, and which commands change it.

use gpui::SharedString;
use vv_core::edit::Target;
use vv_core::registry::{ParamDef, ParamKind};
use vv_core::{Clip, Command, Content, Ease, Id, Param, ParamMap, Project, Value, registry};

use super::near::find_clip;

/// What holds a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Clip(Id),
    /// A text or a shape inside a title.
    Layer { title: Id, layer: Id },
    /// The sound of a whole track.
    Track(Id),
    /// The look that all captions of a track start from.
    Style(Id),
    Transition(Id),
}

/// One setting of one thing. Paths are those of `vv_core::ops`, such as `transform.scale` or `fx.12.radius`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub owner: Owner,
    /// Shared, because all selected clips have the same one.
    pub path: SharedString,
}

/// A setting of a clip, by its path.
pub fn param_in<'a>(c: &'a Clip, path: &str) -> Option<&'a Param> {
    let (group, rest) = path.split_once('.')?;
    let part = |list: Option<&'a ParamMap>, key: &str| list.and_then(|m| m.get(key));
    let (id, key) = match rest.split_once('.') {
        Some((id, key)) => (id.parse::<Id>().ok()?, key),
        None => (0, rest),
    };
    match group {
        "transform" => part(Some(&c.transform), key),
        "content" => part(Some(&c.params), key),
        "audio" => part(Some(&c.audio.params), key),
        "fx" => part(c.effects.iter().find(|e| e.id == id).map(|e| &e.params), key),
        "audiofx" => part(c.audio.effects.iter().find(|e| e.id == id).map(|e| &e.params), key),
        "mask" => part(c.masks.iter().find(|m| m.id == id).map(|m| &m.params), key),
        "node" => part(c.graph.as_ref().and_then(|g| g.nodes.iter().find(|n| n.id == id)).map(|n| &n.params), key),
        _ => None,
    }
}

impl Spot {
    pub fn clip(id: Id, path: impl Into<SharedString>) -> Self {
        Spot { owner: Owner::Clip(id), path: path.into() }
    }

    /// The clip that commands name for this setting.
    pub fn clip_id(&self) -> Option<Id> {
        match self.owner {
            Owner::Clip(id) | Owner::Layer { layer: id, .. } => Some(id),
            _ => None,
        }
    }

    /// The clip that holds the setting, and the frame of the film at which its keyframes begin to count.
    pub fn holder<'a>(&self, p: &'a Project) -> Option<(&'a Clip, i64)> {
        match self.owner {
            Owner::Clip(id) => find_clip(p.active(), id).map(|(_, c)| (&**c, c.start)),
            Owner::Layer { title, layer } => {
                let (_, t) = find_clip(p.active(), title)?;
                let inner = p.title_of(t)?;
                let (_, c) = find_clip(inner, layer)?;
                Some((c, t.start - inner.settings.rate.frames(t.src_in) + c.start))
            }
            _ => None,
        }
    }

    /// The stored setting. `None` when it was never touched.
    pub fn find<'a>(&self, p: &'a Project) -> Option<&'a Param> {
        let s = p.active();
        match self.owner {
            Owner::Layer { .. } => param_in(self.holder(p)?.0, &self.path),
            Owner::Clip(id) => {
                let (t, c) = find_clip(s, id)?;
                param_in(c, &self.path).or_else(|| {
                    // Captions take what they do not set themselves from their track.
                    let key = self.path.strip_prefix("content.").filter(|_| matches!(c.content, Content::Caption { .. }))?;
                    t.style.get(key)
                })
            }
            Owner::Track(id) => {
                let ch = &s.track(id)?.channel;
                match self.path.strip_prefix("fx.") {
                    Some(rest) => {
                        let (id, key) = rest.split_once('.')?;
                        let id: Id = id.parse().ok()?;
                        ch.effects.iter().find(|e| e.id == id)?.params.get(key)
                    }
                    None => ch.params.get(self.path.as_ref()),
                }
            }
            Owner::Style(id) => s.track(id)?.style.get(self.path.as_ref()),
            Owner::Transition(id) => s.tracks.iter().flat_map(|t| &t.transitions).find(|t| t.id == id)?.params.get(self.path.as_ref()),
        }
    }

    /// The playhead in the time of the setting's keyframes.
    pub fn local(&self, p: &Project, playhead: i64) -> i64 {
        match self.clip_id() {
            Some(_) => self.holder(p).map_or(0, |(_, start)| playhead - start),
            None => playhead,
        }
    }

    /// Whether a keyframe can be set at the playhead.
    pub fn is_under(&self, p: &Project, playhead: i64) -> bool {
        self.holder(p).is_some_and(|(c, start)| (0..c.duration).contains(&(playhead - start)))
    }

    pub fn has_keys(&self) -> bool {
        self.clip_id().is_some()
    }

    /// Changes the value: a setting with keyframes gets one at the playhead, any other is just set.
    pub fn set(&self, p: &Project, playhead: i64, value: Value) -> Command {
        let keyed = self.find(p).is_some_and(|q| !q.keys.is_empty());
        let path = self.path.to_string();
        match self.owner {
            Owner::Clip(clip) | Owner::Layer { layer: clip, .. } if keyed => {
                let last = self.holder(p).map_or(0, |(c, _)| c.duration - 1);
                Command::SetKey { clip, path, frame: self.local(p, playhead).clamp(0, last.max(0)), value, ease: None }
            }
            Owner::Clip(clip) | Owner::Layer { layer: clip, .. } => Command::SetParam { clip, path, value },
            Owner::Track(id) => Command::SetStripParam { target: Target::Track { id }, path, value, frame: keyed.then_some(playhead), ease: None },
            Owner::Style(id) => {
                let mut style = p.active().track(id).map(|t| t.style.clone()).unwrap_or_default();
                style.insert(path, Param::from(value));
                Command::UpdateTrack { id, patch: vv_core::edit::TrackPatch { style: Some(style), ..Default::default() } }
            }
            Owner::Transition(id) => Command::UpdateTransition {
                id,
                kind: None,
                duration: None,
                align: None,
                ease: None,
                params: Some(ParamMap::from([(path, Param::from(value))])),
            },
        }
    }

    /// Back to the default, without keyframes and expression.
    pub fn reset(&self, p: &Project, playhead: i64, def: &ParamDef) -> Vec<Command> {
        let Some(q) = self.find(p) else { return vec![] };
        let mut out = vec![];
        if let (Some(clip), true) = (self.clip_id(), q.expr.is_some()) {
            out.push(Command::SetExpression { clip, path: self.path.to_string(), expression: None });
        }
        out.push(match self.clip_id() {
            Some(clip) => Command::SetParam { clip, path: self.path.to_string(), value: def.default_value() },
            None => self.set(p, playhead, def.default_value()),
        });
        out
    }
}

/// The keyframes around a clip frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Around {
    pub before: Option<i64>,
    pub here: bool,
    pub after: Option<i64>,
}

pub fn around(q: &Param, frame: i64) -> Around {
    Around {
        before: q.keys.iter().map(|k| k.t).filter(|t| *t < frame).max(),
        here: q.keys.iter().any(|k| k.t == frame),
        after: q.keys.iter().map(|k| k.t).filter(|t| *t > frame).min(),
    }
}

/// What a row shows for one setting of all selected things.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    /// Of the last selected one, at the playhead.
    pub value: Value,
    /// Whether the others differ, for each part of the value.
    pub mixed: Vec<bool>,
    /// Not the default any more.
    pub changed: bool,
    pub keyed: bool,
    pub around: Around,
    /// The ease of the keyframe at or before the playhead.
    pub ease: Option<Ease>,
    pub expr: Option<String>,
    /// The playhead is over the clip, so a keyframe can be set.
    pub under: bool,
}

impl Seen {
    pub fn is_mixed(&self) -> bool {
        self.mixed.iter().any(|m| *m)
    }

    pub fn moves(&self) -> bool {
        self.keyed || self.expr.is_some()
    }
}

/// Reads a setting. The last spot is the one whose value is shown.
pub fn look(spots: &[Spot], def: &ParamDef, p: &Project, playhead: i64) -> Seen {
    let fps = p.active().settings.rate.fps();
    let shown = |s: &Spot, q: Option<&Param>| q.map_or_else(|| def.default_value(), |q| q.keyed_value(s.local(p, playhead) as f64, fps));
    let Some(last) = spots.last() else {
        return Seen {
            value: def.default_value(),
            mixed: vec![],
            changed: false,
            keyed: false,
            around: Around::default(),
            ease: None,
            expr: None,
            under: false,
        };
    };
    let q = last.find(p);
    let value = shown(last, q);
    let parts = |v: &Value| match v {
        Value::Vec(v) => v.iter().map(|n| Value::Num(*n)).collect::<Vec<_>>(),
        v => vec![v.clone()],
    };
    let mine = parts(&value);
    let default = def.default_value();
    let touched = |q: Option<&Param>| q.is_some_and(|q| q.animated() || !same(&q.value, &default));
    let (mut mixed, mut changed) = (vec![false; mine.len()], touched(q));
    // The whole film may be selected, so each is looked at once and only as long as it can tell something new.
    for s in &spots[..spots.len() - 1] {
        let other = s.find(p);
        if other.is_none() && q.is_none() {
            continue;
        }
        changed |= touched(other);
        let theirs = parts(&shown(s, other));
        for (i, m) in mixed.iter_mut().enumerate() {
            *m |= !theirs.get(i).is_some_and(|v| same(v, &mine[i]));
        }
        if changed && mixed.iter().all(|m| *m) {
            break;
        }
    }
    let frame = last.local(p, playhead);
    Seen {
        changed,
        keyed: q.is_some_and(|q| !q.keys.is_empty()),
        around: q.map(|q| around(q, frame)).unwrap_or_default(),
        ease: q.and_then(|q| q.keys.iter().rev().find(|k| k.t <= frame).or(q.keys.first())).map(|k| k.ease),
        expr: q.and_then(|q| q.expr.clone()),
        under: last.is_under(p, playhead),
        value,
        mixed,
    }
}

/// Equal as far as anyone can see.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(a), Value::Num(b)) => (a - b).abs() < 1e-6,
        (Value::Vec(a), Value::Vec(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6),
        // A colour is stored as text or as numbers.
        (Value::Vec(_), Value::Text(_)) | (Value::Text(_), Value::Vec(_)) => a.color().iter().zip(b.color()).all(|(a, b)| (a - b).abs() < 1e-3),
        _ => a == b,
    }
}

/// Adds a keyframe at the playhead with the value it has there, or takes away the one that is there.
pub fn toggle_key(spots: &[Spot], def: &ParamDef, p: &Project, playhead: i64) -> Vec<Command> {
    let fps = p.active().settings.rate.fps();
    let on = look(spots, def, p, playhead).around.here;
    let mut out = vec![];
    for s in spots.iter().filter(|s| s.is_under(p, playhead)) {
        let Some(clip) = s.clip_id() else { continue };
        let (frame, path) = (s.local(p, playhead), s.path.to_string());
        let q = s.find(p);
        let here = q.is_some_and(|q| around(q, frame).here);
        if on && here {
            out.push(Command::RemoveKey { clip, path, frame });
        } else if !on && !here {
            let value = q.map_or_else(|| def.default_value(), |q| q.keyed_value(frame as f64, fps));
            out.push(Command::SetKey { clip, path, frame, value, ease: None });
        }
    }
    out
}

/// The same effect or mask in the other clips: the one with the same kind at the same place among its kind.
pub fn twin<'a, T>(list: &'a [T], kind: impl Fn(&T) -> &str, want: (&str, usize)) -> Option<&'a T> {
    list.iter().filter(|e| kind(e) == want.0).nth(want.1)
}

/// The value the keyframes give, before the expression.
pub trait Keyed {
    fn keyed_value(&self, frame: f64, fps: f64) -> Value;
}

impl Keyed for Param {
    fn keyed_value(&self, frame: f64, fps: f64) -> Value {
        if self.expr.is_none() {
            return self.at(frame, fps);
        }
        Param { expr: None, ..self.clone() }.at(frame, fps)
    }
}

/// How a number is written and scrubbed.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    /// Shown value for one stored unit.
    pub factor: f64,
    pub unit: &'static str,
    pub step: f64,
    pub decimals: usize,
    /// Shown range.
    pub min: f64,
    pub max: f64,
}

/// Shares such as 0 to 1 are shown in percent, frames in seconds. `fps` is that of the film.
pub fn scale_of(def: &ParamDef, fps: f64) -> Scale {
    let (min, max, unit, point) = match &def.kind {
        ParamKind::Number { min, max, unit, .. } => (*min, *max, *unit, false),
        ParamKind::Point { min, max, .. } => (*min, *max, if def.key == "scale" { "%" } else { "" }, true),
        _ => (0., 1., "", false),
    };
    if point && max <= 2. {
        return Scale { factor: 100., unit: "%", step: 0.25, decimals: 1, min: min * 100., max: max * 100. };
    }
    if unit == "f" {
        let factor = 1. / fps.max(1.);
        return Scale { factor, unit: "s", step: 0.05, decimals: 2, min: min * factor, max: max * factor };
    }
    let span = max - min;
    let share = unit.is_empty() && span <= 2.0 && max <= 1.0;
    let factor = if share { 100. } else { 1. };
    let (min, max, span) = (min * factor, max * factor, span * factor);
    let (step, decimals) = match span {
        s if s <= 2. => (0.01, 2),
        s if s <= 20. => (0.05, 2),
        s if s <= 400. || unit == "°" || unit == "%" => (0.5, 1),
        _ => (1., 1),
    };
    if matches!(def.key, "seed" | "count" | "bands" | "sides") {
        return Scale { factor: 1., unit, step: 1., decimals: 0, min, max };
    }
    Scale { factor, unit: if share { "%" } else { unit }, step, decimals, min, max }
}

/// How an option from the registry reads.
pub fn option_name(option: &str) -> String {
    let text = match option {
        "none" => "Off",
        "char" => "Letter",
        "word" => "Word",
        "line" => "Line",
        "karaoke" => "Fills along",
        "scale" => "Grow",
        "tracking" => "Space between letters",
        "center" => "Centre",
        "s_curve" => "S curve",
        "equal_power" => "Equal power",
        "50" => "50 Hz",
        "60" => "60 Hz",
        o => o,
    };
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().replace('_', " ")).unwrap_or_default()
}

/// The spots of a whole definition for these clips.
pub fn spots(clips: &[Id], group: &str, key: &str) -> Vec<Spot> {
    let path = SharedString::from(format!("{group}.{key}"));
    clips.iter().map(|id| Spot::clip(*id, path.clone())).collect()
}

/// The definition behind what a clip draws itself.
pub fn content_def(c: &Clip) -> Option<&'static registry::Def> {
    match &c.content {
        Content::Generator { kind } => registry::generator(kind),
        Content::Caption { .. } => registry::generator("caption"),
        Content::Camera => Some(&registry::CAMERA),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::{Editor, TrackKind};

    fn two() -> (Editor, Id, Id) {
        let mut e = Editor::new(Project::new("Test"));
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let mut add = |start| {
            let mut c = NewClip::new(Content::Generator { kind: "title".into() }, start);
            c.duration = Some(50);
            e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0]
        };
        let (a, b) = (add(0), add(100));
        (e, a, b)
    }

    fn opacity() -> &'static ParamDef {
        registry::TRANSFORM.param("opacity").unwrap()
    }

    #[test]
    fn several_clips_show_what_differs() {
        let (mut e, a, b) = two();
        let list = spots(&[a, b], "transform", "position");
        let def = registry::TRANSFORM.param("position").unwrap();
        assert!(!look(&list, def, e.project(), 0).is_mixed());
        e.apply(Command::SetParam { clip: a, path: "transform.position".into(), value: [40., 0.].into() }).unwrap();
        let s = look(&list, def, e.project(), 0);
        assert_eq!((s.mixed.as_slice(), s.value.point(), s.changed), ([true, false].as_slice(), [0., 0.], true));
    }

    #[test]
    fn keyframes_are_added_and_removed_at_the_playhead() {
        let (mut e, a, b) = two();
        let list = spots(&[b, a], "transform", "opacity");
        let add = toggle_key(&list, opacity(), e.project(), 10);
        assert_eq!(
            add,
            [Command::SetKey { clip: a, path: "transform.opacity".into(), frame: 10, value: 100.0.into(), ease: None }],
            "only the clip under the playhead"
        );
        e.apply(add[0].clone()).unwrap();
        e.apply(list[1].set(e.project(), 30, 50.0.into())).unwrap();
        let s = look(&list, opacity(), e.project(), 20);
        assert_eq!(s.around, Around { before: Some(10), here: false, after: Some(30) });
        assert!(s.keyed && (s.value.num() - 75.).abs() < 1e-6 && s.under);
        assert_eq!(toggle_key(&list, opacity(), e.project(), 30), [Command::RemoveKey { clip: a, path: "transform.opacity".into(), frame: 30 }]);
        for c in list[1].reset(e.project(), 0, opacity()) {
            e.apply(c).unwrap();
        }
        assert!(!look(&list, opacity(), e.project(), 20).changed);
    }

    #[test]
    fn an_expression_leaves_the_value_below_it_editable() {
        let (mut e, a, _) = two();
        e.apply(Command::SetExpression { clip: a, path: "transform.opacity".into(), expression: Some("value / 2".into()) }).unwrap();
        let s = look(&spots(&[a], "transform", "opacity"), opacity(), e.project(), 5);
        assert_eq!((s.value.num(), s.expr.as_deref()), (100., Some("value / 2")));
    }

    #[test]
    fn numbers_suit_their_range() {
        let of = |def: &registry::Def, key: &str| scale_of(def.param(key).unwrap(), 25.);
        let feather = of(&registry::MASK, "feather");
        assert_eq!((feather.factor, feather.unit), (1., "px"));
        let fade = of(&registry::STRIP, "fade_in");
        assert_eq!((fade.unit, 50. * fade.factor), ("s", 2.), "frames read as seconds");
        let pan = of(&registry::STRIP, "pan");
        assert_eq!((pan.factor, pan.unit, pan.min, pan.max), (100., "%", -100., 100.));
        assert_eq!(of(&registry::MASK, "center").factor, 100.);
        assert_eq!(of(&registry::TRANSFORM, "scale").unit, "%");
        assert_eq!(of(&registry::STRIP, "volume").step, 0.5);
    }

    #[test]
    fn every_setting_of_the_registry_can_be_shown() {
        let all = [&*registry::EFFECTS, &*registry::AUDIO_EFFECTS, &*registry::TRANSITIONS, &*registry::GENERATORS];
        for def in all.into_iter().flatten().chain([&*registry::TRANSFORM, &*registry::CAMERA, &*registry::STRIP, &*registry::MASK]) {
            for p in &def.params {
                let s = scale_of(p, 24.);
                assert!(s.max > s.min && s.step > 0., "{}.{}", def.kind, p.key);
                if let ParamKind::Choice { options, .. } = &p.kind {
                    assert!(options.iter().all(|o| !option_name(o).contains('_')));
                }
            }
        }
    }
}
