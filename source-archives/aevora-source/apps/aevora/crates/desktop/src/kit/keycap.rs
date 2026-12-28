use super::{Txt, written_keys};
use crate::theme::theme;
use eframe::egui;
use egui::{CornerRadius, Galley, Painter, Pos2, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use std::sync::Arc;

const HEIGHT: f32 = 18.0;
const GAP: f32 = 4.0;

fn cap(ui: &Ui, key: &str) -> (Arc<Galley>, f32) {
    let galley = Txt::tick(key).galley(ui, 200.0);
    let width = (galley.size().x + 10.0).max(18.0);
    (galley, width)
}

/// The keys of a shortcut one by one. Two spaces stand between two shortcuts.
fn caps(ui: &Ui, keys: &str) -> Vec<(Arc<Galley>, f32)> {
    written_keys(keys).split_whitespace().map(|key| cap(ui, key)).collect()
}

fn paint(painter: &Painter, left: Pos2, (galley, width): (Arc<Galley>, f32)) {
    let t = theme();
    let rect = Rect::from_min_size(left - vec2(0.0, HEIGHT / 2.0), vec2(width, HEIGHT));
    let round = CornerRadius::same(4);
    painter.rect_filled(rect, round, t.picked);
    painter.galley(rect.center() - galley.size() / 2.0, galley, t.faint);
}

/// Draws the keys so that they end at `end`. Returns where they begin.
pub fn paint_keycaps(ui: &Ui, end: Pos2, keys: &str) -> f32 {
    let mut x = end.x;
    for cap in caps(ui, keys).into_iter().rev() {
        x -= cap.1;
        paint(ui.painter(), pos2(x, end.y), cap);
        x -= GAP;
    }
    x + GAP
}

/// The keys of a shortcut, such as "Ctrl K".
pub fn keycaps(ui: &mut Ui, keys: &str) {
    let caps = caps(ui, keys);
    let width = caps.iter().map(|c| c.1 + GAP).sum::<f32>() - GAP;
    let (rect, response) = ui.allocate_exact_size(vec2(width.max(0.0), HEIGHT), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, written_keys(keys)));
    let mut x = rect.min.x;
    for cap in caps {
        let width = cap.1;
        paint(ui.painter(), pos2(x, rect.center().y), cap);
        x += width + GAP;
    }
}
