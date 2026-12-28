//! The parts of a camera clip and where things stand, without drawing.

use std::sync::Arc;

use vv_core::model::{Angle, Clip, Content, MediaKind, Multicam, Project, Sequence, TrackKind};
use vv_core::{Command, Id, Rate};

/// The parts of a camera clip that follow each other on one track. Cutting to another camera makes one part more.
#[derive(Clone, PartialEq)]
pub struct Run {
    pub track: Id,
    pub cameras: Arc<Multicam>,
    pub parts: Vec<Arc<Clip>>,
}

fn camera(c: &Clip) -> Option<(Id, usize)> {
    match c.content {
        Content::Multicam { multicam, angle } => Some((multicam, angle)),
        _ => None,
    }
}

impl Run {
    /// The camera clip at a frame: the one a digit cuts. Otherwise the selected one, otherwise the nearest of the film.
    pub fn find(p: &Project, q: &Sequence, frame: i64, chosen: &[Id]) -> Option<Run> {
        let films = || q.tracks_of(TrackKind::Video).rev();
        let here = films().filter_map(|t| t.clip_at(frame).map(|c| (t, c))).find(|(_, c)| camera(c).is_some());
        let picked = || chosen.iter().rev().filter_map(|id| q.find_clip(*id)).find(|(t, c)| t.kind == TrackKind::Video && camera(c).is_some());
        let near = || {
            let away = |c: &Clip| if c.start > frame { c.start - frame } else { frame - c.end() + 1 };
            films().flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|(_, c)| camera(c).is_some()).min_by_key(|(_, c)| away(c))
        };
        let (track, clip) = here.or_else(picked).or_else(near)?;
        let (id, _) = camera(clip)?;
        let cameras = p.multicams.iter().find(|m| m.id == id)?.clone();
        let same = |a: &Clip, b: &Clip| a.end() == b.start && camera(a).map(|x| x.0) == camera(b).map(|x| x.0);
        let at = track.clips.iter().position(|c| c.id == clip.id)?;
        let first = (1..=at).rev().take_while(|i| same(&track.clips[i - 1], &track.clips[*i])).last().map_or(at, |i| i - 1);
        let last = (at..track.clips.len() - 1).take_while(|i| same(&track.clips[*i], &track.clips[i + 1])).last().map_or(at, |i| i + 1);
        Some(Run { track: track.id, cameras, parts: track.clips[first..=last].to_vec() })
    }

    pub fn from(&self) -> i64 {
        self.parts[0].start
    }

    pub fn to(&self) -> i64 {
        self.parts[self.parts.len() - 1].end()
    }

    /// The part that shows at a frame.
    pub fn part_at(&self, frame: i64) -> Option<usize> {
        let i = self.parts.partition_point(|c| c.end() <= frame);
        (i < self.parts.len() && self.parts[i].start <= frame).then_some(i)
    }

    /// The part nearest to a frame, for the pictures while the playhead is elsewhere.
    pub fn near(&self, frame: i64) -> (&Arc<Clip>, i64) {
        let frame = frame.clamp(self.from(), self.to() - 1);
        (&self.parts[self.part_at(frame).unwrap_or(0)], frame)
    }

    pub fn camera_of(&self, part: usize) -> usize {
        self.parts.get(part).and_then(|c| camera(c)).map_or(0, |c| c.1)
    }

    /// The part with another camera, as if the film were cut to it.
    pub fn as_camera(&self, part: &Clip, angle: usize) -> Clip {
        Clip { content: Content::Multicam { multicam: self.cameras.id, angle }, ..part.clone() }
    }

    /// The sound of the cameras in the film: clips of the same cameras on sound tracks at the same time.
    pub fn sounds<'a>(&'a self, q: &'a Sequence) -> impl Iterator<Item = &'a Arc<Clip>> {
        let (id, from, to) = (self.cameras.id, self.from(), self.to());
        q.tracks_of(TrackKind::Audio).flat_map(move |t| {
            let first = t.clips.partition_point(|c| c.end() <= from);
            t.clips[first..].iter().take_while(move |c| c.start < to).filter(move |c| camera(c).is_some_and(|x| x.0 == id))
        })
    }

    /// The camera that is heard.
    pub fn heard(&self, sound: &Clip) -> usize {
        self.cameras.audio_angle.or(camera(sound).map(|c| c.1)).unwrap_or(0)
    }
}

/// What a camera has at a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Has {
    Picture,
    /// It was not running yet.
    NotYet,
    /// It was not running any more.
    Over,
    /// It is a sound recorder.
    Sound,
}

/// What a camera has at a frame of a part.
pub fn has(p: &Project, rate: Rate, part: &Clip, a: &Angle, frame: i64) -> Has {
    let Some(m) = p.media(a.media) else { return Has::Over };
    if m.kind == MediaKind::Audio {
        return Has::Sound;
    }
    let at = part.time_map(rate).at((frame - part.start) as f64) + a.offset;
    if at < -1e-3 {
        Has::NotYet
    } else if m.info.duration > 0. && at >= m.info.duration {
        Has::Over
    } else {
        Has::Picture
    }
}

/// How many frames later than the first camera this one is, as the side shows it.
pub fn later(m: &Multicam, camera: usize, rate: Rate) -> f64 {
    (m.angles[0].offset - m.angles[camera].offset) * rate.fps()
}

/// The cameras with one of them that many frames later than the first.
pub fn put_later(m: &Multicam, camera: usize, frames: f64, rate: Rate) -> Vec<Angle> {
    let mut all = m.angles.clone();
    all[camera].offset = all[0].offset - frames / rate.fps();
    all
}

/// The frame at which a cut lands that waits for the beat: the next one of the clip, or none when the clip has no more.
pub fn next_beat(beats: &[i64], playhead: i64, end: i64) -> Option<i64> {
    beats.get(beats.partition_point(|b| *b <= playhead)).copied().filter(|b| *b < end)
}

/// The frames where a beat of the music of the film is, in order.
pub fn beats(p: &Project, q: &Sequence, from: i64, to: i64) -> Vec<i64> {
    let rate = q.settings.rate;
    let mut out = vec![];
    for t in q.audible_tracks() {
        let first = t.clips.partition_point(|c| c.end() <= from);
        for c in t.clips[first..].iter().take_while(|c| c.start < to) {
            let Content::Media { media } = c.content else { continue };
            let Some(a) = p.media(media).and_then(|m| m.analysis.as_ref()) else { continue };
            if c.speed.ramp.is_some() || c.speed.rate <= 0. || c.speed.freeze || c.speed.reverse {
                continue;
            }
            out.extend(a.beats.iter().map(|b| c.start + rate.frames((b - c.src_in) / c.speed.rate)).filter(|f| c.contains(*f) && (from..to).contains(f)));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The camera clip as ordinary clips of the files, each at the same moment as before.
pub fn flat(run: &Run, q: &Sequence) -> Vec<Command> {
    let one = |c: &Clip, angle: usize| {
        let a = run.cameras.angles.get(angle)?;
        let patch = vv_core::edit::ClipPatch { content: Some(Content::Media { media: a.media }), ..Default::default() };
        Some([Command::UpdateClips { ids: vec![c.id], patch: Box::new(patch) }, Command::Slip { id: c.id, seconds: a.offset, linked: false }])
    };
    let pictures = run.parts.iter().enumerate().filter_map(|(i, c)| one(c, run.camera_of(i)));
    let sounds = run.sounds(q).filter_map(|c| one(c, run.heard(c)));
    pictures.chain(sounds).flatten().collect()
}

/// How many pictures stand side by side, so that they are as wide as the room allows. `under` is the height of the words
/// below each. Gives the columns and the width of a picture.
pub fn grid(count: usize, room: (f32, f32), ratio: f32, gap: f32, under: f32) -> (usize, f32) {
    let wide = |columns: usize| {
        let rows = count.div_ceil(columns) as f32;
        let across = (room.0 - gap * (columns as f32 - 1.)) / columns as f32;
        let down = ((room.1 - gap * (rows - 1.)) / rows - under) * ratio;
        across.min(down)
    };
    let most = count.max(1);
    // One row more only for pictures that are clearly larger, so that they do not jump about.
    (1..=most).rev().map(|c| (c, wide(c))).reduce(|a, b| if b.1 > a.1 * 1.05 { b } else { a }).map_or((1, 0.), |(c, w)| (c, w.max(24.).floor()))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use vv_core::model::{MediaInfo, MediaItem, SequenceSettings};
    use vv_core::ops;

    /// Runs commands on a copy of a film.
    pub fn tried(p: &Project, commands: &[Command]) -> Project {
        let mut p = p.clone();
        commands.iter().for_each(|c| _ = ops::apply(&mut p, c).unwrap());
        p
    }

    pub fn file(id: Id, name: &str, kind: MediaKind, seconds: f64) -> MediaItem {
        MediaItem {
            id,
            name: name.into(),
            path: format!("/nowhere/{name}"),
            kind,
            info: MediaInfo { duration: seconds, has_audio: true, rate: Rate::new(25, 1), ..Default::default() },
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            credit: Default::default(),
            transcript: None,
            analysis: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        }
    }

    /// A film at 25 frames a second with a clip of three cameras from frame 100 to 400, and its sound.
    pub fn film() -> (Project, Id) {
        let mut p = Project::with_settings("Test", SequenceSettings { rate: Rate::new(25, 1), ..Default::default() });
        let mut media = vec![];
        for (name, seconds) in [("a", 60.), ("b", 60.), ("c", 4.)] {
            let id = p.new_id();
            p.media.push(Arc::new(file(id, name, MediaKind::Video, seconds)));
            media.push(id);
        }
        let angles = media.iter().zip([2., 5., 0.]).enumerate().map(|(i, (m, offset))| Angle { name: format!("Camera {}", i + 1), media: *m, offset, sure: None }).collect();
        let id = p.next_id;
        let mut all = vec![Command::AddMulticam { name: "The stage".into(), angles, audio_angle: Some(1) }];
        for k in [TrackKind::Video, TrackKind::Audio] {
            let mut c = vv_core::edit::NewClip::new(Content::Multicam { multicam: id, angle: 0 }, 100);
            c.duration = Some(300);
            all.push(Command::AddClip { track: p.active().tracks_of(k).next().unwrap().id, clip: Box::new(c), placement: Default::default() });
        }
        (tried(&p, &all), id)
    }

    fn cut(mut p: Project, cuts: &[(i64, usize)]) -> Project {
        for (frame, angle) in cuts {
            let clip = Run::find(&p, p.active(), *frame, &[]).map(|r| r.parts[r.part_at(*frame).unwrap()].id).unwrap();
            p = tried(&p, &[Command::SwitchAngle { clip, frame: *frame, angle: *angle }]);
        }
        p
    }

    #[test]
    fn the_parts_after_cuts_are_one_clip() {
        let (p, id) = film();
        let p = cut(p, &[(200, 1), (300, 2)]);
        let r = Run::find(&p, p.active(), 250, &[]).unwrap();
        assert_eq!((r.cameras.id, r.from(), r.to(), r.parts.len()), (id, 100, 400, 3));
        assert_eq!((0..3).map(|i| r.camera_of(i)).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!((r.part_at(199), r.part_at(200), r.part_at(400)), (Some(0), Some(1), None));
        // Far from it the nearest camera clip is still what the tool shows.
        assert!(Run::find(&p, p.active(), 5000, &[]).unwrap() == r);
        assert_eq!(r.sounds(p.active()).map(|c| r.heard(c)).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn a_camera_that_was_not_running_is_not_drawn_as_a_picture() {
        let (p, _) = film();
        let r = Run::find(&p, p.active(), 100, &[]).unwrap();
        let at = |camera: usize, frame| has(&p, Rate::new(25, 1), &r.parts[0], &r.cameras.angles[camera], frame);
        assert_eq!((at(0, 100), at(2, 100), at(2, 199), at(2, 200)), (Has::Picture, Has::Picture, Has::Picture, Has::Over));
        let early = Angle { offset: -1., ..r.cameras.angles[0].clone() };
        assert_eq!(has(&p, Rate::new(25, 1), &r.parts[0], &early, 110), Has::NotYet);
    }

    #[test]
    fn a_step_is_counted_from_the_first_camera() {
        let (p, id) = film();
        let (m, rate) = (p.multicam(id).unwrap(), Rate::new(25, 1));
        assert_eq!(later(m, 1, rate), -75.);
        let moved = put_later(m, 1, -74., rate);
        assert!((moved[1].offset - 4.96).abs() < 1e-9, "one frame later means one frame less of the file");
        assert_eq!(moved[0], m.angles[0]);
    }

    #[test]
    fn a_cut_waits_for_the_next_beat() {
        let beats = [10, 20, 30];
        assert_eq!((next_beat(&beats, 10, 100), next_beat(&beats, 29, 100), next_beat(&beats, 29, 30), next_beat(&beats, 30, 100)), (Some(20), Some(30), None, None));
    }

    #[test]
    fn flat_clips_show_the_same_moments() {
        let (p, _) = film();
        let p = cut(p, &[(200, 1)]);
        let r = Run::find(&p, p.active(), 100, &[]).unwrap();
        let after = tried(&p, &flat(&r, p.active()));
        let q = after.active().clone();
        let of = |k| q.tracks_of(k).flat_map(|t| &t.clips).map(|c| (c.start, c.content.clone(), (c.src_in * 25.).round() as i64)).collect::<Vec<_>>();
        let media = |i: usize| Content::Media { media: p.media[i].id };
        assert_eq!(of(TrackKind::Video), [(100, media(0), 50), (200, media(1), 125 + 100)]);
        assert_eq!(of(TrackKind::Audio), [(100, media(1), 125)]);
    }

    #[test]
    fn the_pictures_take_the_room_there_is() {
        // Four of a wide film beside each other, and in two rows where the room is high.
        assert_eq!(grid(4, (1640., 230.), 1920. / 804., 12., 28.).0, 4);
        assert_eq!(grid(4, (900., 700.), 16. / 9., 12., 28.).0, 2);
        let (columns, wide) = grid(9, (980., 160.), 16. / 9., 8., 20.);
        assert!(columns >= 5 && wide >= 60., "{columns} {wide}");
    }
}
