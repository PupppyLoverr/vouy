//! Dialogs that stop everything else: export, unsaved changes, conflicts, recovery, shortcuts and about.

use std::path::PathBuf;

use gpui::{AnyElement, ClickEvent, Context, FontWeight, MouseButton, Role, SharedString, Window, div, prelude::*, px};
use vouy_design_core::bridge;
use vouy_design_core::doc::ExportFileFormat;
use vouy_design_core::export::ExportFormat;
use vouy_design_core::recovery::Entry;

use crate::commands::{self, Cmd, Kind};
use crate::documents::{ExportJob, FileState};
use crate::extra::ExtraSheet;
use crate::figma::folder::FolderJob;
use crate::overlays::notes::Notes;
use crate::overlays::prototype::{GifJob, WebJob};
use crate::panels::right::Key;
use crate::panels::right::design::export::scale_text;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

pub enum Dialog {
    Shortcuts,
    About,
    Rename,
    Export(ExportJob),
    Unsaved(Then),
    Conflict,
    Replace(PathBuf),
    /// The copies that were left behind, and the key of the one that may be deleted after another question.
    Recover(Vec<Entry>, Option<String>),
    Notes(Notes),
    /// Types a path where the desktop has no file dialog.
    Path(Ask),
    /// The updates of a library, with the keys of those to take over.
    Updates(String, std::collections::BTreeSet<String>),
    /// Addresses a prototype wants to open. Nothing is opened without an answer.
    Link(Vec<String>),
    Web(WebJob),
    /// What plays differently in the web page.
    WebNotes(Vec<String>),
    SiteNotes(Vec<String>),
    /// What to look at before the site goes out.
    SiteReport(Vec<String>),
    /// The site would be pushed from this folder, to what the second part names.
    SitePublish(PathBuf, String),
    /// The site would replace these files in the folder.
    SiteReplace(PathBuf, Vec<String>),
    Gif(GifJob),
    Folder(FolderJob),
    Extra(ExtraSheet),
    /// A file that goes along with a request, shown large.
    Look(PathBuf),
}

/// What happens once the changes are saved or given up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Then {
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Open,
    Import,
    FillImage,
    SaveAs,
    ExportFolder,
    SiteFolder,
    PublishFolder,
    /// A CSV file with entries for the website, or a folder with Markdown files.
    Entries,
    EntriesFolder,
    /// The folder with Figma files, and the one for the designs.
    FigmaFolder,
    DesignFolder,
    Library,
    Web,
    Gif,
    /// The files of an animation.
    Motion,
    Data,
    /// A picture to rebuild.
    Screenshot,
    TokensIn,
    TokensOut,
    Compare,
    Merge,
    Plugin,
    PluginFolder,
}

impl Ask {
    pub fn verb(self) -> &'static str {
        match self {
            Ask::Open => "Open",
            Ask::Import | Ask::TokensIn => "Import",
            Ask::FillImage => "Use image",
            Ask::SaveAs | Ask::Web | Ask::Gif | Ask::Motion | Ask::TokensOut => "Save",
            Ask::ExportFolder | Ask::SiteFolder | Ask::PublishFolder | Ask::EntriesFolder | Ask::FigmaFolder | Ask::DesignFolder => "Choose folder",
            Ask::Library => "Use as library",
            Ask::Data | Ask::Entries => "Use data",
            Ask::Screenshot => "Recreate",
            Ask::Compare => "Compare",
            Ask::Merge => "Merge",
            Ask::Plugin => "Add plugin",
            Ask::PluginFolder => "Allow this folder",
        }
    }
}

impl Dialog {
    pub fn has_fields(&self) -> bool {
        matches!(self, Dialog::Path(_) | Dialog::Rename | Dialog::Extra(ExtraSheet::Versions | ExtraSheet::Live))
    }
}

/// Files that the export dialog names one by one.
const LISTED: usize = 100;

type Action = Box<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

impl Workspace {
    pub fn dialog_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let body = match self.dialog.as_ref()? {
            Dialog::Shortcuts => self.shortcuts(cx),
            Dialog::About => self.about(cx),
            Dialog::Rename => self.rename_dialog(window, cx),
            Dialog::Extra(sheet) => {
                let sheet = *sheet;
                self.extra_sheet(sheet, window, cx)
            }
            Dialog::Export(job) => self.export_dialog(job.clone(), cx),
            Dialog::Unsaved(then) => {
                let then = *then;
                self.ask(
                    "Save the changes?",
                    if self.unsaved() {
                        format!("{} has changes that are not saved.", self.ed.doc.name)
                    } else {
                        format!("The file of {} was moved or deleted. Save writes it again.", self.ed.doc.name)
                    },
                    vec![
                        ("Discard", false, Box::new(move |this, _, cx| this.finish(then, cx))),
                        ("Cancel", false, Box::new(|this, _, _| this.after_save = None)),
                        ("Save", true, Box::new(move |this, window, cx| this.save_then(then, window, cx))),
                    ],
                    cx,
                )
            }
            Dialog::Conflict => self.ask(
                "The file changed on disk",
                "Another program wrote to this file since it was opened here. Save your version under a new name to keep both.".into(),
                vec![
                    (
                        "Load theirs",
                        false,
                        Box::new(|this, _, cx| {
                            this.after_save = None;
                            this.reload(cx);
                        }),
                    ),
                    (
                        "Replace theirs",
                        false,
                        Box::new(|this, _, cx| {
                            if let Some(path) = this.file.path.clone() {
                                this.save_over(path, cx);
                            }
                        }),
                    ),
                    ("Save a copy", true, Box::new(|this, window, cx| this.save_as(window, cx))),
                ],
                cx,
            ),
            Dialog::Replace(path) => {
                let path = path.clone();
                self.ask(
                    "Replace the file?",
                    format!("{} already exists.", path.display()),
                    vec![
                        ("Cancel", false, Box::new(|this, _, _| this.after_save = None)),
                        ("Replace", true, Box::new(move |this, _, cx| this.save_to(path.clone(), true, cx))),
                    ],
                    cx,
                )
            }
            Dialog::Recover(entries, asked) => self.recover_dialog(entries.clone(), asked.clone(), cx),
            Dialog::Notes(notes) => self.notes_dialog(notes, cx),
            Dialog::Path(ask) => self.path_dialog(*ask, window, cx),
            Dialog::Updates(id, chosen) => self.updates_dialog(id.clone(), chosen.clone(), cx),
            Dialog::Link(list) => self.link_dialog(list.clone(), cx),
            Dialog::Web(job) => self.web_dialog(job.clone(), cx),
            Dialog::WebNotes(notes) => self.web_notes_dialog("The web page is saved", notes.clone(), cx),
            Dialog::SiteNotes(notes) => self.web_notes_dialog("The website is saved", notes.clone(), cx),
            Dialog::SiteReport(lines) => self.web_notes_dialog("Speed and accessibility", lines.clone(), cx),
            Dialog::SitePublish(folder, to) => {
                let folder = folder.clone();
                let text = format!("The files of the site are written over those in {}, committed and pushed to {to}.", folder.display());
                self.ask(
                    "Publish the site?",
                    text,
                    vec![("Cancel", false, Box::new(|_, _, _| {})), ("Publish", true, Box::new(move |this, _, cx| this.publish_site(folder.clone(), cx)))],
                    cx,
                )
            }
            Dialog::SiteReplace(folder, there) => {
                let folder = folder.clone();
                self.ask(
                    "Replace the files of the site?",
                    Self::site_replace_text(&folder, there),
                    vec![("Cancel", false, Box::new(|_, _, _| {})), ("Replace", true, Box::new(move |this, _, cx| this.write_site(folder.clone(), true, cx)))],
                    cx,
                )
            }
            Dialog::Gif(job) => self.gif_dialog(job.clone(), cx),
            Dialog::Folder(job) => self.folder_dialog(job.clone(), cx),
            Dialog::Look(path) => {
                let path = path.clone();
                self.look_sheet(path, window, cx)
            }
        };
        let t = Theme::get(cx);
        let busy = matches!(&self.dialog, Some(Dialog::Folder(job)) if job.running());
        let light = !busy
            && !matches!(
                self.dialog,
                Some(Dialog::Unsaved(_) | Dialog::Conflict | Dialog::Replace(_) | Dialog::SiteReplace(..) | Dialog::SitePublish(..) | Dialog::Recover(..))
            );
        let scrim = div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::hsla(0., 0., 0., if t.dark { 0.5 } else { 0.22 }))
            .when(light, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.behind = None;
                        this.close_dialog(window, cx);
                    }),
                )
            })
            // A window without a system title bar can still be moved while something is asked.
            .child(ui::window_drag(div().absolute().top_0().left_0().right_0().h(px(crate::shell::BAR)).occlude()))
            .children(self.controls_above(window, cx))
            .child(div().track_focus(&self.sheet).key_context("Dialog").on_key_down(cx.listener(Self::sheet_key)).child(body));
        Some(gpui::deferred(scrim).priority(3).into_any_element())
    }

    fn save_then(&mut self, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        self.after_save = Some(then);
        self.save(window, cx);
    }

    /// Enter takes the marked answer, except where that would replace a file.
    pub fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.dialog {
            Some(Dialog::Export(_)) => self.export(cx),
            Some(Dialog::Folder(_)) => self.confirm_folder(window, cx),
            Some(Dialog::Updates(..)) => self.take_updates(window, cx),
            Some(Dialog::Rename) => self.rename_all(window, cx),
            Some(Dialog::Web(_) | Dialog::Gif(_)) => self.save_prototype(window, cx),
            Some(Dialog::WebNotes(_) | Dialog::SiteNotes(_) | Dialog::SiteReport(_)) => self.close_dialog(window, cx),
            Some(Dialog::Notes(_) | Dialog::Look(_)) => self.close_dialog(window, cx),
            Some(Dialog::Extra(sheet)) => self.confirm_extra(sheet, window, cx),
            Some(Dialog::Unsaved(then)) => {
                self.dialog = None;
                self.save_then(then, window, cx);
            }
            Some(Dialog::Conflict) => {
                self.dialog = None;
                self.save_as(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn sheet(&self, width: f32, title: &'static str, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = Theme::get(cx);
        ui::float(&t)
            .id("sheet")
            .role(Role::Dialog)
            .aria_label(title)
            .w(px(width))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .rounded(px(18.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child(title))
    }

    /// For sheets without a button at the end.
    fn sheet_close(&self, cx: &mut Context<Self>) -> AnyElement {
        let close = ui::tool("sheet-close", "close", false, true, cx).debug_selector(|| "sheet-close".into()).tip("Close");
        let close = close.on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx)));
        div().absolute().top(px(16.)).right(px(16.)).child(close).into_any_element()
    }

    fn ask(&self, title: &'static str, text: String, actions: Vec<(&'static str, bool, Action)>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let buttons = actions.into_iter().map(|(label, primary, act)| {
            ui::button(label, label, primary, cx).debug_selector(move || format!("answer-{label}")).on_click(cx.listener(move |this, _, window, cx| {
                this.dialog = None;
                window.focus(&this.focus, cx);
                act(this, window, cx);
                cx.notify();
            }))
        });
        let buttons: Vec<_> = buttons.collect();
        self.sheet(380., title, cx)
            .child(div().text_size(px(12.5)).text_color(t.muted).child(text))
            .child(div().flex().justify_end().gap(px(8.)).children(buttons))
            .into_any_element()
    }

    fn shortcuts(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let recording = self.recording.as_ref().map(|r| r.0);
        let row = |cmd: Cmd, key: String, cx: &mut Context<Self>| {
            let on = recording == Some(cmd);
            let key = if on { "Press keys".to_string() } else { key };
            div()
                .id(SharedString::from(format!("key-of-{}", cmd.label())))
                .debug_selector(move || format!("key-of-{}", cmd.label()))
                .role(Role::Button)
                .aria_label(SharedString::from(format!("Change the shortcut for {}, now {}", cmd.label(), if key.is_empty() { "none" } else { &key })))
                .tab_index(0)
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .when(on, |d| d.bg(t.selected))
                .on_click(cx.listener(move |this, _, window, cx| this.record_keys(cmd, window, cx)))
                .h(px(24.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.5))
                .child(div().flex_1().min_w_0().truncate().text_color(t.soft).child(cmd.label()))
                .child(div().flex_none().text_color(t.faint).child(key))
        };
        let group = |(kind, name): (Kind, &'static str), cx: &mut Context<Self>| {
            let rows: Vec<_> = commands::listed().filter(|c| c.kind() == kind).map(|c| row(c, c.hint().unwrap_or_default(), cx)).collect();
            div().pb(px(16.)).flex().flex_col().child(div().pb(px(4.)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(name)).children(rows)
        };
        // Tools and files, editing and the view, and the long list of arranging with the points.
        let scroll = self.scrolls.shortcuts.clone();
        let wide = self.area.size.width > px(1000.);
        let mut made = Vec::new();
        for list in columns(wide) {
            let groups: Vec<_> = list.iter().map(|&i| group(Kind::ALL[i], cx)).collect();
            made.push(div().flex_1().min_w_0().flex().flex_col().children(groups));
        }
        let figma = self.prefs.figma_keys;
        let preset = |id: &'static str, name: &'static str, on: bool, value: bool, cx: &mut Context<Self>| {
            ui::word(id, name, on, cx).debug_selector(move || id.into()).on_click(cx.listener(move |this, _, _, cx| this.use_preset(value, cx)))
        };
        let presets = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(preset("keys-own", "vo.uy keys", !figma, false, cx))
            .child(preset("keys-figma", "Figma keys", figma, true, cx))
            .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(t.faint).child("Click a command, then press its new keys. Backspace removes them."));
        self.sheet(if wide { 920. } else { 640. }, "Keyboard shortcuts", cx)
            .child(self.sheet_close(cx))
            .child(presets)
            .child(
                div()
                    .child(
                        ui::scrolls(div().id("shortcut-list"), &scroll)
                            .max_h((self.area.size.height - px(210.)).max(px(200.)))
                            .pr(px(12.))
                            .child(div().flex().gap(px(36.)).children(made)),
                    )
                    .child(ui::scroll_bar(&scroll, cx)),
            )
            .child(div().text_size(px(12.5)).text_color(t.faint).child(format!(
                "Hold Space to pan. Turn the wheel with {} to zoom. Hold Shift to keep proportions, Alt to resize from the middle.",
                if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" }
            )))
            .into_any_element()
    }

    fn about(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let line = |text: String| div().text_size(px(12.5)).text_color(t.muted).child(text);
        self.sheet(400., "vo.uy Design", cx)
            .child(self.sheet_close(cx))
            .child(line(format!("Version {}. Free software under AGPL-3.0-or-later.", bridge::VERSION)))
            .child(line(self.vouy_line()))
            .child(line("The document engine is based on desigma. Icons are from Hugeicons, the typeface is Geist. Their licenses come with the app.".into()))
            .into_any_element()
    }

    fn export_dialog(&self, job: ExportJob, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        fn set(this: &mut Workspace, cx: &mut Context<Workspace>, f: impl Fn(&mut ExportJob)) {
            if let Some(Dialog::Export(job)) = &mut this.dialog {
                f(job);
            }
            cx.notify();
        }
        let what = if job.whole_page {
            format!("Everything on {}", self.ed.page_node().name)
        } else if let [id] = job.layers.as_slice() {
            self.ed.doc.get(*id).map(|n| n.name.clone()).unwrap_or_default()
        } else {
            format!("{} layers, {}", job.layers.len(), if job.format.is_some() { "one file each" } else { "one page each" })
        };
        let raster = job.files.is_none() && job.code.is_none() && job.format.is_some_and(|f| f.is_raster());
        let formats = ExportFormat::ALL.iter().map(|f| (Some(*f), f.label())).chain([(None, "PDF")]);
        let formats: Vec<_> = formats
            .map(|(f, name)| ui::word(name, name, f == job.format, cx).on_click(cx.listener(move |this, _, _, cx| set(this, cx, |job| job.format = f))))
            .collect();
        let scales = [(0.5, "0.5x"), (1., "1x"), (2., "2x"), (3., "3x"), (4., "4x")]
            .map(|(s, name)| ui::word(name, name, s == job.scale, cx).on_click(cx.listener(move |this, _, _, cx| set(this, cx, |job| job.scale = s))));
        let row = |label: &'static str, content: AnyElement| {
            div().min_h(px(28.)).flex().items_center().gap(px(10.)).child(div().w(px(64.)).flex_none().text_color(t.faint).child(label)).child(content)
        };
        let folder = ui::stop(div().id("export-folder"))
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(8.))
            .bg(t.field)
            .cursor_pointer()
            .hover(|s| s.bg(t.selected))
            .child(ui::icon("folder", 12., t.faint))
            .child(div().flex_1().min_w_0().truncate().child(job.dir.display().to_string()))
            .on_click(cx.listener(|this, _, window, cx| this.ask_export_folder(window, cx)));
        let over = job.over;
        let wanted = job.wanted(self.ed.page());
        let all = job.files.as_ref().is_some_and(|f| f.all);
        let files = job.files.is_some().then(|| {
            let line = |f: &vouy_design_core::ops::ExportJob| {
                let size = match f.preset.format {
                    ExportFileFormat::Png | ExportFileFormat::Jpg => scale_text(f.preset.constraint),
                    _ => String::new(),
                };
                let name = div().flex_1().min_w_0().truncate().child(f.file.clone());
                div().h(px(22.)).flex().flex_none().items_center().gap(px(8.)).child(name).child(div().flex_none().text_color(t.faint).child(size))
            };
            let more = wanted.len().saturating_sub(LISTED);
            div()
                .id("export-files")
                .flex_1()
                .min_w_0()
                .max_h(px(180.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(wanted.iter().take(LISTED).map(line).collect::<Vec<_>>())
                .when(more > 0, |d| d.child(div().text_color(t.faint).child(format!("and {more} more"))))
                .when(wanted.is_empty(), |d| d.child(div().text_color(t.faint).child("No layer on this page has export settings")))
        });
        let files = files.or_else(|| {
            let names = job.code.as_ref()?;
            let more = names.len().saturating_sub(LISTED);
            let list = div().id("export-files").flex_1().min_w_0().max_h(px(180.)).overflow_y_scroll().flex().flex_col();
            let rows = names.iter().take(LISTED).map(|name| div().h(px(22.)).flex_none().truncate().child(name.clone()));
            Some(list.children(rows).when(more > 0, |d| d.child(div().text_color(t.faint).child(format!("and {more} more")))))
        });
        let pages = [(true, "All pages"), (false, "This page")].map(|(every, name)| {
            let on = job.every_page == every;
            ui::word(name, name, on, cx)
                .debug_selector(move || name.into())
                .on_click(cx.listener(move |this, _, _, cx| set(this, cx, |job| job.every_page = every)))
        });
        let pages = (all && self.ed.doc.pages.len() > 1).then(|| row("Pages", div().flex().gap(px(2.)).children(pages).into_any_element()));
        let one = files.is_none();
        let title = if job.code.is_some() {
            "Export pictures for the code"
        } else if all {
            "Export all"
        } else {
            "Export"
        };
        self.sheet(420., title, cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(pages)
                    .children(files.map(|list| row("Files", list.into_any_element()).items_start()))
                    .when(one, |d| {
                        d.child(row("Layers", div().flex_1().min_w_0().truncate().child(what).into_any_element()))
                            .child(row("Format", div().flex().gap(px(2.)).children(formats).into_any_element()))
                    })
                    .when(raster, |d| d.child(row("Size", div().flex().gap(px(2.)).children(scales).into_any_element())))
                    .child(row("Folder", folder.into_any_element()))
                    .child(row(
                        "Replace",
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .child(div().flex_1().text_color(t.muted).child(if over {
                                "Files with the same name are replaced"
                            } else if job.code.is_some() {
                                "Files that exist stay as they are"
                            } else {
                                "New files get a number"
                            }))
                            .child(
                                ui::toggle("export-over", over, cx)
                                    .aria_label("Replace files with the same name")
                                    .on_click(cx.listener(move |this, _, _, cx| set(this, cx, |job| job.over = !over))),
                            )
                            .into_any_element(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui::button("export-cancel", "Cancel", false, cx).on_click(cx.listener(|this, _, window, cx| {
                        this.dialog = None;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    })))
                    .child(
                        ui::button("export-go", if job.busy { "Exporting" } else { "Export" }, true, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                    ),
            )
            .into_any_element()
    }

    fn recover_dialog(&self, entries: Vec<Entry>, asked: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = entries.into_iter().enumerate().map(|(i, entry)| {
            let place = entry.original.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Never saved".into());
            let (open, drop) = (entry.clone(), entry.key.clone());
            let ask = |asked: Option<String>| {
                move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                    if let Some(Dialog::Recover(_, now)) = &mut this.dialog {
                        *now = asked.clone();
                    }
                    cx.notify();
                }
            };
            let buttons = if asked.as_ref() == Some(&entry.key) {
                [
                    ui::word(("recover-keep", i), "Keep", false, cx).on_click(cx.listener(ask(None))),
                    ui::button(("recover-delete", i), "Delete for good", true, cx).debug_selector(move || format!("recover-delete-{i}")).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Err(e) = FileState::discard(&drop) {
                                this.say(e.to_string(), true, cx);
                            }
                            this.forget_entry(&drop);
                            cx.notify();
                        },
                    )),
                ]
            } else {
                [
                    ui::word(("recover-drop", i), "Discard", false, cx)
                        .debug_selector(move || format!("recover-drop-{i}"))
                        .on_click(cx.listener(ask(Some(drop)))),
                    ui::button(("recover-open", i), "Open", true, cx)
                        .debug_selector(move || format!("recover-open-{i}"))
                        .on_click(cx.listener(move |this, _, _, cx| this.open_recovered(&open, cx))),
                ]
            };
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().text_size(px(12.5)).child(entry.name.clone()))
                        .child(div().truncate().text_size(px(11.5)).text_color(t.faint).child(format!("{place}, {}", ago(entry.saved_at)))),
                )
                .children(buttons)
        });
        let rows: Vec<_> = rows.collect();
        self.sheet(440., "Unsaved work was found", cx)
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(t.muted)
                    .child("vo.uy Design ended before these changes were saved. You find them again under Recover unsaved work in the menu."),
            )
            .child(div().id("recover-list").max_h(px(280.)).overflow_y_scroll().flex().flex_col().gap(px(10.)).children(rows))
            .child(div().flex().justify_end().child(ui::button("recover-later", "Not now", false, cx).on_click(cx.listener(|this, _, _, cx| {
                this.dialog = None;
                cx.notify();
            }))))
            .into_any_element()
    }

    pub fn forget_entry(&mut self, key: &str) {
        if let Some(Dialog::Recover(entries, _)) = &mut self.dialog {
            entries.retain(|e| e.key != key);
            if entries.is_empty() {
                self.dialog = None;
            }
        }
    }

    fn path_dialog(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let field = self.field(Key::Path, "", window, cx);
        self.sheet(480., ask.verb(), cx)
            .child(div().text_size(px(12.5)).text_color(t.muted).child("This desktop offers no file dialog. Type the full path."))
            .child(ui::field_box("path", cx).flex_none().w_full().h(px(32.)).child(field))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui::button("path-cancel", "Cancel", false, cx).on_click(cx.listener(|this, _, window, cx| {
                        this.close_dialog(window, cx);
                    })))
                    .child(ui::button("path-go", ask.verb(), true, cx).on_click(cx.listener(|this, _, window, cx| this.path_typed(window, cx)))),
            )
            .into_any_element()
    }

    pub fn path_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Path(ask)) = &self.dialog else { return };
        let ask = *ask;
        let text = self.fields.get(&Key::Path).map(|(f, _)| f.read(cx).text().trim().to_string()).unwrap_or_default();
        let path = match (text.strip_prefix("~/"), std::env::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(&text),
        };
        if !path.is_absolute() {
            self.say("Type the full path, starting at the root folder.", true, cx);
            return;
        }
        self.dialog = self.behind.take();
        window.focus(&self.focus, cx);
        self.picked(ask, vec![path], window, cx);
    }
}

pub fn ago(at: std::time::SystemTime) -> String {
    let minutes = at.elapsed().unwrap_or_default().as_secs() / 60;
    match minutes {
        0 => "just now".into(),
        1 => "1 minute ago".into(),
        2..60 => format!("{minutes} minutes ago"),
        60..120 => "1 hour ago".into(),
        120..2880 => format!("{} hours ago", minutes / 60),
        _ => format!("{} days ago", minutes / 1440),
    }
}

/// Which kinds of commands stand in which column of the shortcuts.
fn columns(wide: bool) -> &'static [&'static [usize]] {
    if wide { &[&[0, 2], &[1, 3], &[4, 5]] } else { &[&[0, 1, 2], &[3, 4, 5]] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_shortcuts_has_every_kind() {
        for wide in [true, false] {
            let mut all = columns(wide).concat();
            all.sort();
            assert_eq!(all, (0..Kind::ALL.len()).collect::<Vec<_>>());
        }
    }
}
