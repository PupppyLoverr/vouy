//! What is under the pointer, and what a press starts.

use std::sync::Arc;

use gpui::{App, Context, CursorStyle, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Window};
use vv_core::model::{Content, Marker, Sequence};
use vv_core::{Command, Id};

use super::drag::{Doing, Drag};
use super::{HANDLE, Lanes, told};
use crate::state::{Pick, Selection, Tool, app, transport};
use crate::theme::Sizes;
use crate::timeline::geometry::{self, Hit, Spot};
use crate::timeline::menus;
use crate::timeline::snaps::Points;
use crate::timeline::tools::{self, Act};
use crate::{files, prefs};

/// The track something under the pointer lies on.
pub(super) fn track_of(hit: Hit) -> Option<Id> {
    match hit {
        Hit::Clip { track, .. } | Hit::Transition { track, .. } | Hit::Empty { track, .. } => Some(track),
        _ => None,
    }
}

impl Lanes {
    /// The place of a point in the window: pixels from the left of the lanes and from their top. Negative on the ruler.
    pub(super) fn local(&self, p: Point<Pixels>) -> (f32, f32) {
        let b = self.bounds.get();
        // The lanes are as high as the view says, so what is above them is the ruler.
        ((p.x - b.left()).into(), f32::from(p.y - b.bottom()) + self.view.height)
    }

    pub(super) fn hit(&self, x: f32, y: f32, cx: &App) -> Hit {
        geometry::hit(&self.film, &self.stack, &self.view, &app(cx).read(cx).selection.clips, x, y)
    }

    pub(super) fn what_is_at(&self, p: Point<Pixels>, cx: &App) -> (Hit, Act) {
        let (x, y) = self.local(p);
        let hit = self.hit(x, y, cx);
        let s = &self.film.sequence;
        let near = match hit {
            Hit::Clip { clip, .. } => s.find_clip(clip).map_or(99., |(_, c)| {
                let (a, b) = (self.view.at(c.start as f64), self.view.at(c.end() as f64));
                (x - a).abs().min((b - x).abs())
            }),
            _ => 99.,
        };
        (hit, tools::act_for(app(cx).read(cx).tool, hit, near, s))
    }

    /// A selected end belongs to the clip that is selected alone with what is linked to it.
    pub(super) fn keep_end(&self, cx: &mut Context<Self>) {
        if let Some((clip, _)) = crate::trimming::end(cx)
            && !app(cx).read(cx).selection.has(clip)
        {
            told::no_end(cx);
        }
    }

    pub(super) fn hover(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            return;
        }
        if self.hold.as_ref().is_some_and(|h| !h.dropped) && !cx.has_active_drag() {
            self.let_be(cx);
        }
        let blade = app(cx).read(cx).tool == Tool::Blade;
        let (_, y) = self.local(e.position);
        let next = (y >= 0.).then(|| self.what_is_at(e.position, cx));
        let moved = self.pointer.replace(e.position) != Some(e.position);
        self.tip_soon(next.as_ref().map(|n| n.0), e.position, cx);
        if next != self.over || (blade && moved) {
            self.over = next;
            cx.notify();
        }
    }

    /// The tip of a clip whose name does not stand on it, or of the line of its volume, once the pointer rests there.
    fn tip_soon(&mut self, hit: Option<Hit>, at: Point<Pixels>, cx: &mut Context<Self>) {
        let clip = match hit {
            Some(Hit::Clip { clip, spot: Spot::Volume, .. }) if !cx.has_active_drag() => Some((clip, true)),
            Some(Hit::Clip { clip, .. }) if self.short.contains(&clip) && !cx.has_active_drag() => Some((clip, false)),
            _ => None,
        };
        if clip == self.resting {
            return;
        }
        self.resting = clip;
        if self.tip.take().is_some() {
            cx.notify();
        }
        let Some((clip, volume)) = clip else { return };
        let wait = crate::ui::tip_delay(cx);
        cx.spawn(async move |me, cx| {
            cx.background_executor().timer(wait).await;
            _ = me.update(cx, |s, cx| {
                if s.resting != Some((clip, volume)) || s.drag.is_some() || cx.has_active_drag() {
                    return;
                }
                let Some((_, c)) = s.film.sequence.find_clip(clip) else { return };
                if volume {
                    s.tip = Some(("Drag for the level".into(), told::KEYFRAME.into(), s.pointer.unwrap_or(at)));
                    return cx.notify();
                }
                let long = crate::names::time_name(s.film.sequence.settings.rate.seconds(c.duration));
                s.tip = Some((crate::timeline::paint::name_of(&s.film, c).into(), long.into(), s.pointer.unwrap_or(at)));
                cx.notify();
            });
        })
        .detach();
    }

    /// Follows the pointer through the whole window. An element is told that the pointer has left it as soon as a key is
    /// pressed, so the lanes look for themselves.
    pub(super) fn sense(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let b = self.bounds.get();
        let z = Sizes::get(cx);
        let beside = p.x >= b.left() - z.w_head - z.margin && p.x < b.right() + z.margin && p.y < b.bottom();
        let (_, y) = self.local(p);
        self.pointed = (beside && y >= 0.).then(|| self.role_at(y)).flatten();
        if !b.contains(&p) && (self.over.is_some() || self.pointer.is_some()) {
            self.leave(cx);
        }
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        self.tip_soon(None, Point::default(), cx);
        if self.hold.as_ref().is_some_and(|h| !h.dropped) {
            self.let_be(cx);
        }
        if self.over.take().is_some() | self.pointer.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn cursor(&self) -> CursorStyle {
        let act = match (&self.drag, &self.over) {
            (Some(Drag { doing: Doing::Act(a), .. }), _) => a,
            (Some(_), _) => return CursorStyle::ResizeLeftRight,
            (None, Some((_, a))) => a,
            _ => return CursorStyle::Arrow,
        };
        match act {
            Act::Trim { .. } | Act::Transition { .. } | Act::Fade { .. } => CursorStyle::ResizeLeftRight,
            Act::Roll { .. } => CursorStyle::ResizeColumn,
            Act::Slip { .. } | Act::Slide { .. } => CursorStyle::ResizeLeftRight,
            Act::Volume { .. } => CursorStyle::ResizeUpDown,
            Act::Point { .. } | Act::Together { .. } => CursorStyle::PointingHand,
            Act::Pan if self.drag.is_some() => CursorStyle::ClosedHand,
            Act::Pan => CursorStyle::OpenHand,
            Act::Cut | Act::Range => CursorStyle::IBeam,
            Act::Zoom => CursorStyle::Crosshair,
            Act::Move { .. } if self.drag.as_ref().is_some_and(|d| d.moved && d.modifiers.alt) => CursorStyle::DragCopy,
            _ => CursorStyle::Arrow,
        }
    }

    pub(super) fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The keys belong to the timeline now, not to the list that was used last.
        window.blur(cx);
        // The keyboard stays with the app, so that single keys go on working.
        window.prevent_default();
        // A press here ends the typing in a field elsewhere.
        if crate::ui::typing(window) {
            window.blur(cx);
        }
        self.goal = None;
        self.tip_soon(None, e.position, cx);
        told::no_end(cx);
        let state = app(cx);
        state.update(cx, |s, cx| s.set_area("timeline", cx));
        let s = self.sequence(cx);
        let (x, y) = self.local(e.position);
        let m = e.modifiers;
        if e.button == MouseButton::Middle {
            return self.begin(Doing::Act(Act::Pan), vec![], None, None, e, cx);
        }
        if y < 0. {
            return self.press_ruler(x, &s, e, window, cx);
        }
        let (hit, act) = self.what_is_at(e.position, cx);
        self.over = Some((hit, act.clone()));
        if e.click_count == 2 && matches!(act, Act::Move { .. } | Act::PickTransition { .. }) {
            return self.double(hit, window, cx);
        }
        if let (Hit::More(role), Act::Box) = (hit, &act) {
            return self.show_every(role, cx);
        }
        let track = track_of(hit);
        let act = match act {
            // Ctrl puts a point on the line of the volume, and takes one away again.
            Act::Volume { clip } if m.secondary(cx) => {
                let at = s.find_clip(clip).map_or(0, |(_, c)| (self.view.frame(x).round() as i64 - c.start).clamp(0, (c.duration - 1).max(0)));
                Act::Point { clip, at, fresh: true }
            }
            Act::Point { clip, at, .. } if m.secondary(cx) => {
                return state.update(cx, |s, cx| _ = s.edit(Command::RemoveKey { clip, path: "audio.volume".into(), frame: at }, cx));
            }
            act => act,
        };
        match act.clone() {
            Act::Together { clip } => state.update(cx, |s, cx| _ = s.edit(Command::PutInStep { ids: vec![clip] }, cx)),
            Act::Move { clip } => {
                let add = m.secondary(cx) || m.shift;
                let was = state.read(cx).selection.has(clip);
                let mut on_click = None;
                if add {
                    state.update(cx, |s, cx| s.pick_clip(clip, Pick::Toggle, false, cx));
                } else if !was {
                    state.update(cx, |s, cx| s.pick_clip(clip, Pick::Only, m.alt, cx));
                } else {
                    on_click = Some(clip);
                }
                let mut ids: Vec<Id> = {
                    let s = state.read(cx);
                    s.selection.clips.iter().copied().filter(|id| s.sequence().find_clip(*id).is_some_and(|(t, _)| !t.locked)).collect()
                };
                // The grabbed clip leads: its kind of track is the one the drag moves up and down.
                ids.sort_by_key(|id| *id != clip);
                if ids.is_empty() {
                    return;
                }
                self.begin(Doing::Act(act), ids, track, on_click, e, cx);
            }
            Act::Trim { clip, .. } | Act::Slip { clip } | Act::Slide { clip } | Act::Fade { clip, .. } | Act::Volume { clip } | Act::Point { clip, .. } | Act::Roll { left: clip } => {
                let clip = if let Hit::Clip { clip, .. } = hit { clip } else { clip };
                if !state.read(cx).selection.has(clip) {
                    state.update(cx, |s, cx| s.pick_clip(clip, Pick::Only, m.alt, cx));
                }
                let ids = state.read(cx).selection.clips.clone();
                let fresh = matches!(act, Act::Point { fresh: true, .. });
                self.begin(Doing::Act(act), ids, track, None, e, cx);
                if fresh {
                    // The point is there with the press, so a click alone makes one.
                    if let Some(d) = &mut self.drag {
                        d.moved = true;
                        told::begins(d, cx);
                    }
                    self.drag_to(cx);
                }
            }
            Act::Transition { id, .. } | Act::PickTransition { id } => {
                self.pick_transition(id, cx);
                if matches!(act, Act::Transition { .. }) {
                    self.begin(Doing::Act(act), vec![], track, None, e, cx);
                }
            }
            Act::Cut => {
                let frame = self.cut_frame(e.position, m, cx).0;
                let ids = match hit {
                    Hit::Clip { clip, .. } if !m.shift => state.read(cx).with_partners(&[clip], prefs::get(cx).linking && !m.alt),
                    _ => vec![],
                };
                if ids.is_empty() && !m.shift {
                    return;
                }
                state.update(cx, |s, cx| s.edit(Command::Split { sequence: s.project.active_sequence, frame, ids }, cx));
            }
            Act::Box => {
                if let Hit::Clip { track, .. } = hit
                    && let Some(t) = s.track(track).filter(|t| t.locked)
                {
                    crate::trimming::holds_it(format!("The track {} is locked", t.name), cx);
                }
                let keep = m.secondary(cx) || m.shift;
                let kept = if keep { state.read(cx).selection.clips.clone() } else { vec![] };
                if !keep {
                    state.update(cx, |s, cx| _ = s.clear_selection(cx));
                }
                self.begin(Doing::Act(act), vec![], track, None, e, cx);
                if let Some(d) = &mut self.drag {
                    d.kept = kept;
                }
            }
            Act::Range | Act::Pan | Act::Zoom => self.begin(Doing::Act(act), vec![], track, None, e, cx),
        }
    }

    fn pick_transition(&self, id: Id, cx: &mut Context<Self>) {
        app(cx).update(cx, |s, cx| {
            let media = s.selection.media.clone();
            s.set_selection(Selection { transition: Some(id), media, ..Default::default() }, cx)
        });
    }

    /// The lower half of the ruler. The markers are drawn and caught there; above them the playhead is moved.
    fn low_in_ruler(&self, y: f32, cx: &App) -> bool {
        y > -f32::from(Sizes::get(cx).h_ruler) / 2.
    }

    /// Selects the marker at a place of the ruler and names it with its frame.
    fn pick_marker(&self, (x, y): (f32, f32), cx: &mut Context<Self>) -> Option<(Id, i64)> {
        let near = |m: &&Marker| (self.view.at(m.frame as f64) - x).abs() <= HANDLE;
        let (id, frame) = app(cx).read(cx).sequence().markers.iter().rev().filter(|_| self.low_in_ruler(y, cx)).find(near).map(|m| (m.id, m.frame))?;
        app(cx).update(cx, |s, cx| {
            let media = s.selection.media.clone();
            s.set_selection(Selection { marker: Some(id), media, ..Default::default() }, cx)
        });
        Some((id, frame))
    }

    fn press_ruler(&mut self, x: f32, s: &Arc<Sequence>, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let y = self.local(e.position).1;
        let low = self.low_in_ruler(y, cx);
        let state = app(cx);
        if let Some((id, _)) = self.pick_marker((x, y), cx) {
            if e.click_count == 2 {
                return files::edit_marker(window, cx);
            }
            return self.begin(Doing::Marker { id }, vec![], None, None, e, cx);
        }
        let near = |f: Option<i64>| low && f.is_some_and(|f| (self.view.at(f as f64) - x).abs() <= HANDLE);
        if near(s.mark_in) || near(s.mark_out) {
            return self.begin(Doing::Mark { out: !near(s.mark_in) }, vec![], None, None, e, cx);
        }
        if state.read(cx).tool == Tool::Range {
            return self.begin(Doing::Act(Act::Range), vec![], None, None, e, cx);
        }
        self.begin(Doing::Scrub, vec![], None, None, e, cx);
        self.drag_to(cx);
    }

    fn double(&mut self, hit: Hit, window: &mut Window, cx: &mut Context<Self>) {
        match hit {
            Hit::Clip { clip, .. } => {
                if menus::has_words(clip, cx) {
                    menus::edit_words(clip, window, cx);
                } else {
                    app(cx).update(cx, |s, cx| s.open_clip(clip, cx));
                }
            }
            Hit::Transition { id, .. } => menus::transition_length(id, window, cx),
            _ => {}
        }
    }

    pub(super) fn cut_frame(&self, p: Point<Pixels>, m: Modifiers, cx: &App) -> (i64, Option<i64>) {
        let (x, y) = self.local(p);
        let f = self.view.frame(x);
        let free = (f.round() as i64).max(0);
        if m.secondary(cx) || !prefs::get(cx).snapping {
            return (free, None);
        }
        let s = &self.film.sequence;
        let mut points = Points::of(&self.film.project, s, Some(transport(cx).read(cx).frame), &[]);
        // The ends of the clip under the pointer are no place to cut it.
        if let Hit::Clip { clip, .. } = self.hit(x, y.max(0.), cx)
            && let Some((_, c)) = s.find_clip(clip)
        {
            points = points.without_frames(&[c.start, c.end()]);
        }
        let (at, point) = points.catch(None, &[0], free, self.view.ppf);
        (at.max(0), point.map(|p| p.at))
    }

    pub(super) fn menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        let state = app(cx);
        state.update(cx, |s, cx| s.set_area("timeline", cx));
        let (x, y) = self.local(e.position);
        let frame = (self.view.frame(x).round() as i64).max(0);
        if y < 0. {
            let marker = self.pick_marker((x, y), cx);
            return menus::ruler(e.position, frame, marker, window, cx);
        }
        match self.what_is_at(e.position, cx).0 {
            Hit::Clip { clip, .. } => {
                if !state.read(cx).selection.has(clip) {
                    state.update(cx, |s, cx| s.pick_clip(clip, Pick::Only, e.modifiers.alt, cx));
                }
                menus::clip(e.position, clip, window, cx);
            }
            Hit::Transition { id, .. } => {
                self.pick_transition(id, cx);
                menus::transition(e.position, id, window, cx);
            }
            Hit::Empty { track, gap } => {
                self.pick_gap(track, gap, frame, cx);
                menus::empty(e.position, gap.then_some((track, frame)), window, cx);
            }
            Hit::Group(_) | Hit::Head(_) | Hit::More(_) | Hit::Above | Hit::Below => menus::empty(e.position, None, window, cx),
        }
    }

    /// A click on a free place selects its track, and the gap when a clip follows.
    pub(super) fn pick_gap(&self, track: Id, gap: bool, frame: i64, cx: &mut Context<Self>) {
        app(cx).update(cx, |s, cx| {
            let media = s.selection.media.clone();
            s.set_selection(Selection { gap: gap.then_some((track, frame)), track: Some(track), media, ..Default::default() }, cx)
        });
    }
}

/// Whether a clip is made of words that can be typed: a caption, a title or another drawn thing with a text.
pub fn has_text(content: &Content) -> bool {
    match content {
        Content::Caption { .. } => true,
        Content::Generator { kind } => vv_core::registry::generator(kind).is_some_and(|d| d.param("text").is_some()),
        _ => false,
    }
}
