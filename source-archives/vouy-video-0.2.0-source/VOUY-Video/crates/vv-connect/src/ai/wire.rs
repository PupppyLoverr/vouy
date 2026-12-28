//! What the protocols share: signing and sending one request, reading its answer as events, and tool names every
//! service takes.

use super::fault::{self, Fault};
use super::{Connection, Got, Part, Protocol, SignIn, State, Tool, Usage};
use crate::credentials::Store;
use crate::net::{self, Event, Reply, Request};
use crate::sse::Reader;
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::{Duration, Instant};

const BEAT: Duration = Duration::from_millis(200);
const LARGEST: usize = 32 << 20;
/// Waits longer than this are left to the person.
const LONGEST_WAIT: u64 = 60;

/// How patient a request is.
#[derive(Clone, Copy)]
pub(super) struct Patience {
    /// How often a service that is busy or broken is asked again.
    pub tries: u32,
    /// Longest silence inside an answer.
    pub silence: Duration,
}

impl Patience {
    /// Inside a job. Large models think for minutes before the first word.
    pub const JOB: Patience = Patience { tries: 3, silence: Duration::from_secs(600) };
    /// While a person watches a connection being tried. A model on this computer may have to be loaded first.
    pub const TRIAL: Patience = Patience { tries: 0, silence: Duration::from_secs(180) };
}

/// Asks the caller now and then whether to go on, and notes how far a request got.
pub(super) struct Pulse<'a> {
    heard: &'a dyn Fn(&str) -> bool,
    waits: &'a dyn Fn(&Fault, u64),
    patience: Patience,
    last: Cell<Instant>,
    stopped: Cell<bool>,
    /// True from the moment a service may have begun to count.
    sent: Cell<bool>,
    chars: Cell<usize>,
    counted: Cell<Usage>,
}

impl<'a> Pulse<'a> {
    pub fn new(heard: &'a dyn Fn(&str) -> bool, waits: &'a dyn Fn(&Fault, u64), patience: Patience) -> Self {
        Pulse {
            heard,
            waits,
            patience,
            last: Cell::new(Instant::now()),
            stopped: Cell::new(false),
            sent: Cell::new(false),
            chars: Cell::new(0),
            counted: Cell::new(Usage::default()),
        }
    }

    pub fn say(&self, words: &str) -> Got<()> {
        if words.is_empty() {
            return Ok(());
        }
        self.last.set(Instant::now());
        self.wrote(words);
        if self.stopped.get() || !(self.heard)(words) {
            self.stopped.set(true);
            return Err(Fault::stopped());
        }
        Ok(())
    }

    /// Notes what the model wrote without showing it, such as the arguments of a call.
    pub fn wrote(&self, words: &str) {
        self.chars.set(self.chars.get() + words.chars().count());
    }

    /// Notes what the service has counted so far.
    pub fn counted(&self, usage: Usage) {
        self.counted.set(usage);
    }

    /// What a request that failed has likely taken, or None when the service cannot have counted anything.
    pub fn lost(&self, expected: u64) -> Option<Usage> {
        let counted = self.counted.get();
        let read = counted.input + counted.cached_input + counted.cache_write;
        self.sent.get().then(|| Usage {
            input: if read == 0 { expected } else { counted.input },
            output: counted.output.max(super::text_tokens(self.chars.get())),
            requests: 1,
            estimated: true,
            ..counted
        })
    }

    pub fn go(&self) -> bool {
        if !self.stopped.get() && self.last.get().elapsed() >= BEAT {
            self.last.set(Instant::now());
            if !(self.heard)("") {
                self.stopped.set(true);
            }
        }
        !self.stopped.get()
    }
}

/// Adds the key and the headers of the connection.
pub(super) fn signed(connection: &Connection, store: &Store, mut request: Request) -> Got<Request> {
    for (name, value) in &connection.quirks.headers {
        request = request.header(name, value.clone());
    }
    let Some(key) = super::token(connection, store)? else { return Ok(request) };
    // A token from a sign-in program is an access token, not an API key.
    let program = matches!(connection.sign_in, SignIn::Command { .. });
    let own = connection.quirks.key_header.trim();
    Ok(if !own.is_empty() && !program {
        request.header(own, key)
    } else if connection.protocol == Protocol::AnthropicMessages && !program {
        request.header("x-api-key", key)
    } else {
        request.header("authorization", format!("Bearer {key}"))
    })
}

/// Sends a request and hands every event of the answer to `take`, which returns true when the answer is whole.
/// A service that is busy is asked again a few times, which is safe as long as the answer has not begun.
pub(super) fn stream(connection: &Connection, make: &dyn Fn() -> Got<Request>, pulse: &Pulse, take: &mut dyn FnMut(&Value) -> Got<bool>) -> Got<()> {
    let mut tries = 0;
    loop {
        let reply = match open(connection, make()?.idle(pulse.patience.silence), pulse, take)? {
            None => return Ok(()),
            Some(reply) => reply,
        };
        let fault = fault::refused(connection, &reply);
        tries += 1;
        // Credit does not come back by waiting, and a faulty request stays faulty.
        let passes = matches!(fault.state, State::TooMany | State::ServiceBroken) && fault.wait.is_none_or(|s| s <= LONGEST_WAIT);
        if tries > pulse.patience.tries || !passes {
            return Err(fault);
        }
        let wait = fault.wait.unwrap_or(1 << (tries - 1));
        if wait > 0 {
            (pulse.waits)(&fault, wait);
        }
        let until = Instant::now() + Duration::from_secs(wait);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50).min(until.saturating_duration_since(Instant::now())));
            if !pulse.go() {
                return Err(Fault::stopped());
            }
        }
    }
}

/// None when the answer was taken, or the reply when the service refused.
fn open(connection: &Connection, request: Request, pulse: &Pulse, take: &mut dyn FnMut(&Value) -> Got<bool>) -> Got<Option<Reply>> {
    if !pulse.go() {
        return Err(Fault::stopped());
    }
    let who = connection.who();
    let exchange = net::start(request).map_err(|e| Fault::here(who, e))?;
    pulse.sent.set(true);
    let (mut reply, mut reader, mut events) = (Reply::default(), Reader::default(), false);
    let odd = || Fault::odd(connection);
    loop {
        match exchange.next(net::TICK) {
            None if pulse.go() => {}
            None => return Err(Fault::stopped()),
            Some(Event::Head(head)) => {
                pulse.sent.set(head.is_ok());
                events = head.is_ok() && head.content_type().starts_with("text/event-stream");
                reply.head = head;
            }
            Some(Event::Data(bytes)) if events => {
                for event in reader.push(&bytes) {
                    if event.data.trim() == "[DONE]" {
                        return Ok(None);
                    }
                    // Some services send a line that is no event to keep the connection open.
                    if event.data.trim().is_empty() {
                        continue;
                    }
                    if take(&serde_json::from_str(&event.data).map_err(|_| odd())?)? {
                        return Ok(None);
                    }
                }
                if reader.held() > LARGEST {
                    return Err(odd());
                }
                if !pulse.go() {
                    return Err(Fault::stopped());
                }
            }
            Some(Event::Data(bytes)) => {
                if reply.body.len() + bytes.len() > LARGEST {
                    return Err(odd());
                }
                reply.body.extend_from_slice(&bytes);
            }
            Some(Event::End) if events => return Err(Fault::broke_off(who)),
            Some(Event::End) if !reply.head.is_ok() => return Ok(Some(reply)),
            // Some servers do not stream and send everything at once.
            Some(Event::End) => {
                let whole = reply.json().ok_or_else(|| {
                    pulse.sent.set(false);
                    odd()
                })?;
                take(&whole)?;
                return Ok(None);
            }
            Some(Event::Failed(e)) => {
                let began = events || !reply.body.is_empty();
                // A service that took the request and then went silent may have counted it.
                pulse.sent.set(began || matches!(e, net::NetError::Timeout("waiting for an answer")));
                return Err(Fault::network(connection, &e, began));
            }
        }
    }
}

/// Fetches JSON from a path of the service, signed like a chat request. `go` returns false to stop.
pub(super) fn look(connection: &Connection, request: Request, go: &dyn Fn() -> bool) -> Got<Value> {
    let exchange = net::start(request.idle(Duration::from_secs(30))).map_err(|e| Fault::here(connection.who(), e))?;
    let mut reply = Reply::default();
    loop {
        match exchange.next(net::TICK) {
            None if go() => {}
            None => return Err(Fault::stopped()),
            Some(Event::Head(head)) => reply.head = head,
            Some(Event::Data(bytes)) => {
                if reply.body.len() + bytes.len() > LARGEST {
                    return Err(Fault::odd(connection));
                }
                reply.body.extend_from_slice(&bytes);
            }
            Some(Event::End) if reply.head.is_ok() => return reply.json().ok_or_else(|| Fault::odd(connection)),
            Some(Event::End) => return Err(fault::refused(connection, &reply)),
            Some(Event::Failed(e)) => return Err(Fault::network(connection, &e, !reply.body.is_empty())),
        }
    }
}

/// Tool names as every service takes them: letters, digits, `_` and `-`, at most 64.
pub(super) struct Names(Vec<(String, String)>);

impl Names {
    pub fn new(tools: &[Tool]) -> Names {
        let mut list: Vec<(String, String)> = vec![];
        for tool in tools {
            let plain: String = tool.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(60).collect();
            let plain = if plain.is_empty() { "tool".to_owned() } else { plain };
            let mut safe = plain.clone();
            let mut n = 2;
            while list.iter().any(|(s, _)| *s == safe) {
                safe = format!("{plain}_{n}");
                n += 1;
            }
            list.push((safe, tool.name.clone()));
        }
        Names(list)
    }

    pub fn safe<'n>(&'n self, real: &'n str) -> &'n str {
        self.0.iter().find(|(_, r)| r == real).map_or(real, |(safe, _)| safe)
    }

    pub fn real<'n>(&'n self, safe: &'n str) -> &'n str {
        self.0.iter().find(|(s, _)| s == safe).map_or(safe, |(_, real)| real)
    }
}

pub(super) fn schema(tool: &Tool) -> Value {
    if tool.schema.is_object() { tool.schema.clone() } else { json!({"type": "object", "properties": {}}) }
}

/// The arguments of a call as an object, or the marker for arguments that were not one.
pub(super) fn arguments(raw: &str) -> Value {
    let raw = if raw.trim().is_empty() { "{}" } else { raw.trim() };
    match serde_json::from_str::<Value>(raw) {
        Ok(input @ Value::Object(_)) => input,
        _ => json!({super::BROKEN: raw}),
    }
}

/// What stands in for a picture that this model cannot read.
pub(super) const UNSEEN: &str = "(A picture was here. This model cannot see pictures.)";
/// What stands in for a picture when a request may only carry a few.
pub(super) const LEFT_OUT: &str = "(An earlier picture was here. It is left out, since this service takes only a few in one request.)";

/// The text of a result for a service that takes one string, and the pictures beside it.
pub(super) fn flat(content: &[Part], sees: bool) -> (String, Vec<&Part>) {
    let (mut text, mut pictures) = (String::new(), vec![]);
    for part in content {
        let more = match part {
            Part::Text { text } => text.as_str(),
            Part::Picture { .. } if sees => {
                pictures.push(part);
                continue;
            }
            Part::Picture { .. } => UNSEEN,
            _ => continue,
        };
        if !text.is_empty() && !more.is_empty() {
            text.push('\n');
        }
        text.push_str(more);
    }
    (text, pictures)
}
