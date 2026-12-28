//! Blocking HTTP with progress, cancel and errors a person can act on. Nothing here ever repeats a request by itself.

use crate::redact::redact;
use crate::{ConnectError, Result};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use ureq::http;

/// How often a waiting call looks at its cancel flag.
pub(crate) const TICK: Duration = Duration::from_millis(100);
/// Largest reply kept in memory. Media goes to a file instead.
const MAX_REPLY: usize = 256 << 20;
const MAX_ERROR_TEXT: usize = 400;

#[derive(Clone, Debug)]
pub(crate) enum NetError {
    Timeout(&'static str),
    NotFound(String),
    Refused(String),
    Tls,
    Proxy,
    Dropped(String),
}

impl NetError {
    fn from(error: ureq::Error, host: &str) -> NetError {
        use ureq::Error as E;
        let host = host.to_owned();
        match error {
            E::HostNotFound => NetError::NotFound(host),
            E::ConnectionFailed => NetError::Refused(host),
            E::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect) => NetError::Timeout("connecting"),
            E::Timeout(ureq::Timeout::PerWrite | ureq::Timeout::SendBody | ureq::Timeout::SendRequest) => NetError::Timeout("sending"),
            E::Timeout(_) => NetError::Timeout("waiting for an answer"),
            E::Tls(_) | E::Rustls(_) => NetError::Tls,
            E::ConnectProxyFailed(_) | E::InvalidProxyUrl => NetError::Proxy,
            E::Io(e) => NetError::io(e, host),
            other => NetError::Dropped(other.to_string()),
        }
    }

    fn io(error: std::io::Error, host: String) -> NetError {
        use std::io::ErrorKind as K;
        if let Some(inner) = error.get_ref().and_then(|e| e.downcast_ref::<ureq::Error>())
            && let ureq::Error::Timeout(_) = inner
        {
            return NetError::Timeout("waiting for an answer");
        }
        if error.get_ref().is_some_and(|e| e.is::<rustls::Error>()) {
            return NetError::Tls;
        }
        match error.kind() {
            K::ConnectionRefused => NetError::Refused(host),
            K::TimedOut | K::WouldBlock => NetError::Timeout("waiting for an answer"),
            K::NotFound => NetError::NotFound(host),
            _ => NetError::Dropped("the connection was closed".into()),
        }
    }

    pub fn reason(&self) -> String {
        match self {
            NetError::Timeout(what) => format!("it took too long {what}. Check your internet connection and try again."),
            NetError::NotFound(host) => format!("the address {host} was not found. Check the address and your internet connection."),
            NetError::Refused(host) if is_local(host) => format!("nothing answers at {host}. Start the program first."),
            NetError::Refused(host) => format!("{host} does not accept connections. Check the address and try again."),
            NetError::Tls => "the secure connection failed. Check the clock and network settings of this computer.".into(),
            NetError::Proxy => "the proxy refused the connection. Check the proxy settings of this computer.".into(),
            NetError::Dropped(why) => format!("{}. Try again.", redact(why).trim_end_matches('.')),
        }
    }

    pub fn into_error(self, who: &str) -> ConnectError {
        ConnectError::Unreachable { who: who.into(), reason: self.reason() }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub connect: Duration,
    /// Longest silence, before the answer starts or between two parts of it.
    pub idle: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { connect: Duration::from_secs(15), idle: Duration::from_secs(60) }
    }
}

pub(crate) enum Body {
    None,
    Bytes(Vec<u8>),
    File(PathBuf),
    Form(Form),
}

pub(crate) struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Body,
    pub limits: Limits,
}

impl Request {
    pub fn new(method: &'static str, url: impl Into<String>) -> Self {
        Request { method, url: url.into(), headers: vec![], body: Body::None, limits: Limits::default() }
    }
    pub fn get(url: impl Into<String>) -> Self {
        Self::new("GET", url)
    }
    pub fn post(url: impl Into<String>) -> Self {
        Self::new("POST", url)
    }
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }
    pub fn json(mut self, value: &Value) -> Self {
        self.body = Body::Bytes(value.to_string().into_bytes());
        self.header("Content-Type", "application/json")
    }
    pub fn urlencoded(mut self, fields: &[(&str, &str)]) -> Self {
        let text: Vec<String> = fields.iter().map(|(k, v)| format!("{}={}", percent(k), percent(v))).collect();
        self.body = Body::Bytes(text.join("&").into_bytes());
        self.header("Content-Type", "application/x-www-form-urlencoded")
    }
    pub fn form(mut self, form: Form) -> Self {
        let kind = format!("multipart/form-data; boundary={}", form.boundary);
        self.body = Body::Form(form);
        self.header("Content-Type", kind)
    }
    pub fn file(mut self, path: &Path) -> Self {
        self.body = Body::File(path.to_owned());
        self
    }
    pub fn idle(mut self, limit: Duration) -> Self {
        self.limits.idle = limit;
        self
    }
}

/// A multipart form whose files are read while sending.
pub(crate) struct Form {
    boundary: String,
    parts: Vec<(Vec<u8>, Source)>,
}

enum Source {
    Bytes(Vec<u8>),
    File(PathBuf),
}

impl Form {
    pub fn new() -> Self {
        Form { boundary: format!("vouy{}", random_hex(16)), parts: vec![] }
    }
    pub fn text(mut self, name: &str, value: &str) -> Self {
        let head = format!("--{}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n", self.boundary, quoted(name));
        self.parts.push((head.into_bytes(), Source::Bytes(value.as_bytes().to_vec())));
        self
    }
    pub fn file(mut self, name: &str, path: &Path) -> Self {
        // The real name may say something private, and no service needs it.
        let file = format!("input.{}", extension_of(mime_of(path)).unwrap_or("bin"));
        let head = format!(
            "--{}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
            self.boundary,
            quoted(name),
            file,
            mime_of(path)
        );
        self.parts.push((head.into_bytes(), Source::File(path.to_owned())));
        self
    }
    fn open(self) -> std::io::Result<(Box<dyn Read + Send>, u64)> {
        let mut all: Box<dyn Read + Send> = Box::new(std::io::empty());
        let mut size = 0;
        for (head, source) in self.parts {
            size += head.len() as u64 + 2;
            let body: Box<dyn Read + Send> = match source {
                Source::Bytes(bytes) => {
                    size += bytes.len() as u64;
                    Box::new(std::io::Cursor::new(bytes))
                }
                Source::File(path) => {
                    let file = std::fs::File::open(path)?;
                    let len = file.metadata()?.len();
                    size += len;
                    Box::new(file.take(len))
                }
            };
            all = Box::new(all.chain(std::io::Cursor::new(head)).chain(body).chain(&b"\r\n"[..]));
        }
        let end = format!("--{}--\r\n", self.boundary).into_bytes();
        size += end.len() as u64;
        Ok((Box::new(all.chain(std::io::Cursor::new(end))), size))
    }
}

fn quoted(text: &str) -> String {
    text.chars().map(|c| if matches!(c, '"' | '\r' | '\n' | '\\') { '_' } else { c }).collect()
}

pub(crate) enum Event {
    Head(Head),
    Data(Vec<u8>),
    End,
    Failed(NetError),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Head {
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn content_type(&self) -> String {
        self.header("content-type").unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase()
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Reply {
    pub head: Head,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

/// A request in flight. Dropping it closes the connection, which is also how a call is cancelled.
pub(crate) struct Exchange {
    events: Receiver<Event>,
    agent: Option<ureq::Agent>,
    origin: String,
    finished: std::cell::Cell<bool>,
}

impl Exchange {
    /// Waits up to `wait` for the next part. None means that nothing came yet.
    pub fn next(&self, wait: Duration) -> Option<Event> {
        match self.events.recv_timeout(wait) {
            Ok(event) => {
                self.finished.set(matches!(event, Event::End));
                Some(event)
            }
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Event::Failed(NetError::Dropped("the connection was closed".into()))),
        }
    }
}

impl Drop for Exchange {
    fn drop(&mut self) {
        let Some(agent) = self.agent.take() else { return };
        if self.finished.get() {
            keep(&self.origin, agent);
        } else {
            agent.shutdown();
        }
    }
}

type Idle = HashMap<String, Vec<(Instant, ureq::Agent)>>;
static IDLE: LazyLock<Mutex<Idle>> = LazyLock::new(Default::default);
const KEEP: Duration = Duration::from_secs(60);

fn keep(origin: &str, agent: ureq::Agent) {
    let mut idle = IDLE.lock();
    idle.retain(|_, list| {
        list.retain(|(at, _)| at.elapsed() < KEEP);
        !list.is_empty()
    });
    let list = idle.entry(origin.to_owned()).or_default();
    if list.len() < 4 {
        list.push((Instant::now(), agent));
    }
}

fn agent(origin: &str, host: &str, limits: Limits) -> ureq::Agent {
    let key = format!("{origin} {limits:?}");
    if let Some((_, agent)) = IDLE.lock().get_mut(&key).and_then(Vec::pop) {
        return agent;
    }
    // rustls marks ring as deprecated only because it has no post-quantum key exchange. The alternative needs a much larger C library.
    #[allow(deprecated)]
    let crypto = Arc::new(rustls::crypto::ring::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(crypto)
        .build();
    let mut config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        // Redirects are followed by hand, so that a key never travels to another host.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .user_agent(concat!("vouy-video/", env!("CARGO_PKG_VERSION")))
        .tls_config(tls)
        .timeout_resolve(Some(limits.connect))
        .timeout_connect(Some(limits.connect))
        .timeout_per_write(Some(limits.idle))
        .timeout_recv_response(Some(limits.idle))
        .timeout_per_read(Some(limits.idle))
        // Shorter than what servers use, so that a request rarely meets a connection the server just closed.
        .max_idle_age(Duration::from_secs(5))
        .max_idle_connections_per_host(1);
    if is_local(host) {
        config = config.proxy(None);
    }
    config.build().into()
}

/// Whether a host is this machine or on the local network, where a proxy must not be used.
pub(crate) fn is_local(host: &str) -> bool {
    let name = host.rsplit_once(':').filter(|(h, p)| p.parse::<u16>().is_ok() && (!h.contains(':') || h.ends_with(']'))).map_or(host, |(h, _)| h);
    let name = name.trim_start_matches('[').trim_end_matches(']');
    if name.eq_ignore_ascii_case("localhost") || name.ends_with(".localhost") || name.ends_with(".local") {
        return true;
    }
    match name.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified(),
        Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unspecified() || ip.is_unique_local() || ip.is_unicast_link_local(),
        Err(_) => false,
    }
}

/// Whether a host is this very machine.
pub(crate) fn is_loopback(host: &str) -> bool {
    let name = host.trim_start_matches('[').trim_end_matches(']');
    name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Scheme and authority of an address, and the host with its port.
pub(crate) fn origin(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.to_ascii_lowercase();
    (!host.is_empty()).then(|| (format!("{scheme}://{host}"), host))
}

/// The host alone.
pub(crate) fn host_of(url: &str) -> String {
    let host = origin(url).map(|(_, host)| host).unwrap_or_default();
    match host.rsplit_once(':') {
        Some((name, port)) if port.parse::<u16>().is_ok() => name.to_owned(),
        _ => host,
    }
}

/// Starts a request on its own thread.
pub(crate) fn start(request: Request) -> Result<Exchange> {
    let (origin, host) = origin(&request.url)
        .ok_or_else(|| ConnectError::Invalid(format!("\"{}\" is not a web address. It must start with https:// or http://.", redact(&request.url))))?;
    let mut build = http::Request::builder().method(request.method).uri(&request.url);
    for (name, value) in &request.headers {
        build = build.header(name.as_str(), value.as_str());
    }
    let invalid = |_| ConnectError::Invalid(format!("The address or a header for {host} has characters that are not allowed."));
    let key = format!("{origin} {:?}", request.limits);
    let agent = agent(&origin, &host, request.limits);
    let (body, size): (Box<dyn Read + Send>, Option<u64>) = match request.body {
        Body::None if request.method != "GET" => (Box::new(std::io::empty()), Some(0)),
        Body::None => (Box::new(std::io::empty()), None),
        Body::Bytes(bytes) => {
            let size = bytes.len() as u64;
            (Box::new(std::io::Cursor::new(bytes)), Some(size))
        }
        Body::File(path) => {
            let file = std::fs::File::open(&path).map_err(|e| unreadable(&path, &e))?;
            let size = file.metadata().map_err(|e| unreadable(&path, &e))?.len();
            (Box::new(file.take(size)), Some(size))
        }
        Body::Form(form) => {
            let first = form.parts.iter().find_map(|(_, s)| if let Source::File(p) = s { Some(p.clone()) } else { None }).unwrap_or_default();
            let (body, size) = form.open().map_err(|e| unreadable(&first, &e))?;
            (body, Some(size))
        }
    };
    if let Some(size) = size {
        build = build.header("Content-Length", size.to_string());
    }
    let (events, receiver) = sync_channel(64);
    let exchange = Exchange { events: receiver, agent: Some(agent.clone()), origin: key, finished: Default::default() };
    let job = build.body(size.map(|_| body)).map_err(invalid)?;
    std::thread::Builder::new()
        .name("vouy-http".into())
        .spawn(move || work(agent, job, host, events))
        .map_err(|e| ConnectError::Invalid(format!("Could not start a request: {e}.")))?;
    Ok(exchange)
}

fn unreadable(path: &Path, error: &std::io::Error) -> ConnectError {
    ConnectError::Invalid(format!("Could not read {}: {error}.", path.display()))
}

type Job = http::Request<Option<Box<dyn Read + Send>>>;

fn work(agent: ureq::Agent, job: Job, host: String, events: SyncSender<Event>) {
    let (parts, body) = job.into_parts();
    let answer = match body {
        None => agent.run(http::Request::from_parts(parts, ())),
        Some(body) => agent.run(http::Request::from_parts(parts, ureq::SendBody::from_owned_reader(body))),
    };
    let mut answer = match answer {
        Ok(answer) => answer,
        Err(e) => {
            let _ = events.send(Event::Failed(NetError::from(e, &host)));
            return;
        }
    };
    let headers = answer.headers().iter().map(|(k, v)| (k.as_str().to_owned(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
    if events.send(Event::Head(Head { status: answer.status().as_u16(), headers })).is_err() {
        return;
    }
    let mut reader = answer.body_mut().with_config().limit(u64::MAX).reader();
    let mut buffer = vec![0; 64 << 10];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => {
                drop(reader);
                drop(answer);
                let _ = events.send(Event::End);
                return;
            }
            Ok(n) => {
                if events.send(Event::Data(buffer[..n].to_vec())).is_err() {
                    return;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                let _ = events.send(Event::Failed(NetError::io(e, host)));
                return;
            }
        }
    }
}

/// Sends a request and collects the whole answer. `go` returns false to cancel.
pub(crate) fn fetch(who: &str, request: Request, go: &dyn Fn() -> bool) -> Result<Reply> {
    collect(who, request, go).map_err(|lost| lost.into_error(who))
}

/// Sends a request that starts paid work. It is sent once. When the answer gets lost, the message says that the work may run anyway.
pub(crate) fn create(who: &str, request: Request, go: &dyn Fn() -> bool) -> Result<Reply> {
    collect(who, request, go).map_err(|lost| match lost {
        Lost::Net(NetError::Timeout("sending" | "waiting for an answer") | NetError::Dropped(_)) => ConnectError::Unreachable {
            who: who.into(),
            reason: "the connection broke before the answer came. The job may run and cost credits all the same. Look at your account there before you send it again.".into(),
        },
        other => other.into_error(who),
    })
}

enum Lost {
    Net(NetError),
    Other(ConnectError),
}

impl Lost {
    fn into_error(self, who: &str) -> ConnectError {
        match self {
            Lost::Net(e) => e.into_error(who),
            Lost::Other(e) => e,
        }
    }
}

fn collect(who: &str, request: Request, go: &dyn Fn() -> bool) -> std::result::Result<Reply, Lost> {
    if !go() {
        return Err(Lost::Other(ConnectError::Cancelled));
    }
    let limit = request.limits.connect + request.limits.idle;
    let exchange = start(request).map_err(Lost::Other)?;
    let mut reply = Reply::default();
    let mut last = Instant::now();
    loop {
        match exchange.next(TICK) {
            Some(Event::Head(head)) => reply.head = head,
            Some(Event::Data(bytes)) => {
                if reply.body.len() + bytes.len() > MAX_REPLY {
                    return Err(Lost::Other(ConnectError::Remote { who: who.into(), reason: "the answer is too large.".into() }));
                }
                reply.body.extend_from_slice(&bytes);
            }
            Some(Event::End) => return Ok(reply),
            Some(Event::Failed(e)) => return Err(Lost::Net(e)),
            None => {
                if !go() {
                    return Err(Lost::Other(ConnectError::Cancelled));
                }
                if last.elapsed() > limit {
                    return Err(Lost::Net(NetError::Timeout("waiting for an answer")));
                }
                continue;
            }
        }
        last = Instant::now();
    }
}

/// Fetches and turns every error status into a clear message.
pub(crate) fn expect(who: &str, request: Request, go: &dyn Fn() -> bool) -> Result<Reply> {
    let reply = fetch(who, request, go)?;
    if reply.head.is_ok() { Ok(reply) } else { Err(refused(who, &reply)) }
}

/// Fetches and reads JSON.
pub(crate) fn expect_json(who: &str, request: Request, go: &dyn Fn() -> bool) -> Result<Value> {
    let reply = expect(who, request, go)?;
    reply.json().ok_or_else(|| ConnectError::Remote { who: who.into(), reason: "the answer could not be read. The address may be wrong.".into() })
}

/// What an error status means for the user.
pub(crate) fn refused(who: &str, reply: &Reply) -> ConnectError {
    let said = message_in(&reply.body);
    let with = |text: &str| if said.is_empty() { text.to_owned() } else { format!("{text} It said: {said}") };
    let who_text = who.to_owned();
    match reply.head.status {
        401 => ConnectError::Unauthorized { who: who_text },
        402 => ConnectError::Remote { who: who_text, reason: with("there is not enough credit on the account.") },
        403 => ConnectError::Remote { who: who_text, reason: with("this key or account may not do that.") },
        404 => ConnectError::Remote { who: who_text, reason: with("it was not found. Check the model name and the address.") },
        408 | 504 => ConnectError::Remote { who: who_text, reason: with("it took too long. Try again later.") },
        413 => ConnectError::Remote { who: who_text, reason: with("the file is too large for it.") },
        429 => {
            let wait = reply.head.header("retry-after").and_then(|v| v.trim().parse::<u64>().ok());
            let text = match wait {
                Some(s) => format!("there were too many requests, or the credit is used up. Try again in {s} seconds."),
                None => "there were too many requests, or the credit is used up. Try again later.".into(),
            };
            ConnectError::Remote { who: who_text, reason: with(&text) }
        }
        code @ 500..=599 => ConnectError::Remote { who: who_text, reason: with(&format!("it has a problem on its side (code {code}). Try again later.")) },
        code if said.is_empty() => ConnectError::Remote { who: who_text, reason: format!("it refused the request (code {code}).") },
        _ => ConnectError::Remote { who: who_text, reason: said },
    }
}

/// The human part of an error body, whatever shape the service uses.
pub(crate) fn message_in(body: &[u8]) -> String {
    let text = match serde_json::from_slice::<Value>(body) {
        Ok(value) => message_of(&value).unwrap_or_default(),
        Err(_) => {
            let text = String::from_utf8_lossy(&body[..body.len().min(4096)]).trim().to_owned();
            if text.starts_with('<') || text.contains('\u{fffd}') { String::new() } else { text }
        }
    };
    shorten(&redact(&text), MAX_ERROR_TEXT)
}

pub(crate) fn message_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Array(list) => {
            let parts: Vec<String> = list.iter().filter_map(message_of).take(4).collect();
            (!parts.is_empty()).then(|| parts.join("; "))
        }
        Value::Object(map) => {
            for key in
                ["message", "error", "detail", "msg", "errors", "error_message", "failure", "failure_reason", "reason", "description", "title", "name", "code"]
            {
                if let Some(text) = map.get(key).and_then(message_of) {
                    // Validation errors name the field in "loc".
                    if let Some(Value::Array(place)) = map.get("loc") {
                        let place: Vec<&str> = place.iter().filter_map(Value::as_str).filter(|p| *p != "body").collect();
                        if !place.is_empty() {
                            return Some(format!("{}: {text}", place.join(".")));
                        }
                    }
                    return Some(text);
                }
            }
            None
        }
        _ => None,
    }
}

pub(crate) fn shorten(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}...", &text[..at]),
        None => text,
    }
}

/// Downloads into `file`, through a partial file next to it, and returns the MIME type the server gave.
/// `auth` headers go only to the first host, never to one it redirects to.
pub(crate) fn download(who: &str, url: &str, auth: &[(String, String)], file: &Path, progress: &dyn Fn(Option<f64>) -> bool) -> Result<String> {
    let first = origin(url).map(|(o, _)| o).unwrap_or_default();
    let mut url = url.to_owned();
    for _ in 0..6 {
        let mut request = Request::get(url.clone());
        if origin(&url).is_some_and(|(o, _)| o == first) {
            request.headers.extend(auth.iter().cloned());
        }
        let exchange = start(request)?;
        let head = loop {
            match exchange.next(TICK) {
                Some(Event::Head(head)) => break head,
                Some(Event::Failed(e)) => return Err(e.into_error(who)),
                Some(_) => {}
                None if !progress(None) => return Err(ConnectError::Cancelled),
                None => {}
            }
        };
        if matches!(head.status, 301 | 302 | 303 | 307 | 308) {
            let next = join(&url, head.header("location").unwrap_or(""));
            if url.starts_with("https:") && !next.starts_with("https:") {
                return Err(ConnectError::Remote { who: who.into(), reason: "the download points to an address that is not secure.".into() });
            }
            url = next;
            continue;
        }
        if !head.is_ok() {
            let mut body = vec![];
            while let Some(Event::Data(bytes)) = exchange.next(Duration::from_secs(5)) {
                body.extend_from_slice(&bytes);
                if body.len() > 64 << 10 {
                    break;
                }
            }
            return Err(match head.status {
                401 | 403 | 404 | 410 => {
                    ConnectError::Remote { who: who.into(), reason: "the result can no longer be downloaded. Its address may have expired.".into() }
                }
                _ => refused(who, &Reply { head, body }),
            });
        }
        let total = head.header("content-length").and_then(|v| v.parse::<u64>().ok()).filter(|n| *n > 0);
        let kind = head.content_type();
        let partial = file.with_extension("part");
        let written = receive(who, &exchange, &partial, total, progress);
        if let Err(e) = written {
            let _ = std::fs::remove_file(&partial);
            return Err(e);
        }
        std::fs::rename(&partial, file).map_err(|e| unwritable(file, &e))?;
        return Ok(kind);
    }
    Err(ConnectError::Remote { who: who.into(), reason: "the download address goes in circles.".into() })
}

fn receive(who: &str, exchange: &Exchange, partial: &Path, total: Option<u64>, progress: &dyn Fn(Option<f64>) -> bool) -> Result<()> {
    let mut out = std::fs::File::create(partial).map_err(|e| unwritable(partial, &e))?;
    let mut done = 0u64;
    let mut told = Instant::now();
    loop {
        match exchange.next(TICK) {
            Some(Event::Data(bytes)) => {
                out.write_all(&bytes).map_err(|e| unwritable(partial, &e))?;
                done += bytes.len() as u64;
            }
            Some(Event::End) => break,
            Some(Event::Failed(e)) => return Err(e.into_error(who)),
            Some(Event::Head(_)) | None => {}
        }
        if told.elapsed() >= TICK {
            told = Instant::now();
            if !progress(total.map(|t| done as f64 / t as f64)) {
                return Err(ConnectError::Cancelled);
            }
        }
    }
    if done == 0 || total.is_some_and(|t| t != done) {
        return Err(ConnectError::Unreachable { who: who.into(), reason: "the download stopped before the end. Try again.".into() });
    }
    out.sync_all().map_err(|e| unwritable(partial, &e))
}

pub(crate) fn unwritable(path: &Path, error: &std::io::Error) -> ConnectError {
    ConnectError::Invalid(format!("Could not write {}: {error}.", path.display()))
}

/// Resolves a possibly relative address against another one.
pub(crate) fn join(base: &str, target: &str) -> String {
    if target.contains("://") {
        return target.to_owned();
    }
    let Some((scheme, rest)) = base.split_once("://") else { return target.to_owned() };
    if let Some(rest) = target.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let path = &rest[..end];
    let host = path.split('/').next().unwrap_or(path);
    if target.starts_with('/') {
        return format!("{scheme}://{host}{target}");
    }
    if target.is_empty() || target.starts_with('?') {
        return format!("{scheme}://{path}{target}");
    }
    let folder = path.rfind('/').map_or(path, |i| &path[..i]);
    format!("{scheme}://{folder}/{target}")
}

/// Percent encoding for one part of an address or form.
pub(crate) fn percent(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Percent encoding that keeps slashes, for model paths such as `owner/name`.
pub(crate) fn percent_path(text: &str) -> String {
    text.split('/').filter(|p| !p.is_empty() && *p != "." && *p != "..").map(percent).collect::<Vec<_>>().join("/")
}

pub(crate) fn unpercent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match bytes[i] {
            b'%' if i + 2 < bytes.len() && hex(bytes[i + 1]).is_some() && hex(bytes[i + 2]).is_some() => {
                out.push((hex(bytes[i + 1]).unwrap_or(0) * 16 + hex(bytes[i + 2]).unwrap_or(0)) as u8);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn random<const N: usize>() -> [u8; N] {
    use ring::rand::SecureRandom;
    let mut bytes = [0; N];
    ring::rand::SystemRandom::new().fill(&mut bytes).expect("the system gives random numbers");
    bytes
}

pub(crate) fn random_hex(bytes: usize) -> String {
    random::<32>()[..bytes.min(32)].iter().map(|b| format!("{b:02x}")).collect()
}

/// MIME type by extension, for the formats an editor handles.
pub(crate) fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "zip" => "application/zip",
        "json" => "application/json",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

pub(crate) fn extension_of(mime: &str) -> Option<&'static str> {
    Some(match mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "image/avif" => "avif",
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "application/zip" => "zip",
        "text/plain" => "txt",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(join("https://a.test/x/y?q", "z"), "https://a.test/x/z");
        assert_eq!(join("https://a.test/x/y", "/z?s=1"), "https://a.test/z?s=1");
        assert_eq!(join("https://a.test", "z"), "https://a.test/z");
        assert_eq!(join("https://a.test/x", "http://b.test/"), "http://b.test/");
        assert_eq!(origin("https://u:p@Host.Test:81/x"), Some(("https://host.test:81".into(), "host.test:81".into())));
        assert_eq!(origin("file:///etc/passwd"), None);
        assert_eq!(host_of("http://127.0.0.1:81/x"), "127.0.0.1");
        for yes in ["localhost", "127.0.0.1:80", "[::1]:80", "192.168.1.4", "10.0.0.1:1", "box.local"] {
            assert!(is_local(yes), "{yes}");
        }
        for no in ["example.com", "8.8.8.8", "localhost.example.com", "[2001:db8::1]:80"] {
            assert!(!is_local(no), "{no}");
        }
        assert_eq!(unpercent(&percent("a b/ü%&+")), "a b/ü%&+");
        assert_eq!(unpercent("100%"), "100%");
        assert_eq!(percent_path("/a/../b c/"), "a/b%20c");
    }

    #[test]
    fn error_bodies() {
        for (body, text) in [
            (r#"{"error":{"message":"No credit","type":"x"}}"#, "No credit"),
            (r#"{"detail":[{"loc":["body","duration"],"msg":"too long"}]}"#, "duration: too long"),
            (r#"{"name":"bad_request","errors":["prompt: missing"]}"#, "prompt: missing"),
            ("plain words", "plain words"),
            ("<html>no</html>", ""),
            (r#"{"error":"key sk-abcdefghijklmnopqrst is wrong"}"#, "key [hidden] is wrong"),
        ] {
            assert_eq!(message_in(body.as_bytes()), text);
        }
    }
}
