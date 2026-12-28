//! Where things are in the timeline: frames to pixels and back, ruler marks, the clips of a lane and what is under the
//! pointer. Nothing here draws, so all of it can be tested.

use std::sync::Arc;

use vv_core::model::{Clip, Track, TrackKind, TrackRole, Transition};
use vv_core::{Id, Rate};

use super::shown::{Block, Film};
use super::stack::{Lane, Row, Stack};

/// A sound lane of this height or more has the names above the waves.
pub const NAMED: f32 = 34.;
/// The height of that name.
pub const SOUND_NAME: f32 = 17.;
/// The widest a frame gets.
pub const MAX_PPF: f64 = 64.;
/// How large the square of a marker on the ruler is.
pub const NOTCH: f32 = 6.;
/// How wide a grip of a selected picture is.
pub const GRIP: f32 = 9.;

/// The visible part of the timeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Pixels per frame.
    pub ppf: f64,
    /// Pixels scrolled to the right.
    pub x: f64,
    /// Pixels scrolled down.
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Default for View {
    fn default() -> Self {
        Self { ppf: 4., x: 0., y: 0., width: 1000., height: 300. }
    }
}

impl View {
    /// Pixels from the left edge of the lanes to a frame.
    pub fn at(&self, frame: f64) -> f32 {
        (frame * self.ppf - self.x) as f32
    }

    /// The frame at a distance from the left edge, with its fraction.
    pub fn frame(&self, x: f32) -> f64 {
        (x as f64 + self.x) / self.ppf
    }

    /// The least zoom: the whole sequence takes a little over half of the width. A short one has a minute or so around it.
    pub fn least(&self, duration: i64) -> f64 {
        (self.width as f64 * 0.6 / duration.max(1500) as f64).min(4.)
    }

    /// Zooms by `factor` and keeps the frame under `x` where it is.
    pub fn zoom(&mut self, factor: f64, x: f32, duration: i64) {
        let still = self.frame(x);
        self.ppf = (self.ppf * factor).clamp(self.least(duration), MAX_PPF);
        self.x = still * self.ppf - x as f64;
        self.keep(duration, None);
    }

    /// Shows a range of frames, with a little room around it.
    pub fn show(&mut self, from: i64, to: i64, duration: i64) {
        let room = (self.width as f64 * 0.94).max(1.);
        self.ppf = (room / (to - from).max(1) as f64).clamp(self.least(duration), MAX_PPF);
        self.x = from as f64 * self.ppf - (self.width as f64 - (to - from) as f64 * self.ppf) / 2.;
        if from == 0 {
            self.x = 0.;
        }
        self.keep(duration, None);
    }

    /// Shows a stretch from edge to edge.
    pub fn show_exactly(&mut self, from: f64, to: f64, duration: i64) {
        self.ppf = (self.width.max(1.) as f64 / (to - from).max(1e-6)).clamp(self.least(duration), MAX_PPF);
        self.x = from * self.ppf;
        self.keep(duration, None);
    }

    /// The stretch that is seen, and how short and long it can get.
    pub fn stretch(&self, duration: i64) -> crate::stretch::Stretch {
        let width = self.width.max(1.) as f64;
        crate::stretch::Stretch { from: self.frame(0.), to: self.frame(self.width), least: width / MAX_PPF, most: width / self.least(duration) }
    }

    /// How far it scrolls to the right. There is always some empty time after the end.
    pub fn max_x(&self, duration: i64) -> f64 {
        (duration as f64 * self.ppf - self.width as f64 * 0.4).max(0.)
    }

    /// Stays inside the sequence, and inside the lanes when their height is given. Lanes that fit do not scroll.
    pub fn keep(&mut self, duration: i64, lanes: Option<f32>) {
        self.x = self.x.clamp(0., self.max_x(duration));
        if let Some(h) = lanes {
            self.y = self.y.clamp(0., (h - self.height).max(0.));
        }
    }

    /// Scrolls so that a frame can be seen. `page` turns the page like a book, for playback.
    pub fn reveal(&mut self, frame: i64, page: bool) -> bool {
        let x = self.at(frame as f64);
        let edge = 24_f32.min(self.width / 4.);
        if x >= if page { 0. } else { edge } && x <= self.width - edge {
            return false;
        }
        let to = if page { edge as f64 } else { self.width as f64 / 2. };
        let next = (frame as f64 * self.ppf - to).max(0.);
        let moved = (next - self.x).abs() > 0.5;
        self.x = next;
        moved
    }

    /// The frames that can be seen.
    pub fn range(&self) -> (i64, i64) {
        (self.frame(0.).floor().max(0.) as i64, self.frame(self.width).ceil() as i64)
    }
}

/// The distance between the labelled marks of the ruler and the number of parts between them, in frames.
pub fn ruler_step(ppf: f64, rate: Rate) -> (i64, i64) {
    // Few labels: the ruler is read at a glance and leaves the clips the attention.
    const LEAST: f64 = 148.;
    let fps = rate.nominal();
    for (frames, parts) in [(1, 1), (2, 2), (5, 5), (10, 5)] {
        if frames < fps && fps % frames == 0 && frames as f64 * ppf >= LEAST {
            return (frames, parts);
        }
    }
    for (seconds, parts) in
        [(1, 5), (2, 4), (5, 5), (10, 5), (15, 3), (30, 6), (60, 6), (120, 4), (300, 5), (600, 5), (900, 3), (1800, 6), (3600, 6), (7200, 4), (18_000, 5)]
    {
        let frames = seconds * fps;
        if frames as f64 * ppf >= LEAST {
            return (frames, if frames % parts == 0 { parts } else { 1 });
        }
    }
    (36_000 * fps, 10)
}

/// The part of a clip under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// True in the upper half.
    Body(bool),
    Start,
    End,
    FadeIn,
    FadeOut,
    Volume,
    /// A point of the volume, by its frame inside the clip.
    Point(i64),
    /// The mark that says how far a sound is out of step.
    Apart,
}

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Clip {
        clip: Id,
        track: Id,
        spot: Spot,
    },
    Transition {
        id: Id,
        track: Id,
        end: Option<bool>,
    },
    /// Empty space on a track. `gap` tells whether a clip follows.
    Empty {
        track: Id,
        gap: bool,
    },
    /// Empty space of a folded group with several tracks.
    Group(TrackRole),
    /// The name line of an open group.
    Head(TrackRole),
    /// The row that says how many tracks are left out.
    More(TrackRole),
    /// Between the ruler and the first lane.
    Above,
    /// Below all lanes.
    Below,
}

/// The frames to show at first. Short sequences leave room for the next clips, `half` is half a minute.
pub fn roomy(duration: i64, half: i64) -> i64 {
    if duration == 0 { half } else { duration.max((duration * 3).min(half / 2)) }
}

/// How much of each end of a clip is there to grab. Narrow clips keep a body in the middle.
pub fn edge(width: f32) -> f32 {
    (width / 4.).clamp(1., 6.)
}

/// Where the volume line of a sound clip is, from 0 at the top of its wave to 1 at the bottom.
pub fn volume_place(db: f64) -> f32 {
    crate::ui::fader_place(db).mul_add(-1., 1.) as f32
}

/// The wave area of a sound clip: its top and height inside the lane.
pub fn wave_area(height: f32) -> (f32, f32) {
    if height >= NAMED { (SOUND_NAME, height - SOUND_NAME - 3.) } else { (3., height - 6.) }
}

/// Where a transition is drawn in a lane: two thirds of its height, in the middle.
pub fn transition_area(height: f32) -> (f32, f32) {
    let tall = (height * 2. / 3.).round();
    (((height - tall) / 2.).round(), tall)
}

/// The first clip that ends after `frame`.
pub fn first_after(t: &Track, frame: i64) -> usize {
    t.clips.partition_point(|c| c.end() <= frame)
}

pub fn fades(c: &Clip) -> (i64, i64) {
    let f = |k: &str| c.audio.params.get(k).map_or(0, |p| p.value.num() as i64).clamp(0, c.duration);
    (f("fade_in"), f("fade_out"))
}

/// The kinds of tracks whose clips fade by a transition at one end.
fn fades_by_transition(role: TrackRole) -> bool {
    matches!(role, TrackRole::Picture | TrackRole::Title)
}

/// How long a clip fades in and out, in frames. `None` where it cannot: the end belongs to a transition with a neighbour,
/// or this kind of clip has no fades.
pub fn fades_of(t: &Track, c: &Clip) -> [Option<i64>; 2] {
    if t.kind == TrackKind::Audio {
        let (a, b) = fades(c);
        return [Some(a), Some(b)];
    }
    if !fades_by_transition(t.group()) {
        return [None, None];
    }
    let own = |start: bool| {
        let sides = |x: &Transition| if start { (x.right, x.left) } else { (x.left, x.right) };
        match t.transitions.iter().map(|x| (sides(x), x.duration)).find(|x| x.0.0 == Some(c.id)) {
            Some(((_, Some(_)), _)) => None,
            Some((_, long)) => Some(long.min(c.duration)),
            None => Some(0),
        }
    };
    [own(true), own(false)]
}

/// The places of the two handles that change the fades, from the left end of the lanes, and their height in the lane.
/// Nothing in a lane that is too low or for a clip that is too narrow.
pub fn handles(v: &View, lane: &Lane, s: &Seen) -> Option<([Option<f32>; 2], f32)> {
    let c = s.clip;
    let (a, b) = (v.at(c.start as f64), v.at(c.end() as f64));
    let sound = s.track.kind == TrackKind::Audio;
    if b - a <= 40. || lane.height < if sound { NAMED } else { 24. } || sound && s.under > 0 {
        return None;
    }
    // Without a fade the handle stands beside the place where the end of the clip is grabbed.
    let (inset, y) = if sound { (8., wave_area(lane.height).0 + 4.) } else { (if is_large_picture(lane) { GRIP + 7. } else { 12. }, 7.) };
    let (first, last) = s.ends();
    let far = |f: i64| ((f as f64 * v.ppf) as f32).max(inset);
    let [fi, fo] = fades_of(s.track, c);
    Some(([fi.filter(|_| first).map(|f| a + far(f)), fo.filter(|_| last).map(|f| b - far(f))], y))
}

pub fn volume(c: &Clip) -> f64 {
    c.audio.params.get("volume").map_or(0., |p| p.value.num())
}

/// The volume at a frame of the clip, with its points.
pub fn volume_at(c: &Clip, frame: f64, fps: f64) -> f64 {
    c.audio.params.get("volume").map_or(0., |p| if p.animated() { p.at(frame, fps).num() } else { p.value.num() })
}

/// The frames of the points of the volume, inside the clip.
pub fn volume_points(c: &Clip) -> impl DoubleEndedIterator<Item = (i64, f64)> {
    c.audio.params.get("volume").into_iter().flat_map(|p| &p.keys).map(|k| (k.t, k.v.num()))
}

/// A clip as a lane shows it. In a folded group that can be a part of it.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub track: &'a Arc<Track>,
    pub clip: &'a Arc<Clip>,
    pub start: i64,
    pub end: i64,
    /// How many clips lie under it here.
    pub under: usize,
}

impl Seen<'_> {
    /// Whether its own first and last frame are at the ends of the part that is seen.
    pub fn ends(&self) -> (bool, bool) {
        (self.start == self.clip.start, self.end == self.clip.end())
    }
}

/// The clips of a lane, in the order of time.
#[derive(Clone, Copy)]
pub enum Clips<'a> {
    Track(&'a Arc<Track>),
    Group(&'a Film, &'a [Block]),
    None,
}

impl<'a> Clips<'a> {
    pub fn of(film: &'a Film, row: Row) -> Self {
        match row {
            Row::Track { track, .. } => film.track(track).map_or(Clips::None, Clips::Track),
            Row::Folded { role, .. } => Clips::Group(film, film.blocks(role)),
            _ => Clips::None,
        }
    }

    pub fn get(&self, i: usize) -> Option<Seen<'a>> {
        match *self {
            Clips::Track(track) => track.clips.get(i).map(|clip| Seen { track, clip, start: clip.start, end: clip.end(), under: 0 }),
            Clips::Group(film, blocks) => blocks.get(i).map(|b| {
                let (track, clip) = film.clip(b);
                Seen { track, clip, start: b.start, end: b.end, under: b.under }
            }),
            Clips::None => None,
        }
    }

    /// The first one that ends after `frame`.
    pub fn first_after(&self, frame: i64) -> usize {
        match self {
            Clips::Track(t) => first_after(t, frame),
            Clips::Group(_, b) => b.partition_point(|b| b.end <= frame),
            Clips::None => 0,
        }
    }

    pub fn at(&self, frame: i64) -> Option<Seen<'a>> {
        self.get(self.first_after(frame)).filter(|s| s.start <= frame)
    }

    /// Those between two frames.
    pub fn between(self, from: i64, to: i64) -> impl Iterator<Item = Seen<'a>> {
        (self.first_after(from)..).map_while(move |i| self.get(i)).take_while(move |s| s.start < to)
    }
}

/// The transitions a lane shows: all of an open track, and of a folded group those of the clips that are seen.
pub fn transitions(film: &Film, row: Row, from: i64, to: i64) -> Vec<(Id, i64, i64, Id)> {
    let near = |track: Id| {
        let all = film.spans(track);
        all[all.partition_point(|s| s.1 <= from)..].iter().take_while(move |s| s.0 < to).map(move |s| (s.2, s.0, s.1, track))
    };
    match row {
        Row::Track { track, .. } => near(track).collect(),
        Row::Folded { role, .. } => {
            let seen = Clips::of(film, row);
            let of = |i: usize| film.sequence.tracks[i].id;
            let own = film.tracks(role).into_iter().map(of).flat_map(near);
            own.filter(|(_, a, b, track)| seen.at((a + b) / 2).or_else(|| seen.at(*a)).is_some_and(|s| s.track.id == *track)).collect()
        }
        _ => vec![],
    }
}

/// Finds what is at a point inside the lanes. `x` and `y` count from the top left corner of the visible lanes.
/// `grips` are the selected clips.
pub fn hit(film: &Film, stack: &Stack, v: &View, grips: &[Id], x: f32, y: f32) -> Hit {
    // The head of an open group lies over its tracks while they pass.
    if let Some(h) = stack.heads(v.y).find(|h| y >= h.1 && y < h.1 + h.2) {
        return Hit::Head(h.0);
    }
    let y = y + v.y;
    let Some(lane) = stack.at(y) else {
        return if y < stack.lanes.first().map_or(0., |l| l.top) { Hit::Above } else { Hit::Below };
    };
    match lane.row {
        Row::Head { role } => return Hit::Head(role),
        Row::More { role, .. } => return Hit::More(role),
        Row::Empty { track, .. } => return Hit::Empty { track, gap: false },
        _ => {}
    }
    let inner = y - lane.top;
    let (top, tall) = transition_area(lane.height);
    if inner >= top && inner < top + tall {
        let (from, to) = v.range();
        for (id, a, b, track) in transitions(film, lane.row, from, to) {
            let (xa, xb) = (v.at(a as f64), v.at(b as f64));
            if x >= xa && x <= xb && xb - xa > 8. {
                let e = edge(xb - xa);
                let end = if x < xa + e {
                    Some(false)
                } else if x > xb - e {
                    Some(true)
                } else {
                    None
                };
                return Hit::Transition { id, track, end };
            }
        }
    }
    let clips = Clips::of(film, lane.row);
    let i = clips.first_after(v.frame(x).floor() as i64);
    let place = |s: &Seen| (v.at(s.start as f64), v.at(s.end as f64));
    let Some(s) = clips.get(i).filter(|s| x >= place(s).0 - 1. && x < place(s).1) else {
        return empty(film, lane, clips.get(i).is_some());
    };
    let (a, b) = place(&s);
    let c = s.clip;
    let clip = |spot| Hit::Clip { clip: c.id, track: s.track.id, spot };
    let (w, (first, last)) = (b - a, s.ends());
    if let Some((ends, top)) = handles(v, lane, &s) {
        let near = |place: Option<f32>| place.is_some_and(|px| (x - px).abs() <= 6.) && (inner - top).abs() <= 6.;
        if near(ends[0]) {
            return clip(Spot::FadeIn);
        }
        if near(ends[1]) {
            return clip(Spot::FadeOut);
        }
    }
    if s.track.kind == TrackKind::Audio && lane.height >= NAMED && w > 30. && s.under == 0 && first && last {
        let (top, height) = wave_area(lane.height);
        let own = v.at(c.start as f64);
        let place = |db: f64| top + volume_place(db) * height;
        let point = volume_points(c)
            .map(|(t, db)| (t, (x - own - (t as f64 * v.ppf) as f32).abs().max((inner - place(db)).abs())))
            .filter(|p| p.1 <= 6.)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((t, _)) = point {
            return clip(Spot::Point(t));
        }
        let line = place(volume_at(c, v.frame(x) - c.start as f64, film.sequence.settings.rate.fps()));
        let e = edge(w);
        if (inner - line).abs() <= 4. && x > a + e && x < b - e {
            return clip(Spot::Volume);
        }
    }
    if let Some(m) = apart_place(film, v, lane, &s)
        && x >= m.0 && x < m.0 + m.2 && inner >= m.1 && inner < m.1 + m.3
    {
        return clip(Spot::Apart);
    }
    let gripped = is_large_picture(lane) && w > GRIP * 3. && grips.contains(&c.id);
    let e = if gripped { GRIP } else { edge(w) };
    clip(if first && x < a + e {
        Spot::Start
    } else if last && x >= b - e {
        Spot::End
    } else {
        Spot::Body(inner < lane.height / 2.)
    })
}

/// Where the mark "+3" of a clip that is out of step stands: left, top in the lane, width and height. It stays in sight
/// while the end of the clip is scrolled away.
pub fn apart_place(film: &Film, v: &View, lane: &Lane, s: &Seen) -> Option<(f32, f32, f32, f32)> {
    let frames = film.apart(s.clip.id)?.frames;
    let (a, b) = (v.at(s.start as f64).max(0.), v.at(s.end as f64).min(v.width));
    let tall = 15_f32.min(lane.height - 2.);
    let wide = super::step::word(frames).chars().count() as f32 * 7.5 + 8.;
    let top = if is_large_picture(lane) { lane.height - 18. } else if lane.height >= NAMED { 1. } else { ((lane.height - tall) / 2.).round() };
    (b - a >= wide + 4.).then_some((b - wide - 3., top, wide, tall))
}

/// Whether the lane shows small pictures.
pub fn is_large_picture(l: &Lane) -> bool {
    matches!(l.row, Row::Folded { role: TrackRole::Picture, line: false } | Row::Track { role: TrackRole::Picture, large: true, .. })
}

fn empty(film: &Film, lane: &Lane, gap: bool) -> Hit {
    match lane.row {
        Row::Track { track, .. } => Hit::Empty { track, gap },
        _ => match film.group(lane.row.role()).map(|g| &g.tracks[..]) {
            // One track is shown as it is, so its gaps are gaps.
            Some([(track, _)]) => Hit::Empty { track: *track, gap },
            _ => Hit::Group(lane.row.role()),
        },
    }
}

/// The clips a box touches, given in frames and in pixels of all lanes. Of a folded group those that are seen.
pub fn in_box(film: &Film, stack: &Stack, frames: (f64, f64), rows: (f32, f32)) -> Vec<Id> {
    let (a, b) = (frames.0.min(frames.1), frames.0.max(frames.1));
    let (top, bottom) = (rows.0.min(rows.1), rows.0.max(rows.1));
    let mut out: Vec<Id> = vec![];
    for l in stack.lanes.iter().filter(|l| l.top < bottom && l.bottom() > top) {
        for s in Clips::of(film, l.row).between(a.floor() as i64, b.ceil() as i64) {
            if (s.start as f64) < b && !s.track.locked && !out.contains(&s.clip.id) {
                out.push(s.clip.id);
            }
        }
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
    use std::collections::HashSet;

    use super::super::stack::{Group, Tall, Wish, stack};
    use super::*;
    use crate::theme::Sizes;
    use vv_core::Project;
    use vv_core::model::{Content, MediaInfo, MediaItem, MediaKind, Sequence};

    /// A file of so many seconds, with picture and sound unless it is only sound.
    pub fn file(id: Id, kind: MediaKind, seconds: f64) -> MediaItem {
        let info = MediaInfo { duration: seconds, width: 1920, height: 1080, rate: Rate::new(30, 1), has_video: kind != MediaKind::Audio, has_audio: kind != MediaKind::Image, ..Default::default() };
        MediaItem {
            id,
            name: format!("File {id}"),
            path: format!("/nowhere/{id}.mov"),
            kind,
            info,
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: None,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        }
    }

    /// V2: 100..150. V1: 0..50, 50..100, 120..200. A1: 0..100.
    pub fn sample() -> Sequence {
        let mut p = Project::new("Test");
        let mut s = (**p.active()).clone();
        let mut put = |track: usize, spans: &[(i64, i64)]| {
            let clips = spans.iter().map(|(a, b)| Arc::new(Clip::new(p.new_id(), "Clip", Content::Media { media: 9 }, *a, b - a))).collect();
            Arc::make_mut(&mut s.tracks[track]).clips = clips;
        };
        put(0, &[(0, 50), (50, 100), (120, 200)]);
        put(1, &[(100, 150)]);
        put(2, &[(0, 100)]);
        for (t, role) in [(0, TrackRole::Picture), (1, TrackRole::Picture), (2, TrackRole::Voice), (3, TrackRole::Music)] {
            Arc::make_mut(&mut s.tracks[t]).role = Some(role);
        }
        s
    }

    /// The film of `sample` with these groups open, every track at its large height.
    pub fn film(s: Sequence, open: &[TrackRole]) -> (Film, Stack) {
        let groups = Group::of(&s);
        let none = HashSet::new();
        let wish = Wish { open: &|r| open.contains(&r), tall: &|_| Tall::All, left_out: &none, over: None, height: 600., sizes: &Sizes::NORMAL };
        let st = stack(&groups, &wish);
        (Film::new(Arc::new(Project::new("Test")), Arc::new(s), None), st)
    }

    fn view() -> View {
        View { ppf: 4., x: 0., y: 0., width: 800., height: 400. }
    }

    #[test]
    fn frames_and_pixels_agree() {
        let v = View { x: 200., ..view() };
        assert_eq!(v.at(50.), 0.);
        assert_eq!(v.frame(0.), 50.);
        assert_eq!(v.frame(v.at(77.)), 77.);
    }

    #[test]
    fn zoom_keeps_the_frame_under_the_pointer() {
        let mut v = View { x: 400., ..view() };
        let before = v.frame(300.);
        v.zoom(2., 300., 10_000);
        assert!((v.frame(300.) - before).abs() < 1e-6 && v.ppf == 8.);
        v.zoom(1000., 300., 10_000);
        assert_eq!(v.ppf, MAX_PPF);
        v.zoom(1e-9, 300., 10_000);
        assert!(v.at(10_000.) <= v.width && v.x == 0., "the whole sequence fits");
    }

    #[test]
    fn short_sequences_do_not_get_huge() {
        assert!(view().least(0) <= 4.);
        assert_eq!([0, 30, 300, 450, 9000].map(|d| roomy(d, 900)), [900, 90, 450, 450, 9000]);
        assert!(view().least(1) > 0.);
    }

    #[test]
    fn showing_a_range_centres_it() {
        let mut v = view();
        v.show(1000, 1100, 10_000);
        assert!(v.at(1000.) > 0. && v.at(1100.) < 800.);
        assert!((v.at(1000.) - (800. - v.at(1100.))).abs() < 1.);
        v.show(0, 500, 500);
        assert_eq!(v.x, 0.);
    }

    #[test]
    fn revealing_scrolls_only_when_needed() {
        let mut v = view();
        assert!(!v.reveal(100, false));
        assert!(v.reveal(1000, false));
        assert!((v.at(1000.) - 400.).abs() < 1.);
        let mut v = view();
        assert!(v.reveal(199, true));
        assert!((v.at(199.) - 24.).abs() < 1., "a page turn puts it at the left");
    }

    #[test]
    fn the_ruler_is_never_crowded() {
        for rate in [Rate::new(24, 1), Rate::new(25, 1), Rate::new(30000, 1001), Rate::new(60, 1)] {
            let mut ppf = 0.0005;
            while ppf < 100. {
                let (major, parts) = ruler_step(ppf, rate);
                assert!(major as f64 * ppf >= 96. || major == 36_000 * rate.nominal(), "{ppf} {major}");
                assert_eq!(major % parts, 0);
                ppf *= 1.3;
            }
        }
        assert_eq!(ruler_step(4., Rate::new(25, 1)).0, 50);
    }

    #[test]
    fn the_pointer_finds_edges_and_bodies() {
        let s = sample();
        let ids: Vec<Vec<Id>> = s.tracks.iter().map(|t| t.clips.iter().map(|c| c.id).collect()).collect();
        let track: Vec<Id> = s.tracks.iter().map(|t| t.id).collect();
        let (f, st) = film(s, &[TrackRole::Picture]);
        let v = view();
        let row = |t: usize, y: f32| st.of_track(track[t], &f.groups).unwrap().top + y;
        let at = |x: f32, y: f32| hit(&f, &st, &v, &[], x, y);
        let clip = |t: usize, i: usize, spot| Hit::Clip { clip: ids[t][i], track: track[t], spot };
        assert_eq!(at(100., row(0, 10.)), clip(0, 0, Spot::Body(true)));
        assert_eq!(at(100., row(0, 60.)), clip(0, 0, Spot::Body(false)));
        assert_eq!(at(197., row(0, 10.)), clip(0, 0, Spot::End));
        assert_eq!(at(193., row(0, 10.)), clip(0, 0, Spot::Body(true)), "six pixels at each end");
        assert_eq!(hit(&f, &st, &v, &[ids[0][0]], 193., row(0, 10.)), clip(0, 0, Spot::End), "the grip of a selected picture is wider");
        assert_eq!(at(203., row(0, 10.)), clip(0, 1, Spot::Start));
        assert_eq!(at(440., row(0, 10.)), Hit::Empty { track: track[0], gap: true });
        assert_eq!(at(799., row(1, 10.)), Hit::Empty { track: track[1], gap: false });
        assert_eq!(at(10., 2.), Hit::Above);
        assert_eq!(at(10., 390.), Hit::Below);
        assert_eq!(at(10., st.block(TrackRole::Picture).unwrap().0.top + 3.), Hit::Head(TrackRole::Picture));
    }

    #[test]
    fn a_folded_group_gives_the_clip_that_is_seen() {
        let s = sample();
        let ids: Vec<Vec<Id>> = s.tracks.iter().map(|t| t.clips.iter().map(|c| c.id).collect()).collect();
        let track: Vec<Id> = s.tracks.iter().map(|t| t.id).collect();
        let (f, st) = film(s, &[]);
        let v = view();
        let top = |role| st.block(role).unwrap().0.top;
        let at = |frame: f32, y: f32| hit(&f, &st, &v, &[], frame * 4., y);
        let picture = |frame| at(frame, top(TrackRole::Picture) + 10.);
        assert_eq!(picture(125.), Hit::Clip { clip: ids[1][0], track: track[1], spot: Spot::Body(true) }, "the upper one");
        assert_eq!(picture(100.5), Hit::Clip { clip: ids[1][0], track: track[1], spot: Spot::Start }, "its own end can be trimmed");
        assert_eq!(picture(150.5), Hit::Clip { clip: ids[0][2], track: track[0], spot: Spot::Body(true) }, "where a clip comes out from under another is no end of it");
        assert_eq!(picture(199.5), Hit::Clip { clip: ids[0][2], track: track[0], spot: Spot::End });
        assert_eq!(picture(210.), Hit::Group(TrackRole::Picture));
        let voice = top(TrackRole::Voice);
        assert_eq!(at(120., voice + 10.), Hit::Empty { track: track[2], gap: false }, "one track is meant itself");
        assert_eq!(at(2., voice + SOUND_NAME + 1.), Hit::Clip { clip: ids[2][0], track: track[2], spot: Spot::FadeIn });
        assert_eq!(at(98., voice + SOUND_NAME + 1.), Hit::Clip { clip: ids[2][0], track: track[2], spot: Spot::FadeOut });
        let (wave, height) = wave_area(46.);
        assert_eq!(at(50., voice + wave + volume_place(0.) * height), Hit::Clip { clip: ids[2][0], track: track[2], spot: Spot::Volume });
    }

    #[test]
    fn pictures_and_titles_have_the_handles_of_sounds() {
        let mut s = sample();
        let (one, two) = (s.tracks[0].clips[0].clone(), s.tracks[0].clips[1].clone());
        let fade = |id, left: Option<Id>, right: Option<Id>, duration| Transition { id, kind: "cross_dissolve".into(), left, right, duration, align: Default::default(), ease: vv_core::Ease::EaseInOut, params: Default::default() };
        assert_eq!(fades_of(&s.tracks[0], &one), [Some(0), Some(0)]);
        Arc::make_mut(&mut s.tracks[0]).transitions = vec![fade(900, None, Some(one.id), 12), fade(901, Some(one.id), Some(two.id), 10)];
        assert_eq!(fades_of(&s.tracks[0], &one), [Some(12), None], "the end belongs to both clips");
        assert_eq!(fades_of(&s.tracks[0], &two), [None, Some(0)]);
        let (f, st) = film(s.clone(), &[TrackRole::Picture]);
        let (v, track) = (view(), s.tracks[0].id);
        let top = st.of_track(track, &f.groups).unwrap().top;
        let at = |x: f32, y: f32| hit(&f, &st, &v, &[], x, y);
        assert_eq!(at(48., top + 7.), Hit::Clip { clip: one.id, track, spot: Spot::FadeIn }, "12 frames of 4 pixels");
        assert_eq!(at(400. - GRIP - 7., top + 7.), Hit::Clip { clip: two.id, track, spot: Spot::FadeOut });
        assert_eq!(at(400. - 2., top + 7.), Hit::Clip { clip: two.id, track, spot: Spot::End }, "the end is still there to trim");
        assert_eq!(at(200. + GRIP + 7., top + 7.), Hit::Clip { clip: two.id, track, spot: Spot::Body(true) });
    }

    #[test]
    fn a_point_of_the_volume_can_be_grabbed() {
        let mut s = sample();
        let c = Arc::make_mut(&mut Arc::make_mut(&mut s.tracks[2]).clips[0]);
        let mut p = vv_core::Param::from(0.);
        p.set_key(25, 0.0.into(), Some(vv_core::Ease::Linear));
        p.set_key(75, (-20.).into(), Some(vv_core::Ease::Linear));
        c.audio.params.insert("volume".into(), p);
        let (id, track) = (c.id, s.tracks[2].id);
        let (f, st) = film(s, &[]);
        let lane = st.block(TrackRole::Voice).unwrap().0.clone();
        let (top, tall) = wave_area(lane.height);
        let at = |frame: f32, db: f64| hit(&f, &st, &view(), &[], frame * 4., lane.top + top + volume_place(db) * tall);
        let spot = |spot| Hit::Clip { clip: id, track, spot };
        assert_eq!(at(25., 0.), spot(Spot::Point(25)));
        assert_eq!(at(75., -20.), spot(Spot::Point(75)));
        assert_eq!(at(50., -10.), spot(Spot::Volume), "the line goes down between them");
        assert_ne!(at(50., 6.), spot(Spot::Volume));
    }

    #[test]
    fn a_box_selects_what_it_touches() {
        let mut s = sample();
        let (f, st) = film(s.clone(), &[TrackRole::Picture]);
        assert_eq!(in_box(&f, &st, (110., 40.), (0., st.height)).len(), 4);
        let main = st.of_track(s.tracks[0].id, &f.groups).unwrap();
        assert_eq!(in_box(&f, &st, (101., 119.), (main.top + 1., main.top + 5.)).len(), 0);
        Arc::make_mut(&mut s.tracks[0]).locked = true;
        let (f, st) = film(s, &[TrackRole::Picture]);
        assert_eq!(in_box(&f, &st, (0., 500.), (0., st.height)).len(), 2, "locked tracks are left alone");
    }

    #[test]
    fn a_wave_leaves_room_for_the_name_where_the_lane_is_high_enough() {
        for h in [46., 42., 36., 34.] {
            let (top, tall) = wave_area(h);
            assert!(top >= SOUND_NAME && top + tall < h);
        }
        assert_eq!(wave_area(26.), (3., 20.));
        assert_eq!(transition_area(96.), (16., 64.));
    }
}
