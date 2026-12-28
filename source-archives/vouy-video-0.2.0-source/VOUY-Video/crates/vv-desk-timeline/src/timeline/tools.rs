//! What a tool does with what is under the pointer, and the edits a drag makes. Pure logic.

use vv_core::edit::{Edge, Placement};
use vv_core::model::{Align, Sequence, TrackKind};
use vv_core::{Command, Ease, Id, Rate};

use super::geometry::{Hit, Spot, fades_of, volume, volume_at, volume_points};
use crate::state::Tool;

/// What a press starts.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Selecting, and moving once the pointer moves.
    Move {
        clip: Id,
    },
    Trim {
        clip: Id,
        edge: Edge,
        ripple: bool,
    },
    /// Moves the cut after this clip.
    Roll {
        left: Id,
    },
    Slip {
        clip: Id,
    },
    Slide {
        clip: Id,
    },
    Fade {
        clip: Id,
        out: bool,
    },
    Volume {
        clip: Id,
    },
    /// Moves a point of the volume, which is at this frame of the clip. A `fresh` one is made first.
    Point {
        clip: Id,
        at: i64,
        fresh: bool,
    },
    /// Brings a clip back in step with what it is linked to.
    Together {
        clip: Id,
    },
    /// Changes how long a transition is. `end` is the side that is held.
    Transition {
        id: Id,
        end: bool,
    },
    PickTransition {
        id: Id,
    },
    Cut,
    Box,
    Range,
    Pan,
    Zoom,
}

impl Act {
    /// The word next to the pointer, and its icon.
    pub fn sign(&self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Act::Trim { ripple: true, .. } => ("Ripple", "tool-ripple"),
            Act::Trim { .. } => ("Trim", "tool-trim"),
            Act::Roll { .. } => ("Roll", "tool-roll"),
            Act::Slip { .. } => ("Slip", "tool-slip"),
            Act::Slide { .. } => ("Slide", "tool-slide"),
            Act::Fade { .. } => ("Fade", "wave"),
            Act::Volume { .. } | Act::Point { .. } => ("Level", "volume"),
            _ => return None,
        })
    }

    /// What the undo list calls it.
    pub fn label(&self) -> &'static str {
        match self {
            Act::Move { .. } => "Move clips",
            Act::Trim { ripple: true, .. } => "Ripple trim",
            Act::Trim { .. } => "Trim",
            Act::Roll { .. } => "Roll edit",
            Act::Slip { .. } => "Slip",
            Act::Slide { .. } => "Slide",
            Act::Fade { .. } => "Change fade",
            Act::Volume { .. } => "Change the level",
            Act::Point { fresh: true, .. } => "Add a keyframe",
            Act::Point { .. } => "Move a keyframe",
            Act::Together { .. } => "Bring back in step",
            Act::Transition { .. } => "Change transition length",
            _ => "Edit",
        }
    }
}

/// The clip that touches the start of `clip` on its track.
pub fn before(s: &Sequence, clip: Id) -> Option<Id> {
    let (t, c) = s.find_clip(clip)?;
    t.clips.iter().find(|o| o.end() == c.start).map(|o| o.id)
}

/// The clip that touches the end of `clip`.
pub fn after(s: &Sequence, clip: Id) -> Option<Id> {
    let (t, c) = s.find_clip(clip)?;
    t.clips.iter().find(|o| o.start == c.end()).map(|o| o.id)
}

/// What a press with a tool on `hit` would do. `near` is how far the pointer is from the edge it is at, in pixels.
pub fn act_for(tool: Tool, hit: Hit, near: f32, s: &Sequence) -> Act {
    let locked = |track: Id| s.track(track).is_none_or(|t| t.locked);
    match tool {
        Tool::Hand => return Act::Pan,
        Tool::Zoom => return Act::Zoom,
        Tool::Range => return Act::Range,
        _ => {}
    }
    let (clip, track, spot) = match hit {
        Hit::Clip { clip, track, spot } => (clip, track, spot),
        Hit::Transition { id, track, end: Some(end) } if !locked(track) && tool != Tool::Blade => return Act::Transition { id, end },
        Hit::Transition { id, .. } if tool != Tool::Blade => return Act::PickTransition { id },
        _ if tool == Tool::Blade => return Act::Cut,
        _ => return Act::Box,
    };
    if tool == Tool::Blade {
        return Act::Cut;
    }
    if locked(track) {
        return Act::Box;
    }
    let edge = match spot {
        Spot::Start => Some(Edge::Start),
        Spot::End => Some(Edge::End),
        _ => None,
    };
    // The cut that belongs to an edge, by the clip on its left.
    let cut = edge.and_then(|e| if e == Edge::Start { before(s, clip) } else { after(s, clip).map(|_| clip) });
    match (tool, edge) {
        (Tool::Select, Some(edge)) => Act::Trim { clip, edge, ripple: false },
        (Tool::Ripple, Some(edge)) => Act::Trim { clip, edge, ripple: true },
        (Tool::Roll, Some(edge)) => cut.map_or(Act::Trim { clip, edge, ripple: false }, |left| Act::Roll { left }),
        (Tool::Trim, Some(edge)) => match cut {
            Some(left) if near <= 3. => Act::Roll { left },
            _ => Act::Trim { clip, edge, ripple: true },
        },
        (Tool::Trim, None) => match spot {
            Spot::Body(true) => Act::Slip { clip },
            _ => Act::Slide { clip },
        },
        (Tool::Slip, _) => Act::Slip { clip },
        (Tool::Slide, _) => Act::Slide { clip },
        (Tool::Select, None) => match spot {
            Spot::FadeIn => Act::Fade { clip, out: false },
            Spot::FadeOut => Act::Fade { clip, out: true },
            Spot::Volume => Act::Volume { clip },
            Spot::Point(at) => Act::Point { clip, at, fresh: false },
            Spot::Apart => Act::Together { clip },
            _ => Act::Move { clip },
        },
        _ => Act::Move { clip },
    }
}

/// How the pointer has moved since the press.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drag {
    /// Whole frames, after snapping.
    pub frames: i64,
    /// Tracks up, counted among tracks of the kind that was grabbed.
    pub tracks: i32,
    /// Pixels down.
    pub down: f32,
    /// Copies instead of moving.
    pub copy: bool,
    /// Pushes other clips away instead of replacing them.
    pub insert: bool,
    /// Leaves the linked picture or sound where it is.
    pub alone: bool,
    /// The frame inside the clip at which its volume line was grabbed.
    pub held: i64,
}

const VOLUME: &str = "audio.volume";

/// A level after it was dragged so many pixels down on a wave of this height.
fn pulled(from: f64, down: f32, wave: f32) -> f64 {
    let place = crate::ui::fader_place(from) - (down / wave.max(8.)) as f64;
    let to = crate::ui::fader_db(place.clamp(0., 1.));
    // Normal volume is easy to find again.
    if to.abs() < 0.35 { 0. } else { to }
}

/// Gives an end of a clip a fade of this length: a sound by its own setting, a picture or a title by a transition that
/// has no other side.
pub fn fade(s: &Sequence, clip: Id, out: bool, frames: i64) -> Vec<Command> {
    let Some((t, c)) = s.find_clip(clip) else { return vec![] };
    if t.kind == TrackKind::Audio {
        let path = if out { "audio.fade_out" } else { "audio.fade_in" };
        return vec![Command::SetParam { clip, path: path.into(), value: vv_core::Value::Num(frames as f64) }];
    }
    let old = t.transitions.iter().find(|x| if out { x.left == Some(clip) && x.right.is_none() } else { x.right == Some(clip) && x.left.is_none() });
    match (old, frames) {
        (None, 0) => vec![],
        (Some(x), 0) => vec![Command::RemoveTransition { id: x.id }],
        (Some(x), _) if x.duration == frames => vec![],
        (Some(x), _) => vec![Command::UpdateTransition { id: x.id, kind: None, duration: Some(frames), align: None, ease: None, params: None }],
        (None, _) => {
            let (left, right) = if out { (Some(c.id), None) } else { (None, Some(c.id)) };
            vec![Command::AddTransition { track: t.id, kind: "cross_dissolve".into(), left, right, duration: frames, align: Align::default(), ease: None, params: Default::default() }]
        }
    }
}

/// The edits for a drag that has come this far. `s` is the sequence as it was before the drag, `ids` the clips that are
/// moved together, and `wave` the height of the lane's wave for the volume line.
pub fn commands(act: &Act, d: Drag, s: &Sequence, ids: &[Id], wave: f32) -> Vec<Command> {
    let linked = !d.alone;
    let clip = |id: Id| s.find_clip(id).map(|(_, c)| c.clone());
    let num = |v: f64| vv_core::Value::Num(v);
    match act {
        Act::Move { .. } if d.frames == 0 && d.tracks == 0 => vec![],
        Act::Move { .. } => {
            let placement = if d.insert { Placement::Insert } else { Placement::Overwrite };
            if d.copy {
                let start = ids.iter().filter_map(|id| clip(*id)).map(|c| c.start).min().unwrap_or(0);
                return vec![Command::CopyClips { ids: ids.to_vec(), at: (start + d.frames).max(0), track_delta: d.tracks, placement }];
            }
            vec![Command::MoveClips { ids: ids.to_vec(), delta: d.frames, track_delta: d.tracks, placement, linked: false }]
        }
        Act::Trim { clip: id, edge, ripple } => {
            let Some(c) = clip(*id) else { return vec![] };
            let from = if *edge == Edge::Start { c.start } else { c.end() };
            vec![Command::Trim { id: *id, edge: *edge, to: from + d.frames, ripple: *ripple, linked }]
        }
        Act::Roll { left } => clip(*left).map(|c| Command::Roll { left: *left, to: c.end() + d.frames, linked }).into_iter().collect(),
        Act::Slip { clip: id } => {
            let Some(c) = clip(*id) else { return vec![] };
            // The picture follows the pointer, so a move to the right shows what came earlier.
            let rate = if c.speed.reverse { -c.speed.rate } else { c.speed.rate };
            vec![Command::Slip { id: *id, seconds: -s.settings.rate.seconds(d.frames) * rate, linked }]
        }
        Act::Slide { clip } => vec![Command::Slide { id: *clip, delta: d.frames, linked }],
        Act::Fade { clip: id, out } => {
            let Some((t, c)) = s.find_clip(*id) else { return vec![] };
            let [fi, fo] = fades_of(t, c);
            let (Some(own), other) = (if *out { (fo, fi) } else { (fi, fo) }) else { return vec![] };
            let long = (own + if *out { -d.frames } else { d.frames }).clamp(0, c.duration - other.unwrap_or(0));
            fade(s, *id, *out, long)
        }
        Act::Volume { clip: id } => {
            let Some(c) = clip(*id) else { return vec![] };
            // A line with points goes up and down as a whole, held where it was grabbed.
            let from = volume_at(&c, d.held as f64, s.settings.rate.fps());
            let by = pulled(from, d.down, wave) - from;
            let ids: Vec<Id> = if ids.contains(id) { ids.to_vec() } else { vec![*id] };
            let set = |id: Id| {
                let Some((t, c)) = s.find_clip(id) else { return vec![] };
                let level = |v: f64| num(((v + by).clamp(-96., 24.) * 10.).round() / 10.);
                if t.kind != TrackKind::Audio || t.locked {
                    vec![]
                } else if volume_points(c).next().is_some() {
                    volume_points(c).map(|(frame, v)| Command::SetKey { clip: id, path: VOLUME.into(), frame, value: level(v), ease: None }).collect()
                } else {
                    vec![Command::SetParam { clip: id, path: VOLUME.into(), value: level(volume(c)) }]
                }
            };
            ids.into_iter().flat_map(set).collect()
        }
        Act::Point { clip: id, at, fresh } => {
            let Some(c) = clip(*id) else { return vec![] };
            let from = volume_at(&c, *at as f64, s.settings.rate.fps());
            // A point stays between its neighbours and inside the clip.
            let least = volume_points(&c).map(|p| p.0).filter(|t| t < at).max().map_or(0, |t| t + 1).max(0);
            let most = volume_points(&c).map(|p| p.0).filter(|t| t > at).min().map_or(c.duration - 1, |t| t - 1).min(c.duration - 1);
            let to = (at + d.frames).clamp(least, most.max(least));
            let level = if d.down == 0. { from } else { (pulled(from, d.down, wave) * 10.).round() / 10. };
            let set = Command::SetKey { clip: *id, path: VOLUME.into(), frame: to, value: num(level), ease: fresh.then_some(Ease::Linear) };
            let go = (!fresh && to != *at).then(|| Command::MoveKey { clip: *id, path: VOLUME.into(), from: *at, to });
            go.into_iter().chain([set]).collect()
        }
        Act::Transition { id, end } => {
            let Some(t) = s.tracks.iter().flat_map(|t| &t.transitions).find(|t| t.id == *id) else { return vec![] };
            let sides = if t.align == Align::Center && t.left.is_some() && t.right.is_some() { 2 } else { 1 };
            let by = if *end { d.frames } else { -d.frames } * sides;
            vec![Command::UpdateTransition { id: *id, kind: None, duration: Some((t.duration + by).max(1)), align: None, ease: None, params: None }]
        }
        _ => vec![],
    }
}

/// The frames of an act that may snap, before the drag.
pub fn snapping_frames(act: &Act, s: &Sequence, ids: &[Id]) -> Vec<i64> {
    let clip = |id: Id| s.find_clip(id).map(|(_, c)| c.clone());
    match act {
        Act::Move { .. } => {
            let all: Vec<_> = ids.iter().filter_map(|id| clip(*id)).collect();
            let mut v: Vec<i64> = all.iter().flat_map(|c| [c.start, c.end()]).collect();
            v.sort_unstable();
            v.dedup();
            v
        }
        Act::Trim { clip: id, edge, .. } => clip(*id).map(|c| if *edge == Edge::Start { c.start } else { c.end() }).into_iter().collect(),
        Act::Roll { left } => clip(*left).map(|c| c.end()).into_iter().collect(),
        Act::Slide { clip: id } => clip(*id).map(|c| vec![c.start, c.end()]).unwrap_or_default(),
        Act::Fade { clip: id, out } => s
            .find_clip(*id)
            .and_then(|(t, c)| {
                let [a, b] = fades_of(t, c);
                Some(if *out { c.end() - b? } else { c.start + a? })
            })
            .into_iter()
            .collect(),
        Act::Point { clip: id, at, .. } => clip(*id).map(|c| c.start + at).into_iter().collect(),
        _ => vec![],
    }
}

/// The clips whose edges a drag of `act` moves, so they do not snap to themselves.
pub fn moving(act: &Act, s: &Sequence, ids: &[Id]) -> Vec<Id> {
    match act {
        Act::Move { .. } => ids.to_vec(),
        Act::Trim { clip, .. } | Act::Slide { clip } => {
            let link = s.find_clip(*clip).and_then(|(_, c)| c.link);
            s.clips().filter(|(_, c)| c.id == *clip || (link.is_some() && c.link == link)).map(|(_, c)| c.id).collect()
        }
        Act::Roll { left } => std::iter::once(*left).chain(after(s, *left)).collect(),
        _ => vec![],
    }
}

/// "+18 frames", "\u{2212}1 frame", "0 frames": how far a drag has come.
pub fn change(frames: i64) -> String {
    let sign = match frames {
        0 => "",
        1.. => "+",
        _ => "\u{2212}",
    };
    format!("{sign}{}", frames_name(frames.abs()))
}

/// How far a clip went, in time: "+1:04", "+0:03 and 6 frames", and in frames below a second.
pub fn way(frames: i64, rate: Rate) -> String {
    let (long, second) = (frames.abs(), rate.nominal());
    if long < second {
        return change(frames);
    }
    let rest = long % second;
    let sign = if frames < 0 { "\u{2212}" } else { "+" };
    let and = if rest > 0 { format!(" and {}", frames_name(rest)) } else { String::new() };
    format!("{sign}{}{and}", crate::names::length_name((long / second) as f64))
}

/// How far a cut went: in frames, and from a second on in seconds as well.
pub fn trimmed(frames: i64, rate: Rate) -> String {
    if frames.abs() < rate.nominal() { change(frames) } else { format!("{}, {} s", change(frames), crate::ui::show_number(rate.seconds(frames.abs()), 2)) }
}

/// Words with their full stop.
pub fn sentence(words: &str) -> String {
    if words.ends_with(['.', '?', '!']) { words.into() } else { format!("{words}.") }
}

pub fn frames_name(frames: i64) -> String {
    if frames == 1 { "1 frame".into() } else { format!("{frames} frames") }
}

/// "\u{2212}7.6 dB", "+3 dB".
pub fn level_name(db: f64) -> String {
    if db <= -95.9 {
        return "Silent".into();
    }
    let n = crate::ui::show_number(db.abs(), 1);
    let sign = if n == "0" {
        ""
    } else if db > 0. {
        "+"
    } else {
        "\u{2212}"
    };
    format!("{sign}{n} dB")
}

/// How many tracks lie between two tracks of the same kind, up being positive for pictures and captions. `None` when
/// they are of different kinds.
pub fn track_steps(s: &Sequence, from: Id, to: Id) -> Option<i32> {
    let kind = s.track(from)?.kind;
    let place = |id: Id| s.tracks_of(kind).position(|t| t.id == id).map(|i| i as i32);
    Some(place(to)? - place(from)?)
}

#[cfg(test)]
mod tests {
    use super::super::geometry::tests::sample;
    use super::*;
    use std::sync::Arc;

    fn at(s: &Sequence, track: usize, clip: usize, spot: Spot) -> Hit {
        Hit::Clip { clip: s.tracks[track].clips[clip].id, track: s.tracks[track].id, spot }
    }

    #[test]
    fn the_pointer_moves_and_trims() {
        let s = sample();
        let id = s.tracks[0].clips[0].id;
        let act = |spot| act_for(Tool::Select, at(&s, 0, 0, spot), 2., &s);
        assert_eq!(act(Spot::Body(true)), Act::Move { clip: id });
        assert_eq!(act(Spot::End), Act::Trim { clip: id, edge: Edge::End, ripple: false });
        assert_eq!(act_for(Tool::Select, Hit::Empty { track: s.tracks[0].id, gap: true }, 9., &s), Act::Box);
    }

    #[test]
    fn smart_trim_picks_by_place() {
        let s = sample();
        let (a, b) = (s.tracks[0].clips[0].id, s.tracks[0].clips[1].id);
        let act = |clip, spot, near| act_for(Tool::Trim, at(&s, 0, clip, spot), near, &s);
        assert_eq!(act(0, Spot::End, 1.), Act::Roll { left: a }, "on the cut");
        assert_eq!(act(1, Spot::Start, 1.), Act::Roll { left: a }, "on the cut from the other side");
        assert_eq!(act(0, Spot::End, 5.), Act::Trim { clip: a, edge: Edge::End, ripple: true }, "beside the cut");
        assert_eq!(act(1, Spot::End, 1.), Act::Trim { clip: b, edge: Edge::End, ripple: true }, "nothing touches here");
        assert_eq!(act(1, Spot::Body(true), 9.), Act::Slip { clip: b });
        assert_eq!(act(1, Spot::Body(false), 9.), Act::Slide { clip: b });
    }

    #[test]
    fn other_tools_do_one_thing() {
        let mut s = sample();
        let body = at(&s, 0, 1, Spot::Body(true));
        let id = s.tracks[0].clips[1].id;
        assert_eq!(act_for(Tool::Blade, body, 9., &s), Act::Cut);
        assert_eq!(act_for(Tool::Slip, body, 9., &s), Act::Slip { clip: id });
        assert_eq!(act_for(Tool::Hand, body, 9., &s), Act::Pan);
        assert_eq!(act_for(Tool::Range, body, 9., &s), Act::Range);
        Arc::make_mut(&mut s.tracks[0]).locked = true;
        assert_eq!(act_for(Tool::Select, body, 9., &s), Act::Box, "a locked track cannot be grabbed");
    }

    #[test]
    fn drags_become_commands() {
        let s = sample();
        let id = s.tracks[0].clips[1].id;
        let d = Drag { frames: 12, tracks: 1, ..Default::default() };
        let mv = Act::Move { clip: id };
        assert_eq!(
            commands(&mv, d, &s, &[id], 40.),
            [Command::MoveClips { ids: vec![id], delta: 12, track_delta: 1, placement: Placement::Overwrite, linked: false }]
        );
        assert_eq!(
            commands(&mv, Drag { copy: true, insert: true, ..d }, &s, &[id], 40.),
            [Command::CopyClips { ids: vec![id], at: 62, track_delta: 1, placement: Placement::Insert }]
        );
        assert!(commands(&mv, Drag::default(), &s, &[id], 40.).is_empty());
        assert_eq!(
            commands(&Act::Trim { clip: id, edge: Edge::Start, ripple: true }, d, &s, &[], 40.),
            [Command::Trim { id, edge: Edge::Start, to: 62, ripple: true, linked: true }]
        );
        let Command::Slip { seconds, .. } = &commands(&Act::Slip { clip: id }, d, &s, &[], 40.)[0] else { panic!() };
        assert!((seconds + 0.4).abs() < 1e-9, "the picture follows the pointer");
    }

    #[test]
    fn fades_never_cross() {
        let s = sample();
        let id = s.tracks[2].clips[0].id;
        let fade = |out, frames| match &commands(&Act::Fade { clip: id, out }, Drag { frames, ..Default::default() }, &s, &[], 40.)[0] {
            Command::SetParam { value, path, .. } => (path.clone(), value.num()),
            _ => panic!(),
        };
        assert_eq!(fade(false, 20), ("audio.fade_in".into(), 20.));
        assert_eq!(fade(false, -5).1, 0.);
        assert_eq!(fade(true, -20), ("audio.fade_out".into(), 20.));
        assert_eq!(fade(true, -500).1, 100.);
    }

    #[test]
    fn the_volume_line_moves_every_selected_sound() {
        let s = sample();
        let (sound, picture) = (s.tracks[2].clips[0].id, s.tracks[0].clips[0].id);
        let c = commands(&Act::Volume { clip: sound }, Drag { down: 10., ..Default::default() }, &s, &[picture, sound], 40.);
        assert_eq!(c.len(), 1);
        let Command::SetParam { value, .. } = &c[0] else { panic!() };
        assert!(value.num() < 0.);
        let c = commands(&Act::Volume { clip: sound }, Drag::default(), &s, &[], 40.);
        let Command::SetParam { value, .. } = &c[0] else { panic!() };
        assert_eq!(value.num(), 0.);
    }

    #[test]
    fn drags_catch_on_cuts() {
        use crate::timeline::snaps::Points;
        let s = sample();
        let id = s.tracks[0].clips[2].id;
        let act = Act::Move { clip: id };
        let own = snapping_frames(&act, &s, &[id]);
        assert_eq!(own, [120, 200]);
        let points = Points::of(&vv_core::Project::new("Test"), &s, None, &moving(&act, &s, &[id]));
        let (d, point) = points.catch(None, &own, -18, 4.);
        assert_eq!((d, point.map(|p| (p.own, p.at))), (-20, Some((120, 100))));
        assert_eq!(points.catch(None, &own, 40, 4.), (40, None));
    }

    /// A session with the film of one picture, one title and one sound, each on its track, 0 to 100.
    fn session(name: &str) -> (Arc<vv_engine::Session>, [Id; 3]) {
        use vv_core::edit::NewClip;
        use vv_core::model::{Content, TrackRole};
        let dir = std::env::temp_dir().join(format!("vv-hand-{name}-{}", std::process::id()));
        let e = vv_engine::Session::new(vv_engine::Folders::inside(&dir));
        let p = e.project();
        let s = p.active();
        let track = |k| s.tracks_of(k).next().unwrap().id;
        let (film, sound) = (track(TrackKind::Video), track(TrackKind::Audio));
        let titles = e.apply("user", Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: None, index: None, role: Some(TrackRole::Title) }).unwrap().first();
        let song = e.apply("user", Command::AddMedia { item: Box::new(super::super::geometry::tests::file(0, vv_core::model::MediaKind::Audio, 500.)) }).unwrap().first();
        let drawn = |kind: &str| Content::Generator { kind: kind.into() };
        let add = |track, content: Content| {
            let c = NewClip { duration: Some(100), ..NewClip::new(content, 0) };
            e.apply("user", Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().first()
        };
        let ids = [add(film, drawn("solid")), add(titles, drawn("title")), add(sound, Content::Media { media: song })];
        (e, ids)
    }

    #[test]
    fn a_fade_by_hand_is_the_fade_of_a_command() {
        let (e, [picture, title, sound]) = session("fade");
        let hand = |clip: Id, out: bool, frames: i64| {
            let s = e.project().active().clone();
            commands(&Act::Fade { clip, out }, Drag { frames, ..Default::default() }, &s, &[clip], 40.)
        };
        for id in [picture, title] {
            let s = e.project().active().clone();
            let track = s.find_clip(id).unwrap().0.id;
            // What `transition_add` with one edge gives the engine.
            for (out, left, right) in [(false, None, Some(id)), (true, Some(id), None)] {
                let by_command = Command::AddTransition { track, kind: "cross_dissolve".into(), left, right, duration: 12, align: Align::default(), ease: None, params: Default::default() };
                let drawn = hand(id, out, if out { -12 } else { 12 });
                assert_eq!(drawn, [by_command.clone()]);
                let (a, _) = e.preview(&drawn).unwrap();
                let (b, _) = e.preview(&[by_command.clone()]).unwrap();
                assert_eq!(a.active().track(track).unwrap().transitions, b.active().track(track).unwrap().transitions);
                e.apply("user", by_command).unwrap();
            }
            // Longer, and back to nothing.
            let longer = hand(id, false, 5);
            assert!(matches!(longer[..], [Command::UpdateTransition { duration: Some(17), .. }]));
            assert!(matches!(hand(id, true, 40)[..], [Command::RemoveTransition { .. }]));
            assert!(matches!(hand(id, false, 500)[..], [Command::UpdateTransition { duration: Some(88), .. }]), "two fades never cross");
        }
        assert_eq!(hand(sound, false, 20), [Command::SetParam { clip: sound, path: "audio.fade_in".into(), value: 20_f64.into() }]);
        std::fs::remove_dir_all(std::env::temp_dir().join(format!("vv-hand-fade-{}", std::process::id()))).ok();
    }

    #[test]
    fn a_point_of_the_volume_is_made_and_moved_in_one_step_each() {
        let (e, [.., sound]) = session("points");
        let now = || e.project().active().find_clip(sound).unwrap().1.clone();
        let steps = || e.steps().0.len();
        // As the timeline does it: every step of the drag starts from the film before it.
        let drag = |act: &Act, way: &[(i64, f32)]| {
            let s = e.project().active().clone();
            e.begin_gesture(act.label());
            for (frames, down) in way {
                e.gesture(&commands(act, Drag { frames: *frames, down: *down, ..Default::default() }, &s, &[sound], 40.)).unwrap();
            }
            e.end_gesture();
        };
        let before = steps();
        drag(&Act::Point { clip: sound, at: 20, fresh: true }, &[(0, 0.)]);
        drag(&Act::Point { clip: sound, at: 60, fresh: true }, &[(0, 0.), (2, 4.), (5, 10.)]);
        assert_eq!(steps(), before + 2);
        let c = now();
        let points: Vec<(i64, f64)> = volume_points(&c).collect();
        assert_eq!((points.len(), points[0], points[1].0), (2, (20, 0.), 65));
        assert!(points[1].1 < -2., "{points:?}");
        drag(&Act::Point { clip: sound, at: 20, fresh: false }, &[(10, 0.), (30, 0.), (400, 0.)]);
        assert_eq!(steps(), before + 3);
        assert_eq!(volume_points(&now()).map(|p| p.0).collect::<Vec<_>>(), [64, 65], "it stops before its neighbour");
        assert_eq!(volume_points(&now()).nth(1).unwrap(), points[1], "which stays as it was");
        // The line between them goes down as a whole.
        drag(&Act::Volume { clip: sound }, &[(0, 6.)]);
        let after: Vec<(i64, f64)> = volume_points(&now()).collect();
        assert!(after[0].1 < 0. && after[1].1 < points[1].1 && after.len() == 2);
        std::fs::remove_dir_all(std::env::temp_dir().join(format!("vv-hand-points-{}", std::process::id()))).ok();
    }

    #[test]
    fn a_way_is_told_in_time() {
        let rate = Rate::new(24, 1);
        assert_eq!([18, -1, 24, -78, 1536].map(|f| way(f, rate)), ["+18 frames", "\u{2212}1 frame", "+0:01", "\u{2212}0:03 and 6 frames", "+1:04"]);
        assert_eq!([18, 78].map(|f| trimmed(f, rate)), ["+18 frames", "+78 frames, 3.25 s"]);
    }

    #[test]
    fn a_drag_says_how_far_it_came() {
        assert_eq!([18, -1, 1, 0, -20].map(change), ["+18 frames", "\u{2212}1 frame", "+1 frame", "0 frames", "\u{2212}20 frames"]);
        assert_eq!([-7.62, 3., 0., -96.].map(level_name), ["\u{2212}7.6 dB", "+3 dB", "0 dB", "Silent"]);
    }

    #[test]
    fn tracks_are_counted_within_their_kind() {
        let s = sample();
        let t = |i: usize| s.tracks[i].id;
        assert_eq!(track_steps(&s, t(0), t(1)), Some(1));
        assert_eq!(track_steps(&s, t(1), t(0)), Some(-1));
        assert_eq!(track_steps(&s, t(2), t(3)), Some(1));
        assert_eq!(track_steps(&s, t(0), t(2)), None);
    }
}
