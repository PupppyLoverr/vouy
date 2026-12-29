// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Adding, removing, ordering and grouping layers, and pages.

use std::collections::HashSet;

use vds_doc::{Affine, Color, Command, Document, FrameProps, Guide, Node, NodeId, NodeKind, Vec2, parse_variant_name, rename_variant, variant_set};
use vds_engine::edit::Tx;
use vds_engine::layout;

use super::*;
use crate::editor::{EditError, EditResult, Editor, refit_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZMove {
    Forward,
    Backward,
    Front,
    Back,
}

impl Editor {
    /// `base` with the first free number, as in "Rectangle 2".
    pub fn unique_name(&self, base: &str) -> String {
        unique_name(&self.doc, base)
    }

    /// Adds one layer under a new id, on top unless `index` says otherwise, and selects it.
    pub fn insert(&mut self, node: Node, parent: NodeId, index: Option<usize>) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let mut n = Node { id: doc.alloc_id(), children: Vec::new(), parent: None, ..node };
            check_tree(std::slice::from_ref(&n))?;
            if n.name.trim().is_empty() || n.name == n.kind.default_name() {
                n.name = unique_name(doc, kind_name(&n.kind));
            }
            if let NodeKind::Text(t) = &n.kind {
                n.size = layout::fit_text(t, n.size);
            }
            insert_subtree(doc, tx, parent, index.unwrap_or(usize::MAX), vec![n])
        })
    }

    /// Adds a subtree, root first, whose ids came from [`Document::alloc_id`].
    pub fn insert_tree(&mut self, nodes: Vec<Node>, parent: NodeId, index: Option<usize>) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            check_tree(&nodes)?;
            if nodes.iter().any(|n| doc.get(n.id).is_some()) {
                return Err(EditError::invalid("These layers are already in the document."));
            }
            let mut nodes = nodes;
            for n in &mut nodes {
                if let NodeKind::Text(t) = &n.kind
                    && (n.size.x <= 0. || n.size.y <= 0.)
                {
                    n.size = layout::fit_text(t, n.size);
                }
            }
            insert_subtree(doc, tx, parent, index.unwrap_or(usize::MAX), nodes)
        })
    }

    /// Removes layers, and groups this leaves empty. Layers inside an instance are hidden instead.
    pub fn delete(&mut self, ids: &[NodeId]) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            let (hide, remove): (Vec<_>, Vec<_>) = top_level(doc, ids)?.into_iter().partition(|id| in_instance(doc, *id));
            let parents = remove_layers(doc, tx, &remove)?;
            for id in hide {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.visible = false;
                }
                layout::relayout_up(doc, &mut tx.ed, id);
            }
            relayout(doc, &mut tx.ed, &parents);
            Ok(())
        })?;
        Ok(())
    }

    /// Copies layers right above the originals, moved by `offset` on the page, and selects the copies.
    pub fn duplicate(&mut self, ids: &[NodeId], offset: Vec2) -> EditResult<Vec<NodeId>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        self.create(|doc, tx| {
            let tops = top_level(doc, ids)?;
            check_movable(doc, &tops)?;
            let copies = super::clipboard::copy_layers(doc, &tops);
            let mut out = Vec::new();
            for (id, mut nodes) in tops.into_iter().zip(copies) {
                let parent = parent_of(doc, id)?;
                let d = if in_flow(doc, id) { Vec2::ZERO } else { delta_in_parent(doc, id, offset) };
                if let Some(root) = nodes.first_mut() {
                    root.transform.tx += d.x;
                    root.transform.ty += d.y;
                    root.motion.move_path(d);
                    if let NodeKind::Connector(c) = &mut root.kind {
                        for end in [&mut c.start, &mut c.end] {
                            end.point = Vec2::new(end.point.x + d.x, end.point.y + d.y);
                        }
                    }
                }
                out.push(insert_subtree(doc, tx, parent, index_of(doc, parent, id) + 1, nodes)?);
            }
            Ok(out)
        })
    }

    pub fn group(&mut self, ids: &[NodeId]) -> EditResult<NodeId> {
        self.create_one(|doc, tx| wrap(doc, tx, ids, NodeKind::Group))
    }

    /// Puts layers into a new frame without a fill that fits around them.
    pub fn frame_around(&mut self, ids: &[NodeId]) -> EditResult<NodeId> {
        self.create_one(|doc, tx| wrap(doc, tx, ids, NodeKind::Frame(FrameProps::default())))
    }

    /// Replaces groups, frames, sections and boolean groups by their layers. Selects and returns those.
    pub fn ungroup(&mut self, ids: &[NodeId]) -> EditResult<Vec<NodeId>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        self.create(|doc, tx| {
            let opens =
                |n: &Node| matches!(n.kind, NodeKind::Group | NodeKind::Frame(_) | NodeKind::Section | NodeKind::BooleanOp(_)) && !n.children.is_empty();
            let groups: Vec<NodeId> = top_level(doc, ids)?.into_iter().filter(|id| doc.get(*id).is_some_and(opens)).collect();
            if groups.is_empty() {
                return Err(EditError::invalid("Select a group or a frame that holds layers."));
            }
            check_movable(doc, &groups)?;
            let mut freed = Vec::new();
            let mut parents = Vec::new();
            for id in groups {
                let g = layer(doc, id)?.clone();
                let parent = parent_of(doc, id)?;
                let index = index_of(doc, parent, id);
                for (i, c) in g.children.iter().enumerate() {
                    check_room(doc, parent, &subtree(doc, *c))?;
                    tx.cmd(doc, Command::Reparent { id: *c, parent, index: index + i })?;
                    freed.push((*c, g.transform * get(doc, *c)?.transform));
                }
                tx.cmd(doc, Command::Remove { id })?;
                push_new(&mut parents, parent);
            }
            for (id, transform) in &freed {
                if let Some(n) = tx.ed.node(doc, *id) {
                    n.transform = *transform;
                }
            }
            relayout(doc, &mut tx.ed, &parents);
            Ok(freed.into_iter().map(|(id, _)| id).collect())
        })
    }

    /// Moves layers up or down among their siblings, keeping their order.
    pub fn reorder(&mut self, ids: &[NodeId], step: ZMove) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            let tops = top_level(doc, ids)?;
            check_movable(doc, &tops)?;
            let moving: HashSet<NodeId> = tops.iter().copied().collect();
            let mut parents = Vec::new();
            for id in &tops {
                push_new(&mut parents, parent_of(doc, *id)?);
            }
            for p in &parents {
                let wanted = reordered(&get(doc, *p)?.children, &moving, step);
                apply_order(doc, tx, *p, &wanted)?;
            }
            relayout(doc, &mut tx.ed, &parents);
            Ok(())
        })?;
        Ok(())
    }

    /// Moves layers into `parent` before the child that is at `index` now. They keep their place on the page.
    pub fn move_to(&mut self, ids: &[NodeId], parent: NodeId, index: usize) -> EditResult {
        if ids.is_empty() {
            return Ok(());
        }
        self.transact_at_rest(|doc, tx| {
            let tops = top_level(doc, ids)?;
            check_movable(doc, &tops)?;
            if tops.iter().any(|id| *id == parent || doc.is_ancestor(*id, parent)) {
                return Err(EditError::invalid("A layer cannot be moved into itself."));
            }
            for id in &tops {
                check_room(doc, parent, &subtree(doc, *id))?;
            }
            let into = page_inverse(doc, parent)?;
            let places: Vec<(NodeId, Affine)> =
                tops.iter().filter(|id| layer(doc, **id).is_ok_and(|n| n.parent != Some(parent))).map(|id| (*id, into * doc.world_transform(*id))).collect();
            let mut old_parents = Vec::new();
            for (id, _) in &places {
                push_new(&mut old_parents, parent_of(doc, *id)?);
            }
            let siblings = &get(doc, parent)?.children;
            let (below, above) = siblings.split_at(index.min(siblings.len()));
            let stays = |c: &&NodeId| !tops.contains(c);
            let wanted: Vec<NodeId> = below.iter().filter(stays).chain(&tops).chain(above.iter().filter(stays)).copied().collect();
            for (id, _) in &places {
                tx.cmd(doc, Command::Reparent { id: *id, parent, index: usize::MAX })?;
            }
            apply_order(doc, tx, parent, &wanted)?;
            let mut touched = drop_empty(doc, tx, &old_parents)?;
            for (id, transform) in places {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.transform = transform;
                }
            }
            push_new(&mut touched, parent);
            relayout(doc, &mut tx.ed, &touched);
            Ok(())
        })?;
        Ok(())
    }

    /// Names a layer or a page. An empty name brings back the name of its kind.
    pub fn rename(&mut self, id: NodeId, name: &str) -> EditResult {
        self.transact(|doc, tx| rename_layer(doc, tx, id, name))?;
        Ok(())
    }

    pub fn set_visible(&mut self, ids: &[NodeId], visible: bool) -> EditResult {
        check_layers(&self.doc, ids)?;
        self.edit_nodes(ids, |n| n.visible = visible)?;
        Ok(())
    }

    pub fn set_locked(&mut self, ids: &[NodeId], locked: bool) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            for id in ids {
                if let Some(n) = tx.ed.node(doc, *id) {
                    n.locked = locked;
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Adds an empty page at the end and switches to it.
    pub fn add_page(&mut self, name: Option<&str>) -> EditResult<NodeId> {
        let (id, _) = self.transact(|doc, tx| {
            let id = doc.alloc_id();
            let mut page = Node::new(id, NodeKind::Page { background: Color::rgb(0xE8, 0xE8, 0xE8) });
            page.name = match name.map(str::trim).filter(|n| !n.is_empty()) {
                Some(name) => name.to_string(),
                None => free_page_name(doc, "Page", doc.pages.len() + 1),
            };
            tx.cmd(doc, Command::InsertPage { index: doc.pages.len(), nodes: vec![page] })?;
            Ok(id)
        })?;
        self.set_page(id)?;
        Ok(id)
    }

    /// Copies a page with its layers, right after the original, and switches to the copy.
    pub fn duplicate_page(&mut self, id: NodeId) -> EditResult<NodeId> {
        let (copy, _) = self.transact_at_rest(|doc, tx| {
            let index = page_index(doc, id)?;
            let mut nodes = super::clipboard::copy_layers(doc, &[id]).pop().unwrap_or_default();
            let root = nodes.first_mut().ok_or(EditError::NoLayer(id.0))?;
            let base = format!("{} copy", root.name);
            root.name = if page_names(doc).any(|n| n == base) { free_page_name(doc, &base, 2) } else { base };
            let copy = root.id;
            let copies: HashMap<NodeId, NodeId> = subtree(doc, id).iter().map(|n| n.id).zip(nodes.iter().map(|n| n.id)).collect();
            tx.cmd(doc, Command::InsertPage { index: index + 1, nodes })?;
            let of_copy = |g: &Guide| Some(Guide { frame: g.frame.map(|f| copies.get(&f).copied().ok_or(())).transpose().ok()?, ..*g });
            let guides: Vec<Guide> = doc.guides.get(&id).into_iter().flatten().filter_map(of_copy).collect();
            if !guides.is_empty() {
                *tx.ed.guides(doc, copy) = guides;
            }
            Ok(copy)
        })?;
        self.set_page(copy)?;
        Ok(copy)
    }

    /// Removes a page. The last one stays.
    pub fn remove_page(&mut self, id: NodeId) -> EditResult {
        let index = page_index(&self.doc, id)?;
        if self.doc.pages.len() == 1 {
            return Err(EditError::invalid("A document needs at least one page."));
        }
        let shown = self.page();
        self.transact_at_rest(|doc, tx| Ok(tx.cmd(doc, Command::RemovePage { id })?))?;
        if shown == id {
            self.set_page(self.doc.pages[index.min(self.doc.pages.len() - 1)])?;
        }
        Ok(())
    }

    /// Moves a page so that it ends up at `index` in the list.
    pub fn move_page(&mut self, id: NodeId, index: usize) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            let from = page_index(doc, id)?;
            let index = index.min(doc.pages.len() - 1);
            if from != index {
                let nodes = subtree(doc, id);
                tx.cmd(doc, Command::RemovePage { id })?;
                tx.cmd(doc, Command::InsertPage { index, nodes })?;
            }
            Ok(())
        })?;
        Ok(())
    }

    pub fn set_page_background(&mut self, id: NodeId, color: Color) -> EditResult {
        self.transact(|doc, tx| {
            page_index(doc, id)?;
            if let Some(NodeKind::Page { background }) = tx.ed.node(doc, id).map(|n| &mut n.kind) {
                *background = color;
            }
            Ok(())
        })?;
        Ok(())
    }
}

pub(super) fn rename_layer(doc: &mut Document, tx: &mut Tx, id: NodeId, name: &str) -> EditResult {
    let n = get(doc, id)?;
    if vds_doc::is_library_node(doc, id) {
        return Err(super::properties::in_library());
    }
    let name = match name.trim() {
        "" => kind_name(&n.kind).to_string(),
        name => name.to_string(),
    };
    if variant_set(doc, id).is_some() {
        let cmd = rename_variant(doc, id, &parse_variant_name(&name)).map_err(|_| EditError::invalid("Name a variant like this: Size=Large, State=Hover."))?;
        super::properties::run(doc, tx, id, cmd)?;
    } else if let Some(n) = tx.ed.node(doc, id) {
        n.name = name;
    }
    Ok(())
}

fn page_index(doc: &Document, id: NodeId) -> EditResult<usize> {
    doc.pages.iter().position(|p| *p == id).ok_or_else(|| match doc.get(id) {
        Some(_) => EditError::invalid("This layer is not a page."),
        None => EditError::NoLayer(id.0),
    })
}

fn page_names(doc: &Document) -> impl Iterator<Item = &str> {
    doc.pages.iter().filter_map(|p| doc.get(*p)).map(|n| n.name.as_str())
}

fn free_page_name(doc: &Document, base: &str, first: usize) -> String {
    let mut i = first;
    loop {
        let name = format!("{base} {i}");
        if page_names(doc).all(|n| n != name) {
            return name;
        }
        i += 1;
    }
}

/// Removes layers and groups left empty. Returns the parents that need a new layout.
pub(super) fn remove_layers(doc: &mut Document, tx: &mut Tx, ids: &[NodeId]) -> EditResult<Vec<NodeId>> {
    let mut parents = Vec::new();
    for id in ids {
        push_new(&mut parents, parent_of(doc, *id)?);
        tx.cmd(doc, Command::Remove { id: *id })?;
    }
    drop_empty(doc, tx, &parents)
}

/// Puts layers into a new container that takes the place of the topmost one.
pub(super) fn wrap(doc: &mut Document, tx: &mut Tx, ids: &[NodeId], kind: NodeKind) -> EditResult<NodeId> {
    let tops = top_level(doc, ids)?;
    let Some(last) = tops.last().copied() else {
        return Err(EditError::invalid("Select one or more layers first."));
    };
    check_movable(doc, &tops)?;
    if tops.iter().any(|id| doc.page_of(*id) != doc.page_of(last)) {
        return Err(EditError::invalid("The layers are on different pages."));
    }
    let parent = parent_of(doc, last)?;
    let id = doc.alloc_id();
    let mut g = Node::new(id, kind);
    g.name = unique_name(doc, kind_name(&g.kind));
    check_room(doc, parent, std::slice::from_ref(&g))?;
    let into = page_inverse(doc, parent)?;
    let mut parents = Vec::new();
    let mut places = Vec::new();
    let mut area: Option<Rect> = None;
    for t in &tops {
        let old = parent_of(doc, *t)?;
        let nodes = subtree(doc, *t);
        if old != parent {
            check_room(doc, parent, &nodes)?;
        }
        check_depth(doc, parent, levels(&nodes) + 1)?;
        push_new(&mut parents, old);
        let transform = into * doc.world_transform(*t);
        let covered = box_in_parent(&Node { transform, size: get(doc, *t)?.size, ..Node::new(*t, NodeKind::Group) });
        area = Some(area.map_or(covered, |a| a.union(&covered)));
        places.push((*t, transform));
    }
    let area = area.unwrap_or_default();
    g.transform = Affine::translate(area.x, area.y);
    g.size = Vec2::new(area.w, area.h);
    g.layout_child.absolute = tops.iter().all(|t| doc.get(*t).is_some_and(|n| n.layout_child.absolute));
    tx.cmd(doc, Command::Insert { parent, index: index_of(doc, parent, last) + 1, nodes: vec![g] })?;
    for (index, (t, _)) in places.iter().enumerate() {
        tx.cmd(doc, Command::Reparent { id: *t, parent: id, index })?;
    }
    let parents = drop_empty(doc, tx, &parents)?;
    for (t, transform) in places {
        if let Some(n) = tx.ed.node(doc, t) {
            n.transform = Affine::translate(-area.x, -area.y) * transform;
        }
    }
    relayout(doc, &mut tx.ed, &parents);
    Ok(id)
}

pub(super) fn reordered(order: &[NodeId], moving: &HashSet<NodeId>, step: ZMove) -> Vec<NodeId> {
    let mut out = order.to_vec();
    match step {
        ZMove::Front => out.sort_by_key(|id| moving.contains(id)),
        ZMove::Back => out.sort_by_key(|id| !moving.contains(id)),
        ZMove::Forward => {
            for i in (1..out.len()).rev() {
                if moving.contains(&out[i - 1]) && !moving.contains(&out[i]) {
                    out.swap(i - 1, i);
                }
            }
        }
        ZMove::Backward => {
            for i in 1..out.len() {
                if moving.contains(&out[i]) && !moving.contains(&out[i - 1]) {
                    out.swap(i - 1, i);
                }
            }
        }
    }
    out
}

/// Brings the children of `parent` into the order `wanted`, which holds the same ids.
pub(super) fn apply_order(doc: &mut Document, tx: &mut Tx, parent: NodeId, wanted: &[NodeId]) -> EditResult {
    let mut now = get(doc, parent)?.children.clone();
    for k in 0..wanted.len() {
        if now[k] == wanted[k] {
            continue;
        }
        let (from, to) = match wanted.iter().position(|id| *id == now[k]) {
            Some(to) if now.get(k + 1) == Some(&wanted[k]) => (k, to),
            _ => (now.iter().position(|id| *id == wanted[k]).unwrap_or(k), k),
        };
        let id = now.remove(from);
        now.insert(to, id);
        tx.cmd(doc, Command::Reparent { id, parent, index: to })?;
    }
    Ok(())
}

/// Sizes every text below `root` that fits its content.
pub(super) fn refit_texts(doc: &mut Document, tx: &mut Tx, root: NodeId) {
    let mut ids = Vec::new();
    doc.walk(root, |n, _| {
        if matches!(n.kind, NodeKind::Text(_)) {
            ids.push(n.id);
        }
    });
    ids.into_iter().for_each(|id| refit_text(doc, &mut tx.ed, id));
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{AutoLayout, Rect, Sizing};

    fn row(e: &mut Editor) -> (NodeId, [NodeId; 3]) {
        let page = e.page();
        let f = frame(e, page, 0., 0., 300., 100.);
        let kids = [0., 20., 40.].map(|x| rect(e, f, x, 0., 10., 10.));
        (f, kids)
    }

    #[test]
    fn inserting_names_selects_and_fits() {
        let mut e = editor();
        let page = e.page();
        let a = one_step(&mut e, |e| rect(e, page, 0., 0., 10., 10.));
        let b = rect(&mut e, page, 0., 0., 10., 10.);
        assert_eq!([a, b].map(|id| e.node(id).unwrap().name.clone()), ["Rectangle 1", "Rectangle 2"]);
        assert_eq!(e.unique_name("Rectangle"), "Rectangle 3");
        assert_eq!(e.selection(), [b]);
        let t = text(&mut e, page, "Hello");
        assert!(e.node(t).unwrap().size.x > 10.);
        let mut named = Node::rectangle(NodeId(0), Rect::new(0., 0., 1., 1.));
        named.name = "Logo".into();
        let c = e.insert(named, page, Some(0)).unwrap();
        assert_eq!(e.node(c).unwrap().name, "Logo");
        assert_eq!(children(&e, page)[0], c);
    }

    #[test]
    fn inserting_checks_the_parent() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 10., 10.);
        let node = || Node::rectangle(NodeId(0), Rect::new(0., 0., 1., 1.));
        refused(&mut e, |e| e.insert(node(), r, None));
        assert!(matches!(e.insert(node(), NodeId(99), None), Err(EditError::NoLayer(99))));
        refused(&mut e, |e| e.insert(Node::new(NodeId(0), NodeKind::Page { background: Color::WHITE }), page, None));
    }

    #[test]
    fn inserting_on_another_page_keeps_the_selection() {
        let mut e = editor();
        let first = e.page();
        let r = rect(&mut e, first, 0., 0., 10., 10.);
        let second = e.add_page(None).unwrap();
        e.set_page(first).unwrap();
        e.select([r]);
        rect(&mut e, second, 0., 0., 10., 10.);
        assert_eq!(e.selection(), [r]);
    }

    #[test]
    fn a_tree_goes_in_as_one_step() {
        let mut e = editor();
        let page = e.page();
        let (g, r) = (e.doc.alloc_id(), e.doc.alloc_id());
        let mut group = Node::new(g, NodeKind::Group);
        group.children = vec![r];
        let mut child = Node::rectangle(r, Rect::new(5., 5., 10., 10.));
        child.parent = Some(g);
        let nodes = vec![group, child];
        one_step(&mut e, |e| e.insert_tree(nodes.clone(), page, None).unwrap());
        assert_eq!(world(&e, g), [5., 5., 10., 10.]);
        refused(&mut e, |e| e.insert_tree(nodes, page, None));
    }

    #[test]
    fn deleting_drops_empty_groups() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        let b = rect(&mut e, page, 20., 0., 10., 10.);
        let inner = e.group(&[a]).unwrap();
        let outer = e.group(&[inner, b]).unwrap();
        one_step(&mut e, |e| e.delete(&[a]).unwrap());
        assert!(e.doc.get(inner).is_none());
        assert_eq!(world(&e, outer), [20., 0., 10., 10.]);
        e.delete(&[b, b]).unwrap();
        assert!(children(&e, page).is_empty());
        let state = e.state();
        e.delete(&[]).unwrap();
        assert_eq!(e.state(), state);
        assert!(matches!(e.delete(&[a]), Err(EditError::NoLayer(_))));
        refused(&mut e, |e| e.delete(&[page]));
    }

    #[test]
    fn duplicates_sit_above_their_originals() {
        let mut e = editor();
        let (f, [a, b, c]) = row(&mut e);
        let copies = one_step(&mut e, |e| e.duplicate(&[c, a], Vec2::new(5., 7.)).unwrap());
        assert_eq!(children(&e, f), [a, copies[0], b, c, copies[1]]);
        assert_eq!(world(&e, copies[1]), [45., 7., 10., 10.]);
        assert_eq!(e.selection(), copies);
        let whole = e.duplicate(&[f], Vec2::ZERO).unwrap()[0];
        assert_eq!(children(&e, whole).len(), 5);
        assert!(children(&e, whole).iter().all(|c| e.node(*c).unwrap().parent == Some(whole)));
    }

    #[test]
    fn grouping_keeps_every_place_and_ungrouping_undoes_it() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 100., 200., 200.);
        let a = rect(&mut e, f, 10., 10., 10., 10.);
        let b = rect(&mut e, page, 500., 0., 20., 20.);
        e.rotate(&[b], 30.).unwrap();
        let before = [a, b].map(|id| world(&e, id));
        let g = one_step(&mut e, |e| e.group(&[a, b]).unwrap());
        assert_eq!([a, b].map(|id| world(&e, id)), before);
        assert_eq!(e.node(g).unwrap().parent, Some(page));
        assert_eq!(children(&e, g), [a, b]);
        let freed = one_step(&mut e, |e| e.ungroup(&[g]).unwrap());
        assert_eq!(freed, [a, b]);
        assert_eq!([a, b].map(|id| world(&e, id)), before);
        assert_eq!(children(&e, page), [f, a, b]);
        refused(&mut e, |e| e.ungroup(&[a]));
        assert!(e.group(&[]).is_err());
        assert!(e.ungroup(&[]).unwrap().is_empty());
    }

    #[test]
    fn a_new_frame_has_no_fill_and_can_be_removed_again() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 10., 20., 30., 40.);
        let f = e.frame_around(&[a]).unwrap();
        assert!(e.node(f).unwrap().fills.is_empty());
        assert_eq!(world(&e, f), [10., 20., 30., 40.]);
        assert_eq!(e.ungroup(&[f]).unwrap(), [a]);
        assert_eq!(world(&e, a), [10., 20., 30., 40.]);
    }

    #[test]
    fn reordering_keeps_selected_layers_together() {
        let mut e = editor();
        let (f, [a, b, c]) = row(&mut e);
        one_step(&mut e, |e| e.reorder(&[a, b], ZMove::Forward).unwrap());
        assert_eq!(children(&e, f), [c, a, b]);
        let state = e.state();
        e.reorder(&[a, b], ZMove::Forward).unwrap();
        e.reorder(&[b], ZMove::Front).unwrap();
        assert_eq!(e.state(), state);
        e.reorder(&[b], ZMove::Backward).unwrap();
        assert_eq!(children(&e, f), [c, b, a]);
        e.reorder(&[a, c], ZMove::Back).unwrap();
        assert_eq!(children(&e, f), [c, a, b]);
        e.reorder(&[c], ZMove::Front).unwrap();
        assert_eq!(children(&e, f), [a, b, c]);
    }

    #[test]
    fn any_order_can_be_reached() {
        let mut e = editor();
        let (f, [a, b, c]) = row(&mut e);
        for wanted in [[a, c, b], [b, a, c], [b, c, a], [c, a, b], [c, b, a], [a, b, c]] {
            e.transact(|doc, tx| apply_order(doc, tx, f, &wanted)).unwrap();
            assert_eq!(children(&e, f), wanted);
        }
    }

    #[test]
    fn moving_keeps_the_place_on_the_page() {
        let mut e = editor();
        let page = e.page();
        let (f, [a, b, c]) = row(&mut e);
        let turned = frame(&mut e, page, 400., 0., 100., 100.);
        e.rotate(&[turned], 45.).unwrap();
        let before = [a, c].map(|id| world(&e, id));
        one_step(&mut e, |e| e.move_to(&[c, a], turned, 0).unwrap());
        assert_eq!([a, c].map(|id| world(&e, id)), before);
        assert_eq!(children(&e, turned), [a, c]);
        assert_eq!(children(&e, f), [b]);
        refused(&mut e, |e| e.move_to(&[f], f, 0));
        refused(&mut e, |e| e.move_to(&[f], b, 0));
        refused(&mut e, |e| e.move_to(&[page], f, 0));
    }

    #[test]
    fn the_target_index_counts_layers_before_the_move() {
        let mut e = editor();
        let (f, [a, b, c]) = row(&mut e);
        e.move_to(&[a], f, 2).unwrap();
        assert_eq!(children(&e, f), [b, a, c]);
        let state = e.state();
        e.move_to(&[a], f, 1).unwrap();
        e.move_to(&[a], f, 2).unwrap();
        assert_eq!(e.state(), state);
        e.move_to(&[c], f, 0).unwrap();
        assert_eq!(children(&e, f), [c, b, a]);
    }

    #[test]
    fn moving_the_last_layer_out_drops_its_group() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 5., 5., 10., 10.);
        let g = e.group(&[a]).unwrap();
        e.move_to(&[a], page, 0).unwrap();
        assert!(e.doc.get(g).is_none());
        assert_eq!(world(&e, a), [5., 5., 10., 10.]);
    }

    #[test]
    fn names_are_trimmed_and_can_be_reset() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        one_step(&mut e, |e| e.rename(a, "  Hero  ").unwrap());
        assert_eq!(e.node(a).unwrap().name, "Hero");
        e.rename(a, " ").unwrap();
        assert_eq!(e.node(a).unwrap().name, "Rectangle");
        e.rename(page, "Home").unwrap();
        assert_eq!(e.page_node().name, "Home");
        assert!(e.rename(NodeId(77), "x").is_err());
    }

    #[test]
    fn hiding_a_layer_closes_the_gap_in_auto_layout() {
        let mut e = editor();
        let (f, [a, b, c]) = row(&mut e);
        let al = AutoLayout { item_spacing: 10., primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() };
        e.set_auto_layout(f, Some(al)).unwrap();
        one_step(&mut e, |e| e.set_visible(&[a], false).unwrap());
        assert_eq!(world(&e, b)[0], 0.);
        assert_eq!(world(&e, f)[2], 30.);
        e.set_locked(&[c], true).unwrap();
        assert!(e.is_locked(c));
        assert!(e.set_locked(&[NodeId(99)], true).is_err());
    }

    #[test]
    fn pages_can_be_added_copied_moved_and_removed() {
        let mut e = editor();
        let first = e.page();
        refused(&mut e, |e| e.remove_page(first));
        let r = rect(&mut e, first, 1., 2., 3., 4.);
        let second = one_step(&mut e, |e| e.add_page(None).unwrap());
        assert_eq!(e.node(second).unwrap().name, "Page 2");
        e.set_page(second).unwrap();
        let copy = e.duplicate_page(first).unwrap();
        assert_eq!(e.page(), copy);
        assert_eq!(e.page_node().name, "Page 1 copy");
        assert_eq!(e.doc.pages, [first, copy, second]);
        let kid = children(&e, copy)[0];
        assert_ne!(kid, r);
        assert_eq!(world(&e, kid), [1., 2., 3., 4.]);
        let again = e.duplicate_page(first).unwrap();
        assert_eq!(e.node(again).unwrap().name, "Page 1 copy 2");
        one_step(&mut e, |e| e.move_page(first, 9).unwrap());
        assert_eq!(e.doc.pages, [again, copy, second, first]);
        assert_eq!(children(&e, first), [r]);
        e.set_page(second).unwrap();
        e.remove_page(second).unwrap();
        assert_eq!(e.page(), first);
        refused(&mut e, |e| e.remove_page(r));
        assert!(e.move_page(NodeId(99), 0).is_err());
        one_step(&mut e, |e| e.set_page_background(first, Color::BLACK).unwrap());
        assert!(matches!(e.page_node().kind, NodeKind::Page { background: Color::BLACK }));
    }
}
