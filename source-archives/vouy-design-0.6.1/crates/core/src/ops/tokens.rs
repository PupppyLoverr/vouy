//! Takes design tokens into the document. Variables and styles are matched by name, so they keep
//! their ids and every layer that follows them.

use std::collections::{BTreeMap, HashMap, HashSet};

use vds_doc::{
    Command, Document, Effect, Style, StyleMeta, StyleProperty, TextStyle, Variable, VariableKind, VariableStore, VariableValue, apply_style_values,
    default_value, style_property,
};
use vds_export::css_color;

use super::styles::{follows, slot, users};
use super::variables::{MAX_CHAIN, MAX_NUMBER, MAX_TEXT, SCOPES, clean_name, install, path_name};
use super::*;
use crate::editor::{EditError, EditResult, Editor, refit_text};
use crate::tokens::{Given, Set, StyleToken, Token, Tokens, brief, css_names, style_value};

const MAX_NOTES: usize = 40;
/// Colors in files often have eight bits for each part, and numbers three places.
const COLOR_STEP: f32 = 0.51 / 255.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TokenChange {
    Added,
    Changed,
    /// In the document and not in the file. It stays.
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenRow {
    pub change: TokenChange,
    /// `collection`, `mode`, `variable` or `style`.
    pub what: &'static str,
    pub name: String,
    pub detail: String,
}

/// What an import changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenPlan {
    /// Added first, then changed, then missing.
    pub rows: Vec<TokenRow>,
    /// How many variables and styles are the same already.
    pub same: usize,
    pub notes: Vec<String>,
}

impl TokenPlan {
    pub fn count(&self, change: TokenChange) -> usize {
        self.rows.iter().filter(|r| r.change == change).count()
    }

    /// Whether an import would do anything.
    pub fn changes(&self) -> bool {
        self.rows.iter().any(|r| r.change != TokenChange::Missing)
    }
}

/// Where tokens go when the file does not say it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenTarget {
    pub collection: Option<String>,
    pub mode: Option<String>,
}

impl Editor {
    /// What [`Editor::import_tokens`] would do. Changes nothing.
    pub fn compare_tokens(&self, tokens: &Tokens, target: &TokenTarget) -> EditResult<TokenPlan> {
        merge(&self.doc, tokens, target).map(|m| m.plan)
    }

    /// Adds and changes variables and styles as one undo step. Nothing is removed.
    pub fn import_tokens(&mut self, tokens: &Tokens, target: &TokenTarget) -> EditResult<TokenPlan> {
        let (plan, _) = self.transact(|doc, tx| {
            let made = merge(doc, tokens, target)?;
            if made.styles_changed {
                tx.cmd(doc, Command::SetStyles { styles: made.styles, style_meta: made.meta })?;
            }
            for (key, old) in made.restyled {
                let property = style_property(doc, &key);
                let Some(style) = doc.styles.get(&key).cloned() else { continue };
                let targets: Vec<NodeId> = users(doc, &key).into_iter().filter(|id| follows(doc, *id, &key, property, &old)).collect();
                for id in targets {
                    if let Some(n) = tx.ed.node(doc, id) {
                        apply_style_values(n, &style, property, &key);
                    }
                    if property == StyleProperty::Text {
                        refit_text(doc, &mut tx.ed, id);
                        layout::relayout_around(doc, &mut tx.ed, id);
                    }
                }
            }
            if !made.store.matches_doc(doc) {
                install(doc, tx, made.store)?;
            }
            Ok(made.plan)
        })?;
        Ok(plan)
    }
}

struct Merged {
    store: VariableStore,
    styles: BTreeMap<String, Style>,
    meta: BTreeMap<String, StyleMeta>,
    styles_changed: bool,
    /// Styles with a new look, and how they were.
    restyled: Vec<(String, Style)>,
    plan: TokenPlan,
}

fn capital(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

fn same(a: &VariableValue, b: &VariableValue) -> bool {
    match (a, b) {
        (VariableValue::Color(a), VariableValue::Color(b)) => {
            [(a.r, b.r), (a.g, b.g), (a.b, b.b)].iter().all(|(a, b)| (a - b).abs() < COLOR_STEP) && (a.a - b.a).abs() <= 0.00501
        }
        (VariableValue::Number(a), VariableValue::Number(b)) => (a - b).abs() < 0.0005,
        (a, b) => a == b,
    }
}

struct Merge<'a> {
    doc: &'a Document,
    tokens: &'a Tokens,
    store: VariableStore,
    /// Variables by their name in CSS, when the tokens come from there.
    css: HashMap<String, String>,
    by_name: HashMap<(String, String), String>,
    /// Those of the document by name alone. `None` for a name that several have.
    bare: HashMap<String, Option<String>>,
    /// In CSS, the modes that the file has for a collection. What such a mode leaves out has the usual value there.
    spoken: HashMap<String, Vec<String>>,
    next: u64,
    rows: Vec<TokenRow>,
    notes: Vec<String>,
}

impl Merge<'_> {
    fn note(&mut self, text: String) {
        if self.notes.len() < MAX_NOTES {
            self.notes.push(text);
        }
    }

    fn row(&mut self, change: TokenChange, what: &'static str, name: impl Into<String>, detail: impl Into<String>) {
        self.rows.push(TokenRow { change, what, name: name.into(), detail: detail.into() });
    }

    fn collection_named(&self, name: &str) -> Option<String> {
        let all = &self.store.collections;
        let attribute = || {
            let found = mode_attributes(self.doc).into_iter().find(|(_, a, _)| self.tokens.css && a == name);
            found.map(|(id, ..)| id).filter(|id| all.contains_key(id))
        };
        let exact = all.values().find(|c| c.name == name).map(|c| c.id.clone());
        exact.or_else(attribute).or_else(|| all.values().find(|c| c.name.to_lowercase() == name.to_lowercase()).map(|c| c.id.clone()))
    }

    /// The collection of a set, made when it is needed.
    fn collection_for(&mut self, set: &Set, target: &TokenTarget) -> EditResult<String> {
        let named = set.name.as_ref().or(target.collection.as_ref());
        let name = match named {
            Some(name) => clean_name(name, "Tokens")?,
            None => match self.store.collections.values().next() {
                Some(only) if self.store.collections.len() == 1 => return Ok(only.id.clone()),
                _ => "Tokens".into(),
            },
        };
        if let Some(id) = self.collection_named(&name) {
            return Ok(id);
        }
        let name = if self.tokens.css && set.name.is_some() { capital(&name) } else { name };
        let id = self.store.add_collection(&name);
        let modes: Vec<Option<&str>> = set.modes.iter().map(|m| m.as_deref().or(target.mode.as_deref())).collect();
        for (i, mode) in modes.iter().enumerate() {
            let usual = if modes.len() > 1 { "Default" } else { "Mode 1" };
            let mode = clean_name(mode.unwrap_or(usual), usual)?;
            let mode = if self.tokens.css { capital(&mode) } else { mode };
            if i == 0 {
                let first = self.store.collections[&id].default_mode.clone();
                self.store.rename_mode(&id, &first, &mode);
            } else {
                self.store.add_mode(&id, &mode);
            }
        }
        let default = self.store.collections[&id].modes.get(set.default).map(|m| m.id.clone());
        if let Some(default) = default {
            self.store.set_default_mode(&id, &default);
        }
        self.row(TokenChange::Added, "collection", name, if modes.len() > 1 { format!("{} modes", modes.len()) } else { String::new() });
        Ok(id)
    }

    /// The mode of a collection with a name from the file, made when it is not there.
    fn mode_for(&mut self, collection: &str, wanted: Option<&str>) -> EditResult<String> {
        let c = self.store.collections.get(collection).ok_or_else(|| EditError::invalid("This collection no longer exists."))?;
        let Some(wanted) = wanted else { return Ok(c.default_mode.clone()) };
        let name = clean_name(wanted, "Mode")?;
        if let Some(id) = self.known_mode(collection, &name) {
            return Ok(id);
        }
        let label = format!("{}: {name}", c.name);
        let shown = if self.tokens.css { capital(&name) } else { name };
        self.row(TokenChange::Added, "mode", label, "");
        self.store.add_mode(collection, &shown).ok_or_else(|| EditError::invalid("This collection no longer exists."))
    }

    fn known_mode(&self, collection: &str, name: &str) -> Option<String> {
        let c = self.store.collections.get(collection)?;
        let find = |f: &dyn Fn(&str) -> bool| c.modes.iter().find(|m| f(&m.name)).map(|m| m.id.clone());
        let by_attribute = || {
            let all = mode_attributes(self.doc).into_iter().find(|(id, ..)| id == collection)?.2;
            all.into_iter().find(|(_, value)| value == name).map(|(id, _)| id)
        };
        let found = find(&|n| n == name).or_else(|| find(&|n| n.to_lowercase() == name.to_lowercase()));
        found.or_else(|| if self.tokens.css { by_attribute().or_else(|| find(&|n| slug(n, "mode") == name)) } else { None })
    }

    /// A variable that a reference names which is not in the file.
    fn outside(&self, name: &str) -> Option<String> {
        if self.tokens.css {
            return self.css.get(name).cloned();
        }
        let whole = self.store.collections.values().find_map(|c| {
            let rest = name.strip_prefix(c.name.as_str())?.strip_prefix('/')?;
            self.by_name.get(&(c.id.clone(), rest.to_string())).cloned()
        });
        whole.or_else(|| self.bare.get(name).cloned().flatten())
    }

    fn add(&mut self, collection: &str, name: &str, kind: VariableKind) -> String {
        let id = loop {
            self.next += 1;
            let id = match self.store.peer {
                Some(peer) => format!("VariableID:d{peer}-{}", self.next),
                None => format!("VariableID:d{}", self.next),
            };
            if !self.store.variables.contains_key(&id) {
                break id;
            }
        };
        if let Some(c) = self.store.collections.get_mut(collection) {
            c.variables.push(id.clone());
        }
        let v = Variable {
            id: id.clone(),
            name: name.into(),
            collection: collection.into(),
            kind,
            values: BTreeMap::new(),
            description: String::new(),
            scopes: Vec::new(),
            hidden_from_publishing: false,
            key: None,
        };
        self.store.variables.insert(id.clone(), v);
        self.by_name.insert((collection.into(), name.into()), id.clone());
        id
    }

    fn show(&self, v: &VariableValue) -> String {
        match v {
            VariableValue::Color(c) => css_color(c, 1.),
            VariableValue::Number(x) => crate::markup::values::show_number(*x),
            VariableValue::String(s) => format!("\"{}\"", brief(s)),
            VariableValue::Boolean(b) => if *b { "on" } else { "off" }.into(),
            VariableValue::Alias(id) => format!("follows {}", self.store.variables.get(id).map_or("", |v| v.name.as_str())),
        }
    }
}

fn sound(v: &VariableValue) -> bool {
    match v {
        VariableValue::Color(c) => [c.r, c.g, c.b, c.a].iter().all(|x| x.is_finite()),
        VariableValue::Number(x) => x.is_finite() && x.abs() <= MAX_NUMBER,
        VariableValue::String(s) => s.chars().count() <= MAX_TEXT,
        _ => true,
    }
}

fn merge(doc: &Document, tokens: &Tokens, target: &TokenTarget) -> EditResult<Merged> {
    if target.collection.is_some() && tokens.sets.iter().all(|s| s.name.is_some()) {
        return Err(EditError::invalid("The file names its collections itself. Leave the collection out."));
    }
    if target.mode.is_some() && !tokens.sets.iter().any(|s| s.modes == [None]) {
        return Err(EditError::invalid("The file names its modes itself. Leave the mode out."));
    }
    let store = VariableStore::from_doc(doc);
    let by_name = store.variables.values().map(|v| ((v.collection.clone(), v.name.clone()), v.id.clone())).collect();
    let css = if tokens.css { css_names(doc) } else { HashMap::new() };
    let next = store.variables.len() as u64;
    let mut bare: HashMap<String, Option<String>> = HashMap::new();
    for v in store.variables.values() {
        bare.entry(v.name.clone()).and_modify(|id| *id = None).or_insert_with(|| Some(v.id.clone()));
    }
    let mut m = Merge { doc, tokens, store, css, by_name, bare, spoken: HashMap::new(), next, rows: Vec::new(), notes: tokens.notes.clone() };

    let alive = living(&m);
    // First every token gets its variable, so that references have something to point at.
    let mut place: Vec<Vec<Option<String>>> = Vec::new();
    let mut fresh: HashSet<String> = HashSet::new();
    let mut hit: HashSet<String> = HashSet::new();
    let mut touched: HashSet<String> = HashSet::new();
    for (s, set) in tokens.sets.iter().enumerate() {
        let mut own = Vec::new();
        for (t, token) in set.tokens.iter().enumerate() {
            let found = if alive[s][t] { find_or_add(&mut m, set, token, target, &mut fresh)? } else { None };
            let found = found.filter(|id| {
                let first = hit.insert(id.clone());
                if !first {
                    let text = format!("{} is in the file twice. The first one counts.", brief(&token.name));
                    m.note(text);
                }
                first
            });
            touched.extend(found.as_ref().map(|id| m.store.variables[id].collection.clone()));
            own.push(found);
        }
        place.push(own);
    }
    if tokens.css && target.mode.is_none() {
        for set in &tokens.sets {
            let home = set.name.as_deref().and_then(|name| m.collection_named(name));
            m.spoken.extend(home.map(|home| (home, set.modes.iter().flatten().cloned().collect())));
        }
    }
    let mut same_count = 0;
    for (s, set) in tokens.sets.iter().enumerate() {
        for (t, token) in set.tokens.iter().enumerate() {
            if let Some(id) = place[s][t].clone() {
                same_count += usize::from(!take(&mut m, set, token, target, &id, fresh.contains(&id), &place)?);
            }
        }
    }
    check_chains(&m.store)?;
    let missing: Vec<(String, String)> = m
        .store
        .variables
        .values()
        .filter(|v| touched.contains(&v.collection) && !hit.contains(&v.id) && !(tokens.css && v.kind == VariableKind::Boolean))
        .map(|v| (m.store.collections[&v.collection].name.clone(), v.name.clone()))
        .collect();
    for (collection, name) in missing {
        m.row(TokenChange::Missing, "variable", name, format!("stays in {collection}"));
    }
    let (mut styles, mut meta, mut restyled) = (doc.styles.clone(), doc.style_meta.clone(), Vec::new());
    let mut styles_changed = false;
    let mut known: HashSet<String> = HashSet::new();
    let mut keys: HashMap<(&'static str, String), String> = HashMap::new();
    for key in doc.styles.keys() {
        keys.entry((slot(style_property(doc, key)), doc.style_name(key).to_string())).or_insert_with(|| key.clone());
    }
    let mut probe = StyleKeys::new(doc);
    for s in &tokens.styles {
        let name = clean_name(&s.name, "Style")?;
        let at = (slot(s.property), name.clone());
        match keys.get(&at).cloned() {
            Some(key) if !known.insert(key.clone()) => m.note(format!("The style {} is in the file twice. The first one counts.", brief(&name))),
            Some(key) => {
                let old = styles[&key].clone();
                let look = style_value(&old) != style_value(&s.style);
                let words =
                    s.description.as_ref().is_some_and(|d| *d != meta.get(&key).map_or("", |m| m.description.as_str()) && d.chars().count() <= MAX_TEXT);
                if !look && !words {
                    same_count += 1;
                    continue;
                }
                styles_changed = true;
                if look {
                    styles.insert(key.clone(), kept(&old, &s.style));
                    restyled.push((key.clone(), old));
                }
                if let Some(d) = s.description.as_ref().filter(|_| words) {
                    let entry = meta.entry(key).or_insert_with(|| StyleMeta { name: name.clone(), property: s.property, ..Default::default() });
                    entry.description.clone_from(d);
                }
                m.row(TokenChange::Changed, "style", name, if look { about(s) } else { "new note".into() });
            }
            None => {
                let key = probe.fresh(&styles);
                known.insert(key.clone());
                keys.insert(at, key.clone());
                styles.insert(key.clone(), s.style.clone());
                let description = s.description.clone().filter(|d| d.chars().count() <= MAX_TEXT).unwrap_or_default();
                meta.insert(key, StyleMeta { name: name.clone(), property: s.property, description, ..Default::default() });
                styles_changed = true;
                m.row(TokenChange::Added, "style", name, about(s));
            }
        }
    }
    let properties: HashSet<&'static str> = tokens.styles.iter().map(|s| slot(s.property)).collect();
    for key in doc.styles.keys().filter(|k| !known.contains(*k) && properties.contains(slot(style_property(doc, k)))) {
        m.row(TokenChange::Missing, "style", doc.style_name(key), "stays");
    }
    m.rows.sort_by_key(|r| r.change);
    let plan = TokenPlan { rows: m.rows, same: same_count, notes: m.notes };
    Ok(Merged { store: m.store, styles, meta, styles_changed, restyled, plan })
}

/// Free keys for new styles.
struct StyleKeys {
    peer: Option<u32>,
    next: usize,
}

impl StyleKeys {
    fn new(doc: &Document) -> Self {
        Self { peer: doc.id_peer(), next: 0 }
    }

    fn fresh(&mut self, taken: &BTreeMap<String, Style>) -> String {
        loop {
            self.next += 1;
            let key = match self.peer {
                Some(peer) => format!("token-{peer}-{}", self.next),
                None => format!("token-{}", self.next),
            };
            if !taken.contains_key(&key) {
                return key;
            }
        }
    }
}

/// The new look with what a file of tokens cannot say.
fn kept(old: &Style, new: &Style) -> Style {
    match (old, new) {
        (Style::Text(old), Style::Text(new)) => {
            Style::Text(TextStyle { fills: old.fills.clone(), features: old.features.clone(), align_h: old.align_h, align_v: old.align_v, ..new.clone() })
        }
        // The file has only the shadows that show.
        (Style::Effect(old), Style::Effect(new)) => {
            let shadow = |e: &&Effect| matches!(e, Effect::DropShadow { visible: true, .. } | Effect::InnerShadow { visible: true, .. });
            Style::Effect(new.iter().chain(old.iter().filter(|e| !shadow(e))).cloned().collect())
        }
        _ => new.clone(),
    }
}

fn about(s: &StyleToken) -> String {
    match &s.style {
        Style::Text(t) => format!("{} {} {}", brief(&t.font_family), crate::markup::values::show_number(t.font_size), t.font_weight),
        Style::Fill(paints) => paints.first().map_or_else(String::new, |p| match &p.kind {
            vds_doc::PaintKind::Solid(c) => css_color(c, p.opacity),
            _ => "gradient".into(),
        }),
        Style::Effect(all) if all.len() == 1 => "1 shadow".into(),
        Style::Effect(all) => format!("{} shadows", all.len()),
        Style::Grid(_) => String::new(),
    }
}

/// Which tokens have a value in the end. One that only follows what is not there has none.
fn living(m: &Merge) -> Vec<Vec<bool>> {
    let mut alive: Vec<Vec<bool>> = m.tokens.sets.iter().map(|s| vec![true; s.tokens.len()]).collect();
    loop {
        let mut changed = false;
        for (s, set) in m.tokens.sets.iter().enumerate() {
            for (t, token) in set.tokens.iter().enumerate().collect::<Vec<_>>() {
                let good = |g: &Given| match g {
                    Given::Value(v) => sound(v),
                    Given::Token(s, t) => alive[*s][*t],
                    Given::Outside(name) => m.outside(name).is_some_and(|id| m.store.variables[&id].kind == token.kind),
                };
                if alive[s][t] && !token.values.iter().flatten().any(good) {
                    alive[s][t] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            return alive;
        }
    }
}

fn find_or_add(m: &mut Merge, set: &Set, token: &Token, target: &TokenTarget, fresh: &mut HashSet<String>) -> EditResult<Option<String>> {
    let Ok(Some(name)) = path_name(&token.name) else {
        m.note(format!("{} is left out. Its name is empty or too long.", brief(&token.name)));
        return Ok(None);
    };
    let known = if m.tokens.css {
        let plain = format!("--{}", name.replace('/', "-"));
        m.css.get(&plain).cloned()
    } else {
        None
    };
    let id = match known {
        Some(id) => Some(id),
        None => {
            let home = m.collection_for(set, target)?;
            match m.by_name.get(&(home.clone(), name.clone())).cloned() {
                Some(id) => Some(id),
                None => {
                    let id = m.add(&home, &name, token.kind);
                    fresh.insert(id.clone());
                    return Ok(Some(id));
                }
            }
        }
    };
    let id = id.filter(|id| {
        let same = m.store.variables[id].kind == token.kind;
        if !same && !fresh.contains(id) {
            m.note(format!("{} has another type here and in the file. It stays as it is.", brief(&name)));
        }
        same
    });
    Ok(id)
}

/// Gives a variable what the file says. Returns whether that was anything new.
fn take(m: &mut Merge, set: &Set, token: &Token, target: &TokenTarget, id: &str, fresh: bool, place: &[Vec<Option<String>>]) -> EditResult<bool> {
    let home = m.store.variables[id].collection.clone();
    let mut given: Vec<(String, VariableValue)> = Vec::new();
    let mut usual = None;
    for (i, value) in token.values.iter().enumerate() {
        let Some(value) = value else { continue };
        let value = match value {
            Given::Value(v) if sound(v) => Some(v.clone()),
            Given::Value(_) => None,
            Given::Token(s, t) => place[*s][*t].clone().map(VariableValue::Alias),
            Given::Outside(name) => m.outside(name).map(VariableValue::Alias),
        };
        let fits = |v: &VariableValue| match v {
            VariableValue::Alias(to) => to != id && m.store.variables.get(to).is_some_and(|v| v.kind == token.kind),
            _ => true,
        };
        let Some(value) = value.filter(fits) else {
            m.note(format!("{} has a value that cannot be used here.", brief(&token.name)));
            continue;
        };
        let mode = m.mode_for(&home, set.modes[i].as_deref().or(target.mode.as_deref()))?;
        if usual.is_none() || i == set.default {
            usual = Some(value.clone());
        }
        given.push((mode, value));
    }
    if let (false, true, Some(Some(_)), Some(usual)) = (fresh, token.whole, token.values.first(), &usual) {
        for name in m.spoken.get(&home).into_iter().flatten() {
            if let Some(mode) = m.known_mode(&home, name).filter(|mode| given.iter().all(|g| g.0 != *mode)) {
                given.push((mode, usual.clone()));
            }
        }
    }
    let c = &m.store.collections[&home];
    let modes: Vec<(String, String)> = c.modes.iter().map(|m| (m.id.clone(), m.name.clone())).collect();
    let mut told = Vec::new();
    if fresh {
        let usual = usual.unwrap_or_else(|| default_value(token.kind));
        let values = modes.iter().map(|(mode, _)| {
            let own = given.iter().find(|g| g.0 == *mode).map_or(&usual, |g| &g.1);
            (mode.clone(), own.clone())
        });
        let values: BTreeMap<String, VariableValue> = values.collect();
        told.push(m.show(&usual));
        if let Some(v) = m.store.variables.get_mut(id) {
            v.values = values;
        }
    } else {
        for (mode, value) in given {
            let now = m.store.variables[id].values.get(&mode).cloned();
            if now.as_ref().is_some_and(|now| same(now, &value)) {
                continue;
            }
            let label = modes.iter().find(|x| x.0 == mode).map(|x| x.1.as_str()).filter(|_| modes.len() > 1).map_or_else(String::new, |n| format!("{n}: "));
            told.push(format!("{label}{} to {}", now.as_ref().map_or_else(|| "nothing".into(), |v| m.show(v)), m.show(&value)));
            if let Some(v) = m.store.variables.get_mut(id) {
                v.values.insert(mode, value);
            }
        }
    }
    let name = m.store.variables[id].name.clone();
    if let Some(v) = m.store.variables.get_mut(id) {
        if let Some(d) = token.description.as_ref().filter(|d| **d != v.description && d.chars().count() <= MAX_TEXT) {
            v.description.clone_from(d);
            if !fresh {
                told.push("new note".into());
            }
        }
        if let Some(s) = token.scopes.as_ref().filter(|s| **s != v.scopes && s.len() <= SCOPES.len() && s.iter().all(|s| SCOPES.contains(&s.as_str()))) {
            v.scopes.clone_from(s);
            if !fresh {
                told.push("other uses".into());
            }
        }
    }
    let new = !told.is_empty();
    if new {
        m.row(if fresh { TokenChange::Added } else { TokenChange::Changed }, "variable", name, told.join(", "));
    }
    Ok(new)
}

/// Refuses variables that follow each other in a circle or in too long a row, in any mode.
fn check_chains(s: &VariableStore) -> EditResult {
    let next = |id: &str| -> Vec<&str> {
        let values = s.variables.get(id).into_iter().flat_map(|v| v.values.values());
        values.filter_map(|v| if let VariableValue::Alias(to) = v { Some(to.as_str()) } else { None }).collect()
    };
    let mut length: HashMap<&str, usize> = HashMap::new();
    for start in s.variables.keys() {
        // The way down, with what is left to look at for each step.
        let mut way: Vec<(&str, Vec<&str>)> = Vec::new();
        if !length.contains_key(start.as_str()) {
            way.push((start, next(start)));
        }
        while let Some((at, left)) = way.last_mut() {
            let at = *at;
            if let Some(to) = left.pop() {
                if way.iter().any(|w| w.0 == to) {
                    let name = |id: &str| s.variables.get(id).map(|v| brief(&v.name)).unwrap_or_default();
                    return Err(EditError::invalid(format!("These variables would follow each other in a circle: {}, {}.", name(at), name(to))));
                }
                if !length.contains_key(to) {
                    way.push((to, next(to)));
                }
                if way.len() > MAX_CHAIN + 1 {
                    return Err(EditError::invalid(format!("Only {MAX_CHAIN} variables can follow each other in a row.")));
                }
                continue;
            }
            let n = next(at).iter().map(|t| 1 + length.get(t).copied().unwrap_or(0)).max().unwrap_or(0);
            if n > MAX_CHAIN {
                return Err(EditError::invalid(format!("Only {MAX_CHAIN} variables can follow each other in a row.")));
            }
            length.insert(at, n);
            way.pop();
        }
    }
    Ok(())
}
