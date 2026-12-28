//! Chat completions as OpenAI made them, which Ollama, LM Studio and most other servers speak.

use super::wire::{self, Names, Pulse};
use super::{Abilities, Answer, Ask, Connection, Fault, Got, ModelInfo, Part, Prices, Protocol, Role, State, Stop, Usage, fault};
use crate::credentials::Store;
use crate::net::{self, Request};
use serde_json::{Map, Value, json};

/// The address up to the version. An address without a path gets the usual `/v1`.
pub(super) fn root(connection: &Connection) -> Got<String> {
    let base = connection.url("")?;
    let path = base.split_once("://").and_then(|(_, rest)| rest.split_once('/')).map_or("", |(_, path)| path);
    Ok(if path.trim_matches('/').is_empty() { format!("{}/v1", base.trim_end_matches('/')) } else { base })
}

fn picture(part: &Part) -> Option<Value> {
    match part {
        Part::Picture { mime, data, .. } => Some(json!({"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{data}")}})),
        _ => None,
    }
}

/// How many pictures from the start of the talk stay out, for a service that takes only a few in one request.
pub(super) fn too_many(connection: &Connection, ask: &Ask) -> u64 {
    let all: u64 = ask.turns.iter().flat_map(|t| &t.parts).map(|p| p.weight().1).sum();
    if connection.quirks.most_pictures == 0 || !connection.sees() { 0 } else { all.saturating_sub(u64::from(connection.quirks.most_pictures)) }
}

/// The pictures that go, after the first `gone` of the whole talk. Says whether one of these was left out.
fn newest(pictures: Vec<&Part>, gone: &mut u64) -> (Vec<Value>, bool) {
    let before = pictures.len();
    let left = (*gone).min(before as u64);
    *gone -= left;
    (pictures.into_iter().skip(left as usize).filter_map(picture).collect(), left > 0)
}

/// What a model added to its answer that has to go back with it, such as its thoughts.
fn kept<'a>(turn: &'a super::Turn, connection: &'a Connection) -> impl Iterator<Item = &'a Value> {
    turn.parts.iter().filter_map(|part| match part {
        Part::Kept { model, value } if *model == connection.model => Some(value),
        _ => None,
    })
}

fn messages(connection: &Connection, ask: &Ask, names: &Names) -> Vec<Value> {
    let sees = connection.sees();
    let mut gone = too_many(connection, ask);
    let mut list = vec![];
    if !ask.system.trim().is_empty() {
        list.push(json!({"role": "system", "content": ask.system}));
    }
    for (at, turn) in ask.turns.iter().enumerate() {
        if turn.role == Role::Assistant {
            let text = turn.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n\n");
            let mut calls = vec![];
            for part in &turn.parts {
                if let Part::Call { id, tool, input } = part {
                    let mut call = json!({"id": id, "type": "function", "function": {"name": names.safe(tool), "arguments": input.to_string()}});
                    // What a server added to a call, such as a seal on its thoughts, goes back with it.
                    for value in kept(turn, connection).filter(|value| value["call"] == *id) {
                        for (key, more) in value["fields"].as_object().into_iter().flatten() {
                            call[key] = more.clone();
                        }
                    }
                    calls.push(call);
                }
            }
            if text.is_empty() && calls.is_empty() {
                continue;
            }
            let mut message = json!({"role": "assistant", "content": if text.is_empty() { Value::Null } else { text.into() }});
            let called = !calls.is_empty();
            if called {
                message["tool_calls"] = calls.into();
            }
            for (key, more) in kept(turn, connection).filter_map(|value| value["message"].as_object()).flatten() {
                // Thoughts with a seal hold only while the tools and the start of the talk are the same.
                if key != "reasoning_details" || at >= ask.kept_from {
                    message[key] = more.clone();
                }
            }
            // An answer of another model has no thoughts to give back, but the field must be there.
            if called && connection.quirks.keep_reasoning && message["reasoning_content"].is_null() {
                message["reasoning_content"] = "".into();
            }
            list.push(message);
            continue;
        }
        let (mut words, mut shown) = (vec![], vec![]);
        for part in &turn.parts {
            match part {
                Part::Result { id, failed, content, .. } => {
                    let (mut text, pictures) = wire::flat(content, sees);
                    let (pictures, left_out) = newest(pictures, &mut gone);
                    if left_out {
                        text = format!("{}\n{text}", wire::LEFT_OUT).trim_end().to_owned();
                    }
                    let text = if text.is_empty() { "(nothing)".to_owned() } else { text };
                    let text = if *failed { format!("Error: {text}") } else { text };
                    if connection.quirks.pictures_in_results && !pictures.is_empty() {
                        let mut content = vec![json!({"type": "text", "text": text})];
                        content.extend(pictures);
                        list.push(json!({"role": "tool", "tool_call_id": id, "content": content}));
                        continue;
                    }
                    list.push(json!({"role": "tool", "tool_call_id": id, "content": text}));
                    // Most servers take pictures only from the user, so the pictures of a result follow it.
                    shown.extend(pictures);
                }
                Part::Text { text } if !text.is_empty() => words.push(text.clone()),
                Part::Picture { .. } if sees => {
                    let (pictures, left_out) = newest(vec![part], &mut gone);
                    shown.extend(pictures);
                    if left_out {
                        words.push(wire::LEFT_OUT.into());
                    }
                }
                Part::Picture { .. } => words.push(wire::UNSEEN.into()),
                _ => {}
            }
        }
        if !shown.is_empty() {
            let note = if words.is_empty() { "The pictures of the results above, in their order.".to_owned() } else { words.join("\n\n") };
            let mut content = vec![json!({"type": "text", "text": note})];
            content.append(&mut shown);
            list.push(json!({"role": "user", "content": content}));
        } else if !words.is_empty() {
            list.push(json!({"role": "user", "content": words.join("\n\n")}));
        }
    }
    list
}

#[derive(Default)]
struct Called {
    index: u64,
    id: String,
    name: String,
    arguments: String,
    more: Map<String, Value>,
}

#[derive(Default)]
struct Heard {
    text: String,
    /// Thoughts as plain words, and thoughts as pieces with a seal. Each only from services that send them.
    thoughts: String,
    details: Vec<Value>,
    calls: Vec<Called>,
    stop: String,
    usage: Usage,
}

/// Joins the pieces in which a sealed thought arrives.
fn detail(details: &mut Vec<Value>, piece: &Value) {
    let same = |d: &Value| d["type"] == piece["type"] && d["index"] == piece["index"] && !d["index"].is_null();
    match (details.last_mut().filter(|d| same(d)), piece.as_object()) {
        (Some(open), Some(more)) => {
            for (key, value) in more {
                match (&mut open[key], value) {
                    (Value::String(old), Value::String(new)) if matches!(key.as_str(), "text" | "summary" | "data") => old.push_str(new),
                    (_, Value::Null) => {}
                    (old, new) => *old = new.clone(),
                }
            }
        }
        _ => details.push(piece.clone()),
    }
}

fn take(connection: &Connection, heard: &mut Heard, event: &Value, pulse: &Pulse) -> Got<bool> {
    if !event["error"].is_null() {
        return Err(fault::inside(connection, &event["error"]));
    }
    if let Some(read) = event["usage"]["prompt_tokens"].as_u64() {
        let cached = event["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0).min(read);
        heard.usage.input = read - cached;
        heard.usage.cached_input = cached;
        heard.usage.output = event["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        pulse.counted(heard.usage);
    }
    let choice = &event["choices"][0];
    if !choice["error"].is_null() {
        return Err(fault::inside(connection, &choice["error"]));
    }
    let part = if choice["delta"].is_object() { &choice["delta"] } else { &choice["message"] };
    if let Some(thought) = part["reasoning_content"].as_str() {
        pulse.wrote(thought);
        heard.thoughts.push_str(thought);
    }
    for piece in part["reasoning_details"].as_array().into_iter().flatten() {
        detail(&mut heard.details, piece);
    }
    if let Some(text) = part["content"].as_str() {
        heard.text.push_str(text);
        pulse.say(text)?;
    }
    for (n, call) in part["tool_calls"].as_array().into_iter().flatten().enumerate() {
        let index = call["index"].as_u64().unwrap_or(n as u64);
        let id = call["id"].as_str().unwrap_or("");
        let known = heard.calls.iter().rposition(|c| c.index == index && (id.is_empty() || c.id.is_empty() || c.id == id));
        let at = known.unwrap_or_else(|| {
            heard.calls.push(Called { index, ..Default::default() });
            heard.calls.len() - 1
        });
        let found = &mut heard.calls[at];
        if !id.is_empty() {
            found.id = id.to_owned();
        }
        if found.name.is_empty() {
            found.name = call["function"]["name"].as_str().unwrap_or("").to_owned();
        }
        match &call["function"]["arguments"] {
            Value::String(more) => {
                pulse.wrote(more);
                found.arguments.push_str(more);
            }
            Value::Object(whole) => found.arguments = Value::Object(whole.clone()).to_string(),
            _ => {}
        }
        for (key, value) in call.as_object().into_iter().flatten() {
            if !matches!(key.as_str(), "index" | "id" | "type" | "function") && !value.is_null() {
                found.more.insert(key.clone(), value.clone());
            }
        }
    }
    if let Some(stop) = choice["finish_reason"].as_str() {
        heard.stop = stop.to_owned();
    }
    Ok(false)
}

pub(super) fn ask(connection: &Connection, store: &Store, ask: &Ask, pulse: &Pulse) -> Got<Answer> {
    let (names, quirks) = (Names::new(ask.tools), &connection.quirks);
    let mut body = json!({"model": connection.model, "stream": true, "messages": messages(connection, ask, &names)});
    if !quirks.no_stream_options {
        body["stream_options"] = json!({"include_usage": true});
    }
    if !ask.tools.is_empty() {
        body["tools"] = ask
            .tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": names.safe(&t.name), "description": t.description, "parameters": wire::schema(t)}}))
            .collect();
    }
    if ask.longest.is_some() {
        let field = if quirks.limit_field.trim().is_empty() { "max_tokens" } else { quirks.limit_field.trim() };
        body[field] = connection.longest(ask.longest, 0).into();
    }
    for (key, value) in &connection.extra {
        body[key] = value.clone();
    }
    let url = format!("{}/chat/completions", root(connection)?);
    let mut said = Heard::default();
    let make = || wire::signed(connection, store, Request::post(url.clone()).json(&body));
    wire::stream(connection, &make, pulse, &mut |event| take(connection, &mut said, event, pulse))?;
    let mut parts = vec![];
    let mut message = Map::new();
    if connection.quirks.keep_reasoning && !said.thoughts.is_empty() {
        message.insert("reasoning_content".into(), said.thoughts.into());
    }
    if !said.details.is_empty() {
        message.insert("reasoning_details".into(), said.details.into());
    }
    if !said.text.is_empty() {
        parts.push(Part::text(said.text));
    }
    let stop = match said.stop.as_str() {
        "length" => Stop::Length,
        "content_filter" => Stop::Refused("A content filter stopped the answer.".into()),
        "error" => return Err(Fault::new(State::ServiceBroken, connection.who(), format!("{} stopped in the middle with an error. Try again.", connection.who()))),
        _ if said.calls.is_empty() => Stop::End,
        _ => Stop::Tools,
    };
    if stop == Stop::Tools {
        for (n, made) in said.calls.into_iter().enumerate() {
            let id = if made.id.is_empty() { format!("call_{}_{n}", ask.turns.len()) } else { made.id };
            parts.push(Part::Call { id: id.clone(), tool: names.real(&made.name).to_owned(), input: wire::arguments(&made.arguments) });
            if !made.more.is_empty() {
                parts.push(Part::Kept { model: connection.model.clone(), value: json!({"call": id, "fields": made.more}) });
            }
        }
    }
    if !message.is_empty() && !parts.is_empty() {
        parts.push(Part::Kept { model: connection.model.clone(), value: json!({"message": message}) });
    }
    Ok(Answer { parts, stop, usage: said.usage })
}

/// A price per token, written as a number or as text, as a price per million.
fn per_token(value: &Value) -> Option<f64> {
    let price = value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())?;
    (price.is_finite() && price >= 0.0).then_some(price * 1_000_000.0)
}

/// One model of a list. Services say what a model can do in many places, so each known place is looked at. What is not
/// said stays unknown.
fn listed(entry: &Value) -> Option<ModelInfo> {
    let id = ["id", "key"].iter().find_map(|k| entry[*k].as_str()).filter(|id| !id.is_empty())?.to_owned();
    let has = |list: &Value, word: &str| list.as_array().is_some_and(|l| l.iter().any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(word))));
    let can = &entry["capabilities"];
    // Models for sound, pictures or numbers cannot hold a talk. They are left out where the list itself says so.
    let kind = entry["type"].as_str().or_else(|| entry["object"].as_str()).unwrap_or("").to_ascii_lowercase();
    let other = ["embed", "image", "audio", "video", "rerank", "moderation", "transcribe", "decision"].iter().any(|k| kind.contains(k));
    let outputs = &entry["architecture"]["output_modalities"];
    if other || id.contains("embed") || can["completion_chat"] == false || entry["supports_chat"] == false || (outputs.is_array() && !has(outputs, "text")) {
        return None;
    }
    // A list of words that lacks one says no. A yes or no says so itself.
    let inputs = [&entry["architecture"]["input_modalities"], &entry["input_modalities"]].into_iter().find(|l| l.is_array());
    let pictures = inputs
        .map(|l| has(l, "image"))
        .or_else(|| can["vision"].as_bool())
        .or_else(|| entry["supports_image_input"].as_bool())
        .or_else(|| can.is_array().then(|| has(can, "vision")))
        .or_else(|| has(&entry["tags"], "vision").then_some(true));
    let tools = (can["function_calling"].as_bool())
        .or_else(|| can["trained_for_tool_use"].as_bool())
        .or_else(|| entry["supports_tools"].as_bool())
        .or_else(|| entry["supported_parameters"].as_array().filter(|l| !l.is_empty()).map(|_| has(&entry["supported_parameters"], "tools")))
        .or_else(|| (has(can, "tool_use") || has(can, "tools") || has(can, "tool-use")).then_some(true));
    // Prices are read only where the unit is certain: `prompt` and `completion` per token.
    let (input, output) = (per_token(&entry["pricing"]["prompt"]), per_token(&entry["pricing"]["completion"]));
    let prices = match (input, output) {
        (Some(_), Some(_)) => Prices {
            input,
            output,
            cached_input: per_token(&entry["pricing"]["input_cache_read"]),
            cache_write: per_token(&entry["pricing"]["input_cache_write"]),
            currency: String::new(),
            source: Prices::LISTED.into(),
        },
        _ => Prices::default(),
    };
    // What is loaded may read less than the model could.
    let loaded = entry["loaded_instances"].as_array().and_then(|l| l.iter().filter_map(|i| i["config"]["context_length"].as_u64()).min());
    let number = |names: &[&str], from: &Value| names.iter().find_map(|k| from[*k].as_u64()).filter(|n| *n > 0);
    let context = loaded
        .or_else(|| number(&["loaded_context_length", "context_length", "context_window", "max_context_length", "max_input_tokens", "max_model_len"], entry))
        .or_else(|| number(&["n_ctx", "n_ctx_train"], &entry["meta"]));
    let output = number(&["max_output_tokens", "max_completion_tokens"], entry).or_else(|| number(&["max_completion_tokens"], &entry["top_provider"]));
    Some(ModelInfo { id, abilities: Abilities { pictures, tools, context, output }, prices })
}

/// The entries of a list, in each of the shapes services use.
fn entries(list: &Value) -> Option<&Vec<Value>> {
    list["data"].as_array().or_else(|| list["models"].as_array()).or_else(|| list.as_array())
}

pub(super) fn models(connection: &Connection, store: &Store, go: &dyn Fn() -> bool) -> Got<Vec<ModelInfo>> {
    let base = root(connection)?;
    let origin = net::origin(&base).map(|(origin, _)| origin).unwrap_or_default();
    let ask = |url: String| wire::look(connection, wire::signed(connection, store, Request::get(url))?, go);
    // LM Studio says more about its models on its own paths, on the newer one most.
    if connection.protocol == Protocol::LmStudio {
        for path in ["/api/v1/models", "/api/v0/models"] {
            match ask(format!("{origin}{path}")) {
                Ok(list) if entries(&list).is_some() => {
                    let read = |m: &Value| {
                        let mut info = listed(m)?;
                        if let (false, Some(kind @ ("vlm" | "llm"))) = (m["capabilities"].is_object(), m["type"].as_str()) {
                            info.abilities.pictures = Some(kind == "vlm");
                        }
                        Some(info)
                    };
                    return Ok(entries(&list).into_iter().flatten().filter_map(read).collect());
                }
                Err(e) if !matches!(e.state, State::AddressWrong) => return Err(e),
                _ => {}
            }
        }
    }
    let list = ask(format!("{base}/models"))?;
    let mut found: Vec<ModelInfo> = entries(&list).ok_or_else(|| Fault { formed: true, ..Fault::odd(connection) })?.iter().filter_map(listed).collect();
    if connection.protocol == Protocol::Ollama {
        // Ollama says what a model can do only when asked about each. On this computer that costs nothing.
        let few = if connection.local() { 60 } else { 0 };
        let mut asked = 0;
        for info in &mut found {
            if asked >= few && info.id != connection.model {
                continue;
            }
            asked += 1;
            let request = wire::signed(connection, store, Request::post(format!("{origin}/api/show")).json(&json!({"model": info.id})))?;
            let shown = match wire::look(connection, request, go) {
                Ok(shown) => shown,
                Err(e) if e.state == State::Stopped => return Err(e),
                Err(_) => continue,
            };
            let Some(can) = shown["capabilities"].as_array() else { continue };
            let has = |word: &str| can.iter().any(|c| c == word);
            info.abilities.pictures = Some(has("vision"));
            info.abilities.tools = Some(has("tools"));
            info.abilities.context = shown["model_info"].as_object().and_then(|m| m.iter().find(|(k, _)| k.ends_with(".context_length"))?.1.as_u64());
        }
    }
    Ok(found)
}

/// How much Ollama really reads at once for the model that runs now. It sets this by the memory of the computer, and
/// it is often far less than the model could read.
pub(super) fn running_context(connection: &Connection, store: &Store) -> Option<u64> {
    let origin = net::origin(&connection.url("").ok()?).map(|(origin, _)| origin)?;
    let list = wire::look(connection, wire::signed(connection, store, Request::get(format!("{origin}/api/ps"))).ok()?, &|| true).ok()?;
    let same = |m: &&Value| ["model", "name"].iter().any(|k| m[*k].as_str().is_some_and(|n| n == connection.model || n.trim_end_matches(":latest") == connection.model));
    list["models"].as_array()?.iter().find(same)?["context_length"].as_u64().filter(|n| *n > 0)
}
