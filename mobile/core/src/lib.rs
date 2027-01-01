pub mod app;
pub mod core;
pub mod demo;
mod door;
pub mod kit;
mod link;
mod safe;
pub mod markdown;
pub mod screens;
mod session;
pub mod ui;
pub mod view;

pub use app::Vouy;

uniffi::setup_scaffolding!("vouy_core");
