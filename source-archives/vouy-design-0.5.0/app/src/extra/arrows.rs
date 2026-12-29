//! Arrows that join layers: drawn between the selected ones, with ends that can be dragged to others.

use gpui::{AnyElement, Context, Modifiers, Pixels, Point, Window, fill, point, prelude::*, px};
use vouy_design_core::doc::{NodeId, NodeKind, Vec2};
use vouy_design_core::ops::arrows::{ArrowEnd, ArrowLine, ArrowLook, ArrowTo};

use crate::commands::Tool;
use crate::panels::right::{Choice, Common, Key, name_of};
use crate::theme::MARK;
use crate::ui::{self, Tips, row, section};
use crate::workspace::Workspace;

const KNOB: f32 = 10.;

pub const ENDS: [(ArrowEnd, &str); 5] =
    [(ArrowEnd::None, "No mark"), (ArrowEnd::Arrow, "Arrow"), (ArrowEnd::Triangle, "Triangle"), (ArrowEnd::Circle, "Circle"), (ArrowEnd::Diamond, "Diamond")];
const LINES: [(ArrowLine, &str, &str); 3] =
    [(ArrowLine::Elbowed, "arrow-elbow", "With corners"), (ArrowLine::Straight, "arrow-line", "Straight"), (ArrowLine::Curved, "arrow-curve", "Curved")];

pub struct ArrowDrag {
    id: NodeId,
    start: bool,
    /// The layer that the end would be attached to.
    over: Option<NodeId>,
}

impl Workspace {
    /// The arrow that is selected alone.
    pub fn arrow_now(&self) -> Option<NodeId> {
        let [id] = self.ed.selection()[..] else { return None };
        self.ed.arrow_of(id).map(|_| id)
    }

    pub fn can_join(&self, ids: &[NodeId]) -> bool {
        !ids.is_empty() && ids.iter().all(|id| self.ed.arrow_of(*id).is_none())
    }

    pub fn join(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        // The order in which they were selected is the way the arrows go.
        let ids = self.ed.selection().to_vec();
        let done = self.ed.join_layers(&ids, &ArrowLook::default());
        if self.check(done, cx).is_some() && ids.len() == 1 {
            self.hint("Drag the end of the arrow onto a layer.", cx);
        }
    }

    /// Both ends on the screen, the start first.
    fn arrow_ends(&self) -> Option<(NodeId, [Point<Pixels>; 2])> {
        let id = self.arrow_now().filter(|id| !self.ed.is_locked(*id) && self.tool == Tool::Select && !self.preview && !self.linking())?;
        let c = self.ed.arrow_of(id)?;
        let world = self.ed.doc.world_transform(self.ed.doc.get(id)?.parent?);
        let to = |p: Vec2| {
            let p = self.view.to_screen(world.apply(p));
            self.area.origin + point(px(p.x), px(p.y))
        };
        Some((id, [to(c.start.point), to(c.end.point)]))
    }

    pub fn arrow_end_at(&self, at: Point<Pixels>) -> Option<(NodeId, bool)> {
        let (id, ends) = self.arrow_ends()?;
        let near = |p: Point<Pixels>| f32::from(p.x - at.x).hypot(f32::from(p.y - at.y)) <= KNOB;
        // The end lies on top when both are at one place.
        [1, 0].into_iter().find(|i| near(ends[*i])).map(|i| (id, i == 0))
    }

    pub fn begin_arrow(&mut self, at: Point<Pixels>) -> Option<ArrowDrag> {
        let (id, start) = self.arrow_end_at(at)?;
        self.ed.commit_live();
        self.index();
        Some(ArrowDrag { id, start, over: None })
    }

    /// Goes onto the outermost layer below, or with Ctrl or Cmd onto exactly the one there.
    pub fn drag_arrow(&mut self, drag: &mut ArrowDrag, at: Point<Pixels>, keys: Modifiers, cx: &mut Context<Self>) {
        let p = self.to_page(at);
        let found = self.hits.as_ref().map(|(_, _, index)| index.all_at(&self.ed, p, 4. / self.view.zoom)).unwrap_or_default();
        let other = self.ed.arrow_of(drag.id).and_then(|c| if drag.start { c.end.node } else { c.start.node });
        let hit = found.into_iter().find(|id| self.ed.arrow_of(*id).is_none());
        let hit = hit.map(|id| if keys.secondary(cx) { id } else { self.outermost(id) });
        drag.over = hit.filter(|id| Some(*id) != other);
        let to = drag.over.map_or(ArrowTo::Point(p), ArrowTo::Layer);
        let done = self.ed.preview_arrow_end(drag.id, drag.start, to);
        self.check(done, cx);
    }

    fn outermost(&self, id: NodeId) -> NodeId {
        let up = std::iter::successors(Some(id), |id| self.ed.doc.get(*id)?.parent);
        let holds = |id: &NodeId| self.ed.doc.get(*id).is_some_and(|n| !matches!(n.kind, NodeKind::Page { .. } | NodeKind::Section));
        up.take_while(holds).last().unwrap_or(id)
    }

    pub fn paint_arrow_ends(&self, held: Option<&ArrowDrag>, window: &mut Window) {
        if let Some(over) = held.and_then(|d| d.over) {
            self.outline(&self.screen_corners(over), 2., MARK, window);
        }
        let Some((_, ends)) = self.arrow_ends() else { return };
        for (i, p) in ends.into_iter().enumerate() {
            let on = held.is_some_and(|d| d.start == (i == 0));
            let dot = |side: f32| gpui::Bounds::centered_at(p, gpui::size(px(side), px(side)));
            window.paint_quad(fill(dot(KNOB + 2.), MARK).corner_radii(px(KNOB / 2. + 1.)));
            window.paint_quad(fill(dot(KNOB - 1.), if on { MARK } else { gpui::white() }).corner_radii(px((KNOB - 1.) / 2.)));
        }
    }

    pub fn restyle(&mut self, look: ArrowLook, cx: &mut Context<Self>) {
        self.end_text(cx);
        let ids = self.ed.editable_selection();
        let done = self.ed.restyle_arrows(&ids, &look);
        self.check(done, cx);
        cx.notify();
    }

    /// Takes the words from the field of the panel.
    pub fn label_arrow(&mut self, text: &str, cx: &mut Context<Self>) {
        let same = |this: &Self, id: &NodeId| this.ed.arrow_of(*id).and_then(|c| c.label.as_ref()).map_or("", |l| &l.content) == text;
        if self.ed.selection().iter().any(|id| self.ed.arrow_of(*id).is_some() && !same(self, id)) {
            self.restyle(ArrowLook { label: Some(text.into()), ..Default::default() }, cx);
        }
    }

    pub fn arrow_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let of = |n: &vouy_design_core::doc::Node| match &n.kind {
            NodeKind::Connector(c) => Some(c.clone()),
            _ => None,
        };
        let line = self.common(|n| of(n).map(|c| c.line));
        let start = name_of(&ENDS, self.common(|n| of(n).map(|c| c.start_cap)));
        let end = name_of(&ENDS, self.common(|n| of(n).map(|c| c.end_cap)));
        let label = match self.common(|n| of(n).map(|c| c.label.map(|l| l.content).unwrap_or_default())) {
            Common::One(words) => words,
            _ => String::new(),
        };
        let words = self.field(Key::ArrowLabel, &label, window, cx);
        words.update(cx, |f, _| f.set_placeholder("Label"));
        let set = |this: &mut Self, line: ArrowLine, cx: &mut Context<Self>| this.restyle(ArrowLook { line: Some(line), ..Default::default() }, cx);
        let turn = ui::tool("turn-arrow", "swap", false, true, cx).debug_selector(|| "turn-arrow".into()).tip("Point the other way").on_click(cx.listener(
            |this, _, _, cx| {
                let ids = this.ed.editable_selection();
                let done = this.ed.turn_arrows(&ids);
                this.check(done, cx);
                cx.notify();
            },
        ));
        let rows = vec![
            row(vec![self.icons("arrow-line", line, &LINES, set, cx)]),
            row(vec![
                self.choose(Choice::ArrowMark(true), start, "Mark at the start", cx),
                turn.into_any_element(),
                self.choose(Choice::ArrowMark(false), end, "Mark at the end", cx),
            ]),
            row(vec![
                ui::field_box("arrow-label", cx)
                    .debug_selector(|| "arrow-label".into())
                    .tip("Words in the middle of the arrow")
                    .child(gpui::div().flex_1().min_w_0().child(words))
                    .into_any_element(),
            ]),
        ];
        section("Arrow", None, rows, cx)
    }
}
