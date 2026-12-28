//! Sessions of clients that started with `initialize`, and the streams they can come back to.

use super::stream::Stream;
use crate::Host;
use crate::legacy::Session;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long a finished or abandoned stream waits for the client to come back.
const KEPT: Duration = Duration::from_secs(120);
const MAX_STREAMS: usize = 128;

/// The streams a client opened with GET, oldest first.
#[derive(Default)]
pub struct Inbox(Mutex<Vec<Arc<Stream>>>);

impl Inbox {
    /// Each message goes to one stream only, as the protocol asks. Without an open stream it waits on the last one for a while.
    pub fn send(&self, message: &Value) {
        let streams = self.0.lock();
        let open = streams.iter().rev().find(|s| s.is_attached()).or(streams.last());
        if let Some(stream) = open {
            stream.push(message, false);
        }
    }

    pub fn close(&self) {
        self.0.lock().drain(..).for_each(|s| s.close());
    }
}

pub struct HttpSession {
    pub id: String,
    pub session: Arc<Session>,
    pub inbox: Arc<Inbox>,
    streams: Mutex<Vec<Arc<Stream>>>,
    next: AtomicU64,
    used: Mutex<Instant>,
    host: Arc<dyn Host>,
    /// The host was told that this client is here.
    here: Mutex<bool>,
    /// The client listened for changes, so the end of that says that it left.
    listened: AtomicBool,
}

impl HttpSession {
    pub fn new(id: String, session: Arc<Session>, inbox: Arc<Inbox>, host: Arc<dyn Host>) -> Self {
        HttpSession { id, session, inbox, streams: Mutex::default(), next: AtomicU64::new(1), used: Mutex::new(Instant::now()), host, here: Mutex::new(false), listened: AtomicBool::new(false) }
    }

    /// Tells the host when the client comes or goes. A client that went quiet may still come back to its session.
    fn set_here(&self, now: bool) {
        let mut here = self.here.lock();
        if *here != now {
            *here = now;
            let (client, key) = (self.session.client(), self.session.key.as_deref());
            if now { self.host.arrived(client, key) } else { self.host.left(client, key) }
        }
    }

    /// A stream that is remembered, so that the client can resume it.
    pub fn stream(&self) -> Arc<Stream> {
        let stream = Arc::new(Stream::new(format!("s{}", self.next.fetch_add(1, Ordering::Relaxed)), true));
        let mut streams = self.streams.lock();
        streams.retain(|s| s.unread().is_none_or(|t| t < KEPT));
        if streams.len() >= MAX_STREAMS
            && let Some(at) = streams.iter().position(|s| !s.is_attached())
        {
            streams.remove(at);
        }
        streams.push(stream.clone());
        stream
    }

    pub fn inbox_stream(&self) -> Arc<Stream> {
        let stream = self.stream();
        let mut inbox = self.inbox.0.lock();
        inbox.retain(|s| s.unread().is_none_or(|t| t < KEPT));
        inbox.push(stream.clone());
        self.listened.store(true, Ordering::Relaxed);
        stream
    }

    pub fn forget(&self, stream: &Stream) {
        self.streams.lock().retain(|s| s.id != stream.id);
    }

    /// Finds the stream and position of an event id.
    pub fn resume(&self, event: &str) -> Option<(Arc<Stream>, u64)> {
        let (stream, number) = event.split_once('-')?;
        let number = number.parse().ok()?;
        self.streams.lock().iter().find(|s| s.id == stream).map(|s| (s.clone(), number))
    }

    fn idle(&self) -> Option<Duration> {
        let busy = !self.session.flights.is_empty() || self.streams.lock().iter().any(|s| s.is_attached());
        if busy { None } else { Some(self.used.lock().elapsed()) }
    }

    pub fn end(&self) {
        self.session.flights.take().iter().for_each(|f| f.cancel());
        self.inbox.close();
        self.streams.lock().drain(..).for_each(|s| s.close());
        self.set_here(false);
    }
}

#[derive(Default)]
pub struct Sessions(Mutex<HashMap<String, Arc<HttpSession>>>);

impl Sessions {
    pub fn find(&self, id: &str) -> Option<Arc<HttpSession>> {
        let session = self.0.lock().get(id).cloned()?;
        *session.used.lock() = Instant::now();
        session.set_here(true);
        Some(session)
    }

    /// Ends sessions that nobody used for `timeout`, and notes clients that have not been heard of for `quiet`.
    pub fn sweep(&self, timeout: Duration, quiet: Duration) {
        let idle: Vec<(Duration, Arc<HttpSession>)> = self.0.lock().values().filter_map(|s| Some((s.idle()?, s.clone()))).collect();
        for (time, session) in idle {
            let patience = if session.listened.load(Ordering::Relaxed) { quiet.min(KEPT) } else { quiet };
            if time >= timeout {
                self.remove(&session.id);
            } else if time >= patience {
                session.set_here(false);
            }
        }
    }

    /// Makes room and adds a session. False when all places are taken by busy sessions.
    pub fn add(&self, session: Arc<HttpSession>, max: usize, timeout: Duration) -> bool {
        let mut ended = vec![];
        let fits = self.make_room(&session, max, timeout, &mut ended);
        // Outside the lock, since the host hears of it.
        ended.iter().for_each(|s| s.end());
        if fits {
            session.set_here(true);
        }
        fits
    }

    fn make_room(&self, session: &Arc<HttpSession>, max: usize, timeout: Duration, ended: &mut Vec<Arc<HttpSession>>) -> bool {
        let mut all = self.0.lock();
        let mut idle: Vec<(Duration, String)> = all.values().filter_map(|s| Some((s.idle()?, s.id.clone()))).collect();
        idle.sort();
        while let Some((time, id)) = idle.pop() {
            if time < timeout && all.len() < max {
                break;
            }
            ended.extend(all.remove(&id));
        }
        let fits = all.len() < max;
        if fits {
            all.insert(session.id.clone(), session.clone());
        }
        fits
    }

    pub fn remove(&self, id: &str) -> bool {
        let session = self.0.lock().remove(id);
        session.inspect(|s| s.end()).is_some()
    }

    pub fn end_all(&self) {
        let all: Vec<_> = self.0.lock().drain().collect();
        all.iter().for_each(|(_, s)| s.end());
    }
}
