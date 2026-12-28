//! What a stretch of days holds. It is worked out again only when something in
//! the workspace or the period itself changes.

use super::layout::{Piece, Strip, is_bar, lanes, last_day, pieces};
use crate::shell::Shell;
use core_model::calendar::{self, Occurrence};
use core_model::projects::Tint;
use core_model::tasks::{Priority, Task};
use core_model::time::add_days;
use core_model::{Id, time};
use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use std::cmp::Reverse;
use std::rc::Rc;

/// A task on the day it is planned for, or on its last one.
#[derive(Clone, Debug, PartialEq)]
pub struct Due {
    pub task: Id,
    pub title: String,
    pub date: Date,
    pub done: bool,
    pub priority: Priority,
}

/// A task that has an hour, and the time it takes there.
#[derive(Clone, Debug)]
pub struct Planned {
    pub due: Due,
    pub minutes: Option<u32>,
    /// The hours it is drawn at, with the color of its project.
    pub takes: Occurrence,
}

/// How long a task without a length is drawn.
pub const USUAL: u32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Event(usize),
    Task(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub first: Date,
    pub days: usize,
    /// Puts every event on a line of its day, not only the long ones.
    pub month: bool,
    pub tasks: bool,
}

pub struct Period {
    pub asked: Asked,
    from: (u64, TimeZone, Date),
    pub events: Vec<Occurrence>,
    pub tasks: Vec<Due>,
    pub planned: Vec<Planned>,
    pub lines: Vec<Line>,
    /// The lines of each week, or of the one row of days over the hours.
    pub rows: Vec<Vec<Strip>>,
    /// What stands between the hours of each day. A piece counts on from the
    /// events to the planned tasks.
    pub columns: Vec<Vec<Piece>>,
}

/// The least minutes an event is drawn high.
pub const LEAST: i32 = 22;

impl Period {
    pub fn get(held: &mut Option<Rc<Period>>, shell: &Shell, asked: &Asked) -> Rc<Period> {
        let from = (shell.ws.generation(), time::local_zone(), shell.today);
        if let Some(period) = held.as_ref().filter(|p| p.asked == *asked && p.from == from) {
            return period.clone();
        }
        let until = add_days(asked.first, asked.days as i64);
        let events = calendar::recur::agenda(shell.ws.events.items(), asked.first, until, &from.1);
        let mut tasks = if asked.tasks { due(shell.ws.tasks.items(), asked.first, until) } else { Vec::new() };
        // What was not done goes on to the next day. An hour that was planned
        // stays where it was.
        tasks.retain(|due| {
            let task = shell.ws.tasks.get(&due.task);
            due.done || task.is_none_or(|t| t.start != Some(due.date) || t.at().is_some() || due.date >= shell.today)
        });
        let planned = if asked.month { Vec::new() } else { take_planned(shell, &mut tasks, &from.1) };
        let period = Rc::new(Period::new(asked.clone(), from, events, tasks, planned));
        *held = Some(period.clone());
        period
    }

    fn new(
        asked: Asked,
        from: (u64, TimeZone, Date),
        events: Vec<Occurrence>,
        tasks: Vec<Due>,
        planned: Vec<Planned>,
    ) -> Self {
        let on_lines = (0..events.len()).filter(|i| asked.month || is_bar(&events[*i])).map(Line::Event);
        let lines: Vec<Line> = on_lines.chain((0..tasks.len()).map(Line::Task)).collect();
        let dates: Vec<(Date, Date)> = lines
            .iter()
            .map(|line| match line {
                Line::Event(i) if is_bar(&events[*i]) => (events[*i].start.date(), last_day(&events[*i])),
                Line::Event(i) => (events[*i].start.date(), events[*i].start.date()),
                Line::Task(i) => (tasks[*i].date, tasks[*i].date),
            })
            .collect();
        let row = if asked.month { 7 } else { asked.days };
        let start = |at: usize| add_days(asked.first, at as i64);
        let rows = (0..asked.days.div_ceil(row)).map(|r| lanes(&dates, start(r * row), row)).collect();
        let columns = if asked.month {
            Vec::new()
        } else {
            let all: Vec<Occurrence> = events.iter().chain(planned.iter().map(|p| &p.takes)).cloned().collect();
            (0..asked.days).map(|d| pieces(&all, start(d), LEAST)).collect()
        };
        Self { asked, from, events, tasks, planned, lines, rows, columns }
    }
}

/// Takes those with an hour out of the tasks of some days.
fn take_planned(shell: &Shell, tasks: &mut Vec<Due>, zone: &TimeZone) -> Vec<Planned> {
    let mut planned = Vec::new();
    tasks.retain(|due| {
        let Some(task) = shell.ws.tasks.get(&due.task).filter(|t| t.start == Some(due.date)) else { return true };
        let Some(start) = task.at().and_then(|at| zone.to_zoned_datetime(due.date.to_datetime(at)).ok()) else {
            return true;
        };
        let minutes = task.minutes();
        let end = start.saturating_add(i64::from(minutes.unwrap_or(USUAL)).minutes());
        let takes = Occurrence {
            event: task.id.clone(),
            key: due.date,
            title: task.title.clone(),
            location: String::new(),
            color: tint_of(shell, task),
            all_day: false,
            start,
            end,
            repeats: false,
        };
        planned.push(Planned { due: due.clone(), minutes, takes });
        false
    });
    planned
}

/// The color of the project of a task.
pub fn tint_of(shell: &Shell, task: &Task) -> Tint {
    shell.ws.project(task.project.as_ref()).map_or(Tint::Neutral, |p| p.color)
}

/// Tasks from `first` until before `until`: by day, open ones first. One that
/// is planned for another day than its last one is there on both while it is
/// open.
pub fn due(tasks: &[Task], first: Date, until: Date) -> Vec<Due> {
    let mut out: Vec<(&Task, Date)> = Vec::new();
    for task in tasks {
        let last = task.due.filter(|due| !task.is_done() && Some(*due) != task.day());
        let days = [task.day(), last].into_iter().flatten().filter(|day| (first..until).contains(day));
        out.extend(days.map(|day| (task, day)));
    }
    out.sort_by_key(|(t, date)| (*date, t.is_done(), Reverse(t.priority), t.created));
    out.into_iter()
        .map(|(t, date)| Due {
            task: t.id.clone(),
            title: t.title.clone(),
            date,
            done: t.is_done(),
            priority: t.priority,
        })
        .collect()
}
