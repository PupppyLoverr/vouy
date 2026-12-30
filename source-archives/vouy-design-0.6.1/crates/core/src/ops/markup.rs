//! Writes markup into the document. See [`crate::markup`].

use std::collections::BTreeMap;

use vds_doc::{
    Action, Color, Constraint, OverrideField, Paint, PropKind, PropValue, Reaction, TextAutoResize, TextProps, TextRun, Trigger, VariableKind, VariableValue,
};
use vds_doc::{LayoutDirection, Sizing};

use super::components::put_instance;
use super::layers::{apply_order, remove_layers};
use super::properties::shown_component;
use super::*;
use crate::editor::{node_bounds, refit_text};
use crate::markup::attrs::{self, BY_LAYOUT, LATER, Side};
use crate::markup::sugar::{self, Flow, Id, Inline, Piece};
use crate::markup::values::{self, Names};
use crate::markup::{MAX_LAYERS as MAX_WRITTEN, MarkupError, icons, parse, print};

const PAGE_GAP: f32 = 100.;

/// What the markup does to what is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Write {
    /// New layers in `parent`, at `index` or on top.
    Into { parent: NodeId, index: Option<usize> },
    /// The markup describes one layer as a whole. What it does not name goes back to its default or away.
    Replace(NodeId),
    /// Layers with an id take the attributes that are written. All else stays.
    Patch,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub roots: Vec<NodeId>,
    /// The names given as `id` to new layers.
    pub handles: Vec<(String, NodeId)>,
    pub created: usize,
    pub changed: usize,
    pub removed: usize,
    pub notes: Vec<String>,
}

struct Item {
    piece: Piece,
    kids: Vec<usize>,
    above: Option<usize>,
    id: Option<NodeId>,
    old: bool,
    /// Part of an instance: only values change.
    inside: bool,
}

impl Item {
    fn fail(&self, e: impl std::fmt::Display) -> EditError {
        fail(self.piece.line, e)
    }

    /// Made by its own command, after the plain layers.
    fn special(&self) -> bool {
        matches!(self.piece.tag.as_str(), "instance" | "svg")
    }
}

fn fail(line: usize, e: impl std::fmt::Display) -> EditError {
    let text = e.to_string();
    let end = if text.ends_with(['.', '?', '!']) { "" } else { "." };
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    EditError::invalid(format!("Line {line}: {first}{}{end}", chars.as_str()))
}

fn wrong(e: MarkupError) -> EditError {
    EditError::invalid(e.to_string())
}

/// The files that images and drawings of some markup come from, as they are written.
pub fn markup_files(source: &str) -> EditResult<Vec<String>> {
    fn visit(e: &parse::Element, out: &mut Vec<String>) {
        if matches!(e.tag.as_str(), "image" | "img" | "photo" | "svg")
            && let Some(src) = e.attrs.iter().find(|a| a.name == "src").and_then(|a| a.value.clone())
            && !out.contains(&src)
        {
            out.push(src);
        }
        for c in &e.children {
            if let parse::Child::Element(c) = c {
                visit(c, out);
            }
        }
    }
    let mut out = Vec::new();
    parse::parse(source).map_err(wrong)?.iter().for_each(|e| visit(e, &mut out));
    Ok(out)
}

/// The placement of a layer, for its attributes.
pub(crate) fn placement_of(n: &Node) -> Placement {
    arrange::placement(n)
}

impl Editor {
    /// Writes markup as one undo step. `files` holds what [`markup_files`] asks for.
    pub fn write_markup(&mut self, source: &str, how: Write, files: &BTreeMap<String, Vec<u8>>) -> EditResult<Written> {
        let elements = parse::parse(source).map_err(wrong)?;
        let around = match how {
            Write::Into { parent, .. } => flow_of(get(&self.doc, parent)?),
            Write::Replace(id) => flow_of(get(&self.doc, parent_of(&self.doc, id)?)?),
            Write::Patch => Flow::None,
        };
        let known = |name: &str| self.colors_named(name);
        let plain = sugar::plain(elements, how == Write::Patch, around, &known).map_err(wrong)?;
        self.at_rest(|e| {
            e.one_step(|e| {
                for v in &plain.vars {
                    e.write_variables(v)?;
                }
                if plain.pieces.is_empty() {
                    return Ok(Written::default());
                }
                e.write_pieces(plain.pieces, how, files)
            })
        })
    }

    fn write_variables(&mut self, vars: &sugar::Vars) -> EditResult {
        if vars.keep && vars.list.iter().all(|l| self.doc.variables.values().any(|v| v.name == l.0)) {
            return Ok(());
        }
        let found = self.variable_collections().iter().find(|c| c.name == vars.collection).map(|c| c.id.clone());
        let fresh = found.is_none();
        let collection = match found {
            Some(id) => id,
            None => self.add_variable_collection(&vars.collection)?,
        };
        let mut first = fresh;
        for (name, line, list) in &vars.list {
            // What a design brings along gives way to what it finds.
            if vars.keep && self.doc.variables.values().any(|v| v.name == *name) {
                continue;
            }
            let value = |text: &str| -> Result<(VariableKind, VariableValue), String> {
                let text = text.trim();
                if let Ok(v) = values::number(text) {
                    return Ok((VariableKind::Number, VariableValue::Number(v)));
                }
                if matches!(text, "true" | "false") {
                    return Ok((VariableKind::Boolean, VariableValue::Boolean(text == "true")));
                }
                values::color(text).map(|c| (VariableKind::Color, VariableValue::Color(c))).or_else(|e| match text.starts_with('#') {
                    true => Err(e),
                    false => Ok((VariableKind::String, VariableValue::String(text.into()))),
                })
            };
            let mut read = Vec::new();
            for (mode, text) in list {
                read.push((mode.clone(), value(text).map_err(|e| fail(*line, e))?));
            }
            let Some((_, (kind, base))) = read.first().cloned() else { continue };
            if read.iter().any(|r| r.1.0 != kind) {
                return Err(fail(*line, format!("the values of \"{name}\" are not all of one kind")));
            }
            for (mode, _) in &read {
                let Some(mode) = mode else { continue };
                let modes = self.modes_of(&collection);
                if modes.iter().any(|m| m.1.eq_ignore_ascii_case(mode)) {
                    continue;
                }
                match modes.first().filter(|_| std::mem::take(&mut first)) {
                    Some((id, _)) => self.rename_variable_mode(&collection, id, mode)?,
                    None => {
                        self.add_variable_mode(&collection, mode)?;
                    }
                }
            }
            first = false;
            let there = self.variables_in(&collection).iter().find(|v| v.name == *name).map(|v| (v.id.clone(), v.kind));
            let id = match there {
                Some((_, now)) if now != kind => return Err(fail(*line, format!("\"{name}\" is there already with values of another kind"))),
                Some((id, _)) => id,
                None => self.add_variable(&collection, name, kind, Some(base))?,
            };
            for (mode, (_, value)) in read {
                for (m, _) in self.modes_of(&collection).into_iter().filter(|m| mode.as_ref().is_none_or(|n| n.eq_ignore_ascii_case(&m.1))) {
                    self.set_variable(&id, &m, value.clone())?;
                }
            }
        }
        Ok(())
    }

    /// The values of a colour variable, one for each mode.
    pub(crate) fn colors_named(&self, name: &str) -> Option<Vec<Color>> {
        let v = self.doc.variables.values().find(|v| v.name == name && v.kind == VariableKind::Color)?;
        let shown = |value: &VariableValue| match value {
            VariableValue::Color(c) => Some(*c),
            _ => match self.doc.resolve_variable(self.page(), &v.id) {
                Some(VariableValue::Color(c)) => Some(c),
                _ => None,
            },
        };
        Some(v.values.values().filter_map(shown).collect())
    }

    fn modes_of(&self, collection: &str) -> Vec<(String, String)> {
        self.doc.variable_collections.get(collection).map(|c| c.modes.iter().map(|m| (m.id.clone(), m.name.clone())).collect()).unwrap_or_default()
    }

    fn write_pieces(&mut self, pieces: Vec<Piece>, how: Write, files: &BTreeMap<String, Vec<u8>>) -> EditResult<Written> {
        if let Write::Replace(id) = how {
            let [only] = pieces.as_slice() else { return Err(EditError::invalid("To replace a layer, write one tag.")) };
            if only.is_old() && only.id != Some(Id::Layer(id.0)) {
                return Err(fail(only.line, format!("this describes another layer than {}, which it should replace", id.0)));
            }
        }
        let mut items = Vec::new();
        for p in pieces {
            flatten(p, None, false, &mut items);
        }
        if items.len() > MAX_WRITTEN {
            return Err(EditError::invalid(format!("One call writes at most {MAX_WRITTEN} layers.")));
        }
        for i in &mut items {
            self.fill_images(i, files)?;
        }
        let names = Names::of(&self.doc);
        find_old(&self.doc, &mut items, how)?;
        let before: Vec<(NodeId, Node)> = items.iter().filter(|i| i.old).filter_map(|i| Some((i.id?, self.doc.get(i.id?)?.clone()))).collect();
        let (removed, _) = self.transact(|doc, tx| Writer { doc, tx, names: &names, items: &mut items, how, files }.run())?;
        self.check_pictures(&items, &before)?;
        let mut out = Written { removed, ..Default::default() };
        self.finish_pieces(&mut items, how)?;
        for i in &items {
            let Some(id) = i.id else { continue };
            if let Some(Id::Handle(name)) = &i.piece.id {
                out.handles.push((name.clone(), id));
            }
            out.created += usize::from(!i.old && !i.inside);
            if i.above.is_none() {
                out.roots.push(id);
            }
        }
        out.changed = before.iter().filter(|(id, n)| self.doc.get(*id).is_some_and(|now| now != n)).count();
        Ok(out)
    }

    fn fill_images(&mut self, item: &mut Item, files: &BTreeMap<String, Vec<u8>>) -> EditResult {
        if item.piece.tag != "image" {
            return Ok(());
        }
        let take = |p: &mut Piece, name: &str| p.attrs.iter().position(|a| a.0 == name).and_then(|at| p.attrs.remove(at).1);
        let fit = take(&mut item.piece, "fit").unwrap_or_else(|| "cover".into());
        values::fit(&fit).map_err(|e| item.fail(e))?;
        let paint = match take(&mut item.piece, "src") {
            Some(src) => {
                let bytes = files.get(&src).ok_or_else(|| item.fail(format!("the image \"{src}\" was not read")))?;
                let info = self.add_image(bytes.clone())?;
                if !item.piece.has("w") && !item.piece.has("h") {
                    let size = [("w", info.size.x), ("h", info.size.y)];
                    item.piece.attrs.extend(size.map(|(n, v)| (n.to_string(), Some(values::show_number(v)))));
                }
                format!("image({} {fit})", info.hash)
            }
            None => "linear(135, #E4E4E7, #C9CACF)".into(),
        };
        item.piece.tag = "rect".into();
        item.piece.attrs.push(("fill".into(), Some(paint)));
        Ok(())
    }

    /// A picture that the file does not have would only leave a hole.
    fn check_pictures(&self, items: &[Item], before: &[(NodeId, Node)]) -> EditResult {
        for item in items {
            let Some(n) = item.id.and_then(|id| self.doc.get(id)) else { continue };
            let old = before.iter().find(|(id, _)| *id == n.id).map(|(_, n)| pictures_of(n)).unwrap_or_default();
            if let Some(name) = pictures_of(n).into_iter().find(|r| !self.doc.images.contains_key(*r) && !old.contains(r)) {
                return Err(item.fail(format!("there is no picture \"{name}\" in this file. Write <image src=\"{name}\"/> for a picture from the folder")));
            }
        }
        Ok(())
    }

    /// What needs the finished layers: values of instances, properties and links.
    fn finish_pieces(&mut self, items: &mut [Item], how: Write) -> EditResult {
        for item in items.iter() {
            let Some(id) = item.id else { continue };
            for (attr, field) in [("prop", OverrideField::Characters), ("prop-visible", OverrideField::Visible)] {
                if let Some(name) = item.piece.attr(attr) {
                    self.write_property(id, field, name).map_err(|e| item.fail(e))?;
                }
            }
        }
        for at in 0..items.len() {
            let item = &items[at];
            let Some(id) = item.id else { continue };
            if item.piece.tag == "instance" {
                let kids = item.kids.clone();
                self.write_instance(items, id, &kids)?;
            }
        }
        let names = self.screens_by_name();
        for item in items.iter() {
            let Some(id) = item.id else { continue };
            match item.piece.attr("to") {
                Some(to) => self.write_link(id, to, &names).map_err(|e| item.fail(e))?,
                None if how != Write::Patch && item.old && !item.inside => self.drop_link(id)?,
                None => {}
            }
        }
        Ok(())
    }

    fn write_instance(&mut self, items: &mut [Item], id: NodeId, kids: &[usize]) -> EditResult {
        for at in kids {
            let item = &items[*at];
            if item.piece.tag != "prop" {
                continue;
            }
            let (name, value) = (item.piece.attr("name").unwrap_or_default(), item.piece.attr("value").unwrap_or_default());
            let props = self.instance_properties(id)?;
            let found = props.iter().find(|p| p.name == name).ok_or_else(|| {
                let all: Vec<&str> = props.iter().map(|p| p.name.as_str()).collect();
                let list = if all.is_empty() { "It has none".into() } else { format!("It has {}", all.join(", ")) };
                item.fail(format!("this component has no property \"{name}\". {list}"))
            })?;
            let value = match &found.kind {
                PropKind::Boolean => PropValue::Bool(values::flag(Some(value)).map_err(|e| item.fail(e))?),
                PropKind::Text => PropValue::Text(value.into()),
                PropKind::Variant { .. } => PropValue::Variant(value.into()),
                PropKind::InstanceSwap { .. } => PropValue::Instance(component_by_name(&self.doc, value).map_err(|e| item.fail(e))?),
            };
            if found.value != value {
                self.set_instance_property(&[id], name, value).map_err(|e| item.fail(e))?;
            }
        }
        let mut taken: Vec<NodeId> = items.iter().filter(|i| i.inside).filter_map(|i| i.id).collect();
        let layers: Vec<usize> = kids.iter().copied().filter(|k| items[*k].piece.tag != "prop").collect();
        for at in &layers {
            let found = match items[*at].id {
                Some(id) => id,
                None => inner_layer(&self.doc, id, &items[*at], &taken)?,
            };
            taken.push(found);
            items[*at].id = Some(found);
            let item = &items[*at];
            if let Some(words) =
                item.piece.text.as_ref().filter(|t| {
                    !t.content.is_empty() && !matches!(&self.doc.get(found).map(|n| &n.kind), Some(NodeKind::Text(now)) if now.content == t.content)
                })
            {
                let tied = self.node(found)?.component.bindings.get(&OverrideField::Characters).cloned();
                match tied.filter(|name| self.instance_properties(id).is_ok_and(|all| all.iter().any(|p| p.name == *name))) {
                    Some(name) => self.set_instance_property(&[id], &name, PropValue::Text(words.content.clone()))?,
                    None => self.set_text(found, &words.content)?,
                }
            }
            let names = Names::of(&self.doc);
            let shown = attrs::show(&self.doc, found, &names);
            let mut n = self.node(found)?.clone();
            for (name, value) in item.piece.attrs.iter().filter(|a| !matches!(a.0.as_str(), "name" | "to")) {
                if BY_LAYOUT.contains(&name.as_str()) || LATER.contains(&name.as_str()) {
                    return Err(item.fail(format!("\"{name}\" of a layer in an instance comes from the main component")));
                }
                if !shown.iter().any(|(a, v)| a == name && Some(v.as_str()) == value.as_deref()) {
                    attrs::set(&mut n, name, value.as_deref(), &names).map_err(|e| item.fail(e))?;
                }
            }
            if n != *self.node(found)? {
                self.edit_nodes(&[found], |now| *now = n.clone())?;
            }
        }
        Ok(())
    }

    fn write_property(&mut self, id: NodeId, field: OverrideField, name: &str) -> EditResult {
        let now = self.node(id)?.component.bindings.get(&field).cloned();
        if name == "none" {
            return if now.is_some() { self.bind_property(id, field, None) } else { Ok(()) };
        }
        if now.as_deref() == Some(name) {
            return Ok(());
        }
        let owner = vds_doc::enclosing_component(&self.doc, id).ok_or_else(|| EditError::invalid("a property needs a component around the layer"))?;
        match self.component_properties(owner)?.iter().any(|p| p.name == name) {
            true => self.bind_property(id, field, Some(name)),
            false => self.create_property_from_layer(id, field, Some(name)).map(|_| ()),
        }
    }

    fn screens_by_name(&self) -> Vec<(String, NodeId)> {
        let tops = self.doc.pages.iter().filter_map(|p| self.doc.get(*p)).flat_map(|p| p.children.iter().rev());
        tops.filter_map(|id| Some((self.doc.get(*id)?.name.clone(), *id))).collect()
    }

    fn write_link(&mut self, id: NodeId, to: &str, screens: &[(String, NodeId)]) -> EditResult {
        if print::link_of(&self.doc, self.node(id)?).as_deref() == Some(to) {
            return Ok(());
        }
        let action = match to {
            "none" => return self.drop_link(id),
            "back" => Action::Back,
            web if is_web_link(web) => Action::OpenUrl { url: web.into(), new_tab: true },
            name => {
                let by_id = name.strip_prefix('#').and_then(|n| n.parse().ok()).map(NodeId).filter(|id| self.doc.get(*id).is_some());
                let found = by_id.or_else(|| screens.iter().find(|s| s.0 == name).map(|s| s.1)).ok_or_else(|| {
                    let near = crate::markup::hint(name, screens.iter().map(|s| s.0.as_str()));
                    EditError::invalid(format!("there is no screen \"{name}\" to go to.{near} Use the name of a frame, back or a web address"))
                })?;
                self.connect(id, found)?;
                return Ok(());
            }
        };
        self.drop_link(id)?;
        self.add_reaction(id, Reaction { trigger: Trigger::OnClick, actions: vec![action], transition: None })?;
        Ok(())
    }

    fn drop_link(&mut self, id: NodeId) -> EditResult {
        if print::link_of(&self.doc, self.node(id)?).is_none() {
            return Ok(());
        }
        let at = self.node(id)?.prototype.reactions.iter().position(|r| r.trigger == Trigger::OnClick);
        at.map_or(Ok(()), |at| self.remove_reaction(id, at))
    }
}

fn flow_of(n: &Node) -> Flow {
    match auto_layout_of(n).map(|al| al.direction) {
        Some(LayoutDirection::Horizontal) => Flow::Row,
        Some(LayoutDirection::Vertical) => Flow::Col,
        None => Flow::None,
    }
}

fn flatten(mut piece: Piece, above: Option<usize>, inside: bool, items: &mut Vec<Item>) -> usize {
    let kids = std::mem::take(&mut piece.kids);
    let within = inside || piece.tag == "instance";
    let at = items.len();
    items.push(Item { piece, kids: Vec::new(), above, id: None, old: false, inside });
    items[at].kids = kids.into_iter().map(|k| flatten(k, Some(at), within, items)).collect();
    at
}

/// Matches the ids in the markup with layers of the document.
fn find_old(doc: &Document, items: &mut [Item], how: Write) -> EditResult {
    if let (Write::Replace(id), Some(root)) = (how, items.first_mut()) {
        root.piece.id = Some(Id::Layer(id.0));
    }
    let mut seen = HashSet::new();
    for item in items.iter_mut() {
        let Some(Id::Layer(id)) = item.piece.id else { continue };
        let id = NodeId(id);
        let near = "Leave the id out to make a new layer";
        if matches!(how, Write::Into { .. }) {
            return Err(item.fail(format!("numbers as id mean layers that are there, and this call makes new ones. {near}")));
        }
        let n = layer(doc, id).map_err(|_| item.fail(format!("there is no layer {id}. {near}", id = id.0)))?;
        if !seen.insert(id) {
            return Err(item.fail(format!("layer {} is written twice", id.0)));
        }
        if let Write::Replace(root) = how
            && id != root
            && !ancestors(doc, id).any(|a| a.id == root)
        {
            return Err(item.fail(format!("layer {} is not inside of layer {}", id.0, root.0)));
        }
        let (now, tag) = (attrs::tag_of(n), item.piece.tag.as_str());
        let boxes = ["frame", "row", "col"];
        if now != tag && !(boxes.contains(&now) && boxes.contains(&tag)) && !(now == "icon" && tag == "path") {
            return Err(item.fail(format!("layer {} is a <{now}>, not a <{tag}>. Leave the id out to put a new layer in its place", id.0)));
        }
        if in_instance(doc, id) != item.inside && !(how == Write::Patch && in_instance(doc, id)) {
            return Err(item.fail(format!("layer {} cannot move into or out of an instance", id.0)));
        }
        (item.id, item.old) = (Some(id), true);
    }
    Ok(())
}

pub(super) fn component_by_name(doc: &Document, name: &str) -> EditResult<NodeId> {
    let main = |id: NodeId| doc.get(id).filter(|n| is_main(n)).map(|n| n.id);
    if let Some(id) = name.strip_prefix('#').and_then(|n| n.parse().ok()) {
        return main(NodeId(id)).ok_or_else(|| EditError::invalid(format!("layer {id} is not a main component")));
    }
    let mut mains: Vec<(String, NodeId)> = doc.nodes.values().filter(|n| is_main(n)).map(|n| (print::component_name(doc, n.id), n.id)).collect();
    let found: Vec<NodeId> = doc
        .nodes
        .values()
        .filter(|n| is_main(n) && n.name == name && vds_doc::variant_set(doc, n.id).is_none())
        .map(|n| n.id)
        .chain(mains.iter().filter(|m| m.0 == name).map(|m| m.1))
        .collect();
    let Some(first) = found.first() else {
        mains.sort();
        let near = crate::markup::hint(name, mains.iter().map(|m| m.0.as_str()));
        return Err(EditError::invalid(format!("there is no component \"{name}\".{near}")));
    };
    match found.iter().all(|f| f == first) {
        true => Ok(*first),
        false => Err(EditError::invalid(format!("several components are called \"{name}\". Write of=\"#{}\" with the id of one", first.0))),
    }
}

/// The layer that a tag inside of an instance means: by name, or the next of its kind.
fn inner_layer(doc: &Document, instance: NodeId, item: &Item, taken: &[NodeId]) -> EditResult<NodeId> {
    let name = item.piece.attr("name");
    let mut found = None;
    let mut all = Vec::new();
    doc.walk(instance, |n, _| {
        if n.id == instance || attrs::tag_of(n) != item.piece.tag {
            return;
        }
        all.push(n.name.clone());
        let free = !taken.contains(&n.id) && !in_nested(doc, instance, n.id);
        if found.is_none() && name.map_or(free, |name| n.name == name && !taken.contains(&n.id)) {
            found = Some(n.id);
        }
    });
    found.ok_or_else(|| match name {
        Some(name) => {
            let near = crate::markup::hint(name, all.iter().map(String::as_str));
            item.fail(format!("the component has no <{}> named \"{name}\".{near}", item.piece.tag))
        }
        None => item.fail(format!("the component has no other <{}>. Layers in an instance can only be changed, not added", item.piece.tag)),
    })
}

fn in_nested(doc: &Document, instance: NodeId, id: NodeId) -> bool {
    ancestors(doc, id).take_while(|a| a.id != instance).any(is_instance)
}

struct Writer<'a, 'b> {
    doc: &'a mut Document,
    tx: &'a mut Tx,
    names: &'b Names,
    items: &'b mut Vec<Item>,
    how: Write,
    files: &'b BTreeMap<String, Vec<u8>>,
}

impl Writer<'_, '_> {
    /// Returns how many layers went away.
    fn run(mut self) -> EditResult<usize> {
        let roots: Vec<usize> = (0..self.items.len()).filter(|i| self.items[*i].above.is_none()).collect();
        let was: HashSet<NodeId> = match self.how {
            Write::Replace(id) => subtree(self.doc, id).iter().map(|n| n.id).collect(),
            _ => HashSet::new(),
        };
        let removed: Vec<usize> = (0..self.items.len()).filter(|i| self.items[*i].piece.is_on("remove")).collect();
        let at = match self.how {
            Write::Into { parent, index } => {
                check_room(self.doc, parent, &[])?;
                let n = get(self.doc, parent)?;
                Some((parent, index.unwrap_or(n.children.len()).min(n.children.len())))
            }
            _ => None,
        };
        // Where new content of a page starts.
        let free = at.filter(|(p, _)| self.is_page(*p)).map(|(p, _)| self.free_corner(p));
        for i in &roots {
            if self.items[*i].old {
                continue;
            }
            let Some((parent, _)) = at else {
                return Err(self.items[*i].fail("a patch names layers by id. Put this inside of the layer that should hold it"));
            };
            self.create(*i, parent)?;
        }
        for i in 0..self.items.len() {
            let Some(parent) = self.items[i].above.and_then(|p| self.items[p].id).filter(|_| !self.items[i].inside) else { continue };
            if !self.items[i].old && self.items[i].id.is_none() && !self.items[i].special() && self.items[i].above.is_some_and(|p| self.items[p].old) {
                self.create(i, parent)?;
            }
        }
        self.move_old()?;
        self.create_special(at.map(|a| a.0))?;
        self.put_in_order(at, &roots)?;
        let order: Vec<usize> = (0..self.items.len()).filter(|i| self.items[*i].old && !removed.contains(i)).collect();
        for i in order {
            if !self.items[i].inside || (self.how == Write::Patch && self.items[i].above.is_none()) {
                self.change(i)?;
            }
        }
        for i in removed {
            let item = &self.items[i];
            let id = item.id.filter(|_| item.old).ok_or_else(|| item.fail("only layers that are there can be removed"))?;
            let kept = self.items.iter().filter(|o| o.old && o.id != Some(id)).filter_map(|o| o.id);
            if kept.into_iter().any(|k| ancestors(self.doc, k).any(|a| a.id == id)) {
                return Err(item.fail("this layer goes away, so nothing can be written in it"));
            }
            let parents = remove_layers(self.doc, self.tx, &[id])?;
            relayout(self.doc, &mut self.tx.ed, &parents);
            self.items[i].id = None;
        }
        self.lay_out();
        if let Some(start) = free {
            self.line_up(&roots, start);
        }
        Ok(was.iter().filter(|id| self.doc.get(**id).is_none()).count())
    }

    fn is_page(&self, id: NodeId) -> bool {
        self.doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Page { .. }))
    }

    fn free_corner(&self, page: NodeId) -> Vec2 {
        let kids = self.doc.get(page).map(|p| p.children.clone()).unwrap_or_default();
        match kids.iter().filter_map(|c| node_bounds(self.doc, *c)).reduce(|a, b| a.union(&b)) {
            Some(b) => Vec2::new((b.x + b.w + PAGE_GAP).round(), b.y.round()),
            None => Vec2::ZERO,
        }
    }

    /// New layers on a page without a place go next to each other.
    fn line_up(&mut self, roots: &[usize], start: Vec2) {
        let mut x = start.x;
        for i in roots {
            let item = &self.items[*i];
            let Some(id) = item.id.filter(|_| !item.old) else { continue };
            if item.piece.has("x") || item.piece.has("y") {
                continue;
            }
            if let Some(n) = self.tx.ed.node(self.doc, id) {
                (n.transform.tx, n.transform.ty) = (x, start.y);
                x += n.size.x.ceil() + PAGE_GAP;
            }
        }
    }

    /// Inserts a new item with all plain new items in it.
    fn create(&mut self, at: usize, parent: NodeId) -> EditResult {
        if self.items[at].special() {
            return Ok(());
        }
        let mut nodes = Vec::new();
        let top = self.is_page(parent);
        self.build(at, parent, top, &mut nodes)?;
        let end = get(self.doc, parent)?.children.len();
        add_subtree(self.doc, self.tx, parent, end, nodes).map_err(|e| self.items[at].fail(e))?;
        Ok(())
    }

    fn build(&mut self, at: usize, parent: NodeId, top: bool, nodes: &mut Vec<Node>) -> EditResult {
        let id = self.doc.alloc_id();
        let item = &mut self.items[at];
        item.id = Some(id);
        let item = &self.items[at];
        let mut n = new_layer(item, top, self.names)?;
        (n.id, n.parent) = (id, Some(parent));
        let slot = nodes.len();
        nodes.push(n);
        let mut children = Vec::new();
        for k in item.kids.clone() {
            if self.items[k].old || self.items[k].special() {
                continue;
            }
            self.build(k, id, false, nodes)?;
            children.extend(self.items[k].id);
        }
        nodes[slot].children = children;
        Ok(())
    }

    fn move_old(&mut self) -> EditResult {
        for i in 0..self.items.len() {
            let item = &self.items[i];
            let (true, false, Some(id), Some(to)) = (item.old, item.inside, item.id, item.above.and_then(|p| self.items[p].id)) else { continue };
            let from = parent_of(self.doc, id)?;
            if from == to {
                continue;
            }
            let nodes = subtree(self.doc, id);
            if nodes.iter().any(|n| n.id == to) {
                return Err(item.fail("a layer cannot be put into itself"));
            }
            check_room(self.doc, to, &nodes).map_err(|e| item.fail(e))?;
            let end = get(self.doc, to)?.children.len();
            self.tx.cmd(self.doc, Command::Reparent { id, parent: to, index: end })?;
        }
        Ok(())
    }

    /// Instances come after the components that this markup makes, and those with instances in them last.
    fn create_special(&mut self, around: Option<NodeId>) -> EditResult {
        let mut open: Vec<usize> = (0..self.items.len()).filter(|i| self.items[*i].special() && !self.items[*i].old && !self.items[*i].inside).collect();
        while !open.is_empty() {
            let mut later = Vec::new();
            let count = open.len();
            for i in open.clone() {
                let item = &self.items[i];
                let parent = item.above.map_or(around, |p| self.items[p].id).ok_or_else(|| item.fail("there is no layer that could hold this"))?;
                let id = if item.piece.tag == "svg" {
                    self.create_svg(i, parent)?
                } else {
                    let name = item.piece.attr("of").ok_or_else(|| item.fail("an instance needs the name of its component, like of=\"Button\""))?;
                    let component = component_by_name(self.doc, name).and_then(|c| shown_component(self.doc, c, &[])).map_err(|e| item.fail(e))?;
                    let waits = |j: &usize| {
                        *j != i
                            && self.items[*j]
                                .above
                                .and_then(|p| self.items[p].id)
                                .is_some_and(|p| p == component || ancestors(self.doc, p).any(|a| a.id == component))
                    };
                    if open.iter().any(waits) {
                        later.push(i);
                        continue;
                    }
                    put_instance(self.doc, self.tx, component, parent, usize::MAX, Vec2::ZERO).map_err(|e| self.items[i].fail(e))?
                };
                self.items[i].id = Some(id);
                open.retain(|o| *o != i);
                if let Some(n) = self.tx.ed.node(self.doc, id) {
                    (n.transform.tx, n.transform.ty) = (0., 0.);
                }
                self.change(i)?;
            }
            if later.len() == count {
                return Err(self.items[later[0]].fail("these components hold each other"));
            }
            open = later;
        }
        Ok(())
    }

    fn create_svg(&mut self, at: usize, parent: NodeId) -> EditResult<NodeId> {
        let item = &self.items[at];
        let text = match (item.piece.attr("src"), &item.piece.raw) {
            (Some(src), _) => {
                let bytes = self.files.get(src).ok_or_else(|| item.fail(format!("the drawing \"{src}\" was not read")))?;
                String::from_utf8(bytes.clone()).map_err(|_| item.fail("this file is not an SVG"))?
            }
            (None, Some(raw)) => raw.clone(),
            (None, None) => return Err(item.fail("a drawing needs its source")),
        };
        let name = item.piece.attr("name").unwrap_or("Drawing").to_string();
        let out = media::read_svg(self.doc, &text, &name).map_err(|e| item.fail(e))?;
        for (key, bytes) in out.images {
            self.doc.images.entry(key).or_insert(bytes);
        }
        let end = get(self.doc, parent)?.children.len();
        add_subtree(self.doc, self.tx, parent, end, out.nodes).map_err(|e| self.items[at].fail(e))
    }

    fn put_in_order(&mut self, at: Option<(NodeId, usize)>, roots: &[usize]) -> EditResult {
        if let Some((parent, index)) = at {
            let new: Vec<NodeId> = roots.iter().filter_map(|i| self.items[*i].id).collect();
            let mut wanted: Vec<NodeId> = get(self.doc, parent)?.children.iter().copied().filter(|c| !new.contains(c)).collect();
            wanted.splice(index..index, new);
            apply_order(self.doc, self.tx, parent, &wanted)?;
        }
        for i in 0..self.items.len() {
            let item = &self.items[i];
            let Some(id) = item.id.filter(|_| !item.special() && !item.inside && !item.piece.has("more")) else { continue };
            let listed: Vec<NodeId> = item.kids.iter().filter_map(|k| self.items[*k].id).collect();
            let now = get(self.doc, id)?.children.clone();
            let mut wanted = listed.clone();
            if item.old && self.how == Write::Patch {
                wanted = now.clone();
                let mut last = None;
                for k in &item.kids {
                    let Some(kid) = self.items[*k].id else { continue };
                    if !self.items[*k].old {
                        wanted.retain(|w| *w != kid);
                        let place = last.and_then(|l| wanted.iter().position(|w| *w == l)).map_or(wanted.len(), |p| p + 1);
                        wanted.insert(place, kid);
                    }
                    last = Some(kid);
                }
            } else if item.piece.tag != "other" {
                let gone: Vec<NodeId> = now.iter().copied().filter(|c| !listed.contains(c)).collect();
                for g in &gone {
                    self.tx.cmd(self.doc, Command::Remove { id: *g })?;
                }
            } else {
                continue;
            }
            apply_order(self.doc, self.tx, id, &wanted)?;
        }
        Ok(())
    }

    /// Gives a layer that is there the attributes of its tag.
    fn change(&mut self, at: usize) -> EditResult {
        let item = &self.items[at];
        let Some(id) = item.id else { return Ok(()) };
        let line = item.piece.line;
        let shown = attrs::show(self.doc, id, self.names);
        let value_of = |name: &str| shown.iter().find(|a| a.0 == name).map(|a| a.1.clone());
        let full = self.how != Write::Patch && item.old;
        let tag = item.piece.tag.clone();
        let top = self.doc.get(id).and_then(|n| n.parent).is_some_and(|p| self.is_page(p));
        let mut wanted: Vec<(String, Option<String>)> = Vec::new();
        let now = self.doc.get(id).map(attrs::tag_of).unwrap_or_default();
        if tag != now && matches!(tag.as_str(), "frame" | "row" | "col") {
            wanted.push(("dir".into(), Some(if tag == "frame" { "none".into() } else { tag.clone() })));
        }
        if full {
            for name in attrs::known(&tag) {
                if item.piece.has(name) || BY_LAYOUT.contains(&name) || LATER.contains(&name) || matches!(name, "dir" | "kind") {
                    continue;
                }
                if let Some(default) = attrs::default(&tag, name, top)
                    && value_of(name).is_some_and(|v| v != default)
                {
                    wanted.push((name.into(), Some(default.into())));
                }
            }
        }
        for (name, value) in &item.piece.attrs {
            let same = value_of(name).or_else(|| attrs::default(&tag, name, top).map(String::from)).is_some_and(|v| v == value.as_deref().unwrap_or("true"));
            if !same && !matches!(name.as_str(), "id" | "remove" | "more" | "of" | "src" | "kind") && !LATER.contains(&name.as_str()) {
                wanted.push((name.clone(), value.clone()));
            }
        }
        let of = item.piece.attr("of").filter(|of| item.old && value_of("of").as_deref() != Some(of)).map(String::from);
        let text = item.piece.text.clone().filter(|t| full || !t.content.is_empty());
        let mut sides = Vec::new();
        for (across, name) in [(true, "w"), (false, "h")] {
            match item.piece.attr(name) {
                Some(v) => sides.extend((value_of(name).as_deref() != Some(v)).then(|| (across, v.to_string()))),
                // What hugs is written without a size.
                None if full && value_of(name).is_some() && matches!(tag.as_str(), "row" | "col" | "text") => sides.push((across, "hug".into())),
                None => {}
            }
        }
        if full && !item.piece.has("absolute") && value_of("absolute").is_some() {
            wanted.push(("absolute".into(), Some("false".into())));
        }
        if full && !item.piece.has("rotate") && value_of("rotate").is_some() {
            wanted.push(("rotate".into(), Some("0".into())));
        }
        if let Some(of) = of {
            let component = component_by_name(self.doc, &of).and_then(|c| shown_component(self.doc, c, &[])).map_err(|e| fail(line, e))?;
            components::swap(self.doc, self.tx, id, component).map_err(|e| fail(line, e))?;
        }
        if tag == "icon"
            && let Some((_, Some(name))) = wanted.iter().find(|w| w.0 == "name").cloned()
        {
            wanted.retain(|w| w.0 != "name");
            let mut n = get(self.doc, id)?.clone();
            icons::draw(&mut n, &name).map_err(|e| fail(line, e))?;
            self.put(id, n);
        }
        let mut n = get(self.doc, id)?.clone();
        for (name, value) in wanted.iter().filter(|w| !BY_LAYOUT.contains(&w.0.as_str())) {
            attrs::set(&mut n, name, value.as_deref(), self.names).map_err(|e| fail(line, format!("{name}: {e}")))?;
        }
        if let (Some(words), NodeKind::Text(t)) = (&text, &mut n.kind)
            && said(t, self.names) != said(&spoken(t, words, self.names, line)?, self.names)
        {
            let derived = attrs::plain_name(get(self.doc, id)?).is_some_and(|p| p == n.name);
            *t = spoken(t, words, self.names, line)?;
            if derived && !wanted.iter().any(|w| w.0 == "name") {
                n.name = attrs::plain_name(&n).unwrap_or_default();
            }
        }
        if n != *get(self.doc, id)? {
            self.put(id, n);
        }
        let cut = wanted.iter().any(|w| w.0 == "lines") && !self.items[at].piece.has("h");
        self.place(at, id, &wanted, sides)?;
        if cut {
            self.fit_lines(id);
            layout::relayout_around(self.doc, &mut self.tx.ed, id);
        }
        Ok(())
    }

    /// A text that shows some of its lines is as high as those.
    fn fit_lines(&mut self, id: NodeId) {
        let Some(n) = self.doc.get(id) else { return };
        let NodeKind::Text(t) = &n.kind else { return };
        let (TextAutoResize::Truncate, Some(lines)) = (t.auto_resize, t.max_lines) else { return };
        let measure = vds_engine::textmeasure::measure;
        let one = measure(&TextProps { content: "X".into(), runs: Vec::new(), ..t.clone() }, None).y;
        let high = measure(t, Some(n.size.x.max(1.))).y.min(one * lines as f32);
        if (n.size.y - high).abs() > 1e-3
            && let Some(n) = self.tx.ed.node(self.doc, id)
        {
            n.size.y = high;
        }
    }

    fn put(&mut self, id: NodeId, new: Node) {
        crate::editor::edit_each(self.doc, &mut self.tx.ed, &[id], &mut |n| *n = new.clone());
    }

    fn place(&mut self, at: usize, id: NodeId, wanted: &[(String, Option<String>)], sides: Vec<(bool, String)>) -> EditResult {
        let line = self.items[at].piece.line;
        let find = |name: &str| wanted.iter().find(|w| w.0 == name).map(|w| w.1.clone().unwrap_or_else(|| "true".into()));
        if let Some(on) = find("absolute") {
            let on = values::flag(Some(&on)).map_err(|e| fail(line, e))?;
            crate::editor::edit_each(self.doc, &mut self.tx.ed, &[id], &mut |n| n.layout_child.absolute = on);
        }
        for (across, text) in sides {
            let key = if across { "width" } else { "height" };
            if text.starts_with('$') {
                let v = self.names.variable(&text, VariableKind::Number).map_err(|e| fail(line, e))?;
                self.size(id, across, Side::Fixed(f32::NAN)).map_err(|e| fail(line, e))?;
                if let Some(n) = self.tx.ed.node(self.doc, id) {
                    n.variables.bindings.insert(key.into(), v);
                }
                continue;
            }
            let side = attrs::side(&text).map_err(|e| fail(line, e))?;
            if self.doc.get(id).is_some_and(|n| n.variables.bindings.contains_key(key))
                && let Some(n) = self.tx.ed.node(self.doc, id)
            {
                n.variables.bindings.remove(key);
            }
            self.size(id, across, side).map_err(|e| fail(line, e))?;
        }
        let number = |name: &str| find(name).map(|v| values::number(&v).map_err(|e| fail(line, e))).transpose();
        let p = Placement { x: number("x")?, y: number("y")?, rotation: number("rotate")?, ..Default::default() };
        let written = &self.items[at].piece;
        if (written.has("x") || written.has("y")) && in_flow(self.doc, id) {
            return Err(fail(line, attrs::FLOWS));
        }
        if p != Placement::default() {
            place_in(self.doc, &mut self.tx.ed, id, &p);
        }
        Ok(())
    }

    fn size(&mut self, id: NodeId, across: bool, side: Side) -> EditResult {
        let ed = &mut self.tx.ed;
        match side {
            Side::Hug => arrange::size_by(self.doc, ed, id, across, Sizing::Hug)?,
            Side::Fill if in_flow(self.doc, id) => arrange::size_by(self.doc, ed, id, across, Sizing::Fill)?,
            Side::Fill => self.stretch(id, across)?,
            Side::Fixed(v) => {
                let (w, h) = if across { (Some(v), None) } else { (None, Some(v)) };
                fix_sizing(self.doc, ed, id, across, !across);
                place_in(self.doc, ed, id, &Placement { w, h, ..Default::default() });
            }
        }
        refit_text(self.doc, &mut self.tx.ed, id);
        layout::relayout_around(self.doc, &mut self.tx.ed, id);
        Ok(())
    }

    /// In a frame without auto layout, `fill` is the rest of the frame, and stays that when it is resized.
    fn stretch(&mut self, id: NodeId, across: bool) -> EditResult {
        let n = get(self.doc, id)?;
        let parent = get(self.doc, parent_of(self.doc, id)?)?;
        if !parent.kind.frame_props().is_some() {
            return Err(EditError::invalid("fill needs a frame, row or col around this layer"));
        }
        let room = if across { parent.size.x - n.transform.tx } else { parent.size.y - n.transform.ty }.max(1.);
        let (w, h) = if across { (Some(room), None) } else { (None, Some(room)) };
        if let Some(n) = self.tx.ed.node(self.doc, id) {
            let c = &mut n.constraints;
            *if across { &mut c.horizontal } else { &mut c.vertical } = Constraint::Stretch;
            attrs::set_side(n, across, Side::Fixed(room));
        }
        place_in(self.doc, &mut self.tx.ed, id, &Placement { w, h, ..Default::default() });
        Ok(())
    }

    /// Lays out new layers, and lets texts wrap that would stick out of their container.
    fn lay_out(&mut self) {
        let new: Vec<(usize, NodeId)> =
            (0..self.items.len()).filter(|i| !self.items[*i].old && !self.items[*i].inside).filter_map(|i| Some((i, self.items[i].id?))).collect();
        let tops: Vec<NodeId> = new.iter().filter(|(i, _)| self.items[*i].above.is_none_or(|p| self.items[p].old)).map(|(_, id)| *id).collect();
        // A parent that hugs has to know how large its filling children are by themselves.
        let mut waiting = Vec::new();
        for (_, id) in &new {
            for across in [true, false] {
                if !attrs::fills_a_hug(self.doc, *id, across) {
                    continue;
                }
                if let Some(n) = self.tx.ed.node(self.doc, *id) {
                    attrs::set_side(n, across, Side::Hug);
                    waiting.push((*id, across));
                }
            }
        }
        for id in &tops {
            layout::relayout_around(self.doc, &mut self.tx.ed, *id);
        }
        for (id, across) in &waiting {
            if let Some(n) = self.tx.ed.node(self.doc, *id) {
                attrs::set_side(n, *across, Side::Fill);
            }
        }
        for (i, id) in new.iter().copied() {
            for (across, name) in [(true, "w"), (false, "h")] {
                let Some(n) = self.doc.get(id) else { continue };
                let asked = matches!(self.items[i].piece.attr(name), Some("fill" | "full" | "100%"));
                if asked && !in_flow(self.doc, id) && n.parent.and_then(|p| self.doc.get(p)).is_some_and(|p| p.kind.frame_props().is_some()) {
                    let _ = self.stretch(id, across);
                    layout::relayout_around(self.doc, &mut self.tx.ed, id);
                } else if across && !self.items[i].piece.has(name) && attrs::wants_fill(self.doc, n, across) {
                    if let Some(n) = self.tx.ed.node(self.doc, id) {
                        attrs::set_side(n, across, Side::Fill);
                    }
                    let top = std::iter::successors(Some(id), |id| in_flow(self.doc, *id).then(|| self.doc.get(*id)?.parent).flatten()).last();
                    layout::relayout_around(self.doc, &mut self.tx.ed, top.unwrap_or(id));
                }
            }
        }
        // A width that changes the lines of a text changes the heights above it, and those can change more.
        for _ in 0..6 {
            let boxes = |doc: &Document| new.iter().filter_map(|(_, id)| doc.get(*id)).map(|n| (n.size, n.transform)).collect::<Vec<_>>();
            let before = boxes(self.doc);
            for (i, id) in &new {
                if self.items[*i].piece.has("lines") && !self.items[*i].piece.has("h") {
                    self.fit_lines(*id);
                }
            }
            for id in &tops {
                layout::relayout_around(self.doc, &mut self.tx.ed, *id);
            }
            if boxes(self.doc) == before {
                break;
            }
        }
        // Pins and turns move a layer while the sizes around it settle. What was written counts at the end.
        for (i, id) in new {
            let piece = &self.items[i].piece;
            if in_flow(self.doc, id) || !(piece.has("x") || piece.has("y")) {
                continue;
            }
            let Some(now) = self.doc.get(id).map(arrange::placement) else { continue };
            let at = |name: &str, now: Option<f32>| piece.attr(name).and_then(|v| values::number(v).ok()).filter(|v| now.is_none_or(|n| (n - v).abs() > 1e-3));
            let size = Placement { w: at("w", now.w), h: at("h", now.h), ..Default::default() };
            let place = Placement { x: at("x", None), y: at("y", None), ..Default::default() };
            for p in [size, place].iter().filter(|p| **p != Placement::default()) {
                place_in(self.doc, &mut self.tx.ed, id, p);
            }
        }
    }
}

/// A new layer with the attributes of its tag.
fn new_layer(item: &Item, top: bool, names: &Names) -> EditResult<Node> {
    let piece = &item.piece;
    let mut n = attrs::fresh(&piece.tag).ok_or_else(|| {
        item.fail(match piece.tag.as_str() {
            "set" => "a set is made from components, with combine_variants of design_operation".to_string(),
            tag => format!("<{tag}> can only be changed here, not made"),
        })
    })?;
    let line = piece.line;
    let said = |name: &str, e: String| fail(line, format!("{name}: {e}"));
    if top && matches!(piece.tag.as_str(), "frame" | "row" | "col") {
        n.fills = vec![Paint::solid(Color::WHITE)];
        if let Some(f) = n.kind.frame_props_mut() {
            f.clips_content = true;
        }
    }
    let bare = !piece.has("fill") && !piece.has("border");
    if bare && matches!(piece.tag.as_str(), "rect" | "ellipse" | "polygon" | "star") && piece.attr("glass").is_none() {
        n.fills = vec![Paint::solid(Color::rgb(0xD9, 0xD9, 0xD9))];
    }
    if matches!(piece.tag.as_str(), "line" | "icon") {
        n.stroke.paints = vec![Paint::solid(Color::BLACK)];
    }
    if let Some(d) = piece.attr("d") {
        attrs::set(&mut n, "d", Some(d), names).map_err(|e| said("d", e))?;
    }
    if piece.tag == "path" && !piece.has("d") {
        return Err(item.fail("a path needs its lines in d, like d=\"M0 0L20 20\""));
    }
    let drawn = n.size;
    for (across, name) in [(true, "w"), (false, "h")] {
        let Some(text) = piece.attr(name) else { continue };
        if text.starts_with('$') {
            let id = names.variable(text, VariableKind::Number).map_err(|e| said(name, e))?;
            n.variables.bindings.insert(if across { "width" } else { "height" }.into(), id);
            let now = if across { n.size.x } else { n.size.y };
            attrs::set_side(&mut n, across, Side::Fixed(now));
            continue;
        }
        let side = attrs::side(text).map_err(|e| said(name, e))?;
        if side == Side::Hug && !matches!(n.kind, NodeKind::Text(_)) && auto_layout_of(&n).is_none() {
            return Err(item.fail(format!("{name}=hug needs a text, a row or a col. Give <{}> a number", piece.tag)));
        }
        if side == Side::Fill && top {
            return Err(item.fail(format!("{name}=fill needs a layer around it. Give a number, like {}", if across { "w=390" } else { "h=844" })));
        }
        attrs::set_side(&mut n, across, side);
    }
    if piece.tag == "path" {
        let (sx, sy) = (n.size.x / drawn.x, n.size.y / drawn.y);
        if let NodeKind::Vector { paths, network } = &mut n.kind
            && let Some(net) = network
        {
            *net = net.transformed(&Affine { a: sx, d: sy, ..Affine::IDENTITY });
            *paths = net.to_paths();
        }
    }
    if piece.tag == "icon" {
        let name = piece.attr("name").ok_or_else(|| item.fail("an icon needs a name, like name=search"))?;
        icons::draw(&mut n, name).map_err(|e| item.fail(e))?;
    }
    let mut attributes: Vec<_> = piece.attrs.iter().collect();
    attributes.sort_by_key(|a| a.0 != "size");
    for (name, value) in attributes {
        let skip = BY_LAYOUT.contains(&name.as_str()) || LATER.contains(&name.as_str()) || matches!(name.as_str(), "d" | "remove" | "more" | "kind");
        if skip || (name == "name" && piece.tag == "icon") {
            continue;
        }
        attrs::set(&mut n, name, value.as_deref(), names).map_err(|e| said(name, e))?;
    }
    if let (NodeKind::Text(t), Some(words)) = (&mut n.kind, &piece.text) {
        *t = spoken(t, words, names, line)?;
        let size = layout::fit_text(t, n.size);
        n.size = size;
    }
    if !piece.has("name") && piece.tag != "icon" {
        n.name = attrs::plain_name(&n).unwrap_or_else(|| kind_name(&n.kind).into());
    }
    n.layout_child.absolute = piece.is_on("absolute");
    set_corner(&mut n, item, line)?;
    Ok(n)
}

fn set_corner(n: &mut Node, item: &Item, line: usize) -> EditResult {
    let read = |name: &str| match item.piece.attr(name) {
        Some(v) => values::range(v, -1e6, 1e6).map_err(|e| fail(line, format!("{name}: {e}"))),
        None => Ok(0.),
    };
    let (x, y, turn) = (read("x")?, read("y")?, read("rotate")?);
    n.transform = Affine::translate(x, y);
    if turn != 0. {
        let c = Vec2::new(n.size.x / 2., n.size.y / 2.);
        n.transform = Affine::translate(x + c.x, y + c.y) * Affine::rotate(turn.to_radians()) * Affine::translate(-c.x, -c.y);
    }
    Ok(())
}

fn pictures_of(n: &Node) -> Vec<&str> {
    let words = match &n.kind {
        NodeKind::Text(t) => std::iter::once(&t.style).chain(t.runs.iter().map(|r| &r.style)).flat_map(|s| &s.fills).collect(),
        _ => Vec::new(),
    };
    let all = n.fills.iter().chain(&n.stroke.paints).chain(words);
    all.filter_map(|p| if let vds_doc::PaintKind::Image { image_ref, .. } = &p.kind { Some(image_ref.as_str()) } else { None }).collect()
}

fn said(t: &TextProps, names: &Names) -> String {
    print::inner_text(t, names)
}

/// A text with other words. Parts that look different are those of the markup.
fn spoken(t: &TextProps, words: &Inline, names: &Names, line: usize) -> EditResult<TextProps> {
    let mut out = TextProps { content: words.content.clone(), runs: Vec::new(), ..t.clone() };
    for (range, styles) in &words.spans {
        let mut style = t.style.clone();
        for (name, value) in styles {
            if name != "color" {
                attrs::set_style(&mut style, name, value).map_err(|e| fail(line, format!("{name}: {e}")))?;
                continue;
            }
            let paints = values::paints(value, names, &[]).map_err(|e| fail(line, format!("color: {e}")))?;
            style.fills = paints
                .into_iter()
                .map(|p| p.variable.and_then(|v| names.color(&v)).map_or(p.paint.clone(), |c| Paint { opacity: p.paint.opacity, ..Paint::solid(c) }))
                .collect();
        }
        if style != t.style {
            out.runs.push(TextRun { start: range.start, end: range.end, style });
        }
    }
    Ok(out)
}
