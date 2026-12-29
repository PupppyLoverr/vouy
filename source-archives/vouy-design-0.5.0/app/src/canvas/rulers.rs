//! Rulers beside the free canvas, guides pulled out of them, and the layout grids of frames.

use vouy_design_core::doc::{Guide, GuideAxis, LayoutGrid};
use vouy_design_core::ops::{GridShape, grid_shape, guide_line};

use super::fine::{Fine, FineDrag, dashed};
use super::*;
use crate::ui::{Step, Tips};

pub const TOP: f32 = 22.;
pub const SIDE: f32 = 32.;
const DIGITS: f32 = 9.5;
/// The smallest distance between two numbers, in pixels.
const APART: f32 = 56.;

impl Workspace {
    pub fn shows_rulers(&self) -> bool {
        self.prefs.rulers && !self.preview && !self.home
    }

    /// The canvas between the panels, before the rulers take their room.
    fn ruled(&self) -> Rect {
        if self.shows_rulers() { self.island() } else { self.free() }
    }

    /// The outermost frame around the selection counts as the origin, as it does for its guides.
    fn ruler_origin(&self) -> Vec2 {
        let Some(mut id) = self.ed.selection().first().copied() else { return Vec2::ZERO };
        while let Some(parent) = self.ed.doc.get(id).and_then(|n| n.parent).filter(|p| *p != self.ed.page()) {
            id = parent;
        }
        match self.upright(id) {
            Some(at) if self.ed.doc.get(id).is_some_and(|n| n.kind.frame_props().is_some()) => at,
            _ => Vec2::ZERO,
        }
    }

    /// The top left corner of a layer that is not turned.
    fn upright(&self, id: NodeId) -> Option<Vec2> {
        let w = self.ed.doc.world_transform(id);
        ((w.a - 1.).abs() < 1e-3 && w.b.abs() < 1e-3 && w.c.abs() < 1e-3 && (w.d - 1.).abs() < 1e-3).then(|| w.apply(Vec2::ZERO))
    }

    pub fn rulers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.shows_rulers() {
            return Vec::new();
        }
        let r = self.ruled();
        vec![self.ruler(GuideAxis::Y, Rect::new(r.x, r.y, r.w, TOP), cx), self.ruler(GuideAxis::X, Rect::new(r.x, r.y + TOP, SIDE, (r.h - TOP).max(1.)), cx)]
    }

    /// The ruler at the top gives level guides, the one at the side upright ones.
    fn ruler(&self, gives: GuideAxis, place: Rect, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let across = gives == GuideAxis::Y;
        let origin = self.ruler_origin();
        let (offset, zoom, base) = if across { (self.view.offset.x, self.view.zoom, origin.x) } else { (self.view.offset.y, self.view.zoom, origin.y) };
        let start = if across { place.x } else { place.y };
        let chosen = self.ed.selection_bounds().map(|b| if across { (b.x, b.x + b.w) } else { (b.y, b.y + b.h) });
        let paint = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                // Canvas pixels to page units and back, along the ruler.
                let length = f32::from(if across { bounds.size.width } else { bounds.size.height });
                let page = |px: f32| (px + start) / zoom + offset;
                let screen = |v: f32| (v - offset) * zoom - start;
                let place = |along: f32, side: f32| {
                    if across { point(bounds.left() + px(along), bounds.top() + px(side)) } else { point(bounds.left() + px(side), bounds.top() + px(along)) }
                };
                let depth = if across { TOP } else { SIDE };
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let mut taken: Vec<(f32, f32)> = Vec::new();
                    let room = if across { 34. } else { 14. };
                    let write = |v: f32, color: Hsla, window: &mut Window, cx: &mut gpui::App| {
                        let text: gpui::SharedString = number((v - base).round()).into();
                        let run = TextRun { len: text.len(), font: font("Geist"), color, background_color: None, underline: None, strikethrough: None };
                        let line = window.text_system().shape_line(text, px(DIGITS), &[run], None);
                        let wide = f32::from(line.width);
                        let at = if across { place(screen(v) - wide / 2., 2.) } else { place(screen(v) - 7., (SIDE - wide) / 2. - 2.) };
                        let _ = line.paint(at, px(14.), TextAlign::Left, None, window, cx);
                    };
                    if let Some((from, to)) = chosen {
                        let (a, b) = (screen(from).clamp(0., length), screen(to).clamp(0., length));
                        if b > a {
                            window.paint_quad(fill(Bounds::from_corners(place(a, 0.), place(b, depth)), MARK.opacity(if t.dark { 0.24 } else { 0.13 })));
                        }
                        let ink = if t.dark { gpui::hsla(MARK.h, 0.95, 0.72, 1.) } else { gpui::hsla(MARK.h, 0.95, 0.42, 1.) };
                        for v in if (screen(to) - screen(from)) > room { vec![from, to] } else { vec![from] } {
                            write(v, ink, window, cx);
                            taken.push((screen(v) - room, screen(v) + room));
                        }
                    }
                    let step = step_for(zoom);
                    let small = step / if step >= 5. { 5. } else { step.max(1.) };
                    let first = ((page(0.) - base) / small).floor() as i64;
                    let last = ((page(length) - base) / small).ceil() as i64;
                    let every = (step / small).round() as i64;
                    for i in (first..=last).take(4000) {
                        let v = base + i as f32 * small;
                        let at = screen(v);
                        let big = i % every == 0;
                        let tick = if big { 5. } else { 3. };
                        let (a, b) = (place(at, depth - tick), place(at, depth));
                        let thick = if across { point(px(1.), px(0.)) } else { point(px(0.), px(1.)) };
                        window.paint_quad(fill(Bounds::from_corners(a, b + thick), if big { t.faint } else { t.line_strong }));
                        if big && !taken.iter().any(|(a, b)| at > *a && at < *b) {
                            write(v, t.muted, window, cx);
                        }
                    }
                });
            },
        )
        .size_full();
        div()
            .bg(t.panel)
            .border_color(t.ring)
            .map(|d| if across { d.border_b_1() } else { d.border_r_1() })
            .id(if across { "ruler-top" } else { "ruler-side" })
            .debug_selector(move || if across { "ruler-top" } else { "ruler-side" }.into())
            .absolute()
            .left(px(place.x))
            .top(px(place.y))
            .w(px(place.w))
            .h(px(place.h))
            .overflow_hidden()
            .occlude()
            .cursor(if across { CursorStyle::ResizeUpDown } else { CursorStyle::ResizeLeftRight })
            .tip("Drag to pull out a guide")
            .child(paint)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.settle(cx);
                    window.focus(&this.focus, cx);
                    this.pull(e.position, move |this, pull, step, cx| this.pull_guide(gives, pull.at, step, cx));
                }),
            )
            .into_any_element()
    }

    fn pull_guide(&mut self, axis: GuideAxis, at: Point<Pixels>, step: Step, cx: &mut Context<Self>) {
        let was = self.precise.new_guide.take();
        match step {
            Step::Move => {
                self.ed.aids.guides = true;
                self.precise.new_guide = Some((axis, at));
            }
            Step::Drop if was.is_some() && self.free().contains(self.to_local(at)) => {
                let guide = self.guide_for(axis, self.to_page(at));
                let made = self.ed.add_guide(guide);
                self.precise.guide = self.check(made, cx);
            }
            _ => {}
        }
        self.redraw_canvas(cx);
    }

    /// The pointer left the canvas on the side of the ruler that gives this kind of guide.
    pub fn off_canvas(&self, axis: GuideAxis, at: Point<Pixels>) -> bool {
        let (free, p) = (self.free(), self.to_local(at));
        if axis == GuideAxis::X { p.x < free.x } else { p.y < free.y }
    }

    /// A guide at a page point, on whole units. It belongs to the outermost frame there.
    pub fn guide_for(&self, axis: GuideAxis, p: Vec2) -> Guide {
        let holds = |id: &NodeId| {
            self.ed.is_shown(*id) && self.ed.doc.get(*id).is_some_and(|n| n.kind.frame_props().is_some()) && self.ed.bounds(*id).is_some_and(|b| b.contains(p))
        };
        let frame = self.ed.page_node().children.iter().rev().copied().find(holds).and_then(|id| Some((id, self.upright(id)?)));
        let along = |v: Vec2| if axis == GuideAxis::X { v.x } else { v.y };
        match frame {
            Some((id, corner)) => Guide { axis, offset: (along(p) - along(corner)).round(), frame: Some(id) },
            None => Guide { axis, offset: along(p).round(), frame: None },
        }
    }

    pub fn paint_guides(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ed.aids.guides {
            return;
        }
        let held = match &self.gesture {
            Some(Gesture::Fine(Fine { act: FineDrag::Guide { index, out }, moved: true, .. })) => Some((*index, *out)),
            _ => None,
        };
        for info in self.ed.guides(self.ed.page()) {
            let dragged = held.is_some_and(|(i, _)| i == info.index);
            if dragged && held.is_some_and(|(_, out)| out) {
                continue;
            }
            let picked = dragged || self.precise.guide == Some(info.index);
            let hot = self.precise.hot == Some(super::fine::Hot::Guide(info.index)) && self.gesture.is_none();
            self.paint_guide(&info.guide, picked, hot, dragged, window, cx);
        }
        if let Some((axis, at)) = self.precise.new_guide
            && !self.off_canvas(axis, at)
        {
            self.paint_guide(&self.guide_for(axis, self.to_page(at)), true, false, true, window, cx);
        }
    }

    fn paint_guide(&self, g: &Guide, picked: bool, hot: bool, labelled: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some([a, b]) = guide_line(&self.ed.doc, g) else { return };
        let color = if picked { MARK } else { GUIDE };
        let width = if hot || picked { 1.5 } else { 1. };
        let (mut a, mut b) = (self.at(a), self.at(b));
        // Lines without an end are cut where the frame begins, so that they do not show between those.
        let (hole, o) = (self.island(), self.area.origin);
        let (side, top) = if self.shows_rulers() { (SIDE, TOP) } else { (0., 0.) };
        let low = point(o.x + px(hole.x + side), o.y + px(hole.y + top));
        let high = point(o.x + px(hole.x + hole.w), o.y + px(hole.y + hole.h));
        if a.x == b.x {
            (a.y, b.y) = (a.y.max(low.y), b.y.min(high.y));
        } else if a.y == b.y {
            (a.x, b.x) = (a.x.max(low.x), b.x.min(high.x));
        }
        line(a, b, width, color, window);
        if g.frame.is_some() && picked {
            if a.x == b.x {
                dashed(point(a.x, low.y), a, color, window);
                dashed(b, point(b.x, high.y), color, window);
            } else if a.y == b.y {
                dashed(point(low.x, a.y), a, color, window);
                dashed(b, point(high.x, b.y), color, window);
            }
        }
        if labelled {
            let p = self.precise.new_guide.map_or(self.precise.pointer, |(_, at)| at);
            let at = if g.axis == GuideAxis::X { point(a.x + px(24.), p.y) } else { point(p.x, a.y - px(14.)) };
            badge(&number(g.offset), at, color, window, cx);
        }
    }

    // Layout grids

    fn framed(&mut self) -> Vec<NodeId> {
        let (rev, page) = (self.ed.rev(), self.ed.page());
        match &self.precise.framed {
            Some((r, p, ids)) if *r == rev && *p == page => ids.clone(),
            _ => {
                let mut ids = Vec::new();
                let mut stack = self.ed.page_node().children.clone();
                while let Some(id) = stack.pop() {
                    let Some(n) = self.ed.doc.get(id).filter(|n| n.visible) else { continue };
                    if n.kind.frame_props().is_some_and(|f| !f.grids.is_empty()) {
                        ids.push(id);
                    }
                    stack.extend(&n.children);
                }
                self.precise.framed = Some((rev, page, ids.clone()));
                ids
            }
        }
    }

    /// Draws the layout grids of all frames over the artwork.
    pub fn paint_layout_grids(&mut self, window: &mut Window) {
        if !self.ed.aids.grids {
            return;
        }
        for id in self.framed() {
            let Some(n) = self.ed.doc.get(id) else { continue };
            let world = self.ed.doc.world_transform(id);
            let seen = self.seen();
            if self.ed.bounds(id).zip(seen).is_some_and(|(b, s)| !b.intersects(&s)) {
                continue;
            }
            for grid in self.ed.layout_grids(id) {
                let (LayoutGrid::Grid { color, .. } | LayoutGrid::Columns { color, .. } | LayoutGrid::Rows { color, .. }) = grid;
                let ink: Hsla = gpui::Rgba { r: color.r, g: color.g, b: color.b, a: color.a }.into();
                match grid_shape(grid, n.size) {
                    GridShape::Bands(bands) => {
                        for r in bands {
                            let c =
                                [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)].map(|(x, y)| self.at(world.apply(Vec2::new(x, y))));
                            if c[0].y == c[1].y && c[1].x == c[2].x {
                                window.paint_quad(fill(Bounds::from_corners(c[0], c[2]), ink));
                                continue;
                            }
                            let mut path = PathBuilder::fill();
                            path.add_polygon(&c, true);
                            if let Ok(path) = path.build() {
                                window.paint_path(path, ink);
                            }
                        }
                    }
                    GridShape::Lines { x, y } => {
                        // Lines that stand closer than this only make the frame darker.
                        let LayoutGrid::Grid { size, .. } = grid else { continue };
                        if size * self.view.zoom < 4. {
                            continue;
                        }
                        let place = |x: f32, y: f32| self.at(world.apply(Vec2::new(x, y)));
                        for x in x {
                            line(place(x, 0.), place(x, n.size.y), 1., ink, window);
                        }
                        for y in y {
                            line(place(0., y), place(n.size.x, y), 1., ink, window);
                        }
                    }
                }
            }
        }
    }
}

/// The distance between two numbers: 1, 2, 5, 10, 25, 50, 100, 250 and so on.
fn step_for(zoom: f32) -> f32 {
    let steps = [1., 2., 5., 10., 25., 50., 100., 250., 500., 1000., 2500., 5000., 10_000., 25_000., 50_000., 100_000.];
    steps.into_iter().find(|s| s * zoom >= APART).unwrap_or(250_000.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_the_ruler_keep_their_distance() {
        for (zoom, step) in [(1., 100.), (64., 1.), (2., 50.), (0.02, 5000.), (12., 5.)] {
            assert_eq!(step_for(zoom), step, "{zoom}");
        }
    }
}
