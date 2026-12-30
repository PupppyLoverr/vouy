//! The dialog that fills copies with a list or a table, and what a paste of one does.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, Window, div, prelude::*, px};
use vouy_design_core::doc::{Color, NodeId};
use vouy_design_core::ops::{MAX_DATA_BYTES, Sample, Slot, Source, Table};

use crate::documents::{read_image, read_limited};
use crate::extra::ExtraSheet;
use crate::overlays::dialogs::{Ask, Dialog};
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

#[derive(Default)]
pub struct DataFill {
    layers: Vec<NodeId>,
    pub slots: Vec<Slot>,
    pub sources: Vec<Source>,
    pub table: Table,
    /// Where the table came from, for the line above the layers.
    from: String,
    /// The folder of the file. Pictures are only taken from inside it.
    folder: Option<PathBuf>,
    pub one_each: bool,
    /// The layer whose choices are open.
    open: Option<usize>,
    problem: Option<String>,
}

/// A picture named in a table, when it lies in the folder of the table.
pub fn picture_in(folder: &Path, name: &str) -> Option<Vec<u8>> {
    let name = name.trim();
    let kind = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    if !vouy_design_core::ops::IMAGE_FILES.contains(&kind.as_str()) {
        return None;
    }
    let folder = folder.canonicalize().ok()?;
    let path = folder.join(name).canonicalize().ok()?;
    if path.starts_with(&folder) { read_image(&path).ok() } else { None }
}

impl DataFill {
    fn label(&self, source: Source) -> String {
        match source {
            Source::Keep => "As it is".into(),
            Source::Column(i) => self.table.column_name(i),
            Source::Sample(s) => Sample::ALL.iter().find(|(x, _)| *x == s).map(|(_, l)| l.to_string()).unwrap_or_default(),
        }
    }

    fn example(&self, source: Source) -> String {
        let text = match source {
            Source::Keep => String::new(),
            Source::Column(i) => self.table.rows.first().and_then(|r| r.get(i)).cloned().unwrap_or_default(),
            Source::Sample(s) => s.text(0),
        };
        text.lines().next().unwrap_or_default().chars().take(60).collect()
    }

    fn ready(&self) -> bool {
        self.sources.iter().any(|s| *s != Source::Keep)
    }
}

impl Workspace {
    pub fn show_data(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        self.extra.data = DataFill { layers: self.ed.top_selection(), ..Default::default() };
        self.match_data();
        if self.extra.data.slots.is_empty() {
            self.hint("Select a grid, a list or layers that are built alike, with a text or a picture in them.", cx);
            return;
        }
        self.dialog = Some(Dialog::Extra(ExtraSheet::Data));
        cx.notify();
    }

    /// Finds the layers again, which depend on the number of columns, and a column for each.
    fn match_data(&mut self) {
        let data = &mut self.extra.data;
        let mut items = self.ed.table_items(&data.layers, &data.table);
        if items.is_empty() {
            items = self.ed.data_items(&data.layers, 1);
        }
        data.slots = items.first().map(|item| self.ed.data_slots(*item)).unwrap_or_default();
        data.sources = data.table.sources(&data.slots);
        data.open = None;
    }

    pub fn take_data(&mut self, text: &str, from: String, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        match Table::parse(text) {
            Ok(mut table) => {
                self.extra.data.table = table.clone();
                self.match_data();
                let data = &mut self.extra.data;
                if table.names.is_none() && table.starts_with_names(&data.slots) {
                    table.name_columns(true);
                    data.table = table;
                }
                (data.from, data.folder, data.problem) = (from, folder, None);
                self.match_data();
            }
            Err(e) => self.extra.data.problem = Some(e.to_string()),
        }
        cx.notify();
    }

    fn paste_data(&mut self, cx: &mut Context<Self>) {
        match cx.read_from_clipboard().and_then(|c| c.text()).filter(|t| !t.trim().is_empty()) {
            Some(text) => self.take_data(&text, "the clipboard".into(), None, cx),
            None => self.extra.data.problem = Some("The clipboard has no text. Copy a list or the cells of a spreadsheet first.".into()),
        }
        cx.notify();
    }

    pub fn data_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let text = read_limited(path, MAX_DATA_BYTES as u64).map_err(|e| e.to_string());
        match text.and_then(|bytes| String::from_utf8(bytes).map_err(|_| "It is not a text file. Save the table as CSV first.".into())) {
            Ok(text) => self.take_data(&text, name, path.parent().map(Path::to_path_buf), cx),
            Err(e) => self.extra.data.problem = Some(format!("{name} cannot be read. {e}")),
        }
        cx.notify();
    }

    pub fn set_source(&mut self, slot: usize, source: Source, cx: &mut Context<Self>) {
        if let Some(s) = self.extra.data.sources.get_mut(slot) {
            *s = source;
        }
        self.extra.data.open = None;
        cx.notify();
    }

    #[cfg(test)]
    pub fn open_slot(&mut self, slot: usize) {
        self.extra.data.open = Some(slot);
    }

    pub fn fill_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let data = &self.extra.data;
        if !data.ready() {
            return;
        }
        let plan: Vec<(Slot, Source)> = data.slots.iter().cloned().zip(data.sources.iter().copied()).collect();
        let (layers, table, one_each) = (data.layers.clone(), data.table.clone(), data.one_each);
        let folder = data.folder.clone();
        let done = self.ed.fill_layers(&layers, &plan, &table, one_each, |name| picture_in(folder.as_deref()?, name));
        match done {
            Ok(done) => {
                self.close_dialog(window, cx);
                if let Some(first) = done.missing.first() {
                    let more = if done.missing.len() > 1 { format!(" and {} more", done.missing.len() - 1) } else { String::new() };
                    self.say(format!("These pictures are not next to the data file: {first}{more}."), true, cx);
                }
                self.extra.data = DataFill::default();
            }
            Err(e) => self.extra.data.problem = Some(e.to_string()),
        }
        cx.notify();
    }

    /// Takes a paste that is meant for the selection: a table for its copies, or a color for its fill.
    pub fn paste_into(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let ids = self.ed.editable_selection();
        if let Some(color) = css_color(text).filter(|_| !ids.is_empty()) {
            self.fill_with(color, cx);
            return true;
        }
        let grid = self.repeat_now().is_some() || ids.len() > 1;
        if !grid || !text.trim().contains(['\n', '\t']) || text.len() > MAX_DATA_BYTES || !self.can_extra(super::ExtraCmd::FillData, &ids) {
            return false;
        }
        self.show_data(cx);
        self.take_data(text, "the clipboard".into(), None, cx);
        true
    }

    pub fn data_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let data = &self.extra.data;
        let rows = data.table.rows.len();
        let action = |id: &'static str, icon: &'static str, label: &'static str, cx: &mut Context<Self>| {
            ui::button(id, label, false, cx).debug_selector(|| id.into()).child(ui::icon(icon, 13., t.soft)).flex_row_reverse()
        };
        let top = div()
            .flex()
            .gap(px(8.))
            .child(action("data-paste", "copy", "Paste a table", cx).on_click(cx.listener(|this, _, _, cx| this.paste_data(cx))))
            .child(action("data-file", "file", "Choose a file", cx).on_click(cx.listener(|this, _, window, cx| this.pick(Ask::Data, window, cx))));
        let about = if rows == 0 {
            "Paste a list or the cells of a spreadsheet, choose a CSV or JSON file, or pick sample words for each layer.".to_string()
        } else {
            let plural = |n: usize, word: &str| if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") };
            format!("{} and {} from {}", plural(rows, "row"), plural(data.table.columns(), "column"), data.from)
        };
        let about = match &data.problem {
            Some(problem) => div().text_color(t.danger).child(problem.clone()),
            None => div().text_color(t.muted).child(about),
        };
        let list: Vec<AnyElement> = (0..data.slots.len()).flat_map(|i| self.slot_rows(i, cx)).collect();
        let switch = |id: &'static str, label: &'static str, on: bool, set: fn(&mut Self), cx: &mut Context<Self>| {
            div().h(px(28.)).flex().items_center().child(div().flex_1().text_color(t.soft).child(label)).child(
                ui::toggle(id, on, cx).aria_label(label).debug_selector(|| id.into()).on_click(cx.listener(move |this, _, _, cx| {
                    set(this);
                    cx.notify();
                })),
            )
        };
        let data = &self.extra.data;
        let named = data.table.names.is_some();
        let fill = ui::button("data-fill", "Fill", true, cx).debug_selector(|| "data-fill".into());
        let fill = if data.ready() { fill.on_click(cx.listener(|this, _, window, cx| this.fill_now(window, cx))) } else { fill.opacity(0.4).cursor_default() };
        self.sheet(460., "Fill with data", cx)
            .text_size(px(12.5))
            .child(top)
            .child(about)
            .child(div().id("data-slots").max_h(px(330.)).overflow_y_scroll().flex().flex_col().gap(px(2.)).children(list))
            .when(rows > 0, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .when(rows > 1 || named, |d| {
                            d.child(switch(
                                "data-names",
                                "The first row has the names of the columns",
                                named,
                                |this| {
                                    this.extra.data.table.name_columns(!this.extra.data.table.names.is_some());
                                    this.match_data();
                                },
                                cx,
                            ))
                        })
                        .child(switch("data-each", "Make one copy for each row", data.one_each, |this| this.extra.data.one_each ^= true, cx)),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui::button("data-cancel", "Cancel", false, cx).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))))
                    .child(fill),
            )
            .into_any_element()
    }

    /// One layer with what fills it, and under it the choices when they are open.
    fn slot_rows(&self, i: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = Theme::get(cx);
        let data = &self.extra.data;
        let (slot, source) = (&data.slots[i], data.sources[i]);
        let open = data.open == Some(i);
        let used = source != Source::Keep;
        let head = ui::list_row(("data-slot", i), open, cx)
            .debug_selector(move || format!("data-slot-{i}"))
            .aria_label(SharedString::from(format!("What fills {}", slot.name)))
            .h(px(34.))
            .px(px(8.))
            .gap(px(8.))
            .child(ui::icon(if slot.picture { "image" } else { "st-text" }, 13., t.faint))
            .child(div().w(px(110.)).flex_none().truncate().child(slot.name.clone()))
            .child(div().flex_1().min_w_0().truncate().text_color(t.faint).child(data.example(source)))
            .child(div().max_w(px(130.)).truncate().font_weight(FontWeight::MEDIUM).text_color(if used { t.text } else { t.faint }).child(data.label(source)))
            .child(ui::icon(if open { "chevron-up" } else { "chevron-down" }, 9., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.extra.data.open = (this.extra.data.open != Some(i)).then_some(i);
                cx.notify();
            }));
        let mut out = vec![head.into_any_element()];
        if open {
            let chip = |to: Source, cx: &mut Context<Self>| self.source_chip(i, to, source == to, cx);
            let columns: Vec<_> = (0..data.table.columns()).map(|c| chip(Source::Column(c), cx)).collect();
            let samples: Vec<_> = Sample::ALL.iter().filter(|_| !slot.picture).map(|(s, _)| chip(Source::Sample(*s), cx)).collect();
            let keep = chip(Source::Keep, cx);
            let group = |label: &'static str, chips: Vec<Stateful<Div>>| {
                div()
                    .flex()
                    .gap(px(8.))
                    .child(div().w(px(56.)).flex_none().pt(px(4.)).text_size(px(12.5)).text_color(t.faint).child(label))
                    .child(div().flex_1().min_w_0().flex().flex_wrap().gap(px(5.)).children(chips))
            };
            let body = div()
                .px(px(8.))
                .py(px(8.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .when(!columns.is_empty(), |d| d.child(group("Column", columns)))
                .when(!samples.is_empty(), |d| d.child(group("Sample", samples)))
                .when(slot.picture && data.table.columns() == 0, |d| {
                    d.child(div().text_color(t.muted).child("Choose a CSV or JSON file with the names of pictures that lie next to it."))
                })
                .child(group("Nothing", vec![keep]));
            out.push(body.into_any_element());
        }
        out
    }

    fn source_chip(&self, slot: usize, to: Source, on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        let label = self.extra.data.label(to);
        let name = format!("data-{slot}-{}", label.to_lowercase());
        ui::stop(div().id(SharedString::from(name.clone())))
            .debug_selector(move || name)
            .role(gpui::Role::RadioButton)
            .aria_label(SharedString::from(label.clone()))
            .h(px(24.))
            .max_w(px(180.))
            .px(px(9.))
            .flex()
            .items_center()
            .rounded_full()
            .cursor_pointer()
            .text_size(px(12.5))
            .bg(if on { t.accent } else { t.field })
            .text_color(if on { t.on_accent } else { t.soft })
            .when(!on, |d| d.hover(|s| s.bg(t.hover).text_color(t.text)))
            .child(div().truncate().child(label))
            .on_click(cx.listener(move |this, _, _, cx| this.set_source(slot, to, cx)))
    }
}

/// A color as CSS writes it. Words and plain numbers are text.
pub fn css_color(text: &str) -> Option<Color> {
    let text = text.trim().trim_end_matches(';').to_ascii_lowercase();
    if text.len() > 60 {
        return None;
    }
    if let Some(hex) = text.strip_prefix('#') {
        return hex.is_ascii().then(|| Color::from_hex(hex)).flatten();
    }
    let (name, rest) = text.split_once('(')?;
    let parts: Vec<&str> = rest.strip_suffix(')')?.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
    let number = |i: usize, whole: f32| -> Option<f32> {
        let p = parts.get(i)?;
        let v: f32 = match p.strip_suffix('%') {
            Some(p) => p.parse::<f32>().ok()? / 100.,
            None => p.trim_end_matches("deg").parse::<f32>().ok()? / whole,
        };
        v.is_finite().then_some(v)
    };
    let alpha = if parts.len() == 4 { number(3, 1.)?.clamp(0., 1.) } else { 1. };
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    match name.trim() {
        "rgb" | "rgba" => Some(Color { r: number(0, 255.)?.clamp(0., 1.), g: number(1, 255.)?.clamp(0., 1.), b: number(2, 255.)?.clamp(0., 1.), a: alpha }),
        "hsl" | "hsla" => {
            let (h, s, l) = (number(0, 360.)?.rem_euclid(1.), number(1, 100.)?.clamp(0., 1.), number(2, 100.)?.clamp(0., 1.));
            let c = gpui::Rgba::from(gpui::hsla(h, s, l, alpha));
            Some(Color { r: c.r, g: c.g, b: c.b, a: alpha })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_told_from_words() {
        let hex = |s: &str| css_color(s).map(|c| c.to_hex());
        assert_eq!(hex("#3366FF").as_deref(), Some("3366FF"));
        assert_eq!(hex(" rgb(51, 102, 255); ").as_deref(), Some("3366FF"));
        assert_eq!(hex("rgb(51 102 255 / 50%)").as_deref(), Some("3366FF"));
        assert_eq!(css_color("rgb(51 102 255 / 50%)").unwrap().a, 0.5);
        assert_eq!(hex("hsl(0, 100%, 50%)").as_deref(), Some("FF0000"));
        for word in ["red", "123456", "#hello", "#ééé", "rgb(1,2)", "call(1,2,3)", "rgb(nan,1,2)", ""] {
            assert!(css_color(word).is_none(), "{word}");
        }
    }

    #[test]
    fn pictures_stay_in_the_folder() {
        let root = std::env::temp_dir().join(format!("vouy-data-{}", std::process::id()));
        let folder = root.join("data");
        std::fs::create_dir_all(&folder).unwrap();
        for path in [root.join("out.png"), folder.join("in.png"), folder.join("in.txt")] {
            std::fs::write(path, b"x").unwrap();
        }
        assert!(picture_in(&folder, "in.png").is_some());
        for name in ["../out.png", "in.txt", "none.png", root.join("out.png").to_str().unwrap()] {
            assert!(picture_in(&folder, name).is_none(), "{name}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("out.png"), folder.join("link.png")).unwrap();
            assert!(picture_in(&folder, "link.png").is_none());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
