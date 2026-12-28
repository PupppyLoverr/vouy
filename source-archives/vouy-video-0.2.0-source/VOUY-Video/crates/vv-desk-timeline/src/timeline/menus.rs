//! The right-click menus of the timeline (`docs/design.md`, 5.10).

use gpui::{App, SharedString, Window};
use gpui::{Pixels, Point};
use vv_core::edit::TrackPatch;
use vv_core::model::{Align, Clip, Content, Track, TrackKind, TrackRole};
use vv_core::{Command, Id, registry};

use super::heads::{patch, turn};
use super::lanes::has_text;
use crate::files;
use crate::forms::{self, Fields};
use crate::state::{AppEvent, app, transport};
use crate::ui::{Item, Place, command_item, item, open_menu, submenu};

/// Command ids as menu items. `-` is a line.
fn list(ids: &[&'static str], cx: &App) -> Vec<Item> {
    ids.iter().map(|id| if *id == "-" { Item::Line } else { command_item(id, cx) }).collect()
}

/// The commands that add a track of each group, in the order of the groups.
const ADD: [&str; 7] =
    ["timeline.add_captions", "timeline.add_title", "timeline.add_look", "timeline.add_video", "timeline.add_voice", "timeline.add_music", "timeline.add_audio"];

fn timeline_items(cx: &App) -> Vec<Item> {
    let mut items = list(&["group.open_all", "group.fold_all", "timeline.used_here", "-"], cx);
    items.push(submenu("Add a track", Some("plus"), list(&ADD, cx)));
    items.extend(list(&["timeline.taller", "timeline.lower", "-", "timeline.snap", "timeline.link", "timeline.follow", "timeline.thumbnails", "timeline.waveforms"], cx));
    items
}

/// The menu of the timeline: a click on the corner, or a right click where no clip is.
pub fn timeline(place: Place, window: &mut Window, cx: &mut App) {
    open_menu(place, timeline_items(cx), window, cx);
}

/// A right click on the name of a group.
pub fn group(place: Place, role: TrackRole, window: &mut Window, cx: &mut App) {
    let open = app(cx).read(cx).frame.groups.iter().flatten().any(|k| k == role.key());
    // The keys of these two work on the group under the pointer, which is the one that was clicked.
    let (command, name, icon) = if open { ("group.fold", "Fold the group", "chevron-right") } else { ("group.open", "Open the group", "chevron-down") };
    let mut items: Vec<Item> = vec![item(name, move |_, cx| turn(role, cx)).icon(icon).keys(crate::keymap::label(command, cx).unwrap_or_default()).into()];
    items.push(Item::Line);
    items.extend(timeline_items(cx));
    open_menu(place, items, window, cx);
}

/// A right click on a free place of the lanes. `gap` is the track and a frame when a clip follows there.
pub fn empty(at: Point<Pixels>, gap: Option<(Id, i64)>, window: &mut Window, cx: &mut App) {
    let mut items = vec![];
    if let Some((track, frame)) = gap {
        let close = move |_: &mut Window, cx: &mut App| app(cx).update(cx, |s, cx| _ = s.edit(Command::CloseGap { track, frame }, cx));
        items.push(item("Close this gap", close).icon("arrow-bar-to-left").into());
        items.extend(list(&["clip.close_gaps"], cx));
    }
    items.extend(list(&["edit.paste", "edit.paste_insert", "-"], cx));
    items.extend(timeline_items(cx));
    open_menu(Place::At(at), items, window, cx);
}

/// Opening what a clip is made of, as far as it has something inside.
fn inside(id: Id, c: &Clip, cx: &App) -> Vec<Item> {
    let state = app(cx).read(cx);
    let mut items: Vec<Item> = vec![];
    match &c.content {
        Content::Media { media } => {
            let media = *media;
            if state.session.is_offline(media) {
                items.push(item("Find the file again", move |window, cx| files::relink(media, window, cx)).icon("link").into());
            }
            let show = move |_: &mut Window, cx: &mut App| {
                app(cx).update(cx, |s, cx| {
                    s.select_media(vec![media], cx);
                    cx.emit(AppEvent::RevealMedia(vec![media]));
                })
            };
            items.push(item("Show in the footage", show).icon("folder").into());
            items.push(command_item("clip.swap", cx));
        }
        Content::Sequence { .. } => {
            let title = state.project.title_of(c).is_some();
            if title {
                items.push(item("Edit text", move |window, cx| edit_words(id, window, cx)).icon("pencil").into());
            }
            if !title {
                items.push(item("Open the nested clip", move |_, cx| app(cx).update(cx, |s, cx| s.open_clip(id, cx))).icon("stack").into());
            }
            // Its parts are selected, so that they can be moved or changed at once.
            let apart = move |_: &mut Window, cx: &mut App| {
                app(cx).update(cx, |s, cx| {
                    if let Some(o) = s.edit(Command::Unnest { clip: id }, cx) {
                        let q = s.sequence().clone();
                        s.set_clips(o.created.into_iter().filter(|id| q.find_clip(*id).is_some()).collect(), cx);
                    }
                })
            };
            items.push(item("Take apart", apart).icon("layers").into());
        }
        content if has_text(content) => items.push(item("Edit text", move |window, cx| edit_words(id, window, cx)).icon("pencil").into()),
        _ => {}
    }
    items
}

/// The tools of the right side, in the same order (3.8).
fn tools(c: &Clip) -> Vec<&'static str> {
    let before = match c.content {
        Content::Caption { .. } => Some("open.words"),
        Content::Multicam { .. } => Some("open.cameras"),
        _ => None,
    };
    std::iter::once("open.settings").chain(before).chain(["workspace.colour", "workspace.sound", "workspace.motion", "open.masks", "open.effects"]).collect()
}

pub fn clip(at: Point<Pixels>, id: Id, window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx).sequence().clone();
    let Some((track, c)) = s.find_clip(id).map(|(t, c)| (t.clone(), c.clone())) else { return };
    let mut items = list(&["edit.cut", "edit.copy", "edit.paste_attributes", "edit.duplicate", "edit.delete", "edit.ripple_delete", "-"], cx);
    items.extend(inside(id, &c, cx));
    items.extend(list(&["edit.rename", "clip.enable", "-"], cx));
    if track.kind != TrackKind::Caption {
        items.extend(list(&["clip.speed", "clip.reverse", "clip.freeze"], cx));
    }
    items.push(item("Set the length", move |window, cx| files::set_length(id, window, cx)).icon("clock").into());
    items.extend(list(&["clip.transition", "-"], cx));
    items.push(submenu("Link and group", Some("link"), list(&["clip.link", "clip.unlink", "clip.group", "clip.ungroup", "clip.nest", "cameras.make"], cx)));
    items.push(Item::Line);
    items.extend(list(&tools(&c), cx));
    open_menu(Place::At(at), items, window, cx);
}

/// Where a track of its kind goes when it moves up or down in the list of all of them, within its group.
fn neighbours(s: &vv_core::model::Sequence, t: &Track) -> (Option<usize>, Option<usize>) {
    let role = t.group();
    let same: Vec<(Id, TrackRole)> = s.tracks_of(t.kind).map(|t| (t.id, t.group())).collect();
    let at = same.iter().position(|o| o.0 == t.id).unwrap_or(0);
    let after = same.iter().enumerate().skip(at + 1).find(|(_, o)| o.1 == role).map(|(i, _)| i);
    let before = same[..at].iter().rposition(|o| o.1 == role);
    // Pictures count from the bottom, sound from the top.
    if t.kind == TrackKind::Audio { (before, after) } else { (after, before) }
}

/// What can be done with a track, by a right click on its name.
fn track_items(track: Id, cx: &App) -> Vec<Item> {
    let state = app(cx).read(cx);
    let s = state.sequence().clone();
    let Some(own) = s.track(track).cloned() else { return vec![] };
    let (up, down) = neighbours(&s, &own);
    let go = |label: &'static str, icon: &'static str, to: Option<usize>, end: &'static str| -> Item {
        let run = move |_: &mut Window, cx: &mut App| {
            if let Some(index) = to {
                app(cx).update(cx, |s, cx| _ = s.edit(Command::MoveTrack { id: track, index }, cx))
            }
        };
        item(label, run).icon(icon).off(to.is_none().then(|| SharedString::from(end))).into()
    };
    let change = |label: &'static str, on: bool, says: &'static str, p: TrackPatch| -> Item { item(label, move |_, cx| patch(track, says, p.clone(), cx)).checked(on).into() };
    let mut items: Vec<Item> = vec![item("Rename", move |window, cx| super::name_track(track, window, cx)).icon("pencil").into()];
    if own.kind == TrackKind::Audio {
        items.push(change("Mute", own.muted, "Mute track", TrackPatch { muted: Some(!own.muted), ..Default::default() }));
        items.push(change("Solo", own.solo, "Solo track", TrackPatch { solo: Some(!own.solo), ..Default::default() }));
    } else {
        items.push(change("Hide", own.hidden, "Hide track", TrackPatch { hidden: Some(!own.hidden), ..Default::default() }));
    }
    items.push(change("Lock", own.locked, "Lock track", TrackPatch { locked: Some(!own.locked), ..Default::default() }));
    items.push(Item::Line);
    items.push(go("Move up", "arrow-up", up, "It is the first track of its group"));
    items.push(go("Move down", "arrow-down", down, "It is the last track of its group"));
    items.push(Item::Line);
    items.push(change("Follows cuts", own.sync, "Change what follows cuts", TrackPatch { sync: Some(!own.sync), ..Default::default() }));
    if own.kind != TrackKind::Caption {
        let sound = own.kind == TrackKind::Audio;
        let target = if sound { state.target_audio } else { state.target_video } == Some(track);
        let aim = move |_: &mut Window, cx: &mut App| {
            app(cx).update(cx, |s, cx| {
                let slot = if sound { &mut s.target_audio } else { &mut s.target_video };
                *slot = (!target).then_some(track);
                cx.notify();
            })
        };
        items.push(item("New clips go here", aim).checked(target).into());
    } else {
        items.push(item("Export captions", move |window, cx| files::export_captions(track, window, cx)).icon("download").into());
    }
    items.push(Item::Line);
    let remove = move |_: &mut Window, cx: &mut App| app(cx).update(cx, |s, cx| _ = s.edit(Command::RemoveTrack { id: track }, cx));
    items.push(item("Remove the track", remove).icon("trash").danger().into());
    items
}

pub fn track(place: Place, id: Id, window: &mut Window, cx: &mut App) {
    let items = track_items(id, cx);
    open_menu(place, items, window, cx);
}

/// The menu of neighbouring tracks without a clip, which are drawn as one.
pub fn tracks(place: Place, ids: &[Id], window: &mut Window, cx: &mut App) {
    if let [one] = ids {
        return track(place, *one, window, cx);
    }
    let s = app(cx).read(cx).sequence().clone();
    let mut items: Vec<Item> = ids.iter().filter_map(|id| s.track(*id)).map(|t| submenu(t.name.clone(), None, track_items(t.id, cx))).collect();
    let all = ids.to_vec();
    items.push(Item::Line);
    let remove = move |_: &mut Window, cx: &mut App| {
        let list = all.iter().map(|id| Command::RemoveTrack { id: *id }).collect();
        app(cx).update(cx, |s, cx| _ = s.edit_all("Remove tracks", list, cx));
    };
    items.push(item("Remove the empty tracks", remove).icon("trash").danger().into());
    open_menu(place, items, window, cx);
}

/// A right click on the ruler. `marker` is the one that was hit, with its frame.
pub fn ruler(at: Point<Pixels>, frame: i64, marker: Option<(Id, i64)>, window: &mut Window, cx: &mut App) {
    let frame = marker.map_or(frame, |m| m.1);
    let seek = move |cx: &mut App| transport(cx).update(cx, |t, cx| t.seek(frame, cx));
    let mut items: Vec<Item> = vec![
        item("Mark In here", move |_, cx| app(cx).update(cx, |s, cx| s.mark(false, frame, cx))).icon("arrow-bar-to-right").into(),
        item("Mark Out here", move |_, cx| app(cx).update(cx, |s, cx| s.mark(true, frame, cx))).icon("arrow-bar-to-left").into(),
    ];
    items.extend(list(&["mark.clip", "mark.clear", "mark.to_footage", "-"], cx));
    let add = move |_: &mut Window, cx: &mut App| {
        seek(cx);
        app(cx).update(cx, |s, cx| s.add_marker(cx));
    };
    match marker {
        None => items.push(item("Add a marker here", add).icon("bookmark").into()),
        Some((id, _)) => {
            items.push(command_item("mark.edit_marker", cx));
            let remove = move |_: &mut Window, cx: &mut App| app(cx).update(cx, |s, cx| _ = s.edit(Command::RemoveMarker { id }, cx));
            items.push(item("Remove the marker", remove).icon("trash").danger().into());
        }
    }
    items.push(Item::Line);
    items.extend(list(&["play.go_to", "timeline.zoom_in", "timeline.zoom_out", "timeline.fit", "timeline.fit_selection"], cx));
    open_menu(Place::At(at), items, window, cx);
}

/// Every transition, grouped as in the registry.
fn kinds(now: &str, id: Id) -> Vec<Item> {
    let mut groups: Vec<(&'static str, Vec<Item>)> = vec![];
    for d in registry::TRANSITIONS.iter() {
        let kind = d.kind;
        let i: Item = item(d.name, move |_, cx| {
            let c = Command::UpdateTransition { id, kind: Some(kind.into()), duration: None, align: None, ease: None, params: None };
            app(cx).update(cx, |s, cx| _ = s.edit(c, cx));
        })
        .checked(kind == now)
        .into();
        match groups.iter_mut().find(|g| g.0 == d.category) {
            Some(g) => g.1.push(i),
            None => groups.push((d.category, vec![i])),
        }
    }
    groups.into_iter().map(|(name, items)| submenu(name, None, items)).collect()
}

pub fn transition(at: Point<Pixels>, id: Id, window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx).sequence().clone();
    let Some(t) = s.tracks.iter().flat_map(|t| &t.transitions).find(|t| t.id == id) else { return };
    let mut items = vec![
        submenu("Change to", Some("transition"), kinds(&t.kind, id)),
        item("Set the length", move |window, cx| transition_length(id, window, cx)).icon("clock").into(),
    ];
    if t.left.is_some() && t.right.is_some() {
        let align = |a: Align| {
            move |_: &mut Window, cx: &mut App| {
                let c = Command::UpdateTransition { id, kind: None, duration: None, align: Some(a), ease: None, params: None };
                app(cx).update(cx, |s, cx| _ = s.edit(c, cx));
            }
        };
        let all = [("Around the cut", Align::Center), ("From the cut", Align::Start), ("Up to the cut", Align::End)];
        items.push(submenu("Position", None, all.into_iter().map(|(n, a)| item(n, align(a)).checked(t.align == a).into()).collect()));
    }
    items.push(Item::Line);
    let remove = move |_: &mut Window, cx: &mut App| app(cx).update(cx, |s, cx| _ = s.edit(Command::RemoveTransition { id }, cx));
    items.push(item("Remove the transition", remove).icon("trash").danger().into());
    open_menu(Place::At(at), items, window, cx);
}

pub fn transition_length(id: Id, window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx).sequence().clone();
    let Some(t) = s.tracks.iter().flat_map(|t| &t.transitions).find(|t| t.id == id) else { return };
    let fields = Fields::new().number("Length", t.duration as f64, 1., 10_000., "frames");
    forms::open("Transition length", "", fields, "Change", window, cx, move |v, _, cx| {
        let c = Command::UpdateTransition { id, kind: None, duration: Some(v.number(0) as i64), align: None, ease: None, params: None };
        app(cx).update(cx, |s, cx| _ = s.edit(c, cx));
    });
}

/// Whether a clip has words that can be typed.
pub fn has_words(id: Id, cx: &App) -> bool {
    let s = app(cx).read(cx);
    s.sequence().find_clip(id).is_some_and(|(_, c)| has_text(&c.content) || s.project.title_of(c).is_some())
}

/// Puts the caret into the text of a title or a caption, in the right side. The picture follows every letter.
pub fn edit_words(id: Id, _: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx).sequence().clone();
    let Some((_, c)) = s.find_clip(id).filter(|_| has_words(id, cx)) else { return };
    // Halfway in, the words have arrived and have not left yet.
    let (from, to) = (c.start, c.end());
    transport(cx).update(cx, |t, cx| {
        if !(from..to).contains(&t.frame) {
            t.seek(from + (to - from) / 2, cx)
        }
    });
    crate::asks::inspector::type_text(id, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::geometry::tests::sample;

    #[test]
    fn a_track_moves_within_its_group() {
        let s = sample();
        // Two tracks of pictures: the second lies over the first. Then one voice and one music.
        assert_eq!(neighbours(&s, &s.tracks[0]), (Some(1), None));
        assert_eq!(neighbours(&s, &s.tracks[1]), (None, Some(0)));
        assert_eq!(neighbours(&s, &s.tracks[2]), (None, None), "the music under it is another group");
    }
}
