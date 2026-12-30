//! Variables: collections, modes, values and aliases, and the properties of layers that follow them.
//!
//! The document always holds the values that bound layers show (see `vds_engine::variables::settle`),
//! so the operations here only change the variables and bindings.

use std::collections::BTreeMap;

use vds_doc::{
    Document, Node, NodeId, NodeKind, Paint, Sizing, Variable, VariableCollection, VariableKind, VariableStore, VariableValue, binding_field, has_property,
    property_kind, scope_allows, set_bound_property, split_name,
};
use vds_engine::variables::has_own_size;

use super::arrange::size_by;
use super::*;
use crate::editor::{EditError, EditResult, Editor, refit_text};

pub const MAX_COLLECTIONS: usize = 200;
pub const MAX_MODES: usize = 40;
pub const MAX_VARIABLES: usize = 20_000;
/// How many variables may point at one another in a row.
pub(super) const MAX_CHAIN: usize = 15;
const MAX_NAME: usize = 200;
pub(super) const MAX_TEXT: usize = 100_000;
pub(super) const MAX_NUMBER: f32 = 1e6;
const MAX_PAINTS: usize = 100;

const CORNERS: [&str; 4] = ["topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"];
const SIDES: [&str; 4] = ["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"];

/// Where a variable can be offered, as in Figma files.
pub(super) const SCOPES: [&str; 17] = [
    "ALL_SCOPES",
    "ALL_FILLS",
    "FRAME_FILL",
    "SHAPE_FILL",
    "TEXT_FILL",
    "STROKE_COLOR",
    "WIDTH_HEIGHT",
    "CORNER_RADIUS",
    "GAP",
    "OPACITY",
    "STROKE_FLOAT",
    "FONT_SIZE",
    "FONT_WEIGHT",
    "LINE_HEIGHT",
    "LETTER_SPACING",
    "TEXT_CONTENT",
    "EFFECT_FLOAT",
];

/// A property of a layer that follows a variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// The property, such as `fills/0` or `paddingLeft`.
    pub key: String,
    pub variable: String,
}

/// The scopes that a person may choose for a kind of variable. A kind without some is offered everywhere.
pub fn scopes_of(kind: VariableKind) -> &'static [&'static str] {
    match kind {
        VariableKind::Color => &SCOPES[2..6],
        VariableKind::Number => &SCOPES[6..15],
        VariableKind::String | VariableKind::Boolean => &[],
    }
}

/// Whether nothing limits where a variable is offered.
pub fn offered_everywhere(v: &Variable) -> bool {
    v.scopes.is_empty() || v.scopes.iter().any(|s| s == "ALL_SCOPES")
}

/// The chosen scopes among [`scopes_of`]. Files from Figma may hold others. None when a variable is offered everywhere.
pub fn chosen_scopes(v: &Variable) -> Vec<&'static str> {
    let has = |name: &str| v.scopes.iter().any(|s| s == name || (s == "ALL_FILLS" && name.ends_with("_FILL")));
    if offered_everywhere(v) { Vec::new() } else { scopes_of(v.kind).iter().copied().filter(|s| has(s)).collect() }
}

fn known_scopes(scopes: &[String]) -> EditResult {
    match scopes.iter().find(|s| !SCOPES.contains(&s.as_str())) {
        Some(scope) => Err(EditError::invalid(format!("There is no scope \"{scope}\"."))),
        None => Ok(()),
    }
}

impl Editor {
    // Reading

    /// Every collection, sorted by name.
    pub fn variable_collections(&self) -> Vec<&VariableCollection> {
        let mut out: Vec<_> = self.doc.variable_collections.values().collect();
        out.sort_by_cached_key(|c| (c.name.to_lowercase(), c.id.clone()));
        out
    }

    /// The variables of a collection in their own order.
    pub fn variables_in(&self, collection: &str) -> Vec<&Variable> {
        let order = self.doc.variable_collections.get(collection).map(|c| c.variables.as_slice()).unwrap_or_default();
        order.iter().filter_map(|id| self.doc.variables.get(id)).collect()
    }

    /// The folders of a collection, each once, in the order of their first variable. Parents come first.
    pub fn variable_folders(&self, collection: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for v in self.variables_in(collection) {
            let folder = split_name(&v.name).0;
            let ends = folder.match_indices('/').map(|(i, _)| i).chain((!folder.is_empty()).then_some(folder.len()));
            for end in ends {
                if !out.iter().any(|f| f == &folder[..end]) {
                    out.push(folder[..end].to_string());
                }
            }
        }
        out
    }

    /// The value of a variable in a mode of its collection, with aliases followed.
    pub fn variable_value(&self, variable: &str, mode: &str) -> Option<VariableValue> {
        VariableStore::from_doc(&self.doc).resolve(variable, mode)
    }

    /// The properties of a layer that a variable can set, one key for each of its fills and strokes.
    /// Width and height are always listed; binding them makes the size fixed.
    pub fn bindable(&self, id: NodeId) -> Vec<String> {
        let Some(n) = self.doc.get(id) else { return Vec::new() };
        if matches!(n.kind, NodeKind::Page { .. }) {
            return Vec::new();
        }
        let paints = |list: &str, count: usize| (0..count.clamp(1, MAX_PAINTS)).map(|i| format!("{list}/{i}")).collect::<Vec<_>>();
        let mut out = paints("fills", fills(n).len());
        out.extend(paints("strokes", n.stroke.paints.len()));
        out.extend(vds_doc::bindable_keys(&n.kind).into_iter().filter(|k| !k.contains('/') && accepts(n, k)).map(String::from));
        out
    }

    /// The bound properties of a layer. Bindings to variables that are gone are left out.
    pub fn bindings(&self, id: NodeId) -> Vec<Binding> {
        let Some(n) = self.doc.get(id) else { return Vec::new() };
        let live = n.variables.bindings.iter().filter(|(_, v)| self.doc.variables.contains_key(*v));
        live.map(|(key, variable)| Binding { key: key.clone(), variable: variable.clone() }).collect()
    }

    /// The variables that `key` of the layer can follow: the right kind, and not kept from it by their scopes.
    pub fn variables_for(&self, id: NodeId, key: &str) -> Vec<&Variable> {
        let Some(n) = self.doc.get(id) else { return Vec::new() };
        let Some(kind) = expand(key).first().and_then(|k| property_kind(k)) else { return Vec::new() };
        let fits = |v: &&Variable| v.kind == kind && expand(key).iter().all(|k| scope_allows(&v.scopes, k, &n.kind));
        self.variable_collections().into_iter().flat_map(|c| self.variables_in(&c.id)).filter(fits).collect()
    }

    /// The mode a layer or page shows for a collection, chosen there or further out.
    pub fn variable_mode(&self, id: NodeId, collection: &str) -> Option<String> {
        self.doc.variable_mode(id, collection)
    }

    /// The layers and pages with a property that follows the variable.
    pub fn variable_users(&self, variable: &str) -> Vec<NodeId> {
        self.doc.nodes.values().filter(|n| n.variables.bindings.values().any(|v| v == variable)).map(|n| n.id).collect()
    }

    // Collections and modes

    /// Adds a collection with one mode, "Mode 1". Returns its id.
    pub fn add_variable_collection(&mut self, name: &str) -> EditResult<String> {
        let name = clean_name(name, "Collection")?;
        self.edit_variables(|s| Ok(s.add_collection(&name)))
    }

    pub fn rename_variable_collection(&mut self, id: &str, name: &str) -> EditResult {
        let name = given_name(name)?;
        self.edit_variables(|s| {
            collection(s, id)?;
            s.rename_collection(id, &name);
            Ok(())
        })
    }

    /// Copies a collection with its modes and variables. Returns the id of the copy.
    pub fn duplicate_variable_collection(&mut self, id: &str) -> EditResult<String> {
        self.edit_variables(|s| s.duplicate_collection(id).ok_or_else(no_collection))
    }

    /// Removes a collection with its variables. Layers and aliases keep the values they show.
    pub fn delete_variable_collection(&mut self, id: &str) -> EditResult {
        self.remove_variables(|s| {
            collection(s, id)?;
            Ok(s.delete_collection(id))
        })
    }

    /// Adds a mode that starts with the values of the default mode. Returns its id.
    pub fn add_variable_mode(&mut self, collection_id: &str, name: &str) -> EditResult<String> {
        self.edit_variables(|s| {
            let count = collection(s, collection_id)?.modes.len();
            let name = clean_name(name, &format!("Mode {}", count + 1))?;
            s.add_mode(collection_id, &name).ok_or_else(no_collection)
        })
    }

    pub fn duplicate_variable_mode(&mut self, collection_id: &str, mode: &str) -> EditResult<String> {
        self.edit_variables(|s| {
            check_mode(s, collection_id, mode)?;
            s.duplicate_mode(collection_id, mode).ok_or_else(no_mode)
        })
    }

    pub fn rename_variable_mode(&mut self, collection_id: &str, mode: &str, name: &str) -> EditResult {
        let name = given_name(name)?;
        self.edit_variables(|s| {
            check_mode(s, collection_id, mode)?;
            s.rename_mode(collection_id, mode, &name);
            Ok(())
        })
    }

    /// Moves a mode so that it ends up at `index` in the list.
    pub fn move_variable_mode(&mut self, collection_id: &str, mode: &str, index: usize) -> EditResult {
        self.edit_variables(|s| {
            check_mode(s, collection_id, mode)?;
            let c = s.collections.get_mut(collection_id).ok_or_else(no_collection)?;
            let from = c.modes.iter().position(|m| m.id == mode).ok_or_else(no_mode)?;
            let moved = c.modes.remove(from);
            c.modes.insert(index.min(c.modes.len()), moved);
            Ok(())
        })
    }

    /// Makes a mode the one that layers show when nothing around them chooses another.
    pub fn set_default_variable_mode(&mut self, collection_id: &str, mode: &str) -> EditResult {
        self.edit_variables(|s| {
            check_mode(s, collection_id, mode)?;
            s.set_default_mode(collection_id, mode);
            Ok(())
        })
    }

    /// Removes a mode. Layers that chose it show the default mode. The last mode stays.
    pub fn delete_variable_mode(&mut self, collection_id: &str, mode: &str) -> EditResult {
        self.transact(|doc, tx| {
            let mut store = VariableStore::from_doc(doc);
            check_mode(&store, collection_id, mode)?;
            if !store.delete_mode(collection_id, mode) {
                return Err(EditError::invalid("A collection needs at least one mode."));
            }
            install(doc, tx, store)?;
            let chose: Vec<NodeId> = doc.nodes.values().filter(|n| n.variables.modes.get(collection_id).is_some_and(|m| m == mode)).map(|n| n.id).collect();
            for id in chose {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.variables.modes.remove(collection_id);
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    // Variables

    /// Adds a variable at the end of a collection, with `value` in every mode or a plain default.
    /// "/" in the name puts it into folders. A name that is taken gets a number. Returns the id.
    pub fn add_variable(&mut self, collection_id: &str, name: &str, kind: VariableKind, value: Option<VariableValue>) -> EditResult<String> {
        self.edit_variables(|s| {
            collection(s, collection_id)?;
            let name = path_name(name)?.unwrap_or_else(|| kind_label(kind).into());
            let id = s.add_variable(collection_id, &name, kind).ok_or_else(no_collection)?;
            if let Some(value) = value {
                let modes: Vec<String> = s.collections[collection_id].modes.iter().map(|m| m.id.clone()).collect();
                for mode in modes {
                    put(s, &id, &mode, value.clone())?;
                }
            }
            Ok(id)
        })
    }

    /// Renames a variable; "/" in the name moves it to a folder. A name that is taken gets a number.
    pub fn rename_variable(&mut self, id: &str, name: &str) -> EditResult {
        let name = path_name(name)?.ok_or_else(|| EditError::invalid("Give it a name."))?;
        self.edit_variables(|s| {
            variable(s, id)?;
            s.rename_variable(id, &name);
            Ok(())
        })
    }

    /// Copies a variable right below the original. Returns the id of the copy.
    pub fn duplicate_variable(&mut self, id: &str) -> EditResult<String> {
        self.edit_variables(|s| s.duplicate_variable(id).ok_or_else(no_variable))
    }

    /// Moves a variable before another one of its collection, into the folder of that one, or to the end.
    pub fn move_variable(&mut self, id: &str, before: Option<&str>) -> EditResult {
        self.edit_variables(|s| {
            let home = variable(s, id)?.collection.clone();
            if let Some(before) = before
                && variable(s, before)?.collection != home
            {
                return Err(EditError::invalid("Variables can only be moved within their collection."));
            }
            s.move_variable(id, before);
            Ok(())
        })
    }

    /// Removes variables. Layers and aliases keep the values they show.
    pub fn delete_variables(&mut self, ids: &[String]) -> EditResult {
        self.remove_variables(|s| {
            for id in ids {
                variable(s, id)?;
            }
            ids.iter().for_each(|id| s.delete_variable(id));
            Ok(ids.to_vec())
        })
    }

    /// Renames or moves a folder with everything in it.
    pub fn rename_variable_folder(&mut self, collection_id: &str, folder: &str, name: &str) -> EditResult {
        let name = path_name(name)?.ok_or_else(|| EditError::invalid("Give it a name."))?;
        self.edit_variables(|s| {
            let inside = in_folder(s, collection_id, folder)?;
            if name.starts_with(&format!("{folder}/")) {
                return Err(EditError::invalid("A folder cannot be moved into itself."));
            }
            for id in inside {
                let leaf = s.variables[&id].name[folder.len()..].to_string();
                let renamed = path_name(&format!("{name}{leaf}"))?.unwrap_or_default();
                s.rename_variable(&id, &renamed);
            }
            Ok(())
        })
    }

    /// Removes a folder with its variables. Layers and aliases keep the values they show.
    pub fn delete_variable_folder(&mut self, collection_id: &str, folder: &str) -> EditResult {
        self.remove_variables(|s| {
            let inside = in_folder(s, collection_id, folder)?;
            inside.iter().for_each(|id| s.delete_variable(id));
            Ok(inside)
        })
    }

    /// Sets the value of a variable in one mode. `VariableValue::Alias` makes it follow another
    /// variable of the same kind. Every layer that is bound to it changes in the same undo step.
    pub fn set_variable(&mut self, id: &str, mode: &str, value: VariableValue) -> EditResult {
        self.edit_variables(|s| put(s, id, mode, value))
    }

    /// Shows a value of a variable while it is dragged in a picker, on every layer that is bound to it.
    /// [`Editor::commit_live`] keeps the last one as one undo step, [`Editor::cancel_live`] drops it.
    pub fn preview_variable(&mut self, id: &str, mode: &str, value: VariableValue) -> EditResult {
        let mut store = VariableStore::from_doc(&self.doc);
        put(&mut store, id, mode, value)?;
        let value = store.variables[id].values[mode].clone();
        self.preview(|doc, ed| {
            if let Some(v) = ed.variables(doc).0.get_mut(id) {
                v.values.insert(mode.into(), value);
            }
        });
        Ok(())
    }

    /// Replaces an alias by the value it has now.
    pub fn detach_variable(&mut self, id: &str, mode: &str) -> EditResult {
        self.edit_variables(|s| {
            let home = variable(s, id)?.collection.clone();
            check_mode(s, &home, mode)?;
            match s.detach_alias(id, mode) {
                true => Ok(()),
                false => Err(EditError::invalid("This variable has no value in that mode.")),
            }
        })
    }

    /// Sets the note on a variable and where it is offered: scope names as in Figma files, such as
    /// `CORNER_RADIUS` or `TEXT_FILL`. An empty list offers it everywhere.
    pub fn describe_variable(&mut self, id: &str, description: &str, scopes: &[String]) -> EditResult {
        if description.chars().count() > MAX_TEXT {
            return Err(EditError::invalid("That text is too long."));
        }
        known_scopes(scopes)?;
        self.edit_variables(|s| {
            let v = s.variables.get_mut(id).ok_or_else(no_variable)?;
            v.description = description.into();
            v.scopes = scopes.to_vec();
            Ok(())
        })
    }

    /// Sets where variables are offered, and leaves their notes. One undo step for all of them.
    pub fn scope_variables(&mut self, ids: &[String], scopes: &[&str]) -> EditResult {
        let scopes: Vec<String> = scopes.iter().map(|s| s.to_string()).collect();
        known_scopes(&scopes)?;
        self.edit_variables(|s| {
            for id in ids {
                s.variables.get_mut(id).ok_or_else(no_variable)?.scopes = scopes.clone();
            }
            Ok(())
        })
    }

    // Layers

    /// Makes a property of layers follow a variable. `key` is one of [`Editor::bindable`], or
    /// `cornerRadius` or `padding` for all four. Layers without the property are skipped; it fails
    /// when none has it. The number behind the last fill or stroke adds one.
    pub fn bind(&mut self, ids: &[NodeId], key: &str, variable_id: &str) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            let keys = expand(key);
            let kind = property_kind(keys[0]).ok_or_else(|| EditError::invalid(format!("\"{key}\" cannot follow a variable.")))?;
            let v = doc.variables.get(variable_id).ok_or_else(no_variable)?;
            if v.kind != kind {
                return Err(EditError::invalid(format!("This property takes a {} variable.", kind_label(kind).to_lowercase())));
            }
            let fits: Vec<NodeId> = ids.iter().copied().filter(|id| doc.get(*id).is_some_and(|n| keys.iter().all(|k| accepts(n, k)))).collect();
            if fits.is_empty() && !ids.is_empty() {
                return Err(EditError::invalid("The selected layers do not have this property."));
            }
            for id in fits {
                for key in &keys {
                    if matches!(*key, "width" | "height") && !doc.get(id).is_some_and(|n| has_own_size(doc, n, *key == "width")) {
                        size_by(doc, &mut tx.ed, id, *key == "width", Sizing::Fixed)?;
                    }
                    let value = doc.resolve_variable(id, variable_id);
                    let Some(n) = tx.ed.node(doc, id) else { continue };
                    let before = n.clone();
                    if let (Some((list, at)), Some(VariableValue::Color(c))) = (key.split_once('/'), &value)
                        && at.parse() == Ok(paints(n, list).len())
                    {
                        paints_mut(n, list).push(Paint::solid(*c));
                    }
                    n.variables.bindings.insert((*key).into(), variable_id.into());
                    // The size needs a layout, which follows when the step ends.
                    if let Some(value) = value.filter(|_| !matches!(*key, "width" | "height")) {
                        set_bound_property(n, key, &value);
                    }
                    unlink_changed(&before, n);
                    match key.split_once('/') {
                        Some(("fills", _)) => n.style_refs.remove("fill"),
                        Some(_) => n.style_refs.remove("stroke"),
                        None if binding_field(key, &n.kind) == Some(vds_doc::OverrideField::TextStyle) => n.style_refs.remove("text"),
                        None => None,
                    };
                }
                refit_text(doc, &mut tx.ed, id);
                layout::relayout_around(doc, &mut tx.ed, id);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Ends the binding of a property. The layers keep the value they show.
    pub fn unbind(&mut self, ids: &[NodeId], key: &str) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            for id in ids {
                if let Some(n) = tx.ed.node(doc, *id) {
                    expand(key).iter().for_each(|k| {
                        n.variables.bindings.remove(*k);
                    });
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Chooses the mode of a collection for layers or pages and all that is in them. `None` goes
    /// back to the mode around them.
    pub fn set_variable_mode(&mut self, ids: &[NodeId], collection_id: &str, mode: Option<&str>) -> EditResult {
        self.transact(|doc, tx| {
            let c = doc.variable_collections.get(collection_id).ok_or_else(no_collection)?;
            if mode.is_some_and(|m| c.modes.iter().all(|x| x.id != m)) {
                return Err(no_mode());
            }
            for id in ids {
                get(doc, *id)?;
                if in_instance(doc, *id) {
                    return Err(EditError::invalid("Choose the mode on the instance itself, not on a layer in it."));
                }
            }
            for id in ids {
                let Some(n) = tx.ed.node(doc, *id) else { continue };
                match mode {
                    Some(mode) => n.variables.modes.insert(collection_id.into(), mode.into()),
                    None => n.variables.modes.remove(collection_id),
                };
            }
            Ok(())
        })?;
        Ok(())
    }

    fn edit_variables<T>(&mut self, f: impl FnOnce(&mut VariableStore) -> EditResult<T>) -> EditResult<T> {
        let (out, _) = self.transact(|doc, tx| {
            let mut store = VariableStore::from_doc(doc);
            let out = f(&mut store)?;
            install(doc, tx, store)?;
            Ok(out)
        })?;
        Ok(out)
    }

    /// `f` removes variables and returns their ids.
    fn remove_variables(&mut self, f: impl FnOnce(&mut VariableStore) -> EditResult<Vec<String>>) -> EditResult {
        self.transact(|doc, tx| {
            let mut store = VariableStore::from_doc(doc);
            let gone: HashSet<String> = f(&mut store)?.into_iter().collect();
            let kept: HashSet<String> = store.collections.keys().cloned().collect();
            install(doc, tx, store)?;
            let stale = |n: &&Node| n.variables.bindings.values().any(|v| gone.contains(v)) || n.variables.modes.keys().any(|c| !kept.contains(c));
            let users: Vec<NodeId> = doc.nodes.values().filter(stale).map(|n| n.id).collect();
            for id in users {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.variables.bindings.retain(|_, v| !gone.contains(v));
                    n.variables.modes.retain(|c, _| kept.contains(c));
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

pub(super) fn install(doc: &mut Document, tx: &mut Tx, store: VariableStore) -> EditResult {
    if store.collections.len() > MAX_COLLECTIONS {
        return Err(EditError::invalid(format!("A document can have {MAX_COLLECTIONS} collections.")));
    }
    if store.collections.values().any(|c| c.modes.len() > MAX_MODES) {
        return Err(EditError::invalid(format!("A collection can have {MAX_MODES} modes.")));
    }
    if store.variables.len() > MAX_VARIABLES {
        return Err(EditError::invalid(format!("A document can have {MAX_VARIABLES} variables.")));
    }
    let (variables, collections) = tx.ed.variables(doc);
    (*variables, *collections) = (store.variables, store.collections);
    Ok(())
}

/// Sets a checked value.
fn put(s: &mut VariableStore, id: &str, mode: &str, value: VariableValue) -> EditResult {
    let v = variable(s, id)?;
    check_mode(s, &v.collection, mode)?;
    match value {
        VariableValue::Alias(target) => {
            let kind = v.kind;
            if variable(s, &target)?.kind != kind {
                return Err(EditError::invalid("A variable can only follow one of the same kind."));
            }
            if !s.set_alias(id, mode, &target) {
                return Err(EditError::invalid("These variables would follow each other in a circle."));
            }
            if chain(s) > MAX_CHAIN {
                return Err(EditError::invalid(format!("Only {MAX_CHAIN} variables can follow each other in a row.")));
            }
            return Ok(());
        }
        VariableValue::Number(x) if !x.is_finite() || x.abs() > MAX_NUMBER => return Err(EditError::invalid("That number is too large.")),
        VariableValue::String(ref t) if t.chars().count() > MAX_TEXT => return Err(EditError::invalid("That text is too long.")),
        _ => {}
    }
    match s.set_value(id, mode, value) {
        true => Ok(()),
        false => Err(EditError::invalid("This value does not fit the kind of the variable.")),
    }
}

/// The longest row of aliases. There are no circles when this runs.
fn chain(s: &VariableStore) -> usize {
    fn of<'a>(s: &'a VariableStore, id: &'a str, known: &mut BTreeMap<&'a str, usize>, left: usize) -> usize {
        if let Some(n) = known.get(id) {
            return *n;
        }
        let Some(v) = s.variables.get(id).filter(|_| left > 0) else { return 0 };
        let next = v.values.values().filter_map(|x| if let VariableValue::Alias(t) = x { Some(t.as_str()) } else { None });
        let n = next.map(|t| 1 + of(s, t, known, left - 1)).max().unwrap_or(0);
        known.insert(id, n);
        n
    }
    let mut known = BTreeMap::new();
    s.variables.keys().map(|id| of(s, id, &mut known, MAX_CHAIN + 2)).max().unwrap_or(0)
}

fn no_collection() -> EditError {
    EditError::invalid("This collection no longer exists.")
}

fn no_mode() -> EditError {
    EditError::invalid("This mode no longer exists.")
}

fn no_variable() -> EditError {
    EditError::invalid("This variable no longer exists.")
}

fn collection<'a>(s: &'a VariableStore, id: &str) -> EditResult<&'a VariableCollection> {
    s.collections.get(id).ok_or_else(no_collection)
}

fn variable<'a>(s: &'a VariableStore, id: &str) -> EditResult<&'a Variable> {
    s.variables.get(id).ok_or_else(no_variable)
}

fn check_mode(s: &VariableStore, collection_id: &str, mode: &str) -> EditResult {
    match collection(s, collection_id)?.modes.iter().any(|m| m.id == mode) {
        true => Ok(()),
        false => Err(no_mode()),
    }
}

/// The variables below a folder, in order.
fn in_folder(s: &VariableStore, collection_id: &str, folder: &str) -> EditResult<Vec<String>> {
    let start = format!("{folder}/");
    let inside = |id: &&String| s.variables.get(*id).is_some_and(|v| v.name.starts_with(&start));
    let out: Vec<String> = collection(s, collection_id)?.variables.iter().filter(inside).cloned().collect();
    if folder.is_empty() || out.is_empty() {
        return Err(EditError::invalid("This folder no longer exists."));
    }
    Ok(out)
}

fn given_name(name: &str) -> EditResult<String> {
    match name.trim() {
        "" => Err(EditError::invalid("Give it a name.")),
        name => clean_name(name, ""),
    }
}

pub(super) fn clean_name(name: &str, fallback: &str) -> EditResult<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > MAX_NAME {
        return Err(EditError::invalid("That name is too long."));
    }
    Ok(if name.is_empty() { fallback.into() } else { name })
}

/// A name with its folders, without empty parts. `None` when nothing is left.
pub(super) fn path_name(name: &str) -> EditResult<Option<String>> {
    let parts: Vec<String> = name.split('/').map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|p| !p.is_empty()).collect();
    let name = clean_name(&parts.join("/"), "")?;
    Ok(Some(name).filter(|n| !n.is_empty()))
}

fn kind_label(kind: VariableKind) -> &'static str {
    match kind {
        VariableKind::Color => "Color",
        VariableKind::Number => "Number",
        VariableKind::String => "Text",
        VariableKind::Boolean => "Boolean",
    }
}

/// The keys behind a short name for several.
fn expand(key: &str) -> Vec<&str> {
    match key {
        "cornerRadius" => CORNERS.to_vec(),
        "padding" => SIDES.to_vec(),
        _ => vec![key],
    }
}

fn fills(n: &Node) -> &[Paint] {
    match &n.kind {
        NodeKind::Text(t) => &t.style.fills,
        _ => &n.fills,
    }
}

fn paints<'a>(n: &'a Node, list: &str) -> &'a [Paint] {
    if list == "strokes" { &n.stroke.paints } else { fills(n) }
}

fn paints_mut<'a>(n: &'a mut Node, list: &str) -> &'a mut Vec<Paint> {
    match (&mut n.kind, list) {
        (_, "strokes") => &mut n.stroke.paints,
        (NodeKind::Text(t), _) => &mut t.style.fills,
        _ => &mut n.fills,
    }
}

/// Whether `key` can be bound on the layer, a fill or stroke behind the last one included.
fn accepts(n: &Node, key: &str) -> bool {
    if let Some((list @ ("fills" | "strokes"), at)) = key.split_once('/') {
        // Only the plain form of a number, so that one paint has one key.
        return at.parse::<usize>().is_ok_and(|i| i.to_string() == at && i < MAX_PAINTS && i <= paints(n, list).len());
    }
    match key {
        "width" => !matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp(_)),
        "height" => !matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp(_) | NodeKind::Line),
        _ => has_property(n, key),
    }
}

#[cfg(test)]
mod tests {
    use vds_doc::{AutoLayout, Color, OverrideField, PaintKind, StyleProperty, TextAutoResize};

    use super::super::testing::*;
    use super::*;

    const RED: Color = Color { r: 1., g: 0., b: 0., a: 1. };
    const BLUE: Color = Color { r: 0., g: 0., b: 1., a: 1. };
    const GREEN: Color = Color { r: 0., g: 200. / 255., b: 0., a: 1. };

    fn color(c: Color) -> VariableValue {
        VariableValue::Color(c)
    }

    fn number(x: f32) -> VariableValue {
        VariableValue::Number(x)
    }

    struct Set {
        coll: String,
        light: String,
        dark: String,
    }

    fn set(e: &mut Editor) -> Set {
        let coll = e.add_variable_collection("Theme").unwrap();
        let light = e.doc.variable_collections[&coll].default_mode.clone();
        let dark = e.add_variable_mode(&coll, "Dark").unwrap();
        Set { coll, light, dark }
    }

    fn fill_of(e: &Editor, id: NodeId) -> Color {
        let n = e.node(id).unwrap();
        match fills(n)[0].kind {
            PaintKind::Solid(c) => c,
            _ => panic!(),
        }
    }

    fn themed(e: &mut Editor) -> (Set, String) {
        let s = set(e);
        let v = e.add_variable(&s.coll, "Brand / Primary", VariableKind::Color, Some(color(RED))).unwrap();
        e.set_variable(&v, &s.dark, color(BLUE)).unwrap();
        (s, v)
    }

    #[test]
    fn collections_and_modes_can_be_managed() {
        let mut e = editor();
        let coll = one_step(&mut e, |e| e.add_variable_collection("  ").unwrap());
        assert_eq!(e.doc.variable_collections[&coll].name, "Collection");
        one_step(&mut e, |e| e.rename_variable_collection(&coll, " My  theme ").unwrap());
        assert_eq!(e.variable_collections()[0].name, "My theme");
        let v = one_step(&mut e, |e| e.add_variable(&coll, "size", VariableKind::Number, Some(number(4.))).unwrap());
        let dark = one_step(&mut e, |e| e.add_variable_mode(&coll, "").unwrap());
        assert_eq!(e.doc.variable_collections[&coll].modes[1].name, "Mode 2");
        assert_eq!(e.variable_value(&v, &dark), Some(number(4.)));
        one_step(&mut e, |e| e.rename_variable_mode(&coll, &dark, "Dark").unwrap());
        one_step(&mut e, |e| e.set_variable(&v, &dark, number(9.)).unwrap());
        let copy = one_step(&mut e, |e| e.duplicate_variable_mode(&coll, &dark).unwrap());
        assert_eq!(e.variable_value(&v, &copy), Some(number(9.)));
        one_step(&mut e, |e| e.move_variable_mode(&coll, &copy, 0).unwrap());
        one_step(&mut e, |e| e.set_default_variable_mode(&coll, &copy).unwrap());
        one_step(&mut e, |e| e.delete_variable_mode(&coll, &copy).unwrap());
        let c = &e.doc.variable_collections[&coll];
        assert_eq!(c.modes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Mode 1", "Dark"]);
        assert_eq!(c.default_mode, c.modes[0].id);
        let twin = one_step(&mut e, |e| e.duplicate_variable_collection(&coll).unwrap());
        assert_eq!(e.variables_in(&twin).len(), 1);
        one_step(&mut e, |e| e.delete_variable_collection(&twin).unwrap());
        assert_eq!(e.doc.variables.len(), 1);
        one_step(&mut e, |e| e.delete_variable_mode(&coll, &dark).unwrap());
        let last = e.doc.variable_collections[&coll].default_mode.clone();
        assert!(refused(&mut e, |e| e.delete_variable_mode(&coll, &last)).contains("at least one"));
        refused(&mut e, |e| e.rename_variable_collection(&coll, " "));
        refused(&mut e, |e| e.add_variable_mode("nope", "x"));
        refused(&mut e, |e| e.add_variable_collection(&"x".repeat(201)));
    }

    #[test]
    fn variables_sit_in_folders_and_can_be_ordered() {
        let mut e = editor();
        let s = set(&mut e);
        let mut add = |name: &str| e.add_variable(&s.coll, name, VariableKind::Color, None).unwrap();
        let (a, b, c) = (add("/Brand// Dark / A "), add("Brand/B"), add("Gray"));
        let twin = add("Brand/B");
        let names = |e: &Editor| e.variables_in(&s.coll).iter().map(|v| v.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&e), ["Brand/Dark/A", "Brand/B", "Gray", "Brand/B 2"]);
        assert_eq!(e.variable_folders(&s.coll), ["Brand", "Brand/Dark"]);
        one_step(&mut e, |e| e.move_variable(&c, Some(&a)).unwrap());
        assert_eq!(names(&e), ["Brand/Dark/Gray", "Brand/Dark/A", "Brand/B", "Brand/B 2"]);
        one_step(&mut e, |e| e.move_variable(&a, None).unwrap());
        assert_eq!(names(&e)[3], "Brand/Dark/A");
        one_step(&mut e, |e| e.rename_variable(&b, "Accent").unwrap());
        let copy = one_step(&mut e, |e| e.duplicate_variable(&b).unwrap());
        assert_eq!(names(&e)[1..3], ["Accent", "Accent 2"]);
        one_step(&mut e, |e| e.rename_variable_folder(&s.coll, "Brand/Dark", "Night").unwrap());
        assert_eq!(names(&e), ["Night/Gray", "Accent", "Accent 2", "Brand/B 2", "Night/A"]);
        one_step(&mut e, |e| e.delete_variable_folder(&s.coll, "Night").unwrap());
        assert_eq!(names(&e), ["Accent", "Accent 2", "Brand/B 2"]);
        one_step(&mut e, |e| e.describe_variable(&twin, "For links", &["TEXT_FILL".into()]).unwrap());
        refused(&mut e, |e| e.describe_variable(&twin, "", &["LINKS".into()]));
        refused(&mut e, |e| e.rename_variable_folder(&s.coll, "Brand", "Brand/In"));
        refused(&mut e, |e| e.delete_variable_folder(&s.coll, "Night"));
        refused(&mut e, |e| e.rename_variable(&copy, " / "));
    }

    #[test]
    fn values_are_checked() {
        let mut e = editor();
        let s = set(&mut e);
        let n = e.add_variable(&s.coll, "n", VariableKind::Number, None).unwrap();
        let c = e.add_variable(&s.coll, "c", VariableKind::Color, None).unwrap();
        for bad in [number(f32::NAN), number(f32::INFINITY), number(1e9), color(RED), VariableValue::Alias(c.clone()), VariableValue::Alias("x".into())] {
            refused(&mut e, |e| e.set_variable(&n, &s.light, bad.clone()));
            refused(&mut e, |e| e.preview_variable(&n, &s.light, bad));
        }
        refused(&mut e, |e| e.set_variable(&n, "no mode", number(1.)));
        refused(&mut e, |e| e.add_variable(&s.coll, "x", VariableKind::Number, Some(color(RED))));
        let mut row = vec![n];
        for i in 0..MAX_CHAIN {
            row.push(e.add_variable(&s.coll, &format!("n{i}"), VariableKind::Number, Some(VariableValue::Alias(row[i].clone()))).unwrap());
        }
        e.set_variable(&row[0], &s.light, number(7.)).unwrap();
        assert_eq!(e.variable_value(row.last().unwrap(), &s.light), Some(number(7.)));
        let rect = {
            let p = e.page();
            rect(&mut e, p, 0., 0., 10., 10.)
        };
        e.bind(&[rect], "width", row.last().unwrap()).unwrap();
        assert_eq!(e.node(rect).unwrap().size.x, 7.);
        let last = row.last().unwrap().clone();
        assert!(refused(&mut e, |e| e.add_variable(&s.coll, "far", VariableKind::Number, Some(VariableValue::Alias(last.clone())))).contains("in a row"));
        assert!(refused(&mut e, |e| e.set_variable(&row[0], &s.light, VariableValue::Alias(last))).contains("circle"));
    }

    #[test]
    fn a_change_reaches_every_bound_layer_in_one_step() {
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let (a, dark) = (rect(&mut e, page, 0., 0., 10., 10.), frame(&mut e, page, 50., 0., 40., 40.));
        let (b, t) = (rect(&mut e, dark, 0., 0., 10., 10.), text(&mut e, dark, "Hi"));
        one_step(&mut e, |e| e.bind(&[a, b, t], "fills/0", &v).unwrap());
        assert_eq!([a, b, t].map(|id| fill_of(&e, id)), [RED; 3]);
        one_step(&mut e, |e| e.set_variable_mode(&[dark], &s.coll, Some(&s.dark)).unwrap());
        assert_eq!([a, b, t].map(|id| fill_of(&e, id)), [RED, BLUE, BLUE]);
        assert_eq!(e.variable_mode(b, &s.coll), Some(s.dark.clone()));
        one_step(&mut e, |e| e.set_variable(&v, &s.dark, color(GREEN)).unwrap());
        assert_eq!([a, b, t].map(|id| fill_of(&e, id)), [RED, GREEN, GREEN]);
        one_step(&mut e, |e| e.set_variable_mode(&[page], &s.coll, Some(&s.dark)).unwrap());
        assert_eq!(fill_of(&e, a), GREEN);
        one_step(&mut e, |e| e.set_variable_mode(&[page, dark], &s.coll, None).unwrap());
        assert_eq!([a, b, t].map(|id| fill_of(&e, id)), [RED; 3]);
        // The move into a frame with another mode counts too.
        e.set_variable_mode(&[dark], &s.coll, Some(&s.dark)).unwrap();
        one_step(&mut e, |e| e.move_to(&[a], dark, 0).unwrap());
        assert_eq!(fill_of(&e, a), GREEN);
        one_step(&mut e, |e| e.delete_variable_mode(&s.coll, &s.dark).unwrap());
        assert_eq!([a, b, t].map(|id| fill_of(&e, id)), [RED; 3]);
        assert!(e.node(dark).unwrap().variables.modes.is_empty());
        assert_eq!(e.variable_users(&v), [a, b, t]);
        refused(&mut e, |e| e.set_variable_mode(&[dark], &s.coll, Some("gone")));
    }

    #[test]
    fn numbers_texts_and_booleans_lay_out_again() {
        let mut e = editor();
        let page = e.page();
        let s = set(&mut e);
        let mut var = |name: &str, kind, value| e.add_variable(&s.coll, name, kind, Some(value)).unwrap();
        let gap = var("gap", VariableKind::Number, number(8.));
        let pad = var("pad", VariableKind::Number, number(4.));
        let wide = var("wide", VariableKind::Number, number(30.));
        let word = var("word", VariableKind::String, VariableValue::String("Hello".into()));
        let shown = var("shown", VariableKind::Boolean, VariableValue::Boolean(true));
        let half = var("half", VariableKind::Number, number(50.));
        let row = frame(&mut e, page, 0., 0., 100., 100.);
        let (a, b) = (rect(&mut e, row, 0., 0., 10., 10.), rect(&mut e, row, 20., 0., 10., 10.));
        let t = text(&mut e, row, "x");
        let hug = AutoLayout { item_spacing: 1., primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() };
        e.set_auto_layout(row, Some(hug)).unwrap();
        one_step(&mut e, |e| e.bind(&[row], "itemSpacing", &gap).unwrap());
        one_step(&mut e, |e| e.bind(&[row], "padding", &pad).unwrap());
        one_step(&mut e, |e| e.bind(&[a], "width", &wide).unwrap());
        one_step(&mut e, |e| e.bind(&[a], "cornerRadius", &gap).unwrap());
        one_step(&mut e, |e| e.bind(&[a], "opacity", &half).unwrap());
        assert_eq!(world(&e, a), [4., 4., 30., 10.]);
        assert_eq!(world(&e, b)[0], 42.);
        assert_eq!((e.node(a).unwrap().corner_radii, e.node(a).unwrap().opacity), ([8.; 4], 0.5));
        let narrow = e.node(t).unwrap().size.x;
        one_step(&mut e, |e| e.bind(&[t], "characters", &word).unwrap());
        assert!(e.node(t).unwrap().size.x > narrow);
        let end = world(&e, t);
        assert!((world(&e, row)[2] - (end[0] + end[2] + 4.)).abs() < 0.1);
        one_step(&mut e, |e| e.set_variable(&gap, &s.light, number(20.)).unwrap());
        assert_eq!(world(&e, b)[0], 54.);
        one_step(&mut e, |e| e.bind(&[a], "visible", &shown).unwrap());
        one_step(&mut e, |e| e.set_variable(&shown, &s.light, VariableValue::Boolean(false)).unwrap());
        assert_eq!(world(&e, b)[0], 4.);
        let sizes: Vec<f32> = [10., 40.]
            .map(|x| {
                e.set_variable(&wide, &s.light, number(x)).unwrap();
                e.bind(&[t], "fontSize", &wide).unwrap();
                e.node(t).unwrap().size.y
            })
            .to_vec();
        assert!(sizes[1] > sizes[0] * 2.);
        // A frame that hugs gets a fixed width when it is bound.
        one_step(&mut e, |e| e.bind(&[row], "width", &wide).unwrap());
        assert_eq!(world(&e, row)[2], 40.);
        refused(&mut e, |e| e.bind(&[a], "itemSpacing", &gap));
        refused(&mut e, |e| e.bind(&[a], "fills/0", &gap));
        refused(&mut e, |e| e.bind(&[a], "fills/7", &gap));
        refused(&mut e, |e| e.bind(&[a], "rotation", &gap));
        refused(&mut e, |e| e.bind(&[page], "opacity", &half));
        refused(&mut e, |e| e.bind(&[a], "opacity", "gone"));
    }

    #[test]
    fn a_drag_in_a_picker_is_one_step() {
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let follow = e.add_variable(&s.coll, "link", VariableKind::Color, Some(VariableValue::Alias(v.clone()))).unwrap();
        let (a, b) = (rect(&mut e, page, 0., 0., 10., 10.), rect(&mut e, page, 0., 0., 10., 10.));
        e.bind(&[a], "fills/0", &v).unwrap();
        e.bind(&[b], "fills/0", &follow).unwrap();
        let rev = e.rev();
        one_step(&mut e, |e| {
            for g in [10, 20, 30] {
                e.preview_variable(&v, &s.light, color(Color::rgb(0, g, 0))).unwrap();
                assert_eq!([a, b].map(|id| fill_of(e, id)), [Color::rgb(0, g, 0); 2]);
            }
            assert!(e.commit_live());
        });
        assert!(e.rev() > rev + 3);
        assert_eq!(e.bindings(a).len(), 1);
        let before = json(&e);
        e.preview_variable(&v, &s.light, color(BLUE)).unwrap();
        e.cancel_live();
        assert_eq!(json(&e), before);
    }

    #[test]
    fn the_tile_cache_sees_a_change() {
        use vds_render::{TileBudget, TileCache, Viewport};
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        // Far away, so its tile has no reason to change.
        rect(&mut e, page, 1500., 0., 10., 10.);
        e.bind(&[a], "fills/0", &v).unwrap();
        let mut tiles = TileCache::new();
        let vp = Viewport { offset: Vec2::ZERO, zoom: 1., dpr: 1. };
        // How many visible tiles are out of date, before they are drawn again.
        let mut stale = |e: &Editor| {
            let mut run = |budget| tiles.render_tiles(&e.doc, page, &vp, (2000, 100), e.rev(), budget);
            let stale = run(TileBudget::tiles(0)).stale;
            run(TileBudget::unlimited());
            stale
        };
        assert_eq!((stale(&e), stale(&e)), (0, 0));
        e.preview_variable(&v, &s.light, color(BLUE)).unwrap();
        assert_eq!(stale(&e), 1);
        e.commit_live();
        assert_eq!(stale(&e), 0);
        e.undo().unwrap();
        assert_eq!(stale(&e), 1);
    }

    #[test]
    fn a_change_by_hand_ends_the_binding() {
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let size = e.add_variable(&s.coll, "size", VariableKind::Number, Some(number(30.))).unwrap();
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        e.bind(&[a], "fills/0", &v).unwrap();
        e.bind(&[a], "width", &size).unwrap();
        e.bind(&[a], "opacity", &size).unwrap();
        one_step(&mut e, |e| e.edit_nodes(&[a], |n| n.fills[0] = Paint::solid(GREEN)).unwrap());
        assert_eq!(fill_of(&e, a), GREEN);
        assert_eq!(e.bindings(a).iter().map(|b| b.key.as_str()).collect::<Vec<_>>(), ["opacity", "width"]);
        e.preview(|doc, ed| ed.node(doc, a).unwrap().opacity = 0.9);
        assert_eq!(e.bindings(a).len(), 1);
        e.preview(|doc, ed| ed.node(doc, a).unwrap().transform.tx = 9.);
        assert_eq!(e.bindings(a).len(), 2);
        e.commit_live();
        one_step(&mut e, |e| e.place(&[a], Placement { w: Some(50.), ..Default::default() }).unwrap());
        assert_eq!((e.node(a).unwrap().size.x, e.bindings(a).len()), (50., 1));
        // A fill that is only moved in its list keeps its variable.
        e.bind(&[a], "fills/0", &v).unwrap();
        one_step(&mut e, |e| e.edit_nodes(&[a], |n| n.fills.insert(0, Paint::solid(BLUE))).unwrap());
        assert!(e.bindings(a).contains(&Binding { key: "fills/1".into(), variable: v.clone() }));
        e.set_variable(&v, &s.light, color(GREEN)).unwrap();
        assert_eq!(e.node(a).unwrap().fills[1], Paint::solid(GREEN));
        one_step(&mut e, |e| e.bind(&[a], "fills/2", &v).unwrap());
        assert_eq!(e.node(a).unwrap().fills.len(), 3);
        one_step(&mut e, |e| e.unbind(&[a], "fills/1").unwrap());
        e.set_variable(&v, &s.light, color(RED)).unwrap();
        assert_eq!(e.node(a).unwrap().fills[1..], [Paint::solid(GREEN), Paint::solid(RED)]);
    }

    #[test]
    fn deleting_keeps_the_look() {
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let follow = e.add_variable(&s.coll, "link", VariableKind::Color, Some(VariableValue::Alias(v.clone()))).unwrap();
        let (a, b) = (rect(&mut e, page, 0., 0., 10., 10.), rect(&mut e, page, 0., 0., 10., 10.));
        e.set_variable_mode(&[a, b], &s.coll, Some(&s.dark)).unwrap();
        e.bind(&[a], "fills/0", &v).unwrap();
        e.bind(&[b], "fills/0", &follow).unwrap();
        one_step(&mut e, |e| e.delete_variables(&[v]).unwrap());
        assert_eq!([a, b].map(|id| fill_of(&e, id)), [BLUE; 2]);
        assert!(e.bindings(a).is_empty() && !e.bindings(b).is_empty());
        assert_eq!(e.doc.variables[&follow].values[&s.dark], color(BLUE));
        one_step(&mut e, |e| e.delete_variable_collection(&s.coll).unwrap());
        assert_eq!(fill_of(&e, b), BLUE);
        assert!(e.node(b).unwrap().variables.is_empty());
    }

    #[test]
    fn instances_follow_in_their_own_mode() {
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let main = frame(&mut e, page, 0., 0., 40., 40.);
        let part = rect(&mut e, main, 0., 0., 10., 10.);
        let main = e.create_component(main).unwrap();
        let (plain, night) = (e.create_instance(main, page, Vec2::new(100., 0.)).unwrap(), e.create_instance(main, page, Vec2::new(200., 0.)).unwrap());
        e.set_variable_mode(&[night], &s.coll, Some(&s.dark)).unwrap();
        let (in_plain, in_night) = (children(&e, plain)[0], children(&e, night)[0]);
        one_step(&mut e, |e| e.bind(&[part], "fills/0", &v).unwrap());
        let shown = |e: &Editor| [part, in_plain, in_night].map(|id| fill_of(e, id));
        assert_eq!(shown(&e), [RED, RED, BLUE]);
        for id in [in_plain, in_night] {
            assert!(e.node(id).unwrap().component.overrides.is_empty());
        }
        one_step(&mut e, |e| e.set_variable(&v, &s.dark, color(GREEN)).unwrap());
        assert_eq!(shown(&e), [RED, RED, GREEN]);
        e.preview_variable(&v, &s.light, color(BLUE)).unwrap();
        assert_eq!(shown(&e), [BLUE, BLUE, GREEN]);
        e.commit_live();
        assert!(e.node(in_plain).unwrap().component.overrides.is_empty());
        // A layer of an instance can follow another variable, and keeps it.
        let own = e.add_variable(&s.coll, "own", VariableKind::Color, Some(color(RED))).unwrap();
        one_step(&mut e, |e| e.bind(&[in_plain], "fills/0", &own).unwrap());
        assert!(e.node(in_plain).unwrap().component.overrides.contains(&OverrideField::Fills));
        e.set_variable(&v, &s.light, color(GREEN)).unwrap();
        assert_eq!(shown(&e), [GREEN, RED, GREEN]);
        one_step(&mut e, |e| e.reset_instance(&[plain]).unwrap());
        assert_eq!(shown(&e), [GREEN; 3]);
        one_step(&mut e, |e| e.unbind(&[part], "fills/0").unwrap());
        assert!(e.bindings(in_night).is_empty());
        // The mode of the main component counts for instances that choose none.
        e.bind(&[part], "fills/0", &own).unwrap();
        e.set_variable(&own, &s.dark, color(BLUE)).unwrap();
        one_step(&mut e, |e| e.set_variable_mode(&[main], &s.coll, Some(&s.dark)).unwrap());
        assert_eq!(shown(&e), [BLUE; 3]);
        one_step(&mut e, |e| e.detach(&[plain]).unwrap());
        assert_eq!(shown(&e), [BLUE; 3]);
        refused(&mut e, |e| e.set_variable_mode(&[in_night], &s.coll, Some(&s.dark)));
    }

    #[test]
    fn lists_offer_what_fits() {
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let radius = e.add_variable(&s.coll, "r", VariableKind::Number, None).unwrap();
        e.describe_variable(&radius, "", &["CORNER_RADIUS".into()]).unwrap();
        let (a, t) = (rect(&mut e, page, 0., 0., 10., 10.), text(&mut e, page, "x"));
        let ids = |e: &Editor, id, key: &str| e.variables_for(id, key).iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&e, a, "fills/0"), [v]);
        assert_eq!(ids(&e, a, "cornerRadius"), [radius]);
        assert!(ids(&e, a, "opacity").is_empty() && ids(&e, a, "nonsense").is_empty());
        assert!(e.bindable(a).contains(&"topLeftRadius".to_string()) && !e.bindable(a).contains(&"characters".to_string()));
        assert!(e.bindable(t).contains(&"characters".to_string()));
        assert!(e.bindable(page).is_empty());
    }

    #[test]
    fn styles_and_text_sizes_give_way_to_a_binding() {
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        e.create_style("Paint", StyleProperty::Fill, a).unwrap();
        one_step(&mut e, |e| e.bind(&[a], "fills/0", &v).unwrap());
        assert!(e.node(a).unwrap().style_refs.is_empty());
        let wide = e.add_variable(&s.coll, "w", VariableKind::Number, Some(number(120.))).unwrap();
        let t = text(&mut e, page, "Some words");
        one_step(&mut e, |e| e.bind(&[t], "width", &wide).unwrap());
        let n = e.node(t).unwrap();
        assert_eq!(n.size.x, 120.);
        assert!(matches!(&n.kind, NodeKind::Text(t) if t.auto_resize == TextAutoResize::Height));
        // Letting the text size itself again ends the binding.
        one_step(&mut e, |e| e.set_sizing(&[t], Some(Sizing::Hug), None).unwrap());
        assert!(e.bindings(t).is_empty());
        assert!(e.node(t).unwrap().size.x < 120.);
    }

    #[test]
    fn files_keep_variables_and_old_values_are_brought_up_to_date() {
        let mut e = editor();
        let page = e.page();
        let (s, v) = themed(&mut e);
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        e.bind(&[a], "fills/0", &v).unwrap();
        e.set_variable_mode(&[page], &s.coll, Some(&s.dark)).unwrap();
        let doc = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&doc).unwrap(), serde_json::to_value(&e.doc).unwrap());
        let mut old = doc;
        old.get_mut(a).unwrap().fills = vec![Paint::solid(GREEN)];
        let e = Editor::open(old);
        assert_eq!((fill_of(&e, a), e.is_dirty()), (BLUE, false));
    }
}
