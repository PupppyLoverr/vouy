//! `design_component`: components, variants, properties and instances.

use serde_json::{Value, json};
use vds_doc::{NodeId, NodeKind, OverrideField, PropKind, PropValue};

use super::extra::{float, name_schema, text};
use super::look::number;
use super::operation::{Actions, Applied, BIG, Finder, ids_schema, one_of, range, target_schema};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::Placement;

pub const ACTIONS: &Actions = &[
    ("create", &["id"], &["name"]),
    ("instance", &["component"], &["parent", "x", "y", "name"]),
    ("detach", &["ids"], &[]),
    ("swap", &["ids", "component"], &[]),
    ("combine", &["ids"], &["name"]),
    ("add_variant", &["id"], &[]),
    ("remove_variant", &["id"], &[]),
    ("set_variant", &["id", "property", "value"], &[]),
    ("add_variant_property", &["id", "property", "value"], &[]),
    ("add_property", &["id", "field"], &["property"]),
    ("bind_property", &["id", "field", "property"], &[]),
    ("rename_property", &["id", "property", "name"], &[]),
    ("delete_property", &["id", "property"], &[]),
    ("set_property", &["ids", "property", "value"], &[]),
    ("reset", &["ids"], &["property"]),
    ("push", &["id"], &[]),
    ("describe", &["id"], &["description", "link"]),
];

pub fn fields() -> Value {
    json!({
        "action": "create makes a layer a component and instance adds a linked copy of a component or set. combine makes components the variants of one set. \
            add_property lets instances change a field of the layer id, bind_property ties the field to a property that exists. \
            set_property sets a value on instances, or the default on components. reset gives up the changes of instances, push writes them to the component",
        "id": target_schema("The layer, component, variant or instance. For list: only this component or instance"),
        "ids": ids_schema(),
        "component": target_schema("Id of the component or set"),
        "parent": target_schema("For instance: id of the frame, group or page to put it in"),
        "x": range(-BIG, BIG, "For instance"), "y": range(-BIG, BIG, "For instance"),
        "name": name_schema("New name"),
        "property": name_schema("Name of the property"),
        "field": one_of(&["visible", "text", "component"], "What the property changes on the layer"),
        "value": {"description": "A text, true or false, the name of a variant value, or the id of a component",
            "anyOf": [{"type": "string", "maxLength": 100_000}, {"type": "boolean"}, {"type": "integer", "minimum": 1}]},
        "description": {"type": "string", "maxLength": 10_000},
        "link": {"type": "string", "maxLength": 2000, "description": "Web page about the component"}
    })
}

fn field(args: &Value) -> OverrideField {
    match text(args, "field") {
        "text" => OverrideField::Characters,
        "component" => OverrideField::MainComponent,
        _ => OverrideField::Visible,
    }
}

fn value(e: &Editor, args: &Value, kind: &PropKind, find: &Finder) -> EditResult<PropValue> {
    let v = &args["value"];
    let wrong = |what: &str| EditError::invalid(format!("The property \"{}\" takes {what}.", text(args, "property")));
    match kind {
        PropKind::Boolean => v.as_bool().map(PropValue::Bool).ok_or_else(|| wrong("true or false")),
        PropKind::Text => v.as_str().map(|s| PropValue::Text(s.into())).ok_or_else(|| wrong("a text")),
        PropKind::Variant { options } => match v.as_str().filter(|s| options.iter().any(|o| o == s)) {
            Some(option) => Ok(PropValue::Variant(option.into())),
            None => Err(wrong(&format!("one of {}", options.join(", ")))),
        },
        PropKind::InstanceSwap { .. } if v.is_boolean() => Err(wrong("the id of a component")),
        PropKind::InstanceSwap { .. } => find.node_in(e, args, "value").map(PropValue::Instance),
    }
}

/// Sets a property on instances, or its default on components.
fn set_property(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Vec<NodeId>> {
    let ids = find.layers(e, args)?;
    let name = text(args, "property");
    for id in &ids {
        let instance = matches!(e.node(*id)?.kind, NodeKind::Instance { .. });
        let kinds: Vec<(String, PropKind)> = match instance {
            true => e.instance_properties(*id)?.into_iter().map(|p| (p.name, p.kind)).collect(),
            false => e.component_properties(*id)?.into_iter().map(|p| (p.name, p.kind)).collect(),
        };
        let Some((_, kind)) = kinds.iter().find(|(n, _)| n == name) else {
            let known: Vec<&str> = kinds.iter().map(|(n, _)| n.as_str()).collect();
            let known = if known.is_empty() { "It has none.".into() } else { format!("It has {}.", known.join(", ")) };
            return Err(EditError::invalid(format!("Layer {} has no property \"{name}\". {known}", id.0)));
        };
        let v = value(e, args, kind, find)?;
        if instance { e.set_instance_property(&[*id], name, v)? } else { e.set_property_default(*id, name, v)? }
    }
    Ok(ids)
}

pub fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let action = text(args, "action");
    let property = text(args, "property");
    let one = |e: &Editor| find.node_in(e, args, "id");
    let ids = match action {
        "create" => vec![e.create_component(one(e)?)?],
        "instance" => {
            let (component, parent) = (find.node_in(e, args, "component")?, find.node_in(e, args, "parent")?);
            let id = e.insert_component_into(component, parent, None)?;
            let at = Placement { x: Some(float(args, "x").unwrap_or(0.)), y: Some(float(args, "y").unwrap_or(0.)), ..Default::default() };
            // In an auto layout the layout places it, unless a place is asked for.
            let flows = e.node(parent)?.kind.frame_props().is_some_and(|f| f.auto_layout.is_some());
            if !flows || args.get("x").is_some() || args.get("y").is_some() {
                e.place(&[id], at)?;
            }
            vec![id]
        }
        "swap" => {
            let ids = find.layers(e, args)?;
            let to = find.node_in(e, args, "component")?;
            ids.iter().try_for_each(|id| e.swap_instance(*id, to))?;
            ids
        }
        "combine" => {
            let ids = find.layers(e, args)?;
            vec![e.combine_as_variants(&ids)?]
        }
        "add_variant" => vec![e.add_variant(one(e)?)?],
        "remove_variant" => {
            e.remove_variant(one(e)?)?;
            Vec::new()
        }
        "set_variant" | "add_variant_property" => {
            let id = one(e)?;
            let value = args["value"].as_str().ok_or_else(|| EditError::invalid("The value of a variant is a text."))?;
            if action == "set_variant" {
                e.set_variant_value(id, property, value)?
            } else {
                e.add_variant_property(id, property, value)?
            }
            vec![id]
        }
        "add_property" => {
            let id = one(e)?;
            let name = e.create_property_from_layer(id, field(args), args["property"].as_str())?;
            return Ok(Applied { key: Some(("property", name)), ..Applied::of(vec![id]) });
        }
        "set_property" => set_property(e, args, find)?,
        "reset" => {
            let ids = find.layers(e, args)?;
            if property.is_empty() {
                e.reset_instance(&ids)?
            } else {
                e.reset_instance_property(&ids, property)?
            }
            ids
        }
        "detach" => {
            let ids = find.layers(e, args)?;
            e.detach(&ids)?;
            ids
        }
        _ => {
            let id = one(e)?;
            match action {
                "bind_property" => e.bind_property(id, field(args), Some(property))?,
                "rename_property" => e.rename_component_property(id, property, text(args, "name"))?,
                "delete_property" => e.delete_component_property(id, property)?,
                "push" => e.push_changes_to_main(id)?,
                _ => {
                    let all = e.assets();
                    let old = all.iter().find(|a| a.id == id || a.variants.iter().any(|v| v.0 == id));
                    let keep = |key: &str, old: Option<&String>| args[key].as_str().map(String::from).or(old.cloned()).unwrap_or_default();
                    let (description, link) = (keep("description", old.map(|a| &a.description)), keep("link", old.map(|a| &a.link)));
                    e.set_component_info(id, &description, &link)?;
                }
            }
            vec![id]
        }
    };
    if let (Some(name), Some(first), true) = (args["name"].as_str(), ids.first(), matches!(action, "create" | "instance" | "combine")) {
        e.rename(*first, name)?;
    }
    Ok(Applied::of(ids))
}

fn show_value(v: &PropValue) -> Value {
    match v {
        PropValue::Bool(b) => json!(b),
        PropValue::Text(s) | PropValue::Variant(s) => json!(s),
        PropValue::Instance(id) => json!(id.0),
    }
}

fn show_kind(name: &str, kind: &PropKind) -> Value {
    match kind {
        PropKind::Boolean => json!({"property": name, "type": "boolean"}),
        PropKind::Text => json!({"property": name, "type": "text"}),
        PropKind::Variant { options } => json!({"property": name, "type": "variant", "options": options}),
        PropKind::InstanceSwap { preferred } => {
            json!({"property": name, "type": "component", "preferred": preferred.iter().map(|p| p.0).collect::<Vec<_>>()})
        }
    }
}

/// The properties of a component with their defaults, or those of an instance with their values.
pub fn properties(e: &Editor, id: NodeId) -> Value {
    let Some(n) = e.doc.get(id) else { return Value::Null };
    if matches!(n.kind, NodeKind::Instance { .. }) {
        let show = |p: crate::ops::InstanceProperty| {
            let mut row = show_kind(&p.name, &p.kind);
            (row["value"], row["changed"]) = (show_value(&p.value), json!(p.changed));
            row
        };
        return e.instance_properties(id).unwrap_or_default().into_iter().map(show).collect();
    }
    if !matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_)) {
        return Value::Null;
    }
    let show = |p: crate::ops::ComponentProperty| {
        let mut row = show_kind(&p.name, &p.kind);
        row["default"] = show_value(&p.default);
        let layers = p.layers.iter().map(|(id, field)| {
            let field = match field {
                OverrideField::Characters => "text",
                OverrideField::MainComponent => "component",
                _ => "visible",
            };
            json!({"id": id.0, "field": field})
        });
        row["layers"] = layers.collect();
        row
    };
    e.component_properties(id).unwrap_or_default().into_iter().map(show).collect()
}

pub fn list(e: &Editor, args: &Value) -> EditResult<Value> {
    let wanted = match args.get("id") {
        Some(id) => Some(Finder(&Default::default()).node_of(e, id)?),
        None => None,
    };
    if let Some(id) = wanted.filter(|id| e.doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Instance { .. }))) {
        let main = e.main_component(id)?;
        let changes = e.instance_changes(id)?;
        let changes = changes.iter().map(|c| json!({"id": c.layer.0, "layer": c.layer_name, "change": c.text}));
        return Ok(json!({"id": id.0, "component": main.id.0, "component_name": main.name, "library": main.library,
            "properties": properties(e, id), "changes": changes.collect::<Vec<_>>()}));
    }
    let of = |id: NodeId| wanted.is_none_or(|w| w == id);
    let rows = e.assets().into_iter().filter(|a| of(a.id) || a.variants.iter().any(|v| of(v.0))).map(|a| {
        let size = e.doc.get(a.id).map(|n| [number(n.size.x), number(n.size.y)]);
        let mut row = json!({"id": a.id.0, "name": a.name, "folder": a.folder.join("/"), "size": size, "instances": a.uses, "properties": properties(e, a.id)});
        if !a.variants.is_empty() {
            row["variants"] = a.variants.iter().map(|(id, name)| json!({"id": id.0, "name": name})).collect();
        }
        for (key, value) in [("page", a.page.map(|p| json!(p.0))), ("library", a.library.map(Value::from))] {
            if let Some(v) = value {
                row[key] = v;
            }
        }
        for (key, value) in [("description", a.description), ("link", a.link)] {
            if !value.is_empty() {
                row[key] = json!(value);
            }
        }
        row
    });
    let rows: Vec<Value> = rows.collect();
    if let (true, Some(id)) = (rows.is_empty(), wanted) {
        return Err(EditError::invalid(format!("Layer {} is not a component or an instance.", id.0)));
    }
    Ok(json!({"components": rows}))
}
