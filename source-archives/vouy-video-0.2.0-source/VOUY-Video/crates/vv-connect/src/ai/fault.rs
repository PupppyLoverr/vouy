//! What can go wrong between the app and a service, as a value with one plain sentence for the person. The value is
//! found from the code and the kind a service sends, and from its words only where services send nothing better.

use super::{Connection, SignIn, Usage};
use crate::ConnectError;
use crate::net::{self, NetError, Reply};
use crate::redact::redact;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How a connection stands, or why a request failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// A real request was answered and the model can edit.
    Answers,
    NoKey,
    KeyRefused,
    /// The key is good, but it may not do this.
    NotAllowed,
    /// No credit is left at the service.
    NoMoney,
    /// A limit on spending that was set at the service is reached.
    SpendLimit,
    /// Too many requests just now. The fault says how long the service asks to wait.
    TooMany,
    NoModel,
    /// The service does not have this model, or not any more.
    ModelGone,
    /// The model answers but cannot use tools, so it cannot edit.
    NoTools,
    /// The request is longer than the model reads.
    TooLong,
    NoAddress,
    /// Something else answers at this address.
    AddressWrong,
    /// The address would send the key in the open.
    NotEncrypted,
    /// Nothing answers: no network, no such address, or too slow.
    NoAnswer,
    /// A program of this computer that is not running.
    NotRunning,
    ServiceBroken,
    /// The answer began and stopped in the middle.
    BrokeOff,
    /// The person stopped it.
    Stopped,
    /// Anything else, told with the words of the service.
    #[serde(other)]
    Refused,
}

/// What a person does next, so that a page can offer one act for each state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Next {
    /// Enter or correct the address.
    Address,
    /// Paste a key. The preset names the page where one is made.
    Key,
    /// Choose a model from the list, or type a name.
    Model,
    /// Go to the service itself, to add credit or raise a limit there.
    Service,
    /// Start the program on this computer.
    Program,
    /// Try the same again.
    Again,
    /// Say what one job may use.
    Budget,
    /// Nothing. The connection can be used.
    Done,
}

impl State {
    /// The state in a few words, as a list shows it.
    pub fn words(self) -> &'static str {
        match self {
            State::Answers => "Answers",
            State::NoKey => "No key yet",
            State::KeyRefused => "Key refused",
            State::NotAllowed => "Not allowed",
            State::NoMoney => "No credit left",
            State::SpendLimit => "Spending limit reached",
            State::TooMany => "Too many requests",
            State::NoModel => "Choose a model",
            State::ModelGone => "Model not found",
            State::NoTools => "Cannot use tools",
            State::TooLong => "Too long for the model",
            State::NoAddress => "No address yet",
            State::AddressWrong => "Address wrong",
            State::NotEncrypted => "Not encrypted",
            State::NoAnswer => "Does not answer",
            State::NotRunning => "Not running",
            State::ServiceBroken => "Fault at the service",
            State::BrokeOff => "Answer broke off",
            State::Stopped => "Stopped",
            State::Refused => "Refused the request",
        }
    }

    pub fn next(self) -> Next {
        match self {
            State::Answers => Next::Done,
            State::NoKey | State::KeyRefused => Next::Key,
            State::NoAddress | State::AddressWrong | State::NotEncrypted => Next::Address,
            State::NoModel | State::ModelGone | State::NoTools | State::NotAllowed | State::TooLong => Next::Model,
            State::NoMoney | State::SpendLimit => Next::Service,
            State::NotRunning => Next::Program,
            State::TooMany | State::NoAnswer | State::ServiceBroken | State::BrokeOff | State::Stopped | State::Refused => Next::Again,
        }
    }
}

/// Why a request failed.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub state: State,
    pub who: String,
    /// One or two plain sentences for the person. They never hold a key.
    pub said: String,
    /// Seconds the service asks to wait.
    pub wait: Option<u64>,
    /// What the request took although it failed. None when the service cannot have counted anything.
    pub usage: Option<Usage>,
    /// The words of the service itself, without keys.
    pub(super) told: String,
    /// Whether the service answered in the form services use, and not with a web page.
    pub(super) formed: bool,
    /// Found on this computer, before anything was sent.
    pub(super) here: bool,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.said)
    }
}

impl std::error::Error for Fault {}

impl From<Fault> for ConnectError {
    /// For callers that know the general errors of this crate and not the states.
    fn from(fault: Fault) -> ConnectError {
        let Fault { state, who, said, told, .. } = fault;
        let after = |text: &str| text.split_once(": ").map_or(text, |(_, rest)| rest).to_owned();
        let reason = match state {
            _ if fault.here => return ConnectError::Invalid(said),
            State::NoKey | State::NoModel | State::NoAddress | State::NotEncrypted => return ConnectError::Invalid(said),
            State::KeyRefused => return ConnectError::Unauthorized { who },
            State::Stopped => return ConnectError::Cancelled,
            State::NoAnswer | State::NotRunning => return ConnectError::Unreachable { who, reason: after(&said) },
            State::NoMoney | State::SpendLimit => "there is not enough credit on the account.",
            State::NotAllowed => "this key or account may not do that.",
            State::TooMany => match fault.wait {
                Some(s) => &format!("there were too many requests. It asks to wait {}.", seconds(s)),
                None => "there were too many requests. Try again later.",
            },
            State::ModelGone => "it was not found. Check the model name and the address.",
            State::AddressWrong if fault.formed => "it was not found. Check the model name and the address.",
            State::AddressWrong => "the answer could not be understood.",
            State::ServiceBroken => "it has a problem on its side. Try again later.",
            State::BrokeOff => "the answer broke off before its end. Try again.",
            State::Refused if !told.is_empty() => return ConnectError::Remote { who, reason: told },
            _ => return ConnectError::Refused(said),
        };
        ConnectError::Remote { who, reason: if told.is_empty() { reason.to_owned() } else { format!("{reason} It said: {told}") } }
    }
}

impl Fault {
    pub(crate) fn new(state: State, who: &str, said: impl Into<String>) -> Fault {
        Fault { state, who: who.to_owned(), said: said.into(), wait: None, usage: None, told: String::new(), formed: false, here: false }
    }

    pub(super) fn stopped() -> Fault {
        Fault::new(State::Stopped, "", "Stopped.")
    }

    pub(super) fn broke_off(who: &str) -> Fault {
        Fault::new(State::BrokeOff, who, format!("The answer of {who} broke off before its end. Try again."))
    }

    /// Something answers that does not speak like a service for language models.
    pub(super) fn odd(connection: &Connection) -> Fault {
        let host = net::host_of(&connection.base());
        Fault::new(
            State::AddressWrong,
            connection.who(),
            format!("Something answers at {host}, but not in the way {} is asked. Check the address. Many end in /v1.", connection.who()),
        )
    }

    /// Something of this app or this computer that stood in the way before anything was sent.
    pub(super) fn here(who: &str, error: ConnectError) -> Fault {
        match error {
            ConnectError::Cancelled => Fault::stopped(),
            ConnectError::Unauthorized { .. } => key_refused(who),
            ConnectError::Unreachable { reason, .. } => Fault::new(State::NoAnswer, who, format!("{who} cannot be reached: {reason}")),
            other => Fault::new(State::Refused, who, other.to_string()),
        }
    }

    /// The network failed. `began` means that the answer had already started.
    pub(super) fn network(connection: &Connection, error: &NetError, began: bool) -> Fault {
        let who = connection.who();
        if began {
            return Fault::broke_off(who);
        }
        if let NetError::Refused(host) = error
            && connection.local()
        {
            return Fault::new(State::NotRunning, who, format!("{who} is not running: nothing answers at {host}. Start it, then try again."));
        }
        Fault::new(State::NoAnswer, who, format!("{who} cannot be reached: {}", error.reason()))
    }
}

fn key_refused(who: &str) -> Fault {
    Fault::new(State::KeyRefused, who, format!("{who} does not accept this key. Check that you copied all of it."))
}

/// Every text and number of an error except the message for people, in small letters.
fn marks(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => map.iter().filter(|(name, _)| *name != "message").for_each(|(_, inner)| marks(inner, out)),
        Value::Array(list) => list.iter().for_each(|inner| marks(inner, out)),
        Value::String(text) => out.extend([" ", &text.to_ascii_lowercase()]),
        Value::Number(n) => out.extend([" ", &n.to_string()]),
        _ => {}
    }
}

/// The wait inside an error, for services that put it there and not into a header, such as "24s".
fn wait_in(value: &Value) -> Option<u64> {
    match value {
        Value::Object(map) => map.iter().find_map(|(name, inner)| match (name.as_str(), inner) {
            ("retryDelay" | "retry_after", Value::String(text)) => text.trim_end_matches('s').parse::<f64>().ok().map(|s| s.ceil() as u64),
            ("retry_after", Value::Number(n)) => n.as_f64().map(|s| s.ceil() as u64),
            _ => wait_in(inner),
        }),
        Value::Array(list) => list.iter().find_map(wait_in),
        _ => None,
    }
}

/// What a refusal means.
pub(super) fn refused(connection: &Connection, reply: &Reply) -> Fault {
    let body = reply.json().unwrap_or(Value::Null);
    let wait = reply.head.header("retry-after").and_then(|v| v.trim().parse::<f64>().ok()).filter(|s| *s >= 0.0).map(|s| s.ceil() as u64);
    let mut fault = judge(connection, reply.head.status, &body, &net::message_in(&reply.body), wait);
    fault.formed = body.is_object() || body.is_array();
    fault
}

/// An error that came inside an answer whose status was fine.
pub(super) fn inside(connection: &Connection, error: &Value) -> Fault {
    let told = net::message_of(error).or_else(|| error.as_str().map(str::to_owned)).unwrap_or_else(|| "it gave no reason.".into());
    let status = error["code"].as_u64().filter(|code| (400..600).contains(code)).unwrap_or(0) as u16;
    judge(connection, status, error, &net::shorten(&redact(&told), 400), None)
}

fn judge(connection: &Connection, status: u16, body: &Value, told: &str, wait: Option<u64>) -> Fault {
    let who = connection.who();
    let mut codes = String::new();
    marks(body, &mut codes);
    let low = told.to_ascii_lowercase();
    let coded = |words: &[&str]| words.iter().any(|w| codes.contains(w));
    let says = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let stop = if told.ends_with(['.', '!', '?', ':']) { "" } else { "." };
    let it_said = if told.is_empty() { String::new() } else { format!(" It said: {told}{stop}") };
    let is = |state: State, said: String| Fault { wait: wait.or_else(|| wait_in(body)), told: told.to_owned(), ..Fault::new(state, who, said) };
    let model = connection.model.trim();

    let about_the_key = says(&["api key", "api-key", "api_key"]) && says(&["invalid", "not valid", "incorrect", "expired", "not found", "missing", "no api"]);
    if status == 401 || coded(&["invalid_api_key", "api_key_invalid"]) || (matches!(status, 400 | 403) && about_the_key) {
        if connection.sign_in == SignIn::None {
            return is(State::NoKey, format!("{who} wants a key, and there is no key yet. Enter one."));
        }
        // The words of the service may repeat part of the key, so they are left out.
        return Fault { told: String::new(), ..key_refused(who) };
    }

    let limit = format!("The spending limit set at {who} is reached. Raise it there, then try again.");
    if coded(&["spend_limit", "openrouter_key_limit"]) || (status == 402 && coded(&["2300"])) || low.starts_with("you have reached your specified api usage limits") {
        return is(State::SpendLimit, limit);
    }
    let passes = coded(&["in_flight_budget"]);
    if !passes && (status == 402 || coded(&["insufficient_quota", "credit_balance", "billing_error", "insufficient_balance"]) || says(&["credit balance is too low", "insufficient balance"])) {
        return is(State::NoMoney, format!("There is no credit left at {who}. Add some there, then try again.{it_said}"));
    }
    if passes || status == 429 || coded(&["rate_limit", "resource_exhausted"]) {
        let mut fault = is(State::TooMany, String::new());
        fault.said = match fault.wait {
            Some(s) if s > 0 => format!("Too many requests at {who} just now. It asks to wait {}.", seconds(s)),
            _ => format!("Too many requests at {who} just now. Try again in a moment."),
        };
        return fault;
    }

    if matches!(status, 0 | 400 | 404 | 422 | 500 | 501) && says(&["tool", "function call"]) && says(&["support", "enable", "not available"]) {
        return is(State::NoTools, no_tools(connection));
    }
    if status == 413 || coded(&["context_length_exceeded"]) || (matches!(status, 0 | 400 | 422) && says(&["context", "prompt is too long"]) && says(&["long", "exceed", "maximum", "larger"])) {
        return is(State::TooLong, format!("The request is longer than {} can read.{it_said}", if model.is_empty() { "the model" } else { model }));
    }
    // As a word of its own, since a short name is part of many others.
    let own = model.to_ascii_lowercase();
    let named = !own.is_empty() && low.split(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '`' | ',' | '(' | ')')).any(|word| word.trim_end_matches(['.', ':']) == own);
    let missing = says(&["not found", "not exist", "no model", "no such", "not a valid", "invalid model", "unknown model", "not have access", "no endpoints"]);
    if coded(&["model_not_found", "deploymentnotfound"]) || (matches!(status, 0 | 400 | 404 | 422) && missing && (named || says(&["model", "deployment"]))) || (status == 404 && named) {
        return is(State::ModelGone, format!("{who} has no {} called {model}. Choose another.{it_said}", connection.model_word()));
    }
    if matches!(status, 300..=399 | 404 | 405 | 410) {
        return Fault { wait: None, told: told.to_owned(), ..Fault::odd(connection) };
    }
    if status == 403 {
        return is(State::NotAllowed, format!("{who} knows this key, but it may not do this.{it_said}"));
    }
    if status == 503 && says(&["loading"]) {
        return Fault { wait: Some(wait.unwrap_or(5)), ..is(State::ServiceBroken, format!("{who} is still loading the model. Try again in a moment.")) };
    }
    if matches!(status, 408 | 500..=599) || coded(&["server_error", "overloaded"]) {
        let code = if status == 0 { String::new() } else { format!(" (code {status})") };
        return is(State::ServiceBroken, format!("{who} has a problem on its side{code}. Try again later.{it_said}"));
    }
    let why = if told.is_empty() { format!("code {status}.") } else { told.to_owned() };
    is(State::Refused, format!("{who} refused the request: {why}"))
}

pub(super) fn no_tools(connection: &Connection) -> String {
    let model = if connection.model.trim().is_empty() { "This model" } else { connection.model.trim() };
    format!("{model} cannot use tools, so it cannot edit your film. Choose another model.")
}

pub(super) fn seconds(n: u64) -> String {
    match n {
        1 => "1 second".into(),
        n if n < 120 => format!("{n} seconds"),
        n => format!("about {} minutes", n.div_ceil(60)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::Protocol;
    use serde_json::json;

    fn meant(status: u16, body: Value) -> Fault {
        let mut c = Connection::new("Far", Protocol::ChatCompletions, "https://far.example.com/v1");
        c.sign_in = SignIn::Key { name: String::new() };
        c.model = "small-1".into();
        let mut reply = Reply { body: body.to_string().into_bytes(), ..Reply::default() };
        reply.head.status = status;
        refused(&c, &reply)
    }

    /// The shapes are those the pages of the services describe. No service was asked.
    #[test]
    fn one_status_can_mean_different_things() {
        let e = |code: &str, message: &str| json!({"error": {"message": message, "type": "x", "code": code}});
        for (status, body, state) in [
            (401, e("", "Incorrect API key provided"), State::KeyRefused),
            (400, json!([{"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT"}}]), State::KeyRefused),
            (403, e("", "Your key may not use this model"), State::NotAllowed),
            (429, e("credit_balance_exhausted", "No credit"), State::NoMoney),
            (429, json!({"error": {"type": "insufficient_quota", "message": "You exceeded your current quota"}}), State::NoMoney),
            (429, e("project_spend_limit_exceeded", "Limit"), State::SpendLimit),
            (429, json!({"type": "error", "error": {"type": "rate_limit_error", "message": "x", "details": {"error_code": "enforced_spend_limit_reached"}}}), State::SpendLimit),
            (400, json!({"type": "error", "error": {"type": "invalid_request_error", "message": "You have reached your specified API usage limits. You will regain access on 1 January."}}), State::SpendLimit),
            (429, e("rate_limit_exceeded", "Slow down"), State::TooMany),
            (402, json!({"error": {"code": 402, "message": "x", "metadata": {"limit_source": "openrouter_credits"}}}), State::NoMoney),
            (402, json!({"error": {"code": 402, "message": "x", "metadata": {"limit_source": "openrouter_key_limit"}}}), State::SpendLimit),
            (402, json!({"error": {"code": 402, "message": "x", "metadata": {"limit_source": "openrouter_in_flight_budget"}}}), State::TooMany),
            (402, json!({"object": "error", "message": "Monthly limit", "code": "2300"}), State::SpendLimit),
            (404, e("model_not_found", "The model small-1 does not exist"), State::ModelGone),
            (404, json!({"type": "error", "error": {"type": "not_found_error", "message": "model: small-1"}}), State::ModelGone),
            (404, json!({"error": {"code": "DeploymentNotFound", "message": "The API deployment for this resource does not exist."}}), State::ModelGone),
            (400, e("", "small-1 is not a valid model ID"), State::ModelGone),
            (404, e("", "Invalid URL (POST /v1/chat/completions)"), State::AddressWrong),
            (404, json!("<html>"), State::AddressWrong),
            (400, e("", "registry/small-1 does not support tools"), State::NoTools),
            (404, e("", "No endpoints found that support tool use."), State::NoTools),
            (400, e("", "\"auto\" tool choice requires --enable-auto-tool-choice and --tool-call-parser to be set"), State::NoTools),
            (400, e("context_length_exceeded", "This is too much"), State::TooLong),
            (500, e("", "Internal error"), State::ServiceBroken),
            (529, json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}), State::ServiceBroken),
            (400, e("", "The picture is broken"), State::Refused),
        ] {
            assert_eq!(meant(status, body.clone()).state, state, "{status} {body}");
        }
        assert_eq!(meant(429, json!({"error": {"code": 429, "message": "x", "details": [{"retryDelay": "23.4s"}]}})).wait, Some(24));
    }

    #[test]
    fn every_state_has_its_words() {
        let broken = Fault::network(&Connection::new("Near", Protocol::Ollama, ""), &NetError::Refused("127.0.0.1:11434".into()), false);
        assert_eq!(broken.state, State::NotRunning);
        assert!(broken.said.contains("Start it"), "{broken}");
        let later: State = serde_json::from_value(json!("something_of_a_later_version")).unwrap();
        assert_eq!(later, State::Refused, "a state of a later version does not make the file unreadable");
    }
}
