//! Handles of effects on the canvas: the light of a glass, and both ends of a blur that grows.

use vouy_design_core::doc::{Effect, GlassEffect, ProgressiveBlur};
use vouy_design_core::ops::BlurKind;

use super::*;
use crate::panels::right::design::glass::angle_to;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FxHandle {
    Light,
    Blur { kind: BlurKind, end: bool },
    Box(BoxHandle),
}

/// A handle that is dragged, with what it changes as it was before.
pub struct FxDrag {
    pub handle: FxHandle,
    id: NodeId,
    from: Point<Pixels>,
    moved: bool,
}

/// How far the light stands outside the layer, clear of the resize handles and the bar above.
const LIGHT_OUT: f32 = 16.;
const LIGHT: f32 = 17.;
const GRIP: f32 = 11.;
/// Ends of a blur jump to the edges and the middle of the layer within this many pixels.
const PULL: f32 = 6.;

impl Workspace {
    /// The one layer whose effects have handles now.
    fn fx_layer(&self) -> Option<NodeId> {
        let idle = self.tool == Tool::Select
            && self.text.is_none()
            && self.pen.is_none()
            && self.crop.is_none()
            && self.precise.points.is_none()
            && !self.linking()
            && !self.preview;
        match self.ed.top_selection().as_slice() {
            [id] if idle && !self.ed.is_locked(*id) => Some(*id),
            _ => None,
        }
    }

    fn visible_glass(&self, id: NodeId) -> Option<&GlassEffect> {
        self.ed.glass(id).filter(|g| g.visible)
    }

    fn growing_blurs(&self, id: NodeId) -> Vec<(BlurKind, f32, ProgressiveBlur)> {
        let effects = self.ed.doc.get(id).map(|n| n.effects.as_slice()).unwrap_or_default();
        let blurs = effects.iter().filter_map(|e| match e {
            Effect::LayerBlur { radius, visible: true, progressive: Some(p) } => Some((BlurKind::Layer, *radius, *p)),
            Effect::BackgroundBlur { radius, visible: true, progressive: Some(p) } => Some((BlurKind::Background, *radius, *p)),
            _ => None,
        });
        blurs.collect()
    }

    /// Where the light of a glass stands: on a line around the layer, in the direction it comes from.
    fn light_place(&self, id: NodeId, angle: f32) -> Option<(Vec2, Vec2)> {
        let [a, b, c, d] = self.screen_corners(id);
        let mid = Vec2::new((a.x + c.x) / 2., (a.y + c.y) / 2.);
        let (across, down) = (Vec2::new(b.x - a.x, b.y - a.y), Vec2::new(d.x - a.x, d.y - a.y));
        let (w, h) = (across.x.hypot(across.y), down.x.hypot(down.y));
        if w < 0.5 || h < 0.5 {
            return None;
        }
        let (sin, cos) = angle.to_radians().sin_cos();
        // The direction as the layer sees it, which may be turned.
        let (x, y) = ((cos * across.x + sin * across.y) / w, (cos * down.x + sin * down.y) / h);
        let reach = |out: f32| ((w / 2. + out) / x.abs().max(1e-4)).min((h / 2. + out) / y.abs().max(1e-4));
        let at = |r: f32| Vec2::new(mid.x + cos * r, mid.y + sin * r);
        Some((at(reach(0.)), at(reach(LIGHT_OUT)))).filter(|(_, p)| p.x.is_finite() && p.y.is_finite())
    }

    fn blur_place(&self, id: NodeId, p: Vec2) -> Point<Pixels> {
        let size = self.ed.doc.get(id).map(|n| n.size).unwrap_or_default();
        self.at(self.ed.doc.world_transform(id).apply(Vec2::new(p.x * size.x, p.y * size.y)))
    }

    /// The handles that can be grabbed, the topmost last.
    pub fn fx_handles(&self) -> Vec<(FxHandle, Point<Pixels>)> {
        let Some(id) = self.fx_layer() else { return Vec::new() };
        let mut out: Vec<_> = self.box_handles(id).into_iter().map(|(h, p)| (FxHandle::Box(h), p)).collect();
        for (kind, _, p) in self.growing_blurs(id) {
            out.extend([(false, p.start), (true, p.end)].map(|(end, at)| (FxHandle::Blur { kind, end }, self.blur_place(id, at))));
        }
        if let Some((_, at)) = self.visible_glass(id).and_then(|g| self.light_place(id, g.light_angle)) {
            out.push((FxHandle::Light, self.area.origin + point(px(at.x), px(at.y))));
        }
        out
    }

    pub fn fx_handle_at(&self, at: Point<Pixels>) -> Option<FxHandle> {
        let near = |p: &Point<Pixels>, r: f32| f32::from(p.x - at.x).hypot(f32::from(p.y - at.y)) <= r;
        let reach = |h: &FxHandle| if matches!(h, FxHandle::Box(_)) { 7. } else { 10. };
        self.fx_handles().into_iter().rev().find(|(h, p)| near(p, reach(h))).map(|(h, _)| h)
    }

    pub fn begin_fx(&mut self, at: Point<Pixels>) -> bool {
        let Some((handle, id)) = self.fx_handle_at(at).zip(self.fx_layer()) else { return false };
        self.ed.commit_live();
        self.gesture = Some(Gesture::Fx(FxDrag { handle, id, from: at, moved: false }));
        true
    }

    pub fn drag_fx(&mut self, drag: &mut FxDrag, at: Point<Pixels>, keys: Modifiers, cx: &mut Context<Self>) {
        drag.moved |= f32::from(at.x - drag.from.x).hypot(f32::from(at.y - drag.from.y)) > 2.;
        if !drag.moved {
            return;
        }
        let id = drag.id;
        let done = match drag.handle {
            FxHandle::Box(handle) => return self.drag_box(id, handle, drag.from, at, keys, cx),
            FxHandle::Light => {
                let [a, _, c, _] = self.screen_corners(id);
                let mid = self.area.origin + point(px((a.x + c.x) / 2.), px((a.y + c.y) / 2.));
                let Some((glass, light_angle)) = self.ed.glass(id).cloned().zip(angle_to(mid, at, keys.shift)) else { return };
                self.ed.preview_glass(&[id], &GlassEffect { light_angle, ..glass })
            }
            FxHandle::Blur { kind, end } => {
                let Some((_, radius, mut p)) = self.growing_blurs(id).into_iter().find(|(k, ..)| *k == kind) else { return };
                let Some(to_layer) = self.ed.doc.world_transform(id).invert() else { return };
                let size = self.ed.doc.get(id).map(|n| n.size).unwrap_or_default();
                let q = to_layer.apply(self.to_page(at));
                let mut to = Vec2::new(q.x / size.x.max(1e-3), q.y / size.y.max(1e-3));
                if !ui::secondary(&keys) {
                    let near = |v: f32, side: f32| {
                        let slack = PULL / (side * self.view.zoom).max(1.);
                        [0., 0.5, 1.].into_iter().find(|s| (v - s).abs() <= slack).unwrap_or(v)
                    };
                    to = Vec2::new(near(to.x, size.x), near(to.y, size.y));
                }
                if keys.shift {
                    let other = if end { p.start } else { p.end };
                    if ((to.x - other.x) * size.x).abs() > ((to.y - other.y) * size.y).abs() { to.y = other.y } else { to.x = other.x }
                }
                *(if end { &mut p.end } else { &mut p.start }) = to;
                self.ed.preview_blur(&[id], kind, radius, Some(p))
            }
        };
        self.check(done, cx);
    }

    pub fn paint_fx(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.fx_layer() else { return };
        let held = match &self.gesture {
            Some(Gesture::Fx(drag)) => Some(drag.handle),
            Some(_) => return,
            None => None,
        };
        let taken = match held {
            Some(FxHandle::Box(h)) => Some(h),
            _ => None,
        };
        if held.is_none() || taken.is_some() {
            self.paint_box_handles(id, taken, window, cx);
        }
        for (kind, radius, p) in self.growing_blurs(id) {
            let (a, b) = (self.blur_place(id, p.start), self.blur_place(id, p.end));
            line(a, b, 3., gpui::hsla(0., 0., 0., 0.25), window);
            line(a, b, 1.5, gpui::white(), window);
            for (end, at, blur) in [(false, a, p.start_radius), (true, b, radius)] {
                let on = held == Some(FxHandle::Blur { kind, end });
                dot(at, if on { GRIP + 2. } else { GRIP }, if end { MARK } else { gpui::white() }, if end { gpui::white() } else { MARK }, window);
                if on {
                    badge(&format!("Blur {}", number(blur)), point(at.x, at.y + px(20.)), MARK, window, cx);
                }
            }
        }
        if let Some((glass, (edge, at))) = self.visible_glass(id).and_then(|g| Some((g, self.light_place(id, g.light_angle)?))) {
            let place = |p: Vec2| self.area.origin + point(px(p.x), px(p.y));
            line(place(at), place(edge), 1., MARK, window);
            let at = place(at);
            dot(at, LIGHT, gpui::white(), MARK, window);
            let _ = window.paint_svg(square(at, 13.), "icons/sun.svg".into(), None, gpui::TransformationMatrix::unit(), MARK, cx);
            if held == Some(FxHandle::Light) {
                let below = if glass.light_angle > 180. { px(-20.) } else { px(20.) };
                badge(&format!("{}°", number(glass.light_angle)), point(at.x, at.y + below), MARK, window, cx);
            }
        }
    }

    /// Whether the light stands where the badge with the size would be.
    pub fn light_below(&self, id: NodeId) -> bool {
        self.fx_layer() == Some(id) && self.visible_glass(id).is_some_and(|g| (60. ..=120.).contains(&g.light_angle))
    }
}

pub fn dot(center: Point<Pixels>, side: f32, color: Hsla, edge: Hsla, window: &mut Window) {
    window.paint_quad(fill(square(center, side + 2.), gpui::hsla(0., 0., 0., 0.18)).corner_radii(px(side / 2. + 1.)));
    window.paint_quad(fill(square(center, side), color).corner_radii(px(side / 2.)).border_widths(px(1.5)).border_color(edge));
}
