//! The start screen: a box to ask for a design, common sizes, the files opened last and templates. It only shows in a window that was started without a file.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, ExternalPaths, Focusable, FontWeight, MouseButton, MouseDownEvent, RenderImage, Role, SharedString, Window, div, img,
    prelude::*, px,
};
use vouy_design_core::Editor;
use vouy_design_core::blocks;
use vouy_design_core::doc::{Node, NodeId, Rect};
use vouy_design_core::prefs::Prefs;

use crate::ai::Place;
use crate::commands::Cmd;
use crate::overlays::menus::{Menu, Row};
use crate::shell::BAR;
use crate::shell::sky::{self, Sky};
use crate::shell::templates::Sort;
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
    ("Post", "post", 1080., 1350.),
    ("Story", "story", 1080., 1920.),
    ("App icon", "app-icon", 1024., 1024.),
    ("A4", "file", 595., 842.),
];

const SCREENSHOT: Cmd = Cmd::Extra(crate::extra::ExtraCmd::Recreate(crate::extra::recreate::Source::File));
/// The list at the left, and the least width of a window that shows it.
const SIDE: f32 = 240.;
const SIDE_FROM: f32 = 900.;
/// The corner of the page beside the list.
const CORNER: f32 = 13.;
/// The one column of the start screen.
const COLUMN: f32 = 720.;
const HEADLINE: (f32, f32) = (408.2, 50.);
/// How wide the picture of Vouy stands on the box.
const VOUY: (f32, f32) = (158., 113.);
/// The templates that show without opening their page.
const FIRST: [&str; 4] = ["phone-app", "landing", "dashboard", "pitch"];
/// The most files of one folder in the list at the left.
const IN_FOLDER: usize = 6;

/// The outline of a size, as wide, as high and as round as this.
fn glyph(i: usize) -> (f32, f32, f32) {
    [(13., 26., 4.), (19., 26., 4.), (34., 22., 4.), (36., 20., 3.), (21., 26., 3.), (15., 26., 4.), (24., 24., 7.), (19., 26., 2.)][i]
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

/// The same in one letter: 2m, 3h, 5d.
fn ago_short(seconds: u64) -> String {
    match seconds {
        ..60 => "now".into(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        86_400..31_536_000 => format!("{}d", seconds / 86_400),
        _ => format!("{}y", seconds / 31_536_000),
    }
}

#[derive(Default)]
pub struct Recents {
    files: Vec<PathBuf>,
    pictures: HashMap<PathBuf, Arc<RenderImage>>,
    /// How long ago each file was saved, in seconds.
    saved: HashMap<PathBuf, u64>,
    /// The page with all templates is open, with one kind of them.
    pub templates: Option<Sort>,
    sky: Option<Entity<Sky>>,
    vouy: Option<Arc<RenderImage>>,
    /// The box had the keyboard once.
    met: bool,
}

/// The picture of Vouy that looks over the box.
fn vouy() -> Option<Arc<RenderImage>> {
    let image = image::load_from_memory_with_format(include_bytes!("../../assets/home/vouy.webp"), image::ImageFormat::WebP).ok()?;
    thumbs::upload(image.into_rgba8())
}

impl Workspace {
    pub fn show_home(&mut self, cx: &mut Context<Self>) {
        self.home = true;
        let files = self.prefs.recent_existing();
        let saved = files.iter().filter_map(|p| Some((p.clone(), std::fs::metadata(p).ok()?.modified().ok()?.elapsed().unwrap_or_default().as_secs())));
        self.recents = Recents { saved: saved.collect(), files, ..Default::default() };
        self.ai_meet();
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
        self.leave_home();
        self.fit_pending = true;
    }

    /// The pictures of the start screen are not needed again.
    pub fn leave_home(&mut self) {
        self.home = false;
        self.recents.sky = None;
        self.recents.templates = None;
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

    /// Common sizes, each as an outline over its name.
    fn size_row(&self, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let sizes =
            SIZES.iter().enumerate().map(|(i, (name, _, w, h))| {
                let (wide, high, round) = glyph(i);
                ui::stop(div().id(("size", i)))
                    .role(Role::Button)
                    .aria_label(format!("{name}, {w} by {h}"))
                    .debug_selector(|| format!("size-{i}"))
                    .tip(format!("{w} × {h}"))
                    .map(|d| if narrow { d.w(gpui::relative(0.25)) } else { d.flex_1() })
                    .h(px(66.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(9.))
                    .rounded(px(12.))
                    .cursor_pointer()
                    .group("size")
                    .text_size(px(12.5))
                    .text_color(t.soft)
                    .hover(|s| s.bg(t.hover).text_color(t.text))
                    .child(div().h(px(26.)).flex().items_center().child(
                        div().w(px(wide)).h(px(high)).rounded(px(round)).border_1().border_color(t.soft).group_hover("size", |s| s.border_color(t.text)),
                    ))
                    .child(*name)
                    .on_click(cx.listener(move |this, _, _, cx| this.start_with(name, *w, *h, cx)))
            });
        div().mt(px(26.)).flex().when(narrow, |d| d.flex_wrap()).children(sizes.collect::<Vec<_>>()).into_any_element()
    }

    /// The files opened last, as pictures.
    fn recent_cards(&self, across: usize, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let card = card_width(across, room);
        let cards = self.recents.files.iter().take(across).enumerate().map(|(i, path)| {
            let picture = self.recents.pictures.get(path).cloned();
            let when = self.recents.saved.get(path).map(|s| ago(*s)).unwrap_or_default();
            let open = path.clone();
            ui::stop(div().id(("recent-file", i)))
                .role(Role::Button)
                .aria_label(format!("{}. {when}", documents::stem(path)))
                .debug_selector(|| format!("recent-file-{i}"))
                .w(px(card))
                .rounded(px(12.))
                .cursor_pointer()
                .group("card")
                .tip(path.display().to_string())
                .child(
                    div()
                        .h(px((card * 0.6).round()))
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .overflow_hidden()
                        .bg(t.field)
                        .border_1()
                        .border_color(t.ring)
                        .group_hover("card", |s| s.border_color(t.faint))
                        .map(|d| match picture {
                            Some(image) => d.child(img(image).size_full().rounded(px(11.)).object_fit(gpui::ObjectFit::Cover)),
                            None => d.child(ui::icon("file", 20., t.faint)),
                        }),
                )
                .child(words(documents::stem(path), when, &t))
                .on_click(cx.listener(move |this, _, window, cx| this.open_path(open.clone(), window, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.menu = Some((Menu::Recent(i), e.position));
                        cx.notify();
                    }),
                )
        });
        div().flex().gap(px(CARD_GAP)).children(cards.collect::<Vec<_>>()).into_any_element()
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

    /// The files opened last, by the folder they are in.
    fn folders(&self) -> Vec<(PathBuf, Vec<usize>)> {
        let mut all: Vec<(PathBuf, Vec<usize>)> = Vec::new();
        for (i, path) in self.recents.files.iter().enumerate() {
            let folder = path.parent().unwrap_or(path);
            match all.iter_mut().find(|(f, _)| f == folder) {
                Some((_, files)) => files.push(i),
                None => all.push((folder.to_path_buf(), vec![i])),
            }
        }
        all.iter_mut().for_each(|(_, files)| files.truncate(IN_FOLDER));
        all
    }

    /// The list at the left: what to start with, and the last files by folder.
    fn home_side(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let row = |id: &'static str, icon: &'static str, name: &'static str, note: Option<String>, on: bool| {
            ui::stop(div().id(id))
                .debug_selector(move || id.into())
                .role(Role::Button)
                .aria_label(name)
                .h(px(32.))
                .px(px(9.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(11.))
                .rounded(px(9.))
                .cursor_pointer()
                .text_size(px(13.))
                .when(on, |d| d.bg(t.selected))
                .hover(|s| s.bg(if on { t.selected } else { t.hover }))
                .child(ui::icon(icon, 16., t.soft))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .children(note.map(|n| div().text_size(px(12.)).text_color(t.faint).child(n)))
        };
        let run = |id, icon, name, cmd: Cmd, cx: &mut Context<Self>| {
            row(id, icon, name, cmd.hint(), false).on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)))
        };
        let all = self.recents.templates.is_some();
        let start = [
            run("home-new", "plus", "New design", Cmd::New, cx),
            run("home-search", "search", "Search", Cmd::Palette, cx),
            run("home-open", "folder-open", "Open", Cmd::Open, cx),
            run("home-recreate", "image", "From a screenshot", SCREENSHOT, cx),
            row("home-templates", "grid", "Templates", None, all)
                .on_click(cx.listener(move |this, _, _, cx| this.show_templates((!all).then_some(Sort::All), cx))),
        ];
        let folders = self.folders().into_iter().enumerate().map(|(n, (folder, files))| {
            let name = folder.file_name().map_or_else(|| folder.display().to_string(), |f| f.to_string_lossy().into_owned());
            let files = files.into_iter().map(|i| {
                let path = self.recents.files[i].clone();
                let when = self.recents.saved.get(&path).map(|s| ago_short(*s));
                ui::stop(div().id(("folder-file", i)))
                    .debug_selector(move || format!("folder-file-{i}"))
                    .role(Role::Button)
                    .h(px(32.))
                    .pl(px(36.))
                    .pr(px(9.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(t.soft)
                    .hover(|s| s.bg(t.hover).text_color(t.text))
                    .child(div().flex_1().min_w_0().truncate().child(documents::stem(&path)))
                    .children(when.map(|w| div().text_size(px(12.)).text_color(t.faint).child(w)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_path(path.clone(), window, cx)))
            });
            let files: Vec<_> = files.collect();
            let head = div()
                .id(("folder", n))
                .h(px(32.))
                .px(px(9.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(11.))
                .text_size(px(13.))
                .help(folder.display().to_string())
                .child(ui::icon("folder", 16., t.soft))
                .child(div().flex_1().min_w_0().truncate().child(name));
            div().flex().flex_col().flex_none().child(head).children(files)
        });
        let folders: Vec<_> = folders.collect();
        let title = (!folders.is_empty())
            .then(|| div().h(px(28.)).mt(px(18.)).px(px(9.)).flex().flex_none().items_center().text_size(px(12.5)).text_color(t.muted).child("Folders"));
        let settings = row("home-settings", "sliders", "Settings", None, false).on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::Settings, e, cx)));
        div()
            .debug_selector(|| "home-side".into())
            .w(px(SIDE))
            .h_full()
            .flex_none()
            .pt(px(BAR + 8.))
            .px(px(8.))
            .pb(px(8.))
            .flex()
            .flex_col()
            .children(start)
            .children(title)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(ui::scrolls(div().id("folders"), &self.scrolls.folders).size_full().flex().flex_col().children(folders))
                    .child(ui::scroll_bar(&self.scrolls.folders, cx)),
            )
            .child(settings)
            .into_any_element()
    }

    /// The menu of the settings that count for every design.
    pub fn settings_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .child(ui::menu_title("Theme", cx))
            .child(self.theme_choice(cx))
            .child(self.rows([Cmd::Shortcuts, Cmd::About].map(|cmd| Row::Do(cmd, true)).into(), cx))
            .into_any_element()
    }

    /// The headline and the box, with Vouy looking over its edge.
    fn home_hero(&mut self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        if self.recents.vouy.is_none() {
            self.recents.vouy = vouy();
        }
        let vouy = self
            .recents
            .vouy
            .clone()
            .filter(|_| room >= HEADLINE.0 + VOUY.0 + 40.)
            .map(|image| img(image).absolute().right(px(20.)).bottom(px(-22.)).w(px(VOUY.0)).h(px(VOUY.1)));
        let headline = div()
            .id("home-title")
            .role(Role::Heading)
            .aria_label("What shall we design?")
            .child(gpui::svg().path("home/headline.svg").w(px(HEADLINE.0)).h(px(HEADLINE.1)).text_color(t.text));
        let field = self.ai_field(window, cx);
        if !std::mem::replace(&mut self.recents.met, true) && self.dialog.is_none() {
            window.focus(&field.focus_handle(cx), cx);
        }
        div()
            .flex()
            .flex_col()
            .child(div().relative().h(px(60.)).px(px(12.)).child(headline).children(vouy))
            .child(self.message_box(Place::Home, room, window, cx))
            .child(self.under_box(cx).mt(px(6.)).px(px(8.)))
            .into_any_element()
    }

    pub fn home_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let width = f32::from(window.viewport_size().width);
        let side = width >= SIDE_FROM;
        let main = if side { width - SIDE } else { width };
        let sky = self.recents.sky.get_or_insert_with(|| cx.new(|cx| Sky::new(window, cx))).clone();
        sky.update(cx, |sky, _| sky.round = if side { CORNER } else { 0. });
        let body = match self.recents.templates {
            Some(sort) => self.templates_page(sort, main - 48., cx),
            None => {
                let room = (main - 48.).min(COLUMN);
                let narrow = room < 600.;
                let across = if narrow { 2 } else { 4 };
                let title = |name: &'static str| {
                    div()
                        .h(px(28.))
                        .mt(px(28.))
                        .mb(px(8.))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(13.))
                        .text_color(t.muted)
                        .child(name)
                };
                let hero = self.home_hero(room, window, cx);
                let recent = !self.recents.files.is_empty();
                let first = blocks::templates().filter(|b| FIRST.contains(&b.id)).take(across).collect();
                let all = ui::word("all-templates", "All templates", false, cx)
                    .debug_selector(|| "all-templates".into())
                    .ml_auto()
                    .on_click(cx.listener(|this, _, _, cx| this.show_templates(Some(Sort::All), cx)));
                let ways = (!side).then(|| {
                    let way = |id: &'static str, name: &'static str, cmd: Cmd, cx: &mut Context<Self>| {
                        ui::button(id, name, false, cx)
                            .debug_selector(move || id.into())
                            .on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)))
                    };
                    let new = way("home-new", "New design", Cmd::New, cx);
                    let open = way("home-open", "Open", Cmd::Open, cx);
                    div().mt(px(18.)).flex().flex_wrap().gap(px(8.)).child(new).child(open).child(way("home-recreate", "From a screenshot", SCREENSHOT, cx))
                });
                div()
                    .w(px(room))
                    // The sky stands behind the headline.
                    .pt(px(if window.viewport_size().height < px(700.) { 130. } else { 196. }))
                    .pb(px(40.))
                    .flex()
                    .flex_col()
                    .child(hero)
                    .children(ways)
                    .child(self.size_row(narrow, cx))
                    .when(recent, |d| d.child(title("Recent")).child(self.recent_cards(across, room, cx)))
                    .child(title("Templates").child(all))
                    .child(self.template_cards(first, across, room, cx))
                    .into_any_element()
            }
        };
        let scene = self.recents.templates.is_none().then(|| div().absolute().top_0().left_0().w_full().h(px(sky::HIGH)).child(sky));
        let content = div().relative().w_full().flex().flex_col().items_center().children(scene).child(body);
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(t.canvas)
            .when(side, |d| d.rounded_tl(px(CORNER)).border_l_1().border_color(t.ring))
            .child(ui::scrolls(div().id("home-scroll"), &self.scrolls.home).size_full().child(content))
            .child(ui::scroll_bar(&self.scrolls.home, cx));
        div()
            .id("home")
            .absolute()
            .inset_0()
            .flex()
            .bg(t.panel)
            .track_focus(&self.focus)
            .key_context("Home")
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, window, cx| this.open_dropped(dropped.paths().to_vec(), window, cx)))
            .children(side.then(|| self.home_side(cx)))
            .child(main)
            .into_any_element()
    }

    /// The first file opens here, the others in windows of their own.
    fn open_dropped(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        for path in paths {
            self.open_path(path, window, cx);
        }
    }
}

pub const CARD_GAP: f32 = 12.;

/// How wide each of some cards is in a row.
pub fn card_width(across: usize, room: f32) -> f32 {
    ((room - CARD_GAP * (across as f32 - 1.)) / across as f32).floor()
}

/// The name and a note under a card.
pub fn words(name: impl Into<SharedString>, note: impl Into<SharedString>, t: &Theme) -> gpui::Div {
    div()
        .px(px(2.))
        .pt(px(8.))
        .flex()
        .flex_col()
        .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(name.into()))
        .child(div().truncate().text_size(px(12.)).text_color(t.muted).child(note.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_told_in_words() {
        let told = [5, 120, 3700, 90_000, 200_000, 5_000_000, 70_000_000].map(ago);
        assert_eq!(told, ["Just now", "2 min ago", "1 hour ago", "Yesterday", "2 days ago", "1 month ago", "2 years ago"]);
        assert_eq!([5, 120, 3700, 90_000, 70_000_000].map(ago_short), ["now", "2m", "1h", "1d", "2y"]);
    }
}
