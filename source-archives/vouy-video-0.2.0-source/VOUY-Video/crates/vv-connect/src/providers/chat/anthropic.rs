//! Claude through the Messages API. https://platform.claude.com/docs/en/api/messages

use super::{Names, ROUNDS, Talk, broken_arguments, failed, history, model_of, only_chat, schema, stream, write};
use crate::credentials::Store;
use crate::net::{self, Request};
use crate::providers::desk::{Desk, Pace, no_files};
use crate::providers::{ChatEvent, ChatModel, ChatTool, Job, Output, Provider, ProviderInfo};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Anthropic(pub Desk);

const MODEL: &str = "claude-opus-5-6";
const VERSION: &str = "2026-10-21";
const LONGEST: u32 = 64_000;

/// One whole answer.
#[derive(Default)]
struct Answer {
    content: Vec<Value>,
    /// Arguments of tool calls as they arrive, by block.
    partial: Vec<String>,
    stop: String,
    details: Value,
}

impl Anthropic {
    pub fn new(store: Arc<Store>) -> Self {
        Anthropic(Desk {
            store,
            id: "anthropic",
            name: "Anthropic",
            base: "https://api.anthropic.com",
            key_url: "https://platform.claude.com/settings/keys",
            pace: Pace::every(1),
            takes: no_files,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        Ok(request.header("x-api-key", self.0.key()?).header("anthropic-version", VERSION))
    }

    pub fn models(&self) -> Result<Vec<String>> {
        let list = self.0.look(self.signed(Request::get(self.0.url("/v1/models?limit=100")?))?)?;
        Ok(list["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).map(str::to_owned).collect())
    }

    /// Lets the service hand a request that a safety filter of these models stops to another model. Only the service itself knows this.
    pub fn falls_back(&self, model: &str) -> bool {
        let known = ["claude-opus-5", "claude-fable-5", "claude-sonnet-5-5", "claude-sonnet-5-6"].iter().any(|m| model.starts_with(m));
        known && self.0.store.setting(self.0.id, "base_url").is_none() && self.0.store.setting(self.0.id, "fallback").as_deref() != Some("off")
    }

    fn ask(&self, body: &Value, beta: bool, talk: &Talk) -> Result<Answer> {
        let mut answer = Answer::default();
        let make = || {
            let request = self.signed(Request::post(self.0.url("/v1/messages")?).json(body))?;
            Ok(if beta { request.header("anthropic-beta", "server-side-fallback-2026-07-01") } else { request })
        };
        stream(&self.0, &make, talk, &mut |event| self.take(&mut answer, event, talk))?;
        Ok(answer)
    }

    fn take(&self, answer: &mut Answer, event: &Value, talk: &Talk) -> Result<bool> {
        let at = event["index"].as_u64().unwrap_or(0) as usize;
        match event["type"].as_str().unwrap_or("") {
            "content_block_start" => {
                if at != answer.content.len() {
                    return Err(self.0.strange());
                }
                answer.content.push(event["content_block"].clone());
                answer.partial.push(String::new());
                if event["content_block"]["type"] == "text" {
                    if at > 0 && answer.content[at - 1]["type"] != "text" {
                        talk.gap.set(true);
                    }
                    talk.text(event["content_block"]["text"].as_str().unwrap_or(""))?;
                }
            }
            "content_block_delta" => {
                let (Some(block), Some(partial)) = (answer.content.get_mut(at), answer.partial.get_mut(at)) else { return Err(self.0.strange()) };
                let delta = &event["delta"];
                let mut add = |field: &str| {
                    let more = delta[field].as_str().unwrap_or("");
                    match &mut block[field] {
                        Value::String(old) => old.push_str(more),
                        other => *other = more.into(),
                    }
                };
                match delta["type"].as_str().unwrap_or("") {
                    "text_delta" => {
                        add("text");
                        talk.text(delta["text"].as_str().unwrap_or(""))?;
                    }
                    "input_json_delta" => partial.push_str(delta["partial_json"].as_str().unwrap_or("")),
                    "thinking_delta" => add("thinking"),
                    "signature_delta" => add("signature"),
                    "citations_delta" => match &mut block["citations"] {
                        Value::Array(list) => list.push(delta["citation"].clone()),
                        other => *other = json!([delta["citation"]]),
                    },
                    _ => {}
                }
            }
            "content_block_stop" => {
                let Some(raw) = answer.partial.get(at).filter(|p| !p.trim().is_empty()) else { return Ok(false) };
                answer.content[at]["input"] = match serde_json::from_str::<Value>(raw) {
                    Ok(input @ Value::Object(_)) => input,
                    _ => json!({"INVALID_JSON": raw}),
                };
            }
            "message_delta" => {
                if let Some(stop) = event["delta"]["stop_reason"].as_str() {
                    answer.stop = stop.to_owned();
                    answer.details = event["delta"]["stop_details"].clone();
                }
            }
            "message_stop" => return Ok(true),
            "error" => return Err(failed(&self.0, &event["error"])),
            _ => {}
        }
        Ok(false)
    }
}

/// What to send back of an answer. After a switch to another model in the middle, thoughts and tool calls of the first one must go.
pub(super) fn echo(content: Vec<Value>) -> Vec<Value> {
    let last = content.iter().rposition(|b| b["type"] == "fallback").unwrap_or(0);
    let stays = |(at, block): &(usize, Value)| {
        let kind = block["type"].as_str().unwrap_or("");
        let empty = kind == "text" && block["text"].as_str().unwrap_or("").is_empty();
        !empty && (*at >= last || matches!(kind, "text" | "fallback"))
    };
    content.into_iter().enumerate().filter(stays).map(|(_, block)| block).collect()
}

impl ChatModel for Anthropic {
    fn name(&self) -> String {
        format!("Anthropic {}", model_of(&self.0, MODEL))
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
        let model = model_of(&self.0, MODEL);
        let mut body = json!({
            "model": model,
            "max_tokens": LONGEST,
            "stream": true,
            // Marks what was sent so far for reuse, which makes long tool work much cheaper.
            "cache_control": {"type": "ephemeral"},
            "messages": history(messages)?.iter().map(|(role, text)| json!({"role": role, "content": text})).collect::<Vec<_>>(),
        });
        if !system.trim().is_empty() {
            body["system"] = system.into();
        }
        if !tools.is_empty() {
            body["tools"] = names.with(tools).map(|(name, t)| json!({"name": name, "description": t.description, "input_schema": schema(t)})).collect();
        }
        if let Some(effort) = self.0.store.setting(self.0.id, "effort") {
            body["output_config"] = json!({"effort": effort});
        }
        let beta = self.falls_back(&model);
        if beta {
            body["fallbacks"] = "default".into();
        }
        for _ in 0..ROUNDS {
            let answer = self.ask(&body, beta, &talk)?;
            match answer.stop.as_str() {
                "tool_use" => {
                    let content = echo(answer.content);
                    let mut results = vec![];
                    for block in content.iter().filter(|b| b["type"] == "tool_use") {
                        let (id, name) = (block["id"].as_str().unwrap_or(""), block["name"].as_str().unwrap_or(""));
                        let input = match block["input"]["INVALID_JSON"].as_str() {
                            Some(raw) => Err(broken_arguments(raw)),
                            None => Ok(&block["input"]),
                        };
                        let (text, is_error) = talk.tool(id, names.real(name), input)?;
                        results.push(json!({"type": "tool_result", "tool_use_id": id, "content": text, "is_error": is_error}));
                    }
                    if results.is_empty() {
                        return Err(self.0.strange());
                    }
                    let Some(sent) = body["messages"].as_array_mut() else { return Err(self.0.strange()) };
                    sent.push(json!({"role": "assistant", "content": content}));
                    sent.push(json!({"role": "user", "content": results}));
                }
                "pause_turn" => {
                    let Some(sent) = body["messages"].as_array_mut() else { return Err(self.0.strange()) };
                    sent.push(json!({"role": "assistant", "content": echo(answer.content)}));
                }
                "max_tokens" => return talk.cut(),
                "model_context_window_exceeded" => return Err(ConnectError::Invalid("The conversation is too long for the model. Start a new one.".into())),
                "schema_enforcement_failed" => return Err(self.0.remote("the answer came out broken and was thrown away. Ask again.")),
                "refusal" => {
                    let why = answer.details["explanation"].as_str().map(|w| format!(" It said: {}", net::shorten(w, 300))).unwrap_or_default();
                    return Err(self.0.remote(format!("the model declined to answer.{why} Change the request, or choose another model.")));
                }
                _ => return talk.end(),
            }
            talk.gap.set(true);
        }
        Err(talk.too_many())
    }
}

impl Provider for Anthropic {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Claude models for the assistant. The usual one, claude-opus-5-6, needs an account whose data is kept for 30 days.",
            &[MODEL, "claude-sonnet-5-6", "claude-haiku-5-5", "claude-fable-5-2"],
            "Anthropic charges the API account for the text read and written. Prices are listed at claude.com/pricing.",
            &only_chat,
        )
    }

    fn check(&self) -> Result<String> {
        self.0.look(self.signed(Request::get(self.0.url("/v1/models?limit=1")?))?)?;
        Ok("The key works.".into())
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &only_chat).map(|_| ())
    }

    fn copies(&self, _: &Job) -> Result<super::super::Copies> {
        // Text only.
        Ok(Default::default())
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        write(&self.0, self, job, dir, progress)
    }
}
