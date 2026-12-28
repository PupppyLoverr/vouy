//! How often an event comes back.

use super::rows;
use super::zone::note;
use crate::fonts::REGULAR;
use crate::kit::{Field, Item, Txt, date_choice, focus, focus_ring, menu, menu_line, select};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::calendar::{Ends, Event, Frequency, Recurrence};
use core_model::time::add_days;
use eframe::egui;
use egui::{
    Align, Color32, CornerRadius, Layout, Rect, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2,
    vec2,
};
use jiff::civil::{Date, Weekday};

const UNITS: [(Frequency, &str, &str); 4] = [
    (Frequency::Daily, "day", "Every day"),
    (Frequency::Weekly, "week", "Every week"),
    (Frequency::Monthly, "month", "Every month"),
    (Frequency::Yearly, "year", "Every year"),
];

const WORKDAYS: [Weekday; 5] =
    [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday];

/// The rule as a chip.
pub fn chip(ui: &mut Ui, event: &mut Event) {
    let look = rows::Look { empty: event.repeats.is_none(), ..Default::default() };
    let button = rows::property(ui, "repeat", "Repeat", name_of(&event.repeats), look);
    usual(&button, &mut event.repeats);
}

/// What more there is to say about a rule, under the chips.
pub fn show(ui: &mut Ui, shell: &Shell, event: &mut Event) {
    let first = event.when.first_date();
    let Some(rule) = &mut event.repeats else { return };
    ui.add_space(10.0);
    line(ui, "every", |ui| {
        Txt::detail("Every").show(ui);
        number(ui, "repeat interval", "Interval", &mut rule.interval, 99);
        unit(ui, rule);
    });
    match rule.every {
        Frequency::Weekly => line(ui, "days", |ui| weekdays(ui, shell, rule, first)),
        Frequency::Monthly => line(ui, "month day", |ui| month_day(ui, rule, first)),
        _ => {}
    }
    line(ui, "ends", |ui| {
        Txt::detail("Ends").show(ui);
        ends(ui, shell, rule, first);
    });
    ui.add_space(4.0);
    note(ui, &rule.describe(first));
}

/// A line under the value. It goes on under itself when it is too long.
fn line(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    let room = ui.available_rect_before_wrap();
    let area = Rect::from_min_max(pos2(room.min.x + rows::VALUES, room.min.y), pos2(room.max.x, room.min.y + 26.0));
    let layout = Layout::left_to_right(Align::Center).with_main_wrap(true);
    let mut line = ui.new_child(UiBuilder::new().id_salt(id).max_rect(area).layout(layout));
    line.spacing_mut().item_spacing = vec2(6.0, 4.0);
    line.set_row_height(26.0);
    add(&mut line);
    let end = line.min_rect().max.y.max(room.min.y + 26.0);
    ui.advance_cursor_after_rect(Rect::from_min_max(room.min, pos2(room.max.x, end)));
    ui.add_space(6.0);
}

fn is_workdays(rule: &Recurrence) -> bool {
    let mut days = rule.weekdays.clone();
    days.sort_unstable_by_key(|d| d.to_monday_zero_offset());
    days.dedup();
    rule.every == Frequency::Weekly && days == WORKDAYS
}

fn name_of(repeats: &Option<Recurrence>) -> &'static str {
    match repeats {
        None => "Does not repeat",
        Some(rule) if is_workdays(rule) => "Every weekday",
        Some(rule) => unit_of(rule.every).2,
    }
}

/// The rule as a value that starts at `left`, with a menu of the usual ones.
pub fn choose(ui: &mut Ui, whole: Rect, left: f32, repeats: &mut Option<Recurrence>) {
    let look = rows::Look { empty: repeats.is_none(), ..Default::default() };
    let (button, _) = rows::value(ui, "repeat", whole, left, name_of(repeats), look);
    usual(&button, repeats);
}

fn usual(button: &egui::Response, repeats: &mut Option<Recurrence>) {
    let ends = repeats.as_ref().map(|r| r.ends.clone()).unwrap_or_default();
    menu(button, 180.0, |ui| {
        if Item::new("Does not repeat").checked(repeats.is_none()).show(ui) {
            *repeats = None;
        }
        menu_line(ui);
        for (every, _, label) in UNITS {
            let workdays = repeats.as_ref().is_some_and(is_workdays);
            let on = repeats.as_ref().is_some_and(|r| r.every == every) && !workdays;
            if Item::new(label).checked(on).show(ui) && !on {
                *repeats = Some(Recurrence { ends: ends.clone(), ..Recurrence::new(every) });
            }
            if every == Frequency::Daily && Item::new("Every weekday").checked(workdays).show(ui) {
                let rule = Recurrence::new(Frequency::Weekly);
                *repeats = Some(Recurrence { ends: ends.clone(), weekdays: WORKDAYS.to_vec(), ..rule });
            }
        }
    });
}

fn unit_of(every: Frequency) -> (Frequency, &'static str, &'static str) {
    UNITS.into_iter().find(|u| u.0 == every).unwrap_or(UNITS[0])
}

fn unit(ui: &mut Ui, rule: &mut Recurrence) {
    let name = |unit: &str| if rule.interval > 1 { format!("{unit}s") } else { unit.to_string() };
    let labels = UNITS.map(|(every, unit, _)| (every, name(unit)));
    let label = name(unit_of(rule.every).1);
    select(ui, None, &label, None, 120.0, |ui| {
        for (every, label) in &labels {
            if Item::new(label).checked(*every == rule.every).show(ui) && *every != rule.every {
                let (interval, ends) = (rule.interval, rule.ends.clone());
                *rule = Recurrence { interval, ends, ..Recurrence::new(*every) };
            }
        }
    });
}

fn weekdays(ui: &mut Ui, shell: &Shell, rule: &mut Recurrence, first: Date) {
    let t = theme();
    let mut days = if rule.weekdays.is_empty() { vec![first.weekday()] } else { rule.weekdays.clone() };
    ui.spacing_mut().item_spacing.x = 3.0;
    let mut day = shell.config.first_weekday();
    let mut clicked = false;
    for _ in 0..7 {
        let on = days.contains(&day);
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
        let name = format!("{day:?}");
        response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, &name));
        let (fill, ink) = match (on, response.hovered()) {
            (true, _) => (t.strong, t.on_strong),
            (false, true) => (t.press, t.text),
            (false, false) => (t.hover, t.soft),
        };
        ui.painter().rect_filled(rect, CornerRadius::same(12), fill);
        let letter = Txt::new(name.chars().take(1).collect::<String>()).size(11.5).line(16.0).medium().color(ink);
        let galley = letter.galley(ui, 24.0);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
        focus_ring(ui, &response, rect, 12);
        clicked |= response.clicked();
        if response.clicked() {
            if on { days.retain(|d| *d != day) } else { days.push(day) }
        }
        day = day.next();
    }
    // The last day stays.
    if clicked && !days.is_empty() {
        days.sort_unstable_by_key(|d| d.to_monday_zero_offset());
        rule.weekdays = if days == [first.weekday()] { Vec::new() } else { days };
    }
}

fn month_day(ui: &mut Ui, rule: &mut Recurrence, first: Date) {
    const NTH: [&str; 4] = ["first", "second", "third", "fourth"];
    let weekday = first.strftime("%A").to_string();
    let nth = NTH.get(((first.day() - 1) / 7) as usize);
    let mut choices = vec![(false, false, format!("On day {}", first.day()))];
    if let Some(nth) = nth {
        choices.push((true, false, format!("On the {nth} {weekday}")));
    }
    if first.day() + 7 > first.days_in_month() {
        choices.push((true, true, format!("On the last {weekday}")));
    }
    let same = |by_weekday: bool, last: bool| match (rule.by_weekday, by_weekday) {
        (true, true) => rule.last == last || nth.is_none(),
        (a, b) => a == b,
    };
    let label = choices.iter().find(|(a, b, _)| same(*a, *b)).map_or("On a day", |c| c.2.as_str());
    let mut chosen = None;
    select(ui, None, label, None, 200.0, |ui| {
        for (by_weekday, last, label) in &choices {
            if Item::new(label).checked(same(*by_weekday, *last)).show(ui) {
                chosen = Some((*by_weekday, *last));
            }
        }
    });
    if let Some(chosen) = chosen {
        (rule.by_weekday, rule.last) = chosen;
    }
}

fn ends(ui: &mut Ui, shell: &Shell, rule: &mut Recurrence, first: Date) {
    let name = match rule.ends {
        Ends::Never => "Never",
        Ends::On { .. } => "On a date",
        Ends::After { .. } => "After",
    };
    let mut chosen = None;
    select(ui, None, name, None, 150.0, |ui| {
        if Item::new("Never").checked(rule.ends == Ends::Never).show(ui) {
            chosen = Some(Ends::Never);
        }
        if Item::new("On a date").checked(matches!(rule.ends, Ends::On { .. })).show(ui) {
            chosen = Some(Ends::On { date: add_days(first, 90) });
        }
        if Item::new("After some times").checked(matches!(rule.ends, Ends::After { .. })).show(ui) {
            chosen = Some(Ends::After { count: 10 });
        }
    });
    if let Some(chosen) = chosen
        && std::mem::discriminant(&chosen) != std::mem::discriminant(&rule.ends)
    {
        rule.ends = chosen;
    }
    match &mut rule.ends {
        Ends::Never => {}
        Ends::On { date } => {
            let mut last = Some(*date);
            if date_choice(ui, "calendar", "", &mut last, shell.dates(false)) {
                *date = last.unwrap_or(*date).max(first);
            }
        }
        Ends::After { count } => {
            number(ui, "repeat count", "Number of times", count, 999);
            Txt::detail(if *count == 1 { "time" } else { "times" }).show(ui);
        }
    }
}

/// A small field for a number from 1 to `max`. Anything else that is typed
/// leaves the number as it was.
fn number(ui: &mut Ui, id: &str, name: &str, value: &mut u32, max: u32) {
    let t = theme();
    let field = Field::new(id, "").name(name).size(12.5).width(24.0).bare();
    let (id, typed) = (field.id(), field.id().with("typed"));
    let ctx = ui.ctx().clone();
    let before = ctx.data(|d| d.get_temp::<String>(typed)).filter(|_| ctx.memory(|m| m.has_focus(id)));
    let mut text = before.unwrap_or_else(|| value.to_string());
    let (rect, pill) = ui.allocate_exact_size(vec2(40.0, 26.0), Sense::CLICK);
    if pill.clicked() {
        focus(&ctx, id, &text);
    }
    let line = if ctx.memory(|m| m.has_focus(id)) { t.accent } else { Color32::TRANSPARENT };
    ui.painter().rect(rect, CornerRadius::same(13), t.hover, Stroke::new(1.0, line), StrokeKind::Inside);
    let row = ui.fonts_mut(|f| f.row_height(&REGULAR.at(12.5)));
    let mut inside = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(rect.center(), vec2(24.0, row))));
    inside.spacing_mut().interact_size.y = 0.0;
    field.show(&mut inside, &mut text);
    if let Some(number) = text.trim().parse::<u32>().ok().filter(|n| (1..=max).contains(n)) {
        *value = number;
    }
    ctx.data_mut(|d| d.insert_temp(typed, text));
}
