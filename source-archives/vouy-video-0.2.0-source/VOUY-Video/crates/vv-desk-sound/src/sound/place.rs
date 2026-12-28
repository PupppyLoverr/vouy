//! Puts new sounds into the film, and finds the sound clips that a task is about.

use std::sync::Arc;

use gpui::{App, Context};
use vv_core::edit::{NewClip, Placement};
use vv_core::model::{Clip, Content, MediaItem, Project, Track, TrackKind, TrackRole};
use vv_core::{Command, Id, Sequence, ops};

use crate::state::{AppState, Dragged, app};
use crate::ui::{Tone, toast};

/// Commands that are tried on a copy of the project, so that each can use what the ones before it made.
pub struct Draft {
    pub project: Project,
    pub commands: Vec<Command>,
}

impl Draft {
    pub fn new(p: &Project) -> Draft {
        Draft { project: p.clone(), commands: vec![] }
    }

    /// The id of the first thing that the command made, or 0.
    pub fn run(&mut self, c: Command) -> Result<Id, String> {
        // A command that fails half-way leaves its traces, so it works on a copy.
        let mut p = self.project.clone();
        let out = ops::apply(&mut p, &c).map_err(|e| e.to_string())?;
        self.project = p;
        self.commands.push(c);
        Ok(out.first())
    }

    /// An audio track with nothing between two frames: `first` when it is free, then any other, then a new one.
    pub fn free_track(&mut self, first: Option<Id>, start: i64, end: i64) -> Result<Id, String> {
        let s = self.project.active();
        let free = |t: &&Arc<Track>| t.kind == TrackKind::Audio && !t.locked && t.is_free(start, end, &[]);
        if let Some(t) = s.tracks.iter().filter(|t| Some(t.id) == first).find(free).or_else(|| s.tracks.iter().find(free)) {
            return Ok(t.id);
        }
        let sequence = s.id;
        self.run(Command::AddTrack { sequence, kind: TrackKind::Audio, name: None, index: None, role: None })
    }

    /// A free track for this kind of sound: one that is there, or a new one in its group.
    pub fn track_for(&mut self, role: TrackRole, start: i64, end: i64) -> Result<Id, String> {
        if let Some(id) = free_of(&self.project, role, start, end) {
            return Ok(id);
        }
        let q = self.project.active();
        let (sequence, name) = (q.id, Some(free_name(q, crate::tool::group_name(role))));
        self.run(Command::AddTrack { sequence, kind: TrackKind::Audio, name, index: None, role: Some(role) })
    }

    /// Takes a file into the project unless it is there already.
    pub fn take_in(&mut self, m: MediaItem) -> Result<Id, String> {
        match self.project.media.iter().find(|x| x.path == m.path) {
            Some(have) => Ok(have.id),
            None => self.run(Command::AddMedia { item: Box::new(m) }),
        }
    }

    /// Puts a sound on a free track of its kind. Its moment `hit`, in seconds, lands on `at`.
    pub fn add_sound(&mut self, m: MediaItem, at: i64, hit: f64, volume: f64, role: TrackRole) -> Result<Id, String> {
        let rate = self.project.active().settings.rate;
        let lead = rate.frames(hit);
        let (start, src_in) = if at >= lead { (at - lead, 0.) } else { (0, rate.seconds(lead - at)) };
        self.add_part(m, start, src_in, volume, role)
    }

    /// Puts a sound on a free track, without its first `src_in` seconds.
    pub fn add_part(&mut self, m: MediaItem, start: i64, src_in: f64, volume: f64, role: TrackRole) -> Result<Id, String> {
        let rate = self.project.active().settings.rate;
        let seconds = m.info.duration;
        let media = self.take_in(m)?;
        let long = rate.frames(seconds - src_in).max(1);
        let track = self.track_for(role, start, start + long)?;
        let clip = NewClip { src_in, duration: Some(long), ..NewClip::new(Content::Media { media }, start) };
        let clip = self.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Strict })?;
        if volume != 0. {
            self.run(Command::SetParam { clip, path: "audio.volume".into(), value: volume.into() })?;
        }
        Ok(clip)
    }
}

/// A sound that a drag brings: the file, from which second of it, and for how many frames.
pub type Brought = (Id, f64, i64);

/// The sounds of files that are dragged, or nothing when one of them has no sound.
pub fn brought(p: &Project, what: &Dragged) -> Option<Vec<Brought>> {
    let rate = p.active().settings.rate;
    let one = |id: Id, from: f64, to: Option<f64>| {
        let m = p.media(id).filter(|m| m.info.has_audio && m.info.duration > 0.)?;
        Some((id, from, rate.frames(to.unwrap_or(m.info.duration) - from).max(1)))
    };
    match what {
        Dragged::Media(ids) if !ids.is_empty() => ids.iter().map(|id| one(*id, 0., None)).collect(),
        Dragged::Part { media, from, to } => Some(vec![one(*media, *from, Some(*to))?]),
        _ => None,
    }
}

/// The track that takes a sound dropped on `on`: that one when it is free, then another of the group. Nothing means that a
/// new one is made.
pub fn lands_on(p: &Project, on: Id, role: TrackRole, start: i64, end: i64) -> Option<Id> {
    let free = |t: &&Arc<Track>| t.kind == TrackKind::Audio && !t.locked && t.is_free(start, end, &[]);
    p.active().track(on).filter(|t| free(t)).map(|t| t.id).or_else(|| free_of(p, role, start, end))
}

/// Puts dragged sounds one after the other from a frame on. Never covers what is there.
pub fn drop_sounds(d: &mut Draft, list: &[Brought], on: Id, role: TrackRole, start: i64) -> Result<Vec<Id>, String> {
    let end = start + list.iter().map(|x| x.2).sum::<i64>();
    let track = match lands_on(&d.project, on, role, start, end) {
        Some(id) => id,
        None => d.track_for(role, start, end)?,
    };
    let mut at = start;
    let mut made = vec![];
    for (media, src_in, long) in list {
        let clip = NewClip { src_in: *src_in, duration: Some(*long), ..NewClip::new(Content::Media { media: *media }, at) };
        made.push(d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Strict })?);
        at += long;
    }
    Ok(made)
}

/// "Music", or "Music 2" when that is taken.
fn free_name(q: &Sequence, word: &str) -> String {
    let taken = |n: &str| q.tracks.iter().any(|t| t.name.eq_ignore_ascii_case(n));
    (1..).map(|i| if i == 1 { word.to_string() } else { format!("{word} {i}") }).find(|n| !taken(n)).unwrap_or_default()
}

/// A track of this kind with nothing between two frames.
pub fn free_of(p: &Project, role: TrackRole, start: i64, end: i64) -> Option<Id> {
    p.active().tracks.iter().find(|t| t.kind == TrackKind::Audio && t.group() == role && !t.locked && t.is_free(start, end, &[])).map(|t| t.id)
}

/// Applies a draft as one step and selects the clip it made. Tells the user when it does not work.
pub fn add_sound(s: &mut AppState, label: &str, m: MediaItem, role: TrackRole, at: i64, hit: f64, volume: f64, cx: &mut Context<AppState>) -> Option<Id> {
    let mut d = Draft::new(&s.session.project());
    let made = d.add_sound(m, at, hit, volume, role);
    match made {
        Ok(clip) => {
            s.edit_all(label, d.commands, cx)?;
            s.set_clips(vec![clip], cx);
            Some(clip)
        }
        Err(e) => {
            toast(Tone::Bad, e, cx);
            None
        }
    }
}

/// The sound clips of the selection, with the sound that belongs to selected pictures.
pub fn chosen(s: &AppState) -> Vec<(Arc<Track>, Arc<Clip>)> {
    let ids = s.with_partners(&s.selection.clips, true);
    let mut out: Vec<_> = sounds(s).into_iter().filter(|(_, c)| ids.contains(&c.id)).collect();
    out.sort_by_key(|(_, c)| c.start);
    out
}

/// All clips with sound from a file.
pub fn sounds(s: &AppState) -> Vec<(Arc<Track>, Arc<Clip>)> {
    let heard = |c: &Clip| match &c.content {
        Content::Media { media } => s.project.media(*media).is_some_and(|m| m.info.has_audio),
        Content::Multicam { .. } | Content::Sequence { .. } => true,
        _ => false,
    };
    s.sequence().tracks_of(TrackKind::Audio).flat_map(|t| t.clips.iter().filter(|c| heard(c)).map(|c| (t.clone(), c.clone()))).collect()
}

pub fn has_sounds(cx: &App) -> bool {
    !sounds(app(cx).read(cx)).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::tape::tests::with_tone;

    #[test]
    fn a_new_sound_never_covers_another_one() {
        let (e, track, clip, dir) = with_tone("place");
        let p = e.project();
        let m = p.media[0].as_ref().clone();
        let role = p.active().track(track).unwrap().group();
        let long = p.active().find_clip(clip).unwrap().1.duration;
        let mut d = Draft::new(p);
        d.add_sound(m.clone(), 0, 0., -6., role).unwrap();
        d.add_sound(m, long + 30, 0., 0., role).unwrap();
        let s = d.project.active();
        assert_eq!(d.project.media.len(), 1);
        let all: Vec<(Id, i64)> = s.tracks_of(TrackKind::Audio).flat_map(|t| t.clips.iter().map(|c| (t.id, c.start))).collect();
        assert_eq!(all.len(), 3);
        assert_eq!(all.iter().filter(|a| a.0 == track).count(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_dropped_sound_lands_on_its_lane_or_beside_it() {
        let (e, track, clip, dir) = with_tone("place-drop");
        let p = e.project();
        let role = p.active().track(track).unwrap().group();
        let list = brought(p, &Dragged::Media(vec![p.media[0].id])).unwrap();
        let end = p.active().find_clip(clip).unwrap().1.end();
        let of = |start: i64| {
            let mut d = Draft::new(p);
            let id = drop_sounds(&mut d, &list, track, role, start).unwrap()[0];
            let (t, c) = d.project.active().find_clip(id).unwrap();
            (t.id == track, t.group() == role, c.start)
        };
        assert_eq!(of(end + 5), (true, true, end + 5));
        assert_eq!(of(2), (false, true, 2), "what lies there is never covered");
        assert!(brought(p, &Dragged::Media(vec![])).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_track_is_named_after_its_kind() {
        let (e, _, _, dir) = with_tone("place-name");
        let m = e.project().media[0].as_ref().clone();
        let mut d = Draft::new(e.project());
        for _ in 0..2 {
            d.add_sound(m.clone(), 0, 0., 0., TrackRole::Voice).unwrap();
        }
        let names: Vec<&str> = d.project.active().groups().iter().find(|g| g.0 == TrackRole::Voice).unwrap().1.iter().map(|i| d.project.active().tracks[*i].name.as_str()).collect();
        assert_eq!(names, ["Voice", "Voice 2"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_hit_near_the_start_keeps_its_place() {
        let (e, _, _, dir) = with_tone("place-hit");
        let m = e.project().media[0].as_ref().clone();
        let mut d = Draft::new(e.project());
        let rate = d.project.active().settings.rate;
        let id = d.add_sound(m, rate.frames(0.2), 0.5, 0., TrackRole::Sound).unwrap();
        let c = d.project.active().find_clip(id).unwrap().1.clone();
        assert_eq!(c.start, 0);
        assert!((c.src_in - 0.3).abs() < 0.03, "{}", c.src_in);
        let _ = std::fs::remove_dir_all(dir);
    }
}
