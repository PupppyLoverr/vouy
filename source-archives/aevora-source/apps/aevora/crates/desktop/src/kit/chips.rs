use super::{Txt, focus_ring, touch};
use crate::icons;
use crate::theme::theme;
use core_model::projects::Tint;
use eframe::egui;
use egui::{Color32, CornerRadius, Key, Modifiers, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui};
use egui::{WidgetInfo, pos2, vec2};

/// The tint of a tag comes from its name. It is never neutral.
pub fn tag_tint(tag: &str) -> Tint {
    // FNV, so that a tag keeps its color in every version.
    let hash = tag
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    Tint::ALL[(hash % 8 + 1) as usize]
}

fn tag_text(text: &str) -> Txt {
    Txt::detail(text).medium()
}

/// How wide a `tag_chip` is.
pub fn tag_width(ui: &Ui, text: &str) -> f32 {
    tag_text(text).galley(ui, 160.0).size().x + 14.0
}

/// A word on its tint: a tag, a state or a week.
pub fn tag_chip(ui: &mut Ui, text: &str, tint: Tint) -> Response {
    let look = theme().tint(tint);
    let galley = tag_text(text).color(look.text).galley(ui, 160.0);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 14.0, 20.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    ui.painter().rect_filled(rect, CornerRadius::same(5), look.paper);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, look.text);
    response
}

/// What a property chip shows before its words.
#[derive(Clone, Copy)]
pub enum Property<'a> {
    Icon(&'a str),
    /// The ring of a project with its share.
    Ring(Color32, f32),
    None,
}

/// One field of something, such as the day of a task. `name` is the name of the
/// field, which also stands there while it has no value. The second result is
/// true when Delete or Backspace cleared it.
pub fn property(ui: &mut Ui, sign: Property, name: &str, value: Option<&str>, open: bool) -> (Response, bool) {
    let t = theme();
    let word = value.unwrap_or(name);
    let ink = if value.is_some() { t.text } else { t.faint };
    let galley = Txt::new(word).size(13.0).color(ink).one_line().galley(ui, 220.0);
    let lead = if matches!(sign, Property::None) { 0.0 } else { 20.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + lead + 18.0, 28.0), Sense::click());
    let spoken = value.map_or_else(|| format!("{name}, not set"), |value| format!("{name}, {value}"));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
    let (painter, round) = (ui.painter(), CornerRadius::same(7));
    painter.rect_filled(rect, round, if open { t.picked } else { touch(&response) });
    let line = Stroke::new(1.0, t.line_strong);
    if value.is_some() || open {
        painter.rect_stroke(rect, round, line, StrokeKind::Inside);
    } else {
        dashed(painter, rect.shrink(0.5), 7.0, line, 3.0);
    }
    let center = pos2(rect.min.x + 16.0, rect.center().y);
    match sign {
        Property::Icon(icon) => {
            let color = if value.is_some() { t.muted } else { t.faint };
            icons::paint(painter, icon, center, 14.0, color, false);
        }
        Property::Ring(color, share) => super::progress_ring(painter, center, 13.0, color, share),
        Property::None => {}
    }
    painter.galley(pos2(rect.min.x + 9.0 + lead, rect.center().y - galley.size().y / 2.0), galley, ink);
    focus_ring(ui, &response, rect, 7);
    let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let cleared = value.is_some() && response.has_focus() && (pressed(Key::Delete) || pressed(Key::Backspace));
    (response, cleared)
}

/// A dashed outline with round corners.
pub fn dashed(painter: &egui::Painter, rect: Rect, radius: f32, line: Stroke, dash: f32) {
    let corners = [
        (rect.right_top(), vec2(-radius, radius), -90.0),
        (rect.right_bottom(), vec2(-radius, -radius), 0.0),
        (rect.left_bottom(), vec2(radius, -radius), 90.0),
        (rect.left_top(), vec2(radius, radius), 180.0),
    ];
    let mut path = Vec::with_capacity(25);
    for (corner, inward, from) in corners {
        for step in 0..=5 {
            let angle = f32::to_radians(from + 18.0 * step as f32);
            path.push(corner + inward + radius * egui::Vec2::angled(angle));
        }
    }
    path.push(path[0]);
    painter.extend(egui::Shape::dashed_line(&path, line, dash, dash));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_keeps_its_color() {
        assert_eq!(tag_tint("Print"), tag_tint("print"));
        let tints: Vec<Tint> = ["print", "phone", "money", "reading", "garden", ""].map(tag_tint).to_vec();
        assert!(!tints.contains(&Tint::Neutral));
        assert!(tints.iter().any(|tint| *tint != tints[0]));
    }
}
