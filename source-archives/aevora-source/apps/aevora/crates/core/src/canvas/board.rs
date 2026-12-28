use super::model::{Edge, End, Info, Kind, Limits, Mark, Node, Rect};
use crate::{Actor, Id};
use geometry::Rects;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

const MAX_UNDO: usize = 400;
const MAX_AGENT_LOG: usize = 200;
/// In all steps of the log together, because its file is written again for each.
const MAX_AGENT_CHANGES: usize = 10_000;
const MERGE_SECONDS: i64 = 2;

/// Why a draft was refused. Nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub object: Option<Id>,
    pub reason: String,
}

impl Invalid {
    fn at(id: &Id, reason: impl Into<String>) -> Self {
        Self { object: Some(id.clone()), reason: reason.into() }
    }
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.object {
            Some(id) => write!(f, "{id}: {}", self.reason),
            None => f.write_str(&self.reason),
        }
    }
}

impl std::error::Error for Invalid {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "of")]
pub enum Change {
    Node { id: Id, before: Option<Box<Node>>, after: Option<Box<Node>> },
    Edge { id: Id, before: Option<Box<Edge>>, after: Option<Box<Edge>> },
    Info { before: Box<Info>, after: Box<Info> },
}

impl Change {
    fn inverse(self) -> Self {
        match self {
            Change::Node { id, before, after } => Change::Node { id, before: after, after: before },
            Change::Edge { id, before, after } => Change::Edge { id, before: after, after: before },
            Change::Info { before, after } => Change::Info { before: after, after: before },
        }
    }
}

/// One step that can be undone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tx {
    pub id: Id,
    pub seq: u64,
    pub at: Timestamp,
    pub by: Actor,
    pub label: String,
    pub changes: Vec<Change>,
    #[serde(skip)]
    merge: Option<&'static str>,
}

/// A line of the agent history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Logged {
    pub tx: Tx,
    #[serde(default)]
    pub reverted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reverted {
    pub undone: usize,
    /// Objects that a person changed since, which were left alone.
    pub kept: Vec<Id>,
}

pub struct Board {
    info: Info,
    nodes: HashMap<Id, Node>,
    edges: HashMap<Id, Edge>,
    /// Node ids from back to front.
    order: Vec<Id>,
    rects: Rects,
    /// The node behind each slot of `rects`.
    slots: Vec<Id>,
    slot_of: HashMap<Id, u32>,
    seq: u64,
    undo: Vec<Tx>,
    redo: Vec<Tx>,
    log: Vec<Logged>,
    /// The agent step behind each step that took one back.
    taken_back: HashMap<Id, Id>,
    pub(super) unsaved: Vec<Tx>,
    pub(super) log_dirty: bool,
}

impl Board {
    pub fn new(info: Info) -> Self {
        Self {
            info,
            nodes: HashMap::new(),
            edges: HashMap::new(),
            order: Vec::new(),
            rects: Rects::default(),
            slots: Vec::new(),
            slot_of: HashMap::new(),
            seq: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            log: Vec::new(),
            taken_back: HashMap::new(),
            unsaved: Vec::new(),
            log_dirty: false,
        }
    }

    /// Builds a board from stored parts. Anything that breaks a rule is left
    /// out and counted.
    pub(super) fn restore(info: Info, seq: u64, nodes: Vec<Node>, edges: Vec<Edge>, log: Vec<Logged>) -> (Self, usize) {
        let mut board = Self::new(info);
        board.seq = seq;
        board.log = log;
        let mut dropped = 0;
        for node in nodes {
            match check_node(&node) {
                Ok(()) => {
                    board.nodes.insert(node.id.clone(), node);
                }
                Err(_) => dropped += 1,
            }
        }
        for edge in edges {
            board.edges.insert(edge.id.clone(), edge);
        }
        dropped += board.heal();
        board.reindex();
        (board, dropped)
    }

    /// Removes references that lead nowhere.
    pub(super) fn heal(&mut self) -> usize {
        let before = self.edges.len();
        let nodes = &self.nodes;
        self.edges.retain(|_, e| {
            [&e.from, &e.to].into_iter().all(|end| end.node().is_none_or(|n| nodes.contains_key(n)))
                && check_edge(e).is_ok()
        });
        let mut fixes = before - self.edges.len();
        let ids: Vec<Id> = self.nodes.keys().cloned().collect();
        for id in ids {
            let group_ok = check_group(&id, &|id| self.nodes.get(id)).is_ok();
            let parent_ok = check_parent(&id, &|id| self.nodes.get(id)).is_ok();
            if let Some(node) = self.nodes.get_mut(&id) {
                if !group_ok {
                    node.group = None;
                    fixes += 1;
                }
                if !parent_ok && let Kind::Topic { parent, layout, .. } = &mut node.kind {
                    *parent = None;
                    layout.get_or_insert_default();
                    fixes += 1;
                }
            }
        }
        fixes
    }

    pub fn info(&self) -> &Info {
        &self.info
    }

    pub fn id(&self) -> &Id {
        &self.info.id
    }

    /// Makes [`Self::seq`] higher than `other`, for a board that takes the
    /// place of another one.
    pub(super) fn raise_seq(&mut self, other: u64) {
        self.seq = self.seq.max(other + 1);
    }

    /// Goes up with every change.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn node(&self, id: &Id) -> Option<&Node> {
        self.nodes.get(id)
    }

    pub fn edge(&self, id: &Id) -> Option<&Edge> {
        self.edges.get(id)
    }

    /// Nodes from back to front.
    pub fn nodes(&self) -> impl DoubleEndedIterator<Item = &Node> {
        self.order.iter().filter_map(|id| self.nodes.get(id))
    }

    pub fn edges(&self) -> impl Iterator<Item = &Edge> {
        self.edges.values()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty()
    }

    pub fn edges_of<'a>(&'a self, id: &'a Id) -> impl Iterator<Item = &'a Edge> {
        self.edges.values().filter(move |e| e.touches(id))
    }

    pub fn members<'a>(&'a self, group: &'a Id) -> impl Iterator<Item = &'a Node> {
        self.nodes.values().filter(move |n| n.group.as_ref() == Some(group))
    }

    /// Everything inside a group, at any depth.
    pub fn members_deep(&self, group: &Id) -> Vec<Id> {
        let mut out = Vec::new();
        let mut open = vec![group.clone()];
        while let Some(group) = open.pop() {
            for member in self.members(&group) {
                out.push(member.id.clone());
                if member.is_group() {
                    open.push(member.id.clone());
                }
            }
        }
        out
    }

    /// The smallest box around everything, or around the given objects.
    pub fn bounds<'a>(&self, ids: impl IntoIterator<Item = &'a Id>) -> Option<Rect> {
        ids.into_iter().filter_map(|id| self.nodes.get(id)).map(Node::rect).reduce(|a, b| a.union(b))
    }

    pub fn content_bounds(&self) -> Option<Rect> {
        let hidden = self.hidden();
        let nodes = self.nodes.values().filter(|n| !hidden.contains(&n.id)).map(Node::rect);
        let points = self.edges.values().flat_map(|e| [&e.from, &e.to]).filter_map(|end| match end {
            End::Point { x, y } => Some(Rect::new(*x, *y, *x, *y)),
            End::Node { .. } => None,
        });
        nodes.chain(points).reduce(|a, b| a.union(b))
    }

    /// Topics inside a collapsed branch.
    pub fn hidden(&self) -> HashSet<Id> {
        let mut out = HashSet::new();
        let children = super::mind::children_map(self);
        let mut open: Vec<Id> = self
            .nodes
            .values()
            .filter(|n| matches!(n.kind, Kind::Topic { collapsed: true, .. }))
            .map(|n| n.id.clone())
            .collect();
        while let Some(id) = open.pop() {
            for child in children.get(&id).into_iter().flatten() {
                if out.insert(child.clone()) {
                    open.push(child.clone());
                }
            }
        }
        out
    }

    // Finding things by place

    /// Nodes that touch `view`, from back to front. `scratch` is reused
    /// between calls so that a frame does not allocate.
    pub fn in_view(&self, view: Rect, scratch: &mut Vec<u32>) -> Vec<&Node> {
        scratch.clear();
        self.rects.touching(view, scratch);
        let mut out: Vec<&Node> =
            scratch.iter().filter_map(|slot| self.nodes.get(&self.slots[*slot as usize])).collect();
        out.sort_by(|a, b| a.z.total_cmp(&b.z).then_with(|| a.id.cmp(&b.id)));
        out
    }

    pub fn rects(&self) -> &Rects {
        &self.rects
    }

    pub fn slot(&self, id: &Id) -> Option<u32> {
        self.slot_of.get(id).copied()
    }

    // Changing things

    pub fn edit(&mut self, by: Actor, label: impl Into<String>) -> Draft<'_> {
        Draft {
            board: self,
            by,
            label: label.into(),
            merge: None,
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
            info: None,
            span: None,
        }
    }

    fn apply(&mut self, tx: &Tx) {
        let mut resort = false;
        for change in &tx.changes {
            match change {
                Change::Node { id, after, .. } => {
                    let old_z = self.nodes.get(id).map(|n| n.z);
                    match after {
                        Some(node) => {
                            resort |= old_z != Some(node.z);
                            self.place(id, node.rect());
                            self.nodes.insert(id.clone(), (**node).clone());
                        }
                        None => {
                            resort = true;
                            self.unplace(id);
                            self.nodes.remove(id);
                        }
                    }
                }
                Change::Edge { id, after, .. } => match after {
                    Some(edge) => {
                        self.edges.insert(id.clone(), (**edge).clone());
                    }
                    None => {
                        self.edges.remove(id);
                    }
                },
                Change::Info { after, .. } => {
                    let rev = self.info.rev;
                    self.info = Info { rev, ..(**after).clone() };
                }
            }
        }
        self.info.updated = tx.at;
        self.info.rev += 1;
        if resort {
            self.sort();
        }
    }

    fn place(&mut self, id: &Id, rect: Rect) {
        if let Some(slot) = self.slot_of.get(id) {
            self.rects.set(*slot as usize, rect);
        } else {
            self.slot_of.insert(id.clone(), self.slots.len() as u32);
            self.slots.push(id.clone());
            self.rects.push(rect);
        }
    }

    fn unplace(&mut self, id: &Id) {
        let Some(slot) = self.slot_of.remove(id) else { return };
        self.rects.swap_remove(slot as usize);
        self.slots.swap_remove(slot as usize);
        if let Some(moved) = self.slots.get(slot as usize) {
            self.slot_of.insert(moved.clone(), slot);
        }
    }

    fn sort(&mut self) {
        let mut order: Vec<Id> = self.nodes.keys().cloned().collect();
        order.sort_by(|a, b| self.nodes[a].z.total_cmp(&self.nodes[b].z).then_with(|| a.cmp(b)));
        self.order = order;
    }

    pub(super) fn reindex(&mut self) {
        self.rects = Rects::default();
        self.slots.clear();
        self.slot_of.clear();
        self.sort();
        for id in self.order.clone() {
            let rect = self.nodes[&id].rect();
            self.place(&id, rect);
        }
    }

    fn run(
        &mut self,
        by: Actor,
        label: String,
        merge: Option<&'static str>,
        keep_marks: bool,
        mut changes: Vec<Change>,
    ) -> Tx {
        let at = crate::time::now();
        let id = Id::new("tx");
        let mark = match &by {
            Actor::Agent(agent) => Some(Mark { agent: agent.clone(), tx: id.clone(), at }),
            Actor::Human => None,
        };
        for change in &mut changes {
            match change {
                Change::Node { before, after: Some(after), .. } => {
                    after.rev = before.as_ref().map_or(after.rev, |b| b.rev.max(after.rev)) + 1;
                    (after.by, after.updated) = (by.clone(), at);
                    if !keep_marks {
                        after.mark = mark.clone();
                    }
                }
                Change::Edge { before, after: Some(after), .. } => {
                    after.rev = before.as_ref().map_or(after.rev, |b| b.rev.max(after.rev)) + 1;
                    (after.by, after.updated) = (by.clone(), at);
                    if !keep_marks {
                        after.mark = mark.clone();
                    }
                }
                _ => {}
            }
        }
        self.seq += 1;
        let tx = Tx { id, seq: self.seq, at, by, label, changes, merge };
        self.apply(&tx);
        self.unsaved.push(tx.clone());
        tx
    }

    /// The newest step stays, however large it is.
    fn shorten_log(&mut self) {
        let mut changes = 0;
        let fits = |l: &&Logged| {
            let newest = changes == 0;
            changes += l.tx.changes.len();
            newest || changes <= MAX_AGENT_CHANGES
        };
        let keep = self.log.iter().rev().take(MAX_AGENT_LOG).take_while(fits).count();
        self.log.drain(..self.log.len() - keep);
    }

    fn remember(&mut self, tx: Tx) {
        if tx.by.is_agent() {
            self.log.push(Logged { tx: tx.clone(), reverted: false });
            self.shorten_log();
            self.log_dirty = true;
        }
        self.redo.clear();
        if let Some(last) = self.undo.last_mut()
            && tx.merge.is_some()
            && last.merge == tx.merge
            && last.by == tx.by
            && tx.at.as_second() - last.at.as_second() <= MERGE_SECONDS
            && last.changes.iter().map(key).eq(tx.changes.iter().map(key))
        {
            for (old, new) in last.changes.iter_mut().zip(tx.changes) {
                match (old, new) {
                    (Change::Node { after, .. }, Change::Node { after: new, .. }) => *after = new,
                    (Change::Edge { after, .. }, Change::Edge { after: new, .. }) => *after = new,
                    (Change::Info { after, .. }, Change::Info { after: new, .. }) => *after = new,
                    _ => {}
                }
            }
            (last.at, last.seq) = (tx.at, tx.seq);
            return;
        }
        self.undo.push(tx);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The step that `undo` would take back.
    pub fn next_undo(&self) -> Option<&Tx> {
        self.undo.last()
    }

    pub fn next_redo(&self) -> Option<&Tx> {
        self.redo.last()
    }

    /// Takes back the last step, whoever made it.
    pub fn undo(&mut self) -> Option<Tx> {
        let tx = self.undo.pop()?;
        self.flag(&tx.id, true);
        let done = self.reverse(&tx, format!("Undo: {}", tx.label));
        self.redo.push(tx);
        Some(done)
    }

    pub fn redo(&mut self) -> Option<Tx> {
        let tx = self.redo.pop()?;
        self.flag(&tx.id, false);
        let changes = self.rebase(tx.changes.clone());
        let done = self.run(tx.by.clone(), format!("Redo: {}", tx.label), None, true, changes);
        self.undo.push(tx);
        Some(done)
    }

    /// Undoing a step that took an agent step back brings that one back.
    fn flag(&mut self, tx: &Id, reverted: bool) {
        let (tx, reverted) = self.taken_back.get(tx).map_or((tx, reverted), |step| (step, !reverted));
        if let Some(entry) = self.log.iter_mut().find(|l| l.tx.id == *tx) {
            entry.reverted = reverted;
            self.log_dirty = true;
        }
    }

    fn reverse(&mut self, tx: &Tx, label: String) -> Tx {
        let changes = tx.changes.iter().rev().cloned().map(Change::inverse).collect();
        let changes = self.rebase(changes);
        self.run(Actor::Human, label, None, true, changes)
    }

    /// Puts the current state in as `before`, so that revisions keep rising.
    fn rebase(&self, changes: Vec<Change>) -> Vec<Change> {
        changes
            .into_iter()
            .map(|change| match change {
                Change::Node { before, after, id } => {
                    let current = self.nodes.get(&id).cloned().map(Box::new);
                    Change::Node { before: current.or(before.filter(|_| after.is_none())), after, id }
                }
                Change::Edge { before, after, id } => {
                    let current = self.edges.get(&id).cloned().map(Box::new);
                    Change::Edge { before: current.or(before.filter(|_| after.is_none())), after, id }
                }
                Change::Info { after, .. } => Change::Info { before: Box::new(self.info.clone()), after },
            })
            .collect()
    }

    // Agent history

    pub fn log(&self) -> &[Logged] {
        &self.log
    }

    /// Objects an agent changed that nobody has looked at yet.
    pub fn marked(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values().filter(|n| n.mark.is_some())
    }

    /// Accepts agent changes, which removes their marks. It is not a step in
    /// the undo history because nothing about the content changes.
    pub fn accept(&mut self, ids: &[Id]) {
        let mut changes = Vec::new();
        for id in ids {
            if let Some(node) = self.nodes.get_mut(id).filter(|n| n.mark.is_some()) {
                let before = Box::new(node.clone());
                node.mark = None;
                changes.push(Change::Node {
                    id: id.clone(),
                    before: Some(before),
                    after: Some(Box::new(node.clone())),
                });
            } else if let Some(edge) = self.edges.get_mut(id).filter(|e| e.mark.is_some()) {
                let before = Box::new(edge.clone());
                edge.mark = None;
                changes.push(Change::Edge {
                    id: id.clone(),
                    before: Some(before),
                    after: Some(Box::new(edge.clone())),
                });
            }
        }
        if !changes.is_empty() {
            self.seq += 1;
            self.unsaved.push(Tx {
                id: Id::new("tx"),
                seq: self.seq,
                at: crate::time::now(),
                by: Actor::Human,
                label: "Keep agent changes".into(),
                changes,
                merge: None,
            });
        }
    }

    /// The group, the topic above and both ends, as far as an object has them.
    fn stands_on(&self, id: &Id) -> impl Iterator<Item = Id> {
        let node = self.nodes.get(id);
        let group = node.and_then(|n| n.group.clone());
        let above = node.and_then(|n| n.topic_parent().cloned());
        let edge = self.edges.get(id);
        let from = edge.and_then(|e| e.from.node().cloned());
        let to = edge.and_then(|e| e.to.node().cloned());
        [group, above, from, to].into_iter().flatten()
    }

    /// Takes back one agent step from the middle of the history. Objects that
    /// changed since, or that newer things depend on, are left alone.
    pub fn revert(&mut self, tx: &Id) -> Option<Reverted> {
        let logged = self.log.iter().find(|l| l.tx.id == *tx && !l.reverted)?.clone();
        let mut out = Reverted::default();
        let ours: HashSet<Id> = logged.tx.changes.iter().filter_map(key).collect();
        let others = self.nodes.keys().chain(self.edges.keys()).filter(|id| !ours.contains(*id));
        let used: HashSet<Id> = others.flat_map(|id| self.stands_on(id)).collect();
        let mut safe = Vec::new();
        for change in &logged.tx.changes {
            if let Change::Info { before, after } = change {
                let (info, undone, kept) = self.info.without(before, after);
                if undone {
                    safe.push(Change::Info { before: Box::new(info), after: after.clone() });
                }
                if kept {
                    out.kept.push(self.info.id.clone());
                }
            }
            let unchanged = match change {
                Change::Node { id, after, .. } => match (self.nodes.get(id), after) {
                    (Some(now), Some(then)) => now.same_content(then),
                    (None, None) => true,
                    _ => false,
                },
                Change::Edge { id, after, .. } => match (self.edges.get(id), after) {
                    (Some(now), Some(then)) => now.same_content(then),
                    (None, None) => true,
                    _ => false,
                },
                Change::Info { .. } => continue,
            };
            let needed = matches!(change, Change::Node { id, before: None, .. } if used.contains(id));
            if unchanged && !needed {
                safe.push(change.clone());
            } else {
                out.kept.extend(key(change));
            }
        }
        // A kept object must not lose something it stands on.
        let mut made: HashSet<Id> =
            safe.iter().filter(|c| matches!(c, Change::Node { before: None, .. })).filter_map(key).collect();
        let mut at = 0;
        while let Some(id) = out.kept.get(at).cloned() {
            out.kept.extend(self.stands_on(&id).filter(|below| made.remove(below)));
            at += 1;
        }
        let kept: HashSet<&Id> = out.kept.iter().collect();
        safe.retain(|c| key(c).is_none_or(|id| !kept.contains(&id)));
        out.undone = safe.len();
        if !safe.is_empty() {
            let partial = Tx { changes: safe, ..logged.tx.clone() };
            let label = format!("Take back: {}", logged.tx.label);
            let done = self.reverse(&partial, label);
            self.heal();
            self.redo.clear();
            self.flag(tx, true);
            self.taken_back.insert(done.id.clone(), tx.clone());
            self.undo.push(done);
        }
        Some(out)
    }
}

fn key(change: &Change) -> Option<Id> {
    match change {
        Change::Node { id, .. } | Change::Edge { id, .. } => Some(id.clone()),
        Change::Info { .. } => None,
    }
}

/// A set of changes that is applied all at once or not at all.
pub struct Draft<'b> {
    board: &'b mut Board,
    by: Actor,
    label: String,
    merge: Option<&'static str>,
    nodes: BTreeMap<Id, Option<Node>>,
    edges: BTreeMap<Id, Option<Edge>>,
    info: Option<Info>,
    /// The lowest and highest place in the drawing order, once it was needed.
    span: Option<(f64, f64)>,
}

impl Draft<'_> {
    /// Joins this step with the one before it when both have the same key and
    /// follow each other quickly, such as while typing.
    pub fn merge_as(mut self, key: &'static str) -> Self {
        self.merge = Some(key);
        self
    }

    pub fn board(&self) -> &Board {
        self.board
    }

    pub fn node(&self, id: &Id) -> Option<&Node> {
        match self.nodes.get(id) {
            Some(staged) => staged.as_ref(),
            None => self.board.nodes.get(id),
        }
    }

    pub fn edge(&self, id: &Id) -> Option<&Edge> {
        match self.edges.get(id) {
            Some(staged) => staged.as_ref(),
            None => self.board.edges.get(id),
        }
    }

    /// All nodes as they would be after this draft, in no fixed order.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        let old = self.board.nodes.values().filter(|n| !self.nodes.contains_key(&n.id));
        old.chain(self.nodes.values().flatten())
    }

    pub fn edges(&self) -> impl Iterator<Item = &Edge> {
        let old = self.board.edges.values().filter(|e| !self.edges.contains_key(&e.id));
        old.chain(self.edges.values().flatten())
    }

    fn span(&self) -> (f64, f64) {
        let look = || self.nodes().fold((0.0, 0.0), |(low, high), n| (n.z.min(low), n.z.max(high)));
        self.span.unwrap_or_else(look)
    }

    pub fn top(&self) -> f64 {
        self.span().1
    }

    pub fn bottom(&self) -> f64 {
        self.span().0
    }

    fn stage(&mut self, node: Node) {
        if let Some((low, high)) = &mut self.span {
            (*low, *high) = (low.min(node.z), high.max(node.z));
        }
        self.nodes.insert(node.id.clone(), Some(node));
    }

    /// Adds a node, or replaces the one with the same id. A new node without a
    /// place in the drawing order goes on top; a group goes to the back.
    pub fn put(&mut self, mut node: Node) -> Id {
        if !node.z.is_finite() {
            let (low, high) = self.span();
            self.span = Some((low, high));
            node.z = if node.is_group() { low - 1.0 } else { high + 1.0 };
        }
        let id = node.id.clone();
        self.stage(node);
        id
    }

    pub fn update(&mut self, id: &Id, change: impl FnOnce(&mut Node)) -> bool {
        let Some(mut node) = self.node(id).cloned() else { return false };
        change(&mut node);
        node.id = id.clone();
        self.stage(node);
        true
    }

    /// Removes a node with its connectors, the members of a group, and the
    /// branch below a topic.
    pub fn remove(&mut self, id: &Id) {
        self.remove_all(std::slice::from_ref(id));
    }

    /// Removes many nodes like [`Draft::remove`], and looks at the other nodes
    /// and the connectors only once.
    pub fn remove_all(&mut self, ids: &[Id]) {
        let mut inside: HashMap<Id, Vec<Id>> = HashMap::new();
        if ids.iter().any(|id| self.node(id).is_some_and(|n| n.is_group() || n.is_topic())) {
            for node in self.nodes() {
                for above in node.group.iter().chain(node.topic_parent()) {
                    inside.entry(above.clone()).or_default().push(node.id.clone());
                }
            }
        }
        let (mut open, mut gone) = (ids.to_vec(), HashSet::new());
        while let Some(id) = open.pop() {
            if self.node(&id).is_some() && gone.insert(id.clone()) {
                open.extend(inside.remove(&id).unwrap_or_default());
            }
        }
        let at = |end: &End| end.node().is_some_and(|n| gone.contains(n));
        let attached: Vec<Id> = self.edges().filter(|e| at(&e.from) || at(&e.to)).map(|e| e.id.clone()).collect();
        for edge in attached {
            self.remove_edge(&edge);
        }
        self.nodes.extend(gone.into_iter().map(|id| (id, None)));
    }

    /// Removes a group and keeps what is in it.
    pub fn ungroup(&mut self, id: &Id) {
        let Some(outer) = self.node(id).filter(|n| n.is_group()).map(|n| n.group.clone()) else { return };
        let members: Vec<Id> = self.nodes().filter(|n| n.group.as_ref() == Some(id)).map(|n| n.id.clone()).collect();
        for member in members {
            self.update(&member, |n| n.group = outer.clone());
        }
        let attached: Vec<Id> = self.edges().filter(|e| e.touches(id)).map(|e| e.id.clone()).collect();
        for edge in attached {
            self.remove_edge(&edge);
        }
        self.nodes.insert(id.clone(), None);
    }

    pub fn put_edge(&mut self, edge: Edge) -> Id {
        let id = edge.id.clone();
        self.edges.insert(id.clone(), Some(edge));
        id
    }

    pub fn update_edge(&mut self, id: &Id, change: impl FnOnce(&mut Edge)) -> bool {
        let Some(mut edge) = self.edge(id).cloned() else { return false };
        change(&mut edge);
        edge.id = id.clone();
        self.edges.insert(id.clone(), Some(edge));
        true
    }

    pub fn remove_edge(&mut self, id: &Id) {
        self.edges.insert(id.clone(), None);
    }

    pub fn info(&mut self, change: impl FnOnce(&mut Info)) {
        let mut info = self.info.take().unwrap_or_else(|| self.board.info.clone());
        let id = info.id.clone();
        change(&mut info);
        info.id = id;
        self.info = Some(info);
    }

    /// Checks everything and applies it as one step. `Ok(None)` means nothing
    /// would change.
    pub fn commit(self) -> Result<Option<Id>, Invalid> {
        self.check()?;
        let Draft { board, by, label, merge, nodes, edges, info, .. } = self;
        let mut changes = Vec::new();
        for (id, after) in nodes {
            let before = board.nodes.get(&id);
            let same = match (before, &after) {
                (Some(a), Some(b)) => a.same_content(b),
                (None, None) => true,
                _ => false,
            };
            if !same {
                changes.push(Change::Node { before: before.cloned().map(Box::new), after: after.map(Box::new), id });
            }
        }
        for (id, after) in edges {
            let before = board.edges.get(&id);
            let same = match (before, &after) {
                (Some(a), Some(b)) => a.same_content(b),
                (None, None) => true,
                _ => false,
            };
            if !same {
                changes.push(Change::Edge { before: before.cloned().map(Box::new), after: after.map(Box::new), id });
            }
        }
        if let Some(info) = info.filter(|i| *i != board.info) {
            changes.push(Change::Info { before: Box::new(board.info.clone()), after: Box::new(info) });
        }
        if changes.is_empty() {
            return Ok(None);
        }
        let tx = board.run(by, label, merge, false, changes);
        let id = tx.id.clone();
        board.remember(tx);
        Ok(Some(id))
    }

    fn check(&self) -> Result<(), Invalid> {
        let gone_nodes = self.nodes.iter().filter(|(id, n)| n.is_none() && self.board.nodes.contains_key(*id)).count();
        let new_nodes = self.nodes.iter().filter(|(id, n)| n.is_some() && !self.board.nodes.contains_key(*id)).count();
        let new_edges = self.edges.iter().filter(|(id, e)| e.is_some() && !self.board.edges.contains_key(*id)).count();
        if self.board.nodes.len() + new_nodes - gone_nodes > Limits::NODES {
            return Err(Invalid { object: None, reason: format!("a canvas holds at most {} objects", Limits::NODES) });
        }
        if self.board.edges.len() + new_edges > Limits::EDGES {
            return Err(Invalid {
                object: None,
                reason: format!("a canvas holds at most {} connectors", Limits::EDGES),
            });
        }
        let look = |id: &Id| self.node(id);
        for (id, node) in &self.nodes {
            let Some(node) = node else { continue };
            check_node(node)?;
            check_group(id, &look)?;
            check_parent(id, &look)?;
        }
        for edge in self.edges.values().flatten() {
            check_edge(edge)?;
            for end in [&edge.from, &edge.to] {
                if let Some(node) = end.node().filter(|n| self.node(n).is_none()) {
                    return Err(Invalid::at(&edge.id, format!("there is no object {node} to connect to")));
                }
            }
        }
        if self.nodes.values().any(Option::is_none) {
            for node in self.nodes() {
                check_group(&node.id, &look)?;
                check_parent(&node.id, &look)?;
            }
            for edge in self.edges() {
                if let Some(end) =
                    [&edge.from, &edge.to].into_iter().find_map(|e| e.node().filter(|n| self.node(n).is_none()))
                {
                    return Err(Invalid::at(&edge.id, format!("it is connected to {end}, which would be removed")));
                }
            }
        }
        if let Some(info) = &self.info
            && (info.title.len() > 500 || info.description.len() > Limits::TEXT)
        {
            return Err(Invalid { object: None, reason: "the title or description is too long".into() });
        }
        Ok(())
    }
}

fn check_node(node: &Node) -> Result<(), Invalid> {
    let place = [node.x, node.y].iter().all(|v| v.is_finite() && v.abs() <= Limits::COORDINATE);
    let size = [node.w, node.h].iter().all(|v| v.is_finite() && (Limits::MIN_SIZE..=Limits::SIZE).contains(v));
    if !place || !node.z.is_finite() {
        return Err(Invalid::at(&node.id, "its position is not a usable number"));
    }
    if !size {
        return Err(Invalid::at(
            &node.id,
            format!("its width and height must be between {} and {}", Limits::MIN_SIZE, Limits::SIZE),
        ));
    }
    if node.all_text().len() > Limits::TEXT {
        return Err(Invalid::at(&node.id, format!("its text is longer than {} bytes", Limits::TEXT)));
    }
    match &node.kind {
        Kind::Ink { points, width } => {
            let ok = (2..=Limits::INK_POINTS).contains(&points.len())
                && width.is_finite()
                && points.iter().flatten().all(|v| v.is_finite() && (-0.5..=1.5).contains(v));
            if !ok {
                return Err(Invalid::at(&node.id, "its line has unusable points"));
            }
        }
        Kind::Image { file, .. } if file.is_empty() || file.contains(['/', '\\']) || file.starts_with('.') => {
            return Err(Invalid::at(&node.id, "an image must be a file name from the attachments folder"));
        }
        Kind::Link { url, .. } if !is_web_link(url) => {
            return Err(Invalid::at(&node.id, "a link must start with http://, https:// or mailto:"));
        }
        Kind::Topic { order, .. } if !order.is_finite() => {
            return Err(Invalid::at(&node.id, "its order is not a usable number"));
        }
        _ => {}
    }
    Ok(())
}

pub fn is_web_link(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    ["http://", "https://", "mailto:"].iter().any(|p| lower.starts_with(p)) && !url.contains(char::is_whitespace)
}

fn check_edge(edge: &Edge) -> Result<(), Invalid> {
    for end in [&edge.from, &edge.to] {
        if let End::Point { x, y } = end
            && ![x, y].iter().all(|v| v.is_finite() && v.abs() <= Limits::COORDINATE)
        {
            return Err(Invalid::at(&edge.id, "its end is not a usable position"));
        }
    }
    if edge.from.node().is_some() && edge.from.node() == edge.to.node() {
        return Err(Invalid::at(&edge.id, "a connector needs two different objects"));
    }
    if edge.label.len() > 2_000 {
        return Err(Invalid::at(&edge.id, "its label is too long"));
    }
    Ok(())
}

fn check_group<'a>(id: &Id, look: &dyn Fn(&Id) -> Option<&'a Node>) -> Result<(), Invalid> {
    let mut current = look(id).and_then(|n| n.group.clone());
    let mut depth = 0;
    while let Some(group) = current {
        let Some(node) = look(&group).filter(|n| n.is_group()) else {
            return Err(Invalid::at(id, format!("there is no group {group}")));
        };
        depth += 1;
        if group == *id || depth > 64 {
            return Err(Invalid::at(id, "a group cannot be inside itself"));
        }
        current = node.group.clone();
    }
    Ok(())
}

fn check_parent<'a>(id: &Id, look: &dyn Fn(&Id) -> Option<&'a Node>) -> Result<(), Invalid> {
    let mut current = look(id).and_then(|n| n.topic_parent().cloned());
    let mut depth = 0;
    while let Some(parent) = current {
        let Some(node) = look(&parent).filter(|n| n.is_topic()) else {
            return Err(Invalid::at(id, format!("there is no topic {parent}")));
        };
        depth += 1;
        if parent == *id || depth > 1_000 {
            return Err(Invalid::at(id, "a topic cannot be below itself"));
        }
        current = node.topic_parent().cloned();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Board {
        Board::new(Info::new("Test"))
    }

    fn sticky(text: &str, x: f64) -> Node {
        Node::new(Kind::Sticky { text: text.into() }, x, 0.0)
    }

    fn add(board: &mut Board, by: Actor, node: Node) -> Id {
        let mut draft = board.edit(by, "Add");
        let id = draft.put(node);
        draft.commit().unwrap();
        id
    }

    fn agent() -> Actor {
        Actor::Agent("Vouy".into())
    }

    fn text(board: &Board, id: &Id) -> String {
        board.node(id).unwrap().kind.text().unwrap().to_string()
    }

    #[test]
    fn adds_moves_and_removes_with_undo_and_redo() {
        let mut b = board();
        let id = add(&mut b, Actor::Human, sticky("a", 0.0));
        let mut d = b.edit(Actor::Human, "Move");
        d.update(&id, |n| n.x = 50.0);
        d.commit().unwrap();
        let mut d = b.edit(Actor::Human, "Delete");
        d.remove(&id);
        d.commit().unwrap();
        assert!(b.is_empty());
        b.undo().unwrap();
        assert_eq!(b.node(&id).unwrap().x, 50.0);
        b.undo().unwrap();
        assert_eq!(b.node(&id).unwrap().x, 0.0);
        b.redo().unwrap();
        assert_eq!(b.node(&id).unwrap().x, 50.0);
        b.undo();
        b.undo();
        assert!(b.is_empty() && !b.can_undo());
        while b.redo().is_some() {}
        assert!(b.is_empty() && !b.can_redo());
    }

    #[test]
    fn a_bad_draft_changes_nothing() {
        let mut b = board();
        let id = add(&mut b, Actor::Human, sticky("a", 0.0));
        let seq = b.seq();
        let mut d = b.edit(agent(), "Map");
        d.update(&id, |n| n.x = 9.0);
        let other = d.put(sticky("b", 10.0));
        d.put_edge(Edge::new(End::on(other), End::on(Id::new("k"))));
        assert!(d.commit().unwrap_err().reason.contains("no object"));
        assert_eq!((b.len(), b.seq(), b.node(&id).unwrap().x), (1, seq, 0.0));
    }

    #[test]
    fn refuses_numbers_and_sizes_that_cannot_be_drawn() {
        for change in [
            (|n: &mut Node| n.x = f64::NAN) as fn(&mut Node),
            |n| n.y = f64::INFINITY,
            |n| n.w = 0.0,
            |n| n.h = -5.0,
            |n| n.x = 1.0e12,
            |n| n.kind = Kind::Link { url: "javascript:alert(1)".into(), title: String::new() },
            |n| n.kind = Kind::Image { file: "../secret.png".into(), alt: String::new() },
            |n| n.kind = Kind::Sticky { text: "x".repeat(Limits::TEXT + 1) },
        ] {
            let mut b = board();
            let mut node = sticky("a", 0.0);
            change(&mut node);
            let mut d = b.edit(Actor::Human, "x");
            d.put(node);
            assert!(d.commit().is_err());
            assert!(b.is_empty());
        }
    }

    #[test]
    fn removing_a_node_takes_its_connectors_along() {
        let mut b = board();
        let (one, two) = (add(&mut b, Actor::Human, sticky("a", 0.0)), add(&mut b, Actor::Human, sticky("b", 300.0)));
        let mut d = b.edit(Actor::Human, "Connect");
        let edge = d.put_edge(Edge::new(End::on(one.clone()), End::on(two)));
        d.commit().unwrap();
        let mut d = b.edit(Actor::Human, "Delete");
        d.remove(&one);
        d.commit().unwrap();
        assert!(b.edge(&edge).is_none());
        b.undo();
        assert!(b.edge(&edge).is_some() && b.node(&one).is_some());
    }

    #[test]
    fn groups_cannot_loop_and_ungroup_keeps_members() {
        let mut b = board();
        let mut d = b.edit(Actor::Human, "Group");
        let outer = d.put(Node::new(Kind::Group { title: "o".into() }, 0.0, 0.0));
        let mut inner = Node::new(Kind::Group { title: "i".into() }, 0.0, 0.0);
        inner.group = Some(outer.clone());
        let inner = d.put(inner);
        let mut leaf = sticky("a", 0.0);
        leaf.group = Some(inner.clone());
        let leaf = d.put(leaf);
        d.commit().unwrap();
        assert_eq!(b.members_deep(&outer).len(), 2);
        let mut d = b.edit(Actor::Human, "Loop");
        d.update(&outer, |n| n.group = Some(inner.clone()));
        assert!(d.commit().is_err());
        let mut d = b.edit(Actor::Human, "Ungroup");
        d.ungroup(&inner);
        d.commit().unwrap();
        assert_eq!(b.node(&leaf).unwrap().group, Some(outer.clone()));
        let mut d = b.edit(Actor::Human, "Delete");
        d.remove(&outer);
        d.commit().unwrap();
        assert!(b.is_empty());
    }

    #[test]
    fn quick_edits_of_one_object_are_one_undo_step() {
        let mut b = board();
        let id = add(&mut b, Actor::Human, sticky("", 0.0));
        for word in ["h", "he", "hey"] {
            let mut d = b.edit(Actor::Human, "Type").merge_as("text");
            d.update(&id, |n| *n.kind.text_mut().unwrap() = word.into());
            d.commit().unwrap();
        }
        assert_eq!(text(&b, &id), "hey");
        b.undo();
        assert_eq!(text(&b, &id), "");
        b.redo();
        assert_eq!(text(&b, &id), "hey");
    }

    #[test]
    fn agent_changes_are_marked_until_a_person_acts() {
        let mut b = board();
        let id = add(&mut b, agent(), sticky("a", 0.0));
        assert_eq!(b.node(&id).unwrap().mark.as_ref().unwrap().agent, "Vouy");
        assert_eq!(b.marked().count(), 1);
        b.accept(std::slice::from_ref(&id));
        assert_eq!(b.marked().count(), 0);
        let id = add(&mut b, agent(), sticky("b", 0.0));
        let mut d = b.edit(Actor::Human, "Move");
        d.update(&id, |n| n.x = 5.0);
        d.commit().unwrap();
        assert!(b.node(&id).unwrap().mark.is_none());
    }

    #[test]
    fn taking_back_an_agent_step_keeps_what_a_person_changed() {
        let mut b = board();
        let mut d = b.edit(agent(), "Make a plan");
        let (one, two) = (d.put(sticky("one", 0.0)), d.put(sticky("two", 300.0)));
        let edge = d.put_edge(Edge::new(End::on(one.clone()), End::on(two.clone())));
        let tx = d.commit().unwrap().unwrap();
        let mine = add(&mut b, Actor::Human, sticky("mine", 600.0));
        let mut d = b.edit(Actor::Human, "Edit");
        d.update(&two, |n| *n.kind.text_mut().unwrap() = "two, by me".into());
        d.commit().unwrap();
        let result = b.revert(&tx).unwrap();
        assert_eq!(result, Reverted { undone: 2, kept: vec![two.clone()] });
        assert!(b.node(&one).is_none() && b.edge(&edge).is_none());
        assert_eq!(text(&b, &two), "two, by me");
        assert!(b.node(&mine).is_some());
        assert!(b.revert(&tx).is_none(), "a step is taken back once");
        b.undo();
        assert!(b.node(&one).is_some() && b.edge(&edge).is_some());
    }

    #[test]
    fn a_step_can_be_taken_back_again_after_that_was_undone() {
        let mut b = board();
        add(&mut b, agent(), sticky("theirs", 0.0));
        let tx = b.log()[0].tx.id.clone();
        for _ in 0..2 {
            assert_eq!(b.revert(&tx).unwrap().undone, 1);
            assert!(b.log()[0].reverted && b.is_empty());
            b.undo();
            assert!(!b.log()[0].reverted && b.len() == 1);
            b.redo();
            assert!(b.log()[0].reverted && b.is_empty());
            b.undo();
        }
        b.undo();
        assert!(b.log()[0].reverted && b.is_empty());
    }

    #[test]
    fn taking_back_keeps_a_node_that_a_person_connected() {
        let mut b = board();
        let mut d = b.edit(agent(), "Add");
        let theirs = d.put(sticky("theirs", 0.0));
        let tx = d.commit().unwrap().unwrap();
        let mine = add(&mut b, Actor::Human, sticky("mine", 300.0));
        let mut d = b.edit(Actor::Human, "Connect");
        d.put_edge(Edge::new(End::on(mine), End::on(theirs.clone())));
        d.commit().unwrap();
        assert_eq!(b.revert(&tx).unwrap(), Reverted { undone: 0, kept: vec![theirs.clone()] });
        assert!(b.node(&theirs).is_some());
    }

    #[test]
    fn revisions_only_go_up() {
        let mut b = board();
        let id = add(&mut b, Actor::Human, sticky("a", 0.0));
        let mut last = b.node(&id).unwrap().rev;
        let mut d = b.edit(Actor::Human, "Move");
        d.update(&id, |n| n.x = 5.0);
        d.commit().unwrap();
        for _ in 0..3 {
            assert!(b.node(&id).unwrap().rev > last);
            last = b.node(&id).unwrap().rev;
            b.undo();
            assert!(b.node(&id).unwrap().rev > last);
            last = b.node(&id).unwrap().rev;
            b.redo();
        }
    }

    #[test]
    fn view_queries_follow_every_change() {
        let mut b = board();
        let ids: Vec<Id> = (0..50).map(|i| add(&mut b, Actor::Human, sticky("s", f64::from(i) * 200.0))).collect();
        let view = Rect::new(-10.0, -10.0, 390.0, 100.0);
        let seen = |b: &Board| b.in_view(view, &mut Vec::new()).into_iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        assert_eq!(seen(&b), ids[..2]);
        let mut d = b.edit(Actor::Human, "x");
        d.remove(&ids[0]);
        d.update(&ids[40], |n| n.x = 0.0);
        d.commit().unwrap();
        assert_eq!(seen(&b), [ids[1].clone(), ids[40].clone()]);
        b.undo();
        assert_eq!(seen(&b), ids[..2]);
    }

    #[test]
    fn nothing_changed_is_not_a_step() {
        let mut b = board();
        let id = add(&mut b, Actor::Human, sticky("a", 0.0));
        let mut d = b.edit(Actor::Human, "Move");
        d.update(&id, |n| n.x = 0.0);
        assert_eq!(d.commit().unwrap(), None);
    }

    #[test]
    fn taking_back_what_an_agent_wrote_about_the_canvas_keeps_what_a_person_wrote_since() {
        let mut board = Board::new(Info::new("Plan"));
        let mut draft = board.edit(Actor::Agent("Atlas".into()), "Describe");
        draft.info(|i| (i.title, i.description, i.tags) = ("Release".into(), "By Atlas".into(), vec!["ai".into()]));
        let tx = draft.commit().unwrap().unwrap();
        let mut draft = board.edit(Actor::Human, "Tags");
        draft.info(|i| (i.tags, i.project) = (vec!["mine".into()], Some(Id::parse("p_1").unwrap())));
        draft.commit().unwrap();
        let done = board.revert(&tx).unwrap();
        let info = board.info();
        assert_eq!((info.title.as_str(), info.description.as_str()), ("Plan", ""));
        assert_eq!((info.tags.clone(), info.project.is_some()), (vec!["mine".to_string()], true));
        assert_eq!((done.undone, done.kept), (1, vec![info.id.clone()]));
    }

    #[test]
    fn new_objects_stack_in_the_order_they_come() {
        let mut board = Board::new(Info::new("Stack"));
        let mut draft = board.edit(Actor::Human, "Add");
        let card = |x: f64| Node::new(Kind::Sticky { text: String::new() }, x, 0.0);
        let (a, b) = (draft.put(card(0.0)), draft.put(card(1.0)));
        draft.update(&a, |n| n.z = 10.0);
        let c = draft.put(card(2.0));
        draft.commit().unwrap();
        let z = |id: &Id| board.node(id).unwrap().z;
        assert!(z(&b) < z(&a) && z(&a) < z(&c), "{} {} {}", z(&a), z(&b), z(&c));
    }

    #[test]
    fn removing_a_group_takes_everything_in_and_below_it_along() {
        let mut board = Board::new(Info::new("Test"));
        let mut draft = board.edit(Actor::Human, "Add");
        let sticky = |x: f64| Node::new(Kind::Sticky { text: "a".into() }, x, 0.0);
        let group = |d: &mut Draft<'_>| d.put(Node::new(Kind::Group { title: String::new() }, 0.0, 0.0));
        let (outer, inner) = (group(&mut draft), group(&mut draft));
        draft.update(&inner, |n| n.group = Some(outer.clone()));
        let root = crate::canvas::mind::create(&mut draft, "Root", 0.0, 0.0);
        draft.update(&root, |n| n.group = Some(inner.clone()));
        let child = crate::canvas::mind::add_child(&mut draft, &root, "Child").unwrap();
        // The topic below goes with its parent, whatever group it is in.
        draft.update(&child, |n| n.group = None);
        let (near, far) = (draft.put(sticky(500.0)), draft.put(sticky(900.0)));
        draft.put_edge(Edge::new(End::on(child), End::on(near.clone())));
        let stays = draft.put_edge(Edge::new(End::on(near.clone()), End::on(far)));
        draft.commit().unwrap();
        let mut draft = board.edit(Actor::Human, "Remove");
        draft.remove(&outer);
        draft.commit().unwrap();
        assert_eq!((board.len(), board.edges().map(|e| &e.id).collect::<Vec<_>>()), (2, vec![&stays]));
    }

    #[test]
    fn the_log_of_agents_forgets_old_steps_when_they_are_large() {
        let mut board = Board::new(Info::new("Test"));
        let agent = || Actor::Agent("Atlas".into());
        let sticky = |x: usize| Node::new(Kind::Sticky { text: String::new() }, x as f64, 0.0);
        let mut draft = board.edit(agent(), "Add");
        let ids: Vec<Id> = (0..=MAX_AGENT_CHANGES / 2).map(|x| draft.put(sticky(x))).collect();
        draft.commit().unwrap();
        for step in 1..=2 {
            let mut draft = board.edit(agent(), "Move");
            for id in &ids {
                draft.update(id, |n| n.y += 1.0);
            }
            let tx = draft.commit().unwrap().unwrap();
            assert_eq!(board.log().iter().map(|l| &l.tx.id).collect::<Vec<_>>(), [&tx], "step {step}");
        }
        for _ in 0..3 {
            let mut draft = board.edit(agent(), "Small");
            draft.update(&ids[0], |n| n.y += 1.0);
            draft.commit().unwrap();
        }
        assert_eq!(board.log().len(), 4);
    }

    #[test]
    fn taking_back_a_large_map_keeps_the_way_to_what_changed_since() {
        let mut board = Board::new(Info::new("Test"));
        let mut draft = board.edit(Actor::Agent("Atlas".into()), "Map");
        let outline = "- a\n  - b\n    - c\n      - d\n".repeat(500);
        crate::canvas::mind::from_outline(&mut draft, &format!("Root\n{outline}"), 0.0, 0.0).unwrap();
        let map = draft.commit().unwrap().unwrap();
        let leaves: Vec<Id> = board.nodes().filter(|n| n.title() == "d").map(|n| n.id.clone()).collect();
        let mut draft = board.edit(Actor::Human, "Leaves");
        for id in leaves.iter().step_by(2) {
            draft.update(id, |n| n.tint = crate::projects::Tint::Red);
        }
        draft.commit().unwrap();
        let done = board.revert(&map).unwrap();
        assert_eq!((done.undone, done.kept.len(), board.len()), (1_000, 1_001, 1_001));
        assert!(board.nodes().all(|n| n.topic_parent().is_none_or(|p| board.node(p).is_some())));
        assert!(leaves.iter().step_by(2).all(|id| board.node(id).is_some()));
    }
}
