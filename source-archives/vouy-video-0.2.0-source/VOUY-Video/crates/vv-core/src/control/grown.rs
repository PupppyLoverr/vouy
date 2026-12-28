//! A held part may grow and shrink. A change is inside the part when everything outside keeps its content, its order and its
//! distances, and what comes after the part moves as a whole by one amount.

use super::{Control, EditError, EditResult, Hole, Part, subtract};
use crate::model::*;
use crate::touch::{self, Touch, kept};
use std::sync::Arc;

/// A change that made a held stretch longer or shorter.
#[derive(Clone, Debug)]
pub(super) struct Grown {
    pub sequence: Id,
    /// The stretch before the change.
    pub start: i64,
    pub end: i64,
    /// How far everything after it moved.
    pub by: i64,
    /// Where the stretch ends now, which counts when nothing comes after it.
    pub to: i64,
    /// What changed inside, without what only moved along outside.
    pub touch: Touch,
}

/// Compares the film outside one stretch and reads what changed inside. The error says what outside would not stay.
fn read(who: &str, touch: &Touch, p: &Project, sequence: Id, span: (i64, i64), scene: Option<Id>) -> Option<Result<(kept::Kept, Touch), String>> {
    let film = touch.after.film.as_ref()?;
    let k = match kept::compare(p.sequence(sequence)?, film.sequence(sequence)?, who, span, scene, touch.shift(sequence).map_or(0, |m| m.1)) {
        Ok(k) => k,
        Err(e) => return Some(Err(e)),
    };
    if let Some(e) = kept::shown_outside(p, film, who, sequence, (span.0, k.end + k.by)) {
        return Some(Err(e));
    }
    let with = |p: &Project, s: &Sequence| {
        let mut q = p.clone();
        q.sequences.iter_mut().filter(|x| x.id == sequence).for_each(|x| *x = Arc::new(s.clone()));
        q
    };
    let mut t = touch::between(&with(p, &k.before), &with(film, &k.after), who, touch.after.ripple);
    // Which sequences are shown is a question about the whole film.
    (t.nests, t.unshown, t.after) = (touch.nests.clone(), touch.unshown.clone(), Default::default());
    Some(Ok((k, t)))
}

/// The one sequence that a change moved in time, or else the one it changed.
fn moved_in(touch: &Touch) -> Option<Id> {
    let mut v: Vec<Id> = touch.moved.iter().map(|m| m.sequence).collect();
    if v.is_empty() {
        v = touch.sequences();
    }
    v.dedup();
    if v.len() == 1 { v.pop() } else { None }
}

/// The scene that a change of an agent without a part only made longer or shorter.
pub(super) fn scene_that_grows(who: &str, touch: &Touch, p: &Project) -> Option<(Id, Id)> {
    let s = moved_in(touch)?;
    let first = touch.rects.iter().filter(|r| r.sequence == s).map(|r| r.start).min()?;
    let x = p.sequence(s)?.scene_at(first)?;
    let (_, t) = read(who, touch, p, s, (x.start, x.end()), Some(x.id))?.ok()?;
    (t.whole.is_empty() && t.tracks.is_empty()).then_some((x.id, s))
}

impl Control {
    /// Whether a change that is not inside the part as it stands only makes it longer or shorter. None when that is no
    /// question here.
    pub(super) fn grows(&self, i: usize, touch: &Touch, p: &Project) -> Option<EditResult<Grown>> {
        let j = &self.jobs[i];
        let scene = match j.part {
            Part::Scene { scene } => Some(scene),
            Part::Film | Part::Range { .. } => None,
            // What the other tracks hold at that time would not keep its distances.
            _ => return None,
        };
        let sequence = moved_in(touch)?;
        let taken: Vec<(i64, i64)> = j.holes.iter().filter_map(|h| if let Hole::Rect { sequence: s, start, end, .. } = h { (*s == sequence).then_some((*start, *end)) } else { None }).collect();
        let mut spans = subtract(self.held(i, p, sequence, None), &taken);
        let first = touch.rects.iter().filter(|r| r.sequence == sequence).map(|r| r.start).min().unwrap_or(0);
        spans.sort_by_key(|(a, b)| (first < *a || first >= *b, *a));
        let mut why = None;
        for (start, end) in spans {
            match read(&j.who, touch, p, sequence, (start, end), scene)? {
                Ok((k, mut t)) => {
                    let open = k.end != end;
                    let to = if open { end.max(k.after.duration()) } else { end + k.by };
                    match self.inside(i, &t, p, Some((sequence, end, to))) {
                        Ok(()) => {
                            // Frames as they lie now: what was cut off at the end lay at the new end.
                            for (a, b) in t.rects.iter_mut().filter(|r| r.sequence == sequence).map(|r| (&mut r.start, &mut r.end)).chain(t.frames.iter_mut().filter(|f| f.0 == sequence).map(|f| (&mut f.1, &mut f.2))) {
                                (*a, *b) = ((*a).min(to - 1), (*b).min(to));
                            }
                            return Some(Ok(Grown { sequence, start, end, by: k.by, to, touch: t }));
                        }
                        Err(e) => why.get_or_insert(e),
                    }
                }
                Err(e) => why.get_or_insert(EditError::Outside(format!(
                    "You hold {}. This would change more than that: {e}. Nothing was changed. Your part may grow and shrink, but everything outside it has to stay as it is or move along as a whole.",
                    self.describe(i, p)
                ))),
            };
        }
        why.filter(|_| touch.after.ripple).map(Err)
    }

    /// The part of an agent given as a range ends where its footage ends now.
    pub(super) fn regrow(&mut self, who: &str, g: &Grown) {
        if let Some(i) = self.live(who)
            && self.jobs[i].sequence == g.sequence
            && let Part::Range { start, end } = &mut self.jobs[i].part
            && *end >= g.end
        {
            *end = if *end == g.end { g.to } else { *end + g.by }.max(*start + 1);
        }
    }

    /// Time that an agent puts in at the first frame of its scene is its scene's, not the one's before it.
    pub(crate) fn claim(&self, who: &str, before: &Project, after: &mut Arc<Project>) {
        let Some(j) = self.live(who).map(|i| &self.jobs[i]).filter(|j| self.present() || j.within.is_some()) else { return };
        let (part, home) = j.within.as_ref().map_or((&j.part, j.sequence), |w| (&w.0, w.1));
        let Part::Scene { scene } = *part else { return };
        let (Some(b), Some(a)) = (before.sequence(home), after.sequence(home)) else { return };
        let (Some(o), Some(k)) = (b.scene(scene), a.scenes.iter().position(|x| x.id == scene)) else { return };
        let n = &a.scenes[k];
        let by = n.start - o.start;
        let Some(q) = k.checked_sub(1).map(|q| &a.scenes[q]) else { return };
        if by <= 0 || n.duration != o.duration || q.end() != n.start || b.scene(q.id).is_none_or(|w| w.start != q.start || w.end() != o.start) {
            return;
        }
        let p = Arc::make_mut(after);
        if let Some(s) = p.sequences.iter_mut().find(|s| s.id == home).map(Arc::make_mut) {
            s.scenes[k - 1].duration -= by;
            s.scenes[k].start -= by;
            s.scenes[k].duration += by;
        }
    }
}
