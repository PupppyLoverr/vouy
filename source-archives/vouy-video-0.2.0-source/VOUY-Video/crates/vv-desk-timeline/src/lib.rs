//! The timeline.

pub use vv_desk_base::*;

pub mod timeline;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("timeline", timeline::register);
}
