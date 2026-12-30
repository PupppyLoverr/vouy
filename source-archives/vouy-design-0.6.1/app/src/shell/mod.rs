//! What floats over the canvas: the header, the tool dock, the bar above the selection, and the start screen.

mod bar;
pub mod dock;
mod header;
pub mod home;
mod sky;
pub mod templates;

use gpui::{AnyElement, Context, Decorations, MouseButton, ResizeEdge, SharedString, Window, div, prelude::*, px};

use crate::commands::Run;
use crate::theme::Theme;
use crate::workspace::Workspace;

/// The height of the header and of the tool dock.
pub const BAR: f32 = 44.;
pub const DOCK: f32 = 44.;
/// The frame beside and under the canvas where no panel is.
pub const EDGE: f32 = 8.;
/// The corners of the canvas in its frame.
const INNER: f32 = 12.;
/// The corners of a window that draws its own frame.
pub const ROUND: f32 = 14.;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::get(cx);
        self.sync_points();
        window.set_window_title(&self.window_title());
        if self.closing {
            window.remove_window();
        }
        // The canvas measures itself too late for the panels of the first frame.
        self.area.size = window.viewport_size();
        self.shelf.blocks.set_scale(window);
        let framed = matches!(window.window_decorations(), Decorations::Client { .. });
        self.fullscreen = window.is_fullscreen();
        self.rounded = framed && !window.is_maximized() && !window.is_fullscreen();

        self.check_crop();
        self.sync_pose();
        self.focus_open(window, cx);
        if self.ai.open || self.ai.beside {
            // Another design may have been opened in this window.
            self.ai_meet();
        }
        let mut layers: Vec<AnyElement> = Vec::new();
        let header = (!self.preview).then(|| self.header(framed, window, cx));
        if self.home {
            layers.push(self.home_screen(window, cx));
            layers.extend(header);
        } else {
            layers.push(div().absolute().inset_0().child(self.stage.clone()).into_any_element());
            layers.extend(self.pins_layer(cx));
            layers.extend(self.rulers(cx));
            layers.extend((!self.preview).then(|| self.frame(cx)));
            layers.extend(header);
            layers.extend(self.side_layer(true));
            let covers = self.chat_covers();
            layers.extend((!covers).then(|| self.side_layer(false)).flatten());
            layers.extend((!self.preview).then(|| self.timeline_layer(window, cx)).flatten());
            layers.extend(self.variant_button(cx));
            layers.extend(self.seeing(|this| if this.plays() { None } else { this.selection_bar(window, cx) }));
            layers.extend(self.crop_bar(cx));
            layers.extend(self.talk_layer(window, cx));
            layers.extend(self.proposal_bar(cx));
            let points = if self.preview { None } else { self.points_bar(cx) };
            layers.push(match points {
                Some(bar) => bar,
                None if self.preview => self.preview_bar(cx),
                None if self.ai.open => self.ai_layer(window, cx),
                None => self.dock(cx),
            });
            layers.extend((self.ai.open && !self.preview).then(|| self.rail(cx)));
            layers.extend(covers.then(|| self.side_layer(false)).flatten());
        }

        div()
            .key_context("Workspace")
            .relative()
            .size_full()
            .bg(t.canvas)
            .when(self.rounded, |d| d.rounded(px(ROUND)).overflow_hidden())
            .text_color(t.text)
            .text_size(px(12.5))
            .font(gpui::Font { fallbacks: Some(crate::assets::emoji_fallbacks()), ..gpui::font("Geist") })
            .on_key_down(cx.listener(Self::root_key))
            .on_action(cx.listener(|this, Run(cmd): &Run, window, cx| this.run(*cmd, window, cx)))
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                if this.proto.listening.take().is_some() {
                    cx.notify();
                }
            }))
            .children(layers)
            .child(self.pull_watch(cx))
            .children(self.menu_layer(window, cx))
            .children(self.seeing(|this| this.picker_layer(window, cx)))
            .children(self.palette_layer(window, cx))
            .children(self.toast_layer(cx))
            .children(self.dialog_layer(window, cx))
            .children(self.rounded.then(resize_edges))
    }
}

impl Workspace {
    /// The frame that header and panels stand on, with the canvas as a rounded opening.
    fn frame(&self, cx: &gpui::App) -> AnyElement {
        let t = Theme::get(cx);
        let hole = self.island();
        let size = self.area.size;
        let (right, bottom) = (f32::from(size.width) - hole.x - hole.w, f32::from(size.height) - hole.y - hole.h);
        // Each corner is the inside of a thick ring, cut to the corner.
        let corner = |east: bool, south: bool| {
            let ring = div().absolute().size(px(6. * INNER)).border(px(INNER)).border_color(t.panel).rounded(px(2. * INNER));
            let ring = if east { ring.right(px(-INNER)) } else { ring.left(px(-INNER)) };
            let ring = if south { ring.bottom(px(-INNER)) } else { ring.top(px(-INNER)) };
            div()
                .absolute()
                .left(px(if east { hole.x + hole.w - INNER } else { hole.x }))
                .top(px(if south { hole.y + hole.h - INNER } else { hole.y }))
                .size(px(INNER))
                .overflow_hidden()
                .child(ring)
        };
        let sides = div()
            .absolute()
            .inset_0()
            .border_color(t.panel)
            .border_t(px(hole.y))
            .border_l(px(hole.x))
            .border_r(px(right))
            .border_b(px(bottom))
            .when(self.rounded, |d| d.rounded(px(ROUND)));
        let line = div().absolute().left(px(hole.x)).top(px(hole.y)).w(px(hole.w)).h(px(hole.h)).rounded(px(INNER)).border_1().border_color(t.ring);
        div()
            .absolute()
            .inset_0()
            .child(sides)
            .children([corner(false, false), corner(true, false), corner(false, true), corner(true, true)])
            .child(line)
            .into_any_element()
    }
}

/// Strips along the window border that resize it, for desktops that leave the frame to the app.
fn resize_edges() -> AnyElement {
    let strip = |edge: ResizeEdge| {
        let id = SharedString::from(format!("edge-{edge:?}"));
        let d = div().id(id).absolute().occlude().on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.start_window_resize(edge);
            cx.stop_propagation();
        });
        let (thin, corner) = (px(4.), px(10.));
        match edge {
            ResizeEdge::Top => d.top_0().left(corner).right(corner).h(thin).cursor_ns_resize(),
            ResizeEdge::Bottom => d.bottom_0().left(corner).right(corner).h(thin).cursor_ns_resize(),
            ResizeEdge::Left => d.left_0().top(corner).bottom(corner).w(thin).cursor_ew_resize(),
            ResizeEdge::Right => d.right_0().top(corner).bottom(corner).w(thin).cursor_ew_resize(),
            ResizeEdge::TopLeft => d.top_0().left_0().size(corner).cursor_nwse_resize(),
            ResizeEdge::BottomRight => d.bottom_0().right_0().size(corner).cursor_nwse_resize(),
            ResizeEdge::TopRight => d.top_0().right_0().size(corner).cursor_nesw_resize(),
            ResizeEdge::BottomLeft => d.bottom_0().left_0().size(corner).cursor_nesw_resize(),
        }
    };
    use ResizeEdge::*;
    div().absolute().inset_0().children([Top, Bottom, Left, Right, TopLeft, TopRight, BottomLeft, BottomRight].map(strip)).into_any_element()
}
