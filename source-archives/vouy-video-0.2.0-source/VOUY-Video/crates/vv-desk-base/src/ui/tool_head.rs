//! The first row of a tool that takes the place of the timeline (4.10).

use std::rc::Rc;

use gpui::{AnyElement, App, IntoElement, Pixels, RenderOnce, SharedString, Window, div, prelude::*, px};

use super::{Shown, command_key, h, key_cap, key_focus, outline, presses};
use crate::theme::{R_BTN, Sizes, Theme};

/// The command that closes a tool.
const BACK: &str = "workspace.edit";

/// The height of a tool head: 40, and 34 in the small set.
pub fn tool_head_height(cx: &App) -> Pixels {
    if Sizes::get(cx).small { px(34.) } else { px(40.) }
}

/// From the left: the name of the tool, what it works on, its choices; at the right end its facts or its one command,
/// and last "Back to the timeline" with its key.
#[derive(IntoElement)]
pub struct ToolHead {
    name: SharedString,
    about: Option<SharedString>,
    choices: Option<AnyElement>,
    facts: Vec<AnyElement>,
    back: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    shown: Shown,
}

pub fn tool_head(name: impl Into<SharedString>) -> ToolHead {
    ToolHead { name: name.into(), about: None, choices: None, facts: vec![], back: None, shown: Shown::Rest }
}

impl ToolHead {
    /// What the tool works on, in `dim`: a clip, "6 tracks in 3 groups", "the whole film, 5:02".
    pub fn about(mut self, text: impl Into<SharedString>) -> Self {
        self.about = Some(text.into());
        self
    }

    /// The tool's own choices: a [`super::segmented`] control or [`super::tabs`].
    pub fn choices(mut self, el: impl IntoElement) -> Self {
        self.choices = Some(el.into_any_element());
        self
    }

    /// A fact or the one command of the tool, at the right end.
    pub fn fact(mut self, el: impl IntoElement) -> Self {
        self.facts.push(el.into_any_element());
        self
    }

    /// What "Back to the timeline" does. Without it the head runs the command of that name.
    pub fn on_back(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.back = Some(Rc::new(f));
        self
    }

    /// Draws a state of "Back to the timeline" without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }
}

impl RenderOnce for ToolHead {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let ToolHead { name, about, choices, facts, back, shown } = self;
        let id = gpui::ElementId::from("back-to-the-timeline");
        let (focus, by_key) = key_focus(&id, window, cx);
        let near = matches!(shown, Shown::Hover | Shown::Pressed);
        let leave = s
            .body
            .on(h())
            .id(id)
            .relative()
            .flex_none()
            .h(s.h_btn)
            .px(px(8.))
            .gap(px(8.))
            .rounded(R_BTN)
            .text_color(if near { t.text } else { t.dim })
            .when(near, |d| d.bg(t.raise))
            .hover(|s| s.bg(t.raise).text_color(t.text))
            .active(|s| s.bg(t.hover))
            .key_context(super::control_context())
            .track_focus(&focus)
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |e, window, cx| {
                if !presses(e) {
                    return;
                }
                match &back {
                    Some(f) => f(window, cx),
                    None => crate::commands::run(BACK, window, cx),
                }
            })
            .child("Back to the timeline")
            .children(command_key(BACK, cx).map(|k| key_cap(k, cx)))
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)));
        h().w_full()
            .flex_none()
            .h(tool_head_height(cx))
            .px(s.margin)
            .gap(px(12.))
            .bg(t.bg)
            .child(s.title.on(div()).flex_none().text_color(t.text).child(name))
            .children(about.map(|a| s.body.on(div()).min_w_0().truncate().text_color(t.dim).child(a)))
            .children(choices.map(|c| div().flex_none().pl(px(12.)).child(c)))
            .child(div().flex_1())
            .children(facts)
            .child(leave)
    }
}
