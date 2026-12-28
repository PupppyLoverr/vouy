//! One day as hours, beside another view. Tasks can be dropped on it.

use super::drag::{Grip, STEP, Slot, clock, drop_at, stretch};
use super::layout::{DAY, is_bar, minute_of, pieces};
use super::side::{is_pointed, point_at};
use super::{Quick, pressed_delete, scope};
use crate::kit::{IconBtn, Txt, clock_text, context, digits, drag, length_text, right};
use crate::parts::{self, Block, drop_block, hours, named, now_line, open_event, toggle_done};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::details::act::task_menu;
use core_model::calendar::{Occurrence, When, recur};
use core_model::projects::Tint;
use core_model::tasks::Task;
use core_model::time;
use core_model::{Id, Ref, RefKind};
use eframe::egui;
use egui::{Key, PointerButton, Pos2, Rect, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::json;

const HEAD: f32 = 44.0;
/// The hours stand here, and the line of now begins.
const GUTTER: f32 = 54.0;
/// How high an hour can be. The second is the usual one.
const HOURS: [f32; 5] = [36.0, 48.0, 64.0, 92.0, 128.0];
const CHIP: f32 = 22.0;
/// How many chips stand over the hours before "2 more".
const CHIPS: usize = 3;
/// The least minutes that a block is drawn high, at the usual height.
const LEAST: f32 = 18.0;
/// A task without a length takes at most this when it is put on an hour.
const LENGTH: i32 = 60;
/// From this height a task has room for a second line.
const TWO: f32 = 40.0;
const STATE: &str = "calendar.panel";

/// The events and planned tasks of a day, beside the page of Today.
#[derive(Default)]
pub struct DayPanel {
    /// The day that the hours were brought into view for, in which part of the
    /// window, and the last frame it was drawn in.
    seen: Option<(Date, egui::Id)>,
    frame: u64,
    offset: f32,
    /// What the pointer took hold of, and how many minutes under its start.
    grip: Option<i32>,
    /// The minute from which free time is drawn over.
    from: Option<i32>,
    /// The small form for something new.
    quick: Option<Quick>,
}

/// What stands between the hours: an event, or a task with an hour.
enum Thing {
    Event,
    Task(Id, bool),
}

struct Planned {
    /// Tasks are written as events, so that both find their place together.
    list: Vec<Occurrence>,
    things: Vec<Thing>,
    whole: Vec<Occurrence>,
}

fn planned(shell: &Shell, day: Date) -> Planned {
    let zone = time::local_zone();
    let events = parts::agenda(shell, day, day);
    let (whole, mut list): (Vec<_>, Vec<_>) = events.into_iter().partition(is_bar);
    let mut things: Vec<Thing> = list.iter().map(|_| Thing::Event).collect();
    for task in shell.ws.tasks.items().iter().filter(|t| t.start == Some(day)) {
        let Some(at) = task.at() else { continue };
        let minute = minute_of(day.to_datetime(at));
        let Some(shown) = as_event(shell, task, day, minute, &zone) else { continue };
        list.push(shown);
        things.push(Thing::Task(task.id.clone(), task.is_done()));
    }
    Planned { list, things, whole }
}

fn as_event(shell: &Shell, task: &Task, day: Date, minute: i32, zone: &TimeZone) -> Option<Occurrence> {
    let length = task.minutes().map_or(30, |m| m as i32);
    let moment = |minute: i32| zone.to_ambiguous_zoned_datetime(clock(day, minute)).compatible().ok();
    Some(Occurrence {
        event: task.id.clone(),
        key: day,
        title: named(&task.title).into(),
        location: String::new(),
        color: shell.ws.project(task.project.as_ref()).map_or(Tint::Neutral, |p| p.color),
        all_day: false,
        start: moment(minute)?,
        end: moment((minute + length).min(DAY))?,
        repeats: false,
    })
}

/// How long a task without a length may be at `minute`: until the next event,
/// and at most an hour.
pub fn free_length(events: &[Occurrence], day: Date, minute: i32) -> i32 {
    let starts = events.iter().filter(|e| !is_bar(e) && e.start.date() == day);
    let next = starts.map(|e| minute_of(e.start.datetime())).filter(|start| *start > minute).min();
    (next.unwrap_or(DAY) - minute).clamp(STEP, LENGTH)
}

/// The minutes left in the working day that nothing stands on. Nothing when the
/// day is over.
fn free_minutes(shell: &Shell, day: Date, planned: &Planned) -> Option<i32> {
    let zone = time::local_zone();
    let at = |hour: u8| -> Option<Timestamp> {
        let at = clock(day, i32::from(hour) * 60);
        Some(zone.to_ambiguous_zoned_datetime(at).compatible().ok()?.timestamp())
    };
    let (from, to) = (at(shell.config.day_starts)?.max(shell.now), at(shell.config.day_ends)?);
    if day < shell.today || from >= to {
        return None;
    }
    let gaps = parts::free_gaps(&planned.list, from, to);
    Some(gaps.iter().map(|(from, to)| to.duration_since(*from).as_mins() as i32).sum())
}

fn free_text(minutes: i32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, 0) => "No free time".into(),
        (0, m) => format!("{m} min free"),
        (h, 0) => format!("{h} h free"),
        (h, m) => format!("{h} h {m} min free"),
    }
}

/// Where the hours begin: at the hour the day starts, or at the present minute
/// or the next event when that is earlier. Late in the day, when now would be
/// under the `fits` minutes in view, it is in the middle.
fn first_minute(shell: &Shell, day: Date, events: &[Occurrence], fits: i32) -> i32 {
    let morning = i32::from(shell.config.day_starts) * 60;
    let on_day = events.iter().filter(|e| e.start.date() == day);
    let starts = on_day.map(|e| minute_of(e.start.datetime()));
    if day != shell.today {
        return starts.min().map_or(morning, |first| first.min(morning));
    }
    let now = minute_of(time::local(shell.now).datetime());
    if now > morning + fits * 7 / 10 {
        return now - fits / 2;
    }
    morning.min(now - STEP * 2).max(0)
}

fn hour_step(shell: &Shell) -> usize {
    let kept = shell.ws.state(STATE).and_then(|s| s.get("zoom")?.as_u64());
    kept.map_or(1, |step| (step as usize).min(HOURS.len() - 1))
}

/// The hours of one day in the room of `area`.
#[derive(Clone, Copy)]
struct Hours {
    area: Rect,
    hour: f32,
}

impl Hours {
    fn y(&self, minute: i32) -> f32 {
        self.area.min.y + self.hour * minute as f32 / 60.0
    }

    fn minute(&self, y: f32) -> i32 {
        let minute = ((y - self.area.min.y) / self.hour * 60.0 / STEP as f32).round() as i32 * STEP;
        minute.clamp(0, DAY - STEP)
    }

    /// The same without steps.
    fn at(&self, y: f32) -> i32 {
        ((y - self.area.min.y) / self.hour * 60.0) as i32
    }

    fn block(&self, from: i32, to: i32, part: (f32, f32)) -> Rect {
        let (left, width) = (self.area.min.x + GUTTER + 5.0, self.area.width() - GUTTER - 14.0);
        let high = (self.y(to) - self.y(from) - 2.0).max(LEAST);
        let x = |share: f32| left + width * share;
        Rect::from_min_max(pos2(x(part.0), self.y(from) + 1.0), pos2(x(part.1) - 2.0, self.y(from) + 1.0 + high))
    }
}

impl DayPanel {
    /// A press beside the panel is for the form.
    pub fn is_writing(&self) -> bool {
        self.quick.is_some()
    }

    pub fn leave(&mut self, shell: &mut Shell) {
        self.from = None;
        if let Some(quick) = self.quick.take() {
            quick.keep(shell);
        }
    }

    /// The day with its head, in the room there is.
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date) {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let planned = planned(shell, day);
        let step = hour_step(shell);
        self.head(ui, shell, day, &planned, step);
        self.chips(ui, shell, day, &planned.whole);
        let hour = HOURS[step];
        let mut scroll = ScrollArea::vertical().id_salt("hours of the day").auto_shrink(false);
        let here = (day, ui.scope_id());
        let frame = ui.ctx().cumulative_frame_nr();
        let away = std::mem::replace(&mut self.frame, frame) + 1 < frame;
        if self.seen.replace(here) != Some(here) || away {
            let fits = (ui.available_height() / hour * 60.0) as i32;
            let first = first_minute(shell, day, &planned.list, fits);
            scroll = scroll.vertical_scroll_offset((hour * first as f32 / 60.0 - 14.0).max(0.0));
        } else if self.offset > 0.0 && ui.data(|d| d.get_temp::<f32>(self.zoomed())).is_some() {
            // The middle of what was seen stays there when the hours grow.
            let before = ui.data_mut(|d| d.remove_temp::<f32>(self.zoomed())).unwrap_or(hour);
            let half = ui.available_height() / 2.0;
            scroll = scroll.vertical_scroll_offset(((self.offset + half) * hour / before - half).max(0.0));
        }
        let output = scroll.show(ui, |ui| {
            let size = vec2(ui.available_width(), hour * 24.0 + 24.0);
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            let hours = Hours { area: area.with_min_y(area.min.y + 12.0), hour };
            self.hours(ui, shell, day, &planned, hours);
        });
        self.offset = output.state.clamped_offset().y;
        if let Some(quick) = self.quick.take() {
            let low = ui.ctx().content_rect().width() < super::quick::SMALL;
            self.quick = quick.show(ui, shell, low).0;
        }
    }

    /// Free time: a drag over it and a double click make something new there.
    fn free_time(&mut self, ui: &mut Ui, day: Date, hours: Hours) {
        let area = hours.area.with_min_x(hours.area.min.x + GUTTER).with_max_y(hours.y(DAY));
        let response = ui.interact(area, egui::Id::unique(("free time", day)), Sense::click_and_drag());
        let minute = |at: Pos2| hours.at(at.y).clamp(0, DAY - 1);
        if response.drag_started_by(PointerButton::Primary) {
            self.from = ui.input(|i| i.pointer.press_origin()).map(minute);
        } else if response.double_clicked() && self.quick.is_none() {
            let from = response.interact_pointer_pos().map(minute).map(|m| m.div_euclid(STEP * 2) * STEP * 2);
            self.quick = from.map(|from| Quick::new(super::hour_at(day, from)));
        }
    }

    /// What is drawn over free time, or typed in the form, where it will be.
    fn new_one(&mut self, ui: &Ui, shell: &Shell, day: Date, hours: Hours) {
        let twelve = shell.config.twelve_hour;
        if let Some(from) = self.from {
            let (at, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
            let (from, to) = stretch(from, at.map_or(from, |at| hours.at(at.y)));
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.from = None;
                ui.ctx().stop_dragging();
            } else if down {
                let words = |minute: i32| clock_text(clock(day, minute).time(), twelve);
                let rect = hours.block(from, to, (0.0, 1.0));
                drop_block(ui, rect, &format!("{} to {}", words(from), words(to)), &length_text((to - from) as u32));
                push(ui, ui.clip_rect(), at.unwrap_or(rect.center()));
            } else {
                self.from = None;
                let zone = time::zone_name(&time::local_zone());
                self.quick = Some(Quick::new(When::Time { start: clock(day, from), end: clock(day, to), zone }));
            }
        }
        let Some(quick) = &mut self.quick else { return };
        let Some(shown) = quick.drawn(&time::local_zone()) else { return };
        for piece in pieces(std::slice::from_ref(&shown), day, STEP) {
            let rect = hours.block(piece.from, piece.to, (0.0, 1.0));
            let look = super::entry::Look { selected: true, ..Default::default() };
            super::entry::block(ui, ui.painter(), rect, &shown, (piece.starts, piece.ends), look, twelve);
            quick.beside = Some(rect.intersect(ui.clip_rect()));
        }
    }

    fn zoomed(&self) -> egui::Id {
        egui::Id::unique("hour before the zoom")
    }

    fn head(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date, planned: &Planned, step: usize) {
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), HEAD));
        let inner = Rect::from_min_max(rect.min + vec2(16.0, 0.0), rect.max - vec2(8.0, 0.0));
        let mut bar = ui.new_child(UiBuilder::new().id_salt("head of the day").max_rect(inner));
        let mut wanted = None;
        right(&mut bar, |ui| {
            ui.set_height(HEAD);
            if IconBtn::new("zoom-in", "Higher hours").enabled(step + 1 < HOURS.len()).show(ui).clicked() {
                wanted = Some(step + 1);
            }
            if IconBtn::new("zoom-out", "Lower hours").enabled(step > 0).show(ui).clicked() {
                wanted = Some(step - 1);
            }
        });
        if let Some(step_now) = wanted {
            shell.ws.set_state(STATE, json!({ "zoom": step_now }));
            ui.data_mut(|d| d.insert_temp(self.zoomed(), HOURS[step]));
            ui.ctx().request_repaint();
        }
        let y = inner.center().y;
        let title = Txt::section("Day").galley(ui, 100.0);
        let end = inner.min.x + title.size().x + 8.0;
        let place = Rect::from_min_max(inner.min, pos2(end, inner.max.y));
        let name = ui.interact(place, ui.scope_id().with("name of the day"), Sense::hover());
        name.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, "Day"));
        ui.painter().galley(pos2(inner.min.x, y - title.size().y / 2.0), title, theme().text);
        if let Some(free) = free_minutes(shell, day, planned) {
            let room = Rect::from_min_max(pos2(end, inner.min.y), pos2(inner.max.x - 72.0, inner.max.y));
            Txt::detail(free_text(free)).even().muted().paint_in(ui, room);
        }
    }

    /// The events of whole days, under the head.
    fn chips(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date, events: &[Occurrence]) {
        if events.is_empty() {
            return;
        }
        let shown = if events.len() > CHIPS { CHIPS - 1 } else { events.len() };
        for event in &events[..shown] {
            let (_, line) = ui.allocate_space(vec2(ui.available_width(), CHIP + 3.0));
            let rect = Rect::from_min_max(line.min + vec2(16.0, 0.0), pos2(line.max.x - 11.0, line.min.y + CHIP));
            self.event(ui, shell, day, event, rect, None);
        }
        let left = events.len() - shown;
        if left > 0 {
            let (_, line) = ui.allocate_space(vec2(ui.available_width(), CHIP));
            let mut own =
                ui.new_child(UiBuilder::new().id_salt("more events").max_rect(line.with_min_x(line.min.x + 8.0)));
            let words = format!("{left} more");
            if crate::kit::Btn::plain(&words).small().show(&mut own).clicked() {
                shell.open_day = Some(day);
                shell.run(Cmd::Go(crate::route::Route::Calendar));
            }
        }
        ui.add_space(6.0);
        let (_, line) = ui.allocate_space(vec2(ui.available_width(), 1.0));
        ui.painter().hline(line.x_range(), line.min.y, Stroke::new(1.0, theme().line));
    }

    fn hours(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date, planned: &Planned, hours: Hours) {
        let t = theme();
        let now = (day == shell.today).then(|| minute_of(time::local(shell.now).datetime()));
        let area = hours.area;
        for hour in 0..=24 {
            let y = hours.y(hour * 60).round();
            ui.painter().hline(area.min.x + GUTTER..=area.max.x, y, Stroke::new(1.0, t.line));
            if now.is_some_and(|now| (hours.y(now) - y).abs() < 18.0) {
                continue;
            }
            let at = if hour == 24 && !shell.config.twelve_hour {
                "24:00".into()
            } else {
                clock_text(jiff::civil::time((hour % 24) as i8, 0, 0, 0), shell.config.twelve_hour)
            };
            let words = Txt::tick(at).even().galley(ui, GUTTER);
            let x = area.min.x + GUTTER - 10.0 - words.size().x;
            ui.painter().galley(pos2(x, y - words.size().y / 2.0), words, t.muted);
        }
        let least = (LEAST + 2.0) / hours.hour * 60.0;
        let mut crossed = Vec::new();
        self.free_time(ui, day, hours);
        let pieces = pieces(&planned.list, day, least.ceil() as i32);
        let rects: Vec<Rect> = pieces.iter().map(|p| hours.block(p.from, p.to, p.across())).collect();
        for (at, piece) in pieces.iter().enumerate() {
            let rect = rects[at];
            // A later one lies over an earlier one. A thin edge parts them.
            let meets = |other: &&Rect| other.intersects(rect);
            for under in rects[..at].iter().filter(meets) {
                let painter = ui.painter().with_clip_rect(under.intersect(ui.clip_rect()));
                let round = super::entry::RADIUS;
                painter.rect_stroke(rect, round, Stroke::new(1.5, t.canvas), egui::StrokeKind::Outside);
            }
            let line = egui::Rangef::new(rect.min.y, rect.min.y + 18.0);
            let over = rects[at + 1..].iter().filter(meets).filter(|o| o.y_range().intersects(line));
            let until = over.map(|o| o.min.x).fold(f32::INFINITY, f32::min);
            let event = &planned.list[piece.event];
            let words = match &planned.things[piece.event] {
                Thing::Event => self.event(ui, shell, day, event, rect, Some((hours, until))),
                Thing::Task(id, done) => self.task(ui, shell, event, id, *done, rect, (hours, until)),
            };
            crossed.push((rect, words));
        }
        if let Some(now) = now {
            let y = hours.y(now).round();
            now_line(ui.painter(), (area.min.x + GUTTER..=area.max.x).into(), y, &crossed);
            let at = clock_text(time::local(shell.now).time(), shell.config.twelve_hour);
            let words = digits(&at, 11.5, crate::fonts::SEMIBOLD).line(16.0).color(t.accent_text).galley(ui, GUTTER);
            let place = Rect::from_min_size(pos2(area.min.x + GUTTER - 10.0 - words.size().x, y - 8.0), words.size());
            let own = ui.interact(place, ui.scope_id().with("now"), Sense::hover());
            own.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("Now, {at}")));
            ui.painter().galley(place.min, words, t.accent_text);
        }
        self.new_one(ui, shell, day, hours);
        self.landing(ui, shell, day, planned, hours);
    }

    fn take_hold(&mut self, ui: &Ui, from: i32, hours: Hours) {
        let at = ui.input(|i| i.pointer.press_origin());
        self.grip = at.map(|at| (hours.minute(at.y) - from).max(0));
    }

    /// Draws an event. Returns where its words end.
    fn event(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        day: Date,
        event: &Occurrence,
        rect: Rect,
        hours_of: Option<(Hours, f32)>,
    ) -> f32 {
        let (hours_of, until) = hours_of.map_or((None, f32::INFINITY), |(hours, until)| (Some(hours), until));
        let twelve = shell.config.twelve_hour;
        let (name, when) = (named(&event.title), parts::hours_in_words(event, day, twelve));
        // The address of a page says little in so narrow a place.
        let place = if event.location.is_empty() || event.location.contains("://") {
            String::new()
        } else {
            format!(", {}", event.location)
        };
        let under = if hours_of.is_some() { format!("{when}{place}") } else { String::new() };
        let selected =
            shell.peek.as_ref().is_some_and(|p| p.id == event.event) && shell.peek_day.is_none_or(|d| d == event.key);
        let held = drag::current(ui.ctx()) == Some(drag::Dragged::Event { id: event.event.clone(), key: event.key });
        let block = Block::event(name, event.color)
            .under(&under)
            .until(until)
            .past(event.end.timestamp() < shell.now)
            .selected(selected)
            .dragged(held);
        let id = egui::Id::unique(("event of the day", event.event.as_str(), event.key, day));
        let shown = block.show(ui, id, rect, &format!("{name}, {when}{place}"));
        if let Some(hours_of) = hours_of.filter(|_| event.start.date() == day) {
            if shown.response.drag_started_by(PointerButton::Primary) {
                self.take_hold(ui, minute_of(event.start.datetime()), hours_of);
            }
            let dragged = drag::Dragged::Event { id: event.event.clone(), key: event.key };
            drag::begin(ui, &shown.response, dragged, name);
            drag::tinted(ui, &shown.response, event.color);
        }
        if shown.response.clicked() {
            open_event(shell, event);
        }
        if pressed_delete(ui, &shown.response) {
            scope::delete(shell, &event.event, Some(event.key));
        }
        super::event_menu(shell, &shown.response, event);
        shown.words
    }

    #[expect(clippy::too_many_arguments)]
    fn task(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        shown_as: &Occurrence,
        id: &Id,
        done: bool,
        rect: Rect,
        (hours_of, until): (Hours, f32),
    ) -> f32 {
        let target = Ref::new(RefKind::Task, id.clone());
        let name = &shown_as.title;
        let length = shell.ws.tasks.get(id).and_then(|t| t.minutes());
        let under = length.filter(|_| rect.height() >= TWO).map(length_text).unwrap_or_default();
        let held = matches!(drag::current(ui.ctx()), Some(drag::Dragged::Tasks(list)) if list.contains(id));
        let lit = is_pointed(ui.ctx(), id);
        let block = Block::task(name, shown_as.color, done)
            .under(&under)
            .until(until)
            .past(shown_as.end.timestamp() < shell.now)
            .selected(lit || shell.peek.as_ref() == Some(&target))
            .dragged(held);
        let when = hours(shown_as, shell.config.twelve_hour).replace(" – ", " to ");
        let words = format!("{name}, {when}, planned task");
        let shown = block.show(ui, egui::Id::unique(("task of the day", id.as_str())), rect, &words);
        if ui.rect_contains_pointer(rect) {
            point_at(ui.ctx(), id);
        }
        if shown.response.drag_started_by(PointerButton::Primary) {
            self.take_hold(ui, minute_of(shown_as.start.datetime()), hours_of);
        }
        drag::begin(ui, &shown.response, drag::Dragged::Tasks(vec![id.clone()]), name);
        drag::tinted(ui, &shown.response, shown_as.color);
        if shown.toggled {
            toggle_done(shell, id);
        } else if shown.response.clicked() {
            shell.open(&target);
        }
        if pressed_delete(ui, &shown.response) {
            shell.run(Cmd::Delete(vec![target]));
        }
        let task = shell.ws.tasks.get(id).cloned();
        if let Some(task) = task {
            context(&shown.response, 210.0, |ui| task_menu(ui, shell, &task.id));
        }
        shown.words
    }

    /// Shows where something that is held would go, and puts it there.
    fn landing(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date, planned: &Planned, hours: Hours) {
        let grip = self.grip.unwrap_or(0);
        if drag::current(ui.ctx()).is_none() && !ui.input(|i| i.pointer.any_released()) {
            self.grip = None;
        }
        let view = ui.clip_rect().intersect(hours.area);
        let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|at| view.contains(*at)) else { return };
        let minute = (hours.minute(at.y) - grip).max(0);
        if let Some(held) = drag::hovering(ui, view) {
            push(ui, view, at);
            if let Some(length) = length_of(shell, &held, &planned.list, day, minute) {
                let end = (minute + length).min(DAY);
                let clock_at = |minute: i32| clock_text(clock(day, minute).time(), shell.config.twelve_hour);
                let words = format!("{} to {}", clock_at(minute), clock_at(end));
                let rect = hours.block(minute, end, (0.0, 1.0));
                let length = if rect.height() < TWO { String::new() } else { length_text((end - minute) as u32) };
                drop_block(ui, rect, &words, &length);
            }
        }
        if let Some(dropped) = drag::take_drop(ui, view) {
            self.grip = None;
            put(shell, dropped, &planned.list, day, minute);
        }
    }
}

/// Near the ends of what is seen the hours go on while something is held.
fn push(ui: &Ui, view: Rect, at: Pos2) {
    let speed = if at.y < view.min.y + 28.0 {
        5.0
    } else if at.y > view.max.y - 28.0 {
        -5.0
    } else {
        return;
    };
    ui.scroll_with_delta(vec2(0.0, speed));
    ui.ctx().request_repaint();
}

fn length_of(shell: &Shell, held: &drag::Dragged, events: &[Occurrence], day: Date, minute: i32) -> Option<i32> {
    match held {
        drag::Dragged::Tasks(ids) => {
            let task = shell.ws.tasks.get(ids.first()?)?;
            Some(task.minutes().map_or_else(|| free_length(events, day, minute), |m| m as i32))
        }
        drag::Dragged::Event { id, key } => {
            let event = events.iter().find(|e| e.event == *id && e.key == *key)?;
            Some((event.start.duration_until(&event.end).as_mins() as i32).max(STEP))
        }
        _ => None,
    }
}

fn put(shell: &mut Shell, dropped: drag::Dragged, events: &[Occurrence], day: Date, minute: i32) {
    let at = clock(day, minute).time();
    let words = clock_text(at, shell.config.twelve_hour);
    match dropped {
        drag::Dragged::Tasks(ids) => {
            // Several tasks go one after the other.
            let (mut minute, mut items) = (minute, Vec::new());
            for id in &ids {
                let Some(mut task) = shell.ws.tasks.get(id).cloned().filter(|_| minute < DAY) else { continue };
                if task.minutes().is_none() {
                    task.set_minutes(Some(free_length(events, day, minute) as u32));
                }
                task.plan(Some(day), Some(clock(day, minute).time()));
                minute += task.minutes().unwrap_or(30) as i32;
                items.push(core_model::workspace::Stored::wrap(task));
            }
            if shell.ws.put_all("Plan task", items) {
                shell.offer_undo(format!("Planned for {words}"));
            }
        }
        drag::Dragged::Event { id, key } => {
            let Some(shown) = shell.ws.get(&id).and_then(|e| recur::appearance(e, key)) else { return };
            let Some(old) = events.iter().find(|e| e.event == id && e.key == key) else { return };
            let from = Slot::at(old.start.date(), minute_of(old.start.datetime()));
            let when = drop_at(&shown.when, Grip::Move, from, Slot::at(day, minute), &time::local_zone());
            if let Some(when) = when.filter(|when| *when != shown.when) {
                let text = format!("Moved \"{}\" to {words}", named(&shown.title));
                scope::change(shell, &id, key, core_model::calendar::Event { when, ..shown }, text);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
