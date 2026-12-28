use crate::icons;
use crate::kit::focus_ring;
use crate::theme::theme;
use eframe::egui;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::viewport::ResizeDirection;
use egui::{
    Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Role, Sense, Shape, Stroke, Ui, Vec2, ViewportCommand,
    WidgetInfo, pos2, vec2,
};

/// The room the window buttons take when the app draws them.
pub const BUTTONS_WIDTH: f32 = 104.0;

/// Lets an empty part of the top bar move the window. The keyboard has no use
/// for it, so Tab passes it by.
pub fn drag_area(ui: &mut Ui, rect: Rect, id: &str) {
    let response = ui.interact(rect, Id::unique(id), Sense::CLICK | Sense::DRAG);
    if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if response.double_clicked() {
        toggle_maximized(ui.ctx());
    }
}

fn toggle_maximized(ctx: &egui::Context) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
}

/// Minimize, maximize and close, for windows without a system frame.
pub fn window_buttons(ui: &mut Ui, corner: Pos2) {
    let t = theme();
    let ctx = ui.ctx().clone();
    let first = corner + vec2(8.0 - BUTTONS_WIDTH, crate::sidebar::TOP / 2.0 - 14.0);
    for (i, (icon, label)) in
        [("minimize", "Minimize"), ("maximize", "Maximize"), ("close", "Close window")].into_iter().enumerate()
    {
        let rect = Rect::from_min_size(first + vec2(i as f32 * 30.0, 0.0), Vec2::splat(28.0));
        let response = ui.interact(rect, Id::unique(("window button", i, ui.layer_id())), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        if response.hovered() {
            let fill = if i == 2 { t.danger.gamma_multiply(0.18) } else { t.hover };
            ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
        }
        let ink = if response.hovered() { t.text } else { t.muted };
        icons::paint(ui.painter(), icon, rect.center(), if i == 1 { 13.0 } else { 14.0 }, ink, false);
        focus_ring(ui, &response, rect, 7);
        if response.clicked() {
            match i {
                0 => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                1 => toggle_maximized(&ctx),
                _ => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }
}

/// Lets the edges of a window without a system frame resize it.
pub fn resize_edges(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let window = ctx.content_rect();
    let Some(at) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let near = 5.0;
    let (west, east) = (at.x - window.min.x < near, window.max.x - at.x < near);
    let (north, south) = (at.y - window.min.y < near, window.max.y - at.y < near);
    let (direction, cursor) = match (north, south, west, east) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (true, _, _, true) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (_, true, true, _) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (ResizeDirection::North, CursorIcon::ResizeNorth),
        (_, true, ..) => (ResizeDirection::South, CursorIcon::ResizeSouth),
        (_, _, true, _) => (ResizeDirection::West, CursorIcon::ResizeWest),
        (_, _, _, true) => (ResizeDirection::East, CursorIcon::ResizeEast),
        _ => return,
    };
    let edge = Rect::from_center_size(at, Vec2::splat(2.0));
    let response = ui.interact(edge, Id::unique(("window edge", ui.layer_id())), Sense::drag());
    ctx.set_cursor_icon(cursor);
    if response.drag_started_by(egui::PointerButton::Primary) || response.is_pointer_button_down_on() {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

/// Covers the corners of `rect` outside a rounded shape with `color`, for
/// content that fills the whole rectangle.
pub fn round_corners(painter: &Painter, rect: Rect, radius: CornerRadius, color: Color32) {
    let corners = [
        (rect.left_top(), vec2(1.0, 1.0), radius.nw),
        (rect.right_top(), vec2(-1.0, 1.0), radius.ne),
        (rect.left_bottom(), vec2(1.0, -1.0), radius.sw),
        (rect.right_bottom(), vec2(-1.0, -1.0), radius.se),
    ];
    for (corner, inward, radius) in corners {
        if radius == 0 {
            continue;
        }
        let r = f32::from(radius);
        let center = corner + inward * r;
        let arc: Vec<Pos2> = (0..=16)
            .map(|i| {
                let angle = std::f32::consts::FRAC_PI_2 * i as f32 / 16.0;
                pos2(center.x - inward.x * r * angle.cos(), center.y - inward.y * r * angle.sin())
            })
            .collect();
        let mut mesh = Mesh::default();
        let vertex = |pos: Pos2| Vertex { pos, uv: WHITE_UV, color };
        mesh.vertices.push(vertex(corner));
        mesh.vertices.extend(arc.iter().map(|p| vertex(*p)));
        for i in 1..=16 {
            mesh.add_triangle(0, i, i + 1);
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(arc, Stroke::new(1.0, color)));
    }
}
