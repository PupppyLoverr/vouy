// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Boolean groups, flattening and outlined strokes.

use vds_doc::{Affine, BlendMode, BooleanOp, Command, Document, Effect, FillRule, Node, NodeId, NodeKind, Path, Vec2, VectorNetwork, resolve_node};
use vds_render::text_outlines;
use vds_render::vectorops::{flatten_nodes, node_paths, outline_stroke, sk_to_doc};

use super::effects::{put_glass, thin};
use super::layers::{remove_layers, wrap};
use super::*;
use crate::editor::{EditError, EditResult, Editor};

impl Editor {
    /// Combines shapes into a boolean group that stays editable. On a single boolean group this changes its operation.
    pub fn boolean(&mut self, ids: &[NodeId], op: BooleanOp) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let tops = top_level(doc, ids)?;
            if let [only] = tops.as_slice()
                && let NodeKind::BooleanOp(old) = layer(doc, *only)?.kind
            {
                if old != op
                    && let Some(n) = tx.ed.node(doc, *only)
                {
                    if n.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end() == kind_name(&n.kind) {
                        n.name = n.name.replacen(kind_name(&n.kind), kind_name(&NodeKind::BooleanOp(op)), 1);
                    }
                    n.kind = NodeKind::BooleanOp(op);
                }
                return Ok(*only);
            }
            if tops.len() < 2 {
                return Err(EditError::invalid("Select two or more shapes to combine."));
            }
            if tops.iter().any(|id| !has_area(doc, *id)) {
                return Err(EditError::invalid("Text and lines cannot be combined with shapes."));
            }
            let look = painted(doc, tops[0]).cloned();
            let id = wrap(doc, tx, &tops, NodeKind::BooleanOp(op))?;
            if let (Some(look), Some(n)) = (look, tx.ed.node(doc, id)) {
                n.fills = look.fills;
                n.stroke = look.stroke;
                n.effects = look.effects;
            }
            Ok(id)
        })
    }

    /// Joins shapes into one piece of glass: where they touch they become one, and they can still
    /// be moved inside it. The glass is that of the lowest layer that has one.
    pub fn merge_glass(&mut self, ids: &[NodeId]) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let tops = top_level(doc, ids)?;
            if tops.len() < 2 || tops.iter().any(|id| !has_area(doc, *id)) {
                return Err(EditError::invalid("Select two or more shapes to merge their glass."));
            }
            let glass = |id: &NodeId| doc.get(*id)?.effects.iter().find(|e| matches!(e, Effect::Glass(_))).cloned();
            let from = tops.iter().copied().find(|id| glass(id).is_some()).unwrap_or(tops[0]);
            let Effect::Glass(mut glass) = glass(&from).unwrap_or_else(|| Effect::Glass(Default::default())) else {
                return Err(EditError::invalid("The glass could not be read."));
            };
            glass.visible = true;
            let mut look = painted(doc, from).cloned();
            let id = wrap(doc, tx, &tops, NodeKind::BooleanOp(BooleanOp::Union))?;
            if let (Some(look), Some(n)) = (look.take(), tx.ed.node(doc, id)) {
                n.fills = look.fills;
                n.stroke = look.stroke;
                n.effects = look.effects;
                put_glass(&mut n.effects, Some(&glass));
                thin(&mut n.fills);
            }
            Ok(id)
        })
    }

    /// Merges layers into one vector shape with the look of the topmost one.
    pub fn flatten(&mut self, ids: &[NodeId]) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let tops = top_level(doc, ids)?;
            let Some(last) = tops.last().copied() else {
                return Err(EditError::invalid("Select one or more shapes to flatten."));
            };
            check_movable(doc, &tops)?;
            for n in tops.iter().flat_map(|id| subtree(doc, *id)) {
                if is_main(&n) || is_instance(&n) {
                    return Err(EditError::invalid("Detach components and instances before you flatten them."));
                }
                if matches!(n.kind, NodeKind::Text(_)) {
                    return Err(EditError::invalid("Text cannot be flattened."));
                }
            }
            let parent = parent_of(doc, last)?;
            let nothing = || EditError::invalid("There is no shape to flatten.");
            page_inverse(doc, parent)?;
            let flat = flatten_nodes(doc, &tops, &doc.world_transform(parent)).ok_or_else(nothing)?;
            let top = get(doc, tops[flat.style_from])?;
            let look = painted(doc, top.id).unwrap_or(top);
            let name = if tops.len() == 1 { top.name.clone() } else { unique_name(doc, "Vector") };
            let template =
                Node { transform: Affine::IDENTITY, constraints: top.constraints, layout_child: top.layout_child, opacity: top.opacity, ..look.clone() };
            let node = vector_node(doc.alloc_id(), name, &flat.paths, &template);
            let id = node.id;
            let index = index_of(doc, parent, last) + 1;
            tx.cmd(doc, Command::Insert { parent, index, nodes: vec![node] })?;
            let mut parents = remove_layers(doc, tx, &tops)?;
            push_new(&mut parents, parent);
            relayout(doc, &mut tx.ed, &parents);
            Ok(id)
        })
    }

    /// Turns texts into vector shapes that look the same, and selects them. A
    /// text with several styles becomes a group with a shape for each of them.
    pub fn outline_text(&mut self, ids: &[NodeId]) -> EditResult<Vec<NodeId>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        self.create(|doc, tx| {
            let tops = top_level(doc, ids)?;
            check_movable(doc, &tops)?;
            let mut made = Vec::new();
            for id in tops {
                let n = resolve_node(doc, layer(doc, id)?).into_owned();
                let NodeKind::Text(text) = &n.kind else { continue };
                let parent = parent_of(doc, id)?;
                let index = index_of(doc, parent, id);
                let outlines: Vec<_> = text_outlines(text, n.size).into_iter().filter(|o| !o.path.is_empty()).collect();
                let one = outlines.len() == 1;
                let mut shapes = Vec::new();
                for (i, o) in outlines.into_iter().enumerate() {
                    let look = Node { fills: o.fills, stroke: Default::default(), effects: if one { n.effects.clone() } else { Vec::new() }, ..n.clone() };
                    let look = if one { look } else { Node { opacity: 1., blend: BlendMode::Normal, ..look } };
                    let node = vector_node(doc.alloc_id(), n.name.clone(), &[sk_to_doc(&o.path, FillRule::NonZero)], &look);
                    shapes.push(node.id);
                    tx.cmd(doc, Command::Insert { parent, index: index + 1 + i, nodes: vec![node] })?;
                }
                let top = match shapes[..] {
                    [] => continue,
                    [one] => one,
                    _ => {
                        let group = wrap(doc, tx, &shapes, NodeKind::Group)?;
                        if let Some(g) = tx.ed.node(doc, group) {
                            g.name = n.name.clone();
                            (g.opacity, g.effects, g.layout_child) = (n.opacity, n.effects.clone(), n.layout_child);
                            g.blend = if n.blend == BlendMode::Normal { g.blend } else { n.blend };
                        }
                        group
                    }
                };
                made.push(top);
                tx.cmd(doc, Command::Remove { id })?;
                relayout(doc, &mut tx.ed, &[parent]);
            }
            if made.is_empty() {
                return Err(EditError::invalid("There is no text to outline."));
            }
            Ok(made)
        })
    }

    /// Turns strokes into filled shapes of their own and selects them. A layer with a fill keeps it.
    pub fn outline_stroke(&mut self, ids: &[NodeId]) -> EditResult<Vec<NodeId>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        self.create(|doc, tx| {
            let tops = top_level(doc, ids)?;
            check_movable(doc, &tops)?;
            let mut made = Vec::new();
            let mut parents = Vec::new();
            let mut emptied = Vec::new();
            for id in tops {
                let n = layer(doc, id)?.clone();
                if !has_paint(&n.stroke.paints) || n.stroke.weight <= 0. {
                    continue;
                }
                let network = match &n.kind {
                    NodeKind::Vector { network, .. } => network.as_ref(),
                    _ => None,
                };
                let outline = node_paths(doc, &n).map(|p| outline_stroke(&p, &n.stroke, network)).unwrap_or_default();
                if outline.is_empty() {
                    continue;
                }
                let parent = parent_of(doc, id)?;
                let keeps = has_paint(&n.fills) || !n.children.is_empty() || is_main(&n) || is_instance(&n);
                let mut look = Node { fills: n.stroke.paints.clone(), effects: Vec::new(), ..n.clone() };
                look.stroke.paints.clear();
                look.layout_child.absolute |= keeps && in_flow(doc, id);
                let name = if keeps { format!("{} stroke", n.name) } else { n.name.clone() };
                let node = vector_node(doc.alloc_id(), name, &outline, &look);
                made.push(node.id);
                push_new(&mut parents, parent);
                tx.cmd(doc, Command::Insert { parent, index: index_of(doc, parent, id) + 1, nodes: vec![node] })?;
                if keeps {
                    emptied.push(id);
                } else {
                    tx.cmd(doc, Command::Remove { id })?;
                }
            }
            if made.is_empty() {
                return Err(EditError::invalid("Select a shape that has a stroke."));
            }
            for id in emptied {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.stroke.paints.clear();
                    n.style_refs.remove("stroke");
                }
            }
            relayout(doc, &mut tx.ed, &parents);
            Ok(made)
        })
    }
}

fn has_paint(paints: &[vds_doc::Paint]) -> bool {
    paints.iter().any(|p| p.visible)
}

fn has_area(doc: &Document, id: NodeId) -> bool {
    doc.get(id).is_some_and(|n| match n.kind {
        NodeKind::Text(_) | NodeKind::Line | NodeKind::Unknown { .. } => false,
        NodeKind::Group => n.children.iter().all(|c| has_area(doc, *c)),
        _ => true,
    })
}

/// The topmost layer in `id` that gives a flattened or combined shape its look.
fn painted(doc: &Document, id: NodeId) -> Option<&Node> {
    let n = doc.get(id)?;
    if n.kind.is_container() && !matches!(n.kind, NodeKind::BooleanOp(_)) && !(has_paint(&n.fills) || has_paint(&n.stroke.paints)) {
        return n.children.iter().rev().filter(|c| doc.get(**c).is_some_and(|c| c.visible)).find_map(|c| painted(doc, *c));
    }
    Some(n)
}

/// A vector layer around `paths`, which are in the coordinates that `template` maps to the parent.
fn vector_node(id: NodeId, name: String, paths: &[Path], template: &Node) -> Node {
    let mut network = VectorNetwork::from_paths(paths);
    let area = network.bounds();
    network.translate(Vec2::new(-area.x, -area.y));
    let mut n = Node::new(id, NodeKind::Vector { paths: network.to_paths(), network: Some(network) });
    n.name = name;
    n.transform = template.transform * Affine::translate(area.x, area.y);
    n.size = Vec2::new(area.w.max(1.), area.h.max(1.));
    n.fills = template.fills.clone();
    n.stroke = template.stroke.clone();
    n.effects = template.effects.clone();
    n.opacity = template.opacity;
    n.blend = if template.blend == BlendMode::PassThrough { BlendMode::Normal } else { template.blend };
    n.constraints = template.constraints;
    n.layout_child = template.layout_child;
    n
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{Color, Paint, StrokeAlign};
    use vds_render::vectorops::paths_area;

    fn area(e: &Editor, id: NodeId) -> f64 {
        paths_area(&node_paths(&e.doc, e.node(id).unwrap()).unwrap(), 0.05)
    }

    fn pair(e: &mut Editor) -> [NodeId; 2] {
        let page = e.page();
        [rect(e, page, 0., 0., 20., 20.), rect(e, page, 10., 0., 20., 20.)]
    }

    #[test]
    fn boolean_groups_combine_and_change_their_operation() {
        let mut e = editor();
        let [a, b] = pair(&mut e);
        let g = one_step(&mut e, |e| e.boolean(&[a, b], BooleanOp::Union).unwrap());
        assert_eq!(world(&e, g), [0., 0., 30., 20.]);
        assert!((area(&e, g) - 600.).abs() < 1.);
        assert_eq!(e.node(g).unwrap().fills.len(), 1);
        assert_eq!(e.node(g).unwrap().name, "Union 1");
        for (op, name, size) in
            [(BooleanOp::Subtract, "Subtract 1", 200.), (BooleanOp::Intersect, "Intersect 1", 200.), (BooleanOp::Exclude, "Exclude 1", 400.)]
        {
            assert_eq!(e.boolean(&[g], op).unwrap(), g);
            assert_eq!(e.node(g).unwrap().name, name);
            assert!((area(&e, g) - size).abs() < 1., "{op:?}");
        }
        e.nudge(&[b], 10., 0.).unwrap();
        assert_eq!(world(&e, g), [0., 0., 40., 20.]);
        assert_eq!(e.ungroup(&[g]).unwrap(), [a, b]);
    }

    #[test]
    fn a_boolean_needs_shapes() {
        let mut e = editor();
        let page = e.page();
        let [a, _] = pair(&mut e);
        let t = text(&mut e, page, "Hi");
        refused(&mut e, |e| e.boolean(&[a], BooleanOp::Union));
        refused(&mut e, |e| e.boolean(&[a, t], BooleanOp::Union));
        refused(&mut e, |e| e.boolean(&[], BooleanOp::Union));
        refused(&mut e, |e| e.flatten(&[t]));
        refused(&mut e, |e| e.flatten(&[]));
        refused(&mut e, |e| e.merge_glass(&[a]));
        refused(&mut e, |e| e.merge_glass(&[a, t]));
    }

    #[test]
    fn resizing_a_boolean_scales_its_shapes() {
        let mut e = editor();
        let [a, b] = pair(&mut e);
        let g = e.boolean(&[a, b], BooleanOp::Union).unwrap();
        e.place(&[g], Placement { w: Some(60.), ..Default::default() }).unwrap();
        assert_eq!((world(&e, g)[2], world(&e, a)[2], world(&e, b)[0]), (60., 40., 20.));
    }

    #[test]
    fn flattening_keeps_the_geometry_in_place() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 0., 100., 100.);
        let a = rect(&mut e, f, 10., 10., 20., 20.);
        e.edit_nodes(&[a], |n| n.fills = vec![Paint::solid(Color::BLACK)]).unwrap();
        e.rotate(&[a], 45.).unwrap();
        let before = world(&e, a);
        let g = e.group(&[a]).unwrap();
        let v = one_step(&mut e, |e| e.flatten(&[g]).unwrap());
        assert!(e.doc.get(g).is_none() && e.doc.get(a).is_none());
        assert_eq!(world(&e, v), before);
        assert_eq!(e.node(v).unwrap().fills, [Paint::solid(Color::BLACK)]);
        assert!((area(&e, v) - 400.).abs() < 1.);
        assert_eq!(children(&e, f), [v]);
    }

    #[test]
    fn several_layers_flatten_into_the_topmost_place() {
        let mut e = editor();
        let page = e.page();
        let [a, b] = pair(&mut e);
        let top = rect(&mut e, page, 0., 0., 1., 1.);
        let v = e.flatten(&[a, b]).unwrap();
        assert_eq!(children(&e, page), [v, top]);
        assert_eq!(e.node(v).unwrap().name, "Vector 1");
        assert_eq!(world(&e, v), [0., 0., 30., 20.]);
        e.undo().unwrap();
        assert_eq!(children(&e, page), [a, b, top]);
    }

    #[test]
    fn outlining_a_stroke() {
        let mut e = editor();
        let page = e.page();
        let [a, b] = pair(&mut e);
        refused(&mut e, |e| e.outline_stroke(&[a]));
        let ink = vec![Paint::solid(Color::BLACK)];
        e.edit_nodes(&[a, b], |n| {
            n.stroke.paints = ink.clone();
            n.stroke.weight = 2.;
            n.stroke.align = StrokeAlign::Center;
        })
        .unwrap();
        e.edit_nodes(&[b], |n| n.fills.clear()).unwrap();
        let made = one_step(&mut e, |e| e.outline_stroke(&[a, b]).unwrap());
        assert_eq!(children(&e, page), [a, made[0], made[1]]);
        assert!(e.node(a).unwrap().stroke.paints.is_empty());
        assert_eq!(e.node(made[0]).unwrap().fills, ink);
        assert_eq!(world(&e, made[0]), [-1., -1., 22., 22.]);
        assert!((area(&e, made[0]) - 160.).abs() < 2.);
        assert_eq!(e.selection(), made);
        assert!(e.outline_stroke(&[]).unwrap().is_empty());
    }
}
