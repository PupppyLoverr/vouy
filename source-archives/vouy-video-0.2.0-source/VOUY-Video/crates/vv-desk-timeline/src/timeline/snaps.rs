//! What a drag catches on, and how firmly (`docs/design.md`, 5.7). Pure sums.
//!
//! A point that has caught keeps hold for a little longer than it needs to catch, so a hand that trembles stays on it.

use std::collections::HashSet;

use vv_core::Id;
use vv_core::model::{Project, Sequence, TrackKind};
use vv_core::query;

/// From this near a point catches, in pixels.
const CATCH: f64 = 9.;
/// So far the pointer has to go before it lets go.
const HOLD: f64 = 14.;
/// The playhead is what most cuts are made at. It catches from further away.
const HEAD_CATCH: f64 = 15.;
const HEAD_HOLD: f64 = 21.;
/// Another point takes over from the one that holds when it is nearer by this much.
const NEARER: f64 = HOLD - CATCH;

/// In the order in which they stand for a frame that several share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Playhead,
    Cut,
    Start,
    Mark,
    Marker,
    Scene,
    Note,
    Beat,
}

impl Kind {
    /// What stands at the line. A cut and the playhead can be seen by themselves.
    pub fn word(self) -> Option<&'static str> {
        Some(match self {
            Kind::Playhead | Kind::Cut | Kind::Start => return None,
            Kind::Mark => "In or Out",
            Kind::Marker => "Marker",
            Kind::Scene => "Scene",
            Kind::Note => "Note",
            Kind::Beat => "Beat",
        })
    }
}

/// What has caught a drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caught {
    /// The frame that is dragged, as it was before the drag.
    pub own: i64,
    /// The point it lies on.
    pub at: i64,
    pub kind: Kind,
}

/// Every place a drag can catch on, in the order of time.
#[derive(Clone, Debug, Default)]
pub struct Points {
    all: Vec<(i64, Kind)>,
    head: Option<i64>,
}

impl Points {
    /// The points of a film. `head` is the playhead, `except` are the clips that move with the drag.
    pub fn of(p: &Project, s: &Sequence, head: Option<i64>, except: &[Id]) -> Self {
        let except: HashSet<Id> = except.iter().copied().collect();
        let mut all = vec![(0, Kind::Start)];
        all.extend(s.markers.iter().map(|m| (m.frame, Kind::Marker)));
        all.extend([s.mark_in, s.mark_out].into_iter().flatten().map(|f| (f, Kind::Mark)));
        all.extend(s.notes.iter().map(|n| (n.frame, Kind::Note)));
        all.extend(s.scenes.iter().flat_map(|x| [x.start, x.end()]).map(|f| (f, Kind::Scene)));
        for t in &s.tracks {
            for c in t.clips.iter().filter(|c| !except.contains(&c.id)) {
                all.extend([(c.start, Kind::Cut), (c.end(), Kind::Cut)]);
                if t.kind == TrackKind::Audio && c.enabled {
                    all.extend(query::beats(p, s, c).into_iter().map(|f| (f, Kind::Beat)));
                }
            }
        }
        all.sort_unstable();
        all.dedup_by_key(|p| p.0);
        Self { all, head }
    }

    /// Without the point that is dragged itself.
    pub fn without(mut self, kind: Kind, frame: i64) -> Self {
        self.all.retain(|p| *p != (frame, kind));
        self
    }

    /// Without what lies at these frames.
    pub fn without_frames(mut self, frames: &[i64]) -> Self {
        self.all.retain(|p| !frames.contains(&p.0));
        self
    }

    /// The nearest point to a frame, except the playhead.
    fn nearest(&self, frame: i64) -> Option<(i64, Kind)> {
        let i = self.all.partition_point(|p| p.0 < frame);
        let near = [i.checked_sub(1).map(|i| self.all[i]), self.all.get(i).copied()];
        near.into_iter().flatten().min_by_key(|p| (p.0 - frame).abs())
    }

    /// Where a drag of `frames` comes to stand. `own` are the frames that may catch, as they were before the drag, and
    /// `held` is what holds it now. `ppf` are the pixels of a frame.
    pub fn catch(&self, held: Option<Caught>, own: &[i64], frames: i64, ppf: f64) -> (i64, Option<Caught>) {
        let far = |own: i64, at: i64| (own + frames - at).abs() as f64 * ppf;
        let mut best: Option<(f64, Caught)> = None;
        let mut offer = |own: i64, at: i64, kind: Kind, reach: f64| {
            let d = far(own, at);
            if d <= reach && best.is_none_or(|b| d < b.0) {
                best = Some((d, Caught { own, at, kind }));
            }
        };
        for own in own {
            if let Some((at, kind)) = self.nearest(own + frames) {
                offer(*own, at, kind, CATCH);
            }
            if let Some(at) = self.head {
                offer(*own, at, Kind::Playhead, HEAD_CATCH);
            }
        }
        let held = held.filter(|h| own.contains(&h.own)).map(|h| (far(h.own, h.at), h)).filter(|(d, h)| *d <= if h.kind == Kind::Playhead { HEAD_HOLD } else { HOLD });
        let now = match (held, best) {
            (Some(h), Some(b)) if b.0 + NEARER < h.0 => Some(b.1),
            (Some(h), _) => Some(h.1),
            (None, b) => b.map(|b| b.1),
        };
        (now.map_or(frames, |c| c.at - c.own), now)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vv_core::model::Clip;

    use super::*;
    use crate::timeline::geometry::tests::sample;

    fn points(at: &[(i64, Kind)], head: Option<i64>) -> Points {
        Points { all: at.to_vec(), head }
    }

    /// Goes through these places one after the other and tells where the drag stood.
    fn go(p: &Points, way: impl IntoIterator<Item = i64>, ppf: f64) -> Vec<i64> {
        let mut held = None;
        way.into_iter()
            .map(|f| {
                let (to, now) = p.catch(held, &[0], f, ppf);
                held = now;
                to
            })
            .collect()
    }

    #[test]
    fn what_has_caught_holds_longer_than_it_catches_on_both_sides() {
        let p = points(&[(100, Kind::Cut)], None);
        // One pixel to a frame: it catches 9 before and lets go more than 14 behind.
        assert_eq!(go(&p, [90, 91, 95, 109, 110, 114, 115, 110], 1.), [90, 100, 100, 100, 100, 100, 115, 110]);
        assert_eq!(go(&p, [110, 109, 105, 91, 90, 86, 85, 90], 1.), [110, 100, 100, 100, 100, 100, 85, 90]);
        assert_eq!(go(&p, [89, 91], 1.), [89, 100], "what has let go catches again");
        // The reach is one of pixels, whatever the zoom.
        assert_eq!(go(&p, [97, 98, 103, 104], 4.), [97, 100, 100, 104]);
    }

    #[test]
    fn a_nearer_point_takes_over() {
        let p = points(&[(100, Kind::Cut), (110, Kind::Marker)], None);
        assert_eq!(go(&p, [100, 104, 106, 107, 108], 1.), [100, 100, 100, 100, 110], "the first one holds a little");
        assert_eq!(go(&p, [110, 106, 104, 103, 102], 1.), [110, 110, 110, 110, 100], "and so does the second on the way back");
    }

    #[test]
    fn the_playhead_catches_from_further() {
        let p = points(&[(0, Kind::Start)], Some(200));
        assert_eq!(go(&p, [184, 185, 221, 222], 1.), [184, 200, 200, 222]);
        assert_eq!(go(&p, [216, 215, 179, 178], 1.), [216, 200, 200, 178]);
        assert_eq!(p.catch(None, &[0], 190, 1.).1.unwrap().kind, Kind::Playhead);
    }

    #[test]
    fn it_catches_on_all_that_is_in_the_film() {
        use vv_core::model::{Marker, Note, Scene};
        let mut s = sample();
        let mut p = Project::new("Test");
        s.markers.push(Marker { id: 1, frame: 20, duration: 0, name: String::new(), note: String::new(), color: 0 });
        s.notes.push(Note { id: 2, frame: 30, text: String::new(), by: "user".into(), answers: vec![] });
        s.scenes.push(Scene { id: 3, name: "One".into(), start: 40, duration: 25, chapter: None, note: String::new() });
        (s.mark_in, s.mark_out) = (Some(70), Some(80));
        let mut song = crate::timeline::geometry::tests::file(9, vv_core::model::MediaKind::Audio, 500.);
        song.analysis = Some(Arc::new(vv_core::model::Analysis { beats: vec![0.5, 1., 400.], beat_confidence: Some(0.9), ..Default::default() }));
        p.media.push(Arc::new(song));
        let rate = s.settings.rate;
        let of = Points::of(&p, &s, Some(60), &[]);
        let kind = |f: i64| of.all.iter().find(|p| p.0 == f).map(|p| p.1);
        let half = rate.frames(0.5);
        assert_eq!([20, 30, 40, 65, 70, 80, 50, 0].map(kind), [Kind::Marker, Kind::Note, Kind::Scene, Kind::Scene, Kind::Mark, Kind::Mark, Kind::Cut, Kind::Cut].map(Some));
        assert_eq!(kind(half), Some(Kind::Beat), "the clip of sound begins at the start of its file");
        assert_eq!(of.head, Some(60));
        // Speech has no beat, and what is dragged is no point for itself.
        let quiet = { let mut q = p.clone(); Arc::make_mut(Arc::make_mut(&mut q.media[0]).analysis.as_mut().unwrap()).beat_confidence = Some(0.1); q };
        assert!(Points::of(&quiet, &s, None, &[]).all.iter().all(|p| p.1 != Kind::Beat));
        let id = s.tracks[0].clips[2].id;
        assert!(Points::of(&p, &s, None, &[id]).all.iter().all(|p| p.0 != 200));
        assert!(of.without(Kind::Marker, 20).all.iter().all(|p| p.0 != 20));
    }

    /// The film of `sample` with 5,000 clips more.
    fn long() -> Sequence {
        let mut s = sample();
        let one = (*s.tracks[0].clips[0]).clone();
        for t in 0..4 {
            let clips = (0..1250).map(|i| Arc::new(Clip { id: 10_000 * (t as u64 + 1) + i, start: i as i64 * 40 + t as i64 * 7, duration: 35, ..one.clone() })).collect();
            Arc::make_mut(&mut s.tracks[t]).clips = clips;
        }
        s
    }

    #[test]
    fn a_move_in_a_film_of_five_thousand_clips_takes_less_than_four_milliseconds() {
        let s = long();
        let p = Points::of(&Project::new("Test"), &s, Some(700), &[10_001]);
        assert!(p.all.len() > 5000);
        let all: Vec<i64> = s.clips().flat_map(|(_, c)| [c.start, c.end()]).collect();
        let time = |own: &[i64]| {
            let mut each: Vec<f64> = (0..50)
                .map(|i| {
                    let from = std::time::Instant::now();
                    std::hint::black_box(p.catch(None, own, i * 3, 2.));
                    from.elapsed().as_secs_f64() * 1000.
                })
                .collect();
            each.sort_by(f64::total_cmp);
            each[25]
        };
        let (one, many) = (time(&[40, 75]), time(&all));
        eprintln!("a move of one clip takes {one:.4} ms, of all 5,000 {many:.2} ms");
        assert!(one < 4.);
        // The whole film in the hand is only held to it in the program as it ships.
        assert!(many < if cfg!(debug_assertions) { 40. } else { 4. });
    }
}
