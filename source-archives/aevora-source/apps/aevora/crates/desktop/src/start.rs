use crate::app::{App, open_workspace};
use crate::files::{self, Answer, Files};
use crate::kit::{Btn, Field, Txt, submitted};
use crate::theme::{self, theme};
use crate::welcome::page_column;
use crate::{chrome, describe_open_error, fonts, sidebar};
use core_model::brand;
use core_model::config::{Config, default_workspace};
use eframe::egui;
use egui::{Frame, Rect, Ui, vec2};
use std::path::{Path, PathBuf};

/// The app, or the reason why it cannot open its folder. Someone who started
/// it from a menu never sees what is written to the terminal.
pub enum Window {
    Open(Box<App>),
    Stuck(Box<Stuck>),
}

pub struct Stuck {
    config: Config,
    config_path: PathBuf,
    folder: PathBuf,
    problem: String,
    /// The folder is gone. It is not made again by itself.
    lost: bool,
    typed: String,
    native: bool,
    asking: Option<Answer>,
}

impl Window {
    pub fn new(ctx: &egui::Context, root: &Path, config: Config, config_path: PathBuf, native: bool) -> Self {
        if is_lost(root, &config) {
            let problem = format!(
                "There is no folder {} any more. It may have another name or place now, or its drive is not connected.",
                root.display()
            );
            return Self::stuck(ctx, Stuck::new(root, config, config_path, native, problem, true));
        }
        Self::open(ctx, root, config, config_path, native)
    }

    fn open(ctx: &egui::Context, root: &Path, config: Config, config_path: PathBuf, native: bool) -> Self {
        match open_workspace(ctx, root) {
            Ok(ws) => Self::Open(Box::new(App::new(ctx, ws, config, config_path, Files::new(native)))),
            Err(error) => {
                let problem = describe_open_error(&error, root);
                Self::stuck(ctx, Stuck::new(root, config, config_path, native, problem, false))
            }
        }
    }

    fn stuck(ctx: &egui::Context, stuck: Stuck) -> Self {
        fonts::install(ctx);
        theme::apply(ctx, theme::choose(ctx, stuck.config.theme), stuck.config.reduce_motion);
        ctx.set_zoom_factor(stuck.config.zoom);
        Self::Stuck(Box::new(stuck))
    }
}

/// Whether the folder that was used so far is gone. An empty one in its place
/// would look as if everything was lost.
fn is_lost(root: &Path, config: &Config) -> bool {
    let usual = config.workspace.clone().unwrap_or_else(default_workspace);
    config.welcomed && usual == root && matches!(root.try_exists(), Ok(false))
}

impl Stuck {
    fn new(root: &Path, config: Config, config_path: PathBuf, native: bool, problem: String, lost: bool) -> Self {
        let (folder, typed) = (root.to_path_buf(), root.display().to_string());
        Self { config, config_path, folder, problem, lost, typed, native, asking: None }
    }

    /// The folder to try next, once the person has decided.
    fn show(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let ctx = ui.ctx().clone();
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0, theme().canvas);
        if let Some(answer) = self.asking.as_ref().and_then(|a| a.try_recv().ok()) {
            self.asking = None;
            match answer {
                Some(paths) => {
                    if let Some(path) = paths.into_iter().next() {
                        return Some(path);
                    }
                }
                None => self.native = false,
            }
        }
        let mut next = None;
        page_column(ui, |ui| {
            ui.add_space(18.0);
            Txt::title(format!("{} could not open your files", brand::NAME)).show(ui);
            ui.add_space(8.0);
            Txt::new(&self.problem).size(15.5).line(25.0).soft().show(ui);
            ui.add_space(28.0);
            Txt::new("Folder").medium().show(ui);
            ui.add_space(8.0);
            let field = Field::new("start folder", "Folder").name("Folder to open").height(36.0);
            let response = field.show(ui, &mut self.typed);
            let typed = files::expand(self.typed.trim());
            let mut go = submitted(ui, &response);
            ui.add_space(24.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let label = if typed == self.folder { "Try again" } else { "Open this folder" };
                go |= Btn::primary(label).large().enabled(!self.typed.trim().is_empty()).show(ui).clicked();
                if self.native && Btn::secondary("Choose a folder").large().show(ui).clicked() && self.asking.is_none()
                {
                    self.asking = files::pick_folder(&ctx, "Choose a folder");
                }
                if Btn::plain("Quit").large().show(ui).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            if go {
                next = Some(typed);
            }
        });
        if !self.config.system_frame {
            let bar = Rect::from_min_size(area.min, vec2(area.width(), sidebar::TOP));
            chrome::drag_area(ui, bar, "start bar");
            chrome::window_buttons(ui, area.right_top());
            chrome::resize_edges(ui);
        }
        next
    }
}

impl eframe::App for Window {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Self::Open(app) = self {
            app.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let stuck = match self {
            Self::Open(app) => return app.ui(ui, frame),
            Self::Stuck(stuck) => stuck,
        };
        let next = Frame::NONE.show(ui, |ui| stuck.show(ui)).inner;
        if let Some(folder) = next {
            if stuck.lost && folder == stuck.folder && !folder.exists() {
                return;
            }
            let (mut config, path, native) = (stuck.config.clone(), stuck.config_path.clone(), stuck.native);
            if folder != stuck.folder {
                config.workspace = Some(folder.clone());
            }
            *self = Self::open(ui.ctx(), &folder, config, path, native);
            if let Self::Open(app) = self {
                app.shell.save_config();
            }
            ui.ctx().request_repaint();
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Self::Open(app) = self {
            app.on_exit(gl);
        }
    }
}
