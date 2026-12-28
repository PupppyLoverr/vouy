//! The bottom line: what the hand does now, the field in the middle, the level at the right (`docs/design.md`, 3.10).

use gpui::{AnyView, App, Context, Entity, IntoElement, Render, SharedString, TextRun, Window, div, font, prelude::*, px};

use crate::field::FindField;
use crate::hand;
use crate::level::Level;
use crate::read::{self, Chosen, Now};
use crate::state::{Page, app};
use crate::theme::{Sizes, Theme, Type};
use crate::ui::{h, key_hint};
use crate::words::{self, Keys};
use crate::{commands, keymap};

/// Between two hints, and between the sentence and the first of them.
const GAP: f32 = 16.;
/// Between a key and what it does.
const NEAR: f32 = 6.;
/// Between the hints and the field.
const CLEAR: f32 = 24.;
/// Each text is drawn in whole pixels, so a line is a little longer than the sum of its parts. Without this the
/// sentence would be cut where the hints just fit.
const ROUNDED: f32 = 8.;

pub struct Bottom {
    field: Entity<FindField>,
    level: Entity<Level>,
    chosen: Chosen,
    /// The window was drawn once. Before that it does not know what has the keyboard.
    drawn: bool,
}

pub fn make(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Bottom { field: cx.new(|cx| FindField::new(window, cx)), level: cx.new(Level::new), chosen: Chosen::default(), drawn: false }).into()
}

fn width(text: &str, ty: Type, window: &Window) -> f32 {
    let run = TextRun { len: text.len(), font: gpui::Font { weight: ty.weight, ..font(ty.family()) }, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(SharedString::from(text.to_string()), ty.size, &[run], None).width().into()
}

impl Bottom {
    fn now(&mut self, window: &Window, cx: &App) -> Now {
        let used = self.field.read(cx).used(window, cx);
        let keys = if self.drawn { window.context_stack() } else { vec![] };
        read::now(used, &keys, &mut self.chosen, cx)
    }

    fn hints(&self, now: &Now, room: f32, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let line = now.state.line(now.typing, now.closed, hand::takes(cx));
        let shown = line.shown(
            now.typing.is_some(),
            &Keys {
                label: &|id| keymap::label(id, cx).map(|k| k.to_string()),
                types: &|id| keymap::types(id, cx),
                works: &|id| commands::works(id, cx),
                place: now.place,
            },
        );
        let wide = |(key, act): &(String, String)| GAP + width(key, s.label.medium(), window) + NEAR + width(act, s.label, window);
        let widths: Vec<f32> = shown.iter().map(wide).collect();
        let kept = words::fit(&widths, words::ending(&shown), room - width(&line.sentence, s.label, window).ceil() - ROUNDED);
        let said = std::iter::once(line.sentence.clone()).chain(shown.iter().map(|(k, a)| format!("{k}, {a}."))).collect::<Vec<_>>().join(" ");
        s.label
            .on(h())
            .id("hints")
            .role(gpui::Role::Status)
            .aria_label(said)
            .max_w(px(room.max(0.)))
            .gap(px(GAP))
            .text_color(t.dim)
            .child(div().min_w_0().truncate().child(line.sentence))
            .children(kept.into_iter().map(|i| {
                let (key, act) = &shown[i];
                h().flex_none().gap(px(NEAR)).whitespace_nowrap().child(key_hint(key.clone(), cx)).child(SharedString::from(act.clone()))
            }))
    }
}

impl Render for Bottom {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = *Sizes::get(cx);
        self.field.update(cx, |f, cx| f.watch(window, cx));
        let now = self.now(window, cx);
        // Where the keyboard is becomes known when the window is drawn, so the line looks once more after that.
        let drawn = now.clone();
        cx.defer_in(window, move |b, window, cx| {
            let first = !std::mem::replace(&mut b.drawn, true);
            if first || b.now(window, cx) != drawn {
                cx.notify();
            }
        });
        let wide = f32::from(window.viewport_size().width);
        let (margin, middle) = (f32::from(s.margin), f32::from(s.w_field));
        let side = (wide - middle) / 2.;
        let editor = app(cx).read(cx).page == Page::Editor;
        let hints = self.hints(&now, side - margin - CLEAR, window, cx);
        div()
            .relative()
            .size_full()
            .child(h().absolute().left(s.margin).top_0().bottom_0().child(hints))
            .child(h().absolute().left(px(side)).w(s.w_field).top_0().bottom_0().child(self.field.clone()))
            .when(editor, |d| d.child(h().absolute().right(s.margin).top_0().bottom_0().child(self.level.clone())))
    }
}
