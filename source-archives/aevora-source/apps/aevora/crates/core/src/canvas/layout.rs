use super::board::Draft;
use super::mind;
use super::model::{Head, Kind, Node, Rect};
use crate::Id;
use geometry::Body;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet, VecDeque};

const GAP: f64 = 32.0;
const LAYER_GAP: f64 = 80.0;
/// Room between the border of a group and what is in it.
pub const GROUP_PAD: f64 = 24.0;
/// More room above, for the title.
pub const GROUP_HEAD: f64 = 28.0;
const STILL: f64 = 1e-6;
const NEAR_EDGES: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    /// Rows of equal spacing in reading order.
    Grid,
    Row,
    Column,
    /// Follows the connectors from left to right.
    Flow,
    /// Pulls connected things together and pushes the rest apart.
    Organic,
}

/// Who is in which group and below which topic, looked up when it is needed.
struct Inside<'a, 'b> {
    draft: &'a Draft<'b>,
    members: OnceCell<HashMap<Id, Vec<Id>>>,
    children: OnceCell<HashMap<Id, Vec<Id>>>,
    hidden: OnceCell<HashSet<Id>>,
}

impl<'a, 'b> Inside<'a, 'b> {
    fn new(draft: &'a Draft<'b>) -> Self {
        Self { draft, members: OnceCell::new(), children: OnceCell::new(), hidden: OnceCell::new() }
    }

    fn members(&self, group: &Id) -> &[Id] {
        let all = self.members.get_or_init(|| {
            let mut all: HashMap<Id, Vec<Id>> = HashMap::new();
            for node in self.draft.nodes() {
                if let Some(group) = &node.group {
                    all.entry(group.clone()).or_default().push(node.id.clone());
                }
            }
            all
        });
        all.get(group).map_or(&[], Vec::as_slice)
    }

    fn children(&self, topic: &Id) -> &[Id] {
        let all = self.children.get_or_init(|| mind::children_of(self.draft.nodes()));
        all.get(topic).map_or(&[], Vec::as_slice)
    }

    fn is_hidden(&self, id: &Id) -> bool {
        self.hidden.get_or_init(|| mind::hidden_in(self.draft)).contains(id)
    }

    /// The objects with everything that moves along with them: what is in a
    /// group, what a closed topic hides, and the map of a central topic with
    /// automatic layout. Locked ones are left out, and so are topics in a
    /// group when only their map can move them.
    fn moving(&self, ids: &[Id]) -> Vec<Id> {
        let given: HashSet<&Id> = ids.iter().collect();
        let is_locked = |id: &Id| self.draft.node(id).is_some_and(|n| n.locked);
        let is_held = |id: &&Id| self.held_by(id).is_some_and(|root| given.contains(&root) && is_locked(&root));
        let mut open: VecDeque<(Id, bool)> =
            ids.iter().filter(|id| !is_held(id)).map(|id| (id.clone(), false)).collect();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        while let Some((id, whole)) = open.pop_front() {
            let Some(node) = self.draft.node(&id).filter(|n| !n.locked) else { continue };
            if !seen.insert((id.clone(), whole)) {
                continue;
            }
            if node.is_group() {
                let free = self.members(&id).iter().filter(|m| !self.is_hidden(m) && self.held_by(m).is_none());
                open.extend(free.map(|m| (m.clone(), false)));
            }
            if whole || mind::is_closed(node) || self.automatic_root(&id).as_ref() == Some(&id) {
                open.extend(self.children(&id).iter().map(|c| (c.clone(), true)));
            }
            let other_way = (id, !whole);
            if !seen.contains(&other_way) {
                out.push(other_way.0);
            }
        }
        out
    }

    /// The central topic that decides where this other topic is.
    fn held_by(&self, id: &Id) -> Option<Id> {
        self.automatic_root(id).filter(|root| root != id)
    }

    fn map(&self, root: &Id) -> Vec<Id> {
        let mut out = vec![root.clone()];
        let mut at = 0;
        while let Some(id) = out.get(at).cloned() {
            out.extend_from_slice(self.children(&id));
            at += 1;
        }
        out
    }

    /// The groups around an object, from the inside out.
    fn around(&self, id: &Id) -> Vec<Id> {
        let mut out: Vec<Id> = Vec::new();
        let mut at = self.draft.node(id).and_then(|n| n.group.clone());
        while let Some(group) = at.filter(|g| !out.contains(g)) {
            at = self.draft.node(&group).and_then(|n| n.group.clone());
            out.push(group);
        }
        out
    }

    /// The central topic when `id` is in a map that lays itself out.
    fn automatic_root(&self, id: &Id) -> Option<Id> {
        mind::root_of(self.draft, id).filter(|root| mind::layout_of(self.draft, root).auto)
    }
}

/// Something that is placed as one: an object, a group with its content, or
/// a whole map.
struct Piece {
    id: Id,
    rect: Rect,
    locked: bool,
    cargo: Vec<Id>,
    /// The order in which things were made, which does not change when they
    /// are moved.
    rank: f64,
}

fn pieces(draft: &Draft<'_>, ids: &[Id]) -> Vec<Piece> {
    let given: HashSet<&Id> = ids.iter().collect();
    let inside = Inside::new(draft);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids {
        let Some(node) = draft.node(id).filter(|_| seen.insert(id)) else { continue };
        if inside.is_hidden(id) || inside.around(id).iter().any(|g| given.contains(g)) {
            continue;
        }
        if inside.held_by(id).is_some() {
            continue;
        }
        let cargo = inside.moving(std::slice::from_ref(id));
        let mut rect = node.rect();
        if inside.automatic_root(id).is_some() {
            let topics = if node.locked { inside.map(id) } else { cargo.clone() };
            let topics = topics.iter().filter(|t| !inside.is_hidden(t));
            rect = topics.filter_map(|t| draft.node(t).map(Node::rect)).fold(rect, Rect::union);
        }
        let content = cargo.iter().filter_map(|c| draft.node(c)).filter(|n| !n.is_group());
        let rank = content.map(|n| n.z).reduce(f64::min).unwrap_or(node.z);
        out.push(Piece { id: id.clone(), rect, locked: node.locked, cargo, rank });
    }
    out
}

fn shift(draft: &mut Draft<'_>, cargo: &[Id], dx: f64, dy: f64) -> usize {
    if dx.abs() < STILL && dy.abs() < STILL {
        return 0;
    }
    let free = |draft: &Draft<'_>, id: &Id| draft.node(id).is_some_and(|n| !n.locked);
    cargo
        .iter()
        .filter(|id| {
            free(draft, id)
                && draft.update(id, |n| {
                    n.x += dx;
                    n.y += dy;
                })
        })
        .count()
}

fn around<'a>(pieces: impl IntoIterator<Item = &'a Piece>) -> Option<Rect> {
    pieces.into_iter().map(|p| p.rect).reduce(Rect::union)
}

/// Lines objects up. Locked objects do not move but count for the line.
/// Moving a group moves what is in it. A map with automatic layout moves as a
/// whole when its central topic is given; its other topics stay in place.
/// Returns how many objects moved, with those inside groups.
pub fn align(draft: &mut Draft<'_>, ids: &[Id], to: Align) -> usize {
    let pieces = pieces(draft, ids);
    let Some(all) = around(&pieces).filter(|_| pieces.len() > 1) else { return 0 };
    let mut moved = 0;
    for piece in pieces.iter().filter(|p| !p.locked) {
        let at = piece.rect;
        let (dx, dy) = match to {
            Align::Left => (all.x0 - at.x0, 0.0),
            Align::Center => (all.center().0 - at.center().0, 0.0),
            Align::Right => (all.x1 - at.x1, 0.0),
            Align::Top => (0.0, all.y0 - at.y0),
            Align::Middle => (0.0, all.center().1 - at.center().1),
            Align::Bottom => (0.0, all.y1 - at.y1),
        };
        moved += shift(draft, &piece.cargo, dx, dy);
    }
    moved
}

/// Gives objects equal gaps between the outermost two. Where they do not fit,
/// their centres get equal distances instead. A locked object between them
/// divides the row into two parts.
pub fn distribute(draft: &mut Draft<'_>, ids: &[Id], axis: Axis) -> usize {
    let mut pieces = pieces(draft, ids);
    let span = |p: &Piece| match axis {
        Axis::Horizontal => (p.rect.x0, p.rect.x1),
        Axis::Vertical => (p.rect.y0, p.rect.y1),
    };
    let middle = |p: &Piece| (span(p).0 + span(p).1) / 2.0;
    pieces
        .sort_by(|a, b| middle(a).total_cmp(&middle(b)).then(a.rank.total_cmp(&b.rank)).then_with(|| a.id.cmp(&b.id)));
    let last = pieces.len().saturating_sub(1);
    let held: Vec<usize> = (0..pieces.len()).filter(|i| *i == 0 || *i == last || pieces[*i].locked).collect();
    let mut moved = 0;
    for ends in held.windows(2) {
        let (first, last) = (&pieces[ends[0]], &pieces[ends[1]]);
        let between = &pieces[ends[0] + 1..ends[1]];
        let sizes: f64 = between.iter().map(|p| span(p).1 - span(p).0).sum();
        let gap = (span(last).0 - span(first).1 - sizes) / (between.len() + 1) as f64;
        let step = (middle(last) - middle(first)) / (between.len() + 1) as f64;
        let mut at = span(first).1;
        for (i, piece) in between.iter().enumerate() {
            let size = span(piece).1 - span(piece).0;
            let to = if gap >= 0.0 { at + gap } else { middle(first) + step * (i + 1) as f64 - size / 2.0 };
            at = to + size;
            let by = to - span(piece).0;
            let (dx, dy) = if axis == Axis::Horizontal { (by, 0.0) } else { (0.0, by) };
            moved += shift(draft, &piece.cargo, dx, dy);
        }
    }
    moved
}

/// Moves only the given objects. Their common centre stays where it was.
///
/// Locked objects are left out; `Organic` arranges the others around them.
/// Topics of a map with automatic layout move as a whole map when the central
/// topic is given and not at all otherwise, because the map would put them
/// back. Flow and organic layouts start from the order in which things were
/// made and not from where they are, so a second run changes nothing.
pub fn arrange(draft: &mut Draft<'_>, ids: &[Id], how: Arrange) -> usize {
    let mut all = pieces(draft, ids);
    all.sort_by(|a, b| a.rank.total_cmp(&b.rank).then_with(|| a.id.cmp(&b.id)));
    let (fixed, mut free): (Vec<Piece>, Vec<Piece>) = all.into_iter().partition(|p| p.locked);
    let Some(before) = around(&free) else { return 0 };
    if free.len() + fixed.len() < 2 || (free.len() < 2 && how != Arrange::Organic) {
        return 0;
    }
    let anchored = how == Arrange::Organic && !fixed.is_empty();
    let sizes = |list: &[Piece]| list.iter().map(|p| (p.rect.width(), p.rect.height())).collect::<Vec<_>>();
    let places = match how {
        Arrange::Grid => {
            reading_order(&mut free);
            grid(&sizes(&free))
        }
        Arrange::Row => {
            free.sort_by(|a, b| by_place(a.rect.center(), b.rect.center()));
            line(&sizes(&free))
        }
        Arrange::Column => {
            let turned = |p: &Piece| (p.rect.center().1, p.rect.center().0);
            free.sort_by(|a, b| by_place(turned(a), turned(b)));
            let sizes: Vec<_> = sizes(&free).into_iter().map(|(w, h)| (h, w)).collect();
            line(&sizes).into_iter().map(|(x, y)| (y, x)).collect()
        }
        Arrange::Flow => flow(&sizes(&free), &links(draft, &free)),
        Arrange::Organic => {
            let count = free.len();
            free.extend(fixed);
            let places = organic(&free, count, &links(draft, &free));
            free.truncate(count);
            places
        }
    };
    let boxes = free.iter().zip(&places).map(|(p, (x, y))| p.rect.moved(x - p.rect.x0, y - p.rect.y0));
    let Some(after) = boxes.reduce(Rect::union) else { return 0 };
    if ![after.x0, after.y0, after.x1, after.y1].iter().all(|v| v.is_finite()) {
        return 0;
    }
    let (dx, dy) = if anchored {
        (0.0, 0.0)
    } else {
        (before.center().0 - after.center().0, before.center().1 - after.center().1)
    };
    let moves = free.iter().zip(places);
    moves.map(|(p, (x, y))| shift(draft, &p.cargo, x + dx - p.rect.x0, y + dy - p.rect.y0)).sum()
}

fn by_place(a: (f64, f64), b: (f64, f64)) -> std::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
}

/// Row by row. An object is in a row when its top is above the middle of the
/// first object of that row.
fn reading_order(pieces: &mut [Piece]) {
    pieces.sort_by(|a, b| a.rect.y0.total_cmp(&b.rect.y0));
    let mut start = 0;
    while start < pieces.len() {
        let limit = pieces[start].rect.center().1;
        let end = pieces[start..].iter().position(|p| p.rect.y0 >= limit).map_or(pieces.len(), |i| start + i);
        let end = end.max(start + 1);
        pieces[start..end].sort_by(|a, b| by_place((a.rect.x0, a.rect.y0), (b.rect.x0, b.rect.y0)));
        start = end;
    }
}

fn grid(sizes: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let count = sizes.len();
    let (wide, tall) = sizes.iter().fold((0.0, 0.0), |sum, size| (sum.0 + size.0 + GAP, sum.1 + size.1 + GAP));
    let columns = ((count as f64 * 1.3 * tall / wide).sqrt().round() as usize).clamp(1, count.max(1));
    let largest = |list: &mut dyn Iterator<Item = f64>| list.fold(0.0, f64::max);
    let starts = |sizes: Vec<f64>| {
        let next = |at: &mut f64, size| Some(std::mem::replace(at, *at + size + GAP));
        sizes.into_iter().scan(0.0, next).collect::<Vec<f64>>()
    };
    let xs = starts((0..columns).map(|c| largest(&mut sizes.iter().skip(c).step_by(columns).map(|s| s.0))).collect());
    let ys = starts(sizes.chunks(columns).map(|row| largest(&mut row.iter().map(|s| s.1))).collect());
    (0..count).map(|i| (xs[i % columns], ys[i / columns])).collect()
}

/// One after the other, with their middles on one line.
fn line(sizes: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let next = |at: &mut f64, size: &(f64, f64)| Some((std::mem::replace(at, *at + size.0 + GAP), -size.1 / 2.0));
    sizes.iter().scan(0.0, next).collect()
}

/// A connection between two pieces, by their index.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Link {
    from: usize,
    to: usize,
    /// About how wide its label is.
    label: f64,
}

/// What connects the pieces, in a fixed order and each pair only once.
fn links(draft: &Draft<'_>, pieces: &[Piece]) -> Vec<Link> {
    let owner: HashMap<&Id, usize> =
        pieces.iter().enumerate().flat_map(|(i, p)| p.cargo.iter().chain([&p.id]).map(move |id| (id, i))).collect();
    let mut found: HashMap<(usize, usize), f64> = HashMap::new();
    let mut add = |from: &Id, to: &Id, label: f64| {
        if let (Some(from), Some(to)) = (owner.get(from), owner.get(to))
            && from != to
        {
            let widest = found.entry((*from, *to)).or_default();
            *widest = widest.max(label);
        }
    };
    for edge in draft.edges() {
        if let (Some(from), Some(to)) = (edge.from.node(), edge.to.node()) {
            let label = super::svg::text_width(&edge.label, super::svg::LABEL_FONT).min(super::svg::LABEL_WIDTH);
            let backwards = edge.start == Head::Arrow && edge.end != Head::Arrow;
            let (from, to) = if backwards { (to, from) } else { (from, to) };
            add(from, to, label);
        }
    }
    for node in draft.nodes() {
        if let Some(parent) = node.topic_parent() {
            add(parent, &node.id, 0.0);
        }
    }
    let mut out: Vec<Link> = found.into_iter().map(|((from, to), label)| Link { from, to, label }).collect();
    out.sort_by_key(|l| (l.from, l.to));
    out
}

/// Splits `count` things into those that are connected in some way.
fn components(count: usize, links: &[Link]) -> Vec<Vec<usize>> {
    let mut head: Vec<usize> = (0..count).collect();
    fn find(head: &mut [usize], mut at: usize) -> usize {
        while head[at] != at {
            head[at] = head[head[at]];
            at = head[at];
        }
        at
    }
    for link in links {
        let (a, b) = (find(&mut head, link.from), find(&mut head, link.to));
        head[a.max(b)] = a.min(b);
    }
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut place: HashMap<usize, usize> = HashMap::new();
    for i in 0..count {
        let at = *place.entry(find(&mut head, i)).or_insert_with(|| {
            out.push(Vec::new());
            out.len() - 1
        });
        out[at].push(i);
    }
    out
}

/// Boxes next to each other in rows, about as wide as they are high together.
fn shelves(sizes: &[(f64, f64)], gap: f64) -> Vec<(f64, f64)> {
    let area: f64 = sizes.iter().map(|(w, h)| (w + gap) * (h + gap)).sum();
    let limit = sizes.iter().map(|s| s.0).fold((area * 1.6).sqrt(), f64::max);
    let (mut x, mut y, mut tall) = (0.0, 0.0, 0.0_f64);
    sizes
        .iter()
        .map(|(w, h)| {
            if x > 0.0 && x + w > limit {
                (x, y, tall) = (0.0, y + tall + gap, 0.0);
            }
            let at = (x, y);
            x += w + gap;
            tall = tall.max(*h);
            at
        })
        .collect()
}

/// Lays out each connected part on its own and puts the parts next to each
/// other. `each` returns places and the size they take.
fn part_by_part(
    count: usize,
    links: &[Link],
    each: impl Fn(&[usize], &[Link]) -> (Vec<(f64, f64)>, (f64, f64)),
) -> Vec<(f64, f64)> {
    let parts = components(count, links);
    let mut local = vec![(0, 0); count];
    for (p, part) in parts.iter().enumerate() {
        part.iter().enumerate().for_each(|(i, piece)| local[*piece] = (p, i));
    }
    let mut own: Vec<Vec<Link>> = vec![Vec::new(); parts.len()];
    for link in links {
        let part = local[link.from].0;
        own[part].push(Link { from: local[link.from].1, to: local[link.to].1, label: link.label });
    }
    let done: Vec<_> = parts.iter().zip(&own).map(|(part, links)| each(part, links)).collect();
    let corners = shelves(&done.iter().map(|d| d.1).collect::<Vec<_>>(), LAYER_GAP);
    let place = |(part, i): (usize, usize)| {
        let ((x, y), (left, top)) = (done[part].0[i], corners[part]);
        (x + left, y + top)
    };
    local.into_iter().map(place).collect()
}

fn flow(sizes: &[(f64, f64)], links: &[Link]) -> Vec<(f64, f64)> {
    part_by_part(sizes.len(), links, |part, links| {
        let sizes: Vec<_> = part.iter().map(|i| sizes[*i]).collect();
        layered(&sizes, links)
    })
}

/// A longer line than this many layers in total is not kept free of objects.
const MOST_BENDS: usize = 20_000;

/// Layers from left to right. Every link goes to a later layer, except the
/// few that have to go back because of a loop.
fn layered(sizes: &[(f64, f64)], links: &[Link]) -> (Vec<(f64, f64)>, (f64, f64)) {
    let forward = without_loops(sizes.len(), links);
    let layer = longest_paths(sizes.len(), &forward);
    let layers = layer.iter().max().map_or(0, |l| l + 1);

    // Long links get a bend in every layer they cross.
    let spans: usize = forward.iter().map(|(a, b)| layer[*b] - layer[*a] - 1).sum();
    let mut tall: Vec<f64> = sizes.iter().map(|s| s.1).collect();
    let mut graph = Graph { layer: layer.clone(), before: Vec::new(), after: Vec::new() };
    let mut steps = Vec::new();
    for (from, to) in &forward {
        let mut last = *from;
        for between in layer[*from] + 1..layer[*to] {
            if spans <= MOST_BENDS {
                graph.layer.push(between);
                tall.push(0.0);
                steps.push((last, tall.len() - 1));
                last = tall.len() - 1;
            }
        }
        steps.push((last, *to));
    }
    graph.before = vec![Vec::new(); tall.len()];
    graph.after = vec![Vec::new(); tall.len()];
    for (from, to) in steps.into_iter().filter(|(a, b)| graph.layer[*b] == graph.layer[*a] + 1) {
        graph.after[from].push(to);
        graph.before[to].push(from);
    }
    let order = graph.untangled(layers);
    let middles = graph.middles(&order, &tall, sizes.len());

    let mut wide = vec![0.0_f64; layers];
    let mut gaps = vec![LAYER_GAP; layers];
    for (i, size) in sizes.iter().enumerate() {
        wide[layer[i]] = wide[layer[i]].max(size.0);
    }
    for link in links {
        let (a, b) = (layer[link.from].min(layer[link.to]), layer[link.from].max(layer[link.to]));
        if b == a + 1 {
            gaps[a] = gaps[a].max(link.label + LAYER_GAP / 2.0);
        }
    }
    let starts: Vec<f64> =
        (0..layers).scan(0.0, |at, l| Some(std::mem::replace(at, *at + wide[l] + gaps[l]))).collect();
    let top = (0..sizes.len()).map(|i| middles[i] - sizes[i].1 / 2.0).fold(f64::INFINITY, f64::min);
    let bottom = (0..sizes.len()).map(|i| middles[i] + sizes[i].1 / 2.0).fold(f64::NEG_INFINITY, f64::max);
    let place = |i: usize| {
        let l = layer[i];
        (starts[l] + (wide[l] - sizes[i].0) / 2.0, middles[i] - sizes[i].1 / 2.0 - top)
    };
    let width = starts.last().zip(wide.last()).map_or(0.0, |(start, wide)| start + wide);
    ((0..sizes.len()).map(place).collect(), (width, bottom - top))
}

/// Turns around the links that close a loop, found by walking from the
/// starting points in order.
fn without_loops(count: usize, links: &[Link]) -> Vec<(usize, usize)> {
    let mut after = vec![Vec::new(); count];
    let mut incoming = vec![0; count];
    for link in links {
        after[link.from].push(link.to);
        incoming[link.to] += 1;
    }
    let mut state = vec![0_u8; count];
    let mut out = HashSet::new();
    let starts = (0..count).filter(|i| incoming[*i] == 0).chain((0..count).filter(|i| incoming[*i] > 0));
    for start in starts {
        if state[start] != 0 {
            continue;
        }
        state[start] = 1;
        let mut path = vec![(start, 0)];
        while let Some((at, next)) = path.last_mut() {
            let from = *at;
            let Some(to) = after[from].get(*next).copied() else {
                state[from] = 2;
                path.pop();
                continue;
            };
            *next += 1;
            out.insert(if state[to] == 1 { (to, from) } else { (from, to) });
            if state[to] == 0 {
                state[to] = 1;
                path.push((to, 0));
            }
        }
    }
    let mut out: Vec<_> = out.into_iter().collect();
    out.sort_unstable();
    out
}

/// The layer of each piece: behind everything that leads to it. Starting
/// points stand right before the first thing they lead to.
fn longest_paths(count: usize, links: &[(usize, usize)]) -> Vec<usize> {
    let mut after = vec![Vec::new(); count];
    let mut waiting = vec![0; count];
    for (from, to) in links {
        after[*from].push(*to);
        waiting[*to] += 1;
    }
    let starts: Vec<usize> = (0..count).filter(|i| waiting[*i] == 0).collect();
    let mut layer = vec![0; count];
    let mut open = VecDeque::from(starts.clone());
    while let Some(at) = open.pop_front() {
        for to in &after[at] {
            layer[*to] = layer[*to].max(layer[at] + 1);
            waiting[*to] -= 1;
            if waiting[*to] == 0 {
                open.push_back(*to);
            }
        }
    }
    for start in starts {
        layer[start] = after[start].iter().map(|to| layer[*to] - 1).min().unwrap_or(0);
    }
    layer
}

struct Graph {
    layer: Vec<usize>,
    before: Vec<Vec<usize>>,
    after: Vec<Vec<usize>>,
}

impl Graph {
    /// The order within each layer that crosses the fewest lines of those
    /// tried, each time sorting a layer by the middle of its neighbours.
    fn untangled(&self, layers: usize) -> Vec<Vec<usize>> {
        let mut order = vec![Vec::new(); layers];
        let mut seen = vec![false; self.layer.len()];
        let starts = (0..self.layer.len()).filter(|i| self.before[*i].is_empty());
        let mut open: Vec<usize> = starts.collect();
        open.reverse();
        while let Some(at) = open.pop() {
            if !std::mem::replace(&mut seen[at], true) {
                order[self.layer[at]].push(at);
                open.extend(self.after[at].iter().rev());
            }
        }
        let mut place = vec![0.0; self.layer.len()];
        let mut best = (self.crossings(&order, &mut place), order.clone());
        for round in 0..8 {
            if best.0 == 0 {
                break;
            }
            let down = round % 2 == 0;
            let near = if down { &self.before } else { &self.after };
            let turns: Vec<usize> = if down { (0..layers).collect() } else { (0..layers).rev().collect() };
            for l in turns {
                let key = |at: usize| mean(near[at].iter().map(|n| place[*n])).unwrap_or(place[at]);
                let mut keyed: Vec<(f64, usize)> = order[l].iter().map(|at| (key(*at), *at)).collect();
                keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
                order[l] = keyed.into_iter().map(|(_, at)| at).collect();
                order[l].iter().enumerate().for_each(|(i, at)| place[*at] = i as f64);
            }
            let crossings = self.crossings(&order, &mut place);
            if crossings < best.0 {
                best = (crossings, order.clone());
            }
        }
        best.1
    }

    /// How many pairs of lines cross. Also notes the place of everything.
    fn crossings(&self, order: &[Vec<usize>], place: &mut [f64]) -> usize {
        for layer in order {
            layer.iter().enumerate().for_each(|(i, at)| place[*at] = i as f64);
        }
        let mut total = 0;
        for pair in order.windows(2) {
            // Counts, for each line, the earlier ones that end further on.
            let mut tree = vec![0_usize; pair[1].len() + 1];
            let mut lines = 0;
            for at in &pair[0] {
                let mut ends: Vec<usize> = self.after[*at].iter().map(|to| place[*to] as usize).collect();
                ends.sort_unstable();
                for end in &ends {
                    let (mut i, mut up_to) = (end + 1, 0);
                    while i > 0 {
                        up_to += tree[i];
                        i &= i - 1;
                    }
                    total += lines - up_to;
                }
                for end in ends {
                    lines += 1;
                    let mut i = end + 1;
                    while i < tree.len() {
                        tree[i] += 1;
                        i += i & i.wrapping_neg();
                    }
                }
            }
        }
        total
    }

    /// The middle of everything across the flow: as close to its neighbours
    /// as the order allows. Pieces from `bends` on are only bends in a line.
    fn middles(&self, order: &[Vec<usize>], tall: &[f64], bends: usize) -> Vec<f64> {
        let apart = |a: usize, b: usize| {
            let gap = if a >= bends || b >= bends { GAP / 2.0 } else { GAP };
            (tall[a] + tall[b]) / 2.0 + gap
        };
        let mut middle = vec![0.0; tall.len()];
        for layer in order {
            for pair in layer.windows(2) {
                middle[pair[1]] = middle[pair[0]] + apart(pair[0], pair[1]);
            }
        }
        for round in 0..9 {
            let up = round % 2 == 0;
            let near = if up { &self.after } else { &self.before };
            let turns: Vec<&Vec<usize>> = if up { order.iter().rev().collect() } else { order.iter().collect() };
            for layer in turns {
                let wanted: Vec<f64> =
                    layer.iter().map(|at| mean(near[*at].iter().map(|n| middle[*n])).unwrap_or(middle[*at])).collect();
                let apart: Vec<f64> = layer.windows(2).map(|p| apart(p[0], p[1])).collect();
                for (at, value) in layer.iter().zip(spread(&wanted, &apart)) {
                    middle[*at] = value;
                }
            }
        }
        middle
    }
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0), |(sum, count), v| (sum + v, count + 1));
    (count > 0).then(|| sum / f64::from(count))
}

/// The values closest to `wanted` that keep their order and at least the
/// distances in `apart`.
fn spread(wanted: &[f64], apart: &[f64]) -> Vec<f64> {
    let offsets: Vec<f64> = std::iter::once(0.0)
        .chain(apart.iter().scan(0.0, |sum, a| {
            *sum += a;
            Some(*sum)
        }))
        .collect();
    let mut blocks: Vec<(f64, usize)> = Vec::new();
    for (want, offset) in wanted.iter().zip(&offsets) {
        let mut block = (want - offset, 1);
        while let Some(last) = blocks.pop_if(|last| last.0 > block.0) {
            let count = last.1 + block.1;
            block = ((last.0 * last.1 as f64 + block.0 * block.1 as f64) / count as f64, count);
        }
        blocks.push(block);
    }
    let values = blocks.into_iter().flat_map(|(value, count)| std::iter::repeat_n(value, count));
    values.zip(offsets).map(|(value, offset)| value + offset).collect()
}

/// The first `count` pieces are free, the rest stay where they are.
fn organic(pieces: &[Piece], count: usize, links: &[Link]) -> Vec<(f64, f64)> {
    let size = |p: &Piece| (p.rect.width(), p.rect.height());
    let sizes: Vec<_> = pieces.iter().map(size).collect();
    let starts = part_by_part(pieces.len(), links, |part, links| {
        let sizes: Vec<_> = part.iter().map(|i| sizes[*i]).collect();
        rings(&sizes, links)
    });
    let boxes = |list: &[(f64, f64)]| {
        let all = list.iter().zip(&sizes).map(|((x, y), (w, h))| Rect::new(*x, *y, x + w, y + h));
        all.reduce(Rect::union).unwrap_or_default().center()
    };
    let from = boxes(&starts);
    let to = around(&pieces[count..]).map_or(from, Rect::center);
    let mut bodies: Vec<Body> = pieces
        .iter()
        .zip(&starts)
        .enumerate()
        .map(|(i, (piece, (x, y)))| {
            let (w, h) = size(piece);
            let start = (x + w / 2.0 + to.0 - from.0, y + h / 2.0 + to.1 - from.1);
            let (x, y) = if i < count { start } else { piece.rect.center() };
            Body { x, y, w, h, fixed: i >= count }
        })
        .collect();
    let links: Vec<(u32, u32)> = links.iter().map(|l| (l.from as u32, l.to as u32)).collect();
    geometry::organic(&mut bodies, &links, GAP);
    bodies[..count].iter().map(|b| (b.x - b.w / 2.0, b.y - b.h / 2.0)).collect()
}

/// A first guess for an organic layout: the best connected piece in the
/// middle and the others in rings around it, each near what it hangs on.
fn rings(sizes: &[(f64, f64)], links: &[Link]) -> (Vec<(f64, f64)>, (f64, f64)) {
    let mut near = vec![Vec::new(); sizes.len()];
    for link in links {
        near[link.from].push(link.to);
        near[link.to].push(link.from);
    }
    let middle = (0..sizes.len()).max_by_key(|i| (near[*i].len(), std::cmp::Reverse(*i))).unwrap_or(0);
    let mut walk = vec![(middle, usize::MAX, 0_usize)];
    let mut seen = vec![false; sizes.len()];
    seen[middle] = true;
    let mut at = 0;
    while let Some((piece, _, ring)) = walk.get(at).copied() {
        for next in &near[piece] {
            if !std::mem::replace(&mut seen[*next], true) {
                walk.push((*next, at, ring + 1));
            }
        }
        at += 1;
    }
    let mut leaves = vec![0_usize; walk.len()];
    for i in (0..walk.len()).rev() {
        leaves[i] = leaves[i].max(1);
        if let Some(parent) = leaves.get(walk[i].1).copied() {
            leaves[walk[i].1] = parent + leaves[i];
        }
    }
    let step = sizes.iter().map(|(w, h)| w.hypot(*h)).sum::<f64>() / sizes.len().max(1) as f64 + GAP;
    let mut used = vec![0.0; walk.len()];
    let mut turns = vec![(0.0, std::f64::consts::TAU); walk.len()];
    let mut out = vec![(0.0, 0.0); sizes.len()];
    for (i, (piece, parent, ring)) in walk.iter().enumerate() {
        if let Some((start, wide)) = turns.get(*parent).copied() {
            let share = wide * leaves[i] as f64 / leaves[*parent].max(1) as f64;
            turns[i] = (start + used[*parent], share);
            used[*parent] += share;
        }
        let angle = turns[i].0 + turns[i].1 / 2.0;
        let reach = *ring as f64 * step;
        out[*piece] = (angle.cos() * reach - sizes[*piece].0 / 2.0, angle.sin() * reach - sizes[*piece].1 / 2.0);
    }
    let left = out.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let top = out.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    out.iter_mut().for_each(|p| *p = (p.0 - left, p.1 - top));
    let right = out.iter().zip(sizes).map(|(p, s)| p.0 + s.0).fold(0.0, f64::max);
    let bottom = out.iter().zip(sizes).map(|(p, s)| p.1 + s.1).fold(0.0, f64::max);
    (out, (right, bottom))
}

/// Moves objects together with everything inside the groups among them and
/// everything hidden in closed branches. The central topic of a map with
/// automatic layout brings its whole map. Any other topic of it moves alone,
/// and the next layout puts it back. Locked objects stay. Connector ends that
/// are fixed to a point do not move. Returns how many objects moved.
pub fn translate(draft: &mut Draft<'_>, ids: &[Id], dx: f64, dy: f64) -> usize {
    let moving = Inside::new(draft).moving(ids);
    shift(draft, &moving, dx, dy)
}

/// A group around the given objects, or `None` when there is nothing to group.
/// The central topic of a map with automatic layout brings its whole map.
pub fn group(draft: &mut Draft<'_>, ids: &[Id], title: &str) -> Option<Id> {
    let given: HashSet<&Id> = ids.iter().collect();
    let inside = Inside::new(draft);
    let is_loose = |id: &Id| draft.node(id).is_some() && !inside.around(id).iter().any(|g| given.contains(g));
    let mut seen = HashSet::new();
    let mut list: Vec<Id> = Vec::new();
    for id in ids.iter().filter(|id| is_loose(id)) {
        let whole = if inside.automatic_root(id).as_ref() == Some(id) { inside.map(id) } else { vec![id.clone()] };
        list.extend(whole.into_iter().filter(|id| is_loose(id) && seen.insert(id.clone())));
    }
    let mut outer = list.first().map(|id| inside.around(id))?;
    for id in &list {
        let around = inside.around(id);
        outer.retain(|g| around.contains(g));
    }
    let outer = outer.first().cloned();
    let bounds = fitting(draft, &list)?;
    let kind = Kind::Group { title: title.into() };
    let mut node = Node::new(kind, bounds.x0, bounds.y0).sized(bounds.width(), bounds.height());
    if let Some(floor) = outer.as_ref().and_then(|g| draft.node(g)).map(|n| n.z) {
        let lowest = list.iter().filter_map(|id| draft.node(id)).map(|n| n.z).fold(f64::INFINITY, f64::min);
        node.z = if lowest > floor { (floor + lowest) / 2.0 } else { floor + 0.5 };
    }
    node.group = outer;
    let id = draft.put(node);
    for member in &list {
        draft.update(member, |n| n.group = Some(id.clone()));
    }
    Some(id)
}

/// The box of a group with these members.
fn fitting(draft: &Draft<'_>, members: &[Id]) -> Option<Rect> {
    let hidden = mind::hidden_in(draft);
    let visible = members.iter().filter(|id| !hidden.contains(*id)).filter_map(|id| draft.node(id));
    let all = visible.map(Node::rect).reduce(Rect::union)?.grow(GROUP_PAD);
    Some(Rect { y0: all.y0 - GROUP_HEAD, ..all })
}

/// The free place of this size that is closest to `near`, so that new things
/// do not cover old ones. A place inside a group counts as free when `near`
/// is in that group already.
pub fn free_place(draft: &Draft<'_>, near: Rect, gap: f64) -> Rect {
    free_place_among(draft, near, gap, |_| false)
}

/// Like [`free_place`], but looks through the objects that `skip` accepts.
pub fn free_place_among(draft: &Draft<'_>, near: Rect, gap: f64, skip: impl Fn(&Node) -> bool) -> Rect {
    let hidden = mind::hidden_in(draft);
    let (w, h) = (near.width(), near.height());
    let (cx, cy) = near.center();
    // Where the top left corner cannot be.
    let blocked: Vec<Rect> = draft
        .nodes()
        .filter(|n| !hidden.contains(&n.id) && !skip(n) && !(n.is_group() && n.rect().has_point(cx, cy)))
        .map(|n| Rect::new(n.x - gap - w, n.y - gap - h, n.x + n.w + gap, n.y + n.h + gap))
        .collect();
    let mut reach = 2.0 * (w + h + gap).max(100.0);
    loop {
        let window = Rect::new(near.x0 - reach, near.y0 - reach, near.x0 + reach, near.y0 + reach);
        let close: Vec<Rect> = blocked.iter().copied().filter(|b| b.touches(window)).collect();
        let all = close.len() == blocked.len();
        if let Some((far, x, y)) = closest_gap(&close, near.x0, near.y0)
            && (far <= reach || all)
        {
            return if far == 0.0 { near } else { Rect::new(x, y, x + w, y + h) };
        }
        if all || !reach.is_finite() {
            return near;
        }
        reach *= 2.0;
    }
}

/// The point outside all boxes that is closest to `x`, `y`. It is on the same
/// height, or at the upper or lower edge of a box. When a packed canvas has
/// thousands of edges, some of the far ones are not tried.
fn closest_gap(blocked: &[Rect], x: f64, y: f64) -> Option<(f64, f64, f64)> {
    let mut heights: Vec<f64> = blocked.iter().flat_map(|b| [b.y1, b.y0]).chain([y]).collect();
    heights.sort_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()).then(b.total_cmp(a)));
    heights.dedup();
    let mut sorted = blocked.to_vec();
    sorted.sort_by(|a, b| a.y0.total_cmp(&b.y0));
    let tallest = sorted.iter().map(|b| b.height()).fold(0.0, f64::max);
    let mut best: Option<(f64, f64, f64)> = None;
    let every = (heights.len() / NEAR_EDGES).max(1);
    for (_, height) in heights.into_iter().enumerate().filter(|(i, _)| *i < NEAR_EDGES || i % every == 0) {
        if best.is_some_and(|(far, ..)| (height - y).abs() >= far) {
            break;
        }
        let start = sorted.partition_point(|b| b.y0 < height - tallest);
        let end = sorted.partition_point(|b| b.y0 + STILL < height);
        let mut row: Vec<(f64, f64)> =
            sorted[start..end.max(start)].iter().filter(|b| height < b.y1 - STILL).map(|b| (b.x0, b.x1)).collect();
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        for at in gap_in_row(&row, x) {
            let far = (at - x).hypot(height - y);
            if best.is_none_or(|(least, ..)| far < least - STILL) {
                best = Some((far, at, height));
            }
        }
    }
    best
}

/// The closest free points to the right and the left of `x`. `row` is sorted.
fn gap_in_row(row: &[(f64, f64)], x: f64) -> [f64; 2] {
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (from, to) in row {
        match merged.last_mut() {
            Some(last) if *from < last.1 - STILL => last.1 = last.1.max(*to),
            _ => merged.push((*from, *to)),
        }
    }
    let hit = merged.into_iter().find(|(from, to)| from + STILL < x && x < to - STILL);
    hit.map_or([x, x], |(from, to)| [to, from])
}

#[cfg(test)]
mod tests {
    use super::super::mind::Dice;
    use super::super::model::{Edge, End, Info, TreeDirection, TreeLayout};
    use super::*;
    use crate::Actor;
    use crate::canvas::Board;

    fn board() -> Board {
        Board::new(Info::new("Test"))
    }

    fn draft(board: &mut Board) -> Draft<'_> {
        board.edit(Actor::Human, "Test")
    }

    fn sticky(x: f64, y: f64, w: f64, h: f64) -> Node {
        Node::new(Kind::Sticky { text: String::new() }, x, y).sized(w, h)
    }

    fn rect(draft: &Draft<'_>, id: &Id) -> Rect {
        draft.node(id).unwrap().rect()
    }

    fn rects(draft: &Draft<'_>, ids: &[Id]) -> Vec<Rect> {
        ids.iter().map(|id| rect(draft, id)).collect()
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    fn connect(draft: &mut Draft<'_>, from: &Id, to: &Id) {
        draft.put_edge(Edge::new(End::on(from.clone()), End::on(to.clone())));
    }

    fn overlaps(list: &[Rect], gap: f64) -> usize {
        let pairs = list.iter().enumerate().flat_map(|(i, a)| list[i + 1..].iter().map(move |b| (*a, *b)));
        pairs.filter(|(a, b)| a.grow(gap / 2.0 - 1e-6).touches(b.grow(gap / 2.0 - 1e-6))).count()
    }

    /// Stickies, groups with things in them, a map and connectors.
    fn random_canvas(draft: &mut Draft<'_>, dice: &mut Dice, count: usize) -> Vec<Id> {
        let mut ids: Vec<Id> = Vec::new();
        for i in 0..count {
            let (x, y) = (dice.between(-2e3, 2e3), dice.between(-2e3, 2e3));
            let mut node = sticky(x, y, dice.between(10.0, 400.0), dice.between(10.0, 300.0));
            if i % 5 == 0 {
                node.kind = Kind::Group { title: "g".into() };
            }
            node.locked = dice.below(12) == 0;
            if dice.below(3) == 0 {
                node.group = ids.iter().find(|id| draft.node(id).is_some_and(Node::is_group)).cloned();
            }
            let id = draft.put(node);
            if let Some(other) = ids.get(dice.below(count)) {
                connect(draft, &id, other);
            }
            if let Some(other) = ids.get(dice.below(count)) {
                connect(draft, other, &id);
            }
            ids.push(id);
        }
        let root = mind::from_outline(draft, "# m\n- a\n  - a1\n- b\n- c", 300.0, 0.0).unwrap();
        ids.extend(mind::with_branch(draft, &root));
        ids
    }

    #[test]
    fn aligning_moves_everything_to_one_line() {
        for (to, wanted) in [
            (Align::Left, [(0.0, 0.0), (0.0, 50.0), (0.0, 300.0)]),
            (Align::Center, [(100.0, 0.0), (125.0, 50.0), (75.0, 300.0)]),
            (Align::Right, [(200.0, 0.0), (250.0, 50.0), (150.0, 300.0)]),
            (Align::Top, [(0.0, 0.0), (250.0, 0.0), (150.0, 0.0)]),
            (Align::Middle, [(0.0, 200.0), (250.0, 200.0), (150.0, 150.0)]),
            (Align::Bottom, [(0.0, 400.0), (250.0, 400.0), (150.0, 300.0)]),
        ] {
            let mut b = board();
            let mut d = draft(&mut b);
            let ids = [
                d.put(sticky(0.0, 0.0, 100.0, 100.0)),
                d.put(sticky(250.0, 50.0, 50.0, 100.0)),
                d.put(sticky(150.0, 300.0, 150.0, 200.0)),
            ];
            align(&mut d, &ids, to);
            for (at, (x, y)) in rects(&d, &ids).iter().zip(wanted) {
                assert!(close((at.x0, at.y0), (x, y)), "{to:?}: {at:?}");
            }
            assert_eq!(align(&mut d, &ids, to), 0);
        }
    }

    #[test]
    fn locked_objects_count_for_the_line_but_stay() {
        let mut b = board();
        let mut d = draft(&mut b);
        let ids = [d.put(sticky(0.0, 0.0, 100.0, 100.0)), d.put(sticky(-50.0, 300.0, 100.0, 100.0))];
        d.update(&ids[1], |n| n.locked = true);
        assert_eq!(align(&mut d, &ids, Align::Left), 1);
        assert_eq!((rect(&d, &ids[0]).x0, rect(&d, &ids[1]).x0), (-50.0, -50.0));
        assert_eq!(align(&mut d, &ids[..1], Align::Right), 0, "one object has nothing to line up with");
    }

    #[test]
    fn distributing_gives_equal_gaps() {
        let mut b = board();
        let mut d = draft(&mut b);
        let ids: Vec<Id> = [(700.0, 100.0), (0.0, 50.0), (90.0, 200.0), (60.0, 30.0)]
            .map(|(x, w)| d.put(sticky(x, x, w, 40.0)))
            .into();
        distribute(&mut d, &ids, Axis::Horizontal);
        let mut all = rects(&d, &ids);
        all.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let gaps: Vec<f64> = all.windows(2).map(|p| p[1].x0 - p[0].x1).collect();
        assert!(gaps.iter().all(|g| (g - 140.0).abs() < 1e-9), "{gaps:?}");
        assert_eq!((all[0].x0, all[3].x1), (0.0, 800.0));
        assert_eq!(distribute(&mut d, &ids, Axis::Horizontal), 0);
    }

    #[test]
    fn distributing_works_around_locked_objects_and_too_little_room() {
        let mut b = board();
        let mut d = draft(&mut b);
        let ids: Vec<Id> = [0.0, 100.0, 150.0, 300.0, 310.0, 600.0].map(|y| d.put(sticky(0.0, y, 40.0, 40.0))).into();
        d.update(&ids[3], |n| n.locked = true);
        distribute(&mut d, &ids, Axis::Vertical);
        let tops: Vec<f64> = rects(&d, &ids).iter().map(|r| r.y0).collect();
        assert!(
            tops.iter().zip([0.0, 100.0, 200.0, 300.0, 450.0, 600.0]).all(|(a, b)| (a - b).abs() < 1e-9),
            "{tops:?}"
        );

        let ids: Vec<Id> = [0.0, 5.0, 100.0].map(|y| d.put(sticky(900.0, y, 40.0, 300.0))).into();
        distribute(&mut d, &ids, Axis::Vertical);
        assert_eq!(rects(&d, &ids).iter().map(|r| r.y0).collect::<Vec<_>>(), [0.0, 50.0, 100.0]);
        assert_eq!(distribute(&mut d, &ids, Axis::Vertical), 0);
    }

    #[test]
    fn a_group_and_its_members_move_once() {
        let mut b = board();
        let mut d = draft(&mut b);
        let inner = d.put(sticky(0.0, 0.0, 50.0, 50.0));
        let low = group(&mut d, std::slice::from_ref(&inner), "low").unwrap();
        let high = group(&mut d, std::slice::from_ref(&low), "high").unwrap();
        let other = d.put(sticky(1000.0, 1000.0, 50.0, 50.0));
        let before = rects(&d, &[inner.clone(), low.clone(), high.clone()]);
        assert_eq!(translate(&mut d, &[inner.clone(), high.clone(), low.clone(), inner.clone()], 10.0, 5.0), 3);
        let after = rects(&d, &[inner.clone(), low.clone(), high.clone()]);
        assert!(before.iter().zip(&after).all(|(a, b)| a.moved(10.0, 5.0) == *b));
        align(&mut d, &[inner.clone(), high.clone(), low.clone(), other.clone()], Align::Top);
        assert_eq!(rect(&d, &high).y0, rect(&d, &other).y0);
        assert_eq!(rect(&d, &inner).y0 - rect(&d, &high).y0, after[0].y0 - after[2].y0);
        d.commit().unwrap();
    }

    #[test]
    fn locked_things_inside_a_moving_group_stay() {
        let mut b = board();
        let mut d = draft(&mut b);
        let ids = [d.put(sticky(0.0, 0.0, 50.0, 50.0)), d.put(sticky(100.0, 0.0, 50.0, 50.0))];
        let around = group(&mut d, &ids, "").unwrap();
        d.update(&ids[0], |n| n.locked = true);
        assert_eq!(translate(&mut d, std::slice::from_ref(&around), 7.0, 0.0), 2);
        assert_eq!((rect(&d, &ids[0]).x0, rect(&d, &ids[1]).x0), (0.0, 107.0));
        d.update(&around, |n| n.locked = true);
        assert_eq!(translate(&mut d, std::slice::from_ref(&around), 7.0, 0.0), 0);
    }

    #[test]
    fn a_grid_reads_like_a_page() {
        let mut b = board();
        let mut d = draft(&mut b);
        let places = [(0.0, 0.0), (210.0, 20.0), (440.0, -15.0), (10.0, 190.0), (230.0, 220.0), (400.0, 205.0)];
        let ids = places.map(|(x, y)| d.put(sticky(x, y, 176.0, 176.0)));
        let centre = |d: &Draft<'_>| rects(d, &ids).into_iter().reduce(Rect::union).unwrap().center();
        let before = centre(&d);
        assert_eq!(arrange(&mut d, &ids, Arrange::Grid), 6);
        assert!(close(before, centre(&d)));
        let all = rects(&d, &ids);
        for (i, at) in all.iter().enumerate() {
            let step = 176.0 + GAP;
            let wanted = (all[0].x0 + (i % 3) as f64 * step, all[0].y0 + (i / 3) as f64 * step);
            assert!(close((at.x0, at.y0), wanted), "{i}: {at:?}");
        }
    }

    #[test]
    fn rows_and_columns_keep_the_order_and_a_middle_line() {
        for (how, turned) in [(Arrange::Row, false), (Arrange::Column, true)] {
            let mut b = board();
            let mut d = draft(&mut b);
            let boxes = [(50.0, 0.0, 30.0, 90.0), (0.0, 10.0, 60.0, 20.0), (300.0, -40.0, 100.0, 40.0)];
            let ids = boxes
                .map(|(x, y, w, h)| if turned { sticky(y, x, h, w) } else { sticky(x, y, w, h) })
                .map(|n| d.put(n));
            arrange(&mut d, &ids, how);
            let all = [1, 0, 2].map(|i| rect(&d, &ids[i]));
            for pair in all.windows(2) {
                let (gap, off) = if turned {
                    (pair[1].y0 - pair[0].y1, pair[1].center().0 - pair[0].center().0)
                } else {
                    (pair[1].x0 - pair[0].x1, pair[1].center().1 - pair[0].center().1)
                };
                assert!((gap - GAP).abs() < 1e-9 && off.abs() < 1e-9, "{all:?}");
            }
        }
    }

    #[test]
    fn a_flow_runs_from_left_to_right_and_puts_parents_in_the_middle() {
        let mut b = board();
        let mut d = draft(&mut b);
        let ids: Vec<Id> = (0..7).map(|_| d.put(sticky(0.0, 0.0, 120.0, 60.0))).collect();
        for (from, to) in [(0, 1), (0, 2), (0, 3), (1, 4), (3, 5)] {
            connect(&mut d, &ids[from], &ids[to]);
        }
        // An arrow that points the other way counts the other way.
        let mut back = Edge::new(End::on(ids[6].clone()), End::on(ids[5].clone()));
        (back.start, back.end) = (Head::Arrow, Head::None);
        d.put_edge(back);
        arrange(&mut d, &ids, Arrange::Flow);
        let at = rects(&d, &ids);
        let layers: Vec<f64> = at.iter().map(|r| ((r.x0 - at[0].x0) / (120.0 + LAYER_GAP)).round()).collect();
        assert_eq!(layers, [0.0, 1.0, 1.0, 1.0, 2.0, 2.0, 3.0]);
        assert!(at[1].y0 < at[2].y0 && at[2].y0 < at[3].y0);
        assert!((at[0].center().1 - at[2].center().1).abs() < 1.0);
        assert!((at[1].center().1 - at[4].center().1).abs() < 1.0, "a chain is a straight line");
        assert_eq!(overlaps(&at, GAP), 0);
    }

    #[test]
    fn loops_and_long_links_still_give_layers() {
        let links = |list: &[(usize, usize)]| -> Vec<Link> {
            list.iter().map(|(from, to)| Link { from: *from, to: *to, label: 0.0 }).collect()
        };
        let forward = without_loops(4, &links(&[(0, 1), (1, 2), (2, 3), (3, 1), (2, 0)]));
        assert_eq!(forward, [(0, 1), (0, 2), (1, 2), (1, 3), (2, 3)]);
        assert_eq!(longest_paths(4, &forward), [0, 1, 2, 3]);
        assert_eq!(longest_paths(4, &[(0, 1), (1, 2), (3, 2)]), [0, 1, 2, 1], "a late start stands close");
        // The link from 0 to 3 leaves room beside 1 and 2.
        let list = links(&[(0, 1), (1, 2), (2, 3), (0, 3)]);
        let (places, _) = layered(&[(100.0, 100.0); 4], &list);
        assert!(places.windows(2).all(|p| p[1].0 > p[0].0 + 100.0));
        assert!(places[1].1 != places[0].1);
    }

    #[test]
    fn a_flow_untangles_crossed_lines() {
        let mut graph = Graph { layer: vec![0; 8], before: vec![Vec::new(); 8], after: vec![Vec::new(); 8] };
        for (from, to) in [(0, 7), (1, 6), (2, 5), (3, 4)] {
            graph.layer[to] = 1;
            graph.after[from].push(to);
            graph.before[to].push(from);
        }
        let mut place = vec![0.0; 8];
        assert_eq!(graph.crossings(&[vec![0, 1, 2, 3], vec![4, 5, 6, 7]], &mut place), 6);
        let order = graph.untangled(2);
        assert_eq!(graph.crossings(&order, &mut place), 0);
        // Two lines from one place or to one place do not cross.
        graph.after[0].push(4);
        assert_eq!(graph.crossings(&[vec![0, 1], vec![4, 6, 7]], &mut place), 1);
    }

    #[test]
    fn spreading_stays_as_close_as_the_distances_allow() {
        assert_eq!(spread(&[0.0, 0.0, 0.0], &[10.0, 10.0]), [-10.0, 0.0, 10.0]);
        assert_eq!(spread(&[0.0, 50.0, 40.0], &[10.0, 10.0]), [0.0, 40.0, 50.0]);
        assert_eq!(spread(&[], &[]), [0.0; 0]);
    }

    #[test]
    fn separate_flows_stand_next_to_each_other() {
        let mut b = board();
        let mut d = draft(&mut b);
        let ids: Vec<Id> = (0..40).map(|_| d.put(sticky(0.0, 0.0, 100.0, 50.0))).collect();
        ids.chunks(4).take(5).for_each(|c| c.windows(2).for_each(|p| connect(&mut d, &p[0], &p[1])));
        arrange(&mut d, &ids, Arrange::Flow);
        let at = rects(&d, &ids);
        assert_eq!(overlaps(&at, GAP), 0);
        let all = at.into_iter().reduce(Rect::union).unwrap();
        let shape = all.width() / all.height();
        assert!((0.4..4.0).contains(&shape), "{shape}");
    }

    #[test]
    fn labels_get_room_in_a_flow() {
        let mut b = board();
        let mut d = draft(&mut b);
        let ids = [d.put(sticky(0.0, 0.0, 100.0, 50.0)), d.put(sticky(0.0, 0.0, 100.0, 50.0))];
        let mut edge = Edge::new(End::on(ids[0].clone()), End::on(ids[1].clone()));
        edge.label = "when the answer is yes".into();
        d.put_edge(edge);
        arrange(&mut d, &ids, Arrange::Flow);
        assert!(rect(&d, &ids[1]).x0 - rect(&d, &ids[0]).x1 > 150.0);
    }

    #[test]
    fn random_canvases_stay_valid_and_a_second_run_changes_nothing() {
        for seed in 0..40 {
            for how in [Arrange::Grid, Arrange::Row, Arrange::Column, Arrange::Flow, Arrange::Organic] {
                let mut dice = Dice(seed);
                let mut b = board();
                let mut d = draft(&mut b);
                let count = 2 + dice.below(40);
                let all = random_canvas(&mut d, &mut dice, count);
                let mut ids: Vec<Id> = all.iter().filter(|_| dice.below(3) > 0).cloned().collect();
                ids.extend(ids.first().cloned());
                let locked: Vec<(Id, Rect)> =
                    d.nodes().filter(|n| n.locked).map(|n| (n.id.clone(), n.rect())).collect();
                let may_move: HashSet<Id> = Inside::new(&d).moving(&ids).into_iter().collect();
                let before: Vec<(Id, Rect)> = d.nodes().map(|n| (n.id.clone(), n.rect())).collect();
                let free = |d: &Draft<'_>| pieces(d, &ids).into_iter().filter(|p| !p.locked).collect::<Vec<_>>();
                let centre = |d: &Draft<'_>| around(&free(d)).map_or((0.0, 0.0), Rect::center);
                let (old_centre, anchored) = (centre(&d), pieces(&d, &ids).iter().any(|p| p.locked));

                arrange(&mut d, &ids, how);
                assert!(locked.iter().all(|(id, at)| rect(&d, id) == *at), "locked objects stay");
                assert!(before.iter().all(|(id, at)| may_move.contains(id) || rect(&d, id) == *at));
                if !(anchored && how == Arrange::Organic) {
                    assert!(close(centre(&d), old_centre), "{how:?} {seed}");
                }
                if how != Arrange::Organic {
                    let boxes: Vec<Rect> = free(&d).iter().map(|p| p.rect).collect();
                    assert_eq!(overlaps(&boxes, GAP), 0, "{how:?} {seed}");
                }
                assert_eq!(arrange(&mut d, &ids, how), 0, "{how:?} {seed}");
                d.commit().unwrap();
            }
        }
    }

    #[test]
    fn a_map_with_automatic_layout_moves_whole_or_not_at_all() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = mind::from_outline(&mut d, "# m\n- a\n  - a1\n- b", 0.0, 0.0).unwrap();
        let map = mind::with_branch(&d, &root);
        let other = d.put(sticky(900.0, 900.0, 100.0, 100.0));
        let before = rects(&d, &map);
        align(&mut d, &[map[1].clone(), map[2].clone(), other.clone()], Align::Left);
        assert_eq!(rects(&d, &map), before);
        arrange(&mut d, &[root.clone(), map[1].clone(), other.clone()], Arrange::Column);
        let after = rects(&d, &map);
        let (dx, dy) = (after[0].x0 - before[0].x0, after[0].y0 - before[0].y0);
        assert!(dx.abs() + dy.abs() > 1.0);
        assert!(before.iter().zip(&after).all(|(a, b)| close((a.x0 + dx, a.y0 + dy), (b.x0, b.y0))));
        assert_eq!(mind::refresh(&mut d, &root), 0, "the map is still tidy");

        mind::set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: false });
        align(&mut d, &[map[1].clone(), other], Align::Bottom);
        assert_ne!(rect(&d, &map[1]), after[1], "without automatic layout a topic is an object like any other");
    }

    #[test]
    fn a_closed_topic_carries_what_it_hides() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = mind::from_outline(&mut d, "# m\n- a\n  - a1\n    - a2", 0.0, 0.0).unwrap();
        mind::set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: false });
        let map = mind::with_branch(&d, &root);
        assert_eq!(translate(&mut d, &map[1..2], 5.0, 5.0), 1);
        mind::toggle(&mut d, &map[1]);
        assert_eq!(translate(&mut d, &map[1..2], 5.0, 5.0), 3);
    }

    #[test]
    fn what_is_hidden_keeps_its_place_when_everything_is_arranged() {
        for how in [Arrange::Grid, Arrange::Row, Arrange::Column, Arrange::Flow, Arrange::Organic] {
            let mut b = board();
            let mut d = draft(&mut b);
            let root = mind::from_outline(&mut d, "# m\n- a\n  - a1\n    - a2\n- b", 0.0, 0.0).unwrap();
            mind::set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: false });
            let ids = mind::with_branch(&d, &root);
            let [a, a1] = ["a", "a1"].map(|t| d.nodes().find(|n| n.title() == t).unwrap().id.clone());
            mind::toggle(&mut d, &a);
            let group = d.put(sticky(-900.0, 0.0, 100.0, 100.0));
            d.update(&group, |n| n.kind = Kind::Group { title: "g".into() });
            d.update(&a1, |n| n.group = Some(group.clone()));
            let near = |d: &Draft<'_>| (rect(d, &a1).x0 - rect(d, &a).x0, rect(d, &a1).y0 - rect(d, &a).y0);
            let before = near(&d);
            let all: Vec<Id> = ids.iter().cloned().chain([group.clone()]).collect();
            arrange(&mut d, &all, how);
            assert!(close(near(&d), before), "{how:?}");
            align(&mut d, &all, Align::Bottom);
            assert!(close(near(&d), before), "{how:?}");
            translate(&mut d, &all, 7.0, 7.0);
            assert!(close(near(&d), before), "{how:?}");
            let shown: Vec<Id> = all.iter().filter(|id| !mind::hidden_in(&d).contains(*id)).cloned().collect();
            arrange(&mut d, &shown, how);
            assert_eq!(overlaps(&rects(&d, &shown), 0.0), 0, "{how:?}");
        }
    }

    #[test]
    fn a_central_topic_brings_its_map_and_another_topic_moves_alone() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = mind::from_outline(&mut d, "# m\n- a\n  - a1\n- b", 0.0, 0.0).unwrap();
        let ids = mind::with_branch(&d, &root);
        let before = rects(&d, &ids);
        assert_eq!(translate(&mut d, std::slice::from_ref(&root), 30.0, 5.0), 4);
        assert_eq!(rects(&d, &ids), before.iter().map(|r| r.moved(30.0, 5.0)).collect::<Vec<_>>());
        assert_eq!(mind::refresh(&mut d, &root), 0);
        assert_eq!(translate(&mut d, &ids, 1.0, 0.0), 4, "nothing moves twice");
        assert_eq!(translate(&mut d, &ids[1..2], 9.0, 0.0), 1);
        mind::set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: false });
        assert_eq!(translate(&mut d, std::slice::from_ref(&root), 30.0, 5.0), 1);
    }

    /// Maps of both kinds with closed branches, locked topics and topics in
    /// groups, next to other objects.
    #[test]
    fn random_maps_are_never_torn() {
        for seed in 0..60 {
            let mut dice = Dice(seed);
            let mut b = board();
            let mut d = draft(&mut b);
            let mut ids = Vec::new();
            for i in 0..8 {
                let mut node = sticky(dice.between(-900.0, 900.0), dice.between(-900.0, 900.0), 90.0, 60.0);
                if i % 3 == 0 {
                    node.kind = Kind::Group { title: "g".into() };
                }
                ids.push(d.put(node));
            }
            let mut roots = Vec::new();
            for auto in [true, false] {
                let lines: String = (0..10).map(|i| format!("{}- t{i}\n", "  ".repeat(dice.below(4)))).collect();
                let root = mind::from_outline(&mut d, &format!("# m\n{lines}"), 0.0, 0.0).unwrap();
                mind::set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto });
                for id in mind::with_branch(&d, &root) {
                    if dice.below(6) == 0 {
                        mind::toggle(&mut d, &id);
                    }
                    if dice.below(6) == 0 {
                        d.update(&id, |n| n.group = Some(ids[3 * dice.below(3)].clone()));
                    }
                    d.update(&id, |n| n.locked = dice.below(15) == 0);
                }
                roots.push(root);
            }
            ids.extend(roots.iter().flat_map(|root| mind::with_branch(&d, root)));
            let how =
                [Arrange::Grid, Arrange::Row, Arrange::Column, Arrange::Flow, Arrange::Organic][seed as usize % 5];
            let some: Vec<Id> = ids.iter().filter(|_| seed % 2 == 0 || dice.below(3) > 0).cloned().collect();
            let hidden = mind::hidden_in(&d);
            let before: HashMap<Id, Node> = d.nodes().map(|n| (n.id.clone(), n.clone())).collect();
            let is_free = |id: &Id| !before[id].locked;
            arrange(&mut d, &some, how);
            for (id, old) in &before {
                assert!(is_free(id) || rect(&d, id) == old.rect(), "seed {seed}");
                if let Some(parent) = old.topic_parent().filter(|p| hidden.contains(id) && is_free(id) && is_free(p)) {
                    let by = |id: &Id| (rect(&d, id).x0 - before[id].x, rect(&d, id).y0 - before[id].y);
                    assert!(close(by(id), by(parent)), "seed {seed}: {}", old.title());
                }
            }
            assert_eq!(arrange(&mut d, &some, how), 0, "seed {seed}");
            if mind::with_branch(&d, &roots[0]).iter().all(is_free) {
                assert_eq!(mind::refresh(&mut d, &roots[0]), 0, "seed {seed}");
            }
            d.commit().unwrap();
        }
    }

    #[test]
    fn a_new_group_fits_its_members_and_stands_behind_them() {
        let mut b = board();
        let mut d = draft(&mut b);
        let ids = [d.put(sticky(0.0, 0.0, 100.0, 100.0)), d.put(sticky(200.0, 50.0, 100.0, 100.0))];
        let outer = group(&mut d, &ids, "Outer").unwrap();
        assert_eq!(
            rect(&d, &outer),
            Rect::new(-GROUP_PAD, -GROUP_PAD - GROUP_HEAD, 300.0 + GROUP_PAD, 150.0 + GROUP_PAD)
        );
        let inner = group(&mut d, &[ids[0].clone(), Id::new("k")], "Inner").unwrap();
        let z = |d: &Draft<'_>, id: &Id| d.node(id).unwrap().z;
        assert_eq!(d.node(&inner).unwrap().group, Some(outer.clone()));
        assert!(z(&d, &outer) < z(&d, &inner) && z(&d, &inner) < z(&d, &ids[0]));
        assert!(group(&mut d, &[], "x").is_none() && group(&mut d, &[Id::new("k")], "x").is_none());
        d.commit().unwrap();
    }

    #[test]
    fn grouping_a_central_topic_takes_the_whole_map() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = mind::from_outline(&mut d, "# m\n- a\n  - a1\n- b", 0.0, 0.0).unwrap();
        let made = group(&mut d, std::slice::from_ref(&root), "Map").unwrap();
        let map = mind::with_branch(&d, &root);
        assert!(map.iter().all(|id| rect(&d, &made).contains(rect(&d, id))));
        let new = mind::add_child(&mut d, &map[1], "later").unwrap();
        assert_eq!(d.node(&new).unwrap().group, Some(made.clone()));
        assert_eq!(translate(&mut d, &[made], 40.0, 0.0), 6);
        assert_eq!(mind::refresh(&mut d, &root), 0);
    }

    #[test]
    fn a_free_place_is_free_and_no_closer_one_exists() {
        for seed in 0..60 {
            let mut dice = Dice(seed);
            let mut b = board();
            let mut d = draft(&mut b);
            for _ in 0..dice.below(60) {
                let (x, y) = (dice.between(-400.0, 400.0), dice.between(-400.0, 400.0));
                d.put(sticky(x, y, dice.between(20.0, 200.0), dice.between(20.0, 200.0)));
            }
            let near = Rect::new(0.0, 0.0, 120.0, 80.0);
            let free = |at: Rect| d.nodes().all(|n| !n.rect().touches(at.grow(16.0 - 1e-3)));
            let found = free_place(&d, near, 16.0);
            assert!(free(found) && close((found.width(), found.height()), (120.0, 80.0)));
            assert_eq!(free_place(&d, found, 16.0), found, "a free place is kept");
            let far = found.x0.hypot(found.y0);
            for _ in 0..3_000 {
                let (angle, reach) = (dice.between(0.0, std::f64::consts::TAU), dice.between(0.0, far - 0.01));
                assert!(far < 0.02 || !free(near.moved(angle.cos() * reach, angle.sin() * reach)), "seed {seed}");
            }
        }
    }

    #[test]
    fn a_packed_canvas_still_has_a_place_at_its_side() {
        let mut dice = Dice(5);
        let mut b = board();
        let mut d = draft(&mut b);
        for i in 0..3_000 {
            let mut node =
                sticky(f64::from(i % 60) * 90.0, f64::from(i / 60) * 90.0 + dice.between(0.0, 9.0), 90.0, 95.0);
            node.z = f64::from(i);
            d.put(node);
        }
        let near = Rect::new(4_000.0, 2_000.0, 4_200.0, 2_100.0);
        let found = free_place(&d, near, 16.0);
        assert!(d.nodes().all(|n| !n.rect().touches(found.grow(16.0 - 1e-3))));
        assert!((found.x0 - 5_416.0).abs() < 1.0, "the right side is closest: {found:?}");
    }

    #[test]
    fn a_new_object_prefers_the_right_and_may_stand_in_its_group() {
        let mut b = board();
        let mut d = draft(&mut b);
        let note = d.put(sticky(0.0, 0.0, 100.0, 100.0));
        let near = rect(&d, &note);
        assert_eq!(free_place(&d, near, 20.0), near.moved(120.0, 0.0));
        let made = group(&mut d, &[note], "").unwrap();
        d.update(&made, |n| (n.w, n.h) = (600.0, 600.0));
        assert_eq!(free_place(&d, near, 20.0), near.moved(120.0, 0.0));
        let outside = Rect::new(-90.0, 0.0, -10.0, 80.0);
        assert!(!free_place(&d, outside, 20.0).touches(rect(&d, &made)));
    }
}
