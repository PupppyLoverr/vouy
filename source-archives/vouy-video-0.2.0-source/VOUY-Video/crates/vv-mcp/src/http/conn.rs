//! One HTTP connection: reads requests, checks them and sends the answers.

use super::Shared;
use super::callers::Callers;
use super::guard::{self, Access};
use super::parse::{Head, Reader, Share, Trouble};
use super::sessions::{HttpSession, Inbox};
use super::stream::{Next, Stream};
use crate::core::{Caller, Ending, Flight, modern_caller, no_metadata, stated_version};
use crate::legacy::Session;
use crate::rpc::*;
use crate::state::random_id;
use crate::stdio::{empty_batch, run_batch};
use serde_json::{Map, Value};
use std::fmt::Write as _;
use std::io::Write;
use std::net::TcpStream;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// An answer that takes longer than this starts as an event stream, so that nothing on the way gives up.
const PLAIN_LIMIT: Duration = Duration::from_secs(1);
/// How often a waiting connection checks that its client is still there.
const CHECK: Duration = Duration::from_millis(100);
const RETRY_MS: u32 = 1000;

/// Whether the connection can take another request.
type Flow = ControlFlow<()>;

struct Conn<'a> {
    shared: &'a Arc<Shared>,
    id: u64,
    reader: Reader,
    /// Set for the current request.
    origin: Option<String>,
    /// What the token of the current request proved.
    key: Option<String>,
    http11: bool,
    close: bool,
}

/// Tells a client that all connections are taken.
pub fn refuse(socket: TcpStream) {
    let _ = socket.set_write_timeout(Some(Duration::from_millis(200)));
    let _ = (&socket).write_all(b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
}

pub fn serve(shared: &Arc<Shared>, id: u64, socket: TcpStream) {
    let _ = socket.set_nodelay(true);
    let _ = socket.set_write_timeout(Some(shared.limits.write_timeout));
    let mut conn = Conn { shared, id, reader: Reader::new(socket), origin: None, key: None, http11: true, close: false };
    while !shared.is_stopping() && conn.request().is_continue() {}
}

impl Conn<'_> {
    fn request(&mut self) -> Flow {
        let limits = &self.shared.limits;
        let (shared, id) = (self.shared, self.id);
        shared.mark(id, true, false);
        self.origin = None;
        self.close = false;
        let head = match self.reader.head(limits.idle_timeout, limits.read_timeout, || shared.mark(id, false, false)) {
            Ok(head) => head,
            Err(trouble) => return self.trouble(trouble),
        };
        self.http11 = head.http11;
        self.close = head.wants_close();
        if let Err((status, text)) = self.check(&head) {
            let challenge = [("WWW-Authenticate", "Bearer")];
            return self.reject(status, if status == 401 { &challenge } else { &[] }, text);
        }
        if head.method == "OPTIONS" {
            return self.preflight(&head);
        }
        let mut share = Share::new(shared.bodies.clone());
        let body = match self.reader.body(&head, limits.max_body, limits.read_timeout, &mut share) {
            Ok(body) => body,
            Err(trouble) => return self.trouble(trouble),
        };
        shared.mark(id, false, true);
        match head.method.as_str() {
            "POST" => self.post(&head, body),
            "GET" => self.get(&head),
            "DELETE" => self.delete(&head),
            _ => self.not_allowed(),
        }
    }

    /// Everything that can be judged without the body.
    fn check(&mut self, head: &Head) -> Result<(), (u16, &'static str)> {
        let options = &self.shared.options;
        self.key = None;
        if let Some(origin) = head.get("origin") {
            if !guard::origin_allowed(&origin, options) {
                return Err((403, "This origin may not use the server. Add it to the allowed origins if it should"));
            }
            self.origin = Some(origin);
        }
        match head.get("host") {
            Some(host) if guard::host_allowed(&host, options, self.shared.address) => {}
            Some(_) => return Err((403, "This host name may not use the server. Use 127.0.0.1 or localhost with the right port")),
            None if head.http11 => return Err((400, "The Host header is missing")),
            None => {}
        }
        if head.path.trim_end_matches('/') != options.path.trim_end_matches('/') {
            return Err((404, "There is nothing at this path"));
        }
        // Browsers send no token with a preflight request.
        if head.method != "OPTIONS" {
            match guard::access(head, options) {
                Access::Granted(key) => self.key = key,
                Access::Missing => return Err((401, "An access token is needed. Send it as Authorization: Bearer <token>")),
                Access::Wrong => return Err((401, "The access token is wrong")),
            }
        }
        if head.method == "POST" {
            let kind = head.get("content-type").unwrap_or_default();
            if !kind.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/json") {
                return Err((415, "The Content-Type must be application/json"));
            }
            if accepts(head) == (false, false) {
                return Err((406, "The Accept header must list application/json and text/event-stream"));
            }
        }
        Ok(())
    }

    fn flow(&self) -> Flow {
        if self.close { Flow::Break(()) } else { Flow::Continue(()) }
    }

    /// The first lines of a response, without the empty line.
    fn start(&self, status: u16, headers: &[(&str, &str)]) -> String {
        let reason = match status {
            200 => "OK",
            202 => "Accepted",
            204 => "No Content",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            406 => "Not Acceptable",
            408 => "Request Timeout",
            413 => "Content Too Large",
            415 => "Unsupported Media Type",
            431 => "Request Header Fields Too Large",
            501 => "Not Implemented",
            503 => "Service Unavailable",
            _ => "Error",
        };
        let mut out = format!("HTTP/1.1 {status} {reason}\r\n");
        for (name, value) in headers {
            let _ = write!(out, "{name}: {value}\r\n");
        }
        if let Some(origin) = &self.origin {
            let expose = "Mcp-Session-Id, MCP-Protocol-Version, WWW-Authenticate";
            let _ = write!(out, "Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Expose-Headers: {expose}\r\nVary: Origin\r\n");
        }
        if self.close {
            out.push_str("Connection: close\r\n");
        }
        out
    }

    fn respond(&mut self, status: u16, headers: &[(&str, &str)], kind: &str, body: &[u8]) -> Flow {
        let mut out = self.start(status, headers);
        if !kind.is_empty() {
            let _ = write!(out, "Content-Type: {kind}\r\n");
        }
        if status != 204 {
            let _ = write!(out, "Content-Length: {}\r\n", body.len());
        }
        out.push_str("\r\n");
        // One write, so that small answers travel in one packet.
        let mut bytes = out.into_bytes();
        bytes.extend_from_slice(body);
        match self.reader.socket.write_all(&bytes) {
            Ok(()) => self.flow(),
            Err(_) => Flow::Break(()),
        }
    }

    /// Refuses a request whose body was not read. The connection cannot go on after that.
    fn reject(&mut self, status: u16, headers: &[(&str, &str)], text: &str) -> Flow {
        self.close = true;
        let body = Fault::new(INVALID_REQUEST, text).message(None).to_string();
        let _ = self.respond(status, headers, "application/json", body.as_bytes());
        self.reader.drain();
        Flow::Break(())
    }

    fn trouble(&mut self, trouble: Trouble) -> Flow {
        match trouble {
            Trouble::Gone => Flow::Break(()),
            Trouble::Status(status, text) => self.reject(status, &[], text),
        }
    }

    fn json(&mut self, status: u16, message: &Value) -> Flow {
        self.respond(status, &[], "application/json", message.to_string().as_bytes())
    }

    fn fault(&mut self, status: u16, id: Option<&Value>, fault: &Fault) -> Flow {
        self.json(status, &fault.message(id))
    }

    fn accepted(&mut self) -> Flow {
        self.respond(202, &[], "", b"")
    }

    fn not_allowed(&mut self) -> Flow {
        let body = Fault::new(INVALID_REQUEST, "This method is not supported here. Send messages with POST").message(None).to_string();
        self.respond(405, &[("Allow", "POST, GET, DELETE, OPTIONS")], "application/json", body.as_bytes())
    }

    fn preflight(&mut self, head: &Head) -> Flow {
        const KNOWN: [&str; 9] =
            ["accept", "authorization", "content-type", "last-event-id", "mcp-method", "mcp-name", "mcp-protocol-version", "mcp-session-id", "cache-control"];
        let mut allowed = KNOWN.join(", ");
        let asked = head.get("access-control-request-headers").unwrap_or_default().to_ascii_lowercase();
        for name in asked.split(',').map(str::trim) {
            if name.starts_with("mcp-param-") && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) {
                let _ = write!(allowed, ", {name}");
            }
        }
        // A body here is unusual and not worth reading.
        self.close |= head.get("content-length").is_some_and(|l| l != "0") || head.get("transfer-encoding").is_some();
        let methods = "POST, GET, DELETE, OPTIONS";
        self.respond(
            204,
            &[("Allow", methods), ("Access-Control-Allow-Methods", methods), ("Access-Control-Allow-Headers", &allowed), ("Access-Control-Max-Age", "600")],
            "",
            b"",
        )
    }

    /// The session a request names. The error is a status and its text.
    fn session(&self, head: &Head) -> Result<Option<Arc<HttpSession>>, (u16, Fault)> {
        let Some(id) = head.get("mcp-session-id") else { return Ok(None) };
        match self.shared.sessions.find(&id) {
            Some(session) if session.session.key == self.key => Ok(Some(session)),
            Some(_) => Err((403, Fault::new(INVALID_REQUEST, "This session belongs to another access token. Send initialize to start your own"))),
            None => Err((404, Fault::new(INVALID_REQUEST, "This session has ended. Send initialize to start a new one"))),
        }
    }

    fn post(&mut self, head: &Head, body: Vec<u8>) -> Flow {
        let message: Value = match serde_json::from_slice(&body) {
            Ok(message) => message,
            Err(error) => return self.fault(400, None, &Fault::new(PARSE, format!("The body is not valid JSON: {error}"))),
        };
        drop(body);
        let version = head.get("mcp-protocol-version");
        let modern_header = version.as_deref().is_some_and(is_modern_or_later);
        if let Value::Array(batch) = message {
            return match self.session(head) {
                Ok(Some(session)) if !modern_header && session.session.version == Version::V2025_03 => self.batch(head, &session, batch),
                _ => self.fault(400, None, &Fault::new(INVALID_REQUEST, "Send one message per request. Batches ended with revision 2025-03-26")),
            };
        }
        let incoming = match classify(message) {
            Ok(incoming) => incoming,
            Err((id, fault)) => return self.fault(400, id.as_ref(), &fault),
        };
        if let Incoming::Request { id, method, params } = incoming {
            return match stated_version(&params) {
                Some(_) => self.modern(head, id, method, params),
                None => self.legacy(head, id, method, params),
            };
        }
        if let Some(fault) = version.as_deref().filter(|v| !modern_header && !is_legacy_http(v)).map(unknown_version) {
            return self.fault(400, None, &fault);
        }
        let session = if modern_header { None } else { self.session(head).transpose() };
        match (session, incoming) {
            (Some(Err((status, fault))), _) => self.fault(status, None, &fault),
            (session, Incoming::Notification { method, params }) => {
                if head.get("mcp-method").is_some_and(|given| given != method) {
                    return self.fault(400, None, &Fault::new(HEADER_MISMATCH, "The header Mcp-Method differs from the method in the body"));
                }
                if let (Some(Ok(session)), "notifications/cancelled") = (session, method.as_str()) {
                    session.session.flights.cancel(&params);
                }
                self.accepted()
            }
            (Some(Ok(session)), Incoming::Response { id, result }) => {
                session.session.reply(&id, result);
                self.accepted()
            }
            _ => self.fault(400, None, &Fault::new(INVALID_REQUEST, "A response needs the Mcp-Session-Id header of the session that asked")),
        }
    }

    fn modern(&mut self, head: &Head, id: Value, method: String, params: Map<String, Value>) -> Flow {
        let stated = stated_version(&params).and_then(Value::as_str).unwrap_or("");
        let checked = match stated {
            // The text of modern_caller explains a version that is not a string.
            "" => modern_caller(&params),
            _ => guard::check_version(head, stated).and_then(|()| modern_caller(&params)),
        };
        let caller = match checked.and_then(|c| guard::check_headers(head, &self.shared.core, &method, &params).map(|()| c)) {
            Ok(caller) => Caller { key: self.key.clone(), ..caller },
            Err(fault) => return self.fault(400, Some(&id), &fault),
        };
        let _visit = Callers::enter(self.shared, (caller.key.clone(), caller.client.clone()), method == "subscriptions/listen");
        let stream = Arc::new(Stream::new(String::new(), false));
        let output = stream.clone();
        let flight = Flight::new(id, Ending::Silent, Box::new(move |message, last| output.push(&message, last)));
        self.shared.track(&flight);
        self.shared.core.dispatch(flight.clone(), Arc::new(caller), method, params);
        self.answer(head, &stream, None, Some(&flight))
    }

    fn legacy(&mut self, head: &Head, id: Value, method: String, params: Map<String, Value>) -> Flow {
        match head.get("mcp-protocol-version") {
            Some(version) if is_modern_or_later(&version) => return self.fault(400, Some(&id), &no_metadata(&params)),
            Some(version) if !is_legacy_http(&version) => return self.fault(400, Some(&id), &unknown_version(&version)),
            _ => {}
        }
        if method == "initialize" {
            return self.initialize(head, &id, &params);
        }
        let session = match self.session(head) {
            Ok(Some(session)) => session,
            Ok(None) => return self.fault(400, Some(&id), &no_metadata(&params)),
            Err((status, fault)) => return self.fault(status, Some(&id), &fault),
        };
        let stream = session.stream();
        let (output, owner, own) = (stream.clone(), Arc::downgrade(&session.session), id.clone());
        let outlet = move |message: Value, last: bool| {
            if last && let Some(session) = owner.upgrade() {
                session.flights.remove(&own);
            }
            output.push(&message, last);
        };
        let flight = Flight::new(id, Ending::Answered, Box::new(outlet));
        if !session.session.flights.insert(&flight) {
            session.forget(&stream);
            return self.fault(400, Some(&flight.id), &id_in_use());
        }
        let listened = stream.clone();
        flight.watch(move || listened.unread());
        self.shared.core.dispatch(flight, session.session.caller(), method, params);
        self.answer(head, &stream, Some(&session), None)
    }

    fn initialize(&mut self, head: &Head, id: &Value, params: &Map<String, Value>) -> Flow {
        let inbox = Arc::new(Inbox::default());
        let output = inbox.clone();
        let opened = Session::open(&self.shared.core, params, Version::V2025_03, self.key.clone(), Box::new(move |message| output.send(&message)));
        let (session, result) = match opened {
            Ok(opened) => opened,
            Err(fault) => return self.fault(400, Some(id), &fault),
        };
        let session = Arc::new(HttpSession::new(random_id(), session, inbox, self.shared.core.host.clone()));
        let key = session.id.clone();
        let limits = &self.shared.limits;
        if !self.shared.sessions.add(session, limits.max_sessions, limits.session_timeout) {
            return self.fault(503, Some(id), &Fault::new(INTERNAL, "All sessions are in use. Close another client first"));
        }
        let message = response(id, result).to_string();
        let headers = [("Mcp-Session-Id", key.as_str())];
        match accepts(head) {
            (true, _) => self.respond(200, &headers, "application/json", message.as_bytes()),
            _ => self.respond(200, &headers, "text/event-stream", format!("data: {message}\n\n").as_bytes()),
        }
    }

    fn batch(&mut self, head: &Head, session: &Arc<HttpSession>, messages: Vec<Value>) -> Flow {
        if messages.is_empty() {
            return self.fault(400, None, &empty_batch());
        }
        let stream = session.stream();
        let output = stream.clone();
        let core = &self.shared.core;
        let expects = run_batch(
            messages,
            move |answers| output.push(&answers, true),
            |incoming, batch| match incoming {
                Incoming::Request { id, method, params } => {
                    let (output, owner, own) = (stream.clone(), Arc::downgrade(&session.session), id.clone());
                    let answers = batch.clone();
                    let outlet = move |message: Value, last: bool| {
                        if last {
                            if let Some(session) = owner.upgrade() {
                                session.flights.remove(&own);
                            }
                            answers.answer(message);
                        } else {
                            output.push(&message, false);
                        }
                    };
                    let flight = Flight::new(id, Ending::Answered, Box::new(outlet));
                    if session.session.flights.insert(&flight) {
                        core.dispatch(flight, session.session.caller(), method, params);
                    } else {
                        batch.answer(id_in_use().message(Some(&flight.id)));
                    }
                }
                Incoming::Notification { method, params } if method == "notifications/cancelled" => session.session.flights.cancel(&params),
                Incoming::Notification { .. } => {}
                Incoming::Response { id, result } => session.session.reply(&id, result),
            },
        );
        if expects {
            self.answer(head, &stream, Some(session), None)
        } else {
            session.forget(&stream);
            self.accepted()
        }
    }

    fn get(&mut self, head: &Head) -> Flow {
        if head.get("mcp-protocol-version").is_some_and(|v| is_modern_or_later(&v)) {
            return self.not_allowed();
        }
        if !accepts(head).1 {
            return self.fault(406, None, &Fault::new(INVALID_REQUEST, "The Accept header must list text/event-stream"));
        }
        let session = match self.session(head) {
            Ok(Some(session)) => session,
            Ok(None) => return self.fault(400, None, &Fault::new(INVALID_REQUEST, "The Mcp-Session-Id header is missing. Send initialize first")),
            Err((status, fault)) => return self.fault(status, None, &fault),
        };
        let resumed = head.get("last-event-id").and_then(|event| session.resume(&event));
        let (stream, seen) = resumed.unwrap_or_else(|| (session.inbox_stream(), 0));
        let reader = stream.attach();
        let flow = self.stream(&stream, reader, seen, Some(&session));
        stream.detach(reader);
        flow
    }

    fn delete(&mut self, head: &Head) -> Flow {
        if head.get("mcp-protocol-version").is_some_and(|v| is_modern_or_later(&v)) {
            return self.not_allowed();
        }
        match self.session(head) {
            Ok(Some(session)) => {
                self.shared.sessions.remove(&session.id);
                self.respond(204, &[], "", b"")
            }
            Ok(None) => self.fault(400, None, &Fault::new(INVALID_REQUEST, "The Mcp-Session-Id header is missing")),
            Err((status, fault)) => self.fault(status, None, &fault),
        }
    }

    /// Sends the answer of a request as plain JSON when it is ready soon, and as an event stream otherwise.
    fn answer(&mut self, head: &Head, stream: &Stream, session: Option<&HttpSession>, flight: Option<&Flight>) -> Flow {
        let reader = stream.attach();
        let (json, events) = accepts(head);
        let begun = Instant::now();
        let mut seen = 0;
        let flow = loop {
            let left = PLAIN_LIMIT.saturating_sub(begun.elapsed());
            match stream.next(reader, seen, if events { left.min(CHECK) } else { CHECK }) {
                Next::Event(_, event) if event.last && json => {
                    if let Some(session) = session {
                        session.forget(stream);
                    }
                    // To an older client, 404 would mean that its session has ended.
                    let status = if session.is_some() { 200 } else { status_of(event.code) };
                    break self.respond(status, &[], "application/json", event.text.as_bytes());
                }
                Next::Event(..) if events => break self.stream(stream, reader, seen, session),
                Next::Event(number, _) => seen = number,
                Next::Over => break self.respond(200, &[], "text/event-stream", b""),
                Next::Waiting if events && left.is_zero() => break self.stream(stream, reader, seen, session),
                Next::Waiting if self.reader.is_gone() => break Flow::Break(()),
                Next::Waiting => {}
            }
        };
        stream.detach(reader);
        // A modern client cancels by hanging up. After the last message this does nothing.
        if let Some(flight) = flight.filter(|_| flow.is_break()) {
            flight.cancel();
        }
        flow
    }

    /// Sends events from number `seen` on, until the last one.
    fn stream(&mut self, stream: &Stream, reader: u64, mut seen: u64, session: Option<&HttpSession>) -> Flow {
        let headers = [("Cache-Control", "no-cache"), ("X-Accel-Buffering", "no")];
        // Without chunks, the end of the connection is the end of the stream.
        self.close |= !self.http11;
        let mut out = self.start(200, &headers);
        out.push_str("Content-Type: text/event-stream\r\n");
        out.push_str(if self.http11 { "Transfer-Encoding: chunked\r\n\r\n" } else { "\r\n" });
        if session.is_some_and(|s| s.session.version >= Version::V2025_11) {
            out.push_str(&self.chunk(&format!("id: {}-{seen}\nretry: {RETRY_MS}\ndata: \n\n", stream.id)));
        }
        if self.reader.socket.write_all(out.as_bytes()).is_err() {
            return Flow::Break(());
        }
        let mut written = Instant::now();
        loop {
            let text = match stream.next(reader, seen, CHECK) {
                Next::Event(number, event) => {
                    seen = number;
                    let id = if session.is_some() { format!("id: {}-{number}\n", stream.id) } else { String::new() };
                    let mut text = self.chunk(&format!("{id}data: {}\n\n", event.text));
                    if event.last {
                        text.push_str(self.end());
                    }
                    if self.reader.socket.write_all(text.as_bytes()).is_err() {
                        return Flow::Break(());
                    }
                    if event.last {
                        return self.flow();
                    }
                    written = Instant::now();
                    continue;
                }
                Next::Over => {
                    let _ = self.reader.socket.write_all(self.end().as_bytes());
                    return self.flow();
                }
                Next::Waiting if self.reader.is_gone() => return Flow::Break(()),
                Next::Waiting if written.elapsed() < self.shared.limits.keep_alive => continue,
                Next::Waiting => self.chunk(": still here\n\n"),
            };
            if self.reader.socket.write_all(text.as_bytes()).is_err() {
                return Flow::Break(());
            }
            written = Instant::now();
        }
    }

    fn chunk(&self, text: &str) -> String {
        if self.http11 { format!("{:x}\r\n{text}\r\n", text.len()) } else { text.to_owned() }
    }

    fn end(&self) -> &'static str {
        if self.http11 { "0\r\n\r\n" } else { "" }
    }
}

/// Whether the client takes plain JSON and event streams.
fn accepts(head: &Head) -> (bool, bool) {
    let Some(accept) = head.get("accept").filter(|a| !a.trim().is_empty()) else { return (true, true) };
    let accept = accept.to_ascii_lowercase();
    let lists = |kinds: [&str; 3]| accept.split(',').any(|part| kinds.contains(&part.split(';').next().unwrap_or("").trim()));
    (lists(["application/json", "application/*", "*/*"]), lists(["text/event-stream", "text/*", "*/*"]))
}

fn status_of(code: Option<i64>) -> u16 {
    match code {
        Some(METHOD_NOT_FOUND) => 404,
        Some(HEADER_MISMATCH | MISSING_CAPABILITY | UNSUPPORTED_VERSION) => 400,
        _ => 200,
    }
}

/// Versions are dates, so later ones sort higher.
fn is_modern_or_later(version: &str) -> bool {
    version.len() == MODERN.len() && version.bytes().all(|b| b.is_ascii_digit() || b == b'-') && version >= MODERN
}

fn is_legacy_http(version: &str) -> bool {
    Version::legacy(version).is_some_and(|v| v >= Version::V2025_03)
}

fn unknown_version(version: &str) -> Fault {
    Fault::new(INVALID_REQUEST, format!("The MCP-Protocol-Version {} is not supported", clip(version, 60)))
}
