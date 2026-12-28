//! The built-in AI, the control of who edits the film, and the connections to agents, servers and services.
//!
//! The AI and the connections use each other throughout, so they are one crate.

pub use vv_desk_base::*;

pub mod assistant;
pub mod connections;
pub mod control;
pub mod since;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("assistant", assistant::register);
    r.part("control", control::register);
    r.part("connections", connections::register);
    r.part("since", since::register);
}
