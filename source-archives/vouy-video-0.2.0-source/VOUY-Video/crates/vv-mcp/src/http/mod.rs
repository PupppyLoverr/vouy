//! Streamable HTTP on a thread per connection.

mod callers;
mod conn;
mod guard;
mod parse;
mod sessions;
mod stream;

use crate::core::{Core, Flight};
use crate::hub::Notifier;
use crate::rpc::{Fault, INTERNAL};
use crate::{Host, HttpLimits, HttpOptions};
use parking_lot::Mutex;
use serde_json::json;
use sessions::Sessions;
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

struct Shared {
    core: Arc<Core>,
    options: HttpOptions,
    limits: HttpLimits,
    address: SocketAddr,
    sessions: Sessions,
    callers: callers::Callers,
    /// Open requests of clients without a session.
    flights: Mutex<Vec<Weak<Flight>>>,
    connections: Mutex<HashMap<u64, Connection>>,
    bodies: Arc<AtomicUsize>,
    stopping: AtomicBool,
}

struct Connection {
    socket: TcpStream,
    /// Set while the connection waits for its next request.
    idle: Option<Instant>,
    /// Set from the end of a request to the end of its answer.
    answering: bool,
}

impl Shared {
    fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    fn mark(&self, connection: u64, idle: bool, answering: bool) {
        if let Some(c) = self.connections.lock().get_mut(&connection) {
            c.idle = idle.then(Instant::now);
            c.answering = answering;
        }
    }

    fn track(&self, flight: &Arc<Flight>) {
        let mut flights = self.flights.lock();
        if flights.len() >= 64 && flights.len().is_power_of_two() {
            flights.retain(|f| f.strong_count() > 0);
        }
        flights.push(Arc::downgrade(flight));
    }
}

/// The threads of a server. Dropping it stops them.
pub struct Running {
    shared: Arc<Shared>,
    listener: Option<JoinHandle<()>>,
    watch: Option<JoinHandle<()>>,
}

fn invalid(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, text)
}

pub fn start(host: Arc<dyn Host>, options: HttpOptions, limits: HttpLimits) -> io::Result<Running> {
    if !options.path.starts_with('/') {
        return Err(invalid("The path of the MCP server must start with a slash, for example /mcp."));
    }
    if options.token.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err(invalid("The access token is empty. Set one, or remove it to run without a token on this computer."));
    }
    let addresses: Vec<SocketAddr> = options.address.to_socket_addrs()?.collect();
    if options.token.is_none() && options.keys.is_none() && addresses.iter().any(|a| !a.ip().is_loopback()) {
        return Err(invalid("Other computers could reach this address. Set an access token, or use 127.0.0.1."));
    }
    let listener = TcpListener::bind(addresses.as_slice())?;
    let shared = Arc::new(Shared {
        core: Core::start(host),
        options,
        limits,
        address: listener.local_addr()?,
        sessions: Sessions::default(),
        callers: Default::default(),
        flights: Mutex::default(),
        connections: Mutex::default(),
        bodies: Arc::default(),
        stopping: AtomicBool::new(false),
    });
    let accepting = shared.clone();
    let listener = std::thread::Builder::new().name("vv-mcp-http".into()).spawn(move || accept(&accepting, &listener))?;
    let watching = shared.clone();
    let watch = std::thread::Builder::new().name("vv-mcp-watch".into()).spawn(move || callers::watch(&watching)).ok();
    Ok(Running { shared, listener: Some(listener), watch })
}

fn accept(shared: &Arc<Shared>, listener: &TcpListener) {
    let mut next = 0;
    loop {
        let accepted = listener.accept();
        if shared.is_stopping() {
            return;
        }
        let Ok((socket, _)) = accepted else {
            // Out of file handles, most likely. Give the connections that exist time to end.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let Ok(copy) = socket.try_clone() else { continue };
        next += 1;
        let id = next;
        {
            let mut connections = shared.connections.lock();
            if connections.len() >= shared.limits.max_connections {
                let oldest = connections.iter().filter_map(|(id, c)| Some((c.idle?, *id))).min();
                match oldest.and_then(|(_, id)| connections.remove(&id)) {
                    Some(unused) => drop(unused.socket.shutdown(Shutdown::Both)),
                    None => {
                        drop(connections);
                        conn::refuse(socket);
                        continue;
                    }
                }
            }
            connections.insert(id, Connection { socket: copy, idle: Some(Instant::now()), answering: false });
        }
        let owner = shared.clone();
        let started = std::thread::Builder::new().name("vv-mcp-http".into()).spawn(move || {
            // Leaves the table even when a panic ends the thread.
            struct Leave(Arc<Shared>, u64);
            impl Drop for Leave {
                fn drop(&mut self) {
                    self.0.connections.lock().remove(&self.1);
                }
            }
            let leave = Leave(owner, id);
            conn::serve(&leave.0, id, socket);
        });
        if started.is_err() {
            shared.connections.lock().remove(&id);
        }
    }
}

impl Running {
    pub fn address(&self) -> SocketAddr {
        self.shared.address
    }

    pub fn notifier(&self) -> Notifier {
        Notifier(Arc::downgrade(&self.shared.core))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let shared = &self.shared;
        shared.stopping.store(true, Ordering::SeqCst);
        shared.core.hub.close();
        let stopped = Fault::new(INTERNAL, "The server is stopping").with(json!({"stopping": true}));
        for flight in std::mem::take(&mut *shared.flights.lock()).iter().filter_map(Weak::upgrade) {
            flight.cancelled.store(true, Ordering::Relaxed);
            flight.fail(&stopped);
        }
        shared.sessions.end_all();
        shared.core.stop();
        // The listener only looks at the flag after a connection.
        let mut wake = shared.address;
        match wake.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => wake.set_ip(Ipv4Addr::LOCALHOST.into()),
            IpAddr::V6(ip) if ip.is_unspecified() => wake.set_ip(Ipv6Addr::LOCALHOST.into()),
            _ => {}
        }
        let woken = TcpStream::connect_timeout(&wake, Duration::from_secs(1)).is_ok();
        if let Some(listener) = self.listener.take().filter(|_| woken) {
            let _ = listener.join();
        }
        let close = |all: bool| {
            for connection in shared.connections.lock().values().filter(|c| all || !c.answering) {
                let _ = connection.socket.shutdown(Shutdown::Both);
            }
        };
        close(false);
        let end = Instant::now() + Duration::from_secs(2);
        while !shared.connections.lock().is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(2));
        }
        close(true);
        if let Some(watch) = self.watch.take() {
            watch.thread().unpark();
            let _ = watch.join();
        }
        callers::all_leave(shared);
        if !shared.core.wait_idle(Duration::from_secs(3)) {
            eprintln!("vv-mcp: a call did not stop in time");
        }
    }
}
