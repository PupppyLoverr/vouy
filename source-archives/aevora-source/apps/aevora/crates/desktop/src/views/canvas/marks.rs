//! What is painted over the objects: what is chosen, where things will go, and
//! what the pointer can take hold of.

use super::drag::{Gesture, Moving};
use super::hit::{Hit, is_frame, owner};
use super::pen::{Look, Pen};
use super::scene::{Lit, corner, fold_spot};
use super::view::{CanvasView, Tool};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::Id;
use core_model::canvas::mind::branch;
use core_model::canvas::{Board, Kind, Node};
use eframe::egui;
use egui::epaint::RectShape;
use egui::{CornerRadius, Pos2, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use std::collections::HashMap;

/// How something lights up: it is held for a moment and then goes out.
#[derive(Clone, Copy, Debug)]
pub struct Glow {
    since: f64,
}

/// How strong the light is now, and how long it stays like this.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub strength: f32,
    pub wait: f64,
}

impl Glow {
    pub const HOLD: f64 = 0.7;
    const FADE: f64 = 0.18;

    pub fn start(now: f64) -> Self {
        Self { since: now }
    }

    pub fn at(self, now: f64, still: bool) -> Option<Light> {
        let left = self.since + Self::HOLD - now;
        if left > 0.0 {
            return Some(Light { strength: 1.0, wait: left });
        }
        let strength = (1.0 + left / Self::FADE) as f32;
        (!still && strength > 0.0).then_some(Light { strength, wait: 0.0 })
    }
}

impl CanvasView {
    pub(super) fn over(&self, pen: &mut Pen<'_>, board: &Board, shell: &Shell) {
        self.found(pen, board);
        self.hovered(pen, board);
        self.chosen_things(pen, board, shell);
        self.fold_buttons(pen, board);
        self.start_dots(pen, board);
        self.guides(pen);
        self.in_the_making(pen, board);
        self.lit(pen, board);
    }

    /// Lights up what was just brought into view.
    fn lit(&self, pen: &mut Pen<'_>, board: &Board) {
        let ctx = pen.painter.ctx().clone();
        let Some((id, light)) = self.light(&ctx) else { return };
        if let Some(node) = self.overlay.node(board, id) {
            let color = theme().accent.gamma_multiply(light.strength);
            self.outline(pen, node, pen.lens.rect(node.rect()).expand(4.0), Stroke::new(3.0, color));
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(light.wait));
    }

    fn light(&self, ctx: &egui::Context) -> Option<(&Id, Light)> {
        let still = ctx.global_style().animation_time == 0.0;
        let (id, glow) = self.glow.as_ref()?;
        Some((id, glow.at(ctx.input(|i| i.time), still)?))
    }

    /// The connectors that stand out now.
    pub(super) fn lit_wires(&self, ctx: &egui::Context, board: &Board) -> HashMap<Id, Lit> {
        let t = theme();
        let mut lit = HashMap::new();
        if let Some(Hit::Edge(id)) = &self.hover
            && matches!(self.tool, Tool::Select | Tool::Connector)
            && !self.wires.contains(id)
        {
            lit.insert(id.clone(), Lit { color: t.accent, strength: 0.6, wider: 1.5 });
        }
        let matches = self.search.iter().flat_map(|s| s.matches.iter().enumerate().map(|(at, id)| (at == s.at, id)));
        for (is_now, id) in matches.filter(|(_, id)| board.edge(id).is_some()) {
            let strength = if is_now { 1.0 } else { 0.5 };
            lit.insert(id.clone(), Lit { color: t.warn, strength, wider: 2.0 });
        }
        if let Some((id, light)) = self.light(ctx).filter(|(id, _)| board.edge(id).is_some()) {
            lit.insert(id.clone(), Lit { color: t.accent, strength: light.strength, wider: 3.0 });
        }
        lit
    }

    /// What the search found.
    fn found(&self, pen: &mut Pen<'_>, board: &Board) {
        let Some(search) = &self.search else { return };
        let color = theme().warn;
        for (at, id) in search.matches.iter().enumerate() {
            let strength = if at == search.at { 1.0 } else { 0.45 };
            let Some(node) = board.node(id) else { continue };
            let rect = pen.lens.rect(node.rect());
            if rect.intersects(pen.lens.area) {
                self.outline(pen, node, rect.expand(4.0), Stroke::new(2.0, color.gamma_multiply(strength)));
            }
        }
    }

    fn hovered(&self, pen: &mut Pen<'_>, board: &Board) {
        let Some(hit) = self.hover.as_ref().filter(|_| matches!(self.tool, Tool::Select | Tool::Connector)) else {
            return;
        };
        let color = theme().accent.gamma_multiply(0.55);
        match hit {
            Hit::Edge(_) => {}
            Hit::Inside(id) if board.node(id).is_some_and(is_frame) => {}
            other => {
                let Some(id) = other.node().map(|id| owner(board, id, self.entered.as_ref())) else { return };
                if self.selected.contains(&id) || self.typing.as_ref().is_some_and(|t| t.id == id) {
                    return;
                }
                if let Some(node) = board.node(&id) {
                    let rect = pen.lens.rect(node.rect());
                    self.outline(pen, node, rect.expand(2.0), Stroke::new(1.0, color));
                }
            }
        }
    }

    fn chosen_things(&self, pen: &mut Pen<'_>, board: &Board, shell: &Shell) {
        let t = theme();
        if let Some(group) = self.entered.as_ref().and_then(|id| self.overlay.node(board, id)) {
            let rect = pen.lens.rect(group.rect()).expand(2.0);
            let points = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
            let line = Stroke::new(1.0, t.accent.gamma_multiply(0.7));
            Shape::dashed_line(&points, line, 5.0, 4.0).into_iter().for_each(|s| pen.add(s));
        }
        let many = self.selected.len() > 1;
        let copies = matches!(&self.gesture, Gesture::Move(m) if m.copies);
        for id in self.selected.iter().filter(|_| !copies) {
            let Some(node) = self.overlay.node(board, id) else { continue };
            let rect = pen.lens.rect(node.rect());
            if !rect.expand(8.0).intersects(pen.lens.area) {
                continue;
            }
            let color = if node.locked { t.faint } else { t.accent };
            let width = if many { 1.5 } else { 2.0 };
            self.outline(pen, node, rect.expand(width / 2.0), Stroke::new(width, color));
        }
        if copies {
            for node in self.overlay.nodes.values().filter(|n| n.group.is_none() && n.topic_parent().is_none()) {
                let rect = pen.lens.rect(node.rect());
                self.outline(pen, node, rect.expand(2.5), Stroke::new(1.5, t.accent));
            }
        }
        self.chosen_wires(pen, board);
        let busy = !matches!(self.gesture, Gesture::Idle | Gesture::Press { .. } | Gesture::Resize(_));
        if busy || self.tool != Tool::Select {
            return;
        }
        if many && let Some(area) = self.handle_box(shell) {
            let rect = pen.lens.rect(area).expand(1.0);
            pen.add(RectShape::stroke(rect, 2, Stroke::new(1.0, t.accent.gamma_multiply(0.6)), StrokeKind::Middle));
        }
        // The sides can be dragged too, but four signs say enough.
        let spots = self.handle_spots(shell);
        let corners = spots.iter().filter(|((x, y), _)| *x != 0 && *y != 0).count();
        for ((x, y), spot) in spots {
            if corners == 0 || (x != 0 && y != 0) {
                handle(pen, spot);
            }
        }
    }

    fn chosen_wires(&self, pen: &mut Pen<'_>, board: &Board) {
        let t = theme();
        let only = self.wires.len() == 1 && self.selected.is_empty();
        for id in self.wires.iter().filter(|_| only) {
            let Some(edge) = self.overlay.edge(board, id) else { continue };
            let Some(path) = self.index.line(edge, |id| self.overlay.node(board, id)) else { continue };
            for (x, y) in [path.start(), path.end()] {
                let at = pen.lens.at(x, y);
                pen.add(Shape::circle_filled(at, 5.0, t.canvas));
                pen.add(Shape::circle_stroke(at, 5.0, Stroke::new(1.5, t.accent)));
            }
        }
    }

    /// A button that folds the branch below the topic under the pointer.
    fn fold_buttons(&self, pen: &mut Pen<'_>, board: &Board) {
        if pen.lens.zoom < 0.3 || !self.gesture.is_idle() {
            return;
        }
        let hovered = self.hover.as_ref().and_then(Hit::node);
        let mut shown: Vec<&Id> = hovered.into_iter().chain(self.selected.first()).collect();
        shown.dedup();
        for node in shown.into_iter().filter_map(|id| board.node(id)) {
            let open = matches!(node.kind, Kind::Topic { collapsed: false, .. });
            if !open || self.index.children.get(&node.id).is_none_or(Vec::is_empty) {
                continue;
            }
            let (x, y) = fold_spot(node, self.index.direction(&node.id), self.index.level(&node.id));
            let (at, radius) = (pen.lens.at(x, y), pen.lens.size(9.0).clamp(5.0, 14.0));
            let t = theme();
            let over = matches!(&self.hover, Some(Hit::Fold(id)) if *id == node.id);
            let ink = if over { t.accent } else { t.muted };
            pen.add(Shape::circle_filled(at, radius, t.canvas));
            pen.add(Shape::circle_stroke(at, radius, Stroke::new(1.25, ink)));
            let half = vec2(radius * 0.45, 0.0);
            pen.add(Shape::line_segment([at - half, at + half], Stroke::new(1.5, ink)));
        }
    }

    fn start_dots(&self, pen: &mut Pen<'_>, board: &Board) {
        let t = theme();
        let Some(pos) = pen.painter.ctx().input(|i| i.pointer.latest_pos()) else { return };
        if !matches!(self.gesture, Gesture::Idle) || self.ask.is_some() || !self.is_over() {
            return;
        }
        let Some(node) = self.dotted(board, pos) else { return };
        for (_, at) in self.dots_of(board, pen.lens, node) {
            let near = at.distance(pos) < 9.0;
            let radius = if near { 6.5 } else { 4.0 };
            pen.add(Shape::circle_filled(at, radius, if near { t.accent } else { t.accent.gamma_multiply(0.75) }));
            if near {
                let line = Stroke::new(1.5, t.on_accent);
                pen.add(Shape::line_segment([at - vec2(3.0, 0.0), at + vec2(3.0, 0.0)], line));
                pen.add(Shape::line_segment([at - vec2(0.0, 3.0), at + vec2(0.0, 3.0)], line));
            }
        }
    }

    fn guides(&self, pen: &mut Pen<'_>) {
        let color = theme().accent;
        for hint in &self.hints {
            let (a, b) = (pen.lens.at(hint.from.0, hint.from.1), pen.lens.at(hint.to.0, hint.to.1));
            pen.add(Shape::line_segment([a, b], Stroke::new(1.0, color)));
            if hint.gap {
                let tick = if (a.y - b.y).abs() < 0.5 { vec2(0.0, 4.0) } else { vec2(4.0, 0.0) };
                for end in [a, b] {
                    pen.add(Shape::line_segment([end - tick, end + tick], Stroke::new(1.0, color)));
                }
            }
        }
    }

    /// Previews of what comes out when the button is let go.
    fn in_the_making(&self, pen: &mut Pen<'_>, board: &Board) {
        let t = theme();
        let wash = t.accent.gamma_multiply(0.12);
        match &self.gesture {
            Gesture::Marquee { from, to, .. } => {
                let rect = egui::Rect::from_two_pos(pen.lens.at(from.0, from.1), pen.lens.at(to.0, to.1));
                pen.add(RectShape::new(rect, 3, wash, Stroke::new(1.0, t.accent), StrokeKind::Inside));
            }
            Gesture::Frame { from, to } => {
                let rect = egui::Rect::from_two_pos(pen.lens.at(from.0, from.1), pen.lens.at(to.0, to.1));
                pen.add(RectShape::new(rect, 6, wash, Stroke::new(1.5, t.accent), StrokeKind::Inside));
            }
            Gesture::Move(moving) => self.landing(pen, board, moving),
            Gesture::Connect(connecting) => {
                if let Some(node) = connecting.target.as_ref().and_then(|id| board.node(id)) {
                    let rect = pen.lens.rect(node.rect()).expand(3.0);
                    self.outline(pen, node, rect, Stroke::new(2.5, t.accent));
                }
            }
            Gesture::Ink(points) => {
                let line: Vec<_> = points.iter().map(|(x, y)| pen.lens.at(*x, *y)).collect();
                let tint = self.defaults.pen;
                let neutral = tint == core_model::projects::Tint::Neutral;
                let color = if neutral { t.soft } else { t.tint(tint).solid };
                let width = pen.lens.size(f64::from(self.defaults.width)).clamp(1.0, 24.0);
                pen.add(Shape::line(line, Stroke::new(width, color)));
            }
            Gesture::Erase(at) => pen.add(Shape::circle_stroke(*at, 7.0, Stroke::new(1.5, t.muted))),
            _ => {}
        }
    }

    fn landing(&self, pen: &mut Pen<'_>, board: &Board, moving: &Moving) {
        let t = theme();
        if let Some(node) = moving.frame.as_ref().and_then(|id| board.node(id)) {
            let rect = pen.lens.rect(node.rect());
            self.outline(pen, node, rect.expand(1.0), Stroke::new(2.0, t.accent.gamma_multiply(0.8)));
        }
        let Some(drop) = &moving.drop else { return };
        let Some(parent) = board.node(&drop.parent) else { return };
        let rect = pen.lens.rect(parent.rect());
        self.outline(pen, parent, rect.expand(3.0), Stroke::new(2.0, t.accent));
        let level = self.index.level(&parent.id) + 1;
        let path = branch(parent.rect(), drop.place, level, self.index.direction(&parent.id));
        pen.line(&path, &Look { dashed: true, ..Look::plain(t.accent, 2.0) });
        let place = pen.lens.rect(drop.place);
        let radius = pen.lens.size(10.0).min(60.0) as u8;
        let line = Stroke::new(1.5, t.accent);
        pen.add(RectShape::new(place, radius, t.accent.gamma_multiply(0.16), line, StrokeKind::Inside));
    }
}

impl CanvasView {
    /// A line around an object that follows its corners.
    fn outline(&self, pen: &mut Pen<'_>, node: &Node, rect: egui::Rect, stroke: Stroke) {
        let grown = (rect.width() - pen.lens.size(node.w)) / 2.0;
        let radius = (pen.lens.size(corner(node, self.index.level(&node.id))) + grown.max(0.0)).min(200.0);
        pen.add(RectShape::stroke(rect, CornerRadius::same(radius as u8), stroke, StrokeKind::Middle));
    }
}

fn handle(pen: &mut Pen<'_>, spot: egui::Rect) {
    let t = theme();
    pen.add(RectShape::new(spot, 2, t.canvas, Stroke::new(1.5, t.accent), StrokeKind::Inside));
}

/// What a bar next to something chosen keeps away from.
pub struct Around {
    /// Other bars, and the line of a chosen connector. They are never covered.
    pub fixed: Vec<egui::Rect>,
    /// Other objects. They are covered when there is no better place.
    pub things: Vec<egui::Rect>,
    /// How far the bar is from what is chosen.
    pub gap: f32,
}

impl Default for Around {
    fn default() -> Self {
        Self { fixed: Vec::new(), things: Vec::new(), gap: 12.0 }
    }
}

/// The middle of a bar of `size` that is near `rect` and does not cover it. It
/// goes under the object, over it or to one side, wherever there is room. When
/// the object fills the whole area, the bar is at the top.
pub fn beside(rect: egui::Rect, area: egui::Rect, size: Vec2, around: &Around) -> Pos2 {
    const FAR: f32 = 150.0;
    let half = size / 2.0;
    let edge = (half + Vec2::splat(6.0)).min(area.size() / 2.0);
    let room = area.shrink2(edge);
    let middle = room.clamp(rect.intersect(area).center());
    let walk = |from: Pos2, way: Vec2, things: bool| {
        let in_way = |at: Pos2| {
            let bar = egui::Rect::from_center_size(at, size);
            let things = around.things.iter().filter(|_| things);
            around.fixed.iter().chain(things).find(|r| r.expand(5.0).intersects(bar))
        };
        let past = |r: &egui::Rect, at: Pos2| match (way.x, way.y) {
            (_, y) if y < 0.0 => pos2(at.x, r.min.y - 6.0 - half.y),
            (_, y) if y > 0.0 => pos2(at.x, r.max.y + 6.0 + half.y),
            (x, _) if x < 0.0 => pos2(r.min.x - 6.0 - half.x, at.y),
            _ => pos2(r.max.x + 6.0 + half.x, at.y),
        };
        let steps = std::iter::successors(Some(from), |at| in_way(*at).map(|r| past(r, *at)));
        let at = steps.take(12).last()?;
        let far = at.distance(from);
        (room.expand(0.5).contains(at) && in_way(at).is_none() && far <= FAR).then_some((at, far))
    };
    let above = (pos2(middle.x, rect.min.y - around.gap - half.y), vec2(0.0, -1.0));
    let below = (pos2(middle.x, rect.max.y + around.gap + half.y), vec2(0.0, 1.0));
    let right = (pos2(rect.max.x + around.gap + half.x, middle.y), vec2(1.0, 0.0));
    let left = (pos2(rect.min.x - around.gap - half.x, middle.y), vec2(-1.0, 0.0));
    let nearest = |ways: [(Pos2, Vec2); 2], things: bool| {
        let found = ways.into_iter().filter_map(|(from, way)| walk(from, way, things));
        found.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(at, _)| at)
    };
    let beside = [true, false]
        .into_iter()
        .find_map(|things| nearest([above, below], things).or_else(|| nearest([right, left], things)));
    let top = || walk(pos2(middle.x, room.min.y), vec2(0.0, 1.0), false).map(|(at, _)| at);
    beside.or_else(top).unwrap_or(pos2(middle.x, room.min.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: egui::Rect = egui::Rect::from_min_max(Pos2::ZERO, pos2(900.0, 700.0));
    const SIZE: Vec2 = vec2(180.0, 40.0);

    fn boxed(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
        egui::Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    fn bar(chosen: egui::Rect, fixed: &[egui::Rect], things: &[egui::Rect]) -> egui::Rect {
        let around = Around { fixed: fixed.to_vec(), things: things.to_vec(), ..Around::default() };
        egui::Rect::from_center_size(beside(chosen, AREA, SIZE, &around), SIZE)
    }

    #[test]
    fn a_bar_stays_near_and_covers_nothing_else() {
        let chosen = boxed(300.0, 300.0, 100.0, 40.0);
        let place = |others: &[egui::Rect]| bar(chosen, &[], others);
        let alone = place(&[]);
        assert!((alone.max.y - (chosen.min.y - 12.0)).abs() < 0.5, "{alone} is 12 over {chosen}");
        let above = chosen.translate(vec2(0.0, -60.0));
        let below = place(&[above]);
        assert!(below.min.y >= chosen.max.y);
        let both = [above, chosen.translate(vec2(0.0, 60.0)), chosen.translate(vec2(0.0, 120.0))];
        let free = place(&both);
        assert!(both.iter().all(|r| !r.intersects(free)) && free.max.y <= above.min.y);
    }

    #[test]
    fn a_bar_goes_to_the_side_of_something_tall() {
        let tall = boxed(300.0, -50.0, 100.0, 900.0);
        let right = bar(tall, &[], &[]);
        assert!(right.min.x > tall.max.x && AREA.contains_rect(right));
        let left = bar(boxed(700.0, -50.0, 300.0, 900.0), &[], &[]);
        assert!(left.max.x < 700.0 && AREA.contains_rect(left));
        let everything = bar(AREA.expand(50.0), &[], &[]);
        assert!(AREA.contains_rect(everything) && everything.min.y < 10.0);
    }

    #[test]
    fn a_bar_never_lies_on_another_bar() {
        let dock = boxed(200.0, 640.0, 500.0, 50.0);
        let agent = boxed(300.0, 10.0, 300.0, 40.0);
        for (x, y) in (0..18).flat_map(|x| (0..14).map(move |y| (x as f32 * 50.0, y as f32 * 50.0))) {
            for (w, h) in [(60.0, 40.0), (400.0, 300.0), (900.0, 700.0), (100.0, 1_500.0)] {
                let chosen = boxed(x, y, w, h).translate(vec2(-w / 2.0, -h / 2.0));
                let at = bar(chosen, &[dock, agent], &[]);
                assert!(AREA.contains_rect(at), "{chosen}: {at} leaves the canvas");
                assert!(!at.intersects(dock) && !at.intersects(agent), "{chosen}: {at} covers a bar");
            }
        }
    }
}
