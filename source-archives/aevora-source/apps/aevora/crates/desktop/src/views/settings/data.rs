use super::super::search::long_list;
use super::head;
use crate::files::{Ask, Pick};
use crate::kit::{Answer, Btn, Dialog, IconBtn, Row, Txt, confirm, group, group_row, line, right, segmented, space};
use crate::route::{Part, Route};
use crate::samples;
use crate::shell::{Cmd, Shell};
use crate::welcome::{ask_folder, is_empty, is_same, is_workspace, place_in, short_path, whole_path, workspace_around};
use core_model::backup::{self, Contents};
use core_model::pages::{Rescan, Shelf};
use core_model::{brand, import};
use eframe::egui;
use egui::{Frame, Margin, OpenUrl, Ui};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

const FILES: [(&str, &str); 6] = [
    ("notes, documents", "Your pages, one Markdown file each"),
    ("attachments", "Pictures and files that pages and canvases use"),
    ("tasks, projects, calendar", "Your tasks, projects and events, as JSON"),
    ("canvases", "One folder for each canvas"),
    ("workspace.json", "Marks the folder as a workspace"),
    (".{slug}", "The trash for 30 days, backups of the lists, and what was open"),
];

/// Where things are kept, and ways to take them out, bring them in and clean
/// up.
#[derive(Default)]
pub struct Data {
    /// What a file dialog was answered with.
    answer: Rc<RefCell<Option<Job>>>,
    /// Something that takes a moment. It starts once the window says so.
    job: Option<(Job, bool)>,
    question: Option<Question>,
    unused: Option<Vec<File>>,
    /// How large the earlier versions of pages are. Read once for each visit.
    history: Option<u64>,
    unpacking: Option<(Receiver<Result<Contents, String>>, PathBuf)>,
}

#[derive(Clone, PartialEq)]
enum Job {
    OpenWorkspace(PathBuf),
    Export(PathBuf),
    Restore { from: PathBuf, to: PathBuf },
    FindUnused,
}

enum Question {
    /// The workspace is not right in the folder that was picked.
    Open {
        place: PathBuf,
        title: &'static str,
        text: String,
        yes: &'static str,
    },
    Replace(PathBuf),
    Delete(Vec<File>),
    EmptyHistory,
}

pub const KEEP: [(u32, &str); 3] = [(30, "30 days"), (90, "90 days"), (365, "1 year")];

#[derive(Clone, PartialEq)]
struct File {
    name: String,
    bytes: u64,
}

impl Data {
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        self.work(shell);
        head(ui, "Workspace", true);
        group(ui, |ui| self.place(ui, shell));
        head(ui, "Backup", false);
        group(ui, |ui| self.backup(ui, shell));
        head(ui, "Earlier versions of pages", false);
        group(ui, |ui| self.history(ui, shell));
        head(ui, "Import", false);
        group(ui, |ui| {
            imports(ui, shell);
            if is_empty(&shell.ws) {
                let detail = "A small garden plan that shows how things fit together. It can be removed again.";
                group_row(ui, "Sample content", detail, |ui| {
                    if Btn::secondary("Add").show(ui).clicked() {
                        samples::bring(shell);
                    }
                });
            }
        });
        head(ui, "Clean up", false);
        group(ui, |ui| {
            if samples::present(&shell.ws) {
                let detail = "The garden plan with its tasks, events, pages and canvas.";
                group_row(ui, "Sample content", detail, |ui| {
                    if Btn::secondary("Remove").show(ui).clicked() {
                        samples::take_away(shell);
                    }
                });
            }
            self.unused_row(ui, shell);
        });
        head(ui, "What is in the folder", false);
        group(ui, |ui| {
            space(ui, 8.0);
            FILES.iter().for_each(|(name, about)| file_line(ui, &brand::named(name), about));
        });
        if self.job.is_some() {
            ui.ctx().request_repaint();
        }
    }

    /// The list of files may be out of date when the person comes back.
    pub fn forget(&mut self) {
        (self.unused, self.question, self.job, self.history) = (None, None, None, None);
    }

    fn is_busy(&self, with: impl Fn(&Job) -> bool) -> bool {
        self.job.as_ref().is_some_and(|(job, _)| with(job))
    }

    /// Does what was asked for in the frame before, which has shown it.
    fn work(&mut self, shell: &mut Shell) {
        match self.answer.take() {
            Some(Job::OpenWorkspace(folder)) => self.open(shell, folder),
            Some(Job::Restore { from, to }) => self.unpack(shell, from, to),
            Some(Job::Export(path)) => self.start_export(shell, path),
            Some(job) => self.job = Some((job, false)),
            None => {}
        }
        match self.job.take() {
            Some((job, false)) => self.job = Some((job, true)),
            Some((Job::Export(to), true)) => export(shell, &to),
            Some((_, true)) => self.unused = Some(find_unused(shell)),
            None => {}
        }
    }

    // The folder

    fn place(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let root = shell.ws.root().to_path_buf();
        group_row(ui, "Folder", &short_path(&root), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if IconBtn::new("copy", "Copy the path").show(ui).clicked() {
                ui.ctx().copy_text(whole_path(&root));
                shell.toasts.info("Copied the path.");
            }
            if Btn::secondary("Open folder").show(ui).clicked() {
                ui.ctx().open_url(OpenUrl::new_tab(file_url(&root)));
            }
        });
        let detail = "Pick a folder with a workspace, or an empty one to start a new workspace.";
        group_row(ui, "Another workspace", detail, |ui| {
            if Btn::secondary("Choose").show(ui).clicked() {
                self.ask(shell, ask_folder("Open a workspace"), Job::OpenWorkspace);
            }
        });
        let detail =
            "Looks for pages that another program changed. This also happens when you come back to the window.";
        group_row(ui, "Changes from outside", detail, |ui| {
            if Btn::secondary("Look now").enabled(!shell.looking).show(ui).clicked() {
                let wake = shell.ctx.clone();
                shell.looking = true;
                shell.ws.start_rescan(move || wake.request_repaint());
            }
        });
    }

    fn ask(&self, shell: &mut Shell, ask: Ask, job: impl FnOnce(PathBuf) -> Job + 'static) {
        let (ctx, answer) = (shell.ctx.clone(), self.answer.clone());
        shell.files.ask(&ctx, ask, move |shell, paths| take(shell, &answer, paths, job));
    }

    fn open(&mut self, shell: &mut Shell, folder: PathBuf) {
        let place = place_in(&folder);
        if is_same(&place, &folder) || is_same(&place, shell.ws.root()) {
            return shell.run(Cmd::Switch(place));
        }
        let at = short_path(&place);
        let (title, text, yes) = if is_workspace(&place) {
            ("Open this workspace?", format!("It is in {at}."), "Open")
        } else if folder.exists() {
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            let text = format!("\"{name}\" has other files in it. The workspace gets its own folder there: {at}");
            ("Make a new workspace?", text, "Make it")
        } else {
            ("Make a new workspace?", format!("There is no folder {at} yet."), "Make it")
        };
        self.question = Some(Question::Open { place, title, text, yes });
    }

    // Backups

    fn backup(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let detail = "Everything but the trash in one zip file.";
        let busy = self.is_busy(|job| matches!(job, Job::Export(_)));
        group_row(ui, "Export everything", detail, |ui| {
            let label = if busy { "Exporting" } else { "Export" };
            if Btn::secondary(label).enabled(!busy).show(ui).clicked() {
                let ask = Ask {
                    pick: Pick::Save,
                    title: "Export everything".into(),
                    types: Some(("Zip", &["zip"])),
                    name: export_name(shell),
                };
                self.ask(shell, ask, Job::Export);
            }
        });
        let detail = "Unpacks an export into an empty folder. The workspace that is open stays as it is.";
        group_row(ui, "Restore a backup", detail, |ui| {
            if Btn::secondary("Restore").show(ui).clicked() {
                self.ask_what_to_restore(shell);
            }
        });
    }

    fn history(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let detail = "Older ones go away by themselves. They are not in a backup.";
        group_row(ui, "Keep them for", detail, |ui| {
            segmented(ui, &mut shell.config.history_days, &KEEP);
        });
        let size = *self.history.get_or_insert_with(|| shell.ws.pages.history.size());
        let detail = match size {
            0 => "There are none yet.".into(),
            size => format!("They take {} on the disk.", size_text(size)),
        };
        group_row(ui, "Space", &detail, |ui| {
            if Btn::secondary("Empty the history").enabled(size > 0).show(ui).clicked() {
                self.question = Some(Question::EmptyHistory);
            }
        });
    }

    fn start_export(&mut self, shell: &Shell, mut path: PathBuf) {
        if path.is_dir() {
            path.push(export_name(shell));
        }
        let is_zip = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        let mut to = path.into_os_string();
        if !is_zip {
            to.push(".zip");
        }
        let to = PathBuf::from(to);
        if to.is_file() && !(is_zip && shell.files.is_native()) {
            self.question = Some(Question::Replace(to));
        } else {
            self.job = Some((Job::Export(to), false));
        }
    }

    fn ask_what_to_restore(&self, shell: &mut Shell) {
        let ask = Ask {
            pick: Pick::File,
            title: "Choose a backup".into(),
            types: Some(("Zip", &["zip"])),
            name: String::new(),
        };
        let (ctx, answer) = (shell.ctx.clone(), self.answer.clone());
        shell.files.ask(&ctx, ask, move |shell, paths| {
            let Some(from) = paths.into_iter().next() else {
                return;
            };
            let ctx = shell.ctx.clone();
            shell.files.ask(&ctx, ask_folder("Choose an empty folder for it"), move |shell, paths| {
                take(shell, &answer, paths, |to| Job::Restore { from, to });
            });
        });
    }

    fn unpack(&mut self, shell: &mut Shell, from: PathBuf, to: PathBuf) {
        if workspace_around(&to).is_some() {
            return shell
                .toasts
                .error("This folder belongs to a workspace. Choose a new or empty folder outside of it.");
        }
        let (send, receive) = channel();
        let (ctx, target) = (shell.ctx.clone(), to.clone());
        let run = move || {
            let _ = send.send(backup::restore(&from, &target));
            ctx.request_repaint();
        };
        match std::thread::Builder::new().name("restore".into()).spawn(run) {
            Ok(_) => self.unpacking = Some((receive, to)),
            Err(error) => shell.toasts.error(format!("Could not start: {error}")),
        }
    }

    fn finish_unpacking(&mut self, shell: &mut Shell) {
        let Some((receive, to)) = &self.unpacking else {
            return;
        };
        let place = short_path(to);
        match receive.try_recv() {
            Err(TryRecvError::Empty) => {
                Dialog::new("unpacking", "").width(360.0).show(&shell.ctx, |ui| {
                    Frame::new().inner_margin(Margin::same(24)).show(ui, |ui| {
                        Txt::title("Unpacking the backup").show(ui);
                        ui.add_space(4.0);
                        Txt::new(format!("Into {place}")).muted().show(ui);
                    });
                });
                return;
            }
            Err(TryRecvError::Disconnected) => shell.toasts.error("Could not restore the backup."),
            Ok(Err(problem)) => shell.toasts.error(problem),
            Ok(Ok(found)) => {
                let text = format!("Restored {} into {place}", files_text(found.files, found.bytes));
                shell.toasts.offer(text, "Open it", Cmd::Switch(to.clone()));
            }
        }
        self.unpacking = None;
    }

    // Attachments

    fn unused_row(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let busy = self.is_busy(|job| *job == Job::FindUnused);
        let found = self.unused.clone().unwrap_or_default();
        let detail = match &self.unused {
            None => "Files that no page, canvas or task uses any more, not even one in the trash.".to_string(),
            Some(list) if list.is_empty() => "Every attachment is in use.".into(),
            Some(list) => format!("{}.", files_text(list.len(), list.iter().map(|f| f.bytes).sum())),
        };
        group_row(ui, "Unused attachments", &detail, |ui| {
            if !found.is_empty() {
                if Btn::danger("Delete all").show(ui).clicked() {
                    self.question = Some(Question::Delete(found.clone()));
                }
            } else if Btn::secondary(if busy { "Looking" } else { "Look" }).enabled(!busy).show(ui).clicked() {
                self.job = Some((Job::FindUnused, false));
            }
        });
        if found.is_empty() {
            return;
        }
        line(ui);
        space(ui, 6.0);
        let chosen = long_list(ui, found.len(), 32.0, None, |ui, i| {
            let file = found.get(i)?;
            unused_file(ui, &shell.ws.attachments(), file).then(|| file.clone())
        });
        space(ui, 6.0);
        if let Some(file) = chosen {
            self.question = Some(Question::Delete(vec![file]));
        }
    }

    // What waits for an answer

    pub fn overlays(&mut self, shell: &mut Shell) {
        self.finish_unpacking(shell);
        let answer = match &self.question {
            None => return,
            Some(Question::Open { place, title, text, yes }) => {
                let answer = confirm(&shell.ctx, "open workspace", title, text, yes, false);
                if answer == Answer::Yes {
                    shell.run(Cmd::Switch(place.clone()));
                }
                answer
            }
            Some(Question::Replace(path)) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let text = format!("There is a file \"{name}\" already. The export takes its place.");
                let answer = confirm(&shell.ctx, "replace file", "Replace the file?", &text, "Replace", true);
                if answer == Answer::Yes {
                    self.job = Some((Job::Export(path.clone()), false));
                }
                answer
            }
            Some(Question::EmptyHistory) => {
                let text = "Your pages stay as they are. Their earlier versions cannot be brought back after this.";
                let answer = confirm(&shell.ctx, "empty history", "Empty the history?", text, "Empty it", true);
                if answer == Answer::Yes {
                    shell.ws.empty_history();
                    shell.ws.lasts("Emptying the history");
                    self.history = None;
                    shell.toasts.info("The history is empty.");
                }
                answer
            }
            Some(Question::Delete(files)) => {
                let text = match files.as_slice() {
                    [one] => format!("\"{}\" cannot be brought back after this.", one.name),
                    _ => format!("{} files cannot be brought back after this.", files.len()),
                };
                let answer = confirm(&shell.ctx, "delete files", "Delete for good?", &text, "Delete", true);
                if answer == Answer::Yes {
                    self.unused = Some(delete(shell, files));
                }
                answer
            }
        };
        if answer != Answer::Waiting {
            self.question = None;
        }
    }
}

/// Keeps an answer for this page and goes to it, because the window can be
/// used while a file dialog of the system is open.
fn take(shell: &mut Shell, answer: &RefCell<Option<Job>>, paths: Vec<PathBuf>, job: impl FnOnce(PathBuf) -> Job) {
    if let Some(path) = paths.into_iter().next() {
        *answer.borrow_mut() = Some(job(path));
        shell.run(Cmd::Go(Route::Settings(Part::Data)));
    }
}

fn export_name(shell: &Shell) -> String {
    let folder = shell.ws.root().file_name().map(|n| n.to_string_lossy().into_owned());
    format!("{} {}.zip", folder.unwrap_or_else(|| brand::NAME.into()), shell.today)
}

fn export(shell: &mut Shell, to: &Path) {
    match backup::export(&mut shell.ws, to) {
        Ok(done) => {
            let text = format!("Exported {} to {}", files_text(done.files, done.bytes), short_path(to));
            shell.toasts.info(text);
        }
        Err(problem) => shell.toasts.error(problem),
    }
}

fn find_unused(shell: &mut Shell) -> Vec<File> {
    let dir = shell.ws.attachments();
    let file = |name: String| {
        let bytes = dir.join(&name).metadata().map_or(0, |info| info.len());
        File { name, bytes }
    };
    import::unused_attachments(&mut shell.ws).into_iter().map(file).collect()
}

/// Deletes the files that are still unused and returns the ones that are left.
fn delete(shell: &mut Shell, files: &[File]) -> Vec<File> {
    let dir = shell.ws.attachments();
    let mut left = find_unused(shell);
    let mut count = 0;
    left.retain(|file| {
        if !files.contains(file) {
            return true;
        }
        match std::fs::remove_file(dir.join(&file.name)) {
            Ok(()) => count += 1,
            Err(error) => shell.toasts.error(format!("Could not delete \"{}\": {error}", file.name)),
        }
        dir.join(&file.name).exists()
    });
    if count > 0 {
        shell.toasts.info(if count == 1 { "Deleted one file.".into() } else { format!("Deleted {count} files.") });
    }
    left
}

/// Shows one file that nothing uses. Returns true when it should go.
fn unused_file(ui: &mut Ui, dir: &Path, file: &File) -> bool {
    let mut remove = false;
    Row::new(("unused", file.name.as_str()), &file.name).height(32.0).show(ui, |ui, _| {
        right(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            remove = IconBtn::new("trash", "Delete this file").small().show(ui).clicked();
            if IconBtn::new("external", "Open this file").small().show(ui).clicked() {
                ui.ctx().open_url(OpenUrl::new_tab(file_url(&dir.join(&file.name))));
            }
            ui.add_space(6.0);
            Txt::new(size_text(file.bytes)).size(12.0).muted().one_line().show(ui);
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                Txt::new(file.name.as_str()).one_line().show(ui);
            });
        });
    });
    remove
}

fn imports(ui: &mut Ui, shell: &mut Shell) {
    for (title, detail, cmd) in [
        ("Notes", "Markdown and text files.", Cmd::ImportNotes(Shelf::Notes)),
        ("Documents", "Markdown and text files.", Cmd::ImportNotes(Shelf::Documents)),
        ("Events", "A calendar file that ends in .ics.", Cmd::ImportCalendar),
        ("Canvas", "A canvas file, or a board from Vouy.", Cmd::ImportCanvas),
    ] {
        group_row(ui, title, detail, |ui| {
            let button = Btn::secondary("Choose").show(ui);
            let name = format!("Import: {title}");
            ui.ctx().accesskit_node_builder(button.id, |node| node.set_label(name));
            if button.clicked() {
                shell.run(cmd);
            }
        });
    }
}

fn file_line(ui: &mut Ui, name: &str, about: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let side = (ui.available_width() * 0.36).round();
        ui.allocate_ui(egui::vec2(side, 26.0), |ui| {
            ui.set_width(side - 12.0);
            Txt::new(name).size(12.0).mono().soft().line(20.0).show(ui);
        });
        Txt::new(about).size(12.5).muted().line(20.0).show(ui);
    });
    space(ui, 6.0);
}

/// What to say after files were read again. Without a question only changed
/// pages are worth a message.
pub fn rescanned(found: &Rescan, asked: bool) -> Option<String> {
    if found.lists {
        return Some("Tasks, projects or events changed outside the app and were read again.".into());
    }
    if found.canvases {
        return Some("A canvas changed outside the app and was read again.".into());
    }
    let pages = |n: usize| if n == 1 { "A page".into() } else { format!("{n} pages") };
    match (found.changed.len(), found.added.len(), found.removed.len()) {
        (0, 0, 0) => asked.then(|| "Nothing changed outside the app.".into()),
        (0, _, _) if !asked => None,
        (0, new, 0) => Some(format!("{} came in from outside the app.", pages(new))),
        (0, 0, gone) => Some(format!("{} went away outside the app.", pages(gone))),
        (0, new, gone) => Some(format!("{new} new and {gone} missing pages were found.")),
        (1, _, _) => Some("A page changed outside the app and was read again.".into()),
        (n, _, _) => Some(format!("{n} pages changed outside the app and were read again.")),
    }
}

fn files_text(count: usize, bytes: u64) -> String {
    let files = if count == 1 { "1 file".into() } else { format!("{count} files") };
    format!("{files}, {}", size_text(bytes))
}

fn size_text(bytes: u64) -> String {
    let steps = [(1 << 30, "GB"), (1 << 20, "MB"), (1 << 10, "KB")];
    match steps.into_iter().find(|(size, _)| bytes >= *size) {
        Some((size, unit)) => {
            let amount = bytes as f64 / size as f64;
            if amount < 10.0 { format!("{amount:.1} {unit}") } else { format!("{amount:.0} {unit}") }
        }
        None if bytes == 1 => "1 byte".into(),
        None => format!("{bytes} bytes"),
    }
}

/// The address of a file or folder that the system can open.
pub fn file_url(path: &Path) -> String {
    let text = whole_path(path);
    let text = if cfg!(windows) { text.replace('\\', "/") } else { text };
    let mut url = String::from(if text.starts_with('/') { "file://" } else { "file:///" });
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b':' | b'.' | b'-' | b'_' | b'~' => url.push(byte as char),
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::{file_url, rescanned, size_text};
    use core_model::Id;
    use core_model::pages::Rescan;
    use std::path::Path;

    #[test]
    fn sizes_are_short() {
        assert_eq!(size_text(0), "0 bytes");
        assert_eq!(size_text(1), "1 byte");
        assert_eq!(size_text(1023), "1023 bytes");
        assert_eq!(size_text(1536), "1.5 KB");
        assert_eq!(size_text(48_200), "47 KB");
        assert_eq!(size_text(5 << 30), "5.0 GB");
    }

    #[test]
    fn a_path_becomes_an_address_that_keeps_every_sign() {
        assert_eq!(file_url(Path::new("/home/a b/Größe #1")), "file:///home/a%20b/Gr%C3%B6%C3%9Fe%20%231");
    }

    #[test]
    fn what_changed_on_disk_is_said_only_when_it_matters() {
        let ids = |n: usize| (0..n).map(|_| Id::new("n")).collect::<Vec<_>>();
        let found = |added, changed, removed| Rescan {
            added: ids(added),
            changed: ids(changed),
            removed: ids(removed),
            ..Rescan::default()
        };
        assert_eq!(rescanned(&found(0, 0, 0), false), None);
        assert_eq!(rescanned(&found(2, 0, 1), false), None);
        let said = |found, asked| rescanned(&found, asked).unwrap();
        assert_eq!(said(found(0, 1, 0), false), "A page changed outside the app and was read again.");
        assert_eq!(said(found(1, 4, 0), false), "4 pages changed outside the app and were read again.");
        assert_eq!(said(found(0, 0, 0), true), "Nothing changed outside the app.");
        assert_eq!(said(found(0, 0, 1), true), "A page went away outside the app.");
        assert_eq!(said(found(3, 0, 2), true), "3 new and 2 missing pages were found.");
        let lists = Rescan { lists: true, ..Rescan::default() };
        assert_eq!(said(lists, false), "Tasks, projects or events changed outside the app and were read again.");
    }
}
