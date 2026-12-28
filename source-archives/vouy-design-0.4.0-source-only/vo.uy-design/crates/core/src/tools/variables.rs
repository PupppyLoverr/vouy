//! `design_variables`: collections, modes, variables and the layers that follow them.

use serde_json::{Map, Value, json};
use vds_doc::{NodeId, Paint, Variable, VariableCollection, VariableKind, VariableValue};

use super::extra::{name_schema, page_schema, text};
use super::look::{self, number};
use super::operation::{Actions, Applied, Finder, ids_schema, one_of, page_only};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::{chosen_scopes, scopes_of};

pub const ACTIONS: &Actions = &[
    ("add_collection", &["name"], &["modes"]),
    ("add_mode", &["collection", "name"], &[]),
    ("default_mode", &["collection", "mode"], &[]),
    ("add", &["collection", "name", "type"], &["value", "values", "scopes"]),
    ("set", &["variable"], &["value", "mode", "values", "scopes"]),
    ("rename", &["name"], &["variable", "collection", "mode"]),
    ("delete", &[], &["variable", "collection", "mode"]),
    ("bind", &["ids", "property", "variable"], &[]),
    ("unbind", &["ids", "property"], &[]),
    ("use_mode", &["collection"], &["ids", "page", "mode"]),
];

/// Names of the properties here, and the keys they have in the file.
const PROPERTIES: [(&str, &str); 27] = [
    ("w", "width"),
    ("h", "height"),
    ("opacity", "opacity"),
    ("visible", "visible"),
    ("stroke_width", "strokeWeight"),
    ("corner_radius", "cornerRadius"),
    ("radius_top_left", "topLeftRadius"),
    ("radius_top_right", "topRightRadius"),
    ("radius_bottom_right", "bottomRightRadius"),
    ("radius_bottom_left", "bottomLeftRadius"),
    ("gap", "itemSpacing"),
    ("row_gap", "counterAxisSpacing"),
    ("padding", "padding"),
    ("padding_top", "paddingTop"),
    ("padding_right", "paddingRight"),
    ("padding_bottom", "paddingBottom"),
    ("padding_left", "paddingLeft"),
    ("text", "characters"),
    ("font_size", "fontSize"),
    ("font_weight", "fontWeight"),
    ("line_height", "lineHeight"),
    ("letter_spacing", "letterSpacing"),
    ("fill", "fills/0"),
    ("fill_2", "fills/1"),
    ("fill_3", "fills/2"),
    ("stroke", "strokes/0"),
    ("stroke_2", "strokes/1"),
];

/// Names of the scopes here, and those they have in the file.
const SCOPES: [(&str, &str); 13] = [
    ("frame_fill", "FRAME_FILL"),
    ("shape_fill", "SHAPE_FILL"),
    ("text_fill", "TEXT_FILL"),
    ("stroke", "STROKE_COLOR"),
    ("size", "WIDTH_HEIGHT"),
    ("corner_radius", "CORNER_RADIUS"),
    ("gap", "GAP"),
    ("opacity", "OPACITY"),
    ("stroke_width", "STROKE_FLOAT"),
    ("font_size", "FONT_SIZE"),
    ("font_weight", "FONT_WEIGHT"),
    ("line_height", "LINE_HEIGHT"),
    ("letter_spacing", "LETTER_SPACING"),
];

pub fn fields() -> Value {
    let properties: Vec<&str> = PROPERTIES.iter().map(|p| p.0).collect();
    let value = json!({
        "description": "A color for color, a number, a text, true or false, or {\"alias\": variable} to follow another one",
        "anyOf": [{"type": "string", "maxLength": 100_000}, {"type": "number", "minimum": -1_000_000, "maximum": 1_000_000}, {"type": "boolean"},
            {"type": "object", "additionalProperties": false, "required": ["alias"], "properties": {"alias": name_schema("Id or name of a variable of the same type")}}]
    });
    let modes = json!({"type": "array", "minItems": 1, "maxItems": 40, "items": {
        "type": "object", "additionalProperties": false, "required": ["mode", "value"], "properties": {"mode": name_schema("Id or name"), "value": value}
    }, "description": "Values for several modes"});
    json!({
        "action": "add makes a variable, set gives it a value, bind lets a property of layers follow it, and use_mode chooses a mode for layers or a page and all in them. \
            rename and delete take a variable, a collection, or a mode of a collection",
        "name": name_schema("Name. \"/\" makes folders, as in \"brand/accent\""),
        "collection": name_schema("Id or name of the collection"),
        "mode": name_schema("Id or name of the mode. For set the default mode if left out. For use_mode the mode around the layer if left out"),
        "modes": {"type": "array", "minItems": 1, "maxItems": 40, "items": name_schema("Name"), "description": "Names of the modes, like \"Light\" and \"Dark\". The first is the default"},
        "variable": name_schema("Id or name of the variable, or \"$name\" for one that an earlier step of a batch made"),
        "type": one_of(&["color", "number", "text", "boolean"], "Type of the variable"),
        "value": value,
        "values": modes,
        "scopes": {"type": "array", "maxItems": 13, "items": one_of(&SCOPES.map(|s| s.0), "A use"),
            "description": "The properties the app offers the variable for. An empty list offers it everywhere"},
        "property": one_of(&properties, "Property of the layers. Opacity takes percent"),
        "ids": ids_schema(),
        "page": page_schema()
    })
}

/// The id of the one thing that has this id or name.
fn pick<'a>(what: &str, wanted: &str, all: impl Iterator<Item = (&'a String, &'a String)> + Clone) -> EditResult<String> {
    if let Some((id, _)) = all.clone().find(|(id, _)| *id == wanted) {
        return Ok(id.clone());
    }
    let mut named = all.filter(|(_, name)| *name == wanted);
    match (named.next(), named.next()) {
        (Some((id, _)), None) => Ok(id.clone()),
        (None, _) => Err(EditError::invalid(format!("There is no {what} \"{wanted}\"."))),
        _ => Err(EditError::invalid(format!("Several {what}s are called \"{wanted}\". Use the id of one."))),
    }
}

fn earlier(find: &Finder, what: &str, wanted: &str) -> EditResult<Option<String>> {
    if !wanted.starts_with('$') {
        return Ok(None);
    }
    match &find.result(wanted)?.key {
        Some((kind, key)) if *kind == what => Ok(Some(key.clone())),
        _ => Err(EditError::invalid(format!("The step \"{wanted}\" did not make a {what}."))),
    }
}

fn collection(e: &Editor, wanted: &str, find: &Finder) -> EditResult<VariableCollection> {
    let id = match earlier(find, "collection", wanted)? {
        Some(id) => id,
        None => pick("collection", wanted, e.doc.variable_collections.values().map(|c| (&c.id, &c.name)))?,
    };
    e.doc.variable_collections.get(&id).cloned().ok_or_else(|| EditError::invalid(format!("There is no collection \"{wanted}\".")))
}

fn mode(c: &VariableCollection, wanted: &str, find: &Finder) -> EditResult<String> {
    match earlier(find, "mode", wanted)? {
        Some(id) => Ok(id),
        None => pick("mode", wanted, c.modes.iter().map(|m| (&m.id, &m.name))),
    }
}

fn variable(e: &Editor, wanted: &str, find: &Finder) -> EditResult<Variable> {
    let id = match earlier(find, "variable", wanted)? {
        Some(id) => id,
        None => pick("variable", wanted, e.doc.variables.values().map(|v| (&v.id, &v.name)))?,
    };
    e.doc.variables.get(&id).cloned().ok_or_else(|| EditError::invalid(format!("There is no variable \"{wanted}\".")))
}

fn value(e: &Editor, kind: VariableKind, v: &Value, find: &Finder) -> EditResult<VariableValue> {
    if let Some(alias) = v["alias"].as_str() {
        return Ok(VariableValue::Alias(variable(e, alias, find)?.id));
    }
    let made = match kind {
        VariableKind::Color => match v.as_str() {
            Some(s) => Some(VariableValue::Color(look::color(s, "value").map_err(|e| EditError::invalid(e.0))?)),
            None => None,
        },
        VariableKind::Number => v.as_f64().map(|n| VariableValue::Number(n as f32)),
        VariableKind::String => v.as_str().map(|s| VariableValue::String(s.into())),
        VariableKind::Boolean => v.as_bool().map(VariableValue::Boolean),
    };
    made.ok_or_else(|| EditError::invalid(format!("A {} variable cannot have the value {v}.", kind_name(kind))))
}

fn kind_name(kind: VariableKind) -> &'static str {
    match kind {
        VariableKind::Color => "color",
        VariableKind::Number => "number",
        VariableKind::String => "text",
        VariableKind::Boolean => "boolean",
    }
}

fn set_values(e: &mut Editor, v: &Variable, args: &Value, find: &Finder) -> EditResult {
    let c = collection(e, &v.collection, find)?;
    for entry in args["values"].as_array().into_iter().flatten() {
        let mode = mode(&c, text(entry, "mode"), find)?;
        let value = value(e, v.kind, &entry["value"], find)?;
        e.set_variable(&v.id, &mode, value)?;
    }
    Ok(())
}

fn set_scopes(e: &mut Editor, v: &Variable, args: &Value) -> EditResult {
    let Some(names) = args["scopes"].as_array() else { return Ok(()) };
    let mut scopes: Vec<&str> = Vec::new();
    for name in names.iter().filter_map(Value::as_str) {
        let scope = SCOPES.iter().find(|s| s.0 == name).map_or("", |s| s.1);
        if !scopes_of(v.kind).contains(&scope) {
            return Err(EditError::invalid(format!("A {} variable cannot have the scope \"{name}\".", kind_name(v.kind))));
        }
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    e.scope_variables(std::slice::from_ref(&v.id), &scopes)
}

fn keyed(what: &'static str, id: String) -> Applied {
    Applied { key: Some((what, id)), ..Default::default() }
}

pub fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let action = text(args, "action");
    let name = text(args, "name");
    let has = |key: &str| args.get(key).is_some();
    Ok(match action {
        "add_collection" => {
            let id = e.add_variable_collection(name)?;
            let modes: Vec<&str> = args["modes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let first = collection(e, &id, find)?.default_mode;
            for (i, name) in modes.into_iter().enumerate() {
                if i == 0 { e.rename_variable_mode(&id, &first, name)? } else { e.add_variable_mode(&id, name).map(|_| ())? }
            }
            keyed("collection", id)
        }
        "add_mode" => keyed("mode", e.add_variable_mode(&collection(e, text(args, "collection"), find)?.id, name)?),
        "default_mode" => {
            let c = collection(e, text(args, "collection"), find)?;
            e.set_default_variable_mode(&c.id, &mode(&c, text(args, "mode"), find)?)?;
            Applied::default()
        }
        "add" => {
            let kind = match text(args, "type") {
                "color" => VariableKind::Color,
                "number" => VariableKind::Number,
                "text" => VariableKind::String,
                _ => VariableKind::Boolean,
            };
            let first = args.get("value").map(|v| value(e, kind, v, find)).transpose()?;
            let id = e.add_variable(&collection(e, text(args, "collection"), find)?.id, name, kind, first)?;
            let v = variable(e, &id, find)?;
            set_values(e, &v, args, find)?;
            set_scopes(e, &v, args)?;
            keyed("variable", id)
        }
        "set" => {
            let v = variable(e, text(args, "variable"), find)?;
            if !has("value") && !has("values") && !has("scopes") {
                return Err(EditError::invalid("Give a \"value\", \"values\" or \"scopes\"."));
            }
            if let Some(new) = args.get("value") {
                let c = collection(e, &v.collection, find)?;
                let mode = if has("mode") { mode(&c, text(args, "mode"), find)? } else { c.default_mode };
                let new = value(e, v.kind, new, find)?;
                e.set_variable(&v.id, &mode, new)?;
            }
            set_values(e, &v, args, find)?;
            set_scopes(e, &v, args)?;
            Applied::of(e.variable_users(&v.id))
        }
        "rename" | "delete" => {
            if has("variable") == has("collection") || (has("mode") && !has("collection")) {
                return Err(EditError::invalid("Give a \"variable\", a \"collection\", or a \"collection\" with a \"mode\"."));
            }
            let rename = action == "rename";
            if has("variable") {
                let id = variable(e, text(args, "variable"), find)?.id;
                if rename { e.rename_variable(&id, name)? } else { e.delete_variables(&[id])? }
            } else {
                let c = collection(e, text(args, "collection"), find)?;
                match (has("mode"), rename) {
                    (true, true) => e.rename_variable_mode(&c.id, &mode(&c, text(args, "mode"), find)?, name)?,
                    (true, false) => e.delete_variable_mode(&c.id, &mode(&c, text(args, "mode"), find)?)?,
                    (false, true) => e.rename_variable_collection(&c.id, name)?,
                    (false, false) => e.delete_variable_collection(&c.id)?,
                }
            }
            Applied::default()
        }
        "bind" | "unbind" => {
            let ids = find.layers(e, args)?;
            let property = text(args, "property");
            let key = PROPERTIES.iter().find(|p| p.0 == property).map_or(property, |p| p.1);
            if action == "bind" {
                e.bind(&ids, key, &variable(e, text(args, "variable"), find)?.id)?
            } else {
                e.unbind(&ids, key)?
            }
            Applied::of(ids)
        }
        _ => {
            let c = collection(e, text(args, "collection"), find)?;
            let mode = if has("mode") { Some(mode(&c, text(args, "mode"), find)?) } else { None };
            let ids = match (has("ids"), has("page")) {
                (true, false) => find.layers(e, args)?,
                (false, true) => vec![find.page_in(e, args, "page")?],
                _ => return Err(EditError::invalid("Give either \"ids\" or \"page\".")),
            };
            if has("page") {
                page_only(e, ids[0])?;
            }
            e.set_variable_mode(&ids, &c.id, mode.as_deref())?;
            Applied::of(ids)
        }
    })
}

fn show_value(e: &Editor, v: &VariableValue) -> Value {
    match v {
        VariableValue::Color(c) => look::show_paints(&[Paint::solid(*c)]),
        VariableValue::Number(n) => number(*n),
        VariableValue::String(s) => json!(s),
        VariableValue::Boolean(b) => json!(b),
        VariableValue::Alias(id) => json!({"alias": id, "name": e.doc.variables.get(id).map(|v| &v.name)}),
    }
}

pub fn list(e: &Editor, args: &Value) -> EditResult<Value> {
    let none = Default::default();
    let only = args.get("collection").map(|_| collection(e, text(args, "collection"), &Finder(&none))).transpose()?;
    let mut users: std::collections::HashMap<&str, usize> = Default::default();
    for id in e.doc.nodes.values().flat_map(|n| n.variables.bindings.values()) {
        *users.entry(id.as_str()).or_default() += 1;
    }
    let show = |c: &VariableCollection| {
        let variables = e.variables_in(&c.id).into_iter().map(|v| {
            let values = c.modes.iter().filter_map(|m| Some(json!({"mode": m.name, "value": show_value(e, v.values.get(&m.id)?)})));
            let mut row = json!({"variable": v.id, "name": v.name, "type": kind_name(v.kind), "values": values.collect::<Vec<_>>(),
                "used": users.get(v.id.as_str()).copied().unwrap_or(0)});
            if !v.description.is_empty() {
                row["description"] = json!(v.description);
            }
            let scopes = chosen_scopes(v);
            if !scopes.is_empty() {
                row["scopes"] = SCOPES.iter().filter(|s| scopes.contains(&s.1)).map(|s| s.0).collect();
            }
            row
        });
        let modes = c.modes.iter().map(|m| json!({"mode": m.id, "name": m.name, "default": m.id == c.default_mode}));
        json!({"collection": c.id, "name": c.name, "modes": modes.collect::<Vec<_>>(), "variables": variables.collect::<Vec<_>>()})
    };
    let all = e.variable_collections().into_iter().filter(|c| only.as_ref().is_none_or(|o| o.id == c.id));
    Ok(json!({"collections": all.map(show).collect::<Vec<_>>()}))
}

/// The properties of a layer that follow variables.
pub fn bound(e: &Editor, id: NodeId) -> Value {
    let row = |b: crate::ops::Binding| {
        let name = PROPERTIES.iter().find(|p| p.1 == b.key).map_or(b.key.clone(), |p| p.0.into());
        (name, json!(e.doc.variables.get(&b.variable).map(|v| &v.name)))
    };
    e.bindings(id).into_iter().map(row).collect::<Map<_, _>>().into()
}
