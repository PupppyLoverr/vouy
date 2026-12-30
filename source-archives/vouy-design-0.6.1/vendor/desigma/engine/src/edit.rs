//! Edit sessions: mutate the document directly (for live previews while
//! dragging) while remembering the original state of every touched node, then
//! turn the net change into one undoable `Command::Batch`.

use std::collections::{BTreeMap, BTreeSet};
use vds_doc::{Command, CommentThread, DocError, Document, Guide, History, Node, NodeId, PrototypeDevice, Variable, VariableCollection, Vec2};

type Variables = (BTreeMap<String, Variable>, BTreeMap<String, VariableCollection>);

#[derive(Default)]
pub struct Edit {
    before: BTreeMap<NodeId, Node>,
    /// Touched layers as a structural command left them.
    left: BTreeMap<NodeId, Node>,
    /// Layers whose size and text mode a layout pass set: the width, the height or both.
    sized: BTreeMap<NodeId, [bool; 2]>,
    /// Layers whose place a layout pass set.
    placed: BTreeSet<NodeId>,
    variables: Option<Variables>,
    guides: Option<BTreeMap<NodeId, Vec<Guide>>>,
    comments: Option<Vec<CommentThread>>,
    device: Option<PrototypeDevice>,
}

impl Edit {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the original state of `id` (first touch wins).
    pub fn touch(&mut self, doc: &Document, id: NodeId) {
        if let std::collections::btree_map::Entry::Vacant(slot) = self.before.entry(id) {
            if let Some(n) = doc.get(id) {
                slot.insert(n.clone());
            }
        }
    }

    /// Ids of every node touched so far.
    pub fn touched(&self) -> Vec<NodeId> {
        self.before.keys().copied().collect()
    }

    /// Mutable access to a node, recording its original state.
    pub fn node<'a>(&mut self, doc: &'a mut Document, id: NodeId) -> Option<&'a mut Node> {
        self.touch(doc, id);
        doc.get_mut(id)
    }

    /// Mutable access to the variables and collections, recording their original state.
    pub fn variables<'a>(&mut self, doc: &'a mut Document) -> (&'a mut BTreeMap<String, Variable>, &'a mut BTreeMap<String, VariableCollection>) {
        self.variables.get_or_insert_with(|| (doc.variables.clone(), doc.variable_collections.clone()));
        (&mut doc.variables, &mut doc.variable_collections)
    }

    /// Mutable access to the ruler guides of a page, recording the original state of all.
    pub fn guides<'a>(&mut self, doc: &'a mut Document, page: NodeId) -> &'a mut Vec<Guide> {
        self.guides.get_or_insert_with(|| doc.guides.clone());
        doc.guides.entry(page).or_default()
    }

    /// Mutable access to the comments, recording their original state.
    pub fn comments<'a>(&mut self, doc: &'a mut Document) -> &'a mut Vec<CommentThread> {
        self.comments.get_or_insert_with(|| doc.comments.clone());
        &mut doc.comments
    }

    /// Mutable access to the screen of the prototype, recording its original state.
    pub fn device<'a>(&mut self, doc: &'a mut Document) -> &'a mut PrototypeDevice {
        self.device.get_or_insert_with(|| doc.prototype_device.clone());
        &mut doc.prototype_device
    }

    /// The nodes touched so far as they were before.
    pub fn originals(&self) -> &BTreeMap<NodeId, Node> {
        &self.before
    }

    /// Notes that a layout pass, not the user, gave `id` its size.
    pub(crate) fn derive_size(&mut self, id: NodeId) {
        self.derive_sides(id, [true, true]);
    }

    /// Like [`Edit::derive_size`], for the width or the height alone.
    pub(crate) fn derive_sides(&mut self, id: NodeId, [w, h]: [bool; 2]) {
        let sides = self.sized.entry(id).or_default();
        *sides = [sides[0] || w, sides[1] || h];
    }

    /// Notes that a layout pass, not the user, gave `id` its size and place.
    pub(crate) fn derive(&mut self, id: NodeId) {
        self.derive_size(id);
        self.placed.insert(id);
    }

    /// Whether `id` still has the size it had when the session began.
    pub(crate) fn keeps_size(&self, id: NodeId, size: Vec2) -> bool {
        self.before.get(&id).is_none_or(|n| n.size == size)
    }

    pub(crate) fn is_placed(&self, id: NodeId) -> bool {
        self.placed.contains(&id)
    }

    pub(crate) fn sized(&self, id: NodeId) -> [bool; 2] {
        self.sized.get(&id).copied().unwrap_or_default()
    }

    /// The state of `id` when the session began, if it was touched.
    pub(crate) fn before(&self, id: NodeId) -> Option<&Node> {
        self.before.get(&id)
    }

    /// Puts every touched node back to its original state.
    pub fn revert(&mut self, doc: &mut Document) {
        self.sized.clear();
        self.placed.clear();
        if let Some((variables, collections)) = &self.variables {
            doc.variables = variables.clone();
            doc.variable_collections = collections.clone();
        }
        if let Some(guides) = &self.guides {
            doc.guides = guides.clone();
        }
        if let Some(comments) = &self.comments {
            doc.comments = comments.clone();
        }
        if let Some(device) = &self.device {
            doc.prototype_device = device.clone();
        }
        for (id, n) in &self.before {
            if let Some(cur) = doc.get_mut(*id) {
                // Structure (parent/children) is owned by structural commands.
                let (parent, children) = (cur.parent, std::mem::take(&mut cur.children));
                *cur = n.clone();
                cur.parent = parent;
                cur.children = children;
            }
        }
    }

    /// Gives nodes that an inverse command brings back the state they had before the session.
    fn restore_in(&self, inverse: &mut Command) {
        match inverse {
            Command::Insert { nodes, .. } | Command::InsertPage { nodes, .. } => {
                for n in nodes {
                    if let Some(old) = self.before.get(&n.id) {
                        *n = Node { parent: n.parent, children: std::mem::take(&mut n.children), ..old.clone() };
                    }
                }
            }
            Command::Update { node } => {
                if let Some(old) = self.before.get(&node.id) {
                    **node = Node { parent: node.parent, children: std::mem::take(&mut node.children), ..old.clone() };
                }
            }
            Command::Batch(all) => all.iter_mut().for_each(|c| self.restore_in(c)),
            _ => {}
        }
    }

    /// Notes what a structural command did to layers that were touched before it.
    fn follow(&mut self, command: &Command) {
        match command {
            Command::Update { node } if self.before.contains_key(&node.id) => {
                self.left.insert(node.id, (**node).clone());
            }
            Command::Batch(all) => all.iter().for_each(|c| self.follow(c)),
            _ => {}
        }
    }

    /// Update commands for every touched node whose properties changed.
    pub(crate) fn updates(&self, doc: &Document) -> Vec<Command> {
        let mut out = Vec::new();
        if let Some((variables, collections)) = &self.variables {
            if *variables != doc.variables || *collections != doc.variable_collections {
                out.push(Command::SetVariables { variables: doc.variables.clone(), collections: doc.variable_collections.clone() });
            }
        }
        if let Some(guides) = &self.guides {
            let of = |all: &BTreeMap<NodeId, Vec<Guide>>, page: &NodeId| all.get(page).cloned().unwrap_or_default();
            for page in guides.keys().chain(doc.guides.keys()).collect::<BTreeSet<_>>() {
                let now = of(&doc.guides, page);
                if of(guides, page) != now {
                    out.push(Command::SetGuides { page: *page, guides: now });
                }
            }
        }
        if self.comments.as_ref().is_some_and(|c| *c != doc.comments) {
            out.push(Command::SetComments { comments: doc.comments.clone() });
        }
        if self.device.as_ref().is_some_and(|d| *d != doc.prototype_device) {
            out.push(Command::SetPrototypeDevice { device: doc.prototype_device.clone() });
        }
        for (id, before) in &self.before {
            let old = self.left.get(id).unwrap_or(before);
            if let Some(cur) = doc.get(*id) {
                let mut o = old.clone();
                o.parent = cur.parent;
                o.children = cur.children.clone();
                if *cur != o {
                    out.push(Command::Update { node: Box::new(cur.clone()) });
                }
            }
        }
        out
    }
}

/// A transaction: structural commands applied immediately plus an [`Edit`] for
/// property changes, committed as one undo step.
#[derive(Default)]
pub struct Tx {
    pub ed: Edit,
    /// What variables gave to bound layers during a preview.
    settled: Edit,
    cmds: Vec<Command>,
    inverses: Vec<Command>,
}

impl Tx {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the layers whose properties this transaction changed directly. `false` when it did more:
    /// structural commands, variables or their modes.
    pub fn property_targets(&self, out: &mut BTreeSet<NodeId>) -> bool {
        let own = |ed: &Edit| ed.variables.is_none() && ed.before.values().all(|n| n.variables.modes.is_empty());
        out.extend(self.ed.before.keys().chain(self.settled.before.keys()));
        self.cmds.is_empty() && own(&self.ed) && own(&self.settled)
    }

    /// Applies a structural command now and remembers it for the commit.
    pub fn cmd(&mut self, doc: &mut Document, c: Command) -> Result<(), DocError> {
        if matches!(&c, Command::Batch(items) if items.is_empty()) {
            return Ok(());
        }
        let mut inv = c.clone().apply(doc)?;
        self.ed.restore_in(&mut inv);
        self.ed.follow(&c);
        self.cmds.push(c);
        self.inverses.push(inv);
        Ok(())
    }

    /// Takes back the property changes of a preview, but not the structural commands.
    pub fn revert(&mut self, doc: &mut Document) {
        std::mem::take(&mut self.settled).revert(doc);
        self.ed.revert(doc);
    }

    /// Shows bound layers with the values of their variables, as [`Tx::commit`] will leave them.
    pub fn settle(&mut self, doc: &mut Document) {
        crate::variables::release_edited(doc, &mut self.ed);
        crate::connect::reroute_touched(doc, &mut self.ed);
        crate::variables::settle(doc, &mut self.settled);
    }

    /// Restores the document to its state before the transaction began.
    pub fn cancel(mut self, doc: &mut Document) {
        self.revert(doc);
        while let Some(inv) = self.inverses.pop() {
            let _ = inv.apply(doc);
        }
    }

    pub fn commit(mut self, doc: &mut Document, hist: &mut History) -> Result<bool, DocError> {
        std::mem::take(&mut self.settled).revert(doc);
        crate::variables::release_edited(doc, &mut self.ed);
        // connectors follow the nodes they join (and a moved connector its free ends)
        crate::connect::reroute_touched(doc, &mut self.ed);
        crate::components::claim_bound(doc, &mut self.ed);
        crate::components::claim_groups(doc, &mut self.ed);
        crate::components::claim_sizes(doc, &mut self.ed);
        let mut updates = self.ed.updates(doc);
        crate::components::record_overrides(doc, &self.ed, &mut updates);
        self.ed.revert(doc);
        while let Some(inv) = self.inverses.pop() {
            inv.apply(doc)?;
        }
        let mut all = std::mem::take(&mut self.cmds);
        all.extend(updates);
        if all.is_empty() {
            return Ok(false);
        }
        let cmd = if all.len() == 1 { all.pop().unwrap() } else { Command::Batch(all) };
        // Edits to a main component also update its instances, in the same undo step.
        // Both run the command to see what follows from it and take it back.
        let cmd = crate::components::with_sync(doc, cmd);
        let cmd = crate::variables::with_settled(doc, cmd);
        let cmd = crate::connect::with_routes(doc, cmd);
        hist.exec(doc, cmd)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::Rect;

    #[test]
    fn tx_structural_plus_props_undo_together() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let a = d.alloc_id();
        d.insert(page, Node::rectangle(a, Rect::new(0.0, 0.0, 10.0, 10.0))).unwrap();
        let mut h = History::default();
        let mut tx = Tx::new();
        let nid = d.alloc_id();
        tx.cmd(&mut d, Command::Insert { parent: page, index: 1, nodes: vec![Node::rectangle(nid, Rect::new(0.0, 0.0, 5.0, 5.0))] }).unwrap();
        tx.ed.node(&mut d, nid).unwrap().size = Vec2::new(50.0, 50.0);
        tx.ed.node(&mut d, a).unwrap().opacity = 0.1;
        assert!(tx.commit(&mut d, &mut h).unwrap());
        assert_eq!(d.get(nid).unwrap().size.x, 50.0);
        assert_eq!(d.get(a).unwrap().opacity, 0.1);
        h.undo(&mut d).unwrap();
        assert!(d.get(nid).is_none());
        assert_eq!(d.get(a).unwrap().opacity, 1.0);
        assert!(!h.can_undo());
        h.redo(&mut d).unwrap();
        assert_eq!(d.get(nid).unwrap().size.x, 50.0);
    }

    #[test]
    fn tx_cancel_restores() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let mut tx = Tx::new();
        let nid = d.alloc_id();
        tx.cmd(&mut d, Command::Insert { parent: page, index: 0, nodes: vec![Node::rectangle(nid, Rect::new(0.0, 0.0, 5.0, 5.0))] }).unwrap();
        tx.cancel(&mut d);
        assert!(d.get(nid).is_none());
        assert!(d.get(page).unwrap().children.is_empty());
    }

    #[test]
    fn a_node_changed_and_then_replaced_comes_back_as_it_was() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let a = d.alloc_id();
        d.insert(page, Node::rectangle(a, Rect::new(0.0, 0.0, 10.0, 10.0))).unwrap();
        let mut h = History::default();
        for commit in [false, true] {
            let mut tx = Tx::new();
            tx.ed.node(&mut d, a).unwrap().opacity = 0.1;
            let mut n = d.get(a).unwrap().clone();
            n.name = "New".into();
            tx.cmd(&mut d, Command::Update { node: Box::new(n) }).unwrap();
            if commit {
                assert!(tx.commit(&mut d, &mut h).unwrap());
                assert_eq!((d.get(a).unwrap().opacity, d.get(a).unwrap().name.as_str()), (0.1, "New"));
                h.undo(&mut d).unwrap();
            } else {
                tx.cancel(&mut d);
            }
            assert_eq!((d.get(a).unwrap().opacity, d.get(a).unwrap().name.as_str()), (1.0, "Rectangle"));
        }
    }

    #[test]
    fn a_node_changed_and_then_removed_comes_back_as_it_was() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let a = d.alloc_id();
        d.insert(page, Node::rectangle(a, Rect::new(0.0, 0.0, 10.0, 10.0))).unwrap();
        let mut h = History::default();
        for commit in [false, true] {
            let mut tx = Tx::new();
            tx.ed.node(&mut d, a).unwrap().opacity = 0.1;
            tx.cmd(&mut d, Command::Remove { id: a }).unwrap();
            if commit {
                assert!(tx.commit(&mut d, &mut h).unwrap());
                assert!(d.get(a).is_none());
                h.undo(&mut d).unwrap();
            } else {
                tx.cancel(&mut d);
            }
            assert_eq!(d.get(a).unwrap().opacity, 1.0);
        }
    }

    #[test]
    fn commit_is_single_undo_step() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let a = d.alloc_id();
        d.insert(page, Node::rectangle(a, Rect::new(0.0, 0.0, 10.0, 10.0))).unwrap();
        let b = d.alloc_id();
        d.insert(page, Node::rectangle(b, Rect::new(0.0, 0.0, 10.0, 10.0))).unwrap();
        let mut h = History::default();
        let mut e = Tx::new();
        e.ed.node(&mut d, a).unwrap().opacity = 0.5;
        e.ed.node(&mut d, b).unwrap().opacity = 0.25;
        assert!(e.commit(&mut d, &mut h).unwrap());
        assert_eq!(d.get(a).unwrap().opacity, 0.5);
        h.undo(&mut d).unwrap();
        assert_eq!(d.get(a).unwrap().opacity, 1.0);
        assert_eq!(d.get(b).unwrap().opacity, 1.0);
        assert!(!h.can_undo());
    }

    #[test]
    fn noop_edit_records_nothing() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let a = d.alloc_id();
        d.insert(page, Node::rectangle(a, Rect::new(0.0, 0.0, 10.0, 10.0))).unwrap();
        let mut h = History::default();
        let mut e = Tx::new();
        e.ed.node(&mut d, a);
        assert!(!e.commit(&mut d, &mut h).unwrap());
        assert!(!h.can_undo());
    }
}
