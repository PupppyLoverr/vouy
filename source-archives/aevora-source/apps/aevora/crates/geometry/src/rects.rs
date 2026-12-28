use crate::Rect;
use crate::ffi::{self, Columns};

/// A line that a moving box lined up with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    /// The x of a vertical line, or the y of a horizontal one.
    pub at: f64,
    /// How far the line reaches across both boxes.
    pub from: f64,
    pub to: f64,
}

/// How far to move a box so that it lines up with its neighbours.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snap {
    pub dx: f64,
    pub dy: f64,
    pub vertical: Option<Guide>,
    pub horizontal: Option<Guide>,
}

/// Many boxes, kept column by column so that a whole canvas can be tested in
/// one pass.
#[derive(Clone, Debug, Default)]
pub struct Rects {
    x0: Vec<f64>,
    y0: Vec<f64>,
    x1: Vec<f64>,
    y1: Vec<f64>,
}

impl Rects {
    pub fn len(&self) -> usize {
        self.x0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.x0.is_empty()
    }

    pub fn get(&self, at: usize) -> Option<Rect> {
        Some(Rect::new(*self.x0.get(at)?, self.y0[at], self.x1[at], self.y1[at]))
    }

    pub fn push(&mut self, rect: Rect) {
        self.x0.push(rect.x0);
        self.y0.push(rect.y0);
        self.x1.push(rect.x1);
        self.y1.push(rect.y1);
    }

    pub fn set(&mut self, at: usize, rect: Rect) {
        (self.x0[at], self.y0[at], self.x1[at], self.y1[at]) = (rect.x0, rect.y0, rect.x1, rect.y1);
    }

    pub fn swap_remove(&mut self, at: usize) {
        self.x0.swap_remove(at);
        self.y0.swap_remove(at);
        self.x1.swap_remove(at);
        self.y1.swap_remove(at);
    }

    fn columns(&self) -> Columns<'_> {
        Columns { x0: &self.x0, y0: &self.y0, x1: &self.x1, y1: &self.y1 }
    }

    /// Boxes that touch `view`, in slot order. `out` is cleared first.
    pub fn touching(&self, view: Rect, out: &mut Vec<u32>) {
        ffi::touching(&self.columns(), &view, out);
    }

    /// Finds the smallest move of at most `reach` that lines `moving` up with
    /// the left, middle or right (and top, middle or bottom) of another box.
    /// Slots in `skip`, sorted, are left out.
    pub fn snap(&self, moving: Rect, reach: f64, skip: &[u32]) -> Snap {
        let near = ffi::snap(&self.columns(), &moving, reach.next_up(), skip);
        let moved = moving.moved(near.x.by, near.y.by);
        Snap {
            dx: near.x.by,
            dy: near.y.by,
            vertical: self.get(near.x.slot as usize).map(|other| Guide {
                at: near.x.at,
                from: moved.y0.min(other.y0),
                to: moved.y1.max(other.y1),
            }),
            horizontal: self.get(near.y.slot as usize).map(|other| Guide {
                at: near.y.at,
                from: moved.x0.min(other.x0),
                to: moved.x1.max(other.x1),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::{self, Dice};

    const SIZES: [usize; 16] = [0, 1, 2, 3, 5, 7, 8, 9, 15, 16, 17, 23, 31, 64, 100, 1003];

    /// Boxes on a coarse grid, so that shared edges and equal distances are
    /// common.
    fn some_box(dice: &mut Dice, middle: f64) -> Rect {
        let (x, y) = (middle + dice.around(40.0).round() / 2.0, middle + dice.around(40.0).round() / 2.0);
        Rect::new(x, y, x + (dice.roll() * 12.0).floor(), y + (dice.roll() * 12.0).floor())
    }

    fn filled(boxes: &[Rect]) -> Rects {
        let mut rects = Rects::default();
        boxes.iter().for_each(|b| rects.push(*b));
        rects
    }

    fn slots(kernel: impl Fn(&mut Vec<u32>)) -> Vec<u32> {
        let mut out = vec![7; 3];
        kernel(&mut out);
        out
    }

    #[test]
    fn answers_match_plain_rust_for_any_number_of_boxes() {
        let mut dice = Dice::new(1);
        for middle in [0.0, 1e9, -1e9] {
            for size in SIZES {
                for _ in 0..40 {
                    let boxes: Vec<Rect> = (0..size).map(|_| some_box(&mut dice, middle)).collect();
                    let rects = filled(&boxes);
                    let view = some_box(&mut dice, middle).grow((dice.roll() * 9.0).floor());
                    let touching = slots(|out| rects.touching(view, out));
                    assert_eq!(touching, slots(|out| reference::touching(&boxes, view, out)));
                    assert!(touching.is_sorted());

                    let reach = (dice.roll() * 8.0).floor() / 2.0;
                    let left_out = dice.roll();
                    let skip: Vec<u32> = (0..size as u32 + 3).filter(|_| dice.roll() < left_out).collect();
                    let snap = rects.snap(view, reach, &skip);
                    assert_eq!(snap, reference::snap(&boxes, view, reach, &skip), "{size} boxes, reach {reach}");
                    assert!(snap.dx.abs() <= reach && snap.dy.abs() <= reach);
                }
            }
        }
    }

    #[test]
    fn answers_match_plain_rust_on_a_whole_canvas() {
        let mut dice = Dice::new(2);
        let mut at = || Rect::new(0.0, 0.0, 240.0, 120.0).moved(dice.around(20_000.0), dice.around(20_000.0));
        let boxes: Vec<Rect> = (0..5000).map(|_| at()).collect();
        let rects = filled(&boxes);
        for slot in 0..60 {
            let moving = at();
            let view = moving.grow(2000.0);
            let touching = slots(|out| rects.touching(view, out));
            assert_eq!(touching, slots(|out| reference::touching(&boxes, view, out)));
            assert!(!touching.is_empty());
            assert_eq!(rects.snap(moving, 6.0, &[slot]), reference::snap(&boxes, moving, 6.0, &[slot]));
        }
    }

    #[test]
    fn a_shared_edge_or_corner_touches() {
        let rects = filled(&[Rect::new(10.0, 10.0, 20.0, 20.0)]);
        for view in
            [Rect::new(20.0, 0.0, 30.0, 50.0), Rect::new(0.0, 0.0, 10.0, 10.0), Rect::new(15.0, 15.0, 15.0, 15.0)]
        {
            assert_eq!(slots(|out| rects.touching(view, out)), [0]);
        }
        assert!(slots(|out| rects.touching(Rect::new(20.0f64.next_up(), 0.0, 30.0, 50.0), out)).is_empty());
    }

    #[test]
    fn boxes_that_are_not_numbers_are_never_found() {
        let mut boxes = vec![Rect::new(0.0, 0.0, 10.0, 10.0); 19];
        let nowhere = Rect::new(f64::NAN, f64::NAN, f64::NAN, f64::NAN);
        (boxes[2], boxes[18]) = (nowhere, nowhere);
        let rects = filled(&boxes);
        let everywhere = Rect::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY);
        let all: Vec<u32> = (0..18).filter(|slot| *slot != 2).collect();
        assert_eq!(slots(|out| rects.touching(everywhere, out)), all);
        assert!(slots(|out| rects.touching(nowhere, out)).is_empty());
        assert_eq!(rects.snap(nowhere, 5.0, &[]), Snap::default());
        let snap = rects.snap(Rect::new(1.0, 1.0, 11.0, 11.0), f64::INFINITY, &all);
        assert_eq!(snap, Snap::default());
    }

    #[test]
    fn a_box_snaps_to_the_nearest_line_and_draws_a_guide_across_both() {
        let rects = filled(&[Rect::new(0.0, 0.0, 100.0, 50.0), Rect::new(300.0, 200.0, 400.0, 260.0)]);
        let snap = rects.snap(Rect::new(303.0, 80.0, 383.0, 146.0), 5.0, &[]);
        assert_eq!((snap.dx, snap.dy), (-3.0, 0.0));
        assert_eq!(snap.vertical, Some(Guide { at: 300.0, from: 80.0, to: 260.0 }));
        assert_eq!(snap.horizontal, None);

        let snap = rects.snap(Rect::new(303.0, 197.0, 383.0, 230.0), 5.0, &[]);
        assert_eq!((snap.dx, snap.dy), (-3.0, 0.0));
        assert_eq!(snap.horizontal, Some(Guide { at: 230.0, from: 300.0, to: 400.0 }));
    }

    #[test]
    fn a_guide_starts_where_the_box_ends_up() {
        let rects = filled(&[Rect::new(0.0, 0.0, 100.0, 50.0)]);
        let snap = rects.snap(Rect::new(4.0, 53.0, 34.0, 93.0), 5.0, &[]);
        assert_eq!((snap.dx, snap.dy), (-4.0, -3.0));
        assert_eq!(snap.vertical, Some(Guide { at: 0.0, from: 0.0, to: 90.0 }));
        assert_eq!(snap.horizontal, Some(Guide { at: 50.0, from: 0.0, to: 100.0 }));
    }

    #[test]
    fn of_two_equally_near_lines_the_first_wins() {
        let far = Rect::new(1000.0, 1000.0, 1001.0, 1001.0);
        let mut boxes = vec![far; 20];
        boxes[4] = Rect::new(-2.0, 500.0, 700.0, 501.0);
        boxes[13] = Rect::new(2.0, 600.0, 900.0, 601.0);
        let moving = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(filled(&boxes).snap(moving, 3.0, &[]).dx, -2.0);
        boxes.swap(4, 13);
        assert_eq!(filled(&boxes).snap(moving, 3.0, &[]).dx, 2.0);
    }

    #[test]
    fn a_line_exactly_at_the_reach_still_counts() {
        let rects = filled(&[Rect::new(0.0, 0.0, 100.0, 50.0)]);
        let moving = Rect::new(105.0, 500.0, 145.0, 510.0);
        assert_eq!(rects.snap(moving, 5.0, &[]).dx, -5.0);
        assert_eq!(rects.snap(moving, 5.0f64.next_down(), &[]), Snap::default());
        let level = Rect::new(100.0, 500.0, 140.0, 510.0);
        assert!(rects.snap(level, 0.0, &[]).vertical.is_some());
        for reach in [-1.0, f64::NAN] {
            assert_eq!(rects.snap(level, reach, &[]), Snap::default());
        }
    }

    #[test]
    fn a_moving_selection_does_not_snap_to_itself() {
        let boxes: Vec<Rect> =
            (0..40).map(|i| Rect::new(0.0, 0.0, 10.0, 10.0).moved(f64::from(i) * 100.0, 0.0)).collect();
        let rects = filled(&boxes);
        let everything: Vec<u32> = (0..40).collect();
        assert_eq!(rects.snap(boxes[0], 50.0, &everything), Snap::default());
        let snap = rects.snap(boxes[8].moved(1.0, 500.0), 95.0, &everything[..39]);
        assert_eq!(snap, Snap::default());
        let snap = rects.snap(boxes[38].moved(20.0, 500.0), 95.0, &everything[..39]);
        assert_eq!((snap.dx, snap.dy), (70.0, 0.0));
    }

    #[test]
    fn slots_follow_the_boxes_through_changes() {
        let mut rects =
            filled(&[Rect::new(0.0, 0.0, 1.0, 1.0), Rect::new(5.0, 5.0, 6.0, 6.0), Rect::new(9.0, 9.0, 9.5, 9.5)]);
        rects.swap_remove(0);
        assert_eq!((rects.len(), rects.get(0)), (2, Some(Rect::new(9.0, 9.0, 9.5, 9.5))));
        rects.set(1, Rect::new(100.0, 0.0, 101.0, 1.0));
        assert_eq!(slots(|out| rects.touching(Rect::new(50.0, 0.0, 200.0, 9.0), out)), [1]);
        assert_eq!(rects.get(2), None);
    }
}
