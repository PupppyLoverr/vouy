//! Precise work on the canvas: handles inside shapes, the scale tool, even gaps, swapping, guides and distances.

use std::cell::RefCell;

use vouy_design_core::canvas::{ScaleDrag, ShapeDrag, ShapeHandle, ShapeMark, hit_shape_handle, shape_marks};
use vouy_design_core::doc::{Guide, GuideAxis, HandleMirror, ListKind, PaintKind};
use vouy_design_core::ops::{self, Arrange, GapDrag, LookChange, Properties, SmartGaps, TypeChange, guide_line};

use super::points::{Points, PointsDrag, Tool as PointTool};
use super::*;
use crate::commands::{Cmd, Kind};
use crate::panels::right::Common;

/// More layers than this are not looked at for even gaps while the pointer moves.
const MOST_GAPS: usize = 300;
const REACH: f32 = 7.;

thread_local! {
    /// The copied properties. All windows share them.
    static LOOK: RefCell<Option<Properties>> = const { RefCell::new(None) };
}

/// The commands of this module, of the points of a shape and of the rulers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FineCmd {
    EditPoints,
    OutlineText,
    Tidy,
    Swap,
    Round,
    CopyLook,
    PasteLook,
    PasteReplace,
    PasteOver,
    List(Option<ListKind>),
    Rulers,
    Guides,
    ClearGuides,
    Grids,
    Point(PointTool),
    Join,
    ClosePath,
    Smooth,
    DeleteKeep,
    Done,
}

impl FineCmd {
    pub fn kind(self) -> Kind {
        match self {
            Self::Rulers | Self::Guides | Self::ClearGuides | Self::Grids => Kind::View,
            Self::Point(_) | Self::Join | Self::ClosePath | Self::Smooth | Self::DeleteKeep | Self::Done => Kind::Points,
            Self::Tidy | Self::Swap | Self::Round | Self::OutlineText => Kind::Arrange,
            _ => Kind::Edit,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::EditPoints | Self::OutlineText | Self::Done => "vector",
            Self::Tidy => "tidy",
            Self::Swap => "swap",
            Self::CopyLook | Self::PasteLook | Self::PasteReplace | Self::PasteOver => "copy",
            Self::List(Some(ListKind::Numbered)) => "list-numbers",
            Self::List(_) => "list",
            Self::Rulers | Self::Guides | Self::ClearGuides => "ruler",
            Self::Grids => "columns",
            Self::Point(tool) => tool.icon(),
            Self::Join => "join",
            Self::ClosePath => "close-path",
            Self::Smooth => "smooth",
            Self::DeleteKeep => "trash",
            Self::Round => "pixels",
        }
    }

    /// Commands that work on the text that is typed and must not end it.
    pub fn keeps_text(self) -> bool {
        matches!(self, Self::List(_) | Self::Rulers | Self::Guides | Self::Grids)
    }
}

/// A mark of this module under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hot {
    Shape(ShapeHandle),
    Gap(usize),
    /// The ring in the middle of one of the layers with even gaps.
    Ring(NodeId),
    Guide(usize),
}

pub enum FineDrag {
    Points(PointsDrag),
    Scale(Box<ScaleDrag>),
    Shape(Box<ShapeDrag>, ShapeHandle, Option<LookChange>),
    Gap(Box<GapDrag>, usize, Option<f32>),
    Swap { from: NodeId, over: Option<NodeId> },
    Guide { index: usize, out: bool },
}

pub struct Fine {
    pub act: FineDrag,
    pub start: Point<Pixels>,
    pub moved: bool,
}

type GapsOf = (u64, Vec<NodeId>, Option<SmartGaps>);

/// What this module remembers for a window.
pub struct Precise {
    pub points: Option<Points>,
    pub pointer: Point<Pixels>,
    pub alt: bool,
    pub hot: Option<Hot>,
    /// The pointer is over the selected shape, so its handles show.
    near: bool,
    /// The guide that was clicked last. Delete removes it.
    pub guide: Option<usize>,
    /// A guide on its way out of a ruler.
    pub new_guide: Option<(GuideAxis, Point<Pixels>)>,
    /// The drag behind the label of a field.
    pub scrub: Option<GapDrag>,
    /// The place that stays still when the scale field is used, as a share of the box.
    pub anchor: Vec2,
    gaps: Option<GapsOf>,
    pub framed: Option<(u64, NodeId, Vec<NodeId>)>,
}

impl Default for Precise {
    fn default() -> Self {
        Self {
            points: None,
            pointer: Point::default(),
            alt: false,
            hot: None,
            near: false,
            guide: None,
            new_guide: None,
            scrub: None,
            anchor: Vec2::new(0.5, 0.5),
            gaps: None,
            framed: None,
        }
    }
}

impl Workspace {
    // Commands

    pub fn run_fine(&mut self, cmd: FineCmd, ids: &[NodeId], cx: &mut Context<Self>) {
        match cmd {
            FineCmd::EditPoints => {
                if let [id] = ids {
                    self.enter_points(*id, cx);
                }
            }
            FineCmd::OutlineText => {
                let done = self.ed.outline_text(ids);
                self.check(done, cx);
            }
            FineCmd::Tidy => {
                let done = self.ed.tidy_up(ids, Arrange::Auto, None);
                if self.check(done, cx) == Some(false) {
                    self.hint("The gaps are even already.", cx);
                }
            }
            FineCmd::Swap => {
                if let [a, b] = ids {
                    let done = self.ed.swap_layers(*a, *b);
                    self.check(done, cx);
                }
            }
            FineCmd::Round => {
                let done = self.ed.round_to_pixels(ids);
                if self.check(done, cx) == Some(false) {
                    self.hint("Everything is on whole pixels already.", cx);
                }
            }
            FineCmd::CopyLook => {
                if let Some(id) = self.ed.top_selection().first().copied() {
                    let look = self.ed.copy_properties(id);
                    if let Some(look) = self.check(look, cx) {
                        LOOK.with(|l| *l.borrow_mut() = Some(look));
                    }
                }
            }
            FineCmd::PasteLook => {
                if let Some(look) = LOOK.with(|l| l.borrow().clone()) {
                    let done = self.ed.paste_properties(ids, &look);
                    self.check(done, cx);
                } else {
                    self.hint("Copy the properties of a layer first.", cx);
                }
            }
            FineCmd::PasteReplace | FineCmd::PasteOver => {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                let Some(text) = text.filter(|t| ops::is_clip(t) || vouy_design_core::svg::looks_like_svg(t)) else {
                    self.hint("Copy one or more layers first.", cx);
                    return;
                };
                let done = if cmd == FineCmd::PasteReplace { self.ed.paste_to_replace(&text, ids) } else { self.ed.paste_over(&text, ids) };
                self.check(done, cx);
            }
            FineCmd::List(kind) => self.set_list(kind, cx),
            FineCmd::Rulers => {
                self.prefs.rulers = !self.prefs.rulers;
                self.save_prefs(cx);
            }
            FineCmd::Guides => {
                self.ed.aids.guides = !self.ed.aids.guides;
                self.precise.guide = None;
            }
            FineCmd::ClearGuides => {
                self.precise.guide = None;
                let done = self.ed.clear_guides(None);
                self.check(done, cx);
            }
            FineCmd::Grids => self.ed.aids.grids = !self.ed.aids.grids,
            // The rest belongs to the points of a shape and was handled before.
            _ => {}
        }
    }

    /// Marks every paragraph, or while text is typed the ones that are selected.
    pub fn set_list(&mut self, kind: Option<ListKind>, cx: &mut Context<Self>) {
        if let Some(text) = &mut self.text {
            let kind = kind.filter(|_| text.list(&self.ed) != kind);
            text.set_list(&mut self.ed, kind);
            cx.notify();
            return;
        }
        // The key of a kind that is on already takes it away.
        let kind = kind.filter(|_| self.list_kind() != Common::One(kind));
        let ids = self.ed.editable_selection();
        let done = self.ed.set_type(&ids, &TypeChange::List(kind));
        self.check(done, cx);
    }

    pub fn can_fine(&self, cmd: FineCmd, ids: &[NodeId]) -> bool {
        let points = self.precise.points.as_ref();
        let all = |f: fn(&Node) -> bool| !ids.is_empty() && ids.iter().filter_map(|id| self.ed.doc.get(*id)).all(f);
        let picked = || points.is_some_and(|p| p.edit.has_selection());
        match cmd {
            FineCmd::EditPoints => points.is_none() && ids.len() == 1 && all(has_points),
            FineCmd::OutlineText | FineCmd::List(_) => all(|n| matches!(n.kind, NodeKind::Text(_))),
            FineCmd::Tidy => ids.len() > 1,
            FineCmd::Swap => ids.len() == 2,
            FineCmd::Round | FineCmd::PasteReplace | FineCmd::PasteOver => !ids.is_empty(),
            FineCmd::CopyLook => !self.ed.selection().is_empty(),
            FineCmd::PasteLook => !ids.is_empty() && LOOK.with(|l| l.borrow().is_some()),
            FineCmd::ClearGuides => !self.ed.guides(self.ed.page()).is_empty(),
            FineCmd::Rulers | FineCmd::Guides | FineCmd::Grids => true,
            FineCmd::Point(_) | FineCmd::Done => points.is_some(),
            FineCmd::Join => points.is_some_and(|p| p.edit.selected_points().count() == 2),
            FineCmd::ClosePath => points.is_some_and(|p| p.edit.marks(&self.ed).points.iter().any(|m| m.open)),
            FineCmd::Smooth => points.is_some_and(|p| p.edit.selected_points().next().is_some()),
            FineCmd::DeleteKeep => picked(),
        }
    }

    pub fn fine_on(&self, cmd: FineCmd) -> bool {
        match cmd {
            FineCmd::Rulers => self.prefs.rulers,
            FineCmd::Guides => self.ed.aids.guides,
            FineCmd::Grids => self.ed.aids.grids,
            FineCmd::Point(tool) => self.precise.points.as_ref().is_some_and(|p| p.tool == tool),
            _ => false,
        }
    }

    /// Takes the commands that mean something else here than for whole layers. True when it did the work.
    pub fn run_fine_first(&mut self, cmd: Cmd, cx: &mut Context<Self>) -> bool {
        if let Some(index) = self.precise.guide.take() {
            match cmd {
                Cmd::Delete if self.gesture.is_none() => {
                    let done = self.ed.remove_guides(&[index]);
                    self.check(done, cx);
                    return true;
                }
                Cmd::Escape if self.gesture.is_none() && self.picker.is_none() => return true,
                _ => {}
            }
        }
        self.run_points(cmd, cx)
    }

    // What is under the pointer

    pub fn even_gaps(&mut self) -> Option<&SmartGaps> {
        let ids = self.ed.selection();
        if ids.len() < 2 || ids.len() > MOST_GAPS || self.tool != Tool::Select || self.text.is_some() || self.linking() {
            return None;
        }
        let rev = self.ed.rev();
        if self.precise.gaps.as_ref().is_none_or(|(r, of, _)| *r != rev || of != ids) {
            let ids = self.ed.editable_selection();
            self.precise.gaps = Some((rev, self.ed.selection().to_vec(), self.ed.smart_gaps(&ids)));
        }
        self.precise.gaps.as_ref()?.2.as_ref()
    }

    /// The gaps found by the last call of [`Self::even_gaps`], when they still fit.
    fn gaps_now(&self) -> Option<&SmartGaps> {
        let (rev, ids, gaps) = self.precise.gaps.as_ref()?;
        gaps.as_ref().filter(|_| *rev == self.ed.rev() && ids == self.ed.selection() && self.tool == Tool::Select && !self.linking())
    }

    fn shape_marks(&self) -> (Option<NodeId>, Vec<ShapeMark>) {
        match self.ed.selection() {
            [id] if self.tool == Tool::Select
                && self.text.is_none()
                && self.precise.points.is_none()
                && self.crop.is_none()
                && !self.linking()
                && !self.ed.is_locked(*id) =>
            {
                (Some(*id), shape_marks(&self.ed, *id, self.view.zoom))
            }
            _ => (None, Vec::new()),
        }
    }

    pub fn hot_at(&mut self, at: Point<Pixels>) -> Option<Hot> {
        if self.tool != Tool::Select || self.text.is_some() || self.crop.is_some() || self.space || self.preview {
            return None;
        }
        let (local, p, zoom) = (self.to_local(at), self.to_page(at), self.view.zoom);
        let (_, marks) = self.shape_marks();
        if let Some(handle) = hit_shape_handle(&marks, p, REACH / zoom) {
            return Some(Hot::Shape(handle));
        }
        if self.grab_at(local).is_some() {
            return None;
        }
        if let Some(gaps) = self.even_gaps() {
            // A gap that is thin on screen can still be grabbed.
            let slack = |v: f32| ((6. / zoom - v) / 2.).max(0.);
            let over = |r: &Rect| {
                let (x, y) = (slack(r.w), slack(r.h));
                p.x >= r.x - x && p.x <= r.x + r.w + x && p.y >= r.y - y && p.y <= r.y + r.h + y
            };
            let bar = gaps.bars.iter().position(|b| over(&b.area));
            let ids: Vec<NodeId> = gaps.rows.iter().flatten().copied().collect();
            if let Some(id) = ids.into_iter().find(|id| self.ring(*id).is_some_and(|c| near(c, at, 8.))) {
                return Some(Hot::Ring(id));
            }
            if let Some(bar) = bar {
                return Some(Hot::Gap(bar));
            }
        }
        self.guide_at(at).map(Hot::Guide)
    }

    /// The middle of a layer with even gaps, when it is large enough on screen for a ring.
    fn ring(&self, id: NodeId) -> Option<Point<Pixels>> {
        let b = self.ed.bounds(id).filter(|b| b.w.min(b.h) * self.view.zoom >= 28.)?;
        Some(self.at(Vec2::new(b.x + b.w / 2., b.y + b.h / 2.)))
    }

    fn guide_at(&self, at: Point<Pixels>) -> Option<usize> {
        if !self.ed.aids.guides {
            return None;
        }
        let guides = self.ed.guides(self.ed.page());
        let off = |g: &Guide| {
            let [a, b] = guide_line(&self.ed.doc, g)?.map(|p| self.at(p));
            Some(distance_to_line(at, a, b))
        };
        let mut found: Vec<(usize, f32)> = guides.iter().filter_map(|g| Some((g.index, off(&g.guide)?))).filter(|(_, d)| *d <= 3.).collect();
        found.sort_by(|a, b| a.1.total_cmp(&b.1));
        found.first().map(|(i, _)| *i)
    }

    /// Looks for marks under a pointer that only moves. True when one was found, so that no layer is.
    pub fn fine_hover(&mut self, at: Point<Pixels>, modifiers: Modifiers, cx: &mut Context<Self>) -> bool {
        self.precise.pointer = at;
        let alt = std::mem::replace(&mut self.precise.alt, modifiers.alt) != modifiers.alt;
        if self.precise.points.is_some() {
            self.hover = None;
            self.redraw_canvas(cx);
            return true;
        }
        let hot = if ui::secondary(&modifiers) { None } else { self.hot_at(at) };
        let near = self.tool == Tool::Select && self.selection_box().is_some_and(|b| in_box(&b, self.to_local(at)));
        let changed = hot != self.precise.hot || near != self.precise.near || alt;
        (self.precise.hot, self.precise.near) = (hot, near);
        if changed {
            self.redraw_canvas(cx);
        }
        if hot.is_some() && self.hover.take().is_some() {
            self.hover_changed(cx);
        }
        hot.is_some()
    }

    pub fn alt_changed(&mut self, alt: bool, cx: &mut Context<Self>) {
        if self.precise.alt != alt {
            self.precise.alt = alt;
            self.redraw_canvas(cx);
        }
    }

    pub fn fine_cursor(&self, at: Point<Pixels>) -> Option<CursorStyle> {
        let along = |axis: ops::Axis| if axis == ops::Axis::Horizontal { CursorStyle::ResizeLeftRight } else { CursorStyle::ResizeUpDown };
        let gap = |i: usize| self.gaps_now().and_then(|g| g.bars.get(i)).map(|b| along(b.axis));
        let guide = |i: usize| {
            let g = self.ed.guides(self.ed.page()).into_iter().find(|g| g.index == i)?;
            Some(along(if g.guide.axis == GuideAxis::X { ops::Axis::Horizontal } else { ops::Axis::Vertical }))
        };
        match &self.gesture {
            Some(Gesture::Fine(fine)) => match &fine.act {
                FineDrag::Points(_) => Some(self.points_cursor(at)),
                FineDrag::Scale(_) => None,
                FineDrag::Shape(..) => Some(CursorStyle::PointingHand),
                FineDrag::Gap(_, bar, _) => gap(*bar).or(Some(CursorStyle::ResizeLeftRight)),
                FineDrag::Swap { .. } => Some(CursorStyle::ClosedHand),
                FineDrag::Guide { index, .. } => guide(*index),
            },
            Some(_) => None,
            None if self.space || self.tool == Tool::Hand || self.preview => None,
            None if self.precise.points.is_some() => Some(self.points_cursor(at)),
            None => match self.precise.hot? {
                Hot::Shape(_) => Some(CursorStyle::PointingHand),
                Hot::Gap(i) => gap(i),
                Hot::Ring(_) => Some(CursorStyle::OpenHand),
                Hot::Guide(i) => guide(i),
            },
        }
    }

    // Drags

    /// A press on one of the marks. True when it was taken.
    pub fn fine_down(&mut self, e: &MouseDownEvent, p: Vec2, cx: &mut Context<Self>) -> bool {
        self.precise.pointer = e.position;
        self.precise.guide = None;
        self.sync_points();
        if self.precise.points.is_some() {
            self.points_down(e, p, cx);
            return true;
        }
        if self.text.is_some() || ui::secondary(&e.modifiers) {
            return false;
        }
        let act = if self.tool == Tool::Scale {
            let ids = self.ed.editable_selection();
            match self.grab_at(self.to_local(e.position)) {
                Some(Grab::Resize(handle)) => ScaleDrag::begin(&self.ed, &ids, handle, p).map(|d| FineDrag::Scale(Box::new(d))),
                _ => None,
            }
        } else {
            match self.hot_at(e.position) {
                Some(Hot::Shape(handle)) => {
                    let id = self.ed.selection()[0];
                    ShapeDrag::begin(&self.ed, id, handle, p, self.view.zoom).map(|d| FineDrag::Shape(Box::new(d), handle, None))
                }
                Some(Hot::Gap(bar)) => {
                    let ids = self.ed.editable_selection();
                    GapDrag::begin(&self.ed, &ids, bar, p).map(|d| FineDrag::Gap(Box::new(d), bar, None))
                }
                Some(Hot::Ring(from)) if !e.modifiers.shift => Some(FineDrag::Swap { from, over: None }),
                Some(Hot::Guide(index)) => Some(FineDrag::Guide { index, out: false }),
                _ => None,
            }
        };
        let Some(act) = act else { return false };
        self.gesture = Some(Gesture::Fine(Fine { act, start: e.position, moved: false }));
        true
    }

    pub fn fine_move(&mut self, fine: &mut Fine, at: Point<Pixels>, m: Modifiers, cx: &mut Context<Self>) {
        self.precise.pointer = at;
        if !fine.moved && near(fine.start, at, 3.) {
            return;
        }
        fine.moved = true;
        let p = self.to_page(at);
        match &mut fine.act {
            FineDrag::Points(drag) => self.points_move(drag, p, m),
            FineDrag::Scale(drag) => drag.update(&mut self.ed, p, m.alt),
            FineDrag::Shape(drag, _, change) => {
                let mods = Mods { keep_ratio: m.alt, step: m.shift, snap: true, from_center: false };
                *change = drag.update(&mut self.ed, p, mods);
            }
            FineDrag::Gap(drag, _, gap) => *gap = Some(drag.update(&mut self.ed, p)),
            FineDrag::Swap { from, over } => {
                let ids: Vec<NodeId> = self.gaps_now().map(|g| g.rows.iter().flatten().copied().collect()).unwrap_or_default();
                *over = ids.into_iter().filter(|id| id != from).find(|id| self.ed.bounds(*id).is_some_and(|b| b.contains(p)));
            }
            FineDrag::Guide { index, out } => {
                let index = *index;
                if let Some(g) = self.ed.guides(self.ed.page()).into_iter().find(|g| g.index == index) {
                    *out = self.prefs.rulers && self.off_canvas(g.guide.axis, at);
                    let done = self.ed.preview_guide(index, self.guide_for(g.guide.axis, p));
                    self.check(done, cx);
                }
            }
        }
        self.right.update(cx, |_, cx| cx.notify());
    }

    pub fn fine_up(&mut self, fine: Fine, cx: &mut Context<Self>) {
        let moved = fine.moved;
        match fine.act {
            FineDrag::Points(drag) => self.points_up(drag, moved, cx),
            FineDrag::Scale(drag) => {
                drag.finish(&mut self.ed);
            }
            FineDrag::Shape(drag, ..) => {
                drag.finish(&mut self.ed);
            }
            FineDrag::Gap(drag, ..) => {
                drag.finish(&mut self.ed);
            }
            FineDrag::Swap { from, .. } if !moved => self.ed.select([from]),
            FineDrag::Swap { from, over } => {
                if let Some(over) = over {
                    let done = self.ed.swap_layers(from, over);
                    self.check(done, cx);
                }
            }
            FineDrag::Guide { index, .. } if !moved => {
                self.ed.clear_selection();
                self.precise.guide = Some(index);
            }
            FineDrag::Guide { index, out: true } => {
                self.ed.cancel_live();
                let done = self.ed.remove_guides(&[index]);
                self.check(done, cx);
            }
            FineDrag::Guide { .. } => {
                self.ed.commit_live();
            }
        }
        self.precise.hot = None;
    }

    pub fn fine_cancel(&mut self, fine: Fine) {
        match fine.act {
            FineDrag::Points(drag) => self.points_cancel(drag),
            FineDrag::Scale(drag) => drag.cancel(&mut self.ed),
            FineDrag::Shape(drag, ..) => drag.cancel(&mut self.ed),
            FineDrag::Gap(drag, ..) => drag.cancel(&mut self.ed),
            FineDrag::Swap { .. } => {}
            FineDrag::Guide { .. } => self.ed.cancel_live(),
        }
    }

    /// Double click on a shape opens its points. A picture is left alone.
    pub fn opens_points(&self, id: NodeId) -> bool {
        let picture = |n: &Node| n.fills.iter().any(|f| matches!(f.kind, PaintKind::Image { .. }));
        self.ed.is_selected(id) && self.ed.selection().len() == 1 && self.ed.doc.get(id).is_some_and(|n| has_points(n) && !picture(n))
    }

    // Painting

    pub fn paint_fine(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.paint_guides(window, cx);
        if self.precise.points.is_some() {
            self.paint_points(window, cx);
            return;
        }
        let pointer = self.precise.pointer;
        let tag = point(pointer.x + px(18.), pointer.y + px(24.));
        let drag = match &self.gesture {
            Some(Gesture::Fine(fine)) => Some(&fine.act),
            Some(_) => return,
            None => None,
        };
        match drag {
            Some(FineDrag::Scale(drag)) => badge(&format!("{}×", number(drag.factor())), tag, MARK, window, cx),
            Some(FineDrag::Gap(_, bar, gap)) => {
                if let Some(bar) = self.ed.smart_gaps(&self.ed.editable_selection()).as_ref().and_then(|g| g.bars.get(*bar)) {
                    self.paint_gap(&bar.area, window);
                }
                if let Some(gap) = gap {
                    badge(&number(*gap), tag, GUIDE, window, cx);
                }
                return;
            }
            _ => {}
        }
        let held = match drag {
            Some(FineDrag::Shape(_, handle, _)) => Some(*handle),
            _ => None,
        };
        if held.is_some() || (drag.is_none() && self.precise.near) {
            let (id, marks) = self.shape_marks();
            for mark in marks {
                let hot = held == Some(mark.handle) || (drag.is_none() && self.precise.hot == Some(Hot::Shape(mark.handle)));
                // Only the grabbed handle stays during a drag, the others would jump around.
                if held.is_none() || hot {
                    dot(self.at(mark.at), 8., if hot { MARK } else { gpui::white() }, MARK, window);
                }
                if hot && let Some(text) = id.and_then(|id| self.ed.doc.get(id)).and_then(|n| handle_text(n, mark.handle)) {
                    badge(&text, point(pointer.x, pointer.y - px(20.)), MARK, window, cx);
                }
            }
        }
        if let Some(gaps) = self.gaps_now() {
            if let (Some(Hot::Gap(i)), None) = (self.precise.hot, drag)
                && let Some(bar) = gaps.bars.get(i)
            {
                self.paint_gap(&bar.area, window);
                let gap = if bar.axis == ops::Axis::Horizontal { gaps.across } else { gaps.down };
                badge(&number(gap.unwrap_or_default()), tag, GUIDE, window, cx);
            }
            let (swapped, over) = match drag {
                Some(FineDrag::Swap { from, over }) => (Some(*from), *over),
                _ => (None, None),
            };
            if self.precise.near || drag.is_some() {
                for bar in &gaps.bars {
                    let r = bar.area;
                    let (c, wide) = (self.at(Vec2::new(r.x + r.w / 2., r.y + r.h / 2.)), bar.axis == ops::Axis::Horizontal);
                    let grip = if wide { size(px(3.), px(14.)) } else { size(px(14.), px(3.)) };
                    let at = point(c.x - grip.width / 2., c.y - grip.height / 2.);
                    window.paint_quad(fill(Bounds::new(at, grip), GUIDE).corner_radii(px(1.5)));
                }
                for id in gaps.rows.iter().flatten() {
                    if let Some(c) = self.ring(*id) {
                        let hot = self.precise.hot == Some(Hot::Ring(*id)) || swapped == Some(*id);
                        dot(c, 10., if hot { GUIDE } else { gpui::white() }, GUIDE, window);
                    }
                }
            }
            if let Some(id) = over {
                self.outline(&self.screen_corners(id), 2., GUIDE, window);
            }
            if let Some(c) = swapped.and_then(|id| self.ring(id)) {
                line(c, pointer, 1.5, GUIDE, window);
                dot(pointer, 10., GUIDE, GUIDE, window);
            }
        }
        if drag.is_none() {
            self.paint_distances(window, cx);
        }
    }

    fn paint_gap(&self, r: &Rect, window: &mut Window) {
        let area = Bounds::from_corners(self.at(Vec2::new(r.x, r.y)), self.at(Vec2::new(r.x + r.w, r.y + r.h)));
        window.paint_quad(fill(area, GUIDE.opacity(0.22)));
    }

    /// What the distances lead to while Alt is held.
    pub fn measured_to(&self) -> Option<NodeId> {
        if !self.precise.alt || self.tool != Tool::Select || self.text.is_some() || self.precise.points.is_some() {
            return None;
        }
        let parent = self.ed.doc.get(*self.ed.top_selection().first()?)?.parent.filter(|p| *p != self.ed.page());
        self.hover.filter(|id| !self.ed.is_selected(*id)).or(parent)
    }

    /// With Alt held: how far the selection is from the layer under the pointer, or from what holds it.
    fn paint_distances(&self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.ed.top_selection();
        let Some(to) = self.measured_to() else { return };
        self.outline(&self.screen_corners(to), 1., GUIDE, window);
        for d in self.ed.distances(&ids, to) {
            if let Some([a, b]) = d.lead {
                dashed(self.at(a), self.at(b), GUIDE, window);
            }
            let (a, b) = (self.at(d.from), self.at(d.to));
            line(a, b, 1., GUIDE, window);
            let across = d.axis == ops::Axis::Horizontal;
            for end in [a, b] {
                let (dx, dy) = if across { (px(0.), px(3.)) } else { (px(3.), px(0.)) };
                line(point(end.x - dx, end.y - dy), point(end.x + dx, end.y + dy), 1., GUIDE, window);
            }
            let shift = if across { point(px(0.), px(13.)) } else { point(px(20.), px(0.)) };
            badge(&number(d.length), point((a.x + b.x) / 2. + shift.x, (a.y + b.y) / 2. + shift.y), GUIDE, window, cx);
        }
    }
}

/// Layers whose outline can be edited point by point.
pub fn has_points(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Rectangle | NodeKind::Ellipse(_) | NodeKind::Polygon { .. } | NodeKind::Star { .. } | NodeKind::Line | NodeKind::Vector { .. })
}

/// What a handle is for and the value it has.
fn handle_text(n: &Node, handle: ShapeHandle) -> Option<String> {
    let tau = std::f32::consts::TAU;
    Some(match (handle, &n.kind) {
        (ShapeHandle::Radius(i), _) => format!("Radius {}", number(n.corner_radii[i.min(3)])),
        (ShapeHandle::ArcStart, NodeKind::Ellipse(a)) => format!("Start {}°", number(a.start.to_degrees().rem_euclid(360.).round())),
        (ShapeHandle::ArcEnd, NodeKind::Ellipse(a)) => format!("Arc {}%", number(((a.end - a.start).abs().min(tau) / tau * 100.).round())),
        (ShapeHandle::InnerRadius, NodeKind::Ellipse(a)) => format!("Hole {}%", number((a.inner_radius * 100.).round())),
        (ShapeHandle::StarRatio, NodeKind::Star { inner_ratio, .. }) => format!("Ratio {}%", number((inner_ratio * 100.).round())),
        (ShapeHandle::PointCount, NodeKind::Star { count, .. } | NodeKind::Polygon { count }) => format!("Points {count}"),
        _ => return None,
    })
}

pub fn near(a: Point<Pixels>, b: Point<Pixels>, reach: f32) -> bool {
    f32::from(a.x - b.x).hypot(f32::from(a.y - b.y)) <= reach
}

fn distance_to_line(p: Point<Pixels>, a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    let f = |v: Pixels| f32::from(v) as f64;
    let (dx, dy) = (f(b.x) - f(a.x), f(b.y) - f(a.y));
    let t = (((f(p.x) - f(a.x)) * dx + (f(p.y) - f(a.y)) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0., 1.);
    (f(a.x) + dx * t - f(p.x)).hypot(f(a.y) + dy * t - f(p.y)) as f32
}

fn in_box(corners: &[Vec2; 4], p: Vec2) -> bool {
    let side = |a: Vec2, b: Vec2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let sides = [0, 1, 2, 3].map(|i| side(corners[i], corners[(i + 1) % 4]));
    sides.iter().all(|s| *s >= 0.) || sides.iter().all(|s| *s <= 0.)
}

pub fn dot(center: Point<Pixels>, side: f32, inside: Hsla, ring: Hsla, window: &mut Window) {
    window.paint_quad(fill(square(center, side), inside).corner_radii(px(side / 2.)).border_widths(px(1.5)).border_color(ring));
}

pub fn dashed(a: Point<Pixels>, b: Point<Pixels>, color: Hsla, window: &mut Window) {
    let mut path = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(3.)]);
    path.move_to(a);
    path.line_to(b);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The modes of handles that a point can have, for the inspector.
pub const MIRRORS: [(HandleMirror, &str, &str); 3] = [
    (HandleMirror::None, "handles-free", "Handles move on their own"),
    (HandleMirror::Angle, "handles-angle", "Handles stay in line"),
    (HandleMirror::AngleAndLength, "handles-even", "Handles stay in line and equally long"),
];
