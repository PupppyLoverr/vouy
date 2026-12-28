use super::board::{Board, Draft};
use super::layout::free_place;
use super::model::{Kind, Node, Rect, Side, TreeDirection, TreeLayout};
use super::route::{self, Path};
use super::svg::{BOLD, letter_width, wrap};
use crate::Id;
use std::collections::{HashMap, HashSet, VecDeque};

/// Room between a topic and the next level.
pub const LEVEL_GAP: f64 = 56.0;
/// Room between two topics with the same parent.
pub const SIBLING_GAP: f64 = 16.0;
/// Room between neighbours that have different parents.
pub const BRANCH_GAP: f64 = 28.0;

/// More lines than this are not turned into a map.
pub const MAX_OUTLINE_LINES: usize = 5_000;
const DEEPEST: usize = 200;
const DONE: &str = "done";
/// On a central topic whose branches are all on its right, but some of them
/// belong on the left as soon as the map is laid out.
const SPLIT: &str = "split";
/// A layout leaves topics alone that are this close to their place.
const CLOSE: f64 = 0.011;

/// The children of every topic, in sibling order.
pub fn children_map(board: &Board) -> HashMap<Id, Vec<Id>> {
    children_of(board.nodes())
}

pub fn children_of<'a>(nodes: impl Iterator<Item = &'a Node>) -> HashMap<Id, Vec<Id>> {
    let mut found: HashMap<Id, Vec<(f64, Id)>> = HashMap::new();
    for node in nodes {
        if let Kind::Topic { parent: Some(parent), order, .. } = &node.kind {
            found.entry(parent.clone()).or_default().push((*order, node.id.clone()));
        }
    }
    found
        .into_iter()
        .map(|(parent, mut list)| {
            list.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            (parent, list.into_iter().map(|(_, id)| id).collect())
        })
        .collect()
}

type Children = HashMap<Id, Vec<Id>>;

fn below<'a>(children: &'a Children, id: &Id) -> &'a [Id] {
    children.get(id).map_or(&[], Vec::as_slice)
}

/// The central topic above `topic`, or `topic` itself when it is one.
pub fn root_of(draft: &Draft<'_>, topic: &Id) -> Option<Id> {
    climb(draft, topic).map(|(root, _)| root)
}

/// The central topic and how many levels `topic` is below it.
fn climb(draft: &Draft<'_>, topic: &Id) -> Option<(Id, usize)> {
    let mut at = draft.node(topic).filter(|n| n.is_topic())?;
    for level in 0..=super::model::Limits::NODES {
        match at.topic_parent() {
            Some(parent) => at = draft.node(parent).filter(|n| n.is_topic())?,
            None => return Some((at.id.clone(), level)),
        }
    }
    None
}

/// How the map with this central topic is laid out.
pub fn layout_of(draft: &Draft<'_>, root: &Id) -> TreeLayout {
    match draft.node(root).map(|n| &n.kind) {
        Some(Kind::Topic { layout, .. }) => layout.unwrap_or_default(),
        _ => TreeLayout::default(),
    }
}

/// `topic` and everything below it, also inside closed branches.
pub fn with_branch(draft: &Draft<'_>, topic: &Id) -> Vec<Id> {
    branch_levels(&children_of(draft.nodes()), topic).into_iter().map(|(id, _)| id).collect()
}

/// A branch level by level, with the depth of each topic in it.
fn branch_levels(children: &Children, topic: &Id) -> Vec<(Id, usize)> {
    let mut seen = HashSet::from([topic.clone()]);
    let mut out = vec![(topic.clone(), 0)];
    let mut at = 0;
    while let Some((id, level)) = out.get(at).cloned() {
        out.extend(below(children, &id).iter().filter(|c| seen.insert((*c).clone())).map(|c| (c.clone(), level + 1)));
        at += 1;
    }
    out
}

/// Topics inside a closed branch, as they would be after this draft.
pub fn hidden_in(draft: &Draft<'_>) -> HashSet<Id> {
    let mut open: Vec<Id> = draft.nodes().filter(|n| is_closed(n)).map(|n| n.id.clone()).collect();
    if open.is_empty() {
        return HashSet::new();
    }
    let children = children_of(draft.nodes());
    let mut out = HashSet::new();
    while let Some(id) = open.pop() {
        open.extend(below(&children, &id).iter().filter(|c| out.insert((*c).clone())).cloned());
    }
    out
}

/// The font size of a topic at this distance from the central one.
pub fn topic_font(level: usize) -> f64 {
    match level {
        0 => 20.0,
        1 => 16.0,
        _ => 14.0,
    }
}

/// The room between the border of a topic and its text, across and down.
pub fn topic_padding(level: usize) -> (f64, f64) {
    if level == 0 { (22.0, 14.0) } else { (14.0, 9.0) }
}

/// How narrow and how wide a topic may get.
pub fn topic_widths(level: usize) -> (f64, f64) {
    if level == 0 { (120.0, 320.0) } else { (56.0, 260.0) }
}

/// A guess at the size of a topic with this text, for places that cannot
/// measure it. It is on the generous side.
pub fn topic_size(text: &str, level: usize) -> (f64, f64) {
    let letter = topic_font(level) * 1.08 * if level < 2 { BOLD } else { 1.0 };
    let advance = |c| letter_width(c) * letter;
    let (px, py) = topic_padding(level);
    let (least, most) = topic_widths(level);
    let (lines, _) = wrap(text, most - 2.0 * px, 200, advance);
    let widest = lines.iter().map(|l| l.chars().map(advance).sum::<f64>()).fold(0.0, f64::max);
    let line = (topic_font(level) * 1.4).round();
    ((widest + 2.0 * px).ceil().clamp(least, most), lines.len() as f64 * line + 2.0 * py)
}

/// Sets the size of a topic from its text with [`topic_size`].
pub fn fit_text(draft: &mut Draft<'_>, topic: &Id) -> bool {
    let Some((_, level)) = climb(draft, topic) else { return false };
    draft.update(topic, |n| (n.w, n.h) = topic_size(n.kind.text().unwrap_or(""), level))
}

/// Starts a map with a central topic around `x`, `y`.
pub fn create(draft: &mut Draft<'_>, text: &str, x: f64, y: f64) -> Id {
    let kind = Kind::Topic {
        text: text.into(),
        parent: None,
        order: 0.0,
        collapsed: false,
        left: false,
        layout: Some(TreeLayout::default()),
    };
    let (w, h) = topic_size(text, 0);
    draft.put(Node::new(kind, x - w / 2.0, y - h / 2.0).sized(w, h))
}

/// Adds a topic below `parent`, after its other children, and opens a closed
/// branch. With automatic layout the map is laid out again.
pub fn add_child(draft: &mut Draft<'_>, parent: &Id, text: &str) -> Option<Id> {
    insert(draft, parent, None, text)
}

/// Adds a topic right after `topic`. A central topic gets a child instead.
pub fn add_sibling(draft: &mut Draft<'_>, topic: &Id, text: &str) -> Option<Id> {
    match draft.node(topic)?.topic_parent().cloned() {
        Some(parent) => insert(draft, &parent, Some(topic), text),
        None => insert(draft, topic, None, text),
    }
}

fn insert(draft: &mut Draft<'_>, parent: &Id, after: Option<&Id>, text: &str) -> Option<Id> {
    let (root, level) = climb(draft, parent)?;
    if level >= DEEPEST {
        return None;
    }
    open(draft, parent);
    let children = children_of(draft.nodes());
    let siblings = below(&children, parent);
    let index = after.and_then(|id| siblings.iter().position(|s| s == id)).map_or(siblings.len(), |i| i + 1);
    let order = order_at(draft, siblings, index);
    let layout = layout_of(draft, &root);
    let left = *parent == root
        && layout.direction == TreeDirection::Both
        && match after {
            Some(id) => is_left(draft, id),
            None => lighter_side(draft, &children, siblings),
        };
    let (w, h) = topic_size(text, level + 1);
    let near = siblings[..index].iter().rev().find(|s| *parent != root || is_left(draft, s) == left);
    let place = beside(draft, &root, parent, near, left, (w, h))?;
    let place = if layout.auto { place } else { free_place(draft, place, SIBLING_GAP) };
    let kind =
        Kind::Topic { text: text.into(), parent: Some(parent.clone()), order, collapsed: false, left, layout: None };
    let above = draft.node(parent)?;
    let mut node = Node::new(kind, place.x0, place.y0).sized(w, h).tinted(above.tint);
    node.group = above.group.clone();
    let id = draft.put(node);
    refresh(draft, &id);
    Some(id)
}

/// The natural place for a new topic: after `near`, or next to its parent.
fn beside(
    draft: &Draft<'_>,
    root: &Id,
    parent: &Id,
    near: Option<&Id>,
    left: bool,
    (w, h): (f64, f64),
) -> Option<Rect> {
    let above = draft.node(parent)?.rect();
    let left = if parent == root { left } else { side_at(draft, parent, root).unwrap_or(left) };
    let growing = match layout_of(draft, root).direction {
        TreeDirection::Down => Side::Bottom,
        TreeDirection::Both if left => Side::Left,
        _ => Side::Right,
    };
    let near = near.and_then(|id| draft.node(id)).map(Node::rect);
    let (cx, cy) = above.center();
    let (x, y) = match (growing, near) {
        (Side::Bottom, Some(near)) => (near.x1 + SIBLING_GAP, near.y0),
        (Side::Bottom, None) => (cx - w / 2.0, above.y1 + LEVEL_GAP),
        (Side::Left, Some(near)) => (near.x1 - w, near.y1 + SIBLING_GAP),
        (Side::Left, None) => (above.x0 - LEVEL_GAP - w, cy - h / 2.0),
        (_, Some(near)) => (near.x0, near.y1 + SIBLING_GAP),
        (_, None) => (above.x1 + LEVEL_GAP, cy - h / 2.0),
    };
    Some(Rect::new(x, y, x + w, y + h))
}

fn is_left(draft: &Draft<'_>, topic: &Id) -> bool {
    matches!(draft.node(topic).map(|n| &n.kind), Some(Kind::Topic { left: true, .. }))
}

fn set_left(draft: &mut Draft<'_>, topic: &Id, to: bool) {
    if is_left(draft, topic) != to {
        draft.update(topic, |n| {
            if let Kind::Topic { left, .. } = &mut n.kind {
                *left = to;
            }
        });
    }
}

/// Whether `topic` stands to the left of `root`, or `None` when it is above,
/// below or on it.
fn side_at(draft: &Draft<'_>, topic: &Id, root: &Id) -> Option<bool> {
    let (at, root) = (draft.node(topic)?.rect(), draft.node(root)?.rect());
    if at.x1 <= root.x0 {
        Some(true)
    } else if at.x0 >= root.x1 {
        Some(false)
    } else {
        None
    }
}

/// True when the left side has less in it than the right side.
fn lighter_side(draft: &Draft<'_>, children: &Children, siblings: &[Id]) -> bool {
    let weight = |left: bool| -> f64 {
        siblings.iter().filter(|s| is_left(draft, s) == left).map(|s| weight(draft, children, s)).sum()
    };
    weight(true) < weight(false)
}

/// About how much room a branch takes from its first to its last topic.
fn weight(draft: &Draft<'_>, children: &Children, topic: &Id) -> f64 {
    let mut total = 0.0;
    let mut open = vec![topic];
    while let Some(node) = open.pop().and_then(|id| draft.node(id)) {
        match below(children, &node.id) {
            list if !list.is_empty() && !is_closed(node) => open.extend(list),
            _ => total += node.h + SIBLING_GAP,
        }
    }
    total
}

pub(super) fn is_closed(node: &Node) -> bool {
    matches!(node.kind, Kind::Topic { collapsed: true, .. })
}

/// An order value for place `index` among `siblings`. They get new numbers
/// when there is no room left between two of them.
fn order_at(draft: &mut Draft<'_>, siblings: &[Id], index: usize) -> f64 {
    let order = |draft: &Draft<'_>, at: Option<&Id>| match draft.node(at?).map(|n| &n.kind) {
        Some(Kind::Topic { order, .. }) => Some(*order),
        _ => None,
    };
    let before = order(draft, index.checked_sub(1).and_then(|i| siblings.get(i)));
    let after = order(draft, siblings.get(index));
    let wanted = match (before, after) {
        (None, None) => 0.0,
        (Some(b), None) => b + 1.0,
        (None, Some(a)) => a - 1.0,
        (Some(b), Some(a)) => b + (a - b) / 2.0,
    };
    if before.is_none_or(|b| b < wanted) && after.is_none_or(|a| wanted < a) {
        return wanted;
    }
    for (i, id) in siblings.iter().enumerate() {
        let place = if i < index { i } else { i + 1 };
        draft.update(id, |n| {
            if let Kind::Topic { order, .. } = &mut n.kind {
                *order = place as f64;
            }
        });
    }
    index as f64
}

fn open(draft: &mut Draft<'_>, topic: &Id) {
    if draft.node(topic).is_some_and(is_closed) {
        draft.update(topic, |n| {
            if let Kind::Topic { collapsed, .. } = &mut n.kind {
                *collapsed = false;
            }
        });
    }
}

/// Opens or closes a branch. A topic without children has none to close.
pub fn toggle(draft: &mut Draft<'_>, topic: &Id) -> bool {
    if !draft.nodes().any(|n| n.topic_parent() == Some(topic)) {
        return false;
    }
    let done = draft.update(topic, |n| {
        if let Kind::Topic { collapsed, .. } = &mut n.kind {
            *collapsed = !*collapsed;
        }
    });
    refresh(draft, topic);
    done
}

/// Puts `topic` and its branch below `parent`, at `index` among the other
/// children. `None` for the parent makes it a central topic of its own.
/// Around a central topic, the branch goes to the side it stands on.
pub fn connect(draft: &mut Draft<'_>, topic: &Id, parent: Option<&Id>, index: Option<usize>) -> bool {
    let Some((old_root, old_level)) = climb(draft, topic) else { return false };
    let children = children_of(draft.nodes());
    let branch = branch_levels(&children, topic);
    let Some(parent) = parent else { return old_root == *topic || detach(draft, topic, &old_root, old_level, &branch) };
    let Some((root, level)) = climb(draft, parent) else { return false };
    let height = branch.last().map_or(0, |(_, level)| *level);
    if branch.iter().any(|(id, _)| id == parent) || level + 1 + height > DEEPEST {
        return false;
    }
    let siblings: Vec<Id> = below(&children, parent).iter().filter(|s| *s != topic).cloned().collect();
    let place = order_at(draft, &siblings, index.unwrap_or(siblings.len()).min(siblings.len()));
    let layout = layout_of(draft, &root);
    let side = *parent == root
        && layout.direction == TreeDirection::Both
        && side_at(draft, topic, &root).unwrap_or_else(|| lighter_side(draft, &children, &siblings));
    if old_root == *topic {
        branch.iter().filter(|(_, level)| *level == 1).for_each(|(id, _)| set_left(draft, id, false));
    }
    let above = parent.clone();
    draft.update(topic, |n| {
        if let Kind::Topic { parent, order, left, layout, .. } = &mut n.kind {
            (*parent, *order, *left, *layout) = (Some(above), place, side, None);
        }
    });
    if layout.auto {
        let group = draft.node(parent).and_then(|n| n.group.clone());
        for (id, _) in branch.iter().filter(|_| root != old_root) {
            draft.update(id, |n| n.group = group.clone());
        }
    }
    resize(draft, &branch, old_level, level + 1);
    open(draft, parent);
    refresh(draft, topic);
    if old_root != root && old_root != *topic {
        refresh(draft, &old_root);
    }
    true
}

fn detach(draft: &mut Draft<'_>, topic: &Id, old_root: &Id, old_level: usize, branch: &[(Id, usize)]) -> bool {
    let old = layout_of(draft, old_root);
    let was_left = side_at(draft, topic, old_root).unwrap_or(false);
    draft.update(topic, |n| {
        if let Kind::Topic { parent, order, left, layout, .. } = &mut n.kind {
            (*parent, *order, *left, *layout) = (None, 0.0, false, Some(old));
        }
    });
    for (id, _) in branch.iter().filter(|(_, level)| *level == 1) {
        set_left(draft, id, was_left && old.direction == TreeDirection::Both);
    }
    resize(draft, branch, old_level, 0);
    if old.auto {
        refresh(draft, old_root);
        refresh(draft, topic);
        step_aside(draft, topic, branch);
    }
    true
}

/// Moves a map that was just cut off out of the way of everything else.
fn step_aside(draft: &mut Draft<'_>, root: &Id, branch: &[(Id, usize)]) {
    let ids: HashSet<&Id> = branch.iter().map(|(id, _)| id).collect();
    let hidden = hidden_in(draft);
    let visible = branch.iter().filter(|(id, _)| !hidden.contains(id)).filter_map(|(id, _)| draft.node(id));
    let Some(bounds) = visible.map(Node::rect).reduce(Rect::union) else { return };
    let place = super::layout::free_place_among(draft, bounds, BRANCH_GAP, |n| ids.contains(&n.id));
    if place != bounds && !draft.node(root).is_some_and(|n| n.locked) {
        let all: Vec<Id> = branch.iter().map(|(id, _)| id.clone()).collect();
        super::layout::translate(draft, &all, place.x0 - bounds.x0, place.y0 - bounds.y0);
    }
}

/// Gives topics whose level changed the size for their new level, unless a
/// person or a better measure chose their size.
fn resize(draft: &mut Draft<'_>, branch: &[(Id, usize)], old: usize, new: usize) {
    for (id, level) in branch.iter().take_while(|(_, level)| *level < 2) {
        let Some(node) = draft.node(id) else { continue };
        let text = node.kind.text().unwrap_or("");
        let (before, after) = (topic_size(text, old + level), topic_size(text, new + level));
        if before != after && (node.w, node.h) == before {
            draft.update(id, |n| (n.w, n.h) = after);
        }
    }
}

/// Removes a topic with its branch and closes the gap it leaves.
pub fn remove(draft: &mut Draft<'_>, topic: &Id) -> bool {
    let Some(node) = draft.node(topic).filter(|n| n.is_topic()) else { return false };
    let parent = node.topic_parent().cloned();
    draft.remove(topic);
    if let Some(parent) = parent {
        refresh(draft, &parent);
    }
    true
}

/// The place among the children of `parent` that belongs to a topic dropped
/// at `x`, `y`, for [`connect`].
pub fn index_at(draft: &Draft<'_>, parent: &Id, topic: &Id, x: f64, y: f64) -> usize {
    let children = children_of(draft.nodes());
    let siblings: Vec<&Node> =
        below(&children, parent).iter().filter(|s| *s != topic).filter_map(|s| draft.node(s)).collect();
    let Some((root, _)) = climb(draft, parent) else { return siblings.len() };
    let direction = layout_of(draft, &root).direction;
    let two_sided = root == *parent && direction == TreeDirection::Both;
    let left = draft.node(&root).is_some_and(|n| x < n.center().0);
    let is_before = |n: &Node| if direction == TreeDirection::Down { n.center().0 < x } else { n.center().1 < y };
    let mine = |n: &Node| !two_sided || is_left(draft, &n.id) == left;
    let last_before = siblings.iter().rposition(|n| mine(n) && is_before(n)).map(|i| i + 1);
    last_before.or_else(|| siblings.iter().position(|n| mine(n))).unwrap_or(siblings.len())
}

/// Lays the map out again if its layout is automatic. Returns how many topics
/// moved.
pub fn refresh(draft: &mut Draft<'_>, topic: &Id) -> usize {
    match root_of(draft, topic) {
        Some(root) if layout_of(draft, &root).auto => lay_out(draft, &root),
        _ => 0,
    }
}

/// Lays the map out now, whatever its setting is. The central topic stays
/// where it is, and so do locked topics. The others make room for the first
/// locked one on each side, but not for more of them. Topics that a person
/// moved to the other side of the centre stay on that side.
pub fn tidy(draft: &mut Draft<'_>, topic: &Id) -> usize {
    let Some(root) = root_of(draft, topic) else { return 0 };
    let TreeLayout { direction, auto } = layout_of(draft, &root);
    let is_split = draft.node(&root).is_some_and(|n| n.extra.contains_key(SPLIT));
    if direction == TreeDirection::Both && !auto {
        for id in below(&children_of(draft.nodes()), &root) {
            if let Some(left) = side_at(draft, id, &root).filter(|left| *left || !is_split) {
                set_left(draft, id, left);
            }
        }
    }
    lay_out(draft, &root)
}

/// Turns automatic layout on or off for the map that `topic` is in.
pub fn set_layout(draft: &mut Draft<'_>, topic: &Id, layout: TreeLayout) -> usize {
    let Some(root) = root_of(draft, topic) else { return 0 };
    let old = layout_of(draft, &root);
    if layout.direction == TreeDirection::Both && old.direction != TreeDirection::Both {
        let children = children_of(draft.nodes());
        let list = below(&children, &root);
        if !list.iter().any(|c| is_left(draft, c)) {
            balance(draft, &children, &root);
        }
        if old.direction == TreeDirection::Right {
            draft.update(&root, |n| drop(n.extra.insert(SPLIT.into(), true.into())));
        }
    }
    let moved = if layout.auto && !old.auto && layout.direction == old.direction { tidy(draft, &root) } else { 0 };
    draft.update(&root, |n| {
        if let Kind::Topic { layout: kept, .. } = &mut n.kind {
            *kept = Some(layout);
        }
    });
    moved + refresh(draft, &root)
}

/// Splits the branches of a central topic so that both sides are about as
/// full. The first ones stay on the right.
fn balance(draft: &mut Draft<'_>, children: &Children, root: &Id) {
    let list = below(children, root);
    let weights: Vec<f64> = list.iter().map(|c| weight(draft, children, c)).collect();
    let total: f64 = weights.iter().sum();
    let mut right = 0.0;
    let mut best = (f64::INFINITY, list.len());
    for (i, weight) in weights.iter().enumerate() {
        right += weight;
        let uneven = (total - 2.0 * right).abs();
        if uneven < best.0 + 1e-9 {
            best = (uneven, i + 1);
        }
    }
    for (i, id) in list.iter().enumerate() {
        set_left(draft, id, i >= best.1);
    }
}

/// Nobody has placed these branches yet: they all lie on the corner of the
/// central topic.
fn is_new(draft: &Draft<'_>, list: &[Id], root: &Id) -> bool {
    let corner = |id: &Id| draft.node(id).map(|n| (n.x, n.y));
    list.iter().all(|c| !is_left(draft, c) && corner(c) == corner(root))
}

fn lay_out(draft: &mut Draft<'_>, root: &Id) -> usize {
    let children = children_of(draft.nodes());
    let list = below(&children, root);
    let direction = layout_of(draft, root).direction;
    if direction == TreeDirection::Both && is_new(draft, list, root) {
        balance(draft, &children, root);
    }
    if list.is_empty() || draft.node(root).is_none_or(is_closed) {
        return 0;
    }
    if draft.node(root).is_some_and(|n| n.extra.contains_key(SPLIT)) {
        draft.update(root, |n| drop(n.extra.remove(SPLIT)));
    }
    let (left, right): (Vec<Id>, Vec<Id>) =
        list.iter().cloned().partition(|c| direction == TreeDirection::Both && is_left(draft, c));
    let growing = if direction == TreeDirection::Down { Side::Bottom } else { Side::Right };
    let mut moves = Vec::new();
    for (list, side) in [(right, growing), (left, Side::Left)] {
        if let Some(mut tree) = Tree::new(draft, &children, root, &list, side).filter(|_| !list.is_empty()) {
            tree.solve();
            tree.moves(draft, &children, &mut moves);
        }
    }
    for (id, x, y) in &moves {
        draft.update(id, |n| (n.x, n.y) = (*x, *y));
    }
    moves.len()
}

/// One topic while a map is laid out. `across` runs from sibling to sibling
/// and `down` runs from level to level, whichever way the map grows.
struct Cell {
    id: Id,
    parent: usize,
    first: usize,
    count: usize,
    across: f64,
    down: f64,
    top: f64,
    /// Place relative to the parent's own frame.
    place: f64,
    /// Moves the whole branch.
    slide: f64,
    shift: f64,
    change: f64,
    /// Where the outline of the branch goes on below its last topic.
    next: [Option<usize>; 2],
    /// The deepest topics at both edges of the branch, and the sum of the
    /// slides on the way to them.
    edge: [usize; 2],
    edge_slide: [f64; 2],
}

/// A tree with boxes of any size, placed in linear time by following the
/// outlines of neighbouring branches (van der Ploeg, "Drawing non-layered
/// tidy trees in linear time", 2014). Cells are stored level by level, so
/// parents come before their children and siblings are neighbours.
struct Tree {
    cells: Vec<Cell>,
    side: Side,
    root: Rect,
}

const BEFORE: usize = 0;
const AFTER: usize = 1;

impl Tree {
    fn new(draft: &Draft<'_>, children: &Children, root: &Id, list: &[Id], side: Side) -> Option<Self> {
        let rect = draft.node(root)?.rect();
        let mut tree = Self { cells: Vec::new(), side, root: rect };
        tree.cells.push(tree.cell(draft, root, 0)?);
        let mut open = VecDeque::from([(0, list)]);
        while let Some((parent, list)) = open.pop_front() {
            tree.cells[parent].first = tree.cells.len();
            for id in list {
                let Some(mut cell) = tree.cell(draft, id, parent) else { continue };
                cell.top = tree.cells[parent].top + tree.cells[parent].down;
                let at = tree.cells.len();
                tree.cells.push(cell);
                tree.cells[parent].count += 1;
                if !draft.node(id).is_some_and(is_closed) {
                    open.push_back((at, below(children, id)));
                }
            }
        }
        Some(tree)
    }

    fn cell(&self, draft: &Draft<'_>, id: &Id, parent: usize) -> Option<Cell> {
        let node = draft.node(id)?;
        let (across, down) = if self.side == Side::Bottom { (node.w, node.h) } else { (node.h, node.w) };
        Some(Cell {
            id: id.clone(),
            parent,
            first: 0,
            count: 0,
            across,
            down: down + LEVEL_GAP,
            top: 0.0,
            place: 0.0,
            slide: 0.0,
            shift: 0.0,
            change: 0.0,
            next: [None; 2],
            edge: [0; 2],
            edge_slide: [0.0; 2],
        })
    }

    fn children(&self, at: usize) -> std::ops::Range<usize> {
        self.cells[at].first..self.cells[at].first + self.cells[at].count
    }

    fn bottom(&self, at: usize) -> f64 {
        self.cells[at].top + self.cells[at].down
    }

    fn solve(&mut self) {
        for at in (0..self.cells.len()).rev() {
            self.join(at);
        }
        let mut sums = vec![0.0; self.cells.len()];
        for at in 0..self.cells.len() {
            sums[at] = self.cells[at].slide + if at == 0 { 0.0 } else { sums[self.cells[at].parent] };
            let (mut step, mut extra) = (0.0, 0.0);
            for child in self.children(at) {
                let cell = &mut self.cells[child];
                step += cell.shift;
                extra += step + cell.change;
                cell.slide += extra;
            }
        }
        for (cell, sum) in self.cells.iter_mut().zip(sums) {
            cell.place += sum;
        }
    }

    /// Pushes the finished branches below `at` next to each other and centres
    /// `at` on them.
    fn join(&mut self, at: usize) {
        let children = self.children(at);
        if children.is_empty() {
            self.cells[at].edge = [at; 2];
            return;
        }
        let (first, last) = (children.start, children.end - 1);
        let mut lows = vec![(self.bottom(self.cells[first].edge[BEFORE]), first)];
        for child in first + 1..=last {
            let low = self.bottom(self.cells[child].edge[AFTER]);
            self.separate(first, child, &lows);
            while lows.last().is_some_and(|(l, _)| low >= *l) {
                lows.pop();
            }
            lows.push((low, child));
        }
        let (a, b) = (&self.cells[first], &self.cells[last]);
        let middle = (a.place + a.slide + b.place + b.slide + b.across) / 2.0;
        let edge = [a.edge[BEFORE], b.edge[AFTER]];
        let edge_slide = [a.edge_slide[BEFORE], b.edge_slide[AFTER]];
        let cell = &mut self.cells[at];
        cell.place = middle - cell.across / 2.0;
        (cell.edge, cell.edge_slide) = (edge, edge_slide);
    }

    /// The next topic down along one edge of a branch.
    fn follow(&self, at: usize, edge: usize) -> Option<usize> {
        let children = self.children(at);
        if children.is_empty() {
            self.cells[at].next[edge]
        } else if edge == BEFORE {
            Some(children.start)
        } else {
            Some(children.end - 1)
        }
    }

    /// Moves `child` until its branch is clear of all branches before it.
    fn separate(&mut self, first: usize, child: usize, lows: &[(f64, usize)]) {
        let mut low = lows.len() - 1;
        let (mut before, mut before_sum) = (Some(child - 1), self.cells[child - 1].slide);
        let (mut mine, mut my_sum) = (Some(child), self.cells[child].slide);
        while let (Some(a), Some(b)) = (before, mine) {
            while low > 0 && self.bottom(a) > lows[low].0 {
                low -= 1;
            }
            let gap = if self.cells[a].parent == self.cells[b].parent { SIBLING_GAP } else { BRANCH_GAP };
            let overlap = before_sum + self.cells[a].place + self.cells[a].across + gap - my_sum - self.cells[b].place;
            if overlap > 0.0 {
                my_sum += overlap;
                self.push(child, lows[low].1, overlap);
            }
            let (a_end, b_end) = (self.bottom(a), self.bottom(b));
            if a_end <= b_end {
                before = self.follow(a, AFTER);
                before_sum += before.map_or(0.0, |n| self.cells[n].slide);
            }
            if a_end >= b_end {
                mine = self.follow(b, BEFORE);
                my_sum += mine.map_or(0.0, |n| self.cells[n].slide);
            }
        }
        match (before, mine) {
            (None, Some(rest)) => self.thread(first, child, rest, my_sum, BEFORE),
            (Some(rest), None) => self.thread(child, child - 1, rest, before_sum, AFTER),
            _ => {}
        }
    }

    /// Moves `child` and spreads the new room over the smaller branches
    /// between it and the one that was in its way.
    fn push(&mut self, child: usize, blocker: usize, by: f64) {
        let cell = &mut self.cells[child];
        cell.slide += by;
        cell.edge_slide.iter_mut().for_each(|s| *s += by);
        if blocker + 1 < child {
            let part = by / (child - blocker) as f64;
            cell.shift -= part;
            cell.change -= by - part;
            self.cells[blocker + 1].shift += part;
        }
    }

    /// Continues the outline of the short branch `short` with what is left of
    /// the outline of `long`.
    fn thread(&mut self, short: usize, long: usize, rest: usize, sum: f64, edge: usize) {
        let end = self.cells[short].edge[edge];
        let off = sum - self.cells[rest].slide - self.cells[short].edge_slide[edge];
        let cell = &mut self.cells[end];
        cell.next[edge] = Some(rest);
        cell.slide += off;
        cell.place -= off;
        self.cells[short].edge[edge] = self.cells[long].edge[edge];
        self.cells[short].edge_slide[edge] = self.cells[long].edge_slide[edge];
    }

    /// Where a topic belongs on the canvas.
    fn target(&self, cell: &Cell, node: &Node) -> Rect {
        let across = cell.place - self.cells[0].place - self.cells[0].across / 2.0;
        let (cx, cy) = self.root.center();
        let (x, y) = match self.side {
            Side::Bottom => (cx + across, self.root.y0 + cell.top),
            Side::Left => (self.root.x1 - cell.top - node.w, cy + across),
            _ => (self.root.x0 + cell.top, cy + across),
        };
        Rect::new(x, y, x + node.w, y + node.h)
    }

    /// How far everything moves from sibling to sibling so that the first
    /// locked topic among the others gets the place where it is.
    fn anchor(&self, draft: &Draft<'_>) -> (f64, f64) {
        let placed = || self.cells.iter().skip(1).filter_map(|c| draft.node(&c.id).map(|n| (n, self.target(c, n))));
        let locked: Vec<(&Node, Rect)> = placed().filter(|(node, _)| node.locked).collect();
        let Some(all) = placed().map(|(_, at)| at).reduce(Rect::union).filter(|_| !locked.is_empty()) else {
            return (0.0, 0.0);
        };
        let held = locked.iter().find(|(node, _)| node.rect().touches(all));
        held.map_or((0.0, 0.0), |(node, at)| match self.side {
            Side::Bottom => (node.x - at.x0, 0.0),
            _ => (0.0, node.y - at.y0),
        })
    }

    /// Turns places into moves. What hangs below a locked topic stays next to
    /// it, and what a closed topic hides moves along with it.
    fn moves(&self, draft: &Draft<'_>, children: &Children, out: &mut Vec<(Id, f64, f64)>) {
        let mut carried = vec![self.anchor(draft); self.cells.len()];
        for (at, cell) in self.cells.iter().enumerate().skip(1) {
            let Some(node) = draft.node(&cell.id) else { continue };
            let Rect { x0: x, y0: y, .. } = self.target(cell, node);
            let by = carried[cell.parent];
            let (x, y) = (round(x + by.0), round(y + by.1));
            if node.locked {
                carried[at] = (by.0 + node.x - x, by.1 + node.y - y);
                continue;
            }
            carried[at] = by;
            if (x - node.x).abs() < CLOSE && (y - node.y).abs() < CLOSE {
                continue;
            }
            out.push((cell.id.clone(), x, y));
            if is_closed(node) {
                let inside =
                    branch_levels(children, &cell.id).into_iter().skip(1).filter_map(|(id, _)| draft.node(&id));
                let along = |n: &Node| (n.id.clone(), n.x + x - node.x, n.y + y - node.y);
                out.extend(inside.filter(|n| !n.locked).map(along));
            }
        }
    }
}

/// Keeps canvas files short.
fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// The branch below `topic` as a nested Markdown list, with the topic itself
/// as the heading.
pub fn to_outline(board: &Board, topic: &Id) -> String {
    let Some(root) = board.node(topic).filter(|n| n.is_topic()) else { return String::new() };
    let children = children_map(board);
    let title = one_line(root);
    let mut out = format!("# {title}{}\n", if title.ends_with('#') { " #" } else { "" });
    let mut open: Vec<(&Id, usize)> = below(&children, topic).iter().rev().map(|c| (c, 0)).collect();
    if !open.is_empty() {
        out.push('\n');
    }
    while let Some((id, level)) = open.pop() {
        if let Some(node) = board.node(id) {
            out.extend(std::iter::repeat_n("  ", level));
            out.push_str(format!("- {}", one_line(node)).trim_end());
            out.push('\n');
        }
        open.extend(below(&children, id).iter().rev().map(|c| (c, level + 1)));
    }
    out
}

fn one_line(node: &Node) -> String {
    let text = node.kind.text().unwrap_or("").trim().replace("lt;br>", "amp;lt;br>");
    let text = text.replace("<br>", "&lt;br>");
    let text = text.split('\n').map(str::trim).collect::<Vec<_>>().join("<br>");
    let mark = match node.extra.get(DONE).and_then(serde_json::Value::as_bool) {
        Some(true) => "[x] ",
        Some(false) => "[ ] ",
        None => "",
    };
    let unclear = text.starts_with('\\') || checkbox(&text).0.is_some() || is_rule(&format!("- {text}"));
    format!("{mark}{}{text}", if unclear { "\\" } else { "" })
}

/// Adds a map from an indented list, Markdown list or headings, laid out
/// around `x`, `y`. A ticked or open checkbox is kept as `done` on the topic.
/// `None` when there is nothing in it or more than [`MAX_OUTLINE_LINES`].
pub fn from_outline(draft: &mut Draft<'_>, outline: &str, x: f64, y: f64) -> Option<Id> {
    let entries = read_outline(outline)?;
    let single = entries.iter().filter(|e| e.level == 0).count() == 1;
    let title = if single { entries.first()?.text.as_str() } else { "Mind map" };
    let root = create(draft, title, x, y);
    let (corner, mut z) = draft.node(&root).map(|n| ((n.x, n.y), n.z))?;
    let mut path = vec![root.clone()];
    let mut counts = vec![0_u32];
    for (at, entry) in entries.iter().enumerate() {
        let level = entry.level + usize::from(!single);
        let done = entry.done.map(|done| (DONE.to_string(), done.into()));
        if at == 0 && single {
            draft.update(&root, |n| n.extra.extend(done));
            continue;
        }
        path.truncate(level);
        counts.truncate(level);
        let (Some(parent), Some(count)) = (path.last().cloned(), counts.last_mut()) else { continue };
        let kind = Kind::Topic {
            text: entry.text.clone(),
            parent: Some(parent),
            order: f64::from(*count),
            collapsed: false,
            left: false,
            layout: None,
        };
        *count += 1;
        z += 1.0;
        let (w, h) = topic_size(&entry.text, level);
        let mut node = Node::new(kind, corner.0, corner.1).sized(w, h);
        node.z = z;
        node.extra.extend(done);
        path.push(draft.put(node));
        counts.push(0);
    }
    lay_out(draft, &root);
    Some(root)
}

struct Entry {
    level: usize,
    text: String,
    done: Option<bool>,
}

/// What a line hangs on. Text without a marker comes before a list item with
/// the same indent, so that `Title` followed by `- item` makes a parent.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Depth {
    Heading(u8),
    Item(usize, bool),
}

fn read_outline(outline: &str) -> Option<Vec<Entry>> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut path: Vec<Depth> = Vec::new();
    // The column where the text of the last list item starts.
    let mut content = None;
    for (count, line) in crate::markdown::lines(outline.trim_start_matches('\u{feff}')).enumerate() {
        if count >= MAX_OUTLINE_LINES {
            return None;
        }
        let text = line.text.trim();
        if line.code {
            if !text.starts_with("```") && !text.starts_with("~~~") {
                append(&mut entries, text);
            }
            continue;
        }
        if text.is_empty() || is_rule(text) {
            continue;
        }
        let indent = indent_of(line.text);
        let (depth, rest) = if let Some(level) = crate::markdown::heading_level(text) {
            content = None;
            (Depth::Heading(level), heading_text(&text[usize::from(level)..]))
        } else if let Some(skip) = marker(text) {
            content = Some(indent + skip);
            (Depth::Item(indent, true), text[skip..].trim())
        } else if content.is_some_and(|c| indent >= c) {
            append(&mut entries, text);
            continue;
        } else {
            content = None;
            (Depth::Item(indent, false), text)
        };
        let (done, rest) = checkbox(rest);
        while path.last().is_some_and(|above| *above >= depth) {
            path.pop();
        }
        entries.push(Entry { level: path.len().min(DEEPEST), text: clean(rest), done });
        path.push(depth);
    }
    (!entries.is_empty()).then_some(entries)
}

fn append(entries: &mut [Entry], text: &str) {
    if let Some(last) = entries.last_mut().filter(|_| !text.is_empty()) {
        last.text.push('\n');
        last.text.push_str(text);
    }
}

fn indent_of(line: &str) -> usize {
    let mut column = 0;
    for c in line.chars() {
        match c {
            '\t' => column += 4 - column % 4,
            c if c.is_whitespace() => column += 1,
            _ => break,
        }
    }
    column
}

/// The length of a list marker with the space after it. The text of an item
/// may be empty.
fn marker(text: &str) -> Option<usize> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (size, mark) = if digits == 0 { (1, "-*+•") } else { (digits + 1, ".)") };
    let sign = text[digits..].chars().next().filter(|c| mark.contains(*c) && digits <= 9)?;
    let size = size - 1 + sign.len_utf8();
    match text[size..].chars().next() {
        None => Some(size),
        Some(c) if c.is_whitespace() => Some(size + c.len_utf8()),
        Some(_) => None,
    }
}

fn is_rule(text: &str) -> bool {
    let mut marks = text.chars().filter(|c| !c.is_whitespace());
    let Some(first) = marks.next().filter(|c| "-*_".contains(*c)) else { return false };
    marks.clone().count() >= 2 && marks.all(|c| c == first)
}

fn heading_text(text: &str) -> &str {
    let text = text.trim();
    let open = text.trim_end_matches('#');
    if open.is_empty() || open.ends_with(char::is_whitespace) { open.trim_end() } else { text }
}

fn checkbox(text: &str) -> (Option<bool>, &str) {
    for (mark, done) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
        if let Some(rest) = text.strip_prefix(mark)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            return (Some(done), rest.trim_start());
        }
    }
    (None, text)
}

/// Undoes what [`one_line`] did to keep a topic on one line.
fn clean(text: &str) -> String {
    let plain = text.strip_prefix('\\').filter(|rest| rest.starts_with(['\\', '[', '-'])).unwrap_or(text);
    plain.replace("<br>", "\n").replace("&lt;br>", "<br>").replace("amp;lt;br>", "lt;br>")
}

/// How far the line of a topic without a box is from the edge of its place.
pub const RULE: f64 = 4.0;

/// The line that joins a topic at `level` to the one above it. Topics without
/// a box are joined where the line under their words is, or over them when the
/// map grows down.
pub fn branch(parent: Rect, child: Rect, level: usize, direction: TreeDirection) -> Path {
    let down = direction == TreeDirection::Down;
    let ruled = |rect: Rect, level: usize| match level {
        0 | 1 => rect,
        _ if down => Rect::new(rect.x0, rect.y0 + RULE, rect.x1, rect.y1),
        _ => Rect::new(rect.x0, rect.y1 - RULE, rect.x1, rect.y1 - RULE),
    };
    route::branch(ruled(parent, level.saturating_sub(1)), ruled(child, level), direction)
}

/// Numbers that look random and are the same in every run.
#[cfg(test)]
pub(super) struct Dice(pub u64);

#[cfg(test)]
impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 up to, but not including, `end`.
    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }

    pub fn between(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Actor;
    use crate::canvas::model::{Info, Limits};

    fn board() -> Board {
        Board::new(Info::new("Test"))
    }

    fn draft(board: &mut Board) -> Draft<'_> {
        board.edit(Actor::Human, "Test")
    }

    fn place(draft: &Draft<'_>, id: &Id) -> (f64, f64) {
        draft.node(id).map(|n| (n.x, n.y)).unwrap()
    }

    fn rect(draft: &Draft<'_>, id: &Id) -> Rect {
        draft.node(id).unwrap().rect()
    }

    /// A map with topics of any size. Some branches are closed.
    fn random_map(draft: &mut Draft<'_>, dice: &mut Dice, count: usize, direction: TreeDirection) -> Id {
        let root = create(draft, "Middle", dice.between(-500.0, 500.0), 40.0);
        draft.update(&root, |n| {
            if let Kind::Topic { layout, .. } = &mut n.kind {
                *layout = Some(TreeLayout { direction, auto: true });
            }
        });
        let corner = place(draft, &root);
        let mut ids = vec![root.clone()];
        for i in 1..count {
            // Mostly recent parents, so that there are deep branches as well.
            let parent =
                if dice.below(3) == 0 { dice.below(ids.len()) } else { ids.len() - 1 - dice.below(ids.len().min(6)) };
            let kind = Kind::Topic {
                text: format!("Topic {i}"),
                parent: Some(ids[parent].clone()),
                order: i as f64,
                collapsed: dice.below(25) == 0,
                left: false,
                layout: None,
            };
            let mut node = Node::new(kind, corner.0, corner.1);
            (node.w, node.h, node.z) = (dice.between(20.0, 300.0), dice.between(10.0, 160.0), i as f64 + 1.0);
            ids.push(draft.put(node));
        }
        root
    }

    fn check_map(draft: &Draft<'_>, root: &Id) {
        let children = children_of(draft.nodes());
        let hidden = hidden_in(draft);
        let direction = layout_of(draft, root).direction;
        let shown: Vec<&Node> = draft.nodes().filter(|n| !hidden.contains(&n.id)).collect();
        for (i, a) in shown.iter().enumerate() {
            for b in &shown[i + 1..] {
                let grown = a.rect().grow(SIBLING_GAP / 2.0 - 0.02);
                assert!(!grown.touches(b.rect().grow(SIBLING_GAP / 2.0 - 0.02)), "{} covers {}", a.title(), b.title());
            }
        }
        for node in shown.iter().filter(|n| !is_closed(n)) {
            let all = below(&children, &node.id);
            let two_sided = node.id == *root && direction == TreeDirection::Both;
            for left in [false, true] {
                let list: Vec<Rect> =
                    all.iter().filter(|c| !two_sided || is_left(draft, c) == left).map(|c| rect(draft, c)).collect();
                let (Some(first), Some(last)) = (list.first(), list.last()) else { continue };
                let (cx, cy) = node.center();
                let down = direction == TreeDirection::Down;
                let middle = if down { (first.x0 + last.x1) / 2.0 - cx } else { (first.y0 + last.y1) / 2.0 - cy };
                assert!(middle.abs() < 0.02, "{} is {middle} off the middle", node.title());
                for pair in list.windows(2) {
                    let gap = if down { pair[1].x0 - pair[0].x1 } else { pair[1].y0 - pair[0].y1 };
                    assert!(gap > SIBLING_GAP - 0.02, "siblings keep their order and distance");
                }
                for child in &list {
                    let gap = if down {
                        child.y0 - node.rect().y1
                    } else {
                        (child.x0 - node.rect().x1).max(node.rect().x0 - child.x1)
                    };
                    assert!((gap - LEVEL_GAP).abs() < 0.02, "a level is {gap} away");
                }
            }
        }
    }

    #[test]
    fn random_maps_have_no_overlaps_and_parents_in_the_middle() {
        for seed in 0..60 {
            let mut dice = Dice(seed);
            let direction = [TreeDirection::Both, TreeDirection::Right, TreeDirection::Down][seed as usize % 3];
            let count = if seed < 6 { 500 } else { 1 + dice.below(120) };
            let mut b = board();
            let mut d = draft(&mut b);
            let root = random_map(&mut d, &mut dice, count, direction);
            let start = place(&d, &root);
            refresh(&mut d, &root);
            assert_eq!(place(&d, &root), start);
            check_map(&d, &root);
            assert_eq!(refresh(&mut d, &root), 0, "a second run changes nothing");
            d.commit().unwrap();
        }
    }

    #[test]
    fn neighbours_from_different_branches_stand_further_apart() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n  - a1\n  - a2\n- b\n  - b1\n  - b2", 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: true });
        let mut leaves: Vec<Rect> = d.nodes().filter(|n| n.title().len() == 2).map(Node::rect).collect();
        leaves.sort_by(|a, b| a.y0.total_cmp(&b.y0));
        let gaps: Vec<f64> = leaves.windows(2).map(|p| p[1].y0 - p[0].y1).collect();
        assert_eq!(gaps, [SIBLING_GAP, BRANCH_GAP, SIBLING_GAP]);
    }

    #[test]
    fn small_branches_between_large_ones_are_spread_evenly() {
        let mut b = board();
        let mut d = draft(&mut b);
        let big = "\n  - x".repeat(9);
        let root = from_outline(&mut d, &format!("# r\n- a{big}\n- s1\n- s2\n- s3\n- b{big}"), 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: true });
        check_map(&d, &root);
        let children = children_of(d.nodes());
        let rects: Vec<Rect> = children[&root].iter().map(|c| rect(&d, c)).collect();
        let gaps: Vec<f64> = rects.windows(2).map(|p| p[1].y0 - p[0].y1).collect();
        assert!(gaps.iter().all(|g| (g - gaps[0]).abs() < 0.02) && gaps[0] > 50.0, "{gaps:?}");
    }

    #[test]
    fn a_new_map_is_balanced_and_branches_keep_their_side() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n- b\n- c\n- d\n- e\n- f", 0.0, 0.0).unwrap();
        let sides = |d: &Draft<'_>| -> Vec<bool> {
            children_of(d.nodes())[&root].iter().map(|c| rect(d, c).x1 < rect(d, &root).x0).collect()
        };
        assert_eq!(sides(&d), [false, false, false, true, true, true]);
        let third = children_of(d.nodes())[&root][2].clone();
        for i in 0..20 {
            add_child(&mut d, &third, &format!("more {i}")).unwrap();
        }
        assert_eq!(sides(&d), [false, false, false, true, true, true]);
        add_child(&mut d, &root, "g").unwrap();
        assert_eq!(sides(&d), [false, false, false, true, true, true, true], "the emptier side gets it");
        let next = add_sibling(&mut d, &third, "h").unwrap();
        assert!(!is_left(&d, &next));
        assert_eq!(children_of(d.nodes())[&root][3], next);
        check_map(&d, &root);
    }

    #[test]
    fn topics_added_one_by_one_go_to_both_sides() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = create(&mut d, "r", 100.0, 50.0);
        assert_eq!(rect(&d, &root).center(), (100.0, 50.0));
        let ids: Vec<Id> = (0..4).map(|i| add_child(&mut d, &root, &format!("t{i}")).unwrap()).collect();
        assert_eq!(ids.iter().map(|i| is_left(&d, i)).collect::<Vec<_>>(), [false, true, false, true]);
        check_map(&d, &root);
        d.commit().unwrap();
    }

    #[test]
    fn a_map_without_automatic_layout_only_places_the_new_topic() {
        for direction in [TreeDirection::Both, TreeDirection::Right, TreeDirection::Down] {
            let mut b = board();
            let mut d = draft(&mut b);
            let root = random_map(&mut d, &mut Dice(7), 60, direction);
            set_layout(&mut d, &root, TreeLayout { direction, auto: false });
            let mut dice = Dice(1);
            let ids = with_branch(&d, &root);
            for id in &ids {
                d.update(id, |n| (n.x, n.y) = (dice.between(-3e3, 3e3), dice.between(-3e3, 3e3)));
                open(&mut d, id);
            }
            let before: Vec<_> = ids.iter().map(|id| place(&d, id)).collect();
            for id in ids.iter().step_by(7) {
                for new in [add_child(&mut d, id, "new"), add_sibling(&mut d, id, "next")] {
                    let at = rect(&d, &new.unwrap()).grow(SIBLING_GAP - 0.1);
                    let near = d.nodes().filter(|n| n.rect().touches(at)).count();
                    assert_eq!(near, 1, "it covers nothing and keeps a distance");
                }
            }
            connect(&mut d, &ids[30], Some(&ids[1]), None);
            toggle(&mut d, &ids[1]);
            refresh(&mut d, &root);
            assert_eq!(before, ids.iter().map(|id| place(&d, id)).collect::<Vec<_>>());
            d.commit().unwrap();
        }
    }

    #[test]
    fn a_new_topic_without_automatic_layout_stands_below_its_sibling() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = create(&mut d, "r", 0.0, 0.0);
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: false });
        let one = add_child(&mut d, &root, "one").unwrap();
        assert_eq!(rect(&d, &one).x0, rect(&d, &root).x1 + LEVEL_GAP);
        let two = add_child(&mut d, &root, "two").unwrap();
        assert_eq!((rect(&d, &two).x0, rect(&d, &two).y0), (rect(&d, &one).x0, rect(&d, &one).y1 + SIBLING_GAP));
    }

    #[test]
    fn tidying_keeps_topics_on_the_side_a_person_moved_them_to() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n- b\n- c\n- d", 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: false });
        let first = children_of(d.nodes())[&root][0].clone();
        d.update(&first, |n| n.x = -900.0);
        assert!(tidy(&mut d, &root) > 0);
        assert!(is_left(&d, &first));
        check_map(&d, &root);
        assert!(!layout_of(&d, &root).auto, "tidying once does not turn it on");
    }

    #[test]
    fn tidying_leaves_every_topic_on_the_right_when_a_person_put_it_there() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n- b", 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: false });
        let second = children_of(d.nodes())[&root][1].clone();
        assert!(is_left(&d, &second));
        d.update(&second, |n| n.x = 500.0);
        tidy(&mut d, &root);
        assert!(!is_left(&d, &second));
        check_map(&d, &root);
    }

    #[test]
    fn a_one_sided_map_gets_two_sides_when_it_is_tidied() {
        for old in [TreeDirection::Right, TreeDirection::Down] {
            let mut b = board();
            let mut d = draft(&mut b);
            let root = from_outline(&mut d, "# r\n- a\n- b\n- c\n- d", 0.0, 0.0).unwrap();
            for id in with_branch(&d, &root) {
                set_left(&mut d, &id, false);
            }
            set_layout(&mut d, &root, TreeLayout { direction: old, auto: true });
            let ids = children_of(d.nodes())[&root].clone();
            let before: Vec<_> = ids.iter().map(|id| place(&d, id)).collect();
            set_layout(&mut d, &root, TreeLayout { direction: old, auto: false });
            set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: false });
            assert_eq!(before, ids.iter().map(|id| place(&d, id)).collect::<Vec<_>>(), "nothing moves yet");
            d.update(&ids[0], |n| n.x = -900.0);
            tidy(&mut d, &root);
            assert!(is_left(&d, &ids[0]), "a person put it there");
            assert!(ids.iter().any(|id| !is_left(&d, id)));
            assert!(ids[1..].iter().any(|id| is_left(&d, id)));
            check_map(&d, &root);
            assert_eq!(tidy(&mut d, &root), 0);
        }
    }

    #[test]
    fn a_longer_title_leaves_topics_on_their_side() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n- b", 0.0, 0.0).unwrap();
        let ids = children_of(d.nodes())[&root].clone();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: false });
        d.update(&ids[1], |n| n.x = 500.0);
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: true });
        d.update(&root, |n| *n.kind.text_mut().unwrap() = "a much longer title ".repeat(4));
        fit_text(&mut d, &root);
        refresh(&mut d, &root);
        assert!(ids.iter().all(|id| !is_left(&d, id)));
        check_map(&d, &root);
    }

    #[test]
    fn a_topic_added_to_a_closed_branch_does_not_cover_what_appears() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n  - a1\n  - a2", 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Both, auto: false });
        let parent = children_of(d.nodes())[&root][0].clone();
        let [first, last] = [0, 1].map(|i| children_of(d.nodes())[&parent][i].clone());
        let below = rect(&d, &last);
        d.update(&first, |n| (n.x, n.y) = (below.x0, below.y1 + SIBLING_GAP));
        toggle(&mut d, &parent);
        let new = add_child(&mut d, &parent, "new").unwrap();
        assert!(hidden_in(&d).is_empty());
        let at = rect(&d, &new);
        assert_eq!(d.nodes().filter(|n| n.rect().touches(at)).count(), 1);
    }

    #[test]
    fn others_make_room_for_a_locked_topic() {
        for direction in [TreeDirection::Both, TreeDirection::Right, TreeDirection::Down] {
            for seed in 0..40 {
                let mut dice = Dice(seed);
                let mut b = board();
                let mut d = draft(&mut b);
                let root = random_map(&mut d, &mut dice, 20, direction);
                refresh(&mut d, &root);
                let ids = with_branch(&d, &root);
                let held = ids[1 + dice.below(ids.len() - 1)].clone();
                d.update(&held, |n| n.locked = true);
                let at = rect(&d, &held);
                for _ in 0..6 {
                    let parent = ids[dice.below(ids.len())].clone();
                    add_child(&mut d, &parent, "a new topic");
                    let hidden = hidden_in(&d);
                    let shown: Vec<Rect> = d.nodes().filter(|n| !hidden.contains(&n.id)).map(Node::rect).collect();
                    for (i, a) in shown.iter().enumerate() {
                        assert!(!shown[i + 1..].iter().any(|b| a.touches(*b)), "seed {seed}");
                    }
                    assert_eq!(rect(&d, &held), at);
                    assert_eq!(refresh(&mut d, &root), 0);
                }
            }
        }
    }

    /// Everything a person can do with a map, in any order.
    #[test]
    fn any_steps_in_any_order_keep_a_map_in_shape() {
        for seed in 0..90 {
            let mut dice = Dice(seed);
            let direction = [TreeDirection::Both, TreeDirection::Right, TreeDirection::Down][seed as usize % 3];
            let auto = dice.below(2) == 0;
            let mut b = board();
            let mut d = draft(&mut b);
            let root = create(&mut d, "r", 0.0, 0.0);
            set_layout(&mut d, &root, TreeLayout { direction, auto });
            for step in 0..30 {
                let all = with_branch(&d, &root);
                let [topic, other] = [0, 1].map(|_| all[dice.below(all.len())].clone());
                let before: HashMap<Id, (f64, f64)> = d.nodes().map(|n| (n.id.clone(), (n.x, n.y))).collect();
                let mut new = None;
                let mut tidied = false;
                match dice.below(9) {
                    0..=3 => new = add_child(&mut d, &topic, &"word ".repeat(1 + dice.below(9))),
                    4 => new = add_sibling(&mut d, &topic, "next"),
                    5 => drop(connect(&mut d, &topic, Some(&other), Some(dice.below(4)))),
                    6 => drop(toggle(&mut d, &topic)),
                    7 if topic != root => drop(remove(&mut d, &topic)),
                    7 => {}
                    _ => {
                        tidy(&mut d, &topic);
                        tidied = true;
                    }
                }
                assert_eq!(place(&d, &root), before[&root], "seed {seed}, step {step}");
                if auto || tidied {
                    check_map(&d, &root);
                    assert_eq!(refresh(&mut d, &root), 0, "seed {seed}, step {step}");
                } else {
                    let moved = d.nodes().filter(|n| before.get(&n.id).is_some_and(|at| *at != (n.x, n.y))).count();
                    assert_eq!(moved, 0, "seed {seed}, step {step}");
                    let hidden = hidden_in(&d);
                    if let Some(new) = new.filter(|id| !hidden.contains(id)) {
                        let at = rect(&d, &new);
                        let shown = d.nodes().filter(|n| !hidden.contains(&n.id));
                        assert_eq!(shown.filter(|n| n.rect().touches(at)).count(), 1, "seed {seed}, step {step}");
                    }
                }
            }
            d.commit().unwrap();
        }
    }

    #[test]
    fn closed_branches_take_no_room_and_keep_their_places() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n  - a1\n    - deep\n  - a2\n- b", 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: true });
        let a = children_of(d.nodes())[&root][0].clone();
        let inside = with_branch(&d, &a);
        let from = |d: &Draft<'_>| -> Vec<(f64, f64)> {
            inside.iter().map(|id| (place(d, id).0 - place(d, &a).0, place(d, id).1 - place(d, &a).1)).collect()
        };
        let before = from(&d);
        assert!(toggle(&mut d, &a));
        assert_eq!(from(&d), before);
        check_map(&d, &root);
        add_child(&mut d, &root, "c").unwrap();
        assert_eq!(from(&d), before, "hidden topics move along");
        assert!(toggle(&mut d, &a));
        check_map(&d, &root);
        toggle(&mut d, &a);
        let new = add_child(&mut d, &a, "x").unwrap();
        assert!(!hidden_in(&d).contains(&new), "adding to a closed branch opens it");
        assert!(!toggle(&mut d, &new), "there is nothing to close");
    }

    #[test]
    fn a_topic_cannot_go_below_itself() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n  - a1\n    - a2\n- b", 0.0, 0.0).unwrap();
        let ids = with_branch(&d, &root);
        let named =
            |d: &Draft<'_>, name: &str| ids.iter().find(|i| d.node(i).unwrap().title() == name).unwrap().clone();
        let (a, a2, b_) = (named(&d, "a"), named(&d, "a2"), named(&d, "b"));
        assert!(!connect(&mut d, &a, Some(&a2), None));
        assert!(!connect(&mut d, &a, Some(&a), None));
        assert!(!connect(&mut d, &root, Some(&b_), None));
        assert!(!connect(&mut d, &a, Some(&Id::new("k")), None));
        assert!(connect(&mut d, &a2, Some(&b_), None));
        assert_eq!(d.node(&a2).unwrap().topic_parent(), Some(&b_));
        check_map(&d, &root);
        d.commit().unwrap();
    }

    #[test]
    fn siblings_can_be_reordered_again_and_again() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n- b\n- c", 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: true });
        for i in 0..200 {
            // Always squeezing in at the same place runs out of numbers.
            let list = children_of(d.nodes())[&root].clone();
            assert!(connect(&mut d, &list[2], Some(&root), Some(1)));
            let now = children_of(d.nodes())[&root].clone();
            assert_eq!(now, [list[0].clone(), list[2].clone(), list[1].clone()], "round {i}");
        }
        check_map(&d, &root);
        let list = children_of(d.nodes())[&root].clone();
        let last = rect(&d, &list[2]);
        assert_eq!(index_at(&d, &root, &list[0], last.x0, last.y1 + 5.0), 2);
        assert_eq!(index_at(&d, &root, &list[2], last.x0, -900.0), 0);
        d.commit().unwrap();
    }

    #[test]
    fn a_dropped_topic_finds_its_place_among_those_on_its_side() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n- b\n- c\n- d", 0.0, 0.0).unwrap();
        let list = children_of(d.nodes())[&root].clone();
        let (c, last) = (rect(&d, &list[2]), rect(&d, &list[3]));
        d.update(&list[0], |n| (n.x, n.y) = (c.x0, (c.y1 + last.y0) / 2.0 - n.h / 2.0));
        let (x, y) = d.node(&list[0]).unwrap().center();
        let index = index_at(&d, &root, &list[0], x, y);
        assert!(connect(&mut d, &list[0], Some(&root), Some(index)));
        assert!(is_left(&d, &list[0]));
        assert_eq!(children_of(d.nodes())[&root], [&list[1], &list[2], &list[0], &list[3]].map(Clone::clone));
        check_map(&d, &root);
    }

    #[test]
    fn a_branch_that_is_cut_off_becomes_a_map_beside_the_old_one() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n- b\n  - b1\n  - b2\n- c\n- d", 0.0, 0.0).unwrap();
        let second = children_of(d.nodes())[&root][1].clone();
        assert!(connect(&mut d, &second, None, None));
        assert_eq!(root_of(&d, &second), Some(second.clone()));
        assert!(layout_of(&d, &second).auto);
        let around =
            |d: &Draft<'_>, id: &Id| with_branch(d, id).iter().map(|i| rect(d, i)).reduce(Rect::union).unwrap();
        for id in with_branch(&d, &second) {
            for other in with_branch(&d, &root) {
                assert!(!rect(&d, &id).touches(rect(&d, &other)));
            }
        }
        assert!(connect(&mut d, &root, Some(&second), None), "a whole map can go below a topic");
        assert_eq!(d.nodes().filter(|n| n.topic_parent().is_none()).count(), 1);
        assert_eq!(around(&d, &second), around(&d, &root).union(around(&d, &second)));
        check_map(&d, &second);
        d.commit().unwrap();
    }

    #[test]
    fn locked_topics_stay_and_their_branch_stays_with_them() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n  - a1\n- b", 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: true });
        let list = with_branch(&d, &root);
        let (a, a1) = (list[1].clone(), list[3].clone());
        d.update(&a, |n| (n.x, n.y, n.locked) = (700.0, 700.0, true));
        refresh(&mut d, &root);
        assert_eq!(place(&d, &a), (700.0, 700.0));
        assert!((rect(&d, &a1).x0 - rect(&d, &a).x1 - LEVEL_GAP).abs() < 0.02);
        assert_eq!(refresh(&mut d, &root), 0);
    }

    #[test]
    fn removing_a_topic_removes_its_branch_and_closes_the_gap() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- a\n- b\n  - b1\n  - b2\n- c", 0.0, 0.0).unwrap();
        set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: true });
        let second = children_of(d.nodes())[&root][1].clone();
        assert!(remove(&mut d, &second));
        assert_eq!(d.nodes().count(), 3);
        check_map(&d, &root);
        assert!(remove(&mut d, &root));
        assert_eq!(d.nodes().count(), 0);
        assert!(!remove(&mut d, &root));
    }

    #[test]
    fn a_topic_that_changes_its_level_gets_the_size_for_it() {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, "# r\n- some words here\n- b", 0.0, 0.0).unwrap();
        let list = children_of(d.nodes())[&root].clone();
        connect(&mut d, &list[0], None, None);
        let size = |d: &Draft<'_>, id: &Id| (d.node(id).unwrap().w, d.node(id).unwrap().h);
        assert_eq!(size(&d, &list[0]), topic_size("some words here", 0));
        d.update(&list[1], |n| (n.w, n.h) = (99.0, 33.0));
        connect(&mut d, &list[1], Some(&list[0]), None);
        assert_eq!(size(&d, &list[1]), (99.0, 33.0), "a measured size stays");
    }

    #[test]
    fn sizes_grow_with_the_text_and_wrap() {
        let (w, h) = topic_size("Short", 2);
        assert!(w < 80.0 && h < 40.0);
        let long = "A longer text that does not fit on one line of a topic";
        let (wide, tall) = topic_size(long, 2);
        assert!(wide <= 260.0 && wide > 200.0 && tall > h * 1.5, "{wide} {tall}");
        assert!(topic_size("Short", 0) > topic_size("Short", 1));
        assert!(topic_size("四个汉字", 2).0 > topic_size("four", 2).0);
        let huge = topic_size(&"\n".repeat(Limits::TEXT), 3);
        assert!(huge.1 < Limits::SIZE);
    }

    fn outline_of(text: &str) -> String {
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, text, 0.0, 0.0).unwrap();
        d.commit().unwrap();
        to_outline(&b, &root)
    }

    #[test]
    fn reads_outlines_in_every_usual_form() {
        let wanted = "# Plan\n\n- One\n  - Two\n    - Three\n  - Four\n- Five\n";
        for text in [
            wanted,
            "# Plan\r\n\r\n* One\r\n\t* Two\r\n\t\t* Three\r\n\t* Four\r\n* Five\r\n",
            "Plan\n  One\n    Two\n      Three\n    Four\n  Five",
            "Plan\n\tOne\n\t\tTwo\n\t\t\tThree\n\t\tFour\n\n\n\tFive",
            "# Plan\n## One\n### Two\n#### Three\n### Four ##\n## Five",
            "- Plan\n    - One\n        - Two\n            - Three\n        - Four\n    - Five",
            "1. Plan\n   1. One\n      1. Two\n         1. Three\n      2. Four\n   2) Five",
            "Plan\n- One\n  - Two\n    + Three\n  - Four\n- Five",
            "\u{feff}# Plan\n---\n## One\n- Two\n  - Three\n- Four\n\n## Five\n***\n",
        ] {
            assert_eq!(outline_of(text), wanted, "{text:?}");
        }
    }

    #[test]
    fn several_first_lines_get_a_shared_centre() {
        assert_eq!(outline_of("- a\n- b\n  - c"), "# Mind map\n\n- a\n- b\n  - c\n");
        assert_eq!(outline_of("alone"), "# alone\n");
        let mut b = board();
        let mut d = draft(&mut b);
        for empty in ["", "\n \n", "---\n\n"] {
            assert!(from_outline(&mut d, empty, 0.0, 0.0).is_none());
        }
    }

    #[test]
    fn checkboxes_and_longer_items_survive() {
        let text = "# Shop\n\n- [ ] Milk\n- [x] Bread\n  - [ ]\n- Tea\n  and coffee\n";
        assert_eq!(outline_of(text), "# Shop\n\n- [ ] Milk\n- [x] Bread\n  - [ ]\n- Tea<br>and coffee\n");
        let mut b = board();
        let mut d = draft(&mut b);
        from_outline(&mut d, text, 0.0, 0.0).unwrap();
        let bread = d.nodes().find(|n| n.title() == "Bread").unwrap();
        assert_eq!(bread.extra.get("done"), Some(&true.into()));
        assert!(d.nodes().any(|n| n.kind.text() == Some("Tea\nand coffee")));
    }

    #[test]
    fn any_text_comes_back_from_an_outline() {
        let texts = [
            "plain",
            "",
            "- -",
            "---",
            "***",
            "[x] not a box",
            "[ ]",
            "# no heading",
            "C #",
            "##",
            "1. first",
            "2) b",
            "* star",
            "\\",
            "\\[x]",
            "\\- a",
            "a <br> b",
            "a &lt;br> b &amp;lt;br> c &amp;amp;lt;br> lt;br>",
            "two\nlines",
            "a\n\nb\n- c",
            "ends with \\\nnext",
            "```",
            "> quote",
            "émoji 👩‍👩‍👧",
            "_ _ _",
            "+",
            "a & b < c",
        ];
        for title in texts {
            let mut b = board();
            let mut d = draft(&mut b);
            let root = create(&mut d, title, 0.0, 0.0);
            for text in texts {
                let id = add_child(&mut d, &root, text).unwrap();
                add_child(&mut d, &id, text).unwrap();
            }
            d.commit().unwrap();
            let outline = to_outline(&b, &root);
            let mut other = board();
            let mut d = draft(&mut other);
            let copy = from_outline(&mut d, &outline, 0.0, 0.0).unwrap();
            assert_eq!(d.node(&copy).unwrap().kind.text(), Some(title));
            let children = children_of(d.nodes());
            for (id, text) in children[&copy].iter().zip(texts) {
                assert_eq!(d.node(id).unwrap().kind.text(), Some(text), "{outline}");
                assert_eq!(d.node(&children[id][0]).unwrap().kind.text(), Some(text));
            }
            assert_eq!(children[&copy].len(), texts.len());
        }
    }

    #[test]
    fn random_maps_come_back_from_their_outline() {
        for seed in 0..10 {
            let mut b = board();
            let mut d = draft(&mut b);
            let root = random_map(&mut d, &mut Dice(seed), 200, TreeDirection::Both);
            d.commit().unwrap();
            let outline = to_outline(&b, &root);
            assert_eq!(outline.lines().count(), 201);
            assert_eq!(outline_of(&outline), outline);
        }
    }

    #[test]
    fn any_file_can_be_read_and_reads_the_same_once_written() {
        let parts = [
            "- ",
            "* ",
            "+ ",
            "1. ",
            "23) ",
            "# ",
            "### ",
            "  ",
            "\t",
            " ",
            "\n",
            "\n",
            "\n\n",
            "[ ] ",
            "[x] ",
            "\\",
            "<br>",
            "&lt;",
            "```",
            "---",
            "***",
            "word",
            "two words",
            "é",
            "漢",
            "\r\n",
            "\u{feff}",
            "#",
            "-",
            "\u{0}",
            "\u{a0}",
        ];
        let mut dice = Dice(21);
        for _ in 0..3_000 {
            let text: String = (0..dice.below(24)).map(|_| parts[dice.below(parts.len())]).collect();
            let mut b = board();
            let mut d = draft(&mut b);
            let Some(root) = from_outline(&mut d, &text, 0.0, 0.0) else { continue };
            d.commit().unwrap();
            let outline = to_outline(&b, &root);
            assert_eq!(outline_of(&outline), outline, "{text:?}");
        }
    }

    #[test]
    fn five_thousand_lines_are_fine_and_more_are_refused() {
        let mut dice = Dice(3);
        let mut depth = 0;
        let mut text = String::from("# Large");
        for i in 1..MAX_OUTLINE_LINES {
            depth = dice.below(depth + 2).min(40);
            text.push_str(&format!("\n{}- Line {i}", "  ".repeat(depth)));
        }
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, &text, 0.0, 0.0).unwrap();
        assert_eq!(d.nodes().count(), MAX_OUTLINE_LINES);
        assert_eq!(refresh(&mut d, &root), 0);
        d.commit().unwrap();
        assert_eq!(to_outline(&b, &root).lines().count(), MAX_OUTLINE_LINES + 1);
        let mut d = draft(&mut b);
        assert!(from_outline(&mut d, &format!("{text}\n- more"), 0.0, 0.0).is_none());
    }

    #[test]
    fn a_very_deep_outline_can_still_be_saved() {
        let text: String = (0..1_000).map(|i| format!("{}- {i}\n", " ".repeat(i))).collect();
        let mut b = board();
        let mut d = draft(&mut b);
        let root = from_outline(&mut d, &text, 0.0, 0.0).unwrap();
        let deepest = branch_levels(&children_of(d.nodes()), &root).last().unwrap().clone();
        assert_eq!(deepest.1, DEEPEST);
        assert!(add_child(&mut d, &deepest.0, "no").is_none());
        d.commit().unwrap();
        assert_eq!(b.len(), 1_000);
    }
}
