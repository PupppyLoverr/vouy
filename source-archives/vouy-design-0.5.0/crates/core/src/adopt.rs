//! Puts the changes of a copy into a document that was changed in the meantime as well.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde_json::{Map, Value};
use vds_doc::{Document, LayoutDirection, Node, NodeId, NodeKind, Sizing, TextAutoResize};
use vds_engine::edit::Edit;
use vds_engine::layout;

use crate::file;

/// Something that was changed on both sides in different ways.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// Names it when the other side should win.
    pub key: String,
    pub name: String,
    pub layer: Option<NodeId>,
    pub kind: Clash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    BothChanged,
    /// Removed in the document and changed in the copy.
    RemovedHere,
    /// Changed in the document and removed in the copy.
    RemovedThere,
}

#[derive(Clone, Debug)]
pub struct Merged {
    pub doc: Document,
    pub conflicts: Vec<Conflict>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    New,
    Changed,
    Removed,
}

/// The layers and pages that differ between a document and its changed copy.
pub fn changes(base: &Document, copy: &Document) -> Vec<(NodeId, Touch)> {
    let mut out = Vec::new();
    for (id, n) in &copy.nodes {
        match base.nodes.get(id) {
            None => out.push((*id, Touch::New)),
            Some(old) if !same(old, n) || reordered(&old.children, &n.children) => out.push((*id, Touch::Changed)),
            _ => {}
        }
    }
    out.extend(base.nodes.keys().filter(|id| !copy.nodes.contains_key(id)).map(|id| (*id, Touch::Removed)));
    out
}

/// Whether anything else than layers differs, such as variables, styles or guides.
pub fn others_differ(base: &Document, copy: &Document) -> bool {
    match (shell(base), shell(copy)) {
        (Ok(a), Ok(b)) => a != b || base.pages != copy.pages,
        _ => true,
    }
}

/// A layer that was changed although `free` does not hold for it or a layer around it. What a layout
/// works out by itself does not count. Pages count when layers were added to or taken from them.
pub fn beyond(base: &Document, copy: &Document, free: &dyn Fn(NodeId) -> bool) -> Option<NodeId> {
    let inside = |doc: &Document, id: NodeId| {
        let mut at = Some(id);
        let mut left = file::MAX_DEPTH + 2;
        while let Some(id) = at.filter(|_| left > 0) {
            if free(id) {
                return true;
            }
            at = doc.get(id).and_then(|n| n.parent);
            left -= 1;
        }
        false
    };
    changes(base, copy).into_iter().find_map(|(id, touch)| {
        let ok = match touch {
            Touch::New => inside(copy, id),
            Touch::Removed => inside(base, id),
            Touch::Changed => {
                let (old, new) = (&base.nodes[&id], &copy.nodes[&id]);
                (inside(base, id) && inside(copy, id)) || (old.children == new.children && settled(copy, old, new))
            }
        };
        (!ok).then_some(id)
    })
}

/// Everything about a layer but its list of children.
fn same(a: &Node, b: &Node) -> bool {
    if std::ptr::eq(a, b) || a == b {
        return true;
    }
    a.children != b.children && {
        let mut a = a.clone();
        a.children.clone_from(&b.children);
        a == *b
    }
}

/// Whether the place or size is all that differs, and an auto layout or the text works it out.
fn settled(doc: &Document, a: &Node, b: &Node) -> bool {
    let auto = |n: &Node| n.kind.frame_props().and_then(|f| f.auto_layout);
    let around = b.parent.and_then(|p| doc.get(p)).and_then(auto).filter(|_| !b.layout_child.absolute);
    let (child, own) = (&b.layout_child, auto(b));
    let grows = |along: LayoutDirection| child.grow > 0. && around.is_some_and(|l| l.direction == along);
    let hugs = |along: LayoutDirection| own.is_some_and(|l| (if l.direction == along { l.primary_sizing } else { l.counter_sizing }) != Sizing::Fixed);
    let text = b.kind.any_text().map(|t| t.auto_resize);
    let wide = (around.is_some() && child.horizontal != Sizing::Fixed)
        || grows(LayoutDirection::Horizontal)
        || hugs(LayoutDirection::Horizontal)
        || text == Some(TextAutoResize::WidthAndHeight);
    let high = (around.is_some() && child.vertical != Sizing::Fixed)
        || grows(LayoutDirection::Vertical)
        || hugs(LayoutDirection::Vertical)
        || matches!(text, Some(TextAutoResize::WidthAndHeight | TextAutoResize::Height));
    let mut a = a.clone();
    if wide {
        a.size.x = b.size.x;
    }
    if high {
        a.size.y = b.size.y;
    }
    if around.is_some() {
        a.transform = b.transform;
    }
    same(&a, b)
}

/// `n` with the place and size that the layout of the other side worked out.
fn with_place(n: &Node, old: &Node, other: &Node) -> Node {
    let mut n = n.clone();
    if n.size.x == old.size.x {
        n.size.x = other.size.x;
    }
    if n.size.y == old.size.y {
        n.size.y = other.size.y;
    }
    if n.transform == old.transform {
        n.transform = other.transform;
    }
    n
}

fn reordered(a: &[NodeId], b: &[NodeId]) -> bool {
    let (in_a, in_b): (HashSet<_>, HashSet<_>) = (a.iter().collect(), b.iter().collect());
    !a.iter().filter(|id| in_b.contains(id)).eq(b.iter().filter(|id| in_a.contains(id)))
}

fn topmost(doc: &Document, id: NodeId, gone: impl Fn(NodeId) -> bool) -> NodeId {
    let mut top = id;
    for _ in 0..=file::MAX_DEPTH {
        match doc.get(top).and_then(|n| n.parent).filter(|p| gone(*p)) {
            Some(p) => top = p,
            None => break,
        }
    }
    top
}

/// One order for `members` out of three lists: that of `mine`, unless only the copy has another one.
fn order(base: &[NodeId], mine: &[NodeId], theirs: &[NodeId], members: &BTreeSet<NodeId>) -> Vec<NodeId> {
    let (first, second) = if !reordered(base, mine) && reordered(mine, theirs) { (theirs, mine) } else { (mine, theirs) };
    let mut out: Vec<NodeId> = first.iter().copied().filter(|id| members.contains(id)).collect();
    let mut there: HashSet<NodeId> = out.iter().copied().collect();
    let known: HashSet<NodeId> = second.iter().copied().collect();
    let mut last: Option<NodeId> = None;
    for id in second.iter().copied().filter(|id| members.contains(id)) {
        if there.insert(id) {
            let mut at = last.and_then(|l| out.iter().position(|o| *o == l)).map_or(0, |i| i + 1);
            // Behind what the other side added at the same place.
            while out.get(at).is_some_and(|o| !known.contains(o)) {
                at += 1;
            }
            out.insert(at, id);
        }
        last = Some(id);
    }
    out.extend(members.iter().copied().filter(|id| !there.contains(id)));
    out
}

/// `base` is what the copy was made from. Where both sides changed the same thing, `mine` stays,
/// except for the keys in `take`.
pub fn merge(base: &Document, mine: &Document, copy: &Document, take: &BTreeSet<String>) -> Result<Merged, String> {
    let mut conflicts = Vec::new();
    let mut nodes: BTreeMap<NodeId, Node> = BTreeMap::new();
    let mut mixed = BTreeSet::new();
    let key = |id: NodeId| format!("layer:{}", id.0);
    let clash = |id: NodeId, n: &Node, kind| Conflict { key: format!("layer:{}", id.0), name: n.name.clone(), layer: Some(id), kind };

    // Layers that one side removed go together with what they hold, or stay with all of it.
    let removed_there = |id: NodeId| base.nodes.contains_key(&id) && !copy.nodes.contains_key(&id);
    let removed_here = |id: NodeId| base.nodes.contains_key(&id) && !mine.nodes.contains_key(&id);
    let mut dropped: BTreeSet<NodeId> = BTreeSet::new();
    for (tree, gone, here) in [(mine, &removed_there as &dyn Fn(NodeId) -> bool, true), (copy, &removed_here, false)] {
        let tops: BTreeSet<NodeId> = tree.nodes.keys().copied().filter(|id| gone(*id)).map(|id| topmost(tree, id, gone)).collect();
        for top in tops {
            let mut all = Vec::new();
            tree.walk(top, |n, _| all.push(n.id));
            let touched = all.iter().any(|id| {
                let now = &tree.nodes[id];
                base.nodes.get(id).is_none_or(|old| !same(old, now) && !settled(tree, old, now))
            });
            let wanted = take.contains(&key(top));
            if touched {
                conflicts.push(clash(top, &tree.nodes[&top], if here { Clash::RemovedThere } else { Clash::RemovedHere }));
            }
            // What was removed goes, unless the other side changed it and wins.
            if !touched || here == wanted {
                dropped.extend(all);
            }
        }
    }

    let all: BTreeSet<NodeId> = mine.nodes.keys().chain(copy.nodes.keys()).copied().collect();
    for id in all {
        let node = match (base.nodes.get(&id), mine.nodes.get(&id), copy.nodes.get(&id)) {
            (Some(old), Some(m), Some(c)) => {
                let here = !same(old, m);
                if same(m, c) || same(old, c) {
                    m.clone()
                } else if !here {
                    c.clone()
                } else if settled(mine, old, m) {
                    mixed.insert(id);
                    with_place(c, old, m)
                } else if settled(copy, old, c) {
                    mixed.insert(id);
                    with_place(m, old, c)
                } else {
                    conflicts.push(clash(id, m, Clash::BothChanged));
                    if take.contains(&key(id)) { c.clone() } else { m.clone() }
                }
            }
            (None, Some(m), Some(c)) if same(m, c) => m.clone(),
            // A proposal that was accepted before and is finished again.
            (None, Some(m), Some(c)) => {
                conflicts.push(clash(id, m, Clash::BothChanged));
                if take.contains(&key(id)) { c.clone() } else { m.clone() }
            }
            (_, Some(n), None) | (_, None, Some(n)) if !dropped.contains(&id) => n.clone(),
            _ => continue,
        };
        nodes.insert(id, node);
    }

    // A layer can only be in a parent that is still there.
    for _ in 0..=file::MAX_DEPTH {
        let lost: Vec<NodeId> = nodes.iter().filter(|(_, n)| n.parent.is_some_and(|p| !nodes.contains_key(&p))).map(|(id, _)| *id).collect();
        if lost.is_empty() {
            break;
        }
        for id in lost {
            let other = [mine, copy].into_iter().filter_map(|d| d.nodes.get(&id)).find(|n| n.parent.is_some_and(|p| nodes.contains_key(&p)));
            match other {
                Some(n) => nodes.insert(id, n.clone()),
                None => nodes.remove(&id),
            };
        }
    }

    let mut members: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
    for (id, n) in &nodes {
        if let Some(p) = n.parent {
            members.entry(p).or_default().insert(*id);
        }
    }
    // Containers with layers from both sides need a new layout.
    let differs = |side: &Document, id: &NodeId| side.nodes.get(id).is_none_or(|n| !same(n, &nodes[id]));
    mixed.extend(members.iter().filter(|(_, m)| m.iter().any(|id| differs(mine, id)) && m.iter().any(|id| differs(copy, id))).map(|(p, _)| *p));
    let none = BTreeSet::new();
    let list = |d: &Document, id: &NodeId| d.nodes.get(id).map(|n| n.children.clone()).unwrap_or_default();
    for (id, n) in &mut nodes {
        n.children = order(&list(base, id), &list(mine, id), &list(copy, id), members.get(id).unwrap_or(&none));
        if n.children != list(copy, id) && n.children != list(mine, id) {
            mixed.insert(*id);
        }
    }

    let mut doc = match (shell(base)?, shell(mine)?, shell(copy)?) {
        (b, _, c) if b == c => mine.clone(),
        (b, m, c) => {
            let whole = blend(Some(&b), Some(&m), Some(&c), "", take, &mut conflicts).ok_or("The settings of the file cannot be combined.")?;
            serde_json::from_value(whole).map_err(|e| format!("The settings of the file cannot be combined: {e}"))?
        }
    };
    let top: BTreeSet<NodeId> = nodes.iter().filter(|(_, n)| matches!(n.kind, NodeKind::Page { .. })).map(|(id, _)| *id).collect();
    doc.library_page = match (mine.library_page, copy.library_page) {
        (Some(a), Some(b)) if a != b => return Err("Both sides took components from a library for the first time.".into()),
        (a, b) => a.or(b).filter(|id| nodes.contains_key(id)),
    };
    let shown: BTreeSet<NodeId> = top.into_iter().filter(|id| Some(*id) != doc.library_page).collect();
    doc.pages = order(&base.pages, &mine.pages, &copy.pages, &shown);
    if doc.pages.is_empty() {
        return Err("No page would be left.".into());
    }
    doc.images = mine.images.iter().chain(&copy.images).map(|(k, v)| (k.clone(), v.clone())).collect();
    doc.nodes = Default::default();
    for (id, n) in nodes {
        doc.reserve_ids(id);
        doc.nodes.insert(id, n);
    }
    check_tree(&doc)?;
    // One side may use what the other one removed, such as a variable.
    file::repair(&mut doc)?;
    let mut ed = Edit::new();
    for id in mixed {
        if doc.get(id).is_some_and(|n| !matches!(n.kind, NodeKind::Page { .. })) {
            layout::relayout_around(&mut doc, &mut ed, id);
        }
    }
    file::validate(&doc)?;
    Ok(Merged { doc, conflicts })
}

/// Every layer hangs once below a page.
fn check_tree(doc: &Document) -> Result<(), String> {
    let mut open: Vec<NodeId> = doc.pages.iter().copied().chain(doc.library_page).collect();
    let mut seen = HashSet::new();
    while let Some(id) = open.pop() {
        if !seen.insert(id) {
            return Err("Layers were moved into each other on both sides.".into());
        }
        open.extend(&doc.nodes[&id].children);
    }
    if seen.len() == doc.nodes.len() { Ok(()) } else { Err("Layers were moved into each other on both sides.".into()) }
}

/// The document without its layers and pictures.
fn shell(doc: &Document) -> Result<Value, String> {
    let mut bare = doc.clone_without_images();
    bare.images.clear();
    bare.nodes = Default::default();
    bare.pages.clear();
    bare.library_page = None;
    let mut value = serde_json::to_value(&bare).map_err(|e| e.to_string())?;
    if let Some(fields) = value.as_object_mut() {
        fields.insert("next_id".into(), 0.into());
    }
    Ok(value)
}

/// The name of a list entry that stays the same when others come and go.
fn entry_key(v: &Value) -> Option<String> {
    if let Value::String(text) = v {
        return Some(text.clone());
    }
    ["id", "start"].iter().find_map(|k| v.get(k)).map(|v| v.as_str().map_or_else(|| v.to_string(), String::from))
}

fn keyed(list: Option<&Value>) -> Option<Vec<(String, &Value)>> {
    let list = list.and_then(Value::as_array)?;
    let out: Vec<(String, &Value)> = list.iter().map(|v| Some((entry_key(v)?, v))).collect::<Option<_>>()?;
    let names: HashSet<&String> = out.iter().map(|(k, _)| k).collect();
    (names.len() == out.len()).then_some(out)
}

fn blend(base: Option<&Value>, mine: Option<&Value>, copy: Option<&Value>, at: &str, take: &BTreeSet<String>, found: &mut Vec<Conflict>) -> Option<Value> {
    if mine == copy || base == copy {
        return mine.cloned();
    }
    if base == mine {
        return copy.cloned();
    }
    // Fields of the file, their entries, and entries with an id. Everything else is one value.
    let opens = |v: &Map<String, Value>| at.matches('/').count() < 2 || v.contains_key("id");
    if let (Some(Value::Object(m)), Some(Value::Object(c))) = (mine, copy)
        && opens(m)
        && opens(c)
    {
        let old = base.and_then(Value::as_object);
        let names: BTreeSet<&String> = m.keys().chain(c.keys()).collect();
        let mut out = Map::new();
        for k in names {
            if let Some(v) = blend(old.and_then(|o| o.get(k)), m.get(k), c.get(k), &format!("{at}/{k}"), take, found) {
                out.insert(k.clone(), v);
            }
        }
        return Some(out.into());
    }
    if let (Some(m), Some(c)) = (keyed(mine), keyed(copy)) {
        let old: BTreeMap<String, &Value> = keyed(base).unwrap_or_default().into_iter().collect();
        let theirs: BTreeMap<&String, &Value> = c.iter().map(|(k, v)| (k, *v)).collect();
        let here: HashSet<&String> = m.iter().map(|(k, _)| k).collect();
        let mut out: Vec<Value> = Vec::new();
        for (k, v) in &m {
            out.extend(blend(old.get(k).copied(), Some(v), theirs.get(k).copied(), &format!("{at}/{k}"), take, found));
        }
        for (k, v) in c.iter().filter(|(k, _)| !here.contains(k)) {
            out.extend(blend(old.get(k).copied(), None, Some(v), &format!("{at}/{k}"), take, found));
        }
        return Some(out.into());
    }
    let key = format!("file:{at}");
    let name = [mine, copy, base].into_iter().flatten().find_map(|v| v.get("name")?.as_str().map(String::from));
    let place = at.trim_start_matches('/').replace('_', " ");
    let kind = match (mine, copy) {
        (None, _) => Clash::RemovedHere,
        (_, None) => Clash::RemovedThere,
        _ => Clash::BothChanged,
    };
    let wanted = take.contains(&key);
    found.push(Conflict { key, name: name.unwrap_or(place), layer: None, kind });
    if wanted { copy.cloned() } else { mine.cloned() }
}
