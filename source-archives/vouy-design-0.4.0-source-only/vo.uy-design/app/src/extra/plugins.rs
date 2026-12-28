//! The list of plugins: add, run, allow a folder, remove.

use std::path::Path;

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};
use vouy_design_core::plugins::script::{Limits, Program};
use vouy_design_core::plugins::{Plugin, Plugins, Wants};

use crate::extra::ExtraSheet;
use crate::overlays::dialogs::{Ask, Dialog};
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

#[derive(Default)]
pub struct PluginSheet {
    pub list: Vec<Plugin>,
    /// What the last run printed, or why it failed.
    pub output: Vec<String>,
    /// The plugin that a folder is being picked for.
    pub choosing: Option<String>,
}

impl Workspace {
    fn plugin_store(&self) -> Plugins {
        self.extra.plugin_folder.clone().map_or_else(Plugins::standard, Plugins::new)
    }

    pub fn show_plugins(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        self.extra.plugins = PluginSheet { list: self.plugin_store().list(), ..Default::default() };
        self.dialog = Some(Dialog::Extra(ExtraSheet::Plugins));
        cx.notify();
    }

    fn reread_plugins(&mut self, cx: &mut Context<Self>) {
        self.extra.plugins.list = self.plugin_store().list();
        self.dialog = Some(Dialog::Extra(ExtraSheet::Plugins));
        cx.notify();
    }

    pub fn install_plugin(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Err(why) = self.plugin_store().install(path) {
            self.say(format!("The plugin was not added. {why}"), true, cx);
        }
        self.reread_plugins(cx);
    }

    pub fn allow_plugin(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let Some(id) = self.extra.plugins.choosing.take() else { return };
        if let Err(why) = self.plugin_store().allow(&id, Some(folder)) {
            self.say(why, true, cx);
        }
        self.reread_plugins(cx);
    }

    pub fn run_plugin(&mut self, id: &str, cx: &mut Context<Self>) {
        // Read again, so that a script that changed since the list was shown has no access.
        let Some(plugin) = self.plugin_store().list().into_iter().find(|p| p.id == id) else { return self.reread_plugins(cx) };
        self.settle(cx);
        let page = self.ed.page();
        let done = Program::parse(&plugin.source)
            .map_err(|e| e.to_string())
            .and_then(|program| self.ed.run_plugin(&program, plugin.grant.as_ref(), Limits::default()).map_err(|e| e.to_string()));
        self.extra.plugins.output = match done {
            Ok(mut report) => {
                let what = if report.changed { "Done. Undo takes all of it back." } else { "Done. Nothing was changed." };
                report.printed.push(what.into());
                report.printed
            }
            Err(why) => vec![why, "Nothing was changed.".into()],
        };
        self.precise = Default::default();
        self.hover = None;
        self.hits = None;
        if self.ed.page() != page {
            self.page_changed();
        }
        cx.notify();
    }

    pub fn plugins_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows: Vec<AnyElement> = self.extra.plugins.list.clone().into_iter().enumerate().map(|(i, p)| self.plugin_row(i, p, cx)).collect();
        let empty = rows.is_empty();
        let output: Vec<_> = self.extra.plugins.output.iter().take(8).map(|line| div().truncate().child(line.clone())).collect();
        let add = ui::button("plugin-add", "Add plugin", true, cx)
            .debug_selector(|| "plugin-add".into())
            .on_click(cx.listener(|this, _, window, cx| this.pick(Ask::Plugin, window, cx)));
        self.sheet(520., "Plugins", cx)
            .child(div().text_size(px(12.5)).text_color(t.muted).child(
                "A plugin is a script that changes this design. It cannot use the network or start programs, and it reaches files only in a folder that you allow.",
            ))
            .child(div().id("plugin-list").max_h(px(300.)).overflow_y_scroll().flex().flex_col().gap(px(8.)).children(rows))
            .when(empty, |d| d.child(div().text_size(px(12.5)).text_color(t.faint).child("No plugins yet.")))
            .when(!output.is_empty(), |d| d.child(div().text_size(px(12.5)).flex().flex_col().children(output)))
            .child(div().flex().justify_end().child(add))
            .into_any_element()
    }

    fn plugin_row(&self, i: usize, p: Plugin, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let access = match (&p.grant, p.wants) {
            (Some(g), _) => format!("{} files in {}", if g.write { "Changes" } else { "Reads" }, g.folder.display()),
            (None, Wants::ReadFiles) => "Asks to read files. Not allowed.".into(),
            (None, Wants::ChangeFiles) => "Asks to read and change files. Not allowed.".into(),
            (None, Wants::Nothing) => String::new(),
        };
        let (run, allow, remove) = (p.id.clone(), p.id.clone(), p.id.clone());
        let allowed = p.grant.is_some();
        let grant = (p.wants != Wants::Nothing).then(|| {
            let label = if allowed { "Take back" } else { "Allow a folder" };
            ui::word(("plugin-allow", i), label, false, cx).on_click(cx.listener(move |this, _, window, cx| {
                if allowed {
                    if let Err(why) = this.plugin_store().allow(&allow, None) {
                        this.say(why, true, cx);
                    }
                    this.reread_plugins(cx);
                } else {
                    this.extra.plugins.choosing = Some(allow.clone());
                    this.pick(Ask::PluginFolder, window, cx);
                }
            }))
        });
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(p.name.clone()))
                    .child(div().truncate().text_size(px(12.)).text_color(t.muted).child(p.about.clone()))
                    .when(!access.is_empty(), |d| d.child(div().truncate().text_size(px(12.)).text_color(t.faint).child(access))),
            )
            .children(grant)
            .child(ui::word(("plugin-remove", i), "Remove", false, cx).debug_selector(move || format!("plugin-remove-{i}")).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Err(why) = this.plugin_store().remove(&remove) {
                        this.say(why, true, cx);
                    }
                    this.reread_plugins(cx);
                },
            )))
            .child(
                ui::button(("plugin-run", i), "Run", false, cx)
                    .debug_selector(move || format!("plugin-run-{i}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.run_plugin(&run, cx))),
            )
            .into_any_element()
    }
}
