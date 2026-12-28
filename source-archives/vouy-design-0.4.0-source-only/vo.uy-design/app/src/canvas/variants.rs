//! Component sets on the canvas: their dashed outline, the button that adds a variant, and where a dragged component lands.

use vouy_design_core::doc::{LayoutDirection, variant_set};

use super::*;
use crate::commands::Cmd;
use crate::ui::Tips;

const PLUS: f32 = 24.;

impl Workspace {
    /// The component sets of the page.
    fn sets(&mut self) -> Vec<NodeId> {
        let (rev, page) = (self.ed.rev(), self.ed.page());
        if self.shelf.sets.as_ref().is_none_or(|(r, p, _)| *r != rev || *p != page) {
            let mut found = Vec::new();
            self.ed.doc.walk(page, |n, _| found.extend(matches!(n.kind, NodeKind::ComponentSet(_)).then_some(n.id)));
            self.shelf.sets = Some((rev, page, found));
        }
        self.shelf.sets.as_ref().map(|(.., list)| list.clone()).unwrap_or_default()
    }

    /// A set has no look of its own, so a dashed line shows what belongs to it.
    pub fn paint_sets(&mut self, window: &mut Window) {
        for id in self.sets() {
            if !self.ed.is_shown(id) {
                continue;
            }
            let [a, b, c, d] = self.screen_corners(id);
            let o = self.area.origin;
            let at = |p: Vec2| point(o.x + px(p.x), o.y + px(p.y));
            if (a.y - b.y).abs() < 0.01 && c.x > a.x && c.y > a.y {
                window.paint_quad(outline(Bounds::from_corners(at(a), at(c)), COMPONENT, gpui::BorderStyle::Dashed).corner_radii(px(5.)));
                continue;
            }
            let mut path = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(3.)]);
            path.move_to(at(a));
            for p in [b, c, d, a] {
                path.line_to(at(p));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, COMPONENT);
            }
        }
    }

    /// The set that is selected, or that a selected variant is in.
    fn chosen_set(&self) -> Option<NodeId> {
        let [id] = self.ed.editable_selection()[..] else { return None };
        match self.ed.doc.get(id)?.kind {
            NodeKind::ComponentSet(_) => Some(id),
            _ => variant_set(&self.ed.doc, id),
        }
    }

    /// The plus next to a set. It copies the selected variant, or the last one of the set.
    pub fn variant_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let busy = self.gesture.is_some() || self.text.is_some() || self.pen.is_some() || self.space || self.preview || self.flight.is_some();
        if busy || self.tool != Tool::Select || self.dialog.is_some() || self.finder.is_some() {
            return None;
        }
        let corners = self.screen_corners(self.chosen_set()?);
        let (mut right, mut top, mut bottom, mut left) = (f32::MIN, f32::MAX, f32::MIN, f32::MAX);
        for p in corners {
            (left, right, top, bottom) = (left.min(p.x), right.max(p.x), top.min(p.y), bottom.max(p.y));
        }
        let free = self.free();
        let (low, high) = (top.max(free.y), bottom.min(free.y + free.h));
        if high - low < PLUS || right < free.x || left > free.x + free.w {
            return None;
        }
        // At the edge of the free canvas it moves inside the set.
        let x = (right + 14.).min(free.x + free.w - PLUS);
        let y = (low + high - PLUS) / 2.;
        let button = ui::stop(div().id("variant-plus"))
            .debug_selector(|| "variant-plus".into())
            .size(px(PLUS))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(COMPONENT)
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .occlude()
            .cmd_tip(Cmd::AddVariant)
            .child(ui::icon("plus", 14., gpui::white()))
            .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::AddVariant, window, cx)));
        Some(div().absolute().left(px(x.round())).top(px(y.round())).child(button).into_any_element())
    }

    /// Follows a component that is dragged from the assets.
    pub fn carried_over(&mut self, carried: &Carried, at: Point<Pixels>, cx: &mut Context<Self>) {
        let landing = self.over_canvas(at).and_then(|p| self.landing_of(&carried.piece, p));
        if landing != self.shelf.landing {
            self.shelf.landing = landing;
            self.redraw_canvas(cx);
        }
    }

    fn landing_of(&self, piece: &crate::panels::left::assets::Piece, p: Vec2) -> Option<(NodeId, usize)> {
        use crate::panels::left::assets::Piece;
        let id = match piece {
            Piece::Block(_) => return Some(self.ed.block_place(p)),
            Piece::Own(id) => *id,
            // Only a copy in the document can say which frames would hold it. Before the first one any component stands in for it.
            Piece::Library { id, key } => {
                let copy = self.ed.doc.library.external.get(&vouy_design_core::doc::local_key(id, key)).and_then(|e| e.node);
                match copy {
                    Some(copy) => copy,
                    None => return Some((vouy_design_core::canvas::frame_at(&self.ed.doc, self.ed.page(), p, &[]), usize::MAX)),
                }
            }
        };
        self.ed.drop_place(id, p).ok()
    }

    /// The frame that would take a dragged component in, and the place between its layers.
    pub fn paint_landing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !cx.has_active_drag() {
            self.shelf.landing = None;
        }
        let Some((parent, index)) = self.shelf.landing.filter(|(parent, _)| *parent != self.ed.page()) else { return };
        let color = self.mark(parent);
        self.outline(&self.screen_corners(parent), 2., color, window);
        let Some(node) = self.ed.doc.get(parent) else { return };
        let Some(layout) = node.kind.frame_props().and_then(|f| f.auto_layout.as_ref()) else { return };
        let flows = |id: &NodeId| self.ed.doc.get(*id).is_some_and(|n| n.visible && !n.layout_child.absolute);
        let before = node.children.iter().take(index).rev().find(|id| flows(id)).and_then(|id| self.ed.bounds(*id));
        let after = node.children.iter().skip(index).find(|id| flows(id)).and_then(|id| self.ed.bounds(*id));
        let across = layout.direction == LayoutDirection::Horizontal;
        let half = layout.item_spacing / 2.;
        let end = |b: Rect| if across { b.x + b.w } else { b.y + b.h };
        let start = |b: Rect| if across { b.x } else { b.y };
        let (at, beside) = match (before, after) {
            (_, Some(b)) => (start(b) - half, b),
            (Some(b), None) => (end(b) + half, b),
            _ => return,
        };
        let (a, b) =
            if across { (Vec2::new(at, beside.y), Vec2::new(at, beside.y + beside.h)) } else { (Vec2::new(beside.x, at), Vec2::new(beside.x + beside.w, at)) };
        line(self.at(a), self.at(b), 2., color, window);
    }
}
