use crate::theme::theme;
use eframe::egui;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

/// The mark: a half sun that rests on a bar. Drawn from shapes, so it is sharp
/// at any size and changes in one place.
pub fn paint(painter: &Painter, rect: Rect) {
    let t = theme();
    let unit = rect.width() / 24.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * unit;
    half_sun(painter, at(12.0, 14.5), 7.0 * unit, t.accent);
    let bar = Rect::from_min_max(at(3.0, 16.5), at(21.0, 19.1));
    painter.rect_filled(bar, CornerRadius::same((1.3 * unit).round().max(1.0) as u8), t.text);
}

/// The upper half of a disc, also where the line of now begins.
pub fn half_sun(painter: &Painter, foot: Pos2, radius: f32, color: Color32) {
    let round = (0..=24).map(|i| {
        let angle = std::f32::consts::PI * (1.0 + i as f32 / 24.0);
        pos2(foot.x + radius * angle.cos(), foot.y + radius * angle.sin())
    });
    painter.add(Shape::convex_polygon(round.collect(), color, Stroke::NONE));
}
