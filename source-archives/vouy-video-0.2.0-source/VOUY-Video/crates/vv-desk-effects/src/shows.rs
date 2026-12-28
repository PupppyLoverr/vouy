//! What the picture shows while the tool Effects is open: the film as it is, one step of a graph, or the clip without its
//! effects.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Entity, Global, SharedString, Window, prelude::*, px};
use vv_core::model::{Clip, NodeKind, Sequence, TrackKind};
use vv_core::{Id, Project, registry};

use crate::cover::{Cover, Wish};
use crate::nodes::graph::{self, find};
use crate::nodes::{name_of, owner};
use crate::state::{app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{button, choice, h, segmented};

/// What was chosen for the picture and which steps of the graph are chosen, both for one clip.
#[derive(Default)]
struct Shows {
    clip: Option<Id>,
    steps: Vec<Id>,
    /// "This step" and not "The end".
    step: bool,
    before: bool,
    cover: Option<Entity<Cover>>,
}

impl Global for Shows {}

pub fn answer() {
    crate::asks::effects::answer(crate::asks::effects::Answers {
        over_picture: |cx| {
            wish(cx)?;
            if cx.default_global::<Shows>().cover.is_none() {
                let cover = Cover::new(wish, cx);
                cx.default_global::<Shows>().cover = Some(cover);
            }
            cx.global::<Shows>().cover.clone().map(AnyView::from)
        },
        words,
        beside_time,
        before,
        turn_before,
        no_before,
    });
}

fn told(cx: &mut App) {
    app(cx).update(cx, |_, cx| cx.notify());
}

/// The state for the clip that the tool works on. Another clip starts with the end of its graph and no chosen step.
fn of(clip: Id, cx: &App) -> Option<&Shows> {
    cx.try_global::<Shows>().filter(|s| s.clip == Some(clip))
}

fn change(clip: Id, cx: &mut App, f: impl FnOnce(&mut Shows)) {
    let s = cx.default_global::<Shows>();
    if s.clip != Some(clip) {
        *s = Shows { clip: Some(clip), cover: s.cover.take(), ..Default::default() };
    }
    f(s);
    told(cx);
}

/// The chosen steps of the graph of a clip.
pub fn steps(clip: Id, cx: &App) -> Vec<Id> {
    of(clip, cx).map(|s| s.steps.clone()).unwrap_or_default()
}

pub fn choose(clip: Id, steps: Vec<Id>, cx: &mut App) {
    if self::steps(clip, cx) != steps {
        change(clip, cx, |s| s.steps = steps);
    }
}

fn is_open(cx: &App) -> bool {
    app(cx).read(cx).frame.tool.as_deref() == Some("effects")
}

/// The one step that the picture can show.
fn step(c: &Clip, cx: &App) -> Option<Id> {
    let g = c.graph.as_ref()?;
    match steps(c.id, cx)[..] {
        [id] if find(g, id).is_some() => Some(id),
        _ => None,
    }
}

fn before(cx: &App) -> bool {
    is_open(cx) && owner(cx).is_some_and(|c| of(c.id, cx).is_some_and(|s| s.before))
}

fn no_before(cx: &App) -> Option<SharedString> {
    let has = owner(cx).is_some_and(|c| !c.effects.is_empty() || c.graph.is_some());
    (!has).then(|| "Select a clip that has effects first".into())
}

fn turn_before(cx: &mut App) {
    if let Some(c) = owner(cx) {
        let now = before(cx);
        change(c.id, cx, |s| s.before = !now);
    }
}

/// The step that the picture shows, where it does not show the end.
fn shown(c: &Clip, cx: &App) -> Option<Id> {
    step(c, cx).filter(|_| of(c.id, cx).is_some_and(|s| s.step))
}

fn wish(cx: &App) -> Option<Wish> {
    if !is_open(cx) {
        return None;
    }
    let c = owner(cx)?;
    let at = transport(cx).read(cx).frame;
    if at < c.start || at >= c.end() {
        return None;
    }
    let clip = c.id;
    if of(clip, cx)?.before {
        return Some(Wish { name: format!("before {clip}"), version: Arc::new(move |p| without_effects(p, clip)) });
    }
    let id = shown(&c, cx)?;
    Some(Wish { name: format!("step {clip} {id}"), version: Arc::new(move |p| at_step(p, clip, id)) })
}

fn words(cx: &App) -> Option<SharedString> {
    if !is_open(cx) || transport(cx).read(cx).playing {
        return None;
    }
    let c = owner(cx)?;
    if before(cx) {
        return Some("Before".into());
    }
    let g = c.graph.as_ref()?;
    Some(match shown(&c, cx).and_then(|id| find(g, id)) {
        Some(n) => name_of(n, &c),
        None => "The end of the graph".into(),
    })
}

fn beside_time(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let c = owner(cx)?;
    c.graph.as_ref()?;
    let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
    let one = step(&c, cx).is_some();
    let on = shown(&c, cx).is_some() as usize;
    let clip = c.id;
    let why = (!one).then(|| "Choose one step of the graph first".into());
    // Beside a narrow picture there is room for one word.
    if window.viewport_size().width < px(1500.) {
        let one = button("this-step", "This step").ghost().active(on == 1).off(why).tip("The picture shows this step and not the end");
        return Some(one.on_click(move |_, _, cx| change(clip, cx, |s| (s.step, s.before) = (on == 0, false))).into_any_element());
    }
    let pick = segmented("picture-shows", vec![choice("The end"), choice("This step").off(why)], on, move |i, _, cx| {
        change(clip, cx, |s| (s.step, s.before) = (i == 1, false));
    });
    Some(h().gap(s.gap_rows).child(s.body.on(gpui::div()).text_color(t.dim).child("Picture shows")).child(pick).into_any_element())
}

fn with_clip(p: &Project, clip: Id, work: impl FnOnce(&mut Clip)) -> Option<Project> {
    let mut p = p.clone();
    let s: &mut Sequence = Arc::make_mut(p.sequences.iter_mut().find(|s| s.find_clip(clip).is_some())?);
    let t = s.tracks.iter_mut().find(|t| t.clips.iter().any(|c| c.id == clip))?;
    let c = Arc::make_mut(t).clips.iter_mut().find(|c| c.id == clip)?;
    work(Arc::make_mut(c));
    Some(p)
}

fn without_effects(p: &Project, clip: Id) -> Option<Project> {
    with_clip(p, clip, |c| {
        c.effects.clear();
        c.graph = None;
    })
}

/// The film as if the graph ended at a step. A matte, and an effect that cuts something out, are shown as the matte
/// that they make, white on black.
fn at_step(p: &Project, clip: Id, id: Id) -> Option<Project> {
    let mut matte = false;
    let mut out = with_clip(p, clip, |c| {
        let Some(g) = c.graph.as_mut().map(Arc::make_mut) else { return };
        let Some(n) = find(g, id) else { return };
        let cuts = matches!(&n.kind, NodeKind::Effect(k) if registry::effect(k).is_some_and(|d| d.category == "Key and matte"));
        matte = cuts || n.kind == NodeKind::Matte;
        g.output = id;
        if cuts {
            let end = graph::add(g, NodeKind::Matte, [0., 0.], graph::Join::After(id));
            if let Some(n) = g.nodes.iter_mut().find(|n| n.id == end) {
                n.params.insert("channel".into(), "alpha".into());
            }
        }
        if matte {
            c.masks.clear();
        }
    })?;
    if matte {
        let s = Arc::make_mut(out.sequences.iter_mut().find(|s| s.find_clip(clip).is_some())?);
        s.tracks.retain(|t| t.kind != TrackKind::Video || t.clips.iter().any(|c| c.id == clip));
        s.settings.background = "#000000".into();
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use vv_core::edit::{NewClip, Placement, Target};
    use vv_core::model::Content;
    use vv_core::{Command, Editor, ParamMap};

    use super::*;

    fn film(kinds: &[&str]) -> (Project, Id) {
        let mut e = Editor::new(Project::new("test"));
        let sequence = e.project().active_sequence;
        for _ in 0..2 {
            e.apply(Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap();
        }
        let tracks: Vec<Id> = e.project().active().tracks_of(TrackKind::Video).map(|t| t.id).collect();
        let mut id = 0;
        for track in tracks {
            let new = NewClip::new(Content::Generator { kind: "solid".into() }, 0);
            id = e.apply(Command::AddClip { track, clip: Box::new(new), placement: Placement::Overwrite }).unwrap().first();
        }
        for k in kinds {
            e.apply(Command::AddEffect { target: Target::Clip { id }, kind: (*k).into(), params: ParamMap::new(), index: None }).unwrap();
        }
        let c = e.project().active().find_clip(id).unwrap().1.clone();
        e.apply(Command::SetGraph { clip: id, graph: Some(graph::from_effects(&c).0.into()) }).unwrap();
        ((**e.project()).clone(), id)
    }

    #[test]
    fn before_shows_the_clip_without_its_effects_and_leaves_the_film_alone() {
        let (p, id) = film(&["gaussian_blur"]);
        let was = p.clone();
        let c = without_effects(&p, id).unwrap();
        let c = c.active().find_clip(id).unwrap().1.clone();
        assert!(c.effects.is_empty() && c.graph.is_none());
        assert_eq!(p, was);
    }

    #[test]
    fn this_step_ends_the_graph_there_and_shows_the_matte_of_a_green_screen() {
        let (p, id) = film(&["chroma_key", "vignette"]);
        let tracks = p.active().tracks_of(TrackKind::Video).count();
        let end = |p: &Project| {
            let g = p.active().find_clip(id).unwrap().1.graph.clone().unwrap();
            find(&g, g.output).unwrap().clone()
        };
        let all = at_step(&p, id, 3).unwrap();
        assert_eq!(end(&all).kind, NodeKind::Effect("vignette".into()));
        assert_eq!(all.active().tracks_of(TrackKind::Video).count(), tracks);
        let key = at_step(&p, id, 2).unwrap();
        let last = end(&key);
        assert_eq!((last.kind, last.inputs), (NodeKind::Matte, vec![Some(2)]));
        assert_eq!(key.active().tracks_of(TrackKind::Video).count(), 1, "nothing shines through the black of a matte");
    }
}
