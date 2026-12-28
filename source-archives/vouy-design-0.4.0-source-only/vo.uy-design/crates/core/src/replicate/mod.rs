//! Reads a picture of a design and makes layers from it.
//!
//! `measure` finds areas of one colour or gradient, lines of text, icons and photos.
//! `draft` turns what it found into layers. No words are read.

pub mod draft;
mod layout;
pub mod measure;
mod pixels;
mod shadow;
pub mod source;
mod trace;
mod words;

pub use measure::{Area, Fill, Measured, Region, RegionKind, Shadow, Text, measure};
pub use pixels::{Bounds, hex};
pub use source::{Picture, load};
pub use words::Align;
