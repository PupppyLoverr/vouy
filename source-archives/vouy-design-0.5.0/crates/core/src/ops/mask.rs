//! Masks: a layer whose shape decides what is seen of the layers above it.

use std::collections::HashSet;

use vds_doc::{Document, NodeId, NodeKind};

use super::layers::wrap;
use super::*;
use crate::editor::{EditError, EditResult, Editor};

impl Editor {
    /// Makes the lowest of the layers a mask for the others and puts them into
    /// a group. A single layer becomes a mask for what is above it in the same frame.
    pub fn use_as_mask(&mut self, ids: &[NodeId]) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let tops = top_level(doc, ids)?;
            check_movable(doc, &tops)?;
            let Some(first) = tops.first().copied() else {
                return Err(EditError::invalid("Select the layer to use as a mask."));
            };
            if !can_mask(doc, first) {
                return Err(EditError::invalid("This layer has no shape to use as a mask."));
            }
            let made = match tops.len() {
                1 => first,
                _ => {
                    let name = unique_name(doc, "Mask group");
                    let group = wrap(doc, tx, &tops, NodeKind::Group)?;
                    if let Some(g) = tx.ed.node(doc, group) {
                        g.name = name;
                    }
                    group
                }
            };
            // which one is the lowest can change when layers come from different frames
            let mask = if made == first { first } else { get(doc, made)?.children.first().copied().unwrap_or(first) };
            if let Some(n) = tx.ed.node(doc, mask) {
                n.is_mask = true;
            }
            Ok(made)
        })
    }

    /// Turns the selected masks, and those right inside selected groups, back into normal layers.
    pub fn release_mask(&mut self, ids: &[NodeId]) -> EditResult<bool> {
        check_layers(&self.doc, ids)?;
        let masks: Vec<NodeId> = self.masks_in(ids);
        if masks.is_empty() {
            return Err(EditError::invalid("Select a mask or a group with a mask."));
        }
        check_movable(&self.doc, &masks)?;
        self.edit_nodes(&masks, |n| n.is_mask = false)
    }

    /// The masks among the layers and right inside them. [`Editor::release_mask`] works on these.
    pub fn masks_in(&self, ids: &[NodeId]) -> Vec<NodeId> {
        let mut seen = HashSet::new();
        let nodes = ids.iter().filter_map(|id| self.doc.get(*id));
        let all = nodes.flat_map(|n| {
            let inside = if matches!(n.kind, NodeKind::Group) { n.children.as_slice() } else { &[] };
            std::iter::once(n.id).chain(inside.iter().copied())
        });
        all.filter(|id| self.doc.get(*id).is_some_and(|n| n.is_mask) && seen.insert(*id)).collect()
    }
}

fn can_mask(doc: &Document, id: NodeId) -> bool {
    doc.get(id).is_some_and(|n| !matches!(n.kind, NodeKind::Line | NodeKind::Page { .. } | NodeKind::Unknown { .. }))
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn the_lowest_layer_becomes_the_mask_of_a_group() {
        let mut e = editor();
        let page = e.page();
        let [a, b, c] = [0., 20., 40.].map(|x| rect(&mut e, page, x, 0., 30., 30.));
        let g = one_step(&mut e, |e| e.use_as_mask(&[c, a, b]).unwrap());
        assert_eq!((e.node(g).unwrap().name.as_str(), children(&e, g)), ("Mask group 1", vec![a, b, c]));
        assert_eq!([a, b, c].map(|id| e.node(id).unwrap().is_mask), [true, false, false]);
        assert_eq!(e.masks_in(&[g]), [a]);
        assert!(one_step(&mut e, |e| e.release_mask(&[g, a]).unwrap()));
        refused(&mut e, |e| e.release_mask(&[g]));
        assert_eq!(e.use_as_mask(&[b]).unwrap(), b);
        assert!(e.node(b).unwrap().is_mask);
    }

    #[test]
    fn not_everything_can_be_a_mask() {
        let mut e = editor();
        let page = e.page();
        refused(&mut e, |e| e.use_as_mask(&[]).map(|_| true));
        refused(&mut e, |e| e.use_as_mask(&[page]).map(|_| true));
        refused(&mut e, |e| e.use_as_mask(&[NodeId(9999)]).map(|_| true));
    }

    #[test]
    fn a_mask_hides_by_alpha() {
        let mut e = editor();
        let page = e.page();
        let mask = rect(&mut e, page, 10., 10., 30., 30.);
        let shown = rect(&mut e, page, 0., 0., 60., 60.);
        e.edit_nodes(&[mask], |n| (n.kind, n.opacity) = (NodeKind::Ellipse(Default::default()), 0.5)).unwrap();
        e.edit_nodes(&[shown], |n| n.fills = vec![vds_doc::Paint::solid(vds_doc::Color::BLACK)]).unwrap();
        let g = e.use_as_mask(&[mask, shown]).unwrap();
        let mut pm = vds_render::tiny_skia::Pixmap::new(60, 60).unwrap();
        vds_render::render_node_into(&e.doc, g, Default::default(), Default::default(), &mut pm);
        let alpha = |x, y| pm.pixel(x, y).unwrap().alpha();
        assert_eq!((alpha(5, 5), alpha(11, 11), alpha(50, 25)), (0, 0, 0));
        assert!((126..=129).contains(&alpha(25, 25)));
    }
}
