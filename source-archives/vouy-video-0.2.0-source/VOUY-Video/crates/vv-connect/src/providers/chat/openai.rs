//! OpenAI's chat completions and the many servers that speak the same way, also on this computer.

use super::{Names, ROUNDS, Talk, broken_arguments, failed, history, model_of, only_chat, schema, stream, write};
use crate::credentials::Store;
use crate::net::{self, Request};
use crate::providers::desk::{Desk, Pace, no_files};
use crate::providers::{ChatEvent, ChatModel, ChatTool, Job, Output, Provider, ProviderInfo};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct Compatible {
    pub desk: Desk,
    /// A model that a server on this computer has, or None for the one in the settings.
    model: Option<String>,
    key: Key,
}

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Needed,
    Optional,
}

#[derive(Default)]
struct Answer {
    text: String,
    calls: Vec<Called>,
    stop: String,
}

#[derive(Default)]
struct Called {
    index: u64,
    id: String,
    name: String,
    arguments: String,
    /// Fields that only some servers have and want back, such as signatures.
    more: Vec<(String, Value)>,
}

impl Compatible {
    fn make(store: Arc<Store>, id: &'static str, name: &'static str, base: &'static str, key_url: &'static str, key: Key) -> Self {
        Compatible { desk: Desk { store, id, name, base, key_url, pace: Pace::every(1), takes: no_files }, model: None, key }
    }

    pub fn openai(store: Arc<Store>) -> Self {
        Self::make(store, "openai", "OpenAI", "https://api.openai.com/v1", "https://platform.openai.com/api-keys", Key::Needed)
    }

    pub fn other(store: Arc<Store>) -> Self {
        Self::make(store, "compatible", "Other chat server", "", "", Key::Optional)
    }

    pub fn ollama(store: Arc<Store>) -> Self {
        Self::make(store, "ollama", "Ollama", "http://127.0.0.1:11434/v1", "", Key::Optional)
    }

    pub fn lm_studio(store: Arc<Store>) -> Self {
        Self::make(store, "lmstudio", "LM Studio", "http://127.0.0.1:1234/v1", "", Key::Optional)
    }

    fn url(&self, path: &str) -> Result<String> {
        if self.desk.base.is_empty() && self.desk.store.setting(self.desk.id, "base_url").is_none() {
            return Err(ConnectError::Invalid("Enter the address of the chat server in Connections first, such as http://127.0.0.1:8080/v1.".into()));
        }
        self.desk.url(path)
    }

    fn signed(&self, request: Request) -> Result<Request> {
        match self.desk.bearer() {
            Ok((name, value)) => Ok(request.header(&name, value)),
            Err(_) if self.key == Key::Optional => Ok(request),
            Err(e) => Err(e),
        }
    }

    pub fn models(&self) -> Result<Vec<String>> {
        let list = self.desk.look(self.signed(Request::get(self.url("/models")?))?)?;
        let list = list["data"].as_array().ok_or_else(|| self.desk.strange())?;
        // Models that only turn text into numbers cannot chat.
        Ok(list.iter().filter_map(|m| m["id"].as_str()).filter(|m| !m.contains("embed")).map(str::to_owned).collect())
    }

    /// One entry per model when the server runs on this computer, else none. Costs a moment, but never long.
    pub fn loaded(&self) -> Vec<Compatible> {
        let Ok(url) = self.url("") else { return vec![] };
        let place =
            net::origin(&url).and_then(|(_, host)| if host.rsplit(':').next()?.parse::<u16>().is_ok() { Some(host) } else { Some(format!("{host}:80")) });
        let places: Vec<SocketAddr> = place.and_then(|p| p.to_socket_addrs().ok()).into_iter().flatten().collect();
        if !net::is_loopback(&net::host_of(&url)) || !places.iter().any(|p| TcpStream::connect_timeout(p, Duration::from_millis(200)).is_ok()) {
            return vec![];
        }
        let Ok(request) = self.signed(Request::get(format!("{url}/models"))) else { return vec![] };
        let list = net::expect_json(self.desk.name, request.idle(Duration::from_secs(1)), &|| true).unwrap_or_default();
        let mut names: Vec<String> =
            list["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).filter(|m| !m.contains("embed")).map(str::to_owned).collect();
        let chosen = model_of(&self.desk, "");
        // The chosen one comes first.
        names.sort_by_key(|n| *n != chosen);
        names.truncate(50);
        names.into_iter().map(|m| Compatible { model: Some(m), ..self.clone() }).collect()
    }

    fn chosen(&self) -> Result<String> {
        let chosen = self.model.clone().unwrap_or_else(|| model_of(&self.desk, ""));
        if !chosen.is_empty() {
            return Ok(chosen);
        }
        let mut names = self.models()?;
        if names.len() == 1 {
            return Ok(names.remove(0));
        }
        let some = names.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
        Err(ConnectError::Invalid(if some.is_empty() {
            format!("{} has no chat model yet. Load one there first.", self.desk.name)
        } else {
            format!("Choose a chat model for {} in Connections. It offers, among others: {some}.", self.desk.name)
        }))
    }

    fn take(&self, answer: &mut Answer, event: &Value, talk: &Talk) -> Result<bool> {
        if !event["error"].is_null() {
            return Err(failed(&self.desk, &event["error"]));
        }
        let choice = &event["choices"][0];
        // Streams have "delta", whole answers "message".
        let part = if choice["delta"].is_object() { &choice["delta"] } else { &choice["message"] };
        if let Some(text) = part["content"].as_str() {
            answer.text.push_str(text);
            talk.text(text)?;
        }
        for (n, call) in part["tool_calls"].as_array().into_iter().flatten().enumerate() {
            let index = call["index"].as_u64().unwrap_or(n as u64);
            let id = call["id"].as_str().unwrap_or("");
            let name = call["function"]["name"].as_str().unwrap_or("");
            // Some servers give every call the same index and tell them apart only by id.
            let known = answer.calls.iter().rposition(|c| c.index == index && (id.is_empty() || c.id.is_empty() || c.id == id));
            let at = known.unwrap_or_else(|| {
                answer.calls.push(Called { index, ..Default::default() });
                answer.calls.len() - 1
            });
            let found = &mut answer.calls[at];
            if !id.is_empty() {
                found.id = id.to_owned();
            }
            if found.name.is_empty() {
                found.name = name.to_owned();
            }
            match &call["function"]["arguments"] {
                Value::String(more) => found.arguments.push_str(more),
                Value::Object(whole) => found.arguments = Value::Object(whole.clone()).to_string(),
                _ => {}
            }
            for (key, value) in call.as_object().into_iter().flatten() {
                if !matches!(key.as_str(), "index" | "id" | "type" | "function") && !value.is_null() {
                    found.more.push((key.clone(), value.clone()));
                }
            }
        }
        if let Some(stop) = choice["finish_reason"].as_str() {
            answer.stop = stop.to_owned();
        }
        Ok(false)
    }
}

impl ChatModel for Compatible {
    fn name(&self) -> String {
        let model = self.model.clone().unwrap_or_else(|| model_of(&self.desk, ""));
        format!("{} {model}", self.desk.name).trim().to_owned()
    }

    fn converse(
        &self,
        system: &str,
        messages: &[(String, String)],
        tools: &[ChatTool],
        call: &dyn Fn(&str, &Value) -> (String, bool),
        on: &dyn Fn(ChatEvent) -> bool,
    ) -> Result<String> {
        let (talk, names) = (Talk::new(call, on), Names::new(tools));
        let mut sent: Vec<Value> = vec![];
        if !system.trim().is_empty() {
            sent.push(json!({"role": "system", "content": system}));
        }
        sent.extend(history(messages)?.iter().map(|(role, text)| json!({"role": role, "content": text})));
        let mut body = json!({"model": self.chosen()?, "stream": true});
        if !tools.is_empty() {
            body["tools"] = names
                .with(tools)
                .map(|(name, t)| json!({"type": "function", "function": {"name": name, "description": t.description, "parameters": schema(t)}}))
                .collect();
        }
        for _ in 0..ROUNDS {
            body["messages"] = sent.clone().into();
            let mut answer = Answer::default();
            let make = || self.signed(Request::post(self.url("/chat/completions")?).json(&body));
            stream(&self.desk, &make, &talk, &mut |event| self.take(&mut answer, event, &talk))?;
            match answer.stop.as_str() {
                "length" => return talk.cut(),
                "content_filter" => return Err(self.desk.remote("a content filter stopped the answer. Change the request.")),
                // Not every server says "tool_calls" when it wants a tool.
                _ if answer.calls.is_empty() => return talk.end(),
                _ => {}
            }
            let mut calls = vec![];
            let mut results = vec![];
            for (n, made) in answer.calls.iter().enumerate() {
                let id = if made.id.is_empty() { format!("call_{}_{n}", sent.len()) } else { made.id.clone() };
                let raw = if made.arguments.trim().is_empty() { "{}" } else { made.arguments.trim() };
                let input = serde_json::from_str::<Value>(raw).ok().filter(Value::is_object);
                let (text, is_error) = talk.tool(&id, names.real(&made.name), input.as_ref().ok_or_else(|| broken_arguments(raw)))?;
                // Some servers refuse a history with broken arguments.
                let mut entry = json!({"id": id, "type": "function", "function": {"name": made.name, "arguments": if input.is_some() { raw } else { "{}" }}});
                for (key, value) in &made.more {
                    entry[key] = value.clone();
                }
                calls.push(entry);
                results.push(json!({"role": "tool", "tool_call_id": id, "content": if is_error { format!("Error: {text}") } else { text }}));
            }
            sent.push(json!({"role": "assistant", "content": if answer.text.is_empty() { Value::Null } else { answer.text.into() }, "tool_calls": calls}));
            sent.extend(results);
        }
        Err(talk.too_many())
    }
}

impl Provider for Compatible {
    fn info(&self) -> ProviderInfo {
        let local = self.desk.base.starts_with("http://");
        let (about, pricing) = match self.desk.id {
            "ollama" => {
                ("Language models on this computer through Ollama. Start Ollama and load a model that can use tools.", "Free. It runs on your own computer.")
            }
            "lmstudio" => ("Language models on this computer through LM Studio. Start its local server first.", "Free. It runs on your own computer."),
            _ => (
                "Any server that speaks like the chat completions of OpenAI. Enter its address, and a key if it needs one.",
                "This depends on the server you choose.",
            ),
        };
        ProviderInfo { local, ..self.desk.info(about, &[], pricing, &only_chat) }
    }

    fn check(&self) -> Result<String> {
        let count = self.models()?.len();
        Ok(format!("It answers. It has {count} {}.", if count == 1 { "model" } else { "models" }))
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.desk.fits(job, &only_chat).map(|_| ())
    }

    fn copies(&self, _: &Job) -> Result<super::super::Copies> {
        // Text only.
        Ok(Default::default())
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let wanted = Some(job.model.trim().to_owned()).filter(|m| !m.is_empty());
        let model = Compatible { model: wanted.or_else(|| self.model.clone()), ..self.clone() };
        write(&self.desk, &model, job, dir, progress)
    }
}
