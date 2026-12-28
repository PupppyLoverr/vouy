use super::Scene;
use crate::{Rect, Rects};

/// Extra room between boxes, so that rounding cannot bring two of them closer
/// than asked.
const MARGIN: f64 = 0.01;
/// A push goes further than needed, because a neighbour often pushes back.
const EAGER: f64 = 1.4;
/// Nearly every layout needs fewer. The rest is placed one by one.
const PASSES: usize = 150;

/// Moves bodies until none are closer than `gap`.
pub fn separate(scene: &mut Scene, gap: f64) {
    let mut boxes = Boxes {
        half_w: scene.w.iter().map(|w| (w + gap + MARGIN) / 2.0).collect(),
        half_h: scene.h.iter().map(|h| (h + gap + MARGIN) / 2.0).collect(),
        x: &mut scene.x,
        y: &mut scene.y,
        fixed: &scene.fixed,
    };
    if !boxes.push_apart() {
        boxes.place_one_by_one();
    }
}

struct Boxes<'a> {
    x: &'a mut [f64],
    y: &'a mut [f64],
    half_w: Vec<f64>,
    half_h: Vec<f64>,
    fixed: &'a [bool],
}

impl Boxes<'_> {
    fn left(&self, i: usize) -> f64 {
        self.x[i] - self.half_w[i]
    }

    /// Pushes every overlapping pair apart the short way, over and over. True
    /// when a whole pass found nothing to push.
    fn push_apart(&mut self) -> bool {
        let mut order: Vec<usize> = (0..self.x.len()).collect();
        for _ in 0..PASSES {
            order.sort_unstable_by(|a, b| self.left(*a).total_cmp(&self.left(*b)).then(a.cmp(b)));
            let mut clean = true;
            for (at, &a) in order.iter().enumerate() {
                for &b in &order[at + 1..] {
                    if self.left(b) >= self.x[a] + self.half_w[a] {
                        break;
                    }
                    clean &= !self.push_pair(a, b);
                }
            }
            if clean {
                return true;
            }
        }
        false
    }

    fn push_pair(&mut self, a: usize, b: usize) -> bool {
        let (dx, dy) = (self.x[b] - self.x[a], self.y[b] - self.y[a]);
        let over_x = self.half_w[a] + self.half_w[b] - dx.abs();
        let over_y = self.half_h[a] + self.half_h[b] - dy.abs();
        let share = match (self.fixed[a], self.fixed[b]) {
            (true, true) => return false,
            (true, false) => 0.0,
            (false, true) => 1.0,
            (false, false) => 0.5,
        };
        if over_x <= 0.0 || over_y <= 0.0 {
            return false;
        }
        let (places, over, apart) =
            if over_x < over_y { (&mut *self.x, over_x, dx) } else { (&mut *self.y, over_y, dy) };
        let push = (over * EAGER + MARGIN).copysign(apart);
        places[a] -= push * share;
        places[b] += push * (1.0 - share);
        true
    }

    /// Puts bodies down from the inside out, each at the nearest free place
    /// straight left, right, above or below. Always ends without overlaps.
    fn place_one_by_one(&mut self) {
        let mut order: Vec<usize> = (0..self.x.len()).collect();
        let from_middle = |i: usize| if self.fixed[i] { -1.0 } else { self.x[i] * self.x[i] + self.y[i] * self.y[i] };
        order.sort_by(|a, b| from_middle(*a).total_cmp(&from_middle(*b)));
        let mut placed = Rects::default();
        let mut hits = Vec::new();
        for i in order {
            let (w, h) = (self.half_w[i], self.half_h[i]);
            let mut place = Rect::new(self.x[i] - w, self.y[i] - h, self.x[i] + w, self.y[i] + h);
            if !self.fixed[i] {
                place = free_place(&placed, place, &mut hits);
                (self.x[i], self.y[i]) = place.center();
            }
            placed.push(place);
        }
    }
}

#[derive(Clone, Copy)]
enum Way {
    Right,
    Down,
    Left,
    Up,
}

impl Way {
    fn go(self, from: Rect, by: f64) -> Rect {
        match self {
            Way::Right => from.moved(by, 0.0),
            Way::Down => from.moved(0.0, by),
            Way::Left => from.moved(-by, 0.0),
            Way::Up => from.moved(0.0, -by),
        }
    }

    /// How far `from` has to go this way to get past `other`.
    fn past(self, from: Rect, other: Rect) -> f64 {
        match self {
            Way::Right => other.x1 - from.x0,
            Way::Down => other.y1 - from.y0,
            Way::Left => from.x1 - other.x0,
            Way::Up => from.y1 - other.y0,
        }
    }
}

fn free_place(placed: &Rects, wanted: Rect, hits: &mut Vec<u32>) -> Rect {
    let (mut best, mut shortest) = (wanted, f64::INFINITY);
    for way in [Way::Right, Way::Down, Way::Left, Way::Up] {
        let mut by = 0.0;
        while by < shortest {
            let place = way.go(wanted, by);
            placed.touching(place, hits);
            if hits.is_empty() {
                (best, shortest) = (place, by);
                break;
            }
            let past = hits.iter().filter_map(|i| placed.get(*i as usize)).map(|other| way.past(wanted, other));
            let next = past.fold(by, f64::max) + MARGIN;
            if next <= by {
                break;
            }
            by = next;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::Dice;

    fn overlaps(boxes: &Boxes<'_>) -> usize {
        let over = |a: usize, b: usize| {
            (boxes.x[a] - boxes.x[b]).abs() < boxes.half_w[a] + boxes.half_w[b] - MARGIN / 2.0
                && (boxes.y[a] - boxes.y[b]).abs() < boxes.half_h[a] + boxes.half_h[b] - MARGIN / 2.0
                && !(boxes.fixed[a] && boxes.fixed[b])
        };
        (0..boxes.x.len()).map(|b| (0..b).filter(|a| over(*a, b)).count()).sum()
    }

    fn heap(count: usize, spread: f64, x: &mut Vec<f64>, y: &mut Vec<f64>) {
        let mut dice = Dice::new(count as u64);
        x.extend((0..count).map(|_| dice.around(spread)));
        y.extend((0..count).map(|_| dice.around(spread)));
    }

    #[test]
    fn placing_one_by_one_never_leaves_an_overlap() {
        for (count, spread) in [(2, 0.0), (30, 0.0), (300, 50.0), (300, 1e9)] {
            let (mut x, mut y) = (Vec::new(), Vec::new());
            heap(count, spread, &mut x, &mut y);
            let fixed: Vec<bool> = (0..count).map(|i| i % 9 == 1).collect();
            let (before_x, before_y) = (x.clone(), y.clone());
            let half_w = (0..count).map(|i| 10.0 + (i % 5) as f64 * 20.0).collect();
            let mut boxes = Boxes { x: &mut x, y: &mut y, half_w, half_h: vec![15.0; count], fixed: &fixed };
            boxes.place_one_by_one();
            assert_eq!(overlaps(&boxes), 0, "{count} boxes over {spread}");
            assert!((0..count).filter(|i| fixed[*i]).all(|i| x[i] == before_x[i] && y[i] == before_y[i]));
        }
    }

    #[test]
    fn a_heap_is_pushed_apart() {
        let (mut x, mut y) = (Vec::new(), Vec::new());
        heap(60, 100.0, &mut x, &mut y);
        let mut boxes =
            Boxes { x: &mut x, y: &mut y, half_w: vec![20.0; 60], half_h: vec![10.0; 60], fixed: &[false; 60] };
        assert!(overlaps(&boxes) > 0);
        assert!(boxes.push_apart());
        assert_eq!(overlaps(&boxes), 0);
    }

    #[test]
    fn a_free_place_is_the_nearest_one_straight_ahead() {
        let mut placed = Rects::default();
        placed.push(Rect::new(0.0, 0.0, 100.0, 100.0));
        placed.push(Rect::new(110.0, 0.0, 200.0, 100.0));
        let place = free_place(&placed, Rect::new(80.0, 40.0, 100.0, 60.0), &mut Vec::new());
        assert_eq!((place.x0, place.y0.round()), (80.0, 100.0));
        let place = free_place(&placed, Rect::new(95.0, 45.0, 100.0, 50.0), &mut Vec::new());
        assert_eq!((place.x0.round(), place.y0), (100.0, 45.0));
    }
}
