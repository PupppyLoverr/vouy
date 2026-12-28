//! The person takes changes of an agent back.

use super::*;

impl Editor {
    /// The person takes back one change of an agent: its place goes back to the film as it was at the hand-over, as one
    /// step. Refused with a sentence when the change cannot go back alone; `undo_together` then takes the others with it.
    pub fn undo_change(&mut self, change: u64) -> EditResult<String> {
        self.taking_back(|e| e.change_back(change))
    }

    /// The person takes back everything an agent changed in one hand-over that can go back, as one step. Returns how many
    /// changes went back and how many could not.
    pub fn undo_job(&mut self, job: u64) -> EditResult<(usize, usize)> {
        self.taking_back(|e| e.job_back(job))
    }

    /// Takes back one change with all that stand on it (`Control::goes_with`), as one step. `mine` lets the person's own
    /// edits at these places go back too. Returns the name of the step and how many changes went back.
    pub fn undo_together(&mut self, change: u64, mine: bool) -> EditResult<(String, usize)> {
        self.taking_back(|e| e.together_back(change, mine))
    }

    /// Brings the whole film back to a version, as one step. What the agents changed since then counts as taken back: from
    /// this hand-over on when the version was kept for one, else after its time in seconds since 1970.
    pub fn restore_kept(&mut self, old: &Project, name: &str, job: Option<u64>, time: u64) -> EditResult<()> {
        self.taking_back(|e| {
            e.restore_whole(old, name)?;
            e.control.all_went_back(job, time);
            Ok(())
        })
    }

    fn taking_back<T>(&mut self, f: impl FnOnce(&mut Self) -> EditResult<T>) -> EditResult<T> {
        self.end_gesture();
        let (was, before) = (self.control.take_back_changes(true), self.steps);
        let out = f(self);
        self.control.take_back_changes(false);
        if self.steps != before {
            self.control.went_back_in(self.steps, was);
        }
        out
    }

    fn together_back(&mut self, change: u64, mine: bool) -> EditResult<(String, usize)> {
        let mut all = self.control.goes_with(change);
        if all.is_empty() && !mine {
            return self.change_back(change).map(|label| (label, 1));
        }
        all.push(change);
        let mut back = vec![];
        for id in all {
            self.control.can_go_together(id, mine)?;
            let Some((j, c)) = self.control.change(id) else { continue };
            let Some(base) = j.base.clone() else { return Err(EditError::Invalid(format!("The version from before {} began is not kept any more, so these changes cannot be taken back here.", j.who))) };
            back.push((j.id, j.who.clone(), base, c.clone()));
        }
        // The latest hand-over first: its version still holds the changes of the ones before it.
        back.sort_by_key(|b| std::cmp::Reverse(b.0));
        let mut p = (*self.project).clone();
        for (_, _, base, c) in &back {
            for (start, end) in &c.ranges {
                restore::part(&mut p, base, c.sequence, &c.tracks, *start, *end)?;
            }
        }
        let who = &back[back.len() - 1].1;
        let by = if back.iter().all(|b| b.1 == *who) { who.clone() } else { "several AIs".into() };
        let label = if let [(_, _, _, c)] = back.as_slice() { format!("Undo '{}' by {by}", c.what) } else { format!("Undo {} changes by {by}", back.len()) };
        self.put(label.clone(), p)?;
        for (job, _, _, c) in &back {
            self.control.went_back(*job, c.sequence, &c.tracks, &c.ranges, c.id);
        }
        Ok((label, back.len()))
    }
}
