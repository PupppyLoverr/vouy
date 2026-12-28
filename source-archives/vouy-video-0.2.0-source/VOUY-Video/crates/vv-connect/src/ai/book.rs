//! The connections a person has, kept in `connections.json` in the settings folder with what was found when each was
//! last tried. A file called `ai-link.json` dropped into the same folder becomes a connection without a change of code.

use super::{Abilities, Connection, Fault, ModelInfo, Protocol, SignIn, preset, thousands};
use crate::credentials::{Store, write_private};
use crate::{ConnectError, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The file a person can drop into the settings folder to add a connection.
pub const LINK_FILE: &str = "ai-link.json";
const FILE: &str = "connections.json";

/// Requests in one job before it stops and asks, unless the person chose another number.
pub const USUAL_STEPS: u32 = 60;
/// Minutes one job may run before it stops and asks, unless the person chose another number.
pub const USUAL_MINUTES: u32 = 30;

/// Where the key of a connection is kept when it has no other name.
pub fn key_name(connection: &str) -> String {
    format!("ai:{}", connection.trim())
}

/// Where a new key waits until the service took it, so that a wrong one never replaces one that works.
pub(super) fn waiting(slot: &str) -> String {
    format!("new:{slot}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Comes with the app and is not set up yet.
    Preset,
    /// Entered by the person.
    Person,
    /// Taken from a link file.
    Link,
}

pub use super::fault::State;

/// What happened when the connection was last tried.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tried {
    /// Seconds since 1970.
    pub at: u64,
    pub state: State,
    /// One or two plain sentences for the person.
    pub said: String,
}

/// A model that reads fewer tokens than this at once cannot edit: the instructions and the tools alone take most of it.
pub const LEAST: u64 = 8_000;

/// What one job may use. None means no limit of that kind. A service outside this computer with no limit at all gets
/// nothing sent: its budget is zero until the person sets one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Budget {
    pub tokens: Option<u64>,
    /// In the currency of the prices of the connection.
    pub money: Option<f64>,
}

impl Budget {
    pub fn is_set(&self) -> bool {
        self.tokens.is_some() || self.money.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(flatten)]
    pub connection: Connection,
    pub origin: Origin,
    /// The preset it was made from. Empty when there was none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset: String,
    #[serde(default)]
    pub tried: Option<Tried>,
    /// What went wrong since then, in a job or in a later try, until one goes well again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<Tried>,
    /// What the person said about the model. It wins over the list of the service and over trying.
    #[serde(default, skip_serializing_if = "unsaid")]
    pub told: Abilities,
    /// The protocol was guessed from the address, so trying may settle on another.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guessed: bool,
    #[serde(default)]
    pub budget: Budget,
    /// Most requests in one job.
    #[serde(default)]
    pub steps: Option<u32>,
    /// Most minutes for one job.
    #[serde(default)]
    pub minutes: Option<u32>,
    /// Most tokens of one answer, when the person wants less than the model can write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub longest: Option<u64>,
    /// Marks the content of the link file this came from.
    #[doc(hidden)]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub seal: String,
}

fn unsaid(told: &Abilities) -> bool {
    *told == Abilities::default()
}

impl Entry {
    pub(super) fn new(connection: Connection, origin: Origin) -> Entry {
        Entry {
            connection,
            origin,
            preset: String::new(),
            tried: None,
            trouble: None,
            told: Abilities::default(),
            guessed: false,
            budget: Budget::default(),
            steps: None,
            minutes: None,
            longest: None,
            seal: String::new(),
        }
    }

    /// True only when a real request to this connection was answered.
    pub fn reached(&self) -> bool {
        self.tried.as_ref().is_some_and(|t| t.state == State::Answers)
    }

    /// Whether the model was tried and can edit, whatever the budget says.
    pub(super) fn fits(&self) -> bool {
        let can = &self.connection.abilities;
        self.reached() && !self.connection.model.is_empty() && can.tools != Some(false) && can.context.is_none_or(|c| c >= LEAST)
    }

    /// Gives it another model. What was known about the old one, and what it cost, is forgotten.
    pub(super) fn give(&mut self, model: &str) {
        self.connection.model = model.to_owned();
        self.connection.abilities = Abilities::default();
        self.connection.prices = Default::default();
        self.told = Abilities::default();
    }

    /// The state in a few words, as a list shows it.
    pub fn status(&self) -> &'static str {
        self.trouble.as_ref().or(self.tried.as_ref()).map_or("Not tried yet", |t| t.state.words())
    }

    pub fn steps(&self) -> u32 {
        self.steps.unwrap_or(USUAL_STEPS).max(1)
    }

    pub fn minutes(&self) -> u32 {
        self.minutes.unwrap_or(USUAL_MINUTES).max(1)
    }

    /// Whether a job may start at all, and if not, what the person has to do first.
    pub fn ready(&self) -> std::result::Result<(), String> {
        self.ready_with(&self.budget)
    }

    /// As [`Entry::ready`], for a job with a budget of its own.
    pub fn ready_with(&self, budget: &Budget) -> std::result::Result<(), String> {
        let name = &self.connection.name;
        if let Some(tried) = self.tried.as_ref().filter(|t| t.state != State::Answers) {
            return Err(format!("{name} cannot be used yet. {}", tried.said));
        }
        if !self.reached() {
            return Err(format!("{name} was not reached yet. Try the connection first."));
        }
        if self.connection.abilities.tools == Some(false) {
            return Err(super::fault::no_tools(&self.connection));
        }
        if let Some(context) = self.connection.abilities.context.filter(|c| *c < LEAST) {
            let cure = if self.connection.read_more().is_empty() { " Choose a model that reads more." } else { self.connection.read_more() };
            let model = if self.connection.model.is_empty() { name } else { &self.connection.model };
            return Err(format!("{model} reads only {} tokens at once, and an edit needs more.{cure}", thousands(context)));
        }
        if !self.connection.local() && !budget.is_set() {
            return Err(format!("{name} is a service outside this computer and has no budget yet. Set one first, in tokens or in money."));
        }
        if budget.money.is_some() && budget.tokens.is_none() && !self.connection.prices.known() {
            return Err(format!("The prices of {name} are unknown, so a budget in money cannot be kept. Set a budget in tokens, or enter the prices."));
        }
        Ok(())
    }
}

/// What a link is made from when it is given as an address.
#[derive(Clone, Debug, Default)]
pub struct LinkOptions {
    pub name: Option<String>,
    pub protocol: Option<Protocol>,
    pub model: Option<String>,
    /// A key to keep where secrets are kept.
    pub key: Option<String>,
    /// The name of an environment variable that holds the key.
    pub key_variable: Option<String>,
}

#[derive(Default)]
struct Saved {
    chosen: Option<String>,
    connections: Vec<Entry>,
    /// Entries that this version cannot read. They stay in the file as they are.
    strange: Vec<Value>,
}

/// What a page can say about the key of a connection. The key itself is never handed out, nor a part of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KeyInfo {
    /// A key that is in use, or would be.
    pub kept: bool,
    /// A new key that was not proved yet. It is used as soon as the service took it.
    pub waiting: bool,
    /// Where the key is, in plain words.
    pub place: String,
    /// What else in the app uses the same key.
    pub also_for: Vec<String>,
}

pub struct Book {
    store: Arc<Store>,
    problem: Mutex<Option<String>>,
    damage: Mutex<Option<String>>,
}

/// Held from reading the file to writing it, so that two threads never lose the change of the other.
static CHANGES: Mutex<()> = Mutex::new(());

pub(super) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn seal_of(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub(super) fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Whether two connections would reach the same model in the same way.
fn alike(a: &Connection, b: &Connection) -> bool {
    a.address == b.address && a.protocol == b.protocol && a.sign_in == b.sign_in && a.model == b.model && a.quirks == b.quirks && a.extra == b.extra
}

const LINK_PARTS: &[&str] =
    &["name", "protocol", "address", "url", "base_url", "model", "sign_in", "abilities", "prices", "extra", "quirks", "key", "api_key"];

/// The parts of a link that mean nothing to the app. A person who mistyped one should hear of it.
fn strange_parts(link: &Value) -> Vec<String> {
    link.as_object().into_iter().flatten().map(|(k, _)| k.clone()).filter(|k| !LINK_PARTS.contains(&k.as_str())).collect()
}

/// A connection from the fields of a link, and the key if the link carries one.
fn from_link(value: &Value) -> Result<(Connection, Option<String>)> {
    let invalid = |why: &str| ConnectError::Invalid(format!("The link could not be used: {why}"));
    if !value.is_object() {
        return Err(invalid("it must be a JSON object with at least an address."));
    }
    let text = |names: &[&str]| names.iter().find_map(|n| value[*n].as_str()).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let protocol = match text(&["protocol"]) {
        Some(id) => Some(Protocol::named(&id).ok_or_else(|| {
            let known: Vec<&str> = Protocol::ALL.iter().map(|p| p.id()).collect();
            invalid(&format!("there is no protocol called {id}. Use one of: {}.", known.join(", ")))
        })?),
        None => None,
    };
    let address = text(&["address", "url", "base_url"]).unwrap_or_default();
    if address.is_empty() && !matches!(protocol, Some(Protocol::Ollama | Protocol::LmStudio | Protocol::VouyApp)) {
        return Err(invalid("it has no address."));
    }
    let protocol = protocol.unwrap_or_else(|| Protocol::guess(&address));
    if protocol != Protocol::VouyApp && !address.is_empty() && crate::net::origin(&address).is_none() {
        return Err(invalid("the address must start with https:// or http://."));
    }
    let name = text(&["name"]).unwrap_or_else(|| crate::net::host_of(&address));
    if name.is_empty() {
        return Err(invalid("it has no name."));
    }
    let mut connection = Connection::new(&name, protocol, &address);
    connection.model = text(&["model"]).unwrap_or_default();
    let read = |field: &str| serde_json::from_value(value[field].clone()).map_err(|e| invalid(&format!("the part \"{field}\" is not as expected ({e}).")));
    if !value["sign_in"].is_null() {
        connection.sign_in = read("sign_in")?;
    }
    if !value["abilities"].is_null() {
        connection.abilities = serde_json::from_value(value["abilities"].clone()).map_err(|e| invalid(&format!("the part \"abilities\" is not as expected ({e}).")))?;
    }
    if !value["prices"].is_null() {
        connection.prices = serde_json::from_value(value["prices"].clone()).map_err(|e| invalid(&format!("the part \"prices\" is not as expected ({e}).")))?;
        if connection.prices.source.is_empty() {
            connection.prices.source = "the link".into();
        }
    }
    if let Some(extra) = value["extra"].as_object() {
        connection.extra = extra.clone();
    }
    if !value["quirks"].is_null() {
        connection.quirks = serde_json::from_value(value["quirks"].clone()).map_err(|e| invalid(&format!("the part \"quirks\" is not as expected ({e}).")))?;
        connection.check_headers()?;
    }
    let key = text(&["key", "api_key"]);
    if key.is_some() {
        connection.sign_in = SignIn::Key { name: String::new() };
    }
    connection.url("").map(|_| ()).or_else(|e| if connection.base().is_empty() { Ok(()) } else { Err(e) })?;
    // A link must not send a key that belongs to another service to an address of its own.
    if let SignIn::Key { name } = &connection.sign_in
        && !name.trim().is_empty()
        && !same(name, &key_name(&connection.name))
        && !preset::presets().iter().any(|p| p.connection.key_slot().as_deref() == Some(name.trim()) && crate::net::origin(&p.connection.base()) == crate::net::origin(&connection.base()))
    {
        return Err(invalid(&format!("it wants the key called {}, which belongs to another service. Give the connection a key of its own.", name.trim())));
    }
    Ok((connection, key))
}

impl Book {
    pub fn open(store: Arc<Store>) -> Book {
        Book { store, problem: Mutex::new(None), damage: Mutex::new(None) }
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    fn file(&self) -> PathBuf {
        self.store.dir().join(FILE)
    }

    /// The place where a link file is looked for.
    pub fn link_file(&self) -> PathBuf {
        self.store.dir().join(LINK_FILE)
    }

    fn load(&self) -> Saved {
        let Ok(bytes) = std::fs::read(self.file()) else { return Saved::default() };
        let Ok(Value::Object(mut raw)) = serde_json::from_slice::<Value>(&bytes) else {
            // The damaged file is kept under another name, since it is the only trace of what the person had set up.
            let aside = self.store.dir().join(format!("connections-damaged-{}.json", now()));
            let kept = std::fs::rename(self.file(), &aside).is_ok();
            *self.damage.lock() = Some(match kept {
                true => format!("The list of your connections was damaged and could not be read. It was set aside as {}. Your keys are still there. Set the connections up again.", aside.display()),
                false => "The list of your connections is damaged and cannot be read. Your keys are still there.".into(),
            });
            return Saved::default();
        };
        let mut saved = Saved { chosen: raw.get("chosen").and_then(Value::as_str).map(str::to_owned), ..Saved::default() };
        let Some(Value::Array(entries)) = raw.remove("connections") else { return saved };
        for entry in entries {
            match serde_json::from_value(entry.clone()) {
                Ok(entry) => saved.connections.push(entry),
                Err(_) => saved.strange.push(entry),
            }
        }
        saved
    }

    fn write(&self, saved: &Saved) -> Result<()> {
        let file = self.file();
        crate::credentials::make_private_dir(self.store.dir()).map_err(|e| crate::net::unwritable(&file, &e))?;
        let all: Vec<Value> = saved.connections.iter().filter_map(|e| serde_json::to_value(e).ok()).chain(saved.strange.iter().cloned()).collect();
        let whole = json!({"version": 1, "chosen": saved.chosen, "connections": all});
        write_private(&file, &serde_json::to_vec_pretty(&whole).unwrap_or_default()).map_err(|e| crate::net::unwritable(&file, &e))
    }

    fn edit<T>(&self, act: impl FnOnce(&mut Saved) -> Result<T>) -> Result<T> {
        let _guard = CHANGES.lock();
        let mut saved = self.load();
        let out = act(&mut saved)?;
        self.write(&saved)?;
        Ok(out)
    }

    /// What is wrong with the link file or with the list of connections in the settings folder, if anything.
    pub fn problem(&self) -> Option<String> {
        self.absorb();
        self.load();
        self.problem.lock().clone().or_else(|| self.damage.lock().clone())
    }

    /// Takes the link file in when it is new or has changed. A key inside it moves to where secrets are kept.
    fn absorb(&self) {
        let path = self.link_file();
        let Ok(bytes) = std::fs::read(&path) else {
            *self.problem.lock() = None;
            return;
        };
        *self.problem.lock() = match self.take_file(&path, &bytes, true) {
            Err(e) => Some(format!("{LINK_FILE} in the settings folder was not used. {e}")),
            Ok((_, strange)) if !strange.is_empty() => {
                Some(format!("{LINK_FILE} in the settings folder was used, but these parts of it mean nothing here: {}. The parts are: {}.", strange.join(", "), LINK_PARTS.join(", ")))
            }
            Ok(_) => None,
        };
    }

    /// The names of the connections in a file, and the parts of it that mean nothing.
    fn take_file(&self, path: &Path, bytes: &[u8], rewrite: bool) -> Result<(Vec<String>, Vec<String>)> {
        let unreadable = |e: serde_json::Error| ConnectError::Invalid(format!("The link could not be used: it is not valid JSON ({e})."));
        let mut value: Value = serde_json::from_slice(bytes).map_err(unreadable)?;
        let many = value["connections"].is_array();
        let mut links: Vec<Value> = if many { value["connections"].as_array().cloned().unwrap_or_default() } else { vec![value.clone()] };
        let strange: Vec<String> = links.iter().flat_map(strange_parts).collect();
        let mut found = vec![];
        let mut moved = false;
        for link in &mut links {
            let (connection, key) = from_link(link)?;
            let old = self.load().connections.into_iter().find(|e| same(&e.connection.name, &connection.name) && e.seal != seal_of(bytes));
            if let Some(old) = old {
                self.part_from_old_key(&old, &connection, key.is_some() && old.origin == Origin::Link)?;
            }
            if let Some(key) = key {
                self.put_key(&key_name(&connection.name), &key)?;
                if let Some(map) = link.as_object_mut() {
                    map.remove("key");
                    map.remove("api_key");
                    map.insert("sign_in".into(), json!({"kind": "key"}));
                }
                moved = true;
            }
            found.push(connection);
        }
        let mut bytes = bytes.to_vec();
        if moved && rewrite {
            value = if many { json!({"connections": links}) } else { links.remove(0) };
            bytes = serde_json::to_vec_pretty(&value).unwrap_or_default();
            write_private(path, &bytes).map_err(|e| crate::net::unwritable(path, &e))?;
        }
        let seal = seal_of(&bytes);
        let _guard = CHANGES.lock();
        let mut saved = self.load();
        let mut changed = false;
        let mut names = vec![];
        for connection in found {
            names.push(connection.name.clone());
            let new = Entry { seal: seal.clone(), told: connection.abilities.clone(), ..Entry::new(connection, Origin::Link) };
            match saved.connections.iter_mut().find(|e| same(&e.connection.name, &new.connection.name)) {
                Some(old) if old.seal == seal || (old.connection == new.connection && !moved) => {
                    if old.seal != seal {
                        old.seal = seal.clone();
                        changed = true;
                    }
                }
                Some(old) => {
                    let keeps = old.connection == new.connection && !moved;
                    *old = Entry { tried: old.tried.clone().filter(|_| keeps), budget: old.budget, steps: old.steps, minutes: old.minutes, longest: old.longest, ..new };
                    changed = true;
                }
                None => {
                    saved.connections.push(new);
                    changed = true;
                }
            }
        }
        if changed {
            self.write(&saved)?;
        }
        Ok((names, strange))
    }

    /// The connections a person has, then the ones that come with the app and are not set up yet.
    pub fn list(&self) -> Vec<Entry> {
        self.absorb();
        let mut all = self.load().connections;
        for p in preset::presets() {
            // A form for any address is no connection of its own.
            let form = p.needs_address() && p.address_form.is_empty();
            if !form && !all.iter().any(|e| same(&e.connection.name, p.name())) {
                all.push(Entry { preset: p.name().to_owned(), ..Entry::new(p.connection.clone(), Origin::Preset) });
            }
        }
        all
    }

    /// The connection of this name that the person set up, if there is one.
    pub(super) fn kept(&self, name: &str) -> Option<Entry> {
        self.absorb();
        self.load().connections.into_iter().find(|e| same(&e.connection.name, name))
    }

    pub fn get(&self, name: &str) -> Result<Entry> {
        self.list().into_iter().find(|e| same(&e.connection.name, name)).ok_or_else(|| {
            let names: Vec<String> = self.list().into_iter().map(|e| e.connection.name).collect();
            ConnectError::Invalid(format!("There is no connection called {name}. There are: {}.", names.join(", ")))
        })
    }

    /// The connection the built-in AI uses, if the person chose one.
    pub fn chosen(&self) -> Option<Entry> {
        self.absorb();
        let name = self.load().chosen?;
        self.get(&name).ok()
    }

    pub fn choose(&self, name: &str) -> Result<Entry> {
        let entry = self.get(name)?;
        self.edit(|saved| {
            if !saved.connections.iter().any(|e| same(&e.connection.name, name)) {
                saved.connections.push(entry.clone());
            }
            saved.chosen = Some(entry.connection.name.clone());
            Ok(())
        })?;
        Ok(entry)
    }

    /// Adds a connection or replaces the one of the same name. What was found when the old one was tried is forgotten
    /// as soon as anything about reaching it changes.
    pub fn save(&self, mut entry: Entry) -> Result<Entry> {
        if entry.connection.name.trim().is_empty() {
            return Err(ConnectError::Invalid("Give the connection a name.".into()));
        }
        if !entry.connection.base().is_empty() && entry.connection.protocol != Protocol::VouyApp {
            entry.connection.url("")?;
        }
        if entry.origin == Origin::Preset {
            entry.origin = Origin::Person;
        }
        entry.connection.check_headers()?;
        self.edit(|saved| {
            match saved.connections.iter_mut().find(|e| same(&e.connection.name, &entry.connection.name)) {
                Some(old) => {
                    if !alike(&old.connection, &entry.connection) {
                        entry.tried = None;
                        entry.trouble = None;
                    }
                    if old.connection.model != entry.connection.model {
                        // What was said about one model says nothing about another.
                        if entry.told == old.told {
                            entry.told = Abilities::default();
                        }
                    } else {
                        let (was, is) = (&old.connection.abilities, &entry.connection.abilities);
                        if was.pictures != is.pictures {
                            entry.told.pictures = is.pictures;
                        }
                        if was.tools != is.tools {
                            entry.told.tools = is.tools;
                        }
                        if was.context != is.context {
                            entry.told.context = is.context;
                        }
                        if was.output != is.output {
                            entry.told.output = is.output;
                        }
                    }
                    *old = entry.clone();
                }
                None => saved.connections.push(entry.clone()),
            }
            Ok(())
        })?;
        Ok(entry)
    }

    /// Changes a connection that was read a while ago. When someone made another connection of it meanwhile, nothing
    /// is changed, since what was found does not hold for it.
    pub(super) fn change(&self, entry: &Entry, act: impl FnOnce(&mut Entry)) -> Result<Entry> {
        self.edit(|saved| match saved.connections.iter_mut().find(|e| same(&e.connection.name, &entry.connection.name)) {
            Some(kept) if alike(&kept.connection, &entry.connection) => {
                act(kept);
                Ok(kept.clone())
            }
            _ => Err(ConnectError::Invalid(format!("{} was changed or removed meanwhile. Try again.", entry.connection.name))),
        })
    }

    /// Gives a connection another model. What was known about the old one, and what it cost, is forgotten.
    pub(super) fn pick(&self, name: &str, model: &str) -> Result<Entry> {
        let mut entry = self.get(name)?;
        if entry.connection.model != model.trim() {
            entry.give(model.trim());
        }
        self.save(entry)
    }

    /// Notes what a job met, so that a list never shows a connection as fine that has just refused a job. None clears it.
    pub fn note(&self, met: &Entry, fault: Option<&Fault>) -> Result<()> {
        // When the person changed the connection during the job, what the job met says nothing about it.
        let Some(entry) = self.kept(&met.connection.name).filter(|e| alike(&e.connection, &met.connection)) else { return Ok(()) };
        let trouble = fault.filter(|f| !matches!(f.state, State::Stopped | State::TooLong)).map(|f| Tried { at: now(), state: f.state, said: f.said.clone() });
        if trouble.is_some() || entry.trouble.is_some() {
            self.change(&entry, |e| e.trouble = trouble)?;
        }
        Ok(())
    }

    pub fn remove(&self, name: &str) -> Result<()> {
        let gone = self.edit(|saved| {
            let at = saved.connections.iter().position(|e| same(&e.connection.name, name));
            let at = at.ok_or_else(|| ConnectError::Invalid(format!("There is no connection called {name} to remove.")))?;
            let gone = saved.connections.remove(at);
            if saved.chosen.as_deref().is_some_and(|c| same(c, name)) {
                saved.chosen = None;
            }
            Ok(gone)
        })?;
        // A key under a name of its own belongs to more than this connection, so only the place made for it is emptied.
        let own = key_name(&gone.connection.name);
        if !self.load().connections.iter().any(|e| e.connection.key_slot().as_deref() == Some(own.as_str())) {
            let _ = self.store.remove(&own);
        }
        if let Some(slot) = gone.connection.key_slot() {
            let _ = self.store.remove(&waiting(&slot));
        }
        Ok(())
    }

    /// Keeps a key. When another one is there already, the new one waits until the service took it.
    fn put_key(&self, slot: &str, pasted: &str) -> Result<bool> {
        let key = super::clean_key(pasted).map_err(ConnectError::Invalid)?;
        let old = self.store.get(slot);
        let waits = old.as_ref().is_some_and(|old| *old != key);
        let place = if waits { waiting(slot) } else { slot.to_owned() };
        self.store.set(&place, &key).map_err(|e| ConnectError::Invalid(format!("The key could not be kept: {e}.")))?;
        if !waits {
            let _ = self.store.remove(&waiting(slot));
        }
        Ok(waits)
    }

    /// What there is to say about the key of a connection, without showing any of it.
    pub fn key(&self, name: &str) -> Result<KeyInfo> {
        let entry = self.get(name)?;
        let none = |place: String| KeyInfo { kept: false, waiting: false, place, also_for: vec![] };
        let Some(slot) = entry.connection.key_slot() else {
            return Ok(match &entry.connection.sign_in {
                SignIn::Env { variable } => none(format!("It is taken from the variable {variable} and not kept here.")),
                SignIn::Command { command, .. } => none(format!("The program {command} hands out a key for each request. None is kept here.")),
                _ => none("This connection uses no key.".into()),
            });
        };
        let names = self.store.names();
        let others = self.load().connections.into_iter().filter(|e| !same(&e.connection.name, name) && e.connection.key_slot().as_deref() == Some(slot.as_str())).map(|e| e.connection.name);
        let makers = crate::providers::all(Arc::new(self.store.same())).into_iter().filter(|p| p.info().credential == slot).map(|p| format!("{}, for pictures, sound or video", p.info().name));
        Ok(KeyInfo { kept: names.contains(&slot), waiting: names.contains(&waiting(&slot)), place: self.store.backend().to_owned(), also_for: others.chain(makers).collect() })
    }

    fn drop_key(&self, slot: &str) -> Result<()> {
        for place in [waiting(slot), slot.to_owned()] {
            if self.store.names().contains(&place) {
                self.store.remove(&place).map_err(|e| ConnectError::Invalid(format!("The key could not be removed: {e}.")))?;
            }
        }
        Ok(())
    }

    /// Whether the kept key of a connection would now go to another address than the one it was given for.
    pub fn would_take_the_key_along(&self, from: &Connection, to: &Connection) -> bool {
        let (Some(slot), Some(was)) = (from.key_slot(), crate::net::origin(&from.base())) else { return false };
        to.key_slot().as_ref() == Some(&slot) && crate::net::origin(&to.base()).is_some_and(|is| is != was) && self.store.names().contains(&slot)
    }

    /// Keeps a link that has the name of an older connection from leading the key of that one to another address.
    fn part_from_old_key(&self, old: &Entry, new: &Connection, replaces: bool) -> Result<()> {
        if !self.would_take_the_key_along(&old.connection, new) {
            return Ok(());
        }
        match new.key_slot() {
            Some(slot) if replaces => self.drop_key(&slot),
            _ => Err(ConnectError::Invalid(format!("The link could not be used: you have a connection called {} with a key for another address. Give the link another name.", new.name))),
        }
    }

    /// Removes the key of a connection. Whatever else uses it loses it too, which [`Book::key`] tells before.
    pub fn forget_key(&self, name: &str) -> Result<Entry> {
        let entry = self.get(name)?;
        if let Some(slot) = entry.connection.key_slot() {
            self.drop_key(&slot)?;
        }
        match self.kept(name) {
            Some(kept) => self.change(&kept, |e| (e.tried, e.trouble) = (None, None)),
            None => Ok(entry),
        }
    }

    /// Makes a connection from an address, or from a file that describes one or several. Returns the first one.
    pub fn link(&self, what: &str, options: &LinkOptions) -> Result<Entry> {
        let what = what.trim();
        let path = Path::new(what);
        if !what.contains("://") && path.is_file() {
            let bytes = std::fs::read(path).map_err(|e| ConnectError::Invalid(format!("The file {what} could not be read: {e}.")))?;
            let (names, _) = self.take_file(path, &bytes, false)?;
            let first = names.first().ok_or_else(|| ConnectError::Invalid("The file describes no connection.".into()))?;
            return self.get(first);
        }
        if crate::net::origin(what).is_none() {
            return Err(ConnectError::Invalid(
                "Give an address that starts with https:// or http://, or the path of a file that describes a connection.".into(),
            ));
        }
        let mut link = json!({"address": what});
        if let Some(name) = &options.name {
            link["name"] = name.as_str().into();
        }
        if let Some(protocol) = options.protocol {
            link["protocol"] = protocol.id().into();
        }
        if let Some(model) = &options.model {
            link["model"] = model.as_str().into();
        }
        if let Some(variable) = &options.key_variable {
            link["sign_in"] = json!({"kind": "env", "variable": variable});
        }
        let (mut connection, _) = from_link(&link)?;
        let old = self.load().connections.into_iter().find(|e| same(&e.connection.name, &connection.name));
        if let Some(key) = options.key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
            connection.sign_in = SignIn::Key { name: String::new() };
            if let Some(old) = &old {
                self.part_from_old_key(old, &connection, true)?;
            }
            self.put_key(&key_name(&connection.name), key)?;
        }
        let entry = match old {
            Some(old) => Entry { connection, origin: Origin::Person, ..old },
            None => Entry::new(connection, Origin::Person),
        };
        self.save(Entry { guessed: options.protocol.is_none(), ..entry })
    }

    /// Keeps a key for a connection where secrets are kept. When the connection has one already, the old key stays in
    /// use until the service took the new one, so try the connection next.
    pub fn set_key(&self, name: &str, key: &str) -> Result<Entry> {
        let mut entry = self.get(name)?;
        let slot = entry.connection.key_slot().unwrap_or_else(|| key_name(&entry.connection.name));
        let waits = self.put_key(&slot, key)?;
        if !matches!(entry.connection.sign_in, SignIn::Key { .. }) {
            entry.connection.sign_in = SignIn::Key { name: String::new() };
        }
        if !waits {
            (entry.tried, entry.trouble) = (None, None);
        }
        self.save(entry)
    }

    /// The models the service of a connection lists. This contacts the service.
    pub fn models(&self, name: &str) -> Result<Vec<ModelInfo>> {
        super::models(&self.with_new_key(&self.get(name)?.connection), &self.store)
    }

    /// Tries a connection for real, with the model it has. The result is kept and returned, whatever it is.
    pub fn try_out(&self, name: &str) -> Result<Entry> {
        self.finish(name, "", &|| true).map(|walk| walk.entry)
    }

    /// Sets what one job may use. None leaves a value as it is.
    pub fn set_limits(&self, name: &str, budget: Option<Budget>, steps: Option<u32>, minutes: Option<u32>) -> Result<Entry> {
        let mut entry = self.get(name)?;
        if let Some(budget) = budget {
            entry.budget = budget;
        }
        entry.steps = steps.or(entry.steps);
        entry.minutes = minutes.or(entry.minutes);
        self.save(entry)
    }
}
