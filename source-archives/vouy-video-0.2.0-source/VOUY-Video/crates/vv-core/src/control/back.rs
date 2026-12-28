//! Changes of an agent that go back by the person's word: which of them can only go together, and what becomes of them
//! when the person takes that step back or repeats it.

use super::*;

/// Steps of the person that took changes back. The undo list is about as long.
const STEPS_KEPT: usize = 200;

/// The changes that went back in one step of the person, with what the person had said about each before.
#[derive(Clone, Debug)]
pub(super) struct Gone {
    step: u64,
    was: Vec<(u64, Verdict)>,
}

fn share(a: &Change, b: &Change) -> bool {
    a.sequence == b.sequence && a.tracks.iter().any(|t| b.tracks.contains(t)) && a.ranges.iter().any(|r| meets(&b.ranges, r.0, r.1))
}

/// True when a change lies wholly on the place of another one of the same hand-over: it then goes back with it.
fn within(a: &Change, b: &Change) -> bool {
    a.tracks.iter().all(|t| b.tracks.contains(t)) && a.ranges.iter().all(|r| covers(&b.ranges, r.0, r.1))
}

impl Control {
    /// The changes that must go back too when this one does: those that lie partly on its place, those of later hand-overs
    /// there, and those that stand on these in the same way. Empty when it can go back alone.
    pub fn goes_with(&self, change: u64) -> Vec<u64> {
        let mut all = vec![change];
        let mut i = 0;
        while let Some((j, c)) = all.get(i).and_then(|id| self.change(*id)) {
            for o in self.jobs.iter().filter(|o| o.id >= j.id) {
                let stands = |x: &&Change| x.verdict != Verdict::Undone && share(x, c) && !(o.id == j.id && within(x, c)) && !all.contains(&x.id);
                let more: Vec<u64> = o.changes.iter().filter(stands).map(|x| x.id).collect();
                all.extend(more);
            }
            i += 1;
        }
        all.remove(0);
        all
    }

    /// True when the person edited the place of a change after the hand-over began.
    pub fn is_edited_over(&self, change: u64) -> bool {
        let Some((j, c)) = self.change(change) else { return false };
        j.person.iter().any(|r| r.sequence == c.sequence && c.tracks.contains(&r.track) && meets(&c.ranges, r.start, r.end))
    }

    /// Why a change cannot go back even together with the ones it goes with. `mine` says that the person lets their own
    /// edits there go back too.
    pub(crate) fn can_go_together(&self, change: u64, mine: bool) -> EditResult<()> {
        let Some((j, c)) = self.change(change) else { return Err(EditError::NotFound { what: "change", id: change }) };
        let why = if c.verdict == Verdict::Undone {
            "it is taken back already.".to_string()
        } else if c.ranges.is_empty() || c.tracks.is_empty() {
            "it has no place on a track. Bring back the whole version to undo it.".into()
        } else if c.moved || c.moved_by != 0 {
            "the film was moved in time there, so the frames no longer match the version. Bring back the version from before the hand-over.".into()
        } else if !mine && self.is_edited_over(change) {
            format!("you edited there yourself since {} began. Bring back the part from the version by hand: that takes your own edit there back too.", j.who)
        } else {
            return Ok(());
        };
        Err(EditError::Invalid(format!("'{}' cannot be taken back: {why}", c.what)))
    }

    /// While this is on, a step of the person takes changes of an agent back. It is not an edit of the person's own there,
    /// so it does not keep other changes from going back.
    pub(crate) fn take_back_changes(&mut self, on: bool) -> Vec<(u64, Verdict)> {
        self.taking = on;
        if !on {
            return vec![];
        }
        self.jobs.iter().flat_map(|j| j.changes.iter()).filter(|c| c.verdict != Verdict::Undone).map(|c| (c.id, c.verdict)).collect()
    }

    /// Remembers which changes went back in a step, by what each was before it.
    pub(crate) fn went_back_in(&mut self, step: u64, mut was: Vec<(u64, Verdict)>) {
        was.retain(|(id, _)| self.change(*id).is_some_and(|(_, c)| c.verdict == Verdict::Undone));
        if !was.is_empty() {
            self.gone.push(Gone { step, was });
            if self.gone.len() > STEPS_KEPT {
                self.gone.remove(0);
            }
        }
    }

    /// The whole film went back to what it was before a hand-over, or at a time in seconds since 1970, so nothing that an
    /// agent changed from then on is left.
    pub(crate) fn all_went_back(&mut self, job: Option<u64>, time: u64) {
        for j in &mut self.jobs {
            for c in j.changes.iter_mut().filter(|c| job.map_or(c.time > time, |job| j.id >= job)) {
                c.verdict = Verdict::Undone;
            }
        }
        self.revision += 1;
    }

    /// The person took such a step back, or repeated it: its changes are in the film again, or gone again. False for any
    /// other step.
    pub(super) fn turned(&mut self, step: u64, back: bool) -> bool {
        let Some(g) = self.gone.iter().find(|g| g.step == step).cloned() else { return false };
        for c in self.jobs.iter_mut().flat_map(|j| j.changes.iter_mut()) {
            if let Some((_, was)) = g.was.iter().find(|w| w.0 == c.id) {
                c.verdict = if back { *was } else { Verdict::Undone };
            }
        }
        true
    }
}
