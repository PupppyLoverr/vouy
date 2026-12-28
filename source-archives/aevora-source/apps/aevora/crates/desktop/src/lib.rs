//! The desktop app.

mod agent;
mod app;
mod brand;
mod capture;
mod chrome;
mod commands;
mod favorites;
mod files;
mod fonts;
mod icon_table;
mod icons;
mod kit;
mod measure;
mod palette;
mod parts;
mod rail;
mod remind;
mod route;
mod samples;
mod sheets;
mod shell;
mod sidebar;
mod start;
mod tabs;
mod theme;
mod timer;
mod toast;
mod views;
mod welcome;

pub use app::App;

use core_model::config::{self, Config};
use core_model::{brand as product, workspace::OpenError};
use eframe::egui;
use std::path::Path;

pub fn describe_open_error(error: &OpenError, folder: &Path) -> String {
    let folder = folder.display();
    match error {
        OpenError::Busy => format!("{folder} is already open in another window of {}.", product::NAME),
        OpenError::Newer(version) => format!(
            "{folder} was written by a newer version of {} (format {version}). Update the app to open it.",
            product::NAME
        ),
        OpenError::Failed(reason) => format!("Could not open {folder}: {}", toast::plain(reason)),
    }
}

/// Opens the window and returns when it is closed.
pub fn run() -> Result<(), String> {
    measure::start();
    let path = config::config_path();
    let config = Config::load(&path);
    let [width, height] = config.window.unwrap_or([1180.0, 760.0]);
    let viewport = egui::ViewportBuilder::default()
        .with_title(product::NAME)
        .with_app_id(product::APP_ID)
        .with_inner_size([width.clamp(480.0, 6000.0), height.clamp(360.0, 4000.0)])
        .with_min_inner_size([480.0, 360.0])
        .with_decorations(config.system_frame)
        .with_icon(app_icon());
    let options = eframe::NativeOptions { viewport, persist_window: false, ..Default::default() };
    let create = move |cc: &eframe::CreationContext<'_>| {
        let root = bridge::cli::workspace(std::env::args_os().skip(1));
        Ok(Box::new(start::Window::new(&cc.egui_ctx, &root, config, path, true)) as Box<dyn eframe::App>)
    };
    eframe::run_native(product::APP_ID, options, Box::new(create)).map_err(|e| e.to_string())
}

fn app_icon() -> egui::IconData {
    let image = image::load_from_memory(include_bytes!("../assets/icon-256.png"));
    let image = image.map(|i| i.into_rgba8()).unwrap_or_default();
    egui::IconData { width: image.width(), height: image.height(), rgba: image.into_raw() }
}

#[cfg(test)]
mod look;
#[cfg(test)]
mod reach;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
