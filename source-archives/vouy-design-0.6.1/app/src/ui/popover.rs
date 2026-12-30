use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Anchor, Animation, AnimationExt, AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, Div, ElementId, FocusHandle, Hsla, KeyDownEvent, MouseButton,
    Pixels, Point, Role, ScrollHandle, SharedString, Size, Stateful, Window, WindowId, canvas, div, point, prelude::*, px,
};

use crate::commands::Cmd;
use crate::theme::Theme;

/// Lets the keyboard reach a row of a menu.
pub fn reachable(row: Stateful<Div>, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    seen(row.tab_index(0).focus_visible(|s| s.bg(t.hover).text_color(t.text)))
}

/// A grey that stands out from both themes.
const FOCUS: Hsla = Hsla { h: 0., s: 0., l: 0.5, a: 1. };

/// Shows which control has the keyboard.
pub fn ring() -> BoxShadow {
    BoxShadow::new(px(0.), px(0.), FOCUS).spread_radius(px(2.)).inset()
}

/// Lets Tab reach a control, with a ring around it. A click leaves the keyboard where it is, so the keys of the canvas go on working.
pub fn stop(control: Stateful<Div>) -> Stateful<Div> {
    seen(control.tab_index(0).focus_visible(|s| s.shadow(vec![ring()]))).on_any_mouse_down(|_, window, _| window.prevent_default())
}

thread_local! {
    /// Where the control is that got a key last.
    static KEYED: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    /// Where the control is that the pointer went down on last.
    static PRESSED: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

/// Where the control is that was clicked.
pub fn clicked(e: &ClickEvent) -> Option<Bounds<Pixels>> {
    match e {
        ClickEvent::Keyboard(e) => Some(e.bounds),
        _ => PRESSED.get().filter(|b| b.contains(&e.position())),
    }
}

/// Tells the [`scrolls`] around a control where it is when the keyboard comes to it.
fn seen(control: Stateful<Div>) -> Stateful<Div> {
    let place = Rc::new(Cell::new(Bounds::default()));
    let (told, pressed) = (place.clone(), place.clone());
    let control = control
        .on_key_up(move |_, _, _| KEYED.set(Some(told.get())))
        // The innermost control hears of it last.
        .capture_any_mouse_down(move |_, _, _| PRESSED.set(Some(pressed.get())));
    control.child(canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().inset_0())
}

/// A part that scrolls, also to the control that the keyboard went to.
pub fn scrolls(part: Stateful<Div>, handle: &ScrollHandle) -> Stateful<Div> {
    let at = handle.clone();
    part.overflow_y_scroll().track_scroll(handle).capture_key_up(|_, _, _| KEYED.set(None)).on_key_up(move |_, window, _| {
        let Some(control) = KEYED.take() else { return };
        let (view, edge) = (at.bounds(), px(8.));
        let by = if control.top() < view.top() {
            view.top() - control.top() + edge
        } else if control.bottom() > view.bottom() {
            view.bottom() - control.bottom() - edge
        } else {
            return;
        };
        let now = at.offset();
        at.set_offset(point(now.x, (now.y + by).clamp(-at.max_offset().y, px(0.))));
        window.refresh();
    })
}

/// A thin bar that shows how far a part is scrolled, and that there is more. Lay it over the part.
pub fn scroll_bar(handle: &ScrollHandle, cx: &App) -> AnyElement {
    let (handle, color) = (handle.clone(), Theme::get(cx).faint);
    let paint = move |_: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let Some(bar) = bar_of(handle.bounds(), handle.max_offset().y, handle.offset().y) else { return };
        window.paint_quad(gpui::fill(bar, color.opacity(0.7)).corner_radii(px(2.)));
    };
    canvas(|_, _, _| (), paint).absolute().inset_0().into_any_element()
}

pub fn bar_of(view: Bounds<Pixels>, more: Pixels, offset: Pixels) -> Option<Bounds<Pixels>> {
    if more < px(1.) {
        return None;
    }
    let track = view.size.height - px(12.);
    let long = (track * (view.size.height / (view.size.height + more))).max(px(24.)).min(track);
    let top = view.top() + px(6.) + (track - long) * (-offset / more).clamp(0., 1.);
    Some(Bounds::new(point(view.right() - px(5.), top), gpui::size(px(3.), long)))
}

/// One row of a menu. `hint` is the shortcut shown at the right.
pub fn menu_row(id: impl Into<ElementId>, label: impl Into<SharedString>, hint: Option<String>, selected: bool, enabled: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    let label = label.into();
    div()
        .id(id)
        .role(Role::MenuItem)
        .aria_label(label.clone())
        .h(px(28.))
        .px(px(9.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .text_size(px(12.5))
        .text_color(if selected { t.text } else { t.soft })
        .when(enabled, |d| reachable(d.cursor_pointer().hover(|s| s.bg(t.hover).text_color(t.text)), cx))
        .when(!enabled, |d| d.opacity(0.4))
        .child(div().flex_1().min_w_0().truncate().child(label))
        .when(selected, |d| d.child(super::icon("check", 13., t.soft)))
        .children(hint.map(|h| div().flex_none().text_size(px(11.5)).text_color(t.faint).child(h)))
}

pub fn menu_title(label: impl Into<SharedString>, cx: &App) -> AnyElement {
    let t = Theme::get(cx);
    div().px(px(9.)).pt(px(6.)).pb(px(4.)).text_size(px(11.5)).text_color(t.faint).child(label.into()).into_any_element()
}

/// Fades and slides an element in, unless the system asks for less motion.
pub fn appear<E: IntoElement + Styled + 'static>(id: impl Into<ElementId>, el: E, rise: f32, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return el.into_any_element();
    }
    el.with_animation(id, Animation::new(Duration::from_millis(160)).with_easing(gpui::ease_out_quint()), move |d, p| {
        d.opacity(p).relative().top(px((1. - p) * rise))
    })
    .into_any_element()
}

/// The surface of menus, tooltips and pickers.
pub fn float(t: &Theme) -> Div {
    div().rounded(px(12.)).bg(t.menu).border_1().border_color(t.ring).shadow(t.shadow())
}

thread_local! {
    /// The open panel of each window. No tooltip may cover it.
    static OPEN: RefCell<HashMap<WindowId, Bounds<Pixels>>> = RefCell::default();
}

thread_local! {
    /// Where each window was pressed last.
    static PRESSES: RefCell<HashMap<WindowId, gpui::Point<Pixels>>> = RefCell::default();
}

/// Call this for every press. A tooltip that was still to come does not show until the mouse moves on.
pub(super) fn pressed(window: &Window) {
    PRESSES.with_borrow_mut(|p| p.insert(window.window_handle().window_id(), window.mouse_position()));
}

fn was_pressed(window: &Window) -> bool {
    PRESSES.with_borrow(|p| p.get(&window.window_handle().window_id()) == Some(&window.mouse_position()))
}

/// Call this when a window shows no panel any more.
pub fn popover_gone(window: &Window) {
    OPEN.with_borrow_mut(|open| open.remove(&window.window_handle().window_id()));
}

fn is_covered(window: &Window) -> bool {
    OPEN.with_borrow(|open| open.get(&window.window_handle().window_id()).is_some_and(|b| !b.contains(&window.mouse_position())))
}

/// Where a floating panel opens.
#[derive(Clone, Copy)]
pub enum Place {
    At(Point<Pixels>, Anchor),
    /// Under a control, or above it when there is no room below.
    Under(Bounds<Pixels>),
}

/// The room between a control and the list under it.
const UNDER: f32 = 4.;

/// A floating panel, with a width and the most height it may take, closed by a click anywhere else.
/// With `focus` it gets the keys that `key` handles.
#[allow(clippy::too_many_arguments)]
pub fn popover<V: 'static>(
    id: &'static str,
    place: Place,
    size: Size<Pixels>,
    body: impl IntoElement,
    focus: Option<&FocusHandle>,
    scroll: &ScrollHandle,
    close: impl Fn(&mut V, &mut Context<V>) + 'static,
    key: impl Fn(&mut V, &KeyDownEvent, &mut Window, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> AnyElement {
    let t = Theme::get(cx);
    let panel = float(&t)
        .id(id)
        .debug_selector(|| id.into())
        .w(size.width)
        .max_h((size.height - px(16.)).max(px(120.)).min(px(720.)))
        .flex()
        .flex_col()
        .occlude()
        .when_some(focus, |d, focus| d.track_focus(focus).key_context("Menu").on_key_down(cx.listener(move |this, e, window, cx| key(this, e, window, cx))))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
            close(this, cx);
            cx.notify();
        }))
        .child(scrolls(div().id("scroll"), scroll).min_h_0().p(px(5.)).flex().flex_col().child(body))
        .child(scroll_bar(scroll, cx))
        .child(
            canvas(|bounds, window, _| OPEN.with_borrow_mut(|open| open.insert(window.window_handle().window_id(), bounds)), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        );
    let panel = appear(SharedString::from(format!("{id}-pop")), panel, -4., cx);
    let float = match place {
        Place::At(at, anchor) => gpui::anchored().anchor(anchor).position(at),
        Place::Under(control) => gpui::anchored().anchor(Anchor::TopLeft).attach(control, Anchor::BottomLeft).offset(point(px(0.), px(UNDER))),
    };
    gpui::deferred(float.snap_to_window_with_margin(px(8.)).child(panel)).priority(2).into_any_element()
}

fn plain_tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone(), None)).into()
}

fn command_tip(cmd: Cmd) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    move |_, cx| cx.new(|_| Tip(cmd.label().into(), cmd.hint())).into()
}

/// Tooltips. Screen readers get the same words.
pub trait Tips: StatefulInteractiveElement + Sized {
    /// Names a control that has no words of its own.
    fn tip(self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.aria_label(text.clone()).tooltip(plain_tip(text))
    }

    /// The name of a command with its shortcut.
    fn cmd_tip(self, cmd: Cmd) -> Self {
        let named = self.aria_label(cmd.label());
        let named = if let Some(keys) = cmd.hint() { named.aria_keyshortcuts(keys) } else { named };
        named.tooltip(command_tip(cmd))
    }

    /// More about a control that shows its own name.
    fn help(self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.aria_description(text.clone()).tooltip(plain_tip(text))
    }
}

impl<E: StatefulInteractiveElement> Tips for E {}

struct Tip(SharedString, Option<String>);

impl Render for Tip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if is_covered(window) || was_pressed(window) {
            return div().into_any_element();
        }
        let t = Theme::get(cx);
        float(&t)
            .debug_selector(|| "tip".into())
            .rounded(px(9.))
            .max_w(px(300.))
            .px(px(9.))
            .py(px(5.))
            .flex()
            .gap(px(9.))
            .font_family("Geist")
            .text_size(px(12.5))
            .text_color(t.text)
            .child(div().min_w_0().child(self.0.clone()))
            .children(self.1.clone().map(|key| div().flex_none().text_color(t.faint).child(key)))
            .into_any_element()
    }
}
