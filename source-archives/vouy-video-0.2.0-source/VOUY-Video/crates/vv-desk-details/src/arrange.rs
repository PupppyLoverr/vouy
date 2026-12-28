//! Ready arrangements of two or more pictures that are seen at the same time: side by side, one above the other,
//! small in a corner, a grid, thirds. A table, and a function that turns a line of it into commands.
//!
//! This file knows only `vv_core`, so it can move below the window as it is.
//!
//! The first picture is the lowest one in the film. It gets the first part.

use vv_core::model::{Clip, Content, Project, TrackKind, TrackRole};
use vv_core::{Command, Id, Value};

/// A part of the film's frame, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

const fn p(x: f64, y: f64, w: f64, h: f64) -> Part {
    Part { x, y, w, h }
}

impl Part {
    pub const WHOLE: Part = p(0., 0., 1., 1.);

    pub fn overlaps(&self, o: &Part) -> bool {
        const E: f64 = 1e-6;
        self.x + self.w > o.x + E && o.x + o.w > self.x + E && self.y + self.h > o.y + E && o.y + o.h > self.y + E
    }
}

/// The shape of a film.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Wide,
    Square,
    Tall,
}

impl Shape {
    pub const ALL: [Shape; 3] = [Shape::Wide, Shape::Square, Shape::Tall];

    pub fn of(width: u32, height: u32) -> Shape {
        match f64::from(width.max(1)) / f64::from(height.max(1)) {
            r if r > 1.2 => Shape::Wide,
            r if r < 0.8 => Shape::Tall,
            _ => Shape::Square,
        }
    }
}

/// The parts for two pictures, for three, and so on.
type Parts = &'static [&'static [Part]];

pub struct Arrangement {
    /// Does not change, so that others can name it.
    pub id: &'static str,
    pub name: &'static str,
    /// What it does, in one sentence.
    pub about: &'static str,
    /// The later parts lie on the first one. In every other arrangement no two parts overlap.
    pub on_top: bool,
    wide: Parts,
    square: Parts,
    tall: Parts,
}

const T: f64 = 1. / 3.;
const TT: f64 = 2. / 3.;

const COLUMNS: Parts = &[
    &[p(0., 0., 0.5, 1.), p(0.5, 0., 0.5, 1.)],
    &[p(0., 0., T, 1.), p(T, 0., T, 1.), p(TT, 0., T, 1.)],
    &[p(0., 0., 0.25, 1.), p(0.25, 0., 0.25, 1.), p(0.5, 0., 0.25, 1.), p(0.75, 0., 0.25, 1.)],
];

const LINES: Parts = &[
    &[p(0., 0., 1., 0.5), p(0., 0.5, 1., 0.5)],
    &[p(0., 0., 1., T), p(0., T, 1., T), p(0., TT, 1., T)],
    &[p(0., 0., 1., 0.25), p(0., 0.25, 1., 0.25), p(0., 0.5, 1., 0.25), p(0., 0.75, 1., 0.25)],
];

/// Every line of the grid is filled, so the last pictures get wider when the number is odd.
const GRID: Parts = &[
    &[],
    &[p(0., 0., 0.5, 0.5), p(0.5, 0., 0.5, 0.5), p(0., 0.5, 1., 0.5)],
    &[p(0., 0., 0.5, 0.5), p(0.5, 0., 0.5, 0.5), p(0., 0.5, 0.5, 0.5), p(0.5, 0.5, 0.5, 0.5)],
    &[p(0., 0., T, 0.5), p(T, 0., T, 0.5), p(TT, 0., T, 0.5), p(0., 0.5, 0.5, 0.5), p(0.5, 0.5, 0.5, 0.5)],
    &[p(0., 0., T, 0.5), p(T, 0., T, 0.5), p(TT, 0., T, 0.5), p(0., 0.5, T, 0.5), p(T, 0.5, T, 0.5), p(TT, 0.5, T, 0.5)],
];

const GRID_TALL: Parts = &[
    &[],
    &[p(0., 0., 1., 0.5), p(0., 0.5, 0.5, 0.5), p(0.5, 0.5, 0.5, 0.5)],
    &[p(0., 0., 0.5, 0.5), p(0.5, 0., 0.5, 0.5), p(0., 0.5, 0.5, 0.5), p(0.5, 0.5, 0.5, 0.5)],
    &[p(0., 0., 1., T), p(0., T, 0.5, T), p(0.5, T, 0.5, T), p(0., TT, 0.5, T), p(0.5, TT, 0.5, T)],
    &[p(0., 0., 0.5, T), p(0.5, 0., 0.5, T), p(0., T, 0.5, T), p(0.5, T, 0.5, T), p(0., TT, 0.5, T), p(0.5, TT, 0.5, T)],
];

/// Small pictures stand 4 % from the edges, one above the other.
const CORNER: Parts = &[
    &[Part::WHOLE, p(0.68, 0.68, 0.28, 0.28)],
    &[Part::WHOLE, p(0.68, 0.68, 0.28, 0.28), p(0.68, 0.37, 0.28, 0.28)],
    &[Part::WHOLE, p(0.68, 0.68, 0.28, 0.28), p(0.68, 0.37, 0.28, 0.28), p(0.68, 0.06, 0.28, 0.28)],
];

/// Tall films keep their lower end free for captions and the buttons of the places that show them.
const CORNER_TALL: Parts = &[
    &[Part::WHOLE, p(0.56, 0.05, 0.38, 0.22)],
    &[Part::WHOLE, p(0.56, 0.05, 0.38, 0.22), p(0.56, 0.29, 0.38, 0.22)],
    &[Part::WHOLE, p(0.56, 0.05, 0.38, 0.22), p(0.56, 0.29, 0.38, 0.22), p(0.56, 0.53, 0.38, 0.22)],
];

const THIRDS: Parts = &[
    &[p(0., 0., TT, 1.), p(TT, 0., T, 1.)],
    &[p(0., 0., TT, 1.), p(TT, 0., T, 0.5), p(TT, 0.5, T, 0.5)],
    &[p(0., 0., TT, 1.), p(TT, 0., T, T), p(TT, T, T, T), p(TT, TT, T, T)],
];

const THIRDS_TALL: Parts = &[
    &[p(0., 0., 1., TT), p(0., TT, 1., T)],
    &[p(0., 0., 1., TT), p(0., TT, 0.5, T), p(0.5, TT, 0.5, T)],
    &[p(0., 0., 1., TT), p(0., TT, T, T), p(T, TT, T, T), p(TT, TT, T, T)],
];

pub const ALL: &[Arrangement] = &[
    Arrangement { id: "side_by_side", name: "Side by side", about: "Each picture in a column of the same width.", on_top: false, wide: COLUMNS, square: COLUMNS, tall: COLUMNS },
    Arrangement { id: "above", name: "Stacked", about: "One above the other, each picture in a band of the same height.", on_top: false, wide: LINES, square: LINES, tall: LINES },
    Arrangement { id: "corner", name: "In a corner", about: "The lowest picture fills the frame, the others lie small on it.", on_top: true, wide: CORNER, square: CORNER, tall: CORNER_TALL },
    Arrangement { id: "grid", name: "A grid", about: "Three to six pictures in two or three lines.", on_top: false, wide: GRID, square: GRID, tall: GRID_TALL },
    Arrangement { id: "thirds", name: "Thirds", about: "The lowest picture gets two thirds of the frame, the others share the last third.", on_top: false, wide: THIRDS, square: THIRDS, tall: THIRDS_TALL },
];

/// The most pictures any arrangement takes.
pub const MOST: usize = 6;

pub fn by_id(id: &str) -> Option<&'static Arrangement> {
    ALL.iter().find(|a| a.id == id)
}

impl Arrangement {
    /// The part of each picture, or `None` when this arrangement is not for that many.
    pub fn parts(&self, count: usize, shape: Shape) -> Option<&'static [Part]> {
        let all = match shape {
            Shape::Wide => self.wide,
            Shape::Square => self.square,
            Shape::Tall => self.tall,
        };
        all.get(count.checked_sub(2)?).copied().filter(|p| !p.is_empty())
    }
}

/// The arrangements for this many pictures.
pub fn offered(count: usize, shape: Shape) -> impl Iterator<Item = (&'static Arrangement, &'static [Part])> {
    ALL.iter().filter_map(move |a| Some((a, a.parts(count, shape)?)))
}

/// A clip that shows a picture of its own: no title, caption, look or camera.
pub fn is_picture(p: &Project, clip: &Clip) -> bool {
    clip.enabled && matches!(clip.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. }) && p.title_of(clip).is_none()
}

/// The pictures that lie over each other at a frame of the open sequence, from the lowest up.
pub fn pictures_at(p: &Project, frame: i64) -> Vec<Id> {
    let s = p.active();
    let tracks = s.tracks_of(TrackKind::Video).filter(|t| !t.hidden && !t.locked && !matches!(t.role, Some(TrackRole::Title | TrackRole::Look)));
    tracks.filter_map(|t| t.clip_at(frame)).filter(|c| is_picture(p, c)).map(|c| c.id).collect()
}

/// The pictures among these clips, from the lowest up. Clips of locked tracks are left out.
pub fn pictures_of(p: &Project, clips: &[Id]) -> Vec<Id> {
    let s = p.active();
    let wanted: std::collections::HashSet<Id> = clips.iter().copied().collect();
    s.tracks_of(TrackKind::Video).filter(|t| !t.locked).flat_map(|t| &t.clips).filter(|c| wanted.contains(&c.id) && is_picture(p, c)).map(|c| c.id).collect()
}

/// The size of what a clip shows, in pixels.
pub fn source_size(p: &Project, clip: &Clip) -> (f64, f64) {
    let own = &p.active().settings;
    let of = |w: u32, h: u32| (f64::from(w.max(1)), f64::from(h.max(1)));
    match &clip.content {
        Content::Media { media } => p.media(*media).filter(|m| m.info.width > 0).map(|m| of(m.info.width, m.info.height)),
        Content::Sequence { sequence } => p.sequence(*sequence).map(|s| of(s.settings.width, s.settings.height)),
        _ => None,
    }
    .unwrap_or(of(own.width, own.height))
}

/// How a picture fills a part without a bent shape: its size in %, its place from the middle of the frame, and
/// what is cropped at the left and right and at the top and bottom, each side in %.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lie {
    pub size: f64,
    pub position: [f64; 2],
    pub crop: [f64; 2],
}

pub fn lie(frame: (f64, f64), source: (f64, f64), part: &Part) -> Lie {
    // At 100 % a picture fits into the frame.
    let k = (frame.0 / source.0).min(frame.1 / source.1);
    let layer = (source.0 * k, source.1 * k);
    let (w, h) = (part.w * frame.0, part.h * frame.1);
    let size = (w / layer.0).max(h / layer.1);
    let cut = |part: f64, whole: f64| ((1. - part / whole) * 50.).clamp(0., 50.);
    Lie {
        size: size * 100.,
        position: [(part.x + part.w / 2. - 0.5) * frame.0, (part.y + part.h / 2. - 0.5) * frame.1],
        crop: [cut(w, layer.0 * size), cut(h, layer.1 * size)],
    }
}

/// The commands that arrange these clips, given from the lowest up. Run them as one step. Every picture gets one
/// place for its whole length, so keyframes of its place, its size, its rotation and its crop go.
pub fn commands(p: &Project, clips: &[Id], arrangement: &Arrangement) -> Vec<Command> {
    let s = p.active();
    let frame = (f64::from(s.settings.width), f64::from(s.settings.height));
    let Some(parts) = arrangement.parts(clips.len(), Shape::of(s.settings.width, s.settings.height)) else { return vec![] };
    let round = |v: f64| (v * 100.).round() / 100.;
    let mut out = vec![];
    for (id, part) in clips.iter().zip(parts) {
        let Some((_, clip)) = s.find_clip(*id) else { return vec![] };
        let l = lie(frame, source_size(p, clip), part);
        // Rounded up, so that no line of the ground shows between two parts.
        let size = (l.size * 100.).ceil() / 100.;
        let values: [(&str, Value); 8] = [
            ("fit", "fit".into()),
            ("scale", [size, size].into()),
            ("position", l.position.map(round).into()),
            ("rotation", 0.0.into()),
            ("crop_left", round(l.crop[0]).into()),
            ("crop_right", round(l.crop[0]).into()),
            ("crop_top", round(l.crop[1]).into()),
            ("crop_bottom", round(l.crop[1]).into()),
        ];
        out.extend(values.into_iter().map(|(key, value)| Command::SetParam { clip: *id, path: format!("transform.{key}"), value }));
    }
    out
}

/// Which arrangement these clips have now.
pub fn now(p: &Project, clips: &[Id]) -> Option<&'static str> {
    let same = |c: &Command| {
        let Command::SetParam { clip, path, value } = c else { return false };
        let Some((_, clip)) = p.active().find_clip(*clip) else { return false };
        let Some(def) = path.strip_prefix("transform.").and_then(|k| vv_core::registry::TRANSFORM.param(k)) else { return false };
        let have = clip.transform.get(def.key);
        have.is_none_or(|q| q.keys.is_empty()) && have.map_or_else(|| def.default_value(), |q| q.value.clone()) == *value
    };
    ALL.iter()
        .find(|a| {
            let list = commands(p, clips, a);
            !list.is_empty() && list.iter().all(same)
        })
        .map(|a| a.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::Editor;
    use vv_core::edit::{NewClip, Placement};

    #[test]
    fn no_two_parts_overlap_unless_they_should() {
        for a in ALL {
            let mut some = 0;
            for shape in Shape::ALL {
                for n in 2..=MOST {
                    let Some(parts) = a.parts(n, shape) else { continue };
                    some += 1;
                    assert_eq!(parts.len(), n, "{} for {n}, {shape:?}", a.id);
                    for (i, part) in parts.iter().enumerate() {
                        assert!(part.x >= 0. && part.y >= 0. && part.x + part.w <= 1. + 1e-9 && part.y + part.h <= 1. + 1e-9, "{} leaves the frame", a.id);
                        for other in &parts[i + 1..] {
                            assert_eq!(part.overlaps(other), a.on_top && i == 0, "{} for {n}, {shape:?}: {part:?} {other:?}", a.id);
                        }
                    }
                    let filled: f64 = parts.iter().skip(usize::from(a.on_top)).map(|p| p.w * p.h).sum();
                    assert!(a.on_top || (filled - 1.).abs() < 1e-9, "{} for {n}, {shape:?} leaves a hole", a.id);
                }
            }
            assert!(some >= 9, "{} is for hardly anything", a.id);
        }
        assert!(ALL.iter().all(|a| ALL.iter().filter(|b| b.id == a.id || b.name == a.name).count() == 1));
    }

    #[test]
    fn two_pictures_have_four_arrangements_and_three_have_five() {
        for shape in Shape::ALL {
            let names = |n| offered(n, shape).map(|a| a.0.name).collect::<Vec<_>>();
            assert_eq!(names(2), ["Side by side", "Stacked", "In a corner", "Thirds"]);
            assert_eq!(names(3), ["Side by side", "Stacked", "In a corner", "A grid", "Thirds"]);
            assert_eq!((names(1).len(), names(6), names(7).len()), (0, vec!["A grid"], 0));
        }
        assert_eq!([(1920, 1080), (1080, 1080), (1080, 1920), (1080, 1350)].map(|s| Shape::of(s.0, s.1)), [Shape::Wide, Shape::Square, Shape::Tall, Shape::Square]);
    }

    /// Where a picture is seen after its settings, in parts of the frame.
    fn seen(frame: (f64, f64), source: (f64, f64), l: &Lie) -> Part {
        let k = (frame.0 / source.0).min(frame.1 / source.1) * l.size / 100.;
        let (w, h) = (source.0 * k * (1. - l.crop[0] / 50.), source.1 * k * (1. - l.crop[1] / 50.));
        p(0.5 + (l.position[0] - w / 2.) / frame.0, 0.5 + (l.position[1] - h / 2.) / frame.1, w / frame.0, h / frame.1)
    }

    #[test]
    fn every_picture_fills_its_part_whatever_its_shape() {
        for frame in [(1920., 1080.), (1080., 1080.), (1080., 1920.)] {
            for source in [(3840., 2160.), (1080., 1920.), (1000., 1000.), (4000., 900.)] {
                for a in ALL {
                    for (_, parts) in (2..=MOST).filter_map(|n| Some((n, a.parts(n, Shape::of(frame.0 as u32, frame.1 as u32))?))) {
                        for part in parts {
                            let l = lie(frame, source, part);
                            let s = seen(frame, source, &l);
                            let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
                            assert!(near(s.x, part.x) && near(s.y, part.y) && near(s.w, part.w) && near(s.h, part.h), "{frame:?} {source:?} {part:?}: {s:?}");
                            assert!(l.crop.iter().any(|c| *c < 1e-9), "one way nothing is cropped");
                        }
                    }
                }
            }
        }
    }

    /// A compound clip's film of 100 frames.
    fn inner(e: &mut Editor) -> Id {
        let id = e.apply(Command::AddSequence { name: "Inner".into(), settings: None }).unwrap().created[0];
        let track = e.project().sequence(id).unwrap().tracks_of(TrackKind::Video).next().unwrap().id;
        let mut c = NewClip::new(Content::Generator { kind: "solid".into() }, 0);
        c.duration = Some(100);
        e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap();
        id
    }

    #[test]
    fn an_arrangement_is_one_step_and_is_known_again() {
        let mut e = Editor::new(Project::new("Test"));
        let mut ids = vec![];
        for i in 0..2 {
            if i > 0 {
                let sequence = e.project().active_sequence;
                e.apply(Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap();
            }
            let track = e.project().active().tracks_of(TrackKind::Video).nth(i).unwrap().id;
            let sequence = inner(&mut e);
            let mut c = NewClip::new(Content::Sequence { sequence }, 0);
            c.duration = Some(50);
            ids.push(e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0]);
        }
        let p = e.project().clone();
        assert_eq!((pictures_at(&p, 10), pictures_at(&p, 60)), (ids.clone(), vec![]));
        assert_eq!(pictures_of(&p, &[ids[1], ids[0]]), ids, "from the lowest up");
        assert_eq!(now(&p, &ids), None);
        let steps = e.history().0.len();
        let list = commands(&p, &ids, by_id("side_by_side").unwrap());
        e.transact("Arrange", |t| list.into_iter().try_for_each(|c| t.apply(c).map(|_| ()))).unwrap();
        assert_eq!(now(e.project(), &ids), Some("side_by_side"));
        assert_eq!(e.history().0.len(), steps + 1);
        let left = &e.project().active().find_clip(ids[0]).unwrap().1.transform;
        assert_eq!((left["position"].value.point()[0], left["crop_left"].value.num()), (-(p.active().settings.width as f64) / 4., 25.));
        e.undo();
        assert_eq!(e.project().active().find_clip(ids[0]).unwrap().1.transform.len(), 0);
    }
}
