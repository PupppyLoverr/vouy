//! What is dragged here from other parts of the window, and files from outside.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{App, Context, ExternalPaths, Modifiers, Pixels, Point, SharedString};
use vv_core::model::{Align, MediaKind, Project, TrackKind, TrackRole};
use vv_core::{Command, Id, ParamMap, registry};
use vv_engine::library;

use super::{Lanes, told};
use super::hold::{self, Files, Hold, edits, in_order, made, new_track};
use super::pointer::track_of;
use crate::edits::add_effects;
use crate::prefs;
use crate::state::{AppState, Dragged, app, file_name, transport};
use crate::timeline::geometry::{self, Hit};
use crate::timeline::guests::{self, Look};
use crate::timeline::snaps::{Caught, Points};
use crate::timeline::stack::Row;
use crate::timeline::tools;
use crate::ui::{Tone, toast};

/// Where something from another part of the window would land.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Landing {
    pub track: Option<Id>,
    pub frame: i64,
    pub frames: i64,
    pub insert: bool,
    /// Lands on a clip or a cut instead of a place in time.
    pub clip: Option<Id>,
    /// Takes the place of the file in that clip.
    pub swap: bool,
    pub says: String,
    /// It cannot land here, and `says` tells why.
    pub refused: bool,
    /// The group it comes to when it gets a track of its own.
    pub role: Option<TrackRole>,
    /// The name of files that are not read yet. They are drawn as a plain block.
    pub block: Option<SharedString>,
}

/// A transition of the library has a length of its own. None for the plain ones, which take the usual length.
fn preset_seconds(kind: &str, params: &ParamMap) -> Option<f64> {
    if params.is_empty() {
        return None;
    }
    let mut presets = library::search(Some(library::Kind::Transition), "").into_iter().filter_map(|a| library::transition(&a.id));
    // Their lengths are counted at 30 frames per second.
    presets.find(|(k, p, _)| k == kind && p == params).map(|(.., frames)| frames as f64 / 30.)
}

/// How long something is, and whether it is only sound.
fn measure(p: &Project, what: &Dragged, still: i64) -> Option<(i64, bool)> {
    let rate = p.active().settings.rate;
    Some(match what {
        Dragged::Part { media, from, to } => {
            let m = p.media(*media)?;
            let long = if m.kind == MediaKind::Image { still } else { rate.frames(to - from) };
            (long.max(1), m.kind == MediaKind::Audio)
        }
        Dragged::Media(ids) => {
            let items: Vec<_> = ids.iter().filter_map(|id| p.media(*id)).collect();
            let long = |m: &vv_core::model::MediaItem| if m.kind == MediaKind::Image || m.info.duration <= 0. { still } else { rate.frames(m.info.duration).max(1) };
            let sound = !items.is_empty() && items.iter().all(|m| m.kind == MediaKind::Audio);
            (items.iter().map(|m| long(m)).sum::<i64>().max(1), sound)
        }
        _ => (still.max(1), false),
    })
}

/// Only files of rows. The app asks which chart to draw from them.
fn is_tables(paths: &[std::path::PathBuf]) -> bool {
    !paths.is_empty() && paths.iter().all(|p| vv_desk_base::tool_call::is_table(p))
}

/// Where a hold lands, what caught it, and the empty track that opens for it.
type Lands = (Option<Landing>, Option<Caught>, Option<Id>);

impl Lanes {
    fn landing_at(&self, h: &Hold, cx: &App) -> Lands {
        let (film, m) = (&h.film, h.modifiers);
        let s = &film.sequence;
        let (x, y) = self.local(h.at);
        let y = y.max(0.);
        // The film without the thing says what is under the pointer, so that it never runs away from its own picture. A
        // track that has opened under the pointer stays the one that is meant.
        let opened = self.stack.at(y + self.view.y).and_then(|l| l.row.track()).filter(|t| h.over == Some(*t));
        let hit = match opened {
            Some(track) => Hit::Empty { track, gap: false },
            None => geometry::hit(film, &h.stack, &self.view, &[], x, y),
        };
        let over = opened.or_else(|| h.stack.at(y + self.view.y).and_then(|l| if let Row::Empty { track, .. } = l.row { Some(track) } else { None }));
        let rate = s.settings.rate;
        let on_clip = |says: &str| match hit {
            Hit::Clip { clip, .. } => Some(Landing { clip: Some(clip), says: says.into(), ..Default::default() }),
            _ => None,
        };
        let at = (self.view.frame(x).round() as i64).max(0);
        let caught = |frames: i64| {
            // A film begins with its first clip, and not with black.
            if film.is_empty() {
                return (0, None);
            }
            if !prefs::get(cx).snapping {
                return (at, None);
            }
            let (to, by) = h.points.catch(h.caught, &[0, frames], at, self.view.ppf);
            if to < 0 { (0, None) } else { (to, by) }
        };
        let only = |l: Option<Landing>| (l, None, None);
        match &h.what {
            Dragged::Effect { .. } => only(on_clip("Add the effect")),
            Dragged::Other { on_clip: true, .. } => only(on_clip("Add to this clip")),
            Dragged::Transition { .. } => {
                let Hit::Clip { clip, .. } = hit else { return only(None) };
                let Some((_, c)) = s.find_clip(clip) else { return only(None) };
                let end = self.view.frame(x) > (c.start + c.duration / 2) as f64;
                only(Some(Landing { clip: Some(clip), frame: if end { c.end() } else { c.start }, insert: end, says: "Add the transition".into(), ..Default::default() }))
            }
            Dragged::Other { seconds, role, .. } => {
                let frames = rate.frames(*seconds).max(1);
                let (frame, by) = caught(frames);
                (Some(Landing { frame, frames, role: *role, ..Default::default() }), by, None)
            }
            Dragged::Media(_) | Dragged::Part { .. } | Dragged::Generator { .. } => {
                if m.alt
                    && !matches!(h.what, Dragged::Generator { .. })
                    && let Some(l) = on_clip("Swap the footage")
                {
                    return only(Some(Landing { swap: true, ..l }));
                }
                let still = rate.frames(prefs::get(cx).still_seconds);
                if let Some(f) = h.files.as_ref().filter(|f| f.read.is_none()) {
                    // Nobody knows yet what it is, so it lies on the lane under the pointer without saying a kind.
                    let (frame, by) = caught(still);
                    let name = match &f.paths[..] {
                        [one] => file_name(one),
                        many => format!("{} files", many.len()),
                    };
                    let role = if let Hit::Group(role) | Hit::Head(role) = hit { Some(role) } else { None };
                    let tables = is_tables(&f.paths);
                    let says = match f.unreadable {
                        true if tables => "Make a chart from it",
                        true => "This is no film, picture or sound",
                        false => "",
                    };
                    let l = Landing { track: track_of(hit), frame, frames: still, role, block: Some(name.into()), refused: f.unreadable && !tables, says: says.into(), ..Default::default() };
                    return (Some(l), by, over);
                }
                let project = h.files.as_ref().and_then(|f| Some(&f.read.as_ref()?.0)).unwrap_or(&film.project);
                let Some((frames, sound)) = measure(project, &h.what, still) else { return only(None) };
                let (frame, by) = caught(frames);
                let wants = if sound { TrackKind::Audio } else { TrackKind::Video };
                let own = if matches!(h.what, Dragged::Generator { .. }) { TrackRole::Title } else { TrackRole::Picture };
                let track = match hit {
                    Hit::Group(role) if role.kind() == wants => film.home(role, frame, frame + frames),
                    _ => track_of(hit),
                };
                let mut track = track.and_then(|id| film.track(id)).filter(|t| t.kind == wants && !t.locked);
                // Drawn things go over the pictures, never in the place of one.
                if own == TrackRole::Title && track.is_some_and(|t| film.group_of(t.id) != Some(TrackRole::Title) && !t.is_free(frame, frame + frames, &[])) {
                    track = None;
                }
                let lane = track.and_then(|t| h.stack.of_track(t.id, &film.groups));
                let top = lane.is_some_and(|l| y + self.view.y < l.top + l.height * 0.3);
                let insert = track.is_some() && (m.secondary(cx) || (top && !film.is_empty()));
                let says = match track {
                    Some(_) if insert => "Insert",
                    Some(t) if !t.is_free(frame, frame + frames, &[]) => "Overwrite",
                    _ => "",
                };
                let role = match hit {
                    Hit::Head(role) | Hit::Group(role) if role.kind() == wants => role,
                    _ if sound => TrackRole::Sound,
                    _ => own,
                };
                let l = Landing { track: track.map(|t| t.id), frame, frames, insert, says: says.into(), role: Some(role), ..Default::default() };
                (Some(l), by, over.filter(|t| track.is_some_and(|o| o.id == *t)))
            }
        }
    }

    pub(super) fn drop_over(&mut self, p: Point<Pixels>, inside: bool, what: &Dragged, files: Option<&ExternalPaths>, m: Modifiers, cx: &mut Context<Self>) {
        if !inside {
            if self.hold.as_ref().is_some_and(|h| !h.dropped) {
                self.let_be(cx);
            }
            return;
        }
        let same = |h: &Hold| !h.dropped && if let (Some(f), Some(p)) = (&h.files, files) { f.paths == p.paths() } else { h.files.is_none() && files.is_none() && h.what == *what };
        if !self.hold.as_ref().is_some_and(same) {
            self.let_be(cx);
            self.refresh(cx);
            let head = transport(cx).read(cx).frame;
            self.hold = Some(Hold {
                points: Points::of(&self.film.project, &self.film.sequence, Some(head), &[]),
                film: self.film.clone(),
                stack: self.stack.clone(),
                what: what.clone(),
                files: files.map(|f| Files { paths: f.paths().to_vec(), ..Default::default() }),
                at: p,
                modifiers: m,
                caught: None,
                over: None,
                drawn_at: None,
                drawn: None,
                dropped: false,
            });
            told::holds(what, false, cx);
            if let Some(f) = files {
                self.read(f.paths().to_vec(), cx);
            }
        }
        let Some(h) = &mut self.hold else { return };
        if (h.at, h.modifiers) == (p, m) && self.landing.is_some() {
            return;
        }
        (h.at, h.modifiers, self.pointer) = (p, m, Some(p));
        self.again(cx);
    }

    /// Finds out what files are, away from the thread of the window.
    fn read(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let session = app(cx).read(cx).session.clone();
        cx.spawn(async move |me, cx| {
            let of = paths.clone();
            let read = cx.background_executor().spawn(async move { hold::read(&session, &paths) }).await;
            _ = me.update(cx, |s, cx| {
                let Some(h) = &mut s.hold else { return };
                let Some(f) = h.files.as_mut().filter(|f| f.paths == of && !h.dropped) else { return };
                f.unreadable = read.is_none();
                if let Some(r) = &read {
                    h.what = Dragged::Media(r.2.clone());
                }
                f.read = read;
                s.look(cx);
                s.again(cx);
            });
        })
        .detach();
    }

    /// Reads pictures and loudness of files from outside while they are held.
    fn look(&mut self, cx: &mut Context<Self>) {
        let Some((project, _, ids)) = self.hold.as_ref().and_then(|h| h.files.as_ref()?.read.as_ref()) else { return };
        let session = app(cx).read(cx).session.clone();
        let there = session.project();
        let new: Vec<_> = ids.iter().filter(|id| there.media(**id).is_none()).filter_map(|id| project.media(*id)).cloned().collect();
        if new.is_empty() {
            return;
        }
        let (cache, stop) = (session.folders().cache.clone(), self.guests.stop.clone());
        let looks: Arc<Mutex<Vec<Look>>> = Arc::default();
        let (put, of) = (looks.clone(), stop.clone());
        let work = cx.background_executor().spawn(async move { new.iter().for_each(|m| guests::look(m, &cache, 90, &stop, |l| put.lock().unwrap_or_else(|e| e.into_inner()).push(l))) });
        cx.spawn(async move |me, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(60)).await;
                let over = Arc::strong_count(&looks) == 1;
                let some = std::mem::take(&mut *looks.lock().unwrap_or_else(|e| e.into_inner()));
                let on = me.update(cx, |s, cx| {
                    let same = Arc::ptr_eq(&of, &s.guests.stop);
                    if same && !some.is_empty() {
                        for l in some {
                            if let Some(p) = &l.peaks {
                                s.waves.take(l.media, p.clone());
                            }
                            s.guests.take(l);
                        }
                        cx.notify();
                    }
                    same
                });
                if over || !on.unwrap_or(false) {
                    break;
                }
            }
            drop(work);
        })
        .detach();
    }

    /// Works out the landing of what is held at the place where the pointer is, and draws it there.
    pub(super) fn again(&mut self, cx: &mut Context<Self>) {
        // The project has changed, so its numbers may stand for other files.
        let stale = self.hold.as_mut().and_then(|h| h.files.as_mut()).and_then(|f| std::mem::take(&mut f.stale).then(|| f.paths.clone()));
        if let Some(paths) = stale {
            self.read(paths, cx);
        }
        let Some(h) = self.hold.as_ref().filter(|h| !h.dropped) else { return };
        let (l, caught, over) = self.landing_at(h, cx);
        let swaps = |l: &Option<Landing>| l.as_ref().is_some_and(|l| l.swap);
        if swaps(&l) != swaps(&self.landing) {
            told::holds(&h.what, swaps(&l), cx);
        }
        self.landing = l;
        if let Some(h) = &mut self.hold {
            (h.caught, h.over) = (caught, over);
        }
        self.draw_hold(cx);
        self.refresh(cx);
        cx.notify();
    }

    /// Makes the copy of the film with the thing in it, when it lands somewhere else than in the last one.
    fn draw_hold(&mut self, cx: &mut Context<Self>) {
        let Some(h) = &mut self.hold else { return };
        // The words that are worked out here are no part of the place.
        if h.drawn_at.as_ref().map(|d| &d.0) == self.landing.as_ref() {
            if let Some(d) = &h.drawn_at {
                self.landing = Some(d.1.clone());
            }
            return;
        }
        let place = self.landing.clone();
        h.drawn = None;
        if let Some(l) = self.landing.as_mut().filter(|l| l.block.is_none()) {
            let state = app(cx);
            let state = state.read(cx);
            let files = h.files.as_ref().and_then(|f| f.read.as_ref());
            let list = match &h.what {
                Dragged::Other { id, plan: Some(plan), .. } => Ok((plan.0)(id, l.clip, l.frame, cx)),
                what => edits(files.map_or(&*h.film.project, |f| &*f.0), what, l, prefs::get(cx).still_seconds, state.target_audio),
            };
            let after = list.and_then(|list| {
                if list.is_empty() {
                    return Ok(None);
                }
                let group = new_track(&list);
                let all: Vec<Command> = files.map(|f| f.1.clone()).unwrap_or_default().into_iter().chain(list).collect();
                state.session.preview(&all).map(|(p, o)| Some((p, o, group))).map_err(|e| e.to_string())
            });
            match after {
                Ok(Some((after, o, group))) => {
                    if let Some(role) = group.filter(|_| l.track.is_none()) {
                        l.says = format!("New track in {}", role.name());
                    }
                    let ids = if l.swap { l.clip.into_iter().collect() } else { made(&o.created, &after) };
                    h.drawn = Some((Arc::new(after), ids));
                }
                Ok(None) => {}
                Err(why) => (l.says, l.refused) = (why, true),
            }
        }
        h.drawn_at = place.zip(self.landing.clone());
        // On a clip the thing is not seen by itself, so its name stays at the pointer.
        let alone = h.drawn.is_some() && self.landing.as_ref().is_some_and(|l| l.clip.is_none());
        crate::ui::drawn_there(alone, cx);
    }

    /// Nothing is held over the lanes any more: they show the film as it is.
    pub(super) fn let_be(&mut self, cx: &mut Context<Self>) {
        let was = self.hold.take().is_some() | self.landing.take().is_some();
        if was {
            crate::ui::drawn_there(false, cx);
            told::ends(cx);
            self.guests.clear(cx);
            self.waves.no_guests();
            self.refresh(cx);
            cx.notify();
        }
    }

    pub(super) fn drop(&mut self, what: &Dragged, cx: &mut Context<Self>) {
        let l = self.landing.clone();
        self.let_be(cx);
        let Some(l) = l else { return };
        if l.refused {
            return toast(Tone::Warn, tools::sentence(&l.says), cx);
        }
        if let Dragged::Other { id, run, .. } = what {
            let (id, run) = (id.clone(), *run);
            return cx.defer(move |cx| (run.0)(&id, l.clip, l.frame, cx));
        }
        app(cx).update(cx, |s, cx| match what {
            Dragged::Other { .. } => {}
            Dragged::Effect { kind, params } => add_effect(s, l.clip, kind, params, cx),
            Dragged::Transition { kind, params } => add_transition(s, &l, kind, params, cx),
            Dragged::Media(_) | Dragged::Part { .. } | Dragged::Generator { .. } => land(s, what, &l, cx),
        });
        self.refresh(cx);
    }

    pub(super) fn drop_files(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let paths = paths.paths().to_vec();
        if is_tables(&paths) {
            self.let_be(cx);
            return app(cx).update(cx, |s, cx| s.import(paths, None, |_, _, _| {}, cx));
        }
        let l = self.landing.clone();
        // They stay where they are drawn while the project takes them in.
        if let Some(l) = l.as_ref().filter(|l| l.refused) {
            toast(Tone::Warn, tools::sentence(&l.says), cx);
            return self.let_be(cx);
        }
        match &mut self.hold {
            Some(h) if l.is_some() => h.dropped = true,
            _ => return,
        }
        told::ends(cx);
        let me = cx.weak_entity();
        let of = paths.clone();
        app(cx).update(cx, |s, cx| {
            let then = move |_: &mut AppState, _, cx: &mut Context<AppState>| cx.defer(move |cx| _ = me.update(cx, |s, cx| s.files_are_in(&of, cx)));
            s.import(paths, None, then, cx)
        });
        cx.notify();
    }

    /// The files that were let go are in the project. They land where they were drawn.
    fn files_are_in(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let Some(mut h) = self.hold.take_if(|h| h.dropped && h.files.as_ref().is_some_and(|f| f.paths == paths)) else { return };
        let ids = in_order(&app(cx).read(cx).project, paths);
        let mut l = self.landing.take();
        self.guests.clear(cx);
        self.waves.no_guests();
        self.refresh(cx);
        if ids.is_empty() {
            return cx.notify();
        }
        h.what = Dragged::Media(ids);
        if l.as_ref().is_some_and(|l| l.block.is_some()) {
            // They were let go before anybody knew what they are, so the place is found only now.
            h.files = None;
            (h.film, h.stack) = (self.film.clone(), self.stack.clone());
            l = self.landing_at(&h, cx).0;
        }
        if let Some(l) = l {
            app(cx).update(cx, |s, cx| land(s, &h.what, &l, cx));
        }
        self.refresh(cx);
        cx.notify();
    }
}

/// Puts files or a drawn thing into the film, with the edits they were shown with.
fn land(s: &mut AppState, what: &Dragged, l: &Landing, cx: &mut Context<AppState>) {
    let list = match edits(&s.project, what, l, prefs::get(cx).still_seconds, s.target_audio) {
        Ok(list) => list,
        Err(why) => return toast(Tone::Warn, tools::sentence(&why), cx),
    };
    let empty = s.sequence().duration() == 0;
    let label = match what {
        _ if l.swap => "Swap the footage".to_string(),
        Dragged::Media(ids) if ids.len() > 1 => format!("Add {} clips", ids.len()),
        _ => "Add clip".into(),
    };
    let Some(o) = s.edit_all(&label, list, cx) else { return };
    let ids = if l.swap { l.clip.into_iter().collect() } else { made(&o.created, &s.project) };
    s.set_clips(ids, cx);
    // From here on Delete and the arrows mean the clip, not the file it was dragged from.
    s.set_area("timeline", cx);
    if empty {
        match what {
            Dragged::Media(ids) => ids.first().into_iter().for_each(|id| s.offer_shape_of(*id, cx)),
            Dragged::Part { media, .. } => s.offer_shape_of(*media, cx),
            _ => {}
        }
    }
}

fn add_effect(s: &mut AppState, clip: Option<Id>, kind: &str, params: &ParamMap, cx: &mut Context<AppState>) {
    let Some(clip) = clip else { return };
    // An effect on one of several selected clips goes to all of them.
    let to = if s.selection.has(clip) { s.selection.clips.clone() } else { vec![clip] };
    let sound = registry::AUDIO_EFFECTS.iter().any(|d| d.kind == kind);
    let q = s.sequence().clone();
    let fits = |id: &Id| q.find_clip(*id).is_some_and(|(t, _)| !t.locked && sound == (t.kind == TrackKind::Audio));
    let kind = kind.to_string();
    let list: Vec<_> = to.into_iter().filter(fits).flat_map(|id| add_effects(&q, id, sound, std::iter::once((&kind, params)))).collect();
    if list.is_empty() {
        return toast(Tone::Info, "This effect does not fit this kind of clip.", cx);
    }
    if s.edit_all("Add effect", list, cx).is_some() && !s.selection.has(clip) {
        // What was dropped is seen at the right, and Delete and the arrows mean its clip.
        s.set_clips(vec![clip], cx);
        s.set_area("timeline", cx);
    }
}

fn add_transition(s: &mut AppState, l: &Landing, kind: &str, params: &ParamMap, cx: &mut Context<AppState>) {
    let Some((track, clip)) = l.clip.and_then(|id| s.sequence().find_clip(id)).map(|(t, c)| (t.clone(), c.clone())) else { return };
    let (left, right) = if l.insert {
        (Some(clip.id), track.clip_at(clip.end()).map(|c| c.id))
    } else {
        (track.clip_at(clip.start - 1).map(|c| c.id), Some(clip.id))
    };
    let seconds = preset_seconds(kind, params).unwrap_or(prefs::get(cx).transition_seconds);
    let duration = s.sequence().settings.rate.frames(seconds).max(1);
    let align = match (left, right) {
        (Some(_), Some(_)) => Align::Center,
        (Some(_), None) => Align::End,
        _ => Align::Start,
    };
    s.edit(Command::AddTransition { track: track.id, kind: kind.into(), left, right, duration, align, ease: None, params: params.clone() }, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_transitions_keep_their_length() {
        assert_eq!(preset_seconds("cross_dissolve", &ParamMap::new()), None);
        let mut some = 0;
        for a in library::search(Some(library::Kind::Transition), "") {
            let (kind, params, _) = library::transition(&a.id).unwrap();
            if !params.is_empty() {
                assert!(preset_seconds(&kind, &params).is_some_and(|s| s > 0.05 && s < 10.), "{}", a.id);
                some += 1;
            }
        }
        assert!(some > 0);
    }
}
