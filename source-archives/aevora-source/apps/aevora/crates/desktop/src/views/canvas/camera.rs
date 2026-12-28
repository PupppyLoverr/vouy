use eframe::egui;
use egui::{Pos2, pos2};
use geometry::Rect;
use serde_json::{Value, json};

pub const MIN_ZOOM: f64 = 0.05;
pub const MAX_ZOOM: f64 = 8.0;
const STEPS: [f64; 14] = [0.05, 0.1, 0.17, 0.25, 0.33, 0.5, 0.67, 0.8, 1.0, 1.25, 1.5, 2.0, 4.0, 8.0];
const GLIDE: f64 = 0.18;

/// Which part of the canvas is shown: the point in the middle, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, zoom: 1.0 }
    }
}

impl Camera {
    pub fn save(self) -> Value {
        let short = |v: f64, parts: f64| (v * parts).round() / parts;
        json!([short(self.x, 100.0), short(self.y, 100.0), short(self.zoom, 1000.0)])
    }

    pub fn load(value: &Value) -> Option<Self> {
        let part = |i: usize| value.get(i).and_then(Value::as_f64).filter(|v| v.is_finite());
        Some(Self { x: part(0)?, y: part(1)?, zoom: part(2)?.clamp(MIN_ZOOM, MAX_ZOOM) })
    }

    /// Shows `target` as large as fits, but not larger than `most`.
    pub fn fit(target: Rect, area: egui::Rect, most: f64) -> Self {
        let room = |have: f32, pad: f32| f64::from((have - pad).max(40.0));
        let across = room(area.width(), 96.0) / target.width().max(1.0);
        let down = room(area.height(), 176.0) / target.height().max(1.0);
        let zoom = across.min(down).clamp(MIN_ZOOM, most.clamp(MIN_ZOOM, MAX_ZOOM));
        let (x, y) = target.center();
        Self { x, y: y + 16.0 / zoom, zoom }
    }

    /// The same view with another zoom, keeping the point under `anchor` where it is.
    pub fn zoomed(self, zoom: f64, anchor: Pos2, area: egui::Rect) -> Self {
        let zoom = if zoom.is_finite() { zoom.clamp(MIN_ZOOM, MAX_ZOOM) } else { self.zoom };
        let away = anchor - area.center();
        let keep = 1.0 / self.zoom - 1.0 / zoom;
        Self { x: self.x + f64::from(away.x) * keep, y: self.y + f64::from(away.y) * keep, zoom }
    }

    pub fn panned(self, by: egui::Vec2) -> Self {
        Self { x: self.x - f64::from(by.x) / self.zoom, y: self.y - f64::from(by.y) / self.zoom, ..self }
    }

    pub fn next_step(self) -> f64 {
        STEPS.into_iter().find(|s| *s > self.zoom * 1.01).unwrap_or(MAX_ZOOM)
    }

    pub fn previous_step(self) -> f64 {
        STEPS.into_iter().rev().find(|s| *s < self.zoom * 0.99).unwrap_or(MIN_ZOOM)
    }
}

/// A move of the camera that takes a moment.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: Camera,
    to: Camera,
    start: f64,
}

impl Glide {
    pub fn new(from: Camera, to: Camera, now: f64) -> Self {
        Self { from, to, start: now }
    }

    pub fn target(&self) -> Camera {
        self.to
    }

    /// The same way, moved with everything around it.
    pub fn panned(self, by: egui::Vec2) -> Self {
        Self { from: self.from.panned(by), to: self.to.panned(by), ..self }
    }

    /// Where the camera is now, and whether it has arrived.
    pub fn at(&self, now: f64) -> (Camera, bool) {
        let part = ((now - self.start) / GLIDE).clamp(0.0, 1.0);
        if part >= 1.0 {
            return (self.to, true);
        }
        let eased = 1.0 - (1.0 - part).powi(3);
        let mix = |a: f64, b: f64| a + (b - a) * eased;
        // The size of what is shown changes evenly, so both ends of the way feel the same.
        let zoom = 1.0 / mix(1.0 / self.from.zoom, 1.0 / self.to.zoom);
        (Camera { x: mix(self.from.x, self.to.x), y: mix(self.from.y, self.to.y), zoom }, false)
    }
}

/// Turns places on the canvas into places in the window for one frame.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    pub area: egui::Rect,
    pub zoom: f64,
    left: f64,
    top: f64,
}

impl Lens {
    /// Everything moves by whole pixels, so text and edges stay sharp and keep
    /// their distance while the canvas is moved.
    pub fn new(camera: Camera, area: egui::Rect, pixels: f32) -> Self {
        let snap = |v: f64| (v * f64::from(pixels)).round() / f64::from(pixels);
        let middle = area.center();
        Self {
            area,
            zoom: camera.zoom,
            left: snap(f64::from(middle.x) - camera.x * camera.zoom),
            top: snap(f64::from(middle.y) - camera.y * camera.zoom),
        }
    }

    pub fn at(&self, x: f64, y: f64) -> Pos2 {
        pos2((x * self.zoom + self.left) as f32, (y * self.zoom + self.top) as f32)
    }

    pub fn rect(&self, r: Rect) -> egui::Rect {
        egui::Rect::from_min_max(self.at(r.x0, r.y0), self.at(r.x1, r.y1))
    }

    pub fn world(&self, at: Pos2) -> (f64, f64) {
        ((f64::from(at.x) - self.left) / self.zoom, (f64::from(at.y) - self.top) / self.zoom)
    }

    pub fn world_rect(&self, r: egui::Rect) -> Rect {
        Rect::between(self.world(r.min), self.world(r.max))
    }

    pub fn visible(&self) -> Rect {
        self.world_rect(self.area)
    }

    pub fn size(&self, v: f64) -> f32 {
        (v * self.zoom) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: egui::Rect = egui::Rect { min: pos2(0.0, 0.0), max: pos2(1000.0, 800.0) };

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let camera = Camera { x: 5_000.0, y: -300.0, zoom: 1.0 };
        let anchor = pos2(820.0, 130.0);
        let before = Lens::new(camera, AREA, 2.0).world(anchor);
        for zoom in [0.05, 0.4, 2.0, 8.0] {
            let after = Lens::new(camera.zoomed(zoom, anchor, AREA), AREA, 2.0).world(anchor);
            assert!((before.0 - after.0).abs() < 6.0 && (before.1 - after.1).abs() < 6.0, "{zoom}: {after:?}");
        }
    }

    #[test]
    fn zoom_stays_between_its_limits() {
        let camera = Camera::default();
        assert_eq!(camera.zoomed(100.0, AREA.center(), AREA).zoom, MAX_ZOOM);
        assert_eq!(camera.zoomed(0.0, AREA.center(), AREA).zoom, MIN_ZOOM);
        assert_eq!(camera.zoomed(f64::NAN, AREA.center(), AREA).zoom, 1.0);
        let mut at = camera;
        for _ in 0..20 {
            at.zoom = at.next_step();
        }
        assert_eq!(at.zoom, MAX_ZOOM);
        for _ in 0..20 {
            at.zoom = at.previous_step();
        }
        assert_eq!(at.zoom, MIN_ZOOM);
    }

    #[test]
    fn fitting_shows_all_of_the_target() {
        let target = Rect::new(-4_000.0, 200.0, 2_000.0, 1_100.0);
        let lens = Lens::new(Camera::fit(target, AREA, 1.0), AREA, 1.0);
        assert!(lens.visible().contains(target));
        assert_eq!(Camera::fit(Rect::new(0.0, 0.0, 10.0, 10.0), AREA, 1.0).zoom, 1.0);
        assert_eq!(Camera::fit(Rect::new(0.0, 0.0, 0.0, 0.0), AREA, 2.0).zoom, 2.0);
    }

    #[test]
    fn a_glide_ends_exactly_at_its_target() {
        let to = Camera { x: 10.0, y: 20.0, zoom: 0.5 };
        let glide = Glide::new(Camera::default(), to, 4.0);
        assert_eq!(glide.at(4.0).0.zoom, 1.0);
        let (middle, arrived) = glide.at(4.05);
        assert!(!arrived && middle.zoom < 1.0 && middle.zoom > 0.5);
        assert_eq!(glide.at(4.2), (to, true));
    }

    #[test]
    fn a_camera_survives_saving() {
        let camera = Camera { x: -120.0, y: 44.0, zoom: 0.35 };
        assert_eq!(Camera::load(&camera.save()), Some(camera));
        assert_eq!(Camera::load(&serde_json::json!(["x"])), None);
    }

    #[test]
    fn far_away_places_stay_exact() {
        let camera = Camera { x: 9.0e8, y: -9.0e8, zoom: 8.0 };
        let lens = Lens::new(camera, AREA, 1.5);
        let (a, b) = (lens.at(9.0e8, -9.0e8), lens.at(9.0e8 + 10.0, -9.0e8));
        assert!((a - AREA.center()).length() < 1.0);
        assert!((b.x - a.x - 80.0).abs() < 0.01);
    }
}
