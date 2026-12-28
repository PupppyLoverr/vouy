//! Menus with submenus, keys and checks (4.8). The same [`Item`]s serve the menu button, right-click menus and selects.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Anchor, AnyElement, App, Bounds, Context, Entity, FocusHandle, IntoElement, KeyBinding, Pixels, Render, SharedString, Window, actions, anchored, deferred,
    div, point, prelude::*, px,
};

use super::{Kind, Place, TypeAhead, Why, close_top, h, icon, jump_to, key_cap, measure, nth, open_layer, peak_dot, switched_off, v};
use crate::theme::{self, BW, R_BTN, R_POP, Sizes, Theme};

actions!(menu, [MenuUp, MenuDown, MenuIn, MenuOut, MenuPick, MenuFirst, MenuLast]);

pub(super) fn bind_keys(cx: &mut App) {
    const IN: Option<&str> = Some("Menu");
    super::overlay::bind_close(cx);
    super::overlay::bind_dialog_keys(cx);
    cx.bind_keys([
        KeyBinding::new("up", MenuUp, IN),
        KeyBinding::new("down", MenuDown, IN),
        KeyBinding::new("right", MenuIn, IN),
        KeyBinding::new("left", MenuOut, IN),
        // Enter does the row. Space does not: it plays and stops (3.13).
        KeyBinding::new("enter", MenuPick, IN),
        KeyBinding::new("home", MenuFirst, IN),
        KeyBinding::new("end", MenuLast, IN),
    ]);
}

type Run = Rc<dyn Fn(&mut Window, &mut App)>;

/// One line of a menu.
#[derive(Clone)]
pub enum Item {
    Action(Entry),
    Submenu { label: SharedString, icon: Option<SharedString>, items: Vec<Item> },
    Heading(SharedString),
    Line,
}

#[derive(Clone)]
pub struct Entry {
    label: SharedString,
    icon: Option<SharedString>,
    color: Option<gpui::Hsla>,
    keys: Option<SharedString>,
    note: Option<SharedString>,
    checked: Option<bool>,
    disabled: bool,
    why: Why,
    danger: bool,
    run: Option<Run>,
}

/// A line that does something.
pub fn item(label: impl Into<SharedString>, run: impl Fn(&mut Window, &mut App) + 'static) -> Entry {
    Entry { label: label.into(), icon: None, color: None, keys: None, note: None, checked: None, disabled: false, why: None, danger: false, run: Some(Rc::new(run)) }
}

/// The line of a command, with its icon, key and state.
pub fn command_item(command: &'static str, cx: &App) -> Item {
    let (name, _, checked) = crate::commands::look(command, cx);
    let mut e = item(crate::commands::name(command, cx), move |window, cx| crate::commands::run(command, window, cx));
    e.icon = (!name.is_empty()).then_some(name);
    e.keys = crate::keymap::label(command, cx);
    let mut e = e.off(crate::commands::why(command, cx));
    if crate::commands::is_switch(command, cx) {
        e.checked = Some(checked);
    }
    Item::Action(e)
}

pub fn submenu(label: impl Into<SharedString>, icon: Option<&str>, items: Vec<Item>) -> Item {
    Item::Submenu { label: label.into(), icon: icon.map(|i| SharedString::from(i.to_string())), items }
}

impl Entry {
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A dot in this colour instead of an icon, for labels.
    pub fn dot(mut self, color: gpui::Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// A key to show at the right end, for a line that is no command.
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }

    /// Quiet text at the end of the line.
    pub fn note(mut self, text: impl Into<SharedString>) -> Self {
        self.note = Some(text.into());
        self
    }

    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    /// Off without a word. Give the reason with [`Entry::off`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Off for this reason, which the tip of the line says, or on when there is none.
    pub fn off(mut self, why: Why) -> Self {
        self.disabled = why.is_some();
        self.why = why;
        self
    }

    /// For a line that deletes for good: the `peak` dot stands before it.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

impl From<Entry> for Item {
    fn from(e: Entry) -> Self {
        Item::Action(e)
    }
}

struct Level {
    items: Vec<Item>,
    at: Option<usize>,
    rows: Vec<Rc<Cell<Bounds<Pixels>>>>,
}

impl Level {
    fn new(items: Vec<Item>) -> Self {
        let rows = items.iter().map(|_| Rc::default()).collect();
        Self { items, at: None, rows }
    }

    fn can(&self, i: usize) -> bool {
        match &self.items[i] {
            Item::Action(e) => !e.disabled,
            Item::Submenu { items, .. } => !items.is_empty(),
            _ => false,
        }
    }

    fn name(&self, i: usize) -> &str {
        match &self.items[i] {
            Item::Action(e) => &e.label,
            Item::Submenu { label, .. } => label,
            _ => "",
        }
    }

    /// Up and Down: the next row that can be used, round the ends.
    fn step(&mut self, by: isize) {
        let n = self.items.len() as isize;
        let mut i = self.at.map_or(if by > 0 { -1 } else { n }, |i| i as isize);
        for _ in 0..n {
            i = (i + by).rem_euclid(n);
            if self.can(i as usize) {
                self.at = Some(i as usize);
                return;
            }
        }
    }

    /// Home and End.
    fn edge(&mut self, last: bool) {
        self.at = None;
        self.step(if last { -1 } else { 1 });
    }

    /// Letters: the first row that starts with them.
    fn jump(&mut self, typed: &str) {
        let names: Vec<&str> = (0..self.items.len()).map(|i| self.name(i)).collect();
        if let Some(i) = jump_to(&names, typed, self.at, |i| self.can(i)) {
            self.at = Some(i);
        }
    }
}

/// The menu and the submenus that are open in it, outermost first. The keys act on the innermost.
struct Levels(Vec<Level>);

impl Levels {
    fn last(&mut self) -> &mut Level {
        self.0.last_mut().expect("a menu has a first level")
    }

    /// Right, Enter or the pointer: opens the submenu under the cursor of `level`, if there is one.
    fn enter(&mut self, level: usize, by_key: bool) -> bool {
        let Some(l) = self.0.get(level) else { return false };
        let Some(Item::Submenu { items, .. }) = l.at.and_then(|i| l.items.get(i)) else { return false };
        let mut next = Level::new(items.clone());
        if by_key {
            next.step(1);
        }
        self.0.truncate(level + 1);
        self.0.push(next);
        true
    }

    /// Left: closes the innermost submenu. False when none is open.
    fn out(&mut self) -> bool {
        let inner = self.0.len() > 1;
        if inner {
            self.0.pop();
        }
        inner
    }

    /// Enter: the row under the cursor, if it does something.
    fn picked(&self) -> Option<&Entry> {
        let l = self.0.last()?;
        match l.at.and_then(|i| l.items.get(i)) {
            Some(Item::Action(e)) if !e.disabled => Some(e),
            _ => None,
        }
    }
}

/// A release counts as the choice of the row under it once the pointer has gone this far from where it opened the
/// menu, or after this long. So one drag from a button chooses, and the release of the click that opened a menu
/// under the pointer does not.
const RELEASE_AFTER: (f32, Duration) = (4., Duration::from_millis(350));

fn takes_release(pressed_inside: bool, moved: f32, open_for: Duration) -> bool {
    pressed_inside || moved > RELEASE_AFTER.0 || open_for > RELEASE_AFTER.1
}

/// The other titles of a menu bar: resting on one opens it instead.
#[derive(Clone)]
pub struct Bar {
    pub titles: Vec<Rc<Cell<Bounds<Pixels>>>>,
    pub at: usize,
    pub open: Rc<dyn Fn(usize, &mut Window, &mut App)>,
}

pub struct Menu {
    focus: FocusHandle,
    levels: Levels,
    width: Pixels,
    bar: Option<Bar>,
    typed: TypeAhead,
    opened: (Instant, gpui::Point<Pixels>),
    pressed: bool,
}

/// Opens a menu. One that a key opened has its first line under the cursor.
pub fn open_menu(place: Place, items: Vec<Item>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
    open_menu_with(place, items, px(200.), None, window, cx)
}

pub fn open_menu_with(place: Place, items: Vec<Item>, width: Pixels, bar: Option<Bar>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
    let by_key = window.last_input_was_keyboard();
    let opened = (Instant::now(), window.mouse_position());
    let menu = cx.new(|cx| {
        let mut first = Level::new(items);
        if by_key {
            first.step(1);
        }
        Menu { focus: cx.focus_handle(), levels: Levels(vec![first]), width, bar, typed: TypeAhead::default(), opened, pressed: false }
    });
    let focus = menu.read(cx).focus.clone();
    open_layer(Kind::Menu, place, menu.clone(), focus, window, cx);
    menu
}

/// A menu without a layer around it, with a row under the cursor, for the gallery.
pub(super) fn menu_view(items: Vec<Item>, at: Option<usize>, window: &Window, cx: &mut App) -> Entity<Menu> {
    let opened = (Instant::now(), window.mouse_position());
    cx.new(|cx| {
        let mut first = Level::new(items);
        first.at = at.filter(|&i| first.can(i));
        Menu { focus: cx.focus_handle(), levels: Levels(vec![first]), width: px(200.), bar: None, typed: TypeAhead::default(), opened, pressed: false }
    })
}

impl Menu {
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        self.levels.last().step(by);
        cx.notify();
    }

    fn edge(&mut self, last: bool, cx: &mut Context<Self>) {
        self.levels.last().edge(last);
        cx.notify();
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let depth = self.levels.0.len() - 1;
        if self.levels.enter(depth, true) {
            return cx.notify();
        }
        if let Some(e) = self.levels.picked().cloned() {
            self.run(e, window, cx);
        }
    }

    fn run(&mut self, e: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = e.run.filter(|_| !e.disabled) else { return };
        window.defer(cx, move |window, cx| {
            close_top(window, cx);
            run(window, cx);
        });
    }

    /// The release of a button on a row.
    fn release(&mut self, e: Entry, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let moved = (at - self.opened.1).magnitude() as f32;
        if takes_release(self.pressed, moved, self.opened.0.elapsed()) {
            self.run(e, window, cx);
        }
    }

    fn beside(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.bar.clone() else { return };
        let next = (bar.at as isize + by).rem_euclid(bar.titles.len() as isize) as usize;
        window.defer(cx, move |window, cx| {
            close_top(window, cx);
            (bar.open)(next, window, cx);
        });
    }

    fn inward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let depth = self.levels.0.len() - 1;
        if self.levels.enter(depth, true) {
            cx.notify();
        } else {
            self.beside(1, window, cx);
        }
    }

    fn outward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.levels.out() {
            cx.notify();
        } else {
            self.beside(-1, window, cx);
        }
    }

    fn level(&self, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let l = &self.levels.0[depth];
        let lead = l.items.iter().any(|i| match i {
            Item::Action(e) => e.icon.is_some() || e.checked.is_some() || e.color.is_some() || e.danger,
            Item::Submenu { icon, .. } => icon.is_some(),
            _ => false,
        });
        let rows = l.items.iter().enumerate().map(|(i, item)| {
            let on = l.at == Some(i);
            match item {
                Item::Line => div().flex_none().h(px(1.)).my(px(4.)).bg(t.line).into_any_element(),
                Item::Heading(text) => s.label.on(h()).flex_none().h(s.h_row).px(px(8.)).text_color(t.dim).child(text.clone()).into_any_element(),
                Item::Action(e) => {
                    let (left, right) = (e.clone(), e.clone());
                    self.row(depth, i, on, e.disabled, e.why.clone(), cx)
                        .aria_label(e.label.clone())
                        .when(lead, |d| {
                            d.child(h().w(px(16.)).flex_none().justify_center().map(|d| match (e.checked, e.color, &e.icon) {
                                (Some(true), _, _) => d.child(icon("check", 16., t.text)),
                                (Some(false), _, None) => d,
                                (_, Some(c), _) => d.child(div().size(px(8.)).rounded_full().bg(c)),
                                (_, _, Some(n)) => d.child(icon(n, 16., t.dim)),
                                _ if e.danger => d.child(peak_dot(cx)),
                                _ => d,
                            }))
                        })
                        .child(div().flex_1().min_w_0().truncate().child(e.label.clone()))
                        .children(e.note.clone().map(|n| s.label.on(div()).flex_none().text_color(t.dim).child(n)))
                        .children(e.keys.clone().map(|k| key_cap(k, cx).pl(px(16.))))
                        .on_mouse_up(gpui::MouseButton::Left, cx.listener(move |m, e: &gpui::MouseUpEvent, window, cx| m.release(left.clone(), e.position, window, cx)))
                        .on_mouse_up(gpui::MouseButton::Right, cx.listener(move |m, e: &gpui::MouseUpEvent, window, cx| m.release(right.clone(), e.position, window, cx)))
                        .into_any_element()
                }
                Item::Submenu { label, icon: name, .. } => {
                    let child = (self.levels.0.len() > depth + 1 && on).then(|| self.level(depth + 1, cx));
                    let place = l.rows[i].get();
                    self.row(depth, i, on, false, None, cx)
                        .aria_label(label.clone())
                        .when(lead, |d| d.child(h().w(px(16.)).flex_none().justify_center().children(name.as_ref().map(|n| icon(n, 16., t.dim)))))
                        .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                        .child(icon("chevron-right", 14., t.dim))
                        .on_click(cx.listener(move |m, _, _, cx| {
                            m.levels.enter(depth, false);
                            cx.notify();
                        }))
                        .children(child.map(|c| {
                            deferred(
                                anchored()
                                    .attach(place, Anchor::TopRight)
                                    .anchor(Anchor::TopLeft)
                                    .offset(point(px(2.), px(-5.)))
                                    .snap_to_window_with_margin(gpui::Edges::all(px(8.)))
                                    .child(c),
                            )
                            .with_priority(60 + depth)
                        }))
                        .into_any_element()
                }
            }
        });
        let rows: Vec<_> = rows.collect();
        v().id(nth("menu", depth as u64))
            .occlude()
            .min_w(self.width)
            .max_w(px(440.))
            .max_h(px(620.))
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(R_POP)
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .shadow(t.shadow_pop.boxes())
            .role(gpui::Role::Menu)
            .children(rows)
            .into_any_element()
    }

    fn row(&self, depth: usize, i: usize, on: bool, disabled: bool, why: Why, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        s.body
            .on(h())
            .id(nth("item", i as u64))
            .relative()
            .h(s.h_row)
            .flex_none()
            .px(px(8.))
            .gap(px(8.))
            .rounded(R_BTN)
            .text_color(t.text)
            .role(gpui::Role::MenuItem)
            .when(on && !disabled, |d| d.bg(t.raise))
            .when(disabled, |d| switched_off(d, why, cx))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|m, _, _, _| m.pressed = true))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(|m, _, _, _| m.pressed = true))
            .on_mouse_move(cx.listener(move |m, _, _, cx| {
                let Some(l) = m.levels.0.get_mut(depth) else { return };
                if l.at != Some(i) || m.levels.0.len() > depth + 2 {
                    let l = &mut m.levels.0[depth];
                    l.at = Some(i).filter(|&i| l.can(i));
                    m.levels.0.truncate(depth + 1);
                    m.levels.enter(depth, false);
                    cx.notify();
                }
            }))
            .child(measure(self.levels.0[depth].rows[i].clone()))
    }
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = self.bar.clone();
        div()
            .key_context("Menu")
            .track_focus(&self.focus)
            .font_family(theme::SANS)
            .on_action(cx.listener(|m, _: &MenuUp, _, cx| m.step(-1, cx)))
            .on_action(cx.listener(|m, _: &MenuDown, _, cx| m.step(1, cx)))
            .on_action(cx.listener(|m, _: &MenuFirst, _, cx| m.edge(false, cx)))
            .on_action(cx.listener(|m, _: &MenuLast, _, cx| m.edge(true, cx)))
            .on_action(cx.listener(|m, _: &MenuIn, window, cx| m.inward(window, cx)))
            .on_action(cx.listener(|m, _: &MenuOut, window, cx| m.outward(window, cx)))
            .on_action(cx.listener(|m, _: &MenuPick, window, cx| m.pick(window, cx)))
            .on_key_down(cx.listener(|m, e: &gpui::KeyDownEvent, _, cx| {
                let Some(letters) = TypeAhead::letters(&e.keystroke) else { return };
                let typed = m.typed.push(&letters, Instant::now()).to_string();
                m.levels.last().jump(&typed);
                cx.stop_propagation();
                cx.notify();
            }))
            .when_some(bar, |d, bar| {
                d.child(
                    gpui::canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, cx| {
                                let hit = bar.titles.iter().position(|b| b.get().contains(&e.position));
                                if phase == gpui::DispatchPhase::Capture
                                    && let Some(i) = hit.filter(|&i| i != bar.at)
                                {
                                    close_top(window, cx);
                                    (bar.open)(i, window, cx);
                                    cx.stop_propagation();
                                }
                            })
                        },
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .child(self.level(0, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Levels {
        let nothing = |_: &mut Window, _: &mut App| {};
        Levels(vec![Level::new(vec![
            item("Cut", nothing).into(),
            item("Copy", nothing).disabled(true).into(),
            Item::Line,
            item("Paste", nothing).into(),
            item("Paste settings", nothing).into(),
            submenu("Speed", None, vec![item("Slow", nothing).into(), item("Fast", nothing).into()]),
            Item::Heading("For good".into()),
            item("Delete", nothing).danger().into(),
        ])])
    }

    fn at(m: &Levels) -> Vec<Option<usize>> {
        m.0.iter().map(|l| l.at).collect()
    }

    #[test]
    fn up_and_down_pass_over_rows_that_cannot_be_used() {
        let mut m = menu();
        assert_eq!(at(&m), [None], "a menu the pointer opened has no row under the cursor");
        m.last().step(1);
        assert_eq!(at(&m), [Some(0)]);
        m.last().step(1);
        assert_eq!(at(&m), [Some(3)], "over the row that is off and the divider");
        m.last().step(-1);
        assert_eq!(at(&m), [Some(0)]);
        m.last().step(-1);
        assert_eq!(at(&m), [Some(7)], "up from the first is the last");
        m.last().step(1);
        assert_eq!(at(&m), [Some(0)], "and down from the last the first");
        let mut up = menu();
        up.last().step(-1);
        assert_eq!(at(&up), [Some(7)], "Up in a fresh menu starts at the end");
    }

    #[test]
    fn a_row_takes_its_reason_in_the_place_of_yes_or_no() {
        let nothing = |_: &mut Window, _: &mut App| {};
        let off = item("Ungroup", nothing).off(Some("Select a clip first.".into()));
        assert!(off.disabled && off.why.as_deref() == Some("Select a clip first."));
        let on = off.off(None);
        assert!(!on.disabled && on.why.is_none());
    }

    #[test]
    fn home_and_end_go_to_the_ends() {
        let mut m = menu();
        m.last().at = Some(4);
        m.last().edge(false);
        assert_eq!(at(&m), [Some(0)]);
        m.last().edge(true);
        assert_eq!(at(&m), [Some(7)]);
    }

    #[test]
    fn right_opens_a_submenu_and_left_closes_it() {
        let mut m = menu();
        m.last().at = Some(3);
        assert!(!m.enter(0, true), "Right on a plain row opens nothing");
        m.last().at = Some(5);
        assert!(m.enter(0, true));
        assert_eq!(at(&m), [Some(5), Some(0)], "opened by key: its first row is under the cursor");
        m.last().step(1);
        assert_eq!(at(&m), [Some(5), Some(1)], "the keys act on the submenu now");
        assert!(m.out());
        assert_eq!(at(&m), [Some(5)]);
        assert!(!m.out(), "Left in the menu itself closes nothing");
        // Opened by the pointer, a submenu has no row under the cursor yet.
        assert!(m.enter(0, false));
        assert_eq!(at(&m), [Some(5), None]);
    }

    #[test]
    fn enter_does_the_row_under_the_cursor() {
        let mut m = menu();
        assert!(m.picked().is_none(), "no row, nothing to do");
        m.last().at = Some(3);
        assert_eq!(m.picked().map(|e| e.label.as_ref()), Some("Paste"));
        m.last().at = Some(1);
        assert!(m.picked().is_none(), "a row that is off does nothing");
        m.last().at = Some(5);
        assert!(m.picked().is_none(), "a submenu is opened instead");
        assert!(m.enter(0, true));
        assert_eq!(m.picked().map(|e| e.label.as_ref()), Some("Slow"));
    }

    #[test]
    fn letters_jump_to_the_first_row_that_starts_with_them() {
        let mut m = menu();
        m.last().jump("p");
        assert_eq!(at(&m), [Some(3)]);
        m.last().jump("p");
        assert_eq!(at(&m), [Some(4)], "the same letter again goes to the next");
        m.last().jump("paste s");
        assert_eq!(at(&m), [Some(4)]);
        m.last().jump("co");
        assert_eq!(at(&m), [Some(4)], "Copy is off, so the cursor stays");
        m.last().jump("d");
        assert_eq!(at(&m), [Some(7)]);
        m.last().jump("s");
        assert_eq!(at(&m), [Some(5)]);
        assert!(m.enter(0, true));
        m.last().jump("f");
        assert_eq!(at(&m), [Some(5), Some(1)]);
    }

    #[test]
    fn one_drag_chooses_but_the_click_that_opened_the_menu_does_not() {
        let now = Duration::from_millis(40);
        assert!(!takes_release(false, 0., now), "the release of the click that opened a menu under the pointer");
        assert!(takes_release(false, 30., now), "press on the button, drag to a row, let go");
        assert!(takes_release(false, 0., Duration::from_millis(600)), "a long press and a release where it stands");
        assert!(takes_release(true, 0., now), "an ordinary click on a row");
    }
}
