//! A stand-in for a language model service, for tests and trials only. It is never part of the app. On one port it
//! speaks Anthropic messages, chat completions (with the model lists of Ollama and LM Studio), OpenAI responses and
//! the language model path of the Vouy gateway. It follows a script, records what it was sent and reports usage.
//!
//! The script is JSON: `{"key": "...", "models": [{"id", "pictures", "tools", "context", "output"}], "turns": [...]}`.
//! A turn answers one chat request and may hold: `text`, `calls` (`[{"tool", "input"}]`, where a text value
//! `"$result:/pointer"` is taken from the newest tool result that has it), `usage` (`{"input", "output", "cached"}`),
//! `expect_pictures` and `expect_text` (the request is refused when they are missing), `error` (a status) with
//! `message`, `code`, `retry_after` and `body` (the whole error as it is), `slow_ms`, `break` (the stream stops in the
//! middle), `fault` (an error inside the stream), `broken_arguments`, `thinks` (thoughts that have to come back),
//! `stop` (`length`, `refusal`, `context`, `pause`) and `repeat` (play the turn that many times).
//! With `"strict_models": true` a chat request for a model that `models` does not list gets a 404, as real services give.
//!
//! A request whose only tool is `ready` is the trial of a new connection: it plays a turn, and the call to `ready` is
//! added, unless the model of the script has `"tools": false` (then the tool is refused) or `"tools": "words"` (then it
//! answers in words). The picture with a number, which the trial shows to find out whether a model sees, plays no turn:
//! the stand-in reads the number when the model of the script has `"pictures": true`.
//!
//! `"service": "openai"` and the like make it as particular as that service is, by its own pages and specifications of
//! 2026-12-24: see [`habits`]. No real service was asked, so this shows how the app treats what the pages say.
#![allow(dead_code)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One chat request as it arrived.
#[derive(Clone, Debug)]
pub struct Seen {
    pub path: String,
    /// `anthropic`, `completions`, `responses` or `gateway`.
    pub protocol: &'static str,
    pub headers: Vec<(String, String)>,
    pub body: Value,
    /// Pictures anywhere in the request.
    pub pictures: usize,
    /// Pictures after the last answer of the model, which are the new ones.
    pub new_pictures: usize,
    pub tools: Vec<String>,
    /// Characters of the body without the data of pictures.
    pub chars: usize,
}

impl Seen {
    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v.as_str())
    }

    /// Everything in the request as one text, to look for words in.
    pub fn text(&self) -> String {
        strip(&self.body).to_string()
    }

    /// The texts of tool results in the request, oldest first.
    pub fn results(&self) -> Vec<String> {
        results(self.protocol, &self.body)
    }
}

struct Inner {
    script: Value,
    at: Mutex<(usize, u64)>,
    seen: Mutex<Vec<Seen>>,
    looks: Mutex<Vec<Seen>>,
    listed: Mutex<usize>,
    knocks: Mutex<Vec<(String, String)>>,
    stop: AtomicBool,
}

pub struct StandIn {
    address: String,
    inner: Arc<Inner>,
}

impl StandIn {
    pub fn start(script: Value) -> StandIn {
        StandIn::start_on(0, script).expect("a free port")
    }

    pub fn start_on(port: u16, script: Value) -> std::io::Result<StandIn> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let address = format!("http://{}", listener.local_addr()?);
        let mut script = script;
        for (habit, value) in habits(script["service"].as_str().unwrap_or("")).as_object().into_iter().flatten() {
            if script[habit].is_null() {
                script[habit] = value.clone();
            }
        }
        let inner = Arc::new(Inner { script, at: Mutex::new((0, 0)), seen: Mutex::default(), looks: Mutex::default(), listed: Mutex::new(0), knocks: Mutex::default(), stop: AtomicBool::new(false) });
        let shared = inner.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if shared.stop.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let shared = shared.clone();
                std::thread::spawn(move || serve(&shared, stream));
            }
        });
        Ok(StandIn { address, inner })
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// The chat requests so far, in order.
    pub fn seen(&self) -> Vec<Seen> {
        self.inner.seen.lock().unwrap().clone()
    }

    /// The requests that showed the picture with a number.
    pub fn looks(&self) -> Vec<Seen> {
        self.inner.looks.lock().unwrap().clone()
    }

    /// How often a model list was asked for.
    pub fn listed(&self) -> usize {
        *self.inner.listed.lock().unwrap()
    }

    /// Whether a key came with any request, also one that was refused.
    pub fn was_given(&self, key: &str) -> bool {
        self.inner.knocks.lock().unwrap().iter().any(|(_, value)| value.contains(key))
    }

    /// Turns of the script that were not played yet.
    pub fn left(&self) -> usize {
        let turns = self.inner.script["turns"].as_array().map_or(0, Vec::len);
        turns.saturating_sub(self.inner.at.lock().unwrap().0)
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.address.trim_start_matches("http://"));
    }
}

/// What sets a service apart, as its pages and specifications say. Any of these can also be set in a script by itself.
fn habits(service: &str) -> Value {
    match service {
        // `limit` is the only field it takes for the longest answer, `least` the shortest it takes.
        "openai" => json!({"list": "plain", "limit": "max_completion_tokens", "least": 16, "wants_responses": true}),
        "azure" => json!({"list": "plain", "limit": "max_completion_tokens", "least": 16, "key_header": "api-key"}),
        "xai" => json!({"list": "plain", "least": 16}),
        "anthropic" => json!({"list": "anthropic"}),
        "gemini" => json!({"list": "plain", "limit": "max_tokens"}),
        "openrouter" => json!({"list": "openrouter", "limit": "max_completion_tokens", "least": 16, "open_list": true}),
        "groq" => json!({"list": "groq", "limit": "max_completion_tokens", "most_pictures": 3}),
        "mistral" => json!({"list": "mistral", "limit": "max_tokens", "forbids": ["stream_options"], "user_after_tool": false}),
        "deepseek" => json!({"list": "deepseek", "limit": "max_tokens", "wants_thoughts": true}),
        "together" => json!({"list": "together", "limit": "max_tokens"}),
        "fireworks" => json!({"list": "fireworks", "one_limit": true}),
        "ollama_cloud" => json!({"list": "plain"}),
        "ollama" => json!({"list": "plain", "limit": "max_tokens"}),
        "lmstudio" => json!({"list": "lmstudio"}),
        "llamacpp" => json!({"list": "llamacpp"}),
        "vllm" => json!({"list": "vllm"}),
        _ => json!({}),
    }
}

/// Why a particular service would refuse this request: the status and the body of the refusal.
fn particular(script: &Value, protocol: &str, body: &Value) -> Option<(u16, Value)> {
    let refuse = |status: u16, message: String| Some((status, error_body(protocol, status, &message)));
    let limits: Vec<&str> = ["max_tokens", "max_completion_tokens", "max_output_tokens"].into_iter().filter(|f| !body[*f].is_null()).collect();
    if let Some(field) = script["forbids"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|f| !body[*f].is_null()) {
        return Some((422, json!({"detail": [{"type": "extra_forbidden", "loc": ["body", field], "msg": "Extra inputs are not permitted", "input": body[field]}]})));
    }
    if protocol == "completions" {
        if script["wants_responses"] == true && body["tools"].is_array() {
            return refuse(400, "Function tools with reasoning are not supported for this model in /v1/chat/completions. Use /v1/responses instead.".into());
        }
        if let (Some(only), Some(other)) = (script["limit"].as_str(), limits.iter().find(|f| Some(**f) != script["limit"].as_str())) {
            return refuse(400, format!("Unsupported parameter: '{other}' is not supported with this model. Use '{only}' instead."));
        }
        if script["one_limit"] == true && limits.len() > 1 {
            return refuse(400, "Only one of max_tokens and max_completion_tokens may be set.".into());
        }
        let list = messages(protocol, body);
        for (at, message) in list.iter().enumerate() {
            let calls = message["tool_calls"].as_array().map_or(0, Vec::len);
            let answers = list[at + 1..].iter().take_while(|m| m["role"] == "tool").count();
            if calls > 0 && answers < calls {
                return refuse(400, "An assistant message with 'tool_calls' must be followed by tool messages responding to each 'tool_call_id'.".into());
            }
            if calls > 0 && script["wants_thoughts"] == true && !message["reasoning_content"].is_string() {
                return refuse(400, "The `reasoning_content` in the thinking mode must be passed back to the API.".into());
            }
            if script["user_after_tool"] == false && message["role"] == "user" && at > 0 && list[at - 1]["role"] == "tool" {
                return refuse(400, "Unexpected role 'user' after role 'tool'".into());
            }
        }
    }
    if protocol == "responses" {
        let list = messages(protocol, body);
        let called = |id: &Value| list.iter().any(|m| m["type"] == "function_call" && m["call_id"] == *id);
        if let Some(lost) = list.iter().find(|m| m["type"] == "function_call_output" && !called(&m["call_id"])) {
            return refuse(400, format!("No tool call found for function call output with call_id {}.", lost["call_id"]));
        }
        if body["store"] != false {
            return refuse(400, "The stand-in wants store to be false: the talk of a person must not be kept at a service.".into());
        }
    }
    if let (Some(least), Some(asked)) = (script["least"].as_u64(), limits.first().and_then(|f| body[*f].as_u64()))
        && asked < least
    {
        return refuse(400, format!("Invalid '{}': integer below minimum value. Expected a value >= {least}, but got {asked} instead.", limits[0]));
    }
    if let Some(most) = script["most_pictures"].as_u64()
        && pictures_in(body) as u64 > most
    {
        return refuse(400, format!("Too many images provided. This model supports up to {most} images."));
    }
    None
}

/// The number in the picture of a trial, read from its dots, or None when this is another picture.
fn number_in(png: &[u8]) -> Option<String> {
    const SHAPES: [(char, [u8; 7]); 6] = [
        ('2', [14, 17, 1, 6, 8, 16, 31]),
        ('3', [30, 1, 1, 14, 1, 1, 30]),
        ('4', [2, 6, 10, 18, 31, 2, 2]),
        ('5', [31, 16, 30, 1, 1, 17, 14]),
        ('7', [31, 1, 2, 4, 8, 8, 8]),
        ('9', [14, 17, 17, 15, 1, 2, 12]),
    ];
    let four = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?) as usize);
    let (wide, high) = (four(16)?, four(20)?);
    let start = 8 + 25 + 8;
    let data = png.get(start..start + four(33)?)?;
    // Blocks that are stored as they are, after two bytes of head.
    let (mut rows, mut at) = (vec![], 2);
    loop {
        let size = u16::from_le_bytes([*data.get(at + 1)?, *data.get(at + 2)?]) as usize;
        rows.extend_from_slice(data.get(at + 5..at + 5 + size)?);
        if data[at] & 1 == 1 {
            break;
        }
        at += 5 + size;
    }
    let dark = |dx: usize, dy: usize| rows.get((dy * 10 + 5) * (wide + 1) + 1 + dx * 10 + 5).is_some_and(|p| *p < 128);
    let digits = (wide / 10 - 2) / 7;
    (high == 110).then_some(())?;
    (0..digits).map(|n| {
        let shape: Vec<u8> = (0..7).map(|y| (0..5).fold(0, |bits, x| bits << 1 | u8::from(dark(2 + n * 7 + x, 2 + y)))).collect();
        SHAPES.iter().find(|(_, s)| s[..] == shape[..]).map(|(c, _)| *c)
    }).collect()
}

/// The data of the first picture of a request.
fn first_picture(value: &Value) -> Option<Vec<u8>> {
    let text = match value {
        Value::Object(map) => return map.values().find_map(first_picture),
        Value::Array(list) => return list.iter().find_map(first_picture),
        Value::String(text) => text,
        _ => return None,
    };
    let data = text.rsplit(',').next().unwrap_or(text);
    if !data.starts_with("iVBOR") {
        return None;
    }
    let mut out = vec![];
    let (mut bits, mut held) = (0u32, 0);
    for c in data.bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => break,
        };
        bits = bits << 6 | u32::from(six);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    Some(out)
}

/// The body without the data of pictures.
fn strip(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let picture = map.get("type").is_some_and(|t| t == "base64" || t == "data") || map.get("url").and_then(Value::as_str).is_some_and(|u| u.starts_with("data:"));
            map.iter()
                .map(|(k, v)| {
                    let hidden = (picture && (k == "data" || k == "url") && v.is_string()) || (k == "image_url" && v.as_str().is_some_and(|u| u.starts_with("data:")));
                    (k.clone(), if hidden { json!("(picture data)") } else { strip(v) })
                })
                .collect::<serde_json::Map<_, _>>()
                .into()
        }
        Value::Array(list) => list.iter().map(strip).collect(),
        other => other.clone(),
    }
}

fn pictures_in(value: &Value) -> usize {
    match value {
        Value::Object(map) => {
            let here = match map.get("type").and_then(Value::as_str) {
                Some("image" | "image_url" | "input_image") => 1,
                Some("file") if map.get("mediaType").and_then(Value::as_str).is_some_and(|m| m.starts_with("image/")) => 1,
                _ => 0,
            };
            here + map.values().map(pictures_in).sum::<usize>()
        }
        Value::Array(list) => list.iter().map(pictures_in).sum(),
        _ => 0,
    }
}

fn messages<'a>(protocol: &str, body: &'a Value) -> &'a [Value] {
    let list = match protocol {
        "gateway" => &body["prompt"],
        "responses" => &body["input"],
        _ => &body["messages"],
    };
    list.as_array().map_or(&[], Vec::as_slice)
}

fn results(protocol: &str, body: &Value) -> Vec<String> {
    let mut found = vec![];
    let text_of = |content: &Value| match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    };
    for message in messages(protocol, body) {
        match protocol {
            "anthropic" => {
                for block in message["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
                    found.push(text_of(&block["content"]));
                }
            }
            "completions" if message["role"] == "tool" => found.push(text_of(&message["content"])),
            "responses" if message["type"] == "function_call_output" => found.push(text_of(&message["output"])),
            "gateway" if message["role"] == "tool" => {
                for block in message["content"].as_array().into_iter().flatten() {
                    found.push(text_of(&block["output"]["value"]));
                }
            }
            _ => {}
        }
    }
    found
}

/// Fills `$result:/pointer` values from the newest tool result that is JSON and has the pointer.
fn fill(input: &Value, results: &[String]) -> Value {
    match input {
        Value::String(text) => match text.strip_prefix("$result:") {
            Some(pointer) => {
                // A result may come with words or marks around its data.
                let data = |r: &String| serde_json::from_str::<Value>(r.get(r.find('{')?..=r.rfind('}')?)?).ok();
                results.iter().rev().filter_map(data).filter_map(|r| r.pointer(pointer).cloned()).next().unwrap_or(Value::Null)
            }
            None => input.clone(),
        },
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), fill(v, results))).collect::<serde_json::Map<_, _>>().into(),
        Value::Array(list) => list.iter().map(|v| fill(v, results)).collect(),
        other => other.clone(),
    }
}

struct Asked {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Asked {
    fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v.as_str())
    }
}

fn read(stream: &TcpStream) -> Option<Asked> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let (method, path) = (words.next()?.to_owned(), words.next()?.to_owned());
    let mut headers = vec![];
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_owned(), value.trim().to_owned()));
        }
    }
    let length = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse::<usize>().ok()).unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Asked { method, path, headers, body })
}

fn send_json(stream: &mut TcpStream, status: u16, more: &str, value: &Value) {
    let body = value.to_string();
    let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{more}Connection: close\r\n\r\n{body}", body.len());
}

fn error_body(protocol: &str, status: u16, message: &str) -> Value {
    let kind = match status {
        401 => "authentication_error",
        429 => "rate_limit_error",
        529 => "overloaded_error",
        400 => "invalid_request_error",
        _ => "api_error",
    };
    match protocol {
        "anthropic" => json!({"type": "error", "error": {"type": kind, "message": message}}),
        _ => json!({"error": {"message": message, "type": kind}}),
    }
}

fn serve(inner: &Inner, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Some(asked) = read(&stream) else { return };
    inner.knocks.lock().unwrap().extend(asked.headers.iter().cloned());
    let path = asked.path.split('?').next().unwrap_or("").to_owned();
    let protocol = if path.ends_with("/messages") {
        "anthropic"
    } else if path.ends_with("/chat/completions") {
        "completions"
    } else if path.ends_with("/responses") {
        "responses"
    } else if path.ends_with("/language-model") {
        "gateway"
    } else {
        ""
    };
    let script = &inner.script;
    if script["html"] == true {
        let page = "<html><body>Welcome</body></html>";
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        return;
    }
    let speaks = script["speaks"].as_array();
    if !protocol.is_empty() && speaks.is_some_and(|l| !l.iter().any(|p| p == protocol)) {
        return send_json(&mut stream, 404, "", &json!({"error": {"message": format!("Invalid URL (POST {path})"), "type": "invalid_request_error"}}));
    }
    let key = script["key"].as_str().unwrap_or("");
    let given = match script["key_header"].as_str() {
        Some(own) => vec![asked.header(own).to_owned()],
        None => vec![asked.header("x-api-key").to_owned(), asked.header("authorization").trim_start_matches("Bearer ").to_owned()],
    };
    let open = protocol.is_empty() && script["open_list"] == true;
    if !open && !key.is_empty() && !given.iter().any(|g| g == key) {
        let shape = if asked.header("anthropic-version").is_empty() { "completions" } else { "anthropic" };
        return send_json(&mut stream, 401, "", &error_body(shape, 401, "The key is not valid."));
    }
    if protocol.is_empty()
        && let Some(status) = script["list_error"].as_u64()
    {
        *inner.listed.lock().unwrap() += 1;
        return send_json(&mut stream, status as u16, "", &error_body("completions", status as u16, "The list is not to be had."));
    }
    if protocol.is_empty() {
        *inner.listed.lock().unwrap() += 1;
        return match list(inner, &asked, &path) {
            Some(value) => send_json(&mut stream, 200, "", &value),
            None => send_json(&mut stream, 404, "", &json!({"error": {"message": "There is nothing at this path."}})),
        };
    }
    let body: Value = serde_json::from_slice(&asked.body).unwrap_or(Value::Null);
    let list = messages(protocol, &body);
    let last_answer = list.iter().rposition(|m| m["role"] == "assistant" || m["type"] == "function_call").map_or(0, |at| at + 1);
    let new_pictures = list[last_answer..].iter().map(pictures_in).sum();
    let tool_name = |t: &Value| t["name"].as_str().or_else(|| t["function"]["name"].as_str()).unwrap_or("").to_owned();
    let seen = Seen {
        path: path.clone(),
        protocol,
        headers: asked.headers.clone(),
        pictures: pictures_in(&body),
        new_pictures,
        tools: body["tools"].as_array().into_iter().flatten().map(tool_name).collect(),
        chars: strip(&body).to_string().chars().count(),
        body: body.clone(),
    };
    let wanted = body["model"].as_str().unwrap_or(asked.header("ai-language-model-id"));
    let model = script["models"].as_array().and_then(|l| l.iter().find(|m| m["id"] == wanted)).cloned().unwrap_or_else(|| json!({"pictures": true}));
    if let Some((status, refusal)) = particular(script, protocol, &body) {
        inner.seen.lock().unwrap().push(seen);
        return send_json(&mut stream, status, "", &refusal);
    }
    let trial = seen.tools == ["ready"];
    if !seen.tools.is_empty() && model["tools"] == false {
        inner.seen.lock().unwrap().push(seen);
        return send_json(&mut stream, 400, "", &error_body(protocol, 400, &format!("{wanted} does not support tools")));
    }
    if inner.script["strict_models"] == true {
        let listed = inner.script["models"].as_array().is_some_and(|l| l.iter().any(|m| m["id"] == wanted));
        if !listed {
            inner.seen.lock().unwrap().push(seen);
            return send_json(&mut stream, 404, "", &error_body(protocol, 404, &format!("There is no model called {wanted}.")));
        }
    }
    let shown = seen.text().contains("Read the number in this picture").then(|| first_picture(&body)).flatten().and_then(|p| number_in(&p));
    let look = shown.is_some();
    let turn = if let Some(number) = shown {
        match &model["pictures"] {
            Value::Bool(true) => json!({"text": number}),
            Value::String(how) if how == "refused" => json!({"error": 400, "message": "This model does not support image input."}),
            _ => json!({"text": "I cannot see a picture here."}),
        }
    } else {
        let turns = inner.script["turns"].as_array().cloned().unwrap_or_default();
        let mut at = inner.at.lock().unwrap();
        let turn = turns.get(at.0).cloned().unwrap_or_else(|| json!({"text": "The script of the stand-in has ended."}));
        at.1 += 1;
        if at.1 >= turn["repeat"].as_u64().unwrap_or(1) {
            *at = (at.0 + 1, 0);
        }
        turn
    };
    let chars = seen.chars;
    let pictures = seen.pictures;
    if look { &inner.looks } else { &inner.seen }.lock().unwrap().push(seen);
    if let Some(wait) = turn["slow_ms"].as_u64() {
        std::thread::sleep(Duration::from_millis(wait));
    }
    if let Some(status) = turn["error"].as_u64() {
        let message = turn["message"].as_str().unwrap_or("The stand-in was told to fail here.");
        let mut refusal = error_body(protocol, status as u16, message);
        if !turn["code"].is_null() {
            refusal["error"]["code"] = turn["code"].clone();
        }
        if !turn["body"].is_null() {
            refusal = turn["body"].clone();
        }
        let wait = match turn["retry_after"].as_u64() {
            Some(s) => format!("retry-after: {s}\r\n"),
            // Without a number the app may ask again at once, so that tests are quick.
            None if turn["retry_after"].is_null() => "retry-after: 0\r\n".into(),
            None => String::new(),
        };
        return send_json(&mut stream, status as u16, &wait, &refusal);
    }
    if let Some(wanted) = turn["expect_pictures"].as_u64()
        && (new_pictures as u64) < wanted
    {
        let message = format!("The stand-in expected {wanted} new pictures and got {new_pictures}.");
        return send_json(&mut stream, 400, "", &error_body(protocol, 400, &message));
    }
    if let Some(wanted) = turn["expect_text"].as_str()
        && !strip(&body).to_string().contains(wanted)
    {
        let message = format!("The stand-in expected the words \"{wanted}\" in the request.");
        return send_json(&mut stream, 400, "", &error_body(protocol, 400, &message));
    }
    if turn["stop"] == "context" && protocol != "anthropic" {
        return send_json(&mut stream, 400, "", &error_body(protocol, 400, "This request is longer than the context of the model."));
    }
    let text = turn["text"].as_str().unwrap_or("").to_owned();
    let known = results(protocol, &body);
    let ready = json!({"tool": "ready", "input": {}});
    let answers_trial = trial && turn["calls"].is_null() && turn["stop"].is_null() && model["tools"] != "words";
    let calls: Vec<(String, String, String)> = turn["calls"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(answers_trial.then_some(&ready))
        .enumerate()
        .map(|(n, call)| {
            let arguments = if turn["broken_arguments"] == true { "{\"start\": ".to_owned() } else { fill(&call["input"], &known).to_string() };
            let arguments = if arguments == "null" { "{}".to_owned() } else { arguments };
            (format!("call_{}_{n}", list.len()), call["tool"].as_str().unwrap_or("").to_owned(), arguments)
        })
        .collect();
    let written: usize = text.len() + calls.iter().map(|c| c.1.len() + c.2.len()).sum::<usize>();
    let usage = (
        turn["usage"]["input"].as_u64().unwrap_or((chars / 4 + pictures * 1000) as u64),
        turn["usage"]["output"].as_u64().unwrap_or((written / 4 + 1) as u64),
        turn["usage"]["cached"].as_u64().unwrap_or(0),
    );
    let stop = turn["stop"].as_str().unwrap_or("");
    let model = body["model"].as_str().unwrap_or(asked.header("ai-language-model-id")).to_owned();
    let streams = if protocol == "gateway" { asked.header("ai-language-model-streaming") == "true" } else { body["stream"] == true };
    let answer = Scripted { text, calls, usage, stop, model, thinks: turn["thinks"].as_str().unwrap_or("").to_owned() };
    if !streams {
        return send_json(&mut stream, 200, "", &answer.whole(protocol));
    }
    let events = answer.events(protocol);
    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n");
    let upto = if turn["break"] == true { events.len() / 2 } else { events.len() };
    let mut events = events[..upto].to_vec();
    if let Some(message) = turn["fault"].as_str() {
        events.truncate(events.len() / 2);
        let told = json!({"type": "error", "error": {"type": "overloaded_error", "code": "server_error", "message": message}});
        events.push(event(if protocol == "completions" { "" } else { "error" }, &told));
    }
    for event in &events {
        if stream.write_all(event.as_bytes()).is_err() {
            return;
        }
        let _ = stream.flush();
    }
}

/// One model as a service lists it, with what the pages of that service say it tells.
fn entry(shape: &str, m: &Value) -> Value {
    let (id, sees, tools) = (m["id"].as_str().unwrap_or("standin"), m["pictures"].as_bool(), m["tools"].as_bool());
    let (context, output) = (m["context"].as_u64().unwrap_or(200_000), m["output"].as_u64().unwrap_or(8000));
    let inputs = if sees == Some(true) { vec!["text", "image"] } else { vec!["text"] };
    let known = m["says"] != false;
    match shape {
        "plain" => json!({"id": id, "object": "model", "created": 1, "owned_by": "stand-in"}),
        "anthropic" => json!({
            "type": "model", "id": id, "display_name": id, "max_input_tokens": context, "max_tokens": output,
            "capabilities": {"image_input": {"supported": sees.unwrap_or(false)}},
        }),
        "gateway" => {
            let mut tags = vec!["tool-use"];
            if sees == Some(true) {
                tags.push("vision");
            }
            json!({"id": id, "tags": tags, "context_window": context, "max_tokens": output, "pricing": {"input": "0.000001", "output": "0.000002"}})
        }
        "openrouter" => json!({
            "id": id, "name": id, "context_length": context, "architecture": {"input_modalities": inputs, "output_modalities": ["text"]},
            "supported_parameters": if tools == Some(false) { vec!["max_tokens"] } else { vec!["max_tokens", "tools"] },
            "top_provider": {"context_length": context, "max_completion_tokens": output}, "pricing": {"prompt": "0.000001", "completion": "0.000002"},
        }),
        "groq" => json!({"id": id, "object": "model", "active": true, "context_window": context, "max_completion_tokens": output}),
        "mistral" => json!({
            "id": id, "object": "model", "max_context_length": context,
            "capabilities": {"completion_chat": m["chat"] != false, "function_calling": tools != Some(false), "vision": sees == Some(true)},
        }),
        "deepseek" => json!({"id": id, "object": "model", "input_modalities": inputs, "context_window": context, "max_output_tokens": output}),
        "together" => json!({"id": id, "type": if m["chat"] == false { "image" } else { "chat" }, "context_length": context, "pricing": {"input": 1.2, "output": 1.2}}),
        "fireworks" => json!({
            "id": id, "object": "model", "supports_chat": m["chat"] != false, "supports_image_input": sees == Some(true), "supports_tools": tools != Some(false), "context_length": context,
        }),
        "llamacpp" => json!({"id": id, "object": "model", "architecture": {"input_modalities": inputs, "output_modalities": ["text"]}, "meta": {"n_ctx_train": context}}),
        "vllm" => json!({"id": id, "object": "model", "max_model_len": context}),
        "lmstudio" => json!({
            "key": id, "type": if m["chat"] == false { "embedding" } else { "llm" }, "max_context_length": context,
            "capabilities": {"vision": sees == Some(true), "trained_for_tool_use": tools != Some(false)},
            "loaded_instances": m["loaded"].as_u64().map(|n| json!({"id": id, "config": {"context_length": n}})).into_iter().collect::<Vec<_>>(),
        }),
        "lmstudio_old" => json!({"id": id, "object": "model", "type": if sees == Some(true) { "vlm" } else { "llm" }, "max_context_length": context}),
        _ => {
            let mut entry = json!({"id": id, "object": "model"});
            if sees.is_some() && known {
                entry["architecture"] = json!({"input_modalities": inputs});
                entry["context_length"] = context.into();
            }
            if !m["pricing"].is_null() {
                entry["pricing"] = m["pricing"].clone();
            }
            entry
        }
    }
}

fn list(inner: &Inner, asked: &Asked, path: &str) -> Option<Value> {
    let models = inner.script["models"].as_array().cloned().unwrap_or_else(|| vec![json!({"id": "standin", "pictures": true})]);
    let own = inner.script["list"].as_str();
    let all = |shape: &str| models.iter().map(|m| entry(shape, m)).collect::<Value>();
    match path {
        "/coding-agent/v1/models" => Some(json!({"object": "list", "data": all("gateway")})),
        "/api/v1/models" if own == Some("lmstudio") => Some(json!({"models": all("lmstudio")})),
        "/api/v0/models" => Some(json!({"object": "list", "data": all("lmstudio_old")})),
        "/api/show" => {
            let wanted: Value = serde_json::from_slice(&asked.body).unwrap_or(Value::Null);
            let model = models.iter().find(|m| m["id"] == wanted["model"])?;
            let mut can = vec!["completion"];
            if model["tools"] != false {
                can.push("tools");
            }
            if model["pictures"] == true {
                can.push("vision");
            }
            Some(json!({"capabilities": can, "model_info": {"standin.context_length": model["context"].as_u64().unwrap_or(200_000)}}))
        }
        "/api/ps" => {
            let running = models.iter().filter_map(|m| Some(json!({"name": m["id"], "model": m["id"], "context_length": m["loaded"].as_u64()?})));
            Some(json!({"models": running.collect::<Vec<_>>()}))
        }
        "/api/v1/models" if own.is_none() => None,
        _ if path.ends_with("/models") => {
            let anthropic = !asked.header("anthropic-version").is_empty();
            if own.is_none_or(|o| o == "anthropic") && anthropic {
                // Two models on a page at most, when the script wants pages.
                let size = inner.script["page"].as_u64().unwrap_or(1000) as usize;
                let after = asked.path.split_once("after_id=").map_or("", |(_, id)| id.split('&').next().unwrap_or(""));
                let from = models.iter().position(|m| m["id"] == after).map_or(0, |at| at + 1);
                let page: Vec<Value> = models[from..].iter().take(size).map(|m| entry("anthropic", m)).collect();
                return Some(json!({"data": page, "has_more": from + size < models.len(), "last_id": page.last().map_or(Value::Null, |m| m["id"].clone())}));
            }
            match own.unwrap_or("") {
                "together" => Some(all("together")),
                shape => Some(json!({"object": "list", "data": all(shape)})),
            }
        }
        _ => None,
    }
}

struct Scripted<'a> {
    text: String,
    calls: Vec<(String, String, String)>,
    usage: (u64, u64, u64),
    stop: &'a str,
    model: String,
    thinks: String,
}

fn event(name: &str, value: &Value) -> String {
    if name.is_empty() { format!("data: {value}\n\n") } else { format!("event: {name}\ndata: {value}\n\n") }
}

/// A text in a few pieces, as a stream brings it.
fn pieces(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    chars.chunks(12).map(|c| c.iter().collect()).collect()
}

impl Scripted<'_> {
    fn stop_reason(&self, protocol: &str) -> &'static str {
        match (protocol, self.stop, self.calls.is_empty()) {
            ("anthropic", "length", _) => "max_tokens",
            ("anthropic", "refusal", _) => "refusal",
            ("anthropic", "context", _) => "model_context_window_exceeded",
            ("anthropic", "pause", _) => "pause_turn",
            ("anthropic", _, false) => "tool_use",
            ("anthropic", _, true) => "end_turn",
            ("completions", "length", _) => "length",
            ("completions", "refusal", _) => "content_filter",
            ("completions", _, false) => "tool_calls",
            ("gateway", "length", _) => "length",
            ("gateway", "refusal", _) => "content-filter",
            ("gateway", _, false) => "tool-calls",
            _ => "stop",
        }
    }

    fn details(&self) -> Value {
        if self.stop == "refusal" { json!({"type": "refusal", "category": "other", "explanation": "The stand-in declined, as its script says."}) } else { Value::Null }
    }

    fn anthropic_usage(&self) -> Value {
        json!({"input_tokens": self.usage.0, "output_tokens": self.usage.1, "cache_read_input_tokens": self.usage.2, "cache_creation_input_tokens": 0})
    }

    /// The items of an answer in the responses protocol. Thoughts come sealed, as they do when nothing is stored.
    fn items(&self) -> Vec<Value> {
        let mut out = vec![];
        if !self.thinks.is_empty() {
            out.push(json!({"id": "rs_1", "type": "reasoning", "summary": [], "encrypted_content": format!("sealed:{}", self.thinks)}));
        }
        if !self.text.is_empty() {
            let phase = if self.calls.is_empty() { "final_answer" } else { "commentary" };
            out.push(json!({"id": "msg_1", "type": "message", "role": "assistant", "status": "completed", "phase": phase, "content": [{"type": "output_text", "text": self.text, "annotations": []}]}));
        }
        out.extend(self.calls.iter().map(|(id, tool, raw)| json!({"id": format!("fc_{id}"), "type": "function_call", "status": "completed", "call_id": id, "name": tool, "arguments": raw})));
        out
    }

    fn response(&self, output: Vec<Value>, ended: bool) -> Value {
        let why = match self.stop {
            "length" => Some("max_output_tokens"),
            "refusal" => Some("content_filter"),
            _ => None,
        };
        json!({
            "id": "resp_standin", "object": "response", "model": self.model, "error": null, "output": output,
            "status": if !ended { "in_progress" } else if why.is_some() { "incomplete" } else { "completed" },
            "incomplete_details": why.map(|w| json!({"reason": w})),
            "usage": ended.then(|| json!({"input_tokens": self.usage.0 + self.usage.2, "input_tokens_details": {"cached_tokens": self.usage.2, "cache_write_tokens": 0}, "output_tokens": self.usage.1})),
        })
    }

    fn whole(&self, protocol: &str) -> Value {
        let input = |raw: &str| serde_json::from_str::<Value>(raw).unwrap_or(json!({}));
        match protocol {
            "responses" => self.response(self.items(), true),
            "anthropic" => {
                let mut content = vec![];
                if !self.text.is_empty() {
                    content.push(json!({"type": "text", "text": self.text}));
                }
                content.extend(self.calls.iter().map(|(id, tool, raw)| json!({"type": "tool_use", "id": id, "name": tool, "input": input(raw)})));
                json!({"id": "msg_standin", "type": "message", "role": "assistant", "model": self.model, "content": content,
                    "stop_reason": self.stop_reason(protocol), "stop_details": self.details(), "usage": self.anthropic_usage()})
            }
            "completions" => {
                let calls: Vec<Value> =
                    self.calls.iter().map(|(id, tool, raw)| json!({"id": id, "type": "function", "function": {"name": tool, "arguments": raw}})).collect();
                let mut message = json!({"role": "assistant", "content": self.text});
                if !self.thinks.is_empty() {
                    message["reasoning_content"] = self.thinks.as_str().into();
                }
                if !calls.is_empty() {
                    message["tool_calls"] = calls.into();
                }
                json!({"id": "chatcmpl-standin", "object": "chat.completion", "model": self.model,
                    "choices": [{"index": 0, "message": message, "finish_reason": self.stop_reason(protocol)}],
                    "usage": {"prompt_tokens": self.usage.0 + self.usage.2, "completion_tokens": self.usage.1, "prompt_tokens_details": {"cached_tokens": self.usage.2}}})
            }
            _ => {
                let mut content = vec![];
                if !self.text.is_empty() {
                    content.push(json!({"type": "text", "text": self.text}));
                }
                content.extend(self.calls.iter().map(|(id, tool, raw)| json!({"type": "tool-call", "toolCallId": id, "toolName": tool, "input": raw})));
                json!({"content": content, "finishReason": {"unified": self.stop_reason(protocol)}, "usage": self.gateway_usage()})
            }
        }
    }

    fn gateway_usage(&self) -> Value {
        json!({"inputTokens": {"total": self.usage.0 + self.usage.2, "noCache": self.usage.0, "cacheRead": self.usage.2, "cacheWrite": 0},
            "outputTokens": {"total": self.usage.1, "text": self.usage.1, "reasoning": 0}})
    }

    fn events(&self, protocol: &str) -> Vec<String> {
        let mut out = vec![];
        match protocol {
            "responses" => {
                let mut number = 0;
                let mut push = |out: &mut Vec<String>, mut value: Value| {
                    value["sequence_number"] = number.into();
                    number += 1;
                    out.push(event(value["type"].as_str().unwrap_or(""), &value));
                };
                push(&mut out, json!({"type": "response.created", "response": self.response(vec![], false)}));
                for (at, item) in self.items().into_iter().enumerate() {
                    let mut empty = item.clone();
                    match item["type"].as_str() {
                        Some("message") => empty["content"] = json!([]),
                        Some("function_call") => empty["arguments"] = "".into(),
                        _ => {}
                    }
                    push(&mut out, json!({"type": "response.output_item.added", "output_index": at, "item": empty}));
                    for part in item["content"].as_array().into_iter().flatten() {
                        let text = part["text"].as_str().unwrap_or("");
                        push(&mut out, json!({"type": "response.content_part.added", "output_index": at, "content_index": 0, "item_id": item["id"], "part": {"type": "output_text", "text": ""}}));
                        for piece in pieces(text) {
                            push(&mut out, json!({"type": "response.output_text.delta", "output_index": at, "content_index": 0, "item_id": item["id"], "delta": piece}));
                        }
                        push(&mut out, json!({"type": "response.output_text.done", "output_index": at, "content_index": 0, "item_id": item["id"], "text": text}));
                    }
                    for piece in pieces(item["arguments"].as_str().unwrap_or("")) {
                        push(&mut out, json!({"type": "response.function_call_arguments.delta", "output_index": at, "item_id": item["id"], "delta": piece}));
                    }
                    push(&mut out, json!({"type": "response.output_item.done", "output_index": at, "item": item}));
                }
                let whole = self.response(self.items(), true);
                push(&mut out, json!({"type": if whole["status"] == "incomplete" { "response.incomplete" } else { "response.completed" }, "response": whole}));
            }
            "anthropic" => {
                let start = json!({"type": "message_start", "message": {"id": "msg_standin", "type": "message", "role": "assistant", "model": self.model,
                    "content": [], "usage": {"input_tokens": self.usage.0, "output_tokens": 0, "cache_read_input_tokens": self.usage.2, "cache_creation_input_tokens": 0}}});
                out.push(event("message_start", &start));
                let mut index = 0;
                if !self.text.is_empty() {
                    out.push(event("content_block_start", &json!({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}})));
                    for piece in pieces(&self.text) {
                        out.push(event("content_block_delta", &json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": piece}})));
                    }
                    out.push(event("content_block_stop", &json!({"type": "content_block_stop", "index": index})));
                    index += 1;
                }
                for (id, tool, raw) in &self.calls {
                    let block = json!({"type": "tool_use", "id": id, "name": tool, "input": {}});
                    out.push(event("content_block_start", &json!({"type": "content_block_start", "index": index, "content_block": block})));
                    for piece in pieces(raw) {
                        let delta = json!({"type": "input_json_delta", "partial_json": piece});
                        out.push(event("content_block_delta", &json!({"type": "content_block_delta", "index": index, "delta": delta})));
                    }
                    out.push(event("content_block_stop", &json!({"type": "content_block_stop", "index": index})));
                    index += 1;
                }
                let delta = json!({"stop_reason": self.stop_reason(protocol), "stop_details": self.details()});
                out.push(event("message_delta", &json!({"type": "message_delta", "delta": delta, "usage": {"output_tokens": self.usage.1}})));
                out.push(event("message_stop", &json!({"type": "message_stop"})));
            }
            "completions" => {
                let chunk = |delta: Value, stop: Value| json!({"id": "chatcmpl-standin", "object": "chat.completion.chunk", "model": self.model, "choices": [{"index": 0, "delta": delta, "finish_reason": stop}]});
                out.push(event("", &chunk(json!({"role": "assistant", "content": ""}), Value::Null)));
                for piece in pieces(&self.thinks) {
                    out.push(event("", &chunk(json!({"reasoning_content": piece}), Value::Null)));
                }
                for piece in pieces(&self.text) {
                    out.push(event("", &chunk(json!({"content": piece}), Value::Null)));
                }
                for (n, (id, tool, raw)) in self.calls.iter().enumerate() {
                    let first = json!({"tool_calls": [{"index": n, "id": id, "type": "function", "function": {"name": tool, "arguments": ""}}]});
                    out.push(event("", &chunk(first, Value::Null)));
                    for piece in pieces(raw) {
                        out.push(event("", &chunk(json!({"tool_calls": [{"index": n, "function": {"arguments": piece}}]}), Value::Null)));
                    }
                }
                out.push(event("", &chunk(json!({}), self.stop_reason(protocol).into())));
                let usage = json!({"prompt_tokens": self.usage.0 + self.usage.2, "completion_tokens": self.usage.1, "prompt_tokens_details": {"cached_tokens": self.usage.2}});
                out.push(event("", &json!({"id": "chatcmpl-standin", "object": "chat.completion.chunk", "model": self.model, "choices": [], "usage": usage})));
                out.push("data: [DONE]\n\n".into());
            }
            _ => {
                out.push(event("", &json!({"type": "stream-start", "warnings": []})));
                if !self.text.is_empty() {
                    out.push(event("", &json!({"type": "text-start", "id": "0"})));
                    for piece in pieces(&self.text) {
                        out.push(event("", &json!({"type": "text-delta", "id": "0", "delta": piece})));
                    }
                    out.push(event("", &json!({"type": "text-end", "id": "0"})));
                }
                for (id, tool, raw) in &self.calls {
                    out.push(event("", &json!({"type": "tool-input-start", "id": id, "toolName": tool})));
                    out.push(event("", &json!({"type": "tool-call", "toolCallId": id, "toolName": tool, "input": raw})));
                }
                out.push(event("", &json!({"type": "finish", "finishReason": {"unified": self.stop_reason(protocol)}, "usage": self.gateway_usage()})));
                out.push("data: [DONE]\n\n".into());
            }
        }
        out
    }
}
