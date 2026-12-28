//! Speed that changes inside a clip. A curve is a list of points: how far through the clip, how fast there, and how the
//! speed gets to the next point.

use vv_core::{Clip, Ease, Param, Rate};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// 0 is the start of the clip, 1 its end.
    pub at: f64,
    /// 1 is normal speed.
    pub rate: f64,
    pub ease: Ease,
}

pub const SLOWEST: f64 = 0.1;
pub const FASTEST: f64 = 10.;

const fn p(at: f64, rate: f64) -> Point {
    Point { at, rate, ease: Ease::EaseInOut }
}

/// Name, what it is for, and the points.
pub const PRESETS: &[(&str, &str, &[Point])] = &[
    ("Montage", "Fast and slow in turn", &[p(0., 3.), p(0.2, 0.5), p(0.42, 3.4), p(0.62, 0.5), p(0.82, 3.4), p(1., 0.6)]),
    ("Hero", "Rushes in, holds the moment, rushes out", &[p(0., 4.), p(0.28, 0.4), p(0.72, 0.4), p(1., 4.)]),
    ("Bullet", "Normal, then almost still, then normal", &[p(0., 1.), p(0.36, 1.), p(0.46, 0.15), p(0.62, 0.15), p(0.72, 1.), p(1., 1.)]),
    ("Jump in", "Starts fast and lands in normal speed", &[p(0., 6.), p(0.45, 1.), p(1., 1.)]),
    ("Jump out", "Normal speed, then away", &[p(0., 1.), p(0.55, 1.), p(1., 6.)]),
    ("Slow in", "From slow to normal", &[p(0., 0.35), p(0.55, 0.45), p(1., 1.)]),
    ("Slow out", "From normal to slow", &[p(0., 1.), p(0.45, 0.45), p(1., 0.35)]),
];

/// The points as keyframes over `length` frames.
fn keys(points: &[Point], length: f64) -> Param {
    let mut q = Param::from(1.0);
    for p in points {
        q.set_key((p.at * length).round() as i64, p.rate.into(), Some(p.ease));
    }
    q
}

/// The mean speed over the clip.
pub fn mean(points: &[Point]) -> f64 {
    const N: i64 = 1000;
    let q = keys(points, N as f64);
    (0..N).map(|i| q.at(i as f64 + 0.5, 30.).num().clamp(SLOWEST, FASTEST)).sum::<f64>() / N as f64
}

/// The keyframes that play `seconds` of the source with these speeds. How long that takes follows from the speeds.
pub fn param(points: &[Point], seconds: f64, rate: Rate) -> Param {
    let length = (seconds * rate.fps() / mean(points)).max(1.);
    keys(points, length)
}

/// The points of a clip. Without a ramp, a flat line at its speed.
pub fn points_of(c: &Clip) -> Vec<Point> {
    let flat = || {
        let rate = c.speed.rate.clamp(SLOWEST, FASTEST);
        vec![Point { at: 0., rate, ease: Ease::EaseInOut }, Point { at: 1., rate, ease: Ease::EaseInOut }]
    };
    let Some(r) = c.speed.ramp.as_ref().filter(|r| !r.keys.is_empty()) else { return flat() };
    let length = c.duration.max(1) as f64;
    let mut out: Vec<Point> =
        r.keys.iter().map(|k| Point { at: (k.t as f64 / length).clamp(0., 1.), rate: k.v.num().clamp(SLOWEST, FASTEST), ease: k.ease }).collect();
    // Rounding to frames moves the last point by less than a frame or two. It belongs to the end.
    let near = 2.5 / length;
    if let Some(l) = out.last_mut().filter(|l| 1. - l.at < near) {
        l.at = 1.;
    }
    if let Some(f) = out.first_mut().filter(|f| f.at < near) {
        f.at = 0.;
    }
    out
}

/// Height of a speed in the editor, 0 at the bottom. Every doubling takes the same room.
pub fn height(rate: f64) -> f64 {
    ((rate.clamp(SLOWEST, FASTEST) / SLOWEST).ln() / (FASTEST / SLOWEST).ln()).clamp(0., 1.)
}

pub fn rate_at(height: f64) -> f64 {
    SLOWEST * (FASTEST / SLOWEST).powf(height.clamp(0., 1.))
}

/// Moves a point. It stays between its neighbours, and the ends stay at the ends.
pub fn move_to(points: &mut [Point], i: usize, at: f64, rate: f64) {
    let last = points.len() - 1;
    let low = if i == 0 { 0. } else { points[i - 1].at + 0.01 };
    let high = if i == last { 1. } else { points[i + 1].at - 0.01 };
    points[i].at = match i {
        0 => 0.,
        i if i == last => 1.,
        _ => at.clamp(low, high.max(low)),
    };
    // Close to normal speed it catches.
    points[i].rate = if (height(rate) - height(1.)).abs() < 0.012 { 1. } else { rate.clamp(SLOWEST, FASTEST) };
}

/// Puts a point on the line at `at` and says where it stands in the list.
pub fn insert(points: &mut Vec<Point>, at: f64) -> usize {
    let rate = keys(points, 10_000.).at(at * 10_000., 30.).num().clamp(SLOWEST, FASTEST);
    let i = points.iter().position(|p| p.at > at).unwrap_or(points.len());
    let ease = if i > 0 { points[i - 1].ease } else { Ease::EaseInOut };
    points.insert(i, Point { at, rate, ease });
    i
}

/// The speed at a place, for drawing.
pub fn sampled(points: &[Point], n: usize) -> Vec<f64> {
    let q = keys(points, 10_000.);
    (0..=n).map(|i| q.at(i as f64 / n as f64 * 10_000., 30.).num()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::{Command, Content, Editor, MediaInfo, MediaItem, MediaKind, Project, Speed, TrackKind};

    #[test]
    fn every_preset_plays_exactly_the_same_material() {
        for (name, _, points) in PRESETS {
            assert!(points[0].at == 0. && points.last().unwrap().at == 1., "{name}");
            let mut e = Editor::new(Project::new("Test"));
            let info = MediaInfo { duration: 60., width: 1920, height: 1080, rate: Rate::new(30, 1), has_video: true, ..Default::default() };
            let item = MediaItem {
                id: 0,
                name: "Run".into(),
                path: "/run.mp4".into(),
                kind: MediaKind::Video,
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
            };
            let media = e.apply(Command::AddMedia { item: Box::new(item) }).unwrap().created[0];
            let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
            let mut c = NewClip::new(Content::Media { media }, 0);
            c.duration = Some(300);
            let id = e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0];
            let rate = Rate::new(30, 1);
            let speed = Speed { ramp: Some(param(points, 10., rate)), ..Default::default() };
            e.apply(Command::SetSpeed { id, speed, ripple: true, keep_length: false, linked: true }).unwrap();
            let c = e.project().active().find_clip(id).unwrap().1.clone();
            assert!((c.source_span(rate) - 10.).abs() < 0.25, "{name} uses {} seconds", c.source_span(rate));
            let back = points_of(&c);
            assert_eq!(back.len(), points.len(), "{name}");
            for (a, b) in back.iter().zip(*points) {
                assert!((a.at - b.at).abs() < 0.02 && (a.rate - b.rate).abs() < 1e-9, "{name}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn heights_and_speeds_match() {
        for r in [0.1, 0.25, 1., 3., 10.] {
            assert!((rate_at(height(r)) - r).abs() < 1e-9);
        }
        assert!((height(1.) - 0.5).abs() < 1e-9, "normal speed is in the middle");
    }

    #[test]
    fn points_keep_their_order() {
        let mut v = PRESETS[1].2.to_vec();
        move_to(&mut v, 1, 0.99, 20.);
        assert!(v[1].at < v[2].at && v[1].rate == FASTEST);
        move_to(&mut v, 0, 0.5, 1.02);
        assert_eq!((v[0].at, v[0].rate), (0., 1.));
        let i = insert(&mut v, 0.5);
        assert!(v.windows(2).all(|w| w[0].at < w[1].at));
        assert_eq!(v[i].at, 0.5);
        assert!((mean(&[p(0., 2.), p(1., 2.)]) - 2.).abs() < 1e-9);
    }
}
