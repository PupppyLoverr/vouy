//! The start screen: a new design, common sizes and the files opened last. It only shows in a window that was started without a file.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, ExternalPaths, FontWeight, MouseButton, MouseDownEvent, RenderImage, Role, Window, div, img, prelude::*, px};
use vouy_design_core::Editor;
use vouy_design_core::doc::{Node, NodeId, Rect};
use vouy_design_core::prefs::Prefs;

use crate::commands::Cmd;
use crate::overlays::menus::Menu;
use crate::panels::right::Key;
use crate::shell::BAR;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::{Workspace, blank};
use crate::{documents, thumbs};

/// A size to start with: name, icon, width and height.
pub const SIZES: [(&str, &str, f32, f32); 8] = [
    ("Phone", "phone", 402., 874.),
    ("Tablet", "tablet", 834., 1194.),
    ("Website", "laptop", 1440., 900.),
    ("Slide", "slide", 1920., 1080.),
    ("Social post", "post", 1080., 1350.),
    ("Story", "story", 1080., 1920.),
    ("App icon", "app-icon", 1024., 1024.),
    ("A4", "file", 595., 842.),
];

const SCREENSHOT: Cmd = Cmd::Extra(crate::extra::ExtraCmd::Recreate(crate::extra::recreate::Source::File));
/// The most width of the start screen.
const WIDE: f32 = 1000.;
/// The longest side of a drawn sheet.
const SHEET: f32 = 48.;

/// A size drawn in its real proportions, with a hint of what it is for.
fn sheet(name: &str, w: f32, h: f32, t: &Theme) -> gpui::Div {
    let by = SHEET / w.max(h);
    let bar = |w: f32, h: f32| div().w(px(w)).h(px(h)).rounded_full().bg(t.faint);
    let page = div()
        .w(px((w * by).round()))
        .h(px((h * by).round()))
        .flex()
        .flex_col()
        .rounded(px(5.))
        .bg(t.hover)
        .border_1()
        .border_color(t.faint)
        .group_hover("size", |s| s.border_color(t.text));
    match name {
        "Phone" => page.rounded(px(7.)).items_center().pt(px(4.)).child(bar(7., 2.)),
        "Tablet" => page.rounded(px(6.)).items_center().justify_end().pb(px(3.)).child(bar(10., 1.5)),
        "Website" => page.child(
            div().h(px(7.)).px(px(3.)).flex().items_center().gap(px(2.)).border_b_1().border_color(t.line_strong).children([0, 1, 2].map(|_| bar(2., 2.))),
        ),
        "Slide" => page.items_center().justify_center().gap(px(4.)).child(bar(20., 2.5)).child(bar(13., 1.5)),
        "Social post" => page.items_center().justify_center().child(bar(12., 12.)),
        "Story" => page.px(px(4.)).pt(px(4.)).child(div().flex().gap(px(2.)).children([0, 1, 2].map(|_| bar(5., 1.5)))),
        "App icon" => page.size(px(38.)).rounded(px(10.)).items_center().justify_center().child(ui::icon("plus", 14., t.muted)),
        _ => page.px(px(6.)).pt(px(8.)).gap(px(3.)).child(bar(12., 2.)).children([20., 20., 14.].map(|w| bar(w, 1.5))),
    }
}

/// How long ago something was, in a few words.
fn ago(seconds: u64) -> String {
    let many = |n: u64, one: &str| if n == 1 { format!("1 {one} ago") } else { format!("{n} {one}s ago") };
    match seconds {
        ..60 => "Just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => many(seconds / 3600, "hour"),
        86_400..172_800 => "Yesterday".into(),
        172_800..2_592_000 => many(seconds / 86_400, "day"),
        2_592_000..31_536_000 => many(seconds / 2_592_000, "month"),
        _ => many(seconds / 31_536_000, "year"),
    }
}

#[derive(Default)]
pub struct Recents {
    files: Vec<PathBuf>,
    pictures: HashMap<PathBuf, Arc<RenderImage>>,
    /// When each file was saved last, in words.
    saved: HashMap<PathBuf, String>,
}

impl Workspace {
    pub fn show_home(&mut self, cx: &mut Context<Self>) {
        self.home = true;
        let files = self.prefs.recent_existing();
        let saved = files.iter().filter_map(|p| Some((p.clone(), ago(std::fs::metadata(p).ok()?.modified().ok()?.elapsed().unwrap_or_default().as_secs()))));
        self.recents = Recents { saved: saved.collect(), files, ..Default::default() };
        let files = self.recents.files.clone();
        cx.spawn(async move |this, cx| {
            let folder = thumbs::folder();
            let (tidied, kept) = (folder.clone(), files.clone());
            cx.background_executor().spawn(async move { thumbs::tidy(&tidied, &kept) }).await;
            for path in files {
                let (folder, file) = (folder.clone(), path.clone());
                // A file that breaks the renderer must not cost the others their picture.
                let image = cx.background_executor().spawn(async move { thumbs::with_room(move || thumbs::of_file(&folder, &file)).flatten() }).await;
                let Some(image) = image else { continue };
                let shown = this.update(cx, |this, cx| {
                    this.recents.pictures.extend(thumbs::upload(image).map(|image| (path, image)));
                    cx.notify();
                    this.home
                });
                if !shown.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn start_blank(&mut self, cx: &mut Context<Self>) {
        // Follows a theme that was changed on this screen.
        self.begin(blank(cx));
        cx.notify();
    }

    pub fn begin(&mut self, ed: Editor) {
        self.ed = ed;
        self.precise = Default::default();
        self.tiles.reset();
        self.home = false;
        self.fit_pending = true;
    }

    /// Starts with one frame. The frame is the start of the document, not a step to undo.
    pub fn start_with(&mut self, name: &str, width: f32, height: f32, cx: &mut Context<Self>) {
        let mut ed = blank(cx);
        let page = ed.page();
        let frame = Node { name: name.into(), ..Node::frame(NodeId(0), Rect::new(0., 0., width, height)) };
        let made = ed.insert(frame, page, None);
        if let Some(id) = self.check(made, cx) {
            self.begin(Editor::open(ed.doc));
            self.ed.select([id]);
            cx.notify();
        }
    }

    /// What is typed in the search field, in small letters.
    fn home_wanted(&self, cx: &gpui::App) -> String {
        self.fields.get(&Key::HomeSearch).map(|(f, _)| f.read(cx).text().trim().to_lowercase()).unwrap_or_default()
    }

    fn sizes_found(&self, wanted: &str) -> Vec<usize> {
        SIZES.iter().enumerate().filter(|(_, (name, ..))| name.to_lowercase().contains(wanted)).map(|(i, _)| i).collect()
    }

    fn files_found(&self, wanted: &str) -> Vec<usize> {
        self.recents.files.iter().enumerate().filter(|(_, path)| documents::stem(path).to_lowercase().contains(wanted)).map(|(i, _)| i).collect()
    }

    /// Enter in the search field opens the first file, or else starts with the first size or template.
    pub fn open_first_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.home_wanted(cx);
        if wanted.is_empty() {
            return;
        }
        if let Some(path) = self.files_found(&wanted).first().and_then(|i| self.recents.files.get(*i)).cloned() {
            self.open_path(path, window, cx);
        } else if let Some((name, _, w, h)) = self.sizes_found(&wanted).first().map(|i| SIZES[*i]) {
            self.start_with(name, w, h, cx);
        } else if let Some(template) = Self::templates_found(&wanted).first() {
            self.start_from(template, cx);
        }
    }

    /// The search field in the header of the start screen.
    pub fn home_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let field = self.draft(Key::HomeSearch, "Search files, sizes and templates", window, cx);
        let width = (f32::from(window.viewport_size().width) - 440.).clamp(200., 340.);
        div().w(px(width)).flex().child(ui::search_box("home-search", field, cx).debug_selector(|| "home-search".into())).into_any_element()
    }

    /// Sizes to start with, each drawn in its proportions.
    fn size_cards(&self, found: &[usize], room: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        // Eight in one row, or two rows of four.
        let across = if room >= 900. { 8. } else { 4. };
        let card = ((room - 8. * (across - 1.)) / across).floor();
        let cards = found.iter().map(|i| {
            let (i, (name, _, w, h)) = (*i, SIZES[*i]);
            ui::stop(div().id(("size", i)))
                .role(Role::Button)
                .aria_label(format!("{name}, {w} by {h}"))
                .debug_selector(|| format!("size-{i}"))
                .w(px(card))
                .pt(px(16.))
                .pb(px(10.))
                .flex()
                .flex_col()
                .items_center()
                .rounded(px(12.))
                .bg(t.field)
                .cursor_pointer()
                .group("size")
                .hover(|s| s.bg(t.selected))
                .child(div().h(px(SHEET)).flex().items_center().child(sheet(name, w, h, &t)))
                .child(div().mt(px(10.)).font_weight(FontWeight::MEDIUM).child(name))
                .child(div().text_size(px(11.5)).text_color(t.faint).child(format!("{w} × {h}")))
                .on_click(cx.listener(move |this, _, _, cx| this.start_with(name, w, h, cx)))
        });
        div().flex().flex_wrap().gap(px(8.)).children(cards.collect::<Vec<_>>()).into_any_element()
    }

    /// The files opened last, as large pictures.
    fn recent_cards(&self, found: &[usize], room: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let across = (room / 280.).floor().max(1.);
        let card = ((room - 16. * (across - 1.)) / across).floor();
        let cards = found.iter().filter_map(|i| Some((*i, self.recents.files.get(*i)?))).map(|(i, path)| {
            let picture = self.recents.pictures.get(path).cloned();
            let folder = path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
            let when = self.recents.saved.get(path).cloned();
            let note = when.into_iter().chain(folder).collect::<Vec<_>>().join(", ");
            let open = path.clone();
            ui::stop(div().id(("recent-file", i)))
                .role(Role::Button)
                .debug_selector(|| format!("recent-file-{i}"))
                .rounded(px(12.))
                .w(px(card))
                .flex()
                .flex_col()
                .gap(px(8.))
                .cursor_pointer()
                .group("file")
                .tip(path.display().to_string())
                .child(
                    div()
                        .h(px((card * 0.6).round()))
                        .w_full()
                        .rounded(px(12.))
                        .overflow_hidden()
                        .bg(t.field)
                        .border_1()
                        .border_color(t.ring)
                        .group_hover("file", |s| s.border_color(t.faint))
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|d| match picture {
                            Some(image) => d.child(img(image).size_full().rounded(px(11.)).object_fit(gpui::ObjectFit::Cover)),
                            None => d.child(ui::icon("file", 20., t.faint)),
                        }),
                )
                .child(
                    div()
                        .px(px(2.))
                        .flex()
                        .flex_col()
                        .child(div().truncate().font_weight(FontWeight::MEDIUM).child(documents::stem(path)))
                        .child(div().truncate().text_size(px(11.5)).text_color(t.faint).child(note)),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.open_path(open.clone(), window, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.menu = Some((Menu::Recent(i), e.position));
                        cx.notify();
                    }),
                )
        });
        div().flex().flex_wrap().gap_x(px(16.)).gap_y(px(24.)).children(cards.collect::<Vec<_>>()).into_any_element()
    }

    /// The menu of one recent file.
    pub fn recent_menu(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(path) = self.recents.files.get(i).cloned() else { return div().into_any_element() };
        let gone = path.clone();
        div()
            .flex()
            .flex_col()
            .child(ui::menu_row("recent-open", "Open", None, false, true, cx).on_click(cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.open_path(path.clone(), window, cx);
            })))
            .child(ui::menu_row("recent-forget", "Remove from this list", None, false, true, cx).debug_selector(|| "recent-forget".into()).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.forget_recent(&gone, cx);
                }),
            ))
            .into_any_element()
    }

    /// Takes a file off the list. The file itself stays where it is.
    fn forget_recent(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        self.recents.files.retain(|p| p != path);
        self.prefs.recent = Prefs::load().recent;
        self.prefs.recent.retain(|p| p != path);
        self.write_prefs(cx);
        cx.notify();
    }

    pub fn home_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let width = f32::from(window.viewport_size().width);
        let room = (width - 48.).min(WIDE);
        let wanted = self.home_wanted(cx);
        let (sizes, files) = (self.sizes_found(&wanted), self.files_found(&wanted));
        let templates = self.home_templates(&wanted, room, cx);
        let nothing = sizes.is_empty() && files.is_empty() && templates.is_none();
        let part = |title: &'static str, body: AnyElement| {
            div().flex().flex_col().gap(px(12.)).child(div().font_weight(FontWeight::MEDIUM).text_color(t.muted).child(title)).child(body)
        };
        let quiet = |text: String| div().text_color(t.faint).child(text);
        let buttons = div()
            .flex()
            .flex_none()
            .gap(px(8.))
            .child(
                ui::button("home-recreate", "Start from a screenshot", false, cx)
                    .debug_selector(|| "home-recreate".into())
                    .help("Makes layers from a picture of a screen")
                    .on_click(cx.listener(|this, _, window, cx| this.run(SCREENSHOT, window, cx))),
            )
            .child(ui::button("home-open", "Open", false, cx).cmd_tip(Cmd::Open).on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Open, window, cx))))
            .child(
                ui::button("home-new", "New design", true, cx).cmd_tip(Cmd::New).on_click(cx.listener(|this, _, window, cx| this.run(Cmd::New, window, cx))),
            );
        let title = div().text_size(px(28.)).font_weight(FontWeight::MEDIUM).child("What do you want to design?");
        let hint =
            format!("Pick a size, or drop a design, a Figma file, an SVG or a picture here. {} finds everything.", Cmd::Palette.hint().unwrap_or_default());
        let top = div()
            .flex()
            .flex_wrap()
            .items_end()
            .justify_between()
            .gap(px(16.))
            .child(div().flex().flex_col().gap(px(4.)).min_w_0().child(title).child(quiet(hint).debug_selector(|| "home-hint".into())))
            .child(buttons);
        let body = div()
            .w_full()
            .max_w(px(WIDE + 48.))
            .px(px(24.))
            .pt(px(if width < 900. { 20. } else { 44. }))
            .pb(px(40.))
            .flex()
            .flex_col()
            .gap(px(32.))
            .when(wanted.is_empty(), |d| d.child(top))
            .when(!sizes.is_empty(), |d| d.child(part("Start with a size", self.size_cards(&sizes, room, cx))))
            .children(templates.map(|row| part("Templates", row)))
            .when(!files.is_empty(), |d| d.child(part("Recent", self.recent_cards(&files, room, cx))))
            .when(nothing, |d| d.child(ui::empty_state("search", "Nothing found", "No recent file, size or template has this name.", cx)))
            .when(wanted.is_empty(), |d| {
                d.child(quiet("Coming from Figma? Choose Save local copy there and open the .fig file here. It is read on this computer only.".into()))
            });
        div()
            .id("home")
            .absolute()
            .inset_0()
            .pt(px(BAR))
            .track_focus(&self.focus)
            .key_context("Home")
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, window, cx| this.open_dropped(dropped.paths().to_vec(), window, cx)))
            .child(ui::scrolls(div().id("home-scroll"), &self.scrolls.home).size_full().flex().flex_col().items_center().child(body))
            .child(ui::scroll_bar(&self.scrolls.home, cx))
            .into_any_element()
    }

    /// The first file opens here, the others in windows of their own.
    fn open_dropped(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        for path in paths {
            self.open_path(path, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_told_in_words() {
        let told = [5, 120, 3700, 90_000, 200_000, 5_000_000, 70_000_000].map(ago);
        assert_eq!(told, ["Just now", "2 min ago", "1 hour ago", "Yesterday", "2 days ago", "1 month ago", "2 years ago"]);
    }
}
