//! What agents did as runs: the steps of one agent with little time between
//! them, and what of a run can still be taken back.

use super::records::Fate;
use super::{OldPage, Step};
use crate::shell::Shell;
use crate::views::agents::changes;
use bridge::activity::Activity;
use core_model::canvas::Board;
use core_model::{Ref, RefKind};
use jiff::Timestamp;
use std::time::{Duration, Instant};

/// With this many seconds between two steps the second one begins a new run.
const PAUSE: i64 = 10 * 60;
/// Reading canvases to see what can be taken back may take this much of a frame.
const SLICE: Duration = Duration::from_millis(8);

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub agent: String,
    /// The oldest first.
    pub entries: Vec<Activity>,
}

impl Run {
    pub fn began(&self) -> Timestamp {
        self.entries.first().map_or(Timestamp::UNIX_EPOCH, |e| e.at)
    }
}

/// What a call in this session led to. The file knows only what was done on
/// canvases.
pub struct Did {
    pub at: Timestamp,
    pub agent: String,
    pub things: Vec<Ref>,
    pub steps: Vec<Step>,
    pub undone: bool,
}

/// Puts entries together, which come with the newest first.
pub fn of(list: &[Activity]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for entry in list {
        let last = runs.iter_mut().rev().find(|run| run.agent == entry.agent);
        match last.filter(|run| run.entries.last().is_some_and(|e| e.at.as_second() - entry.at.as_second() < PAUSE)) {
            Some(run) => run.entries.push(entry.clone()),
            None => runs.push(Run { agent: entry.agent.clone(), entries: vec![entry.clone()] }),
        }
    }
    runs.iter_mut().for_each(|run| run.entries.reverse());
    runs
}

/// What an agent changed or read, for as long as it is known.
pub fn things(shell: &Shell, entry: &Activity) -> Vec<Ref> {
    match shell.agents.records.did(entry) {
        Some(did) if !did.things.is_empty() => did.things.clone(),
        _ => entry.canvas.iter().map(|id| Ref::new(RefKind::Canvas, id.clone())).collect(),
    }
}

/// How it stands with taking back one step or several.
#[derive(Debug, Default, PartialEq)]
pub struct Standing {
    /// What was not taken back yet, the oldest first.
    pub steps: Vec<Step>,
    /// Whether something of it can be taken back.
    pub open: bool,
    /// Whether all that it changed was taken back.
    pub undone: bool,
}

pub fn standing(shell: &mut Shell, entries: &[Activity], began: Instant) -> Standing {
    let mut all = Standing::default();
    let mut kept = false;
    for entry in entries {
        let mut undone = false;
        if let Some(did) = shell.agents.records.did(entry) {
            undone |= did.undone;
            if !did.undone {
                all.steps.extend(did.steps.iter().cloned());
            }
        }
        match on_canvas(shell, entry, began) {
            Some((step, Fate::Open)) => all.steps.push(step),
            Some((_, Fate::Undone)) => undone = true,
            _ => {}
        }
        all.undone |= undone;
        kept |= entry.ok && !undone && changes(&entry.tool);
    }
    // A run is undone when nothing that it changed is left.
    all.undone &= !kept;
    // Only the last of several changes of a page tells whether it is as the
    // agent left it.
    all.open = folded(&all.steps).iter().any(|(step, _)| is_open(shell, step));
    all
}

fn on_canvas(shell: &mut Shell, entry: &Activity, began: Instant) -> Option<(Step, Fate)> {
    let (canvas, tx) = (entry.canvas.as_ref()?, entry.tx.as_ref()?);
    // Taking back what a new canvas started with would leave it there empty.
    if entry.tool == "create_canvas" || shell.ws.boards.summary(canvas).is_none() {
        return None;
    }
    let seq = shell.ws.boards.get(canvas).map(Board::seq);
    if shell.agents.records.fate(canvas, tx, seq).is_none() {
        if began.elapsed() > SLICE {
            shell.ctx.request_repaint();
            return None;
        }
        shell.agents.records.read_steps(&mut shell.ws, canvas);
    }
    let fate = shell.agents.records.fate(canvas, tx, seq)?;
    Some((Step::OnCanvas { canvas: canvas.clone(), tx: tx.clone() }, fate))
}

fn is_open(shell: &Shell, step: &Step) -> bool {
    let rev = |page: &OldPage| shell.ws.pages.get(&page.id).map(|p| p.rev);
    match step {
        Step::OnCanvas { .. } => true,
        Step::InWorkspace(step) => shell.ws.can_take_back(*step),
        Step::OnPage(page) => rev(page) == Some(page.revs.1),
        Step::NewPage { id, rev } => shell.ws.pages.get(id).is_some_and(|p| p.rev == *rev),
    }
}

/// Puts changes of a page with nothing between them together, with how many
/// steps each one stands for.
pub fn folded(steps: &[Step]) -> Vec<(Step, usize)> {
    let mut out: Vec<(Step, usize)> = Vec::new();
    for next in steps {
        let known = out.iter_mut().find_map(|(step, count)| join(step, next).then_some(count));
        match known {
            Some(count) => *count += 1,
            None => out.push((next.clone(), 1)),
        }
    }
    out
}

/// Makes `next` a part of `step` when it is the change right after it.
pub fn join(step: &mut Step, next: &Step) -> bool {
    match (step, next) {
        (Step::OnPage(old), Step::OnPage(new)) if (&old.id, old.revs.1) == (&new.id, new.revs.0) => {
            old.revs.1 = new.revs.1;
            true
        }
        (Step::NewPage { id, rev }, Step::OnPage(new)) if (&*id, *rev) == (&new.id, new.revs.0) => {
            *rev = new.revs.1;
            true
        }
        _ => false,
    }
}

/// Whether taking back `whole` takes back `part` too.
pub fn covers(whole: &Step, part: &Step) -> bool {
    match (whole, part) {
        (Step::OnPage(whole), Step::OnPage(part)) => {
            whole.id == part.id && whole.revs.0 <= part.revs.0 && part.revs.1 <= whole.revs.1
        }
        (Step::NewPage { id, rev }, Step::OnPage(part)) => *id == part.id && part.revs.1 <= *rev,
        (Step::NewPage { id, rev }, Step::NewPage { id: other, rev: earlier }) => id == other && earlier <= rev,
        _ => whole == part,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(agent: &str, at: &str) -> Activity {
        Activity {
            at: format!("2026-12-24T{at}Z").parse().unwrap(),
            agent: agent.into(),
            grant: None,
            tool: "save_items".into(),
            canvas: None,
            summary: at.into(),
            ok: true,
            tx: None,
        }
    }

    #[test]
    fn a_pause_of_ten_minutes_begins_a_new_run() {
        let list = [
            entry("Atlas", "10:30:00"),
            entry("Quill", "10:25:00"),
            entry("Atlas", "10:20:01"),
            entry("Atlas", "10:10:01"),
            entry("Quill", "10:05:00"),
        ];
        let runs = of(&list);
        let told: Vec<(&str, Vec<&str>)> = runs
            .iter()
            .map(|run| (run.agent.as_str(), run.entries.iter().map(|e| e.summary.as_str()).collect()))
            .collect();
        let expect = [
            ("Atlas", vec!["10:20:01", "10:30:00"]),
            ("Quill", vec!["10:25:00"]),
            ("Atlas", vec!["10:10:01"]),
            ("Quill", vec!["10:05:00"]),
        ];
        assert_eq!(told, expect);
        assert_eq!(runs[0].began(), list[2].at);
        assert!(of(&[]).is_empty());
    }
}
