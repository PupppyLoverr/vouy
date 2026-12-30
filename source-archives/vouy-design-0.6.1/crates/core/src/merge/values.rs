//! Merges two changed values property by property, on their JSON form.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use super::order::order;
use super::words;
use super::{Conflict, Owner, Side};

/// Parts where a field that is missing stands for its default, so each field counts for itself.
const OPEN: [&str; 14] =
    ["", "component", "prototype", "variables", "motion", "dev", "style_refs", "bindings", "modes", "values", "site", "names", "external", "library"];
/// Lists without an order that matters, where each side adds and removes entries.
const SETS: [&str; 8] = ["fixed_children", "sticky_children", "variables", "overrides", "export_settings", "scopes", "guides", "enabled"];
/// Parts of a text that name places in each other.
const TOGETHER: [&str; 3] = ["content", "runs", "lists"];

pub(super) struct Values<'a> {
    /// Keys of the conflicts where theirs is taken.
    pub picks: &'a BTreeSet<String>,
    pub conflicts: Vec<Conflict>,
    pub owner: Owner,
    /// Properties that the layout works out, where a difference is no conflict.
    pub quiet: Vec<&'static str>,
    /// There is no earlier version, so whatever differs is a conflict.
    pub blind: bool,
    /// One of `quiet` differed.
    pub hushed: bool,
}

impl<'a> Values<'a> {
    pub fn new(picks: &'a BTreeSet<String>) -> Self {
        Self { picks, conflicts: Vec::new(), owner: Owner::default(), quiet: Vec::new(), blind: false, hushed: false }
    }

    /// Notes a conflict, and says which side counts.
    pub fn clash(&mut self, path: &str, ours: String, theirs: String) -> Side {
        let key = format!("{}/{path}", self.owner.key);
        let side = if self.picks.contains(&key) { Side::Theirs } else { Side::Ours };
        self.conflicts.push(Conflict { key, layer: self.owner.layer, title: self.owner.title.clone(), property: words::property(path), ours, theirs, side });
        side
    }

    fn pick(&mut self, path: &[String], ours: Option<&Value>, theirs: Option<&Value>) -> Option<Value> {
        let last = path.last().map_or("", String::as_str);
        let show = |v: Option<&Value>| v.map_or_else(|| "nothing".to_string(), |v| words::show(last, v));
        match self.clash(&path.join("/"), show(ours), show(theirs)) {
            Side::Ours => ours.cloned(),
            Side::Theirs => theirs.cloned(),
        }
    }

    /// The merged value of one part. A part that would not be sound stays as it is in ours.
    pub fn part<T: PartialEq + Clone + Serialize + DeserializeOwned>(&mut self, base: Option<&T>, ours: &T, theirs: &T, path: &str) -> T {
        let base = base.filter(|_| !self.blind);
        if ours == theirs || base == Some(theirs) {
            return ours.clone();
        }
        if base == Some(ours) {
            return theirs.clone();
        }
        let json = |v: &T| serde_json::to_value(v).ok();
        let base = base.and_then(json);
        if let (Some(o), Some(t)) = (json(ours), json(theirs)) {
            let before = self.conflicts.len();
            let mut at: Vec<String> = Vec::new();
            if !path.is_empty() {
                at.push(path.into());
            }
            let merged = self.value(base.as_ref(), Some(&o), Some(&t), &mut at);
            if let Some(merged) = merged.and_then(|m| serde_json::from_value(m).ok()) {
                return merged;
            }
            self.conflicts.truncate(before);
        }
        let whole = if path.is_empty() { "everything" } else { path };
        match self.clash(whole, "as it is here".into(), "as it is there".into()) {
            Side::Ours => ours.clone(),
            Side::Theirs => theirs.clone(),
        }
    }

    fn value(&mut self, base: Option<&Value>, ours: Option<&Value>, theirs: Option<&Value>, path: &mut Vec<String>) -> Option<Value> {
        if ours == theirs || theirs == base {
            return ours.cloned();
        }
        if ours == base {
            return theirs.cloned();
        }
        let last = path.last().cloned().unwrap_or_default();
        if path.len() == 1 && self.quiet.contains(&last.as_str()) {
            self.hushed = true;
            return ours.cloned();
        }
        let (Some(o), Some(t)) = (ours, theirs) else { return self.pick(path, ours, theirs) };
        match (o, t) {
            (Value::Object(o), Value::Object(t)) => {
                let b = base.and_then(Value::as_object);
                let same = |b: &Map<String, Value>| o.len() == b.len() && t.len() == b.len() && b.keys().all(|k| o.contains_key(k) && t.contains_key(k));
                // Numbers that stand together, such as a color or a place, are one value.
                let numbers = o.values().all(Value::is_number) && t.values().all(Value::is_number) && !OPEN.contains(&last.as_str());
                let shape = o.contains_key("paths") && o.contains_key("network");
                if OPEN.contains(&last.as_str()) || b.map_or(self.blind && o.keys().eq(t.keys()), same) && !numbers && !shape {
                    return Some(Value::Object(self.fields(b, o, t, path)));
                }
            }
            (Value::Array(o), Value::Array(t)) => {
                let none = Vec::new();
                let b = base.and_then(Value::as_array).unwrap_or(&none);
                if let Some(list) = self.list(b, o, t, path) {
                    return Some(Value::Array(list));
                }
            }
            _ => {}
        }
        self.pick(path, ours, theirs)
    }

    fn fields(&mut self, b: Option<&Map<String, Value>>, o: &Map<String, Value>, t: &Map<String, Value>, path: &mut Vec<String>) -> Map<String, Value> {
        let mut out = Map::new();
        let keys: BTreeSet<&String> = o.keys().chain(t.keys()).collect();
        let text = TOGETHER.iter().all(|k| o.contains_key(*k) && t.contains_key(*k));
        for key in keys {
            if text && TOGETHER.contains(&key.as_str()) {
                continue;
            }
            // The variant of an enum says nothing to a reader.
            let named = o.len() > 1 || path.is_empty() || OPEN.contains(&path.last().map_or("", String::as_str));
            if named {
                path.push(key.clone());
            }
            if let Some(v) = self.value(b.and_then(|b| b.get(key)), o.get(key), t.get(key), path) {
                out.insert(key.clone(), v);
            }
            if named {
                path.pop();
            }
        }
        if text {
            let all = |m: &Map<String, Value>| TOGETHER.map(|k| m.get(k).cloned().unwrap_or_default());
            let (b, o, t) = (b.map(all), all(o), all(t));
            let chosen = if o == t || b.as_ref() == Some(&t) {
                o
            } else if b.as_ref() == Some(&o) {
                t
            } else {
                path.push("content".into());
                let side = match self.pick(path, Some(&o[0]), Some(&t[0])) {
                    _ if self.conflicts.last().is_some_and(|c| c.side == Side::Theirs) => t,
                    _ => o,
                };
                path.pop();
                side
            };
            out.extend(TOGETHER.iter().map(|k| k.to_string()).zip(chosen));
        }
        out
    }

    fn list(&mut self, b: &[Value], o: &[Value], t: &[Value], path: &mut Vec<String>) -> Option<Vec<Value>> {
        let last = path.last().cloned().unwrap_or_default();
        if SETS.contains(&last.as_str()) {
            let key = |v: &Value| v.to_string();
            let (kb, ko, kt) = (keys(b, key)?, keys(o, key)?, keys(t, key)?);
            let left: BTreeMap<String, &Value> = ko
                .iter()
                .zip(o)
                .chain(kt.iter().zip(t))
                .filter(|(k, _)| if kb.contains(k) { ko.contains(k) && kt.contains(k) } else { true })
                .map(|(k, v)| (k.clone(), v))
                .collect();
            let set: BTreeSet<String> = left.keys().cloned().collect();
            let (list, _) = order(&kb, &ko, &kt, &set, Side::Ours);
            return Some(list.iter().filter_map(|k| left.get(k).map(|v| (*v).clone())).collect());
        }
        let key = |v: &Value| v.get("id").or_else(|| v.get("property")).map(Value::to_string).unwrap_or_default();
        let (kb, ko, kt) = (keys(b, key)?, keys(o, key)?, keys(t, key)?);
        let find = |keys: &[String], all: &'_ [Value], k: &String| keys.iter().position(|x| x == k).map(|i| all[i].clone());
        let mut left: BTreeMap<String, Value> = BTreeMap::new();
        let every: BTreeSet<&String> = ko.iter().chain(&kt).collect();
        for k in every {
            path.push(k.trim_matches('"').to_string());
            let v = self.value(find(&kb, b, k).as_ref(), find(&ko, o, k).as_ref(), find(&kt, t, k).as_ref(), path);
            path.pop();
            left.extend(v.map(|v| (k.clone(), v)));
        }
        let set: BTreeSet<String> = left.keys().cloned().collect();
        let (list, _) = order(&kb, &ko, &kt, &set, Side::Ours);
        Some(list.iter().filter_map(|k| left.remove(k)).collect())
    }

    /// A map where each side adds, changes and removes entries.
    pub fn map<K: Ord + Clone, V: PartialEq + Clone + Serialize + DeserializeOwned>(
        &mut self,
        [b, o, t]: [&BTreeMap<K, V>; 3],
        owner: impl Fn(&K, &V) -> Owner,
    ) -> BTreeMap<K, V> {
        let mut out = BTreeMap::new();
        for key in o.keys().chain(t.keys().filter(|k| !o.contains_key(k))) {
            let (base, ours, theirs) = (b.get(key), o.get(key), t.get(key));
            if let Some(v) = ours.or(theirs) {
                self.owner = owner(key, v);
            }
            if let Some(v) = self.entry(base, ours, theirs) {
                out.insert(key.clone(), v);
            }
        }
        out
    }

    pub fn entry<V: PartialEq + Clone + Serialize + DeserializeOwned>(&mut self, base: Option<&V>, ours: Option<&V>, theirs: Option<&V>) -> Option<V> {
        let base = base.filter(|_| !self.blind);
        match (ours, theirs) {
            (Some(o), Some(t)) => Some(self.part(base, o, t, "")),
            (one, other) if one == base => other.cloned(),
            (one, other) if other == base => one.cloned(),
            (Some(o), None) => (self.clash("removed", "changed".into(), "removed".into()) == Side::Ours).then(|| o.clone()),
            (None, t) => (self.clash("removed", "removed".into(), "changed".into()) == Side::Theirs).then(|| t.cloned()).flatten(),
        }
    }

    /// A list whose entries have a key. Without one key for each entry it is one value.
    pub fn keyed<K: Ord + Clone, V: PartialEq + Clone + Serialize + DeserializeOwned>(
        &mut self,
        (b, o, t): (&Vec<V>, &Vec<V>, &Vec<V>),
        key: impl Fn(&V) -> K,
        owner: impl Fn(&V) -> Owner,
    ) -> Vec<V> {
        if o == t || t == b && !self.blind {
            return o.clone();
        }
        if o == b && !self.blind {
            return t.clone();
        }
        let keys = |l: &[V]| l.iter().map(&key).collect::<Vec<K>>();
        // The first of two with the same key counts.
        let map = |l: &[V]| l.iter().rev().map(|v| (key(v), v.clone())).collect::<BTreeMap<K, V>>();
        let mut left = self.map([&map(b), &map(o), &map(t)], |_, v| owner(v));
        let set: BTreeSet<K> = left.keys().cloned().collect();
        let (list, _) = order(&keys(b), &keys(o), &keys(t), &set, Side::Ours);
        list.iter().filter_map(|k| left.remove(k)).collect()
    }
}

/// The key of each entry, or nothing when one has none or two have the same.
fn keys(list: &[Value], key: impl Fn(&Value) -> String) -> Option<Vec<String>> {
    let out: Vec<String> = list.iter().map(key).collect();
    let different: BTreeSet<&String> = out.iter().filter(|k| !k.is_empty()).collect();
    (different.len() == out.len()).then_some(out)
}
