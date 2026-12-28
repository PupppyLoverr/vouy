//! The tip of a control and the way a key is written (4.11).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Anchor, AnyElement, AnyView, App, Bounds, Div, Global, IntoElement, Pixels, Render, SharedString, Window, anchored, deferred, div, point, prelude::*, px};

use super::{h, measure, overlay, v};
use crate::theme::{R_BTN, Sizes, Theme};

/// A key as it is written: its parts with a space between ("Ctrl K", "Shift F4").
pub fn key_words(keys: &str) -> String {
    let c: Vec<char> = keys.chars().collect();
    let joins = |i: usize| c[i] == '+' && i > 0 && i + 1 < c.len() && c[i - 1] != '+' && c[i - 1] != ' ' && c[i + 1] != ' ';
    (0..c.len()).map(|i| if joins(i) { ' ' } else { c[i] }).collect()
}

/// A key at rest: Geist, `label`, `faint`. It stands at the right end of a menu row, of a field, of a row of the right
/// side. Never put it on `hover` or `line2`.
pub fn key_cap(keys: impl Into<SharedString>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    if !keys_beside(cx) {
        return div().flex_none();
    }
    s.label.on(div()).flex_none().whitespace_nowrap().text_color(t.faint).child(SharedString::from(key_words(&keys.into())))
}

/// A key in a hint of the bottom line: `text`, weight 500. The words after it are plain `dim` text.
pub fn key_hint(keys: impl Into<SharedString>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.label.medium().on(div()).flex_none().whitespace_nowrap().text_color(t.text).child(SharedString::from(key_words(&keys.into())))
}

/// The setting "Keys beside commands" is kept under this name in the preferences.
pub const KEYS_BESIDE: &str = "keys_beside";

/// Whether the rows of menus and lists, the fields and the buttons show their keys. Tips and the bottom line always do.
pub fn keys_beside(cx: &App) -> bool {
    crate::prefs::get(cx).note::<bool>(KEYS_BESIDE).unwrap_or(true)
}

/// The key of a command as it is written now, or nothing when it has none.
pub fn command_key(command: &str, cx: &App) -> Option<SharedString> {
    crate::keymap::label(command, cx)
}

/// When a tip was last put on the screen.
struct LastTip(Instant);

impl Global for LastTip {}

/// How long the pointer rests before a tip shows.
pub const TIP_DELAY: Duration = Duration::from_millis(500);
/// How long a control that has the focus by key waits for its tip.
pub const TIP_DELAY_KEY: Duration = Duration::from_millis(800);
/// A tip that follows another one within this time shows at once.
const TIP_WARM: Duration = Duration::from_millis(1200);

/// The wait for the tip of a control that is drawn now: none when another tip was just shown.
pub fn tip_delay(cx: &App) -> Duration {
    match cx.try_global::<LastTip>() {
        Some(last) if last.0.elapsed() < TIP_WARM => Duration::ZERO,
        _ => TIP_DELAY,
    }
}

/// The small label that shows when the pointer rests on a control.
pub struct Tip {
    text: SharedString,
    keys: Option<SharedString>,
    why: Option<SharedString>,
    shown: bool,
}

/// The surface of a tip: the name, then the key, and under them why the control is off.
pub fn tip_box(text: impl Into<SharedString>, keys: Option<SharedString>, why: Option<SharedString>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    let first = h().h(s.h_tip).gap(px(8.)).child(div().min_w_0().truncate().child(text.into())).children(keys.map(|k| div().flex_none().text_color(t.on_solid2).child(k)));
    s.body
        .on(v())
        .max_w(px(320.))
        .px(px(8.))
        .rounded(R_BTN)
        .bg(t.solid)
        .shadow(t.shadow_float.boxes())
        .text_color(t.on_solid)
        .child(first)
        .children(why.map(|w| div().pb(px(6.)).text_color(t.on_solid2).child(w)))
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        if !self.shown {
            return div();
        }
        div().pt(px(6.)).pl(px(2.)).child(tip_box(self.text.clone(), self.keys.clone(), self.why.clone(), cx))
    }
}

fn make(text: SharedString, command: Option<&'static str>, why: Option<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| {
        let keys = command.and_then(|c| command_key(c, cx));
        // The control that just opened a menu needs no explanation over it.
        let shown = !overlay::just_opened(window, cx);
        if shown {
            cx.set_global(LastTip(Instant::now()));
        }
        cx.new(|_| Tip { text: text.clone(), keys, why: why.clone(), shown }).into()
    }
}

/// Makes a tip. With a command id the tip also shows the key that command has now.
pub fn tip(text: impl Into<SharedString>, command: Option<&'static str>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    make(text.into(), command, None)
}

/// The tip of a control that is off: its name and, on a second line, why it cannot be used.
pub fn tip_why(text: impl Into<SharedString>, command: Option<&'static str>, why: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    make(text.into(), command, Some(why.into()))
}

/// How long the keyboard has rested on a control.
struct Rested {
    shown: bool,
    at: Rc<Cell<Bounds<Pixels>>>,
}

/// The tip of a control that the keyboard is on, 800 ms after it came there (4.11). Put it into the `relative` element
/// of the control, inside its id, and only while the second value of [`super::key_focus`] is true.
pub fn key_tip(text: impl Into<SharedString>, command: Option<&'static str>, window: &mut Window, cx: &mut App) -> AnyElement {
    // The state lives as long as the tip is asked for in one frame after the other, so it starts anew with the focus.
    let rested = window.use_keyed_state("key-tip", cx, |_, cx| {
        cx.spawn(async move |me: gpui::WeakEntity<Rested>, cx| {
            cx.background_executor().timer(TIP_DELAY_KEY).await;
            me.update(cx, |r, cx| {
                r.shown = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
        Rested { shown: false, at: Rc::default() }
    });
    let (shown, at) = (rested.read(cx).shown, rested.read(cx).at.clone());
    let place = at.get();
    let tip = shown.then(|| {
        let keys = command.and_then(|c| command_key(c, cx));
        let next_to = anchored().snap_to_window_with_margin(gpui::Edges::all(px(8.))).attach(place, Anchor::BottomLeft).anchor(Anchor::TopLeft);
        deferred(next_to.offset(point(px(0.), px(6.))).child(tip_box(text, keys, None, cx).font_family(crate::theme::SANS))).with_priority(150)
    });
    div().absolute().inset_0().child(measure(at)).children(tip).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_written_as_its_parts() {
        assert_eq!(key_words("Ctrl+K"), "Ctrl K");
        assert_eq!(key_words("Shift+F4"), "Shift F4");
        assert_eq!(key_words("Ctrl+Alt+V"), "Ctrl Alt V");
        assert_eq!(key_words("Ctrl K"), "Ctrl K", "already written so");
        assert_eq!(key_words("Ctrl++"), "Ctrl +", "the plus key stays");
        assert_eq!(key_words("+"), "+");
        assert_eq!(key_words("K"), "K");
        assert_eq!(key_words(""), "");
    }
}
