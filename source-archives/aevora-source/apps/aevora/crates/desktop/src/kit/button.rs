use super::{Txt, focus_ring, slide, touch, under_pointer, warmth};
use crate::icons;
use crate::theme::{Level, mix, raise, theme};
use eframe::egui;
use egui::{
    Color32, CornerRadius, Galley, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Primary,
    Secondary,
    Plain,
    Danger,
    /// Words at the end of a head, with a fill under the pointer.
    Word,
}

/// A button with words.
pub struct Btn<'a> {
    label: &'a str,
    name: Option<&'a str>,
    icon: Option<&'a str>,
    look: Look,
    enabled: bool,
    small: bool,
    large: bool,
    wide: bool,
}

/// How strong a control is that cannot be used now.
const OFF: f32 = 0.45;

impl<'a> Btn<'a> {
    fn new(label: &'a str, look: Look) -> Self {
        Self { label, name: None, icon: None, look, enabled: true, small: false, large: false, wide: false }
    }

    /// The one main action of a place.
    pub fn primary(label: &'a str) -> Self {
        Self::new(label, Look::Primary)
    }

    pub fn secondary(label: &'a str) -> Self {
        Self::new(label, Look::Secondary)
    }

    /// No fill until the pointer is on it.
    pub fn plain(label: &'a str) -> Self {
        Self::new(label, Look::Plain)
    }

    pub fn danger(label: &'a str) -> Self {
        Self::new(label, Look::Danger)
    }

    /// For the right end of a head, such as "All tasks". Its words end where the
    /// room does, and the fill under the pointer reaches past them.
    pub fn word(label: &'a str) -> Self {
        Self::new(label, Look::Word)
    }

    /// What a screen reader says, when the words need what is around them.
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// For the welcome and for empty places.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// As wide as the space it is in.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// The width that the button takes.
    pub fn width(&self, ui: &Ui) -> f32 {
        let (_, size, pad) = self.sizes();
        self.text(size).galley(ui, 600.0).size().x + self.lead(size) + pad * 2.0
    }

    fn sizes(&self) -> (f32, f32, f32) {
        match self.look {
            Look::Word => (24.0, 13.0, 8.0),
            _ if self.large => (36.0, 14.0, 18.0),
            _ if self.small => (24.0, 12.5, 9.0),
            _ => (28.0, 13.0, 11.0),
        }
    }

    fn text(&self, size: f32) -> Txt {
        Txt::new(self.label).size(size).medium().one_line()
    }

    fn lead(&self, size: f32) -> f32 {
        if self.icon.is_some() { size + 7.0 } else { 0.0 }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = theme();
        let (height, size, _) = self.sizes();
        let galley = self.text(size).color(Color32::PLACEHOLDER).galley(ui, 600.0);
        let icon = self.lead(size);
        let mut width = self.width(ui);
        if self.wide {
            width = width.max(ui.available_width());
        }
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
        let name = self.name.unwrap_or(self.label);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, self.enabled, name));
        let radius = if height > 30.0 { 8 } else { 7 };
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let round = CornerRadius::same(radius);
            let warm = if self.enabled { warmth(ui.ctx(), response.id, response.hovered()) } else { 0.0 };
            let held = self.enabled && response.is_pointer_button_down_on();
            let toward = if t.dark { Color32::WHITE } else { Color32::BLACK };
            let deep = |fill: Color32| mix(fill, toward, if held { 0.12 } else { 0.06 * warm });
            let red = t.tint(core_model::projects::Tint::Red);
            let (fill, ink) = match self.look {
                Look::Primary => (deep(t.accent), t.on_accent),
                Look::Secondary => (mix(t.menu, if held { t.press } else { under_pointer() }, warm), t.text),
                Look::Danger => (deep(red.paper), red.text),
                Look::Plain => (touch(&response), mix(t.soft, t.text, warm)),
                Look::Word => (touch(&response), t.text),
            };
            let fade = if self.enabled { 1.0 } else { OFF };
            let (fill, ink) = (fill.gamma_multiply(fade), ink.gamma_multiply(fade));
            painter.rect_filled(rect, round, fill);
            if self.look == Look::Secondary {
                let line = Stroke::new(1.0, t.line_strong.gamma_multiply(fade));
                painter.rect_stroke(rect, round, line, StrokeKind::Inside);
            }
            let mut x = rect.center().x - (galley.size().x + icon) / 2.0;
            if let Some(name) = self.icon {
                let center = pos2(x + (size + 1.0) / 2.0, rect.center().y);
                let sign = if matches!(self.look, Look::Plain | Look::Word) { mix(t.muted, t.text, warm) } else { ink };
                icons::paint(painter, name, center, size + 1.0, sign, false);
                x += icon;
            }
            let at = pos2(x, rect.center().y - galley.size().y / 2.0);
            painter.galley_with_override_text_color(at, galley, ink);
        }
        focus_ring(ui, &response, rect, radius);
        if self.enabled { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
    }
}

/// A square button with an icon. Its label is the tooltip and the name for
/// screen readers.
pub struct IconBtn<'a> {
    icon: &'a str,
    label: &'a str,
    keys: Option<String>,
    size: f32,
    icon_size: f32,
    on: bool,
    enabled: bool,
    color: Option<Color32>,
    ink: bool,
}

impl<'a> IconBtn<'a> {
    pub fn new(icon: &'a str, label: &'a str) -> Self {
        Self { icon, label, keys: None, size: 28.0, icon_size: 16.0, on: false, enabled: true, color: None, ink: false }
    }

    /// For tools on a row.
    pub fn small(mut self) -> Self {
        (self.size, self.icon_size) = (24.0, 15.0);
        self
    }

    pub fn sized(mut self, size: f32, icon: f32) -> Self {
        (self.size, self.icon_size) = (size, icon);
        self
    }

    pub fn keys(mut self, keys: impl Into<String>) -> Self {
        self.keys = Some(super::written_keys(&keys.into()));
        self
    }

    /// Shown as chosen or open.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    /// Filled like a main button.
    pub fn primary(mut self) -> Self {
        self.ink = true;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = theme();
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(self.size), sense);
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, self.enabled, self.label);
            info.selected = self.on.then_some(true);
            info
        });
        let radius = if self.size >= 34.0 { 8 } else { 7 };
        if ui.is_rect_visible(rect) {
            let round = CornerRadius::same(radius);
            let warm = if self.enabled { warmth(ui.ctx(), response.id, response.hovered()) } else { 0.0 };
            let held = self.enabled && response.is_pointer_button_down_on();
            let (fill, ink) = if self.ink {
                let toward = if t.dark { Color32::WHITE } else { Color32::BLACK };
                (mix(t.accent, toward, if held { 0.12 } else { 0.06 * warm }), t.on_accent)
            } else if self.on {
                (if held { t.press } else { t.selected }, t.text)
            } else {
                let fill = if self.enabled { touch(&response) } else { Color32::TRANSPARENT };
                (fill, mix(t.muted, t.text, warm))
            };
            ui.painter().rect_filled(rect, round, fill);
            let ink = self.color.unwrap_or(ink).gamma_multiply(if self.enabled { 1.0 } else { OFF });
            icons::paint(ui.painter(), self.icon, rect.center(), self.icon_size, ink, false);
        }
        focus_ring(ui, &response, rect, radius);
        tooltip(response, self.label, self.keys.as_deref().unwrap_or_default())
    }
}

/// Words under the pointer, with the shortcut after them.
pub fn tooltip(response: Response, label: &str, keys: &str) -> Response {
    response.on_hover_ui(|ui| {
        let tip = theme().tip_text;
        let words = Txt::new(label).size(12.5).line(18.0).color(tip);
        let keys = Txt::new(if keys.is_empty() { String::new() } else { format!("  {keys}") });
        words.then(keys.size(12.5).line(18.0).color(tip.gamma_multiply(0.7))).show(ui);
    })
}

/// What was pressed in a `stepper`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stepped {
    Back,
    Middle,
    On,
}

/// `< Today >`: one box with three places to press. `names` are those of the
/// arrows for a screen reader.
pub fn stepper(ui: &mut Ui, middle: &str, names: [&str; 2]) -> Option<Stepped> {
    let t = theme();
    let word = Txt::control(middle).galley(ui, 200.0);
    let width = word.size().x + 16.0;
    let (rect, own) = ui.allocate_exact_size(vec2(width + 56.0, 28.0), Sense::hover());
    let round = CornerRadius::same(7);
    ui.painter().rect(rect, round, t.menu, Stroke::new(1.0, t.line_strong), StrokeKind::Inside);
    let (left, right) = (rect.min.x + 28.0, rect.max.x - 28.0);
    let parts = [
        (Stepped::Back, names[0], rect.with_max_x(left)),
        (Stepped::Middle, middle, Rect::from_x_y_ranges(left..=right, rect.y_range())),
        (Stepped::On, names[1], rect.with_min_x(right)),
    ];
    let mut pressed = None;
    for (step, name, part) in parts {
        let response = ui.interact(part, own.id.with(step as u8), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        ui.painter().rect_filled(part.shrink(2.0), CornerRadius::same(5), touch(&response));
        match step {
            Stepped::Back => icons::paint(ui.painter(), "chevron-left", part.center(), 14.0, t.muted, false),
            Stepped::On => icons::paint(ui.painter(), "chevron-right", part.center(), 14.0, t.muted, false),
            Stepped::Middle => ui.painter().galley(part.center() - word.size() / 2.0, word.clone(), t.text),
        }
        focus_ring(ui, &response, part, 7);
        if response.clicked() {
            pressed = Some(step);
        }
    }
    pressed
}

/// A button with an optional icon and an arrow, for something that opens.
pub fn chip(ui: &mut Ui, icon: Option<&str>, label: &str, color: Option<Color32>, open: bool) -> Response {
    let t = theme();
    let galley = Txt::control(label).color(Color32::PLACEHOLDER).galley(ui, 180.0);
    let lead = if icon.is_some() { 20.0 } else { 0.0 };
    let width = galley.size().x + lead + 18.0 + 15.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let (painter, round) = (ui.painter(), CornerRadius::same(7));
    let rest = if open { t.picked } else { t.menu };
    painter.rect(rect, round, rest, Stroke::new(1.0, t.line_strong), StrokeKind::Inside);
    if !open {
        painter.rect_filled(rect.shrink(1.0), CornerRadius::same(6), touch(&response));
    }
    let mut x = rect.min.x + 9.0;
    if let Some(name) = icon {
        icons::paint(painter, name, pos2(x + 7.0, rect.center().y), 14.0, color.unwrap_or(t.muted), false);
        x += lead;
    }
    let end = x + galley.size().x;
    let ink = color.unwrap_or(t.text);
    painter.galley_with_override_text_color(pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
    icons::paint(painter, "chevron-down", pos2(end + 10.0, rect.center().y), 11.0, t.faint, false);
    focus_ring(ui, &response, rect, 7);
    response
}

/// One of a few choices, side by side.
pub fn segmented<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, choices: &[(T, &str)]) -> bool {
    let choices: Vec<_> = choices.iter().map(|(choice, label)| (choice.clone(), "", *label)).collect();
    segments(ui, value, &choices)
}

/// `segmented` with an icon before each word. An empty icon is none.
pub fn segments<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, choices: &[(T, &str, &str)]) -> bool {
    let t = theme();
    let lead = |icon: &str| if icon.is_empty() { 0.0 } else { 20.0 };
    let parts: Vec<(Arc<Galley>, f32)> = choices
        .iter()
        .map(|(_, icon, label)| {
            let text = Txt::control(*label).color(Color32::PLACEHOLDER).galley(ui, 300.0);
            let width = text.size().x.round() + lead(icon) + 20.0;
            (text, width)
        })
        .collect();
    let width = parts.iter().map(|p| p.1).sum::<f32>() + 4.0;
    let (rect, own) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(7), t.track);
    let chosen = choices.iter().position(|c| c.0 == *value);
    if let Some(at) = chosen {
        let start = 2.0 + parts[..at].iter().map(|p| p.1).sum::<f32>();
        let left = rect.min.x + slide(ui, own.id.with("left"), start);
        let right = rect.min.x + slide(ui, own.id.with("right"), start + parts[at].1);
        let thumb = Rect::from_min_max(pos2(left, rect.min.y + 2.0), pos2(right, rect.max.y - 2.0));
        raise(ui.painter(), thumb, 5, t.seg_on, Level::One);
    }
    let ids: Vec<_> = (0..choices.len()).map(|i| own.id.with(("segment", i))).collect();
    let (mut x, mut next) = (rect.min.x + 2.0, None);
    for (i, ((_, icon, label), (text, width))) in choices.iter().zip(parts).enumerate() {
        let part = Rect::from_min_size(pos2(x, rect.min.y + 2.0), vec2(width, 24.0));
        let on = chosen == Some(i);
        let response = ui.interact(part, ids[i], Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *label));
        let warm = warmth(ui.ctx(), response.id, response.hovered());
        let ink = if on { t.text } else { mix(t.muted, t.text, warm) };
        let mut left = part.min.x + 10.0;
        if !icon.is_empty() {
            icons::paint(ui.painter(), icon, pos2(left + 7.0, part.center().y), 14.0, ink, false);
            left += lead(icon);
        }
        let at = pos2(left, part.center().y - text.size().y / 2.0);
        ui.painter().galley_with_override_text_color(at, text, ink);
        focus_ring(ui, &response, part, 5);
        if response.clicked() && !on {
            next = Some(i);
        }
        if response.has_focus() {
            next = arrows(ui, response.id, i, choices.len()).or(next);
        }
        x = part.max.x;
    }
    let Some(next) = next.filter(|next| chosen != Some(*next)) else { return false };
    *value = choices[next].0.clone();
    if ids.iter().any(|id| ui.memory(|m| m.has_focus(*id))) {
        ui.memory_mut(|m| m.request_focus(ids[next]));
    }
    true
}

/// Where the left or the right arrow leads from the place `at`.
fn arrows(ui: &Ui, id: egui::Id, at: usize, count: usize) -> Option<usize> {
    let filter = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    let pressed = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
    if pressed(egui::Key::ArrowRight) {
        return Some((at + 1).min(count - 1));
    }
    pressed(egui::Key::ArrowLeft).then(|| at.saturating_sub(1))
}

/// Words that change what a list shows, such as saved views.
pub fn tab_words<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, choices: &[(T, &str)]) -> bool {
    tab_words_with(ui, value, choices, |_, _| {})
}

/// `more` gets each word, for a menu of its own.
pub fn tab_words_with<T: PartialEq + Clone>(
    ui: &mut Ui,
    value: &mut T,
    choices: &[(T, &str)],
    mut more: impl FnMut(&T, &Response),
) -> bool {
    let t = theme();
    let before = value.clone();
    for (choice, label) in choices {
        let on = *choice == before;
        let text = Txt::control(*label).color(Color32::PLACEHOLDER).galley(ui, 200.0);
        let (rect, response) = ui.allocate_exact_size(vec2(text.size().x + 20.0, 28.0), Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *label));
        let warm = warmth(ui.ctx(), response.id, response.hovered());
        let fill = if on { t.picked } else { touch(&response) };
        ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
        let ink = if on { t.text } else { mix(t.muted, t.text, warm) };
        ui.painter().galley_with_override_text_color(rect.center() - text.size() / 2.0, text, ink);
        focus_ring(ui, &response, rect, 7);
        if response.clicked() {
            *value = choice.clone();
        }
        more(choice, &response);
    }
    *value != before
}
