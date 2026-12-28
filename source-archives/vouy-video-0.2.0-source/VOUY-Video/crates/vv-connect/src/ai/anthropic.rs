//! The Messages API of Anthropic. https://platform.claude.com/docs/en/api/messages

use super::wire::{self, Names, Pulse, UNSEEN};
use super::{Abilities, Answer, Ask, Connection, Fault, Got, ModelInfo, Part, Role, State, Stop, Usage, fault};
use crate::credentials::Store;
use crate::net::{self, Request};
use serde_json::{Value, json};

const VERSION: &str = "2026-10-21";
/// Longest answer asked for when the connection does not say what its model allows.
const LONGEST: u64 = 16_000;
const MOST: u64 = 64_000;

fn signed(connection: &Connection, store: &Store, request: Request) -> Got<Request> {
    wire::signed(connection, store, request.header("anthropic-version", VERSION))
}

/// Whether to let the service hand a request that a safety filter stops to another model. Only the service itself
/// offers this, and only for the models named here: a list that goes stale and then simply stops applying.
fn falls_back(connection: &Connection) -> bool {
    let known = ["claude-opus-5", "claude-fable-5", "claude-sonnet-5-5", "claude-sonnet-5-6"].iter().any(|m| connection.model.starts_with(m));
    known && net::host_of(&connection.base()) == "api.anthropic.com" && !connection.extra.contains_key("fallbacks")
}

fn block(part: &Part, sees: bool) -> Option<Value> {
    match part {
        Part::Text { text } if text.is_empty() => None,
        Part::Text { text } => Some(json!({"type": "text", "text": text})),
        Part::Picture { mime, data, .. } if sees => Some(json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": data}})),
        Part::Picture { .. } => Some(json!({"type": "text", "text": UNSEEN})),
        _ => None,
    }
}

fn messages(connection: &Connection, ask: &Ask, names: &Names) -> Vec<Value> {
    let sees = connection.sees();
    let mut list: Vec<(Role, Vec<Value>)> = vec![];
    for (at, turn) in ask.turns.iter().enumerate() {
        let (mut results, mut rest) = (vec![], vec![]);
        for part in &turn.parts {
            match part {
                Part::Call { id, tool, input } => rest.push(json!({"type": "tool_use", "id": id, "name": names.safe(tool), "input": input})),
                Part::Result { id, failed, content, .. } => {
                    let inner: Vec<Value> = content.iter().filter_map(|p| block(p, sees)).collect();
                    let inner = if inner.is_empty() { json!("(nothing)") } else { Value::Array(inner) };
                    results.push(json!({"type": "tool_result", "tool_use_id": id, "content": inner, "is_error": failed}));
                }
                Part::Kept { model, value } => {
                    if at >= ask.kept_from && *model == connection.model {
                        rest.push(value.clone());
                    }
                }
                other => rest.extend(block(other, sees)),
            }
        }
        // Results come first in their message, as the service asks.
        results.append(&mut rest);
        if results.is_empty() {
            continue;
        }
        match list.last_mut() {
            Some((role, blocks)) if *role == turn.role => blocks.append(&mut results),
            _ => list.push((turn.role, results)),
        }
    }
    list.into_iter().map(|(role, blocks)| json!({"role": if role == Role::User { "user" } else { "assistant" }, "content": blocks})).collect()
}

/// One whole answer as it arrives.
#[derive(Default)]
struct Heard {
    content: Vec<Value>,
    /// Arguments of tool calls as they arrive, by block.
    partial: Vec<String>,
    stop: String,
    details: Value,
    usage: Usage,
}

fn count(usage: &mut Usage, said: &Value) {
    let read = |name: &str| said[name].as_u64();
    if let Some(n) = read("input_tokens") {
        usage.input = n;
    }
    if let Some(n) = read("output_tokens") {
        usage.output = n;
    }
    if let Some(n) = read("cache_read_input_tokens") {
        usage.cached_input = n;
    }
    if let Some(n) = read("cache_creation_input_tokens") {
        usage.cache_write = n;
    }
}

fn take(connection: &Connection, heard: &mut Heard, event: &Value, pulse: &Pulse) -> Got<bool> {
    let strange = || Fault::odd(connection);
    let at = event["index"].as_u64().unwrap_or(0) as usize;
    match event["type"].as_str().unwrap_or("") {
        // An answer that did not stream comes as one message.
        "message" => {
            heard.content = event["content"].as_array().cloned().unwrap_or_default();
            heard.stop = event["stop_reason"].as_str().unwrap_or("").to_owned();
            heard.details = event["stop_details"].clone();
            count(&mut heard.usage, &event["usage"]);
            for block in &heard.content {
                pulse.say(block["text"].as_str().unwrap_or(""))?;
            }
            return Ok(true);
        }
        "message_start" => {
            count(&mut heard.usage, &event["message"]["usage"]);
            pulse.counted(heard.usage);
        }
        "content_block_start" => {
            if at != heard.content.len() {
                return Err(strange());
            }
            heard.content.push(event["content_block"].clone());
            heard.partial.push(String::new());
            if event["content_block"]["type"] == "text" {
                if at > 0 && heard.content[..at].iter().any(|b| b["type"] == "text") {
                    pulse.say("\n\n")?;
                }
                pulse.say(event["content_block"]["text"].as_str().unwrap_or(""))?;
            }
        }
        "content_block_delta" => {
            let (Some(block), Some(partial)) = (heard.content.get_mut(at), heard.partial.get_mut(at)) else { return Err(strange()) };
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
                    pulse.say(delta["text"].as_str().unwrap_or(""))?;
                }
                "input_json_delta" => {
                    let more = delta["partial_json"].as_str().unwrap_or("");
                    pulse.wrote(more);
                    partial.push_str(more);
                }
                "thinking_delta" => {
                    pulse.wrote(delta["thinking"].as_str().unwrap_or(""));
                    add("thinking");
                }
                "signature_delta" => add("signature"),
                "citations_delta" => match &mut block["citations"] {
                    Value::Array(list) => list.push(delta["citation"].clone()),
                    other => *other = json!([delta["citation"]]),
                },
                _ => {}
            }
        }
        "content_block_stop" => {
            let Some(raw) = heard.partial.get(at).filter(|p| !p.trim().is_empty()) else { return Ok(false) };
            heard.content[at]["input"] = wire::arguments(raw);
        }
        "message_delta" => {
            if let Some(stop) = event["delta"]["stop_reason"].as_str() {
                heard.stop = stop.to_owned();
                heard.details = event["delta"]["stop_details"].clone();
            }
            count(&mut heard.usage, &event["usage"]);
        }
        "message_stop" => return Ok(true),
        "error" => return Err(fault::inside(connection, &event["error"])),
        _ => {}
    }
    Ok(false)
}

/// What stays of an answer. After a switch to another model in the middle, thoughts and tool calls of the first one must go.
fn echo(content: Vec<Value>) -> Vec<Value> {
    let last = content.iter().rposition(|b| b["type"] == "fallback").unwrap_or(0);
    let stays = |(at, block): &(usize, Value)| {
        let kind = block["type"].as_str().unwrap_or("");
        let empty = kind == "text" && block["text"].as_str().unwrap_or("").is_empty();
        !empty && (*at >= last || matches!(kind, "text" | "fallback"))
    };
    content.into_iter().enumerate().filter(stays).map(|(_, block)| block).collect()
}

pub(super) fn ask(connection: &Connection, store: &Store, ask: &Ask, pulse: &Pulse) -> Got<Answer> {
    let names = Names::new(ask.tools);
    let longest = connection.longest(ask.longest, LONGEST).min(MOST);
    let mut body = json!({
        "model": connection.model,
        "max_tokens": longest,
        "stream": true,
        // Marks what was sent so far for reuse, which makes long tool work much cheaper.
        "cache_control": {"type": "ephemeral"},
        "messages": messages(connection, ask, &names),
    });
    if !ask.system.trim().is_empty() {
        body["system"] = ask.system.into();
    }
    if !ask.tools.is_empty() {
        body["tools"] = ask.tools.iter().map(|t| json!({"name": names.safe(&t.name), "description": t.description, "input_schema": wire::schema(t)})).collect();
    }
    let beta = falls_back(connection);
    if beta {
        body["fallbacks"] = "default".into();
    }
    for (key, value) in &connection.extra {
        body[key] = value.clone();
    }
    let mut said = Heard::default();
    let make = || {
        let request = signed(connection, store, Request::post(connection.url("/v1/messages")?).json(&body))?;
        Ok(if beta { request.header("anthropic-beta", "server-side-fallback-2026-07-01") } else { request })
    };
    wire::stream(connection, &make, pulse, &mut |event| take(connection, &mut said, event, pulse))?;
    let stop = match said.stop.as_str() {
        "tool_use" => Stop::Tools,
        "pause_turn" => Stop::Paused,
        "max_tokens" => Stop::Length,
        "model_context_window_exceeded" => Stop::Context,
        "refusal" => Stop::Refused(said.details["explanation"].as_str().map(|w| net::shorten(w, 300)).unwrap_or_default()),
        "schema_enforcement_failed" => {
            return Err(Fault::new(State::BrokeOff, connection.who(), format!("The answer of {} came out broken and was thrown away. Try again.", connection.who())));
        }
        _ => Stop::End,
    };
    let parts = echo(said.content)
        .into_iter()
        .map(|block| match block["type"].as_str().unwrap_or("") {
            "text" => Part::text(block["text"].as_str().unwrap_or("")),
            "tool_use" => Part::Call {
                id: block["id"].as_str().unwrap_or("").to_owned(),
                tool: names.real(block["name"].as_str().unwrap_or("")).to_owned(),
                input: if block["input"].is_object() { block["input"].clone() } else { json!({}) },
            },
            _ => Part::Kept { model: connection.model.clone(), value: block },
        })
        .collect();
    Ok(Answer { parts, stop, usage: said.usage })
}

pub(super) fn models(connection: &Connection, store: &Store, go: &dyn Fn() -> bool) -> Got<Vec<ModelInfo>> {
    let (mut found, mut after) = (vec![], String::new());
    // One page holds a thousand models. A service behind this protocol may give fewer at a time, but not for ever.
    for _ in 0..20 {
        let url = connection.url(&format!("/v1/models?limit=1000{after}"))?;
        let list = wire::look(connection, signed(connection, store, Request::get(url))?, go)?;
        let entries = list["data"].as_array().ok_or_else(|| Fault { formed: true, ..Fault::odd(connection) })?;
        found.extend(entries.iter().filter_map(|m| {
            Some(ModelInfo {
                id: m["id"].as_str()?.to_owned(),
                abilities: Abilities {
                    pictures: m["capabilities"]["image_input"]["supported"].as_bool(),
                    tools: None,
                    context: m["max_input_tokens"].as_u64(),
                    output: m["max_tokens"].as_u64(),
                },
                prices: Default::default(),
            })
        }));
        match list["last_id"].as_str() {
            Some(last) if list["has_more"] == true && !entries.is_empty() => after = format!("&after_id={}", net::percent(last)),
            _ => break,
        }
    }
    Ok(found)
}
