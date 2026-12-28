use super::camera::Camera;
use super::index::Index;
use super::view::CanvasView;
use crate::shell::Shell;
use crate::theme::theme;
use core_model::Id;
use core_model::canvas::{Board, Kind};
use core_model::projects::Tint;
use eframe::egui;
use egui::epaint::Mesh;
use egui::{Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use geometry::Rect;
use std::sync::Arc;

pub const SIZE: egui::Vec2 = vec2(184.0, 124.0);

/// The boxes of a canvas, kept until the canvas changes.
#[derive(Default)]
pub struct Minimap {
    of: Option<(Id, u64, bool)>,
    /// Boxes in canvas units from the middle of the content, at zoom 1.
    mesh: Arc<Mesh>,
    content: Option<Rect>,
}

/// How the canvas fits into the small picture.
#[derive(Clone, Copy)]
struct Fit {
    middle: (f64, f64),
    scale: f64,
    rect: egui::Rect,
}

impl Fit {
    fn at(&self, x: f64, y: f64) -> egui::Pos2 {
        let away = |v: f64, middle: f64| ((v - middle) * self.scale) as f32;
        self.rect.center() + vec2(away(x, self.middle.0), away(y, self.middle.1))
    }

    fn world(&self, at: egui::Pos2) -> (f64, f64) {
        let away = at - self.rect.center();
        (self.middle.0 + f64::from(away.x) / self.scale, self.middle.1 + f64::from(away.y) / self.scale)
    }
}

/// Boxes for all objects. Very small ones are made larger so that they show.
pub fn boxes(board: &Board, index: &Index, content: Rect, scale: f64) -> Mesh {
    let t = theme();
    let mut mesh = Mesh::default();
    let (cx, cy) = content.center();
    let mut paint = |rect: Rect, color: egui::Color32| {
        let at = egui::pos2(((rect.x0 - cx) * scale) as f32, ((rect.y0 - cy) * scale) as f32);
        let size = vec2((rect.width() * scale) as f32, (rect.height() * scale) as f32).max(vec2(1.2, 1.2));
        mesh.add_colored_rect(egui::Rect::from_min_size(at, size), color);
    };
    let nodes = |groups: bool| board.nodes().filter(move |n| n.is_group() == groups && !index.hidden.contains(&n.id));
    for node in nodes(true).chain(nodes(false)) {
        let solid = if node.tint == Tint::Neutral { t.faint } else { t.tint(node.tint).solid };
        let color = match node.kind {
            Kind::Group { .. } => solid.gamma_multiply(0.22),
            Kind::Sticky { .. } => t.tint(node.tint).solid.gamma_multiply(0.8),
            Kind::Text { .. } | Kind::Ink { .. } => solid.gamma_multiply(0.45),
            _ => solid.gamma_multiply(0.75),
        };
        paint(node.rect(), color);
    }
    mesh
}

impl CanvasView {
    /// The whole canvas in a corner. A drag moves the view.
    pub(super) fn small_map(&mut self, ui: &mut Ui, shell: &Shell) {
        let t = theme();
        // The keyboard moves the view with the arrows, so it does not stop here.
        let (rect, response) = ui.allocate_exact_size(SIZE, Sense::CLICK | Sense::DRAG);
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Map of the canvas"));
        let (Some(lens), Some(board)) = (self.lens, self.board(shell)) else { return };
        let content = board.content_bounds().unwrap_or(Rect::new(-400.0, -300.0, 400.0, 300.0));
        let inner = rect.shrink(8.0);
        // Room around the content, so that the view can also be moved past it.
        let pad = content.width().max(content.height()) * 0.12;
        let shown = content.grow(pad);
        let across = f64::from(inner.width()) / shown.width().max(1.0);
        let scale = across.min(f64::from(inner.height()) / shown.height().max(1.0));
        let fit = Fit { middle: content.center(), scale, rect: inner };
        let now = (board.id().clone(), board.seq(), t.dark);
        let small = if self.map.of.as_ref() == Some(&now) && self.map.content == Some(content) {
            self.map.mesh.clone()
        } else {
            let mesh = Arc::new(boxes(board, &self.index, content, scale));
            self.map = Minimap { of: Some(now), mesh: mesh.clone(), content: Some(content) };
            mesh
        };
        let painter = ui.painter().with_clip_rect(rect.shrink(1.0));
        let mut mesh = Shape::Mesh(small);
        mesh.translate(inner.center().to_vec2());
        painter.add(mesh);
        let view = lens.visible();
        let frame = egui::Rect::from_min_max(fit.at(view.x0, view.y0), fit.at(view.x1, view.y1));
        let line = Stroke::new(1.25, t.muted);
        painter.rect(frame.intersect(rect.shrink(1.5)), 4, t.text.gamma_multiply(0.04), line, StrokeKind::Inside);
        let Some(pos) = response.interact_pointer_pos() else { return };
        let (x, y) = fit.world(pos);
        if response.drag_started() || response.dragged() {
            self.stop_glide();
            self.camera = Camera { x, y, zoom: self.camera.zoom };
            ui.ctx().request_repaint();
        } else if response.clicked() {
            self.go_to(shell, Camera { x, y, zoom: self.bound_for().zoom });
        }
    }
}
