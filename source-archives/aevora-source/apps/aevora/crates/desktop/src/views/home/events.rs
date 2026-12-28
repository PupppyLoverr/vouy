//! The events of a day in a quiet panel over the tasks.

use crate::icons;
use crate::kit::{Btn, IconBtn, Txt, clock_text, digits, focus_ring, tooltip, touch};
use crate::parts::{agenda, last_day, named, open_event};
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::calendar::Occurrence;
use eframe::egui;
use egui::{CornerRadius, Layout, OpenUrl, Rect, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::civil::Date;

const ROW: f32 = 30.0;
const MOST: usize = 5;

/// The events of the day. Those of today that are over are left out.
pub fn events_of(shell: &Shell, day: Date) -> Vec<Occurrence> {
    let mut all = agenda(shell, day, day);
    all.retain(|event| day != shell.today || event.end.timestamp() > shell.now || event.end == event.start);
    all.sort_by_key(|event| (!whole(event, day), event.start.timestamp()));
    all
}

fn whole(event: &Occurrence, day: Date) -> bool {
    event.all_day || event.start.date() < day && last_day(event) > day
}

pub fn show(ui: &mut Ui, shell: &mut Shell, day: Date, narrow: bool) {
    let events = events_of(shell, day);
    if events.is_empty() {
        return;
    }
    let more = if events.len() > MOST { events.len() - MOST } else { 0 };
    let rows = events.len().min(MOST) + usize::from(more > 0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * ROW + 12.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(9), theme().field);
    let first = Rect::from_min_size(rect.min + vec2(4.0, 6.0), vec2(rect.width() - 8.0, ROW));
    let place = |i: usize| first.translate(vec2(0.0, i as f32 * ROW));
    // Only the next one says how soon it is.
    let next =
        events.iter().find(|e| !whole(e, day) && e.start.timestamp() > shell.now).map(|e| (e.event.clone(), e.key));
    for (i, event) in events.iter().take(MOST).enumerate() {
        let is_next = next.as_ref().is_some_and(|(id, key)| *id == event.event && *key == event.key);
        row(ui, shell, event, day, place(i), is_next, narrow);
    }
    if more > 0 {
        let rect = place(MOST);
        let words = format!("{more} more");
        let response = ui.interact(rect, ui.scope_id().with("more events"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{words} events in the calendar")));
        ui.painter().rect_filled(rect, CornerRadius::same(7), touch(&response));
        focus_ring(ui, &response, rect, 7);
        Txt::detail(words).muted().paint_in(ui, rect.with_min_x(rect.min.x + 73.0));
        if response.clicked() {
            shell.seek_day = Some(day);
            shell.run(Cmd::Go(Route::Calendar));
        }
    }
    ui.add_space(6.0);
}

/// "Now, until 11:30" or "in 25 min", and whether it runs.
fn state(shell: &Shell, event: &Occurrence, day: Date, is_next: bool, narrow: bool) -> Option<(String, bool)> {
    if day != shell.today || whole(event, day) {
        return None;
    }
    let until = (event.start.timestamp().as_second() - shell.now.as_second()).div_euclid(60);
    if event.start.timestamp() <= shell.now {
        let end = clock_text(event.end.time(), shell.config.twelve_hour);
        return (event.end.timestamp() > shell.now)
            .then(|| (if narrow { "Now".into() } else { format!("Now, until {end}") }, true));
    }
    (is_next && until < 60).then(|| (format!("in {} min", until + 1), false))
}

fn row(ui: &mut Ui, shell: &mut Shell, event: &Occurrence, day: Date, rect: Rect, is_next: bool, narrow: bool) {
    let t = theme();
    let twelve = shell.config.twelve_hour;
    let title = named(&event.title);
    let id = ui.scope_id().with(("event", event.event.as_str(), event.key.to_string()));
    let response = ui.interact(rect, id, Sense::click());
    let from = match () {
        _ if whole(event, day) => "All day".to_string(),
        _ if event.start.date() < day => format!("to {}", clock_text(event.end.time(), twelve)),
        _ => clock_text(event.start.time(), twelve),
    };
    let state = state(shell, event, day, is_next, narrow);
    let selected = shell.peek.as_ref().is_some_and(|p| p.id == event.event) && shell.peek_day == Some(event.key);
    response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, title));
    let facts = [Some(from.clone()), state.as_ref().map(|s| s.0.clone())];
    let place = event.location.trim();
    let place = if place.starts_with("https://") || place.starts_with("http://") { "" } else { place };
    let facts: Vec<String> =
        facts.into_iter().flatten().chain((!place.is_empty()).then(|| place.to_string())).collect();
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(facts.join(", ")));
    let fill = if selected { t.selected } else { touch(&response) };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    focus_ring(ui, &response, rect, 7);
    let y = rect.center().y;
    let bar = Rect::from_center_size(pos2(rect.min.x + 11.5, y), vec2(3.0, 14.0));
    ui.painter().rect_filled(bar, CornerRadius::same(2), t.tint(event.color).solid);
    let time = digits(from, 13.0, crate::fonts::REGULAR).line(20.0).muted();
    let wide = time.galley(ui, 120.0).size().x;
    let column = if twelve { 62.0 } else { 50.0 };
    time.paint_in(ui, rect.with_min_x(rect.min.x + 23.0));
    let mut x = rect.min.x + 23.0 + wide.max(column - 10.0) + 10.0;

    let mut end = rect.max.x - 6.0;
    if let Some(link) = link_of(shell, event) {
        let host = link.split("://").nth(1).unwrap_or("").split(['/', '?']).next().unwrap_or("").to_string();
        let button = Btn::secondary("Open link").icon("external").small();
        let width = if narrow { 28.0 } else { button.width(ui) };
        let place = Rect::from_min_max(pos2(end - width, rect.min.y), pos2(end, rect.max.y));
        let layout = Layout::right_to_left(egui::Align::Center);
        let builder = UiBuilder::new().id_salt(("link", event.event.as_str())).max_rect(place).layout(layout);
        let mut child = ui.new_child(builder);
        let open = if narrow {
            IconBtn::new("external", "Open link").small().show(&mut child)
        } else {
            tooltip(button.show(&mut child), &host, "")
        };
        if open.clicked() {
            ui.ctx().open_url(OpenUrl::new_tab(link));
        }
        end -= width + 10.0;
    }
    let room = |x: f32| Rect::from_min_max(pos2(x, rect.min.y), pos2(end.max(x), rect.max.y));
    let state = state.map(|(words, runs)| {
        let words = Txt::detail(words).even();
        let words = if runs { words.color(t.text).medium() } else { words.muted() };
        (words.galley(ui, 200.0), if runs { t.text } else { t.muted })
    });
    let kept = state.as_ref().map_or(0.0, |(words, _)| words.size().x + 10.0);
    let name = room(x);
    x += Txt::new(title).medium().one_line().paint_in(ui, name.with_max_x((end - kept).max(x))) + 10.0;
    if let Some((words, ink)) = state {
        let width = words.size().x;
        ui.painter().galley(pos2(x, y - words.size().y / 2.0), words, ink);
        x += width + 10.0;
    }
    if !place.is_empty() && !narrow && end - x > 30.0 {
        Txt::detail(place).muted().paint_in(ui, room(x));
    }
    if response.clicked() {
        open_event(shell, event);
    }
}

/// The first web address of an event: in its place, or else in its words.
fn link_of(shell: &Shell, event: &Occurrence) -> Option<String> {
    let words = shell.ws.events.get(&event.event).map(|e| e.description.clone()).unwrap_or_default();
    address_in(&event.location).or_else(|| address_in(&words))
}

fn address_in(text: &str) -> Option<String> {
    let at = text.find("https://")?;
    let ends = |c: char| c.is_whitespace() || "<>\"')]".contains(c);
    let link = text[at..].split(ends).next()?.trim_end_matches(['.', ',', ';']);
    (link.len() > "https://".len()).then(|| link.to_string())
}

/// The icon of a line and its words, for the journal and the first steps.
pub fn sign(ui: &Ui, rect: Rect, icon: &str) {
    icons::paint(ui.painter(), icon, pos2(rect.min.x + 18.5, rect.center().y), 17.0, theme().muted, false);
}

#[cfg(test)]
mod tests {
    use super::address_in;

    #[test]
    fn an_address_is_found_in_the_words() {
        let found = |text| address_in(text);
        assert_eq!(found("Room 4").as_deref(), None);
        assert_eq!(found("https://").as_deref(), None);
        assert_eq!(found("Join (https://meet.example/a?b=1).").as_deref(), Some("https://meet.example/a?b=1"));
        assert_eq!(found("At https://meet.example/x, then lunch").as_deref(), Some("https://meet.example/x"));
    }
}
