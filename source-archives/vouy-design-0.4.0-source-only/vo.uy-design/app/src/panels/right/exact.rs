//! Numbers of the inspector that are not a property of one layer: points, gaps, layout grids and the scale.

use gpui::{AnyElement, Context, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px};
use vouy_design_core::doc::{LayoutGrid, NodeKind, Vec2};
use vouy_design_core::ops::{Axis, GapDrag, TypeChange};

use super::*;
use crate::theme::Theme;
use crate::ui::{self, Step, Tips};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Exact {
    PointX,
    PointY,
    PointRadius,
    GapX,
    GapY,
    Factor,
    MaxLines,
    /// Copies of a repeat grid.
    Across,
    Down,
    GridCount(u8),
    GridGutter(u8),
    GridMargin(u8),
    GridSize(u8),
}

impl Exact {
    /// The number of the layout grid the value belongs to.
    fn grid(self) -> Option<usize> {
        match self {
            Self::GridCount(i) | Self::GridGutter(i) | Self::GridMargin(i) | Self::GridSize(i) => Some(i as usize),
            _ => None,
        }
    }

    fn of(self, grid: &LayoutGrid) -> Option<f32> {
        match (self, grid) {
            (Self::GridSize(_), LayoutGrid::Grid { size, .. }) => Some(*size),
            (Self::GridCount(_), LayoutGrid::Columns { count, .. } | LayoutGrid::Rows { count, .. }) => Some(*count as f32),
            (Self::GridGutter(_), LayoutGrid::Columns { gutter, .. } | LayoutGrid::Rows { gutter, .. }) => Some(*gutter),
            (Self::GridMargin(_), LayoutGrid::Columns { offset, .. } | LayoutGrid::Rows { offset, .. }) => Some(*offset),
            _ => None,
        }
    }

    fn put(self, grid: &LayoutGrid, v: f32) -> LayoutGrid {
        let mut grid = grid.clone();
        match (self, &mut grid) {
            (Self::GridSize(_), LayoutGrid::Grid { size, .. }) => *size = v.max(1.),
            (Self::GridCount(_), LayoutGrid::Columns { count, .. } | LayoutGrid::Rows { count, .. }) => *count = v.round().clamp(1., 1000.) as u32,
            (Self::GridGutter(_), LayoutGrid::Columns { gutter, .. } | LayoutGrid::Rows { gutter, .. }) => *gutter = v.max(0.),
            (Self::GridMargin(_), LayoutGrid::Columns { offset, .. } | LayoutGrid::Rows { offset, .. }) => *offset = v.max(0.),
            _ => {}
        }
        grid
    }
}

impl Workspace {
    pub fn exact(&self, what: Exact) -> Common<f32> {
        let some = |v: Option<f32>| v.map_or(Common::None, Common::One);
        match what {
            Exact::PointX => some(self.points_place().map(|p| p.x)),
            Exact::PointY => some(self.points_place().map(|p| p.y)),
            Exact::PointRadius => {
                let Some(marks) = self.point_marks() else { return Common::None };
                let any = marks.points.iter().any(|p| p.selected);
                let mut radii = marks.points.iter().filter(|p| p.selected || !any).map(|p| p.radius);
                match radii.next() {
                    Some(first) if radii.all(|r| r == first) => Common::One(first),
                    Some(_) => Common::Mixed,
                    None => Common::None,
                }
            }
            Exact::GapX | Exact::GapY => {
                let gaps = self.ed.smart_gaps(&self.ed.editable_selection());
                some(gaps.and_then(|g| if what == Exact::GapX { g.across } else { g.down }))
            }
            Exact::Across | Exact::Down => some(self.copies(what == Exact::Across)),
            Exact::Factor => Common::One(1.),
            Exact::MaxLines => match self.common(|n| match &n.kind {
                NodeKind::Text(t) => Some(t.max_lines.unwrap_or(0)),
                _ => None,
            }) {
                Common::One(0) | Common::None => Common::None,
                Common::One(n) => Common::One(n as f32),
                Common::Mixed => Common::Mixed,
            },
            _ => {
                let i = what.grid().unwrap_or_default();
                self.common(|n| n.kind.frame_props()?.grids.get(i).and_then(|g| what.of(g)))
            }
        }
    }

    /// Sets the number as one undo step.
    pub fn set_exact(&mut self, what: Exact, v: f32, cx: &mut Context<Self>) {
        self.end_text(cx);
        let ids = self.ed.editable_selection();
        match what {
            Exact::PointX | Exact::PointY => {
                if let Some(old) = self.points_place() {
                    let by = if what == Exact::PointX { Vec2::new(v - old.x, 0.) } else { Vec2::new(0., v - old.y) };
                    self.shift_points(by, cx);
                }
            }
            Exact::PointRadius => self.point_change(cx, |p, ed| p.set_radius(ed, v.max(0.), false)),
            Exact::GapX | Exact::GapY => {
                let (x, y) = if what == Exact::GapX { (Some(v), None) } else { (None, Some(v)) };
                let done = self.ed.set_gaps(&ids, x, y);
                self.check(done, cx);
            }
            Exact::Across | Exact::Down => self.set_copies(what == Exact::Across, v, cx),
            Exact::Factor => {
                let done = self.ed.scale(&ids, v, self.precise.anchor);
                self.check(done, cx);
            }
            Exact::MaxLines => {
                let done = self.ed.set_type(&ids, &TypeChange::MaxLines((v >= 1.).then(|| v.round().min(10_000.) as u32)));
                self.check(done, cx);
            }
            _ => {
                if let Some((i, grid)) = self.grid_with(what, v) {
                    let done = self.ed.set_layout_grid(&ids, i, grid);
                    self.check(done, cx);
                }
            }
        }
    }

    fn grid_with(&self, what: Exact, v: f32) -> Option<(usize, LayoutGrid)> {
        let i = what.grid()?;
        let grid = self.nodes().next()?.kind.frame_props()?.grids.get(i)?;
        Some((i, what.put(grid, v)))
    }

    pub fn exact_done(&mut self, what: Exact, text: &str, cx: &mut Context<Self>) {
        let now = self.exact(what);
        if text.is_empty() && what == Exact::MaxLines && now.any() {
            self.set_exact(what, 0., cx);
        } else if let Some(v) = parse(text)
            && now != Common::One(v)
            && exact_text(&now) != text
        {
            self.set_exact(what, v, cx);
        }
    }

    pub fn exact_step(&mut self, what: Exact, text: &str, by: f32, cx: &mut Context<Self>) {
        let by = if what == Exact::Factor { by / 10. } else { by };
        let Some(v) = parse(text).or(self.exact(what).one()).or((what == Exact::MaxLines).then_some(0.)) else { return };
        if what == Exact::Factor {
            // The field starts at 1 again after every use, so the arrows only change what is typed.
            if let Some((field, _)) = self.fields.get(&Key::Exact(what)) {
                field.clone().update(cx, |f, cx| f.sync(&crate::canvas::number((v + by).max(0.01)), cx));
            }
            self.typed = Some((Key::Exact(what), self.ed.selection().to_vec()));
            return;
        }
        self.set_exact(what, v + by, cx);
        let now = exact_text(&self.exact(what));
        if let Some((field, _)) = self.fields.get(&Key::Exact(what)) {
            field.clone().update(cx, |f, cx| f.sync(&now, cx));
        }
    }

    /// The field of a number, with a label that changes it when dragged.
    pub fn exact_field(&mut self, what: Exact, icon: &'static str, tip: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let key = Key::Exact(what);
        let value = exact_text(&self.exact(what));
        let field = self.field(key, &value, window, cx);
        if what == Exact::MaxLines {
            field.update(cx, |f, _| f.set_placeholder("All lines"));
        }
        let t = Theme::get(cx);
        let mark = if icon.chars().count() <= 2 {
            div().text_size(px(11.5)).text_color(t.faint).child(icon).into_any_element()
        } else {
            ui::icon(icon, 13., t.faint).into_any_element()
        };
        let label =
            div().id("label").debug_selector(|| format!("label-{key:?}")).h_full().w(px(22.)).ml(px(-6.)).flex().flex_none().items_center().justify_center();
        let label = label.child(mark).when(what != Exact::Factor, |d| {
            d.cursor(gpui::CursorStyle::ResizeLeftRight).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.scrub_exact(what, e.position, cx);
                }),
            )
        });
        ui::field_box(SharedString::from(format!("{key:?}")), cx)
            .gap(px(2.))
            .tip(tip)
            .child(label)
            .child(div().flex_1().min_w_0().child(field))
            .into_any_element()
    }

    fn scrub_exact(&mut self, what: Exact, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        self.finish_field(cx);
        self.end_text(cx);
        self.commit_field();
        let start = self.exact(what).one();
        self.pull(at, move |this, pull, step, cx| {
            if step == Step::Move {
                let by = if pull.fine { (pull.travel * 10.).round() / 10. } else { pull.travel.round() };
                this.slide_exact(what, start.unwrap_or(0.), by, cx);
                cx.notify();
                return;
            }
            if let Some(gaps) = this.precise.scrub.take() {
                if step == Step::Drop {
                    gaps.finish(&mut this.ed);
                } else {
                    gaps.cancel(&mut this.ed);
                }
            }
            if step == Step::Drop {
                this.settle_points();
            } else if let Some(points) = &mut this.precise.points {
                points.edit.cancel_drag(&mut this.ed);
            }
        });
    }

    fn slide_exact(&mut self, what: Exact, start: f32, by: f32, cx: &mut Context<Self>) {
        let ids = self.ed.editable_selection();
        match what {
            Exact::PointX => self.slide_points(Vec2::new(by, 0.)),
            Exact::PointY => self.slide_points(Vec2::new(0., by)),
            Exact::PointRadius => self.point_change(cx, |p, ed| p.set_radius(ed, (start + by).max(0.), true)),
            Exact::GapX | Exact::GapY => {
                let axis = if what == Exact::GapX { Axis::Horizontal } else { Axis::Vertical };
                if self.precise.scrub.is_none() {
                    let first = self.ed.smart_gaps(&ids).and_then(|g| g.bars.iter().position(|b| b.axis == axis && b.index == 0));
                    self.precise.scrub = first.and_then(|i| GapDrag::begin(&self.ed, &ids, i, Vec2::ZERO));
                }
                if let Some(drag) = &mut self.precise.scrub {
                    // The middle of the first gap moves half as far as the gap grows.
                    drag.update(&mut self.ed, Vec2::new(by / 2., by / 2.));
                }
            }
            Exact::Factor => {}
            Exact::MaxLines => {
                let done = self.ed.preview_type(&ids, &TypeChange::MaxLines(Some((start + by / 10.).round().clamp(1., 10_000.) as u32)));
                self.check(done, cx);
            }
            _ => {
                if let Some((i, grid)) = self.grid_with(what, start + by) {
                    let done = self.ed.preview_layout_grid(&ids, i, grid);
                    self.check(done, cx);
                }
            }
        }
    }
}

fn exact_text(value: &Common<f32>) -> String {
    match value {
        Common::One(v) => crate::canvas::number(*v),
        Common::Mixed => "Mixed".into(),
        Common::None => String::new(),
    }
}
