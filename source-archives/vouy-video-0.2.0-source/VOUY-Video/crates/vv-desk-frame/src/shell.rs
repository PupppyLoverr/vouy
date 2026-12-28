//! The window: the one frame of section 3 of `docs/design.md`, with every region in the place the sums give it,
//! and what floats above them.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, AnyView, App, Context, CursorStyle, Decorations, Div, ElementId, FocusHandle, IntoElement, KeyDownEvent, MouseButton,
    Pixels, Render, ResizeEdge, Window, div, prelude::*, px,
};

use crate::commands::{self, Do};
use crate::frame::{self, Rect, Regions};
use crate::state::{Page, app};
use crate::theme::{self, Sizes, T_PAGE, Theme};
use crate::top::Seen;
use crate::ui::{Track, cancel_drag, less_motion, on_control, overlays, pointer_area, region, step_focus, typing};
use crate::window::toggle_cinema;
use crate::{keymap, layout, prefs, registry};

#[cfg(target_os = "macos")]
pub use crate::top::native_menus;

/// A box at a rectangle of the frame.
pub(crate) fn place(at: Rect) -> Div {
    div().absolute().left(px(at.x)).top(px(at.y)).w(px(at.w)).h(px(at.h))
}

/// The same as a region of the window: Tab stays inside it, and a screen reader says its name. `also` is a name its
/// keys are bound to, or nothing.
pub(crate) fn part(at: Rect, id: &'static str, name: &'static str, also: &'static str) -> gpui::Stateful<Div> {
    place(at).id(id).key_context(region(id, also)).role(gpui::Role::Region).aria_label(name)
}

/// Lets what changed fade in (2.9). Sizes change at once; with "Less motion" so does this.
pub(crate) fn fade_in(key: impl Into<ElementId>, el: Div, length: Duration, cx: &App) -> AnyElement {
    let length = theme::fade(length, less_motion(cx));
    if length.is_zero() {
        return el.into_any_element();
    }
    el.with_animation(key, Animation::new(length).with_easing(theme::ease), |el, delta| el.opacity(delta)).into_any_element()
}

pub struct Shell {
    focus: FocusHandle,
    /// The tool that was open last.
    last_tool: Option<gpui::SharedString>,
    /// The page with new, open and recent films, or its stand-in.
    start: AnyView,
    /// What regions gave for the centre of the top bar, the strip and the bottom line.
    pub(crate) centre: Option<AnyView>,
    strip: Option<AnyView>,
    bottom: Option<AnyView>,
    whole_film: Option<(AnyView, AnyView)>,
    /// The views of lists, tools and the right side, each made when it is first shown.
    pub(crate) lists: HashMap<&'static str, AnyView>,
    pub(crate) tools: HashMap<&'static str, AnyView>,
    pub(crate) faces: HashMap<usize, AnyView>,
    /// The tool that is drawn now, by its name, so that no view stands in two places.
    pub(crate) shown_tool: Option<(&'static str, AnyView)>,
    pub(crate) centre_at: Seen,
    pub(crate) right_at: Seen,
    pub(crate) grabbed: bool,
    /// The height of the timeline when its upper edge was caught.
    caught: Option<f32>,
    /// The window title that the system was told last.
    named: String,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        cx.observe_in(&app(cx), window, |s: &mut Self, state, window, cx| {
            let tool = &state.read(cx).frame.tool;
            if s.last_tool != *tool {
                s.last_tool = tool.clone();
                // A list that was used before the tool was opened keeps no key that belongs to the tool now.
                if tool.is_some() && window.context_stack().iter().any(|c| c.contains(crate::hand::place::LEFT)) {
                    window.focus(&s.focus, cx);
                }
            }
            cx.notify();
        })
        .detach();
        cx.observe_global::<registry::Said>(|_, cx| cx.notify()).detach();
        cx.observe_window_appearance(window, |_, _, cx| Theme::apply(prefs::get(cx).appearance, cx)).detach();
        cx.observe_window_bounds(window, |_, window, cx| {
            let (b, full) = match window.window_bounds() {
                gpui::WindowBounds::Windowed(b) => (b, false),
                gpui::WindowBounds::Maximized(b) | gpui::WindowBounds::Fullscreen(b) => (b, true),
            };
            let f = |p: Pixels| f32::from(p);
            let at = (f(b.origin.x), f(b.origin.y), f(b.size.width), f(b.size.height), full);
            if prefs::get(cx).window != Some(at) {
                prefs::set(cx, |p| p.window = Some(at));
            }
            let size = window.viewport_size();
            Sizes::apply(prefs::get(cx).size, size.width, size.height, cx);
        })
        .detach();
        // The keys of the frame that no table has yet come back when the keys are bound anew.
        cx.observe_global::<keymap::Keymap>(|_, cx| frame::bind_keys(cx)).detach();
        frame::bind_keys(cx);
        let size = window.viewport_size();
        Sizes::apply(prefs::get(cx).size, size.width, size.height, cx);
        // Keys must reach the app even when the thing that had the keyboard is gone.
        cx.on_focus_lost(window, |s: &mut Self, window, cx| window.focus(&crate::ui::top_focus(cx).unwrap_or_else(|| s.focus.clone()), cx)).detach();
        window.focus(&focus, cx);
        Self {
            focus,
            last_tool: app(cx).read(cx).frame.tool.clone(),
            start: registry::start_page(window, cx),
            centre: registry::top_centre(cx).map(|make| make(window, cx)),
            strip: registry::strip(cx).map(|make| make(window, cx)),
            bottom: registry::bottom_line(cx).map(|make| make(window, cx)),
            whole_film: registry::whole_film(cx).map(|w| ((w.view)(window, cx), (w.column)(window, cx))),
            lists: HashMap::new(),
            tools: HashMap::new(),
            faces: HashMap::new(),
            shown_tool: None,
            centre_at: Seen::default(),
            right_at: Seen::default(),
            grabbed: false,
            caught: None,
            named: String::new(),
        }
    }

    /// Esc leaves what is open or in hand, innermost first (3.13). It never leaves a tool.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if on_control(window) || typing(window) {
            return window.focus(&self.focus, cx);
        }
        if cancel_drag(window, cx) {
            return;
        }
        let state = app(cx);
        if state.read(cx).cinema {
            return toggle_cinema(window, cx);
        }
        if crate::asks::control::close_talk(cx) {
            return;
        }
        state.update(cx, |s, cx| {
            if !s.clear_selection(cx) && s.tool != Default::default() {
                s.set_tool(Default::default(), cx);
            }
        });
    }

    /// The upper edge of the timeline: a drag changes its height, a double click switches between the two resting
    /// heights (3.2).
    fn timeline_edge(&self, r: &Regions, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (now, rest, most) = (r.timeline.h, r.timeline_rest, r.timeline_most);
        let (least, tall) = (f32::from(Sizes::get(cx).h_timeline_min), f32::from(Sizes::get(cx).h_timeline_tall));
        let me = cx.weak_entity();
        let edge = Rect::new(r.timeline.x, r.timeline.y - 3., r.timeline.w, 6.);
        place(edge).child(pointer_area("timeline-edge", CursorStyle::ResizeUpDown, move |track, _, cx| {
            let set = |height: Option<f32>, cx: &mut App| app(cx).update(cx, |s, cx| s.set_timeline_height(height, cx));
            let caught = |cx: &mut App, height: Option<f32>| me.update(cx, |s, _| std::mem::replace(&mut s.caught, height)).ok().flatten();
            match track {
                Track::Down(p) if p.clicks == 2 => set(if now == rest { Some(tall) } else { None }, cx),
                Track::Down(_) => _ = caught(cx, Some(now)),
                Track::Move(p) => {
                    let from = me.read_with(cx, |s, _| s.caught).ok().flatten().unwrap_or(now);
                    set(Some((from - f32::from(p.pos.y - p.start.y)).clamp(least, most.max(least))), cx);
                }
                Track::Up(_) => _ = caught(cx, None),
                Track::Cancel => {
                    if let Some(from) = caught(cx, None) {
                        set(Some(from), cx);
                    }
                }
            }
        }))
    }

    fn bottom_line(&self, r: &Regions, cx: &App) -> AnyElement {
        let t = Theme::get(cx);
        part(r.bottom, "bottom", "The bottom line", "").bg(t.bg).border_t_1().border_color(t.line).children(self.bottom.clone()).into_any_element()
    }

    /// Everything under the top bar while a film is open.
    fn editor(&mut self, r: &Regions, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = *Theme::get(cx);
        let f = app(cx).read(cx).frame.clone();
        let mut out: Vec<AnyElement> = vec![];
        self.shown_tool = None;

        if let Some((view, column)) = self.whole_film.clone().filter(|_| f.whole_film) {
            let (wide, margin) = (Sizes::get(cx).w_column, Sizes::get(cx).margin);
            let body = div().size_full().flex().pr(margin).child(div().flex_1().min_w_0().child(view)).child(div().flex_none().w(wide).child(column));
            out.push(part(r.between(), "whole-film", "The whole film", "").child(fade_in("whole-film", body, T_PAGE, cx)).into_any_element());
            out.push(self.bottom_line(r, cx));
            return out;
        }

        // The picture and its time row. The view of 0.1.0 draws both.
        let picture = Rect::new(r.picture_box.x, r.picture_box.y, r.picture_box.w, r.time_row.bottom() - r.picture_box.y);
        out.push(part(picture, "picture", "The picture", "").children(registry::view("monitor", window, cx)).into_any_element());
        // The whole talk with the built-in AI, over the picture and never over the timeline.
        out.extend(crate::asks::control::over_picture(cx).map(|talk| place(picture).child(talk).into_any_element()));
        out.push(part(r.strip, "strip", "The strip of the whole film", "").bg(t.bg).children(self.strip.clone()).into_any_element());

        // The timeline, or the tool that has taken its place. The tool is drawn first: the sides ask what it shows.
        let tool = f.tool.as_ref().and_then(|id| self.tool(id, r.timeline, window, cx));
        out.push(match tool {
            Some(tool) => tool,
            None => part(r.timeline, "timeline", "The timeline", "").bg(t.bg).children(registry::view("timeline", window, cx)).into_any_element(),
        });
        if !r.tall {
            out.push(self.timeline_edge(r, cx).into_any_element());
        }

        match (r.left, r.open_left) {
            (Some(at), _) => out.push(self.left_side(at, window, cx)),
            (None, Some(at)) => out.push(self.closed_side(true, at, cx)),
            _ => {}
        }
        match (r.right, r.open_right) {
            (Some(at), _) => out.push(self.right_side(at, window, cx)),
            (None, Some(at)) => out.push(self.closed_side(false, at, cx)),
            _ => {}
        }
        out.push(self.bottom_line(r, cx));
        out
    }
}

/// Edges that resize a window without a frame of the system.
fn resize_edges(window: &Window) -> Option<impl IntoElement> {
    let Decorations::Client { tiling } = window.window_decorations() else { return None };
    if window.is_maximized() || window.is_fullscreen() || tiling.is_tiled() {
        return None;
    }
    let edge = |id: &'static str, e: ResizeEdge, cursor: CursorStyle| {
        let (long, thin) = (px(10.), px(4.));
        let d = div().id(id).absolute().occlude().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, _| window.start_window_resize(e));
        match e {
            ResizeEdge::Top => d.top_0().left(long).right(long).h(thin),
            ResizeEdge::Bottom => d.bottom_0().left(long).right(long).h(thin),
            ResizeEdge::Left => d.left_0().top(long).bottom(long).w(thin),
            ResizeEdge::Right => d.right_0().top(long).bottom(long).w(thin),
            ResizeEdge::TopLeft => d.top_0().left_0().size(long),
            ResizeEdge::TopRight => d.top_0().right_0().size(long),
            ResizeEdge::BottomLeft => d.bottom_0().left_0().size(long),
            ResizeEdge::BottomRight => d.bottom_0().right_0().size(long),
        }
    };
    Some(
        div()
            .absolute()
            .inset_0()
            .child(edge("e-top", ResizeEdge::Top, CursorStyle::ResizeUpDown))
            .child(edge("e-bottom", ResizeEdge::Bottom, CursorStyle::ResizeUpDown))
            .child(edge("e-left", ResizeEdge::Left, CursorStyle::ResizeLeftRight))
            .child(edge("e-right", ResizeEdge::Right, CursorStyle::ResizeLeftRight))
            .child(edge("e-tl", ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight))
            .child(edge("e-br", ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight))
            .child(edge("e-tr", ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft))
            .child(edge("e-bl", ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft)),
    )
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A command may give the keyboard away before the window has drawn who had it. Then no loss is told, and no key would work.
        if window.focused(cx).is_none() {
            let to = crate::ui::top_focus(cx).unwrap_or_else(|| self.focus.clone());
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_none() {
                    window.focus(&to, cx);
                }
            });
        }
        let t = *Theme::get(cx);
        let state = app(cx);
        let s = state.read(cx);
        let (page, cinema, shape) = (s.page, s.cinema, s.shape());
        let title = if page == Page::Editor { format!("{} - V-O-U-Y VIDEO", s.project.name) } else { "V-O-U-Y VIDEO".into() };
        window.set_window_edited(s.dirty && page == Page::Editor);
        let size = window.viewport_size();
        let choice = prefs::get(cx).size;
        let r = frame::regions(size.width.into(), size.height.into(), shape, &s.frame.state(choice));
        if self.named != title {
            window.set_window_title(&title);
            self.named = title;
        }
        // The set of sizes follows the window and the setting "Size". Regions read where they stand.
        if Sizes::get(cx).small != r.small || layout::now(cx) != r {
            cx.defer(move |cx| {
                Sizes::apply(choice, size.width, size.height, cx);
                if layout::publish(r, cx) {
                    cx.refresh_windows();
                }
            });
        }
        let settings = crate::asks::settings::view(cx).filter(|_| !cinema);
        let context = if settings.is_some() { "App Settings" } else { "App" };
        let body: Vec<AnyElement> = match page {
            _ if settings.is_some() => vec![part(r.between(), "settings", "Settings", "").children(settings).into_any_element(), self.bottom_line(&r, cx)],
            Page::Start => {
                let start = div().size_full().child(self.start.clone());
                vec![part(r.between(), "start", "The start page", "").child(fade_in("start", start, T_PAGE, cx)).into_any_element(), self.bottom_line(&r, cx)]
            }
            Page::Editor if cinema => vec![div().absolute().inset_0().bg(t.black).children(registry::view("monitor", window, cx)).into_any_element()],
            Page::Editor => self.editor(&r, window, cx),
        };
        let top = (!cinema).then(|| self.top_bar(&r, window, cx));
        let body_type = Sizes::get(cx).body;
        div()
            .key_context(context)
            .track_focus(&self.focus)
            .on_action(|a: &Do, window, cx| commands::run(a.0, window, cx))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, window, cx| {
                let m = e.keystroke.modifiers;
                match e.keystroke.key.as_str() {
                    "escape" => s.escape(window, cx),
                    // A key and not a command, so that a region can use it for itself first.
                    "tab" if !m.control && !m.alt && !m.platform => {
                        cx.stop_propagation();
                        window.prevent_default();
                        step_focus(m.shift, window, cx);
                    }
                    // The main button of the first minute (8.1), while nothing that can be pressed has the keyboard.
                    "enter" if m.number_of_modifiers() == 0 && !e.is_held && !typing(window) && !on_control(window) => {
                        let app = app(cx);
                        let now = app.read(cx);
                        if now.page == Page::Editor && now.frame.tool.is_none() && now.waits_for_first() {
                            cx.stop_propagation();
                            app.update(cx, |s, cx| s.place_first(cx));
                        }
                    }
                    _ => {}
                }
            }))
            .relative()
            .size_full()
            .bg(t.stage)
            .font_family(theme::SANS)
            .text_size(body_type.size)
            .line_height(body_type.line)
            .text_color(t.text)
            .children(crate::ui::ids::frame())
            .children(body)
            .children(top)
            .children(resize_edges(window))
            .child(overlays(cx))
    }
}
