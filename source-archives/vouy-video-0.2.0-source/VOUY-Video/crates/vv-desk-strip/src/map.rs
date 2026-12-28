//! The sums of the whole film: chapters as rows, scenes side by side, all to one scale of time.

use std::ops::Range;

use vv_core::Id;

use crate::cells::Cell;

/// The space between two scenes. It is taken from the end of the first.
pub const BETWEEN: f32 = 3.;
/// Most scenes are at least this wide. A chapter that does not fit then goes on in the next row.
const COMFORT: f32 = 88.;
/// How high the pictures are, at least and at most.
const LOW: f32 = 42.;
const HIGH: f32 = 160.;
/// How far from the border of two scenes it can be caught.
const REACH: f32 = 4.;

/// One row of scenes.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub chapter: Option<Id>,
    /// The first row of its chapter. The name stands there.
    pub first: bool,
    pub cells: Range<usize>,
    pub start: i64,
    pub end: i64,
    pub y: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    pub cells: Vec<Cell>,
    pub lines: Vec<Line>,
    /// Pixels for each frame.
    pub scale: f64,
    /// Where the scenes begin.
    pub left: f32,
    pub width: f32,
    /// The height of a picture, and of what is under it.
    pub picture: f32,
    pub foot: f32,
}

/// The room of the map in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub foot: f32,
}

/// What a place on the map is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The picture of a cell. A drag moves the scene.
    Picture(usize),
    /// The name and the sound under a picture: time runs there.
    Foot(usize),
    /// The border after this cell.
    Border(usize),
    /// The name of the chapter of this row.
    Chapter(usize),
    Nothing,
}

fn quarter(mut lengths: Vec<i64>) -> i64 {
    lengths.sort_unstable();
    lengths.get(lengths.len() / 4).copied().unwrap_or(0)
}

/// The scale at which the longest chapter fills the width, or a larger one at which most scenes can be read.
fn scale(cells: &[Cell], width: f32) -> f64 {
    let width = width.max(1.) as f64;
    let mut longest = 0;
    let mut i = 0;
    while i < cells.len() {
        let run = cells[i..].iter().take_while(|c| c.chapter == cells[i].chapter).count();
        longest = longest.max(cells[i + run - 1].end - cells[i].start);
        i += run;
    }
    let longest_scene = cells.iter().map(Cell::length).max().unwrap_or(1).max(1);
    let common = quarter(cells.iter().filter(|c| c.scene.is_some()).map(Cell::length).collect()).max(1);
    (width / longest.max(1) as f64).max(COMFORT as f64 / common as f64).min(width / longest_scene as f64)
}

impl Map {
    pub fn new(cells: Vec<Cell>, room: Room) -> Map {
        let scale = scale(&cells, room.width);
        let mut lines: Vec<Line> = vec![];
        for (i, c) in cells.iter().enumerate() {
            let same = lines.last().is_some_and(|l| l.chapter == c.chapter);
            match lines.last_mut() {
                // Half a pixel is lost to rounding.
                Some(l) if same && (c.end - l.start) as f64 * scale <= room.width as f64 + 0.5 => (l.cells.end, l.end) = (i + 1, c.end),
                _ => lines.push(Line { chapter: c.chapter, first: !same, cells: i..i + 1, start: c.start, end: c.end, y: 0. }),
            }
        }
        let pitch = (room.height - room.top) / lines.len().max(1) as f32;
        let picture = (pitch - room.foot).floor().clamp(LOW, HIGH);
        for (i, l) in lines.iter_mut().enumerate() {
            l.y = room.top + i as f32 * (picture + room.foot);
        }
        Map { cells, lines, scale, left: room.left, width: room.width, picture, foot: room.foot }
    }

    /// The height of all rows with the room above them.
    pub fn height(&self) -> f32 {
        self.lines.last().map_or(0., |l| l.y + self.picture + self.foot)
    }

    pub fn line_of(&self, cell: usize) -> usize {
        self.lines.partition_point(|l| l.cells.end <= cell).min(self.lines.len().saturating_sub(1))
    }

    pub fn cell_at(&self, frame: i64) -> Option<usize> {
        let i = self.cells.partition_point(|c| c.end <= frame);
        self.cells.get(i).filter(|c| c.holds(frame)).map(|_| i)
    }

    /// The cell of a scene.
    pub fn cell_of(&self, scene: Id) -> Option<usize> {
        self.cells.iter().position(|c| c.scene == Some(scene))
    }

    fn x_in(&self, line: usize, frame: f64) -> f32 {
        self.left + ((frame - self.lines[line].start as f64) * self.scale) as f32
    }

    /// The left edge of a cell and its width on screen.
    pub fn span(&self, cell: usize) -> (f32, f32) {
        let c = &self.cells[cell];
        let line = self.line_of(cell);
        let (a, b) = (self.x_in(line, c.start as f64), self.x_in(line, c.end as f64));
        (a, if b - a > 2. * BETWEEN { b - a - BETWEEN } else { ((b - a) * 0.6).max(1.) })
    }

    /// The parts of the rows that a stretch of the film covers: row, left edge and width.
    pub fn parts(&self, from: i64, to: i64) -> Vec<(usize, f32, f32)> {
        let lines = self.lines.iter().enumerate().filter(|(_, l)| l.start < to.max(from + 1) && l.end > from);
        lines
            .map(|(i, l)| {
                let (a, b) = (self.x_in(i, from.max(l.start) as f64), self.x_in(i, to.min(l.end) as f64));
                (i, a, (b - a).max(0.))
            })
            .collect()
    }

    /// The row and the place of a frame.
    pub fn place(&self, frame: i64) -> Option<(usize, f32)> {
        let last = self.cells.last()?;
        let line = self.line_of(self.cell_at(frame.clamp(0, last.end - 1))?);
        Some((line, self.x_in(line, frame.clamp(0, last.end) as f64)))
    }

    /// The row a height belongs to. Above the first is the first, below the last the last.
    pub fn line_at(&self, y: f32) -> usize {
        let top = self.lines.first().map_or(0., |l| l.y);
        (((y - top) / (self.picture + self.foot)).floor().max(0.) as usize).min(self.lines.len().saturating_sub(1))
    }

    /// The frame of a row at a place.
    pub fn frame_in(&self, line: usize, x: f32) -> i64 {
        let l = &self.lines[line];
        (l.start + ((x - self.left) as f64 / self.scale).floor() as i64).clamp(l.start, l.end - 1)
    }

    pub fn hit(&self, x: f32, y: f32) -> Hit {
        if self.lines.is_empty() || y < self.lines[0].y || y >= self.height() {
            return Hit::Nothing;
        }
        let line = self.line_at(y);
        let l = &self.lines[line];
        if x < self.left - REACH - 2. {
            return if l.chapter.is_some() && l.first { Hit::Chapter(line) } else { Hit::Nothing };
        }
        if x > self.x_in(line, l.end as f64) + REACH {
            return Hit::Nothing;
        }
        // The nearest border that can be moved: one end of it is a scene.
        let mut best: Option<(f32, usize)> = None;
        for i in l.cells.clone() {
            let far = (self.x_in(line, self.cells[i].end as f64) - BETWEEN / 2. - x).abs();
            let moves = self.cells[i].scene.is_some() || self.cells.get(i + 1).is_some_and(|c| c.scene.is_some());
            // The end of the film does not move, and a row that goes on has its border in the next one.
            let inside = i + 1 < self.cells.len();
            if moves && inside && far <= REACH && best.is_none_or(|b| far < b.0) {
                best = Some((far, i));
            }
        }
        let cell = self.cell_at(self.frame_in(line, x)).unwrap_or(l.cells.start);
        // In a scene of a few pixels the border leaves the most of it to the scene.
        let narrow = self.span(cell).1 < 6. * REACH;
        match best {
            Some((far, i)) if !narrow || far <= 1.5 => Hit::Border(i),
            _ if y < l.y + self.picture => Hit::Picture(cell),
            _ => Hit::Foot(cell),
        }
    }

    /// Where a scene that is dropped here goes: the border next to it, with the chapter it lands in.
    pub fn target(&self, x: f32, y: f32) -> Option<(i64, Option<Id>)> {
        let line = self.line_at(y);
        let l = self.lines.get(line)?;
        let near = l.cells.clone().flat_map(|i| [self.cells[i].start, self.cells[i].end]);
        let frame = near.min_by(|a, b| (self.x_in(line, *a as f64) - x).abs().total_cmp(&(self.x_in(line, *b as f64) - x).abs()))?;
        Some((frame, l.chapter))
    }

    /// The scene an arrow key goes to: to the side the next one, up and down the one that stands over or under it.
    pub fn step(&self, from: usize, dx: isize, dy: isize) -> Option<usize> {
        let scenes: Vec<usize> = (0..self.cells.len()).filter(|i| self.cells[*i].scene.is_some()).collect();
        let at = scenes.iter().position(|i| *i == from)?;
        if dx != 0 {
            return scenes.get(at.checked_add_signed(dx)?).copied();
        }
        let (x, w) = self.span(from);
        let mut line = self.line_of(from);
        loop {
            line = line.checked_add_signed(dy.signum()).filter(|l| *l < self.lines.len())?;
            let far = |i: &usize| {
                let (a, b) = self.span(*i);
                (a + b / 2. - x - w / 2.).abs()
            };
            let there = self.lines[line].cells.clone().filter(|i| self.cells[*i].scene.is_some());
            if let Some(i) = there.min_by(|a, b| far(a).total_cmp(&far(b))) {
                return Some(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::{cells, tests::film};

    const ROOM: Room = Room { left: 132., top: 20., width: 1112., height: 958., foot: 62. };
    const FPS: i64 = 24;

    /// "Borrowed light" as picture 10 shows it: 7 chapters, 40 scenes.
    fn borrowed() -> Map {
        let lengths: [&[i64]; 7] = [
            &[34, 42, 38, 30, 36],
            &[44, 36, 46, 40, 38, 34],
            &[30, 52, 36, 40, 34, 38],
            &[32, 28, 40, 36, 34, 38, 24],
            &[48, 36, 30, 34, 32],
            &[36, 34, 52, 41, 38, 30],
            &[26, 44, 36, 40, 9],
        ];
        let mut at = 0;
        let mut scenes = vec![];
        for (c, list) in lengths.iter().enumerate() {
            for s in *list {
                scenes.push((Some(1 + c as Id), at, s * FPS));
                at += s * FPS;
            }
        }
        Map::new(cells(&film(&scenes)), ROOM)
    }

    /// Rows do not overlap, are never wider than the room, and every frame of the film is on one place.
    fn sound(m: &Map) {
        assert!(m.lines.windows(2).all(|w| w[1].y >= w[0].y + m.picture + m.foot - 0.01));
        assert!(m.lines.iter().all(|l| (l.end - l.start) as f64 * m.scale <= m.width as f64 + 1.));
        assert_eq!(m.lines.iter().map(|l| l.cells.len()).sum::<usize>(), m.cells.len());
        assert!((LOW..=HIGH).contains(&m.picture));
        let end = m.cells.last().unwrap().end;
        for f in (0..end).step_by((end / 97).max(1) as usize) {
            let (line, x) = m.place(f).unwrap();
            assert!((x - m.left) as f64 <= m.width as f64 + 1. && x >= m.left);
            assert!((m.frame_in(line, x + 0.01) - f).abs() <= (0.1 / m.scale).ceil() as i64);
        }
    }

    #[test]
    fn a_film_of_seven_chapters_is_the_picture_of_the_design() {
        let m = borrowed();
        sound(&m);
        assert_eq!(m.lines.len(), 7);
        assert_eq!(m.picture, 72.);
        assert_eq!((m.lines[0].y, m.lines[1].y), (20., 154.));
        // The longest chapter fills the row, and a scene is as wide as in the picture.
        let (x, w) = m.span(0);
        assert_eq!(x, 132.);
        assert!((w - 156.).abs() < 3., "{w}");
        assert!((m.span(10).0 + m.span(10).1 - 132. - 1112.).abs() < 4.);
    }

    #[test]
    fn films_of_any_length_and_shape_have_their_place() {
        let hours = 3 * 3600 * FPS;
        let many = |n: i64, per: i64| film(&(0..n).map(|i| (Some(1 + (i / per) as Id), i * hours / n, hours / n)).collect::<Vec<_>>());
        for f in [film(&[(None, 0, 20 * FPS)]), film(&[(None, 0, hours)]), many(200, 200), many(200, 5), many(200, 1), many(3, 1)] {
            let m = Map::new(cells(&f), ROOM);
            sound(&m);
            // Scenes can be read, or the film is one scene.
            let least = (0..m.cells.len()).map(|i| m.span(i).1).fold(f32::MAX, f32::min);
            assert!(least > 70., "{least}");
        }
        let empty = Map::new(vec![], ROOM);
        assert_eq!((empty.height(), empty.hit(200., 40.), empty.place(0), empty.target(1., 1.)), (0., Hit::Nothing, None, None));
        // One long scene among short ones still fits its row.
        let mut odd: Vec<(Option<Id>, i64, i64)> = (0..50).map(|i| (None, i * 100, 100)).collect();
        odd.push((None, 5_000, 90_000));
        sound(&Map::new(cells(&film(&odd)), ROOM));
    }

    #[test]
    fn the_pointer_finds_pictures_names_borders_and_chapters() {
        let m = borrowed();
        let (x, w) = m.span(7);
        assert_eq!(m.hit(x + w / 2., m.lines[1].y + 10.), Hit::Picture(7));
        assert_eq!(m.hit(x + w / 2., m.lines[1].y + m.picture + 10.), Hit::Foot(7));
        assert_eq!(m.hit(x + w + 1., m.lines[1].y + 10.), Hit::Border(7));
        assert_eq!(m.hit(x - 2., m.lines[1].y + 10.), Hit::Border(6));
        assert_eq!(m.hit(40., m.lines[1].y + 10.), Hit::Chapter(1));
        assert_eq!(m.hit(1_230., m.lines[0].y + 10.), Hit::Nothing);
        assert_eq!(m.hit(300., 2.), Hit::Nothing);
        // The end of the film does not move.
        let last = m.cells.len() - 1;
        let (x, w) = m.span(last);
        assert_eq!(m.hit(x + w, m.lines[6].y + 10.), Hit::Picture(last));
    }

    #[test]
    fn a_dropped_scene_goes_to_the_nearest_border_of_the_row_it_is_over() {
        let m = borrowed();
        let (x, w) = m.span(7);
        assert_eq!(m.target(x + w * 0.2, m.lines[1].y + 9.), Some((m.cells[7].start, Some(2))));
        assert_eq!(m.target(x + w * 0.8, m.lines[1].y + 9.), Some((m.cells[7].end, Some(2))));
        // The border of two chapters is in both: the row says which one is meant.
        assert_eq!(m.target(2_000., m.lines[0].y + 9.), Some((m.cells[4].end, Some(1))));
        assert_eq!(m.target(0., m.lines[1].y + 9.), Some((m.cells[4].end, Some(2))));
    }

    #[test]
    fn arrow_keys_go_through_scenes_and_chapters() {
        let m = borrowed();
        assert_eq!((m.step(4, 1, 0), m.step(5, -1, 0), m.step(0, -1, 0), m.step(39, 1, 0)), (Some(5), Some(4), None, None));
        assert_eq!((m.step(0, 0, 1), m.step(5, 0, -1), m.step(0, 0, -1)), (Some(5), Some(0), None));
        // Down from the end of a long row goes to the end of a short one.
        assert_eq!(m.step(10, 0, -1), Some(4));
        // A stretch without a scene is passed over.
        let m = Map::new(cells(&film(&[(Some(1), 0, 100), (Some(1), 150, 100)])), ROOM);
        assert_eq!(m.step(0, 1, 0), Some(2));
    }

    #[test]
    fn a_stretch_over_two_chapters_is_two_lines() {
        let m = borrowed();
        let from = m.cells[4].start;
        let parts = m.parts(from, m.cells[6].start);
        assert_eq!(parts.iter().map(|p| p.0).collect::<Vec<_>>(), [0, 1]);
        assert!((parts[0].1 - m.span(4).0).abs() < 0.1);
        assert_eq!(parts[1].1, m.left);
    }
}
