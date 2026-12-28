use super::{focus_ring, warmth};
use crate::theme::{mix, theme};
use eframe::egui;
use egui::{Color32, CornerRadius, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let t = theme();
    let (rect, mut response) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Switch, true, label);
        info.selected = Some(*on);
        info
    });
    let still = ui.style().animation_time <= 0.0;
    let slide = ui.ctx().animate_bool_with_time(response.id, *on, if still { 0.0 } else { 0.12 });
    ui.painter().rect_filled(rect, CornerRadius::same(10), mix(t.toggle_off, t.accent, slide));
    let x = egui::lerp(rect.min.x + 10.0..=rect.max.x - 10.0, slide);
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, mix(Color32::WHITE, t.on_accent, slide));
    focus_ring(ui, &response, rect, 10);
    response
}

/// The mark of a tick in a box that is `size` wide.
fn tick(ui: &Ui, center: egui::Pos2, size: f32, color: Color32) {
    let at = |x: f32, y: f32| center + vec2(x - 9.0, y - 9.0) * (size / 18.0);
    let line = vec![at(5.2, 9.4), at(7.8, 12.0), at(12.8, 6.4)];
    ui.painter().add(egui::Shape::line(line, Stroke::new((1.8 * size / 18.0).max(1.4), color)));
}

/// The box in front of a task. `color` has no use any more: every box looks the
/// same.
pub fn checkbox(ui: &mut Ui, done: bool, label: &str, color: Color32) -> Response {
    checkbox_sized(ui, done, label, color, 17.0)
}

/// `checkbox` with a box that is `size` wide: 17 in a row, 15 on a card, 13 in
/// a block. What takes the pointer is 4 points wider.
pub fn checkbox_sized(ui: &mut Ui, done: bool, label: &str, _color: Color32, size: f32) -> Response {
    boxed(ui, done, label, size, theme().good_fill, theme().canvas)
}

/// The box that picks a line of a list or a choice of a filter.
pub fn pick_box(ui: &mut Ui, on: bool, label: &str) -> Response {
    boxed(ui, on, label, 17.0, theme().text, theme().canvas)
}

fn boxed(ui: &mut Ui, on: bool, label: &str, size: f32, fill: Color32, ink: Color32) -> Response {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size + 4.0), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::CheckBox, true, label);
        info.selected = Some(on);
        info
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let radius = if size > 16.0 { 5 } else { 4 };
    let (shape, round) = (rect.shrink(2.0), CornerRadius::same(radius));
    if on {
        ui.painter().rect_filled(shape, round, fill);
        tick(ui, rect.center(), size, ink);
    } else {
        let warm = warmth(ui.ctx(), response.id, response.hovered());
        let line = Stroke::new(1.5, mix(t.box_line, t.muted, warm));
        ui.painter().rect(shape, round, t.canvas, line, StrokeKind::Inside);
        if warm > 0.0 {
            tick(ui, rect.center(), size, t.muted.gamma_multiply(0.35 * warm));
        }
    }
    focus_ring(ui, &response, shape, radius);
    response
}
