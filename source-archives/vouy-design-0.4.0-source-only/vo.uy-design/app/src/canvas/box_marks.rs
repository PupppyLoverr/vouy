//! Handles on the canvas for gradients, shadows, padding and the gap of an auto layout.

use vouy_design_core::doc::{Effect, LayoutAlign, LayoutDirection};
use vouy_design_core::ops::gradient_handles;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoxHandle {
    Gradient {
        fill: usize,
        end: bool,
    },
    ShadowOffset(usize),
    ShadowBlur(usize),
    /// 0 top, 1 right, 2 bottom, 3 left.
    Padding(usize),
    /// The space after the layer with this place in the layout.
    Gap(usize),
}

/// Where the handle of a shadow without offset stands, left of the layer.
const SHADOW_OUT: f32 = 28.;
const BLUR_OUT: f32 = 12.;
/// Padding handles stay this far inside, clear of the resize handles.
const INSET: f32 = 11.;
/// Smaller layers than this on screen get no padding or gap handles.
const SMALL: f32 = 56.;

impl Workspace {
    /// The point of the screen for a point of the layer.
    fn layer_point(&self, id: NodeId, p: Vec2) -> Point<Pixels> {
        self.at(self.ed.doc.world_transform(id).apply(p))
    }

    /// Where the shadow handle stands when the shadow has no offset.
    fn shadow_rest(&self, id: NodeId) -> Point<Pixels> {
        let [a, _, _, d] = self.screen_corners(id);
        self.area.origin + point(px((a.x + d.x) / 2. - SHADOW_OUT), px((a.y + d.y) / 2.))
    }

    pub fn box_handles(&self, id: NodeId) -> Vec<(BoxHandle, Point<Pixels>)> {
        let Some(n) = self.ed.doc.get(id).filter(|n| n.visible) else { return Vec::new() };
        let mut out = Vec::new();
        let (w, h) = (n.size.x, n.size.y);
        let zoom = self.view.zoom;
        let large = w.min(h) * zoom >= SMALL;
        if let Some(l) = n.kind.frame_props().and_then(|f| f.auto_layout).filter(|_| large) {
            let inset = INSET / zoom;
            let [top, right, bottom, left] = l.padding;
            let places = [
                Vec2::new(w / 2., top.max(inset).min(h / 2.)),
                Vec2::new(w - right.max(inset).min(w / 2.), h / 2.),
                Vec2::new(w / 2., h - bottom.max(inset).min(h / 2.)),
                Vec2::new(left.max(inset).min(w / 2.), h / 2.),
            ];
            out.extend(places.iter().enumerate().map(|(i, p)| (BoxHandle::Padding(i), self.layer_point(id, *p))));
            if !l.wrap && l.primary_align != LayoutAlign::SpaceBetween {
                let across = l.direction == LayoutDirection::Horizontal;
                let mut spans: Vec<(f32, f32, f32)> = n
                    .children
                    .iter()
                    .filter_map(|c| self.ed.doc.get(*c))
                    .filter(|c| c.visible && !c.layout_child.absolute)
                    .map(|c| {
                        let (a, b) = (c.transform.apply(Vec2::new(0., 0.)), c.transform.apply(c.size));
                        let (x0, x1, y0, y1) = (a.x.min(b.x), a.x.max(b.x), a.y.min(b.y), a.y.max(b.y));
                        if across { (x0, x1, (y0 + y1) / 2.) } else { (y0, y1, (x0 + x1) / 2.) }
                    })
                    .collect();
                spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (i, pair) in spans.windows(2).enumerate() {
                    let along = (pair[0].1 + pair[1].0) / 2.;
                    let side = (pair[0].2 + pair[1].2) / 2.;
                    let p = if across { Vec2::new(along, side) } else { Vec2::new(side, along) };
                    out.push((BoxHandle::Gap(i), self.layer_point(id, p)));
                }
            }
        }
        for (i, e) in n.effects.iter().enumerate() {
            if let Effect::DropShadow { offset, radius, visible: true, .. } | Effect::InnerShadow { offset, radius, visible: true, .. } = e {
                let at = self.shadow_rest(id) + point(px(offset.x * zoom), px(offset.y * zoom));
                out.push((BoxHandle::ShadowBlur(i), at - point(px(BLUR_OUT + radius * zoom / 2.), px(0.))));
                out.push((BoxHandle::ShadowOffset(i), at));
                // One shadow at a time keeps the canvas readable.
                break;
            }
        }
        if let Some((fill, handles)) = n.fills.iter().enumerate().rev().filter(|(_, p)| p.visible).find_map(|(i, p)| gradient_handles(p).map(|h| (i, h))) {
            for (end, p) in [(false, handles[0]), (true, handles[1])] {
                // An end on an edge of the layer moves inward, so that resizing there still works.
                let inside = |v: f32, side: f32| {
                    let inset = (INSET / zoom).min(side / 2.);
                    if (0. ..=1.).contains(&v) { (v * side).clamp(inset, side - inset) } else { v * side }
                };
                out.push((BoxHandle::Gradient { fill, end }, self.layer_point(id, Vec2::new(inside(p.x, w), inside(p.y, h)))));
            }
        }
        out
    }

    pub fn drag_box(&mut self, id: NodeId, handle: BoxHandle, from: Point<Pixels>, at: Point<Pixels>, keys: Modifiers, cx: &mut Context<Self>) {
        // Every step starts from the layer as it was when the handle was taken.
        self.ed.cancel_live();
        let Some(n) = self.ed.doc.get(id) else { return };
        let Some(to_layer) = self.ed.doc.world_transform(id).invert() else { return };
        let (size, zoom) = (n.size, self.view.zoom);
        let (p, q) = (to_layer.apply(self.to_page(from)), to_layer.apply(self.to_page(at)));
        let by = Vec2::new(q.x - p.x, q.y - p.y);
        let done = match handle {
            BoxHandle::Padding(side) => {
                let Some(l) = n.kind.frame_props().and_then(|f| f.auto_layout) else { return };
                let moved = [by.y, -by.x, -by.y, by.x][side.min(3)];
                let value = (l.padding[side.min(3)] + moved).round().max(0.);
                let mut padding = l.padding;
                if keys.shift {
                    padding = [value; 4];
                } else {
                    padding[side.min(3)] = value;
                    if keys.alt {
                        padding[(side + 2) % 4] = value;
                    }
                }
                self.ed.preview_spacing(id, padding, l.item_spacing)
            }
            BoxHandle::Gap(place) => {
                let Some(l) = n.kind.frame_props().and_then(|f| f.auto_layout) else { return };
                let moved = if l.direction == LayoutDirection::Horizontal { by.x } else { by.y };
                // Every space before the handle grows too, so the handle stays under the pointer.
                let gap = (l.item_spacing + moved / (place as f32 + 0.5)).round().max(0.);
                self.ed.preview_spacing(id, l.padding, gap)
            }
            BoxHandle::ShadowOffset(i) | BoxHandle::ShadowBlur(i) => {
                let Some(Effect::DropShadow { offset, radius, .. } | Effect::InnerShadow { offset, radius, .. }) = n.effects.get(i) else { return };
                let (mut offset, mut radius) = (*offset, *radius);
                let (dx, dy) = (f32::from(at.x - from.x) / zoom, f32::from(at.y - from.y) / zoom);
                if matches!(handle, BoxHandle::ShadowOffset(_)) {
                    offset = Vec2::new((offset.x + dx).round(), (offset.y + dy).round());
                    if keys.shift {
                        if dx.abs() > dy.abs() { offset.y = 0. } else { offset.x = 0. }
                    }
                } else {
                    radius = (radius - dx * 2.).round().max(0.);
                }
                self.ed.preview_shadow(id, i, offset, radius)
            }
            BoxHandle::Gradient { fill, end } => {
                let Some([start, stop, _]) = n.fills.get(fill).and_then(gradient_handles) else { return };
                let mut to = Vec2::new(q.x / size.x.max(1e-3), q.y / size.y.max(1e-3));
                if !ui::secondary(&keys) {
                    let near = |v: f32, side: f32| [0., 0.5, 1.].into_iter().find(|s| (v - s).abs() * side * zoom <= 6.).unwrap_or(v);
                    to = Vec2::new(near(to.x, size.x), near(to.y, size.y));
                }
                let other = if end { start } else { stop };
                if keys.shift {
                    if ((to.x - other.x) * size.x).abs() > ((to.y - other.y) * size.y).abs() { to.y = other.y } else { to.x = other.x }
                }
                let (start, stop) = if end { (start, to) } else { (to, stop) };
                self.ed.preview_gradient(id, fill, start, stop)
            }
        };
        self.check(done, cx);
    }

    pub fn paint_box_handles(&self, id: NodeId, held: Option<BoxHandle>, window: &mut Window, cx: &mut Context<Self>) {
        let handles = self.box_handles(id);
        let spot = |h: BoxHandle| handles.iter().find(|(k, _)| *k == h).map(|(_, p)| *p);
        let Some(n) = self.ed.doc.get(id) else { return };
        for (handle, at) in &handles {
            let (handle, at) = (*handle, *at);
            let on = held == Some(handle);
            if held.is_some() && !on && !matches!(handle, BoxHandle::Gradient { .. }) {
                continue;
            }
            let text = match handle {
                BoxHandle::Gradient { fill, end } => {
                    if let (false, Some(to)) = (end, spot(BoxHandle::Gradient { fill, end: true })) {
                        line(at, to, 3., gpui::hsla(0., 0., 0., 0.25), window);
                        line(at, to, 1.5, gpui::white(), window);
                    }
                    dot(at, if on { 13. } else { 11. }, if end { MARK } else { gpui::white() }, if end { gpui::white() } else { MARK }, window);
                    None
                }
                BoxHandle::Padding(side) => {
                    let lies = side % 2 == 0;
                    let grip = if lies { size(px(16.), px(4.)) } else { size(px(4.), px(16.)) };
                    window.paint_quad(
                        fill(Bounds::new(point(at.x - grip.width / 2., at.y - grip.height / 2.), grip), GUIDE)
                            .corner_radii(px(2.))
                            .border_widths(px(1.))
                            .border_color(gpui::white()),
                    );
                    n.kind.frame_props().and_then(|f| f.auto_layout).map(|l| format!("Padding {}", number(l.padding[side.min(3)])))
                }
                BoxHandle::Gap(_) => {
                    dot(at, 9., GUIDE, gpui::white(), window);
                    n.kind.frame_props().and_then(|f| f.auto_layout).map(|l| format!("Gap {}", number(l.item_spacing)))
                }
                BoxHandle::ShadowOffset(i) | BoxHandle::ShadowBlur(i) => {
                    let Some(Effect::DropShadow { offset, radius, .. } | Effect::InnerShadow { offset, radius, .. }) = n.effects.get(i) else { continue };
                    if matches!(handle, BoxHandle::ShadowOffset(_)) {
                        line(self.shadow_rest(id), at, 1., MARK, window);
                        dot(at, 11., gpui::white(), MARK, window);
                        Some(format!("Shadow {}, {}", number(offset.x), number(offset.y)))
                    } else {
                        if let Some(from) = spot(BoxHandle::ShadowOffset(i)) {
                            line(from, at, 1., MARK, window);
                        }
                        dot(at, 7., MARK, gpui::white(), window);
                        Some(format!("Blur {}", number(*radius)))
                    }
                }
            };
            if on && let Some(text) = text {
                badge(&text, point(at.x, at.y - px(20.)), MARK, window, cx);
            }
        }
    }
}
