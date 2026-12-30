//! The canvas: mouse and wheel input, the gestures they drive and the marks drawn over the artwork.
//! It fills the window, and everything else floats above it.

mod box_marks;
pub mod comments;
mod crop;
pub mod fine;
mod fx_marks;
mod input;
pub mod links;
mod marks;
pub mod points;
pub mod present;
pub mod rulers;
mod text_layer;
pub mod tiles;
mod variants;
mod view;

pub use box_marks::BoxHandle;
pub use crop::{Cropping, Shade};
pub use fx_marks::*;
pub use marks::*;
pub use view::Flight;

use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, ContentMask, Context, CursorStyle, DispatchPhase, ElementInputHandler, Entity, ExternalPaths, Hitbox, HitboxBehavior, Hsla,
    KeyDownEvent, KeyUpEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PinchEvent, Pixels, Point, ScrollEvent,
    TextAlign, TextRun, WeakEntity, Window, canvas, div, fill, font, outline, point, prelude::*, px, size,
};
use vouy_design_core::EditResult;
use vouy_design_core::canvas::handles::{self, Grab, Handle};
use vouy_design_core::canvas::{Axis, Drag, DragKind, Draw, Feedback, Freehand, HitIndex, Mods, Pen, Shape};
use vouy_design_core::doc::{Node, NodeId, NodeKind, Rect, Vec2};

use crate::commands::Tool;
use crate::overlays::menus::Menu;
use crate::panels::left::assets::Carried;
use crate::theme::{COMPONENT, GUIDE, MARK, Theme};
use crate::ui;
use crate::workspace::Workspace;

pub enum Gesture {
    Pan(Point<Pixels>),
    Move {
        drag: Box<Drag>,
        start: Point<Pixels>,
        moved: bool,
        pick: Option<NodeId>,
        copy: Option<Copying>,
    },
    Marquee {
        from: Vec2,
        to: Vec2,
        keep: Vec<NodeId>,
    },
    Draw(Box<Draw>),
    /// Drags out the box of a new text.
    Write(Box<Draw>),
    Pen,
    Freehand,
    Text,
    Fine(fine::Fine),
    /// Pulls a prototype arrow.
    Link(Box<links::Pulled>),
    /// A press on the prototype that is presented.
    Show(Point<Pixels>),
    /// A handle of a glass or a blur.
    Fx(FxDrag),
    /// A handle of a repeat grid or an end of an arrow.
    Extra(crate::extra::ExtraDrag),
    /// The picture or an edge in crop mode.
    Crop,
}

/// A drag with Alt moves a copy. It is made when the pointer really moves.
#[derive(Clone, Copy)]
pub enum Copying {
    /// Where the press was.
    Asked(Vec2),
    /// The number of undo steps before the copy.
    Made(usize),
}

pub const HANDLE: f32 = 7.;
const LABEL: f32 = 11.;
const SLACK: f32 = 3.;
const WHEEL_LINE: f32 = 40.;

/// The canvas as a view of its own, so that it can be drawn again without the panels.
pub struct Stage {
    ws: WeakEntity<Workspace>,
}

impl Stage {
    pub fn new(ws: &Entity<Workspace>) -> Self {
        Self { ws: ws.downgrade() }
    }
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.ws.update(cx, |ws, cx| ws.canvas(cx)).ok())
    }
}

impl Workspace {
    /// Draws the canvas and what floats over it again, but leaves the panels as they are.
    /// For changes that no panel shows: the view, the pointer, a drag that is not finished.
    pub fn redraw_canvas(&self, cx: &mut Context<Self>) {
        self.stage.update(cx, |_, cx| cx.notify());
    }

    /// The layer list marks the layer under the pointer, so it is drawn again too.
    pub fn hover_changed(&self, cx: &mut Context<Self>) {
        self.redraw_canvas(cx);
        self.left.update(cx, |_, cx| cx.notify());
    }

    fn canvas(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let paint = {
            let measured = entity.clone();
            canvas(
                move |bounds, window, cx| {
                    measured.update(cx, |this, cx| {
                        this.area = bounds;
                        if std::mem::take(&mut this.fit_pending) {
                            this.fit(this.ed.page_bounds());
                            let view = cx.entity();
                            // The header and the panels were laid out before the size was known.
                            window.on_next_frame(move |_, cx| view.update(cx, |_, cx| cx.notify()));
                        }
                        if !this.preview && this.fly_on() {
                            window.request_animation_frame();
                        }
                    });
                    window.insert_hitbox(bounds, HitboxBehavior::Normal)
                },
                move |bounds, hitbox, window, cx| {
                    entity.update(cx, |this, cx| {
                        if this.plays() {
                            if this.clock() { window.request_animation_frame() } else { cx.notify() }
                        }
                        this.seeing(|this| this.paint(bounds, &hitbox, window, cx));
                    });
                    window.on_mouse_event({
                        let entity = entity.clone();
                        move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                entity.update(cx, |this, cx| {
                                    if this.gesture.is_none() {
                                    } else if e.pressed_button.is_none() {
                                        this.mouse_up(cx);
                                    } else {
                                        this.mouse_move(e.position, e.modifiers, cx);
                                    }
                                });
                            }
                        }
                    });
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            entity.update(cx, |this, cx| {
                                if e.button == this.held {
                                    this.mouse_up(cx);
                                }
                            });
                        }
                    });
                },
            )
            .size_full()
        };
        let empty = self.ed.page_node().children.is_empty() && self.gesture.is_none() && self.pen.is_none() && self.text.is_none() && !self.preview;
        div()
            .id("canvas")
            .relative()
            .size_full()
            .overflow_hidden()
            .key_context(match (&self.text, &self.precise.points) {
                (Some(_), _) => "CanvasText",
                (_, Some(_)) => "Canvas Points",
                _ => "Canvas",
            })
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_down))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.seeing(|this| this.hovered(e.position, e.modifiers, cx))))
            .on_modifiers_changed(cx.listener(|this, e: &gpui::ModifiersChangedEvent, _, cx| this.alt_changed(e.modifiers.alt, cx)))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| this.wheel(e, cx)))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.pinch(e, cx)))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(|this, e: &KeyUpEvent, _, cx| {
                if e.keystroke.key == "space" {
                    this.space = false;
                    this.space_up(cx);
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, window, cx| {
                let at = this.to_page(window.mouse_position());
                this.take_files(dropped.paths().to_vec(), Some(at), window, cx);
            }))
            .on_drag_move(cx.listener(|this, e: &gpui::DragMoveEvent<Carried>, _, cx| {
                let carried = e.drag(cx).clone();
                this.carried_over(&carried, e.event.position, cx);
            }))
            .on_drop(cx.listener(|this, carried: &Carried, window, cx| this.drop_component(carried, window.mouse_position(), cx)))
            .child(paint)
            .children(self.original_layer(cx))
            .children(empty.then(|| self.empty_hint()))
            .into_any_element()
    }

    fn empty_hint(&self) -> AnyElement {
        let on_light = luminance(self.page_color()) > 0.5;
        let ink = if on_light { gpui::hsla(0., 0., 0., 0.5) } else { gpui::hsla(0., 0., 1., 0.5) };
        let row = |cmd: crate::commands::Cmd| {
            let key =
                div().min_w(px(20.)).h(px(20.)).px(px(5.)).flex().items_center().justify_center().rounded(px(6.)).border_1().border_color(ink.opacity(0.35));
            div().flex().items_center().gap(px(6.)).child(key.child(cmd.hint().unwrap_or_default())).child(cmd.label())
        };
        let find = crate::commands::Cmd::Palette.hint().unwrap_or_default();
        use crate::commands::Cmd::Pick;
        let free = self.free();
        div()
            .absolute()
            .left(px(free.x))
            .top(px(free.y))
            .w(px(free.w))
            .h(px(free.h))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .text_center()
            .text_color(ink)
            .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::MEDIUM).child("This page is empty"))
            .child(div().text_size(px(12.5)).child(format!("Pick a tool and drag, or drop a picture here. {find} finds everything.")))
            .child(
                div()
                    .mt(px(10.))
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_x(px(14.))
                    .text_size(px(11.5))
                    .children([Pick(Tool::Draw(Shape::Frame)), Pick(Tool::Draw(Shape::Rectangle)), Pick(Tool::Pen), Pick(Tool::Text)].map(row)),
            )
            .into_any_element()
    }

    pub fn page_color(&self) -> vouy_design_core::doc::Color {
        match self.ed.page_node().kind {
            NodeKind::Page { background } => background,
            _ => vouy_design_core::doc::Color::WHITE,
        }
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let mouse = window.mouse_position();
        self.cursor_now = self.cursor(mouse);
        window.set_cursor_style(self.cursor_now, hitbox);
        let page = self.ed.page();
        if self.preview {
            window.with_content_mask(Some(ContentMask { bounds }), |window| self.paint_show(bounds, window, cx));
            return;
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.rest.drawn();
            self.tiles.follow_edits(&self.ed);
            self.tiles.round = if self.rounded { px(crate::shell::ROUND) } else { px(0.) };
            // Parts whose tiles are still to come show the page, not what is behind the canvas.
            let base = crate::overlays::picker::paint_color(self.page_color());
            window.paint_quad(fill(bounds, base).corner_radii(self.tiles.round));
            if self.tiles.paint(&self.ed.doc, page, &self.view, self.ed.rev(), bounds, window) {
                window.request_animation_frame();
            }
            if self.plays() {
                return;
            }
            if self.ed.page_node().children.is_empty() {
                self.paint_dots(window);
            }
            self.paint_crop(window);
            self.paint_layout_grids(window);
            self.paint_sets(window);
            self.paint_way(window);
            self.paint_marks(window, cx);
            self.paint_fine(window, cx);
            self.paint_links(window, cx);
            self.paint_landing(window, cx);
            self.paint_hands(window, cx);
            if hitbox.is_hovered(window) && !self.paint_dropper(mouse, bounds, window, cx) {
                self.paint_turn(mouse, window, cx);
            }
        });
        if self.text.is_some() {
            window.handle_input(&self.focus, ElementInputHandler::new(bounds, cx.entity()), cx);
        }
    }
}

pub fn luminance(c: vouy_design_core::doc::Color) -> f32 {
    c.r * 0.299 + c.g * 0.587 + c.b * 0.114
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short() {
        assert_eq!(number(12.), "12");
        assert_eq!(number(12.5), "12.5");
        assert_eq!(number(-0.001), "0");
        assert_eq!(number(0.126), "0.13");
    }
}
