//! What an entry does to the film: on the selection, at the cut, or at the playhead. One plan is run by Enter, played
//! by Space, and drawn by the timeline while the entry is dragged.

use gpui::App;
use vv_core::edit::{NewClip, Placement, Target};
use vv_core::model::{Clip, Content, Sequence, Track, TrackKind, TrackRole};
use vv_core::{Command, Id, ParamMap, Project};
use vv_engine::library;

use super::entries::{self, Entry, Make};
use crate::commands::complain;
use crate::edits::{add_effects, free_above, transitions_for};
use crate::library::place;
use crate::prefs;
use crate::state::{AppState, Dragged, Land, Plan as Drop, app, transport};

/// What an entry is meant for.
#[derive(Clone, Debug, Default)]
pub struct Aim {
    /// The selected clips. None means the clip under `at`.
    pub clips: Vec<Id>,
    pub transition: Option<Id>,
    pub at: i64,
    /// From In to Out.
    pub marked: Option<(i64, i64)>,
    /// How long still things and transitions are, in seconds.
    pub still: f64,
    pub cut: f64,
}

impl Aim {
    pub fn of(s: &AppState, cx: &App) -> Self {
        let p = prefs::get(cx);
        // A sound that belongs to a selected picture counts as selected.
        let clips = if s.selection.clips.is_empty() { vec![] } else { s.with_partners(&s.selection.clips, true) };
        Aim { clips, transition: s.selection.transition, at: s.playhead(), marked: s.marked(), still: p.still_seconds, cut: p.transition_seconds }
    }
}

/// The commands of an entry, and what they show.
#[derive(Clone, Debug)]
pub struct Done {
    pub label: String,
    pub commands: Vec<Command>,
    /// The frames that show it.
    pub show: (i64, i64),
    /// Clips that are changed. Where nothing was selected they are selected after it.
    pub clips: Vec<Id>,
    /// The clips that it makes are selected after it.
    pub new: bool,
}

/// The clips an effect goes to: the selected ones of the right kind, or the top one at the playhead.
fn wanted(q: &Sequence, aim: &Aim, sound: bool) -> Vec<Id> {
    let right = |t: &Track| !t.locked && (t.kind == TrackKind::Audio) == sound && t.kind != TrackKind::Caption;
    if !aim.clips.is_empty() {
        return aim.clips.iter().copied().filter(|id| q.find_clip(*id).is_some_and(|(t, _)| right(t))).collect();
    }
    under(q, aim.at, sound).into_iter().collect()
}

/// The clip that is seen at a frame, or the first one that is heard.
fn under(q: &Sequence, at: i64, sound: bool) -> Option<Id> {
    let on = |t: &&std::sync::Arc<Track>| !t.locked && !t.hidden;
    if sound {
        q.tracks_of(TrackKind::Audio).filter(on).find_map(|t| t.clip_at(at)).map(|c| c.id)
    } else {
        q.tracks_of(TrackKind::Video).rev().filter(on).find_map(|t| t.clip_at(at).filter(|c| c.enabled)).map(|c| c.id)
    }
}

/// A few seconds of a clip, from the playhead on when it stands in it.
fn part(c: &Clip, at: i64, long: i64) -> (i64, i64) {
    let from = if (c.start..c.end()).contains(&at) { at.min(c.end() - long).max(c.start) } else { c.start };
    (from, (from + long).min(c.end()))
}

/// Seconds after the start of a title at which its words stand.
const READ_AFTER: f64 = 1.;
const NO_CLIP: &str = "Select a clip, or put the playhead over one.";
const NO_SOUND: &str = "Select a clip with sound, or put the playhead over one.";
const NO_CUT: &str = "Put the playhead near a cut, or select clips.";

/// What an entry would do. `Err` says what is missing. A template is built with [`place::template_commands`] instead.
pub fn plan(e: &Entry, p: &Project, aim: &Aim) -> Result<Done, &'static str> {
    let q = p.active();
    let rate = q.settings.rate;
    let label = format!("Add {}", e.name.to_lowercase());
    let some = rate.frames(5.);
    let on = |clips: Vec<Id>, commands: Vec<Command>, missing: &'static str| {
        let c = clips.first().and_then(|id| q.find_clip(*id)).map(|(_, c)| c).ok_or(missing)?;
        let show = part(c, aim.at, some);
        Ok(Done { label: label.clone(), commands, show, clips, new: false })
    };
    match &e.make {
        Make::Effect { kind, params, sound } => {
            let ids = wanted(q, aim, *sound);
            let row = || std::iter::once((kind, params)).chain(e.more.iter().map(|m| (&m.0, &m.1)));
            let list = ids.iter().flat_map(|id| add_effects(q, *id, *sound, row())).collect();
            on(ids, list, if *sound { NO_SOUND } else { NO_CLIP })
        }
        Make::Motion(id) => {
            let ids = wanted(q, aim, false);
            let list = ids.iter().filter_map(|c| library::motion(id, p, *c)).flatten().collect();
            let mut done = on(ids, list, NO_CLIP)?;
            if let Some((_, c)) = done.clips.first().and_then(|id| q.find_clip(*id)) {
                // A move begins with its clip, and one that leads out ends with it.
                let out = library::asset(id).is_some_and(|a| a.category == "Out");
                done.show = if out { ((c.end() - rate.frames(3.)).max(c.start), c.end()) } else { (c.start, c.end().min(c.start + rate.frames(6.))) };
            }
            Ok(done)
        }
        Make::Letters => {
            let id = wanted(q, aim, false).first().copied().ok_or("Select a clip that the letters will show, or put the playhead over one.")?;
            let commands = place::letters_commands(p, id, &letters_words(p))?;
            let mut done = on(vec![id], commands, NO_CLIP)?;
            done.new = true;
            Ok(done)
        }
        Make::Transition { kind, params, frames } => {
            let length = frames.map_or_else(|| rate.frames(aim.cut), |f| rate.frames(f as f64 / 30.)).max(2);
            let around = |cut: i64| (cut - length / 2 - rate.fps() as i64, cut + length / 2 + rate.fps() as i64);
            if let Some(id) = aim.transition {
                let duration = frames.map(|_| length);
                let change = Command::UpdateTransition { id, kind: Some(kind.clone()), duration, align: None, ease: None, params: Some(params.clone()) };
                let cut = cut_of(q, id).ok_or(NO_CUT)?;
                return Ok(Done { label: "Change the transition".into(), commands: vec![change], show: around(cut), clips: vec![], new: false });
            }
            let list: Vec<Command> = transitions_for(q, &aim.clips, aim.at, kind, length).into_iter().map(|c| with_params(c, params)).collect();
            let cut = list.first().and_then(|c| match c {
                Command::AddTransition { left, right, .. } => cut_between(q, *left, *right),
                _ => None,
            });
            Ok(Done { label, commands: list, show: around(cut.ok_or(NO_CUT)?), clips: vec![], new: false })
        }
        Make::Generator { kind } => {
            let long = rate.frames(aim.still).max(1);
            let mut clip = NewClip::new(Content::Generator { kind: kind.clone() }, aim.at);
            clip.duration = Some(long);
            let mut commands = vec![];
            let track = free_above(q, aim.at, aim.at + long).unwrap_or_else(|| {
                commands.push(Command::AddTrack { sequence: q.id, kind: TrackKind::Video, name: None, index: None, role: None });
                p.next_id
            });
            commands.push(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite });
            Ok(Done { label, commands, show: (aim.at, aim.at + long), clips: vec![], new: true })
        }
        Make::Title(id) => {
            let commands = place::title_commands(p, id, aim.at, &[]).ok_or("This title could not be made.")?;
            Ok(Done { label, commands, show: (aim.at, aim.at + rate.frames(e.seconds.unwrap_or(4.))), clips: vec![], new: true })
        }
        Make::Template(_) => Err("A template is built first."),
    }
}

/// Words for letters that are filled: the name of the film where it is short.
fn letters_words(p: &Project) -> String {
    let name = p.name.trim();
    if (2..=12).contains(&name.chars().count()) && name != "Untitled" { name.to_string() } else { "Film".into() }
}

fn cut_between(q: &Sequence, left: Option<Id>, right: Option<Id>) -> Option<i64> {
    let left = left.and_then(|id| q.find_clip(id)).map(|(_, c)| c.end());
    left.or_else(|| right.and_then(|id| q.find_clip(id)).map(|(_, c)| c.start))
}

fn cut_of(q: &Sequence, transition: Id) -> Option<i64> {
    q.tracks.iter().flat_map(|t| &t.transitions).find(|x| x.id == transition).and_then(|x| cut_between(q, x.left, x.right))
}

fn with_params(c: Command, more: &ParamMap) -> Command {
    match c {
        Command::AddTransition { track, kind, left, right, duration, align, ease, mut params } => {
            params.extend(more.clone());
            Command::AddTransition { track, kind, left, right, duration, align, ease, params }
        }
        c => c,
    }
}

/// Puts an entry into the film. Says what is missing when nothing fits.
pub fn apply(e: &Entry, cx: &mut App) -> bool {
    let state = app(cx);
    let aim = Aim::of(state.read(cx), cx);
    if let Make::Template(id) = &e.make {
        place::add_template(id, aim.at, vec![], false, cx);
        return true;
    }
    let done = run(e, &aim, cx);
    if done && matches!(e.make, Make::Title(_)) {
        // Titles move in, so at their first frame there is nothing to see. The picture goes to where the words stand.
        let into = state.read(cx).sequence().settings.rate.frames((e.seconds.unwrap_or(4.) / 2.).min(READ_AFTER)).max(1);
        transport(cx).update(cx, |t, cx| t.seek(aim.at + into, cx));
        // Its words are only samples: what is typed next replaces them.
        if let Some(id) = state.read(cx).primary().map(|(_, c)| c.id) {
            cx.defer(move |cx| crate::asks::inspector::type_over(id, cx));
        }
    }
    done
}

fn run(e: &Entry, aim: &Aim, cx: &mut App) -> bool {
    let state = app(cx);
    let done = match plan(e, &state.read(cx).project, aim) {
        Ok(d) => d,
        Err(why) => {
            complain(why, cx);
            return false;
        }
    };
    state.update(cx, |s, cx| {
        let Some(out) = s.edit_all(&done.label, done.commands, cx) else { return false };
        if done.new {
            let q = s.sequence().clone();
            s.set_clips(out.created.into_iter().filter(|id| q.find_clip(*id).is_some()).collect(), cx);
        } else if s.selection.clips.is_empty() && !done.clips.is_empty() {
            s.set_clips(done.clips, cx);
        }
        true
    })
}

/// What is carried while an entry is dragged.
pub fn dragged(e: &Entry, cx: &App) -> Dragged {
    let other = |on_clip: bool, seconds: f64, role: Option<TrackRole>, plan: bool| Dragged::Other {
        id: e.id.clone(),
        on_clip,
        seconds,
        run: Land(land),
        name: e.name.clone(),
        role,
        plan: plan.then_some(Drop(dropped)),
    };
    match &e.make {
        Make::Effect { .. } if !e.more.is_empty() => other(true, 0., None, true),
        Make::Effect { kind, params, .. } => Dragged::Effect { kind: kind.clone(), params: params.clone() },
        Make::Transition { kind, params, .. } => Dragged::Transition { kind: kind.clone(), params: params.clone() },
        Make::Generator { kind } => Dragged::Generator { kind: kind.clone(), params: ParamMap::new() },
        Make::Title(_) => other(false, e.seconds.unwrap_or(4.), Some(TrackRole::Title), true),
        Make::Template(_) => other(false, e.seconds.unwrap_or(prefs::get(cx).still_seconds), Some(TrackRole::Title), false),
        Make::Motion(_) | Make::Letters => other(true, 0., None, true),
    }
}

fn aimed(clip: Option<Id>, at: i64, cx: &App) -> Aim {
    let p = prefs::get(cx);
    Aim { clips: clip.into_iter().collect(), at, still: p.still_seconds, cut: p.transition_seconds, ..Default::default() }
}

fn dropped(id: &str, clip: Option<Id>, at: i64, cx: &App) -> Vec<Command> {
    let Some(e) = entries::find(id, cx) else { return vec![] };
    plan(&e, &app(cx).read(cx).project, &aimed(clip, at, cx)).map(|d| d.commands).unwrap_or_default()
}

fn land(id: &str, clip: Option<Id>, at: i64, cx: &mut App) {
    let Some(e) = entries::find(id, cx) else { return };
    match &e.make {
        Make::Template(id) => place::add_template(id, at, vec![], false, cx),
        _ => _ = run(&e, &aimed(clip, at, cx), cx),
    }
}

/// A new layer above everything whose only effect is this one, so that it changes all that is below.
pub fn layer(e: &Entry, p: &Project, aim: &Aim) -> Result<Done, &'static str> {
    let Make::Effect { kind, params, sound: false } = &e.make else { return Err("Only an effect on the picture can lie on a layer") };
    let q = p.active();
    let picked: Vec<(i64, i64)> = aim.clips.iter().filter_map(|id| q.find_clip(*id)).filter(|(t, _)| t.kind == TrackKind::Video).map(|(_, c)| (c.start, c.end())).collect();
    let span = picked.iter().map(|p| p.0).min().zip(picked.iter().map(|p| p.1).max());
    let (a, b) = span.or(aim.marked).unwrap_or_else(|| (aim.at, aim.at + q.settings.rate.frames(aim.still).max(1)));
    let mut commands = vec![];
    // New things get the next free ids in the order they are made, so later commands can name them.
    let mut next = p.next_id;
    let track = free_above(q, a, b).unwrap_or_else(|| {
        commands.push(Command::AddTrack { sequence: q.id, kind: TrackKind::Video, name: None, index: None, role: None });
        next += 1;
        next - 1
    });
    let mut clip = NewClip::new(Content::Adjustment, a);
    (clip.name, clip.duration) = (e.name.clone(), Some(b - a));
    commands.push(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite });
    let row = std::iter::once((kind, params)).chain(e.more.iter().map(|m| (&m.0, &m.1)));
    commands.extend(row.map(|(kind, params)| Command::AddEffect { target: Target::Clip { id: next }, kind: kind.clone(), params: params.clone(), index: None }));
    Ok(Done { label: format!("Add {} layer", e.name.to_lowercase()), commands, show: (a, b), clips: vec![], new: true })
}

pub fn on_layer(e: &Entry, cx: &mut App) -> bool {
    let state = app(cx);
    let aim = Aim::of(state.read(cx), cx);
    let done = match layer(e, &state.read(cx).project, &aim) {
        Ok(d) => d,
        Err(why) => {
            complain(why, cx);
            return false;
        }
    };
    state.update(cx, |s, cx| {
        let Some(o) = s.edit_all(&done.label, done.commands, cx) else { return false };
        let q = s.sequence().clone();
        s.set_clips(o.created.into_iter().filter(|id| q.find_clip(*id).is_some()).collect(), cx);
        true
    })
}

#[cfg(test)]
mod tests {
    use vv_core::Editor;
    use vv_core::model::MaskShape;

    use vv_core::model::{Graph, Node, NodeKind};

    use super::*;

    /// Two clips of 200 frames, one after the other.
    fn base() -> Editor {
        let mut e = Editor::new(Project::new("Test"));
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        for start in [0, 200] {
            let mut c = NewClip::new(Content::Generator { kind: "solid".into() }, start);
            c.duration = Some(200);
            e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap();
        }
        e
    }

    fn aim(at: i64) -> Aim {
        Aim { at, still: 5., cut: 1., ..Default::default() }
    }

    fn entry(id: &str) -> Entry {
        entries::entries(&[]).into_iter().find(|e| e.id == id).unwrap_or_else(|| panic!("{id}"))
    }

    fn run(e: &mut Editor, d: Done) {
        e.apply(Command::Batch { label: d.label, commands: d.commands }).unwrap();
    }

    #[test]
    fn an_effect_on_a_clip_with_a_graph_becomes_its_last_step() {
        let mut e = base();
        let id = e.project().active().tracks_of(TrackKind::Video).next().unwrap().clips[0].id;
        let source = Node { id: 1, kind: NodeKind::Source, params: ParamMap::new(), inputs: vec![], position: [0., 0.] };
        e.apply(Command::SetGraph { clip: id, graph: Some(Graph { nodes: vec![source], output: 1 }.into()) }).unwrap();
        let d = plan(&entry("effect/gaussian_blur"), e.project(), &aim(10)).unwrap();
        run(&mut e, d);
        let q = e.project().active();
        let c = q.find_clip(id).unwrap().1;
        let g = c.graph.as_deref().unwrap();
        let last = g.nodes.iter().find(|n| n.id == g.output).unwrap();
        assert!(c.effects.is_empty(), "in the row it would not be seen");
        assert_eq!((&last.kind, &last.inputs[..]), (&NodeKind::Effect("gaussian_blur".into()), &[Some(1)][..]));
    }

    #[test]
    fn a_layer_carries_the_effect() {
        let mut e = base();
        let blur = entry("effect/gaussian_blur");
        for _ in 0..2 {
            // The second one lies over the first, on a track that did not exist.
            let d = layer(&blur, e.project(), &Aim { marked: Some((10, 60)), ..aim(0) }).unwrap();
            run(&mut e, d);
        }
        let q = e.project().active();
        let layers: Vec<_> = q.clips().filter(|(_, c)| c.content == Content::Adjustment).collect();
        assert_eq!(layers.len(), 2);
        assert!(layers.iter().all(|(_, c)| c.effects.len() == 1 && (c.start, c.duration) == (10, 50) && c.name == blur.name));
        assert_ne!(layers[0].0.id, layers[1].0.id);
    }

    #[test]
    fn everything_does_something_or_says_why_not() {
        let e = base();
        let empty = Project::new("Empty");
        for x in entries::entries(&[]).iter().filter(|x| !matches!(x.make, Make::Template(_))) {
            // The playhead at the cut: there every kind of thing has its place.
            match plan(x, e.project(), &aim(200)) {
                Ok(d) => {
                    assert!(!d.commands.is_empty() && d.show.1 > d.show.0, "{}", x.id);
                    let mut copy = Project::clone(e.project());
                    for c in &d.commands {
                        vv_core::ops::apply(&mut copy, c).unwrap_or_else(|why| panic!("{}: {why}", x.id));
                    }
                }
                Err(why) => assert!(why == NO_SOUND, "{}: {why}", x.id),
            }
            if let Err(why) = plan(x, &empty, &aim(0)) {
                assert!(why.ends_with('.'), "{why}");
            }
        }
    }

    #[test]
    fn a_transition_is_tried_around_its_cut() {
        let e = base();
        let d = plan(&entry("cut/cross_dissolve"), e.project(), &aim(190)).unwrap();
        assert!(d.show.0 < 200 && d.show.1 > 200 && d.show.1 - d.show.0 < 150, "{:?}", d.show);
        assert_eq!(plan(&entry("cut/cross_dissolve"), &Project::new("Empty"), &aim(0)).unwrap_err(), NO_CUT);
    }

    #[test]
    fn letters_take_the_clip_under_the_playhead() {
        let mut e = base();
        let d = plan(&entry(entries::LETTERS), e.project(), &aim(250)).unwrap();
        assert_eq!(d.show, (250, 400), "to the end of the clip");
        run(&mut e, d);
        let q = e.project().active();
        let (_, c) = q.clips().find(|(_, c)| !c.masks.is_empty()).unwrap();
        assert_eq!(c.start, 200);
        assert!(matches!(c.masks[0].shape, MaskShape::Matte { .. }));
    }
}
