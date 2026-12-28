//! The infinite canvas: a gallery of boards and the board itself.

mod actions;
mod agents;
mod bars;
mod camera;
#[cfg(test)]
mod cases;
mod clip;
mod dialogs;
mod drag;
mod dragged;
mod gallery;
mod hit;
mod index;
mod inspector;
mod keys;
mod live;
mod marks;
mod menu;
mod minimap;
mod names;
mod paste;
mod pen;
mod pictures;
mod scene;
mod search;
#[cfg(test)]
mod tests;
mod tree;
mod typing;
mod view;
mod words;

#[cfg(test)]
pub use cases::cases;

pub use gallery::Gallery;
pub use view::CanvasView;
