//! The chips and the lines of an event: a sign at the left, the value beside it.

use crate::icons;
use crate::kit::{Txt, about, clock_text, dashed, date_menu, focus_ring, time_menu, touch};
use crate::shell::Shell;
use crate::theme::theme;
use crate::views::event_details::edit;
use core_model::calendar::When;
use core_model::time::friendly_date;
use eframe::egui;
use egui::{
    Color32, CornerRadius, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use jiff::civil::Time;

pub const ROW: f32 = 34.0;
/// Where the values begin.
pub const VALUES: f32 = 28.0;
/// How far the fill of a line goes past its text.
pub const OUT: f32 = 8.0;
const GAP: f32 = 8.0;

/// A line of fixed height. `add` gets the whole of it, as wide as its fill.
pub fn row<R>(ui: &mut Ui, icon: &str, name: &str, add: impl FnOnce(&mut Ui, Rect) -> R) -> R {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let whole = rect.expand2(vec2(OUT, 0.0));
    let mut line = ui.new_child(UiBuilder::new().id_salt(("line", name)).max_rect(whole));
    if !name.is_empty() {
        about(&line, name);
    }
    let out = add(&mut line, whole);
    sign(ui, rect, icon);
    out
}

/// A line that grows with what is in it. It is laid out beside the name.
pub fn tall<R>(ui: &mut Ui, icon: &str, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let first = Rect::from_min_size(room.min, vec2(room.width(), ROW));
    let mut line =
        ui.new_child(UiBuilder::new().id_salt(("line", name)).max_rect(room.with_min_x(room.min.x + VALUES)));
    line.spacing_mut().item_spacing = vec2(6.0, 0.0);
    let out = add(&mut line);
    sign(ui, first, icon);
    let end = line.min_rect().max.y.max(first.max.y);
    ui.advance_cursor_after_rect(Rect::from_min_max(room.min, pos2(room.max.x, end)));
    out
}

fn sign(ui: &Ui, rect: Rect, icon: &str) {
    if !icon.is_empty() {
        icons::paint(ui.painter(), icon, pos2(rect.min.x + 8.0, rect.center().y), 16.0, theme().muted, false);
    }
}

/// How high a chip is.
const CHIP: f32 = 28.0;
/// Where the words of a chip begin, after its icon.
const LEAD: f32 = 28.0;

/// One property. Its outline is dashed while it has no value. `add` gets all of
/// it, `words` wide after the icon.
pub fn chip<R>(ui: &mut Ui, icon: &str, name: &str, words: f32, set: bool, add: impl FnOnce(&mut Ui, Rect) -> R) -> R {
    let t = theme();
    let lead = if icon.is_empty() { 10.0 } else { LEAD };
    let (rect, _) = ui.allocate_exact_size(vec2((lead + words + 10.0).ceil(), CHIP), Sense::hover());
    let mut inner = ui.new_child(UiBuilder::new().id_salt(("chip", name)).max_rect(rect));
    about(&inner, name);
    let out = add(&mut inner, rect);
    let line = Stroke::new(1.0, t.line_strong);
    if set {
        ui.painter().rect_stroke(rect, 7, line, StrokeKind::Inside);
    } else {
        dashed(ui.painter(), rect.shrink(0.5), 7.0, line, 3.0);
    }
    if !icon.is_empty() {
        let ink = if set { t.muted } else { t.faint };
        icons::paint(ui.painter(), icon, pos2(rect.min.x + 15.0, rect.center().y), 14.0, ink, false);
    }
    out
}

/// A chip that is one button. While it has no value, `name` stands in it and
/// `label` is what a screen reader says.
pub fn property(ui: &mut Ui, icon: &str, name: &str, label: &str, look: Look) -> Response {
    let shown = if look.empty { name } else { label };
    let words = wide(ui, shown) + if look.dot.is_some() { 15.0 } else { 0.0 };
    let lead = if icon.is_empty() { 10.0 } else { LEAD };
    chip(ui, icon, name, words, !look.empty, |ui, whole| {
        let (button, _) = value(ui, name, whole, whole.min.x + lead, shown, look);
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        button
    })
}

/// What a value looks like at rest.
#[derive(Clone, Copy, Default)]
pub struct Look {
    pub color: Option<Color32>,
    pub dot: Option<Color32>,
    pub empty: bool,
}

/// A value that can be chosen. All of `hit` takes the pointer, the words begin
/// at `left`. Returns the end of the words too.
pub fn value(ui: &mut Ui, id: &str, hit: Rect, left: f32, label: &str, look: Look) -> (Response, f32) {
    let t = theme();
    let response = ui.interact(hit, ui.scope_id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let open = egui::Popup::is_id_open(ui.ctx(), response.id.with("popup"));
    let fill = if open { t.chosen } else { touch(&response) };
    ui.painter().rect_filled(hit, CornerRadius::same(7), fill);
    let mut left = left;
    if let Some(dot) = look.dot {
        let dot_at = Rect::from_center_size(pos2(left + 4.0, hit.center().y), vec2(8.0, 8.0));
        ui.painter().rect_filled(dot_at, CornerRadius::same(3), dot);
        left += 15.0;
    }
    let color = if look.empty { t.faint } else { look.color.unwrap_or(t.text) };
    let room = Rect::from_min_max(pos2(left, hit.min.y), pos2(hit.max.x - 2.0, hit.max.y));
    let wide = Txt::new(label).size(13.0).line(20.0).one_line().color(color).paint_in(ui, room);
    focus_ring(ui, &response, hit, 7);
    (response, left + wide)
}

/// How wide the words of a value are.
pub fn wide(ui: &Ui, label: &str) -> f32 {
    Txt::new(label).size(13.0).line(20.0).one_line().galley(ui, f32::INFINITY).size().x
}

/// The first day of an event and when it starts there.
pub fn starts(ui: &mut Ui, shell: &Shell, when: &mut When) {
    let shown = when.clone();
    let clock = match &shown {
        When::Time { start, .. } => Some(start.time()),
        When::Day { .. } => None,
    };
    let words = moment_words(ui, shell, shown.first_date(), clock, "");
    chip(ui, "calendar", "Starts", words, true, |ui, whole| {
        let (date, time) = moment(ui, shell, whole, "Starts at", shown.first_date(), clock, None, "");
        if let Some(date) = date {
            *when = edit::start_on(&shown, date);
        }
        if let Some(time) = time {
            *when = edit::start_at(&shown, time);
        }
    });
}

/// The last day of an event and when it ends there, with how long it takes.
pub fn ends(ui: &mut Ui, shell: &Shell, when: &mut When) {
    let shown = when.clone();
    let (clock, after, length) = match &shown {
        When::Time { start, end, .. } => {
            let same = start.date() == end.date();
            let minutes =
                shown.span(&shown.zone()).map_or(0, |(a, b)| b.timestamp().duration_since(a.timestamp()).as_mins());
            (Some(end.time()), same.then_some(start.time()), length(minutes))
        }
        When::Day { first, last } => {
            let days = (*last - *first).get_days() + 1;
            (None, None, if days > 1 { format!("{days} days") } else { String::new() })
        }
    };
    let words = moment_words(ui, shell, shown.last_date(), clock, &length);
    chip(ui, "clock", "Ends", words, true, |ui, whole| {
        let (date, time) = moment(ui, shell, whole, "Ends at", shown.last_date(), clock, after, &length);
        if let Some(date) = date {
            *when = edit::end_on(&shown, date);
        }
        if let Some(time) = time {
            *when = edit::end_at(&shown, time);
        }
    });
}

/// "1 h 15 min", or nothing when it takes no time or many days.
fn length(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        _ if !(1..48 * 60).contains(&minutes) => String::new(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

fn moment_words(ui: &Ui, shell: &Shell, date: jiff::civil::Date, clock: Option<Time>, length: &str) -> f32 {
    let mut words = wide(ui, &friendly_date(date, shell.today)).ceil();
    if let Some(clock) = clock {
        words += GAP * 1.5 + wide(ui, &clock_text(clock, shell.config.twelve_hour));
    }
    if !length.is_empty() {
        words += 8.0 + Txt::detail(length).galley(ui, f32::INFINITY).size().x;
    }
    words
}

/// A day and a time, each with its own menu. Returns what was chosen.
#[expect(clippy::too_many_arguments)]
fn moment(
    ui: &mut Ui,
    shell: &Shell,
    whole: Rect,
    name: &str,
    date: jiff::civil::Date,
    clock: Option<Time>,
    after: Option<Time>,
    length: &str,
) -> (Option<jiff::civil::Date>, Option<Time>) {
    let twelve = shell.config.twelve_hour;
    let left = whole.min.x + LEAD;
    let label = friendly_date(date, shell.today);
    let split = left + wide(ui, &label).ceil() + GAP;
    let hit = if clock.is_some() { whole.with_max_x(split) } else { whole };
    let (response, mut end) = value(ui, "date", hit, left, &label, Look::default());
    let picked = date_menu(&response, Some(date), false, shell.dates(false)).flatten().filter(|d| *d != date);
    let mut chosen = None;
    if let Some(clock) = clock {
        let mut time = clock;
        let (response, stop) =
            value(ui, "time", whole.with_min_x(split), split + GAP / 2.0, &clock_text(clock, twelve), Look::default());
        if time_menu(&response, name, &mut time, twelve, after) {
            chosen = Some(time);
        }
        end = stop;
    }
    let galley = Txt::detail(length).galley(ui, f32::INFINITY);
    if !length.is_empty() {
        let at = pos2(end + 8.0, whole.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, theme().faint);
    }
    (picked, chosen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_something_takes() {
        for (minutes, text) in [(0, ""), (45, "45 min"), (75, "1 h 15 min"), (120, "2 h"), (60 * 72, ""), (-5, "")] {
            assert_eq!(length(minutes), text, "{minutes}");
        }
    }
}
