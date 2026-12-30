//! Turns an icon of one colour on a plain ground into outlines.

use std::collections::HashMap;

use vds_doc::{FillRule, Path, PathCmd, Vec2};

use super::pixels::{Bounds, Pixels, diff, mix, parts, share};

/// Larger marks are drawings, which stay pictures.
const MAX_SIDE: i32 = 160;

pub struct Traced {
    /// The part of the picture that the outlines lie in.
    pub bounds: Bounds,
    pub color: u32,
    /// In pixels from the top left of `bounds`.
    pub paths: Vec<Path>,
}

/// Nothing when the mark has several colours or lies on something that is not plain.
pub fn trace(p: &Pixels, mark: &Bounds) -> Option<Traced> {
    if mark.max() > MAX_SIDE || mark.min() < 2 {
        return None;
    }
    let b = mark.grown(1);
    let all = p.bounds();
    if !all.holds(&b) {
        return None;
    }
    let ring = (b.x0..b.x1).flat_map(|x| [(x, b.y0), (x, b.y1 - 1)]).chain((b.y0..b.y1).flat_map(|y| [(b.x0, y), (b.x1 - 1, y)]));
    let ring: Vec<u32> = ring.map(|(x, y)| p.px[p.index(x, y)]).collect();
    let mut seen: HashMap<u32, usize> = HashMap::new();
    ring.iter().for_each(|c| *seen.entry(*c).or_default() += 1);
    let back = seen.into_iter().max_by_key(|(c, n)| (*n, *c))?.0;
    if ring.iter().filter(|c| diff(**c, back) <= 4).count() * 10 < ring.len() * 9 {
        return None;
    }
    let pixels: Vec<u32> = (b.y0..b.y1).flat_map(|y| (b.x0..b.x1).map(move |x| (x, y))).map(|(x, y)| p.px[p.index(x, y)]).collect();
    let far = |c: u32| parts(c).iter().zip(parts(back)).map(|(a, b)| (a - b).abs()).sum::<i32>();
    let color = pixels.iter().copied().max_by_key(|c| (far(*c), *c))?;
    if diff(color, back) < 24 {
        return None;
    }
    let cover: Vec<f32> = pixels.iter().map(|c| share(*c, back, color)).collect();
    let fits = pixels.iter().zip(&cover).filter(|(c, t)| diff(mix(back, color, **t), **c) <= 16).count();
    if fits * 100 < pixels.len() * 97 {
        return None;
    }
    let paths = outlines(&cover, b.w() as usize, b.h() as usize);
    (!paths.is_empty()).then_some(Traced { bounds: b, color, paths })
}

/// Marching squares at half coverage between the middles of the pixels.
fn outlines(cover: &[f32], w: usize, h: usize) -> Vec<Path> {
    let at = |x: i32, y: i32| if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { 0. } else { cover[y as usize * w + x as usize] };
    // An edge of the grid: the cell corner it starts at, and whether it runs down.
    type Edge = (i32, i32, bool);
    let point = |e: Edge| {
        let (x, y, down) = e;
        let (a, b) = (at(x, y), if down { at(x, y + 1) } else { at(x + 1, y) });
        let t = if (b - a).abs() < 1e-6 { 0.5 } else { ((0.5 - a) / (b - a)).clamp(0., 1.) };
        if down { Vec2::new(x as f32 + 0.5, y as f32 + 0.5 + t) } else { Vec2::new(x as f32 + 0.5 + t, y as f32 + 0.5) }
    };
    // Each piece runs with the inside on its right.
    let mut next: HashMap<Edge, Edge> = HashMap::new();
    for y in -1..h as i32 {
        for x in -1..w as i32 {
            let inside = [at(x, y) >= 0.5, at(x + 1, y) >= 0.5, at(x + 1, y + 1) >= 0.5, at(x, y + 1) >= 0.5];
            let (top, right, bottom, left): (Edge, Edge, Edge, Edge) = ((x, y, false), (x + 1, y, true), (x, y + 1, false), (x, y, true));
            let pieces: &[(Edge, Edge)] = &match inside {
                [true, false, false, false] => [(top, left), (top, top)],
                [false, true, false, false] => [(right, top), (top, top)],
                [false, false, true, false] => [(bottom, right), (top, top)],
                [false, false, false, true] => [(left, bottom), (top, top)],
                [true, true, false, false] => [(right, left), (top, top)],
                [false, true, true, false] => [(bottom, top), (top, top)],
                [false, false, true, true] => [(left, right), (top, top)],
                [true, false, false, true] => [(top, bottom), (top, top)],
                [false, true, true, true] => [(left, top), (top, top)],
                [true, false, true, true] => [(top, right), (top, top)],
                [true, true, false, true] => [(right, bottom), (top, top)],
                [true, true, true, false] => [(bottom, left), (top, top)],
                [true, false, true, false] => [(top, left), (bottom, right)],
                [false, true, false, true] => [(right, top), (left, bottom)],
                _ => [(top, top), (top, top)],
            };
            next.extend(pieces.iter().filter(|(a, b)| a != b).copied());
        }
    }
    let mut starts: Vec<Edge> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut paths = Vec::new();
    for start in starts {
        let mut ring = Vec::new();
        let mut here = start;
        while let Some(to) = next.remove(&here) {
            ring.push(point(here));
            here = to;
        }
        if ring.len() < 3 {
            continue;
        }
        let ring = simpler(&ring);
        let mut cmds = vec![PathCmd::MoveTo(ring[0])];
        cmds.extend(ring[1..].iter().map(|p| PathCmd::LineTo(*p)));
        cmds.push(PathCmd::Close);
        paths.push(Path { cmds, fill_rule: FillRule::EvenOdd });
    }
    // One path, so that rings inside rings leave holes.
    let cmds: Vec<PathCmd> = paths.into_iter().flat_map(|p| p.cmds).collect();
    if cmds.is_empty() { Vec::new() } else { vec![Path { cmds, fill_rule: FillRule::EvenOdd }] }
}

/// Leaves out points that lie on the line between their neighbours.
fn simpler(ring: &[Vec2]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::new();
    for (i, p) in ring.iter().enumerate() {
        let before = out.last().copied().unwrap_or(ring[ring.len() - 1]);
        let after = ring[(i + 1) % ring.len()];
        let (dx, dy) = (after.x - before.x, after.y - before.y);
        let off = ((p.x - before.x) * dy - (p.y - before.y) * dx).abs() / dx.hypot(dy).max(1e-6);
        if off > 0.06 {
            out.push(*p);
        }
    }
    if out.len() < 3 { ring.to_vec() } else { out }
}
