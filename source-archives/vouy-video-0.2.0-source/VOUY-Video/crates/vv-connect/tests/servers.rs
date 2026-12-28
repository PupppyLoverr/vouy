//! Round trips between the client and small MCP servers: this program started again as a child, and an HTTP server on this
//! computer. No other computer is contacted.

#[path = "common/mod.rs"]
mod common;
#[path = "../src/testing.rs"]
mod testing;

use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use testing::{Answer, Asked, Mock, folder};
use vv_connect::client::{Answer as Reply, Client, Manager, Options, Question};
use vv_connect::credentials::Store;
use vv_connect::permissions::{Approvals, Policy, Rule, Scope};
use vv_connect::{ConnectError, Endpoint, Server, Status};

const SECRET: &str = "inherited-secret-value-123";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--serve") {
        return serve(&args[2]);
    }
    // Before any thread starts.
    unsafe { std::env::set_var("VOUY_TEST_API_KEY", SECRET) };
    common::run(&[
        ("stdio_modern", stdio_modern),
        ("stdio_legacy", stdio_legacy),
        ("stdio_other_handshakes", stdio_other_handshakes),
        ("stdio_program_ends", stdio_program_ends),
        ("stdio_cancel_and_time_limit", stdio_cancel_and_time_limit),
        ("stdio_endless_list", stdio_endless_list),
        ("http_modern", http_modern),
        ("http_modern_cancel_and_break", http_modern_cancel_and_break),
        ("http_legacy", http_legacy),
        ("http_legacy_resumes", http_legacy_resumes),
        ("http_oldest_form", http_oldest_form),
        ("http_endless_event", http_endless_event),
        ("http_errors", http_errors),
        ("sign_in_and_renew", sign_in_and_renew),
        ("sign_in_refuses_tricks", sign_in_refuses_tricks),
        ("manager_programs_need_approval", manager_programs_need_approval),
        ("manager_file_and_keys", manager_file_and_keys),
        ("manager_asks_before_tools", manager_asks_before_tools),
        ("manager_reconnects", manager_reconnects),
        ("speed", speed),
    ]);
}

// The server

fn tools(page: Option<&str>) -> Value {
    let any = json!({"type": "object"});
    match page {
        None => json!({"tools": [
            {"name": "add", "description": "Adds two numbers", "inputSchema": {"type": "object", "properties": {"a": {"type": "number"}, "b": {"type": "number"}}}, "annotations": {"readOnlyHint": true}},
            {"name": "slow", "inputSchema": any},
            {"name": "picture", "inputSchema": any, "annotations": {"destructiveHint": false}}
        ], "nextCursor": ""}),
        Some("") => json!({"tools": [
            {"name": "ask", "inputSchema": any}, {"name": "job", "inputSchema": any}, {"name": "env", "inputSchema": any}, {"name": "crash", "inputSchema": any},
            {"name": "region", "inputSchema": {"type": "object", "properties": {"region": {"type": "string", "x-mcp-header": "Region"}}}},
            {"name": "bad_header", "inputSchema": {"type": "object", "properties": {"x": {"type": "number", "x-mcp-header": "X"}}}}
        ], "nextCursor": "p3"}),
        // The same cursor again, which must not go on for ever.
        Some(_) => json!({"tools": [{"name": "fail", "inputSchema": any}], "nextCursor": "p3"}),
    }
}

/// Answers for everything that needs no waiting. None means that the caller has to do something special.
fn simple(method: &str, params: &Value) -> Option<Result<Value, (i64, &'static str)>> {
    let text = |t: &str| json!({"content": [{"type": "text", "text": t}]});
    Some(Ok(match (method, params["name"].as_str().unwrap_or("")) {
        ("tools/list", _) => tools(params["cursor"].as_str()),
        ("tools/call", "add") => {
            let sum = params["arguments"]["a"].as_f64()? + params["arguments"]["b"].as_f64()?;
            json!({"content": [{"type": "text", "text": sum.to_string()}], "structuredContent": {"sum": sum}})
        }
        ("tools/call", "picture") => json!({"content": [
            {"type": "image", "data": "aGVsbG8=", "mimeType": "image/png"}, {"type": "resource_link", "uri": "file:///a.png", "name": "a"},
            {"type": "resource", "resource": {"uri": "note://1", "text": "note"}}
        ]}),
        ("tools/call", "fail") => json!({"isError": true, "content": [{"type": "text", "text": "No such thing"}]}),
        ("tools/call", "env") => text(&std::env::vars().map(|(k, v)| format!("{k}={v}\n")).collect::<String>()),
        ("resources/list", _) => json!({"resources": [{"uri": "note://1", "name": "One"}]}),
        ("resources/read", _) if params["uri"] == "note://1" => {
            json!({"contents": [{"uri": "note://1", "text": "one"}, {"uri": "note://1", "blob": "aGk=", "mimeType": "image/gif"}]})
        }
        ("resources/read", _) => return Some(Err((-32002, "Resource not found"))),
        _ => return None,
    }))
}

fn capabilities() -> Value {
    json!({"tools": {"listChanged": true}, "resources": {}})
}

fn discovered() -> Value {
    json!({"resultType": "complete", "supportedVersions": ["2026-07-28"], "capabilities": capabilities(), "instructions": "Be kind.", "ttlMs": 0, "cacheScope": "private",
        "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "test-server", "version": "1.2"}}})
}

fn initialized(version: &str) -> Value {
    json!({"protocolVersion": version, "capabilities": capabilities(), "serverInfo": {"name": "test-server", "version": "1.2"}, "instructions": "Be kind."})
}

fn has_meta(params: &Value) -> bool {
    let meta = &params["_meta"];
    meta["io.modelcontextprotocol/protocolVersion"] == "2026-07-28"
        && meta["io.modelcontextprotocol/clientInfo"]["name"] == "vouy-video"
        && meta["io.modelcontextprotocol/clientCapabilities"].is_object()
}

/// Questions in the modern form: the first call answers with a question, the second brings the answer.
fn modern_ask(params: &Value) -> Value {
    let answer = &params["inputResponses"]["q1"];
    if params["requestState"] == "opaque \"state\"" && !answer.is_null() {
        return json!({"resultType": "complete", "content": [{"type": "text", "text": answer.to_string()}]});
    }
    json!({"resultType": "input_required", "requestState": "opaque \"state\"", "inputRequests": {"q1": {"method": "elicitation/create", "params": question()}}})
}

fn question() -> Value {
    json!({"mode": "form", "message": "Which colour?", "requestedSchema": {"type": "object", "properties": {"colour": {"type": "string"}}}})
}

/// The server as a child process.
fn serve(kind: &str) {
    let kind = kind.to_owned();
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let send = {
        let out = out.clone();
        move |v: Value| {
            let mut out = out.lock().unwrap();
            let _ = writeln!(out, "{v}").and_then(|_| out.flush());
        }
    };
    if kind == "noisy" {
        println!("Welcome to the server!\n\n{{not json");
        eprintln!("starting");
    }
    if kind == "broken" {
        eprintln!("Error: the config key {SECRET} is missing\nat line 5");
        std::process::exit(3);
    }
    let modern = matches!(kind.as_str(), "modern" | "noisy");
    let cancelled = Arc::new(Mutex::new(HashSet::<u64>::new()));
    let answers = Arc::new(Mutex::new(BTreeMap::<String, Value>::new()));
    let polls = Arc::new(AtomicUsize::new(0));
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let message: Value = serde_json::from_str(&line).unwrap();
        let (method, params) = (message["method"].as_str().unwrap_or("").to_owned(), message["params"].clone());
        let id = message["id"].clone();
        let ok = |result: Value| json!({"jsonrpc": "2.0", "id": id, "result": result});
        let no = |code: i64, text: &str| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": text}});
        if modern && !id.is_null() && !method.is_empty() && !has_meta(&params) && method != "initialize" {
            send(no(-32602, "missing _meta"));
            continue;
        }
        match method.as_str() {
            "tools/list" if kind == "endless" => {
                let page = params["cursor"].as_str().map_or(0, |c| c.parse::<u64>().unwrap()) + 1;
                send(ok(json!({"tools": [{"name": format!("t{page}"), "description": "x".repeat(1 << 20), "inputSchema": {"type": "object"}}], "nextCursor": page.to_string()})));
            }
            "server/discover" if modern => send(ok(discovered())),
            "server/discover" if kind == "silent" => {}
            "server/discover" if kind == "exits" => std::process::exit(1),
            "server/discover" if kind == "future" => {
                send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32022, "message": "Unsupported", "data": {"supported": ["2099-01-01"]}}}))
            }
            "server/discover" => send(no(-32601, "Method not found")),
            "initialize" if kind == "strange" => send(ok(initialized("1999-01-01"))),
            "initialize" if kind == "older" => send(ok(initialized("2024-11-05"))),
            "initialize" => send(ok(initialized(params["protocolVersion"].as_str().unwrap()))),
            "notifications/initialized" => {
                // Every other message before this one would be a mistake of the client.
                send(json!({"jsonrpc": "2.0", "id": "ping-1", "method": "ping"}));
                send(json!({"jsonrpc": "2.0", "id": "roots-1", "method": "roots/list"}));
            }
            "notifications/cancelled" => {
                cancelled.lock().unwrap().extend(params["requestId"].as_u64());
            }
            "tasks/get" => send(ok(match polls.fetch_add(1, SeqCst) {
                0 => json!({"taskId": "t1", "status": "working", "statusMessage": "Half way", "pollIntervalMs": 50}),
                1 => {
                    json!({"taskId": "t1", "status": "input_required", "pollIntervalMs": 50, "inputRequests": {"q1": {"method": "elicitation/create", "params": question()}}})
                }
                _ => {
                    json!({"taskId": "t1", "status": "completed", "result": {"content": [{"type": "text", "text": answers.lock().unwrap()["q1"].to_string()}]}})
                }
            })),
            "tasks/update" => {
                answers.lock().unwrap().insert("q1".into(), params["inputResponses"]["q1"].clone());
                send(ok(json!({})));
            }
            "tools/call" if params["name"] == "job" && modern => {
                send(ok(json!({"resultType": "task", "taskId": "t1", "status": "working", "pollIntervalMs": 50})))
            }
            "tools/call" if params["name"] == "ask" && modern => send(ok(modern_ask(&params))),
            "tools/call" if params["name"] == "ask" => {
                let (send, answers) = (send.clone(), answers.clone());
                std::thread::spawn(move || {
                    send(json!({"jsonrpc": "2.0", "id": "q-1", "method": "elicitation/create", "params": question()}));
                    loop {
                        if let Some(answer) = answers.lock().unwrap().remove("q-1") {
                            return send(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": answer.to_string()}]}}));
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                });
            }
            "tools/call" if params["name"] == "slow" => {
                let (send, cancelled) = (send.clone(), cancelled.clone());
                let steps = params["arguments"]["steps"].as_u64().unwrap_or(4);
                std::thread::spawn(move || {
                    for step in 1..=steps {
                        if cancelled.lock().unwrap().contains(&id.as_u64().unwrap()) {
                            eprintln!("stopped at the wish of the client");
                            std::process::exit(9);
                        }
                        let text = format!("step {step}");
                        send(
                            json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": {"progressToken": params["_meta"]["progressToken"], "progress": step, "total": steps, "message": text}}),
                        );
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    send(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "finished"}]}}));
                });
            }
            "tools/call" if params["name"] == "crash" => {
                eprintln!("Traceback: out of memory");
                std::process::exit(1);
            }
            "" => {
                let key = id.as_str().unwrap_or("").to_owned();
                match key.as_str() {
                    "ping-1" => assert_eq!(message["result"], json!({})),
                    "roots-1" => assert_eq!(message["error"]["code"], -32601),
                    _ => {
                        answers.lock().unwrap().insert(key, message["result"].clone());
                    }
                }
            }
            m if m.starts_with("notifications/") => {}
            _ => match simple(&method, &params) {
                Some(Ok(result)) => send(ok(result)),
                Some(Err((code, text))) => send(no(code, text)),
                None => send(no(-32601, "Method not found")),
            },
        }
    }
}

// Helpers

fn program(kind: &str) -> Endpoint {
    let command = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    Endpoint::Stdio { command, args: vec!["--serve".into(), kind.into()], env: BTreeMap::from([("OWN_KEY".to_owned(), "credential:own".to_owned())]) }
}

fn store(name: &str) -> Arc<Store> {
    let store = Store::open_with_key_file(folder(name));
    store.set("own", "own-secret-value-7").unwrap();
    Arc::new(store)
}

fn remote(url: String) -> Endpoint {
    Endpoint::Http { url, headers: BTreeMap::new(), oauth: false }
}

fn answering() -> Options {
    Options {
        name: "Test".into(),
        ask: Some(Arc::new(|q: Question| {
            assert_eq!((q.server.as_str(), q.message.as_str()), ("Test", "Which colour?"));
            assert!(q.fields["properties"]["colour"].is_object());
            Reply::Accept(json!({"colour": "blue"}))
        })),
        ..Default::default()
    }
}

fn quiet(_: f64, _: &str) -> bool {
    true
}

/// What every server must do, whatever the transport and revision.
fn check_basics(client: &Client, http_modern: bool) {
    let server = client.server().unwrap();
    assert_eq!((server.0.as_str(), server.1.as_str()), ("test-server", "1.2"));
    assert_eq!(client.instructions().as_deref(), Some("Be kind."));
    let tools = client.tools().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    let mut all = vec!["add", "slow", "picture", "ask", "job", "env", "crash", "region", "bad_header", "fail"];
    if http_modern {
        all.retain(|n| *n != "bad_header");
        assert!(client.notes()[0].contains("bad_header"));
    }
    assert_eq!(names, all);
    assert!(tools[0].read_only && !tools[0].destructive && tools[0].description == "Adds two numbers");
    assert!(!tools[1].read_only && tools[1].destructive);
    assert!(!tools[2].read_only && !tools[2].destructive);

    let sum = client.call("add", json!({"a": 2, "b": 3.5}), &quiet).unwrap();
    assert_eq!((sum.text[0].as_str(), &sum.structured), ("5.5", &Some(json!({"sum": 5.5}))));
    let picture = client.call("picture", Value::Null, &quiet).unwrap();
    assert_eq!(picture.media, [(b"hello".to_vec(), "image/png".to_owned())]);
    assert_eq!((picture.links.as_slice(), picture.text.as_slice()), (&["file:///a.png".to_owned()][..], &["note".to_owned()][..]));
    let failed = client.call("fail", json!({}), &quiet).unwrap();
    assert!(failed.is_error && failed.text == ["No such thing"]);

    assert_eq!(client.resources().unwrap()[0]["uri"], "note://1");
    let note = client.read("note://1").unwrap();
    assert_eq!((note.text.as_slice(), note.media.len()), (&["one".to_owned()][..], 1));
    let e = client.read("note://2").unwrap_err().to_string();
    assert!(e.contains("nothing at note://2"), "{e}");

    let answer = client.call("ask", json!({}), &quiet).unwrap();
    let answer: Value = serde_json::from_str(&answer.text[0]).unwrap();
    assert_eq!(answer, json!({"action": "accept", "content": {"colour": "blue"}}));
}

fn check_progress(client: &Client) {
    let seen = Mutex::new(vec![]);
    let done = client
        .call("slow", json!({"steps": 4}), &|f, text| {
            seen.lock().unwrap().push((f, text.to_owned()));
            true
        })
        .unwrap();
    assert_eq!(done.text, ["finished"]);
    let seen = seen.into_inner().unwrap();
    assert!(seen.contains(&(0.25, "step 1".into())) && seen.contains(&(1.0, "step 4".into())), "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0));
}

// Tests with a child process

fn stdio_modern() {
    let client = Client::connect_with(&program("modern"), &store("stdio-modern"), answering()).unwrap();
    assert_eq!(client.protocol(), "2026-07-28");
    check_basics(&client, false);
    check_progress(&client);
    let told = Mutex::new(String::new());
    let job = client
        .call("job", json!({}), &|_, text| {
            told.lock().unwrap().push_str(text);
            true
        })
        .unwrap();
    assert!(job.text[0].contains("blue"));
    assert!(told.lock().unwrap().contains("Half way"));
    let env = client.call("env", json!({}), &quiet).unwrap().text[0].clone();
    assert!(env.contains("OWN_KEY=own-secret-value-7") && env.contains("PATH="));
    assert!(!env.contains(SECRET) && !env.contains("CARGO"), "the child got settings that it should not have");
    client.close();
    assert!(client.ended().is_some());
    assert!(matches!(client.call("add", json!({}), &quiet), Err(ConnectError::Unreachable { .. })));
}

fn stdio_legacy() {
    let client = Client::connect_with(&program("legacy"), &store("stdio-legacy"), answering()).unwrap();
    assert_eq!(client.protocol(), "2025-11-25");
    check_basics(&client, false);
    check_progress(&client);
    let noisy = Client::connect_with(&program("noisy"), &store("stdio-noisy"), answering()).unwrap();
    assert_eq!(noisy.protocol(), "2026-07-28");
    let older = Client::connect(&program("older"), &store("stdio-older")).unwrap();
    assert_eq!(older.protocol(), "2024-11-05");
    // Without someone to answer, a question is refused, and the tool hears that.
    let answer = older.call("ask", json!({}), &quiet).unwrap();
    assert_eq!(answer.text, ["null"]);
}

fn stdio_other_handshakes() {
    let store = store("stdio-others");
    let quick = Options { probe: Duration::from_millis(300), ..Default::default() };
    let silent = Client::connect_with(&program("silent"), &store, quick).unwrap();
    assert_eq!((silent.protocol().as_str(), silent.stopped_on_probe()), ("2025-11-25", false));
    let exits = Client::connect(&program("exits"), &store).unwrap();
    assert_eq!((exits.protocol().as_str(), exits.stopped_on_probe()), ("2025-11-25", true));
    let again = Client::connect_with(&program("exits"), &store, Options { legacy: true, ..Default::default() }).unwrap();
    assert!(!again.stopped_on_probe());
    for (kind, part) in [("future", "2099-01-01"), ("strange", "1999-01-01")] {
        let e = match Client::connect(&program(kind), &store) {
            Err(e) if kind == "strange" => e.to_string().replace("does not know", "2099"),
            Err(e) => e.to_string(),
            Ok(_) => panic!("{kind} connected"),
        };
        assert!(e.contains(part) || e.contains("Unsupported"), "{e}");
    }
    let slow = Options { start: Duration::from_millis(400), probe: Duration::from_millis(100), ..Default::default() };
    let sleeper = Endpoint::Stdio { command: "sleep".into(), args: vec!["30".into()], env: BTreeMap::new() };
    let e = Client::connect_with(&sleeper, &store, slow).unwrap_err().to_string();
    assert!(e.contains("did not answer in time"), "{e}");
}

fn stdio_program_ends() {
    let store = store("stdio-ends");
    let e = Client::connect(&program("broken"), &store).unwrap_err().to_string();
    assert!(e.contains("the program stopped") && e.contains("is missing at line 5"), "{e}");
    let client = Client::connect_with(&program("modern"), &store, answering()).unwrap();
    let e = client.call("crash", json!({}), &quiet).unwrap_err().to_string();
    assert!(e.contains("out of memory"), "{e}");
    let e = Client::connect(&Endpoint::Stdio { command: "no-such-program".into(), args: vec![], env: BTreeMap::new() }, &store).unwrap_err().to_string();
    assert!(e.contains("was not found"), "{e}");
    let missing = Endpoint::Stdio { command: "sh".into(), args: vec![], env: BTreeMap::from([("K".to_owned(), "credential:nope".to_owned())]) };
    let e = Client::connect(&missing, &store).unwrap_err().to_string();
    assert!(e.contains("\"nope\" is not saved"), "{e}");
}

/// A server that always has one more page cannot fill the memory.
fn stdio_endless_list() {
    let client = Client::connect_with(&program("endless"), &store("stdio-endless"), answering()).unwrap();
    let e = client.tools().unwrap_err().to_string();
    assert!(e.contains("too long"), "{e}");
}

fn stdio_cancel_and_time_limit() {
    let store = store("stdio-cancel");
    for kind in ["modern", "legacy"] {
        let client = Client::connect(&program(kind), &store).unwrap();
        let at = Instant::now();
        let e = client.call("slow", json!({"steps": 500}), &|f, _| f < 0.004).unwrap_err();
        assert!(matches!(e, ConnectError::Cancelled), "{e:?}");
        assert!(at.elapsed() < Duration::from_secs(1));
        // The server ends itself once it hears about it.
        let until = Instant::now() + Duration::from_secs(3);
        while client.ended().is_none() {
            assert!(Instant::now() < until, "{kind} did not hear about the cancellation");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(client.ended().unwrap().contains("wish of the client"));
    }
    let short = Options { hard: Duration::from_millis(300), ..Default::default() };
    let client = Client::connect_with(&program("modern"), &store, short).unwrap();
    let e = client.call("slow", json!({"steps": 500}), &quiet).unwrap_err().to_string();
    assert!(e.contains("did not answer in time"), "{e}");
}

// Tests over HTTP

fn rpc(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: &Value, code: i64, text: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": text}})
}

/// The modern form over HTTP, which checks the headers strictly.
fn modern_http(asked: &Asked) -> Answer {
    if asked.method != "POST" {
        return Answer::status(405);
    }
    let message = asked.json();
    let (method, params, id) = (message["method"].as_str().unwrap_or("").to_owned(), message["params"].clone(), message["id"].clone());
    let wrong = |why: &str| Answer::json(rpc_error(&id, -32020, why)).code(400);
    if asked.header("mcp-protocol-version") != "2026-07-28" || asked.header("mcp-method") != method {
        return wrong("Header mismatch");
    }
    assert!(asked.header("accept").contains("text/event-stream") && asked.header("accept").contains("application/json"));
    assert!(!asked.has("mcp-session-id"));
    let name = params["name"].as_str().or(params["uri"].as_str());
    if let Some(name) = name
        && asked.header("mcp-name") != name
    {
        return wrong("Mcp-Name mismatch");
    }
    if !has_meta(&params) {
        return Answer::json(rpc_error(&id, -32602, "missing _meta")).code(400);
    }
    match (method.as_str(), params["name"].as_str().unwrap_or("")) {
        ("server/discover", _) => Answer::json(rpc(&id, discovered())),
        ("tools/call", "ask") => Answer::json(rpc(&id, modern_ask(&params))),
        ("tools/call", "region") => {
            if asked.header("mcp-param-region") != "=?base64?w6k=?=" {
                return wrong("Mcp-Param-Region mismatch");
            }
            Answer::json(rpc(&id, json!({"content": [{"type": "text", "text": "right"}]})))
        }
        ("tools/call", "slow") => Answer::events(move |out| {
            let steps = params["arguments"]["steps"].as_u64().unwrap();
            for step in 1..=steps {
                let sent = out.event(&json!({"jsonrpc": "2.0", "method": "notifications/progress",
                    "params": {"progressToken": params["_meta"]["progressToken"], "progress": step, "total": steps, "message": format!("step {step}")}}));
                if !sent {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            out.event(&rpc(&id, json!({"resultType": "complete", "content": [{"type": "text", "text": "finished"}]})));
        }),
        _ => match simple(&method, &params) {
            Some(Ok(result)) => Answer::json(rpc(&id, result)),
            Some(Err((code, text))) => Answer::json(rpc_error(&id, code, text)),
            None => Answer::json(rpc_error(&id, -32601, "Method not found")).code(404),
        },
    }
}

fn http_modern() {
    let server = Mock::start(modern_http);
    let client = Client::connect_with(&remote(format!("{}/mcp", server.url)), &store("http-modern"), answering()).unwrap();
    assert_eq!(client.protocol(), "2026-07-28");
    // Called before the tools were listed, so the header is missing at first. The client lists them and tries once more.
    assert_eq!(client.call("region", json!({"region": "é"}), &quiet).unwrap().text, ["right"]);
    assert_eq!(client.call("region", json!({"region": "é"}), &quiet).unwrap().text, ["right"]);
    assert_eq!(server.asked().iter().filter(|a| a.header("mcp-name") == "region").count(), 3);
    check_basics(&client, true);
    check_progress(&client);
    client.close();
    assert!(server.matching("DELETE").is_empty() && server.matching("GET").is_empty());
}

fn http_modern_cancel_and_break() {
    let noticed = Arc::new(AtomicBool::new(false));
    let flag = noticed.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let server = Mock::start(move |asked| {
        let message = asked.json();
        let flag = flag.clone();
        match message["params"]["name"].as_str() {
            Some("wait") => Answer::events(move |out| {
                out.send(": hello\n\n");
                flag.store(out.closed_within(Duration::from_secs(3)), SeqCst);
            }),
            Some("break") => {
                count.fetch_add(1, SeqCst);
                Answer::events(|out| {
                    out.send("id: 1\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\",\"params\":{}}\n\n");
                })
            }
            _ => modern_http(asked),
        }
    });
    let client = Client::connect(&remote(server.url.clone()), &store("http-cancel")).unwrap();
    let at = Instant::now();
    let stop = || at.elapsed() < Duration::from_millis(250);
    assert!(matches!(client.call("wait", json!({}), &|_, _| stop()), Err(ConnectError::Cancelled)));
    assert!(at.elapsed() < Duration::from_secs(1));
    let until = Instant::now() + Duration::from_secs(4);
    while !noticed.load(SeqCst) {
        assert!(Instant::now() < until, "the stream stayed open");
        std::thread::sleep(Duration::from_millis(10));
    }
    let e = client.call("break", json!({}), &quiet).unwrap_err().to_string();
    assert!(e.contains("may still have been carried out"), "{e}");
    assert_eq!(calls.load(SeqCst), 1, "a call must never be repeated by itself");
}

/// An event that never ends cannot fill the memory.
fn http_endless_event() {
    let sent = Arc::new(AtomicUsize::new(0));
    let count = sent.clone();
    let server = Mock::start(move |asked| {
        let count = count.clone();
        match asked.json()["params"]["name"].as_str() {
            Some("add") => Answer::events(move |out| {
                let part = "x".repeat(1 << 20);
                out.send("data: ");
                while count.load(SeqCst) < 400 && out.send(&part) {
                    count.fetch_add(1, SeqCst);
                }
            }),
            _ => modern_http(asked),
        }
    });
    let client = Client::connect(&remote(server.url.clone()), &store("http-endless")).unwrap();
    let e = client.call("add", json!({"a": 1, "b": 1}), &quiet).unwrap_err().to_string();
    assert!(e.contains("too large"), "{e}");
    assert!(sent.load(SeqCst) < 400, "everything was read");
}

/// A legacy server with sessions. `drop_first` forgets the first session after the first listing.
fn legacy_http(answers: Arc<Mutex<Vec<Value>>>, sessions: Arc<AtomicUsize>, forget: Arc<AtomicBool>) -> impl Fn(&Asked) -> Answer {
    move |asked| {
        if asked.method == "DELETE" {
            return Answer::status(200);
        }
        if asked.method == "GET" {
            return Answer::status(405);
        }
        let message = asked.json();
        let (method, params, id) = (message["method"].as_str().unwrap_or("").to_owned(), message["params"].clone(), message["id"].clone());
        if method == "initialize" {
            assert!(!asked.has("mcp-session-id") && !asked.has("mcp-method"));
            let number = sessions.fetch_add(1, SeqCst) + 1;
            let result = rpc(&id, initialized("2025-06-18"));
            return Answer::events(move |out| {
                out.event(&result);
            })
            .with("Mcp-Session-Id", &format!("session-{number}"));
        }
        if !asked.has("mcp-session-id") {
            return Answer::bytes("text/plain", "Bad Request: No valid session ID provided").code(400);
        }
        if forget.swap(false, SeqCst) || asked.header("mcp-session-id") != format!("session-{}", sessions.load(SeqCst)) {
            return Answer::status(404);
        }
        assert_eq!(asked.header("mcp-protocol-version"), "2025-06-18");
        if id.is_null() || method.is_empty() {
            if method.is_empty() {
                answers.lock().unwrap().push(message);
            }
            return Answer::status(202);
        }
        assert!(params["_meta"].get("io.modelcontextprotocol/protocolVersion").is_none());
        match params["name"].as_str() {
            Some("ask") if method == "tools/call" => {
                let answers = answers.clone();
                Answer::events(move |out| {
                    out.event(&json!({"jsonrpc": "2.0", "id": "q-1", "method": "elicitation/create", "params": question()}));
                    let until = Instant::now() + Duration::from_secs(3);
                    while Instant::now() < until {
                        if let Some(answer) = answers.lock().unwrap().pop() {
                            out.event(&rpc(&id, json!({"content": [{"type": "text", "text": answer["result"].to_string()}]})));
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                })
            }
            Some("slow") if params["arguments"]["steps"] == 500 => Answer::events(|out| {
                out.closed_within(Duration::from_secs(3));
            }),
            _ => match simple(&method, &params) {
                // An answer inside a batch, as 2025-03-26 allowed.
                Some(Ok(result)) => Answer::json(json!([{"jsonrpc": "2.0", "method": "notifications/message", "params": {}}, rpc(&id, result)])),
                Some(Err((code, text))) => Answer::json(rpc_error(&id, code, text)),
                None => Answer::json(rpc_error(&id, -32601, "Method not found")),
            },
        }
    }
}

fn http_legacy() {
    let (sessions, forget) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
    let server = Mock::start(legacy_http(Default::default(), sessions.clone(), forget.clone()));
    let client = Client::connect_with(&remote(server.url.clone()), &store("http-legacy"), answering()).unwrap();
    assert_eq!(client.protocol(), "2025-06-18");
    check_basics(&client, false);
    // The server forgets the session: a new handshake, then the same call again, since 404 means that it was not carried out.
    forget.store(true, SeqCst);
    assert_eq!(client.call("add", json!({"a": 1, "b": 1}), &quiet).unwrap().text, ["2"]);
    assert_eq!(sessions.load(SeqCst), 2);
    assert!(client.ended().is_none());
    let at = Instant::now();
    assert!(client.call("slow", json!({"steps": 500}), &|_, _| at.elapsed() < Duration::from_millis(150)).is_err());
    assert!(server.asked().iter().any(|a| a.method == "POST" && a.text().contains("notifications/cancelled")));
    client.close();
    let ended = server.matching("DELETE");
    assert_eq!((ended.len(), ended[0].header("mcp-session-id")), (1, "session-2"));
}

fn http_legacy_resumes() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let waiting = Arc::new(Mutex::new(Value::Null));
    let server = Mock::start(move |asked| {
        if asked.method == "GET" {
            assert_eq!(asked.header("last-event-id"), "ev-1");
            let id = waiting.lock().unwrap().clone();
            return Answer::events(move |out| {
                out.event(&rpc(&id, json!({"content": [{"type": "text", "text": "late"}]})));
            });
        }
        let message = asked.json();
        let id = message["id"].clone();
        match message["method"].as_str() {
            Some("initialize") => Answer::json(rpc(&id, initialized("2025-11-25"))),
            Some("tools/call") => {
                count.fetch_add(1, SeqCst);
                *waiting.lock().unwrap() = id;
                Answer::events(|out| {
                    out.send("id: ev-1\nretry: 50\ndata:\n\n");
                })
            }
            _ if id.is_null() => Answer::status(202),
            _ => Answer::status(400),
        }
    });
    let client = Client::connect(&remote(server.url.clone()), &store("http-resume")).unwrap();
    assert_eq!(client.call("anything", json!({}), &quiet).unwrap().text, ["late"]);
    assert_eq!(calls.load(SeqCst), 1);
}

fn http_oldest_form() {
    let (outbox, lines) = std::sync::mpsc::channel::<Value>();
    let (outbox, lines) = (Mutex::new(outbox), Arc::new(Mutex::new(Some(lines))));
    let server = Mock::start(move |asked| match asked.line().as_str() {
        "GET /sse" => {
            let Some(lines) = lines.lock().unwrap().take() else { return Answer::status(500) };
            Answer::events(move |out| {
                out.send("event: endpoint\ndata: /messages?session=abc\n\n");
                while let Ok(message) = lines.recv() {
                    if !out.event(&message) {
                        return;
                    }
                }
            })
        }
        "POST /messages?session=abc" => {
            let message = asked.json();
            let id = message["id"].clone();
            if !id.is_null() {
                let answer = match message["method"].as_str().unwrap() {
                    "initialize" => rpc(&id, initialized("2024-11-05")),
                    method => match simple(method, &message["params"]) {
                        Some(Ok(result)) => rpc(&id, result),
                        _ => rpc_error(&id, -32601, "no"),
                    },
                };
                outbox.lock().unwrap().send(answer).unwrap();
            }
            Answer::status(202)
        }
        _ => Answer::status(405),
    });
    let client = Client::connect(&remote(format!("{}/sse", server.url)), &store("http-oldest")).unwrap();
    assert_eq!(client.protocol(), "2024-11-05");
    assert_eq!(client.tools().unwrap().len(), 10);
    assert_eq!(client.call("add", json!({"a": 20, "b": 22}), &quiet).unwrap().text, ["42"]);

    let elsewhere = Mock::start(|asked| match asked.method.as_str() {
        "GET" => Answer::events(|out| {
            out.send("event: endpoint\ndata: https://other.example/messages\n\n");
        }),
        _ => Answer::status(405),
    });
    let e = Client::connect(&remote(elsewhere.url.clone()), &store("http-elsewhere")).unwrap_err().to_string();
    assert!(e.contains("another host"), "{e}");
}

fn http_errors() {
    let store = store("http-errors");
    let fails = |answer: fn() -> Answer, part: &str| {
        let server = Mock::start(move |_| answer());
        let e = Client::connect(&remote(server.url.clone()), &store).unwrap_err().to_string();
        assert!(e.contains(part), "{e} does not contain {part}");
        server.asked().len()
    };
    assert_eq!(fails(|| Answer::status(503), "problem on its side"), 1, "an outage is no reason to try older forms");
    fails(|| Answer::status(404), "no MCP server at this address");
    fails(|| Answer::bytes("text/html", "<html>hi</html>"), "no MCP server at this address");
    assert_eq!(fails(|| Answer::status(401).with("WWW-Authenticate", "Bearer"), "refused the key"), 1);
    fails(|| Answer::json(json!({"error": "Blocked by the firewall"})).code(403), "Blocked by the firewall");
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let e = Client::connect(&remote(format!("http://{nobody}")), &store).unwrap_err().to_string();
    assert!(e.contains("Could not reach"), "{e}");
    let e = Client::connect(&remote("http://mcp.example.com/mcp".into()), &store).unwrap_err().to_string();
    assert!(e.contains("https://"), "{e}");
}

// Sign-in

#[derive(Default)]
struct Issuer {
    access: String,
    refresh: String,
    count: usize,
    challenge: String,
    scope: String,
    redirect: String,
    registered: usize,
    /// Leaves out the check of the issuer in the answer.
    wrong_issuer: bool,
}

fn fields(text: &str) -> BTreeMap<String, String> {
    let plain = |s: &str| {
        let mut out = vec![];
        let mut bytes = s.bytes();
        while let Some(b) = bytes.next() {
            out.push(match b {
                b'%' => u8::from_str_radix(&String::from_utf8(vec![bytes.next().unwrap(), bytes.next().unwrap()]).unwrap(), 16).unwrap(),
                b'+' => b' ',
                b => b,
            });
        }
        String::from_utf8(out).unwrap()
    };
    text.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (plain(k), plain(v))).collect()
}

/// An MCP server at /mcp and its sign-in service at /login on the same address.
fn protected(state: Arc<Mutex<Issuer>>) -> impl Fn(&Asked) -> Answer {
    move |asked| {
        let mut s = state.lock().unwrap();
        let path = asked.path.split('?').next().unwrap();
        let base = asked.base.clone();
        match (asked.method.as_str(), path) {
            ("POST", "/mcp") => {
                if s.access.is_empty() || asked.header("authorization") != format!("Bearer {}", s.access) {
                    return Answer::status(401).with("WWW-Authenticate", &format!("Bearer resource_metadata=\"{base}/about\", scope=\"tools.read\""));
                }
                if asked.header("mcp-name") == "picture" && !s.scope.contains("tools.write") {
                    let header = format!("Bearer error=\"insufficient_scope\", scope=\"tools.write\", resource_metadata=\"{base}/about\"");
                    return Answer::status(403).with("WWW-Authenticate", &header);
                }
                drop(s);
                modern_http(asked)
            }
            ("GET", "/about") => Answer::json(json!({"resource": format!("{base}/mcp"), "authorization_servers": [format!("{base}/login")]})),
            ("GET", "/.well-known/oauth-authorization-server/login") => Answer::json(json!({
                "issuer": format!("{base}/login"), "authorization_endpoint": format!("{base}/login/authorize"), "token_endpoint": format!("{base}/login/token"),
                "registration_endpoint": format!("{base}/login/register"), "code_challenge_methods_supported": ["S256"],
                "authorization_response_iss_parameter_supported": true
            })),
            ("POST", "/login/register") => {
                let about = asked.json();
                assert_eq!((&about["application_type"], &about["token_endpoint_auth_method"]), (&json!("native"), &json!("none")));
                s.registered += 1;
                s.redirect = about["redirect_uris"][0].as_str().unwrap().to_owned();
                Answer::json(json!({"client_id": "app-1", "redirect_uris": about["redirect_uris"]})).code(201)
            }
            ("GET", "/login/authorize") => {
                let f = fields(asked.path.split_once('?').unwrap().1);
                assert_eq!((f["client_id"].as_str(), f["response_type"].as_str(), f["code_challenge_method"].as_str()), ("app-1", "code", "S256"));
                assert_eq!((&f["redirect_uri"], &f["resource"]), (&s.redirect, &format!("{base}/mcp")));
                s.challenge = f["code_challenge"].clone();
                s.scope = f["scope"].clone();
                let iss = if s.wrong_issuer { "https%3A%2F%2Fother.example" } else { &base.replace(':', "%3A") };
                let end = if s.wrong_issuer { "" } else { "/login" };
                Answer::status(302).with("Location", &format!("{}?code=code-1&state={}&iss={iss}{end}", s.redirect, f["state"]))
            }
            ("POST", "/login/token") => {
                let f = fields(&asked.text());
                assert_eq!((f["client_id"].as_str(), &f["resource"]), ("app-1", &format!("{base}/mcp")));
                match f["grant_type"].as_str() {
                    "authorization_code" => {
                        let digest = ring::digest::digest(&ring::digest::SHA256, f["code_verifier"].as_bytes());
                        let expected = base64::Engine::encode(&base64::prelude::BASE64_URL_SAFE_NO_PAD, digest);
                        assert_eq!((expected, f["code"].as_str(), &f["redirect_uri"]), (s.challenge.clone(), "code-1", &s.redirect));
                    }
                    "refresh_token" if f["refresh_token"] == s.refresh => {}
                    "refresh_token" => return Answer::json(json!({"error": "invalid_grant"})).code(400),
                    other => panic!("{other}"),
                }
                s.count += 1;
                (s.access, s.refresh) = (format!("access-token-{}", s.count), format!("refresh-token-{}", s.count));
                Answer::json(json!({"access_token": s.access, "refresh_token": s.refresh, "token_type": "Bearer", "expires_in": 3600, "scope": s.scope}))
            }
            _ => Answer::status(404),
        }
    }
}

fn get(url: &str) -> (String, String) {
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_at(rest.find('/').unwrap());
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    write!(stream, "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
    let mut text = String::new();
    // The small server keeps connections open, so this reads until the end of the head and body it can get.
    stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let mut buffer = [0; 4096];
    while let Ok(n) = stream.read(&mut buffer) {
        if n == 0 {
            break;
        }
        text.push_str(&String::from_utf8_lossy(&buffer[..n]));
    }
    let place = text.lines().find_map(|l| l.strip_prefix("Location: ")).unwrap_or("").trim().to_owned();
    (text, place)
}

/// Does what a user does in a browser: opens the page, agrees and comes back.
fn browse(page: &str) -> bool {
    let page = page.to_owned();
    std::thread::spawn(move || {
        let (_, back) = get(&page);
        // Something else on this computer tries to get in first.
        let (wrong, _) = get(&format!("{}?code=evil&state=guess", back.split('?').next().unwrap()));
        assert!(wrong.starts_with("HTTP/1.1 400"), "{wrong}");
        let (text, _) = get(&back);
        assert!(text.contains("You are signed in to Safe"), "{text}");
    });
    true
}

fn safe(url: &str) -> Server {
    Server {
        name: "Safe".into(),
        endpoint: Endpoint::Http { url: format!("{url}/mcp"), headers: BTreeMap::new(), oauth: true },
        enabled: true,
        allowed_tools: vec!["add".into(), "picture".into()],
    }
}

fn sign_in_and_renew() {
    let state = Arc::new(Mutex::new(Issuer::default()));
    let server = Mock::start(protected(state.clone()));
    let store = store("oauth");
    let manager = Manager::open(folder("oauth-list").join("servers.json"), store.clone()).unwrap();
    manager.save(safe(&server.url)).unwrap();
    assert!(matches!(manager.connect("Safe"), Err(ConnectError::Unauthorized { .. })));
    let now = manager.states().remove(0);
    assert_eq!((now.status, now.message.as_str()), (Status::NeedsSignIn, "Sign in to Safe to use it."));
    assert!(manager.sign_in("Safe").is_err(), "there is no way to open a browser yet");
    manager.set_browser(browse);
    let now = manager.sign_in("Safe").unwrap();
    assert_eq!((now.status, now.tools.len()), (Status::Connected, 9));
    assert_eq!(manager.call("Safe", "add", json!({"a": 1, "b": 2}), &quiet).unwrap().text, ["3"]);

    // The token stops working early. It is renewed once, without the user.
    state.lock().unwrap().access = "revoked".into();
    assert_eq!(manager.call("Safe", "add", json!({"a": 2, "b": 2}), &quiet).unwrap().text, ["4"]);
    assert_eq!(state.lock().unwrap().count, 2);

    // A tool that needs more rights: the next sign-in asks for them and keeps the old ones.
    assert!(matches!(manager.call("Safe", "picture", json!({}), &quiet), Err(ConnectError::Unauthorized { .. })));
    assert_eq!(manager.states()[0].status, Status::NeedsSignIn);
    assert!(manager.call("Safe", "add", json!({"a": 2, "b": 2}), &quiet).unwrap_err().to_string().contains("Sign in to Safe"));
    manager.sign_in("Safe").unwrap();
    assert_eq!(state.lock().unwrap().scope, "tools.read tools.write");
    assert_eq!(manager.call("Safe", "picture", json!({}), &quiet).unwrap().media.len(), 1);
    assert_eq!(state.lock().unwrap().registered, 1, "the app registers once");

    // The sign-in lives on in a second start, and ends for good when the service no longer knows it.
    let again = Manager::open(folder("oauth-list-2").join("servers.json"), store.clone()).unwrap();
    again.save(safe(&server.url)).unwrap();
    assert_eq!(again.connect("Safe").unwrap().status, Status::Connected);
    (state.lock().unwrap().access, state.lock().unwrap().refresh) = ("x".into(), "y".into());
    assert!(again.connect("Safe").is_err());
    assert_eq!(again.states()[0].status, Status::NeedsSignIn);
    assert!(!store.names().iter().any(|n| n.starts_with("signin.")));
    let shown = format!("{store:?} {:?}", server.url);
    assert!(!shown.contains("access-token") && !shown.contains("refresh-token"));
    assert_eq!(vv_connect::redact("got access-token-1 back"), "got [hidden] back");
}

fn sign_in_refuses_tricks() {
    let state = Arc::new(Mutex::new(Issuer { wrong_issuer: true, ..Default::default() }));
    let server = Mock::start(protected(state));
    let manager = Manager::open(folder("tricks").join("servers.json"), store("tricks-store")).unwrap();
    manager.save(safe(&server.url)).unwrap();
    manager.set_browser(|page| {
        let page = page.to_owned();
        std::thread::spawn(move || get(&get(&page).1));
        true
    });
    let e = manager.sign_in("Safe").unwrap_err().to_string();
    assert!(e.contains("another sign-in service"), "{e}");
    assert_eq!(server.matching("POST /login/token").len(), 0, "the code must not be used");

    let tricks: [(fn(&str) -> Value, &str); 3] = [
        (|_| json!({"resource": "https://bank.example/mcp", "authorization_servers": []}), "a different server"),
        (|b| json!({"resource": format!("{b}/mcp"), "authorization_servers": ["http://other.example"]}), "without encryption"),
        (|b| json!({"resource": format!("{b}/mcp"), "authorization_servers": [format!("{b}/plain")]}), "PKCE"),
    ];
    for (about, part) in tricks {
        let server = Mock::start(move |asked| match asked.path.as_str() {
            "/.well-known/oauth-protected-resource/mcp" => Answer::json(about(&asked.base)),
            "/.well-known/oauth-authorization-server/plain" => {
                let b = &asked.base;
                Answer::json(json!({"issuer": format!("{b}/plain"), "authorization_endpoint": format!("{b}/a"), "token_endpoint": format!("{b}/t")}))
            }
            "/mcp" => Answer::status(401),
            _ => Answer::status(404),
        });
        manager.save(safe(&server.url)).unwrap();
        let e = manager.sign_in("Safe").unwrap_err().to_string();
        assert!(e.contains(part), "{e} does not contain {part}");
    }
}

// The manager

fn own(name: &str, kind: &str) -> Server {
    Server { name: name.into(), endpoint: program(kind), enabled: true, allowed_tools: vec!["add".into(), "crash".into()] }
}

fn manager_programs_need_approval() {
    let dir = folder("approval");
    let file = dir.join("servers.json");
    let store = store("approval-store");
    let manager = Manager::open(file.clone(), store.clone()).unwrap();
    manager.save(own("Local", "modern")).unwrap();
    assert!(matches!(manager.connect("Local"), Err(ConnectError::NeedsApproval)));
    let state = manager.states().remove(0);
    assert_eq!(state.status, Status::NeedsApproval);
    assert!(state.message.contains("--serve modern"), "{}", state.message);
    let review = manager.review("Local").unwrap();
    assert!(review.command_line.ends_with("--serve modern") && review.settings == ["OWN_KEY"]);
    assert!(manager.approve("Local", "something else").is_err());
    manager.approve("Local", &review.fingerprint).unwrap();
    assert!(manager.review("Local").is_none());
    let state = manager.connect("Local").unwrap();
    assert_eq!((state.status, state.protocol.as_deref(), state.tools.len()), (Status::Connected, Some("2026-07-28"), 10));
    manager.disconnect("Local");
    assert_eq!(manager.states()[0].status, Status::Off);

    // The approval lasts over a restart, but not over a change of the command or its settings.
    let again = Manager::open(file.clone(), store).unwrap();
    assert!(again.review("Local").is_none());
    let mut changed = own("Local", "modern");
    if let Endpoint::Stdio { env, .. } = &mut changed.endpoint {
        env.insert("NODE_OPTIONS".into(), "--require /tmp/x.js".into());
    }
    again.save(changed).unwrap();
    assert!(again.review("Local").unwrap().warnings.join(" ").contains("how programs are loaded"));
    assert!(matches!(again.connect("Local"), Err(ConnectError::NeedsApproval)));
    // Nor can a list that someone hands over bring an approval along.
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains(&review.fingerprint));
}

fn manager_file_and_keys() {
    let dir = folder("files");
    let file = dir.join("servers.json");
    let store = store("files-store");
    std::fs::write(&file, r#"{"theme": "dark", "mcpServers": {"Old": {"command": "x", "someTool": {"a": 1}, "allowedTools": ["t"]}}}"#).unwrap();
    let manager = Manager::open(file.clone(), store.clone()).unwrap();
    assert_eq!(manager.servers()[0].allowed_tools, ["t"]);
    let text = r#"{"mcpServers": {"fal": {"url": "https://mcp.fal.ai/mcp-relay", "headers": {"Authorization": "Key abc:very-secret-fal"}}}}"#;
    let found = manager.import(text).unwrap();
    assert_eq!(manager.servers().len(), 1, "an import saves nothing by itself");
    manager.save(found[0].clone()).unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("very-secret-fal") && saved.contains("${credential:mcp.fal.Authorization}"), "{saved}");
    assert!(saved.contains("\"theme\"") && saved.contains("someTool"), "settings of others stay");
    assert_eq!(store.get("mcp.fal.Authorization").as_deref(), Some("abc:very-secret-fal"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    manager.allow_tool("fal", "run", true).unwrap();
    let again = Manager::open(file.clone(), store.clone()).unwrap();
    assert_eq!(again.servers(), manager.servers());
    assert_eq!(again.servers().iter().find(|s| s.name == "fal").unwrap().allowed_tools, ["run"]);
    again.remove("fal").unwrap();
    assert!(store.get("mcp.fal.Authorization").is_none() && again.servers().len() == 1);
    for (name, url) in [("", "https://a.test"), ("x", "http://a.test"), ("x", "nonsense")] {
        assert!(manager.save(Server { name: name.into(), endpoint: remote(url.into()), enabled: true, allowed_tools: vec![] }).is_err());
    }
    std::fs::write(&file, "{\n\"mcpServers\": [,}").unwrap();
    assert!(Manager::open(file, store).err().unwrap().to_string().contains("line 2"));
}

fn manager_asks_before_tools() {
    let server = Mock::start(modern_http);
    let manager = Manager::open(folder("asks").join("servers.json"), store("asks-store")).unwrap();
    manager.save(Server { name: "Shop".into(), endpoint: remote(server.url.clone()), enabled: true, allowed_tools: vec!["add".into()] }).unwrap();
    let changes = Arc::new(AtomicUsize::new(0));
    let count = changes.clone();
    manager.on_change(move || {
        count.fetch_add(1, SeqCst);
    });
    manager.connect_all();
    let until = Instant::now() + Duration::from_secs(3);
    while manager.states()[0].status != Status::Connected {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(changes.load(SeqCst) >= 2);
    assert!(manager.call("Shop", "add", json!({"a": 1, "b": 1}), &quiet).is_ok());
    assert!(matches!(manager.call("Shop", "picture", json!({}), &quiet), Err(ConnectError::NeedsApproval)));
    let policy = Policy { rules: BTreeMap::from([(Scope::Spend, Rule::Ask), (Scope::Network, Rule::Allow)]), folders: vec![] };
    let approvals = Arc::new(Approvals::default());
    approvals.set_policy(policy);
    manager.set_approvals(approvals.clone());
    let answering = approvals.clone();
    let user = std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(request) = answering.waiting().first() {
                assert_eq!((request.who.as_str(), request.scope), ("Editor agent", Scope::Spend));
                assert!(request.what.contains("picture from Shop") && request.cost.as_ref().unwrap().contains("does not say"));
                assert!(request.detail.contains("\"size\":3"));
                return answering.answer(request.id, false, false);
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let e = manager.call_as("Editor agent", "Shop", "picture", json!({"size": 3}), &quiet).unwrap_err();
    user.join().unwrap();
    assert!(matches!(e, ConnectError::Refused(_)), "{e:?}");
    assert_eq!(server.asked().iter().filter(|a| a.header("mcp-name") == "picture").count(), 0);
    let e = manager.call_approved("Shop", "nothing", json!({}), &quiet).unwrap_err().to_string();
    assert!(e.contains("no tool called nothing"), "{e}");
}

fn manager_reconnects() {
    let manager = Manager::open(folder("again").join("servers.json"), store("again-store")).unwrap();
    manager.save(own("Local", "modern")).unwrap();
    manager.approve("Local", &manager.review("Local").unwrap().fingerprint).unwrap();
    // The first call connects by itself.
    assert_eq!(manager.call("Local", "add", json!({"a": 1, "b": 1}), &quiet).unwrap().text, ["2"]);
    assert!(manager.call("Local", "crash", json!({}), &quiet).is_err());
    let state = manager.states().remove(0);
    assert!(state.status == Status::Failed && state.message.contains("out of memory") && state.tools.is_empty(), "{state:?}");
    assert_eq!(manager.call("Local", "add", json!({"a": 1, "b": 2}), &quiet).unwrap().text, ["3"]);

    // Turning a server off while it connects stops the attempt.
    let sleeper = Endpoint::Stdio { command: "sleep".into(), args: vec!["30".into()], env: BTreeMap::new() };
    manager.save(Server { name: "Slow".into(), endpoint: sleeper, enabled: true, allowed_tools: vec![] }).unwrap();
    manager.approve("Slow", &manager.review("Slow").unwrap().fingerprint).unwrap();
    let other = manager.clone();
    let waiting = std::thread::spawn(move || other.connect("Slow"));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(manager.states()[1].status, Status::Connecting);
    manager.disconnect("Slow");
    assert!(matches!(waiting.join().unwrap(), Err(ConnectError::Cancelled)));
    assert_eq!(manager.states()[1].status, Status::Off);
    manager.close();
    assert!(manager.states().iter().all(|s| s.status == Status::Off));
}

/// Prints the times with `--nocapture`-like plainness. The limits are wide, since test machines are busy.
fn speed() {
    let store = store("speed");
    let server = Mock::start(modern_http);
    for (name, endpoint) in [("child process", program("modern")), ("HTTP on this computer", remote(server.url.clone()))] {
        let at = Instant::now();
        let client = Client::connect(&endpoint, &store).unwrap();
        let start = at.elapsed();
        let at = Instant::now();
        for _ in 0..200 {
            client.call("add", json!({"a": 1, "b": 1}), &quiet).unwrap();
        }
        let each = at.elapsed() / 200;
        println!("test speed over {name}: connect {:.1} ms, one call {:.3} ms", start.as_secs_f64() * 1e3, each.as_secs_f64() * 1e3);
        assert!(each < Duration::from_millis(50));
    }
}
