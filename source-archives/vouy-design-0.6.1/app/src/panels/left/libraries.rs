//! Design files used as libraries: finding and reading them, noticing changes and taking them over.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyElement, ClickEvent, Context, FontWeight, Window, div, prelude::*, px};
use vouy_design_core::doc::{LibraryAssetKind, Update, UpdateKind};
use vouy_design_core::file::DiskState;
use vouy_design_core::library::Library;
use vouy_design_core::prefs::Prefs;

use super::assets::Piece;
use crate::overlays::dialogs::{Ask, Dialog};
use crate::overlays::menus::Menu;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// A library of the open document, as far as its file could be read.
pub enum Shown {
    Reading,
    Ready {
        file: Arc<Library>,
        /// The file went away after it was read.
        gone: bool,
        /// What is different from the copies in the document, for one state of it.
        news: Option<(u64, Arc<Vec<Update>>)>,
    },
    Lost(String),
}

impl Shown {
    fn ready(file: Library) -> Self {
        Shown::Ready { file: Arc::new(file), gone: false, news: None }
    }

    pub fn library(&self) -> Option<&Arc<Library>> {
        match self {
            Shown::Ready { file, .. } => Some(file),
            _ => None,
        }
    }
}

/// Whether an update can be taken over. What a library no longer has stays as it is.
pub fn can_take(update: &Update) -> bool {
    update.change != UpdateKind::Removed
}

fn read(path: PathBuf, id: Option<String>) -> Result<Library, String> {
    let read = move || match id {
        Some(id) => Library::open_as(&path, &id),
        None => Library::open(&path),
    };
    match crate::thumbs::with_room(read) {
        Some(Ok(library)) => Ok(library),
        Some(Err(e)) => Err(e.to_string()),
        None => Err("The file could not be read.".into()),
    }
}

impl Workspace {
    pub fn library_of(&self, piece: &Piece) -> Option<Arc<Library>> {
        match piece {
            Piece::Library { id, .. } => self.shelf.libraries.get(id)?.library().cloned(),
            Piece::Own(_) | Piece::Block(_) => None,
        }
    }

    /// Reads the files of the libraries that the document names, once.
    pub fn connect_libraries(&mut self, cx: &mut Context<Self>) {
        for info in self.ed.libraries() {
            if self.shelf.libraries.contains_key(&info.id) {
                continue;
            }
            match self.prefs.libraries.get(&info.id).cloned() {
                Some(path) => self.read_library(path, Some(info.id), false, cx),
                None => {
                    let why = "This library was not used on this computer before. What was placed from it still works.";
                    self.shelf.libraries.insert(info.id, Shown::Lost(why.into()));
                }
            }
        }
    }

    /// Asks for the file of a new library, or for that of a library the document knows.
    pub fn ask_library(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.shelf.wanted = id;
        self.pick(Ask::Library, window, cx);
    }

    pub fn library_picked(&mut self, path: &Path, cx: &mut Context<Self>) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if self.file.path.as_ref() == Some(&path) {
            self.say("This file is open here, so its components are in the list already.", true, cx);
            return;
        }
        let wanted = self.shelf.wanted.take();
        self.read_library(path, wanted, true, cx);
    }

    /// Reads a library beside the window's thread. With `add` it goes on the list of the document.
    fn read_library(&mut self, path: PathBuf, id: Option<String>, add: bool, cx: &mut Context<Self>) {
        let before = id.as_ref().and_then(|id| self.shelf.libraries.insert(id.clone(), Shown::Reading));
        let serial = self.file.serial;
        cx.spawn(async move |this, cx| {
            let made = {
                let (path, id) = (path.clone(), id.clone());
                cx.background_executor().spawn(async move { read(path, id) }).await
            };
            let _ = this.update(cx, |this, cx| {
                if this.file.serial != serial {
                    return;
                }
                this.shelf.read += 1;
                match made {
                    Ok(library) => this.library_read(library, path, add, cx),
                    Err(why) => {
                        let name = crate::documents::stem(&path);
                        let why = format!("{name} could not be read. {why}");
                        match id {
                            // A wrong pick leaves what was there.
                            Some(id) if add => {
                                this.shelf.libraries.insert(id, before.unwrap_or_else(|| Shown::Lost(why.clone())));
                                this.say(why, true, cx);
                            }
                            Some(id) => {
                                this.shelf.libraries.insert(id, Shown::Lost(why));
                            }
                            None => this.say(why, true, cx),
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn put_library_back(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(library) = self.shelf.libraries.get(id).and_then(Shown::library).cloned() else { return };
        self.settle(cx);
        let done = self.ed.enable_library(&library);
        self.check(done, cx);
    }

    fn library_read(&mut self, library: Library, path: PathBuf, add: bool, cx: &mut Context<Self>) {
        let (id, name) = (library.id().to_string(), library.name().to_string());
        if add {
            let known = self.ed.libraries().iter().any(|l| l.id == id && l.enabled);
            if !known {
                self.settle(cx);
                let done = self.ed.enable_library(&library);
                if self.check(done, cx).is_none() {
                    return;
                }
            }
            if self.prefs.libraries.get(&id) != Some(&path) {
                self.prefs.libraries.insert(id.clone(), path);
                self.save_prefs(cx);
            }
            self.shelf.unfold(&id);
            self.say(if known { format!("{name} is connected.") } else { format!("Added {name}.") }, false, cx);
        }
        self.shelf.libraries.insert(id.clone(), Shown::ready(library));
        if !add {
            self.tell_news(&id, &name, cx);
        }
    }

    fn tell_news(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        let count = self.library_news(id).iter().filter(|u| can_take(u)).count();
        if count > 0 {
            self.say(format!("{name} has {}. Look in the assets.", if count == 1 { "an update".into() } else { format!("{count} updates") }), false, cx);
        }
    }

    /// Looks whether the files of the libraries changed, and reads those that did.
    pub fn watch_libraries(&mut self, cx: &mut Context<Self>) {
        let files: Vec<Arc<Library>> = self.shelf.libraries.values().filter_map(Shown::library).cloned().collect();
        if files.is_empty() || self.shelf.looking {
            return;
        }
        self.shelf.looking = true;
        let serial = self.file.serial;
        cx.spawn(async move |this, cx| {
            let look = async move {
                let look = |old: Arc<Library>| match old.on_disk() {
                    DiskState::Changed => (read(old.path().to_path_buf(), Some(old.id().to_string())).ok(), false, old),
                    seen => (None, seen == DiskState::Missing, old),
                };
                files.into_iter().map(look).collect::<Vec<_>>()
            };
            let seen = cx.background_executor().spawn(look).await;
            let _ = this.update(cx, |this, cx| {
                if this.file.serial != serial {
                    return;
                }
                this.shelf.looking = false;
                for (fresh, missing, old) in seen {
                    let Some(Shown::Ready { file, gone, .. }) = this.shelf.libraries.get_mut(old.id()) else { continue };
                    // Another file was chosen while this one was looked at.
                    if !Arc::ptr_eq(file, &old) {
                        continue;
                    }
                    if let Some(library) = fresh {
                        let (id, name) = (library.id().to_string(), library.name().to_string());
                        this.shelf.libraries.insert(id.clone(), Shown::ready(library));
                        this.shelf.read += 1;
                        this.tell_news(&id, &name, cx);
                        cx.notify();
                    } else if *gone != missing {
                        *gone = missing;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// What is different in a library since it was copied from.
    pub fn library_news(&mut self, id: &str) -> Arc<Vec<Update>> {
        let (state, live) = (self.ed.state(), self.ed.is_live());
        let Some(Shown::Ready { file, news, .. }) = self.shelf.libraries.get_mut(id) else { return Default::default() };
        match news {
            Some((at, list)) if *at == state || live => list.clone(),
            _ => {
                let list = Arc::new(self.ed.library_updates(file));
                *news = Some((state, list.clone()));
                list
            }
        }
    }

    /// Whether any library has something new. The tab shows a dot then.
    pub fn has_library_news(&mut self) -> bool {
        let ids: Vec<String> = self.ed.libraries().into_iter().filter(|l| l.enabled).map(|l| l.id).collect();
        ids.iter().any(|id| self.library_news(id).iter().any(can_take))
    }

    pub fn use_library_style(&mut self, id: &str, key: &str, cx: &mut Context<Self>) {
        let Some(library) = self.shelf.libraries.get(id).and_then(Shown::library).cloned() else { return };
        self.settle(cx);
        let ids = self.ed.editable_selection();
        if ids.is_empty() {
            self.hint("Select the layers that should get this style.", cx);
            return;
        }
        let done = self.ed.apply_library_style(&ids, &library, key);
        self.check(done, cx);
    }

    // The menu of one library

    pub fn library_menu_for(&mut self, id: &str, e: &ClickEvent, cx: &mut Context<Self>) {
        self.shelf.menu_of = Some(id.to_string());
        self.open_menu(Menu::Library, e, cx);
    }

    pub fn library_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(id) = self.shelf.menu_of.clone() else { return div().into_any_element() };
        let enabled = self.ed.libraries().iter().any(|l| l.id == id && l.enabled);
        let news = self.library_news(&id).len();
        let path = self.shelf.libraries.get(&id).and_then(Shown::library).map(|l| l.path().to_path_buf());
        let ids = [id.clone(), id.clone(), id.clone()];
        let [review, find, remove] = ids;
        let row = |name: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>| {
            ui::menu_row(name, label, None, false, on, cx).debug_selector(move || name.into())
        };
        div()
            .flex()
            .flex_col()
            .child(row("library-updates", if news > 0 { "Review updates" } else { "Up to date" }, news > 0, cx).when(news > 0, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.review_updates(&review, cx);
                }))
            }))
            .children(path.map(|path| {
                row("library-open", "Open the library file", true, cx).tip(path.display().to_string()).on_click(cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    this.open_path(path.clone(), window, cx);
                }))
            }))
            .child(row("library-other", "Choose another file", true, cx).on_click(cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.ask_library(Some(find.clone()), window, cx);
            })))
            .child(row("library-remove", "Remove from this design", enabled, cx).when(enabled, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.settle(cx);
                    let done = this.ed.disable_library(&remove);
                    if this.check(done, cx).is_some() {
                        this.say("Removed the library. What you placed from it stays.", false, cx);
                    }
                }))
            }))
            .into_any_element()
    }

    // Updates

    pub fn review_updates(&mut self, id: &str, cx: &mut Context<Self>) {
        self.settle(cx);
        let chosen = self.library_news(id).iter().filter(|u| can_take(u)).map(|u| u.key.clone()).collect();
        self.dialog = Some(Dialog::Updates(id.to_string(), chosen));
        cx.notify();
    }

    pub fn updates_dialog(&mut self, id: String, chosen: BTreeSet<String>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let news = self.library_news(&id);
        let name = self.shelf.libraries.get(&id).and_then(Shown::library).map(|l| l.name().to_string()).unwrap_or_default();
        let rows = news.iter().enumerate().map(|(i, update)| {
            let (on, can, key) = (chosen.contains(&update.key), can_take(update), update.key.clone());
            let kind = match update.kind {
                LibraryAssetKind::Component => "Component",
                LibraryAssetKind::ComponentSet => "Component set",
                LibraryAssetKind::Style => "Style",
                LibraryAssetKind::Variable => "Variable",
                LibraryAssetKind::VariableCollection => "Variables",
            };
            let what = match update.change {
                UpdateKind::Changed => "changed",
                UpdateKind::Added => "new",
                UpdateKind::Removed => "no longer in the library, your copy stays",
            };
            let mark = div()
                .size(px(16.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .bg(if on { t.accent } else { t.selected })
                .when(on, |d| d.child(ui::icon("check", 11., t.on_accent)));
            ui::stop(div().id(("update", i)))
                .debug_selector(|| format!("update-{i}"))
                .h(px(44.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .rounded(px(9.))
                .when(!can, |d| d.opacity(0.55).child(div().size(px(16.)).flex_none()))
                .when(can, |d| {
                    d.cursor_pointer().hover(|s| s.bg(t.hover)).child(mark).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Dialog::Updates(_, chosen)) = &mut this.dialog
                            && !chosen.remove(&key)
                        {
                            chosen.insert(key.clone());
                        }
                        cx.notify();
                    }))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .line_height(px(17.))
                        .child(div().truncate().text_size(px(12.5)).child(update.name.clone()))
                        .child(div().truncate().text_size(px(11.5)).text_color(t.faint).child(format!("{kind}, {what}"))),
                )
        });
        let rows: Vec<_> = rows.collect();
        let count = chosen.len();
        self.sheet(420., "Library updates", cx)
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(t.muted)
                    .child(format!("{name} is different from what this design uses. Instances keep the changes you made to them.")),
            )
            .child(div().id("update-list").mx(px(-8.)).max_h(px(320.)).overflow_y_scroll().flex().flex_col().children(rows))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui::button("update-later", "Not now", false, cx).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))))
                    .child(
                        ui::button("update-go", if count == news.len() { "Update all".to_string() } else { format!("Update {count}") }, true, cx)
                            .font_weight(FontWeight::MEDIUM)
                            .debug_selector(|| "update-go".into())
                            .when(count == 0, |d| d.opacity(0.4))
                            .on_click(cx.listener(|this, _, window, cx| this.take_updates(window, cx))),
                    ),
            )
            .into_any_element()
    }

    /// Takes over the updates that are ticked in the dialog.
    pub fn take_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Updates(id, chosen)) = &self.dialog else { return };
        let (id, keys): (String, Vec<String>) = (id.clone(), chosen.iter().cloned().collect());
        let Some(library) = self.shelf.libraries.get(&id).and_then(Shown::library).cloned().filter(|_| !keys.is_empty()) else { return };
        self.close_dialog(window, cx);
        let done = self.ed.apply_library_updates(&library, &keys);
        if self.check(done, cx).is_some() {
            self.say(
                format!("Took over {} from {}.", if keys.len() == 1 { "an update".into() } else { format!("{} updates", keys.len()) }, library.name()),
                false,
                cx,
            );
        }
    }

    /// Paths that other windows learned meanwhile are kept when the settings are written.
    pub fn merge_library_paths(&mut self, disk: &Prefs) {
        for (id, path) in &disk.libraries {
            self.prefs.libraries.entry(id.clone()).or_insert_with(|| path.clone());
        }
    }
}
