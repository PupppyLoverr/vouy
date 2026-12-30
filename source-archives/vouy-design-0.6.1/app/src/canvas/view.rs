//! Which part of the page shows, and the way between window and page coordinates.

use std::time::Instant;

use vouy_design_core::canvas::View;

use super::*;
use crate::shell::{BAR, DOCK, EDGE};
use crate::ui::GAP;

/// Seconds a flight to another place takes.
const FLIGHT: f32 = 0.22;

/// The view on its way to another place.
pub struct Flight {
    from: View,
    to: View,
    start: Instant,
}

impl Flight {
    /// The seen area grows and moves evenly, so that what both views show stays in place.
    fn at(&self, part: f32) -> View {
        if part >= 1. {
            return self.to;
        }
        let k = 1. - (1. - part.max(0.)).powi(3);
        let mix = |a: f32, b: f32| a + (b - a) * k;
        View {
            offset: Vec2::new(mix(self.from.offset.x, self.to.offset.x), mix(self.from.offset.y, self.to.offset.y)),
            zoom: 1. / mix(1. / self.from.zoom, 1. / self.to.zoom),
        }
    }
}

impl Workspace {
    pub fn to_local(&self, p: Point<Pixels>) -> Vec2 {
        Vec2::new(f32::from(p.x - self.area.origin.x), f32::from(p.y - self.area.origin.y))
    }

    pub fn to_page(&self, p: Point<Pixels>) -> Vec2 {
        self.view.to_page(self.to_local(p))
    }

    pub fn at(&self, p: Vec2) -> Point<Pixels> {
        let s = self.view.to_screen(p);
        point(self.area.origin.x + px(s.x), self.area.origin.y + px(s.y))
    }

    pub fn area_size(&self) -> Vec2 {
        Vec2::new(f32::from(self.area.size.width), f32::from(self.area.size.height))
    }

    /// The part of the canvas that nothing floats over, in canvas pixels.
    pub fn free(&self) -> Rect {
        let size = self.area_size();
        if self.preview {
            return Rect::new(0., 0., size.x, size.y);
        }
        let island = self.island();
        let (mut left, mut top) = (island.x + GAP, island.y + GAP);
        if self.shows_rulers() {
            left += super::rulers::SIDE;
            top += super::rulers::TOP;
        }
        if self.ai.open {
            left += DOCK + GAP;
        }
        Rect::new(
            left,
            top,
            (island.x + island.w - GAP - left).max(1.),
            (size.y - EDGE - DOCK - 2. * GAP - self.timeline_height() - self.ai_room() - top).max(1.),
        )
    }

    /// The canvas inside the frame of header and panels.
    pub fn island(&self) -> Rect {
        let size = self.area_size();
        let side = |left: bool| if self.shows(left) { self.panel_width(left) } else { EDGE };
        // In a narrow window the chat lies over the canvas.
        let (left, right) = (side(true), if self.chat_covers() { EDGE } else { side(false) });
        Rect::new(left, BAR, (size.x - left - right).max(1.), (size.y - BAR - EDGE).max(1.))
    }

    /// The page point in the middle of the free canvas, where pasted and imported things land.
    pub fn middle(&self) -> Vec2 {
        let free = self.free();
        self.view.to_page(Vec2::new(free.x + free.w / 2., free.y + free.h / 2.))
    }

    /// The view that shows an area in the middle of the free canvas, or the start of the page without one.
    fn aim(&self, area: Option<Rect>) -> View {
        let free = self.free();
        let mut view = View::default();
        match area {
            Some(area) if self.area_size().x > 1. => {
                view.fit(area, Vec2::new(free.w, free.h), 1.);
                view.pan(free.x, free.y);
            }
            _ => view.offset = Vec2::new(-free.x - free.w / 2., -free.y - free.h / 2.),
        }
        view
    }

    pub fn fit(&mut self, area: Option<Rect>) {
        self.flight = None;
        self.view = self.aim(area);
    }

    /// Moves to an area in a short flight.
    pub fn fly_to(&mut self, area: Option<Rect>, cx: &mut Context<Self>) {
        let to = self.aim(area);
        self.fly(to, cx);
    }

    fn fly(&mut self, to: View, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            self.view = to;
        } else {
            self.flight = Some(Flight { from: self.view, to, start: Instant::now() });
        }
        self.redraw_canvas(cx);
    }

    /// Moves the view along and says whether there is more to come.
    pub fn fly_on(&mut self) -> bool {
        let Some(flight) = &self.flight else { return false };
        let part = flight.start.elapsed().as_secs_f32() / FLIGHT;
        self.view = flight.at(part);
        if part >= 1. {
            self.flight = None;
        }
        part < 1.
    }

    /// Changes the zoom around the selection when it is in view, else around the middle.
    pub fn zoom_to(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let mut to = self.flight.take().map_or(self.view, |f| f.to);
        let free = self.free();
        let middle = Vec2::new(free.x + free.w / 2., free.y + free.h / 2.);
        let chosen = self.ed.selection_bounds().map(|b| to.to_screen(Vec2::new(b.x + b.w / 2., b.y + b.h / 2.)));
        to.zoom_at(chosen.filter(|p| free.contains(*p)).unwrap_or(middle), zoom);
        self.fly(to, cx);
    }

    pub fn step_zoom(&mut self, up: bool, cx: &mut Context<Self>) {
        let now = self.flight.as_ref().map_or(self.view, |f| f.to);
        self.zoom_to(now.step(up), cx);
    }

    /// The part of the page under an area of the window, once the view has come to rest.
    pub fn page_part(&self, area: Rect) -> Rect {
        let view = self.flight.as_ref().map_or(self.view, |f| f.to);
        let (from, to) = (view.to_page(Vec2::new(area.x, area.y)), view.to_page(Vec2::new(area.x + area.w, area.y + area.h)));
        Rect::new(from.x, from.y, to.x - from.x, to.y - from.y)
    }

    /// The part of the page that nothing covers.
    pub fn free_page(&self) -> Rect {
        self.page_part(self.free())
    }

    /// Moves the view sideways in a short flight.
    pub fn fly_by(&mut self, x: f32, cx: &mut Context<Self>) {
        let mut to = self.flight.as_ref().map_or(self.view, |f| f.to);
        to.offset.x += x / to.zoom;
        self.fly(to, cx);
    }

    /// The visible part of the page.
    pub fn seen(&self) -> Option<Rect> {
        Some(self.view.area(self.area_size()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flight_ends_where_it_should_and_keeps_shared_places_still() {
        let view = |x, y, zoom| View { offset: Vec2::new(x, y), zoom };
        let mut to = view(10., 20., 1.);
        let fixed = Vec2::new(300., 200.);
        let page = to.to_page(fixed);
        to.zoom_at(fixed, 4.);
        let flight = Flight { from: view(10., 20., 1.), to, start: Instant::now() };
        assert_eq!(flight.at(0.), flight.from);
        assert_eq!(flight.at(1.), to);
        assert_eq!(flight.at(7.), to);
        for part in [0.1, 0.5, 0.9] {
            let p = flight.at(part).to_screen(page);
            assert!((p.x - fixed.x).abs() < 0.05 && (p.y - fixed.y).abs() < 0.05, "{part}: {p:?}");
        }
    }
}
