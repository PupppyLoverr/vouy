use super::index::Index;
use core_model::canvas::{Board, Draft, Edge, End, Kind, Node, mind};
use core_model::{Id, RefKind};
use geometry::Rect;
use std::collections::{HashMap, HashSet};

/// Objects that were copied, with the connectors between them.
#[derive(Clone, Debug, Default)]
pub struct Clip {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// What other programs get. It also tells whether the clipboard still
    /// holds what was copied here.
    pub text: String,
}

/// The objects with everything that belongs to them: what is in a group and
/// the branch below a topic.
pub fn whole(board: &Board, index: &Index, ids: &[Id]) -> Vec<Id> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut open: Vec<Id> = ids.iter().rev().cloned().collect();
    while let Some(id) = open.pop() {
        let Some(node) = board.node(&id).filter(|_| seen.insert(id.clone())) else { continue };
        if node.is_group() {
            open.extend(board.members_deep(&id));
        }
        open.extend(index.children.get(&id).into_iter().flatten().cloned());
        out.push(id);
    }
    out
}

pub fn take(board: &Board, index: &Index, ids: &[Id], wires: &[Id]) -> Clip {
    let all: HashSet<Id> = whole(board, index, ids).into_iter().collect();
    let nodes: Vec<Node> = board.nodes().filter(|n| all.contains(&n.id)).cloned().collect();
    let inside = |end: &End| end.node().is_some_and(|id| all.contains(id));
    let free = |end: &End| end.node().is_none();
    let wires: HashSet<&Id> = wires.iter().collect();
    let mut edges: Vec<Edge> = board
        .edges()
        .filter(|e| {
            let chosen = wires.contains(&e.id) && (inside(&e.from) || free(&e.from)) && (inside(&e.to) || free(&e.to));
            chosen || (inside(&e.from) && inside(&e.to))
        })
        .cloned()
        .collect();
    edges.sort_by(|a, b| a.id.cmp(&b.id));
    Clip { text: as_text(board, index, ids), nodes, edges }
}

impl Clip {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty()
    }

    pub fn bounds(&self) -> Option<Rect> {
        let points = self.edges.iter().flat_map(|e| [&e.from, &e.to]).filter_map(|end| match end {
            End::Point { x, y } => Some(Rect::new(*x, *y, *x, *y)),
            End::Node { .. } => None,
        });
        self.nodes.iter().map(Node::rect).chain(points).reduce(Rect::union)
    }

    /// The same objects with ids of their own, moved by `dx` and `dy`. Topics
    /// keep the topic above them when `parents` still has it.
    pub fn fresh(&self, dx: f64, dy: f64, parents: Option<&Board>) -> (Vec<Node>, Vec<Edge>) {
        let names: HashMap<&Id, Id> = self.nodes.iter().map(|n| (&n.id, new_id(&n.id))).collect();
        let nodes = self.nodes.iter().map(|old| {
            let mut node = old.clone();
            node.id = names[&old.id].clone();
            (node.x, node.y) = (node.x + dx, node.y + dy);
            let kept = |id: &Id| parents.is_some_and(|b| b.node(id).is_some()).then(|| id.clone());
            node.group = old.group.as_ref().and_then(|g| names.get(g).cloned().or_else(|| kept(g)));
            if let Kind::Topic { parent, layout, .. } = &mut node.kind {
                let above = parent.as_ref().and_then(|p| names.get(p).cloned().or_else(|| kept(p)));
                if above.is_none() && parent.is_some() {
                    *layout = Some(Default::default());
                }
                *parent = above;
            }
            node.links.retain(|link| link.kind != RefKind::Task);
            (node.locked, node.mark, node.rev) = (false, None, 0);
            node
        });
        let moved = |end: &End| match end {
            End::Node { node, side } => names.get(node).map(|id| End::Node { node: id.clone(), side: *side }),
            End::Point { x, y } => Some(End::Point { x: x + dx, y: y + dy }),
        };
        let edges = self.edges.iter().filter_map(|old| {
            let mut edge = old.clone();
            (edge.id, edge.from, edge.to) = (new_id(&old.id), moved(&old.from)?, moved(&old.to)?);
            (edge.mark, edge.rev) = (None, 0);
            Some(edge)
        });
        (nodes.collect(), edges.collect())
    }
}

fn new_id(old: &Id) -> Id {
    Id::new(old.as_str().split('_').next().unwrap_or("k"))
}

/// Puts copies on the board, above everything else and in their old order.
/// Returns the ones that are not inside another copy.
pub fn insert(draft: &mut Draft<'_>, nodes: Vec<Node>, edges: Vec<Edge>) -> Vec<Id> {
    let ids: HashSet<Id> = nodes.iter().map(|n| n.id.clone()).collect();
    let (top, bottom) = (draft.top(), draft.bottom());
    let groups = nodes.iter().filter(|n| n.is_group()).count() as f64;
    let (mut above, mut below) = (top, bottom - groups - 1.0);
    let mut outer = Vec::new();
    let mut loose = Vec::new();
    for mut node in nodes {
        let place = if node.is_group() { &mut below } else { &mut above };
        *place += 1.0;
        node.z = *place;
        let within = |id: Option<&Id>| id.is_some_and(|id| ids.contains(id));
        if !within(node.group.as_ref()) && !within(node.topic_parent()) {
            outer.push(node.id.clone());
            if node.is_topic() {
                loose.push(node.id.clone());
            }
        }
        draft.put(node);
    }
    for edge in edges {
        draft.put_edge(edge);
    }
    // A topic may have a new level now, and with it another size.
    for topic in loose {
        for id in mind::with_branch(draft, &topic) {
            mind::fit_text(draft, &id);
        }
        mind::refresh(draft, &topic);
    }
    outer
}

/// The words of some objects, in the order a person reads them.
pub fn as_text(board: &Board, index: &Index, ids: &[Id]) -> String {
    let covered: HashSet<Id> = ids
        .iter()
        .flat_map(|id| index.children.get(id).into_iter().flatten())
        .flat_map(|c| index.branch_of(c))
        .collect();
    let mut all: Vec<Id> = Vec::new();
    for id in ids {
        match board.node(id) {
            Some(n) if n.is_group() => all.extend(board.members_deep(id)),
            Some(_) => all.push(id.clone()),
            None => {}
        }
    }
    all.retain(|id| !covered.contains(id));
    let texts = reading_order(board, &all).into_iter().filter_map(|id| {
        let node = board.node(&id)?;
        let text = match &node.kind {
            Kind::Topic { .. } if index.children.contains_key(&id) => mind::to_outline(board, &id),
            Kind::Card { title, text } => {
                [title.trim(), text.trim()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
            }
            Kind::Link { url, title } if !title.trim().is_empty() => format!("{}\n{url}", title.trim()),
            Kind::Link { url, .. } => url.clone(),
            Kind::Ink { .. } | Kind::Group { .. } => String::new(),
            _ => node.title(),
        };
        let whole = if matches!(node.kind, Kind::Sticky { .. } | Kind::Text { .. } | Kind::Shape { .. }) {
            node.all_text()
        } else {
            text
        };
        (!whole.trim().is_empty()).then(|| whole.trim_end().to_string())
    });
    texts.collect::<Vec<_>>().join("\n\n")
}

/// From the top row to the bottom one, and from left to right in each.
pub fn reading_order(board: &Board, ids: &[Id]) -> Vec<Id> {
    let mut left: Vec<&Node> = ids.iter().filter_map(|id| board.node(id)).collect();
    left.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut out = Vec::with_capacity(left.len());
    let mut rows = left.into_iter().peekable();
    while let Some(first) = rows.next() {
        // Whatever starts above the middle of the first one stands in its row.
        let line = first.y + (first.h / 2.0).min(60.0);
        let mut row = vec![first];
        while let Some(next) = rows.next_if(|n| n.y < line) {
            row.push(next);
        }
        row.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.id.cmp(&b.id)));
        out.extend(row.into_iter().map(|n| n.id.clone()));
    }
    out
}

/// Text from another program, cut into the parts that become cards.
pub fn parts(text: &str, split: bool) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let whole = text.trim_matches('\n').trim_end();
    if !split {
        return if whole.trim().is_empty() { Vec::new() } else { vec![whole.to_string()] };
    }
    let paragraphs = whole.split("\n\n").map(str::trim).filter(|p| !p.is_empty());
    paragraphs.map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::canvas::{Info, layout};
    use core_model::{Actor, Ref};

    fn card(title: &str, x: f64, y: f64) -> Node {
        Node::new(Kind::Card { title: title.into(), text: String::new() }, x, y)
    }

    fn copy(board: &Board, ids: &[Id]) -> Clip {
        let mut index = Index::default();
        index.refresh(board);
        take(board, &index, ids, &[])
    }

    #[test]
    fn copies_keep_groups_and_the_connectors_between_them() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let (a, b, c) = (d.put(card("A", 0.0, 0.0)), d.put(card("B", 300.0, 0.0)), d.put(card("C", 900.0, 0.0)));
        d.put_edge(Edge::new(End::on(a.clone()), End::on(b.clone())));
        d.put_edge(Edge::new(End::on(b.clone()), End::on(c)));
        d.update(&a, |n| n.links.push(Ref::new(RefKind::Task, Id::new("t"))));
        let group = layout::group(&mut d, &[a.clone(), b.clone()], "Two").unwrap();
        d.commit().unwrap();

        let clip = copy(&board, std::slice::from_ref(&group));
        assert_eq!((clip.nodes.len(), clip.edges.len()), (3, 1));
        assert_eq!(clip.text, "A\n\nB");

        let mut other = Board::new(Info::new("Other"));
        let (nodes, edges) = clip.fresh(50.0, 0.0, None);
        assert!(nodes.iter().all(|n| board.node(&n.id).is_none() && n.links.is_empty()));
        let mut d = other.edit(Actor::Human, "Paste");
        let outer = insert(&mut d, nodes, edges);
        d.commit().unwrap();
        assert_eq!(outer.len(), 1);
        assert_eq!(other.members_deep(&outer[0]).len(), 2);
        let edge = other.edges().next().unwrap();
        assert!(edge.from.node().is_some_and(|id| other.node(id).is_some_and(|n| n.title() == "A")));
    }

    #[test]
    fn a_copied_branch_becomes_a_map_of_its_own() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let root = mind::create(&mut d, "Trip", 0.0, 0.0);
        let child = mind::add_child(&mut d, &root, "Hotel").unwrap();
        mind::add_child(&mut d, &child, "Price").unwrap();
        d.commit().unwrap();
        let clip = copy(&board, std::slice::from_ref(&child));
        assert_eq!(clip.text, "# Hotel\n\n- Price");
        let small = clip.nodes.iter().find(|n| n.id == child).map(|n| n.h).unwrap();
        let mut other = Board::new(Info::new(""));
        let (nodes, edges) = clip.fresh(0.0, 0.0, None);
        let mut d = other.edit(Actor::Human, "Paste");
        let outer = insert(&mut d, nodes, edges);
        d.commit().unwrap();
        let top = other.node(&outer[0]).unwrap();
        assert!(top.topic_parent().is_none() && top.h > small, "a central topic is larger");
        assert_eq!(other.len(), 2);
    }

    #[test]
    fn a_duplicate_topic_stays_below_the_same_parent() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let root = mind::create(&mut d, "Trip", 0.0, 0.0);
        let child = mind::add_child(&mut d, &root, "Hotel").unwrap();
        d.commit().unwrap();
        let clip = copy(&board, &[child]);
        let (nodes, _) = clip.fresh(0.0, 40.0, Some(&board));
        assert_eq!(nodes[0].topic_parent(), Some(&root));
    }

    #[test]
    fn things_are_read_row_by_row() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let ids: Vec<Id> = [("d", 0.0, 400.0), ("b", 300.0, 12.0), ("a", 0.0, 20.0), ("c", 700.0, 0.0)]
            .into_iter()
            .map(|(t, x, y)| d.put(card(t, x, y)))
            .collect();
        d.commit().unwrap();
        let order: Vec<String> = reading_order(&board, &ids).iter().map(|id| board.node(id).unwrap().title()).collect();
        assert_eq!(order, ["a", "b", "c", "d"]);
    }

    #[test]
    fn text_is_cut_at_empty_lines_only_when_asked() {
        assert_eq!(parts("One\nstill\r\n\r\nTwo\n\n\n\nThree\n", true), ["One\nstill", "Two", "Three"]);
        assert_eq!(parts("One\n\nTwo\n", false), ["One\n\nTwo"]);
        assert!(parts(" \n\n ", true).is_empty() && parts("\n", false).is_empty());
    }
}
