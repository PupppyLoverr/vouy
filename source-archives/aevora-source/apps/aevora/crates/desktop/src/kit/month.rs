use super::{Choice, Txt, focus_ring, focused_by_key, ring_stroke, touch};
use crate::icons;
use crate::theme::theme;
use core_model::projects::Tint;
use core_model::time;
use eframe::egui;
use egui::{
    Color32, CornerRadius, CursorIcon, EventFilter, Id, Key, Modifiers, Rect, Role, Sense, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};
use jiff::civil::Date;

/// How high a small month is.
pub const MONTH: f32 = 196.0;
const HEAD: f32 = 30.0;
const LETTERS: f32 = 22.0;

/// A month in the sidebar. It is one stop for the keyboard: the arrows go
/// through its days, Enter opens one, Page up and Page down change the month and
/// Home goes back to today.
pub struct SmallMonth<'a> {
    pub choice: Choice,
    /// The day that is open.
    pub selected: Option<Date>,
    /// The colors of the events of a day, at most two are shown, and how
    /// many there are.
    pub events: &'a dyn Fn(Date) -> (Vec<Tint>, usize),
}

/// The month that is shown and the day the arrows are on.
#[derive(Clone, Copy)]
pub struct Place {
    pub month: Date,
    pub day: Date,
}

impl Place {
    pub fn at(day: Date) -> Self {
        Self { month: day.first_of_month(), day }
    }
}

/// The keys that go through the days of a month. Enter chooses one.
pub fn day_keys(ui: &Ui, id: Id, place: &mut Place, today: Date) -> Option<Date> {
    let filter = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let before = place.day;
    for (key, days) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1), (Key::ArrowUp, -7), (Key::ArrowDown, 7)] {
        if pressed(key) {
            place.day = time::add_days(place.day, days);
        }
    }
    for (key, months) in [(Key::PageUp, -1), (Key::PageDown, 1)] {
        if pressed(key) {
            place.day = place.day.saturating_add(jiff::Span::new().months(months));
        }
    }
    if pressed(Key::Home) {
        place.day = today;
    }
    if place.day != before {
        place.month = place.day.first_of_month();
    }
    pressed(Key::Enter).then_some(place.day)
}

impl SmallMonth<'_> {
    /// The days that `events` is asked for in the month of `day`.
    pub fn days(day: Date, choice: Choice) -> (Date, Date) {
        let first = time::week_start(day.first_of_month(), choice.first);
        (first, time::add_days(first, 41))
    }

    /// The month that is shown now.
    pub fn shown(ui: &Ui, id: Id, today: Date) -> Date {
        ui.data(|d| d.get_temp::<Place>(id)).map_or(today, |place| place.month).first_of_month()
    }

    /// Returns the day that was chosen.
    pub fn show(self, ui: &mut Ui, id: Id) -> Option<Date> {
        let week = time::week_start(self.choice.today, self.choice.first);
        self.show_range(ui, id, (week, time::add_days(week, 6)))
    }

    /// `show` with a band behind the days that are seen beside it, both ends
    /// included.
    pub fn show_range(self, ui: &mut Ui, id: Id, seen: (Date, Date)) -> Option<Date> {
        let t = theme();
        let today = self.choice.today;
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), MONTH));
        let start = Place { month: today.first_of_month(), day: self.selected.unwrap_or(today) };
        let mut place = ui.data(|d| d.get_temp::<Place>(id)).unwrap_or(start);
        let whole = ui.interact(rect, id, Sense::focusable_noninteractive());
        let mut chosen = None;
        if whole.has_focus() {
            chosen = day_keys(ui, id, &mut place, today);
        }
        self.head(ui, rect, &mut place);

        let cell = vec2(rect.width() / 7.0, (MONTH - HEAD - LETTERS) / 6.0);
        let top = rect.min.y + HEAD + LETTERS;
        let (first, _) = Self::days(place.month, self.choice);
        for column in 0..7 {
            let letter = time::add_days(first, column).strftime("%a").to_string().chars().take(1).collect::<String>();
            let galley = Txt::tick(letter).galley(ui, cell.x);
            let center = pos2(rect.min.x + cell.x * (column as f32 + 0.5), rect.min.y + HEAD + LETTERS / 2.0);
            ui.painter().galley(center - galley.size() / 2.0, galley, t.faint);
        }
        let keyed = focused_by_key(&whole);
        for row in 0..6 {
            let line = Rect::from_min_size(pos2(rect.min.x, top + cell.y * row as f32), vec2(rect.width(), cell.y));
            let mut days = (0..7).filter(|column| {
                let day = time::add_days(first, row * 7 + column);
                (seen.0..=seen.1).contains(&day)
            });
            if let (Some(from), Some(to)) = (days.clone().next(), days.next_back()) {
                let x = |column: i64| line.min.x + cell.x * column as f32;
                let band = Rect::from_x_y_ranges(x(from)..=x(to + 1), line.y_range());
                ui.painter().rect_filled(band, CornerRadius::same(6), t.selected);
            }
            for column in 0..7 {
                let day = time::add_days(first, row * 7 + column);
                let at = Rect::from_min_size(line.min + vec2(cell.x * column as f32, 0.0), cell);
                if self.day(ui, id, at, day, place.month, keyed && place.day == day) {
                    chosen = Some(day);
                }
            }
        }
        let words = self.words(place.day);
        ui.ctx().accesskit_node_builder(whole.id, |node| {
            node.set_role(egui::accesskit::Role::Group);
            node.set_label("Month");
            node.set_value(words.as_str());
        });
        focus_ring(ui, &whole, rect.expand2(vec2(2.0, 0.0)), 8);
        if let Some(day) = chosen {
            place.day = day;
        }
        ui.data_mut(|d| d.insert_temp(id, place));
        chosen
    }

    fn head(&self, ui: &mut Ui, rect: Rect, place: &mut Place) {
        let t = theme();
        let today = self.choice.today;
        let title = place.month.strftime(if place.month.year() == today.year() { "%B" } else { "%B %Y" }).to_string();
        let title = Txt::control(title).weight(crate::fonts::SEMIBOLD).galley(ui, rect.width() - 56.0);
        let at = pos2(rect.min.x + 8.0, rect.min.y + (HEAD - title.size().y) / 2.0 - 1.0);
        let name = Rect::from_min_size(at, title.size());
        ui.painter().galley(at, title, t.text);
        // The month itself is what the keyboard stops at, so its tools are for the pointer.
        if place.month != today.first_of_month() {
            let back = ui.interact(name.expand(3.0), ui.scope_id().with("month today"), Sense::CLICK);
            back.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Month, today"));
            ui.painter().rect_filled(name.expand(3.0), CornerRadius::same(6), touch(&back));
            if back.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Back to today").clicked() {
                *place = Place { month: today.first_of_month(), day: today };
            }
        }
        for (i, (icon, words, months)) in
            [("chevron-left", "Month before", -1), ("chevron-right", "Month after", 1)].into_iter().enumerate()
        {
            let center = pos2(rect.max.x - 36.0 + 24.0 * i as f32, name.center().y);
            let place_of = Rect::from_center_size(center, vec2(22.0, 22.0));
            let step = ui.interact(place_of, ui.scope_id().with(words), Sense::CLICK);
            step.widget_info(|| WidgetInfo::labeled(Role::Button, true, words));
            ui.painter().rect_filled(place_of, CornerRadius::same(7), touch(&step));
            icons::paint(ui.painter(), icon, center, 14.0, t.muted, false);
            if step.on_hover_text(words).clicked() {
                place.month = place.month.saturating_add(jiff::Span::new().months(months));
            }
        }
    }

    fn day(&self, ui: &mut Ui, id: Id, cell: Rect, day: Date, month: Date, at: bool) -> bool {
        let t = theme();
        let response = ui.interact(cell, id.with(day), Sense::CLICK);
        let words = self.words(day);
        let (on, today) = (self.selected == Some(day), day == self.choice.today);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &words));
        let (tints, _) = (self.events)(day);
        let center = cell.center() - vec2(0.0, 1.5);
        let mark = Rect::from_center_size(center, vec2(20.0, 18.0));
        let disc = |fill: Color32| _ = ui.painter().rect_filled(mark, CornerRadius::same(5), fill);
        let ink = match today {
            true => {
                disc(t.accent);
                t.on_accent
            }
            false => {
                disc(touch(&response));
                if day.first_of_month() == month { t.text } else { t.faint }
            }
        };
        if on || at {
            let line = if at { ring_stroke() } else { egui::Stroke::new(1.5, t.text) };
            ui.painter().rect_stroke(mark, CornerRadius::same(5), line, StrokeKind::Outside);
        }
        let text = super::digits(day.day().to_string(), 11.5, crate::fonts::REGULAR).line(14.0).color(ink);
        let galley = if today || on { text.medium() } else { text }.galley(ui, cell.width());
        ui.painter().galley(center - galley.size() / 2.0, galley, ink);
        let count = tints.len().min(2);
        if !on && !today {
            for (i, tint) in tints.iter().take(2).enumerate() {
                let x = center.x + 5.0 * (i as f32 - (count as f32 - 1.0) / 2.0);
                ui.painter().circle_filled(pos2(x, cell.max.y - 2.5), 1.5, t.tint(*tint).solid);
            }
        }
        response.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }

    fn words(&self, day: Date) -> String {
        let events = match (self.events)(day).1 {
            0 => return day.strftime("%-d %B").to_string(),
            1 => "1 event".into(),
            n => format!("{n} events"),
        };
        format!("{}, {events}", day.strftime("%-d %B"))
    }
}
