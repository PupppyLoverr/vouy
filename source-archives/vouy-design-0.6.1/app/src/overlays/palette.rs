//! The command palette: every command, the layers and pages of the document and the files opened last, found by typing.

use std::path::PathBuf;

use gpui::{AnyElement, Context, MouseButton, ScrollStrategy, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list};
use vouy_design_core::blocks;
use vouy_design_core::canvas::Shape;
use vouy_design_core::doc::{Node, NodeId, NodeKind};

use crate::commands::{self, Cmd, Tool};
use crate::documents;
use crate::panels::left::LeftTab;
use crate::panels::left::assets::Piece;
use crate::panels::left::layers::{layer_icon, layer_title};
use crate::panels::right::Key;
use crate::shell::dock::tool_icon;
use crate::shell::home::SIZES;
use crate::theme::Theme;
use crate::ui;
use crate::ui::field::Field;
use crate::workspace::Workspace;

const ROW: f32 = 34.;
const SHOWN: usize = 11;
const MOST: usize = 80;

#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    Do(Cmd),
    Layer(NodeId),
    Page(NodeId),
    File(PathBuf),
    /// Starts with a frame of a common size, by its place in the list.
    Size(usize),
    /// Starts from a template, by its place in the list.
    Template(usize),
    /// Places a component.
    Place(Piece),
}

#[derive(Clone, Debug)]
pub struct Found {
    pub go: Go,
    pub label: String,
    icon: &'static str,
    /// What it is, its shortcut, or where a layer is.
    pub note: String,
}

/// So many of the commands run last come first.
const LAST: usize = 4;

pub struct Finder {
    pub found: Vec<Found>,
    pub at: usize,
    scroll: UniformListScrollHandle,
}

/// How well `text` answers `typed`: every letter must be there in this order. Letters next to each other
/// and at the start of words count more. `None` when a letter is missing.
pub fn score(typed: &str, text: &str) -> Option<i32> {
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let wanted: Vec<char> = typed.chars().flat_map(char::to_lowercase).filter(|c| !c.is_whitespace()).collect();
    if wanted.is_empty() {
        return Some(0);
    }
    let starts = |i: usize| i == 0 || !text[i - 1].is_alphanumeric();
    // Tries every place the first letter is at, because the first one is often not the best.
    let from = |start: usize| {
        let (mut at, mut last, mut points) = (start, None::<usize>, 0i32);
        for c in &wanted {
            let i = at + text[at..].iter().position(|t| t == c)?;
            points += 1;
            points += if last.is_some_and(|l| l + 1 == i) { 5 } else { 0 };
            points += if starts(i) { 4 } else { 0 };
            points -= last.map_or(0, |l| ((i - l - 1) as i32).min(3));
            (last, at) = (Some(i), i + 1);
        }
        Some(points)
    };
    let best = (0..text.len()).filter(|i| text[*i] == wanted[0]).take(12).filter_map(from).max()?;
    Some(best * 4 - (text.len() as i32 / 8).min(12) - if text.first() == wanted.first() { 0 } else { 2 })
}

fn cmd_icon(cmd: Cmd) -> &'static str {
    use commands::Kind;
    match cmd {
        Cmd::Pick(tool) => tool_icon(tool),
        Cmd::Fine(fine) => fine.icon(),
        Cmd::Extra(extra) => extra.icon(),
        Cmd::Same(_) | Cmd::SelectOthers | Cmd::SelectParent => "select-same",
        Cmd::Comments | Cmd::Tab(LeftTab::Comments) => "comment",
        Cmd::Tab(LeftTab::Review) => "check-circle",
        Cmd::Tab(LeftTab::Variables) => "variable",
        Cmd::Tab(LeftTab::Find) => "search",
        Cmd::Undo => "st-undo",
        Cmd::Redo => "redo",
        Cmd::Preview => "play",
        Cmd::PreviewSite => "external",
        Cmd::Export | Cmd::ExportAll | Cmd::ExportSite => "download",
        Cmd::Import => "image",
        Cmd::ImportFolder => "folder",
        Cmd::MakeGlass | Cmd::MergeGlass => "glass",
        Cmd::Crop => "crop",
        Cmd::Mask | Cmd::Unmask => "mask",
        Cmd::Component | Cmd::Instance | Cmd::MainComponent | Cmd::PushChanges => "component",
        Cmd::CombineVariants | Cmd::AddVariant => "variants",
        Cmd::AddLibrary => "files",
        Cmd::Lock => "lock",
        Cmd::Show => "eye",
        Cmd::Theme(_) => "s-appearance",
        Cmd::Shortcuts => "keyboard",
        Cmd::Delete => "trash",
        Cmd::Copy | Cmd::Duplicate | Cmd::CopyCode(_) | Cmd::CopyTokens(_) => "copy",
        Cmd::ZoomFit | Cmd::ZoomSelection => "fit",
        Cmd::About | Cmd::ImportNotes => "info",
        _ => match cmd.kind() {
            Kind::File => "file",
            Kind::Edit => "pencil",
            Kind::Arrange => "layers",
            Kind::View => "sliders",
            Kind::Tools => "st-select",
            Kind::Points => "vector",
        },
    }
}

impl Workspace {
    pub fn open_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.picker = None;
        self.finder = Some(Finder { found: Vec::new(), at: 0, scroll: UniformListScrollHandle::new() });
        self.look_up("");
        self.fields.remove(&Key::Palette);
        let field = self.field(Key::Palette, "", window, cx);
        field.update(cx, |f: &mut Field, cx| {
            f.set_placeholder("Search commands, components, layers, pages and files");
            f.edit(window, cx);
        });
    }

    pub fn close_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finder = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Lifts what was run last, and then what people often want now, to the top of the list before a word is typed.
    fn likely(&self, cmd: Cmd) -> i32 {
        use Tool::*;
        let some = [Cmd::AutoLayout, Cmd::Component, Cmd::Duplicate, Cmd::Group, Cmd::Export];
        let none = [Cmd::Pick(Draw(Shape::Frame)), Cmd::Pick(Draw(Shape::Rectangle)), Cmd::Pick(Text), Cmd::Import, Cmd::ZoomFit];
        let list = if self.ed.selection().is_empty() { none } else { some };
        let place = |list: &[Cmd]| list.iter().position(|c| *c == cmd).map(|i| 50 - i as i32);
        place(&self.ran).map(|p| p + 100).or_else(|| place(&list)).unwrap_or(0)
    }

    /// Fills the list for what is typed.
    pub fn look_up(&mut self, typed: &str) {
        let pieces = if self.home || typed.trim().is_empty() { Vec::new() } else { self.piece_names() };
        let mut list: Vec<(i32, Found)> = Vec::new();
        let mut add = |bonus: i32, found: Found| {
            if let Some(points) = score(typed, &found.label) {
                list.push((points + bonus, found));
            }
        };
        for cmd in commands::listed().filter(|c| !matches!(c, Cmd::Palette | Cmd::Escape) && self.can(*c)) {
            add(
                6 + if typed.trim().is_empty() { self.likely(cmd) } else { 0 },
                Found { go: Go::Do(cmd), label: cmd.label().into(), icon: cmd_icon(cmd), note: cmd.hint().unwrap_or_default() },
            );
        }
        for (piece, label, note) in pieces {
            add(2, Found { go: Go::Place(piece), label, icon: "component", note });
        }
        for path in self.prefs.recent_existing() {
            add(3, Found { label: documents::stem(&path), go: Go::File(path), icon: "file", note: "Recent file".into() });
        }
        if self.home {
            for (i, (name, icon, w, h)) in SIZES.iter().enumerate() {
                add(5, Found { go: Go::Size(i), label: name.to_string(), icon, note: format!("{w} × {h}") });
            }
            for (i, block) in blocks::templates().enumerate() {
                add(4, Found { go: Go::Template(i), label: block.name.into(), icon: "page", note: "Template".into() });
            }
        } else {
            for id in &self.ed.doc.pages {
                if let Some(node) = self.ed.doc.get(*id).filter(|_| *id != self.ed.page()) {
                    add(3, Found { go: Go::Page(*id), label: node.name.clone(), icon: "page", note: "Page".into() });
                }
            }
            // Without a word to look for, thousands of layers help nobody.
            let mut stack = if typed.trim().is_empty() { Vec::new() } else { self.ed.page_node().children.clone() };
            while let Some(id) = stack.pop() {
                let Some(node) = self.ed.doc.get(id) else { continue };
                add(0, Found { go: Go::Layer(id), label: layer_title(node), icon: layer_icon(node), note: self.place_of(node) });
                stack.extend(&node.children);
            }
        }
        // Equal ones stay in the order they were added.
        list.sort_by_key(|(points, _)| -points);
        list.truncate(MOST);
        if let Some(finder) = &mut self.finder {
            finder.found = list.into_iter().map(|(_, found)| found).collect();
            finder.at = 0;
            finder.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
    }

    /// Names the layers around a layer, or its page, so that layers with one name can be told apart.
    fn place_of(&self, node: &Node) -> String {
        let up = |n: &Node| n.parent.and_then(|p| self.ed.doc.get(p));
        let Some(first) = up(node) else { return String::new() };
        match up(first) {
            Some(second) if !matches!(first.kind, NodeKind::Page { .. }) => format!("{}, {}", layer_title(first), layer_title(second)),
            _ => layer_title(first),
        }
    }

    /// Up is positive, as in number fields.
    pub fn move_found(&mut self, by: f32) {
        if let Some(finder) = self.finder.as_mut().filter(|f| !f.found.is_empty()) {
            let count = finder.found.len() as i32;
            let step = -(by.signum() * by.abs().ceil()) as i32;
            finder.at = if step.abs() == 1 { (finder.at as i32 + step).rem_euclid(count) } else { (finder.at as i32 + step).clamp(0, count - 1) } as usize;
            finder.scroll.scroll_to_item(finder.at, ScrollStrategy::Nearest);
        }
    }

    pub fn run_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.finder.as_ref().and_then(|f| f.found.get(f.at)).cloned() else { return };
        self.close_finder(window, cx);
        match found.go {
            Go::Do(cmd) => {
                self.ran.retain(|c| *c != cmd);
                self.ran.insert(0, cmd);
                self.ran.truncate(LAST);
                self.run(cmd, window, cx)
            }
            Go::Page(page) => self.go_to_page(page, cx),
            Go::File(path) => self.open_path(path, window, cx),
            Go::Place(piece) => self.place_piece(&piece, cx),
            Go::Size(i) => {
                if let Some((name, _, w, h)) = SIZES.get(i) {
                    self.start_with(name, *w, *h, cx);
                }
            }
            Go::Template(i) => self.start_from(blocks::templates().nth(i).expect("listed"), cx),
            Go::Layer(id) => {
                self.settle(cx);
                self.ed.select([id]);
                let bounds = self.ed.selection_bounds();
                self.fly_to(bounds, cx);
            }
        }
        cx.notify();
    }

    pub fn palette_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.finder.as_ref()?;
        let t = Theme::get(cx);
        let typed = self.fields.get(&Key::Palette).map(|(f, _)| f.read(cx).text().to_string()).unwrap_or_default();
        let field = self.field(Key::Palette, &typed, window, cx);
        let finder = self.finder.as_ref()?;
        let count = finder.found.len();
        let list = uniform_list(
            "found",
            count,
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.filter_map(|i| this.found_row(i, cx)).collect::<Vec<_>>()),
        )
        .track_scroll(&finder.scroll)
        .h(px(ROW * count.min(SHOWN) as f32));
        let size = window.viewport_size();
        let sheet = ui::float(&t)
            .id("palette")
            .w(px(560_f32.min(f32::from(size.width) - 48.)))
            .p(px(6.))
            .rounded(px(16.))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .h(px(44.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(ui::icon("search", 15., t.muted))
                    .child(div().flex_1().min_w_0().child(field)),
            )
            .child(if count > 0 {
                list.into_any_element()
            } else {
                div().h(px(60.)).flex().items_center().justify_center().text_color(t.faint).child("Nothing found").into_any_element()
            });
        let scrim = div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_finder(window, cx)))
            .flex()
            .justify_center()
            .items_start()
            .pt((size.height * 0.14).max(px(40.)))
            .child(ui::appear("palette-in", sheet, -6., cx));
        Some(gpui::deferred(scrim).priority(3).into_any_element())
    }

    fn found_row(&self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = Theme::get(cx);
        let finder = self.finder.as_ref()?;
        let found = finder.found.get(i)?;
        let on = finder.at == i;
        Some(
            div()
                .id(("found", i))
                .role(gpui::Role::ListItem)
                .aria_label(if found.note.is_empty() { found.label.clone() } else { format!("{}, {}", found.label, found.note) })
                .aria_selected(on)
                .h(px(ROW))
                .w_full()
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(10.))
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(if on { t.text } else { t.soft })
                .when(on, |d| d.bg(t.selected))
                .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                .child(ui::icon(found.icon, 15., if on { t.text } else { t.muted }))
                .child(div().flex_1().min_w_0().truncate().child(found.label.clone()))
                .child(div().flex_none().max_w(gpui::relative(0.45)).truncate().text_size(px(12.5)).text_color(t.faint).child(found.note.clone()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(finder) = &mut this.finder {
                        finder.at = i;
                    }
                    this.run_found(window, cx);
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_name_comes_first() {
        let best = |typed: &str| {
            let mut all: Vec<&str> = ["Group", "Ungroup", "Zoom to fit", "Zoom to selection", "Auto layout", "Outline stroke", "Frame selection"].into();
            all.retain(|n| score(typed, n).is_some());
            all.sort_by_key(|n| -score(typed, n).unwrap());
            all.first().copied()
        };
        assert_eq!(best("gr"), Some("Group"));
        assert_eq!(best("ung"), Some("Ungroup"));
        assert_eq!(best("ztf"), Some("Zoom to fit"));
        assert_eq!(best("zoom sel"), Some("Zoom to selection"));
        assert_eq!(best("AL"), Some("Auto layout"));
        assert_eq!(best("xyz"), None);
        assert_eq!(score("", "anything"), Some(0));
        assert!(score("é", "CAFÉ").is_some());
        assert_eq!(score("a", ""), None);
    }
}
