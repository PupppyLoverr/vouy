use core_model::Id;
use core_model::canvas::{Board, Edge, Kind, Node, TreeDirection, mind, route};
use geometry::{Rect, Rects};
use route::Path;
use std::collections::{HashMap, HashSet};

/// A connector with its way between its ends.
pub struct Wire {
    pub edge: Id,
    pub path: Path,
}

/// The line from a topic to the one above it.
pub struct Branch {
    pub child: Id,
    pub parent: Id,
    pub level: usize,
    pub path: Path,
}

/// What follows from a board and is needed in every frame. It is worked out
/// again only when the board changed.
#[derive(Default)]
pub struct Index {
    of: Option<(Id, u64)>,
    pub hidden: HashSet<Id>,
    /// For each topic in a folded branch the one that is still shown.
    folded: HashMap<Id, Id>,
    /// How far each topic is from its central topic, and how its map grows.
    pub levels: HashMap<Id, (usize, TreeDirection)>,
    pub children: HashMap<Id, Vec<Id>>,
    /// Groups from the outermost to the innermost.
    pub groups: Vec<Id>,
    pub wires: Vec<Wire>,
    pub branches: Vec<Branch>,
    wire_rects: Rects,
    branch_rects: Rects,
    pub marked: Vec<Id>,
}

impl Index {
    pub fn refresh(&mut self, board: &Board) {
        let now = (board.id().clone(), board.seq());
        if self.of.as_ref() == Some(&now) {
            return;
        }
        self.of = Some(now);
        self.children = mind::children_map(board);
        self.levels = levels(board, &self.children);
        self.hidden = board.hidden();
        self.folded = folded(board, &self.hidden);
        self.marked = marked(board);
        let mut groups: Vec<(usize, &Node)> =
            board.nodes().filter(|n| n.is_group()).map(|n| (depth(board, n), n)).collect();
        groups.sort_by_key(|(depth, _)| *depth);
        self.groups = groups.into_iter().map(|(_, n)| n.id.clone()).collect();

        self.wires.clear();
        self.wire_rects = Rects::default();
        let mut edges: Vec<&Edge> = board.edges().collect();
        edges.sort_by(|a, b| a.id.cmp(&b.id));
        for edge in edges {
            if let Some(path) = self.line(edge, |id| board.node(id)) {
                let room = if edge.label.is_empty() { 14.0 } else { 110.0 };
                self.wire_rects.push(path.bounds().grow(room));
                self.wires.push(Wire { edge: edge.id.clone(), path });
            }
        }
        self.branches.clear();
        self.branch_rects = Rects::default();
        for child in board.nodes().filter(|n| n.is_topic() && !self.hidden.contains(&n.id)) {
            let Some(parent) = child.topic_parent().and_then(|p| board.node(p)) else { continue };
            let (level, direction) = self.levels.get(&child.id).copied().unwrap_or((2, TreeDirection::Both));
            let path = mind::branch(parent.rect(), child.rect(), level, direction);
            self.branch_rects.push(path.bounds().grow(4.0));
            self.branches.push(Branch { child: child.id.clone(), parent: parent.id.clone(), level, path });
        }
    }

    pub fn wires_in(&self, view: Rect) -> impl Iterator<Item = &Wire> {
        let mut found = Vec::new();
        self.wire_rects.touching(view, &mut found);
        found.into_iter().filter_map(|i| self.wires.get(i as usize))
    }

    pub fn branches_in(&self, view: Rect) -> impl Iterator<Item = &Branch> {
        let mut found = Vec::new();
        self.branch_rects.touching(view, &mut found);
        found.into_iter().filter_map(|i| self.branches.get(i as usize))
    }

    /// The way of a connector. One that leads into a folded branch ends at the
    /// topic that hides it, one within the branch is not shown.
    pub fn line<'a>(&self, edge: &Edge, node: impl Fn(&Id) -> Option<&'a Node>) -> Option<Path> {
        let shown = |id: &Id| self.folded.get(id).unwrap_or(id).clone();
        if let (Some(from), Some(to)) = (edge.from.node(), edge.to.node())
            && from != to
            && shown(from) == shown(to)
        {
            return None;
        }
        route::connector(edge, |id| node(&shown(id)))
    }

    pub fn level(&self, id: &Id) -> usize {
        self.levels.get(id).map_or(0, |(level, _)| *level)
    }

    pub fn direction(&self, id: &Id) -> TreeDirection {
        self.levels.get(id).map_or(TreeDirection::Both, |(_, direction)| *direction)
    }

    /// The topic and everything below it.
    pub fn branch_of(&self, topic: &Id) -> Vec<Id> {
        let mut out = vec![topic.clone()];
        let mut at = 0;
        while let Some(id) = out.get(at) {
            let below = self.children.get(id).cloned().unwrap_or_default();
            out.extend(below);
            at += 1;
        }
        out
    }
}

fn folded(board: &Board, hidden: &HashSet<Id>) -> HashMap<Id, Id> {
    let above = |id: &Id| board.node(id).and_then(Node::topic_parent).cloned();
    let shown =
        |id: &Id| std::iter::successors(above(id), above).take(hidden.len() + 1).find(|id| !hidden.contains(id));
    hidden.iter().filter_map(|id| Some((id.clone(), shown(id)?))).collect()
}

fn marked(board: &Board) -> Vec<Id> {
    let edges = board.edges().filter(|e| e.mark.is_some()).map(|e| e.id.clone());
    let mut all: Vec<Id> = board.marked().map(|n| n.id.clone()).chain(edges).collect();
    all.sort();
    all
}

fn levels(board: &Board, children: &HashMap<Id, Vec<Id>>) -> HashMap<Id, (usize, TreeDirection)> {
    let mut out = HashMap::new();
    let mut open: Vec<(&Id, usize, TreeDirection)> = board
        .nodes()
        .filter_map(|n| match &n.kind {
            Kind::Topic { parent: None, layout, .. } => Some((&n.id, 0, layout.unwrap_or_default().direction)),
            _ => None,
        })
        .collect();
    while let Some((id, level, direction)) = open.pop() {
        out.insert(id.clone(), (level, direction));
        open.extend(children.get(id).into_iter().flatten().map(|c| (c, level + 1, direction)));
    }
    out
}

fn depth(board: &Board, node: &Node) -> usize {
    let above = |n: &Node| n.group.as_ref().and_then(|id| board.node(id)).cloned();
    std::iter::successors(above(node), above).take(64).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::Actor;
    use core_model::canvas::{End, Info};

    fn board() -> (Board, Id, Id) {
        let mut board = Board::new(Info::new("Plan"));
        let mut d = board.edit(Actor::Human, "Fill");
        let root = mind::create(&mut d, "Trip", 0.0, 0.0);
        let child = mind::add_child(&mut d, &root, "Hotel").unwrap();
        mind::add_child(&mut d, &child, "Price").unwrap();
        let card = d.put(Node::new(Kind::Card { title: "Far".into(), text: String::new() }, 5_000.0, 0.0));
        d.put_edge(Edge::new(End::on(card), End::on(child.clone())));
        d.commit().unwrap();
        (board, root, child)
    }

    #[test]
    fn lines_are_found_by_where_they_run() {
        let (board, root, _) = board();
        let mut index = Index::default();
        index.refresh(&board);
        assert_eq!((index.wires.len(), index.branches.len()), (1, 2));
        assert_eq!(index.wires_in(Rect::new(2_000.0, -2_000.0, 2_010.0, 2_000.0)).count(), 1);
        assert_eq!(index.wires_in(Rect::new(9_000.0, 0.0, 9_100.0, 100.0)).count(), 0);
        assert_eq!(index.branches_in(Rect::new(2_000.0, -2_000.0, 2_010.0, 2_000.0)).count(), 0);
        assert_eq!(index.branch_of(&root).len(), 3);
    }

    #[test]
    fn a_connector_into_a_folded_branch_ends_at_the_topic_that_hides_it() {
        let (mut board, root, child) = board();
        let mut d = board.edit(Actor::Human, "Fold");
        let price = d.nodes().find(|n| n.title() == "Price").unwrap().id.clone();
        d.put_edge(Edge::new(End::on(price), End::on(child.clone())));
        mind::toggle(&mut d, &root);
        d.commit().unwrap();
        let mut index = Index::default();
        index.refresh(&board);
        assert!(index.hidden.contains(&child));
        assert!(index.branches.is_empty());
        let [wire] = index.wires.as_slice() else { panic!("a line within the branch is not shown") };
        let (x, y) = wire.path.end();
        assert!(board.node(&root).unwrap().rect().grow(1.0).has_point(x, y));
        board.undo();
        index.refresh(&board);
        assert_eq!(index.wires.len(), 1);
    }
}
