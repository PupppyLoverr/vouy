//! Component properties: what an instance lets people change without touching its layers.

use vds_doc::{
    ComponentPropDef, NodeId, NodeKind, OverrideField, PropKind, PropValue, components_of, holder_of, instance_component, is_library_node, is_linked,
    is_top_instance, prop_defs, prop_value, variant_set, would_nest_in_itself,
};
use vds_engine::components::{instance_shapes, settle_instance};
use vds_engine::layout;

use super::layers::refit_texts;
use super::variants::{MAX_NAME, check_free, edit_def, no_property, remove_property, rename_property};
use super::*;
use crate::editor::{EditError, EditResult, Editor};

const MAX_TEXT: usize = 100_000;

/// A property as its component defines it.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentProperty {
    pub name: String,
    pub kind: PropKind,
    pub default: PropValue,
    /// The layers that show it, and in what way. Empty for a variant property.
    pub layers: Vec<(NodeId, OverrideField)>,
}

/// A property as one instance shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceProperty {
    pub name: String,
    pub kind: PropKind,
    pub default: PropValue,
    pub value: PropValue,
    /// Whether the instance has a value of its own. Always false for a variant property.
    pub changed: bool,
}

impl Editor {
    /// The properties of a component or a set. A variant has those of its set.
    pub fn component_properties(&self, id: NodeId) -> EditResult<Vec<ComponentProperty>> {
        let doc = &self.doc;
        let owner = property_owner(doc, id)?;
        let mut out: Vec<ComponentProperty> = get(doc, owner)?
            .component
            .props
            .iter()
            .map(|d| ComponentProperty { name: d.name.clone(), kind: d.kind.clone(), default: d.default.clone(), layers: Vec::new() })
            .collect();
        doc.walk(owner, |n, _| {
            if !is_linked(n) || is_top_instance(n) {
                for (field, name) in &n.component.bindings {
                    if let Some(p) = out.iter_mut().find(|p| p.name == *name) {
                        p.layers.push((n.id, *field));
                    }
                }
            }
        });
        Ok(out)
    }

    /// Adds a property that shows or hides, writes or swaps layers. Properties that tell
    /// variants apart come from [`Editor::add_variant_property`].
    pub fn add_component_property(&mut self, id: NodeId, name: &str, kind: PropKind, default: PropValue) -> EditResult {
        let name = check_name(name)?;
        check_text(&default)?;
        self.transact_at_rest(|doc, tx| {
            let owner = property_owner(doc, id)?;
            check_free(doc, owner, &name)?;
            let cmd = vds_doc::add_component_property(doc, owner, &name, kind, default).map_err(plain)?;
            run(doc, tx, owner, cmd)
        })?;
        Ok(())
    }

    /// Makes a property out of what a layer of a main component shows now and ties the layer to
    /// it: `Visible`, `Characters` of a text or `MainComponent` of an instance. Without `name` it
    /// is named after the layer. Returns the name.
    pub fn create_property_from_layer(&mut self, layer_id: NodeId, field: OverrideField, name: Option<&str>) -> EditResult<String> {
        let name = name.map(check_name).transpose()?;
        let (name, _) = self.transact_at_rest(|doc, tx| {
            let n = layer(doc, layer_id)?;
            let comp = vds_doc::enclosing_component(doc, layer_id).ok_or_else(outside)?;
            let owner = property_owner(doc, comp)?;
            let (kind, default) = match (field, &n.kind) {
                (OverrideField::Visible, _) => (PropKind::Boolean, PropValue::Bool(n.visible)),
                (OverrideField::Characters, NodeKind::Text(t)) => (PropKind::Text, PropValue::Text(t.content.clone())),
                (OverrideField::MainComponent, NodeKind::Instance { component: Some(c), .. }) => {
                    (PropKind::InstanceSwap { preferred: Vec::new() }, PropValue::Instance(*c))
                }
                _ => return Err(EditError::invalid("This cannot be a property of this layer.")),
            };
            let name = match name {
                Some(name) => {
                    check_free(doc, owner, &name)?;
                    name
                }
                None => {
                    let base = check_name(&n.name.chars().take(MAX_NAME / 2).map(|c| if matches!(c, ',' | '=') { ' ' } else { c }).collect::<String>());
                    let base = base.unwrap_or_else(|_| kind_name(&n.kind).into());
                    let names: Vec<String> =
                        std::iter::once(base.clone()).chain((2..).map(|i| format!("{base} {i}")).take(get(doc, owner)?.component.props.len() + 1)).collect();
                    names.into_iter().find(|n| check_free(doc, owner, n).is_ok()).ok_or_else(|| no_property(&base))?
                }
            };
            let cmd = vds_doc::add_component_property(doc, owner, &name, kind, default).map_err(plain)?;
            run(doc, tx, owner, cmd)?;
            let cmd = vds_doc::bind_component_property(doc, layer_id, field, Some(&name)).map_err(plain)?;
            run(doc, tx, owner, cmd)?;
            Ok(name)
        })?;
        Ok(name)
    }

    pub fn rename_component_property(&mut self, id: NodeId, name: &str, new: &str) -> EditResult {
        let new = check_name(new)?;
        self.transact_at_rest(|doc, tx| {
            let owner = property_owner(doc, id)?;
            let def = definition(doc, owner, name)?;
            if new == name {
                return Ok(());
            }
            check_free(doc, owner, &new)?;
            if matches!(def.kind, PropKind::Variant { .. }) {
                rename_property(doc, tx, owner, name, &new);
                return Ok(());
            }
            let cmd = vds_doc::update_component_property(doc, owner, name, Some(&new), None).map_err(plain)?;
            run(doc, tx, owner, cmd)
        })?;
        Ok(())
    }

    /// Changes what instances without a value of their own show. For a variant property it is
    /// the variant that new instances of the set start with.
    pub fn set_property_default(&mut self, id: NodeId, name: &str, default: PropValue) -> EditResult {
        check_text(&default)?;
        self.transact_at_rest(|doc, tx| {
            let owner = property_owner(doc, id)?;
            let def = definition(doc, owner, name)?;
            if let PropKind::Variant { options } = &def.kind {
                if !matches!(&default, PropValue::Variant(v) if options.contains(v)) {
                    return Err(EditError::invalid(format!("{name} does not have that value.")));
                }
                edit_def(doc, tx, owner, name, |def| def.default = default);
                return Ok(());
            }
            let cmd = vds_doc::update_component_property(doc, owner, name, None, Some(default)).map_err(plain)?;
            run(doc, tx, owner, cmd)?;
            for comp in components_of(doc, owner) {
                refit_texts(doc, tx, comp);
                layout::relayout_around(doc, &mut tx.ed, comp);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// The components that the list for swapping shows first. An empty list shows all alike.
    pub fn set_preferred_components(&mut self, id: NodeId, name: &str, preferred: &[NodeId]) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            let owner = property_owner(doc, id)?;
            if !matches!(definition(doc, owner, name)?.kind, PropKind::InstanceSwap { .. }) {
                return Err(EditError::invalid(format!("{name} does not swap a component.")));
            }
            let mut list = Vec::new();
            for p in preferred {
                push_new(&mut list, shown_component(doc, *p, &[])?);
            }
            edit_def(doc, tx, owner, name, |def| def.kind = PropKind::InstanceSwap { preferred: list });
            Ok(())
        })?;
        Ok(())
    }

    /// Moves a property to another place in the list.
    pub fn move_component_property(&mut self, id: NodeId, name: &str, index: usize) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            let owner = property_owner(doc, id)?;
            definition(doc, owner, name)?;
            if let Some(n) = tx.ed.node(doc, owner)
                && let Some(from) = n.component.props.iter().position(|d| d.name == name)
            {
                let def = n.component.props.remove(from);
                let to = index.min(n.component.props.len());
                n.component.props.insert(to, def);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Deletes a property. Instances keep what they show, as a change of the layer.
    pub fn delete_component_property(&mut self, id: NodeId, name: &str) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            let owner = property_owner(doc, id)?;
            if matches!(definition(doc, owner, name)?.kind, PropKind::Variant { .. }) {
                return remove_property(doc, tx, owner, name);
            }
            let cmd = vds_doc::delete_component_property(doc, owner, name).map_err(plain)?;
            run(doc, tx, owner, cmd)
        })?;
        Ok(())
    }

    /// Ties a layer of a main component to a property, or with `None` cuts the tie. The layer
    /// then shows the default. Changes that instances already have become their values.
    pub fn bind_property(&mut self, layer_id: NodeId, field: OverrideField, name: Option<&str>) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            layer(doc, layer_id)?;
            let comp = vds_doc::enclosing_component(doc, layer_id).ok_or_else(outside)?;
            if !matches!(field, OverrideField::Visible | OverrideField::Characters | OverrideField::MainComponent) {
                return Err(EditError::invalid("A property can show or hide a layer, write a text or swap an instance."));
            }
            if let Some(name) = name {
                definition(doc, property_owner(doc, comp)?, name)?;
            }
            let cmd = vds_doc::bind_component_property(doc, layer_id, field, name).map_err(plain)?;
            run(doc, tx, comp, cmd)?;
            refit_texts(doc, tx, comp);
            layout::relayout_around(doc, &mut tx.ed, comp);
            Ok(())
        })?;
        Ok(())
    }

    /// The properties of an instance with their values, in the order of the component.
    pub fn instance_properties(&self, id: NodeId) -> EditResult<Vec<InstanceProperty>> {
        let doc = &self.doc;
        let n = layer(doc, id)?;
        let Some(comp) = instance_component(n) else { return Ok(Vec::new()) };
        let defs = prop_defs(doc, comp);
        Ok(defs
            .into_iter()
            .map(|d| {
                let value = prop_value(doc, id, &d);
                InstanceProperty { changed: n.component.values.contains_key(&d.name), name: d.name, kind: d.kind, default: d.default, value }
            })
            .collect())
    }

    /// Sets a property on instances. For a variant property the instance shows the variant with
    /// that value that is most like the one before, and keeps its changes on matching layers.
    pub fn set_instance_property(&mut self, ids: &[NodeId], name: &str, value: PropValue) -> EditResult {
        check_text(&value)?;
        self.each_instance(ids, |doc, tx, id| set_value(doc, tx, id, name, Some(value.clone())))
    }

    /// Puts a property of instances back to its default.
    pub fn reset_instance_property(&mut self, ids: &[NodeId], name: &str) -> EditResult {
        self.each_instance(ids, |doc, tx, id| set_value(doc, tx, id, name, None))
    }
}

pub(super) fn set_value(doc: &mut Document, tx: &mut Tx, id: NodeId, name: &str, value: Option<PropValue>) -> EditResult {
    let comp = instance_component(get(doc, id)?).ok_or_else(|| EditError::invalid("This instance has no main component."))?;
    let def = prop_defs(doc, comp).into_iter().find(|d| d.name == name).ok_or_else(|| no_property(name))?;
    let value = match (&def.kind, value) {
        (PropKind::InstanceSwap { .. }, Some(PropValue::Instance(c))) => Some(PropValue::Instance(shown_component(doc, c, &[])?)),
        (_, value) => value,
    };
    let was = instance_shapes(doc, id);
    let cmd = vds_doc::set_instance_property(doc, id, name, value).map_err(plain)?;
    tx.cmd(doc, cmd)?;
    settle_instance(doc, &mut tx.ed, id, &was);
    Ok(())
}

/// Runs a command that brings the instances of a component up to date, then lays them out again.
pub(super) fn run(doc: &mut Document, tx: &mut Tx, owner: NodeId, cmd: Command) -> EditResult {
    let owner = variant_set(doc, owner).unwrap_or(owner);
    let mut instances: Vec<NodeId> = components_of(doc, owner).into_iter().flat_map(|c| vds_doc::instances_of(doc, c)).collect();
    doc.walk(owner, |n, _| instances.extend(is_top_instance(n).then_some(n.id)));
    run_around(doc, tx, &instances, cmd)
}

/// Runs a command that changes `instances`, then lays them out again.
pub(super) fn run_around(doc: &mut Document, tx: &mut Tx, instances: &[NodeId], cmd: Command) -> EditResult {
    let was: Vec<_> = instances.iter().map(|id| instance_shapes(doc, *id)).collect();
    tx.cmd(doc, cmd)?;
    for (id, was) in instances.iter().zip(&was) {
        settle_instance(doc, &mut tx.ed, *id, was);
    }
    Ok(())
}

/// The property that decides which component a layer in an instance shows, with the instance that holds it.
pub(super) fn swap_property(doc: &Document, id: NodeId) -> Option<(NodeId, String)> {
    let name = doc.get(id)?.component.bindings.get(&OverrideField::MainComponent)?.clone();
    let holder = holder_of(doc, id);
    let known = |h: NodeId| prop_defs(doc, instance_component(doc.get(h)?)?).into_iter().any(|d| d.name == name).then_some(h);
    if holder != id { known(holder).map(|h| (h, name)) } else { None }
}

/// The component that `id` stands for: itself, or for a set the variant that is most like
/// `values`, else the one with the default values.
pub(super) fn shown_component(doc: &Document, id: NodeId, values: &[(String, String)]) -> EditResult<NodeId> {
    let not_main = || EditError::invalid("This layer is not a main component.");
    let n = get(doc, id)?;
    match n.kind {
        NodeKind::Component(_) => Ok(id),
        NodeKind::ComponentSet(_) => {
            let default = |d: &ComponentPropDef| match (&d.kind, &d.default) {
                (PropKind::Variant { .. }, PropValue::Variant(v)) => Some((d.name.clone(), v.clone())),
                _ => None,
            };
            let mut want: Vec<(String, String)> = n.component.props.iter().filter_map(default).collect();
            for (k, v) in &mut want {
                if let Some((_, own)) = values.iter().find(|(name, _)| name == k) {
                    *v = own.clone();
                }
            }
            vds_doc::nearest_variant(doc, id, &want, &[]).ok_or_else(not_main)
        }
        _ => Err(not_main()),
    }
}

/// Where the properties of a component are kept: its set, if it is a variant.
pub(super) fn property_owner(doc: &Document, id: NodeId) -> EditResult<NodeId> {
    let n = get(doc, id)?;
    if !is_main(n) {
        return Err(EditError::invalid("Select a component or a set."));
    }
    if is_library_node(doc, id) {
        return Err(in_library());
    }
    Ok(variant_set(doc, id).unwrap_or(id))
}

pub(super) fn in_library() -> EditError {
    EditError::invalid("This component comes from a library. Change it in the library file.")
}

fn definition(doc: &Document, owner: NodeId, name: &str) -> EditResult<ComponentPropDef> {
    get(doc, owner)?.component.props.iter().find(|d| d.name == name).cloned().ok_or_else(|| no_property(name))
}

fn outside() -> EditError {
    EditError::invalid("Select a layer of a main component.")
}

/// Names and values stand in the names of variants, where `,` and `=` have a meaning.
pub(super) fn check_name(name: &str) -> EditResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(EditError::invalid("Enter a name."));
    }
    if name.contains([',', '=']) || name.chars().any(char::is_control) {
        return Err(EditError::invalid("A name cannot have a comma or an equals sign."));
    }
    if name.chars().count() > MAX_NAME {
        return Err(EditError::invalid("This name is too long."));
    }
    Ok(name.to_string())
}

fn check_text(value: &PropValue) -> EditResult {
    match value {
        PropValue::Text(t) if t.len() > MAX_TEXT => Err(EditError::invalid("This text is too long.")),
        _ => Ok(()),
    }
}

/// Errors of the document model as a sentence.
fn plain(e: vds_doc::DocError) -> EditError {
    let text = match &e {
        vds_doc::DocError::InvalidComponent(m) => m.clone(),
        e => e.to_string(),
    };
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
    EditError::invalid(format!("{first}{}.", chars.as_str().trim_end_matches('.')))
}

pub(super) fn nests(doc: &Document, component: NodeId, parent: Option<NodeId>) -> EditResult {
    match would_nest_in_itself(doc, component, parent) {
        true => Err(EditError::invalid("A component cannot hold an instance of itself.")),
        false => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::Vec2;

    /// A component with a label, an icon that is an instance, and what the icon can be swapped for.
    fn button(e: &mut Editor) -> [NodeId; 5] {
        let page = e.page();
        let icons = [600., 700.].map(|x| {
            let f = frame(e, page, x, 0., 16., 16.);
            e.create_component(f).unwrap()
        });
        let f = frame(e, page, 0., 0., 100., 40.);
        let label = text(e, f, "Label");
        e.create_component(f).unwrap();
        let icon = e.create_instance(icons[0], f, Vec2::new(70., 10.)).unwrap();
        [f, label, icon, icons[0], icons[1]]
    }

    fn content(e: &Editor, id: NodeId) -> String {
        match &e.node(id).unwrap().kind {
            NodeKind::Text(t) => t.content.clone(),
            _ => panic!(),
        }
    }

    fn write(e: &mut Editor, id: NodeId, text: &str) {
        e.edit_nodes(&[id], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.content = text.into();
            }
        })
        .unwrap();
    }

    fn value(e: &Editor, id: NodeId, name: &str) -> (PropValue, bool) {
        let p = e.instance_properties(id).unwrap().into_iter().find(|p| p.name == name).unwrap();
        (p.value, p.changed)
    }

    #[test]
    fn a_layer_becomes_a_property_that_instances_set() {
        let mut e = editor();
        let page = e.page();
        let [main, label, icon, _, other] = button(&mut e);
        let i = e.create_instance(main, page, Vec2::new(0., 200.)).unwrap();
        let j = e.create_instance(main, page, Vec2::new(0., 300.)).unwrap();
        let [copy, copied_icon] = children(&e, i)[..] else { panic!() };
        let text = one_step(&mut e, |e| e.create_property_from_layer(label, OverrideField::Characters, Some("Text")).unwrap());
        let shown = e.create_property_from_layer(icon, OverrideField::Visible, None).unwrap();
        let swap = e.create_property_from_layer(icon, OverrideField::MainComponent, Some("Icon to show")).unwrap();
        let list = e.component_properties(main).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!((list[0].name.as_str(), &list[0].layers), ("Text", &vec![(label, OverrideField::Characters)]));

        one_step(&mut e, |e| e.set_instance_property(&[i], &text, PropValue::Text("Buy".into())).unwrap());
        assert_eq!((content(&e, copy), content(&e, children(&e, j)[0])), ("Buy".into(), "Label".into()));
        one_step(&mut e, |e| e.set_instance_property(&[i], &shown, PropValue::Bool(false)).unwrap());
        assert!(!e.node(copied_icon).unwrap().visible);
        one_step(&mut e, |e| e.set_instance_property(&[i], &swap, PropValue::Instance(other)).unwrap());
        assert_eq!(instance_component(e.node(copied_icon).unwrap()), Some(other));
        assert_eq!(value(&e, i, &text), (PropValue::Text("Buy".into()), true));
        refused(&mut e, |e| e.set_instance_property(&[i], &text, PropValue::Bool(true)));
        refused(&mut e, |e| e.set_instance_property(&[i], &swap, PropValue::Instance(main)));
        refused(&mut e, |e| e.set_instance_property(&[i], &swap, PropValue::Instance(label)));
        refused(&mut e, |e| e.set_instance_property(&[i], &text, PropValue::Text("x".repeat(MAX_TEXT + 1))));

        one_step(&mut e, |e| e.set_property_default(main, &text, PropValue::Text("Send".into())).unwrap());
        assert_eq!((content(&e, label), content(&e, copy), content(&e, children(&e, j)[0])), ("Send".into(), "Buy".into(), "Send".into()));
        let back = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&back.nodes).unwrap(), serde_json::to_value(&e.doc.nodes).unwrap());
        for name in [&text, &shown, &swap] {
            one_step(&mut e, |e| e.reset_instance_property(&[i], name).unwrap());
        }
        assert_eq!((content(&e, copy), e.node(copied_icon).unwrap().visible), ("Send".into(), true));
        assert_ne!(instance_component(e.node(copied_icon).unwrap()), Some(other));
    }

    #[test]
    fn writing_in_a_bound_layer_sets_the_property() {
        let mut e = editor();
        let page = e.page();
        let [main, label, icon, _, other] = button(&mut e);
        e.create_property_from_layer(label, OverrideField::Characters, Some("Text")).unwrap();
        e.create_property_from_layer(icon, OverrideField::MainComponent, Some("Icon")).unwrap();
        let i = e.create_instance(main, page, Vec2::new(0., 200.)).unwrap();
        let [copy, copied_icon] = children(&e, i)[..] else { panic!() };
        write(&mut e, copy, "Mine");
        assert_eq!(value(&e, i, "Text"), (PropValue::Text("Mine".into()), true));
        write(&mut e, label, "New");
        assert_eq!(e.component_properties(main).unwrap()[0].default, PropValue::Text("New".into()));
        assert_eq!(content(&e, copy), "Mine");
        one_step(&mut e, |e| e.swap_instance(copied_icon, other).unwrap());
        assert_eq!(value(&e, i, "Icon"), (PropValue::Instance(other), true));
        e.reset_instance(&[i]).unwrap();
        assert_eq!(content(&e, children(&e, i)[0]), "New");
    }

    #[test]
    fn deleting_or_cutting_a_property_keeps_the_look() {
        let mut e = editor();
        let page = e.page();
        let [main, label, _, _, _] = button(&mut e);
        let i = e.create_instance(main, page, Vec2::new(0., 200.)).unwrap();
        let copy = children(&e, i)[0];
        write(&mut e, copy, "Mine");
        e.add_component_property(main, "Text", PropKind::Text, PropValue::Text("Default".into())).unwrap();
        one_step(&mut e, |e| e.bind_property(label, OverrideField::Characters, Some("Text")).unwrap());
        assert_eq!((content(&e, label), content(&e, copy)), ("Default".into(), "Mine".into()));
        assert_eq!(value(&e, i, "Text"), (PropValue::Text("Mine".into()), true));
        one_step(&mut e, |e| e.bind_property(label, OverrideField::Characters, None).unwrap());
        write(&mut e, label, "Later");
        assert_eq!(content(&e, copy), "Mine");
        e.bind_property(label, OverrideField::Characters, Some("Text")).unwrap();
        one_step(&mut e, |e| e.rename_component_property(main, "Text", "Label").unwrap());
        assert_eq!(value(&e, i, "Label"), (PropValue::Text("Mine".into()), true));
        one_step(&mut e, |e| e.delete_component_property(main, "Label").unwrap());
        write(&mut e, label, "Even later");
        assert_eq!(content(&e, copy), "Mine");
        assert!(e.component_properties(main).unwrap().is_empty());
    }

    #[test]
    fn detaching_keeps_what_a_nested_instance_shows() {
        let mut e = editor();
        let page = e.page();
        let icon = frame(&mut e, page, 0., 0., 80., 60.);
        let dot = rect(&mut e, icon, 10., 10., 20., 20.);
        e.create_component(icon).unwrap();
        let name = e.create_property_from_layer(dot, OverrideField::Visible, None).unwrap();
        let card = frame(&mut e, page, 100., 0., 80., 60.);
        let inner = e.create_instance(icon, card, Vec2::new(110., 10.)).unwrap();
        e.set_instance_property(&[inner], &name, PropValue::Bool(false)).unwrap();
        e.create_component(card).unwrap();
        let i = e.create_instance(card, page, Vec2::new(300., 0.)).unwrap();
        e.detach(&[i]).unwrap();
        let nested = children(&e, i)[0];
        let copy = children(&e, nested)[0];
        assert!(!e.node(copy).unwrap().visible);
        e.edit_nodes(&[dot], |n| n.opacity = 0.5).unwrap();
        assert!(!e.node(copy).unwrap().visible, "still hidden after the main component changed");
        assert_eq!(e.instance_properties(nested).unwrap()[0].value, PropValue::Bool(false));
    }

    #[test]
    fn a_new_property_leaves_the_layout_of_instances_alone() {
        let mut e = editor();
        let page = e.page();
        let icon = frame(&mut e, page, 0., 0., 80., 60.);
        rect(&mut e, icon, 10., 10., 20., 20.);
        e.create_component(icon).unwrap();
        let card = frame(&mut e, page, 100., 0., 80., 60.);
        e.create_instance(icon, card, Vec2::new(110., 10.)).unwrap();
        text(&mut e, card, "some words");
        e.create_component(card).unwrap();
        let i = e.create_instance(card, page, Vec2::new(300., 0.)).unwrap();
        e.set_auto_layout(i, Some(vds_doc::AutoLayout { direction: vds_doc::LayoutDirection::Vertical, ..Default::default() })).unwrap();
        let inner = children(&e, i)[0];
        let before = world(&e, inner);
        e.create_property_from_layer(icon, OverrideField::Visible, None).unwrap();
        assert_eq!(world(&e, inner), before);
    }

    #[test]
    fn wrong_properties_are_refused() {
        let mut e = editor();
        let page = e.page();
        let [main, label, icon, first, _] = button(&mut e);
        e.add_component_property(main, "On", PropKind::Boolean, PropValue::Bool(true)).unwrap();
        refused(&mut e, |e| e.add_component_property(main, "On", PropKind::Boolean, PropValue::Bool(true)));
        refused(&mut e, |e| e.add_component_property(main, " ", PropKind::Boolean, PropValue::Bool(true)));
        refused(&mut e, |e| e.add_component_property(main, "a,b", PropKind::Boolean, PropValue::Bool(true)));
        refused(&mut e, |e| e.add_component_property(main, "Text", PropKind::Text, PropValue::Bool(true)));
        refused(&mut e, |e| e.add_component_property(main, "V", PropKind::Variant { options: vec![] }, PropValue::Variant("a".into())));
        refused(&mut e, |e| e.add_component_property(label, "Text", PropKind::Text, PropValue::Text(String::new())));
        refused(&mut e, |e| e.bind_property(label, OverrideField::Characters, Some("On")));
        refused(&mut e, |e| e.bind_property(label, OverrideField::Fills, Some("On")));
        refused(&mut e, |e| e.bind_property(label, OverrideField::Visible, Some("Off")));
        refused(&mut e, |e| e.set_property_default(main, "On", PropValue::Text("a".into())));
        refused(&mut e, |e| e.set_property_default(main, "Off", PropValue::Bool(true)));
        refused(&mut e, |e| e.set_preferred_components(main, "On", &[first]));
        refused(&mut e, |e| e.create_property_from_layer(label, OverrideField::MainComponent, None));
        let i = e.create_instance(main, page, Vec2::new(0., 200.)).unwrap();
        let copy = children(&e, i)[0];
        refused(&mut e, |e| e.create_property_from_layer(copy, OverrideField::Characters, None));
        let name = e.create_property_from_layer(icon, OverrideField::MainComponent, None).unwrap();
        one_step(&mut e, |e| e.set_preferred_components(main, &name, &[first, first]).unwrap());
        assert_eq!(e.component_properties(main).unwrap()[1].kind, PropKind::InstanceSwap { preferred: vec![first] });
        refused(&mut e, |e| e.set_preferred_components(main, &name, &[label]));
        one_step(&mut e, |e| e.move_component_property(main, &name, 0).unwrap());
        assert_eq!(e.component_properties(main).unwrap()[0].name, name);
    }
}
