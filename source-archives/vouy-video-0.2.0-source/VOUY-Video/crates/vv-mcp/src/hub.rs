//! Change notifications to everyone who asked for them.

use crate::core::{Core, Flight};
use crate::legacy::Session;
use crate::rpc::{META_SUBSCRIPTION, notification};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Two notifications about the same thing are at least this far apart.
const INTERVAL: Duration = Duration::from_millis(250);

/// Tells the clients of a running server that something changed. Cheap to copy, and safe to keep after the server has stopped.
#[derive(Clone)]
pub struct Notifier(pub(crate) Weak<Core>);

impl Notifier {
    pub fn tools_changed(&self) {
        if let Some(core) = self.0.upgrade() {
            core.forget_tools();
            core.hub.announce(Change::Tools);
        }
    }

    pub fn prompts_changed(&self) {
        self.announce(Change::Prompts);
    }

    /// The list of resources changed. For the content of one, use [`Notifier::resource_updated`].
    pub fn resources_changed(&self) {
        self.announce(Change::Resources);
    }

    /// May be called often, for example during a drag. Each client hears of a resource a few times a second at most.
    pub fn resource_updated(&self, uri: &str) {
        self.announce(Change::Updated(uri.into()));
    }

    fn announce(&self, change: Change) {
        if let Some(core) = self.0.upgrade() {
            core.hub.announce(change);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    Tools,
    Prompts,
    Resources,
    Updated(String),
}

impl Change {
    fn uri(&self) -> Option<&String> {
        if let Change::Updated(uri) = self { Some(uri) } else { None }
    }
}

pub enum Event<'a> {
    Change(&'a Change),
    Task(&'a str, &'a Map<String, Value>),
}

struct Listener {
    flight: Arc<Flight>,
    changes: HashSet<Change>,
    tasks: HashSet<String>,
}

#[derive(Default)]
struct State {
    listeners: Vec<Listener>,
    sessions: Vec<Weak<Session>>,
    recent: HashMap<Change, Instant>,
    pending: HashSet<Change>,
    flushing: bool,
    closed: bool,
}

#[derive(Default)]
pub struct Hub {
    state: Mutex<State>,
}

impl Hub {
    /// Opens a subscription: sends the acknowledgement and keeps the request open.
    pub fn listen(&self, flight: Arc<Flight>, changes: HashSet<Change>, tasks: HashSet<String>) {
        let mut accepted = Map::new();
        for (name, change) in [("toolsListChanged", Change::Tools), ("promptsListChanged", Change::Prompts), ("resourcesListChanged", Change::Resources)] {
            if changes.contains(&change) {
                accepted.insert(name.into(), true.into());
            }
        }
        let uris: Vec<&String> = changes.iter().filter_map(Change::uri).collect();
        if !uris.is_empty() {
            accepted.insert("resourceSubscriptions".into(), json!(uris));
        }
        if !tasks.is_empty() {
            accepted.insert("taskIds".into(), json!(tasks));
        }
        let params = json!({"_meta": {META_SUBSCRIPTION: flight.id}, "notifications": accepted});
        let mut state = self.state.lock();
        flight.interim(notification("notifications/subscriptions/acknowledged", Some(params)));
        if state.closed {
            drop(state);
            return end(&flight);
        }
        state.listeners.retain(|l| !l.flight.is_closed());
        state.listeners.push(Listener { flight, changes, tasks });
    }

    pub fn join(&self, session: &Arc<Session>) {
        let mut state = self.state.lock();
        state.sessions.retain(|s| s.strong_count() > 0);
        state.sessions.push(Arc::downgrade(session));
    }

    /// Publishes a change now, or shortly after when the last one was a moment ago.
    pub fn announce(self: &Arc<Self>, change: Change) {
        let now = Instant::now();
        let mut state = self.state.lock();
        if state.closed || state.listeners.is_empty() && state.sessions.is_empty() {
            return;
        }
        if state.recent.len() > 256 {
            state.recent.retain(|_, at| now - *at < INTERVAL);
        }
        if state.recent.get(&change).is_some_and(|at| now - *at < INTERVAL) {
            state.pending.insert(change);
            if !state.flushing {
                state.flushing = true;
                let hub = Arc::downgrade(self);
                let started = std::thread::Builder::new().name("vv-mcp-notify".into()).spawn(move || Hub::flush(&hub));
                state.flushing = started.is_ok();
            }
            return;
        }
        state.recent.insert(change.clone(), now);
        state.send(&Event::Change(&change));
    }

    fn flush(hub: &Weak<Hub>) {
        loop {
            std::thread::sleep(INTERVAL);
            let Some(hub) = hub.upgrade() else { return };
            let mut state = hub.state.lock();
            let pending = std::mem::take(&mut state.pending);
            if pending.is_empty() || state.closed {
                state.flushing = false;
                return;
            }
            let now = Instant::now();
            for change in pending {
                state.send(&Event::Change(&change));
                state.recent.insert(change, now);
            }
        }
    }

    pub fn publish(&self, event: Event) {
        self.state.lock().send(&event);
    }

    /// Ends every subscription with its response.
    pub fn close(&self) {
        let listeners = {
            let mut state = self.state.lock();
            state.closed = true;
            state.sessions.clear();
            std::mem::take(&mut state.listeners)
        };
        listeners.iter().for_each(|l| end(&l.flight));
    }
}

fn end(flight: &Flight) {
    flight.end(json!({
        "jsonrpc": "2.0", "id": flight.id,
        "result": {"resultType": "complete", "_meta": {META_SUBSCRIPTION: flight.id}},
    }));
}

impl State {
    fn send(&mut self, event: &Event) {
        let (method, params) = match event {
            Event::Change(Change::Tools) => ("notifications/tools/list_changed", None),
            Event::Change(Change::Prompts) => ("notifications/prompts/list_changed", None),
            Event::Change(Change::Resources) => ("notifications/resources/list_changed", None),
            Event::Change(Change::Updated(uri)) => ("notifications/resources/updated", Some(json!({"uri": uri}))),
            Event::Task(_, params) => ("notifications/tasks", Some(Value::Object((*params).clone()))),
        };
        self.listeners.retain(|listener| {
            let wanted = match event {
                Event::Change(change) => listener.changes.contains(change),
                Event::Task(id, _) => listener.tasks.contains(*id),
            };
            if !wanted {
                return !listener.flight.is_closed();
            }
            let mut params = params.clone().unwrap_or_else(|| json!({}));
            params["_meta"] = json!({META_SUBSCRIPTION: listener.flight.id});
            listener.flight.interim(notification(method, Some(params)))
        });
        if let Event::Change(change) = event {
            self.sessions.retain(|session| {
                let Some(session) = session.upgrade() else { return false };
                let wanted = match change {
                    Change::Updated(uri) => session.subscriptions.lock().contains(uri),
                    _ => true,
                };
                if wanted {
                    session.notify(notification(method, params.clone()));
                }
                true
            });
        }
    }
}
