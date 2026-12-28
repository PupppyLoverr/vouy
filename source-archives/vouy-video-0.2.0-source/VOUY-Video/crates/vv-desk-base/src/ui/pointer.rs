//! Following the pointer from a press to its release, also when it leaves the element. Every drag in the app that is
//! not a drag and drop goes through here, so Escape gives up any of them.

use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, ElementId, Global, HitboxBehavior, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, RenderOnce, Styled, Window, canvas,
};

type Cancel = Rc<dyn Fn(&mut Window, &mut App)>;

/// The drag under way, if any.
#[derive(Default)]
struct ActiveDrag(Option<Cancel>);

impl Global for ActiveDrag {}

pub(super) fn init(cx: &mut App) {
    cx.set_global(ActiveDrag::default());
    cx.intercept_keystrokes(|event, window, cx| {
        if event.keystroke.key == "escape" && cancel_drag(window, cx) {
            cx.stop_propagation();
        }
    })
    .detach();
}

/// Tells the app how to give up the drag that starts now. Call [`end_drag`] when it is over.
pub fn begin_drag(cancel: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) {
    cx.global_mut::<ActiveDrag>().0 = Some(Rc::new(cancel));
}

pub fn end_drag(cx: &mut App) {
    cx.global_mut::<ActiveDrag>().0 = None;
}

/// True while the pointer drags a value or a clip.
pub fn dragging(cx: &App) -> bool {
    cx.global::<ActiveDrag>().0.is_some()
}

/// Gives up the drag under way. False when there is none.
pub fn cancel_drag(window: &mut Window, cx: &mut App) -> bool {
    // Something from a list hangs on the pointer. The place it is over sees by itself that it is gone.
    let Some(cancel) = cx.global_mut::<ActiveDrag>().0.take() else { return cx.stop_active_drag(window) };
    cancel(window, cx);
    true
}

#[derive(Clone, Copy, Debug)]
pub struct PointerAt {
    pub pos: Point<Pixels>,
    /// Where the button went down.
    pub start: Point<Pixels>,
    /// The way since the last event.
    pub step: Point<Pixels>,
    pub bounds: Bounds<Pixels>,
    pub modifiers: Modifiers,
    pub clicks: usize,
}

impl PointerAt {
    /// The position inside the element, from 0 to 1 in each direction.
    pub fn unit(&self) -> (f32, f32) {
        let x = (self.pos.x - self.bounds.left()) / self.bounds.size.width.max(gpui::px(1.));
        let y = (self.pos.y - self.bounds.top()) / self.bounds.size.height.max(gpui::px(1.));
        (x.clamp(0., 1.), y.clamp(0., 1.))
    }

    /// True once the pointer went far enough to mean a drag rather than a click.
    pub fn moved(&self) -> bool {
        (self.pos - self.start).magnitude() > 3.
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Track {
    Down(PointerAt),
    Move(PointerAt),
    Up(PointerAt),
    Cancel,
}

type Handler = Rc<dyn Fn(Track, &mut Window, &mut App)>;

struct Held {
    start: Point<Pixels>,
    last: Point<Pixels>,
    clicks: usize,
}

#[derive(IntoElement)]
pub struct PointerArea {
    id: ElementId,
    cursor: CursorStyle,
    grow: Pixels,
    handler: Handler,
}

/// A clear layer that fills its `relative` parent and follows the pointer.
pub fn pointer_area(id: impl Into<ElementId>, cursor: CursorStyle, handler: impl Fn(Track, &mut Window, &mut App) + 'static) -> PointerArea {
    PointerArea { id: id.into(), cursor, grow: gpui::px(0.), handler: Rc::new(handler) }
}

impl PointerArea {
    /// Lets thin things be caught this far outside their edges.
    pub fn grow(mut self, by: Pixels) -> Self {
        self.grow = by;
        self
    }
}

impl RenderOnce for PointerArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held = window.use_keyed_state(self.id, cx, |_, _| None::<Held>);
        let (cursor, handler, grow) = (self.cursor, self.handler, self.grow);
        canvas(
            move |bounds, window, _| window.insert_hitbox(bounds.dilate(grow), HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                if held.read(cx).is_some() {
                    window.set_window_cursor_style(cursor);
                } else {
                    window.set_cursor_style(cursor, &hitbox);
                }
                let at = move |pos, start, step, modifiers, clicks| PointerAt { pos, start, step, bounds, modifiers, clicks };
                window.on_mouse_event({
                    let (held, handler) = (held.clone(), handler.clone());
                    move |e: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || e.button != MouseButton::Left || !hitbox.is_hovered(window) {
                            return;
                        }
                        held.update(cx, |h, _| *h = Some(Held { start: e.position, last: e.position, clicks: e.click_count }));
                        let (held, stop) = (held.clone(), handler.clone());
                        begin_drag(
                            move |window, cx| {
                                held.update(cx, |h, _| *h = None);
                                stop(Track::Cancel, window, cx);
                                window.refresh();
                            },
                            cx,
                        );
                        handler(Track::Down(at(e.position, e.position, Point::default(), e.modifiers, e.click_count)), window, cx);
                        window.refresh();
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event({
                    let (held, handler) = (held.clone(), handler.clone());
                    move |e: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || held.read(cx).is_none() {
                            return;
                        }
                        let found = held.update(cx, |h, _| {
                            let h = h.as_mut()?;
                            let step = e.position - h.last;
                            h.last = e.position;
                            Some((h.start, step, h.clicks))
                        });
                        if let Some((start, step, clicks)) = found {
                            handler(Track::Move(at(e.position, start, step, e.modifiers, clicks)), window, cx);
                            cx.stop_propagation();
                        }
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || e.button != MouseButton::Left {
                        return;
                    }
                    if let Some(h) = held.update(cx, |h, _| h.take()) {
                        end_drag(cx);
                        handler(Track::Up(at(e.position, h.start, e.position - h.last, e.modifiers, h.clicks)), window, cx);
                        window.refresh();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
