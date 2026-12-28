//! Captions, notes and the words that were spoken.

pub use vv_desk_base::*;

pub mod captions;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("captions", captions::register);
}
