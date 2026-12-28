//! Damaged input of every kind. Nothing may panic, and every answer stays well formed.
//!
//! `VV_MCP_FUZZ_SECONDS` runs each part for longer, and `VV_MCP_FUZZ_SEED` starts from another place.

mod common;

use common::*;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};
use vv_mcp::{HttpLimits, HttpOptions, serve_http_with, serve_streams, validate};

static PANICS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Remembers panics on any thread, other than those of the tools that panic on purpose.
fn watch() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let text = info.to_string();
            if !text.contains("on purpose") {
                eprintln!("{text}");
                PANICS.lock().unwrap().push(text);
            }
        }));
    });
}

fn no_panics() {
    let panics = PANICS.lock().unwrap();
    assert!(panics.is_empty(), "{} panics, the first: {}", panics.len(), panics[0]);
}

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn until() -> Instant {
    Instant::now() + Duration::from_secs(setting("VV_MCP_FUZZ_SECONDS", 2))
}

struct Random(u64);

impl Random {
    fn new(part: u64) -> Self {
        Random(setting("VV_MCP_FUZZ_SEED", 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ part << 32 | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, end: usize) -> usize {
        if end == 0 { 0 } else { (self.next() >> 11) as usize % end }
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }

    fn odd_value(&mut self) -> Value {
        match self.below(16) {
            0 => Value::Null,
            1 => json!(true),
            2 => json!(-1),
            3 => json!(u64::MAX),
            4 => json!(i64::MIN),
            5 => json!(1e308),
            6 => json!(0.1),
            7 => json!(""),
            8 => json!("世界\u{0}\u{ffff}🎬"),
            9 => json!("x".repeat(300)),
            10 => json!([]),
            11 => json!({}),
            12 => json!([[[[{"a": [1]}]]]]),
            13 => json!("2026-07-28"),
            14 => json!({"$ref": "#"}),
            _ => json!(self.next()),
        }
    }

    /// Changes one place inside a value.
    fn damage(&mut self, value: &mut Value) {
        match value {
            Value::Object(map) if !map.is_empty() && self.below(5) > 0 => {
                let key = map.keys().nth(self.below(map.len())).unwrap().clone();
                match self.below(8) {
                    0 => drop(map.remove(&key)),
                    1 => {
                        let moved = map.remove(&key).unwrap();
                        map.insert(format!("{key}x"), moved);
                    }
                    _ => self.damage(map.get_mut(&key).unwrap()),
                }
            }
            Value::Array(list) if !list.is_empty() && self.below(5) > 0 => {
                let at = self.below(list.len());
                if self.below(6) == 0 { list.push(list[at].clone()) } else { self.damage(&mut list[at]) }
            }
            _ => *value = self.odd_value(),
        }
    }

    fn damage_bytes(&mut self, bytes: &mut Vec<u8>) {
        const TOKENS: [&[u8]; 16] =
            [b"{", b"}", b"[", b"]", b"\"", b"\\", b"\\u", b"\\ud800", b"null", b"1e999", b"\x00", b"\xff\xfe", b"\r\n", b"\r\n\r\n", b":", b","];
        for _ in 0..=self.below(4) {
            let at = self.below(bytes.len());
            match self.below(5) {
                0 if !bytes.is_empty() => bytes[at] = self.next() as u8,
                1 if !bytes.is_empty() => {
                    let end = (at + 1 + self.below(12)).min(bytes.len());
                    bytes.drain(at..end);
                }
                2 => bytes.truncate(at),
                3 => {
                    let part = bytes[at..(at + self.below(40)).min(bytes.len())].to_vec();
                    bytes.splice(at..at, part);
                }
                _ => {
                    let token = *self.pick(&TOKENS);
                    bytes.splice(at..at, token.iter().copied());
                }
            }
        }
    }
}

fn messages() -> Vec<Value> {
    let everything = json!({"elicitation": {"form": {}}, "sampling": {}, "roots": {}, "extensions": {TASKS: {}}});
    let answers = json!({"step1": {"action": "accept", "content": {"name": "A"}}});
    let mut all = vec![
        initialize("2025-11-25", everything.clone()),
        initialize("2025-03-26", json!({})),
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 3}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"action": "accept", "content": {}}}),
        json!([plain(1, "ping", json!({})), plain(2, "tools/list", json!({}))]),
        plain(4, "resources/subscribe", json!({"uri": "test://watched-resource"})),
        plain(5, "logging/setLevel", json!({"level": "info"})),
    ];
    for (method, params) in [
        ("server/discover", json!({})),
        ("tools/list", json!({"cursor": "x"})),
        ("tools/call", json!({"name": "add", "arguments": {"a": 1, "b": 2}, "_meta": {"progressToken": 4}})),
        ("tools/call", json!({"name": "test_input_required_result_multi_round", "inputResponses": answers, "requestState": "a.b"})),
        ("tools/call", json!({"name": "json_schema_2020_12_tool", "arguments": {"name": "a", "contactMethod": "phone", "address": {"city": "x"}}})),
        ("tools/call", json!({"name": "multi_input"})),
        ("tools/call", json!({"name": "test_header_param", "arguments": {"region": "a", "count": 1, "deep": {"on": true}}})),
        ("resources/read", json!({"uri": "test://template/1/data"})),
        ("prompts/get", json!({"name": "test_prompt_with_arguments", "arguments": {"arg1": "a", "arg2": "b"}})),
        ("completion/complete", json!({"ref": {"type": "ref/prompt", "name": "x"}, "argument": {"name": "a", "value": "b"}, "context": {"arguments": {}}})),
        ("subscriptions/listen", json!({"notifications": {"toolsListChanged": true, "resourceSubscriptions": ["a"], "taskIds": ["b"]}})),
        ("tasks/get", json!({"taskId": "x"})),
        ("tasks/update", json!({"taskId": "x", "inputResponses": {"a": {"action": "decline"}}})),
        ("tasks/cancel", json!({"taskId": "x"})),
    ] {
        all.push(plain(6, method, params.clone()));
        all.push(able(7, method, params, everything.clone()));
    }
    all
}

fn host() -> Arc<dyn vv_mcp::Host> {
    Arc::new(common::host::TestHost::default())
}

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn damaged_lines() {
    watch();
    let (seeds, mut random, end) = (messages(), Random::new(1), until());
    let mut lines = 0;
    while Instant::now() < end {
        let mut input = Vec::new();
        for _ in 0..1000 {
            let mut message = random.pick(&seeds).clone();
            let kind = random.below(3);
            if kind > 0 {
                (0..=random.below(3)).for_each(|_| random.damage(&mut message));
            }
            let mut line = message.to_string().into_bytes();
            if kind == 0 {
                random.damage_bytes(&mut line);
            }
            input.extend(line);
            input.push(b'\n');
            lines += 1;
        }
        let sink = Sink::default();
        serve_streams(host(), input.as_slice(), sink.clone()).unwrap();
        let output = sink.0.lock().unwrap();
        let mut answers = 0;
        for line in String::from_utf8(output.clone()).unwrap().lines() {
            let message: Value = serde_json::from_str(line).unwrap();
            assert!(message["jsonrpc"] == "2.0" || message.as_array().is_some_and(|a| a.iter().all(|m| m["jsonrpc"] == "2.0")), "{line}");
            answers += 1;
        }
        assert!(answers > 500);
        no_panics();
    }
    eprintln!("{lines} damaged lines");
}

#[test]
fn damaged_requests() {
    watch();
    let limits = HttpLimits { max_body: 100_000, read_timeout: Duration::from_millis(100), ..HttpLimits::default() };
    let server = serve_http_with(host(), HttpOptions::default(), limits).unwrap();
    let (seeds, mut random, end) = (messages(), Random::new(2), until());
    let port = server.address.port();
    let mut count = 0;
    while Instant::now() < end {
        let mut message = random.pick(&seeds).clone();
        if random.below(2) == 0 {
            random.damage(&mut message);
        }
        let body = message.to_string();
        let method = message["method"].as_str().unwrap_or("x").replace(['\n', '\r'], "");
        let params = &message["params"];
        let name = params["name"].as_str().or(params["uri"].as_str()).or(params["taskId"].as_str()).unwrap_or("x").replace(['\n', '\r'], "");
        let mut bytes = format!(
            "POST /mcp HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nAccept: application/json\r\nMCP-Protocol-Version: {MODERN}\r\n\
             Mcp-Method: {method}\r\nMcp-Name: {name}\r\nMcp-Param-Region: =?base64?YQ==?=\r\n"
        )
        .into_bytes();
        if random.below(2) == 0 {
            bytes.extend(format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes());
        } else {
            bytes.extend(format!("Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n", body.len()).into_bytes());
        }
        if random.below(3) > 0 {
            random.damage_bytes(&mut bytes);
        }
        let mut socket = TcpStream::connect(server.address).unwrap();
        // Calls that would run or listen for long end when the client hangs up.
        socket.set_read_timeout(Some(Duration::from_millis(30))).unwrap();
        let _ = socket.write_all(&bytes);
        let _ = socket.shutdown(Shutdown::Write);
        let mut answer = [0; 12];
        if socket.read_exact(&mut answer).is_ok() {
            assert_eq!(&answer[..9], b"HTTP/1.1 ");
        }
        count += 1;
    }
    let list = modern(1, "tools/list", json!({}));
    assert_eq!(Http::open(server.address).modern(&list, &[]).status, 200, "still alive");
    drop(server);
    no_panics();
    eprintln!("{count} damaged requests");
}

#[test]
fn damaged_schemas() {
    watch();
    let schemas = [
        json!({"type": "object", "properties": {"a": {"type": "integer", "minimum": 1, "maximum": 5, "multipleOf": 0.5}, "b": {"type": ["string", "null"], "pattern": "^a+$", "minLength": 1}}, "required": ["a"], "additionalProperties": false}),
        json!({"$defs": {"n": {"type": "object", "properties": {"next": {"$ref": "#/$defs/n"}}}}, "$ref": "#/$defs/n"}),
        json!({"oneOf": [{"properties": {"kind": {"const": "x"}}, "required": ["kind"]}, {"properties": {"kind": {"const": "y"}}}], "not": {"type": "array"}}),
        json!({"type": "array", "prefixItems": [{"type": "string"}], "items": {"enum": [1, 2, "three"]}, "minItems": 1, "maxItems": 4, "uniqueItems": true, "contains": {"const": 1}}),
        json!({"if": {"required": ["a"]}, "then": {"required": ["b"]}, "else": {"maxProperties": 2}, "patternProperties": {"^x": {"type": "number"}}, "propertyNames": {"maxLength": 9}, "dependentRequired": {"a": ["c"]}}),
    ];
    let values = [json!({"a": 3, "b": "aa"}), json!({"next": {"next": {}}}), json!({"kind": "x"}), json!(["s", 1, 2]), json!({"a": 1, "x1": "no"})];
    let (mut random, end, mut count) = (Random::new(3), until(), 0);
    while Instant::now() < end {
        for _ in 0..200 {
            let (mut schema, mut value) = (random.pick(&schemas).clone(), random.pick(&values).clone());
            (0..random.below(4)).for_each(|_| random.damage(&mut schema));
            (0..random.below(4)).for_each(|_| random.damage(&mut value));
            if let Err(text) = validate(&schema, &value) {
                assert!(!text.trim().is_empty() && text.len() < 20_000, "{} bytes for {schema} and {value}", text.len());
            }
            count += 1;
        }
    }
    no_panics();
    eprintln!("{count} damaged schemas");
}
