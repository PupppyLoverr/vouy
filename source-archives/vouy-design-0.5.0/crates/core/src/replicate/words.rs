//! Finds lines of text: small marks of one colour that stand side by side.

use std::collections::{HashMap, HashSet};

use super::measure::{Area, Fill, View, home};
use super::pixels::{Bounds, Groups, NONE, Pixels, diff, parts, share};

const MAX_HEIGHT: i32 = 260;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct Text {
    /// The box around the ink.
    pub bounds: Bounds,
    pub color: u32,
    pub back: u32,
    pub baseline: i32,
    pub cap: Option<i32>,
    pub x_height: Option<i32>,
    pub size: f32,
    pub weight: u32,
    pub align: Align,
    pub parent: Option<usize>,
}

pub struct Found {
    pub texts: Vec<Text>,
    /// Marks that belong to a text.
    pub used: HashSet<u32>,
    /// Areas that are letters.
    pub letters: Vec<usize>,
}

#[derive(Clone, Copy)]
enum From {
    Mark(u32),
    Area(usize),
}

struct Item {
    b: Bounds,
    from: From,
    ink: u32,
    home: Option<usize>,
    back: u32,
    strong: i32,
}

fn alike(a: &Item, b: &Item) -> bool {
    let toward = |i: &Item| {
        let (ink, back) = (parts(i.ink), parts(i.back));
        std::array::from_fn::<f32, 3, _>(|c| (ink[c] - back[c]) as f32)
    };
    let (p, q) = (toward(a), toward(b));
    let dot: f32 = (0..3).map(|c| p[c] * q[c]).sum();
    let len = |v: &[f32; 3]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    dot > 0.93 * len(&p) * len(&q) && a.strong.min(b.strong) * 5 >= a.strong.max(b.strong) * 2
}

pub fn find(p: &Pixels, view: &View, marks: &Groups, areas: &[Area]) -> Found {
    let mut far: Vec<(i32, u32)> = vec![(0, 0); marks.all.len()];
    let mut colors: Vec<HashSet<u32>> = vec![HashSet::new(); marks.all.len()];
    for (i, m) in marks.of.iter().enumerate() {
        if *m != NONE {
            let d = diff(p.px[i], view.px[i]);
            let m = *m as usize;
            if d > far[m].0 {
                far[m] = (d, p.px[i]);
            }
            if colors[m].len() < 200 && marks.all[m].bounds.h() <= MAX_HEIGHT {
                colors[m].insert(p.px[i] & 0xE0E0E0);
            }
        }
    }
    let back_of =
        |b: &Bounds| home(areas, b).map_or_else(|| view.px[p.index(b.x0, b.y0)], |a| areas[a].fill.at(&areas[a].bounds, (b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2));
    let mut items: Vec<Item> = Vec::new();
    for (i, g) in marks.all.iter().enumerate() {
        let b = g.bounds;
        if b.h() > MAX_HEIGHT || far[i].0 < 16 || b.min() >= 20 && colors[i].len() > 40 {
            continue;
        }
        items.push(Item { b, from: From::Mark(i as u32), ink: far[i].1, home: home(areas, &b), back: back_of(&b), strong: far[i].0 });
    }
    // A letter may hold the area of its opening, which has the colour of what is around the letter.
    let behind = |a: &Area| a.parent.map(|k| &areas[k].fill);
    let parents: HashSet<usize> = areas
        .iter()
        .filter(|a| {
            a.parent.filter(|k| a.bounds.min() > 3 || areas[*k].bounds.min() > 24).is_some_and(|k| {
                areas[k].parent.is_some() && Some(&a.fill) != behind(&areas[k]) || a.border.is_some() || a.bounds.min() * 5 > areas[k].bounds.min() * 4
            })
        })
        .filter_map(|a| a.parent)
        .collect();
    // A card has a thin border or several things in it. A letter has neither.
    let mut within = vec![0; areas.len()];
    for m in &items {
        if let Some(a) = m.home.filter(|a| areas[*a].bounds.grown(-3).holds(&m.b)) {
            within[a] += 1;
        }
    }
    let card = |i: usize, a: &Area| a.bounds.min() >= 24 && (within[i] >= 3 || a.border.is_some_and(|(w, _)| w * 24 <= a.bounds.h()));
    for (i, a) in areas.iter().enumerate() {
        let ink = match (&a.fill, a.border) {
            (_, Some((_, c))) => c,
            (Fill::Solid(c), None) => *c,
            _ => continue,
        };
        let b = a.bounds;
        // A square-cornered panel this large is not a letter, even beside others like it.
        let panel = b.min() >= 64 && a.radii.iter().all(|r| *r < 3.);
        if parents.contains(&i) || card(i, a) || panel || a.shadow.is_some() || b.h() > MAX_HEIGHT || b.w() > b.h() * 3 && b.w() > 40 {
            continue;
        }
        let back = a.parent.map_or_else(|| view.px[p.index(b.x0.max(1) - 1, b.y0)], |k| areas[k].fill.at(&areas[k].bounds, b.x0, b.y0));
        let strong = diff(ink, back);
        if strong >= 16 {
            items.push(Item { b, from: From::Area(i), ink, home: a.parent, back, strong });
        }
    }
    items.sort_by_key(|i| (i.b.x0, i.b.y0));

    // Neighbours of a similar height.
    let mut up: Vec<usize> = (0..items.len()).collect();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut open: Vec<usize> = Vec::new();
    for i in 0..items.len() {
        let b = items[i].b;
        open.retain(|j| items[*j].b.x1 + items[*j].b.h() + 2 >= b.x0);
        for j in &open {
            let (a, other) = (&items[*j], &items[i]);
            let (low, high) = (a.b.h().min(b.h()), a.b.h().max(b.h()));
            let shared = a.b.y1.min(b.y1) - a.b.y0.max(b.y0);
            let gap = b.x0 - a.b.x1;
            if low * 100 >= high * 38 && shared * 2 >= low && gap * 10 <= high * 8 && a.home == other.home && alike(a, other) {
                let (r, s) = (root(&mut up, *j), root(&mut up, i));
                up[r] = s;
            }
        }
        open.push(i);
    }
    let mut lines: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..items.len() {
        lines.entry(root(&mut up, i)).or_default().push(i);
    }
    let mut single: Vec<usize> = Vec::new();
    let mut good: Vec<(Bounds, Vec<usize>)> = Vec::new();
    for mut line in lines.into_values() {
        line.sort_by_key(|i| (items[*i].b.x0, items[*i].b.y0));
        for _ in 0..2 {
            for last in [false, true] {
                if line.len() >= 3 {
                    let end = if last { line.len() - 1 } else { 0 };
                    if apart(&items, &line, end) {
                        single.push(line.remove(end));
                    }
                }
            }
        }
        // Two marks are a word only when they stand close and are not squares.
        let small = line.iter().all(|i| items[*i].b.h() < 4);
        if line.len() < 2 || small {
            single.extend(line);
            continue;
        }
        let b = line.iter().map(|i| items[*i].b).reduce(|a, b| a.join(&b)).unwrap_or_default();
        good.push((b, line));
    }
    good.sort_by_key(|(b, l)| (b.y0, b.x0, l.len()));
    // Dots, commas and hyphens.
    single.sort_unstable();
    for _ in 0..2 {
        single.retain(|i| {
            let it = &items[*i];
            let mine = good.iter_mut().find(|(b, line)| {
                let h = b.h();
                let inside = it.b.y0 >= b.y0 - h / 2 && it.b.y1 <= b.y1 + h / 3;
                it.b.h() * 10 <= h * 9
                    && it.b.w() <= h * 2
                    && inside
                    && it.b.x1 >= b.x0 - h / 3
                    && it.b.x0 <= b.x1 + h / 3
                    && items[line[0]].home == it.home
                    && alike(&items[line[0]], it)
            });
            match mine {
                Some((b, line)) => {
                    *b = b.join(&it.b);
                    line.push(*i);
                    false
                }
                None => true,
            }
        });
    }
    let mut out = Found { texts: Vec::new(), used: HashSet::new(), letters: Vec::new() };
    for (b, line) in &good {
        let ids: HashSet<u32> = line.iter().filter_map(|i| if let From::Mark(m) = items[*i].from { Some(m) } else { None }).collect();
        let mine = |i: usize| marks.of[i] != NONE && ids.contains(&marks.of[i]);
        let letters: Vec<usize> = line.iter().filter_map(|i| if let From::Area(a) = items[*i].from { Some(a) } else { None }).collect();
        out.used.extend(&ids);
        if ids.is_empty() {
            // Every letter is still an area. The next round sees them as marks.
            out.letters.extend(letters);
            continue;
        }
        out.letters.extend(letters);
        let first = &items[line[0]];
        out.texts.push(line_of(p, *b, first.back, first.home, line.iter().map(|i| items[*i].b).collect(), &mine));
    }
    aligned(p, &mut out.texts, areas);
    out
}

/// Whether the first or last item is an icon beside the text.
fn apart(items: &[Item], line: &[usize], end: usize) -> bool {
    let it = &items[line[end]].b;
    let others: Vec<&Bounds> = line.iter().enumerate().filter(|(i, _)| *i != end).map(|(_, i)| &items[*i].b).collect();
    let tall = others.iter().map(|b| b.h()).max().unwrap_or(1);
    let top = others.iter().map(|b| b.y0).min().unwrap_or(0);
    let mut lows: Vec<i32> = others.iter().map(|b| b.y1).collect();
    lows.sort_unstable();
    let base = lows[lows.len() / 2];
    let gap = if end == 0 { others.iter().map(|b| b.x0).min().unwrap_or(0) - it.x1 } else { it.x0 - others.iter().map(|b| b.x1).max().unwrap_or(0) };
    let wide = it.w() * 10 >= it.h() * 6;
    it.h() * 10 >= tall * 13 && gap >= 2 && wide || it.y0 < top && it.y1 > base && gap * 100 >= tall * 28 && wide
}

fn most_common(all: &[i32]) -> Option<i32> {
    let score = |v: i32| all.iter().map(|o| if *o == v { 3 } else { i32::from((o - v).abs() == 1) }).sum::<i32>();
    all.iter().copied().max_by_key(|v| (score(*v), *v))
}

fn line_of(p: &Pixels, b: Bounds, back: u32, parent: Option<usize>, letters: Vec<Bounds>, mine: &dyn Fn(usize) -> bool) -> Text {
    // The ink is the most common of the colours furthest from what is behind.
    let mut seen: HashMap<u32, u32> = HashMap::new();
    let mut far = 0;
    for y in b.y0..b.y1 {
        for x in b.x0..b.x1 {
            let i = p.index(x, y);
            if mine(i) {
                far = far.max(diff(p.px[i], back));
                *seen.entry(p.px[i]).or_default() += 1;
            }
        }
    }
    let color = seen.iter().filter(|(c, _)| diff(**c, back) * 100 >= far * 85).max_by_key(|(c, n)| (**n, diff(**c, back), **c)).map_or(back, |(c, _)| *c);
    let cover = |x: i32, y: i32| {
        let i = p.index(x, y);
        if mine(i) { share(p.px[i], back, color) } else { 0. }
    };
    // Tops and bottoms of the letters, without faint edges.
    let mut spans: Vec<(i32, i32)> = Vec::new();
    for l in &letters {
        let strong = |y: i32| (l.x0..l.x1).any(|x| cover(x, y) >= 0.5);
        if let (Some(top), Some(low)) = ((l.y0..l.y1).find(|y| strong(*y)), (l.y0..l.y1).rev().find(|y| strong(*y))) {
            spans.push((top, low + 1));
        }
    }
    let tallest = spans.iter().map(|s| s.1 - s.0).max().unwrap_or(b.h());
    let lows: Vec<i32> = spans.iter().filter(|s| (s.1 - s.0) * 100 >= tallest * 45).map(|s| s.1).collect();
    let baseline = most_common(&lows).unwrap_or(b.y1);
    let slack = 1 + tallest / 30;
    let standing: Vec<i32> = spans.iter().filter(|s| (s.1 - baseline).abs() <= slack).map(|s| baseline - s.0).filter(|h| h * 100 >= tallest * 38).collect();
    let high = standing.iter().copied().max().unwrap_or(tallest);
    let short: Vec<i32> = standing.iter().copied().filter(|h| h * 100 <= high * 86).collect();
    let long: Vec<i32> = standing.iter().copied().filter(|h| h * 100 > high * 86).collect();
    let hangs = spans.iter().any(|s| s.1 - baseline > slack && (s.1 - baseline) * 100 >= high * 14 && s.1 - s.0 >= high);
    let (cap, x_height) = match (most_common(&short), most_common(&long)) {
        (Some(x), cap) => (cap, Some(x)),
        (None, tall) if hangs => (None, tall),
        (None, tall) => (tall, None),
    };
    let size = match (cap, x_height) {
        (Some(c), _) => c as f32 / 0.735,
        (None, Some(x)) => x as f32 / 0.55,
        _ => tallest as f32,
    };
    let zone = x_height.unwrap_or(high);
    let mut stems: Vec<f32> = Vec::new();
    for y in (baseline - zone * 7 / 10).max(b.y0)..(baseline - zone * 3 / 10).min(b.y1).max(b.y0) {
        let mut run = 0.;
        for x in b.x0..=b.x1 {
            let c = if x < b.x1 { cover(x, y) } else { 0. };
            if c > 0.03 {
                run += c;
            } else if run > 0. {
                stems.push(run);
                run = 0.;
            }
        }
    }
    stems.sort_by(f32::total_cmp);
    let stem = stems.get(stems.len() * 4 / 10).copied().unwrap_or(0.) / size.max(1.);
    let weight = match stem {
        s if s < 0.078 => 300,
        s if s < 0.108 => 400,
        s if s < 0.124 => 500,
        s if s < 0.142 => 600,
        s if s < 0.19 => 700,
        _ => 800,
    };
    Text { bounds: b, color, back, baseline, cap, x_height, size: (size * 2.).round() / 2., weight, align: Align::Left, parent }
}

/// Lines that share a left edge are left aligned, others follow the area around them.
fn aligned(p: &Pixels, texts: &mut [Text], areas: &[Area]) {
    let rows: Vec<(Bounds, Option<usize>)> = texts.iter().map(|t| (t.bounds, t.parent)).collect();
    for (i, t) in texts.iter_mut().enumerate() {
        let b = t.bounds;
        let around = t.parent.map_or(p.bounds(), |a| areas[a].bounds);
        let (left, right) = (b.x0 - around.x0, around.x1 - b.x1);
        let near = |f: &dyn Fn(&Bounds) -> i32| {
            rows.iter().enumerate().any(|(j, (o, parent))| {
                let close = (o.y0 - b.y1).max(b.y0 - o.y1) <= b.h().max(o.h()) * 3;
                j != i && *parent == t.parent && close && f(o).abs() <= 1 + b.h() / 12 && (o.w() - b.w()).abs() > 4
            })
        };
        let middle = (left - right).abs() <= 2 + b.h() / 8;
        t.align = if near(&|o| o.x0 - b.x0) && !middle {
            Align::Left
        } else if middle || near(&|o| (o.x0 + o.x1 - b.x0 - b.x1) / 2) {
            Align::Center
        } else if right * 3 < left && near(&|o| o.x1 - b.x1) {
            Align::Right
        } else {
            Align::Left
        };
    }
}
