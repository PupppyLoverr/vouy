//! Empty places, a place to drop, the busy mark and a share of work that is done (4.13, 4.14).

use std::time::Duration;

use gpui::AnimationExt as _;
use gpui::{Animation, AnyElement, App, Div, Hsla, IntoElement, SharedString, Transformation, div, percentage, prelude::*, px, relative};

use super::{h, icon, v};
use crate::theme::{BW, BW_SEL, R_FIELD, Sizes, Theme};

/// The setting "Less motion" is kept under this name in the preferences.
pub const LESS_MOTION: &str = "less_motion";

/// True when nothing should move by itself: the system asks for it, or the setting "Less motion" is on.
pub fn less_motion(cx: &App) -> bool {
    cx.reduce_motion() || crate::prefs::get(cx).note::<bool>(LESS_MOTION).unwrap_or(false)
}

/// What an empty list or view shows: one `dim` line that says what will be there, and at most one `Soft` button
/// to fill it ("No looks of your own yet. Save one from Colour.").
pub fn placeholder(text: impl Into<SharedString>, action: Option<AnyElement>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    v().size_full()
        .items_center()
        .justify_center()
        .p(px(16.))
        .gap(px(12.))
        .child(s.body.on(div()).max_w(px(320.)).text_color(t.dim).text_center().child(text.into()))
        .children(action)
}

/// The call of version 0.1.0. It draws what [`placeholder`] draws: the two texts become one line, and the icon is
/// not shown, because an empty place has none.
pub fn empty(_icon: &str, title: impl Into<SharedString>, note: impl Into<SharedString>, action: Option<AnyElement>, cx: &App) -> Div {
    placeholder(one_line(&title.into(), &note.into()), action, cx)
}

/// Two short texts as one: "Nothing is running" and "Long work shows up here." give "Nothing is running. Long work
/// shows up here."
pub fn one_line(title: &str, note: &str) -> String {
    let (title, note) = (title.trim(), note.trim());
    match (title.is_empty(), note.is_empty()) {
        (_, true) => title.to_string(),
        (true, false) => note.to_string(),
        _ if title.ends_with(['.', '?', '!', ':']) => format!("{title} {note}"),
        _ => format!("{title}. {note}"),
    }
}

/// A place to drop footage: `drop` with a dashed edge. While something is dragged over it, pass `over`: the edge
/// becomes a 2 px line in `hand`.
pub fn drop_place(text: impl Into<SharedString>, over: bool, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    let d = s.body.on(h()).justify_center().p(px(16.)).rounded(R_FIELD).bg(t.drop).text_color(t.dim).text_center();
    let d = if over { d.border(BW_SEL).border_color(t.hand) } else { d.border(BW).border_dashed().border_color(t.line2) };
    d.child(text.into())
}

/// The busy mark: a ring of 14 of which a quarter is `text`, one turn in 900 ms. With "Less motion" it does not
/// turn: three dots stand in its place.
pub fn busy(cx: &App) -> AnyElement {
    let t = Theme::get(cx);
    if less_motion(cx) {
        let dot = || div().size(px(2.)).rounded_full().bg(t.text);
        return h().flex_none().size(px(14.)).justify_center().gap(px(2.)).child(dot()).child(dot()).child(dot()).into_any_element();
    }
    div()
        .relative()
        .flex_none()
        .size(px(14.))
        .child(icon("busy-ring", 14., t.line2).absolute().top_0().left_0())
        .child(icon("busy-arc", 14., t.text).absolute().top_0().left_0().with_animation("turn", Animation::new(Duration::from_millis(900)).repeat(), |arc, at| {
            arc.with_transformation(Transformation::rotate(percentage(at)))
        }))
        .into_any_element()
}

/// The name of work that is going on, with the busy mark before it and, once it is known, its share in mono
/// after it ("Finding scenes 42 %").
pub fn busy_line(name: impl Into<SharedString>, share: Option<f32>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.body
        .on(h())
        .gap(px(8.))
        .text_color(t.text)
        .child(busy(cx))
        .child(div().min_w_0().truncate().child(name.into()))
        .children(share.map(|v| s.label.number().on(div()).flex_none().text_color(t.dim).child(percent(v))))
}

/// A share as it is written: a number, a space, the sign.
pub fn percent(share: f32) -> String {
    format!("{:.0} %", (share.clamp(0., 1.) * 100.).floor())
}

/// A line that fills from the left: 2 high, `line2`, the part that is done in `dim`. Without a value it only shows
/// that something is going on. The colour of version 0.1.0 is not used: a state is said in words.
pub fn progress(value: Option<f32>, _color: Hsla, cx: &App) -> impl IntoElement {
    let t = Theme::get(cx);
    let bar = div().h(px(2.)).w_full().rounded_full().bg(t.line2).overflow_hidden();
    match value {
        Some(v) => bar.child(div().h_full().w(relative(v.clamp(0., 1.))).rounded_full().bg(t.dim)).into_any_element(),
        None if less_motion(cx) => bar.child(div().h_full().w(relative(0.3)).rounded_full().bg(t.dim)).into_any_element(),
        None => bar
            .relative()
            .child(div().absolute().h_full().w(relative(0.3)).rounded_full().bg(t.dim).with_animation(
                "progress",
                Animation::new(Duration::from_millis(1400)).repeat().with_easing(gpui::ease_in_out),
                |d, at| d.left(relative(at * 1.3 - 0.3)),
            ))
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_texts_become_one_line() {
        assert_eq!(one_line("Nothing is running", "Long work shows up here."), "Nothing is running. Long work shows up here.");
        assert_eq!(one_line("No looks yet.", "Save one from Colour."), "No looks yet. Save one from Colour.");
        assert_eq!(one_line("No footage", ""), "No footage");
        assert_eq!(one_line("", "Drop files here"), "Drop files here");
    }

    #[test]
    fn a_share_is_written_with_a_space() {
        assert_eq!(percent(0.424), "42 %");
        assert_eq!(percent(1.2), "100 %");
        assert_eq!(percent(0.999), "99 %", "never done before it is done");
    }
}
