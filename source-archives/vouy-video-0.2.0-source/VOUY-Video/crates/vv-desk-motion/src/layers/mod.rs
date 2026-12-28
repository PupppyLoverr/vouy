//! What decides how layers lie over each other: their order, how they mix, whom they follow and what cuts them out. The
//! list of the tool Movement opens it as the menu of a layer.

pub mod stack;

use gpui::{App, SharedString};
use vv_core::edit::{ClipPatch, MaskPatch, NewClip, Placement, TrackPatch};
use vv_core::model::{Blend, Clip, Content, MaskShape, Project, Sequence, TrackKind};
use vv_core::{Command, Id, Param, ParamMap, Value, registry};

use crate::commands::command;
use crate::prefs;
use crate::registry::Registry;
use crate::state::{app, transport};
use crate::ui::{Item, Tone, command_item, item, submenu, toast, toast_with};

const LAYER: &str = "Select a clip with a picture first";

pub fn register(r: &mut Registry) {
    let group = "Layers";
    r.command(command("layers.shape", "Add a rectangle", group, "shape", |_, cx| add(Make::Shape("rectangle"), cx)));
    r.command(command("layers.solid", "Add a solid", group, "background", |_, cx| add(Make::Solid, cx)));
    r.command(command("layers.particles", "Add particles", group, "wand", |_, cx| add(Make::Particles, cx)));
    r.command(command("layers.camera", "Add a camera", group, "camera", |_, cx| add(Make::Camera, cx)));
    r.command(command("layers.null", "Add a holder for the selected layers", group, "target", |_, cx| add(Make::Null, cx)));
    r.command(command("layers.raise", "Move the layer up", group, "chevron-up", |_, cx| shift(true, cx)).needs(has_layer, LAYER));
    r.command(command("layers.lower", "Move the layer down", group, "chevron-down", |_, cx| shift(false, cx)).needs(has_layer, LAYER));
    r.command(
        command("layers.three_d", "Turn depth on or off", group, "3d-cube-sphere", |_, cx| {
            let on = !of_all(cx, |c| c.three_d);
            patch(aim(cx), "Turn depth on or off", ClipPatch { three_d: Some(on), ..Default::default() }, cx);
        })
        .needs(has_layer, LAYER)
        .checked(|cx| of_all(cx, |c| c.three_d)),
    );
    r.command(
        command("layers.motion_blur", "Turn blur of movement on or off", group, "blur", |_, cx| {
            let on = !of_all(cx, |c| c.motion_blur);
            patch(aim(cx), "Turn blur of movement on or off", ClipPatch { motion_blur: Some(on), ..Default::default() }, cx);
        })
        .needs(has_layer, LAYER)
        .checked(|cx| of_all(cx, |c| c.motion_blur)),
    );
    r.command(command("layers.remove_move", "Remove the move of the selected clips", group, "eraser", |_, cx| remove(cx)).needs(has_layer, LAYER));
}

fn has_layer(cx: &App) -> bool {
    !aim(cx).is_empty()
}

/// The film that holds a clip: the open one, or that of a title.
fn home(p: &Project, clip: Id) -> &Sequence {
    let film = p.active();
    if film.find_clip(clip).is_some() { film } else { p.sequences.iter().find(|q| q.title && q.find_clip(clip).is_some()).map_or(film, |q| q) }
}

/// What a command works on: in the tool Movement the layer that is worked on there, with the clips selected beside it.
/// Elsewhere the selected pictures.
fn aim(cx: &App) -> Vec<Id> {
    let own = crate::keyframes::layer(cx).filter(|_| app(cx).read(cx).frame.tool.as_deref() == Some("movement"));
    let s = app(cx).read(cx);
    let seen: Vec<Id> = s.selected_clips().iter().filter(|(t, _)| t.kind == TrackKind::Video).map(|(_, c)| c.id).collect();
    match own {
        Some(id) if !seen.contains(&id) => vec![id].into_iter().filter(|id| home(&s.project, *id).find_clip(*id).is_some_and(|(t, _)| t.kind == TrackKind::Video)).collect(),
        _ => seen,
    }
}

/// Whether something holds for all of them.
fn of_all(cx: &App, f: fn(&Clip) -> bool) -> bool {
    let ids = aim(cx);
    let p = &app(cx).read(cx).project;
    !ids.is_empty() && ids.iter().all(|id| home(p, *id).find_clip(*id).is_some_and(|(_, c)| f(c)))
}

/// The layers one can add, for a menu.
pub fn adding(cx: &App) -> Vec<Item> {
    let shapes = registry::GENERATORS.iter().filter(|d| d.category == "Shapes").map(|d| item(d.name, move |_, cx| add(Make::Shape(d.kind), cx)).into()).collect();
    let mut out = vec![command_item("clip.title", cx), submenu("Shape", Some("shape"), shapes)];
    out.extend(["layers.solid", "layers.particles", "layers.camera", "clip.adjustment", "layers.null"].map(|c| command_item(c, cx)));
    out
}

#[derive(Clone, Copy)]
enum Make {
    Shape(&'static str),
    Solid,
    Particles,
    Camera,
    Null,
}

fn params(list: &[(&str, Value)]) -> ParamMap {
    list.iter().map(|(k, v)| (k.to_string(), Param::from(v.clone()))).collect()
}

/// Adds a layer above everything at the playhead, set up so that it can be seen and used at once.
fn add(make: Make, cx: &mut App) {
    let state = app(cx);
    match make {
        Make::Shape(kind) => state.update(cx, |s, cx| s.add_generator(kind, ParamMap::new(), cx)),
        Make::Solid => state.update(cx, |s, cx| s.add_generator("solid", params(&[("color", "#24262b".into())]), cx)),
        Make::Particles => state.update(cx, |s, cx| s.add_generator("particles", ParamMap::new(), cx)),
        Make::Camera => {
            let (clip, flat) = {
                let s = state.read(cx);
                let q = s.sequence();
                let at = s.playhead();
                // As long as the film from here, so that the view does not jump back.
                let end = q.duration().max(at + q.settings.rate.frames(prefs::get(cx).still_seconds));
                let mut c = NewClip::new(Content::Camera, at);
                c.name = "Camera".into();
                c.duration = Some((end - at).max(1));
                let under = q.tracks_of(TrackKind::Video).filter(|t| !t.locked).filter_map(|t| t.clip_at(at));
                (c, under.filter(|c| !c.three_d && !matches!(c.content, Content::Adjustment | Content::Camera)).map(|c| c.id).collect::<Vec<_>>())
            };
            state.update(cx, |s, cx| s.add_on_top(clip, cx));
            if !flat.is_empty() {
                toast_with(
                    Tone::Info,
                    "A camera moves only layers with depth.",
                    "Give the layers below depth",
                    move |_, cx| {
                        let c = Command::UpdateClips { ids: flat.clone(), patch: Box::new(ClipPatch { three_d: Some(true), ..Default::default() }) };
                        app(cx).update(cx, |s, cx| _ = s.edit_all("Turn on depth", vec![c], cx));
                    },
                    cx,
                );
            }
        }
        Make::Null => {
            let s = state.read(cx);
            let q = s.sequence().clone();
            let on: Vec<(i64, i64, Id)> =
                s.selected_clips().iter().filter(|(t, _)| t.kind == TrackKind::Video && !t.locked).map(|(_, c)| (c.start, c.end(), c.id)).collect();
            let at = s.playhead();
            let start = on.iter().map(|c| c.0).min().unwrap_or(at);
            let end = on.iter().map(|c| c.1).max().unwrap_or(at + q.settings.rate.frames(prefs::get(cx).still_seconds)).max(start + 1);
            let next = s.project.next_id;
            let mut list = vec![];
            // Ids are given in order: the track first when one is needed, then the clip.
            let (track, clip) = match crate::edits::free_above(&q, start, end) {
                Some(t) => (t, next),
                None => {
                    list.push(Command::AddTrack { sequence: q.id, kind: TrackKind::Video, name: None, index: None, role: None });
                    (next, next + 1)
                }
            };
            let mut c = NewClip::new(Content::Null, start);
            c.name = "Holder".into();
            c.duration = Some(end - start);
            list.push(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite });
            let ids: Vec<Id> = on.iter().map(|c| c.2).collect();
            if !ids.is_empty() {
                list.push(Command::UpdateClips { ids, patch: Box::new(ClipPatch { parent: Some(clip), ..Default::default() }) });
            }
            state.update(cx, |s, cx| {
                if s.edit_all("Add holder", list, cx).is_some() {
                    s.set_clips(vec![clip], cx);
                }
            });
        }
    }
}

fn shift(up: bool, cx: &mut App) {
    let Some(clip) = aim(cx).last().copied() else { return };
    let list = {
        let s = app(cx).read(cx);
        let q = home(&s.project, clip);
        // In a title every layer lies over the next, whatever the frame is.
        let at = if q.id == s.sequence().id { s.playhead() } else { q.find_clip(clip).map_or(0, |(_, c)| c.start) };
        let list = stack::layers(q, at);
        let i = list.iter().position(|l| l.1 == clip);
        i.map(|i| if up { stack::reorder(q, &list, i, i.saturating_sub(1)) } else { stack::reorder(q, &list, i, (i + 2).min(list.len().max(i + 1))) })
    };
    match list {
        None => toast(Tone::Info, "Put the playhead on the clip to change the order.", cx),
        Some(l) if l.is_empty() => {}
        Some(l) => app(cx).update(cx, |s, cx| _ = s.edit_all("Reorder layers", l, cx)),
    }
}

fn patch(ids: Vec<Id>, label: &'static str, patch: ClipPatch, cx: &mut App) {
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, vec![Command::UpdateClips { ids, patch: Box::new(patch) }], cx));
}

fn patch_track(id: Id, label: &'static str, patch: TrackPatch, cx: &mut App) {
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, vec![Command::UpdateTrack { id, patch }], cx));
}

/// Takes the move away. Every setting keeps the value it has at the start.
fn remove(cx: &mut App) {
    let clips = aim(cx);
    app(cx).update(cx, |s, cx| {
        let mut list = vec![];
        for id in clips {
            let Some((_, c)) = home(&s.project, id).find_clip(id) else { continue };
            for (k, p) in &c.transform {
                let path = format!("transform.{k}");
                if p.expr.is_some() {
                    list.push(Command::SetExpression { clip: id, path: path.clone(), expression: None });
                }
                if !p.keys.is_empty() {
                    list.push(Command::SetParam { clip: id, path, value: p.value.clone() });
                }
            }
        }
        if list.is_empty() {
            return toast(Tone::Info, "The selected clip does not move.", cx);
        }
        s.edit_all("Remove move", list, cx);
    });
}

fn title(name: &str) -> SharedString {
    if name.trim().is_empty() { "Untitled".into() } else { name.to_string().into() }
}

/// Pictures that a camera, a parent or a way to mix can do something with.
fn has_picture(c: &Clip) -> bool {
    !matches!(c.content, Content::Camera | Content::Null | Content::Caption { .. })
}

/// Everything about one layer that is no setting with a value.
pub fn menu_of(clip: Id, cx: &App) -> Vec<Item> {
    let s = app(cx).read(cx);
    let q = home(&s.project, clip);
    let Some((t, c)) = q.find_clip(clip) else { return vec![] };
    if t.kind != TrackKind::Video {
        return vec![];
    }
    let locked = t.locked.then(|| SharedString::from("The track is locked"));
    let all = aim(cx);
    let ids = if all.contains(&clip) { all } else { vec![clip] };
    let several = ids.len() > 1;
    let mut out = vec![command_item("layers.raise", cx), command_item("layers.lower", cx), Item::Line];
    if has_picture(c) {
        let modes = Blend::ALL.iter().map(|b| {
            let (ids, b) = (ids.clone(), *b);
            let run = move |_: &mut gpui::Window, cx: &mut App| patch(ids.clone(), "Change how it mixes", ClipPatch { blend: Some(b), ..Default::default() }, cx);
            item(b.label(), run).checked(b == c.blend).off(locked.clone()).into()
        });
        out.push(submenu("Mixes as", None, modes.collect()));
    }
    let mut follows: Vec<Item> = {
        let ids = ids.clone();
        let run = move |_: &mut gpui::Window, cx: &mut App| patch(ids.clone(), "Remove parent", ClipPatch { parent: Some(0), ..Default::default() }, cx);
        vec![item("Nothing", run).checked(c.parent.is_none()).off(locked.clone()).into()]
    };
    follows.extend(stack::parents(q, clip).into_iter().map(|(p, name)| {
        let ids: Vec<Id> = ids.iter().copied().filter(|c| !stack::follows(q, p, *c)).collect();
        let run = move |_: &mut gpui::Window, cx: &mut App| patch(ids.clone(), "Set parent", ClipPatch { parent: Some(p), ..Default::default() }, cx);
        item(title(&name), run).checked(c.parent == Some(p)).off(locked.clone()).into()
    }));
    if q.id == s.sequence().id {
        follows.extend([Item::Line, command_item("layers.null", cx)]);
    }
    out.push(submenu("Moves with", None, follows));
    if has_picture(c) && !several {
        let held = stack::matte(c);
        let mut cuts: Vec<Item> = vec![item("Nothing", move |_, cx| set_matte(clip, None, cx)).checked(held.is_none()).off(locked.clone()).into()];
        let near = |o: &Clip| o.id != clip && o.start < c.end() && c.start < o.end() && has_picture(o) && !matches!(o.content, Content::Adjustment);
        cuts.extend(q.tracks_of(TrackKind::Video).rev().flat_map(|t| t.clips.iter()).filter(|o| near(o)).map(|o| {
            let from = o.id;
            item(title(&o.name), move |_, cx| set_matte(clip, Some(from), cx)).checked(held.is_some_and(|h| h.1 == from)).off(locked.clone()).into()
        }));
        if let Some((mask, from, luma, invert)) = held {
            let shape = move |luma: bool| {
                move |_: &mut gpui::Window, cx: &mut App| {
                    let shape = MaskShape::Matte { clip: from, luma };
                    let c = Command::UpdateMask { id: mask, patch: MaskPatch { shape: Some(shape), ..Default::default() } };
                    app(cx).update(cx, |s, cx| _ = s.edit_all("Change the cut", vec![c], cx));
                }
            };
            let turn = move |_: &mut gpui::Window, cx: &mut App| {
                let c = Command::UpdateMask { id: mask, patch: MaskPatch { invert: Some(!invert), ..Default::default() } };
                app(cx).update(cx, |s, cx| _ = s.edit_all("Turn the cut round", vec![c], cx));
            };
            cuts.push(Item::Line);
            cuts.push(item("By its opacity", shape(false)).checked(!luma).off(locked.clone()).into());
            cuts.push(item("By its brightness", shape(true)).checked(luma).off(locked.clone()).into());
            cuts.push(item("Turned round", turn).checked(invert).off(locked.clone()).into());
        }
        out.push(submenu("Is cut out by", None, cuts));
    }
    if !matches!(c.content, Content::Camera | Content::Adjustment) {
        out.extend(["layers.three_d", "layers.motion_blur"].map(|c| command_item(c, cx)));
    }
    out.push(Item::Line);
    let (track, on, solo, lock) = (t.id, c.enabled, t.solo, t.locked);
    let hide = move |_: &mut gpui::Window, cx: &mut App| patch(ids.clone(), "Show or hide layer", ClipPatch { enabled: Some(!on), ..Default::default() }, cx);
    out.push(item(if on { "Hide" } else { "Show" }, hide).off(locked).into());
    let alone = move |_: &mut gpui::Window, cx: &mut App| patch_track(track, "Solo track", TrackPatch { solo: Some(!solo), ..Default::default() }, cx);
    out.push(item("Show only this track", alone).checked(solo).into());
    let shut = move |_: &mut gpui::Window, cx: &mut App| patch_track(track, "Lock track", TrackPatch { locked: Some(!lock), ..Default::default() }, cx);
    out.push(item("Lock the track", shut).checked(lock).into());
    if q.id == s.sequence().id {
        let (start, end) = (c.start, c.end());
        out.push(Item::Line);
        out.extend(["edit.rename", "edit.duplicate"].map(|c| command_item(c, cx)));
        out.push(item("Go to the start", move |_, cx| transport(cx).update(cx, |p, cx| p.scrub(start, cx))).into());
        out.push(item("Go to the end", move |_, cx| transport(cx).update(cx, |p, cx| p.scrub(end - 1, cx))).into());
    }
    out.push(Item::Line);
    out.push(command_item("layers.remove_move", cx));
    out
}

/// Takes the shape of a clip from another one. The other clip then only serves as the shape, so it is hidden, and comes
/// back when the matte is taken away.
fn set_matte(clip: Id, from: Option<Id>, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let q = home(&s.project, clip).clone();
        let Some((_, c)) = q.find_clip(clip) else { return };
        let old = stack::matte(c);
        let show = |id, on| Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { enabled: Some(on), ..Default::default() }) };
        let mut list = vec![];
        if let Some((_, was, ..)) = old.filter(|o| Some(o.1) != from)
            && q.find_clip(was).is_some()
        {
            list.push(show(was, true));
        }
        match (old, from) {
            (Some((mask, ..)), None) => list.push(Command::RemoveMask { id: mask }),
            (Some((mask, _, luma, _)), Some(from)) => {
                list.push(Command::UpdateMask { id: mask, patch: MaskPatch { shape: Some(MaskShape::Matte { clip: from, luma }), ..Default::default() } });
                list.push(show(from, false));
            }
            (None, Some(from)) => {
                list.push(Command::AddMask {
                    clip,
                    shape: MaskShape::Matte { clip: from, luma: false },
                    params: ParamMap::new(),
                    patch: MaskPatch { name: Some("Matte".into()), ..Default::default() },
                });
                list.push(show(from, false));
            }
            (None, None) => return,
        }
        s.edit_all(if from.is_some() { "Cut out by a layer" } else { "Remove the cut" }, list, cx);
    });
}
