//! Scrolling with a soft wheel and a bar that lies over the content (4.15).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, CursorStyle, ElementId, Hsla, IntoElement, ParentElement, Pixels, RenderOnce, ScrollDelta, ScrollEvent, ScrollHandle, Window, canvas, div,
    fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

use super::{Track, pointer_area};
use crate::theme::Theme;

/// How long the bar stays after the list stopped.
const BAR_STAYS: Duration = Duration::from_millis(900);
/// How much of the content fades at an edge it goes on under.
const FADE: f32 = 16.;

const LINE_PX: f32 = 46.;
const TAU: f32 = 0.040;
const LONGEST: Duration = Duration::from_millis(320);

#[derive(Default)]
struct Glide {
    on: Cell<bool>,
    turn: Cell<u64>,
    to: Cell<(f32, f32)>,
}

/// A place in something that scrolls. Keep it in the view that shows the content.
#[derive(Clone, Default)]
pub struct Scroller {
    pub handle: ScrollHandle,
    glide: Rc<Glide>,
}

impl Scroller {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn for_handle(handle: ScrollHandle) -> Self {
        Self { handle, glide: Rc::default() }
    }

    /// Handles a wheel or trackpad event. Wheel steps glide; a trackpad moves the content directly. A list that stands
    /// at its end lets the event go on to whatever holds it.
    pub fn on_scroll(&self, ev: &ScrollEvent, window: &mut Window, cx: &mut App) {
        let max = self.handle.max_offset();
        let max = (f32::from(max.x).max(0.), f32::from(max.y).max(0.));
        let lines = match ev.delta {
            ScrollDelta::Lines(lines) => lines,
            ScrollDelta::Pixels(by) => {
                // The box has moved by it already, past its end too.
                self.glide.on.set(false);
                let now = self.handle.offset();
                let by = (f32::from(by.x), f32::from(by.y));
                if wheel_to((f32::from(now.x) - by.0, f32::from(now.y) - by.1), by, max).is_some() {
                    cx.stop_propagation();
                }
                return;
            }
        };
        let (dx, dy) = if lines.x == 0. && ev.modifiers.shift { (lines.y * LINE_PX, 0.) } else { (lines.x * LINE_PX, lines.y * LINE_PX) };
        if dx == 0. && dy == 0. {
            return;
        }
        let (now, gliding) = (self.handle.offset(), self.glide.on.get());
        let base = if gliding { self.glide.to.get() } else { (now.x.into(), now.y.into()) };
        let to = match wheel_to(base, (dx, dy), max) {
            Some(to) => to,
            // It is still on its way to the end.
            None if gliding => self.glide.to.get(),
            None => return,
        };
        self.glide.to.set(to);
        cx.stop_propagation();
        if cx.reduce_motion() {
            self.handle.set_offset(point(px(to.0), px(to.1)));
            window.refresh();
            return;
        }
        if self.glide.on.replace(true) {
            return;
        }
        let turn = self.glide.turn.get() + 1;
        self.glide.turn.set(turn);
        self.tick(turn, Instant::now(), Instant::now(), window);
    }

    fn tick(&self, turn: u64, began: Instant, last: Instant, window: &mut Window) {
        let me = self.clone();
        window.on_next_frame(move |window, _| {
            if !me.glide.on.get() || me.glide.turn.get() != turn {
                return;
            }
            let now = Instant::now();
            let a = 1. - (-(now - last).as_secs_f32().clamp(0.004, 0.05) / TAU).exp();
            let (at, to) = (me.handle.offset(), me.glide.to.get());
            let next = (f32::from(at.x) + (to.0 - f32::from(at.x)) * a, f32::from(at.y) + (to.1 - f32::from(at.y)) * a);
            let done = (to.0 - next.0).abs() < 0.45 && (to.1 - next.1).abs() < 0.45 || began.elapsed() > LONGEST;
            let next = if done { to } else { next };
            me.handle.set_offset(point(px(next.0), px(next.1)));
            window.refresh();
            if done {
                me.glide.on.set(false);
            } else {
                me.tick(turn, began, now, window);
            }
        });
    }
}

/// Where a turn of the wheel by `by` takes a list that is scrolled to `base` and can go as far as `max`. `None` when it
/// cannot move that way any more.
pub fn wheel_to(base: (f32, f32), by: (f32, f32), max: (f32, f32)) -> Option<(f32, f32)> {
    let within = |v: f32, max: f32| v.clamp(-max, 0.);
    let from = (within(base.0, max.0), within(base.1, max.1));
    let to = (within(from.0 + by.0, max.0), within(from.1 + by.1, max.1));
    ((to.0 - from.0).abs() > 0.1 || (to.1 - from.1).abs() > 0.1).then_some(to)
}

/// A box that scrolls its children. Its bar shows only while it scrolls or the pointer is over it.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    at: Option<Scroller>,
    across: bool,
    surface: Option<Hsla>,
    children: Vec<AnyElement>,
}

/// Scrolls up and down. Without [`ScrollArea::track`] it keeps its own place while it is shown. Name the surface it
/// lies on with [`ScrollArea::on`], so that content fades where it goes on under an edge.
pub fn scroll_area(id: impl Into<ElementId>) -> ScrollArea {
    ScrollArea { id: id.into(), at: None, across: false, surface: None, children: vec![] }
}

/// Which edges content goes on under: above and below. `offset` is how far the list is scrolled, `max` how far it
/// can be.
pub fn goes_on(offset: f32, max: f32) -> (bool, bool) {
    (offset > 0.5, max - offset > 0.5)
}

impl ScrollArea {
    pub fn track(mut self, at: &Scroller) -> Self {
        self.at = Some(at.clone());
        self
    }

    /// Scrolls sideways as well.
    pub fn both_ways(mut self) -> Self {
        self.across = true;
        self
    }

    /// The surface the list lies on. The last 16 before an edge that content goes on under fade to it.
    pub fn on(mut self, surface: Hsla) -> Self {
        self.surface = Some(surface);
        self
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let own = window.use_keyed_state((self.id.clone(), "at"), cx, |_, _| Scroller::new()).read(cx).clone();
        let at = self.at.unwrap_or(own);
        let wheel = at.clone();
        let across = self.across;
        div()
            .relative()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .id(self.id.clone())
                    .size_full()
                    .flex()
                    .flex_col()
                    .map(|d| if across { d.overflow_scroll() } else { d.overflow_y_scroll() })
                    .track_scroll(&at.handle)
                    .on_scroll(move |ev, window, cx| wheel.on_scroll(ev, window, cx))
                    .children(self.children),
            )
            .when_some(self.surface, |d, surface| {
                let clear = surface.opacity(0.);
                let (above, below) = goes_on(-f32::from(at.handle.offset().y), f32::from(at.handle.max_offset().y));
                let edge = || div().absolute().left_0().right_0().h(px(FADE));
                d.when(above, |d| d.child(edge().top_0().bg(linear_gradient(180., linear_color_stop(surface, 0.), linear_color_stop(clear, 1.)))))
                    .when(below, |d| d.child(edge().bottom_0().bg(linear_gradient(0., linear_color_stop(surface, 0.), linear_color_stop(clear, 1.)))))
            })
            .child(scrollbar((self.id.clone(), "bar"), &at.handle, false))
            .when(across, |d| d.child(scrollbar((self.id, "bar-x"), &at.handle, true)))
    }
}

/// What a bar knows from one frame to the next.
#[derive(Default)]
struct Seen {
    /// The pointer is on the bar, and where on the thumb it was caught.
    hot: bool,
    grab: f32,
    held: bool,
    /// The pointer is over the list.
    over: bool,
    at: f32,
    moved: Option<Instant>,
}

/// The bar for anything with a [`ScrollHandle`]. Put it in the `relative` parent of the scrolling box.
#[derive(IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    handle: ScrollHandle,
    across: bool,
}

pub fn scrollbar(id: impl Into<ElementId>, handle: &ScrollHandle, across: bool) -> Scrollbar {
    Scrollbar { id: id.into(), handle: handle.clone(), across }
}

/// Where the thumb starts and how long it is, for a track of `track` pixels.
pub fn thumb(track: f32, view: f32, max: f32, offset: f32) -> (f32, f32) {
    let length = (track * view / (view + max)).clamp(24f32.min(track), track);
    (if max > 0. { (track - length) * (offset / max).clamp(0., 1.) } else { 0. }, length)
}

impl RenderOnce for Scrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let (handle, across) = (self.handle, self.across);
        let along = move |p: gpui::Point<Pixels>| f32::from(if across { p.x } else { p.y });
        let seen = window.use_keyed_state(self.id.clone(), cx, |_, _| Seen::default());
        // The bar shows while the list moves, and a moment longer.
        let now_at = along(handle.offset());
        let moved = seen.update(cx, |s, _| {
            let moved = (s.at - now_at).abs() > 0.5;
            if moved {
                (s.at, s.moved) = (now_at, Some(Instant::now()));
            }
            moved
        });
        if moved {
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(BAR_STAYS + Duration::from_millis(40)).await;
                    cx.update(|window, _| window.refresh()).ok();
                })
                .detach();
        }
        let (is_hot, is_held, shows) = {
            let s = seen.read(cx);
            (s.hot, s.held, s.hot || s.held || s.over || s.moved.is_some_and(|m| m.elapsed() < BAR_STAYS))
        };
        let (hot, held, over) = (seen.clone(), seen.clone(), seen);
        let draw = handle.clone();
        let bar = div()
            .id(self.id)
            .absolute()
            .map(|d| if across { d.left(px(2.)).right(px(8.)).bottom(px(0.)).h(px(8.)) } else { d.top(px(2.)).bottom(px(2.)).right(px(0.)).w(px(8.)) });
        // A list that fits has no bar, and must not take the pointer either.
        if along(handle.max_offset()) < 1. {
            let after = handle.clone();
            let look = move |_: gpui::Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
                if along(after.max_offset()) >= 1. {
                    window.on_next_frame(|window, _| window.refresh());
                }
            };
            return bar.child(canvas(|_, _, _| {}, look).size_0());
        }
        bar.occlude()
            .on_hover(move |on, _, cx| {
                hot.update(cx, |h, cx| {
                    h.hot = *on;
                    cx.notify();
                })
            })
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        // The pointer coming over the list, or leaving it, shows and hides the bar.
                        let (list, over) = (draw.clone(), over.clone());
                        window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, cx| {
                            let inside = list.bounds().contains(&e.position);
                            if phase == gpui::DispatchPhase::Capture && over.read(cx).over != inside {
                                over.update(cx, |s, _| s.over = inside);
                                window.refresh();
                            }
                        });
                        // The list may have become shorter in this very frame.
                        if along(draw.max_offset()) < 1. {
                            return window.on_next_frame(|window, _| window.refresh());
                        }
                        if !shows {
                            return;
                        }
                        let track = f32::from(if across { b.size.width } else { b.size.height });
                        let view = draw.bounds().size;
                        let view = f32::from(if across { view.width } else { view.height });
                        let (at, len) = thumb(track, view, along(draw.max_offset()), -along(draw.offset()));
                        let (wide, inset) = (4., 2.);
                        let rect = if across {
                            gpui::Bounds::new(point(b.left() + px(at), b.bottom() - px(wide + inset)), size(px(len), px(wide)))
                        } else {
                            gpui::Bounds::new(point(b.right() - px(wide + inset), b.top() + px(at)), size(px(wide), px(len)))
                        };
                        window.paint_quad(fill(rect, if is_hot || is_held { t.dim } else { t.line2 }).corner_radii(px(2.)));
                    },
                )
                .size_full(),
            )
            .child(pointer_area("grab", CursorStyle::Arrow, move |track, window, cx| {
                let length = |p: &super::PointerAt| f32::from(if across { p.bounds.size.width } else { p.bounds.size.height });
                let view = handle.bounds().size;
                let view = f32::from(if across { view.width } else { view.height });
                let max = along(handle.max_offset());
                let (from, step) = match track {
                    Track::Down(p) => {
                        let (at, len) = thumb(length(&p), view, max, -along(handle.offset()));
                        let press = along(p.pos - p.bounds.origin);
                        let grab = if (at..at + len).contains(&press) { press - at } else { len / 2. };
                        held.update(cx, |h, _| (h.grab, h.held) = (grab, true));
                        (p, grab)
                    }
                    Track::Move(p) => (p, held.read(cx).grab),
                    Track::Up(_) | Track::Cancel => {
                        held.update(cx, |h, _| h.held = false);
                        return window.refresh();
                    }
                };
                let (_, len) = thumb(length(&from), view, max, 0.);
                let free = (length(&from) - len).max(1.);
                let to = -((along(from.pos - from.bounds.origin) - step) / free).clamp(0., 1.) * max;
                let now = handle.offset();
                handle.set_offset(if across { point(px(to), now.y) } else { point(now.x, px(to)) });
                window.refresh();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{goes_on, thumb, wheel_to};

    #[test]
    fn a_list_at_its_end_lets_the_wheel_go_on() {
        let max = (0., 300.);
        assert_eq!(wheel_to((0., 0.), (0., -46.), max), Some((0., -46.)));
        assert_eq!(wheel_to((0., -290.), (0., -46.), max), Some((0., -300.)), "the last bit is still its own");
        assert_eq!(wheel_to((0., -300.), (0., -46.), max), None, "at the end the list around it scrolls");
        assert_eq!(wheel_to((0., -320.), (0., -46.), max), None, "also where the box overshot already");
        assert_eq!(wheel_to((0., -300.), (0., 46.), max), Some((0., -254.)), "back up is its own again");
        assert_eq!(wheel_to((0., 0.), (0., 46.), max), None);
        assert_eq!(wheel_to((0., 0.), (0., -46.), (0., 0.)), None, "a list that fits never takes the wheel");
    }

    #[test]
    fn content_fades_only_where_it_goes_on() {
        assert_eq!(goes_on(0., 300.), (false, true), "at the top: more below");
        assert_eq!(goes_on(120., 300.), (true, true));
        assert_eq!(goes_on(300., 300.), (true, false), "at the end: more above");
        assert_eq!(goes_on(0., 0.), (false, false), "a list that fits fades nowhere");
    }

    #[test]
    fn the_thumb_shows_how_much_there_is() {
        assert_eq!(thumb(100., 100., 100., 0.), (0., 50.));
        assert_eq!(thumb(100., 100., 100., 100.), (50., 50.));
        let (at, len) = thumb(200., 100., 100_000., 100_000.);
        assert_eq!((at, len), (176., 24.), "a long list keeps a thumb that can be caught");
        assert_eq!(thumb(10., 100., 1000., 0.).1, 10., "never longer than the track");
    }
}
