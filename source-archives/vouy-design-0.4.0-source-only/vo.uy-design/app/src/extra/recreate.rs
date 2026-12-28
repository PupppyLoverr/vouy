//! Rebuilds a screenshot as layers: a frame of its size, the original over it, and how close both are.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, ClipboardEntry, ClipboardItem, ContentMask, Context, Corners, Pixels, RenderImage, Window, canvas, div, fill, point, prelude::*, px,
    size,
};
use image::RgbaImage;
use vouy_design_core::doc::{NodeId, Vec2};
use vouy_design_core::ops::original::{Match, ORIGINAL, TOLERANCE, agent_request, compare, original_in, read_picture, recreated_around};

use crate::commands::Cmd;
use crate::extra::ExtraCmd;
use crate::overlays::dialogs::Ask;
use crate::theme::{MARK, Theme};
use crate::thumbs;
use crate::ui::{self, Tips};
use crate::workspace::{Workspace, blank};

/// Where the screenshot comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    File,
    Layer,
    Clipboard,
}

/// How the original lies over the design.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    #[default]
    Blend,
    Split,
    Difference,
}

/// The side of the parts that a picture is cut into, because graphics cards limit the size of one.
const PART: u32 = 1024;
/// How long the design has to rest before it is compared again.
const PAUSE: Duration = Duration::from_millis(400);

/// A picture in parts, each with its place and size in pixels.
struct Sheet(Vec<([u32; 4], Arc<RenderImage>)>);

impl Sheet {
    fn new(picture: &RgbaImage) -> Self {
        let (w, h) = picture.dimensions();
        let corners = (0..h).step_by(PART as usize).flat_map(|y| (0..w).step_by(PART as usize).map(move |x| (x, y)));
        Self(
            corners
                .filter_map(|(x, y)| {
                    let (pw, ph) = (PART.min(w - x), PART.min(h - y));
                    let part = image::imageops::crop_imm(picture, x, y, pw, ph).to_image();
                    Some(([x, y, pw, ph], thumbs::upload(part)?))
                })
                .collect(),
        )
    }
}

/// The state of a design: which document, which frame and which revision.
type Seen = (u64, NodeId, u64);

struct Checked {
    of: Seen,
    /// Or why nothing could be compared.
    found: Result<Match, String>,
    difference: Option<Sheet>,
}

pub struct Recreate {
    /// The document and the frame whose original is shown.
    over: Option<(u64, NodeId)>,
    pub look: Look,
    /// From 0 to 100.
    pub opacity: f32,
    /// How much of the width shows the original, from 0 to 100.
    pub split: f32,
    /// The picture of the original, by its key. Without parts when it cannot be read.
    picture: Option<(String, Sheet)>,
    reading: bool,
    checked: Option<Checked>,
    checking: bool,
    /// Pictures to free with the next frame.
    stale: Vec<Arc<RenderImage>>,
}

impl Default for Recreate {
    fn default() -> Self {
        Self { over: None, look: Look::default(), opacity: 50., split: 50., picture: None, reading: false, checked: None, checking: false, stale: Vec::new() }
    }
}

impl Recreate {
    fn drop_sheet(&mut self, sheet: Option<Sheet>) {
        self.stale.extend(sheet.into_iter().flat_map(|s| s.0).map(|(_, image)| image));
    }
}

impl Workspace {
    // Making the frame

    pub fn has_lone_picture(&self) -> bool {
        self.lone_picture().is_some()
    }

    pub fn recreate_from(&mut self, from: Source, window: &mut Window, cx: &mut Context<Self>) {
        match from {
            Source::File => self.pick(Ask::Screenshot, window, cx),
            Source::Layer => {
                let name = self.ed.editable_selection().first().and_then(|id| self.ed.doc.get(*id)).map(|n| n.name.clone()).unwrap_or_default();
                let bytes = self.lone_picture().and_then(|key| self.ed.doc.images.get(&key).cloned());
                if let Some(bytes) = bytes {
                    self.recreate(bytes.to_vec(), &name, cx);
                }
            }
            Source::Clipboard => {
                let item = cx.read_from_clipboard();
                for entry in item.iter().flat_map(|i| i.entries()) {
                    match entry {
                        ClipboardEntry::Image(image) => return self.recreate(image.bytes.clone(), "", cx),
                        ClipboardEntry::ExternalPaths(paths) => {
                            if let Some(path) = paths.paths().first() {
                                return self.recreate_file(&path.clone(), cx);
                            }
                        }
                        ClipboardEntry::String(_) => {}
                    }
                }
                self.hint("There is no picture on the clipboard. Take a screenshot or copy a picture first.", cx);
            }
        }
    }

    pub fn recreate_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let name = crate::documents::stem(path);
        match crate::documents::read_image(path) {
            Ok(bytes) => self.recreate(bytes, &name, cx),
            Err(e) => self.say(format!("{name} was not opened. {e}"), true, cx),
        }
    }

    fn recreate(&mut self, bytes: Vec<u8>, name: &str, cx: &mut Context<Self>) {
        self.settle(cx);
        let made = if self.home {
            // The start screen goes only when there is something to show.
            let mut ed = blank(cx);
            let made = ed.recreate(bytes, name);
            if made.is_ok() {
                self.begin(ed);
            }
            made
        } else {
            self.ed.recreate(bytes, name)
        };
        let Some(frame) = self.check(made, cx) else { return };
        self.right_tab = Default::default();
        self.set_over(Some(frame), cx);
        if !self.fit_pending {
            self.fly_to(self.ed.bounds(frame), cx);
        }
    }

    // What is shown

    /// The frame that is selected, when it is rebuilt from a picture.
    fn recreated_now(&self) -> Option<NodeId> {
        let [id] = self.ed.top_selection()[..] else { return None };
        original_in(&self.ed.doc, id).map(|_| id)
    }

    /// The frame whose original is over the canvas.
    pub fn over_now(&self) -> Option<NodeId> {
        let (serial, frame) = self.extra.recreate.over.filter(|_| !self.preview && !self.home)?;
        (serial == self.file.serial && self.ed.doc.page_of(frame) == Some(self.ed.page())).then_some(frame)
    }

    fn set_over(&mut self, frame: Option<NodeId>, cx: &mut Context<Self>) {
        self.extra.recreate.over = frame.map(|f| (self.file.serial, f));
        if frame.is_none() {
            let state = &mut self.extra.recreate;
            let gone = [state.picture.take().map(|(_, sheet)| sheet), state.checked.as_mut().and_then(|c| c.difference.take())];
            gone.into_iter().for_each(|sheet| state.drop_sheet(sheet));
        }
        cx.notify();
    }

    /// The frame that showing or hiding the original is about.
    pub fn original_target(&self) -> Option<NodeId> {
        self.over_now().or_else(|| recreated_around(&self.ed.doc, *self.ed.top_selection().first()?))
    }

    pub fn flip_original(&mut self, cx: &mut Context<Self>) {
        let to = if self.over_now().is_some() { None } else { self.original_target() };
        self.set_over(to, cx);
    }

    pub fn set_look_over(&mut self, look: Look, cx: &mut Context<Self>) {
        self.extra.recreate.look = look;
        cx.notify();
    }

    /// The original over the canvas. It takes no input, so the design under it can be edited.
    pub fn original_layer(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.extra.recreate.over.is_some_and(|(serial, _)| serial != self.file.serial) {
            // Another file was opened in this window.
            self.set_over(None, cx);
        }
        let shown = self.over_now();
        if let Some(frame) = shown {
            self.read_original(frame, cx);
            if self.extra.recreate.look == Look::Difference && self.recreated_now().is_none_or(|now| now == frame) {
                self.check_match(frame, cx);
            }
        } else if self.extra.recreate.stale.is_empty() {
            return None;
        }
        let state = &self.extra.recreate;
        let opacity = if state.look == Look::Blend { state.opacity / 100. } else { 1. };
        let entity = cx.entity();
        let paint = canvas(|_, _, _| {}, move |bounds, _, window, cx| entity.update(cx, |this, _| this.paint_original(shown, bounds, window)));
        Some(div().absolute().inset_0().opacity(opacity).child(paint.size_full()).into_any_element())
    }

    /// Where the original is in the window. Nothing for a frame that is turned.
    pub fn original_bounds(&self, frame: NodeId) -> Option<Bounds<Pixels>> {
        let (original, _) = original_in(&self.ed.doc, frame)?;
        let turn = self.ed.doc.world_transform(original);
        if turn.b.abs() > 1e-4 || turn.c.abs() > 1e-4 || turn.a <= 0. || turn.d <= 0. {
            return None;
        }
        let b = self.ed.bounds(original)?;
        Some(Bounds::from_corners(self.at(Vec2::new(b.x, b.y)), self.at(Vec2::new(b.x + b.w, b.y + b.h))))
    }

    fn paint_original(&mut self, frame: Option<NodeId>, area: Bounds<Pixels>, window: &mut Window) {
        for image in self.extra.recreate.stale.drain(..) {
            let _ = window.drop_image(image);
        }
        let Some((frame, all)) = frame.and_then(|f| Some((f, self.original_bounds(f)?))) else { return };
        let Some((_, key)) = original_in(&self.ed.doc, frame) else { return };
        let state = &self.extra.recreate;
        let sheet = match state.look {
            Look::Difference => state.checked.as_ref().filter(|c| (c.of.0, c.of.1) == (self.file.serial, frame)).and_then(|c| c.difference.as_ref()),
            _ => state.picture.as_ref().filter(|(k, _)| *k == key).map(|(_, sheet)| sheet),
        };
        let Some(sheet) = sheet.filter(|s| !s.0.is_empty()) else { return };
        let mut seen = all;
        if state.look == Look::Split {
            seen.size.width = all.size.width * (state.split / 100.);
        }
        let dpr = window.scale_factor();
        let snap = |v: Pixels| px((f32::from(v) * dpr).round() / dpr);
        let (w, h) = sheet.0.iter().fold((1, 1), |(w, h), ([x, y, pw, ph], _)| (w.max(x + pw), h.max(y + ph)));
        let place =
            |x: u32, y: u32| point(snap(all.left() + all.size.width * (x as f32 / w as f32)), snap(all.top() + all.size.height * (y as f32 / h as f32)));
        window.with_content_mask(Some(ContentMask { bounds: seen.intersect(&area) }), |window| {
            for ([x, y, pw, ph], image) in &sheet.0 {
                let b = Bounds::from_corners(place(*x, *y), place(x + pw, y + ph));
                if b.intersects(&area) {
                    let _ = window.paint_image(b, b, Corners::default(), image.clone(), 0, false);
                }
            }
        });
        if state.look == Look::Split {
            let line = Bounds::new(point(seen.right() - px(0.5), all.top()), size(px(1.), all.size.height));
            window.with_content_mask(Some(ContentMask { bounds: area }), |window| window.paint_quad(fill(line, MARK)));
        }
    }

    // Work away from the window

    fn read_original(&mut self, frame: NodeId, cx: &mut Context<Self>) {
        let Some((_, key)) = original_in(&self.ed.doc, frame) else { return };
        if self.extra.recreate.reading || self.extra.recreate.picture.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let Some(bytes) = self.ed.doc.images.get(&key).cloned() else { return };
        self.extra.recreate.reading = true;
        cx.spawn(async move |this, cx| {
            let sheet = cx.background_executor().spawn(async move { read_picture(&bytes).map(|p| Sheet::new(&p)) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = &sheet {
                    this.say(e.to_string(), true, cx);
                }
                let state = &mut this.extra.recreate;
                state.reading = false;
                let old = state.picture.replace((key, sheet.unwrap_or(Sheet(Vec::new()))));
                state.drop_sheet(old.map(|(_, sheet)| sheet));
                cx.notify();
            });
        })
        .detach();
    }

    /// Compares the frame with its original again when something changed since the last time.
    fn check_match(&mut self, frame: NodeId, cx: &mut Context<Self>) {
        let now: Seen = (self.file.serial, frame, self.ed.rev());
        let state = &self.extra.recreate;
        let with_picture = state.look == Look::Difference && self.over_now() == Some(frame);
        let before = state.checked.as_ref();
        let known = before.is_some_and(|c| c.of == now && (!with_picture || c.difference.is_some() || c.found.is_err()));
        if known || state.checking || self.ed.is_live() {
            return;
        }
        let pause = before.is_some_and(|c| (c.of.0, c.of.1) == (now.0, frame) && c.of.2 != now.2);
        self.extra.recreate.checking = true;
        cx.spawn(async move |this, cx| {
            if pause {
                cx.background_executor().timer(PAUSE).await;
            }
            // The newest state counts, also of what changed while this waited.
            let Ok((of, doc)) = this.read_with(cx, |this, _| ((this.file.serial, frame, this.ed.rev()), this.ed.doc.clone())) else { return };
            let work = move || {
                let mut found = compare(&doc, frame, TOLERANCE, with_picture).map_err(|e| e.to_string())?;
                let difference = found.picture.take().map(|p| Sheet::new(&p));
                Ok((found, difference))
            };
            let made = cx.background_executor().spawn(async move { thumbs::with_room(work) }).await;
            let made = made.unwrap_or_else(|| Err("The frame could not be drawn.".to_string()));
            let _ = this.update(cx, |this, cx| {
                let (found, difference) = match made {
                    Ok((found, difference)) => (Ok(found), difference),
                    Err(e) => (Err(e), None),
                };
                let state = &mut this.extra.recreate;
                state.checking = false;
                let old = state.checked.replace(Checked { of, found, difference });
                state.drop_sheet(old.and_then(|c| c.difference));
                cx.notify();
            });
        })
        .detach();
    }

    /// The match of a frame in percent, once it is known.
    pub fn match_of(&self, frame: NodeId) -> Option<f64> {
        let checked = self.extra.recreate.checked.as_ref().filter(|c| (c.of.0, c.of.1) == (self.file.serial, frame))?;
        checked.found.as_ref().ok().map(Match::percent)
    }

    // The panel

    pub fn copy_agent_request(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let Some(frame) = self.original_target() else { return };
        let Some(path) = self.file.path.clone() else {
            self.hint("Save the design first. The agent opens it as a file.", cx);
            return;
        };
        let Some(text) = agent_request(&self.ed.doc, frame, &path) else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        if self.unsaved() {
            self.hint("Copied. Save the design too, so that the agent sees this frame.", cx);
        } else {
            self.say("Copied. Paste it to an agent that has the tools of vo.uy Design.", false, cx);
        }
    }

    pub fn original_section(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let frame = self.recreated_now()?;
        self.check_match(frame, cx);
        let t = Theme::get(cx);
        let line = || div().h(px(ui::LINE)).flex().items_center().gap(px(6.));
        let note = |text: String| div().text_size(px(11.5)).text_color(t.faint).child(text).into_any_element();
        let checked = self.extra.recreate.checked.as_ref().filter(|c| (c.of.0, c.of.1) == (self.file.serial, frame));
        let (shown, problem) = match checked.map(|c| &c.found) {
            None => ("Comparing".to_string(), None),
            Some(Ok(found)) => {
                let (drawn, original) = (found.frame, found.original);
                let sizes = format!("The frame is {} × {} and the original {} × {}.", drawn.0, drawn.1, original.0, original.1);
                (format!("{}%", found.percent()), (drawn != original).then_some(sizes))
            }
            Some(Err(e)) => ("Unknown".to_string(), Some(e.clone())),
        };
        let amount = div()
            .id("match-percent")
            .debug_selector(|| "match-percent".into())
            .tip(format!("The share of pixels that look like the original. Each color may be off by {TOLERANCE} of 255."))
            .child(shown);
        let mut rows = vec![line().child(div().flex_1().text_color(t.muted).child("Match")).child(amount).into_any_element()];
        rows.extend(problem.map(note));
        let over = self.over_now() == Some(frame);
        rows.push(ui::switch("Show over the design", over, cx, move |this, cx| this.set_over((!over).then_some(frame), cx)));
        if over {
            let look = self.extra.recreate.look;
            let looks = [(Look::Blend, "Blend"), (Look::Split, "Split"), (Look::Difference, "Difference")].map(|(to, name)| {
                ui::segment(name, look == to, cx)
                    .debug_selector(move || format!("look-{name}"))
                    .aria_label(name)
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_look_over(to, cx)))
            });
            rows.push(ui::row(vec![ui::segments(cx).children(looks).into_any_element()]));
            let value = match look {
                Look::Blend => Some(("original-opacity", "Opacity", self.extra.recreate.opacity)),
                Look::Split => Some(("original-split", "Original", self.extra.recreate.split)),
                Look::Difference => None,
            };
            if let Some((id, name, value)) = value {
                let set = move |this: &mut Self, v: f32, cx: &mut Context<Self>| {
                    let state = &mut this.extra.recreate;
                    *(if look == Look::Blend { &mut state.opacity } else { &mut state.split }) = v;
                    cx.notify();
                };
                rows.push(
                    line()
                        .child(div().w(px(56.)).flex_none().text_color(t.muted).child(name))
                        .child(ui::slider(id, Some(value), 0. ..=100., 1., set, cx).aria_label(name))
                        .child(div().w(px(36.)).flex_none().text_right().child(format!("{value}%")))
                        .into_any_element(),
                );
            } else {
                rows.push(note("What differs is red.".into()));
            }
            if self.original_bounds(frame).is_none() {
                rows.push(note("The original only shows over a frame that is not turned.".into()));
            }
        }
        let copy = ui::button("copy-agent-request", "Copy request for an agent", false, cx)
            .debug_selector(|| "copy-agent-request".into())
            .flex_1()
            .rounded(px(8.))
            .h(px(ui::LINE))
            .text_size(px(12.5))
            .cmd_tip(Cmd::Extra(ExtraCmd::AgentRequest))
            .on_click(cx.listener(|this, _, _, cx| this.copy_agent_request(cx)));
        rows.push(ui::row(vec![copy.into_any_element()]));
        Some(ui::section(ORIGINAL, None, rows, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_is_cut_into_parts_and_keeps_its_colors() {
        let sheet = Sheet::new(&RgbaImage::from_fn(PART + 6, 2, |x, _| image::Rgba([200, 100, x as u8, 128])));
        assert_eq!(sheet.0.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [[0, 0, PART, 2], [PART, 0, 6, 2]]);
        // Blue comes first in the window. The window itself multiplies with the alpha.
        assert_eq!(sheet.0[1].1.as_bytes(0).unwrap()[..8], [0, 100, 200, 128, 1, 100, 200, 128]);
    }
}
