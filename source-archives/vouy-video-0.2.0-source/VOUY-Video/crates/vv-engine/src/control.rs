//! Who holds the film, for everything that uses a session: the window, the command line, the built-in assistant and
//! agents. The rules live in `vv_core::control`. Here they meet the open project, the kept versions and the events.

use crate::session::Session;
use crate::versions::VersionInfo;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vv_core::control::{Agent, Asks, Change, Defaults, FILM_STAGES, Now, Part, Planned, Reach, Since, Verdict, View};
use vv_core::editor::{EditResult, PERSON};
use vv_core::papers::{ByApp, CardPatch, Run, SceneCardPatch, StageEnd};
use vv_core::query::merge_ranges;
use vv_core::{Command, EditError, Id, Outcome, Project};

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The name that a server gives to everyone who does not say which program they are. It tells nobody apart.
const SHARED: &str = "session:shared";

/// What a hand-over left behind.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Handed {
    pub job: u64,
    /// The kept version with the film as it was. None when it could not be written: then `fault` says why, and the film
    /// as it was is only held until the program ends.
    pub version: Option<u64>,
    pub fault: Option<String>,
}

impl Session {
    // The person's side

    /// Says that a person is there to hand parts of the film over. A window does this once at its start. Without it, as in a
    /// server that runs alone, whoever started the program holds the whole film and nothing asks.
    pub fn set_person_present(&self, present: bool) {
        self.set_reach(if present { Reach::Window } else { Reach::Nobody });
    }

    /// Says how the person can be asked. A command line that works in their name says `Command`: the rules hold as in a
    /// window, and the answer comes with the next command.
    pub fn set_reach(&self, reach: Reach) {
        self.held(PERSON, |e| e.control_mut().set_reach(reach));
        self.give_back();
    }

    pub fn reach(&self) -> Reach {
        self.core_editor().control().reach()
    }

    pub fn person_present(&self) -> bool {
        self.core_editor().control().present()
    }

    /// What a hand-over gets and how often it asks when the person does not say. From the person's settings.
    pub fn set_control_defaults(&self, defaults: Defaults) {
        self.held(PERSON, |e| e.control_mut().set_defaults(defaults));
    }

    pub fn control_defaults(&self) -> Defaults {
        self.core_editor().control().defaults()
    }

    /// The one place where an agent comes in. `key` names a key that the caller has already checked, never the secret
    /// itself. The answer carries the name to use as `who` from then on.
    pub fn admit(&self, name: &str, key: Option<&str>) -> Agent {
        let a = self.held(PERSON, |e| e.control_mut().admit(name, key));
        self.core().held.know(&a, key);
        a
    }

    /// The way in for an agent without a key of its own. `session` tells its connection from every other one.
    pub fn admit_session(&self, name: &str, session: &str) -> Agent {
        // Only a finger print goes on from here, because it is kept beyond this run of the program.
        let key = crate::holders::print(session);
        let a = self.held(PERSON, |e| e.control_mut().admit_session(name, &key));
        self.core().held.know(&a, (session != SHARED).then_some(key.as_str()));
        a
    }

    /// Gives an agent the colour that the person chose for it.
    pub fn paint_agent(&self, who: &str, colour: u8) {
        self.held(PERSON, |e| e.control_mut().paint(who, colour));
    }

    /// Makes an agent known before it connects, so that a part can be handed to it.
    pub fn expect_agent(&self, name: &str, key: Option<&str>) -> Agent {
        let a = self.held(PERSON, |e| e.control_mut().expect(name, key));
        self.core().held.know(&a, key);
        a
    }

    pub fn agent_gone(&self, who: &str) {
        self.held(PERSON, |e| e.control_mut().gone(who));
    }

    /// Hands a part of the film to the assistant or an agent and keeps the film as it is now as a version.
    pub fn hand_over(&self, who: &str, part: Part, sequence: Option<Id>, asks: Asks, request: &str) -> EditResult<Handed> {
        let (job, base, uid) = self.held(PERSON, |e| {
            let job = e.hand_over(who, part, sequence, asks, request)?;
            if e.project().uid.is_empty() {
                // The film gets its id at its first version. The film as it was carries it too.
                e.stamp(&crate::versions::new_uid());
                let base = e.project().clone();
                e.control_mut().set_base(job, base);
            }
            Ok::<_, EditError>((job, e.project().clone(), e.project().uid.clone()))
        })?;
        match self.core().versions.keep(&uid, &base, &format!("Before {who}"), who, Some(job)) {
            Ok(v) => {
                self.held(PERSON, |e| e.control_mut().set_version(job, v.id));
                Ok(Handed { job, version: Some(v.id), fault: None })
            }
            Err(e) => Ok(Handed { job, version: None, fault: Some(e) }),
        }
    }

    /// The person's yes to an agent that asked for a part: it gets the part it asked for.
    pub fn grant(&self, who: &str, asks: Option<Asks>) -> EditResult<Handed> {
        let r = self.core_editor().control().requests().iter().find(|r| r.who == who).cloned();
        let Some(r) = r else { return Err(EditError::Invalid(format!("{who} has not asked for a part of the film."))) };
        self.hand_over(who, r.part, Some(r.sequence), asks.unwrap_or(r.asks), &r.words)
    }

    /// The person's "not now" to an agent that asked for a part.
    pub fn refuse(&self, who: &str) {
        self.held(PERSON, |e| e.control_mut().refuse(who));
    }

    pub fn pause(&self, who: &str) -> bool {
        self.held(PERSON, |e| e.control_mut().pause(who))
    }

    pub fn resume(&self, who: &str) -> bool {
        self.held(PERSON, |e| e.control_mut().resume(who))
    }

    /// Takes a part back. Finished work stays in the film, drafts go. The answer is a sentence for the person.
    pub fn take_back(&self, who: &str) -> Option<String> {
        self.held(PERSON, |e| {
            let p = e.project().clone();
            e.control_mut().take_back(who, &p)
        })
    }

    /// One act that takes everything back from everyone.
    pub fn take_back_all(&self) -> Vec<String> {
        self.held(PERSON, |e| {
            let p = e.project().clone();
            e.control_mut().take_back_all(&p)
        })
    }

    pub fn hand_back(&self, who: &str) -> EditResult<u64> {
        self.held(PERSON, |e| {
            let p = e.project().clone();
            e.control_mut().hand_back(who, &p)
        })
    }

    /// The yes that an agent's next change waits for.
    pub fn approve(&self, who: &str) -> bool {
        self.approve_question(who, None)
    }

    /// The person's yes to one question. False when another one stands now.
    pub fn approve_question(&self, who: &str, question: Option<u64>) -> bool {
        self.held(PERSON, |e| {
            let had = e.control().job_of(who).filter(|j| j.film).map(|j| (j.id, j.agreed.clone()));
            if !e.control_mut().approve_question(who, question) {
                return false;
            }
            // The papers say that the person was asked. The yes itself is not read from there.
            let new = had.and_then(|(job, before)| Some((e.control().job(job)?.agreed.clone(), before)));
            if let Some((now, before)) = new
                && let Some(mut run) = e.project().papers.as_deref().map(|p| p.run.clone())
            {
                let rev = now.filter(|n| before.as_ref() != Some(n)).map(|a| a.rev);
                let end = if rev.is_some() { run.stages.iter_mut().rev().find(|x| x.stage == 2) } else { run.stages.last_mut() };
                if let Some(end) = end {
                    (end.asked, end.treatment) = (true, rev.or(end.treatment));
                    e.set_run(run);
                }
            }
            true
        })
    }

    /// The person does not want the treatment as it is. The agent writes it again, with these words in mind.
    pub fn send_back(&self, who: &str, words: &str) -> bool {
        self.held(PERSON, |e| e.control_mut().send_back(who, words))
    }

    pub fn set_asks(&self, who: &str, asks: Asks) -> bool {
        self.held(PERSON, |e| e.control_mut().set_asks(who, asks))
    }

    /// The person's answer to a question that an agent asked.
    pub fn answer(&self, who: &str, text: &str) -> bool {
        self.held(PERSON, |e| e.control_mut().answer(who, text))
    }

    // The agent's side

    pub fn ask_for(&self, who: &str, part: Part, sequence: Option<Id>, words: &str) -> EditResult<()> {
        self.held(who, |e| {
            let p = e.project().clone();
            e.control_mut().ask_for(&p, who, part, sequence, words)
        })
    }

    pub fn tell_stages(&self, who: &str, names: &[String]) -> EditResult<()> {
        self.held(who, |e| e.control_mut().tell_stages(who, names))
    }

    /// The plan of a whole film. Papers may be written at once, the cut waits for the person's yes to the treatment. It goes
    /// on where the film's papers say that the work stands.
    pub fn tell_film(&self, who: &str) -> EditResult<()> {
        if !self.person_present() && self.core_editor().control().job_of(who).is_none() {
            self.hand_over(who, Part::Film, None, Asks::Never, "")?;
            self.held(PERSON, |e| e.control_mut().stands_alone(who));
        }
        self.held(who, |e| {
            let p = e.project().clone();
            e.control_mut().tell_film(who, &p)?;
            let at = e.control().job_of(who).map_or(1, |j| j.stage().0) as u8;
            let mut run = p.papers.as_deref().map(|x| x.run.clone()).unwrap_or_default();
            if run.began == 0 || run.stages.last().is_some_and(|x| x.stage >= 6) {
                run = Run { began: now(), ..Default::default() };
            }
            (run.stage, run.who) = (at.min(6), who.into());
            e.set_run(run);
            Ok(())
        })
    }

    /// Marks the stage that an agent is at as done. True when the next change now waits for the person's yes. For a film a
    /// version is kept, and the papers say how far the work is.
    pub fn stage_done(&self, who: &str) -> EditResult<bool> {
        let (waits, ended) = self.held(who, |e| {
            let p = e.project().clone();
            let at = e.control().job_of(who).filter(|j| j.film).map(|j| j.stage().0);
            Ok::<_, EditError>((e.control_mut().stage_done_in(who, &p)?, at))
        })?;
        if let Some(at) = ended {
            let version = self.keep_slot(&format!("stage:{at}"), &format!("After '{}'", FILM_STAGES[at - 1].0), who).ok().map(|v| v.id);
            self.held(who, |e| {
                let mut run = e.project().papers.as_deref().map(|x| x.run.clone()).unwrap_or_default();
                let next = e.control().job_of(who).map_or(at + 1, |j| j.stage().0).min(6);
                run.stages.retain(|x| usize::from(x.stage) != at);
                run.stages.push(StageEnd { stage: at as u8, who: who.into(), time: now(), asked: false, version, treatment: None });
                (run.stage, run.card) = (next as u8, None);
                e.set_run(run);
            });
        }
        Ok(waits)
    }

    /// Narrows what an agent holds to a piece of it, such as the scene that it works on now, or widens it again with None.
    /// For the app itself. No tool does this.
    pub fn keep_within(&self, who: &str, part: Option<Part>, sequence: Option<Id>) -> EditResult<()> {
        self.held(who, |e| {
            let p = e.project().clone();
            e.control_mut().keep_within(who, part, sequence, &p)
        })
    }

    pub fn finish(&self, who: &str) -> EditResult<()> {
        self.held(who, |e| e.control_mut().finish(who))
    }

    pub fn set_now(&self, who: &str, now: Option<Now>) -> EditResult<()> {
        self.held(who, |e| e.control_mut().set_now(who, now))
    }

    pub fn plan_clips(&self, who: &str, planned: Vec<Planned>) -> EditResult<()> {
        self.held(who, |e| e.control_mut().plan_clips(who, planned))
    }

    pub fn ask(&self, who: &str, text: &str, answers: &[String]) -> EditResult<u64> {
        self.held(who, |e| e.control_mut().ask(who, text, answers))
    }

    pub fn remark(&self, who: &str, change: Option<u64>, unsure: bool, why: &str) -> EditResult<()> {
        self.held(who, |e| e.control_mut().remark(who, change, unsure, why))
    }

    /// What happened since the agent's last answer, in plain words: give it with the next answer. Each sentence comes once.
    pub fn messages(&self, who: &str) -> Vec<String> {
        self.core_editor().control_mut().take_messages(who)
    }

    /// What an agent holds, in one phrase.
    pub fn holds(&self, who: &str) -> String {
        let e = self.core_editor();
        e.control().holds(who, e.project())
    }

    /// The sequence an agent works in when it names none.
    pub fn working_sequence(&self, who: &str) -> Id {
        let e = self.core_editor();
        if who == PERSON { e.project().active_sequence } else { e.control().working_sequence(who, e.project()) }
    }

    /// Says whether these commands, as one step by `who`, would be let through. Changes nothing and asks nothing.
    pub fn judge(&self, who: &str, commands: &[Command]) -> EditResult<Outcome> {
        let mut e = self.core_editor();
        let was = e.author().to_owned();
        e.set_author(who);
        let out = e.judge(commands);
        e.set_author(&was);
        out
    }

    /// Waits until the person has answered what `who` waits for, or the time is up. True when `who` may go on.
    pub fn wait_for_person(&self, who: &str, limit: Duration) -> bool {
        let began = Instant::now();
        loop {
            let (waits, holds) = {
                let e = self.core_editor();
                (e.control().waits(who), e.control().job_of(who).is_some())
            };
            if !waits || began.elapsed() >= limit {
                return !waits && holds;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    // What a window shows

    /// The hand-over that an agent works on now.
    pub fn job_of(&self, who: &str) -> Option<vv_core::control::Job> {
        self.core_editor().control().job_of(who).cloned()
    }

    /// Whether an agent waits for the person's yes.
    pub fn waits(&self, who: &str) -> bool {
        self.core_editor().control().waits(who)
    }

    pub fn control_view(&self) -> View {
        let e = self.core_editor();
        e.control().view(e.project())
    }

    /// What an agent changed since a hand-over began. Before and after of a change can be drawn with `render_project` from
    /// `since_before` and the open project.
    pub fn since(&self, job: u64) -> Option<Since> {
        let e = self.core_editor();
        e.control().since(job, e.project())
    }

    /// The film as it was when a hand-over began.
    pub fn since_before(&self, job: u64) -> Result<Arc<Project>, String> {
        let (base, version, uid) = {
            let e = self.core_editor();
            let j = e.control().job(job).ok_or_else(|| format!("There is no hand-over with id {job}."))?;
            (j.base.clone(), j.version, e.project().uid.clone())
        };
        if let Some(b) = base {
            return Ok(b);
        }
        let version = version.ok_or("No version was kept for this hand-over.")?;
        let p = Arc::new(self.core().versions.load(&uid, version)?.1);
        self.core_editor().control_mut().set_base(job, p.clone());
        Ok(p)
    }

    pub fn looked(&self, job: u64) {
        self.held(PERSON, |e| e.control_mut().looked(job));
    }

    pub fn keep_change(&self, change: u64) -> bool {
        self.held(PERSON, |e| e.control_mut().set_verdict(change, Verdict::Kept))
    }

    /// Marks a change as asked about. The question itself goes to the agent as a note or a message of the caller's choice.
    pub fn ask_about_change(&self, change: u64) -> bool {
        self.held(PERSON, |e| e.control_mut().set_verdict(change, Verdict::Asked))
    }

    /// Takes one change of an agent back: its place goes back to the kept version, as one step of the person.
    pub fn undo_change(&self, change: u64) -> EditResult<String> {
        let job = self.core_editor().control().change(change).map(|(j, _)| j.id);
        if let Some(job) = job {
            let _ = self.since_before(job);
        }
        self.held(PERSON, |e| e.undo_change(change))
    }

    /// The changes that stand on this one, so that it can only go back together with them, and whether the person edited one
    /// of these places since.
    pub fn goes_with(&self, change: u64) -> (Vec<u64>, bool) {
        let e = self.core_editor();
        let all = e.control().goes_with(change);
        let mine = all.iter().chain([&change]).any(|id| e.control().is_edited_over(*id));
        (all, mine)
    }

    /// The changes that go back unnamed with this one and those of `goes_with`: the same hand-over made them wholly on the
    /// place of one that goes back. None when the change goes back alone.
    pub fn goes_inside(&self, change: u64) -> Vec<u64> {
        let e = self.core_editor();
        let c = e.control();
        let mut going = c.goes_with(change);
        // Alone it goes back with nothing else.
        if going.is_empty() && !c.is_edited_over(change) {
            return vec![];
        }
        going.push(change);
        let mut inside = vec![];
        for (job, by) in going.iter().filter_map(|id| c.change(*id)) {
            let within = |x: &&Change| {
                let covered = |r: &(i64, i64)| merge_ranges(by.ranges.clone(), 0).iter().any(|b| b.0 <= r.0 && r.1 <= b.1);
                x.sequence == by.sequence && x.verdict != Verdict::Undone && !x.ranges.is_empty() && x.tracks.iter().all(|t| by.tracks.contains(t)) && x.ranges.iter().all(covered)
            };
            for x in job.changes.iter().filter(within) {
                if !going.contains(&x.id) && !inside.contains(&x.id) {
                    inside.push(x.id);
                }
            }
        }
        inside
    }

    /// Takes one change back with all that stand on it, as one step of the person. `mine` lets the person's own edits at
    /// these places go back too. Returns how many went back.
    pub fn undo_together(&self, change: u64, mine: bool) -> EditResult<usize> {
        let jobs: std::collections::BTreeSet<u64> = {
            let e = self.core_editor();
            let all = e.control().goes_with(change);
            all.into_iter().chain([change]).filter_map(|id| e.control().change(id).map(|(j, _)| j.id)).collect()
        };
        for job in jobs {
            let _ = self.since_before(job);
        }
        self.held(PERSON, |e| e.undo_together(change, mine)).map(|(_, n)| n)
    }

    /// Takes back every change of a hand-over that can go back, as one step. Returns how many went back and how many could not.
    pub fn undo_all(&self, job: u64) -> EditResult<(usize, usize)> {
        let _ = self.since_before(job);
        self.held(PERSON, |e| e.undo_job(job))
    }

    // Papers

    /// Writes what the app itself found out into the papers, such as the state of a scene. No undo step. For the app only.
    pub fn note_paper(&self, who: &str, command: Command) -> EditResult<Outcome> {
        self.held(who, |e| e.amend(&command))
    }

    /// Writes where the work on the film stands. No undo step.
    pub fn set_run(&self, who: &str, now: vv_core::papers::Run) {
        self.held(who, |e| e.set_run(now));
    }

    /// Writes the film's copy of what people allowed, after the person recorded or withdrew a yes. For the person only. No
    /// undo step, and the copy opens nothing: see `consents`.
    pub fn set_consents(&self, list: Vec<vv_core::consent::Consent>) {
        self.held(PERSON, |e| e.set_consents(list));
    }

    // Versions

    pub fn versions(&self) -> Vec<VersionInfo> {
        self.core().versions.list(&self.project().uid)
    }

    /// Keeps the film as it is now under a name.
    pub fn keep_version(&self, name: &str) -> Result<VersionInfo, String> {
        let p = self.held(PERSON, |e| {
            if e.project().uid.is_empty() {
                e.stamp(&crate::versions::new_uid());
            }
            e.project().clone()
        });
        self.core().versions.keep(&p.uid, &p, name, "", None)
    }

    /// A version that the app keeps for itself, in place of the last one of that slot. What was learned about the files is
    /// left out, since a version that comes back takes that from today.
    fn keep_slot(&self, slot: &str, name: &str, who: &str) -> Result<VersionInfo, String> {
        let mut p = self.held(PERSON, |e| {
            if e.project().uid.is_empty() {
                e.stamp(&crate::versions::new_uid());
            }
            (**e.project()).clone()
        });
        p.papers = None;
        for m in p.media.iter_mut().filter(|m| m.analysis.is_some()) {
            Arc::make_mut(m).analysis = None;
        }
        self.core().versions.keep_in(&p.uid, &p, name, who, None, Some(slot))
    }

    /// Keeps the scene of a card as it is now, in place of the version that was kept of it before. The card says which one it
    /// is, and `restore_scene` brings it back.
    pub fn keep_scene(&self, who: &str, card: Id) -> Result<VersionInfo, String> {
        let p = self.project();
        let c = p.papers.as_deref().and_then(|x| x.scene(card)).filter(|c| c.scene.is_some()).ok_or("That card has no scene in the film yet.")?;
        let v = self.keep_slot(&format!("scene:{card}"), &format!("Scene '{}'", c.name), who)?;
        let note = Command::card(CardPatch::Scene(SceneCardPatch { id: card, ..Default::default() }), 0).by_app(ByApp { version: Some(Some(v.id)), ..Default::default() });
        self.held(who, |e| e.amend(&note)).map_err(|e| e.to_string())?;
        Ok(v)
    }

    /// A kept version, to compare it or to draw frames of it with `render_project`.
    pub fn version(&self, id: u64) -> Result<(VersionInfo, Arc<Project>), String> {
        self.core().versions.load(&self.project().uid, id).map(|(i, p)| (i, Arc::new(p)))
    }

    /// Where the film differs from a kept version: `ranges(sequence)` gives the frames, `whole` what has no place in time.
    pub fn differs_from_version(&self, id: u64) -> Result<vv_core::touch::Touch, String> {
        let (_, old) = self.version(id)?;
        Ok(vv_core::touch::between(&old, &self.project(), PERSON, false))
    }

    pub fn remove_version(&self, id: u64) -> Result<(), String> {
        self.core().versions.remove(&self.project().uid, id)
    }

    /// Brings the whole film back from a kept version, as one step that can be undone.
    pub fn restore_version(&self, id: u64) -> EditResult<()> {
        let (info, old) = self.version(id).map_err(EditError::Invalid)?;
        let name = format!("the version '{}'", info.name);
        // The number of a hand-over counts from the start of the program, so an older version can carry one that another
        // hand-over has now.
        let job = info.job.filter(|j| self.since(*j).is_some_and(|x| x.version == Some(id)));
        self.held(PERSON, |e| e.restore_kept(&old, &name, job, info.time))
    }

    /// Brings some tracks between two frames back from a kept version, as one step that can be undone.
    pub fn restore_part(&self, id: u64, sequence: Id, tracks: &[Id], start: i64, end: i64) -> EditResult<()> {
        let (info, old) = self.version(id).map_err(EditError::Invalid)?;
        self.held(PERSON, |e| e.restore_part(&old, &format!("the version '{}'", info.name), sequence, tracks, start, end))
    }

    /// Brings one scene back from a kept version, as one step that can be undone. What comes after it moves to fit. Music and
    /// looks stay unless `all` is set. The answer has sentences for the person.
    pub fn restore_scene(&self, id: u64, sequence: Id, scene: Id, all: bool) -> EditResult<Vec<String>> {
        let (info, old) = self.version(id).map_err(EditError::Invalid)?;
        self.held(PERSON, |e| e.restore_scene(&old, &format!("the version '{}'", info.name), sequence, scene, all))
    }
}
