//! The controls every part of the window is made of (docs/design.md, section 4). Each exists once, here. They hold
//! no project data: a control takes a value and reports changes.
//!
//! Anything that can be dragged reports a [`Phase`]: `Live` while the pointer is down, then one `Done`, or `Cancel` when
//! Escape was pressed. Pass those on to [`crate::state::AppState::slide`] and one drag becomes one undo step.
//!
//! Where to look: [`button`], [`field`] and [`search_field`], [`number`], [`property_row`], [`section`], [`list_row`],
//! [`card`], [`chip`], [`segmented`], [`toggle`], [`checkbox`], [`open_menu`] and [`select`], [`popover`] and
//! [`dialog`], [`tool_head`], [`tip`] and [`key_cap`], [`toast`], [`placeholder`] and [`empty`], [`busy`],
//! [`scroll_area`], [`slider`], [`color_field`], [`side_tabs`]. `--demo-ui --state controls` shows them all.

mod arrows;
mod button;
mod color;
mod curve;
mod empty;
mod field;
pub mod gallery;
pub mod ids;
mod list;
mod menu;
mod meter;
mod number;
mod overlay;
mod picture;
mod pointer;
mod row;
mod scroll;
mod select;
mod side_tabs;
mod slider;
mod split;
mod tabs;
mod text_input;
mod tip;
mod tool_head;
mod wheel;

pub use arrows::*;
pub use button::*;
pub use color::*;
pub use curve::*;
pub use empty::*;
pub use field::*;
pub use list::{BAR, GRID, GridMove, GridOpen, columns, grid_step, list_foot, virtual_grid, virtual_list};
pub use menu::*;
pub use meter::*;
pub use number::*;
pub use overlay::*;
pub use picture::*;
pub use pointer::*;
pub use row::*;
pub use scroll::*;
pub use select::*;
pub use side_tabs::*;
pub use slider::*;
pub use split::*;
pub use tabs::*;
pub use text_input::{InputEvent, PickDown, PickEnter, PickUp, TextInput, bind_keys as bind_text_keys};
pub use tip::*;
pub use tool_head::*;
pub use wheel::*;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, BoxShadow, ClickEvent, Div, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, KeyBinding, NoAction, Pixels, Render,
    SharedString, Svg, Window, canvas, div, point, prelude::*, px, svg,
};

use crate::theme::{BW_SEL, R_BTN, Sizes, Theme, bw_focus};

/// How far along a drag is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The pointer is still down. More values follow.
    Live,
    /// The last value of a drag, or a value that was typed or picked.
    Done,
    /// The drag was given up. The value is the one it started with.
    Cancel,
}

/// A state of a control, drawn without the pointer or the keyboard. Only the gallery asks for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Rest,
    Hover,
    Pressed,
    Focus,
}

/// A row whose children are centred on one line.
pub fn h() -> Div {
    div().flex().flex_row().items_center()
}

pub fn v() -> Div {
    div().flex().flex_col()
}

/// Pushes what follows to the far side of a row or column.
pub fn spacer() -> Div {
    div().flex_1()
}

/// One icon from `assets/icons`, by file name.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

/// Weak text on one line that is cut when it does not fit.
pub fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    Sizes::get(cx).label.on(div()).text_color(Theme::get(cx).faint).truncate().child(text.into())
}

/// The label line of a group of rows that does not fold. One that folds is a [`section`].
pub fn heading(text: impl Into<SharedString>, cx: &App) -> Div {
    Sizes::get(cx).body.medium().on(div()).text_color(Theme::get(cx).dim).truncate().child(text.into())
}

/// A small count or state next to a name. A colour that is the red of the theme becomes a dot before the text,
/// because red is a mark and never text.
pub fn badge(text: impl Into<SharedString>, color: Hsla) -> Div {
    // The theme is not at hand here, and every colour a caller can pass is a grey or the red.
    let red = color.s > 0.3 && (color.h < 0.1 || color.h > 0.9);
    h().flex_none()
        .gap(px(4.))
        .font_family(crate::theme::MONO)
        .text_size(crate::theme::Type::LABEL.size)
        .line_height(crate::theme::Type::LABEL.line)
        .when(red, |d| d.child(div().size(px(8.)).rounded_full().bg(color)))
        .when(!red, |d| d.text_color(color))
        .child(text.into())
}

/// A dot of 8 in `peak`: a file that is missing, a job that failed, a delete for good, a recording that runs.
pub fn peak_dot(cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    div().flex_none().size(s.mark_step).rounded_full().bg(t.peak)
}

/// A square of 8 in the colour of an AI: the step it is at, a choice it was not sure about.
pub fn ai_mark(cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    div().flex_none().size(s.mark_step).bg(t.ai_bg).when(!t.dark, |d| d.border_1().border_color(t.ai_edge))
}

/// A line around something with a solid fill, directly at its edge. It lies behind the element, so it shines through
/// a translucent one: use [`focus_ring`] or [`outline`] there.
pub fn ring(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.5), inset: false }]
}

/// A line just inside the edge of something. It is right for every fill, and for none.
pub fn focus_ring(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.5), inset: true }]
}

/// The 2 px line of a selection, 1 outside the edge of what is chosen (a card).
pub fn selection_ring(cx: &App) -> Vec<BoxShadow> {
    let t = Theme::get(cx);
    let at = |color, spread| BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: spread, inset: false };
    // Painted in order: the wide line first, then the gap in the colour of the side over it.
    vec![at(t.hand, px(1.) + BW_SEL), at(t.stage, px(1.))]
}

/// The focus outline (3.13): `bw-focus` wide in `focus`, 2 outside the edge of its `relative` parent, whose corner
/// radius is `radius`. Add it only while the focus came by a key, or while the caret is in a field.
pub fn outline(radius: Pixels, window: &Window, cx: &App) -> Div {
    frame_line(radius, px(2.), bw_focus(window.scale_factor()), Theme::get(cx).focus)
}

/// A line of `width` round its `relative` parent, `out` outside its edge. The corners of the parent have `radius`.
pub fn frame_line(radius: Pixels, out: Pixels, width: Pixels, color: Hsla) -> Div {
    let far = out + width;
    div().absolute().top(-far).left(-far).right(-far).bottom(-far).rounded(radius + far).border(width).border_color(color)
}

/// Why a control or a menu row cannot be used now, as one sentence: "Select a clip first." `None` while it can. Every
/// control takes it with `off(..)`, in the place of yes or no. [`crate::commands::why`] gives that of a command.
pub type Why = Option<SharedString>;

/// Draws a control that is off: weaker, with its reason in the tip and in what a screen reader says.
pub fn switched_off<E: Styled + StatefulInteractiveElement>(el: E, why: Why, cx: &App) -> E {
    let el = el.opacity(crate::theme::O_OFF);
    match why {
        Some(why) => el.aria_description(why.clone()).tooltip(tip(why, None)).tooltip_show_delay(tip_delay(cx)),
        None => el,
    }
}

/// The key context of what [`Reachable::reachable`] and [`key_focus`] make. Enter presses it there and does nothing else.
const CONTROL: &str = "Control";

/// Makes something with an `on_click` usable from the keyboard. The shared controls use [`key_focus`], which also
/// draws the outline of 3.13; this is for a plain element of a region.
pub trait Reachable: InteractiveElement + Sized {
    /// Tab reaches it, a line shows that, and Enter presses it.
    fn reachable(self, t: &Theme) -> Self {
        let focus = t.focus;
        self.key_context(CONTROL).tab_index(0).focus_visible(|s| s.shadow(focus_ring(focus)))
    }
}

impl<E: InteractiveElement> Reachable for E {}

/// The focus of a control that Tab reaches: its handle, and whether the focus is on it and came by a key. Track the
/// handle, set [`control_context`] and add an [`outline`] when the second value is true.
pub fn key_focus(id: &ElementId, window: &mut Window, cx: &mut App) -> (FocusHandle, bool) {
    let focus = window.use_keyed_state((id.clone(), "key-focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone().tab_index(0).tab_stop(true);
    let by_key = focus.is_focused(window) && window.last_input_was_keyboard();
    (focus, by_key)
}

/// The key context of a control that Enter presses.
pub fn control_context() -> &'static str {
    CONTROL
}

/// True while a control that Tab has reached has the keyboard.
pub fn on_control(window: &Window) -> bool {
    window.context_stack().last().is_some_and(|c| c.contains(CONTROL))
}

/// True while the caret is in a text field. A key that would type acts as a command only while this is false (3.13).
pub fn typing(window: &Window) -> bool {
    window.context_stack().iter().any(|c| c.contains("TextInput"))
}

/// False for the click that GPUI makes of Space on a focused element: Space plays and stops, it never presses a
/// button (3.13). Every control asks this before it acts on a click.
pub fn presses(e: &ClickEvent) -> bool {
    !matches!(e, ClickEvent::Keyboard(k) if k.button == gpui::KeyboardButton::Space)
}

/// Where Tab goes: `next` gives one stop after the other, and the first one that `inside` takes is it. `None` when
/// the walk comes round to its first stop without finding one, or when there is nothing to walk.
pub fn walk_stops<T: PartialEq + Clone>(mut next: impl FnMut() -> Option<T>, inside: impl Fn(&T) -> bool) -> Option<T> {
    let mut first: Option<T> = None;
    loop {
        let now = next()?;
        if first.as_ref() == Some(&now) {
            return None;
        }
        if inside(&now) {
            return Some(now);
        }
        first = first.or(Some(now));
    }
}

/// The name a part of the window has in its key context, so that Tab stays inside it (3.13): `region=left`.
const REGION: &str = "region";

/// The key context of one region of the window. `also` is a name its keys are bound to, or nothing.
pub fn region(name: &'static str, also: &'static str) -> gpui::KeyContext {
    let mut c = gpui::KeyContext::default();
    if !also.is_empty() {
        c.add(also);
    }
    c.set(REGION, name);
    c
}

/// The region that has the keyboard.
fn region_now(window: &Window) -> Option<SharedString> {
    window.context_stack().iter().rev().find_map(|c| c.get(REGION).cloned())
}

/// Tab and Shift+Tab: moves the keyboard to the next control of the region that has it. It stays inside a menu or sheet
/// that is open.
pub fn step_focus(back: bool, window: &mut Window, cx: &mut App) {
    let inside = overlay::top_focus(cx);
    let here = region_now(window);
    let from = window.focused(cx);
    let cx = std::cell::RefCell::new(cx);
    let window = std::cell::RefCell::new(window);
    let found = walk_stops(
        || {
            let (mut window, mut cx) = (window.borrow_mut(), cx.borrow_mut());
            if back {
                window.focus_prev(&mut cx)
            } else {
                window.focus_next(&mut cx)
            }
            window.focused(&cx)
        },
        |now| match &inside {
            Some(f) => f.contains_focused(&window.borrow(), &cx.borrow()) && now != f,
            None => here.is_none() || region_now(&window.borrow()) == here,
        },
    );
    // Nothing in there can take the keyboard.
    if let (None, Some(f)) = (found, from) {
        window.borrow_mut().focus(&f, &mut cx.borrow_mut());
    }
}

/// Puts the keyboard on the first control of a region, for the key that opens it. False when it has none.
pub fn enter_region(name: &str, window: &mut Window, cx: &mut App) -> bool {
    let from = window.focused(cx);
    window.blur(cx);
    let cx = std::cell::RefCell::new(cx);
    let window = std::cell::RefCell::new(window);
    let found = walk_stops(
        || {
            let (mut window, mut cx) = (window.borrow_mut(), cx.borrow_mut());
            window.focus_next(&mut cx);
            window.focused(&cx)
        },
        |_| region_now(&window.borrow()).is_some_and(|r| r == name),
    );
    if let (None, Some(f)) = (&found, from) {
        window.borrow_mut().focus(&f, &mut cx.borrow_mut());
    }
    found.is_some()
}

/// The shadow of a menu, an open list or a sheet.
pub fn lift(t: &Theme) -> Vec<BoxShadow> {
    t.shadow_pop.boxes()
}

/// Notes where an element is on screen, so that a menu can open next to it. Put it inside a `relative` element.
pub fn measure(into: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(move |bounds, _, _| into.set(bounds), |_, _, _, _| {}).absolute().inset_0()
}

/// The follower of the pointer while things are dragged from one place to another.
pub struct DragGhost {
    pub label: SharedString,
    pub icon: &'static str,
    pub count: usize,
    pub at: gpui::Point<Pixels>,
}

/// Set while the place under the pointer draws the thing itself, so that its name does not cover it.
#[derive(Default)]
struct DrawnThere(bool);

impl gpui::Global for DrawnThere {}

pub fn drawn_there(on: bool, cx: &mut App) {
    if cx.try_global::<DrawnThere>().is_some_and(|d| d.0) != on {
        cx.set_global(DrawnThere(on));
    }
}

impl Render for DragGhost {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        if cx.try_global::<DrawnThere>().is_some_and(|d| d.0) {
            return div();
        }
        let at = window.mouse_position() + gpui::point(px(12.), px(12.));
        div().child(gpui::anchored().position(at).snap_to_window_with_margin(px(8.)).child(
            s.body
                .on(h())
                .gap(px(8.))
                .px(px(8.))
                .h(s.h_tip)
                .max_w(px(240.))
                .rounded(R_BTN)
                .bg(t.pop)
                .shadow(t.shadow_float.boxes())
                .text_color(t.text)
                .child(icon(self.icon, 16., t.dim))
                .child(div().truncate().child(self.label.clone()))
                .when(self.count > 1, |d| d.child(s.label.number().on(div()).text_color(t.dim).child(self.count.to_string()))),
        ))
    }
}

/// The number beside the pointer during a drag ("+18 frames", "108 %"). Draw it in a `deferred` layer of the view
/// that owns the drag; `at` is the pointer.
pub fn drag_tip(text: impl Into<SharedString>, at: gpui::Point<Pixels>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    div().absolute().left(at.x + px(12.)).top(at.y - s.h_tip / 2.).child(
        s.body.medium().number().on(h()).h(s.h_tip).px(px(8.)).rounded(R_BTN).bg(t.solid).text_color(t.on_solid).shadow(t.shadow_float.boxes()).whitespace_nowrap().child(text.into()),
    )
}

/// An id made of a name and a number, for rows in a list.
pub fn nth(name: &'static str, n: impl Into<u64>) -> ElementId {
    ElementId::NamedInteger(name.into(), n.into())
}

/// A binding for keys that are made up while the app runs, or that use `secondary` for Ctrl or Command. `None` when the
/// system does not know such a key.
pub fn try_bind<A: gpui::Action>(keys: &str, action: A, context: Option<&str>, cx: &App) -> Option<gpui::KeyBinding> {
    let context = context.map(|c| Rc::new(gpui::KeyBindingContextPredicate::parse(c).expect("a valid context")));
    gpui::KeyBinding::load(keys, Box::new(action), context, false, None, cx).ok()
}

fn bind<A: gpui::Action>(keys: &str, action: A, context: Option<&str>, cx: &App) -> gpui::KeyBinding {
    try_bind(keys, action, context, cx).expect("a valid key")
}

/// Sets up the keys the controls themselves need. The app calls it after its shortcuts are bound.
pub fn bind_keys(cx: &mut App) {
    text_input::bind_keys(cx);
    number::bind_keys(cx);
    number::take_digits(cx);
    menu::bind_keys(cx);
    list::bind_keys(cx);
    tabs::bind_keys(cx);
    row::bind_keys(cx);
    // Without this, Enter would be the main answer of a sheet while a button in it has the focus. Space is left
    // alone: it plays and stops, and never presses (3.13).
    cx.bind_keys([KeyBinding::new("enter", NoAction, Some(CONTROL))]);
    arrows::bind_keys(cx);
    gallery::add_command(cx);
}

/// Called once when the app starts.
pub fn init(cx: &mut App) {
    overlay::init(cx);
    pointer::init(cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring of stops, as a window has them: `next` goes round and round.
    fn ring_of(n: usize, from: Option<usize>, back: bool) -> impl FnMut() -> Option<usize> {
        let mut at = from;
        move || {
            if n == 0 {
                return None;
            }
            let next = match (at, back) {
                (None, false) => 0,
                (None, true) => n - 1,
                (Some(i), false) => (i + 1) % n,
                (Some(i), true) => (i + n - 1) % n,
            };
            at = Some(next);
            at
        }
    }

    #[test]
    fn tab_goes_in_reading_order_and_round() {
        let all = |_: &usize| true;
        assert_eq!(walk_stops(ring_of(4, None, false), all), Some(0), "the first stop when nothing has the focus");
        assert_eq!(walk_stops(ring_of(4, Some(0), false), all), Some(1));
        assert_eq!(walk_stops(ring_of(4, Some(3), false), all), Some(0), "after the last comes the first");
        assert_eq!(walk_stops(ring_of(4, Some(0), true), all), Some(3), "Shift Tab goes back");
        assert_eq!(walk_stops(ring_of(0, None, false), all), None, "nothing to reach");
    }

    #[test]
    fn tab_stays_inside_an_open_sheet() {
        // Stops 0 to 2 are the window, 3 to 5 the sheet over it. The sheet itself is stop 3 and is passed over.
        let inside = |i: &usize| (4..=5).contains(i);
        assert_eq!(walk_stops(ring_of(6, Some(4), false), inside), Some(5));
        assert_eq!(walk_stops(ring_of(6, Some(5), false), inside), Some(4), "from the last button to the first, not to the window");
        assert_eq!(walk_stops(ring_of(6, Some(4), true), inside), Some(5));
        assert_eq!(walk_stops(ring_of(6, Some(1), false), inside), Some(4), "from the window into the sheet");
        // A sheet with nothing to press: the walk ends where it began and the focus stays.
        assert_eq!(walk_stops(ring_of(6, Some(3), false), |_| false), None);
        assert_eq!(walk_stops(ring_of(3, None, false), |_| false), None);
    }

    #[test]
    fn space_never_presses() {
        let key = |button| ClickEvent::Keyboard(gpui::KeyboardClickEvent { button, bounds: Bounds::default() });
        assert!(presses(&key(gpui::KeyboardButton::Enter)));
        assert!(!presses(&key(gpui::KeyboardButton::Space)));
    }

    #[test]
    fn a_red_badge_is_a_dot_not_red_text() {
        for t in [Theme::dark(), Theme::light()] {
            for grey in [t.text, t.dim, t.faint, t.hand] {
                assert!(grey.s < 0.3, "greys stay text");
            }
            assert!(t.peak.s > 0.3 && (t.peak.h < 0.1 || t.peak.h > 0.9), "peak is seen as the red");
        }
    }
}
