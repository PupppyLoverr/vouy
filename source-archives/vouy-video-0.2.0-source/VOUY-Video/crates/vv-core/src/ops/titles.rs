//! A title as one clip: its layers lie in a sequence of their own that is marked as a title.

use super::{add_track, clear, get, insert_sorted, invalid, locate, move_head, move_tail, near, new_group_ids, open_track, seq, track, track_rate, with_links};
use crate::edit::{Command, NewClip, Placement, TitleLayer};
use crate::editor::{EditError, EditResult, Outcome};
use crate::model::*;
use crate::value::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A title has at most this many layers above each other.
const MOST_LAYERS: usize = 200;

/// The name of a title on the timeline: the first line of its words.
pub(super) fn label(text: Option<String>) -> String {
    short_name(first_line(&text))
}

fn first_line(text: &Option<String>) -> &str {
    text.as_deref().and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty())).unwrap_or("Title")
}

/// What the clips of a title that lies as several clips were made from, for the one clip they become. Nothing when a layer
/// is missing or belongs to something else.
pub(super) fn memory(clips: &[Arc<Clip>]) -> Option<Arc<Made>> {
    let whole = |m: &Made| Made { layer: None, ..m.clone() };
    let first = whole(clips.first()?.made.as_deref()?);
    let mut layers = BTreeSet::new();
    for c in clips {
        let m = c.made.as_deref().filter(|m| whole(m) == first)?;
        layers.insert(m.layer?);
    }
    let all = layers.len() == clips.len() && layers.iter().enumerate().all(|(i, l)| i == usize::from(*l));
    all.then(|| Arc::new(first))
}

/// The words of the lowest text layer among clips.
fn first_text<'a>(clips: impl Iterator<Item = &'a Arc<Clip>>) -> Option<String> {
    clips.filter_map(|c| c.text()).find(|t| !t.trim().is_empty())
}

pub(super) fn label_of(p: &Project, ids: &[Id]) -> String {
    let Some(s) = ids.first().and_then(|id| p.find_clip(*id)).map(|(s, _, _)| s) else { return label(None) };
    label(first_text(s.clips().map(|(_, c)| c).filter(|c| ids.contains(&c.id))))
}

/// A track that holds nothing but titles is in the group Titles from now on.
pub(super) fn mark_track(p: &mut Project, id: Id) {
    let only_titles = p.sequences.iter().find_map(|s| s.track(id)).is_some_and(|t| t.role.is_none() && !t.clips.is_empty() && t.clips.iter().all(|c| c.is_graphic() || p.title_of(c).is_some()));
    if only_titles && let Ok(t) = track(p, id) {
        t.role = Some(TrackRole::Title);
    }
}

/// Layers of a title are named after what they show.
pub(super) fn name_layers(s: &mut Sequence) {
    s.tracks.retain(|t| !t.clips.is_empty());
    for t in &mut s.tracks {
        let t = Arc::make_mut(t);
        t.role = None;
        if let [only] = &t.clips[..] {
            t.name = only.name.clone();
        }
    }
}

pub(super) fn add(p: &mut Project, track_id: Id, start: i64, name: &str, layers: &[TitleLayer], placement: Placement, out: &mut Outcome) -> EditResult<()> {
    let Some(top) = layers.iter().map(|l| l.track).max() else { return invalid("A title needs at least one layer.") };
    if top >= MOST_LAYERS {
        return invalid(format!("A title can have up to {MOST_LAYERS} layers above each other."));
    }
    let (sid, _) = track_rate(p, track_id)?;
    if open_track(p, track_id)?.kind != TrackKind::Video {
        return invalid("A title goes on a video track.");
    }
    let settings = p.sequence(sid).map(|s| s.settings.clone()).unwrap_or_default();
    let mut inner = p.blank_sequence("Title", settings);
    inner.tracks.clear();
    inner.title = true;
    let inner_id = inner.id;
    p.sequences.push(Arc::new(inner));
    let mut tracks = vec![];
    for i in 0..=top {
        tracks.push(add_track(p, inner_id, TrackKind::Video, Some(format!("Layer {}", i + 1)), None, None)?);
    }
    let mut made = Outcome::default();
    for l in layers {
        if matches!(l.clip.content, Content::Caption { .. }) {
            return invalid("A caption cannot be a layer of a title.");
        }
        let mut clip = l.clip.clone();
        let words = clip.params.get("text").map(|t| t.value.text()).filter(|_| matches!(&clip.content, Content::Generator { kind } if kind == "title"));
        if clip.name.trim().is_empty() && words.is_some() {
            clip.name = label(words);
        }
        super::run(p, &Command::AddClip { track: tracks[l.track], clip: Box::new(clip), placement: Placement::Overwrite }, &mut made)?;
    }
    let s = seq(p, inner_id)?;
    name_layers(s);
    let text = first_text(s.clips().map(|(_, c)| c));
    let name = if name.trim().is_empty() { label(text) } else { name.trim().to_string() };
    s.name = name.clone();
    let len = s.duration();
    let clip = NewClip { name, duration: Some(len), ..NewClip::new(Content::Sequence { sequence: inner_id }, near(start)) };
    let mut placed = Outcome { go_on: out.go_on, ..Default::default() };
    super::run(p, &Command::AddClip { track: track_id, clip: Box::new(clip), placement }, &mut placed)?;
    out.rippled |= placed.rippled;
    out.blocked.append(&mut placed.blocked);
    out.created.push(placed.first());
    out.created.push(inner_id);
    out.created.extend(made.created);
    out.notes.extend(made.notes.into_iter().chain(placed.notes));
    mark_track(p, track_id);
    Ok(())
}

pub(super) fn set_text(p: &mut Project, id: Id, text: &str, layer: Option<Id>, out: &mut Outcome) -> EditResult<()> {
    let c = get(p, id)?;
    open_track(p, locate(p, id)?.track)?;
    let Some(s) = p.title_of(&c) else {
        if c.text().is_none() || layer.is_some_and(|l| l != id) {
            return invalid("This clip is not a title. Choose a title or a text clip.");
        }
        return super::run(p, &Command::SetParam { clip: id, path: "content.text".into(), value: Value::from(text) }, out);
    };
    let words = first_text(s.clips().map(|(_, c)| c));
    // Earlier versions cut the name after 40 letters.
    let (sid, was) = (s.id, [label(words.clone()), first_line(&words).chars().take(40).collect()]);
    let first = s.clips().map(|(_, c)| c).find(|c| c.text().is_some()).map(|c| c.id);
    let target = match layer {
        Some(l) => s.find_clip(l).filter(|(_, c)| c.text().is_some()).map(|(_, c)| c.id).ok_or(EditError::NotFound { what: "text layer in this title", id: l })?,
        None => first.ok_or_else(|| EditError::Invalid("This title has no text layer.".into()))?,
    };
    super::run(p, &Command::SetParam { clip: target, path: "content.text".into(), value: Value::from(text) }, out)?;
    super::clip(p, target)?.name = label(Some(text.to_string()));
    // The name on the timeline follows the words as long as nobody gave the title a name of its own.
    let now = p.sequence(sid).map(|s| label(first_text(s.clips().map(|(_, c)| c)))).unwrap_or_default();
    let named: Vec<Id> = p.sequences.iter().flat_map(|q| q.clips()).filter(|(t, o)| !t.locked && was.contains(&o.name) && o.content == c.content).map(|(_, o)| o.id).collect();
    for o in named {
        super::clip(p, o)?.name = now.clone();
    }
    let s = seq(p, sid)?;
    if was.contains(&s.name) {
        s.name = now;
    }
    name_layers(s);
    Ok(())
}

/// Gives a copied title layers of its own, so that a change to the copy leaves the first one alone.
pub(super) fn own(p: &mut Project, c: &mut Clip) -> EditResult<()> {
    if let Content::Sequence { sequence } = c.content
        && let Some(name) = p.sequence(sequence).filter(|s| s.title).map(|s| s.name.clone())
    {
        c.content = Content::Sequence { sequence: super::duplicate(p, sequence, Some(name))? };
    }
    Ok(())
}

/// Titles that no clip shows any more are removed with their layers. The open sequence always stays.
pub(super) fn drop_unused(p: &mut Project) {
    while p.sequences.iter().any(|s| s.title) {
        let used: BTreeSet<Id> = p.sequences.iter().flat_map(|s| s.nested()).collect();
        let (count, open) = (p.sequences.len(), p.active_sequence);
        p.sequences.retain(|s| !s.title || s.id == open || used.contains(&s.id));
        if p.sequences.len() == count {
            break;
        }
    }
}

pub(super) fn unnest(p: &mut Project, id: Id, out: &mut Outcome) -> EditResult<()> {
    let (l, c) = (locate(p, id)?, get(p, id)?);
    let Content::Sequence { sequence: inner_id } = c.content else { return invalid("This clip is not a compound clip or a title.") };
    let inner = p.sequence(inner_id).ok_or(EditError::NotFound { what: "sequence", id: inner_id })?.clone();
    let rate = l.rate;
    if inner.settings.rate != rate {
        return invalid("The clips inside have another frame rate than this sequence, so they cannot be put back frame by frame.");
    }
    let hosts: Vec<(Id, TrackKind, Arc<Clip>)> = with_links(p, &[id], true)?.into_iter().filter_map(|i| Some((locate(p, i).ok()?, get(p, i).ok()?))).filter(|(_, o)| o.content == c.content).map(|(l, o)| (l.track, l.kind, o)).collect();
    if hosts.iter().any(|(_, _, o)| !o.speed.is_normal()) {
        return invalid("Set the speed of the clip back to normal first. Then its clips can be put back.");
    }
    let mut items: Vec<(Id, Clip)> = vec![];
    let mut cuts: Vec<(Id, Transition)> = vec![];
    let mut lost = false;
    for (host_track, kind, host) in &hosts {
        let (a, b) = (host.start, host.end());
        let offset = a - rate.frames(host.src_in);
        let role = track(p, *host_track)?.role;
        open_track(p, *host_track)?.clips.retain(|x| x.id != host.id);
        lost |= !host.transform.is_empty() || !host.effects.is_empty() || !host.masks.is_empty() || host.blend != Blend::Normal || !host.audio.params.is_empty() || !host.audio.effects.is_empty();
        let mut last = *host_track;
        for (i, t) in inner.tracks_of(*kind).filter(|t| !t.clips.is_empty() && !t.hidden && !t.muted).enumerate() {
            if i > 0 {
                let list: Vec<Arc<Track>> = p.sequence(l.sequence).into_iter().flat_map(|s| s.tracks_of(*kind)).cloned().collect();
                let at = list.iter().position(|x| x.id == last).map_or(list.len(), |x| x + 1);
                let mine = |x: &Arc<Track>| items.iter().filter(|(on, _)| *on == x.id).all(|(_, n)| n.end() <= a || n.start >= b);
                last = match list.get(at).filter(|x| !x.locked && x.is_free(a, b, &[]) && mine(x)) {
                    Some(x) => x.id,
                    None => add_track(p, l.sequence, *kind, None, Some(at), role)?,
                };
            }
            let mut whole = BTreeSet::new();
            for x in &t.clips {
                let mut n = (**x).clone();
                n.start += offset;
                if n.end() <= a || n.start >= b {
                    continue;
                }
                let full = n.start >= a && n.end() <= b;
                let (head, tail) = ((a - n.start).max(0), (b - n.end()).min(0));
                if head > 0 {
                    move_head(&mut n, rate, head);
                }
                if tail < 0 {
                    move_tail(&mut n, rate, tail);
                }
                if full {
                    whole.insert(n.id);
                }
                items.push((last, n));
            }
            let kept = |side: Option<Id>| side.is_none_or(|s| whole.contains(&s));
            cuts.extend(t.transitions.iter().filter(|x| kept(x.left) && kept(x.right)).map(|x| (last, x.clone())));
        }
    }
    if lost {
        out.notes.push("The clip had settings of its own, such as position or effects. They do not go over to the clips that were inside.".into());
    }
    // Everything that is put back gets ids of its own, because the clips inside may stay in use elsewhere.
    let ids: BTreeMap<Id, Id> = items.iter().map(|(_, n)| (n.id, p.new_id())).collect();
    let mut clips: Vec<Clip> = items.iter().map(|(_, n)| n.clone()).collect();
    new_group_ids(p, &mut clips);
    for (n, (on, _)) in clips.into_iter().zip(&items) {
        let mut n = n;
        n.id = ids[&n.id];
        n.parent = n.parent.and_then(|q| ids.get(&q).copied());
        n.masks.retain_mut(|m| match &mut m.shape {
            MaskShape::Matte { clip, .. } => ids.get(clip).map(|new| *clip = *new).is_some(),
            _ => true,
        });
        own(p, &mut n)?;
        clear(p, *on, n.start, n.end(), &[])?;
        out.created.push(n.id);
        insert_sorted(open_track(p, *on)?, n);
    }
    for (on, mut x) in cuts {
        x.id = p.new_id();
        x.left = x.left.and_then(|i| ids.get(&i).copied());
        x.right = x.right.and_then(|i| ids.get(&i).copied());
        open_track(p, on)?.transitions.push(x);
    }
    Ok(())
}

/// True when these clips can become one title that looks the same as they do now.
fn fits(s: &Sequence, video: &[&Arc<Track>], set: &[(usize, &Arc<Clip>)]) -> bool {
    let has = |id: Id| set.iter().any(|(_, c)| c.id == id);
    let plain = |c: &Clip| {
        c.is_title_layer()
            && c.enabled
            && c.blend == Blend::Normal
            && !c.three_d
            && c.graph.is_none()
            && c.link.is_none()
            && c.speed.is_normal()
            && c.parent.is_none_or(has)
            && c.masks.iter().all(|m| !matches!(m.shape, MaskShape::Matte { clip, .. } if !has(clip)))
    };
    if set.len() < 2 || !set.iter().all(|(_, c)| plain(c)) || !set.iter().any(|(_, c)| c.is_text()) {
        return false;
    }
    let (low, high) = (set.iter().map(|x| x.0).min().unwrap_or(0), set.iter().map(|x| x.0).max().unwrap_or(0));
    let (from, to) = (set.iter().map(|x| x.1.start).min().unwrap_or(0), set.iter().map(|x| x.1.end()).max().unwrap_or(0));
    // Others that name a layer as their parent or matte would lose it.
    let named = |c: &Clip| c.parent.is_some_and(has) || c.masks.iter().any(|m| matches!(m.shape, MaskShape::Matte { clip, .. } if has(clip)));
    if s.clips().any(|(_, c)| !has(c.id) && named(c)) {
        return false;
    }
    (low..=high).all(|i| {
        let t = video[i];
        let alone = t.clips.iter().filter(|c| c.start < to && c.end() > from).all(|c| has(c.id));
        let used = t.clips.iter().any(|c| has(c.id));
        let cut_off = t.transitions.iter().any(|x| matches!((x.left, x.right), (Some(a), Some(b)) if has(a) != has(b)));
        used && alone && !cut_off && !t.locked && !t.hidden
    })
}

/// Finds titles that lie as several clips on tracks above each other, as earlier versions made them, and gathers each into
/// one clip: clips of one group, or text and shapes that start and end together, on neighbouring tracks with nothing else
/// in their time. Only titles that look the same afterwards are taken. Tracks that held nothing else are removed.
/// Returns one command, which is one undo step, or nothing when there is nothing to gather.
pub fn gather_titles(project: &Project, sequence: Id) -> Vec<Command> {
    let Some(s) = project.sequence(sequence) else { return vec![] };
    let video: Vec<&Arc<Track>> = s.tracks_of(TrackKind::Video).collect();
    if video.iter().any(|t| t.solo) {
        return vec![];
    }
    let mut sets: Vec<Vec<(usize, &Arc<Clip>)>> = vec![];
    let mut groups: BTreeMap<Id, Vec<(usize, &Arc<Clip>)>> = BTreeMap::new();
    let mut spans: BTreeMap<(i64, i64), Vec<(usize, &Arc<Clip>)>> = BTreeMap::new();
    for (i, t) in video.iter().enumerate() {
        for c in &t.clips {
            match c.group {
                Some(g) => groups.entry(g).or_default().push((i, c)),
                None => spans.entry((c.start, c.end())).or_default().push((i, c)),
            }
        }
    }
    for (g, set) in groups {
        let everywhere = s.clips().filter(|(_, c)| c.group == Some(g)).count();
        if everywhere == set.len() && fits(s, &video, &set) {
            sets.push(set);
        }
    }
    for set in spans.into_values() {
        // Layers of one title lie on tracks next to each other.
        let mut run: Vec<(usize, &Arc<Clip>)> = vec![];
        for x in set {
            if run.last().is_some_and(|l| x.0 != l.0 + 1) {
                let done = std::mem::take(&mut run);
                if fits(s, &video, &done) {
                    sets.push(done);
                }
            }
            run.push(x);
        }
        if fits(s, &video, &run) {
            sets.push(run);
        }
    }
    sets.sort_by_key(|set| set.iter().map(|x| x.1.start).min());
    let mut copy = project.clone();
    let mut commands = vec![];
    for set in &sets {
        let c = Command::Nest { ids: set.iter().map(|x| x.1.id).collect(), name: String::new(), title: true };
        if super::apply(&mut copy, &c).is_ok() {
            commands.push(c);
        }
    }
    let after = copy.sequence(sequence);
    let emptied = video.iter().filter(|t| !t.clips.is_empty() && !t.locked && after.and_then(|a| a.track(t.id)).is_some_and(|a| a.clips.is_empty()));
    commands.extend(emptied.map(|t| Command::RemoveTrack { id: t.id }));
    if commands.is_empty() {
        return vec![];
    }
    let count = commands.iter().filter(|c| matches!(c, Command::Nest { .. })).count();
    vec![Command::Batch { label: if count == 1 { "Gather one title".into() } else { format!("Gather {count} titles") }, commands }]
}
