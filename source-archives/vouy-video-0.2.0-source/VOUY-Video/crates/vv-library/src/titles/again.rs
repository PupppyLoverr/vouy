//! Titles that know what they were drawn from, so that they can be drawn again in another shape, colour or text.
//!
//! Nothing marks a title that a person changed. It is drawn once more in its old form and compared with what lies there.

use super::{draw, find, value};
use crate::Layer;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use vv_core::edit::{ClipPatch, Placement, TitleLayer};
use vv_core::{Clip, Command, Content, Editor, Id, Made, Param, Project, Rate, Sequence, SequenceSettings, TrackKind, Value, ops};

/// The commands that draw a title again, for a copy of the project as it is.
#[derive(Clone, Debug, Default)]
pub struct Redrawn {
    pub commands: Vec<Command>,
    /// The clips of the title afterwards. A title of one clip keeps its number.
    pub clips: Vec<Id>,
    pub made: Made,
}

/// What a title is drawn from, to be kept on its clip.
pub fn made(id: &str, p: &Project, sequence: Id, duration: i64, values: &[(String, String)]) -> Option<Made> {
    let set = &p.sequence(sequence)?.settings;
    let known = find(id)?.fields;
    let mut fields: BTreeMap<String, String> = known.iter().map(|f| (f.0.to_string(), value(known, values, f.0))).collect();
    // Notes that the design does not know stay with it, such as the table a chart came from.
    for (k, v) in values {
        fields.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Some(Made { asset: id.into(), fields, frames: duration.max(1), size: [set.width, set.height], brand: None, layer: None })
}

/// Notes on each layer what the title was made from, for titles that lie as several clips.
pub fn remember(layers: &mut [Layer], made: &Made) {
    for (i, l) in layers.iter_mut().enumerate() {
        l.clip.made = Some(Arc::new(Made { layer: Some(i as u16), ..made.clone() }));
    }
}

fn layers(m: &Made, settings: &SequenceSettings) -> Option<Vec<Layer>> {
    let values: Vec<(String, String)> = m.fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    Some(draw(find(&m.asset)?, m.size[0] as f64, m.size[1] as f64, settings.rate.fps(), m.frames, &values))
}

/// A title as the app places it: its layers in order, and the name it gets.
#[derive(Default)]
struct Shown {
    layers: Vec<Clip>,
    name: String,
}

/// Places a title that was drawn for the frame rate `was` into a film that got the rate of `settings` later.
fn placed(m: &Made, settings: &SequenceSettings, was: Rate) -> Option<Shown> {
    let first = SequenceSettings { width: m.size[0], height: m.size[1], rate: was, ..settings.clone() };
    let list = layers(m, &first)?;
    if list.is_empty() {
        return Some(Shown::default());
    }
    let mut e = Editor::new(Project::new("Title"));
    let s = e.project().active().id;
    e.apply(Command::SetSequenceSettings { id: s, settings: first.clone() }).ok()?;
    let track = e.project().active().tracks_of(TrackKind::Video).next()?.id;
    let list = list.into_iter().map(|l| TitleLayer { track: l.track, clip: l.clip }).collect();
    let made = e.apply(Command::AddTitle { track, start: 0, name: String::new(), layers: list, placement: Placement::Overwrite }).ok()?.created;
    if was != settings.rate {
        e.apply(Command::SetSequenceSettings { id: s, settings: SequenceSettings { rate: settings.rate, ..first } }).ok()?;
    }
    let layers = made.get(2..)?.iter().map(|id| e.project().find_clip(*id).map(|c| (**c.2).clone())).collect::<Option<Vec<_>>>()?;
    Some(Shown { layers, name: e.project().find_clip(made[0])?.2.name.clone() })
}

/// A layer without what the app gives to a clip on its own, and without its words.
fn bare(c: &Clip, start: i64) -> Clip {
    let mut c = c.clone();
    (c.id, c.name, c.start, c.group, c.link, c.cut_from, c.made) = (0, String::new(), c.start - start, None, None, None, None);
    c.note.clear();
    c.label = 0;
    if is_text(&c) {
        c.params.remove("text");
    }
    c
}

fn is_text(c: &Clip) -> bool {
    matches!(&c.content, Content::Generator { kind } if kind == "title")
}

fn words(c: &Clip) -> String {
    c.params.get("text").map(|p| p.value.text()).unwrap_or_default()
}

fn same(now: &[&Clip], then: &[Clip], start: i64) -> bool {
    now.len() == then.len() && now.iter().zip(then).all(|(a, b)| bare(a, start) == bare(b, 0))
}

/// The field whose value is seen in `old`, and what it says in `new`. None when no field or more than one can be meant.
fn field_of(fields: &BTreeMap<String, String>, old: &str, new: &str) -> Option<(String, String)> {
    let whole: Vec<_> = fields.iter().filter(|(_, v)| !v.trim().is_empty() && v.trim() == old.trim()).collect();
    match whole[..] {
        [(k, _)] => return Some((k.clone(), new.to_string())),
        [] => {}
        _ => return None,
    }
    let part: Vec<(String, String)> = fields
        .iter()
        .filter(|(_, v)| v.trim().chars().count() > 1)
        .filter_map(|(k, v)| {
            let (before, after) = old.split_once(v.trim())?;
            let middle = new.strip_prefix(before)?.strip_suffix(after)?;
            Some((k.clone(), middle.to_string()))
        })
        .collect();
    <[_; 1]>::try_from(part).ok().map(|[p]| p)
}

/// The fields as the title shows them now. Words and colours that were changed on the clip count as fields. Everything else
/// that differs was set by hand, and then the title is not drawn over. Also gives the frame where the title begins.
fn read_back(m: &Made, now: &[&Clip], settings: &SequenceSettings, was: Rate) -> Option<(Made, i64)> {
    let mut then = placed(m, settings, was)?.layers;
    // Where the title begins in the film, when its layers lie there.
    let first = *now.first()?;
    let start = if m.layer.is_some() { first.start - then.get(usize::from(first.made.as_ref()?.layer?))?.start } else { 0 };
    let mut m = m.clone();
    if !same(now, &then, start) {
        if now.len() != then.len() {
            return None;
        }
        let mut colors: BTreeMap<String, String> = BTreeMap::new();
        for (a, b) in now.iter().zip(&then) {
            for (k, p) in b.params.iter().filter(|(k, _)| k.contains("color")) {
                let q = a.params.get(k)?;
                if let (Value::Text(old), Value::Text(new)) = (&p.value, &q.value)
                    && old != new
                {
                    let field = m.fields.iter().find(|(k, v)| k.starts_with("color") && *v == old)?.0.clone();
                    if colors.insert(field, new.clone()).is_some_and(|c| c != *new) {
                        return None;
                    }
                }
            }
        }
        if colors.is_empty() {
            return None;
        }
        m.fields.extend(colors);
        then = placed(&m, settings, was)?.layers;
        if !same(now, &then, start) {
            return None;
        }
    }
    let mut texts = BTreeMap::new();
    for (a, b) in now.iter().zip(&then).filter(|(a, _)| is_text(a)) {
        let moved = a.params.get("text").is_some_and(Param::animated);
        let (old, new) = (words(b), words(a));
        if moved {
            return None;
        }
        if old != new {
            let (k, v) = field_of(&m.fields, &old, &new)?;
            texts.insert(k, v);
        }
    }
    m.fields.extend(texts);
    if was != settings.rate {
        m.frames = settings.rate.frames(was.seconds(m.frames)).max(1);
    }
    Some((Made { layer: None, ..m }, start))
}

/// The rates a film can have had before. A title does not note its own.
fn rates(now: Rate) -> impl Iterator<Item = Rate> {
    let usual = [(24, 1), (25, 1), (30, 1), (24000, 1001), (30000, 1001), (50, 1), (60, 1), (60000, 1001)];
    std::iter::once(now).chain(usual.into_iter().map(|(n, d)| Rate::new(n, d)).filter(move |r| *r != now))
}

/// The film, changed step by step, with the commands that did it.
struct Steps {
    p: Project,
    commands: Vec<Command>,
}

impl Steps {
    fn run(&mut self, c: Command) -> Result<Vec<Id>, String> {
        let out = ops::apply(&mut self.p, &c).map_err(|e| e.to_string())?;
        self.commands.push(c);
        Ok(out.created)
    }
}

/// Draws a title again: for the size of the film it lies in, or for `size`, with other fields where they are given.
/// What was set on the clip itself stays: place, effects, name and cuts. A title whose layers were changed by hand is left
/// alone, and the sentence names it.
pub fn redraw(p: &Project, clip: Id, fields: &[(String, String)], size: Option<[u32; 2]>) -> Result<Redrawn, String> {
    let (s, _, c) = p.find_clip(clip).ok_or_else(|| format!("There is no clip {clip}."))?;
    let name = &c.name;
    let old = c.made.as_deref().ok_or_else(|| format!("Nobody noted what '{name}' was made from, so it cannot be drawn again. Titles that are added now remember it."))?;
    let known = find(&old.asset).ok_or_else(|| format!("The design '{}' of '{name}' is not in this library, so it was left as it is.", old.asset))?.fields;
    if let Some((k, _)) = fields.iter().find(|(k, _)| !known.iter().any(|f| f.0 == k) && !old.fields.contains_key(k)) {
        return Err(format!("This title has no field '{k}'. It has: {}.", known.iter().map(|f| f.0).collect::<Vec<_>>().join(", ")));
    }
    let by_hand = || format!("Title '{name}' was changed by hand, so its layout was kept. Look at it.");
    let inner = match (&c.content, old.layer) {
        (Content::Sequence { sequence }, None) => Some(p.sequence(*sequence).filter(|s| s.title).ok_or_else(by_hand)?.clone()),
        (_, Some(_)) => None,
        _ => return Err(by_hand()),
    };
    let set = inner.as_ref().unwrap_or(s).settings.clone();
    let group = if inner.is_some() { vec![] } else { group_of(s, c, old) };
    let now: Vec<&Clip> = match &inner {
        Some(q) => in_order(q),
        None => group.iter().map(|g| &*g.1).collect(),
    };
    // Tracks inside a title have settings too.
    if inner.as_ref().is_some_and(|q| q.tracks.iter().any(|t| t.hidden || t.muted || t.solo || !t.transitions.is_empty())) {
        return Err(by_hand());
    }
    let (mut new, start) = rates(set.rate).find_map(|r| read_back(old, &now, &set, r)).ok_or_else(by_hand)?;
    for (k, v) in fields {
        new.fields.insert(k.clone(), if k.starts_with("color") && !crate::stage::is_color(v) { return Err(format!("'{v}' is no colour. Write it as #ff8800.")) } else { v.clone() });
    }
    new.size = size.unwrap_or([s.settings.width, s.settings.height]);
    if new.size.iter().any(|v| !(16..=16384).contains(v)) {
        return Err("A film is 16 to 16384 pixels wide and high.".into());
    }
    let draw = |m: &Made| layers(m, &set).filter(|l| !l.is_empty()).ok_or_else(|| format!("Nothing would be left of '{name}' with these texts."));
    let mut list = draw(&new)?;
    // Rounding to another rate can take a frame from the end, and the clip would show an empty one there.
    let short = now.iter().map(|c| c.end() - start).max().unwrap_or(0) - list.iter().map(|l| l.clip.start + l.clip.duration.unwrap_or(0)).max().unwrap_or(0);
    if short > 0 {
        new.frames += short;
        list = draw(&new)?;
    }
    let mut steps = Steps { p: p.clone(), commands: vec![] };
    let clips = match inner {
        Some(q) => one(&mut steps, clip, old, &new, &q, list)?,
        None => several(&mut steps, s, &group, &new, list, start)?,
    };
    Ok(Redrawn { commands: steps.commands, clips, made: new })
}

/// The layers of a title from the lowest, as they were placed.
fn in_order(q: &Sequence) -> Vec<&Clip> {
    let mut list: Vec<&Clip> = q.clips().map(|(_, c)| &**c).collect();
    // Two layers can share a track, so the order of making counts.
    list.sort_by_key(|c| c.id);
    list
}

fn one(steps: &mut Steps, clip: Id, old: &Made, new: &Made, q: &Sequence, list: Vec<Layer>) -> Result<Vec<Id>, String> {
    let settings = SequenceSettings { width: new.size[0], height: new.size[1], ..q.settings.clone() };
    let name = |m: &Made, set: &SequenceSettings| placed(m, set, set.rate).map(|x| x.name).unwrap_or_default();
    let (was, will) = (name(old, &q.settings), name(new, &settings));
    // The words may have been changed on the clip, and the name with them.
    let shown = in_order(q).into_iter().find(|c| is_text(c) && !words(c).trim().is_empty()).map(|c| c.name.clone()).unwrap_or_default();
    if settings != q.settings {
        steps.run(Command::SetSequenceSettings { id: q.id, settings })?;
    }
    let top = list.iter().map(|l| l.track).max().unwrap_or(0);
    let mut tracks = vec![];
    for i in 0..=top {
        let on: Vec<&Layer> = list.iter().filter(|l| l.track == i).collect();
        let name = if let [only] = on[..] { only.clip.name.clone() } else { format!("Layer {}", i + 1) };
        tracks.extend(steps.run(Command::AddTrack { sequence: q.id, kind: TrackKind::Video, name: Some(name), index: None, role: None })?.first().copied());
    }
    for t in &q.tracks {
        steps.run(Command::RemoveTrack { id: t.id })?;
    }
    for l in list {
        steps.run(Command::AddClip { track: tracks[l.track], clip: Box::new(l.clip), placement: Placement::Overwrite })?;
    }
    let users: Vec<(Id, String)> = steps.p.sequences.iter().flat_map(|s| s.clips()).filter(|(_, c)| c.content == Content::Sequence { sequence: q.id }).map(|(_, c)| (c.id, c.name.clone())).collect();
    let made = Some(Some(Arc::new(new.clone())));
    // A name that follows the words goes on doing so. One that somebody gave stays.
    let (follow, own): (Vec<_>, Vec<_>) = users.into_iter().partition(|(_, n)| *n == was || *n == shown);
    if q.name == was || q.name == shown {
        steps.run(Command::RenameSequence { id: q.id, name: will.clone() })?;
    }
    for (ids, name) in [(follow, Some(will)), (own, None)] {
        if !ids.is_empty() {
            steps.run(Command::UpdateClips { ids: ids.into_iter().map(|u| u.0).collect(), patch: Box::new(ClipPatch { made: made.clone(), name, ..Default::default() }) })?;
        }
    }
    Ok(vec![clip])
}

type Placed = (Id, Arc<Clip>);

/// The clips of one title that lies as a group, by the number of their layer.
fn group_of(s: &Sequence, c: &Arc<Clip>, old: &Made) -> Vec<Placed> {
    let mine = |o: &Arc<Clip>| {
        let whole = o.made.as_deref().is_some_and(|m| m.layer.is_some() && Made { layer: None, ..m.clone() } == Made { layer: None, ..old.clone() });
        whole && if c.group.is_some() { o.group == c.group } else { o.id == c.id }
    };
    let mut list: Vec<Placed> = s.clips().filter(|(_, o)| mine(o)).map(|(t, o)| (t.id, o.clone())).collect();
    list.sort_by_key(|(_, o)| o.made.as_ref().and_then(|m| m.layer));
    list
}

fn several(steps: &mut Steps, s: &Sequence, group: &[Placed], new: &Made, mut list: Vec<Layer>, start: i64) -> Result<Vec<Id>, String> {
    remember(&mut list, new);
    let order: Vec<Id> = s.tracks_of(TrackKind::Video).map(|t| t.id).collect();
    // The tracks that the layers lay on, from the lowest.
    let on: BTreeSet<usize> = group.iter().filter_map(|g| order.iter().position(|t| *t == g.0)).collect();
    let mut tracks: Vec<Id> = on.iter().map(|i| order[*i]).collect();
    steps.run(Command::RemoveClips { ids: group.iter().map(|g| g.1.id).collect(), ripple: false, linked: false })?;
    let top = list.iter().map(|l| l.track).max().unwrap_or(0);
    let free = |p: &Project, id: Id, i: usize| {
        let mine = list.iter().filter(|l| l.track == i);
        p.sequence(s.id).and_then(|s| s.track(id)).is_some_and(|t| mine.into_iter().all(|l| t.is_free(l.clip.start + start, l.clip.start + start + l.clip.duration.unwrap_or(1), &[])))
    };
    for i in 0..=top {
        if tracks.get(i).is_some_and(|t| free(&steps.p, *t, i)) {
            continue;
        }
        // Right above the layer before it, so that the order of the film stays.
        let below = if i > 0 { tracks.get(i - 1) } else { tracks.first() };
        let now: Vec<Id> = steps.p.sequence(s.id).into_iter().flat_map(|s| s.tracks_of(TrackKind::Video)).map(|t| t.id).collect();
        let index = below.and_then(|b| now.iter().position(|t| t == b)).map_or(now.len(), |x| x + 1);
        let id = steps.run(Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: None, index: Some(index), role: None })?[0];
        if i < tracks.len() { tracks.insert(i, id) } else { tracks.push(id) }
    }
    let mut ids = vec![];
    for l in list {
        let mut clip = l.clip;
        clip.start += start;
        ids.extend(steps.run(Command::AddClip { track: tracks[l.track], clip: Box::new(clip), placement: Placement::Overwrite })?);
    }
    if ids.len() > 1 {
        steps.run(Command::Group { ids: ids.clone() })?;
    }
    Ok(ids)
}
