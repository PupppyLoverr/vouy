//! What the edit commands do to the open sequence. Kept apart from the commands' names and keys, so that menus, keys,
//! buttons and the timeline all share it. Functions that only plan return commands and can be tested without a window.

use std::sync::Arc;

use gpui::{App, Context, Global};
use vv_core::edit::{ClipPatch, Edge, NewClip, Placement, Target};
use vv_core::model::{Align, Clip, Content, MediaKind, Node, NodeKind, Sequence, Speed, TrackKind, TrackRole};
use vv_core::query;
use vv_core::{Command, Id, Param, ParamMap, Project, Rate};

use crate::prefs;
use crate::state::{AppState, app, transport};
use crate::trimming;
use crate::ui::{Tone, toast, toast_with};

/// Clips that were copied or cut, with the project they come from.
#[derive(Default)]
struct Clipboard {
    from: Option<Arc<Project>>,
    clips: Vec<Id>,
}

impl Global for Clipboard {}

/// Where media from the browser goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Pushes everything after the playhead away.
    Insert,
    /// Replaces what is there.
    Overwrite,
    /// Goes to the end of the track.
    Append,
    /// Lands on the first free track above.
    OnTop,
}

impl AppState {
    fn unlocked(&self, track: Id) -> bool {
        self.sequence().track(track).is_some_and(|t| !t.locked)
    }

    /// Cuts at a frame: the selected clips under it, or with `all`, or without a selection, every clip under it.
    pub fn cut_at(&mut self, frame: i64, all: bool, cx: &mut Context<Self>) {
        let mut ids: Vec<Id> = if all { vec![] } else { self.selected_clips().iter().filter(|(_, c)| c.start < frame && frame < c.end()).map(|(_, c)| c.id).collect() };
        if !all && ids.is_empty() {
            let Some(id) = shot_under(self.sequence(), frame) else { return toast(Tone::Info, "Put the playhead over a clip to cut it.", cx) };
            ids.push(id);
        }
        self.edit(Command::Split { sequence: self.project.active_sequence, frame, ids }, cx);
    }

    /// Removes what is selected: clips, a transition, a marker, a gap or keyframes. `ripple` also closes the space.
    pub fn delete(&mut self, ripple: bool, cx: &mut Context<Self>) {
        let sel = self.selection.clone();
        if !sel.keys.is_empty() {
            let list = sel.keys.into_iter().map(|(clip, path, frame)| Command::RemoveKey { clip, path, frame }).collect();
            self.edit_all("Remove keyframes", list, cx);
        } else if let Some(id) = sel.transition {
            self.edit(Command::RemoveTransition { id }, cx);
        } else if let Some(id) = sel.marker {
            self.edit(Command::RemoveMarker { id }, cx);
        } else if let Some((track, frame)) = sel.gap {
            self.edit(Command::CloseGap { track, frame }, cx);
        } else if !sel.clips.is_empty() {
            let linked = prefs::get(cx).linking;
            self.edit(Command::RemoveClips { ids: sel.clips, ripple, linked }, cx);
        }
    }

    /// Removes the marked range, or the selected clips, and closes the space.
    pub fn extract(&mut self, cx: &mut Context<Self>) {
        match self.marked() {
            Some((from, to)) => {
                if self.edit(Command::Extract { sequence: self.project.active_sequence, from, to }, cx).is_some() {
                    self.set_marks(None, None, cx);
                    transport(cx).update(cx, |t, cx| t.seek(from, cx));
                }
            }
            None => self.delete(true, cx),
        }
    }

    /// Clears the marked range, or the selected clips, and leaves the space.
    pub fn lift(&mut self, cx: &mut Context<Self>) {
        match self.marked() {
            Some((from, to)) => {
                self.edit(Command::Lift { sequence: self.project.active_sequence, from, to, tracks: vec![] }, cx);
            }
            None => self.delete(false, cx),
        }
    }

    /// Trims the clips under the playhead to it. `edge` is the side that is cut away.
    pub fn trim_to_playhead(&mut self, edge: Edge, ripple: bool, cx: &mut Context<Self>) {
        let at = self.playhead();
        let list = trims_to(self.sequence(), &self.selection.clips, at, edge, ripple);
        if list.is_empty() {
            return toast(Tone::Info, "Put the playhead over a clip to trim it.", cx);
        }
        let label = if edge == Edge::Start { "Trim start to playhead" } else { "Trim end to playhead" };
        let start =
            list.iter().filter_map(|c| if let Command::Trim { id, .. } = c { self.sequence().find_clip(*id) } else { None }).map(|(_, c)| c.start).min();
        if self.edit_all(label, list, cx).is_some()
            && ripple
            && edge == Edge::Start
            && let Some(start) = start
        {
            // The rest of the clip has moved to where it began; the playhead stays on the same picture.
            transport(cx).update(cx, |t, cx| t.seek(start, cx));
        }
    }

    /// Moves the nearest edge of the selected clips to the playhead.
    pub fn extend_to_playhead(&mut self, cx: &mut Context<Self>) {
        let at = self.playhead();
        let list: Vec<Command> = self
            .selected_clips()
            .iter()
            .map(|(_, c)| {
                let edge = if (at - c.start).abs() < (at - c.end()).abs() { Edge::Start } else { Edge::End };
                Command::Trim { id: c.id, edge, to: at, ripple: false, linked: false }
            })
            .collect();
        self.edit_all("Extend edit", list, cx);
    }

    pub fn nudge(&mut self, frames: i64, cx: &mut Context<Self>) {
        if let Some((clip, edge)) = trimming::end(cx) {
            return self.trim_end(clip, edge, frames, cx);
        }
        if self.selection.clips.is_empty() {
            let to = self.playhead() + frames;
            transport(cx).update(cx, |t, cx| t.seek(to, cx));
            return;
        }
        let ids = self.selection.clips.clone();
        self.edit(Command::MoveClips { ids, delta: frames, track_delta: 0, placement: Placement::Overwrite, linked: false }, cx);
    }

    /// Moves the selected end of a clip and shows the two frames of the cut for a moment.
    fn trim_end(&mut self, clip: Id, edge: Edge, frames: i64, cx: &mut Context<Self>) {
        let before = self.sequence().clone();
        let Some((_, c)) = before.find_clip(clip) else { return trimming::set_end(None, cx) };
        // The tools that let the rest follow do so here as well.
        let ripple = matches!(self.tool, crate::state::Tool::Ripple | crate::state::Tool::Trim);
        let to = if edge == Edge::Start { c.start } else { c.end() } + frames;
        let edit = Command::Trim { id: clip, edge, to, ripple, linked: prefs::get(cx).linking };
        if self.edit(edit.clone(), cx).is_none() {
            return;
        }
        // A neighbour or the end of the file holds it.
        let stays = self.sequence().find_clip(clip).is_some_and(|(_, now)| (now.start, now.duration) == (c.start, c.duration));
        cx.defer(move |cx| if stays { trimming::holds_it("It can go no further this way.", cx) } else { crate::hand::stop(None, cx) });
        let Some(mut now) = trimming::Trimming::of(&[edit], &before, self.sequence()) else { return };
        // Several presses in a row are told as one way.
        if let Some(last) = trimming::now(cx).filter(|t| t.clip == now.clip && t.kind == now.kind) {
            now.by += last.by;
        }
        cx.defer(move |cx| trimming::for_a_moment(now, cx));
    }

    pub fn move_to_track(&mut self, up: bool, cx: &mut Context<Self>) {
        let ids = self.selection.clips.clone();
        let Some((t, _)) = self.primary() else { return };
        let up = if t.kind == TrackKind::Audio { !up } else { up };
        self.edit(Command::MoveClips { ids, delta: 0, track_delta: if up { 1 } else { -1 }, placement: Placement::Overwrite, linked: false }, cx);
    }

    pub fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        if self.selection.clips.is_empty() {
            return false;
        }
        cx.set_global(Clipboard { from: Some(self.project.clone()), clips: self.selection.clips.clone() });
        true
    }

    pub fn cut(&mut self, cx: &mut Context<Self>) {
        if self.copy(cx) {
            let ids = self.selection.clips.clone();
            self.edit(Command::RemoveClips { ids, ripple: false, linked: false }, cx);
        }
    }

    /// Puts the copied clips at the playhead, on the tracks they came from.
    pub fn paste(&mut self, insert: bool, cx: &mut Context<Self>) {
        let Some(c) = cx.try_global::<Clipboard>().filter(|c| !c.clips.is_empty()) else { return };
        let (Some(from), ids) = (c.from.clone(), c.clips.clone()) else { return };
        let at = self.playhead();
        let placement = if insert { Placement::Insert } else { Placement::Overwrite };
        let here = ids.iter().all(|id| self.sequence().find_clip(*id).is_some());
        let made = if here {
            self.edit(Command::CopyClips { ids, at, track_delta: 0, placement }, cx).map(|o| o.created)
        } else {
            let first = rebuild(&from, &ids, self.sequence(), at, placement);
            // The ids of new clips are known only once they exist, so a trial run on a copy finds them.
            match self.session.preview(&first) {
                Ok((after, trial)) => {
                    let mut all = first;
                    all.extend(dress(&from, &ids, &trial.created, &after));
                    self.edit_all("Paste", all, cx).map(|_| trial.created)
                }
                Err(e) => return toast(Tone::Warn, e.to_string(), cx),
            }
        };
        if let Some(made) = made {
            let s = self.sequence().clone();
            let made: Vec<Id> = made.into_iter().filter(|id| s.find_clip(*id).is_some()).collect();
            let end = made.iter().filter_map(|id| s.find_clip(*id)).map(|(_, c)| c.end()).max();
            self.set_clips(made, cx);
            if let Some(end) = end {
                transport(cx).update(cx, |t, cx| t.seek(end, cx));
            }
        }
    }

    pub fn paste_attributes(&mut self, cx: &mut Context<Self>) {
        let Some(from) = cx.try_global::<Clipboard>().and_then(|c| c.clips.last().copied()) else { return };
        if self.sequence().find_clip(from).is_none() {
            return toast(Tone::Info, "The copied clip is no longer in the timeline. Copy it again.", cx);
        }
        let to = self.selection.clips.iter().copied().filter(|id| *id != from).collect();
        self.edit(Command::PasteAttributes { from, to, parts: vec![] }, cx);
    }

    /// Copies the selected clips right behind themselves.
    pub fn duplicate(&mut self, cx: &mut Context<Self>) {
        let clips = self.selected_clips();
        let Some(end) = clips.iter().map(|(_, c)| c.end()).max() else { return };
        let ids = self.selection.clips.clone();
        if let Some(o) = self.edit(Command::CopyClips { ids, at: end, track_delta: 0, placement: Placement::Insert }, cx) {
            let made = made_clips(o.created, self.sequence());
            self.set_clips(made, cx);
        }
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let ids = self.sequence().tracks.iter().filter(|t| !t.locked).flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
        self.set_clips(ids, cx);
    }

    /// Selects every clip that starts at or after the playhead.
    pub fn select_forward(&mut self, cx: &mut Context<Self>) {
        let at = self.playhead();
        let ids = self.sequence().tracks.iter().filter(|t| !t.locked).flat_map(|t| t.clips.iter().filter(|c| c.end() > at).map(|c| c.id)).collect();
        self.set_clips(ids, cx);
    }

    /// Selects the clip at the playhead whose picture is seen. Pressed again, the next one over it, and from the top the lowest.
    pub fn select_under_playhead(&mut self, cx: &mut Context<Self>) {
        let at = self.playhead();
        let all: Vec<Id> = self.sequence().visible_tracks().filter(|t| t.kind == TrackKind::Video).filter_map(|t| t.clip_at(at)).map(|c| c.id).collect();
        let found = match self.selection.clips.as_slice() {
            [one] if all.contains(one) => all.iter().position(|id| id == one).map(|i| all[(i + 1) % all.len()]),
            _ => self.seen().filter(|id| all.contains(id)).or(all.last().copied()),
        };
        if let Some(id) = found {
            self.pick_clip(id, crate::state::Pick::Only, false, cx);
        }
    }

    pub fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        let clips = self.selected_clips();
        let on = clips.iter().any(|(_, c)| !c.enabled);
        self.patch_clips(ClipPatch { enabled: Some(on), ..Default::default() }, cx);
    }

    pub fn patch_clips(&mut self, patch: ClipPatch, cx: &mut Context<Self>) {
        let ids = self.selection.clips.clone();
        if !ids.is_empty() {
            self.edit(Command::UpdateClips { ids, patch: Box::new(patch) }, cx);
        }
    }

    pub fn set_marks(&mut self, mark_in: Option<i64>, mark_out: Option<i64>, cx: &mut Context<Self>) {
        self.edit(Command::SetMarks { sequence: self.project.active_sequence, mark_in, mark_out }, cx);
    }

    /// Marks the in or the out point at a frame. A mark that crosses the other one takes it away.
    pub fn mark(&mut self, out: bool, frame: i64, cx: &mut Context<Self>) {
        let s = self.sequence();
        let (a, b) = if out { (s.mark_in.filter(|a| *a < frame + 1), Some(frame + 1)) } else { (Some(frame), s.mark_out.filter(|b| *b > frame)) };
        self.set_marks(a, b, cx);
    }

    /// Marks the selected clips, or the clip under the playhead.
    pub fn mark_clip(&mut self, cx: &mut Context<Self>) {
        let at = self.playhead();
        let span = |v: Vec<(i64, i64)>| Some((v.iter().map(|s| s.0).min()?, v.iter().map(|s| s.1).max()?));
        let picked = span(self.selected_clips().iter().map(|(_, c)| (c.start, c.end())).collect());
        let under = || span(self.sequence().tracks_of(TrackKind::Video).rev().find_map(|t| t.clip_at(at)).map(|c| (c.start, c.end())).into_iter().collect());
        if let Some((a, b)) = picked.or_else(under) {
            self.set_marks(Some(a), Some(b), cx);
        }
    }

    pub fn add_marker(&mut self, cx: &mut Context<Self>) {
        let (sequence, frame) = (self.project.active_sequence, self.playhead());
        if let Some(m) = self.sequence().markers.iter().find(|m| m.frame == frame) {
            let id = m.id;
            self.selection.marker = Some(id);
            return cx.notify();
        }
        self.edit(Command::AddMarker { sequence, frame, name: String::new(), note: String::new(), color: 0, duration: 0 }, cx);
    }

    /// Adds the standard transition at the cut nearest to the playhead, or at both ends of the selected clips.
    pub fn add_transition(&mut self, kind: &str, cx: &mut Context<Self>) {
        let rate = self.sequence().settings.rate;
        let duration = rate.frames(prefs::get(cx).transition_seconds).max(2);
        let list = transitions_for(self.sequence(), &self.selection.clips, self.playhead(), kind, duration);
        if list.is_empty() {
            return toast(Tone::Info, "Select a clip, or put the playhead near a cut.", cx);
        }
        self.edit_all("Add transition", list, cx);
    }

    pub fn group(&mut self, on: bool, cx: &mut Context<Self>) {
        let ids = self.selection.clips.clone();
        self.edit(if on { Command::Group { ids } } else { Command::Ungroup { ids } }, cx);
    }

    pub fn link(&mut self, on: bool, cx: &mut Context<Self>) {
        let ids = self.selection.clips.clone();
        self.edit(if on { Command::Link { ids } } else { Command::Unlink { ids } }, cx);
    }

    pub fn nest(&mut self, cx: &mut Context<Self>) {
        let ids = self.with_partners(&self.selection.clips, true);
        let n = self.sequences().len();
        if let Some(o) = self.edit(Command::Nest { ids, name: format!("Nest {n}"), title: false }, cx) {
            let s = self.sequence().clone();
            self.set_clips(made_clips(o.created, &s), cx);
        }
    }

    pub fn set_speed(&mut self, speed: Speed, ripple: bool, cx: &mut Context<Self>) {
        let list =
            self.selection.clips.iter().map(|id| Command::SetSpeed { id: *id, speed: speed.clone(), ripple, keep_length: false, linked: true }).collect();
        self.edit_all("Change speed", dedup_links(self.sequence(), list), cx);
    }

    /// Adds a track, above for picture and below for sound.
    pub fn add_track(&mut self, kind: TrackKind, cx: &mut Context<Self>) {
        self.edit(Command::AddTrack { sequence: self.project.active_sequence, kind, name: None, index: None, role: None }, cx);
    }

    /// Adds a track to one of the seven groups of the timeline (5.2).
    pub fn add_track_in(&mut self, role: TrackRole, cx: &mut Context<Self>) {
        self.edit(Command::AddTrack { sequence: self.project.active_sequence, kind: role.kind(), name: None, index: None, role: Some(role) }, cx);
    }

    /// Opens or folds groups of the timeline: all of them, or the one that holds the selection (5.2).
    pub fn turn_groups(&mut self, open: bool, all: bool, cx: &mut Context<Self>) {
        let s = self.sequence();
        let chosen = self.selected_clips().first().map(|(t, _)| t.group()).or_else(|| self.selection.track.and_then(|id| s.track(id)).map(|t| t.group()));
        let chosen = chosen.or_else(|| crate::asks::timeline::pointed(cx));
        if !all && chosen.is_none() {
            return toast(Tone::Info, "Select a clip or a track, or point at a group, to say which one.", cx);
        }
        let next = groups_after(s, self.frame.groups.as_deref(), chosen.filter(|_| !all), open);
        self.set_groups(next, cx);
    }

    /// Makes a clip of a title, shape or other drawn content at the playhead, on a free track.
    pub fn add_generator(&mut self, kind: &str, params: ParamMap, cx: &mut Context<Self>) {
        let at = self.playhead();
        let rate = self.sequence().settings.rate;
        let duration = rate.frames(prefs::get(cx).still_seconds).max(1);
        let mut clip = NewClip::new(Content::Generator { kind: kind.into() }, at);
        clip.duration = Some(duration);
        clip.params = params;
        self.add_as(made_label(kind), clip, cx);
    }

    /// Places a new clip on the lowest picture track with room for it above everything, making one when needed.
    pub fn add_on_top(&mut self, clip: NewClip, cx: &mut Context<Self>) {
        self.add_as("Add clip", clip, cx);
    }

    fn add_as(&mut self, label: &str, clip: NewClip, cx: &mut Context<Self>) {
        let s = self.sequence().clone();
        let end = clip.start + clip.duration.unwrap_or(1);
        let mut commands = vec![];
        let track = free_above(&s, clip.start, end).unwrap_or_else(|| {
            commands.push(Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: None, index: None, role: None });
            self.project.next_id
        });
        commands.push(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite });
        if let Some(o) = self.edit_all(label, commands, cx) {
            let s = self.sequence().clone();
            self.set_clips(made_clips(o.created, &s), cx);
        }
    }

    /// True while there is footage and still no clip: the first minute asks to put it in the film (8.1).
    pub fn waits_for_first(&self) -> bool {
        !self.project.media.is_empty() && self.sequence().duration() == 0
    }

    /// Puts all footage into a film that has no clip yet.
    pub fn place_first(&mut self, cx: &mut Context<Self>) {
        let all: Vec<_> = self.project.media.iter().map(|m| m.id).collect();
        self.place_media(&all, Place::Append, None, cx);
    }

    /// Puts the media chosen in the browser into the timeline, one after another.
    pub fn place_media(&mut self, media: &[Id], place: Place, at: Option<i64>, cx: &mut Context<Self>) {
        if media.is_empty() {
            return toast(Tone::Info, "Choose something in Footage first.", cx);
        }
        self.place_parts(&media.iter().map(|id| (*id, None)).collect::<Vec<_>>(), place, at, cx)
    }

    /// The same for stretches of files, in seconds of the file. `None` is the whole file.
    pub fn place_parts(&mut self, media: &[(Id, Option<(f64, f64)>)], place: Place, at: Option<i64>, cx: &mut Context<Self>) {
        let still = prefs::get(cx).still_seconds;
        // Music that came first does not count: the first clip is the first one with a picture.
        let empty = self.sequence().tracks_of(TrackKind::Video).all(|t| t.clips.is_empty());
        // From the keyboard the playhead moves on, so that the next one follows. A drop leaves it alone.
        let moves = at.is_none() && matches!(place, Place::Insert | Place::Overwrite);
        let at = at.unwrap_or_else(|| self.marked().map_or(self.playhead(), |m| m.0));
        let (list, end) = part_placements(&self.project, media, place, at, still, self.target_video, self.target_audio);
        let label = if media.len() == 1 { "Add clip".to_string() } else { format!("Add {} clips", media.len()) };
        if let Some(o) = self.edit_all(&label, list, cx) {
            let s = self.sequence().clone();
            self.set_clips(made_clips(o.created, &s), cx);
            if moves {
                transport(cx).update(cx, |t, cx| t.seek(end, cx));
            }
            if empty {
                let video = |id: &Id| self.project.media(*id).is_some_and(|m| m.kind == vv_core::model::MediaKind::Video);
                if let Some(first) = media.iter().map(|m| m.0).find(video) {
                    self.offer_shape_of(first, cx);
                }
            }
        }
    }

    /// The first clip arrived: the film takes its size and its frames a second (8.1), unless the person chose others. A
    /// photograph and a sound say nothing about the film.
    pub fn offer_shape_of(&mut self, media: Id, cx: &mut Context<Self>) {
        let now = self.sequence().settings.clone();
        let is_video = self.project.media(media).is_some_and(|m| m.kind == vv_core::model::MediaKind::Video);
        if !is_video || self.first_format != (now.width, now.height, now.rate) {
            return;
        }
        let Some(mut want) = self.session.settings_for(media) else { return };
        let clip = (want.width, want.height, want.rate);
        (want.width, want.height, want.rate) = first_shape(want.width, want.height, want.rate);
        if (want.width, want.height, want.rate) == (now.width, now.height, now.rate) {
            return;
        }
        let like = match ((want.width, want.height) == (clip.0, clip.1), want.rate == clip.2) {
            (true, true) => "like its first clip",
            (false, _) => "in the shape of its first clip, which is smaller",
            (true, false) => "in the size of its first clip, which has fewer frames",
        };
        let text = format!("The film is now {}, {like}.", format_name(want.width, want.height, want.rate));
        let commands = vec![Command::SetSequenceSettings { id: self.project.active_sequence, settings: want }];
        if self.edit_all("Take the format of the first clip", commands, cx).is_some() {
            toast_with(Tone::Info, text, "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx);
        }
    }

    /// Jumps to the cut or marker before or after the playhead.
    pub fn go_to_edit(&mut self, forward: bool, cx: &mut Context<Self>) {
        let to = query::next_edit(self.sequence(), self.playhead(), forward);
        transport(cx).update(cx, |t, cx| t.seek(to, cx));
        cx.emit(crate::state::AppEvent::Reveal(to));
    }

    /// Opens the sequence inside a nested clip, or the source of a media clip in the browser.
    pub fn open_clip(&mut self, clip: Id, cx: &mut Context<Self>) {
        let Some((_, c)) = self.sequence().find_clip(clip) else { return };
        match c.content.clone() {
            Content::Sequence { sequence } => {
                self.edit(Command::SetActiveSequence { id: sequence }, cx);
                self.set_clips(vec![], cx);
            }
            Content::Media { media } => {
                self.selection.media = vec![media];
                cx.emit(crate::state::AppEvent::RevealMedia(vec![media]));
                cx.notify();
            }
            _ => {}
        }
    }

    /// Goes to the keyframe of the selected clips before or after the playhead.
    pub fn go_to_keyframe(&mut self, forward: bool, cx: &mut Context<Self>) {
        let at = self.playhead();
        let clips = self.selected_clips();
        let frames = key_frames(clips.iter().map(|(_, c)| &***c));
        match neighbour(&frames, at, forward) {
            Some(to) => {
                transport(cx).update(cx, |t, cx| t.seek(to, cx));
                cx.emit(crate::state::AppEvent::Reveal(to));
            }
            None if frames.is_empty() => toast(Tone::Info, "The selection has no keyframes.", cx),
            None => toast(Tone::Info, if forward { "There is no keyframe after this frame." } else { "There is no keyframe before this frame." }, cx),
        }
    }

    /// Makes a scene of the stretch from In to Out (6.11).
    pub fn new_scene(&mut self, cx: &mut Context<Self>) {
        let Some((start, end)) = self.marked() else {
            return toast(Tone::Info, "Mark In and Out to say where the scene begins and ends.", cx);
        };
        let s = self.sequence();
        let name = format!("Scene {}", s.scenes.len() + 1);
        self.edit(Command::AddScene { sequence: s.id, start, duration: end - start, name, chapter: None }, cx);
    }

    fn scene_here(&self, cx: &mut Context<Self>) -> Option<Id> {
        let id = self.sequence().scene_at(self.playhead()).map(|s| s.id);
        if id.is_none() {
            toast(Tone::Info, if self.sequence().scenes.is_empty() { "This film has no scenes yet." } else { "The playhead is not in a scene." }, cx);
        }
        id
    }

    /// Cuts the scene under the playhead in two.
    pub fn cut_scene(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.scene_here(cx) {
            self.edit(Command::SplitScene { id, frame: self.playhead() }, cx);
        }
    }

    /// Joins the scene under the playhead with the one after it.
    pub fn join_scenes(&mut self, cx: &mut Context<Self>) {
        if let Some(first) = self.scene_here(cx) {
            self.edit(Command::JoinScenes { first }, cx);
        }
    }

    /// Starts a chapter at the scene under the playhead.
    pub fn new_chapter(&mut self, cx: &mut Context<Self>) {
        if let Some(first_scene) = self.scene_here(cx) {
            self.edit(Command::AddChapter { sequence: self.project.active_sequence, name: String::new(), first_scene }, cx);
        }
    }

    // NEXT: a title of one clip with layers is made with `Command::AddTitle`. This one is a plain text clip, which is
    // a title of one layer, until the right side can type into a title of one clip.
    /// A title at the playhead with the cursor in its text, so that what is typed next becomes the title. A tool whose
    /// right side has no place for that text, such as Words, is left.
    pub fn add_title(&mut self, cx: &mut Context<Self>) {
        let text = ParamMap::from([("text".to_string(), Param::from("Title"))]);
        let first_new = self.project.next_id;
        self.add_generator("title", text, cx);
        if let Some(id) = self.selection.clips.first().copied().filter(|id| *id >= first_new) {
            if self.frame.tool.as_deref().is_some_and(|t| !matches!(t, "movement" | "settings")) {
                self.leave_tool(cx);
            }
            cx.defer(move |cx| crate::asks::inspector::type_over(id, cx));
        }
    }

    /// A layer whose effects change everything below it, as long as the selection or the standard length.
    pub fn add_adjustment(&mut self, cx: &mut Context<Self>) {
        let (a, b) = self.marked().unwrap_or_else(|| {
            let at = self.playhead();
            (at, at + self.sequence().settings.rate.frames(prefs::get(cx).still_seconds).max(1))
        });
        let mut clip = NewClip::new(Content::Adjustment, a);
        clip.name = "Adjustment".into();
        clip.duration = Some(b - a);
        self.add_on_top(clip, cx);
    }

    /// Holds the picture under the playhead for two seconds and moves the rest back.
    pub fn freeze(&mut self, cx: &mut Context<Self>) {
        let at = self.playhead();
        let s = self.sequence().clone();
        let picked = self.selected_clips().iter().find(|(t, c)| t.kind == TrackKind::Video && c.contains(at)).map(|(t, c)| (t.id, (*c).clone()));
        let found = picked.or_else(|| s.tracks_of(TrackKind::Video).rev().filter(|t| !t.locked).find_map(|t| Some((t.id, t.clip_at(at)?.clone()))));
        let Some((track, c)) = found.filter(|(_, c)| matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. })) else {
            return toast(Tone::Info, "Put the playhead over a video clip to hold its picture.", cx);
        };
        let rate = s.settings.rate;
        let clip = NewClip {
            content: c.content.clone(),
            name: format!("{} (freeze)", c.name),
            start: at,
            duration: Some(rate.frames(2.)),
            src_in: c.time_map(rate).at((at - c.start) as f64),
            params: c.params.clone(),
            transform: c.transform.clone(),
            blend: c.blend,
            speed: Some(Speed { freeze: true, ..Default::default() }),
            note: String::new(),
            made: None,
        };
        self.edit_all("Freeze frame", vec![Command::AddClip { track, clip: Box::new(clip), placement: Placement::Insert }], cx);
    }

    /// Closes the gaps on the selected track, or on every track.
    pub fn close_gaps(&mut self, cx: &mut Context<Self>) {
        let s = self.sequence();
        let want = self.selection.track;
        let list = s
            .tracks
            .iter()
            .filter(|t| !t.locked && t.kind != TrackKind::Caption && want.is_none_or(|w| w == t.id))
            .filter(|t| !query::gaps(t).is_empty())
            .map(|t| Command::CloseAllGaps { track: t.id });
        let list: Vec<Command> = list.collect();
        if list.is_empty() {
            return toast(Tone::Info, "There are no gaps to close.", cx);
        }
        self.edit_all("Close all gaps", list, cx);
    }

    /// The clip of several cameras at a frame that has a camera with this number and with a picture, and its first frame.
    fn camera_clip(&self, angle: usize, frame: i64) -> Option<(Id, i64)> {
        let seen = |a: &vv_core::model::Angle| self.project.media(a.media).is_none_or(|m| m.kind != vv_core::model::MediaKind::Audio);
        self.sequence().tracks_of(TrackKind::Video).rev().filter_map(|t| t.clip_at(frame)).find_map(|c| match &c.content {
            Content::Multicam { multicam, .. } => self.project.multicam(*multicam).filter(|m| m.angles.get(angle).is_some_and(seen)).map(|_| (c.id, c.start)),
            _ => None,
        })
    }

    /// Cuts the clip of several cameras to another camera, at the playhead or at a frame.
    pub fn switch_angle(&mut self, angle: usize, at: Option<i64>, cx: &mut Context<Self>) {
        let frame = at.unwrap_or_else(|| self.playhead());
        let playing = transport(cx).read(cx).playing;
        if let Some((clip, _)) = self.camera_clip(angle, frame) {
            // Two digits shortly after each other while it plays: the second corrects the first.
            let short = if playing { self.sequence().settings.rate.frames(0.4) } else { 0 };
            self.to_camera(camera_cut(self.sequence(), clip, frame, angle, short), "Cut to another camera", angle, playing, cx);
            self.hold_camera_at(frame, cx);
        }
    }

    /// Gives the part under the playhead another camera, without a cut (6.8).
    pub fn change_angle(&mut self, angle: usize, cx: &mut Context<Self>) {
        let playing = transport(cx).read(cx).playing;
        if let Some((clip, start)) = self.camera_clip(angle, self.playhead()) {
            self.to_camera(camera_cut(self.sequence(), clip, start, angle, 0), "Change the camera", angle, playing, cx);
        }
    }

    /// Of a selected camera clip the part that was just cut to is the selected one. Colour and the others work on it.
    fn hold_camera_at(&mut self, frame: i64, cx: &mut Context<Self>) {
        let camera = |c: &Clip| matches!(c.content, Content::Multicam { .. });
        let s = self.sequence();
        if !self.selection.clips.iter().any(|id| s.find_clip(*id).is_some_and(|(_, c)| camera(c))) {
            return;
        }
        let part = s.tracks_of(TrackKind::Video).rev().filter_map(|t| t.clip_at(frame)).find(|c| camera(c)).map(|c| c.id);
        if let Some(id) = part.filter(|id| self.selection.clips != [*id]) {
            self.set_clips(vec![id], cx);
        }
    }

    fn to_camera(&mut self, list: Vec<Command>, label: &str, angle: usize, playing: bool, cx: &mut Context<Self>) {
        match list.len() {
            // Nothing to say while the hand cuts by ear and eye.
            0 if playing => {}
            0 => toast(Tone::Info, format!("Camera {} is on here already.", angle + 1), cx),
            1 => _ = self.edit(list.into_iter().next().expect("one command"), cx),
            _ => _ = self.edit_all(label, list, cx),
        }
    }

    /// Whether anything that is selected may be changed.
    pub fn can_edit_selection(&self) -> bool {
        self.selection.clips.iter().any(|id| self.sequence().find_clip(*id).is_some_and(|(t, _)| self.unlocked(t.id)))
    }
}

/// Said wherever the loudness of a film is asked for that has none.
pub const NO_SOUND: &str = "This film has no sound";

/// Whether any clip of the film can be heard.
pub fn has_sound(q: &Sequence) -> bool {
    q.audible_tracks().any(|t| t.clips.iter().any(|c| c.enabled))
}

/// The file or the nested scene a clip sounds from, and how many seconds later in it. Of a camera clip it is the camera
/// that is heard. [`crate::waves::WaveStore`] has the waves of both.
pub fn sounds_from(p: &Project, c: &Clip) -> Option<(Id, f64)> {
    match c.content {
        Content::Media { media } => Some((media, 0.)),
        Content::Multicam { multicam, angle } => {
            let m = p.multicam(multicam)?;
            m.angles.get(m.audio_angle.unwrap_or(angle)).map(|a| (a.media, a.offset))
        }
        Content::Sequence { sequence } => Some((sequence, 0.)),
        _ => None,
    }
}

/// What a cut to a camera does: nothing where the part has it already, and no part shorter than `short` frames is left
/// behind. A cut that the next part only repeats moves that part's cut instead.
fn camera_cut(s: &Sequence, clip: Id, frame: i64, angle: usize, short: i64) -> Vec<Command> {
    let Some((track, c)) = s.find_clip(clip) else { return vec![] };
    let of = |c: &Clip| if let Content::Multicam { multicam, angle } = c.content { Some((multicam, angle)) } else { None };
    let Some((cameras, _)) = of(c).filter(|n| n.1 != angle) else { return vec![] };
    let alike = |x: &&Arc<Clip>| of(x) == Some((cameras, angle)) && x.effects == c.effects && x.transform == c.transform;
    let at = track.clips.iter().position(|x| x.id == clip).unwrap_or(0);
    let before = at.checked_sub(1).map(|i| &track.clips[i]).filter(|x| x.end() == c.start);
    let after = track.clips.get(at + 1).filter(|x| x.start == c.end());
    let first = before.is_some_and(|x| of(x).is_some_and(|x| x.0 == cameras)) && frame - c.start < short;
    if first && let Some(x) = before.filter(alike) {
        // Back to the camera before it, so the short part never was.
        return vec![Command::RemoveClips { ids: vec![clip], ripple: false, linked: false }, Command::Trim { id: x.id, edge: Edge::End, to: c.end(), ripple: false, linked: false }];
    }
    if !first && frame > c.start && after.filter(alike).is_some() {
        return vec![Command::Roll { left: clip, to: frame, linked: false }];
    }
    vec![Command::SwitchAngle { clip, frame: if first { c.start } else { frame }, angle }]
}

/// The open groups of the timeline after one group, or every group with `None`, was opened or folded. Before
/// anybody said which are open (`now` is `None`) all are folded, as the timeline is at rest.
pub fn groups_after(s: &Sequence, now: Option<&[String]>, group: Option<TrackRole>, open: bool) -> Vec<String> {
    let stays = |r: TrackRole| now.is_some_and(|n| n.iter().any(|k| k == r.key()));
    let there = s.groups().into_iter().map(|g| g.0);
    there.filter(|r| if group.is_none_or(|g| g == *r) { open } else { stays(*r) }).map(|r| r.key().to_string()).collect()
}

/// The frames at which these clips have a keyframe of any setting, in order.
pub fn key_frames<'a>(clips: impl Iterator<Item = &'a Clip>) -> Vec<i64> {
    let mut out = vec![];
    for c in clips {
        let maps = [&c.transform, &c.params, &c.audio.params].into_iter().chain(c.effects.iter().chain(&c.audio.effects).map(|e| &e.params));
        let maps = maps.chain(c.masks.iter().map(|m| &m.params));
        out.extend(maps.flat_map(|m| m.values()).flat_map(|q| q.keys.iter().map(|k| c.start + k.t)));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The frame of a sorted list that comes next after `at`, or the one before it.
pub fn neighbour(frames: &[i64], at: i64, forward: bool) -> Option<i64> {
    if forward { frames.iter().find(|f| **f > at).copied() } else { frames.iter().rev().find(|f| **f < at).copied() }
}

/// The clip that was copied last, with the film as it was then.
pub fn copied_clip(cx: &App) -> Option<(Arc<Project>, Id)> {
    let c = cx.try_global::<Clipboard>()?;
    Some((c.from.clone()?, *c.clips.last()?))
}

/// True when there are clips to paste.
pub fn can_paste(cx: &App) -> bool {
    cx.try_global::<Clipboard>().is_some_and(|c| !c.clips.is_empty())
}

/// The lowest picture track that is free from `start` to `end` with nothing on any track above it in that time.
pub fn free_above(s: &Sequence, start: i64, end: i64) -> Option<Id> {
    let mut found = None;
    for t in s.tracks_of(TrackKind::Video).rev() {
        if t.locked {
            continue;
        }
        // An empty track without a group of its own would turn from pictures into titles by this.
        if t.role.is_none() && t.clips.is_empty() && t.group() == TrackRole::Picture {
            continue;
        }
        if t.is_free(start, end, &[]) { found = Some(t.id) } else { break }
    }
    found
}

/// The lowest picture track that is free from `start` to `end` with no other picture above it. Titles and looks may lie
/// over it, and their tracks take no footage.
pub fn free_for_footage(s: &Sequence, start: i64, end: i64) -> Option<Id> {
    let own = s.tracks_of(TrackKind::Video).rev().filter(|t| !t.locked && t.group() == TrackRole::Picture);
    own.take_while(|t| t.is_free(start, end, &[])).last().map(|t| t.id)
}

/// Where a new track of a group goes among the tracks of its kind: pictures stay under the titles and the looks.
pub fn new_track_at(s: &Sequence, role: TrackRole) -> usize {
    let own: Vec<TrackRole> = s.tracks_of(role.kind()).map(|t| t.group()).collect();
    if role != TrackRole::Picture {
        return own.len();
    }
    own.iter().rposition(|r| *r == role).map_or(0, |i| i + 1)
}

/// The clip that a person means at `at` who has chosen none there: the highest picture. A look or a title that lies over it
/// and the music under it count only where there is no picture. On a cut of the pictures it is none.
fn shot_under(s: &Sequence, at: i64) -> Option<Id> {
    let tracks = || s.tracks_of(TrackKind::Video).rev().chain(s.tracks_of(TrackKind::Audio)).filter(|t| !t.locked);
    let under = |t: &vv_core::model::Track| t.clip_at(at).filter(|c| c.start < at).cloned();
    let picture = |t: &vv_core::model::Track, c: &Clip| vv_core::model::clip_role(t, c) == TrackRole::Picture;
    if let Some(c) = tracks().find_map(|t| under(t).filter(|c| picture(t, c))) {
        return Some(c.id);
    }
    let on_a_cut = tracks().any(|t| t.clips.iter().any(|c| (c.start == at || c.end() == at) && picture(t, c)));
    if on_a_cut { None } else { tracks().find_map(|t| under(t)).map(|c| c.id) }
}

/// The trims that cut the clips under `at`: the selected ones, or else the shot there with its sound.
pub fn trims_to(s: &Sequence, selected: &[Id], at: i64, edge: Edge, ripple: bool) -> Vec<Command> {
    let under = |c: &Clip| c.start < at && at < c.end();
    let mut ids: Vec<Id> = s.clips().filter(|(t, c)| !t.locked && selected.contains(&c.id) && under(c)).map(|(_, c)| c.id).collect();
    if ids.is_empty() {
        ids.extend(shot_under(s, at));
    }
    dedup_links(s, ids.into_iter().map(|id| Command::Trim { id, edge, to: at, ripple, linked: true }).collect())
}

/// Leaves one command per pair of linked clips, since a linked command already changes both.
fn dedup_links(s: &Sequence, list: Vec<Command>) -> Vec<Command> {
    let mut seen = vec![];
    list.into_iter()
        .filter(|c| {
            let (Command::Trim { id, .. } | Command::SetSpeed { id, .. }) = c else { return true };
            match s.find_clip(*id).and_then(|(_, c)| c.link) {
                Some(l) if seen.contains(&l) => false,
                Some(l) => {
                    seen.push(l);
                    true
                }
                None => true,
            }
        })
        .collect()
}

/// Transitions for the selected clips, or for the cut nearest to `at` within a second.
pub fn transitions_for(s: &Sequence, selected: &[Id], at: i64, kind: &str, duration: i64) -> Vec<Command> {
    let mut out: Vec<Command> = vec![];
    let mut add = |track: Id, left: Option<Id>, right: Option<Id>| {
        let t = s.track(track).unwrap();
        let taken = t.transitions.iter().any(|x| (left.is_some() && x.left == left) || (right.is_some() && x.right == right));
        let twice = out.iter().any(|c| matches!(c, Command::AddTransition { left: l, right: r, .. } if *l == left && *r == right));
        if !taken && !twice {
            let kind = if t.kind == TrackKind::Audio { "crossfade" } else { kind };
            out.push(Command::AddTransition { track, kind: kind.into(), left, right, duration, align: Align::Center, ease: None, params: ParamMap::new() });
        }
    };
    for t in s.tracks.iter().filter(|t| !t.locked && t.kind != TrackKind::Caption) {
        for (i, c) in t.clips.iter().enumerate().filter(|(_, c)| selected.contains(&c.id)) {
            let before = i.checked_sub(1).map(|i| &t.clips[i]).filter(|p| p.end() == c.start);
            let after = t.clips.get(i + 1).filter(|n| n.start == c.end());
            add(t.id, before.map(|p| p.id), Some(c.id));
            add(t.id, Some(c.id), after.map(|n| n.id));
        }
    }
    if selected.is_empty() {
        let near = s
            .tracks
            .iter()
            .filter(|t| !t.locked && t.kind == TrackKind::Video)
            .flat_map(|t| t.clips.windows(2).filter(|w| w[0].end() == w[1].start).map(move |w| (t.id, w[0].id, w[1].id, (w[1].start - at).abs())))
            .min_by_key(|x| x.3)
            .filter(|x| x.3 <= s.settings.rate.frames(1.));
        if let Some((t, l, r, _)) = near {
            add(t, Some(l), Some(r));
        }
    }
    out
}

/// Commands that place media one after another from `at`, and the frame where the last one ends.
pub fn placements(p: &Project, media: &[Id], place: Place, at: i64, still: f64, video: Option<Id>, audio: Option<Id>) -> (Vec<Command>, i64) {
    part_placements(p, &media.iter().map(|id| (*id, None)).collect::<Vec<_>>(), place, at, still, video, audio)
}

/// The same for stretches of files, in seconds of the file. `None` is the whole file. A photo has no stretch.
pub fn part_placements(
    p: &Project,
    media: &[(Id, Option<(f64, f64)>)],
    place: Place,
    at: i64,
    still: f64,
    video: Option<Id>,
    audio: Option<Id>,
) -> (Vec<Command>, i64) {
    let s = p.active();
    let rate = s.settings.rate;
    let mut at = match place {
        Place::Append => s.duration(),
        _ => at,
    };
    let length = |(id, part): &(Id, Option<(f64, f64)>)| -> i64 {
        let Some(m) = p.media(*id) else { return 0 };
        let seconds = match part {
            _ if m.kind == MediaKind::Image => still,
            Some((from, to)) => to - from,
            None if m.info.duration <= 0. => still,
            None => m.info.duration,
        };
        rate.frames(seconds).max(1)
    };
    let total: i64 = media.iter().map(length).sum();
    let mut out = vec![];
    let (mut video, mut audio) = (video, audio);
    if place == Place::OnTop {
        // Nothing that is there already may be covered, neither picture nor sound.
        let items: Vec<_> = media.iter().filter_map(|(id, _)| p.media(*id)).collect();
        let free_sound = || s.tracks_of(TrackKind::Audio).find(|t| !t.locked && t.is_free(at, at + total, &[])).map(|t| t.id);
        let mut next = p.next_id;
        let mut add = |kind| {
            let index = (kind == TrackKind::Video).then(|| new_track_at(s, TrackRole::Picture));
            out.push(Command::AddTrack { sequence: s.id, kind, name: None, index, role: None });
            next += 1;
            next - 1
        };
        if items.iter().any(|m| m.kind != MediaKind::Audio) {
            video = Some(free_for_footage(s, at, at + total).unwrap_or_else(|| add(TrackKind::Video)));
        }
        if items.iter().any(|m| m.info.has_audio) {
            audio = Some(free_sound().unwrap_or_else(|| add(TrackKind::Audio)));
        }
    }
    // After the last clip, sounds that come with pictures lie under them and not behind them: nothing else is in the way.
    let kinds = |sound: bool| media.iter().filter_map(|(id, _)| p.media(*id)).filter(move |m| (m.kind == MediaKind::Audio) == sound);
    let mut under = (at >= s.duration() && kinds(true).next().is_some() && kinds(false).next().is_some()).then(|| {
        let spoken = kinds(false).any(|m| m.info.has_audio);
        let free = s.tracks_of(TrackKind::Audio).filter(|t| !t.locked).map(|t| t.id);
        // The pictures may bring sound of their own, which takes the first track.
        let track = if spoken { free.filter(|t| Some(*t) != audio).nth(usize::from(audio.is_none())) } else { audio.or(free.into_iter().next()) };
        let track = track.unwrap_or_else(|| {
            out.push(Command::AddTrack { sequence: s.id, kind: TrackKind::Audio, name: None, index: None, role: None });
            p.next_id + out.len() as Id - 1
        });
        (at, track)
    });
    let placement = if place == Place::Insert && under.is_none() { Placement::Insert } else { Placement::Overwrite };
    for one @ (id, part) in media {
        let Some(m) = p.media(*id) else { continue };
        let (start, audio) = match &mut under {
            Some((next, track)) if m.kind == MediaKind::Audio => {
                *next += length(one);
                (*next - length(one), Some(*track))
            }
            _ => {
                at += length(one);
                (at - length(one), audio)
            }
        };
        let photo = m.kind == MediaKind::Image;
        let src_out = if photo { Some(still) } else { part.map(|p| p.1) };
        let src_in = part.filter(|_| !photo).map_or(0., |p| p.0);
        out.push(Command::AddMediaClip { media: *id, video_track: video, audio_track: audio, start, src_in, src_out, placement });
    }
    (out, at)
}

/// New clips like the old ones, for clips that are gone from the project. They land around `at` as they lay before.
fn rebuild(from: &Project, ids: &[Id], s: &Sequence, at: i64, placement: Placement) -> Vec<Command> {
    let clips: Vec<_> = ids.iter().filter_map(|id| from.find_clip(*id)).collect();
    let first = clips.iter().map(|(_, _, c)| c.start).min().unwrap_or(0);
    clips
        .iter()
        .filter_map(|(_, t, c)| {
            let track = s.track(t.id).or_else(|| s.tracks_of(t.kind).next())?.id;
            let clip = NewClip {
                content: c.content.clone(),
                name: c.name.clone(),
                start: at + c.start - first,
                duration: Some(c.duration),
                src_in: c.src_in,
                params: c.params.clone(),
                transform: c.transform.clone(),
                blend: c.blend,
                speed: Some(c.speed.clone()),
                note: c.note.clone(),
                made: c.made.clone(),
            };
            Some(Command::AddClip { track, clip: Box::new(clip), placement })
        })
        .collect()
}

/// Gives rebuilt clips the effects, sound settings, labels and links of the old ones.
fn dress(from: &Project, ids: &[Id], made: &[Id], after: &Project) -> Vec<Command> {
    use vv_core::edit::Target;
    let mut out = vec![];
    let old: Vec<&Arc<Clip>> = ids.iter().filter_map(|id| from.find_clip(*id)).map(|(_, _, c)| c).collect();
    let made: Vec<Id> = made.iter().copied().filter(|id| after.find_clip(*id).is_some()).collect();
    let param = |clip: Id, path: String, p: &Param, out: &mut Vec<Command>| {
        out.push(Command::SetParam { clip, path: path.clone(), value: p.value.clone() });
        for k in &p.keys {
            out.push(Command::SetKey { clip, path: path.clone(), frame: k.t, value: k.v.clone(), ease: Some(k.ease) });
        }
        if p.expr.is_some() {
            out.push(Command::SetExpression { clip, path, expression: p.expr.clone() });
        }
    };
    for (c, id) in old.iter().zip(&made) {
        for (key, p) in &c.audio.params {
            param(*id, format!("audio.{key}"), p, &mut out);
        }
        for e in &c.effects {
            out.push(Command::AddEffect { target: Target::Clip { id: *id }, kind: e.kind.clone(), params: e.params.clone(), index: None });
        }
        let patch =
            ClipPatch { enabled: Some(c.enabled), label: Some(c.label), three_d: Some(c.three_d), motion_blur: Some(c.motion_blur), ..Default::default() };
        out.push(Command::UpdateClips { ids: vec![*id], patch: Box::new(patch) });
    }
    let mut links: Vec<Id> = old.iter().filter_map(|c| c.link).collect();
    links.sort_unstable();
    links.dedup();
    for l in links {
        let pair: Vec<Id> = old.iter().zip(&made).filter(|(c, _)| c.link == Some(l)).map(|(_, id)| *id).collect();
        if pair.len() > 1 {
            out.push(Command::Link { ids: pair });
        }
    }
    out
}

/// The normal name of a speed: "2x", "50%", "Backwards".
pub fn speed_name(s: &Speed) -> Option<String> {
    if s.freeze {
        return Some("Freeze".into());
    }
    if s.ramp.as_ref().is_some_and(|r| !r.keys.is_empty()) {
        return Some("Ramp".into());
    }
    let n = if s.rate > 1. { format!("{}x", crate::ui::show_number(s.rate, 2)) } else { format!("{}%", crate::ui::show_number(s.rate * 100., 1)) };
    match (s.reverse, (s.rate - 1.).abs() < 1e-6) {
        (true, true) => Some("Backwards".into()),
        (true, false) => Some(format!("Backwards {n}")),
        (false, false) => Some(n),
        _ => None,
    }
}

/// The format a new film takes from its first clip: the shape and the rate of the clip, but at least 1080 on the short
/// side and at least 24 frames a second, so that an old or a small clip does not make a poor film. A rate that is too low
/// is multiplied by a whole number, so that each picture of the clip stays equally long.
pub fn first_shape(width: u32, height: u32, rate: Rate) -> (u32, u32, Rate) {
    const SHORT: u32 = 1080;
    let short = width.min(height).max(1);
    let grown = |n: u32| if n == short { SHORT } else { (f64::from(n) * f64::from(SHORT) / f64::from(short) / 2.).round() as u32 * 2 };
    let (w, h) = if short < SHORT { (grown(width), grown(height)) } else { (width, height) };
    // 23.976 counts as 24.
    let times = (23.9 / rate.fps().max(0.1)).ceil().max(1.) as u32;
    (w, h, if times > 1 { Rate::new(rate.num * times, rate.den) } else { rate })
}

/// "1920 × 1080, 25 fps".
pub fn format_name(width: u32, height: u32, rate: Rate) -> String {
    format!("{width} \u{d7} {height}, {} fps", crate::ui::show_number(rate.fps(), 3))
}

/// The clips that an edit made, the pictures last: of a picture and its own sound the last one is what the right side shows.
pub fn made_clips(created: Vec<Id>, s: &Sequence) -> Vec<Id> {
    let mut made: Vec<(bool, Id)> = created.into_iter().filter_map(|id| Some((s.find_clip(id)?.0.kind == TrackKind::Video, id))).collect();
    made.sort_by_key(|m| m.0);
    made.into_iter().map(|m| m.1).collect()
}

/// What History calls the step that adds something the clip draws itself.
fn made_label(kind: &str) -> &'static str {
    if kind == "title" { "Add title" } else { "Add clip" }
}

/// Adds effects to a clip as its last ones. Where the effects of a clip are a graph its row does not show, so they become the
/// last steps of the graph.
pub fn add_effects<'a>(s: &Sequence, clip: Id, sound: bool, row: impl Iterator<Item = (&'a String, &'a ParamMap)>) -> Vec<Command> {
    let graph = s.find_clip(clip).and_then(|(_, c)| c.graph.as_deref()).filter(|_| !sound);
    let Some(mut g) = graph.cloned() else {
        let target = if sound { Target::ClipAudio { id: clip } } else { Target::Clip { id: clip } };
        return row.map(|(kind, params)| Command::AddEffect { target: target.clone(), kind: kind.clone(), params: params.clone(), index: None }).collect();
    };
    for (kind, params) in row {
        let id = g.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        let last = g.nodes.iter().find(|n| n.id == g.output);
        let (at, input) = (last.map_or([0., 0.], |n| n.position), last.map(|n| n.id));
        g.nodes.push(Node { id, kind: NodeKind::Effect(kind.clone()), params: params.clone(), inputs: vec![input], position: [at[0] + 200., at[1]] });
        g.output = id;
    }
    vec![Command::SetGraph { clip, graph: Some(g.into()) }]
}

#[cfg(test)]
mod tests {
    use vv_core::model::{MediaInfo, MediaItem};
    use vv_core::ops;

    use super::*;

    #[test]
    fn a_new_film_takes_the_shape_of_its_first_clip_but_is_never_poor() {
        let of = |w, h, num, den| {
            let (w, h, r) = first_shape(w, h, Rate::new(num, den));
            (w, h, (r.fps() * 1000.).round() as i64)
        };
        assert_eq!(of(320, 240, 25, 2), (1440, 1080, 25_000), "small and slow");
        assert_eq!(of(1920, 1080, 24, 1), (1920, 1080, 24_000));
        assert_eq!(of(3840, 2160, 24_000, 1001), (3840, 2160, 23_976), "23.976 stays");
        assert_eq!(of(720, 1280, 10, 1), (1080, 1920, 30_000), "upright, and each picture three times");
        assert_eq!(of(1280, 720, 60, 1), (1920, 1080, 60_000));
    }

    #[test]
    fn a_cut_to_a_camera_leaves_no_slivers() {
        let (mut p, [a, ..]) = project();
        let angles = (0..3).map(|i| vv_core::model::Angle { name: format!("{i}"), media: 900, offset: 0., sure: None }).collect();
        let cam = ops::apply(&mut p, &Command::AddMulticam { name: "Stage".into(), angles, audio_angle: None }).unwrap().created[0];
        let q = Arc::make_mut(&mut p.sequences[0]);
        let t = q.tracks.iter_mut().find(|t| t.clips.first().is_some_and(|c| c.id == a)).unwrap();
        Arc::make_mut(&mut Arc::make_mut(t).clips[0]).content = Content::Multicam { multicam: cam, angle: 0 };
        // The camera that is heard gives the sound, as much later as it was put in step.
        let of = |heard| {
            let mut p = p.clone();
            let m = Arc::make_mut(&mut p.multicams[0]);
            (m.angles[1].offset, m.audio_angle) = (2.5, heard);
            let c = p.active().clips().next().unwrap().1.clone();
            (sounds_from(&p, &c).unwrap(), (m_of(&p, 0), m_of(&p, 1)))
        };
        fn m_of(p: &Project, i: usize) -> Id {
            p.multicams[0].angles[i].media
        }
        let ((own, late), (first, _)) = of(None);
        assert_eq!((own, late), (first, p.multicams[0].angles[0].offset));
        let ((other, late), (_, second)) = of(Some(1));
        assert_eq!((other, late), (second, 2.5));
        let parts = |p: &Project| {
            let c = p.active().tracks.iter().flat_map(|t| &t.clips);
            c.filter_map(|c| if let Content::Multicam { angle, .. } = c.content { Some((c.id, c.start, c.end(), angle)) } else { None }).collect::<Vec<_>>()
        };
        let cut = |p: &mut Project, frame, angle, short| {
            let id = parts(p).iter().find(|c| (c.1..c.2).contains(&frame)).unwrap().0;
            let list = camera_cut(p.active(), id, frame, angle, short);
            list.iter().for_each(|c| _ = ops::apply(p, c).unwrap());
            parts(p).iter().map(|c| (c.1, c.2, c.3)).collect::<Vec<_>>()
        };
        assert_eq!(cut(&mut p, 20, 0, 10), [(0, 50, 0)], "the camera is on already");
        assert_eq!(cut(&mut p, 20, 1, 10), [(0, 20, 0), (20, 50, 1)]);
        assert_eq!(cut(&mut p, 24, 2, 10), [(0, 20, 0), (20, 50, 2)], "the second digit corrects the first");
        assert_eq!(cut(&mut p, 24, 0, 10), [(0, 50, 0)], "and one back takes the cut away");
        cut(&mut p, 20, 1, 0);
        assert_eq!(cut(&mut p, 24, 2, 0), [(0, 20, 0), (20, 24, 1), (24, 50, 2)], "at rest a short part is meant");
        assert_eq!(cut(&mut p, 10, 1, 10), [(0, 10, 0), (10, 24, 1), (24, 50, 2)], "the next cut comes earlier");
    }

    #[test]
    fn history_says_that_a_title_was_added() {
        assert_eq!((made_label("title"), made_label("solid")), ("Add title", "Add clip"));
    }

    /// V1: 0..50, 50..100. V2: 60..90. Media 900 is a film of four seconds and 901 a photo.
    fn project() -> (Project, [Id; 3]) {
        let mut p = Project::new("Test");
        let item = |id: Id, kind, seconds| MediaItem {
            id,
            name: "Item".into(),
            path: "/none".into(),
            kind,
            info: MediaInfo { duration: seconds, width: 1920, height: 1080, ..Default::default() },
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: None,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        };
        p.media = vec![Arc::new(item(900, MediaKind::Video, 4.)), Arc::new(item(901, MediaKind::Image, 0.))];
        p.next_id = 1000;
        let tracks: Vec<Id> = p.active().tracks_of(TrackKind::Video).map(|t| t.id).collect();
        let mut ids = vec![];
        for (track, start, long) in [(0, 0, 50), (0, 50, 50), (1, 60, 30)] {
            let clip = NewClip { duration: Some(long), ..NewClip::new(Content::Generator { kind: "solid".into() }, start) };
            let made = ops::apply(&mut p, &Command::AddClip { track: tracks[track], clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
            ids.push(made.created[0]);
        }
        (p, [ids[0], ids[1], ids[2]])
    }

    #[test]
    fn the_picture_of_what_was_placed_counts_before_its_sound() {
        let (mut p, _) = project();
        let mut film = (*p.media[0]).clone();
        (film.info.has_video, film.info.has_audio) = (true, true);
        p.media[0] = Arc::new(film);
        let (list, _) = part_placements(&p, &[(900, None)], Place::OnTop, 200, 3., None, None);
        let made: Vec<Id> = list.iter().flat_map(|c| ops::apply(&mut p, c).unwrap().created).collect();
        let both = made_clips(made, p.active());
        assert_eq!(both.len(), 2);
        assert_eq!(p.active().find_clip(both[1]).unwrap().0.kind, TrackKind::Video, "the last one is what the right side shows");
    }

    #[test]
    fn trimming_without_a_selection_takes_the_top_clip() {
        let (p, [_, b, top]) = project();
        let id = |c: &[Command]| c.iter().map(|c| if let Command::Trim { id, .. } = c { *id } else { 0 }).collect::<Vec<_>>();
        assert_eq!(id(&trims_to(p.active(), &[], 70, Edge::Start, false)), [top]);
        assert_eq!(id(&trims_to(p.active(), &[b], 70, Edge::Start, false)), [b]);
        assert!(trims_to(p.active(), &[], 50, Edge::Start, false).is_empty(), "a cut has nothing to trim");
    }

    #[test]
    fn transitions_go_on_the_nearest_cut_once() {
        let (mut p, [a, b, _]) = project();
        let list = transitions_for(p.active(), &[], 58, "cross_dissolve", 12);
        assert!(matches!(&list[..], [Command::AddTransition { left: Some(l), right: Some(r), .. }] if *l == a && *r == b));
        assert_eq!(transitions_for(p.active(), &[a, b], 0, "cross_dissolve", 12).len(), 3, "start, cut and end");
        assert!(transitions_for(p.active(), &[], 5_000, "cross_dissolve", 12).is_empty());
        ops::apply(&mut p, &list[0]).unwrap();
        assert!(transitions_for(p.active(), &[], 58, "cross_dissolve", 12).is_empty(), "the cut has one already");
    }

    #[test]
    fn a_free_track_has_nothing_over_it() {
        let (p, _) = project();
        let tracks: Vec<Id> = p.active().tracks_of(TrackKind::Video).map(|t| t.id).collect();
        assert_eq!(free_above(p.active(), 200, 300), Some(tracks[0]));
        assert_eq!(free_above(p.active(), 0, 40), Some(tracks[1]));
        assert_eq!(free_above(p.active(), 70, 80), None);
    }

    #[test]
    fn a_look_over_the_film_is_not_what_is_cut() {
        let (mut p, [a, _, c]) = project();
        let mut look = vv_core::model::Track::new(800, TrackKind::Video, "Looks");
        look.role = Some(TrackRole::Look);
        look.clips = vec![Clip::new(801, "Film look", Content::Adjustment, 0, 5_000).into()];
        Arc::make_mut(&mut p.sequences[0]).tracks.push(look.into());
        assert_eq!(shot_under(p.active(), 20), Some(a));
        assert_eq!(shot_under(p.active(), 70), Some(c), "the highest picture");
        assert_eq!(shot_under(p.active(), 50), None, "a cut");
        assert_eq!(shot_under(p.active(), 2_000), Some(801), "nothing else is there");
    }

    #[test]
    fn on_a_cut_the_music_is_not_trimmed() {
        let (mut p, _) = project();
        let s = Arc::make_mut(&mut p.sequences[0]);
        let t = s.tracks.iter_mut().find(|t| t.kind == TrackKind::Audio).unwrap();
        Arc::make_mut(t).clips = vec![Clip::new(900, "Song", Content::Null, 0, 5_000).into()];
        let cut = p.active().tracks_of(TrackKind::Video).flat_map(|t| &t.clips).map(|c| c.end()).max().unwrap();
        assert!(trims_to(p.active(), &[], cut, Edge::End, true).is_empty());
        assert!(matches!(&trims_to(p.active(), &[], cut + 5, Edge::End, true)[..], [Command::Trim { id: 900, .. }]), "past the pictures it is the song");
        assert_eq!(trims_to(p.active(), &[900], cut, Edge::End, true).len(), 1, "a chosen song is trimmed");
    }

    #[test]
    fn a_title_leaves_an_empty_track_for_pictures_alone() {
        // A film from before the groups: its tracks have no role.
        let mut p = Project::new("Old");
        let s = Arc::make_mut(&mut p.sequences[0]);
        s.tracks.retain(|t| t.kind == TrackKind::Video);
        for t in &mut s.tracks {
            let t = Arc::make_mut(t);
            (t.role, t.name) = (None, "V".into());
        }
        assert!(!s.tracks.is_empty());
        assert_eq!(free_above(p.active(), 0, 50), None, "it comes to a new track, and the empty one stays with the pictures");
    }

    #[test]
    fn footage_stays_under_the_titles_and_off_their_tracks() {
        let (mut p, _) = project();
        let sequence = p.active_sequence;
        let titles = ops::apply(&mut p, &Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: Some(TrackRole::Title) }).unwrap().first();
        for _ in 0..3 {
            let (list, _) = placements(&p, &[900], Place::OnTop, 10, 3., None, None);
            list.iter().for_each(|c| _ = ops::apply(&mut p, c).unwrap());
        }
        let s = p.active();
        assert!(s.track(titles).unwrap().clips.is_empty());
        assert_eq!(s.tracks_of(TrackKind::Video).last().unwrap().id, titles, "the new tracks lie under it");
        assert_eq!(new_track_at(s, TrackRole::Title), s.tracks_of(TrackKind::Video).count());
    }

    #[test]
    fn media_lands_one_after_another() {
        let (mut p, _) = project();
        let rate = p.active().settings.rate;
        let (list, end) = placements(&p, &[900, 901], Place::Append, 7, 3., None, None);
        assert_eq!(end, 100 + rate.frames(4.) + rate.frames(3.));
        for c in &list {
            ops::apply(&mut p, c).unwrap();
        }
        assert_eq!(p.active().duration(), end);
        let (list, _) = placements(&p, &[901], Place::OnTop, 70, 3., None, None);
        assert!(matches!(list[0], Command::AddTrack { .. }), "no track is free there, so there is a new one");
        for c in &list {
            ops::apply(&mut p, c).unwrap();
        }
        assert_eq!(p.active().tracks_of(TrackKind::Video).last().unwrap().clips.len(), 1);
    }

    #[test]
    fn sounds_that_come_with_pictures_lie_under_them() {
        for spoken in [false, true] {
            let (mut p, _) = project();
            let end = p.active().duration();
            Arc::make_mut(&mut p.media[0]).info.has_audio = spoken;
            for (id, name) in [(902, "music"), (903, "wind")] {
                let mut m = (*p.media[0]).clone();
                (m.id, m.name, m.kind) = (id, name.into(), MediaKind::Audio);
                (m.info.has_audio, m.info.has_video) = (true, false);
                p.media.push(Arc::new(m));
            }
            let (list, _) = placements(&p, &[902, 900, 901, 903], Place::Append, 0, 3., None, None);
            list.iter().for_each(|c| _ = ops::apply(&mut p, c).unwrap());
            let start = |id: Id| p.active().clips().find(|(_, c)| c.content == Content::Media { media: id }).map(|(_, c)| c.start).unwrap();
            assert_eq!((start(900), start(902)), (end, end), "the music begins with the first picture");
            assert_eq!(start(901), start(900) + p.active().settings.rate.frames(4.), "no hole between the pictures");
            assert_eq!(start(903), start(902) + p.active().settings.rate.frames(4.), "the second sound follows the first");
            let made = 4 + usize::from(spoken);
            assert_eq!(p.active().clips().filter(|(_, c)| c.start >= end).count(), made, "nothing was covered");
        }
    }

    #[test]
    fn a_new_track_covers_neither_picture_nor_sound() {
        let (mut p, _) = project();
        Arc::make_mut(&mut p.media[0]).info.has_audio = true;
        for _ in 0..4 {
            let before = p.active().clips().count();
            let (list, _) = placements(&p, &[900], Place::OnTop, 10, 3., None, None);
            for c in &list {
                ops::apply(&mut p, c).unwrap();
            }
            assert_eq!(p.active().clips().count(), before + 2);
            assert!(p.active().clips().all(|(_, c)| c.duration >= 30), "nothing was cut");
        }
    }

    #[test]
    fn rebuilt_clips_are_like_the_old_ones() {
        let (mut p, [a, _, top]) = project();
        ops::apply(&mut p, &Command::UpdateClips { ids: vec![top], patch: Box::new(ClipPatch { label: Some(4), ..Default::default() }) }).unwrap();
        let from = p.clone();
        let list = rebuild(&from, &[a, top], p.active(), 300, Placement::Overwrite);
        let made: Vec<Id> = list.iter().flat_map(|c| ops::apply(&mut p, c).unwrap().created).collect();
        for c in dress(&from, &[a, top], &made, &p.clone()) {
            ops::apply(&mut p, &c).unwrap();
        }
        let s = p.active();
        assert_eq!(s.find_clip(made[0]).unwrap().1.start, 300);
        assert_eq!((s.find_clip(made[1]).unwrap().1.start, s.find_clip(made[1]).unwrap().1.label), (360, 4));
    }

    #[test]
    fn groups_open_and_fold_one_by_one_or_all() {
        let (mut p, _) = project();
        let sequence = p.active_sequence;
        for role in [TrackRole::Voice, TrackRole::Music] {
            ops::apply(&mut p, &Command::AddTrack { sequence, kind: role.kind(), name: None, index: None, role: Some(role) }).unwrap();
        }
        let s = p.active();
        let there: Vec<&str> = s.groups().iter().map(|g| g.0.key()).collect();
        assert!(there.contains(&"picture") && there.contains(&"voice") && there.contains(&"music"), "{there:?}");
        assert_eq!(groups_after(s, None, Some(TrackRole::Voice), true), ["voice"], "at rest all are folded");
        let open = groups_after(s, Some(&["voice".to_string()]), Some(TrackRole::Picture), true);
        assert_eq!(open, ["picture", "voice"], "in the order of the timeline");
        assert_eq!(groups_after(s, Some(&open), Some(TrackRole::Voice), false), ["picture"]);
        assert_eq!(groups_after(s, Some(&open), None, true), there);
        assert!(groups_after(s, Some(&open), None, false).is_empty());
        assert!(groups_after(s, None, Some(TrackRole::Look), true).is_empty(), "a group without a track is not there");
    }

    #[test]
    fn the_keyframe_before_and_the_next_one() {
        let (p, [a, b, _]) = project();
        let s = p.active();
        let keyed = |id: Id, frames: &[i64]| {
            let mut c = (**s.find_clip(id).unwrap().1).clone();
            let mut opacity = Param::from(1.);
            opacity.keys = frames.iter().map(|t| vv_core::Key { t: *t, v: 0.5.into(), ease: Default::default() }).collect();
            c.transform.insert("opacity".into(), opacity);
            c
        };
        let clips = [keyed(a, &[10, 30]), keyed(b, &[5])];
        let frames = key_frames(clips.iter());
        assert_eq!(frames, [10, 30, 55], "counted from the start of the film");
        assert_eq!((neighbour(&frames, 30, true), neighbour(&frames, 30, false)), (Some(55), Some(10)));
        assert_eq!((neighbour(&frames, 55, true), neighbour(&frames, 10, false)), (None, None));
        assert!(key_frames([&**s.find_clip(a).unwrap().1].into_iter()).is_empty());
    }

    #[test]
    fn speeds_have_short_names() {
        let s = |rate, reverse| Speed { rate, reverse, ..Default::default() };
        assert_eq!(speed_name(&s(1., false)), None);
        assert_eq!(speed_name(&s(2., false)).unwrap(), "2x");
        assert_eq!(speed_name(&s(0.5, true)).unwrap(), "Backwards 50%");
        assert_eq!(speed_name(&s(1., true)).unwrap(), "Backwards");
    }
}
