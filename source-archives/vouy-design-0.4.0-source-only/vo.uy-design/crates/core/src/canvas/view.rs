//! The visible part of a page.

use vds_doc::{Rect, Vec2};

pub const MIN_ZOOM: f32 = 0.02;
pub const MAX_ZOOM: f32 = 64.;
pub const ZOOM_STEPS: [f32; 14] = [0.02, 0.05, 0.1, 0.25, 0.5, 0.75, 1., 1.5, 2., 4., 8., 16., 32., 64.];

const FIT_MARGIN: f32 = 48.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The page point at the top left of the canvas.
    pub offset: Vec2,
    /// Screen pixels for each page unit.
    pub zoom: f32,
}

impl Default for View {
    fn default() -> Self {
        Self { offset: Vec2::ZERO, zoom: 1. }
    }
}

impl View {
    pub fn to_page(&self, screen: Vec2) -> Vec2 {
        Vec2::new(self.offset.x + screen.x / self.zoom, self.offset.y + screen.y / self.zoom)
    }

    pub fn to_screen(&self, page: Vec2) -> Vec2 {
        Vec2::new((page.x - self.offset.x) * self.zoom, (page.y - self.offset.y) * self.zoom)
    }

    /// The page area a canvas of `size` screen pixels shows.
    pub fn area(&self, size: Vec2) -> Rect {
        Rect::new(self.offset.x, self.offset.y, size.x / self.zoom, size.y / self.zoom)
    }

    /// Moves the page with the pointer, in screen pixels.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.offset.x -= dx / self.zoom;
        self.offset.y -= dy / self.zoom;
    }

    /// Changes the zoom and keeps the page point under `screen` where it is.
    pub fn zoom_at(&mut self, screen: Vec2, zoom: f32) {
        if !zoom.is_finite() {
            return;
        }
        let p = self.to_page(screen);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset = Vec2::new(p.x - screen.x / self.zoom, p.y - screen.y / self.zoom);
    }

    /// The next zoom level in [`ZOOM_STEPS`], for [`View::zoom_at`].
    pub fn step(&self, up: bool) -> f32 {
        if up {
            ZOOM_STEPS.into_iter().find(|z| *z > self.zoom * 1.001).unwrap_or(MAX_ZOOM)
        } else {
            ZOOM_STEPS.into_iter().rev().find(|z| *z < self.zoom * 0.999).unwrap_or(MIN_ZOOM)
        }
    }

    /// Shows all of `area` in the middle of a canvas of `size` screen pixels.
    pub fn fit(&mut self, area: Rect, size: Vec2, max_zoom: f32) {
        let room = |s: f32| (s - 2. * FIT_MARGIN.min(s / 4.)).max(1.);
        let zoom = (room(size.x) / area.w.max(1e-3)).min(room(size.y) / area.h.max(1e-3)).min(max_zoom);
        if !zoom.is_finite() {
            return;
        }
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset = Vec2::new(area.x + area.w / 2. - size.x / 2. / self.zoom, area.y + area.h / 2. - size.y / 2. / self.zoom);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2, tol: f32) {
        assert!((a.x - b.x).abs() <= tol && (a.y - b.y).abs() <= tol, "{a:?} is not {b:?}");
    }

    #[test]
    fn screen_points_survive_the_way_to_the_page_and_back() {
        for zoom in ZOOM_STEPS {
            let v = View { offset: Vec2::new(-321.5, 87.25), zoom };
            for s in [Vec2::ZERO, Vec2::new(1., 1.), Vec2::new(1919., 1079.)] {
                close(v.to_screen(v.to_page(s)), s, 0.01);
            }
        }
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut v = View { offset: Vec2::new(10., 20.), zoom: 1. };
        let at = Vec2::new(300., 200.);
        let p = v.to_page(at);
        for zoom in [2., 0.3, 7.5, 1.] {
            v.zoom_at(at, zoom);
            assert_eq!(v.zoom, zoom);
            close(v.to_page(at), p, 1e-3);
        }
        v.zoom_at(at, 1000.);
        assert_eq!(v.zoom, MAX_ZOOM);
        v.zoom_at(at, 0.);
        assert_eq!(v.zoom, MIN_ZOOM);
        let before = v;
        v.zoom_at(at, f32::NAN);
        assert_eq!(v, before);
    }

    #[test]
    fn panning_moves_by_screen_pixels() {
        let mut v = View { offset: Vec2::ZERO, zoom: 4. };
        let p = v.to_page(Vec2::new(50., 50.));
        v.pan(8., -12.);
        close(v.to_screen(p), Vec2::new(58., 38.), 1e-3);
    }

    #[test]
    fn fitting_centres_with_a_margin() {
        let mut v = View::default();
        v.fit(Rect::new(100., 100., 1000., 100.), Vec2::new(596., 400.), 8.);
        assert_eq!(v.zoom, 0.5);
        close(v.to_screen(Vec2::new(100., 100.)), Vec2::new(48., 175.), 1e-3);
        v.fit(Rect::new(0., 0., 1., 1.), Vec2::new(500., 500.), 2.);
        assert_eq!(v.zoom, 2.);
        close(v.to_screen(Vec2::new(0.5, 0.5)), Vec2::new(250., 250.), 1e-3);
        v.fit(Rect::new(0., 0., 0., 0.), Vec2::ZERO, 1.);
        assert!(v.offset.x.is_finite() && v.zoom >= MIN_ZOOM);
        assert_eq!(View { offset: Vec2::ZERO, zoom: 2. }.area(Vec2::new(100., 50.)), Rect::new(0., 0., 50., 25.));
    }

    #[test]
    fn steps_walk_through_every_level() {
        let mut v = View { offset: Vec2::ZERO, zoom: 1.1 };
        assert_eq!(v.step(true), 1.5);
        assert_eq!(v.step(false), 1.);
        for _ in 0..20 {
            v.zoom = v.step(true);
        }
        assert_eq!(v.zoom, MAX_ZOOM);
        for _ in 0..20 {
            v.zoom = v.step(false);
        }
        assert_eq!(v.zoom, MIN_ZOOM);
    }
}
