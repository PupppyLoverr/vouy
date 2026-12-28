//! How the layers of a document are kept: shared with copies of the document until one of them changes a layer,
//! and with one pointer for each part that most layers leave empty.

use std::collections::{BTreeMap, btree_map};
use std::fmt;
use std::iter::Map;
use std::ops::{Deref, DerefMut, Index, RangeBounds};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{ComponentLink, DevInfo, Node, NodeId, NodeKind, NodeMotion, NodeVariables, Path, PrototypeProps};

/// The layers by id. A copy costs a pointer for each layer.
#[derive(Clone, Default, PartialEq)]
pub struct Nodes(BTreeMap<NodeId, Arc<Node>>);

type Pair<'a> = (&'a NodeId, &'a Node);
type PairMut<'a> = (&'a NodeId, &'a mut Node);
pub type Iter<'a> = Map<btree_map::Iter<'a, NodeId, Arc<Node>>, fn((&'a NodeId, &'a Arc<Node>)) -> Pair<'a>>;
pub type IterMut<'a> = Map<btree_map::IterMut<'a, NodeId, Arc<Node>>, fn((&'a NodeId, &'a mut Arc<Node>)) -> PairMut<'a>>;
pub type IntoIter = Map<btree_map::IntoIter<NodeId, Arc<Node>>, fn((NodeId, Arc<Node>)) -> (NodeId, Node)>;

fn pair<'a>((id, n): (&'a NodeId, &'a Arc<Node>)) -> Pair<'a> {
    (id, n)
}

fn pair_mut<'a>((id, n): (&'a NodeId, &'a mut Arc<Node>)) -> PairMut<'a> {
    (id, Arc::make_mut(n))
}

fn owned((id, n): (NodeId, Arc<Node>)) -> (NodeId, Node) {
    (id, Arc::unwrap_or_clone(n))
}

impl Nodes {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains_key(&self, id: &NodeId) -> bool {
        self.0.contains_key(id)
    }

    pub fn get(&self, id: &NodeId) -> Option<&Node> {
        self.0.get(id).map(|n| &**n)
    }

    /// The layer itself, to keep it without a copy.
    pub fn shared(&self, id: &NodeId) -> Option<&Arc<Node>> {
        self.0.get(id)
    }

    /// The layer to change. It is copied first when somebody else keeps it.
    pub fn get_mut(&mut self, id: &NodeId) -> Option<&mut Node> {
        self.0.get_mut(id).map(Arc::make_mut)
    }

    pub fn insert(&mut self, id: NodeId, node: Node) -> Option<Node> {
        self.0.insert(id, Arc::new(node)).map(Arc::unwrap_or_clone)
    }

    pub fn remove(&mut self, id: &NodeId) -> Option<Node> {
        self.0.remove(id).map(Arc::unwrap_or_clone)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&NodeId, &Node) -> bool) {
        self.0.retain(|id, n| keep(id, n));
    }

    pub fn keys(&self) -> btree_map::Keys<'_, NodeId, Arc<Node>> {
        self.0.keys()
    }

    pub fn values(&self) -> impl DoubleEndedIterator<Item = &Node> + ExactSizeIterator + Clone {
        self.0.values().map(|n| &**n)
    }

    /// Copies every layer that somebody else keeps. Ask with [`Self::values`] first which ones need a change.
    pub fn values_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut Node> {
        self.0.values_mut().map(Arc::make_mut)
    }

    pub fn iter(&self) -> Iter<'_> {
        self.0.iter().map(pair)
    }

    pub fn iter_mut(&mut self) -> IterMut<'_> {
        self.0.iter_mut().map(pair_mut)
    }

    pub fn range(&self, range: impl RangeBounds<NodeId>) -> impl DoubleEndedIterator<Item = Pair<'_>> {
        self.0.range(range).map(pair)
    }

    pub fn last_key_value(&self) -> Option<Pair<'_>> {
        self.0.last_key_value().map(pair)
    }
}

impl Index<&NodeId> for Nodes {
    type Output = Node;
    fn index(&self, id: &NodeId) -> &Node {
        &self.0[id]
    }
}

impl<'a> IntoIterator for &'a Nodes {
    type Item = Pair<'a>;
    type IntoIter = Iter<'a>;
    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Nodes {
    type Item = PairMut<'a>;
    type IntoIter = IterMut<'a>;
    fn into_iter(self) -> IterMut<'a> {
        self.iter_mut()
    }
}

impl IntoIterator for Nodes {
    type Item = (NodeId, Node);
    type IntoIter = IntoIter;
    fn into_iter(self) -> IntoIter {
        self.0.into_iter().map(owned)
    }
}

impl Extend<(NodeId, Node)> for Nodes {
    fn extend<I: IntoIterator<Item = (NodeId, Node)>>(&mut self, nodes: I) {
        self.0.extend(nodes.into_iter().map(|(id, n)| (id, Arc::new(n))));
    }
}

impl FromIterator<(NodeId, Node)> for Nodes {
    fn from_iter<I: IntoIterator<Item = (NodeId, Node)>>(nodes: I) -> Self {
        Self(nodes.into_iter().map(|(id, n)| (id, Arc::new(n))).collect())
    }
}

impl fmt::Debug for Nodes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Serialize for Nodes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self)
    }
}

/// Frees the room that lists got while they were read. With one paint, a list has room for four.
fn tidy(n: &mut Node) {
    n.fills.shrink_to_fit();
    n.stroke.paints.shrink_to_fit();
    n.effects.shrink_to_fit();
    n.children.shrink_to_fit();
    for paths in [&mut n.fill_geometry, &mut n.stroke_geometry].into_iter().flatten() {
        shrink_paths(paths);
    }
    match &mut n.kind {
        NodeKind::Vector { paths, .. } => shrink_paths(paths),
        NodeKind::Text(t) => {
            t.runs.shrink_to_fit();
            t.lists.shrink_to_fit();
        }
        _ => {}
    }
}

fn shrink_paths(paths: &mut Vec<Path>) {
    paths.iter_mut().for_each(|p| p.cmds.shrink_to_fit());
    paths.shrink_to_fit();
}

impl<'de> Deserialize<'de> for Nodes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Nodes;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of layers")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Nodes, A::Error> {
                let mut nodes = Nodes::new();
                while let Some((id, mut node)) = map.next_entry::<NodeId, Node>()? {
                    tidy(&mut node);
                    nodes.insert(id, node);
                }
                Ok(nodes)
            }
        }
        d.deserialize_map(Visitor)
    }
}

/// A part that most layers leave empty. It takes one pointer until something is changed in it.
#[derive(Clone)]
pub struct Rare<T>(Option<Box<T>>);

/// A type with one empty value that every [`Rare`] can point to.
pub trait Empty: Default + PartialEq + 'static {
    fn empty() -> &'static Self;
}

macro_rules! empty {
    ($($t:ty),*) => {$(
        impl Empty for $t {
            fn empty() -> &'static Self {
                static EMPTY: OnceLock<$t> = OnceLock::new();
                EMPTY.get_or_init(Self::default)
            }
        }
    )*};
}
empty!(ComponentLink, PrototypeProps, NodeVariables, DevInfo, NodeMotion);

impl<T: Empty> Rare<T> {
    pub fn is_unused(&self) -> bool {
        self.0.as_deref().is_none_or(|v| v == T::empty())
    }

    pub fn into_inner(self) -> T {
        self.0.map(|v| *v).unwrap_or_default()
    }
}

impl<T> Default for Rare<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Empty> From<T> for Rare<T> {
    fn from(v: T) -> Self {
        Self((v != *T::empty()).then(|| Box::new(v)))
    }
}

impl<T: Empty> Deref for Rare<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0.as_deref().unwrap_or_else(|| T::empty())
    }
}

impl<T: Empty> DerefMut for Rare<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.0.get_or_insert_with(Default::default)
    }
}

impl<T: Empty> PartialEq for Rare<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: Empty + fmt::Debug> fmt::Debug for Rare<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(f)
    }
}

impl<T: Empty + Serialize> Serialize for Rare<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (**self).serialize(s)
    }
}

impl<'de, T: Empty + Deserialize<'de>> Deserialize<'de> for Rare<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        T::deserialize(d).map(Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, Rect};

    #[test]
    fn a_copy_shares_layers_until_one_changes() {
        let mut d = Document::new("t");
        for i in 1..=2 {
            d.nodes.insert(NodeId(i), Node::rectangle(NodeId(i), Rect::new(0., 0., 9., 9.)));
        }
        let mut copy = d.clone();
        let same = |a: &Document, b: &Document, i| Arc::ptr_eq(a.nodes.shared(&NodeId(i)).unwrap(), b.nodes.shared(&NodeId(i)).unwrap());
        assert!(same(&d, &copy, 1) && same(&d, &copy, 2));
        copy.nodes.get_mut(&NodeId(1)).unwrap().opacity = 0.5;
        assert!(!same(&d, &copy, 1) && same(&d, &copy, 2));
        assert_eq!(d.nodes[&NodeId(1)].opacity, 1.);
    }

    #[test]
    fn an_empty_part_takes_no_room_and_is_left_out_of_the_file() {
        assert!(size_of::<Node>() <= 776, "{}", size_of::<Node>());
        let mut n = Node::rectangle(NodeId(1), Rect::new(0., 0., 9., 9.));
        let text = serde_json::to_string(&n).unwrap();
        assert!(!text.contains("\"motion\"") && !text.contains("\"dev\""), "{text}");
        // Looked at to change it, but not changed.
        let _ = &mut n.component.props;
        assert!(n.component.is_unused());
        assert_eq!(serde_json::to_string(&n).unwrap(), text);
        n.component.description = "Card".into();
        let back: Node = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(back, n);
        assert_eq!(back.component.description, "Card");
    }
}
