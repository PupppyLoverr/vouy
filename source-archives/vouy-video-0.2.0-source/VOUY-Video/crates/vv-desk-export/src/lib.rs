//! Export and its queue.

pub use vv_desk_base::*;

pub mod export;
pub mod queue;

pub use queue::line::begin;
use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("export", export::register);
    r.part("queue", queue::register);
}
