//! Mind maps: what the keys and buttons do with topics.

use super::dialogs::Ask;
use super::view::CanvasView;
use crate::shell::Shell;
use core_model::canvas::{Board, Draft, Kind, Node, TreeDirection, TreeLayout, mind};
use core_model::{Actor, Id};
use std::collections::HashSet;

/// Moving a topic by hand keeps its map as it is from now on.
pub fn keep_places(draft: &mut Draft<'_>, moving: &[Id]) {
    let ours: HashSet<&Id> = moving.iter().collect();
    let mut maps: Vec<Id> = Vec::new();
    for id in moving.iter().filter(|id| draft.node(id).is_some_and(Node::is_topic)) {
        if let Some(root) = mind::root_of(draft, id).filter(|root| !ours.contains(root) && !maps.contains(root)) {
            maps.push(root);
        }
    }
    for root in maps {
        let layout = mind::layout_of(draft, &root);
        if layout.auto {
            mind::set_layout(draft, &root, TreeLayout { auto: false, ..layout });
        }
    }
}

/// Lays out one branch and leaves its first topic and the rest of the map
/// where they are. Returns how many topics moved.
pub fn tidy_branch(draft: &mut Draft<'_>, topic: &Id) -> usize {
    let branch: HashSet<Id> = mind::with_branch(draft, topic).into_iter().collect();
    let Some(from) = draft.node(topic).map(|n| (n.x, n.y)) else { return 0 };
    mind::tidy(draft, topic);
    let Some(to) = draft.node(topic).map(|n| (n.x, n.y)) else { return 0 };
    let all: Vec<Id> = draft.nodes().filter(|n| n.is_topic()).map(|n| n.id.clone()).collect();
    let mut moved = 0;
    for id in all {
        let Some(old) = draft.board().node(&id).cloned() else { continue };
        let place = match draft.node(&id) {
            Some(new) if branch.contains(&id) => (new.x - to.0 + from.0, new.y - to.1 + from.1),
            _ => (old.x, old.y),
        };
        if (place.0 - old.x).hypot(place.1 - old.y) > 0.5 {
            moved += 1;
        }
        let kept = if branch.contains(&id) { None } else { Some(old.kind.clone()) };
        draft.update(&id, |n| {
            (n.x, n.y) = place;
            if let Some(kind) = kept {
                n.kind = kind;
            }
        });
    }
    moved
}

impl CanvasView {
    pub(super) fn chosen_topic<'a>(&self, board: &'a Board) -> Option<&'a Node> {
        self.only_node(board).filter(|n| n.is_topic())
    }

    pub(super) fn make_map(&mut self, shell: &mut Shell, at: (f64, f64)) {
        let made = self.edit(shell, "Add mind map", |d| mind::create(d, "", at.0, at.1));
        if let Some(id) = made {
            self.sync(shell);
            self.select(vec![id.clone()]);
            self.type_in_new(shell, &id, false);
        }
    }

    /// A new topic below the chosen one, or next to it, ready for its text.
    pub(super) fn add_topic(&mut self, shell: &mut Shell, topic: &Id, beside: bool) {
        let made = self.edit(shell, "Add topic", |d| {
            if beside { mind::add_sibling(d, topic, "") } else { mind::add_child(d, topic, "") }
        });
        match made {
            Some(Some(id)) => {
                self.sync(shell);
                self.select(vec![id.clone()]);
                self.type_in_new(shell, &id, false);
                if let Some(area) = self.board(shell).and_then(|b| b.node(&id)).map(Node::rect) {
                    self.bring_into_view(shell, area);
                }
            }
            Some(None) => shell.toasts.info("The map cannot get any deeper."),
            None => {}
        }
    }

    pub(super) fn choose_parent(&mut self, shell: &Shell) {
        let up = self.board(shell).and_then(|b| self.chosen_topic(b)?.topic_parent().cloned());
        if let Some(up) = up {
            self.choose_and_show(shell, up);
        }
    }

    pub(super) fn choose_and_show(&mut self, shell: &Shell, id: Id) {
        if let Some(area) = self.board(shell).and_then(|b| b.node(&id)).map(Node::rect) {
            self.select(vec![id]);
            self.bring_into_view(shell, area);
        } else if let Some(area) = self.index.wires.iter().find(|w| w.edge == id).map(|w| w.path.bounds()) {
            (self.selected, self.wires) = (Vec::new(), vec![id]);
            self.bring_into_view(shell, area);
        }
    }

    pub(super) fn fold(&mut self, shell: &mut Shell, topic: &Id) {
        let folded = self.board(shell).and_then(|b| b.node(topic)).map(|n| n.kind.clone());
        let is_folded = matches!(folded, Some(Kind::Topic { collapsed: true, .. }));
        let label = if is_folded { "Unfold branch" } else { "Fold branch" };
        self.edit(shell, label, |d| mind::toggle(d, topic));
        self.sync(shell);
        self.select(vec![topic.clone()]);
    }

    /// The topic that an arrow key goes to from the chosen one.
    pub(super) fn topic_towards(&self, board: &Board, dx: i32, dy: i32) -> Option<Id> {
        let topic = self.chosen_topic(board)?;
        let direction = self.index.direction(&topic.id);
        let shown = |id: &&Id| !self.index.hidden.contains(*id);
        let children = |id: &Id| self.index.children.get(id).cloned().unwrap_or_default();
        let place = |id: &Id| board.node(id).map_or((0.0, 0.0), Node::center);
        let root = topic.topic_parent().is_none();
        let is_left = !root && place(&topic.id).0 < self.root_middle(board, &topic.id);
        let (out, along) = match direction {
            TreeDirection::Down => (dy, dx),
            _ => (if is_left { -dx } else { dx }, dy),
        };
        if out != 0 {
            let below: Vec<Id> = children(&topic.id).iter().filter(shown).cloned().collect();
            if root && direction == TreeDirection::Both {
                let middle = place(&topic.id).0;
                let mut side = below.into_iter().filter(|c| (place(c).0 > middle) == (dx > 0)).collect::<Vec<_>>();
                side.sort_by(|a, b| place(a).1.total_cmp(&place(b).1));
                return side.get(side.len().saturating_sub(1) / 2).cloned();
            }
            if out < 0 {
                return topic.topic_parent().cloned();
            }
            return below.get(below.len().saturating_sub(1) / 2).cloned();
        }
        // The nearest topic of the same level on that side, also in another branch.
        let level = self.index.level(&topic.id);
        let from = place(&topic.id);
        let same = |id: &&Id| self.index.level(id) == level && **id != topic.id && shown(id);
        let ahead = |at: (f64, f64)| {
            let (away, aside) = if direction == TreeDirection::Down {
                (at.0 - from.0, at.1 - from.1)
            } else {
                (at.1 - from.1, at.0 - from.0)
            };
            let away = away * f64::from(along);
            (away > 0.5).then_some(away + aside.abs() * 2.0)
        };
        let mine = self.root_id(board, &topic.id);
        let others = self.index.levels.keys().filter(same).filter(|id| self.root_id(board, id) == mine);
        let near = others.filter_map(|id| ahead(place(id)).map(|away| (away, id.clone())));
        near.min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1))).map(|(_, id)| id)
    }

    fn root_id(&self, board: &Board, topic: &Id) -> Option<Id> {
        let up = |n: &&Node| n.topic_parent().and_then(|p| board.node(p));
        std::iter::successors(board.node(topic), up).take(1_000).last().map(|n| n.id.clone())
    }

    fn root_middle(&self, board: &Board, topic: &Id) -> f64 {
        self.root_id(board, topic).and_then(|id| board.node(&id)).map_or(0.0, |n| n.center().0)
    }

    pub(super) fn map_layout(&self, board: &Board, topic: &Id) -> Option<(Id, TreeLayout)> {
        let root = self.root_id(board, topic)?;
        match board.node(&root).map(|n| &n.kind) {
            Some(Kind::Topic { layout, .. }) => Some((root, layout.unwrap_or_default())),
            _ => None,
        }
    }

    pub(super) fn set_map_layout(&mut self, shell: &mut Shell, topic: &Id, layout: TreeLayout) {
        self.edit(shell, "Change map layout", |d| mind::set_layout(d, topic, layout));
    }

    /// Asks first when topics that were placed by hand would move.
    pub(super) fn ask_to_tidy(&mut self, shell: &mut Shell, topic: &Id, whole: bool) {
        let auto = self.board(shell).and_then(|b| self.map_layout(b, topic)).is_none_or(|(_, l)| l.auto);
        let Some(board) = self.board_mut(shell) else { return };
        let mut trial = board.edit(Actor::Human, "");
        let count = if whole { mind::tidy(&mut trial, topic) } else { tidy_branch(&mut trial, topic) };
        drop(trial);
        if count == 0 {
            return shell.toasts.info(if whole { "The map is tidy already." } else { "The branch is tidy already." });
        }
        if auto {
            return self.tidy(shell, topic, whole);
        }
        self.ask = Some(Ask::Tidy { topic: topic.clone(), whole, count });
    }

    pub(super) fn tidy(&mut self, shell: &mut Shell, topic: &Id, whole: bool) {
        let label = if whole { "Tidy map" } else { "Tidy branch" };
        self.edit(shell, label, |d| if whole { mind::tidy(d, topic) } else { tidy_branch(d, topic) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::canvas::{Info, layout};

    fn map() -> (Board, Id, Vec<Id>, Vec<Id>) {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let root = mind::create(&mut d, "Trip", 0.0, 0.0);
        mind::set_layout(&mut d, &root, TreeLayout { direction: TreeDirection::Right, auto: true });
        let tops: Vec<Id> = ["Hotel", "Food"].iter().map(|t| mind::add_child(&mut d, &root, t).unwrap()).collect();
        let low = ["Price", "Place"].iter().map(|t| mind::add_child(&mut d, &tops[0], t).unwrap()).collect();
        d.commit().unwrap();
        (board, root, tops, low)
    }

    #[test]
    fn moving_a_topic_by_hand_stops_the_automatic_layout_of_its_map() {
        let (mut board, root, tops, low) = map();
        let mut d = board.edit(Actor::Human, "Move");
        let whole = mind::with_branch(&d, &root);
        keep_places(&mut d, &whole);
        assert!(mind::layout_of(&d, &root).auto, "moving the whole map changes nothing");
        keep_places(&mut d, &[tops[0].clone(), low[0].clone()]);
        assert!(!mind::layout_of(&d, &root).auto);
        d.commit().unwrap();
    }

    #[test]
    fn tidying_a_branch_leaves_the_rest_alone() {
        let (mut board, root, tops, low) = map();
        let mut d = board.edit(Actor::Human, "Move");
        keep_places(&mut d, &[tops[0].clone()]);
        layout::translate(&mut d, std::slice::from_ref(&low[0]), 400.0, -300.0);
        layout::translate(&mut d, std::slice::from_ref(&tops[1]), 0.0, 500.0);
        d.commit().unwrap();
        let place = |b: &Board, id: &Id| b.node(id).map(|n| (n.x, n.y)).unwrap();
        let before = [&root, &tops[0], &tops[1]].map(|id| place(&board, id));
        let far = place(&board, &low[0]);
        let mut d = board.edit(Actor::Human, "Tidy");
        assert!(tidy_branch(&mut d, &tops[0]) > 0);
        d.commit().unwrap();
        assert_eq!([&root, &tops[0], &tops[1]].map(|id| place(&board, id)), before);
        assert_ne!(place(&board, &low[0]), far);
        let mut d = board.edit(Actor::Human, "Again");
        assert_eq!(tidy_branch(&mut d, &tops[0]), 0);
    }
}
