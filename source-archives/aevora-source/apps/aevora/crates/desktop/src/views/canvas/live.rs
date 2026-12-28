use crate::parts::hours_in_words;
use crate::parts::named;
use crate::route::icon_of;
use crate::shell::Shell;
use crate::theme::theme;
use core_model::calendar::{Event, recur};
use core_model::{Ref, RefKind, time};
use eframe::egui::Color32;
use jiff::Timestamp;
use jiff::civil::Date;
use std::collections::HashMap;

/// What an object that stands for a thing of the workspace shows about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    pub icon: &'static str,
    pub title: String,
    pub line: String,
    /// What it is, and when it was changed.
    pub foot: String,
    /// When a task is due.
    pub date: String,
    pub color: Option<Color32>,
    /// Set for tasks.
    pub done: Option<bool>,
    pub late: bool,
    pub missing: bool,
}

/// Remembers what was looked up until something in the workspace changes.
#[derive(Default)]
pub struct Lives {
    of: Option<(u64, Date, bool)>,
    known: HashMap<Ref, Live>,
}

impl Lives {
    /// Looks up everything in `wanted` that is not known yet.
    pub fn refresh<'a>(&mut self, shell: &Shell, wanted: impl Iterator<Item = (&'a Ref, &'a str)>) {
        let now = (shell.ws.generation(), shell.today, theme().dark);
        if self.of != Some(now) {
            self.known.clear();
            self.of = Some(now);
        }
        for (target, last) in wanted {
            // Canvases do not count towards the generation of the workspace.
            if target.kind == RefKind::Canvas || !self.known.contains_key(target) {
                self.known.insert(target.clone(), look_up(shell, target, last));
            }
        }
    }

    pub fn get(&self, target: &Ref) -> Option<&Live> {
        self.known.get(target)
    }
}

/// The present state of `target`. `last` is the title it had when it was last seen.
pub fn look_up(shell: &Shell, target: &Ref, last: &str) -> Live {
    let icon = icon_of(target.kind);
    found(shell, target).map(|live| Live { icon, ..live }).unwrap_or_else(|| {
        let line = format!("This {} does not exist any more", target.kind.label().to_lowercase());
        Live { icon, title: named(last).into(), line, missing: true, ..Live::default() }
    })
}

fn found(shell: &Shell, target: &Ref) -> Option<Live> {
    let (ws, t) = (&shell.ws, theme());
    let id = &target.id;
    Some(match target.kind {
        RefKind::Note | RefKind::Document => {
            let page = ws.pages.get(id)?;
            let foot = format!("{}, changed {}", target.kind.label(), day(page.updated, shell.today));
            let title = named(&shell.name_of(target).unwrap_or_default()).into();
            Live { title, line: page.excerpt.clone(), foot, ..Live::default() }
        }
        RefKind::Task => {
            let task = ws.tasks.get(id)?;
            let due = task.day().map(|d| time::friendly_date(d, shell.today));
            let project = ws.project(task.project.as_ref()).map(|p| named(&p.name).to_string());
            let steps = (!task.subtasks.is_empty()).then(|| {
                let done = task.subtasks.iter().filter(|s| s.done).count();
                format!("{done} of {} steps", task.subtasks.len())
            });
            let date = due.clone().unwrap_or_default();
            let parts: Vec<String> = [due, project, steps].into_iter().flatten().collect();
            let line = if parts.is_empty() { "Task".into() } else { parts.join("  ·  ") };
            let (done, late) = (Some(task.is_done()), task.is_overdue(shell.today));
            Live { title: named(&task.title).into(), line, date, done, late, ..Live::default() }
        }
        RefKind::Event => {
            let event = ws.events.get(id)?;
            let color = Some(t.tint(event.color).solid);
            Live {
                title: named(&event.title).into(),
                line: when(shell, event),
                foot: "Event".into(),
                color,
                ..Live::default()
            }
        }
        RefKind::Project => {
            let project = ws.projects.get(id)?;
            let of = ws.tasks.items().iter().filter(|t| t.project.as_ref() == Some(id));
            let (open, done): (Vec<_>, Vec<_>) = of.partition(|t| !t.is_done());
            let line = format!("{} open, {} done", open.len(), done.len());
            Live {
                title: named(&project.name).into(),
                line,
                foot: "Project".into(),
                color: Some(t.tint(project.color).solid),
                ..Live::default()
            }
        }
        RefKind::Canvas => {
            let board = ws.boards.summary(id)?;
            let foot = format!("Canvas, changed {}", day(board.info.updated, shell.today));
            Live {
                title: named(&board.info.title).into(),
                line: count(board.objects, "object"),
                foot,
                ..Live::default()
            }
        }
    })
}

/// The day of a change, in the middle of a sentence.
pub fn day(at: Timestamp, today: Date) -> String {
    match time::friendly_date(time::local(at).date(), today).as_str() {
        day @ ("Today" | "Yesterday") => day.to_lowercase(),
        day => day.to_string(),
    }
}

/// The next time an event takes place, or its first time when it is over.
fn when(shell: &Shell, event: &Event) -> String {
    let zone = time::local_zone();
    let first = event.when.first_date();
    let from = first.max(shell.today);
    let ahead = recur::occurrences(event, from, time::add_days(from, 400), &zone);
    let past = || recur::occurrences(event, first, time::add_days(first, 1), &zone);
    let Some(next) = ahead.into_iter().next().or_else(|| past().into_iter().next()) else { return "Event".into() };
    let day = time::friendly_date(next.start.date(), shell.today);
    format!("{day}  ·  {}", hours_in_words(&next, next.start.date(), shell.config.twelve_hour))
}

/// "1 object", "3 objects".
pub fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}
