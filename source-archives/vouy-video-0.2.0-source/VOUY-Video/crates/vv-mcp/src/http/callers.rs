//! Who is here: clients with a session, and clients that name themselves with every request.

use super::Shared;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Time that a client without a session has to listen again after its stream ended.
const BLINK: Duration = Duration::from_secs(10);

/// What tells one client from another: what the transport proved, and the name and version it gives.
pub type Who = (Option<String>, Option<(String, String)>);

struct Caller {
    /// Requests that are open now.
    open: usize,
    /// It listened for changes, so the end of that says that it left.
    listened: bool,
    used: Instant,
}

/// The clients of the current revision. It has no sessions, so a client is here while it listens or for a while after a request.
#[derive(Default)]
pub struct Callers(Mutex<HashMap<Who, Caller>>);

/// One open request. Dropping it ends it.
pub struct Visit {
    shared: Arc<Shared>,
    who: Who,
}

impl Callers {
    pub fn enter(shared: &Arc<Shared>, who: Who, listens: bool) -> Visit {
        let new = {
            let mut all = shared.callers.0.lock();
            let new = !all.contains_key(&who);
            let caller = all.entry(who.clone()).or_insert(Caller { open: 0, listened: false, used: Instant::now() });
            caller.open += 1;
            caller.listened |= listens;
            new
        };
        if new {
            shared.core.host.arrived(who.1.as_ref(), who.0.as_deref());
        }
        Visit { shared: shared.clone(), who }
    }

    /// Those who were here and are not any more.
    fn gone(&self, quiet: Duration) -> Vec<Who> {
        let mut gone = vec![];
        self.0.lock().retain(|who, c| {
            let stays = c.open > 0 || c.used.elapsed() < if c.listened { BLINK.min(quiet) } else { quiet };
            if !stays {
                gone.push(who.clone());
            }
            stays
        });
        gone
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        if let Some(caller) = self.shared.callers.0.lock().get_mut(&self.who) {
            caller.open -= 1;
            caller.used = Instant::now();
        }
    }
}

/// Looks now and then who left without a word, until the server stops.
pub fn watch(shared: &Arc<Shared>) {
    let limits = &shared.limits;
    let pause = Duration::from_secs(1).min(limits.quiet_timeout / 4).min(limits.session_timeout / 4).max(Duration::from_millis(5));
    while !shared.is_stopping() {
        std::thread::park_timeout(pause);
        look(shared, limits.quiet_timeout);
    }
}

fn look(shared: &Shared, quiet: Duration) {
    for who in shared.callers.gone(quiet) {
        shared.core.host.left(who.1.as_ref(), who.0.as_deref());
    }
    shared.sessions.sweep(shared.limits.session_timeout, quiet);
}

/// The server stops, so everyone is gone.
pub fn all_leave(shared: &Shared) {
    shared.sessions.end_all();
    for who in shared.callers.gone(Duration::ZERO) {
        shared.core.host.left(who.1.as_ref(), who.0.as_deref());
    }
}
