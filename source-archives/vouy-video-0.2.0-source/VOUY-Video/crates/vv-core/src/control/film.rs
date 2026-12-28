//! The plan 'film': six stages with fixed names, papers before the person's yes, and a yes that belongs to one treatment.

use super::*;

/// The stages of a film, and whether only papers are written in them before the yes.
pub const FILM_STAGES: [(&str, bool); 6] = [("Understand the footage", true), ("Treatment", true), ("Script and scenes", false), ("Edit", false), ("Review", false), ("Fix and hand back", false)];

/// What a yes to a treatment is a yes to. Style and order may still change.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Agreed {
    pub rev: u32,
    pub seconds: f64,
    pub says: String,
    pub audience: String,
    pub sources: Vec<Source>,
}

impl Agreed {
    pub fn of(p: &Project) -> Agreed {
        let Some(t) = p.papers.as_deref().map(|x| &x.treatment) else { return Agreed::default() };
        Agreed { rev: t.mark.rev, seconds: t.seconds, says: t.says.clone(), audience: t.audience.clone(), sources: t.sources.clone() }
    }

    pub fn same(&self, other: &Agreed) -> bool {
        let Agreed { rev: _, seconds, says, audience, sources } = self;
        (*seconds, says, audience, sources) == (other.seconds, &other.says, &other.audience, &other.sources)
    }
}

fn clock(seconds: f64) -> String {
    let s = seconds.round().max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn clip(text: &str, most: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= most { text } else { text.chars().take(most).collect::<String>().trim_end().to_string() + " ..." }
}

/// Whether a change leaves the cut as it is: papers, and files that were brought in.
pub(super) fn papers_only(touch: &Touch) -> bool {
    Touch { papers: vec![], pool: false, ..touch.clone() }.is_empty()
}

/// Whether the papers of a stage are complete, so that it can end.
pub(super) fn complete(job: &Job, stage: usize, p: &Project) -> EditResult<()> {
    let none = crate::papers::Papers::default();
    let papers = p.papers.as_deref().unwrap_or(&none);
    let no = |text: String| Err(EditError::Invalid(text));
    match stage {
        1 => {
            let t = &papers.treatment;
            if t.says.trim().is_empty() || t.seconds <= 0.0 {
                return no("The treatment is not complete: it needs 'says', what the film says, and 'seconds', its length.".into());
            }
        }
        2 => {
            if papers.scenes.is_empty() {
                return no("There are no scene cards yet. Write one for each scene.".into());
            }
            if let Some(c) = papers.scenes.iter().find(|c| c.seconds <= 0.0) {
                return no(format!("The card '{}' has no length yet: give 'seconds'.", c.name));
            }
            let (all, wanted) = (papers.seconds(), papers.treatment.seconds);
            if wanted > 0.0 && (all - wanted).abs() > wanted * 0.1 {
                return no(format!("The scene cards are {} long together. The treatment says {}. Change the lengths, or the treatment.", clock(all), clock(wanted)));
            }
        }
        3 => {
            let theirs = |scene: Option<Id>| job.holes.iter().any(|h| matches!(h, Hole::Scene { scene: x } if Some(*x) == scene));
            let open = papers.scenes.iter().find(|c| c.state < SceneState::Cut && !theirs(c.scene) && !papers.findings.iter().any(|f| f.card == Some(c.id)));
            if let Some(c) = open {
                return no(format!("The scene '{}' is not cut yet. Cut it and set the state of its card to cut, or write a finding on it that says why it is left out.", c.name));
            }
        }
        5 => {
            let n = papers.findings.iter().filter(|f| f.weight == Weight::Must && f.state == FindingState::Open).count();
            if n > 0 {
                return no(format!("{n} finding{} at 'must' still open. Repair {}, or leave {} with a reason in 'why'.", if n == 1 { " is" } else { "s are" }, if n == 1 { "it" } else { "them" }, if n == 1 { "it" } else { "them" }));
            }
        }
        _ => {}
    }
    Ok(())
}

impl Job {
    /// The first stage that is still to come begins, unless one runs.
    pub(super) fn begin_next(&mut self) {
        if !self.stages.iter().any(|s| s.state == StageState::Now)
            && let Some(s) = self.stages.iter_mut().find(|s| s.state == StageState::Next)
        {
            s.state = StageState::Now;
        }
    }

    /// Asks for the yes to the treatment as it is now. Until then the cut waits.
    pub(super) fn offer(&mut self, who: &str, p: &Project, id: u64) {
        let now = Agreed::of(p);
        let (text, first) = match &self.agreed {
            None => (format!("{who} planned a film of {}: \"{}\" Read the treatment. Start?", clock(now.seconds), clip(&now.says, 200)), "Start"),
            Some(was) => {
                let mut what = vec![];
                if was.seconds != now.seconds {
                    what.push(format!("the film was to be {} long and is now {}", clock(was.seconds), clock(now.seconds)));
                }
                if was.says != now.says {
                    what.push(format!("it was to say \"{}\" and now says \"{}\"", clip(&was.says, 120), clip(&now.says, 120)));
                }
                if was.audience != now.audience {
                    what.push(format!("it was for \"{}\" and is now for \"{}\"", clip(&was.audience, 80), clip(&now.audience, 80)));
                }
                if was.sources != now.sources {
                    what.push("it is made from something else".into());
                }
                (format!("{who} changed the treatment after your yes: {}. Go on with it?", list(&what)), "Go on")
            }
        };
        self.gate = Gate::Papers;
        self.question = Some(Question { id, text, answers: vec![first.into(), "Not yet".into()], gate: true, treatment: Some(now.rev) });
        self.offered = Some(now);
    }
}

impl Control {
    /// The plan of a whole film: `FILM_STAGES`. It goes on where the film's papers say that the work stands. A yes that the
    /// person gave to this very treatment still counts.
    pub fn tell_film(&mut self, who: &str, p: &Project) -> EditResult<()> {
        let id = self.id();
        let now = Agreed::of(p);
        let yes = self.jobs.iter().rev().filter_map(|j| j.agreed.as_ref()).find(|a| a.same(&now)).cloned();
        let run = p.papers.as_deref().map(|x| x.run.clone()).unwrap_or_default();
        let done = if run.stages.last().is_some_and(|e| e.stage >= 6) { 0 } else { usize::from(run.stage).saturating_sub(1).min(5) };
        let j = self.mine(who)?;
        if !matches!(j.part, Part::Film) {
            return Err(EditError::Outside("The plan 'film' is for a whole film, and you hold only a part of it. Tell your own stages.".into()));
        }
        if j.film && j.stages.iter().any(|s| s.state != StageState::Done) {
            return Ok(());
        }
        j.film = true;
        j.question = None;
        j.stages = FILM_STAGES.iter().enumerate().map(|(i, (name, paper))| Stage { name: (*name).into(), state: if i < done { StageState::Done } else { StageState::Next }, paper: *paper }).collect();
        if j.asks == Asks::Never {
            j.gate = Gate::Open;
            j.begin_next();
        } else if done < 2 {
            j.gate = Gate::Papers;
            j.begin_next();
        } else if yes.is_none() {
            j.offer(who, p, id);
        } else {
            (j.gate, j.agreed) = (Gate::Open, yes);
            if j.asks == Asks::EveryStage {
                j.gate = Gate::Stage;
                let text = format!("{who} goes on at stage {} of 6: {}. Go on?", done + 1, FILM_STAGES[done].0);
                j.question = Some(Question { id, text, answers: vec!["Go on".into(), "Not yet".into()], gate: true, treatment: None });
            } else {
                j.begin_next();
            }
        }
        self.revision += 1;
        Ok(())
    }

    /// `stage_done` with the film as it is now, which the stages of a film need.
    pub fn stage_done_in(&mut self, who: &str, p: &Project) -> EditResult<bool> {
        self.stage_ends(who, Some(p))
    }

    /// The person does not want this treatment yet. The agent writes it again and asks again.
    pub fn send_back(&mut self, who: &str, wish: &str) -> bool {
        let Some(i) = self.live(who) else { return false };
        let j = &mut self.jobs[i];
        if j.gate != Gate::Papers || j.question.take_if(|q| q.gate).is_none() {
            return false;
        }
        j.offered = None;
        for (k, s) in j.stages.iter_mut().enumerate() {
            match k {
                1 => s.state = StageState::Now,
                _ if s.state == StageState::Now => s.state = StageState::Next,
                _ => {}
            }
        }
        let wish = wish.trim();
        self.tell(who, format!("The person sent the treatment back.{} Change it and mark the stage as done again.", if wish.is_empty() { String::new() } else { format!(" They wrote: \"{wish}\"") }));
        self.revision += 1;
        true
    }

    /// Narrows what an agent holds to a piece of it, or widens it again with None. For the app, never for an agent.
    pub fn keep_within(&mut self, who: &str, part: Option<Part>, sequence: Option<Id>, p: &Project) -> EditResult<()> {
        let within = part.map(|x| self.settle(p, x, sequence)).transpose()?;
        let j = self.mine(who)?;
        if within.is_some() {
            // What it made elsewhere is not a part of this piece.
            (j.made_tracks, j.made_sequences, j.freed) = Default::default();
        }
        j.within = within;
        Ok(())
    }

    /// The hand-over was made because nobody is there. It ends when a person comes.
    pub fn stands_alone(&mut self, who: &str) {
        if let Some(i) = self.live(who) {
            self.jobs[i].alone = true;
        }
        // No person handed it over, so the agent is not told that one did.
        self.take_messages(who);
    }

    /// The yes belongs to one treatment. When someone else changes what it was a yes to, the cut waits again. What the
    /// person writes there needs no yes.
    pub(super) fn reads_treatment(&mut self, who: &str, touch: &Touch, after: &Project) {
        if touch.papers.is_empty() {
            return;
        }
        let now = Agreed::of(after);
        for i in 0..self.jobs.len() {
            let j = &self.jobs[i];
            if !(j.live() && j.film) || j.asks == Asks::Never {
                continue;
            }
            let standing = j.gate == Gate::Papers && j.question.as_ref().is_some_and(|q| q.gate);
            let shown = if standing { j.offered.as_ref() } else { j.agreed.as_ref() };
            if shown.is_some_and(|a| a.same(&now)) || shown.is_none() && !j.stages.get(1).is_some_and(|s| s.state == StageState::Done) {
                continue;
            }
            let (id, name) = (self.id(), self.jobs[i].who.clone());
            let j = &mut self.jobs[i];
            if who == PERSON {
                if standing {
                    let id = j.question.as_ref().map_or(id, |q| q.id);
                    j.offer(&name, after, id);
                } else {
                    j.agreed = Some(now.clone());
                }
                self.tell(&name, "The person changed the treatment. Read it again and go by what it says now.".into());
            } else if standing && j.agreed.as_ref().is_some_and(|a| a.same(&now)) {
                (j.gate, j.question, j.offered) = (Gate::Open, None, None);
            } else {
                j.offer(&name, after, id);
            }
            self.revision += 1;
        }
    }
}
