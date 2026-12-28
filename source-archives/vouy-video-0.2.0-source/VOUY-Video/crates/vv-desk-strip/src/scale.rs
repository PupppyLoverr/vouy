//! The sums of the strip: where a frame lies, which pictures stand side by side, and what a drag of the view box does.

use vv_core::Id;

use crate::cells::Cell;
use crate::stretch::Stretch;

/// The space between two chapters.
const BETWEEN: f32 = 6.;
/// A picture is never narrower than this. Scenes that would be share one.
const LEAST_TILE: f32 = 24.;
/// Ticks that would be closer than this are left out.
const LEAST_TICK: f32 = 4.;
/// The view box is drawn at least this wide, so that it can be seen and caught in a long film.
const LEAST_BOX: f32 = 12.;

/// The film from its first to its last frame on `width` pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scale {
    pub left: f32,
    pub width: f32,
    pub frames: i64,
}

impl Scale {
    pub fn x(&self, frame: f64) -> f32 {
        let part = frame.clamp(0., self.frames as f64) / self.frames.max(1) as f64;
        (self.left as f64 + part * self.width as f64) as f32
    }

    /// The frame at a place, with its fraction.
    pub fn frame(&self, x: f32) -> f64 {
        ((x - self.left) as f64 / self.width.max(1.) as f64).clamp(0., 1.) * self.frames as f64
    }

    /// How many frames a way of `dx` pixels is.
    pub fn by(&self, dx: f32) -> f64 {
        dx as f64 / self.width.max(1.) as f64 * self.frames as f64
    }

    /// The last frame that can be shown for a place.
    pub fn whole_frame(&self, x: f32) -> i64 {
        (self.frame(x) as i64).min(self.frames - 1).max(0)
    }

    /// The left and right edge of the view box.
    pub fn view_box(&self, at: &Stretch) -> (f32, f32) {
        let (a, b) = (self.x(at.from), self.x(at.to));
        let short = (LEAST_BOX.min(self.width) - (b - a)).max(0.);
        let a = (a - short / 2.).clamp(self.left, (self.left + self.width - LEAST_BOX).max(self.left));
        (a, a.max(b + short / 2.).max(a + LEAST_BOX.min(self.width)).min(self.left + self.width))
    }
}

/// A small picture of the film.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub x: f32,
    pub w: f32,
    pub from: i64,
    pub to: i64,
}

/// The pictures side by side. A scene has one, or several when it is much longer than a picture is wide. Between two
/// chapters there is a space.
pub fn tiles(cells: &[Cell], scale: &Scale, picture: f32) -> Vec<Tile> {
    let mut out: Vec<Tile> = vec![];
    let picture = picture.max(LEAST_TILE);
    let mut i = 0;
    while i < cells.len() {
        let run = cells[i..].iter().take_while(|c| c.chapter == cells[i].chapter).count();
        let chapter = &cells[i..i + run];
        // The space is taken from both sides, so everything else stays to scale.
        let (first, last) = (i == 0, i + run == cells.len());
        let left = scale.x(chapter[0].start as f64) + if first { 0. } else { BETWEEN / 2. };
        let right = scale.x(chapter[run - 1].end as f64) - if last { 0. } else { BETWEEN / 2. };
        let mut add = |from: i64, to: i64| {
            let (a, b) = (scale.x(from as f64).max(left), scale.x(to as f64).min(right));
            if b > a {
                out.push(Tile { x: a, w: b - a, from, to });
            }
        };
        let mut waiting: Option<i64> = None;
        for c in chapter {
            let from = waiting.unwrap_or(c.start);
            let wide = scale.x(c.end as f64) - scale.x(from as f64);
            if wide < LEAST_TILE {
                waiting = Some(from);
                continue;
            }
            waiting = None;
            let n = (wide / picture).round().max(1.) as i64;
            (0..n).for_each(|k| add(from + (c.end - from) * k / n, from + (c.end - from) * (k + 1) / n));
        }
        if let Some(from) = waiting {
            add(from, chapter[run - 1].end);
        }
        i += run;
    }
    out
}

/// Where the borders of scenes are drawn. In a film with very short scenes some are left out.
pub fn ticks(cells: &[Cell], scale: &Scale) -> Vec<f32> {
    let mut out: Vec<f32> = vec![];
    for w in cells.windows(2).filter(|w| w[0].chapter == w[1].chapter) {
        let x = scale.x(w[1].start as f64);
        if out.last().is_none_or(|last| x - last >= LEAST_TICK) {
            out.push(x);
        }
    }
    out
}

/// The chapters with their first and last frame, for the names above.
pub fn chapters(cells: &[Cell]) -> Vec<(Id, i64, i64)> {
    let mut out: Vec<(Id, i64, i64)> = vec![];
    for c in cells {
        match (c.chapter, out.last_mut()) {
            (Some(id), Some(last)) if last.0 == id => last.2 = c.end,
            (Some(id), _) => out.push((id, c.start, c.end)),
            _ => {}
        }
    }
    out
}

/// The part of the view box that is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Body,
    Left,
    Right,
}

/// What is under the pointer. `None` is beside the box.
pub fn grip((left, right): (f32, f32), x: f32) -> Option<Grip> {
    let inside = 5_f32.min((right - left) / 4.);
    match x {
        x if x < left - 6. || x > right + 6. => None,
        x if x < left + inside => Some(Grip::Left),
        x if x > right - inside => Some(Grip::Right),
        _ => Some(Grip::Body),
    }
}

/// The stretch after a drag by so many frames that began at `at`. The box stays in the film, and no narrower or wider
/// than what can be shown at once.
pub fn dragged(grip: Grip, at: &Stretch, by: f64, frames: i64) -> (f64, f64) {
    let end = frames as f64;
    let (a, b) = (at.from.clamp(0., end), at.to.clamp(0., end));
    let least = at.least.min(end);
    match grip {
        Grip::Body => {
            // A stretch that goes on after the film keeps its length.
            let long = at.length();
            let from = (at.from + by).min(end - long).max(0.);
            (from, from + long)
        }
        Grip::Left => {
            let to = b.max(least);
            ((a + by).clamp((to - at.most).max(0.), (to - least).max(0.)), to)
        }
        Grip::Right => {
            let from = a.min(end - least);
            (from, (b + by).clamp((from + least).min(end), (from + at.most).min(end).max((from + least).min(end))))
        }
    }
}

/// The stretch made longer or shorter around a frame, which stays where it is.
pub fn zoomed(at: &Stretch, factor: f64, around: f64, frames: i64) -> (f64, f64) {
    let long = (at.length() / factor.max(1e-6)).clamp(at.least, at.most.max(at.least));
    let part = ((around - at.from) / at.length().max(1e-6)).clamp(0., 1.);
    let from = (around - part * long).min(frames as f64 - long).max(0.);
    (from, from + long)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::{cells, tests::film};

    const WIDE: f32 = 1640.;

    fn scale(frames: i64) -> Scale {
        Scale { left: 20., width: WIDE, frames }
    }

    fn view(from: f64, to: f64) -> Stretch {
        Stretch { from, to, least: 10., most: 40_000. }
    }

    #[test]
    fn a_place_and_its_frame_agree() {
        let s = scale(34_704);
        assert_eq!((s.x(0.), s.x(34_704.), s.x(-5.), s.x(1e9)), (20., 1660., 20., 1660.));
        assert!((s.frame(s.x(12_345.)) - 12_345.).abs() < 2.);
        assert_eq!((s.whole_frame(0.), s.whole_frame(5_000.)), (0, 34_703));
        assert_eq!(scale(0).whole_frame(300.), 0);
    }

    #[test]
    fn a_drag_of_the_box_scrolls_and_keeps_its_length() {
        let s = scale(34_704);
        let at = view(10_000., 11_000.);
        let (from, to) = dragged(Grip::Body, &at, s.by(100.), 34_704);
        assert!((from - 10_000. - 34_704. * 100. / 1640.).abs() < 1e-6);
        assert!((to - from - 1_000.).abs() < 1e-6);
        assert_eq!(dragged(Grip::Body, &at, -1e9, 34_704), (0., 1_000.));
        assert_eq!(dragged(Grip::Body, &at, 1e9, 34_704), (33_704., 34_704.));
        // More than the film is on the screen.
        assert_eq!(dragged(Grip::Body, &view(0., 50_000.), 700., 34_704), (0., 50_000.));
    }

    #[test]
    fn the_edges_of_the_box_zoom() {
        let at = view(10_000., 11_000.);
        assert_eq!(dragged(Grip::Left, &at, -500., 34_704), (9_500., 11_000.));
        assert_eq!(dragged(Grip::Right, &at, 500., 34_704), (10_000., 11_500.));
        // Not narrower than one screen can show, and the other edge stays.
        assert_eq!(dragged(Grip::Left, &at, 5_000., 34_704), (10_990., 11_000.));
        assert_eq!(dragged(Grip::Right, &at, -5_000., 34_704), (10_000., 10_010.));
        // Not out of the film.
        assert_eq!(dragged(Grip::Left, &at, -1e9, 34_704), (0., 11_000.));
        assert_eq!(dragged(Grip::Right, &at, 1e9, 34_704), (10_000., 34_704.));
        // The box goes on after the film: its edge is caught where it is drawn.
        assert_eq!(dragged(Grip::Right, &view(30_000., 40_000.), -704., 34_704), (30_000., 34_000.));
        // A film shorter than the least stretch.
        assert_eq!(dragged(Grip::Right, &view(0., 10.), 3., 4), (0., 4.));
    }

    #[test]
    fn a_zoom_keeps_the_frame_under_the_pointer() {
        let (from, to) = zoomed(&view(10_000., 11_000.), 2., 10_250., 34_704);
        assert_eq!((from, to), (10_125., 10_625.));
        assert_eq!(zoomed(&view(0., 34_704.), 1e-9, 0., 34_704), (0., 40_000.));
    }

    #[test]
    fn the_pointer_finds_the_edges_first() {
        let b = (100., 200.);
        assert_eq!([90., 96., 103., 150., 197., 205., 210.].map(|x| grip(b, x)), [
            None,
            Some(Grip::Left),
            Some(Grip::Left),
            Some(Grip::Body),
            Some(Grip::Right),
            Some(Grip::Right),
            None
        ]);
        // Even the smallest box can be moved.
        assert_eq!(grip((100., 112.), 106.), Some(Grip::Body));
    }

    #[test]
    fn the_box_is_seen_in_a_film_of_three_hours() {
        let s = scale(3 * 3600 * 24);
        let (a, b) = s.view_box(&view(0., 240.));
        assert_eq!((a, b), (20., 32.));
        let (a, b) = s.view_box(&view(259_100., 259_200.));
        assert_eq!((a, b), (1648., 1660.));
        let (a, b) = s.view_box(&view(100_000., 200_000.));
        assert!((a - s.x(100_000.)).abs() < 0.01 && (b - s.x(200_000.)).abs() < 0.01);
    }

    /// Tiles never overlap, are never empty and leave no holes other than those between chapters.
    fn sound(all: &[Tile], s: &Scale) {
        assert!(!all.is_empty());
        assert!(all.iter().all(|t| t.w > 0. && t.to > t.from));
        assert!((all[0].x - s.left).abs() < 0.01);
        assert!((all.last().unwrap().x + all.last().unwrap().w - s.left - s.width).abs() < 0.01);
        assert!(all.windows(2).all(|w| (-0.01..=BETWEEN + 0.01).contains(&(w[1].x - w[0].x - w[0].w))));
        assert!(all.windows(2).all(|w| w[0].to <= w[1].from));
    }

    #[test]
    fn pictures_fit_a_film_of_any_length() {
        // Twenty seconds in one scene, three hours in one, three hours in 200, and 200 scenes in 20 chapters.
        let hours = 3 * 3600 * 24;
        let films = [
            film(&[(None, 0, 480)]),
            film(&[(None, 0, hours)]),
            film(&(0..200).map(|i| (None, i * hours / 200, hours / 200)).collect::<Vec<_>>()),
            film(&(0..200).map(|i| (Some(1 + i as u64 / 10), i * hours / 200, hours / 200)).collect::<Vec<_>>()),
        ];
        for f in &films {
            let c = cells(f);
            let s = scale(crate::cells::film_end(f));
            let all = tiles(&c, &s, 72.);
            sound(&all, &s);
            assert!(all.len() <= (WIDE / LEAST_TILE) as usize + 20, "{} pictures", all.len());
        }
        // One scene: as many pictures as fit.
        assert_eq!(tiles(&cells(&films[0]), &scale(480), 72.).len(), 23);
    }

    #[test]
    fn a_scene_has_a_picture_of_its_own() {
        let f = film(&[(Some(1), 0, 1_000), (Some(1), 1_000, 1_100), (Some(2), 2_100, 900)]);
        let s = scale(3_000);
        let all = tiles(&cells(&f), &Scale { width: 200., ..s }, 72.);
        assert_eq!(all.iter().map(|t| (t.from, t.to)).collect::<Vec<_>>(), [(0, 1_000), (1_000, 2_100), (2_100, 3_000)]);
        assert_eq!(ticks(&cells(&f), &Scale { width: 200., ..s }).len(), 1);
        assert_eq!(chapters(&cells(&f)), [(1, 0, 2_100), (2, 2_100, 3_000)]);
    }

    #[test]
    fn ticks_of_very_short_scenes_do_not_become_a_wall() {
        let f = film(&(0..2_000).map(|i| (None, i * 10, 10)).collect::<Vec<_>>());
        assert!(ticks(&cells(&f), &scale(20_000)).len() <= 410);
    }
}
