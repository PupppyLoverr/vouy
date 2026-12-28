//! The calendar: hours of a day or week, a month, and a list of what is ahead.

mod bar;
#[cfg(test)]
mod cases;
mod day_panel;
mod drag;
pub mod entry;
mod grid;
mod layout;
mod list;
mod month;
mod period;
mod quick;
mod side;
#[cfg(test)]
mod stage;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use cases::cases;
pub use day_panel::DayPanel;
pub use month::MonthOf;
pub use side::Side;

use super::View;
use super::event_details::{self, scope};
use crate::parts;
use crate::shell::Shell;
use core_model::RefKind;
use core_model::calendar::{Event, When, recur};
use core_model::projects::Tint;
use core_model::tasks::Task;
use core_model::time::{self, add_days, week_start};
use drag::{Grip, Held, Place, STEP, Slot, days_between};
use eframe::egui;
use egui::{Key, Modifiers, Rect, Ui, UiBuilder};
use entry::{On, Shape, Spot, event_menu, pressed_delete};
use jiff::ToSpan;
use jiff::civil::{Date, Weekday};
use period::{Due, Period};
use quick::Quick;
use serde_json::json;
use std::collections::HashSet;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Day,
    #[default]
    Week,
    Month,
    Agenda,
}

impl Mode {
    const ALL: [(Mode, &'static str); 4] =
        [(Mode::Day, "Day"), (Mode::Week, "Week"), (Mode::Month, "Month"), (Mode::Agenda, "Agenda")];

    fn name(self) -> &'static str {
        Self::ALL.iter().find(|(mode, _)| *mode == self).map_or("Week", |(_, name)| name)
    }
}

/// Below this width a week shows three days.
const NARROW: f32 = 600.0;

/// What the hours should show next.
#[derive(Clone, Copy, PartialEq)]
enum Goal {
    /// The working day, or now.
    Start,
    Now,
    Minute(i32),
}

pub struct Calendar {
    loaded: bool,
    mode: Mode,
    date: Date,
    tasks: bool,
    /// Where the keyboard is.
    slot: Option<Slot>,
    width: f32,
    period: Option<Rc<Period>>,
    place: Option<Place>,
    /// The part of the page with the days.
    days: Rect,
    held: Option<Held>,
    quick: Option<Quick>,
    /// The press that closed the small form must not open the next one.
    dismissed: bool,
    goal: Option<Goal>,
    /// Shows all lines over the hours.
    unfolded: bool,
    weekend: bool,
    /// How high an hour is, how far the hours are scrolled, and how much
    /// closer they should come.
    hour: f32,
    offset: f32,
    again: Option<f32>,
    closer: f32,
    /// What the line of now goes over, with where the words end there.
    crossed: Vec<(Rect, f32)>,
    /// What has the keyboard, as it was last drawn.
    on: Option<On>,
    /// The event whose form was open last. The keys work on it.
    chosen: Option<On>,
    /// The frame it was last drawn in.
    frame: u64,
    list: list::List,
    dots: Option<(Date, u64, HashSet<Date>)>,
}

impl Default for Calendar {
    fn default() -> Self {
        Self {
            loaded: false,
            mode: Mode::Week,
            date: Date::ZERO,
            tasks: true,
            slot: None,
            width: 1000.0,
            period: None,
            place: None,
            days: Rect::EVERYTHING,
            held: None,
            quick: None,
            dismissed: false,
            goal: Some(Goal::Start),
            unfolded: false,
            weekend: true,
            hour: grid::HOUR,
            offset: 0.0,
            again: None,
            closer: 1.0,
            crossed: Vec::new(),
            on: None,
            chosen: None,
            frame: 0,
            list: list::List::default(),
            dots: None,
        }
    }
}

impl View for Calendar {
    fn bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        self.load(shell);
        if let Some(day) = shell.open_day.take() {
            self.open_day(day);
        }
        if let Some(day) = shell.seek_day.take() {
            self.go_to(day);
        }
        self.width = ui.clip_rect().width();
        self.tools(ui, shell);
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        self.load(shell);
        // Each visit begins at the same hour.
        let frame = ui.ctx().cumulative_frame_nr();
        if std::mem::replace(&mut self.frame, frame) + 1 < frame {
            self.goal = self.goal.or(Some(Goal::Start));
        }
        self.width = ui.max_rect().width();
        self.follow(ui, shell);
        self.keys(ui, shell);
        self.on = None;
        self.days = ui.max_rect();
        let mut days = ui.new_child(UiBuilder::new().id_salt("days").max_rect(self.days));
        days.set_clip_rect(self.days.intersect(ui.clip_rect()));
        match self.mode {
            Mode::Day | Mode::Week => self.hours(&mut days, shell),
            Mode::Month => self.month(&mut days, shell),
            Mode::Agenda => self.agenda(&mut days, shell),
        }
        self.lift(ui, shell);
        self.quick(&mut days, shell);
        if ui.input(|i| !i.pointer.any_down()) {
            self.dismissed = false;
        }
        self.remember(shell);
    }

    fn leave(&mut self, shell: &mut Shell) {
        (self.held, self.chosen) = (None, None);
        if let Some(quick) = self.quick.take() {
            quick.keep(shell);
        }
    }
}

// What is shown

impl Calendar {
    fn load(&mut self, shell: &Shell) {
        if std::mem::replace(&mut self.loaded, true) {
            return;
        }
        self.date = shell.today;
        let Some(saved) = shell.ws.state("calendar") else { return };
        let text = |key: &str| saved.get(key).and_then(|v| v.as_str());
        let day = |key: &str| text(key).and_then(|v| v.parse::<Date>().ok());
        let mode = Mode::ALL.iter().find(|(_, name)| text("view") == Some(name));
        self.mode = mode.map_or(Mode::Week, |(mode, _)| *mode);
        self.tasks = saved.get("tasks").and_then(|v| v.as_bool()).unwrap_or(true);
        // A date that was looked at on another day means little today.
        self.date = day("date").filter(|_| day("on") == Some(shell.today)).unwrap_or(shell.today);
        self.weekend = saved.get("weekend").and_then(|v| v.as_bool()).unwrap_or(true);
        self.hour = saved.get("hour").and_then(|v| v.as_f64()).map_or(grid::HOUR, |v| v.clamp(24.0, 96.0) as f32);
        self.list.go(self.date);
    }

    fn remember(&self, shell: &mut Shell) {
        let mut state = json!({
            "view": self.mode.name(),
            "date": self.date.to_string(),
            "on": shell.today.to_string(),
            "tasks": self.tasks,
        });
        if !self.weekend {
            state["weekend"] = json!(false);
        }
        if (self.hour - grid::HOUR).abs() > 0.5 {
            state["hour"] = json!(self.hour.round());
        }
        shell.ws.set_state("calendar", state);
    }

    /// The first day in view and how many there are.
    fn span(&self, shell: &Shell) -> (Date, usize) {
        let first_weekday = shell.config.first_weekday();
        match self.mode {
            Mode::Day => (self.date, 1),
            Mode::Week if self.width < NARROW => (self.date, 3),
            Mode::Week if !self.weekend => (week_start(self.date, Weekday::Monday), 5),
            Mode::Week => (week_start(self.date, first_weekday), 7),
            Mode::Month | Mode::Agenda => {
                let first = week_start(self.date.first_of_month(), first_weekday);
                let lead = i64::from(self.date.first_of_month().weekday().since(first_weekday));
                let days = lead as usize + self.date.days_in_month() as usize;
                (first, days.div_ceil(7).max(5) * 7)
            }
        }
    }

    /// What there is to know about the days in view.
    fn asked(&self, shell: &Shell) -> period::Asked {
        let (first, days) = self.span(shell);
        period::Asked { first, days, month: self.mode == Mode::Month, tasks: self.tasks }
    }

    fn sees(&self, shell: &Shell, date: Date) -> bool {
        let (first, days) = self.span(shell);
        (first..add_days(first, days as i64)).contains(&date)
    }

    fn set_mode(&mut self, mode: Mode) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        self.held = None;
        self.end_quick();
        self.place = None;
        self.list.go(self.date);
    }

    fn go_to(&mut self, date: Date) {
        self.date = date;
        self.chosen = None;
        self.end_quick();
        self.slot = self.slot.map(|slot| Slot { date, ..slot });
        self.list.go(date);
    }

    fn open_day(&mut self, date: Date) {
        self.go_to(date);
        self.set_mode(Mode::Day);
    }

    fn go_today(&mut self, shell: &Shell) {
        self.go_to(shell.today);
        self.goal = Some(Goal::Now);
    }

    /// One screen on or back.
    fn turn(&mut self, shell: &Shell, by: i64) {
        let days = by * if self.mode == Mode::Week && self.width >= NARROW { 7 } else { self.span(shell).1 as i64 };
        let on = |date: Date| match self.mode {
            Mode::Day | Mode::Week => add_days(date, days),
            Mode::Month => date.saturating_add(by.months()),
            Mode::Agenda => date.first_of_month().saturating_add(by.months()),
        };
        let (from, date) = (self.date, on(self.date));
        let slot = self.slot.map(|slot| Slot { date: on(slot.date), ..slot });
        self.go_to(date);
        self.slot = slot;
        if by < 0 {
            self.list.go_before(date, from);
        }
    }
}

// The keyboard

impl Calendar {
    fn keys(&mut self, ui: &Ui, shell: &mut Shell) {
        let ctx = ui.ctx();
        let layer = ui.layer_id();
        // Enter in the title of an event has taken the keyboard from it already.
        let busy = shell.busy || self.quick.is_some() || ctx.text_edit_focused() || egui::Popup::is_any_open(ctx);
        if busy || !ctx.memory(|m| m.allows_interaction(layer)) {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let pressed: Vec<(Key, Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        let on_day = self.slot.is_some_and(|s| focused == Some(day_id(s.date)));
        // What has the keyboard, or else what was chosen or is open.
        let open = shell.peek.as_ref().filter(|p| p.kind == RefKind::Event).map(|p| p.id.clone());
        let open = open.and_then(|id| Some(On::Event(id, shell.peek_day?)));
        let on = self.on.clone().or(self.chosen.clone()).or(open);
        for (key, modifiers) in pressed {
            let plain = modifiers.is_none();
            let step = plain && on_day || modifiers == Modifiers::SHIFT;
            let tint = DIGITS.iter().position(|k| *k == key).and_then(|n| Tint::ALL.get(n)).filter(|_| plain);
            match key {
                Key::ArrowUp | Key::ArrowDown if modifiers.alt && on.is_some() => {
                    let by = if key == Key::ArrowUp { -STEP } else { STEP };
                    self.nudge(shell, on.as_ref(), by, modifiers.shift);
                }
                Key::D if modifiers.command => {
                    if let Some(On::Event(id, day)) = &on {
                        event_details::duplicate(shell, id, *day);
                    }
                }
                Key::Plus | Key::Equals if plain || modifiers == Modifiers::SHIFT => self.closer = 1.25,
                Key::Minus if plain => self.closer = 0.8,
                Key::ArrowLeft if step => self.step(ui, shell, -1, 0),
                Key::ArrowRight if step => self.step(ui, shell, 1, 0),
                Key::ArrowUp if step => self.step(ui, shell, 0, -1),
                Key::ArrowDown if step => self.step(ui, shell, 0, 1),
                _ if !plain => {}
                Key::T => self.go_today(shell),
                // There it is for the chosen task.
                Key::D if side::has_chosen(ui.ctx()) => {}
                Key::D => self.set_mode(Mode::Day),
                Key::W => self.set_mode(Mode::Week),
                Key::M => self.set_mode(Mode::Month),
                Key::A => self.set_mode(Mode::Agenda),
                Key::E => self.new_here(shell),
                Key::N => {
                    self.new_here(shell);
                    self.quick = self.quick.take().map(Quick::into_task);
                }
                Key::ArrowLeft if focused.is_none() => self.turn(shell, -1),
                Key::ArrowRight if focused.is_none() => self.turn(shell, 1),
                Key::Enter if focused.is_none() && self.slot.is_some() => self.new_here(shell),
                Key::Escape => self.chosen = None,
                Key::Delete if focused.is_none() => match self.chosen.take() {
                    Some(On::Event(id, day)) => scope::delete(shell, &id, Some(day)),
                    _ => self.delete_open(shell),
                },
                _ => {
                    if let (Some(tint), Some(On::Event(id, _))) = (tint, &on) {
                        entry::recolor(shell, id, *tint);
                    }
                }
            }
        }
    }

    /// Moves what is chosen by some minutes, or changes its length.
    fn nudge(&mut self, shell: &mut Shell, on: Option<&On>, by: i32, length: bool) {
        let grip = if length { Grip::End } else { Grip::Move };
        match on {
            Some(On::Event(id, key)) => {
                let Some(shown) = shell.ws.get::<Event>(id).and_then(|e| recur::appearance(e, *key)) else { return };
                let slot = Slot::at(shown.when.first_date(), layout::DAY / 2);
                let to = Slot::at(slot.date, layout::DAY / 2 + by);
                let when = drag::drop_by(&shown.when, grip, slot, to, 1, &shown.when.zone());
                if let Some(when) = when.filter(|when| *when != shown.when) {
                    let text = format!("Changed \"{}\"", parts::named(&shown.title));
                    scope::change(shell, id, *key, Event { when, ..shown }, text);
                }
            }
            Some(On::Task(id)) => {
                shell.ws.change::<Task>("Plan task", id, |task| {
                    let Some((day, at)) = task.start.zip(task.at()) else { return };
                    if length {
                        let now = task.minutes().unwrap_or(period::USUAL) as i32;
                        task.set_minutes(Some((now + by).max(STEP) as u32));
                    } else {
                        let at = drag::clock(day, layout::minute_of(day.to_datetime(at)) + by);
                        task.plan(Some(at.date()), Some(at.time()));
                    }
                });
            }
            None => {}
        }
    }

    /// Moves the chosen place by a day, or by half an hour. In a month a step
    /// down is a week.
    fn step(&mut self, ui: &Ui, shell: &Shell, right: i64, down: i64) {
        if self.mode == Mode::Agenda {
            return;
        }
        let on_day = self.slot.is_some_and(|s| ui.memory(|m| m.has_focus(day_id(s.date))));
        let hours = self.mode != Mode::Month;
        let start = i32::from(shell.config.day_starts) * 60;
        let old = self.slot.filter(|s| self.sees(shell, s.date) && s.minute.is_some() == hours);
        let slot = match old {
            None => {
                let date = if self.sees(shell, shell.today) { shell.today } else { self.date };
                Slot { date, minute: hours.then_some(start) }
            }
            Some(Slot { date, minute: Some(minute) }) => {
                Slot::at(add_days(date, right), (minute + down as i32 * 30).clamp(0, layout::DAY - 30))
            }
            Some(Slot { date, minute: None }) => Slot::day(add_days(date, right + down * 7)),
        };
        self.choose(shell, slot);
        if on_day {
            ui.memory_mut(|m| m.request_focus(day_id(slot.date)));
        }
    }

    fn choose(&mut self, shell: &Shell, slot: Slot) {
        self.slot = Some(slot);
        if !self.sees(shell, slot.date) || (self.mode == Mode::Month && slot.date.month() != self.date.month()) {
            self.date = slot.date;
        }
        self.goal = slot.minute.map(Goal::Minute);
    }

    /// Opens the small form at the chosen place, or at the next full hour.
    fn new_here(&mut self, shell: &Shell) {
        if self.quick.is_some() {
            return;
        }
        let date = self.slot.map(|s| s.date).filter(|d| self.sees(shell, *d));
        let when = match (self.mode, self.slot.filter(|s| Some(s.date) == date)) {
            (Mode::Month, slot) => {
                let date = slot.map_or(if self.sees(shell, shell.today) { shell.today } else { self.date }, |s| s.date);
                parts::new_event(shell, Some(date)).when
            }
            (_, Some(Slot { date, minute: Some(minute) })) => hour_at(date, minute),
            _ if self.sees(shell, shell.today) || self.mode == Mode::Agenda => parts::new_event(shell, None).when,
            _ => parts::new_event(shell, Some(self.span(shell).0)).when,
        };
        if self.mode != Mode::Agenda && !self.sees(shell, when.first_date()) {
            self.date = when.first_date();
        }
        if let When::Time { start, .. } = &when {
            self.goal = Some(Goal::Minute(layout::minute_of(*start)));
        }
        self.quick = Some(Quick::new(when));
    }

    fn delete_open(&mut self, shell: &mut Shell) {
        if let Some(open) = shell.peek.clone().filter(|p| p.kind == RefKind::Event) {
            scope::delete(shell, &open.id, shell.peek_day);
        }
    }
}

/// They pick a color.
const DIGITS: [Key; 9] =
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];

fn hour_at(date: Date, minute: i32) -> When {
    let zone = time::zone_name(&time::local_zone());
    When::Time { start: drag::clock(date, minute), end: drag::clock(date, minute + 60), zone }
}

fn day_id(date: Date) -> egui::Id {
    egui::Id::unique(("calendar day", date))
}
