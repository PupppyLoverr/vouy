//! The segmented control (4.6), and a row of words of which one is open.

use std::rc::Rc;

use gpui::{App, ElementId, IntoElement, KeyBinding, Pixels, RenderOnce, SharedString, Window, actions, div, prelude::*, px};

use super::{Shown, h, icon, key_focus, nth, outline, presses, tip, tip_delay};
use crate::theme::{BW, R_BTN, R_SEL, Sizes, Theme};

actions!(choices, [ChoicePrev, ChoiceNext]);

/// The key context of a row of choices: Left and Right change the choice there.
const CHOICES: &str = "Choices";

pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("left", ChoicePrev, Some(CHOICES)), KeyBinding::new("right", ChoiceNext, Some(CHOICES))]);
}

/// The choice Left or Right goes to from `on`, among `count`. It stops at the ends.
pub fn step_choice(on: usize, count: usize, by: isize) -> usize {
    (on as isize + by).clamp(0, count.saturating_sub(1) as isize) as usize
}

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One choice of a [`Segmented`] or [`Tabs`].
#[derive(Clone, Default)]
pub struct Choice {
    label: Option<SharedString>,
    icon: Option<SharedString>,
    tip: Option<SharedString>,
    command: Option<&'static str>,
    why: super::Why,
}

/// A choice with a name.
pub fn choice(label: impl Into<SharedString>) -> Choice {
    Choice { label: Some(label.into()), ..Default::default() }
}

/// A choice with only an icon, named by its tip.
pub fn icon_choice(icon: impl Into<SharedString>, tip: impl Into<SharedString>) -> Choice {
    Choice { icon: Some(icon.into()), tip: Some(tip.into()), ..Default::default() }
}

impl Choice {
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// The command that picks this choice, so that its key shows in the tip.
    pub fn command(mut self, id: &'static str) -> Self {
        self.command = Some(id);
        self
    }

    /// This choice alone is off for this reason, which its tip says, or on when there is none. A [`Segmented`] draws it.
    pub fn off(mut self, why: super::Why) -> Self {
        self.why = why;
        self
    }
}

/// Two to four choices in one outline, of which one is chosen. It is never white.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    choices: Vec<Choice>,
    on: usize,
    small: bool,
    wide: bool,
    cells: Option<Pixels>,
    disabled: bool,
    why: super::Why,
    shown: Shown,
    pick: Pick,
}

pub fn segmented(id: impl Into<ElementId>, choices: Vec<Choice>, on: usize, pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Segmented {
    Segmented { id: id.into(), choices, on, small: false, wide: false, cells: None, disabled: false, why: None, shown: Shown::Rest, pick: Rc::new(pick) }
}

impl Segmented {
    /// The cells of one row of a table, each this wide. The names of the choices stand over the table.
    pub fn cells(mut self, width: Pixels) -> Self {
        self.cells = Some(width);
        self
    }

    /// 24 high, for a control that stands inside a row.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Shares the full width between the choices.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// Off without a word. Give the reason with [`Segmented::off`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Off for this reason, or on when there is none.
    pub fn off(mut self, why: super::Why) -> Self {
        self.disabled = why.is_some();
        self.why = why;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Segmented { id, choices, on, small, wide, cells, disabled, why, shown, pick } = self;
        let high = if cells.is_some() { s.h_row } else if small { px(24.) } else { s.h_btn };
        let text = if small { s.label } else { s.body };
        let count = choices.len();
        let (focus, by_key) = key_focus(&id, window, cx);
        let can: Rc<Vec<bool>> = Rc::new(choices.iter().map(|c| c.why.is_none()).collect());
        let step = |by: isize| {
            let (pick, can) = (pick.clone(), can.clone());
            move |window: &mut Window, cx: &mut App| {
                // Over the choices that are off.
                let next = (1..=count as isize).map(|n| step_choice(on, count, by * n)).find(|i| *i != on && can[*i]);
                if let Some(next) = next {
                    pick(next, window, cx);
                }
            }
        };
        let (prev, next) = (step(-1), step(1));
        let delay = tip_delay(cx);
        let known = choices.get(on).and_then(|c| Some((c.tip.clone()?, c.command))).filter(|_| by_key && !disabled);
        let row = h()
            .id(id)
            .children(super::ids::watch())
            .relative()
            .flex_none()
            .h(high)
            .rounded(R_BTN)
            .when(cells.is_none(), |d| d.p(px(2.)).gap(px(2.)).border(BW).border_color(t.line2))
            .when(wide, |d| d.w_full())
            .when(disabled, |d| super::switched_off(d, why, cx))
            .role(gpui::Role::RadioGroup)
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)))
            .children(known.map(|(name, command)| super::key_tip(name, command, window, cx)))
            .when(!disabled, |d| {
                d.key_context(CHOICES).track_focus(&focus).on_action(move |_: &ChoicePrev, window, cx| prev(window, cx)).on_action(move |_: &ChoiceNext, window, cx| next(window, cx))
            });
        row.children(choices.into_iter().enumerate().map(move |(i, c)| {
            let pick = pick.clone();
            let chosen = i == on;
            let disabled = disabled || c.why.is_some();
            let near = shown == Shown::Hover && i == (on + 1) % count.max(1) && !chosen;
            let ink = if chosen { t.text } else { t.dim };
            let ty = if chosen { text.medium() } else { text };
            ty.on(h())
                .id(nth("choice", i as u64))
                .h_full()
                .justify_center()
                .gap(px(6.))
                .px(if c.label.is_some() && !wide { px(10.) } else { px(6.) })
                .rounded(R_SEL)
                .text_color(ink)
                .whitespace_nowrap()
                .role(gpui::Role::RadioButton)
                .aria_selected(chosen)
                .when_some(c.label.clone().or(c.tip.clone()), |d, l| d.aria_label(l))
                .when(wide, |d| d.flex_1().min_w_0())
                .when_some(cells, |d, w| d.w(w).px(px(0.)))
                .when((chosen && cells.is_none()) || near, |d| d.bg(t.raise))
                .when(!chosen && !disabled, |d| d.hover(|s| s.bg(t.raise)).active(|s| s.bg(t.hover)))
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                .when(!disabled, |d| {
                    d.on_click(move |e, window, cx| {
                        if presses(e) {
                            pick(i, window, cx)
                        }
                    })
                })
                .children(c.icon.map(|n| icon(&n, 16., ink)))
                .map(|d| {
                    if cells.is_none() {
                        return d.children(c.label.map(|l| div().min_w_0().truncate().child(l)));
                    }
                    let dot = div().size(px(8.)).rounded_full().bg(t.text);
                    d.child(h().size(px(16.)).justify_center().rounded_full().border(BW).border_color(if chosen { t.text } else { t.line2 }).when(chosen, |d| d.child(dot)))
                })
                .when_some(c.tip.filter(|_| !disabled), |d, text| d.tooltip(tip(text, c.command)).tooltip_show_delay(delay))
                .when(c.why.is_some(), |d| super::switched_off(d, c.why, cx))
        }))
    }
}

/// Words in a row, of which one is open: the parts of a tool, said in its head (4.10). The content belongs to the
/// caller. The left side has its own row of icons, [`super::side_tabs`]; nothing else in the window has tabs.
#[derive(IntoElement)]
pub struct Tabs {
    id: ElementId,
    choices: Vec<Choice>,
    on: usize,
    pick: Pick,
}

pub fn tabs(id: impl Into<ElementId>, choices: Vec<Choice>, on: usize, pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Tabs {
    Tabs { id: id.into(), choices, on, pick: Rc::new(pick) }
}

impl RenderOnce for Tabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Tabs { id, choices, on, pick } = self;
        let count = choices.len();
        let (focus, by_key) = key_focus(&id, window, cx);
        let step = |by: isize| {
            let pick = pick.clone();
            move |window: &mut Window, cx: &mut App| {
                let next = step_choice(on, count, by);
                if next != on {
                    pick(next, window, cx);
                }
            }
        };
        let (prev, next) = (step(-1), step(1));
        h().id(id)
            .children(super::ids::watch())
            .relative()
            .min_w_0()
            .gap(px(2.))
            .role(gpui::Role::TabList)
            .key_context(CHOICES)
            .track_focus(&focus)
            .on_action(move |_: &ChoicePrev, window, cx| prev(window, cx))
            .on_action(move |_: &ChoiceNext, window, cx| next(window, cx))
            .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
            .children(choices.into_iter().enumerate().map(move |(i, c)| {
                let pick = pick.clone();
                let chosen = i == on;
                let ink = if chosen { t.text } else { t.dim };
                let ty = if chosen { s.body.medium() } else { s.body };
                ty.on(h())
                    .id(nth("tab", i as u64))
                    .h(px(24.))
                    .px(px(8.))
                    .gap(px(6.))
                    .min_w_0()
                    .rounded(R_BTN)
                    .text_color(ink)
                    .whitespace_nowrap()
                    .role(gpui::Role::Tab)
                    .aria_selected(chosen)
                    .when(chosen, |d| d.bg(t.raise))
                    .when(!chosen, |d| d.hover(|s| s.bg(t.raise)).active(|s| s.bg(t.hover)))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |e, window, cx| {
                        if presses(e) {
                            pick(i, window, cx)
                        }
                    })
                    .children(c.icon.map(|n| icon(&n, 16., ink)))
                    .children(c.label.map(|l| div().truncate().child(l)))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_and_right_change_the_choice_and_stop_at_the_ends() {
        assert_eq!(step_choice(1, 4, 1), 2);
        assert_eq!(step_choice(1, 4, -1), 0);
        assert_eq!(step_choice(0, 4, -1), 0, "no way round at the first");
        assert_eq!(step_choice(3, 4, 1), 3, "nor at the last");
        assert_eq!(step_choice(0, 0, 1), 0, "an empty row");
        assert_eq!(step_choice(0, 7, 6), 6);
    }
}
