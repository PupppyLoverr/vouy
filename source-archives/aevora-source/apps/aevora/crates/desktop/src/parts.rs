//! Rows and cards that several views share.

mod block;
mod edit;
#[cfg(test)]
mod look;
mod pick;
mod quick;
mod row;

pub use block::{Block, drop_block, now_line};

pub use edit::{Drafts, InPlace, PAUSE};
pub use pick::{finder, named, outdent, priority_items, project_items, read_tags, shy, tag_menu, task_tags};

pub use quick::{event_marks, marks_of, quick_marks, reading};
pub use row::{
    BoardCard, RowLook, TASK, TASK_TEXT, TaskRow, paint_when, project_name, project_ring, task_facts, task_height,
    task_when,
};

use crate::icons;
use crate::kit::{Row, Txt, clock_text, right};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::calendar::{self, Event, Occurrence, Reminder, When};
use core_model::projects::Tint;
use core_model::tasks::{Priority, Task, TaskView, has_tag};
use core_model::{Id, Ref, RefKind, time};
use eframe::egui;
use egui::{CornerRadius, Response, Sense, Ui, vec2};
use jiff::Timestamp;
use jiff::civil::Date;

/// Marks a task as done or open again, with a way back.
pub fn toggle_done(shell: &mut Shell, id: &Id) {
    let done = shell.ws.tasks.get(id).is_some_and(|t| !t.is_done());
    let label = if done { "Complete task" } else { "Reopen task" };
    shell.ws.change::<Task>(label, id, |t| t.done = done.then(time::now));
    if done {
        shell.offer_undo("Task completed");
    }
}

/// How many tasks of a project are done, and how many it has.
pub fn project_tally(shell: &Shell, project: &Id) -> (usize, usize) {
    let of = shell.ws.tasks.items().iter().filter(|t| t.project.as_ref() == Some(project));
    of.fold((0, 0), |(done, all), task| (done + usize::from(task.is_done()), all + 1))
}

/// What of a project is done, from 0 to 1, for its sun. Nothing when it has no
/// tasks.
pub fn project_share(shell: &Shell, project: &Id) -> Option<f32> {
    let (done, all) = project_tally(shell, project);
    (all > 0).then(|| done as f32 / all as f32)
}

/// The flag of a priority, filled in its color. Nothing is drawn for none.
pub fn flag(painter: &egui::Painter, center: egui::Pos2, priority: Priority, size: f32) {
    let tint = match priority {
        Priority::High => Tint::Red,
        Priority::Medium => Tint::Yellow,
        Priority::Low => Tint::Blue,
        Priority::None => return,
    };
    icons::paint_full(painter, "flag", center, size, theme().tint(tint).solid);
}

/// Gives a new task what it needs to show up in `view`.
pub fn fit_task(task: &mut Task, view: &TaskView, today: Date) {
    let is_free = task.day().is_none() && !task.is_someday();
    match view {
        TaskView::Today if is_free => task.plan(Some(today), None),
        TaskView::Upcoming if is_free => task.plan(Some(time::add_days(today, 1)), None),
        TaskView::Someday if is_free => task.set_someday(true),
        TaskView::Project(id) if task.project.is_none() => task.project = Some(id.clone()),
        TaskView::Tag(tag) if !has_tag(&task.tags, tag) => task.tags.push(tag.clone()),
        _ => {}
    }
}

/// "today", "tomorrow", "Friday" or "12 Mar", inside of a sentence.
pub fn day_in_text(date: Date, today: Date) -> String {
    let name = time::friendly_date(date, today);
    let near = matches!(name.as_str(), "Today" | "Tomorrow" | "Yesterday");
    if near { name.to_lowercase() } else { name }
}

/// The hours of an event, or "All day". One without a length has one time.
pub fn hours(event: &Occurrence, twelve: bool) -> String {
    if event.all_day {
        return "All day".into();
    }
    let start = clock_text(event.start.time(), twelve);
    if event.end.timestamp() <= event.start.timestamp() {
        return start;
    }
    format!("{start} – {}", clock_text(event.end.time(), twelve))
}

/// What is shown of an event on one of its days: "Until 01:30" on the last day
/// of a night, "Day 2 of 3" in a longer one.
pub fn hours_on(event: &Occurrence, day: Date, twelve: bool) -> String {
    let (first, last) = (event.start.date(), last_day(event));
    let count = (last - first).get_days() + 1;
    if count <= 1 {
        return hours(event, twelve);
    }
    let clock = |at: &jiff::ZonedDateTime| clock_text(at.time(), twelve);
    match (event.all_day, day) {
        (false, day) if day == first => format!("From {}", clock(&event.start)),
        (false, day) if day == last => format!("Until {}", clock(&event.end)),
        _ => format!("Day {} of {count}", (day - first).get_days() + 1),
    }
}

/// The same in words, for a list: "10:00 to 12:00".
pub fn hours_in_words(event: &Occurrence, day: Date, twelve: bool) -> String {
    hours_on(event, day, twelve).replace(" – ", " to ")
}

/// The last day an event is on. One that ends at midnight is not on the day
/// that begins then.
pub fn last_day(event: &Occurrence) -> Date {
    if event.end.timestamp() <= event.start.timestamp() {
        return event.start.date();
    }
    let last = event.end.checked_sub(jiff::Span::new().nanoseconds(1)).map_or(event.end.date(), |at| at.date());
    last.max(event.start.date())
}

const EXTRA_GAP: f32 = 14.0;

/// An event in a list, as it is on one of its days.
pub fn event_row_on(ui: &mut Ui, shell: &mut Shell, event: &Occurrence, day: Date) -> Response {
    let t = theme();
    let past = event.end.timestamp() < shell.now;
    let id = ("event", event.event.as_str(), event.key.to_string(), day.to_string());
    let selected = shell.peek.as_ref().is_some_and(|p| p.id == event.event) && shell.peek_day == Some(event.key);
    let response = Row::new(id, named(&event.title)).height(30.0).selected(selected).show(ui, |ui, _| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (bar, _) = ui.allocate_exact_size(vec2(3.0, 14.0), Sense::hover());
        let color = t.tint(event.color).solid;
        let color = if past { color.gamma_multiply(0.45) } else { color };
        ui.painter().rect_filled(bar, CornerRadius::same(2), color);
        ui.add_space(10.0);
        let title = Txt::new(named(&event.title)).medium().one_line();
        let title = if past { title.muted() } else { title };
        right(ui, |ui| {
            Txt::detail(hours_in_words(event, day, shell.config.twelve_hour)).even().show(ui);
            ui.add_space(EXTRA_GAP);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                title.show(ui);
                ui.add_space(10.0);
                if !event.location.is_empty() && ui.available_width() > 40.0 {
                    Txt::detail(&event.location).show(ui);
                }
            });
        });
    });
    if response.clicked() {
        open_event(shell, event);
    }
    response
}

/// Shows one appearance of an event in the inspector.
pub fn open_event(shell: &mut Shell, event: &Occurrence) {
    shell.peek_day = Some(event.key);
    shell.open(&Ref::new(RefKind::Event, event.event.clone()));
}

/// A new event of one hour: at the next full hour, or at the start of the
/// working day on another date than today.
pub fn new_event(shell: &Shell, date: Option<Date>) -> Event {
    let now = time::local(shell.now);
    let next = now.saturating_add(jiff::Span::new().hours(1));
    let start = match date {
        Some(day) if day != now.date() => day.at(shell.config.day_starts as i8 + 1, 0, 0, 0),
        Some(day) if day != next.date() => day.at(23, 0, 0, 0),
        _ => next.date().at(next.hour(), 0, 0, 0),
    };
    let end = start.checked_add(jiff::Span::new().hours(1)).unwrap_or(start);
    let mut event = Event::new("", When::Time { start, end, zone: time::zone_name(now.time_zone()) });
    event.color = Tint::Blue;
    event.reminders = shell.config.default_reminder.map(Reminder).into_iter().collect();
    event
}

/// "5 min ago", "yesterday" or "Tuesday".
pub fn ago(at: Timestamp, now: Timestamp) -> String {
    let (day, today) = (time::local(at).date(), time::local(now).date());
    match (now.as_second() - at.as_second()) / 60 {
        ..1 => "just now".into(),
        minutes @ 1..60 => format!("{minutes} min ago"),
        minutes if day == today => format!("{} h ago", minutes / 60),
        _ if day == time::add_days(today, -1) => "yesterday".into(),
        _ if day > time::add_days(today, -7) => day.strftime("%A").to_string(),
        _ => time::friendly_date(day, today),
    }
}

/// The time that is free between events, from `from` to `to`. Events of whole
/// days and those without a length take no time.
pub fn free_gaps(events: &[Occurrence], from: Timestamp, to: Timestamp) -> Vec<(Timestamp, Timestamp)> {
    let taken = events.iter().filter(|e| !e.all_day).map(|e| (e.start.timestamp(), e.end.timestamp()));
    let mut taken: Vec<_> = taken.filter(|(start, end)| end > start && *end > from && *start < to).collect();
    taken.sort();
    let (mut free, mut out) = (from, Vec::new());
    for (start, end) in taken {
        if start > free {
            out.push((free, start));
        }
        free = free.max(end);
    }
    if to > free {
        out.push((free, to));
    }
    out
}

/// The events from `from` to `to`, both included, in the zone of this computer.
pub fn agenda(shell: &Shell, from: Date, to: Date) -> Vec<Occurrence> {
    calendar::recur::agenda(shell.ws.events.items(), from, time::add_days(to, 1), &time::local_zone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: i8, minute: i8) -> Timestamp {
        let at = jiff::civil::date(2026, 4, 16).at(hour, minute, 0, 0);
        time::local_zone().to_zoned_datetime(at).unwrap().timestamp()
    }

    fn event(title: &str, from: (i8, i8), to: (i8, i8)) -> Event {
        let clock = |(hour, minute): (i8, i8)| jiff::civil::date(2026, 4, 16).at(hour, minute, 0, 0);
        let zone = time::zone_name(&time::local_zone());
        Event::new(title, When::Time { start: clock(from), end: clock(to), zone })
    }

    #[test]
    fn free_time_lies_between_the_events() {
        let day = jiff::civil::date(2026, 4, 16);
        let events = [
            event("Late", (15, 0), (16, 0)),
            event("Early", (8, 30), (9, 30)),
            event("Over it", (9, 0), (10, 0)),
            event("No length", (12, 0), (12, 0)),
            Event::new("All day", When::Day { first: day, last: day }),
        ];
        let found = calendar::recur::agenda(&events, day, time::add_days(day, 1), &time::local_zone());
        assert_eq!(found.len(), 5);
        let gaps = free_gaps(&found, at(9, 0), at(18, 0));
        assert_eq!(gaps, [(at(10, 0), at(15, 0)), (at(16, 0), at(18, 0))]);
        assert_eq!(free_gaps(&found, at(8, 30), at(10, 0)), []);
        assert_eq!(free_gaps(&[], at(9, 0), at(10, 0)), [(at(9, 0), at(10, 0))]);
    }
}
