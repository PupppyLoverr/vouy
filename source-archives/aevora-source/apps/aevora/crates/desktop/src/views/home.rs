mod add;
#[cfg(test)]
mod cases;
mod events;
mod groups;
mod list;

#[cfg(test)]
pub use cases::cases;

use super::{View, main_action};
use crate::icons;
use crate::kit::{
    Btn, IconBtn, Item, Stepped, Txt, clock_text, drop_letter, focus_ring, follow_the_minute, menu, scroll, space,
    stepper, touch, view_bar,
};
use crate::route::Route;
use crate::samples;
use crate::shell::{Cmd, Shell};
use crate::theme::{Level, raised, theme};
use crate::views::calendar::DayPanel;
use crate::welcome;
use add::Add;
use core_model::pages::Shelf;
use core_model::tasks::Task;
use core_model::time;
use eframe::egui;
use egui::{
    Area, CornerRadius, Key, Modifiers, Order, Popup, Rect, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use groups::{Group, Kind, Look, minutes_text};
use jiff::civil::Date;
use list::{BLEED, List};
use serde_json::json;

/// How wide the page of a day gets.
const COLUMN: f32 = 680.0;
/// The hours of the day at the right.
const PANEL: f32 = 320.0;
/// From this width on they stand beside the page.
const BESIDE: f32 = 980.0;
/// Below this the page is one of a phone.
const NARROW: f32 = 560.0;
const DISPLAY: &str = "today.display";

/// A day: its events, its tasks and its hours.
#[derive(Default)]
pub struct Home {
    add: Add,
    list: List,
    panel: DayPanel,
    /// The hours lie over the page, where they have no room beside it.
    over: bool,
    seen: Option<Date>,
}

#[derive(Clone, Copy, PartialEq)]
struct Display {
    events: bool,
    done: bool,
    day: bool,
    projects: bool,
}

impl Display {
    fn read(shell: &Shell) -> Self {
        let kept = shell.ws.state(DISPLAY);
        let is = |key: &str, plain| kept.and_then(|k| k.get(key)?.as_bool()).unwrap_or(plain);
        Self {
            events: is("events", true),
            done: is("done", true),
            day: is("day", true),
            projects: is("projects", false),
        }
    }

    fn write(self, shell: &mut Shell) {
        let Self { events, done, day, projects } = self;
        shell.ws.set_state(DISPLAY, json!({"events": events, "done": done, "day": day, "projects": projects}));
    }
}

fn day_of(shell: &Shell) -> Date {
    if let Route::Home(Some(day)) = shell.route { day } else { shell.today }
}

fn go(shell: &mut Shell, day: Date) {
    let day = (day != shell.today).then_some(day);
    shell.run(Cmd::Go(Route::Home(day)));
}

impl View for Home {
    fn draws_bar(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let day = day_of(shell);
        if self.seen != Some(day) {
            self.list.leave();
            self.seen = Some(day);
        }
        let look = Display::read(shell);
        let sheet = ui.max_rect();
        let beside = look.day && sheet.width() >= BESIDE;
        self.over &= look.day && !beside;
        let page = if beside { sheet.with_max_x(sheet.max.x - PANEL) } else { sheet };
        let mut main = ui.new_child(UiBuilder::new().id_salt("a day").max_rect(page));
        main.set_clip_rect(page.intersect(ui.clip_rect()));
        self.bar(&mut main, shell, day, look, !beside);
        self.list.settle(ui.ctx(), shell);
        self.keys(ui, shell, day);
        self.page(&mut main, shell, day, look);
        self.list.picked_bar(ui, shell, page, day);
        if beside {
            let side = sheet.with_min_x(page.max.x);
            ui.painter().vline(side.min.x, side.y_range(), egui::Stroke::new(1.0, theme().line));
            let mut child = ui.new_child(UiBuilder::new().id_salt("hours").max_rect(side.with_min_x(side.min.x + 1.0)));
            child.set_clip_rect(side.intersect(ui.clip_rect()));
            self.panel.show(&mut child, shell, day);
        } else if self.over {
            self.hours_over(ui, shell, sheet, day);
        }
        if day == shell.today {
            follow_the_minute(ui.ctx(), shell.now);
        }
    }

    fn leave(&mut self, shell: &mut Shell) {
        self.list.leave();
        self.panel.leave(shell);
        self.over = false;
    }
}

impl Home {
    fn bar(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date, look: Display, hides: bool) {
        let narrow = ui.available_width() < NARROW;
        let mut look_now = look;
        let mut stepped = None;
        view_bar(
            ui,
            |ui| stepped = stepper(ui, "Today", ["Previous day", "Next day"]),
            |ui| {
                if main_action(ui, "New task", if narrow { 900.0 } else { 300.0 }).clicked() {
                    self.add.open();
                }
                let display = if narrow {
                    IconBtn::new("sliders", "Display").show(ui)
                } else {
                    Btn::plain("Display").icon("sliders").show(ui)
                };
                menu(&display, 200.0, |ui| {
                    let lines = [
                        ("Show events", &mut look_now.events),
                        ("Show done", &mut look_now.done),
                        ("Show the day", &mut look_now.day),
                        ("Group by project", &mut look_now.projects),
                    ];
                    for (name, on) in lines {
                        if Item::new(name).checked(*on).show(ui) {
                            *on = !*on;
                        }
                    }
                });
                if hides && look.day && IconBtn::new("clock", "Show the day").on(self.over).show(ui).clicked() {
                    self.over = !self.over;
                }
            },
        );
        if look_now != look {
            look_now.write(shell);
        }
        match stepped {
            Some(Stepped::Back) => go(shell, time::add_days(day, -1)),
            Some(Stepped::Middle) => go(shell, shell.today),
            Some(Stepped::On) => go(shell, time::add_days(day, 1)),
            None => {}
        }
    }

    fn keys(&mut self, ui: &Ui, shell: &mut Shell, day: Date) {
        let ctx = ui.ctx();
        let is_free = !shell.busy && !ctx.text_edit_focused() && !Popup::is_any_open(ctx);
        if is_free && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::N)) {
            self.add.open();
            drop_letter(ctx);
        }
        self.list.keys(ui, shell, day);
    }

    fn page(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date, look: Display) {
        let room = ui.available_width();
        let narrow = room < NARROW;
        let pad = if narrow { 18.0 } else { 34.0 };
        let width = (room - pad * 2.0).min(COLUMN - BLEED * 2.0).floor();
        let left = ((room - width) / 2.0).floor();
        scroll(ui, ("day", day.to_string()), |ui| {
            let top = ui.cursor().min;
            // Rows go past the text on both sides.
            let lane = Rect::from_min_size(top + vec2(left - BLEED, 0.0), vec2(width + BLEED * 2.0, 0.0));
            let mut lane = ui.new_child(UiBuilder::new().id_salt("lane").max_rect(lane.with_max_y(f32::INFINITY)));
            lane.spacing_mut().item_spacing = vec2(6.0, 0.0);
            self.content(&mut lane, shell, day, look, narrow);
            let foot = lane.min_rect().max.y + if self.list.picked.is_empty() { 28.0 } else { 84.0 };
            ui.advance_cursor_after_rect(Rect::from_min_max(top, pos2(top.x + room, foot)));
        });
    }

    fn content(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date, look: Display, narrow: bool) {
        let projects = look.projects.then(|| shell.ws.projects.items().iter().map(|p| p.id.clone()).collect());
        let look_at = Look { day, today: shell.today, projects, done: look.done, held: &self.list.held };
        let groups = look_at.groups(shell.ws.tasks.items());
        space(ui, if narrow { 6.0 } else { 8.0 });
        head(ui, shell, day, &groups, narrow);
        space(ui, 18.0);
        if look.events {
            events::show(ui, shell, day, narrow);
        }
        let is_new = welcome::is_empty(&shell.ws);
        space(ui, 8.0);
        self.add.show(ui, shell, day, narrow);
        if is_new {
            return self.first_steps(ui, shell);
        }
        self.list.show(ui, shell, &groups, day);
        let entry = shell.ws.pages.journal(day).map(|page| page.excerpt.clone());
        if day <= shell.today || entry.is_some() {
            space(ui, 14.0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line.shrink2(vec2(BLEED, 0.0)), 0, theme().line);
            space(ui, 7.0);
            let words = entry.filter(|words| !words.trim().is_empty());
            let hint =
                if day == shell.today { "Write a few lines about today" } else { "Write a few lines about this day" };
            if step(ui, "journal", "Journal", words.as_deref().unwrap_or(hint), true) {
                shell.run(Cmd::Go(Route::Journal((day != shell.today).then_some(day))));
            }
        }
        space(ui, 14.0);
        samples::line(ui, shell);
    }

    /// What a new workspace offers in place of the groups.
    fn first_steps(&mut self, ui: &mut Ui, shell: &mut Shell) {
        space(ui, 14.0);
        if step(ui, "check", "Write your first task", "", true) {
            self.add.open();
        }
        if step(ui, "import", "Bring your notes", "Copies a folder of Markdown files", true) {
            shell.run(Cmd::ImportNotes(Shelf::Notes));
        }
        if step(ui, "eye", "Look at the example", "A garden plan that you can remove again", true) {
            samples::bring(shell);
        }
    }

    fn hours_over(&mut self, ui: &Ui, shell: &mut Shell, sheet: Rect, day: Date) {
        let at = sheet.with_min_x((sheet.max.x - PANEL).max(sheet.min.x));
        // The form over the hours takes them first.
        let writing = self.panel.is_writing();
        let escape = !shell.busy && !writing && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let area = Area::new(egui::Id::unique("the day over the page")).order(Order::Middle);
        area.fixed_pos(at.min).show(ui.ctx(), |ui| {
            ui.painter().add(raised(at, crate::kit::SHEET, theme().canvas, Level::Three));
            ui.interact(at, egui::Id::unique("under the day"), Sense::CLICK);
            let mut child = ui.new_child(UiBuilder::new().max_rect(at));
            child.set_clip_rect(at);
            self.panel.show(&mut child, shell, day);
            ui.advance_cursor_after_rect(at);
        });
        let beside = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        let bar = sheet.with_max_y(sheet.min.y + crate::kit::BAR);
        if escape || !writing && beside.is_some_and(|p| sheet.contains(p) && !at.contains(p) && !bar.contains(p)) {
            self.over = false;
        }
    }
}

/// The weekday, the date and what the day has in one sentence.
fn head(ui: &mut Ui, shell: &Shell, day: Date, groups: &[Group], narrow: bool) {
    let weekday = day.strftime("%A").to_string();
    let date = day.strftime(if day.year() == shell.today.year() { "%-d %B" } else { "%-d %B %Y" }).to_string();
    let (name, side) = (Txt::view(weekday.as_str()).narrow(narrow), Txt::view_side(date.as_str()));
    let (line, side_line) = (name.baseline(ui), side.baseline(ui));
    let name = name.galley(ui, ui.available_width());
    let side = side.galley(ui, 240.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), name.size().y), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, format!("{weekday} {date}")));
    let x = rect.min.x + BLEED;
    let after = x + name.size().x + 10.0;
    ui.painter().galley(pos2(x, rect.min.y), name, theme().text);
    ui.painter().galley(pos2(after, rect.min.y + line - side_line), side, theme().faint);

    let of = |kinds: &[Kind]| -> Vec<&Task> {
        let ids = groups.iter().filter(|g| kinds.is_empty() && g.kind != Kind::Done || kinds.contains(&g.kind));
        ids.flat_map(|g| &g.tasks).filter_map(|id| shell.ws.tasks.get(id)).collect()
    };
    let open: Vec<&Task> = of(&[]).into_iter().filter(|t| !t.is_done()).collect();
    let (words, note) = sentence(shell, &open, of(&[Kind::Done]).len(), day, narrow);
    space(ui, 3.0);
    let words = Txt::new(words).muted();
    let galley = words.galley(ui, ui.available_width() - BLEED * 2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
    let place = Rect::from_min_size(rect.min + vec2(BLEED, 0.0), galley.size());
    let response = ui.interact(place, ui.scope_id().with("sentence"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, words.text()));
    ui.painter().galley(place.min, galley, theme().muted);
    if let Some(note) = note {
        response.on_hover_text(note);
    }
}

/// "7 to do, 3 h 25 min planned. The last one ends at 20:00.", and what stands
/// under the pointer.
fn sentence(shell: &Shell, open: &[&Task], done: usize, day: Date, narrow: bool) -> (String, Option<String>) {
    if open.is_empty() {
        let words = match (done, day < shell.today) {
            (0, false) => "Nothing planned.".into(),
            (0, true) => "Nothing was planned.".into(),
            (1, _) => "1 task done, nothing left to do.".into(),
            (n, _) => format!("{n} tasks done, nothing left to do."),
        };
        return (words, None);
    }
    // What is due now can be planned for another day, whose time it takes.
    let here = |t: &&&Task| t.start.is_none_or(|start| start == day || start < day && day == shell.today);
    let planned: u32 = open.iter().filter(here).filter_map(|t| t.minutes()).sum();
    let without = open.iter().filter(here).filter(|t| t.minutes().is_none()).count();
    let mut words = format!("{} {}", open.len(), if day < shell.today { "left open" } else { "to do" });
    let mut note = None;
    if planned > 0 {
        words += &format!(", {} planned", minutes_text(planned));
        note = (without > 0).then(|| format!("{} planned, {without} without a length", minutes_text(planned)));
    }
    words.push('.');
    let end = |t: &&Task| {
        let at = t.at().filter(|_| t.start == Some(day))?;
        day.to_datetime(at).checked_add(jiff::Span::new().minutes(i64::from(t.minutes()?))).ok()
    };
    if let Some(end) = open.iter().filter_map(end).max().filter(|_| !narrow && day >= shell.today) {
        words += &format!(" The last one ends at {}.", clock_text(end.time(), shell.config.twelve_hour));
    }
    (words, note)
}

/// A line that leads somewhere: its icon, its name, more words and an arrow.
fn step(ui: &mut Ui, icon: &str, name: &str, words: &str, leads: bool) -> bool {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if !words.is_empty() {
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(words));
    }
    ui.painter().rect_filled(rect, CornerRadius::same(7), touch(&response));
    focus_ring(ui, &response, rect, 7);
    events::sign(ui, rect, icon);
    let end = rect.max.x - if leads { 34.0 } else { BLEED };
    let x = rect.min.x + 37.0;
    let place = |x: f32| Rect::from_min_max(pos2(x, rect.min.y), pos2(end, rect.max.y));
    let after = x + Txt::new(name).soft().one_line().paint_in(ui, place(x)) + 10.0;
    if after < end - 40.0 {
        Txt::new(words).muted().one_line().paint_in(ui, place(after));
    }
    if leads {
        icons::paint(ui.painter(), "chevron-right", pos2(rect.max.x - 17.0, rect.center().y), 14.0, t.faint, false);
    }
    response.clicked()
}

#[cfg(test)]
mod tests;
