//! What a stretch of the film shows and how loud it is.

use vv_core::Id;
use vv_core::model::{Clip, Content, Project, Sequence, TrackKind, TrackRole};
use vv_engine::media::{Moment, moment};

use crate::map::Map;

/// How deep films inside films are looked into.
const DEEP: u8 = 4;
/// A picture smaller than this part of the film is a picture in a picture.
const SMALL: f64 = 60.;

/// What the film shows at a frame, as a moment of a file: the highest picture that is not a small one over another.
pub fn sight(p: &Project, s: &Sequence, frame: i64) -> Option<Moment> {
    look(p, s, frame as f64, DEEP)
}

fn look(p: &Project, s: &Sequence, frame: f64, deep: u8) -> Option<Moment> {
    let mut small = None;
    let tracks: Vec<_> = s.visible_tracks().filter(|t| t.kind == TrackKind::Video).collect();
    for t in tracks.iter().rev() {
        let Some(c) = t.clip_at(frame as i64).filter(|c| c.enabled) else { continue };
        let Some(found) = in_clip(p, s, c, frame, deep) else { continue };
        let size = c.param(&c.transform, "scale", frame - c.start as f64, s.settings.rate.fps(), 100.).num().abs();
        if size >= SMALL {
            return Some(found);
        }
        small = small.or(Some(found));
    }
    small
}

/// What one clip shows at a frame of its film. A second of room lets a small change of the film keep the picture.
fn in_clip(p: &Project, s: &Sequence, c: &Clip, frame: f64, deep: u8) -> Option<Moment> {
    let rate = s.settings.rate;
    let from = frame - c.start as f64;
    if let Content::Sequence { sequence } = &c.content {
        let inner = p.sequence(*sequence).filter(|x| deep > 0 && !x.title)?;
        return look(p, inner, c.time_map(rate).at(from).max(0.) * inner.settings.rate.fps(), deep - 1);
    }
    moment(p, rate, c, from, from + rate.fps())
}

/// The picture of a stretch: its middle, or another place when nothing is seen there.
pub fn sight_of(p: &Project, s: &Sequence, from: i64, to: i64) -> Option<Moment> {
    let long = to - from;
    [2, 1, 3].into_iter().map(|k| from + long * k / 4).chain([from]).find_map(|f| sight(p, s, f))
}

/// The frame that stands for a scene: the middle of its longest picture.
pub fn face(p: &Project, s: &Sequence, from: i64, to: i64) -> i64 {
    let mut best = (0, (from + to) / 2);
    for t in s.visible_tracks().filter(|t| t.kind == TrackKind::Video) {
        let first = t.clips.partition_point(|c| c.end() <= from);
        for c in t.clips[first..].iter().take_while(|c| c.start < to).filter(|c| c.enabled) {
            let (a, b) = (c.start.max(from), c.end().min(to));
            if b - a > best.0 && p.clip_role(t, c) == TrackRole::Picture {
                best = (b - a, (a + b) / 2);
            }
        }
    }
    best.1
}

/// The peaks of a file: how many there are for a second, and each with its lowest and highest value.
pub type Peaks<'a> = (u32, &'a [[f32; 2]]);

/// How loud the film is, from 0 to 1 for every pixel of every cell of the map.
pub fn levels<'a>(p: &Project, s: &Sequence, map: &Map, peaks: impl Fn(Id) -> Option<Peaks<'a>>) -> Vec<Vec<f32>> {
    let rate = s.settings.rate;
    let mut out: Vec<Vec<f32>> = (0..map.cells.len()).map(|i| vec![0.; map.span(i).1.ceil().max(1.) as usize]).collect();
    let fades = |c: &Clip| {
        let f = |k: &str| c.audio.params.get(k).map_or(0., |p| p.value.num()).clamp(0., c.duration as f64);
        (f("fade_in"), f("fade_out"))
    };
    for t in s.audible_tracks() {
        let strip = t.channel.params.get("volume").map_or(0., |v| v.value.num());
        for c in t.clips.iter().filter(|c| c.enabled) {
            let media = match &c.content {
                Content::Media { media } => *media,
                Content::Multicam { multicam, angle } => {
                    let Some(m) = p.multicam(*multicam) else { continue };
                    let Some(a) = m.angles.get(m.audio_angle.unwrap_or(*angle)) else { continue };
                    a.media
                }
                _ => continue,
            };
            let Some((per, values)) = peaks(media).filter(|x| !x.1.is_empty()) else { continue };
            let gain = 10_f64.powf((c.audio.params.get("volume").map_or(0., |v| v.value.num()) + strip) / 20.) as f32;
            let (fade_in, fade_out) = fades(c);
            let time = c.time_map(rate);
            let first = map.cells.partition_point(|x| x.end <= c.start);
            for (i, cell) in map.cells.iter().enumerate().skip(first).take_while(|(_, x)| x.start < c.end()) {
                let column = |frame: i64| ((frame - cell.start) as f64 * map.scale).max(0.);
                let from = column(c.start).floor() as usize;
                let to = (column(c.end()).ceil() as usize).min(out[i].len());
                for (k, v) in out[i].iter_mut().enumerate().take(to).skip(from) {
                    let at = |k: f64| cell.start as f64 + k / map.scale - c.start as f64;
                    let (a, b) = (at(k as f64).max(0.), at(k as f64 + 1.).min(c.duration as f64));
                    let (x, y) = (time.at(a) * per as f64, time.at(b) * per as f64);
                    let (lo, hi) = (x.min(y).max(0.) as usize, (x.max(y).ceil().max(0.) as usize).min(values.len()));
                    if lo >= hi {
                        continue;
                    }
                    let mut fade = 1.;
                    if a < fade_in {
                        fade = a / fade_in;
                    }
                    if a > c.duration as f64 - fade_out {
                        fade = fade.min((c.duration as f64 - a) / fade_out);
                    }
                    // A long stretch is looked at in steps: 64 values say how loud it is.
                    let step = (hi - lo).div_ceil(64);
                    let loud = values[lo..hi].iter().step_by(step).fold(0_f32, |m, p| m.max(p[0].abs()).max(p[1].abs()));
                    *v = v.max((loud * gain * fade as f32).clamp(0., 1.));
                }
            }
        }
    }
    out
}

/// Makes the loud parts of the film as high as a wave can be. The map shows where a film is loud, not how many dB it has.
pub fn even(levels: &mut [Vec<f32>]) {
    let mut all: Vec<f32> = levels.iter().flatten().copied().filter(|v| *v > 0.).collect();
    if all.is_empty() {
        return;
    }
    let at = all.len() * 49 / 50;
    // Not the very loudest: one bang would make the rest flat. What is nearly silent stays so.
    let loud = all.select_nth_unstable_by(at, f32::total_cmp).1.max(0.05);
    levels.iter_mut().flatten().for_each(|v| *v = (*v / loud).min(1.));
}

/// What is in a scene, for the column at the right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// The pictures in the order of time: clip, name, frames inside the scene, and the first of them in the film.
    pub clips: Vec<Shot>,
    /// How many clips of a voice, and their frames.
    pub voice: (usize, i64),
    pub music: Vec<String>,
    pub look: Vec<String>,
    pub notes: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub clip: Id,
    pub name: String,
    pub start: i64,
    pub frames: i64,
    pub sight: Option<Moment>,
}

/// Marks and notes in a stretch.
pub fn notes_in(s: &Sequence, from: i64, to: i64) -> usize {
    let inside = |f: i64| from <= f && f < to;
    s.markers.iter().filter(|m| inside(m.frame)).count() + s.notes.iter().filter(|n| inside(n.frame)).count()
}

pub fn facts(p: &Project, s: &Sequence, from: i64, to: i64) -> Facts {
    let mut out = Facts { notes: notes_in(s, from, to), ..Default::default() };
    let add = |list: &mut Vec<String>, name: &str| {
        if !name.is_empty() && !list.iter().any(|n| n == name) {
            list.push(name.to_string());
        }
    };
    for t in &s.tracks {
        let first = t.clips.partition_point(|c| c.end() <= from);
        for c in t.clips[first..].iter().take_while(|c| c.start < to) {
            let (a, b) = (c.start.max(from), c.end().min(to));
            match p.clip_role(t, c) {
                TrackRole::Picture => out.clips.push(Shot {
                    clip: c.id,
                    name: c.name.clone(),
                    start: a,
                    frames: b - a,
                    sight: in_clip(p, s, c, ((a + b) / 2) as f64, DEEP),
                }),
                TrackRole::Voice => out.voice = (out.voice.0 + 1, out.voice.1 + b - a),
                TrackRole::Music => add(&mut out.music, &c.name),
                TrackRole::Look => add(&mut out.look, &c.name),
                _ => {}
            }
        }
    }
    out.clips.sort_by_key(|c| (c.start, c.clip));
    out
}

/// "Borrowed light, strings", "Three names", or "None".
pub fn names(list: &[String]) -> String {
    match list {
        [] => "None".into(),
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} and {} more", rest.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::{cells, chosen};
    use crate::map::Room;

    const ROOM: Room = Room { left: 132., top: 20., width: 1112., height: 958., foot: 62. };

    #[test]
    fn the_picture_of_a_frame_is_the_highest_large_one() {
        let (mut p, id) = crate::heavy::film();
        let s = p.sequence(id).unwrap().clone();
        let at = |f| sight(&p, &s, f).map(|m| m.media);
        assert_eq!(at(120), Some(1));
        assert_ne!(sight(&p, &s, 40), sight(&p, &s, 120));
        // Off, there is nothing to see.
        let q = std::sync::Arc::make_mut(p.sequences.iter_mut().find(|x| x.id == id).unwrap());
        q.tracks.iter_mut().for_each(|t| std::sync::Arc::make_mut(t).hidden = true);
        let s = p.sequence(id).unwrap().clone();
        assert_eq!(sight(&p, &s, 100), None);
        assert_eq!(sight_of(&p, &s, 0, 100), None);
    }

    #[test]
    fn a_sound_is_as_loud_as_its_file_and_silent_beside_it() {
        let (p, id) = crate::heavy::film();
        let s = p.sequence(id).unwrap();
        let map = Map::new(cells(s), ROOM);
        let half: Vec<[f32; 2]> = vec![[-0.5, 0.25]; 60 * 50];
        let all = levels(&p, s, &map, |m| (m == 2).then_some((50, &half[..])));
        assert_eq!(all.len(), map.cells.len());
        assert!(all.iter().flatten().all(|v| *v == 0.5));
        let mut same = all.clone();
        same[0][0] = 0.25;
        even(&mut same);
        assert_eq!((same[0][0], same[1][0]), (0.5, 1.));
        let none = levels(&p, s, &map, |_| None);
        assert!(none.iter().flatten().all(|v| *v == 0.));
    }

    #[test]
    fn the_facts_of_a_scene_count_what_is_in_it() {
        let (p, id) = crate::heavy::film();
        let s = p.sequence(id).unwrap();
        let x = &s.scenes[chosen(s, 400).unwrap()];
        // The longest picture in it goes from 400 to its end.
        assert_eq!(face(&p, s, x.start, x.end()), 450);
        assert_eq!((x.start, x.end()), (334, 501));
        let f = facts(&p, s, x.start, x.end());
        // Eight tracks of pictures with two clips each in this stretch.
        assert_eq!(f.clips.len(), 16);
        assert!(f.clips.windows(2).all(|w| w[0].start <= w[1].start));
        assert_eq!(f.clips.iter().map(|c| c.frames).sum::<i64>(), 8 * 167);
        assert_eq!(f.music.len(), 2);
        assert_eq!((names(&[]), names(&["A".into()]), names(&["A".into(), "B".into(), "C".into()])), ("None".into(), "A".into(), "A and 2 more".into()));
    }

    /// The work behind the two views in a film of 200 scenes and 5,000 clips on 30 tracks.
    #[test]
    fn the_sums_of_a_heavy_film() {
        let (p, id) = crate::heavy::film();
        let s = p.sequence(id).unwrap();
        let time = |name: &str, f: &mut dyn FnMut()| {
            let t = std::time::Instant::now();
            f();
            println!("{name}: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
        };
        let mut map = Map::default();
        time("The map", &mut || map = Map::new(cells(s), ROOM));
        let scale = crate::scale::Scale { left: 20., width: 1640., frames: crate::cells::film_end(s) };
        time("The strip and what its pictures show", &mut || {
            let all = crate::scale::tiles(&map.cells, &scale, 72.);
            assert!(all.iter().all(|t| sight_of(&p, s, t.from, t.to).is_some()));
        });
        time("What the pictures of 200 scenes show", &mut || assert!(map.cells.iter().all(|c| sight(&p, s, face(&p, s, c.start, c.end)).is_some())));
        time("The facts of a scene", &mut || assert!(!facts(&p, s, 334, 501).clips.is_empty()));
        let loud: Vec<[f32; 2]> = vec![[-0.5, 0.25]; 60 * 400];
        time("The sound of the film (not on the window's thread)", &mut || assert!(!levels(&p, s, &map, |_| Some((400, &loud[..]))).is_empty()));
        time("Proposing scenes", &mut || {
            let mut bare = p.clone();
            let q = std::sync::Arc::make_mut(bare.sequences.iter_mut().find(|x| x.id == id).unwrap());
            (q.scenes, q.chapters) = (vec![], vec![]);
            assert_eq!(vv_core::ops::propose_scenes(&bare, id).len(), 1);
        });
    }
}
