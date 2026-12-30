//! Files: open, save, import, export, watching the file on disk and recovering unsaved work.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::{ClipboardEntry, ClipboardItem, Context, PathPromptOptions, Window};
use vouy_design_core::Editor;
use vouy_design_core::bridge::OpenRequest;
use vouy_design_core::doc::{Document, NodeId, NodeKind, Vec2};
use vouy_design_core::export::{self, ExportFormat, ExportScale, ExportSetting};
use vouy_design_core::figma;
use vouy_design_core::file::{self, DiskState, EXTENSION, FileError, Stamp};
use vouy_design_core::html_import;
use vouy_design_core::recovery::{self, Recovery};
use vouy_design_core::tools::{Format, What};
use vouy_design_core::{canvas, ops, paths};

use crate::overlays::dialogs::{Ask, Dialog, Then};
use crate::overlays::notes::Notes;
use crate::panels::right::Key;
use crate::workspace::Workspace;

const LOOK_EVERY: Duration = Duration::from_secs(2);
const KEEP_EVERY: u32 = 4;
const MAX_IMAGE: u64 = 32 * 1024 * 1024;
const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 100_000_000;
const MAX_SVG: u64 = 8 * 1024 * 1024;

pub struct FileState {
    /// Differs for every document this process opened.
    pub serial: u64,
    pub path: Option<PathBuf>,
    /// The picture, SVG or Figma file this document was made from. It is never written to.
    pub source: Option<PathBuf>,
    /// A Figma file is being read for this window.
    pub opening: bool,
    /// What a Figma file lost when it was opened here.
    pub notes: Option<Notes>,
    stamp: Option<Stamp>,
    /// The file changed on disk while there are unsaved changes here.
    pub conflict: bool,
    pub missing: bool,
    pub failed: Option<String>,
    /// The file is being written in the background.
    saving: bool,
    recovery: Arc<Recovery>,
    pub(crate) key: String,
    kept: Option<u64>,
    /// The copy for a crash could not be written.
    unkept: bool,
}

impl FileState {
    pub fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        Self {
            serial: SERIAL.fetch_add(1, Ordering::Relaxed),
            path: None,
            source: None,
            opening: false,
            notes: None,
            stamp: None,
            conflict: false,
            missing: false,
            failed: None,
            saving: false,
            recovery: Arc::new(Recovery::new(recovery_dir())),
            key: recovery::new_key(),
            kept: None,
            unkept: false,
        }
    }

    /// Copies go to a folder that cannot be made, because a file has its name.
    #[cfg(test)]
    pub fn block_copies(&mut self) {
        let file = std::env::temp_dir().join(format!("vouy-design-blocked-{}", std::process::id()));
        std::fs::write(&file, "").unwrap();
        self.recovery = Arc::new(Recovery::new(file.join("recovery")));
    }

    pub fn pending() -> Vec<recovery::Entry> {
        Recovery::new(recovery_dir()).pending()
    }

    pub fn discard(key: &str) -> Result<(), FileError> {
        Recovery::new(recovery_dir()).clear(key)
    }
}

fn recovery_dir() -> PathBuf {
    paths::data_dir().join("recovery")
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Files of other programs that become a new document.
fn converts(path: &Path) -> bool {
    figma::is_figma(path) || html_import::is_html(path)
}

fn read_foreign(path: &Path) -> Result<figma::Imported, String> {
    if crate::figma::paste::holds_layers(path) {
        let bytes = read_limited(path, figma::MAX_HTML_BYTES).map_err(|e| e.to_string())?;
        let made = figma::import_clipboard_html(&String::from_utf8_lossy(&bytes), &stem(path));
        made.ok_or("It holds no layers copied in Figma.")?.map_err(|e| e.to_string())
    } else if html_import::is_html(path) {
        html_import::load(path, html_import::WIDTH).map_err(|e| e.to_string())
    } else {
        figma::load(path).map_err(|e| e.to_string())
    }
}

/// Whether writing the file takes long enough to be felt.
fn is_large(doc: &Document) -> bool {
    doc.nodes.len() > 5000 || doc.images.values().map(|i| i.len()).sum::<usize>() > 8 << 20
}

pub fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Untitled".into())
}

/// Reads a file that is imported, up to a size that is still sensible for its kind.
pub fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, FileError> {
    let info = std::fs::metadata(path).map_err(FileError::read)?;
    if !info.is_file() {
        return Err(FileError::NotAFile);
    }
    if info.len() > limit {
        return Err(FileError::TooLarge);
    }
    std::fs::read(path).map_err(FileError::read)
}

pub fn read_image(path: &Path) -> Result<Vec<u8>, FileError> {
    read_limited(path, MAX_IMAGE)
}

impl Workspace {
    pub fn window_title(&self) -> String {
        if self.home {
            return "vo.uy Design".into();
        }
        format!("{}{} - vo.uy Design", if self.unsaved() { "• " } else { "" }, self.ed.doc.name)
    }

    pub fn save_status(&self) -> (String, bool) {
        if self.file.opening {
            return ("Opening".into(), false);
        }
        if self.file.saving {
            return ("Saving".into(), false);
        }
        if let Some(problem) = &self.file.failed {
            return (format!("Not saved. {problem}"), true);
        }
        if self.file.conflict {
            return ("Changed on disk. Save to choose a version.".into(), true);
        }
        if self.file.missing {
            return ("The file was moved or deleted. Save to write it again.".into(), true);
        }
        if self.file.unkept && self.unsaved() {
            return ("Unsaved work cannot be kept safe. Save soon.".into(), true);
        }
        let text = match (&self.file.path, self.unsaved()) {
            (_, true) => "Edited",
            (Some(_), false) => "Saved",
            (None, false) => "Not saved yet",
        };
        (text.into(), false)
    }

    /// Nothing was drawn and nothing was opened, so another document can take this window.
    pub fn is_untouched(&self) -> bool {
        self.file.path.is_none() && !self.file.opening && !self.ed.is_dirty() && self.ed.page_node().children.is_empty()
    }

    pub fn load(&mut self, path: &Path, cx: &mut Context<Self>) {
        match extension(path).as_str() {
            EXTENSION => match file::load(path) {
                Ok(loaded) => {
                    self.take(Editor::open(loaded.doc));
                    self.file.stamp = Some(loaded.stamp);
                    self.file.path = Some(path.to_path_buf());
                    self.remember(path, cx);
                }
                Err(e) => self.say(format!("{} could not be opened. {e}", stem(path)), true, cx),
            },
            "svg" | "png" | "jpg" | "jpeg" | "webp" | "gif" => {
                self.take(Editor::blank(&stem(path)));
                self.import_files(vec![path.to_path_buf()], Some(Vec2::ZERO), cx);
                // The picture is the start of the document, not a step to undo.
                let selection = self.ed.selection().to_vec();
                if !selection.is_empty() {
                    self.ed = Editor::open(self.ed.doc.clone());
                    self.precise = Default::default();
                    self.ed.select(selection);
                    self.ed.mark_unsaved();
                }
                self.file.source = Some(path.to_path_buf());
                self.fit_pending = true;
            }
            _ if converts(path) => self.load_figma(path.to_path_buf(), cx),
            _ => self.say("vo.uy Design opens .vouydesign, Figma, HTML, SVG, PNG, JPEG, WebP and GIF files.", true, cx),
        }
        cx.notify();
    }

    /// Reads a Figma file or a web page beside the window's thread, and shows it as a new document.
    fn load_figma(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.file.opening = true;
        self.hint(format!("Opening {}.", stem(&path)), cx);
        let key = self.file.key.clone();
        cx.spawn(async move |this, cx| {
            let read = {
                let path = path.clone();
                cx.background_executor().spawn(async move { read_foreign(&path) }).await
            };
            let _ = this.update(cx, |this, cx| {
                // Another document was opened here meanwhile.
                if this.file.key != key {
                    return;
                }
                this.file.opening = false;
                match read {
                    Ok(_) if !this.is_untouched() => {
                        this.say(format!("{} was not opened, because this window is in use now. Open it again.", stem(&path)), true, cx);
                    }
                    Ok(made) => {
                        this.take(Editor::open(made.doc));
                        this.ed.mark_unsaved();
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        this.file.source = Some(path);
                        this.toast = None;
                        if made.notes.is_empty() && made.missing_fonts.is_empty() {
                            this.say(format!("Opened {name} as a new design."), false, cx);
                        } else {
                            this.file.notes = Some(Notes { file: name, notes: made.notes, fonts: made.missing_fonts, pasted: false });
                            this.show_notes(cx);
                        }
                    }
                    Err(e) => this.say(format!("{} could not be opened. {e}", stem(&path)), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Replaces the document of this window.
    pub(crate) fn take(&mut self, ed: Editor) {
        self.ai_left();
        let old = std::mem::replace(&mut self.file, FileState::new());
        let _ = old.recovery.clear(&old.key);
        self.ed = ed;
        self.views.clear();
        self.open_layers.clear();
        self.revealed.clear();
        self.forget();
        self.leave_home();
        self.fit_pending = true;
    }

    /// Lets go of what belongs to the document that was shown.
    pub fn forget(&mut self) {
        if self.extra.dropper.take().is_some() {
            self.draw_as(self.extra.vision);
        }
        self.precise = Default::default();
        self.gesture = None;
        self.text = None;
        self.pen = None;
        self.picker = None;
        self.renaming = None;
        self.hover = None;
        self.hits = None;
        self.palette = None;
        self.flight = None;
        self.shelf = Default::default();
        self.preview = false;
        if let Some(old) = std::mem::take(&mut self.proto).show {
            self.tiles.discard(old.into_tiles());
        }
        self.tiles.reset();
    }

    fn remember(&mut self, path: &Path, cx: &mut Context<Self>) {
        // Other windows may have changed the settings meanwhile.
        let mut prefs = vouy_design_core::prefs::Prefs::load();
        prefs.push_recent(path);
        self.prefs.recent = prefs.recent;
        self.write_prefs(cx);
    }

    /// Opens a file here when this window is still empty, else in a new one.
    pub fn open_path(&mut self, path: PathBuf, _: &mut Window, cx: &mut Context<Self>) {
        if self.file.path.as_deref() == Some(&path) {
            return;
        }
        if self.is_untouched() {
            self.load(&path, cx);
        } else {
            let project = self.project.as_ref().map(|p| p.root().to_path_buf()).filter(|root| path.starts_with(root));
            let request = OpenRequest { path: Some(path), project, ..Default::default() };
            cx.defer(move |cx| crate::open_window(request, cx));
        }
    }

    pub fn new_document(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        cx.defer(|cx| crate::open_window(OpenRequest::default(), cx));
    }

    pub fn rename_document(&mut self, name: &str, cx: &mut Context<Self>) {
        let done = self.ed.rename_document(name);
        self.check(done, cx);
    }

    // Saving

    /// Puts what is half done into the document. An open text stays open.
    fn settle_for_save(&mut self, cx: &mut Context<Self>) {
        self.finish_field(cx);
        match &mut self.text {
            Some(text) => {
                let stored = text.store(&mut self.ed);
                self.check(stored, cx);
            }
            None => self.settle(cx),
        }
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.settle_for_save(cx);
        if self.file.saving {
            return false;
        }
        let Some(path) = self.file.path.clone() else {
            self.save_as(window, cx);
            return false;
        };
        if self.file.conflict {
            self.dialog = Some(Dialog::Conflict);
            return false;
        }
        let expected = if self.file.missing { None } else { self.file.stamp.clone() };
        if is_large(&self.ed.doc) {
            self.save_behind(path, expected, window, cx);
            return false;
        }
        let result = file::encode(&self.ed.doc).and_then(|bytes| file::save(&path, &bytes, expected.as_ref()));
        self.saved(path, result, cx)
    }

    /// Writes a large document without holding up the window.
    fn save_behind(&mut self, path: PathBuf, expected: Option<Stamp>, window: &mut Window, cx: &mut Context<Self>) {
        let (doc, state, key) = (self.ed.doc.clone(), self.ed.state(), self.file.key.clone());
        self.file.saving = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let to = path.clone();
            let result = cx.background_executor().spawn(async move { file::encode(&doc).and_then(|bytes| file::save(&to, &bytes, expected.as_ref())) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Another document took the window in the meantime.
                if this.file.key != key {
                    return;
                }
                this.file.saving = false;
                let then = this.after_save.take();
                if this.saved_as(path, result, state, cx) {
                    this.after_save = then;
                    match this.after_save {
                        // What changed while the file was written is saved too, before the window goes.
                        Some(_) if this.ed.is_dirty() => _ = this.save(window, cx),
                        _ => {
                            if let Some(then) = this.after_save.take() {
                                this.finish(then, cx);
                            }
                        }
                    }
                } else if this.file.conflict {
                    this.after_save = then;
                }
            });
        })
        .detach();
    }

    fn saved(&mut self, path: PathBuf, result: Result<Stamp, FileError>, cx: &mut Context<Self>) -> bool {
        self.saved_as(path, result, self.ed.state(), cx)
    }

    /// `state` is the one that was written, which may no longer be the current one.
    fn saved_as(&mut self, path: PathBuf, result: Result<Stamp, FileError>, state: u64, cx: &mut Context<Self>) -> bool {
        cx.notify();
        match result {
            Ok(stamp) => {
                self.ed.mark_saved_as(state);
                self.ai_moved(&path);
                self.file.stamp = Some(stamp);
                self.file.path = Some(path.clone());
                (self.file.conflict, self.file.missing, self.file.failed) = (false, false, None);
                if !self.ed.is_dirty() {
                    let _ = self.file.recovery.clear(&self.file.key);
                    (self.file.kept, self.file.unkept) = (None, false);
                }
                self.remember(&path, cx);
                self.saved_version(cx);
                if let Some(then) = self.after_save.take() {
                    self.finish(then, cx);
                }
                true
            }
            Err(FileError::ChangedOnDisk | FileError::Exists) => {
                self.file.conflict = true;
                self.dialog = Some(Dialog::Conflict);
                false
            }
            Err(e) => {
                self.after_save = None;
                self.file.failed = Some(e.to_string());
                self.say(format!("The document was not saved. {e}"), true, cx);
                false
            }
        }
    }

    /// Writes over the file after a choice in a dialog.
    pub fn save_over(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        self.settle(cx);
        if self.file.saving {
            self.hint("Still saving.", cx);
            return false;
        }
        let result = file::encode(&self.ed.doc).and_then(|bytes| file::save_over(&path, &bytes));
        self.saved(path, result, cx)
    }

    pub fn save_dir(&self) -> PathBuf {
        let own = self.file.path.as_ref().or(self.file.source.as_ref()).and_then(|p| p.parent()).map(Path::to_path_buf);
        own.or_else(|| self.project.as_ref().map(|p| p.root().to_path_buf())).unwrap_or_else(paths::documents_dir)
    }

    pub fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        let name = format!("{}.{EXTENSION}", vouy_design_core::export::sanitize_file_name(&self.ed.doc.name));
        let dir = self.save_dir();
        let picked = cx.prompt_for_new_path(&dir, Some(&name));
        let typed = dir.join(name);
        cx.spawn_in(window, async move |this, cx| {
            let answer = picked.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                // The system dialog already asked before it returned a file that exists.
                Ok(Ok(Some(path))) => this.save_to(path, true, cx),
                Ok(Ok(None)) => this.after_save = None,
                _ => this.ask_path(Ask::SaveAs, typed, window, cx),
            });
        })
        .detach();
    }

    pub fn save_to(&mut self, path: PathBuf, over: bool, cx: &mut Context<Self>) {
        if self.file.saving {
            self.hint("Still saving.", cx);
            return;
        }
        // Nobody was asked about the name with the ending added.
        let over = over && extension(&path) == EXTENSION;
        let path = if extension(&path) == EXTENSION {
            path
        } else {
            let mut name = path.into_os_string();
            name.push(format!(".{EXTENSION}"));
            PathBuf::from(name)
        };
        let old_name = self.ed.doc.name.clone();
        if self.file.path.is_none() || self.file.path.as_deref().map(stem).as_ref() == Some(&old_name) {
            self.ed.doc.name = stem(&path);
        }
        let done = match file::encode(&self.ed.doc) {
            Ok(bytes) if over => file::save_over(&path, &bytes),
            Ok(bytes) => file::save(&path, &bytes, None),
            Err(e) => Err(e),
        };
        match done {
            Err(FileError::Exists) => {
                self.ed.doc.name = old_name;
                self.dialog = Some(Dialog::Replace(path));
                cx.notify();
            }
            done => {
                if done.is_err() {
                    self.ed.doc.name = old_name;
                }
                self.saved(path, done, cx);
            }
        }
    }

    // Leaving

    /// Whether the window can close now. When not, it asks what to do with the changes.
    pub fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.settle(cx);
        if !self.ed.is_dirty() && !self.file.missing {
            let _ = self.file.recovery.clear(&self.file.key);
            return true;
        }
        self.dialog = Some(Dialog::Unsaved(Then::Close));
        window.activate_window();
        cx.notify();
        false
    }

    pub fn finish(&mut self, then: Then, cx: &mut Context<Self>) {
        match then {
            Then::Close => {
                let _ = self.file.recovery.clear(&self.file.key);
                self.closing = true;
                cx.notify();
            }
        }
    }

    // The file on disk, and the safety copy

    pub fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let mut round = 0u32;
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                round = round.wrapping_add(1);
                let look = this.update_in(cx, |this, window, cx| {
                    this.rest(window, cx);
                    this.watch_libraries(cx);
                    this.watch_proposals(window, cx);
                    this.file.path.clone().zip(this.file.stamp.clone())
                });
                let Ok(look) = look else { return };
                if let Some((path, stamp)) = look {
                    let seen = {
                        let (path, stamp) = (path.clone(), stamp.clone());
                        cx.background_executor().spawn(async move { file::changed_on_disk(&path, &stamp) }).await
                    };
                    let _ = this.update(cx, |this, cx| {
                        // A save in the meantime makes this look worthless.
                        if this.file.path.as_ref() == Some(&path) && this.file.stamp.as_ref() == Some(&stamp) {
                            this.seen_on_disk(seen, cx);
                        }
                    });
                }
                if round.is_multiple_of(KEEP_EVERY) {
                    let Ok(job) = this.update(cx, |this, _| this.keep_job()) else { return };
                    if let Some((recovery, key, path, stamp, doc, state)) = job {
                        let stored = cx
                            .background_executor()
                            .spawn({
                                let (recovery, key) = (recovery.clone(), key.clone());
                                async move { file::encode(&doc).and_then(|bytes| recovery.store(&key, path.as_deref(), stamp.as_ref(), &doc.name, &bytes)) }
                            })
                            .await;
                        let kept = this.update(cx, |this, cx| {
                            if this.file.key != key {
                                return false;
                            }
                            if stored.is_ok() {
                                this.file.kept = Some(state);
                            }
                            if this.file.unkept == stored.is_ok() {
                                this.file.unkept = stored.is_err();
                                cx.notify();
                            }
                            if !this.ed.is_dirty() {
                                let _ = this.file.recovery.clear(&this.file.key);
                            }
                            true
                        });
                        // The document was closed on purpose while the copy was written.
                        if !matches!(kept, Ok(true)) {
                            let _ = recovery.clear(&key);
                        }
                    }
                }
            }
        })
        .detach();
    }

    #[allow(clippy::type_complexity)]
    fn keep_job(&self) -> Option<(Arc<Recovery>, String, Option<PathBuf>, Option<Stamp>, vouy_design_core::doc::Document, u64)> {
        let state = self.ed.state();
        if !self.ed.is_dirty() || self.ed.is_live() || self.file.kept == Some(state) {
            return None;
        }
        Some((self.file.recovery.clone(), self.file.key.clone(), self.file.path.clone(), self.file.stamp.clone(), self.ed.doc.clone(), state))
    }

    pub fn seen_on_disk(&mut self, seen: DiskState, cx: &mut Context<Self>) {
        // Our own write changes the file before its new stamp is known here.
        if self.file.saving {
            return;
        }
        let missing = seen == DiskState::Missing;
        if missing != self.file.missing {
            self.file.missing = missing;
            cx.notify();
        }
        if seen != DiskState::Changed || self.file.conflict {
            return;
        }
        let busy = self.gesture.is_some() || self.text.is_some() || self.pen.is_some() || self.ed.is_live();
        if self.unsaved() || busy {
            self.file.conflict = self.unsaved();
            cx.notify();
        } else {
            self.reload(cx);
        }
    }

    /// Takes the version on disk and stays on the same page at the same place. An undo gives back the version from before.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.file.path.clone() else { return };
        match file::load(&path) {
            Ok(loaded) => {
                self.settle(cx);
                let page = self.ed.page();
                let done = self.ed.replace_with(loaded.doc);
                if self.check(done, cx).is_none() {
                    return;
                }
                self.forget();
                self.file.stamp = Some(loaded.stamp);
                (self.file.conflict, self.file.missing, self.file.failed) = (false, false, None);
                let _ = self.file.recovery.clear(&self.file.key);
                (self.file.kept, self.file.unkept) = (None, false);
                self.open_layers.retain(|id| self.ed.doc.nodes.contains_key(id));
                if self.ed.page() != page {
                    self.page_changed();
                }
                self.say("The file changed on disk and was loaded again. Undo brings back the version from before.", false, cx);
            }
            Err(e) => {
                self.file.conflict = true;
                self.say(format!("The file changed on disk and could not be read. {e}"), true, cx);
            }
        }
    }

    pub fn show_recovery(&mut self, cx: &mut Context<Self>) {
        let found = FileState::pending();
        if found.is_empty() {
            self.hint("There is no unsaved work to recover.", cx);
        } else {
            self.dialog = Some(Dialog::Recover(found, None));
        }
        cx.notify();
    }

    /// Opens a copy here while this window is empty, else in a new one. The others stay on offer.
    pub fn open_recovered(&mut self, entry: &recovery::Entry, cx: &mut Context<Self>) {
        self.forget_entry(&entry.key);
        if self.home || self.is_untouched() {
            self.recover(entry, cx);
        } else {
            let entry = entry.clone();
            cx.defer(move |cx| crate::open_recovered(entry, cx));
        }
        cx.notify();
    }

    pub fn recover(&mut self, entry: &recovery::Entry, cx: &mut Context<Self>) {
        let recovery = self.file.recovery.clone();
        match recovery.take(&entry.key) {
            Ok(doc) => {
                self.take(Editor::open(doc));
                (self.file.recovery, self.file.key) = (recovery, entry.key.clone());
                self.ed.mark_unsaved();
                if let Some(path) = &entry.original {
                    self.file.path = Some(path.clone());
                    self.file.stamp = entry.stamp.clone();
                    // When the file moved on since, or nobody knows, saving asks which version to keep.
                    let now = entry.stamp.as_ref().map(|stamp| file::changed_on_disk(path, stamp));
                    self.file.missing = !path.exists();
                    self.file.conflict = !self.file.missing && now != Some(DiskState::Same);
                }
            }
            Err(e) => self.say(format!("This copy could not be opened. {e}"), true, cx),
        }
        cx.notify();
    }

    // Opening and importing

    pub fn ask_path(&mut self, ask: Ask, start: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.behind = self.dialog.replace(Dialog::Path(ask));
        let text = start.display().to_string();
        let field = self.field(Key::Path, &text, window, cx);
        field.update(cx, |f, cx| {
            f.sync(&text, cx);
            f.edit(window, cx);
        });
        cx.notify();
    }

    pub fn pick(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let folder = matches!(
            ask,
            Ask::ExportFolder | Ask::SiteFolder | Ask::PublishFolder | Ask::EntriesFolder | Ask::FigmaFolder | Ask::DesignFolder | Ask::PluginFolder
        );
        let options = PathPromptOptions { files: !folder, directories: folder, multiple: ask == Ask::Import, prompt: Some(ask.verb().into()) };
        let picked = cx.prompt_for_paths(options);
        let start = self.save_dir();
        cx.spawn_in(window, async move |this, cx| {
            let answer = picked.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(Ok(Some(paths))) => this.picked(ask, paths, window, cx),
                Ok(Ok(None)) => {}
                _ => this.ask_path(ask, start, window, cx),
            });
        })
        .detach();
    }

    pub fn picked(&mut self, ask: Ask, mut paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Ask::Open => {
                if let Some(path) = paths.pop() {
                    self.open_path(path, window, cx);
                }
            }
            Ask::Import => self.take_files(paths, None, window, cx),
            Ask::Library => {
                if let Some(path) = paths.pop() {
                    self.library_picked(&path, cx);
                }
            }
            Ask::Data => {
                if let Some(path) = paths.pop() {
                    self.data_file(&path, cx);
                }
            }
            Ask::Screenshot => {
                if let Some(path) = paths.pop() {
                    self.recreate_file(&path, cx);
                }
            }
            Ask::TokensIn => {
                if let Some(path) = paths.pop() {
                    self.tokens_file(&path, cx);
                }
            }
            Ask::TokensOut => {
                if let Some(path) = paths.pop() {
                    self.write_tokens(path, false, cx);
                }
            }
            Ask::Compare | Ask::Merge => {
                if let Some(path) = paths.pop() {
                    self.compare_picked(path, ask == Ask::Merge, cx);
                }
            }
            Ask::Plugin => {
                if let Some(path) = paths.pop() {
                    self.install_plugin(&path, cx);
                }
            }
            Ask::PluginFolder => {
                if let Some(path) = paths.pop() {
                    self.allow_plugin(&path, cx);
                }
            }
            Ask::FillImage => {
                if let Some(path) = paths.pop() {
                    self.use_fill_image(&path, cx);
                }
            }
            Ask::SaveAs => {
                if let Some(path) = paths.pop() {
                    self.save_to(path, false, cx);
                }
            }
            Ask::Motion => {
                if let Some(path) = paths.pop() {
                    self.write_motion_to(path, false, cx);
                }
            }
            Ask::Web | Ask::Gif => {
                if let Some(path) = paths.pop() {
                    self.write_prototype(path, false, cx);
                }
            }
            Ask::SiteFolder => {
                if let Some(path) = paths.pop() {
                    self.export_site(path, cx);
                }
            }
            Ask::PublishFolder => {
                if let Some(path) = paths.pop() {
                    self.ask_publish(path, cx);
                }
            }
            Ask::Entries | Ask::EntriesFolder => {
                if let Some(path) = paths.pop() {
                    self.add_entries(&path, cx);
                }
            }
            Ask::FigmaFolder => {
                if let Some(path) = paths.pop() {
                    self.folder_picked(path, cx);
                }
            }
            Ask::DesignFolder => {
                if let Some(path) = paths.pop() {
                    self.folder_out_picked(path, cx);
                }
            }
            Ask::ExportFolder => {
                if let (Some(path), Some(Dialog::Export(job))) = (paths.pop(), &mut self.dialog) {
                    job.dir = path;
                }
            }
        }
        cx.notify();
    }

    pub fn ask_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(Ask::Open, window, cx);
    }

    pub fn ask_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(Ask::Import, window, cx);
    }

    pub fn ask_fill_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(Ask::FillImage, window, cx);
    }

    pub fn ask_export_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(Ask::ExportFolder, window, cx);
    }

    /// Adds pictures and SVG files to the page, and opens designs, Figma files and web pages as documents of their own.
    pub fn take_files(&mut self, files: Vec<PathBuf>, at: Option<Vec2>, window: &mut Window, cx: &mut Context<Self>) {
        let (open, import): (Vec<_>, Vec<_>) =
            files.into_iter().partition(|p| extension(p) == EXTENSION || (converts(p) && !crate::figma::paste::holds_layers(p)));
        if !import.is_empty() {
            self.import_files(import, at, cx);
        }
        for path in open {
            self.open_path(path, window, cx);
        }
    }

    /// Adds SVG files and pictures to the page. The files themselves are only read.
    pub fn import_files(&mut self, files: Vec<PathBuf>, at: Option<Vec2>, cx: &mut Context<Self>) {
        self.settle(cx);
        let (pages, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|p| crate::figma::paste::is_html(p));
        pages.iter().for_each(|p| self.import_html(p, at, cx));
        let mut p = at.unwrap_or_else(|| self.middle());
        let page = self.ed.page();
        let mut added = Vec::new();
        for path in files {
            let name = stem(&path);
            let made = match extension(&path).as_str() {
                "svg" => read_limited(&path, MAX_SVG).map_err(|e| e.to_string()).and_then(|bytes| {
                    let text = String::from_utf8(bytes).map_err(|_| "It is not a text file.".to_string())?;
                    let (id, notes) = self.ed.import_svg_with_notes(&text, &name, page, p).map_err(|e| e.to_string())?;
                    if !notes.is_empty() {
                        self.say(format!("{name}: {}", notes.join(" ")), false, cx);
                    }
                    Ok(id)
                }),
                "png" | "jpg" | "jpeg" | "webp" | "gif" => {
                    read_image(&path).map_err(|e| e.to_string()).and_then(|bytes| self.ed.insert_image(bytes, &name, page, p).map_err(|e| e.to_string()))
                }
                EXTENSION => Err("Open it instead of importing it.".into()),
                _ if converts(&path) => Err("Open it instead of importing it.".into()),
                _ => Err("Only SVG, PNG, JPEG, WebP and GIF files can be imported.".into()),
            };
            match made {
                Ok(id) => {
                    added.push(id);
                    p = Vec2::new(p.x + 24., p.y + 24.);
                }
                Err(e) => self.say(format!("{name} was not imported. {e}"), true, cx),
            }
        }
        if !added.is_empty() {
            self.ed.select(added);
        }
        cx.notify();
    }

    // Clipboard

    pub fn copy(&mut self, ids: &[NodeId], cx: &mut Context<Self>) -> bool {
        match self.ed.copy(ids) {
            Some(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                true
            }
            None => false,
        }
    }

    pub fn paste(&mut self, at: Option<Vec2>, cx: &mut Context<Self>) {
        self.settle(cx);
        let item = cx.read_from_clipboard();
        if self.paste_from_figma(item.as_ref(), at, cx) {
            return;
        }
        let Some(item) = item else { return };
        let mid = at.unwrap_or_else(|| self.middle());
        let page = self.ed.page();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    let made = self.ed.insert_image(image.bytes.clone(), "Image", page, mid);
                    self.check(made, cx);
                    return;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    self.import_files(paths.paths().to_vec(), at, cx);
                    return;
                }
                ClipboardEntry::String(_) => {}
            }
        }
        let Some(text) = item.text().filter(|t| !t.trim().is_empty()) else { return };
        if ops::is_clip(&text) || vouy_design_core::svg::looks_like_svg(&text) {
            let svg = !ops::is_clip(&text);
            let made = self.ed.paste(&text, None, if svg { Some(mid) } else { at });
            self.check(made, cx);
            return;
        }
        if at.is_none() && self.paste_into(&text, cx) {
            return;
        }
        let made = canvas::new_text(&mut self.ed, mid).and_then(|id| self.ed.set_text(id, &text));
        self.check(made, cx);
    }

    // Export

    pub fn show_export(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let selected = self.ed.top_selection();
        let page = self.ed.page_node();
        let frames: Vec<NodeId> =
            page.children.iter().copied().filter(|id| self.ed.doc.get(*id).is_some_and(|n| n.visible && n.kind.frame_props().is_some())).collect();
        let layers = if !selected.is_empty() { selected } else { frames };
        if page.children.is_empty() {
            self.hint("There is nothing on this page to export yet.", cx);
            return;
        }
        let whole_page = layers.is_empty();
        let job = ExportJob {
            serial: ExportJob::next(),
            layers,
            whole_page,
            files: None,
            code: None,
            every_page: true,
            format: Some(ExportFormat::Png),
            scale: 1.,
            dir: self.export_dir(),
            over: false,
            busy: false,
        };
        self.dialog = Some(Dialog::Export(job));
        cx.notify();
    }

    fn export_dir(&self) -> PathBuf {
        let own = self.file.path.as_deref().or(self.file.source.as_deref());
        match &self.project {
            Some(project) => project.default_dir(own),
            None => own.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(paths::documents_dir),
        }
    }

    /// Asks where to put the files that export settings ask for. `all` are those of the whole document.
    pub fn show_files(&mut self, files: Vec<ops::ExportJob>, all: bool, cx: &mut Context<Self>) {
        if files.is_empty() {
            self.hint("No layer has export settings yet. Select one and add them under Export at the end of the Design tab.", cx);
            return;
        }
        let files = Some(Files { all, list: files });
        let job = ExportJob {
            serial: ExportJob::next(),
            layers: Vec::new(),
            whole_page: false,
            files,
            code: None,
            every_page: true,
            format: None,
            scale: 1.,
            dir: self.export_dir(),
            over: false,
            busy: false,
        };
        self.dialog = Some(Dialog::Export(job));
        cx.notify();
    }

    /// Offers the pictures that the code of the selection refers to.
    pub fn show_code_assets(&mut self, cx: &mut Context<Self>) {
        let layers = self.ed.top_selection();
        let names = ops::code_assets(&self.ed.doc, &layers).into_iter().map(|(name, _)| name).collect();
        let job = ExportJob {
            serial: ExportJob::next(),
            layers,
            whole_page: false,
            files: None,
            code: Some(names),
            every_page: true,
            format: None,
            scale: 1.,
            dir: self.export_dir(),
            over: false,
            busy: false,
        };
        self.dialog = Some(Dialog::Export(job));
        cx.notify();
    }

    pub fn export(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Export(job)) = &mut self.dialog else { return };
        if job.busy {
            return;
        }
        job.busy = true;
        let job = job.clone();
        let serial = job.serial;
        let doc = self.ed.doc.clone();
        let page = self.ed.page();
        let project = self.project.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let folder = job.dir.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Deeply nested layers need more stack than the threads of the pool have.
                    let work = std::thread::Builder::new().stack_size(32 << 20).spawn(move || job.write(&doc, page, project.as_ref()));
                    work.map_err(|e| e.to_string())?.join().unwrap_or_else(|_| Err("The picture could not be drawn.".into()))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok((names, failed, notes)) => {
                        if matches!(&this.dialog, Some(Dialog::Export(job)) if job.serial == serial) {
                            this.dialog = None;
                        }
                        let what = if names.len() == 1 { names[0].clone() } else { format!("{} files", names.len()) };
                        let mut text = format!("Exported {what} to {}.", folder.display());
                        match notes.as_slice() {
                            [] => {}
                            [only] => text += &format!(" {only}"),
                            _ => text += " Some parts are pictures or shapes in the PDF.",
                        }
                        if let Some(first) = failed.first() {
                            text += &format!(" {} failed. {first}", failed.len());
                        }
                        this.say(text, !failed.is_empty(), cx);
                    }
                    Err(e) => {
                        if let Some(Dialog::Export(job)) = &mut this.dialog
                            && job.serial == serial
                        {
                            job.busy = false;
                        }
                        this.say(e, true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// What export settings ask for.
#[derive(Clone)]
pub struct Files {
    pub all: bool,
    pub list: Vec<ops::ExportJob>,
}

/// The names of the files that were written, why others were not, and what a PDF could only hold as a picture.
type Exported = (Vec<String>, Vec<String>, Vec<String>);

#[derive(Clone)]
pub struct ExportJob {
    /// Tells the dialog of this export from one that was opened later.
    pub serial: u64,
    pub layers: Vec<NodeId>,
    /// Loose layers without a frame are exported together.
    pub whole_page: bool,
    /// The files of export settings, in place of the layers, the format and the scale.
    pub files: Option<Files>,
    /// The names of the pictures that the code of the layers refers to. Set when these are wanted.
    pub code: Option<Vec<String>>,
    /// Whether the files of all pages are wanted, or only those of the page that shows.
    pub every_page: bool,
    /// `None` is one PDF with a page for each frame.
    pub format: Option<ExportFormat>,
    pub scale: f32,
    pub dir: PathBuf,
    pub over: bool,
    pub busy: bool,
}

impl ExportJob {
    fn next() -> u64 {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        SERIAL.fetch_add(1, Ordering::Relaxed)
    }

    pub fn wanted(&self, page: NodeId) -> Vec<ops::ExportJob> {
        let list = self.files.iter().flat_map(|f| &f.list);
        list.filter(|f| self.every_page || f.page == page).cloned().collect()
    }

    fn put(&self, name: &str, bytes: &[u8], project: Option<&vouy_design_core::bridge::Project>) -> Result<(), String> {
        let done = match project.filter(|p| self.dir.starts_with(p.root())) {
            Some(project) => project.return_to(&self.dir, name, bytes, self.over).map(|_| ()).map_err(|e| e.to_string()),
            None => file::write_atomic(&self.dir.join(name), bytes, self.over).map_err(|e| e.to_string()),
        };
        done.map_err(|e| format!("{name} was not exported. {e}"))
    }

    /// Writes one file after the other, because all of them together may not fit in memory. One that fails does not stop the rest.
    fn write_files(
        &self,
        doc: &vouy_design_core::doc::Document,
        page: NodeId,
        project: Option<&vouy_design_core::bridge::Project>,
    ) -> Result<Exported, String> {
        let wanted = self.wanted(page);
        let (mut names, mut failed, _): Exported = Default::default();
        let mut exporter = vouy_design_core::tools::Exporter::new(doc.clone());
        for file in &wanted {
            let taken = |n: &str| {
                let same = |have: &str| have.eq_ignore_ascii_case(n);
                names.iter().any(|have| same(have))
                    || (!self.over && (self.dir.join(n).exists() || wanted.iter().any(|f| f.file != file.file && same(&f.file))))
            };
            let name = free_name(&file.file, taken);
            let made = exporter.render(file.node, &file.preset).map_err(|e| format!("{name} was not exported. {e}"));
            match made.and_then(|bytes| self.put(&name, &bytes, project)) {
                Ok(()) => names.push(name),
                Err(e) => failed.push(e),
            }
        }
        if names.is_empty() {
            Err(failed.into_iter().next().unwrap_or_else(|| "There is nothing to export on this page.".into()))
        } else {
            Ok((names, failed, exporter.notes))
        }
    }

    /// The names stay as they are, because the code has them.
    fn write_assets(&self, doc: &vouy_design_core::doc::Document, project: Option<&vouy_design_core::bridge::Project>) -> Result<Exported, String> {
        let (mut names, mut failed, _): Exported = Default::default();
        for (name, bytes) in ops::code_assets(doc, &self.layers) {
            let path = self.dir.join(&name);
            let there = !self.over && path.exists();
            let same = there && std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(&path).is_ok_and(|b| b == bytes);
            match if same { Ok(()) } else { self.put(&name, &bytes, project) } {
                Ok(()) => names.push(name),
                Err(e) => failed.push(e),
            }
        }
        if names.is_empty() { Err(failed.into_iter().next().unwrap_or_else(|| "The code has no pictures.".into())) } else { Ok((names, failed, Vec::new())) }
    }

    /// Renders everything first, so a failure leaves no half finished set of files behind.
    fn write(&self, doc: &vouy_design_core::doc::Document, page: NodeId, project: Option<&vouy_design_core::bridge::Project>) -> Result<Exported, String> {
        if self.files.is_some() {
            return self.write_files(doc, page, project);
        }
        if self.code.is_some() {
            return self.write_assets(doc, project);
        }
        let ids = if self.whole_page { vec![page] } else { self.layers.clone() };
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut notes = Vec::new();
        let mut add = |name: String, bytes| {
            files.push((free_name(&name, |n| files.iter().any(|(have, _)| have.eq_ignore_ascii_case(n)) || (!self.over && self.dir.join(n).exists())), bytes));
        };
        if let Some(format) = self.format {
            let setting = ExportSetting { scale: ExportScale::Factor(self.scale), format };
            for id in ids {
                let node = doc.get(id).ok_or("One of the layers is gone.")?;
                let bytes = render(doc, id, format, self.scale).map_err(|e| format!("{} was not exported. {e}", node.name))?;
                let name = if matches!(node.kind, NodeKind::Page { .. }) { &doc.name } else { &node.name };
                add(setting.file_name(name), bytes);
            }
        } else {
            let one = if let [id] = ids.as_slice() { doc.get(*id).filter(|_| !self.whole_page) } else { None };
            let what = if self.whole_page { What::Page(page) } else { What::Layers(ids) };
            let name = export::sanitize_file_name(one.map_or(&doc.name, |n| &n.name));
            let (bytes, said) = vouy_design_core::tools::render_noted(doc.clone(), &what, Format::Pdf, 1.).map_err(|e| e.to_string())?;
            notes = said;
            add(format!("{name}.pdf"), bytes);
        }
        for (name, bytes) in &files {
            self.put(name, bytes, project)?;
        }
        Ok((files.into_iter().map(|(name, _)| name).collect(), Vec::new(), notes))
    }
}

/// The bytes of one exported layer, or the reason there are none.
fn render(doc: &vouy_design_core::doc::Document, id: NodeId, format: ExportFormat, scale: f32) -> Result<Vec<u8>, String> {
    if format.is_raster() {
        let (w, h) = export::render_size(doc, id, scale).ok_or("It has nothing to show.")?;
        if w >= MAX_SIDE || h >= MAX_SIDE || w as u64 * h as u64 > MAX_PIXELS {
            return Err(format!("A picture of {w} × {h} pixels is too large. Choose a smaller scale."));
        }
    }
    let bytes = ExportSetting { scale: ExportScale::Factor(scale), format }.render(doc, id);
    if bytes.is_empty() { Err("It has nothing to show.".into()) } else { Ok(bytes) }
}

/// `card.png`, then `card 2.png` and so on.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut out = name.to_string();
    let mut n = 2;
    while taken(&out) {
        out = format!("{stem} {n}.{ext}");
        n += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_are_taken_get_a_number() {
        assert_eq!(free_name("card.png", |_| false), "card.png");
        assert_eq!(free_name("card.png", |n| n == "card.png" || n == "card 2.png"), "card 3.png");
        assert_eq!(free_name("a.b@2x.png", |n| n == "a.b@2x.png"), "a.b@2x 2.png");
    }

    #[test]
    fn names_and_kinds_come_from_the_path() {
        assert_eq!(extension(Path::new("/a/Logo.SVG")), "svg");
        assert_eq!(stem(Path::new("/a/Logo.SVG")), "Logo");
        assert_eq!(stem(Path::new("/")), "Untitled");
    }
}
