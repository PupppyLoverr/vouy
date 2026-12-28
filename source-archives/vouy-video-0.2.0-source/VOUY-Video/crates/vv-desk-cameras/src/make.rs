//! A camera clip out of files or clips with one command, and putting the cameras of one in step again. Nothing stops it:
//! a camera without sound or without a good match is put in as well as it can be, and marked.

use std::collections::HashMap;

use gpui::{App, Global, SharedString};
use vv_core::edit::{ClipPatch, NewClip};
use vv_core::model::{Angle, Clip, Content, MediaKind, Project, TrackKind, TrackRole};
use vv_core::{Command, Id, Placement};
use vv_engine::JobState;
use vv_engine::cameras::{SURE, Stand, StepBy, offsets};

use crate::commands::{CommandDef, command};
use crate::edits::{free_for_footage, new_track_at};
use crate::run::Run;
use crate::state::{AppEvent, Page, app, transport};
use crate::ui::{Tone, toast, toast_with};

/// How the cameras of each camera clip were put in step, for as long as the program runs.
#[derive(Default)]
struct Known(HashMap<Id, Vec<Stand>>);

impl Global for Known {}

/// True while cameras are being lined up.
#[derive(Default)]
struct Busy(bool);

impl Global for Busy {}

pub fn busy(cx: &App) -> bool {
    cx.try_global::<Busy>().is_some_and(|b| b.0)
}

pub fn known(cameras: Id, cx: &App) -> Option<&[Stand]> {
    cx.try_global::<Known>()?.0.get(&cameras).map(|v| v.as_slice())
}

/// The match of one camera in a few words, and whether a person should look at it.
pub fn sure(s: &Stand) -> (String, bool) {
    let part = format!("{:.0} %", s.sure * 100.);
    match s.by {
        StepBy::First if s.silent => ("No sound".into(), true),
        StepBy::First => ("The others follow it".into(), false),
        StepBy::Sound if s.doubt().is_none() => (format!("In step, {part} sure"), false),
        StepBy::Sound => (format!("Only {part} sure"), true),
        StepBy::Clock if s.silent => ("No sound, put by its clock".into(), true),
        StepBy::Clock => ("Put by its clock".into(), true),
        StepBy::Start if s.silent => ("No sound, not in step".into(), true),
        StepBy::Start => ("No match, not in step".into(), true),
    }
}

/// The same for a camera clip of an earlier day, from what the film kept.
pub fn kept(part: f32) -> (String, bool) {
    let good = f64::from(part) >= SURE;
    (if good { format!("In step, {:.0} % sure", part * 100.) } else { format!("Only {:.0} % sure", part * 100.) }, !good)
}

/// What the cameras were put in step by, for all of them together.
pub fn by_all(stands: &[Stand]) -> &'static str {
    let has = |by: StepBy| stands.iter().any(|s| s.by == by);
    match (has(StepBy::Sound), has(StepBy::Clock), has(StepBy::Start)) {
        (true, false, false) => "Sound",
        (true, true, false) => "Sound and clock",
        (false, true, false) => "Clock",
        (false, false, _) => "By hand",
        _ => "Not all of them",
    }
}

/// What a camera clip can be made of now: the chosen clips, or the chosen files, in their order.
#[derive(Clone, Debug, PartialEq)]
pub enum From {
    Clips(Vec<Id>),
    Files(Vec<Id>),
}

fn usable(p: &Project, media: Id) -> bool {
    p.media(media).is_some_and(|m| m.kind != MediaKind::Image)
}

/// The recordings, each once. Pictures come first, because the first camera is the one that shows.
fn recordings(p: &Project, media: impl Iterator<Item = Id>) -> Vec<Id> {
    let mut out: Vec<Id> = vec![];
    for m in media.filter(|m| usable(p, *m)) {
        if !out.contains(&m) {
            out.push(m);
        }
    }
    out.sort_by_key(|m| p.media(*m).is_some_and(|m| m.kind == MediaKind::Audio));
    out
}

fn has_picture(p: &Project, media: &[Id]) -> bool {
    media.iter().any(|m| p.media(*m).is_some_and(|m| m.kind == MediaKind::Video))
}

/// The clip that keeps its place: the first picture, the lowest one of those that begin together.
fn main_clip(p: &Project, clips: &[Id]) -> Option<Clip> {
    let q = p.active();
    let films = q.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).filter(|c| clips.contains(&c.id));
    films.filter(|c| matches!(c.content, Content::Media { media } if usable(p, media))).min_by_key(|c| c.start).map(|c| (**c).clone())
}

fn media_of(p: &Project, clips: &[Id]) -> Vec<Id> {
    let main = main_clip(p, clips);
    let of = |c: &Clip| if let Content::Media { media } = c.content { Some(media) } else { None };
    recordings(p, main.as_ref().and_then(of).into_iter().chain(clips.iter().filter_map(|id| p.active().find_clip(*id).and_then(|(_, c)| of(c)))))
}

/// Chosen clips count before chosen files. The files stay chosen in the list while clips are picked in the timeline.
pub fn what(p: &Project, clips: &[Id], files: &[Id]) -> Option<From> {
    let from_clips = media_of(p, clips);
    if from_clips.len() > 1 && has_picture(p, &from_clips) && main_clip(p, clips).is_some() {
        return Some(From::Clips(clips.to_vec()));
    }
    let files = recordings(p, files.iter().copied());
    (files.len() > 1 && has_picture(p, &files)).then_some(From::Files(files))
}

fn chosen(cx: &App) -> Option<From> {
    let s = app(cx).read(cx);
    (s.page == Page::Editor).then(|| what(&s.project, &s.selection.clips, &s.selection.media)).flatten()
}

fn why_not(cx: &App) -> SharedString {
    if busy(cx) {
        return "The cameras are being lined up".into();
    }
    if app(cx).read(cx).page != Page::Editor {
        return "Open a film first".into();
    }
    "Choose two or more recordings of the same moment, in Footage or in the timeline".into()
}

/// The name of a camera: its file without the ending.
fn plain(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && end.len() <= 4 => stem.into(),
        _ => name.into(),
    }
}

/// The camera whose sound is used: a recorder of sound alone, which was put there for that, or the one the others were
/// put in step with.
fn heard(p: &Project, stands: &[Stand]) -> Option<usize> {
    let recorder = |s: &Stand| p.media(s.media).is_some_and(|m| m.kind == MediaKind::Audio) && s.doubt().is_none();
    stands.iter().position(recorder).or_else(|| stands.iter().position(|s| s.by == StepBy::First && !s.silent)).or_else(|| stands.iter().position(|s| !s.silent))
}

/// The edits that make the camera clip, and the numbers that its cameras, its picture and its sound will get.
pub fn plan(p: &Project, from: &From, stands: &[Stand], at: i64) -> Option<(Vec<Command>, Id, Vec<Id>)> {
    let q = p.active();
    let rate = q.settings.rate;
    let main = if let From::Clips(ids) = from { Some(main_clip(p, ids)?) } else { None };
    // A clip that began before the last camera was switched on keeps what it shows.
    let keep = main.as_ref().and_then(|c| {
        let i = stands.iter().position(|s| c.content == Content::Media { media: s.media })?;
        let usual = offsets(stands, None)[i];
        Some((i, usual.min(c.src_in)))
    });
    let offsets = offsets(stands, keep);
    let long: Vec<f64> = stands.iter().zip(&offsets).map(|(s, o)| p.media(s.media).map_or(0., |m| m.info.duration) - o).collect();
    let sound = heard(p, stands);
    let id = p.next_id;
    let angles: Vec<Angle> = stands.iter().zip(&offsets).map(|(s, offset)| Angle { name: plain(&s.name), media: s.media, offset: *offset, sure: s.certain() }).collect();
    let name = main.as_ref().map_or_else(|| plain(&stands[0].name), |c| c.name.clone());
    let mut all = vec![Command::AddMulticam { name: plain(&name), angles, audio_angle: sound }];
    let mut next = id + 1;
    let mut track = |all: &mut Vec<Command>, kind: TrackKind, index: Option<usize>| {
        all.push(Command::AddTrack { sequence: q.id, kind, name: None, index, role: None });
        next += 1;
        next - 1
    };
    let free_sound = |from: i64, to: i64| q.tracks_of(TrackKind::Audio).find(|t| !t.locked && t.is_free(from, to, &[])).map(|t| t.id);
    let content = |angle| Content::Multicam { multicam: id, angle };
    let new = |angle: usize, start: i64, duration: i64, src_in: f64, speed| {
        let mut c = NewClip::new(content(angle), start);
        (c.name, c.duration, c.src_in, c.speed) = (plain(&name), Some(duration), src_in, speed);
        Box::new(c)
    };
    match (main, from) {
        (Some(c), From::Clips(ids)) => {
            let (camera, _) = keep?;
            let own: Vec<Id> = q.clips().filter(|(_, o)| o.id != c.id && o.link.is_some() && o.link == c.link).map(|(_, o)| o.id).collect();
            // Its own sound becomes the sound of the cameras, with its level and its fades.
            let tone = own.iter().copied().find(|id| q.find_clip(*id).is_some_and(|(t, _)| t.kind == TrackKind::Audio));
            let others: Vec<Id> = ids.iter().copied().filter(|id| *id != c.id && !own.contains(id)).collect();
            if !others.is_empty() {
                all.push(Command::RemoveClips { ids: others, ripple: false, linked: true });
            }
            let turn = |id: Id, angle: usize| {
                let patch = ClipPatch { content: Some(content(angle)), ..Default::default() };
                [Command::UpdateClips { ids: vec![id], patch: Box::new(patch) }, Command::Slip { id, seconds: -offsets[camera], linked: false }]
            };
            all.extend(turn(c.id, camera));
            let mut made = vec![c.id];
            match (tone, sound) {
                (Some(t), Some(k)) => all.extend(turn(t, k)),
                (None, Some(k)) => {
                    let track = free_sound(c.start, c.end()).unwrap_or_else(|| track(&mut all, TrackKind::Audio, None));
                    all.push(Command::AddClip { track, clip: new(k, c.start, c.duration, c.src_in - offsets[camera], Some(c.speed.clone())), placement: Placement::Overwrite });
                    all.push(Command::Link { ids: vec![c.id, next] });
                    made.push(next);
                }
                _ => {}
            }
            Some((all, id, made))
        }
        (_, From::Files(_)) => {
            // It begins with the first camera that runs nearly as long as the longest.
            let most = long.iter().enumerate().filter(|(i, _)| p.media(stands[*i].media).is_some_and(|m| m.kind == MediaKind::Video)).map(|(_, l)| *l).fold(0., f64::max);
            let shows = |i: &usize| p.media(stands[*i].media).is_some_and(|m| m.kind == MediaKind::Video) && long[*i] >= most * 0.95;
            let camera = (0..stands.len()).find(shows)?;
            let duration = (rate.frames(long[camera])).max(1);
            let picture = free_for_footage(q, at, at + duration).unwrap_or_else(|| track(&mut all, TrackKind::Video, Some(new_track_at(q, TrackRole::Picture))));
            let tone = sound.map(|k| (k, free_sound(at, at + duration).unwrap_or_else(|| track(&mut all, TrackKind::Audio, None))));
            all.push(Command::AddClip { track: picture, clip: new(camera, at, duration, 0., None), placement: Placement::Overwrite });
            let mut made = vec![next];
            if let Some((k, track)) = tone {
                all.push(Command::AddClip { track, clip: new(k, at, duration, 0., None), placement: Placement::Overwrite });
                made.push(next + 1);
                all.push(Command::Link { ids: made.clone() });
            }
            Some((all, id, made))
        }
        _ => None,
    }
}

/// What is said when it is done.
fn said(stands: &[Stand]) -> (Tone, String) {
    let doubts: Vec<String> = stands.iter().filter_map(|s| s.doubt()).collect();
    match doubts.as_slice() {
        [] => (Tone::Good, format!("{} cameras are in step.", stands.len())),
        [one] => (Tone::Warn, format!("{} cameras. {one}", stands.len())),
        [one, rest @ ..] => (Tone::Warn, format!("{} cameras. {one} {} more to look at, see Cameras.", stands.len(), rest.len())),
    }
}

/// Lines recordings up on another thread and gives what was found.
fn line_up(media: Vec<Id>, cx: &mut App, then: impl FnOnce(Vec<Stand>, &mut App) + 'static) {
    let state = app(cx);
    let job = state.read(cx).session.line_up(media);
    cx.set_global(Busy(true));
    let mut then = Some(then);
    let mut hold = None;
    let sub = cx.subscribe(&state, move |_, e: &AppEvent, cx| {
        let AppEvent::Job(j) = e else { return };
        if j.id != job || !j.state.is_over() || then.is_none() {
            return;
        }
        cx.set_global(Busy(false));
        let Some(then) = then.take() else { return };
        match j.state {
            JobState::Done => {
                if let Ok(stands) = serde_json::from_value::<Vec<Stand>>(j.result["cameras"].clone()) {
                    cx.defer(move |cx| then(stands, cx));
                }
            }
            JobState::Failed => toast(Tone::Bad, j.error.clone().unwrap_or_else(|| "The cameras could not be lined up.".into()), cx),
            _ => {}
        }
        app(cx).update(cx, |_, cx| cx.notify());
    });
    hold.replace(sub);
    cx.set_global(Holding(hold));
}

/// Keeps the subscription of the work that runs. There is one at a time.
struct Holding(#[allow(dead_code)] Option<gpui::Subscription>);

impl Global for Holding {}

fn make(cx: &mut App) {
    let Some(from) = chosen(cx) else { return };
    let s = app(cx).read(cx);
    let media = match &from {
        From::Files(f) => f.clone(),
        From::Clips(c) => media_of(&s.project, c),
    };
    toast(Tone::Info, format!("Lining up {} cameras.", media.len()), cx);
    line_up(media, cx, move |stands, cx| {
        app(cx).update(cx, |s, cx| {
            // The film may have changed while the cameras were listened to.
            let Some((list, id, made)) = plan(&s.project, &from, &stands, s.playhead()) else {
                return toast(Tone::Warn, "The clips are gone, so there is no camera clip.", cx);
            };
            if s.edit_all("Make a camera clip", list, cx).is_none() {
                return;
            }
            let (tone, text) = said(&stands);
            cx.default_global::<Known>().0.insert(id, stands);
            let start = made.first().and_then(|m| s.sequence().find_clip(*m)).map(|(_, c)| (c.start, c.end()));
            s.set_clips(made, cx);
            if let Some((from, to)) = start {
                transport(cx).update(cx, |t, cx| if !(from..to).contains(&t.frame) { t.seek(from, cx) });
            }
            s.show_tool("cameras", cx);
            toast_with(tone, text, "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx);
        });
    });
}

/// The camera clip the tool shows.
pub fn here(cx: &App) -> Option<Run> {
    let s = app(cx).read(cx);
    Run::find(&s.project, s.sequence(), s.playhead(), &s.selection.clips)
}

fn step_again(cx: &mut App) {
    let Some(run) = here(cx) else { return };
    let cameras = run.cameras.clone();
    line_up(cameras.angles.iter().map(|a| a.media).collect(), cx, move |stands, cx| {
        app(cx).update(cx, |s, cx| {
            let Some(now) = s.project.multicam(cameras.id).cloned() else { return };
            // The first camera stays where it is, so that what the film shows of it does not move.
            let new = offsets(&stands, Some((0, now.angles[0].offset)));
            let find = |a: &Angle| stands.iter().position(|s| s.media == a.media).filter(|i| stands[*i].by != StepBy::Start);
            let angles = now.angles.iter().map(|a| Angle { offset: find(a).map_or(a.offset, |i| new[i]), sure: find(a).map_or(a.sure, |i| stands[i].certain()), ..a.clone() }).collect();
            if s.edit_all("Put in step again", vec![Command::UpdateMulticam { id: now.id, angles: Some(angles), audio_angle: None }], cx).is_some() {
                let (tone, text) = said(&stands);
                cx.default_global::<Known>().0.insert(now.id, stands);
                toast(tone, text, cx);
            }
        });
    });
}

fn no_clip(cx: &App) -> SharedString {
    if busy(cx) { "The cameras are being lined up".into() } else { "The film has no camera clip".into() }
}

pub fn commands() -> [CommandDef; 2] {
    [
        command("cameras.make", "Make a camera clip", "Cameras", "video", |_, cx| make(cx)).needs_so(|cx| !busy(cx) && chosen(cx).is_some(), why_not),
        command("cameras.step", "Put the cameras in step again", "Cameras", "refresh", |_, cx| step_again(cx)).needs_so(|cx| !busy(cx) && here(cx).is_some(), no_clip),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::tests::{file, tried};
    use std::sync::Arc;

    fn stand(media: Id, start: f64, by: StepBy, silent: bool) -> Stand {
        Stand { media, name: format!("cam{media}.mov"), start, sure: 0.92, by, silent }
    }

    fn film() -> Project {
        let mut p = Project::with_settings("Test", vv_core::model::SequenceSettings { rate: vv_core::Rate::new(25, 1), ..Default::default() });
        for (name, kind) in [("a.mov", MediaKind::Video), ("b.mov", MediaKind::Video), ("rec.wav", MediaKind::Audio), ("still.jpg", MediaKind::Image)] {
            let id = p.new_id();
            p.media.push(Arc::new(file(id, name, kind, 60.)));
        }
        p
    }

    #[test]
    fn two_recordings_are_needed_and_one_has_a_picture() {
        let p = film();
        let id = |i: usize| p.media[i].id;
        assert_eq!(what(&p, &[], &[id(0)]), None);
        assert_eq!(what(&p, &[], &[id(0), id(3)]), None, "a photograph is no camera");
        assert_eq!(what(&p, &[], &[id(2), id(2)]), None);
        assert_eq!(what(&p, &[], &[id(2), id(0)]), Some(From::Files(vec![id(0), id(2)])));
    }

    #[test]
    fn files_become_one_clip_with_the_best_sound() {
        let p = film();
        let ids: Vec<Id> = p.media.iter().map(|m| m.id).collect();
        let stands = [stand(ids[0], 0., StepBy::First, false), stand(ids[1], 3., StepBy::Sound, false), stand(ids[2], -2., StepBy::Sound, false)];
        let (list, id, made) = plan(&p, &From::Files(ids[..3].to_vec()), &stands, 40).unwrap();
        let p = tried(&p, &list);
        let m = p.multicam(id).unwrap();
        assert_eq!(m.angles.iter().map(|a| a.offset).collect::<Vec<_>>(), [3., 0., 5.]);
        assert_eq!(m.audio_angle, Some(2), "the recorder is heard");
        let clips: Vec<_> = made.iter().map(|c| p.active().find_clip(*c).unwrap()).collect();
        assert_eq!(clips.iter().map(|(t, c)| (t.kind, c.start, c.duration)).collect::<Vec<_>>(), [(TrackKind::Video, 40, 57 * 25), (TrackKind::Audio, 40, 55 * 25)], "the recorder stopped first");
        assert!(clips[0].1.link.is_some() && clips[0].1.link == clips[1].1.link);
    }

    #[test]
    fn clips_become_one_clip_where_the_first_of_them_was() {
        let p = film();
        let ids: Vec<Id> = p.media.iter().map(|m| m.id).collect();
        let add = |media, start, src_in| Command::AddMediaClip { media, video_track: None, audio_track: None, start, src_in, src_out: Some(src_in + 8.), placement: Placement::Overwrite };
        let p = tried(&p, &[add(ids[0], 100, 1.), add(ids[1], 400, 10.)]);
        let clips: Vec<Id> = p.active().clips().map(|(_, c)| c.id).collect();
        let from = what(&p, &clips, &[]).unwrap();
        // The second camera was switched on 5 s after the first, so the first clip shows a moment without it.
        let stands = [stand(ids[0], 0., StepBy::First, false), stand(ids[1], 5., StepBy::Sound, false)];
        let (list, id, made) = plan(&p, &from, &stands, 0).unwrap();
        let p = tried(&p, &list);
        let left: Vec<_> = p.active().clips().map(|(t, c)| (t.kind, c.start, c.duration, (c.src_in * 1000.).round())).collect();
        assert_eq!(left, [(TrackKind::Video, 100, 200, 0.), (TrackKind::Audio, 100, 200, 0.)]);
        assert_eq!(p.multicam(id).unwrap().angles.iter().map(|a| a.offset).collect::<Vec<_>>(), [1., -4.]);
        assert!(p.active().find_clip(made[0]).is_some());
    }

    #[test]
    fn a_silent_camera_is_marked_and_said() {
        let s = stand(1, 0., StepBy::Clock, true);
        assert_eq!(sure(&s), ("No sound, put by its clock".into(), true));
        assert_eq!(sure(&stand(1, 0., StepBy::Sound, false)), ("In step, 92 % sure".into(), false));
        let (tone, text) = said(&[stand(1, 0., StepBy::First, false), s]);
        assert!(tone == Tone::Warn && text.contains("no sound"), "{text}");
    }
}
