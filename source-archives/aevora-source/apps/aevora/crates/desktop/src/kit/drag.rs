//! What can be dragged from one part of the window to another. It sits on the
//! drag and drop of egui, so Escape and letting go end it everywhere.

use super::Txt;
use crate::theme::{Level, raised, theme};
use core_model::Id;
use core_model::projects::Tint;
use eframe::egui;
use egui::epaint::RectShape;
use egui::{Area, Context, CornerRadius, DragAndDrop, Order, Rect, Response, Sense, Stroke, Ui, vec2};
use jiff::civil::Date;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dragged {
    Tasks(Vec<Id>),
    Page(Id),
    Event { id: Id, key: Date },
}

struct Load {
    dragged: Dragged,
    title: String,
}

fn tint() -> egui::Id {
    egui::Id::unique("tint of what is dragged")
}

/// What `begin` started is drawn as a tile in this color, a little tilted.
pub fn tinted(ui: &Ui, response: &Response, color: Tint) {
    if response.drag_started() {
        ui.data_mut(|d| d.insert_temp(tint(), color));
    }
}

/// How strong a row is in its place while it is dragged.
pub const LEFT: f32 = 0.45;
/// How wide the copy at the pointer gets.
const WIDEST: f32 = 220.0;

/// Starts to drag when `response` was pulled. `title` stands at the pointer.
pub fn begin(ui: &Ui, response: &Response, dragged: Dragged, title: &str) {
    if response.drag_started() {
        DragAndDrop::set_payload(ui.ctx(), Load { dragged, title: title.into() });
        ui.data_mut(|d| d.remove::<Tint>(tint()));
    }
}

/// What is dragged now, wherever the pointer is.
pub fn current(ctx: &Context) -> Option<Dragged> {
    DragAndDrop::payload::<Load>(ctx).map(|load| load.dragged.clone())
}

/// What is held over `rect`.
pub fn hovering(ui: &Ui, rect: Rect) -> Option<Dragged> {
    current(ui.ctx()).filter(|_| ui.rect_contains_pointer(rect))
}

/// What was let go over `rect` in this frame. It is taken, so only one place
/// gets it.
pub fn take_drop(ui: &Ui, rect: Rect) -> Option<Dragged> {
    let dropped = ui.input(|i| i.pointer.any_released()) && ui.rect_contains_pointer(rect);
    let taken = if dropped { DragAndDrop::take_payload::<Load>(ui.ctx()) } else { None };
    taken.map(|load| load.dragged.clone())
}

/// Shows that what is dragged can be let go here.
pub fn paint_place(ui: &Ui, rect: Rect, radius: u8) {
    let t = theme();
    ui.painter().rect_filled(rect, CornerRadius::same(radius), t.accent_wash);
    super::chips::dashed(ui.painter(), rect.shrink(0.75), f32::from(radius), Stroke::new(1.5, t.accent), 4.0);
}

/// For a view that draws what is held in its own way, in this frame.
pub fn hide_copy(ctx: &Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("own copy"), pass));
}

/// Draws the copy at the pointer. For the app, once in a frame.
pub fn paint_copy(ctx: &Context) {
    let own = ctx.data(|d| d.get_temp::<u64>(egui::Id::unique("own copy")));
    if own.is_some_and(|pass| pass + 1 >= ctx.cumulative_pass_nr()) {
        return;
    }
    let Some(load) = DragAndDrop::payload::<Load>(ctx) else { return };
    let Some(at) = ctx.pointer_interact_pos() else { return };
    let words = match &load.dragged {
        Dragged::Tasks(ids) if ids.len() > 1 => format!("{} tasks", ids.len()),
        _ if load.title.trim().is_empty() => "Untitled".into(),
        _ => load.title.clone(),
    };
    let area = Area::new(egui::Id::unique("dragged")).order(Order::Tooltip).interactable(false);
    if let Some(color) = ctx.data(|d| d.get_temp::<Tint>(tint())) {
        area.fixed_pos(at + vec2(4.0, 2.0)).constrain(false).show(ctx, |ui| tile(ui, words, color));
        return;
    }
    area.fixed_pos(at + vec2(10.0, 8.0)).constrain(false).show(ctx, |ui| {
        let galley = Txt::new(words).one_line().galley(ui, WIDEST - 20.0);
        let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(20.0, 10.0), Sense::hover());
        ui.painter().add(raised(rect, 7, theme().menu, Level::Two));
        ui.painter().galley(rect.min + vec2(10.0, 5.0), galley, theme().text);
    });
}

/// How far a tile is tilted, in degrees.
const TILT: f32 = 1.8;

fn tile(ui: &mut Ui, words: String, color: Tint) {
    let t = theme();
    let look = t.tint(color);
    let galley = Txt::new(words).medium().color(look.text).one_line().galley(ui, WIDEST - 30.0);
    let size = vec2((galley.size().x + 30.0).max(120.0), 32.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let still = ui.style().animation_time <= 0.0;
    let angle = if still { 0.0 } else { TILT.to_radians() };
    let turn = egui::emath::Rot2::from_angle(angle);
    let at = |point: egui::Pos2| rect.center() + turn * (point - rect.center());
    let shape = |rect: Rect, radius: u8, fill| {
        let center = at(rect.center());
        RectShape::filled(Rect::from_center_size(center, rect.size()), radius, fill).with_angle(angle)
    };
    let shadow =
        shape(rect.expand(1.0).translate(vec2(0.0, 2.0)), 8, t.shadow.gamma_multiply(0.5)).with_blur_width(10.0);
    ui.painter().add(shadow);
    ui.painter().add(shape(rect, 7, t.menu));
    let edge = Stroke::new(1.0, look.solid.gamma_multiply(0.35));
    let body = shape(rect, 7, look.paper);
    ui.painter().add(RectShape { stroke: edge, ..body });
    let bar = Rect::from_min_max(rect.min + vec2(5.0, 6.0), egui::pos2(rect.min.x + 8.0, rect.max.y - 6.0));
    ui.painter().add(shape(bar, 2, look.solid));
    let words = at(egui::pos2(rect.min.x + 17.0, rect.center().y - galley.size().y / 2.0));
    ui.painter().add(egui::epaint::TextShape::new(words, galley, look.text).with_angle(angle));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers, PointerButton, Pos2, pos2};
    use egui_kittest::Harness;

    const FROM: Rect = Rect { min: pos2(10.0, 10.0), max: pos2(110.0, 40.0) };
    const TO: Rect = Rect { min: pos2(10.0, 100.0), max: pos2(110.0, 140.0) };

    fn harness() -> Harness<'static, Vec<Dragged>> {
        let app = |ui: &mut Ui, dropped: &mut Vec<Dragged>| {
            crate::fonts::install(ui.ctx());
            let row = ui.interact(FROM, egui::Id::unique("row"), Sense::click_and_drag());
            begin(ui, &row, Dragged::Tasks(vec![Id::new("task")]), "Water the seedlings");
            if hovering(ui, TO).is_some() {
                paint_place(ui, TO, 7);
            }
            dropped.extend(take_drop(ui, TO));
            // A second place over the first gets nothing.
            dropped.extend(take_drop(ui, TO));
            paint_copy(ui.ctx());
        };
        let mut harness = Harness::builder().with_size([300.0, 200.0]).build_ui_state(app, Vec::new());
        harness.run_steps(2);
        harness
    }

    fn button(harness: &mut Harness<Vec<Dragged>>, pos: Pos2, pressed: bool) {
        harness.event(egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.run_steps(1);
    }

    fn pull(harness: &mut Harness<Vec<Dragged>>) {
        harness.event(egui::Event::PointerMoved(FROM.center()));
        harness.run_steps(1);
        button(harness, FROM.center(), true);
        for pos in [FROM.center() + vec2(0.0, 20.0), TO.center()] {
            harness.event(egui::Event::PointerMoved(pos));
            harness.run_steps(2);
        }
    }

    #[test]
    fn what_is_dropped_arrives_once() {
        let mut harness = harness();
        pull(&mut harness);
        assert!(current(&harness.ctx).is_some());
        button(&mut harness, TO.center(), false);
        assert_eq!(harness.state().len(), 1);
        assert!(current(&harness.ctx).is_none());
    }

    #[test]
    fn escape_ends_a_drag() {
        let mut harness = harness();
        pull(&mut harness);
        harness.key_press(Key::Escape);
        harness.run_steps(2);
        button(&mut harness, TO.center(), false);
        assert!(harness.state().is_empty());
    }
}
