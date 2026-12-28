use super::Step;
use super::runs::{self, Did, Run, covers};
use bridge::activity::{self, Activity};
use bridge::grants::{Grant, Grants};
use core_model::canvas::Board;
use core_model::{Id, Workspace};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

/// So many things agents did in this session are kept to be taken back.
const KEPT: usize = 1000;

/// What became of a step on a canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fate {
    Open,
    Undone,
    /// The canvas does not remember it any more.
    Gone,
}

/// Who has access and what they did. Both are in files that other programs
/// write too, so they are read again when something may have happened, and not
/// for every frame.
#[derive(Default)]
pub struct Records {
    fresh: bool,
    pub grants: Arc<Vec<Grant>>,
    /// Everything that was written down, the newest first.
    activity: Vec<Activity>,
    runs: Arc<Vec<Run>>,
    pub problem: Option<String>,
    /// The steps on each canvas that was asked for, and whether they can still
    /// be taken back.
    steps: HashMap<Id, (u64, HashMap<Id, bool>)>,
    done: VecDeque<Did>,
}

impl Records {
    pub fn forget(&mut self) {
        self.fresh = false;
    }

    pub fn refresh(&mut self, root: &Path) {
        if self.fresh {
            return;
        }
        let grants = Grants::of(root);
        self.problem = grants.problem();
        let mut active: Vec<Grant> = grants.list().into_iter().filter(Grant::is_active).collect();
        active.sort_by_key(|g| std::cmp::Reverse(g.created));
        self.grants = Arc::new(active);
        self.activity = activity::recent(root, usize::MAX);
        self.runs = Arc::new(runs::of(&self.activity));
        self.steps.clear();
        self.fresh = true;
    }

    /// Everything that was done, the newest first.
    pub fn runs(&self) -> Arc<Vec<Run>> {
        self.runs.clone()
    }

    /// Keeps what a call led to, for the time until the app is closed.
    pub fn keep(&mut self, did: Did) {
        self.done.push_back(did);
        if self.done.len() > KEPT {
            self.done.pop_front();
        }
    }

    pub fn did(&self, entry: &Activity) -> Option<&Did> {
        self.done.iter().rev().find(|did| did.at == entry.at && did.agent == entry.agent)
    }

    /// The call that made a step in the history of the workspace.
    pub fn did_step(&self, step: &Step) -> Option<&Did> {
        self.done.iter().find(|did| did.steps.contains(step))
    }

    /// Notes what was taken back. `rev` is the one that a page has now, so that
    /// the change before can be taken back next.
    pub fn undone(&mut self, step: &Step, rev: Option<u64>) {
        for did in &mut self.done {
            did.undone |= did.steps.iter().any(|part| covers(step, part));
            for part in &mut did.steps {
                if let (Step::OnPage(now), Step::OnPage(earlier), Some(rev)) = (step, &mut *part, rev)
                    && (&now.id, now.revs.0) == (&earlier.id, earlier.revs.1)
                {
                    earlier.revs.1 = rev;
                }
                if let (Step::OnPage(now), Step::NewPage { id, rev: made }, Some(rev)) = (step, part, rev)
                    && (&now.id, now.revs.0) == (&*id, *made)
                {
                    *made = rev;
                }
            }
        }
    }

    /// What became of a step. Nothing when its canvas has to be read first with
    /// [`Self::read_steps`]. `seq` is where the canvas is now, when it is in
    /// memory.
    pub fn fate(&self, canvas: &Id, tx: &Id, seq: Option<u64>) -> Option<Fate> {
        let (then, steps) = self.steps.get(canvas)?;
        seq.is_none_or(|now| now == *then).then(|| match steps.get(tx) {
            Some(true) => Fate::Open,
            Some(false) => Fate::Undone,
            None => Fate::Gone,
        })
    }

    pub fn read_steps(&mut self, ws: &mut Workspace, canvas: &Id) {
        let look = |b: &Board| (b.seq(), b.log().iter().map(|l| (l.tx.id.clone(), !l.reverted)).collect());
        let steps = ws.boards.peek(canvas, look).unwrap_or_default();
        self.steps.insert(canvas.clone(), steps);
    }

    /// How many steps `agent` made, or all of them together.
    pub fn count(&self, agent: Option<&str>) -> usize {
        self.activity.iter().filter(|a| agent.is_none_or(|name| a.agent == name)).count()
    }
}
