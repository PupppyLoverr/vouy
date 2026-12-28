//! The cameras side by side, all at the same moment. A click or a digit cuts to one.

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, App, Bounds, ClickEvent, Context, IntoElement, MouseButton, MouseDownEvent, Pixels, Render, RenderImage, Window, canvas, div, prelude::*, px};
use vv_core::model::{Project, Sequence};
use vv_core::{Command, Id};
use vv_engine::render::Options;

use crate::make::{kept, known, sure};
use crate::run::{Has, Run, grid, has};
use crate::state::{AppEvent, app, transport};
use crate::theme::{BW_SEL, R_CLIP, R_SEL, Sizes, Theme};
use crate::ui::{Item, Place, control_context, drop_picture, h, item, key_focus, nth, open_menu, outline, paint_picture, peak_dot, presses, tip, to_image, v};
use crate::{forms, make, tool};

pub struct Wall {
    pictures: Vec<Option<Arc<RenderImage>>>,
    /// Pictures that were exchanged, until the next frame is done.
    gone: VecDeque<Arc<RenderImage>>,
    /// What the pictures show or will show: the film, the part, the frame and the width.
    of: Option<Asked>,
    busy: bool,
    /// The film cut to each camera, made anew when the film or the part changes.
    films: Option<((usize, Id), Vec<Arc<Project>>)>,
    size: Rc<std::cell::Cell<Bounds<Pixels>>>,
}

type Asked = (usize, Id, i64, u32);

/// A film with nothing but one part of the clip, seen by one camera.
fn alone(p: &Project, q: &Sequence, run: &Run, part: &vv_core::model::Clip, camera: usize) -> Project {
    let clip = Arc::new(run.as_camera(part, camera));
    let mut tracks: Vec<_> = q.tracks.iter().filter(|t| t.id == run.track).cloned().collect();
    for track in &mut tracks {
        let track = Arc::make_mut(track);
        (track.clips, track.transitions, track.muted) = (vec![clip.clone()], vec![], false);
    }
    let one = Sequence { tracks, ..Sequence::clone(q) };
    Project { sequences: vec![Arc::new(one)], ..p.clone() }
}

impl Wall {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        cx.observe(&transport(cx), |_, _, cx| cx.notify()).detach();
        Self { pictures: vec![], gone: VecDeque::new(), of: None, busy: false, films: None, size: Default::default() }
    }

    /// Draws all cameras at a frame on another thread, one after the other. Frames that pass meanwhile are left out.
    fn ask(&mut self, run: &Run, frame: i64, wide: f32, window: &mut Window, cx: &mut Context<Self>) {
        let (part, frame) = run.near(frame);
        let state = app(cx).read(cx);
        let film = Arc::as_ptr(&state.project) as usize;
        let asked = (film, part.id, frame, wide as u32);
        if self.busy || self.of == Some(asked) {
            return;
        }
        let q = state.sequence();
        if self.films.as_ref().is_none_or(|f| f.0 != (film, part.id)) {
            let all = (0..run.cameras.angles.len()).map(|i| Arc::new(alone(&state.project, q, run, part, i))).collect();
            self.films = Some(((film, part.id), all));
        }
        let Some((_, films)) = &self.films else { return };
        let rate = q.settings.rate;
        let there = |i: usize| has(&state.project, rate, part, &run.cameras.angles[i], frame) == Has::Picture;
        let films: Vec<_> = films.iter().enumerate().map(|(i, f)| there(i).then(|| f.clone())).collect();
        let (session, sequence) = (state.session.clone(), q.id);
        let scale = (wide * window.scale_factor() / q.settings.width.max(1) as f32).clamp(0.02, 1.);
        (self.of, self.busy) = (Some(asked), true);
        self.pictures.resize(films.len(), None);
        cx.spawn_in(window, async move |me, cx| {
            for (i, film) in films.into_iter().enumerate() {
                let session = session.clone();
                let options = Options { scale, draft: true, transparent: false, sdr_preview: true };
                let work = async move { film.and_then(|f| to_image(&session.render_project(&f, sequence, frame, options))) };
                let image = cx.background_executor().spawn(work).await;
                let went_on = me.update(cx, |w, cx| {
                    if let Some(slot) = w.pictures.get_mut(i) {
                        w.gone.extend(std::mem::replace(slot, image));
                    }
                    cx.notify();
                });
                if went_on.is_err() {
                    return;
                }
            }
            me.update(cx, |w, cx| {
                w.busy = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn card(&self, run: &Run, camera: usize, wide: f32, tall: f32, live: bool, state: Has, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let a = &run.cameras.angles[camera];
        let id = nth("camera", camera as u64);
        let (focus, by_key) = key_focus(&id, window, cx);
        let image = self.pictures.get(camera).cloned().flatten();
        let match_ = known(run.cameras.id, cx).and_then(|k| k.iter().find(|s| s.media == a.media)).map(sure).or_else(|| a.sure.map(kept));
        let empty = match state {
            Has::Picture => None,
            Has::NotYet => Some("Not running yet"),
            Has::Over => Some("Not running any more"),
            Has::Sound => Some("Sound only"),
        };
        let digit = if camera < 9 { format!("Cut to this camera, {}. Alt changes the part you see", camera + 1) } else { "Cut to this camera. Alt changes the part you see".into() };
        let number = s.body.number().on(h()).absolute().top(px(8.)).left(px(8.)).h(s.h_note).min_w(s.h_note).px(px(6.)).justify_center().rounded(R_CLIP).bg(t.scrim).text_color(t.on_scrim);
        let picture = div()
            .relative()
            .w(px(wide))
            .h(px(tall))
            .rounded(R_CLIP)
            .overflow_hidden()
            .bg(t.black)
            .children(image.filter(|_| state == Has::Picture).map(|image| canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&image, b, false, R_CLIP, window)).absolute().size_full()))
            .children(empty.map(|e| h().absolute().size_full().justify_center().child(s.label.on(div()).text_color(t.on_scrim).child(e))))
            .child(number.child((camera + 1).to_string()));
        let fact = match (live, &match_) {
            (_, Some((text, true))) => Some((text.clone(), true)),
            (true, _) => Some(("In the film now".to_string(), false)),
            (_, Some((text, false))) => Some((text.clone(), false)),
            _ => None,
        };
        let words = h()
            .w(px(wide))
            .h(px(if s.small { 20. } else { 26. }))
            .gap(px(8.))
            .child(s.body.on(div()).flex_1().min_w(px(24.)).truncate().text_color(if live { t.text } else { t.dim }).child(a.name.clone()))
            .children(fact.map(|(text, look)| {
                let whole = tip(text.clone(), None);
                h().id("match").flex_shrink(1.).min_w_0().gap(px(6.)).when(look, |d| d.child(peak_dot(cx))).tooltip(whole).child(s.label.on(div()).truncate().text_color(if look { t.text } else { t.faint }).child(text))
            }));
        let on_click = move |e: &ClickEvent, _: &mut Window, cx: &mut App| {
            if presses(e) {
                tool::cut_to(camera, e.modifiers().alt, cx);
            }
        };
        let (run, me) = (run.clone(), a.media);
        v().id(id)
            .key_context(control_context())
            .track_focus(&focus)
            .tooltip(tip(digit, None))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                // The menu takes the keyboard, and the tool under it does not take it back.
                window.prevent_default();
                menu(&run, camera, me, e.position, window, cx)
            })
            .on_click(on_click)
            .child(
                div()
                    .relative()
                    .child(picture)
                    .when(live, |d| d.child(div().absolute().top(-BW_SEL).left(-BW_SEL).right(-BW_SEL).bottom(-BW_SEL).rounded(R_SEL).border(BW_SEL).border_color(t.hand)))
                    .when(by_key, |d| d.child(outline(R_CLIP, window, cx))),
            )
            .child(words)
            .into_any_element()
    }
}

/// What a right click on a camera offers.
fn menu(run: &Run, camera: usize, media: Id, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut App) {
    let cameras = run.cameras.clone();
    let p = app(cx).read(cx).project.clone();
    let has_sound = p.media(media).is_some_and(|m| m.info.has_audio);
    let id = cameras.id;
    let mut items: Vec<Item> = vec![
        item("Cut to this camera", move |_, cx| tool::cut_to(camera, false, cx)).into(),
        item("Change the part you see to it", move |_, cx| tool::cut_to(camera, true, cx)).into(),
        Item::Line,
        item("Take the sound from it", move |_, cx| {
            app(cx).update(cx, |s, cx| _ = s.edit_all("Change where the sound comes from", vec![Command::UpdateMulticam { id, angles: None, audio_angle: Some(Some(camera)) }], cx))
        })
        .checked(cameras.audio_angle == Some(camera))
        .off((!has_sound).then(|| "This camera has no sound".into()))
        .into(),
    ];
    let name = cameras.angles[camera].name.clone();
    items.push(
        item("Rename", move |window, cx| {
            let cameras = cameras.clone();
            forms::ask("Rename the camera", "Name", &name, "Rename", window, cx, move |name, _, cx| {
                let mut angles = app(cx).read(cx).project.multicam(cameras.id).map_or_else(Vec::new, |m| m.angles.clone());
                if let Some(a) = angles.get_mut(camera) {
                    a.name = name;
                    app(cx).update(cx, |s, cx| _ = s.edit_all("Rename the camera", vec![Command::UpdateMulticam { id, angles: Some(angles), audio_angle: None }], cx));
                }
            });
        })
        .into(),
    );
    items.push(
        item("Show in the footage", move |_, cx| {
            app(cx).update(cx, |s, cx| {
                s.select_media(vec![media], cx);
                cx.emit(AppEvent::RevealMedia(vec![media]));
            })
        })
        .into(),
    );
    items.push(Item::Line);
    items.push(crate::ui::command_item("cameras.step", cx));
    open_menu(Place::At(at), items, window, cx);
}

impl Render for Wall {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = *Sizes::get(cx);
        while self.gone.len() > run_length(&self.pictures) {
            if let Some(old) = self.gone.pop_front() {
                drop_picture(old, cx);
            }
        }
        let state = app(cx).read(cx);
        let (set, frame) = (state.sequence().settings.clone(), state.playhead());
        let Some(run) = make::here(cx) else { return div() };
        let ratio = set.width.max(1) as f32 / set.height.max(1) as f32;
        let (gap, under) = (px(12.), px(if s.small { 20. } else { 26. }));
        let room = self.size.get().size;
        let size = self.size.clone();
        let me = cx.entity().downgrade();
        let measure = canvas(
            move |b, _, cx| {
                if size.get().size != b.size {
                    size.set(b);
                    me.update(cx, |_, cx| cx.notify()).ok();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let root = div().relative().size_full().child(measure);
        if room.width <= px(0.) {
            return root;
        }
        let count = run.cameras.angles.len();
        let (columns, wide) = grid(count, (room.width.into(), room.height.into()), ratio, gap.into(), under.into());
        let tall = (wide / ratio).round();
        self.ask(&run, frame, wide, window, cx);
        let live = run.part_at(frame).map(|i| run.camera_of(i));
        let (part, at) = run.near(frame);
        let project = app(cx).read(cx).project.clone();
        let states: Vec<Has> = run.cameras.angles.iter().map(|a| has(&project, set.rate, part, a, at)).collect();
        let cards: Vec<AnyElement> = (0..count).map(|i| self.card(&run, i, wide, tall, live == Some(i), states[i], window, cx)).collect();
        let mut rows = v().gap(gap);
        let mut cards = cards.into_iter();
        for _ in 0..count.div_ceil(columns) {
            rows = rows.child(h().gap(gap).items_start().children(cards.by_ref().take(columns)));
        }
        root.child(rows)
    }
}

/// The pictures of one round may still be in the frame that is being drawn.
fn run_length(pictures: &[Option<Arc<RenderImage>>]) -> usize {
    pictures.len() * 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::tests::film;

    #[test]
    fn each_camera_is_drawn_from_a_film_of_its_own() {
        let (p, id) = film();
        let run = Run::find(&p, p.active(), 100, &[]).unwrap();
        let one = alone(&p, p.active(), &run, &run.parts[0], 2);
        let clips: Vec<_> = one.active().clips().map(|(_, c)| (c.start, c.content.clone())).collect();
        assert_eq!(clips, [(100, vv_core::model::Content::Multicam { multicam: id, angle: 2 })]);
        assert_eq!(p.active().clips().count(), 2, "the film itself is as it was");
    }
}
