//! Brings a part of the film back from an older state of it: some tracks between two frames, or all of it. The rest of
//! the film stays as it is now.

use crate::editor::{EditError, EditResult};
use crate::model::*;
use crate::ops;
use std::sync::Arc;

fn used(p: &Project, sequence: Id) -> bool {
    p.sequences.iter().any(|s| s.nested().any(|n| n == sequence))
}

/// Puts back what a clip from the older film needs: its media item and the sequence it shows.
fn bring(p: &mut Project, old: &Project, clip: &Clip, depth: usize) {
    match &clip.content {
        Content::Media { media } if p.media(*media).is_none() => p.media.extend(old.media(*media).cloned()),
        Content::Multicam { multicam, .. } if p.multicam(*multicam).is_none() => p.multicams.extend(old.multicam(*multicam).cloned()),
        Content::Sequence { sequence } if depth < 8 => {
            let Some(was) = old.sequence(*sequence) else { return };
            match p.sequences.iter().position(|s| s.id == *sequence) {
                // Only a sequence that nothing else shows goes back to what it was. A shared one stays as it is now.
                Some(i) if !used(p, *sequence) => p.sequences[i] = was.clone(),
                Some(_) => return,
                None => p.sequences.push(was.clone()),
            }
            for (_, c) in was.clips() {
                bring(p, old, c, depth + 1);
            }
        }
        _ => {}
    }
}

/// Whether an id is in use where a clip would land.
fn taken(p: &Project, id: Id) -> bool {
    p.find_clip(id).is_some() || p.papers.iter().flat_map(|x| x.ids()).any(|x| x == id)
}

/// A clip that was put back: its id then and now, and what it was linked with.
struct Laid {
    was: Id,
    now: Id,
    link: Option<Id>,
}

/// Puts the older clips of one track between two frames of the older film back, `by` frames later. The place is free. A
/// track that is gone comes back first.
fn lay(p: &mut Project, old: &Project, sequence: Id, track: Id, (start, end): (i64, i64), by: i64) -> EditResult<Vec<Laid>> {
    let mut laid = vec![];
    let Some((was, old_track)) = old.sequence(sequence).and_then(|s| Some((s, s.track(track)?))) else { return Ok(laid) };
    // The older clips, cut to the range.
    let mut piece = old.clone();
    let (lo, hi) = (old_track.clips.iter().map(|c| c.start).min().unwrap_or(start).min(start), old_track.clips.iter().map(|c| c.end()).max().unwrap_or(end).max(end));
    if let Some(t) = piece.sequences.iter_mut().find(|s| s.id == sequence).and_then(|s| Arc::make_mut(s).tracks.iter_mut().find(|t| t.id == track)) {
        Arc::make_mut(t).locked = false;
    }
    piece.next_id = piece.next_id.max(p.next_id);
    ops::clear(&mut piece, track, lo, start, &[])?;
    ops::clear(&mut piece, track, end, hi, &[])?;
    p.next_id = p.next_id.max(piece.next_id);
    let cut = piece.sequence(sequence).and_then(|s| s.track(track)).cloned().unwrap_or_else(|| old_track.clone());
    let s = p.sequences.iter_mut().find(|s| s.id == sequence).map(Arc::make_mut).unwrap();
    if s.track(track).is_none() {
        let mut t = (**old_track).clone();
        t.clips.clear();
        t.transitions.clear();
        let at = was.tracks[..was.tracks.iter().position(|t| t.id == track).unwrap_or(0)].iter().rev().find_map(|n| s.tracks.iter().position(|x| x.id == n.id)).map_or(0, |i| i + 1);
        s.tracks.insert(at, Arc::new(t));
    }
    let mut clips: Vec<Clip> = cut.clips.iter().map(|c| (**c).clone()).collect();
    for c in &mut clips {
        bring(p, &piece, c, 0);
        let (was, link) = (c.id, c.link);
        if taken(p, c.id) {
            c.id = p.new_id();
            c.link = None;
            ops::fresh_ids(p, c);
        }
        c.start += by;
        laid.push(Laid { was, now: c.id, link });
    }
    let s = p.sequences.iter_mut().find(|s| s.id == sequence).map(Arc::make_mut).unwrap();
    let t = s.tracks.iter_mut().find(|t| t.id == track).map(Arc::make_mut).unwrap();
    if t.locked {
        return Err(EditError::Locked(t.name.clone()));
    }
    let now = |id: Id| laid.iter().find(|r| r.was == id).map_or(id, |r| r.now);
    for tr in &cut.transitions {
        let inside = |id: Option<Id>| id.is_none_or(|id| clips.iter().any(|c| c.id == now(id)));
        if inside(tr.left) && inside(tr.right) && !t.transitions.iter().any(|x| x.id == tr.id) {
            t.transitions.push(Transition { left: tr.left.map(now), right: tr.right.map(now), ..tr.clone() });
        }
    }
    t.clips.extend(clips.into_iter().map(Arc::new));
    t.clips.sort_by_key(|c| c.start);
    Ok(laid)
}

/// Makes `[start, end)` on these tracks of one sequence what it was in `old`. A track that is gone comes back with its clips
/// in that time. A track that `old` did not have is only emptied there. When the length of anything before it changed since,
/// the frames of `old` hold something else: `scene` finds its place by the scene.
pub fn part(p: &mut Project, old: &Project, sequence: Id, tracks: &[Id], start: i64, end: i64) -> EditResult<()> {
    if p.sequence(sequence).is_none() {
        return Err(EditError::NotFound { what: "sequence", id: sequence });
    }
    if old.sequence(sequence).is_none() {
        return Err(EditError::Invalid("The older version has no such sequence, so nothing of it can come back.".into()));
    }
    let known = crate::query::faults(p);
    for &track in tracks {
        if p.sequence(sequence).is_some_and(|s| s.track(track).is_some()) {
            ops::clear(p, track, start, end, &[])?;
        }
        lay(p, old, sequence, track, (start, end), 0)?;
    }
    ops::tidy(p);
    match crate::query::faults(p).into_iter().find(|f| !known.contains(f)) {
        Some(f) => Err(EditError::Invalid(format!("This part cannot come back alone: the film as it is now does not fit it ({}). Bring back a larger part, or the whole version.", f.trim_end_matches('.')))),
        None => Ok(()),
    }
}

/// What bringing back a scene did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneBack {
    /// How far everything after the scene moved.
    pub by: i64,
    /// Sentences for the person.
    pub notes: Vec<String>,
}

/// Brings one scene back from an older film. It is found by its id in both, so it does not matter that the scenes before it
/// became longer or shorter since. Everything after it moves to fit its older length. Music and looks stay as they are
/// today unless `all` is set: they often run over several scenes.
pub fn scene(p: &mut Project, old: &Project, sequence: Id, scene: Id, all: bool) -> EditResult<SceneBack> {
    let no = |text: String| Err(EditError::Invalid(text));
    let Some(today) = p.sequence(sequence).cloned() else { return Err(EditError::NotFound { what: "sequence", id: sequence }) };
    let Some(now) = today.scene(scene).cloned() else { return Err(EditError::NotFound { what: "scene", id: scene }) };
    let Some((then, was)) = old.sequence(sequence).and_then(|s| Some((s.clone(), s.scene(scene)?.clone()))) else { return no(format!("That version has no scene '{}'.", now.name)) };
    if then.settings.rate != today.settings.rate {
        return no(format!("The frame rate of the film was changed since, so '{}' cannot come back alone. Bring back the whole version.", now.name));
    }
    let known = crate::query::faults(p);
    let (from, to, by) = (now.start, now.end(), was.duration - now.duration);
    let stays = |t: &Track| !all && matches!(t.group(), TrackRole::Music | TrackRole::Look);
    let mut out = SceneBack { by, notes: vec![] };

    let meets = |c: &Clip, a: i64, b: i64| c.start < b && c.end() > a;
    for t in &today.tracks {
        let there = then.track(t.id);
        let used = !stays(t) && (t.clips.iter().any(|c| meets(c, from, to)) || there.is_some_and(|o| o.clips.iter().any(|c| meets(c, was.start, was.end()))));
        if t.locked && (used || by != 0 && t.clips.iter().any(|c| c.end() > to)) {
            return Err(EditError::Locked(t.name.clone()));
        }
    }
    let mut halves = vec![];
    for t in today.tracks.iter().filter(|t| !stays(t)) {
        halves.extend(ops::clear(p, t.id, from, to, &[])?);
    }
    ops::cut_apart(p, &halves, to);

    let s = p.sequences.iter_mut().find(|s| s.id == sequence).map(Arc::make_mut).unwrap();
    let mut late = vec![];
    for t in s.tracks.iter_mut().filter(|t| by != 0 && t.clips.iter().any(|c| c.end() >= to)) {
        let (kept, look) = (stays(t), t.group() == TrackRole::Look);
        let t = Arc::make_mut(t);
        let mut wall = 0;
        for c in &mut t.clips {
            if c.start >= to {
                let start = (c.start + by).max(wall);
                if start > c.start + by {
                    late.push(format!("'{}' on track '{}' comes {} frames late, because what is before it stays as long as it is.", c.name, t.name, start - c.start - by));
                }
                Arc::make_mut(c).start = start;
            } else if kept && look && c.end() >= to {
                // A look over the end of the scene still ends where it did.
                let c = Arc::make_mut(c);
                c.duration = (c.duration + by).max(1);
            }
            wall = c.end();
        }
    }
    out.notes.extend(late);
    let end = from + was.duration;
    let moved = |x: i64| if x >= to { x + by } else { x.min(end - 1).max(x.min(from)) };
    s.markers.iter_mut().for_each(|m| m.frame = moved(m.frame));
    s.notes.iter_mut().for_each(|n| n.frame = moved(n.frame));
    s.mark_in = s.mark_in.map(moved);
    s.mark_out = s.mark_out.map(|x| if x >= to { x + by } else { x.min(end) }).filter(|o| s.mark_in.is_none_or(|i| i < *o));
    for x in &mut s.scenes {
        if x.id == scene {
            x.duration = was.duration;
        } else if x.start >= to {
            x.start += by;
        }
    }

    let mut laid = vec![];
    let tracks: Vec<Id> = then.tracks.iter().filter(|t| !today.track(t.id).map_or(stays(t), |o| stays(o))).filter(|t| today.track(t.id).is_some() || t.clips.iter().any(|c| meets(c, was.start, was.end()))).map(|t| t.id).collect();
    for t in tracks {
        laid.extend(lay(p, old, sequence, t, (was.start, was.end()), from - was.start)?);
    }
    settle_links(p, sequence, &laid);

    let kept = |s: &Sequence, a: i64, b: i64| s.tracks.iter().filter(|t| stays(t)).flat_map(|t| &t.clips).filter(|c| meets(c, a, b)).map(|c| (c.start - a, c.duration, c.content.clone(), c.src_in)).collect::<Vec<_>>();
    if !all && kept(&today, from, to) != kept(&then, was.start, was.end()) {
        out.notes.push("The music and the looks stay as they are now.".into());
    }
    ops::tidy(p);
    match crate::query::faults(p).into_iter().find(|f| !known.contains(f)) {
        Some(f) => no(format!("'{}' cannot come back alone: the film as it is now does not fit it ({}). Bring back the whole version.", now.name, f.trim_end_matches('.'))),
        None => Ok(out),
    }
}

/// Pieces that came back under a new id stay linked with each other, and follow each other as they did.
fn settle_links(p: &mut Project, sequence: Id, laid: &[Laid]) {
    let mut links: Vec<Id> = laid.iter().filter(|l| l.was != l.now).filter_map(|l| l.link).collect();
    links.sort_unstable();
    links.dedup();
    for link in links {
        let all: Vec<Id> = laid.iter().filter(|l| l.link == Some(link)).map(|l| l.now).collect();
        if all.len() > 1 {
            ops::relink(p, &all);
        }
    }
    let new = |id: Id| laid.iter().find(|l| l.was == id && l.now != id).map(|l| l.now);
    let Some(s) = p.sequences.iter_mut().find(|s| s.id == sequence) else { return };
    let follows = |c: &Clip| c.parent.and_then(new).is_some() || c.masks.iter().any(|m| matches!(m.shape, MaskShape::Matte { clip, .. } if new(clip).is_some()));
    let which: Vec<(usize, usize)> = s.tracks.iter().enumerate().flat_map(|(i, t)| t.clips.iter().enumerate().filter(|(_, c)| laid.iter().any(|l| l.now == c.id) && follows(c)).map(move |(k, _)| (i, k)).collect::<Vec<_>>()).collect();
    for (i, k) in which {
        let c = Arc::make_mut(&mut Arc::make_mut(&mut Arc::make_mut(s).tracks[i]).clips[k]);
        c.parent = c.parent.map(|q| new(q).unwrap_or(q));
        for m in &mut c.masks {
            if let MaskShape::Matte { clip, .. } = &mut m.shape {
                *clip = new(*clip).unwrap_or(*clip);
            }
        }
    }
}

/// The older film as a whole. Media that was added since stays, with what was learned about every item, so nothing that
/// was imported or analysed is lost. The papers and the consents of today stay too. The brand comes back with the film.
pub fn whole(cur: &Project, old: &Project) -> Project {
    // Every field is named, so that a new one is not forgotten: it comes back with the film, or is kept below.
    let Project { version: _, name: _, notes: _, sequences: _, active_sequence: _, brand: _, media: _, bins: _, multicams: _, next_id: _, uid: _, papers, consents } = cur;
    let mut p = old.clone();
    p.papers = papers.clone();
    p.consents = consents.clone();
    for m in &mut p.media {
        if let Some(now) = cur.media(m.id) {
            *m = now.clone();
        }
    }
    p.media.extend(cur.media.iter().filter(|m| old.media(m.id).is_none()).cloned());
    for b in cur.bins.iter().filter(|b| !old.bins.iter().any(|o| o.id == b.id)) {
        p.bins.push(b.clone());
    }
    p.multicams.extend(cur.multicams.iter().filter(|m| old.multicam(m.id).is_none()).cloned());
    p.next_id = cur.next_id.max(old.next_id);
    p.uid = cur.uid.clone();
    if p.sequence(cur.active_sequence).is_some() {
        p.active_sequence = cur.active_sequence;
    }
    ops::mend_papers(&mut p);
    p
}
