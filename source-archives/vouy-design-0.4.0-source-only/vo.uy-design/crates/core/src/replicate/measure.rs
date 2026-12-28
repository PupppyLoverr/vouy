//! Finds the areas, texts, icons and photos of a picture.

use std::collections::{HashMap, HashSet};

use super::pixels::{Bounds, Group, Groups, NONE, Pixels, diff, groups, mix, pack, parts, share};
use super::shadow::{self, Shadow as Soft, Sides};
use super::source::Picture;
use super::words;

pub use super::shadow::Shadow;
pub use super::words::Text;

/// The largest areas are looked at first, so that a noisy picture stays quick.
const MAX_CANDIDATES: usize = 6000;
const MAX_AREAS: usize = 1500;
const MAX_MARKS: usize = 40_000;
const MAX_BORDER: i32 = 8;
const MAX_STOPS: usize = 8;
/// Part of a square that its rounded corner leaves out.
const CORNER: f32 = 1. - std::f32::consts::FRAC_PI_4;

#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Solid(u32),
    /// Runs along `angle` in degrees, 0 to the right and 90 down, from corner to corner.
    Linear {
        angle: f32,
        stops: Vec<(f32, u32)>,
    },
    /// Runs from `center`, a place in the box from 0 to 1, to the ellipse with these radii in pixels.
    Radial {
        center: (f32, f32),
        radius: (f32, f32),
        stops: Vec<(f32, u32)>,
    },
}

#[derive(Clone, Debug)]
pub struct Area {
    pub bounds: Bounds,
    pub fill: Fill,
    /// Top left, top right, bottom right, bottom left.
    pub radii: [f32; 4],
    pub border: Option<(i32, u32)>,
    pub shadow: Option<Shadow>,
    /// A second shadow, when two lie on each other.
    pub under: Option<Shadow>,
    pub parent: Option<usize>,
    /// Pixels that have exactly this fill.
    pub count: u32,
    soft: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionKind {
    Photo,
    Icon,
}

#[derive(Clone, Debug)]
pub struct Region {
    pub kind: RegionKind,
    pub bounds: Bounds,
    pub color: u32,
    pub radius: f32,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Measured {
    pub w: u32,
    pub h: u32,
    pub scale: u32,
    pub scale_from: &'static str,
    pub background: Fill,
    /// Colours and the part of the picture that has exactly this colour.
    pub palette: Vec<(u32, f32)>,
    /// Parents come before what is in them, and what is behind comes first.
    pub areas: Vec<Area>,
    pub texts: Vec<Text>,
    pub regions: Vec<Region>,
    pub notes: Vec<String>,
}

impl Fill {
    /// The colour at a pixel of `b`.
    pub fn at(&self, b: &Bounds, x: i32, y: i32) -> u32 {
        let (t, stops) = match self {
            Fill::Solid(c) => return *c,
            Fill::Linear { angle, stops } => {
                let (dx, dy) = direction(*angle);
                let (lo, hi) = span(b, dx, dy);
                (((x as f32 + 0.5) * dx + (y as f32 + 0.5) * dy - lo) / (hi - lo).max(1e-3), stops)
            }
            Fill::Radial { center, radius, stops } => {
                let dx = (x as f32 + 0.5 - b.x0 as f32 - center.0 * b.w() as f32) / radius.0.max(1e-3);
                let dy = (y as f32 + 0.5 - b.y0 as f32 - center.1 * b.h() as f32) / radius.1.max(1e-3);
                (dx.hypot(dy), stops)
            }
        };
        let t = t.clamp(0., 1.);
        let after = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len() - 1);
        let (a, b) = (stops[after.saturating_sub(1)], stops[after]);
        if b.0 <= a.0 { b.1 } else { mix(a.1, b.1, (t - a.0) / (b.0 - a.0)) }
    }
}

fn direction(angle: f32) -> (f32, f32) {
    match angle {
        0. => (1., 0.),
        90. => (0., 1.),
        180. => (-1., 0.),
        270. => (0., -1.),
        a => (a.to_radians().cos(), a.to_radians().sin()),
    }
}

/// Where a gradient in this direction starts and ends so that it reaches the corners.
pub fn span(b: &Bounds, dx: f32, dy: f32) -> (f32, f32) {
    let at = |x: i32, y: i32| x as f32 * dx + y as f32 * dy;
    let all = [at(b.x0, b.y0), at(b.x1, b.y0), at(b.x0, b.y1), at(b.x1, b.y1)];
    (all.into_iter().fold(f32::MAX, f32::min), all.into_iter().fold(f32::MIN, f32::max))
}

pub fn measure(picture: &Picture) -> Measured {
    let p = Pixels::new(&picture.image);
    let near = if picture.lossy { 5 } else { 2 };
    let soft = groups(p.w, p.h, false, |_| true, |a, b| diff(p.px[a], p.px[b]) <= near);
    let exact = if picture.lossy { None } else { Some(groups(p.w, p.h, false, |_| true, |a, b| p.px[a] == p.px[b])) };
    let mut notes = Vec::new();
    if picture.lossy {
        notes.push("This file format changes colors and edges a little. Boxes and colors are close but not exact, and faint cards can be missing. A PNG gives exact ones.".to_string());
    }
    let mut areas = candidates(&p, &soft, exact.as_ref(), picture.lossy);
    let background = backdrop(&p, &mut areas);
    clean(&p, &mut areas, &background);
    if picture.lossy {
        without_fringes(&mut areas);
    }
    if areas.len() > MAX_AREAS {
        areas.truncate(MAX_AREAS);
        nest(&mut areas);
        notes.push(format!("Only the {MAX_AREAS} largest areas are listed."));
    }
    shadows(&p, &mut areas, &background);

    let mut texts = Vec::new();
    let mut regions = Vec::new();
    for round in 0..5 {
        let view = View::paint(&p, &areas, &background);
        let marks = marks(&p, &view, &soft, &areas, if picture.lossy { 40 } else { 3 });
        if marks.all.len() > MAX_MARKS {
            notes.push("The picture has too many small parts to find texts and icons in it.".into());
            break;
        }
        let found = words::find(&p, &view, &marks, &areas);
        let mut drop: HashSet<usize> = found.letters.into_iter().collect();
        texts = found.texts;
        regions = rest(&p, &marks, &found.used, &areas);
        if picture.lossy {
            let edge = |r: &Region| areas.iter().any(|a| a.bounds.grown(3).holds(&r.bounds) && r.bounds.grown(3).holds(&a.bounds));
            regions.retain(|r| r.bounds.min() > 3 && !edge(r));
        }
        for (i, a) in areas.iter().enumerate() {
            let sliver = a.bounds.min() <= 3 && a.bounds.h() >= a.bounds.w() && a.border.is_none();
            let within = a.parent.is_some_and(|k| drop.contains(&k));
            if within || sliver && texts.iter().any(|t| t.bounds.grown(2).holds(&a.bounds)) {
                drop.insert(i);
            }
        }
        let photos: Vec<Bounds> = regions.iter().filter(|r| r.kind == RegionKind::Photo).map(|r| r.bounds).collect();
        for (i, a) in areas.iter().enumerate() {
            let plain = a.border.is_none() && a.radii.iter().all(|r| *r < 3.);
            let labelled = texts.iter().any(|t| a.bounds.holds(&t.bounds) && a.bounds.h() < t.bounds.h() * 6);
            // A large part of what looks like a photo is a panel of its own, such as a cell of a calendar.
            let panel = |f: &Bounds| a.bounds.min() >= 64 && a.bounds.size() * 4 >= f.size() && matches!(a.fill, Fill::Solid(_));
            if photos.iter().any(|f| f.holds(&a.bounds) && *f != a.bounds && !panel(f)) && (plain || a.bounds.min() < 14) && !labelled {
                drop.insert(i);
            }
        }
        if drop.is_empty() || round == 4 {
            break;
        }
        let mut i = 0;
        areas.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
        nest(&mut areas);
    }
    let over_photo = |b: &Bounds, regions: &[Region], areas: &[Area]| {
        regions.iter().filter(|r| r.kind == RegionKind::Photo && r.bounds.holds(b) && r.bounds != *b).any(|r| {
            let own = home(areas, b);
            !own.is_some_and(|a| r.bounds.holds(&areas[a].bounds) && r.bounds != areas[a].bounds)
        })
    };
    texts.retain(|t| !over_photo(&t.bounds, &regions, &areas));
    let all = regions.clone();
    regions.retain(|r| !over_photo(&r.bounds, &all, &areas));
    let palette = palette(&p);
    let (scale, scale_from) = guess_scale(&p, &areas, &texts);
    Measured { w: p.w as u32, h: p.h as u32, scale, scale_from, background, palette, areas, texts, regions, notes }
}

fn palette(p: &Pixels) -> Vec<(u32, f32)> {
    let mut count: HashMap<u32, u32> = HashMap::new();
    let mut last = (p.px[0], 0_u32);
    for c in &p.px {
        if *c == last.0 {
            last.1 += 1;
        } else {
            *count.entry(last.0).or_default() += last.1;
            last = (*c, 1);
        }
    }
    *count.entry(last.0).or_default() += last.1;
    let mut all: Vec<(u32, u32)> = count.into_iter().collect();
    all.sort_unstable_by_key(|(c, n)| (u32::MAX - n, *c));
    let total = p.px.len() as f32;
    all.into_iter().take(16).map(|(c, n)| (c, n as f32 / total)).filter(|(_, s)| *s >= 0.0005).collect()
}

fn guess_scale(p: &Pixels, areas: &[Area], texts: &[Text]) -> (u32, &'static str) {
    const TRIPLE: [usize; 10] = [1080, 1125, 1170, 1179, 1206, 1242, 1260, 1284, 1290, 1320];
    const DOUBLE: [usize; 12] = [640, 750, 780, 786, 828, 1536, 1640, 1668, 2048, 2880, 3024, 3456];
    let tall = p.h as f32 > p.w as f32 * 1.5;
    let mut sizes: Vec<f32> = texts.iter().map(|t| t.size).collect();
    sizes.sort_by(f32::total_cmp);
    let middle = sizes.get(sizes.len() / 2).copied();
    if tall && TRIPLE.contains(&p.w) && middle.is_none_or(|m| m > 28.) {
        return (3, "width");
    }
    if DOUBLE.contains(&p.w) && middle.is_none_or(|m| m > 20.) {
        return (2, "width");
    }
    let hair = areas.iter().filter_map(|a| a.border.map(|b| b.0).or((a.bounds.min() <= 4 && a.bounds.max() >= 40).then(|| a.bounds.min()))).min();
    match (hair, middle) {
        (Some(1), _) => (1, "lines"),
        (Some(n @ 2..=3), Some(m)) if m > 10.5 * n as f32 => (n as u32, "lines and text sizes"),
        (_, Some(m)) if m >= 36. => (3, "text sizes"),
        (_, Some(m)) if m >= 23. => (2, "text sizes"),
        (_, Some(_)) => (1, "text sizes"),
        _ => (1, "nothing clear"),
    }
}

fn candidates(p: &Pixels, soft: &Groups, exact: Option<&Groups>, lossy: bool) -> Vec<Area> {
    let mut out = Vec::new();
    let mut blended = HashSet::new();
    let mut members: Vec<u32> = (0..soft.all.len() as u32).filter(|i| big(&soft.all[*i as usize]) && soft.all[*i as usize].count >= 200).collect();
    members.sort_unstable_by_key(|i| u32::MAX - soft.all[*i as usize].count);
    members.truncate(MAX_CANDIDATES);
    for i in &members {
        let g = &soft.all[*i as usize];
        if g.bounds.min() < 6 {
            continue;
        }
        let noise = |f: &Fill| matches!(f, Fill::Linear { stops, .. } if lossy && stops.iter().all(|s| diff(s.1, stops[0].1) < 10));
        if let Some(fill) = gradient(p, soft, *i, g.bounds, lossy).filter(|f| !noise(f))
            && let Some(mut area) = shaped(p, soft, *i, g, fill, false)
        {
            area.soft = *i;
            blended.insert(*i);
            out.push(area);
        }
    }
    let of = exact.unwrap_or(soft);
    let mut order: Vec<u32> = (0..of.all.len() as u32).filter(|i| big(&of.all[*i as usize])).collect();
    order.sort_unstable_by_key(|i| u32::MAX - of.all[*i as usize].count);
    order.truncate(MAX_CANDIDATES);
    for i in order {
        let g = &of.all[i as usize];
        let around = soft.of[g.first as usize];
        if blended.contains(&around) || is_band(p, g) {
            continue;
        }
        let color = if lossy { common(p, of, i, g) } else { p.px[g.first as usize] };
        if let Some(mut area) = shaped(p, of, i, g, Fill::Solid(color), true) {
            area.soft = around;
            out.push(area);
        }
    }
    out
}

fn big(g: &Group) -> bool {
    let b = g.bounds;
    if b.min() <= 3 { b.max() >= 24 && i64::from(g.count) * 10 >= b.size() * 6 } else { g.count >= 12 }
}

/// A step of a gradient has nearly the same colour on two opposite sides, one darker and one lighter.
fn is_band(p: &Pixels, g: &Group) -> bool {
    let b = g.bounds;
    if b.min() > 24 {
        return false;
    }
    let c = p.px[g.first as usize];
    let (cx, cy) = ((b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2);
    [((b.x0 - 1, cy), (b.x1, cy)), ((cx, b.y0 - 1), (cx, b.y1))].iter().any(|(one, two)| match (p.at(one.0, one.1), p.at(two.0, two.1)) {
        // Thin lines beside something: a step of a soft shadow.
        (Some(a), Some(z)) if b.min() <= 3 && a != z && c != a && c != z && (diff(a, c) <= 3 || diff(z, c) <= 3) => true,
        (Some(a), Some(z)) => {
            let light = |c: u32| parts(c).iter().sum::<i32>();
            (light(a) - light(c)) * (light(c) - light(z)) > 0 && diff(a, c) <= 3 && diff(z, c) <= 3
        }
        _ => false,
    })
}

/// The most common colour of a group.
fn common(p: &Pixels, of: &Groups, id: u32, g: &Group) -> u32 {
    let mut seen: HashMap<u32, u32> = HashMap::new();
    let step = ((f64::from(g.bounds.w()) * f64::from(g.bounds.h()) / 20_000.).sqrt().floor() as usize).max(1);
    for y in (g.bounds.y0..g.bounds.y1).step_by(step) {
        for x in (g.bounds.x0..g.bounds.x1).step_by(step) {
            let i = p.index(x, y);
            if of.of[i] == id {
                *seen.entry(p.px[i]).or_default() += 1;
            }
        }
    }
    seen.into_iter().max_by_key(|(c, n)| (*n, *c)).map_or(p.px[g.first as usize], |(c, _)| c)
}

/// Where a pixel is, and its colour.
type Point = (f32, f32, [f32; 3]);

/// A straight gradient that explains the pixels of a soft group.
fn gradient(p: &Pixels, of: &Groups, id: u32, b: Bounds, lossy: bool) -> Option<Fill> {
    let step = ((b.size() as f64 / 12_000.).sqrt().floor() as usize).max(1);
    let mut points: Vec<Point> = Vec::new();
    let mut seen: HashMap<u32, u32> = HashMap::new();
    for y in (b.y0..b.y1).step_by(step) {
        for x in (b.x0..b.x1).step_by(step) {
            let i = p.index(x, y);
            if of.of[i] == id {
                points.push((x as f32 + 0.5, y as f32 + 0.5, parts(p.px[i]).map(|v| v as f32)));
                *seen.entry(p.px[i]).or_default() += 1;
            }
        }
    }
    let n = points.len() as f32;
    if n < 40. || seen.len() < 4 || seen.values().max().is_some_and(|m| *m as f32 > n * 0.5) {
        return None;
    }
    let range = |c: usize| {
        let all = points.iter().map(|q| q.2[c]);
        all.clone().fold(f32::MIN, f32::max) - all.fold(f32::MAX, f32::min)
    };
    let widest = (0..3).map(range).fold(0., f32::max);
    if widest < if lossy { 14. } else { 4. } {
        return None;
    }
    let mean = |f: &dyn Fn(&Point) -> f32| points.iter().map(f).sum::<f32>() / n;
    let (mx, my) = (mean(&|q| q.0), mean(&|q| q.1));
    let mc: [f32; 3] = std::array::from_fn(|c| mean(&|q| q.2[c]));
    let (sxx, syy, sxy) = (mean(&|q| (q.0 - mx).powi(2)), mean(&|q| (q.1 - my).powi(2)), mean(&|q| (q.0 - mx) * (q.1 - my)));
    let det = (sxx * syy - sxy * sxy).max(1e-6);
    let slopes: [(f32, f32); 3] = std::array::from_fn(|c| {
        let (sxc, syc) = (mean(&|q| (q.0 - mx) * (q.2[c] - mc[c])), mean(&|q| (q.1 - my) * (q.2[c] - mc[c])));
        ((sxc * syy - syc * sxy) / det, (syc * sxx - sxc * sxy) / det)
    });
    let steep = slopes.into_iter().max_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))?;
    let mut plane = steep.1.atan2(steep.0).to_degrees();
    if plane <= -90. {
        plane += 180.;
    } else if plane > 90. {
        plane -= 180.;
    }
    for whole in [0., 90., -90.] {
        if (plane - whole).abs() < 0.8 {
            plane = whole;
        }
    }
    if plane == -90. {
        plane = 90.;
    }
    let limit = if lossy { 4. } else { 1.1 };
    for angle in [plane, 0., 90.] {
        let (dx, dy) = direction(angle);
        let (lo, hi) = span(&b, dx, dy);
        let at = |x: f32, y: f32| (x * dx + y * dy - lo) / (hi - lo).max(1e-3);
        // A single slope gives the colours at both ends more exactly than its steps do.
        let ends: [[f32; 3]; 2] = [0., 1.].map(|t| {
            let along = lo + t * (hi - lo) - (mx * dx + my * dy);
            std::array::from_fn(|c| mc[c] + (slopes[c].0 * dx + slopes[c].1 * dy) * along)
        });
        let miss = |f: &dyn Fn(f32) -> [f32; 3]| {
            let all = points.iter().map(|q| {
                let m = f(at(q.0, q.1));
                (0..3).map(|c| (m[c] - q.2[c]).abs()).fold(0., f32::max)
            });
            let mut all: Vec<f32> = all.collect();
            all.sort_by(f32::total_cmp);
            (all.iter().sum::<f32>() / n, all[(all.len() * 97 / 100).min(all.len() - 1)])
        };
        let (even, most) = miss(&|t| std::array::from_fn(|c| ends[0][c] + (ends[1][c] - ends[0][c]) * t));
        if even <= limit && most <= limit * 2. {
            return Some(Fill::Linear { angle, stops: vec![(0., pack(ends[0])), (1., pack(ends[1]))] });
        }
        const BINS: usize = 128;
        let mut bins = vec![([0_f32; 3], 0_f32); BINS + 1];
        for q in &points {
            let bin = &mut bins[(at(q.0, q.1).clamp(0., 1.) * BINS as f32).round() as usize];
            (0..3).for_each(|c| bin.0[c] += q.2[c]);
            bin.1 += 1.;
        }
        let known: Vec<(f32, [f32; 3])> =
            bins.iter().enumerate().filter(|(_, b)| b.1 > 0.).map(|(i, b)| (i as f32 / BINS as f32, b.0.map(|v| v / b.1))).collect();
        let stops = simplify(&known, limit * 1.5);
        if stops.len() < 2 || stops.len() > MAX_STOPS {
            continue;
        }
        let line = |t: f32| {
            let after = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len() - 1);
            let (a, z) = (stops[after.saturating_sub(1)], stops[after]);
            let part = if z.0 > a.0 { ((t - a.0) / (z.0 - a.0)).clamp(0., 1.) } else { 0. };
            std::array::from_fn(|c| a.1[c] + (z.1[c] - a.1[c]) * part)
        };
        let (even, most) = miss(&line);
        if even <= limit * 1.2 && most <= limit * 3. {
            return Some(Fill::Linear { angle, stops: stops.iter().map(|(t, c)| (*t, pack(*c))).collect() });
        }
    }
    // Only a strong one that fills much of its box, so that soft edges and shadows are not taken for it.
    let filled = points.len() * step * step * 2 >= b.size() as usize;
    if widest >= 30. && filled && b.min() >= 24 { radial(&points, &b, limit) } else { None }
}

/// A round gradient that explains the points. The centre is searched for, as a circle and as an ellipse of the box.
fn radial(points: &[Point], b: &Bounds, limit: f32) -> Option<Fill> {
    const BINS: usize = 96;
    if points.len() < 200 {
        return None;
    }
    let (w, h) = (b.w() as f32, b.h() as f32);
    let few: Vec<&Point> = points.iter().step_by((points.len() / 1500).max(1)).collect();
    let reach = |cx: f32, cy: f32, k: f32| (cx.max(w - cx)).hypot((cy.max(h - cy)) * k);
    let away = |q: &Point, cx: f32, cy: f32, k: f32| (q.0 - b.x0 as f32 - cx).hypot((q.1 - b.y0 as f32 - cy) * k);
    // How much the colours at one distance differ from each other.
    let spread = |cx: f32, cy: f32, k: f32| {
        let max = reach(cx, cy, k);
        let mut bins = [([0_f32; 3], [0_f32; 3], 0_f32); BINS + 1];
        for q in &few {
            let bin = &mut bins[((away(q, cx, cy, k) / max).clamp(0., 1.) * BINS as f32) as usize];
            for c in 0..3 {
                bin.0[c] += q.2[c];
                bin.1[c] += q.2[c] * q.2[c];
            }
            bin.2 += 1.;
        }
        bins.iter().filter(|b| b.2 > 0.).map(|b| (0..3).map(|c| b.1[c] - b.0[c] * b.0[c] / b.2).sum::<f32>()).sum::<f32>() / few.len() as f32
    };
    let mut best = (f32::MAX, 0.5, 0.5, 1.);
    let shapes = if (w - h).abs() < 2. { vec![1.] } else { vec![1., w / h] };
    for &k in &shapes {
        for i in 0..=10 {
            for j in 0..=10 {
                let (x, y) = (i as f32 / 10., j as f32 / 10.);
                let miss = spread(x * w, y * h, k);
                if miss < best.0 {
                    best = (miss, x, y, k);
                }
            }
        }
    }
    for step in [0.04, 0.02, 0.01, 0.005] {
        for _ in 0..4 {
            let now = best;
            for (dx, dy) in [(step, 0.), (-step, 0.), (0., step), (0., -step)] {
                let (x, y) = (now.1 + dx, now.2 + dy);
                let miss = spread(x * w, y * h, now.3);
                if miss < best.0 {
                    best = (miss, x, y, now.3);
                }
            }
            if best.0 >= now.0 {
                break;
            }
        }
    }
    let (spread_left, x, y, k) = best;
    if spread_left > limit * limit * 12. {
        return None;
    }
    let (cx, cy) = (x * w, y * h);
    // Distances count up to the furthest pixel that has the gradient.
    let max = points.iter().map(|q| away(q, cx, cy, k)).fold(1., f32::max);
    let mut bins = vec![([0_f32; 3], 0_f32); BINS + 1];
    for q in points {
        let bin = &mut bins[((away(q, cx, cy, k) / max).clamp(0., 1.) * BINS as f32).round() as usize];
        (0..3).for_each(|c| bin.0[c] += q.2[c]);
        bin.1 += 1.;
    }
    let known: Vec<(f32, [f32; 3])> = bins.iter().enumerate().filter(|(_, b)| b.1 > 0.).map(|(i, b)| (i as f32 / BINS as f32, b.0.map(|v| v / b.1))).collect();
    let stops = simplify(&known, limit * 1.5);
    if stops.len() < 2 || stops.len() > MAX_STOPS {
        return None;
    }
    let off = points.iter().map(|q| {
        let t = away(q, cx, cy, k) / max;
        let after = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len() - 1);
        let (a, z) = (stops[after.saturating_sub(1)], stops[after]);
        let part = if z.0 > a.0 { ((t - a.0) / (z.0 - a.0)).clamp(0., 1.) } else { 0. };
        (0..3).map(|c| (a.1[c] + (z.1[c] - a.1[c]) * part - q.2[c]).abs()).fold(0., f32::max)
    });
    let mut off: Vec<f32> = off.collect();
    off.sort_by(f32::total_cmp);
    let even = off.iter().sum::<f32>() / off.len() as f32;
    let most = off[(off.len() * 97 / 100).min(off.len() - 1)];
    (even <= limit * 1.3 && most <= limit * 3.).then(|| Fill::Radial {
        center: (x, y),
        radius: (max, max / k),
        stops: stops.iter().map(|(t, c)| (*t, pack(*c))).collect(),
    })
}

/// Keeps the points between which straight lines stay within `limit`.
fn simplify(all: &[(f32, [f32; 3])], limit: f32) -> Vec<(f32, [f32; 3])> {
    let (Some(first), Some(last)) = (all.first(), all.last()) else { return Vec::new() };
    let mut keep = vec![0, all.len() - 1];
    let mut open = vec![(0, all.len() - 1)];
    while let Some((a, z)) = open.pop() {
        let far = |i: usize| {
            let t = (all[i].0 - all[a].0) / (all[z].0 - all[a].0).max(1e-6);
            (0..3).map(|c| (all[a].1[c] + (all[z].1[c] - all[a].1[c]) * t - all[i].1[c]).abs()).fold(0., f32::max)
        };
        if let Some(worst) = (a + 1..z).max_by(|i, j| far(*i).total_cmp(&far(*j)))
            && far(worst) > limit
        {
            keep.push(worst);
            open.extend([(a, worst), (worst, z)]);
        }
    }
    keep.sort_unstable();
    keep.dedup();
    let mut out: Vec<_> = keep.into_iter().map(|i| all[i]).collect();
    if first.0 > 0.
        && let Some(o) = out.first_mut()
    {
        o.0 = 0.;
    }
    if last.0 < 1.
        && let Some(o) = out.last_mut()
    {
        o.0 = 1.;
    }
    out
}

/// The group as a rectangle with round corners and a border, when it looks like one.
fn shaped(p: &Pixels, of: &Groups, id: u32, g: &Group, fill: Fill, solid: bool) -> Option<Area> {
    let inner = g.bounds;
    let mine = |x: i32, y: i32| of.of[p.index(x, y)] == id;
    let plain = |bounds, radii| Area { bounds, fill: fill.clone(), radii, border: None, shadow: None, under: None, parent: None, count: g.count, soft: 0 };
    let border = if inner.min() >= 6 { border(p, &inner, &fill) } else { None };
    let bounds = if border.is_some() { inner } else { extended(p, &inner, &fill) };
    let filled = i64::from(g.count) as f32 / inner.size().max(1) as f32;

    // Straight sides. Something may lie over a part of them.
    let along = |n: i32| (n / 200).max(1) as usize;
    let part = |from: i32, to: i32, hit: &dyn Fn(i32) -> bool| {
        let cut = (to - from) / 3;
        let all: Vec<i32> = (from + cut..to - cut).step_by(along(to - from)).collect();
        all.iter().filter(|v| hit(**v)).count() as f32 / all.len().max(1) as f32
    };
    let sides = [
        part(inner.x0, inner.x1, &|x| mine(x, inner.y0)),
        part(inner.y0, inner.y1, &|y| mine(inner.x1 - 1, y)),
        part(inner.x0, inner.x1, &|x| mine(x, inner.y1 - 1)),
        part(inner.y0, inner.y1, &|y| mine(inner.x0, y)),
    ];
    let straight = sides.iter().filter(|s| **s >= 0.5).count();
    let whole = p.bounds().size();
    if bounds.min() <= 3 {
        return (straight == 4).then(|| plain(bounds, [0.; 4]));
    }
    let corners: [Option<f32>; 4] = std::array::from_fn(|i| corner(p, &bounds, &fill, border.map(|b| b.1), i, &mine));
    let good: Vec<f32> = corners.iter().flatten().copied().collect();
    let round = good.len() == 4 && good.iter().all(|r| *r > bounds.min() as f32 * 0.4);
    if (straight >= 3 || round) && good.len() >= 3 {
        let mut sorted = good.clone();
        sorted.sort_by(f32::total_cmp);
        let middle = sorted[sorted.len() / 2];
        let even = sorted[sorted.len() - 1] - sorted[0] <= 1.;
        let near = sorted.iter().sum::<f32>() / sorted.len() as f32;
        let mut radii = corners.map(|c| if even { near } else { c.unwrap_or(middle) });
        let half = bounds.min() as f32 / 2.;
        for r in &mut radii {
            if *r > half - 0.7 {
                *r = half;
            } else if (*r - r.round()).abs() < 0.4 {
                *r = r.round();
            } else {
                *r = (*r * 2.).round() / 2.;
            }
        }
        // A thin ring is a border without an area, unless something fills it.
        if solid && filled < 0.06 && good.iter().any(|r| *r > 1.) {
            return None;
        }
        let mut area = plain(bounds, radii);
        if let Some((width, color)) = border {
            area.bounds = inner.grown(width);
            let outside = |i: usize| {
                let b = &area.bounds;
                let (x, y) = [(b.x0, b.y0), (b.x1 - 1, b.y0), (b.x1 - 1, b.y1 - 1), (b.x0, b.y1 - 1)][i];
                p.at(x, y).is_some_and(|c| diff(c, color) > 2)
            };
            area.radii = std::array::from_fn(|i| if radii[i] > 0.5 || outside(i) { radii[i] + width as f32 } else { 0. });
            area.border = border;
        }
        return Some(area);
    }
    // A large backdrop that others cover in part.
    let large = inner.size() * 12 >= whole && filled >= 0.5 || inner.size() * 2 >= whole && filled >= 0.25;
    (large && straight >= 2).then(|| plain(inner, [0.; 4]))
}

/// Colours along the middle of a side, `d` pixels outside: top, right, bottom, left.
fn beside(p: &Pixels, b: &Bounds, side: usize, d: i32) -> Vec<u32> {
    let (from, to) = if side == 0 || side == 2 { (b.x0, b.x1) } else { (b.y0, b.y1) };
    let cut = (to - from) * 3 / 10;
    let (from, to) = (from + cut, (to - cut).max(from + cut + 1));
    let step = ((to - from) / 60).max(1) as usize;
    (from..to)
        .step_by(step)
        .filter_map(|v| match side {
            0 => p.at(v, b.y0 - d),
            1 => p.at(b.x1 - 1 + d, v),
            2 => p.at(v, b.y1 - 1 + d),
            _ => p.at(b.x0 - d, v),
        })
        .collect()
}

/// The colour that most of a line has.
fn mostly(line: &[u32], least: f32) -> Option<u32> {
    let mut best = (0, 0);
    let mut seen: Vec<(u32, usize)> = Vec::new();
    for c in line {
        match seen.iter_mut().find(|s| s.0 == *c) {
            Some(s) => s.1 += 1,
            None => seen.push((*c, 1)),
        }
    }
    for (c, n) in seen {
        if n > best.1 {
            best = (c, n);
        }
    }
    (best.1 > 0 && best.1 as f32 >= line.len() as f32 * least).then_some(best.0)
}

fn border(p: &Pixels, inner: &Bounds, fill: &Fill) -> Option<(i32, u32)> {
    let mut found: Option<(i32, u32)> = None;
    let mut outs = [0; 4];
    let mut unclear = false;
    for side in 0..4 {
        let line = beside(p, inner, side, 1);
        let color = mostly(&line, 0.8)?;
        let mut width = 1;
        while width <= MAX_BORDER && mostly(&beside(p, inner, side, width + 1), 0.8).is_some_and(|c| diff(c, color) <= 1) {
            width += 1;
        }
        let out = mostly(&beside(p, inner, side, width + 1), 0.6)?;
        let further = mostly(&beside(p, inner, side, width + 2), 0.6).unwrap_or(out);
        let (cx, cy) = ((inner.x0 + inner.x1) / 2, (inner.y0 + inner.y1) / 2);
        let (x, y) = [(cx, inner.y0), (inner.x1 - 1, cy), (cx, inner.y1 - 1), (inner.x0, cy)][side];
        let own = fill.at(inner, x, y);
        if width > MAX_BORDER || diff(color, own) < 2 || diff(color, out) < 2 {
            return None;
        }
        outs[side] = out;
        unclear |= diff(color, out) < 2 * diff(out, further) + 2;
        // The soft edge of a small circle looks like a border.
        if line.len() < 12 && share(color, out, own) > 0.8 && diff(mix(out, own, share(color, out, own)), color) <= 4 {
            return None;
        }
        match found {
            Some((w, c)) if w != width || diff(c, color) > 1 => return None,
            _ => found = Some((width, color)),
        }
    }
    // A shadow that is moved down is not equally dark on all sides, so an even line in front of it is a border.
    let moved = diff(outs[0], outs[2]) >= 2 || diff(outs[1], outs[3]) >= 2;
    found.filter(|_| !unclear || moved)
}

/// Adds the soft line at an edge between two pixels to the side that has more of it.
fn extended(p: &Pixels, b: &Bounds, fill: &Fill) -> Bounds {
    let grows = |side: usize| {
        let (one, two) = (beside(p, b, side, 1), beside(p, b, side, 2));
        let part = |i: usize| {
            let (c, out) = (one[i], two[i]);
            let (cx, cy) = ((b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2);
            let (x, y) = [(cx, b.y0), (b.x1 - 1, cy), (cx, b.y1 - 1), (b.x0, cy)][side];
            let own = fill.at(b, x, y);
            let t = share(c, out, own);
            (diff(own, out) >= 6 && diff(mix(out, own, t), c) <= 5).then_some(t)
        };
        let n = one.len().min(two.len());
        if n == 0 {
            return false;
        }
        let mut all: Vec<f32> = (n / 3..n - n / 3).filter_map(part).collect();
        all.sort_by(f32::total_cmp);
        all.len() * 2 >= n - n / 3 - n / 3 && all[all.len() / 2] >= 0.5
    };
    let by: [i32; 4] = std::array::from_fn(|side| i32::from(grows(side)));
    Bounds { x0: b.x0 - by[3], y0: b.y0 - by[0], x1: b.x1 + by[1], y1: b.y1 + by[2] }
}

/// The radius of a corner from the part of it that is missing, or nothing when it has another shape.
fn corner(p: &Pixels, b: &Bounds, fill: &Fill, border: Option<u32>, which: usize, mine: &dyn Fn(i32, i32) -> bool) -> Option<f32> {
    let (right, low) = (which == 1 || which == 2, which >= 2);
    let half = (b.w().min(b.h()) + 1) / 2;
    let place = |k: i32, d: i32| (if right { b.x1 - 1 - d } else { b.x0 + d }, if low { b.y1 - 1 - k } else { b.y0 + k });
    let beyond = {
        let (x, y) = place(-1, -1);
        p.at(x, y).or_else(|| p.at(place(0, 0).0, place(0, 0).1))
    }?;
    let back = border.unwrap_or(beyond);
    let mut missing: Vec<f32> = Vec::new();
    for k in 0..half {
        // From the edge inwards until the fill starts.
        let mut row: Vec<f32> = Vec::new();
        for d in 0..half {
            let (x, y) = place(k, d);
            let c = p.at(x, y)?;
            if mine(x, y) {
                break;
            }
            let own = fill.at(b, x, y);
            row.push(if diff(own, back) < 2 { 0. } else { share(c, back, own) });
        }
        let mut gone = row.len() as f32 - row.iter().sum::<f32>();
        if border.is_some() {
            // Beyond the border is what lies outside, which can look like the fill.
            gone = 0.;
            let mut last = 1.;
            for t in row.iter().rev() {
                last = if *t < 0.3 || *t > last { 0. } else { *t };
                gone += 1. - last;
            }
        }
        missing.push(gone);
        if k > 0 && gone < 0.04 && missing[missing.len() - 2] < 0.04 {
            break;
        }
    }
    let sum: f32 = missing.iter().sum();
    if sum < 0.3 {
        return Some(0.);
    }
    let r = (sum / CORNER).sqrt();
    if r > half as f32 + 1.5 {
        return None;
    }
    let mut worst = 0_f32;
    let mut total = 0_f32;
    for (k, gone) in missing.iter().enumerate() {
        // The mean over the height of the row.
        let due = (0..4).map(|i| (r - k as f32 - (i as f32 + 0.5) / 4.).max(0.)).map(|dy| r - (r * r - dy * dy).max(0.).sqrt()).sum::<f32>() / 4.;
        worst = worst.max((due.min(half as f32) - gone).abs());
        total += (due.min(half as f32) - gone).abs();
    }
    (worst <= 1.6 + r * 0.06 && total / missing.len() as f32 <= 0.6 + r * 0.01).then_some(r)
}

/// The fill of the whole picture: its largest plain area that reaches an edge.
fn backdrop(p: &Pixels, areas: &mut Vec<Area>) -> Fill {
    let all = p.bounds();
    let open = |b: &Bounds| b.x0 == 0 || b.y0 == 0 || b.x1 == all.x1 || b.y1 == all.y1;
    let order = |a: &Area| (a.bounds.size() * 10 >= all.size() * 9, a.count);
    let best = areas.iter().filter(|a| open(&a.bounds) && a.border.is_none()).max_by_key(|a| order(a)).map(|a| (a.bounds, a.fill.clone()));
    match best {
        Some((b, fill)) if b == all || matches!(fill, Fill::Solid(_)) => {
            areas.retain(|a| a.bounds != all);
            fill
        }
        _ => {
            areas.retain(|a| a.bounds != all);
            Fill::Solid(palette(p).first().map_or(p.px[0], |c| c.0))
        }
    }
}

/// Large ones first, without those that only repeat what is behind them.
fn clean(p: &Pixels, areas: &mut Vec<Area>, background: &Fill) {
    let rings: Vec<(Bounds, i32, u32)> = areas.iter().filter_map(|a| a.border.map(|(w, c)| (a.bounds, w, c))).collect();
    areas.retain(|a| {
        let Fill::Solid(c) = a.fill else { return true };
        !rings.iter().any(|(outer, w, color)| diff(c, *color) <= 1 && a.border.is_none() && outer.holds(&a.bounds) && !outer.grown(-w).holds(&a.bounds))
    });
    areas.sort_by_key(|a| (-a.bounds.size(), a.bounds.y0, a.bounds.x0));
    let mut kept: Vec<Area> = Vec::new();
    for a in areas.drain(..) {
        if kept.iter().any(|k| k.bounds == a.bounds) {
            continue;
        }
        let around = kept.iter().rposition(|k| k.bounds.holds(&a.bounds));
        let same = match around {
            Some(k) => kept[k].fill == a.fill,
            None => *background == a.fill,
        };
        // A card may have the colour of the page and only a shadow around it.
        let back = match around.map(|k| &kept[k].fill).unwrap_or(background) {
            Fill::Solid(c) => Some(*c),
            _ => None,
        };
        let room = around.map_or(p.bounds(), |k| kept[k].bounds);
        let raised = same && back.is_some_and(|c| a.bounds.min() >= 16 && shadow::sides(p, &a.bounds, c, &room).is_some());
        if same && a.border.is_none() && !raised {
            continue;
        }
        kept.push(a);
    }
    *areas = kept;
    nest(areas);
}

/// JPEG leaves lines beside edges and spots in letters that are not in the design.
fn without_fringes(areas: &mut Vec<Area>) {
    let all: Vec<Bounds> = areas.iter().filter(|a| a.bounds.min() > 3).map(|a| a.bounds).collect();
    areas.retain(|a| {
        let b = a.bounds;
        let flat = b.w() > b.h();
        let beside = |o: &Bounds| {
            let (far, longer) = if flat {
                ((b.y0 - o.y0).abs().min((b.y1 - o.y1).abs()), b.w() < o.w() && o.x0 <= b.x0 && b.x1 <= o.x1)
            } else {
                ((b.x0 - o.x0).abs().min((b.x1 - o.x1).abs()), b.h() < o.h() && o.y0 <= b.y0 && b.y1 <= o.y1)
            };
            longer && far <= 4
        };
        if b.min() <= 3 { !all.iter().any(beside) } else { b.min() >= 8 || a.border.is_some() }
    });
    nest(areas);
}

/// Sets the parents again. Areas are sorted by size, so the last one that holds another is the closest.
fn nest(areas: &mut [Area]) {
    for i in 0..areas.len() {
        let b = areas[i].bounds;
        areas[i].parent = (0..i).rev().find(|j| areas[*j].bounds.holds(&b));
    }
}

/// The smallest area around `b`.
pub fn home(areas: &[Area], b: &Bounds) -> Option<usize> {
    areas.iter().rposition(|a| a.bounds.holds(b))
}

/// One shadow, and a second one below it.
type Pair = (Soft, Option<Soft>);
/// An area that casts a shadow: its box, shadows, what is behind, and the area around it.
type Cast = (Bounds, Soft, Option<Soft>, u32, Option<usize>);

fn shadows(p: &Pixels, areas: &mut Vec<Area>, background: &Fill) {
    let mut known: HashMap<(Sides, i32, i32), Option<Pair>> = HashMap::new();
    for i in 0..areas.len() {
        let a = &areas[i];
        if a.bounds.min() < 12 {
            continue;
        }
        let (fill, room) = a.parent.map_or((background, p.bounds()), |k| (&areas[k].fill, areas[k].bounds));
        let Fill::Solid(back) = *fill else { continue };
        let Some((sides, deepest)) = shadow::sides(p, &a.bounds, back, &room) else { continue };
        let b = a.bounds;
        if known.len() > 150 {
            break;
        }
        let found = *known.entry((sides.clone(), b.w(), b.h())).or_insert_with(|| shadow::fit(&sides, &b, back, deepest));
        areas[i].shadow = found.map(|f| f.0);
        areas[i].under = found.and_then(|f| f.1);
    }
    // Steps of a shadow can look like lines and rings.
    let soft: Vec<Cast> = areas
        .iter()
        .filter_map(|a| {
            let fill = a.parent.map_or(background, |k| &areas[k].fill);
            let Fill::Solid(back) = fill else { return None };
            a.shadow.map(|s| (a.bounds, s, a.under, *back, a.parent))
        })
        .collect();
    let step = |a: &Area| {
        let Fill::Solid(c) = a.fill else { return false };
        a.border.is_none()
            && a.shadow.is_none()
            && soft.iter().any(|(b, s, under, back, parent)| {
                let wide = under.as_ref().unwrap_or(s);
                let (x, y) = ((a.bounds.x0 + a.bounds.x1) / 2, (a.bounds.y0 + a.bounds.y1) / 2);
                let (x, y) = if a.bounds.holds(b) { (x, a.bounds.y0) } else { (x, y) };
                let beside = !b.holds(&a.bounds) && b.grown((wide.blur * 1.6 + wide.x.abs().max(wide.y.abs())) as i32 + 2).touches(&a.bounds);
                *parent == a.parent && beside && diff(c, *back) > 0 && {
                    let below = under.map_or(*back, |u| mix(*back, u.color, u.at(b, x, y).clamp(0., 1.)));
                    diff(mix(below, s.color, s.at(b, x, y).clamp(0., 1.)), c) <= 4
                }
            })
    };
    let drop: Vec<bool> = areas.iter().map(step).collect();
    let mut drop = drop.into_iter();
    areas.retain(|_| drop.next() != Some(true));
    nest(areas);
}

/// The picture as the areas alone would look.
pub struct View {
    pub px: Vec<u32>,
    pub owner: Vec<u32>,
    /// Edges and shadows, where small differences say nothing.
    pub vague: Vec<bool>,
}

impl View {
    fn paint(p: &Pixels, areas: &[Area], background: &Fill) -> Self {
        let all = p.bounds();
        let mut v = View { px: Vec::with_capacity(p.px.len()), owner: vec![NONE; p.px.len()], vague: vec![false; p.px.len()] };
        for y in 0..all.y1 {
            for x in 0..all.x1 {
                v.px.push(background.at(&all, x, y));
            }
        }
        for (i, a) in areas.iter().enumerate() {
            let b = a.bounds;
            for s in a.shadow.iter().chain(&a.under) {
                let reach = (s.blur * 1.6 + s.x.abs().max(s.y.abs())).ceil() as i32 + 1;
                let o = b.grown(reach);
                for y in o.y0.max(0)..o.y1.min(all.y1) {
                    for x in o.x0.max(0)..o.x1.min(all.x1) {
                        if x >= b.x0 && x < b.x1 && y >= b.y0 && y < b.y1 && a.radii == [0.; 4] {
                            continue;
                        }
                        let at = p.index(x, y);
                        v.px[at] = mix(v.px[at], s.color, s.at(&b, x, y).clamp(0., 1.));
                        v.vague[at] = true;
                    }
                }
            }
            let width = a.border.map_or(0, |b| b.0);
            for y in b.y0.max(0)..b.y1.min(all.y1) {
                for x in b.x0.max(0)..b.x1.min(all.x1) {
                    let at = p.index(x, y);
                    let out = a.cover(x, y);
                    if out <= 0. {
                        v.vague[at] = true;
                        continue;
                    }
                    let edge = (x - b.x0).min(b.x1 - 1 - x).min(y - b.y0).min(b.y1 - 1 - y);
                    let ring = a.border.filter(|_| edge < width || a.depth(x, y) < width as f32);
                    let color = ring.map_or_else(|| a.fill.at(&b, x, y), |r| r.1);
                    v.px[at] = if out >= 1. { color } else { mix(v.px[at], color, out) };
                    v.owner[at] = i as u32;
                    v.vague[at] = a.in_corner(x, y) && (a.depth(x, y) - width as f32).abs() < 1.6 || a.in_corner(x, y) && a.depth(x, y) < 1.6;
                }
            }
        }
        v
    }
}

impl Area {
    fn in_corner(&self, x: i32, y: i32) -> bool {
        self.corner_of(x, y).is_some()
    }

    fn corner_of(&self, x: i32, y: i32) -> Option<(f32, f32, f32)> {
        let b = &self.bounds;
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let (left, top) = (px < (b.x0 + b.x1) as f32 / 2., py < (b.y0 + b.y1) as f32 / 2.);
        let r = self.radii[match (left, top) {
            (true, true) => 0,
            (false, true) => 1,
            (false, false) => 2,
            (true, false) => 3,
        }];
        let dx = if left { b.x0 as f32 + r - px } else { px - (b.x1 as f32 - r) };
        let dy = if top { b.y0 as f32 + r - py } else { py - (b.y1 as f32 - r) };
        (r > 0. && dx > 0. && dy > 0.).then_some((r, dx, dy))
    }

    /// How far inside the outline a pixel is.
    fn depth(&self, x: i32, y: i32) -> f32 {
        let b = &self.bounds;
        match self.corner_of(x, y) {
            Some((r, dx, dy)) => r - dx.hypot(dy),
            None => (x - b.x0).min(b.x1 - 1 - x).min(y - b.y0).min(b.y1 - 1 - y) as f32 + 0.5,
        }
    }

    fn cover(&self, x: i32, y: i32) -> f32 {
        if self.in_corner(x, y) { (self.depth(x, y) + 0.5).clamp(0., 1.) } else { 1. }
    }
}

/// Groups of pixels that the areas do not explain.
fn marks(p: &Pixels, view: &View, soft: &Groups, areas: &[Area], limit: i32) -> Groups {
    let own: Vec<u32> = areas.iter().map(|a| a.soft).collect();
    let marked = |i: usize| {
        let d = diff(p.px[i], view.px[i]);
        if d <= limit {
            return false;
        }
        if view.vague[i] {
            return d > 48;
        }
        let owner = view.owner[i];
        owner == NONE || d > 12 || own[owner as usize] != soft.of[i]
    };
    groups(p.w, p.h, true, marked, |_, _| true)
}

/// Icons and photos: what is left after the texts.
fn rest(p: &Pixels, marks: &Groups, used: &HashSet<u32>, areas: &[Area]) -> Vec<Region> {
    struct Part {
        b: Bounds,
        ids: Vec<u32>,
        home: Option<usize>,
    }
    let mut parts_: Vec<Part> = Vec::new();
    for (i, g) in marks.all.iter().enumerate() {
        let b = g.bounds;
        // A thin frame around an area is the rest of its edge or shadow.
        let edge = areas.iter().any(|a| b.holds(&a.bounds) && b.grown(-24).size() <= a.bounds.size() && i64::from(g.count) * 4 < b.size());
        if used.contains(&(i as u32)) || g.count < 4 || edge {
            continue;
        }
        parts_.push(Part { b, ids: vec![i as u32], home: home(areas, &b) });
    }
    parts_.sort_by_key(|q| -q.b.size());
    parts_.truncate(3000);
    loop {
        let before = parts_.len();
        let mut out: Vec<Part> = Vec::new();
        for q in parts_ {
            let reach = |a: &Bounds, b: &Bounds| (a.max().min(b.max()) / 4).clamp(2, 8);
            match out.iter_mut().find(|o| o.home == q.home && o.b.max().max(q.b.max()) <= 400 && o.b.grown(reach(&o.b, &q.b)).touches(&q.b) || o.b.holds(&q.b))
            {
                Some(o) => {
                    o.b = o.b.join(&q.b);
                    o.ids.extend(q.ids);
                }
                None => out.push(q),
            }
        }
        parts_ = out;
        if parts_.len() == before {
            break;
        }
    }
    let mut out: Vec<Region> = parts_
        .into_iter()
        .filter_map(|q| {
            let ids: HashSet<u32> = q.ids.into_iter().collect();
            let mut seen: HashMap<u32, u32> = HashMap::new();
            let mut coarse = HashSet::new();
            let mut count = 0_i64;
            let step = ((q.b.size() as f64 / 60_000.).sqrt().floor() as usize).max(1);
            for y in (q.b.y0..q.b.y1).step_by(step) {
                for x in (q.b.x0..q.b.x1).step_by(step) {
                    let i = p.index(x, y);
                    if marks.of[i] != NONE && ids.contains(&marks.of[i]) {
                        count += 1;
                        *seen.entry(p.px[i]).or_default() += 1;
                        coarse.insert(p.px[i] & 0xF0F0F0);
                    }
                }
            }
            let filled = (count * (step * step) as i64) as f32 / q.b.size() as f32;
            let color = seen.into_iter().max_by_key(|(c, n)| (*n, *c))?.0;
            if q.b.size() < 9 || q.b.max() < 4 {
                return None;
            }
            let photo = q.b.min() >= 24 && filled >= 0.45 && coarse.len() >= 20;
            let mine = |x: i32, y: i32| marks.of[p.index(x, y)] != NONE;
            let round: Vec<f32> = if photo { (0..4).filter_map(|i| cut(&q.b, i, &mine)).collect() } else { Vec::new() };
            let radius = if round.len() >= 3 { round.iter().sum::<f32>() / round.len() as f32 } else { 0. };
            Some(Region { kind: if photo { RegionKind::Photo } else { RegionKind::Icon }, bounds: q.b, color, radius: radius.round(), parent: q.home })
        })
        .collect();
    out.sort_by_key(|r| (r.bounds.y0, r.bounds.x0));
    out
}

/// The radius of the corner of a photo, from which pixels belong to it.
fn cut(b: &Bounds, which: usize, mine: &dyn Fn(i32, i32) -> bool) -> Option<f32> {
    let (right, low) = (which == 1 || which == 2, which >= 2);
    let half = b.min() / 2;
    let mut sum = 0.;
    for k in 0..half {
        let y = if low { b.y1 - 1 - k } else { b.y0 + k };
        let gone = (0..half).take_while(|d| !mine(if right { b.x1 - 1 - d } else { b.x0 + d }, y)).count();
        if gone == 0 {
            break;
        }
        if gone as i32 == half && k > 2 {
            return None;
        }
        sum += gone as f32 + 0.3;
    }
    Some(if sum < 2. { 0. } else { (sum / CORNER).sqrt().min(b.min() as f32 / 2.) })
}
