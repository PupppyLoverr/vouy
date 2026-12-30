//! Files that go along with a request: small pictures and chips in the box and the chat, and a larger look at one.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyElement, Context, Div, FontWeight, RenderImage, Role, SharedString, Stateful, Window, div, img, prelude::*, px};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use vouy_design_agents::is_text;
use vouy_design_core::doc::Vec2;
use vouy_design_core::{Editor, file};

use super::{MAX_FILE, name_of};
use crate::overlays::dialogs::Dialog;
use crate::theme::Theme;
use crate::thumbs;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// The height of a chip, and of a picture in the box.
const TALL: f32 = 48.;
/// A picture that was sent alone, and one of several.
const ALONE: (f32, f32) = (240., 180.);
const TILE: f32 = 92.;
/// The most pixels a small picture is kept with.
const SMALL: (u32, u32) = (480, 360);
const LARGE: (u32, u32) = (2400, 1800);
/// What a look at a text shows of it.
const MAX_TEXT: u64 = 24_000;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Picture,
    Design,
    Text,
    Other,
}

fn kind(path: &Path) -> Kind {
    let ending = ending(path);
    match ending.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => Kind::Picture,
        file::EXTENSION => Kind::Design,
        _ if is_text(path) => Kind::Text,
        _ => Kind::Other,
    }
}

fn ending(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// What agents can make nothing of but the name.
pub(super) fn is_closed(path: &Path) -> bool {
    kind(path) == Kind::Other
}

#[derive(Clone)]
struct Info {
    image: Option<Arc<RenderImage>>,
    /// The pixels of a picture.
    pixels: Option<(u32, u32)>,
    bytes: u64,
}

#[derive(Clone)]
enum Small {
    Loading,
    Ready(Info),
    /// The file is not there any more.
    Gone,
}

enum Large {
    Loading,
    Picture(Arc<RenderImage>, (u32, u32)),
    /// The text, and whether there is more of it.
    Text(SharedString, bool),
    Failed,
}

#[derive(Default)]
pub struct Shots {
    small: HashMap<PathBuf, Small>,
    large: Option<(PathBuf, Large)>,
}

impl Shots {
    /// A file was copied. What is known of it goes with the copy.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        if from != to
            && let Some(small) = self.small.remove(from)
        {
            self.small.insert(to.into(), small);
        }
    }

    pub fn keep_only(&mut self, files: &[PathBuf], cx: &mut gpui::App) {
        for (path, small) in std::mem::take(&mut self.small) {
            match small {
                _ if files.contains(&path) => drop(self.small.insert(path, small)),
                Small::Ready(Info { image: Some(image), .. }) => cx.drop_image(image, None),
                _ => {}
            }
        }
    }
}

/// A picture file with its pixels the right way up.
fn picture(bytes: &[u8]) -> Option<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(turn);
    Some(image)
}

/// Draws a file no larger than `max`. The size is that of a picture itself.
fn draw(path: &Path, max: (u32, u32)) -> Option<(RgbaImage, Option<(u32, u32)>)> {
    if std::fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    match kind(path) {
        Kind::Design => Some((thumbs::area(&Editor::open(file::load(path).ok()?.doc), max)?, None)),
        Kind::Picture if ending(path) == "svg" => {
            let mut ed = Editor::blank("");
            let page = ed.page();
            ed.import_svg(&std::fs::read_to_string(path).ok()?, "", page, Vec2::ZERO).ok()?;
            Some((thumbs::area(&ed, max)?, None))
        }
        Kind::Picture => {
            let image = picture(&std::fs::read(path).ok()?)?;
            let full = (image.width(), image.height());
            let small = if full.0 > max.0 || full.1 > max.1 { image.thumbnail(max.0, max.1) } else { image };
            Some((small.into_rgba8(), Some(full)))
        }
        _ => None,
    }
}

/// The start of a text file, and whether there is more.
fn start_of(path: &Path) -> Option<(String, bool)> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_TEXT + 1).read_to_end(&mut bytes).ok()?;
    let more = bytes.len() as u64 > MAX_TEXT;
    bytes.truncate(MAX_TEXT as usize);
    Some((String::from_utf8_lossy(&bytes).trim_end_matches('\u{fffd}').to_string(), more))
}

fn weight(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{} KB", bytes.div_ceil(1_000)),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// `w` by `h` inside `max`, and no larger than it is.
fn inside((w, h): (f32, f32), max: (f32, f32)) -> (f32, f32) {
    let scale = (max.0 / w.max(1.)).min(max.1 / h.max(1.)).min(1.);
    ((w * scale).max(1.), (h * scale).max(1.))
}

impl Workspace {
    /// Reads what is not known yet of some files, one after the other beside the window's thread.
    fn read_files(&mut self, files: &[PathBuf], cx: &mut Context<Self>) {
        let new: Vec<PathBuf> = files.iter().filter(|f| f.is_absolute() && !self.ai.shots.small.contains_key(*f)).cloned().collect();
        if new.is_empty() {
            return;
        }
        self.ai.shots.small.extend(new.iter().map(|f| (f.clone(), Small::Loading)));
        cx.spawn(async move |this, cx| {
            for path in new {
                let read = {
                    let path = path.clone();
                    cx.background_executor().spawn(async move {
                        let bytes = std::fs::metadata(&path).ok().filter(|m| m.is_file())?.len();
                        Some((bytes, thumbs::with_room(move || draw(&path, SMALL)).flatten()))
                    })
                };
                let read = read.await;
                let done = this.update(cx, |this, cx| {
                    // The chat may have been left meanwhile.
                    let Some(small) = this.ai.shots.small.get_mut(&path) else { return };
                    *small = match read {
                        Some((bytes, Some((image, pixels)))) => Small::Ready(Info { image: thumbs::upload(image), pixels, bytes }),
                        Some((bytes, None)) => Small::Ready(Info { image: None, pixels: None, bytes }),
                        None => Small::Gone,
                    };
                    this.chat_changed(this.at_end(), cx);
                    cx.notify();
                });
                if done.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn small(&self, path: &Path) -> Small {
        self.ai.shots.small.get(path).cloned().unwrap_or(Small::Gone)
    }

    /// The files of the next request, above its words.
    pub(super) fn box_files(&mut self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let files = self.ai.files.clone();
        if files.is_empty() {
            return None;
        }
        self.read_files(&files, cx);
        let t = Theme::get(cx);
        let tiles: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let over = matches!((kind(path), self.small(path)), (Kind::Picture, Small::Ready(Info { image: Some(_), .. }) | Small::Loading));
                let drop = ui::stop(div().id(("drop-file", i)))
                    .debug_selector(move || format!("drop-file-{i}"))
                    .role(Role::Button)
                    .tip("Remove")
                    .absolute()
                    .top(px(3.))
                    .right(px(3.))
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .map(|d| if over { d.bg(gpui::black().opacity(0.62)).hover(|s| s.bg(gpui::black().opacity(0.85))) } else { d.hover(|s| s.bg(t.selected)) })
                    .child(ui::icon("close", 9., if over { gpui::white() } else { t.muted }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if i < this.ai.files.len() {
                            this.ai.files.remove(i);
                        }
                        cx.notify();
                    }));
                let body = if over { self.file_tile(("box-file", i), path, (TALL, TALL), 12., cx) } else { self.file_chip(("box-file", i), path, true, cx) };
                div().relative().flex_none().max_w(px((width - 24.).max(60.))).child(body).child(drop)
            })
            .collect();
        // Many files scroll instead of pushing the words out of the window.
        Some(
            div()
                .id("box-files")
                .debug_selector(|| "box-files".into())
                .max_h(px(2.5 * TALL + 12.))
                .overflow_y_scroll()
                .px(px(3.))
                .pt(px(3.))
                .pb(px(6.))
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(tiles)
                .into_any_element(),
        )
    }

    /// The files of a request that was sent, at its side of the chat.
    pub(super) fn sent_files(&mut self, row: usize, files: &[String], cx: &mut Context<Self>) -> Option<Div> {
        if files.is_empty() {
            return None;
        }
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        self.read_files(&files, cx);
        let shows = |f: &PathBuf| kind(f) == Kind::Picture && matches!(self.small(f), Small::Loading | Small::Ready(Info { image: Some(_), .. }));
        let (pictures, others): (Vec<_>, Vec<_>) = files.iter().enumerate().partition(|(_, f)| shows(f));
        let one = pictures.len() == 1;
        let pictures: Vec<_> = pictures
            .into_iter()
            .map(|(i, path)| {
                let size = match self.small(path) {
                    Small::Ready(Info { image: Some(image), .. }) if one => {
                        let s = image.size(0);
                        inside((s.width.0 as f32, s.height.0 as f32), ALONE)
                    }
                    _ => (TILE, TILE),
                };
                // A thin strip would leave nothing to press.
                self.file_tile(SharedString::from(format!("sent-{row}-{i}")), path, (size.0.max(TALL), size.1.max(TALL)), 14., cx)
            })
            .collect();
        let others: Vec<_> = others.into_iter().map(|(i, path)| self.file_chip(SharedString::from(format!("sent-{row}-{i}")), path, false, cx)).collect();
        let line = |parts: Vec<Stateful<Div>>| (!parts.is_empty()).then(|| div().flex().flex_wrap().justify_end().gap(px(6.)).children(parts));
        Some(div().w_full().flex().flex_col().items_end().gap(px(6.)).children(line(pictures)).children(line(others)))
    }

    fn file_tile(&self, id: impl Into<gpui::ElementId>, path: &Path, (w, h): (f32, f32), round: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        let id = id.into();
        let name = id.to_string();
        let image = if let Small::Ready(Info { image, .. }) = self.small(path) { image } else { None };
        let to = path.to_path_buf();
        ui::stop(div().id(id))
            .debug_selector(move || name)
            .role(Role::Button)
            .tip(name_of(path))
            .flex_none()
            .w(px(w))
            .h(px(h))
            .rounded(px(round))
            .bg(t.field)
            .cursor_pointer()
            .hover(|s| s.opacity(0.88))
            .children(image.map(|i| img(i).size_full().rounded(px(round)).object_fit(gpui::ObjectFit::Cover)))
            .child(div().absolute().inset_0().rounded(px(round)).border_1().border_color(t.ring))
            .on_click(cx.listener(move |this, _, _, cx| this.look_at(to.clone(), cx)))
    }

    fn file_chip(&self, id: impl Into<gpui::ElementId>, path: &Path, room: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        let id = id.into();
        let (sel, state, kind) = (id.to_string(), self.small(path), kind(path));
        let mark = match kind {
            Kind::Picture => "image",
            Kind::Design => "frame",
            Kind::Text => match ending(path).as_str() {
                "csv" | "tsv" => "grid",
                _ => "text-left",
            },
            Kind::Other => "file",
        };
        let sort = match ending(path).as_str() {
            file::EXTENSION => "Design".into(),
            "" => "File".into(),
            other => other.chars().take(8).collect::<String>().to_uppercase(),
        };
        let (about, image) = match state {
            Small::Loading => (sort, None),
            Small::Ready(info) => (format!("{sort} · {}", weight(info.bytes)), info.image),
            // Chats of older versions kept only the names.
            Small::Gone if path.is_absolute() => ("Not found".into(), None),
            Small::Gone => (sort, None),
        };
        let there = matches!(self.small(path), Small::Ready(_));
        let to = path.to_path_buf();
        let icon = div().size(px(32.)).flex_none().flex().items_center().justify_center().rounded(px(9.)).bg(t.selected).map(|d| match image {
            Some(i) => d.child(img(i).size_full().rounded(px(9.)).object_fit(gpui::ObjectFit::Cover)),
            None => d.child(ui::icon(mark, 16., t.soft)),
        });
        let words = div()
            .min_w_0()
            .flex()
            .flex_col()
            .child(div().truncate().text_size(px(13.)).line_height(px(17.)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(name_of(path)))
            .child(div().truncate().text_size(px(11.5)).line_height(px(15.)).text_color(t.muted).child(about));
        ui::stop(div().id(id))
            .debug_selector(move || sel)
            .role(Role::Button)
            .aria_label(name_of(path))
            .h(px(TALL))
            .max_w(px(if room { 220. } else { 230. }))
            .min_w_0()
            .pl(px(8.))
            .pr(px(if room { 26. } else { 14. }))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(12.))
            .bg(if room { t.field } else { t.composer })
            .child(icon)
            .child(words)
            .when(there, |d| {
                d.cursor_pointer().hover(|s| s.bg(t.hover)).on_click(cx.listener(move |this, _, _, cx| {
                    if kind == Kind::Other {
                        // Opening it could run it, so its folder shows instead.
                        cx.reveal_path(&to);
                    } else {
                        this.look_at(to.clone(), cx);
                    }
                }))
            })
            .when(there && kind == Kind::Other, |d| d.help("Show in its folder"))
    }

    /// Shows a file large, over everything else.
    pub fn look_at(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.menu = None;
        self.look_away(cx);
        self.ai.shots.large = Some((path.clone(), Large::Loading));
        self.dialog = Some(Dialog::Look(path.clone()));
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let read = cx.background_executor().spawn(async move {
                if kind(&from) == Kind::Text {
                    return Err(start_of(&from));
                }
                Ok(thumbs::with_room(move || draw(&from, LARGE)).flatten())
            });
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                let Some((_, large)) = this.ai.shots.large.as_mut().filter(|(p, l)| *p == path && matches!(l, Large::Loading)) else { return };
                *large = match read {
                    Err(Some((text, more))) => Large::Text(text.into(), more),
                    Ok(Some((image, full))) => {
                        let full = full.unwrap_or((image.width() / 2, image.height() / 2));
                        thumbs::upload(image).map_or(Large::Failed, |i| Large::Picture(i, full))
                    }
                    _ => Large::Failed,
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Lets go of the large picture.
    pub fn look_away(&mut self, cx: &mut Context<Self>) {
        if let Some((_, Large::Picture(image, _))) = self.ai.shots.large.take() {
            cx.drop_image(image, None);
        }
    }

    pub fn look_sheet(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let view = window.viewport_size();
        let most = ((f32::from(view.width) - 96.).max(200.), (f32::from(view.height) - 170.).max(120.));
        let known = if let Small::Ready(info) = self.small(&path) { Some(info) } else { None };
        let mut about = known.map(|i| (i.pixels.map(|(w, h)| format!("{w} × {h} · ")).unwrap_or_default()) + &weight(i.bytes)).unwrap_or_default();
        let note = |text: &'static str| div().w(px(320.)).h(px(140.)).flex().items_center().justify_center().text_color(t.muted).child(text).into_any_element();
        let body = match self.ai.shots.large.as_ref().filter(|(p, _)| *p == path).map(|(_, l)| l) {
            Some(Large::Picture(image, full)) => {
                let (w, h) = inside((full.0 as f32, full.1 as f32), most);
                let picture = img(image.clone()).debug_selector(|| "look-picture".into()).w(px(w)).h(px(h)).rounded(px(10.));
                div().min_w(px(320.)).flex().justify_center().rounded(px(10.)).bg(t.composer).child(picture).into_any_element()
            }
            Some(Large::Text(text, more)) => {
                if *more {
                    about += " · Only the start is shown";
                }
                div()
                    .id("look-text")
                    .debug_selector(|| "look-text".into())
                    .w(px(most.0.min(680.)))
                    .max_h(px(most.1))
                    .overflow_y_scroll()
                    .p(px(14.))
                    .rounded(px(10.))
                    .bg(t.composer)
                    .font_family("Geist Mono")
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .child(text.clone())
                    .into_any_element()
            }
            Some(Large::Failed) => note("This file cannot be shown."),
            _ => note("Opening"),
        };
        let folder = ui::tool("look-folder", "folder", false, true, cx).tip("Show in its folder").on_click({
            let path = path.clone();
            cx.listener(move |_, _, _, cx| cx.reveal_path(&path))
        });
        let close = ui::tool("look-close", "close", false, true, cx)
            .debug_selector(|| "look-close".into())
            .tip("Close (Esc)")
            .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx)));
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(8.))
                    .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(name_of(&path)))
                    .child(div().flex_none().text_size(px(12.)).line_height(px(18.)).text_color(t.muted).child(about)),
            )
            .child(folder)
            .child(close);
        ui::float(&t)
            .id("look")
            .debug_selector(|| "look".into())
            .role(Role::Dialog)
            .aria_label(name_of(&path))
            .p(px(10.))
            .max_w(px(most.0 + 20.))
            .flex()
            .flex_col()
            .gap(px(9.))
            .rounded(px(18.))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(head)
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_told_apart_and_measured() {
        let of = |name: &str| kind(Path::new(name));
        assert_eq!([of("a.PNG"), of("a.svg"), of("a.vouydesign"), of("a.md"), of("a.pdf"), of("a")], {
            use Kind::*;
            [Picture, Picture, Design, Text, Other, Other]
        });
        assert_eq!([weight(12), weight(1_200), weight(3_450_000)], ["12 B", "2 KB", "3.5 MB"]);
        assert_eq!(inside((100., 50.), (240., 180.)), (100., 50.));
        assert_eq!(inside((1000., 250.), (240., 180.)), (240., 60.));
    }
}
