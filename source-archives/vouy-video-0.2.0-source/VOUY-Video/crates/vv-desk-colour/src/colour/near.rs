//! The clips before and after the shown one as small pictures (6.3).

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, AppContext, Context, ElementId, Entity, IntoElement, MouseButton, Render, RenderImage, ScrollDelta, SharedString, Window, canvas, div, prelude::*, px};
use vv_core::model::{Clip, Content, Sequence, TrackKind, TrackRole};
use vv_core::{Id, Project};
use vv_engine::media;
use vv_engine::render::Options;

use super::{grade, matching};
use crate::pictures::Thumbs;
use crate::state::{AppEvent, AppState, Pick, app, transport};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::ui::{
    ARROWS, Arrow, Place, control_context, dragging, drop_picture, frame_line, h, item, key_focus, open_menu, outline, paint_picture, presses, tip,
    tip_delay, to_image, v,
};

/// Between two pictures.
const GAP: f32 = 8.;
/// How high the small pictures are read. The list of the footage reads the same ones.
const READ: usize = 180;
/// How many clips of one track are looked at for each picture that is wanted. A track of titles has none.
const LOOKED: usize = 64;

/// The place of a clip among all that count: where it starts, then its track.
type At = (i64, usize);

/// The height of the pictures, and the width they would like.
pub fn sizes(small: bool) -> (f32, f32) {
    if small { (44., 117.) } else { (66., 157.) }
}

/// How high the row is with its names.
pub fn high(small: bool, name: f32) -> f32 {
    sizes(small).0 + 4. + name
}

/// The frame a clip is shown and compared at.
pub fn middle(clip: &Clip) -> i64 {
    clip.start + clip.duration / 2
}

fn is_picture(p: &Project, s: &Sequence, track: usize, clip: &Clip) -> bool {
    p.clip_role(&s.tracks[track], clip) == TrackRole::Picture && !matches!(clip.content, Content::Camera | Content::Null | Content::Generator { .. })
}

/// The next `n` clips with a picture from a place on, or those before it, the nearest first. Only clips near the place
/// are looked at, so the length of the film does not matter.
fn walk(p: &Project, from: At, n: usize, after: bool) -> Vec<(At, Arc<Clip>)> {
    let s = p.active();
    let shown = s.visible_tracks().map(|t| t.id).collect::<Vec<_>>();
    let mut out: Vec<(At, Arc<Clip>)> = vec![];
    for (i, t) in s.tracks.iter().enumerate().filter(|(_, t)| t.kind == TrackKind::Video && shown.contains(&t.id)) {
        let split = t.clips.partition_point(|c| (c.start, i) < from);
        let of = |c: &Arc<Clip>| ((c.start, i), c.clone());
        let good = |c: &&Arc<Clip>| is_picture(p, s, i, c);
        if after {
            out.extend(t.clips[split..].iter().take(n + LOOKED).filter(good).take(n).map(of));
        } else {
            out.extend(t.clips[..split].iter().rev().take(n + LOOKED).filter(good).take(n).map(of));
        }
    }
    out.sort_by_key(|c| c.0);
    if !after {
        out.reverse();
    }
    out.truncate(n);
    out
}

/// Clips of a track stand in the order of their starts, so none has to be looked through.
fn place_of(s: &Sequence, clip: &Clip) -> Option<At> {
    s.tracks.iter().enumerate().find_map(|(i, t)| {
        let from = t.clips.partition_point(|c| c.start < clip.start);
        t.clips[from..].iter().take_while(|c| c.start == clip.start).any(|c| c.id == clip.id).then_some((clip.start, i))
    })
}

/// The shown clip and its place. For a look, which lies over many clips, it is the clip under the playhead.
fn here(s: &AppState) -> Option<(At, Arc<Clip>)> {
    let shown = grade::targets(s).into_iter().next()?;
    let clip = if matches!(shown.content, Content::Adjustment) { grade::under(s)? } else { shown };
    Some((place_of(s.sequence(), &clip)?, clip))
}

/// The clip that stands before or after the shown one.
pub fn beside(s: &AppState, after: bool) -> Option<Arc<Clip>> {
    let at = here(s)?.0;
    let from = if after { (at.0, at.1 + 1) } else { at };
    walk(&s.project, from, 1, after).pop().map(|c| c.1)
}

/// The film with the clip alone, to compare its colours without the titles and the look over it. Without a clip there it
/// stays as it is.
pub fn alone(p: &Project, clip: Option<&Clip>) -> Project {
    clip.and_then(|c| place_of(p.active(), c)).map_or_else(|| p.clone(), |at| only(p, at, false))
}

/// Moves the tool to a clip: it is selected, and the playhead goes to the frame its picture shows.
pub fn go(clip: &Clip, cx: &mut App) {
    let (id, to) = (clip.id, middle(clip));
    app(cx).update(cx, |s, cx| s.set_clips(vec![id], cx));
    transport(cx).update(cx, |t, cx| t.seek(to, cx));
    app(cx).update(cx, |_, cx| cx.emit(AppEvent::Reveal(to)));
}

/// Takes a clip of the row to those the colour is for, or out of them. The playhead stays, so the picture still shows the
/// clip that the controls are read from.
fn join(clip: Id, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        // Without a selection the tool works on the clip at the playhead. That one is meant too.
        let shown = grade::targets(s);
        if !shown.iter().any(|c| s.selection.has(c.id)) {
            s.set_clips(shown.iter().map(|c| c.id).collect(), cx);
        }
        s.pick_clip(clip, Pick::Toggle, true, cx);
    });
}

/// The pictures of one row. The first one stays where it is until the shown clip leaves the row, so nothing jumps.
fn fill(p: &Project, first: Option<At>, now: At, n: usize) -> Vec<(At, Arc<Clip>)> {
    let lead = (n / 3).max(1);
    let row = |from: At| {
        let mut list = walk(p, from, n, true);
        // Near the end of the film the row is filled from before.
        if list.len() < n {
            let mut more = walk(p, from, n - list.len(), false);
            more.reverse();
            more.append(&mut list);
            list = more;
        }
        list
    };
    if let Some(first) = first {
        let list = row(first);
        let (a, b) = (list.first().map(|c| c.0), list.last().map(|c| c.0));
        if a.is_some_and(|a| a <= now) && b.is_some_and(|b| now <= b) {
            return list;
        }
    }
    row(walk(p, now, lead, false).last().map_or(now, |c| c.0))
}

/// What a picture with its colour was made from: the clip and the looks above it. An edit makes a new clip.
#[derive(Clone)]
struct Made(Vec<Arc<Clip>>);

impl PartialEq for Made {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(&other.0).all(|(a, b)| Arc::ptr_eq(a, b))
    }
}

/// The clip and what colours it, or nothing when its file shows how it looks.
fn colours(p: &Project, at: At, clip: &Arc<Clip>) -> Option<Made> {
    let frame = middle(clip);
    let above = p.active().tracks.iter().skip(at.1 + 1).filter(|t| t.kind == TrackKind::Video && !t.hidden);
    let looks = above.filter_map(|t| t.clip_at(frame)).filter(|c| c.enabled && matches!(c.content, Content::Adjustment));
    let list: Vec<_> = std::iter::once(clip).chain(looks).cloned().collect();
    list.iter().any(|c| c.effects.iter().any(|e| e.enabled)).then_some(Made(list))
}

/// The film with nothing but this clip, and the looks above it if they are wanted.
fn only(p: &Project, at: At, looks: bool) -> Project {
    let mut p = p.clone();
    let active = p.active_sequence;
    if let Some(s) = p.sequences.iter_mut().find(|s| s.id == active) {
        for (i, t) in Arc::make_mut(s).tracks.iter_mut().enumerate() {
            let keep = i == at.1 || looks && i > at.1 && t.clips.first().is_some_and(|c| matches!(c.content, Content::Adjustment));
            if t.kind != TrackKind::Audio && !keep {
                Arc::make_mut(t).hidden = true;
            }
        }
    }
    p
}

struct Drawn {
    made: Made,
    image: Option<Arc<RenderImage>>,
}

pub struct Near {
    thumbs: Thumbs,
    drawn: HashMap<Id, Drawn>,
    busy: bool,
    first: Option<At>,
    list: Vec<(At, Arc<Clip>)>,
    /// What the row was made for.
    made: Option<(grade::Same<Project>, Id, usize)>,
    wide: f32,
    /// How far the wheel was turned and has not moved the row yet.
    turned: f32,
}

impl Near {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |n: &mut Self, s, cx| {
            // While a value is dragged only the big picture is drawn again.
            if !dragging(cx) && n.is_old(s.read(cx)) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&transport(cx), |n: &mut Self, _, cx| {
            if n.is_old(app(cx).read(cx)) {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&app(cx), |n: &mut Self, _, e: &AppEvent, cx| match e {
            AppEvent::Opened => {
                (n.first, n.made) = (None, None);
                cx.notify();
            }
            AppEvent::Media(_) => cx.notify(),
            _ => {}
        })
        .detach();
        Self { thumbs: Thumbs::new(READ), drawn: HashMap::new(), busy: false, first: None, list: vec![], made: None, wide: 0., turned: 0. }
    }

    pub fn set_width(&mut self, wide: f32, cx: &mut Context<Self>) {
        if (self.wide - wide).abs() > 0.5 {
            self.wide = wide;
            cx.notify();
        }
    }

    fn is_old(&self, s: &AppState) -> bool {
        let now = here(s).map(|c| c.1.id);
        self.made.as_ref().is_none_or(|m| Some(m.1) != now || !Arc::ptr_eq(&m.0.0, &s.project))
    }

    /// Moves the row by some pictures, as the wheel over it does.
    fn turn(&mut self, by: f32, cx: &mut Context<Self>) {
        self.turned += by;
        let n = self.turned as i64;
        self.turned -= n as f32;
        let (Some(first), true) = (self.list.first().map(|c| c.0), n != 0) else { return };
        let p = app(cx).read(cx).project.clone();
        let count = self.list.len();
        let next = if n < 0 { walk(&p, first, n.unsigned_abs() as usize, false).last().map(|c| c.0) } else { walk(&p, first, n as usize + 1, true).last().map(|c| c.0) };
        if let Some(next) = next {
            let mut list = walk(&p, next, count, true);
            if list.len() < count {
                let mut more = walk(&p, next, count - list.len(), false);
                more.reverse();
                more.append(&mut list);
                list = more;
            }
            (self.first, self.list) = (list.first().map(|c| c.0), list);
            cx.notify();
        }
    }

    /// Draws one clip with its colour, small and apart from the window. The next one follows when it is there.
    fn work(&mut self, cx: &mut Context<Self>) {
        if self.busy || dragging(cx) || transport(cx).read(cx).playing {
            return;
        }
        let state = app(cx);
        let s = state.read(cx);
        let next = self.list.iter().find_map(|(at, c)| {
            let made = colours(&s.project, *at, c)?;
            (self.drawn.get(&c.id).is_none_or(|d| d.made != made)).then(|| (*at, c.clone(), made))
        });
        let Some((at, clip, made)) = next else { return };
        let (session, project, sequence) = (s.session.clone(), s.project.clone(), s.project.active_sequence);
        let options = Options { scale: (READ as f32 * 16. / 9. / s.sequence().settings.width as f32).min(1.), draft: true, transparent: false, sdr_preview: true };
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let frame = middle(&clip);
            let image = cx.background_executor().spawn(async move { to_image(&session.render_project(&only(&project, at, true), sequence, frame, options)) }).await;
            this.update(cx, |n, cx| {
                n.busy = false;
                if let Some(old) = n.drawn.insert(clip.id, Drawn { made, image }).and_then(|d| d.image) {
                    drop_picture(old, cx);
                }
                // Those that left the row long ago make room.
                if n.drawn.len() > 80 {
                    let here: Vec<Id> = n.list.iter().map(|c| c.1.id).collect();
                    let gone: Vec<Id> = n.drawn.keys().filter(|id| !here.contains(id)).copied().collect();
                    for old in gone.into_iter().filter_map(|id| n.drawn.remove(&id)?.image) {
                        drop_picture(old, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn step(&mut self, by: f64, cx: &mut Context<Self>) {
        if let Some(c) = beside(app(cx).read(cx), by > 0.) {
            go(&c, cx);
        }
    }
}

impl Render for Near {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx);
        let s = state.read(cx);
        let (session, project, rate) = (s.session.clone(), s.project.clone(), s.sequence().settings.rate);
        let now: Vec<Id> = grade::targets(s).into_iter().map(|c| c.id).collect();
        let (tall, wish) = sizes(z.small);
        let count = (((self.wide + GAP) / (wish + GAP)).round() as usize).clamp(1, 40);
        if let Some((at, clip)) = here(s) {
            let same = self.made.as_ref().is_some_and(|m| m.0.0.active_sequence == project.active_sequence && m.1 == clip.id && m.2 == count);
            // Turned away with the wheel, the row stays until another clip is shown.
            let first = if same { self.list.first().map(|c| c.0) } else { self.first };
            self.list = if same { fill(&project, first, first.unwrap_or(at), count) } else { fill(&project, first, at, count) };
            self.first = self.list.first().map(|c| c.0);
            self.made = Some((grade::Same(project.clone()), clip.id, count));
        }
        self.work(cx);
        let id = ElementId::from("clips-beside");
        let (focus, by_key) = key_focus(&id, window, cx);
        self.thumbs.begin();
        let on = now.first().copied();
        let cards: Vec<_> = self
            .list
            .clone()
            .into_iter()
            .map(|(_, c)| {
                let drawn = self.drawn.get(&c.id).and_then(|d| d.image.clone());
                let whole = || (0, i64::MAX);
                let half = c.duration as f64 / 2.;
                let image = drawn.or_else(|| media::moment(&project, rate, &c, half, half + 1.).and_then(|m| self.thumbs.get_at(&session, m, whole)));
                let (chosen, also) = (on == Some(c.id), now.contains(&c.id));
                let name: SharedString = crate::names::clip_name(&project, &c).into();
                let (click, menu) = (c.clone(), c.clone());
                v().id(ElementId::from(("clip", c.id)))
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |e, window, cx| {
                        if presses(e) {
                            // A number that still had the keyboard would now change another clip with Up and Down.
                            window.blur(cx);
                            let m = e.modifiers();
                            if m.shift || m.secondary(cx) { join(click.id, cx) } else { go(&click, cx) }
                        }
                    })
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        let (to, from) = (menu.clone(), menu.clone());
                        let own = chosen.then(|| "This is the clip itself".into());
                        let bare = grade::parts(&menu).is_empty().then(|| "No colour settings stand on that clip yet".into());
                        let items = vec![
                            item("Match to this clip", move |_, cx| matching::match_to(&to, cx)).icon("target").off(own.clone()).into(),
                            item("Use its colour settings", move |_, cx| {
                                let stack = grade::copy(&from);
                                grade::slide("Use the colour of another clip", crate::ui::Phase::Done, cx, move |c, _, _| grade::paste(&stack, c));
                            })
                            .icon("copy")
                            .off(own.or(bare))
                            .into(),
                        ];
                        open_menu(Place::At(e.position), items, window, cx);
                    })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(tall))
                            .rounded(R_CLIP)
                            .bg(t.raise)
                            .children(image.map(|i| canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&i, b, true, R_CLIP, window)).size_full()))
                            .when(also, |d| d.child(frame_line(R_CLIP, px(1.), px(if chosen { 2. } else { 1. }), t.hand))),
                    )
                    .child(
                        z.label
                            .on(div())
                            .h(z.h_name)
                            .truncate()
                            .text_color(if also { t.text } else { t.dim })
                            .child(name.clone()),
                    )
                    .tooltip(tip(name, Some("Shift click adds it".into())))
                    .tooltip_show_delay(tip_delay(cx))
            })
            .collect();
        // A film with fewer clips keeps their size.
        let empty = count.saturating_sub(cards.len());
        self.thumbs.end(cx);
        h().id(id)
            .relative()
            .size_full()
            .items_start()
            .gap(px(GAP))
            .key_context(format!("{} {ARROWS}", control_context()).as_str())
            .track_focus(&focus)
            .role(gpui::Role::ListBox)
            .aria_label("The clips before and after")
            .on_action(cx.listener(|n, by: &Arrow, _, cx| n.step(if by.x != 0. { by.x } else { -by.y }, cx)))
            .on_scroll_wheel(cx.listener(|n, e: &gpui::ScrollEvent, _, cx| {
                cx.stop_propagation();
                let by = match e.delta {
                    ScrollDelta::Lines(p) => p.x + p.y,
                    ScrollDelta::Pixels(p) => (f32::from(p.x) + f32::from(p.y)) / 60.,
                };
                n.turn(-by, cx)
            }))
            .children(cards)
            .children((0..empty).map(|_| div().flex_1()))
            .when(by_key, |d| d.child(outline(R_CLIP, window, cx)))
    }
}

pub fn view(cx: &mut App) -> Entity<Near> {
    cx.new(Near::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Three tracks: clips of ten frames, a second camera over some of them, and titles over all.
    fn film(n: usize) -> Project {
        let mut p = Project::new("Film");
        let s = Arc::make_mut(&mut p.sequences[0]);
        let clip = |id: usize, start: usize, content: serde_json::Value| Arc::new(serde_json::from_value::<Clip>(json!({ "id": id, "name": format!("{id}"), "start": start, "duration": 10, "content": content })).unwrap());
        let mut tracks: Vec<_> = s.tracks.iter().filter(|t| t.kind == TrackKind::Video).take(1).cloned().collect();
        let model = tracks.pop().expect("a new film has a track for pictures");
        let media = |m: usize| json!({ "type": "media", "media": m });
        let title = json!({ "type": "generator", "kind": "text" });
        let one = |id: u64, clips: Vec<Arc<Clip>>| {
            let mut t = (*model).clone();
            (t.id, t.clips) = (serde_json::from_value(json!(id)).unwrap(), clips);
            Arc::new(t)
        };
        s.tracks = vec![
            one(900_001, (0..n).map(|i| clip(1000 + i, i * 10, media(5))).collect()),
            one(900_002, (0..n / 4).map(|i| clip(200_000 + i, i * 40 + 5, media(6))).collect()),
            one(900_003, (0..n).map(|i| clip(400_000 + i, i * 10, title.clone())).collect()),
        ];
        p
    }

    fn ids(list: &[(At, Arc<Clip>)]) -> Vec<String> {
        list.iter().map(|c| c.1.name.clone()).collect()
    }

    #[test]
    fn the_row_goes_through_all_tracks_in_order_and_leaves_titles_out() {
        let p = film(40);
        assert_eq!(ids(&walk(&p, (0, 0), 5, true)), ["1000", "200000", "1001", "1002", "1003"]);
        assert_eq!(ids(&walk(&p, (20, 0), 3, false)), ["1001", "200000", "1000"]);
    }

    #[test]
    fn the_row_stays_while_the_clip_is_in_it() {
        let p = film(40);
        let row = fill(&p, None, (100, 0), 9);
        assert_eq!(row.len(), 9);
        assert_eq!(row.iter().position(|c| c.0 == (100, 0)), Some(3), "the shown clip is the fourth of nine");
        let first = Some(row[0].0);
        let next = row[4].0;
        assert_eq!(ids(&fill(&p, first, next, 9)), ids(&row), "the next clip is there already");
        assert_ne!(ids(&fill(&p, first, (300, 0), 9)), ids(&row));
    }

    #[test]
    fn both_ends_of_the_film_fill_the_row() {
        let p = film(40);
        assert_eq!(fill(&p, None, (0, 0), 9).len(), 9);
        let row = fill(&p, None, (390, 0), 9);
        assert_eq!((row.len(), row.last().map(|c| c.0)), (9, Some((390, 0))));
        assert_eq!(fill(&film(3), None, (10, 0), 9).len(), 3, "a short film shows what it has");
    }

    #[test]
    fn a_long_film_costs_no_more_than_a_short_one() {
        let p = film(5000);
        let begun = std::time::Instant::now();
        for i in 0..100 {
            assert_eq!(fill(&p, None, (i * 400, 0), 10).len(), 10);
        }
        assert!(begun.elapsed().as_millis() < 400, "{:?} for a hundred rows", begun.elapsed());
    }
}
