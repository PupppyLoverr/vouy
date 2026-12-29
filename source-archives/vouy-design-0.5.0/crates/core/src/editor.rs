//! One open document with its history, page and selection. Every change goes
//! through a transaction here, so every change can be undone.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::hash::{BuildHasher, RandomState};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use vds_doc::{Affine, Command, DocError, Document, History, Node, NodeId, NodeKind, Rect, Vec2};
use vds_engine::edit::{Edit, Tx};
use vds_engine::{layout, util};

use crate::ops::Aids;

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("{0}")]
    Doc(#[from] DocError),
    #[error("layer {0} does not exist")]
    NoLayer(u64),
    #[error("{0}")]
    Invalid(String),
}

impl EditError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}

pub type EditResult<T = ()> = Result<T, EditError>;

#[derive(Clone)]
struct Look {
    page: NodeId,
    selection: Vec<NodeId>,
}

/// The layers whose properties changed from one revision to another, when nothing else did.
#[derive(Default)]
struct Touched {
    from: u64,
    to: u64,
    ids: BTreeSet<NodeId>,
}

/// With more touched layers a full comparison is as fast.
const MANY_TOUCHED: usize = 4096;

pub struct Editor {
    pub doc: Document,
    /// Not part of the document.
    pub aids: Aids,
    hist: History,
    rev: u64,
    page: NodeId,
    selection: Vec<NodeId>,
    live: Option<Tx>,
    state: u64,
    next_state: u64,
    undo_states: VecDeque<u64>,
    redo_states: Vec<u64>,
    /// What was shown before each step of `undo_states`, and before and after each of `redo_states`.
    undo_looks: VecDeque<Look>,
    redo_looks: Vec<[Look; 2]>,
    /// [`Editor::top_selection`] and [`Editor::editable_selection`], until something changes.
    tops: OnceLock<Vec<NodeId>>,
    editable: OnceLock<Vec<NodeId>>,
    saved: Option<u64>,
    /// The state right after [`Editor::replace_with`].
    replaced: Option<u64>,
    /// The run and the state right after [`Editor::take_help`].
    helped: Option<(u64, u64)>,
    /// Undo steps made so far, joined ones counted once.
    made: usize,
    /// Value of `made` when the innermost [`Editor::one_step`] began.
    joining: Option<usize>,
    touched: Touched,
    origin: u64,
    pub(crate) posing: crate::ops::Posing,
}

impl Editor {
    /// An empty document with one page, counted as saved until it is edited.
    pub fn blank(name: &str) -> Self {
        let mut doc = Document::new(name);
        doc.add_page("Page 1");
        Self::open(doc)
    }

    /// Wraps a loaded document. A document without a page gets one.
    pub fn open(mut doc: Document) -> Self {
        // What is remembered for a revision of one document must not fit another one.
        static OPENED: AtomicU64 = AtomicU64::new(0);
        if doc.pages.is_empty() {
            doc.add_page("Page 1");
        }
        // Bound layers of files by other programs can hold older values than their variables.
        vds_engine::variables::settle(&mut doc, &mut Edit::new());
        let page = doc.pages[0];
        Self {
            doc,
            aids: Aids::default(),
            hist: History::default(),
            rev: (OPENED.fetch_add(1, Ordering::Relaxed) << 32) + 1,
            page,
            selection: Vec::new(),
            live: None,
            state: 0,
            next_state: 1,
            undo_states: VecDeque::new(),
            redo_states: Vec::new(),
            undo_looks: VecDeque::new(),
            redo_looks: Vec::new(),
            tops: OnceLock::new(),
            editable: OnceLock::new(),
            saved: Some(0),
            replaced: None,
            helped: None,
            made: 0,
            joining: None,
            touched: Touched::default(),
            origin: RandomState::new().hash_one(0),
            posing: Default::default(),
        }
    }

    /// A number that no other open document has, also not in another process.
    pub(crate) fn origin(&self) -> u64 {
        self.origin
    }

    /// Grows with every visible change, live previews included.
    pub fn rev(&self) -> u64 {
        self.rev ^ self.posing.mask
    }

    /// Every layer whose properties may differ since revision `rev`. `None` when more than
    /// properties of single layers changed, or when it is not known.
    pub fn touched_since(&self, rev: u64) -> Option<&BTreeSet<NodeId>> {
        if self.posing.mask != 0 {
            return None;
        }
        let t = &self.touched;
        (t.from <= rev && rev < t.to && t.to == self.rev).then_some(&t.ids)
    }

    /// Notes that only the properties of `ids` changed since revision `before`.
    fn note_touched(&mut self, before: u64, ids: BTreeSet<NodeId>) {
        // Modes of variables reach the layers inside.
        if ids.iter().any(|id| self.doc.get(*id).is_some_and(|n| !n.variables.modes.is_empty())) {
            return;
        }
        if self.touched.to != before || self.touched.ids.len() > MANY_TOUCHED {
            self.touched = Touched { from: before, ..Default::default() };
        }
        self.touched.ids.extend(ids);
        self.touched.to = self.rev;
    }

    /// Names the committed document state. Undoing back to a state restores its number.
    pub fn state(&self) -> u64 {
        self.state
    }

    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.state)
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.state);
    }

    /// Like [`Editor::mark_saved`] for a file that was written from the content of an earlier [`Editor::state`].
    pub fn mark_saved_as(&mut self, state: u64) {
        self.saved = Some(state);
    }

    /// Takes the content of `doc` in place of what is here, as one undo step, and counts it as saved.
    /// Several of these in a row are one step, so an undo gives back the last version that was made here.
    pub fn replace_with(&mut self, doc: Document) -> EditResult {
        self.commit_live();
        let doc = Box::new(Self::open(doc).doc);
        // Undone steps belong to the version before, so they have to go.
        if self.replaced == Some(self.state) && !self.can_redo() {
            Command::SetDocument { doc }.apply(&mut self.doc)?;
        } else {
            self.hist.exec(&mut self.doc, Command::SetDocument { doc })?;
            self.remember();
        }
        self.replaced = Some(self.state);
        self.saved = Some(self.state);
        self.changed();
        Ok(())
    }

    /// Takes over what agents made of the document. Changes of one `run` that follow each other are one undo step.
    pub fn take_help(&mut self, doc: Document, run: u64) -> EditResult {
        self.commit_live();
        let peer = self.doc.id_peer();
        let doc = Box::new(Self::open(doc).doc);
        if self.helped == Some((run, self.state)) && !self.can_redo() {
            Command::SetDocument { doc }.apply(&mut self.doc)?;
            self.state = self.next_state;
            self.next_state += 1;
        } else {
            self.hist.exec(&mut self.doc, Command::SetDocument { doc })?;
            self.remember();
        }
        if let Some(peer) = peer {
            self.doc.set_id_peer(peer);
        }
        self.helped = Some((run, self.state));
        self.changed();
        Ok(())
    }

    /// Goes back to an earlier version as one undo step. The file still has the content from before.
    pub fn restore(&mut self, doc: Document) -> EditResult {
        self.commit_live();
        self.hist.exec(&mut self.doc, Command::SetDocument { doc: Box::new(Self::open(doc).doc) })?;
        self.remember();
        self.changed();
        Ok(())
    }

    /// Takes over the design of a live session, which has changes by other people. Steps from before
    /// cannot be undone afterwards, because that would take their work back too. Returns whether
    /// anything changed.
    pub fn take_shared(&mut self, mut doc: Document) -> EditResult<bool> {
        self.commit_live();
        let peer = self.doc.id_peer();
        if Self::same_shared(&self.doc, &doc) {
            return Ok(false);
        }
        if let Some(peer) = doc.id_peer().or(peer) {
            doc.set_id_peer(peer);
        }
        let doc = Box::new(Self::open(doc).doc);
        let id_peer = doc.id_peer();
        Command::SetDocument { doc }.apply(&mut self.doc)?;
        if let Some(peer) = id_peer {
            self.doc.set_id_peer(peer);
        }
        self.hist = History::default();
        self.undo_states.clear();
        self.undo_looks.clear();
        self.redo_states.clear();
        self.redo_looks.clear();
        self.state = self.next_state;
        self.next_state += 1;
        self.changed();
        Ok(true)
    }

    /// Whether two designs have the same content. Where new ids come from does not count.
    pub fn same_shared(a: &Document, b: &Document) -> bool {
        let plain = |d: &Document| {
            let mut v = serde_json::to_value(d.clone_without_images()).ok()?;
            let fields = v.as_object_mut()?;
            fields.remove("next_id");
            fields.remove("images");
            Some(v)
        };
        a.images.keys().eq(b.images.keys()) && plain(a).is_some_and(|a| Some(a) == plain(b))
    }

    /// Makes the document count as unsaved, as after an import or a recovery.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    pub fn page(&self) -> NodeId {
        self.page
    }

    pub fn page_node(&self) -> &Node {
        &self.doc.nodes[&self.page]
    }

    pub fn set_page(&mut self, page: NodeId) -> EditResult {
        if !self.doc.pages.contains(&page) {
            return Err(EditError::NoLayer(page.0));
        }
        if page != self.page {
            self.commit_live();
            self.page = page;
            self.clear_selection();
            self.rev += 1;
        }
        Ok(())
    }

    pub fn selection(&self) -> &[NodeId] {
        &self.selection
    }

    pub fn is_selected(&self, id: NodeId) -> bool {
        self.selection.contains(&id)
    }

    /// Keeps only layers that exist on the current page, once each.
    pub fn select(&mut self, ids: impl IntoIterator<Item = NodeId>) {
        let mut next: Vec<NodeId> = Vec::new();
        let mut seen = HashSet::new();
        for id in ids {
            if id != self.page && self.doc.page_of(id) == Some(self.page) && seen.insert(id) {
                next.push(id);
            }
        }
        self.selection = next;
        self.forget_tops();
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.forget_tops();
    }

    fn forget_tops(&mut self) {
        (self.tops, self.editable) = Default::default();
    }

    fn look(&self) -> Look {
        Look { page: self.page, selection: self.selection.clone() }
    }

    fn show(&mut self, look: Look) {
        self.page = look.page;
        self.selection = look.selection;
        self.changed();
    }

    pub fn toggle_selected(&mut self, id: NodeId) {
        let mut ids = self.selection.clone();
        match ids.iter().position(|s| *s == id) {
            Some(at) => {
                ids.remove(at);
            }
            None => ids.push(id),
        }
        self.select(ids);
    }

    /// Selected layers that have no selected ancestor, in document order, back to front.
    pub fn top_selection(&self) -> Vec<NodeId> {
        self.tops.get_or_init(|| top_layers(&self.doc, self.page, &self.selection)).clone()
    }

    /// The top selection without locked layers, which canvas edits must leave alone.
    pub fn editable_selection(&self) -> Vec<NodeId> {
        self.editable.get_or_init(|| self.top_selection().into_iter().filter(|id| !self.is_locked(*id)).collect()).clone()
    }

    /// Whether the layer or anything that holds it is locked.
    pub fn is_locked(&self, id: NodeId) -> bool {
        self.ancestry(id).any(|n| n.locked)
    }

    pub fn is_shown(&self, id: NodeId) -> bool {
        self.ancestry(id).all(|n| n.visible)
    }

    fn ancestry(&self, id: NodeId) -> impl Iterator<Item = &Node> {
        std::iter::successors(self.doc.get(id), |n| n.parent.and_then(|p| self.doc.get(p)))
    }

    /// The box of a layer in page coordinates.
    pub fn bounds(&self, id: NodeId) -> Option<Rect> {
        node_bounds(&self.doc, id)
    }

    pub fn bounds_of(&self, ids: &[NodeId]) -> Option<Rect> {
        ids.iter().filter_map(|id| self.bounds(*id)).reduce(|a, b| a.union(&b))
    }

    pub fn selection_bounds(&self) -> Option<Rect> {
        self.bounds_of(&self.selection)
    }

    /// The box around everything shown on the current page.
    pub fn page_bounds(&self) -> Option<Rect> {
        let ids: Vec<NodeId> = self.page_node().children.iter().copied().filter(|id| self.doc.get(*id).is_some_and(|n| n.visible)).collect();
        self.bounds_of(&ids)
    }

    pub fn node(&self, id: NodeId) -> EditResult<&Node> {
        self.doc.get(id).ok_or(EditError::NoLayer(id.0))
    }

    /// Runs `f` as one undo step. When `f` fails nothing changes. The result
    /// of `f` comes back with whether the document differs from before.
    pub fn transact<T>(&mut self, f: impl FnOnce(&mut Document, &mut Tx) -> EditResult<T>) -> EditResult<(T, bool)> {
        self.commit_live();
        let mut tx = Tx::new();
        let pins = crate::ops::pins(&self.doc);
        let posed = self.enter_pose(&mut tx.ed);
        match f(&mut self.doc, &mut tx) {
            Ok(value) => {
                crate::ops::leave_pose(&mut self.doc, &mut tx.ed, posed);
                crate::ops::keep_pins(&mut self.doc, &mut tx.ed, pins);
                let changed = self.finish(tx)?;
                Ok((value, changed))
            }
            Err(e) => {
                tx.cancel(&mut self.doc);
                self.rev += 1;
                Err(e)
            }
        }
    }

    /// One undo step that runs a ready made command.
    pub fn exec(&mut self, cmd: Command) -> EditResult<bool> {
        self.transact(|doc, tx| Ok(tx.cmd(doc, cmd)?)).map(|(_, changed)| changed)
    }

    /// Changes each layer with `f`, then lays out what surrounds it, as one undo step.
    pub fn edit_nodes(&mut self, ids: &[NodeId], mut f: impl FnMut(&mut Node)) -> EditResult<bool> {
        self.transact(|doc, tx| {
            edit_each(doc, &mut tx.ed, ids, &mut f);
            Ok(())
        })
        .map(|(_, changed)| changed)
    }

    pub fn rename_document(&mut self, name: &str) -> EditResult {
        let name = name.trim();
        if name.is_empty() {
            return Err(EditError::invalid("A document needs a name."));
        }
        if name != self.doc.name {
            self.exec(Command::SetName { name: name.into() })?;
        }
        Ok(())
    }

    /// Runs several commands as one undo step. When `f` fails, the ones before are taken back.
    /// `f` must not call [`Editor::undo`] or [`Editor::redo`].
    pub fn one_step<T>(&mut self, f: impl FnOnce(&mut Self) -> EditResult<T>) -> EditResult<T> {
        self.commit_live();
        let (made, state, page, selection) = (self.made, self.state, self.page, self.selection.clone());
        let outer = self.joining.replace(made);
        let result = f(self);
        self.commit_live();
        self.joining = outer;
        if self.made == made {
            return result;
        }
        if result.is_err() {
            self.hist.roll_back(&mut self.doc)?;
            self.undo_states.pop_back();
            self.undo_looks.pop_back();
            (self.made, self.state, self.page, self.selection) = (made, state, page, selection);
            self.changed();
        } else if outer.is_some_and(|start| made > start) {
            self.join_last();
        }
        result
    }

    /// How many steps were made so far, for [`Editor::join_since`] and [`Editor::take_back`].
    pub fn steps(&self) -> usize {
        self.made
    }

    /// Makes all steps after the first `steps` one.
    pub fn join_since(&mut self, steps: usize) {
        self.commit_live();
        while self.made > steps + 1 {
            self.join_last();
        }
    }

    /// Takes back all steps after the first `steps`, as if they had not been made.
    pub fn take_back(&mut self, steps: usize) -> EditResult {
        self.cancel_live();
        while self.made > steps {
            self.hist.roll_back(&mut self.doc)?;
            self.made -= 1;
            self.state = self.undo_states.pop_back().unwrap_or(self.state);
            if let Some(before) = self.undo_looks.pop_back() {
                self.show(before);
            }
            self.changed();
        }
        Ok(())
    }

    /// Joining at once keeps a long run from pushing its own start out of the undo list.
    fn join_last(&mut self) {
        self.hist.join_last();
        self.undo_states.pop_back();
        self.undo_looks.pop_back();
        self.made -= 1;
    }

    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// Previews an edit during a drag or while a value is scrubbed. Each call
    /// starts again from the state before the first one, so `f` always works
    /// from the original values. `f` must only change properties through
    /// `Edit`; it cannot add, remove or move layers in the tree.
    pub fn preview(&mut self, f: impl FnOnce(&mut Document, &mut Edit)) {
        let (before, mut ids) = (self.rev, BTreeSet::new());
        let mut tx = self.live.take().unwrap_or_default();
        let mut plain = tx.property_targets(&mut ids);
        tx.revert(&mut self.doc);
        let posed = self.enter_pose(&mut tx.ed);
        f(&mut self.doc, &mut tx.ed);
        crate::ops::leave_pose(&mut self.doc, &mut tx.ed, posed);
        tx.settle(&mut self.doc);
        plain &= tx.property_targets(&mut ids);
        self.live = Some(tx);
        self.rev += 1;
        if plain {
            self.note_touched(before, ids);
        }
    }

    /// Turns the preview into one undo step. Returns whether anything changed.
    pub fn commit_live(&mut self) -> bool {
        match self.live.take() {
            Some(tx) => self.finish(tx).unwrap_or(false),
            None => false,
        }
    }

    pub fn cancel_live(&mut self) {
        if let Some(tx) = self.live.take() {
            let (before, mut ids) = (self.rev, BTreeSet::new());
            let plain = tx.property_targets(&mut ids);
            tx.cancel(&mut self.doc);
            self.rev += 1;
            if plain {
                self.note_touched(before, ids);
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        self.hist.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.hist.can_redo()
    }

    /// Takes back the last step, and shows the page and the selection from before it.
    pub fn undo(&mut self) -> EditResult<bool> {
        self.commit_live();
        let (before, mut ids) = (self.rev, BTreeSet::new());
        let plain = self.hist.next_undo().is_some_and(|c| c.property_targets(&mut ids));
        let done = self.hist.undo(&mut self.doc)?;
        if done {
            self.redo_states.push(self.state);
            self.state = self.undo_states.pop_back().unwrap_or(self.state);
            let now = self.look();
            let shown = self.undo_looks.pop_back().unwrap_or_else(|| now.clone());
            let after = if now.page == shown.page { now } else { shown.clone() };
            self.redo_looks.push([shown.clone(), after]);
            let page = self.page;
            self.show(shown);
            if plain && self.page == page {
                self.note_touched(before, ids);
            }
        }
        Ok(done)
    }

    pub fn redo(&mut self) -> EditResult<bool> {
        self.commit_live();
        let (rev, mut ids) = (self.rev, BTreeSet::new());
        let plain = self.hist.next_redo().is_some_and(|c| c.property_targets(&mut ids));
        let done = self.hist.redo(&mut self.doc)?;
        if done {
            self.undo_states.push_back(self.state);
            self.state = self.redo_states.pop().unwrap_or(self.state);
            let [before, after] = self.redo_looks.pop().unwrap_or_else(|| [self.look(), self.look()]);
            self.undo_looks.push_back(before);
            let page = self.page;
            self.show(after);
            if plain && self.page == page {
                self.note_touched(rev, ids);
            }
        }
        Ok(done)
    }

    /// Drops the step that was undone last, so that it cannot be redone.
    pub(crate) fn forget_undone(&mut self) {
        self.hist.forget_undone();
        self.redo_states.pop();
        self.redo_looks.pop();
    }

    fn finish(&mut self, mut tx: Tx) -> EditResult<bool> {
        vds_engine::follow::follow(&mut self.doc, &mut tx.ed);
        let (before, mut ids) = (self.rev, BTreeSet::new());
        let mut plain = tx.property_targets(&mut ids);
        let result = tx.commit(&mut self.doc, &mut self.hist);
        if let Ok(true) = result {
            if !plain || self.hist.next_undo().is_none_or(|c| touches_links(&self.doc, c)) {
                crate::ops::prototype::mend_links(&mut self.doc, &mut self.hist);
            }
            plain = plain && self.hist.next_undo().is_some_and(|c| c.property_targets(&mut ids));
            self.remember();
            if self.joining.is_some_and(|start| self.made > start + 1) {
                self.join_last();
            }
        }
        let page = self.page;
        self.changed();
        if plain && result.is_ok() && self.page == page {
            self.note_touched(before, ids);
        }
        Ok(result?)
    }

    /// Keeps the books for a step that the history has just taken in.
    fn remember(&mut self) {
        self.undo_states.push_back(self.state);
        self.undo_looks.push_back(self.look());
        while self.undo_states.len() > self.hist.undo_len() {
            self.undo_states.pop_front();
            self.undo_looks.pop_front();
        }
        self.redo_states.clear();
        self.redo_looks.clear();
        self.state = self.next_state;
        self.next_state += 1;
        self.made += 1;
    }

    fn changed(&mut self) {
        self.rev += 1;
        if !self.doc.pages.contains(&self.page) {
            self.page = self.doc.pages[0];
        }
        let ids = std::mem::take(&mut self.selection);
        self.select(ids);
    }
}

/// Whether a step may leave a link or a flow without its target. `undo` takes the step back.
/// Changes of properties do so only when they set a link or turn a layer into another kind.
fn touches_links(doc: &Document, undo: &Command) -> bool {
    match undo {
        Command::Update { node: old } => {
            let kind = |n: &Node| std::mem::discriminant(&n.kind);
            doc.get(old.id).is_none_or(|n| kind(n) != kind(old) || n.prototype != old.prototype)
        }
        Command::Batch(all) => all.iter().any(|c| touches_links(doc, c)),
        Command::SetNodeMotion { .. } | Command::SetComments { .. } | Command::SetGuides { .. } | Command::SetName { .. } | Command::SetTimeline { .. } => {
            false
        }
        _ => true,
    }
}

/// Applies `f` to each layer through `ed` and lays out what surrounds it.
pub fn edit_each(doc: &mut Document, ed: &mut Edit, ids: &[NodeId], f: &mut impl FnMut(&mut Node)) {
    for id in ids {
        if let Some(n) = ed.node(doc, *id) {
            let before = (!n.style_refs.is_empty()).then(|| n.clone());
            f(n);
            if let Some(before) = before {
                crate::ops::unlink_changed(&before, n);
            }
        }
        refit_text(doc, ed, *id);
        layout::relayout_around(doc, ed, *id);
    }
}

/// Gives a text layer that sizes itself the size of its content.
pub fn refit_text(doc: &mut Document, ed: &mut Edit, id: NodeId) {
    let Some(n) = doc.get(id) else { return };
    let NodeKind::Text(t) = &n.kind else { return };
    let size = layout::fit_text(t, n.size);
    if size != n.size
        && let Some(n) = ed.node(doc, id)
    {
        n.size = size;
    }
}

pub fn node_bounds(doc: &Document, id: NodeId) -> Option<Rect> {
    let n = doc.get(id)?;
    let world = doc.world_transform(id);
    Some(util::aabb_of(&util::rect_corners(&n.local_bounds()).map(|p| world.apply(p))))
}

/// The layers of `ids` under `root` that have no ancestor in `ids`, back to front.
pub fn top_layers(doc: &Document, root: NodeId, ids: &[NodeId]) -> Vec<NodeId> {
    fn visit(doc: &Document, id: NodeId, ids: &HashSet<NodeId>, out: &mut Vec<NodeId>) {
        let Some(n) = doc.get(id) else { return };
        for c in &n.children {
            if ids.contains(c) {
                out.push(*c);
            } else {
                visit(doc, *c, ids, out);
            }
        }
    }
    let mut out = Vec::new();
    if !ids.is_empty() {
        visit(doc, root, &ids.iter().copied().collect(), &mut out);
    }
    out
}

/// Turns a page point into the coordinates of `parent`.
pub fn to_local(doc: &Document, parent: NodeId, p: Vec2) -> Vec2 {
    doc.world_transform(parent).invert().unwrap_or(Affine::IDENTITY).apply(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::MAX_UNDO;

    fn with_rect() -> (Editor, NodeId) {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (id, _) = e
            .transact(|doc, tx| {
                let id = doc.alloc_id();
                tx.cmd(doc, Command::Insert { parent: page, index: 0, nodes: vec![Node::rectangle(id, Rect::new(10., 20., 30., 40.))] })?;
                Ok(id)
            })
            .unwrap();
        (e, id)
    }

    #[test]
    fn undoing_to_the_saved_state_is_clean() {
        let (mut e, id) = with_rect();
        assert!(e.is_dirty());
        e.mark_saved();
        e.edit_nodes(&[id], |n| n.opacity = 0.5).unwrap();
        assert!(e.is_dirty());
        e.undo().unwrap();
        assert!(!e.is_dirty());
        e.redo().unwrap();
        assert!(e.is_dirty());
        e.undo().unwrap();
        e.edit_nodes(&[id], |n| n.opacity = 0.2).unwrap();
        assert!(e.is_dirty());
        assert!(!e.can_redo());
    }

    #[test]
    fn an_edit_that_changes_nothing_adds_no_step() {
        let (mut e, id) = with_rect();
        e.mark_saved();
        assert!(!e.edit_nodes(&[id], |_| {}).unwrap());
        assert!(!e.is_dirty());
    }

    #[test]
    fn a_failed_transaction_leaves_nothing_behind() {
        let (mut e, id) = with_rect();
        let before = e.doc.to_json().unwrap();
        let state = e.state();
        let r: EditResult<((), bool)> = e.transact(|doc, tx| {
            tx.ed.node(doc, id).unwrap().opacity = 0.1;
            tx.cmd(doc, Command::Remove { id })?;
            Err(EditError::invalid("no"))
        });
        assert!(r.is_err());
        assert_eq!(e.doc.to_json().unwrap(), before);
        assert_eq!(e.state(), state);
    }

    #[test]
    fn previews_start_over_and_commit_as_one_step() {
        let (mut e, id) = with_rect();
        let steps = |e: &Editor| e.undo_states.len();
        let before = steps(&e);
        for x in [11., 15., 25.] {
            e.preview(|doc, ed| ed.node(doc, id).unwrap().transform.tx += x);
        }
        assert_eq!(e.node(id).unwrap().transform.tx, 35.);
        assert!(e.commit_live());
        assert_eq!(steps(&e), before + 1);
        e.undo().unwrap();
        assert_eq!(e.node(id).unwrap().transform.tx, 10.);
        e.preview(|doc, ed| ed.node(doc, id).unwrap().transform.tx = 99.);
        e.cancel_live();
        assert_eq!(e.node(id).unwrap().transform.tx, 10.);
    }

    #[test]
    fn several_commands_are_one_step_or_none() {
        let (mut e, id) = with_rect();
        let (start, state, steps) = (e.doc.to_json().unwrap(), e.state(), e.undo_states.len());
        e.one_step(|e| {
            e.edit_nodes(&[id], |n| n.opacity = 0.5)?;
            e.one_step(|e| {
                e.edit_nodes(&[id], |n| n.transform.tx = 77.)?;
                e.edit_nodes(&[id], |n| n.name = "A".into())
            })?;
            e.edit_nodes(&[id], |n| n.transform.ty = 88.)
        })
        .unwrap();
        let done = e.doc.to_json().unwrap();
        assert_eq!(e.undo_states.len(), steps + 1);
        e.undo().unwrap();
        assert_eq!((e.doc.to_json().unwrap(), e.state()), (start, state));
        e.redo().unwrap();
        assert_eq!(e.doc.to_json().unwrap(), done);

        let state = e.state();
        let failed = e.one_step(|e| {
            e.edit_nodes(&[id], |n| n.opacity = 0.1)?;
            e.exec(Command::Remove { id })?;
            e.edit_nodes(&[id], |_| {})?;
            e.rename(id, "gone")
        });
        assert!(failed.is_err());
        assert_eq!((e.doc.to_json().unwrap(), e.state(), e.undo_states.len()), (done, state, steps + 1));
        assert!(!e.can_redo());
        assert!(!e.one_step(|e| e.edit_nodes(&[id], |_| {})).unwrap());
        assert_eq!(e.undo_states.len(), steps + 1);
    }

    #[test]
    fn a_long_run_is_still_one_step() {
        let (mut e, id) = with_rect();
        let start = e.doc.to_json().unwrap();
        let run = |e: &mut Editor| (0..MAX_UNDO + 50).try_for_each(|i| e.edit_nodes(&[id], |n| n.transform.tx = i as f32 + 100.).map(|_| ()));
        e.one_step(run).unwrap();
        assert_eq!(e.undo_states.len(), 2);
        e.undo().unwrap();
        assert_eq!(e.doc.to_json().unwrap(), start);
        let failed = e.one_step(|e| {
            run(e)?;
            e.rename(NodeId(999), "x")
        });
        assert!(failed.is_err());
        assert_eq!((e.doc.to_json().unwrap(), e.undo_states.len()), (start, 1));
    }

    #[test]
    fn selection_follows_the_document() {
        let (mut e, id) = with_rect();
        e.select([id, id, NodeId(999), e.page()]);
        assert_eq!(e.selection(), [id]);
        e.exec(Command::Remove { id }).unwrap();
        assert!(e.selection().is_empty());
        e.undo().unwrap();
        assert!(e.doc.get(id).is_some());
    }

    #[test]
    fn dirty_tracking_survives_the_undo_cap() {
        let (mut e, id) = with_rect();
        e.mark_saved();
        for i in 0..MAX_UNDO + 20 {
            e.edit_nodes(&[id], |n| n.transform.tx = i as f32 + 100.).unwrap();
        }
        while e.undo().unwrap() {}
        assert!(e.is_dirty());
        assert!(e.undo_states.is_empty());
    }
}
