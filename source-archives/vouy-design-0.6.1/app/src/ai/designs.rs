//! The list of designs in the folder of the bar.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::file::EXTENSION;

use crate::OpenRequest;
use crate::documents::stem;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

const MAX_DESIGNS: usize = 200;

/// The designs that lie in a folder, the one changed last first. Folders inside it are not looked into.
fn designs_in(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    let mut all: Vec<_> = files
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION)))
        .filter_map(|p| Some((std::fs::metadata(&p).ok().filter(|m| m.is_file())?.modified().ok()?, p)))
        .collect();
    all.sort_by(|a, b| b.cmp(a));
    all.truncate(MAX_DESIGNS);
    all.into_iter().map(|f| f.1).collect()
}

/// The last two parts of a folder.
fn short(folder: &Path) -> String {
    let parts: Vec<_> =
        folder.components().rev().filter_map(|c| if let std::path::Component::Normal(n) = c { Some(n.to_string_lossy()) } else { None }).take(2).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join(" / ")
}

impl Workspace {
    pub(super) fn find_designs(&mut self) {
        self.ai.designs = designs_in(&self.ai_folder());
    }

    pub fn designs_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let folder = self.ai_folder();
        let scroll = self.ai.scrolls.entry("designs").or_default().clone();
        let row = |id: (&'static str, usize), icon: &'static str, name: String, on: bool, cx: &mut Context<Self>| {
            ui::menu_row(id, name.clone(), None, false, true, cx)
                .h(px(32.))
                .flex_row_reverse()
                .justify_end()
                .child(ui::icon(icon, 14., t.muted))
                .when(on, |d| d.relative().pr(px(30.)).text_color(t.text).child(div().absolute().right(px(9.)).child(ui::icon("check", 13., t.soft))))
        };
        // A design without a file stands first.
        let own = self.file.path.is_none().then(|| row(("design", usize::MAX), "file", self.ed.doc.name.clone(), true, cx));
        let rows: Vec<_> = self
            .ai
            .designs
            .clone()
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let on = self.file.path.as_ref() == Some(&path);
                row(("design", i), "file", stem(&path), on, cx)
                    .debug_selector(|| format!("design-{i}"))
                    .on_click(cx.listener(move |this, _, window, cx| this.ai_design(Some(path.clone()), window, cx)))
            })
            .collect();
        let none =
            (rows.is_empty() && own.is_none()).then(|| div().px(px(9.)).py(px(6.)).text_size(px(12.5)).text_color(t.faint).child("No designs in this folder"));
        let list = div()
            .relative()
            .child(ui::scrolls(div().id("designs"), &scroll).max_h(px(232.)).flex().flex_col().children(own).children(rows).children(none))
            .child(ui::scroll_bar(&scroll, cx));
        let new = row(("new-design", 0), "plus", "New design".into(), false, cx)
            .debug_selector(|| "new-design".into())
            .on_click(cx.listener(|this, _, window, cx| this.ai_design(None, window, cx)));
        let choose = row(("choose-folder", 0), "folder-open", "Choose a folder".into(), false, cx)
            .debug_selector(|| "choose-folder".into())
            .on_click(cx.listener(|this, _, _, cx| this.ask_ai_folder(cx)));
        div()
            .flex()
            .flex_col()
            .child(div().id("ai-folder").help(folder.display().to_string()).child(ui::menu_title(short(&folder), cx)))
            .child(list)
            .child(div().mx(px(9.)).my(px(5.)).h(px(1.)).bg(t.ring))
            .child(new)
            .child(choose)
            .into_any_element()
    }

    /// Goes to a design, or to a new one: in the window that has it, in this one while nothing was drawn, or in another.
    pub fn ai_design(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        if path.is_some() && path == self.file.path {
            return;
        }
        if let Some(path) = &path {
            for other in cx.windows() {
                let Some(other) = other.downcast::<Workspace>().filter(|w| w.window_id() != window.window_handle().window_id()) else { continue };
                let there = other.update(cx, |this, window, cx| {
                    let has = this.file.path.as_ref() == Some(path);
                    if has {
                        window.activate_window();
                        this.ai_open(window, cx);
                    }
                    has
                });
                if there.unwrap_or(false) {
                    return;
                }
            }
        }
        if self.is_untouched() && !self.is_busy() {
            if let Some(path) = path {
                self.open_path(path, window, cx);
                self.ai_open(window, cx);
            }
            return;
        }
        crate::open_beside(OpenRequest { path, ..Default::default() }, cx);
    }

    /// Agents work in this window.
    pub fn is_busy(&self) -> bool {
        !self.ai.runs.is_empty()
    }

    pub fn ask_ai_folder(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        let options = gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use this folder".into()) };
        let picked = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let answer = picked.await;
            let _ = this.update(cx, |this, cx| match answer {
                Ok(Ok(Some(folders))) => {
                    if let Some(folder) = folders.into_iter().next() {
                        this.use_ai_folder(folder, cx);
                    }
                }
                Ok(Ok(None)) => {}
                _ => this.say("The system shows no dialog for folders.", true, cx),
            });
        })
        .detach();
    }

    pub fn use_ai_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        // The whole disk or a home folder would show agents far more than designs.
        if folder.parent().is_none() || std::env::home_dir().is_some_and(|h| h == folder) {
            self.say("Choose a folder inside your home folder. Agents may read what is in it.", true, cx);
            return;
        }
        self.prefs.ai.folder = Some(folder.clone());
        self.save_ai(cx);
        self.find_designs();
        if self.home {
            cx.notify();
            return;
        }
        if self.ai_folder() != folder {
            self.hint("The open design lies in another folder. The chosen one counts for new designs.", cx);
        }
        let left = self.ai.bar.left();
        self.menu = None;
        self.ai_menu(crate::overlays::menus::Menu::Designs, left, cx);
    }
}
