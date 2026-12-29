//! The arithmetic of the Windows screen feed: putting turned screens where they
//! belong, and reading only the part of a picture that changed.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Part {
    fn right(&self) -> usize {
        self.x + self.w
    }

    fn low(&self) -> usize {
        self.y + self.h
    }

    pub fn meets(&self, o: &Part) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.low() && o.y < self.low()
    }

    fn with(&self, o: &Part) -> Part {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Part { x, y, w: self.right().max(o.right()) - x, h: self.low().max(o.low()) - y }
    }
}

/// How far a screen is turned, clockwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turned {
    No,
    Quarter,
    Half,
    ThreeQuarters,
}

/// Copies one screen into the picture of all of them. `src` is the panel as it
/// is built, `at` is where the person sees it, both in pixels of four bytes.
/// False when the sizes do not fit, and then nothing is written.
pub fn put(out: &mut [u8], wide: usize, at: Part, src: &[u8], pitch: usize, turned: Turned) -> bool {
    let (sw, sh) = if matches!(turned, Turned::No | Turned::Half) { (at.w, at.h) } else { (at.h, at.w) };
    if at.w == 0 || at.h == 0 || at.right() > wide || pitch < sw * 4 || out.len() < wide * at.low() * 4 || src.len() < pitch * (sh - 1) + sw * 4 {
        return false;
    }
    if turned == Turned::No {
        for y in 0..at.h {
            let to = ((at.y + y) * wide + at.x) * 4;
            out[to..to + sw * 4].copy_from_slice(&src[y * pitch..][..sw * 4]);
        }
        return true;
    }
    for y in 0..at.h {
        for x in 0..at.w {
            let (sx, sy) = match turned {
                Turned::No => (x, y),
                Turned::Quarter => (y, sh - 1 - x),
                Turned::Half => (sw - 1 - x, sh - 1 - y),
                Turned::ThreeQuarters => (sw - 1 - y, x),
            };
            let (from, to) = (sy * pitch + sx * 4, ((at.y + y) * wide + at.x + x) * 4);
            out[to..to + 4].copy_from_slice(&src[from..from + 4]);
        }
    }
    true
}

/// The smallest part that holds every pixel that differs.
pub fn changed(a: &[u8], b: &[u8], w: usize, h: usize) -> Option<Part> {
    let row = w * 4;
    let whole = Part { x: 0, y: 0, w, h };
    if w == 0 || h == 0 || a.len() != row * h || b.len() != row * h {
        return Some(whole);
    }
    let differs = |y: &usize| a[y * row..][..row] != b[y * row..][..row];
    let top = (0..h).find(differs)?;
    let low = (0..h).rev().find(differs)?;
    let (mut left, mut right) = (w, 0);
    for y in top..=low {
        let (p, q) = (&a[y * row..][..row], &b[y * row..][..row]);
        if p[..left * 4] != q[..left * 4] {
            left = (0..left).find(|x| p[x * 4..][..4] != q[x * 4..][..4]).unwrap_or(left);
        }
        if p[right * 4..] != q[right * 4..] {
            right = (right..w).rev().find(|x| p[x * 4..][..4] != q[x * 4..][..4]).map_or(right, |x| x + 1);
        }
    }
    Some(Part { x: left, y: top, w: right - left, h: low - top + 1 })
}

/// What to read again after `change`: the change with some room around it, and
/// every line it touches in full, so that no word is cut in two.
pub fn to_read(change: Part, lines: &[Part], w: usize, h: usize) -> Part {
    const ROOM: usize = 48;
    let (x, y) = (change.x.saturating_sub(ROOM), change.y.saturating_sub(ROOM));
    let mut part = Part { x, y, w: (change.right() + ROOM).min(w) - x, h: (change.low() + ROOM).min(h) - y };
    loop {
        let bigger = lines.iter().filter(|l| l.meets(&part)).fold(part, |p, l| p.with(l));
        if bigger == part {
            break;
        }
        part = bigger;
    }
    // Two passes cost more than one over all of it.
    if part.w * part.h * 5 > w * h * 3 { Part { x: 0, y: 0, w, h } } else { part }
}

/// The parts of `part` that a reader takes, when it takes only so many pixels
/// across. They overlap, so a line on a seam is whole in one of them.
pub fn pieces(part: Part, most: usize) -> Vec<Part> {
    let cut = |from: usize, len: usize| -> Vec<(usize, usize)> {
        if len <= most {
            return vec![(from, len)];
        }
        let step = (most - most / 8).max(1);
        (0..).map(|i| i * step).take_while(|o| *o == 0 || o + most / 8 < len).map(|o| (from + o, most.min(len - o))).collect()
    };
    if most == 0 {
        return Vec::new();
    }
    cut(part.y, part.h).into_iter().flat_map(|(y, h)| cut(part.x, part.w).into_iter().map(move |(x, w)| Part { x, y, w, h })).collect()
}

pub fn crop(px: &[u8], wide: usize, part: Part) -> Vec<u8> {
    let mut out = Vec::with_capacity(part.w * part.h * 4);
    for y in part.y..part.low() {
        out.extend_from_slice(&px[(y * wide + part.x) * 4..][..part.w * 4]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(x: usize, y: usize, w: usize, h: usize) -> Part {
        Part { x, y, w, h }
    }

    fn px(values: &[u8]) -> Vec<u8> {
        values.iter().flat_map(|v| [*v; 4]).collect()
    }

    fn ink(px: &[u8]) -> Vec<u8> {
        px.chunks(4).map(|p| p[0]).collect()
    }

    #[test]
    fn a_turned_screen_is_put_upright() {
        // The person sees 1 2 3 over 4 5 6, whatever way the panel is built in.
        for (turned, src, pitch) in [
            (Turned::No, vec![1, 2, 3, 4, 5, 6], 3),
            (Turned::Half, vec![6, 5, 4, 3, 2, 1], 3),
            (Turned::Quarter, vec![3, 6, 2, 5, 1, 4], 2),
            (Turned::ThreeQuarters, vec![4, 1, 5, 2, 6, 3], 2),
        ] {
            let mut out = vec![0; 4 * 3 * 4];
            assert!(put(&mut out, 4, part(1, 1, 3, 2), &px(&src), pitch * 4, turned));
            assert_eq!(ink(&out), [0, 0, 0, 0, 0, 1, 2, 3, 0, 4, 5, 6], "{turned:?}");
        }
    }

    #[test]
    fn padding_is_skipped_and_a_wrong_size_writes_nothing() {
        let mut out = vec![0; 4 * 4];
        assert!(put(&mut out, 2, part(0, 0, 2, 2), &px(&[1, 2, 9, 3, 4, 9]), 12, Turned::No));
        assert_eq!(ink(&out), [1, 2, 3, 4]);
        for (at, pitch) in [(part(1, 0, 2, 2), 8), (part(0, 1, 2, 2), 8), (part(0, 0, 2, 2), 4), (part(0, 0, 0, 2), 8)] {
            let mut out = vec![7; 16];
            assert!(!put(&mut out, 2, at, &px(&[1, 2, 3, 4]), pitch, Turned::No));
            assert_eq!(out, [7; 16]);
        }
    }

    #[test]
    fn only_what_changed_is_found() {
        let a = vec![0; 40 * 30 * 4];
        assert_eq!(changed(&a, &a, 40, 30), None);
        let mut b = a.clone();
        b[(5 * 40 + 30) * 4] = 1;
        assert_eq!(changed(&a, &b, 40, 30), Some(part(30, 5, 1, 1)));
        b[(20 * 40 + 3) * 4 + 2] = 1;
        assert_eq!(changed(&a, &b, 40, 30), Some(part(3, 5, 28, 16)));
        assert_eq!(changed(&a[..8], &b, 40, 30), Some(part(0, 0, 40, 30)));
    }

    #[test]
    fn a_touched_line_is_read_whole() {
        let lines = [part(100, 100, 600, 20), part(100, 300, 600, 20)];
        let again = to_read(part(300, 105, 10, 10), &lines, 1920, 1080);
        assert_eq!(again, part(100, 57, 600, 106));
        assert!(!lines[1].meets(&again));
        assert_eq!(to_read(part(0, 0, 1900, 1000), &[], 1920, 1080), part(0, 0, 1920, 1080));
    }

    #[test]
    fn pieces_cover_everything_and_overlap() {
        assert_eq!(pieces(part(5, 6, 100, 50), 100), [part(5, 6, 100, 50)]);
        let all = pieces(part(0, 0, 11520, 2160), 10000);
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|p| p.w <= 10000));
        assert!(all[0].x + all[0].w > all[1].x && all[1].x + all[1].w == 11520);
        assert!(pieces(part(0, 0, 10, 10), 0).is_empty());
    }

    #[test]
    fn a_crop_keeps_its_rows() {
        assert_eq!(ink(&crop(&px(&[1, 2, 3, 4, 5, 6]), 3, part(1, 0, 2, 2))), [2, 3, 5, 6]);
    }
}
