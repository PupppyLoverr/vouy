use super::month::{Place, day_keys};
use super::{IconBtn, Item, Txt, chip, focused_by_key, menu, menu_field, menu_line, ring_stroke, submitted};
use crate::theme::theme;
use core_model::tasks::{self, PartKind};
use core_model::time;
use eframe::egui;
use egui::{CornerRadius, Id, Popup, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use jiff::civil::{Date, Time, Weekday};

/// The longest time in minutes that a list of ends gives a length for.
const LONGEST: i32 = 10 * 60;

/// What a date menu needs to know.
#[derive(Clone, Copy)]
pub struct Choice {
    pub today: Date,
    pub first: Weekday,
    /// Offers "No date".
    pub none: bool,
}

/// A chip with a date. The menu takes typed text like "next friday", the usual
/// choices and a month to pick from. Returns true when the date changed.
pub fn date_choice(ui: &mut Ui, icon: &str, empty: &str, value: &mut Option<Date>, choice: Choice) -> bool {
    let label = value.map_or_else(|| empty.to_string(), |d| time::friendly_date(d, choice.today));
    let popup = ui.next_auto_id().with("popup");
    let open = Popup::is_id_open(ui.ctx(), popup);
    let response = chip(ui, Some(icon), &label, None, open);
    let picked = date_menu(&response, *value, choice.none && value.is_some(), choice);
    let changed = picked.is_some_and(|date| date != *value);
    if let Some(date) = picked {
        *value = date;
    }
    changed
}

/// When something is planned. The empty one has no day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub day: Option<Date>,
    pub time: Option<Time>,
    pub minutes: Option<u32>,
    pub evening: bool,
    pub someday: bool,
}

impl Plan {
    pub fn on(day: Date) -> Self {
        Self { day: Some(day), ..Self::default() }
    }

    fn is_empty(&self) -> bool {
        self.day.is_none() && !self.someday
    }

    /// The day in words, and the hour and the length after it.
    fn words(&self, twelve: bool) -> (String, String) {
        let day = match self.day {
            _ if self.someday => "Someday".into(),
            Some(day) => day.strftime("%A %-d %B").to_string(),
            None => String::new(),
        };
        let time = self.time.map(|time| clock_text(time, twelve));
        let evening = (self.evening && time.is_none()).then(|| "evening".to_string());
        let length = self.minutes.map(length_text);
        (day, time.or(evening).into_iter().chain(length).collect::<Vec<_>>().join(", "))
    }
}

/// The menu of `date_choice` on any button. `none` offers "No day". Returns
/// what was chosen.
pub fn date_menu(opener: &Response, value: Option<Date>, none: bool, choice: Choice) -> Option<Option<Date>> {
    let now = Plan { day: value, ..Plan::default() };
    when_menu(opener, now, choice, none, None).map(|plan| plan.day)
}

/// The menu for the planned day, which can also have an hour, a length, the
/// evening and someday. The empty plan is "No day".
pub fn plan_menu(opener: &Response, now: Plan, choice: Choice, twelve: bool) -> Option<Plan> {
    when_menu(opener, now, choice, !now.is_empty(), Some(twelve))
}

/// `plan` is there for the planned day, and says how hours are written.
fn when_menu(opener: &Response, now: Plan, choice: Choice, none: bool, plan: Option<bool>) -> Option<Plan> {
    let ctx = opener.ctx.clone();
    let popup = opener.id.with("popup");
    let (typed, days) = (popup.with("typed"), popup.with("days"));
    if opener.clicked() {
        ctx.data_mut(|d| {
            d.remove::<String>(typed);
            d.insert_temp(days, Place::at(now.day.unwrap_or(choice.today)));
        });
    }
    let mut picked = None;
    menu(opener, 242.0, |ui| {
        let mut text = ctx.data_mut(|d| d.get_temp::<String>(typed)).unwrap_or_default();
        let field = menu_field(ui, typed, "Type a date", &mut text);
        let found = readings(&text, choice, plan.is_some());
        if submitted(ui, &field)
            && let Some(first) = found.first()
        {
            picked = Some(*first);
            ui.close();
        }
        // A day alone keeps the hour that was there.
        let on = |day: Date| Plan { day: Some(day), someday: false, evening: false, ..now };
        if text.trim().is_empty() {
            let week = time::add_days(time::week_start(choice.today, choice.first), 7);
            let tomorrow = time::add_days(choice.today, 1);
            for (name, icon, day) in
                [("Today", "today", choice.today), ("Tomorrow", "arrow-right", tomorrow), ("Next week", "week", week)]
            {
                if Item::new(name).icon(icon).keys(day.strftime("%a").to_string()).show(ui) {
                    picked = Some(on(day));
                }
            }
        } else {
            for plan_read in &found {
                let (day, rest) = plan_read.words(plan.unwrap_or(false));
                if Item::new(&day).keys(rest).show(ui) {
                    picked = Some(*plan_read);
                }
            }
            if found.is_empty() {
                super::menu_title(ui, "No day is meant by this.");
            }
        }
        ctx.data_mut(|d| d.insert_temp(typed, text));
        menu_line(ui);
        let mut place = ctx.data(|d| d.get_temp(days)).unwrap_or(Place::at(now.day.unwrap_or(choice.today)));
        let grid = grid(ui, days.with("grid"), &mut place, choice, now.day, |_| 0);
        ctx.data_mut(|d| d.insert_temp(days, place));
        if super::menu::left_field(ui) {
            grid.0.request_focus();
        }
        if let Some(day) = grid.1 {
            picked = Some(on(day));
            ui.close();
        }
        if plan.is_none() && !none {
            ui.add_space(5.0);
            return;
        }
        menu_line(ui);
        if plan.is_some() {
            if Item::new("This evening").icon("evening").checked(now.evening).show(ui) {
                picked = Some(Plan { evening: true, time: None, ..on(choice.today) });
            }
            if Item::new("Someday").icon("someday").checked(now.someday).show(ui) {
                picked = Some(Plan { someday: true, minutes: now.minutes, ..Plan::default() });
            }
        }
        if none && Item::new("No day").icon("close").show(ui) {
            picked = Some(Plan { minutes: now.minutes, ..Plan::default() });
        }
    });
    picked
}

/// What typed words can mean, the most likely first, at most three.
fn readings(text: &str, choice: Choice, plan: bool) -> Vec<Plan> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let whole = |words: &[&str]| tasks::parse_date(words, choice.today).filter(|(_, used)| *used == words.len());
    let names_weekday = words.iter().any(|word| {
        let word = word.to_lowercase();
        let short = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].iter().any(|day| word.starts_with(day));
        short && whole(&[word.as_str()]).is_some()
    });
    let now = time::local_now();
    let first = if plan {
        let read = tasks::parse_quick(text, now);
        let read_words: usize = read.parts.iter().map(|part| text[part.range.clone()].split_whitespace().count()).sum();
        let is_when = |kind| !matches!(kind, PartKind::Tag | PartKind::Project | PartKind::Priority);
        if read_words < words.len() || !read.parts.iter().all(|part| is_when(part.kind)) {
            return Vec::new();
        }
        Plan {
            day: read.start.or(read.due),
            time: read.at,
            minutes: read.minutes,
            evening: read.evening,
            someday: read.someday,
        }
    } else {
        whole(&words).map(|(day, _)| Plan::on(day)).unwrap_or_default()
    };
    let Some(day) = first.day else { return if first.someday { vec![first] } else { Vec::new() } };
    let later = |days| Plan { day: Some(time::add_days(day, days)), ..first };
    let has_day = words
        .iter()
        .enumerate()
        .any(|(i, _)| (1..=4).any(|n| words.get(i..i + n).is_some_and(|words| whole(words).is_some())));
    match (names_weekday, has_day) {
        (true, _) => vec![first, later(7)],
        (_, false) if first.time.is_some() => vec![first, later(1)],
        _ => vec![first],
    }
}

/// A month to pick from. `dots` says how many things a day has. Returns the day
/// that was chosen. For the keyboard it is one stop, like the small month.
pub fn day_grid(
    ui: &mut Ui,
    month: &mut Date,
    choice: Choice,
    selected: Option<Date>,
    dots: impl Fn(Date) -> usize,
) -> Option<Date> {
    let id = ui.scope_id().with("days");
    let start = Place { month: *month, day: selected.unwrap_or(choice.today) };
    let mut place = Place { month: *month, ..ui.data(|d| d.get_temp(id)).unwrap_or(start) };
    let picked = grid(ui, id, &mut place, choice, selected, dots).1;
    ui.data_mut(|d| d.insert_temp(id, place));
    *month = place.month;
    picked
}

fn grid(
    ui: &mut Ui,
    id: Id,
    place: &mut Place,
    choice: Choice,
    selected: Option<Date>,
    dots: impl Fn(Date) -> usize,
) -> (Response, Option<Date>) {
    const CELL: f32 = 26.0;
    let t = theme();
    let width = ui.available_width();
    let (_, rect) = ui.allocate_space(vec2(width, 32.0 + CELL * 6.0));
    let whole = ui.interact(rect, id.with("whole"), Sense::focusable_noninteractive());
    let mut picked = if whole.has_focus() { day_keys(ui, whole.id, place, choice.today) } else { None };
    let head = Rect::from_min_size(rect.min + vec2(8.0, 0.0), vec2(width - 12.0, 28.0));
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(head).id_salt(id).layout(*ui.layout()));
    bar.horizontal(|ui| {
        ui.set_min_height(28.0);
        Txt::control(place.month.strftime("%B %Y").to_string()).show(ui);
        super::right(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if IconBtn::new("chevron-right", "Next month").small().show(ui).clicked() {
                place.month = place.month.last_of_month().tomorrow().unwrap_or(place.month);
            }
            if IconBtn::new("chevron-left", "Previous month").small().show(ui).clicked() {
                place.month = place.month.yesterday().map_or(place.month, Date::first_of_month);
            }
        });
    });
    let start = time::week_start(place.month.first_of_month(), choice.first);
    let cell = vec2(width / 7.0, CELL);
    let keyed = focused_by_key(&whole) || whole.has_focus();
    for i in 0..42 {
        let date = time::add_days(start, i);
        let at = rect.min + vec2(cell.x * (i % 7) as f32, 32.0 + cell.y * (i / 7) as f32);
        let area = Rect::from_min_size(at, cell);
        let response = ui.interact(area, id.with(i), Sense::CLICK);
        let (on, today) = (selected == Some(date), date == choice.today);
        let name = date.strftime("%A %-d %B %Y").to_string();
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
        let mark = Rect::from_center_size(area.center(), vec2(24.0, 22.0));
        let ink = match (today, date.first_of_month() == place.month) {
            (true, _) => t.on_accent,
            (_, true) => t.text,
            _ => t.faint,
        };
        let fill = if today { t.accent } else { super::touch(&response) };
        ui.painter().rect_filled(mark, CornerRadius::same(5), fill);
        let keyed = keyed && place.day == date;
        if on || keyed {
            let line = if keyed { ring_stroke() } else { Stroke::new(1.5, t.text) };
            ui.painter().rect_stroke(mark, CornerRadius::same(5), line, StrokeKind::Outside);
        }
        let text = super::digits(date.day().to_string(), 12.5, crate::fonts::REGULAR).line(16.0).color(ink);
        let text = if today || on { text.medium() } else { text }.galley(ui, cell.x);
        ui.painter().galley(area.center() - text.size() / 2.0, text, ink);
        let count = dots(date).min(2);
        for i in 0..count {
            let x = 4.0 * (i as f32 - (count as f32 - 1.0) / 2.0);
            let ink = if today { t.on_accent } else { t.muted };
            ui.painter().circle_filled(area.center() + vec2(x, 8.5), 1.3, ink);
        }
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            picked = Some(date);
        }
    }
    let words = place.day.strftime("%A %-d %B %Y").to_string();
    ui.ctx().accesskit_node_builder(whole.id, |node| {
        node.set_role(egui::accesskit::Role::Group);
        node.set_label("Days");
        node.set_value(words.as_str());
    });
    if let Some(day) = picked {
        place.day = day;
    }
    (whole, picked)
}

/// "Today", a weekday of three letters up to six days away, or "24 Nov".
pub fn short_day(date: Date, today: Date) -> String {
    match today.until(date).map_or(i32::MAX, |s| s.get_days()) {
        0 => "Today".into(),
        -6..=6 => date.strftime("%a").to_string(),
        _ => date.strftime("%-d %b").to_string(),
    }
}

/// Reads "9", "930", "9:30", "9pm" or "21.15".
pub fn parse_clock(text: &str) -> Option<Time> {
    let text = text.trim().to_lowercase();
    let (body, half) = match text.strip_suffix("pm").or_else(|| text.strip_suffix('p')) {
        Some(rest) => (rest, Some(true)),
        None => match text.strip_suffix("am").or_else(|| text.strip_suffix('a')) {
            Some(rest) => (rest, Some(false)),
            None => (text.as_str(), None),
        },
    };
    let body = body.trim();
    let (hour, minute) = match body.split_once([':', '.', 'h']) {
        Some((h, "")) => (h, "0"),
        Some((h, m)) if m.len() == 2 => (h, m),
        Some(_) => return None,
        None if body.is_ascii() && body.len() > 2 => body.split_at(body.len() - 2),
        None => (body, "0"),
    };
    let digits = |s: &str| (!s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse());
    let (mut hour, minute): (i8, i8) = (digits(hour)?.ok()?, digits(minute)?.ok()?);
    if let Some(afternoon) = half {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if afternoon { 12 } else { 0 };
    }
    Time::new(hour, minute, 0, 0).ok()
}

pub fn clock_text(time: Time, twelve: bool) -> String {
    if !twelve {
        return time.strftime("%H:%M").to_string();
    }
    let half = if time.hour() < 12 { "am" } else { "pm" };
    let hour = (time.hour() + 11) % 12 + 1;
    if time.minute() == 0 { format!("{hour} {half}") } else { format!("{hour}:{:02} {half}", time.minute()) }
}

fn minute_of(time: Time) -> i32 {
    i32::from(time.hour()) * 60 + i32::from(time.minute())
}

/// The half hours a menu offers, with the minutes since `after`. What begins
/// in the evening can end after midnight.
fn half_hours(after: Option<Time>) -> Vec<(Time, Option<i32>)> {
    let first = after.map_or(0, minute_of);
    (0..96)
        .map(|slot| (slot * 30, slot * 30 - first))
        .filter(|(minute, length)| match after {
            Some(_) => *length > 0 && (*minute < 24 * 60 || *length <= LONGEST),
            None => *minute < 24 * 60,
        })
        .map(|(minute, length)| {
            let time = Time::constant((minute / 60 % 24) as i8, (minute % 60) as i8, 0, 0);
            (time, after.map(|_| length).filter(|l| *l <= LONGEST))
        })
        .collect()
}

/// "45 min", "1 h" or "1 h 30".
pub fn length_text(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

/// Reads "50", "50m", "1h20", "1:20" or "1.5h" as minutes.
pub fn parse_length(text: &str) -> Option<u32> {
    let text: String = text.to_lowercase().split_whitespace().collect();
    let text = text.trim_end_matches("utes").trim_end_matches("in");
    let number = |s: &str| s.parse::<u32>().ok().filter(|_| s.bytes().all(|b| b.is_ascii_digit()));
    let minutes = match text.split_once(['h', ':']) {
        Some((hours, "" | "ours" | "our" | "rs" | "r")) => {
            let hours: f32 = hours.replace(',', ".").parse().ok().filter(|h: &f32| h.is_finite() && *h >= 0.0)?;
            (hours * 60.0).round() as u32
        }
        Some((hours, rest)) => {
            let rest = number(rest.trim_end_matches('m')).filter(|m| *m < 60)?;
            number(hours)?.checked_mul(60)? + rest
        }
        None => number(text.trim_end_matches('m'))?,
    };
    (1..=24 * 60).contains(&minutes).then_some(minutes)
}

/// How long something takes, on any button. `None` inside is "No length".
pub fn length_menu(opener: &Response, now: Option<u32>) -> Option<Option<u32>> {
    let ctx = opener.ctx.clone();
    let typed = opener.id.with("popup").with("typed");
    if opener.clicked() {
        ctx.data_mut(|d| d.remove::<String>(typed));
    }
    let mut picked = None;
    menu(opener, 180.0, |ui| {
        let mut text = ctx.data_mut(|d| d.get_temp::<String>(typed)).unwrap_or_default();
        let field = menu_field(ui, typed, "Type a length", &mut text);
        let read = parse_length(&text);
        if submitted(ui, &field) && read.is_some() {
            picked = Some(read);
            ui.close();
        }
        if text.trim().is_empty() {
            for minutes in [5, 10, 15, 25, 30, 45, 60, 90, 120, 180] {
                if Item::new(&length_text(minutes)).checked(now == Some(minutes)).show(ui) {
                    picked = Some(Some(minutes));
                }
            }
        } else if let Some(minutes) = read {
            if Item::new(&length_text(minutes)).show(ui) {
                picked = Some(Some(minutes));
            }
        } else {
            super::menu_title(ui, "No length is meant by this.");
        }
        ctx.data_mut(|d| d.insert_temp(typed, text));
        if now.is_some() {
            menu_line(ui);
            if Item::new("No length").icon("close").show(ui) {
                picked = Some(None);
            }
        }
    });
    picked
}

/// The times of a day on any button. `after` lists how long each choice would
/// last. Returns true when the time changed.
pub fn time_menu(response: &Response, name: &str, value: &mut Time, twelve: bool, after: Option<Time>) -> bool {
    let before = *value;
    let typed = response.id.with("popup").with("typed");
    let ctx = response.ctx.clone();
    ctx.accesskit_node_builder(response.id, |node| node.set_description(name));
    if response.clicked() {
        ctx.data_mut(|d| d.remove::<String>(typed));
    }
    menu(response, 168.0, |ui| {
        let mut text = ctx.data_mut(|d| d.get_temp::<String>(typed)).unwrap_or_default();
        let field = menu_field(ui, typed, "Type a time", &mut text);
        ui.ctx().accesskit_node_builder(field.id, |node| node.set_label(name));
        if submitted(ui, &field)
            && let Some(time) = parse_clock(&text)
        {
            *value = time;
            ui.close();
        }
        ctx.data_mut(|d| d.insert_temp(typed, text));
        let times = half_hours(after);
        let mut list = egui::ScrollArea::vertical().max_height(220.0).content_margin(super::RING);
        if response.clicked() {
            let row = super::MENU_ROW + ui.spacing().item_spacing.y;
            let place = |time: Time| (minute_of(time) - after.map_or(0, minute_of)).rem_euclid(24 * 60);
            let shown = times.iter().rposition(|(time, _)| place(*time) <= place(before)).unwrap_or(0);
            list = list.vertical_scroll_offset((shown as f32 - 3.0).max(0.0) * row);
        }
        list.show(ui, |ui| {
            for (time, length) in times {
                let label = clock_text(time, twelve);
                let mut item = Item::new(&label).checked(time == *value);
                if let Some(length) = length {
                    item = item.keys(length_text(length.max(0) as u32));
                }
                if item.show(ui) {
                    *value = time;
                }
            }
        });
    });
    *value != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{date, time as at};

    #[test]
    fn ends_are_offered_with_their_right_length() {
        let list = |from: Time| {
            let text =
                |(time, length): (Time, Option<i32>)| (clock_text(time, false), length.map(|l| length_text(l as u32)));
            half_hours(Some(from)).into_iter().map(text).collect::<Vec<_>>()
        };
        let is = |at: &str, length: &str| (at.to_owned(), Some(length.to_owned()));
        let early = list(at(9, 15, 0, 0));
        assert_eq!(
            early[..4],
            [is("09:30", "15 min"), is("10:00", "45 min"), is("10:30", "1 h 15"), is("11:00", "1 h 45")]
        );
        assert_eq!(early.last(), Some(&("23:30".to_owned(), None)));
        let late = list(at(22, 30, 0, 0));
        assert_eq!(late[..4], [is("23:00", "30 min"), is("23:30", "1 h"), is("00:00", "1 h 30"), is("00:30", "2 h")]);
        assert_eq!(late.last(), Some(&is("08:30", "10 h")));
        assert_eq!(half_hours(None).len(), 48);
    }

    #[test]
    fn reads_the_ways_people_write_a_time() {
        for (text, hour, minute) in [
            ("9", 9, 0),
            ("09:30", 9, 30),
            ("930", 9, 30),
            ("1745", 17, 45),
            ("9pm", 21, 0),
            ("9:15 pm", 21, 15),
            ("12am", 0, 0),
            ("12 pm", 12, 0),
            ("21.15", 21, 15),
            ("7h", 7, 0),
        ] {
            assert_eq!(parse_clock(text), Some(at(hour, minute, 0, 0)), "{text}");
        }
        for text in ["", "25", "9:7", "13pm", "0am", "9:60", "noon", "99999", "é9"] {
            assert_eq!(parse_clock(text), None, "{text}");
        }
    }

    #[test]
    fn short_days_are_words_near_today() {
        let today = date(2026, 11, 18);
        for (day, text) in [
            (date(2026, 11, 18), "Today"),
            (date(2026, 11, 19), "Thu"),
            (date(2026, 11, 24), "Tue"),
            (date(2026, 11, 25), "25 Nov"),
            (date(2026, 11, 12), "Thu"),
            (date(2026, 11, 11), "11 Nov"),
        ] {
            assert_eq!(short_day(day, today), text);
        }
    }

    #[test]
    fn reads_and_writes_lengths() {
        for (text, minutes) in [
            ("50", 50),
            ("50m", 50),
            ("50 min", 50),
            ("1h20", 80),
            ("1h 20m", 80),
            ("1:20", 80),
            ("1.5h", 90),
            ("2 hours", 120),
            ("1 h", 60),
        ] {
            assert_eq!(parse_length(text), Some(minutes), "{text}");
            assert_eq!(parse_length(&length_text(minutes)), Some(minutes), "{text}");
        }
        for text in ["", "0", "h", "1h75", "long", "-5", "99999", "é"] {
            assert_eq!(parse_length(text), None, "{text}");
        }
        assert_eq!([5, 60, 65, 90].map(length_text), ["5 min", "1 h", "1 h 05", "1 h 30"]);
    }

    #[test]
    fn typed_days_have_their_readings() {
        let today = date(2026, 11, 18);
        let choice = Choice { today, first: Weekday::Monday, none: true };
        let days = |text: &str| readings(text, choice, false).iter().filter_map(|p| p.day).collect::<Vec<_>>();
        assert_eq!(days("fri"), [date(2026, 11, 20), date(2026, 11, 27)]);
        assert_eq!(days("tomorrow"), [date(2026, 11, 19)]);
        assert_eq!(days("nothing"), []);
        assert_eq!(days(""), []);
        assert_eq!(readings("someday", choice, false), []);
    }

    #[test]
    fn a_plan_can_have_an_hour_and_a_length() {
        let today = time::local_now().date();
        let choice = Choice { today, first: Weekday::Monday, none: true };
        let read = readings("tomorrow 14:00 30m", choice, true);
        let day = Some(core_model::time::add_days(today, 1));
        let at = Some(jiff::civil::time(14, 0, 0, 0));
        assert_eq!(read, [Plan { day, time: at, minutes: Some(30), ..Plan::default() }]);
        assert_eq!(read[0].words(false).1, "14:00, 30 min");
        assert_eq!(readings("fri 3pm", choice, true).len(), 2);
        assert_eq!(readings("someday", choice, true), [Plan { someday: true, ..Plan::default() }]);
        assert_eq!(readings("call Ines fri", choice, true), []);
    }

    #[test]
    fn writes_times_both_ways() {
        assert_eq!(clock_text(at(0, 0, 0, 0), true), "12 am");
        assert_eq!(clock_text(at(12, 5, 0, 0), true), "12:05 pm");
        assert_eq!(clock_text(at(9, 5, 0, 0), false), "09:05");
    }
}
