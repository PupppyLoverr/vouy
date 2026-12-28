//! Everything that is planned, day under day.

use super::layout::last_day;
use super::side::{is_pointed, point_at};
use super::{Calendar, Mode};
use crate::kit::{
    Btn, Row, Txt, above_empty, centered, checkbox_sized, clock_text, context, digits, empty, focus_ring, length_text,
    touch,
};
use crate::parts::{day_in_text, hours_in_words, named, open_event, project_name, toggle_done};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::details::act::task_menu;
use core_model::calendar::{Occurrence, recur};
use core_model::tasks::Task;
use core_model::time::{self, add_days};
use core_model::{Ref, RefKind};
use eframe::egui;
use egui::{CornerRadius, Rect, Response, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// The widest the days get.
const COLUMN: f32 = 680.0;
const HEAD: f32 = 34.0;
/// Between the line under a day and its first row.
const UNDER: f32 = 4.0;
const ROW: f32 = 34.0;
const GAP: f32 = 16.0;
/// Space over the first and under the last day.
const TOP: f32 = 6.0;
const END: f32 = 56.0;
/// How far from the ends of the list more is read.
const AHEAD: f32 = 900.0;
const STEP: i64 = 30;
const YEARS: i64 = 10;
/// Below this width a row has only the hour it begins at.
const NARROW: f32 = 520.0;

/// A line of a day: an event or a task, by its place in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Event(usize),
    Task(usize),
}

/// What is on a day in the order it happens: whole days, then the hours, then
/// tasks without an hour.
pub fn day_items(events: &[Occurrence], tasks: &[Task]) -> Vec<Item> {
    let mut out: Vec<(u8, jiff::civil::Time, Item)> = Vec::new();
    for (i, event) in events.iter().enumerate() {
        let part = if super::layout::is_bar(event) { 0 } else { 1 };
        out.push((part, event.start.time(), Item::Event(i)));
    }
    for (i, task) in tasks.iter().enumerate() {
        out.push(match task.at() {
            Some(at) => (1, at, Item::Task(i)),
            None => (2 + u8::from(task.is_done()), jiff::civil::Time::midnight(), Item::Task(i)),
        });
    }
    out.sort_by_key(|(part, at, _)| (*part, *at));
    out.into_iter().map(|(_, _, item)| item).collect()
}

/// Tasks whose day is from `from` until before `to`.
fn planned(tasks: &[Task], from: Date, to: Date) -> Vec<Task> {
    let mut out: Vec<Task> =
        tasks.iter().filter(|t| t.day().is_some_and(|day| (from..to).contains(&day))).cloned().collect();
    out.sort_by_key(|t| (Reverse(t.priority), t.created));
    out
}

struct Day {
    date: Date,
    top: f32,
    items: Vec<Item>,
}

impl Day {
    fn height(&self) -> f32 {
        HEAD + UNDER + self.items.len().max(1) as f32 * ROW + GAP
    }
}

#[derive(Default)]
pub struct List {
    /// The days that were read, `to` not included.
    range: Option<(Date, Date)>,
    made: Option<(u64, TimeZone, Date, bool)>,
    events: Vec<Occurrence>,
    tasks: Vec<Task>,
    days: Vec<Day>,
    height: f32,
    offset: f32,
    /// A day to show at the top.
    wanted: Option<Date>,
    /// The day that is shown must be before this one.
    before: Option<Date>,
    done: (bool, bool),
}

impl List {
    pub fn go(&mut self, date: Date) {
        (self.wanted, self.before) = (Some(date), None);
    }

    /// Goes to `date`, or to the last day before `limit` when nothing is
    /// planned in between.
    pub fn go_before(&mut self, date: Date, limit: Date) {
        (self.wanted, self.before) = (Some(date), Some(limit));
    }

    fn read(&mut self, shell: &Shell, tasks: bool) {
        let zone = time::local_zone();
        let made = (shell.ws.generation(), zone.clone(), shell.today, tasks);
        if self.made.as_ref() == Some(&made) {
            return;
        }
        let Some((from, to)) = self.range else { return };
        self.events = recur::agenda(shell.ws.events.items(), from, to, &zone);
        self.tasks = if tasks { planned(shell.ws.tasks.items(), from, to) } else { Vec::new() };
        self.made = Some(made);
        self.arrange(shell.today, from, to);
    }

    fn arrange(&mut self, today: Date, from: Date, to: Date) {
        let mut days: BTreeMap<Date, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
        if (from..to).contains(&today) {
            days.entry(today).or_default();
        }
        for (i, event) in self.events.iter().enumerate() {
            let last = last_day(event).min(add_days(to, -1));
            let mut date = event.start.date().max(from);
            while date <= last {
                days.entry(date).or_default().0.push(i);
                date = add_days(date, 1);
            }
        }
        for (i, task) in self.tasks.iter().enumerate() {
            if let Some(day) = task.day() {
                days.entry(day).or_default().1.push(i);
            }
        }
        let mut top = TOP;
        self.days = Vec::with_capacity(days.len());
        for (date, (events, tasks)) in days {
            let of_events: Vec<Occurrence> = events.iter().map(|i| self.events[*i].clone()).collect();
            let of_tasks: Vec<Task> = tasks.iter().map(|i| self.tasks[*i].clone()).collect();
            let items = day_items(&of_events, &of_tasks).into_iter().map(|item| match item {
                Item::Event(i) => Item::Event(events[i]),
                Item::Task(i) => Item::Task(tasks[i]),
            });
            let day = Day { date, top, items: items.collect() };
            top += day.height();
            self.days.push(day);
        }
        self.height = top + END;
    }

    /// Reads further into the past or the future until something new is
    /// found. Gives up after some years.
    fn grow(&mut self, shell: &Shell, tasks: bool, back: bool) {
        let Some((from, to)) = self.range else { return };
        let (first, last) = (shell.today.saturating_sub(YEARS.years()), shell.today.saturating_add(YEARS.years()));
        let zone = time::local_zone();
        let mut step = STEP;
        let (mut from, mut to) = (from, to);
        loop {
            let (a, b) =
                if back { (add_days(from, -step).max(first), from) } else { (to, add_days(to, step).min(last)) };
            if a >= b {
                if back {
                    self.done.0 = true
                } else {
                    self.done.1 = true
                }
                break;
            }
            if back {
                from = a
            } else {
                to = b
            }
            let found = shell.ws.events.items().iter().any(|e| !recur::occurrences(e, a, b, &zone).is_empty())
                || (tasks && !planned(shell.ws.tasks.items(), a, b).is_empty());
            if found {
                break;
            }
            step = (step * 2).min(730);
        }
        self.range = Some((from, to));
        self.made = None;
        self.read(shell, tasks);
    }

    /// The first day on or after `date`, or the last one there is. When that is
    /// not before `limit`, the last day that is.
    fn near(&self, date: Date, limit: Option<Date>) -> Option<&Day> {
        let day = self.days.iter().find(|d| d.date >= date).or(self.days.last())?;
        let earlier = limit.filter(|limit| day.date >= *limit);
        earlier.and_then(|limit| self.days.iter().rfind(|d| d.date < limit)).or(Some(day))
    }

    fn starts_before(&self, limit: Date) -> bool {
        self.days.first().is_some_and(|d| d.date < limit)
    }
}

impl Calendar {
    pub fn agenda(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let tasks = self.tasks;
        let mut list = std::mem::take(&mut self.list);
        let mut jump = None;
        if let Some(date) = list.wanted.take() {
            let limit = list.before.take();
            if !list.range.is_some_and(|(from, to)| (from..to).contains(&date)) {
                let from = add_days(date, -STEP);
                list = List { range: Some((from, add_days(date, STEP * 2))), ..List::default() };
            }
            list.read(shell, tasks);
            for back in [false, true] {
                while list.height < ui.max_rect().height() * 2.0 && !(if back { list.done.0 } else { list.done.1 }) {
                    list.grow(shell, tasks, back);
                }
            }
            while limit.is_some_and(|limit| !list.starts_before(limit)) && !list.done.0 {
                list.grow(shell, tasks, true);
            }
            jump = list.near(date, limit).map(|day| (day.top - TOP).max(0.0));
        }
        list.read(shell, tasks);
        if list.done == (true, true) && list.days.len() == 1 && list.events.is_empty() && list.tasks.is_empty() {
            self.list = list;
            return self.nothing(ui, shell);
        }
        let end = list.offset + ui.max_rect().height();
        if !list.done.1 && end + AHEAD > list.height {
            list.grow(shell, tasks, false);
        }
        if !list.done.0 && jump.unwrap_or(list.offset) < AHEAD {
            let anchor = list.days.first().map(|d| (d.date, d.top));
            list.grow(shell, tasks, true);
            let top = anchor.and_then(|(date, top)| Some(list.days.iter().find(|d| d.date == date)?.top - top));
            jump = Some(jump.unwrap_or(list.offset) + top.unwrap_or(0.0));
        }
        let mut scroll = ScrollArea::vertical().id_salt("calendar list").auto_shrink(false);
        if let Some(offset) = jump {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        let output = scroll.show_viewport(ui, |ui, view| {
            ui.set_height(list.height);
            self.days(ui, shell, &list, view);
        });
        list.offset = output.state.clamped_offset().y;
        if jump.is_none()
            && let Some(day) = list.days.iter().find(|d| d.top + d.height() > list.offset + 30.0)
            && self.date != day.date
        {
            self.date = day.date;
        }
        self.list = list;
    }

    fn days(&mut self, ui: &mut Ui, shell: &mut Shell, list: &List, view: Rect) {
        let area = ui.max_rect();
        let (side, width) = centered(area.width(), COLUMN);
        let left = area.min.x + side;
        let place = |y: f32, height: f32| Rect::from_min_size(pos2(left, area.min.y + y), vec2(width, height));
        let first = list.days.partition_point(|d| d.top + d.height() < view.min.y);
        for day in list.days[first..].iter().take_while(|d| d.top <= view.max.y) {
            let mut own =
                ui.new_child(UiBuilder::new().id_salt(("day", day.date)).max_rect(place(day.top, day.height())));
            own.spacing_mut().item_spacing = egui::Vec2::ZERO;
            if day_line(&mut own, shell, day.date, "agenda").clicked() {
                self.date = day.date;
                self.set_mode(Mode::Day);
            }
            own.add_space(UNDER);
            if day.items.is_empty() {
                quiet(&mut own, "Nothing planned.");
            }
            for item in &day.items {
                if !own.is_rect_visible(Rect::from_min_size(own.cursor().min, vec2(width, ROW))) {
                    own.add_space(ROW);
                    continue;
                }
                match item {
                    Item::Event(i) => _ = event_line(&mut own, shell, &list.events[*i], day.date),
                    Item::Task(i) => task_line(&mut own, shell, &list.tasks[*i]),
                }
            }
        }
        if list.done.1 && view.max.y > list.height - END {
            let mut own =
                ui.new_child(UiBuilder::new().id_salt("the end").max_rect(place(list.height - END + 4.0, ROW)));
            quiet(&mut own, "Nothing later.");
        }
    }

    fn nothing(&mut self, ui: &mut Ui, shell: &Shell) {
        above_empty(ui);
        let text = "Events and tasks with a date are listed here, day by day.";
        if empty(ui, "calendar", "Nothing planned yet", text, Some(("plus", "Add an event"))) {
            self.new_here(shell);
        }
    }
}

const PAD: f32 = 10.0;

/// A quiet sentence in the place of a row.
pub fn quiet(ui: &mut Ui, text: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    Txt::new(text).muted().paint_in(ui, rect.with_min_x(rect.min.x + PAD));
}

/// The name of a day over its rows, with a line under it. A click is meant to
/// open the day.
pub fn day_line(ui: &mut Ui, shell: &Shell, date: Date, salt: &str) -> Response {
    let t = theme();
    let (_, area) = ui.allocate_space(vec2(ui.available_width(), HEAD));
    let today = date == shell.today;
    let near = time::friendly_date(date, shell.today);
    let year = if date.year() == shell.today.year() { "" } else { " %Y" };
    let (name, rest) = match near.as_str() {
        "Today" => (near, date.strftime("%A").to_string()),
        "Tomorrow" | "Yesterday" => (near, date.strftime(&format!("%A %-d %B{year}")).to_string()),
        _ => (date.strftime("%A").to_string(), date.strftime(&format!("%-d %B{year}")).to_string()),
    };
    let color = if date < shell.today { t.muted } else { t.text };
    let name = Txt::new(name).semibold().color(color).one_line().galley(ui, area.width() * 0.6);
    let rest = Txt::new(rest).muted().one_line().galley(ui, area.width() * 0.6);
    let mut x = area.min.x + PAD;
    let y = area.center().y;
    let number = digits(date.day().to_string(), 13.0, crate::fonts::SEMIBOLD).line(18.0).color(t.on_accent);
    let number = number.galley(ui, 40.0);
    let sun = Rect::from_center_size(pos2(x + 12.0, y), vec2(24.0, 22.0));
    if today {
        x += 31.0;
    }
    let end = x + name.size().x + 7.0;
    let words = Rect::from_min_max(pos2(area.min.x + 4.0, y - 14.0), pos2(end + rest.size().x + 6.0, y + 14.0));
    let response = ui.interact(words, egui::Id::unique(("calendar day name", date, salt)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, date.strftime("Open %A %-d %B").to_string()));
    ui.painter().rect_filled(words, CornerRadius::same(7), touch(&response));
    if today {
        ui.painter().rect_filled(sun, CornerRadius::same(5), t.accent);
        ui.painter().galley(sun.center() - number.size() / 2.0, number, t.on_accent);
    }
    ui.painter().galley(pos2(x, y - name.size().y / 2.0), name, color);
    ui.painter().galley(pos2(end, y - rest.size().y / 2.0), rest, t.muted);
    ui.painter().hline(area.x_range(), area.max.y - 0.5, Stroke::new(1.0, t.line));
    focus_ring(ui, &response, words, 7);
    response
}

/// Where the names begin in a row, after the hours.
fn hours_width(ui: &Ui, shell: &Shell) -> f32 {
    match (ui.available_width() < NARROW, shell.config.twelve_hour) {
        (true, false) => 78.0,
        (true, true) => 94.0,
        (false, false) => 127.0,
        (false, true) => 154.0,
    }
}

/// The first address of a page in the place or in the text of an event.
pub fn link_of(shell: &Shell, event: &Occurrence) -> Option<String> {
    let kept = shell.ws.get::<core_model::calendar::Event>(&event.event)?;
    let shown = recur::appearance(kept, event.key)?;
    [&shown.location, &shown.description].into_iter().find_map(|text| first_link(text))
}

fn first_link(text: &str) -> Option<String> {
    let at = text.find("https://")?;
    let link = text[at..].split(|c: char| c.is_whitespace() || "<>\"".contains(c)).next()?;
    let link = link.trim_end_matches(['.', ',', ';', ')', ']', '!', '?']);
    (link.len() > "https://".len()).then(|| link.to_string())
}

fn host_of(link: &str) -> &str {
    let rest = link.trim_start_matches("https://");
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// An event with its hours in front.
pub fn event_line(ui: &mut Ui, shell: &mut Shell, event: &Occurrence, day: Date) -> Response {
    let t = theme();
    let past = event.end.timestamp() < shell.now;
    let running = !event.all_day && event.start.timestamp() <= shell.now && !past;
    let id = ("event", event.event.as_str(), event.key.to_string(), day.to_string());
    let selected = shell.peek.as_ref().is_some_and(|p| p.id == event.event) && shell.peek_day == Some(event.key);
    let side = hours_width(ui, shell);
    let narrow = ui.available_width() < NARROW;
    let twelve = shell.config.twelve_hour;
    let last = last_day(event);
    let goes_on = last > event.start.date();
    let when = match () {
        _ if event.all_day => "All day".to_string(),
        _ if narrow && goes_on && day == last => format!("to {}", clock_text(event.end.time(), twelve)),
        _ if narrow && goes_on && day > event.start.date() => "All day".to_string(),
        _ if !narrow => hours_in_words(event, day, twelve),
        _ => clock_text(event.start.time(), twelve),
    };
    let link = if past { None } else { link_of(shell, event) };
    if running && !selected {
        let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW));
        ui.painter().rect_filled(rect, CornerRadius::same(7), t.picked);
    }
    let name = named(&event.title);
    let mut spoken = format!("{name}, {}", hours_in_words(event, day, twelve));
    if !event.location.is_empty() {
        spoken.push_str(&format!(", {}", event.location));
    }
    let mut opened = false;
    let response = Row::new(id, &spoken).height(ROW).selected(selected).show(ui, |ui, _| {
        let room = ui.max_rect();
        let y = room.center().y;
        let color = t.tint(event.color).solid;
        let bar = Rect::from_center_size(pos2(room.min.x + 1.5, y), vec2(3.0, 16.0));
        ui.painter().rect_filled(bar, 1.5, if past { color.gamma_multiply(0.5) } else { color });
        let hours = Rect::from_min_max(pos2(room.min.x + 13.0, room.min.y), pos2(room.min.x + side - 6.0, room.max.y));
        Txt::new(when).even().muted().one_line().paint_in(ui, hours);
        let mut end = room.max.x;
        if let Some(link) = &link {
            let button = Btn::secondary("Open link").icon("external").small();
            let wide = button.width(ui);
            let place = Rect::from_center_size(pos2(end - wide / 2.0, y), vec2(wide, 26.0));
            let mut own = ui.new_child(UiBuilder::new().id_salt("link").max_rect(place));
            opened = button.show(&mut own).on_hover_text(host_of(link)).clicked();
            end -= wide + 12.0;
        }
        let left = room.min.x + side;
        let title = Txt::new(name).medium().one_line();
        let title = if past { Txt::new(name).faint().one_line() } else { title };
        let title = title.galley(ui, (end - left).max(1.0));
        let mut x = left + title.size().x + 10.0;
        ui.painter().galley(pos2(left, y - title.size().y / 2.0), title, if past { t.faint } else { t.text });
        if running {
            let now = Txt::detail("Now").medium().color(t.text).galley(ui, 60.0);
            if x + now.size().x < end {
                ui.painter().galley(pos2(x, y - now.size().y / 2.0), now.clone(), t.text);
                x += now.size().x + 10.0;
            }
        }
        let place = if link.as_ref().is_some_and(|link| event.location.contains(link.as_str())) {
            ""
        } else {
            event.location.as_str()
        };
        let until = if event.all_day && goes_on && day < last {
            format!("until {}", day_in_text(last, shell.today))
        } else {
            String::new()
        };
        for more in [until.as_str(), place] {
            if !more.is_empty() && end - x > 40.0 {
                let room = Rect::from_min_max(pos2(x, room.min.y), pos2(end, room.max.y));
                x += Txt::detail(more).muted().one_line().paint_in(ui, room) + 10.0;
            }
        }
    });
    if opened && let Some(link) = link {
        open_page(shell, &link);
    } else if response.clicked() {
        open_event(shell, event);
    }
    super::event_menu(shell, &response, event);
    if super::pressed_delete(ui, &response) {
        super::scope::delete(shell, &event.event, Some(event.key));
    }
    response
}

/// Opens a page in the browser of the system.
pub fn open_page(shell: &mut Shell, link: &str) {
    // A test has no browser.
    if cfg!(test) {
        return shell.toasts.info(format!("Opened {link}"));
    }
    if open::that_detached(link).is_err() {
        shell.toasts.error("Could not open the browser");
    }
}

/// A task among the events of its day, with its hour in front.
pub fn task_line(ui: &mut Ui, shell: &mut Shell, task: &Task) {
    let t = theme();
    let target = Ref::new(RefKind::Task, task.id.clone());
    let selected = shell.peek.as_ref() == Some(&target);
    let name = named(&task.title);
    let side = hours_width(ui, shell);
    let narrow = ui.available_width() < NARROW;
    let mut ticked = false;
    let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW));
    if ui.rect_contains_pointer(rect) {
        point_at(ui.ctx(), &task.id);
    } else if is_pointed(ui.ctx(), &task.id) {
        ui.painter().rect_filled(rect, CornerRadius::same(7), t.hover);
    }
    let spoken = format!("{name}, {}", crate::parts::task_facts(shell, task));
    let project = shell.ws.project(task.project.as_ref()).map(|p| (named(&p.name).to_string(), t.tint(p.color).solid));
    let hour = task.at().map(|at| clock_text(at, shell.config.twelve_hour));
    let id = ("agenda task", task.id.as_str());
    let response = Row::new(id, &spoken).height(ROW).selected(selected).show(ui, |ui, _| {
        let room = ui.max_rect();
        let y = room.center().y;
        if let Some(hour) = hour {
            let hours = room.with_min_x(room.min.x + 13.0).with_max_x(room.min.x + side - 6.0);
            Txt::new(hour).even().muted().one_line().paint_in(ui, hours);
        }
        let left = room.min.x + side;
        let mark = Rect::from_center_size(pos2(left + 8.5, y), vec2(22.0, 22.0));
        let mut own = ui.new_child(UiBuilder::new().id_salt("mark").max_rect(mark));
        ticked = checkbox_sized(&mut own, task.is_done(), &format!("Done: {name}"), t.muted, 17.0).clicked();
        let mut end = room.max.x;
        if let Some(minutes) = task.minutes() {
            let words = digits(length_text(minutes), 12.0, crate::fonts::REGULAR).muted().galley(ui, 80.0);
            ui.painter().galley(pos2(end - words.size().x, y - words.size().y / 2.0), words.clone(), t.muted);
            end -= words.size().x + 12.0;
        }
        if let Some((project, color)) = project {
            if narrow {
                let dot = Rect::from_center_size(pos2(end - 4.0, y), vec2(8.0, 8.0));
                ui.painter().rect_filled(dot, CornerRadius::same(3), color);
                end -= 18.0;
            } else {
                let place = Rect::from_min_max(
                    pos2(room.max.x - 162.0, room.min.y),
                    pos2(end.min(room.max.x - 52.0), room.max.y),
                );
                project_name(ui, place, &project, color);
                end = place.min.x - 12.0;
            }
        }
        let title = Txt::new(name).one_line().strike(task.is_done());
        let title = if task.is_done() || task.title.trim().is_empty() { title.faint() } else { title };
        title.paint_in(ui, Rect::from_min_max(pos2(left + 27.0, room.min.y), pos2(end, room.max.y)));
    });
    if ticked {
        toggle_done(shell, &task.id);
    } else if response.clicked() {
        shell.open(&target);
    }
    context(&response, 210.0, |ui| task_menu(ui, shell, &task.id));
    if super::pressed_delete(ui, &response) {
        shell.run(Cmd::Delete(vec![target]));
    }
}

#[cfg(test)]
mod tests;
