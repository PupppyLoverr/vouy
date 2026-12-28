//! What the engine knows about the AIs, as the views of the window read it. The one place that fills [`AiView`].

use vv_core::control::{self, ASSISTANT, AtWork, Part, StageState, View};
use vv_core::{Id, Project, Sequence};

use crate::ai_state::{About, AgentAtWork, AiView, Area, Asks, Change, Now, Note, Planned, Question, Since, Step, StepState, Taken, Verdict, WorkState};

/// What waits for the person beside the hand-overs: a question of permission, or a limit at which the app stopped the
/// built-in AI.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub who: String,
    pub text: String,
    pub answers: Vec<String>,
    pub about: About,
}

/// How a name of the engine is shown: the built-in AI by its model, every other by its own. One from outside that goes by
/// the name of the built-in AI is told apart from it.
pub fn shown_name(who: &str, built_in: &str) -> String {
    if who == ASSISTANT {
        built_in.into()
    } else if who.trim().to_lowercase() == built_in.to_lowercase() {
        format!("{} (outside)", who.trim())
    } else {
        who.into()
    }
}

pub fn view(v: &View, since: Option<&control::Since>, waiting: &[Waiting], p: &Project, built_in: &str) -> AiView {
    let s = p.active();
    let away = |a: &AtWork| a.name != ASSISTANT && v.known.iter().any(|k| k.name == a.name && !k.connected);
    let agents = v.agents.iter().map(|a| AgentAtWork { away: away(a), ..agent(a, waiting.iter().find(|w| w.who == a.name), p, s, built_in) }).collect();
    AiView { agents, since: since.map(|x| changed(x, s, built_in)) }
}

/// A part of the engine as the window words it.
pub fn area(part: &Part, sequence: Id, p: &Project) -> Area {
    let s = p.active();
    let of = |words: &str| match p.sequence(sequence) {
        Some(q) => Area::Elsewhere(format!("{words} of {}", q.name)),
        None => Area::Elsewhere(format!("{words} of a sequence that is gone")),
    };
    match part {
        Part::Film => Area::Film,
        Part::Scene { scene } if s.scene(*scene).is_some() => Area::Scene(*scene),
        Part::Scene { scene } => match p.sequences.iter().find_map(|q| q.scene_number(*scene).map(|n| (q, n))) {
            Some((q, n)) => Area::Elsewhere(format!("scene {n} of {}", q.name)),
            None => Area::Scene(*scene),
        },
        Part::Tracks { tracks } if sequence == s.id => Area::Tracks(tracks.clone()),
        Part::Range { start, end } if sequence == s.id => Area::Range { start: *start, end: *end },
        Part::TracksInRange { tracks, start, end } if sequence == s.id => Area::TracksInRange { tracks: tracks.clone(), start: *start, end: *end },
        Part::Tracks { tracks } => of(&if tracks.len() == 1 { "1 track".into() } else { format!("{} tracks", tracks.len()) }),
        _ => of("a part"),
    }
}

/// The part of the engine for an area of the open sequence.
pub fn part(area: &Area) -> Option<Part> {
    Some(match area.clone() {
        Area::Film => Part::Film,
        Area::Scene(scene) => Part::Scene { scene },
        Area::Tracks(tracks) => Part::Tracks { tracks },
        Area::Range { start, end } => Part::Range { start, end },
        Area::TracksInRange { tracks, start, end } => Part::TracksInRange { tracks, start, end },
        Area::Elsewhere(_) => return None,
    })
}

pub fn asks(a: control::Asks) -> Asks {
    match a {
        control::Asks::EveryStage => Asks::EveryStage,
        control::Asks::StartAndEnd => Asks::StartAndEnd,
        control::Asks::Never => Asks::Never,
    }
}

pub fn asks_of(a: Asks) -> control::Asks {
    match a {
        Asks::EveryStage => control::Asks::EveryStage,
        Asks::StartAndEnd => control::Asks::StartAndEnd,
        Asks::Never => control::Asks::Never,
    }
}

/// What the person can say to a treatment. The yes has the word of the question: "Start", or "Go on" after a change.
fn treatment_answers(asked: &[String]) -> Vec<String> {
    vec![asked.first().cloned().unwrap_or_else(|| "Start".into()), "Send back".into(), "Read it".into()]
}

fn agent(a: &AtWork, waiting: Option<&Waiting>, p: &Project, s: &Sequence, built_in: &str) -> AgentAtWork {
    let name = shown_name(&a.name, built_in);
    let gets = area(&a.gets, a.sequence, p);
    let mut state = match a.state {
        control::WorkState::Editing => WorkState::Editing,
        control::WorkState::Paused => WorkState::Paused,
        control::WorkState::Asking => WorkState::Asking,
        control::WorkState::Done | control::WorkState::TakenBack => WorkState::Done,
    };
    let mut question = a.question.as_ref().filter(|_| state == WorkState::Asking).map(|q| {
        // The engine writes the name it knows into the questions about stages.
        let text = q.text.strip_prefix(&a.name).filter(|_| q.gate).map_or_else(|| q.text.clone(), |rest| format!("{}{rest}", first(&name)));
        if q.gate && q.treatment.is_some() {
            return Question { text, answers: treatment_answers(&q.answers), about: About::Treatment(q.id) };
        }
        Question { text, answers: q.answers.clone(), about: if q.gate { About::Stage } else { About::Work } }
    });
    // Before its plan is told there is nothing to answer yet: it reads the film.
    let plans = state == WorkState::Asking && question.is_none();
    if plans {
        state = WorkState::Editing;
    }
    if let Some(w) = waiting.filter(|_| state != WorkState::Done) {
        state = WorkState::Asking;
        question = Some(Question { text: w.text.clone(), answers: w.answers.clone(), about: w.about });
    }
    let live = state != WorkState::Done;
    let taken = if live { taken(a, &gets, s) } else { vec![] };
    let mine = |track: Id, frame: i64| taken.iter().any(|t| t.track.is_none_or(|x| x == track) && (t.start..t.end).contains(&frame));
    // A film in stages is cut one scene after the other.
    let scene = p.papers.as_deref().filter(|_| a.film && live).and_then(|x| {
        let at = x.scenes.iter().position(|c| Some(c.id) == x.run.card)?;
        Some(format!(", scene {} of {}", at + 1, x.scenes.len()))
    });
    AgentAtWork {
        id: a.job,
        who: a.name.clone(),
        unproven: !a.proven && a.name != ASSISTANT,
        away: false,
        state,
        asks: asks(a.asks),
        request: a.request.clone(),
        steps: a
            .steps
            .iter()
            .map(|x| Step {
                name: x.name.clone() + scene.as_deref().filter(|_| x.state == StageState::Now).unwrap_or_default(),
                state: match x.state {
                    StageState::Done => StepState::Done,
                    StageState::Now if live => StepState::Now,
                    // It ended before it said that this stage was done.
                    StageState::Now => StepState::Next,
                    StageState::Next => StepState::Next,
                },
            })
            .collect(),
        plans,
        film: a.film,
        question,
        now: a.now.as_ref().filter(|n| live && n.sequence == s.id && s.track(n.track).is_some() && !mine(n.track, n.frame)).map(|n| Now {
            frame: n.frame.max(0),
            track: n.track,
            clip: n.clip.filter(|c| s.find_clip(*c).is_some_and(|(t, c)| t.id == n.track && c.contains(n.frame))),
            label: n.label.clone(),
        }),
        notes: notes(a, s),
        planned: a
            .planned
            .iter()
            .filter(|d| live && d.sequence == s.id && s.track(d.track).is_some())
            .map(|d| Planned { track: d.track, start: d.start, duration: d.duration, name: d.name.clone() })
            .collect(),
        made: a.made.iter().copied().filter(|c| s.find_clip(*c).is_some()).collect(),
        changes: a.changes,
        taken,
        name,
        gets,
    }
}

/// The name at the start of a sentence.
pub fn first(name: &str) -> &str {
    if name == "the AI" { "The AI" } else { name }
}

fn notes(a: &AtWork, s: &Sequence) -> Vec<Note> {
    let mut out: Vec<Note> = a
        .notes
        .iter()
        .filter(|n| s.note(n.id).is_some())
        .map(|n| Note { id: n.id, frame: n.frame, text: n.text.clone(), answer: n.answers.iter().rev().find(|x| x.by != vv_core::editor::PERSON).map(|x| x.text.clone()) })
        .collect();
    out.sort_by_key(|n| n.frame);
    out
}

/// What the person took back: the gaps between the pieces the AI still holds, and the stretches of single tracks.
fn taken(a: &AtWork, gets: &Area, s: &Sequence) -> Vec<Taken> {
    let mut out: Vec<Taken> = a.taken.iter().filter(|r| r.sequence == s.id && r.start < r.end).map(|r| Taken { track: Some(r.track), start: r.start, end: r.end }).collect();
    if let Some((mut at, end)) = gets.span(s) {
        let mut pieces: Vec<(i64, i64)> = a.pieces.iter().map(|x| (x.start, x.end)).collect();
        pieces.sort_unstable();
        for (from, to) in pieces.into_iter().chain([(end, end)]) {
            if at < from.min(end) {
                out.push(Taken { track: None, start: at, end: from.min(end) });
            }
            at = at.max(to);
        }
    }
    out
}

fn changed(x: &control::Since, s: &Sequence, built_in: &str) -> Since {
    let changes: Vec<Change> = x
        .changes
        .iter()
        .filter(|c| c.sequence == s.id || c.sequence == 0)
        .map(|c| Change {
            id: c.id,
            scene: c.scene.filter(|id| s.scene(*id).is_some()),
            start: c.ranges.iter().map(|r| r.0).min().unwrap_or(0),
            end: c.ranges.iter().map(|r| r.1).max().unwrap_or(0),
            what: c.what.clone(),
            why: c.why.clone(),
            unsure: c.unsure,
            verdict: match c.verdict {
                control::Verdict::Open => Verdict::Open,
                control::Verdict::Kept => Verdict::Kept,
                control::Verdict::Undone => Verdict::Undone,
                control::Verdict::Asked => Verdict::Asked,
            },
        })
        .collect();
    Since {
        job: x.job,
        who: shown_name(&x.who, built_in),
        from: time_of_day(x.from),
        minutes: (x.until.saturating_sub(x.from) as f64 / 60.).round() as u32,
        measured: Since::measure(&changes),
        changes,
        untouched: x.untouched.iter().copied().filter(|id| s.scene(*id).is_some()).collect(),
        working: x.working,
    }
}

/// "14:06" where the person is, from seconds since 1970.
pub fn time_of_day(seconds: u64) -> String {
    match jiff::Timestamp::from_second(seconds as i64) {
        Ok(t) => t.to_zoned(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string(),
        Err(_) => String::new(),
    }
}

/// A hand-over that is over and changed nothing.
pub fn without_change(x: &control::Since) -> bool {
    !x.working && x.changes.is_empty() && x.dropped == 0
}
