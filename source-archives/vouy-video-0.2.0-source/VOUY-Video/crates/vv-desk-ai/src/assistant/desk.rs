//! The questions of agents that wait for the person, and what the servers of tools said.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use gpui::{App, AppContext, Entity, Global};
use vv_connect::permissions::Request;

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A question from an agent, with the time it was first seen.
#[derive(Clone)]
pub struct Waiting {
    pub request: Request,
    pub since: Instant,
}

#[derive(Default)]
pub struct Desk {
    /// Oldest first.
    pub waiting: Vec<Waiting>,
    /// How often a server changed its state, with the time and the message.
    pub server_log: Vec<(u64, String, String)>,
}

struct Handle(Entity<Desk>);

impl Global for Handle {}

/// The question that came first, if one waits.
pub fn first(cx: &App) -> Option<Request> {
    cx.try_global::<Handle>().and_then(|h| h.0.read(cx).waiting.first().map(|w| w.request.clone()))
}

pub fn waits(cx: &App) -> bool {
    first(cx).is_some()
}

/// The one desk of the app.
pub fn desk(cx: &mut App) -> Entity<Desk> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let d = cx.new(|_| Desk::default());
    cx.set_global(Handle(d.clone()));
    d
}
