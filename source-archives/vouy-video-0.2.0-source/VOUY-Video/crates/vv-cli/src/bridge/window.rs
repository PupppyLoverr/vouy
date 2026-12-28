//! The way to the open window: one HTTP request for each message, and a stream that stays open, by which the window knows
//! that the agent is there.

use super::http::{Body, Head, events, header_text, read_head};
use super::{OWN, Router, Sent, VERSION, listens, lock, request_id};
use serde_json::{Value, json};
use std::io::{self, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vv_tools::Door;

/// How long the window may take to answer a greeting. Calls may take as long as they need.
const GREETING: Duration = Duration::from_secs(10);

pub struct Window {
    pub number: u64,
    pub door: Door,
    /// What this client shows at the door: the key of its agent, or the token of the door with a part of its own.
    bearer: String,
    /// The answer to `initialize`.
    pub hello: Mutex<Value>,
    /// Session of older protocol revisions, and the revision itself.
    pub session: Mutex<(Option<String>, Option<String>)>,
    /// Nothing is sent here any more.
    pub gone: AtomicBool,
    line: Mutex<Option<TcpStream>>,
    /// Held while a session is made.
    greeting: Mutex<()>,
}

/// Why a door did not open.
pub enum Shut {
    /// No editor is behind it.
    Nobody,
    /// Something is there, and it does not answer.
    Silent,
    /// The editor does not take this agent.
    Refused,
}

/// What came back for a request.
enum Back {
    Answered,
    Not(String),
    Unknown(String),
    /// The session ended before this request, which was not looked at.
    NoSession,
    Refused(String),
}

pub const NOT_KNOWN: &str = "The open window of V-O-U-Y VIDEO does not accept this agent. Its key was taken away or replaced. The person can connect it again, in the settings or with vouy-video connect.";
pub const SILENT: &str = "A window of V-O-U-Y VIDEO is open but does not answer. Try again in a moment.";

const CLOSED: &str = "the window closed";

/// The last word of a server that ends. It says nothing about the call.
fn stops(v: &Value) -> bool {
    v["error"]["data"]["stopping"] == true || v["error"]["message"] == "The server is stopping"
}

impl Window {
    pub fn enter(router: &Arc<Router>, number: u64, door: Door, bearer: String) -> Result<Arc<Window>, Shut> {
        let window = Arc::new(Window { number, door, bearer, hello: Mutex::default(), session: Mutex::default(), gone: AtomicBool::new(false), line: Mutex::default(), greeting: Mutex::default() });
        if lock(&router.client).hello.is_some() {
            window.greet(router, &None)?;
        } else {
            window.connect().map_err(|_| Shut::Nobody)?;
        }
        let (w, r) = (window.clone(), router.clone());
        std::thread::spawn(move || w.stay(&r));
        Ok(window)
    }

    /// Whether this window still takes calls. Another window that opens later does not take the agent away from this one.
    pub fn is_there(&self, door: Option<&Door>) -> bool {
        !self.gone.load(SeqCst) && (door == Some(&self.door) || self.connect().is_ok())
    }

    fn connect(&self) -> io::Result<TcpStream> {
        TcpStream::connect_timeout(&self.door.address, Duration::from_secs(2))
    }

    /// Makes a session, with what the client said before. Not when another thread made one in place of `old` already.
    pub fn greet(&self, router: &Router, old: &Option<String>) -> Result<(), Shut> {
        let _one = lock(&self.greeting);
        if old.is_some() && lock(&self.session).0 != *old {
            return Ok(());
        }
        *lock(&self.session) = (None, None);
        for message in router.greeting() {
            let done = self.greet_with(&message);
            if message["method"] == "initialize" {
                let answer = done?;
                lock(&self.session).1 = answer["result"]["protocolVersion"].as_str().map(String::from);
                *lock(&self.hello) = answer;
            }
        }
        Ok(())
    }

    fn greet_with(&self, message: &Value) -> Result<Value, Shut> {
        let ask = || -> io::Result<(Head, Vec<u8>)> {
            let mut s = self.connect()?;
            s.set_read_timeout(Some(GREETING))?;
            s.write_all(&self.request(message)?)?;
            let mut r = BufReader::new(s);
            let head = read_head(&mut r)?;
            let mut text = vec![];
            Body::new(r, &head).read_to_end(&mut text)?;
            Ok((head, text))
        };
        match ask() {
            Ok((head, _)) if matches!(head.status, 401 | 403) => Err(Shut::Refused),
            Ok((head, text)) => {
                if message["method"] == "initialize" {
                    lock(&self.session).0 = head.get("mcp-session-id");
                    // Some answers come as a stream of one event.
                    let mut found = serde_json::from_slice::<Value>(&text).ok();
                    if found.is_none() {
                        let _ = events(BufReader::new(&text[..]), &mut |v| {
                            found = Some(v);
                            Ok(())
                        });
                    }
                    return found.filter(|v| v["result"].is_object() || v["error"].is_object()).ok_or(Shut::Nobody);
                }
                Ok(Value::Null)
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => Err(Shut::Silent),
            Err(_) => Err(Shut::Nobody),
        }
    }

    fn head(&self, method: &str, extra: &[(&str, String)], length: Option<usize>) -> String {
        let (session, version) = lock(&self.session).clone();
        let mut h = format!("{method} {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n", self.door.path, self.door.address, self.bearer);
        let mut put = |k: &str, v: &str| h.push_str(&format!("{k}: {}\r\n", v.replace(['\r', '\n'], " ")));
        if let Some(s) = &session {
            put("Mcp-Session-Id", s);
        }
        if let Some(v) = version.filter(|_| !extra.iter().any(|e| e.0 == "MCP-Protocol-Version")) {
            put("MCP-Protocol-Version", &v);
        }
        extra.iter().for_each(|(k, v)| put(k, v));
        if let Some(n) = length {
            put("Content-Type", "application/json");
            put("Content-Length", &n.to_string());
        }
        h.push_str("\r\n");
        h
    }

    fn request(&self, message: &Value) -> io::Result<Vec<u8>> {
        let mut extra = vec![("Accept", "application/json, text/event-stream".to_string())];
        // The current revision has no sessions. Each request names its revision, method and target in headers.
        if let Some(v) = message["params"]["_meta"][VERSION].as_str() {
            extra.push(("MCP-Protocol-Version", v.into()));
            if let Some(m) = message["method"].as_str() {
                extra.push(("Mcp-Method", m.into()));
            }
            let p = &message["params"];
            if let Some(n) = p["name"].as_str().or(p["uri"].as_str()).or(p["taskId"].as_str()) {
                extra.push(("Mcp-Name", header_text(n)));
            }
        }
        let body = serde_json::to_vec(message)?;
        let mut all = self.head("POST", &extra, Some(body.len())).into_bytes();
        all.extend(body);
        Ok(all)
    }

    pub fn send(&self, router: &Router, message: &Value) -> Sent {
        for _ in 0..3 {
            let session = lock(&self.session).0.clone();
            match self.post(router, message) {
                Back::Answered => return Sent::Done,
                Back::Not(why) => return Sent::Not(why),
                // Nobody waits for the answer to a notification.
                Back::Unknown(why) => return if request_id(message).is_some() || message.is_array() { Sent::Unknown(why) } else { Sent::Done },
                Back::Refused(why) => {
                    router.explain(message, &why);
                    return Sent::Done;
                }
                Back::NoSession => match self.greet(router, &session) {
                    Ok(()) => {}
                    Err(Shut::Nobody) => return Sent::Not("it ended".into()),
                    Err(shut) => {
                        router.explain(message, if matches!(shut, Shut::Silent) { SILENT } else { NOT_KNOWN });
                        return Sent::Done;
                    }
                },
            }
        }
        Sent::Not("its sessions end at once".into())
    }

    /// Sends a message whose fate does not matter.
    pub fn tell(&self, message: &Value) {
        let _ = self.greet_with(message);
    }

    fn post(&self, router: &Router, message: &Value) -> Back {
        let not = |e: io::Error| Back::Not(e.to_string());
        let unknown = |e: io::Error| Back::Unknown(e.to_string());
        let (data, mut s) = match self.request(message).and_then(|r| Ok((r, self.connect()?))) {
            Ok(both) => both,
            Err(e) => return not(e),
        };
        if let Some(id) = request_id(message) {
            match (lock(&router.open).get_mut(&id), s.try_clone()) {
                (Some(open), Ok(socket)) => open.socket = Some(socket),
                (_, Err(e)) => return not(e),
                (None, _) => return Back::Answered,
            }
        }
        let written = s.write_all(&data);
        let mut r = BufReader::new(s);
        let head = match (read_head(&mut r), written) {
            (Ok(head), _) => head,
            // Half a request is not a request.
            (Err(_), Err(e)) => return not(e),
            (Err(e), Ok(())) => return unknown(e),
        };
        let mut body = Body::new(r, &head);
        let mut answered = false;
        if head.get("content-type").is_some_and(|t| t.starts_with("text/event-stream")) {
            let read = events(BufReader::new(body), &mut |v| {
                let last = v.get("method").is_none() && v["id"] == message["id"];
                // A server that ends also ends what listens to it. The client goes on listening on the next way.
                if stops(&v) || last && listens(message) && v["result"].is_object() {
                    return Err(io::Error::other(CLOSED));
                }
                answered |= last;
                router.from(self.number, v);
                Ok(())
            });
            return match read {
                _ if answered => Back::Answered,
                Ok(()) => Back::Unknown("the answer stopped halfway".into()),
                Err(e) => unknown(e),
            };
        }
        let mut text = vec![];
        if let Err(e) = body.read_to_end(&mut text) {
            return unknown(e);
        }
        match (head.status, serde_json::from_slice::<Value>(&text)) {
            (401 | 403, _) => Back::Refused(NOT_KNOWN.into()),
            (404, _) if lock(&self.session).0.is_some() => Back::NoSession,
            (_, Ok(v)) if stops(&v) => Back::Unknown(CLOSED.into()),
            (_, Ok(mut v)) if v.is_object() || v.is_array() => {
                // A fault in the request itself comes back without its number.
                if v["id"].is_null() && v.is_object() {
                    v["id"] = message["id"].clone();
                }
                router.from(self.number, v);
                Back::Answered
            }
            (200..=399, _) if request_id(message).is_none() => Back::Answered,
            (200..=399, _) => Back::Unknown("the answer was empty".into()),
            (status, _) => Back::Refused(format!("The open window did not take this call (status {status}).")),
        }
    }

    /// Keeps one stream open. It carries what the server says on its own, and it ends when this program does.
    fn stay(self: Arc<Self>, router: &Arc<Router>) {
        let over = || self.gone.load(SeqCst) || router.ended.load(SeqCst);
        while !over() {
            let session = lock(&self.session).0.clone();
            match self.stream(router) {
                Ok(404) if session.is_some() => drop(self.greet(router, &session)),
                Ok(_) => {}
                // The next call looks for another way.
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => self.gone.store(true, SeqCst),
                Err(_) => {}
            }
            for _ in 0..20 {
                if !over() {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }

    fn stream(&self, router: &Router) -> io::Result<u16> {
        let meta = lock(&router.client).meta.clone();
        let session = lock(&self.session).0.is_some();
        let data = match (session, meta) {
            (true, _) => self.head("GET", &[("Accept", "text/event-stream".into())], None).into_bytes(),
            (false, Some(meta)) => self.request(&json!({ "jsonrpc": "2.0", "id": format!("{OWN}here"), "method": "subscriptions/listen", "params": { "notifications": {}, "_meta": meta } }))?,
            (false, None) => return Ok(0),
        };
        let mut s = self.connect()?;
        *lock(&self.line) = Some(s.try_clone()?);
        if self.gone.load(SeqCst) {
            return Ok(0);
        }
        s.write_all(&data)?;
        let mut r = BufReader::new(s);
        let head = read_head(&mut r)?;
        if head.status == 200 && head.get("content-type").is_some_and(|t| t.starts_with("text/event-stream")) {
            events(BufReader::new(Body::new(r, &head)), &mut |v| {
                router.from(self.number, v);
                Ok(())
            })?;
        }
        Ok(head.status)
    }

    /// Nothing more goes this way.
    pub fn close(&self) {
        self.gone.store(true, SeqCst);
        if let Some(line) = lock(&self.line).take() {
            let _ = line.shutdown(Shutdown::Both);
        }
    }

    /// Says goodbye, at the end of the program.
    pub fn leave(&self) {
        self.close();
        if lock(&self.session).0.is_none() {
            return;
        }
        if let Ok(mut s) = TcpStream::connect_timeout(&self.door.address, Duration::from_secs(1)) {
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = s.write_all(self.head("DELETE", &[], None).as_bytes());
            let _ = s.read(&mut [0; 64]);
        }
    }
}
