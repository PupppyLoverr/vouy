//! Prototype links on the canvas: arrows between frames, handles to pull new ones, and the names of the flows.

use vouy_design_core::canvas::links::{Curve, Link, LinkDrag, LinkKind, Side, link_at, link_handles, links};
use vouy_design_core::doc::{Action, Reaction};
use vouy_design_core::ops::prototype::*;

use super::*;
use crate::panels::right::RightTab;

/// How far from an arrow or a handle a press still takes it, in pixels.
const REACH: f32 = 6.;
const KNOB: f32 = 15.;
const HEAD: f32 = 9.;

/// The arrows of a page, worked out once for every change of the document.
#[derive(Default)]
pub struct Arrows {
    of: Option<(u64, NodeId)>,
    list: Vec<Link>,
    /// The names of the flows as they were drawn.
    flows: Vec<(NodeId, Bounds<Pixels>)>,
}

/// What a press on the canvas would take in the Prototype tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Over {
    Handle(NodeId, Side),
    Flow(NodeId),
    /// An arrow by its place in the list.
    Arrow(usize),
}

/// A new arrow, or the end of one, that follows the pointer.
pub struct Pulled {
    drag: LinkDrag,
    from: Point<Pixels>,
    at: Vec2,
    moved: bool,
    /// The arrow that gets another target.
    old: Option<Link>,
}

/// The same action with another target.
fn led_to(r: &mut Reaction, from: NodeId, to: NodeId) {
    for a in &mut r.actions {
        if let Action::Navigate { dest, .. } | Action::OpenOverlay { dest, .. } | Action::SwapOverlay { dest } | Action::ChangeTo { dest } = a
            && *dest == from
        {
            *dest = to;
        }
    }
}

impl Workspace {
    /// Whether the canvas shows the prototype.
    pub fn linking(&self) -> bool {
        self.mode == crate::modes::Mode::Design
            && self.right_tab == RightTab::Prototype
            && self.precise.points.is_none()
            && self.crop.is_none()
            && self.shows(false)
    }

    fn arrows(&mut self) {
        let now = Some((self.ed.rev(), self.ed.page()));
        if self.proto.arrows.of != now {
            self.proto.arrows.list = links(&self.ed.doc, self.ed.page());
            self.proto.arrows.of = now;
        }
    }

    /// The arrow that was picked, as long as its layer is the only one selected.
    pub fn chosen_arrow(&self) -> Option<(NodeId, usize)> {
        self.proto
            .arrow
            .filter(|(id, at)| self.linking() && self.ed.selection() == [*id] && self.ed.doc.get(*id).is_some_and(|n| *at < n.prototype.reactions.len()))
    }

    /// The handles of the selected layer in window coordinates. Small layers have fewer, so that they can still be grabbed.
    fn link_knobs(&self) -> Vec<(NodeId, Side, Point<Pixels>)> {
        let ids = self.ed.top_selection();
        let [id] = ids.as_slice() else { return Vec::new() };
        if self.ed.is_locked(*id) || LinkDrag::start(&self.ed.doc, *id).is_err() {
            return Vec::new();
        }
        let (Some(spots), Some(b)) = (link_handles(&self.ed.doc, *id), self.ed.bounds(*id)) else { return Vec::new() };
        let small = (b.w * self.view.zoom).min(b.h * self.view.zoom) < 56.;
        spots.into_iter().filter(|(s, _)| *s == Side::Right || !small).map(|(s, p)| (*id, s, self.at(p))).collect()
    }

    /// What of the prototype is at a point of the window.
    pub fn link_over(&self, at: Point<Pixels>) -> Option<Over> {
        if !self.linking() || self.tool != Tool::Select || self.text.is_some() || self.space {
            return None;
        }
        let near = |p: &Point<Pixels>| f32::from(p.x - at.x).hypot(f32::from(p.y - at.y)) <= KNOB / 2. + 3.;
        if let Some((id, side, _)) = self.link_knobs().into_iter().find(|(.., p)| near(p)) {
            return Some(Over::Handle(id, side));
        }
        if let Some((start, _)) = self.proto.arrows.flows.iter().find(|(_, b)| b.contains(&at)) {
            return Some(Over::Flow(*start));
        }
        if self.grab_at(self.to_local(at)).is_some() {
            return None;
        }
        link_at(&self.proto.arrows.list, self.to_page(at), REACH / self.view.zoom).map(Over::Arrow)
    }

    /// Takes a press on something of the prototype.
    pub fn link_down(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.arrows();
        let old = match self.link_over(at) {
            None => {
                self.proto.arrow = None;
                return false;
            }
            Some(Over::Flow(start)) => {
                self.present(Some(start), window, cx);
                return true;
            }
            Some(Over::Handle(..)) => None,
            Some(Over::Arrow(i)) => self.proto.arrows.list.get(i).cloned(),
        };
        self.proto.arrow = None;
        if let Some(l) = &old {
            self.ed.select([l.source]);
            self.proto.arrow = Some((l.source, l.reaction));
            self.proto.open = Some((l.source, Some(l.reaction)));
        }
        let Some(source) = self.ed.top_selection().first().copied() else { return true };
        // The place to scroll to is chosen from the list, it is not a frame.
        if old.as_ref().is_none_or(|l| l.kind != LinkKind::Scroll) && !self.ed.is_locked(source) {
            let drag = LinkDrag::start(&self.ed.doc, source);
            if let Some(drag) = self.check(drag, cx) {
                self.gesture = Some(Gesture::Link(Box::new(Pulled { drag, from: at, at: self.to_page(at), moved: false, old })));
            }
        }
        true
    }

    pub fn link_move(&self, pulled: &mut Pulled, at: Point<Pixels>) {
        pulled.at = self.to_page(at);
        pulled.moved |= f32::from(at.x - pulled.from.x).hypot(f32::from(at.y - pulled.from.y)) > SLACK;
    }

    /// The frame or variant that would get the arrow.
    fn link_target(&self, pulled: &Pulled) -> Option<NodeId> {
        let to = pulled.drag.target(&self.ed.doc, pulled.at)?;
        let fits = match pulled.old.as_ref().map(|l| l.kind) {
            None => true,
            Some(LinkKind::Variant) => self.variants_for(pulled.drag.source).contains(&to),
            Some(_) => screens(&self.ed.doc, self.ed.page()).contains(&to),
        };
        fits.then_some(to)
    }

    pub fn link_up(&mut self, pulled: Pulled, cx: &mut Context<Self>) {
        let source = pulled.drag.source;
        if !pulled.moved {
            // A click on a handle adds the most likely link. A click on an arrow only picks it.
            if pulled.old.is_none() {
                self.add_link(source, cx);
            }
            return;
        }
        let Some(to) = self.link_target(&pulled) else { return };
        let done = match pulled.old {
            None => pulled.drag.finish(&mut self.ed, pulled.at).map(|at| at.unwrap_or_default()),
            Some(l) => self.ed.prototype(source).map(|p| p.reactions.get(l.reaction).cloned()).and_then(|r| {
                if let Some(mut r) = r {
                    led_to(&mut r, l.dest, to);
                    self.ed.set_reaction(source, l.reaction, r)?;
                }
                Ok(l.reaction)
            }),
        };
        if let Some(at) = self.check(done, cx) {
            self.proto.open = Some((source, Some(at)));
            self.proto.arrow = Some((source, at));
        }
    }

    pub fn paint_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.proto.arrow.is_some() && self.chosen_arrow().is_none() {
            self.proto.arrow = None;
        }
        self.proto.arrows.flows.clear();
        if !self.linking() || self.text.is_some() {
            return;
        }
        self.arrows();
        let pulled = match &self.gesture {
            Some(Gesture::Link(p)) if p.moved => Some(p),
            _ => None,
        };
        let selected = self.ed.top_selection();
        let inside = |mut id: NodeId| loop {
            if selected.contains(&id) {
                return true;
            }
            match self.ed.doc.get(id).and_then(|n| n.parent) {
                Some(parent) => id = parent,
                None => return false,
            }
        };
        let seen = self.view.area(self.area_size());
        for (i, l) in self.proto.arrows.list.iter().enumerate() {
            let chosen = self.proto.arrow == Some((l.source, l.reaction));
            if pulled.as_ref().and_then(|p| p.old.as_ref()).is_some_and(|old| old == l) || !in_view(&l.curve, seen) {
                continue;
            }
            let over = self.proto.over == Some(Over::Arrow(i));
            let strong = chosen || over || selected.is_empty() || inside(l.source);
            self.paint_arrow(&l.curve, if chosen { 2.75 } else { 1.75 }, if strong { MARK } else { MARK.opacity(0.32) }, window);
        }
        if let Some(p) = pulled {
            if let Some(to) = self.link_target(p) {
                self.outline(&self.screen_corners(to), 2., MARK, window);
            }
            if let Some(curve) = p.drag.curve(&self.ed.doc, p.at) {
                self.paint_arrow(&curve, 2.25, MARK, window);
            }
        } else if self.gesture.is_none() {
            for (id, side, at) in self.link_knobs() {
                let on = self.proto.over == Some(Over::Handle(id, side));
                let side = if on { KNOB + 3. } else { KNOB };
                window.paint_quad(fill(square(at, side + 2.), gpui::white()).corner_radii(px(side / 2. + 1.)));
                window.paint_quad(fill(square(at, side), MARK).corner_radii(px(side / 2.)));
                for (w, h) in [(7., 1.5), (1.5, 7.)] {
                    window.paint_quad(fill(Bounds::new(point(at.x - px(w / 2.), at.y - px(h / 2.)), size(px(w), px(h))), gpui::white()));
                }
            }
        }
        self.paint_flows(window, cx);
    }

    fn paint_arrow(&self, curve: &Curve, width: f32, color: Hsla, window: &mut Window) {
        let [a, b, c, tip] = curve.points.map(|p| self.at(p));
        let head = curve.arrow(HEAD / self.view.zoom).map(|p| self.at(p));
        // The line ends inside the head, so that the tip stays sharp.
        let end = point((head[1].x + head[2].x + tip.x) / 3., (head[1].y + head[2].y + tip.y) / 3.);
        let mut path = PathBuilder::stroke(px(width));
        path.move_to(a);
        path.cubic_bezier_to(end, b, c);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
        let mut path = PathBuilder::fill();
        path.add_polygon(&head, true);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
        window.paint_quad(fill(square(a, 6.), color).corner_radii(px(3.)));
    }

    /// Starting points carry the name of their flow above the name of the frame. A click there presents it.
    fn paint_flows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let flows: Vec<(NodeId, String)> = self.ed.flows(self.ed.page()).into_iter().map(|f| (f.start, f.name.clone())).collect();
        for (start, name) in flows {
            let Some(b) = self.ed.bounds(start).filter(|_| self.ed.is_shown(start)) else { continue };
            let corner = self.at(Vec2::new(b.x, b.y));
            let line = shape(&name, gpui::white(), window);
            let area = Bounds::new(point(corner.x, corner.y - px(42.)), size(line.width + px(27.), px(20.)));
            let on = self.proto.over == Some(Over::Flow(start));
            window.paint_quad(fill(area, if on { gpui::hsla(MARK.h, MARK.s, MARK.l - 0.07, 1.) } else { MARK }).corner_radii(px(6.)));
            let icon = square(point(area.left() + px(11.), area.center().y), 11.);
            let _ = window.paint_svg(icon, "icons/play.svg".into(), None, gpui::TransformationMatrix::unit(), gpui::white(), cx);
            let _ = line.paint(point(area.left() + px(19.), area.top()), area.size.height, TextAlign::Left, None, window, cx);
            self.proto.arrows.flows.push((start, area));
        }
    }

    /// Removes the picked arrow. False when there is none, so that Delete goes to the layer.
    pub fn delete_arrow(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((id, at)) = self.chosen_arrow() else { return false };
        self.remove_link(id, at, cx);
        true
    }
}

/// Whether some of a curve can be in an area. The curve stays within the box of its points.
fn in_view(c: &Curve, area: Rect) -> bool {
    let (mut low, mut high) = (c.points[0], c.points[0]);
    for p in c.points {
        (low.x, low.y, high.x, high.y) = (low.x.min(p.x), low.y.min(p.y), high.x.max(p.x), high.y.max(p.y));
    }
    low.x <= area.x + area.w && high.x >= area.x && low.y <= area.y + area.h && high.y >= area.y
}
