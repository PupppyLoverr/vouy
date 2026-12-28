//! The bridge that lets agents work in the workspace, within limits a person sets.
//!
//! An agent starts `aevora mcp`. That process passes each call to the running
//! app, or opens the workspace itself while the app is closed. [`api::call`] is
//! the one place that decides what an agent may do.

pub mod activity;
pub mod api;
pub mod cli;
pub mod connect;
pub mod endpoint;
pub mod error;
pub mod fields;
pub mod grants;
mod items;
mod lines;
pub mod mcp;
pub mod ops;
mod place;
mod replies;
pub mod tools;
pub mod view;

pub use api::{Approval, Context, Reply, Session};
pub use error::{ApiError, Code};

#[cfg(test)]
mod testing;
