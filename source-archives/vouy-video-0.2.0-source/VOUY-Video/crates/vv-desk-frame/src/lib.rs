//! The window itself: the top bar and the room it gives to every region.
//!
//! It reaches a region only through [`registry`] and [`asks`], and depends on no region crate.

pub use vv_desk_base::*;

pub mod frame;
pub mod shell;
pub mod side;
#[cfg(test)]
mod sums;
pub mod top;

/// The commands of the frame: the lists, the sides, the tools and the large picture.
pub fn register(r: &mut registry::Registry) {
    r.part("frame", frame::register);
}
