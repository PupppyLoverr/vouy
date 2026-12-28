//! Language models for the assistant, and what they share: streaming, tool names, and one place that notices a cancel.

mod anthropic;
mod openai;
#[cfg(test)]
mod tests;
mod vouy;

use super::desk::{Desk, Run};
use super::{ChatEvent, ChatModel, ChatTool, Job, Output, Provider, Task};
use crate::credentials::Store;
use crate::net::{self, Event, Reply, Request};
use crate::sse::Reader;
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Requests in one conversation before it is stopped, so that a confused model cannot run up costs without end.
const ROUNDS: usize = 200;
/// Longest silence inside an answer. Large models think for minutes before the first word.
const SILENCE: Duration = Duration::from_secs(600);
const HEARTBEAT: Duration = Duration::from_millis(200);

/// Adapters for the list of services, so that a key can be entered and checked.
pub(crate) fn services(store: &Arc<Store>) -> Vec<Arc<dyn Provider>> {
    let c = || store.clone();
    vec![
        Arc::new(anthropic::Anthropic::new(c())),
        Arc::new(openai::Compatible::other(c())),
        Arc::new(openai::Compatible::ollama(c())),
        Arc::new(openai::Compatible::lm_studio(c())),
        Arc::new(vouy::Vouy::new(c())),
    ]
}

pub(crate) fn found(store: Arc<Store>) -> Vec<Arc<dyn ChatModel>> {
    let has = |id: &str| store.get(id).is_some_and(|k| !k.trim().is_empty());
    let mut found: Vec<Arc<dyn ChatModel>> = vec![];
    if has("anthropic") {
        found.push(Arc::new(anthropic::Anthropic::new(store.clone())));
    }
    if has("openai") {
        found.push(Arc::new(openai::Compatible::openai(store.clone())));
    }
    if store.setting("compatible", "base_url").is_some() {
        found.push(Arc::new(openai::Compatible::other(store.clone())));
    }
    if vouy::Vouy::program(&store).is_some() {
        found.push(Arc::new(vouy::Vouy::new(store.clone())));
    }
    // Both at once, so that a server that hangs costs its time only once.
    let local = [openai::Compatible::ollama(store.clone()), openai::Compatible::lm_studio(store)];
    std::thread::scope(|s| {
        let looks: Vec<_> = local.iter().map(|l| s.spawn(|| l.loaded())).collect();
        for look in looks {
            found.extend(look.join().unwrap_or_default().into_iter().map(|m| Arc::new(m) as Arc<dyn ChatModel>));
        }
    });
    found
}

pub(crate) fn openai(store: &Arc<Store>) -> impl Provider {
    openai::Compatible::openai(store.clone())
}

/// Names of the models a chat service offers, for a list to choose from.
pub(crate) fn choices(store: Arc<Store>, service: &str) -> Result<Vec<String>> {
    match service {
        "anthropic" => anthropic::Anthropic::new(store).models(),
        "openai" => openai::Compatible::openai(store).models(),
        "compatible" => openai::Compatible::other(store).models(),
        "ollama" => openai::Compatible::ollama(store).models(),
        "lmstudio" => openai::Compatible::lm_studio(store).models(),
        "vouy" => Err(ConnectError::Invalid("Choose the model in Vouy itself.".into())),
        _ => Err(ConnectError::Invalid(format!("There is no chat service called {service}."))),
    }
}

/// A text as a job of a provider: the prompt goes in, a text file comes out.
fn write(desk: &Desk, model: &dyn ChatModel, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
    let run = Run::new(desk, job, dir, progress, &only_chat)?;
    let messages = [("user".to_owned(), run.prompt()?.to_owned())];
    let system = job.extra["system"].as_str().unwrap_or("");
    let nothing = |_: &str, _: &Value| ("There are no tools here.".to_owned(), true);
    let text = model.converse(system, &messages, &[], &nothing, &|_| run.say(0.5, "Writing").is_ok())?;
    run.done(vec![run.save_bytes(text.as_bytes(), "text/plain", "")?], None)
}

fn only_chat(task: Task) -> Option<&'static str> {
    (task == Task::Chat).then_some("")
}

/// The model of a job as the setting of a chat service would give it.
fn model_of(desk: &Desk, usual: &str) -> String {
    desk.model(&Job::default(), Task::Chat, usual)
}

/// Tool names as every service takes them: letters, digits, `_` and `-`, at most 64.
struct Names(Vec<(String, String)>);

impl Names {
    fn new(tools: &[ChatTool]) -> Names {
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

    /// Tools with the name to send, in order.
    fn with<'t>(&'t self, tools: &'t [ChatTool]) -> impl Iterator<Item = (&'t str, &'t ChatTool)> {
        self.0.iter().map(|(safe, _)| safe.as_str()).zip(tools)
    }

    fn real<'n>(&'n self, safe: &'n str) -> &'n str {
        self.0.iter().find(|(s, _)| s == safe).map_or(safe, |(_, real)| real)
    }
}

fn schema(tool: &ChatTool) -> Value {
    if tool.schema.is_object() { tool.schema.clone() } else { json!({"type": "object", "properties": {}}) }
}

/// Earlier messages without empty ones. The last one must come from the user.
fn history(messages: &[(String, String)]) -> Result<Vec<(&'static str, &str)>> {
    let list: Vec<(&'static str, &str)> = messages
        .iter()
        .filter(|(_, text)| !text.trim().is_empty())
        .map(|(role, text)| (if role == "assistant" { "assistant" } else { "user" }, text.trim()))
        .collect();
    // The first message must be from the user as well. After a long talk was shortened, it may not be.
    let from = list.iter().position(|(role, _)| *role == "user").unwrap_or(list.len());
    match list.last() {
        Some(("user", _)) => Ok(list[from..].to_vec()),
        _ => Err(ConnectError::Invalid("Write a message first.".into())),
    }
}

/// The side of the conversation that the user sees.
struct Talk<'a> {
    on: &'a dyn Fn(ChatEvent) -> bool,
    call: &'a dyn Fn(&str, &Value) -> (String, bool),
    said: RefCell<String>,
    /// The next words belong to a new part of the answer.
    gap: Cell<bool>,
    beat: Cell<Instant>,
    stopped: Cell<bool>,
}

impl<'a> Talk<'a> {
    fn new(call: &'a dyn Fn(&str, &Value) -> (String, bool), on: &'a dyn Fn(ChatEvent) -> bool) -> Self {
        Talk { on, call, said: Default::default(), gap: Cell::new(false), beat: Cell::new(Instant::now()), stopped: Cell::new(false) }
    }

    fn tell(&self, event: ChatEvent) -> Result<()> {
        self.beat.set(Instant::now());
        if self.stopped.get() || !(self.on)(event) {
            self.stopped.set(true);
            return Err(ConnectError::Cancelled);
        }
        Ok(())
    }

    /// Words of the answer. What this passes on is, put together, exactly what the conversation returns.
    fn text(&self, words: &str) -> Result<()> {
        if words.is_empty() {
            return Ok(());
        }
        let first = self.said.borrow().is_empty();
        if self.gap.replace(false) && !first {
            self.said.borrow_mut().push_str("\n\n");
            self.tell(ChatEvent::Text("\n\n".into()))?;
        }
        self.said.borrow_mut().push_str(words);
        self.tell(ChatEvent::Text(words.to_owned()))
    }

    /// Asks now and then whether to go on while nothing arrives.
    fn go(&self) -> bool {
        if !self.stopped.get() && self.beat.get().elapsed() >= HEARTBEAT {
            let _ = self.tell(ChatEvent::Text(String::new()));
        }
        !self.stopped.get()
    }

    /// Runs one tool. `input` is an error text when the model wrote broken arguments.
    fn tool(&self, id: &str, name: &str, input: std::result::Result<&Value, String>) -> Result<(String, bool)> {
        if self.stopped.get() {
            return Err(ConnectError::Cancelled);
        }
        self.gap.set(true);
        match input {
            Err(why) => Ok((why, true)),
            Ok(input) => {
                self.tell(ChatEvent::ToolCall(id.to_owned(), name.to_owned(), input.clone()))?;
                Ok((self.call)(name, input))
            }
        }
    }

    /// The end of an answer that hit the length limit.
    fn cut(&self) -> Result<String> {
        if self.said.borrow().is_empty() {
            return Err(ConnectError::Invalid("The answer got too long before it was finished. Ask for a smaller step.".into()));
        }
        self.gap.set(true);
        self.text("(The answer was cut off here because it got too long.)")?;
        self.end()
    }

    fn end(&self) -> Result<String> {
        self.tell(ChatEvent::Done)?;
        Ok(self.said.take())
    }

    fn too_many(&self) -> ConnectError {
        ConnectError::Invalid(format!("The assistant stopped after {ROUNDS} steps. Look at what it did, then ask it to go on."))
    }
}

fn broken_arguments(raw: &str) -> String {
    format!("The arguments were not a valid JSON object, so nothing was done. Send them again. They began with: {}", net::shorten(raw, 200))
}

/// Sends a request and hands every event of the answer to `take`, which returns true when the answer is whole.
/// A service that is busy is asked again a few times, which is safe as long as the answer has not begun.
fn stream(desk: &Desk, make: &dyn Fn() -> Result<Request>, talk: &Talk, take: &mut dyn FnMut(&Value) -> Result<bool>) -> Result<()> {
    let who = desk.name;
    let mut tries = 0;
    loop {
        let reply = match open(who, make()?.idle(SILENCE), talk, take)? {
            None => return Ok(()),
            Some(reply) => reply,
        };
        tries += 1;
        let after = reply.head.header("retry-after").and_then(|v| v.trim().parse::<u64>().ok());
        if tries > 3 || !matches!(reply.head.status, 429 | 500 | 502 | 503 | 529) || after.is_some_and(|s| s > 60) {
            return Err(net::refused(who, &reply));
        }
        let until = Instant::now() + after.map_or(desk.pace.first * (1 << (tries - 1)), Duration::from_secs);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50).min(until.saturating_duration_since(Instant::now())));
            if !talk.go() {
                return Err(ConnectError::Cancelled);
            }
        }
    }
}

/// None when the answer was taken, or the reply when the service refused.
fn open(who: &str, request: Request, talk: &Talk, take: &mut dyn FnMut(&Value) -> Result<bool>) -> Result<Option<Reply>> {
    if !talk.go() {
        return Err(ConnectError::Cancelled);
    }
    let exchange = net::start(request)?;
    let (mut reply, mut reader, mut events) = (Reply::default(), Reader::default(), false);
    let odd = || ConnectError::Remote { who: who.into(), reason: "the answer could not be understood. The address may be wrong.".into() };
    loop {
        match exchange.next(net::TICK) {
            None if talk.go() => {}
            None => return Err(ConnectError::Cancelled),
            Some(Event::Head(head)) => {
                events = head.is_ok() && head.content_type().starts_with("text/event-stream");
                reply.head = head;
            }
            Some(Event::Data(bytes)) if events => {
                for event in reader.push(&bytes) {
                    if event.data.trim() == "[DONE]" {
                        return Ok(None);
                    }
                    if take(&serde_json::from_str(&event.data).map_err(|_| odd())?)? {
                        return Ok(None);
                    }
                }
                if reader.held() > 32 << 20 {
                    return Err(odd());
                }
            }
            Some(Event::Data(bytes)) => {
                if reply.body.len() + bytes.len() > 32 << 20 {
                    return Err(odd());
                }
                reply.body.extend_from_slice(&bytes);
            }
            Some(Event::End) if events => return Err(ConnectError::Remote { who: who.into(), reason: "the answer broke off. Ask again.".into() }),
            Some(Event::End) if !reply.head.is_ok() => return Ok(Some(reply)),
            // Some servers do not stream and send everything at once.
            Some(Event::End) => {
                take(&reply.json().ok_or_else(odd)?)?;
                return Ok(None);
            }
            Some(Event::Failed(e)) => return Err(e.into_error(who)),
        }
    }
}

/// An error inside a stream whose status was fine.
fn failed(desk: &Desk, error: &Value) -> ConnectError {
    desk.remote(net::shorten(&net::message_of(error).unwrap_or_else(|| "it gave no reason.".into()), 500))
}
