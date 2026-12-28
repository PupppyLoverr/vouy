//! Reminders, project and links of an event.

use super::rows;
use crate::icons;
use crate::kit::{
    Field, IconBtn, Item, Txt, checkbox_sized, clock_text, focus_ring, menu, menu_line, popover, submitted, touch,
};
use crate::parts::{finder, named, project_items, shy, toggle_done};
use crate::route::icon_of;
use crate::shell::Shell;
use crate::theme::{Level, raise, theme};
use core_model::calendar::{Event, Reminder};
use core_model::{Id, Ref, RefKind, brand};
use eframe::egui;
use egui::{Align, Layout, Rect, Response, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::civil::time;

const HOUR: u32 = 60;
const DAY: u32 = 24 * HOUR;
/// Four weeks is the longest that makes sense.
const LONGEST: u32 = 28 * DAY;
const LINK: f32 = 40.0;

// Reminders

fn length(minutes: u32) -> String {
    let count = |n: u32, unit: &str| if n == 1 { format!("1 {unit}") } else { format!("{n} {unit}s") };
    match minutes {
        m if m % (7 * DAY) == 0 => count(m / (7 * DAY), "week"),
        m if m % DAY == 0 => count(m / DAY, "day"),
        m if m % HOUR == 0 => count(m / HOUR, "hour"),
        m if m > HOUR => format!("{} h {} min", m / HOUR, m % HOUR),
        m => format!("{m} min"),
    }
}

/// An all-day event has no start on the clock, so its reminders count from the
/// morning.
pub fn reminder_text(minutes: u32, all_day: bool, twelve: bool) -> String {
    let morning = clock_text(time(9, 0, 0, 0), twelve);
    match (minutes, all_day) {
        (0, false) => "At the start".into(),
        (m, false) => format!("{} before", length(m)),
        (0, true) => format!("On the day, {morning}"),
        (m, true) if m % DAY == 0 => format!("{} before, {morning}", length(m)),
        (m, true) => format!("{} before {morning}", length(m)),
    }
}

/// Reads "45", "45 min", "2 h", "3 days" or "1 week" as minutes.
fn parse_length(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    let split = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let number: u32 = text[..split].parse().ok()?;
    let unit = match text[split..].trim().trim_end_matches(" before") {
        "" | "m" | "min" | "mins" | "minute" | "minutes" => 1,
        "h" | "hr" | "hour" | "hours" => HOUR,
        "d" | "day" | "days" => DAY,
        "w" | "week" | "weeks" => 7 * DAY,
        _ => return None,
    };
    number.checked_mul(unit).filter(|m| *m <= LONGEST)
}

pub fn reminders(ui: &mut Ui, shell: &Shell, event: &mut Event) {
    let (all_day, twelve) = (event.when.is_all_day(), shell.config.twelve_hour);
    let mut set: Vec<u32> = event.reminders.iter().map(|r| r.0).collect();
    let before = set.clone();
    for minutes in &before {
        let text = reminder_text(*minutes, all_day, twelve);
        ui.push_id(("reminder", *minutes), |ui| {
            let words = rows::wide(ui, &text) + 18.0;
            rows::chip(ui, "bell", "Reminder", words, true, |ui, whole| {
                let left = whole.min.x + 28.0;
                Txt::new(&text).size(13.0).line(20.0).one_line().paint_in(ui, whole.with_min_x(left));
                let end = whole.with_min_x(whole.max.x - 26.0);
                let mut end = ui.new_child(UiBuilder::new().max_rect(end.shrink2(vec2(2.0, 3.0))));
                if IconBtn::new("close", &format!("Remove {text}")).sized(22.0, 12.0).show(&mut end).clicked() {
                    set.retain(|m| m != minutes);
                }
            });
        });
    }
    let button = if before.is_empty() {
        let look = rows::Look { empty: true, ..Default::default() };
        rows::property(ui, "bell", "Reminder", "No reminder", look)
    } else {
        IconBtn::new("plus", "Add").show(ui)
    };
    menu(&button, 190.0, |ui| reminder_menu(ui, &mut set, all_day, twelve));
    if set != before {
        set.sort_unstable();
        set.dedup();
        event.reminders = set.into_iter().map(Reminder).collect();
    }
}

/// Reminders come only from a running program.
pub fn reminders_note(ui: &mut Ui, event: &Event) {
    if !event.reminders.is_empty() {
        Txt::label(format!("Reminders are shown while {} is running.", brand::NAME)).show(ui);
    }
}

pub fn reminder_menu(ui: &mut Ui, set: &mut Vec<u32>, all_day: bool, twelve: bool) {
    let choices: &[u32] = if all_day { &[0, DAY, 2 * DAY, 7 * DAY] } else { &[0, 5, 10, 30, HOUR, DAY] };
    for minutes in choices {
        let on = set.contains(minutes);
        if Item::new(&reminder_text(*minutes, all_day, twelve)).checked(on).show(ui) {
            if on { set.retain(|m| m != minutes) } else { set.push(*minutes) }
        }
    }
    menu_line(ui);
    let field = Field::new("reminder length", "Other, like 45 min or 2 h").lined().size(12.5);
    let typed = field.id().with("typed");
    let ctx = ui.ctx().clone();
    let mut text = ctx.data(|d| d.get_temp::<String>(typed)).unwrap_or_default();
    let response = field.show(ui, &mut text);
    if submitted(ui, &response) {
        match parse_length(&text) {
            Some(minutes) => {
                set.push(minutes);
                text.clear();
                ui.close();
            }
            None => response.request_focus(),
        }
    }
    ctx.data_mut(|d| d.insert_temp(typed, text));
}

// Project

pub fn project(ui: &mut Ui, shell: &Shell, value: &mut Option<Id>) {
    let current = shell.ws.project(value.as_ref());
    let name = current.map_or("No project", |p| named(&p.name));
    let dot = current.map(|p| theme().tint(p.color).solid);
    let look = rows::Look { dot, empty: current.is_none(), ..Default::default() };
    let icon = if current.is_some() { "" } else { "projects" };
    let button = rows::property(ui, icon, "Project", name, look);
    let chosen = menu(&button, 210.0, |ui| project_items(ui, shell, Some(value.as_ref())));
    if let Some(Some(chosen)) = chosen {
        *value = chosen;
    }
}

// Links

/// The notes, tasks, canvases and so on that belong to an event, with a search
/// to add more, and under them what is linked to it from elsewhere.
pub fn links(ui: &mut Ui, shell: &mut Shell, own: &Ref, links: &mut Vec<Ref>) {
    let titled = |link: &Ref| Some((link.clone(), shell.name_of(link)?));
    let shown: Vec<(Ref, String)> = links.iter().filter_map(titled).collect();
    let from: Vec<(Ref, String)> =
        shell.ws.linked_from(own).iter().filter(|r| *r != own && !links.contains(r)).filter_map(titled).collect();
    part(ui, "Links");
    for (link, title) in &shown {
        if card(ui, shell, link, title, true) {
            links.retain(|l| l != link);
        }
    }
    let plus = add_line(ui);
    let find = |ui: &mut Ui| finder(ui, shell, "Search notes, tasks and more", |r| r != own && !links.contains(r));
    if let Some(Some(link)) = popover(&plus, 280.0, find) {
        links.push(link);
    }
    if !from.is_empty() {
        part(ui, "Linked from");
        for (link, title) in &from {
            card(ui, shell, link, title, false);
        }
    }
}

fn part(ui: &mut Ui, name: &str) {
    ui.add_space(14.0);
    Txt::detail(name).medium().show(ui);
    ui.add_space(6.0);
}

/// Something that is linked. Returns true when the link should go.
fn card(ui: &mut Ui, shell: &mut Shell, link: &Ref, title: &str, own: bool) -> bool {
    let t = theme();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), LINK), Sense::hover());
    ui.add_space(6.0);
    let title = named(title);
    let mut line = ui.new_child(UiBuilder::new().id_salt(("link", link.id.as_str())).max_rect(rect));
    let ui = &mut line;
    let response = ui.interact(rect, ui.scope_id().with("open"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
    raise(ui.painter(), rect, 11, t.menu, Level::One);
    ui.painter().rect_filled(rect, 11, touch(&response));
    let middle = rect.center().y;
    let done = shell.ws.tasks.get(&link.id).filter(|_| link.kind == RefKind::Task).map(|task| task.is_done());
    if let Some(done) = done {
        let at = Rect::from_center_size(pos2(rect.min.x + 20.0, middle), vec2(20.0, 20.0));
        let mut mark = ui.new_child(UiBuilder::new().id_salt("mark").max_rect(at));
        if checkbox_sized(&mut mark, done, &format!("Done: {title}"), t.muted, 16.0).clicked() {
            toggle_done(shell, &link.id);
        }
    } else {
        icons::paint(ui.painter(), icon_of(link.kind), pos2(rect.min.x + 20.0, middle), 16.0, t.muted, false);
    }
    let over = ui.rect_contains_pointer(rect);
    let end = rect.with_min_x(rect.max.x - 34.0).with_max_x(rect.max.x - 8.0);
    let mut tools =
        ui.new_child(UiBuilder::new().id_salt("tools").max_rect(end).layout(Layout::right_to_left(Align::Center)));
    let mut remove = false;
    let mut shows = false;
    if own {
        let cross = shy(&mut tools, over, IconBtn::new("close", &format!("Remove {title}")).small());
        shows = over || cross.has_focus();
        remove = cross.clicked();
    }
    let mut right = rect.max.x - 12.0;
    if shows {
        right = end.min.x;
    } else if done.is_none() {
        let kind = Txt::label(link.kind.label()).galley(ui, 80.0);
        right -= kind.size().x;
        ui.painter().galley(pos2(right, middle - kind.size().y / 2.0), kind, t.faint);
    }
    let room = Rect::from_min_max(pos2(rect.min.x + 38.0, rect.min.y), pos2(right - 8.0, rect.max.y));
    let ink = if done == Some(true) { t.muted } else { t.text };
    Txt::new(title).size(13.5).line(20.0).one_line().strike(done == Some(true)).color(ink).paint_in(ui, room);
    focus_ring(ui, &response, rect, 11);
    if response.clicked() {
        shell.open(link);
    }
    remove
}

fn add_line(ui: &mut Ui) -> Response {
    let t = theme();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let whole = rect.expand2(vec2(rows::OUT, 0.0));
    let response = ui.interact(whole, ui.scope_id().with("add a link"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add a link"));
    ui.painter().rect_filled(whole, 9, touch(&response));
    icons::paint(ui.painter(), "plus", pos2(rect.min.x + 8.0, rect.center().y), 14.0, t.muted, false);
    Txt::new("Add a link").size(13.0).line(20.0).muted().paint_in(ui, rect.with_min_x(rect.min.x + 24.0));
    focus_ring(ui, &response, whole, 9);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_how_long_before() {
        for (text, minutes) in
            [("45", 45), ("45 min", 45), ("2h", 120), ("3 days", 3 * DAY), ("1 week before", 7 * DAY), ("0", 0)]
        {
            assert_eq!(parse_length(text), Some(minutes), "{text}");
        }
        for text in ["", "soon", "-5", "2 years", "99999999999", "5 weeks", "é"] {
            assert_eq!(parse_length(text), None, "{text}");
        }
        assert_eq!(reminder_text(90, false, false), "1 h 30 min before");
        assert_eq!(reminder_text(60, false, false), "1 hour before");
        assert_eq!(reminder_text(0, true, true), "On the day, 9 am");
        assert_eq!(reminder_text(2 * DAY, true, false), "2 days before, 09:00");
        assert_eq!(reminder_text(7 * DAY, false, false), "1 week before");
    }
}
