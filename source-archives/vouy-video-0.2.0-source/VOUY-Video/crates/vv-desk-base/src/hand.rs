//! What a region has in hand that only it knows, for the sentence and the hints of the bottom line (`docs/design.md`,
//! 3.10 and 10.3).
//!
//! The bottom line reads most states by itself: the selection, the open tool, the closed sides, the menu that is open,
//! a trim ([`crate::trimming`]), and what holds the keyboard. A region says the rest while it lasts:
//!
//! ```ignore
//! hand::set(Some(Hand::Moving { clips: 2 }), &[hand::key("Alt", "without snapping")], cx);
//! hand::set(None, &[], cx); // at the end of the drag, also when it is cancelled
//! ```
//!
//! A place that takes keys of its own says so with its key context: one of the names in [`place`].

use gpui::{App, Global, SharedString};

/// Key contexts that the bottom line knows.
pub mod place {
    /// The left side with its lists. The frame gives it.
    pub const LEFT: &str = "LeftSide";
    /// The text of the film while it is corrected, in the tool "Words". Also a count, 1 while that part of the tool shows.
    pub const CORRECTING: &str = "Correcting";
    /// Counts of the tool "Words": the words it shows, and those that are chosen.
    pub const WORDS: &str = "Words";
    pub const CHOSEN_WORDS: &str = "Chosen words";
    /// The list "Since".
    pub const SINCE: &str = "Since";
    /// The sheet that hands a part over.
    pub const HAND_OVER: &str = "HandOver";
    /// The settings of the program.
    pub const SETTINGS: &str = "Settings";
    /// A key that is being changed.
    pub const NEW_KEY: &str = "NewKey";
    /// The request on the start page.
    pub const REQUEST: &str = "Request";
    /// An open tool, or the whole film, that takes the keys that table 10.3 of the design names for it, such as Enter
    /// for "Export now". Without it the bottom line does not name those keys.
    pub const TOOL: &str = "Tool";
    /// The whole film, while the chosen scene is only written and not in the film yet.
    pub const PLANNED: &str = "Planned";
}

/// The name of the count of tracks that the open groups of the timeline do not draw, because they are empty there. The
/// timeline sets it with [`crate::registry::set_count`].
pub const FOLDED_TRACKS: &str = "folded tracks";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hand {
    /// Clips follow the pointer.
    Moving { clips: usize },
    /// An end of a clip is selected and nothing is dragged.
    End { clip: SharedString, start: bool },
    /// A drag that has no name here. The sentence says what it does: "Drawing a mask."
    Other(SharedString),
}

/// A key that changes what is in hand, and what it does. Name only keys that really act during the drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// The key of this command, in the key set in use.
    Command(&'static str, &'static str),
    /// This key in every set.
    Key(&'static str, &'static str),
}

pub const fn command(id: &'static str, act: &'static str) -> Take {
    Take::Command(id, act)
}

pub const fn key(key: &'static str, act: &'static str) -> Take {
    Take::Key(key, act)
}

#[derive(Default)]
struct Held {
    hand: Option<Hand>,
    takes: &'static [Take],
    stopped: Option<SharedString>,
}

impl Global for Held {}

/// Says what is in hand and which keys change it. For a trim give `None` and the keys: [`crate::trimming`] says the
/// rest. Call it again when it changes, and with nothing at the end.
pub fn set(hand: Option<Hand>, takes: &'static [Take], cx: &mut App) {
    let same = cx.try_global::<Held>().map_or(hand.is_none() && takes.is_empty(), |h| h.hand == hand && h.takes == takes && h.stopped.is_none());
    if !same {
        cx.set_global(Held { hand, takes, stopped: None });
        cx.refresh_windows();
    }
}

/// Says why the drag that runs can go no further, or that it can. It comes before the name of a trim. [`set`] ends it.
pub fn stop(why: Option<SharedString>, cx: &mut App) {
    if stopped(cx) != why.as_ref() {
        cx.default_global::<Held>().stopped = why;
        cx.refresh_windows();
    }
}

pub fn stopped(cx: &App) -> Option<&SharedString> {
    cx.try_global::<Held>()?.stopped.as_ref()
}

pub fn now(cx: &App) -> Option<&Hand> {
    cx.try_global::<Held>()?.hand.as_ref()
}

pub fn takes(cx: &App) -> &'static [Take] {
    cx.try_global::<Held>().map_or(&[], |h| h.takes)
}
