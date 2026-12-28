//! The strip under the picture, and the whole-film view.

pub use vv_desk_base::*;

mod acts;
mod card;
mod cells;
mod column;
#[cfg(test)]
mod heavy;
mod map;
mod moving;
mod paint;
mod papers;
mod planned;
mod scale;
mod source;
pub mod strip;
mod treatment;
mod typing;
pub mod whole_film;

use registry::{Registry, WholeFilm};

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.strip(strip::view);
    r.whole_film(WholeFilm { view: whole_film::view, column: column::view });
    acts::register(r);
}

/// How long the strip and the whole film took to draw last time, for the demo with many clips.
pub fn speed(cx: &gpui::App) -> Option<String> {
    let (still, light) = strip::draw_times(cx)?;
    let film = whole_film::draw_time(cx).map_or_else(String::new, |ms| format!(" The whole film draws in {ms:.2} ms."));
    Some(format!("The strip draws in {still:.2} ms, its marks in {light:.2} ms.{film}"))
}
