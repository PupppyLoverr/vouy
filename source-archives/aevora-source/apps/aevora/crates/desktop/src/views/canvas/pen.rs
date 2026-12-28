use super::camera::Lens;
use super::words::Block;
use crate::icons;
use crate::theme::theme;
use core_model::canvas::Head;
use core_model::canvas::route::{self, Path, Point};
use eframe::egui;
use egui::epaint::{CubicBezierShape, Mesh, PathShape, PathStroke, RectShape, TextShape, Vertex, WHITE_UV};
use egui::{Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, TextureId, pos2, vec2};

/// Boxes smaller than this are painted as plain rectangles.
const PLAIN: f32 = 14.0;
/// Round corners with a smaller radius than this cannot be made out.
const SQUARE: f64 = 2.0;
/// Lines shorter than this have no arrows.
const TINY: f32 = 10.0;
/// Room for this many boxes is made at once.
const ROOM: usize = 64;
pub const LINE: f64 = 1.5;
const HEAD: f64 = 9.0;

/// Collects shapes for the canvas in the order they are painted. Plain boxes
/// that follow each other become one mesh.
pub struct Pen<'a> {
    pub painter: egui::Painter,
    pub lens: &'a Lens,
    shapes: Vec<Shape>,
    flat: Mesh,
}

impl<'a> Pen<'a> {
    pub fn new(painter: egui::Painter, lens: &'a Lens) -> Self {
        Self { painter, lens, shapes: Vec::new(), flat: Mesh::default() }
    }

    fn settle(&mut self) {
        if !self.flat.is_empty() {
            self.shapes.push(Shape::mesh(std::mem::take(&mut self.flat)));
        }
    }

    pub fn finish(&mut self) {
        self.settle();
        self.painter.extend(std::mem::take(&mut self.shapes));
    }

    pub fn add(&mut self, shape: impl Into<Shape>) {
        self.settle();
        self.shapes.push(shape.into());
    }

    pub fn plain(&mut self, rect: Rect, color: Color32) {
        // Things that are far away still leave a mark.
        let size = vec2(rect.width().max(1.0), rect.height().max(1.0));
        if self.flat.is_empty() {
            self.flat.reserve_vertices(4 * ROOM);
            self.flat.reserve_triangles(2 * ROOM);
        }
        self.flat.add_colored_rect(Rect::from_min_size(rect.min, size), color);
    }

    pub fn icon(&mut self, name: &str, center: Pos2, size: f32, color: Color32) {
        // Few sizes, because every size is kept as a picture of its own.
        let step = if size < 28.0 { 2.0 } else { 8.0 };
        let size = (size / step).round().max(1.0) * step;
        if size >= 6.0 {
            self.finish();
            icons::paint(&self.painter, name, center, size, color, false);
        }
    }

    /// A box with round corners. `radius` counts in canvas units.
    pub fn boxed(&mut self, rect: Rect, radius: f64, fill: Color32, stroke: Stroke) {
        let radius = radius * self.lens.zoom;
        if radius < SQUARE && rect.width().min(rect.height()) < PLAIN {
            let color = if fill.a() > 0 { fill } else { stroke.color.gamma_multiply(0.5) };
            return self.plain(rect, color);
        }
        if radius < SQUARE && fill.is_opaque() {
            // Two rectangles go into the common mesh, a shape with a line would not.
            if stroke.color.a() > 0 {
                self.plain(rect, stroke.color);
            }
            let inner = if stroke.color.a() > 0 { rect.shrink(stroke.width) } else { rect };
            return self.plain(inner, fill);
        }
        let radius = radius.clamp(0.0, 255.0) as u8;
        self.add(RectShape::new(rect, CornerRadius::same(radius), fill, stroke, StrokeKind::Inside));
    }

    pub fn ellipse(&mut self, rect: Rect, fill: Color32, stroke: Stroke) {
        self.polygon(around(rect, self.painter.ctx().pixels_per_point()), fill, stroke);
    }

    pub fn polygon(&mut self, points: Vec<Pos2>, fill: Color32, stroke: Stroke) {
        self.add(PathShape { points, closed: true, fill, stroke: PathStroke::from(stroke) });
    }

    pub fn picture(&mut self, rect: Rect, radius: f64, texture: TextureId, size: [u32; 2]) {
        let radius = CornerRadius::same((radius * self.lens.zoom).clamp(0.0, 255.0) as u8);
        self.add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture, cover(rect, size)));
    }

    /// Texts of one object, laid out for `made` and shown at the zoom of the lens.
    pub fn words(&mut self, corner: Pos2, blocks: &[Block], made: f64) {
        let t = theme();
        let scale = (self.lens.zoom / made) as f32;
        for block in blocks {
            let at = corner + block.at * self.lens.zoom as f32;
            let mut shape = TextShape::new(at, block.galley.clone(), t.text);
            if (scale - 1.0).abs() > 0.001 {
                shape.pos = Pos2::ZERO;
                shape.transform(egui::emath::TSTransform::new(at.to_vec2(), scale));
            }
            self.add(shape);
            for (place, done) in &block.boxes {
                let place = Rect::from_min_max(at + place.min.to_vec2() * scale, at + place.max.to_vec2() * scale);
                self.todo(place, *done);
            }
        }
    }

    /// The box of a to-do or a task.
    pub fn todo(&mut self, rect: Rect, done: bool) {
        let t = theme();
        let radius = CornerRadius::same((rect.width() * 0.3) as u8);
        if !done {
            let stroke = Stroke::new((rect.width() / 11.0).max(1.0), t.box_line);
            return self.add(RectShape::stroke(rect, radius, stroke, StrokeKind::Inside));
        }
        self.add(RectShape::filled(rect, radius, t.good_fill));
        let at = |x: f32, y: f32| rect.min + vec2(rect.width() * x, rect.height() * y);
        let stroke = Stroke::new((rect.width() / 8.0).max(1.0), t.canvas);
        self.add(Shape::line(vec![at(0.25, 0.53), at(0.44, 0.71), at(0.76, 0.32)], stroke));
    }

    /// A text that is too small to read, as a bar for every line.
    pub fn bars(&mut self, corner: Pos2, slot: &super::words::Slot, text: &str, color: Color32) {
        let zoom = self.lens.zoom as f32;
        let step = slot.style.line as f32 * zoom;
        let font = slot.style.font as f32 * zoom;
        if font < 1.3 {
            return;
        }
        let (full, thick) = (slot.width as f32 * zoom, (font * 0.46).max(1.0));
        let per_line = (slot.width / (slot.style.font * 0.5)).max(1.0);
        let mut row = 0;
        for line in text.lines() {
            let mut left = line.chars().count() as f64;
            while left > 0.0 && row < slot.rows() {
                let width = full * (left / per_line).min(1.0) as f32;
                let x = (full - width) * slot.style.align.to_factor();
                let y = slot.y as f32 * zoom + row as f32 * step + (step - thick) / 2.0;
                let at = corner + vec2(slot.x as f32 * zoom + x, y);
                self.plain(Rect::from_min_size(at, vec2(width, thick)), color);
                left -= per_line;
                row += 1;
            }
        }
    }

    fn points(&self, path: &Path) -> Vec<Pos2> {
        path.points().iter().map(|(x, y)| self.lens.at(*x, *y)).collect()
    }

    /// The line of a connector, a branch or a preview of one.
    pub fn line(&mut self, path: &Path, look: &Look) {
        let mut points = self.points(path);
        let (tail, tip) = (path.start_direction(), path.end_direction());
        let ends = [(0, tail, look.gaps[0]), (points.len().saturating_sub(1), tip, look.gaps[1])];
        for (at, (x, y), gap) in ends {
            if let Some(point) = points.get_mut(at) {
                *point -= vec2(x as f32, y as f32) * self.lens.size(gap);
            }
        }
        let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) else { return };
        if points.iter().all(|p| p.distance(first) < TINY) {
            if first.distance(last) > 2.0 {
                self.add(Shape::line_segment([first, last], Stroke::new(look.width, look.color)));
            }
            return;
        }
        let stroke = Stroke::new(look.width, look.color);
        match <[Pos2; 4]>::try_from(points.as_slice()) {
            _ if look.dashed => {
                let flat: Vec<Pos2> = if path.is_curved() {
                    CubicBezierShape::from_points_stroke(
                        <[Pos2; 4]>::try_from(points.as_slice()).unwrap_or([first, first, last, last]),
                        false,
                        Color32::TRANSPARENT,
                        stroke,
                    )
                    .flatten(Some(0.4))
                } else {
                    points
                };
                let (dash, gap) = (self.lens.size(7.0).max(3.0), self.lens.size(5.0).max(2.5));
                self.settle();
                self.shapes.extend(Shape::dashed_line(&flat, stroke, dash, gap));
            }
            Ok(four) if path.is_curved() => {
                self.add(CubicBezierShape::from_points_stroke(four, false, Color32::TRANSPARENT, stroke));
            }
            _ => {
                let round = self.lens.size(10.0);
                self.add(Shape::line(rounded(&points, round), stroke));
            }
        }
        self.head(look.end, last, tip, look);
        self.head(look.start, first, tail, look);
    }

    /// A line whose width goes evenly from the first to the second of `widths`,
    /// in points. Many of them become one mesh.
    pub fn taper(&mut self, path: &Path, widths: [f32; 2], color: Color32) {
        let points = self.points(path);
        let Ok([a, b, c, d]) = <[Pos2; 4]>::try_from(points.as_slice()) else { return };
        let steps = (a.distance(d) / 4.0).clamp(4.0, 60.0) as usize;
        let at = |i: usize| {
            let (p, q) = (i as f32 / steps as f32, 1.0 - i as f32 / steps as f32);
            let sum = |f: fn(Pos2) -> f32| {
                q * q * q * f(a) + 3.0 * q * q * p * f(b) + 3.0 * q * p * p * f(c) + p * p * p * f(d)
            };
            pos2(sum(|p| p.x), sum(|p| p.y))
        };
        self.strip(&(0..=steps).map(at).collect::<Vec<_>>(), widths, color);
    }

    fn strip(&mut self, points: &[Pos2], widths: [f32; 2], color: Color32) {
        let soft = 0.5 / self.painter.ctx().pixels_per_point();
        let first = self.flat.vertices.len() as u32;
        let last = points.len().saturating_sub(1);
        let mut put = |pos: Pos2, color: Color32| self.flat.vertices.push(Vertex { pos, uv: WHITE_UV, color });
        for (i, at) in points.iter().enumerate() {
            let (before, after) = (points[i.saturating_sub(1)], points[(i + 1).min(last)]);
            let side = (after - before).normalized().rot90();
            let half = egui::lerp(widths[0]..=widths[1], i as f32 / last.max(1) as f32) / 2.0;
            put(*at - side * (half + soft), Color32::TRANSPARENT);
            put(*at - side * (half - soft).max(0.0), color);
            put(*at + side * (half - soft).max(0.0), color);
            put(*at + side * (half + soft), Color32::TRANSPARENT);
        }
        for piece in 0..last as u32 {
            for lane in 0..3 {
                let from = first + piece * 4 + lane;
                self.flat.add_triangle(from, from + 1, from + 4);
                self.flat.add_triangle(from + 1, from + 4, from + 5);
            }
        }
    }

    /// A level line with soft edges.
    pub fn rule(&mut self, from: Pos2, to: Pos2, width: f32, color: Color32) {
        self.strip(&[from, to], [width, width], color);
    }

    fn head(&mut self, head: Head, tip: Pos2, direction: Point, look: &Look) {
        let tip = self.lens.world(tip);
        match head {
            Head::None => {}
            Head::Arrow => {
                let size = f64::from(self.lens.size(HEAD).clamp(4.0, 40.0)) / self.lens.zoom;
                let points = route::arrow_head(tip, direction, size).map(|(x, y)| self.lens.at(x, y));
                self.add(Shape::line(points.to_vec(), Stroke::new(look.width, look.color)));
            }
            Head::Dot => {
                let radius = self.lens.size(4.0).max(2.0);
                self.add(Shape::circle_filled(self.lens.at(tip.0, tip.1), radius, look.color));
            }
        }
    }
}

/// How a line is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub color: Color32,
    pub width: f32,
    pub dashed: bool,
    pub start: Head,
    pub end: Head,
    /// How far the line ends before both its ends, in canvas units.
    pub gaps: [f64; 2],
}

impl Look {
    pub fn plain(color: Color32, width: f32) -> Self {
        Self { color, width, dashed: false, start: Head::None, end: Head::None, gaps: [0.0; 2] }
    }
}

/// The outline of an ellipse, with as many points as it takes to look round.
fn around(rect: Rect, pixels_per_point: f32) -> Vec<Pos2> {
    let radius = rect.size() / 2.0;
    let count = (7.0 * (radius.max_elem() * pixels_per_point).sqrt()).clamp(12.0, 400.0) as usize;
    let turn = std::f32::consts::TAU / count as f32;
    (0..count).map(|i| rect.center() + egui::Vec2::angled(i as f32 * turn) * radius).collect()
}

/// The part of a picture that fills `rect` without stretching it.
pub fn cover(rect: Rect, size: [u32; 2]) -> Rect {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let (want, have) = (rect.width() / rect.height().max(0.01), w / h);
    let (x, y) = if want > have { (1.0, have / want) } else { (want / have, 1.0) };
    Rect::from_center_size(pos2(0.5, 0.5), vec2(x, y))
}

/// Lines with round corners, for connectors that turn.
fn rounded(points: &[Pos2], radius: f32) -> Vec<Pos2> {
    let mut out = Vec::with_capacity(points.len() * 6);
    for (i, at) in points.iter().enumerate() {
        let around = (i.checked_sub(1).and_then(|p| points.get(p)), points.get(i + 1));
        let (Some(before), Some(after)) = around else {
            out.push(*at);
            continue;
        };
        let (a, b) = (*before - *at, *after - *at);
        let reach = radius.min(a.length() / 2.0).min(b.length() / 2.0);
        if reach < 1.0 {
            out.push(*at);
            continue;
        }
        let (from, to) = (*at + a.normalized() * reach, *at + b.normalized() * reach);
        for step in 0..=6 {
            let part = step as f32 / 6.0;
            let (p, q) = (from.lerp(*at, part), at.lerp(to, part));
            out.push(p.lerp(q, part));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fills_its_box_without_being_stretched() {
        let square = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        let part = cover(square, [400, 200]);
        assert!((part.width() - 0.5).abs() < 1e-6 && (part.height() - 1.0).abs() < 1e-6);
        let part = cover(square, [200, 400]);
        assert!((part.width() - 1.0).abs() < 1e-6 && (part.height() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn an_ellipse_looks_round_at_every_size() {
        for (w, h) in [(16.0, 16.0), (160.0, 100.0), (300.0, 300.0), (4_000.0, 300.0)] {
            let points = around(Rect::from_center_size(Pos2::ZERO, vec2(w, h)), 1.5);
            // How far the middle of each straight piece is from the true line, in pixels.
            let gap = |(a, b): (&Pos2, &Pos2)| {
                let middle = a.lerp(*b, 0.5).to_vec2();
                (1.0 - (middle * 2.0 / vec2(w, h)).length()) * w.min(h) / 2.0 * 1.5
            };
            let worst = points.iter().zip(points.iter().cycle().skip(1)).map(gap).fold(0.0, f32::max);
            assert!(worst < 0.2, "{w} x {h}: {worst} with {} points", points.len());
        }
    }

    #[test]
    fn corners_are_rounded_but_the_ends_stay() {
        let line = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0)];
        let round = rounded(&line, 10.0);
        assert_eq!((round.first(), round.last()), (line.first(), line.last()));
        assert!(round.iter().all(|p| p.distance(line[1]) > 3.0));
    }
}
