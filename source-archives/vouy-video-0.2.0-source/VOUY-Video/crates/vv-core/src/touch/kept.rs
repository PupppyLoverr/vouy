//! Whether a ripple edit inside one stretch of a film left everything outside it as it was: the same content, in the same
//! order and at the same distances, with all that comes after the stretch moved by one amount.

use super::{Touch, same_but_place};
use crate::model::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Later than anything in a film.
const END: i64 = i64::MAX / 4;

pub(crate) struct Kept {
    /// How much longer the stretch became, and how far everything after it moved.
    pub by: i64,
    /// Where the stretch ended before. Later than any frame when nothing lay after it.
    pub end: i64,
    /// Both states without what lies outside, so that what still differs is a change inside.
    pub before: Sequence,
    pub after: Sequence,
}

fn at(s: &Sequence, frame: i64) -> String {
    s.settings.rate.timecode(frame.max(0))
}

fn clip_on(s: &Sequence, t: &Track, c: &Clip) -> String {
    format!("'{}' on track '{}' at {}", c.name, t.name, at(s, c.start))
}

/// By how much the things after `y` moved, going by the first ones. None when nothing is there.
fn moved(b: &Sequence, a: &Sequence, x: i64, y: i64) -> Option<i64> {
    let now = |c: &Clip| a.find_clip(c.id).map_or(0, |(_, n)| n.start - c.start);
    let mut by: Vec<i64> = b.tracks.iter().filter_map(|t| t.clips.iter().find(|c| c.start >= y)).map(|c| now(c)).collect();
    by.extend(b.scenes.iter().filter(|s| s.end() > y).filter_map(|s| a.scene(s.id).map(|n| if s.start >= y { n.start - s.start } else { n.end() - s.end() })));
    by.extend(b.markers.iter().filter(|m| m.frame >= y).filter_map(|m| Some(a.markers.iter().find(|n| n.id == m.id)?.frame - m.frame)));
    by.extend(b.notes.iter().filter(|m| m.frame >= y).filter_map(|m| Some(a.note(m.id)?.frame - m.frame)));
    let across = b.clips().filter(|(_, c)| c.start < y && c.end() > y).map(|(_, c)| if c.start >= x { now(c) } else { 0 });
    by.extend(across.chain(b.markers.iter().filter(|m| m.frame < y && m.frame + m.duration > y).map(|_| 0)));
    by.iter().copied().find(|n| *n != 0).or(by.first().copied())
}

/// Compares everything outside `[x, y)`. `scene` is the scene that the stretch is, if it is one. The error is a sentence that
/// says what outside would not stay as it was. `ripple` is how far things moved inside when nothing lies after the stretch.
pub(crate) fn compare(b: &Sequence, a: &Sequence, who: &str, (x, y): (i64, i64), scene: Option<Id>, ripple: i64) -> Result<Kept, String> {
    let (by, y) = match scene {
        Some(id) => match (b.scene(id), a.scene(id)) {
            (Some(o), Some(n)) if o.start == n.start => (n.duration - o.duration, y),
            (Some(_), Some(n)) => return Err(format!("the scene would begin at {}", at(a, n.start))),
            _ => return Err("the scene itself would go".into()),
        },
        None => match moved(b, a, x, y) {
            Some(by) => (by, y),
            None => (0, END),
        },
    };
    let mut kept = Kept { by, end: y, before: b.clone(), after: a.clone() };
    let frames = |n: i64| if n.abs() == 1 { "1 frame".to_string() } else { format!("{} frames", n.abs()) };
    let rest = || format!("what comes after moves by {}", frames(by));
    for tb in &b.tracks {
        // A track that is gone stays in the first state, where the difference is found.
        let Some(k) = a.tracks.iter().position(|t| t.id == tb.id) else { continue };
        let ta = &a.tracks[k];
        let now: HashMap<Id, &Arc<Clip>> = ta.clips.iter().map(|c| (c.id, c)).collect();
        let mut out: HashSet<Id> = HashSet::new();
        for c in tb.clips.iter().filter(|c| c.start < x || c.end() > y) {
            let n = now.get(&c.id).ok_or_else(|| format!("{} would go", clip_on(b, tb, c)))?;
            let still = Arc::ptr_eq(n, c) || n.start == c.start && same_but_place(c, n);
            if c.start < x && c.end() > y && by != 0 {
                return Err(format!("{} runs on past both ends of your part, so it cannot keep its place under what comes after, which moves by {}", clip_on(b, tb, c), frames(by)));
            }
            let to = if c.start < x { 0 } else { by };
            if n.start != c.start + to || !(still || same_but_place(c, n)) {
                return Err(match (still, to != 0) {
                    (true, true) if c.start < y => format!("{} runs on past the end of your part and would stay, while {}", clip_on(b, tb, c), rest()),
                    (true, true) => format!("{} would stay, while {}", clip_on(b, tb, c), rest()),
                    _ => format!("{} would change", clip_on(b, tb, c)),
                });
            }
            // What crossed one border of the stretch must not reach over the other one now.
            if c.end() <= y && n.end() > y + by {
                return Err(format!("{} would run on into what comes after your part", clip_on(b, tb, c)));
            }
            if c.start >= x && n.start < x {
                return Err(format!("{} would reach back into what comes before your part", clip_on(b, tb, c)));
            }
            out.insert(c.id);
        }
        if let Some(c) = ta.clips.iter().find(|c| !out.contains(&c.id) && (c.start < x || c.end() > y + by)) {
            return Err(format!("{} would lie outside your part", clip_on(a, ta, c)));
        }
        let mine = |t: &Track, r: &Transition, end: i64| ![r.left, r.right].into_iter().flatten().any(|c| out.contains(&c)) && t.transition_span(r).is_some_and(|(s, e)| s >= x && e <= end);
        for r in tb.transitions.iter().filter(|r| !mine(tb, r, y)) {
            if !ta.transitions.contains(r) {
                return Err(format!("the transition at {} on track '{}' would change", at(b, tb.transition_span(r).map_or(x, |s| s.0)), tb.name));
            }
        }
        if let Some(r) = ta.transitions.iter().find(|r| !mine(ta, r, y + by) && !tb.transitions.contains(r)) {
            return Err(format!("a transition at {} on track '{}' would reach past your part", at(a, ta.transition_span(r).map_or(x, |s| s.0)), ta.name));
        }
        let strip = |t: &Arc<Track>, end: i64| {
            let mut n = (**t).clone();
            n.transitions.retain(|r| mine(t, r, end));
            n.clips.retain(|c| !out.contains(&c.id));
            Arc::new(n)
        };
        let i = kept.before.tracks.iter().position(|t| t.id == tb.id).unwrap();
        (kept.before.tracks[i], kept.after.tracks[k]) = (strip(tb, y), strip(ta, y + by));
    }
    for t in a.tracks.iter().filter(|t| b.track(t.id).is_none()) {
        if let Some(c) = t.clips.iter().find(|c| c.start < x || c.end() > y + by) {
            return Err(format!("{} would lie outside your part", clip_on(a, t, c)));
        }
    }
    // Markers and notes lie at a frame. One at the end of the stretch belongs to what comes after.
    let inside = |f: i64, length: i64, end: i64| f >= x && f < end && f + length <= end;
    for m in b.markers.iter().filter(|m| !inside(m.frame, m.duration, y)) {
        let to = if m.frame < x { 0 } else { by };
        if !a.markers.iter().any(|n| n.id == m.id && *n == Marker { frame: m.frame + to, ..m.clone() }) || m.frame < x && m.frame + m.duration > y && by != 0 {
            return Err(format!("the marker '{}' at {} would not stay with what lies around it", m.name, at(b, m.frame)));
        }
        kept.before.markers.retain(|n| n.id != m.id);
        kept.after.markers.retain(|n| n.id != m.id);
    }
    if let Some(m) = kept.after.markers.iter().find(|m| !inside(m.frame, m.duration, y + by)) {
        return Err(format!("the marker '{}' would lie outside your part, at {}", m.name, at(a, m.frame)));
    }
    for m in b.notes.iter().filter(|m| !inside(m.frame, 0, y)) {
        let to = if m.frame < x { 0 } else { by };
        match kept.after.notes.iter().position(|n| n.id == m.id) {
            // An answer under a note outside is judged by who holds the note's frame, as ever.
            Some(i) if kept.after.notes[i].frame == m.frame + to => kept.after.notes[i].frame = m.frame,
            _ => return Err(format!("the note at {} would not stay with what lies around it", at(b, m.frame))),
        }
        if kept.after.note(m.id) == Some(m) {
            kept.before.notes.retain(|n| n.id != m.id);
            kept.after.notes.retain(|n| n.id != m.id);
        }
    }
    let along = if y == END { ripple } else { by };
    for m in kept.before.notes.iter().filter(|m| m.by != who) {
        // Someone else's note inside may move along with its place. Its words are theirs.
        if let Some(n) = kept.after.notes.iter_mut().find(|n| n.id == m.id && (along.min(0)..=along.max(0)).contains(&(n.frame - m.frame))) {
            n.frame = m.frame;
        }
    }
    scenes(b, a, (x, y), by, &mut kept)?;
    Ok(kept)
}

/// A clip of a sequence outside `[x, y)`, frames as they lie after the change, that shows another sequence in which something
/// changed. A compound clip can show in two places, and a change inside it counts for both.
pub(crate) fn shown_outside(before: &Project, after: &Project, who: &str, sequence: Id, (x, y): (i64, i64)) -> Option<String> {
    let s = after.sequence(sequence)?;
    for b in before.sequences.iter().filter(|b| b.id != sequence) {
        let Some(a) = after.sequence(b.id).filter(|a| !Arc::ptr_eq(a, b)) else { continue };
        let mut inner = Touch::default();
        super::sequence(b, a, who, false, &mut inner);
        if inner.is_empty() {
            continue;
        }
        if let Some((t, c)) = super::shown(after, b.id, 0).into_iter().filter(|(r, _)| r.sequence == sequence && (r.start < x || r.end > y)).find_map(|(_, id)| s.find_clip(id)) {
            return Some(format!("{} shows the same as a clip that would change", clip_on(s, t, c)));
        }
    }
    None
}

fn scenes(b: &Sequence, a: &Sequence, (x, y): (i64, i64), by: i64, kept: &mut Kept) -> Result<(), String> {
    if b.scenes.len() != a.scenes.len() || b.scenes.iter().zip(&a.scenes).any(|(o, n)| o.id != n.id) {
        return Err("the list of scenes would change".into());
    }
    let border = |was: i64, now: i64| match was {
        q if q <= x => now == q,
        q if q >= y => now == q + by,
        // Nothing comes after the stretch, so a scene in it can end where it wants to.
        _ if y == END => now >= x,
        q => now >= q.min(q + by) && now <= q.max(q + by),
    };
    for (o, n) in b.scenes.iter().zip(&a.scenes) {
        if !border(o.start, n.start) || !border(o.end(), n.end()) {
            return Err(format!("the borders of scene '{}' would not move with what lies around them", o.name));
        }
    }
    for (n, o) in kept.after.scenes.iter_mut().zip(&b.scenes) {
        (n.start, n.duration) = (o.start, o.duration);
    }
    Ok(())
}
