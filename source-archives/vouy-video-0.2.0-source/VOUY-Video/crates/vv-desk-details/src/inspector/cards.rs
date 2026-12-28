//! The ready arrangements of [`crate::arrange`] as small cards that show the person's own film.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Bounds, Context, FocusHandle, Focusable, Pixels, Render, RenderImage, Window, canvas, div, fill, point, prelude::*, px, size};
use vv_core::Id;
use vv_core::model::Content;

use super::rows::{Line, OUT, chooser, line, run_all};
use super::{Body, clip_of};
use crate::arrange::{self, Arrangement, Part, Shape};
use crate::pictures::{Thumbs, round_time};
use crate::state::{AppState, app};
use crate::stills::{Scene, View, stills};
use crate::theme::{Sizes, Theme};
use crate::ui::*;

/// Room between two cards.
const BETWEEN: f32 = 8.;
/// Between two parts of the picture on a card, so that they can be told apart.
const SEAM: f32 = 1.;

/// Arranges the pictures as one step.
pub fn use_it(clips: &[Id], a: &Arrangement, cx: &mut App) {
    let list = arrange::commands(&app(cx).read(cx).project, clips, a);
    run_all(&format!("Arrange: {}", a.name.to_lowercase()), list, cx);
}

/// The picture of each clip at the playhead, or the nearest one it has.
fn pictures(clips: &[Id], thumbs: &mut Thumbs, cx: &mut App) -> Vec<Option<Arc<RenderImage>>> {
    let s = app(cx).read(cx);
    let (p, session, at) = (s.project.clone(), s.session.clone(), s.playhead());
    let rate = p.active().settings.rate;
    clips
        .iter()
        .map(|id| {
            let c = clip_of(&p, *id)?;
            let frame = (at - c.start).clamp(0, (c.duration - 1).max(0));
            let time = c.time_map(rate).at(frame as f64);
            match &c.content {
                Content::Media { media } => thumbs.get(&session, *media, round_time(time, 1.)),
                Content::Multicam { multicam, angle } => {
                    let a = p.multicam(*multicam)?.angles.get(*angle)?;
                    thumbs.get(&session, a.media, round_time(time + a.offset, 1.))
                }
                Content::Sequence { sequence } => {
                    let (sequence, time) = (*sequence, round_time(time, 1.));
                    let q = p.sequence(sequence)?;
                    let (frame, scale) = (q.settings.rate.frames(time), 180. / q.settings.height.max(1) as f32);
                    let project = p.clone();
                    let key = format!("arrange {sequence} {frame} {:p}", Arc::as_ptr(q));
                    stills(cx).update(cx, |s, cx| s.get(&key, move |_| Some(Scene { project: (*project).clone(), sequence, frame, scale: scale.min(1.), view: View::Whole }), cx))
                }
                _ => None,
            }
        })
        .collect()
}

/// The film with its pictures in these places.
fn small_film(images: Vec<Option<Arc<RenderImage>>>, parts: Vec<Part>, cx: &App) -> impl IntoElement {
    let t = *Theme::get(cx);
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            window.paint_quad(fill(b, t.black));
            for (i, part) in parts.iter().enumerate() {
                let at = Bounds::new(point(b.left() + b.size.width * part.x as f32, b.top() + b.size.height * part.y as f32), size(b.size.width * part.w as f32, b.size.height * part.h as f32));
                // The one that lies on top has a line of the ground round it, those beside each other a seam between them.
                let over = parts[..i].iter().any(|p| p.overlaps(part));
                let room = if over { at } else { inside(at, b) };
                if over {
                    window.paint_quad(fill(Bounds::new(at.origin - point(px(SEAM), px(SEAM)), at.size + size(px(SEAM * 2.), px(SEAM * 2.))), t.black));
                }
                match images.get(i).cloned().flatten() {
                    Some(image) => paint_picture(&image, room, true, px(0.), window),
                    None => window.paint_quad(fill(room, t.kind.picture.bg)),
                }
            }
        },
    )
    .size_full()
}

/// A place without half a seam at each side that is not the edge of the film.
fn inside(at: Bounds<Pixels>, film: Bounds<Pixels>) -> Bounds<Pixels> {
    let half = px(SEAM / 2.);
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(0.5);
    let left = if near(at.left(), film.left()) { px(0.) } else { half };
    let top = if near(at.top(), film.top()) { px(0.) } else { half };
    let right = if near(at.right(), film.right()) { px(0.) } else { half };
    let bottom = if near(at.bottom(), film.bottom()) { px(0.) } else { half };
    Bounds::new(at.origin + point(left, top), size(at.size.width - left - right, at.size.height - top - bottom))
}

/// The cards in rows, with the height they take. `done` runs after a click.
fn cards(clips: &[Id], wide: f32, thumbs: &mut Thumbs, done: Rc<dyn Fn(&mut Window, &mut App)>, cx: &mut App) -> Option<(f32, gpui::Div)> {
    let p = app(cx).read(cx).project.clone();
    let film = &p.active().settings;
    let ratio = film.width as f32 / film.height.max(1) as f32;
    let list: Vec<_> = arrange::offered(clips.len(), Shape::of(film.width, film.height)).collect();
    if list.is_empty() {
        return None;
    }
    let images = pictures(clips, thumbs, cx);
    let now = arrange::now(&p, clips);
    let line = f32::from(Sizes::get(cx).h_name);
    // The names must be readable. A tall film has room for one more beside each other.
    let across = (((wide + BETWEEN) / (92. + BETWEEN)) as usize).max(2) + usize::from(ratio < 0.8 && wide > 280.);
    let each = (wide - BETWEEN * (across - 1) as f32) / across as f32;
    let mut rows = v().w_full().gap(px(BETWEEN));
    let count = list.len().div_ceil(across);
    let mut list = list.into_iter();
    for _ in 0..count {
        let mut row = h().items_start().gap(px(BETWEEN));
        for (a, parts) in list.by_ref().take(across) {
            let (ids, done) = (clips.to_vec(), done.clone());
            let one = card(a.id, small_film(images.clone(), parts.to_vec(), cx), a.name).ratio(ratio).chosen(now == Some(a.id)).on_click(move |_, window, cx| {
                use_it(&ids, a, cx);
                done(window, cx);
            });
            row = row.child(div().id(a.id).w(px(each)).flex_none().child(one).tooltip(tip(a.about, None)));
        }
        rows = rows.child(row);
    }
    let high = count as f32 * (each / ratio + 4. + line) + (count - 1) as f32 * BETWEEN;
    Some((high, rows))
}

/// The pictures that an arrangement is for: the selected ones when there are several, else those that lie over each other
/// at the playhead. From the lowest up.
pub fn ready(s: &AppState) -> Vec<Id> {
    let picked = arrange::pictures_of(&s.project, &s.selection.clips);
    if picked.len() > 1 { picked } else { arrange::pictures_at(&s.project, s.playhead()) }
}

impl Body {
    /// How many of the selected clips have a picture.
    pub fn picked_pictures(&self, cx: &App) -> usize {
        let s = app(cx).read(cx);
        arrange::pictures_of(&s.project, &s.selection.clips).len()
    }

    pub fn to_arrange(&self, cx: &App) -> Vec<Id> {
        ready(app(cx).read(cx))
    }

    pub fn arrange_cards(&mut self, clips: &[Id], wide: f32, cx: &mut Context<Self>) -> Option<Line> {
        let (high, el) = cards(clips, wide, &mut self.thumbs, Rc::new(|_, _| {}), cx)?;
        Some(Line::new(high, div().pr(px(OUT)).child(el)))
    }

    /// The arrangements as one row, for a side without room for the cards.
    pub fn arrange_row(&mut self, clips: Vec<Id>, cx: &mut Context<Self>) -> Option<Line> {
        let s = app(cx).read(cx);
        let film = &s.sequence().settings;
        arrange::offered(clips.len(), Shape::of(film.width, film.height)).next()?;
        let now = arrange::now(&s.project, &clips).and_then(arrange::by_id).map_or("Choose", |a| a.name);
        let pick = chooser("arrange", now, now == "Choose", move |place, window, cx| open(Place::BelowEnd(place), clips.clone(), window, cx), cx);
        Some(line("arrange", "Arrange", pick, cx))
    }
}

/// The cards in a place of their own. They stay open after a click, so that several can be tried; Esc closes them.
struct Cards {
    focus: FocusHandle,
    clips: Vec<Id>,
    thumbs: Thumbs,
}

pub fn open(place: Place, clips: Vec<Id>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let drawn = stills(cx);
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        cx.observe(&drawn, |_, _, cx| cx.notify()).detach();
        Cards { focus: cx.focus_handle(), clips, thumbs: Thumbs::new(180) }
    });
    let id = popover("Arrange the pictures", place, view.clone(), window, cx);
    // Another choice of clips has nothing to do with these cards.
    let picked = app(cx).read(cx).selection.clips.clone();
    view.update(cx, |_, cx| {
        cx.observe_in(&app(cx), window, move |_, a, window, cx| {
            if a.read(cx).selection.clips != picked {
                window.defer(cx, move |window, cx| crate::ui::close_layer(id, window, cx));
            }
        })
        .detach();
    });
}

impl Focusable for Cards {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Cards {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.thumbs.begin();
        let clips = self.clips.clone();
        let list = cards(&clips, 300., &mut self.thumbs, Rc::new(|_, _| {}), cx);
        self.thumbs.end(cx);
        panel_box(cx).track_focus(&self.focus).w(px(324.)).p(px(12.)).gap(px(8.)).child(heading("Arrange the pictures", cx)).children(list.map(|l| l.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_beside_each_other_have_a_seam_and_the_edge_of_the_film_has_none() {
        let film = Bounds::new(point(px(10.), px(10.)), size(px(100.), px(60.)));
        let left = Bounds::new(point(px(10.), px(10.)), size(px(50.), px(60.)));
        let right = Bounds::new(point(px(60.), px(10.)), size(px(50.), px(60.)));
        let (a, b) = (inside(left, film), inside(right, film));
        assert_eq!((a.left(), a.top(), a.bottom()), (px(10.), px(10.), px(70.)));
        assert_eq!(b.left() - a.right(), px(SEAM));
        assert_eq!(b.right(), px(110.));
    }
}
