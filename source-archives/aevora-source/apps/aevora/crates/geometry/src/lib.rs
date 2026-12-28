//! Shapes on the canvas and fast questions about many of them at once.

mod ffi;
mod organic;
mod rect;
mod rects;

pub use organic::{Body, organic};
pub use rect::Rect;
pub use rects::{Guide, Rects, Snap};

/// Open to the bench only.
#[doc(hidden)]
pub use ffi::{Points, push};

#[cfg(test)]
#[path = "../reference.rs"]
mod reference;
