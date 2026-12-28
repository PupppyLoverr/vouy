use crate::kit::{Btn, Dialog, Field, Txt, focus, submitted};
use crate::shell::Shell;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

/// What a file dialog will say. `None` when the system could not show one.
pub type Answer = Receiver<Option<Vec<PathBuf>>>;
type Then = Box<dyn FnOnce(&mut Shell, Vec<PathBuf>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    File,
    Files,
    Folder,
    /// Where to write something new.
    Save,
}

/// What to ask the person for.
#[derive(Clone, Debug)]
pub struct Ask {
    pub pick: Pick,
    pub title: String,
    /// Name of the file type and its endings, such as `("Calendar", ["ics"])`.
    pub types: Option<(&'static str, &'static [&'static str])>,
    /// Suggested file name for `Pick::Save`.
    pub name: String,
}

/// Asks for files with the dialog of the system, or with a plain path where
/// the system has none.
#[derive(Default)]
pub struct Files {
    native: bool,
    waiting: Option<(Answer, Ask, Then)>,
    typing: Option<(Ask, String, Then)>,
}

impl Files {
    pub fn new(native: bool) -> Self {
        Self { native: native && has_native_dialog(), waiting: None, typing: None }
    }

    /// The dialogs come from the system. They ask before a file is replaced.
    pub fn is_native(&self) -> bool {
        self.native
    }

    pub fn ask(&mut self, ctx: &egui::Context, ask: Ask, then: impl FnOnce(&mut Shell, Vec<PathBuf>) + 'static) {
        if !self.native {
            return self.type_it(ask, Box::new(then));
        }
        if self.waiting.is_some() {
            return;
        }
        let Some(receive) = begin(ctx, ask.clone()) else { return };
        self.waiting = Some((receive, ask, Box::new(then)));
    }

    fn type_it(&mut self, ask: Ask, then: Then) {
        let start = core_model::config::home().join(&ask.name).display().to_string();
        self.typing = Some((ask, start, then));
    }

    /// The answer, once there is one.
    pub fn poll(&mut self) -> Option<(Vec<PathBuf>, Then)> {
        let (receive, ..) = self.waiting.as_ref()?;
        let answer = match receive.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => None,
        };
        let (_, ask, then) = self.waiting.take()?;
        match answer {
            Some(paths) => Some((paths, then)),
            None => {
                self.native = false;
                self.type_it(ask, then);
                None
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<(Vec<PathBuf>, Then)> {
        let (ask, text, _) = self.typing.as_mut()?;
        let mut accepted = false;
        let field = Field::new("file path", "Path").lined();
        let id = field.id();
        let mut cancelled = false;
        let open = Dialog::new("files", &ask.title).width(520.0).show(ctx, |ui| {
            let help = match ask.pick {
                Pick::Save => "This system has no file dialog. Type where to save.",
                Pick::Folder => "This system has no file dialog. Type the path of the folder.",
                _ => "This system has no file dialog. Type the path of the file.",
            };
            Txt::new(help).muted().show(ui);
            ui.add_space(10.0);
            let response = field.show(ui, text);
            if !response.has_focus() && !response.lost_focus() && ui.memory(|m| m.focused()).is_none() {
                focus(ui.ctx(), id, text);
            }
            accepted |= submitted(ui, &response);
            ui.add_space(16.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if ask.pick == Pick::Save { "Save" } else { "Open" };
                accepted |= Btn::primary(label).enabled(!text.trim().is_empty()).show(ui).clicked();
                cancelled = Btn::secondary("Cancel").show(ui).clicked();
            });
        });
        if !open || cancelled || accepted {
            let (_, text, then) = self.typing.take()?;
            let paths = if accepted { vec![expand(text.trim())] } else { Vec::new() };
            return Some((paths, then));
        }
        None
    }
}

/// The path a person typed. Without a start it begins at their own folder.
pub fn expand(text: &str) -> PathBuf {
    let rest = if text == "~" { "" } else { text.strip_prefix("~/").unwrap_or(text) };
    core_model::config::home().join(rest)
}

/// Asks for a folder where there is no workspace yet.
pub fn pick_folder(ctx: &egui::Context, title: &str) -> Option<Answer> {
    begin(ctx, Ask { pick: Pick::Folder, title: title.into(), types: None, name: String::new() })
}

/// The system's dialogs must be opened from the main thread on macOS.
fn begin(ctx: &egui::Context, ask: Ask) -> Option<Answer> {
    let (send, receive) = channel();
    let ctx = ctx.clone();
    let run = move || {
        let _ = send.send(native(&ask));
        ctx.request_repaint();
    };
    if cfg!(target_os = "macos") {
        run();
    } else {
        std::thread::Builder::new().name("files".into()).spawn(run).ok()?;
    }
    Some(receive)
}

/// Nothing when the system could not show a dialog. It does not say so, but
/// nobody closes one within a blink.
fn native(ask: &Ask) -> Option<Vec<PathBuf>> {
    let started = Instant::now();
    let mut dialog = rfd::FileDialog::new().set_title(&ask.title);
    if let Some((name, endings)) = ask.types {
        dialog = dialog.add_filter(name, endings);
    }
    let paths: Vec<PathBuf> = match ask.pick {
        Pick::File => dialog.pick_file().into_iter().collect(),
        Pick::Files => dialog.pick_files().unwrap_or_default(),
        Pick::Folder => dialog.pick_folder().into_iter().collect(),
        Pick::Save => dialog.set_file_name(&ask.name).save_file().into_iter().collect(),
    };
    (!paths.is_empty() || started.elapsed() > Duration::from_millis(250)).then_some(paths)
}

/// On Linux the dialog comes from the desktop portal or from zenity.
fn has_native_dialog() -> bool {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return true;
    }
    let bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
        || std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|dir| PathBuf::from(dir).join("bus").exists());
    let zenity = std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("zenity").is_file()));
    bus || zenity
}
