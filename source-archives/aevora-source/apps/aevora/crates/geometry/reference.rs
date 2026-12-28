//! The same answers as the Zig loops, one at a time and in plain Rust. Only
//! the tests and the bench use it.

use super::{Guide, Points, Rect, Snap};

/// Numbers that look random and are the same every time.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    /// From 0 up to 1.
    pub fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// From `-far` up to `far`.
    pub fn around(&mut self, far: f64) -> f64 {
        (self.roll() * 2.0 - 1.0) * far
    }
}

pub fn touching(boxes: &[Rect], view: Rect, out: &mut Vec<u32>) {
    out.clear();
    out.extend((0..).zip(boxes).filter(|(_, b)| b.touches(view)).map(|(slot, _)| slot));
}

pub fn snap(boxes: &[Rect], moving: Rect, reach: f64, skip: &[u32]) -> Snap {
    let lines = |from: f64, to: f64| [from, (from + to) / 2.0, to];
    let ours = [lines(moving.x0, moving.x1), lines(moving.y0, moving.y1)];
    let mut near: [Option<(f64, f64, Rect)>; 2] = [None, None];
    for (_, b) in (0..).zip(boxes).filter(|(slot, _)| skip.binary_search(slot).is_err()) {
        let theirs = [lines(b.x0, b.x1), lines(b.y0, b.y1)];
        for axis in 0..2 {
            for at in theirs[axis] {
                for by in ours[axis].map(|line| at - line) {
                    if near[axis].map_or(by.abs() <= reach, |(best, ..)| by.abs() < best.abs()) {
                        near[axis] = Some((by, at, *b));
                    }
                }
            }
        }
    }
    let [dx, dy] = near.map(|near| near.map_or(0.0, |(by, ..)| by));
    let moved = moving.moved(dx, dy);
    Snap {
        dx,
        dy,
        vertical: near[0].map(|(_, at, b)| Guide { at, from: moved.y0.min(b.y0), to: moved.y1.max(b.y1) }),
        horizontal: near[1].map(|(_, at, b)| Guide { at, from: moved.x0.min(b.x0), to: moved.x1.max(b.x1) }),
    }
}

/// The push to the right and down, and the sum of all pushes in any direction.
pub fn push(from: &Points, x: f32, y: f32, soft: f32) -> (f32, f32, f32) {
    let (mut right, mut down, mut size) = (0.0, 0.0, 0.0);
    for ((from_x, from_y), weight) in from.x.iter().zip(&from.y).zip(&from.weight) {
        let (dx, dy) = (x - from_x, y - from_y);
        let strength = weight / (dx * dx + dy * dy + soft);
        right += dx * strength;
        down += dy * strength;
        size += (dx.abs() + dy.abs()) * strength;
    }
    (right, down, size)
}
