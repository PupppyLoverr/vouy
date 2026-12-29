//! Layers as markup.

use std::fmt::Write;

use vds_doc::{Action, Document, Node, NodeId, NodeKind, OverrideField, PropValue, TextProps, Trigger, instance_component, prop_defs, variant_set};

use super::attrs::{self, BY_LAYOUT};
use super::parse::{escape, quote};
use super::values::Names;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Leave the ids out, for a copy.
    pub ids: bool,
    /// How many levels to go down.
    pub depth: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { ids: true, depth: usize::MAX }
    }
}

/// A layer, or every layer of a page.
pub fn print(doc: &Document, id: NodeId, options: Options) -> String {
    let names = Names::of(doc);
    let mut out = String::new();
    match doc.get(id).map(|n| &n.kind) {
        Some(NodeKind::Page { .. }) => doc.get(id).into_iter().flat_map(|n| &n.children).for_each(|c| element(doc, *c, 0, options, &names, &mut out)),
        _ => element(doc, id, 0, options, &names, &mut out),
    }
    out
}

fn attribute(out: &mut String, name: &str, value: &str) {
    let bare =
        !value.is_empty() && !value.ends_with('/') && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '$' | '#' | '%' | '/'));
    let _ = match (value, bare) {
        ("true", _) => write!(out, " {name}"),
        (_, true) => write!(out, " {name}={value}"),
        _ => write!(out, " {name}=\"{}\"", quote(value)),
    };
}

fn element(doc: &Document, id: NodeId, level: usize, options: Options, names: &Names, out: &mut String) {
    let Some(n) = doc.get(id) else { return };
    let tag = attrs::tag_of(n);
    let indent = "  ".repeat(level);
    let _ = write!(out, "{indent}<{tag}");
    if options.ids {
        attribute(out, "id", &id.0.to_string());
    }
    for (name, value) in attrs::show(doc, id, names) {
        attribute(out, name, &value);
    }
    if let NodeKind::Text(t) = &n.kind {
        let _ = writeln!(out, ">{}</text>", inner_text(t, names));
        return;
    }
    if tag == "instance" {
        let mut inner = String::new();
        changes(doc, n, level + 1, options, names, &mut inner);
        let _ = if inner.is_empty() { writeln!(out, "/>") } else { writeln!(out, ">\n{inner}{indent}</instance>") };
        return;
    }
    if n.children.is_empty() || !n.kind.is_container() {
        out.push_str("/>\n");
    } else if level + 1 >= options.depth || tag == "other" {
        let _ = writeln!(out, " more={}/>", n.children.len());
    } else {
        out.push_str(">\n");
        n.children.iter().for_each(|c| element(doc, *c, level + 1, options, names, out));
        let _ = writeln!(out, "{indent}</{tag}>");
    }
}

/// What an instance has of its own: values of properties, and layers that were changed.
fn changes(doc: &Document, n: &Node, level: usize, options: Options, names: &Names, out: &mut String) {
    let indent = "  ".repeat(level);
    // A value can be left over from another main component.
    let known: Vec<String> = instance_component(n).map(|c| prop_defs(doc, c).into_iter().map(|d| d.name).collect()).unwrap_or_default();
    for (name, value) in n.component.values.iter().filter(|v| known.contains(v.0)) {
        let value = match value {
            PropValue::Bool(b) => b.to_string(),
            PropValue::Text(t) | PropValue::Variant(t) => t.clone(),
            PropValue::Instance(id) => component_name(doc, *id),
        };
        let _ = writeln!(out, "{indent}<prop name=\"{}\" value=\"{}\"/>", quote(name), quote(&value));
    }
    let mut changed = Vec::new();
    doc.walk(n.id, |c, _| {
        let own = |f: &OverrideField| !matches!(f, OverrideField::Size | OverrideField::Transform | OverrideField::Name | OverrideField::MainComponent);
        if c.id != n.id && c.component.overrides.iter().any(own) {
            changed.push(c.id);
        }
    });
    for id in changed {
        let Some(c) = doc.get(id) else { continue };
        let tag = attrs::tag_of(c);
        let _ = write!(out, "{indent}<{tag}");
        if options.ids {
            attribute(out, "id", &id.0.to_string());
        } else {
            attribute(out, "name", &c.name);
        }
        for (name, value) in
            attrs::show(doc, id, names).into_iter().filter(|(a, _)| !BY_LAYOUT.contains(a) && !matches!(*a, "name" | "of" | "prop" | "prop-visible"))
        {
            attribute(out, name, &value);
        }
        let _ = match &c.kind {
            NodeKind::Text(t) => writeln!(out, ">{}</text>", inner_text(t, names)),
            _ => writeln!(out, "/>"),
        };
    }
}

/// The content of a text, with a span for every part that looks different.
pub fn inner_text(t: &TextProps, names: &Names) -> String {
    let mut out = String::new();
    let mut at = 0;
    let mut space = true;
    let mut put = |from: usize, to: usize, out: &mut String| {
        let part = t.content.get(from..to).unwrap_or_default();
        out.push_str(&escape(part, space, matches!(t.content[to..].chars().next(), None | Some('\n'))));
        space = part.chars().last().map_or(space, |c| c == ' ' || c == '\n');
    };
    let mut runs: Vec<_> = t.runs.iter().filter(|r| r.start < r.end && r.end <= t.content.len()).collect();
    runs.sort_by_key(|r| r.start);
    for r in runs.into_iter() {
        let difference = attrs::style_difference(&t.style, &r.style, names);
        if r.start < at || difference.is_empty() {
            continue;
        }
        put(at, r.start, &mut out);
        out.push_str("<span");
        difference.iter().for_each(|(name, value)| attribute(&mut out, name, value));
        out.push('>');
        put(r.start, r.end, &mut out);
        out.push_str("</span>");
        at = r.end;
    }
    put(at, t.content.len(), &mut out);
    out
}

/// How `of` names a main component: by name, or by id when several have it.
pub fn component_name(doc: &Document, id: NodeId) -> String {
    let named = |id: NodeId| {
        let n = doc.get(id)?;
        let set = variant_set(doc, id).and_then(|s| doc.get(s));
        Some(set.map_or_else(|| n.name.clone(), |s| format!("{}/{}", s.name, n.name)))
    };
    let Some(name) = named(id) else { return format!("#{}", id.0) };
    let same =
        doc.nodes.values().filter(|n| matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_)) && named(n.id).as_ref() == Some(&name)).count();
    if same == 1 && !name.starts_with('#') { name } else { format!("#{}", id.0) }
}

/// Where a click on the layer leads: the name of a screen, `back`, or a web address.
pub fn link_of(doc: &Document, n: &Node) -> Option<String> {
    n.prototype.reactions.iter().filter(|r| r.trigger == Trigger::OnClick).find_map(|r| match r.actions.as_slice() {
        [Action::Navigate { dest, .. }] => {
            let name = &doc.get(*dest)?.name;
            let same = doc.pages.iter().filter_map(|p| doc.get(*p)).flat_map(|p| &p.children).filter(|c| doc.get(**c).is_some_and(|c| c.name == *name));
            Some(if same.count() == 1 && name != "back" && !name.starts_with('#') { name.clone() } else { format!("#{}", dest.0) })
        }
        [Action::Back] => Some("back".into()),
        [Action::OpenUrl { url, .. }] => Some(url.clone()),
        _ => None,
    })
}

/// Whether two layers show the same instance.
pub fn shows(doc: &Document, id: NodeId, component: NodeId) -> bool {
    doc.get(id).and_then(instance_component) == Some(component)
}
