//! Component sets: the variants in them and the properties that tell variants apart.
//!
//! The name of a variant holds its values, as in `Size=Large, State=Hover`. The engine brings a
//! set back in order after every edit, see [`vds_doc::tidy_components`].

use vds_doc::{
    Action, NodeId, NodeKind, OverrideField, PropKind, PropValue, Reaction, Trigger, Vec2, components_of, instances_of, nearest_variant, parse_variant_name,
    variant_name, variant_set,
};
use vds_engine::components::{instance_shapes, settle_instance};
use vds_engine::layout;

use super::properties::{check_name, property_owner, run};
use super::tidy::follows_content;
use super::*;
use crate::editor::{EditError, EditResult, Editor};

const GAP: f32 = 16.;
const PAD: f32 = 24.;
pub(super) const MAX_NAME: usize = 200;

type Values = Vec<(String, String)>;

impl Editor {
    /// Puts main components into a new set, one variant each, and selects it. Names like
    /// `Button/Primary/Hover` give the set its name and the variants their values.
    /// The variants are put in a row.
    pub fn combine_as_variants(&mut self, ids: &[NodeId]) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let tops = top_level(doc, ids)?;
            if tops.len() < 2 {
                return Err(EditError::invalid("Select two or more components."));
            }
            combine(doc, tx, &tops)
        })
    }

    /// Adds a copy of a variant to its set and selects it. For a set the last variant is copied. A
    /// component without a set gets one around it first.
    pub fn add_variant(&mut self, id: NodeId) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let n = layer(doc, id)?;
            let (set, source) = match n.kind {
                NodeKind::ComponentSet(_) => {
                    (id, components_of(doc, id).last().copied().ok_or_else(|| EditError::invalid("This set has no variant to copy."))?)
                }
                NodeKind::Component(_) => match variant_set(doc, id) {
                    Some(set) => (set, id),
                    None => (combine(doc, tx, &[id])?, id),
                },
                _ => return Err(EditError::invalid("Select a component or a variant.")),
            };
            let mut nodes = super::clipboard::copy_layers(doc, &[source]).pop().unwrap_or_default();
            let kids = components_of(doc, set);
            let bottom = kids.iter().filter_map(|k| doc.get(*k)).map(bottom).fold(0., f32::max);
            let mut values = values_of(doc, source);
            if let Some(first) = values.first_mut() {
                let taken = |v: &str| kids.iter().any(|k| values_of(doc, *k).first().is_some_and(|(_, x)| x == v));
                if let Some(free) = (kids.len() + 1..).map(|i| format!("Variant {i}")).find(|v| !taken(v)) {
                    first.1 = free;
                }
            }
            if let Some(root) = nodes.first_mut() {
                root.name = variant_name(&values);
                root.transform.ty += bottom + GAP - box_in_parent(root).y;
            }
            let made = insert_subtree(doc, tx, set, usize::MAX, nodes)?;
            hold_variants(doc, tx, set);
            Ok(made)
        })
    }

    /// Gives a component the states of a control in one step: a set with Default, Hover, Pressed,
    /// Focus and Disabled, wired so that a prototype changes between them by itself. Each can
    /// then be restyled. Copies of the component stay what they were and get the behaviour.
    pub fn add_states(&mut self, id: NodeId) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            if !matches!(layer(doc, id)?.kind, NodeKind::Component(_)) {
                return Err(EditError::invalid("Make it a component first."));
            }
            if variant_set(doc, id).is_some() {
                return Err(EditError::invalid("This component already has variants."));
            }
            let set = combine(doc, tx, &[id])?;
            let state = |name: &str| vec![("State".to_string(), name.to_string())];
            rewrite(doc, tx, set, |values| *values = state("Default"));
            if let Some(n) = tx.ed.node(doc, id) {
                n.name = variant_name(&state("Default"));
            }
            let mut top = doc.get(id).map_or(0., bottom);
            let mut made = Vec::new();
            for (name, opacity) in [("Hover", 0.92), ("Pressed", 0.8), ("Focus", 1.), ("Disabled", 0.4)] {
                let mut nodes = super::clipboard::copy_layers(doc, &[id]).pop().unwrap_or_default();
                if let Some(root) = nodes.first_mut() {
                    root.name = variant_name(&state(name));
                    root.transform.ty += top + GAP - box_in_parent(root).y;
                    top += GAP + box_in_parent(root).h;
                    root.opacity *= opacity;
                    if name == "Focus" {
                        root.effects.push(vds_doc::Effect::DropShadow {
                            color: vds_doc::Color::rgb(47, 123, 246),
                            offset: Vec2::ZERO,
                            radius: 0.,
                            spread: 2.,
                            visible: true,
                            show_behind: false,
                        });
                    }
                }
                made.push(insert_subtree(doc, tx, set, usize::MAX, nodes)?);
            }
            let [hover, pressed, focus, disabled] = made[..] else { return Err(EditError::invalid("The states could not be made.")) };
            let to = |trigger, dest| Reaction { trigger, actions: vec![Action::ChangeTo { dest }], transition: None };
            for (at, wired) in [
                (id, vec![to(Trigger::WhileHovering, hover), to(Trigger::WhilePressing, pressed), to(Trigger::WhileFocused, focus)]),
                (hover, vec![to(Trigger::WhilePressing, pressed), to(Trigger::WhileFocused, focus)]),
                (focus, vec![to(Trigger::WhilePressing, pressed)]),
            ] {
                if let Some(n) = tx.ed.node(doc, at) {
                    let mut p = (*n.prototype).clone();
                    p.reactions.extend(wired);
                    n.prototype = p.into();
                }
            }
            if let Some(n) = tx.ed.node(doc, disabled) {
                n.prototype = Default::default();
            }
            hold_variants(doc, tx, set);
            Ok(set)
        })
    }

    /// Removes a variant. Its instances show the variant that is most like it, with their changes.
    pub fn remove_variant(&mut self, id: NodeId) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            layer(doc, id)?;
            let set = variant_set(doc, id).ok_or_else(not_a_variant)?;
            if components_of(doc, set).len() < 2 {
                return Err(EditError::invalid("A set needs at least one variant. Delete the whole set instead."));
            }
            let values = values_of(doc, id);
            let used = instances_of(doc, id);
            tx.cmd(doc, Command::Remove { id })?;
            if let Some(next) = nearest_variant(doc, set, &values, &[]) {
                for i in used {
                    show(doc, tx, i, next)?;
                }
            }
            layout::relayout_around(doc, &mut tx.ed, set);
            Ok(())
        })?;
        Ok(())
    }

    /// Gives a variant another value. No two variants of a set can have the same values.
    pub fn set_variant_value(&mut self, id: NodeId, property: &str, value: &str) -> EditResult {
        let value = check_name(value)?;
        self.transact_at_rest(|doc, tx| {
            layer(doc, id)?;
            let set = variant_set(doc, id).ok_or_else(not_a_variant)?;
            let mut values = values_of(doc, id);
            values.iter_mut().find(|(k, _)| k == property).ok_or_else(|| no_property(property))?.1 = value;
            let same = |k: &NodeId| *k != id && sorted(values_of(doc, *k)) == sorted(values.clone());
            if components_of(doc, set).iter().any(same) {
                return Err(EditError::invalid(format!("There already is a variant with {}.", variant_name(&values))));
            }
            let cmd = vds_doc::rename_variant(doc, id, &values).map_err(|e| EditError::invalid(e.to_string()))?;
            run(doc, tx, set, cmd)
        })?;
        Ok(())
    }

    /// Adds a property that variants can differ in. All of them start with `value`.
    pub fn add_variant_property(&mut self, id: NodeId, name: &str, value: &str) -> EditResult {
        let (name, value) = (check_name(name)?, check_name(value)?);
        self.transact_at_rest(|doc, tx| {
            let set = set_of(doc, id)?;
            check_free(doc, set, &name)?;
            rewrite(doc, tx, set, |values| values.push((name.clone(), value.clone())));
            Ok(())
        })?;
        Ok(())
    }

    /// Renames one value of a variant property in every variant that has it.
    pub fn rename_variant_value(&mut self, id: NodeId, property: &str, old: &str, new: &str) -> EditResult {
        let new = check_name(new)?;
        self.transact_at_rest(|doc, tx| {
            let set = set_of(doc, id)?;
            let options = options_of(doc, set, property)?;
            if !options.iter().any(|o| o == old) {
                return Err(EditError::invalid(format!("{property} has no value {old}.")));
            }
            if new != old && options.contains(&new) {
                return Err(EditError::invalid(format!("{property} already has the value {new}.")));
            }
            rewrite(doc, tx, set, |values| values.iter_mut().filter(|(k, v)| k == property && v == old).for_each(|(_, v)| *v = new.clone()));
            edit_def(doc, tx, set, property, |def| {
                if let PropKind::Variant { options } = &mut def.kind {
                    options.iter_mut().filter(|o| *o == old).for_each(|o| *o = new.clone());
                }
                if def.default == PropValue::Variant(old.into()) {
                    def.default = PropValue::Variant(new.clone());
                }
            });
            Ok(())
        })?;
        Ok(())
    }

    /// Moves one value of a variant property to another place in the list of values.
    pub fn move_variant_value(&mut self, id: NodeId, property: &str, value: &str, index: usize) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            let set = set_of(doc, id)?;
            let mut order = options_of(doc, set, property)?;
            let from = order.iter().position(|o| o == value).ok_or_else(|| EditError::invalid(format!("{property} has no value {value}.")))?;
            let moved = order.remove(from);
            order.insert(index.min(order.len()), moved);
            edit_def(doc, tx, set, property, |def| def.kind = PropKind::Variant { options: order });
            Ok(())
        })?;
        Ok(())
    }
}

fn bottom(n: &Node) -> f32 {
    let r = box_in_parent(n);
    r.y + r.h
}

pub(super) fn not_a_variant() -> EditError {
    EditError::invalid("This component is not a variant.")
}

pub(super) fn no_property(name: &str) -> EditError {
    EditError::invalid(format!("There is no property {name}."))
}

/// The set that `id` is, or that it is a variant of.
fn set_of(doc: &Document, id: NodeId) -> EditResult<NodeId> {
    let owner = property_owner(doc, id)?;
    match doc.get(owner).is_some_and(|n| matches!(n.kind, NodeKind::ComponentSet(_))) {
        true => Ok(owner),
        false => Err(not_a_variant()),
    }
}

pub(super) fn values_of(doc: &Document, variant: NodeId) -> Values {
    doc.get(variant).map(|n| parse_variant_name(&n.name)).unwrap_or_default()
}

fn sorted(mut values: Values) -> Values {
    values.sort();
    values
}

fn options_of(doc: &Document, set: NodeId, property: &str) -> EditResult<Vec<String>> {
    let def = get(doc, set)?.component.props.iter().find(|d| d.name == property).ok_or_else(|| no_property(property))?;
    match &def.kind {
        PropKind::Variant { options } => Ok(options.clone()),
        _ => Err(EditError::invalid(format!("{property} does not tell variants apart."))),
    }
}

pub(super) fn check_free(doc: &Document, owner: NodeId, name: &str) -> EditResult {
    match get(doc, owner)?.component.props.iter().any(|d| d.name == name) {
        true => Err(EditError::invalid(format!("There already is a property {name}."))),
        false => Ok(()),
    }
}

pub(super) fn edit_def(doc: &mut Document, tx: &mut Tx, owner: NodeId, name: &str, f: impl FnOnce(&mut vds_doc::ComponentPropDef)) {
    if let Some(def) = tx.ed.node(doc, owner).and_then(|n| n.component.props.iter_mut().find(|d| d.name == name)) {
        f(def);
    }
}

/// Changes the values in the names of all variants.
fn rewrite(doc: &mut Document, tx: &mut Tx, set: NodeId, mut f: impl FnMut(&mut Values)) {
    for id in components_of(doc, set) {
        let mut values = values_of(doc, id);
        f(&mut values);
        if let Some(n) = tx.ed.node(doc, id) {
            n.name = variant_name(&values);
        }
    }
}

pub(super) fn rename_property(doc: &mut Document, tx: &mut Tx, set: NodeId, old: &str, new: &str) {
    rewrite(doc, tx, set, |values| values.iter_mut().filter(|(k, _)| k == old).for_each(|(k, _)| *k = new.into()));
    edit_def(doc, tx, set, old, |def| def.name = new.into());
}

pub(super) fn remove_property(doc: &mut Document, tx: &mut Tx, set: NodeId, name: &str) -> EditResult {
    let mut left: Vec<Values> = Vec::new();
    for id in components_of(doc, set) {
        let mut values = values_of(doc, id);
        values.retain(|(k, _)| k != name);
        if values.is_empty() {
            return Err(EditError::invalid("A set needs at least one property that tells its variants apart."));
        }
        let values = sorted(values);
        if left.contains(&values) {
            return Err(EditError::invalid(format!("Without {name} some variants would be the same. Remove those first.")));
        }
        left.push(values);
    }
    rewrite(doc, tx, set, |values| values.retain(|(k, _)| k != name));
    if let Some(n) = tx.ed.node(doc, set) {
        n.component.props.retain(|d| d.name != name);
    }
    Ok(())
}

/// Makes an instance show `component`, with its changes on the layers that match.
pub(super) fn show(doc: &mut Document, tx: &mut Tx, instance: NodeId, component: NodeId) -> EditResult {
    if vds_doc::instance_component(get(doc, instance)?) == Some(component) {
        return Ok(());
    }
    if would_nest_in_itself(doc, component, get(doc, instance)?.parent) {
        return Err(EditError::invalid("A component cannot hold an instance of itself."));
    }
    // A size that came from the content of the old component means nothing for the new one, and
    // a side that was set by hand does not bring the rest of the old layout along.
    let n = get(doc, instance)?;
    let own = &n.component.overrides;
    let follows = if own.contains(&OverrideField::Size) { follows_content(n) } else { (false, false) };
    let old = vds_doc::instance_component(n).and_then(|c| doc.get(c)).and_then(|m| m.kind.frame_props());
    let sides_only = own.contains(&OverrideField::Layout) && n.kind.frame_props().map(without_sides) == old.map(without_sides);
    let (sides, place) = (follows_content(n), n.layout_child);
    if let Some(n) = tx.ed.node(doc, instance) {
        n.component.overrides.retain(|f| !(*f == OverrideField::Size && follows == (true, true) || *f == OverrideField::Layout && sides_only));
    }
    let was = instance_shapes(doc, instance);
    let cmd = vds_doc::swap_instance(doc, instance, component);
    tx.cmd(doc, cmd)?;
    let to = get(doc, component)?.size;
    if let Some(n) = tx.ed.node(doc, instance) {
        if follows.0 != follows.1 {
            *if follows.0 { &mut n.size.x } else { &mut n.size.y } = if follows.0 { to.x } else { to.y };
        }
        if sides_only {
            n.layout_child = place;
            n.component.overrides.insert(OverrideField::Layout);
            if let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
                let across = al.direction == vds_doc::LayoutDirection::Horizontal;
                let hug = |follows| if follows { vds_doc::Sizing::Hug } else { vds_doc::Sizing::Fixed };
                (al.primary_sizing, al.counter_sizing) = if across { (hug(sides.0), hug(sides.1)) } else { (hug(sides.1), hug(sides.0)) };
            }
        }
    }
    settle_instance(doc, &mut tx.ed, instance, &was);
    layout::relayout_up(doc, &mut tx.ed, instance);
    Ok(())
}

/// The layout of a frame apart from what decides its own width and height.
fn without_sides(f: &vds_doc::FrameProps) -> vds_doc::FrameProps {
    let mut f = f.clone();
    if let Some(al) = &mut f.auto_layout {
        (al.primary_sizing, al.counter_sizing) = Default::default();
    }
    f
}

fn combine(doc: &mut Document, tx: &mut Tx, ids: &[NodeId]) -> EditResult<NodeId> {
    check_movable(doc, ids)?;
    let mut parents = Vec::new();
    for id in ids {
        if !is_component(layer(doc, *id)?) {
            return Err(EditError::invalid("Only main components can become variants."));
        }
        if variant_set(doc, *id).is_some() {
            return Err(EditError::invalid("One of these already is a variant."));
        }
        push_new(&mut parents, parent_of(doc, *id)?);
    }
    if ids.iter().any(|id| doc.page_of(*id) != doc.page_of(ids[0])) {
        return Err(EditError::invalid("The components are on different pages."));
    }
    let names: Vec<String> = ids.iter().filter_map(|id| doc.get(*id)).map(|n| n.name.clone()).collect();
    let set_name = match split_names(&names) {
        Some((set_name, values)) => {
            for (id, values) in ids.iter().zip(values) {
                let Some(mut n) = doc.get(*id).cloned() else { continue };
                n.name = variant_name(&values);
                tx.cmd(doc, Command::Update { node: Box::new(n) })?;
            }
            Some(set_name)
        }
        None => None,
    };
    let area = ids.iter().filter_map(|id| doc.get(*id)).all(|n| n.layout_child.absolute);
    let cmd = vds_doc::combine_as_variants_with_name(doc, ids, set_name.as_deref());
    let set = match &cmd {
        Command::Batch(all) => all.iter().find_map(|c| match c {
            Command::Insert { nodes, .. } => nodes.first().map(|n| n.id),
            _ => None,
        }),
        _ => None,
    };
    let set = set.ok_or_else(|| EditError::invalid("These components cannot be combined."))?;
    tx.cmd(doc, cmd)?;
    if let Some(n) = tx.ed.node(doc, set) {
        n.layout_child.absolute = area;
    }
    let mut parents = drop_empty(doc, tx, &parents)?;
    parents.retain(|p| *p != set);
    push_new(&mut parents, parent_of(doc, set)?);
    relayout(doc, &mut tx.ed, &parents);
    Ok(set)
}

/// `Button/Primary/Hover` becomes the set `Button` with a value per part, when all names agree on the first part.
fn split_names(names: &[String]) -> Option<(String, Vec<Values>)> {
    let parts: Vec<Vec<&str>> = names.iter().map(|n| n.split('/').map(str::trim).collect()).collect();
    let first = parts.first()?;
    let fits = |p: &Vec<&str>| p.len() == first.len() && p[0] == first[0] && !p.iter().any(|s| s.is_empty() || s.contains(['=', ',']));
    if first.len() < 2 || !parts.iter().all(fits) {
        return None;
    }
    let values = parts.iter().map(|p| p[1..].iter().enumerate().map(|(i, v)| (format!("Property {}", i + 1), v.to_string())).collect()).collect();
    Some((first[0].to_string(), values))
}

/// Makes the box of a set large enough for its variants. One with an auto layout sees to that itself.
fn hold_variants(doc: &mut Document, tx: &mut Tx, set: NodeId) {
    let Some(n) = doc.get(set).filter(|n| auto_layout_of(n).is_none()) else { return };
    let mut size = n.size;
    for r in n.children.iter().filter_map(|c| doc.get(*c)).map(box_in_parent) {
        size = Vec2::new(size.x.max(r.x + r.w + PAD), size.y.max(r.y + r.h + PAD));
    }
    if let Some(n) = tx.ed.node(doc, set) {
        n.size = size;
    }
    layout::relayout_around(doc, &mut tx.ed, set);
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{Color, OverrideField, Paint, instance_component};

    fn component(e: &mut Editor, name: &str, x: f32) -> (NodeId, NodeId) {
        let page = e.page();
        let f = frame(e, page, x, 0., 100., 40.);
        let t = text(e, f, "Label");
        e.rename(t, "Label").unwrap();
        e.rename(f, name).unwrap();
        (e.create_component(f).unwrap(), t)
    }

    /// `Button` with Size=S and Size=L.
    fn set(e: &mut Editor) -> (NodeId, NodeId, NodeId) {
        let ((a, _), (b, _)) = (component(e, "Button/S", 0.), component(e, "Button/L", 200.));
        let set = e.combine_as_variants(&[a, b]).unwrap();
        e.rename_component_property(set, "Property 1", "Size").unwrap();
        (set, a, b)
    }

    fn names(e: &Editor, set: NodeId) -> Vec<String> {
        children(e, set).iter().map(|c| e.node(*c).unwrap().name.clone()).collect()
    }

    fn options(e: &Editor, set: NodeId, name: &str) -> Vec<String> {
        options_of(&e.doc, set, name).unwrap()
    }

    fn round_trip(e: &Editor) {
        let back = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&back.nodes).unwrap(), serde_json::to_value(&e.doc.nodes).unwrap());
    }

    #[test]
    fn names_with_slashes_become_values() {
        let mut e = editor();
        let ((a, _), (b, _)) = (component(&mut e, "Button/S/Hover", 0.), component(&mut e, "Button/L/Rest", 200.));
        let set = one_step(&mut e, |e| e.combine_as_variants(&[a, b]).unwrap());
        assert_eq!(e.node(set).unwrap().name, "Button");
        assert_eq!(names(&e, set), ["Property 1=S, Property 2=Hover", "Property 1=L, Property 2=Rest"]);
        assert_eq!((world(&e, a)[2..].to_vec(), world(&e, b)[2..].to_vec()), (vec![100., 40.], vec![100., 40.]));
        refused(&mut e, |e| e.combine_as_variants(&[a, b]));
        refused(&mut e, |e| e.combine_as_variants(&[a]));
        let page = e.page();
        let loose = rect(&mut e, page, 0., 500., 5., 5.);
        let (c, _) = component(&mut e, "C", 600.);
        refused(&mut e, |e| e.combine_as_variants(&[c, loose]));
        round_trip(&e);
    }

    #[test]
    fn plain_names_become_the_values_of_one_property() {
        let mut e = editor();
        let ((a, _), (b, _)) = (component(&mut e, "Chip", 0.), component(&mut e, "Chip", 200.));
        let set = one_step(&mut e, |e| e.combine_as_variants(&[a, b]).unwrap());
        let names = names(&e, set);
        assert_ne!(names[0], names[1]);
        assert_eq!(e.component_properties(set).unwrap().len(), 1);
    }

    #[test]
    fn a_new_variant_has_values_of_its_own() {
        let mut e = editor();
        let (set, a, _) = set(&mut e);
        let c = one_step(&mut e, |e| e.add_variant(set).unwrap());
        assert_eq!(names(&e, set), ["Size=S", "Size=L", "Size=Variant 3"]);
        assert_eq!(options(&e, set, "Size"), ["S", "L", "Variant 3"]);
        let (outer, inner) = (world(&e, set), world(&e, c));
        assert!(inner[1] + inner[3] <= outer[1] + outer[3], "{inner:?} in {outer:?}");
        e.add_variant(a).unwrap();
        assert_eq!(children(&e, set).len(), 4);
        let (single, _) = component(&mut e, "Card", 700.);
        let made = one_step(&mut e, |e| e.add_variant(single).unwrap());
        let around = e.node(made).unwrap().parent.unwrap();
        assert_eq!((e.node(around).unwrap().name.as_str(), children(&e, around).len()), ("Card", 2));
        let page = e.page();
        let r = rect(&mut e, page, 0., 900., 5., 5.);
        refused(&mut e, |e| e.add_variant(r));
        round_trip(&e);
    }

    #[test]
    fn copies_moves_and_deletes_by_hand_leave_a_set_in_order() {
        let mut e = editor();
        let (set, a, b) = set(&mut e);
        let page = e.page();
        one_step(&mut e, |e| e.duplicate(&[a], Vec2::new(0., 60.)).unwrap());
        assert_eq!(options(&e, set, "Size"), ["S", "L", "S 2"]);
        let (c, _) = component(&mut e, "XL", 900.);
        one_step(&mut e, |e| e.move_to(&[c], set, 9).unwrap());
        assert_eq!(e.node(c).unwrap().name, "Size=XL");
        one_step(&mut e, |e| e.delete(&[b]).unwrap());
        assert_eq!(options(&e, set, "Size"), ["S", "S 2", "XL"]);
        e.create_property_from_layer(children(&e, c)[0], OverrideField::Characters, Some("Label")).unwrap();
        one_step(&mut e, |e| e.move_to(&[c], page, 0).unwrap());
        let label: Vec<String> = e.component_properties(c).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(label, ["Label"]);
        round_trip(&e);
    }

    #[test]
    fn an_instance_switches_variant_and_keeps_its_changes() {
        let mut e = editor();
        let (set, a, b) = set(&mut e);
        let page = e.page();
        let i = e.create_instance(set, page, Vec2::new(0., 500.)).unwrap();
        assert_eq!(instance_component(e.node(i).unwrap()), Some(a));
        let label = children(&e, i)[0];
        e.edit_nodes(&[label], |n| n.opacity = 0.3).unwrap();
        e.edit_nodes(&[b], |n| n.fills = vec![Paint::solid(Color::BLACK)]).unwrap();
        one_step(&mut e, |e| e.set_instance_property(&[i], "Size", PropValue::Variant("L".into())).unwrap());
        assert_eq!(instance_component(e.node(i).unwrap()), Some(b));
        assert_eq!(e.node(children(&e, i)[0]).unwrap().opacity, 0.3);
        assert_eq!(e.node(i).unwrap().fills, [Paint::solid(Color::BLACK)]);
        assert_eq!(e.instance_properties(i).unwrap()[0].value, PropValue::Variant("L".into()));
        refused(&mut e, |e| e.set_instance_property(&[i], "Size", PropValue::Variant("Nope".into())));
        refused(&mut e, |e| e.set_instance_property(&[i], "Colour", PropValue::Variant("L".into())));
        refused(&mut e, |e| e.set_instance_property(&[label], "Size", PropValue::Variant("L".into())));
        one_step(&mut e, |e| e.reset_instance_property(&[i], "Size").unwrap());
        assert_eq!(instance_component(e.node(i).unwrap()), Some(a));
        round_trip(&e);
    }

    #[test]
    fn a_removed_variant_hands_its_instances_to_the_nearest_one() {
        let mut e = editor();
        let (set, a, b) = set(&mut e);
        e.add_variant_property(set, "State", "Rest").unwrap();
        let c = e.add_variant(b).unwrap();
        e.set_variant_value(c, "Size", "L").unwrap_err();
        e.set_variant_value(c, "State", "Hover").unwrap();
        e.set_variant_value(c, "Size", "L").unwrap();
        let page = e.page();
        let i = e.create_instance(c, page, Vec2::new(0., 500.)).unwrap();
        let label = children(&e, i)[0];
        e.edit_nodes(&[label], |n| n.opacity = 0.3).unwrap();
        one_step(&mut e, |e| e.remove_variant(c).unwrap());
        assert_eq!(instance_component(e.node(i).unwrap()), Some(b));
        assert_eq!(e.node(children(&e, i)[0]).unwrap().opacity, 0.3);
        assert_eq!(options(&e, set, "State"), ["Rest"]);
        e.remove_variant(b).unwrap();
        assert_eq!(instance_component(e.node(i).unwrap()), Some(a));
        refused(&mut e, |e| e.remove_variant(a));
        refused(&mut e, |e| e.remove_variant(i));
        round_trip(&e);
    }

    #[test]
    fn properties_and_values_are_renamed_and_removed_everywhere() {
        let mut e = editor();
        let (set, a, b) = set(&mut e);
        one_step(&mut e, |e| e.add_variant_property(a, "State", "Rest").unwrap());
        assert_eq!(names(&e, set), ["Size=S, State=Rest", "Size=L, State=Rest"]);
        refused(&mut e, |e| e.add_variant_property(set, "State", "x"));
        refused(&mut e, |e| e.add_variant_property(set, "a=b", "x"));
        refused(&mut e, |e| e.add_variant_property(set, "a", " "));
        one_step(&mut e, |e| e.rename_variant_value(set, "Size", "L", "Large").unwrap());
        assert_eq!(options(&e, set, "Size"), ["S", "Large"]);
        refused(&mut e, |e| e.rename_variant_value(set, "Size", "Large", "S"));
        refused(&mut e, |e| e.rename_variant_value(set, "Size", "Huge", "M"));
        one_step(&mut e, |e| e.move_variant_value(set, "Size", "Large", 0).unwrap());
        assert_eq!(options(&e, set, "Size"), ["Large", "S"]);
        one_step(&mut e, |e| e.rename_component_property(set, "Size", "Scale").unwrap());
        assert_eq!(names(&e, set), ["Scale=S, State=Rest", "Scale=Large, State=Rest"]);
        refused(&mut e, |e| e.rename_component_property(set, "Scale", "State"));
        refused(&mut e, |e| e.delete_component_property(set, "Scale"));
        one_step(&mut e, |e| e.delete_component_property(b, "State").unwrap());
        assert_eq!(names(&e, set), ["Scale=S", "Scale=Large"]);
        refused(&mut e, |e| e.delete_component_property(set, "Scale"));
        refused(&mut e, |e| e.set_variant_value(b, "Scale", "S"));
        one_step(&mut e, |e| e.set_property_default(set, "Scale", PropValue::Variant("Large".into())).unwrap());
        let page = e.page();
        let i = e.create_instance(set, page, Vec2::new(0., 500.)).unwrap();
        assert_eq!(instance_component(e.node(i).unwrap()), Some(b));
        round_trip(&e);
    }
}
