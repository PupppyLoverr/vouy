use gpui::{
    AnimationExt, AnyElement, App, Context, Div, ElementId, FontWeight, Pixels, Role, SharedString, SpringAnimation, SpringConfig, Stateful, Toggled, div,
    prelude::*, px, relative,
};

use super::{LINE, Tips, icon, stop};
use crate::theme::Theme;
use crate::workspace::Workspace;

/// Settles in about 140 ms without swinging.
const QUICK: SpringConfig = SpringConfig::new(1800., 85., 1.);

/// A button that is only an icon. Give every one a tooltip.
pub fn tool(id: impl Into<ElementId>, name: &str, on: bool, enabled: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    let button = div()
        .id(id)
        .role(Role::Button)
        .size(px(26.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .when(on, |d| d.bg(t.selected))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(if on { t.selected } else { t.hover })))
        .when(!enabled, |d| d.opacity(0.35))
        .child(icon(name, 14., if on { t.text } else { t.soft }));
    if enabled { stop(button) } else { button }
}

/// A quiet button that is only a word.
pub fn word(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    let label = label.into();
    stop(div().id(id))
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(26.))
        .px(px(9.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(12.5))
        .text_color(if on { t.text } else { t.muted })
        .when(on, |d| d.bg(t.selected))
        .hover(|s| s.bg(if on { t.selected } else { t.hover }).text_color(t.text))
        .child(label)
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, primary: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    let label = label.into();
    stop(div().id(id))
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(30.))
        .px(px(12.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(9.))
        .cursor_pointer()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |d| d.bg(t.accent).text_color(t.on_accent).hover(|s| s.opacity(0.88)))
        .when(!primary, |d| d.bg(t.hover).text_color(t.text).hover(|s| s.bg(t.selected)))
        .child(label)
}

/// No value stands for layers that differ.
pub fn toggle(id: impl Into<ElementId>, on: impl Into<Option<bool>>, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    let on: Option<bool> = on.into();
    let mixed = on.is_none();
    let on = on == Some(true);
    stop(div().id(id))
        .role(Role::Switch)
        .aria_toggled(if mixed { Toggled::Mixed } else { on.into() })
        .w(px(32.))
        .h(px(18.))
        .p(px(2.))
        .flex()
        .flex_none()
        .items_center()
        .when(on, |d| d.justify_end())
        .when(mixed, |d| d.justify_center())
        .rounded_full()
        .cursor_pointer()
        .bg(if on { t.accent } else { t.line_strong })
        .hover(|s| s.opacity(0.9))
        .child(div().size(px(14.)).rounded_full().bg(if on { t.on_accent } else { t.soft }))
}

/// A line with a label at the left and a switch at the right.
pub fn switch(label: &'static str, on: bool, cx: &mut Context<Workspace>, set: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static) -> AnyElement {
    let t = Theme::get(cx);
    div()
        .h(px(LINE))
        .flex()
        .items_center()
        .child(div().flex_1().text_color(t.muted).child(label))
        .child(
            toggle(label, on, cx)
                .aria_label(label)
                .debug_selector(move || format!("switch-{label}"))
                .on_click(cx.listener(move |this, _, _, cx| set(this, cx))),
        )
        .into_any_element()
}

/// The shell of a text or number field. It lights up while it has the keyboard.
pub fn field_box(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(LINE))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(8.))
        .bg(t.field)
        .border_1()
        .border_color(gpui::transparent_black())
        .hover(|s| s.border_color(t.line_strong))
        .child(super::fold::field_ring(8.))
}

/// A search field with its icon.
pub fn search_box(id: impl Into<ElementId>, field: impl IntoElement, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    field_box(id, cx).flex_none().w_full().child(icon("search", 13., t.faint)).child(div().flex_1().min_w_0().child(field))
}

/// A button that shows the current value of a list. Put `on_click` on it to open the list.
pub fn select(id: impl Into<ElementId>, value: impl Into<SharedString>, help: &'static str, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    let value = value.into();
    stop(field_box(id, cx))
        .role(Role::ComboBox)
        .aria_value(value.clone())
        .cursor_pointer()
        .tip(help)
        .child(div().flex_1().min_w_0().truncate().child(value))
        .child(icon("chevron-down", 9., t.faint))
}

/// The track of a segmented control. Fill it with [`segment`].
pub fn segments(cx: &App) -> Div {
    let t = Theme::get(cx);
    div().relative().flex_1().min_w_0().h(px(LINE)).p(px(2.)).flex().rounded(px(8.)).bg(t.field)
}

/// The mark under the chosen one of `count` equal segments. It slides when the choice changes. Put it into the track before the segments.
pub fn knob(id: impl Into<ElementId>, at: Option<usize>, count: usize, round: Pixels, color: gpui::Hsla) -> Option<AnyElement> {
    let (at, part) = (at? as f32, 1. / count.max(1) as f32);
    let slide = SpringAnimation::new(QUICK).to(at);
    let mark = div().absolute().top_0().h_full().w(relative(part)).rounded(round).bg(color);
    let mark = mark.with_spring(id, slide, move |d, at| d.left(relative(at * part)));
    Some(div().absolute().inset(px(2.)).child(mark).into_any_element())
}

/// One choice out of a few that all stay visible.
pub fn segment(id: impl Into<ElementId>, on: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    stop(div().id(id))
        .role(Role::RadioButton)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .flex_1()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(px(12.5))
        .text_color(if on { t.text } else { t.muted })
        .when(on, |d| d.bg(t.selected))
        .hover(|s| s.bg(if on { t.selected } else { t.hover }).text_color(t.text))
}

/// One tab of a panel.
pub fn tab(id: impl Into<ElementId>, label: &'static str, on: bool, cx: &App) -> Stateful<Div> {
    word(id, label, on, cx).role(Role::Tab).aria_selected(on).font_weight(FontWeight::MEDIUM)
}

/// One line of a list: pages, layers, components.
pub fn list_row(id: impl Into<ElementId>, on: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    let color = if on { t.selected } else { t.hover };
    line(id, on, cx).when(on, |d| d.bg(color)).hover(move |s| s.bg(color))
}

/// A line that stands for something on the canvas. It has the colour of the selection there, and a trace of it inside something selected.
pub fn picked_row(id: impl Into<ElementId>, on: bool, within: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    let color = if on {
        t.picked
    } else if within {
        t.picked_soft
    } else {
        t.hover
    };
    line(id, on, cx).when(on || within, |d| d.bg(color)).when(within && !on, |d| d.rounded_none()).hover(move |s| s.bg(if on { t.picked } else { t.hover }))
}

fn line(id: impl Into<ElementId>, on: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    stop(div().id(id))
        .h(px(LINE))
        .w_full()
        .pl(px(8.))
        .pr(px(4.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(12.5))
        .text_color(if on { t.text } else { t.soft })
}

pub fn section_head(title: impl Into<SharedString>, cx: &App) -> Div {
    let t = Theme::get(cx);
    div()
        .h(px(LINE))
        .flex()
        .flex_none()
        .items_center()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.muted)
        .child(div().flex_1().min_w_0().truncate().child(title.into()))
}

/// A titled group of rows in a panel, under a hairline. The title of an empty group is quiet, and a click on the title folds the rows.
/// `head` holds the buttons at the right of the title.
pub fn section(title: &'static str, head: Option<AnyElement>, rows: Vec<AnyElement>, cx: &App) -> AnyElement {
    let t = Theme::get(cx);
    let empty = rows.is_empty();
    let shut = !empty && super::fold::is_shut(title, cx);
    let name = div()
        .id(title)
        .debug_selector(move || format!("fold-{title}"))
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .gap(px(5.))
        .group("fold")
        .child(div().truncate().child(title))
        .when(!empty, |d| {
            let d = stop(d).role(Role::Button).aria_label(title).aria_expanded(!shut);
            let arrow = div().when(!shut, |d| d.opacity(0.).group_hover("fold", |s| s.opacity(1.)));
            d.cursor_pointer()
                .child(arrow.child(icon(if shut { "chevron-right" } else { "chevron-down" }, 9., t.faint)))
                .on_click(move |_, window, cx| super::fold::flip_shut(title, window, cx))
        });
    let line = div()
        .h(px(LINE))
        .flex()
        .flex_none()
        .items_center()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if empty || shut { t.muted } else { t.text })
        .child(name)
        .children(head.filter(|_| !shut));
    div()
        .px(px(12.))
        .pt(px(8.))
        .pb(px(if empty || shut { 8. } else { 14. }))
        .flex()
        .flex_col()
        .gap(px(6.))
        .border_t_1()
        .border_color(t.ring)
        .child(line)
        .children(rows.into_iter().filter(|_| !shut))
        .into_any_element()
}

/// Two equal columns. The second one can end in a button.
pub fn pair(a: AnyElement, b: AnyElement, end: Option<AnyElement>) -> AnyElement {
    let column = |item: AnyElement| div().flex_1().w_0().min_w_0().flex().items_center().child(item);
    div().flex().items_center().gap(px(6.)).child(column(a)).child(column(b).gap(px(4.)).children(end)).into_any_element()
}

/// One control over both columns. It can end in a button.
pub fn wide(item: AnyElement, end: Option<AnyElement>) -> AnyElement {
    div().flex().items_center().gap(px(4.)).child(div().flex_1().min_w_0().flex().child(item)).children(end).into_any_element()
}

/// A small button that adds something a layer does not have yet.
pub fn add_chip(id: &'static str, label: &'static str, help: &'static str, cx: &App) -> Stateful<Div> {
    let t = Theme::get(cx);
    stop(div().id(id))
        .role(Role::Button)
        .tip(help)
        .debug_selector(move || id.into())
        .h(px(26.))
        .pl(px(6.))
        .pr(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .rounded(px(8.))
        .bg(t.field)
        .cursor_pointer()
        .text_color(t.soft)
        .hover(|s| s.bg(t.selected).text_color(t.text))
        .child(icon("plus", 11., t.muted))
        .child(label)
}

/// Controls next to each other in a section.
pub fn row(items: Vec<AnyElement>) -> AnyElement {
    div().flex().items_center().gap(px(6.)).children(items).into_any_element()
}

/// Says why a list is empty and what to do about it.
pub fn empty_state(name: &str, title: &'static str, text: &'static str, cx: &App) -> AnyElement {
    let t = Theme::get(cx);
    div()
        .w_full()
        .px(px(20.))
        .py(px(28.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .text_center()
        .child(icon(name, 20., t.faint))
        .child(div().mt(px(4.)).text_size(px(12.5)).text_color(t.soft).child(title))
        .child(div().text_size(px(12.5)).text_color(t.faint).child(text))
        .into_any_element()
}
