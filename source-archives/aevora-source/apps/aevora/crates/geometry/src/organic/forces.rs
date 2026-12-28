use super::{Scene, unfold};
use crate::ffi::{self, Points};
use std::f32::consts::PI;

/// How much of the canvas inside the round outline is covered, counting the
/// room around each body.
const COVER: f32 = 0.4;
/// Bodies without links can stand closer, there is no line to show.
const LOOSE_ROOM: f64 = 0.7;
const PUSH: f32 = 0.15;
/// Keeps the push finite when two bodies are in the same place.
const SOFT: f32 = 0.05;
/// How much of its speed a body keeps from step to step.
const GLIDE: f32 = 0.6;
const STEPS: f32 = 400.0;
/// Up to here every layout gets all the steps, larger ones get fewer.
const SMALL: f32 = 500.0;
const SORT_EVERY: usize = 8;
/// More room than this does not push harder, so that no number overflows.
const MOST_ROOM: f64 = 1e8;
/// The next turn of a spiral that never lines up with itself.
const TURN: (f32, f32) = (-0.737_368_9, 0.675_490_3);

/// Finds places by letting links pull, everything push and the middle hold it
/// all together. Boxes can still overlap a little afterwards.
pub fn arrange(scene: &mut Scene, gap: f64) {
    let mut sim = Sim::new(scene, gap);
    for group in &scene.groups {
        unfold::unfold(group.clone(), &scene.near, &scene.fixed, &mut sim.x, &mut sim.y);
    }
    let count = scene.members.len();
    let steps = STEPS * (SMALL / count as f32).sqrt().min(1.0);
    let mut heat = 1.0;
    for step in 0..steps as usize {
        if step % SORT_EVERY == 0 {
            sim.crowd.sort(&sim.x, &sim.y);
        }
        sim.step(scene, heat);
        heat -= heat * 7.0 / steps;
    }
    for i in (0..count).filter(|i| !scene.fixed[*i]) {
        scene.x[i] = f64::from(sim.x[i]) * sim.unit.0;
        scene.y[i] = f64::from(sim.y[i]) * sim.unit.1;
    }
}

struct Spring {
    a: usize,
    b: usize,
    length: f32,
    strength: f32,
    /// How much of the pull moves `a`. The rest moves `b`.
    share: f32,
}

/// The scene in units of the usual body, so that sizes and distances are
/// around one.
struct Sim {
    unit: (f64, f64),
    x: Vec<f32>,
    y: Vec<f32>,
    speed_x: Vec<f32>,
    speed_y: Vec<f32>,
    /// Where each body is drawn to: its fixed relatives or the middle.
    home: Vec<(f32, f32)>,
    springs: Vec<Spring>,
    crowd: Crowd,
}

impl Sim {
    fn new(scene: &Scene, gap: f64) -> Self {
        let count = scene.members.len();
        let around = gap * 1.5 + 1.0;
        // One huge body must not set the scale for many small ones.
        let usual = |sizes: &[f64]| count as f64 / sizes.iter().map(|size| 1.0 / (size + around)).sum::<f64>();
        let (w, h) = (usual(&scene.w), usual(&scene.h));
        let side = (w * h).sqrt();
        let room: Vec<f32> = (0..count)
            .map(|i| {
                let room = (scene.w[i] + around) * (scene.h[i] + around) / (w * h);
                let part = if scene.near[i].is_empty() { LOOSE_ROOM } else { 1.0 };
                (room * part).min(MOST_ROOM) as f32
            })
            .collect();
        let unit = ((w * side).sqrt(), (h * side).sqrt());
        let mut x: Vec<f32> = scene.x.iter().map(|x| (x / unit.0) as f32).collect();
        let mut y: Vec<f32> = scene.y.iter().map(|y| (y / unit.1) as f32).collect();
        if !scene.fixed.contains(&true) {
            fit(&mut x, &mut y, room.iter().sum());
        }
        part_twins(&mut x, &mut y, &scene.fixed);
        Self {
            unit,
            speed_x: vec![0.0; count],
            speed_y: vec![0.0; count],
            home: homes(scene, &x, &y),
            springs: springs(scene, &room),
            crowd: Crowd::new(room),
            x,
            y,
        }
    }

    fn step(&mut self, scene: &Scene, heat: f32) {
        self.crowd.push(&self.x, &self.y);
        let hold = PUSH * PI * COVER;
        for (at, &i) in self.crowd.order.iter().enumerate().filter(|(_, i)| !scene.fixed[**i]) {
            let home = self.home[i];
            self.speed_x[i] += heat * (PUSH * self.crowd.push_x[at] - hold * (self.x[i] - home.0));
            self.speed_y[i] += heat * (PUSH * self.crowd.push_y[at] - hold * (self.y[i] - home.1));
        }
        for &Spring { a, b, length, strength, share } in &self.springs {
            let dx = self.x[b] + self.speed_x[b] - self.x[a] - self.speed_x[a];
            let dy = self.y[b] + self.speed_y[b] - self.y[a] - self.speed_y[a];
            let now = (dx * dx + dy * dy + 1e-12).sqrt();
            let pull = heat * strength * (now - length) / now;
            self.speed_x[a] += dx * pull * share;
            self.speed_y[a] += dy * pull * share;
            self.speed_x[b] -= dx * pull * (1.0 - share);
            self.speed_y[b] -= dy * pull * (1.0 - share);
        }
        for i in 0..self.x.len() {
            self.speed_x[i] *= GLIDE;
            self.speed_y[i] *= GLIDE;
            self.x[i] += self.speed_x[i];
            self.y[i] += self.speed_y[i];
        }
    }
}

/// Scales the start to about the size of the result.
fn fit(x: &mut [f32], y: &mut [f32], room: f32) {
    let square = x.iter().chain(&*y).map(|v| v * v).sum::<f32>() / x.len() as f32;
    let wanted = room / (2.0 * PI * COVER);
    let scale = if square > 1e-9 { (wanted / square).sqrt() } else { 0.0 };
    x.iter_mut().chain(y).for_each(|v| *v *= scale);
}

/// Nudges bodies along a spiral, because two in the same place would never
/// push each other away.
fn part_twins(x: &mut [f32], y: &mut [f32], fixed: &[bool]) {
    let (mut right, mut down) = (1.0, 0.0);
    for i in 0..x.len() {
        if !fixed[i] {
            let far = 1e-3 * (i as f32 + 0.5).sqrt();
            x[i] += right * far;
            y[i] += down * far;
        }
        (right, down) = (right * TURN.0 - down * TURN.1, right * TURN.1 + down * TURN.0);
    }
}

fn homes(scene: &Scene, x: &[f32], y: &[f32]) -> Vec<(f32, f32)> {
    let mut homes = vec![(0.0, 0.0); x.len()];
    for group in &scene.groups {
        let anchors: Vec<usize> = group.clone().filter(|i| scene.fixed[*i]).collect();
        let count = anchors.len() as f32;
        if !anchors.is_empty() {
            let home = (anchors.iter().map(|i| x[*i] / count).sum(), anchors.iter().map(|i| y[*i] / count).sum());
            homes[group.clone()].fill(home);
        }
    }
    homes
}

fn springs(scene: &Scene, room: &[f32]) -> Vec<Spring> {
    let spring = |&(a, b): &(usize, usize)| {
        let (links_a, links_b) = (scene.near[a].len() as f32, scene.near[b].len() as f32);
        let share = match (scene.fixed[a], scene.fixed[b]) {
            (true, _) => 0.0,
            (_, true) => 1.0,
            _ => links_b / (links_a + links_b),
        };
        let length = (room[a].sqrt() + room[b].sqrt()) / 2.0;
        Spring { a, b, length, strength: 1.0 / links_a.min(links_b), share }
    };
    scene.links.iter().filter(|(a, b)| !scene.fixed[*a] || !scene.fixed[*b]).map(spring).collect()
}

/// Neighbours in the sorted order, seen from afar as one body.
#[derive(Clone, Copy)]
struct Clump {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x: f32,
    y: f32,
    room: f32,
}

impl Clump {
    fn around(x: &[f32], y: &[f32], room: &[f32]) -> Self {
        let far = f32::INFINITY;
        let mut all = Self { x0: far, y0: far, x1: -far, y1: -far, x: 0.0, y: 0.0, room: 0.0 };
        for ((x, y), room) in x.iter().zip(y).zip(room) {
            (all.x0, all.x1) = (all.x0.min(*x), all.x1.max(*x));
            (all.y0, all.y1) = (all.y0.min(*y), all.y1.max(*y));
            all.x += x * room;
            all.y += y * room;
            all.room += room;
        }
        (all.x, all.y) = (all.x / all.room, all.y / all.room);
        all
    }

    /// True when the way to `other` is more than half its width.
    fn sees_as_one(&self, other: &Self) -> bool {
        let dx = (other.x0 - self.x1).max(self.x0 - other.x1).max(0.0);
        let dy = (other.y0 - self.y1).max(self.y0 - other.y1).max(0.0);
        let wide = (other.x1 - other.x0).max(other.y1 - other.y0);
        wide * wide < 4.0 * (dx * dx + dy * dy)
    }
}

/// Adds up how hard every body is pushed by all others. Far clumps count as
/// one body each, which is within a hundredth of the full sum.
struct Crowd {
    order: Vec<usize>,
    clump: usize,
    room: Vec<f32>,
    sorted: Points,
    seen: Points,
    /// In the sorted order.
    push_x: Vec<f32>,
    push_y: Vec<f32>,
}

impl Crowd {
    fn new(room: Vec<f32>) -> Self {
        let count = room.len();
        Self {
            order: (0..count).collect(),
            clump: ((count as f32).sqrt() / 3.0).max(8.0) as usize,
            room,
            sorted: Points::default(),
            seen: Points::default(),
            push_x: vec![0.0; count],
            push_y: vec![0.0; count],
        }
    }

    /// Cuts the plane into upright strips and each strip into clumps.
    fn sort(&mut self, x: &[f32], y: &[f32]) {
        let clumps = self.order.len().div_ceil(self.clump);
        let strip = (clumps as f32).sqrt().ceil() as usize * self.clump;
        self.order.sort_unstable_by(|a, b| x[*a].total_cmp(&x[*b]).then(a.cmp(b)));
        for strip in self.order.chunks_mut(strip.max(1)) {
            strip.sort_unstable_by(|a, b| y[*a].total_cmp(&y[*b]).then(a.cmp(b)));
        }
    }

    fn push(&mut self, x: &[f32], y: &[f32]) {
        self.sorted.clear();
        self.sorted.x.extend(self.order.iter().map(|i| x[*i]));
        self.sorted.y.extend(self.order.iter().map(|i| y[*i]));
        self.sorted.weight.extend(self.order.iter().map(|i| self.room[*i]));

        let count = self.order.len();
        let ranges = (0..count).step_by(self.clump).map(|from| from..(from + self.clump).min(count));
        let clumps: Vec<_> = ranges
            .map(|at| {
                let Points { x, y, weight } = &self.sorted;
                (Clump::around(&x[at.clone()], &y[at.clone()], &weight[at.clone()]), at)
            })
            .collect();
        for (here, at) in &clumps {
            self.seen.clear();
            for (there, range) in &clumps {
                if here.sees_as_one(there) {
                    self.seen.add(there.x, there.y, there.room);
                } else {
                    self.seen.extend(&self.sorted, range.clone());
                }
            }
            let (x, y) = (&self.sorted.x[at.clone()], &self.sorted.y[at.clone()]);
            ffi::push(&self.seen, x, y, SOFT, &mut self.push_x[at.clone()], &mut self.push_y[at.clone()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::{self, Dice};

    #[test]
    fn far_clumps_barely_change_the_sum() {
        let mut dice = Dice::new(12);
        for (count, spread) in [(5, 3.0), (300, 20.0), (1500, 60.0), (1500, 1e6)] {
            let x: Vec<f32> = (0..count).map(|_| dice.around(spread) as f32).collect();
            let y: Vec<f32> = (0..count).map(|_| dice.around(spread) as f32).collect();
            let room: Vec<f32> = (0..count).map(|_| 0.2 + dice.roll() as f32 * 3.0).collect();
            let mut crowd = Crowd::new(room.clone());
            crowd.sort(&x, &y);
            crowd.push(&x, &y);
            let all = Points { x: x.clone(), y: y.clone(), weight: room };
            let (mut off, mut size) = (0.0, 0.0);
            for (at, &i) in crowd.order.iter().enumerate() {
                let (right, down, _) = reference::push(&all, x[i], y[i], SOFT);
                off += (crowd.push_x[at] - right).powi(2) + (crowd.push_y[at] - down).powi(2);
                size += right * right + down * down;
            }
            assert!(off < size * 1e-4, "{count} bodies are off by {}", (off / size).sqrt());
        }
    }
}
