//! The handles of a repeat grid on the canvas, and its numbers in the panel.

use std::cell::RefCell;

use gpui::{AnyElement, Bounds, Context, CursorStyle, Pixels, Point, Window, fill, point, prelude::*, px, size};
use vouy_design_core::doc::{NodeId, Vec2};
use vouy_design_core::ops::{MAX_COPIES, Repeat};

use crate::canvas::badge;
use crate::commands::{Cmd, Tool};
use crate::extra::ExtraCmd;
use crate::panels::right::Exact;
use crate::theme::MARK;
use crate::ui::{self, Tips, row, section};
use crate::workspace::Workspace;

/// How far the handles stand outside the grid.
const OUT: f32 = 15.;
const LONG: f32 = 30.;
const THICK: f32 = 6.;
const GAP: f32 = 16.;

/// The last answer, since the canvas asks with every move of the mouse.
type Answer = (u64, NodeId, Option<Repeat>);

#[derive(Default)]
pub struct Known(RefCell<Option<Answer>>);

pub struct RepeatDrag {
    right: bool,
    grid: Repeat,
    from: Vec2,
    /// The number of undo steps before the drag.
    steps: usize,
    shown: (usize, usize),
}

impl Workspace {
    /// The grid that is selected alone.
    pub fn repeat_now(&self) -> Option<Repeat> {
        let [id] = self.ed.editable_selection()[..] else { return None };
        let mut known = self.extra.repeats.0.borrow_mut();
        let rev = self.ed.rev();
        match &*known {
            Some((at, of, answer)) if (*at, *of) == (rev, id) => *answer,
            _ => {
                let answer = self.ed.repeat_of(id);
                *known = Some((rev, id, answer));
                answer
            }
        }
    }

    pub fn make_repeat(&mut self, ids: &[NodeId], cx: &mut Context<Self>) {
        self.settle(cx);
        let made = self.ed.repeat(ids, 2, 2, Vec2::new(GAP, GAP));
        if self.check(made, cx).is_some() {
            self.hint("Drag the bars at the right and the bottom for more copies.", cx);
        }
    }

    /// The handles with the middle of each: the one at the right first.
    pub fn repeat_handles(&self) -> Vec<(bool, Point<Pixels>)> {
        let idle = self.tool == Tool::Select
            && self.text.is_none()
            && self.pen.is_none()
            && self.crop.is_none()
            && self.precise.points.is_none()
            && !self.linking()
            && !self.preview;
        let Some(grid) = idle.then(|| self.repeat_now()).flatten() else { return Vec::new() };
        let [a, b, c, d] = self.screen_corners(grid.frame);
        let out = |p: Vec2, q: Vec2, from: Vec2| {
            let along = Vec2::new(p.x - from.x, p.y - from.y);
            let long = along.x.hypot(along.y).max(1e-3);
            let mid = Vec2::new((p.x + q.x) / 2., (p.y + q.y) / 2.);
            self.area.origin + point(px(mid.x + along.x / long * OUT), px(mid.y + along.y / long * OUT))
        };
        let places = [(true, grid.grows.0, out(b, c, a)), (false, grid.grows.1, out(d, c, a))];
        places.into_iter().filter(|(_, on, _)| *on).map(|(right, _, at)| (right, at)).collect()
    }

    pub fn repeat_handle_at(&self, at: Point<Pixels>) -> Option<bool> {
        let hit = |right: bool, p: Point<Pixels>| {
            let (x, y) = (f32::from(p.x - at.x).abs(), f32::from(p.y - at.y).abs());
            let (w, h) = if right { (8., LONG / 2. + 3.) } else { (LONG / 2. + 3., 8.) };
            x <= w && y <= h
        };
        self.repeat_handles().into_iter().find(|(right, p)| hit(*right, *p)).map(|(right, _)| right)
    }

    pub fn repeat_cursor(&self, at: Point<Pixels>) -> Option<CursorStyle> {
        self.repeat_handle_at(at).map(|right| if right { CursorStyle::ResizeLeftRight } else { CursorStyle::ResizeUpDown })
    }

    fn in_grid(&self, id: NodeId, at: Point<Pixels>) -> Option<Vec2> {
        Some(self.ed.doc.world_transform(id).invert()?.apply(self.to_page(at)))
    }

    pub fn begin_repeat(&mut self, at: Point<Pixels>) -> Option<RepeatDrag> {
        let (right, grid) = self.repeat_handle_at(at).zip(self.repeat_now())?;
        let from = self.in_grid(grid.frame, at)?;
        self.ed.commit_live();
        Some(RepeatDrag { right, grid, from, steps: self.ed.steps(), shown: (grid.across, grid.count) })
    }

    pub fn drag_repeat(&mut self, drag: &mut RepeatDrag, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(to) = self.in_grid(drag.grid.frame, at) else { return };
        let grid = &drag.grid;
        let (moved, step) = if drag.right { (to.x - drag.from.x, grid.item.x + grid.gap.x) } else { (to.y - drag.from.y, grid.item.y + grid.gap.y) };
        let more = (moved / step.max(1.)).round();
        let grown = |now: usize, other: usize| (now as f32 + more).clamp(1., (MAX_COPIES / other.max(1)).max(1) as f32) as usize;
        let (across, down) = if drag.right { (grown(grid.across, grid.down()), grid.down()) } else { (grid.across, grown(grid.down(), grid.across)) };
        // A last line that is not full stays like that until the drag changes something.
        let wanted = if (across, down) == (grid.across, grid.down()) { (across, grid.count) } else { (across, across * down) };
        if wanted == drag.shown {
            return;
        }
        drag.shown = wanted;
        let done = self.ed.take_back(drag.steps);
        self.check(done, cx);
        if wanted != (grid.across, grid.count) {
            let done = self.ed.set_repeat(grid.frame, wanted.0, wanted.1);
            self.check(done, cx);
        }
    }

    pub fn cancel_repeat(&mut self, drag: RepeatDrag) {
        // Going back cannot fail for steps that were just made.
        let _ = self.ed.take_back(drag.steps);
    }

    pub fn paint_repeat(&self, held: Option<&RepeatDrag>, window: &mut Window, cx: &mut Context<Self>) {
        for (right, at) in self.repeat_handles() {
            let on = held.is_some_and(|d| d.right == right);
            let thick = if on { THICK + 2. } else { THICK };
            let (w, h) = if right { (thick, LONG) } else { (LONG, thick) };
            let bar = |grow: f32| Bounds::centered_at(at, size(px(w + grow), px(h + grow)));
            window.paint_quad(fill(bar(3.), gpui::white()).corner_radii(px(6.)));
            window.paint_quad(fill(bar(0.), MARK).corner_radii(px(4.)));
            if let Some(drag) = held.filter(|_| on) {
                let (across, count) = drag.shown;
                let text = format!("{across} × {}", count.div_ceil(across.max(1)));
                let place = if right { point(at.x + px(30.), at.y) } else { point(at.x, at.y + px(22.)) };
                badge(&text, place, MARK, window, cx);
            }
        }
    }

    /// The badge with the size moves down when a handle is where it would be.
    pub fn below_handles(&self) -> f32 {
        if self.repeat_now().is_some_and(|r| r.grows.1) { 16. } else { 0. }
    }

    pub fn repeat_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let grid = self.repeat_now()?;
        let mut fields = Vec::new();
        if grid.grows.0 {
            fields.push(self.exact_field(Exact::Across, "column-add", "Copies side by side", window, cx));
        }
        if grid.grows.1 {
            fields.push(self.exact_field(Exact::Down, "list", "Lines of copies", window, cx));
        }
        let mut rows = vec![row(fields)];
        if self.can_extra(ExtraCmd::FillData, &[grid.frame]) {
            let fill = ui::button("fill-data", "Fill with data", false, cx)
                .debug_selector(|| "fill-data".into())
                .flex_1()
                .rounded(px(8.))
                .h(px(ui::LINE))
                .text_size(px(12.5))
                .cmd_tip(Cmd::Extra(ExtraCmd::FillData))
                .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Extra(ExtraCmd::FillData), window, cx)));
            rows.push(row(vec![fill.into_any_element()]));
        }
        Some(section("Repeat", None, rows, cx))
    }

    pub fn copies(&self, across: bool) -> Option<f32> {
        self.repeat_now().filter(|g| if across { g.grows.0 } else { g.grows.1 }).map(|g| if across { g.across } else { g.down() } as f32)
    }

    pub fn set_copies(&mut self, across: bool, v: f32, cx: &mut Context<Self>) {
        let Some(grid) = self.repeat_now() else { return };
        let v = v.round().clamp(1., MAX_COPIES as f32) as usize;
        let done = match across {
            // More columns put the same copies into fewer lines, unless there is only one line.
            true if grid.down() > 1 && grid.grows.1 => self.ed.set_repeat(grid.frame, v, grid.count),
            true => self.ed.set_repeat(grid.frame, v, v),
            false => self.ed.set_repeat(grid.frame, grid.across, grid.across * v),
        };
        self.check(done, cx);
    }
}
