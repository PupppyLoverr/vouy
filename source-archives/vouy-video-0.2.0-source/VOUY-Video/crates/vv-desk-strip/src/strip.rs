//! The whole film to scale, under the picture (3.9). It is the horizontal scroll bar of the timeline.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Action, AnyView, App, ContentMask, Context, CursorStyle, DragMoveEvent, ElementId, Entity, ExternalPaths, Global, IntoElement, KeyBinding, MouseMoveEvent, Pixels, Point, Render, ScrollDelta, ScrollEvent,
    StyleRefinement, Task, WeakEntity, Window, canvas, div, fill, point, prelude::*, px,
};
use vv_core::Id;
use vv_core::edit::NewClip;
use vv_core::model::{Content, Project, Sequence, TrackRole};

use crate::acts::seek;
use crate::ai_state::{self, WorkState};
use crate::cells::{Cell as Part, cells, film_end};
use crate::draw::area;
use crate::edits::Place;
use crate::hand::{self, Hand};
use crate::names::length_name;
use crate::paint::{Film, Source, ai_line, go_on, hand_box, tick, tile, upright, words};
use crate::pictures::Thumbs;
use crate::registry::{MarkKind, strip_marks};
use crate::scale::{Grip, Scale, Tile, chapters, dragged, grip, ticks, tiles, zoomed};
use crate::state::{AppEvent, Dragged, app, transport};
use crate::stretch::{self, Stretch};
use crate::theme::{R_SEL, Sizes, Theme};
use crate::ui::{PointerAt, Track, control_context, key_focus, outline, pointer_area};
use crate::{asks, layout, prefs, stills};

/// The room under the small pictures.
const UNDER: f32 = 9.;
/// The height the small pictures are read in.
pub const READ: usize = 180;
/// Tools that work on the whole film. The others work on the clip that is selected.
const ON_ALL: [&str; 4] = ["sound", "words", "export", "library"];

const KEYS: &str = "Strip";
/// How long something dragged stays at a cut before the timeline goes there.
const RESTS: Duration = Duration::from_millis(450);

/// Left and Right on the strip: which way, and how far.
#[derive(Clone, Copy, PartialEq, Debug, Action)]
#[action(namespace = strip, no_json)]
struct Go(f64);

pub fn bind_keys(cx: &mut App) {
    let step = |keys: &str, by: f64, cx: &App| crate::ui::try_bind(keys, Go(by), Some(KEYS), cx);
    let keys = [
        step("left", -0.1, cx),
        step("right", 0.1, cx),
        step("shift-left", -1., cx),
        step("shift-right", 1., cx),
        step("ctrl-left", -0.01, cx),
        step("ctrl-right", 0.01, cx),
        step("home", -1e9, cx),
        step("end", 1e9, cx),
    ];
    let keys: Vec<KeyBinding> = keys.into_iter().flatten().collect();
    cx.bind_keys(keys);
}

/// The pictures and names. They are drawn again only when the film changes.
struct Still {
    thumbs: Thumbs,
    film: Option<Film>,
    cells: Vec<Part>,
    pictures: Vec<(Tile, Source)>,
    scale: Scale,
    /// The width of a picture when it was last worked out.
    wide: f32,
    /// The chapter under the playhead.
    now: Option<Id>,
    drawn: Rc<Cell<f32>>,
}

/// Top of the small pictures and their height.
fn frames(tall: f32, s: &Sizes) -> (f32, f32) {
    let h = f32::from(s.h_strip_frame);
    ((tall - h - UNDER).max(0.), h)
}

fn scale_of(width: f32, s: &Sizes, frames: i64) -> Scale {
    let margin = f32::from(s.margin);
    Scale { left: margin, width: (width - 2. * margin).max(1.), frames }
}

impl Still {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |s, a, cx| {
            let a = a.read(cx);
            // Everything that is drawn comes from the project.
            if s.film.as_ref().is_none_or(|f| !Arc::ptr_eq(&f.project, &a.project)) {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&app(cx), |s, a, e, cx| match e {
            AppEvent::Media(id) if s.pictures.iter().any(|p| p.1.is_from(*id)) => cx.notify(),
            AppEvent::Opened => {
                let there = a.read(cx).project.media.iter().map(|m| m.id).collect();
                s.thumbs.keep(&there, cx);
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let drawn = stills::stills(cx);
        cx.observe(&drawn, |s, _, cx| {
            if s.pictures.iter().any(|p| matches!(p.1, Source::Drawn(..))) {
                cx.notify();
            }
        })
        .detach();
        Self { thumbs: Thumbs::new(READ), film: None, cells: vec![], pictures: vec![], scale: Scale::default(), wide: 0., now: None, drawn: Rc::default() }
    }

    /// Works out what stands where, when the film or the window is another one.
    fn lay(&mut self, width: f32, cx: &App) {
        let a = app(cx).read(cx);
        let s = Sizes::get(cx);
        let same = self.film.as_ref().is_some_and(|f| Arc::ptr_eq(&f.project, &a.project));
        let sequence = a.sequence();
        let scale = scale_of(width, s, film_end(sequence));
        let wide = f32::from(s.h_strip_frame) * a.shape().max(0.1);
        if same && self.scale == scale && self.wide == wide {
            return;
        }
        let film = Film { session: a.session.clone(), project: a.project.clone(), sequence: sequence.clone() };
        self.cells = cells(sequence);
        self.pictures = tiles(&self.cells, &scale, wide).into_iter().map(|t| (t, Source::of_scene(&film, t.from, t.to))).collect();
        (self.scale, self.wide, self.film) = (scale, wide, Some(film));
    }
}

/// How wide the length of the film at the right end is, with the space before it.
fn length_room(length: &str) -> f32 {
    length.len() as f32 * 7.4 + 12.
}

impl Render for Still {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let strip = layout::now(cx).strip;
        self.lay(strip.w, cx);
        let (top, tall) = frames(strip.h, &s);
        let scale = self.scale;
        let y = ((top - f32::from(s.label.line)) / 2.).max(0.);
        let long = |text: String| s.label.number().on(div()).absolute().right(s.margin).top(px(y)).text_color(t.faint).child(text);
        let film = match &self.film {
            Some(f) if scale.frames > 0 => f.clone(),
            _ => return div().relative().size_full(),
        };
        let length = length_name(film.sequence.settings.rate.seconds(scale.frames));
        let end = scale.left + scale.width - length_room(&length);
        let runs = chapters(&self.cells);
        let names: Vec<_> = runs
            .iter()
            .enumerate()
            .filter_map(|(i, (id, from, _))| {
                let x = scale.x(*from as f64) + if *from == 0 { 0. } else { 3. };
                let next = runs.get(i + 1).map_or(end, |n| scale.x(n.1 as f64) - 5.).min(end);
                let name = film.sequence.chapter(*id)?.name.clone();
                (next - x >= 40.).then_some((x, next - x, name, self.now == Some(*id)))
            })
            .collect();
        let me = cx.entity();
        let drawn = self.drawn.clone();
        let pictures = canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let began = std::time::Instant::now();
                let t = *Theme::get(cx);
                let (x0, y0) = (f32::from(b.left()), f32::from(b.top()));
                let place = |r: &Tile, border: bool| area(x0 + r.x, y0 + top, r.w - if border { 1. } else { 0. }, tall);
                me.update(cx, |s, cx| {
                    s.thumbs.begin();
                    let borders = ticks(&s.cells, &scale);
                    for (r, source) in &s.pictures {
                        let border = borders.iter().any(|x| (x - r.x - r.w).abs() < 0.6);
                        tile(source, place(r, border), px(1.), &film, &mut s.thumbs, window, cx);
                    }
                    for x in borders {
                        window.paint_quad(fill(area(x0 + x - 1., y0 + top, 1., tall), t.line2));
                    }
                    s.thumbs.end(cx);
                });
                drawn.set(began.elapsed().as_secs_f32() * 1e3);
                if me.read(cx).thumbs.waiting {
                    go_on(&me, window);
                }
            },
        )
        .absolute()
        .inset_0();
        div()
            .relative()
            .size_full()
            .child(pictures)
            .children(names.into_iter().map(|(x, wide, name, now)| {
                let ty = if now { s.label.medium() } else { s.label };
                ty.on(div()).absolute().left(px(x)).top(px(y)).max_w(px(wide)).truncate().text_color(if now { t.text } else { t.dim }).child(name)
            }))
            .child(long(length))
    }
}

/// How wide a letter of a small name is, at most.
const TAB_LETTER: f32 = 6.4;

/// Where the tab of an AI begins: at the right of its line, or at the left where it would cover the name of a chapter.
fn tab_left(line: f32, wide: f32, end: f32, names: &[(f32, f32)]) -> f32 {
    let free = |x: &f32| *x >= 0. && x + wide <= end && !names.iter().any(|(at, long)| at + long > *x && *at < x + wide);
    let right = line - 1.;
    [right, line + 1. - wide].into_iter().find(free).unwrap_or(right.min(end - wide))
}

/// What a drag on the strip holds.
#[derive(Clone, Copy)]
enum Held {
    /// The view box: which part, how it stood, and how far it was pulled, in frames.
    Box { grip: Grip, at: Stretch, by: f64 },
    /// The playhead, and where it stood.
    Playhead(i64),
}

pub struct Strip {
    still: Entity<Still>,
    /// The cut that something from a list, or from outside, would come to.
    landing: Option<i64>,
    rests: Option<Task<()>>,
    held: Option<Held>,
    /// The part of the box under the pointer.
    over: Option<Grip>,
    /// The markers and notes of the film, and the project they were read from.
    notes: (Option<Arc<Project>>, Vec<i64>),
    drawn: Rc<Cell<f32>>,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    bind_keys(cx);
    let strip = cx.new(Strip::new);
    cx.set_global(Shown(strip.downgrade()));
    strip.into()
}

/// What the box is drawn round: the stretch of the timeline, or what the open tool works on. The second value says whether
/// it can be moved.
fn shown(cx: &App) -> Option<(Stretch, bool)> {
    let a = app(cx).read(cx);
    let all = || Stretch::fixed(0, film_end(a.sequence()));
    match a.frame.tool.as_deref() {
        None => stretch::of("timeline", cx).map(|at| (at, true)),
        Some(tool) => {
            let clip = || a.primary().filter(|_| !ON_ALL.contains(&tool)).map(|(_, c)| Stretch::fixed(c.start, c.end()));
            Some((stretch::of(tool, cx).or_else(clip).unwrap_or_else(all), false))
        }
    }
}

/// Markers and notes in the order of time.
fn note_frames(s: &Sequence) -> Vec<i64> {
    let mut all: Vec<i64> = s.markers.iter().map(|m| m.frame).chain(s.notes.iter().map(|n| n.frame)).collect();
    all.sort_unstable();
    all.dedup();
    all
}

impl Strip {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        crate::state::on_playhead(cx, |_, cx| cx.notify());
        stretch::observe(cx, |_, cx| cx.notify()).detach();
        Self { still: cx.new(Still::new), landing: None, rests: None, held: None, over: None, notes: (None, vec![]), drawn: Rc::default() }
    }

    fn scale(&self, width: f32, cx: &App) -> Scale {
        scale_of(width, Sizes::get(cx), film_end(app(cx).read(cx).sequence()))
    }

    fn point(&mut self, track: Track, cx: &mut Context<Self>) {
        let scale = |p: &PointerAt, s: &Self, cx: &App| s.scale(p.bounds.size.width.into(), cx);
        match track {
            Track::Down(p) => {
                let (map, x) = (scale(&p, self, cx), f32::from(p.pos.x - p.bounds.left()));
                if map.frames == 0 {
                    return;
                }
                let caught = shown(cx).filter(|b| b.1).and_then(|(at, _)| Some(Held::Box { grip: grip(map.view_box(&at), x)?, at, by: 0. }));
                self.held = Some(caught.unwrap_or(Held::Playhead(transport(cx).read(cx).frame)));
                if caught.is_none() {
                    seek(self.chapter_at(&p, &map, cx).unwrap_or_else(|| map.whole_frame(x)), cx);
                }
            }
            Track::Move(p) => {
                let map = scale(&p, self, cx);
                match &mut self.held {
                    Some(Held::Box { grip, at, by }) => {
                        // Ctrl is ten times finer.
                        *by += map.by(p.step.x.into()) * if p.modifiers.secondary(cx) { 0.1 } else { 1. };
                        if p.moved() {
                            let (from, to) = dragged(*grip, at, *by, map.frames);
                            asks::timeline::show(cx, from, to);
                        }
                    }
                    Some(Held::Playhead(_)) if p.moved() => seek(map.whole_frame((p.pos.x - p.bounds.left()).into()), cx),
                    _ => {}
                }
            }
            Track::Up(p) => {
                let map = scale(&p, self, cx);
                if let Some(Held::Box { .. }) = self.held.take()
                    && !p.moved()
                {
                    seek(map.whole_frame((p.pos.x - p.bounds.left()).into()), cx);
                }
            }
            Track::Cancel => match self.held.take() {
                Some(Held::Box { at, .. }) => asks::timeline::show(cx, at.from, at.to),
                Some(Held::Playhead(frame)) => seek(frame, cx),
                None => {}
            },
        }
        cx.notify();
    }

    /// The first frame of the chapter whose name is clicked.
    fn chapter_at(&self, p: &PointerAt, map: &Scale, cx: &App) -> Option<i64> {
        let (top, _) = frames(p.bounds.size.height.into(), Sizes::get(cx));
        if f32::from(p.pos.y - p.bounds.top()) >= top - 3. {
            return None;
        }
        let frame = map.whole_frame((p.pos.x - p.bounds.left()).into());
        let all = cells(app(cx).read(cx).sequence());
        chapters(&all).into_iter().find(|(_, from, to)| (*from..*to).contains(&frame)).map(|c| c.1)
    }

    fn hover(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let width = layout::now(cx).strip.w;
        let map = self.scale(width, cx);
        let over = shown(cx).filter(|b| b.1 && map.frames > 0).and_then(|(at, _)| grip(map.view_box(&at), e.position.x.into()));
        if self.held.is_none() && over != self.over {
            self.over = over;
            cx.notify();
        }
    }

    /// The wheel scrolls the timeline, and with Ctrl it zooms at the pointer.
    fn wheel(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((at, true)) = shown(cx) else { return };
        let map = self.scale(layout::now(cx).strip.w, cx);
        if map.frames == 0 {
            return;
        }
        cx.stop_propagation();
        let (dx, dy) = match e.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(p) => (p.x * 48., p.y * 48.),
        };
        let by = (dx + dy) as f64;
        if e.modifiers.secondary(cx) || e.modifiers.alt {
            let pointer = map.frame(e.position.x.into());
            let around = if (at.from..=at.to).contains(&pointer) { pointer } else { (at.from + at.to) / 2. };
            let (from, to) = zoomed(&at, 1.0035_f64.powf(by), around, map.frames);
            return asks::timeline::show(cx, from, to);
        }
        // One notch is a tenth of what is seen, a whole screen with Shift.
        let part = if e.modifiers.shift { 1. } else { 0.1 };
        let (from, to) = dragged(Grip::Body, &at, -by / 48. * part * at.length(), map.frames);
        asks::timeline::show(cx, from, to);
    }

    /// Something is dragged over the strip, or beside it. A pixel here is many frames, so it goes to the nearest cut.
    fn drop_over(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let strip = layout::now(cx).strip;
        let map = self.scale(strip.w, cx);
        let next = at.map(|p| if map.frames == 0 { 0 } else { nearest_cut(app(cx).read(cx).sequence(), map.whole_frame(p.x.into())) });
        if next.is_some() {
            // Said with every step: the timeline takes back its own words when the pointer leaves it.
            hand::set(Some(Hand::Other("Adding at this cut, the rest moves on".into())), &[], cx);
        }
        if next == self.landing {
            return;
        }
        if next.is_none() {
            hand::set(None, &[], cx);
        }
        // On the way from a list to the timeline the pointer crosses the strip. Only where it rests the timeline goes to
        // that cut, so that the thing can be put down exactly as well.
        self.rests = next.map(|to| {
            cx.spawn(async move |me, cx| {
                cx.background_executor().timer(RESTS).await;
                _ = me.update(cx, |_, cx| {
                    let Some((view, true)) = shown(cx) else { return };
                    let half = view.length() / 2.;
                    let end = film_end(app(cx).read(cx).sequence()) as f64;
                    let from = (to as f64 - half).min(end - 2. * half).max(0.);
                    asks::timeline::show(cx, from, from + 2. * half);
                });
            })
        });
        self.landing = next;
        cx.notify();
    }

    fn drop(&mut self, what: &Dragged, cx: &mut Context<Self>) {
        let Some(at) = self.landing else { return };
        self.drop_over(None, cx);
        match what {
            Dragged::Media(ids) => app(cx).update(cx, |s, cx| s.place_media(ids, Place::Insert, Some(at), cx)),
            Dragged::Part { media, from, to } => app(cx).update(cx, |s, cx| s.place_parts(&[(*media, Some((*from, *to)))], Place::Insert, Some(at), cx)),
            Dragged::Generator { kind, params } => app(cx).update(cx, |s, cx| {
                let mut clip = NewClip::new(Content::Generator { kind: kind.clone() }, at);
                clip.duration = Some(s.sequence().settings.rate.frames(prefs::get(cx).still_seconds).max(1));
                clip.params = params.clone();
                s.add_on_top(clip, cx);
            }),
            Dragged::Other { id, run, .. } => {
                let (id, run) = (id.clone(), *run);
                cx.defer(move |cx| (run.0)(&id, None, at, cx));
            }
            Dragged::Effect { .. } | Dragged::Transition { .. } => {}
        }
    }

    fn drop_files(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let Some(at) = self.landing else { return };
        self.drop_over(None, cx);
        app(cx).update(cx, |s, cx| s.import(paths.paths().to_vec(), None, move |s, ids, cx| s.place_media(&ids, Place::Insert, Some(at), cx), cx));
    }

    fn go(&mut self, by: f64, cx: &mut Context<Self>) {
        let Some((at, true)) = shown(cx) else { return };
        let end = film_end(app(cx).read(cx).sequence());
        let (from, to) = dragged(Grip::Body, &at, by * at.length(), end);
        asks::timeline::show(cx, from, to);
    }

    fn notes(&mut self, cx: &App) -> Vec<i64> {
        let a = app(cx).read(cx);
        if self.notes.0.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &a.project)) {
            self.notes = (Some(a.project.clone()), note_frames(a.sequence()));
        }
        self.notes.1.clone()
    }
}

/// What can be put at a cut. An effect needs a clip and a transition its end, which are too small here.
fn fits(what: &Dragged) -> bool {
    !matches!(what, Dragged::Effect { .. } | Dragged::Transition { .. } | Dragged::Other { on_clip: true, .. })
}

/// The cut of the main pictures that is nearest to a frame, the start and the end of the film among them.
fn nearest_cut(s: &Sequence, frame: i64) -> i64 {
    let main = s.tracks.iter().find(|t| t.group() == TrackRole::Picture && !t.clips.is_empty());
    let cuts = main.into_iter().flat_map(|t| t.clips.iter()).flat_map(|c| [c.start, c.end()]);
    cuts.chain([0, film_end(s)]).min_by_key(|c| (c - frame).abs()).unwrap_or(0)
}

/// Frames and colours of an AI: the stretch it holds, whether it is paused, and where it edits now.
struct Work {
    from: i64,
    to: i64,
    quiet: bool,
    now: Option<(i64, String)>,
}

fn works(s: &Sequence, cx: &App) -> Vec<Work> {
    let view = ai_state::of(s, cx);
    let end = film_end(s);
    let all = view.agents.iter().filter(|a| a.holds());
    // Cut around what the person took back.
    all.flat_map(|a| {
        let mut now = a.now.as_ref().map(|n| (n.frame, format!("{}, now", a.first())));
        a.stretches(s).into_iter().map(move |(from, to)| (from, to.min(end))).filter(|(from, to)| from < to).map(move |(from, to)| Work { from, to, quiet: a.state == WorkState::Paused, now: now.take() })
    })
    .collect()
}

impl Render for Strip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Esc ends a drag without a word.
        if self.landing.is_some() && !cx.has_active_drag() {
            self.drop_over(None, cx);
        }
        let landing = self.landing;
        let s = *Sizes::get(cx);
        let strip = layout::now(cx).strip;
        let (top, tall) = frames(strip.h, &s);
        let frame = transport(cx).read(cx).frame;
        let sequence = app(cx).read(cx).sequence().clone();
        let scale = scale_of(strip.w, &s, film_end(&sequence));
        let there = scale.frames > 0;
        let chapter = sequence.scene_at(frame).or_else(|| sequence.scenes.iter().rev().find(|x| x.start <= frame)).and_then(|x| x.chapter);
        if self.still.read(cx).now != chapter {
            self.still.update(cx, |s, cx| {
                s.now = chapter;
                cx.notify();
            });
        }
        let at = shown(cx).filter(|_| there);
        let mut works = works(&sequence, cx);
        // Of two names that would touch, that of the shorter stretch gives way.
        works.sort_by_key(|w| std::cmp::Reverse(w.to - w.from));
        // Where the names of the chapters stand.
        let names: Vec<(f32, f32)> = if works.iter().any(|w| w.now.is_some()) {
            let starts = sequence.scenes.iter().enumerate().filter(|(i, x)| *i == 0 || sequence.scenes[i - 1].chapter != x.chapter);
            starts.filter_map(|(_, x)| Some((scale.x(x.start as f64), sequence.chapter(x.chapter?)?.name.chars().count() as f32 * TAB_LETTER))).collect()
        } else {
            vec![]
        };
        let notes = self.notes(cx);
        let marks = strip_marks(cx);
        let drawn = self.drawn.clone();
        let live = canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                if !there {
                    return;
                }
                let began = std::time::Instant::now();
                let t = *Theme::get(cx);
                let s = *Sizes::get(cx);
                let (x0, y) = (f32::from(b.left()), f32::from(b.top()) + top);
                let x = |f: i64| x0 + scale.x(f as f64);
                let over_box = at.map(|(at, _)| scale.view_box(&at));
                window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                    for f in &notes {
                        tick(x(*f).max(x0 + scale.left + 1.), y - 2., 2., 6., t.text, t.edge, window);
                    }
                    for m in marks.iter().filter(|m| m.kind != MarkKind::Held) {
                        tick(x(m.from), y - 2., if m.kind == MarkKind::Note { 2. } else { 1. }, 6., t.text, t.edge, window);
                    }
                    if let Some((left, right)) = over_box {
                        hand_box(area(x0 + left, y, right - left, tall), R_SEL, true, &t, window);
                    }
                    let held = marks.iter().filter(|m| m.kind == MarkKind::Held).map(|m| (m.from, m.to, false));
                    for (from, to, quiet) in works.iter().map(|w| (w.from, w.to, w.quiet)).chain(held) {
                        ai_line(x(from), y - 5., (x(to) - x(from)).max(2.), quiet, &t, window);
                    }
                    let mut named: Vec<(f32, f32)> = vec![];
                    for w in &works {
                        let Some((frame, name)) = &w.now else { continue };
                        let now = x(*frame);
                        upright(now, y - 3., tall + 5., if w.quiet { t.ai_weak } else { t.ai_bg }, t.ai_edge, window);
                        // Its name stands here while the timeline shows another place.
                        if over_box.is_none_or(|(l, r)| !(x0 + l..=x0 + r).contains(&now)) {
                            let high = f32::from(s.h_tab).min(top - 1.);
                            let pad = 5.;
                            let wide = name.chars().count() as f32 * TAB_LETTER + 2. * pad;
                            let left = x0 + tab_left(now - x0, wide, scale.left + scale.width, &names);
                            if named.iter().any(|(a, b)| left < b + 4. && left + wide + 4. > *a) {
                                continue;
                            }
                            named.push((left, left + wide));
                            let room = area(left, y - top, wide, high);
                            let (ground, ink) = if w.quiet { (t.pop, t.ai) } else { (t.ai_bg, t.on_ai) };
                            window.paint_quad(fill(room, ground).corner_radii(px(3.)));
                            words(name.clone(), point(px(left + pad), room.top()), high, s.label.medium(), ink, wide - pad, window, cx);
                        }
                    }
                    // Under a name it begins below its letters.
                    let up = if named.iter().any(|(a, b)| (a - 2.0..b + 2.).contains(&x(frame))) { 0. } else { 4. };
                    upright(x(frame), y - up, tall + 4. + up, t.hand, t.edge, window);
                    if let Some(at) = landing {
                        window.paint_quad(fill(area(x(at) - 2., y - 6., 4., tall + 12.), t.hand).corner_radii(px(2.)));
                    }
                });
                drawn.set(began.elapsed().as_secs_f32() * 1e3);
            },
        )
        .absolute()
        .inset_0();

        let cursor = match (self.held, self.over) {
            (Some(Held::Box { grip: Grip::Body, .. }), _) => CursorStyle::ClosedHand,
            (Some(Held::Box { .. }), _) | (None, Some(Grip::Left | Grip::Right)) => CursorStyle::ResizeLeftRight,
            (None, Some(Grip::Body)) => CursorStyle::OpenHand,
            _ => CursorStyle::Arrow,
        };
        let me = cx.weak_entity();
        let pointer = pointer_area("strip-pointer", cursor, move |track, _, cx| _ = me.update(cx, |s, cx| s.point(track, cx)));
        let id = ElementId::from("strip");
        let base = div()
            .id(id.clone())
            .relative()
            .size_full()
            .on_scroll(cx.listener(Self::wheel))
            .on_drag_move(cx.listener(|s, e: &DragMoveEvent<Dragged>, _, cx| {
                let on = e.bounds.contains(&e.event.position) && fits(e.drag(cx));
                s.drop_over(on.then_some(e.event.position), cx);
            }))
            .on_drop(cx.listener(|s, what: &Dragged, window, cx| {
                window.blur(cx);
                s.drop(what, cx)
            }))
            .on_drag_move(cx.listener(|s, e: &DragMoveEvent<ExternalPaths>, _, cx| s.drop_over(e.bounds.contains(&e.event.position).then_some(e.event.position), cx)))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, _, cx| s.drop_files(paths, cx)))
            .on_mouse_move(cx.listener(|s, e, _, cx| s.hover(e, cx)))
            .on_hover(cx.listener(|s, on: &bool, _, cx| {
                if !on && s.held.is_none() && s.over.take().is_some() {
                    cx.notify();
                }
            }))
            .child(AnyView::from(self.still.clone()).cached(StyleRefinement::default().size_full()))
            .child(live)
            .child(pointer);
        // Under a tool there is nothing to scroll, so Tab passes it by.
        let Some((at, true)) = at else { return base };
        let (focus, by_key) = key_focus(&id, window, cx);
        let context = format!("{} {KEYS}", control_context());
        base.track_focus(&focus)
            .key_context(context.as_str())
            .role(gpui::Role::ScrollBar)
            .aria_label("The whole film")
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(scale.frames as f64)
            .aria_numeric_value(at.from.max(0.))
            .on_action(cx.listener(|s, go: &Go, _, cx| s.go(go.0, cx)))
            .when(by_key, |d| {
                let room = div().absolute().left(s.margin).right(s.margin).top(px(top)).h(px(tall));
                d.child(room.child(outline(Pixels::ZERO, window, cx)))
            })
    }
}

struct Shown(WeakEntity<Strip>);

impl Global for Shown {}

/// How long the pictures and names took to draw, and the lines over them, in milliseconds.
pub fn draw_times(cx: &App) -> Option<(f32, f32)> {
    let s = cx.try_global::<Shown>()?.0.upgrade()?;
    let s = s.read(cx);
    Some((s.still.read(cx).drawn.get(), s.drawn.get())).filter(|t| t.0 > 0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_goes_to_the_nearest_cut_of_the_main_pictures() {
        let mut s = Sequence::clone(Project::new("Film").active());
        assert_eq!(nearest_cut(&s, 500), 0, "an empty film has its start");
        let track = s.tracks.iter_mut().find(|t| t.group() == TrackRole::Picture).unwrap();
        for (id, start) in [(70, 0), (71, 100)] {
            Arc::make_mut(track).clips.push(Arc::new(vv_core::model::Clip::new(id, "Shot", Content::Null, start, 100)));
        }
        assert_eq!([3, 60, 140, 190, 900].map(|f| nearest_cut(&s, f)), [0, 100, 100, 200, 200]);
    }

    #[test]
    fn the_tab_of_an_ai_leaves_the_names_alone() {
        let names = [(0., 30.), (100., 40.), (300., 30.)];
        assert_eq!(tab_left(150., 80., 400., &names), 149.);
        assert_eq!(tab_left(260., 80., 400., &names), 181., "the next name is near");
        assert_eq!(tab_left(395., 60., 400., &names), 336., "the end is near");
    }
}
