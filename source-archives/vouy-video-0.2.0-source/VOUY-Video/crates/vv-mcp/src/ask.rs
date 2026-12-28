//! Questions to the user, progress and logs of one running call.

use crate::ToolResult;
use crate::core::{Caller, Core, Flight};
use crate::rpc::{Fault, TASKS, Version, notification};
use crate::schema;
use crate::tasks::Task;
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const PAUSED: &str = "The call stopped because the client has to do something first.";
/// A person may need a while, but a client that is gone must not hold a thread for ever.
const PATIENCE: Duration = Duration::from_secs(600);

/// A question to the person at the client. The key names it within one call.
#[derive(Clone, Debug, PartialEq)]
pub struct InputRequest {
    pub(crate) key: String,
    pub(crate) method: String,
    pub(crate) params: Value,
}

impl InputRequest {
    /// A form. The schema is a flat object of strings, numbers, booleans and choices. Never ask for passwords or keys.
    pub fn form(key: &str, message: &str, schema: Value) -> Self {
        InputRequest::raw(key, "elicitation/create", json!({"mode": "form", "message": message, "requestedSchema": schema}))
    }

    /// A yes or no question. Read the answer with [`Answer::is_yes`].
    pub fn confirm(key: &str, message: &str) -> Self {
        let schema = json!({"type": "object", "properties": {"confirm": {"type": "boolean", "title": "Confirm", "default": false}}, "required": ["confirm"]});
        InputRequest::form(key, message, schema)
    }

    /// Asks the user to open a page. Acceptance means that they agreed to open it, not that they finished there.
    pub fn url(key: &str, message: &str, url: &str) -> Self {
        InputRequest::raw(key, "elicitation/create", json!({"mode": "url", "message": message, "url": url}))
    }

    /// Any request that the protocol allows here: `elicitation/create`, and the deprecated `sampling/createMessage` and
    /// `roots/list`.
    pub fn raw(key: &str, method: &str, params: Value) -> Self {
        InputRequest { key: key.into(), method: method.into(), params }
    }

    fn is_url(&self) -> bool {
        self.params["mode"] == "url"
    }

    fn capability(&self) -> Value {
        match self.method.as_str() {
            "elicitation/create" if self.is_url() => json!({"elicitation": {"url": {}}}),
            "elicitation/create" => json!({"elicitation": {"form": {}}}),
            "sampling/createMessage" => json!({"sampling": {}}),
            other => json!({ other.split('/').next().unwrap_or(other): {} }),
        }
    }

    pub(crate) fn message(&self) -> Value {
        let mut message = json!({"method": self.method});
        if !self.params.is_null() {
            message["params"] = self.params.clone();
        }
        message
    }

    /// Reads what the client sent. `None` when it does not answer the question.
    pub(crate) fn read(&self, reply: &Value) -> Option<Answer> {
        let reply = reply.as_object()?;
        if self.method != "elicitation/create" {
            return Some(Answer::Accepted(Value::Object(reply.clone())));
        }
        match reply.get("action")?.as_str()? {
            "accept" if self.is_url() => Some(Answer::Accepted(json!({}))),
            "accept" => {
                let mut content = reply.get("content").cloned().unwrap_or_else(|| json!({}));
                let schema = self.params.get("requestedSchema").cloned().unwrap_or(Value::Bool(true));
                schema::settle_integers(&schema, &mut content);
                schema::validate(&schema, &content).ok()?;
                Some(Answer::Accepted(content))
            }
            "decline" => Some(Answer::Declined),
            "cancel" => Some(Answer::Cancelled),
            _ => None,
        }
    }
}

/// What came back for an [`InputRequest`].
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The values of the form, already checked against its schema.
    Accepted(Value),
    /// The user said no.
    Declined,
    /// The user closed the question, or the call was cancelled while it waited.
    Cancelled,
    /// The client cannot ask the user. Use what the arguments say, or name an argument that settles it.
    Unavailable,
}

impl Answer {
    /// The answer to [`InputRequest::confirm`].
    pub fn is_yes(&self) -> bool {
        matches!(self, Answer::Accepted(content) if content["confirm"] == true)
    }

    pub fn name(&self) -> &'static str {
        match self {
            Answer::Accepted(_) => "accept",
            Answer::Declined => "decline",
            Answer::Cancelled => "cancel",
            Answer::Unavailable => "unavailable",
        }
    }
}

/// The call has to stop here. Turn it into the return value with `into()`; the server then sends the question or the error.
#[derive(Debug, PartialEq)]
#[must_use]
pub struct Pause(());

impl From<Pause> for ToolResult {
    fn from(_: Pause) -> Self {
        ToolResult::error(PAUSED)
    }
}

impl From<Pause> for String {
    fn from(_: Pause) -> Self {
        PAUSED.into()
    }
}

pub(crate) enum Interrupt {
    Ask(Vec<InputRequest>),
    Refuse(Fault),
}

/// The connection behind a [`crate::CallContext`]. Empty by default.
#[derive(Clone, Default)]
pub struct Link(pub(crate) Option<Arc<Connection>>);

pub(crate) struct Connection {
    pub core: Arc<Core>,
    pub flight: Arc<Flight>,
    pub caller: Arc<Caller>,
    pub token: Option<Value>,
    pub is_tool: bool,
    /// Answers that came with a retry, by key.
    pub given: Map<String, Value>,
    /// The answers this run has used. They go into the state of the next round.
    pub used: Mutex<Map<String, Value>>,
    pub interrupt: Mutex<Option<Interrupt>>,
    pub task: OnceLock<Arc<Task>>,
    pub steps: Mutex<Steps>,
}

#[derive(Default)]
pub(crate) struct Steps {
    last: Option<f64>,
    sent: Option<Instant>,
    message: String,
}

impl Steps {
    const INTERVAL: Duration = Duration::from_millis(40);

    /// The value to report, or nothing when it is too early. Values never go back, which the protocol asks for.
    fn next(&mut self, value: f64, total: Option<f64>, message: &str, now: Instant) -> Option<f64> {
        if !value.is_finite() {
            return None;
        }
        let value = match self.last {
            Some(last) if value <= last => {
                let news = message != self.message || self.sent.is_none_or(|at| now - at > Duration::from_secs(5));
                let nudged = last + last.abs().max(1.0) * 1e-9;
                if !news || total.is_some_and(|t| nudged >= t) {
                    return None;
                }
                nudged
            }
            _ => value,
        };
        let done = total.is_some_and(|t| value >= t);
        if !done && self.sent.is_some_and(|at| now - at < Self::INTERVAL) {
            return None;
        }
        (self.last, self.sent) = (Some(value), Some(now));
        self.message = message.into();
        Some(value)
    }
}

impl Connection {
    pub fn progress(&self, value: f64, total: Option<f64>, message: &str) {
        let total = total.filter(|t| t.is_finite());
        if let Some(task) = self.task.get() {
            let share = total.filter(|t| *t > 0.0 && value.is_finite()).map(|t| (100.0 * value / t).clamp(0.0, 100.0));
            let text = match share {
                Some(share) if message.is_empty() => format!("{share:.0}%"),
                Some(share) => format!("{message} ({share:.0}%)"),
                None => message.to_owned(),
            };
            return self.core.tasks.report(task, text, &self.core.hub);
        }
        let Some(token) = &self.token else { return };
        let mut steps = self.steps.lock();
        let Some(value) = steps.next(value, total, message, Instant::now()) else { return };
        let mut params = json!({"progressToken": token, "progress": number(value)});
        if let Some(total) = total {
            params["total"] = number(total);
        }
        if !message.is_empty() && self.caller.version >= Version::V2025_03 {
            params["message"] = message.into();
        }
        self.flight.interim(notification("notifications/progress", Some(params)));
    }

    fn interrupt(&self, interrupt: Interrupt) -> Pause {
        *self.interrupt.lock() = Some(interrupt);
        Pause(())
    }

    /// What the call wants from the client, if the handler returned the pause it was given.
    pub fn take_interrupt(&self, returned: &str) -> Option<Interrupt> {
        self.interrupt.lock().take().filter(|_| returned == PAUSED)
    }

    fn ask(&self, questions: &[InputRequest]) -> Result<Vec<Answer>, Pause> {
        let able: Vec<bool> = questions.iter().map(|q| self.caller.supports(&q.capability())).collect();
        let open: Vec<&InputRequest> = questions.iter().zip(&able).filter(|(_, able)| **able).map(|(q, _)| q).collect();
        let mut answers: std::vec::IntoIter<Answer> = if open.is_empty() {
            vec![].into_iter()
        } else if let Some(task) = self.task.get() {
            self.core.tasks.ask(task, &open, &self.core.hub).into_iter()
        } else if let Some(session) = &self.caller.session {
            // Side by side would need a thread for each. Old clients show one dialog at a time anyway.
            open.iter().map(|q| session.ask(&self.flight, q, self.caller.version, PATIENCE)).collect::<Vec<_>>().into_iter()
        } else {
            let mut found = Vec::new();
            let mut missing = Vec::new();
            for question in open {
                match self.given.get(&question.key).and_then(|raw| Some((raw, question.read(raw)?))) {
                    Some((raw, answer)) => {
                        self.used.lock().insert(question.key.clone(), raw.clone());
                        found.push(answer);
                    }
                    None => missing.push(question.clone()),
                }
            }
            if !missing.is_empty() {
                return Err(self.interrupt(Interrupt::Ask(missing)));
            }
            found.into_iter()
        };
        Ok(able.into_iter().map(|able| if able { answers.next().unwrap_or(Answer::Cancelled) } else { Answer::Unavailable }).collect())
    }

    fn long_running(&self, message: &str) -> bool {
        if self.task.get().is_some() {
            return true;
        }
        let wanted = json!({"extensions": {TASKS: {}}});
        if !self.is_tool || !self.caller.version.is_modern() || !self.caller.supports(&wanted) {
            return false;
        }
        // Holding the lock keeps two threads of one handler from making two tasks.
        let _guard = self.steps.lock();
        if self.task.get().is_some() {
            return true;
        }
        let Some(task) = self.core.tasks.create(message, self.flight.cancelled.clone()) else { return false };
        let _ = self.task.set(task.clone());
        let mut result = task.describe();
        result.insert("resultType".into(), "task".into());
        self.flight.finish(self.core.answer(&self.flight.id, Value::Object(result), self.caller.version));
        true
    }
}

/// Whole numbers without a decimal point.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9e15 { Value::from(value as i64) } else { Value::from(value) }
}

impl Link {
    pub(crate) fn ask(&self, questions: &[InputRequest]) -> Result<Vec<Answer>, Pause> {
        match &self.0 {
            Some(connection) => connection.ask(questions),
            None => Ok(vec![Answer::Unavailable; questions.len()]),
        }
    }

    pub(crate) fn long_running(&self, message: &str) -> bool {
        self.0.as_ref().is_some_and(|c| c.long_running(message))
    }

    pub(crate) fn abandoned(&self) -> bool {
        self.0.as_ref().is_some_and(|c| c.flight.abandoned())
    }

    pub(crate) fn supports(&self, capabilities: &Value) -> bool {
        self.0.as_ref().is_some_and(|c| c.caller.supports(capabilities))
    }

    pub(crate) fn require(&self, capabilities: Value) -> Result<(), Pause> {
        if self.supports(&capabilities) {
            return Ok(());
        }
        Err(match &self.0 {
            Some(connection) => connection.interrupt(Interrupt::Refuse(Fault::missing_capability(capabilities))),
            None => Pause(()),
        })
    }

    pub(crate) fn log(&self, level: &str, data: Value) {
        let Some(connection) = &self.0 else { return };
        let wanted = connection.caller.log_level();
        if connection.core.features.logging
            && connection.task.get().is_none()
            && let (Some(level_index), Some(wanted)) = (log_level(level), wanted)
            && level_index >= wanted
        {
            connection.flight.interim(notification("notifications/message", Some(json!({"level": level, "data": data}))));
        }
    }
}

/// The position of a log level, from `debug` to `emergency`.
pub(crate) fn log_level(name: &str) -> Option<usize> {
    ["debug", "info", "notice", "warning", "error", "critical", "alert", "emergency"].iter().position(|l| *l == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_only_rises_and_is_not_too_fast() {
        let mut steps = Steps::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(steps.next(1.0, Some(10.0), "a", at(0)), Some(1.0));
        assert_eq!(steps.next(2.0, Some(10.0), "a", at(5)), None);
        assert_eq!(steps.next(3.0, Some(10.0), "a", at(60)), Some(3.0));
        assert_eq!(steps.next(2.0, Some(10.0), "a", at(200)), None);
        let nudged = steps.next(2.0, Some(10.0), "b", at(300)).unwrap();
        assert!(nudged > 3.0 && nudged < 3.001);
        assert!(steps.next(2.0, Some(10.0), "b", at(6000)).unwrap() > nudged, "a sign of life");
        assert_eq!(steps.next(10.0, Some(10.0), "b", at(6001)), Some(10.0), "the end is always reported");
        assert_eq!(steps.next(10.0, Some(10.0), "c", at(9000)), None);
        assert_eq!(steps.next(f64::NAN, None, "", at(9999)), None);
    }

    #[test]
    fn reads_answers() {
        let form = InputRequest::form("k", "Name?", json!({"type": "object", "properties": {"n": {"type": "integer"}}, "required": ["n"]}));
        assert_eq!(form.read(&json!({"action": "accept", "content": {"n": 3.0}})), Some(Answer::Accepted(json!({"n": 3}))));
        assert_eq!(form.read(&json!({"action": "decline"})), Some(Answer::Declined));
        assert_eq!(form.read(&json!({"action": "cancel"})), Some(Answer::Cancelled));
        for bad in [json!({"action": "accept"}), json!({"action": "accept", "content": {"n": "x"}}), json!({"action": "maybe"}), json!("accept"), json!({})] {
            assert_eq!(form.read(&bad), None, "{bad}");
        }
        assert_eq!(InputRequest::url("u", "Open", "https://example.com").read(&json!({"action": "accept"})), Some(Answer::Accepted(json!({}))));
        assert!(InputRequest::confirm("c", "Sure?").read(&json!({"action": "accept", "content": {"confirm": true}})).unwrap().is_yes());
    }

    #[test]
    fn a_context_without_a_client_never_blocks() {
        let cx = crate::CallContext::detached();
        assert_eq!(cx.ask(&InputRequest::confirm("c", "Sure?")), Ok(Answer::Unavailable));
        assert!(!cx.long_running("x") && cx.require(json!({"sampling": {}})).is_err());
        (cx.progress)(1.0, None, "");
        cx.log("info", json!(1));
    }
}
