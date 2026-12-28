//! A value in a row that opens a menu of its choices, with a search field when the list is long (4.8).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    App, Bounds, Context, ElementId, Entity, Focusable, IntoElement, Pixels, Render, RenderOnce, SharedString, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};

use super::{
    InputEvent, Kind, PickDown, PickEnter, PickUp, Place, Shown, TextInput, TypeAhead, Why, close_top, control_context, h, icon, jump_to, key_focus, measure, nth,
    open_layer, outline, presses, scrollbar, search_field, switched_off, v,
};
use crate::theme::{BW, R_BTN, R_POP, Sizes, Theme};

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One line of a [`Select`].
#[derive(Clone, Default)]
pub struct Choose {
    pub label: SharedString,
    /// Lines with the same group stand together under its name.
    pub group: Option<SharedString>,
    pub note: Option<SharedString>,
    pub icon: Option<SharedString>,
}

impl<T: Into<SharedString>> From<T> for Choose {
    fn from(label: T) -> Self {
        Choose { label: label.into(), ..Default::default() }
    }
}

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    choices: Rc<Vec<Choose>>,
    on: Option<usize>,
    placeholder: SharedString,
    wide: bool,
    small: bool,
    disabled: bool,
    why: Why,
    mixed: bool,
    shown: Shown,
    pick: Pick,
}

/// `pick` gets the index in `choices`. The chosen one has a check in the menu.
pub fn select(id: impl Into<ElementId>, choices: Vec<Choose>, on: Option<usize>, pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Select {
    Select {
        id: id.into(),
        choices: Rc::new(choices),
        on,
        placeholder: "Choose".into(),
        wide: false,
        small: false,
        disabled: false,
        why: None,
        mixed: false,
        shown: Shown::Rest,
        pick: Rc::new(pick),
    }
}

impl Select {
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Off without a word. Give the reason with [`Select::off`].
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

    /// Reads "Mixed": several selected things do not share the value.
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Select { id, choices, on, placeholder, wide, small, disabled, why, mixed, shown, pick } = self;
        let chosen = on.and_then(|i| choices.get(i)).cloned().filter(|_| !mixed);
        let place = window.use_keyed_state((id.clone(), "place"), cx, |_, _| Rc::new(Cell::new(Bounds::default()))).read(cx).clone();
        let (focus, by_key) = key_focus(&id, window, cx);
        let text = if small { s.label } else { s.body };
        let label = if mixed { "Mixed".into() } else { chosen.as_ref().map_or(placeholder, |c| c.label.clone()) };
        let weak = mixed || chosen.is_none();
        let open: Rc<dyn Fn(&mut Window, &mut App)> = {
            let place = place.clone();
            Rc::new(move |window, cx| {
                let at = place.get();
                open_picker(Place::Below(at), choices.clone(), on, at.size.width.max(px(180.)), pick.clone(), window, cx)
            })
        };
        let (press, enter) = (open.clone(), open);
        let el = text
            .on(h())
            .id(id)
            .relative()
            .h(if small || s.small { px(22.) } else { px(24.) })
            .min_w_0()
            .px(px(6.))
            .gap(px(6.))
            .rounded(R_BTN)
            .text_color(if weak { t.dim } else { t.text })
            .map(|d| if wide { d.w_full().bg(t.raise) } else { d.flex_none() })
            .role(gpui::Role::ComboBox)
            .children(chosen.and_then(|c| c.icon).map(|n| icon(&n, 16., t.dim)))
            .child(div().flex_1().min_w_0().truncate().when(!wide, |d| d.text_right()).child(label))
            .child(icon("chevron-down", 14., t.dim))
            .child(measure(place))
            .when(matches!(shown, Shown::Hover), |d| d.bg(if wide { t.hover } else { t.raise }))
            .when(shown == Shown::Pressed, |d| d.bg(t.hover))
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)));
        if disabled {
            return switched_off(el, why, cx);
        }
        el.hover(|s| s.bg(if wide { t.hover } else { t.raise }))
            .active(|s| s.bg(t.hover))
            .key_context(control_context())
            .track_focus(&focus)
            // The menu opens on the press, so that one drag chooses from it.
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                press(window, cx);
            })
            .on_click(move |e, window, cx| {
                cx.stop_propagation();
                if matches!(e, gpui::ClickEvent::Keyboard(_)) && presses(e) {
                    enter(window, cx);
                }
            })
    }
}

/// Opens a list to pick from next to anything.
pub fn open_picker(place: Place, choices: Rc<Vec<Choose>>, on: Option<usize>, width: Pixels, pick: Pick, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Picker::new(choices, on, width, pick, window, cx));
    let focus = view.read(cx).input.focus_handle(cx);
    open_layer(Kind::Menu, place, view, focus, window, cx);
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Group(usize),
    Choice(usize),
}

struct Picker {
    typed: TypeAhead,
    opened: (Instant, gpui::Point<Pixels>),
    pressed: bool,
    input: Entity<TextInput>,
    choices: Rc<Vec<Choose>>,
    on: Option<usize>,
    rows: Vec<Row>,
    at: usize,
    width: Pixels,
    search: bool,
    pick: Pick,
    scroll: UniformListScrollHandle,
}

impl Picker {
    fn new(choices: Rc<Vec<Choose>>, on: Option<usize>, width: Pixels, pick: Pick, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Search", cx));
        cx.subscribe_in(&input, window, |p, input, e: &InputEvent, _, cx| {
            if *e != InputEvent::Changed {
                return;
            }
            if p.search {
                p.filter(cx);
                p.at = p.rows.iter().position(|r| matches!(r, Row::Choice(_))).unwrap_or(0);
                return p.show();
            }
            // A short list has no field to search in: letters jump to the first name that starts with them.
            let letters = input.read(cx).text().to_string();
            if letters.is_empty() {
                return;
            }
            input.update(cx, |i, cx| i.clear(cx));
            let typed = p.typed.push(&letters, Instant::now()).to_string();
            let names: Vec<&str> = p.rows.iter().map(|r| if let Row::Choice(i) = r { p.choices[*i].label.as_ref() } else { "" }).collect();
            if let Some(row) = jump_to(&names, &typed, Some(p.at), |row| matches!(p.rows[row], Row::Choice(_))) {
                p.at = row;
                p.show();
                cx.notify();
            }
        })
        .detach();
        let search = choices.len() > 9;
        let opened = (Instant::now(), window.mouse_position());
        let mut p = Self {
            typed: TypeAhead::default(),
            opened,
            pressed: false,
            input,
            choices,
            on,
            rows: vec![],
            at: 0,
            width,
            search,
            pick,
            scroll: UniformListScrollHandle::new(),
        };
        p.filter(cx);
        p.at = p
            .rows
            .iter()
            .position(|r| on.is_some_and(|i| *r == Row::Choice(i)))
            .or_else(|| p.rows.iter().position(|r| matches!(r, Row::Choice(_))))
            .unwrap_or(0);
        p.show();
        p
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let words: Vec<String> = self.input.read(cx).text().to_lowercase().split_whitespace().map(str::to_string).collect();
        self.rows.clear();
        let mut group = None;
        for (i, c) in self.choices.iter().enumerate() {
            let text = format!("{} {}", c.label, c.group.as_deref().unwrap_or("")).to_lowercase();
            if !words.iter().all(|w| text.contains(w.as_str())) {
                continue;
            }
            if c.group.is_some() && c.group != group {
                group = c.group.clone();
                self.rows.push(Row::Group(i));
            }
            self.rows.push(Row::Choice(i));
        }
        cx.notify();
    }

    fn show(&self) {
        self.scroll.scroll_to_item(self.at, gpui::ScrollStrategy::Center);
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.rows.len() as isize;
        for _ in 0..n {
            self.at = (self.at as isize + by).rem_euclid(n) as usize;
            if matches!(self.rows[self.at], Row::Choice(_)) {
                break;
            }
        }
        self.show();
        cx.notify();
    }

    fn take(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Row::Choice(i)) = self.rows.get(row).copied() else { return };
        let pick = self.pick.clone();
        window.defer(cx, move |window, cx| {
            close_top(window, cx);
            pick(i, window, cx);
        });
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let n = self.rows.len();
        let row_h = s.h_row;
        // A longer list ends on half a row, so that it shows that it goes on.
        let height = row_h * if n > 11 { 10.5 } else { n.max(1) as f32 };
        let lead = self.choices.iter().any(|c| c.icon.is_some());
        let list = uniform_list(
            "choices",
            n,
            cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|row| match p.rows[row] {
                        Row::Group(i) => s.label.on(h()).id(nth("group", row as u64)).h(row_h).px(px(8.)).text_color(t.dim).child(p.choices[i].group.clone().unwrap_or_default()),
                        Row::Choice(i) => {
                            let c = p.choices[i].clone();
                            s.body
                                .on(h())
                                .id(nth("choice", row as u64))
                                .h(row_h)
                                .w_full()
                                .px(px(8.))
                                .gap(px(8.))
                                .rounded(R_BTN)
                                .when(row == p.at, |d| d.bg(t.raise))
                                .on_mouse_move(cx.listener(move |p, _, _, cx| {
                                    if p.at != row {
                                        p.at = row;
                                        cx.notify();
                                    }
                                }))
                                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|p, _, _, _| p.pressed = true))
                                // The release on a row is the choice, also the one that ends the press which opened the list.
                                .on_mouse_up(
                                    gpui::MouseButton::Left,
                                    cx.listener(move |p, e: &gpui::MouseUpEvent, window, cx| {
                                        let moved = (e.position - p.opened.1).magnitude() as f32;
                                        if p.pressed || moved > 4. || p.opened.0.elapsed().as_millis() > 350 {
                                            p.take(row, window, cx);
                                        }
                                    }),
                                )
                                .when(lead, |d| d.child(h().w(px(16.)).flex_none().children(c.icon.map(|n| icon(&n, 16., t.dim)))))
                                .child(div().flex_1().min_w_0().truncate().child(c.label))
                                .children(c.note.map(|n| s.label.on(div()).flex_none().text_color(t.dim).child(n)))
                                .when(p.on == Some(i), |d| d.child(icon("check", 16., t.text)))
                        }
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        v().key_context("Picker")
            .occlude()
            .w(self.width)
            .p(px(4.))
            .gap(px(4.))
            .rounded(R_POP)
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .shadow(t.shadow_pop.boxes())
            .text_color(t.text)
            .on_action(cx.listener(|p, _: &PickUp, _, cx| p.step(-1, cx)))
            .on_action(cx.listener(|p, _: &PickDown, _, cx| p.step(1, cx)))
            .on_action(cx.listener(|p, _: &PickEnter, window, cx| p.take(p.at, window, cx)))
            // The field keeps the keyboard also when it is not shown, so that the arrows and letters always work.
            .child(if self.search { div().child(search_field(&self.input).side()) } else { div().h_0().overflow_hidden().child(self.input.clone()) })
            .child(if n == 0 {
                s.body.on(div()).p(px(8.)).text_color(t.dim).child("Nothing found").into_any_element()
            } else {
                let bar = self.scroll.0.borrow().base_handle.clone();
                div().relative().h(height).child(list).child(scrollbar("bar", &bar, false)).into_any_element()
            })
    }
}
