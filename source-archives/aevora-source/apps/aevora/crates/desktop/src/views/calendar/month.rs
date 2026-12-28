//! A month, week under week. In a narrow window its days have dots, and the
//! chosen day stands under them.

use super::drag::{Load, Slot, is_deadline};
use super::entry::grip;
use super::layout::{Strip, fit, is_bar, lanes, last_day};
use super::list::{Item, day_items, day_line, event_line, quiet, task_line};
use super::period::{Asked, Due, Line, Period};
use super::side::{is_pointed, point_at};
use super::{Calendar, Mode, Quick, Shape, day_id, days_between, pressed_delete, scope};
use crate::kit::{Stepped, Txt, clock_text, drag, focus_ring, menu_scroll, popover, row_ring, stepper, touch};
use crate::parts::{self, Block, named, open_event, toggle_done};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::details::act::task_menu;
use core_model::calendar::{Occurrence, recur};
use core_model::projects::Tint;
use core_model::tasks::Task;
use core_model::time::add_days;
use core_model::{Id, Ref, RefKind};
use eframe::egui;
use egui::{
    CornerRadius, EventFilter, PointerButton, Pos2, Rect, Response, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use jiff::ToSpan;
use jiff::civil::{Date, Weekday};
use std::rc::Rc;

const HEAD: f32 = 28.0;
/// Space for the number of a day.
const NUMBER: f32 = 28.0;
const LINE: f32 = 20.0;
const ROW: f32 = LINE + 3.0;
/// Below this width a day has only its number and dots.
const DOTS: f32 = 700.0;
const SMALL: f32 = 46.0;
/// A week with room for its number and two lines.
const LEAST: f32 = NUMBER + ROW * 2.0 + 4.0;

#[derive(Clone, Copy)]
struct Sheet {
    first: Date,
    weeks: usize,
    month: Date,
    left: f32,
    top: f32,
    column: f32,
    height: f32,
}

impl Sheet {
    fn x(&self, day: usize) -> f32 {
        (self.left + self.column * day as f32).round()
    }

    fn date(&self, week: usize, day: usize) -> Date {
        add_days(self.first, (week * 7 + day) as i64)
    }

    fn cell(&self, week: usize, day: usize) -> Rect {
        let y = (self.top + self.height * week as f32).round();
        Rect::from_min_max(pos2(self.x(day), y), pos2(self.x(day + 1), (y + self.height).round()))
    }

    /// A line over days of a week. It goes to the edge where it goes on.
    fn line(&self, week: usize, from: usize, to: usize, lane: usize, ends: (bool, bool)) -> Rect {
        let y = self.cell(week, 0).min.y + NUMBER + lane as f32 * ROW;
        let left = self.x(from) + if ends.0 { 6.0 } else { 0.0 };
        let right = self.x(to + 1) - if ends.1 { 5.0 } else { 0.0 };
        Rect::from_min_max(pos2(left, y), pos2(right, y + LINE))
    }

    fn small(&self) -> bool {
        self.column * 7.0 < DOTS
    }

    fn slot(&self, at: Pos2) -> Slot {
        let day = ((at.x - self.left) / self.column).floor().clamp(0.0, 6.0) as usize;
        let week = ((at.y - self.top) / self.height).floor().clamp(0.0, self.weeks as f32 - 1.0) as usize;
        Slot::day(self.date(week, day))
    }

    fn is_away(&self, date: Date) -> bool {
        date.month() != self.month.month()
    }
}

/// What stands on one line of a day.
struct Entry<'a> {
    rect: Rect,
    day: Date,
    edges: (bool, bool),
    line: Line,
    period: &'a Period,
    /// The same thing can stand in the month and in the list of its day.
    salt: &'static str,
}

impl Calendar {
    pub fn month(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let asked = self.asked(shell);
        let period = Period::get(&mut self.period, shell, &asked);
        self.weeks(ui, shell, &period);
    }

    fn weeks(&mut self, ui: &mut Ui, shell: &mut Shell, period: &Period) {
        let (first, days) = self.span(shell);
        let ghost = self.ghost();
        let area = ui.max_rect();
        let weeks = days / 7;
        let column = area.width() / 7.0;
        let mut sheet = Sheet {
            first,
            weeks,
            month: self.date,
            left: area.min.x,
            top: area.min.y + HEAD,
            column,
            height: ((area.height() - HEAD) / weeks as f32).max(LEAST),
        };
        weekdays(ui, &sheet, area.min.y);
        let mut view = area.with_min_y(area.min.y + HEAD);
        if sheet.small() {
            sheet.height = SMALL.min((area.height() - HEAD) / weeks as f32);
            view.max.y = view.min.y + sheet.height * weeks as f32;
        }
        let whole = sheet.height * weeks as f32;
        let mut inside = ui.new_child(UiBuilder::new().id_salt("weeks").max_rect(view));
        inside.set_clip_rect(view.intersect(ui.clip_rect()));
        ScrollArea::vertical().id_salt("calendar month").auto_shrink(false).show(&mut inside, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(area.width(), whole), Sense::hover());
            sheet.top = rect.min.y;
            for week in 0..weeks {
                for day in 0..7 {
                    self.cell(ui, shell, &sheet, period, week, day);
                }
                if sheet.small() {
                    dots(ui, shell, &sheet, period, week);
                } else {
                    self.week(ui, shell, &sheet, period, week);
                }
            }
            if let Some(ghost) = ghost.as_ref().filter(|_| !sheet.small()) {
                self.month_ghost(ui, shell, &sheet, period, ghost);
            }
            self.target(ui, &sheet);
        });
        self.place = Some(Box::new(move |at, _| sheet.slot(at)));
        if sheet.small() {
            let room = area.with_min_y(view.max.y);
            self.chosen_day(ui, shell, period, room);
        }
    }

    /// The day under the dots: the chosen one, or today, or the first.
    fn under_dots(&self, shell: &Shell) -> Date {
        let chosen = self.slot.map(|slot| slot.date).filter(|day| self.sees(shell, *day));
        let today = shell.today.first_of_month() == self.date.first_of_month();
        chosen.unwrap_or(if today { shell.today } else { self.date })
    }

    fn chosen_day(&mut self, ui: &mut Ui, shell: &mut Shell, period: &Period, room: Rect) {
        ui.painter().hline(room.x_range(), room.min.y, Stroke::new(1.0, theme().line));
        let day = self.under_dots(shell);
        let mut own = ui.new_child(UiBuilder::new().id_salt("chosen day").max_rect(room.shrink2(vec2(10.0, 0.0))));
        own.set_clip_rect(room.intersect(ui.clip_rect()));
        ScrollArea::vertical().id_salt(("chosen day", day)).auto_shrink(false).show(&mut own, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(6.0);
            if day_line(ui, shell, day, "chosen").clicked() {
                self.open_day(day);
            }
            ui.add_space(4.0);
            let (events, tasks) = on_day(shell, period, day);
            for item in day_items(&events, &tasks) {
                match item {
                    Item::Event(i) => _ = event_line(ui, shell, &events[i], day),
                    Item::Task(i) => task_line(ui, shell, &tasks[i]),
                }
            }
            if events.is_empty() && tasks.is_empty() {
                quiet(ui, "Nothing planned.");
            }
            ui.add_space(12.0);
        });
    }

    /// Where a task goes that is held over the days.
    fn target(&self, ui: &Ui, sheet: &Sheet) {
        let Some(held) = self.held.as_ref().filter(|held| held.task().is_some() && !held.out) else { return };
        let day = (held.to.date - sheet.first).get_days();
        if (0..sheet.weeks as i32 * 7).contains(&day) {
            let day = day as usize;
            drag::paint_place(ui, sheet.cell(day / 7, day % 7).shrink(2.0), 7);
        }
    }

    fn cell(&mut self, ui: &mut Ui, shell: &Shell, sheet: &Sheet, period: &Period, week: usize, day: usize) {
        let t = theme();
        let date = sheet.date(week, day);
        let area = sheet.cell(week, day);
        let response = ui.interact(area, day_id(date), Sense::click_and_drag());
        response.widget_info(|| {
            let count = period.rows[week].iter().filter(|s| (s.from..=s.to).contains(&day)).count();
            let what = match count {
                0 => "nothing planned".to_string(),
                1 => "1 entry".to_string(),
                n => format!("{n} entries"),
            };
            WidgetInfo::labeled(Role::Group, true, format!("{}, {what}", date.strftime("%A %-d %B")))
        });
        if response.gained_focus() && response.focused_via().is_some() {
            self.slot = Some(Slot::day(date));
            response.scroll_to_me(None);
        }
        if response.has_focus() {
            let keep = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, keep));
        }
        let line = Stroke::new(1.0, t.line);
        let small = sheet.small();
        if matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday) {
            ui.painter().rect_filled(area, 0, super::grid::weekend_fill());
        }
        ui.painter().hline(area.x_range(), area.min.y, line);
        if day > 0 && !small {
            ui.painter().vline(area.min.x, area.y_range(), line);
        }
        if response.drag_started_by(PointerButton::Primary) && !small {
            self.slot = None;
            self.grab(ui, Load::Empty, None, None);
        } else if response.double_clicked() && !self.dismissed {
            self.quick = Some(Quick::new(days_between(date, date)));
        } else if response.clicked() && self.quick.is_none() {
            if small || ui.input(|i| i.pointer.any_released()) {
                self.slot = Some(Slot::day(date));
            } else {
                self.quick = Some(Quick::new(days_between(date, date)));
            }
        }
        if small {
            let chosen = date == self.under_dots(shell);
            ui.painter().rect_filled(area.shrink(1.0), 7, if chosen { t.picked } else { touch(&response) });
            focus_ring(ui, &response, area.shrink(2.0), 7);
        } else if self.slot == Some(Slot::day(date)) && self.quick.is_none() {
            let ring = Stroke::new(1.5, t.text);
            ui.painter().rect_stroke(area.shrink(2.0), CornerRadius::same(7), ring, StrokeKind::Inside);
        }
        if !small {
            row_ring(ui, &response, area.shrink(2.0), 7);
        }
        self.number(ui, shell, sheet, date, area);
    }

    /// The number of a day, which opens it.
    fn number(&mut self, ui: &mut Ui, shell: &Shell, sheet: &Sheet, date: Date, area: Rect) {
        let t = theme();
        let today = date == shell.today;
        let named = date.day() == 1 && !today && sheet.column > 60.0;
        let text = if named { date.strftime("%-d %b").to_string() } else { date.day().to_string() };
        let color = match (today, sheet.is_away(date)) {
            (true, _) => t.on_accent,
            (_, true) => t.faint,
            _ => t.text,
        };
        let number = crate::kit::digits(text, 13.0, crate::fonts::REGULAR).line(18.0).color(color);
        let galley = if today { number.semibold() } else { number }.galley(ui, sheet.column);
        let size = vec2((galley.size().x + 8.0).max(22.0), 22.0);
        let left = if sheet.small() { ((area.width() - size.x) / 2.0).floor() } else { 6.0 };
        let rect = Rect::from_min_size(area.min + vec2(left, 4.0), size);
        let response = ui.interact(rect, egui::Id::unique(("calendar day name", date)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, date.strftime("Open %A %-d %B").to_string()));
        if today {
            ui.painter().rect_filled(rect, CornerRadius::same(5), t.accent);
        } else {
            ui.painter().rect_filled(rect, CornerRadius::same(5), touch(&response));
        }
        // Without a box the number stands at the left edge of what is under it.
        let middle = today || sheet.small();
        let x = if middle { rect.center().x - galley.size().x / 2.0 } else { rect.min.x + 4.0 };
        ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, color);
        focus_ring(ui, &response, rect, 5);
        if response.clicked() {
            self.open_day(date);
        }
    }

    fn week(&mut self, ui: &mut Ui, shell: &mut Shell, sheet: &Sheet, period: &Period, week: usize) {
        let strips = &period.rows[week];
        let (shown, left) = fit(strips, 7, rows(sheet));
        for (strip, _) in strips.iter().zip(&shown).filter(|(_, shown)| **shown) {
            let edges = (strip.starts, strip.ends);
            let rect = sheet.line(week, strip.from, strip.to, strip.lane, edges);
            let line = period.lines[strip.item];
            self.entry(ui, shell, Entry { rect, day: sheet.date(week, strip.from), edges, line, period, salt: "" });
        }
        for (day, count) in left.iter().enumerate().filter(|(_, count)| **count > 0) {
            let area = sheet.line(week, day, day, rows(sheet).saturating_sub(1), (true, true));
            let date = sheet.date(week, day);
            let opener = more(ui, area, date, *count);
            popover(&opener, 250.0, |ui| self.whole_day(ui, shell, period, week, day, date));
        }
    }

    /// All of a day that has no room for it.
    fn whole_day(&mut self, ui: &mut Ui, shell: &mut Shell, period: &Period, week: usize, day: usize, date: Date) {
        ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
        if day_line(ui, shell, date, "all").clicked() {
            self.open_day(date);
            ui.close();
        }
        ui.add_space(3.0);
        menu_scroll(ui, 320.0, |ui| {
            for strip in period.rows[week].iter().filter(|s| (s.from..=s.to).contains(&day)) {
                let (_, rect) = ui.allocate_space(vec2(ui.available_width(), LINE + 2.0));
                let line = period.lines[strip.item];
                self.entry(ui, shell, Entry { rect, day: date, edges: (true, true), line, period, salt: "all" });
            }
        });
    }

    fn entry(&mut self, ui: &mut Ui, shell: &mut Shell, entry: Entry) {
        let (period, line) = (entry.period, entry.line);
        // What goes on to another week is cut at the edge, without its bar and
        // its round corners.
        let room = entry.rect;
        let cut = |ends: bool| if ends { 0.0 } else { 9.0 };
        let rect =
            Rect::from_min_max(room.min - vec2(cut(entry.edges.0), 0.0), room.max + vec2(cut(entry.edges.1), 0.0));
        let mut own = ui.new_child(UiBuilder::new().id_salt(("entry", entry.salt)).max_rect(room));
        own.set_clip_rect(room.expand2(vec2(0.0, 3.0)).intersect(ui.clip_rect()));
        match line {
            Line::Event(i) => self.month_event(&mut own, shell, &period.events[i], rect, &entry),
            Line::Task(i) => {
                if let Some(task) = shell.ws.tasks.get(&period.tasks[i].task).cloned() {
                    self.month_task(&mut own, shell, &task, &period.tasks[i], rect, entry.salt);
                }
            }
        }
    }

    fn month_event(&mut self, ui: &mut Ui, shell: &mut Shell, event: &Occurrence, rect: Rect, entry: &Entry) {
        let twelve = shell.config.twelve_hour;
        let bar = is_bar(event);
        let name = named(&event.title);
        let hour = if bar { String::new() } else { clock_text(event.start.time(), twelve) };
        let selected =
            shell.peek.as_ref().is_some_and(|p| p.id == event.event) && shell.peek_day.is_none_or(|d| d == event.key);
        let id = egui::Id::unique(("calendar event", event.event.as_str(), event.key, entry.day, entry.salt));
        let shown = Block::event(name, event.color)
            .under(&hour)
            .past(event.end.timestamp() < shell.now)
            .selected(selected)
            .dragged(self.holds(event))
            .show(ui, id, rect, &super::entry::say(event, twelve));
        let response = shown.response;
        let shape = if bar { Shape::Bar } else { Shape::Dot };
        if response.drag_started_by(PointerButton::Primary) && entry.salt.is_empty() {
            let at = ui.input(|i| i.pointer.press_origin());
            let grip = at.map_or(super::Grip::Move, |at| grip(shape, event, entry.rect, entry.edges, at));
            let found = shell.ws.get(&event.event).and_then(|e| recur::appearance(e, event.key));
            if let Some(found) = found {
                let spot = (grip == super::Grip::Move).then_some((entry.rect, shape));
                let load = Load::Event { shown: Box::new(found), key: event.key, grip };
                self.grab(ui, load, Some(event.clone()), spot);
            }
        } else if response.clicked() {
            open_event(shell, event);
        }
        if pressed_delete(ui, &response) {
            scope::delete(shell, &event.event, Some(event.key));
        }
        super::event_menu(shell, &response, event);
        let wide = Txt::new(name).size(12.0).medium().galley(ui, f32::INFINITY).size().x;
        let cut = wide + 24.0 > rect.width() - if hour.is_empty() { 0.0 } else { 34.0 };
        if self.held.is_none() && self.quick.is_none() && response.hovered() && (cut || !event.location.is_empty()) {
            let hours = parts::hours(event, twelve).replace(" – ", " to ");
            let place = if event.location.is_empty() { String::new() } else { format!("\n{}", event.location) };
            response.on_hover_text(format!("{name}\n{hours}{place}"));
        }
    }

    fn month_task(&mut self, ui: &mut Ui, shell: &mut Shell, task: &Task, due: &Due, rect: Rect, salt: &str) {
        let target = Ref::new(RefKind::Task, task.id.clone());
        let name = named(&task.title);
        let tint = shell.ws.project(task.project.as_ref()).map_or(Tint::Neutral, |p| p.color);
        let last = is_deadline(task, due.date);
        let at = task.at().filter(|_| !last).map(|at| clock_text(at, shell.config.twelve_hour));
        let under = if last { "due".to_string() } else { at.clone().unwrap_or_default() };
        let words = match at {
            Some(at) => format!("{name}, {at}, planned task"),
            None if last => format!("{name}, due"),
            None => name.to_string(),
        };
        let id = egui::Id::unique(("calendar task", task.id.as_str(), due.date, salt));
        let shown = Block::task(name, tint, task.is_done())
            .under(&under)
            .selected(is_pointed(ui.ctx(), &task.id) || shell.peek.as_ref() == Some(&target))
            .dragged(self.holds_task(&task.id))
            .show(ui, id, rect, &words);
        if ui.rect_contains_pointer(rect) {
            point_at(ui.ctx(), &task.id);
        }
        crate::kit::context(&shown.response, 210.0, |ui| task_menu(ui, shell, &task.id));
        if shown.toggled {
            toggle_done(shell, &task.id);
        } else if shown.response.drag_started_by(PointerButton::Primary) {
            self.grab_due(ui, shell, due, rect);
        } else if shown.response.clicked() {
            shell.open(&target);
        }
        if pressed_delete(ui, &shown.response) {
            shell.run(Cmd::Delete(vec![target]));
        }
    }

    fn month_ghost(&mut self, ui: &Ui, shell: &Shell, sheet: &Sheet, period: &Period, ghost: &Occurrence) {
        let bar = is_bar(ghost);
        let dates = (ghost.start.date(), if bar { last_day(ghost) } else { ghost.start.date() });
        for week in 0..sheet.weeks {
            for part in lanes(&[dates], sheet.date(week, 0), 7) {
                let lane = free_lane(&period.rows[week], &part, rows(sheet));
                let edges = (part.starts, part.ends);
                let area = sheet.line(week, part.from, part.to, lane, edges);
                let hour = if bar { String::new() } else { clock_text(ghost.start.time(), shell.config.twelve_hour) };
                parts::drop_block(ui, area, format!("{} {hour}", named(&ghost.title)).trim_end(), "");
                self.beside(area, part.starts);
            }
        }
    }
}

fn free_lane(strips: &[Strip], part: &Strip, rows: usize) -> usize {
    let taken = |lane: usize| strips.iter().any(|s| s.lane == lane && s.from <= part.to && s.to >= part.from);
    (0..rows).find(|lane| !taken(*lane)).unwrap_or(rows.saturating_sub(1))
}

/// Lines that fit under the number of a day.
fn rows(sheet: &Sheet) -> usize {
    ((sheet.height - NUMBER - 2.0) / ROW).floor().max(1.0) as usize
}

fn weekdays(ui: &Ui, sheet: &Sheet, y: f32) {
    let small = sheet.small();
    for day in 0..7 {
        let name = sheet.date(0, day).strftime("%a").to_string();
        let galley = Txt::detail(name).one_line().galley(ui, sheet.column);
        let left = if small { (sheet.column - galley.size().x) / 2.0 } else { 10.0 };
        let at = pos2(sheet.x(day) + left, y + HEAD / 2.0 - galley.size().y / 2.0);
        ui.painter().galley(at, galley, theme().muted);
    }
}

/// "3 more" on a day that has no room for all of its things.
fn more(ui: &mut Ui, area: Rect, date: Date, count: usize) -> Response {
    let words = Txt::detail(format!("{count} more")).even().muted().galley(ui, area.width());
    let area = area.with_max_x((area.min.x + words.size().x + 10.0).min(area.max.x));
    let response = ui.interact(area, egui::Id::unique(("calendar more", date)), Sense::click());
    let label = format!("{count} more on {}", date.strftime("%A %-d %B"));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    ui.painter().rect_filled(area, CornerRadius::same(5), touch(&response));
    ui.painter().galley(pos2(area.min.x + 5.0, area.center().y - words.size().y / 2.0), words, theme().muted);
    focus_ring(ui, &response, area, 5);
    response
}

/// At most three dots under a number say what a day holds.
fn dots(ui: &Ui, shell: &Shell, sheet: &Sheet, period: &Period, week: usize) {
    let t = theme();
    for day in 0..7 {
        let on = period.rows[week].iter().filter(|s| (s.from..=s.to).contains(&day));
        let mut colors: Vec<_> = Vec::new();
        for strip in on {
            let color = match period.lines[strip.item] {
                Line::Event(i) => t.tint(period.events[i].color).solid,
                Line::Task(i) if period.tasks[i].done => continue,
                Line::Task(i) => {
                    let project = shell.ws.tasks.get(&period.tasks[i].task).and_then(|t| t.project.as_ref());
                    shell.ws.project(project).map_or(t.muted, |p| t.tint(p.color).solid)
                }
            };
            if colors.len() < 3 {
                colors.push(color);
            }
        }
        let cell = sheet.cell(week, day);
        let y = cell.min.y + 33.0;
        if y + 3.0 > cell.max.y {
            continue;
        }
        for (i, color) in colors.iter().enumerate() {
            let x = cell.center().x + 7.0 * (i as f32 - (colors.len() as f32 - 1.0) / 2.0);
            ui.painter().circle_filled(pos2(x, y), 2.0, *color);
        }
    }
}

/// Gives tasks another day. One that has an hour keeps it.
pub fn plan_for(shell: &mut Shell, ids: &[Id], date: Date) {
    let tasks = ids.iter().filter_map(|id| shell.ws.tasks.get(id)).filter(|t| t.start != Some(date));
    let items: Vec<_> = tasks
        .map(|task| {
            let mut task = task.clone();
            let at = task.at();
            task.plan(Some(date), at);
            core_model::workspace::Stored::wrap(task)
        })
        .collect();
    if !items.is_empty() && shell.ws.put_all("Plan task", items) {
        shell.offer_undo(format!("Planned for {}", parts::day_in_text(date, shell.today)));
    }
}

fn on_day(shell: &Shell, period: &Period, day: Date) -> (Vec<Occurrence>, Vec<Task>) {
    let events = period.events.iter().filter(|e| e.start.date() <= day && last_day(e) >= day);
    let tasks = period.tasks.iter().filter(|t| t.date == day);
    (events.cloned().collect(), tasks.filter_map(|t| shell.ws.tasks.get(&t.task).cloned()).collect())
}

/// The month of one project, for its page: only what belongs to it.
pub struct MonthOf {
    calendar: Calendar,
    known: Option<(Id, u64, Asked, Rc<Period>)>,
}

impl Default for MonthOf {
    fn default() -> Self {
        let calendar = Calendar { loaded: true, mode: Mode::Month, ..Calendar::default() };
        Self { calendar, known: None }
    }
}

impl MonthOf {
    /// Draws the month with its name and the way to other months.
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, project: &Id) {
        let calendar = &mut self.calendar;
        if calendar.date == Date::ZERO {
            calendar.date = shell.today;
        }
        let area = ui.max_rect();
        calendar.width = area.width();
        calendar.days = area;
        calendar.follow(ui, shell);
        let head = area.with_max_y(area.min.y + 40.0);
        let mut bar =
            ui.new_child(UiBuilder::new().id_salt("name of the month").max_rect(head.shrink2(vec2(14.0, 6.0))));
        let year = calendar.date.strftime(" %Y").to_string();
        let name = Txt::item(calendar.date.strftime("%B").to_string()).semibold().then(Txt::item(year).muted());
        name.paint_in(&bar, bar.max_rect());
        let step = crate::kit::right(&mut bar, |ui| stepper(ui, "Today", ["Month before", "Month after"]));
        match step {
            Some(Stepped::Back) => calendar.go_to(calendar.date.saturating_sub(1.month())),
            Some(Stepped::On) => calendar.go_to(calendar.date.saturating_add(1.month())),
            Some(Stepped::Middle) => calendar.go_to(shell.today),
            None => {}
        }
        let asked = calendar.asked(shell);
        let made = shell.ws.generation();
        let known = self.known.take().filter(|(id, at, for_, _)| id == project && *at == made && *for_ == asked);
        let period = known.map_or_else(|| only(shell, &asked, project), |known| known.3);
        self.known = Some((project.clone(), made, asked, period.clone()));
        let mut under =
            ui.new_child(UiBuilder::new().id_salt("weeks of the project").max_rect(area.with_min_y(head.max.y)));
        calendar.weeks(&mut under, shell, &period);
        calendar.lift(ui, shell);
        if ui.input(|i| !i.pointer.any_down()) {
            calendar.dismissed = false;
        }
        // Another view belongs to the calendar, and a new event to the project.
        if calendar.mode != Mode::Month {
            calendar.mode = Mode::Month;
            shell.open_day = Some(calendar.date);
            shell.run(Cmd::Go(crate::route::Route::Calendar));
        }
        if let Some(quick) = calendar.quick.take() {
            let day = if quick.is_elsewhere() { quick.day() } else { calendar.date };
            shell.run(Cmd::NewEvent(Some(day)));
        }
    }
}

fn only(shell: &Shell, asked: &Asked, project: &Id) -> Rc<Period> {
    let mut whole = None;
    let all = Period::get(&mut whole, shell, asked);
    drop(whole);
    let Ok(mut period) = Rc::try_unwrap(all) else { return Period::get(&mut None, shell, asked) };
    let of_event = |id: &Id| shell.ws.events.get(id).is_some_and(|e| e.project.as_ref() == Some(project));
    let of_task = |id: &Id| shell.ws.tasks.get(id).is_some_and(|t| t.project.as_ref() == Some(project));
    period.events.retain(|e| of_event(&e.event));
    period.tasks.retain(|t| of_task(&t.task));
    period.lines = (0..period.events.len()).map(Line::Event).collect();
    period.lines.extend((0..period.tasks.len()).map(Line::Task));
    let days = |line: &Line| match line {
        Line::Event(i) => {
            let event = &period.events[*i];
            (event.start.date(), if is_bar(event) { last_day(event) } else { event.start.date() })
        }
        Line::Task(i) => (period.tasks[*i].date, period.tasks[*i].date),
    };
    let dates: Vec<(Date, Date)> = period.lines.iter().map(days).collect();
    period.rows = (0..asked.days / 7).map(|week| lanes(&dates, add_days(asked.first, week as i64 * 7), 7)).collect();
    Rc::new(period)
}

#[cfg(test)]
mod tests;
