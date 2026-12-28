//! The choice of a theme, as small pictures of the window.

use crate::kit::{Txt, focus_ring, warmth};
use crate::theme::{Theme, mix, theme};
use core_model::config::ThemeChoice;
use eframe::egui;
use egui::{CornerRadius, Painter, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

const CHOICES: [(ThemeChoice, &str); 3] =
    [(ThemeChoice::System, "Like the system"), (ThemeChoice::Light, "Light"), (ThemeChoice::Dark, "Dark")];

const SIZE: egui::Vec2 = vec2(206.0, 118.0);
/// The least room between two pictures.
const GAP: f32 = 16.0;
const ROUND: u8 = 9;

pub fn choice(ui: &mut Ui, value: &mut ThemeChoice) {
    let count = CHOICES.len() as f32;
    let room = ui.available_width();
    let width = ((room - GAP * (count - 1.0)) / count).min(SIZE.x).floor();
    let gap = ((room - width * count) / (count - 1.0)).min(31.0);
    let picture = (SIZE * (width / SIZE.x)).round();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (choice, label) in CHOICES {
            let on = *value == choice;
            let (rect, response) = ui.allocate_exact_size(picture + vec2(0.0, 29.0), Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
            let window = Rect::from_min_size(rect.min, picture);
            draw(ui, window, choice);
            let t = theme();
            let warm = warmth(ui.ctx(), response.id, response.hovered());
            let edge = Stroke::new(1.0, mix(t.line_strong, t.muted, warm));
            ui.painter().rect_stroke(window, ROUND, edge, StrokeKind::Outside);
            if on {
                let ring = Stroke::new(2.0, t.accent);
                ui.painter().rect_stroke(window.expand(2.0), ROUND + 2, ring, StrokeKind::Outside);
            }
            let ink = if on { t.text } else { mix(t.soft, t.text, warm) };
            let words = Txt::new(label).color(ink).one_line();
            let words = if on { words.medium() } else { words };
            let galley = words.galley(ui, picture.x - 24.0);
            let left = window.center().x - (galley.size().x + 23.0) / 2.0;
            let y = rect.max.y - 9.0;
            let ring = if on { Stroke::new(4.5, t.accent) } else { Stroke::new(1.5, mix(t.box_line, t.muted, warm)) };
            ui.painter().circle(pos2(left + 7.5, y), 7.5 - ring.width / 2.0, t.canvas, ring);
            ui.painter().galley(pos2(left + 23.0, y - galley.size().y / 2.0), galley, ink);
            focus_ring(ui, &response, rect, ROUND);
            if response.clicked() {
                *value = choice;
            }
        }
    });
}

fn draw(ui: &Ui, rect: Rect, choice: ThemeChoice) {
    let painter = ui.painter();
    match choice {
        ThemeChoice::Light => window(painter, rect, &Theme::light()),
        ThemeChoice::Dark => window(painter, rect, &Theme::dark()),
        ThemeChoice::System => {
            let middle = rect.center().x.round();
            let part = |half: Rect| painter.with_clip_rect(half.intersect(painter.clip_rect()));
            window(&part(rect.with_max_x(middle)), rect, &Theme::light());
            window(&part(rect.with_min_x(middle)), rect, &Theme::dark());
        }
    }
}

/// The window of the app in the colors of `t`: the rail, the sidebar and a
/// sheet with a few tasks.
fn window(painter: &Painter, rect: Rect, t: &Theme) {
    let scale = rect.width() / SIZE.x;
    let part = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y) * scale, vec2(w, h) * scale);
    let round = |v: f32| CornerRadius::same((v * scale).round() as u8);
    let bar = |x: f32, y: f32, w: f32, h: f32, color| {
        painter.rect_filled(part(x, y, w, h), round(2.0), color);
    };
    painter.rect_filled(rect, ROUND, t.sidebar);
    bar(7.0, 9.0, 7.0, 4.0, t.accent);
    for y in [22.0, 33.0, 44.0] {
        bar(8.0, y, 5.0, 5.0, t.toggle_off);
    }
    bar(23.0, 9.0, 26.0, 5.0, t.muted);
    for (at, width) in [34.0, 28.0, 36.0, 24.0].into_iter().enumerate() {
        bar(23.0, 22.0 + 10.0 * at as f32, width, 4.0, if at == 0 { t.selected } else { t.line_strong });
    }
    let sheet = part(66.0, 9.0, 133.0, 102.0);
    painter.rect(sheet, round(5.0), t.canvas, Stroke::new(1.0, t.line), StrokeKind::Outside);
    bar(80.0, 21.0, 52.0, 7.0, t.text);
    bar(171.0, 17.0, 20.0, 8.0, t.accent);
    for (at, width) in [70.0, 54.0, 80.0, 40.0].into_iter().enumerate() {
        let y = 39.0 + 12.0 * at as f32;
        painter.rect_stroke(part(80.0, y, 7.0, 7.0), round(2.0), Stroke::new(1.0, t.toggle_off), StrokeKind::Inside);
        bar(93.0, y + 1.5, width, 4.0, t.line_strong);
    }
}
