//! Two people who add something to the same file get the same new id. Theirs gets another one here,
//! so that both stay.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use vds_doc::{CommentThread, Document, Node, NodeId, NodeKind, PropKind, PropValue, Rare};

use crate::ops::prototype::map_targets;

/// Gives what `theirs` added a new id where `ours` added something else under the same one.
pub(super) fn part(base: &Document, ours: &Document, theirs: &mut Document) {
    part_layers(base, ours, theirs);
    part_styles(base, ours, theirs);
    part_variables(base, ours, theirs);
    part_comments(base, ours, theirs);
}

fn part_layers(base: &Document, ours: &Document, theirs: &mut Document) {
    let added = |id: &NodeId| !base.nodes.contains_key(id);
    let mut new: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    let library = match (base.library_page, ours.library_page, theirs.library_page) {
        // Each file has at most one page for copies from libraries.
        (None, Some(o), Some(t)) => Some((t, o)),
        _ => None,
    };
    let mut next = [base, ours, theirs].iter().map(|d| last_id(d)).max().unwrap_or(0);
    let mut fresh = || {
        next += 1;
        NodeId(next)
    };
    let mut clash: Vec<NodeId> = theirs
        .nodes
        .iter()
        .filter(|(id, n)| added(id) && ours.nodes.get(id).is_some_and(|o| o != *n) && library.is_none_or(|(t, o)| t != **id || t != o))
        .map(|(id, _)| *id)
        .collect();
    while let Some(id) = clash.pop() {
        if new.contains_key(&id) || library.is_some_and(|(t, _)| t == id) {
            continue;
        }
        new.insert(id, fresh());
        clash.extend(theirs.nodes[&id].children.iter().filter(|c| added(c) && theirs.nodes.contains_key(c)));
    }
    if let Some((t, o)) = library.filter(|(t, o)| t != o) {
        new.insert(t, o);
    }
    if !new.is_empty() {
        map_layers(theirs, &|id| new.get(&id).copied().unwrap_or(id));
    }
}

/// The largest id that is in use anywhere.
pub(super) fn last_id(doc: &Document) -> u64 {
    let mut probe = doc.clone_without_images();
    probe.try_alloc_id().map_or(0, |id| id.0 - 1)
}

/// Gives layers other ids, everywhere they are named.
fn map_layers(doc: &mut Document, to: &dyn Fn(NodeId) -> NodeId) {
    let nodes = std::mem::take(&mut doc.nodes);
    doc.nodes = nodes
        .into_iter()
        .map(|(id, mut n)| {
            map_node(&mut n, to);
            (to(id), n)
        })
        .collect();
    let map = |id: &mut NodeId| *id = to(*id);
    doc.pages.iter_mut().for_each(map);
    doc.flows.iter_mut().for_each(|f| {
        map(&mut f.page);
        map(&mut f.start);
    });
    doc.guides = std::mem::take(&mut doc.guides).into_iter().map(|(page, all)| (to(page), all)).collect();
    doc.guides.values_mut().flatten().filter_map(|g| g.frame.as_mut()).for_each(map);
    doc.timelines = std::mem::take(&mut doc.timelines).into_iter().map(|(page, t)| (to(page), t)).collect();
    for t in &mut doc.comments {
        map(&mut t.anchor.page);
        t.anchor.node.iter_mut().for_each(map);
    }
    doc.library_page.iter_mut().for_each(map);
    doc.library.external.values_mut().filter_map(|e| e.node.as_mut()).for_each(map);
    doc.site.icon.iter_mut().for_each(map);
    if let Some(v) = &mut doc.board_session.vote {
        v.votes = std::mem::take(&mut v.votes).into_iter().map(|(id, votes)| (to(id), votes)).collect();
    }
}

fn map_node(n: &mut Node, to: &dyn Fn(NodeId) -> NodeId) {
    let map = |id: &mut NodeId| *id = to(*id);
    map(&mut n.id);
    n.parent.iter_mut().for_each(map);
    n.children.iter_mut().for_each(map);
    if !n.prototype.is_unused() {
        map_targets(&mut n.prototype, to);
    }
    if let Some(s) = &mut n.site {
        s.map_layers(|id| Some(to(id)));
    }
    if let NodeKind::Instance { component: Some(c), .. } = &mut n.kind {
        map(c);
    }
    if let NodeKind::Connector(c) = &mut n.kind {
        [&mut c.start, &mut c.end].into_iter().filter_map(|e| e.node.as_mut()).for_each(map);
    }
    if Rare::is_unused(&n.component) {
        return;
    }
    n.component.source.iter_mut().for_each(map);
    let swap = |v: &mut PropValue| {
        if let PropValue::Instance(id) = v {
            map(id);
        }
    };
    n.component.values.values_mut().for_each(swap);
    for p in &mut n.component.props {
        swap(&mut p.default);
        if let PropKind::InstanceSwap { preferred } = &mut p.kind {
            preferred.iter_mut().for_each(map);
        }
    }
}

fn free(taken: &dyn Fn(&str) -> bool, base: &str) -> String {
    (2..).map(|n| format!("{base}.{n}")).find(|key| !taken(key)).unwrap_or_default()
}

fn part_styles(base: &Document, ours: &Document, theirs: &mut Document) {
    let name = |d: &Document, key: &str| d.style_meta.get(key).map_or_else(|| key.to_string(), |m| m.name.clone());
    let clash: Vec<String> =
        theirs.styles.keys().filter(|k| !base.styles.contains_key(*k) && ours.styles.contains_key(*k) && name(ours, k) != name(theirs, k)).cloned().collect();
    for key in clash {
        let to = free(&|k| [base, ours, theirs].iter().any(|d| d.styles.contains_key(k)), &key);
        if let Some(style) = theirs.styles.remove(&key) {
            theirs.styles.insert(to.clone(), style);
        }
        if let Some(meta) = theirs.style_meta.remove(&key) {
            theirs.style_meta.insert(to.clone(), meta);
        }
        theirs.library.external.values_mut().filter(|e| e.local_key.as_ref() == Some(&key)).for_each(|e| e.local_key = Some(to.clone()));
        let users: Vec<NodeId> = theirs.nodes.values().filter(|n| n.style_refs.iter().any(|(_, k)| *k == key)).map(|n| n.id).collect();
        for id in users {
            let Some(n) = theirs.nodes.get_mut(&id) else { continue };
            let fields: Vec<String> = n.style_refs.iter().filter(|(_, k)| **k == key).map(|(f, _)| f.clone()).collect();
            for f in fields {
                n.style_refs.insert(f, to.clone());
            }
        }
    }
}

fn part_variables(base: &Document, ours: &Document, theirs: &mut Document) {
    let mut new: BTreeMap<String, String> = BTreeMap::new();
    let in_use: BTreeSet<&str> = [base, ours, theirs]
        .into_iter()
        .flat_map(|d| {
            let modes = d.variable_collections.values().flat_map(|c| &c.modes).map(|m| m.id.as_str());
            d.variables.keys().chain(d.variable_collections.keys()).map(String::as_str).chain(modes)
        })
        .collect();
    let mut rename = |id: &String| {
        let to = free(&|k| in_use.contains(k), id);
        new.insert(id.clone(), to);
    };
    for (id, v) in &theirs.variables {
        if !base.variables.contains_key(id) && ours.variables.get(id).is_some_and(|o| o.name != v.name || o.collection != v.collection || o.kind != v.kind) {
            rename(id);
        }
    }
    for (id, c) in &theirs.variable_collections {
        let was = base.variable_collections.get(id);
        let Some(o) = ours.variable_collections.get(id) else { continue };
        if was.is_none() && o.name != c.name {
            rename(id);
        }
        for m in &c.modes {
            let known = was.is_some_and(|b| b.modes.iter().any(|x| x.id == m.id));
            if !known && o.modes.iter().any(|x| x.id == m.id && x.name != m.name) {
                rename(&m.id);
            }
        }
    }
    if new.is_empty() {
        return;
    }
    for v in theirs.variables.values_mut() {
        swap_words(v, &new);
    }
    for c in theirs.variable_collections.values_mut() {
        swap_words(c, &new);
    }
    let to = |id: String| new.get(&id).cloned().unwrap_or(id);
    theirs.variables = std::mem::take(&mut theirs.variables).into_iter().map(|(id, v)| (to(id), v)).collect();
    theirs.variable_collections = std::mem::take(&mut theirs.variable_collections).into_iter().map(|(id, c)| (to(id), c)).collect();
    theirs.library.external.values_mut().for_each(|e| e.local_key = e.local_key.take().map(to));
    let users: Vec<NodeId> = theirs.nodes.values().filter(|n| !n.variables.is_empty() || !n.prototype.is_empty()).map(|n| n.id).collect();
    for id in users {
        let Some(n) = theirs.nodes.get_mut(&id) else { continue };
        if !n.variables.is_empty() {
            swap_words(&mut n.variables, &new);
        }
        if !n.prototype.is_empty() {
            swap_words(&mut n.prototype, &new);
        }
    }
}

/// Replaces ids wherever they stand in a value, as a text or as a key.
fn swap_words<T: serde::Serialize + serde::de::DeserializeOwned>(part: &mut T, new: &BTreeMap<String, String>) {
    fn walk(v: &mut Value, new: &BTreeMap<String, String>) {
        match v {
            Value::String(s) => {
                if let Some(to) = new.get(s) {
                    s.clone_from(to);
                }
            }
            Value::Array(all) => all.iter_mut().for_each(|v| walk(v, new)),
            Value::Object(fields) => {
                let old = std::mem::take(fields);
                for (key, mut v) in old {
                    if !matches!(key.as_str(), "name" | "description") {
                        walk(&mut v, new);
                    }
                    fields.insert(new.get(&key).cloned().unwrap_or(key), v);
                }
            }
            _ => {}
        }
    }
    let Ok(mut value) = serde_json::to_value(&*part) else { return };
    walk(&mut value, new);
    if let Ok(changed) = serde_json::from_value(value) {
        *part = changed;
    }
}

fn part_comments(base: &Document, ours: &Document, theirs: &mut Document) {
    let find = |d: &Document, id: &str| d.comments.iter().find(|t| t.id == id).cloned();
    let first = |t: &CommentThread| t.messages.first().map(|m| (m.author.clone(), m.created.clone(), m.text.clone()));
    let mut in_use: BTreeSet<String> = [base, ours, &*theirs].iter().flat_map(|d| d.comments.iter().map(|t| t.id.clone())).collect();
    for t in &mut theirs.comments {
        let was = find(base, &t.id);
        let Some(o) = find(ours, &t.id) else { continue };
        if was.is_none() && first(&o) != first(t) {
            let to = free(&|k| in_use.contains(k), &t.id);
            in_use.insert(to.clone());
            for (i, m) in t.messages.iter_mut().enumerate() {
                m.id = format!("{to}-{}", i + 1);
            }
            t.id = to;
            continue;
        }
        let mut ids: BTreeSet<String> = was.iter().chain([&o]).flat_map(|t| &t.messages).chain(&t.messages).map(|m| m.id.clone()).collect();
        for m in &mut t.messages {
            let old = was.as_ref().is_some_and(|w| w.messages.iter().any(|x| x.id == m.id));
            if !old && o.messages.iter().any(|x| x.id == m.id && x != m) {
                m.id = free(&|k| ids.contains(k), &m.id);
                ids.insert(m.id.clone());
            }
        }
    }
}
