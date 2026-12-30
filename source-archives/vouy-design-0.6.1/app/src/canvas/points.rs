//! Editing the points of one shape: its tools, its bar and its marks.

use vouy_design_core::canvas::VectorEdit;
use vouy_design_core::canvas::vector_edit::{DragMode, PointMark, PointMods, VectorHit, VectorMarks};

use super::fine::{Fine, FineCmd, FineDrag, dot, near};
use super::*;
use crate::commands::{Cmd, Kind};
use crate::shell::{DOCK, EDGE};
use crate::ui::Tips;

/// What a press does while the points of a shape are open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Move,
    Pen,
    Bend,
    Cut,
    Fill,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::Move, Tool::Pen, Tool::Bend, Tool::Cut, Tool::Fill];

    pub fn icon(self) -> &'static str {
        match self {
            Tool::Move => "st-select",
            Tool::Pen => "pen",
            Tool::Bend => "bend",
            Tool::Cut => "scissors",
            Tool::Fill => "bucket",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Tool::Move => "Drag points or lines. Double click a line to add a point.",
            Tool::Pen => "Click to add points, drag to bend.",
            Tool::Bend => "Drag a line to bend it, or pull handles out of a point.",
            Tool::Cut => "Click a line or a point to cut the path.",
            Tool::Fill => "Click a closed area to fill or empty it.",
        }
    }
}

pub struct Points {
    pub edit: VectorEdit,
    pub tool: Tool,
    /// The state of the document the session has seen.
    rev: u64,
}

pub enum PointsDrag {
    Edit { hit: VectorHit, bend: bool },
    Pen,
    Marquee { from: Vec2, to: Vec2, before: Vec<usize> },
}

impl Workspace {
    pub fn enter_points(&mut self, id: NodeId, cx: &mut Context<Self>) {
        self.end_text(cx);
        self.end_crop();
        let opened = VectorEdit::enter(&mut self.ed, id);
        if let Some(edit) = self.check(opened, cx) {
            self.ed.select([edit.id()]);
            self.precise.points = Some(Points { edit, tool: Tool::Move, rev: self.ed.rev() });
            (self.tool, self.hover, self.precise.hot) = (super::Tool::Select, None, None);
            (self.menu, self.picker) = (None, None);
        }
    }

    pub fn leave_points(&mut self) {
        if let Some(mut points) = self.precise.points.take() {
            points.edit.cancel_drag(&mut self.ed);
        }
    }

    /// Follows changes from elsewhere, and leaves when the shape is gone or something else is selected.
    pub fn sync_points(&mut self) {
        let away = self.home || self.preview || self.text.is_some() || self.tool != super::Tool::Select;
        let Some(points) = &mut self.precise.points else { return };
        if points.edit.is_dragging() {
            return;
        }
        let rev = self.ed.rev();
        let sound = !away && self.ed.selection() == [points.edit.id()] && (points.rev == rev || points.edit.sync(&self.ed));
        points.rev = rev;
        if !sound {
            self.precise.points = None;
        }
    }

    /// An undo gives back the selection of that time, which must not end the session.
    pub fn keep_points(&mut self) {
        if let Some(id) = self.precise.points.as_ref().map(|p| p.edit.id()).filter(|id| self.ed.doc.get(*id).is_some()) {
            self.ed.select([id]);
        }
        self.sync_points();
    }

    /// Ends a drag of points that a command interrupts.
    pub fn settle_points(&mut self) {
        if let Some(points) = self.precise.points.as_mut().filter(|p| p.edit.is_dragging()) {
            // A step that cannot be kept was already taken back.
            let _ = points.edit.finish_drag(&mut self.ed);
        }
    }

    fn with_points<T>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut VectorEdit, &mut vouy_design_core::Editor) -> EditResult<T>) -> Option<T> {
        let points = self.precise.points.as_mut()?;
        let done = f(&mut points.edit, &mut self.ed);
        self.check(done, cx)
    }

    /// Commands act on the points while a shape is open. True when this one did.
    pub fn run_points(&mut self, cmd: Cmd, cx: &mut Context<Self>) -> bool {
        self.sync_points();
        if self.precise.points.is_none() || self.gesture.is_some() {
            return false;
        }
        match cmd {
            Cmd::Escape if self.picker.is_some() || self.renaming.is_some() => return false,
            Cmd::Escape => {
                let points = self.precise.points.as_mut().expect("checked above");
                if points.edit.is_drawing() {
                    points.edit.end_path();
                } else if points.tool != Tool::Move {
                    self.pick_point_tool(Tool::Move);
                } else if points.edit.has_selection() {
                    points.edit.clear_selection();
                } else {
                    self.leave_points();
                }
            }
            Cmd::Enter | Cmd::Fine(FineCmd::Done) => self.leave_points(),
            Cmd::Delete => self.delete_points(false, cx),
            Cmd::Fine(FineCmd::DeleteKeep) => self.delete_points(true, cx),
            Cmd::SelectAll => {
                if let Some(points) = &mut self.precise.points {
                    points.edit.select_all();
                }
            }
            Cmd::Nudge(x, y) => {
                self.with_points(cx, |p, ed| p.nudge(ed, x as f32, y as f32));
            }
            Cmd::BigNudge(x, y) => {
                self.with_points(cx, |p, ed| p.nudge(ed, x as f32 * 10., y as f32 * 10.));
            }
            Cmd::Align(to) => {
                self.with_points(cx, |p, ed| p.align(ed, to));
            }
            Cmd::Distribute(axis) => {
                self.with_points(cx, |p, ed| p.distribute(ed, axis));
            }
            Cmd::Fine(FineCmd::Point(tool)) => self.pick_point_tool(tool),
            Cmd::Fine(FineCmd::Join) => {
                self.with_points(cx, |p, ed| p.join(ed));
            }
            Cmd::Fine(FineCmd::ClosePath) => {
                self.with_points(cx, |p, ed| p.close(ed));
            }
            Cmd::Fine(FineCmd::Smooth) => {
                self.with_points(cx, |p, ed| p.toggle_smooth(ed));
            }
            Cmd::Undo | Cmd::Redo | Cmd::Copy | Cmd::Fine(FineCmd::CopyLook) => return false,
            _ if matches!(cmd.kind(), Kind::View | Kind::File) => return false,
            _ => {
                self.leave_points();
                return false;
            }
        }
        cx.notify();
        true
    }

    fn delete_points(&mut self, heal: bool, cx: &mut Context<Self>) {
        if self.with_points(cx, |p, ed| p.delete(ed, heal)) == Some(false) {
            self.precise.points = None;
        }
    }

    fn pick_point_tool(&mut self, tool: Tool) {
        let Some(points) = &mut self.precise.points else { return };
        match (tool == Tool::Pen, points.edit.has_pen()) {
            (true, false) => points.edit.take_pen(&mut self.ed),
            (false, true) => points.edit.drop_pen(&mut self.ed),
            _ => {}
        }
        points.tool = tool;
    }

    fn point_mods(&self, m: Modifiers) -> PointMods {
        PointMods { step: m.shift, snap: self.prefs.snap && !ui::secondary(&m), free: m.alt }
    }

    fn reach(&self) -> f32 {
        7. / self.view.zoom
    }

    // Input

    pub fn points_down(&mut self, e: &MouseDownEvent, p: Vec2, cx: &mut Context<Self>) {
        let (reach, mods) = (self.reach(), self.point_mods(e.modifiers));
        let Some(points) = &mut self.precise.points else { return };
        let hit = points.edit.hit(&self.ed, p, reach);
        let bend = points.tool == Tool::Bend || (points.tool == Tool::Move && ui::secondary(&e.modifiers));
        let act = match points.tool {
            Tool::Pen => {
                let done = points.edit.pen_down(&mut self.ed, p, reach, mods);
                self.check(done, cx).map(|()| PointsDrag::Pen)
            }
            Tool::Cut => {
                if let Some(hit) = hit {
                    let done = points.edit.cut(&mut self.ed, hit);
                    self.check(done, cx);
                }
                None
            }
            Tool::Fill => {
                let done = points.edit.toggle_area(&mut self.ed, p);
                self.check(done, cx);
                None
            }
            _ if e.click_count == 2 => {
                match hit {
                    Some(VectorHit::Point(i)) => {
                        points.edit.select_points([i]);
                        self.with_points(cx, |p, ed| p.toggle_smooth(ed));
                    }
                    Some(VectorHit::Segment { segment, t }) => {
                        self.with_points(cx, |p, ed| p.insert_point(ed, segment, t));
                    }
                    Some(VectorHit::Handle { .. }) => {}
                    None => self.leave_points(),
                }
                None
            }
            _ => match hit {
                Some(hit) if e.modifiers.shift && !matches!(hit, VectorHit::Handle { .. }) => {
                    points.edit.click(Some(hit), true);
                    None
                }
                Some(hit) => {
                    let mode = if bend { DragMode::Bend } else { DragMode::Move };
                    points.edit.begin_drag(&mut self.ed, hit, p, mode).then_some(PointsDrag::Edit { hit, bend })
                }
                None => {
                    let before = if e.modifiers.shift { points.edit.selected_points().collect() } else { Vec::new() };
                    points.edit.select_points(before.iter().copied());
                    Some(PointsDrag::Marquee { from: p, to: p, before })
                }
            },
        };
        self.gesture = act.map(|act| Gesture::Fine(Fine { act: FineDrag::Points(act), start: e.position, moved: false }));
        cx.notify();
    }

    pub fn points_move(&mut self, drag: &mut PointsDrag, p: Vec2, m: Modifiers) {
        let (reach, mods) = (self.reach(), self.point_mods(m));
        let Some(points) = &mut self.precise.points else { return };
        match drag {
            PointsDrag::Marquee { from, to, before } => {
                *to = p;
                points.edit.marquee(&self.ed, between(*from, *to), before);
            }
            _ => self.feedback = points.edit.update_drag(&mut self.ed, p, mods, reach),
        }
    }

    pub fn points_up(&mut self, drag: PointsDrag, moved: bool, cx: &mut Context<Self>) {
        match drag {
            PointsDrag::Marquee { .. } => {}
            PointsDrag::Pen => {
                self.with_points(cx, |p, ed| p.pen_up(ed));
            }
            PointsDrag::Edit { .. } if moved => {
                self.with_points(cx, |p, ed| p.finish_drag(ed));
            }
            PointsDrag::Edit { hit, bend } => {
                let Some(points) = &mut self.precise.points else { return };
                points.edit.cancel_drag(&mut self.ed);
                points.edit.click(Some(hit), false);
                if bend && matches!(hit, VectorHit::Point(_)) {
                    self.with_points(cx, |p, ed| p.toggle_smooth(ed));
                }
            }
        }
    }

    pub fn points_cancel(&mut self, drag: PointsDrag) {
        let Some(points) = &mut self.precise.points else { return };
        match drag {
            PointsDrag::Marquee { before, .. } => points.edit.select_points(before),
            _ => points.edit.cancel_drag(&mut self.ed),
        }
    }

    pub fn points_cursor(&self, at: Point<Pixels>) -> CursorStyle {
        let Some(points) = &self.precise.points else { return CursorStyle::Arrow };
        match points.tool {
            Tool::Pen | Tool::Cut | Tool::Fill => CursorStyle::Crosshair,
            _ => match points.edit.hit(&self.ed, self.to_page(at), self.reach()) {
                Some(_) => CursorStyle::PointingHand,
                None => CursorStyle::Arrow,
            },
        }
    }

    // Marks

    pub fn point_marks(&self) -> Option<VectorMarks> {
        Some(self.precise.points.as_ref()?.edit.marks(&self.ed))
    }

    /// The selected points as they are now, for the inspector.
    pub fn picked_points(&self) -> Vec<PointMark> {
        self.point_marks().map(|m| m.points.into_iter().filter(|p| p.selected).collect()).unwrap_or_default()
    }

    pub fn paint_points(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(points) = &self.precise.points else { return };
        let marks = points.edit.marks(&self.ed);
        let pointer = self.precise.pointer;
        let (p, reach) = (self.to_page(pointer), self.reach());
        let inside = self.free().contains(self.to_local(pointer));
        let idle = self.gesture.is_none() && inside;
        let hit = points.edit.hit(&self.ed, p, reach).filter(|_| idle);

        if points.tool == Tool::Fill
            && idle
            && let Some(area) = points.edit.area_at(&self.ed, p)
        {
            let mut path = PathBuilder::fill();
            for contour in &area.contours {
                let line: Vec<_> = contour.iter().map(|p| self.at(*p)).collect();
                if line.len() > 2 {
                    path.add_polygon(&line, true);
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, MARK.opacity(0.35));
            }
            badge(if area.filled { "Empty" } else { "Fill" }, point(pointer.x + px(24.), pointer.y + px(22.)), MARK, window, cx);
        }

        let over = match hit {
            Some(VectorHit::Segment { segment, .. }) if points.tool != Tool::Fill => Some(segment),
            _ => None,
        };
        for wide in [false, true] {
            let mut path = PathBuilder::stroke(px(if wide { 2.5 } else { 1. }));
            let mut any = false;
            for s in marks.segments.iter().filter(|s| (s.selected || over == Some(s.segment)) == wide) {
                any = true;
                let [a, b, c, d] = s.curve.map(|p| self.at(p));
                path.move_to(a);
                path.cubic_bezier_to(d, b, c);
            }
            if any && let Ok(path) = path.build() {
                window.paint_path(path, MARK);
            }
        }
        if idle && points.tool == Tool::Pen {
            let mods = PointMods { step: false, snap: self.prefs.snap, free: false };
            if let Some([a, b, c, d]) = points.edit.pen_line(&self.ed, p, reach, mods).map(|l| l.map(|p| self.at(p))) {
                let mut path = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(3.)]);
                path.move_to(a);
                path.cubic_bezier_to(d, b, c);
                if let Ok(path) = path.build() {
                    window.paint_path(path, MARK);
                }
            }
        }
        for h in &marks.handles {
            let at = self.at(h.at);
            line(self.at(h.from), at, 1., MARK.opacity(0.8), window);
            dot(at, 6., if h.selected { MARK } else { gpui::white() }, MARK, window);
        }
        let seen = self.area.dilate(px(8.));
        for m in &marks.points {
            let at = self.at(m.at);
            if seen.contains(&at) {
                let hot = hit == Some(VectorHit::Point(m.point));
                dot(at, if m.selected || hot { 9. } else { 7. }, if m.selected { MARK } else { gpui::white() }, MARK, window);
            }
        }
        if let Some(start) = marks.pen_start {
            dot(self.at(start), 9., MARK, MARK, window);
        }
        // Where a click on the line would add a point or cut it.
        if let (Some(VectorHit::Segment { segment, t }), Tool::Pen | Tool::Cut) = (hit, points.tool)
            && let Some(s) = marks.segments.get(segment)
        {
            let at = self.at(vouy_design_core::doc::vector::cubic_point(&s.curve, t));
            if points.tool == Tool::Cut {
                let arm = px(5.);
                line(point(at.x - arm, at.y - arm), point(at.x + arm, at.y + arm), 2., GUIDE, window);
                line(point(at.x - arm, at.y + arm), point(at.x + arm, at.y - arm), 2., GUIDE, window);
            } else {
                dot(at, 9., gpui::white(), MARK, window);
                line(point(at.x - px(2.), at.y), point(at.x + px(2.), at.y), 1., MARK, window);
                line(point(at.x, at.y - px(2.)), point(at.x, at.y + px(2.)), 1., MARK, window);
            }
        }
        if let Some(Gesture::Fine(Fine { act: FineDrag::Points(PointsDrag::Marquee { from, to, .. }), start, .. })) = &self.gesture
            && !near(*start, pointer, 1.)
        {
            let area = Bounds::from_corners(self.at(*from), self.at(*to));
            let area = Bounds::from_corners(area.origin.min(&area.bottom_right()), area.origin.max(&area.bottom_right()));
            window.paint_quad(fill(area, MARK.opacity(0.1)));
            window.paint_quad(outline(area, MARK, gpui::BorderStyle::Solid));
        }
    }

    // The bar

    /// Stands where the tools are, because those do not apply while points are edited.
    pub fn points_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = self.precise.points.as_ref()?.tool;
        let t = Theme::get(cx);
        let button = |cmd: FineCmd, on: bool, enabled: bool| {
            let icon = cmd.icon();
            ui::stop(div().id(icon))
                .debug_selector(move || format!("points-{icon}"))
                .size(px(32.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .when(on, |d| d.bg(t.accent))
                .when(!on && enabled, |d| d.hover(|s| s.bg(t.hover)))
                .when(enabled, |d| {
                    d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                        this.run(Cmd::Fine(cmd), window, cx);
                        window.focus(&this.focus, cx);
                    }))
                })
                .when(!enabled, |d| d.opacity(0.35))
                .cmd_tip(Cmd::Fine(cmd))
                .child(ui::icon(icon, 16., if on { t.on_accent } else { t.soft }))
        };
        let tools = Tool::ALL.map(|tool| button(FineCmd::Point(tool), now == tool, true));
        let changes = [FineCmd::Smooth, FineCmd::Join, FineCmd::ClosePath, FineCmd::DeleteKeep].map(|cmd| button(cmd, false, self.can_fine(cmd, &[])));
        let done = ui::button("points-done", "Done", true, cx).debug_selector(|| "points-done".into()).cmd_tip(Cmd::Fine(FineCmd::Done)).on_click(cx.listener(
            |this, _, window, cx| {
                this.run(Cmd::Fine(FineCmd::Done), window, cx);
                window.focus(&this.focus, cx);
            },
        ));
        let bar = ui::card(&t)
            .h(px(DOCK))
            .px(px(5.))
            .flex()
            .items_center()
            .gap(px(3.))
            .occlude()
            .children(tools)
            .child(div().w(px(10.)))
            .children(changes)
            .child(div().ml(px(8.)).child(done));
        let free = self.free();
        Some(
            div()
                .absolute()
                .left(px(free.x))
                .w(px(free.w))
                .bottom(px(EDGE + ui::GAP))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(ui::hint(now.hint(), cx))
                .child(bar)
                .into_any_element(),
        )
    }

    /// Whether points can be lined up, for the buttons of the inspector.
    pub fn aligns_points(&self, least: usize) -> bool {
        let count = |p: &Points| p.edit.selected_points().count() + 2 * p.edit.selected_segments().count();
        self.precise.points.as_ref().is_some_and(|p| count(p) >= least)
    }

    /// Where the selected points are, in the units of the X and Y fields.
    pub fn points_place(&self) -> Option<Vec2> {
        let edit = &self.precise.points.as_ref()?.edit;
        let b = edit.selection_bounds(&self.ed)?;
        let back = self.points_parent()?.invert()?;
        let r = [Vec2::new(b.x, b.y), Vec2::new(b.x + b.w, b.y), Vec2::new(b.x + b.w, b.y + b.h), Vec2::new(b.x, b.y + b.h)].map(|p| back.apply(p));
        Some(Vec2::new(r.iter().map(|p| p.x).fold(f32::MAX, f32::min), r.iter().map(|p| p.y).fold(f32::MAX, f32::min)))
    }

    fn points_parent(&self) -> Option<vouy_design_core::doc::Affine> {
        let parent = self.ed.doc.get(self.precise.points.as_ref()?.edit.id())?.parent?;
        Some(self.ed.doc.world_transform(parent))
    }

    /// Moves the selected points by a way given in the units of the X and Y fields.
    pub fn shift_points(&mut self, by: Vec2, cx: &mut Context<Self>) {
        let Some(world) = self.points_parent() else { return };
        let (from, to) = (world.apply(Vec2::ZERO), world.apply(by));
        self.with_points(cx, |p, ed| p.nudge(ed, to.x - from.x, to.y - from.y));
    }

    /// The same while a label is dragged.
    pub fn slide_points(&mut self, by: Vec2) {
        let Some(world) = self.points_parent() else { return };
        let Some(points) = &mut self.precise.points else { return };
        if !points.edit.is_dragging() {
            let point = points.edit.selected_points().next().map(VectorHit::Point);
            let Some(hit) = point.or_else(|| points.edit.selected_segments().next().map(|segment| VectorHit::Segment { segment, t: 0.5 })) else { return };
            points.edit.begin_drag(&mut self.ed, hit, Vec2::ZERO, DragMode::Move);
        }
        let (from, to) = (world.apply(Vec2::ZERO), world.apply(by));
        points.edit.update_drag(&mut self.ed, Vec2::new(to.x - from.x, to.y - from.y), PointMods::default(), 0.);
    }

    pub fn point_change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut VectorEdit, &mut vouy_design_core::Editor) -> EditResult<bool>) {
        self.with_points(cx, f);
    }
}
