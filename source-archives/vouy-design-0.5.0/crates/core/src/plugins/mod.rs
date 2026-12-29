//! Plugins: scripts that change a design through the same checked operations that agents use.

pub mod script;
mod store;

pub use store::{Grant, Plugin, Plugins, Wants};
