use crate::theme::theme;
use eframe::egui;
use egui::epaint::Mesh;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2};
use jiff::Timestamp;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

/// Draws the window again when the next minute begins. For pages that show the
/// present minute.
pub fn follow_the_minute(ctx: &egui::Context, now: Timestamp) {
    let left = 60.0 - now.as_second().rem_euclid(60) as f32;
    ctx.request_repaint_after(Duration::from_secs_f32(left.max(1.0) + 0.05));
}

/// A fill that changes from the top of `rect` to its foot. Each stop is a place
/// from 0 to 1 and a color.
pub fn paint_bands(painter: &Painter, rect: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for (i, (at, color)) in stops.iter().enumerate() {
        let y = egui::lerp(rect.y_range(), *at);
        mesh.colored_vertex(pos2(rect.min.x, y), *color);
        mesh.colored_vertex(pos2(rect.max.x, y), *color);
        if i > 0 {
            let row = 2 * i as u32;
            mesh.add_triangle(row - 2, row - 1, row);
            mesh.add_triangle(row - 1, row, row + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// How far what goes on past an edge fades.
const FADE: f32 = 28.0;

/// A list that goes on over or under what can be seen fades into the window.
/// `over` and `under` are how much of it is hidden there.
pub fn fade_ends(painter: &Painter, rect: Rect, over: f32, under: f32) {
    let color = |hidden: f32| theme().sidebar.gamma_multiply((hidden / FADE).clamp(0.0, 1.0));
    if over > 0.5 {
        let bands = [(0.0, color(over)), (1.0, Color32::TRANSPARENT)];
        paint_bands(painter, rect.with_max_y(rect.min.y + FADE), &bands);
    }
    if under > 0.5 {
        let bands = [(0.0, Color32::TRANSPARENT), (1.0, color(under))];
        paint_bands(painter, rect.with_min_y(rect.max.y - FADE), &bands);
    }
}

/// How much is done, as a ring that fills from the top. `share` goes from 0 to 1.
pub fn progress_ring(painter: &Painter, center: Pos2, size: f32, color: Color32, share: f32) {
    let width = (size * 0.17).clamp(1.8, 5.0);
    // The line of a circle stands outside of it, and that of a path on it.
    let (inner, radius) = (size / 2.0 - width, (size - width) / 2.0);
    painter.circle_stroke(
        center,
        inner,
        Stroke::new(width, color.gamma_multiply(if theme().dark { 0.4 } else { 0.28 })),
    );
    let share = share.clamp(0.0, 1.0);
    if share >= 1.0 {
        painter.circle_stroke(center, inner, Stroke::new(width, color));
    } else if share > 0.0 {
        let steps = (share * 40.0).ceil().max(2.0) as usize;
        let at = |i: usize| center + radius * Vec2::angled(TAU * share * i as f32 / steps as f32 - FRAC_PI_2);
        painter.add(Shape::line((0..=steps).map(at).collect(), Stroke::new(width, color)));
    }
}

/// The ring of a project for later.
pub fn dotted_ring(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    for i in 0..8 {
        let at = center + (size / 2.0 - 1.2) * Vec2::angled(TAU * i as f32 / 8.0);
        painter.circle_filled(at, 1.1, color);
    }
}
