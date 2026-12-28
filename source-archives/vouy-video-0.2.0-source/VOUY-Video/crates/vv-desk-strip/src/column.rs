//! The right column of the whole film: the picture with its time row, and what is in the chosen scene.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Context, IntoElement, Render, SharedString, UniformListScrollHandle, Window, canvas, div, prelude::*, px};
use vv_core::Id;
use vv_core::model::{Project, Scene};

use crate::acts;
use crate::cells::{chosen, film_end};
use crate::names::length_name;
use crate::paint::{Film, Source, go_on, tile};
use crate::pictures::Thumbs;
use crate::registry::{self, film_column};
use crate::source::{Facts, Shot, facts, names};
use crate::state::{AppEvent, app, transport};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::typing::{self, What, typing};
use crate::ui::{button, fact_type, field, h, list_row, named_command_button, property_row, v, virtual_list};
use crate::ui::{Scroller, choice, segmented};
use crate::{layout, papers, stills};

/// The picture takes at most this part of the height.
const PICTURE: f32 = 0.42;
/// From this width on there is room for two large buttons side by side.
const WIDE: f32 = 360.;

/// What the column was worked out for: the project, the scene, and the first and last frame.
type For = (Arc<Project>, Option<Id>, i64, i64);

pub struct Column {
    shown: Option<For>,
    facts: Rc<Facts>,
    thumbs: Thumbs,
    list: UniformListScrollHandle,
    /// What another region puts under the picture, made once.
    other: Option<AnyView>,
    frame: i64,
    /// The scroll place of the card, the card it belongs to, and which of its fields was brought into sight.
    pub(crate) card: Scroller,
    card_of: Option<Id>,
    pub(crate) last: papers::Last,
    /// The scene as it is in the film, in place of its card.
    in_film: bool,
}

/// Esc on a control of the column: the arrows choose scenes again.
#[derive(Clone, Copy, PartialEq, Debug, gpui::Action)]
#[action(namespace = whole_film, no_json)]
struct ToMap;

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.bind_keys(crate::ui::try_bind("escape", ToMap, Some("FilmColumn"), cx));
    cx.new(Column::new).into()
}

/// The height of the picture in the column.
fn picture_height(width: f32, shape: f32, room: f32) -> f32 {
    (width / shape.max(0.1)).min(room * PICTURE).round()
}

/// "Wing, scene 4 of 7. Starts at 12:28." and without a chapter "Scene 4 of 7. Starts at 12:28."
fn place(chapter: Option<&str>, at: usize, of: usize, start: f64) -> String {
    let scene = format!("scene {at} of {of}. Starts at {}.", length_name(start));
    match chapter.filter(|c| !c.is_empty()) {
        Some(c) => format!("{c}, {scene}"),
        None => format!("S{}", &scene[1..]),
    }
}

/// Which of its chapter a scene is, and how many there are. A scene without a chapter counts among all.
fn among(scenes: &[Scene], i: usize) -> (usize, usize) {
    let chapter = scenes[i].chapter;
    if chapter.is_none() {
        return (i + 1, scenes.len());
    }
    let same = |x: &&Scene| x.chapter == chapter;
    (scenes[..=i].iter().filter(same).count(), scenes.iter().filter(same).count())
}

impl Column {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |c, a, cx| {
            let a = a.read(cx);
            if a.frame.whole_film {
                let same = c.shown.as_ref().is_some_and(|s| Arc::ptr_eq(&s.0, &a.project));
                if !same || film_column(cx).is_some() {
                    cx.notify();
                }
            }
        })
        .detach();
        cx.observe(&transport(cx), |c, t, cx| {
            let frame = t.read(cx).frame;
            let inside = c.shown.as_ref().is_some_and(|s| (s.2..s.3).contains(&frame) && (s.2..s.3).contains(&c.frame));
            c.frame = frame;
            if !inside && app(cx).read(cx).frame.whole_film {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&app(cx), |c, a, e, cx| match e {
            AppEvent::Media(_) if a.read(cx).frame.whole_film => cx.notify(),
            AppEvent::Opened => {
                let there = a.read(cx).project.media.iter().map(|m| m.id).collect();
                c.thumbs.keep(&there, cx);
                (c.shown, c.other) = (None, None);
            }
            _ => {}
        })
        .detach();
        let drawn = stills::stills(cx);
        cx.observe(&drawn, |_, _, cx| cx.notify()).detach();
        let typed = typing(cx);
        cx.observe(&typed, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        cx.observe_global::<papers::Picked>(|_, cx| cx.notify()).detach();
        Self { shown: None, facts: Rc::default(), thumbs: Thumbs::new(90), list: UniformListScrollHandle::new(), other: None, frame: 0, card: Scroller::new(), card_of: None, last: Default::default(), in_film: false }
    }

    /// The clip rows: a click puts the playhead there, a double click opens the timeline at it.
    fn clips(&self, cx: &mut Context<Self>) -> AnyElement {
        let facts = self.facts.clone();
        let me = cx.entity();
        let rate = app(cx).read(cx).sequence().settings.rate;
        virtual_list("scene-clips", facts.clips.len(), &self.list, move |i, _, _| {
            let shot = facts.clips[i].clone();
            let (start, clip) = (shot.start, shot.clip);
            list_row(("scene-clip", clip as usize), shot.name.clone())
                .fact(length_name(rate.seconds(shot.frames)))
                .picture(small(&me, shot))
                .on_click(move |_, _, cx| acts::seek(start, cx))
                .on_open(move |_, cx| {
                    acts::show_film(false, cx);
                    app(cx).update(cx, |s, cx| s.set_clips(vec![clip], cx));
                    acts::seek(start, cx);
                    crate::asks::timeline::reveal_playhead(cx);
                })
        })
    }

    fn scene(&mut self, x: &Scene, i: usize, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let q = app(cx).read(cx).sequence().clone();
        let rate = q.settings.rate;
        let (at, of) = among(&q.scenes, i);
        let chapter = x.chapter.and_then(|c| q.chapter(c)).map(|c| c.name.clone());
        let head = h()
            .w_full()
            .gap(px(8.))
            .child(div().text_color(t.dim).child((i + 1).to_string()))
            .child(s.title.on(div()).flex_1().min_w_0().truncate().child(x.name.clone()))
            .child(s.body.number().on(div()).text_color(t.dim).child(length_name(rate.seconds(x.duration))));
        let id = x.id;
        let note: AnyElement = match typing(cx).read(cx).field(What::Note(id)) {
            Some(input) => field(&input).side().into_any_element(),
            None => {
                let open = move |window: &mut Window, cx: &mut App| {
                    let back = crate::whole_film::focus(cx).unwrap_or_else(|| cx.focus_handle());
                    typing::start(What::Note(id), back, window, cx)
                };
                if x.note.is_empty() {
                    h().child(button("scene-note", "Add a note").ghost().on_click(move |_, window, cx| open(window, cx))).ml(px(-12.)).into_any_element()
                } else {
                    let words = div().id("scene-note").w_full().text_color(t.dim).line_clamp(6).child(x.note.clone());
                    words.on_click(move |_, window, cx| open(window, cx)).into_any_element()
                }
            }
        };
        let a = app(cx).read(cx);
        let card = papers::of(&a.project).and_then(|p| p.of_scene(id)).cloned();
        let can_add = card.is_none() && !papers::elsewhere(&a.project);
        let info = v()
            .flex_none()
            .w_full()
            .pt(if card.is_some() { px(12.) } else { s.gap_side })
            .child(head)
            .child(div().w_full().pt(px(2.)).truncate().text_color(t.faint).child(place(chapter.as_deref(), at, of, rate.seconds(x.start))))
            .child(h().flex_wrap().w_full().pt(px(12.)).gap_x(px(16.)).child(if x.note.is_empty() { note } else { div().w_full().child(note).into_any_element() }).when(can_add, |d| d.child(Self::add_card(id))));
        let open = button("scene-open", "Open scene").primary().on_click(move |_, w, cx| acts::open(id, w, cx));
        let hand = button("scene-hand", acts::hand_label(cx)).tip("Choose how much of the film it gets").on_click(move |_, w, cx| acts::hand(id, w, cx));
        // Both side by side, or one under the other when the name of the AI is long.
        let two = if f32::from(s.w_column) >= WIDE { [open.key("Enter").large(), hand.large()] } else { [open, hand] };
        let acts = h().flex_none().flex_wrap().w_full().gap(px(8.)).pt(px(16.)).pb(s.margin).children(two);
        let Some(card) = card else {
            return vec![info.into_any_element(), self.rows(cx), self.clips_box(cx), acts.into_any_element()];
        };
        let me = cx.weak_entity();
        let faces = segmented("scene-face", vec![choice("Card"), choice("In the film")], self.in_film as usize, move |i, _, cx| {
            _ = me.update(cx, |c, cx| {
                c.in_film = i == 1;
                cx.notify();
            })
        });
        let mut all = vec![info.into_any_element(), h().flex_none().pt(px(12.)).child(faces).into_any_element()];
        if self.in_film {
            all.extend([self.rows(cx), self.clips_box(cx)]);
        } else {
            all.push(self.card(&card, window, cx));
        }
        all.push(acts.into_any_element());
        all
    }

    fn rows(&self, cx: &App) -> AnyElement {
        let t = *Theme::get(cx);
        let rate = app(cx).read(cx).sequence().settings.rate;
        let f = &self.facts;
        let voice = match f.voice {
            (0, _) => "None".to_string(),
            (1, frames) => format!("1 line, {}", length_name(rate.seconds(frames))),
            (n, frames) => format!("{n} lines, {}", length_name(rate.seconds(frames))),
        };
        let count = |n: usize| if n == 0 { "None".to_string() } else { n.to_string() };
        let row = |id: &'static str, label: &'static str, text: String| {
            let s = Sizes::get(cx);
            let ty = fact_type(&text, s.body);
            property_row(id, label).value(ty.on(div()).min_w_0().truncate().child(SharedString::from(text)))
        };
        let line = || div().w_full().h(px(1.)).my(px(12.)).bg(t.line);
        v().flex_none()
            .w_full()
            .child(line())
            .child(row("scene-shots", "Clips", count(f.clips.len())))
            .child(row("scene-voice", "Voice", voice))
            .child(row("scene-music", "Music", names(&f.music)))
            .child(row("scene-look", "Look", names(&f.look)))
            .child(row("scene-notes", "Notes", count(f.notes)))
            .child(line())
            .into_any_element()
    }

    /// The rows have a margin of their own, so the box is wider by it on both sides. It is as high as its rows, or as
    /// high as there is room.
    fn clips_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let all = Sizes::get(cx).h_list * self.facts.clips.len() as f32;
        div().flex_initial().h(all).min_h(px(40.)).mx(px(-8.)).child(self.clips(cx)).into_any_element()
    }
}

/// The small picture of a clip in the list.
fn small(me: &gpui::Entity<Column>, shot: Shot) -> impl IntoElement + use<> {
    let me = me.clone();
    let picture = canvas(
        |_, _, _| {},
        move |b, _, window, cx| {
            let a = app(cx).read(cx);
            let film = Film { session: a.session.clone(), project: a.project.clone(), sequence: a.sequence().clone() };
            let source = shot.sight.map_or_else(|| Source::of(&film, shot.start, shot.start + shot.frames), Source::File);
            me.update(cx, |c, cx| {
                c.thumbs.begin();
                tile(&source, b, R_CLIP, &film, &mut c.thumbs, window, cx);
                c.thumbs.end(cx);
            });
            if me.read(cx).thumbs.waiting {
                go_on(&me, window);
            }
        },
    );
    picture.size_full()
}

impl Render for Column {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let a = app(cx).read(cx);
        let (project, q, shape) = (a.project.clone(), a.sequence().clone(), a.shape());
        let r = layout::now(cx).between();
        let wide = f32::from(s.w_column);
        let high = picture_height(wide, shape, r.h);
        let monitor = div().relative().flex_none().w_full().h(px(high) + s.h_transport).children(registry::view("monitor", window, cx));

        let other = film_column(cx).filter(|c| (c.when)(cx));
        if let Some(c) = &other
            && self.other.is_none()
        {
            self.other = Some((c.make)(window, cx));
        }
        let shown = papers::shown(cx);
        if self.card_of != shown {
            self.card_of = shown;
            self.card.handle.set_offset(gpui::point(px(0.), px(0.)));
            self.last.set(0);
        }
        let planned = papers::picked(cx).and_then(|id| {
            let all = papers::planned(&project);
            all.iter().position(|c| c.id == id).map(|i| (all[i].clone(), q.scenes.len() + 1 + i))
        });
        let line = other.is_none().then(|| self.treatment_line(cx));
        let below: Vec<AnyElement> = if let Some(view) = self.other.clone().filter(|_| other.is_some()) {
            vec![div().flex_1().min_h_0().child(view).into_any_element()]
        } else if let Some((card, number)) = planned {
            self.shown = None;
            self.planned(&card, number, window, cx)
        } else {
            let i = chosen(&q, transport(cx).read(cx).frame);
            let scene = i.map(|i| q.scenes[i].clone());
            let (from, to) = scene.as_ref().map_or((0, film_end(&q)), |x| (x.start, x.end()));
            let id = scene.as_ref().map(|x| x.id);
            if self.shown.as_ref().is_none_or(|s| !Arc::ptr_eq(&s.0, &project) || s.1 != id) {
                if self.shown.as_ref().is_none_or(|s| s.1 != id) {
                    self.list.scroll_to_item(0, gpui::ScrollStrategy::Top);
                }
                self.facts = Rc::new(facts(&project, &q, from, to));
                self.shown = Some((project, id, from, to));
            }
            match scene {
                Some(x) => self.scene(&x, i.unwrap_or(0), window, cx),
                None => {
                    let text = v()
                        .flex_none()
                        .w_full()
                        .pt(s.gap_side)
                        .gap(px(8.))
                        .child(s.title.on(div()).child("This film has no scenes yet"))
                        .child(div().text_color(t.dim).child("With scenes you see the film as a whole, open a part of it and move it."))
                        .child(h().pt(px(8.)).child(named_command_button("scene.propose", cx).primary()));
                    vec![text.into_any_element(), self.rows(cx), self.clips_box(cx)]
                }
            }
        };
        let to_map = |_: &ToMap, window: &mut Window, cx: &mut App| {
            if let Some(f) = crate::whole_film::focus(cx) {
                window.focus(&f, cx);
            }
        };
        s.body.on(v()).key_context("FilmColumn").on_action(to_map).size_full().pt(s.pad_picture).child(monitor).children(line).children(below)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::tests::film;

    #[test]
    fn a_scene_is_counted_in_its_chapter() {
        let s = film(&[(Some(1), 0, 10), (Some(1), 10, 10), (Some(2), 20, 10), (None, 30, 10)]);
        assert_eq!((among(&s.scenes, 1), among(&s.scenes, 2), among(&s.scenes, 3)), ((2, 2), (1, 1), (4, 4)));
        assert_eq!(place(Some("Wing"), 4, 7, 748.), "Wing, scene 4 of 7. Starts at 12:28.");
        assert_eq!(place(None, 4, 7, 748.), "Scene 4 of 7. Starts at 12:28.");
    }

    #[test]
    fn a_tall_film_leaves_room_for_the_scene() {
        assert_eq!(picture_height(380., 16. / 9., 958.), 214.);
        assert_eq!(picture_height(380., 9. / 16., 958.), 402.);
        assert_eq!(picture_height(320., 9. / 16., 684.), 287.);
    }
}
