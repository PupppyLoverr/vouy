//! What can be done from the rows and the lanes with the other button of the pointer.

use gpui::{App, Bounds, Pixels, Point, Window, size, px};
use vv_core::edit::Target;
use vv_core::value::Value;
use vv_core::{Command, Id};

use super::rows;
use super::sums::{self, Line};
use crate::commands;
use crate::mixer::automation::strip_of;
use crate::mixer::strip::{self, effect_menu, slot_name, strip_menu};
use crate::state::{Pick, app};
use crate::ui::{Item, Place, command_item, item, open_menu, submenu};

fn spot(at: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(at, size(px(1.), px(1.)))
}

pub fn pick_effect(target: Target, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    strip::pick_effect(target, spot(at), window, cx);
}

/// The menu of one effect.
pub fn effect(target: Target, id: Id, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if let Some(items) = of_effect(&target, id, at, cx) {
        open_menu(Place::At(at), items, window, cx);
    }
}

fn of_effect(target: &Target, id: Id, at: Point<Pixels>, cx: &App) -> Option<Vec<Item>> {
    let strip = strip_of(app(cx).read(cx), target)?;
    let i = strip.effects.iter().position(|e| e.id == id)?;
    Some(effect_menu(target, &strip.effects[i], i, strip.effects.len(), spot(at), cx))
}

/// Every effect of a track or of the whole film with its own menu, and one more to add.
fn all_effects(target: &Target, at: Point<Pixels>, cx: &App) -> Vec<Item> {
    let s = app(cx).read(cx);
    let list: Vec<(Id, gpui::SharedString)> = strip_of(s, target).map(|c| c.effects.iter().map(|e| (e.id, slot_name(e, &s.sequence().tracks))).collect()).unwrap_or_default();
    let mut out: Vec<Item> = list.into_iter().filter_map(|(id, name)| Some(submenu(name, None, of_effect(target, id, at, cx)?))).collect();
    if !out.is_empty() {
        out.push(Item::Line);
    }
    let add = target.clone();
    out.push(item("Add an effect", move |window, cx| pick_effect(add.clone(), at, window, cx)).icon("plus").into());
    out
}

pub fn effects(target: Target, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let items = all_effects(&target, at, cx);
    open_menu(Place::At(at), items, window, cx);
}

/// The menu of a track, and of the whole film.
pub fn track(id: Id, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let target = Target::Track { id };
    let mut items = vec![submenu("Effects", None, all_effects(&target, at, cx)), item("Open Effects", move |_, cx| rows::open_effects(id, cx)).into(), Item::Line];
    items.extend(strip_menu(&target, cx));
    open_menu(Place::At(at), items, window, cx);
}

pub fn film(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let target = Target::Master { id: app(cx).read(cx).sequence().id };
    let mut items = vec![submenu("Effects", None, all_effects(&target, at, cx)), Item::Line];
    items.extend(strip_menu(&target, cx));
    items.push(Item::Line);
    items.extend(["mixer.measure", "mixer.reach_target", "mixer.reset_peaks"].map(|c| command_item(c, cx)));
    open_menu(Place::At(at), items, window, cx);
}

/// On a clip, on the empty part of a lane, or under all lanes.
pub fn lane_menu(hit: Option<(Line, Option<Id>)>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let clip = hit.as_ref().and_then(|h| h.1);
    let Some(clip) = clip else {
        return match hit {
            Some((Line::Track { track: id, .. }, _)) => track(id, at, window, cx),
            _ => film(at, window, cx),
        };
    };
    let state = app(cx);
    if !state.read(cx).selection.has(clip) {
        state.update(cx, |s, cx| s.pick_clip(clip, Pick::Only, true, cx));
    }
    let s = state.read(cx);
    let clips: Vec<_> = s.selected_clips().into_iter().map(|(_, c)| c.clone()).collect();
    let points = clips.iter().any(|c| sums::volume_points(c).next().is_some());
    let level = clips.iter().any(|c| points || sums::volume(c) != 0.);
    let back: Vec<Command> = clips.iter().map(|c| Command::SetParam { clip: c.id, path: sums::VOLUME.into(), value: Value::Num(0.) }).collect();
    let flat: Vec<Command> = clips
        .iter()
        .filter(|c| sums::volume_points(c).next().is_some())
        .map(|c| Command::SetParam { clip: c.id, path: sums::VOLUME.into(), value: Value::Num(sums::volume_at(c, (s.playhead() - c.start).clamp(0, c.duration - 1) as f64, s.sequence().settings.rate.fps())) })
        .collect();
    let run = |label: &'static str, list: Vec<Command>| move |_: &mut Window, cx: &mut App| app(cx).update(cx, |s, cx| _ = s.edit_all(label, list.clone(), cx));
    let mut items: Vec<Item> = vec![
        item("Set the level back", run("Change the level", back)).off((!level).then(|| "The level is 0 dB".into())).into(),
        item("Remove all keyframes", run("Remove the keyframes", flat)).off((!points).then(|| "It has no keyframes".into())).into(),
        Item::Line,
    ];
    items.extend(["sound.clean", "sound.speech", "sound.match", "sound.line_up", "sound.beats", "sound.cut_to_beat"].map(|c| command_item(c, cx)));
    items.push(Item::Line);
    items.push(item("Open Effects", |window, cx| commands::run("open.effects", window, cx)).into());
    open_menu(Place::At(at), items, window, cx);
}
