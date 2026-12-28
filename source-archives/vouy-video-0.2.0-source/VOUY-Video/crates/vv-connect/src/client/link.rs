//! What both transports share: JSON-RPC messages, matching answers to requests, and waiting with a time limit.

use crate::net::TICK;
use crate::{ConnectError, redact::redact};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// Why a request did not give a result.
#[derive(Clone, Debug)]
pub(crate) enum Fault {
    /// A JSON-RPC error, with the HTTP status when there was one.
    Rpc {
        code: i64,
        message: String,
        data: Value,
        status: u16,
    },
    /// An HTTP error without a JSON-RPC body.
    Status {
        status: u16,
        message: String,
    },
    /// 401, or 403 because the sign-in covers too little. Holds the `WWW-Authenticate` header.
    Auth {
        header: String,
    },
    /// The legacy session is gone and a new handshake is needed.
    SessionGone,
    /// The program ended. Holds its last messages.
    Exited(String),
    /// The connection broke before the answer, so it is not known whether the request was carried out.
    Broken,
    Timeout,
    Other(ConnectError),
}

impl From<ConnectError> for Fault {
    fn from(e: ConnectError) -> Self {
        Fault::Other(e)
    }
}

impl Fault {
    pub fn into_error(self, who: &str) -> ConnectError {
        let remote = |reason: String| ConnectError::Remote { who: who.to_owned(), reason: redact(&reason) };
        let unreachable = |reason: String| ConnectError::Unreachable { who: who.to_owned(), reason: redact(&reason) };
        match self {
            Fault::Rpc { message, code, .. } if message.trim().is_empty() => remote(format!("error code {code}.")),
            Fault::Rpc { message, .. } => remote(crate::net::shorten(&message, 600)),
            Fault::Status { status: 404, .. } => unreachable("there is no MCP server at this address. Check the address.".into()),
            Fault::Status { status, .. } if status >= 500 => unreachable(format!("it has a problem on its side (code {status}). Try again later.")),
            Fault::Status { status: 429, .. } => unreachable("there were too many requests. Try again later.".into()),
            Fault::Status { status: 403, message } if message.is_empty() => remote("your account or key may not do this.".into()),
            Fault::Status { status, message } if message.is_empty() => remote(format!("it refused the request (code {status}).")),
            Fault::Status { message, .. } => remote(message),
            Fault::Auth { .. } => ConnectError::Unauthorized { who: who.to_owned() },
            Fault::SessionGone => unreachable("the session ended. Connect again.".into()),
            Fault::Exited(said) if said.is_empty() => unreachable("the program stopped without a message.".into()),
            Fault::Exited(said) => unreachable(format!("the program stopped. Its last message was: {said}")),
            Fault::Broken => {
                unreachable("the connection broke before the answer came. The action may still have been carried out, so check before you repeat it.".into())
            }
            Fault::Timeout => unreachable("it did not answer in time.".into()),
            Fault::Other(e) => e,
        }
    }
}

/// Answers a request that the server sends to the client.
pub(crate) type Responder = Arc<dyn Fn(&str, &Value) -> Result<Value, (i64, String)> + Send + Sync>;

/// Answers a request of the other side. None says that there is no such method.
pub(crate) type Reply = Box<dyn FnOnce(Option<Value>) + Send>;
/// Takes everything the other side says on its own, in order, when it speaks JSON-RPC but not MCP.
pub(crate) type Other = Arc<dyn Fn(&str, &Value, Option<Reply>) + Send + Sync>;

/// How a single request waits.
pub(crate) struct Wait<'a> {
    /// Fraction from 0 to 1 and a message. Returns false to cancel.
    pub progress: &'a dyn Fn(f64, &str) -> bool,
    /// Longest silence. A progress message starts it again.
    pub idle: Duration,
    /// Longest time in all.
    pub hard: Duration,
}

pub(crate) trait Link: Send + Sync {
    /// Sends one request and returns its `result`.
    fn request(&self, id: u64, method: &str, message: &Value, wait: &Wait) -> Result<Value, Fault>;
    fn notify(&self, message: &Value) -> Result<(), Fault>;
    /// The reason, when the connection has ended.
    fn ended(&self) -> Option<String>;
    /// Ends the connection and waits for it.
    fn close(&self);
}

pub(crate) fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

pub(crate) fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

pub(crate) fn token(id: u64) -> String {
    format!("vouy-{id}")
}

/// Splits a JSON-RPC answer into result and fault.
pub(crate) fn outcome(message: &Value, status: u16) -> Result<Value, Fault> {
    if let Some(error) = message.get("error") {
        return Err(Fault::Rpc {
            code: error["code"].as_i64().unwrap_or(0),
            message: error["message"].as_str().unwrap_or("").to_owned(),
            data: error.get("data").cloned().unwrap_or(Value::Null),
            status,
        });
    }
    message.get("result").cloned().ok_or_else(|| Fault::Other(ConnectError::Invalid("The server sent an answer without a result.".into())))
}

/// Keeps track of time and progress for one waiting request.
pub(crate) struct Clock<'a> {
    wait: &'a Wait<'a>,
    started: Instant,
    heard: Instant,
    told: Instant,
    fraction: f64,
    message: String,
}

impl<'a> Clock<'a> {
    pub fn new(wait: &'a Wait<'a>) -> Self {
        let now = Instant::now();
        Clock { wait, started: now, heard: now, told: now, fraction: 0.0, message: String::new() }
    }
    pub fn heard(&mut self) {
        self.heard = Instant::now();
    }
    /// Takes the params of a progress notification.
    pub fn progress(&mut self, params: &Value) -> Result<(), Fault> {
        self.heard();
        let done = params["progress"].as_f64().unwrap_or(0.0);
        if let Some(total) = params["total"].as_f64().filter(|t| *t > 0.0) {
            self.fraction = (done / total).clamp(self.fraction, 1.0);
        }
        if let Some(text) = params["message"].as_str() {
            self.message = redact(&crate::net::shorten(text, 300));
        }
        self.tell()?;
        self.limits()
    }
    fn tell(&mut self) -> Result<(), Fault> {
        self.told = Instant::now();
        if (self.wait.progress)(self.fraction, &self.message) { Ok(()) } else { Err(Fault::Other(ConnectError::Cancelled)) }
    }
    /// Looks at the cancel flag and the limits.
    pub fn tick(&mut self) -> Result<(), Fault> {
        if self.told.elapsed() >= TICK {
            self.tell()?;
        }
        self.limits()
    }
    fn limits(&self) -> Result<(), Fault> {
        if self.heard.elapsed() > self.wait.idle || self.started.elapsed() > self.wait.hard { Err(Fault::Timeout) } else { Ok(()) }
    }
}

pub(crate) enum Incoming {
    Answer(Value),
    Progress(Value),
}

/// Matches answers on one shared stream to the requests that wait for them.
pub(crate) struct Hub {
    pending: Mutex<HashMap<u64, Sender<Incoming>>>,
    ended: Mutex<Option<String>>,
    /// Questions from the server that the user has not answered yet. While there are any, no request times out.
    asking: Arc<AtomicUsize>,
    pub tools_changed: Arc<AtomicBool>,
    respond: Responder,
    pub other: Option<Other>,
}

impl Hub {
    pub fn new(respond: Responder, tools_changed: Arc<AtomicBool>) -> Self {
        Hub { pending: Default::default(), ended: Default::default(), asking: Default::default(), tools_changed, respond, other: None }
    }

    pub fn expect(&self, id: u64) -> Receiver<Incoming> {
        let (sender, receiver) = channel();
        self.pending.lock().insert(id, sender);
        // The stream may have ended between the check of the caller and now.
        if self.ended.lock().is_some() {
            self.pending.lock().clear();
        }
        receiver
    }

    pub fn forget(&self, id: u64) {
        self.pending.lock().remove(&id);
    }

    pub fn end(&self, why: String) {
        self.ended.lock().get_or_insert(why);
        self.pending.lock().clear();
    }

    pub fn ended(&self) -> Option<String> {
        self.ended.lock().clone()
    }

    /// Handles one message from the server. `reply` sends an answer back.
    pub fn take(&self, message: Value, reply: &Arc<dyn Fn(Value) + Send + Sync>) {
        if let Value::Array(batch) = message {
            batch.into_iter().for_each(|m| self.take(m, reply));
            return;
        }
        let method = message["method"].as_str().map(str::to_owned);
        match (method, message.get("id").cloned()) {
            (None, Some(id)) => {
                let waiting = id.as_u64().and_then(|id| self.pending.lock().remove(&id));
                if let Some(sender) = waiting {
                    let _ = sender.send(Incoming::Answer(message));
                }
            }
            (Some(method), Some(id)) if let Some(other) = &self.other => {
                let reply = reply.clone();
                let answer = move |result: Option<Value>| match result {
                    Some(result) => reply(json!({"jsonrpc": "2.0", "id": id, "result": result})),
                    None => reply(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}})),
                };
                other(&method, &message["params"], Some(Box::new(answer)));
            }
            (Some(method), Some(id)) => {
                let (respond, reply, asking) = (self.respond.clone(), reply.clone(), self.asking.clone());
                asking.fetch_add(1, Ordering::SeqCst);
                std::thread::spawn(move || {
                    reply(answer(&respond, id, &method, &message["params"]));
                    asking.fetch_sub(1, Ordering::SeqCst);
                });
            }
            (Some(method), None) => self.notice(&method, &message["params"]),
            (None, None) => {}
        }
    }

    fn notice(&self, method: &str, params: &Value) {
        match method {
            "notifications/progress" => {
                let id = params["progressToken"].as_str().and_then(|t| t.strip_prefix("vouy-")).and_then(|t| t.parse::<u64>().ok());
                if let Some(sender) = id.and_then(|id| self.pending.lock().get(&id).cloned()) {
                    let _ = sender.send(Incoming::Progress(params.clone()));
                }
            }
            "notifications/tools/list_changed" => self.tools_changed.store(true, Ordering::SeqCst),
            _ => {
                if let Some(other) = &self.other {
                    other(method, params, None);
                }
            }
        }
    }

    /// Waits for the answer to a request made with `expect`.
    pub fn wait(&self, id: u64, receiver: &Receiver<Incoming>, wait: &Wait) -> Result<Value, Fault> {
        let mut clock = Clock::new(wait);
        let result = loop {
            match receiver.recv_timeout(TICK) {
                Ok(Incoming::Answer(message)) => return outcome(&message, 0),
                Ok(Incoming::Progress(params)) => {
                    if let Err(e) = clock.progress(&params) {
                        break Err(e);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break Err(Fault::Exited(self.ended().unwrap_or_default())),
                Err(RecvTimeoutError::Timeout) => {
                    if self.asking.load(Ordering::SeqCst) > 0 {
                        clock.heard();
                    }
                    if let Err(e) = clock.tick() {
                        break Err(e);
                    }
                }
            }
        };
        self.forget(id);
        result
    }
}

/// The JSON-RPC answer to a request from the server.
pub(crate) fn answer(respond: &Responder, id: Value, method: &str, params: &Value) -> Value {
    match respond(method, params) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    }
}
