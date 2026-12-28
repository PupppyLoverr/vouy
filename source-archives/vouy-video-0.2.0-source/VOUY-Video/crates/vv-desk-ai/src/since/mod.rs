//! Since: what an AI changed while the person was not looking, as the right column of the whole film
//! (`docs/design.md`, 7.8).
//!
//! - `model`: the changes of a hand-over from the history of the engine, with their counts and sentences
//! - `column`: the column itself
//! - `play`: "Play what changed"
//! - `acts`: keep, undo, ask, and the versions of the film
//! - `shots`: the small pictures

pub mod acts;
mod column;
mod model;
mod play;
mod shots;

use gpui::{App, AppContext, Entity, FocusHandle, Global, SharedString, Window};

use crate::registry::{FilmColumn, Registry};
use crate::state::{AppEvent, Page, app};
use crate::{asks, commands};
use column::Column;

/// Whether Since is open, and what it needs outside its column.
#[derive(Default)]
struct Desk {
    open: bool,
    column: Option<Entity<Column>>,
    /// The stretches on the map.
    marks: Vec<(i64, i64)>,
    /// The whole film was there before Since opened, so it stays when Since closes.
    film_was_open: bool,
    /// What had the keyboard before.
    back: Option<FocusHandle>,
}

impl Global for Desk {}

const NONE_YET: &str = "No AI has changed this film yet";

pub fn register(r: &mut Registry) {
    r.command(commands::command("assistant.activity", "Since", "AI", "history", turn).in_film().checked(is_open));
    r.command(commands::command("since.undo_all", "Undo all changes of the last hand-over", "AI", "arrow-back-up", undo_all).needs(has_standing, "Open Since first, and there has to be a change to undo"));
    r.film_column(FilmColumn {
        when: is_open,
        make: |_, cx| column(cx).into(),
        marks: |cx| cx.try_global::<Desk>().filter(|d| d.open).map(|d| d.marks.clone()).unwrap_or_default(),
    });
    asks::since::answer(asks::since::Answers { turn, is_open, from, play, keep, undo, ask, no_play, no_change });
}

fn has_standing(cx: &App) -> bool {
    now(cx).is_some_and(|c| c.read(cx).changes.as_ref().is_some_and(|c| c.standing() > 0))
}

fn is_open(cx: &App) -> bool {
    cx.try_global::<Desk>().is_some_and(|d| d.open)
}

fn set_marks(marks: Vec<(i64, i64)>, cx: &mut App) {
    if cx.default_global::<Desk>().marks != marks {
        cx.global_mut::<Desk>().marks = marks;
        // The map is another view.
        cx.refresh_windows();
    }
}

fn column(cx: &mut App) -> Entity<Column> {
    if let Some(c) = &cx.default_global::<Desk>().column {
        return c.clone();
    }
    let c = cx.new(Column::new);
    cx.global_mut::<Desk>().column = Some(c.clone());
    let state = app(cx);
    cx.subscribe(&state, |_, e, cx| {
        if matches!(e, AppEvent::Opened) {
            let d = cx.global_mut::<Desk>();
            (d.open, d.back) = (false, None);
            d.marks.clear();
        }
    })
    .detach();
    // F5 closes the whole film, and Since with it.
    cx.observe(&state, |a, cx| {
        if is_open(cx) && !a.read(cx).frame.whole_film {
            closed(cx);
        }
    })
    .detach();
    c
}

fn closed(cx: &mut App) {
    let d = cx.global_mut::<Desk>();
    d.open = false;
    d.marks.clear();
    let c = d.column.clone();
    if let Some(c) = c {
        c.update(cx, |c, cx| {
            c.play = None;
            c.looked(cx);
        });
    }
    cx.refresh_windows();
}

/// Esc, and a new hand-over: closes Since, and the whole film with it when it was not open before.
pub fn leave(cx: &mut App) -> bool {
    let open = is_open(cx);
    if open {
        let stays = cx.global::<Desk>().film_was_open;
        closed(cx);
        if !stays {
            app(cx).update(cx, |s, cx| s.frame(cx, |f| f.whole_film = false));
        }
    }
    open
}

/// Opens Since, or closes it and gives back what was there before.
fn turn(window: &mut Window, cx: &mut App) {
    let state = app(cx);
    // The settings lie over the film. What they cover may be Since already.
    if asks::settings::view(cx).is_some() {
        asks::settings::close(window, cx);
        if is_open(cx) {
            return;
        }
    }
    if is_open(cx) {
        let (stays, back) = (cx.global::<Desk>().film_was_open, cx.global_mut::<Desk>().back.take());
        closed(cx);
        if !stays {
            state.update(cx, |s, cx| s.frame(cx, |f| f.whole_film = false));
        }
        if let Some(f) = back {
            window.focus(&f, cx);
        }
        return;
    }
    if state.read(cx).page != Page::Editor {
        return;
    }
    let c = column(cx);
    let (was, back) = (state.read(cx).frame.whole_film, window.focused(cx));
    let d = cx.global_mut::<Desk>();
    (d.open, d.film_was_open, d.back) = (true, was, back);
    if !was {
        state.update(cx, |s, cx| s.frame(cx, |f| f.whole_film = true));
    }
    c.update(cx, |c, cx| c.show(None, cx));
    // The map takes the keyboard when it is drawn for the first time.
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            if is_open(cx) {
                window.focus(&c.read(cx).focus.clone(), cx);
            }
        })
    });
    cx.refresh_windows();
}

fn now(cx: &App) -> Option<Entity<Column>> {
    cx.try_global::<Desk>().filter(|d| d.open)?.column.clone()
}

fn from(cx: &App) -> Option<SharedString> {
    Some(now(cx)?.read(cx).changes.as_ref()?.from.clone().into())
}

fn play(window: &mut Window, cx: &mut App) {
    if !is_open(cx) {
        turn(window, cx);
    }
    if let Some(c) = now(cx) {
        c.update(cx, |c, cx| c.turn_play(cx));
    }
}

fn keep(_: &mut Window, cx: &mut App) {
    if let Some(c) = now(cx) {
        c.update(cx, acts::keep);
    }
}

fn undo(window: &mut Window, cx: &mut App) {
    if let Some(c) = now(cx) {
        acts::undo(&c, window, cx);
    }
}

fn ask(window: &mut Window, cx: &mut App) {
    if let Some(c) = now(cx) {
        acts::ask(&c, window, cx);
    }
}

fn undo_all(_: &mut Window, cx: &mut App) {
    if let Some(c) = now(cx) {
        c.update(cx, acts::undo_all);
    }
}

fn no_play(cx: &App) -> Option<SharedString> {
    match now(cx) {
        Some(c) => c.read(cx).no_play(cx),
        None => model::latest(cx).is_none().then(|| NONE_YET.into()),
    }
}

fn no_change(cx: &App) -> Option<SharedString> {
    match now(cx) {
        Some(c) => c.read(cx).row().is_none().then(|| "Choose a change first".into()),
        None => Some("Open Since first".into()),
    }
}
