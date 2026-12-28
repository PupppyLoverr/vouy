//! What the tool knows: the chosen mask, a shape that is being drawn, whether the picture shows only the mask, and the
//! commands.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AnyView, App, Entity, Global, SharedString};
use vv_core::edit::MaskPatch;
use vv_core::model::{Clip, Content, Graph, Mask, MaskMode, MaskShape, Node, NodeKind, TrackKind};
use vv_core::{Command, Id, ParamMap, Project};

use crate::commands::command;
use crate::cover::{Cover, Wish};
use crate::follow::{self, Run};
use crate::registry::Registry;
use crate::state::{app, transport};
use crate::{TOOL, shape};
use crate::ui::{Tone, toast};

#[derive(Default)]
pub struct State {
    /// The chosen mask by clip.
    chosen: HashMap<Id, Id>,
    /// The points of a shape that is being drawn, with the clip it is for.
    pub pen: Option<(Id, Vec<[f64; 6]>)>,
    only: bool,
    pub run: Option<Run>,
    cover: Option<Entity<Cover>>,
}

impl Global for State {}

impl State {
    pub fn get(cx: &mut App) -> &State {
        cx.default_global::<State>()
    }

    /// Changes something and tells everybody who draws it.
    pub fn change(cx: &mut App, f: impl FnOnce(&mut State)) {
        f(cx.default_global::<State>());
        app(cx).update(cx, |_, cx| cx.notify());
    }
}

/// The clip whose masks are shown: the topmost selected one that has a picture.
pub fn owner(cx: &App) -> Option<Arc<Clip>> {
    let s = app(cx).read(cx);
    let has = |c: &Clip| !matches!(c.content, Content::Camera | Content::Null | Content::Caption { .. });
    s.selected_clips().into_iter().rev().find(|(t, c)| t.kind == TrackKind::Video && has(c)).map(|(_, c)| c.clone())
}

/// The chosen mask of a clip: the one that was picked, or else its first.
pub fn chosen<'a>(c: &'a Clip, cx: &App) -> Option<&'a Mask> {
    let picked = cx.try_global::<State>().and_then(|s| s.chosen.get(&c.id));
    c.masks.iter().find(|m| Some(&m.id) == picked).or(c.masks.first())
}

pub fn choose(clip: Id, mask: Id, cx: &mut App) {
    if cx.default_global::<State>().chosen.get(&clip) != Some(&mask) {
        State::change(cx, |s| _ = s.chosen.insert(clip, mask));
    }
}

pub fn is_open(cx: &App) -> bool {
    app(cx).read(cx).frame.tool.as_deref() == Some(TOOL)
}

pub fn only(cx: &App) -> bool {
    cx.try_global::<State>().is_some_and(|s| s.only)
}

/// Width by height of the picture that the masks of a clip are measured on.
pub fn aspect(c: &Clip, p: &Project) -> f64 {
    let q = &p.active().settings;
    let of = |w: u32, h: u32| f64::from(w.max(1)) / f64::from(h.max(1));
    match &c.content {
        Content::Media { media } => match p.media(*media).map(|m| &m.info).filter(|i| i.width > 0) {
            Some(i) => of(i.width, i.height),
            None => of(q.width, q.height),
        },
        Content::Sequence { sequence } => p.sequence(*sequence).map_or(of(q.width, q.height), |s| of(s.settings.width, s.settings.height)),
        _ => of(q.width, q.height),
    }
}

/// The file whose picture a clip shows, and the seconds that a camera is ahead of the clip's own time.
pub fn source(p: &Project, c: &Content) -> Option<(Id, f64)> {
    match c {
        Content::Media { media } => Some((*media, 0.)),
        Content::Multicam { multicam, angle } => p.multicam(*multicam)?.angles.get(*angle).map(|a| (a.media, a.offset)),
        _ => None,
    }
}

/// Runs commands as one step.
pub fn run(label: &str, commands: Vec<Command>, cx: &mut App) {
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, commands, cx));
}

pub fn update(label: &str, id: Id, patch: MaskPatch, cx: &mut App) {
    run(label, vec![Command::UpdateMask { id, patch }], cx);
}

/// Adds a mask to a clip and chooses it.
pub fn add(clip: Id, shape: MaskShape, name: Option<&str>, params: ParamMap, cx: &mut App) -> Option<Id> {
    let label = match &shape {
        MaskShape::Rectangle => "Add a rectangle mask",
        MaskShape::Ellipse => "Add an ellipse mask",
        MaskShape::Path { .. } => "Add a drawn mask",
        MaskShape::Matte { .. } => "Add a mask from another clip",
        MaskShape::Subject => "Add a mask of the subject",
    };
    let patch = MaskPatch { name: name.map(Into::into), ..Default::default() };
    let new = app(cx).update(cx, |s, cx| s.edit_all(label, vec![Command::AddMask { clip, shape, params, patch }], cx))?.created.first().copied()?;
    State::change(cx, |s| {
        s.pen = None;
        s.chosen.insert(clip, new);
    });
    Some(new)
}

/// Starts to draw a shape on the picture, or stops it.
pub fn turn_pen(cx: &mut App) {
    let clip = owner(cx).map(|c| c.id);
    State::change(cx, |s| s.pen = if s.pen.is_some() { None } else { clip.map(|c| (c, vec![])) });
    say_pen(cx);
}

/// The bottom line while a shape is drawn.
pub fn say_pen(cx: &mut App) {
    use crate::hand::{self, Hand};
    const CLOSE: &[hand::Take] = &[hand::key("Enter", "close the shape")];
    if State::get(cx).pen.is_some() {
        hand::set(Some(Hand::Other("Drawing a mask. Click for a corner, drag for a curve.".into())), CLOSE, cx);
    } else {
        hand::set(None, &[], cx);
    }
}

/// Ends the shape that is being drawn and makes a mask of it.
pub fn close_pen(cx: &mut App) {
    let Some((clip, points)) = State::get(cx).pen.clone() else { return };
    if points.len() < 3 {
        return toast(Tone::Info, "A shape needs three points.", cx);
    }
    add(clip, MaskShape::Path { points, closed: true }, None, ParamMap::new(), cx);
    say_pen(cx);
}

/// Finds the largest face at the playhead and puts an ellipse around it.
pub fn face(cx: &mut App) {
    let Some(c) = owner(cx) else { return };
    let s = app(cx).read(cx);
    let (project, session, at) = (s.project.clone(), s.session.clone(), s.playhead());
    let rate = s.sequence().settings.rate;
    let Some((media, offset)) = source(&project, &c.content) else { return };
    let Some(file) = project.media(media).map(|m| m.path.clone()) else { return };
    let time = c.time_map(rate).at((at - c.start) as f64) + offset;
    // The session stays open until the frame is read.
    cx.spawn(async move |cx| {
        let faces = cx
            .background_executor()
            .spawn(async move {
                let _open = session;
                let mut r = vv_engine::media_io::VideoReader::open(std::path::Path::new(&file), Default::default()).ok()?;
                let f = r.frame(time, Some((1280, 720)), vv_core::model::ColorMode::Rec709).ok()?;
                Some(vv_engine::ai::faces::find(&f))
            })
            .await;
        cx.update(|cx| {
            let best = faces.into_iter().flatten().max_by(|a, b| (a.0[2] * a.0[3]).total_cmp(&(b.0[2] * b.0[3])));
            let Some(([x, y, w, h], _)) = best else { return toast(Tone::Info, "No face is found in this frame. Move the playhead to one that shows it.", cx) };
            // A little room, so that the hair is inside.
            let v = |a: f32, b: f32| vv_core::Param::from([f64::from(a), f64::from(b)]);
            let params = ParamMap::from([("center".to_string(), v(x + w / 2., y + h / 2.)), ("size".to_string(), v(w * 1.35, h * 1.35))]);
            add(c.id, MaskShape::Ellipse, Some("Face"), params, cx);
        });
    })
    .detach();
}

/// Why a mask cannot be added.
pub fn no_add(cx: &App) -> Option<SharedString> {
    owner(cx).is_none().then(|| "Select a clip with a picture first".into())
}

/// Why the picture of the clip cannot be read frame by frame.
pub fn no_file(cx: &App) -> Option<SharedString> {
    let Some(c) = owner(cx) else { return no_add(cx) };
    let s = app(cx).read(cx);
    match source(&s.project, &c.content).and_then(|m| s.project.media(m.0)) {
        None => return Some("This works on a clip that shows a file".into()),
        Some(m) if m.kind == vv_core::model::MediaKind::Image => return Some("A still picture does not move".into()),
        _ => {}
    }
    (!c.contains(s.playhead())).then(|| "Move the playhead over the clip first".into())
}

/// Why the chosen mask cannot be tracked on, or back.
pub fn no_track(back: bool, cx: &App) -> Option<SharedString> {
    if let Some(why) = no_add(cx) {
        return Some(why);
    }
    let c = owner(cx)?;
    let Some(m) = chosen(&c, cx) else { return Some("Add a mask first".into()) };
    if !shape::has_place(&m.shape) {
        return Some("This mask is found anew in every frame, so there is nothing to track".into());
    }
    if let Some(why) = no_file(cx) {
        return Some(why);
    }
    if cx.try_global::<State>().is_some_and(|s| s.run.is_some()) {
        return Some("A mask is being tracked".into());
    }
    let at = app(cx).read(cx).playhead() - c.start;
    match back {
        true if at == 0 => Some("The playhead is on the first frame of the clip".into()),
        false if at >= c.duration - 1 => Some("The playhead is on the last frame of the clip".into()),
        _ => None,
    }
}

pub fn track(back: bool, cx: &mut App) {
    if no_track(back, cx).is_some() {
        return;
    }
    let Some(c) = owner(cx) else { return };
    if let Some(m) = chosen(&c, cx) {
        follow::start(&c, m, back, cx);
    }
}

/// The film with only the chosen mask, white on black.
fn only_the_mask(p: &Project, clip: Id, mask: Id) -> Option<Project> {
    let mut p = p.clone();
    let s = Arc::make_mut(p.sequences.iter_mut().find(|s| s.find_clip(clip).is_some())?);
    s.settings.background = "#000000".into();
    let matte = match s.find_clip(clip)?.1.masks.iter().find(|m| m.id == mask)?.shape {
        MaskShape::Matte { clip, .. } => Some(clip),
        _ => None,
    };
    // The clip that gives the shape has to stay, and nothing else.
    s.tracks.retain(|t| t.kind != TrackKind::Video || t.clips.iter().any(|c| c.id == clip || Some(c.id) == matte));
    for t in s.tracks.iter_mut().filter(|t| t.kind == TrackKind::Video) {
        let t = Arc::make_mut(t);
        t.transitions.clear();
        t.clips.retain(|c| c.id == clip || Some(c.id) == matte);
        if t.clips.iter().any(|c| c.id == clip) {
            (t.hidden, t.solo) = (false, false);
        }
        for c in t.clips.iter_mut().filter(|c| c.id == clip) {
            let c = Arc::make_mut(c);
            c.effects.clear();
            c.transform.remove("opacity");
            c.blend = Default::default();
            c.enabled = true;
            c.masks.retain(|m| m.id == mask);
            for m in &mut c.masks {
                (m.enabled, m.cuts_layer, m.mode) = (true, true, MaskMode::Add);
            }
            // The masks of the subject and of another clip are read from the picture, so it goes in and white comes out.
            let node = |id: Id, kind: NodeKind, params: ParamMap| Node { id, kind, params, inputs: vec![], position: [0., 0.] };
            let white = ParamMap::from([("color".to_string(), "#ffffff".into())]);
            let g = Graph { nodes: vec![node(1, NodeKind::Source, ParamMap::new()), node(2, NodeKind::Generator("solid".into()), white)], output: 2 };
            c.graph = Some(g.into());
        }
    }
    Some(p)
}

fn wish(cx: &App) -> Option<Wish> {
    if !is_open(cx) || !only(cx) {
        return None;
    }
    let c = owner(cx)?;
    let at = transport(cx).read(cx).frame;
    if !c.contains(at) {
        return None;
    }
    let (clip, mask) = (c.id, chosen(&c, cx)?.id);
    Some(Wish { name: format!("mask {clip} {mask}"), version: Arc::new(move |p| only_the_mask(p, clip, mask)) })
}

pub fn over_picture(cx: &mut App) -> Option<AnyView> {
    wish(cx)?;
    if cx.default_global::<State>().cover.is_none() {
        let cover = Cover::new(wish, cx);
        cx.default_global::<State>().cover = Some(cover);
    }
    cx.global::<State>().cover.clone().map(AnyView::from)
}

/// Opens the tool and adds a mask to the clip.
fn add_here(shape: MaskShape, cx: &mut App) {
    if let Some(c) = owner(cx) {
        app(cx).update(cx, |s, cx| s.show_tool(TOOL, cx));
        add(c.id, shape, None, ParamMap::new(), cx);
    }
}

pub fn register(r: &mut Registry) {
    let group = "Effects and settings";
    r.command(command("inspector.mask_rectangle", "Add a rectangle mask", group, "square", |_, cx| add_here(MaskShape::Rectangle, cx)).needs(|cx| no_add(cx).is_none(), PICTURE));
    r.command(command("inspector.mask_ellipse", "Add an ellipse mask", group, "circle", |_, cx| add_here(MaskShape::Ellipse, cx)).needs(|cx| no_add(cx).is_none(), PICTURE));
    r.command(
        command("masks.draw", "Draw a mask", group, "vector-bezier", |_, cx| {
            app(cx).update(cx, |s, cx| s.show_tool(TOOL, cx));
            turn_pen(cx);
        })
        .needs(|cx| no_add(cx).is_none(), PICTURE),
    );
    r.command(
        command("masks.only", "Show only the mask", group, "mask", |_, cx| State::change(cx, |s| s.only = !s.only))
            .needs(|cx| is_open(cx) && owner(cx).is_some_and(|c| !c.masks.is_empty()), "Open Masks and tracking on a clip with a mask first")
            .checked(only),
    );
    r.command(
        command("masks.track_on", "Track the mask on", group, "chevrons-right", |_, cx| track(false, cx))
            .needs_so(|cx| no_track(false, cx).is_none(), |cx| no_track(false, cx).unwrap_or_default()),
    );
    r.command(
        command("masks.track_back", "Track the mask back", group, "chevrons-left", |_, cx| track(true, cx))
            .needs_so(|cx| no_track(true, cx).is_none(), |cx| no_track(true, cx).unwrap_or_default()),
    );
}

const PICTURE: &str = "Select a clip with a picture first";

#[cfg(test)]
mod tests {
    use vv_core::Editor;
    use vv_core::edit::{NewClip, Placement};

    use super::*;

    #[test]
    fn only_the_mask_is_white_on_black_and_everything_else_is_gone() {
        let mut e = Editor::new(Project::new("test"));
        let sequence = e.project().active_sequence;
        let mut clips = vec![];
        for _ in 0..3 {
            let track = e.apply(Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().first();
            let new = NewClip::new(Content::Generator { kind: "solid".into() }, 0);
            clips.push(e.apply(Command::AddClip { track, clip: Box::new(new), placement: Placement::Overwrite }).unwrap().first());
        }
        let mut masks = vec![];
        for shape in [MaskShape::Ellipse, MaskShape::Matte { clip: clips[2], luma: true }] {
            let patch = MaskPatch { cuts_layer: Some(false), enabled: Some(false), mode: Some(MaskMode::Subtract), ..Default::default() };
            masks.push(e.apply(Command::AddMask { clip: clips[1], shape, params: ParamMap::new(), patch }).unwrap().first());
        }
        let p = only_the_mask(e.project(), clips[1], masks[0]).unwrap();
        let all: Vec<_> = p.active().tracks_of(TrackKind::Video).flat_map(|t| &t.clips).collect();
        assert_eq!(all.len(), 1);
        let [m] = &all[0].masks[..] else { panic!("one mask") };
        assert_eq!((m.id, m.enabled, m.cuts_layer, m.mode), (masks[0], true, true, MaskMode::Add), "also a mask that is off is shown");
        assert_eq!(p.active().settings.background, "#000000");
        let p = only_the_mask(e.project(), clips[1], masks[1]).unwrap();
        let left: Vec<Id> = p.active().tracks_of(TrackKind::Video).flat_map(|t| &t.clips).map(|c| c.id).collect();
        assert_eq!(left, [clips[1], clips[2]], "a mask from another clip needs that clip");
    }
}
