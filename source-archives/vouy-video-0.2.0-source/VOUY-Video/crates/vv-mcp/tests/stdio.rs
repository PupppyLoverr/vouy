//! The server as a child process, spoken to in every revision.

mod common;

use common::*;
use serde_json::{Value, json};
use std::io::Write;
use std::time::{Duration, Instant};

const META: &str = "io.modelcontextprotocol/serverInfo";

fn elicit() -> Value {
    json!({"elicitation": {}})
}

fn call(id: i64, tool: &str, arguments: Value) -> Value {
    modern(id, "tools/call", json!({"name": tool, "arguments": arguments}))
}

#[test]
fn ids_and_text_survive() {
    let mut pipe = Pipe::start();
    for id in [json!(1), json!("1"), json!("abc"), json!(-7), json!(u64::MAX), json!("")] {
        let answer = pipe.ask(&modern(id.clone(), "tools/call", json!({"name": "echo", "arguments": {"t": "世界 🎬 \u{0}\u{2028}\n"}})));
        assert_eq!((&answer["id"], &answer["jsonrpc"]), (&id, &json!("2.0")));
        assert_eq!(serde_json::from_str::<Value>(text(&answer)).unwrap(), json!({"t": "世界 🎬 \u{0}\u{2028}\n"}));
    }
    // The tool also prints to standard output. That must not show up here.
    assert_eq!(text(&pipe.ask(&call(9, "prints", json!({})))), "line one\nline two 世界 🎬");
}

#[test]
fn bad_input_is_answered_and_survived() {
    let mut pipe = Pipe::start();
    for (line, code, id) in [
        (&b"{not json"[..], -32700, None),
        (b"\xff\xfe", -32700, None),
        (b"{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}", -32600, None),
        (b"{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"ping\"}", -32600, None),
        (b"{\"jsonrpc\":\"1.0\",\"id\":5,\"method\":\"ping\"}", -32600, Some(json!(5))),
        (b"{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":7}", -32600, Some(json!(6))),
        (b"[]", -32600, None),
        (b"[{\"jsonrpc\":\"2.0\",\"id\":8,\"method\":\"ping\"}]", -32600, None),
        (b"42", -32600, None),
    ] {
        pipe.raw(line);
        pipe.raw(b"\n");
        let answer = pipe.next();
        assert_eq!((answer["error"]["code"].as_i64(), answer.get("id")), (Some(code), id.as_ref()), "{answer}");
    }
    pipe.raw(format!("[{}\n", "[".repeat(100_000)).as_bytes());
    assert_eq!(pipe.next()["error"]["code"], -32700, "deep nesting");
    pipe.raw(b"\n\r\n   \n");
    pipe.send(&json!({"jsonrpc": "2.0", "method": "notifications/unknown", "params": {"x": 1}}));
    pipe.send(&json!({"jsonrpc": "2.0", "id": 77, "result": {}}));
    pipe.raw(b"{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"ping\",\"extra\":{}}\r\n");
    let answer = pipe.next();
    assert_eq!((&answer["id"], &answer["result"]), (&json!(10), &json!({})));
}

#[test]
fn discovery_and_metadata() {
    let mut pipe = Pipe::start();
    assert!(pipe.ask(&modern(1, "tools/list", json!({})))["result"]["tools"].is_array(), "works as the first message");
    let found = pipe.ask(&modern(2, "server/discover", json!({})))["result"].take();
    assert_eq!(found["resultType"], "complete");
    assert_eq!(found["supportedVersions"], json!([MODERN]));
    assert_eq!((found["ttlMs"].as_u64(), found["cacheScope"].as_str()), (Some(3_600_000), Some("public")));
    assert_eq!(found["_meta"][META], json!({"name": "vv-mcp-test", "title": "Test server", "version": "1.0.0"}));
    assert!(found.get("serverInfo").is_none() && found["instructions"].is_string());
    assert_eq!(found["capabilities"]["extensions"], json!({TASKS: {}}));
    assert!(found["capabilities"].get("tasks").is_none());

    let mut no_capabilities = modern(3, "tools/list", json!({}));
    no_capabilities["params"]["_meta"].as_object_mut().unwrap().remove("io.modelcontextprotocol/clientCapabilities");
    assert_eq!(pipe.code(&no_capabilities), -32602);
    let mut old = modern(4, "tools/list", json!({}));
    old["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = "1900-01-01".into();
    let answer = pipe.ask(&old);
    assert_eq!(answer["error"]["code"], -32022);
    assert_eq!(answer["error"]["data"], json!({"supported": [MODERN], "requested": "1900-01-01"}));
    let removed = ["initialize", "ping", "logging/setLevel", "resources/subscribe", "resources/unsubscribe", "tasks/list", "tasks/result", "nope", ""];
    for (n, method) in removed.iter().enumerate() {
        assert_eq!(pipe.code(&modern(100 + n as i64, method, json!({"uri": "x", "level": "info"}))), -32601, "{method}");
    }
}

#[test]
fn every_modern_result_says_what_it_is() {
    let mut pipe = Pipe::start();
    let cached = [
        ("server/discover", json!({})),
        ("tools/list", json!({})),
        ("resources/list", json!({})),
        ("resources/templates/list", json!({})),
        ("resources/read", json!({"uri": "test://static-text"})),
        ("prompts/list", json!({})),
    ];
    for (method, params) in cached {
        let result = pipe.ask(&modern(method, method, params))["result"].take();
        assert_eq!(result["resultType"], "complete", "{method}");
        assert!(result["ttlMs"].is_u64() && matches!(result["cacheScope"].as_str(), Some("public" | "private")), "{method}");
    }
    let uncached = [
        ("tools/call", json!({"name": "test_simple_text"})),
        ("prompts/get", json!({"name": "test_simple_prompt"})),
        ("completion/complete", json!({"ref": {"type": "ref/prompt", "name": "test_simple_prompt"}, "argument": {"name": "x", "value": ""}})),
    ];
    for (method, params) in uncached {
        let result = pipe.ask(&modern(method, method, params))["result"].take();
        assert_eq!(result["resultType"], "complete", "{method}");
        assert!(result.get("ttlMs").is_none() && result.get("cacheScope").is_none(), "{method}");
    }
}

#[test]
fn older_revisions_shake_hands() {
    for version in ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"] {
        let mut pipe = Pipe::start();
        let result = pipe.ask(&initialize(version, json!({})))["result"].take();
        assert_eq!(result["protocolVersion"], version);
        assert!(result["capabilities"]["tools"].is_object() && result["serverInfo"]["name"].is_string());
        assert!(result.get("resultType").is_none() && result["capabilities"].get("extensions").is_none());
        // Some clients do not wait for their own notification to go out.
        let list = pipe.ask(&plain(1, "tools/list", json!({})))["result"].take();
        assert!(["ttlMs", "cacheScope", "resultType", "_meta"].iter().all(|k| list.get(k).is_none()), "{version}");
        assert_eq!(pipe.ask(&plain(2, "ping", json!({})))["result"], json!({}));
        assert_eq!(pipe.code(&plain(3, "server/discover", json!({}))), -32601);
        let missing = pipe.ask(&plain(4, "resources/read", json!({"uri": "test://nope"})));
        assert_eq!((&missing["error"]["code"], &missing["error"]["data"]["uri"]), (&json!(-32002), &json!("test://nope")));
        let add = pipe.ask(&plain(5, "tools/call", json!({"name": "add", "arguments": {"a": 1, "b": 2}})));
        assert_eq!(add["result"].get("structuredContent").is_some(), version >= "2025-06-18");
        assert_eq!(text(&add), r#"{"sum":3.0}"#);
        let audio = pipe.ask(&plain(6, "tools/call", json!({"name": "test_audio_content"})));
        assert_eq!(audio["result"]["content"][0]["type"], if version == "2024-11-05" { "text" } else { "audio" });
    }
    for asked in ["1999-01-01", MODERN, "nonsense"] {
        assert_eq!(Pipe::start().ask(&initialize(asked, json!({})))["result"]["protocolVersion"], "2025-11-25");
    }
}

#[test]
fn a_request_without_any_revision() {
    let mut pipe = Pipe::start();
    assert_eq!(pipe.ask(&plain(1, "ping", json!({})))["result"], json!({}));
    for method in ["tools/list", "server/discover", "nope"] {
        let answer = pipe.ask(&plain(2, method, json!({})));
        let message = answer["error"]["message"].as_str().unwrap();
        assert!(answer["error"]["code"] == -32602 && message.contains("protocolVersion") && message.contains("initialize"), "{message}");
    }
    assert_eq!(pipe.code(&json!({"jsonrpc": "2.0", "id": 3, "method": "initialize"})), -32602);
    assert!(pipe.ask(&initialize("2025-11-25", json!({})))["result"].is_object());
    // Both kinds of client work on one pipe, each by its own rules.
    assert!(pipe.ask(&plain(4, "tools/list", json!({})))["result"].get("ttlMs").is_none());
    assert!(pipe.ask(&modern(5, "tools/list", json!({})))["result"]["ttlMs"].is_u64());
}

#[test]
fn calls_overlap_and_stay_responsive() {
    let mut pipe = Pipe::legacy("2025-11-25", json!({}));
    let start = Instant::now();
    pipe.send(&plain("slow", "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 0.6}})));
    pipe.send(&plain("quick", "tools/call", json!({"name": "greet", "arguments": {"name": "A"}})));
    pipe.send(&plain("ping", "ping", json!({})));
    let mut order: Vec<Value> = (0..3).map(|_| pipe.next()["id"].take()).collect();
    assert_eq!(order.pop(), Some(json!("slow")));
    assert!(start.elapsed() < Duration::from_secs(3));

    let many = Instant::now();
    (0..100).for_each(|n| pipe.send(&plain(n, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 0.1, "label": n.to_string()}}))));
    let mut seen: Vec<i64> =
        (0..100).map(|_| pipe.next()).map(|a| if text(&a).contains(&format!("Computed {} ", a["id"])) { a["id"].as_i64().unwrap() } else { -1 }).collect();
    seen.sort();
    assert_eq!(seen, (0..100).collect::<Vec<_>>());
    assert!(many.elapsed() < Duration::from_secs(4), "{:?}", many.elapsed());
}

#[test]
fn an_id_cannot_be_used_twice_at_once() {
    let mut pipe = Pipe::start();
    pipe.send(&call(1, "slow_compute", json!({"seconds": 0.4})));
    pipe.send(&call(1, "test_simple_text", json!({})));
    let refused = pipe.next();
    assert!(refused.get("id").is_none() && refused["error"]["code"] == -32600);
    assert!(text(&pipe.next()).contains("0.4"));
    assert!(text(&pipe.ask(&call(1, "test_simple_text", json!({})))).contains("simple"), "free again after the answer");
}

#[test]
fn cancelled_calls_are_silent() {
    let mut pipe = Pipe::start();
    for (id, other) in [(json!(1), json!("1")), (json!("a"), json!(2))] {
        pipe.send(&modern(id.clone(), "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 0.5}, "_meta": {"progressToken": "p"}})));
        assert_eq!(pipe.next()["method"], "notifications/progress");
        // An id of another type, and one that does not exist, change nothing.
        pipe.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": other}}));
        assert_eq!(pipe.next()["method"], "notifications/progress");
        pipe.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id, "reason": "test"}}));
        // Whatever was on its way comes before the next answer. After it there is silence.
        pipe.ask(&modern("mark", "tools/call", json!({"name": "greet", "arguments": {"name": "x"}})));
        assert_eq!(pipe.within(Duration::from_millis(700)), None);
    }
}

#[test]
fn ends_soon_after_its_input() {
    let mut pipe = Pipe::start();
    pipe.send(&call(1, "slow_compute", json!({"seconds": 60})));
    pipe.ask(&call(2, "test_simple_text", json!({})));
    let (time, _) = pipe.close();
    assert!(time < Duration::from_secs(2), "{time:?}");
    // A shell pipe closes the input at once and still wants its answers.
    let mut pipe = Pipe::start();
    pipe.send(&call(1, "test_simple_text", json!({})));
    pipe.raw(modern(2, "tools/list", json!({})).to_string().as_bytes());
    let (time, rest) = pipe.close();
    assert!(rest.len() == 2 && time < Duration::from_secs(1), "{time:?}");
}

#[test]
fn a_line_without_end_does_not_fill_memory() {
    let mut pipe = Pipe::start();
    pipe.ask(&modern(0, "tools/list", json!({})));
    let part = vec![b'a'; 1 << 20];
    (0..70).for_each(|_| pipe.raw(&part));
    pipe.raw(b"\n");
    let answer = pipe.next();
    assert!(answer["error"]["code"] == -32600 && answer.get("id").is_none());
    assert!(text(&pipe.ask(&call(1, "test_simple_text", json!({})))).contains("simple"));
    if let Some(memory) = pipe.memory() {
        assert!(memory < 60_000, "{memory} kB in use after the long line");
    }
}

#[test]
fn a_client_that_does_not_read_is_waited_for() {
    const COUNT: i64 = 500;
    let mut pipe = Pipe::start();
    pipe.ask(&modern(-1, "tools/list", json!({})));
    pipe.pause(true);
    let mut input = pipe.input.take().unwrap();
    let sender = std::thread::spawn(move || {
        let text = "y".repeat(400_000);
        (0..COUNT).for_each(|n| writeln!(input, "{}", call(n, "echo", json!({"x": text}))).unwrap());
        input
    });
    std::thread::sleep(Duration::from_secs(2));
    assert!(!sender.is_finished(), "the server stops reading before it holds everything");
    if let Some(memory) = pipe.memory() {
        assert!(memory < 180_000, "{memory} kB in use, for 200 MB of answers");
    }
    pipe.pause(false);
    let mut seen: Vec<i64> = (0..COUNT).map(|_| pipe.next()).filter(|a| text(a).len() > 400_000).filter_map(|a| a["id"].as_i64()).collect();
    seen.sort();
    assert_eq!(seen, (0..COUNT).collect::<Vec<_>>());
    drop(sender.join());
}

#[test]
fn batches_exist_in_one_revision_only() {
    let mut pipe = Pipe::legacy("2025-03-26", json!({}));
    let slow = plain(1, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 0.2}}));
    let note = json!({"jsonrpc": "2.0", "method": "notifications/unknown"});
    pipe.send(&json!([slow, note, plain(2, "ping", json!({})), {"jsonrpc": "2.0", "id": 3}, initialize("2025-03-26", json!({}))]));
    let answers = pipe.next();
    let mut ids: Vec<String> = answers.as_array().unwrap().iter().map(|a| a["id"].to_string()).collect();
    ids.sort();
    assert_eq!(ids, ["\"init\"", "1", "2", "3"]);
    // The others in a batch do not wait for ever for one that was cancelled.
    pipe.send(&json!([plain(4, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 60}})), plain(5, "ping", json!({}))]));
    pipe.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 4}}));
    assert_eq!(pipe.next().as_array().unwrap().len(), 2);
    pipe.send(&json!([note]));
    pipe.send(&json!([]));
    assert_eq!(pipe.next()["error"]["code"], -32600);
    for version in ["2024-11-05", "2025-06-18", "2025-11-25"] {
        let mut pipe = Pipe::legacy(version, json!({}));
        pipe.send(&json!([plain(1, "ping", json!({}))]));
        assert_eq!(pipe.next()["error"]["code"], -32600, "{version}");
    }
}

#[test]
fn progress_needs_a_token_and_rises() {
    let mut pipe = Pipe::start();
    for token in [json!("tok"), json!(5)] {
        pipe.send(&modern(1, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 0.4}, "_meta": {"progressToken": token}})));
        let mut last = -1.0;
        let mut count = 0;
        loop {
            let message = pipe.next();
            if message["id"] == 1 {
                break;
            }
            let params = &message["params"];
            assert_eq!((&message["method"], &params["progressToken"], &params["total"]), (&json!("notifications/progress"), &token, &json!(0.4)));
            assert!(params["progress"].as_f64().unwrap() > last && params["message"] == "Computing");
            last = params["progress"].as_f64().unwrap();
            count += 1;
        }
        assert!(count >= 3);
        assert_eq!(pipe.within(Duration::from_millis(150)), None, "nothing after the answer");
    }
    pipe.send(&call(2, "test_tool_with_progress", json!({})));
    assert_eq!(pipe.next()["id"], 2, "no token, no progress");
    let mut old = Pipe::legacy("2024-11-05", json!({}));
    old.send(&plain(1, "tools/call", json!({"name": "test_tool_with_progress", "_meta": {"progressToken": 1}})));
    assert!(old.next()["params"].get("message").is_none());
}

#[test]
fn logs_only_for_those_who_ask() {
    let mut pipe = Pipe::start();
    pipe.send(&call(1, "test_logging_tool", json!({})));
    assert_eq!(pipe.next()["id"], 1);
    let level = |level: &str| modern(2, "tools/call", json!({"name": "test_logging_tool", "_meta": {"io.modelcontextprotocol/logLevel": level}}));
    pipe.send(&level("debug"));
    assert_eq!(pipe.next()["params"], json!({"level": "info", "data": "Tool execution started"}));
    pipe.answer(&json!(2));
    pipe.send(&level("error"));
    assert_eq!(pipe.next()["id"], 2);
    let mut old = Pipe::legacy("2025-06-18", json!({}));
    assert_eq!(old.code(&plain(1, "logging/setLevel", json!({"level": "loud"}))), -32602);
    assert_eq!(old.ask(&plain(2, "logging/setLevel", json!({"level": "warning"})))["result"], json!({}));
    old.send(&plain(3, "tools/call", json!({"name": "test_logging_tool"})));
    assert_eq!(old.next()["id"], 3);
}

#[test]
fn subscriptions() {
    let mut pipe = Pipe::start();
    let filter = json!({"toolsListChanged": true, "promptsListChanged": false, "resourceSubscriptions": ["test://watched-resource"]});
    pipe.send(&modern("one", "subscriptions/listen", json!({"notifications": filter})));
    let hello = pipe.next();
    assert_eq!(hello["method"], "notifications/subscriptions/acknowledged");
    assert_eq!(hello["params"]["notifications"], json!({"toolsListChanged": true, "resourceSubscriptions": ["test://watched-resource"]}));
    pipe.send(&modern(2, "subscriptions/listen", json!({"notifications": {"toolsListChanged": true, "promptsListChanged": true}})));
    pipe.next();
    let id_of = |m: &Value| m["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"].clone();

    pipe.send(&call(3, "test_trigger_tool_change", json!({})));
    let mut messages: Vec<Value> = (0..3).map(|_| pipe.next()).collect();
    messages.retain(|m| m.get("id").is_none());
    assert!(messages.iter().all(|m| m["method"] == "notifications/tools/list_changed"));
    let mut ids: Vec<String> = messages.iter().map(|m| id_of(m).to_string()).collect();
    ids.sort();
    assert_eq!(ids, ["\"one\"", "2"], "one copy each, with the id in its own type");

    pipe.send(&call(4, "test_trigger_prompt_change", json!({})));
    let messages = [pipe.next(), pipe.next()];
    let change = messages.iter().find(|m| m.get("method").is_some()).unwrap();
    assert_eq!((&change["method"], id_of(change)), (&json!("notifications/prompts/list_changed"), json!(2)));

    // Fifty changes in a row arrive as one now and one a moment later.
    pipe.send(&call(5, "test_trigger_resource_update", json!({})));
    let mut updates = Vec::new();
    while let Some(message) = pipe.within(Duration::from_millis(600)) {
        updates.extend(Some(message).filter(|m| m["method"] == "notifications/resources/updated"));
    }
    assert_eq!(updates.len(), 2);
    assert!(updates.iter().all(|m| m["params"]["uri"] == "test://watched-resource" && id_of(m) == "one"));

    pipe.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": "one"}}));
    pipe.send(&call(6, "test_trigger_tool_change", json!({})));
    let rest = [pipe.next(), pipe.next()];
    assert!(rest.iter().all(|m| m["id"] == 6 || id_of(m) == 2));

    assert_eq!(pipe.code(&modern(7, "subscriptions/listen", json!({}))), -32602);
    assert_eq!(pipe.code(&modern(8, "subscriptions/listen", json!({"notifications": {"toolsListChanged": "yes"}}))), -32602);
    let (_, rest) = pipe.close();
    assert_eq!((&rest[0]["method"], &rest[0]["params"]["requestId"]), (&json!("notifications/cancelled"), &json!(2)));
    assert_eq!((&rest[1]["id"], &rest[1]["result"]["resultType"]), (&json!(2), &json!("complete")));
}

#[test]
fn older_clients_get_plain_notifications() {
    let mut pipe = Pipe::legacy("2025-06-18", json!({}));
    let update = |pipe: &mut Pipe| {
        pipe.send(&plain(1, "tools/call", json!({"name": "test_trigger_resource_update"})));
        let mut count = 0;
        while let Some(message) = pipe.within(Duration::from_millis(500)) {
            if message["method"] == "notifications/resources/updated" {
                assert_eq!(message["params"], json!({"uri": "test://watched-resource"}));
                count += 1;
            }
        }
        count
    };
    assert_eq!(update(&mut pipe), 0);
    let uri = json!({"uri": "test://watched-resource"});
    assert_eq!(pipe.ask(&plain(2, "resources/subscribe", uri.clone()))["result"], json!({}));
    // Fifty changes: one message at once and one after, or a single one when the changes before were a moment ago.
    assert!((1..=2).contains(&update(&mut pipe)));
    pipe.ask(&plain(3, "resources/unsubscribe", uri));
    assert_eq!(update(&mut pipe), 0);
    pipe.send(&plain(4, "tools/call", json!({"name": "test_trigger_tool_change"})));
    let messages = [pipe.next(), pipe.next()];
    assert!(messages.contains(&json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})));
}

#[test]
fn questions_in_several_rounds() {
    let mut pipe = Pipe::start();
    let first = able(1, "tools/call", json!({"name": "test_input_required_result_multi_round"}), elicit());
    let one = pipe.ask(&first)["result"].take();
    assert_eq!(one["resultType"], "input_required");
    assert!(one.get("ttlMs").is_none() && one.get("content").is_none());
    let question = &one["inputRequests"]["step1"];
    assert!(question["method"] == "elicitation/create" && question["params"]["mode"] == "form" && question.get("id").is_none());
    let retry = |id: i64, tool: &str, answers: Value, state: &Value| {
        let mut params = json!({"name": tool, "inputResponses": answers});
        if !state.is_null() {
            params["requestState"] = state.clone();
        }
        able(id, "tools/call", params, elicit())
    };
    let tool = "test_input_required_result_multi_round";
    let name = json!({"step1": {"action": "accept", "content": {"name": "Ada"}}});
    let two = pipe.ask(&retry(2, tool, name.clone(), &one["requestState"]))["result"].take();
    assert!(two["inputRequests"].get("step2").is_some() && two["inputRequests"].get("step1").is_none());
    assert_ne!(one["requestState"], two["requestState"]);
    let color = json!({"step2": {"action": "accept", "content": {"color": "blue"}}, "unknown": 4});
    assert_eq!(text(&pipe.ask(&retry(3, tool, color.clone(), &two["requestState"]))), "Ada likes blue");

    // A missing or unusable answer leads to the question again.
    for answers in [json!({}), json!({"other": {}}), json!({"step1": 5}), json!({"step1": {"action": "accept", "content": {"name": 5}}})] {
        assert_eq!(pipe.ask(&retry(4, tool, answers, &one["requestState"]))["result"]["resultType"], "input_required");
    }
    // The state belongs to one call and cannot be changed.
    let mut changed = two["requestState"].as_str().unwrap().to_owned();
    changed.insert(9, 'x');
    assert_eq!(pipe.code(&retry(5, tool, color.clone(), &json!(changed))), -32602);
    assert_eq!(pipe.code(&retry(6, "test_input_required_result_elicitation", color.clone(), &two["requestState"])), -32602);
    assert_eq!(pipe.code(&retry(7, tool, color, &json!(12))), -32602);
    let no = json!({"user_name": {"action": "decline"}});
    assert_eq!(text(&pipe.ask(&retry(8, "test_input_required_result_elicitation", no, &Value::Null))), "Hello, decline!");
}

#[test]
fn nobody_is_asked_who_cannot_answer() {
    let mut pipe = Pipe::start();
    assert_eq!(text(&pipe.ask(&call(1, "test_input_required_result_elicitation", json!({})))), "Hello, unavailable!");
    let sampling = able(2, "tools/call", json!({"name": "test_input_required_result_capabilities"}), json!({"sampling": {}}));
    let asked = pipe.ask(&sampling)["result"]["inputRequests"].take();
    assert_eq!(asked.as_object().unwrap().keys().collect::<Vec<_>>(), ["greeting"]);
    let missing = pipe.ask(&call(3, "test_missing_capability", json!({})));
    assert_eq!((&missing["error"]["code"], &missing["error"]["data"]), (&json!(-32021), &json!({"requiredCapabilities": {"sampling": {}}})));
    let mut old = Pipe::legacy("2025-03-26", elicit());
    assert_eq!(text(&old.ask(&plain(1, "tools/call", json!({"name": "test_input_required_result_elicitation"})))), "Hello, unavailable!");
}

#[test]
fn older_clients_are_asked_directly() {
    for version in ["2025-06-18", "2025-11-25"] {
        let mut pipe = Pipe::legacy(version, elicit());
        for (reply, want) in [
            (json!({"result": {"action": "accept", "content": {"name": "Ada"}}}), "Hello, Ada!"),
            (json!({"result": {"action": "decline"}}), "Hello, decline!"),
            (json!({"result": {"action": "cancel"}}), "Hello, cancel!"),
            (json!({"error": {"code": -32601, "message": "no"}}), "Hello, unavailable!"),
        ] {
            pipe.send(&plain(1, "tools/call", json!({"name": "test_input_required_result_elicitation"})));
            let asked = pipe.next();
            assert_eq!(asked["method"], "elicitation/create");
            assert_eq!(asked["params"].get("mode").is_some(), version == "2025-11-25");
            assert!(pipe.ask(&plain(2, "ping", json!({})))["result"].is_object(), "the pipe stays open while it waits");
            let mut answer = json!({"jsonrpc": "2.0", "id": asked["id"]});
            reply.as_object().unwrap().iter().for_each(|(k, v)| answer[k] = v.clone());
            pipe.send(&answer);
            assert_eq!(text(&pipe.next()), want);
        }
        // Cancelling the call ends the wait.
        pipe.send(&plain(3, "tools/call", json!({"name": "test_input_required_result_elicitation"})));
        pipe.next();
        pipe.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 3}}));
        assert_eq!(pipe.within(Duration::from_millis(400)), None);
        assert!(pipe.close().0 < Duration::from_secs(2));
    }
}

fn tasks() -> Value {
    json!({"extensions": {TASKS: {}}, "elicitation": {"form": {}}})
}

fn wait_for(pipe: &mut Pipe, task: &Value, done: impl Fn(&str) -> bool) -> Value {
    let end = Instant::now() + LONG;
    loop {
        let state = pipe.ask(&able("poll", "tasks/get", json!({"taskId": task}), tasks()))["result"].take();
        assert_eq!(state["resultType"], "complete");
        if done(state["status"].as_str().unwrap()) {
            return state;
        }
        assert!(Instant::now() < end, "{state}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn finished(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "cancelled")
}

#[test]
fn long_calls_become_tasks() {
    let mut pipe = Pipe::start();
    let start = |pipe: &mut Pipe, tool: &str, arguments: Value| pipe.ask(&able(1, "tools/call", json!({"name": tool, "arguments": arguments}), tasks()));
    let made = start(&mut pipe, "slow_compute", json!({"seconds": 0.5, "label": "x"}))["result"].take();
    assert_eq!((&made["resultType"], &made["status"]), (&json!("task"), &json!("working")));
    assert!(made["ttlMs"].is_u64() && made["pollIntervalMs"].is_u64() && made.get("content").is_none() && made.get("task").is_none());
    assert!(made["createdAt"].as_str().unwrap().ends_with('Z') && made["taskId"].as_str().unwrap().len() == 32);
    let id = made["taskId"].clone();
    assert_eq!(wait_for(&mut pipe, &id, |_| true)["taskId"], id, "known at once");
    let done = wait_for(&mut pipe, &id, finished);
    assert_eq!((&done["status"], &done["result"]["isError"]), (&json!("completed"), &json!(false)));
    assert!(done["result"]["content"][0]["text"].as_str().unwrap().contains("Computed x"));

    let id = start(&mut pipe, "failing_job", json!({}))["result"]["taskId"].take();
    let done = wait_for(&mut pipe, &id, finished);
    assert_eq!((&done["status"], &done["result"]["isError"]), (&json!("completed"), &json!(true)), "a tool that fails has still completed");
    let id = start(&mut pipe, "protocol_error_job", json!({}))["result"]["taskId"].take();
    let done = wait_for(&mut pipe, &id, finished);
    assert_eq!((&done["status"], &done["error"]["code"]), (&json!("failed"), &json!(-32603)));

    let id = start(&mut pipe, "slow_compute", json!({"seconds": 60}))["result"]["taskId"].take();
    pipe.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}}));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(wait_for(&mut pipe, &id, |_| true)["status"], "working", "a task is not cancelled through its request");
    for _ in 0..2 {
        let answer = pipe.ask(&able(2, "tasks/cancel", json!({"taskId": id}), tasks()))["result"].take();
        assert_eq!(answer["resultType"], "complete");
        assert!(answer.get("taskId").is_none());
        assert_eq!(wait_for(&mut pipe, &id, finished)["status"], "cancelled");
    }
}

#[test]
fn tasks_only_for_clients_that_know_them() {
    let mut pipe = Pipe::start();
    let answer = pipe.ask(&call(1, "slow_compute", json!({"seconds": 0.1})));
    assert_eq!(answer["result"]["resultType"], "complete");
    let required = json!({"requiredCapabilities": {"extensions": {TASKS: {}}}});
    for (method, params) in [
        ("tools/call", json!({"name": "failing_job"})),
        ("tasks/get", json!({"taskId": "x"})),
        ("tasks/update", json!({"taskId": "x", "inputResponses": {}})),
        ("tasks/cancel", json!({"taskId": "x"})),
        ("subscriptions/listen", json!({"notifications": {"taskIds": ["x"]}})),
    ] {
        let answer = pipe.ask(&modern(2, method, params));
        assert_eq!((&answer["error"]["code"], &answer["error"]["data"]), (&json!(-32021), &required), "{method}");
    }
    for method in ["tasks/get", "tasks/update", "tasks/cancel"] {
        assert_eq!(pipe.code(&able(3, method, json!({"taskId": "x", "inputResponses": {}}), tasks())), -32602);
        assert_eq!(pipe.code(&able(4, method, json!({}), tasks())), -32602);
    }
}

#[test]
fn a_task_can_ask() {
    let mut pipe = Pipe::start();
    let id = pipe.ask(&able(1, "tools/call", json!({"name": "multi_input"}), tasks()))["result"]["taskId"].take();
    pipe.send(&able("listen", "subscriptions/listen", json!({"notifications": {"taskIds": [id, "unknown"]}}), tasks()));
    let mut told = vec![];
    let state = wait_for(&mut pipe, &id, |s| s == "input_required");
    let keys: Vec<&String> = state["inputRequests"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["first", "second"]);
    let update = |pipe: &mut Pipe, answers: Value| {
        let answer = pipe.ask(&able(2, "tasks/update", json!({"taskId": id, "inputResponses": answers}), tasks()))["result"].take();
        assert!(answer["resultType"] == "complete" && answer.get("status").is_none());
    };
    update(&mut pipe, json!({"first": {"action": "accept", "content": {"name": "a"}}, "nonsense": {}, "second": {"action": "what"}}));
    let state = wait_for(&mut pipe, &id, |_| true);
    assert_eq!((&state["status"], state["inputRequests"].as_object().unwrap().len()), (&json!("input_required"), 1));
    pipe.send(&able(3, "tasks/update", json!({"taskId": id, "inputResponses": {"second": {"action": "decline"}}}), tasks()));
    while told.last() != Some(&json!("completed")) {
        let message = pipe.next();
        if message["method"] == "notifications/tasks" {
            assert_eq!((&message["params"]["taskId"], &message["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"]), (&id, &json!("listen")));
            told.push(message["params"]["status"].clone());
        }
    }
    let done = wait_for(&mut pipe, &id, finished);
    assert_eq!(done["result"]["content"][0]["text"], r#"action=accept, content={"name":"a"}; action=decline, content={}"#);
    // Questions before the start of a task go the ordinary way.
    let asked = pipe.ask(&able(5, "tools/call", json!({"name": "test_tool_with_task"}), tasks()))["result"].take();
    assert_eq!(asked["resultType"], "input_required");
    let answers = json!({"user_name": {"action": "accept", "content": {"name": "Ada"}}});
    let params = json!({"name": "test_tool_with_task", "inputResponses": answers, "requestState": asked["requestState"]});
    let id = pipe.ask(&able(6, "tools/call", params, tasks()))["result"]["taskId"].take();
    assert_eq!(wait_for(&mut pipe, &id, finished)["result"]["content"][0]["text"], "Hello, Ada!");
}

#[test]
fn tools_and_their_errors() {
    let mut pipe = Pipe::start();
    let list = pipe.ask(&modern(1, "tools/list", json!({})))["result"]["tools"].take();
    assert_eq!(list, pipe.ask(&modern(2, "tools/list", json!({})))["result"]["tools"], "the order is stable");
    for tool in list.as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], "object");
        // A hint is sent only where it differs from what the protocol takes for granted.
        let hints = tool["annotations"].as_object().unwrap();
        assert!(hints.len() <= 2 && hints.values().all(|v| v.is_boolean()), "{hints:?}");
    }
    let unknown = pipe.ask(&call(3, "test_simple_txt", json!({})));
    assert_eq!(unknown["error"], json!({"code": -32602, "message": "Unknown tool: test_simple_txt. Did you mean test_simple_text?"}));
    for params in [json!({}), json!({"name": 5}), json!({"name": "add", "arguments": [1]}), json!({"name": "add", "arguments": "{}"})] {
        assert_eq!(pipe.code(&modern(4, "tools/call", params)), -32602);
    }
    let wrong = pipe.ask(&call(5, "add", json!({"a": "1"})));
    assert_eq!((&wrong["result"]["isError"], wrong.get("error")), (&json!(true), None));
    assert_eq!(text(&wrong), "add was not run:\n- `b` is missing: a number\n- `a` must be a number, got \"1\". Send it without quotes");
    assert_eq!(pipe.ask(&modern(6, "tools/call", json!({"name": "test_simple_text", "arguments": null})))["result"]["isError"], false);
    let sum = pipe.ask(&call(7, "add", json!({"a": 1, "b": 2.5})))["result"].take();
    assert_eq!(sum["structuredContent"], json!({"sum": 3.5}));
    assert_eq!(sum["content"], json!([{"type": "text", "text": r#"{"sum":3.5}"#}]));
    let broken = pipe.ask(&call(8, "panics", json!({})));
    assert_eq!(broken["error"]["code"], -32603);
    assert!(!broken.to_string().contains("on purpose"), "the reason stays in the log");
    assert_eq!(text(&pipe.ask(&call(9, "greet", json!({"name": "B"})))), "Hello, B!");
}

#[test]
fn resources_prompts_and_completion() {
    let mut pipe = Pipe::start();
    let read = |pipe: &mut Pipe, uri: &str| pipe.ask(&modern(1, "resources/read", json!({"uri": uri})));
    assert_eq!(read(&mut pipe, "test://template/7/data")["result"]["contents"][0]["mimeType"], "application/json");
    let blob = read(&mut pipe, "test://static-binary")["result"]["contents"][0].take();
    assert!(blob["blob"].as_str().unwrap().starts_with("iVBOR") && blob.get("text").is_none());
    let missing = read(&mut pipe, "test://nope");
    assert_eq!(missing["error"], json!({"code": -32602, "message": "Resource not found", "data": {"uri": "test://nope"}}));
    for method in ["tools/list", "resources/list", "resources/templates/list", "prompts/list"] {
        for cursor in [json!("nonsense"), json!(""), json!(4)] {
            assert_eq!(pipe.code(&modern(2, method, json!({"cursor": cursor}))), -32602, "{method}");
        }
    }
    for params in [
        json!({"name": "nope"}),
        json!({}),
        json!({"name": "test_prompt_with_arguments", "arguments": {"arg1": "x"}}),
        json!({"name": "test_prompt_with_arguments", "arguments": {"arg1": "x", "arg2": 2}}),
    ] {
        assert_eq!(pipe.code(&modern(3, "prompts/get", params)), -32602);
    }
    let complete = |pipe: &mut Pipe, reference: Value, name: &str, value: &str| {
        pipe.ask(&modern(4, "completion/complete", json!({"ref": reference, "argument": {"name": name, "value": value}})))
    };
    let template = json!({"type": "ref/resource", "uri": "test://template/{id}/data"});
    let all = complete(&mut pipe, template.clone(), "id", "")["result"]["completion"].take();
    assert_eq!((all["values"].as_array().unwrap().len(), &all["total"], &all["hasMore"]), (100, &json!(250), &json!(true)));
    let some = complete(&mut pipe, template, "id", "25")["result"]["completion"].take();
    assert_eq!(some, json!({"values": ["25", "250"], "total": 2, "hasMore": false}));
    for reference in [json!({"type": "ref/prompt", "name": "nope"}), json!({"type": "ref/resource", "uri": "nope"}), json!({"type": "x"}), json!(null)] {
        assert_eq!(complete(&mut pipe, reference, "id", "")["error"]["code"], -32602);
    }
}
