use crate::{edit::Edit, util::v2};
use vds_doc::*;
pub fn reroute_touched(doc: &mut Document, ed: &mut Edit) {
    if !doc.nodes.values().any(|n| matches!(n.kind, NodeKind::Connector(_))) {
        return;
    }
    let touched = ed.touched();
    // a moved connector drags its free ends with it
    for id in &touched {
        let Some(cur) = doc.get(*id) else { continue };
        let NodeKind::Connector(_) = cur.kind else { continue };
        // a connector that sits where its ends put it has not been moved
        let Some(g) = connector_geometry(doc, *id) else { continue };
        let (dx, dy) = (cur.transform.tx - g.transform.tx, cur.transform.ty - g.transform.ty);
        if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
            continue;
        }
        let Some(n) = ed.node(doc, *id) else { continue };
        if let NodeKind::Connector(c) = &mut n.kind {
            for e in [&mut c.start, &mut c.end] {
                if e.node.is_none() {
                    e.point = v2(e.point.x + dx, e.point.y + dy);
                }
            }
        }
    }
    let mut ids = connectors_attached_to_tree(doc, &touched);
    ids.extend(touched.iter().copied().filter(|t| matches!(doc.get(*t).map(|n| &n.kind), Some(NodeKind::Connector(_)))));
    route(doc, ed, ids);
}

/// Puts connectors where the layers they join are.
fn route(doc: &mut Document, ed: &mut Edit, mut ids: Vec<NodeId>) {
    ids.sort();
    ids.dedup();
    for cid in ids {
        let Some(g) = connector_geometry(doc, cid) else { continue };
        let changed = doc.get(cid).is_some_and(|n| {
            let mut probe = n.clone();
            g.apply(&mut probe);
            probe != *n
        });
        if changed {
            if let Some(n) = ed.node(doc, cid) {
                g.apply(n);
            }
        }
    }
}

fn is_connector(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Connector(_))
}

/// Wraps `cmd` so that connectors also follow what instances and variables changed, in the same undo step.
pub(crate) fn with_routes(doc: &mut Document, cmd: Command) -> Command {
    fn layers(cmd: &Command, out: &mut Vec<NodeId>) {
        match cmd {
            Command::Update { node } => out.push(node.id),
            Command::Insert { nodes, .. } | Command::InsertPage { nodes, .. } => out.extend(nodes.iter().map(|n| n.id)),
            Command::Reparent { id, .. } => out.push(*id),
            Command::Batch(all) => all.iter().for_each(|c| layers(c, out)),
            _ => {}
        }
    }
    fn adds_connector(cmd: &Command) -> bool {
        match cmd {
            Command::Update { node } => is_connector(node),
            Command::Insert { nodes, .. } | Command::InsertPage { nodes, .. } => nodes.iter().any(is_connector),
            Command::Batch(all) => all.iter().any(adds_connector),
            _ => false,
        }
    }
    if !doc.nodes.values().any(is_connector) && !adds_connector(&cmd) {
        return cmd;
    }
    let mut ids = Vec::new();
    layers(&cmd, &mut ids);
    let Ok(inverse) = cmd.clone().apply(doc) else { return cmd };
    let mut ed = Edit::new();
    let mut all = connectors_attached_to_tree(doc, &ids);
    let joins = |n: &Node| matches!(&n.kind, NodeKind::Connector(c) if c.start.node.is_some() || c.end.node.is_some());
    all.extend(ids.into_iter().filter(|id| doc.get(*id).is_some_and(joins)));
    route(doc, &mut ed, all);
    let updates = ed.updates(doc);
    ed.revert(doc);
    let _ = inverse.apply(doc);
    if updates.is_empty() {
        return cmd;
    }
    Command::Batch(std::iter::once(cmd).chain(updates).collect())
}

/// Connectors with an end on one of `nodes` or on a node inside one of them.
pub fn connectors_attached_to_tree(doc: &Document, nodes: &[NodeId]) -> Vec<NodeId> {
    let mut all = nodes.to_vec();
    for n in nodes {
        if doc.get(*n).is_some_and(|k| !k.children.is_empty()) {
            doc.walk(*n, |k, _| all.push(k.id));
        }
    }
    all.sort();
    all.dedup();
    connectors_attached_to(doc, &all)
}
