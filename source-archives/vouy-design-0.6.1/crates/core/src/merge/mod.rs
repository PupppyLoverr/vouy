//! Compares two versions of a design and merges two that come from the same one. Layers are found by
//! their ids, which never change.

pub mod cli;
mod diff;
mod ids;
mod order;
#[cfg(test)]
mod tests;
mod values;
mod words;

use std::collections::{BTreeMap, BTreeSet};

use vds_doc::{Document, Node, NodeId, NodeKind, Sizing, TextAutoResize};
use vds_engine::{edit::Edit, layout};

use crate::editor::refit_text;
use crate::file;
use order::order;
use values::Values;

pub(crate) use diff::UNRELATED;
pub use diff::{Change, Diff, Property, What, compare, outline};
pub use words::title;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Ours,
    Theirs,
}

/// Two changes of the same thing that do not go together.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    /// Stays the same when the same files are merged again.
    pub key: String,
    /// The layer in the merged design, when it is about one that is there.
    pub layer: Option<NodeId>,
    pub title: String,
    pub property: String,
    pub ours: String,
    pub theirs: String,
    /// What the merged design has.
    pub side: Side,
}

impl Conflict {
    pub fn sentence(&self) -> String {
        format!("{}, {}: {} in ours, {} in theirs.", self.title, self.property, self.ours, self.theirs)
    }
}

/// What a value belongs to.
#[derive(Clone, Debug, Default)]
struct Owner {
    key: String,
    layer: Option<NodeId>,
    title: String,
}

#[derive(Clone, Debug)]
pub struct Merged {
    pub doc: Document,
    pub conflicts: Vec<Conflict>,
}

/// Whether two documents look like versions of one file. Ids count up from one, so files that have
/// nothing to do with each other share them too, but not for the same layers.
pub fn related(a: &Document, b: &Document) -> bool {
    let layers = |d: &Document| d.nodes.values().filter(|n| !matches!(n.kind, NodeKind::Page { .. })).count();
    let least = layers(a).min(layers(b));
    let same = |n: &&Node| {
        !matches!(n.kind, NodeKind::Page { .. })
            && b.get(n.id).is_some_and(|o| o.kind.default_name() == n.kind.default_name() && (o.name == n.name || o.size == n.size && o.parent == n.parent))
    };
    least == 0 || a.nodes.values().filter(same).count() * 4 >= least
}

/// Whether `later` can have started from `earlier`. New ids only count up, so a version that already
/// has newer ones is not where it came from.
pub fn can_follow(earlier: &Document, later: &Document) -> bool {
    ids::last_id(earlier) <= ids::last_id(later)
}

/// How many layers are not the same in both.
pub fn distance(a: &Document, b: &Document) -> usize {
    let differ = a.nodes.iter().filter(|(id, n)| b.get(**id) != Some(*n)).count();
    differ + b.nodes.keys().filter(|id| !a.nodes.contains_key(id)).count()
}

/// Merges two versions when no common earlier one is known. What only one has is kept, and every
/// property that differs is a conflict.
pub fn merge_two(ours: &Document, theirs: &Document, picks: &BTreeSet<String>) -> Merged {
    let mut base = ours.clone();
    let shared = |id: &NodeId| theirs.get(*id).zip(ours.get(*id)).is_some_and(|(t, o)| t.name == o.name || t.kind.default_name() == o.kind.default_name());
    base.nodes.retain(|id, _| shared(id));
    base.styles.retain(|k, _| theirs.styles.contains_key(k));
    base.variables.retain(|k, _| theirs.variables.contains_key(k));
    base.variable_collections.retain(|k, _| theirs.variable_collections.contains_key(k));
    base.comments.retain(|c| theirs.comments.iter().any(|t| t.id == c.id));
    join(&base, ours, theirs, picks, true)
}

/// Puts the changes from `base` to `ours` and from `base` to `theirs` together. `picks` has the keys of
/// the conflicts where theirs is taken; in all others ours stays.
pub fn merge(base: &Document, ours: &Document, theirs: &Document, picks: &BTreeSet<String>) -> Merged {
    join(base, ours, theirs, picks, false)
}

fn join(base: &Document, ours: &Document, theirs: &Document, picks: &BTreeSet<String>, blind: bool) -> Merged {
    let mut theirs = theirs.clone();
    ids::part(base, ours, &mut theirs);
    let mut m =
        Merger { b: base, o: ours, t: &theirs, v: Values { blind, ..Values::new(picks) }, out: ours.clone(), dead: BTreeSet::new(), again: BTreeSet::new() };
    m.layers();
    m.rest();
    m.settle();
    let Merger { mut out, v: Values { mut conflicts, .. }, .. } = m;
    let sound = file::repair(&mut out).and_then(|()| file::validate(&out));
    if let Err(why) = sound {
        let key = "file/everything".to_string();
        let side = if picks.contains(&key) { Side::Theirs } else { Side::Ours };
        let conflict = Conflict {
            key,
            layer: None,
            title: "The file".into(),
            property: format!("together {why}, so one side is kept"),
            ours: "as it is".into(),
            theirs: "as it is".into(),
            side,
        };
        return Merged { doc: if side == Side::Ours { ours.clone() } else { theirs }, conflicts: vec![conflict] };
    }
    for c in &mut conflicts {
        c.layer = c.layer.filter(|id| out.nodes.contains_key(id));
    }
    Merged { doc: out, conflicts }
}

struct Merger<'a> {
    b: &'a Document,
    o: &'a Document,
    t: &'a Document,
    v: Values<'a>,
    out: Document,
    dead: BTreeSet<NodeId>,
    /// Layers that got changes from both sides, to lay out again.
    again: BTreeSet<NodeId>,
}

fn owner(n: &Node) -> Owner {
    Owner { key: format!("layer {}", n.id.0), layer: Some(n.id), title: title(n) }
}

fn is_page(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Page { .. })
}

fn in_auto_layout(doc: &Document, n: &Node) -> bool {
    let parent = n.parent.and_then(|p| doc.get(p)).and_then(|p| p.kind.frame_props());
    !n.layout_child.absolute && parent.is_some_and(|f| f.auto_layout.is_some())
}

/// Properties that follow from other layers.
fn worked_out(doc: &Document, n: &Node) -> Vec<&'static str> {
    let mut out = vec!["source_id", "fill_geometry", "stroke_geometry"];
    let fits = matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp(_));
    let hugs = n.kind.frame_props().and_then(|f| f.auto_layout).is_some_and(|l| [l.primary_sizing, l.counter_sizing].contains(&Sizing::Hug));
    let fills = in_auto_layout(doc, n) && [n.layout_child.horizontal, n.layout_child.vertical].contains(&Sizing::Fill);
    if in_auto_layout(doc, n) || fits {
        out.push("transform");
    }
    if fits || hugs || fills || matches!(&n.kind, NodeKind::Text(t) if t.auto_resize != TextAutoResize::None) {
        out.push("size");
    }
    out
}

impl Merger<'_> {
    fn layers(&mut self) {
        self.remove(Side::Ours);
        self.remove(Side::Theirs);
        self.remove_added();
        let every: BTreeSet<NodeId> = self.o.nodes.keys().chain(self.t.nodes.keys()).copied().filter(|id| !self.dead.contains(id)).collect();
        for id in &self.dead {
            self.out.nodes.remove(id);
        }
        let mut parents: BTreeMap<NodeId, NodeId> = BTreeMap::new();
        for id in &every {
            let (b, o, t) = (self.b.get(*id), self.o.get(*id), self.t.get(*id));
            let parent = match (o, t) {
                (Some(o), Some(t)) => {
                    let made = self.layer(b, o, t);
                    if let Some(n) = made {
                        self.out.nodes.insert(*id, n);
                    }
                    self.parent(b, o, t)
                }
                (Some(n), None) => n.parent,
                (None, Some(n)) => {
                    self.out.nodes.insert(*id, n.clone());
                    n.parent
                }
                (None, None) => None,
            };
            if let Some(n) = self.out.get(*id).filter(|n| !is_page(n)) {
                parents.insert(*id, self.living(n.id, parent));
            }
        }
        self.unloop(&mut parents);
        self.sort(&every, &parents);
    }

    /// Finds what `side` removed. When the other side changed it in the meantime, that is a conflict.
    fn remove(&mut self, side: Side) {
        let (own, other) = if side == Side::Ours { (self.o, self.t) } else { (self.t, self.o) };
        let gone = |id: &NodeId| !own.nodes.contains_key(id) && other.nodes.contains_key(id);
        for (id, n) in &self.b.nodes {
            if !gone(id) || n.parent.is_some_and(|p| gone(&p)) {
                continue;
            }
            let mut members = Vec::new();
            let mut stack = vec![*id];
            while let Some(id) = stack.pop() {
                members.push(id);
                stack.extend(self.b.nodes[&id].children.iter().filter(|c| gone(c)));
            }
            let changed = members.iter().any(|m| self.touched(other, *m));
            if changed {
                self.v.owner = owner(&other.nodes[id]);
                let (ours, theirs) = if side == Side::Ours { ("removed", "changed") } else { ("changed", "removed") };
                if self.v.clash("removed", ours.into(), theirs.into()) != side {
                    continue;
                }
            }
            self.dead.extend(members);
        }
    }

    /// Whether `side` changed a layer or put something into it.
    fn touched(&self, side: &Document, id: NodeId) -> bool {
        let (Some(was), Some(now)) = (self.b.get(id), side.get(id)) else { return true };
        let inside = now.children.iter().any(|c| self.b.get(*c).is_none_or(|b| b.parent != Some(id)));
        if inside || was == now {
            return inside;
        }
        let bare = |n: &Node| {
            let mut n = Node { children: Vec::new(), ..n.clone() };
            for what in worked_out(side, now) {
                match what {
                    "transform" => n.transform = Default::default(),
                    "size" => n.size = Default::default(),
                    _ => {}
                }
            }
            n
        };
        bare(was) != bare(now)
    }

    /// What was added to a layer that is gone goes with it.
    fn remove_added(&mut self) {
        for (side, other) in [(self.o, self.t), (self.t, self.o)] {
            for (id, n) in side.nodes.iter().filter(|(id, _)| !self.b.nodes.contains_key(id) && !other.nodes.contains_key(id)) {
                let mut at = n.parent;
                let mut steps = 0;
                while let Some(p) = at.filter(|p| !self.b.nodes.contains_key(p) && steps < file::MAX_DEPTH) {
                    at = side.get(p).and_then(|p| p.parent);
                    steps += 1;
                }
                if at.is_some_and(|p| self.dead.contains(&p)) {
                    self.dead.insert(*id);
                }
            }
        }
    }

    /// The merged properties of a layer, or nothing when they are those of ours.
    fn layer(&mut self, b: Option<&Node>, o: &Node, t: &Node) -> Option<Node> {
        let b = b.filter(|_| !self.v.blind);
        if o == t || b == Some(t) {
            return None;
        }
        if b == Some(o) {
            return Some(t.clone());
        }
        let bare = |n: &Node| Node { parent: None, children: Vec::new(), ..n.clone() };
        let (base, ours, theirs) = (b.map(bare), bare(o), bare(t));
        self.v.owner = owner(o);
        self.v.quiet = worked_out(self.o, o).into_iter().filter(|w| worked_out(self.t, t).contains(w)).collect();
        self.v.hushed = false;
        let mut n = self.v.part(base.as_ref(), &ours, &theirs, "");
        self.v.quiet.clear();
        if self.v.hushed || (n != ours && n != theirs) {
            self.again.insert(o.id);
        }
        n.id = o.id;
        Some(n)
    }

    fn parent(&mut self, b: Option<&Node>, o: &Node, t: &Node) -> Option<NodeId> {
        let base = b.filter(|_| !self.v.blind).and_then(|b| b.parent);
        if o.parent == t.parent || t.parent == base {
            return o.parent;
        }
        if o.parent == base {
            return t.parent;
        }
        self.v.owner = owner(o);
        let name = |d: &Document, p: Option<NodeId>| p.and_then(|p| d.get(p)).map_or_else(|| "nowhere".into(), |p| format!("in {}", words::lower(&title(p))));
        match self.v.clash("parent", name(self.o, o.parent), name(self.t, t.parent)) {
            Side::Ours => o.parent,
            Side::Theirs => t.parent,
        }
    }

    /// `wanted`, or the closest layer around it that is still there.
    fn living(&self, id: NodeId, wanted: Option<NodeId>) -> NodeId {
        let lives = |p: &NodeId| !self.dead.contains(p) && (self.o.nodes.contains_key(p) || self.t.nodes.contains_key(p));
        if let Some(p) = wanted.filter(lives) {
            return p;
        }
        for doc in [self.o, self.t, self.b] {
            let mut at = doc.get(id).and_then(|n| n.parent);
            for _ in 0..file::MAX_DEPTH {
                match at {
                    Some(p) if lives(&p) => return p,
                    Some(p) => at = doc.get(p).and_then(|p| p.parent),
                    None => break,
                }
            }
        }
        self.first_page()
    }

    fn first_page(&self) -> NodeId {
        let pages = self.o.pages.iter().chain(&self.t.pages);
        pages.copied().find(|p| !self.dead.contains(p)).unwrap_or(NodeId(0))
    }

    /// One side can put A into B and the other B into A. Then the later one goes back to where ours has it.
    fn unloop(&mut self, parents: &mut BTreeMap<NodeId, NodeId>) {
        let mut fine: BTreeSet<NodeId> = BTreeSet::new();
        let mut back: BTreeSet<NodeId> = BTreeSet::new();
        for start in parents.keys().copied().collect::<Vec<_>>() {
            'again: loop {
                let mut path: Vec<NodeId> = Vec::new();
                let mut seen: BTreeSet<NodeId> = BTreeSet::new();
                let mut at = Some(start);
                while let Some(id) = at.filter(|id| !fine.contains(id)) {
                    if !seen.insert(id) {
                        let from = path.iter().position(|p| *p == id).unwrap_or(0);
                        let ours = |id: &NodeId| self.o.get(*id).and_then(|n| n.parent).filter(|p| !self.dead.contains(p));
                        let moved = path[from..].iter().copied().find(|id| !back.contains(id) && ours(id).is_some_and(|p| parents.get(id) != Some(&p)));
                        let (moved, to) = match moved {
                            Some(id) => (id, ours(&id).unwrap_or_else(|| self.first_page())),
                            None => (id, self.first_page()),
                        };
                        back.insert(moved);
                        parents.insert(moved, to);
                        if let Some(n) = self.out.get(moved) {
                            self.v.owner = owner(n);
                            self.v.clash("loop", "outside".into(), "inside a layer that ours put into this one".into());
                        }
                        continue 'again;
                    }
                    path.push(id);
                    at = parents.get(&id).copied();
                }
                fine.extend(path);
                break;
            }
        }
    }

    fn sort(&mut self, every: &BTreeSet<NodeId>, parents: &BTreeMap<NodeId, NodeId>) {
        let mut inside: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        for (id, p) in parents {
            inside.entry(*p).or_default().insert(*id);
        }
        let none = BTreeSet::new();
        for id in every {
            let list = |d: &'_ Document| d.get(*id).map(|n| n.children.clone()).unwrap_or_default();
            let (b, o, t) = (list(self.b), list(self.o), list(self.t));
            let keep = inside.get(id).unwrap_or(&none);
            let children =
                if o == t && o.len() == keep.len() && o.iter().all(|c| keep.contains(c)) { o.clone() } else { self.ordered(*id, (&b, &o, &t), keep) };
            let parent = parents.get(id).copied();
            let Some(n) = self.out.get(*id) else { continue };
            if n.children != children || n.parent != parent {
                if children != o && children != t {
                    self.again.insert(*id);
                }
                if let Some(n) = self.out.nodes.get_mut(id) {
                    n.children = children;
                    n.parent = parent;
                }
            }
        }
        let library = self.v.part(Some(&self.b.library_page), &self.o.library_page, &self.t.library_page, "library_page");
        self.out.library_page = library.filter(|id| every.contains(id));
        let keep: BTreeSet<NodeId> = every.iter().copied().filter(|id| Some(*id) != self.out.library_page && self.out.get(*id).is_some_and(is_page)).collect();
        self.v.owner = Owner { key: "pages".into(), layer: None, title: "Pages".into() };
        self.out.pages = self.orders((&self.b.pages, &self.o.pages, &self.t.pages), &keep);
    }

    fn ordered(&mut self, id: NodeId, lists: (&[NodeId], &[NodeId], &[NodeId]), keep: &BTreeSet<NodeId>) -> Vec<NodeId> {
        if let Some(n) = self.out.get(id) {
            self.v.owner = owner(n);
        }
        self.orders(lists, keep)
    }

    fn orders(&mut self, (b, o, t): (&[NodeId], &[NodeId], &[NodeId]), keep: &BTreeSet<NodeId>) -> Vec<NodeId> {
        // Without an earlier version the order of ours is as good as any.
        let b = if self.v.blind { t } else { b };
        let (list, clash) = order(b, o, t, keep, Side::Ours);
        if clash && self.v.clash("order", "sorted one way".into(), "sorted another way".into()) == Side::Theirs {
            return order(b, o, t, keep, Side::Theirs).0;
        }
        list
    }

    /// Everything that is not a layer.
    fn rest(&mut self) {
        let (b, o, t) = (self.b, self.o, self.t);
        let v = &mut self.v;
        let of = |key: &str, title: String| Owner { key: key.into(), layer: None, title };
        v.owner = of("file", "The file".into());
        let out = &mut self.out;
        out.name = v.part(Some(&b.name), &o.name, &t.name, "name");
        out.kind = v.part(Some(&b.kind), &o.kind, &t.kind, "kind");
        out.prototype_device = v.part(Some(&b.prototype_device), &o.prototype_device, &t.prototype_device, "prototype_device");
        out.board_session = v.part(Some(&b.board_session), &o.board_session, &t.board_session, "board_session");
        out.site = v.part(Some(&b.site), &o.site, &t.site, "site");
        out.library = v.part(Some(&b.library), &o.library, &t.library, "library");
        let style = |d: &Document, key: &String| d.style_meta.get(key).map_or_else(|| key.clone(), |m| m.name.clone());
        let named = |key: &String| if o.style_meta.contains_key(key) { style(o, key) } else { style(t, key) };
        out.styles = v.map([&b.styles, &o.styles, &t.styles], |k, _| of(&format!("style {k}"), format!("Style \"{}\"", named(k))));
        out.style_meta = v.map([&b.style_meta, &o.style_meta, &t.style_meta], |k, m| of(&format!("style name {k}"), format!("Style \"{}\"", m.name)));
        out.style_meta.retain(|k, _| out.styles.contains_key(k) || o.style_meta.contains_key(k) && !o.styles.contains_key(k));
        out.variables = v.map([&b.variables, &o.variables, &t.variables], |k, x| of(&format!("variable {k}"), format!("Variable \"{}\"", x.name)));
        out.variable_collections = v.map([&b.variable_collections, &o.variable_collections, &t.variable_collections], |k, x| {
            of(&format!("collection {k}"), format!("Collection \"{}\"", x.name))
        });
        let page = |id: &NodeId| o.get(*id).or(t.get(*id)).map_or_else(|| "a page".into(), |p| words::lower(&title(p)));
        out.timelines = v.map([&b.timelines, &o.timelines, &t.timelines], |k, _| of(&format!("timeline {}", k.0), format!("Timeline of {}", page(k))));
        for id in o.guides.keys().chain(t.guides.keys()).copied().collect::<BTreeSet<_>>() {
            let list = |d: &Document| d.guides.get(&id).cloned().unwrap_or_default();
            v.owner = of(&format!("guides {}", id.0), format!("Guides of {}", page(&id)));
            let all = v.part(Some(&list(b)), &list(o), &list(t), "guides");
            if all.is_empty() {
                out.guides.remove(&id)
            } else {
                out.guides.insert(id, all)
            };
        }
        out.flows = v.keyed((&b.flows, &o.flows, &t.flows), |f| f.start, |f| of(&format!("flow {}", f.start.0), format!("Flow \"{}\"", f.name)));
        out.comments = v.keyed(
            (&b.comments, &o.comments, &t.comments),
            |c| c.id.clone(),
            |c| {
                let text: String = c.messages.first().map(|m| m.text.chars().take(40).collect()).unwrap_or_default();
                of(&format!("comment {}", c.id), format!("Comment \"{text}\""))
            },
        );
        self.pictures();
        let last = vds_doc::NodeId([o, t].iter().map(|d| ids::last_id(d)).max().unwrap_or(0));
        self.out.reserve_ids(last);
    }

    /// Has every picture that the merged design shows, wherever it comes from, and no others.
    fn pictures(&mut self) {
        let (b, o, t) = (self.b, self.o, self.t);
        let mut all = o.images.clone();
        for (k, bytes) in b.images.iter().chain(&t.images) {
            all.entry(k.clone()).or_insert_with(|| bytes.clone());
        }
        self.out.images = all;
        let used = file::pictures_in_use(&self.out);
        self.out.images.retain(|k, _| used.contains(k));
    }

    fn settle(&mut self) {
        let mut ed = Edit::new();
        for id in std::mem::take(&mut self.again) {
            if self.out.get(id).is_none_or(is_page) {
                continue;
            }
            refit_text(&mut self.out, &mut ed, id);
            layout::relayout_around(&mut self.out, &mut ed, id);
        }
    }
}
