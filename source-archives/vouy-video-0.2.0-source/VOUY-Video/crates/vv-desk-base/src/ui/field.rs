//! The box around a text field, and the search field (4.2).

use gpui::{AnyElement, App, Entity, IntoElement, Pixels, RenderOnce, SharedString, Window, div, prelude::*, px};

use super::{Shown, TextInput, Why, command_key, h, icon, key_cap, outline, switched_off, v};
use crate::theme::{BW, R_FIELD, Sizes, Theme};

/// A text field in its box: `raise` with a 1 px edge, the outline of the focus while the caret is in it.
#[derive(IntoElement)]
pub struct Field {
    input: Entity<TextInput>,
    icon: Option<&'static str>,
    search: bool,
    side: bool,
    key: Option<SharedString>,
    command: Option<&'static str>,
    wrong: Option<SharedString>,
    disabled: bool,
    why: Why,
    shown: Shown,
    leading: Vec<AnyElement>,
    trailing: Option<AnyElement>,
    high: Option<Pixels>,
}

/// Shows a [`TextInput`] in its box. One made with `multiline` is `h-area` high and grows with its rows.
pub fn field(input: &Entity<TextInput>) -> Field {
    Field { input: input.clone(), icon: None, search: false, side: false, key: None, command: None, wrong: None, disabled: false, why: None, shown: Shown::Rest, leading: vec![], trailing: None, high: None }
}

/// A search field. It has no icon. Make its input with the placeholder "Search" and the thing ("Search footage"),
/// and name the command of Search with [`Field::command`]: its key stands at the right end while the field is
/// empty. Esc empties it, a second Esc leaves it.
pub fn search_field(input: &Entity<TextInput>) -> Field {
    Field { search: true, ..field(input) }
}

impl Field {
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }

    /// The form inside a side: text `body`, padding 8.
    pub fn side(mut self) -> Self {
        self.side = true;
        self
    }

    /// A key to show at the right end while the field is empty.
    pub fn key(mut self, keys: impl Into<SharedString>) -> Self {
        self.key = Some(keys.into());
        self
    }

    /// The command that puts the caret here: its key shows at the right end while the field is empty.
    pub fn command(mut self, id: &'static str) -> Self {
        self.command = Some(id);
        self
    }

    /// What is wrong with the text, said in one line under the field. The edge of the field becomes `text`.
    pub fn wrong(mut self, why: impl Into<SharedString>) -> Self {
        self.wrong = Some(why.into());
        self
    }

    /// Off without a word. Give the reason with [`Field::off`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Off for this reason, which the tip says, or on when there is none.
    pub fn off(mut self, why: Why) -> Self {
        self.disabled = why.is_some();
        self.why = why;
        self
    }

    /// Something before the text, such as a [`super::chip`] that names what the field speaks about.
    pub fn leading(mut self, el: impl IntoElement) -> Self {
        self.leading.push(el.into_any_element());
        self
    }

    /// Something at the end of the box, such as a unit or a button.
    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }

    /// The least height of a field with several lines.
    pub fn high(mut self, height: Pixels) -> Self {
        self.high = Some(height);
        self
    }

    /// Draws a state without the keyboard, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Field { input, icon: name, search, side, key, command, wrong, disabled, why, shown, leading, trailing, high } = self;
        if search {
            input.update(cx, |i, _| i.set_search(true));
        }
        let focus = gpui::Focusable::focus_handle(input.read(cx), cx);
        let focused = focus.is_focused(window) || shown == Shown::Focus;
        let (filled, lines) = (!input.read(cx).is_empty(), input.read(cx).is_multiline());
        let key = key.or_else(|| command.and_then(|c| command_key(c, cx))).filter(|_| !filled);
        let text = if side { s.body } else { s.field };
        input.update(cx, |i, _| i.set_size(text.size));
        let pad = if side { px(8.) } else { px(12.) };
        let edge = if wrong.is_some() { t.text } else { t.line2 };
        // On light paper a grey field looks switched off.
        let surface = if shown == Shown::Hover { t.hover } else if t.dark { t.raise } else { t.pop };
        let to = focus.clone();
        let the_box = text
            .on(h())
            .id(("field", input.entity_id()))
            .relative()
            .w_full()
            .min_h(if lines { high.unwrap_or(s.h_area) } else { s.h_field })
            .when(lines, |d| d.items_start().py(px(6.)))
            .px(pad)
            .gap(px(8.))
            .rounded(R_FIELD)
            .bg(surface)
            .border(BW)
            .border_color(edge)
            .text_color(t.text)
            .when(disabled, |d| switched_off(d, why, cx))
            .when(!disabled, |d| {
                d.cursor_text().on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    window.focus(&to, cx);
                    window.prevent_default();
                })
            })
            .children(name.map(|n| icon(n, f32::from(s.icon_sm), t.dim)))
            .children(leading)
            .child(div().flex_1().min_w_0().child(input.clone()))
            .children(key.map(|k| key_cap(k, cx)))
            .children(trailing)
            .when(focused, |d| d.child(outline(R_FIELD, window, cx)));
        v().w_full().gap(px(4.)).child(the_box).children(wrong.map(|w| s.label.on(div()).px(pad).text_color(t.text).child(w)))
    }
}
