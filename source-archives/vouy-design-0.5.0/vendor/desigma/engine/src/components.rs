use crate::edit::Edit;
use crate::layout::{self, Shape};
use std::collections::{BTreeMap, BTreeSet};
use vds_doc::*;
fn is_noop(c: &Command) -> bool {
    matches!(c, Command::Batch(v) if v.is_empty())
}

fn ids_of(doc: &Document, cmd: &Command, out: &mut Vec<NodeId>) {
    match cmd {
        Command::Insert { parent, nodes, .. } => {
            out.push(*parent);
            out.extend(nodes.iter().map(|n| n.id));
        }
        Command::Remove { id } => {
            out.push(*id);
            out.extend(doc.get(*id).and_then(|n| n.parent));
        }
        Command::Reparent { id, parent, .. } => {
            out.push(*id);
            out.push(*parent);
            out.extend(doc.get(*id).and_then(|n| n.parent));
        }
        Command::Update { node } => {
            out.push(node.id);
            out.extend(doc.get(node.id).and_then(|n| n.parent));
        }
        Command::SetNodeMotion { node, .. } => {
            out.push(*node);
            out.extend(doc.get(*node).and_then(|n| n.parent));
        }
        Command::Batch(v) => v.iter().for_each(|c| ids_of(doc, c, out)),
        Command::InsertPage { .. }
        | Command::RemovePage { .. }
        | Command::SetFlows { .. }
        | Command::SetVariables { .. }
        | Command::SetGuides { .. }
        | Command::SetName { .. }
        | Command::SetDocument { .. }
        | Command::SetPrototypeDevice { .. }
        | Command::SetSite { .. }
        | Command::SetBoardSession { .. }
        | Command::SetComments { .. }
        | Command::SetLibraryState { .. }
        | Command::SetTimeline { .. }
        | Command::SetStyles { .. } => {}
    }
}

/// The component (or set) whose instances must follow an edit to `id`.
fn owner_of(doc: &Document, id: NodeId) -> Option<NodeId> {
    match doc.get(id)?.kind {
        NodeKind::ComponentSet(_) => Some(id),
        _ => enclosing_component(doc, id),
    }
}

/// Flags the fields a user edit changed on nodes that mirror a main component,
/// so later syncs keep them.
pub fn record_overrides(doc: &Document, ed: &Edit, cmds: &mut [Command]) {
    for c in cmds.iter_mut() {
        let Command::Update { node } = c else { continue };
        if let Some(old) = ed.before(node.id) {
            record_node(doc, ed, old, node);
        }
    }
}

fn record_node(doc: &Document, ed: &Edit, old: &Node, node: &mut Node) {
    if !is_linked(node) || old.component.source != node.component.source {
        return;
    }
    let mut ov = record_override(old, node);
    let (was, now) = (&old.variables.bindings, &node.variables.bindings);
    for key in was.keys().chain(now.keys()).filter(|k| was.get(*k) != now.get(*k)) {
        // Bindings that end because their variable was deleted end in the main component too.
        // Only the value of another mode has to stay.
        let source = || node.component.source.and_then(|s| doc.get(s));
        if now.contains_key(key)
            || was.get(key).is_some_and(|v| doc.variables.contains_key(v))
            || source().is_some_and(|s| stored_property(s, key) != stored_property(node, key))
        {
            ov.extend(binding_field(key, &node.kind));
        }
    }
    // `claim_bound` made these the value of a property.
    for field in [OverrideField::Visible, OverrideField::Characters] {
        let holder = doc.get(holder_of(doc, node.id)).filter(|h| h.id != node.id);
        if node.component.bindings.get(&field).is_some_and(|p| holder.is_some_and(|h| h.component.values.contains_key(p))) {
            ov.remove(&field);
        }
    }
    if is_top_instance(node) {
        // Moving, hiding or locking an instance is not an override of its main.
        for f in [OverrideField::Transform, OverrideField::Visible, OverrideField::Locked] {
            ov.remove(&f);
        }
    } else {
        // What constraints and auto layout did to a layer is not a user override.
        let turn = |n: &Node| [n.transform.a, n.transform.b, n.transform.c, n.transform.d];
        let turned = turn(old) != turn(node);
        let sized = ed.sized(node.id);
        let parent = node.parent.and_then(|p| doc.get(p));
        let flow = parent.and_then(|p| p.kind.frame_props()).and_then(|f| f.auto_layout).filter(|_| !node.layout_child.absolute);
        if (ed.is_placed(node.id) || flow.is_some()) && !turned {
            ov.remove(&OverrideField::Transform);
        }
        let fitted = fitted_sides(node, flow);
        // A text that stops fitting its own words keeps the size these gave it.
        let main = mirrored(doc, node).map_or(node.size, |m| m.1);
        let holds = (!sized[0] && node.size.x != main.x) || (!sized[1] && node.size.y != main.y);
        let new_mode = (sized == [false; 2] || holds) && text_mode(old) != text_mode(node);
        if !new_mode && (old.size.x == node.size.x || sized[0] || fitted[0]) && (old.size.y == node.size.y || sized[1] || fitted[1]) {
            ov.remove(&OverrideField::Size);
        }
        // `claim_groups` looks after these.
        if layout::fits_children(&node.kind) || parent.is_some_and(|p| layout::fits_children(&p.kind)) {
            ov.remove(&OverrideField::Size);
            ov.remove(&OverrideField::Transform);
        }
    }
    node.component.overrides.extend(ov);
}

/// Whether the width and the height of a layer follow from its content or from the layout around it.
fn fitted_sides(n: &Node, flow: Option<AutoLayout>) -> [bool; 2] {
    let text = match &n.kind {
        NodeKind::Text(t) => [t.auto_resize == TextAutoResize::WidthAndHeight, matches!(t.auto_resize, TextAutoResize::WidthAndHeight | TextAutoResize::Height)],
        _ => [false; 2],
    };
    let Some(al) = flow else { return text };
    let grows = |along: LayoutDirection| n.layout_child.grow > 0.0 && al.direction == along;
    [
        text[0] || n.layout_child.horizontal == Sizing::Fill || grows(LayoutDirection::Horizontal),
        text[1] || n.layout_child.vertical == Sizing::Fill || grows(LayoutDirection::Vertical),
    ]
}

/// A layer bound to a property shows the value of that property. A change of it by hand sets
/// the value: for one instance when the layer is in an instance, else the default for all of them.
pub(crate) fn claim_bound(doc: &mut Document, ed: &mut Edit) {
    let mut changed = Vec::new();
    for id in ed.touched() {
        let (Some(n), Some(old)) = (doc.get(id), ed.before(id)) else { continue };
        let mut values = Vec::new();
        for (field, prop) in &n.component.bindings {
            match (field, &n.kind, &old.kind) {
                (OverrideField::Visible, ..) if n.visible != old.visible => values.push((prop.clone(), PropValue::Bool(n.visible))),
                (OverrideField::Characters, NodeKind::Text(a), NodeKind::Text(b)) if a.content != b.content => {
                    values.push((prop.clone(), PropValue::Text(a.content.clone())));
                }
                _ => {}
            }
        }
        for (prop, value) in values {
            changed.extend(set_bound(doc, ed, id, &prop, &value));
        }
    }
    for id in changed {
        layout::relayout_around(doc, ed, id);
    }
}

/// Returns the layers that look different now.
fn set_bound(doc: &mut Document, ed: &mut Edit, id: NodeId, prop: &str, value: &PropValue) -> Vec<NodeId> {
    let fits = |defs: &[ComponentPropDef]| defs.iter().any(|d| d.name == prop && std::mem::discriminant(&d.default) == std::mem::discriminant(value));
    let holder = holder_of(doc, id);
    let mut same = Vec::new();
    if holder != id && doc.get(id).is_some_and(is_linked) {
        if !doc.get(holder).and_then(instance_component).is_some_and(|c| fits(&prop_defs(doc, c))) {
            return Vec::new();
        }
        doc.walk(holder, |n, _| same.extend((is_linked(n) && holder_of(doc, n.id) == holder).then_some(n.id)));
        if let Some(h) = ed.node(doc, holder) {
            h.component.values.insert(prop.to_string(), value.clone());
        }
    } else if let Some(comp) = enclosing_component(doc, id) {
        let has = |i: &NodeId| doc.get(*i).is_some_and(|n| fits(&n.component.props));
        let Some(owner) = [Some(comp), variant_set(doc, comp)].into_iter().flatten().find(has) else { return Vec::new() };
        doc.walk(owner, |n, _| same.extend((!is_linked(n) || is_top_instance(n)).then_some(n.id)));
        if let Some(def) = ed.node(doc, owner).and_then(|o| o.component.props.iter_mut().find(|d| d.name == prop)) {
            def.default = value.clone();
        }
    }
    let mut changed = Vec::new();
    for id in same {
        let Some(n) = doc.get(id) else { continue };
        let fields: Vec<OverrideField> = n.component.bindings.iter().filter(|(_, p)| *p == prop).map(|(f, _)| *f).collect();
        if fields.is_empty() {
            continue;
        }
        let Some(n) = ed.node(doc, id) else { continue };
        let (visible, size) = (n.visible, n.size);
        for field in fields {
            match (field, value, &mut n.kind) {
                (OverrideField::Visible, PropValue::Bool(v), _) => n.visible = *v,
                (OverrideField::Characters, PropValue::Text(text), NodeKind::Text(t)) => {
                    t.content = text.clone();
                    n.size = layout::fit_text(t, n.size);
                }
                _ => continue,
            }
            n.component.overrides.remove(&field);
        }
        if (n.visible, n.size) != (visible, size) {
            changed.push(id);
        }
    }
    changed
}

/// The layers of a group and of the groups in it, with where each sits when `id` is at `at`.
fn group_leaves(doc: &Document, id: NodeId, at: Affine, get: &impl Fn(NodeId) -> Option<Node>, out: &mut Vec<(NodeId, Affine, Vec2)>) {
    for c in doc.get(id).map(|n| n.children.clone()).unwrap_or_default() {
        let Some(k) = get(c) else { continue };
        let at = at * k.transform;
        match layout::fits_children(&k.kind) {
            true => group_leaves(doc, c, at, get, out),
            false => out.push((c, at, k.size)),
        }
    }
}

/// The outermost group around `id`, or `id` itself when it is one.
fn outer_group(doc: &Document, id: NodeId) -> Option<NodeId> {
    let up = |i: &NodeId| doc.get(*i).and_then(|n| n.parent);
    let first = doc.get(id).filter(|n| layout::fits_children(&n.kind)).map(|_| id).or_else(|| up(&id))?;
    std::iter::successors(Some(first), up).take_while(|i| doc.get(*i).is_some_and(|n| layout::fits_children(&n.kind))).last()
}

/// The box of a group follows its layers, so a change of either in an instance moves the origin
/// that all of them are measured from. When a user arranges a group there, every layer in it
/// keeps its own place from then on.
pub(crate) fn claim_groups(doc: &mut Document, ed: &mut Edit) {
    let linked = |i: &NodeId| doc.get(*i).is_some_and(|n| is_linked(n));
    let groups: BTreeSet<NodeId> = ed.touched().into_iter().filter(linked).filter_map(|i| outer_group(doc, i)).filter(linked).collect();
    for g in groups {
        if ed.is_placed(g) || ed.sized(g) != [false; 2] {
            continue;
        }
        let Some(now) = doc.get(g).cloned() else { continue };
        let old = ed.before(g).cloned().unwrap_or_else(|| now.clone());
        let flows = !now.layout_child.absolute && now.parent.and_then(|p| doc.get(p)).and_then(|p| p.kind.frame_props()).is_some_and(|f| f.auto_layout.is_some());
        let at = |t: Affine| if flows { Affine { tx: 0.0, ty: 0.0, ..t } } else { t };
        let (mut before, mut after) = (Vec::new(), Vec::new());
        group_leaves(doc, g, at(old.transform), &|i| ed.before(i).or_else(|| doc.get(i)).cloned(), &mut before);
        group_leaves(doc, g, at(now.transform), &|i| doc.get(i).cloned(), &mut after);
        let resized = |(id, _, old): &(NodeId, Affine, Vec2), new: &Vec2| {
            let fitted = doc.get(*id).map_or([false; 2], |n| fitted_sides(n, None));
            let sides = if ed.is_placed(*id) { [false; 2] } else { ed.sized(*id) };
            ((old.x - new.x).abs() > 1e-3 && !fitted[0] && !sides[0]) || ((old.y - new.y).abs() > 1e-3 && !fitted[1] && !sides[1])
        };
        let moved = |a: &Affine, b: &Affine| {
            let turned = [(a.a, b.a), (a.b, b.b), (a.c, b.c), (a.d, b.d)].iter().any(|(a, b)| (a - b).abs() > 1e-5);
            turned || (a.tx - b.tx).abs() > 1e-3 || (a.ty - b.ty).abs() > 1e-3
        };
        let sizes: Vec<bool> = before.iter().zip(&after).map(|(a, b)| resized(a, &b.2)).collect();
        if !sizes.contains(&true) && !before.iter().zip(&after).any(|(a, b)| moved(&a.1, &b.1)) {
            continue;
        }
        for ((id, ..), resized) in after.iter().zip(sizes) {
            let mode = doc.get(*id).zip(ed.before(*id)).is_some_and(|(n, old)| text_mode(n) != text_mode(old));
            if let Some(n) = ed.node(doc, *id) {
                n.component.overrides.insert(OverrideField::Transform);
                n.component.overrides.extend((resized || mode).then_some(OverrideField::Size));
            }
        }
    }
}

/// Keeps the sizes of layers that got an auto layout around them in an instance. They no
/// longer follow from the main component.
pub(crate) fn claim_sizes(doc: &mut Document, ed: &mut Edit) {
    let mut claimed = Vec::new();
    for id in ed.touched() {
        let (Some(n), Some(old)) = (doc.get(id), ed.before(id)) else { continue };
        if !is_linked(n) {
            continue;
        }
        let flows = |n: &Node| n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some());
        if flows(n) && !flows(old) {
            claimed.extend(n.children.iter().copied());
        }
        // An auto layout sizes only upright layers. One that is turned keeps the size it had.
        if layout::is_upright(&old.transform) && !layout::is_upright(&n.transform) && n.parent.and_then(|p| doc.get(p)).is_some_and(flows) {
            claimed.push(id);
        }
        // A frame that no longer hugs its content keeps the size that this gave it.
        let hugs = |n: &Node| {
            let al = n.kind.frame_props()?.auto_layout.as_ref()?;
            let (main, cross) = (al.primary_sizing == Sizing::Hug, al.counter_sizing == Sizing::Hug);
            Some(if al.direction == LayoutDirection::Horizontal { (main, cross) } else { (cross, main) })
        };
        if hugs(old).zip(hugs(n)).is_some_and(|(was, is)| (was.0 && !is.0) || (was.1 && !is.1)) {
            claimed.push(id);
        }
    }
    for id in claimed {
        let differs = |n: &Node| !is_top_instance(n) && is_linked(n) && !layout::fits_children(&n.kind) && mirrored(doc, n).is_some_and(|(_, size)| size != n.size);
        if doc.get(id).is_some_and(differs) {
            if let Some(n) = ed.node(doc, id) {
                n.component.overrides.insert(OverrideField::Size);
            }
        }
    }
}

fn text_mode(n: &Node) -> Option<TextAutoResize> {
    match &n.kind {
        NodeKind::Text(t) => Some(t.auto_resize),
        _ => None,
    }
}

/// Records overrides for every `Update` in `cmd`, batches included.
fn record_overrides_deep(doc: &Document, before: &BTreeMap<NodeId, Node>, cmd: &mut Command) {
    match cmd {
        Command::Batch(items) => items.iter_mut().for_each(|c| record_overrides_deep(doc, before, c)),
        Command::Update { node } => {
            if let Some(old) = before.get(&node.id) {
                record_node(doc, &Edit::new(), old, node);
            }
        }
        _ => {}
    }
}

/// Prepares one command the way the editor commits an edit: a change to a
/// mirrored node becomes an override on it (against `before`, the pre-edit
/// state of the nodes the command touches) and a change to a main component
/// re-syncs its instances, all in the same undo step. Hosts that call
/// [`vds_doc::History::exec`] directly would lose both.
pub fn prepare(doc: &mut Document, cmd: Command) -> Command {
    let mut ids = Vec::new();
    ids_of(doc, &cmd, &mut ids);
    let before: BTreeMap<NodeId, Node> = ids.iter().filter_map(|id| doc.get(*id).map(|n| (*id, n.clone()))).collect();
    let mut cmd = cmd;
    record_overrides_deep(doc, &before, &mut cmd);
    with_sync(doc, cmd)
}

/// Wraps `cmd` so that editing a main component also re-syncs its instances and
/// lays them out in the same undo step. Cascades through components nested in
/// other components, the innermost first.
pub fn with_sync(doc: &mut Document, cmd: Command) -> Command {
    let mut ids = Vec::new();
    ids_of(doc, &cmd, &mut ids);
    let mut owners: Vec<NodeId> = ids.iter().filter_map(|i| owner_of(doc, *i)).collect();
    let of_kind = |doc: &Document, set: bool| -> Vec<NodeId> {
        let fits = |n: &Node| if set { matches!(n.kind, NodeKind::ComponentSet(_)) } else { matches!(n.kind, NodeKind::Component(_)) };
        ids.iter().copied().filter(|i| doc.get(*i).is_some_and(fits)).collect()
    };
    let homes: BTreeMap<NodeId, Node> =
        of_kind(doc, false).into_iter().filter_map(|i| variant_set(doc, i).and_then(|s| doc.get(s)).map(|s| (i, s.clone()))).collect();
    let names: Vec<(NodeId, String)> = of_kind(doc, true).into_iter().filter_map(|i| doc.get(i).map(|n| (i, n.name.clone()))).collect();
    let Ok(inv) = cmd.clone().apply(doc) else { return cmd };
    // Instances of a variant go by the name of its set.
    let renamed = names.iter().filter(|(i, name)| doc.get(*i).is_some_and(|n| n.name != *name));
    owners.extend(renamed.flat_map(|(i, _)| components_of(doc, *i)));
    owners.extend(ids.iter().filter_map(|i| owner_of(doc, *i)));
    let mut gone = BTreeMap::new();
    removed_nodes(&inv, doc, &mut gone);
    if owners.is_empty() && gone.is_empty() {
        let _ = inv.apply(doc);
        return cmd;
    }
    let ranks = ranks(doc);
    let rank = |o: NodeId| ranks.get(&o).copied().unwrap_or(0);
    let mut queue: BTreeSet<(usize, NodeId)> = owners.into_iter().map(|o| (rank(o), o)).collect();
    let mut syncs = Vec::new();
    let mut invs = Vec::new();
    let relink = relink_removed(doc, &gone);
    if let (false, Ok(i)) = (is_noop(&relink), relink.clone().apply(doc)) {
        invs.push(i);
        syncs.push(relink);
    }
    let mains = of_kind(doc, false);
    let mut sets: BTreeSet<NodeId> = homes.values().map(|s| s.id).chain(of_kind(doc, true)).collect();
    sets.extend(mains.iter().filter_map(|i| variant_set(doc, *i)));
    let left: Vec<(NodeId, Option<Node>)> = mains.into_iter().filter(|i| variant_set(doc, *i).is_none()).map(|i| (i, homes.get(&i).cloned())).collect();
    let tidy = tidy_components(doc, &sets, &left);
    if let (false, Ok(i)) = (is_noop(&tidy), tidy.clone().apply(doc)) {
        invs.push(i);
        syncs.push(tidy);
    }
    let mut rounds = 0;
    let limit = 16 + ranks.len() * 4;
    while let Some((_, o)) = queue.pop_first() {
        rounds += 1;
        if rounds > limit {
            break;
        }
        let roots = synced_roots(doc, o);
        let was = roots.iter().flat_map(|r| shapes(doc, *r)).collect();
        let s = sync_instances(doc, o);
        if is_noop(&s) {
            continue;
        }
        let mut touched = Vec::new();
        ids_of(doc, &s, &mut touched);
        let Ok(i) = s.clone().apply(doc) else { continue };
        invs.push(i);
        syncs.push(s);
        let mut ed = Edit::new();
        for r in roots {
            settle(doc, &mut ed, r, &was);
        }
        crate::follow::follow(doc, &mut ed);
        touched.extend(ed.touched());
        let updates = ed.updates(doc);
        ed.revert(doc);
        for u in updates {
            if let Ok(i) = u.clone().apply(doc) {
                invs.push(i);
                syncs.push(u);
            }
        }
        queue.extend(touched.into_iter().filter_map(|t| owner_of(doc, t)).filter(|o2| *o2 != o).map(|o2| (rank(o2), o2)));
    }
    for i in invs.into_iter().rev() {
        let _ = i.apply(doc);
    }
    let _ = inv.apply(doc);
    if syncs.is_empty() {
        cmd
    } else {
        Command::Batch(std::iter::once(cmd).chain(syncs).collect())
    }
}

/// The layers that a change removed, from the command that undoes it.
fn removed_nodes(inverse: &Command, doc: &Document, out: &mut BTreeMap<NodeId, Node>) {
    match inverse {
        Command::Insert { nodes, .. } | Command::InsertPage { nodes, .. } => {
            out.extend(nodes.iter().filter(|n| doc.get(n.id).is_none()).map(|n| (n.id, n.clone())));
        }
        Command::Batch(all) => all.iter().for_each(|c| removed_nodes(c, doc, out)),
        _ => {}
    }
}

/// How deep the components used inside each main component and set are nested.
fn ranks(doc: &Document) -> BTreeMap<NodeId, usize> {
    let mut uses: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
    for n in doc.nodes.values() {
        if matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_)) {
            uses.entry(n.id).or_default();
        }
        if let NodeKind::ComponentSet(_) = n.kind {
            uses.entry(n.id).or_default().extend(components_of(doc, n.id));
        }
        if let Some(used) = instance_component(n) {
            if let Some(user) = enclosing_component(doc, n.id) {
                uses.entry(user).or_default().insert(used);
            }
        }
    }
    let mut ranks: BTreeMap<NodeId, usize> = BTreeMap::new();
    for start in uses.keys() {
        let mut open = vec![(*start, false)];
        let mut path = BTreeSet::new();
        while let Some((id, done)) = open.pop() {
            let Some(inner) = uses.get(&id) else { continue };
            if done {
                path.remove(&id);
                let deepest = inner.iter().filter_map(|i| ranks.get(i)).max();
                ranks.insert(id, deepest.map_or(0, |r| r + 1));
            } else if !ranks.contains_key(&id) && path.insert(id) {
                open.push((id, true));
                open.extend(inner.iter().map(|i| (*i, false)));
            }
        }
    }
    ranks
}

/// The outermost instances around every instance of `owner`.
fn synced_roots(doc: &Document, owner: NodeId) -> BTreeSet<NodeId> {
    components_of(doc, owner).into_iter().flat_map(|c| instances_of(doc, c)).map(|i| outermost_instance(doc, i)).collect()
}

fn outermost_instance(doc: &Document, id: NodeId) -> NodeId {
    let up = |i: &NodeId| doc.get(*i).and_then(|n| n.parent);
    let instance = |i: &NodeId| doc.get(*i).and_then(instance_component).is_some_and(|c| doc.get(c).is_some());
    std::iter::successors(Some(id), up).filter(instance).last().unwrap_or(id)
}

/// Sizes and places of the layers of an instance, as [`settle_instance`] wants them.
pub type Shapes = BTreeMap<NodeId, Shape>;

/// The shapes in the outermost instance around `id`. Take them before a sync, swap or reset.
pub fn instance_shapes(doc: &Document, id: NodeId) -> Shapes {
    shapes(doc, outermost_instance(doc, id)).into_iter().collect()
}

fn shapes(doc: &Document, root: NodeId) -> Vec<(NodeId, Shape)> {
    let mut out = Vec::new();
    doc.walk(root, |n, _| out.push((n.id, Shape::of(n))));
    out
}

/// Lays out an instance whose layers were just given the values of the main
/// component. `was` holds the shapes from before that.
pub fn settle_instance(doc: &mut Document, ed: &mut Edit, id: NodeId, was: &Shapes) {
    settle(doc, ed, outermost_instance(doc, id), was);
}

/// Puts the layers of an instance that got another size where the main component wants them.
/// Going by the size before is not enough: a layer that had shrunk to nothing would not come back.
pub(crate) fn settle_resized(doc: &mut Document, ed: &mut Edit, id: NodeId) {
    if doc.get(id).is_none_or(|n| instance_component(n).is_none()) {
        return;
    }
    let was: Shapes = shapes(doc, id).into_iter().collect();
    if settle_layer(doc, ed, id, &was) {
        layout::layout_node(doc, ed, id);
    }
}

fn settle(doc: &mut Document, ed: &mut Edit, root: NodeId, was: &Shapes) {
    if doc.get(root).is_none() {
        return;
    }
    if settle_layer(doc, ed, root, was) {
        layout::layout_node(doc, ed, root);
    }
    layout::relayout_up(doc, ed, root);
}

/// The layer of the main component that a layer of an instance mirrors. An
/// instance that shows another component takes its size from that one.
fn mirrored(doc: &Document, n: &Node) -> Option<(NodeId, Vec2)> {
    let source = n.component.source.and_then(|s| doc.get(s));
    let shown = instance_component(n).and_then(|c| doc.get(c));
    let own = source.zip(shown).is_some_and(|(s, c)| s.id != c.id && instance_component(s) != Some(c.id));
    let place = source.or(shown)?;
    Some((place.id, if own { shown?.size } else { place.size }))
}

/// Gives the layers below `id` the shapes that follow from the main component
/// and the size of `id`. Layers with an override keep their own, moved along
/// when the size around them changed. Returns whether anything differs from the main component.
fn settle_layer(doc: &mut Document, ed: &mut Edit, id: NodeId, was: &Shapes) -> bool {
    let Some(n) = doc.get(id) else { return false };
    let Some((reference, from)) = mirrored(doc, n) else { return false };
    let size = n.size;
    let mut differs = size != from || doc.get(reference).is_some_and(|r| !lays_out_alike(r, n));
    if matches!(n.kind, NodeKind::Vector { .. }) && size != from {
        let mut kind = doc.get(reference).map_or_else(|| n.kind.clone(), |r| r.kind.clone());
        crate::resize::scale_vector_geometry(&mut kind, from, size);
        if let Some(n) = ed.node(doc, id) {
            n.kind = kind;
        }
    }
    let Some(n) = doc.get(id) else { return differs };
    let old = was.get(&id).map_or(size, |s| s.size);
    let flow = n.kind.frame_props().and_then(|f| f.auto_layout);
    let free = flow.is_none() && !matches!(n.kind, NodeKind::BoardSection(_) | NodeKind::Table(_));
    for c in n.children.clone() {
        let Some(k) = doc.get(c) else { continue };
        let Some(source) = mirrored(doc, k).and_then(|(r, size)| Some(Shape { transform: doc.get(r)?.transform, size })) else { continue };
        // An instance inside a detached one stands on its own, so nothing above gives it a place.
        let alone = is_top_instance(k);
        let (mut own_size, own_place) =
            (alone || k.component.overrides.contains(&OverrideField::Size), alone || k.component.overrides.contains(&OverrideField::Transform));
        let mut to = source;
        let mut own = Shape::of(k);
        let mut main_size = source.size;
        if free && own_place {
            // Constraints work out in another way for turned layers, so the size cannot follow.
            let upright = |t: &Affine| t.b.abs() <= 1e-4 && t.c.abs() <= 1e-4;
            let follows = |c: Constraint| matches!(c, Constraint::Scale | Constraint::Stretch);
            own_size |= upright(&own.transform) != upright(&source.transform) && (follows(k.constraints.horizontal) || follows(k.constraints.vertical));
        }
        if free {
            to = layout::constrain(&source, k.constraints, from, size);
            if let Some(before) = was.get(&c) {
                own = layout::constrain(before, k.constraints, old, size);
            }
        } else if let (false, false, Some(before)) = (k.visible, k.layout_child.absolute, was.get(&c)) {
            // The layout skips hidden layers, so nothing moves them.
            to = *before;
            // A text that fits words of its own was not resized.
            if matches!(&k.kind, NodeKind::Text(t) if layout::fit_text(t, before.size) == before.size) {
                main_size = before.size;
            }
        } else if let (Some(al), true, Some(before)) = (flow, k.kind.is_container() && !k.layout_child.absolute, was.get(&c)) {
            // Starting from the size the layout gave before keeps pinned layers inside exact.
            let grows = |along: LayoutDirection| k.layout_child.grow > 0.0 && al.direction == along;
            if k.layout_child.horizontal == Sizing::Fill || grows(LayoutDirection::Horizontal) {
                to.size.x = before.size.x;
            }
            if k.layout_child.vertical == Sizing::Fill || grows(LayoutDirection::Vertical) {
                to.size.y = before.size.y;
            }
        }
        if layout::fits_children(&k.kind) {
            let own = if was.contains_key(&c) && free { own } else { was.get(&c).copied().unwrap_or(to) };
            let arranged = is_arranged(doc, c);
            differs |= settle_group(doc, ed, c, to, if arranged { own } else { to }, arranged, was) | arranged;
            continue;
        }
        if let (Some(al), false) = (flow, k.layout_child.absolute) {
            let fills = |s: Sizing, along: LayoutDirection| s == Sizing::Fill || (k.layout_child.grow > 0.0 && al.direction == along);
            let (across, down) = (fills(k.layout_child.horizontal, LayoutDirection::Horizontal), fills(k.layout_child.vertical, LayoutDirection::Vertical));
            let mode = match text_mode(k) {
                Some(TextAutoResize::WidthAndHeight | TextAutoResize::Height) if down => Some(TextAutoResize::None),
                Some(TextAutoResize::WidthAndHeight) if across => Some(TextAutoResize::Height),
                _ => None,
            };
            if let (Some(mode), Some(NodeKind::Text(t))) = (mode, ed.node(doc, c).map(|n| &mut n.kind)) {
                t.auto_resize = mode;
            }
        }
        let shape = Shape { transform: if own_place { own.transform } else { to.transform }, size: if own_size { own.size } else { to.size } };
        give_shape(doc, ed, c, main_size, shape, own_size);
        differs |= settle_layer(doc, ed, c, was);
    }
    differs
}

/// Gives a layer of an instance its shape. `main` is the size of the layer it mirrors.
fn give_shape(doc: &mut Document, ed: &mut Edit, id: NodeId, main: Vec2, shape: Shape, own_size: bool) {
    let Some(k) = doc.get(id) else { return };
    let edited = doc.get(k.component.source.unwrap_or(id)).is_some_and(|r| r.kind != k.kind);
    let text = matches!(k.kind, NodeKind::Text(_)) && (edited || shape.size != main);
    if shape == Shape::of(k) && !text {
        return;
    }
    ed.derive(id);
    if let Some(k) = ed.node(doc, id) {
        k.transform = shape.transform;
        k.size = shape.size;
        if !own_size {
            layout::free_text_size(&mut k.kind, main, shape.size);
        }
        if let NodeKind::Text(t) = &k.kind {
            k.size = layout::fit_text(t, k.size);
        }
    }
}

/// Whether the layers of a group in an instance have places of their own, see [`claim_groups`].
fn is_arranged(doc: &Document, group: NodeId) -> bool {
    let own = |n: &Node| [OverrideField::Transform, OverrideField::Size].iter().any(|f| n.component.overrides.contains(f));
    doc.get(group).is_some_and(|n| own(n) || n.children.iter().any(|c| doc.get(*c).is_some_and(|k| if layout::fits_children(&k.kind) { is_arranged(doc, *c) } else { own(k) })))
}

/// [`settle_layer`] for a group. `to` is where the main component wants the group and `shape`
/// where it goes, which is another place when it is `arranged` by hand.
fn settle_group(doc: &mut Document, ed: &mut Edit, id: NodeId, to: Shape, shape: Shape, arranged: bool, was: &Shapes) -> bool {
    let scale = Constraints { horizontal: Constraint::Scale, vertical: Constraint::Scale };
    let Some(n) = doc.get(id) else { return false };
    let Some((reference, from)) = mirrored(doc, n) else { return false };
    let mut differs = to.size != from || doc.get(reference).is_some_and(|r| !lays_out_alike(r, n));
    let old = was.get(&id).map_or(shape.size, |s| s.size);
    let resized = n.component.overrides.contains(&OverrideField::Size);
    let children = n.children.clone();
    if arranged || shape != Shape::of(n) {
        ed.derive(id);
        if let Some(n) = ed.node(doc, id) {
            n.transform = shape.transform;
            n.size = shape.size;
            // Its layers hold these from now on.
            n.component.overrides.remove(&OverrideField::Transform);
            n.component.overrides.remove(&OverrideField::Size);
        }
    }
    let into = if arranged { shape.transform.invert().map_or(Affine::IDENTITY, |i| i * to.transform) } else { Affine::IDENTITY };
    for c in children {
        let Some(k) = doc.get(c) else { continue };
        let Some(source) = mirrored(doc, k).and_then(|(r, size)| Some(Shape { transform: doc.get(r)?.transform, size })) else { continue };
        let wanted = layout::constrain(&source, scale, from, to.size);
        let mut next = Shape { transform: into * wanted.transform, size: wanted.size };
        let own = was.get(&c).filter(|_| arranged).map(|before| layout::constrain(before, scale, old, shape.size));
        if layout::fits_children(&k.kind) {
            differs |= settle_group(doc, ed, c, next, own.unwrap_or(next), arranged, was);
            continue;
        }
        let own_size = resized || k.component.overrides.contains(&OverrideField::Size);
        if let Some(own) = own {
            next = Shape { transform: own.transform, size: if own_size { own.size } else { next.size } };
        }
        give_shape(doc, ed, c, source.size, next, own_size);
        if arranged {
            ed.derive(c);
            if let Some(k) = ed.node(doc, c) {
                k.component.overrides.insert(OverrideField::Transform);
                k.component.overrides.extend(resized.then_some(OverrideField::Size));
            }
        }
        differs |= settle_layer(doc, ed, c, was);
    }
    differs
}

/// Whether a layer takes the room in a layout that its main counterpart takes.
fn lays_out_alike(main: &Node, n: &Node) -> bool {
    let same_kind = match (&main.kind, &n.kind) {
        (NodeKind::Text(a), NodeKind::Text(b)) => a == b,
        (a, b) => a.frame_props().map(|f| f.auto_layout) == b.frame_props().map(|f| f.auto_layout),
    };
    let same_place = is_top_instance(n) || main.transform == n.transform;
    same_kind && same_place && main.size == n.size && main.visible == n.visible && main.layout_child == n.layout_child
}
