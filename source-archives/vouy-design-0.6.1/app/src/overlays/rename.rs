//! The dialog that renames many layers at once and shows the new names first.

use gpui::{AnyElement, Context, Window, div, prelude::*, px, uniform_list};
use vouy_design_core::doc::NodeId;
use vouy_design_core::ops::Rename;

use crate::overlays::dialogs::Dialog;
use crate::panels::right::Key;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

const ROW: f32 = 26.;

impl Workspace {
    pub fn show_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.ed.top_selection();
        self.open_rename(ids, window, cx);
    }

    pub fn open_rename(&mut self, ids: Vec<NodeId>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        self.settle(cx);
        self.seek.renaming = ids;
        self.dialog = Some(Dialog::Rename);
        for (key, text) in [(Key::RenameFind, ""), (Key::RenameStart, "1")] {
            self.fields.remove(&key);
            self.field(key, text, window, cx);
        }
        self.edit_field(Key::RenameTo, "{name} {n}", window, cx);
    }

    fn rename_job(&self, cx: &gpui::App) -> Rename {
        Rename {
            find: self.draft_text(Key::RenameFind, cx),
            options: self.seek.rename_options,
            to: self.draft_text(Key::RenameTo, cx),
            start: self.draft_text(Key::RenameStart, cx).trim().parse().unwrap_or(1),
        }
    }

    pub fn step_start(&mut self, by: f32, cx: &mut Context<Self>) {
        let start = (self.rename_job(cx).start as f32 + by.signum()).max(0.);
        if let Some((field, _)) = self.fields.get(&Key::RenameStart) {
            field.clone().update(cx, |f, cx| f.sync(&format!("{start}"), cx));
        }
    }

    pub fn rename_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ids, job) = (self.seek.renaming.clone(), self.rename_job(cx));
        let done = self.ed.rename_layers(&ids, &job);
        if self.check(done, cx).is_some() {
            self.close_dialog(window, cx);
        }
    }

    pub fn rename_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let find = self.draft(Key::RenameFind, "Everything", window, cx);
        let to = self.draft(Key::RenameTo, "New name", window, cx);
        let start = self.draft(Key::RenameStart, "1", window, cx);
        let job = self.rename_job(cx);
        let ids = self.seek.renaming.clone();
        let names = self.ed.renamed(&ids, &job);
        let named = |label: &'static str, field: AnyElement| {
            div().flex().items_center().gap(px(10.)).child(div().w(px(92.)).flex_none().text_color(t.muted).child(label)).child(field)
        };
        let boxed = |id: &'static str, field, cx: &mut Context<Self>| ui::field_box(id, cx).child(div().flex_1().min_w_0().child(field));
        let o = self.seek.rename_options;
        let option = |id: &'static str, label: &'static str, tip: &'static str, on: bool, set: fn(&mut Self), cx: &mut Context<Self>| {
            ui::word(id, label, on, cx).debug_selector(|| id.into()).px(px(7.)).when(on, |d| d.bg(t.selected)).tip(tip).on_click(cx.listener(
                move |this, _, _, cx| {
                    set(this);
                    cx.notify();
                },
            ))
        };
        let find = boxed("rename-find", find, cx)
            .pr(px(2.))
            .child(option("rename-case", "Aa", "Match case", o.match_case, |this| this.seek.rename_options.match_case ^= true, cx))
            .child(option(
                "rename-regex",
                ".*",
                "Regular expression. In the new name $1 is the first group.",
                o.regex,
                |this| this.seek.rename_options.regex ^= true,
                cx,
            ));

        let tokens = [("Name", "{name}"), ("Number", "{n}"), ("001", "{nnn}"), ("Counting down", "{N}")].map(|(label, token)| {
            ui::stop(div().id(label))
                .debug_selector(|| format!("token-{token}"))
                .h(px(24.))
                .px(px(9.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(t.field)
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(t.soft)
                .hover(|s| s.bg(t.hover).text_color(t.text))
                .tip(format!("Put in {token}"))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some((field, _)) = this.fields.get(&Key::RenameTo) {
                        field.clone().update(cx, |f, cx| f.put_in(token, window, cx));
                    }
                    cx.notify();
                }))
        });
        let start = div().w(px(76.)).flex().child(boxed("rename-start", start, cx));

        let changed = names.as_ref().is_ok_and(|names| names.iter().any(|(id, name)| self.ed.doc.get(*id).is_some_and(|n| n.name != *name)));
        let list = match names {
            Err(e) => div().h(px(ROW)).text_color(t.danger).child(e.to_string()).into_any_element(),
            Ok(names) => {
                let count = names.len();
                let list = uniform_list(
                    "new-names",
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let t = Theme::get(cx);
                        let row = |(id, name): &(NodeId, String)| {
                            let old = this.ed.doc.get(*id).map(|n| n.name.clone()).unwrap_or_default();
                            let same = old == *name;
                            div()
                                .h(px(ROW))
                                .w_full()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().flex_1().min_w_0().truncate().text_color(t.faint).child(old))
                                .child(ui::icon("arrow-right", 11., t.faint))
                                .child(div().flex_1().min_w_0().truncate().text_color(if same { t.faint } else { t.text }).child(name.clone()))
                        };
                        names[range].iter().map(row).collect::<Vec<_>>()
                    }),
                );
                list.h(px(ROW * count.clamp(1, 8) as f32)).into_any_element()
            }
        };
        let label = if ids.len() == 1 { "Rename one layer".to_string() } else { format!("Rename {} layers", ids.len()) };
        let rename = ui::button("rename-all", label, true, cx).debug_selector(|| "rename-all".into());
        let rename =
            if changed { rename.on_click(cx.listener(|this, _, window, cx| this.rename_all(window, cx))) } else { rename.opacity(0.4).cursor_default() };
        self.sheet(480., "Rename layers", cx)
            .text_size(px(12.5))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(named("Replace", find.into_any_element()))
                    .child(named("With", boxed("rename-to", to, cx).into_any_element()))
                    .child(named("", div().flex().gap(px(5.)).children(tokens).into_any_element()))
                    .child(named("Count from", start.into_any_element())),
            )
            .child(div().pt(px(4.)).child(list))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui::button("rename-cancel", "Cancel", false, cx).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))))
                    .child(rename),
            )
            .into_any_element()
    }
}
