//! The Responses protocol of OpenAI, written from its published specification (openai-openapi, read on 2026-12-24).
//! Nothing is kept at the service: the whole talk goes with each request, and the thoughts of the model go back sealed.

use super::wire::{self, Names, Pulse, UNSEEN};
use super::{Answer, Ask, Connection, Fault, Got, Part, Role, State, Stop, Usage, completions, fault};
use crate::credentials::Store;
use crate::net::Request;
use serde_json::{Value, json};

/// The service refuses to be asked for a shorter answer.
const LEAST: u64 = 16;

fn picture(part: &Part) -> Option<Value> {
    match part {
        Part::Picture { mime, data, .. } => Some(json!({"type": "input_image", "image_url": format!("data:{mime};base64,{data}"), "detail": "auto"})),
        _ => None,
    }
}

/// Texts and pictures as the content of a message or of a tool result.
fn content(parts: &[Part], sees: bool, gone: &mut u64) -> Vec<Value> {
    let mut out = vec![];
    for part in parts {
        match part {
            Part::Text { text } if !text.is_empty() => out.push(json!({"type": "input_text", "text": text})),
            Part::Picture { .. } if !sees => out.push(json!({"type": "input_text", "text": UNSEEN})),
            Part::Picture { .. } if *gone > 0 => {
                *gone -= 1;
                out.push(json!({"type": "input_text", "text": wire::LEFT_OUT}));
            }
            Part::Picture { .. } => out.extend(picture(part)),
            _ => {}
        }
    }
    out
}

fn input(connection: &Connection, ask: &Ask, names: &Names) -> Vec<Value> {
    let sees = connection.sees();
    let mut gone = completions::too_many(connection, ask);
    let mut list = vec![];
    for (at, turn) in ask.turns.iter().enumerate() {
        if turn.role == Role::Assistant {
            let mut phase = None;
            for part in &turn.parts {
                match part {
                    Part::Text { text } if !text.is_empty() => {
                        let mut message = json!({"type": "message", "role": "assistant", "content": text});
                        if let Some(phase) = phase.take() {
                            message["phase"] = phase;
                        }
                        list.push(message);
                    }
                    Part::Call { id, tool, input } => list.push(json!({"type": "function_call", "call_id": id, "name": names.safe(tool), "arguments": input.to_string()})),
                    Part::Kept { model, value } if *model == connection.model => {
                        if !value["phase"].is_null() {
                            phase = Some(value["phase"].clone());
                        } else if at >= ask.kept_from {
                            list.push(value.clone());
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }
        let mut words = vec![];
        for part in &turn.parts {
            if let Part::Result { id, failed, content: inner, .. } = part {
                let mut output = content(inner, sees, &mut gone);
                if *failed {
                    output.insert(0, json!({"type": "input_text", "text": "Error:"}));
                }
                // Words alone go as one text, which every service with this protocol takes.
                let plain = output.iter().all(|o| o["type"] == "input_text");
                let output = if plain {
                    let text = output.iter().filter_map(|o| o["text"].as_str()).collect::<Vec<_>>().join("\n");
                    if text.is_empty() { json!("(nothing)") } else { text.into() }
                } else {
                    Value::Array(output)
                };
                list.push(json!({"type": "function_call_output", "call_id": id, "output": output}));
            } else {
                words.extend(content(std::slice::from_ref(part), sees, &mut gone));
            }
        }
        if !words.is_empty() {
            list.push(json!({"type": "message", "role": "user", "content": words}));
        }
    }
    list
}

#[derive(Default)]
struct Heard {
    items: Vec<Value>,
    refusal: String,
    said: bool,
    /// The last event, which says how the answer ended. An answer without it broke off.
    whole: Option<Value>,
}

fn count(said: &Value) -> Usage {
    let read = |value: &Value| value.as_u64().unwrap_or(0);
    let input = read(&said["input_tokens"]);
    let cached = read(&said["input_tokens_details"]["cached_tokens"]).min(input);
    let kept = read(&said["input_tokens_details"]["cache_write_tokens"]).min(input - cached);
    Usage { input: input - cached - kept, output: read(&said["output_tokens"]), cached_input: cached, cache_write: kept, ..Usage::default() }
}

fn take(connection: &Connection, heard: &mut Heard, event: &Value, pulse: &Pulse) -> Got<bool> {
    let kind = event["type"].as_str().unwrap_or("");
    match kind {
        "response.output_text.delta" => {
            pulse.say(event["delta"].as_str().unwrap_or(""))?;
            heard.said = true;
        }
        "response.output_item.added" if event["item"]["type"] == "message" && heard.said => pulse.say("\n\n")?,
        "response.refusal.delta" => heard.refusal.push_str(event["delta"].as_str().unwrap_or("")),
        "response.function_call_arguments.delta" | "response.reasoning_summary_text.delta" => pulse.wrote(event["delta"].as_str().unwrap_or("")),
        "response.output_item.done" => heard.items.push(event["item"].clone()),
        "response.completed" | "response.incomplete" => {
            heard.whole = Some(event["response"].clone());
            return Ok(true);
        }
        "response.failed" => {
            pulse.counted(count(&event["response"]["usage"]));
            return Err(fault::inside(connection, &event["response"]["error"]));
        }
        "error" => return Err(fault::inside(connection, if event["error"].is_null() { event } else { &event["error"] })),
        // An answer that did not stream comes as one object.
        "" if event["object"] == "response" || event["output"].is_array() => {
            if !event["error"].is_null() {
                return Err(fault::inside(connection, &event["error"]));
            }
            for part in event["output"].as_array().into_iter().flatten().filter_map(|item| item["content"].as_array()).flatten() {
                pulse.say(part["text"].as_str().unwrap_or(""))?;
            }
            heard.whole = Some(event.clone());
            return Ok(true);
        }
        "" if !event["error"].is_null() => return Err(fault::inside(connection, &event["error"])),
        "" => return Err(Fault::odd(connection)),
        _ => {}
    }
    Ok(false)
}

pub(super) fn ask(connection: &Connection, store: &Store, ask: &Ask, pulse: &Pulse) -> Got<Answer> {
    let names = Names::new(ask.tools);
    let mut body = json!({
        "model": connection.model,
        "stream": true,
        "store": false,
        "include": ["reasoning.encrypted_content"],
        "input": input(connection, ask, &names),
    });
    if !ask.system.trim().is_empty() {
        body["instructions"] = ask.system.into();
    }
    if !ask.tools.is_empty() {
        body["tools"] = ask
            .tools
            .iter()
            .map(|t| json!({"type": "function", "name": names.safe(&t.name), "description": t.description, "parameters": wire::schema(t), "strict": false}))
            .collect();
    }
    if ask.longest.is_some() {
        body["max_output_tokens"] = connection.longest(ask.longest, 0).max(LEAST).into();
    }
    for (key, value) in &connection.extra {
        body[key] = value.clone();
    }
    let url = format!("{}/responses", completions::root(connection)?);
    let mut said = Heard::default();
    let make = || wire::signed(connection, store, Request::post(url.clone()).json(&body));
    wire::stream(connection, &make, pulse, &mut |event| take(connection, &mut said, event, pulse))?;
    let Some(whole) = said.whole else { return Err(Fault::broke_off(connection.who())) };
    let usage = count(&whole["usage"]);
    let items = if said.items.is_empty() { whole["output"].as_array().cloned().unwrap_or_default() } else { said.items };
    let kept = |value: Value| Part::Kept { model: connection.model.clone(), value };
    let (mut parts, mut called) = (vec![], false);
    for (n, item) in items.into_iter().enumerate() {
        match item["type"].as_str().unwrap_or("") {
            "message" => {
                let mut text = String::new();
                for part in item["content"].as_array().into_iter().flatten() {
                    text.push_str(part["text"].as_str().unwrap_or(""));
                    if let Some(no) = part["refusal"].as_str() {
                        said.refusal = no.to_owned();
                    }
                }
                if !text.is_empty() {
                    if !item["phase"].is_null() {
                        parts.push(kept(json!({"phase": item["phase"]})));
                    }
                    parts.push(Part::text(text));
                }
            }
            "function_call" => {
                called = true;
                let id = item["call_id"].as_str().filter(|id| !id.is_empty()).map_or_else(|| format!("call_{}_{n}", ask.turns.len()), str::to_owned);
                let input = wire::arguments(item["arguments"].as_str().unwrap_or(""));
                parts.push(Part::Call { id, tool: names.real(item["name"].as_str().unwrap_or("")).to_owned(), input });
            }
            // Without its seal a thought only names something the service did not keep.
            "reasoning" if item["encrypted_content"].as_str().is_some_and(|s| !s.is_empty()) => {
                parts.push(kept(json!({"type": "reasoning", "id": item["id"], "summary": item["summary"], "encrypted_content": item["encrypted_content"]})));
            }
            _ => {}
        }
    }
    let stop = match whole["incomplete_details"]["reason"].as_str() {
        Some("max_output_tokens") => Stop::Length,
        Some("content_filter") => Stop::Refused("A content filter stopped the answer.".into()),
        Some(other) => return Err(Fault::new(State::Refused, connection.who(), format!("{} did not finish the answer: {}.", connection.who(), other.replace('_', " ")))),
        None if called => Stop::Tools,
        None if !said.refusal.is_empty() => Stop::Refused(crate::net::shorten(&said.refusal, 300)),
        None => Stop::End,
    };
    Ok(Answer { parts, stop, usage })
}
