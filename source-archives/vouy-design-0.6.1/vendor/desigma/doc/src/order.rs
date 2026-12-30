//! The order in which the layers of a frame are drawn.

use std::borrow::Cow;

use crate::{Document, Node, NodeId};

impl Document {
    /// The children of a layer from the bottom up. An auto layout frame may draw its first layer on top.
    /// A mask covers what follows it in the list, so a frame that has one keeps the usual order.
    pub fn paint_order<'a>(&self, n: &'a Node) -> Cow<'a, [NodeId]> {
        let turned = n.kind.frame_props().and_then(|f| f.auto_layout).is_some_and(|l| l.reverse_z);
        if !turned || n.children.iter().any(|c| self.get(*c).is_some_and(|c| c.is_mask)) {
            return Cow::Borrowed(&n.children[..]);
        }
        Cow::Owned(n.children.iter().rev().copied().collect())
    }

    /// The place of a layer from the bottom up, counted from 1, when its frame draws the first layer on top.
    pub fn turned_place(&self, id: NodeId) -> Option<usize> {
        let parent = self.get(self.get(id)?.parent?)?;
        match self.paint_order(parent) {
            Cow::Owned(order) => order.iter().position(|c| *c == id).map(|i| i + 1),
            Cow::Borrowed(_) => None,
        }
    }
}
