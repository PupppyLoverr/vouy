//! The panels at both sides of the canvas.
//!
//! Each side is a view of its own. GPUI keeps what it drew until the workspace says that something changed,
//! so moving the pointer or the page redraws the canvas alone.

mod keys;
pub mod left;
pub mod right;

use gpui::{AnyElement, Context, Entity, MouseButton, Pixels, Point, StyleRefinement, Subscription, WeakEntity, Window, div, prelude::*, px};

use vouy_design_core::prefs::{CHAT_WIDTH, CHAT_WIDTHS};

use crate::ui::Step;
use crate::workspace::Workspace;

/// Windows narrower than this show one panel at a time.
pub const NARROW: f32 = 900.;
/// Windows narrower than this shrink the panels.
const TIGHT: f32 = 1000.;
/// What a wide chat leaves of the canvas.
const LEFT_FREE: f32 = 320.;
pub const LEFT: std::ops::RangeInclusive<f32> = 200. ..=420.;
pub const RIGHT: std::ops::RangeInclusive<f32> = 240. ..=420.;

pub struct Side {
    ws: WeakEntity<Workspace>,
    left: bool,
    /// How often this side was built, for tests of the speed.
    pub built: usize,
    _watch: Subscription,
}

impl Side {
    pub fn new(ws: &Entity<Workspace>, left: bool, cx: &mut Context<Self>) -> Self {
        Self { ws: ws.downgrade(), left, built: 0, _watch: cx.observe(ws, |_, _, cx| cx.notify()) }
    }
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.built += 1;
        let left = self.left;
        let body = self.ws.update(cx, |ws, cx| {
            let body = if left { ws.left_panel(window, cx) } else { ws.right_panel(window, cx) };
            div().size_full().relative().occlude().child(body).child(ws.panel_edge(left, cx)).into_any_element()
        });
        div().size_full().children(body.ok())
    }
}

impl Workspace {
    fn window_width(&self) -> f32 {
        f32::from(self.area.size.width)
    }

    /// Whether a panel is on screen. A narrow window has room for one of the two.
    pub fn shows(&self, left: bool) -> bool {
        let hidden = |left: bool| if left { self.prefs.left_hidden } else { self.prefs.right_hidden };
        !self.preview && !self.home && !hidden(left) && (self.window_width() >= NARROW || self.front_left == left || hidden(!left))
    }

    pub fn panel_width(&self, left: bool) -> f32 {
        if left && let Some(width) = self.table_width(self.window_width()) {
            return width;
        }
        if !left && self.ai.beside {
            let wanted = if self.prefs.ai.width > 0. { self.prefs.ai.width } else { CHAT_WIDTH };
            // The canvas keeps some room between the panels.
            let rest = self.window_width() - if self.shows(true) { self.panel_width(true) } else { 0. } - LEFT_FREE;
            return wanted.min(rest).clamp(*CHAT_WIDTHS.start(), *CHAT_WIDTHS.end());
        }
        let (wanted, range) = if left { (self.prefs.left_width, LEFT) } else { (self.prefs.right_width, RIGHT) };
        if self.window_width() < TIGHT { *range.start() } else { wanted.clamp(*range.start(), *range.end()) }
    }

    /// The chat at the side of a window that has no room beside the canvas.
    pub fn chat_covers(&self) -> bool {
        self.window_width() < NARROW && self.chat_beside()
    }

    pub fn show_panel(&mut self, left: bool, on: bool, cx: &mut Context<Self>) {
        if on {
            self.front_left = left;
        }
        let hidden = if left { &mut self.prefs.left_hidden } else { &mut self.prefs.right_hidden };
        if *hidden == on {
            *hidden = !on;
            self.save_prefs(cx);
        }
        cx.notify();
    }

    pub fn toggle_panels(&mut self, cx: &mut Context<Self>) {
        let on = self.prefs.left_hidden && self.prefs.right_hidden;
        (self.prefs.left_hidden, self.prefs.right_hidden) = (!on, !on);
        self.save_prefs(cx);
        cx.notify();
    }

    pub fn side_layer(&self, left: bool) -> Option<AnyElement> {
        let view = if left { &self.left } else { &self.right };
        let place = StyleRefinement::default().absolute().top(px(crate::shell::BAR)).bottom_0().w(px(self.panel_width(left)));
        let place = if left { place.left_0() } else { place.right_0() };
        self.shows(left).then(|| view.clone().cached(place).into_any_element())
    }

    /// A strip at the inner side of a panel that changes its width.
    fn panel_edge(&self, left: bool, cx: &mut Context<Self>) -> AnyElement {
        let strip = div()
            .id(if left { "left-edge" } else { "right-edge" })
            .debug_selector(move || if left { "left-edge" } else { "right-edge" }.into())
            .absolute()
            .top(px(14.))
            .bottom(px(14.))
            .w(px(6.))
            .cursor_col_resize();
        let strip = if left { strip.right(px(-1.)) } else { strip.left(px(-1.)) };
        strip
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let start = this.panel_width(left);
                    this.pull(e.position, move |this, pull, step, cx| this.resize_panel(left, start, pull.from, pull.at, step, cx));
                }),
            )
            .into_any_element()
    }

    fn resize_panel(&mut self, left: bool, start: f32, from: Point<Pixels>, at: Point<Pixels>, step: Step, cx: &mut Context<Self>) {
        let by = f32::from(at.x - from.x);
        if left && self.left_tab == left::LeftTab::Variables {
            self.vars.width = Some(if step == Step::Cancel { start } else { start + by });
            cx.notify();
            return;
        }
        let width = match step {
            Step::Cancel => start,
            _ if left => start + by,
            _ => start - by,
        };
        if left {
            self.prefs.left_width = width.clamp(*LEFT.start(), *LEFT.end());
        } else if self.ai.beside {
            self.prefs.ai.width = width.clamp(*CHAT_WIDTHS.start(), *CHAT_WIDTHS.end());
            if step != Step::Move {
                self.save_ai(cx);
            }
            cx.notify();
            return;
        } else {
            self.prefs.right_width = width.clamp(*RIGHT.start(), *RIGHT.end());
        }
        if step != Step::Move {
            self.save_prefs(cx);
        }
        cx.notify();
    }
}
