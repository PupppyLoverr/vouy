//! MCP over HTTP: Streamable HTTP for the modern and the older revisions, and the oldest form with a separate event stream.

use super::link::{Clock, Fault, Hub, Link, Responder, Wait, answer, notification, outcome};
use super::oauth::Login;
use crate::net::{self, Event, Exchange, Head, Limits, Request};
use crate::sse;
use crate::{ConnectError, Result};
use base64::{Engine, prelude::BASE64_STANDARD};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MAX_MESSAGE: usize = 128 << 20;
const DAY: Duration = Duration::from_secs(24 * 3600);
/// How often a broken legacy stream is taken up again before giving up.
const RESUMES: usize = 20;

/// The address, the fixed headers and the sign-in, shared by all forms.
pub(crate) struct Place {
    pub who: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub login: Option<Login>,
    /// What the server last asked for when it refused the caller.
    pub challenge: Arc<Mutex<Option<String>>>,
}

impl Place {
    /// Sends a request with the sign-in of the user. A token that was refused is renewed once.
    fn open(&self, make: &dyn Fn() -> Request, clock: &mut Clock) -> std::result::Result<(Exchange, Head), Fault> {
        let mut renewed = false;
        loop {
            let mut request = make();
            let mut used = None;
            if let Some(login) = &self.login {
                used = login.token(&self.who)?;
                if let Some(token) = &used {
                    request = request.header("Authorization", format!("Bearer {token}"));
                }
            }
            for (name, value) in &self.headers {
                if used.is_none() || !name.eq_ignore_ascii_case("authorization") {
                    request = request.header(name, value.clone());
                }
            }
            let exchange = net::start(request)?;
            let head = wait_for_head(&self.who, &exchange, clock)?;
            if head.status == 401 && !renewed {
                renewed = true;
                if let (Some(login), Some(token)) = (&self.login, &used)
                    && login.renew(&self.who, token)?
                {
                    continue;
                }
            }
            if head.status == 401 || head.status == 403 {
                let header = head.header("www-authenticate").unwrap_or("").to_owned();
                if head.status == 403 && !header.contains("insufficient_scope") {
                    let body = read_all(&exchange, clock)?;
                    return Err(refused(403, &body));
                }
                *self.challenge.lock() = Some(header.clone());
                return Err(Fault::Auth { header });
            }
            return Ok((exchange, head));
        }
    }
}

fn wait_for_head(who: &str, exchange: &Exchange, clock: &mut Clock) -> std::result::Result<Head, Fault> {
    loop {
        match exchange.next(net::TICK) {
            Some(Event::Head(head)) => {
                clock.heard();
                return Ok(head);
            }
            Some(Event::Failed(e)) => return Err(Fault::Other(e.into_error(who))),
            Some(_) => {}
            None => clock.tick()?,
        }
    }
}

fn read_all(exchange: &Exchange, clock: &mut Clock) -> std::result::Result<Vec<u8>, Fault> {
    let mut body = vec![];
    loop {
        match exchange.next(net::TICK) {
            Some(Event::Data(bytes)) => {
                clock.heard();
                clock.tick()?;
                body.extend_from_slice(&bytes);
                check_size(body.len())?;
            }
            Some(Event::End) => return Ok(body),
            Some(Event::Failed(_)) => return Err(Fault::Broken),
            Some(Event::Head(_)) => {}
            None => clock.tick()?,
        }
    }
}

fn check_size(bytes: usize) -> std::result::Result<(), Fault> {
    if bytes > MAX_MESSAGE { Err(Fault::Other(ConnectError::Invalid("The answer of the server is too large.".into()))) } else { Ok(()) }
}

/// Turns an answer with an error status into a fault. The JSON-RPC body counts first, whatever the status is.
fn refused(status: u16, body: &[u8]) -> Fault {
    if let Ok(message) = serde_json::from_slice::<Value>(body)
        && message.get("error").is_some_and(|e| e["code"].is_i64())
        && let Err(fault) = outcome(&message, status)
    {
        return fault;
    }
    Fault::Status { status, message: net::message_in(body) }
}

/// What later requests must carry, once the handshake decided it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Session {
    pub modern: bool,
    pub version: Option<String>,
    pub id: Option<String>,
}

pub(crate) struct Streamable {
    place: Arc<Place>,
    session: Mutex<Session>,
    respond: Responder,
    tools_changed: Arc<AtomicBool>,
    ended: Mutex<Option<String>>,
}

impl Streamable {
    pub fn new(place: Arc<Place>, respond: Responder, tools_changed: Arc<AtomicBool>) -> Self {
        Streamable { place, session: Default::default(), respond, tools_changed, ended: Default::default() }
    }

    pub fn session(&self) -> &Mutex<Session> {
        &self.session
    }

    /// After a new handshake the connection counts as up again.
    pub fn revive(&self) {
        *self.ended.lock() = None;
    }

    fn post(&self, message: &Value, idle: Duration) -> Request {
        let session = self.session.lock().clone();
        let mut request = Request::post(&self.place.url).json(message).header("Accept", "application/json, text/event-stream");
        // The waiting loop keeps the time. This limit only ends a connection that hangs.
        request.limits = Limits { idle: idle + Duration::from_secs(30), ..Limits::default() };
        for (name, value) in standard_headers(&session, message) {
            request = request.header(name, value);
        }
        request
    }

    /// Reads one stream until the answer to `id` comes. None means that the stream ended without it.
    fn follow(&self, exchange: &Exchange, id: u64, clock: &mut Clock, reader: &mut sse::Reader, wait: &Wait) -> std::result::Result<Option<Value>, Fault> {
        loop {
            match exchange.next(net::TICK) {
                Some(Event::Data(bytes)) => {
                    clock.heard();
                    clock.tick()?;
                    for event in reader.push(&bytes) {
                        let Ok(message) = serde_json::from_str::<Value>(&event.data) else { continue };
                        if let Some(result) = self.take(message, id, clock, wait) {
                            return result.map(Some);
                        }
                    }
                    check_size(reader.held())?;
                }
                Some(Event::End | Event::Failed(_)) => return Ok(None),
                Some(Event::Head(_)) => {}
                None => clock.tick()?,
            }
        }
    }

    /// Handles one message. Returns the outcome when it answers `id`.
    fn take(&self, message: Value, id: u64, clock: &mut Clock, wait: &Wait) -> Option<std::result::Result<Value, Fault>> {
        if let Value::Array(batch) = message {
            return batch.into_iter().find_map(|m| self.take(m, id, clock, wait));
        }
        match (message["method"].as_str(), message.get("id")) {
            (None, Some(got)) if got.as_u64() == Some(id) => Some(outcome(&message, 200)),
            (Some("notifications/progress"), None) => clock.progress(&message["params"]).err().map(Err),
            (Some("notifications/tools/list_changed"), None) => {
                self.tools_changed.store(true, Ordering::SeqCst);
                None
            }
            (Some(method), Some(server_id)) => {
                let reply = answer(&self.respond, server_id.clone(), method, &message["params"]);
                clock.heard();
                self.send(&reply, wait).err().map(Err)
            }
            _ => None,
        }
    }

    /// Sends a message that has no answer of its own.
    fn send(&self, message: &Value, wait: &Wait) -> std::result::Result<(), Fault> {
        let mut clock = Clock::new(wait);
        let (exchange, head) = self.place.open(&|| self.post(message, wait.idle), &mut clock)?;
        let body = read_all(&exchange, &mut clock)?;
        if head.is_ok() { Ok(()) } else { Err(refused(head.status, &body)) }
    }

    fn try_request(&self, id: u64, message: &Value, wait: &Wait) -> std::result::Result<Value, Fault> {
        let mut clock = Clock::new(wait);
        let (exchange, head) = self.place.open(&|| self.post(message, wait.idle), &mut clock)?;
        let had_session = self.session.lock().id.is_some();
        if head.status == 404 && had_session {
            return Err(Fault::SessionGone);
        }
        if !head.is_ok() {
            let body = read_all(&exchange, &mut clock)?;
            return Err(refused(head.status, &body));
        }
        if message["method"] == "initialize"
            && let Some(session) = head.header("mcp-session-id")
        {
            self.session.lock().id = Some(session.to_owned());
        }
        if head.content_type() != "text/event-stream" {
            let body = read_all(&exchange, &mut clock)?;
            let answer: Value = serde_json::from_slice(&body).map_err(|_| Fault::Status { status: 404, message: String::new() })?;
            return self.take(answer, id, &mut clock, wait).unwrap_or(Err(Fault::Broken));
        }
        let mut reader = sse::Reader::default();
        if let Some(answer) = self.follow(&exchange, id, &mut clock, &mut reader, wait)? {
            return Ok(answer);
        }
        drop(exchange);
        self.resume(id, &mut clock, reader, wait)
    }

    /// Older servers may close a stream and let the client take it up again. The modern form has no such thing.
    fn resume(&self, id: u64, clock: &mut Clock, mut reader: sse::Reader, wait: &Wait) -> std::result::Result<Value, Fault> {
        for _ in 0..RESUMES {
            let session = self.session.lock().clone();
            let Some(last) = reader.last_id.clone().filter(|_| !session.modern) else { break };
            let pause = Instant::now() + Duration::from_millis(reader.retry.unwrap_or(1000).min(30_000));
            while Instant::now() < pause {
                std::thread::sleep(net::TICK.min(pause - Instant::now()));
                clock.tick()?;
            }
            let make = || {
                let mut request = Request::get(&self.place.url).header("Accept", "text/event-stream").header("Last-Event-ID", last.clone()).idle(wait.idle);
                for (name, value) in standard_headers(&session, &Value::Null) {
                    request = request.header(name, value);
                }
                request
            };
            let (exchange, head) = self.place.open(&make, clock)?;
            if !head.is_ok() || head.content_type() != "text/event-stream" {
                break;
            }
            let mut next = reader.after_break();
            if let Some(answer) = self.follow(&exchange, id, clock, &mut next, wait)? {
                return Ok(answer);
            }
            reader = next;
        }
        Err(Fault::Broken)
    }
}

impl Link for Streamable {
    fn request(&self, id: u64, method: &str, message: &Value, wait: &Wait) -> std::result::Result<Value, Fault> {
        let result = self.try_request(id, message, wait);
        let stopped = matches!(result, Err(Fault::Timeout | Fault::Other(ConnectError::Cancelled)));
        // In the modern form closing the stream is the cancellation. Older servers need to be told.
        if stopped && method != "initialize" && !self.session.lock().modern {
            let brief = Wait { progress: &|_, _| true, idle: Duration::from_secs(3), hard: Duration::from_secs(3) };
            let _ = self.send(&notification("notifications/cancelled", json!({"requestId": id, "reason": "Cancelled"})), &brief);
        }
        if matches!(result, Err(Fault::SessionGone)) {
            self.ended.lock().get_or_insert_with(|| "The session ended.".into());
        }
        result
    }

    fn notify(&self, message: &Value) -> std::result::Result<(), Fault> {
        self.send(message, &Wait { progress: &|_, _| true, idle: Duration::from_secs(20), hard: Duration::from_secs(20) })
    }

    fn ended(&self) -> Option<String> {
        self.ended.lock().clone()
    }

    fn close(&self) {
        let mut session = self.session.lock().clone();
        let Some(id) = session.id.take().filter(|_| !session.modern) else { return };
        self.session.lock().id = None;
        session.id = Some(id);
        let make = || {
            let mut request = Request::new("DELETE", &self.place.url).idle(Duration::from_secs(3));
            for (name, value) in standard_headers(&session, &Value::Null) {
                request = request.header(name, value);
            }
            request
        };
        let brief = Wait { progress: &|_, _| true, idle: Duration::from_secs(3), hard: Duration::from_secs(3) };
        let _ = self.place.open(&make, &mut Clock::new(&brief));
    }
}

/// Headers that repeat parts of the message, as the revision in use wants them.
fn standard_headers(session: &Session, message: &Value) -> Vec<(&'static str, String)> {
    let mut headers = vec![];
    let version = message["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
    if let Some(version) = version {
        headers.push(("MCP-Protocol-Version", version.to_owned()));
        let method = message["method"].as_str().unwrap_or("");
        headers.push(("Mcp-Method", method.to_owned()));
        let params = &message["params"];
        let name = match method {
            "tools/call" | "prompts/get" => params["name"].as_str(),
            "resources/read" => params["uri"].as_str(),
            m if m.starts_with("tasks/") => params["taskId"].as_str(),
            _ => None,
        };
        if let Some(name) = name {
            headers.push(("Mcp-Name", safe_value(name)));
        }
    } else if message["method"] != "initialize" {
        if let Some(version) = &session.version {
            headers.push(("MCP-Protocol-Version", version.clone()));
        }
        if let Some(id) = &session.id {
            headers.push(("MCP-Session-Id", id.clone()));
        }
    }
    headers
}

/// A header value, in base64 when it has characters that headers cannot carry.
pub(crate) fn safe_value(value: &str) -> String {
    let plain = value.bytes().all(|b| (0x20..0x7f).contains(&b)) && value.trim() == value && !(value.starts_with("=?base64?") && value.ends_with("?="));
    if plain { value.to_owned() } else { format!("=?base64?{}?=", BASE64_STANDARD.encode(value)) }
}

/// Headers, each with the path of the argument that goes into it.
pub(crate) type HeaderPaths = Vec<(String, Vec<String>)>;

/// Finds the arguments that a tool wants repeated as headers. Err says which rule was broken.
pub(crate) fn header_arguments(schema: &Value) -> std::result::Result<HeaderPaths, String> {
    fn walk(schema: &Value, path: &mut Vec<String>, reachable: bool, found: &mut HeaderPaths) -> std::result::Result<(), String> {
        match schema {
            Value::Object(map) => {
                if let Some(name) = map.get("x-mcp-header").filter(|_| !path.is_empty() || !reachable) {
                    let name = name.as_str().filter(|n| !n.is_empty() && n.bytes().all(token_byte)).ok_or("a header name is not valid")?;
                    if !reachable {
                        return Err(format!("the header {name} is not on a plain property"));
                    }
                    if !matches!(map.get("type").and_then(Value::as_str), Some("string" | "integer" | "boolean")) {
                        return Err(format!("the header {name} is on a property of the wrong type"));
                    }
                    if found.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
                        return Err(format!("the header {name} is used twice"));
                    }
                    found.push((name.to_owned(), path.clone()));
                }
                for (key, value) in map {
                    if key == "properties" && value.is_object() {
                        for (name, property) in value.as_object().into_iter().flatten() {
                            path.push(name.clone());
                            walk(property, path, reachable, found)?;
                            path.pop();
                        }
                    } else if !matches!(key.as_str(), "x-mcp-header" | "default" | "const" | "enum" | "examples") {
                        walk(value, path, false, found)?;
                    }
                }
                Ok(())
            }
            Value::Array(list) => list.iter().try_for_each(|v| walk(v, path, false, found)),
            _ => Ok(()),
        }
    }
    let mut found = vec![];
    walk(schema, &mut vec![], true, &mut found)?;
    Ok(found)
}

fn token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

/// The `Mcp-Param-*` headers for a call.
pub(crate) fn parameter_headers(wanted: &[(String, Vec<String>)], arguments: &Value) -> Vec<(String, String)> {
    let value = |path: &[String]| {
        let value = path.iter().try_fold(arguments, |v, key| v.get(key))?;
        match value {
            Value::String(s) => Some(safe_value(s)),
            Value::Bool(b) => Some(b.to_string()),
            Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)).map(|n| n.to_string()),
            _ => None,
        }
    };
    wanted.iter().filter_map(|(name, path)| Some((format!("Mcp-Param-{name}"), value(path)?))).collect()
}

/// A `Place` with more headers for one call.
impl Streamable {
    pub fn with_headers(&self, more: Vec<(String, String)>) -> Streamable {
        let mut headers = self.place.headers.clone();
        headers.extend(more);
        let old = &self.place;
        let place = Place { who: old.who.clone(), url: old.url.clone(), headers, login: old.login.clone(), challenge: old.challenge.clone() };
        Streamable {
            place: Arc::new(place),
            session: Mutex::new(self.session.lock().clone()),
            respond: self.respond.clone(),
            tools_changed: self.tools_changed.clone(),
            ended: Default::default(),
        }
    }
}

/// The 2024-11-05 form: one stream for everything the server says, and a second address for everything the client says.
pub(crate) struct OldStream {
    place: Arc<Place>,
    hub: Arc<Hub>,
    post_to: String,
    stop: Arc<AtomicBool>,
}

impl OldStream {
    pub fn open(place: Arc<Place>, respond: Responder, tools_changed: Arc<AtomicBool>, wait: &Wait) -> std::result::Result<OldStream, Fault> {
        let mut clock = Clock::new(wait);
        let make = || {
            let mut request = Request::get(&place.url).header("Accept", "text/event-stream");
            request.limits.idle = DAY;
            request
        };
        let (exchange, head) = place.open(&make, &mut clock)?;
        if !head.is_ok() || head.content_type() != "text/event-stream" {
            return Err(Fault::Status { status: if head.is_ok() { 404 } else { head.status }, message: String::new() });
        }
        let mut reader = sse::Reader::default();
        let mut early = vec![];
        let target = loop {
            match exchange.next(net::TICK) {
                Some(Event::Data(bytes)) => {
                    let mut events = reader.push(&bytes).into_iter();
                    if let Some(event) = events.find(|e| e.name == "endpoint") {
                        early.extend(events);
                        break event.data;
                    }
                    check_size(reader.held())?;
                    clock.tick()?;
                }
                Some(Event::End | Event::Failed(_)) => return Err(Fault::Status { status: 404, message: String::new() }),
                Some(Event::Head(_)) => {}
                None => clock.tick()?,
            }
        };
        let post_to = net::join(&place.url, target.trim());
        // The keys of the user go with every message, so the server may not send them somewhere else.
        if net::origin(&post_to).map(|o| o.0) != net::origin(&place.url).map(|o| o.0) {
            return Err(Fault::Other(ConnectError::Invalid("The server names an address on another host for messages. That is not allowed.".into())));
        }
        let hub = Arc::new(Hub::new(respond, tools_changed));
        let stop = Arc::new(AtomicBool::new(false));
        let link = OldStream { place, hub, post_to, stop };
        link.listen(exchange, reader, early);
        Ok(link)
    }

    fn listen(&self, exchange: Exchange, mut reader: sse::Reader, early: Vec<sse::SseEvent>) {
        let (hub, stop, place, post_to) = (self.hub.clone(), self.stop.clone(), self.place.clone(), self.post_to.clone());
        std::thread::spawn(move || {
            let reply: Arc<dyn Fn(Value) + Send + Sync> = Arc::new(move |v| {
                let _ = post(&place, &post_to, &v, Duration::from_secs(20));
            });
            let take = |events: Vec<sse::SseEvent>| {
                for event in events {
                    if let Ok(message) = serde_json::from_str(&event.data) {
                        hub.take(message, &reply);
                    }
                }
            };
            take(early);
            while !stop.load(Ordering::SeqCst) {
                match exchange.next(net::TICK) {
                    Some(Event::Data(bytes)) if check_size(reader.held()).is_ok() => take(reader.push(&bytes)),
                    Some(Event::Data(_) | Event::End | Event::Failed(_)) => break,
                    _ => {}
                }
            }
            hub.end("The connection was closed.".into());
        });
    }
}

fn post(place: &Place, to: &str, message: &Value, limit: Duration) -> std::result::Result<(), Fault> {
    let wait = Wait { progress: &|_, _| true, idle: limit, hard: limit };
    let mut clock = Clock::new(&wait);
    let (exchange, head) = place.open(&|| Request::post(to).json(message).idle(limit), &mut clock)?;
    let body = read_all(&exchange, &mut clock)?;
    if head.is_ok() { Ok(()) } else { Err(refused(head.status, &body)) }
}

impl Link for OldStream {
    fn request(&self, id: u64, _method: &str, message: &Value, wait: &Wait) -> std::result::Result<Value, Fault> {
        let receiver = self.hub.expect(id);
        if let Err(e) = post(&self.place, &self.post_to, message, Duration::from_secs(30)) {
            self.hub.forget(id);
            return Err(e);
        }
        let result = self.hub.wait(id, &receiver, wait);
        if matches!(result, Err(Fault::Timeout | Fault::Other(ConnectError::Cancelled))) {
            let _ = post(&self.place, &self.post_to, &notification("notifications/cancelled", json!({"requestId": id})), Duration::from_secs(3));
        }
        if let Err(Fault::Exited(_)) = result { Err(Fault::Broken) } else { result }
    }

    fn notify(&self, message: &Value) -> std::result::Result<(), Fault> {
        post(&self.place, &self.post_to, message, Duration::from_secs(20))
    }

    fn ended(&self) -> Option<String> {
        self.hub.ended()
    }

    fn close(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for OldStream {
    fn drop(&mut self) {
        self.close();
    }
}

/// Plain HTTP is only for this computer and the local network, since anyone in between could read the keys.
pub(crate) fn check_address(url: &str) -> Result<()> {
    let (origin, host) = net::origin(url).ok_or_else(|| ConnectError::Invalid("The address must start with https:// or http://.".into()))?;
    if origin.starts_with("http://") && !net::is_local(&host) {
        return Err(ConnectError::Invalid(format!("{host} uses http:// without encryption. Use an https:// address.")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_values() {
        for (from, to) in [
            ("us-west1", "us-west1"),
            ("Hello, 世界", "=?base64?SGVsbG8sIOS4lueVjA==?="),
            (" padded ", "=?base64?IHBhZGRlZCA=?="),
            ("line1\nline2", "=?base64?bGluZTEKbGluZTI=?="),
            ("=?base64?literal?=", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ] {
            assert_eq!(safe_value(from), to);
        }
    }

    #[test]
    fn arguments_as_headers() {
        let schema = json!({"type": "object", "properties": {
            "region": {"type": "string", "x-mcp-header": "Region"},
            "deep": {"type": "object", "properties": {"n": {"type": "integer", "x-mcp-header": "Count"}}},
            "x-mcp-header": {"type": "string"},
            "other": {"type": "string"}
        }});
        let wanted = header_arguments(&schema).unwrap();
        assert_eq!(wanted.len(), 2);
        let headers = parameter_headers(&wanted, &json!({"region": "é", "deep": {"n": 4.0}}));
        assert!(headers.contains(&("Mcp-Param-Region".into(), "=?base64?w6k=?=".into())));
        assert!(headers.contains(&("Mcp-Param-Count".into(), "4".into())));
        assert!(parameter_headers(&wanted, &json!({"region": null})).is_empty());
        for bad in [
            json!({"properties": {"a": {"type": "number", "x-mcp-header": "A"}}}),
            json!({"properties": {"a": {"type": "string", "x-mcp-header": ""}}}),
            json!({"properties": {"a": {"type": "string", "x-mcp-header": "A b"}}}),
            json!({"properties": {"a": {"type": "string", "x-mcp-header": "A"}, "b": {"type": "string", "x-mcp-header": "a"}}}),
            json!({"properties": {"a": {"type": "array", "items": {"type": "string", "x-mcp-header": "A"}}}}),
            json!({"anyOf": [{"properties": {"a": {"type": "string", "x-mcp-header": "A"}}}]}),
        ] {
            assert!(header_arguments(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn plain_http_only_nearby() {
        assert!(check_address("https://mcp.example.com/mcp").is_ok());
        assert!(check_address("http://127.0.0.1:9/mcp").is_ok());
        assert!(check_address("http://mcp.example.com/mcp").is_err());
        assert!(check_address("ftp://x").is_err());
    }
}
