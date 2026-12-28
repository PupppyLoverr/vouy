use crate::captions;
use crate::edit::*;
use crate::editor::{EditError, EditResult, Outcome};
use crate::model::*;
use crate::registry::{self, Def, ParamDef};
use crate::time::Rate;
use crate::value::{Param, ParamMap, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

mod papers;
mod ripple;
mod scenes;
mod titles;

pub use scenes::propose_scenes;
pub use titles::gather_titles;
pub(crate) use papers::mend as mend_papers;

use ripple::{extract, resize, ripple};

fn invalid<T>(m: impl Into<String>) -> EditResult<T> {
    Err(EditError::Invalid(m.into()))
}

fn seq(p: &mut Project, id: Id) -> EditResult<&mut Sequence> {
    p.sequences.iter_mut().find(|s| s.id == id).map(Arc::make_mut).ok_or(EditError::NotFound { what: "sequence", id })
}

fn track(p: &mut Project, id: Id) -> EditResult<&mut Track> {
    for s in &mut p.sequences {
        if s.tracks.iter().any(|t| t.id == id) {
            return Ok(Arc::make_mut(Arc::make_mut(s).tracks.iter_mut().find(|t| t.id == id).unwrap()));
        }
    }
    Err(EditError::NotFound { what: "track", id })
}

fn open_track(p: &mut Project, id: Id) -> EditResult<&mut Track> {
    let t = track(p, id)?;
    if t.locked { Err(EditError::Locked(t.name.clone())) } else { Ok(t) }
}

#[derive(Clone, Copy, Debug)]
struct Loc {
    sequence: Id,
    track: Id,
    kind: TrackKind,
    rate: Rate,
}

fn locate(p: &Project, id: Id) -> EditResult<Loc> {
    p.find_clip(id).map(|(s, t, _)| Loc { sequence: s.id, track: t.id, kind: t.kind, rate: s.settings.rate }).ok_or(EditError::NotFound { what: "clip", id })
}

fn get(p: &Project, id: Id) -> EditResult<Arc<Clip>> {
    p.find_clip(id).map(|(_, _, c)| c.clone()).ok_or(EditError::NotFound { what: "clip", id })
}

fn clip(p: &mut Project, id: Id) -> EditResult<&mut Clip> {
    let l = locate(p, id)?;
    let t = open_track(p, l.track)?;
    Ok(Arc::make_mut(t.clips.iter_mut().find(|c| c.id == id).unwrap()))
}

fn track_rate(p: &Project, track: Id) -> EditResult<(Id, Rate)> {
    p.sequences.iter().find(|s| s.track(track).is_some()).map(|s| (s.id, s.settings.rate)).ok_or(EditError::NotFound { what: "track", id: track })
}

/// Adds clips that share a link with the given ones.
fn with_links(p: &Project, ids: &[Id], linked: bool) -> EditResult<Vec<Id>> {
    let mut out: Vec<Id> = vec![];
    for id in ids {
        let (s, _, c) = p.find_clip(*id).ok_or(EditError::NotFound { what: "clip", id: *id })?;
        if !out.contains(id) {
            out.push(*id);
        }
        if linked && let Some(l) = c.link {
            for (_, o) in s.clips() {
                if o.link == Some(l) && !out.contains(&o.id) {
                    out.push(o.id);
                }
            }
        }
    }
    Ok(out)
}

/// False for source times that no clip can have, and for what is not a number.
pub(crate) fn in_reach(seconds: f64) -> bool {
    seconds.abs() <= MAX_SECONDS
}

/// Keeps a frame number where sums with it cannot overflow.
fn near(frame: i64) -> i64 {
    frame.clamp(-MAX_FRAMES, MAX_FRAMES)
}

fn insert_sorted(t: &mut Track, c: Clip) {
    let i = t.clips.partition_point(|o| o.start < c.start);
    t.clips.insert(i, Arc::new(c));
}

/// Moves the head of a clip by `delta` frames, keeping the picture in place in time.
fn move_head(c: &mut Clip, rate: Rate, delta: i64) {
    // A speed curve goes on before the first frame as it is drawn, so its share is measured and not guessed from the edge.
    let curve = !c.speed.freeze && !c.speed.reverse && c.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty());
    let span = if curve { c.source_span(rate) } else { 0.0 };
    if !c.speed.reverse && !curve {
        let m = c.time_map(rate);
        c.src_in = (c.src_in + m.at(delta as f64) - m.at(0.0)).max(0.0);
    }
    c.start += delta;
    c.duration -= delta;
    c.shift_keys(-delta);
    if curve {
        c.src_in = (c.src_in + span - c.source_span(rate)).max(0.0);
    }
}

fn move_tail(c: &mut Clip, rate: Rate, delta: i64) {
    if c.speed.reverse && !c.speed.freeze {
        let span = c.source_span(rate);
        c.duration += delta;
        c.src_in = (c.src_in + span - c.source_span(rate)).max(0.0);
    } else {
        c.duration += delta;
    }
}

/// How far the head and the tail can grow before the source runs out.
fn handles(p: &Project, c: &Clip, rate: Rate) -> (i64, i64) {
    const FREE: i64 = i64::MAX / 4;
    let Some(total) = p.source_duration(&c.content) else { return (FREE, FREE) };
    if c.speed.freeze {
        return (FREE, FREE);
    }
    let m = c.time_map(rate);
    let slack = 0.5 / rate.fps();
    let before = (c.src_in + slack).max(0.0);
    let after = (total - c.src_in - c.source_span(rate) + slack).max(0.0);
    if let Some(r) = c.speed.ramp.as_ref().filter(|r| !r.keys.is_empty()) {
        // The curve goes on past the edges, faster or slower than at them.
        let room = |budget: f64, tail: bool| {
            let (mut used, mut n) = (0.0, 0);
            while n < MAX_CURVE_FRAMES {
                let f = if tail { c.duration + n } else { -1 - n };
                used += r.at(f as f64 + 0.5, rate.fps()).num().clamp(0.0, 100.0) / rate.fps();
                if used > budget {
                    break;
                }
                n += 1;
            }
            n
        };
        return if c.speed.reverse { (room(after, false), room(before, true)) } else { (room(before, false), room(after, true)) };
    }
    let (head_rate, tail_rate) = (m.rate_at(0.0).abs().max(1e-3), m.rate_at((c.duration - 1) as f64).abs().max(1e-3));
    let f = |s: f64, r: f64| ((s / r * rate.fps()).floor() as i64).min(FREE);
    if c.speed.reverse { (f(after, head_rate), f(before, tail_rate)) } else { (f(before, head_rate), f(after, tail_rate)) }
}

/// Cuts a clip in two at a sequence frame. Returns the right half.
fn cut(c: &mut Clip, rate: Rate, frame: i64, new_id: Id) -> Clip {
    let at = frame - c.start;
    let mut right = c.clone();
    right.id = new_id;
    right.cut_from = Some((c.pattern(), c.before() + at));
    right.each_params(|m| m.values_mut().filter(|p| p.expr.is_some()).for_each(|p| p.from += at));
    move_head(&mut right, rate, at);
    move_tail(c, rate, frame - c.end());
    c.audio.params.remove("fade_out");
    right.audio.params.remove("fade_in");
    if matches!(&c.content, Content::Generator { .. }) {
        c.params.remove("anim_out");
        right.params.remove("anim_in");
    }
    if let (Content::Caption { words: l }, Content::Caption { words: r }) = (&mut c.content, &mut right.content) {
        let t = rate.seconds(at);
        l.retain(|w| w.start < t);
        r.retain(|w| w.start >= t);
        for w in r.iter_mut() {
            w.start -= t;
            w.end -= t;
        }
        let text = |w: &[Word]| w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        if !l.is_empty() && !r.is_empty() {
            let (lt, rt) = (text(l), text(r));
            c.params.insert("text".into(), Param::from(lt));
            right.params.insert("text".into(), Param::from(rt));
        }
    }
    right
}

/// Gives effects and masks ids of their own, after a clip was copied.
pub(crate) fn fresh_ids(p: &mut Project, c: &mut Clip) {
    for e in c.effects.iter_mut().chain(c.audio.effects.iter_mut()) {
        e.id = p.new_id();
    }
    let mut masks = BTreeMap::new();
    for m in &mut c.masks {
        let id = p.new_id();
        masks.insert(m.id, id);
        m.id = id;
    }
    for e in &mut c.effects {
        e.masks = e.masks.iter().filter_map(|m| masks.get(m).copied()).collect();
    }
}

/// Frees `[from, to)` on a track. A clip that lies across it becomes two: the second one is returned with the link of the
/// first, for `cut_apart`.
pub(crate) fn clear(p: &mut Project, track_id: Id, from: i64, to: i64, keep: &[Id]) -> EditResult<Vec<(Id, Id)>> {
    let mut halves = vec![];
    if to <= from {
        return Ok(halves);
    }
    let (_, rate) = track_rate(p, track_id)?;
    let hit: Vec<Arc<Clip>> = track(p, track_id)?.clips.iter().filter(|c| !keep.contains(&c.id) && c.start < to && c.end() > from).cloned().collect();
    for c in hit {
        if c.start < from && c.end() > to {
            let id = p.new_id();
            let t = open_track(p, track_id)?;
            let i = t.clips.iter().position(|o| o.id == c.id).unwrap();
            let left = Arc::make_mut(&mut t.clips[i]);
            let mut right = cut(left, rate, to, id);
            halves.extend(right.link.take().map(|l| (l, id)));
            move_tail(left, rate, from - to);
            fresh_ids(p, &mut right);
            titles::own(p, &mut right)?;
            let t = open_track(p, track_id)?;
            for tr in &mut t.transitions {
                if tr.left == Some(c.id) {
                    tr.left = Some(id);
                }
            }
            t.clips.insert(i + 1, Arc::new(right));
        } else {
            let t = open_track(p, track_id)?;
            let i = t.clips.iter().position(|o| o.id == c.id).unwrap();
            if c.start >= from && c.end() <= to {
                t.clips.remove(i);
            } else if c.start < from {
                move_tail(Arc::make_mut(&mut t.clips[i]), rate, from - c.end());
            } else {
                move_head(Arc::make_mut(&mut t.clips[i]), rate, to - c.start);
            }
        }
    }
    Ok(halves)
}

/// Links the second halves of clips that were linked before a stretch was taken out of them, and with them what lies wholly
/// behind the stretch. What stands alone there has no link.
pub(crate) fn cut_apart(p: &mut Project, halves: &[(Id, Id)], frame: i64) {
    let links: BTreeSet<Id> = halves.iter().map(|h| h.0).collect();
    for l in links {
        let new: Vec<Id> = halves.iter().filter(|h| h.0 == l).map(|h| h.1).collect();
        let Some(s) = p.sequences.iter().find(|s| s.find_clip(new[0]).is_some()) else { continue };
        let behind = s.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.clips).filter(|c| c.link == Some(l) && c.start >= frame).map(|c| c.id);
        let all: Vec<Id> = new.iter().copied().chain(behind).collect();
        if all.len() > 1 {
            relink(p, &all);
        }
    }
}

pub(crate) fn relink(p: &mut Project, ids: &[Id]) {
    let n = p.new_id();
    for id in ids {
        if let Ok(c) = clip(p, *id) {
            c.link = Some(n);
        }
    }
}

fn split_track_at(p: &mut Project, track_id: Id, frame: i64) -> EditResult<Option<Id>> {
    let (_, rate) = track_rate(p, track_id)?;
    let Some(id) = track(p, track_id)?.clip_at(frame).filter(|c| c.start < frame).map(|c| c.id) else { return Ok(None) };
    let new = p.new_id();
    let t = open_track(p, track_id)?;
    let i = t.clips.iter().position(|c| c.id == id).unwrap();
    let mut right = cut(Arc::make_mut(&mut t.clips[i]), rate, frame, new);
    fresh_ids(p, &mut right);
    titles::own(p, &mut right)?;
    let t = open_track(p, track_id)?;
    t.clips.insert(i + 1, Arc::new(right));
    for tr in &mut t.transitions {
        if tr.left == Some(id) {
            tr.left = Some(new);
        }
    }
    Ok(Some(new))
}

/// Cuts tracks at a frame. What was linked stays linked on each side of the cut, but not across it.
fn split_tracks(p: &mut Project, tracks: impl IntoIterator<Item = Id>, frame: i64) -> EditResult<Vec<Id>> {
    let mut links: BTreeMap<Id, Id> = BTreeMap::new();
    let mut made = vec![];
    for t in tracks {
        let Some(new) = split_track_at(p, t, frame)? else { continue };
        if let Some(l) = get(p, new)?.link {
            let n = *links.entry(l).or_insert_with(|| p.new_id());
            clip(p, new)?.link = Some(n);
        }
        made.push(new);
    }
    if let Some(first) = made.first().filter(|_| !links.is_empty()) {
        let s = locate(p, *first)?.sequence;
        let behind: Vec<(Id, Id)> = p.sequence(s).into_iter().flat_map(|s| s.tracks.iter().filter(|t| !t.locked)).flat_map(|t| &t.clips).filter(|c| c.start >= frame).filter_map(|c| Some((c.id, *links.get(&c.link?)?))).collect();
        for (id, n) in behind {
            clip(p, id)?.link = Some(n);
        }
    }
    Ok(made)
}

/// Puts right what a change leaves behind: titles that no clip shows, parents that are gone, transitions that no longer sit
/// on a cut or no longer fit.
pub(crate) fn tidy(p: &mut Project) {
    tidy_since(p, &[]);
}

/// `tidy` for a film that was tidy when its sequences were `before`. What is still the same as then is not looked at, so a
/// step of a drag costs nothing for the scenes it leaves alone.
fn tidy_since(p: &mut Project, before: &[Arc<Sequence>]) {
    if p.sequences.len() != before.len() || p.sequences.iter().zip(before).any(|(a, b)| !Arc::ptr_eq(a, b)) {
        titles::drop_unused(p);
    }
    let old: BTreeMap<Id, &Arc<Sequence>> = before.iter().map(|s| (s.id, s)).collect();
    for s in &mut p.sequences {
        let was = old.get(&s.id);
        if was.is_some_and(|b| Arc::ptr_eq(b, s)) {
            continue;
        }
        let_go(s);
        for i in 0..s.tracks.len() {
            let t = &s.tracks[i];
            if was.and_then(|b| b.tracks.iter().find(|o| o.id == t.id)).is_some_and(|b| Arc::ptr_eq(b, t)) {
                continue;
            }
            let (sorted, cuts) = (t.clips.is_sorted_by_key(|c| c.start), kept(t));
            if sorted && cuts.is_none() {
                continue;
            }
            let t = Arc::make_mut(&mut Arc::make_mut(s).tracks[i]);
            t.clips.sort_by_key(|c| c.start);
            if let Some(cuts) = cuts {
                t.transitions = cuts;
            }
        }
    }
    if let Some(papers) = &p.papers
        && let Some(right) = crate::papers::repaired(papers, p)
    {
        p.papers = Some(Arc::new(right)).filter(|x| !x.is_empty());
    }
}

/// The transitions of a track without the ones that sit on no cut, and none longer than its clips allow. None when all are
/// right as they are.
fn kept(t: &Track) -> Option<Vec<Transition>> {
    if t.transitions.is_empty() {
        return None;
    }
    let clips: HashMap<Id, &Arc<Clip>> = t.clips.iter().map(|c| (c.id, c)).collect();
    let fit = |tr: &Transition| -> Option<(Option<Id>, Option<Id>, i64)> {
        let find = |id: Option<Id>| id.and_then(|id| clips.get(&id).copied());
        let (l, r) = (find(tr.left), find(tr.right));
        let room = match (l, r) {
            (Some(l), Some(r)) if l.end() != r.start => return None,
            (Some(l), Some(r)) => {
                let m = l.duration.min(r.duration);
                if tr.align == Align::Center { m.saturating_mul(2) } else { m }
            }
            (Some(c), None) | (None, Some(c)) => c.duration,
            (None, None) => return None,
        };
        Some((l.map(|c| c.id), r.map(|c| c.id), tr.duration.clamp(1, room.max(1))))
    };
    let right = t.transitions.iter().all(|tr| fit(tr) == Some((tr.left, tr.right, tr.duration)));
    (!right).then(|| t.transitions.iter().filter_map(|tr| fit(tr).map(|(left, right, duration)| Transition { left, right, duration, ..tr.clone() })).collect())
}

/// Forgets parents and mattes that are not in the sequence any more.
fn let_go(s: &mut Arc<Sequence>) {
    fn named(c: &Clip) -> impl Iterator<Item = Id> + '_ {
        c.parent.into_iter().chain(c.masks.iter().filter_map(|m| if let MaskShape::Matte { clip, .. } = m.shape { Some(clip) } else { None }))
    }
    if s.clips().all(|(_, c)| named(c).next().is_none()) {
        return;
    }
    let there: BTreeSet<Id> = s.clips().map(|(_, c)| c.id).collect();
    let lost = |c: &Clip, id: Id| id == c.id || !there.contains(&id);
    if !s.clips().any(|(_, c)| named(c).any(|id| lost(c, id))) {
        return;
    }
    for t in &mut Arc::make_mut(s).tracks {
        if !t.clips.iter().any(|c| named(c).any(|id| lost(c, id))) {
            continue;
        }
        for c in Arc::make_mut(t).clips.iter_mut().filter(|c| named(c).any(|id| lost(c, id))) {
            let c = Arc::make_mut(c);
            let me = c.clone();
            c.parent = c.parent.filter(|q| !lost(&me, *q));
            c.masks.retain(|m| !matches!(m.shape, MaskShape::Matte { clip, .. } if lost(&me, clip)));
            c.effects.iter_mut().for_each(|e| e.masks.retain(|m| c.masks.iter().any(|o| o.id == *m)));
        }
    }
}

/// Puts right what earlier versions could leave in a project: ids that were used twice, and names of things that are gone.
pub(crate) fn mend(p: &mut Project) {
    let used = p.sequences.iter().flat_map(|s| s.markers.iter().map(|m| m.id).chain(s.notes.iter().map(|n| n.id)).chain(s.clips().flat_map(|(_, c)| c.link.into_iter().chain(c.group))).chain(scenes::ids(s))).max().unwrap_or(0);
    p.next_id = p.next_id.max(used.saturating_add(1));
    for s in p.sequences.iter_mut().filter(|s| !s.scenes.is_empty() || !s.chapters.is_empty()) {
        let mut fixed = (**s).clone();
        scenes::mend(&mut fixed);
        if fixed != **s {
            *s = Arc::new(fixed);
        }
    }
    let bins: BTreeSet<Id> = p.bins.iter().map(|b| b.id).collect();
    p.bins.iter_mut().for_each(|b| b.parent = b.parent.filter(|q| bins.contains(q)));
    for m in p.media.iter_mut().filter(|m| m.bin.is_some_and(|b| !bins.contains(&b))) {
        Arc::make_mut(m).bin = None;
    }
    let mut seen = BTreeSet::new();
    let mut twice = vec![];
    for (_, c) in p.sequences.iter().flat_map(|s| s.clips()) {
        let ids: Vec<Id> = c.effects.iter().chain(&c.audio.effects).map(|e| e.id).chain(c.masks.iter().map(|m| m.id)).collect();
        if ids.iter().any(|id| !seen.insert(*id)) {
            twice.push(c.id);
        }
    }
    for id in twice {
        let Some((s, t, c)) = p.find_clip(id).map(|(s, t, c)| (s.id, t.id, (**c).clone())) else { continue };
        let mut c = c;
        fresh_ids(p, &mut c);
        if let Some(o) = seq(p, s).ok().and_then(|s| s.tracks.iter_mut().find(|o| o.id == t)).and_then(|t| Arc::make_mut(t).clips.iter_mut().find(|o| o.id == id)) {
            *o = Arc::new(c);
        }
    }
    papers::mend(p);
    tidy(p);
}

/// Refuses a matte that is not another clip of the same sequence.
fn check_matte(p: &Project, on: Id, shape: &MaskShape) -> EditResult<()> {
    if let MaskShape::Matte { clip, .. } = shape {
        let (a, b) = (locate(p, on)?, locate(p, *clip)?);
        if a.sequence != b.sequence || *clip == on {
            return invalid("A matte must be another clip in the same sequence.");
        }
    }
    Ok(())
}

fn accepts(p: &Project, kind: TrackKind, content: &Content) -> EditResult<()> {
    let media = |id: Id| p.media(id).ok_or(EditError::NotFound { what: "media item", id });
    let ok = match (kind, content) {
        (TrackKind::Caption, Content::Caption { .. }) => true,
        (TrackKind::Caption, _) | (_, Content::Caption { .. }) => false,
        (TrackKind::Video, Content::Media { media: m }) => media(*m)?.kind != MediaKind::Audio,
        (TrackKind::Audio, Content::Media { media: m }) => media(*m)?.info.has_audio,
        (_, Content::Sequence { sequence }) => p.sequence(*sequence).map(|_| true).ok_or(EditError::NotFound { what: "sequence", id: *sequence })?,
        (_, Content::Multicam { multicam, angle }) => {
            let m = p.multicam(*multicam).ok_or(EditError::NotFound { what: "multicam", id: *multicam })?;
            if *angle >= m.angles.len() {
                return invalid(format!("'{}' has {} angles, so angle {angle} does not exist. Angles count from 0.", m.name, m.angles.len()));
            }
            true
        }
        (TrackKind::Video, Content::Generator { kind }) => {
            if registry::generator(kind).is_none() {
                return invalid(format!("'{kind}' is not a generator. {}", registry::suggest(kind, &registry::GENERATORS)));
            }
            true
        }
        (TrackKind::Video, _) => true,
        (TrackKind::Audio, _) => false,
    };
    if ok { Ok(()) } else { invalid(format!("A {kind:?} track cannot hold that kind of clip.").replace("Video", "video").replace("Audio", "sound").replace("Caption", "caption")) }
}

fn guard_nesting(p: &Project, sequence: Id, content: &Content) -> EditResult<()> {
    match content {
        Content::Sequence { sequence: inner } if p.contains_sequence(*inner, sequence) => invalid("A sequence cannot be placed inside itself."),
        _ => Ok(()),
    }
}

/// Puts finished clips on tracks. All of them land at their own start.
fn place(p: &mut Project, sequence: Id, mut items: Vec<(Id, Clip)>, placement: Placement, out: &mut Outcome) -> EditResult<()> {
    let ids: Vec<Id> = items.iter().map(|(_, c)| c.id).collect();
    let (from, to) = (items.iter().map(|(_, c)| c.start).min().unwrap_or(0), items.iter().map(|(_, c)| c.end()).max().unwrap_or(0));
    let targets: BTreeSet<Id> = items.iter().map(|(t, _)| *t).collect();
    for t in &targets {
        open_track(p, *t)?;
    }
    if items.iter().enumerate().any(|(i, (t, c))| items[..i].iter().any(|(u, o)| t == u && c.start < o.end() && c.end() > o.start)) {
        return invalid("The clips would land on top of each other.");
    }
    match placement {
        Placement::Append => {
            let end = targets.iter().filter_map(|t| track(p, *t).ok()?.clips.last().map(|c| c.end())).max().unwrap_or(0);
            items.iter_mut().for_each(|(_, c)| c.start += end - from);
        }
        Placement::Insert => {
            ripple::open(p, sequence, from, to - from, &targets.iter().copied().collect::<Vec<_>>(), &ids, out)?;
        }
        Placement::Strict => {
            for (t, c) in &items {
                let tr = track(p, *t)?;
                if let Some(o) = tr.clips.iter().find(|o| o.start < c.end() && o.end() > c.start) {
                    return Err(EditError::Occupied { track: tr.name.clone(), clip: o.name.clone() });
                }
            }
        }
        _ => {}
    }
    let mut halves = vec![];
    for (t, c) in &items {
        halves.extend(clear(p, *t, c.start, c.end(), &ids)?);
    }
    cut_apart(p, &halves, to);
    for (t, c) in items {
        insert_sorted(open_track(p, t)?, c);
    }
    Ok(())
}

fn clean_params(def: &Def, map: &ParamMap) -> EditResult<ParamMap> {
    let mut out = ParamMap::new();
    for (k, v) in map {
        let d = def.param(k).ok_or_else(|| {
            EditError::Invalid(format!("'{}' has no setting '{k}'. It has: {}.", def.kind, def.params.iter().map(|p| p.key).collect::<Vec<_>>().join(", ")))
        })?;
        let mut q = v.clone();
        q.value = d.check(q.value).map_err(EditError::Invalid)?;
        for key in &mut q.keys {
            key.v = d.check(key.v.clone()).map_err(EditError::Invalid)?;
            key.t = near(key.t);
        }
        if !q.keys.is_empty() && !d.can_animate() {
            return invalid(format!("'{k}' cannot be animated."));
        }
        if let Some(e) = &q.expr {
            crate::expr::check(e).map_err(EditError::Invalid)?;
        }
        q.keys.sort_by_key(|k| k.t);
        out.insert(k.clone(), q);
    }
    Ok(out)
}

fn content_def(content: &Content) -> Option<&'static Def> {
    match content {
        Content::Generator { kind } => registry::generator(kind),
        Content::Caption { .. } => registry::generator("caption"),
        Content::Camera => Some(&registry::CAMERA),
        _ => None,
    }
}

static SPEED: std::sync::LazyLock<Def> = std::sync::LazyLock::new(|| Def {
    kind: "speed",
    name: "Speed",
    category: "Clip",
    about: "",
    params: vec![ParamDef { key: "rate", name: "Speed", kind: registry::ParamKind::Number { default: 1.0, min: 0.0, max: 100.0, unit: "x" } }],
});

/// Finds the definition behind a param path.
pub fn param_def(c: &Clip, path: &str) -> EditResult<&'static ParamDef> {
    let (group, rest) = path.split_once('.').ok_or_else(|| EditError::Invalid(format!("'{path}' is not a setting path. Use a form such as transform.position or fx.12.radius.")))?;
    let by_id = |rest: &str| -> EditResult<(Id, String)> {
        let (id, key) = rest.split_once('.').ok_or_else(|| EditError::Invalid(format!("'{path}' needs an id and a setting, such as {group}.12.radius.")))?;
        Ok((id.parse().map_err(|_| EditError::Invalid(format!("'{id}' is not an id.")))?, key.into()))
    };
    let (def, key): (&'static Def, String) = match group {
        "transform" => (&registry::TRANSFORM, rest.into()),
        "audio" => (&registry::STRIP, rest.into()),
        "speed" => (&SPEED, rest.into()),
        // Clips call them params, so both names work.
        "content" | "params" => (content_def(&c.content).ok_or_else(|| EditError::Invalid("This clip has no content settings.".into()))?, rest.into()),
        "fx" | "audiofx" => {
            let (id, key) = by_id(rest)?;
            let list = if group == "fx" { &c.effects } else { &c.audio.effects };
            let e = list.iter().find(|e| e.id == id).ok_or(EditError::NotFound { what: "effect on this clip", id })?;
            (registry::effect(&e.kind).filter(|_| group == "fx").or_else(|| registry::audio_effect(&e.kind)).ok_or(EditError::Invalid(format!("Unknown effect '{}'.", e.kind)))?, key)
        }
        "mask" => {
            let (id, key) = by_id(rest)?;
            c.masks.iter().find(|m| m.id == id).ok_or(EditError::NotFound { what: "mask on this clip", id })?;
            (&registry::MASK, key)
        }
        "node" => {
            let (id, key) = by_id(rest)?;
            let n = c.graph.as_ref().and_then(|g| g.nodes.iter().find(|n| n.id == id)).ok_or(EditError::NotFound { what: "node", id })?;
            let def = match &n.kind {
                NodeKind::Effect(k) => registry::effect(k),
                NodeKind::Generator(k) => registry::generator(k),
                _ => None,
            };
            (def.ok_or_else(|| EditError::Invalid("This node has no settings here.".into()))?, key)
        }
        _ => return invalid(format!("'{group}' is not a group of settings. Use transform, content, audio, speed, fx, audiofx, mask or node.")),
    };
    def.param(&key).ok_or_else(|| EditError::Invalid(format!("There is no setting '{key}' in {}. It has: {}.", def.name, def.params.iter().map(|p| p.key).collect::<Vec<_>>().join(", "))))
}

fn param_map<'a>(c: &'a mut Clip, path: &str) -> Option<(&'a mut ParamMap, String)> {
    let (group, rest) = path.split_once('.')?;
    let by_id = |rest: &str| rest.split_once('.').and_then(|(i, k)| Some((i.parse::<Id>().ok()?, k.to_string())));
    Some(match group {
        "transform" => (&mut c.transform, rest.into()),
        "audio" => (&mut c.audio.params, rest.into()),
        "content" | "params" => (&mut c.params, rest.into()),
        "fx" => {
            let (id, k) = by_id(rest)?;
            (&mut c.effects.iter_mut().find(|e| e.id == id)?.params, k)
        }
        "audiofx" => {
            let (id, k) = by_id(rest)?;
            (&mut c.audio.effects.iter_mut().find(|e| e.id == id)?.params, k)
        }
        "mask" => {
            let (id, k) = by_id(rest)?;
            (&mut c.masks.iter_mut().find(|m| m.id == id)?.params, k)
        }
        "node" => {
            let (id, k) = by_id(rest)?;
            (&mut Arc::make_mut(c.graph.as_mut()?).nodes.iter_mut().find(|n| n.id == id)?.params, k)
        }
        _ => return None,
    })
}

/// Reads a param without changing the clip.
pub fn read_param(c: &Clip, path: &str) -> Option<Param> {
    if path == "speed.rate" {
        return Some(c.speed.ramp.clone().unwrap_or_else(|| Param::from(c.speed.rate)));
    }
    let def = param_def(c, path).ok()?;
    let mut copy = c.clone();
    let (map, key) = param_map(&mut copy, path)?;
    Some(map.get(&key).cloned().unwrap_or_else(|| Param::from(def.default_value())))
}

fn edit_param(p: &mut Project, out: &mut Outcome, id: Id, path: &str, f: impl FnOnce(&mut Param, &ParamDef) -> EditResult<()>) -> EditResult<()> {
    let def = param_def(&*get(p, id)?, path)?;
    let c = clip(p, id)?;
    if path == "speed.rate" {
        let mut q = c.speed.ramp.clone().unwrap_or_else(|| Param::from(c.speed.rate));
        f(&mut q, def)?;
        if q.keys.is_empty() {
            c.speed.rate = q.value.num().max(0.01);
            c.speed.ramp = None;
        } else {
            c.speed.ramp = Some(q);
        }
        return fit(p, id, out);
    }
    let (map, key) = param_map(c, path).ok_or_else(|| EditError::Invalid(format!("'{path}' cannot be changed here.")))?;
    let slot = map.entry(key).or_insert_with(|| Param::from(def.default_value()));
    f(slot, def)
}

fn check(def: &ParamDef, v: &Value) -> EditResult<Value> {
    def.check(v.clone()).map_err(EditError::Invalid)
}

fn strip<'a>(p: &'a mut Project, target: Target) -> EditResult<&'a mut ChannelStrip> {
    Ok(match target {
        Target::ClipAudio { id } => &mut clip(p, id)?.audio,
        Target::Track { id } => &mut track(p, id)?.channel,
        Target::Master { id } => &mut seq(p, id)?.master,
        Target::Clip { .. } => return invalid("Use set_param for picture settings of a clip."),
    })
}

/// Runs `f` on the list that holds an effect.
fn with_effects<T>(p: &mut Project, effect: Id, f: impl FnOnce(&mut Vec<Effect>, usize) -> T) -> EditResult<T> {
    let missing = Err(EditError::NotFound { what: "effect", id: effect });
    let mut spot = None;
    'find: for s in &p.sequences {
        if s.master.effects.iter().any(|e| e.id == effect) {
            spot = Some(Target::Master { id: s.id });
            break;
        }
        for t in &s.tracks {
            if t.channel.effects.iter().any(|e| e.id == effect) {
                spot = Some(Target::Track { id: t.id });
                break 'find;
            }
            for c in &t.clips {
                if c.effects.iter().any(|e| e.id == effect) {
                    spot = Some(Target::Clip { id: c.id });
                    break 'find;
                }
                if c.audio.effects.iter().any(|e| e.id == effect) {
                    spot = Some(Target::ClipAudio { id: c.id });
                    break 'find;
                }
            }
        }
    }
    let list = match spot {
        None => return missing,
        Some(Target::Clip { id }) => &mut clip(p, id)?.effects,
        Some(t) => &mut strip(p, t)?.effects,
    };
    let i = list.iter().position(|e| e.id == effect).unwrap();
    Ok(f(list, i))
}

fn with_mask<T>(p: &mut Project, mask: Id, f: impl FnOnce(&mut Clip, usize) -> T) -> EditResult<T> {
    let owner = p.sequences.iter().flat_map(|s| s.clips()).find(|(_, c)| c.masks.iter().any(|m| m.id == mask)).map(|(_, c)| c.id);
    let c = clip(p, owner.ok_or(EditError::NotFound { what: "mask", id: mask })?)?;
    let i = c.masks.iter().position(|m| m.id == mask).unwrap();
    Ok(f(c, i))
}

fn patch_mask(m: &mut Mask, patch: &MaskPatch) {
    macro_rules! set { ($($f:ident),*) => { $(if let Some(v) = &patch.$f { m.$f = v.clone(); })* } }
    set!(name, shape, mode, invert, enabled, cuts_layer);
    if let Some(v) = &patch.sure {
        m.sure = v.iter().filter(|s| s.1.is_finite()).map(|s| (near(s.0), s.1.clamp(0.0, 1.0))).collect();
        m.sure.sort_by_key(|s| s.0);
        m.sure.dedup_by_key(|s| s.0);
    }
}

/// Refuses a group that a track of this kind cannot be in.
fn check_role(kind: TrackKind, role: Option<TrackRole>) -> EditResult<()> {
    match role.filter(|r| r.kind() != kind) {
        Some(r) => invalid(format!("The group {} is for {} tracks.", r.name(), match r.kind() {
            TrackKind::Video => "video",
            TrackKind::Audio => "sound",
            TrackKind::Caption => "caption",
        })),
        None => Ok(()),
    }
}

fn add_track(p: &mut Project, sequence: Id, kind: TrackKind, name: Option<String>, index: Option<usize>, role: Option<TrackRole>) -> EditResult<Id> {
    check_role(kind, role)?;
    let id = p.new_id();
    let s = seq(p, sequence)?;
    let count = s.tracks_of(kind).count();
    let letter = match kind {
        TrackKind::Video => "V",
        TrackKind::Audio => "A",
        TrackKind::Caption => "C",
    };
    let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
        (count + 1..).map(|n| format!("{letter}{n}")).find(|n| s.tracks.iter().all(|t| t.name != *n)).unwrap()
    });
    let index = index.unwrap_or(count).min(count);
    let at = s.tracks.iter().enumerate().filter(|(_, t)| t.kind == kind).map(|(i, _)| i).nth(index).unwrap_or(s.tracks.len());
    s.tracks.insert(at, Arc::new(Track { role, ..Track::new(id, kind, name) }));
    Ok(id)
}

/// A track of this kind that is free over a span, or a new one.
fn free_track(p: &mut Project, sequence: Id, kind: TrackKind, preferred: Option<Id>) -> EditResult<Id> {
    if let Some(t) = preferred {
        let tr = track(p, t)?;
        if tr.kind != kind {
            return invalid(format!("'{}' is not a track for this kind of clip.", tr.name));
        }
        if track_rate(p, t)?.0 != sequence {
            return invalid("Picture and sound must go to the same sequence.");
        }
        return Ok(t);
    }
    let s = p.sequence(sequence).ok_or(EditError::NotFound { what: "sequence", id: sequence })?;
    let found = s.tracks_of(kind).find(|t| !t.locked).map(|t| t.id);
    match found {
        Some(t) => Ok(t),
        None => add_track(p, sequence, kind, None, None, None),
    }
}

fn shifted_track(p: &mut Project, from: Id, delta: i32) -> EditResult<Id> {
    let (sid, _) = track_rate(p, from)?;
    if delta == 0 {
        return Ok(from);
    }
    let s = p.sequence(sid).unwrap();
    let kind = s.track(from).unwrap().kind;
    let list: Vec<Id> = s.tracks_of(kind).map(|t| t.id).collect();
    let i = list.iter().position(|t| *t == from).unwrap() as i64 + delta as i64;
    if i < 0 {
        return Ok(list[0]);
    }
    if let Some(t) = list.get(i as usize) {
        return Ok(*t);
    }
    add_track(p, sid, kind, None, None, None)
}

fn new_group_ids(p: &mut Project, clips: &mut [Clip]) {
    let mut links: BTreeMap<Id, Id> = BTreeMap::new();
    let count = |l: Id, clips: &[Clip]| clips.iter().filter(|c| c.link == Some(l) || c.group == Some(l)).count();
    let olds: BTreeSet<Id> = clips.iter().flat_map(|c| [c.link, c.group]).flatten().collect();
    for old in olds {
        if count(old, clips) > 1 {
            links.insert(old, p.new_id());
        }
    }
    for c in clips {
        c.link = c.link.and_then(|l| links.get(&l).copied());
        c.group = c.group.and_then(|l| links.get(&l).copied());
        fresh_ids(p, c);
    }
}

pub(crate) fn check_speed(s: &Speed) -> EditResult<()> {
    if !(s.rate.is_finite() && s.rate > 0.0 && s.rate <= 100.0) {
        return invalid("Speed must be above 0 and at most 100. Use reverse or freeze for the rest.");
    }
    if s.ramp.as_ref().is_some_and(|r| !r.value.is_finite() || r.keys.iter().any(|k| !k.v.is_finite() || k.t != near(k.t))) {
        return invalid("The speed curve has a point that is not a usable number.");
    }
    Ok(())
}

/// Shortens a clip that would read past the end of its source.
fn fit_source(p: &Project, c: &mut Clip, rate: Rate) {
    let Some(total) = p.source_duration(&c.content).filter(|_| !c.speed.freeze) else { return };
    let most = total + 0.5 / rate.fps();
    if c.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty()) && c.src_in + c.source_span(rate) > most {
        // The curve is not equally fast everywhere, so the last frame that fits is looked for along it.
        let mut forward = c.clone();
        forward.speed.reverse = false;
        let map = forward.time_map(rate);
        let (mut fits, mut over) = (1, c.duration.max(1));
        while over - fits > 1 {
            let mid = fits + (over - fits) / 2;
            if map.at(mid as f64) > most { over = mid } else { fits = mid }
        }
        c.duration = fits;
        return;
    }
    while c.duration > 1 && c.src_in + c.source_span(rate) > most {
        let over = c.src_in + c.source_span(rate) - total;
        let r = (c.source_span(rate) / c.duration as f64).max(1e-6);
        c.duration = (c.duration - ((over / r).floor() as i64).max(1)).max(1);
    }
}

/// Clips of a sequence that read past their source, with the length that fits.
fn shorter(p: &Project, sequence: Id, rate: Rate) -> BTreeMap<Id, i64> {
    let fitted = |c: &Clip| {
        let mut n = c.clone();
        fit_source(p, &mut n, rate);
        (n.duration < c.duration).then_some((c.id, n.duration))
    };
    p.sequence(sequence).into_iter().flat_map(|s| s.clips()).filter_map(|(_, c)| fitted(c)).collect()
}

fn fit(p: &mut Project, id: Id, out: &mut Outcome) -> EditResult<()> {
    let rate = locate(p, id)?.rate;
    let mut c = (*get(p, id)?).clone();
    let was = c.duration;
    fit_source(p, &mut c, rate);
    if c.duration < was {
        out.notes.push(format!("Shortened to {} frames, the end of the source.", c.duration));
        *clip(p, id)? = c;
    }
    Ok(())
}

/// A clip as it is with another speed. It keeps its source range and changes length, unless `keep_length`.
fn sped(p: &Project, old: &Clip, rate: Rate, speed: &Speed, keep_length: bool) -> EditResult<Clip> {
    check_speed(speed)?;
    let mut c = old.clone();
    let span = if old.speed.freeze { rate.seconds(old.duration) } else { old.source_span(rate) };
    c.speed = speed.clone();
    if !keep_length && !speed.freeze {
        c.duration = match speed.ramp.as_ref().filter(|r| !r.keys.is_empty()) {
            None => near(((span / speed.rate) * rate.fps()).round().max(1.0) as i64),
            Some(r) => {
                let (mut acc, mut f) = (0.0, 0i64);
                while acc < span - 1e-9 && f < MAX_CURVE_FRAMES {
                    acc += r.at(f as f64 + 0.5, rate.fps()).num().clamp(0.0, 100.0) / rate.fps();
                    f += 1;
                    if f > old.duration * 200 + 1000 {
                        return invalid("This speed curve never reaches the end of the clip.");
                    }
                }
                f.max(1)
            }
        };
    }
    fit_source(p, &mut c, rate);
    Ok(c)
}

fn trim(p: &mut Project, id: Id, edge: Edge, to: i64, rip: bool, out: &mut Outcome) -> EditResult<i64> {
    let to = near(to);
    let l = locate(p, id)?;
    let c = get(p, id)?;
    open_track(p, l.track)?;
    let (head, tail) = handles(p, &c, l.rate);
    let t = p.sequence(l.sequence).unwrap().track(l.track).unwrap().clone();
    match edge {
        Edge::Start => {
            let mut d = to - c.start;
            let want = d;
            d = d.min(c.duration - 1).max(-head.max(0));
            if !rip {
                let wall = t.clips.iter().filter(|o| o.end() <= c.start && o.id != id).map(|o| o.end()).max().unwrap_or(0);
                d = d.max(wall - c.start);
            }
            if d > want && -d >= head {
                out.notes.push("There is no more source before this point.".into());
            }
            if rip {
                return Ok(-resize(p, l.sequence, c.end(), -d, &[l.track], &[id], out, |p, by| longer(p, id, edge, l.rate, by))?);
            }
            move_head(clip(p, id)?, l.rate, d);
            Ok(d)
        }
        Edge::End => {
            let mut d = to - c.end();
            let want = d;
            d = d.min(tail.max(0)).max(1 - c.duration);
            if !rip && let Some(wall) = t.clips.iter().filter(|o| o.start >= c.end() && o.id != id).map(|o| o.start).min() {
                d = d.min(wall - c.end());
            }
            if d < want && d >= tail {
                out.notes.push("There is no more source after this point.".into());
            }
            if rip {
                return resize(p, l.sequence, c.end(), d, &[l.track], &[id], out, |p, by| longer(p, id, edge, l.rate, by));
            }
            move_tail(clip(p, id)?, l.rate, d);
            Ok(d)
        }
    }
}

/// Makes a clip longer by `by` frames at one edge, and leaves its start where it is.
fn longer(p: &mut Project, id: Id, edge: Edge, rate: Rate, by: i64) -> EditResult<()> {
    let c = clip(p, id)?;
    match edge {
        Edge::Start => {
            let start = c.start;
            move_head(c, rate, -by);
            c.start = start;
        }
        Edge::End => move_tail(c, rate, by),
    }
    Ok(())
}

/// A copy of a sequence in which everything has an id of its own. Titles in it get layers of their own.
fn duplicate(p: &mut Project, id: Id, name: Option<String>) -> EditResult<Id> {
    let mut s = (**p.sequence(id).ok_or(EditError::NotFound { what: "sequence", id })?).clone();
    let mut map: BTreeMap<Id, Id> = BTreeMap::new();
    s.id = p.new_id();
    s.name = name.unwrap_or_else(|| format!("{} copy", s.name));
    for t in &s.tracks {
        map.insert(t.id, p.new_id());
        for c in &t.clips {
            map.insert(c.id, p.new_id());
        }
    }
    let mut all: Vec<Clip> = s.clips().map(|(_, c)| (**c).clone()).collect();
    new_group_ids(p, &mut all);
    let mut all = all.into_iter();
    for t in &mut s.tracks {
        let t = Arc::make_mut(t);
        t.id = map[&t.id];
        for c in &mut t.clips {
            let mut n = all.next().unwrap();
            n.id = map[&n.id];
            n.parent = n.parent.and_then(|q| map.get(&q).copied());
            for m in &mut n.masks {
                if let MaskShape::Matte { clip, .. } = &mut m.shape {
                    *clip = map.get(clip).copied().unwrap_or(*clip);
                }
            }
            titles::own(p, &mut n)?;
            *c = Arc::new(n);
        }
        for tr in &mut t.transitions {
            tr.id = p.new_id();
            tr.left = tr.left.and_then(|i| map.get(&i).copied());
            tr.right = tr.right.and_then(|i| map.get(&i).copied());
        }
        for e in &mut t.channel.effects {
            e.id = p.new_id();
        }
    }
    follow_tracks(&mut s, &map);
    s.master.effects.iter_mut().for_each(|e| e.id = p.new_id());
    s.markers.iter_mut().for_each(|m| m.id = p.new_id());
    s.notes.iter_mut().for_each(|n| n.id = p.new_id());
    scenes::fresh_ids(p, &mut s);
    let new = s.id;
    p.sequences.push(Arc::new(s));
    Ok(new)
}

pub fn apply(p: &mut Project, command: &Command) -> EditResult<Outcome> {
    let mut out = Outcome::default();
    let before = p.sequences.clone();
    run(p, command, &mut out)?;
    tidy_since(p, &before);
    ripple::settle(p, &mut out);
    if p.sequences.iter().flat_map(|s| &s.tracks).any(|t| t.clips.last().is_some_and(|c| c.end() > MAX_FRAMES)) {
        return invalid("That would make the sequence longer than 100 hours.");
    }
    if p.sequences.iter().flat_map(|s| s.clips()).any(|(_, c)| !in_reach(c.src_in)) {
        return invalid("That source time is too far away.");
    }
    if p.sequences.iter().flat_map(|s| s.clips()).any(|(_, c)| c.speed.ramp.is_some() && c.duration > MAX_CURVE_FRAMES) {
        return invalid(format!("A clip with a speed curve can have up to {MAX_CURVE_FRAMES} frames."));
    }
    Ok(out)
}

fn run(p: &mut Project, command: &Command, out: &mut Outcome) -> EditResult<()> {
    use Command::*;
    match command {
        RenameProject { name } => p.name = name.clone(),
        SetNotes { notes } => p.notes = notes.clone(),

        AddMedia { item } => {
            let mut m = (**item).clone();
            if let Some(old) = p.media.iter().find(|o| o.path == m.path && !m.path.is_empty()) {
                out.created.push(old.id);
                out.notes.push(format!("'{}' is already in the project.", old.name));
                return Ok(());
            }
            check_length(&m.info)?;
            m.id = p.new_id();
            out.created.push(m.id);
            p.media.push(Arc::new(m));
        }
        UpdateMedia { id, patch } => {
            if let Some(b) = patch.bin.filter(|b| *b != 0)
                && !p.bins.iter().any(|x| x.id == b)
            {
                return Err(EditError::NotFound { what: "bin", id: b });
            }
            if let Some(i) = &patch.info {
                check_length(i)?;
            }
            let m = p.media.iter_mut().find(|m| m.id == *id).ok_or(EditError::NotFound { what: "media item", id: *id })?;
            let m = Arc::make_mut(m);
            macro_rules! set { ($($f:ident),*) => { $(if let Some(v) = &patch.$f { m.$f = v.clone(); })* } }
            set!(name, path, tags, label, info);
            if let Some(r) = patch.rating {
                m.rating = r.min(5);
            }
            if let Some(b) = patch.bin {
                m.bin = Some(b).filter(|b| *b != 0);
            }
            if let Some(x) = &patch.proxy {
                m.proxy = Some(x.clone()).filter(|x| !x.is_empty());
            }
            if patch.credit.is_some() {
                m.credit = patch.credit.clone();
            }
            if patch.transcript.is_some() {
                m.transcript = patch.transcript.clone();
            }
            if patch.analysis.is_some() {
                m.analysis = patch.analysis.clone();
            }
            if let Some(input) = patch.input {
                m.input = input;
            }
            if let Some(app) = &patch.app {
                if let Some(w) = &app.waiting {
                    m.waiting = w.clone();
                }
                if let Some(s) = app.offset {
                    if !in_reach(s) {
                        return invalid("The offset needs a number of seconds.");
                    }
                    m.offset = s;
                }
                if let Some(r) = app.rights {
                    m.rights = r;
                }
            }
        }
        RemoveMedia { id } => {
            let n = p.media.len();
            p.media.retain(|m| m.id != *id);
            if p.media.len() == n {
                return Err(EditError::NotFound { what: "media item", id: *id });
            }
            let cams: Vec<Id> = p.multicams.iter().filter(|m| m.angles.iter().any(|a| a.media == *id)).map(|m| m.id).collect();
            p.multicams.retain(|m| !cams.contains(&m.id));
            for s in &mut p.sequences {
                for t in &mut Arc::make_mut(s).tracks {
                    Arc::make_mut(t).clips.retain(|c| match &c.content {
                        Content::Media { media } => media != id,
                        Content::Multicam { multicam, .. } => !cams.contains(multicam),
                        _ => true,
                    });
                }
            }
        }
        AddBin { name, parent } => {
            if let Some(b) = parent
                && !p.bins.iter().any(|x| x.id == *b)
            {
                return Err(EditError::NotFound { what: "bin", id: *b });
            }
            let id = p.new_id();
            p.bins.push(Bin { id, name: name.clone(), parent: *parent });
            out.created.push(id);
        }
        RenameBin { id, name } => p.bins.iter_mut().find(|b| b.id == *id).ok_or(EditError::NotFound { what: "bin", id: *id })?.name = name.clone(),
        RemoveBin { id } => {
            let parent = p.bins.iter().find(|b| b.id == *id).ok_or(EditError::NotFound { what: "bin", id: *id })?.parent;
            p.bins.retain(|b| b.id != *id);
            p.bins.iter_mut().filter(|b| b.parent == Some(*id)).for_each(|b| b.parent = parent);
            for m in &mut p.media {
                if m.bin == Some(*id) {
                    Arc::make_mut(m).bin = parent;
                }
            }
        }

        AddSequence { name, settings } => {
            let st = settings.clone().unwrap_or_else(|| p.active().settings.clone());
            check_settings(&st)?;
            let s = p.blank_sequence(name, st);
            out.created.push(s.id);
            p.sequences.push(Arc::new(s));
        }
        DuplicateSequence { id, name } => {
            let new = duplicate(p, *id, name.clone())?;
            out.created.push(new);
        }
        RenameSequence { id, name } => seq(p, *id)?.name = name.clone(),
        RemoveSequence { id } => {
            seq(p, *id)?;
            if p.sequences.len() == 1 {
                return invalid("A project needs at least one sequence.");
            }
            p.sequences.retain(|s| s.id != *id);
            for s in &mut p.sequences {
                for t in &mut Arc::make_mut(s).tracks {
                    if t.clips.iter().any(|c| matches!(c.content, Content::Sequence { sequence } if sequence == *id)) {
                        Arc::make_mut(t).clips.retain(|c| !matches!(c.content, Content::Sequence { sequence } if sequence == *id));
                    }
                }
            }
            if p.active_sequence == *id {
                p.active_sequence = p.sequences[0].id;
            }
        }
        SetActiveSequence { id } => {
            seq(p, *id)?;
            p.active_sequence = *id;
        }
        SetSequenceSettings { id, settings } => {
            check_settings(settings)?;
            let (old, new) = (seq(p, *id)?.settings.rate, settings.rate);
            // Clips whose file got shorter keep their length. A part of a frame too much comes from the old rate.
            let is_late = |c: &Clip| p.source_duration(&c.content).is_some_and(|t| crate::query::reads_past(c, t, old));
            let late: BTreeSet<Id> = p.sequence(*id).into_iter().flat_map(|s| s.clips()).filter(|(_, c)| old != new && is_late(c)).map(|(_, c)| c.id).collect();
            // The layers of a title are drawn for the frame of the film they lie in. They change first, so that the clip of
            // the title is fitted to their new length.
            let titles: Vec<Id> = p.sequence(*id).into_iter().flat_map(|s| s.nested()).filter(|n| p.sequence(*n).is_some_and(|s| s.title && s.settings != *settings)).collect();
            for t in titles {
                run(p, &SetSequenceSettings { id: t, settings: settings.clone() }, out)?;
            }
            seq(p, *id)?.settings = settings.clone();
            if old != new {
                retime(seq(p, *id)?, old, new);
                // Whole frames of the new rate can end a little after the source does.
                let fit = shorter(p, *id, new);
                for c in seq(p, *id)?.tracks.iter_mut().flat_map(|t| &mut Arc::make_mut(t).clips) {
                    if let Some(d) = fit.get(&c.id).filter(|_| !late.contains(&c.id)) {
                        Arc::make_mut(c).duration = *d;
                    }
                }
            }
        }
        SetMarks { sequence, mark_in, mark_out } => {
            if let (Some(a), Some(b)) = (mark_in, mark_out)
                && b <= a
            {
                return invalid("The out point must come after the in point.");
            }
            let s = seq(p, *sequence)?;
            (s.mark_in, s.mark_out) = (mark_in.map(near), mark_out.map(near));
        }
        AddMarker { sequence, frame, name, note, color, duration } => {
            let id = p.new_id();
            let s = seq(p, *sequence)?;
            s.markers.push(Marker { id, frame: near(*frame).max(0), duration: near(*duration).max(0), name: name.clone(), note: note.clone(), color: *color });
            s.markers.sort_by_key(|m| m.frame);
            out.created.push(id);
        }
        UpdateMarker { id, frame, name, note, color, duration } => {
            let s = p.sequences.iter_mut().find(|s| s.markers.iter().any(|m| m.id == *id)).ok_or(EditError::NotFound { what: "marker", id: *id })?;
            let s = Arc::make_mut(s);
            let m = s.markers.iter_mut().find(|m| m.id == *id).unwrap();
            m.frame = near(frame.unwrap_or(m.frame)).max(0);
            m.duration = near(duration.unwrap_or(m.duration)).max(0);
            m.color = color.unwrap_or(m.color);
            if let Some(n) = name {
                m.name = n.clone();
            }
            if let Some(n) = note {
                m.note = n.clone();
            }
            s.markers.sort_by_key(|m| m.frame);
        }
        RemoveMarker { id } => {
            let s = p.sequences.iter_mut().find(|s| s.markers.iter().any(|m| m.id == *id)).ok_or(EditError::NotFound { what: "marker", id: *id })?;
            Arc::make_mut(s).markers.retain(|m| m.id != *id);
        }
        AddNote { sequence, frame, text, by } => {
            if text.trim().is_empty() {
                return invalid("A note needs words.");
            }
            let id = p.new_id();
            let s = seq(p, *sequence)?;
            s.notes.push(Note { id, frame: near(*frame).max(0), text: text.trim().into(), by: if by.is_empty() { crate::editor::PERSON.into() } else { by.clone() }, answers: vec![] });
            s.notes.sort_by_key(|n| n.frame);
            out.created.push(id);
        }
        AnswerNote { id, text, by } => {
            if text.trim().is_empty() {
                return invalid("An answer needs words.");
            }
            let s = p.sequences.iter_mut().find(|s| s.note(*id).is_some()).ok_or(EditError::NotFound { what: "note", id: *id })?;
            let n = Arc::make_mut(s).notes.iter_mut().find(|n| n.id == *id).unwrap();
            n.answers.push(NoteAnswer { by: if by.is_empty() { crate::editor::PERSON.into() } else { by.clone() }, text: text.trim().into() });
        }
        UpdateNote { id, frame, text } => {
            let s = p.sequences.iter_mut().find(|s| s.note(*id).is_some()).ok_or(EditError::NotFound { what: "note", id: *id })?;
            let s = Arc::make_mut(s);
            let n = s.notes.iter_mut().find(|n| n.id == *id).unwrap();
            n.frame = near(frame.unwrap_or(n.frame)).max(0);
            if let Some(t) = text.as_ref().map(|t| t.trim()).filter(|t| !t.is_empty()) {
                n.text = t.into();
            }
            s.notes.sort_by_key(|n| n.frame);
        }
        RemoveNote { id } => {
            let s = p.sequences.iter_mut().find(|s| s.note(*id).is_some()).ok_or(EditError::NotFound { what: "note", id: *id })?;
            Arc::make_mut(s).notes.retain(|n| n.id != *id);
        }
        AddScene { .. } | UpdateScene { .. } | RemoveScene { .. } | SplitScene { .. } | JoinScenes { .. } | AddChapter { .. } | UpdateChapter { .. } | RemoveChapter { .. } | SetScenes { .. } => scenes::run(p, command, out)?,
        SetTreatment { .. } | SetCard { .. } | RemoveCard { .. } | OrderScenes { .. } | MovePapers { .. } => papers::run(p, command, out)?,
        SetBrand { brand } => p.brand = brand.as_deref().cloned().map(Arc::new),
        SetMain { sequence, main } => {
            if main.as_ref().is_some_and(|m| m.sequence == *sequence) {
                return invalid("A film cannot be the main film of itself.");
            }
            if let Some(id) = main.as_ref().map(|m| m.sequence).filter(|id| p.sequence(*id).is_none()) {
                return Err(EditError::NotFound { what: "sequence", id });
            }
            seq(p, *sequence)?.main = main.clone();
        }

        AddTrack { sequence, kind, name, index, role } => {
            let id = add_track(p, *sequence, *kind, name.clone(), *index, *role)?;
            out.created.push(id);
        }
        RemoveTrack { id } => {
            open_track(p, *id)?;
            let (sid, _) = track_rate(p, *id)?;
            seq(p, sid)?.tracks.retain(|t| t.id != *id);
        }
        MoveTrack { id, index } => {
            let (sid, _) = track_rate(p, *id)?;
            let s = seq(p, sid)?;
            let t = s.tracks.remove(s.tracks.iter().position(|t| t.id == *id).unwrap());
            let slots: Vec<usize> = s.tracks.iter().enumerate().filter(|(_, o)| o.kind == t.kind).map(|(i, _)| i).collect();
            let at = slots.get(*index).copied().unwrap_or_else(|| slots.last().map_or(s.tracks.len(), |i| i + 1));
            s.tracks.insert(at, t);
        }
        UpdateTrack { id, patch } => {
            let style = match &patch.style {
                Some(st) => Some(clean_params(registry::generator("caption").unwrap(), st)?),
                None => None,
            };
            let t = track(p, *id)?;
            if let Some(r) = patch.role {
                check_role(t.kind, r)?;
            }
            macro_rules! set { ($($f:ident),*) => { $(if let Some(v) = &patch.$f { t.$f = v.clone(); })* } }
            set!(name, locked, muted, solo, hidden, sync, role);
            if let Some(h) = patch.height {
                t.height = h.clamp(20.0, 400.0);
            }
            if let Some(st) = style {
                t.style = st;
            }
        }

        AddClip { track: tid, clip: n, placement } => {
            let (sid, rate) = track_rate(p, *tid)?;
            let kind = open_track(p, *tid)?.kind;
            accepts(p, kind, &n.content)?;
            guard_nesting(p, sid, &n.content)?;
            let source = p.source_duration(&n.content);
            let speed = n.speed.clone().unwrap_or_default();
            if !in_reach(n.src_in) {
                return invalid("src_in needs a number of seconds.");
            }
            check_speed(&speed)?;
            let start = if *placement == Placement::Append { track(p, *tid)?.clips.last().map_or(0, |c| c.end()) } else { near(n.start).max(0) };
            let natural = source.map(|d| rate.frames(((d - n.src_in).max(0.0)) / speed.rate)).unwrap_or(rate.frames(5.0));
            let duration = near(n.duration.unwrap_or(natural));
            if duration < 1 {
                return invalid("The clip would be shorter than one frame. Check src_in and duration.");
            }
            let name = if n.name.is_empty() { default_name(p, &n.content) } else { n.name.clone() };
            let id = p.new_id();
            let mut c = Clip::new(id, name, n.content.clone(), start, duration);
            c.src_in = if source.is_some() { n.src_in.max(0.0) } else { n.src_in };
            c.speed = speed;
            c.blend = n.blend;
            c.note = n.note.clone();
            c.made = n.made.clone();
            c.transform = clean_params(&registry::TRANSFORM, &n.transform)?;
            c.params = match content_def(&n.content) {
                Some(d) => clean_params(d, &n.params)?,
                None if n.params.is_empty() => ParamMap::new(),
                None => return invalid("This kind of clip has no content settings."),
            };
            if let Some(total) = source.filter(|_| !c.speed.freeze) {
                let fits = (total - c.src_in) * rate.fps() / c.speed.rate;
                // The part of a frame that a source ends with can be asked for, so that what meets in seconds meets in frames.
                let max = if c.duration == (fits - 1e-3).ceil() as i64 { c.duration } else { (fits + 0.5).floor() as i64 };
                if max < 1 {
                    return invalid(format!("The source is {total:.2} seconds long, so it cannot start at {:.2}.", c.src_in));
                }
                if c.duration > max {
                    out.notes.push(format!("Shortened to {max} frames, the end of the source."));
                    c.duration = max;
                }
            }
            if c.speed.ramp.is_some() {
                // A speed curve reads more or less of the source than the plain speed does.
                let asked = c.duration;
                fit_source(p, &mut c, rate);
                if c.duration < asked {
                    out.notes.push(format!("Shortened to {} frames, the end of the source.", c.duration));
                }
            }
            place(p, sid, vec![(*tid, c)], *placement, out)?;
            out.created.push(id);
        }
        AddMediaClip { media, video_track, audio_track, start, src_in, src_out, placement } => {
            let m = p.media(*media).ok_or(EditError::NotFound { what: "media item", id: *media })?.clone();
            let sid = match video_track.or(*audio_track) {
                Some(t) => track_rate(p, t)?.0,
                None => p.active().id,
            };
            let rate = p.sequence(sid).unwrap().settings.rate;
            let total = if m.kind == MediaKind::Image { src_out.unwrap_or(5.0) } else { m.info.duration };
            let end = src_out.unwrap_or(total).min(total);
            let src_in = src_in.max(0.0);
            let mut duration = near(rate.frames(end)) - near(rate.frames(src_in));
            // As for a clip alone: the part of a frame at the end of the source can be asked for.
            if let Some(o) = src_out.filter(|o| *o > total && near(rate.frames(*o)) - near(rate.frames(src_in)) == ((total - src_in) * rate.fps() - 1e-3).ceil() as i64) {
                duration = near(rate.frames(o)) - near(rate.frames(src_in));
            }
            if duration < 1 {
                return invalid(format!("'{}' is {total:.2} seconds long. Choose a range inside it that is at least one frame.", m.name));
            }
            let picture = m.kind != MediaKind::Audio;
            let sound = m.info.has_audio;
            let vt = if picture { Some(free_track(p, sid, TrackKind::Video, *video_track)?) } else { None };
            let at = if sound { Some(free_track(p, sid, TrackKind::Audio, *audio_track)?) } else { None };
            let start = if *placement == Placement::Append {
                [vt, at].into_iter().flatten().filter_map(|t| track(p, t).ok()?.clips.last().map(|c| c.end())).max().unwrap_or(0)
            } else {
                near(*start).max(0)
            };
            let link = (picture && sound).then(|| p.new_id());
            let mut items = vec![];
            for t in [vt, at].into_iter().flatten() {
                let id = p.new_id();
                let mut c = Clip::new(id, m.name.clone(), Content::Media { media: *media }, start, duration);
                c.src_in = src_in;
                c.link = link;
                out.created.push(id);
                items.push((t, c));
            }
            place(p, sid, items, *placement, out)?;
        }
        RemoveClips { ids, ripple: rip, linked } => {
            let all = with_links(p, ids, *linked)?;
            let mut by_seq: BTreeMap<Id, (Vec<(i64, i64)>, BTreeSet<Id>)> = BTreeMap::new();
            for id in &all {
                let l = locate(p, *id)?;
                let c = get(p, *id)?;
                let e = by_seq.entry(l.sequence).or_default();
                e.0.push((c.start, c.end()));
                e.1.insert(l.track);
                open_track(p, l.track)?.clips.retain(|c| c.id != *id);
            }
            if *rip {
                for (sid, (mut spans, tracks)) in by_seq {
                    spans.sort();
                    let mut merged: Vec<(i64, i64)> = vec![];
                    for s in spans {
                        match merged.last_mut() {
                            Some(m) if s.0 <= m.1 => m.1 = m.1.max(s.1),
                            _ => merged.push(s),
                        }
                    }
                    let tracks: Vec<Id> = tracks.into_iter().collect();
                    for (a, b) in merged.into_iter().rev() {
                        ripple(p, sid, b, a - b, &tracks, &[], out)?;
                    }
                }
            }
        }
        MoveClips { ids, delta, track_delta, placement, linked } => {
            let Some(first) = ids.first() else { return Ok(()) };
            let l0 = locate(p, *first)?;
            let all = with_links(p, ids, *linked)?;
            let min = all.iter().map(|id| get(p, *id).map(|c| c.start)).collect::<EditResult<Vec<_>>>()?.into_iter().min().unwrap_or(0);
            let delta = near(*delta).max(-min);
            let mut items = vec![];
            for id in &all {
                let l = locate(p, *id)?;
                if l.sequence != l0.sequence {
                    return invalid("Move clips from one sequence at a time.");
                }
                let to = shifted_track(p, l.track, if l.kind == l0.kind { *track_delta } else { 0 })?;
                let mut c = (*get(p, *id)?).clone();
                c.start += delta;
                items.push((l.track, to, c));
            }
            for (from, _, c) in &items {
                let id = c.id;
                open_track(p, *from)?.clips.retain(|o| o.id != id);
            }
            place(p, l0.sequence, items.into_iter().map(|(_, to, c)| (to, c)).collect(), *placement, out)?;
        }
        CopyClips { ids, at, track_delta, placement } => {
            let Some(first) = ids.first() else { return Ok(()) };
            let l0 = locate(p, *first)?;
            let mut clips = ids.iter().map(|i| get(p, *i).map(|c| (*c).clone())).collect::<EditResult<Vec<_>>>()?;
            let min = clips.iter().map(|c| c.start).min().unwrap_or(0);
            new_group_ids(p, &mut clips);
            let mut items = vec![];
            for (src, mut c) in ids.iter().zip(clips) {
                let l = locate(p, *src)?;
                let to = shifted_track(p, l.track, if l.kind == l0.kind { *track_delta } else { 0 })?;
                c.id = p.new_id();
                titles::own(p, &mut c)?;
                c.start = c.start - min + near(*at).max(0);
                out.created.push(c.id);
                items.push((to, c));
            }
            place(p, l0.sequence, items, *placement, out)?;
        }
        Split { sequence, frame, ids } => {
            let ids = with_links(p, ids, true)?;
            let s = p.sequence(*sequence).ok_or(EditError::NotFound { what: "sequence", id: *sequence })?;
            let hits: Vec<Id> = s
                .tracks
                .iter()
                .filter(|t| !t.locked)
                .filter_map(|t| t.clip_at(*frame).filter(|c| c.start < *frame && (ids.is_empty() || ids.contains(&c.id))).map(|_| t.id))
                .collect();
            if hits.is_empty() {
                return invalid("There is nothing to cut here.");
            }
            out.created.extend(split_tracks(p, hits, *frame)?);
        }
        Trim { id, edge, to, ripple: rip, linked } => {
            let c = get(p, *id)?;
            let at = if *edge == Edge::Start { c.start } else { c.end() };
            // After a ripple at the start the rest of the clip lies elsewhere, so whatever is seen and heard with it loses as
            // much at its own start, also when it begins earlier or later. On each track that is the first one.
            let (slides, mut on) = (*rip && *edge == Edge::Start, BTreeSet::new());
            let with = |o: &Clip| if slides { o.start < c.end() && o.end() > c.start } else { (if *edge == Edge::Start { o.start } else { o.end() }) == at };
            let partners: Vec<Id> = with_links(p, &[*id], *linked)?
                .into_iter()
                .filter(|o| o != id)
                .filter(|o| get(p, *o).is_ok_and(|o| with(&o)) && locate(p, *o).is_ok_and(|l| !slides || on.insert(l.track)))
                .collect();
            if *rip && !partners.is_empty() {
                // Trim all without moving anything else, then ripple once.
                let end = c.end();
                let mut tracks = vec![locate(p, *id)?.track];
                let mut limit = (i64::MIN / 4, i64::MAX / 4);
                for o in partners.iter().chain([id]) {
                    let (o, l) = (get(p, *o)?, locate(p, *o)?);
                    let (h, t) = handles(p, &o, l.rate);
                    let r = if *edge == Edge::Start { (-h, o.duration - 1) } else { (1 - o.duration, t) };
                    limit = (limit.0.max(r.0), limit.1.min(r.1));
                    tracks.push(l.track);
                }
                let d = (near(*to) - at).min(limit.1.max(0)).max(limit.0.min(0));
                let l = locate(p, *id)?;
                let mut group = partners.clone();
                group.push(*id);
                let end = group.iter().filter_map(|o| get(p, *o).ok()).map(|c| c.end()).min().unwrap_or(end);
                let by = if *edge == Edge::Start { -d } else { d };
                resize(p, l.sequence, end, by, &tracks, &group, out, |p, by| group.iter().try_for_each(|o| longer(p, *o, *edge, l.rate, by)))?;
            } else {
                let d = trim(p, *id, *edge, *to, *rip, out)?;
                for o in partners {
                    trim(p, o, *edge, at + d, false, out)?;
                }
            }
        }
        Roll { left, to, linked } => {
            let base = get(p, *left)?;
            let cut_at = base.end();
            let mut pairs = vec![];
            for id in with_links(p, &[*left], *linked)? {
                let l = locate(p, id)?;
                let c = get(p, id)?;
                let next = track(p, l.track)?.clips.iter().find(|o| o.start == cut_at).cloned();
                match next {
                    Some(n) if c.end() == cut_at => pairs.push((l, c, n)),
                    _ if id == *left => return invalid("Roll needs two clips that touch."),
                    _ => {}
                }
            }
            let mut d = near(*to) - cut_at;
            for (l, a, b) in &pairs {
                let (_, tail) = handles(p, a, l.rate);
                let (head, _) = handles(p, b, l.rate);
                d = d.min((b.duration - 1).min(tail).max(0)).max((1 - a.duration).max(-head).min(0));
            }
            for (l, a, b) in pairs {
                move_tail(clip(p, a.id)?, l.rate, d);
                move_head(clip(p, b.id)?, l.rate, d);
            }
        }
        Slip { id, seconds, linked } => {
            let mut by = seconds.clamp(-1e9, 1e9);
            if by.is_nan() {
                return invalid("The slip needs a number of seconds.");
            }
            let ids = with_links(p, &[*id], *linked)?;
            for i in &ids {
                let (l, c) = (locate(p, *i)?, get(p, *i)?);
                if let Some(total) = p.source_duration(&c.content) {
                    by = by.min((total - c.src_in - c.source_span(l.rate)).max(0.0)).max(-c.src_in.max(0.0));
                }
            }
            for i in ids {
                clip(p, i)?.src_in += by;
            }
        }
        Slide { id, delta, linked } => {
            let mut d = *delta;
            let ids = with_links(p, &[*id], *linked)?;
            let mut sets = vec![];
            for i in ids {
                let (l, c) = (locate(p, i)?, get(p, i)?);
                let t = open_track(p, l.track)?.clone();
                let k = t.clips.iter().position(|o| o.id == i).unwrap();
                let prev = k.checked_sub(1).map(|j| t.clips[j].clone());
                let next = t.clips.get(k + 1).cloned();
                let (touch_prev, touch_next) = (prev.as_ref().is_some_and(|o| o.end() == c.start), next.as_ref().is_some_and(|o| o.start == c.end()));
                let (mut lo, mut hi) = (-c.start, i64::MAX / 4);
                if let Some(o) = &prev {
                    let tail = handles(p, o, l.rate).1;
                    lo = lo.max(if touch_prev { 1 - o.duration } else { o.end() - c.start });
                    hi = hi.min(if touch_prev { tail } else { i64::MAX / 4 });
                }
                if let Some(o) = &next {
                    let head = handles(p, o, l.rate).0;
                    hi = hi.min(if touch_next { o.duration - 1 } else { o.start - c.end() });
                    lo = lo.max(if touch_next { -head } else { i64::MIN / 4 });
                }
                d = d.min(hi.max(0)).max(lo.min(0));
                sets.push((l, i, prev.filter(|_| touch_prev), next.filter(|_| touch_next)));
            }
            for (l, i, prev, next) in sets {
                clip(p, i)?.start += d;
                if let Some(o) = prev {
                    move_tail(clip(p, o.id)?, l.rate, d);
                }
                if let Some(o) = next {
                    move_head(clip(p, o.id)?, l.rate, d);
                }
            }
        }
        Extract { sequence, from, to } => extract(p, *sequence, near(*from).max(0), near(*to), out)?,
        Lift { sequence, from, to, tracks } => {
            let s = p.sequence(*sequence).ok_or(EditError::NotFound { what: "sequence", id: *sequence })?;
            let ids: Vec<Id> = s.tracks.iter().filter(|t| if tracks.is_empty() { !t.locked } else { tracks.contains(&t.id) }).map(|t| t.id).collect();
            let mut halves = vec![];
            for t in ids {
                halves.extend(clear(p, t, near(*from), near(*to), &[])?);
            }
            cut_apart(p, &halves, near(*to));
        }
        CloseGap { track: tid, frame } => {
            let (sid, _) = track_rate(p, *tid)?;
            let t = open_track(p, *tid)?;
            if t.clip_at(*frame).is_some() {
                return invalid("There is a clip here, not a gap.");
            }
            let a = t.clips.iter().filter(|c| c.end() <= *frame).map(|c| c.end()).max().unwrap_or(0);
            let Some(b) = t.clips.iter().filter(|c| c.start > *frame).map(|c| c.start).min() else { return invalid("There is nothing after this gap.") };
            ripple(p, sid, b, a - b, &[*tid], &[], out)?;
        }
        CloseAllGaps { track: tid } => ripple::close_gaps(p, *tid, out)?,
        InsertSpace { sequence, at, frames } => {
            if *frames < 1 {
                return invalid("Choose at least one frame of space.");
            }
            let (at, frames) = (&near(*at), &near(*frames));
            let ids: Vec<Id> = p.sequence(*sequence).ok_or(EditError::NotFound { what: "sequence", id: *sequence })?.tracks.iter().filter(|t| t.sync && !t.locked).map(|t| t.id).collect();
            ripple::open(p, *sequence, *at, *frames, &ids, &[], out)?;
        }
        UpdateClips { ids, patch } => {
            for id in ids {
                let l = locate(p, *id)?;
                if let Some(c) = &patch.content {
                    accepts(p, l.kind, c)?;
                    guard_nesting(p, l.sequence, c)?;
                }
                if let Some(parent) = patch.parent.filter(|q| *q != 0) {
                    let mut at = Some(parent);
                    while let Some(a) = at {
                        if a == *id {
                            return invalid("A clip cannot follow itself.");
                        }
                        if locate(p, a)?.sequence != l.sequence {
                            return invalid("A clip can only follow a clip of the same sequence.");
                        }
                        at = get(p, a)?.parent;
                    }
                }
                let c = clip(p, *id)?;
                macro_rules! set { ($($f:ident),*) => { $(if let Some(v) = &patch.$f { c.$f = v.clone(); })* } }
                set!(name, enabled, label, blend, three_d, motion_blur, note, content);
                if let Some(q) = patch.parent {
                    c.parent = Some(q).filter(|q| *q != 0);
                }
                if let Some(made) = &patch.made {
                    c.made = made.clone();
                }
                if let Some(content) = &patch.content {
                    if p.source_duration(content).is_some_and(|d| get(p, *id).is_ok_and(|c| c.src_in + 0.5 / l.rate.fps() > d)) {
                        clip(p, *id)?.src_in = 0.0;
                    }
                    fit(p, *id, out)?;
                }
            }
        }
        SetSpeed { id, speed, ripple: rip, keep_length, linked } => {
            let ids = with_links(p, &[*id], *linked)?;
            let (l, was) = (locate(p, *id)?, get(p, *id)?);
            let mut tracks = vec![];
            for i in &ids {
                let (on, old) = (locate(p, *i)?.track, get(p, *i)?);
                let mut c = sped(p, &old, l.rate, speed, *keep_length)?;
                if i != id && (old.start, old.end()) == (was.start, was.end()) {
                    c.duration = get(p, *id)?.duration;
                    fit_source(p, &mut c, l.rate);
                }
                let next = track(p, on)?.clips.iter().filter(|o| o.start >= old.end()).map(|o| o.start).min();
                let lost = old.duration - c.duration;
                if *keep_length && i == id && lost > 0 {
                    let frames = if lost == 1 { "1 frame".to_string() } else { format!("{lost} frames") };
                    let hole = if !*rip && next == Some(old.end()) { format!(" That leaves a hole of {frames} before the next clip.") } else { String::new() };
                    out.notes.push(format!("The clip is {frames} shorter, because its source ends there.{hole}"));
                }
                if let Some(n) = next.filter(|n| !*rip && *n < c.end()) {
                    c.duration = n - c.start;
                    if i == id {
                        out.notes.push("The clip stops at the next one. Turn on ripple to make room.".into());
                    }
                }
                tracks.push(on);
                ripple::set(p, c)?;
            }
            if *rip {
                let by = get(p, *id)?.duration - was.duration;
                ripple(p, l.sequence, was.end(), by, &tracks, &ids, out)?;
                // Nothing may lie on what comes after: a clip that is linked can end later, and a ripple can be stopped.
                for i in &ids {
                    let (c, on) = (get(p, *i)?, locate(p, *i)?.track);
                    let next = track(p, on)?.clips.iter().filter(|o| o.id != *i && o.start >= c.start).map(|o| o.start).min();
                    if let Some(n) = next.filter(|n| *n < c.end()) {
                        clip(p, *i)?.duration = n - c.start;
                    }
                }
            }
        }
        Group { ids } => {
            if ids.len() < 2 {
                return invalid("Choose at least two clips to group.");
            }
            let g = p.new_id();
            for id in ids {
                clip(p, *id)?.group = Some(g);
            }
            out.created.push(g);
        }
        Ungroup { ids } => {
            for id in ids {
                clip(p, *id)?.group = None;
            }
        }
        Link { ids } => {
            let g = p.new_id();
            let Some(first) = ids.first() else { return invalid("Choose the clips to link.") };
            let sid = locate(p, *first)?.sequence;
            for id in ids {
                if locate(p, *id)?.sequence != sid {
                    return invalid("Link clips of one sequence.");
                }
                clip(p, *id)?.link = Some(g);
            }
        }
        Unlink { ids } => {
            for id in with_links(p, ids, true)? {
                clip(p, id)?.link = None;
            }
        }
        Nest { ids, name, title } => nest(p, ids, name, *title, out)?,
        Unnest { clip: id } => titles::unnest(p, *id, out)?,
        AddTitle { track: tid, start, name, layers, placement } => titles::add(p, *tid, *start, name, layers, *placement, out)?,
        SetTitleText { clip: id, text, layer } => titles::set_text(p, *id, text, *layer, out)?,
        PasteAttributes { from, to, parts } => {
            let src = get(p, *from)?;
            let want = |k: &str| parts.is_empty() || parts.iter().any(|x| x == k);
            for id in to {
                let mut c = (*get(p, *id)?).clone();
                if want("transform") {
                    c.transform = src.transform.clone();
                }
                if want("blend") {
                    c.blend = src.blend;
                }
                if want("effects") {
                    c.effects = src.effects.clone();
                    c.masks = src.masks.clone();
                }
                if want("audio") {
                    c.audio = src.audio.clone();
                }
                if want("style") && std::mem::discriminant(&c.content) == std::mem::discriminant(&src.content) {
                    let text = c.params.get("text").cloned();
                    c.params = src.params.clone();
                    if let Some(t) = text {
                        c.params.insert("text".into(), t);
                    }
                }
                let (link, group) = (c.link, c.group);
                let mut one = [c];
                new_group_ids(p, &mut one);
                let [mut c] = one;
                (c.link, c.group) = (link, group);
                *clip(p, *id)? = c;
            }
        }

        SetParam { clip: id, path, value } => {
            edit_param(p, out, *id, path, |q, d| {
                let v = check(d, value)?;
                q.keys.clear();
                q.value = v;
                Ok(())
            })?;
        }
        SetKey { clip: id, path, frame, value, ease } => {
            edit_param(p, out, *id, path, |q, d| {
                if !d.can_animate() {
                    return invalid(format!("'{}' cannot be animated.", d.name));
                }
                q.set_key(near(*frame), check(d, value)?, *ease);
                Ok(())
            })?;
        }
        RemoveKey { clip: id, path, frame } => edit_param(p, out, *id, path, |q, _| {
            let i = q.keys.iter().position(|k| k.t == *frame).ok_or(EditError::Invalid("There is no keyframe here.".into()))?;
            let k = q.keys.remove(i);
            if q.keys.is_empty() {
                q.value = k.v;
            }
            Ok(())
        })?,
        MoveKey { clip: id, path, from, to } => edit_param(p, out, *id, path, |q, _| {
            let i = q.keys.iter().position(|k| k.t == *from).ok_or(EditError::Invalid("There is no keyframe here.".into()))?;
            let mut k = q.keys.remove(i);
            k.t = near(*to);
            q.keys.retain(|o| o.t != k.t);
            q.keys.push(k);
            q.keys.sort_by_key(|k| k.t);
            Ok(())
        })?,
        SetEase { clip: id, path, frame, ease } => edit_param(p, out, *id, path, |q, _| {
            let mut hit = false;
            for k in &mut q.keys {
                if frame.is_none_or(|f| f == k.t) {
                    k.ease = *ease;
                    hit = true;
                }
            }
            if hit { Ok(()) } else { invalid("There is no keyframe here.") }
        })?,
        ClearKeys { clip: id, path } => edit_param(p, out, *id, path, |q, _| {
            if let Some(k) = q.keys.first() {
                q.value = k.v.clone();
            }
            q.keys.clear();
            Ok(())
        })?,
        SetExpression { clip: id, path, expression } => {
            if let Some(e) = expression {
                crate::expr::check(e).map_err(EditError::Invalid)?;
            }
            edit_param(p, out, *id, path, |q, d| {
                if !matches!(d.kind, registry::ParamKind::Number { .. } | registry::ParamKind::Point { .. }) {
                    return invalid(format!("'{}' cannot use an expression.", d.name));
                }
                q.expr = expression.clone().filter(|e| !e.trim().is_empty());
                if q.expr.is_none() {
                    q.from = 0;
                }
                Ok(())
            })?;
        }
        SetStripParam { target, path, value, frame, ease } => {
            let st = strip(p, *target)?;
            let (def, map, key) = match path.strip_prefix("fx.") {
                Some(rest) => {
                    let (id, key) = rest.split_once('.').and_then(|(i, k)| Some((i.parse::<Id>().ok()?, k))).ok_or(EditError::Invalid(format!("'{path}' needs a form such as fx.12.threshold.")))?;
                    let e = st.effects.iter_mut().find(|e| e.id == id).ok_or(EditError::NotFound { what: "effect here", id })?;
                    (registry::audio_effect(&e.kind).ok_or(EditError::Invalid("Unknown effect.".into()))?, &mut e.params, key)
                }
                None => (&*registry::STRIP, &mut st.params, path.as_str()),
            };
            let d = def.param(key).ok_or_else(|| EditError::Invalid(format!("There is no setting '{key}' in {}.", def.name)))?;
            let v = check(d, value)?;
            let q = map.entry(key.into()).or_insert_with(|| Param::from(d.default_value()));
            match frame {
                Some(f) => q.set_key(near(*f), v, *ease),
                None => {
                    q.keys.clear();
                    q.value = v;
                }
            }
        }

        AddEffect { target, kind, params, index } => {
            let picture = matches!(target, Target::Clip { .. });
            let def = if picture { registry::effect(kind) } else { registry::audio_effect(kind) };
            let Some(def) = def else {
                let list = if picture { &*registry::EFFECTS } else { &*registry::AUDIO_EFFECTS };
                return invalid(format!("'{kind}' is not {} effect. {}", if picture { "a picture" } else { "an audio" }, registry::suggest(kind, list)));
            };
            let e = Effect { id: p.new_id(), kind: kind.clone(), enabled: true, params: clean_params(def, params)?, masks: vec![] };
            out.created.push(e.id);
            let list = match target {
                Target::Clip { id } => {
                    if locate(p, *id)?.kind != TrackKind::Video {
                        return invalid("Picture effects go on video clips.");
                    }
                    &mut clip(p, *id)?.effects
                }
                t => &mut strip(p, *t)?.effects,
            };
            let at = index.unwrap_or(list.len()).min(list.len());
            list.insert(at, e);
        }
        RemoveEffect { effect } => with_effects(p, *effect, |l, i| {
            l.remove(i);
        })?,
        MoveEffect { effect, index } => with_effects(p, *effect, |l, i| {
            let e = l.remove(i);
            l.insert((*index).min(l.len()), e);
        })?,
        EnableEffect { effect, enabled } => with_effects(p, *effect, |l, i| l[i].enabled = *enabled)?,
        SetEffectMasks { effect, masks } => {
            with_effects(p, *effect, |l, i| l[i].masks = masks.clone())?;
            let on = p.sequences.iter().flat_map(|s| s.clips()).find(|(_, c)| c.effects.iter().any(|e| e.id == *effect));
            if let Some(m) = masks.iter().find(|m| !on.is_some_and(|(_, c)| c.masks.iter().any(|o| o.id == **m))) {
                return Err(EditError::NotFound { what: "mask on the clip of this effect", id: *m });
            }
        }
        AddMask { clip: id, shape, params, patch } => {
            check_matte(p, *id, patch.shape.as_ref().unwrap_or(shape))?;
            let params = clean_params(&registry::MASK, params)?;
            let mid = p.new_id();
            let c = clip(p, *id)?;
            let mut m = Mask { id: mid, name: format!("Mask {}", c.masks.len() + 1), shape: shape.clone(), mode: MaskMode::Add, invert: false, enabled: true, cuts_layer: true, params, sure: vec![] };
            patch_mask(&mut m, patch);
            c.masks.push(m);
            out.created.push(mid);
        }
        UpdateMask { id, patch } => {
            let on = with_mask(p, *id, |c, i| {
                patch_mask(&mut c.masks[i], patch);
                c.id
            })?;
            if let Some(s) = &patch.shape {
                check_matte(p, on, s)?;
            }
        }
        RemoveMask { id } => with_mask(p, *id, |c, i| {
            c.masks.remove(i);
            c.effects.iter_mut().for_each(|e| e.masks.retain(|m| m != id));
        })?,
        SetGraph { clip: id, graph } => {
            if let Some(g) = graph {
                check_graph(g)?;
            }
            clip(p, *id)?.graph = graph.clone();
        }

        AddTransition { track: tid, kind, left, right, duration, align, ease, params } => {
            let def = registry::transition(kind).ok_or_else(|| EditError::Invalid(format!("'{kind}' is not a transition. {}", registry::suggest(kind, &registry::TRANSITIONS))))?;
            let params = clean_params(def, params)?;
            let id = p.new_id();
            let t = open_track(p, *tid)?;
            let find = |id: Option<Id>| -> EditResult<Option<Arc<Clip>>> {
                match id {
                    None => Ok(None),
                    Some(id) => t.clips.iter().find(|c| c.id == id).cloned().map(Some).ok_or(EditError::NotFound { what: "clip on this track", id }),
                }
            };
            let (l, r) = (find(*left)?, find(*right)?);
            match (&l, &r) {
                (None, None) => return invalid("A transition needs a clip on at least one side."),
                (Some(a), Some(b)) if a.end() != b.start => return invalid("The two clips must touch."),
                _ => {}
            }
            if *duration < 1 {
                return invalid("A transition needs at least one frame.");
            }
            t.transitions.retain(|o| !(left.is_some() && o.left == *left && (o.right.is_some() || right.is_none()) || right.is_some() && o.right == *right && (o.left.is_some() || left.is_none())));
            t.transitions.push(Transition { id, kind: kind.clone(), left: *left, right: *right, duration: *duration, align: *align, ease: ease.unwrap_or(crate::value::Ease::EaseInOut), params });
            out.created.push(id);
        }
        UpdateTransition { id, kind, duration, align, ease, params } => {
            let owner = p.sequences.iter().flat_map(|s| &s.tracks).find(|t| t.transitions.iter().any(|x| x.id == *id)).map(|t| t.id).ok_or(EditError::NotFound { what: "transition", id: *id })?;
            let t = open_track(p, owner)?.transitions.iter_mut().find(|t| t.id == *id).unwrap();
            if let Some(k) = kind {
                registry::transition(k).ok_or_else(|| EditError::Invalid(format!("'{k}' is not a transition.")))?;
                if *k != t.kind {
                    t.params.clear();
                }
                t.kind = k.clone();
            }
            t.duration = duration.unwrap_or(t.duration).max(1);
            t.align = align.unwrap_or(t.align);
            t.ease = ease.unwrap_or(t.ease);
            if let Some(q) = params {
                t.params.extend(clean_params(registry::transition(&t.kind).unwrap(), q)?);
            }
        }
        RemoveTransition { id } => {
            let owner = p.sequences.iter().flat_map(|s| &s.tracks).find(|t| t.transitions.iter().any(|x| x.id == *id)).map(|t| t.id).ok_or(EditError::NotFound { what: "transition", id: *id })?;
            open_track(p, owner)?.transitions.retain(|t| t.id != *id);
        }

        AddMulticam { name, angles, audio_angle } => {
            check_angles(p, angles, *audio_angle)?;
            let id = p.new_id();
            p.multicams.push(Arc::new(Multicam { id, name: name.clone(), angles: angles.clone(), audio_angle: *audio_angle }));
            out.created.push(id);
        }
        UpdateMulticam { id, angles, audio_angle } => {
            let old = p.multicam(*id).ok_or(EditError::NotFound { what: "multicam", id: *id })?.clone();
            let list = angles.clone().unwrap_or_else(|| old.angles.clone());
            if list.len() < old.angles.len() {
                return invalid("Angles in use cannot be removed.");
            }
            check_angles(p, &list, audio_angle.flatten())?;
            let m = Arc::make_mut(p.multicams.iter_mut().find(|m| m.id == *id).unwrap());
            m.angles = list;
            m.audio_angle = audio_angle.unwrap_or(m.audio_angle);
        }
        SwitchAngle { clip: id, frame, angle } => {
            let l = locate(p, *id)?;
            let c = get(p, *id)?;
            let Content::Multicam { multicam, .. } = c.content else { return invalid("This is not a multicam clip.") };
            let content = Content::Multicam { multicam, angle: *angle };
            accepts(p, l.kind, &content)?;
            let target = if *frame > c.start && *frame < c.end() {
                let new = split_track_at(p, l.track, *frame)?.unwrap();
                out.created.push(new);
                new
            } else {
                *id
            };
            clip(p, target)?.content = content;
            let c = get(p, target)?;
            if p.source_duration(&c.content).is_some_and(|total| c.src_in + c.source_span(l.rate) > total + 0.1) {
                out.notes.push("This camera ends before the clip does. Its last picture stands still from there.".into());
            }
        }

        SetCaptions { sequence, track: tid, name, lines, style } => {
            let style = clean_params(registry::generator("caption").unwrap(), style)?;
            let tid = match tid {
                Some(t) => {
                    if open_track(p, *t)?.kind != TrackKind::Caption {
                        return invalid("Captions need a caption track.");
                    }
                    *t
                }
                None => {
                    let t = add_track(p, *sequence, TrackKind::Caption, Some(name.clone().unwrap_or_else(|| "Captions".into())), None, Some(TrackRole::Caption))?;
                    out.created.push(t);
                    t
                }
            };
            let rate = track_rate(p, tid)?.1;
            let mut sorted: Vec<&CaptionLine> = lines.iter().filter(|l| l.duration > 0 && !l.text.trim().is_empty()).collect();
            sorted.sort_by_key(|l| l.start);
            let mut clips: Vec<Arc<Clip>> = vec![];
            for l in sorted {
                let start = near(l.start).max(clips.last().map_or(0, |c| c.end()));
                let duration = near(l.start) + near(l.duration) - start;
                if duration < 1 {
                    continue;
                }
                let words = if l.words.is_empty() { captions::fit_words(&l.text, rate.seconds(duration)) } else { l.words.clone() };
                let mut c = Clip::new(p.new_id(), short_name(&l.text), Content::Caption { words }, start, duration);
                c.params.insert("text".into(), Param::from(l.text.trim()));
                clips.push(Arc::new(c));
            }
            let t = open_track(p, tid)?;
            t.clips = clips;
            if !style.is_empty() {
                t.style = style;
            }
        }
        SetCaptionText { clip: id, text } => {
            let rate = locate(p, *id)?.rate;
            let c = clip(p, *id)?;
            let secs = rate.seconds(c.duration);
            let Content::Caption { words } = &mut c.content else { return invalid("This is not a caption.") };
            *words = captions::refit(words, text, secs);
            c.name = short_name(text);
            c.params.insert("text".into(), Param::from(text.trim()));
        }
        GoOn { command } => {
            let was = std::mem::replace(&mut out.go_on, true);
            let done = run(p, command, out);
            out.go_on = was;
            done?;
        }
        PutInStep { ids } => ripple::put_in_step(p, ids, out)?,
        Batch { commands, .. } => {
            let before = p.sequences.clone();
            for (i, c) in commands.iter().enumerate() {
                run(p, c, out).map_err(|e| EditError::Invalid(format!("Step {} ({}) failed: {e}", i + 1, c.label())))?;
                tidy_since(p, &before);
            }
        }
    }
    Ok(())
}

fn default_name(p: &Project, c: &Content) -> String {
    match c {
        Content::Media { media } => p.media(*media).map(|m| m.name.clone()).unwrap_or_default(),
        Content::Generator { kind } => registry::generator(kind).map(|d| d.name.to_string()).unwrap_or_default(),
        Content::Sequence { sequence } => p.sequence(*sequence).map(|s| s.name.clone()).unwrap_or_default(),
        Content::Multicam { multicam, .. } => p.multicam(*multicam).map(|s| s.name.clone()).unwrap_or_default(),
        Content::Adjustment => "Adjustment".into(),
        Content::Camera => "Camera".into(),
        Content::Null => "Null".into(),
        Content::Caption { .. } => "Caption".into(),
    }
}

pub(crate) fn check_settings(s: &SequenceSettings) -> EditResult<()> {
    if !(16..=16384).contains(&s.width) || !(16..=16384).contains(&s.height) {
        return invalid("Width and height must be between 16 and 16384.");
    }
    if s.rate.num == 0 || s.rate.den == 0 || !(1.0..=240.0).contains(&s.rate.fps()) {
        return invalid("The frame rate must be between 1 and 240.");
    }
    if !(8000..=192000).contains(&s.sample_rate) {
        return invalid("The sample rate must be between 8000 and 192000.");
    }
    Ok(())
}

fn check_length(i: &MediaInfo) -> EditResult<()> {
    if in_reach(i.duration) && i.duration >= 0.0 { Ok(()) } else { invalid("The length of this file is not a number of seconds.") }
}

fn check_angles(p: &Project, angles: &[Angle], audio: Option<usize>) -> EditResult<()> {
    if angles.len() < 2 {
        return invalid("A multicam needs at least two angles.");
    }
    for a in angles {
        if !in_reach(a.offset) {
            return invalid("The offset of an angle needs a number of seconds.");
        }
        if a.sure.is_some_and(|s| !(0.0..=1.0).contains(&s)) {
            return invalid("How sure a match is goes from 0 to 1.");
        }
        p.media(a.media).ok_or(EditError::NotFound { what: "media item", id: a.media })?;
    }
    if audio.is_some_and(|a| a >= angles.len()) {
        return invalid("The sound angle does not exist.");
    }
    Ok(())
}

fn check_graph(g: &Graph) -> EditResult<()> {
    if g.nodes.len() > 500 {
        return invalid("A graph can have up to 500 nodes.");
    }
    let node = |id: Id| g.nodes.iter().find(|n| n.id == id);
    if node(g.output).is_none() {
        return invalid("The graph output does not name a node.");
    }
    fn walk(g: &Graph, id: Id, path: &mut Vec<Id>, done: &mut BTreeSet<Id>) -> Result<(), String> {
        if path.contains(&id) {
            return Err("The graph has a loop.".into());
        }
        if !done.insert(id) {
            return Ok(());
        }
        let n = g.nodes.iter().find(|n| n.id == id).ok_or(format!("Node {id} does not exist."))?;
        match &n.kind {
            NodeKind::Effect(k) if registry::effect(k).is_none() => return Err(format!("'{k}' is not an effect.")),
            NodeKind::Generator(k) if registry::generator(k).is_none() => return Err(format!("'{k}' is not a generator.")),
            _ => {}
        }
        path.push(id);
        for i in n.inputs.iter().flatten() {
            walk(g, *i, path, done)?;
        }
        path.pop();
        Ok(())
    }
    walk(g, g.output, &mut vec![], &mut BTreeSet::new()).map_err(EditError::Invalid)
}

fn retime(s: &mut Sequence, old: Rate, new: Rate) {
    let f = |v: i64| new.frames(old.seconds(v));
    let map = |m: &mut ParamMap| {
        for q in m.values_mut() {
            q.keys.iter_mut().for_each(|k| k.t = f(k.t));
            q.keys.dedup_by_key(|k| k.t);
        }
    };
    for t in &mut s.tracks {
        let t = Arc::make_mut(t);
        map(&mut t.channel.params);
        t.channel.effects.iter_mut().for_each(|e| map(&mut e.params));
        let mut last = 0;
        for c in &mut t.clips {
            let c = Arc::make_mut(c);
            let (a, b) = (f(c.start).max(last), f(c.end()));
            c.start = a;
            c.duration = (b - a).max(1);
            last = c.end();
            map(&mut c.transform);
            map(&mut c.params);
            map(&mut c.audio.params);
            c.effects.iter_mut().chain(c.audio.effects.iter_mut()).for_each(|e| map(&mut e.params));
            for m in &mut c.masks {
                map(&mut m.params);
                m.sure.iter_mut().for_each(|s| s.0 = f(s.0));
                m.sure.dedup_by_key(|s| s.0);
            }
            if let Some(r) = &mut c.speed.ramp {
                r.keys.iter_mut().for_each(|k| k.t = f(k.t));
            }
            for k in ["fade_in", "fade_out"] {
                if let Some(q) = c.audio.params.get_mut(k) {
                    q.value = Value::Num(f(q.value.num() as i64) as f64);
                }
            }
        }
        for tr in &mut t.transitions {
            tr.duration = f(tr.duration).max(1);
        }
    }
    map(&mut s.master.params);
    s.master.effects.iter_mut().for_each(|e| map(&mut e.params));
    for m in &mut s.markers {
        (m.frame, m.duration) = (f(m.frame), f(m.duration));
    }
    for n in &mut s.notes {
        n.frame = f(n.frame);
    }
    scenes::retime(s, f);
    s.mark_in = s.mark_in.map(f);
    s.mark_out = s.mark_out.map(f);
}

/// Points effects that listen to another track at its copy.
fn follow_tracks(s: &mut Sequence, copies: &BTreeMap<Id, Id>) {
    for t in &mut s.tracks {
        for e in &mut Arc::make_mut(t).channel.effects {
            if let Some(q) = e.params.get_mut("sidechain")
                && let Some(n) = copies.get(&(q.value.num() as Id))
            {
                q.value = Value::Num(*n as f64);
            }
        }
    }
}

fn nest(p: &mut Project, ids: &[Id], name: &str, title: bool, out: &mut Outcome) -> EditResult<()> {
    let all = with_links(p, ids, true)?;
    let Some(first) = all.first() else { return invalid("Choose at least one clip.") };
    let sid = locate(p, *first)?.sequence;
    let settings = p.sequence(sid).unwrap().settings.clone();
    let unnamed = if title { titles::label_of(p, &all) } else { "Compound clip".into() };
    let mut inner = p.blank_sequence(if name.trim().is_empty() { &unnamed } else { name.trim() }, settings);
    inner.tracks.clear();
    inner.title = title;
    let s = p.sequence(sid).unwrap().clone();
    let (mut from, mut to) = (i64::MAX, 0);
    let mut spots: Vec<(TrackKind, Id)> = vec![];
    for t in &s.tracks {
        let picked: Vec<Arc<Clip>> = t.clips.iter().filter(|c| all.contains(&c.id)).cloned().collect();
        if picked.is_empty() {
            continue;
        }
        if t.locked {
            return Err(EditError::Locked(t.name.clone()));
        }
        if title && t.kind != TrackKind::Video {
            return invalid("A title is made of picture clips. Leave sound and captions out.");
        }
        from = from.min(picked[0].start);
        to = to.max(picked.last().unwrap().end());
        let mut copy = (**t).clone();
        copy.id = p.new_id();
        copy.clips = picked;
        // The compound clip lies on the first track of each kind, whose own settings still reach it.
        if !spots.iter().any(|(k, _)| *k == t.kind) {
            copy.channel = ChannelStrip::default();
        }
        copy.locked = false;
        for tr in &mut copy.transitions {
            tr.id = p.new_id();
        }
        spots.push((t.kind, t.id));
        inner.tracks.push(Arc::new(copy));
    }
    if spots.is_empty() {
        return invalid("Those clips are not in this sequence.");
    }
    let copies = spots.iter().zip(&inner.tracks).map(|((_, old), t)| (*old, t.id)).collect();
    follow_tracks(&mut inner, &copies);
    for t in &mut inner.tracks {
        let t = Arc::make_mut(t);
        t.channel.effects.iter_mut().for_each(|e| e.id = p.new_id());
        for c in &mut t.clips {
            Arc::make_mut(c).start -= from;
        }
    }
    for id in &all {
        let l = locate(p, *id)?;
        track(p, l.track)?.clips.retain(|c| c.id != *id);
    }
    let made = title.then(|| titles::memory(&inner.tracks.iter().flat_map(|t| t.clips.iter().cloned()).collect::<Vec<_>>())).flatten();
    if made.is_some() {
        // The clip of the title remembers it for all of them.
        inner.tracks.iter_mut().flat_map(|t| &mut Arc::make_mut(t).clips).for_each(|c| Arc::make_mut(c).made = None);
    }
    if title {
        titles::name_layers(&mut inner);
    }
    let inner_id = inner.id;
    let label = inner.name.clone();
    p.sequences.push(Arc::new(inner));
    out.created.push(inner_id);
    let video = spots.iter().find(|(k, _)| *k != TrackKind::Audio).map(|(k, t)| if *k == TrackKind::Video { Ok(*t) } else { free_track(p, sid, TrackKind::Video, None) }).transpose()?;
    let audio = spots.iter().find(|(k, _)| *k == TrackKind::Audio).map(|(_, t)| *t);
    let link = (video.is_some() && audio.is_some()).then(|| p.new_id());
    for t in [video, audio].into_iter().flatten() {
        let id = p.new_id();
        let mut c = Clip::new(id, label.clone(), Content::Sequence { sequence: inner_id }, from, to - from);
        c.link = link;
        c.made = made.clone();
        clear(p, t, c.start, c.end(), &[])?;
        insert_sorted(open_track(p, t)?, c);
        out.created.push(id);
        if title {
            titles::mark_track(p, t);
        }
    }
    Ok(())
}
