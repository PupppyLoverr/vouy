//! The row of icon tabs of the left side (3.6, 4.18). Tabs exist in this one place only.

use std::rc::Rc;

use gpui::{App, Div, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use super::tabs::{ChoiceNext, ChoicePrev, step_choice};
use super::{Shown, h, icon, key_focus, nth, outline, presses, tip, tip_delay};
use crate::theme::{R_BTN, Sizes, Theme};

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One tab: an icon, the name of its list for the tip, and the command whose key the tip shows.
#[derive(Clone)]
pub struct SideTab {
    icon: SharedString,
    name: SharedString,
    command: Option<&'static str>,
}

pub fn side_tab(icon: impl Into<SharedString>, name: impl Into<SharedString>) -> SideTab {
    SideTab { icon: icon.into(), name: name.into(), command: None }
}

impl SideTab {
    /// The command that opens this list, so that its key shows in the tip ("Titles  Ctrl 2").
    pub fn command(mut self, id: &'static str) -> Self {
        self.command = Some(id);
        self
    }
}

/// The tabs of the left side, each `h-btn` high and 28 wide (24 in the small set). The open one is `raise` with a
/// `text` icon. Left and Right move between them while the row has the focus.
#[derive(IntoElement)]
pub struct SideTabs {
    id: ElementId,
    tabs: Vec<SideTab>,
    on: Option<usize>,
    shown: Shown,
    pick: Pick,
}

/// `on` is the open tab, or `None` while no list is open. `pick` gets the tab that was clicked, also when it is the
/// open one: the key of the open list closes the side, and so may a click.
pub fn side_tabs(id: impl Into<ElementId>, tabs: Vec<SideTab>, on: impl Into<Option<usize>>, pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> SideTabs {
    SideTabs { id: id.into(), tabs, on: on.into(), shown: Shown::Rest, pick: Rc::new(pick) }
}

impl SideTabs {
    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }
}

/// The width of one tab, and of the pin after the tabs.
pub fn side_tab_width(cx: &App) -> gpui::Pixels {
    if Sizes::get(cx).small { px(24.) } else { px(28.) }
}

impl RenderOnce for SideTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let SideTabs { id, tabs, on, shown, pick } = self;
        let (count, wide, delay) = (tabs.len(), side_tab_width(cx), tip_delay(cx));
        let (focus, by_key) = key_focus(&id, window, cx);
        let step = |by: isize| {
            let pick = pick.clone();
            move |window: &mut Window, cx: &mut App| {
                let next = step_choice(on.unwrap_or(0), count, by);
                if Some(next) != on {
                    pick(next, window, cx);
                }
            }
        };
        let (prev, next) = (step(-1), step(1));
        let ring = (by_key || shown == Shown::Focus).then(|| outline(R_BTN, window, cx));
        let mut ring = ring.map(IntoElement::into_any_element);
        let known = tabs.get(on.unwrap_or(0)).map(|tab| (tab.name.clone(), tab.command)).filter(|_| by_key);
        let mut known = known.map(|(name, command)| super::key_tip(name, command, window, cx));
        h().id(id)
            .children(super::ids::watch())
            .flex_none()
            .role(gpui::Role::TabList)
            .key_context("Choices")
            .track_focus(&focus)
            .on_action(move |_: &ChoicePrev, window, cx| prev(window, cx))
            .on_action(move |_: &ChoiceNext, window, cx| next(window, cx))
            .children(tabs.into_iter().enumerate().map(move |(i, tab)| {
                let pick = pick.clone();
                let open = on == Some(i);
                let near = shown == Shown::Hover && !open && i == on.map_or(0, |o| (o + 1) % count.max(1));
                h().id(nth("side-tab", i as u64))
                    .relative()
                    .flex_none()
                    .w(wide)
                    .h(s.h_btn)
                    .justify_center()
                    .rounded(R_BTN)
                    .role(gpui::Role::Tab)
                    .aria_selected(open)
                    .aria_label(tab.name.clone())
                    .when(open, |d| d.bg(t.raise))
                    .when(near, |d| d.bg(t.hover))
                    .when(!open, |d| d.hover(|s| s.bg(t.hover)))
                    .active(|s| s.bg(t.hover).pt(px(2.)))
                    .child(icon(&tab.icon, f32::from(s.icon_sm), if open { t.text } else { t.dim }))
                    // The outline goes round the open tab, or round the first one while no list is open.
                    .when(i == on.unwrap_or(0), |d| d.children(ring.take()).children(known.take()))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |e, window, cx| {
                        if presses(e) {
                            pick(i, window, cx)
                        }
                    })
                    .tooltip(tip(tab.name, tab.command))
                    .tooltip_show_delay(delay)
            }))
    }
}

/// The name of the open list with the count of what it shows now ("Footage 64"). It stands on a line of its
/// own under the tabs, 22 high (3.6).
pub fn side_title(name: impl Into<SharedString>, count: Option<usize>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    h().h(s.title.line)
        .min_w_0()
        .gap(px(6.))
        .child(s.title.on(div()).flex_none().whitespace_nowrap().text_color(t.text).child(name.into()))
        .children(count.map(|n| s.label.number().on(div()).flex_none().text_color(t.faint).child(n.to_string())))
}

/// True where the name of the list has to stand under the tabs: the side is narrower than 300.
pub fn side_title_below(side_width: gpui::Pixels) -> bool {
    side_width < px(300.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_stands_under_the_tabs_in_a_narrow_side() {
        let (n, small) = (Sizes::NORMAL, Sizes::SMALL);
        assert!(side_title_below(n.w_side_min) && side_title_below(small.w_side_min));
        assert!(!side_title_below(n.w_side_max));
        // Seven tabs and the pin fit the least width of a side in both sets.
        assert!(px(28.) * 8. <= n.w_side_min && px(24.) * 8. <= small.w_side_min);
    }
}
