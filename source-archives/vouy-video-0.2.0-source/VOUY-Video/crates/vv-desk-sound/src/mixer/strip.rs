//! What can be done to a track or to the sound of the whole film: its effects, what it goes down for, its menu.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Bounds, Pixels, SharedString, Window, px};
use vv_core::edit::{Target, TrackPatch};
use vv_core::model::{ChannelStrip, Effect, Track, TrackKind};
use vv_core::value::Param;
use vv_core::{Command, Id, registry};

use super::automation::{param, strip_of};
use super::effect;
use crate::state::{app, transport};
use crate::ui::{Choose, Entry, Item, Place, item, open_picker, submenu};

pub fn track_of(target: &Target) -> Option<Id> {
    if let Target::Track { id } = target { Some(*id) } else { None }
}

/// The settings of a strip at the playhead.
pub fn values(strip: &ChannelStrip, frame: i64, fps: f64) -> (f64, f64) {
    let at = |key| param(strip, key).at(frame as f64, fps).num();
    (at("volume"), at("pan"))
}

pub fn animated(strip: &ChannelStrip) -> bool {
    ["volume", "pan"].iter().any(|k| strip.params.get(*k).is_some_and(|p| !p.keys.is_empty()))
}

pub fn patch(track: Id, label: &'static str, p: TrackPatch, cx: &mut App) {
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, vec![Command::UpdateTrack { id: track, patch: p }], cx));
}

/// The name of an effect as its slot shows it. Ducking says what it listens to.
pub fn slot_name(e: &Effect, tracks: &[Arc<Track>]) -> SharedString {
    if e.kind == "ducking" {
        let id = e.params.get("sidechain").map_or(0., |p| p.value.num()) as Id;
        if let Some(t) = tracks.iter().find(|t| t.id == id) {
            return format!("Under {}", t.name).into();
        }
    }
    registry::audio_effect(&e.kind).map_or_else(|| e.kind.clone().into(), |d| d.name.into())
}

/// Lists all effects and adds the chosen one, then opens it.
pub fn pick_effect(target: Target, at: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let defs: Vec<_> = registry::AUDIO_EFFECTS.iter().filter(|d| d.kind != "loudness").collect();
    let choices = defs.iter().map(|d| Choose { label: d.name.into(), group: Some(d.category.into()), note: None, icon: None }).collect();
    open_picker(
        Place::Above(at),
        Rc::new(choices),
        None,
        px(230.),
        Rc::new(move |i, window, cx| {
            let kind = defs[i].kind;
            let made = add_effect(&target, kind, cx);
            if let Some(id) = made {
                effect::open(target.clone(), id, Place::Beside(at), window, cx);
            }
        }),
        window,
        cx,
    );
}

pub fn add_effect(target: &Target, kind: &str, cx: &mut App) -> Option<Id> {
    let name = registry::audio_effect(kind)?.name;
    let c = Command::AddEffect { target: target.clone(), kind: kind.into(), params: Default::default(), index: None };
    app(cx).update(cx, |s, cx| s.edit_all(&format!("Add {}", name.to_lowercase()), vec![c], cx))?.created.first().copied()
}

/// The commands that make `track` go down while `under` can be heard. `None` ends it.
pub fn duck(strip: &ChannelStrip, target: &Target, under: Option<Id>) -> Vec<Command> {
    let now = strip.effects.iter().find(|e| e.kind == "ducking");
    match (now, under) {
        (Some(e), None) => vec![Command::RemoveEffect { effect: e.id }],
        (None, None) => vec![],
        (Some(e), Some(id)) => {
            let set =
                Command::SetStripParam { target: target.clone(), path: format!("fx.{}.sidechain", e.id), value: (id as f64).into(), frame: None, ease: None };
            let on = (!e.enabled).then_some(Command::EnableEffect { effect: e.id, enabled: true });
            on.into_iter().chain([set]).collect()
        }
        (None, Some(id)) => {
            let params = [("sidechain".to_string(), Param::from(id as f64))].into();
            vec![Command::AddEffect { target: target.clone(), kind: "ducking".into(), params, index: None }]
        }
    }
}

/// The choices of what a track goes down for.
pub fn duck_items(target: &Target, cx: &App) -> Vec<Item> {
    let s = app(cx).read(cx);
    let Some(strip) = strip_of(s, target).cloned() else { return vec![] };
    let own = track_of(target);
    let now = strip.effects.iter().find(|e| e.kind == "ducking").and_then(|e| e.params.get("sidechain")).map_or(0, |p| p.value.num() as Id);
    let line = |name: String, under: Option<Id>| -> Entry {
        let (strip, target) = (strip.clone(), target.clone());
        item(name, move |_, cx| {
            let list = duck(&strip, &target, under);
            app(cx).update(cx, |s, cx| _ = s.edit_all("Change how far the music goes down", list, cx));
        })
        .checked(under.unwrap_or(0) == now)
    };
    let mut out = vec![Item::Heading("Goes down while this is heard".into()), line("Nothing".into(), None).into()];
    out.extend(s.sequence().tracks_of(TrackKind::Audio).filter(|t| Some(t.id) != own).map(|t| line(t.name.clone(), Some(t.id)).into()));
    out
}

pub fn effect_menu(target: &Target, e: &Effect, index: usize, count: usize, at: Bounds<Pixels>, cx: &App) -> Vec<Item> {
    let run = |label: &'static str, list: Vec<Command>| move |_: &mut Window, cx: &mut App| app(cx).update(cx, |s, cx| _ = s.edit_all(label, list.clone(), cx));
    let id = e.id;
    let s = app(cx).read(cx);
    let copy = |t: Target| Command::AddEffect { target: t, kind: e.kind.clone(), params: e.params.clone(), index: None };
    let mut others: Vec<Item> = s
        .sequence()
        .tracks_of(TrackKind::Audio)
        .filter(|t| Some(t.id) != track_of(target))
        .map(|t| item(t.name.clone(), run("Copy effect", vec![copy(Target::Track { id: t.id })])).into())
        .collect();
    if track_of(target).is_some() {
        others.push(item("The whole film", run("Copy effect", vec![copy(Target::Master { id: s.sequence().id })])).into());
    }
    let open = target.clone();
    let mut out = vec![
        item("Open its graph", move |window, cx| effect::open(open.clone(), id, Place::Beside(at), window, cx)).icon("adjustments").into(),
        item(
            if e.enabled { "Switch off" } else { "Switch on" },
            run(if e.enabled { "Switch effect off" } else { "Switch effect on" }, vec![Command::EnableEffect { effect: id, enabled: !e.enabled }]),
        )
        .icon("power")
        .into(),
        Item::Line,
        item("Earlier", run("Move effect", vec![Command::MoveEffect { effect: id, index: index.saturating_sub(1) }]))
            .icon("chevron-up")
            .off((index == 0).then(|| "It is the first".into()))
            .into(),
        item("Later", run("Move effect", vec![Command::MoveEffect { effect: id, index: index + 1 }]))
            .icon("chevron-down")
            .off((index + 1 >= count).then(|| "It is the last".into()))
            .into(),
    ];
    if !others.is_empty() {
        out.push(submenu("Copy to", None, others));
    }
    out.extend([Item::Line, item("Remove", run("Remove effect", vec![Command::RemoveEffect { effect: id }])).icon("trash").danger().into()]);
    out
}

pub fn strip_menu(target: &Target, cx: &App) -> Vec<Item> {
    let s = app(cx).read(cx);
    let Some(strip) = strip_of(s, target) else { return vec![] };
    let run = |label: &'static str, list: Vec<Command>| move |_: &mut Window, cx: &mut App| app(cx).update(cx, |s, cx| _ = s.edit_all(label, list.clone(), cx));
    let frame = transport(cx).read(cx).frame;
    let (volume, pan) = values(strip, frame, s.sequence().settings.rate.fps());
    let set = |key: &str, v: f64| Command::SetStripParam { target: target.clone(), path: key.into(), value: v.into(), frame: None, ease: None };
    let mut out = vec![];
    if let Some(id) = track_of(target) {
        out.push(
            item("Rename the track", move |window, cx| {
                let name = app(cx).read(cx).sequence().track(id).map(|t| t.name.clone()).unwrap_or_default();
                crate::forms::ask("Rename the track", "Name", &name, "Rename", window, cx, move |name, _, cx| {
                    patch(id, "Rename track", TrackPatch { name: Some(name), ..Default::default() }, cx)
                });
            })
            .icon("pencil")
            .into(),
        );
        out.push(submenu("Go down under", None, duck_items(target, cx)));
        out.push(Item::Line);
    }
    out.push(
        item("Remove the keyframes of level and pan", run("Remove keyframes", vec![set("volume", volume), set("pan", pan)]))
            .icon("keyframe")
            .off((!animated(strip)).then(|| "It has no keyframes".into()))
            .into(),
    );
    out.push(item("Set level and pan back", run("Reset strip", vec![set("volume", 0.), set("pan", 0.)])).icon("refresh").into());
    let all: Vec<Command> = strip.effects.iter().map(|e| Command::RemoveEffect { effect: e.id }).collect();
    out.push(item("Remove all effects", run("Remove effects", all.clone())).icon("trash").off(all.is_empty().then(|| "It has no effects".into())).into());
    if let Some(id) = track_of(target) {
        out.push(Item::Line);
        out.push(item("Delete the track", run("Delete track", vec![Command::RemoveTrack { id }])).icon("trash").danger().into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ducking_is_added_changed_and_taken_away() {
        let t = Target::Track { id: 2 };
        let mut s = ChannelStrip::default();
        assert!(duck(&s, &t, None).is_empty());
        assert!(matches!(&duck(&s, &t, Some(9))[..], [Command::AddEffect { kind, .. }] if kind == "ducking"));
        s.effects.push(Effect { id: 5, kind: "ducking".into(), enabled: false, params: Default::default(), masks: vec![] });
        assert!(
            matches!(&duck(&s, &t, Some(9))[..], [Command::EnableEffect { effect: 5, enabled: true }, Command::SetStripParam { path, .. }] if path == "fx.5.sidechain")
        );
        assert!(matches!(&duck(&s, &t, None)[..], [Command::RemoveEffect { effect: 5 }]));
    }

    #[test]
    fn a_ducking_slot_names_the_other_track() {
        let track = Arc::new(Track::new(9, TrackKind::Audio, "Voice"));
        let e = |id: f64| Effect { id: 5, kind: "ducking".into(), enabled: true, params: [("sidechain".to_string(), Param::from(id))].into(), masks: vec![] };
        assert_eq!(slot_name(&e(9.), &[track.clone()]), "Under Voice");
        assert_eq!(slot_name(&e(0.), &[track]), "Ducking");
    }
}
