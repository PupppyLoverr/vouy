//! The font list: every name in its own letters, and the text on the picture changes while you move through it.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, RenderImage, SharedString, UniformListScrollHandle, Window, canvas, div, prelude::*, px,
};
use vv_core::edit::{NewClip, Placement};
use vv_core::{Command, Content, Param, ParamMap, Project, Rate, SequenceSettings, TrackKind, Value, registry};
use vv_engine::Session;

use super::rows::change;
use super::spot::Spot;
use crate::state::app;
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::ui::*;

const HIGH: f32 = 34.;
const WIDE: f32 = 280.;

pub struct Fonts {
    input: Entity<TextInput>,
    all: Rc<Vec<String>>,
    shown: Vec<usize>,
    at: usize,
    /// The font that was set when the list opened.
    was: String,
    /// Moving through the list changed the picture and nothing was chosen yet.
    trying: bool,
    spots: Rc<[Spot]>,
    pictures: HashMap<String, Option<Arc<RenderImage>>>,
    wanted: Vec<String>,
    busy: bool,
    scroll: UniformListScrollHandle,
}

pub fn open(place: Place, now: String, spots: Rc<[Spot]>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Fonts::new(now, spots, window, cx));
    popover("Choose a font", place, view, window, cx);
}

/// The built-in families first, then those of the system by name.
fn sorted(mut all: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    all.retain(|f| !f.starts_with('.') && seen.insert(f.clone()));
    let place = |f: &String| registry::FONTS.iter().position(|b| b == f).unwrap_or(usize::MAX);
    all.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| a.to_lowercase().cmp(&b.to_lowercase())));
    all
}

/// The name of a font, drawn with it.
fn picture(session: &Session, family: &str, ink: &str, scale: f32) -> Option<Arc<RenderImage>> {
    let settings = SequenceSettings { width: (WIDE as u32 - 60) * 2, height: HIGH as u32 * 2, rate: Rate::new(30, 1), ..Default::default() };
    let (w, _) = (settings.width as f64, 0);
    let mut p = Project::with_settings("Font", settings);
    let track = p.active().tracks_of(TrackKind::Video).next()?.id;
    let mut clip = NewClip::new(Content::Generator { kind: "title".into() }, 0);
    clip.duration = Some(1);
    let set = |k: &str, v: Value| (k.to_string(), Param::from(v));
    // Long names get smaller letters so that they stay whole.
    let size = (w / (family.chars().count().max(1) as f64 * 0.66)).min(38.);
    clip.params = ParamMap::from([
        set("text", family.into()),
        set("font", family.into()),
        set("weight", 500.0.into()),
        set("size", size.into()),
        set("align", "left".into()),
        // A line as wide as the picture, so that every name begins at its left edge.
        set("wrap", (w - 4.).into()),
        set("color", ink.into()),
    ]);
    vv_core::ops::apply(&mut p, &Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).ok()?;
    let options = vv_engine::render::Options { scale: (scale / 2.).clamp(0.5, 1.), transparent: true, ..Default::default() };
    to_image(&session.render_project(&p, p.active_sequence, 0, options))
}

impl Fonts {
    fn new(was: String, spots: Rc<[Spot]>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Search fonts", cx));
        cx.subscribe_in(&input, window, |f, _, e: &InputEvent, _, cx| {
            if *e == InputEvent::Changed {
                f.filter(cx);
                f.at = 0;
                f.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            }
        })
        .detach();
        let all: Vec<String> = registry::FONTS.iter().map(|f| f.to_string()).collect();
        cx.on_release(|f, cx| {
            if f.trying {
                change("Change the font", &f.spots, |_| Value::from(""), Phase::Cancel, cx);
            }
            for p in f.pictures.drain().filter_map(|p| p.1) {
                drop_picture(p, cx);
            }
        })
        .detach();
        // The system's fonts are looked up once, on another thread.
        cx.spawn_in(window, async move |this, cx| {
            let list = cx.background_executor().spawn(async { sorted(vv_engine::render::text::families()) }).await;
            this.update(cx, |f: &mut Fonts, cx| {
                f.all = Rc::new(list);
                f.filter(cx);
                f.at = f.shown.iter().position(|i| f.all[*i] == f.was).unwrap_or(0);
                f.scroll.scroll_to_item(f.at, gpui::ScrollStrategy::Center);
            })
            .ok();
        })
        .detach();
        let shown = (0..all.len()).collect();
        let at = all.iter().position(|f| *f == was).unwrap_or(0);
        Self {
            input,
            all: Rc::new(all),
            shown,
            at,
            was,
            trying: false,
            spots,
            pictures: HashMap::new(),
            wanted: vec![],
            busy: false,
            scroll: UniformListScrollHandle::new(),
        }
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let words = self.input.read(cx).text().to_lowercase();
        self.shown = (0..self.all.len()).filter(|i| words.split_whitespace().all(|w| self.all[*i].to_lowercase().contains(w))).collect();
        cx.notify();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.shown.is_empty() {
            return;
        }
        self.at = (self.at as isize + by).rem_euclid(self.shown.len() as isize) as usize;
        self.scroll.scroll_to_item(self.at, gpui::ScrollStrategy::Center);
        self.show(Phase::Live, cx);
        cx.notify();
    }

    /// Shows the font under the pointer on the picture, or keeps it.
    fn show(&mut self, phase: Phase, cx: &mut Context<Self>) {
        let Some(name) = self.shown.get(self.at).map(|i| self.all[*i].clone()) else { return };
        self.trying = phase == Phase::Live;
        let spots = self.spots.clone();
        cx.defer(move |cx| change("Change the font", &spots, |_| Value::from(name.as_str()), phase, cx));
    }

    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Phase::Done, cx);
        window.defer(cx, |window, cx| _ = close_top(window, cx));
    }

    fn draw_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(name) = self.wanted.pop() else { return };
        self.busy = true;
        let session = app(cx).read(cx).session.clone();
        let text = Theme::get(cx).text;
        let rgb = text.to_rgb();
        let ink = to_hex([rgb.r, rgb.g, rgb.b, 1.]);
        let scale = window.scale_factor();
        cx.spawn_in(window, async move |this, cx| {
            let (image, name) = cx.background_executor().spawn(async move { (picture(&session, &name, &ink, scale), name) }).await;
            this.update_in(cx, |f: &mut Fonts, window, cx| {
                f.busy = false;
                f.pictures.insert(name, image);
                f.draw_next(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Focusable for Fonts {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Fonts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let n = self.shown.len();
        // What is on screen is drawn first. Names that scrolled past are not worth the work.
        let first = {
            let offset = -f32::from(self.scroll.0.borrow().base_handle.offset().y);
            (offset / HIGH).floor().max(0.) as usize
        };
        self.wanted = (first..(first + 12).min(n)).rev().map(|i| self.all[self.shown[i]].clone()).filter(|f| !self.pictures.contains_key(f)).collect();
        self.draw_next(window, cx);
        let me = cx.entity();
        let built_in = registry::FONTS.len();
        let list = virtual_list("fonts", n, &self.scroll, {
            let (shown, all, at, was) = (Rc::new(self.shown.clone()), self.all.clone(), self.at, self.was.clone());
            let pictures: Rc<HashMap<String, Option<Arc<RenderImage>>>> = Rc::new(self.pictures.clone());
            move |row, _, _| {
                let name = all[shown[row]].clone();
                let (over, pick) = (me.clone(), me.clone());
                let image = pictures.get(&name).cloned().flatten();
                h().id(nth("font", row as u64))
                    .h(px(HIGH))
                    .w_full()
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(R_CLIP)
                    .when(row == at, |d| d.bg(t.hover))
                    .on_mouse_move(move |_, _, cx| {
                        over.update(cx, |f, cx| {
                            if f.at != row {
                                f.at = row;
                                f.show(Phase::Live, cx);
                                cx.notify();
                            }
                        })
                    })
                    .on_click(move |_, window, cx| pick.update(cx, |f, cx| f.take(window, cx)))
                    .child(div().flex_1().min_w_0().h_full().child(match image {
                        Some(image) => {
                            canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&image, b, false, px(0.), window)).size_full().into_any_element()
                        }
                        None => h().size_full().text_color(t.dim).child(SharedString::from(name.clone())).into_any_element(),
                    }))
                    .when(shown[row] < built_in, |d| d.child(z.label.on(div()).flex_none().text_color(t.dim).child("Built in")))
                    .when(name == was, |d| d.child(icon("check", 14., t.text)))
            }
        });
        panel_box(cx)
            .key_context("Picker")
            .occlude()
            .w(px(WIDE))
            .p(px(4.))
            .gap(px(4.))
            .on_action(cx.listener(|f, _: &PickUp, _, cx| f.step(-1, cx)))
            .on_action(cx.listener(|f, _: &PickDown, _, cx| f.step(1, cx)))
            .on_action(cx.listener(|f, _: &PickEnter, window, cx| f.take(window, cx)))
            .child(search_field(&self.input))
            .child(if n == 0 {
                div().p(px(10.)).child(hint("No font has this name.", cx)).into_any_element()
            } else {
                div().h(px(HIGH * n.min(10) as f32)).child(list).into_any_element()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_fonts_come_first_and_once() {
        let list = sorted(["Zilla", "Geist", ".Hidden", "arial", "Syne", "Geist"].map(String::from).to_vec());
        assert_eq!(list, ["Geist", "Syne", "arial", "Zilla"]);
    }
}
