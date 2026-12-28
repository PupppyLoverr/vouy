//! The part of the map that stands still: pictures, names, lengths and waves.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Context, IntoElement, Pixels, Render, Task, Window, canvas, fill, point, prelude::*, px};
use vv_core::Id;
use vv_core::model::{Content, Project, Sequence};

use crate::ai_state;
use crate::cells::{Cell as Part, cells};
use crate::draw::area;
use crate::map::{Map, Room};
use crate::names::length_name;
use crate::paint::{Film, Source, go_on, tick, tile, width, words, words_before};
use crate::pictures::Thumbs;
use crate::source::{even, levels, notes_in};
use crate::state::{AppEvent, app};
use crate::theme::{R_CLIP, R_SEL, Sizes, Theme};
use crate::typing::{What, typing};
use crate::{layout, stills};

/// The room of the map between the names of the chapters and the column.
 pub fn room(cx: &App) -> Room {
    let s = Sizes::get(cx);
    let r = layout::now(cx).between();
    let left = s.margin + s.w_chapter;
    let width = px(r.w) - s.margin - s.w_column - s.gap_map - left;
    Room { left: left.into(), top: s.pad_map.into(), width: f32::from(width).max(120.), height: r.h, foot: s.h_scene_foot.into() }
}

/// A length and its unit: 36 and "s", and from a minute on "1:20".
fn length(seconds: f64) -> (String, &'static str) {
    if seconds < 59.5 { (format!("{}", (seconds.round() as i64).max(1)), "s") } else { (length_name(seconds), "") }
}

/// Where the wave begins under a picture: below the names, which end at 22. And half its height, as a share of the foot.
pub const WAVE: f32 = 24.;
pub const WAVE_HALF: f32 = 0.125;

type Wave = (Option<Id>, i64);

/// A wave belongs to its scene, wherever the scene goes.
fn wave_of(c: &Part) -> Wave {
    (c.scene, if c.scene.is_some() { 0 } else { c.start })
}

/// Files that are heard in the film.
fn heard(p: &Project, s: &Sequence) -> HashSet<Id> {
    let clips = s.audible_tracks().flat_map(|t| &t.clips);
    clips
        .filter_map(|c| match &c.content {
            Content::Media { media } => Some(*media),
            Content::Multicam { multicam, angle } => {
                let m = p.multicam(*multicam)?;
                m.angles.get(m.audio_angle.unwrap_or(*angle)).map(|a| a.media)
            }
            _ => None,
        })
        .collect()
}

/// Pictures, names, lengths and waves. They are drawn again only when the film or the place in the list changes.
pub struct Still {
    pub film: Option<Film>,
    room: Option<Room>,
    pub map: Map,
    pub pictures: Vec<Source>,
    pub thumbs: Thumbs,
    waves: HashMap<Wave, Vec<f32>>,
    heard: HashSet<Id>,
    listening: Option<Task<()>>,
    /// The chosen scene and its chapter.
    pub now: (Option<Id>, Option<Id>),
    pub drawn: Rc<Cell<f32>>,
}

impl Still {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |s, a, cx| {
            let a = a.read(cx);
            if a.frame.whole_film && s.film.as_ref().is_none_or(|f| !Arc::ptr_eq(&f.project, &a.project)) {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&app(cx), |s, a, e, cx| match e {
            AppEvent::Media(id) => {
                if s.heard.contains(id) {
                    s.listen(250, cx);
                }
                if s.pictures.iter().any(|p| p.is_from(*id)) {
                    cx.notify();
                }
            }
            AppEvent::Opened => {
                let there = a.read(cx).project.media.iter().map(|m| m.id).collect();
                s.thumbs.keep(&there, cx);
                (s.film, s.waves) = (None, HashMap::new());
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let drawn = stills::stills(cx);
        cx.observe(&drawn, |s, _, cx| {
            if s.pictures.iter().any(|p| matches!(p, Source::Drawn(..))) {
                cx.notify();
            }
        })
        .detach();
        let typed = typing(cx);
        cx.observe(&typed, |_, _, cx| cx.notify()).detach();
        Self {
            film: None,
            room: None,
            map: Map::default(),
            pictures: vec![],
            thumbs: Thumbs::new(crate::strip::READ),
            waves: HashMap::new(),
            heard: HashSet::new(),
            listening: None,
            now: (None, None),
            drawn: Rc::default(),
        }
    }

    /// Works the map out when the film or the window is another one.
    pub fn lay(&mut self, cx: &mut Context<Self>) {
        let room = room(cx);
        let a = app(cx).read(cx);
        if self.room == Some(room) && self.film.as_ref().is_some_and(|f| Arc::ptr_eq(&f.project, &a.project)) {
            return;
        }
        let film = Film { session: a.session.clone(), project: a.project.clone(), sequence: a.sequence().clone() };
        self.map = Map::new(cells(&film.sequence), room);
        self.pictures = self.map.cells.iter().map(|c| Source::of_scene(&film, c.start, c.end)).collect();
        self.heard = heard(&film.project, &film.sequence);
        let first = self.waves.is_empty();
        (self.room, self.film) = (Some(room), Some(film));
        self.listen(if first { 0 } else { 150 }, cx);
    }

    /// Reads how loud every scene is, away from the window.
    fn listen(&mut self, after: u64, cx: &mut Context<Self>) {
        let Some(film) = self.film.clone() else { return };
        let map = self.map.clone();
        let peaks: HashMap<Id, _> = self.heard.iter().filter_map(|id| Some((*id, film.session.peaks(*id)?))).collect();
        if peaks.is_empty() {
            self.waves.clear();
            return;
        }
        self.listening = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(after)).await;
            let work = cx.background_spawn(async move {
                let mut all = levels(&film.project, &film.sequence, &map, |id| peaks.get(&id).map(|p| (p.per_second, &p.values[..])));
                even(&mut all);
                map.cells.iter().map(wave_of).zip(all).collect::<HashMap<_, _>>()
            });
            let waves = work.await;
            me.update(cx, |s, cx| {
                s.waves = waves;
                s.listening = None;
                cx.notify();
            })
            .ok();
        }));
    }

    fn paint(&mut self, b: Bounds<Pixels>, typed: Option<What>, window: &mut Window, cx: &mut App) {
        let Some(film) = self.film.clone() else { return };
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let q = film.sequence.clone();
        let rate = q.settings.rate;
        let seen = window.content_mask().bounds;
        let (x0, y0) = (f32::from(b.left()), f32::from(b.top()));
        let (high, foot) = (self.map.picture, self.map.foot);
        let number = |i: usize| self.map.cells[i].scene.and_then(|id| q.scenes.iter().position(|x| x.id == id));
        let changed = changed_scenes(&q, cx);
        self.thumbs.begin();
        for (li, l) in self.map.lines.iter().enumerate() {
            let y = y0 + l.y;
            if px(y - 8.) > seen.bottom() || px(y + high + foot) < seen.top() {
                continue;
            }
            // The chapter: its name, where it starts, and how long it is.
            let left = x0 + f32::from(s.margin);
            let most = f32::from(s.w_chapter) - 12.;
            let chapter = l.chapter.and_then(|id| q.chapter(id));
            let typing_it = typed.is_some() && typed == l.chapter.map(What::Chapter);
            let mut under = y;
            if let Some(c) = chapter.filter(|_| l.first && !typing_it) {
                let color = if self.now.1 == l.chapter { t.text } else { t.dim };
                words(c.name.clone(), point(px(left), px(y - 2.)), 22., s.title, color, most, window, cx);
            }
            if chapter.is_some() && l.first {
                under = y + 23.;
            }
            let long: i64 = self.map.lines[li..].iter().take_while(|n| n.chapter == l.chapter).map(|n| n.end - n.start).sum();
            words(length_name(rate.seconds(l.start)), point(px(left), px(under)), 16., s.label, t.dim, most, window, cx);
            if l.first && chapter.is_some() {
                words(format!("{} long", length_name(rate.seconds(long))), point(px(left), px(under + 17.)), 16., s.label, t.faint, most, window, cx);
            }

            for i in l.cells.clone() {
                let c = self.map.cells[i].clone();
                let (x, w) = self.map.span(i);
                let x = x0 + x;
                let r = if w > 12. { R_CLIP } else { px(1.) };
                tile(&self.pictures[i], area(x, y, w, high), r, &film, &mut self.thumbs, window, cx);
                self.marks(&c, x, y, w, &changed, window, cx);

                let below = y + high;
                let scene = c.scene.and_then(|id| q.scene(id));
                let typing_it = typed.is_some() && typed == c.scene.map(What::Scene);
                if let (Some(n), Some(scene), false) = (number(i), scene, typing_it) {
                    let (text, digits) = (s.body, s.label.number());
                    let n = (n + 1).to_string();
                    let wide = width(&n, text, window).ceil();
                    let (long, unit) = length(rate.seconds(c.length()));
                    let unit_wide = if unit.is_empty() { 0. } else { 10. };
                    let long_wide = long.chars().count() as f32 * 7.4 + unit_wide + 4.;
                    if w >= wide {
                        words(n, point(px(x), px(below + 4.)), 18., text, t.dim, w, window, cx);
                    }
                    let from = wide + 8.;
                    // The name comes first, the length where there is room for both.
                    let shows = w - from - long_wide >= 46.;
                    let room = w - from - if shows { long_wide + 8. } else { 0. };
                    if room >= 36. {
                        let text = if self.now.0 == c.scene { text.medium() } else { text };
                        words(scene.name.clone(), point(px(x + from), px(below + 4.)), 18., text, t.text, room, window, cx);
                    }
                    if shows {
                        let right = |by: f32| point(px(x + w - 4. - by), px(below + 6.));
                        words_before(unit, right(0.), 16., digits, t.dim, window, cx);
                        words_before(long, right(unit_wide), 16., digits, t.dim, window, cx);
                    }
                }
                if let Some(wave) = self.waves.get(&wave_of(&c)) {
                    let half = foot * WAVE_HALF;
                    paint_wave(wave, x, below + WAVE + half, half, w, t.wave[2], window);
                }
            }
        }
        self.thumbs.end(cx);
    }

    /// Notes and the mark of an AI, on the picture of a cell.
    fn marks(&self, c: &Part, x: f32, y: f32, w: f32, changed: &HashSet<Id>, window: &mut Window, cx: &mut App) {
        let Some(q) = self.film.as_ref().map(|f| f.sequence.clone()) else { return };
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let at = |f: i64| x + ((f - c.start) as f64 * self.map.scale) as f32;
        let notes = notes_in(&q, c.start, c.end);
        if notes > 0 {
            for f in q.markers.iter().map(|m| m.frame).chain(q.notes.iter().map(|n| n.frame)).filter(|f| c.holds(*f)) {
                tick(at(f).clamp(x + 1., x + w - 1.), y - 2., 2., 6., t.text, t.edge, window);
            }
            let text = if notes == 1 { "1 note".to_string() } else { format!("{notes} notes") };
            let wide = width(&text, s.label, window).ceil() + 12.;
            if w > wide + 24. && self.map.picture >= 40. {
                let room = area(x + w - wide - 6., y + 6., wide, 20.);
                window.paint_quad(fill(room, t.scrim).corner_radii(R_SEL));
                words(text, room.origin + point(px(6.), px(0.)), 20., s.label, t.on_scrim, wide, window, cx);
            }
        }
        if c.scene.is_some_and(|id| changed.contains(&id)) && w > 16. {
            let side = f32::from(s.mark);
            window.paint_quad(fill(area(x + 4., y + 4., side + 2., side + 2.), t.ai_edge));
            window.paint_quad(fill(area(x + 5., y + 5., side, side), t.ai_bg));
        }
    }
}

/// Scenes with clips that an AI at work made or changed.
fn changed_scenes(s: &Sequence, cx: &App) -> HashSet<Id> {
    let view = ai_state::of(s, cx);
    let made: HashSet<Id> = view.agents.iter().flat_map(|a| a.made.iter().copied()).collect();
    if made.is_empty() {
        return HashSet::new();
    }
    let clips = s.tracks.iter().flat_map(|t| &t.clips).filter(|c| made.contains(&c.id));
    clips
        .flat_map(|c| {
            let from = s.scenes.partition_point(|x| x.end() <= c.start);
            s.scenes[from..].iter().take_while(|x| x.start < c.end()).map(|x| x.id)
        })
        .collect()
}

/// A wave of one colour around its middle line, in whole points. Columns of the same height are one piece.
fn paint_wave(levels: &[f32], x: f32, middle: f32, half: f32, w: f32, color: gpui::Hsla, window: &mut Window) {
    let end = levels.len().min(w.ceil() as usize);
    let mut from = 0;
    for same in levels[..end].chunk_by(|a, b| wave_height(*a, half) == wave_height(*b, half)) {
        let h = wave_height(same[0], half);
        if h > 0. {
            window.paint_quad(fill(area(x + from as f32, (middle - h / 2.).round(), (same.len() as f32).min(w - from as f32), h), color));
        }
        from += same.len();
    }
}

/// How high a loudness from 0 to 1 is drawn, with at most `half` above the middle line. A sound that is hardly there is a
/// line of 1, and silence is nothing.
fn wave_height(loud: f32, half: f32) -> f32 {
    if loud <= 0. { 0. } else { (loud.sqrt() * half * 2.).round().max(1.) }
}

impl Render for Still {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.lay(cx);
        let me = cx.entity();
        let typed = typing(cx).read(cx).what();
        let drawn = self.drawn.clone();
        canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let began = Instant::now();
                me.update(cx, |s, cx| s.paint(b, typed, window, cx));
                drawn.set(began.elapsed().as_secs_f32() * 1e3);
                if me.read(cx).thumbs.waiting {
                    go_on(&me, window);
                }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::tests::film;

    #[test]
    fn a_wave_is_drawn_in_whole_points() {
        assert_eq!([0., 0.0001, 0.25, 1.].map(|v| wave_height(v, 8.)), [0., 1., 8., 16.]);
    }

    #[test]
    fn a_wave_goes_with_its_scene() {
        let c = cells(&film(&[(None, 10, 100), (None, 110, 50)]));
        assert_eq!(c.len(), 3);
        assert_eq!(wave_of(&c[0]), (None, 0));
        assert_eq!((wave_of(&c[1]).0, wave_of(&c[1]).1), (c[1].scene, 0));
    }

    #[test]
    fn a_length_is_short_enough_for_a_scene() {
        assert_eq!((length(36.), length(80.), length(3_725.)), (("36".into(), "s"), ("1:20".into(), ""), ("1:02:05".into(), "")));
        assert_eq!(length(0.1).0, "1");
    }
}
