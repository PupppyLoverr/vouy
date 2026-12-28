//! Pictures for models: single frames, sheets with words under each picture, and a numbered grid to point at places.

use vv_frame::Frame;
use vv_render::text::{line_width, write_line};

const WHITE: [f32; 4] = [1.0; 4];
const GREY: [f32; 4] = [0.72, 0.74, 0.78, 1.0];
const GROUND: [f32; 4] = [0.06, 0.06, 0.07, 1.0];
/// Smaller letters are hard to read for a model.
const SMALLEST: f32 = 11.0;
/// Models make larger pictures smaller before they look at them, and small letters are lost then.
const LONGEST: usize = 1536;
const MOST: usize = 1_250_000;
const GAP: usize = 6;

/// Cuts a line in the middle until it fits, since the ends of a file name often say most.
fn cut(text: &str, size: f32, weight: f32, room: f32) -> String {
    if line_width(text, size, weight) <= room {
        return text.into();
    }
    let all: Vec<char> = text.chars().collect();
    let made = |keep: usize| {
        let head = keep.div_ceil(2);
        all[..head].iter().chain(&['\u{2026}']).chain(&all[all.len() - (keep - head)..]).collect::<String>()
    };
    let (mut fits, mut over) = (0, all.len());
    while over - fits > 1 {
        let mid = (fits + over) / 2;
        if line_width(&made(mid), size, weight) <= room { fits = mid } else { over = mid }
    }
    if fits == 0 { String::new() } else { made(fits) }
}

fn plate(f: &mut Frame, x: usize, y: usize, w: usize, h: usize, dark: f32) {
    let (fw, fh) = f.size();
    for row in f.pixels_mut().chunks_mut(fw).take((y + h).min(fh)).skip(y) {
        for p in &mut row[x.min(fw)..(x + w).min(fw)] {
            let k = 1.0 - dark;
            *p = [p[0] * k, p[1] * k, p[2] * k, 1.0];
        }
    }
}

/// Writes words on a dark plate in the lower left corner. `size` counts steps of about ten pixels. Words that are too wide
/// get smaller, and are cut short when even that is not enough.
pub fn label(f: &mut Frame, text: &str, size: usize) {
    let (w, h) = f.size();
    let room = w as f32 - 8.0;
    if text.is_empty() || room < SMALLEST {
        return;
    }
    let want = (size as f32 * 10.0).min(h as f32 * 0.4).max(SMALLEST);
    let wide = line_width(text, want, 600.0);
    let letters = if wide > room { (want * room / wide * 0.98).max(SMALLEST) } else { want };
    let text = cut(text, letters, 600.0, room);
    let (pw, ph) = ((line_width(&text, letters, 600.0) + 8.0).ceil() as usize, ((letters * 1.45).ceil() as usize).min(h));
    plate(f, 0, h - ph, pw, ph, 0.75);
    write_line(f, &text, [4.0, h as f32 - ph as f32 / 2.0], letters, 600.0, WHITE);
}

/// Puts pictures of one size into a grid.
pub fn sheet(frames: &[Frame], columns: usize) -> Frame {
    let (w, h) = frames.first().map_or((16, 16), |f| f.size());
    let gap = 4;
    let columns = columns.clamp(1, frames.len().max(1));
    let rows = frames.len().div_ceil(columns).max(1);
    let mut out = Frame::filled(columns * (w + gap) - gap, rows * (h + gap) - gap, [0.08, 0.08, 0.08, 1.0]);
    for (i, f) in frames.iter().enumerate() {
        paste(&mut out, f, (i % columns * (w + gap), i / columns * (h + gap)), (w, h));
    }
    out
}

fn paste(out: &mut Frame, f: &Frame, at: (usize, usize), room: (usize, usize)) {
    let width = out.width();
    let n = room.0.min(f.width());
    for y in 0..room.1.min(f.height()) {
        out.pixels_mut()[(at.1 + y) * width + at.0..][..n].copy_from_slice(&f.row(y)[..n]);
    }
}

/// A picture with what is written under it.
pub struct Tile {
    pub frame: Frame,
    /// Its number and time.
    pub head: String,
    /// Its clip or file.
    pub name: String,
}

/// How a sheet is divided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub columns: usize,
    /// The largest size of one picture.
    pub cell: (usize, usize),
    /// Room for the words under a picture.
    words: usize,
    letters: f32,
    /// The longest side of the sheet.
    side: usize,
}

/// The longest side of a sheet, as an agent asked for it.
pub fn longest(size: Option<i64>) -> usize {
    size.map_or(LONGEST, |s| s.clamp(320, LONGEST as i64) as usize)
}

/// The largest pictures of this shape that a sheet of `n` has room for, when its longest side is at most `side`.
pub fn plan(n: usize, width: usize, height: usize, side: usize) -> Plan {
    let shape = width.max(1) as f64 / height.max(1) as f64;
    let n = n.max(1);
    let mut best: Option<Plan> = None;
    for columns in 1..=n {
        let rows = n.div_ceil(columns);
        let most = ((side + GAP) / columns).saturating_sub(GAP).min(if shape >= 1.0 { 960 } else { (960.0 * shape) as usize });
        // The first width that keeps the whole sheet small enough.
        let fit = (24..=most).rev().map(|w| {
            let letters = (w as f32 / 21.0).clamp(12.0, 17.0);
            let words = (letters * if w < 270 { 2.7 } else { 1.6 }).ceil() as usize;
            Plan { columns, cell: (w, ((w as f64 / shape).round() as usize).max(1)), words, letters, side }
        });
        let small = |p: &Plan| {
            let (w, h) = (columns * (p.cell.0 + GAP) - GAP, rows * (p.cell.1 + p.words + GAP) - GAP);
            h <= side && w * h <= MOST
        };
        if let Some(p) = fit.into_iter().find(small)
            && best.is_none_or(|b| p.cell.0 > b.cell.0)
        {
            best = Some(p);
        }
    }
    best.unwrap_or(Plan { columns: (n as f64).sqrt().ceil() as usize, cell: (24, ((24.0 / shape) as usize).max(1)), words: 33, letters: 12.0, side })
}

/// A sheet with the number, the time and the name under each picture, where they hide nothing.
pub fn tiles(list: &[Tile], p: &Plan) -> Frame {
    let columns = p.columns.clamp(1, list.len().max(1));
    let sizes: Vec<(usize, usize)> = list.iter().map(|t| Frame::fit_size(t.frame.width(), t.frame.height(), p.cell)).collect();
    // Room that no picture needs is not shown. A narrow picture keeps some for its words.
    let w = sizes.iter().map(|s| s.0).max().unwrap_or(16).max(p.cell.0.min(200));
    let tall: Vec<usize> = sizes.chunks(columns).map(|row| row.iter().map(|s| s.1).max().unwrap_or(1)).collect();
    let mut next = 0;
    let tops: Vec<usize> = tall
        .iter()
        .map(|h| {
            next += h + p.words + GAP;
            next - h - p.words - GAP
        })
        .collect();
    let end = tops.last().zip(tall.last()).map_or(16, |(top, h)| top + h + p.words);
    let mut out = Frame::filled(columns * (w + GAP) - GAP, end, GROUND);
    let pad = 3.0;
    for (i, (t, (fw, fh))) in list.iter().zip(sizes).enumerate() {
        let (x, y, h) = (i % columns * (w + GAP), tops[i / columns], tall[i / columns]);
        let small = (t.frame.size() != (fw, fh)).then(|| t.frame.resized(fw, fh));
        // Pictures of another shape stand on their words.
        paste(&mut out, small.as_ref().unwrap_or(&t.frame), (x, y + h - fh), (fw, fh));
        let room = w as f32 - pad * 2.0;
        let head = cut(&t.head, p.letters, 700.0, room);
        let left = x as f32 + pad;
        let line = (y + h) as f32 + p.letters * 0.85;
        write_line(&mut out, &head, [left, line], p.letters, 700.0, WHITE);
        let used = line_width(&head, p.letters, 700.0) + p.letters * 0.7;
        let (x, y, room) = if p.words as f32 > p.letters * 2.0 { (left, line + p.letters * 1.2, room) } else { (left + used, line, room - used) };
        write_line(&mut out, &cut(&t.name, p.letters * 0.94, 500.0, room), [x, y], p.letters * 0.94, 500.0, GREY);
    }
    // Many pictures on a small sheet cannot keep their words large enough.
    let k = p.side as f64 / out.width().max(out.height()) as f64;
    if k < 1.0 { out.resized(((out.width() as f64 * k) as usize).max(1), ((out.height() as f64 * k) as usize).max(1)) } else { out }
}

/// Numbered squares over a picture. They are the same for every picture of one shape: ten along the longer side, numbered from
/// left to right and from top to bottom, from 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub columns: usize,
    pub rows: usize,
}

impl Grid {
    pub fn of(width: f64, height: f64) -> Grid {
        let short = |a: f64, b: f64| ((10.0 * a / b.max(1e-9)).round() as usize).clamp(2, 10);
        if width >= height { Grid { columns: 10, rows: short(height, width) } } else { Grid { columns: short(width, height), rows: 10 } }
    }

    pub fn count(&self) -> usize {
        self.columns * self.rows
    }

    /// The part of the picture that some squares cover together: left, top, right and bottom from 0 to 1.
    pub fn area(&self, cells: &[usize]) -> Option<[f64; 4]> {
        let mut a = [1.0f64, 1.0, 0.0, 0.0];
        for c in cells {
            if !(1..=self.count()).contains(c) {
                return None;
            }
            let (x, y) = (((c - 1) % self.columns) as f64, ((c - 1) / self.columns) as f64);
            let (w, h) = (self.columns as f64, self.rows as f64);
            a = [a[0].min(x / w), a[1].min(y / h), a[2].max((x + 1.0) / w), a[3].max((y + 1.0) / h)];
        }
        (!cells.is_empty()).then_some(a)
    }

    pub fn draw(&self, f: &mut Frame) {
        let (w, h) = f.size();
        let (cw, ch) = (w as f32 / self.columns as f32, h as f32 / self.rows as f32);
        // A light line with a dark one beside it shows on snow and at night.
        let mut line = |x: usize, y: usize, to: f32| {
            let p = &mut f.pixels_mut()[y * w + x];
            for v in &mut p[..3] {
                *v = *v * 0.45 + to * 0.55;
            }
        };
        for i in 1..self.columns {
            let x = (i as f32 * cw).round() as usize;
            for y in 0..h {
                line(x.min(w - 1), y, 1.0);
                line((x + 1).min(w - 1), y, 0.0);
            }
        }
        for i in 1..self.rows {
            let y = (i as f32 * ch).round() as usize;
            for x in 0..w {
                line(x, y.min(h - 1), 1.0);
                line(x, (y + 1).min(h - 1), 0.0);
            }
        }
        let size = (cw.min(ch) * 0.22).clamp(SMALLEST, 18.0);
        for n in 0..self.count() {
            let (x, y) = ((n % self.columns) as f32 * cw, (n / self.columns) as f32 * ch);
            let text = (n + 1).to_string();
            let (x, y) = (x.round() as usize + 2, y.round() as usize + 2);
            let (pw, ph) = ((line_width(&text, size, 600.0) + 4.0).ceil() as usize, (size * 1.15).ceil() as usize);
            plate(f, x, y, pw, ph, 0.6);
            write_line(f, &text, [x as f32 + 2.0, y as f32 + ph as f32 / 2.0], size, 600.0, WHITE);
        }
    }
}

/// Frames a part of a picture: left, top, right and bottom from 0 to 1.
pub fn outline(f: &mut Frame, area: [f64; 4]) {
    let (w, h) = f.size();
    let at = |v: f64, n: usize| ((v * n as f64).round().max(0.0) as usize).min(n);
    let [l, t, r, b] = [at(area[0], w), at(area[1], h), at(area[2], w), at(area[3], h)];
    let wide = (w.max(h) / 300).clamp(2, 5);
    for y in t..b {
        for x in l..r {
            let edge = (x - l).min(r - 1 - x).min(y - t).min(b - 1 - y);
            if edge <= wide {
                f.pixels_mut()[y * w + x] = if edge == wide { [0.0, 0.0, 0.0, 1.0] } else { [1.0, 0.8, 0.1, 1.0] };
            }
        }
    }
}

/// A part of a picture, no larger than it is.
pub fn part(f: &Frame, area: [f64; 4]) -> Frame {
    let (w, h) = f.size();
    let x = (area[0] * w as f64).round() as usize;
    let y = (area[1] * h as f64).round() as usize;
    let (pw, ph) = ((((area[2] - area[0]) * w as f64).round() as usize).max(1), (((area[3] - area[1]) * h as f64).round() as usize).max(1));
    Frame::from_fn(pw, ph, |i, j| f.clamped((x + i) as i64, (y + j) as i64))
}

pub fn jpeg(f: &Frame) -> Result<vv_mcp::Content, String> {
    vv_media::encode_image(f, "jpg", 82).map(|d| vv_mcp::Content::Image(d, "image/jpeg".into())).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bright(f: &Frame, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> usize {
        y.flat_map(|y| x.clone().map(move |x| (x, y))).filter(|(x, y)| f.at(*x, *y)[0] > 0.9).count()
    }

    #[test]
    fn sheets_have_room_for_every_picture() {
        let f = vec![Frame::filled(20, 10, [1.0; 4]); 5];
        let s = sheet(&f, 3);
        assert_eq!(s.size(), (3 * 24 - 4, 2 * 14 - 4));
        assert_eq!(s.at(24, 14), [1.0; 4]);
        assert_ne!(s.at(48, 14), [1.0; 4]);
    }

    #[test]
    fn labels_stay_inside() {
        let mut f = Frame::filled(100, 40, [0.5, 0.5, 0.5, 1.0]);
        label(&mut f, "12:05.5s", 2);
        label(&mut f, "0", 40);
        assert_eq!(f.at(99, 0), [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(f.at(5, 31)[3], 1.0);
    }

    #[test]
    fn every_word_is_written_whatever_the_size() {
        for (w, h) in [(640, 360), (120, 68), (60, 34), (48, 60)] {
            for text in ["BEFORE", "NOW", "Harbour at night, take 12.mp4", "ميناء", "夜の港"] {
                let mut f = Frame::filled(w, h, [0.3, 0.3, 0.3, 1.0]);
                label(&mut f, text, 2);
                assert!(bright(&f, 0..w, h / 2..h) > 5, "{text} on {w} by {h}");
            }
        }
    }

    #[test]
    fn long_names_keep_their_ends() {
        assert_eq!(cut("A001.mov", 14.0, 500.0, 500.0), "A001.mov");
        let c = cut("A001_C014_0312_a_very_long_name_from_a_camera.mov", 14.0, 500.0, 120.0);
        assert!(c.starts_with("A001") && c.ends_with(".mov") && c.contains('\u{2026}'), "{c}");
        assert!(line_width(&c, 14.0, 500.0) <= 120.0);
        assert_eq!(cut("abc", 14.0, 500.0, 2.0), "");
    }

    #[test]
    fn a_sheet_is_no_larger_than_models_look_at() {
        for n in 1..=48 {
            for (w, h) in [(1920, 1080), (1080, 1920), (1000, 1000), (2350, 1000)] {
                let p = plan(n, w, h, LONGEST);
                let list: Vec<Tile> = (0..n).map(|i| Tile { frame: Frame::new(p.cell.0, p.cell.1), head: format!("{}", i + 1), name: String::new() }).collect();
                let s = tiles(&list, &p);
                assert!(s.width().max(s.height()) <= LONGEST && s.width() * s.height() <= MOST, "{n} of {w}x{h}: {:?}", s.size());
                assert!(p.cell.0 >= 90 && p.columns * n.div_ceil(p.columns) >= n, "{n} of {w}x{h}: {p:?}");
            }
        }
        assert_eq!(plan(12, 1920, 1080, LONGEST).columns, 3);
        let p = plan(48, 1080, 1920, 320);
        let list: Vec<Tile> = (0..48).map(|_| Tile { frame: Frame::new(9, 16), head: "1".into(), name: String::new() }).collect();
        let s = tiles(&list, &p);
        assert!(s.width().max(s.height()) <= 320, "{:?}", s.size());
    }

    #[test]
    fn pictures_of_other_shapes_stand_on_their_words() {
        let p = plan(2, 1920, 1080, LONGEST);
        let tile = |w, h, v| Tile { frame: Frame::filled(w, h, [v, 0.5, 0.5, 1.0]), head: "1".into(), name: "a".into() };
        let one = Plan { columns: 1, ..p };
        let s = tiles(&[tile(400, 220, 0.5), tile(300, 100, 0.6)], &one);
        assert_eq!(s.size(), (400, 220 + 100 + 2 * p.words + GAP), "no empty room");
        let below = 220 + p.words + GAP;
        assert_eq!((s.at(5, below)[0], s.at(5, below + 99)[0]), (0.6, 0.6));
        assert_eq!(s.at(350, below + 50), GROUND);
        // Next to each other, both end where their words begin.
        let s = tiles(&[tile(400, 220, 0.5), tile(300, 100, 0.6)], &Plan { columns: 2, ..p });
        assert_eq!((s.at(410, 119)[0], s.at(410, 120)[0], s.at(410, 219)[0]), (GROUND[0], 0.6, 0.6));
    }

    #[test]
    fn squares_are_places() {
        let g = Grid::of(1920.0, 1080.0);
        assert_eq!((g.columns, g.rows), (10, 6));
        assert_eq!(Grid::of(1080.0, 1920.0), Grid { columns: 6, rows: 10 });
        assert_eq!(g.area(&[1]), Some([0.0, 0.0, 0.1, 1.0 / 6.0]));
        assert_eq!(g.area(&[60, 49]).map(|a| a.map(|v| (v * 60.0).round())), Some([48.0, 40.0, 60.0, 60.0]));
        assert!(g.area(&[0]).is_none() && g.area(&[61]).is_none() && g.area(&[]).is_none());
        let mut f = Frame::filled(960, 540, [0.4, 0.4, 0.4, 1.0]);
        g.draw(&mut f);
        // The number stands in its own square and leaves the middle of it free.
        assert!(bright(&f, 98..130, 92..110) > 8);
        assert_eq!(bright(&f, 120..185, 120..175), 0);
    }
}
