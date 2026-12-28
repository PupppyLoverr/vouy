use crate::control::Control;
use crate::edit::Command;
use crate::consent::Consent;
use crate::model::*;
use crate::papers::{Papers, Run, Sign};
use crate::touch::{self, Touch};
use crate::{merge, ops, restore};
use std::sync::Arc;

mod back;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EditError {
    #[error("There is no {what} with id {id}.")]
    NotFound { what: &'static str, id: Id },
    #[error("Track '{0}' is locked. Unlock it first.")]
    Locked(String),
    #[error("That space on track '{track}' is taken by '{clip}'. Use overwrite or insert, or pick another place.")]
    Occupied { track: String, clip: String },
    #[error("{0}")]
    Invalid(String),
    /// The change would touch something outside the part of the film that its author holds.
    #[error("{0}")]
    Outside(String),
    /// The person paused the author of the change.
    #[error("{0}")]
    Paused(String),
    /// The change waits for the person: for a yes, or for a part to be handed over. Trying again later can work.
    #[error("{0}")]
    Waits(String),
}

pub type EditResult<T> = Result<T, EditError>;

/// Why a clip is in the way of a ripple.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// It lies where another clip would go.
    NoRoom,
    /// It is linked to a clip that would move, and its track is locked.
    Locked,
    /// It is linked to a clip that would move, and its track does not move with the others.
    Apart,
}

/// A clip that is in the way of a ripple.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct InTheWay {
    /// None when it is the start of the film.
    pub clip: Option<Id>,
    pub name: String,
    pub track: Id,
    /// Where it is in the way, in the film as it is after the command: the end of the clip, or its start when its link is
    /// the reason.
    pub frame: i64,
    /// The clip that wanted to move.
    pub stuck: Id,
    /// How many frames it let the ripple go.
    pub room: i64,
    pub why: Why,
}

/// A ripple that something was in the way of.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Blocked {
    pub sequence: Id,
    /// Everything from this frame on was to move, in the film as it was before that.
    pub at: i64,
    /// By how many frames. Negative is earlier.
    pub wanted: i64,
    /// How far all of it went together.
    pub moved: i64,
    /// The caller chose to go on, so the clips behind the ones in the way are late.
    pub went_on: bool,
    /// At most one for each track, the one that lets the ripple go the least far first.
    pub clips: Vec<InTheWay>,
}

/// What a command did.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Outcome {
    /// Ids of new items, in the order they were made.
    pub created: Vec<Id>,
    /// Things worth telling the user, such as a trim that stopped at the end of the source.
    pub notes: Vec<String>,
    /// The command moved everything after a frame, as a ripple edit does.
    #[serde(skip)]
    pub rippled: bool,
    /// What was in the way of its ripples. Empty when all went as far as asked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocked: Vec<Blocked>,
    /// Ripples do not stop at what is in the way: `Command::GoOn`.
    #[serde(skip)]
    pub(crate) go_on: bool,
}

impl Outcome {
    pub fn first(&self) -> Id {
        self.created.first().copied().unwrap_or(0)
    }

    fn join(&mut self, other: Outcome) {
        self.created.extend(other.created);
        self.notes.extend(other.notes);
        self.rippled |= other.rippled;
        self.blocked.extend(other.blocked);
    }
}

/// The name under which the person at the window edits. Every other name is an agent or the assistant.
pub const PERSON: &str = "user";

struct Step {
    id: u64,
    label: String,
    before: Arc<Project>,
    after: Arc<Project>,
    who: String,
    time: u64,
    rippled: bool,
    /// How many ripple edits the editor had seen when this step was taken back.
    ripples: u64,
}

/// One line of the undo list.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct StepInfo {
    pub id: u64,
    pub label: String,
    /// "user" for the person, "assistant", or the name of an agent.
    pub who: String,
    /// Seconds since 1970.
    pub time: u64,
}

impl Step {
    fn info(&self) -> StepInfo {
        StepInfo { id: self.id, label: self.label.clone(), who: self.who.clone(), time: self.time }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// How a lock owner is named in a sentence.
fn owner(name: &str) -> &str {
    if name.is_empty() { "the person" } else { name }
}

/// A lock belongs to whoever set it. The person may remove any lock, everyone else only their own.
fn keep_locks(before: &Project, after: &mut Project, who: &str) -> EditResult<()> {
    let person = who == PERSON;
    for b in before.sequences.iter().filter(|_| !person) {
        let a = after.sequence(b.id);
        if a.is_some_and(|a| Arc::ptr_eq(a, b)) {
            continue;
        }
        for t in b.tracks.iter().filter(|t| t.locked && t.locked_by != who) {
            if !a.and_then(|a| a.tracks.iter().find(|x| x.id == t.id)).is_some_and(|x| x.locked) {
                let by = owner(&t.locked_by);
                let may = if t.locked_by.is_empty() { "Only they can unlock it".to_string() } else { format!("Only {by} or the person can unlock it") };
                return Err(EditError::Invalid(format!("Track '{}' was locked by {by}. {may}, so it stays as it is.", t.name)));
            }
        }
    }
    let mine = if person { "" } else { who };
    for s in &mut after.sequences {
        let b = before.sequence(s.id);
        if b.is_some_and(|b| Arc::ptr_eq(b, s)) {
            continue;
        }
        let was_locked = |id: Id| b.and_then(|b| b.tracks.iter().find(|x| x.id == id)).is_some_and(|x| x.locked);
        let wrong: Vec<usize> = s
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| if t.locked { !was_locked(t.id) && t.locked_by != mine } else { !t.locked_by.is_empty() })
            .map(|(i, _)| i)
            .collect();
        for i in wrong {
            let t = Arc::make_mut(&mut Arc::make_mut(s).tracks[i]);
            t.locked_by = if t.locked { mine.to_string() } else { String::new() };
        }
    }
    Ok(())
}

/// A switch that was turned off is named as that. A window sends one name for both directions.
fn truthful(label: String, before: &Project, after: &Project) -> String {
    let (on, off): (&str, fn(&Track) -> bool) = match label.as_str() {
        "Lock track" => ("Unlock track", |t| t.locked),
        "Mute track" => ("Unmute track", |t| t.muted),
        "Solo track" => ("Unsolo track", |t| t.solo),
        "Hide track" => ("Show track", |t| t.hidden),
        _ => return label,
    };
    let mut turned = before.sequences.iter().filter_map(|b| after.sequence(b.id).filter(|a| !Arc::ptr_eq(a, b)).map(|a| (b, a))).flat_map(|(b, a)| b.tracks.iter().filter_map(|x| a.track(x.id).map(|y| (off(x), off(y))))).filter(|(x, y)| x != y);
    let first = turned.next();
    if first == Some((true, false)) && turned.all(|t| t == (true, false)) { on.into() } else { label }
}

/// The last frame that a change reaches in a sequence.
fn reach(t: &Touch, sequence: Id) -> Option<i64> {
    let rects = t.rects.iter().filter(|r| r.sequence == sequence).map(|r| r.end);
    let said = t.said.iter().filter(|n| n.0 == sequence).map(|n| n.1 + 1);
    rects.chain(t.frames.iter().filter(|f| f.0 == sequence).map(|f| f.2)).chain(said).chain(t.moved.iter().filter(|m| m.sequence == sequence).map(|m| m.rect().end)).max()
}

/// The first frame from which a ripple edit moved things in each sequence.
fn shifts(t: &Touch) -> Vec<(Id, i64)> {
    let mut v: Vec<(Id, i64)> = vec![];
    for m in &t.moved {
        let from = m.from.min(m.from + m.delta);
        match v.iter_mut().find(|x| x.0 == m.sequence) {
            Some(x) => x.1 = x.1.min(from),
            None => v.push((m.sequence, from)),
        }
    }
    v
}

/// How many undo steps are kept while a project is open.
pub const STEPS_KEPT: usize = 500;

/// Holds a project, applies commands and remembers how to undo them.
pub struct Editor {
    project: Arc<Project>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    revision: u64,
    saved_revision: u64,
    gesture: Option<(String, Arc<Project>)>,
    gesture_rippled: bool,
    limit: usize,
    author: String,
    control: Control,
    steps: u64,
    ripples: u64,
    /// The highest `rev` that any card ever had here. Undo does not take it back, so no number is given out twice.
    written: u32,
}

impl Editor {
    pub fn new(project: Project) -> Self {
        let written = newest(&project);
        Editor { project: Arc::new(project), undo: vec![], redo: vec![], revision: 1, saved_revision: 1, gesture: None, gesture_rippled: false, limit: STEPS_KEPT, author: PERSON.into(), control: Control::default(), steps: 0, ripples: 0, written }
    }

    /// Whose edits the next steps are: "user", "assistant" or the name of an agent. Drags always belong to the person.
    pub fn set_author(&mut self, who: &str) {
        if self.author != who {
            self.author = who.into();
        }
    }

    pub fn author(&self) -> &str {
        &self.author
    }

    /// Who holds which part of the film.
    pub fn control(&self) -> &Control {
        &self.control
    }

    pub fn control_mut(&mut self) -> &mut Control {
        &mut self.control
    }

    /// Hands a part of the film as it is now to an agent. See `Control::hand_over`.
    pub fn hand_over(&mut self, who: &str, part: crate::control::Part, sequence: Option<Id>, asks: crate::control::Asks, request: &str) -> EditResult<u64> {
        self.end_gesture();
        let p = self.project.clone();
        self.control.hand_over(&p, who, part, sequence, asks, request)
    }

    /// A shared snapshot. Safe to hand to render and audio threads.
    pub fn project(&self) -> &Arc<Project> {
        &self.project
    }

    /// Changes whenever the project does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// How many steps were made so far. The latest step has this number.
    pub fn steps_made(&self) -> u64 {
        self.steps
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }

    /// Marks a recovered project as not saved yet.
    pub fn mark_dirty(&mut self) {
        self.saved_revision = 0;
    }

    fn sign(&self) -> Sign {
        Sign { who: self.author.clone(), time: now(), rev: self.written.max(newest(&self.project)).saturating_add(1) }
    }

    /// Runs one command as one undo step. Nothing changes when it fails.
    pub fn apply(&mut self, command: Command) -> EditResult<Outcome> {
        self.end_gesture();
        let label = command.label();
        let command = command.signed_with(&self.sign());
        let before = self.project.clone();
        let (mut after, out) = run(&before, &command)?;
        keep_locks(&before, Arc::make_mut(&mut after), &self.author)?;
        self.land(label, before, after, self.author.clone(), out.rippled)?;
        Ok(out)
    }

    /// Says whether these commands, run as one step by the editor's author, would be let through, and changes nothing. A
    /// trial run is held to the same part of the film as the real one.
    pub fn judge(&mut self, commands: &[Command]) -> EditResult<Outcome> {
        let who = self.author.clone();
        let before = self.gesture.as_ref().map_or_else(|| self.project.clone(), |g| g.1.clone());
        let mut tx = Transaction { project: (*before).clone(), outcome: Outcome::default(), sign: self.sign() };
        for c in commands {
            tx.apply(c.clone())?;
        }
        if who != PERSON {
            if self.control.present() {
                tx.project.active_sequence = before.active_sequence;
            }
            let mut after = Arc::new(tx.project);
            self.control.claim(&who, &before, &mut after);
            let touch = touch::between(&before, &after, &who, tx.outcome.rippled);
            self.control.judge(&who, &touch, &before, true)?;
        }
        Ok(tx.outcome)
    }

    /// Runs several steps that may depend on each other as one undo step.
    pub fn transact<T>(&mut self, label: &str, f: impl FnOnce(&mut Transaction) -> EditResult<T>) -> EditResult<T> {
        self.end_gesture();
        let before = self.project.clone();
        let mut tx = Transaction { project: (*before).clone(), outcome: Outcome::default(), sign: self.sign() };
        let r = f(&mut tx)?;
        self.land(label.into(), before, Arc::new(tx.project), self.author.clone(), tx.outcome.rippled)?;
        Ok(r)
    }

    /// Records something learned about the project, such as analysis results or a found file. It is written into every
    /// undo step too, so undo never takes it back.
    pub fn amend(&mut self, command: &Command) -> EditResult<Outcome> {
        let command = &command.clone().signed_with(&self.sign());
        let (after, out) = run(&self.project, command)?;
        self.written = self.written.max(newest(&after));
        self.rewrite(after, |p| run(p, command).map(|r| r.0).unwrap_or_else(|_| p.clone()));
        Ok(out)
    }

    /// Makes `after` the project and passes every remembered state of it through `f`, so that undo keeps what `f` wrote.
    fn rewrite(&mut self, after: Arc<Project>, f: impl Fn(&Arc<Project>) -> Arc<Project>) {
        let mut seen: std::collections::HashMap<*const Project, Arc<Project>> = Default::default();
        // A state that is the project itself stays the very same one, so the latest step can still be taken back exactly.
        seen.insert(Arc::as_ptr(&self.project), after.clone());
        let mut fix = |p: &mut Arc<Project>| {
            let key = Arc::as_ptr(p);
            let new = seen.entry(key).or_insert_with(|| f(p)).clone();
            *p = new;
        };
        for s in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            fix(&mut s.before);
            fix(&mut s.after);
        }
        if let Some((_, base)) = &mut self.gesture {
            fix(base);
        }
        self.project = after;
        self.revision += 1;
    }

    /// Gives the film the name under which things about it are kept outside its file. An empty name is replaced only.
    pub fn stamp(&mut self, uid: &str) {
        if !self.project.uid.is_empty() || uid.is_empty() {
            return;
        }
        let set = |p: &Arc<Project>| {
            let mut p = (**p).clone();
            p.uid = uid.into();
            Arc::new(p)
        };
        self.rewrite(set(&self.project), set);
    }

    /// Writes where the work on the film stands. It makes no undo step and no command can do it.
    pub fn set_run(&mut self, now: Run) {
        let set = |p: &Arc<Project>| {
            let mut papers = p.papers.as_deref().cloned().unwrap_or_else(|| Papers { sequence: p.active_sequence, ..Default::default() });
            papers.run = now.clone();
            Arc::new(Project { papers: Some(Arc::new(papers)).filter(|x| !x.is_empty()), ..(**p).clone() })
        };
        if self.project.papers.as_ref().map_or(now != Run::default(), |x| x.run != now) {
            self.rewrite(set(&self.project), set);
        }
    }

    /// Writes the film's copy of what people allowed. For the person only, after they recorded or withdrew a yes: it makes no
    /// undo step and no command can do it. The copy opens nothing.
    pub fn set_consents(&mut self, list: Vec<Consent>) {
        let list: Vec<Arc<Consent>> = list.into_iter().map(Arc::new).collect();
        let set = |p: &Arc<Project>| Arc::new(Project { consents: list.clone(), ..(**p).clone() });
        if self.project.consents != list {
            self.rewrite(set(&self.project), set);
        }
    }

    /// Fills in what a writer of papers cannot say about itself: the person's request, and whether a finding is about the
    /// writer's own cut.
    fn complete(&self, before: &Project, after: &mut Arc<Project>, who: &str) {
        let Some(papers) = after.papers.clone().filter(|a| before.papers.as_ref() != Some(a)) else { return };
        let was = before.papers.as_deref();
        let request = Some(&papers.treatment).filter(|t| t.request.is_empty() && was.map_or(**t != Default::default(), |w| w.treatment != **t)).and_then(|_| self.control.request_of(who));
        let new: Vec<usize> = papers.findings.iter().enumerate().filter(|(_, f)| f.by == who && !was.is_some_and(|w| w.findings.iter().any(|o| o.id == f.id && (o.from, o.to, o.card) == (f.from, f.to, f.card)))).map(|(i, _)| i).collect();
        if request.is_none() && new.is_empty() {
            return;
        }
        let mut q = (*papers).clone();
        if let Some(r) = request {
            q.treatment.request = r.chars().take(crate::papers::LONGEST_TREATMENT).collect();
        }
        if !new.is_empty()
            && let Some(s) = after.sequence(q.sequence)
        {
            let mut mine: Vec<(i64, i64)> = self.control.changed_by(who, s.id);
            if mine.is_empty() {
                mine.extend(self.undo.iter().filter(|s| s.who == who).flat_map(|x| touch::between(&x.before, &x.after, who, x.rippled).ranges(s.id)));
            }
            for i in new {
                let f = Arc::make_mut(&mut q.findings[i]);
                let scene = f.card.and_then(|c| papers.scene(c)?.scene).and_then(|x| s.scene(x)).map(|x| (x.start, x.end()));
                let (a, b) = scene.unwrap_or_else(|| (s.settings.rate.frames(f.from), s.settings.rate.frames(f.to).max(s.settings.rate.frames(f.from) + 1)));
                f.also_edited = mine.iter().any(|m| m.0 < b && a < m.1);
            }
        }
        Arc::make_mut(after).papers = Some(Arc::new(q));
    }

    /// The one way a change becomes part of the film. Anyone but the person is held to the part they were handed.
    fn land(&mut self, label: String, before: Arc<Project>, mut after: Arc<Project>, who: String, rippled: bool) -> EditResult<()> {
        if Arc::ptr_eq(&before, &after) {
            return Ok(());
        }
        let agent = who != PERSON;
        if agent && self.control.present() && after.active_sequence != before.active_sequence {
            // An agent never changes which sequence the person looks at. It gets a working sequence of its own.
            self.control.set_working(&who, after.active_sequence);
            Arc::make_mut(&mut after).active_sequence = before.active_sequence;
        }
        if agent {
            self.control.claim(&who, &before, &mut after);
            self.complete(&before, &mut after, &who);
        }
        let touch = touch::between(&before, &after, &who, rippled);
        if touch.is_empty() && *before == *after {
            return Ok(());
        }
        if agent {
            self.control.judge(&who, &touch, &before, false)?;
        }
        let label = truthful(label, &before, &after);
        self.written = self.written.max(newest(&after));
        self.project = after.clone();
        self.revision += 1;
        self.ripples += u64::from(rippled);
        self.redo.retain(|s| s.who != who);
        self.steps += 1;
        self.control.landed(&who, self.steps, &label, &touch, &after);
        self.undo.push(Step { id: self.steps, label, before, after, who, time: now(), rippled, ripples: 0 });
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        Ok(())
    }

    /// A step by the person that brings something back from an older state of the film.
    fn put(&mut self, label: String, after: Project) -> EditResult<()> {
        self.place(label, Arc::new(after), false)
    }

    fn place(&mut self, label: String, after: Arc<Project>, rippled: bool) -> EditResult<()> {
        self.end_gesture();
        let before = self.project.clone();
        self.land(label, before, after, PERSON.into(), rippled)
    }

    /// Brings some tracks between two frames back from an older state of the film, as one step of the person.
    pub fn restore_part(&mut self, old: &Project, name: &str, sequence: Id, tracks: &[Id], start: i64, end: i64) -> EditResult<()> {
        let mut p = (*self.project).clone();
        restore::part(&mut p, old, sequence, tracks, start, end)?;
        let rate = p.sequence(sequence).map(|s| s.settings.rate).unwrap_or_default();
        self.put(format!("Bring back {} to {} from {name}", rate.timecode(start.max(0)), rate.timecode(end.max(0))), p)
    }

    /// Brings one scene back from an older state of the film, as one step of the person. Everything after it moves to fit.
    /// Music and looks stay as they are unless `all` is set. Returns sentences for the person. See `restore::scene`.
    pub fn restore_scene(&mut self, old: &Project, name: &str, sequence: Id, scene: Id, all: bool) -> EditResult<Vec<String>> {
        self.end_gesture();
        let mut p = (*self.project).clone();
        let out = restore::scene(&mut p, old, sequence, scene, all)?;
        let what = p.sequence(sequence).and_then(|s| s.scene(scene)).map(|x| x.name.clone()).unwrap_or_default();
        self.place(format!("Bring back the scene '{what}' from {name}"), Arc::new(p), out.by != 0)?;
        Ok(out.notes)
    }

    /// Brings the whole film back from an older state, as one step of the person. Media that came since stays.
    pub fn restore_whole(&mut self, old: &Project, name: &str) -> EditResult<()> {
        let p = restore::whole(&self.project, old);
        self.put(format!("Bring back {name}"), p)
    }

    fn change_back(&mut self, change: u64) -> EditResult<String> {
        self.end_gesture();
        let (job, c) = self.control.change(change).map(|(j, c)| (j, c.clone())).ok_or(EditError::NotFound { what: "change", id: change })?;
        let (job, who, base) = (job.id, job.who.clone(), job.base.clone());
        if c.moved_by != 0 && c.verdict != crate::control::Verdict::Undone {
            // The rest of the film moved with it, so it goes back as the step it was.
            let Some(s) = self.undo.last().filter(|s| s.id == c.step) else {
                return Err(EditError::Invalid(format!("'{}' cannot be taken back alone: everything after it moved with it, and other steps came later. Take those back first, or bring back the version.", c.what)));
            };
            let (label, was) = (format!("Undo '{}' by {who}", c.what), s.before.clone());
            self.place(label.clone(), was, true)?;
            self.control.step_went_back(c.step);
            return Ok(label);
        }
        self.control.alone(change, &self.project)?;
        let Some(base) = base else { return Err(EditError::Invalid(format!("The version from before {who} began is not kept any more, so this change cannot be taken back here."))) };
        let mut p = (*self.project).clone();
        for (start, end) in &c.ranges {
            restore::part(&mut p, &base, c.sequence, &c.tracks, *start, *end)?;
        }
        let label = format!("Undo '{}' by {who}", c.what);
        self.put(label.clone(), p)?;
        self.control.went_back(job, c.sequence, &c.tracks, &c.ranges, change);
        Ok(label)
    }

    fn job_back(&mut self, job: u64) -> EditResult<(usize, usize)> {
        self.end_gesture();
        let Some(j) = self.control.job(job) else { return Err(EditError::NotFound { what: "hand-over", id: job }) };
        let (who, base) = (j.who.clone(), j.base.clone());
        let open: Vec<crate::control::Change> = j.changes.iter().filter(|c| c.verdict != crate::control::Verdict::Undone).cloned().collect();
        let label = |n: usize| format!("Undo {n} change{} by {who}", if n == 1 { "" } else { "s" });
        if open.iter().any(|c| c.moved_by != 0)
            && j.dropped == 0
            && let Some(first) = j.changes.iter().map(|c| c.step).min().and_then(|n| self.undo.iter().position(|s| s.id == n))
            && self.undo[first..].iter().all(|s| s.who == who && j.changes.iter().any(|c| c.step == s.id))
        {
            // Nobody else made a step since, so the film goes back to where it was, with everything that moved.
            let steps: Vec<u64> = self.undo[first..].iter().map(|s| s.id).collect();
            let was = self.undo[first].before.clone();
            self.place(label(open.len()), was, true)?;
            steps.into_iter().for_each(|s| self.control.step_went_back(s));
            return Ok((open.len(), 0));
        }
        let Some(base) = base else { return Err(EditError::Invalid(format!("The version from before {who} began is not kept any more. Bring back a kept version instead."))) };
        let mut p = (*self.project).clone();
        let mut back = vec![];
        for c in &open {
            let mut q = p.clone();
            if self.control.can_go_back(c.id, &self.project, true).is_ok() && c.ranges.iter().all(|(a, b)| restore::part(&mut q, &base, c.sequence, &c.tracks, *a, *b).is_ok()) {
                p = q;
                back.push(c);
            }
        }
        if back.is_empty() {
            return Err(EditError::Invalid(format!("None of the changes by {who} can be taken back alone. Bring back the version from before it began instead.")));
        }
        self.put(label(back.len()), p)?;
        for c in &back {
            self.control.went_back(job, c.sequence, &c.tracks, &c.ranges, c.id);
        }
        Ok((back.len(), open.len() - back.len()))
    }

    /// Starts a drag. Each `gesture` call replaces the one before it, and `end_gesture` leaves one undo step.
    pub fn begin_gesture(&mut self, label: &str) {
        self.end_gesture();
        self.gesture = Some((label.into(), self.project.clone()));
    }

    /// Applies commands to the project as it was when the drag began.
    pub fn gesture(&mut self, commands: &[Command]) -> EditResult<Outcome> {
        let Some((_, base)) = &self.gesture else {
            return Err(EditError::Invalid("No drag is in progress.".into()));
        };
        let sign = Sign { who: PERSON.into(), ..self.sign() };
        let mut project = (**base).clone();
        let mut out = Outcome::default();
        for c in commands {
            out.join(ops::apply(&mut project, &c.clone().signed_with(&sign))?);
        }
        keep_locks(base, &mut project, PERSON)?;
        self.project = Arc::new(project);
        self.revision += 1;
        self.gesture_rippled = out.rippled;
        Ok(out)
    }

    pub fn end_gesture(&mut self) {
        if let Some((label, base)) = self.gesture.take() {
            let after = self.project.clone();
            self.project = base.clone();
            let rippled = std::mem::take(&mut self.gesture_rippled);
            // The person's own change is never refused.
            let _ = self.land(label, base, after, PERSON.into(), rippled);
        }
    }

    pub fn cancel_gesture(&mut self) {
        if let Some((_, base)) = self.gesture.take() {
            self.project = base;
            self.revision += 1;
        }
    }

    pub fn in_gesture(&self) -> bool {
        self.gesture.is_some()
    }

    /// Runs an edit by someone else while the person drags, without ending the drag. The edit works on the project as it
    /// was when the drag began and becomes a step of its own. The drag then starts from what the edit left, so the next
    /// `gesture` call shows it again and `end_gesture` still leaves one step. Without a drag this only runs `f`.
    pub fn under_gesture<T>(&mut self, f: impl FnOnce(&mut Editor) -> EditResult<T>) -> EditResult<T> {
        let Some((label, base)) = self.gesture.take() else {
            return f(self);
        };
        let dragged = std::mem::replace(&mut self.project, base.clone());
        let out = f(self);
        if Arc::ptr_eq(&self.project, &base) {
            self.project = dragged;
            self.gesture = Some((label, base));
        } else {
            self.gesture = Some((label, self.project.clone()));
        }
        out
    }

    /// Takes back the person's latest step. None when there is none, or when it cannot be taken back alone: `undo_by` says why.
    pub fn undo(&mut self) -> Option<String> {
        self.undo_by(PERSON).ok().flatten()
    }

    pub fn redo(&mut self) -> Option<String> {
        self.redo_by(PERSON).ok().flatten()
    }

    /// May step `i` go back while the later steps stay? Not when one of them moved the film in time under the other.
    fn alone(&self, i: usize) -> EditResult<()> {
        let s = &self.undo[i];
        let ts = touch::between(&s.before, &s.after, &s.who, s.rippled);
        for l in &self.undo[i + 1..] {
            let tl = touch::between(&l.before, &l.after, &l.who, l.rippled);
            let by = owner(if l.who == PERSON { "" } else { &l.who });
            if shifts(&ts).iter().any(|(q, from)| reach(&tl, *q).is_some_and(|end| end > *from)) {
                return Err(EditError::Invalid(format!("'{}' cannot be taken back alone: it moved the film in time, and '{}' by {by} came after it. Take that back first, or bring the part back from a version.", s.label, l.label)));
            }
            if shifts(&tl).iter().any(|(q, from)| reach(&ts, *q).is_some_and(|end| end > *from)) {
                return Err(EditError::Invalid(format!("'{}' cannot be taken back alone: '{}' by {by} moved the film in time after it. Take that back first, or bring the part back from a version.", s.label, l.label)));
            }
        }
        Ok(())
    }

    fn clash(&self, label: &str, clash: &str, back: bool) -> EditError {
        EditError::Invalid(format!("'{label}' cannot be {} alone: it would change {clash}. Nothing was changed.", if back { "taken back" } else { "brought back" }))
    }

    /// Takes back the latest step that `who` made. Steps of others stay: the person's undo never takes back an agent's step,
    /// and an agent's never the person's. When a later step of someone else changed the same part, the step cannot go back
    /// alone and the answer says so. For an agent this is a change like any other: it is held to its part and to a pause.
    pub fn undo_by(&mut self, who: &str) -> EditResult<Option<String>> {
        if who == PERSON {
            self.end_gesture();
        } else if self.gesture.is_some() {
            return Err(EditError::Invalid("The person is in the middle of a drag. Try again in a moment.".into()));
        }
        let Some(i) = self.undo.iter().rposition(|s| s.who == who) else { return Ok(None) };
        let s = &self.undo[i];
        let after = if i + 1 == self.undo.len() && Arc::ptr_eq(&self.project, &s.after) {
            s.before.clone()
        } else {
            self.alone(i)?;
            Arc::new(merge::carry(&self.project, &s.after, &s.before).map_err(|c| self.clash(&s.label, &c, true))?)
        };
        self.took(who, i, after, true)
    }

    /// Brings back the step of `who` that was taken back last.
    pub fn redo_by(&mut self, who: &str) -> EditResult<Option<String>> {
        if who == PERSON {
            self.end_gesture();
        } else if self.gesture.is_some() {
            return Err(EditError::Invalid("The person is in the middle of a drag. Try again in a moment.".into()));
        }
        let Some(i) = self.redo.iter().rposition(|s| s.who == who) else { return Ok(None) };
        let s = &self.redo[i];
        let after = if Arc::ptr_eq(&self.project, &s.before) {
            s.after.clone()
        } else {
            if s.rippled || s.ripples != self.ripples {
                return Err(EditError::Invalid(format!("'{}' cannot be brought back alone: the film was moved in time since it was taken back. Nothing was changed.", s.label)));
            }
            Arc::new(merge::carry(&self.project, &s.before, &s.after).map_err(|c| self.clash(&s.label, &c, false))?)
        };
        self.took(who, i, after, false)
    }

    fn took(&mut self, who: &str, i: usize, after: Arc<Project>, back: bool) -> EditResult<Option<String>> {
        let rippled = if back { self.undo[i].rippled } else { self.redo[i].rippled };
        let touch = touch::between(&self.project, &after, who, rippled);
        if who != PERSON {
            self.control.judge(who, &touch, &self.project, false)?;
        }
        let mut s = if back { self.undo.remove(i) } else { self.redo.remove(i) };
        self.project = after;
        self.revision += 1;
        self.ripples += u64::from(rippled);
        s.ripples = self.ripples;
        self.control.took_back(who, s.id, back, &touch, &self.project);
        let label = s.label.clone();
        if back { self.redo.push(s) } else { self.undo.push(s) }
        Ok(Some(label))
    }

    /// Labels from oldest to newest, then the ones that can be redone.
    pub fn history(&self) -> (Vec<&str>, Vec<&str>) {
        (self.undo.iter().map(|s| s.label.as_str()).collect(), self.redo.iter().rev().map(|s| s.label.as_str()).collect())
    }

    /// Like `history`, with who made each step and when.
    pub fn steps(&self) -> (Vec<StepInfo>, Vec<StepInfo>) {
        (self.undo.iter().map(Step::info).collect(), self.redo.iter().rev().map(Step::info).collect())
    }
}

fn newest(p: &Project) -> u32 {
    p.papers.as_ref().map_or(0, |x| x.newest())
}

fn run(project: &Arc<Project>, command: &Command) -> EditResult<(Arc<Project>, Outcome)> {
    let mut p = (**project).clone();
    let out = ops::apply(&mut p, command)?;
    Ok((Arc::new(p), out))
}

/// A set of commands that become one undo step.
pub struct Transaction {
    project: Project,
    outcome: Outcome,
    sign: Sign,
}

impl Transaction {
    pub fn apply(&mut self, command: Command) -> EditResult<Outcome> {
        let command = command.signed_with(&self.sign);
        let mut p = self.project.clone();
        let out = ops::apply(&mut p, &command)?;
        keep_locks(&self.project, &mut p, &self.sign.who)?;
        self.project = p;
        self.outcome.join(out.clone());
        Ok(out)
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Skips ids that a left-out step of a plan would have used, so later steps still get the ids they name.
    pub fn reserve_ids(&mut self, next: Id) {
        self.project.next_id = self.project.next_id.max(next);
    }

    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }
}
