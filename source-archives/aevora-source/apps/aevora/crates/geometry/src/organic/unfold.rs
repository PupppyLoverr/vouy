use std::ops::Range;

/// How far apart two linked bodies should be, in units of the usual body.
const HOP: f32 = 1.2;
const ROUNDS: usize = 100;
const LANDMARKS: usize = 20;

/// One body that the whole group measures its distance to.
struct Landmark {
    at: usize,
    /// One over the number of links to each body, and zero for itself.
    closeness: Vec<f32>,
}

/// Opens up a tangled group. Every body moves to where its distances to its
/// neighbours and to a few landmarks fit the number of links between them.
/// Bodies in a group can only be reached from each other.
pub fn unfold(group: Range<usize>, near: &[Vec<usize>], fixed: &[bool], x: &mut [f32], y: &mut [f32]) {
    if group.len() < 4 {
        return;
    }
    let first = group.start;
    let near = &near[group.clone()];
    let fixed = &fixed[group.clone()];
    let (x, y) = (&mut x[group.clone()], &mut y[group]);
    let landmarks = landmarks(near, first);
    let links: Vec<(usize, usize)> =
        (0..near.len()).flat_map(|a| near[a].iter().map(move |b| (a, *b - first))).filter(|(a, b)| a < b).collect();

    let mut weight: Vec<f32> = near.iter().map(|near| near.len() as f32).collect();
    for mark in &landmarks {
        weight.iter_mut().zip(&mark.closeness).for_each(|(weight, closeness)| *weight += closeness);
        weight[mark.at] += mark.closeness.iter().sum::<f32>();
    }
    let (mut to_x, mut to_y) = (vec![0.0; x.len()], vec![0.0; y.len()]);
    for _ in 0..ROUNDS {
        to_x.fill(0.0);
        to_y.fill(0.0);
        for Landmark { at, closeness } in &landmarks {
            let (mark_x, mark_y) = (x[*at], y[*at]);
            let (mut back_x, mut back_y) = (0.0, 0.0);
            for i in 0..closeness.len() {
                let (dx, dy, closeness) = (x[i] - mark_x, y[i] - mark_y, closeness[i]);
                let stretch = HOP / (dx * dx + dy * dy + 1e-12).sqrt();
                to_x[i] += closeness * mark_x + dx * stretch;
                to_y[i] += closeness * mark_y + dy * stretch;
                back_x += closeness * x[i] - dx * stretch;
                back_y += closeness * y[i] - dy * stretch;
            }
            to_x[*at] += back_x;
            to_y[*at] += back_y;
        }
        for &(a, b) in &links {
            let (dx, dy) = (x[a] - x[b], y[a] - y[b]);
            let stretch = HOP / (dx * dx + dy * dy + 1e-12).sqrt();
            to_x[a] += x[b] + dx * stretch;
            to_y[a] += y[b] + dy * stretch;
            to_x[b] += x[a] - dx * stretch;
            to_y[b] += y[a] - dy * stretch;
        }
        for i in (0..x.len()).filter(|i| !fixed[*i]) {
            x[i] = to_x[i] / weight[i];
            y[i] = to_y[i] / weight[i];
        }
    }
}

/// Picks bodies that are as many links apart as possible.
fn landmarks(near: &[Vec<usize>], first: usize) -> Vec<Landmark> {
    let mut lonely = vec![u32::MAX; near.len()];
    let mut landmarks = Vec::new();
    let mut at = 0;
    while landmarks.len() < LANDMARKS && lonely[at] > 0 {
        let hops = hops(near, first, at);
        lonely.iter_mut().zip(&hops).for_each(|(lonely, hops)| *lonely = (*lonely).min(*hops));
        let closeness = hops.iter().map(|hops| if *hops == 0 { 0.0 } else { 1.0 / *hops as f32 }).collect();
        landmarks.push(Landmark { at, closeness });
        at = (0..near.len()).rev().max_by_key(|i| lonely[*i]).unwrap_or(0);
    }
    landmarks
}

fn hops(near: &[Vec<usize>], first: usize, from: usize) -> Vec<u32> {
    let mut hops = vec![u32::MAX; near.len()];
    hops[from] = 0;
    let mut queue = vec![from];
    let mut next = 0;
    while let Some(&i) = queue.get(next) {
        next += 1;
        for j in near[i].iter().map(|j| *j - first) {
            if hops[j] == u32::MAX {
                hops[j] = hops[i] + 1;
                queue.push(j);
            }
        }
    }
    hops
}
