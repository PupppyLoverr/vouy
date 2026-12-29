//! Numbers that were typed although a variable has them.

use std::collections::{BTreeMap, HashMap, HashSet};

use vds_doc::{Node, NodeId, NodeKind, VariableKind, VariableValue, scope_allows};

use super::{Finding, Fix, Kind, Screen, same};
use crate::markup::values::show_number;
use crate::tokens::suits;

/// What a layer has for each of these properties: the key to bind, what it is called and the number.
fn numbers(n: &Node) -> Vec<(&'static str, &'static str, f32)> {
    let mut out = Vec::new();
    let bound = |key: &str| n.variables.bindings.contains_key(key);
    let [corner, rest @ ..] = n.corner_radii;
    if rest.iter().all(|r| same(*r, corner)) && !["topLeftRadius", "topRightRadius", "bottomLeftRadius", "bottomRightRadius"].into_iter().any(bound) {
        out.push(("cornerRadius", "corner radius", corner));
    }
    if let Some(al) = n.kind.frame_props().and_then(|f| f.auto_layout.as_ref()) {
        let [top, right, bottom, left] = al.padding;
        if !bound("itemSpacing") && n.children.len() > 1 {
            out.push(("itemSpacing", "gap", al.item_spacing));
        }
        let sides = [("paddingTop", top), ("paddingRight", right), ("paddingBottom", bottom), ("paddingLeft", left)];
        if sides.iter().all(|(key, v)| same(*v, top) && !bound(key)) {
            out.push(("padding", "padding", top));
        } else {
            out.extend(sides.into_iter().filter(|(key, _)| !bound(key)).map(|(key, v)| (key, "padding", v)));
        }
    }
    if let NodeKind::Text(t) = &n.kind
        && t.runs.is_empty()
        && !bound("fontSize")
        && !n.style_refs.contains_key("text")
    {
        out.push(("fontSize", "text size", t.style.font_size));
    }
    out
}

/// One property that stands for all that a key binds.
fn one(key: &str) -> &str {
    match key {
        "cornerRadius" => "topLeftRadius",
        "padding" => "paddingTop",
        key => key,
    }
}

impl Screen<'_> {
    /// Only for variables that say by their scopes or their name that they are for the property,
    /// and only when no other one has the same number.
    pub(super) fn tokens(&self, out: &mut Vec<Finding>) {
        let list: Vec<_> = self.doc().variables.values().filter(|v| v.kind == VariableKind::Number).collect();
        if list.is_empty() {
            return;
        }
        const KEYS: [&str; 8] = ["cornerRadius", "itemSpacing", "padding", "paddingTop", "paddingRight", "paddingBottom", "paddingLeft", "fontSize"];
        let named = |key: &str| list.iter().filter(|v| suits(&v.name, one(key))).map(|v| v.id.as_str()).collect::<HashSet<_>>();
        let named: HashMap<&str, HashSet<&str>> = KEYS.into_iter().map(|key| (key, named(key))).collect();
        let mut found: BTreeMap<(&'static str, String), (Vec<NodeId>, &'static str, f32)> = BTreeMap::new();
        for s in self.all.iter().filter(|s| !s.in_instance) {
            let n = self.node(s.id);
            for (key, what, now) in numbers(n) {
                if now <= 0. {
                    continue;
                }
                let meant = |v: &vds_doc::Variable| {
                    let open = v.scopes.is_empty() || v.scopes.iter().any(|s| s == "ALL_SCOPES");
                    if open { named[key].contains(v.id.as_str()) } else { scope_allows(&v.scopes, one(key), &n.kind) }
                };
                // A look at the values first, because the mode of a layer takes a walk to find.
                let could = |v: &vds_doc::Variable| v.values.values().any(|x| !matches!(x, VariableValue::Number(x) if !same(*x, now)));
                let has = |v: &vds_doc::Variable| matches!(self.doc().resolve_variable(s.id, &v.id), Some(VariableValue::Number(x)) if same(x, now));
                let mut fits = list.iter().filter(|v| could(v) && meant(v) && has(v));
                if let (Some(v), None) = (fits.next(), fits.next()) {
                    found.entry((key, v.id.clone())).or_insert_with(|| (Vec::new(), what, now)).0.push(s.id);
                }
            }
        }
        for ((key, variable), (ids, what, now)) in found {
            let name = self.doc().variables[&variable].name.clone();
            let who = if ids.len() == 1 { format!("{} has", self.node(ids[0]).name) } else { format!("{} layers have", ids.len()) };
            let message = format!("{who} a {what} of {}, which is the variable {name}.", show_number(now));
            out.push(Finding { kind: Kind::Token, ids, message, fix: Some(Fix::Bind { key, variable, name }) });
        }
    }
}
