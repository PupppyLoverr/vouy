//! The arithmetic of moving, resizing and drawing.

use geometry::{Rect, Rects};

/// Where things snap when the grid is on.
pub const GRID: f64 = 8.0;

/// A line that shows why something snapped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hint {
    pub from: (f64, f64),
    pub to: (f64, f64),
    /// One of two or more equal distances.
    pub gap: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapped {
    pub dx: f64,
    pub dy: f64,
    pub hints: Vec<Hint>,
}

/// The objects that something can line up with.
#[derive(Clone, Default)]
pub struct Near {
    rects: Rects,
    list: Vec<Rect>,
}

impl Near {
    pub fn new(list: Vec<Rect>) -> Self {
        let mut rects = Rects::default();
        list.iter().for_each(|r| rects.push(*r));
        Self { rects, list }
    }

    /// A small move that lines `moving` up with something, or puts it at an
    /// equal distance, or on the grid.
    pub fn snap(&self, moving: Rect, reach: f64, guides: bool, grid: bool) -> Snapped {
        let mut out = Snapped::default();
        let (mut x_done, mut y_done) = (false, false);
        if guides {
            let lined = self.rects.snap(moving, reach, &[]);
            let across = gap(moving, &self.list, reach);
            let turned: Vec<Rect> = self.list.iter().map(|r| turn(*r)).collect();
            let down = gap(turn(moving), &turned, reach);
            let better = |gap: &Option<Gap>, line: bool, by: f64| {
                gap.as_ref().is_some_and(|g| !line || g.by.abs() < by.abs() - 1e-6)
            };
            let gap_x = better(&across, lined.vertical.is_some(), lined.dx);
            let gap_y = better(&down, lined.horizontal.is_some(), lined.dy);
            out.dx = if gap_x { across.as_ref().map_or(0.0, |g| g.by) } else { lined.dx };
            out.dy = if gap_y { down.as_ref().map_or(0.0, |g| g.by) } else { lined.dy };
            (x_done, y_done) = (gap_x || lined.vertical.is_some(), gap_y || lined.horizontal.is_some());
            if let Some(line) = lined.vertical.filter(|_| !gap_x) {
                let (from, to) = (line.from.min(moving.y0 + out.dy), line.to.max(moving.y1 + out.dy));
                out.hints.push(Hint { from: (line.at, from), to: (line.at, to), gap: false });
            }
            if let Some(line) = lined.horizontal.filter(|_| !gap_y) {
                let (from, to) = (line.from.min(moving.x0 + out.dx), line.to.max(moving.x1 + out.dx));
                out.hints.push(Hint { from: (from, line.at), to: (to, line.at), gap: false });
            }
            if let Some(gap) = across.filter(|g| (g.by - out.dx).abs() < 1e-6) {
                out.hints.extend(gap.hints);
            }
            if let Some(gap) = down.filter(|g| (g.by - out.dy).abs() < 1e-6) {
                let turned = gap.hints.into_iter().map(|h| Hint {
                    from: (h.from.1, h.from.0),
                    to: (h.to.1, h.to.0),
                    gap: h.gap,
                });
                out.hints.extend(turned);
            }
        }
        if grid && !x_done {
            out.dx = to_grid(moving.x0) - moving.x0;
        }
        if grid && !y_done {
            out.dy = to_grid(moving.y0) - moving.y0;
        }
        out
    }

    /// Moves one edge onto the edge or middle of something near it.
    pub fn snap_edge(&self, edge: Rect, reach: f64) -> Snapped {
        let lined = self.rects.snap(edge, reach, &[]);
        let vertical = lined.vertical.map(|l| Hint { from: (l.at, l.from), to: (l.at, l.to), gap: false });
        let horizontal = lined.horizontal.map(|l| Hint { from: (l.from, l.at), to: (l.to, l.at), gap: false });
        Snapped { dx: lined.dx, dy: lined.dy, hints: vertical.into_iter().chain(horizontal).collect() }
    }
}

pub fn to_grid(v: f64) -> f64 {
    (v / GRID).round() * GRID
}

fn turn(r: Rect) -> Rect {
    Rect::new(r.y0, r.x0, r.y1, r.x1)
}

struct Gap {
    by: f64,
    hints: Vec<Hint>,
}

/// Looks at what stands to the left and right of `moving` in the same row, and
/// finds the nearest place where the distances are equal.
fn gap(moving: Rect, list: &[Rect], reach: f64) -> Option<Gap> {
    let beside = |of: Rect| list.iter().filter(move |r| r.y0 < of.y1 && r.y1 > of.y0);
    let left_of =
        |of: Rect, slack: f64| beside(of).filter(|r| r.x1 <= of.x0 + slack).max_by(|a, b| a.x1.total_cmp(&b.x1));
    let right_of =
        |of: Rect, slack: f64| beside(of).filter(|r| r.x0 >= of.x1 - slack).min_by(|a, b| a.x0.total_cmp(&b.x0));
    let (left, right) = (left_of(moving, reach).copied(), right_of(moving, reach).copied());
    let width = moving.width();
    let hint = |a: Rect, b: Rect| {
        let y = (a.y0.max(b.y0) + a.y1.min(b.y1)) / 2.0;
        Hint { from: (a.x1, y), to: (b.x0, y), gap: true }
    };
    let mut found: Vec<Gap> = Vec::new();
    let mut offer = |x0: f64, space: f64, hints: &dyn Fn(Rect) -> Vec<Hint>| {
        let by = x0 - moving.x0;
        if by.abs() <= reach && space > 1.0 {
            found.push(Gap { by, hints: hints(moving.moved(by, 0.0)) });
        }
    };
    if let (Some(l), Some(r)) = (left, right) {
        let space = (r.x0 - l.x1 - width) / 2.0;
        offer(l.x1 + space, space, &|at| vec![hint(l, at), hint(at, r)]);
    }
    if let Some(l) = left
        && let Some(before) = left_of(l, 0.0).copied()
    {
        let space = l.x0 - before.x1;
        offer(l.x1 + space, space, &|at| vec![hint(before, l), hint(l, at)]);
    }
    if let Some(r) = right
        && let Some(after) = right_of(r, 0.0).copied()
    {
        let space = after.x0 - r.x1;
        offer(r.x0 - space - width, space, &|at| vec![hint(at, r), hint(r, after)]);
    }
    found.into_iter().min_by(|a, b| a.by.abs().total_cmp(&b.by.abs()))
}

/// Which sides a handle moves: -1 for left or top, 1 for right or bottom.
pub type Handle = (i8, i8);

pub const HANDLES: [Handle; 8] = [(-1, -1), (1, -1), (1, 1), (-1, 1), (0, -1), (1, 0), (0, 1), (-1, 0)];

/// The box after dragging `handle` by `dx` and `dy`.
pub fn resized(start: Rect, handle: Handle, dx: f64, dy: f64, ratio: bool, middle: bool, least: f64) -> Rect {
    let (hx, hy) = (f64::from(handle.0), f64::from(handle.1));
    let twice = if middle { 2.0 } else { 1.0 };
    let (w0, h0) = (start.width().max(0.01), start.height().max(0.01));
    let mut w = (w0 + dx * hx * twice).max(least);
    let mut h = (h0 + dy * hy * twice).max(least);
    if ratio {
        let grow = match handle {
            (0, _) => h / h0,
            (_, 0) => w / w0,
            _ => (w / w0).max(h / h0),
        };
        let grow = grow.max(least / w0.min(h0));
        (w, h) = (w0 * grow, h0 * grow);
    }
    let (cx, cy) = start.center();
    let place = |low: f64, high: f64, center: f64, size: f64, side: i8| match side {
        _ if middle => center - size / 2.0,
        1 => low,
        -1 => high - size,
        _ => center - size / 2.0,
    };
    let x0 = place(start.x0, start.x1, cx, w, handle.0);
    let y0 = place(start.y0, start.y1, cy, h, handle.1);
    Rect::new(x0, y0, x0 + w, y0 + h)
}

/// Where `inner` goes when the box around it changes from `from` to `to`.
pub fn scaled(inner: Rect, from: Rect, to: Rect) -> Rect {
    let x = |v: f64| to.x0 + (v - from.x0) / from.width().max(0.01) * to.width();
    let y = |v: f64| to.y0 + (v - from.y0) / from.height().max(0.01) * to.height();
    Rect::new(x(inner.x0), y(inner.y0), x(inner.x1), y(inner.y1))
}

/// Takes the shaking out of a drawn line and keeps only the points that
/// matter. `fine` is how far the line may be off.
pub fn smooth(points: &[(f64, f64)], fine: f64) -> Vec<(f64, f64)> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut soft = points.to_vec();
    for (at, three) in points.windows(3).enumerate() {
        let part = |f: fn(&(f64, f64)) -> f64| (f(&three[0]) + 2.0 * f(&three[1]) + f(&three[2])) / 4.0;
        soft[at + 1] = (part(|p| p.0), part(|p| p.1));
    }
    let mut keep = vec![false; soft.len()];
    let last = soft.len() - 1;
    (keep[0], keep[last]) = (true, true);
    let mut open = vec![(0, last)];
    while let Some((from, to)) = open.pop() {
        let off = |i: usize| core_model::canvas::route::to_segment(soft[i], soft[from], soft[to]);
        let Some(far) = (from + 1..to).max_by(|a, b| off(*a).total_cmp(&off(*b))) else { continue };
        if off(far) > fine {
            keep[far] = true;
            open.extend([(from, far), (far, to)]);
        }
    }
    soft.into_iter().zip(keep).filter(|(_, keep)| *keep).map(|(p, _)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Rect = Rect::new(0.0, 0.0, 100.0, 50.0);

    #[test]
    fn a_corner_moves_and_the_other_one_stays() {
        assert_eq!(resized(START, (1, 1), 20.0, 10.0, false, false, 10.0), Rect::new(0.0, 0.0, 120.0, 60.0));
        assert_eq!(resized(START, (-1, -1), 20.0, 10.0, false, false, 10.0), Rect::new(20.0, 10.0, 100.0, 50.0));
        assert_eq!(resized(START, (0, 1), 20.0, 10.0, false, false, 10.0), Rect::new(0.0, 0.0, 100.0, 60.0));
    }

    #[test]
    fn a_box_never_turns_over() {
        assert_eq!(resized(START, (1, 1), -500.0, -500.0, false, false, 10.0), Rect::new(0.0, 0.0, 10.0, 10.0));
        assert_eq!(resized(START, (-1, 0), 500.0, 0.0, false, false, 10.0), Rect::new(90.0, 0.0, 100.0, 50.0));
        let kept = resized(START, (1, 1), -500.0, -500.0, true, false, 10.0);
        assert_eq!((kept.width(), kept.height()), (20.0, 10.0));
    }

    #[test]
    fn shift_keeps_the_ratio_and_alt_keeps_the_middle() {
        assert_eq!(resized(START, (1, 1), 100.0, 0.0, true, false, 10.0), Rect::new(0.0, 0.0, 200.0, 100.0));
        let wide = resized(START, (1, 0), 10.0, 0.0, false, true, 10.0);
        assert_eq!(wide, Rect::new(-10.0, 0.0, 110.0, 50.0));
        assert_eq!(resized(START, (1, 1), 50.0, 25.0, true, true, 10.0).center(), START.center());
    }

    #[test]
    fn things_line_up_with_their_neighbours() {
        let near = Near::new(vec![Rect::new(0.0, 0.0, 100.0, 100.0)]);
        let snap = near.snap(Rect::new(3.0, 300.0, 63.0, 340.0), 6.0, true, false);
        assert_eq!((snap.dx, snap.dy), (-3.0, 0.0));
        assert!(snap.hints.iter().any(|h| !h.gap && h.from.0 == 0.0));
        let off = near.snap(Rect::new(3.0, 300.0, 63.0, 340.0), 6.0, false, false);
        assert_eq!(off, Snapped::default());
    }

    #[test]
    fn equal_distances_are_found_between_and_after() {
        let row = vec![Rect::new(0.0, 0.0, 100.0, 90.0), Rect::new(140.0, 5.0, 240.0, 97.0)];
        let near = Near::new(row.clone());
        let after = near.snap(Rect::new(277.0, 11.0, 340.0, 80.0), 6.0, true, false);
        assert_eq!(after.dx, 3.0);
        assert_eq!(after.hints.iter().filter(|h| h.gap).count(), 2);
        let near = Near::new(vec![row[0], Rect::new(300.0, 7.0, 390.0, 93.0)]);
        let between = near.snap(Rect::new(168.0, 11.0, 228.0, 80.0), 6.0, true, false);
        assert_eq!(between.dx, 2.0);
    }

    #[test]
    fn equal_distances_work_downwards_too() {
        let near = Near::new(vec![Rect::new(0.0, 0.0, 90.0, 100.0), Rect::new(5.0, 140.0, 97.0, 240.0)]);
        let below = near.snap(Rect::new(11.0, 277.0, 80.0, 340.0), 6.0, true, false);
        assert_eq!(below.dy, 3.0);
        let hint = below.hints.iter().find(|h| h.gap).unwrap();
        assert_eq!(hint.from.0, hint.to.0);
    }

    #[test]
    fn the_grid_catches_what_nothing_else_did() {
        let near = Near::default();
        let snap = near.snap(Rect::new(13.0, -3.0, 50.0, 40.0), 6.0, true, true);
        assert_eq!((snap.dx, snap.dy), (3.0, 3.0));
    }

    #[test]
    fn a_drawn_line_keeps_its_ends_and_its_bends() {
        let line: Vec<(f64, f64)> =
            (0..200).map(|i| (f64::from(i), if i < 100 { 0.0 } else { f64::from(i) - 100.0 })).collect();
        let short = smooth(&line, 0.5);
        assert!(short.len() < 12, "{}", short.len());
        assert_eq!((short[0], short[short.len() - 1]), (line[0], line[199]));
        assert!(short.iter().any(|p| (p.0 - 100.0).abs() < 3.0));
        assert_eq!(smooth(&line[..2], 0.5).len(), 2);
    }

    #[test]
    fn several_things_are_scaled_together() {
        let to = Rect::new(0.0, 0.0, 200.0, 50.0);
        assert_eq!(scaled(Rect::new(10.0, 10.0, 60.0, 20.0), START, to), Rect::new(20.0, 10.0, 120.0, 20.0));
    }
}
