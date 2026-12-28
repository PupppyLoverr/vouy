//! The bottom line: what the hand does now with its hints, the field "Do or find anything", and the level display.

pub use vv_desk_base::*;

pub mod bottom;
pub mod field;
pub mod find;
pub mod level;
pub mod made;
pub mod read;
pub mod words;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.bottom_line(bottom::make);
    made::commands().into_iter().for_each(|c| r.command(c));
    asks::palette::answer(asks::palette::Answers { open: field::open, ask: field::ask, note: field::note, about: field::about });
}
