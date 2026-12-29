use crate::edit::Edit;
use crate::layout;
use vds_doc::*;
use std::collections::HashSet;
pub fn changed_variables(doc: &Document, store: &VariableStore, removed: &[String]) -> HashSet<String> {
    let mut changed: HashSet<String> = store.variables.iter().filter(|(id, v)| doc.variables.get(*id) != Some(v)).map(|(id, _)| id.clone()).collect();
    for (cid, c) in &store.collections {
        if doc.variable_collections.get(cid).is_some_and(|old| old.modes != c.modes || old.default_mode != c.default_mode) {
            changed.extend(c.variables.iter().cloned());
        }
    }
    loop {
        let more: Vec<String> = store
            .variables
            .iter()
            .filter(|(id, v)| !changed.contains(*id) && v.values.values().any(|x| matches!(x, VariableValue::Alias(a) if changed.contains(a))))
            .map(|(id, _)| id.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        changed.extend(more);
    }
    changed.retain(|id| !removed.contains(id));
    changed
}

/// Nodes with a binding to one of `vars`.
pub fn bound_nodes(doc: &Document, vars: &HashSet<String>) -> Vec<NodeId> {
    if vars.is_empty() {
        return vec![];
    }
    doc.nodes.values().filter(|n| n.variables.bindings.values().any(|v| vars.contains(v))).map(|n| n.id).collect()
}

/// Writes the new values of `vars` into the bound properties of `nodes` (which are already
/// resolved against the new store in `doc`), re-fits auto-sized text and re-runs auto layout.
pub fn reflow_bound(doc: &mut Document, vars: &HashSet<String>, nodes: &[NodeId]) {
    for id in nodes {
        let binds: Vec<(String, String)> = match doc.get(*id) {
            Some(n) => n.variables.bindings.iter().filter(|(_, v)| vars.contains(*v)).map(|(k, v)| (k.clone(), v.clone())).collect(),
            None => continue,
        };
        for (key, var) in binds {
            if let Some(val) = doc.resolve_variable(*id, &var) {
                if let Some(n) = doc.get_mut(*id) {
                    set_bound_property(n, &key, &val);
                }
            }
        }
        let fitted = doc.get(*id).and_then(|n| match &resolve_node(doc, n).kind {
            NodeKind::Text(t) => Some(layout::fit_text(t, n.size)),
            _ => None,
        });
        if let (Some(size), Some(n)) = (fitted, doc.get_mut(*id)) {
            n.size = size;
        }
    }
    let mut ed = crate::edit::Edit::new();
    for id in nodes {
        layout::relayout_around(doc, &mut ed, *id);
    }
}

fn is_same(a: &VariableValue, b: &VariableValue) -> bool {
    match (a, b) {
        (VariableValue::Number(a), VariableValue::Number(b)) => (a - b).abs() <= 1e-4 * b.abs().max(1.0),
        _ => a == b,
    }
}

/// Whether the width (`across`) or height of a layer is a number of its own, and not
/// the result of its text, its content or the layout around it.
pub fn has_own_size(doc: &Document, n: &Node, across: bool) -> bool {
    let along = |al: &AutoLayout| (al.direction == LayoutDirection::Horizontal) == across;
    let by_kind = match &n.kind {
        NodeKind::Page { .. } | NodeKind::Group | NodeKind::BooleanOp(_) => false,
        NodeKind::Line => across,
        NodeKind::Text(t) => match t.auto_resize {
            TextAutoResize::WidthAndHeight => false,
            TextAutoResize::Height => across,
            _ => true,
        },
        k => match k.frame_props().and_then(|f| f.auto_layout) {
            Some(al) => (if along(&al) { al.primary_sizing } else { al.counter_sizing }) != Sizing::Hug,
            None => true,
        },
    };
    let around = n.parent.and_then(|p| doc.get(p)).and_then(|p| p.kind.frame_props()).and_then(|f| f.auto_layout).filter(|_| !n.layout_child.absolute);
    let fills = around.is_some_and(|al| {
        let sizing = if across { n.layout_child.horizontal } else { n.layout_child.vertical };
        sizing == Sizing::Fill || (along(&al) && n.layout_child.grow > 0.0)
    });
    by_kind && !fills
}

fn can_hold(doc: &Document, n: &Node, key: &str) -> bool {
    match key {
        "width" => has_own_size(doc, n, true),
        "height" => has_own_size(doc, n, false),
        _ => has_property(n, key),
    }
}

/// Ends the bindings of properties that were changed by hand, so that the change stays.
/// Paints that only moved in their list take their binding along.
pub(crate) fn release_edited(doc: &mut Document, ed: &mut Edit) {
    let mut changed = Vec::new();
    for (id, old) in ed.originals() {
        if old.variables.bindings.is_empty() {
            continue;
        }
        let Some(n) = doc.get(*id) else { continue };
        let in_flow = n.parent.and_then(|p| doc.get(p)).and_then(|p| p.kind.frame_props()).is_some_and(|f| f.auto_layout.is_some());
        let mut bindings = n.variables.bindings.clone();
        for (key, var) in &old.variables.bindings {
            if n.variables.bindings.get(key) != Some(var) {
                continue;
            }
            let (was, now) = (stored_property(old, key), stored_property(n, key));
            let size = *key == "width" || *key == "height";
            if was == now && (!size || can_hold(doc, n, key)) {
                continue;
            }
            // Constraints moved an edge of it, and the variable sets the size again.
            if size && ed.sized(*id)[usize::from(*key == "height")] && !in_flow && can_hold(doc, n, key) {
                continue;
            }
            let wanted = doc.resolve_variable(*id, var).and_then(|v| stored_value(key, &v));
            if wanted.zip(now).is_some_and(|(a, b)| is_same(&a, &b)) && can_hold(doc, n, key) {
                continue;
            }
            bindings.remove(key);
            if let Some(moved) = moved_paint(old, n, key).filter(|k| !old.variables.bindings.contains_key(k) || moved_paint(old, n, k).is_some()) {
                bindings.insert(moved, var.clone());
            }
        }
        if bindings != n.variables.bindings {
            changed.push((*id, bindings));
        }
    }
    for (id, bindings) in changed {
        if let Some(n) = ed.node(doc, id) {
            n.variables.bindings = bindings;
        }
    }
}

/// Where the paint that `key` names is now, if it is still in its list.
fn moved_paint(old: &Node, new: &Node, key: &str) -> Option<String> {
    fn paints<'a>(n: &'a Node, list: &str) -> &'a [Paint] {
        match (&n.kind, list) {
            (_, "strokes") => &n.stroke.paints,
            (NodeKind::Text(t), _) => &t.style.fills,
            _ => &n.fills,
        }
    }
    let (list, at) = key.split_once('/')?;
    let (before, after) = (paints(old, list), paints(new, list));
    let at: usize = at.parse().ok()?;
    let paint = before.get(at)?;
    // Equal paints cannot be told apart.
    let once = |all: &[Paint]| all.iter().filter(|p| *p == paint).count() == 1;
    let to = after.iter().position(|p| p == paint).filter(|to| *to != at && once(before) && once(after))?;
    Some(format!("{list}/{to}"))
}

/// Bound properties that do not have the value of their variable, outer layers first.
fn stale(doc: &Document) -> Vec<(NodeId, Vec<(String, VariableValue)>)> {
    let mut out = Vec::new();
    for n in doc.nodes.values().filter(|n| !n.variables.bindings.is_empty()) {
        let off = |(key, var): (&String, &String)| {
            if !can_hold(doc, n, key) {
                return None;
            }
            let value = doc.resolve_variable(n.id, var)?;
            let wanted = stored_value(key, &value)?;
            let same = stored_property(n, key).is_some_and(|now| is_same(&wanted, &now));
            (!same).then(|| (key.clone(), value))
        };
        let values: Vec<_> = n.variables.bindings.iter().filter_map(off).collect();
        if !values.is_empty() {
            let depth = std::iter::successors(n.parent, |p| doc.get(*p).and_then(|n| n.parent)).count();
            out.push((depth, n.id, values));
        }
    }
    out.sort_by_key(|(depth, id, _)| (*depth, *id));
    out.into_iter().map(|(_, id, values)| (id, values)).collect()
}

/// Gives every bound property the value of its variable and lays out what follows from it.
/// The document then holds what is drawn, so that hit tests, handles and exports agree.
pub fn settle(doc: &mut Document, ed: &mut Edit) {
    if doc.variables.is_empty() {
        return;
    }
    // A width can change what a layout around it gives to another bound layer.
    for _ in 0..4 {
        let todo = stale(doc);
        if todo.is_empty() {
            return;
        }
        let mut moved = Vec::new();
        for (id, values) in todo {
            let mut size = doc.get(id).map_or(Vec2::ZERO, |n| n.size);
            let mut flows = false;
            for (key, value) in &values {
                let number = stored_value(key, value);
                match (key.as_str(), number) {
                    ("width", Some(VariableValue::Number(x))) => size.x = x,
                    ("height", Some(VariableValue::Number(x))) => size.y = x,
                    _ => {
                        if let Some(n) = ed.node(doc, id) {
                            set_bound_property(n, key, value);
                            flows |= !matches!(
                                binding_field(key, &n.kind),
                                Some(OverrideField::Fills | OverrideField::Opacity | OverrideField::CornerRadii)
                            ) && !key.contains('/');
                        }
                    }
                }
            }
            let Some(n) = doc.get(id) else { continue };
            if size != n.size {
                let transform = n.transform;
                crate::resize::apply_resize(doc, ed, id, size, transform, false);
                flows = true;
            }
            let fitted = doc.get(id).and_then(|n| match &n.kind {
                NodeKind::Text(t) if flows => Some(layout::fit_text(t, n.size)).filter(|s| *s != n.size),
                _ => None,
            });
            if let (Some(size), Some(n)) = (fitted, ed.node(doc, id)) {
                n.size = size;
            }
            if flows {
                moved.push(id);
            }
        }
        let mut done = HashSet::new();
        for id in moved.into_iter().rev() {
            let Some(n) = doc.get(id) else { continue };
            // One pass over a container places all the simple layers in it.
            if n.kind.is_container() || n.parent.is_none_or(|p| done.insert(p)) {
                layout::relayout_around(doc, ed, id);
            }
        }
    }
}

/// Wraps `cmd` so that bound layers get the values of their variables in the same undo step.
pub(crate) fn with_settled(doc: &mut Document, cmd: Command) -> Command {
    fn sets(cmd: &Command) -> bool {
        match cmd {
            Command::SetVariables { variables, .. } => !variables.is_empty(),
            Command::Batch(all) => all.iter().any(sets),
            _ => false,
        }
    }
    if doc.variables.is_empty() && !sets(&cmd) {
        return cmd;
    }
    let Ok(inverse) = cmd.clone().apply(doc) else { return cmd };
    let mut inverses = vec![inverse];
    let mut all = vec![cmd];
    // Instances take the new values of their main component, and then those of their own mode.
    for _ in 0..8 {
        let mut ed = Edit::new();
        settle(doc, &mut ed);
        let updates = ed.updates(doc);
        ed.revert(doc);
        if updates.is_empty() {
            break;
        }
        let more = crate::components::with_sync(doc, Command::Batch(updates));
        let Ok(inverse) = more.clone().apply(doc) else { break };
        inverses.push(inverse);
        all.push(more);
    }
    for inverse in inverses.into_iter().rev() {
        let _ = inverse.apply(doc);
    }
    if all.len() == 1 { all.remove(0) } else { Command::Batch(all) }
}
