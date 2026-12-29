//! Picks a color from what is drawn on the canvas.

use gpui::{AnyElement, Bounds, ClipboardItem, Context, MouseButton, MouseDownEvent, Pixels, Point, Window, div, fill, point, prelude::*, px, size, white};
use vouy_design_core::doc::{Color, NodeId, Paint};

use super::ExtraCmd;
use super::vision::Vision;
use crate::canvas::{label, shape};
use crate::commands::Cmd;
use crate::overlays::picker::{Picker, paint_color};
use crate::panels::right::edit_paints;
use crate::theme::MARK;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// Pixels on each side of the one that is picked.
const REACH: i32 = 5;
/// The size of one pixel under the glass.
const CELL: f32 = 11.;
const NAME: f32 = 24.;

pub struct Dropper {
    /// The color picker that asked, which comes back with the color.
    picker: Option<Picker>,
    chosen: Vec<NodeId>,
}

impl Workspace {
    pub fn start_dropper(&mut self, cx: &mut Context<Self>) {
        if self.end_dropper(cx) {
            return;
        }
        self.end_text(cx);
        self.ed.commit_live();
        self.menu = None;
        self.hover = None;
        self.extra.dropper = Some(Dropper { picker: self.picker.take(), chosen: self.ed.selection().to_vec() });
        // The design has its own colors, whatever the canvas is seen as.
        if self.extra.vision != Vision::Full {
            self.draw_as(Vision::Full);
        }
        cx.notify();
    }

    /// Puts the glass away and returns whether there was one.
    pub fn end_dropper(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(open) = self.extra.dropper.take() else { return false };
        // The picker belongs to the layers it was opened for.
        self.picker = open.picker.filter(|_| open.chosen == self.ed.selection());
        if self.extra.vision != Vision::Full {
            self.draw_as(self.extra.vision);
        }
        cx.notify();
        true
    }

    /// Escape and a second press of the key end it. Moving the view leaves it open.
    pub fn dropper_first(&mut self, cmd: Cmd, cx: &mut Context<Self>) -> bool {
        if matches!(cmd, Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomFit | Cmd::ZoomActual | Cmd::ZoomSelection) {
            return false;
        }
        self.extra.dropper.is_some() && self.end_dropper(cx) && matches!(cmd, Cmd::Escape | Cmd::Extra(ExtraCmd::PickColor))
    }

    /// Whether a press on the canvas belongs to the glass.
    pub fn dropper_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.extra.dropper.is_none() || self.space || e.button != MouseButton::Left {
            return false;
        }
        window.focus(&self.focus, cx);
        // A part of the canvas that is still being drawn has no color yet.
        let Some(color) = self.tiles.color_at(e.position, 0, 0) else { return true };
        self.end_dropper(cx);
        if self.picker.is_some() {
            self.pick_color(color, cx);
            self.ed.commit_live();
        } else if self.ed.editable_selection().is_empty() {
            let hex = format!("#{}", color.to_hex());
            cx.write_to_clipboard(ClipboardItem::new_string(hex.clone()));
            self.hint(format!("{hex} is copied"), cx);
        } else {
            self.fill_with(color, cx);
        }
        true
    }

    /// Draws the glass beside the mouse and returns whether it is open.
    pub fn paint_dropper(&self, mouse: Point<Pixels>, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.extra.dropper.is_none() {
            return false;
        }
        let side = px((2 * REACH + 1) as f32 * CELL);
        let (gap, name) = (px(18.), px(NAME));
        let flip = |at: Pixels, need: Pixels, end: Pixels| if at + gap + need > end { at - gap - need } else { at + gap };
        let origin = point(flip(mouse.x, side, area.right()), flip(mouse.y, side + name, area.bottom()));
        let edge = Bounds::new(origin - point(px(3.), px(3.)), size(side + px(6.), side + name + px(6.)));
        window.paint_quad(fill(edge, gpui::black().opacity(0.88)).corner_radii(px(9.)));
        let cell = |right: i32, down: i32| {
            let at = point(px((right + REACH) as f32 * CELL), px((down + REACH) as f32 * CELL));
            Bounds::new(origin + at, size(px(CELL), px(CELL)))
        };
        for down in -REACH..=REACH {
            for right in -REACH..=REACH {
                if let Some(color) = self.tiles.color_at(mouse, right, down) {
                    window.paint_quad(fill(cell(right, down), paint_color(color)));
                }
            }
        }
        let middle = cell(0, 0);
        window.paint_quad(gpui::outline(middle.dilate(px(2.)), white(), gpui::BorderStyle::Solid));
        window.paint_quad(gpui::outline(middle.dilate(px(1.)), MARK, gpui::BorderStyle::Solid));
        if let Some(color) = self.tiles.color_at(mouse, 0, 0) {
            let hex = format!("#{}", color.to_hex());
            let left = (side - shape(&hex, white(), window).width) / 2.;
            label(&hex, origin + point(left, side + px(6.)), white(), None, window, cx);
        }
        true
    }

    pub fn dropper_button(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .child(
                ui::tool("picker-dropper", "eyedropper", false, true, cx)
                    .size(px(28.))
                    .debug_selector(|| "picker-dropper".into())
                    .cmd_tip(Cmd::Extra(ExtraCmd::PickColor))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.finish_field(cx);
                        this.start_dropper(cx);
                    })),
            )
            .into_any_element()
    }

    /// Gives the selected layers this color as their fill.
    pub fn fill_with(&mut self, color: Color, cx: &mut Context<Self>) {
        let ids = self.ed.editable_selection();
        let done = self.ed.edit_nodes(&ids, |n| edit_paints(n, false, |p| *p = vec![Paint::solid(color)]));
        self.check(done, cx);
    }
}
