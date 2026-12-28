//! The language model path of the Vouy gateway, written from the client in the Vouy source. The gateway itself was
//! never contacted from here, so this is proved only against the stand-in model of the tests.

use super::wire::{self, Names, Pulse};
use super::{Abilities, Answer, Ask, Connection, Got, ModelInfo, Part, Role, Stop, Usage, fault};
use crate::credentials::Store;
use crate::net::{self, Request};
use serde_json::{Value, json};

const PATH: &str = "/v4/ai/language-model";
/// Longest answer asked for when the connection does not say what its model allows.
const LONGEST: u64 = 16_000;

/// The chat address: the one given when it already names the path, or the usual path on the given host.
fn chat(connection: &Connection) -> Got<String> {
    let base = connection.url("")?;
    Ok(if base.contains("/language-model") { base } else { format!("{}{PATH}", base.trim_end_matches('/')) })
}

fn file(part: &Part) -> Option<Value> {
    match part {
        Part::Picture { mime, data, .. } => Some(json!({"type": "file", "mediaType": mime, "data": {"type": "data", "data": data}})),
        _ => None,
    }
}

fn prompt(connection: &Connection, ask: &Ask, names: &Names) -> Vec<Value> {
    let sees = connection.sees();
    let mut list = vec![];
    if !ask.system.trim().is_empty() {
        list.push(json!({"role": "system", "content": ask.system}));
    }
    for turn in ask.turns {
        if turn.role == Role::Assistant {
            let content: Vec<Value> = turn
                .parts
                .iter()
                .filter_map(|part| match part {
                    Part::Text { text } if !text.is_empty() => Some(json!({"type": "text", "text": text})),
                    Part::Call { id, tool, input } => Some(json!({"type": "tool-call", "toolCallId": id, "toolName": names.safe(tool), "input": input})),
                    _ => None,
                })
                .collect();
            if !content.is_empty() {
                list.push(json!({"role": "assistant", "content": content}));
            }
            continue;
        }
        let (mut results, mut content, mut shown) = (vec![], vec![], vec![]);
        for part in &turn.parts {
            match part {
                Part::Result { id, tool, failed, content: inner } => {
                    let (text, pictures) = wire::flat(inner, sees);
                    let text = if text.is_empty() { "(nothing)".to_owned() } else { text };
                    let output = json!({"type": if *failed { "error-text" } else { "text" }, "value": text});
                    results.push(json!({"type": "tool-result", "toolCallId": id, "toolName": names.safe(tool), "output": output}));
                    shown.extend(pictures.into_iter().filter_map(file));
                }
                Part::Text { text } if !text.is_empty() => content.push(json!({"type": "text", "text": text})),
                Part::Picture { .. } if sees => content.extend(file(part)),
                Part::Picture { .. } => content.push(json!({"type": "text", "text": wire::UNSEEN})),
                _ => {}
            }
        }
        if !results.is_empty() {
            list.push(json!({"role": "tool", "content": results}));
        }
        // Several routes behind the gateway drop pictures inside a result, so they follow in a message of the user.
        if !shown.is_empty() {
            content.insert(0, json!({"type": "text", "text": "Attached image(s) from the tool result."}));
            content.append(&mut shown);
        }
        if !content.is_empty() {
            list.push(json!({"role": "user", "content": content}));
        }
    }
    list
}

#[derive(Default)]
struct Heard {
    parts: Vec<Part>,
    text: String,
    stop: String,
    usage: Usage,
}

fn count(usage: &mut Usage, said: &Value) {
    let (read, written) = (&said["inputTokens"], &said["outputTokens"]);
    // Older answers give plain numbers, newer ones split them.
    if let Some(total) = read.as_u64().or_else(|| read["total"].as_u64()) {
        let cached = read["cacheRead"].as_u64().unwrap_or(0);
        let kept = read["cacheWrite"].as_u64().unwrap_or(0);
        usage.input = read["noCache"].as_u64().unwrap_or_else(|| total.saturating_sub(cached + kept));
        usage.cached_input = cached;
        usage.cache_write = kept;
    }
    if let Some(total) = written.as_u64().or_else(|| written["total"].as_u64()) {
        usage.output = total;
    }
}

fn close_text(heard: &mut Heard) {
    if !heard.text.is_empty() {
        heard.parts.push(Part::text(std::mem::take(&mut heard.text)));
    }
}

fn take(connection: &Connection, names: &Names, heard: &mut Heard, event: &Value, pulse: &Pulse) -> Got<bool> {
    match event["type"].as_str().unwrap_or("") {
        "text-delta" => {
            let words = event["delta"].as_str().or_else(|| event["textDelta"].as_str()).unwrap_or("");
            heard.text.push_str(words);
            pulse.say(words)?;
        }
        "tool-call" => {
            close_text(heard);
            let input = match &event["input"] {
                Value::String(raw) => wire::arguments(raw),
                whole @ Value::Object(_) => whole.clone(),
                _ => json!({}),
            };
            heard.parts.push(Part::Call {
                id: event["toolCallId"].as_str().unwrap_or("").to_owned(),
                tool: names.real(event["toolName"].as_str().unwrap_or("")).to_owned(),
                input,
            });
        }
        "finish" => {
            heard.stop = event["finishReason"]["unified"].as_str().or_else(|| event["finishReason"].as_str()).unwrap_or("").to_owned();
            count(&mut heard.usage, &event["usage"]);
            return Ok(true);
        }
        "error" => return Err(fault::inside(connection, &event["error"])),
        // An answer that did not stream comes whole.
        "" if event["content"].is_array() => {
            for part in event["content"].as_array().into_iter().flatten() {
                let mut one = part.clone();
                if one["type"] == "text" {
                    one = json!({"type": "text-delta", "delta": part["text"]});
                }
                take(connection, names, heard, &one, pulse)?;
            }
            heard.stop = event["finishReason"]["unified"].as_str().or_else(|| event["finishReason"].as_str()).unwrap_or("").to_owned();
            count(&mut heard.usage, &event["usage"]);
            return Ok(true);
        }
        _ => {}
    }
    Ok(false)
}

pub(super) fn ask(connection: &Connection, store: &Store, ask: &Ask, pulse: &Pulse) -> Got<Answer> {
    let names = Names::new(ask.tools);
    let longest = connection.longest(ask.longest, LONGEST);
    let mut body = json!({"prompt": prompt(connection, ask, &names), "maxOutputTokens": longest});
    if !ask.tools.is_empty() {
        body["tools"] = ask
            .tools
            .iter()
            .map(|t| json!({"type": "function", "name": names.safe(&t.name), "description": t.description, "inputSchema": wire::schema(t)}))
            .collect();
        body["toolChoice"] = json!({"type": "auto"});
    }
    for (key, value) in &connection.extra {
        body[key] = value.clone();
    }
    let url = chat(connection)?;
    let mut said = Heard::default();
    let make = || {
        let request = Request::post(url.clone())
            .header("ai-gateway-protocol-version", "0.0.1")
            .header("ai-language-model-specification-version", "4")
            .header("ai-language-model-id", connection.model.clone())
            .header("ai-language-model-streaming", "true")
            .json(&body);
        wire::signed(connection, store, request)
    };
    wire::stream(connection, &make, pulse, &mut |event| take(connection, &names, &mut said, event, pulse))?;
    close_text(&mut said);
    let calls = said.parts.iter().any(|p| matches!(p, Part::Call { .. }));
    let stop = match said.stop.as_str() {
        "length" => Stop::Length,
        "content-filter" => Stop::Refused("A content filter stopped the answer.".into()),
        "error" => return Err(fault::inside(connection, &json!("the model stopped with an error."))),
        _ if calls => Stop::Tools,
        _ => Stop::End,
    };
    Ok(Answer { parts: said.parts, stop, usage: said.usage })
}

/// The model list of the gateway. Its prices are left unknown, since the unit of the listed numbers is not confirmed.
pub(super) fn models(connection: &Connection, store: &Store, go: &dyn Fn() -> bool) -> Got<Vec<ModelInfo>> {
    let origin = net::origin(&connection.url("")?).map(|(origin, _)| origin).unwrap_or_default();
    let list = wire::look(connection, wire::signed(connection, store, Request::get(format!("{origin}/coding-agent/v1/models")))?, go)?;
    let entries = list["data"].as_array().or_else(|| list["models"].as_array()).or_else(|| list.as_array()).cloned().unwrap_or_default();
    Ok(entries
        .iter()
        .filter_map(|m| {
            let tags = m["tags"].as_array();
            Some(ModelInfo {
                id: m["id"].as_str()?.to_owned(),
                abilities: Abilities {
                    pictures: tags.map(|t| t.iter().any(|tag| tag == "vision")),
                    tools: tags.map(|t| t.iter().any(|tag| tag == "tool-use")).filter(|has| *has),
                    context: m["context_window"].as_u64(),
                    output: m["max_tokens"].as_u64(),
                },
                prices: Default::default(),
            })
        })
        .collect())
}
