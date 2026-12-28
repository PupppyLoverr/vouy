//! Numbers for a whole picture, and the places that differ most with a guess at the reason.

use std::collections::HashMap;

use vds_doc::NodeId;

use super::{Area, NEAR, Part, Picture, Pixel, distance, luma};

const CELL: usize = 8;
/// Places that are looked at before the largest ones are chosen.
const MAX_PLACES: usize = 400;
/// How far a layer is looked for around its place, in pixels.
const REACH: i32 = 16;
/// Pixels looked at to learn the colours of a place.
const SAMPLES: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    /// Every pixel is the same.
    pub exact: bool,
    /// Shares from 0 to 1.
    pub identical: f64,
    pub near: f64,
    /// Middle of the largest channel differences, 0 to 255.
    pub mean: f64,
    /// Likeness of light and dark in small blocks (SSIM), 1 is the same.
    pub structure: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hint {
    /// The design draws nothing where the original has a colour.
    Nothing(Pixel),
    /// The layer lies this many pixels too far right and down.
    Shifted(NodeId, i32, i32),
    /// The colour is the first and should be the second.
    Color(Pixel, Pixel),
    /// The original has something that the design lacks.
    Missing(Pixel),
    /// The design has something that the original lacks.
    Extra(Pixel),
    /// An edge of the layer lies in another place.
    Edge(NodeId),
    Text(NodeId),
    Shape,
    /// The same thing, with edges that another program smoothed.
    Smoothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub area: Area,
    /// Middle difference in the area, 0 to 255.
    pub mean: f64,
    /// Share of all the difference.
    pub share: f64,
    /// Layers that lie there, the front one first.
    pub layers: Vec<NodeId>,
    pub hint: Hint,
}

pub fn score(original: &Picture, made: &Picture, area: &Area) -> Score {
    let (mut same, mut near, mut sum) = (0_u64, 0_u64, 0_u64);
    for y in area.y0..area.y1 {
        for (a, b) in original.row(y, area).iter().zip(made.row(y, area)) {
            let d = distance(*a, *b);
            same += u64::from(d == 0);
            near += u64::from(d <= NEAR);
            sum += u64::from(d);
        }
    }
    let count = area.size().max(1) as f64;
    Score {
        exact: same == area.size() as u64,
        identical: same as f64 / count,
        near: near as f64 / count,
        mean: sum as f64 / count,
        structure: structure(original, made, area),
    }
}

/// Mean SSIM of the brightness over blocks of 8 by 8 that overlap by half.
fn structure(original: &Picture, made: &Picture, area: &Area) -> f64 {
    let starts = |from: usize, to: usize| -> Vec<usize> {
        let last = to.saturating_sub(CELL).max(from);
        let mut all: Vec<usize> = (from..=last).step_by(CELL / 2).collect();
        if all.last() != Some(&last) {
            all.push(last);
        }
        all
    };
    let columns = starts(area.x0, area.x1);
    let (mut total, mut blocks) = (0., 0_u64);
    for y in starts(area.y0, area.y1) {
        for &x in &columns {
            let (mut n, mut a, mut b, mut aa, mut bb, mut ab) = (0_u64, 0_u64, 0_u64, 0_u64, 0_u64, 0_u64);
            let part = Area { x0: x, y0: y, x1: (x + CELL).min(area.x1), y1: (y + CELL).min(area.y1) };
            for row in part.y0..part.y1 {
                for (p, q) in original.row(row, &part).iter().zip(made.row(row, &part)) {
                    let (p, q) = (u64::from(luma(*p)), u64::from(luma(*q)));
                    (n, a, b, aa, bb, ab) = (n + 1, a + p, b + q, aa + p * p, bb + q * q, ab + p * q);
                }
            }
            let n = n as f64;
            let (ma, mb) = (a as f64 / n, b as f64 / n);
            let (va, vb, cov) = (aa as f64 / n - ma * ma, bb as f64 / n - mb * mb, ab as f64 / n - ma * mb);
            let (c1, c2) = (6.5025, 58.5225);
            total += ((2. * ma * mb + c1) * (2. * cov + c2)) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            blocks += 1;
        }
    }
    (total / blocks.max(1) as f64).clamp(0., 1.)
}

#[derive(Clone, Copy)]
struct Place {
    area: Area,
    sum: u64,
    cells: usize,
}

/// Neighbouring cells of 8 by 8 pixels with differences from `least` to `most`, as boxes around the differing pixels.
fn places(original: &Picture, made: &Picture, area: &Area, least: u8, most: u8) -> Vec<Place> {
    let (cw, ch) = (area.w().div_ceil(CELL), area.h().div_ceil(CELL));
    let mut cells: Vec<Option<Place>> = vec![None; cw * ch];
    for y in area.y0..area.y1 {
        for (i, (a, b)) in original.row(y, area).iter().zip(made.row(y, area)).enumerate() {
            let d = distance(*a, *b);
            if d < least || d > most {
                continue;
            }
            let x = area.x0 + i;
            let one = Area { x0: x, y0: y, x1: x + 1, y1: y + 1 };
            let cell = &mut cells[(y - area.y0) / CELL * cw + i / CELL];
            *cell = Some(match cell {
                Some(c) => Place { area: c.area.joined(&one), sum: c.sum + u64::from(d), cells: 1 },
                None => Place { area: one, sum: u64::from(d), cells: 1 },
            });
        }
    }
    let mut out = Vec::new();
    let mut open = Vec::new();
    for start in 0..cells.len() {
        let Some(mut found) = cells[start].take() else { continue };
        open.push(start);
        while let Some(at) = open.pop() {
            let (x, y) = (at % cw, at / cw);
            for ny in y.saturating_sub(1)..(y + 2).min(ch) {
                for nx in x.saturating_sub(1)..(x + 2).min(cw) {
                    if let Some(c) = cells[ny * cw + nx].take() {
                        found = Place { area: found.area.joined(&c.area), sum: found.sum + c.sum, cells: found.cells + 1 };
                        open.push(ny * cw + nx);
                    }
                }
            }
        }
        out.push(found);
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.sum));
    out.truncate(MAX_PLACES);
    out
}

/// Joins places whose boxes cover each other for the most part.
fn merged(mut all: Vec<Place>) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    while let Some(mut one) = all.pop() {
        loop {
            let near = |o: &Place| one.area.overlap(&o.area) * 2 > one.area.size().min(o.area.size());
            let Some(i) = all.iter().position(near) else { break };
            let o = all.swap_remove(i);
            one = Place { area: one.area.joined(&o.area), sum: one.sum + o.sum, cells: one.cells + o.cells };
        }
        match out.iter_mut().find(|o| one.area.overlap(&o.area) * 2 > one.area.size().min(o.area.size())) {
            Some(o) => *o = Place { area: o.area.joined(&one.area), sum: o.sum + one.sum, cells: o.cells + one.cells },
            None => out.push(one),
        }
    }
    out
}

/// The `count` places in `area` that differ most. `parts` starts with the frame itself.
pub fn regions(original: &Picture, made: &Picture, area: &Area, parts: &[Part], count: usize) -> Vec<Region> {
    let strong = merged(places(original, made, area, NEAR + 1, 255));
    let faint = merged(places(original, made, area, 1, NEAR));
    let mut all: Vec<Place> = strong.clone();
    // Around strong differences there always are faint ones.
    let beside = |p: &Place| strong.iter().any(|s| s.area.grown(CELL, made.w, made.h).overlap(&p.area) * 2 > p.area.size());
    all.extend(faint.into_iter().filter(|p| !beside(p)));
    all.sort_by_key(|p| std::cmp::Reverse(p.sum));
    let total: u64 = {
        let row = |y| original.row(y, area).iter().zip(made.row(y, area)).map(|(a, b)| u64::from(distance(*a, *b))).sum::<u64>();
        (area.y0..area.y1).map(row).sum()
    };
    let mut moves = HashMap::new();
    let mut out: Vec<Region> = Vec::new();
    for p in all.iter().take(count * 4) {
        let near = layers_at(parts, &p.area, made);
        let hint = hint(original, made, p, parts, &mut moves);
        // The edges of one layer that moved are one finding.
        if let Hint::Shifted(..) = &hint
            && let Some(old) = out.iter_mut().find(|r| r.hint == hint)
        {
            let size = old.area.size() as f64 * old.mean + p.sum as f64;
            old.area = old.area.joined(&p.area);
            old.mean = size / old.area.size() as f64;
            old.share += p.sum as f64 / total.max(1) as f64;
            continue;
        }
        out.push(Region { area: p.area, mean: p.sum as f64 / p.area.size() as f64, share: p.sum as f64 / total.max(1) as f64, layers: near, hint });
    }
    out.sort_by(|a, b| b.share.total_cmp(&a.share));
    out.truncate(count);
    out
}

fn part_area(p: &Part, made: &Picture) -> Option<Area> {
    Area::around(&p.rect, made.w, made.h)
}

/// Layers in the area from front to back. Frames that only hold others count when nothing else is there.
fn layers_at(parts: &[Part], area: &Area, made: &Picture) -> Vec<NodeId> {
    let there = |p: &&Part| part_area(p, made).is_some_and(|a| a.overlap(area) > 0);
    let mut out: Vec<NodeId> = parts.iter().skip(1).rev().filter(|p| !p.holds).filter(there).map(|p| p.id).take(5).collect();
    if out.is_empty() {
        out = parts.iter().rev().filter(there).map(|p| p.id).take(2).collect();
    }
    out
}

/// The most common colour of an area and the share of pixels that are close to it.
pub(super) fn common(p: &Picture, area: &Area) -> (Pixel, f64) {
    let step = (area.size() / SAMPLES).max(1) | 1;
    let mut counts: HashMap<Pixel, u32> = HashMap::new();
    let pixels = || (0..area.size()).step_by(step).map(|i| p.at(area.x0 + i % area.w(), area.y0 + i / area.w()));
    pixels().for_each(|c| *counts.entry(c).or_default() += 1);
    let top = counts.iter().max_by_key(|(c, n)| (**n, **c)).map_or([0; 4], |(c, _)| *c);
    let (near, all) = pixels().fold((0, 0), |(near, all), c| (near + u64::from(distance(c, top) <= 6), all + 1));
    (top, near as f64 / all.max(1) as f64)
}

fn hint(original: &Picture, made: &Picture, place: &Place, parts: &[Part], moves: &mut HashMap<NodeId, Option<(i32, i32)>>) -> Hint {
    let area = &place.area;
    let ((is, is_share), (should, should_share)) = (common(made, area), common(original, area));
    if is[3] == 0 && should[3] > 0 && is_share > 0.9 {
        return Hint::Nothing(should);
    }
    // Everything but the frame itself, small layers first.
    let mut near: Vec<(&Part, Area)> = parts
        .iter()
        .skip(1)
        .filter_map(|p| Some((p, part_area(p, made)?)))
        .filter(|(_, a)| a.grown(REACH as usize, made.w, made.h).overlap(area) * 10 >= area.size() * 9)
        .collect();
    near.sort_by_key(|(_, a)| a.size());
    let mut moved = None;
    for (p, a) in near.iter().take(6) {
        if let Some(by) = moves.entry(p.id).or_insert_with(|| shift(original, made, a)) {
            // A parent that moved explains what is in it.
            if moved.is_none_or(|(_, first)| first == *by) {
                moved = Some((p.id, *by));
            }
        }
    }
    if let Some((id, (x, y))) = moved {
        return Hint::Shifted(id, -x, -y);
    }
    let same_place = |a: &Area| {
        let both = a.overlap(area) as f64;
        both / (a.size() + area.size()) as f64 > 0.35
    };
    let covered = near.iter().find(|(_, a)| same_place(a));
    let (flat, should_flat) = (is_share > 0.97, should_share > 0.97);
    if flat && should_flat {
        if covered.is_none() && parts.first().and_then(|p| part_area(p, made)).is_none_or(|a| !same_place(&a)) {
            let beside = beside(made, area);
            if let Some((p, _)) = near.first().filter(|_| beside.iter().any(|c| distance(*c, should) <= 2)) {
                return Hint::Edge(p.id);
            }
            if beside.iter().all(|c| distance(*c, is) <= 2) {
                return Hint::Missing(should);
            }
        }
        return Hint::Color(is, should);
    }
    if flat && covered.is_none_or(|(p, _)| p.holds) {
        return Hint::Missing(strongest(original, area, is));
    }
    if should_flat {
        return Hint::Extra(strongest(made, area, should));
    }
    if let Some((is, should)) = swapped(original, made, area) {
        return Hint::Color(is, should);
    }
    if place.sum < 8 * area.size() as u64 && structure(original, made, area) > 0.97 {
        return Hint::Smoothing;
    }
    let text = near.iter().filter(|(p, a)| p.text && a.overlap(area) > 0).max_by_key(|(_, a)| a.overlap(area));
    text.map_or(Hint::Shape, |(p, _)| Hint::Text(p.id))
}

/// Colours of the design right outside the four sides.
fn beside(made: &Picture, a: &Area) -> Vec<Pixel> {
    let (x, y) = ((a.x0 + a.x1) / 2, (a.y0 + a.y1) / 2);
    let mut out = Vec::new();
    if a.x0 >= 2 {
        out.push(made.at(a.x0 - 2, y));
    }
    if a.y0 >= 2 {
        out.push(made.at(x, a.y0 - 2));
    }
    if a.x1 + 1 < made.w {
        out.push(made.at(a.x1 + 1, y));
    }
    if a.y1 + 1 < made.h {
        out.push(made.at(x, a.y1 + 1));
    }
    out
}

/// The colour in the area that is furthest from its background.
fn strongest(p: &Picture, area: &Area, ground: Pixel) -> Pixel {
    let step = (area.size() / SAMPLES).max(1) | 1;
    let pixels = (0..area.size()).step_by(step).map(|i| p.at(area.x0 + i % area.w(), area.y0 + i / area.w()));
    pixels.max_by_key(|c| distance(*c, ground)).unwrap_or(ground)
}

/// One colour that is another one in the original, in much of what differs.
fn swapped(original: &Picture, made: &Picture, area: &Area) -> Option<(Pixel, Pixel)> {
    let step = (area.size() / SAMPLES).max(1) | 1;
    let mut counts: HashMap<(Pixel, Pixel), u32> = HashMap::new();
    let mut all = 0_u32;
    for i in (0..area.size()).step_by(step) {
        let (x, y) = (area.x0 + i % area.w(), area.y0 + i / area.w());
        let pair = (made.at(x, y), original.at(x, y));
        if distance(pair.0, pair.1) > 0 {
            *counts.entry(pair).or_default() += 1;
            all += 1;
        }
    }
    let (pair, count) = counts.iter().max_by_key(|(p, n)| (**n, **p))?;
    let back = counts.get(&(pair.1, pair.0)).copied().unwrap_or(0);
    (*count * 5 >= all * 2 && back * 5 < *count).then_some(*pair)
}

/// How far to move what the design has in `layer` so that it looks like the original there.
pub(super) fn shift(original: &Picture, made: &Picture, layer: &Area) -> Option<(i32, i32)> {
    let area = layer.grown(6, made.w, made.h);
    let from = area.grown(REACH as usize, made.w, made.h);
    let plane = |p: &Picture, a: &Area| -> Vec<u8> { (a.y0..a.y1).flat_map(|y| p.row(y, a).iter().map(|c| luma(*c))).collect() };
    let (want, have) = (plane(original, &area), plane(made, &from));
    let sum = |dx: i32, dy: i32, step: usize| -> u64 {
        let mut sum = 0;
        for y in (0..area.h()).step_by(step) {
            let from_y = ((area.y0 + y) as i32 - dy).clamp(from.y0 as i32, from.y1 as i32 - 1) as usize - from.y0;
            for x in (y % step..area.w()).step_by(step) {
                let from_x = ((area.x0 + x) as i32 - dx).clamp(from.x0 as i32, from.x1 as i32 - 1) as usize - from.x0;
                sum += u64::from(want[y * area.w() + x].abs_diff(have[from_y * from.w() + from_x]));
            }
        }
        sum
    };
    let now = sum(0, 0, 1);
    if now == 0 {
        return None;
    }
    let step = (1..=9).step_by(2).find(|s| area.size() / (s * s) <= 12_000).unwrap_or(9);
    let all = (-REACH..=REACH).flat_map(|y| (-REACH..=REACH).map(move |x| (x, y)));
    let mut best: Vec<(u64, i32, i32, i32)> = all.map(|(x, y)| (sum(x, y, step), x * x + y * y, x, y)).collect();
    best.sort_unstable();
    let (left, _, x, y) = best.iter().take(4).map(|(_, far, x, y)| (sum(*x, *y, 1), *far, *x, *y)).min()?;
    ((x, y) != (0, 0) && x.abs().max(y.abs()) < REACH && left * 5 < now * 2).then_some((x, y))
}
