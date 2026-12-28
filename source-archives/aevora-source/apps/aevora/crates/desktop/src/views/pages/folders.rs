use super::common::folders;
use crate::kit::{Btn, Dialog, Field, Txt, focus, right, submitted};
use crate::shell::Shell;
use core_model::pages::{Page, Shelf};
use core_model::{Id, fsx};
use eframe::egui;
use egui::vec2;
use std::path::Path;

/// Whether `folder` is `parent` or inside it.
pub fn is_in(folder: &str, parent: &str) -> bool {
    parent.is_empty() || folder == parent || folder.strip_prefix(parent).is_some_and(|rest| rest.starts_with('/'))
}

pub fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.into() } else { format!("{parent}/{name}") }
}

pub fn parent_of(folder: &str) -> &str {
    folder.rsplit_once('/').map_or("", |(parent, _)| parent)
}

pub fn name_of(folder: &str) -> &str {
    folder.rsplit_once('/').map_or(folder, |(_, name)| name)
}

/// The folders right inside `parent`.
pub fn children(all: &[String], parent: &str) -> Vec<String> {
    all.iter().filter(|f| !f.is_empty() && *f != parent && parent_of(f) == parent).cloned().collect()
}

/// Gives a folder another name or place, with all that is in it.
pub fn rename(shell: &mut Shell, shelf: Shelf, from: &str, to: &str) -> Result<String, String> {
    let to: Vec<String> = to.split('/').filter(|p| !p.trim().is_empty()).map(fsx::file_stem).collect();
    let to = to.join("/");
    if to == from || to.is_empty() {
        return Ok(from.into());
    }
    if is_in(&to, from) {
        return Err("A folder cannot be moved into itself.".into());
    }
    let all = folders(shell, shelf);
    let other_case = to.to_lowercase() == from.to_lowercase();
    if !other_case && all.iter().any(|f| f.to_lowercase() == to.to_lowercase()) {
        return Err(format!("There is already a folder called {}.", name_of(&to)));
    }
    if other_case {
        let between = format!("{to} (new)");
        rename(shell, shelf, from, &between)?;
        return rename(shell, shelf, &between, &to);
    }
    let failed = |e: std::io::Error| format!("The folder could not be renamed: {e}");
    let mut old: Vec<&String> = all.iter().filter(|f| is_in(f, from)).collect();
    for folder in &old {
        shell.ws.pages.create_folder(shelf, &format!("{to}{}", &folder[from.len()..])).map_err(failed)?;
    }
    let inside = |p: &&Page| p.shelf == shelf && !p.folder.is_empty() && is_in(&p.folder, from);
    let pages: Vec<(Id, String)> =
        shell.ws.pages.iter().filter(inside).map(|p| (p.id.clone(), p.folder.clone())).collect();
    for (id, folder) in pages {
        shell.ws.pages.move_to(&id, shelf, &format!("{to}{}", &folder[from.len()..]), &shell.ws.writer);
    }
    shell.ws.save_and_wait()?;
    let base = shell.ws.root().join(shelf.folder());
    for folder in &old {
        take_along(&base.join(folder), &base.join(format!("{to}{}", &folder[from.len()..])));
    }
    old.sort_by_key(|f| std::cmp::Reverse(f.len()));
    let kept = old.into_iter().filter(|f| shell.ws.pages.remove_empty_folder(shelf, f).is_err()).count();
    if kept > 0 {
        shell.toasts.info(format!("{} still holds files that could not be moved, so it was kept.", name_of(from)));
    }
    Ok(to)
}

/// Moves what is not a page, such as pictures beside the pages.
fn take_along(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let to = to.join(entry.file_name());
        if !to.exists() {
            let _ = std::fs::rename(entry.path(), to);
        }
    }
}

/// `name`, or with a number behind it when there is such a folder in `parent`.
pub fn free_name(shell: &Shell, shelf: Shelf, parent: &str, name: &str) -> String {
    let all: Vec<String> = folders(shell, shelf).iter().map(|f| f.to_lowercase()).collect();
    let is_free = |folder: &String| !all.contains(&folder.to_lowercase());
    let numbered = (2..).map(|i| join(parent, &format!("{name} {i}")));
    std::iter::once(join(parent, name)).chain(numbered).find(is_free).unwrap_or_default()
}

/// Asks for the name of a new folder, or for another name of one.
pub struct Naming {
    shelf: Shelf,
    parent: String,
    /// The folder that gets another name.
    pub of: Option<String>,
    text: String,
    problem: Option<String>,
    fresh: bool,
}

impl Naming {
    pub fn new_in(shelf: Shelf, parent: &str) -> Self {
        Self { shelf, parent: parent.into(), of: None, text: String::new(), problem: None, fresh: true }
    }

    pub fn rename(shelf: Shelf, folder: &str) -> Self {
        let (parent, text) = (parent_of(folder).to_string(), name_of(folder).to_string());
        Self { shelf, parent, of: Some(folder.into()), text, problem: None, fresh: true }
    }

    /// Returns true when it is done, with the new folder if there is one.
    pub fn show(&mut self, shell: &mut Shell) -> (bool, Option<String>) {
        let ctx = shell.ctx.clone();
        let (title, yes) = if self.of.is_some() { ("Rename folder", "Rename") } else { ("New folder", "Create") };
        let (mut accepted, mut cancelled) = (false, false);
        let open = Dialog::new("folder name", title).width(360.0).show(&ctx, |ui| {
            let field = Field::new("folder name", "Name").lined();
            let id = field.id();
            let response = field.show(ui, &mut self.text);
            if std::mem::take(&mut self.fresh) {
                focus(ui.ctx(), id, &self.text);
            }
            accepted = submitted(ui, &response);
            if let Some(problem) = &self.problem {
                ui.add_space(8.0);
                Txt::new(problem.as_str()).size(12.5).color(crate::theme::theme().danger).show(ui);
            }
            ui.add_space(18.0);
            ui.allocate_ui(vec2(ui.available_width(), 30.0), |ui| {
                right(ui, |ui| {
                    accepted |= Btn::primary(yes).enabled(!self.text.trim().is_empty()).show(ui).clicked();
                    cancelled = Btn::secondary("Cancel").show(ui).clicked();
                });
            });
        });
        if accepted && !self.text.trim().is_empty() {
            match self.accept(shell) {
                Ok(folder) => return (true, Some(folder)),
                Err(problem) => (self.problem, self.fresh) = (Some(problem), true),
            }
        }
        (!open || cancelled, None)
    }

    fn accept(&self, shell: &mut Shell) -> Result<String, String> {
        let folder = join(&self.parent, &fsx::file_stem(&self.text.replace(['/', '\\'], " ")));
        if let Some(from) = &self.of {
            return rename(shell, self.shelf, from, &folder);
        }
        if folders(shell, self.shelf).iter().any(|f| f.to_lowercase() == folder.to_lowercase()) {
            return Err(format!("There is already a folder called {}.", name_of(&folder)));
        }
        shell.ws.pages.create_folder(self.shelf, &folder).map_err(|e| format!("The folder could not be made: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_know_what_is_in_them() {
        assert!(is_in("a/b", "a") && is_in("a", "a") && is_in("x", ""));
        assert!(!is_in("ab", "a") && !is_in("a", "a/b"));
        let all = ["a", "a/b", "a/b/c", "d"].map(String::from);
        assert_eq!(children(&all, ""), ["a", "d"]);
        assert_eq!(children(&all, "a"), ["a/b"]);
        assert_eq!((parent_of("a/b/c"), name_of("a/b/c")), ("a/b", "c"));
        assert_eq!((parent_of("a"), name_of("a")), ("", "a"));
    }
}
