//! Chat models against a server on this computer that streams in the documented shapes.

use super::*;
use crate::testing::{Answer, Asked, Mock, folder};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

const KEY: &str = "sk-test-sec-ret-1234567890";

struct Bench {
    mock: Mock,
    store: Arc<Store>,
}

fn bench(name: &str, id: &str, base: &str, handler: impl Fn(&Asked) -> Answer + Send + Sync + 'static) -> Bench {
    let mock = Mock::start(handler);
    let store = Arc::new(Store::open_with_key_file(folder(name)));
    store.set(id, KEY).unwrap();
    store.set_setting(id, "base_url", Some(&format!("{}{base}", mock.url))).unwrap();
    Bench { mock, store }
}

/// Everything the user would see, and the calls of tools.
#[derive(Default)]
struct Seen {
    text: Mutex<String>,
    calls: Mutex<Vec<(String, Value)>>,
    done: AtomicUsize,
}

impl Seen {
    fn talk(&self, model: &dyn ChatModel, messages: &[(&str, &str)]) -> Result<String> {
        let messages: Vec<(String, String)> = messages.iter().map(|(r, t)| ((*r).to_owned(), (*t).to_owned())).collect();
        let tools = [
            ChatTool {
                name: "clip.split".into(),
                description: "Splits a clip".into(),
                schema: json!({"type": "object", "properties": {"at": {"type": "number"}}}),
            },
            ChatTool { name: "clip_split".into(), description: "Another".into(), schema: Value::Null },
        ];
        let call = |name: &str, input: &Value| {
            self.calls.lock().push((name.to_owned(), input.clone()));
            if input["at"] == 0 { ("There is no clip.".to_owned(), true) } else { ("Split.".to_owned(), false) }
        };
        model.converse("Be brief.", &messages, &tools, &call, &|event| {
            match event {
                ChatEvent::Text(t) => self.text.lock().push_str(&t),
                ChatEvent::Done => drop(self.done.fetch_add(1, SeqCst)),
                ChatEvent::ToolCall(id, ..) => assert!(!id.is_empty()),
            }
            true
        })
    }
}

fn failure(result: Result<String>, part: &str) {
    let text = result.expect_err(part).to_string();
    assert!(text.contains(part) && !text.contains("sec-ret"), "\"{part}\" is not in: {text}");
}

fn claude(events: Vec<Value>) -> Answer {
    Answer::events(move |out| {
        for event in events {
            // In odd pieces, as a network may cut them.
            let text = format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap());
            let half = text.len() / 2;
            let half = (0..=half).rev().find(|i| text.is_char_boundary(*i)).unwrap();
            out.send(&text[..half]);
            out.send(&text[half..]);
        }
    })
}

fn stop(reason: &str) -> [Value; 2] {
    [
        json!({"type": "message_delta", "delta": {"stop_reason": reason, "stop_details": {"explanation": "Too risky."}}, "usage": {"output_tokens": 9}}),
        json!({"type": "message_stop"}),
    ]
}

fn claude_text(text: &str, reason: &str) -> Answer {
    let mut events = vec![
        json!({"type": "message_start", "message": {"id": "m", "content": []}}),
        json!({"type": "ping"}),
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}}),
        json!({"type": "content_block_stop", "index": 0}),
    ];
    events.extend(stop(reason));
    claude(events)
}

#[test]
fn claude_uses_tools() {
    let turn = AtomicUsize::new(0);
    let b = bench("claude", "anthropic", "", move |a| match (a.line().as_str(), turn.fetch_add(usize::from(a.method == "POST"), SeqCst)) {
        ("GET /v1/models?limit=1", _) => Answer::json(json!({"data": [{"id": "claude-opus-5-6"}]})),
        ("GET /v1/models?limit=100", _) => Answer::json(json!({"data": [{"id": "claude-opus-5-6"}, {"id": "claude-haiku-5-5"}]})),
        // Busy at first, which is asked again.
        ("POST /v1/messages", 0) => Answer::json(json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}})).code(529),
        ("POST /v1/messages", 1) => {
            let mut events = vec![
                json!({"type": "message_start", "message": {}}),
                json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
                json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "Hm."}}),
                json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "c2ln"}}),
                json!({"type": "content_block_stop", "index": 0}),
                json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}}),
                json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "I split "}}),
                json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "it für dich."}}),
                json!({"type": "content_block_stop", "index": 1}),
            ];
            for (n, (name, pieces)) in
                [("clip_split", vec!["{\"at\"", ": 2.5}"]), ("clip_split_2", vec![]), ("clip_split", vec!["{\"at\": 0}"]), ("clip_split", vec!["{\"at\": "])]
                    .into_iter()
                    .enumerate()
            {
                let index = n + 2;
                events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "tool_use", "id": format!("t{n}"), "name": name, "input": {}}}));
                events.extend(
                    pieces.iter().map(|p| json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": p}})),
                );
                events.push(json!({"type": "content_block_stop", "index": index}));
            }
            events.extend(stop("tool_use"));
            claude(events)
        }
        _ => claude_text("Done.", "end_turn"),
    });
    let mut model = anthropic::Anthropic::new(b.store.clone());
    model.0.pace.first = Duration::from_millis(5);
    assert_eq!(model.check().unwrap(), "The key works.");
    assert_eq!(choices(b.store.clone(), "anthropic").unwrap(), ["claude-opus-5-6", "claude-haiku-5-5"]);
    assert_eq!(model.name(), "Anthropic claude-opus-5-6");
    let seen = Seen::default();
    let said = seen.talk(&model, &[("assistant", "Hello"), ("user", "Hi"), ("assistant", " "), ("user", "Split it")]).unwrap();
    assert_eq!(said, "I split it für dich.\n\nDone.");
    assert_eq!((seen.text.lock().as_str(), seen.done.load(SeqCst)), (said.as_str(), 1));
    assert_eq!(
        *seen.calls.lock(),
        [("clip.split".to_owned(), json!({"at": 2.5})), ("clip_split".to_owned(), json!({})), ("clip.split".to_owned(), json!({"at": 0}))]
    );

    let sent = b.mock.matching("POST /v1/messages");
    assert_eq!(sent.len(), 3);
    let first = sent[1].json();
    assert_eq!((sent[1].header("x-api-key"), sent[1].header("anthropic-version")), (KEY, "2026-10-21"));
    assert!(!sent[1].has("anthropic-beta"), "only the official address knows this");
    assert_eq!((&first["model"], &first["stream"], &first["system"]), (&json!("claude-opus-5-6"), &json!(true), &json!("Be brief.")));
    for gone in ["temperature", "thinking", "tool_choice", "top_p", "fallbacks"] {
        assert!(first.get(gone).is_none(), "{gone}");
    }
    assert_eq!(first["messages"], json!([{"role": "user", "content": "Hi"}, {"role": "user", "content": "Split it"}]));
    let tools = first["tools"].as_array().unwrap();
    assert_eq!((&tools[0]["name"], &tools[1]["name"], &tools[1]["input_schema"]["type"]), (&json!("clip_split"), &json!("clip_split_2"), &json!("object")));
    // What was sent before stays as it was, and the thoughts go back unchanged.
    let second = sent[2].json();
    assert_eq!(second["messages"].as_array().unwrap()[..2], first["messages"].as_array().unwrap()[..]);
    assert_eq!(second["messages"][2]["content"][0], json!({"type": "thinking", "thinking": "Hm.", "signature": "c2ln"}));
    assert_eq!(second["messages"][2]["content"][5]["input"], json!({"INVALID_JSON": "{\"at\": "}));
    let results = second["messages"][3]["content"].as_array().unwrap();
    assert_eq!(results.iter().map(|r| r["is_error"].as_bool().unwrap()).collect::<Vec<_>>(), [false, false, true, true]);
    assert_eq!(results[0], json!({"type": "tool_result", "tool_use_id": "t0", "content": "Split.", "is_error": false}));
    assert!(results[3]["content"].as_str().unwrap().contains("not a valid JSON object"));
}

#[test]
fn claude_can_fail() {
    let b = bench("claude-fails", "anthropic", "", |a| match a.json()["messages"][0]["content"].as_str().unwrap() {
        "refuse" => claude_text("", "refusal"),
        "long" => claude_text("Half", "max_tokens"),
        "longer" => claude_text("", "max_tokens"),
        "window" => claude_text("", "model_context_window_exceeded"),
        "credit" => Answer::json(json!({"type": "error", "error": {"type": "billing_error", "message": "Your credit balance is too low."}})).code(402),
        "key" => Answer::json(json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}})).code(401),
        "error" => claude(vec![
            json!({"type": "message_start", "message": {}}),
            json!({"type": "error", "error": {"type": "api_error", "message": "Internal trouble"}}),
        ]),
        "broken" => claude(vec![json!({"type": "message_start", "message": {}})]),
        "hang" => Answer::events(|out| assert!(out.closed_within(Duration::from_secs(5)))),
        _ => Answer::json(json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}})).code(529),
    });
    let mut model = anthropic::Anthropic::new(b.store.clone());
    model.0.pace.first = Duration::from_millis(2);
    let ask = |text: &str| Seen::default().talk(&model, &[("user", text)]);
    failure(ask("refuse"), "declined to answer. It said: Too risky.");
    assert!(ask("long").unwrap().starts_with("Half\n\n(The answer was cut off"));
    failure(ask("longer"), "too long");
    failure(ask("window"), "Start a new one");
    failure(ask("credit"), "Your credit balance is too low.");
    assert!(matches!(ask("key"), Err(ConnectError::Unauthorized { .. })));
    failure(ask("error"), "Internal trouble");
    failure(ask("broken"), "broke off");
    let before = b.mock.asked().len();
    failure(ask("busy"), "code 529");
    assert_eq!(b.mock.asked().len() - before, 4);
    failure(Seen::default().talk(&model, &[("user", "a"), ("assistant", "b")]), "Write a message first");

    // A cancel works while nothing arrives, and closes the connection.
    let started = Instant::now();
    let messages = [("user".to_owned(), "hang".to_owned())];
    let result = model.converse("", &messages, &[], &|_, _| unreachable!(), &|_| started.elapsed() < Duration::from_millis(250));
    assert!(matches!(result, Err(ConnectError::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn claude_switches_models() {
    let store = Arc::new(Store::open_with_key_file(folder("claude-switch")));
    let model = anthropic::Anthropic::new(store.clone());
    assert!(model.falls_back("claude-opus-5-6") && !model.falls_back("claude-haiku-5-5"));
    store.set_setting("anthropic", "fallback", Some("off")).unwrap();
    assert!(!model.falls_back("claude-opus-5-6"));
    let content = vec![
        json!({"type": "thinking", "thinking": "a"}),
        json!({"type": "text", "text": "Hello"}),
        json!({"type": "tool_use", "id": "t1"}),
        json!({"type": "fallback", "from": {"model": "x"}, "to": {"model": "y"}}),
        json!({"type": "thinking", "thinking": "b"}),
        json!({"type": "text", "text": ""}),
        json!({"type": "tool_use", "id": "t2"}),
    ];
    let kept: Vec<String> = anthropic::echo(content.clone()).iter().map(|b| b["type"].as_str().unwrap().to_owned()).collect();
    assert_eq!(kept, ["text", "fallback", "thinking", "tool_use"]);
    assert_eq!(anthropic::echo(content[..3].to_vec()), content[..3]);
}

fn completion(parts: Vec<Value>, reason: &'static str) -> Answer {
    Answer::events(move |out| {
        for part in parts {
            out.send(&format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": part, "finish_reason": null}]})));
        }
        out.send(&format!("data: {}\n\ndata: [DONE]\n\n", json!({"choices": [{"index": 0, "delta": {}, "finish_reason": reason}]})));
    })
}

#[test]
fn completions_use_tools() {
    let turn = AtomicUsize::new(0);
    let b = bench("completions", "openai", "/v1", move |a| match (a.line().as_str(), turn.fetch_add(usize::from(a.method == "POST"), SeqCst)) {
        ("GET /v1/models", _) => Answer::json(json!({"data": [{"id": "large"}, {"id": "small"}, {"id": "text-embedding-1"}]})),
        ("POST /v1/chat/completions", 0) => completion(
            vec![
                json!({"role": "assistant", "content": "Let me "}),
                json!({"content": "see."}),
                json!({"tool_calls": [{"index": 0, "id": "c0", "type": "function", "function": {"name": "clip_split", "arguments": ""}}]}),
                json!({"tool_calls": [{"index": 0, "function": {"arguments": "{\"at\":"}}]}),
                json!({"tool_calls": [{"index": 0, "function": {"arguments": "3}"}}]}),
                json!({"tool_calls": [{"index": 1, "id": "c1", "type": "function", "extra_content": {"signature": "s"}, "function": {"name": "clip_split", "arguments": "{\"at\":0}"}}]}),
                json!({"tool_calls": [{"index": 2, "id": "c2", "type": "function", "function": {"name": "clip_split", "arguments": "[1"}}]}),
            ],
            "tool_calls",
        ),
        _ => completion(vec![json!({"content": "Done."})], "stop"),
    });
    let mut model = openai::Compatible::openai(b.store.clone());
    model.desk.pace.first = Duration::from_millis(2);
    failure(Seen::default().talk(&model, &[("user", "x")]), "It offers, among others: large, small.");
    b.store.set_setting("openai", "chat_model", Some("large")).unwrap();
    assert_eq!((model.name().as_str(), model.check().unwrap().as_str()), ("OpenAI large", "It answers. It has 2 models."));
    let seen = Seen::default();
    let said = seen.talk(&model, &[("user", "Split it")]).unwrap();
    assert_eq!((said.as_str(), seen.text.lock().as_str()), ("Let me see.\n\nDone.", "Let me see.\n\nDone."));
    assert_eq!(*seen.calls.lock(), [("clip.split".to_owned(), json!({"at": 3})), ("clip.split".to_owned(), json!({"at": 0}))]);
    let sent = b.mock.matching("POST /v1/chat/completions");
    assert_eq!(sent[0].header("authorization"), format!("Bearer {KEY}"));
    let second = sent[1].json();
    assert_eq!(second["messages"][0], json!({"role": "system", "content": "Be brief."}));
    let calls = &second["messages"][2]["tool_calls"];
    assert_eq!(
        calls[1],
        json!({"id": "c1", "type": "function", "extra_content": {"signature": "s"}, "function": {"name": "clip_split", "arguments": "{\"at\":0}"}})
    );
    assert_eq!(calls[2]["function"]["arguments"], "{}");
    assert_eq!(second["messages"][3], json!({"role": "tool", "tool_call_id": "c0", "content": "Split."}));
    assert_eq!(second["messages"][4]["content"], "Error: There is no clip.");
    assert!(second["messages"][5]["content"].as_str().unwrap().contains("not a valid JSON object"));
}

#[test]
fn local_servers_are_found() {
    let turn = AtomicUsize::new(0);
    let b = bench("local", "ollama", "/v1", move |a| match (a.line().as_str(), turn.fetch_add(usize::from(a.method == "POST"), SeqCst)) {
        ("GET /v1/models", _) => Answer::json(json!({"object": "list", "data": [{"id": "one"}, {"id": "nomic-embed-text"}, {"id": "two"}]})),
        // All calls with the same index, no reason that names tools, and arguments as an object.
        ("POST /v1/chat/completions", 0) => completion(
            vec![
                json!({"content": "", "tool_calls": [{"index": 0, "id": "a", "function": {"name": "clip_split", "arguments": {"at": 1}}}]}),
                json!({"tool_calls": [{"index": 0, "id": "b", "function": {"name": "clip_split", "arguments": "{\"at\":2}"}}]}),
            ],
            "stop",
        ),
        ("POST /v1/chat/completions", 1) => {
            Answer::json(json!({"choices": [{"message": {"role": "assistant", "content": "All at once."}, "finish_reason": "stop"}]}))
        }
        ("POST /v1/chat/completions", 2) => Answer::json(json!({"error": {"message": "this model does not support tools", "type": "api_error"}})).code(400),
        ("POST /v1/chat/completions", 3) => completion(vec![json!({"content": "Half"})], "length"),
        _ => completion(vec![json!({"content": "A poem."})], "stop"),
    });
    b.store.remove("ollama").unwrap();
    b.store.set_setting("ollama", "chat_model", Some("two")).unwrap();
    // The other place has a port where nobody listens.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    b.store.set_setting("lmstudio", "base_url", Some(&format!("http://{free}/v1"))).unwrap();
    b.store.set_setting("vouy", "program", Some("/no/such/vouy")).unwrap();
    let started = Instant::now();
    let models = found(b.store.clone());
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(models.iter().map(|m| m.name()).collect::<Vec<_>>(), ["Ollama two", "Ollama one"]);
    let seen = Seen::default();
    assert_eq!(seen.talk(&*models[0], &[("user", "Go")]).unwrap(), "All at once.");
    assert_eq!(seen.calls.lock().iter().map(|c| c.1["at"].clone()).collect::<Vec<_>>(), [1, 2]);
    let sent = b.mock.matching("POST ");
    assert!(sent.iter().all(|s| !s.has("authorization") && s.json()["model"] == "two"));
    failure(Seen::default().talk(&*models[0], &[("user", "Go")]), "this model does not support tools");
    assert!(Seen::default().talk(&*models[0], &[("user", "Go")]).unwrap().contains("cut off here"));

    // As a job of a provider.
    let provider = openai::Compatible::ollama(b.store.clone());
    let dir = folder("local-out");
    let out = provider.run(&Job { task: Some(Task::Chat), prompt: "Write a poem".into(), ..Default::default() }, &dir, &|_, _| true).unwrap();
    assert_eq!((out[0].mime.as_str(), std::fs::read_to_string(&out[0].file).unwrap().as_str()), ("text/plain", "A poem."));

    // Keys and addresses in the settings add the others. No request goes out for them.
    b.store.set_setting("ollama", "base_url", Some(&format!("http://{free}/v1"))).unwrap();
    b.store.set("anthropic", KEY).unwrap();
    b.store.set("openai", KEY).unwrap();
    b.store.set_setting("compatible", "base_url", Some("https://chat.example.com/v1")).unwrap();
    assert_eq!(found(b.store.clone()).iter().map(|m| m.name()).collect::<Vec<_>>(), ["Anthropic claude-opus-5-6", "OpenAI", "Other chat server"]);
    failure(openai::Compatible::other(Arc::new(Store::open_with_key_file(folder("none")))).check(), "Enter the address");
}

#[test]
fn names_are_safe_and_unique() {
    let tool = |name: &str| ChatTool { name: name.into(), description: String::new(), schema: Value::Null };
    let long = "x".repeat(90);
    let names = Names::new(&[tool("a.b"), tool("a_b"), tool("a b"), tool(""), tool(&long)]);
    let safe: Vec<&str> = names.0.iter().map(|(s, _)| s.as_str()).collect();
    assert_eq!(safe[..4], ["a_b", "a_b_2", "a_b_3", "tool"]);
    assert_eq!((safe[4].len(), names.real(safe[4]), names.real("a_b_2"), names.real("other")), (60, long.as_str(), "a_b", "other"));
}
