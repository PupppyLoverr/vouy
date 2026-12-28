use super::{Item, Txt, focus_ring, menu_line, touch};
use crate::icons;
use crate::theme::theme;
use core_model::projects::Tint;
use eframe::egui;
use egui::{CornerRadius, Key, Modifiers, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

/// The icons that a page or a project can have.
#[rustfmt::skip]
pub const ICONS: [&str; 32] = [
    "home", "bulb", "sun", "moon", "star", "flag", "bell", "clock",
    "calendar", "tasks", "notes", "documents", "canvas", "projects", "cards", "sticky",
    "image", "globe", "lock", "link", "tag", "user", "database", "code",
    "table", "slides", "mindmap", "pen", "palette", "timer", "journal", "archive",
];
const COLUMNS: usize = 8;
const KEYS: [(Key, &str); 9] = [
    (Key::Num1, "1"),
    (Key::Num2, "2"),
    (Key::Num3, "3"),
    (Key::Num4, "4"),
    (Key::Num5, "5"),
    (Key::Num6, "6"),
    (Key::Num7, "7"),
    (Key::Num8, "8"),
    (Key::Num9, "9"),
];

/// The colors as lines of a menu. The number of a line picks it at once.
pub fn tint_menu(ui: &mut Ui, now: Option<Tint>) -> Option<Tint> {
    let mut chosen = None;
    for (tint, (key, cap)) in Tint::ALL.into_iter().zip(KEYS) {
        let item = Item::new(tint.label()).dot(theme().tint(tint).solid).cap(cap).checked(now == Some(tint));
        if item.show(ui) {
            chosen = Some(tint);
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
            chosen = Some(tint);
            ui.close();
        }
    }
    chosen
}

/// The colors as a row, for a bar or the top of a menu. Returns true when the
/// choice changed.
pub fn tint_choice(ui: &mut Ui, value: &mut Tint) -> bool {
    let picked = swatches(ui, Some(*value)).filter(|tint| tint != value);
    *value = picked.unwrap_or(*value);
    picked.is_some()
}

/// `tint_choice` where nothing has to be chosen yet.
pub fn swatches(ui: &mut Ui, now: Option<Tint>) -> Option<Tint> {
    let t = theme();
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for tint in Tint::ALL {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, now == Some(tint), tint.label()));
            let dot = Rect::from_center_size(rect.center(), Vec2::splat(16.0));
            ui.painter().rect_filled(dot, CornerRadius::same(5), t.tint(tint).solid);
            if now == Some(tint) {
                let line = Stroke::new(1.5, t.text);
                ui.painter().rect_stroke(dot.expand(2.0), CornerRadius::same(7), line, StrokeKind::Outside);
            }
            focus_ring(ui, &response, dot.expand(2.0), 7);
            if response.on_hover_text(tint.label()).clicked() {
                picked = Some(tint);
            }
        }
    });
    picked
}

/// The colors, the icons and "No icon", for a menu that is 260 wide. Returns
/// what is chosen now: a color keeps the menu open.
pub fn icon_menu(ui: &mut Ui, icon: Option<&str>, tint: Option<Tint>) -> Option<(Option<&'static str>, Option<Tint>)> {
    let t = theme();
    let known = icon.and_then(|icon| ICONS.into_iter().find(|name| *name == icon));
    let mut chosen = None;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        if let Some(tint) = swatches(ui, tint) {
            chosen = Some((known, Some(tint)));
        }
    });
    ui.add_space(6.0);
    menu_line(ui);
    let cell = (ui.available_width() / COLUMNS as f32).min(32.0);
    let ink = tint.map_or(t.muted, |tint| t.tint(tint).solid);
    for line in ICONS.chunks(COLUMNS) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for name in line {
                let (rect, response) = ui.allocate_exact_size(Vec2::new(cell, 32.0), Sense::click());
                let on = known == Some(*name);
                response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *name));
                let place = rect.shrink(1.0);
                ui.painter().rect_filled(place, CornerRadius::same(6), if on { t.chosen } else { touch(&response) });
                icons::paint(ui.painter(), name, rect.center(), 16.0, ink, false);
                focus_ring(ui, &response, place.shrink(2.0), 6);
                if response.clicked() {
                    chosen = Some((Some(*name), tint));
                    ui.close();
                }
            }
        });
    }
    menu_line(ui);
    if Item::new("No icon").icon("close").show(ui) {
        chosen = Some((None, None));
    }
    if known.is_none() && icon.is_some() {
        Txt::detail("Its icon is not one of these.").show(ui);
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icon_table;

    #[test]
    fn every_icon_to_choose_is_there() {
        for name in ICONS {
            assert!(icon_table::ICONS.iter().any(|(known, _)| *known == name), "{name}");
        }
    }
}
