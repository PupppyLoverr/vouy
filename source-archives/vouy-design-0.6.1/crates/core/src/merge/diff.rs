//! What is different between two versions of a design, in plain words.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Map, Value, json};
use vds_doc::{Document, Node, NodeId, NodeKind};

use super::words::{self, title};

/// Properties of one layer that are listed. The rest is counted.
const MAX_PROPERTIES: usize = 40;
const HIDDEN: [&str; 7] = ["id", "parent", "children", "source_id", "fill_geometry", "stroke_geometry", "network"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Added,
    Removed,
    Moved,
    Changed,
}

impl What {
    pub fn name(self) -> &'static str {
        match self {
            What::Added => "added",
            What::Removed => "removed",
            What::Moved => "moved",
            What::Changed => "changed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: String,
    pub old: String,
    pub new: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub what: What,
    /// The page or layer. Things such as variables have none.
    pub layer: Option<NodeId>,
    pub page: Option<NodeId>,
    pub title: String,
    /// Layers inside one that was added or removed.
    pub inside: usize,
    pub properties: Vec<Property>,
}

impl Change {
    /// The details without the title.
    pub fn details(&self) -> String {
        if matches!(self.what, What::Added | What::Removed) {
            return match self.inside {
                0 => String::new(),
                1 => "with 1 layer inside".into(),
                n => format!("with {n} layers inside"),
            };
        }
        let one = |p: &Property| if p.old == p.new { p.name.clone() } else { format!("{} {} to {}", p.name, p.old, p.new) };
        let mut parts: Vec<String> = self.properties.iter().take(MAX_PROPERTIES).map(one).collect();
        if self.properties.len() > MAX_PROPERTIES {
            parts.push(format!("{} more", self.properties.len() - MAX_PROPERTIES));
        }
        parts.join(", ")
    }

    pub fn sentence(&self) -> String {
        let what = match self.what {
            What::Added => "Added",
            What::Removed => "Removed",
            What::Moved => "Moved",
            What::Changed => "Changed",
        };
        let id = self.layer.map(|id| format!(" ({})", id.0)).unwrap_or_default();
        let details = self.details();
        let between = match self.what {
            _ if details.is_empty() => "",
            What::Added | What::Removed => " ",
            _ => ": ",
        };
        format!("{what} {}{id}{between}{details}.", words::lower(&self.title))
    }

    pub fn json(&self) -> Value {
        let mut out = json!({"change": self.what.name(), "what": self.title});
        if let Some(id) = self.layer {
            out["id"] = json!(id.0);
        }
        if let Some(page) = self.page {
            out["page"] = json!(page.0);
        }
        if self.inside > 0 {
            out["inside"] = json!(self.inside);
        }
        if !self.properties.is_empty() {
            out["properties"] = self.properties.iter().take(MAX_PROPERTIES).map(|p| json!({"name": p.name, "old": p.old, "new": p.new})).collect();
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct Diff {
    /// Whether both look like versions of one file.
    pub related: bool,
    pub changes: Vec<Change>,
    /// Names of the pages in both.
    pub pages: BTreeMap<NodeId, String>,
}

pub(crate) const UNRELATED: &str = "These files do not share their layers. They are compared by layer id, so the list says little.";

impl Diff {
    /// One line for each change, under the name of its page.
    pub fn text(&self) -> String {
        let mut out = String::new();
        if !self.related {
            out.push_str(UNRELATED);
            out.push('\n');
        }
        if self.changes.is_empty() {
            out.push_str("Nothing is different.\n");
        }
        let mut page = None;
        for (i, c) in self.changes.iter().enumerate() {
            if i == 0 || c.page != page {
                page = c.page;
                out.push_str(&match page {
                    Some(id) => format!("Page \"{}\"\n", self.pages.get(&id).map_or("", String::as_str)),
                    None => "File\n".into(),
                });
            }
            out.push_str("  ");
            out.push_str(&c.sentence());
            out.push('\n');
        }
        out
    }
}

/// What has to be done to `old` to get `new`.
pub fn compare(old: &Document, new: &Document) -> Diff {
    let mut changes = Vec::new();
    let every: BTreeSet<NodeId> = old.pages.iter().chain(&new.pages).copied().collect();
    let gone = |id: &&NodeId| !new.pages.contains(id);
    for page in new.pages.iter().chain(old.pages.iter().filter(gone)) {
        on_page(old, new, *page, &mut changes);
    }
    rest(old, new, &mut changes);
    let name = |id: &NodeId| (*id, new.get(*id).or(old.get(*id)).map(|n| n.name.clone()).unwrap_or_default());
    Diff { related: super::related(old, new), changes, pages: every.iter().map(name).collect() }
}

/// Files that were changed apart can use one id for two layers.
fn is_same(a: &Node, b: &Node) -> bool {
    std::mem::discriminant(&a.kind) == std::mem::discriminant(&b.kind) || a.name == b.name
}

fn on_page(old: &Document, new: &Document, page: NodeId, out: &mut Vec<Change>) {
    let kept = |id: NodeId| old.get(id).zip(new.get(id)).filter(|(a, b)| is_same(a, b));
    let count = |doc: &Document, id: NodeId| {
        let mut n = 0;
        doc.walk(id, |_, depth| n += usize::from(depth > 0));
        n
    };
    let alone = |what, doc: &Document, n: &Node| Change {
        what,
        layer: Some(n.id),
        page: Some(page),
        title: title(n),
        inside: count(doc, n.id),
        properties: Vec::new(),
    };
    let mut layers = Vec::new();
    new.walk(page, |n, _| layers.push(n.id));
    for id in layers {
        let Some(n) = new.get(id) else { continue };
        let Some((a, b)) = kept(id) else {
            // What was added along with the layer around it is counted there.
            if n.parent.is_none_or(|p| kept(p).is_some()) {
                out.push(alone(What::Added, new, n));
            }
            continue;
        };
        if a == b || follows(old, new, a, b) {
            continue;
        }
        let mut properties = differences(a, b);
        let mut moved = properties.iter().all(|p| matches!(p.name.as_str(), "x" | "y"));
        if a.parent != b.parent {
            let name = |d: &Document, p: Option<NodeId>| p.and_then(|p| d.get(p)).map_or_else(|| "nowhere".into(), |p| words::lower(&title(p)));
            // Its place counts from the layer around it, so the numbers say nothing here.
            properties.retain(|p| !matches!(p.name.as_str(), "x" | "y"));
            moved = properties.is_empty();
            properties.insert(0, Property { name: "from".into(), old: name(old, a.parent), new: name(new, b.parent) });
        }
        let stayed = |list: &[NodeId], other: &Node| list.iter().copied().filter(|c| other.children.contains(c)).collect::<Vec<_>>();
        if a.children != b.children && stayed(&a.children, b) != stayed(&b.children, a) {
            properties.push(Property { name: "order of the layers inside".into(), old: String::new(), new: String::new() });
            moved = false;
        }
        if !properties.is_empty() {
            let what = if moved { What::Moved } else { What::Changed };
            out.push(Change { what, layer: Some(id), page: Some(page), title: title(b), inside: 0, properties });
        }
    }
    let mut layers = Vec::new();
    old.walk(page, |n, _| layers.push(n.id));
    for id in layers {
        if let Some(n) = old.get(id).filter(|n| kept(id).is_none() && n.parent.is_none_or(|p| kept(p).is_some())) {
            out.push(alone(What::Removed, old, n));
        }
    }
}

/// Whether a layer of an instance only follows its main component, which is listed itself.
fn follows(old: &Document, new: &Document, a: &Node, b: &Node) -> bool {
    let main = |d: &Document, n: &Node| n.component.source.filter(|_| !matches!(n.kind, NodeKind::Instance { .. })).and_then(|s| d.get(s)).cloned();
    a.component == b.component && a.parent == b.parent && matches!((main(old, a), main(new, b)), (Some(x), Some(y)) if x != y)
}

fn differences(a: &Node, b: &Node) -> Vec<Property> {
    let bare = |n: &Node| serde_json::to_value(Node { children: Vec::new(), parent: None, ..n.clone() }).unwrap_or_default();
    let mut out = Vec::new();
    walk(&bare(a), &bare(b), &mut Vec::new(), &mut out);
    out
}

fn walk(a: &Value, b: &Value, path: &mut Vec<String>, out: &mut Vec<Property>) {
    if a == b {
        return;
    }
    let last = path.last().cloned().unwrap_or_default();
    let mut add = |name: &str, old: String, new: String| {
        if old != new || !out.iter().any(|p| p.name == name) {
            out.push(Property { name: name.into(), old, new });
        }
    };
    if let (Value::Object(x), Value::Object(y)) = (a, b) {
        let number = |m: &Map<String, Value>, k: &str| m.get(k).and_then(Value::as_f64).unwrap_or_default();
        if last == "transform" {
            for (key, name) in [("tx", "x"), ("ty", "y")] {
                if number(x, key) != number(y, key) {
                    add(name, words::show("", &x[key]), words::show("", &y[key]));
                }
            }
            if ["a", "b", "c", "d"].iter().any(|k| number(x, k) != number(y, k)) {
                let turn = |m| format!("{} degrees", words::show("", &json!(f64::atan2(number(m, "b"), number(m, "a")).to_degrees())));
                add("rotation", turn(x), turn(y));
            }
            return;
        }
        if last == "size" && path.len() == 1 {
            for (key, name) in [("x", "width"), ("y", "height")] {
                if number(x, key) != number(y, key) {
                    add(name, words::show("", &x[key]), words::show("", &y[key]));
                }
            }
            return;
        }
        let single = |m: &Map<String, Value>| m.len() == 1 && m.keys().all(|k| k.starts_with(char::is_uppercase));
        let variants = single(x) && single(y) && !x.keys().eq(y.keys());
        let numbers = x.values().chain(y.values()).all(Value::is_number) && !x.is_empty() && !y.is_empty();
        if !variants && !numbers {
            let top = path.is_empty();
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).filter(|k| !top || !HIDDEN.contains(&k.as_str())).collect();
            for key in keys {
                path.push(key.clone());
                walk(x.get(key).unwrap_or(&Value::Null), y.get(key).unwrap_or(&Value::Null), path, out);
                path.pop();
            }
            return;
        }
    }
    let (old, new) = (words::show(&last, a), words::show(&last, b));
    add(&words::property(&path.join("/")), old, new);
}

fn rest(old: &Document, new: &Document, out: &mut Vec<Change>) {
    fn list<K: Ord, V: PartialEq + Serialize>(out: &mut Vec<Change>, old: BTreeMap<K, &V>, new: BTreeMap<K, &V>, title: impl Fn(&K, &V) -> String) {
        let mut add = |what, title, properties| out.push(Change { what, layer: None, page: None, title, inside: 0, properties });
        for (k, v) in &new {
            match old.get(k) {
                None => add(What::Added, title(k, v), Vec::new()),
                Some(was) if was != v => {
                    let mut found = Vec::new();
                    walk(&serde_json::to_value(was).unwrap_or_default(), &serde_json::to_value(v).unwrap_or_default(), &mut Vec::new(), &mut found);
                    add(What::Changed, title(k, v), found);
                }
                _ => {}
            }
        }
        for (k, v) in old.iter().filter(|(k, _)| !new.contains_key(k)) {
            add(What::Removed, title(k, v), Vec::new());
        }
    }
    fn all<K: Ord + Clone, V>(m: &BTreeMap<K, V>) -> BTreeMap<K, &V> {
        m.iter().map(|(k, v)| (k.clone(), v)).collect()
    }
    let style = |key: &String| new.style_meta.get(key).or(old.style_meta.get(key)).map_or_else(|| key.clone(), |m| m.name.clone());
    list(out, all(&old.styles), all(&new.styles), |k, _| format!("Style \"{}\"", style(k)));
    let renamed = |d: &Document| -> BTreeMap<String, vds_doc::StyleMeta> {
        d.style_meta.iter().filter(|(k, _)| old.styles.contains_key(*k) && new.styles.contains_key(*k)).map(|(k, m)| (k.clone(), m.clone())).collect()
    };
    list(out, all(&renamed(old)), all(&renamed(new)), |k, _| format!("Description of style \"{}\"", style(k)));
    list(out, all(&old.variable_collections), all(&new.variable_collections), |_, c| format!("Collection \"{}\"", c.name));
    list(out, all(&old.variables), all(&new.variables), |_, v| format!("Variable \"{}\"", v.name));
    let page = |id: &NodeId| new.get(*id).or(old.get(*id)).map_or_else(|| "a page".into(), |p| words::lower(&title(p)));
    list(out, all(&old.timelines), all(&new.timelines), |k, _| format!("Timeline of {}", page(k)));
    list(out, all(&old.guides), all(&new.guides), |k, _| format!("Guides of {}", page(k)));
    let flows = |d: &'_ Document| d.flows.iter().map(|f| (f.start, f.clone())).collect::<BTreeMap<_, _>>();
    list(out, all(&flows(old)), all(&flows(new)), |_, f| format!("Flow \"{}\"", f.name));
    let comments = |d: &'_ Document| d.comments.iter().map(|c| (c.id.clone(), c.clone())).collect::<BTreeMap<_, _>>();
    list(out, all(&comments(old)), all(&comments(new)), |_, c| {
        format!("Comment \"{}\"", c.messages.first().map(|m| m.text.chars().take(40).collect::<String>()).unwrap_or_default())
    });
    let settings = |d: &Document| {
        let (site, device, library) = (json!(d.site), json!(d.prototype_device), json!(d.library));
        json!({"name": d.name, "kind": d.kind, "website": site, "prototype_device": device, "libraries": library, "board_session": d.board_session, "page_order": orders(d, old, new)})
    };
    let mut found = Vec::new();
    walk(&settings(old), &settings(new), &mut Vec::new(), &mut found);
    if !found.is_empty() {
        out.push(Change { what: What::Changed, layer: None, page: None, title: "The file".into(), inside: 0, properties: found });
    }
}

/// The names of the pages that both have.
fn orders(d: &Document, old: &Document, new: &Document) -> Vec<String> {
    let both = d.pages.iter().filter(|p| old.pages.contains(p) && new.pages.contains(p));
    both.filter_map(|p| new.get(*p)).map(|p| p.name.clone()).collect()
}

/// All of a design as text, one line for each layer, for programs that compare lines.
pub fn outline(doc: &Document) -> String {
    let mut out = format!("Design \"{}\"\n", doc.name);
    let mut line = |indent: usize, title: String, value: Value| {
        let mut found = Vec::new();
        if let Value::Object(fields) = &value {
            for (k, v) in fields.iter().filter(|(k, v)| !HIDDEN.contains(&k.as_str()) && k.as_str() != "name" && !is_nothing(v)) {
                flat(v, &mut vec![k.clone()], &mut found);
            }
        }
        let pad = "  ".repeat(indent);
        out.push_str(&format!("{pad}{title}\n"));
        for p in found {
            out.push_str(&format!("{pad}    {}: {}\n", p.name, p.new));
        }
    };
    for page in &doc.pages {
        doc.walk(*page, |n, depth| {
            let v = serde_json::to_value(Node { children: Vec::new(), parent: None, ..n.clone() }).unwrap_or_default();
            line(depth, format!("{} ({})", title(n), n.id.0), v);
        });
    }
    for (k, s) in &doc.styles {
        line(0, format!("Style \"{}\"", doc.style_meta.get(k).map_or(k.as_str(), |m| &m.name)), serde_json::to_value(s).unwrap_or_default());
    }
    for v in doc.variables.values() {
        line(0, format!("Variable \"{}\"", v.name), serde_json::to_value(v).unwrap_or_default());
    }
    for f in &doc.flows {
        line(0, format!("Flow \"{}\"", f.name), serde_json::to_value(f).unwrap_or_default());
    }
    for c in &doc.comments {
        for m in &c.messages {
            line(0, format!("Comment ({}) by {}: \"{}\"", c.id, m.author, m.text.replace(char::is_control, " ")), Value::Null);
        }
    }
    out
}

fn is_nothing(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => true,
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

fn flat(v: &Value, path: &mut Vec<String>, out: &mut Vec<Property>) {
    let last = path.last().cloned().unwrap_or_default();
    match v {
        Value::Object(fields) if !fields.values().all(Value::is_number) => {
            for (k, v) in fields.iter().filter(|(k, v)| !is_nothing(v) && k.as_str() != "network") {
                path.push(k.clone());
                flat(v, path, out);
                path.pop();
            }
        }
        v => out.push(Property { name: words::property(&path.join("/")), old: String::new(), new: words::show(&last, v) }),
    }
}
