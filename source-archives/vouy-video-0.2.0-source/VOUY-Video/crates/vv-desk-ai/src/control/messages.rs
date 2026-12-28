//! What is said when a part of the film comes back to the person: one short message, with the way back (7.7).

use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::{App, Window};
use vv_core::control::{AtWork, StageState, WorkState};
use vv_core::{Id, Project};

use super::{Control, hand_back, live};
use crate::ai_state::{self, Area};
use crate::asks;
use crate::ui::{Tone, toast_with};

/// Several edits next to each other are one act of the person, so they are told once.
const QUIET: Duration = Duration::from_secs(20);

/// What the messages remember.
#[derive(Default)]
pub struct Told {
    /// Jobs that ended by themselves and left nothing to look at. They are not taken back.
    pub finished: HashSet<Id>,
    last: Option<(Id, Instant)>,
}

/// What came back between two looks at the engine: the sentence, whose part it was, and the job when it still goes on.
#[derive(Debug, PartialEq)]
pub struct Back {
    pub text: String,
    pub who: String,
    pub rest: Option<Id>,
}

pub fn came_back(before: &[AtWork], after: &[AtWork], p: &Project, cx: &mut App) {
    let built_in = ai_state::built_in(cx);
    for text in finished(before, after, p, &built_in) {
        let look = |window: &mut Window, cx: &mut App| {
            if !asks::since::is_open(cx) {
                asks::since::turn(window, cx);
            }
        };
        toast_with(Tone::Info, text, "Look", look, cx);
    }
    let told = &cx.global::<Control>().told;
    let list = compare(before, after, &told.finished, p, &built_in);
    for b in list {
        let told = &mut cx.global_mut::<Control>().told;
        if let Some(job) = b.rest {
            if told.last.is_some_and(|(j, at)| j == job && at.elapsed() < QUIET) {
                continue;
            }
            told.last = Some((job, Instant::now()));
        }
        toast_with(Tone::Info, b.text, "Hand it back", move |_, cx| hand_back(&b.who, cx), cx);
    }
}

/// Who has finished while another AI still edits. When it was the only one the switch says it.
pub fn finished(before: &[AtWork], after: &[AtWork], p: &Project, built_in: &str) -> Vec<String> {
    let live = |a: &AtWork| !matches!(a.state, WorkState::Done | WorkState::TakenBack);
    if !after.iter().any(live) {
        return vec![];
    }
    let done = after.iter().filter(|a| a.state == WorkState::Done && before.iter().any(|b| b.job == a.job));
    // The next request to the same AI ends the one before it. That is nothing to tell.
    let done = done.filter(|a| !after.iter().any(|x| x.name == a.name && live(x)));
    done.map(|a| format!("{} is done with {}.", live::first(&live::shown_name(&a.name, built_in)), live::area(&a.gets, a.sequence, p).words(p.active()))).collect()
}

/// `before` holds only hand-overs that were going on.
pub fn compare(before: &[AtWork], after: &[AtWork], finished: &HashSet<Id>, p: &Project, built_in: &str) -> Vec<Back> {
    let mut out = vec![];
    for a in before {
        let name = live::shown_name(&a.name, built_in);
        let name = live::first(&name);
        match after.iter().find(|x| x.job == a.job) {
            // Finished by itself, or replaced by the next hand-over to the same agent.
            None if finished.contains(&a.job) || after.iter().any(|x| x.name == a.name && x.job > a.job) => {}
            None => {
                let stop = match a.steps.iter().position(|s| s.state == StageState::Now) {
                    Some(at) => format!("{name} stopped at step {} of {}.", at + 1, a.steps.len()),
                    None => format!("{name} stopped."),
                };
                out.push(Back { text: format!("{} {stop}", yours(&live::area(&a.gets, a.sequence, p), p)), who: a.name.clone(), rest: None });
            }
            Some(now) if now.state != WorkState::Done => {
                let new = |scene: bool| now.pieces != a.pieces && scene || now.taken.len() > a.taken.len() && !scene;
                let text = if new(true) {
                    let scenes = lost_scenes(a, now, p);
                    match scenes.as_slice() {
                        [] if new(false) => "What you touched is yours again.".to_owned(),
                        [] => continue,
                        [one] => yours(&Area::Scene(*one), p),
                        more => format!("{} scenes are yours again.", more.len()),
                    }
                } else if new(false) {
                    "What you touched is yours again.".to_owned()
                } else {
                    continue;
                };
                // What lies behind the end of the film is nothing to edit.
                let end = p.sequence(a.sequence).map_or(0, |s| s.duration());
                let rest = match now.state {
                    _ if !now.pieces.iter().any(|q| q.start < end || q.sequence != 0 && q.sequence != a.sequence) => format!("{name} has nothing left to edit."),
                    WorkState::Paused | WorkState::Asking => format!("{name} keeps the rest."),
                    _ => format!("{name} goes on with the rest."),
                };
                out.push(Back { text: format!("{text} {rest}"), who: a.name.clone(), rest: Some(a.job) });
            }
            Some(_) => {}
        }
    }
    out
}

/// The scenes that an agent held before and does not hold now.
fn lost_scenes(a: &AtWork, now: &AtWork, p: &Project) -> Vec<Id> {
    let Some(s) = p.sequence(a.sequence) else { return vec![] };
    let holds = |x: &AtWork, at: i64| x.pieces.iter().any(|q| (q.sequence == 0 || q.sequence == a.sequence) && (q.start..q.end).contains(&at));
    s.scenes.iter().filter(|x| holds(a, x.start) && !holds(now, x.start)).map(|x| x.id).collect()
}

/// "Scene 33 is yours again."
fn yours(area: &Area, p: &Project) -> String {
    let many = area.tracks().is_some_and(|t| t.len() > 1);
    format!("{} {} yours again.", area.label(p.active()), if many { "are" } else { "is" })
}
