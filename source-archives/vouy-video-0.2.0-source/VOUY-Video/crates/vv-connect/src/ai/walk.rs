//! The way from a pasted key to a connection that can edit, in two steps: [`Book::begin`] reads what the service has,
//! [`Book::finish`] tries the chosen model with the smallest requests that prove it. What a model can do comes from the
//! list of the service or from trying, never from its name.

use super::book::{Tried, now, waiting};
use super::preset::{self, Group, Preset};
use super::wire::{Patience, Pulse};
use super::{Abilities, Ask, Book, Connection, Entry, Fault, Got, ModelInfo, Next, Origin, Part, Prices, Protocol, Role, SignIn, State, Stop, Tool, Turn, Usage, completions, eye, thousands};
use crate::credentials::Store;
use crate::{ConnectError, Result};
use serde::Serialize;
use serde_json::json;

/// What a person enters to set up a service, or to change the key of one they have.
#[derive(Clone, Default)]
pub struct Start {
    /// The name of a preset, or of a connection the person already has.
    pub preset: String,
    /// Another name, to have the same service twice.
    pub name: Option<String>,
    /// The whole address, or the part of it that is the person's own.
    pub address: Option<String>,
    /// None finds out how an address of the person wants to be spoken to.
    pub protocol: Option<Protocol>,
    /// The key as it was pasted. None goes on with the key that is kept.
    pub key: Option<String>,
}

impl std::fmt::Debug for Start {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Start").field("preset", &self.preset).field("name", &self.name).field("address", &self.address).field("key", &self.key.as_ref().map(|_| "[hidden]")).finish_non_exhaustive()
    }
}

/// Where a person stands after a step.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Walk {
    /// The connection as it is kept now. After a first step that found nothing to keep, it is not in the book yet.
    pub entry: Entry,
    /// None when nothing is wrong and the model still has to be tried.
    pub state: Option<State>,
    /// What happened, in one or two sentences.
    pub said: String,
    /// Seconds the service asks to wait.
    pub wait: Option<u64>,
    /// The one thing the person does next.
    pub next: Next,
    /// What the service has: models that see and use tools first, those that lack one of the two last.
    pub models: Vec<ModelInfo>,
}

/// What trying a connection found.
struct Found {
    state: State,
    said: String,
    wait: Option<u64>,
    models: Vec<ModelInfo>,
}

impl From<Fault> for Found {
    fn from(fault: Fault) -> Found {
        Found { state: fault.state, said: fault.said, wait: fault.wait.filter(|s| *s > 0), models: vec![] }
    }
}

const READY: &str = "ready";
/// Longest answer of a trial, and longest when the model was still thinking at the end of the first.
const SHORT: u64 = 256;
const LONG: u64 = 2048;
/// Reading fewer tokens than this at once is said, since the instructions and the tools take a good part of it.
const LITTLE: u64 = 16_000;

fn some_of(models: &[ModelInfo]) -> String {
    models.iter().take(8).map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")
}

/// Takes a hint from the words of a refusal, so that a service nobody described can still be used. What it finds is
/// kept with the connection. Returns whether there is something new to try.
fn adapt(connection: &mut Connection, fault: &Fault) -> bool {
    let low = fault.told.to_ascii_lowercase();
    let quirks = &mut connection.quirks;
    let before = (connection.protocol, quirks.clone());
    if !matches!(fault.state, State::Refused | State::NoTools | State::AddressWrong | State::ModelGone) {
        return false;
    }
    if connection.protocol == Protocol::ChatCompletions && (low.contains("/responses") || low.contains("responses api")) {
        connection.protocol = Protocol::OpenaiResponses;
    } else if low.contains("stream_options") {
        quirks.no_stream_options = true;
    } else if low.contains("reasoning_content") {
        quirks.keep_reasoning = true;
    } else if low.contains("max_completion_tokens") && quirks.limit_field.is_empty() {
        quirks.limit_field = "max_completion_tokens".into();
    } else if low.contains("max_completion_tokens") && !low.contains("max_tokens") {
        quirks.limit_field.clear();
    }
    before != (connection.protocol, connection.quirks.clone())
}

/// What trying a model proved.
struct Proof {
    usage: Usage,
    /// False when the model was asked for a tool, answered in words and had room to do better.
    tools: Option<bool>,
}

/// Asks the model to call a tool with nothing in it. That proves the key, the credit, the model and the tools at once.
fn tools(connection: &mut Connection, store: &Store, find_out: bool, go: &dyn Fn() -> bool) -> Got<Proof> {
    let ready = [Tool { name: READY.into(), description: "Shows that you can use tools.".into(), schema: json!({"type": "object", "properties": {}}) }];
    let turns = [Turn::user("Call the tool ready now. Write nothing else.")];
    let mut usage = Usage::default();
    let (mut longest, mut offered, mut again, mut hints) = (SHORT, connection.abilities.tools != Some(false), true, 0);
    let mut others = vec![Protocol::ChatCompletions, Protocol::OpenaiResponses, Protocol::AnthropicMessages];
    others.retain(|p| find_out && *p != connection.protocol);
    loop {
        let ask = Ask { system: "", turns: &turns, tools: if offered { &ready } else { &[] }, kept_from: 0, longest: Some(longest) };
        let heard = |_: &str| go();
        match super::send(connection, store, &ask, &Pulse::new(&heard, &|_, _| {}, Patience::TRIAL)) {
            Ok(answer) => {
                usage.add(&answer.usage);
                if answer.parts.iter().any(|p| matches!(p, Part::Call { tool, .. } if tool == READY)) {
                    return Ok(Proof { usage, tools: Some(true) });
                }
                if !offered {
                    return Ok(Proof { usage, tools: Some(false) });
                }
                if answer.stop == Stop::Length {
                    if longest == LONG {
                        return Ok(Proof { usage, tools: None });
                    }
                    longest = LONG;
                } else if again {
                    // One answer in words can be chance.
                    again = false;
                } else {
                    return Ok(Proof { usage, tools: Some(false) });
                }
            }
            Err(fault) => {
                if let Some(lost) = &fault.usage {
                    usage.add(lost);
                }
                let spoken = connection.protocol;
                if hints < 5 && adapt(connection, &fault) {
                    hints += 1;
                    others.retain(|p| *p != connection.protocol && *p != spoken);
                } else if fault.state == State::NoTools && offered {
                    // The rest is proved without the tool, so that a wrong key or no credit is still found.
                    offered = false;
                } else if fault.state == State::AddressWrong && !others.is_empty() {
                    connection.protocol = others.remove(0);
                } else {
                    return Err(fault);
                }
            }
        }
    }
}

/// Shows the model a small picture of a number. None when nothing certain came of it.
fn sees(connection: &Connection, store: &Store, usage: &mut Usage, go: &dyn Fn() -> bool) -> Option<bool> {
    let mut open = connection.clone();
    open.abilities.pictures = Some(true);
    let (number, file) = eye::chart();
    let turns = [Turn { role: Role::User, parts: vec![Part::picture(&file, "image/png"), Part::text("Read the number in this picture. Answer with the number alone.")] }];
    for longest in [SHORT, LONG] {
        let ask = Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest: Some(longest) };
        let heard = |_: &str| go();
        match super::send(&open, store, &ask, &Pulse::new(&heard, &|_, _| {}, Patience::TRIAL)) {
            Ok(answer) => {
                usage.add(&answer.usage);
                usage.pictures += 1;
                if answer.text().chars().filter(char::is_ascii_digit).collect::<String>().contains(&number) {
                    return Some(true);
                }
                if answer.stop != Stop::Length {
                    return Some(false);
                }
            }
            Err(fault) => {
                if let Some(lost) = &fault.usage {
                    usage.add(lost);
                }
                // A picture that is refused is an answer. A service that is busy or broken is none.
                return matches!(fault.state, State::Refused | State::ModelGone | State::AddressWrong | State::NoTools).then_some(false);
            }
        }
    }
    None
}

impl Book {
    /// What a connection of one's own is called: its host, with the port when another one has the name already.
    fn name_of(&self, address: &str) -> String {
        let (host, at) = (crate::net::host_of(address), crate::net::origin(address));
        match (self.kept(&host), at) {
            (Some(other), Some(at)) if crate::net::origin(&other.connection.base()).is_some_and(|o| o != at) => at.1,
            _ => host,
        }
    }

    /// The connection with the key that waits to be proved, if there is one.
    pub(super) fn with_new_key(&self, connection: &Connection) -> Connection {
        let mut keyed = connection.clone();
        if let Some(slot) = connection.key_slot() {
            let place = waiting(&slot);
            if self.store().names().contains(&place) {
                keyed.sign_in = SignIn::Key { name: place };
            }
        }
        keyed
    }

    /// Puts a key that was proved in the place of the old one, or drops one that was refused. Returns whether a
    /// refused key leaves an older one behind that still works.
    fn settle_key(&self, entry: &Entry, state: State) -> Result<bool> {
        let Some(slot) = entry.connection.key_slot() else { return Ok(false) };
        let place = waiting(&slot);
        let Some(key) = self.store().get(&place) else { return Ok(false) };
        let unkept = |e: std::io::Error| ConnectError::Invalid(format!("The key could not be kept: {e}."));
        match state {
            // A model without tools and a model that is gone were told by a service that took the key.
            State::Answers | State::NoTools | State::ModelGone => {
                self.store().set(&slot, &key).map_err(unkept)?;
                self.store().remove(&place).map_err(unkept)?;
                Ok(false)
            }
            State::KeyRefused => {
                self.store().remove(&place).map_err(unkept)?;
                Ok(self.store().names().contains(&slot))
            }
            _ => Ok(false),
        }
    }

    /// The first step: takes a preset and a key, keeps both, asks the service what models it has, and returns what is
    /// to be chosen. It sends no chat request, so it costs nothing. An error means that something could not be kept on
    /// this computer or that there is no such service; everything a service does wrong is in the walk itself.
    pub fn begin(&self, start: &Start, go: &dyn Fn() -> bool) -> Result<Walk> {
        self.begin_with(start, None, go)
    }

    /// As [`Book::begin`], with the key read from this environment variable at each request and kept nowhere.
    pub fn begin_with(&self, start: &Start, variable: Option<&str>, go: &dyn Fn() -> bool) -> Result<Walk> {
        let text = |t: &Option<String>| t.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
        let found = preset::preset(&start.preset);
        // Before anything looks the host up: a key in a host name would go to every name server on the way.
        if text(&start.address).is_some_and(|typed| super::like_a_key(&typed)) {
            let name = found.map_or(start.preset.trim(), Preset::name);
            let entry = self.kept(name).unwrap_or_else(|| Entry::new(Connection::new(name, Protocol::ChatCompletions, ""), Origin::Preset));
            let said = "This looks like a key and not like an address, so nothing was sent and nothing was kept. Give the address first, then the key. If it is an address, write it in full, with https:// in front.";
            return Ok(Walk { entry, state: Some(State::AddressWrong), said: said.into(), wait: None, next: Next::Address, models: vec![] });
        }
        // Two addresses of one's own are two connections, so each is called by its host until it has a better name.
        let own = found.filter(|p| p.needs_address() && p.address_form.is_empty()).and_then(|p| Some(self.name_of(&p.address(&text(&start.address)?))));
        let name = text(&start.name).or(own.filter(|host| !host.is_empty())).or_else(|| found.map(|p| p.name().to_owned())).unwrap_or_else(|| start.preset.trim().to_owned());
        let old = self.kept(&name);
        let made_from: Option<&Preset> = found.or_else(|| preset::preset(&old.as_ref()?.preset));
        if made_from.is_none() && old.is_none() {
            let names: Vec<&str> = preset::presets().iter().map(Preset::name).collect();
            return Err(ConnectError::Invalid(format!("There is no service called {}. There are: {}.", start.preset.trim(), names.join(", "))));
        }
        let mut entry = old.clone().unwrap_or_else(|| Entry::new(made_from.map_or_else(|| Connection::new(&name, Protocol::ChatCompletions, ""), |p| p.connection.clone()), Origin::Preset));
        entry.connection.name = name;
        if let Some(p) = made_from {
            entry.preset = p.name().to_owned();
            let usual = p.address("");
            let c = &mut entry.connection;
            if let Some(typed) = text(&start.address) {
                c.address = p.address(&typed);
            } else if c.address.is_empty() {
                c.address = usual.clone();
            }
            // How the service itself wants to be spoken to is known, also for a connection made before it was.
            if old.is_none() || (c.address == usual && p.group == Group::Cloud) {
                c.protocol = p.connection.protocol;
                let headers = std::mem::take(&mut c.quirks.headers);
                c.quirks = p.connection.quirks.clone();
                c.quirks.headers.extend(headers);
            }
            if p.group == Group::OwnAddress && p.address_form.is_empty() && (old.is_none() || start.address.is_some()) {
                entry.guessed = start.protocol.is_none();
                entry.connection.protocol = Protocol::guess(&entry.connection.address);
            }
        } else if let Some(typed) = text(&start.address) {
            entry.connection.address = typed;
        }
        if let Some(protocol) = start.protocol {
            entry.connection.protocol = protocol;
            entry.guessed = false;
        }
        let from = old.as_ref().map(|e| &e.connection).or(made_from.map(|p| &p.connection));
        let elsewhere = from.is_some_and(|c| self.would_take_the_key_along(c, &entry.connection));
        if let Some(variable) = variable.map(str::trim).filter(|v| !v.is_empty()) {
            entry.connection.sign_in = SignIn::Env { variable: variable.to_owned() };
        }
        let stands = |entry: Entry, fault: Fault, next: Next| Walk { entry, state: Some(fault.state), said: fault.said, wait: fault.wait, next, models: vec![] };
        if entry.connection.protocol == Protocol::VouyApp {
            let entry = self.save(entry)?;
            return self.finish(&entry.connection.name, "", go);
        }
        if let Err(fault) = entry.connection.url("").and_then(|_| entry.connection.check_headers()) {
            return Ok(stands(entry, fault, Next::Address));
        }
        let who = entry.connection.name.clone();
        if let Some(pasted) = text(&start.key) {
            let key = match super::clean_key(&pasted) {
                Ok(key) => key,
                Err(why) => return Ok(stands(entry, Fault::new(State::NoKey, &who, why), Next::Key)),
            };
            if !matches!(entry.connection.sign_in, SignIn::Key { .. }) {
                entry.connection.sign_in = SignIn::Key { name: String::new() };
            } else if elsewhere {
                // The old key stays where something else needs it. Otherwise nothing is left that it could be sent to.
                if self.key(&who)?.also_for.is_empty() {
                    self.forget_key(&who)?;
                } else {
                    entry.connection.sign_in = SignIn::Key { name: format!("{} at {}", super::book::key_name(&who), crate::net::host_of(&entry.connection.base())) };
                }
            }
            let slot = entry.connection.key_slot().unwrap_or_default();
            // It waits in its own place, so that a wrong key never takes the place of one that works.
            self.store().set(&waiting(&slot), &key).map_err(|e| ConnectError::Invalid(format!("The key could not be kept: {e}.")))?;
        } else if elsewhere && matches!(entry.connection.sign_in, SignIn::Key { .. }) {
            let said = format!("This is another address, and a key goes only to the one it was given for. Paste the key for {who} again.");
            (entry.tried, entry.trouble) = (None, None);
            return Ok(stands(entry, Fault::new(State::NoKey, &who, said), Next::Key));
        } else if let Err(fault) = super::token(&self.with_new_key(&entry.connection), self.store()) {
            let mut fault = fault;
            if let Some(page) = made_from.map(|p| p.key_page.as_str()).filter(|p| !p.is_empty() && entry.connection.key_slot().is_some()) {
                fault.said = format!("Paste your key for {who}. You make one at {page}");
            }
            return Ok(stands(entry, fault, Next::Key));
        }
        let mut entry = self.save(entry)?;
        let mut keyed = self.with_new_key(&entry.connection);
        let given = keyed.sign_in != SignIn::None;
        match self.read_list(&mut keyed, entry.guessed, go) {
            Ok(mut models) => {
                models.sort_by_key(|m| match m.fits() {
                    Some(true) => 0,
                    None => 1,
                    Some(false) => 2,
                });
                let said = match models.as_slice() {
                    [] if entry.connection.local() => format!("{who} is running but has no model yet. Load one there, then try again."),
                    [] => format!("{who} answers but lists no model. Type the name of one."),
                    many => {
                        let count = if many.len() == 1 { "one model".to_owned() } else { format!("{} models", thousands(many.len() as u64)) };
                        let key = if !given {
                            ""
                        } else if keyed.quirks.open_list {
                            " Your key is checked when the model is tried."
                        } else {
                            " It takes the key."
                        };
                        format!("{who} has {count}.{key} Choose one to try.")
                    }
                };
                let protocol = keyed.protocol;
                entry = self.change(&entry, |e| {
                    e.connection.protocol = protocol;
                    if let ([only], true) = (models.as_slice(), e.connection.model.is_empty()) {
                        e.connection.model = only.id.clone();
                    }
                })?;
                Ok(Walk { entry, state: models.is_empty().then_some(State::NoModel), said, wait: None, next: Next::Model, models })
            }
            // A service may answer without having a list. Then the person types the name of a model.
            Err(fault) if fault.state == State::AddressWrong && fault.formed => {
                let said = format!("{who} does not list its models. Type the name of the {} to use.", entry.connection.model_word());
                Ok(Walk { entry, state: Some(State::NoModel), said, wait: None, next: Next::Model, models: vec![] })
            }
            Err(fault) => {
                let next = fault.state.next();
                self.put_down(entry, fault.into(), Some(next))
            }
        }
    }

    /// The second step: tries a model with the smallest requests that prove it, and says what it can do. An empty
    /// model means the one the connection already has. This costs a few tokens; the walk says how many.
    ///
    /// Another model takes the place of one that works only when it passed. Otherwise the one that works stays.
    pub fn finish(&self, name: &str, model: &str, go: &dyn Fn() -> bool) -> Result<Walk> {
        if let Some(works) = self.kept(name).filter(|e| e.fits() && !model.trim().is_empty() && e.connection.model != model.trim()) {
            return self.replace(works, model.trim(), go);
        }
        let entry = if model.trim().is_empty() { self.get(name)? } else { self.pick(name, model)? };
        let entry = if entry.origin == Origin::Preset { self.save(entry)? } else { entry };
        let mut tried = entry.clone();
        let found = self.prove(&mut tried, go);
        let found = found.unwrap_or_else(Found::from);
        let Entry { connection, guessed, .. } = tried;
        let answered = found.state == State::Answers;
        let entry = self.change(&entry, |e| {
            let sign_in = e.connection.sign_in.clone();
            e.connection = Connection { sign_in, ..connection };
            e.guessed = guessed && !answered;
        })?;
        self.put_down(entry, found, None)
    }

    /// Tries another model beside the one that works.
    fn replace(&self, works: Entry, model: &str, go: &dyn Fn() -> bool) -> Result<Walk> {
        let mut new = works.clone();
        new.give(model);
        let mut found = self.prove(&mut new, go).unwrap_or_else(Found::from);
        if found.state == State::Answers && new.connection.abilities.context.is_some_and(|c| c < super::book::LEAST) {
            found.state = State::TooLong;
        }
        if found.state == State::Answers {
            let entry = self.change(&works, |e| {
                let sign_in = e.connection.sign_in.clone();
                e.connection = Connection { sign_in, ..new.connection };
                (e.told, e.guessed, e.tried, e.trouble) = (new.told, false, None, None);
            })?;
            return self.put_down(entry, found, None);
        }
        let stays = format!("The {} is still {}.", works.connection.model_word(), works.connection.model);
        // What is wrong with the service or the key holds for the model that works, too.
        if !matches!(found.state.next(), Next::Model) && found.state != State::Refused {
            let mut walk = self.put_down(works, found, None)?;
            if walk.state == Some(State::Stopped) || walk.entry.ready().is_ok() {
                walk.said = format!("{} {stays}", walk.said);
            }
            return Ok(walk);
        }
        let Found { state, said, wait, models } = found;
        // A service that let the model answer took the key.
        self.settle_key(&works, if state == State::TooLong { State::Answers } else { state })?;
        Ok(Walk { entry: self.get(&works.connection.name)?, state: Some(state), said: format!("{said} {stays}"), wait, next: Next::Model, models })
    }

    /// Keeps what trying found, settles the key and says what comes next.
    fn put_down(&self, entry: Entry, found: Found, next: Option<Next>) -> Result<Walk> {
        let Found { state, mut said, wait, models } = found;
        let old_works = self.settle_key(&entry, state)?;
        let entry = if old_works && entry.reached() {
            said.push_str(" The key you had before is still in use.");
            entry
        } else if state == State::Stopped {
            // Nothing was found out, so what was known before still holds.
            entry
        } else {
            let tried = Some(Tried { at: now(), state, said: said.clone() });
            // What passes, or is settled outside this app, does not undo the proof of these same settings. The next
            // job asks the service itself, so a sentence of yesterday never stands in its way.
            let passes = entry.reached() && matches!(state.next(), Next::Again | Next::Service | Next::Program);
            self.change(&entry, |e| if passes { e.trouble = tried } else { (e.tried, e.trouble) = (tried, None) })?
        };
        let budget = !entry.connection.local() && entry.connection.protocol != Protocol::VouyApp && !entry.budget.is_set();
        let next = next.unwrap_or(match state {
            State::Answers if budget => Next::Budget,
            other => other.next(),
        });
        Ok(Walk { entry, state: Some(state), said, wait, next, models })
    }

    /// Reads the model list. For an address whose way of speaking is only guessed, the other usual way is asked too.
    fn read_list(&self, connection: &mut Connection, guessed: bool, go: &dyn Fn() -> bool) -> Got<Vec<ModelInfo>> {
        let first = super::list_models(connection, self.store(), go);
        let Err(fault) = &first else { return first };
        if guessed && matches!(fault.state, State::AddressWrong | State::KeyRefused | State::NoKey | State::Refused) {
            let other = if connection.protocol == Protocol::AnthropicMessages { Protocol::ChatCompletions } else { Protocol::AnthropicMessages };
            let turned = Connection { protocol: other, ..connection.clone() };
            if let Ok(list) = super::list_models(&turned, self.store(), go)
                && !list.is_empty()
            {
                connection.protocol = other;
                return Ok(list);
            }
        }
        first
    }

    fn prove(&self, entry: &mut Entry, go: &dyn Fn() -> bool) -> Got<Found> {
        let who = entry.connection.name.clone();
        if entry.connection.protocol == Protocol::VouyApp {
            super::vouy_app(self.store())?;
            return Ok(Found { state: State::Answers, said: "It answers.".into(), wait: None, models: vec![] });
        }
        let mut keyed = self.with_new_key(&entry.connection);
        let (mut models, mut notes, mut unlisted) = (vec![], vec![], false);
        match self.read_list(&mut keyed, entry.guessed, go) {
            Ok(list) => {
                if keyed.model.trim().is_empty() {
                    match list.as_slice() {
                        [only] => keyed.model = only.id.clone(),
                        [] => return Ok(Found { state: State::NoModel, said: format!("{who} answers but lists no model. Enter the name of a model."), wait: None, models: list }),
                        many => {
                            let said = format!("{who} answers and lists {} models. Choose one, such as: {}.", many.len(), some_of(many));
                            return Ok(Found { state: State::NoModel, said, wait: None, models: list });
                        }
                    }
                }
                match list.iter().find(|m| m.id == keyed.model).or_else(|| list.iter().find(|m| m.id.rsplit('/').next() == Some(keyed.model.as_str()))) {
                    Some(info) => {
                        keyed.abilities = first_known(&entry.told, &info.abilities, &keyed.abilities);
                        if info.prices.known() && (!keyed.prices.known() || keyed.prices.source == Prices::LISTED) {
                            keyed.prices = info.prices.clone();
                        }
                    }
                    None if !list.is_empty() => {
                        unlisted = true;
                        notes.push(format!("The model list of the service does not name {}.", keyed.model));
                    }
                    None => {}
                }
                models = list;
            }
            // A service can answer without a list that can be read, but not without a key, an address or a network.
            Err(fault) if matches!(fault.state, State::AddressWrong | State::Refused | State::NotAllowed | State::ServiceBroken | State::TooMany | State::BrokeOff | State::NoMoney | State::SpendLimit) => {
                if keyed.model.trim().is_empty() {
                    if fault.state == State::AddressWrong && fault.formed {
                        let said = format!("{who} does not list its models. Enter the name of the {} to use.", keyed.model_word());
                        return Ok(Found { state: State::NoModel, said, wait: None, models });
                    }
                    return Err(fault);
                }
            }
            Err(fault) => return Err(fault),
        }
        let known = keyed.abilities.tools;
        let proof = match tools(&mut keyed, self.store(), entry.guessed, go) {
            Ok(proof) => proof,
            Err(fault) => {
                let mut found = Found::from(fault);
                if found.state == State::ModelGone && unlisted {
                    found.said = format!("{} It has: {}.", found.said, some_of(&models));
                }
                keyed.sign_in = entry.connection.sign_in.clone();
                entry.connection = keyed;
                found.models = models;
                return Ok(found);
            }
        };
        let mut usage = proof.usage;
        let can = entry.told.tools.or(match (proof.tools, known) {
            // The service says that the model can, so one answer in words does not say that it cannot.
            (Some(false), Some(true)) => {
                notes.push("It answered in words when it was asked to use a tool, though its service says that it can.".into());
                Some(true)
            }
            (None, known) => known,
            (found, _) => found,
        });
        keyed.abilities.tools = can;
        let state = if can == Some(false) { State::NoTools } else { State::Answers };
        if state == State::Answers && keyed.abilities.pictures.is_none() {
            keyed.abilities.pictures = sees(&keyed, self.store(), &mut usage, go);
        }
        if keyed.protocol == Protocol::Ollama
            && let Some(real) = completions::running_context(&keyed, self.store())
        {
            keyed.abilities.context = entry.told.context.or(Some(real));
        }
        let mut said = vec![match state {
            State::NoTools => format!("{} answers, but it cannot use tools, so it cannot edit your film. Choose another model.", keyed.model),
            _ => "It answers.".to_owned(),
        }];
        if state == State::Answers {
            said.push(match can {
                Some(true) => "It can use tools.",
                _ => "It was cut off before it used a tool, so it is not certain that it can edit.",
            }
            .into());
            said.push(match keyed.abilities.pictures {
                Some(true) => "It can see pictures.",
                Some(false) => "It cannot see pictures, so it gets words about them.",
                None => "It is not known whether it can see pictures, so none are sent.",
            }
            .into());
        }
        let read = usage.input + usage.cached_input + usage.cache_write;
        said.push(match usage.estimated {
            true => format!("Trying it took about {read} tokens in and {} out, by their length: the service did not count.", usage.output),
            false => format!("Trying it took {read} tokens in and {} out.", usage.output),
        });
        if let Some(context) = keyed.abilities.context.filter(|c| *c < LITTLE && state == State::Answers) {
            let little = if context < super::book::LEAST { "too little" } else { "little" };
            said.push(format!("It reads only {} tokens at once, which is {little} for an edit.{}", thousands(context), keyed.read_more()));
        }
        said.append(&mut notes);
        keyed.sign_in = entry.connection.sign_in.clone();
        entry.connection = keyed;
        Ok(Found { state, said: said.join(" "), wait: None, models })
    }
}

/// Each ability from the first who knows it: the person, the service, or what was found before.
fn first_known(person: &Abilities, service: &Abilities, before: &Abilities) -> Abilities {
    Abilities {
        pictures: person.pictures.or(service.pictures).or(before.pictures),
        tools: person.tools.or(service.tools).or(before.tools),
        context: person.context.or(service.context).or(before.context),
        output: person.output.or(service.output).or(before.output),
    }
}
