//! Scrolling, zoom, and which lanes there are.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, ScrollDelta, ScrollEvent, Window};
use vv_core::Id;
use vv_core::model::{Project, TrackRole};

use super::Lanes;
use super::drag::Doing;
use crate::registry;
use crate::state::{AppState, app, transport};
use crate::theme::Sizes;
use crate::timeline::geometry::View;
use crate::timeline::shown::Film;
use crate::timeline::snaps::Points;
use crate::timeline::stack::{Lane, Opened, Stack, Tall, Wish, blank, stack};
use crate::timeline::tools::Act;

/// One step of a wheel, in pixels.
const LINE: f32 = 48.;
/// How near the edge a drag starts to scroll, in pixels.
const NEAR: f32 = 36.;

/// The groups that are open, and how their tracks are drawn.
fn open_groups(s: &AppState) -> Vec<TrackRole> {
    s.frame.groups.iter().flatten().filter_map(|k| TrackRole::from_key(k)).collect()
}

fn tall_of(s: &AppState, role: TrackRole) -> Tall {
    Tall::from_kept(s.frame.heights.get(role.key()).copied().unwrap_or(0))
}

/// The lanes of a film in a view of this height. `over` is an empty track that opens to a row.
fn lay(film: &Film, opened: &Opened, over: Option<Id>, height: f32, state: &AppState, z: &Sizes) -> Stack {
    if film.is_empty() {
        return blank(z);
    }
    let wish = Wish {
        open: &|r| opened.open.contains(&r),
        tall: &|r| tall_of(state, r),
        left_out: &opened.left_out,
        over,
        height: height + f32::from(z.h_ruler),
        sizes: z,
    };
    stack(&film.groups, &wish)
}

/// So often the keys are looked at while something is in the hand.
const KEYS: Duration = Duration::from_millis(40);

/// More clips than this are no longer one clip with what is linked to it.
const MANY: usize = 8;

impl Lanes {
    /// Works out the lanes anew when the film, what is open or the room has changed. Nothing else changes them.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        let state = app(cx);
        let state = state.read(cx);
        let is = |f: &Film, project: &Arc<Project>| Arc::ptr_eq(&f.sequence, project.active()) && Arc::ptr_eq(&f.project, project);
        let open = open_groups(state);
        let z = Sizes::get(cx);
        // The film has changed under something that is held over it.
        if let Some(h) = self.hold.as_mut().filter(|h| !h.dropped && !is(&h.film, &state.project)) {
            h.film = Rc::new(Film::new(state.project.clone(), state.sequence().clone(), None));
            h.points = Points::of(&state.project, state.sequence(), Some(transport(cx).read(cx).frame), &[]);
            h.stack = Rc::new(lay(&h.film, &self.opened, None, self.view.height, state, z));
            (h.drawn_at, h.drawn) = (None, None);
            if let Some(f) = &mut h.files {
                (f.read, f.stale) = (None, true);
            }
        }
        let (project, held) = match (&self.hold, &self.drag) {
            (Some(h), _) => (h.drawn.as_ref().map_or(&h.film.project, |d| &d.0), Some(h.film.groups.clone())),
            (None, Some(d)) => (&state.project, Some(d.film.groups.clone())),
            _ => (&state.project, None),
        };
        if !is(&self.film, project) || self.film.held != held.is_some() {
            let project = project.clone();
            let sequence = project.active().clone();
            self.film = Rc::new(Film::new(project, sequence, held.as_ref().map(|g| g.as_slice())));
        }
        let here = self.here(transport(cx).read(cx).frame);
        let turned = self.opened.take(&self.film.sequence, &self.film.groups, open, || here);
        let over = self.hold.as_ref().and_then(|h| h.over).or_else(|| self.drag.as_ref().and_then(|d| d.over));
        let next = lay(&self.film, &self.opened, over, self.view.height, state, z);
        registry::set_count(crate::hand::FOLDED_TRACKS, self.opened.left_out.len(), cx);
        if next == *self.stack {
            return;
        }
        // What was opened or folded stays under the pointer. Of all groups at once it is the first that is seen.
        let first = self.stack.at(self.view.y).map(|l| l.row.role());
        let hold = match turned[..] {
            [one] => Some(one),
            [] => None,
            _ => first,
        };
        if let Some(role) = hold {
            self.view.y = next.scroll_after(&self.stack, role, self.view.y, self.view.height);
            self.goal = None;
        }
        self.stack = Rc::new(next);
        self.view.keep(i64::MAX / 4, Some(self.stack.height));
    }

    /// The scene under the playhead, and in a film without scenes the stretch that is seen.
    fn here(&self, frame: i64) -> (i64, i64) {
        self.film.sequence.scene_at(frame).map_or_else(|| self.view.range(), |s| (s.start, s.end()))
    }

    /// "Show the tracks used here": of every open group, only the tracks with a clip in the scene.
    pub fn show_used(&mut self, cx: &mut Context<Self>) {
        let here = self.here(transport(cx).read(cx).frame);
        self.opened.used(&self.film.sequence, &self.film.groups, here);
        self.refresh(cx);
        cx.notify();
    }

    /// The last row of a group that leaves some of its tracks out.
    pub fn show_every(&mut self, role: TrackRole, cx: &mut Context<Self>) {
        if let Some(g) = self.film.group(role) {
            self.opened.all(g);
        }
        self.refresh(cx);
        cx.notify();
    }

    pub fn is_open(&self, role: TrackRole) -> bool {
        self.opened.open.contains(&role)
    }

    /// Another sequence comes with its own place and zoom. The first clips of an empty one fit into the view.
    pub(super) fn turn_to(&mut self, id: Id, frames: i64) {
        let (last, before) = std::mem::replace(&mut self.shown, (id, frames));
        if last != id {
            if last != 0 {
                self.places.insert(last, self.view);
            }
            self.opened = Opened::default();
            match self.places.get(&id) {
                Some(v) => (self.view.ppf, self.view.x, self.view.y, self.goal) = (v.ppf, v.x, v.y, None),
                None => self.fit_soon = true,
            }
        } else if before == 0 && frames > 0 {
            self.fit_soon = true;
        }
    }

    /// When a key selects a clip in a lane that is out of sight, the lanes scroll the least distance that shows it. They
    /// stay where they are when a clip linked to it can be seen, or when many clips are selected at once.
    pub(super) fn follow_selection(&mut self, cx: &mut Context<Self>) {
        let state = app(cx);
        let clips = &state.read(cx).selection.clips;
        let now = clips.last().copied();
        if now == self.chosen || self.drag.is_some() {
            return;
        }
        let few = if clips.len() > MANY { vec![] } else { clips.clone() };
        self.chosen = now;
        let lanes: Vec<Lane> = few.into_iter().filter_map(|id| self.lane_of_clip(id)).collect();
        let seen = |l: &Lane| l.bottom() > self.view.y && l.top < self.view.y + self.view.height;
        if let Some(last) = lanes.last().filter(|_| !lanes.iter().any(seen)) {
            self.view.y = self.stack.show(last, self.view.y, self.view.height);
            self.goal = None;
        }
    }

    pub(super) fn lane_of_clip(&self, clip: Id) -> Option<Lane> {
        let track = self.film.sequence.find_clip(clip)?.0.id;
        self.stack.of_track(track, &self.film.groups).copied()
    }

    pub(super) fn change_view(&mut self, change: impl FnOnce(&mut View, i64), cx: &mut Context<Self>) {
        let duration = self.sequence(cx).duration();
        self.goal = None;
        change(&mut self.view, duration);
        self.view.keep(duration, Some(self.stack.height));
        cx.notify();
    }

    /// Tells the strip which stretch is shown.
    pub(super) fn tell(&self, cx: &mut Context<Self>) {
        let duration = self.sequence(cx).duration();
        crate::stretch::show("timeline", self.view.stretch(duration), cx);
    }

    /// Zooms around the playhead when it can be seen, otherwise around the middle.
    pub fn zoom(&mut self, factor: f64, cx: &mut Context<Self>) {
        let at = self.view.at(transport(cx).read(cx).frame as f64);
        let x = if (0. ..=self.view.width).contains(&at) { at } else { self.view.width / 2. };
        self.change_view(|v, d| v.zoom(factor, x, d), cx);
    }

    /// Shows the whole sequence.
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        let empty = self.sequence(cx).settings.rate.frames(30.);
        self.change_view(|v, d| v.show(0, if d > 0 { d } else { empty }, d), cx);
    }

    /// Fits the sequence as soon as it is drawn next, also when it is another one by then.
    pub fn fit_soon(&mut self, cx: &mut Context<Self>) {
        self.fit_soon = true;
        cx.notify();
    }

    /// The height in which tracks are seen.
    pub fn room(&self) -> f32 {
        self.view.height
    }

    pub fn show(&mut self, from: i64, to: i64, cx: &mut Context<Self>) {
        self.change_view(|v, d| v.show(from, to, d), cx);
    }

    pub fn show_exactly(&mut self, from: f64, to: f64, cx: &mut Context<Self>) {
        self.change_view(|v, d| v.show_exactly(from, to, d), cx);
    }

    pub fn reveal(&mut self, frame: i64, page: bool, cx: &mut Context<Self>) {
        if self.view.reveal(frame, page) {
            self.goal = None;
            cx.notify();
        }
    }

    /// The wheel scrolls the lanes when they are higher than the timeline and does nothing when they fit. With Shift it
    /// moves the time, with Ctrl it zooms.
    pub fn wheel(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (mut dx, mut dy) = match e.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(p) => (p.x * LINE, p.y * LINE),
        };
        let m = e.modifiers;
        if m.secondary(cx) {
            let x = f32::from(e.position.x - self.bounds.get().left()).max(0.);
            let factor = 1.0035_f64.powf((dy + dx) as f64);
            return self.change_view(|v, d| v.zoom(factor, x, d), cx);
        }
        if m.shift {
            (dx, dy) = (dx + dy, 0.);
        } else if dx.abs() > dy.abs() {
            // Two fingers are never quite level.
            dy = 0.;
        }
        let duration = self.sequence(cx).duration();
        let (gx, gy) = self.goal.unwrap_or((self.view.x, self.view.y));
        let mut to = View { x: gx - dx as f64, y: gy - dy, ..self.view };
        to.keep(duration, Some(self.stack.height));
        if (to.x, to.y) == (gx, gy) {
            return;
        }
        if to.y != self.view.y {
            self.scrolled = Some(Instant::now());
        }
        if matches!(e.delta, ScrollDelta::Pixels(_)) || cx.reduce_motion() {
            (self.view.x, self.view.y, self.goal) = (to.x, to.y, None);
        } else {
            // The next frame starts the glide, see `step`.
            self.goal = Some((to.x, to.y));
        }
        cx.notify();
    }

    /// One step of what moves by itself: the wheel's glide, and scrolling while a drag is at the edge.
    pub(super) fn step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((x, y)) = self.goal {
            let v = &mut self.view;
            (v.x, v.y) = (v.x + (x - v.x) * 0.34, v.y + (y - v.y) * 0.34);
            if (x - v.x).abs() < 0.6 && (y - v.y).abs() < 0.6 {
                (v.x, v.y, self.goal) = (x, y, None);
            } else {
                window.request_animation_frame();
            }
        }
        // Esc ends a drag from another part of the window without a word to the lanes.
        if self.hold.as_ref().is_some_and(|h| !h.dropped) && !cx.has_active_drag() {
            self.let_be(cx);
        }
        let hold = self.hold.as_ref().filter(|h| !h.dropped).map(|h| (h.at, false));
        let drag = self.drag.as_ref().filter(|d| d.moved && !matches!(d.doing, Doing::Act(Act::Pan))).map(|d| (d.at, d.doing == Doing::Scrub));
        let Some((at, level)) = drag.or(hold) else { return };
        self.watch_keys(window, cx);
        let (x, y) = self.local(at);
        let push = |at: f32, end: f32| {
            if at < NEAR {
                (at - NEAR).max(-120.) * 0.25
            } else if at > end - NEAR {
                (at - end + NEAR).min(120.) * 0.25
            } else {
                0.
            }
        };
        let dx = push(x, self.view.width);
        let dy = if level { 0. } else { push(y, self.view.height) };
        let before = self.view;
        let long = self.film.sequence.duration();
        self.view.x += dx as f64;
        self.view.y += dy;
        self.view.keep(long.max(self.view.frame(self.view.width) as i64), Some(self.stack.height));
        if self.view != before {
            window.request_animation_frame();
            self.drag_to(cx);
            self.again(cx);
        }
    }

    /// Follows the keys that change a drag while the pointer stands still. A key alone is no event for the lanes, since
    /// the list the drag came from may hold the keyboard.
    fn watch_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.keys.is_some() {
            return;
        }
        self.keys = Some(cx.spawn_in(window, async move |me, cx| {
            loop {
                cx.background_executor().timer(KEYS).await;
                let on = me.update_in(cx, |s, window, cx| {
                    let m = window.modifiers();
                    let held = s.hold.as_mut().filter(|h| !h.dropped).map(|h| &mut h.modifiers);
                    let on = if let Some(now) = s.drag.as_mut().filter(|d| d.moved).map(|d| &mut d.modifiers).or(held) {
                        if std::mem::replace(now, m) != m {
                            s.drag_to(cx);
                            s.again(cx);
                        }
                        true
                    } else {
                        false
                    };
                    if !on {
                        s.keys = None;
                    }
                    on
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// The lane under a height of the view, for the names beside it.
    pub fn role_at(&self, y: f32) -> Option<TrackRole> {
        let head = self.stack.heads(self.view.y).find(|h| y >= h.1 && y < h.1 + h.2).map(|h| h.0);
        head.or_else(|| self.stack.at(y + self.view.y).map(|l| l.row.role()))
    }
}
