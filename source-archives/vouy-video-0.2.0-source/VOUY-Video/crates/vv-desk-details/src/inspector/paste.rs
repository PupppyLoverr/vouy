//! "Paste settings": which parts a copied clip can give, the commands that put them on other clips, and the popover
//! that asks (`docs/design.md`, 6.1).

use std::sync::Arc;

use gpui::{App, Context, FocusHandle, Focusable, IntoElement, Render, Window, div, prelude::*, px};
use vv_core::edit::{ClipPatch, MaskPatch, Target};
use vv_core::model::{Clip, Content, Effect, Mask, Speed, TrackKind};
use vv_core::registry::{self, Def};
use vv_core::{Command, Id, Param, ParamMap, Project};

use super::near::find_clip;
use super::spot::content_def;
use crate::edits;
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Colour,
    Sound,
    Movement,
    Effects,
    Masks,
    Speed,
    /// How the words of a title, a counter or a caption look.
    Letters,
}

impl Part {
    pub const ALL: [Part; 7] = [Part::Colour, Part::Sound, Part::Movement, Part::Effects, Part::Masks, Part::Speed, Part::Letters];

    pub fn name(self) -> &'static str {
        match self {
            Part::Colour => "Colour",
            Part::Sound => "Sound",
            Part::Movement => "Movement",
            Part::Effects => "Effects",
            Part::Masks => "Masks",
            Part::Speed => "Speed",
            Part::Letters => "Text",
        }
    }

    /// The part that belongs to an open tool. Only that one is ticked at first.
    pub fn of_tool(tool: &str) -> Option<Part> {
        Some(match tool {
            "colour" => Part::Colour,
            "sound" => Part::Sound,
            "movement" => Part::Movement,
            "effects" => Part::Effects,
            "masks" => Part::Masks,
            "words" => Part::Letters,
            _ => return None,
        })
    }
}

/// Effects that the tool Colour works with. Everything else belongs to Effects.
const COLOUR: [&str; 13] =
    ["denoise", "color", "wheels", "curves", "hue_curves", "qualifier", "lut", "match", "sharpen", "halation", "glow", "vignette", "film_grain"];

pub fn is_colour(kind: &str) -> bool {
    COLOUR.contains(&kind)
}

/// The copied clip, taken apart.
pub struct Source {
    picture: Option<Arc<Clip>>,
    /// The clip whose sound counts: the copied one or its partner.
    sound: Option<Arc<Clip>>,
    main: Arc<Clip>,
}

impl Source {
    pub fn new(from: &Project, clip: Id) -> Option<Self> {
        let (s, track, main) = from.find_clip(clip)?;
        let partner = |kind: TrackKind| main.link.and_then(|l| s.tracks_of(kind).flat_map(|t| &t.clips).find(|c| c.link == Some(l))).cloned();
        let audio = track.kind == TrackKind::Audio;
        Some(Source {
            picture: if audio { None } else { Some(main.clone()) },
            sound: if audio { Some(main.clone()) } else { partner(TrackKind::Audio) },
            main: main.clone(),
        })
    }

    /// What this clip has that others can take.
    pub fn parts(&self) -> Vec<Part> {
        Part::ALL
            .into_iter()
            .filter(|p| match (p, &self.picture, &self.sound) {
                (Part::Colour, Some(c), _) => c.effects.iter().any(|e| is_colour(&e.kind)),
                (Part::Effects, Some(c), _) => c.effects.iter().any(|e| !is_colour(&e.kind)),
                (Part::Masks, Some(c), _) => !c.masks.is_empty(),
                (Part::Movement, Some(c), _) => {
                    !c.transform.is_empty() || c.blend != Default::default() || c.three_d || c.motion_blur
                }
                (Part::Sound, _, Some(c)) => !c.audio.params.is_empty() || !c.audio.effects.is_empty(),
                (Part::Speed, ..) => !self.main.speed.is_normal() || self.main.speed.ramp.is_some(),
                (Part::Letters, Some(c), _) => content_def(c).is_some_and(|d| d.param("font").is_some()) && c.params.keys().any(|k| k != "text"),
                _ => false,
            })
            .collect()
    }
}

/// Sets every setting of a group to what the source has. What the source never touched goes back to its default.
fn settings(clip: Id, group: &str, def: &Def, from: &ParamMap, to: &ParamMap, out: &mut Vec<Command>) {
    for d in &def.params {
        let (a, b) = (from.get(d.key), to.get(d.key));
        if a == b {
            continue;
        }
        let path = format!("{group}.{}", d.key);
        if b.is_some_and(|b| b.expr.is_some()) {
            out.push(Command::SetExpression { clip, path: path.clone(), expression: None });
        }
        let new = a.cloned().unwrap_or_else(|| Param::from(d.default_value()));
        out.push(Command::SetParam { clip, path: path.clone(), value: new.value.clone() });
        out.extend(new.keys.iter().map(|k| Command::SetKey { clip, path: path.clone(), frame: k.t, value: k.v.clone(), ease: Some(k.ease) }));
        if new.expr.is_some() {
            out.push(Command::SetExpression { clip, path, expression: new.expr });
        }
    }
}

/// Clips that can take a part.
fn takes(p: &Project, id: Id, part: Part, from: &Source) -> bool {
    let Some((t, c)) = find_clip(p.active(), id) else { return false };
    let sound = t.kind == TrackKind::Audio;
    !t.locked
        && id != from.main.id
        && match part {
            Part::Sound => sound,
            Part::Speed => matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. }) && p.title_of(c).is_none(),
            Part::Letters => std::mem::discriminant(&c.content) == std::mem::discriminant(&from.main.content) && content_def(c).is_some(),
            _ => !sound && !matches!(c.content, Content::Camera),
        }
}

/// The parts of the source that at least one of the clips can take.
pub fn offered(p: &Project, from: &Source, to: &[Id]) -> Vec<Part> {
    from.parts().into_iter().filter(|part| to.iter().any(|id| takes(p, *id, *part, from))).collect()
}

/// The commands that put these parts on the clips. What a clip had of a part goes. Effects and masks get their ids only
/// when the commands run, so [`finish`] says the rest.
pub fn plan(p: &Project, from: &Source, to: &[Id], parts: &[Part], ripple: bool) -> Vec<Command> {
    let (s, mut out) = (p.active(), vec![]);
    let mut speeds = std::collections::HashSet::new();
    for id in to {
        let Some((_, c)) = find_clip(s, *id) else { continue };
        let id = *id;
        let wants = |part: Part| parts.contains(&part) && takes(p, id, part, from);
        if wants(Part::Speed) && c.link.is_none_or(|l| speeds.insert(l)) {
            out.push(Command::SetSpeed { id, speed: Speed { ..from.main.speed.clone() }, ripple, keep_length: false, linked: true });
        }
        if let (true, Some(a)) = (wants(Part::Sound), &from.sound) {
            settings(id, "audio", &registry::STRIP, &a.audio.params, &c.audio.params, &mut out);
            out.extend(c.audio.effects.iter().map(|e| Command::RemoveEffect { effect: e.id }));
            let target = Target::ClipAudio { id };
            out.extend(a.audio.effects.iter().map(|e| Command::AddEffect { target, kind: e.kind.clone(), params: e.params.clone(), index: None }));
        }
        let Some(a) = &from.picture else { continue };
        if wants(Part::Movement) {
            settings(id, "transform", &registry::TRANSFORM, &a.transform, &c.transform, &mut out);
            let patch = ClipPatch { blend: Some(a.blend), three_d: Some(a.three_d), motion_blur: Some(a.motion_blur), ..Default::default() };
            out.push(Command::UpdateClips { ids: vec![id], patch: Box::new(patch) });
        }
        if let (true, Some(def)) = (wants(Part::Letters), content_def(a)) {
            let own = |m: &ParamMap| m.iter().filter(|(k, _)| *k != "text").map(|(k, v)| (k.clone(), v.clone())).collect::<ParamMap>();
            settings(id, "content", def, &own(&a.params), &own(&c.params), &mut out);
        }
        if wants(Part::Masks) {
            out.extend(c.masks.iter().map(|m| Command::RemoveMask { id: m.id }));
        }
        out.extend(c.effects.iter().filter(|e| wants(part_of(e))).map(|e| Command::RemoveEffect { effect: e.id }));
        if wants(Part::Masks) {
            out.extend(a.masks.iter().map(|m| Command::AddMask { clip: id, shape: m.shape.clone(), params: m.params.clone(), patch: patch_of(m) }));
        }
        // Colour comes before the effects, as the clip shows it in Colour and in Effects.
        let mut colours = 0;
        for e in a.effects.iter().filter(|e| wants(part_of(e))) {
            let alone = is_colour(&e.kind) && !wants(Part::Effects);
            let index = alone.then_some(colours);
            colours += usize::from(alone);
            out.push(Command::AddEffect { target: Target::Clip { id }, kind: e.kind.clone(), params: e.params.clone(), index });
        }
    }
    out
}

fn part_of(e: &Effect) -> Part {
    if is_colour(&e.kind) { Part::Colour } else { Part::Effects }
}

fn patch_of(m: &Mask) -> MaskPatch {
    MaskPatch { name: Some(m.name.clone()), mode: Some(m.mode), invert: Some(m.invert), enabled: Some(m.enabled), cuts_layer: Some(m.cuts_layer), ..Default::default() }
}

/// What can be said once the pasted effects and masks have their ids: which of them are off, and which effects work
/// inside a mask. `after` is the film after [`plan`].
pub fn finish(before: &Project, after: &Project, from: &Source, to: &[Id], parts: &[Part]) -> Vec<Command> {
    let mut out = vec![];
    for id in to {
        let (Some((_, was)), Some((_, is))) = (find_clip(before.active(), *id), find_clip(after.active(), *id)) else { continue };
        let fresh = |old: &[Effect], new: &[Effect]| new.iter().map(|e| e.id).filter(|id| !old.iter().any(|o| o.id == *id)).collect::<Vec<_>>();
        if let (true, Some(a)) = (parts.contains(&Part::Sound) && takes(before, *id, Part::Sound, from), &from.sound) {
            for (e, new) in a.audio.effects.iter().zip(fresh(&was.audio.effects, &is.audio.effects)) {
                out.extend((!e.enabled).then_some(Command::EnableEffect { effect: new, enabled: false }));
            }
        }
        let Some(a) = from.picture.as_ref().filter(|_| takes(before, *id, Part::Effects, from)) else { continue };
        let masks: Vec<Id> = is.masks.iter().map(|m| m.id).filter(|id| !was.masks.iter().any(|o| o.id == *id)).collect();
        let pasted = a.effects.iter().filter(|e| parts.contains(&part_of(e)));
        for (e, new) in pasted.zip(fresh(&was.effects, &is.effects)) {
            out.extend((!e.enabled).then_some(Command::EnableEffect { effect: new, enabled: false }));
            let inside: Vec<Id> = e.masks.iter().filter_map(|m| masks.get(a.masks.iter().position(|x| x.id == *m)?).copied()).collect();
            out.extend((!inside.is_empty()).then_some(Command::SetEffectMasks { effect: new, masks: inside }));
        }
    }
    out
}

/// The popover with the parts.
struct Choice {
    focus: FocusHandle,
    from: Source,
    to: Vec<Id>,
    parts: Vec<(Part, bool)>,
}

/// The clips that the selection means, with the sound that belongs to them.
fn targets(cx: &App) -> Vec<Id> {
    let s = app(cx).read(cx);
    s.with_partners(&s.selection.clips, true)
}

pub fn open(place: Place, window: &mut Window, cx: &mut App) {
    let Some(from) = edits::copied_clip(cx).and_then(|(film, clip)| Source::new(&film, clip)) else {
        return toast(Tone::Info, "Copy a clip first.", cx);
    };
    let to = targets(cx);
    let s = app(cx).read(cx);
    let (parts, tool) = (offered(&s.project, &from, &to), s.frame.tool.clone());
    if parts.is_empty() {
        let same = to.iter().all(|id| *id == from.main.id);
        let text = if same { "Select another clip to paste the settings on." } else { "The copied clip has no settings that the selected one can take." };
        return toast(Tone::Info, text, cx);
    }
    let own = tool.as_deref().and_then(Part::of_tool).filter(|p| parts.contains(p));
    let parts = parts.into_iter().map(|p| (p, own.is_none_or(|o| o == p))).collect();
    let view = cx.new(|cx| Choice { focus: cx.focus_handle(), from, to, parts });
    popover("Paste settings", place, view, window, cx);
}

/// Puts the parts on the clips as one step.
fn paste(from: &Source, to: &[Id], parts: &[Part], ripple: bool, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let before = s.project.clone();
        let mut list = plan(&before, from, to, parts, ripple);
        if list.is_empty() {
            return;
        }
        if let Ok((after, _)) = s.session.preview(&list) {
            list.extend(finish(&before, &after, from, to, parts));
        }
        s.edit_all("Paste settings", list, cx);
    });
}

impl Choice {
    fn go(&self, window: &mut Window, cx: &mut Context<Self>) {
        let parts: Vec<Part> = self.parts.iter().filter(|p| p.1).map(|p| p.0).collect();
        if parts.is_empty() {
            return;
        }
        let ripple = super::kept(cx).ripple;
        paste(&self.from, &self.to, &parts, ripple, cx);
        window.defer(cx, |window, cx| _ = close_top(window, cx));
    }
}

impl Focusable for Choice {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Choice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let me = cx.entity();
        let none = !self.parts.iter().any(|p| p.1);
        let boxes: Vec<_> = self
            .parts
            .iter()
            .enumerate()
            .map(|(i, (part, on))| {
                let me = me.clone();
                let tick = move |on: bool, _: &mut Window, cx: &mut App| {
                    me.update(cx, |c, cx| {
                        c.parts[i].1 = on;
                        cx.notify();
                    })
                };
                h().h(z.h_row).child(checkbox(part.name(), *on, part.name(), tick, cx))
            })
            .collect();
        let go = button("paste", "Paste").primary().wide();
        let go = if none { go.off_because("Tick a part first") } else { go };
        let run = cx.listener(|c, _: &gpui::ClickEvent, window, cx| c.go(window, cx));
        panel_box(cx)
            .track_focus(&self.focus)
            // Opened by its key, it is answered by a key. A box that Tab has reached takes Enter for itself.
            .on_key_down(cx.listener(|c, e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "enter" && c.focus.is_focused(window) {
                    cx.stop_propagation();
                    c.go(window, cx);
                }
            }))
            .occlude()
            .w(px(240.))
            .p(px(12.))
            .child(z.label.on(div()).pb(px(4.)).text_color(t.dim).truncate().child(format!("From {}", self.from.main.name)))
            .children(boxes)
            .child(div().pt(px(8.)).child(go.on_click(run)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::model::MaskShape;
    use vv_core::{Editor, Value};

    fn add(e: &mut Editor, kind: &str, start: i64) -> Id {
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let mut c = NewClip::new(Content::Generator { kind: kind.into() }, start);
        c.duration = Some(50);
        e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0]
    }

    /// A clip with something of each part, and two that are plain but for one effect each.
    fn film() -> (Editor, Id, [Id; 2]) {
        let mut e = Editor::new(Project::new("Test"));
        let (a, b, c) = (add(&mut e, "title", 0), add(&mut e, "title", 100), add(&mut e, "title", 200));
        let target = Target::Clip { id: a };
        let fx = |e: &mut Editor, target, kind: &str, key: &str, v: f64| {
            let params = ParamMap::from([(key.to_string(), Param::from(Value::Num(v)))]);
            e.apply(Command::AddEffect { target, kind: kind.into(), params, index: None }).unwrap().created[0]
        };
        fx(&mut e, target, "color", "exposure", 0.5);
        let blur = fx(&mut e, target, "gaussian_blur", "radius", 12.);
        fx(&mut e, target, "vignette", "amount", 20.);
        let mask = e.apply(Command::AddMask { clip: a, shape: MaskShape::Ellipse, params: ParamMap::new(), patch: MaskPatch { invert: Some(true), ..Default::default() } }).unwrap().created[0];
        e.apply(Command::SetEffectMasks { effect: blur, masks: vec![mask] }).unwrap();
        e.apply(Command::EnableEffect { effect: blur, enabled: false }).unwrap();
        e.apply(Command::SetParam { clip: a, path: "transform.rotation".into(), value: 30.0.into() }).unwrap();
        for (frame, v) in [(0, 0.), (20, 100.)] {
            e.apply(Command::SetKey { clip: a, path: "transform.opacity".into(), frame, value: v.into(), ease: None }).unwrap();
        }
        e.apply(Command::SetParam { clip: a, path: "content.size".into(), value: 80.0.into() }).unwrap();
        for id in [b, c] {
            fx(&mut e, Target::Clip { id }, "invert", "mix", 100.);
            e.apply(Command::SetParam { clip: id, path: "transform.skew".into(), value: 5.0.into() }).unwrap();
        }
        (e, a, [b, c])
    }

    /// Pastes as the window does, and says which kinds of effects the clip has then.
    fn put(e: &mut Editor, a: Id, to: &[Id], parts: &[Part]) -> Vec<String> {
        let before = e.project().clone();
        let from = Source::new(&before, a).unwrap();
        let first = plan(&before, &from, to, parts, false);
        let mut trial = Editor::new((*before).clone());
        super::super::all_at_once(&mut trial, first.clone());
        let rest = finish(&before, trial.project(), &from, to, parts);
        super::super::all_at_once(e, first.into_iter().chain(rest).collect());
        clip(e, to[0]).effects.iter().map(|e| e.kind.clone()).collect()
    }

    fn clip(e: &Editor, id: Id) -> Clip {
        e.project().active().find_clip(id).unwrap().1.as_ref().clone()
    }

    #[test]
    fn the_parts_are_those_the_copied_clip_has() {
        let (mut e, a, to) = film();
        let p = e.project().clone();
        let from = Source::new(&p, a).unwrap();
        assert_eq!(offered(&p, &from, &to), [Part::Colour, Part::Movement, Part::Effects, Part::Masks, Part::Letters]);
        assert_eq!(offered(&p, &from, &[a]), [], "a clip does not take its own");
        let plain = add(&mut e, "solid", 300);
        let p = e.project().clone();
        assert_eq!(offered(&p, &Source::new(&p, plain).unwrap(), &to), []);
        assert_eq!((Part::of_tool("colour"), Part::of_tool("settings")), (Some(Part::Colour), None));
    }

    #[test]
    fn only_the_parts_that_were_ticked_are_pasted() {
        let (mut e, a, to) = film();
        assert_eq!(put(&mut e, a, &to, &[Part::Colour]), ["color", "vignette", "invert"], "colour stands before the effects");
        assert!(clip(&e, to[0]).masks.is_empty() && clip(&e, to[0]).transform["skew"].value.num() == 5.);
        e.undo();
        assert_eq!(put(&mut e, a, &to, &[Part::Effects]), ["gaussian_blur"], "the effect that was there goes");
        assert!(!clip(&e, to[1]).effects[0].enabled && clip(&e, to[1]).effects[0].masks.is_empty());
        e.undo();
        assert_eq!(put(&mut e, a, &to, &[Part::Movement]), ["invert"]);
        let c = clip(&e, to[1]);
        assert_eq!((c.transform["rotation"].value.num(), c.transform["skew"].value.num(), c.transform["opacity"].keys.len()), (30., 0., 2));
        assert_eq!(c.params.get("size"), None);
        e.undo();
        put(&mut e, a, &to, &[Part::Letters]);
        assert_eq!(clip(&e, to[0]).params["size"].value.num(), 80.);
        e.undo();
        assert_eq!(clip(&e, to[0]).effects.len(), 1, "each paste was one step");
    }

    #[test]
    fn effects_find_their_masks_again() {
        let (mut e, a, to) = film();
        assert_eq!(put(&mut e, a, &to, &[Part::Colour, Part::Effects, Part::Masks]), ["color", "gaussian_blur", "vignette"], "in the order of the copied clip");
        for id in to {
            let c = clip(&e, id);
            assert!(c.masks.len() == 1 && c.masks[0].invert);
            assert_eq!(c.effects[1].masks, [c.masks[0].id], "its own mask, not that of the copied clip");
            assert_eq!([c.effects[0].enabled, c.effects[1].enabled], [true, false]);
            assert_eq!(c.effects[1].params["radius"].value.num(), 12.);
        }
    }

    #[test]
    fn sound_goes_to_the_sound_of_a_clip() {
        let mut e = Editor::new(Project::new("Test"));
        let track = e.project().active().tracks_of(TrackKind::Audio).next().unwrap().id;
        let sequence = e.apply(Command::AddSequence { name: "Inner".into(), settings: None }).unwrap().created[0];
        let within = e.project().sequence(sequence).unwrap().tracks_of(TrackKind::Video).next().unwrap().id;
        let mut long = NewClip::new(Content::Generator { kind: "solid".into() }, 0);
        long.duration = Some(100);
        e.apply(Command::AddClip { track: within, clip: Box::new(long), placement: Placement::Overwrite }).unwrap();
        let mut add = |start: i64| {
            let mut c = NewClip::new(Content::Sequence { sequence }, start);
            c.duration = Some(50);
            e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0]
        };
        let (a, b) = (add(0), add(100));
        e.apply(Command::SetParam { clip: a, path: "audio.volume".into(), value: Value::Num(-6.) }).unwrap();
        e.apply(Command::SetSpeed { id: a, speed: Speed { rate: 2., ..Default::default() }, ripple: false, keep_length: false, linked: true }).unwrap();
        let p = e.project().clone();
        let from = Source::new(&p, a).unwrap();
        assert_eq!(offered(&p, &from, &[b]), [Part::Sound, Part::Speed]);
        super::super::all_at_once(&mut e, plan(&p, &from, &[b], &[Part::Sound], false));
        let (_, c) = e.project().active().find_clip(b).unwrap();
        assert_eq!((c.audio.params["volume"].value.num(), c.speed.rate, c.duration), (-6., 1., 50));
        let p = e.project().clone();
        super::super::all_at_once(&mut e, plan(&p, &from, &[b], &[Part::Speed], false));
        assert_eq!(e.project().active().find_clip(b).unwrap().1.duration, 25);
    }
}
