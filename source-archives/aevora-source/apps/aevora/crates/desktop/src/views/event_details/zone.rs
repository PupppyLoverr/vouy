//! The time zone of an event, and its times on this computer.

use super::rows;
use crate::kit::{Field, Item, RING, Txt, clock_text, focus_ring, menu, submitted};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::calendar::When;
use core_model::time;
use eframe::egui;
use egui::{Color32, Role, ScrollArea, Sense, Ui, WidgetInfo, vec2};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use std::sync::{Arc, OnceLock};

/// Shows the zone when it is not the one of this computer, or when asked for.
pub fn show(ui: &mut Ui, shell: &Shell, when: &mut When, open: bool) {
    if !is_shown(when, open) {
        return;
    }
    let here = time::zone_name(&time::local_zone());
    if let When::Time { zone, .. } = when {
        rows::row(ui, "globe", "Zone", |ui, whole| {
            let left = whole.min.x + rows::OUT + rows::VALUES;
            let (button, _) = rows::value(ui, "zone", whole, left, &city(zone), rows::Look::default());
            let button = button.on_hover_text(zone.as_str());
            if let Some(chosen) = choose(&button, zone, &here) {
                *zone = chosen;
            }
        });
    }
    if let Some(text) = times_here(shell, when) {
        note(ui, &text);
    }
}

/// A line of small words under a value.
pub fn note(ui: &mut Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.add_space(rows::VALUES);
        Txt::label(text).lines(3).show(ui);
    });
    ui.add_space(6.0);
}

fn is_shown(when: &When, open: bool) -> bool {
    let When::Time { zone, .. } = when else { return false };
    open || *zone != time::zone_name(&time::local_zone())
}

/// The button that shows the line for the zone, while there is none.
pub fn offer(ui: &mut Ui, when: &When, open: bool) -> bool {
    if when.is_all_day() || is_shown(when, open) {
        return false;
    }
    let galley = Txt::detail("Time zone").color(Color32::PLACEHOLDER).galley(ui, 200.0);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Time zone"));
    let color = if response.hovered() { theme().text } else { theme().faint };
    ui.painter().galley(rect.min, galley, color);
    focus_ring(ui, &response, rect.expand2(vec2(4.0, 1.0)), 6);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// "Here: 09:00 – 10:00", when the clock of this computer shows another time.
fn times_here(shell: &Shell, when: &When) -> Option<String> {
    let twelve = shell.config.twelve_hour;
    let (start, end) = when.span(&time::local_zone())?;
    let (there, _) = when.span(&when.zone())?;
    if start.datetime() == there.datetime() {
        return None;
    }
    let clock = |at: &jiff::ZonedDateTime| clock_text(at.time(), twelve);
    let day = match start.date() == there.date() {
        true => String::new(),
        false => format!("{}, ", start.strftime("%a %-d %b")),
    };
    Some(format!("Here: {day}{} – {}", clock(&start), clock(&end)))
}

pub fn city(zone: &str) -> String {
    zone.rsplit('/').next().unwrap_or(zone).replace('_', " ")
}

/// A menu with all zones. Returns the one that was chosen.
pub fn choose(button: &egui::Response, zone: &str, here: &str) -> Option<String> {
    if button.clicked() {
        button.ctx.data_mut(|d| d.remove::<String>(typed(button.id)));
    }
    menu(button, 252.0, |ui| list(ui, button.id, zone, here)).flatten()
}

fn typed(id: egui::Id) -> egui::Id {
    id.with("zone search")
}

/// The zones with a field to search them. Part of a menu.
pub fn list(ui: &mut Ui, id: egui::Id, zone: &str, here: &str) -> Option<String> {
    let (ctx, typed) = (ui.ctx().clone(), typed(id));
    let field = Field::new(typed, "Search a city or region").icon("search").lined();
    let mut chosen = None;
    let mut text = ctx.data(|d| d.get_temp::<String>(typed)).unwrap_or_default();
    let id = field.id();
    let response = field.show(ui, &mut text);
    let enter = submitted(ui, &response);
    if ctx.memory(|m| m.focused()).is_none() {
        crate::kit::focus(&ctx, id, &text);
    }
    let found = matching(&text, here);
    if enter && let Some(first) = found.first() {
        chosen = Some(first.to_string());
        ui.close();
    }
    ctx.data_mut(|d| d.insert_temp(typed, text));
    ui.add_space(4.0);
    if found.is_empty() {
        ui.add_space(6.0);
        Txt::new("No zone has this name.").size(12.5).muted().show(ui);
        ui.add_space(6.0);
    }
    let area = ScrollArea::vertical().max_height(232.0).content_margin(RING);
    area.show_rows(ui, 29.0, found.len(), |ui, rows| {
        for name in &found[rows] {
            if Item::new(&city(name)).keys(ahead(name, here)).checked(*name == zone).show(ui) {
                chosen = Some(name.to_string());
            }
        }
    });
    chosen
}

/// Large cities, from west to east. They come before the others.
const COMMON: [&str; 20] = [
    "America/Los_Angeles",
    "America/Denver",
    "America/Chicago",
    "America/New_York",
    "America/Sao_Paulo",
    "UTC",
    "Europe/London",
    "Europe/Lisbon",
    "Europe/Paris",
    "Europe/Berlin",
    "Europe/Athens",
    "Africa/Cairo",
    "Africa/Johannesburg",
    "Europe/Istanbul",
    "Asia/Dubai",
    "Asia/Kolkata",
    "Asia/Singapore",
    "Asia/Shanghai",
    "Asia/Tokyo",
    "Australia/Sydney",
];

/// Zones whose name holds every word that was typed. The one of this computer
/// comes first, then the common ones, then the rest by city.
fn matching<'a>(text: &str, here: &'a str) -> Vec<&'a str> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(String::from).collect();
    let fits = |name: &str| {
        let name = name.to_lowercase().replace('_', " ");
        words.iter().all(|w| name.contains(w))
    };
    let rest = names().iter().map(String::as_str).filter(|n| *n != here);
    let common = COMMON.into_iter().filter(|n| *n != here);
    let rest = rest.filter(|n| !COMMON.contains(n));
    std::iter::once(here).chain(common).chain(rest).filter(|n| fits(n)).collect()
}

fn names() -> &'static [String] {
    static NAMES: OnceLock<Arc<[String]>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let is_place = |name: &String| {
            let area = name.split('/').next().unwrap_or_default();
            let areas = [
                "Africa",
                "America",
                "Antarctica",
                "Arctic",
                "Asia",
                "Atlantic",
                "Australia",
                "Europe",
                "Indian",
                "Pacific",
            ];
            name == "UTC" || (name.contains('/') && areas.contains(&area))
        };
        let mut names: Vec<String> = jiff::tz::db().available().map(|n| n.to_string()).filter(is_place).collect();
        names.sort_by_cached_key(|name| (city(name), name.clone()));
        // A city can have an old name beside its present one.
        names.dedup_by(|a, b| city(a) == city(b) && a.split('/').next() == b.split('/').next());
        names.into()
    })
}

/// How far the clocks of a zone are from those here today: "+5 h 30".
fn ahead(zone: &str, here: &str) -> String {
    let now = Timestamp::now();
    let of = |zone: &str| TimeZone::get(zone).map_or(0, |z| z.to_offset(now).seconds());
    let minutes = (of(zone) - of(here)) / 60;
    let sign = if minutes < 0 { '−' } else { '+' };
    match (minutes.abs() / 60, minutes.abs() % 60) {
        (0, 0) => "Same time".into(),
        (hours, 0) => format!("{sign}{hours} h"),
        (hours, rest) => format!("{sign}{hours} h {rest:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_zone_by_any_part_of_its_name() {
        assert!(names().len() > 300, "{}", names().len());
        assert_eq!(matching("new york", "Europe/Berlin"), ["America/New_York"]);
        assert_eq!(matching("york america", "Europe/Berlin"), ["America/New_York"]);
        assert_eq!(matching("", "Europe/Berlin")[0], "Europe/Berlin");
        assert_eq!(matching("berlin", "Europe/Berlin"), ["Europe/Berlin"]);
        assert!(matching("nowhere at all", "Europe/Berlin").is_empty());
        assert_eq!(city("America/Argentina/Buenos_Aires"), "Buenos Aires");
        assert_eq!(ahead("Asia/Kolkata", "UTC"), "+5 h 30");
        assert_eq!(ahead("UTC", "Asia/Tokyo"), "−9 h");
        assert_eq!(ahead("Asia/Tokyo", "Asia/Tokyo"), "Same time");
    }

    #[test]
    fn the_list_begins_here_and_goes_on_with_common_cities() {
        let all = matching("", "Etc/UTC");
        assert_eq!(all[..3], ["Etc/UTC", "America/Los_Angeles", "America/Denver"]);
        let rest: Vec<String> = all[1 + COMMON.len()..].iter().map(|name| city(name)).collect();
        assert!(rest.is_sorted(), "by city, not by continent");
        assert_eq!(all.iter().filter(|name| city(name) == "Buenos Aires").count(), 1);
        for name in COMMON {
            assert!(TimeZone::get(name).is_ok(), "{name}");
        }
    }
}
