//! The right side of the window and the tool All settings: the settings of what is selected.

pub use vv_desk_base::*;

pub mod arrange;
pub mod charts;
pub mod inspector;

/// Adds this region to the window.
pub fn register(r: &mut registry::Registry) {
    asks::tables::answer(asks::tables::Answers { open: charts::open });
    r.part("charts", charts::register);
    r.part("inspector", inspector::register);
}
