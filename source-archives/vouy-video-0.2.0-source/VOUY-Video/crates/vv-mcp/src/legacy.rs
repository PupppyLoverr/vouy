//! The state of a client that started with `initialize`, on a pipe or in an HTTP session.

use crate::ask::{Answer, InputRequest};
use crate::core::{Caller, Core, Flight, Flights, client_name};
use crate::rpc::*;
use crate::state::random_id;
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

type Reply = Result<Value, Fault>;

pub struct Session {
    pub version: Version,
    pub flights: Flights,
    pub subscriptions: Mutex<HashSet<String>>,
    pub level: AtomicUsize,
    capabilities: Value,
    client: Option<(String, String)>,
    /// What the transport proved when the session began. Later requests must prove the same.
    pub key: Option<String>,
    waiting: Mutex<HashMap<String, Sender<Reply>>>,
    next: AtomicU64,
    notify: Box<dyn Fn(Value) + Send + Sync>,
}

impl Session {
    /// Answers `initialize`. `oldest` is the first revision that the transport can speak, and `notify` sends messages that belong
    /// to no request.
    pub fn open(core: &Core, params: &Map<String, Value>, oldest: Version, key: Option<String>, notify: Box<dyn Fn(Value) + Send + Sync>) -> Result<(Arc<Session>, Value), Fault> {
        let asked = params.get("protocolVersion").and_then(Value::as_str).ok_or_else(|| Fault::params("protocolVersion must be a string"))?;
        let version = Version::legacy(asked).filter(|v| *v >= oldest).unwrap_or(Version::V2025_11);
        let session = Arc::new(Session {
            version,
            flights: Flights::default(),
            subscriptions: Mutex::default(),
            level: AtomicUsize::new(1),
            capabilities: params.get("capabilities").filter(|c| c.is_object()).cloned().unwrap_or_else(|| json!({})),
            client: client_name(params.get("clientInfo")),
            key,
            waiting: Mutex::default(),
            next: AtomicU64::new(1),
            notify,
        });
        core.hub.join(&session);
        Ok((session, core.initialize_result(version)))
    }

    pub fn caller(self: &Arc<Self>) -> Arc<Caller> {
        Arc::new(Caller {
            version: self.version,
            capabilities: self.capabilities.clone(),
            client: self.client.clone(),
            key: self.key.clone(),
            log_level: None,
            session: Some(self.clone()),
        })
    }

    pub fn client(&self) -> Option<&(String, String)> {
        self.client.as_ref()
    }

    pub fn notify(&self, message: Value) {
        (self.notify)(message);
    }

    /// Hands the client's response to the call that waits for it.
    pub fn reply(&self, id: &Value, result: Reply) {
        let waiting = id.as_str().and_then(|id| self.waiting.lock().remove(id));
        if let Some(waiting) = waiting {
            let _ = waiting.send(result);
        }
    }

    /// Sends a request to the client and waits for the answer.
    pub fn ask(&self, flight: &Flight, question: &InputRequest, version: Version, patience: Duration) -> Answer {
        let mut problem = 0;
        loop {
            match self.request(flight, question, version, patience) {
                Some(Ok(reply)) => match question.read(&reply) {
                    Some(answer) => return answer,
                    None if problem > 0 => return Answer::Cancelled,
                    None => problem += 1,
                },
                Some(Err(fault)) => {
                    eprintln!("vv-mcp: the client refused {}: {} {}", question.method, fault.code, clip(&fault.message, 200));
                    return Answer::Unavailable;
                }
                None => return Answer::Cancelled,
            }
        }
    }

    fn request(&self, flight: &Flight, question: &InputRequest, version: Version, patience: Duration) -> Option<Reply> {
        let id = format!("server-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let mut message = question.message();
        message["jsonrpc"] = "2.0".into();
        message["id"] = id.as_str().into();
        if question.method == "elicitation/create"
            && let Some(params) = message["params"].as_object_mut()
        {
            if params.get("mode").is_some_and(|m| m == "url") {
                params.insert("elicitationId".into(), random_id().into());
            } else if version < Version::V2025_11 {
                params.remove("mode");
            }
        }
        let (tell, answer) = channel();
        self.waiting.lock().insert(id.clone(), tell);
        let end = Instant::now() + patience;
        let mut reply = None;
        if flight.interim(message) {
            loop {
                match answer.recv_timeout(Duration::from_millis(100)) {
                    Ok(given) => {
                        reply = Some(given);
                        break;
                    }
                    Err(RecvTimeoutError::Timeout) if !flight.cancelled.load(Ordering::Relaxed) && Instant::now() < end => {}
                    Err(_) => {
                        flight.interim(notification("notifications/cancelled", Some(json!({"requestId": id, "reason": "No answer in time"}))));
                        break;
                    }
                }
            }
        }
        self.waiting.lock().remove(&id);
        reply
    }
}
