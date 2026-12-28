//! Small pieces of layout that the parts of the settings share.

use gpui::{App, Div, IntoElement, SharedString, div, prelude::*, px};

use crate::theme::{Sizes, Theme};
use crate::ui::h;

/// The one column of a part of the settings (6.12): at most 640 wide, with room at both sides for the fill of a row.
pub fn column() -> Div {
    div().w_full().max_w(px(656.)).px(px(8.))
}

/// The title of a section of the settings (6.12), with 32 above it unless it is the first of its page.
pub fn chapter(text: impl Into<SharedString>, first: bool, cx: &App) -> Div {
    Sizes::get(cx).title.on(h()).flex_none().pt(px(if first { 0. } else { 32. })).pb(px(8.)).child(text.into())
}

/// One row of the settings (6.12): a name, one quiet fact and the control at the end.
pub fn line(name: impl Into<SharedString>, fact: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    let fact = fact.into();
    h().w_full()
        .flex_none()
        .min_h(s.h_row)
        .gap(px(12.))
        .child(div().flex_none().max_w_full().truncate().child(name.into()))
        .child(div().flex_1().min_w_0().truncate().text_color(t.faint).child(fact))
        .child(h().flex_none().gap(px(8.)).child(control))
}

/// A sentence in the settings.
pub fn says(text: impl Into<SharedString>, cx: &App) -> Div {
    div().w_full().flex_none().text_color(Theme::get(cx).dim).child(text.into())
}
