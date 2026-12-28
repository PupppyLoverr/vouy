//! The work of the right side and of All settings from the keyboard and the search.

use gpui::App;
use vv_core::edit::Target;
use vv_core::model::TrackKind;
use vv_core::{Command, Id, Value, registry};

use super::rows::{key_here, run_all};
use super::spot::spots;
use super::{cards, stack};
use crate::commands::command;
use crate::registry::Registry;
use crate::state::{app, transport};
use crate::ui::{Place, Tone, toast};

pub fn register(r: &mut Registry) {
    const G: &str = "Effects and settings";
    r.command(command("inspector.key_position", "Keyframe the position", G, "keyframe", |_, cx| key("position", cx)).when(has_picture));
    r.command(command("inspector.key_scale", "Keyframe the size", G, "keyframe", |_, cx| key("scale", cx)).when(has_picture));
    r.command(command("inspector.key_rotation", "Keyframe the rotation", G, "keyframe", |_, cx| key("rotation", cx)).when(has_picture));
    r.command(command("inspector.key_opacity", "Keyframe the opacity", G, "keyframe", |_, cx| key("opacity", cx)).when(has_picture));
    r.command(command("inspector.key_before", "Go to the previous keyframe", G, "chevron-left", |_, cx| go(false, cx)).when(has_clip));
    r.command(command("inspector.key_after", "Go to the next keyframe", G, "chevron-right", |_, cx| go(true, cx)).when(has_clip));
    r.command(command("inspector.reset_transform", "Reset the transform", G, "restore", |_, cx| set_back(cx)).when(has_picture));
    r.command(command("inspector.fit", "Fit the picture into the frame", G, "arrows-minimize", |_, cx| fit("fit", cx)).when(has_picture));
    r.command(command("inspector.fill", "Fill the frame with the picture", G, "arrows-maximize", |_, cx| fit("fill", cx)).when(has_picture));
    r.command(
        command("inspector.arrange", "Arrange the pictures", G, "layout-grid", |window, cx| {
            let clips = to_arrange(cx);
            cards::open(Place::Upper, clips, window, cx)
        })
        .needs(|cx| to_arrange(cx).len() > 1, "Put two pictures over each other first, or select them"),
    );
    r.command(command("inspector.effects_on", "Switch the effects of the selection on or off", G, "eye", |_, cx| switch(cx)).when(has_effects));
    r.command(command("inspector.effects_copy", "Copy the effects", G, "copy", |_, cx| copy(cx)).when(has_effects));
    r.command(command("inspector.effects_paste", "Paste the effects", G, "clipboard", |_, cx| paste(cx)).when(|cx| has_clip(cx) && stack::copied(cx).is_some()));
    r.command(
        command("inspector.effects_remove", "Delete all effects", G, "trash", |_, cx| {
            let list = targets(cx);
            stack::remove_all(&list, cx);
        })
        .when(has_effects),
    );
}

fn to_arrange(cx: &App) -> Vec<Id> {
    cards::ready(app(cx).read(cx))
}

fn has_clip(cx: &App) -> bool {
    app(cx).read(cx).primary().is_some()
}

fn pictures(cx: &App) -> Vec<Id> {
    app(cx).read(cx).selected_clips().iter().filter(|(t, _)| t.kind != TrackKind::Audio).map(|(_, c)| c.id).collect()
}

fn has_picture(cx: &App) -> bool {
    app(cx).read(cx).selected_clips().iter().any(|(t, _)| t.kind != TrackKind::Audio)
}

fn targets(cx: &App) -> Vec<Target> {
    let clips: Vec<_> = app(cx).read(cx).selected_clips().iter().map(|(_, c)| c.as_ref().clone()).collect();
    stack::targets_of(&clips.iter().collect::<Vec<_>>())
}

fn has_effects(cx: &App) -> bool {
    !targets(cx).is_empty()
}

fn key(name: &str, cx: &mut App) {
    if let Some(def) = registry::TRANSFORM.param(name) {
        key_here(def, &spots(&pictures(cx), "transform", name), cx);
    }
}

fn set_back(cx: &mut App) {
    let s = app(cx);
    let list: Vec<Command> = {
        let clips = pictures(cx);
        let s = s.read(cx);
        registry::TRANSFORM
            .params
            .iter()
            .flat_map(|p| spots(&clips, "transform", p.key).into_iter().flat_map(|x| x.reset(&s.project, s.playhead(), p)))
            .collect()
    };
    if list.is_empty() {
        return toast(Tone::Info, "Position, size and rotation are untouched.", cx);
    }
    run_all("Set back position, size and rotation", list, cx);
}

/// Also puts the picture back into the middle at full size, or it would not fit.
fn fit(how: &'static str, cx: &mut App) {
    let clips = pictures(cx);
    let s = app(cx);
    let mut list: Vec<Command> = vec![];
    {
        let s = s.read(cx);
        for key in ["position", "scale"] {
            if let Some(p) = registry::TRANSFORM.param(key) {
                list.extend(spots(&clips, "transform", key).into_iter().flat_map(|x| x.reset(&s.project, s.playhead(), p)));
            }
        }
        list.extend(spots(&clips, "transform", "fit").iter().map(|x| x.set(&s.project, s.playhead(), Value::from(how))));
    }
    run_all(if how == "fit" { "Fit the picture into the frame" } else { "Fill the frame with the picture" }, list, cx);
}

fn switch(cx: &mut App) {
    let list = targets(cx);
    let q = app(cx).read(cx).sequence().clone();
    let on = list.iter().flat_map(|t| stack::effects_of(&q, *t)).all(|e| e.enabled);
    stack::switch_all(&list, !on, cx);
}

fn copy(cx: &mut App) {
    let q = app(cx).read(cx).sequence().clone();
    let Some(t) = targets(cx).last().copied() else { return };
    let list: Vec<_> = stack::effects_of(&q, t).iter().map(|e| (e.kind.clone(), e.params.clone())).collect();
    toast(Tone::Info, if list.len() == 1 { "1 effect copied.".to_string() } else { format!("{} effects copied.", list.len()) }, cx);
    cx.set_global(stack::Copied { sound: !matches!(t, Target::Clip { .. }), list });
}

fn paste(cx: &mut App) {
    let Some(sound) = stack::copied(cx).map(|c| c.sound) else { return };
    let list: Vec<Target> = {
        let s = app(cx).read(cx);
        s.selected_clips()
            .iter()
            .filter(|(t, _)| (t.kind == TrackKind::Audio) == sound)
            .map(|(_, c)| if sound { Target::ClipAudio { id: c.id } } else { Target::Clip { id: c.id } })
            .collect()
    };
    stack::paste_all(&list, cx);
}

/// All frames of the selected clips that have a keyframe, in the time of the sequence.
fn key_frames(cx: &App) -> Vec<i64> {
    let s = app(cx).read(cx);
    let mut out = vec![];
    for (_, c) in s.selected_clips() {
        let groups = [&c.transform, &c.params, &c.audio.params]
            .into_iter()
            .chain(c.effects.iter().chain(&c.audio.effects).map(|e| &e.params))
            .chain(c.masks.iter().map(|m| &m.params));
        out.extend(groups.flat_map(|m| m.values()).flat_map(|q| q.keys.iter().map(|k| c.start + k.t)));
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn go(forward: bool, cx: &mut App) {
    let at = app(cx).read(cx).playhead();
    let list = key_frames(cx);
    let to = if forward { list.iter().find(|f| **f > at) } else { list.iter().rev().find(|f| **f < at) };
    match to {
        Some(f) => {
            let f = *f;
            transport(cx).update(cx, |t, cx| t.seek(f, cx));
        }
        None => toast(Tone::Info, if list.is_empty() { "The selection has no keyframes." } else { "There is no keyframe further on." }, cx),
    }
}
