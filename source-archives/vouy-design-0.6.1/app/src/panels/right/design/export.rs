//! Files that a layer is exported to.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::ops::next_preset;

use crate::overlays::menus::Menu;
use crate::panels::right::*;
use crate::theme::Theme;
use crate::ui::{self, Tips, row, section};
use crate::workspace::Workspace;

pub const FORMATS: [(ExportFileFormat, &str); 4] =
    [(ExportFileFormat::Png, "PNG"), (ExportFileFormat::Jpg, "JPG"), (ExportFileFormat::Svg, "SVG"), (ExportFileFormat::Pdf, "PDF")];
pub const SCALES: [&str; 8] = ["0.5x", "1x", "1.5x", "2x", "3x", "4x", "512w", "512h"];

pub fn format_name(format: ExportFileFormat) -> &'static str {
    FORMATS.iter().find(|(f, _)| *f == format).map_or("PNG", |(_, name)| name)
}

pub fn scale_text(size: ExportConstraint) -> String {
    let short = crate::canvas::number;
    match size {
        ExportConstraint::Scale(v) => format!("{}x", short(v)),
        ExportConstraint::Width(v) => format!("{}w", short(v)),
        ExportConstraint::Height(v) => format!("{}h", short(v)),
    }
}

/// Reads "2x", "2", "512w" and "512h".
pub fn scale_of(text: &str) -> Option<ExportConstraint> {
    let text = text.trim().to_ascii_lowercase();
    let number = |s: &str| s.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    match text.chars().last()? {
        'x' => number(&text[..text.len() - 1]).map(ExportConstraint::Scale),
        'w' => number(&text[..text.len() - 1]).map(ExportConstraint::Width),
        'h' => number(&text[..text.len() - 1]).map(ExportConstraint::Height),
        _ => number(&text).map(ExportConstraint::Scale),
    }
}

impl Workspace {
    fn presets(&self) -> Common<Vec<ExportPreset>> {
        self.common(|n| Some(n.export_settings.clone()))
    }

    /// Changes one preset of the selected layers.
    pub fn change_preset(&mut self, i: u8, cx: &mut Context<Self>, f: impl FnOnce(&mut ExportPreset)) {
        let Common::One(mut all) = self.presets() else { return };
        let Some(preset) = all.get_mut(i as usize) else { return };
        let before = preset.clone();
        f(preset);
        if *preset != before {
            let done = self.ed.set_export_preset(&self.ed.editable_selection(), i as usize, preset.clone());
            self.check(done, cx);
            cx.notify();
        }
    }

    pub fn preset_typed(&mut self, key: Key, text: &str, cx: &mut Context<Self>) {
        match key {
            Key::ExportSuffix(i) => self.change_preset(i, cx, |p| p.suffix = text.into()),
            Key::ExportSize(i) => match scale_of(text) {
                Some(size) => self.set_preset_size(i, size, cx),
                None => self.say("Use a scale like 2x, a width like 512w or a height like 512h.", true, cx),
            },
            _ => {}
        }
    }

    /// The suffix follows the size as long as it was not written by hand.
    pub fn set_preset_size(&mut self, i: u8, size: ExportConstraint, cx: &mut Context<Self>) {
        let suffix = |size: ExportConstraint| if size == ExportConstraint::Scale(1.) { String::new() } else { format!("@{}", scale_text(size)) };
        self.change_preset(i, cx, |p| {
            if p.suffix == suffix(p.constraint) {
                p.suffix = suffix(size);
            }
            p.constraint = size;
        });
    }

    pub fn has_presets(&self) -> bool {
        self.nodes().any(|n| !n.export_settings.is_empty())
    }

    pub fn add_preset(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let known = self.presets().one().unwrap_or_default();
        let done = self.ed.add_export_preset(&self.ed.editable_selection(), next_preset(&known));
        self.check(done, cx);
    }

    pub fn export_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let presets = self.presets();
        let mixed = presets == Common::Mixed;
        let add = ui::tool("add-export", "plus", false, !mixed, cx).debug_selector(|| "add-export".into()).tip("Add an export setting");
        let add = add.when(!mixed, |d| d.on_click(cx.listener(|this, _, _, cx| this.add_preset(cx))));
        let mut rows = Vec::new();
        if let Common::One(all) = &presets {
            for (i, preset) in all.iter().enumerate().take(u8::MAX as usize) {
                rows.push(self.preset_row(i as u8, preset, window, cx));
            }
        } else if mixed {
            let clear = ui::word("clear-exports", "Remove all", false, cx).debug_selector(|| "clear-exports".into());
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_color(t.faint)
                    .child("These layers differ")
                    .child(clear.on_click(cx.listener(|this, _, _, cx| this.change(cx, |n| n.export_settings.clear()))))
                    .into_any_element(),
            );
        }
        let jobs = self.nodes().map(|n| n.export_settings.len()).sum::<usize>();
        if jobs > 0 {
            let name = self.nodes().next().map(|n| n.name.clone()).filter(|_| self.nodes().count() == 1);
            let label = if jobs == 1 { format!("Export {}", name.unwrap_or_else(|| "1 file".into())) } else { format!("Export {jobs} files") };
            rows.push(
                ui::button("export-these", "", false, cx)
                    .debug_selector(|| "export-these".into())
                    .w_full()
                    .aria_label(label.clone())
                    .child(div().min_w_0().truncate().child(label))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settle(cx);
                        let files = this.ed.export_jobs_of(&this.ed.top_selection());
                        this.show_files(files, false, cx);
                    }))
                    .into_any_element(),
            );
        }
        section("Export", Some(add.into_any_element()), rows, cx)
    }

    fn preset_row(&mut self, i: u8, preset: &ExportPreset, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let raster = matches!(preset.format, ExportFileFormat::Png | ExportFileFormat::Jpg);
        let mut items = vec![
            div()
                .id(("export-format", i as usize))
                .w(px(54.))
                .flex()
                .flex_none()
                .debug_selector(move || format!("export-format-{i}"))
                .child(
                    ui::select("format", format_name(preset.format), "File format", cx)
                        .px(px(6.))
                        .gap(px(2.))
                        .on_click(cx.listener(move |this, e, _, cx| this.open_menu(Menu::Choose(Choice::ExportFormat(i)), e, cx))),
                )
                .into_any_element(),
        ];
        // An SVG or PDF has no pixels, so a size would do nothing.
        if raster {
            let field = self.field(Key::ExportSize(i), &scale_text(preset.constraint), window, cx);
            let choice = Choice::ExportSize(i);
            let open = ui::stop(div().id("sizes"))
                .debug_selector(move || format!("export-sizes-{i}"))
                .h_full()
                .w(px(18.))
                .mr(px(-6.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(ui::icon("chevron-down", 9., t.faint))
                .on_click(cx.listener(move |this, e, _, cx| this.open_menu(Menu::Choose(choice), e, cx)));
            items.push(
                div()
                    .w(px(67.))
                    .flex()
                    .flex_none()
                    .child(
                        ui::field_box(("export-size", i as usize), cx)
                            .px(px(6.))
                            .gap(px(2.))
                            .tip("Scale like 2x, width like 512w or height like 512h")
                            .child(div().debug_selector(move || format!("export-size-{i}")).flex_1().min_w_0().child(field))
                            .child(open),
                    )
                    .into_any_element(),
            );
        }
        let suffix = self.field(Key::ExportSuffix(i), &preset.suffix, window, cx);
        // "Suffix" does not fit beside a size in a narrow window.
        suffix.update(cx, |f, _| f.set_placeholder(if raster { "None" } else { "Suffix" }));
        items.push(
            ui::field_box(("export-suffix", i as usize), cx)
                .px(px(6.))
                .tip("Suffix, added to the name of the file")
                .child(div().debug_selector(move || format!("export-suffix-{i}")).flex_1().min_w_0().child(suffix))
                .into_any_element(),
        );
        items.push(
            ui::tool(("remove-export", i as usize), "minus", false, true, cx)
                .debug_selector(move || format!("remove-export-{i}"))
                .tip("Remove")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settle(cx);
                    let done = this.ed.remove_export_preset(&this.ed.editable_selection(), i as usize);
                    this.check(done, cx);
                }))
                .into_any_element(),
        );
        row(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_read_as_they_are_shown() {
        for text in SCALES {
            assert_eq!(scale_text(scale_of(text).unwrap()), text);
        }
        assert_eq!(scale_of(" 2 "), Some(ExportConstraint::Scale(2.)));
        assert_eq!(scale_of("1024 W"), Some(ExportConstraint::Width(1024.)));
        for bad in ["", "x", "wide", "infx", "nan", "2é"] {
            assert_eq!(scale_of(bad), None, "{bad}");
        }
    }
}
