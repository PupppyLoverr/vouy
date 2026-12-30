//! Controls with the look of vo.uy, copied from `app/src/ui` and `app/src/studio/ui.rs`, and those a design tool needs on top.

mod area;
mod controls;
mod dial;
pub mod field;
mod fold;
mod popover;
mod pull;
mod slider;

pub use controls::*;
pub use dial::dial;
pub use fold::{flip_more, keep, more, recall, shows_more};
pub use popover::*;
pub use pull::{Pull, Step};
pub use slider::slider;

use gpui::{Div, Hsla, MouseButton, MouseMoveEvent, SharedString, Svg, WindowControlArea, div, prelude::*, px, svg};

use crate::theme::Theme;

/// The gap between a floating surface and the edge of the window or the next surface.
pub const GAP: f32 = 8.;
/// The height of fields and of the controls next to them.
pub const LINE: f32 = 28.;

/// A surface that floats over the canvas.
pub fn card(t: &Theme) -> Div {
    div().rounded(px(14.)).bg(t.menu).border_1().border_color(t.ring).shadow(t.shadow())
}

/// What to do next, on a line above the tools.
pub fn hint(text: impl Into<SharedString>, cx: &gpui::App) -> Div {
    let t = Theme::get(cx);
    card(&t).rounded(px(8.)).px(px(9.)).py(px(4.)).max_w_full().text_size(px(11.5)).text_color(t.muted).child(text.into())
}

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

pub fn mark(width: f32, color: Hsla) -> Svg {
    svg().path("icons/mark.svg").w(px(width)).h(px(width * 42. / 80.)).flex_none().text_color(color)
}

static DRAG_ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lets the empty part of the header move the window.
pub fn window_drag(d: Div) -> Div {
    use std::sync::atomic::Ordering;
    if cfg!(windows) {
        return d.window_control_area(WindowControlArea::Drag);
    }
    let d = d.on_mouse_down(MouseButton::Left, |e, window, _| {
        if e.click_count == 2 {
            window.zoom_window();
        } else if cfg!(target_os = "macos") {
            window.start_window_move();
        } else {
            DRAG_ARMED.store(true, Ordering::Relaxed);
        }
    });
    d.on_mouse_up(MouseButton::Left, |_, _, _| DRAG_ARMED.store(false, Ordering::Relaxed)).on_mouse_move(|e: &MouseMoveEvent, window, _| {
        if e.pressed_button == Some(MouseButton::Left) && DRAG_ARMED.swap(false, Ordering::Relaxed) {
            window.start_window_move();
        }
    })
}

/// Cmd on macOS, Ctrl elsewhere.
pub fn secondary(m: &gpui::Modifiers) -> bool {
    if cfg!(target_os = "macos") { m.platform } else { m.control }
}
