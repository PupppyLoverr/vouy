//! Moving events and changing their length with the pointer.

use super::layout::{DAY, is_bar, minute_of};
use super::period::{Due, Planned, USUAL, tint_of};
use super::{Calendar, Quick, Shape, entry};
use crate::kit::{self, clock_text, length_text};
use crate::parts::{self, named};
use crate::shell::Shell;
use crate::views::event_details::scope;
use core_model::Id;
use core_model::calendar::{Event, Occurrence, When};
use core_model::projects::Tint;
use core_model::tasks::Task;
use core_model::time::{self, add_days, zone_name};
use core_model::workspace::Stored;
use eframe::egui;
use egui::{Key, LayerId, Order, PointerButton, Pos2, Rect, Response, Ui, Vec2, vec2};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ToSpan};

/// Minutes between the places something can be dropped.
pub const STEP: i32 = 15;
/// The same while Shift is held.
const FINE: i32 = 5;
/// The most a task without a length takes where it is put down.
const MOST: i32 = 60;
/// How far something held leans, in radians: two degrees.
const LEAN: f32 = 0.035;

/// A place on the calendar: a day, or a time on a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub date: Date,
    pub minute: Option<i32>,
}

impl Slot {
    pub fn day(date: Date) -> Self {
        Self { date, minute: None }
    }

    pub fn at(date: Date, minute: i32) -> Self {
        Self { date, minute: Some(minute) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Move,
    Start,
    End,
}

/// What the pointer holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    /// Empty time that becomes a new event.
    Empty,
    /// One appearance of an event, as `recur::appearance` gives it.
    Event { shown: Box<Event>, key: Date, grip: Grip },
    /// A task without an hour, and the color of its project.
    Task { shown: Due, tint: Tint },
    /// A task between the hours.
    Block { shown: Due, tint: Tint, when: When, minutes: Option<u32>, grip: Grip },
}

/// What the pointer holds, and between which places.
pub struct Held {
    pub load: Load,
    pub shown: Option<Occurrence>,
    pub from: Slot,
    pub to: Slot,
    /// What is over no day would stay where it was.
    pub out: bool,
    pub copy: Option<Copy>,
    pub since: f64,
    /// It came from another part of the window, with these tasks after it.
    guest: Option<Vec<Id>>,
    /// The last day of a task is moved, not the day it is planned for.
    deadline: bool,
    /// Ctrl leaves the event where it is and puts down another one.
    copies: bool,
    step: i32,
    /// How long the held task takes, when it has a length.
    minutes: Option<u32>,
    /// How far it leans now.
    lean: f32,
}

/// What something looked like where it was picked up, and where in it the
/// pointer is.
pub struct Copy {
    pub rect: Rect,
    pub shape: Shape,
    pub grip: Vec2,
}

impl Held {
    /// Only what is moved can go from the hours to the whole days.
    pub fn stays_in_hours(&self) -> bool {
        let moves = match &self.load {
            Load::Event { grip, .. } | Load::Block { grip, .. } => *grip == Grip::Move,
            Load::Task { .. } => true,
            Load::Empty => false,
        };
        self.from.minute.is_some() && !moves
    }

    /// The task that is held, and the color of its project.
    pub fn task(&self) -> Option<(&Due, Tint)> {
        match &self.load {
            Load::Task { shown, tint } | Load::Block { shown, tint, .. } => Some((shown, *tint)),
            _ => None,
        }
    }

    /// An edge is pulled: what stays where it is, and how long it is, changes.
    pub fn is_pulled(&self) -> bool {
        !matches!(self.load, Load::Empty) && !self.moves()
    }

    fn moves(&self) -> bool {
        match &self.load {
            Load::Event { grip, .. } | Load::Block { grip, .. } => *grip == Grip::Move,
            Load::Task { .. } => true,
            Load::Empty => false,
        }
    }
}

/// `minute` of a day as a moment on the clock. The last minute of a day is the
/// start of the next one.
pub fn clock(date: Date, minute: i32) -> DateTime {
    let over = i64::from(minute.div_euclid(DAY));
    let rest = minute.rem_euclid(DAY);
    let time = Time::new((rest / 60) as i8, (rest % 60) as i8, 0, 0).unwrap_or(Time::midnight());
    add_days(date, over).to_datetime(time)
}

fn snap(minute: i32, step: i32) -> i32 {
    (f64::from(minute) / f64::from(step)).round() as i32 * step
}

/// The time between two places on empty hours, in whole steps. It is at least
/// one step long, in the direction of the pointer.
pub fn stretch(from: i32, to: i32) -> (i32, i32) {
    let floor = |m: i32| m.clamp(0, DAY - STEP).div_euclid(STEP) * STEP;
    (floor(from.min(to)), floor(from.max(to)) + STEP)
}

fn in_zone(at: DateTime, view: &TimeZone, zone: &TimeZone) -> Option<DateTime> {
    let there = view.to_ambiguous_zoned_datetime(at).compatible().ok()?;
    Some(there.with_time_zone(zone.clone()).datetime())
}

/// `when` with its start at `start` on the clock of `view`. A timed event keeps
/// its zone and its length on the clock.
pub fn starting(when: &When, start: DateTime, view: &TimeZone) -> Option<When> {
    let When::Time { start: old, end, zone } = when else { return None };
    let length = old.duration_until(*end).max(SignedDuration::ZERO);
    let start = in_zone(start, view, &when.zone())?;
    Some(When::Time { start, end: start.checked_add(length).ok()?, zone: zone.clone() })
}

/// `when` with one end moved to `at` on the clock of `view`. The other end
/// stays, and at least one step is left between the two.
fn stretched(when: &When, grip: Grip, at: DateTime, view: &TimeZone) -> Option<When> {
    let When::Time { start, end, zone } = when else { return None };
    let at = in_zone(at, view, &when.zone())?;
    let least = SignedDuration::from_mins(i64::from(STEP));
    let (start, end) = match grip {
        Grip::Start => (at.min(end.checked_sub(least).ok()?), *end),
        _ => (*start, at.max(start.checked_add(least).ok()?)),
    };
    Some(When::Time { start, end, zone: zone.clone() })
}

/// Where an event lands when the pointer picked it up at `from` and is at `to`.
pub fn drop_at(when: &When, grip: Grip, from: Slot, to: Slot, view: &TimeZone) -> Option<When> {
    drop_by(when, grip, from, to, STEP, view)
}

/// The same with steps of so many minutes.
pub fn drop_by(when: &When, grip: Grip, from: Slot, to: Slot, step: i32, view: &TimeZone) -> Option<When> {
    let days = i64::from((to.date - from.date).get_days());
    match (when, grip, from.minute, to.minute) {
        (When::Day { first, last }, Grip::Start, ..) => {
            Some(When::Day { first: add_days(*first, days).min(*last), last: *last })
        }
        (When::Day { first, last }, Grip::End, ..) => {
            Some(When::Day { first: *first, last: add_days(*last, days).max(*first) })
        }
        (When::Day { .. }, Grip::Move, _, Some(minute)) => {
            let minute = minute.div_euclid(2 * STEP) * 2 * STEP;
            let start = clock(to.date, minute.min(DAY - 60));
            Some(When::Time { start, end: start.saturating_add(1.hour()), zone: zone_name(view) })
        }
        (_, Grip::Move, Some(_), None) => Some(When::Day { first: to.date, last: to.date }),
        (When::Time { .. }, _, Some(a), Some(b)) => {
            let (start, end) = when.span(view)?;
            let old = if grip == Grip::End { end } else { start }.datetime();
            // Moving only to another day keeps odd minutes as they are.
            let minute = if (b - a).abs() <= step / 2 { minute_of(old) } else { snap(minute_of(old) + b - a, step) };
            let at = clock(add_days(old.date(), days), minute);
            if grip == Grip::Move { starting(when, at, view) } else { stretched(when, grip, at, view) }
        }
        (_, Grip::Move, ..) => when.moved(days),
        _ => None,
    }
}

/// The days between two places, the earlier one first.
pub fn days_between(from: Date, to: Date) -> When {
    When::Day { first: from.min(to), last: from.max(to) }
}

impl Calendar {
    pub fn grab(&mut self, ui: &Ui, load: Load, shown: Option<Occurrence>, spot: Option<(Rect, Shape)>) {
        let Some(at) = ui.input(|i| i.pointer.press_origin()) else { return };
        let since = ui.input(|i| i.time);
        let copy = spot.map(|(rect, shape)| Copy { rect, shape, grip: at - rect.min });
        let Some(from) = self.place.as_ref().map(|place| place(at, false)) else { return };
        self.end_quick();
        self.chosen = None;
        self.held = Some(Held {
            load,
            shown,
            from,
            to: from,
            out: false,
            copy,
            since,
            guest: None,
            deadline: false,
            copies: false,
            step: STEP,
            minutes: None,
            lean: 0.0,
        });
    }

    /// Takes hold of a task on its day.
    pub fn grab_due(&mut self, ui: &Ui, shell: &Shell, due: &Due, rect: Rect) {
        let Some(task) = shell.ws.tasks.get(&due.task) else { return };
        let deadline = task.due == Some(due.date) && task.start != Some(due.date);
        let load = Load::Task { shown: due.clone(), tint: tint_of(shell, task) };
        self.grab(ui, load, None, Some((rect, Shape::Dot)));
        if let Some(held) = &mut self.held {
            held.deadline = deadline;
        }
    }

    /// Takes hold of a task between the hours.
    pub fn grab_block(&mut self, ui: &Ui, task: &Planned, grip: Grip, rect: Rect) {
        let takes = &task.takes;
        let (start, end) = (takes.start.datetime(), takes.end.datetime());
        let when = When::Time { start, end, zone: zone_name(&time::local_zone()) };
        let load = Load::Block { shown: task.due.clone(), tint: takes.color, when, minutes: task.minutes, grip };
        self.grab(ui, load, None, (grip == Grip::Move).then_some((rect, Shape::Block)));
    }

    /// Something that is dragged in from another part of the window.
    fn welcome(&mut self, ui: &Ui, shell: &Shell) {
        let Some(kit::drag::Dragged::Tasks(tasks)) = kit::drag::current(ui.ctx()) else { return };
        let Some((task, rest)) = tasks.split_first().and_then(|(id, rest)| Some((shell.ws.tasks.get(id)?, rest)))
        else {
            return;
        };
        let shown = Due {
            task: task.id.clone(),
            title: task.title.clone(),
            date: task.day().unwrap_or(shell.today),
            done: task.is_done(),
            priority: task.priority,
        };
        self.grab(ui, Load::Task { shown, tint: tint_of(shell, task) }, None, None);
        if let Some(held) = &mut self.held {
            held.guest = Some(rest.to_vec());
        }
    }

    /// Keeps what is held under the pointer, and puts it down when the button
    /// comes up. Escape puts it back.
    pub fn follow(&mut self, ui: &Ui, shell: &mut Shell) {
        if self.held.is_none() {
            self.welcome(ui, shell);
        }
        let Some(mut held) = self.held.take() else { return };
        let ctx = ui.ctx();
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            return ctx.stop_dragging();
        }
        let (at, down, modifiers) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.modifiers));
        held.minutes = held.task().and_then(|(due, _)| shell.ws.tasks.get(&due.task)?.minutes());
        held.step = if modifiers.shift { FINE } else { STEP };
        held.copies = modifiers.command && matches!(held.load, Load::Event { grip: Grip::Move, .. });
        if let (Some(at), Some(place)) = (at, &self.place) {
            held.to = place(at, held.stays_in_hours());
            held.out = held.task().is_some() && !self.days.contains(at);
        }
        if held.guest.is_some() {
            // Only one place gets what is let go.
            if !down && kit::drag::take_drop(ui, self.days).is_none() {
                return;
            }
        }
        if down {
            self.held = Some(held);
        } else {
            self.put_down(shell, held);
        }
    }

    fn put_down(&mut self, shell: &mut Shell, held: Held) {
        let view = time::local_zone();
        if held.out {
            return;
        }
        let lands = self.lands(&held, &view);
        match held.load {
            Load::Empty => self.quick = lands.map(Quick::new),
            Load::Task { shown, .. } => {
                let mut ids = vec![shown.task];
                ids.extend(held.guest.unwrap_or_default());
                match lands {
                    Some(When::Time { start, end, .. }) => plan_at(shell, &ids, start, end),
                    _ if held.deadline => {
                        let date = held.to.date;
                        if shell.ws.change::<Task>("Move task", &ids[0], |t| t.due = Some(date)) {
                            shell.offer_undo(format!("Due {}", parts::day_in_text(date, shell.today)));
                        }
                    }
                    _ if self.mode == super::Mode::Month => super::month::plan_for(shell, &ids, held.to.date),
                    _ => plan_on(shell, &ids, held.to.date),
                }
            }
            Load::Block { shown, when, minutes, grip, .. } => match lands.filter(|lands| *lands != when) {
                Some(When::Time { start, end, .. }) => {
                    let length = start.duration_until(end).as_mins().clamp(1, 1440) as u32;
                    let length = if grip == Grip::Move { minutes } else { Some(length) };
                    let changed = shell.ws.change::<Task>("Plan task", &shown.task, |task| {
                        task.plan(Some(start.date()), Some(start.time()));
                        task.set_minutes(length);
                    });
                    if changed && grip == Grip::Move {
                        shell.offer_undo(planned_text(shell, &shown.title, start));
                    } else if changed {
                        let length = length_text(length.unwrap_or(USUAL));
                        shell.offer_undo(format!("\"{}\" takes {length}", named(&shown.title)));
                    }
                }
                Some(When::Day { first, .. }) => plan_on(shell, &[shown.task], first),
                None => {}
            },
            Load::Event { shown, key, .. } => {
                let Some(when) = lands.filter(|w| *w != shown.when) else { return };
                if held.copies {
                    let title = shown.title.clone();
                    shell.ws.put("Copy event", copy_of(&shown, when));
                    return shell.offer_undo(format!("Copied \"{}\"", named(&title)));
                }
                let text = moved_text(shell, &shown.title, &shown.when, &when, &view);
                let id = shown.id.clone();
                scope::change(shell, &id, key, Event { when, ..*shown }, text);
            }
        }
    }

    pub fn holds(&self, event: &Occurrence) -> bool {
        let held = self.held.as_ref().filter(|held| !held.copies);
        held.and_then(|h| h.shown.as_ref()).is_some_and(|s| s.event == event.event && s.key == event.key)
    }

    pub fn holds_task(&self, task: &Id) -> bool {
        self.held.as_ref().and_then(Held::task).is_some_and(|(shown, _)| shown.task == *task)
    }

    /// What is under the pointer, or about to be made, at its new place.
    pub fn ghost(&self) -> Option<Occurrence> {
        let view = time::local_zone();
        let Some(held) = &self.held else {
            return self.quick.as_ref().filter(|quick| quick.is_elsewhere())?.drawn(&view);
        };
        if held.out {
            return None;
        }
        let (when, like) = (self.lands(held, &view)?, held.shown.clone());
        let task = held.task();
        if task.is_some() && when.is_all_day() {
            return None;
        }
        let (start, end) = when.span(&view)?;
        let color = task.map_or(Tint::Blue, |(_, tint)| tint);
        let title = task.map_or("New event", |(shown, _)| named(&shown.title));
        let like = like.unwrap_or_else(|| Occurrence {
            event: Id::new("e"),
            key: when.first_date(),
            title: title.into(),
            location: String::new(),
            color,
            all_day: false,
            start: start.clone(),
            end: end.clone(),
            repeats: false,
        });
        Some(Occurrence { all_day: when.is_all_day(), start, end, ..like })
    }

    /// When what is held would be, if it were put down now.
    fn lands(&self, held: &Held, view: &TimeZone) -> Option<When> {
        let (from, to, step) = (held.from, held.to, held.step);
        match &held.load {
            Load::Event { shown, grip, .. } => drop_by(&shown.when, *grip, from, to, step, view),
            Load::Block { when, grip, .. } => drop_by(when, *grip, from, to, step, view),
            Load::Task { .. } => to.minute.map(|minute| {
                let length = held.minutes.map(|minutes| minutes as i32);
                let start = (minute.div_euclid(step) * step).min(DAY - length.unwrap_or(USUAL as i32)).max(0);
                let length = length.unwrap_or_else(|| self.room_from(to.date, start));
                let end = clock(to.date, start + length);
                When::Time { start: clock(to.date, start), end, zone: zone_name(view) }
            }),
            Load::Empty => match (from.minute, to.minute) {
                (Some(a), Some(b)) => {
                    let zone = zone_name(view);
                    let ((first, a), (last, b)) = if (from.date, a) <= (to.date, b) {
                        ((from.date, a), (to.date, b))
                    } else {
                        ((to.date, b), (from.date, a))
                    };
                    let (start, end) = if first == last { stretch(a, b) } else { (stretch(a, a).0, stretch(b, b).1) };
                    Some(When::Time { start: clock(first, start), end: clock(last, end), zone })
                }
                _ => Some(days_between(from.date, to.date)),
            },
        }
    }

    /// The minutes that are free from `minute` on, for a task without a length.
    fn room_from(&self, date: Date, minute: i32) -> i32 {
        let day = self.period.as_ref().and_then(|p| {
            let day = usize::try_from((date - p.asked.first).get_days()).ok()?;
            p.columns.get(day)
        });
        let next = day.into_iter().flatten().map(|piece| piece.from).filter(|from| *from > minute).min();
        (next.unwrap_or(DAY).min(DAY) - minute).clamp(STEP, MOST)
    }

    /// What is held, at the pointer and over everything else.
    pub fn lift(&mut self, ui: &Ui, shell: &Shell) {
        let ghost = self.ghost();
        let Some(held) = &mut self.held else { return };
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        if !held.moves() {
            return;
        }
        let ctx = ui.ctx();
        let still = ui.style().animation_time <= 0.0;
        let (moved, passed) = ui.input(|i| (i.pointer.delta().x, i.stable_dt.min(0.05)));
        let wanted = if still { 0.0 } else { (moved / 6.0).clamp(-1.0, 1.0) * LEAN };
        let wanted = if wanted == 0.0 && !still { held.lean.signum() * LEAN * 0.6 } else { wanted };
        held.lean += (wanted - held.lean) * (passed * 12.0).min(1.0);
        if (wanted - held.lean).abs() > 0.001 {
            ctx.request_repaint();
        }
        let time = if still { 0.0 } else { 0.1 };
        let shown = (ui.input(|i| i.time) - held.since) as f32;
        let part = if still { 1.0 } else { (shown / time).clamp(0.0, 1.0) };
        let mut painter = ctx.layer_painter(LayerId::new(Order::Tooltip, egui::Id::unique("held on the calendar")));
        painter.set_opacity(0.4 + 0.58 * part);
        kit::drag::hide_copy(ctx);
        let twelve = shell.config.twelve_hour;
        let size = held.copy.as_ref().map_or(vec2(200.0, 44.0), |copy| copy.rect.size());
        let low = held.copy.as_ref().is_some_and(|copy| copy.shape != Shape::Block);
        let size = vec2(size.x.clamp(120.0, 220.0), if low { 28.0 } else { size.y.clamp(26.0, 120.0) });
        let grip = held.copy.as_ref().map_or(vec2(24.0, 16.0), |copy| copy.grip.min(size * 0.8));
        let rect = Rect::from_min_size(at - grip, size);
        let hours = ghost
            .as_ref()
            .filter(|g| !is_bar(g))
            .map(|g| [entry::hours_to(g, twelve), clock_text(g.start.time(), twelve)].to_vec());
        let more = held.guest.as_ref().map_or(0, Vec::len);
        let (title, tint, task) = match (held.task(), &held.shown) {
            (Some((_, tint)), _) if more > 0 => (format!("{} tasks", more + 1), tint, true),
            (Some((due, tint)), _) => (named(&due.title).to_string(), tint, true),
            (_, Some(event)) => (named(&event.title).to_string(), event.color, false),
            _ => return,
        };
        entry::tile(ui, &painter, rect, held.lean, tint, &title, &hours.unwrap_or_default(), task);
    }

    /// Whether `response` was pulled with the main button.
    pub fn pulled(response: &Response) -> bool {
        response.drag_started_by(PointerButton::Primary)
    }
}

/// Whether a task is on `date` only because it is its last day.
pub fn is_deadline(task: &Task, date: Date) -> bool {
    task.due == Some(date) && task.start.is_some_and(|start| start != date)
}

/// A new event like `event` at another time, which happens once.
pub fn copy_of(event: &Event, when: When) -> Event {
    let new = Event::new(event.title.clone(), when);
    let rev = 0;
    Event {
        id: new.id,
        created: new.created,
        when: new.when,
        rev,
        repeats: None,
        changes: new.changes,
        ..event.clone()
    }
}

fn planned_text(shell: &Shell, title: &str, start: DateTime) -> String {
    let day = parts::day_in_text(start.date(), shell.today);
    format!("Planned \"{}\" for {day}, {}", named(title), clock_text(start.time(), shell.config.twelve_hour))
}

/// Plans tasks one after another. The first takes what is between `start` and
/// `end`.
fn plan_at(shell: &mut Shell, ids: &[Id], start: DateTime, end: DateTime) {
    let first = start.duration_until(end).as_mins().clamp(1, 1440) as u32;
    let mut at = start;
    let mut tasks = Vec::new();
    for (n, id) in ids.iter().enumerate() {
        let Some(mut task) = shell.ws.tasks.get(id).cloned() else { continue };
        let minutes = if n == 0 { first } else { task.minutes().unwrap_or(USUAL) };
        task.plan(Some(at.date()), Some(at.time()));
        task.set_minutes(Some(minutes));
        at = at.saturating_add(i64::from(minutes).minutes());
        tasks.push(task);
    }
    let text = match &tasks[..] {
        [one] => planned_text(shell, &one.title, start),
        several => format!("Planned {} tasks", several.len()),
    };
    if shell.ws.put_all("Plan task", tasks.into_iter().map(Stored::wrap).collect()) {
        shell.offer_undo(text);
    }
}

/// Plans tasks for a day, without an hour.
fn plan_on(shell: &mut Shell, ids: &[Id], date: Date) {
    let mut tasks: Vec<Task> = ids.iter().filter_map(|id| shell.ws.tasks.get(id).cloned()).collect();
    tasks.retain(|task| task.start != Some(date) || task.at().is_some());
    tasks.iter_mut().for_each(|task| task.plan(Some(date), None));
    let day = parts::day_in_text(date, shell.today);
    let text = match &tasks[..] {
        [] => return,
        [one] => format!("Planned \"{}\" for {day}", named(&one.title)),
        several => format!("Planned {} tasks for {day}", several.len()),
    };
    if shell.ws.put_all("Plan task", tasks.into_iter().map(Stored::wrap).collect()) {
        shell.offer_undo(text);
    }
}

fn moved_text(shell: &Shell, title: &str, before: &When, after: &When, view: &TimeZone) -> String {
    let title = named(title);
    let (Some((old, _)), Some((start, end))) = (before.span(view), after.span(view)) else {
        return format!("Moved \"{title}\"");
    };
    let twelve = shell.config.twelve_hour;
    let day = parts::day_in_text(start.date(), shell.today);
    match after {
        When::Day { first, last } if old == start && first != last => {
            format!("\"{title}\" ends {}", parts::day_in_text(*last, shell.today))
        }
        When::Time { .. } if old == start => format!("\"{title}\" ends at {}", clock_text(end.time(), twelve)),
        When::Day { .. } => format!("Moved \"{title}\" to {day}"),
        When::Time { .. } => format!("Moved \"{title}\" to {day}, {}", clock_text(start.time(), twelve)),
    }
}

/// Turns a point on the screen into a day or a time, as it was last drawn. When
/// the second value is true, a point over the hours is the first hour in view.
pub type Place = Box<dyn Fn(Pos2, bool) -> Slot>;

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    fn timed(start: &str, end: &str, zone: &str) -> When {
        When::Time { start: start.parse().unwrap(), end: end.parse().unwrap(), zone: zone.into() }
    }

    fn at(day: i8, minute: i32) -> Slot {
        Slot::at(date(2026, 12, day), minute)
    }

    #[test]
    fn dragging_moves_in_steps_and_across_days() {
        let (when, utc) = (timed("2026-12-24T09:05", "2026-12-24T10:05", "UTC"), zone("UTC"));
        let moved = |from, to| drop_at(&when, Grip::Move, from, to, &utc).unwrap();
        assert_eq!(moved(at(24, 560), at(26, 640)), timed("2026-12-26T10:30", "2026-12-26T11:30", "UTC"));
        assert_eq!(moved(at(24, 560), at(25, 564)), timed("2026-12-25T09:05", "2026-12-25T10:05", "UTC"));
        assert_eq!(moved(at(24, 545), at(24, 1430)), timed("2026-12-24T23:45", "2026-12-25T00:45", "UTC"));
        assert_eq!(moved(at(24, 600), at(24, 0)), timed("2026-12-23T23:00", "2026-12-24T00:00", "UTC"));
    }

    #[test]
    fn an_event_keeps_at_least_a_quarter_of_an_hour() {
        let (when, utc) = (timed("2026-12-24T09:00", "2026-12-24T10:00", "UTC"), zone("UTC"));
        let sized = |grip, from, to| drop_at(&when, grip, from, to, &utc).unwrap();
        assert_eq!(sized(Grip::End, at(24, 600), at(24, 652)), timed("2026-12-24T09:00", "2026-12-24T10:45", "UTC"));
        assert_eq!(sized(Grip::End, at(24, 600), at(24, 100)), timed("2026-12-24T09:00", "2026-12-24T09:15", "UTC"));
        assert_eq!(sized(Grip::Start, at(24, 540), at(24, 900)), timed("2026-12-24T09:45", "2026-12-24T10:00", "UTC"));
        assert_eq!(sized(Grip::End, at(24, 600), at(25, 60)), timed("2026-12-24T09:00", "2026-12-25T01:00", "UTC"));
    }

    #[test]
    fn an_event_from_another_zone_stays_in_its_zone() {
        let when = timed("2026-12-24T18:00", "2026-12-24T19:00", "Asia/Tokyo");
        let ny = zone("America/New_York");
        let moved = drop_at(&when, Grip::Move, at(24, 240), at(24, 300), &ny).unwrap();
        assert_eq!(moved, timed("2026-12-24T19:00", "2026-12-24T20:00", "Asia/Tokyo"));
    }

    #[test]
    fn a_drop_into_the_hour_the_clock_skips_lands_after_it() {
        let ny = zone("America/New_York");
        let when = timed("2026-03-08T01:00", "2026-03-08T01:30", "America/New_York");
        let slot = |minute| Slot::at(date(2026, 3, 8), minute);
        let moved = drop_at(&when, Grip::Move, slot(60), slot(150), &ny).unwrap();
        assert_eq!(moved, timed("2026-03-08T03:30", "2026-03-08T04:00", "America/New_York"));
    }

    #[test]
    fn whole_days_and_hours_become_each_other() {
        let utc = zone("UTC");
        let days = When::Day { first: date(2026, 12, 24), last: date(2026, 12, 26) };
        let day = |d: i8| Slot::day(date(2026, 12, d));
        let range = |a: i8, b: i8| Some(When::Day { first: date(2026, 12, a), last: date(2026, 12, b) });
        assert_eq!(drop_at(&days, Grip::Move, day(25), day(27), &utc), range(26, 28));
        assert_eq!(drop_at(&days, Grip::End, day(26), day(20), &utc), range(24, 24));
        assert_eq!(drop_at(&days, Grip::Start, day(24), day(30), &utc), range(26, 26));
        let hour = drop_at(&days, Grip::Move, day(24), at(25, 640), &utc);
        assert_eq!(hour, Some(timed("2026-12-25T10:30", "2026-12-25T11:30", "UTC")));
        let when = timed("2026-12-24T09:00", "2026-12-24T10:00", "UTC");
        assert_eq!(drop_at(&when, Grip::Move, at(24, 550), day(25), &utc), range(25, 25));
        assert_eq!(
            drop_at(&when, Grip::Move, day(24), day(25), &utc),
            Some(timed("2026-12-25T09:00", "2026-12-25T10:00", "UTC"))
        );
    }

    #[test]
    fn empty_time_is_taken_in_whole_steps() {
        assert_eq!(stretch(607, 655), (600, 660));
        assert_eq!(stretch(655, 607), (600, 660));
        assert_eq!(stretch(600, 602), (600, 615));
        assert_eq!(stretch(1400, 1500), (1395, 1440));
        assert_eq!(stretch(1440, 1440), (1425, 1440));
        assert_eq!(clock(date(2026, 12, 24), 1440), date(2026, 12, 25).at(0, 0, 0, 0));
    }
}
