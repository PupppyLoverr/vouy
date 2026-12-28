//! The settings of the program.

pub use vv_desk_base::*;

mod keys;
mod level;
pub mod settings;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    for (name, page) in settings::NAMES {
        r.setting(name, page);
    }
    asks::settings::answer(asks::settings::Answers { open: settings::open, view: settings::view, close: settings::close, flip_appearance: settings::flip_appearance });
}
