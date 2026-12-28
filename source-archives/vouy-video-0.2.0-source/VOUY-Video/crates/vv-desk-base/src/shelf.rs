//! What the lists of the left side and the library share: where each thing stands, so that only what is seen is made,
//! the search field, and the keys of a list (3.6, 4.4).

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, Focusable, Global, Hsla, IntoElement, KeyContext, MouseButton, Pixels, Render, SharedString, Stateful, Subscription,
    WeakEntity, Window, canvas, div, point, prelude::*, px,
};

use crate::commands::Do;
use crate::registry;
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{GRID, GridMove, GridOpen, InputEvent, PickDown, PickEnter, Scroller, TextInput, TypeAhead, jump_to, h, scroll_area, search_field, v};

/// The names in the key context of a list under which stands what Enter and Space do there.
pub const ENTER_DOES: &str = "enter";
pub const SPACE_DOES: &str = "space";

/// A list that holds this many things, or fewer, has no search field.
pub const FEW: usize = 12;

/// How far rows and the outline of a chosen card reach out of the column at each side, and the room above the first thing.
const OUT: f32 = 8.;
const TOP: f32 = 4.;
/// And below the last, and below the thing that an arrow key goes to.
const BELOW: f32 = 12.;

/// Whether a list of so many things has a search field. While a word is in it, it stays.
pub fn has_search(holds: usize, searching: bool) -> bool {
    holds > FEW || searching
}

/// The search fields of lists and tools, by their ids.
#[derive(Default)]
struct Searches(HashMap<&'static str, WeakEntity<TextInput>>);
impl Global for Searches {}

/// Names the search field of a list or a tool, so that the key of the search finds it while that list or tool is open.
pub fn search_of(place: &'static str, input: &Entity<TextInput>, cx: &mut App) {
    cx.default_global::<Searches>().0.insert(place, input.downgrade());
}

fn caret_to(place: &str, window: &mut Window, cx: &mut App) -> bool {
    let Some(input) = cx.try_global::<Searches>().and_then(|s| s.0.get(place)?.upgrade()) else { return false };
    input.update(cx, |i, cx| i.focus_all(window, cx));
    window.refresh();
    true
}

/// The key of the search: the field of the open tool if it has one, otherwise that of the left side (6.0). A list
/// without a search leads to footage.
pub fn focus_search(window: &mut Window, cx: &mut App) {
    let f = &app(cx).read(cx).frame;
    let (tool, list, open) = (f.tool.clone(), f.list.clone(), f.left);
    if tool.is_some_and(|t| caret_to(&t, window, cx)) || open && caret_to(&list, window, cx) {
        return;
    }
    fn go(list: SharedString, window: &mut Window, cx: &mut App) {
        app(cx).update(cx, |s, cx| s.show_list(&list, cx));
        // A list is made when the side is drawn with it.
        window.on_next_frame(move |window, cx| {
            if !caret_to(&list, window, cx) && list != "footage" {
                go("footage".into(), window, cx);
            }
        });
    }
    go(list, window, cx);
}

/// The room one line of a list takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Take {
    /// The label line of a section.
    Head,
    /// A line of its own, this high.
    Line(f32),
    /// A row, this high. Its surface reaches a little out of the column, so that its words stand under those of the head.
    Row(f32),
    /// A card. Cards that follow each other share a line.
    Card,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    pub width: f32,
    pub columns: usize,
    /// Between two cards beside each other, and between two lines of cards.
    pub gap: f32,
    pub under: f32,
    /// The height of a card.
    pub card: f32,
    pub head: f32,
    /// Above the label line of a section.
    pub air: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Where everything in a list stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flow {
    pub spots: Vec<Spot>,
    pub tall: f32,
}

impl Flow {
    pub fn new(things: impl IntoIterator<Item = Take>, m: &Measures) -> Self {
        let columns = m.columns.max(1);
        let wide = ((m.width - m.gap * (columns - 1) as f32) / columns as f32).max(0.).floor();
        let (mut spots, mut y, mut column) = (vec![], TOP, 0);
        for t in things {
            if column > 0 && (t != Take::Card || column == columns) {
                (y, column) = (y + m.card + m.under, 0);
            }
            match t {
                Take::Head => {
                    y += if y > TOP { m.air } else { 0. };
                    spots.push(Spot { x: 0., y, w: m.width, h: m.head });
                    y += m.head;
                }
                Take::Line(h) => {
                    spots.push(Spot { x: 0., y, w: m.width, h });
                    y += h;
                }
                Take::Row(h) => {
                    spots.push(Spot { x: -OUT, y, w: m.width + 2. * OUT, h });
                    y += h;
                }
                Take::Card => {
                    spots.push(Spot { x: column as f32 * (wide + m.gap), y, w: wide, h: m.card });
                    column += 1;
                }
            }
        }
        Self { spots, tall: y + if column > 0 { m.card } else { 0. } }
    }

    /// A thing with the room below it that keeps it clear of the edge, where a list that goes on fades.
    pub fn clear(&self, i: usize) -> Option<Spot> {
        self.spots.get(i).map(|s| Spot { h: s.h + BELOW, ..*s })
    }

    /// The things between two heights.
    pub fn seen(&self, top: f32, bottom: f32) -> Range<usize> {
        let from = self.spots.partition_point(|s| s.y + s.h <= top);
        let to = self.spots.partition_point(|s| s.y < bottom);
        from..to.max(from)
    }

    /// Where an arrow key leads from a place. `can` says on which things the cursor stands.
    pub fn step(&self, at: usize, dx: isize, dy: isize, can: impl Fn(usize) -> bool) -> Option<usize> {
        let here = *self.spots.get(at)?;
        if dx != 0 {
            let to = at.checked_add_signed(dx).filter(|i| *i < self.spots.len() && can(*i))?;
            return Some(to);
        }
        // The nearest thing on the next line that has one.
        let next = |i: &usize| can(*i) && if dy > 0 { self.spots[*i].y > here.y } else { self.spots[*i].y < here.y };
        let line = if dy > 0 { (at..self.spots.len()).find(next)? } else { (0..at).rev().find(next)? };
        let y = self.spots[line].y;
        let near = |i: usize| (self.spots[i].x - here.x).abs();
        (0..self.spots.len()).filter(|i| self.spots[*i].y == y && can(*i)).min_by(|a, b| near(*a).total_cmp(&near(*b)))
    }
}

/// The offset that shows a thing in a list that is scrolled to `offset` (as gpui counts it: zero and below).
pub fn offset_for(s: Spot, view: f32, offset: f32) -> f32 {
    if s.y < -offset {
        -s.y
    } else if s.y + s.h > view - offset {
        view - s.y - s.h
    } else {
        offset
    }
}

/// The parts every list has.
pub struct Desk {
    /// Its id in the frame. A tool that is a list has none.
    pub list: Option<&'static str>,
    /// What `AppState::area` says while the list was used last. "media" for files, since commands ask for it.
    pub area: &'static str,
    pub focus: FocusHandle,
    pub search: Entity<TextInput>,
    pub scroller: Scroller,
    pub width: Rc<Cell<f32>>,
    typed: TypeAhead,
    /// It was opened a moment ago and has not been drawn since.
    fresh: bool,
    open: bool,
    _keys: Subscription,
}

/// A list that takes keys. `i` counts the lines of its [`Flow`].
pub trait Shelf: Render + Sized {
    fn desk(&mut self) -> &mut Desk;
    fn flow(&self) -> &Flow;
    /// Whether the cursor stands on it: label lines of sections are passed over.
    fn stands(&self, i: usize) -> bool;
    fn name(&self, i: usize) -> String;
    /// The thing that is chosen.
    fn at(&self, cx: &App) -> Option<usize>;
    /// `more` adds everything from the thing that was chosen before.
    fn choose(&mut self, i: usize, more: bool, window: &mut Window, cx: &mut Context<Self>);
    /// Enter: puts the chosen thing in the film.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// What Enter does with the chosen thing, for the hint of the bottom line: "add at the playhead", "go there". `None` while it does
    /// nothing.
    fn enter_does(&self, cx: &App) -> Option<&'static str> {
        self.at(cx).map(|_| "add at the playhead")
    }
    /// The same for Space.
    fn space_does(&self, cx: &App) -> Option<&'static str> {
        self.at(cx).map(|_| "try it")
    }
    /// Space: plays it in the picture, or stops.
    fn try_it(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn searched(&mut self, cx: &mut Context<Self>);
    /// Left or Right at the end of a line. True when another column took it.
    fn aside(&mut self, _dx: isize, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }
    /// What scrolls the lines of [`Shelf::flow`].
    fn scroller(&mut self) -> Scroller {
        self.desk().scroller.clone()
    }
    /// What stands at the right of the search field: one or two icon buttons.
    fn beside_search(&mut self, _: &mut Context<Self>) -> Option<AnyElement> {
        None
    }
    /// A command that means something else here. True when it was taken.
    fn takes(&mut self, _command: &'static str, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }
}

impl Desk {
    /// `search` is the word in the empty search field: "Search footage".
    pub fn new<T: Shelf>(list: Option<&'static str>, search: &'static str, window: &mut Window, cx: &mut Context<T>) -> Self {
        let input = cx.new(|cx| TextInput::new(search, cx));
        cx.subscribe(&input, |t: &mut T, _, e: &InputEvent, cx| {
            if *e == InputEvent::Changed {
                t.desk().scroller.handle.set_offset(point(px(0.), px(0.)));
                t.searched(cx);
            }
        })
        .detach();
        let focus = cx.focus_handle();
        let me = cx.weak_entity();
        let (on, handle) = (focus.clone(), window.window_handle());
        // Letters are commands in the timeline. While a list has the focus they jump to a name in it.
        let keys = cx.intercept_keystrokes(move |e, window, cx| {
            if window.window_handle() != handle || !on.is_focused(window) || e.keystroke.modifiers.modified() {
                return;
            }
            let Some(letters) = TypeAhead::letters(&e.keystroke).filter(|l| l.chars().all(char::is_alphanumeric)) else { return };
            me.update(cx, |t, cx| t.jump(&letters, window, cx)).ok();
            cx.stop_propagation();
        });
        if let Some(id) = list {
            search_of(id, &input, cx);
            cx.observe(&app(cx), move |t: &mut T, s, cx| {
                let f = &s.read(cx).frame;
                let open = f.left && f.list == id;
                let d = t.desk();
                d.fresh |= open && !d.open;
                d.open = open;
            })
            .detach();
        }
        // Until it was drawn once, the width comes from the frame.
        let width = crate::layout::now(cx).left.map_or(224., |r| r.w);
        Self { list, area: "lists", focus, search: input, scroller: Scroller::new(), width: Rc::new(Cell::new(width)), typed: TypeAhead::default(), fresh: true, open: true, _keys: keys }
    }

    pub fn words(&self, cx: &App) -> String {
        self.search.read(cx).text().trim().to_string()
    }

    /// Call it first when the list is drawn: a list that was opened with its key takes the keys that follow, but not one
    /// that came with a tool. True when it was opened since it was drawn last.
    pub fn drawn(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let fresh = std::mem::take(&mut self.fresh);
        if fresh && self.list.is_some() && app(cx).read(cx).frame.asked && window.last_input_was_keyboard() {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| {
                // The whole window has the keys at rest. Only what is inside the list keeps them, such as its search field.
                if window.focused(cx).is_none_or(|f| !focus.contains(&f, window)) {
                    window.focus(&focus, cx);
                }
            });
        }
        fresh
    }
}

trait Hand: Shelf {
    fn jump(&mut self, letters: &str, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.desk().typed.push(letters, Instant::now()).to_string();
        let names: Vec<String> = (0..self.flow().spots.len()).map(|i| self.name(i)).collect();
        let to = jump_to(&names, &typed, self.at(cx), |i| self.stands(i));
        if let Some(i) = to {
            self.go(i, false, window, cx);
        }
    }

    /// Chooses a thing and shows it.
    fn go(&mut self, i: usize, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(i, more, window, cx);
        let Some(spot) = self.flow().clear(i) else { return };
        let handle = self.scroller().handle;
        let (view, now) = (f32::from(handle.bounds().size.height), handle.offset());
        // The first thing brings the label line above it along.
        let spot = if (0..i).any(|k| self.stands(k)) { spot } else { Spot { h: spot.y + spot.h, y: 0., ..spot } };
        handle.set_offset(point(now.x, px(offset_for(spot, view, now.y.into()))));
        cx.notify();
    }

    fn first(&self) -> Option<usize> {
        (0..self.flow().spots.len()).find(|i| self.stands(*i))
    }

    fn last(&self) -> Option<usize> {
        (0..self.flow().spots.len()).rev().find(|i| self.stands(*i))
    }

    /// From the search field down to what it found.
    fn enter_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.first() else { return };
        window.focus(&self.desk().focus.clone(), cx);
        self.go(i, false, window, cx);
    }
}

impl<T: Shelf> Hand for T {}

/// A list with its keys: the search field when it holds more than a few things, then `body`.
pub fn frame<T: Shelf>(me: &mut T, holds: usize, body: AnyElement, window: &Window, cx: &mut Context<T>) -> Stateful<Div> {
    let s = *Sizes::get(cx);
    let beside = me.beside_search(cx);
    let d = me.desk();
    let searching = !d.words(cx).is_empty() || d.search.focus_handle(cx).is_focused(window);
    let field = has_search(holds, searching).then(|| {
        h().flex_none()
            .gap(px(4.))
            .pb(px(12. - TOP))
            .key_context("Picker")
            .on_action(cx.listener(|t: &mut T, _: &PickDown, window, cx| t.enter_results(window, cx)))
            .on_action(cx.listener(|t: &mut T, _: &PickEnter, window, cx| t.enter_results(window, cx)))
            .child(div().flex_1().min_w_0().child(search_field(&d.search).side().command("view.search_media")))
            .children(beside)
    });
    keyed(me, cx).size_full().flex().flex_col().text_size(s.body.size).children(field).child(div().flex_1().min_h_0().child(body))
}

/// A box that is the keyboard's place for a list.
pub fn keyed<T: Shelf>(me: &mut T, cx: &mut Context<T>) -> Stateful<Div> {
    let area = me.desk().area;
    let list = me.desk().list;
    let name = registry::lists(cx).into_iter().find(|l| Some(l.id) == list).map_or("Library", |l| l.name);
    let mut context = KeyContext::default();
    context.add(GRID);
    // The bottom line reads what its keys do from here.
    for (key, does) in [(ENTER_DOES, me.enter_does(cx)), (SPACE_DOES, me.space_does(cx))] {
        context.set(key, does.unwrap_or_default());
    }
    v().id("shelf")
        .role(gpui::Role::List)
        .aria_label(name)
        .track_focus(&me.desk().focus)
        .key_context(context)
        .on_action(cx.listener(|t: &mut T, m: &GridMove, window, cx| {
            let to = match t.at(cx) {
                Some(i) => {
                    let to = t.flow().step(i, m.0, m.1, |i| t.stands(i));
                    let same_line = to.is_some_and(|k| t.flow().spots[k].y == t.flow().spots[i].y);
                    if m.0 != 0 && !same_line && t.aside(m.0, window, cx) {
                        return;
                    }
                    to
                }
                None => t.first(),
            };
            match to {
                Some(i) => t.go(i, m.2, window, cx),
                // Up from the first line leads back to the search field.
                None if m.1 < 0 => {
                    let d = t.desk();
                    let input = d.search.clone();
                    if input.focus_handle(cx).tab_stop {
                        input.update(cx, |i, cx| i.focus_all(window, cx));
                    }
                }
                None => {}
            }
        }))
        .on_action(cx.listener(|t: &mut T, _: &GridOpen, window, cx| t.add(window, cx)))
        .on_action(cx.listener(|t: &mut T, a: &Do, window, cx| {
            match a.0 {
                "play.toggle" if t.at(cx).is_some() => t.try_it(window, cx),
                "play.start" | "play.end" => {
                    if let Some(i) = if a.0 == "play.start" { t.first() } else { t.last() } {
                        t.go(i, false, window, cx);
                    }
                }
                id if t.takes(id, window, cx) => {}
                _ => cx.propagate(),
            }
        }))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            app(cx).update(cx, |s, cx| s.set_area(area, cx));
        })
}

/// The things in sight. A little more than is seen, so that a turn of the wheel has it.
pub fn seen(flow: &Flow, scroller: &Scroller, window: &Window) -> Range<usize> {
    let view = f32::from(scroller.handle.bounds().size.height);
    let top = -f32::from(scroller.handle.offset().y);
    // The first time the height is not known yet.
    let view = if view > 0. { view } else { f32::from(window.viewport_size().height) };
    flow.seen(top.min((flow.tall - view).max(0.)) - 60., top + view + 60.)
}

/// The scrolling part of a list on a side, with the things of [`seen`] at their places. `width` is told how wide it is.
pub fn shelf(id: impl Into<gpui::ElementId>, flow: &Flow, scroller: &Scroller, width: &Rc<Cell<f32>>, made: Vec<(usize, AnyElement)>, cx: &App) -> AnyElement {
    shelf_on(Theme::get(cx).stage, id, flow, scroller, width, made)
}

/// The same on another surface, into which its ends fade.
pub fn shelf_on(surface: Hsla, id: impl Into<gpui::ElementId>, flow: &Flow, scroller: &Scroller, width: &Rc<Cell<f32>>, made: Vec<(usize, AnyElement)>) -> AnyElement {
    let things: Vec<AnyElement> = made
        .into_iter()
        .map(|(i, el)| {
            let s = flow.spots[i];
            div().absolute().left(px(s.x + OUT)).top(px(s.y)).w(px(s.w)).h(px(s.h)).child(el).into_any_element()
        })
        .collect();
    let width = width.clone();
    div()
        .relative()
        .size_full()
        .child(
            canvas(
                move |b, window, _| {
                    let now = f32::from(b.size.width);
                    if (width.replace(now) - now).abs() > 0.5 {
                        window.on_next_frame(|window, _| window.refresh());
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-OUT))
                .right(px(-OUT))
                .child(scroll_area(id).track(scroller).on(surface).child(div().relative().flex_none().w_full().h(px(flow.tall + BELOW)).children(things))),
        )
        .into_any_element()
}

/// Tells the frame how many things the list shows.
pub fn say_count(list: &'static str, count: usize, cx: &mut App) {
    if registry::count(list, cx) != Some(count) {
        cx.defer(move |cx| registry::set_count(list, count, cx));
    }
}

/// How many cards stand beside each other in a side this wide: two, and four in the tall layout.
pub fn columns(width: Pixels) -> usize {
    if width >= px(420.) { 4 } else { 2 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Measures = Measures { width: 208., columns: 2, gap: 8., under: 6., card: 70., head: 28., air: 10. };

    fn flow(things: &[Take]) -> Flow {
        Flow::new(things.iter().copied(), &M)
    }

    #[test]
    fn a_short_list_has_no_search_field() {
        assert!(!has_search(12, false));
        assert!(has_search(13, false));
        assert!(has_search(3, true), "a word that is typed never takes its own field away");
    }

    #[test]
    fn cards_share_lines_and_sections_start_new_ones() {
        use Take::*;
        let f = flow(&[Head, Card, Card, Card, Head, Line(44.), Card]);
        let at: Vec<_> = f.spots.iter().map(|s| (s.x, s.y, s.w)).collect();
        assert_eq!(at, [(0., 4., 208.), (0., 32., 100.), (108., 32., 100.), (0., 108., 100.), (0., 194., 208.), (0., 222., 208.), (0., 266., 100.)]);
        assert_eq!(f.tall, 336.);
        assert_eq!(flow(&[]).tall, TOP);
    }

    #[test]
    fn only_what_is_in_sight_is_made() {
        let f = Flow::new((0..3000).map(|_| Take::Card), &M);
        assert_eq!(f.seen(0., 300.), 0..8);
        let middle = f.seen(40_000., 40_300.);
        assert!(middle.len() <= 12 && middle.contains(&1053), "{middle:?}");
        assert_eq!(f.seen(f.tall, f.tall + 100.).len(), 0);
    }

    #[test]
    fn arrows_go_by_line_and_pass_over_labels() {
        use Take::*;
        let things = [Head, Card, Card, Card, Head, Card, Card];
        let f = flow(&things);
        let can = |i: usize| things[i] != Head;
        assert_eq!(f.step(1, 1, 0, can), Some(2));
        assert_eq!(f.step(1, -1, 0, can), None);
        assert_eq!(f.step(2, 0, 1, can), Some(3), "a short line gives its nearest");
        assert_eq!(f.step(3, 0, 1, can), Some(5));
        assert_eq!(f.step(6, 0, -1, can), Some(3));
        assert_eq!(f.step(1, 0, -1, can), None);
    }

    #[test]
    fn the_cursor_stays_in_sight() {
        let s = |y| Spot { x: 0., y, w: 10., h: 50. };
        assert_eq!(offset_for(s(100.), 300., 0.), 0.);
        assert_eq!(offset_for(s(400.), 300., 0.), -150.);
        assert_eq!(offset_for(s(100.), 300., -120.), -100.);
    }
}
