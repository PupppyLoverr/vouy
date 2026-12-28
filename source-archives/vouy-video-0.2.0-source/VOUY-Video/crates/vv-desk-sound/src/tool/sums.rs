//! Where things stand in the tool Sound, and what a drag on the level of a clip does. Nothing here draws.

use vv_core::model::{Clip, Sequence, TrackKind, TrackRole};
use vv_core::value::{Ease, Param};
use vv_core::{Command, Id, Rate, Value};

use crate::stretch::Stretch;
use crate::ui::{fader_db, fader_place, meter_place};

pub const VOLUME: &str = "audio.volume";
/// The widest a frame gets.
const MAX_PPF: f64 = 64.;

/// The stretch of the film the lanes show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Pixels per frame.
    pub ppf: f64,
    /// Pixels scrolled to the right.
    pub x: f64,
    pub width: f32,
}

impl View {
    pub fn at(&self, frame: f64) -> f32 {
        (frame * self.ppf - self.x) as f32
    }

    pub fn frame(&self, x: f32) -> f64 {
        (x as f64 + self.x) / self.ppf
    }

    /// The least zoom: the whole film with a little air behind it.
    fn least(&self, duration: i64) -> f64 {
        (self.width.max(1.) as f64 * 0.96 / duration.max(250) as f64).min(4.)
    }

    fn keep(&mut self, duration: i64) {
        self.x = self.x.clamp(0., (duration as f64 * self.ppf - self.width as f64 * 0.6).max(0.));
    }

    pub fn zoom(&mut self, factor: f64, x: f32, duration: i64) {
        let still = self.frame(x);
        self.ppf = (self.ppf * factor).clamp(self.least(duration), MAX_PPF);
        self.x = still * self.ppf - x as f64;
        self.keep(duration);
    }

    pub fn scroll(&mut self, by: f64, duration: i64) {
        self.x += by;
        self.keep(duration);
    }

    pub fn show(&mut self, from: f64, to: f64, duration: i64) {
        self.ppf = (self.width.max(1.) as f64 / (to - from).max(1.)).clamp(self.least(duration), MAX_PPF);
        self.x = from * self.ppf;
        self.keep(duration);
    }

    /// Scrolls until the frame can be seen. `page` turns the page like a book, for playback. True when it moved.
    pub fn reveal(&mut self, frame: i64, page: bool, duration: i64) -> bool {
        let x = self.at(frame as f64);
        if x >= 0. && x <= self.width - if page { 12. } else { 0. } {
            return false;
        }
        let was = self.x;
        self.x = frame as f64 * self.ppf - self.width as f64 * if page { 0.03 } else { 0.5 };
        self.keep(duration);
        (self.x - was).abs() > 0.5
    }

    pub fn range(&self) -> (i64, i64) {
        (self.frame(0.).floor().max(0.) as i64, self.frame(self.width).ceil() as i64)
    }

    pub fn stretch(&self, duration: i64) -> Stretch {
        let width = self.width.max(1.) as f64;
        Stretch { from: self.frame(0.), to: self.frame(self.width), least: width / MAX_PPF, most: width / self.least(duration) }
    }
}

/// The distance between the labelled marks of the ruler and the number of parts between them, in frames.
pub fn ruler_step(ppf: f64, rate: Rate) -> (i64, i64) {
    const LEAST: f64 = 148.;
    let fps = rate.nominal().max(1);
    if fps as f64 * ppf >= LEAST * 2. {
        let half = (fps / 2).max(1);
        return (half, if half % 4 == 0 { 4 } else { 1 });
    }
    let steps = [(1, 5), (2, 4), (5, 5), (10, 5), (15, 3), (30, 6), (60, 6), (120, 4), (300, 5), (600, 5), (900, 3), (1800, 6), (3600, 6), (7200, 4)];
    let (s, parts) = steps.into_iter().find(|s| (s.0 * fps) as f64 * ppf >= LEAST).unwrap_or((18_000, 5));
    (s * fps, if (s * fps) % parts == 0 { parts } else { 1 })
}

/// One line of the tool.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// A track. `first` is where the name of its group stands, `last` ends the group.
    Track { track: Id, role: TrackRole, first: bool, last: bool },
    /// A group that is folded, with its tracks.
    Folded { role: TrackRole, tracks: Vec<Id> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub line: Line,
    pub top: f32,
    pub tall: f32,
}

/// The sound tracks from the top down, each in its group.
pub fn lines(s: &Sequence, folded: &[TrackRole], (track, fold, gap): (f32, f32, f32)) -> Vec<Place> {
    let mut out: Vec<Place> = vec![];
    let mut y = 0.;
    for (role, list) in s.groups().into_iter().filter(|g| g.0.kind() == TrackKind::Audio) {
        if folded.contains(&role) {
            out.push(Place { line: Line::Folded { role, tracks: list.iter().map(|i| s.tracks[*i].id).collect() }, top: y, tall: fold });
            y += fold + gap;
            continue;
        }
        for (n, i) in list.iter().enumerate() {
            out.push(Place { line: Line::Track { track: s.tracks[*i].id, role, first: n == 0, last: n + 1 == list.len() }, top: y, tall: track });
            y += track + gap;
        }
    }
    out
}

/// How high all lines are together.
pub fn tall_of(all: &[Place]) -> f32 {
    all.last().map_or(0., |p| p.top + p.tall)
}

pub fn group_name(role: TrackRole) -> &'static str {
    match role {
        TrackRole::Voice => "Voice",
        TrackRole::Music => "Music",
        _ => "Sound",
    }
}

/// The labels of the scale beside the meter of the whole film, each with the middle of its words from the top. 0 and the
/// target always stay. Others are there when they touch none that is there already.
pub fn scale(tall: f32, target: f64, line: f32) -> Vec<(i32, f32)> {
    let air = line + 2.;
    let half = line / 2.;
    let y = |db: i32| (tall * (1. - meter_place(db as f32))).clamp(half, (tall - half).max(half));
    let target = target.round() as i32;
    let zero = y(0);
    let mut out = vec![(0, zero), (target, y(target).max(zero + air))];
    for db in [-6, -24, -48, -12, -36, -3, -18, 6] {
        let at = y(db);
        if at + half <= tall && out.iter().all(|o| (o.1 - at).abs() >= air) {
            out.push((db, at));
        }
    }
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

/// "-14" with a real minus sign, as short as it goes.
pub fn whole(db: i32) -> String {
    if db < 0 { format!("\u{2212}{}", -db) } else { db.to_string() }
}

/// "-12.3" with a real minus sign. Silence is a dash.
pub fn signed(db: f64) -> String {
    let n = (db * 10.).round() / 10.;
    if !n.is_finite() || n <= -69.5 {
        "\u{2013}".into()
    } else if n < 0. {
        format!("\u{2212}{:.1}", -n)
    } else {
        format!("{:.1}", n.abs())
    }
}

/// The level of a clip in words: "-3.5 dB", "Silent".
pub fn level_name(db: f64) -> String {
    if db <= -95.9 { "Silent".into() } else { format!("{} dB", signed(db)) }
}

pub fn volume(c: &Clip) -> f64 {
    c.audio.params.get("volume").map_or(0., |p| p.value.num())
}

/// The level at a frame of the clip, with its points.
pub fn volume_at(c: &Clip, frame: f64, fps: f64) -> f64 {
    c.audio.params.get("volume").map_or(0., |p| if p.animated() { p.at(frame, fps).num() } else { p.value.num() })
}

pub fn volume_points(c: &Clip) -> impl DoubleEndedIterator<Item = (i64, f64)> {
    c.audio.params.get("volume").into_iter().flat_map(|p| &p.keys).map(|k| (k.t, k.v.num()))
}

pub fn moves(c: &Clip) -> bool {
    c.audio.params.get("volume").is_some_and(Param::animated)
}

pub fn fades(c: &Clip) -> (i64, i64) {
    let f = |k: &str| c.audio.params.get(k).map_or(0, |p| p.value.num() as i64).clamp(0, c.duration);
    (f("fade_in"), f("fade_out"))
}

/// Where a level is drawn, from 0 at the top of the wave to 1 at its foot.
pub fn level_place(db: f64) -> f32 {
    1. - fader_place(db) as f32
}

/// A level after it was dragged so many pixels down on a wave of this height.
fn pulled(from: f64, down: f32, wave: f32) -> f64 {
    let to = fader_db((fader_place(from) - (down / wave.max(8.)) as f64).clamp(0., 1.));
    // Normal level is easy to find again.
    if to.abs() < 0.35 { 0. } else { to }
}

fn tenth(db: f64) -> f64 {
    (db.clamp(-96., 24.) * 10.).round() / 10.
}

/// What the pointer has taken hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// The level line of a clip, held at this frame of the clip.
    Line { clip: Id, at: i64 },
    /// A point of it.
    Point { clip: Id, at: i64, fresh: bool },
}

impl Grip {
    pub fn clip(&self) -> Id {
        match self {
            Grip::Line { clip, .. } | Grip::Point { clip, .. } => *clip,
        }
    }

    /// What the undo list calls it.
    pub fn label(&self) -> &'static str {
        match self {
            Grip::Line { .. } => "Change the level",
            Grip::Point { fresh: true, .. } => "Add a keyframe",
            Grip::Point { .. } => "Move a keyframe",
        }
    }
}

/// The commands of a drag so many frames to the right and pixels down, from the film as it was when the drag began.
/// `chosen` are the selected clips: the whole line moves on all of them, a point on its own clip only.
pub fn drag(grip: Grip, frames: i64, down: f32, s: &Sequence, chosen: &[Id], wave: f32) -> Vec<Command> {
    let fps = s.settings.rate.fps();
    let Some((track, c)) = s.find_clip(grip.clip()) else { return vec![] };
    if track.locked {
        return vec![];
    }
    match grip {
        Grip::Line { clip, at } => {
            let from = volume_at(c, at as f64, fps);
            let by = if down == 0. { 0. } else { pulled(from, down, wave) - from };
            let ids = if chosen.contains(&clip) { chosen.to_vec() } else { vec![clip] };
            let own = ids.into_iter().filter_map(|id| s.find_clip(id)).filter(|(t, _)| t.kind == TrackKind::Audio && !t.locked);
            own.flat_map(|(_, c)| raised(c, by)).collect()
        }
        Grip::Point { clip, at, fresh } => {
            let from = volume_at(c, at as f64, fps);
            // A point stays between its neighbours and inside the clip.
            let least = volume_points(c).map(|p| p.0).filter(|t| *t < at).max().map_or(0, |t| t + 1).max(0);
            let most = volume_points(c).map(|p| p.0).filter(|t| *t > at).min().map_or(c.duration - 1, |t| t - 1).min(c.duration - 1);
            let to = (at + frames).clamp(least, most.max(least));
            let level = if down == 0. { from } else { tenth(pulled(from, down, wave)) };
            let set = Command::SetKey { clip, path: VOLUME.into(), frame: to, value: Value::Num(level), ease: fresh.then_some(Ease::Linear) };
            let go = (!fresh && to != at).then(|| Command::MoveKey { clip, path: VOLUME.into(), from: at, to });
            go.into_iter().chain([set]).collect()
        }
    }
}

/// A clip so many dB louder. One with points goes up and down as a whole.
pub fn raised(c: &Clip, by: f64) -> Vec<Command> {
    let level = |v: f64| Value::Num(tenth(v + by));
    if volume_points(c).next().is_some() {
        volume_points(c).map(|(frame, v)| Command::SetKey { clip: c.id, path: VOLUME.into(), frame, value: level(v), ease: None }).collect()
    } else {
        vec![Command::SetParam { clip: c.id, path: VOLUME.into(), value: level(volume(c)) }]
    }
}

/// The stretches of a loudness curve above the target, as index ranges.
pub fn above(list: &[f32], target: f32) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for (i, v) in list.iter().enumerate() {
        if *v > target {
            match out.last_mut() {
                Some(l) if l.1 == i => l.1 = i + 1,
                _ => out.push((i, i + 1)),
            }
        }
    }
    out
}

/// The curve in as many values as there are pixels: the loudest of each stretch, so that nothing over the target is lost.
pub fn squeezed(list: &[f32], columns: usize) -> Vec<f32> {
    let n = columns.max(1);
    if list.is_empty() {
        return vec![];
    }
    let at = |i: usize| i * list.len() / n;
    (0..n).map(|i| list[at(i)..at(i + 1).max(at(i) + 1).min(list.len())].iter().copied().fold(f32::MIN, f32::max)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use vv_core::model::{Content, Track};

    fn film(points: &[(i64, f64)]) -> Sequence {
        let mut c = Clip::new(7, "A", Content::Null, 100, 200);
        if !points.is_empty() {
            let mut p = Param::from(0.);
            points.iter().for_each(|(t, v)| p.set_key(*t, Value::Num(*v), Some(Ease::Linear)));
            c.audio.params.insert("volume".into(), p);
        }
        let mut t = Track::new(3, TrackKind::Audio, "Narration");
        t.clips.push(Arc::new(c));
        let mut s = (*vv_core::model::Project::new("P").sequences[0]).clone();
        s.tracks = vec![Arc::new(t)];
        s
    }

    fn number(c: &Command) -> f64 {
        match c {
            Command::SetKey { value, .. } | Command::SetParam { value, .. } => value.num(),
            _ => f64::NAN,
        }
    }

    #[test]
    fn labels_of_the_scale_never_touch_and_0_and_the_target_stay() {
        // The room beside the bars at 1680 x 1050 and at 1280 x 800, and one far too low.
        for tall in [282_f32, 208., 90.] {
            for target in [-14., -16., -23., -24.] {
                let all = scale(tall, target, 16.);
                assert!(all.iter().any(|l| l.0 == 0) && all.iter().any(|l| l.0 == target as i32), "{tall} {target}: {all:?}");
                assert!(all.windows(2).all(|w| w[1].1 - w[0].1 >= 16.), "{tall} {target}: {all:?}");
                assert!(all.iter().all(|l| l.1 >= 8. && l.1 <= tall - 8.), "{tall} {target}: {all:?}");
                assert!(all.windows(2).all(|w| w[0].0 > w[1].0), "loud above quiet: {all:?}");
            }
        }
        assert!(scale(282., -14., 16.).iter().all(|l| l.0 != -12), "12 would touch the target");
    }

    #[test]
    fn a_line_goes_up_and_down_and_finds_its_normal_level() {
        let s = film(&[]);
        let grip = Grip::Line { clip: 7, at: 10 };
        let down = drag(grip, 0, 6., &s, &[], 30.);
        assert!(matches!(&down[..], [Command::SetParam { clip: 7, path, .. }] if path == VOLUME));
        assert!(number(&down[0]) < -3.);
        assert_eq!(number(&drag(grip, 0, 0.2, &s, &[], 30.)[0]), 0., "a little is nothing");
    }

    #[test]
    fn a_line_with_points_keeps_its_shape() {
        let s = film(&[(0, -6.), (50, -12.)]);
        let list = drag(Grip::Line { clip: 7, at: 0 }, 0, -4., &s, &[7], 30.);
        assert_eq!(list.len(), 2);
        assert!((number(&list[0]) - number(&list[1]) - 6.).abs() < 0.11);
        assert!(number(&list[0]) > -6.);
    }

    #[test]
    fn a_new_point_stands_on_the_line_and_stays_between_its_neighbours() {
        let s = film(&[(0, 0.), (100, -10.)]);
        let new = drag(Grip::Point { clip: 7, at: 50, fresh: true }, 0, 0., &s, &[], 30.);
        assert!(matches!(&new[..], [Command::SetKey { frame: 50, ease: Some(Ease::Linear), .. }]));
        assert!((number(&new[0]) + 5.).abs() < 0.01);
        let far = drag(Grip::Point { clip: 7, at: 50, fresh: false }, 500, 0., &s, &[], 30.);
        assert!(matches!(&far[..], [Command::MoveKey { from: 50, to: 99, .. }, Command::SetKey { frame: 99, .. }]));
    }

    #[test]
    fn a_locked_track_stays_as_it_is() {
        let mut s = film(&[]);
        Arc::make_mut(&mut s.tracks[0]).locked = true;
        assert!(drag(Grip::Line { clip: 7, at: 0 }, 0, 9., &s, &[], 30.).is_empty());
    }

    #[test]
    fn a_curve_keeps_its_loud_places() {
        let mut list = vec![-20_f32; 3000];
        list[1501] = -9.;
        let short = squeezed(&list, 100);
        assert_eq!(short.len(), 100);
        assert_eq!(above(&short, -14.), [(50, 51)]);
        assert_eq!(above(&[-10., -10., -20., -10.], -14.), [(0, 2), (3, 4)]);
        assert_eq!(squeezed(&[-3.], 4), [-3.; 4]);
    }

    #[test]
    fn the_view_turns_the_page_and_stays_in_the_film() {
        let mut v = View { ppf: 1., x: 0., width: 100. };
        assert!(!v.reveal(50, true, 1000));
        assert!(v.reveal(95, true, 1000));
        assert!((v.at(95.) - 3.).abs() < 0.01);
        v.scroll(-9999., 1000);
        assert_eq!(v.x, 0.);
        let still = v.frame(40.);
        v.zoom(3., 40., 1000);
        assert!((v.frame(40.) - still).abs() < 0.01);
        v.zoom(0.0001, 0., 1000);
        assert!(v.at(1000.) <= 100., "the whole film can be seen");
    }

    #[test]
    fn numbers_have_a_real_minus_and_no_minus_zero() {
        assert_eq!((signed(-0.04), signed(-12.34), signed(1.), signed(-120.)), ("0.0".into(), "\u{2212}12.3".into(), "1.0".into(), "\u{2013}".into()));
        assert_eq!((level_name(-96.), whole(-14)), ("Silent".into(), "\u{2212}14".into()));
    }
}
