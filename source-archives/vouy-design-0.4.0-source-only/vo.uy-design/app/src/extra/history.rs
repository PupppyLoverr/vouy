//! The versions of a file: kept while saving and by name, with a picture each.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AnyElement, Context, FontWeight, RenderImage, SharedString, Window, div, img, prelude::*, px};
use vouy_design_core::versions::{MAX_OWN, Version, Versions};
use vouy_design_core::{file, paths};

use crate::extra::ExtraSheet;
use crate::overlays::dialogs::{Dialog, ago};
use crate::panels::right::Key;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;
use crate::{commands::Cmd, thumbs};

#[derive(Default)]
pub struct History {
    pub list: Vec<Version>,
    pictures: HashMap<String, Arc<RenderImage>>,
    /// The version that a second click deletes.
    sure: Option<String>,
}

impl Workspace {
    pub fn versions(&self) -> Option<Versions> {
        Some(Versions::of(&paths::data_dir().join("versions"), self.file.path.as_deref()?))
    }

    pub fn show_versions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file.path.is_none() {
            self.hint("Save the design first. Versions belong to a file.", cx);
            return;
        }
        self.settle(cx);
        self.extra.history = History::default();
        self.dialog = Some(Dialog::Extra(ExtraSheet::Versions));
        self.read_versions(cx);
        self.fields.remove(&Key::VersionName);
        self.edit_field(Key::VersionName, "", window, cx);
        cx.notify();
    }

    fn read_versions(&mut self, cx: &mut Context<Self>) {
        let Some(versions) = self.versions() else { return };
        self.extra.history.list = versions.list();
        let missing: Vec<String> = self.extra.history.list.iter().map(|v| v.id.clone()).filter(|id| !self.extra.history.pictures.contains_key(id)).collect();
        cx.spawn(async move |this, cx| {
            let read = async move {
                let one = |id: String| Some((id.clone(), image::load_from_memory(&versions.picture(&id)?).ok()?.to_rgba8()));
                missing.into_iter().filter_map(one).collect::<Vec<_>>()
            };
            let found = cx.background_executor().spawn(read).await;
            let _ = this.update(cx, |this, cx| {
                let found = found.into_iter().filter_map(|(id, picture)| Some((id, thumbs::upload(picture)?)));
                this.extra.history.pictures.extend(found);
                cx.notify();
            });
        })
        .detach();
    }

    /// Called after each save. Now and then the file is kept as it is.
    pub fn saved_version(&mut self, cx: &mut Context<Self>) {
        if self.versions().is_some_and(|v| v.is_due()) {
            self.keep_version(String::new(), cx);
        }
    }

    fn keep_version(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(versions) = self.versions() else { return };
        let doc = self.ed.doc.clone();
        let own = name.is_empty();
        cx.spawn(async move |this, cx| {
            let work = move || {
                let bytes = file::encode(&doc)?;
                if own && bytes.len() > MAX_OWN {
                    return Ok(None);
                }
                let mut png = std::io::Cursor::new(Vec::new());
                let picture = thumbs::page(doc).filter(|p| p.write_to(&mut png, image::ImageFormat::Png).is_ok()).map(|_| png.into_inner());
                versions.keep(&name, &bytes, picture.as_deref())
            };
            let done = cx.background_executor().spawn(async move { thumbs::with_room(work) }).await;
            let _ = this.update(cx, |this, cx| match done {
                Some(Ok(_)) if matches!(this.dialog, Some(Dialog::Extra(ExtraSheet::Versions))) => this.read_versions(cx),
                Some(Ok(_)) => {}
                Some(Err(e)) if !own => this.say(format!("The version was not kept. {e}"), true, cx),
                None if !own => this.say("The version was not kept.", true, cx),
                // The file itself is saved. The next save tries again.
                _ => {}
            });
        })
        .detach();
    }

    /// Keeps the design as it is under the name in the field.
    pub fn name_version(&mut self, cx: &mut Context<Self>) {
        let typed = self.draft_text(Key::VersionName, cx).trim().to_string();
        let name = if typed.is_empty() { "Kept by hand".to_string() } else { typed };
        self.keep_version(name, cx);
        if let Some((field, _)) = self.fields.get(&Key::VersionName) {
            field.clone().update(cx, |f, cx| f.sync("", cx));
        }
        cx.notify();
    }

    pub fn open_version(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(versions) = self.versions() else { return };
        let doc = match versions.load(id) {
            Ok(doc) => doc,
            Err(e) => return self.say(format!("This version cannot be opened. {e}"), true, cx),
        };
        let page = self.ed.page();
        let done = self.ed.restore(doc);
        if self.check(done, cx).is_none() {
            return;
        }
        self.forget();
        self.open_layers.retain(|id| self.ed.doc.nodes.contains_key(id));
        if self.ed.page() != page {
            self.page_changed();
        }
        self.close_dialog(window, cx);
        self.say("This is the earlier version. Undo brings back what you had.", false, cx);
    }

    fn drop_version(&mut self, id: String, cx: &mut Context<Self>) {
        if self.extra.history.sure.as_ref() != Some(&id) {
            self.extra.history.sure = Some(id);
        } else if let Some(versions) = self.versions() {
            self.extra.history.sure = None;
            if let Err(e) = versions.remove(&id) {
                self.say(format!("The version was not deleted. {e}"), true, cx);
            }
            self.read_versions(cx);
        }
        cx.notify();
    }

    pub fn versions_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let name = self.draft(Key::VersionName, "Name for how it is now", window, cx);
        let keep = ui::button("version-keep", "Keep this version", true, cx)
            .debug_selector(|| "version-keep".into())
            .h(px(ui::LINE))
            .rounded(px(8.))
            .on_click(cx.listener(|this, _, _, cx| this.name_version(cx)));
        let rows: Vec<AnyElement> = self.extra.history.list.iter().enumerate().map(|(i, v)| self.version_row(i, v, cx)).collect();
        let empty = rows.is_empty();
        self.sheet(520., "Versions", cx)
            .text_size(px(12.5))
            .child(div().flex().items_center().gap(px(8.)).child(ui::field_box("version-name", cx).child(div().flex_1().min_w_0().child(name))).child(keep))
            .child(div().text_size(px(12.5)).text_color(t.muted).child("Saving keeps a version every ten minutes, on this computer. Those with a name stay."))
            .when(!empty, |d| d.child(div().id("versions").max_h(px(380.)).overflow_y_scroll().flex().flex_col().gap(px(2.)).children(rows)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(ui::button("versions-done", "Done", false, cx).on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Escape, window, cx)))),
            )
            .into_any_element()
    }

    fn version_row(&self, i: usize, v: &Version, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let picture = self.extra.history.pictures.get(&v.id).cloned();
        let named = !v.name.is_empty();
        let sure = self.extra.history.sure.as_ref() == Some(&v.id);
        let (open, delete) = (v.id.clone(), v.id.clone());
        div()
            .id(("version", i))
            .p(px(6.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(10.))
            .hover(|s| s.bg(t.hover))
            .child(
                div()
                    .w(px(88.))
                    .h(px(56.))
                    .flex_none()
                    .rounded(px(7.))
                    .overflow_hidden()
                    .bg(t.field)
                    .border_1()
                    .border_color(t.ring)
                    .children(picture.map(|p| img(p).size_full().object_fit(gpui::ObjectFit::Cover))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(if named { v.name.clone() } else { "Saved".into() }))
                    .child(div().text_size(px(12.5)).text_color(t.muted).child(match ago(v.at) {
                        now if now == "just now" => "Just now".to_string(),
                        time => time,
                    })),
            )
            .child(self.compare_button(i, &v.id, cx))
            .child(
                ui::button(("version-open", i), "Go back to it", false, cx)
                    .debug_selector(move || format!("version-open-{i}"))
                    .h(px(26.))
                    .text_size(px(12.5))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_version(&open, window, cx))),
            )
            .child(if sure {
                ui::word(("version-delete", i), "Delete", true, cx)
                    .debug_selector(move || format!("version-delete-{i}"))
                    .text_color(t.danger)
                    .on_click(cx.listener(move |this, _, _, cx| this.drop_version(delete.clone(), cx)))
                    .into_any_element()
            } else {
                ui::tool(("version-delete", i), "trash", false, true, cx)
                    .debug_selector(move || format!("version-delete-{i}"))
                    .tip(SharedString::from("Delete this version"))
                    .on_click(cx.listener(move |this, _, _, cx| this.drop_version(delete.clone(), cx)))
                    .into_any_element()
            })
            .into_any_element()
    }
}
