//! The Vouy app as chat model, against this program started again as a small `vouy acp`. No real Vouy is needed or used.

#[path = "common/mod.rs"]
mod common;
#[path = "../src/testing.rs"]
mod testing;

use serde_json::{Value, json};
use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use testing::folder;
use vv_connect::ConnectError;
use vv_connect::credentials::Store;
use vv_connect::providers::{ChatEvent, ChatModel, ChatTool, all, chat_model_names, chat_models};

const SECRET: &str = "inherited-secret-value-456";

fn main() {
    if std::env::args().nth(1).is_some_and(|a| a == "acp") {
        return serve();
    }
    // Before any thread starts.
    unsafe { std::env::set_var("VOUY_TEST_API_KEY", SECRET) };
    common::run(&[
        ("talks_and_edits", talks_and_edits),
        ("calls_keep_their_order", calls_keep_their_order),
        ("cancels", cancels),
        ("fails_clearly", fails_clearly),
        ("is_missing", is_missing),
    ]);
}

// The small Vouy

fn send(message: Value) {
    println!("{message}");
    std::io::stdout().flush().unwrap();
}

fn serve() {
    let mut lines = std::io::stdin().lock().lines();
    let mut next = move || lines.next().map(|l| serde_json::from_str::<Value>(&l.unwrap()).unwrap());
    let update = |update: Value| send(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}}));
    let text = |t: &str| update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}}));
    let (mut tools, mut system, mut folder) = (Value::Null, Value::Null, String::new());
    while let Some(message) = next() {
        let id = message["id"].clone();
        let answer = |result: Value| send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
        match message["method"].as_str().unwrap_or("") {
            "initialize" => {
                assert_eq!(message["params"]["protocolVersion"], 1);
                tools = message["params"]["clientCapabilities"]["libvouy"]["tools"].clone();
                answer(json!({"protocolVersion": 1, "agentInfo": {"name": "vouy", "version": "9.9"}}));
            }
            "session/new" => {
                folder = message["params"]["cwd"].as_str().unwrap().to_owned();
                assert!(Path::new(&folder).is_dir());
                system = message["params"]["systemPrompt"].clone();
                answer(json!({"sessionId": "s1", "configOptions": []}));
            }
            "session/prompt" => {
                let prompt = message["params"]["prompt"][0]["text"].as_str().unwrap().to_owned();
                match prompt.as_str() {
                    "hang" => {
                        text("Wait");
                        let cancel = next().unwrap();
                        assert_eq!(cancel["method"], "session/cancel");
                        std::fs::write(Path::new(&folder).join("cancelled"), "yes").unwrap();
                        answer(json!({"stopReason": "cancelled"}));
                    }
                    "refuse" => answer(json!({"stopReason": "refusal"})),
                    "error" => send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "No model is set up"}})),
                    "crash" => {
                        eprintln!("it fell over");
                        std::process::exit(3);
                    }
                    // Many calls before the first answer.
                    "burst" => {
                        for n in 1..=30 {
                            let params = json!({"sessionId": "s1", "toolCallId": format!("t{n}"), "name": "clip_split", "input": {"at": n}});
                            send(json!({"jsonrpc": "2.0", "id": n, "method": "libvouy/tool_call", "params": params}));
                        }
                        let ids: Vec<Value> = (0..30).map(|_| next().unwrap()["id"].clone()).collect();
                        text(&json!(ids).to_string());
                        answer(json!({"stopReason": "end_turn"}));
                    }
                    "report" => {
                        let args: Vec<String> = std::env::args().skip(1).collect();
                        text(&json!({"args": args, "secret": std::env::var("VOUY_TEST_API_KEY").is_ok(), "system": system, "tools": tools}).to_string());
                        answer(json!({"stopReason": "end_turn"}));
                    }
                    _ => {
                        update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Hidden thought"}}));
                        text("I will ");
                        text("split it.");
                        let mut answers = vec![];
                        let options = json!([{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]);
                        for (n, (method, params)) in [
                            ("session/request_permission", json!({"sessionId": "s1", "toolCall": {"name": "shell"}, "options": options})),
                            ("session/request_permission", json!({"sessionId": "s1", "toolCall": {"name": "clip_split"}, "options": options})),
                            ("libvouy/tool_call", json!({"sessionId": "s1", "toolCallId": "t1", "name": "clip_split", "input": {"at": 2}})),
                            ("libvouy/tool_call", json!({"sessionId": "s1", "toolCallId": "t2", "name": "clip_split", "input": {"at": 0}})),
                            ("libvouy/tool_call", json!({"sessionId": "s1", "toolCallId": "t3", "name": "unknown", "input": {}})),
                            ("fs/read_text_file", json!({"path": "/etc/passwd"})),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            update(json!({"sessionUpdate": "tool_call", "toolCallId": format!("t{n}")}));
                            send(json!({"jsonrpc": "2.0", "id": 100 + n, "method": method, "params": params}));
                            let reply = next().unwrap();
                            assert_eq!(reply["id"], 100 + n);
                            answers.push(if reply["error"].is_null() { reply["result"].clone() } else { reply["error"]["code"].clone() });
                        }
                        text(&json!({"answers": answers, "prompt": prompt}).to_string());
                        // The last words and the end come at the same moment.
                        answer(json!({"stopReason": "end_turn"}));
                    }
                }
            }
            other => panic!("unexpected {other}"),
        }
    }
}

// The tests

fn model(name: &str) -> (Arc<Store>, Arc<dyn ChatModel>) {
    let store = Arc::new(Store::open_with_key_file(folder(name)));
    store.set_setting("vouy", "program", Some(std::env::current_exe().unwrap().to_str().unwrap())).unwrap();
    for local in ["ollama", "lmstudio"] {
        // Port 9 stands for nobody.
        store.set_setting(local, "base_url", Some("http://127.0.0.1:9/v1")).unwrap();
    }
    let mut models = chat_models(store.clone());
    assert_eq!(models.len(), 1);
    (store, models.remove(0))
}

fn tools() -> [ChatTool; 1] {
    [ChatTool { name: "clip.split".into(), description: "Splits a clip".into(), schema: json!({"type": "object"}) }]
}

fn ask(model: &dyn ChatModel, messages: &[(&str, &str)]) -> vv_connect::Result<String> {
    let messages: Vec<(String, String)> = messages.iter().map(|(r, t)| ((*r).to_owned(), (*t).to_owned())).collect();
    let call = |name: &str, input: &Value| {
        assert_eq!(name, "clip.split");
        if input["at"] == 0 { ("There is no clip.".to_owned(), true) } else { ("Split.".to_owned(), false) }
    };
    let seen = RefCell::new(String::new());
    let said = model.converse("Be brief.", &messages, &tools(), &call, &|event| {
        if let ChatEvent::Text(t) = event {
            seen.borrow_mut().push_str(&t);
        }
        true
    })?;
    assert_eq!(said, seen.into_inner());
    Ok(said)
}

fn talks_and_edits() {
    let (store, model) = model("vouy-talk");
    assert_eq!(model.name(), "Vouy");
    let started = Instant::now();
    let said = ask(&*model, &[("user", "Hello"), ("assistant", "Hi"), ("user", "Split it")]).unwrap();
    println!("a whole conversation with a small Vouy takes {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
    let rest = said.strip_prefix("I will split it.\n\n").unwrap_or_else(|| panic!("{said}"));
    let rest: Value = serde_json::from_str(rest).unwrap();
    assert_eq!(
        rest["answers"],
        json!([
            {"outcome": {"outcome": "selected", "optionId": "no"}},
            {"outcome": {"outcome": "selected", "optionId": "yes"}},
            {"content": "Split."},
            {"content": "There is no clip.", "isError": true},
            {"content": "There is no tool called unknown.", "isError": true},
            -32601
        ])
    );
    assert_eq!(rest["prompt"], "What was said before in this conversation:\n\nUser: Hello\n\nYou: Hi\n\nThe new message:\n\nSplit it");

    store.set_setting("vouy", "chat_model", Some("some/model")).unwrap();
    let report: Value = serde_json::from_str(&ask(&*model, &[("user", "report")]).unwrap()).unwrap();
    assert_eq!(report["args"], json!(["acp", "--ask", "--model", "some/model"]));
    assert_eq!(report["secret"], false, "a key from the environment went to the child");
    assert_eq!(report["system"], json!([{"type": "text", "text": "Be brief."}]));
    assert_eq!(report["tools"], json!([{"name": "clip_split", "description": "Splits a clip", "inputSchema": {"type": "object"}}]));

    let provider = all(store).into_iter().find(|p| p.info().id == "vouy").unwrap();
    assert_eq!(provider.check().unwrap(), "Vouy 9.9 answers. Whether its model works shows with the first message.");
}

fn calls_keep_their_order() {
    let (_, model) = model("vouy-order");
    let made = RefCell::new(vec![]);
    let call = |_: &str, input: &Value| {
        made.borrow_mut().push(input["at"].as_u64().unwrap());
        (String::new(), false)
    };
    let said = model.converse("", &[("user".into(), "burst".into())], &tools(), &call, &|_| true).unwrap();
    let order: Vec<u64> = (1..=30).collect();
    assert_eq!(serde_json::from_str::<Vec<u64>>(&said).unwrap(), order);
    assert_eq!(made.into_inner(), order);
}

fn cancels() {
    let name = "vouy-cancel";
    let (_, model) = model(name);
    let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("vouy-connect-{}-{name}", std::process::id()));
    let mark = dir.join("vouy/cancelled");
    let started = Instant::now();
    let seen = RefCell::new(None);
    let result = model.converse("", &[("user".into(), "hang".into())], &[], &|_, _| unreachable!(), &|event| {
        if event == ChatEvent::Text("Wait".into()) {
            *seen.borrow_mut() = Some(Instant::now());
        }
        seen.borrow().is_none_or(|at| at.elapsed() < Duration::from_millis(50))
    });
    assert!(matches!(result, Err(ConnectError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    let until = Instant::now() + Duration::from_secs(2);
    while !mark.exists() {
        assert!(Instant::now() < until, "Vouy was not told");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn fails_clearly() {
    let (_, model) = model("vouy-fails");
    for (text, part) in [("refuse", "declined to answer"), ("error", "No model is set up"), ("crash", "it fell over")] {
        let error = ask(&*model, &[("user", text)]).unwrap_err().to_string();
        assert!(error.contains(part) && error.contains("Vouy"), "{text}: {error}");
    }
}

fn is_missing() {
    let store = Arc::new(Store::open_with_key_file(folder("vouy-missing")));
    store.set_setting("vouy", "program", Some("/no/such/vouy")).unwrap();
    let provider = all(store.clone()).into_iter().find(|p| p.info().id == "vouy").unwrap();
    assert!(provider.check().unwrap_err().to_string().contains("Install it from vo.uy/download"));
    assert!(chat_model_names(store.clone(), "vouy").is_err());
    assert!(chat_model_names(store, "nothing").is_err());
}
