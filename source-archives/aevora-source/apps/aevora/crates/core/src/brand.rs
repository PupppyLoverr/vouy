//! The product identity. Renaming the product means changing this file, the
//! `[[bin]]` name in `crates/desktop/Cargo.toml` and `packaging/`. The format
//! marks in saved files keep the first name, so that old files can be read.

pub const NAME: &str = "Aevora";
pub const SLUG: &str = "aevora";
pub const APP_ID: &str = "uy.vo.aevora";
pub const TAGLINE: &str = "Notes, tasks, time and an infinite canvas";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ENV_PREFIX: &str = "AEVORA";

pub fn env(name: &str) -> Option<String> {
    std::env::var(format!("{ENV_PREFIX}_{name}")).ok().filter(|v| !v.is_empty())
}

/// Puts the name of the product into a text that has `{app}` or `{slug}` for it.
pub fn named(text: &str) -> String {
    text.replace("{app}", NAME).replace("{slug}", SLUG)
}
