//! Which keyframes the selected clips have, and the commands that change them. Nothing here needs a window.

use std::collections::{BTreeMap, BTreeSet};

use vv_core::model::{Clip, Content, NodeKind, Project, Sequence};
use vv_core::registry::{self, Def, ParamDef, ParamKind};
use vv_core::{Command, Ease, Id, Key, Param, ParamMap, Value};

/// A keyframe: the clip, the path of the setting and the frame inside the clip. The app's selection holds the same.
pub type KeyId = (Id, String, i64);

/// The settings of one part of a clip, such as its transform or one effect.
pub struct Group<'a> {
    /// What stands before the key of a setting, such as `fx.12`.
    pub prefix: String,
    pub name: String,
    pub def: &'static Def,
    pub map: &'a ParamMap,
}

/// Every part of a clip that has settings, in the order the inspector shows them.
pub fn groups(c: &Clip) -> Vec<Group<'_>> {
    let mut out = vec![];
    let content = match &c.content {
        Content::Generator { kind } => registry::generator(kind),
        Content::Caption { .. } => registry::generator("caption"),
        Content::Camera => Some(&*registry::CAMERA),
        _ => None,
    };
    if !matches!(c.content, Content::Camera) {
        out.push(Group { prefix: "transform".into(), name: "Transform".into(), def: &registry::TRANSFORM, map: &c.transform });
    }
    if let Some(def) = content {
        out.push(Group { prefix: "content".into(), name: def.name.into(), def, map: &c.params });
    }
    for e in &c.effects {
        if let Some(def) = registry::effect(&e.kind) {
            out.push(Group { prefix: format!("fx.{}", e.id), name: def.name.into(), def, map: &e.params });
        }
    }
    for m in &c.masks {
        out.push(Group { prefix: format!("mask.{}", m.id), name: m.name.clone(), def: &registry::MASK, map: &m.params });
    }
    for n in c.graph.iter().flat_map(|g| &g.nodes) {
        let def = match &n.kind {
            NodeKind::Effect(k) => registry::effect(k),
            NodeKind::Generator(k) => registry::generator(k),
            _ => None,
        };
        if let Some(def) = def {
            out.push(Group { prefix: format!("node.{}", n.id), name: format!("{} node", def.name), def, map: &n.params });
        }
    }
    if matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. }) {
        out.push(Group { prefix: "audio".into(), name: "Sound".into(), def: &registry::STRIP, map: &c.audio.params });
    }
    for e in &c.audio.effects {
        if let Some(def) = registry::audio_effect(&e.kind) {
            out.push(Group { prefix: format!("audiofx.{}", e.id), name: def.name.into(), def, map: &e.params });
        }
    }
    out
}

/// The stored value of a setting, without the copy that `vv_core::ops::read_param` makes of the whole clip. `None` when
/// the setting still has its default.
pub fn stored<'a>(c: &'a Clip, path: &str) -> Option<&'a Param> {
    let (group, rest) = path.split_once('.')?;
    let by_id = || rest.split_once('.').and_then(|(id, key)| Some((id.parse::<Id>().ok()?, key)));
    match group {
        "transform" => c.transform.get(rest),
        "content" | "params" => c.params.get(rest),
        "audio" => c.audio.params.get(rest),
        "speed" => c.speed.ramp.as_ref(),
        "fx" => by_id().and_then(|(id, k)| c.effects.iter().find(|e| e.id == id)?.params.get(k)),
        "audiofx" => by_id().and_then(|(id, k)| c.audio.effects.iter().find(|e| e.id == id)?.params.get(k)),
        "mask" => by_id().and_then(|(id, k)| c.masks.iter().find(|m| m.id == id)?.params.get(k)),
        "node" => by_id().and_then(|(id, k)| c.graph.as_ref()?.nodes.iter().find(|n| n.id == id)?.params.get(k)),
        _ => None,
    }
}

/// Whether a formula alone makes the value, so that its keyframes and the curve between them count for nothing. A
/// formula with `value`, `x` or `y` in it builds upon them.
pub fn ruled(c: &Clip, path: &str) -> bool {
    let word = |c: char| !(c.is_alphanumeric() || c == '_');
    stored(c, path).and_then(|p| p.expr.as_ref()).is_some_and(|e| !e.split(word).any(|w| matches!(w, "value" | "x" | "y")))
}

pub fn def_of(c: &Clip, path: &str) -> Option<&'static ParamDef> {
    vv_core::ops::param_def(c, path).ok()
}

/// The keyframes of a setting, sorted by time.
pub fn keys_of<'a>(c: &'a Clip, path: &str) -> &'a [Key] {
    stored(c, path).map_or(&[], |p| &p.keys)
}

/// The value of a setting at a frame inside the clip.
pub fn value_at(c: &Clip, path: &str, frame: f64, fps: f64) -> Value {
    match (stored(c, path), path) {
        // The renderer takes a curve through three or more positions.
        (Some(p), "transform.position") if p.expr.is_none() && super::path::is_curved(c) => super::path::point_at(&p.keys, true, frame).into(),
        (Some(p), _) => p.at(frame, fps),
        (None, "speed.rate") => Value::Num(c.speed.rate),
        (None, _) => def_of(c, path).map_or(Value::Num(0.), |d| d.default_value()),
    }
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// A clip, or a layer of a title, with what it is in a word and how many keyframes it has.
    Layer { clip: Id, name: String, kind: &'static str, keys: usize, open: bool },
    Setting { clip: Id, path: String, name: String, dims: usize, moves: bool },
}

impl Line {
    pub fn clip(&self) -> Id {
        match self {
            Line::Layer { clip, .. } | Line::Setting { clip, .. } => *clip,
        }
    }

    /// Whether a setting belongs to this row.
    pub fn holds(&self, clip: Id, path: &str) -> bool {
        self.clip() == clip && !matches!(self, Line::Setting { path: own, .. } if own != path)
    }
}

/// How a setting is called here. The clip's own have the words of the design; those of an effect stand after its name.
pub fn called(group: &str, prefix: &str, d: &ParamDef) -> String {
    if prefix.contains('.') {
        return format!("{group}, {}", d.name.to_lowercase());
    }
    // What a thing is made with is not how large it is shown.
    if prefix == "content" && (d.key == "scale" || matches!(d.name, "Size" | "Opacity")) {
        let name = if d.name == "Opacity" { "Opacity" } else { "Size" };
        let of = if name == "Size" && matches!(group, "Title" | "Text" | "Caption" | "Counter") { "letters".into() } else { group.to_lowercase() };
        return format!("{name} of the {of}");
    }
    match d.key {
        "scale" => "Size",
        "anchor" => "Turning point",
        "corner_radius" => "Round corners",
        "auto_orient" => "Turns with the path",
        "spatial_curve" => "Curved path",
        "rotation_y" => "Swing",
        "volume" => "Level",
        "tracking" => "Space between letters",
        "line_height" => "Lines",
        "stroke" => "Edge",
        "stroke_color" => "Edge colour",
        "shadow_color" => "Shadow",
        "shadow_offset" => "Shadow falls",
        "box_color" => "Band behind",
        "box_padding" => "Room in the band",
        "box_radius" => "Round corners of the band",
        "gradient_angle" => "Direction",
        "highlight_color" => "Colour of the word",
        _ if prefix == "speed" => "Speed",
        _ => d.name,
    }
    .into()
}

/// The name of a setting of a clip.
pub fn name_of(c: &Clip, path: &str) -> String {
    let Some(d) = def_of(c, path) else { return String::new() };
    let prefix = path.rsplit_once('.').map_or("", |p| p.0);
    let group = groups(c).into_iter().find(|g| g.prefix == prefix).map(|g| g.name).unwrap_or_default();
    called(&group, prefix, d)
}

/// The settings that a layer always lists, whether they move or not.
pub fn main_settings(c: &Clip, sound: bool) -> Vec<&'static str> {
    match &c.content {
        _ if sound => vec!["audio.volume", "audio.pan"],
        Content::Camera => vec!["content.position", "content.z", "content.target", "content.fov"],
        Content::Generator { kind } if matches!(kind.as_str(), "title" | "counter") => {
            vec!["transform.position", "transform.scale", "transform.rotation", "transform.opacity", "content.tracking"]
        }
        _ => vec!["transform.position", "transform.scale", "transform.rotation", "transform.opacity"],
    }
}

/// How many numbers a setting has that can be drawn as curves.
pub fn dims(d: &ParamDef) -> usize {
    match d.kind {
        ParamKind::Number { .. } => 1,
        ParamKind::Point { .. } => 2,
        ParamKind::Color { .. } => 4,
        _ => 0,
    }
}

/// The animated settings of a clip, as path and definition, by group.
pub fn animated(c: &Clip) -> Vec<(String, String, Vec<(String, &'static ParamDef)>)> {
    let mut out: Vec<_> = groups(c)
        .into_iter()
        .filter_map(|g| {
            let list: Vec<_> =
                g.def.params.iter().filter(|p| g.map.get(p.key).is_some_and(|v| !v.keys.is_empty())).map(|p| (format!("{}.{}", g.prefix, p.key), p)).collect();
            (!list.is_empty()).then_some((g.prefix, g.name, list))
        })
        .collect();
    if c.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty())
        && let Some(d) = def_of(c, "speed.rate")
    {
        out.push(("speed".into(), "Speed".into(), vec![("speed.rate".into(), d)]));
    }
    out
}

/// The rows of the list. `open` tells which layers show their settings, `kind` says what a clip is.
pub fn lines(s: &Sequence, clips: &[Id], open: impl Fn(Id) -> bool, kind: impl Fn(&vv_core::model::Track, &Clip) -> &'static str) -> Vec<Line> {
    let mut out = vec![];
    for id in clips {
        let Some((t, c)) = s.find_clip(*id) else { continue };
        let moving = animated(c);
        let keys = moving.iter().flat_map(|g| &g.2).map(|(p, _)| keys_of(c, p).len()).sum();
        let name = if c.name.trim().is_empty() { "Untitled".into() } else { c.name.clone() };
        let open = open(*id);
        out.push(Line::Layer { clip: *id, name, kind: kind(t, c), keys, open });
        if !open {
            continue;
        }
        let main = main_settings(c, t.kind == vv_core::model::TrackKind::Audio);
        let own = main.iter().filter_map(|p| Some((p.to_string(), def_of(c, p)?)));
        let more = moving.iter().flat_map(|g| g.2.iter().cloned()).filter(|(p, _)| !main.contains(&p.as_str()));
        for (path, d) in own.chain(more) {
            let moves = !keys_of(c, &path).is_empty();
            out.push(Line::Setting { clip: *id, name: name_of(c, &path), path, dims: dims(d), moves });
        }
    }
    out
}

/// The keyframes of a clip, or of one of its settings.
pub fn keys_in(s: &Sequence, clip: Id, path: Option<&str>) -> Vec<KeyId> {
    let Some((_, c)) = s.find_clip(clip) else { return vec![] };
    let of = |p: String| keys_of(c, &p).iter().map(|k| (clip, p.clone(), k.t)).collect::<Vec<_>>();
    match path {
        Some(p) => of(p.into()),
        None => animated(c).into_iter().flat_map(|(_, _, l)| l).flat_map(|(p, _)| of(p)).collect(),
    }
}

/// Every keyframe under a row.
pub fn keys_under(s: &Sequence, line: &Line) -> Vec<KeyId> {
    match line {
        Line::Layer { clip, .. } => keys_in(s, *clip, None),
        Line::Setting { clip, path, .. } => keys_in(s, *clip, Some(path)),
    }
}

pub fn all_keys(s: &Sequence, clips: &[Id]) -> Vec<KeyId> {
    clips.iter().flat_map(|id| keys_in(s, *id, None)).collect()
}

/// Leaves out keyframes that are not there any more.
pub fn alive(s: &Sequence, keys: &[KeyId]) -> Vec<KeyId> {
    keys.iter().filter(|(c, p, t)| s.find_clip(*c).is_some_and(|(_, c)| keys_of(c, p).iter().any(|k| k.t == *t))).cloned().collect()
}

fn by_setting(keys: &[KeyId]) -> BTreeMap<(Id, &str), BTreeSet<i64>> {
    let mut out: BTreeMap<(Id, &str), BTreeSet<i64>> = BTreeMap::new();
    for (c, p, t) in keys {
        out.entry((*c, p)).or_default().insert(*t);
    }
    out
}

/// Puts keyframes at other times. `to` gets the frame and the ease a key has now and gives the new ones. All are written
/// before the old ones go, so they may pass or replace each other and a setting never loses its last key on the way.
pub fn retime(s: &Sequence, keys: &[KeyId], to: impl Fn(&Clip, i64) -> i64) -> (Vec<Command>, Vec<KeyId>) {
    let (mut out, mut now) = (vec![], vec![]);
    for ((id, path), frames) in by_setting(keys) {
        let Some((_, c)) = s.find_clip(id) else { continue };
        let mut placed: BTreeMap<i64, &Key> = BTreeMap::new();
        for k in keys_of(c, path).iter().filter(|k| frames.contains(&k.t)) {
            placed.insert(to(c, k.t), k);
        }
        for (t, k) in &placed {
            now.push((id, path.to_string(), *t));
            if *t != k.t || placed.len() < frames.len() {
                out.push(Command::SetKey { clip: id, path: path.into(), frame: *t, value: k.v.clone(), ease: Some(k.ease) });
            }
        }
        out.extend(frames.iter().filter(|t| !placed.contains_key(t)).map(|t| Command::RemoveKey { clip: id, path: path.into(), frame: *t }));
    }
    (out, now)
}

/// The way a group of keys may go so that none leaves its clip. Keys that are already outside stay free.
pub fn allowed(s: &Sequence, keys: &[KeyId], by: i64) -> i64 {
    let mut by = by;
    for (id, _, t) in keys {
        let Some((_, c)) = s.find_clip(*id) else { continue };
        by = by.clamp((-t).min(0), (c.duration - t).max(0));
    }
    by
}

/// Where a frame goes when a selection from `a` to `b` is stretched by one end.
pub fn stretch(t: i64, fixed: i64, held: i64, to: i64) -> i64 {
    if held == fixed {
        return t;
    }
    fixed + ((t - fixed) as f64 * (to - fixed) as f64 / (held - fixed) as f64).round() as i64
}

/// The first and the last frame of the film that keyframes stand at, when there is a way between them.
pub fn reach(s: &Sequence, keys: &[KeyId]) -> Option<(i64, i64)> {
    let at = || keys.iter().filter_map(|k| Some(s.find_clip(k.0)?.1.start + k.2));
    let (a, b) = (at().min()?, at().max()?);
    (b > a).then_some((a, b))
}

/// Draws keyframes out or together from the end that stays: the one at `held` comes to `to`. None leaves its clip, and
/// none comes to lie on another.
pub fn stretched(s: &Sequence, keys: &[KeyId], fixed: i64, held: i64, to: i64) -> (Vec<Command>, Vec<KeyId>) {
    if held == fixed {
        return (vec![], keys.to_vec());
    }
    let (mut least, mut most) = (0_f64, f64::MAX);
    for ((id, path), frames) in by_setting(keys) {
        let Some((_, c)) = s.find_clip(id) else { continue };
        let mut own: Vec<i64> = keys_of(c, path).iter().map(|k| k.t).filter(|t| frames.contains(t)).collect();
        own.sort_unstable();
        least = own.windows(2).map(|k| 1. / (k[1] - k[0]).max(1) as f64).fold(least, f64::max);
        for d in own.iter().map(|t| c.start + t - fixed).filter(|d| *d != 0) {
            let end = if d > 0 { c.end() } else { c.start };
            most = most.min(((end - fixed) as f64 / d as f64).max(1.));
        }
    }
    let by = ((to - fixed) as f64 / (held - fixed) as f64).clamp(least.min(1.), most.max(least));
    let to = fixed + ((held - fixed) as f64 * by).round() as i64;
    retime(s, keys, |c, t| (stretch(c.start + t, fixed, held, to) - c.start).max(0))
}

/// The same ease played from the end to the start.
pub fn reversed(e: Ease) -> Ease {
    match e {
        Ease::EaseIn => Ease::EaseOut,
        Ease::EaseOut => Ease::EaseIn,
        Ease::ExpoIn => Ease::ExpoOut,
        Ease::ExpoOut => Ease::ExpoIn,
        Ease::BackIn => Ease::BackOut,
        Ease::BackOut => Ease::BackIn,
        Ease::Bezier([a, b, c, d]) => Ease::Bezier([1. - c, 1. - d, 1. - a, 1. - b]),
        e => e,
    }
}

/// Turns the order of the keys around, with their eases.
pub fn reverse(s: &Sequence, keys: &[KeyId]) -> Vec<Command> {
    let mut out = vec![];
    for ((id, path), frames) in by_setting(keys) {
        let Some((_, c)) = s.find_clip(id) else { continue };
        let list: Vec<&Key> = keys_of(c, path).iter().filter(|k| frames.contains(&k.t)).collect();
        let (Some(first), Some(last)) = (list.first(), list.last()) else { continue };
        let last_ease = last.ease;
        let mut made = BTreeSet::new();
        for (i, k) in list.iter().enumerate() {
            let t = first.t + last.t - k.t;
            let ease = if i == 0 { last_ease } else { reversed(list[i - 1].ease) };
            made.insert(t);
            out.push(Command::SetKey { clip: id, path: path.into(), frame: t, value: k.v.clone(), ease: Some(ease) });
        }
        out.extend(frames.iter().filter(|t| !made.contains(t)).map(|t| Command::RemoveKey { clip: id, path: path.into(), frame: *t }));
    }
    out
}

/// A new keyframe on the curve, with the value that is there now. The curve keeps its shape.
pub fn insert(c: &Clip, path: &str, frame: i64, fps: f64) -> Vec<Command> {
    let value = value_at(c, path, frame as f64, fps);
    let value = def_of(c, path).map_or(value.clone(), |d| super::fields::blendable(d, value));
    let list = keys_of(c, path);
    let mut out = vec![];
    let i = list.partition_point(|k| k.t <= frame);
    let mut ease = None;
    if i > 0 && i < list.len() && list[i - 1].t != frame {
        let (a, b) = (&list[i - 1], &list[i]);
        let (first, second) = super::curves::split(a.ease, (frame - a.t) as f64 / (b.t - a.t) as f64);
        if first != a.ease {
            out.push(Command::SetEase { clip: c.id, path: path.into(), frame: Some(a.t), ease: first });
        }
        ease = Some(second);
    }
    out.push(Command::SetKey { clip: c.id, path: path.into(), frame, value, ease });
    out
}

/// Keyframes on the clipboard of this panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copied {
    pub items: Vec<CopiedKey>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CopiedKey {
    pub clip: Id,
    pub path: String,
    /// The kind of the effect the setting belongs to and which one of that kind it is, to find its like on another clip.
    pub owner: Option<(String, usize)>,
    /// Frames after the first copied key.
    pub after: i64,
    pub value: Value,
    pub ease: Ease,
}

fn owner(c: &Clip, path: &str) -> Option<(String, usize)> {
    let (group, rest) = path.split_once('.')?;
    let id: Id = rest.split_once('.')?.0.parse().ok()?;
    let list = if group == "fx" {
        &c.effects
    } else if group == "audiofx" {
        &c.audio.effects
    } else {
        return None;
    };
    let e = list.iter().find(|e| e.id == id)?;
    Some((e.kind.clone(), list.iter().take_while(|o| o.id != id).filter(|o| o.kind == e.kind).count()))
}

pub fn copy(s: &Sequence, keys: &[KeyId]) -> Copied {
    let mut items = vec![];
    for (id, path, t) in keys {
        let Some((_, c)) = s.find_clip(*id) else { continue };
        if let Some(k) = keys_of(c, path).iter().find(|k| k.t == *t) {
            items.push(CopiedKey { clip: *id, path: path.clone(), owner: owner(c, path), after: c.start + t, value: k.v.clone(), ease: k.ease });
        }
    }
    let first = items.iter().map(|i| i.after).min().unwrap_or(0);
    items.iter_mut().for_each(|i| i.after -= first);
    Copied { items }
}

/// Pastes at a frame of the sequence. Keys go back to the clips they came from while one of those is selected, otherwise
/// to every selected clip that has such a setting.
pub fn paste(s: &Sequence, from: &Copied, clips: &[Id], at: i64) -> (Vec<Command>, Vec<KeyId>) {
    let (mut out, mut now) = (vec![], vec![]);
    let home = from.items.iter().any(|i| clips.contains(&i.clip));
    for i in &from.items {
        let targets: Vec<Id> = if home { vec![i.clip] } else { clips.to_vec() };
        for id in targets.into_iter().filter(|id| clips.contains(id)) {
            let Some((_, c)) = s.find_clip(id) else { continue };
            let path = match &i.owner {
                Some((kind, nth)) if id != i.clip => {
                    let (group, rest) = i.path.split_once('.').unwrap_or_default();
                    let key = rest.split_once('.').map_or("", |r| r.1);
                    let list = if group == "fx" { &c.effects } else { &c.audio.effects };
                    let Some(e) = list.iter().filter(|e| e.kind == *kind).nth(*nth) else { continue };
                    format!("{group}.{}.{key}", e.id)
                }
                _ => i.path.clone(),
            };
            if def_of(c, &path).is_none() {
                continue;
            }
            let frame = at + i.after - c.start;
            now.push((id, path.clone(), frame));
            out.push(Command::SetKey { clip: id, path, frame, value: i.value.clone(), ease: Some(i.ease) });
        }
    }
    (out, now)
}

/// Adds a keyframe at a frame of the sequence for every animated setting, or for the main ones of the transform when
/// nothing moves yet. When all of them have one there already, takes those away instead.
pub fn toggle(s: &Sequence, clips: &[Id], only: Option<&(Id, String)>, at: i64, fps: f64) -> (Vec<Command>, bool) {
    let mut places = vec![];
    for id in clips {
        let Some((_, c)) = s.find_clip(*id).filter(|(_, c)| c.contains(at)) else { continue };
        let mut paths: Vec<String> = animated(c).into_iter().flat_map(|(_, _, l)| l).map(|(p, _)| p).collect();
        if let Some((_, p)) = only.filter(|o| o.0 == *id) {
            paths = vec![p.clone()];
        } else if only.is_some() {
            continue;
        }
        if paths.is_empty() {
            let group = if matches!(c.content, Content::Camera) { "content" } else { "transform" };
            let list: &[&str] = if group == "content" { &["position", "z", "target"] } else { &["position", "scale", "rotation", "opacity"] };
            paths = list.iter().map(|k| format!("{group}.{k}")).collect();
        }
        places.extend(paths.into_iter().map(|p| (c, p)));
    }
    let t = |c: &Clip| at - c.start;
    let there = |c: &Clip, p: &str| keys_of(c, p).iter().any(|k| k.t == t(c));
    let gone = !places.is_empty() && places.iter().all(|(c, p)| there(c, p));
    let list = places
        .iter()
        .filter(|(c, p)| gone || !there(c, p))
        .flat_map(|(c, p)| if gone { vec![Command::RemoveKey { clip: c.id, path: p.clone(), frame: t(c) }] } else { insert(c, p, t(c), fps) })
        .collect();
    (list, !gone)
}

/// The nearest of some frames before or after `at`.
pub fn next_of(all: impl Iterator<Item = i64>, at: i64, on: bool) -> Option<i64> {
    if on { all.filter(|f| *f > at).min() } else { all.filter(|f| *f < at).max() }
}

/// The nearest keyframe before or after a frame of the sequence.
pub fn neighbour(s: &Sequence, clips: &[Id], at: i64, on: bool) -> Option<i64> {
    next_of(all_keys(s, clips).into_iter().filter_map(|(id, _, t)| s.find_clip(id).map(|(_, c)| c.start + t)), at, on)
}

/// The frames of the sequence where a beat of a clip's sound is, from the analysis of its media.
pub fn beats(p: &Project, s: &Sequence) -> Vec<i64> {
    let rate = s.settings.rate;
    let mut out: Vec<i64> = vec![];
    for (_, c) in s.clips() {
        let Content::Media { media } = &c.content else { continue };
        let Some(a) = p.media(*media).and_then(|m| m.analysis.as_ref()) else { continue };
        if c.speed.ramp.is_some() || c.speed.rate <= 0. {
            continue;
        }
        out.extend(a.beats.iter().map(|b| c.start + rate.frames((b - c.src_in) / c.speed.rate)).filter(|f| c.contains(*f)));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The nearest of `points` to any of `frames` moved by `by`, when it is within `reach`. Gives the new way and the point.
pub fn snap(frames: &[i64], points: &[i64], by: i64, reach: i64) -> (i64, Option<i64>) {
    let mut best: Option<(i64, i64)> = None;
    for f in frames {
        let at = f + by;
        let i = points.partition_point(|p| *p < at);
        for p in [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|i| points.get(i)) {
            let d = p - at;
            if d.abs() <= reach && best.is_none_or(|b| d.abs() < b.0.abs()) {
                best = Some((d, *p));
            }
        }
    }
    best.map_or((by, None), |(d, p)| (by + d, Some(p)))
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use vv_core::Editor;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::model::TrackKind;

    use super::*;

    /// A project with two solid clips; the first moves from frame 10 to 30 and fades, and has a blur.
    pub fn sample() -> (Editor, Id, Id) {
        let mut e = Editor::new(Project::new("test"));
        let s = e.project().active_sequence;
        let first = e.project().active().tracks_of(TrackKind::Video).next().map(|t| t.id);
        let track = match first {
            Some(t) => t,
            None => e.apply(Command::AddTrack { sequence: s, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().first(),
        };
        let mut add = |at: i64| {
            let mut c = NewClip::new(Content::Generator { kind: "solid".into() }, at);
            c.duration = Some(100);
            e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().first()
        };
        let (a, b) = (add(50), add(200));
        for (t, v) in [(10, [0., 0.]), (20, [100., 50.]), (30, [200., 0.])] {
            e.apply(Command::SetKey { clip: a, path: "transform.position".into(), frame: t, value: v.into(), ease: Some(Ease::EaseIn) }).unwrap();
        }
        for (t, v) in [(0, 0.), (12, 100.)] {
            e.apply(Command::SetKey { clip: a, path: "transform.opacity".into(), frame: t, value: v.into(), ease: Some(Ease::Linear) }).unwrap();
        }
        e.apply(Command::AddEffect { target: vv_core::edit::Target::Clip { id: a }, kind: "gaussian_blur".into(), params: ParamMap::new(), index: None })
            .unwrap();
        (e, a, b)
    }

    fn seq(e: &Editor) -> Arc<Sequence> {
        let p = e.project().clone();
        p.sequences.iter().find(|s| s.id == p.active_sequence).unwrap().clone()
    }

    fn frames(e: &Editor, clip: Id, path: &str) -> Vec<i64> {
        keys_of(seq(e).find_clip(clip).unwrap().1, path).iter().map(|k| k.t).collect()
    }

    fn run(e: &mut Editor, list: Vec<Command>) {
        for c in list {
            e.apply(c).unwrap();
        }
    }

    const POS: &str = "transform.position";

    #[test]
    fn chosen_keyframes_are_stretched_by_their_ends() {
        let (e, a, _) = sample();
        let q = e.project().active();
        let sel = keys_in(q, a, Some("transform.position"));
        assert_eq!(reach(q, &sel), Some((60, 80)));
        assert_eq!(reach(q, &sel[..1]), None, "one keyframe has no length");
        let at = |fixed, held, to| stretched(q, &sel, fixed, held, to).1.iter().map(|k| k.2).collect::<Vec<_>>();
        assert_eq!(at(60, 80, 100), [10, 30, 50]);
        assert_eq!(at(80, 60, 70), [20, 25, 30]);
        assert_eq!(at(60, 80, 900), [10, 55, 100], "none leaves its clip");
        assert_eq!(at(60, 80, 60), [10, 11, 12], "none comes to lie on another");
    }

    #[test]
    fn two_settings_of_a_layer_never_have_one_name() {
        for def in registry::GENERATORS.iter().filter(|d| d.kind != "caption") {
            let size = called("Transform", "transform", registry::TRANSFORM.param("scale").unwrap());
            let own = def.params.iter().filter(|p| p.can_animate()).map(|p| called(def.name, "content", p));
            assert!(own.into_iter().all(|n| n != size), "{}", def.name);
        }
    }

    #[test]
    fn an_open_layer_lists_its_main_settings_and_whatever_else_moves() {
        let (mut e, a, b) = sample();
        let fx = seq(&e).find_clip(a).unwrap().1.effects[0].id;
        run(&mut e, vec![Command::SetKey { clip: a, path: format!("fx.{fx}.radius"), frame: 5, value: 9.0.into(), ease: None }]);
        let s = seq(&e);
        let l = lines(&s, &[a, b], |id| id == a, |_, _| "background");
        let names: Vec<_> = l.iter().filter_map(|l| if let Line::Setting { name, moves, .. } = l { Some((name.as_str(), *moves)) } else { None }).collect();
        assert_eq!(names[..4], [("Position", true), ("Size", false), ("Rotation", false), ("Opacity", true)]);
        assert!(names[4].0.ends_with(", radius") && names[4].1, "{names:?}");
        assert!(matches!(&l[0], Line::Layer { keys: 6, open: true, .. }), "{:?}", l[0]);
        assert!(matches!(l.last(), Some(Line::Layer { keys: 0, open: false, .. })));
        assert_eq!((keys_under(&s, &l[0]).len(), keys_under(&s, &l[1]).len(), all_keys(&s, &[a, b]).len()), (6, 3, 6));
    }

    #[test]
    fn keys_pass_each_other_when_they_move() {
        let (mut e, a, _) = sample();
        let sel = vec![(a, POS.to_string(), 10), (a, POS.to_string(), 20)];
        let (list, now) = retime(&seq(&e), &sel, |_, t| t + 10);
        run(&mut e, list);
        assert_eq!(frames(&e, a, POS), [20, 30]);
        assert_eq!(now, [(a, POS.to_string(), 20), (a, POS.to_string(), 30)]);
        let s = seq(&e);
        assert_eq!(keys_of(s.find_clip(a).unwrap().1, POS)[1].v.point(), [100., 50.], "the moved key replaces the one that was there");
    }

    #[test]
    fn a_selection_is_scaled_from_its_far_end() {
        let (mut e, a, _) = sample();
        let sel = keys_in(&seq(&e), a, Some(POS));
        let (list, _) = retime(&seq(&e), &sel, |_, t| stretch(t, 10, 30, 50));
        run(&mut e, list);
        assert_eq!(frames(&e, a, POS), [10, 30, 50]);
        // Down to one place, one key is left.
        let sel = alive(&seq(&e), &[(a, POS.into(), 10), (a, POS.into(), 30), (a, POS.into(), 50)]);
        let (list, now) = retime(&seq(&e), &sel, |_, t| stretch(t, 10, 50, 10));
        run(&mut e, list);
        assert_eq!((frames(&e, a, POS), now.len()), (vec![10], 1));
        assert_eq!(stretch(12, 5, 5, 9), 12);
    }

    #[test]
    fn keys_stay_in_their_clip() {
        let (e, a, _) = sample();
        let s = seq(&e);
        let sel = vec![(a, POS.to_string(), 10), (a, POS.to_string(), 30)];
        assert_eq!(allowed(&s, &sel, -40), -10);
        assert_eq!(allowed(&s, &sel, 500), 70);
        assert_eq!(allowed(&s, &sel, 5), 5);
    }

    #[test]
    fn copies_go_to_the_same_setting_of_other_clips() {
        let (mut e, a, b) = sample();
        let fx = seq(&e).find_clip(a).unwrap().1.effects[0].id;
        let path = format!("fx.{fx}.radius");
        run(&mut e, vec![Command::SetKey { clip: a, path: path.clone(), frame: 5, value: 9.0.into(), ease: None }]);
        let c = copy(&seq(&e), &[(a, POS.into(), 20), (a, POS.into(), 10), (a, path, 5)]);
        assert_eq!(c.items.iter().map(|i| i.after).collect::<Vec<_>>(), [15, 5, 0]);
        let (list, _) = paste(&seq(&e), &c, &[b], 210);
        assert_eq!(list.len(), 2, "clip b has no blur yet");
        run(
            &mut e,
            vec![Command::AddEffect { target: vv_core::edit::Target::Clip { id: b }, kind: "gaussian_blur".into(), params: ParamMap::new(), index: None }],
        );
        let (list, now) = paste(&seq(&e), &c, &[b], 210);
        run(&mut e, list);
        assert_eq!((frames(&e, b, POS), now.len()), (vec![15, 25], 3));
        let (list, _) = paste(&seq(&e), &c, &[a], 100);
        run(&mut e, list);
        assert_eq!(frames(&e, a, POS), [10, 20, 30, 55, 65]);
    }

    #[test]
    fn one_press_adds_keys_and_the_next_takes_them_away() {
        let (mut e, a, b) = sample();
        let (list, added) = toggle(&seq(&e), &[a], None, 65, 24.);
        assert!(added);
        let before = seq(&e);
        run(&mut e, list);
        assert_eq!(frames(&e, a, POS), [10, 15, 20, 30]);
        let (was, now) = (before.find_clip(a).unwrap().1.clone(), seq(&e).find_clip(a).unwrap().1.clone());
        for f in 0..14 {
            let v = |c: &Clip| value_at(c, "transform.opacity", f as f64, 24.).num();
            assert!((v(&was) - v(&now)).abs() < 1e-6, "the curve keeps its shape");
        }
        let (list, added) = toggle(&seq(&e), &[a], None, 65, 24.);
        assert!(!added);
        run(&mut e, list);
        assert_eq!(frames(&e, a, POS), [10, 20, 30]);
        let (list, _) = toggle(&seq(&e), &[b], None, 210, 24.);
        assert_eq!(list.len(), 4, "a still clip gets the main settings of its transform");
        assert!(toggle(&seq(&e), &[b], None, 10, 24.).0.is_empty(), "the clip is not at the playhead");
        assert_eq!(toggle(&seq(&e), &[a], Some(&(a, "transform.scale".into())), 66, 24.).0.len(), 1);
    }

    #[test]
    fn reversing_twice_changes_nothing() {
        let (mut e, a, _) = sample();
        let before = seq(&e).find_clip(a).unwrap().1.transform.clone();
        let sel = all_keys(&seq(&e), &[a]);
        let list = reverse(&seq(&e), &sel);
        run(&mut e, list);
        let s = seq(&e);
        let k = keys_of(s.find_clip(a).unwrap().1, POS);
        assert_eq!((k[0].v.point(), k[0].ease, k[2].v.point()), ([200., 0.], Ease::EaseOut, [0., 0.]));
        let list = reverse(&seq(&e), &sel);
        run(&mut e, list);
        assert_eq!(seq(&e).find_clip(a).unwrap().1.transform, before);
        let x = Ease::Bezier([0.1, 0.2, 0.3, 0.9]);
        for t in [0.2, 0.5, 0.8] {
            assert!((reversed(x).at(t) - (1. - x.at(1. - t))).abs() < 1e-5);
        }
    }

    #[test]
    fn neighbours_and_snapping() {
        let (e, a, _) = sample();
        let s = seq(&e);
        assert_eq!(neighbour(&s, &[a], 60, true), Some(62));
        assert_eq!(neighbour(&s, &[a], 60, false), Some(50));
        assert_eq!(neighbour(&s, &[a], 90, true), None);
        assert_eq!(snap(&[10, 20], &[0, 33, 80], 11, 3), (13, Some(33)));
        assert_eq!(snap(&[10], &[0, 33], 5, 3), (5, None));
    }
}
