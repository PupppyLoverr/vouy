//! The part of the timeline with the ruler and the clips.
//!
//! - `view`: scrolling, zoom, and which lanes there are
//! - `pointer`: what is under the pointer and what a press starts
//! - `drag`: what a drag does while the button is down
//! - `drops`: what comes from other parts of the window
//! - `hold`: how it stands in the film before it is let go
//! - `over`: drawing, with what lies over the clips during a drag
//! - `told`: what the bottom line says during a drag

mod drag;
mod drops;
mod hold;
mod over;
mod pointer;
mod told;
mod view;

pub use pointer::has_text;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, Bounds, Context, DispatchPhase, DragMoveEvent, ExternalPaths, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, SharedString, Task, Window,
    canvas, div, prelude::*, px,
};
use vv_core::Id;
use vv_core::model::{Clip, Sequence, Track, TrackRole};

use super::geometry::{self, Clips, Hit, View};
use super::guests::Guests;
use super::paint::Waves;
use super::shown::Film;
use super::stack::{Opened, Stack};
use super::tools::Act;
use crate::pictures::Thumbs;
use crate::state::{AppEvent, Dragged, app};
use crate::theme::Sizes;
use crate::ui::nth;
use drag::Drag;
use drops::Landing;
use hold::Hold;

pub struct Lanes {
    pub view: View,
    /// The film and its lanes as they are drawn, see `refresh`.
    pub film: Rc<Film>,
    pub stack: Rc<Stack>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    over: Option<(Hit, Act)>,
    pointer: Option<Point<Pixels>>,
    /// The group the pointer is at, in the lanes or in the column of names.
    pub pointed: Option<TrackRole>,
    drag: Option<Drag>,
    landing: Option<Landing>,
    hold: Option<Hold>,
    guests: Guests,
    /// Looks at the keys that change a drag.
    keys: Option<Task<()>>,
    thumbs: Thumbs,
    waves: Waves,
    opened: Opened,
    /// Where a wheel wants the view to be.
    goal: Option<(f64, f32)>,
    /// When the lanes were scrolled up or down last.
    pub scrolled: Option<Instant>,
    /// Shows all of the sequence as soon as the size is known.
    fit_soon: bool,
    /// The sequence on screen and its length.
    shown: (Id, i64),
    /// The clip that was selected last.
    chosen: Option<Id>,
    /// Where other sequences were left.
    places: HashMap<Id, View>,
    painted: f32,
    /// Clips whose name could not be written whole.
    short: HashSet<Id>,
    resting: Option<(Id, bool)>,
    said: Cell<bool>,
    /// The name and the length of the clip the pointer rests on, and where the pointer is.
    pub tip: Option<(SharedString, SharedString, Point<Pixels>)>,
}

impl Lanes {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe_self(|s, cx| s.tell(cx)).detach();
        let state = app(cx);
        cx.observe(&state, |s: &mut Self, state, cx| {
            let (id, frames) = {
                let q = state.read(cx).sequence();
                (q.id, q.duration())
            };
            s.turn_to(id, frames);
            s.keep_drag(cx);
            s.refresh(cx);
            // What is held over the lanes is drawn into the film as it is now.
            s.again(cx);
            s.keep_end(cx);
            s.follow_selection(cx);
            cx.notify();
        })
        .detach();
        cx.observe_global::<Sizes>(|s: &mut Self, cx| {
            s.refresh(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&state, |s: &mut Self, state, e: &AppEvent, cx| match e {
            AppEvent::Opened => {
                let there = state.read(cx).project.media.iter().map(|m| m.id).collect();
                s.thumbs.keep(&there, cx);
                s.waves.keep(&there);
                (s.view.x, s.view.y, s.goal) = (0., 0., None);
                s.places.clear();
                s.opened = Opened::default();
                s.fit_soon = true;
                s.refresh(cx);
                cx.notify();
            }
            AppEvent::Media(_) => {
                s.thumbs.recheck();
                s.waves.recheck();
                cx.notify();
            }
            AppEvent::Reveal(frame) => {
                if s.view.reveal(*frame, false) {
                    cx.notify();
                }
            }
            AppEvent::Export(job) => {
                let job = job.clone();
                state.update(cx, |s, cx| crate::timeline::saved::follow(&job, s, cx));
            }
            _ => {}
        })
        .detach();
        let (project, sequence) = {
            let s = state.read(cx);
            (s.project.clone(), s.sequence().clone())
        };
        let mut s = Self {
            view: View::default(),
            film: Rc::new(Film::new(project, sequence, None)),
            stack: Rc::default(),
            bounds: Rc::default(),
            over: None,
            pointer: None,
            pointed: None,
            drag: None,
            landing: None,
            hold: None,
            guests: Guests::default(),
            keys: None,
            thumbs: Thumbs::new(90),
            waves: Waves::default(),
            opened: Opened::default(),
            goal: None,
            scrolled: None,
            fit_soon: true,
            shown: (0, 0),
            chosen: None,
            places: HashMap::new(),
            painted: 0.,
            short: HashSet::new(),
            resting: None,
            said: Cell::new(false),
            tip: None,
        };
        s.refresh(cx);
        s
    }

    fn sequence(&self, cx: &App) -> Arc<Sequence> {
        app(cx).read(cx).sequence().clone()
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Milliseconds the last frame took to draw, for tests of speed.
    pub fn draw_time(&self) -> f32 {
        self.painted
    }

    /// How loud a group is where the film stands, from the files.
    pub fn level(&mut self, role: TrackRole, frame: i64, cx: &App) -> f32 {
        let (film, session) = (self.film.clone(), app(cx).read(cx).session.clone());
        self.waves.level(&session, &film, role, frame)
    }

    pub fn track_level(&mut self, track: Id, frame: i64, cx: &App) -> f32 {
        let (film, session) = (self.film.clone(), app(cx).read(cx).session.clone());
        film.track(track).map_or(0., |t| self.waves.track_level(&session, &film, t, frame))
    }
}

impl Render for Lanes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.step(window, cx);
        let me = cx.entity();
        let (measured, painted) = (self.bounds.clone(), me.clone());
        let surface = canvas(
            move |b, _, cx| {
                measured.set(b);
                painted.update(cx, |s, cx| s.fit_into(b, cx));
            },
            move |b, _, window, cx| {
                me.update(cx, |s, cx| s.paint(b, window, cx));
                let on = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        on.update(cx, |s, cx| if s.drag.is_some() { s.follow(e, cx) } else { s.sense(e.position, cx) });
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && me.read(cx).drag.is_some() {
                        me.update(cx, |s, cx| s.release(e, cx));
                    }
                });
            },
        )
        .size_full();
        div()
            .id("lanes")
            .size_full()
            .cursor(self.cursor())
            .on_mouse_down(MouseButton::Left, cx.listener(|s, e, window, cx| s.press(e, window, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(|s, e, window, cx| s.press(e, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|s, e, window, cx| s.menu(e, window, cx)))
            .on_mouse_move(cx.listener(|s, e, _, cx| s.hover(e, cx)))
            .on_scroll(cx.listener(|s, e, window, cx| s.wheel(e, window, cx)))
            .on_drag_move(cx.listener(|s, e: &DragMoveEvent<Dragged>, _, cx| {
                let what = e.drag(cx).clone();
                s.drop_over(e.event.position, e.bounds.contains(&e.event.position), &what, None, e.event.modifiers, cx);
            }))
            .on_drop(cx.listener(|s, what: &Dragged, window, cx| {
                // The keys go with what was dropped, not back to the list it came from.
                window.blur(cx);
                s.drop(what, cx)
            }))
            .on_drag_move(cx.listener(|s, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                let paths = e.drag(cx).clone();
                s.drop_over(e.event.position, e.bounds.contains(&e.event.position), &Dragged::Media(vec![]), Some(&paths), e.event.modifiers, cx);
            }))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, _, cx| s.drop_files(paths, cx)))
            .child(surface)
            .when(window.is_a11y_active(), |d| d.role(gpui::Role::List).aria_label("Clips").children(self.for_readers(cx)))
    }
}

/// So many clips are told to a screen reader, from the left of the view.
const READ_OUT: usize = 200;

/// What a screen reader says of a clip: what it is, its name, where it starts and how long it is.
fn said(film: &Film, track: &Track, c: &Clip) -> String {
    let rate = film.sequence.settings.rate;
    let time = |frames: i64| crate::names::time_name(rate.seconds(frames));
    format!("{}, {}, at {}, {} long", film.kind(track, c).name(), super::paint::name_of(film, c), time(c.start), time(c.duration))
}

impl Lanes {
    /// The clips in sight, for a screen reader. They are painted, so it sees nothing of them by itself.
    fn for_readers(&self, cx: &App) -> Vec<impl IntoElement + use<>> {
        let head = f32::from(Sizes::get(cx).h_ruler);
        let chosen = &app(cx).read(cx).selection;
        let (from, to) = self.view.range();
        let mut out = vec![];
        // In a folded group a clip can be seen in two parts.
        let mut told = HashSet::new();
        for l in &self.stack.lanes {
            let y = l.top - self.view.y;
            if y >= self.view.height || y + l.height <= 0. {
                continue;
            }
            let clips = Clips::of(&self.film, l.row);
            let mut i = clips.first_after(from);
            while let Some(s) = clips.get(i).filter(|s| s.start < to && out.len() < READ_OUT) {
                i += 1;
                if !told.insert(s.clip.id) {
                    continue;
                }
                let (a, b, id) = (self.view.at(s.start as f64).max(0.), self.view.at(s.end as f64).min(self.view.width), s.clip.id);
                out.push(
                    div()
                        .id(nth("clip", id))
                        .absolute()
                        .left(px(a))
                        .top(px(head + y.max(0.)))
                        .w(px((b - a).max(1.)))
                        .h(px(l.height + y.min(0.)))
                        .role(gpui::Role::ListItem)
                        .aria_label(said(&self.film, s.track, s.clip))
                        .aria_selected(chosen.has(id))
                        .on_a11y_action(gpui::accesskit::Action::Click, move |_, _, cx| app(cx).update(cx, |s, cx| s.set_clips(vec![id], cx))),
                );
            }
        }
        out
    }
}

impl Lanes {
    /// Takes over the size it is drawn in.
    fn fit_into(&mut self, b: Bounds<Pixels>, cx: &mut Context<Self>) {
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height - Sizes::get(cx).h_ruler).max(1.));
        let seq = self.sequence(cx);
        let first = std::mem::take(&mut self.fit_soon) && w > 1.;
        if self.view.width != w || self.view.height != h || first {
            (self.view.width, self.view.height) = (w, h);
            self.refresh(cx);
            if first {
                self.view.show(0, geometry::roomy(seq.duration(), seq.settings.rate.frames(30.)), seq.duration());
                self.view.y = 0.;
            }
        }
        // While something is dragged past the end of the film there is room for it.
        let long = seq.duration().max(if self.drag.is_some() || self.hold.is_some() { self.view.frame(w) as i64 } else { 0 });
        self.view.keep(long, Some(self.stack.height));
        self.tell(cx);
    }
}

/// A length on the ruler that a pointer can hit.
const HANDLE: f32 = 6.;
