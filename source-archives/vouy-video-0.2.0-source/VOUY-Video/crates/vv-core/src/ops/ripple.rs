//! Ripples: everything after a frame moves by the same amount, so picture and sound stay in step. When a clip is in the way,
//! the ripple stops there and the outcome names it. With `GoOn` it goes on, and what has no room comes late.

use super::{clear, clip, cut_apart, get, insert_sorted, invalid, locate, near, open_track, scenes, seq, track, track_rate, with_links};
use crate::editor::{Blocked, EditResult, InTheWay, Outcome, Why};
use crate::model::*;
use crate::query;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Whether a ripple moves the clips of a track.
fn goes(t: &Track, always: &[Id]) -> bool {
    !t.locked && (t.sync || always.contains(&t.id))
}

/// Clips on tracks that stay, which are linked to clips that move: the first one on each track. `part` gives the frame from
/// which a clip moves, or nothing when it stays.
fn tied(s: &Sequence, always: &[Id], part: impl Fn(&Clip) -> Option<i64>) -> Vec<InTheWay> {
    let mut still: HashMap<Id, Vec<(&Arc<Track>, &Arc<Clip>)>> = HashMap::new();
    for t in s.tracks.iter().filter(|t| !goes(t, always)) {
        for c in &t.clips {
            if let Some(l) = c.link {
                still.entry(l).or_default().push((t, c));
            }
        }
    }
    if still.is_empty() {
        return vec![];
    }
    let mut first: BTreeMap<Id, (&Arc<Track>, &Arc<Clip>, Id)> = BTreeMap::new();
    for c in s.tracks.iter().filter(|t| goes(t, always)).flat_map(|t| &t.clips) {
        let Some(from) = c.link.filter(|l| still.contains_key(l)).and_then(|_| part(c)) else { continue };
        for (t, o) in still[&c.link.unwrap()].iter().filter(|(_, o)| o.start < c.end() && o.end() > from) {
            let e = first.entry(t.id).or_insert((t, o, c.id));
            if o.start < e.1.start {
                *e = (t, o, c.id);
            }
        }
    }
    first.into_values().map(|(t, o, stuck)| InTheWay { clip: Some(o.id), name: o.name.clone(), track: t.id, frame: o.start, stuck, room: 0, why: if t.locked { Why::Locked } else { Why::Apart } }).collect()
}

/// Clips that began before `at` and go along all the same, because they are linked to one that moves.
fn early(s: &Sequence, at: i64, always: &[Id], except: &[Id]) -> Vec<Id> {
    let own = || s.tracks.iter().filter(|t| goes(t, always)).flat_map(|t| &t.clips).filter(|c| c.link.is_some() && !except.contains(&c.id));
    let links: HashSet<Id> = own().filter(|c| c.start < at && c.end() > at).filter_map(|c| c.link).collect();
    if links.is_empty() {
        return vec![];
    }
    let mut groups: BTreeMap<Id, Vec<&Arc<Clip>>> = BTreeMap::new();
    for c in own().filter(|c| c.link.is_some_and(|l| links.contains(&l))) {
        groups.entry(c.link.unwrap()).or_default().push(c);
    }
    let mut out = vec![];
    for g in groups.into_values() {
        let (mut go, mut rest): (Vec<_>, Vec<_>) = g.into_iter().partition(|c| c.start >= at);
        while let Some(i) = rest.iter().position(|c| go.iter().any(|m| m.start < c.end() && m.end() > c.start)) {
            let c = rest.remove(i);
            out.push(c.id);
            go.push(c);
        }
    }
    out
}

/// The first clip on each track that a ripple to the left would run into, with the room there is before it.
fn walls(s: &Sequence, delta: i64, always: &[Id], moves: impl Fn(&Clip) -> bool) -> Vec<InTheWay> {
    let mut v = vec![];
    for t in s.tracks.iter().filter(|t| goes(t, always)) {
        let mut before: Option<&Arc<Clip>> = None;
        let mut least: Option<InTheWay> = None;
        let mut open = true;
        for c in &t.clips {
            if !moves(c) {
                (before, open) = (Some(c), true);
                continue;
            }
            if std::mem::take(&mut open) {
                let end = before.map_or(0, |b| b.end());
                let room = (c.start - end).max(0);
                if room < -delta && least.as_ref().is_none_or(|l| room < l.room) {
                    least = Some(InTheWay { clip: before.map(|b| b.id), name: before.map(|b| b.name.clone()).unwrap_or_default(), track: t.id, frame: end, stuck: c.id, room, why: Why::NoRoom });
                }
            }
        }
        v.extend(least);
    }
    v
}

/// Moves everything that starts at or after `at` by `delta` frames, on all tracks with sync and on the ones in `always`.
/// Returns how far it went: less than `delta` when something is in the way, and then `out` says what.
pub(super) fn ripple(p: &mut Project, sequence: Id, at: i64, delta: i64, always: &[Id], except: &[Id], out: &mut Outcome) -> EditResult<i64> {
    if delta == 0 {
        return Ok(0);
    }
    let go_on = out.go_on;
    let s = seq(p, sequence)?;
    for t in s.tracks.iter_mut().filter(|t| !t.clips.is_sorted_by_key(|c| c.start)) {
        Arc::make_mut(t).clips.sort_by_key(|c| c.start);
    }
    let early = early(s, at, always, except);
    let moves = |c: &Clip| (c.start >= at || early.contains(&c.id)) && !except.contains(&c.id);
    let mut stops = tied(s, always, |c| moves(c).then_some(c.start));
    if delta < 0 {
        stops.extend(walls(s, delta, always, moves));
    }
    stops.sort_by_key(|w| (w.room, w.frame));
    let far = stops.first().map_or(i64::MAX, |w| w.room);
    let delta = if go_on || stops.is_empty() {
        delta
    } else {
        let d = delta.signum() * delta.abs().min(far);
        stopped(out, s, Blocked { sequence, at, wanted: delta, moved: d, went_on: false, clips: std::mem::take(&mut stops) });
        d
    };
    if delta == 0 {
        return Ok(0);
    }
    if !stops.is_empty() {
        out.blocked.push(Blocked { sequence, at, wanted: delta, moved: delta, went_on: true, clips: stops });
    }
    out.rippled = true;
    for t in s.tracks.iter_mut().filter(|t| goes(t, always)) {
        if !t.clips.iter().any(|c| moves(c)) {
            continue;
        }
        let t = Arc::make_mut(t);
        // A clip that runs into the one before it stops there. After the next gap that is long enough, all is in step again.
        let (mut wall, mut all, mut stuck, mut late) = (0, 0, 0, 0);
        for c in &mut t.clips {
            if !moves(c) {
                wall = wall.max(c.end());
                continue;
            }
            all += 1;
            let to = (c.start + delta).max(wall.min(c.start));
            if to > c.start + delta {
                (stuck, late) = (stuck + 1, late.max(to - c.start - delta));
            }
            wall = to + c.duration;
            Arc::make_mut(c).start = to;
        }
        if stuck > 0 {
            let clips = if stuck == 1 { format!("One clip on {} comes {late} frames", t.shown_name()) } else { format!("{stuck} clips on {} come up to {late} frames", t.shown_name()) };
            let rest = if stuck < all { " The clips after that are in step." } else { "" };
            out.notes.push(format!("{clips} too late, because there was no room to move {} frames.{rest}", -delta));
        }
    }
    // What lay in time that is gone now lies at the cut, not on what moved there.
    let cut = at.saturating_add(delta.min(0)).max(0);
    let map = |f: i64| if f >= at { f.saturating_add(delta).max(cut) } else { f.min(cut) };
    s.markers.iter_mut().for_each(|m| m.frame = map(m.frame));
    s.notes.iter_mut().for_each(|n| n.frame = map(n.frame));
    scenes::shift(s, at, delta);
    Ok(delta)
}

fn whose(s: &Sequence, w: &InTheWay) -> String {
    let track = s.track(w.track).map_or("", |t| t.shown_name());
    match (w.why, w.clip) {
        (_, None) => format!("the start of the film on {track} is in the way"),
        (Why::NoRoom, _) => format!("'{}' on {track} is in the way at {}", w.name, s.settings.rate.clock(w.frame)),
        (Why::Locked, _) => format!("'{}' belongs to a clip that would move, and {track} is locked", w.name),
        (Why::Apart, _) => format!("'{}' belongs to a clip that would move, and {track} does not move with the others", w.name),
    }
}

/// Keeps what stopped a ripple, with a sentence.
fn stopped(out: &mut Outcome, s: &Sequence, b: Blocked) {
    if let Some(w) = b.clips.first() {
        let why = whose(s, w);
        out.notes.push(match b.moved.abs() {
            0 => format!("Nothing after {} moved, so that all stays in step: {why}.", s.settings.rate.clock(b.at)),
            n => format!("What comes after moved {n} of {} frames, so that all stays in step: {why}.", b.wanted.abs()),
        });
    }
    out.blocked.push(b);
}

/// Clips are often cut at `at` before a ripple, and only the part after it moves. This finds what is linked to such a part
/// and stays, before the cut hides it.
fn across(s: &Sequence, at: i64, always: &[Id], cuts: impl Fn(Id) -> bool) -> Vec<InTheWay> {
    let on: HashSet<Id> = s.tracks.iter().filter(|t| cuts(t.id)).filter_map(|t| t.clip_at(at)).filter(|c| c.start < at).map(|c| c.id).collect();
    tied(s, always, |c| on.contains(&c.id).then_some(at))
}

/// Makes room for `frames` at a frame. Clips that lie across it are cut on `tracks`, and with them what they are linked to.
pub(super) fn open(p: &mut Project, sequence: Id, at: i64, frames: i64, tracks: &[Id], except: &[Id], out: &mut Outcome) -> EditResult<()> {
    let s = p.sequence(sequence).ok_or(crate::EditError::NotFound { what: "sequence", id: sequence })?;
    let over = |t: &Track| t.clip_at(at).filter(|c| c.start < at).and_then(|c| c.link);
    let links: Vec<Id> = s.tracks.iter().filter(|t| tracks.contains(&t.id)).filter_map(|t| over(t)).collect();
    let cuts: Vec<Id> = s.tracks.iter().filter(|t| tracks.contains(&t.id) || goes(t, tracks) && over(t).is_some_and(|l| links.contains(&l))).map(|t| t.id).collect();
    let stops = if out.go_on { vec![] } else { across(s, at, tracks, |t| cuts.contains(&t)) };
    if let Some(w) = stops.first() {
        return invalid(format!("There can be no room at {}, because {}. Nothing was changed.", s.settings.rate.clock(at), whose(s, w)));
    }
    let time = s.settings.rate.clock(at);
    super::split_tracks(p, cuts, at)?;
    let blocked = out.blocked.len();
    if ripple(p, sequence, at, frames, tracks, except, out)? != frames {
        let why = out.blocked.get(blocked).and_then(|b| b.clips.first()).zip(p.sequence(sequence)).map(|(w, s)| whose(s, w)).unwrap_or_default();
        return invalid(format!("There can be no room at {time}, because {why}. Nothing was changed."));
    }
    Ok(())
}

/// Makes clips longer by `by` frames, or shorter, with `change`, and moves what comes after. The clips change only as far as
/// the ripple goes, so no gap opens. Returns how far that was.
pub(super) fn resize(p: &mut Project, sequence: Id, at: i64, by: i64, always: &[Id], group: &[Id], out: &mut Outcome, change: impl Fn(&mut Project, i64) -> EditResult<()>) -> EditResult<i64> {
    if by > 0 {
        let moved = ripple(p, sequence, at, by, always, group, out)?;
        change(p, moved)?;
        return Ok(moved);
    }
    let mut q = p.clone();
    change(&mut q, by)?;
    let moved = ripple(&mut q, sequence, at, by, always, group, out)?;
    if moved != by {
        q = p.clone();
        change(&mut q, moved)?;
        ripple(&mut q, sequence, at, moved, always, group, &mut Outcome::default())?;
        out.rippled |= moved != 0;
    }
    *p = q;
    Ok(moved)
}

pub(super) fn extract(p: &mut Project, sequence: Id, from: i64, to: i64, out: &mut Outcome) -> EditResult<()> {
    if to <= from {
        return invalid("The end must come after the start.");
    }
    let s = p.sequence(sequence).ok_or(crate::EditError::NotFound { what: "sequence", id: sequence })?.clone();
    let ids: Vec<Id> = s.tracks.iter().filter(|t| t.sync && !t.locked).map(|t| t.id).collect();
    let stops = if out.go_on { vec![] } else { across(&s, to, &ids, |t| ids.contains(&t)) };
    let mut halves = vec![];
    for t in &ids {
        halves.extend(clear(p, *t, from, to, &[])?);
    }
    cut_apart(p, &halves, to);
    if stops.is_empty() {
        ripple(p, sequence, to, from - to, &ids, &[], out)?;
    } else {
        stopped(out, &s, Blocked { sequence, at: to, wanted: from - to, moved: 0, went_on: false, clips: stops });
    }
    Ok(())
}

/// Closes the gaps of one track. What is linked to its clips goes with them, nothing else moves.
pub(super) fn close_gaps(p: &mut Project, on: Id, out: &mut Outcome) -> EditResult<()> {
    open_track(p, on)?;
    let (sequence, _) = track_rate(p, on)?;
    let go_on = out.go_on;
    let s = seq(p, sequence)?;
    let own = s.tracks.iter().position(|t| t.id == on).unwrap();
    let mut links: HashMap<Id, Vec<(usize, usize)>> = HashMap::new();
    for (i, t) in s.tracks.iter().enumerate().filter(|(i, _)| *i != own) {
        for (k, c) in t.clips.iter().enumerate() {
            if let Some(l) = c.link {
                links.entry(l).or_default().push((i, k));
            }
        }
    }
    let (mut at, mut stops, mut first) = (0, vec![], None);
    for k in 0..s.tracks[own].clips.len() {
        let c = s.tracks[own].clips[k].clone();
        let want = at - c.start;
        let mut far = want;
        let with: Vec<(usize, usize)> = c.link.and_then(|l| links.get(&l)).into_iter().flatten().copied().filter(|(i, j)| s.tracks[*i].clips[*j].start < c.end() && s.tracks[*i].clips[*j].end() > c.start).collect();
        for (i, j) in with.iter().filter(|_| want != 0) {
            let (t, o) = (&s.tracks[*i], &s.tracks[*i].clips[*j]);
            let before = j.checked_sub(1).map(|j| &t.clips[j]);
            let room = if t.locked { 0 } else { (o.start - before.map_or(0, |b| b.end())).max(0) };
            if room < -want {
                far = far.max(-room);
                let (clip, name, frame, why) = if t.locked { (Some(o.id), o.name.clone(), o.start, Why::Locked) } else { (before.map(|b| b.id), before.map(|b| b.name.clone()).unwrap_or_default(), before.map_or(0, |b| b.end()), Why::NoRoom) };
                stops.push(InTheWay { clip, name, track: t.id, frame, stuck: o.id, room, why });
                first.get_or_insert((c.start, want, far));
            }
        }
        let go = if go_on { want } else { far };
        if go != 0 {
            for (i, j) in with {
                if s.tracks[i].locked {
                    continue;
                }
                let before = j.checked_sub(1).map_or(0, |j| s.tracks[i].clips[j].end());
                let o = &mut Arc::make_mut(&mut s.tracks[i]).clips[j];
                let to = (o.start + go).max(before.min(o.start));
                Arc::make_mut(o).start = to;
            }
            Arc::make_mut(&mut Arc::make_mut(&mut s.tracks[own]).clips[k]).start += go;
        }
        at = c.end() + go;
    }
    if let Some((at, wanted, moved)) = first {
        let b = Blocked { sequence, at, wanted, moved: if go_on { wanted } else { moved }, went_on: go_on, clips: stops };
        if go_on {
            out.blocked.push(b);
        } else {
            let n = b.clips.len();
            let why = whose(s, &b.clips[0]);
            out.notes.push(format!("{} open, so that all stays in step: {why}.", if n == 1 { "One gap stays".to_string() } else { format!("{n} gaps stay") }));
            out.blocked.push(b);
        }
    }
    Ok(())
}

/// How much holds a clip in its place: neighbours it touches, transitions, clips that follow it or use it as a matte, a group.
fn hold(s: &Sequence, t: &Track, c: &Clip) -> usize {
    let neighbours = t.clips.iter().filter(|o| o.id != c.id && (o.end() == c.start || o.start == c.end())).count();
    let cuts = t.transitions.iter().filter(|x| [x.left, x.right].contains(&Some(c.id))).count();
    let uses = |o: &Clip| o.parent == Some(c.id) || o.masks.iter().any(|m| matches!(m.shape, MaskShape::Matte { clip, .. } if clip == c.id));
    neighbours + 2 * cuts + s.clips().filter(|(_, o)| uses(o)).count() + c.group.is_some() as usize
}

/// Brings clips back in step with what they are linked to, by moving the one that nothing else holds.
pub(super) fn put_in_step(p: &mut Project, ids: &[Id], out: &mut Outcome) -> EditResult<()> {
    let Some(first) = ids.first() else { return invalid("Choose the clips to bring back in step.") };
    let sequence = locate(p, *first)?.sequence;
    let mut links: BTreeSet<Id> = BTreeSet::new();
    for id in with_links(p, ids, false)? {
        if locate(p, id)?.sequence != sequence {
            return invalid("Choose clips of one sequence.");
        }
        links.extend(get(p, id)?.link);
    }
    let rows = |p: &Project| -> Vec<query::OutOfStep> { p.sequence(sequence).map(|s| query::out_of_step(s)).unwrap_or_default().into_iter().filter(|r| p.sequence(sequence).and_then(|s| s.find_clip(r.clip)).is_some_and(|(_, c)| c.link.is_some_and(|l| links.contains(&l)))).collect() };
    let mut open = rows(p);
    if open.is_empty() {
        out.notes.push("These clips are in step already.".into());
        return Ok(());
    }
    let all = open.len();
    // One move can make room for the next, so what found none is tried again.
    loop {
        // From the side to which the clips go.
        open.sort_by_key(|r| (r.frames < 0, if r.frames < 0 { -r.start } else { r.start }));
        let mut moved = false;
        for r in &open {
            let s = p.sequence(sequence).unwrap();
            // Two clips that go to the same side may both be late behind one other clip, so each pair is read again.
            let (Some((ta, a)), Some((tb, b))) = (s.find_clip(r.clip), s.find_clip(r.other)) else { continue };
            let Some(n) = query::frames_apart(a, b, s.settings.rate).filter(|n| *n != 0) else { continue };
            let free = |t: &Track, c: &Clip, by: i64| !t.locked && c.start + by >= 0 && t.is_free(c.start + by, c.end() + by, &[c.id]);
            // Of two that can both go, the sound goes, because the cut is made on the picture.
            let ways = [(ta, a, -n), (tb, b, n)];
            let best = ways.into_iter().filter(|(t, c, by)| free(t, c, *by)).min_by_key(|(t, c, _)| (hold(s, t, c), t.kind != TrackKind::Audio));
            if let Some((t, c, by)) = best.map(|(t, c, by)| (t.id, c.id, by)) {
                let mut c = (*get(p, c)?).clone();
                c.start = near(c.start + by);
                let t = track(p, t)?;
                t.clips.retain(|o| o.id != c.id);
                insert_sorted(t, c);
                moved = true;
            }
        }
        open = rows(p);
        if open.is_empty() || !moved {
            break;
        }
    }
    let Some(r) = open.first() else { return Ok(()) };
    let s = p.sequence(sequence).unwrap();
    let (Some((t, c)), Some((_, o))) = (s.find_clip(r.clip), s.find_clip(r.other)) else { return Ok(()) };
    let (from, to) = (c.start - r.frames, c.end() - r.frames);
    let why = match t.clips.iter().find(|x| x.id != c.id && x.start < to && x.end() > from) {
        _ if t.locked => format!("{} is locked", t.shown_name()),
        Some(x) => format!("'{}' on {} is in the way at {}", x.name, t.shown_name(), s.settings.rate.clock(if x.start < c.start { x.end() } else { x.start })),
        None => format!("'{}' would begin before the film", c.name),
    };
    let text = format!("'{}' stays {} frames {} than '{}', because {why}.", c.name, r.frames.abs(), if r.frames > 0 { "later" } else { "earlier" }, o.name);
    if open.len() == all {
        return invalid(text);
    }
    let rest = open.len() - 1;
    out.notes.push(if rest == 0 { text } else { format!("{text} {rest} more could not go back.") });
    Ok(())
}

/// Where a clip that was in the way is after all of a command is done.
pub(super) fn settle(p: &Project, out: &mut Outcome) {
    for w in out.blocked.iter_mut().flat_map(|b| &mut b.clips) {
        if let Some((_, _, c)) = w.clip.and_then(|id| p.find_clip(id)) {
            w.frame = if w.why == Why::NoRoom { c.end() } else { c.start };
        }
    }
}

pub(super) fn set(p: &mut Project, c: Clip) -> EditResult<()> {
    let place = clip(p, c.id)?;
    *place = c;
    Ok(())
}
