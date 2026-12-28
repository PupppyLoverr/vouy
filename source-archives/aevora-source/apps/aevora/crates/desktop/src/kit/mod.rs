//! The parts every view is made of.

mod back;
mod button;
mod check;
mod chips;
mod date;
mod dialog;
pub mod drag;
mod fade;
mod field;
mod keycap;
mod layout;
mod menu;
mod month;
mod pickers;
mod steps;
mod table;
mod text;
mod walk;

pub use back::{Return, bring};
pub use button::{Btn, IconBtn, Stepped, chip, segmented, segments, stepper, tab_words, tab_words_with, tooltip};
pub use check::{checkbox, checkbox_sized, pick_box, toggle};
pub use chips::{Property, dashed, property, tag_chip, tag_tint, tag_width};
pub use date::{
    Choice, Plan, clock_text, date_choice, date_menu, day_grid, length_menu, length_text, plan_menu, short_day,
    time_menu,
};
pub use dialog::{Answer, Dialog, ask, confirm, is_asking};
pub use fade::{dotted_ring, fade_ends, follow_the_minute, paint_bands, progress_ring};
pub use field::{Field, drop_letter, focus, is_untouched, start_over, submitted};
pub use keycap::{keycaps, paint_keycaps};
pub use layout::{
    BAR, LIST_BAR, NARROW, Row, SHEET, SideRow, TITLE_TOP, above_empty, add_row, centered, column, edge, empty, group,
    group_row, in_the_middle, lane, letter, line, list_bar, list_head, right, row_fill, scroll, section, section_with,
    sheet_with, side, side_label, space, under_bar, view_bar,
};
pub use menu::{
    Item, MENU_ROW, context, enter_menu, menu, menu_field, menu_line, menu_scroll, menu_title, popover, select, submenu,
};
pub use month::{MONTH, SmallMonth};
pub use pickers::{ICONS, icon_menu, tint_choice, tint_menu};
pub use steps::Steps;
pub use table::{Column, Table};
pub use text::{Txt, digits};
pub use walk::{sense as walk_sense, walk};

use crate::theme::theme;
use eframe::egui;
use egui::{Color32, CornerRadius, Margin, Rect, Response, Stroke, StrokeKind};

/// The room that a ring needs over and under the controls in what scrolls.
pub const RING: Margin = Margin::symmetric(0, 4);

/// Draws the ring of the keyboard around a control.
pub fn ring(ui: &egui::Ui, rect: Rect, radius: u8) {
    // Closer, or inside of the control, where the ring would be cut off.
    let clip = ui.clip_rect();
    let room = (rect.min - clip.min).min(clip.max - rect.max);
    let out = (room.x.min(room.y) - 2.0).clamp(-2.0, 2.0);
    let round = CornerRadius::same((f32::from(radius) + out).max(0.0) as u8);
    ui.painter().rect_stroke(rect.expand(out), round, ring_stroke(), StrokeKind::Outside);
}

fn ring_stroke() -> Stroke {
    Stroke::new(2.0, theme().accent)
}

/// How much of the fill under the pointer shows, from 0 to 1.
pub fn warmth(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    let still = ctx.global_style().animation_time <= 0.0;
    ctx.animate_bool_with_time(id.with("warm"), on, if still { 0.0 } else { 0.12 })
}

/// What lies over the rest fill of a control while the pointer is on it or
/// holds it.
pub fn touch(response: &Response) -> Color32 {
    if response.is_pointer_button_down_on() {
        return theme().press;
    }
    let on = response.hovered() && response.enabled();
    under_pointer().gamma_multiply(warmth(&response.ctx, response.id, on))
}

/// The fill under the pointer on something raised. In the dark `hover` is the
/// color of what is raised.
fn under_pointer() -> Color32 {
    let t = theme();
    if t.dark { t.chosen } else { t.hover }
}

/// Moves to `goal` in the time of a segment, fast first.
fn slide(ui: &egui::Ui, id: egui::Id, goal: f32) -> f32 {
    let time = if ui.style().animation_time <= 0.0 { 0.0 } else { 0.12 };
    let now = ui.input(|i| i.time);
    let (from, to, start) = ui.data(|d| d.get_temp::<(f32, f32, f64)>(id)).unwrap_or((goal, goal, now));
    let t = if time <= 0.0 { 1.0 } else { ((now - start) as f32 / time).clamp(0.0, 1.0) };
    let at = egui::lerp(from..=to, 1.0 - (1.0 - t).powi(3));
    let next = if (to - goal).abs() > 0.5 { (at, goal, now) } else { (from, to, start) };
    ui.data_mut(|d| d.insert_temp(id, next));
    if next.2 == now && next.0 != goal && time > 0.0 || t < 1.0 {
        ui.ctx().request_repaint();
    }
    if time <= 0.0 { goal } else { at }
}

/// How far the first baseline of laid out text is under its top.
pub fn baseline(galley: &egui::Galley) -> f32 {
    let row = galley.rows.first();
    row.map_or(0.0, |row| row.pos.y + row.glyphs.first().map_or(row.size.y * 0.75, |glyph| glyph.pos.y))
}

/// Tells a screen reader what the controls in `ui` are for.
pub fn about(ui: &egui::Ui, name: &str) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(egui::accesskit::Role::Group);
        node.set_label(name);
    });
}

/// Tab brought the keyboard here, not a click.
pub fn focused_by_key(response: &Response) -> bool {
    back::shows_ring(&response.ctx, response.id)
}

/// Shows where the keyboard is. A click does not bring it up.
pub fn focus_ring(ui: &egui::Ui, response: &Response, rect: Rect, radius: u8) {
    if focused_by_key(response) {
        ring(ui, rect, radius);
        follow(ui, response, rect);
    }
}

/// The ring of a row, inside of it, so that rows can touch.
pub fn row_ring(ui: &egui::Ui, response: &Response, rect: Rect, radius: u8) {
    if focused_by_key(response) {
        ui.painter().rect_stroke(rect, CornerRadius::same(radius), ring_stroke(), StrokeKind::Inside);
        follow(ui, response, rect);
    }
}

fn follow(ui: &egui::Ui, response: &Response, rect: Rect) {
    if response.gained_focus() {
        ui.scroll_to_rect(rect.expand(5.0), None);
    }
}

/// Fades something in on a layer of its own when it first appears, and lets it
/// rise a little.
pub fn appear(ui: &mut egui::Ui, id: egui::Id) {
    let (left, moving) = arrive(ui, id, 0.12);
    if moving {
        let down = egui::emath::TSTransform::from_translation(egui::vec2(0.0, 4.0 * left));
        ui.ctx().set_transform_layer(ui.layer_id(), down);
    }
}

/// Fades something in when it first appears. Returns how much is left of it,
/// and whether it came within the last second.
pub fn arrive(ui: &mut egui::Ui, id: egui::Id, time: f32) -> (f32, bool) {
    let time = if ui.style().animation_time <= 0.0 { 0.0 } else { time };
    let (now, pass) = (ui.input(|i| i.time), ui.ctx().cumulative_pass_nr());
    let key = id.with("appeared");
    let seen = ui.data(|d| d.get_temp::<(f64, u64)>(key)).filter(|(_, last)| last + 1 >= pass);
    let start = seen.map_or(now, |(start, _)| start);
    ui.data_mut(|d| d.insert_temp(key, (start, pass)));
    let left = if time <= 0.0 { 0.0 } else { 1.0 - ((now - start) as f32 / time).clamp(0.0, 1.0) };
    if left > 0.0 {
        ui.ctx().request_repaint();
        ui.multiply_opacity(1.0 - left.powi(3));
    }
    (left.powi(3), time > 0.0 && now - start < 1.0)
}

/// Lets `appear` play again the next time.
pub fn disappear(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|d| d.remove::<(f64, u64)>(id.with("appeared")));
}

/// The name of a shortcut the way this system writes it.
pub fn keys(shortcut: &egui::KeyboardShortcut) -> String {
    let names = if cfg!(target_os = "macos") {
        egui::ModifierNames::SYMBOLS
    } else {
        egui::ModifierNames { concat: " ", ..egui::ModifierNames::NAMES }
    };
    let text = shortcut.format(&names, cfg!(target_os = "macos"));
    let signs = [("Backslash", "\\"), ("Slash", "/"), ("Comma", ",")];
    signs.iter().fold(text, |text, (name, sign)| text.replace(name, sign))
}

/// Keys that were written out, such as `Ctrl+Shift+L`, the way this system writes them.
pub fn written_keys(keys: &str) -> String {
    let signs = if cfg!(target_os = "macos") { ["⌘", "⇧", "⌥"] } else { ["Ctrl ", "Shift ", "Alt "] };
    ["Ctrl", "Shift", "Alt"].into_iter().zip(signs).fold(keys.into(), |text: String, (name, sign)| {
        text.replace(&format!("{name}+"), sign).replace(&format!("{name} "), sign)
    })
}
