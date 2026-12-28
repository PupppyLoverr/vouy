//! Button, icon button, the button of a command and the menu button (4.1).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{Shown, Why, busy, command_key, control_context, h, icon, key_focus, key_tip, key_words, measure, outline, peak_dot, presses, tip, tip_delay, tip_why};
use crate::theme::{O_OFF, R_BTN, Sizes, Theme, over};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// `raise` with `text`. Every button with a label that is not the main action.
    #[default]
    Soft,
    /// No surface until the pointer is on it. Icon buttons, buttons in rows.
    Ghost,
    /// The main action of a place. At most one on the screen.
    Primary,
    /// Deletes for good or overwrites. Only inside a sheet.
    Danger,
}

/// The colours of one look: the surface at rest, under the pointer and pressed, and the text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub fill: Option<Hsla>,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub ink: Hsla,
    /// The colour of a key after the label.
    pub key: Hsla,
}

impl Look {
    /// What this look is drawn with. `on` is a button that shows something switched on.
    pub fn paint(self, on: bool, t: &Theme) -> Paint {
        match self {
            Look::Primary => {
                let near = over(t.solid, t.on_solid.opacity(0.1));
                Paint { fill: Some(t.solid), hover: near, pressed: near, ink: t.on_solid, key: t.on_solid2 }
            }
            Look::Soft | Look::Danger => Paint { fill: Some(t.raise), hover: t.hover, pressed: t.hover, ink: t.text, key: t.faint },
            Look::Ghost if on => Paint { fill: Some(t.raise), hover: t.hover, pressed: t.hover, ink: t.text, key: t.faint },
            Look::Ghost => Paint { fill: None, hover: t.raise, pressed: t.hover, ink: t.dim, key: t.faint },
        }
    }
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type OnOpen = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq)]
enum Height {
    /// 24, for a button inside a row.
    Row,
    Normal,
    /// The top bar and the time row.
    Large,
}

/// A button with text, an icon or both. A click never takes the keyboard from the timeline, but Tab reaches a
/// button and Enter presses it. Space does not.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<SharedString>,
    icon_size: Option<f32>,
    color: Option<Hsla>,
    trailing: Option<AnyElement>,
    look: Look,
    height: Height,
    wide: bool,
    start: bool,
    disabled: bool,
    why: Why,
    active: bool,
    busy: bool,
    tip: Option<SharedString>,
    command: Option<&'static str>,
    key: Option<SharedString>,
    command_key: bool,
    shown: Shown,
    on_click: Option<OnClick>,
    on_open: Option<OnOpen>,
    focus: Option<FocusHandle>,
}

/// A button with a label.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button {
        id: id.into(),
        label: Some(label.into()),
        icon: None,
        icon_size: None,
        color: None,
        trailing: None,
        look: Look::Soft,
        height: Height::Normal,
        wide: false,
        start: false,
        disabled: false,
        why: None,
        active: false,
        busy: false,
        tip: None,
        command: None,
        key: None,
        command_key: false,
        shown: Shown::Rest,
        on_click: None,
        on_open: None,
        focus: None,
    }
}

/// A square button with only an icon. Always give it a [`Button::tip`] or a [`Button::command`]: an icon never
/// stands alone without a tip that names it.
pub fn icon_button(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Button {
    Button { label: None, icon: Some(name.into()), look: Look::Ghost, ..button(id, "") }
}

/// The square button of a command: its icon, and in the tip its name and key. It shows the state of the command
/// and runs it. A command without an icon gets its name as the label.
pub fn command_button(command: &'static str, cx: &App) -> Button {
    let (name, _, checked) = crate::commands::look(command, cx);
    let b = if name.is_empty() { button(command, crate::commands::name(command, cx)).ghost() } else { icon_button(command, name) };
    b.command(command).off(crate::commands::why(command, cx)).active(checked)
}

/// The button of a command with its name as the label: label, icon, key and tip come from the command.
pub fn named_command_button(command: &'static str, cx: &App) -> Button {
    let (name, _, checked) = crate::commands::look(command, cx);
    let b = button(command, crate::commands::name(command, cx)).command(command).off(crate::commands::why(command, cx)).active(checked);
    if name.is_empty() { b } else { b.icon(name) }
}

/// The menu button: three lines. Give it [`Button::on_open`] and open the menu there with
/// [`super::open_menu`] and `Place::BelowEnd`.
pub fn menu_button(id: impl Into<ElementId>) -> Button {
    icon_button(id, "menu").tip("Menu")
}

impl Button {
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Colours the icon and the text. Only for the colours of a film and of an AI: a state is said in words.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }

    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    pub fn primary(self) -> Self {
        self.look(Look::Primary)
    }

    pub fn ghost(self) -> Self {
        self.look(Look::Ghost)
    }

    pub fn danger(self) -> Self {
        self.look(Look::Danger)
    }

    /// 24 high, for a button that stands inside a row. No button is lower.
    pub fn small(mut self) -> Self {
        self.height = Height::Row;
        self
    }

    /// The large form of the top bar and the time row.
    pub fn large(mut self) -> Self {
        self.height = Height::Large;
        self
    }

    /// Fills the width it is given.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// Puts the content at the start rather than in the middle.
    pub fn align_start(mut self) -> Self {
        self.start = true;
        self
    }

    /// Off without a word. Give the reason with [`Button::off`]; only a button whose command is off as well may do
    /// without, because it then gives the reason of the command.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Off for this reason, which stands in the tip, or on when there is none.
    pub fn off(mut self, why: Why) -> Self {
        self.disabled = why.is_some();
        self.why = why;
        self
    }

    /// Uses this handle, so that a view can give the keyboard to the button.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Turns the button off and says why in its tip.
    pub fn off_because(self, why: impl Into<SharedString>) -> Self {
        self.off(Some(why.into()))
    }

    /// Shows the button as chosen or switched on.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Work is going on: a busy mark stands before the label and a second press does nothing.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn tip(mut self, text: impl Into<SharedString>) -> Self {
        self.tip = Some(text.into());
        self
    }

    /// Runs a command on click, and shows its name and key in the tip.
    pub fn command(mut self, command: &'static str) -> Self {
        self.command = Some(command);
        self
    }

    /// Shows this key after the label: the main action of a sheet or a tool ("Enter").
    pub fn key(mut self, keys: impl Into<SharedString>) -> Self {
        self.key = Some(keys.into());
        self
    }

    /// Shows the key of the button's command after the label.
    pub fn with_key(mut self) -> Self {
        self.command_key = true;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    /// Like `on_click`, with the place of the button, to open a menu or popover next to it.
    pub fn on_open(mut self, f: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Button {
            id,
            label,
            icon: name,
            icon_size,
            color,
            trailing,
            look,
            height,
            wide,
            start,
            disabled,
            why,
            active,
            busy: working,
            tip: note,
            command,
            key,
            command_key: wants_key,
            shown,
            on_click,
            on_open,
            focus: own_focus,
        } = self;
        // The main button that cannot be used yet must not be the brightest thing on the page.
        let look = if disabled && look == Look::Primary { Look::Soft } else { look };
        let p = look.paint(active, &t);
        let ink = color.unwrap_or(if active { t.text } else { p.ink });
        let (high, pad, gap, text) = match height {
            Height::Row => (px(24.), px(8.), px(6.), s.label),
            Height::Normal => (s.h_btn, px(12.), px(8.), s.body),
            Height::Large => (s.h_btn_lg, px(16.), px(8.), s.body),
        };
        let square = label.is_none() && trailing.is_none();
        let icon_size = icon_size.unwrap_or(match (height, square) {
            (Height::Row, _) => 16.,
            (_, true) => f32::from(s.icon),
            _ => f32::from(s.icon_sm),
        });
        let key = key.map(|k| SharedString::from(key_words(&k))).or_else(|| command.filter(|_| wants_key).and_then(|c| command_key(c, cx))).filter(|_| super::keys_beside(cx));
        let note = note.or_else(|| command.map(|c| crate::commands::name(c, cx)));
        // A tip never only repeats what the button says.
        let nothing_more = key.is_some() || command.and_then(|c| command_key(c, cx)).is_none();
        let note = note.filter(|n| label.as_ref() != Some(n) || !nothing_more);
        let why = why.or_else(|| command.filter(|_| disabled).and_then(|c| crate::commands::why(c, cx)));
        let place = on_open.as_ref().map(|_| window.use_keyed_state((id.clone(), "place"), cx, |_, _| Rc::new(Cell::new(Bounds::default()))).read(cx).clone());
        let aria: SharedString = label.clone().or_else(|| note.clone()).unwrap_or_default();
        let (focus, by_key) = match own_focus {
            Some(f) => (f.clone().tab_index(0).tab_stop(true), f.is_focused(window) && window.last_input_was_keyboard()),
            None => key_focus(&id, window, cx),
        };
        let fill = match shown {
            Shown::Hover => Some(p.hover),
            Shown::Pressed => Some(p.pressed),
            _ => p.fill,
        };
        let el = text
            .medium()
            .on(h())
            .id(id)
            .group("button")
            .relative()
            .flex_none()
            .h(high)
            .when(square, |d| d.w(high))
            .when(!square, |d| d.px(pad))
            .when(wide, |d| d.w_full())
            .when(!start, |d| d.justify_center())
            .gap(gap)
            .rounded(R_BTN)
            .when_some(fill, |d, c| d.bg(c))
            .when(shown == Shown::Pressed, |d| d.pt(px(2.)))
            .text_color(ink)
            .whitespace_nowrap()
            .role(gpui::accesskit::Role::Button)
            .aria_label(aria)
            // The red edge lies inside, so that the button keeps its size.
            .when(look == Look::Danger, |d| d.shadow(vec![gpui::BoxShadow { color: t.peak, offset: gpui::point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.), inset: true }]))
            .when(working, |d| d.child(busy(cx)))
            .when(look == Look::Danger && !working, |d| d.child(peak_dot(cx)))
            .when_some(name, |d, n| d.child(icon(&n, icon_size, ink)))
            .when_some(label, |d, l| d.child(div().min_w_0().truncate().child(l)))
            // Weak text never lies on `hover`: under the pointer the key becomes `dim`.
            .when_some(key, |d, k| {
                let near = if look == Look::Primary { p.key } else { t.dim };
                let rest = if matches!(shown, Shown::Hover | Shown::Pressed) { near } else { p.key };
                d.child(div().flex_none().font_weight(gpui::FontWeight::NORMAL).text_color(rest).group_hover("button", move |s| s.text_color(near)).child(k))
            })
            .children(trailing)
            .children(super::ids::watch())
            .when_some(place.clone(), |d, p| d.child(measure(p)))
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)))
            .children(note.clone().filter(|_| by_key).map(|n| key_tip(n, command, window, cx)))
            .when_some(why.clone(), |d, w| d.aria_description(w))
            .on_mouse_down(MouseButton::Left, {
                // What opens a menu opens it on the press, so that one drag chooses from it (4.8).
                let opens = on_open.clone().zip(place.clone()).filter(|_| on_click.is_none() && !disabled && !working);
                move |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if let Some((f, p)) = &opens {
                        f(p.get(), window, cx);
                    }
                }
            });
        let el = match (note, why) {
            (Some(n), Some(w)) => el.tooltip(tip_why(n, command, w)).tooltip_show_delay(tip_delay(cx)),
            (Some(n), None) => el.tooltip(tip(n, command)).tooltip_show_delay(tip_delay(cx)),
            (None, Some(w)) => el.tooltip(tip(w, None)).tooltip_show_delay(tip_delay(cx)),
            (None, None) => el,
        };
        if disabled {
            return el.opacity(O_OFF);
        }
        if working {
            return el;
        }
        el.hover(|s| s.bg(p.hover)).active(|s| s.bg(p.pressed).pt(px(2.))).key_context(control_context()).track_focus(&focus).on_click(move |e, window, cx| {
            cx.stop_propagation();
            if !presses(e) {
                return;
            }
            if let Some(f) = &on_click {
                f(e, window, cx);
            } else if let (Some(f), Some(p)) = (&on_open, &place) {
                // The press of the pointer has opened it already.
                if matches!(e, ClickEvent::Keyboard(_)) {
                    f(p.get(), window, cx);
                }
            } else if let Some(c) = command {
                crate::commands::run(c, window, cx);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast, rgb};

    #[test]
    fn every_look_can_be_read_in_every_state() {
        for t in [Theme::dark(), Theme::light()] {
            for look in [Look::Soft, Look::Ghost, Look::Primary, Look::Danger] {
                for on in [false, true] {
                    let p = look.paint(on, &t);
                    // A button without a surface lies on a side, on the timeline or on a sheet.
                    let rest: Vec<Hsla> = p.fill.map_or(vec![t.stage, t.bg, t.pop], |f| vec![f]);
                    for under in rest.into_iter().chain([p.hover, p.pressed]) {
                        let c = contrast(rgb(p.ink), rgb(under));
                        assert!(c >= 4.5, "{look:?} on={on} dark={}: {c:.2}", t.dark);
                    }
                }
            }
            // Only the main action is white. A chosen button is raised, never white.
            assert_eq!(Look::Primary.paint(false, &t).fill, Some(t.solid));
            for look in [Look::Soft, Look::Ghost, Look::Danger] {
                assert_eq!(look.paint(true, &t).fill, Some(t.raise));
            }
            assert_eq!(Look::Ghost.paint(false, &t).fill, None);
            // Red is the edge and the dot of a danger button, never its text or its surface.
            let d = Look::Danger.paint(false, &t);
            assert!(d.ink == t.text && d.fill != Some(t.peak) && d.hover != t.peak);
            // A key after the label can be read too: weak text never lies on `hover`, so it is checked at rest.
            for look in [Look::Soft, Look::Primary] {
                let p = look.paint(false, &t);
                assert!(contrast(rgb(p.key), rgb(p.fill.unwrap())) >= 4.5, "{look:?}");
            }
        }
    }
}
