//! What a drag does while the button is down. Every step starts from the film as it was before the drag.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Context, Modifiers, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point};
use vv_core::edit::Edge;
use vv_core::editor::InTheWay;
use vv_core::model::{Sequence, TrackKind, TrackRole};
use vv_core::{Command, Id};

use super::{Lanes, told};
use crate::edits::new_track_at;
use crate::prefs;
use crate::state::{Pick, Selection, app, transport};
use crate::timeline::geometry::{self, Hit};
use crate::timeline::shown::Film;
use crate::timeline::snaps::{Caught, Kind, Points};
use crate::timeline::stack::{Row, Stack};
use crate::timeline::step;
use crate::timeline::tools::{self, Act, Drag as Moved};
use crate::ui::{Phase, Tone, begin_drag, end_drag, toast};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Doing {
    Scrub,
    Act(Act),
    Marker { id: Id },
    Mark { out: bool },
}

/// What a press started.
pub(super) struct Drag {
    pub doing: Doing,
    /// The sequence before the drag. All steps start from it.
    pub base: Arc<Sequence>,
    /// The film and the lanes before it, to find the lane the pointer is at.
    pub film: Rc<Film>,
    pub stack: Rc<Stack>,
    pub ids: Vec<Id>,
    /// The track that was grabbed.
    pub track: Option<Id>,
    /// Where it began, as a frame and pixels from the top of all lanes.
    pub from: (f64, f32),
    pub at: Point<Pixels>,
    pub start: Point<Pixels>,
    pub modifiers: Modifiers,
    pub moved: bool,
    /// It has edits in the film that are not kept yet.
    pub open: bool,
    pub points: Points,
    pub own: Vec<i64>,
    /// The point that holds the drag now.
    pub snap: Option<Caught>,
    /// What a trim that takes the rest with it ran into.
    pub way: Option<InTheWay>,
    /// Next to the pointer: what the drag does now, and why it cannot go on.
    pub says: Vec<(String, bool)>,
    /// The clip that is selected alone if the pointer never moves.
    pub on_click: Option<Id>,
    /// What was selected before a box.
    pub kept: Vec<Id>,
    /// The scroll at the start, for the hand.
    pub scroll: (f64, f32),
    /// The empty track the pointer is over, which opens to a row for as long.
    pub over: Option<Id>,
}

/// Where a moved clip goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Goes {
    /// So many tracks up, counted among tracks of its kind.
    By(i32),
    /// To a track that is made for it.
    New(TrackRole),
}

/// The track a clip lands on when it is dragged from the track `from` to the height `y` of the lanes before the drag.
/// Over a folded group of the same tracks it stays on its own; over the head of an open group, and under all lanes, it
/// gets a new track.
fn goes(film: &Film, stack: &Stack, from: Id, y: f32, span: (i64, i64)) -> Goes {
    let Some(own) = film.group_of(from) else { return Goes::By(0) };
    let sound = |r: TrackRole| r.kind() == TrackKind::Audio;
    let to = |track: Id| Goes::By(tools::track_steps(&film.sequence, from, track).unwrap_or(0));
    match stack.at(y).map(|l| l.row) {
        Some(Row::Track { track, .. } | Row::Empty { track, .. }) => to(track),
        // Sounds go from one group to another. Pictures keep to theirs unless a track is shown to drop them on.
        Some(Row::Folded { role, .. }) if role != own && sound(role) && sound(own) => film.home(role, span.0, span.1).map_or(Goes::By(0), to),
        Some(Row::Head { role }) if role.kind() == own.kind() => Goes::New(role),
        None if y >= stack.height && sound(own) => Goes::New(own),
        _ => Goes::By(0),
    }
}

impl Lanes {
    pub(super) fn begin(&mut self, doing: Doing, ids: Vec<Id>, track: Option<Id>, on_click: Option<Id>, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.refresh(cx);
        let base = self.sequence(cx);
        let (x, y) = self.local(e.position);
        let head = transport(cx).read(cx).frame;
        let (moving, own) = match &doing {
            Doing::Act(a) => (tools::moving(a, &base, &ids), tools::snapping_frames(a, &base, &ids)),
            _ => (vec![], vec![]),
        };
        let playhead = !matches!(doing, Doing::Scrub);
        let mut points = Points::of(&self.film.project, &base, playhead.then_some(head), &moving);
        match &doing {
            Doing::Marker { id } => {
                if let Some(m) = base.markers.iter().find(|m| m.id == *id) {
                    points = points.without(Kind::Marker, m.frame);
                }
            }
            Doing::Mark { out } => {
                if let Some(f) = if *out { base.mark_out } else { base.mark_in } {
                    points = points.without(Kind::Mark, f);
                }
            }
            _ => {}
        }
        self.drag = Some(Drag {
            doing,
            ids,
            track,
            from: (self.view.frame(x), y + self.view.y),
            at: e.position,
            start: e.position,
            modifiers: e.modifiers,
            moved: false,
            points,
            own,
            snap: None,
            way: None,
            open: false,
            says: vec![],
            on_click,
            kept: vec![],
            scroll: (self.view.x, self.view.y),
            over: None,
            film: self.film.clone(),
            stack: self.stack.clone(),
            base,
        });
        let me = cx.weak_entity();
        begin_drag(move |_, cx| _ = me.update(cx, |s, cx| s.give_up(cx)), cx);
        cx.notify();
    }

    /// Takes the end of a clip in the hand and drags it by so many frames, with the rest following. It stays in the hand
    /// until the pointer moves or a key gives it up.
    pub fn hold_trim(&mut self, clip: Id, frames: i64, cx: &mut Context<Self>) -> bool {
        let Some((track, end)) = self.film.sequence.find_clip(clip).map(|(t, c)| (t.id, c.end())) else { return false };
        let Some(lane) = self.lane_of_clip(clip) else { return false };
        let b = self.bounds.get();
        let v = self.view;
        let at = move |frame: i64| Point::new(b.left() + gpui::px(v.at(frame as f64)), b.bottom() + gpui::px(lane.top - v.y + lane.height / 2. - v.height));
        let press = MouseDownEvent { button: gpui::MouseButton::Left, position: at(end), click_count: 1, ..Default::default() };
        self.begin(Doing::Act(Act::Trim { clip, edge: Edge::End, ripple: true }), vec![clip], Some(track), None, &press, cx);
        if let Some(d) = &mut self.drag {
            // It goes exactly so far, whatever is near.
            d.own.clear();
            (d.at, d.moved) = (at(end + frames), true);
            told::begins(d, cx);
        }
        self.drag_to(cx);
        true
    }

    pub(super) fn follow(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(d) = &mut self.drag else { return };
        d.at = e.position;
        d.modifiers = e.modifiers;
        if !d.moved && (d.at - d.start).magnitude() < 4. {
            return;
        }
        if !std::mem::replace(&mut d.moved, true) {
            told::begins(d, cx);
        }
        self.drag_to(cx);
    }

    /// Does what the drag asks for at the place the pointer is at now.
    pub(super) fn drag_to(&mut self, cx: &mut Context<Self>) {
        self.keep_drag(cx);
        let Some(mut d) = self.drag.take() else { return };
        self.drag_now(&mut d, Phase::Live, cx);
        d.open = app(cx).read(cx).session.in_gesture();
        self.drag = Some(d);
        self.refresh(cx);
        cx.notify();
    }

    fn drag_now(&mut self, d: &mut Drag, phase: Phase, cx: &mut Context<Self>) {
        let (x, y) = self.local(d.at);
        let y = y + self.view.y;
        let frame = self.view.frame(x);
        let state = app(cx);
        let rate = d.base.settings.rate;
        // Ctrl turns snapping around for this drag, except when it already means insert.
        let copy_or_insert = matches!(d.doing, Doing::Act(Act::Move { .. }));
        let snaps = prefs::get(cx).snapping != (d.modifiers.secondary(cx) && !copy_or_insert);
        let held = d.snap.take();
        d.way = None;
        d.says.clear();
        let ppf = self.view.ppf;
        let point_at = |d: &Drag, wants: bool| {
            let at = (frame.round() as i64).max(0);
            if wants { d.points.catch(held, &[0], at, ppf) } else { (at, None) }
        };
        match d.doing.clone() {
            Doing::Scrub => {
                // Shift makes the playhead stop at cuts and markers.
                let (to, snap) = point_at(d, d.modifiers.shift);
                d.snap = snap;
                let to = to.min(d.base.duration().max(1) + rate.nominal() * 3600);
                transport(cx).update(cx, |t, cx| t.scrub(to, cx));
            }
            Doing::Marker { id } => {
                if !d.moved {
                    return;
                }
                let (to, snap) = point_at(d, snaps);
                d.snap = snap;
                d.says.push((rate.timecode(to), false));
                let c = Command::UpdateMarker { id, frame: Some(to), name: None, note: None, color: None, duration: None };
                state.update(cx, |s, cx| s.slide("Move marker", vec![c], phase, cx)).ok();
            }
            Doing::Mark { out } => {
                let (to, snap) = point_at(d, snaps);
                d.snap = snap;
                d.says.push((rate.timecode(to), false));
                let (mut a, mut b) = (d.base.mark_in, d.base.mark_out);
                if out {
                    b = Some(to.max(a.unwrap_or(0) + 1));
                } else {
                    a = Some(b.map_or(to, |b| to.min(b - 1)));
                }
                let c = Command::SetMarks { sequence: d.base.id, mark_in: a, mark_out: b };
                state.update(cx, |s, cx| s.slide("Change In and Out", vec![c], phase, cx)).ok();
            }
            Doing::Act(Act::Range) => {
                let (to, snap) = point_at(d, snaps);
                d.snap = snap;
                let from = d.from.0.round().max(0.) as i64;
                let a = if snaps { d.points.catch(None, &[0], from, ppf).0 } else { from };
                let (a, b) = (a.min(to), a.max(to));
                if b > a {
                    d.says.push((rate.timecode(b - a), false));
                    let c = Command::SetMarks { sequence: d.base.id, mark_in: Some(a), mark_out: Some(b) };
                    state.update(cx, |s, cx| s.slide("Set In and Out", vec![c], phase, cx)).ok();
                }
            }
            Doing::Act(Act::Pan) => {
                self.view.x = d.scroll.0 - f64::from(d.at.x - d.start.x);
                self.view.y = d.scroll.1 - f32::from(d.at.y - d.start.y);
                self.view.keep(d.base.duration(), Some(self.stack.height));
            }
            Doing::Act(Act::Box) => {
                let found = geometry::in_box(&d.film, &d.stack, (d.from.0, frame), (d.from.1, y));
                state.update(cx, |s, cx| {
                    let mut all = s.with_partners(&found, prefs::get(cx).linking && !d.modifiers.alt);
                    all.retain(|id| !d.kept.contains(id));
                    all.splice(0..0, d.kept.iter().copied());
                    if s.selection.clips != all {
                        s.set_clips(all, cx);
                    }
                });
            }
            Doing::Act(Act::Zoom) => {}
            Doing::Act(act) => {
                let mut frames = (frame - d.from.0).round() as i64;
                if d.modifiers.shift && matches!(act, Act::Move { .. } | Act::Point { .. }) {
                    // Shift keeps the time and only changes the track, or the level of a point.
                    frames = 0;
                } else if snaps && !d.own.is_empty() {
                    (frames, d.snap) = d.points.catch(held, &d.own, frames, ppf);
                }
                let mut tracks = 0;
                let mut new_track = None;
                let was_over = d.over.take();
                if let (Act::Move { clip }, Some(from)) = (&act, d.track) {
                    // An empty track that has opened under the pointer stays the one that is meant, until the pointer
                    // leaves the row it has become.
                    let opened = self.stack.at(y).and_then(|l| l.row.track()).filter(|t| was_over == Some(*t));
                    let span = d.base.find_clip(*clip).map_or((0, 1), |(_, c)| (c.start + frames, c.end() + frames));
                    let stack = if opened.is_some() { &self.stack } else { &d.stack };
                    match goes(&d.film, stack, from, y, span) {
                        Goes::By(n) => tracks = n,
                        Goes::New(role) => new_track = Some(role),
                    }
                    d.over = opened.or_else(|| d.stack.at(y).and_then(|l| if let Row::Empty { track, .. } = l.row { Some(track) } else { None }));
                }
                let mut before = vec![];
                if let (Some(role), Some(from)) = (new_track, d.track) {
                    let kind = role.kind();
                    let new = new_track_at(&d.base, role);
                    let at = d.base.tracks_of(kind).position(|t| t.id == from).unwrap_or(0) as i32;
                    // A track that comes in below the grabbed one moves that one up.
                    tracks = new as i32 - at - i32::from(new as i32 <= at);
                    before.push(Command::AddTrack { sequence: d.base.id, kind, name: None, index: Some(new), role: Some(role) });
                }
                let moved = Moved {
                    frames,
                    tracks,
                    down: f32::from(d.at.y - d.start.y),
                    copy: d.modifiers.alt && matches!(act, Act::Move { .. }),
                    insert: d.modifiers.secondary(cx) && matches!(act, Act::Move { .. }),
                    alone: d.modifiers.alt && !matches!(act, Act::Move { .. }),
                    held: match &act {
                        Act::Volume { clip } => d.base.find_clip(*clip).map_or(0, |(_, c)| d.from.0 as i64 - c.start),
                        _ => 0,
                    },
                };
                let wave = d.track.and_then(|t| d.stack.of_track(t, &d.film.groups)).map_or(40., |l| geometry::wave_area(l.height).1);
                let mut list = tools::commands(&act, moved, &d.base, &d.ids, wave);
                if !list.is_empty() {
                    list.splice(0..0, before);
                }
                let point = list.iter().rev().find_map(|c| if let Command::SetKey { clip, path, frame, .. } = c { Some((*clip, path.clone(), *frame)) } else { None });
                let r = state.update(cx, |s, cx| {
                    let r = s.slide(act.label(), list, phase, cx);
                    if let (Act::Point { clip, .. }, Phase::Done, Some(key)) = (&act, phase, point) {
                        s.set_selection(Selection { clips: vec![*clip], keys: vec![key], media: s.selection.media.clone(), ..Default::default() }, cx);
                    }
                    if phase == Phase::Done
                        && moved.copy
                        && let Ok(o) = &r
                    {
                        let there = s.sequence().clone();
                        s.set_clips(o.created.iter().copied().filter(|id| there.find_clip(*id).is_some()).collect(), cx);
                    }
                    r
                });
                d.way = r.as_ref().ok().and_then(|o| o.blocked.first()?.clips.first().cloned());
                if d.way.is_some() {
                    // It does not lie on the point, because it did not come so far.
                    d.snap = None;
                }
                told::stops(d.way.as_ref().map(|w| step::sentence(w, &d.base)), cx);
                self.describe(d, &act, moved, new_track.is_some(), r, cx);
            }
        }
    }

    /// What the drag says next to the pointer.
    fn describe(&self, d: &mut Drag, act: &Act, m: Moved, new_track: bool, r: Result<vv_core::Outcome, String>, cx: &App) {
        let state = app(cx);
        let now = state.read(cx).sequence();
        let rate = d.base.settings.rate;
        let find = |s: &Sequence, id: Id| s.find_clip(id).map(|(_, c)| c.clone());
        let mut say = |s: String| d.says.push((s, false));
        match act {
            Act::Move { clip } => {
                let word = match (m.copy, m.insert, new_track) {
                    (_, _, true) => "New track",
                    (true, true, _) => "Copy and insert",
                    (true, ..) => "Copy",
                    (_, true, _) => "Insert",
                    _ => "",
                };
                let start = find(&d.base, *clip).map_or(0, |c| c.start) + m.frames;
                say(tools::way(if start < 0 { m.frames - start } else { m.frames }, rate));
                if !word.is_empty() {
                    say(word.into());
                }
            }
            Act::Trim { clip, edge, .. } => {
                if let (Some(a), Some(b)) = (find(&d.base, *clip), find(now, *clip)) {
                    say(tools::trimmed(if *edge == Edge::Start { a.duration - b.duration } else { b.duration - a.duration }, rate));
                }
            }
            Act::Roll { left } => {
                if let (Some(a), Some(b)) = (find(&d.base, *left), find(now, *left)) {
                    say(tools::trimmed(b.end() - a.end(), rate));
                }
            }
            Act::Slip { clip } => {
                if let (Some(a), Some(b)) = (find(&d.base, *clip), find(now, *clip)) {
                    say(tools::trimmed(rate.frames(b.src_in - a.src_in), rate));
                }
            }
            Act::Slide { clip } => {
                if let (Some(a), Some(b)) = (find(&d.base, *clip), find(now, *clip)) {
                    say(tools::trimmed(b.start - a.start, rate));
                }
            }
            Act::Fade { clip, out } => {
                if let Some((t, c)) = now.find_clip(*clip) {
                    let [a, b] = geometry::fades_of(t, c);
                    let (word, long) = if *out { ("Fade out", b) } else { ("Fade in", a) };
                    say(format!("{word} {}", tools::frames_name(long.unwrap_or(0))));
                }
            }
            Act::Volume { clip } => {
                if let Some(c) = find(now, *clip) {
                    say(tools::level_name(geometry::volume_at(&c, m.held as f64, rate.fps())));
                }
            }
            Act::Point { clip, at, .. } => {
                if let Some(c) = find(now, *clip) {
                    // The point is where the drag wants it, or beside its neighbour.
                    let near = geometry::volume_points(&c).min_by_key(|p| (p.0 - at - m.frames).abs());
                    near.into_iter().for_each(|p| say(format!("{}, {}", tools::level_name(p.1), rate.timecode(c.start + p.0))));
                }
            }
            Act::Transition { id, .. } => {
                if let Some(t) = now.tracks.iter().flat_map(|t| &t.transitions).find(|t| t.id == *id) {
                    say(tools::frames_name(t.duration));
                }
            }
            _ => {}
        }
        match r {
            Err(e) => d.says.push((e, true)),
            // What is in the way stands in the bottom line.
            Ok(o) if !o.blocked.is_empty() => {}
            Ok(o) => d.says.extend(o.notes.first().map(|n| (n.clone(), true))),
        }
    }

    pub(super) fn release(&mut self, e: &MouseUpEvent, cx: &mut Context<Self>) {
        self.keep_drag(cx);
        let Some(mut d) = self.drag.take() else { return };
        end_drag(cx);
        told::ends(cx);
        d.at = e.position;
        let state = app(cx);
        if d.moved {
            self.drag_now(&mut d, Phase::Done, cx);
            state.update(cx, |s, cx| s.end_slide(cx));
            if d.doing == Doing::Act(Act::Zoom) {
                let (a, b) = (d.from.0, self.view.frame(self.local(d.at).0));
                self.show(a.min(b).max(0.) as i64, a.max(b).ceil() as i64, cx);
            } else if let Some((why, true)) = d.says.last()
                && !matches!(d.doing, Doing::Act(Act::Trim { .. } | Act::Roll { .. } | Act::Slip { .. } | Act::Slide { .. }))
            {
                toast(Tone::Warn, why.clone(), cx);
            }
        } else {
            match (&d.doing, d.on_click) {
                // A click on an end selects it, and the keys that move a clip trim it.
                (Doing::Act(Act::Trim { clip, edge, .. }), _) => told::end(&d.base, *clip, *edge, cx),
                (Doing::Act(Act::Point { clip, at, fresh: false }), _) => state.update(cx, |s, cx| {
                    let keys = vec![(*clip, "audio.volume".to_string(), *at)];
                    s.set_selection(Selection { clips: vec![*clip], keys, media: s.selection.media.clone(), ..Default::default() }, cx)
                }),
                (Doing::Act(Act::Move { .. }), Some(clip)) => state.update(cx, |s, cx| s.pick_clip(clip, Pick::Only, e.modifiers.alt, cx)),
                (Doing::Act(Act::Zoom), _) => {
                    let (x, factor) = (self.local(d.at).0, if e.modifiers.alt { 1. / 1.8 } else { 1.8 });
                    self.change_view(|v, dur| v.zoom(factor, x, dur), cx);
                }
                (Doing::Act(Act::Box), _) => {
                    if let (Hit::Empty { track, gap }, _) = self.what_is_at(d.at, cx) {
                        let frame = self.view.frame(self.local(d.at).0) as i64;
                        self.pick_gap(track, gap, frame, cx);
                    }
                }
                _ => {}
            }
        }
        // The lanes take over the groups as they are now.
        self.refresh(cx);
        self.over = (self.local(e.position).1 >= 0.).then(|| self.what_is_at(e.position, cx));
        cx.notify();
    }

    /// Another edit of the person, such as Delete, has ended the drag. What it did so far stays, and the hand is empty.
    pub(super) fn keep_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|d| d.open) && !app(cx).read(cx).session.in_gesture() {
            self.drag = None;
            end_drag(cx);
            told::ends(cx);
        }
    }

    pub(super) fn give_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        told::ends(cx);
        app(cx).update(cx, |s, cx| {
            s.slide("", vec![], Phase::Cancel, cx).ok();
            if matches!(d.doing, Doing::Act(Act::Box)) {
                s.set_clips(d.kept, cx);
            }
        });
        self.refresh(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::geometry::tests::{film, sample};

    #[test]
    fn a_dragged_clip_lands_on_the_track_that_is_shown() {
        use TrackRole::*;
        let s = sample();
        let t: Vec<Id> = s.tracks.iter().map(|t| t.id).collect();
        let (f, st) = film(s.clone(), &[Picture]);
        let y = |id: Id| st.of_track(id, &f.groups).unwrap().top + 5.;
        let to = |from, y| goes(&f, &st, from, y, (0, 50));
        assert_eq!(to(t[0], y(t[1])), Goes::By(1), "the upper track of pictures");
        assert_eq!(to(t[0], y(t[0])), Goes::By(0));
        assert_eq!(to(t[0], y(t[2])), Goes::By(0), "a picture is no sound");
        assert_eq!(to(t[2], y(t[3])), Goes::By(1), "from voice to music, though both are folded");
        assert_eq!(to(t[0], st.block(Picture).unwrap().0.top + 3.), Goes::New(Picture), "the head line makes a track");
        assert_eq!(to(t[2], st.height + 30.), Goes::New(Voice), "under everything");
        assert_eq!(to(t[0], st.height + 30.), Goes::By(0));
        let (f, st) = film(s, &[]);
        let y = st.block(Picture).unwrap().0.top + 5.;
        assert_eq!(goes(&f, &st, t[1], y, (0, 50)), Goes::By(0), "in a folded group a clip stays on its track");
    }
}
