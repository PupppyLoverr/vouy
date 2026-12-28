//! The HTTP server, spoken to with raw sockets in both eras.

mod common;

use common::*;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vv_mcp::{CallContext, Host, HttpLimits, HttpOptions, HttpServer, Keys, Prompt, Resource, ResourceBody, ResourceTemplate, Tool, ToolResult, serve_http, serve_http_with};

const TOKEN: &str = "s3cret-token-value";

fn host() -> Arc<dyn Host> {
    Arc::new(common::host::TestHost::default())
}

fn server() -> HttpServer {
    serve_http(host(), HttpOptions::default()).unwrap()
}

fn limited(change: impl FnOnce(&mut HttpLimits)) -> HttpServer {
    let mut limits = HttpLimits::default();
    change(&mut limits);
    serve_http_with(host(), HttpOptions::default(), limits).unwrap()
}

fn call(id: i64, tool: &str, arguments: Value) -> Value {
    modern(id, "tools/call", json!({"name": tool, "arguments": arguments}))
}

/// Sends exactly these bytes and returns the status of the answer.
fn raw_status(address: SocketAddr, bytes: &str) -> Option<u16> {
    let mut http = Http::open(address);
    http.write(bytes.as_bytes());
    http.try_head().map(|r| r.status)
}

#[test]
fn a_modern_request() {
    let server = server();
    assert!(server.address.ip().is_loopback());
    let mut http = Http::open(server.address);
    for id in [json!(1), json!("1"), json!("abc")] {
        let reply = http.modern(&modern(id.clone(), "tools/call", json!({"name": "greet", "arguments": {"name": "世界 🎬"}})), &[]);
        assert_eq!((reply.status, &reply.headers["content-type"]), (200, &"application/json".to_owned()));
        assert!(!reply.headers.contains_key("mcp-session-id") && !reply.headers.contains_key("transfer-encoding"));
        let answer = reply.json();
        assert_eq!((&answer["id"], text(&answer)), (&id, "Hello, 世界 🎬!"));
    }
    // A session of the older kind is ignored, unknown or not.
    assert_eq!(http.modern(&modern(1, "server/discover", json!({})), &[("Mcp-Session-Id", "nonsense")]).status, 200);
    let reply = http.modern(&call(2, "test_error_handling", json!({})), &[]);
    assert_eq!((reply.status, &reply.json()["result"]["isError"]), (200, &json!(true)));
    let note = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}});
    let reply = http.modern(&note, &[]);
    assert_eq!((reply.status, reply.body.len()), (202, 0));
}

#[test]
fn headers_repeat_the_body() {
    let server = server();
    let mut http = Http::open(server.address);
    let greet = call(1, "greet", json!({"name": "A"}));
    let mut check = |message: &Value, headers: &[(&str, &str)], status: u16, code: i64| {
        let reply = http.modern(message, headers);
        assert_eq!((reply.status, reply.json()["error"]["code"].as_i64().unwrap_or(0)), (status, code), "{headers:?}");
        assert_eq!(reply.json()["id"], message["id"]);
    };
    check(&greet, &[("MCP-Protocol-Version", "(none)")], 400, -32020);
    check(&greet, &[("MCP-Protocol-Version", "2025-11-25")], 400, -32020);
    check(&greet, &[("Mcp-Method", "(none)")], 400, -32020);
    check(&greet, &[("Mcp-Method", "prompts/get")], 400, -32020);
    check(&greet, &[("Mcp-Method", "Tools/Call")], 400, -32020);
    check(&greet, &[("Mcp-Name", "(none)")], 400, -32020);
    check(&greet, &[("Mcp-Name", "add")], 400, -32020);
    check(&greet, &[("Mcp-Name", "=?base64?Z3JlZXQ=?=")], 200, 0);
    check(&greet, &[("Mcp-Name", "=?base64?!!!?=")], 400, -32020);
    check(&greet, &[("mcp-NAME", "   greet \t"), ("MCP-METHOD", " tools/call ")], 200, 0);
    let prompt = modern(2, "prompts/get", json!({"name": "test_simple_prompt"}));
    check(&prompt, &[], 200, 0);
    check(&prompt, &[("Mcp-Name", "x")], 400, -32020);
    let read = modern(3, "resources/read", json!({"uri": "test://static-text"}));
    check(&read, &[], 200, 0);
    check(&read, &[("Mcp-Name", "(none)")], 400, -32020);

    let region = call(4, "test_header_param", json!({"region": "Zürich ", "count": 7, "deep": {"on": true}}));
    let right = [("Mcp-Param-Region", "=?base64?WsO8cmljaCA=?="), ("Mcp-Param-Count", "7"), ("Mcp-Param-On", "true")];
    check(&region, &right, 200, 0);
    check(&region, &right[..2], 400, -32020);
    check(&region, &[right[0], ("Mcp-Param-Count", "8"), right[2]], 400, -32020);
    check(&region, &[("Mcp-Param-Region", "Zurich"), right[1], right[2]], 400, -32020);
    check(&call(5, "test_header_param", json!({"region": null})), &[], 200, 0);
    check(&call(6, "test_header_param", json!({})), &[("Mcp-Param-Region", "x")], 400, -32020);
}

#[test]
fn errors_have_the_right_status() {
    let server = server();
    let mut http = Http::open(server.address);
    let reply = http.modern(&modern(7, "nope/nope", json!({})), &[]);
    assert_eq!((reply.status, reply.code(), &reply.json()["id"]), (404, -32601, &json!(7)));
    let mut old = modern(1, "tools/list", json!({}));
    old["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = "1900-01-01".into();
    let reply = http.modern(&old, &[("MCP-Protocol-Version", "1900-01-01")]);
    assert_eq!((reply.status, reply.code(), &reply.json()["error"]["data"]["supported"]), (400, -32022, &json!([MODERN])));
    let reply = http.modern(&plain(1, "tools/list", json!({})), &[]);
    assert_eq!((reply.status, reply.code()), (400, -32602), "a version header without metadata");
    let reply = http.modern(&call(1, "test_missing_capability", json!({})), &[]);
    assert_eq!((reply.status, reply.code()), (400, -32021));
    let reply = http.modern(&call(1, "nope", json!({})), &[]);
    assert_eq!((reply.status, reply.code()), (200, -32602));
    let reply = http.modern(&call(1, "panics", json!({})), &[]);
    assert_eq!((reply.status, reply.code()), (200, -32603));

    let version = ("MCP-Protocol-Version", MODERN);
    for (body, code) in [("{", -32700), ("", -32700), ("[]", -32600), ("7", -32600), (r#"{"jsonrpc":"2.0","id":null,"method":"x"}"#, -32600)] {
        let reply = http.request("POST", &[version], body);
        assert_eq!((reply.status, reply.code()), (400, code), "{body}");
        assert!(reply.json().get("id").is_none());
    }
    let batch = json!([modern(1, "tools/list", json!({}))]).to_string();
    assert_eq!(http.request("POST", &[version], &batch).status, 400);
    assert_eq!(http.request("POST", &[], r#"{"jsonrpc":"2.0","id":1,"result":{}}"#).status, 400, "an answer to nothing");
    for method in ["GET", "DELETE", "PUT", "PATCH"] {
        let reply = http.request(method, &[version], "");
        assert!(reply.status == 405 && reply.headers["allow"].contains("POST"), "{method}");
    }
    // Everything so far used one connection. These end it.
    let fresh = |headers: &[(&str, &str)]| Http::open(server.address).request("POST", headers, "{}").status;
    assert_eq!(fresh(&[("Content-Type", "text/plain")]), 415);
    assert_eq!(fresh(&[("Accept", "text/html")]), 406);
    assert_eq!(raw_status(server.address, "POST /other HTTP/1.1\r\nHost: localhost\r\n\r\n"), Some(403), "the port is part of the host");
    let port = server.address.port();
    assert_eq!(raw_status(server.address, &format!("POST /other HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n")), Some(404));
}

#[test]
fn only_local_pages_and_names() {
    let options = HttpOptions { allowed_origins: vec!["https://app.example".into()], ..HttpOptions::default() };
    let server = serve_http(host(), options).unwrap();
    let list = modern(1, "tools/list", json!({}));
    let port = server.address.port();
    let ask = |headers: &[(&str, &str)]| Http::open(server.address).modern(&list, headers);
    for origin in ["http://evil.example", "null", "http://localhost.evil.example", "https://app.example.evil.example", "http://127.0.0.1@evil.example"] {
        let reply = ask(&[("Origin", origin)]);
        assert_eq!((reply.status, reply.headers.contains_key("access-control-allow-origin")), (403, false), "{origin}");
    }
    for origin in ["http://localhost:3000", "http://127.0.0.1:9", "http://[::1]:1", "https://app.example"] {
        let reply = ask(&[("Origin", origin)]);
        assert_eq!((reply.status, reply.headers["access-control-allow-origin"].as_str()), (200, origin));
    }
    for name in ["evil.example".to_owned(), format!("evil.example:{port}"), "localhost:1".into(), format!("localhost.evil.example:{port}"), "".into()] {
        assert!((400..500).contains(&ask(&[("Host", &name)]).status), "{name}");
    }
    assert_eq!(ask(&[("Host", &format!("127.0.0.1:{port}"))]).status, 200);
    assert_eq!(raw_status(server.address, "POST /mcp HTTP/1.1\r\n\r\n"), Some(400));
    assert_eq!(raw_status(server.address, &format!("POST /mcp HTTP/1.1\r\nHost: localhost:{port}\r\nHost: evil.example\r\n\r\n")), Some(403));

    let ask = [("Origin", "http://localhost:3000"), ("Access-Control-Request-Headers", "content-type, mcp-param-region, x-evil")];
    let reply = Http::open(server.address).request("OPTIONS", &ask, "");
    assert_eq!(reply.status, 204);
    let allowed = &reply.headers["access-control-allow-headers"];
    assert!(allowed.contains("mcp-param-region") && allowed.contains("authorization") && !allowed.contains("x-evil"));
    assert_eq!(Http::open(server.address).request("OPTIONS", &[("Origin", "http://evil.example")], "").status, 403);
}

#[test]
fn the_token_guards_everything() {
    let server = serve_http(host(), HttpOptions { token: Some(TOKEN.into()), ..HttpOptions::default() }).unwrap();
    let list = modern(1, "tools/list", json!({}));
    let ask = |value: &str| Http::open(server.address).modern(&list, &[("Authorization", value)]);
    for wrong in ["(none)", "Bearer", "Bearer ", "Bearer wrong", "Bearer s3cret-token-valu", "Bearer s3cret-token-value2", "Basic s3cret-token-value", TOKEN] {
        let reply = ask(wrong);
        assert_eq!((reply.status, reply.headers["www-authenticate"].starts_with("Bearer")), (401, true), "{wrong}");
        assert!(!String::from_utf8_lossy(&reply.body).contains("s3cret"));
    }
    assert_eq!(ask("Bearer s3cret-token-value").status, 200);
    assert_eq!(ask("bearer  s3cret-token-value").status, 200);
    let port = server.address.port();
    for (method, query) in [("POST", format!("?token={TOKEN}")), ("POST", format!("?access_token={TOKEN}")), ("GET", String::new()), ("DELETE", String::new())]
    {
        let head = format!("{method} /mcp{query} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\n\r\n");
        assert_eq!(raw_status(server.address, &head), Some(401), "{method} {query}");
    }
    let reply = Http::open(server.address).request("OPTIONS", &[("Origin", "http://localhost:1")], "");
    assert_eq!(reply.status, 204, "a browser asks without the token");
    // Nothing that an authorised client can read holds the token.
    let mut http = Http::open(server.address);
    let given = format!("Bearer {TOKEN}");
    for method in ["server/discover", "tools/list", "resources/list", "prompts/list", "nope"] {
        assert!(!String::from_utf8_lossy(&http.modern(&modern(1, method, json!({})), &[("Authorization", &given)]).body).contains(TOKEN));
    }
}

#[test]
fn an_open_address_needs_a_token() {
    let at = |address: &str, token: Option<&str>| HttpOptions { address: address.into(), token: token.map(str::to_owned), ..HttpOptions::default() };
    assert!(serve_http(host(), at("0.0.0.0:0", None)).err().unwrap().to_string().contains("token"));
    assert!(serve_http(host(), at("127.0.0.1:0", Some(" "))).is_err());
    assert!(serve_http(host(), at("0.0.0.0:0", Some("x"))).is_ok());
    assert!(serve_http(host(), HttpOptions { path: "mcp".into(), ..HttpOptions::default() }).is_err());
}

#[test]
fn slow_answers_are_streams() {
    let server = server();
    let mut http = Http::open(server.address);
    http.send_modern(&modern(1, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 0.3}, "_meta": {"progressToken": "p"}})), &[]);
    let head = http.head();
    assert!(head.status == 200 && head.is_stream());
    assert_eq!((head.headers["x-accel-buffering"].as_str(), head.headers["cache-control"].as_str()), ("no", "no-cache"));
    let mut messages = vec![];
    while let Some((id, message)) = http.event() {
        assert_eq!(id, "", "modern streams cannot be resumed, so they have no event ids");
        messages.push(message);
    }
    assert!(messages.len() > 3 && messages.last().unwrap()["id"] == 1);
    assert!(messages[..messages.len() - 1].iter().all(|m| m["method"] == "notifications/progress"));
    // The connection goes on after the stream.
    let quick = http.modern(&call(2, "test_tool_with_progress", json!({})), &[]);
    assert!(!quick.is_stream(), "without a token there is nothing to stream");
    let slow = http.modern(&call(3, "slow_compute", json!({"seconds": 1.2})), &[]);
    assert!(slow.is_stream() && text(&slow.answer()).contains("1.2"));
    let slow = http.modern(&call(4, "slow_compute", json!({"seconds": 1.2})), &[("Accept", "application/json")]);
    assert!(!slow.is_stream() && text(&slow.answer()).contains("1.2"));
    let quick = http.modern(&call(5, "test_simple_text", json!({})), &[("Accept", "text/event-stream")]);
    assert!(quick.is_stream() && text(&quick.answer()).contains("simple"));
}

#[test]
fn hanging_up_cancels() {
    let server = server();
    let start = Instant::now();
    // More long calls than there are workers. Later ones run only if the first ones were cancelled.
    for round in 0..2 {
        let clients: Vec<Http> = (0..50)
            .map(|n| {
                let mut http = Http::open(server.address);
                http.send_modern(&call(n, "slow_compute", json!({"seconds": 60, "label": "x"})), &[]);
                http
            })
            .collect();
        std::thread::sleep(Duration::from_millis(100));
        drop(clients);
        std::thread::sleep(Duration::from_millis(300));
        let reply = Http::open(server.address).modern(&call(1, "slow_compute", json!({"seconds": 0.05})), &[]);
        assert!(text(&reply.answer()).contains("0.05"), "round {round}");
    }
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
}

#[test]
fn listening() {
    let server = server();
    let mut http = Http::open(server.address);
    http.send_modern(&modern("L", "subscriptions/listen", json!({"notifications": {"toolsListChanged": true, "unknownKind": true}})), &[]);
    assert!(http.head().is_stream());
    let (_, hello) = http.event().unwrap();
    assert_eq!((&hello["method"], &hello["params"]["notifications"]), (&json!("notifications/subscriptions/acknowledged"), &json!({"toolsListChanged": true})));
    server.notify_prompts_changed();
    server.notify_resource_updated("test://static-text");
    server.notify_tools_changed();
    let (_, change) = http.event().unwrap();
    assert_eq!(change["method"], "notifications/tools/list_changed");
    assert_eq!(change["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"], "L");
    drop(server);
    let (_, last) = http.event().unwrap();
    assert_eq!((&last["id"], &last["result"]["resultType"]), (&json!("L"), &json!("complete")));
    assert!(http.event().is_none(), "the stream ends properly");
}

#[test]
fn quiet_streams_stay_open() {
    let server = limited(|l| l.keep_alive = Duration::from_millis(150));
    let mut http = Http::open(server.address);
    http.send_modern(&modern(1, "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}})), &[]);
    http.head();
    http.chunk();
    assert_eq!(http.chunk(), b": still here\n\n");
    assert_eq!(http.chunk(), b": still here\n\n");
}

/// Starts a session and returns the connection with the headers for it.
fn session(address: SocketAddr, version: &'static str, capabilities: Value) -> (Http, String) {
    let mut http = Http::open(address);
    let reply = http.request("POST", &[], &initialize(version, capabilities).to_string());
    assert_eq!((reply.status, &reply.json()["result"]["protocolVersion"]), (200, &json!(version)));
    let id = reply.headers["mcp-session-id"].clone();
    assert!(id.len() >= 32 && id.bytes().all(|b| b.is_ascii_graphic()));
    let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
    let reply = http.request("POST", &[("Mcp-Session-Id", &id), ("MCP-Protocol-Version", version)], &ready);
    assert_eq!((reply.status, reply.body.len()), (202, 0));
    (http, id)
}

#[test]
fn sessions_of_older_clients() {
    let server = server();
    for version in ["2025-03-26", "2025-06-18", "2025-11-25"] {
        let (mut http, id) = session(server.address, version, json!({}));
        let list = plain(1, "tools/list", json!({})).to_string();
        let with = |extra: &[(&'static str, &'static str)]| {
            [&[("Mcp-Session-Id", id.clone())][..], &extra.iter().map(|(n, v)| (*n, (*v).to_owned())).collect::<Vec<_>>()].concat()
        };
        let mut ask = |method: &str, headers: Vec<(&str, String)>, body: &str| {
            let headers: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
            http.request(method, &headers, body)
        };
        let reply = ask("POST", with(&[]), &list);
        assert!(reply.status == 200 && reply.json()["result"].get("ttlMs").is_none(), "the version header is optional");
        assert_eq!(ask("POST", with(&[("MCP-Protocol-Version", version)]), &list).status, 200);
        assert_eq!(ask("POST", with(&[("MCP-Protocol-Version", "2024-01-01")]), &list).status, 400);
        assert_eq!(ask("POST", vec![], &list).status, 400);
        assert_eq!(ask("POST", vec![("Mcp-Session-Id", "nonsense".into())], &list).status, 404);
        let unknown = ask("POST", with(&[]), &plain(2, "nope", json!({})).to_string());
        assert_eq!((unknown.status, unknown.code()), (200, -32601), "404 would mean that the session has ended");
        assert_eq!(ask("GET", with(&[("Accept", "application/json")]), "").status, 406);
        assert_eq!(ask("GET", vec![("Accept", "text/event-stream".into())], "").status, 400);
        assert_eq!(ask("DELETE", with(&[]), "").status, 204);
        assert_eq!(ask("DELETE", with(&[]), "").status, 404);
        assert_eq!(ask("POST", with(&[]), &list).status, 404);
    }
    // Both kinds of client at the same address.
    assert_eq!(Http::open(server.address).modern(&modern(1, "tools/list", json!({})), &[]).status, 200);
    let reply = Http::open(server.address).request("POST", &[("Accept", "text/event-stream")], &initialize("1999-01-01", json!({})).to_string());
    assert!(reply.is_stream() && reply.answer()["result"]["protocolVersion"] == "2025-11-25");
}

#[test]
fn a_broken_stream_can_be_resumed() {
    let server = server();
    let (mut http, id) = session(server.address, "2025-11-25", json!({}));
    let headers = [("Mcp-Session-Id", id.as_str())];
    let slow = plain(5, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 0.8}, "_meta": {"progressToken": 1}}));
    http.start("POST", &headers, &slow.to_string());
    assert!(http.head().is_stream());
    let first = String::from_utf8(http.chunk()).unwrap();
    assert!(first.starts_with("id: ") && first.contains("retry: ") && first.contains("\ndata: \n\n"), "{first:?}");
    let (event, message) = http.event().unwrap();
    drop(http);
    std::thread::sleep(Duration::from_millis(300));
    let mut http = Http::open(server.address);
    http.start("GET", &[headers[0], ("Last-Event-ID", &event), ("Accept", "text/event-stream")], "");
    assert!(http.head().is_stream());
    let mut last = message["params"]["progress"].as_f64().unwrap();
    let end = loop {
        let (_, message) = http.event().expect("the answer is missing");
        if message["id"] == 5 {
            break message;
        }
        let now = message["params"]["progress"].as_f64().unwrap();
        assert!(now > last && now - last < 0.2, "a gap between {last} and {now}");
        last = now;
    };
    assert!(text(&end).contains("0.8"), "the call went on without its client");
    assert!(http.event().is_none());
}

#[test]
fn a_client_that_stays_away_counts_as_gone() {
    use std::sync::atomic::Ordering;
    let server = server();
    let (mut http, id) = session(server.address, "2025-06-18", json!({}));
    let headers = [("Mcp-Session-Id", id.as_str())];
    common::host::LEFT_ALONE_AFTER_MS.store(0, Ordering::SeqCst);
    http.start("POST", &headers, &plain(7, "tools/call", json!({"name": "left_alone", "arguments": {}})).to_string());
    // While the client listens, and for a short break after it, the call goes on as if someone were there.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(common::host::LEFT_ALONE_AFTER_MS.load(Ordering::SeqCst), 0);
    drop(http);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(common::host::LEFT_ALONE_AFTER_MS.load(Ordering::SeqCst), 0, "a short break is not the end");
    let start = Instant::now();
    while common::host::LEFT_ALONE_AFTER_MS.load(Ordering::SeqCst) == 0 {
        assert!(start.elapsed() < Duration::from_secs(12), "the call never learned that its client had left");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(common::host::LEFT_ALONE_AFTER_MS.load(Ordering::SeqCst) >= 10_000);
}

#[test]
fn the_inbox_of_an_older_client() {
    let server = server();
    let (mut http, id) = session(server.address, "2025-11-25", json!({"elicitation": {}}));
    let headers = [("Mcp-Session-Id", id.as_str()), ("Accept", "application/json, text/event-stream")];
    let mut inbox = Http::open(server.address);
    inbox.start("GET", &headers, "");
    assert!(inbox.head().is_stream());
    inbox.chunk();
    let mut ask = |message: Value| http.request("POST", &headers, &message.to_string());
    ask(plain(1, "resources/subscribe", json!({"uri": "test://watched-resource"})));
    server.notify_resource_updated("test://static-text");
    server.notify_resource_updated("test://watched-resource");
    assert_eq!(inbox.event().unwrap().1["params"], json!({"uri": "test://watched-resource"}));
    server.notify_tools_changed();
    assert_eq!(inbox.event().unwrap().1["method"], "notifications/tools/list_changed");

    // A question comes on the stream of its call, and the answer with a request of its own.
    let mut asking = Http::open(server.address);
    asking.start("POST", &headers, &plain(2, "tools/call", json!({"name": "test_elicitation", "arguments": {"message": "Hm?"}})).to_string());
    asking.head();
    let (_, question) = asking.event().unwrap();
    assert_eq!((&question["method"], &question["params"]["message"]), (&json!("elicitation/create"), &json!("Hm?")));
    let reply = ask(json!({"jsonrpc": "2.0", "id": question["id"], "result": {"action": "accept", "content": {"username": "a", "email": "b"}}}));
    assert_eq!((reply.status, reply.body.len()), (202, 0));
    assert!(text(&asking.event().unwrap().1).contains(r#""username":"a""#));
    let other = session(server.address, "2025-11-25", json!({})).1;
    let stray = json!({"jsonrpc": "2.0", "id": question["id"], "result": {"action": "accept"}}).to_string();
    assert_eq!(Http::open(server.address).request("POST", &[("Mcp-Session-Id", &other)], &stray).status, 202, "without effect");

    // Cancelling from another connection ends the call.
    let mut slow = Http::open(server.address);
    slow.start(
        "POST",
        &headers,
        &plain(3, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 60}, "_meta": {"progressToken": 1}})).to_string(),
    );
    slow.head();
    slow.event().unwrap();
    ask(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 3}}));
    // Without a last message, clients take the stream for broken and ask for the rest of it for ever.
    let last = std::iter::from_fn(|| slow.event()).last().unwrap().1;
    assert_eq!((&last["id"], &last["error"]["code"]), (&json!(3), &json!(-32603)));
    slow.start("POST", &headers, &plain(5, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 60}})).to_string());
    std::thread::sleep(Duration::from_millis(100));
    ask(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 5}}));
    assert_eq!(slow.reply().json()["error"]["message"], "The request was cancelled");
    ask(plain(4, "ping", json!({})));
    drop(server);
    assert!(inbox.event().is_none(), "the inbox ends with the server");
}

#[test]
fn batches() {
    let server = server();
    let batch =
        json!([plain(1, "ping", json!({})), {"jsonrpc": "2.0", "method": "notifications/x"}, plain(2, "tools/call", json!({"name": "test_simple_text"}))]);
    let (mut http, id) = session(server.address, "2025-03-26", json!({}));
    let headers = [("Mcp-Session-Id", id.as_str())];
    let mut answers = http.request("POST", &headers, &batch.to_string()).answer();
    answers.as_array_mut().unwrap().sort_by_key(|a| a["id"].as_i64());
    assert_eq!((&answers[0]["id"], &answers[1]["id"], answers.as_array().unwrap().len()), (&json!(1), &json!(2), 2));
    assert_eq!(http.request("POST", &headers, r#"[{"jsonrpc":"2.0","method":"notifications/x"}]"#).status, 202);
    assert_eq!(http.request("POST", &headers, "[]").status, 400);
    let (mut http, id) = session(server.address, "2025-06-18", json!({}));
    assert_eq!(http.request("POST", &[("Mcp-Session-Id", &id)], &batch.to_string()).status, 400);
}

#[test]
fn bodies_in_pieces_and_smuggling() {
    let server = server();
    let port = server.address.port();
    let body = modern(1, "tools/list", json!({})).to_string();
    let common = format!(
        "POST /mcp HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nMCP-Protocol-Version: {MODERN}\r\nMcp-Method: tools/list\r\n"
    );
    let mut http = Http::open(server.address);
    let (one, two) = body.split_at(10);
    for part in [
        format!("{common}Transfer-Encoding: chunked\r\n\r\n"),
        format!("a;name=value\r\n{one}\r\n"),
        format!("{:X}\r\n{two}\r\n", two.len()),
        "0\r\nTrailer: x\r\n\r\n".to_owned(),
    ] {
        http.write(part.as_bytes());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(http.reply().status, 200);
    // One byte at a time, and two requests at once.
    let whole = format!("{common}Content-Length: {}\r\n\r\n{body}", body.len());
    whole.bytes().for_each(|b| http.write(&[b]));
    assert_eq!(http.reply().status, 200);
    http.write(format!("{whole}{whole}").as_bytes());
    assert_eq!((http.reply().status, http.reply().status), (200, 200));
    let mut waits = Http::open(server.address);
    waits.write(format!("{common}Expect: 100-continue\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes());
    assert_eq!(waits.head().status, 100);
    waits.write(body.as_bytes());
    assert_eq!(waits.reply().status, 200);

    for (head, status) in [
        ("Content-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n", 400),
        ("Content-Length: 5\r\nContent-Length: 6\r\n\r\n123456", 400),
        ("Content-Length: +5\r\n\r\n12345", 400),
        ("Content-Length: -1\r\n\r\n", 400),
        ("Content-Length: 99999999999999999999999\r\n\r\n", 413),
        ("Transfer-Encoding: gzip, chunked\r\n\r\n", 501),
        ("Transfer-Encoding: chunked\r\n\r\nxyz\r\n", 400),
        ("Transfer-Encoding: chunked\r\n\r\n3\r\nabcdef\r\n", 400),
        ("Transfer-Encoding: chunked\r\n\r\nffffffff\r\n", 413),
        ("Transfer-Encoding: chunked\r\n\r\nffffffffffffffffff\r\n", 400),
        ("Bad Header\r\n\r\n", 400),
    ] {
        assert_eq!(raw_status(server.address, &format!("{common}{head}")), Some(status), "{head:?}");
    }
    assert_eq!(raw_status(server.address, "\u{0}\u{1}garbage\r\n\r\n"), Some(400));
    let old = format!("{}Connection: close\r\nContent-Length: {}\r\n\r\n{body}", common.replace("1.1", "1.0"), body.len());
    let mut http = Http::open(server.address);
    http.write(old.as_bytes());
    assert_eq!(http.reply().status, 200);
    assert!(http.try_head().is_none(), "closed as asked");
}

#[test]
fn sizes_and_times_are_limited() {
    let server = limited(|l| {
        l.max_body = 10_000;
        l.read_timeout = Duration::from_millis(400);
        l.idle_timeout = Duration::from_millis(600);
    });
    let port = server.address.port();
    let big = call(1, "echo", json!({"x": "y".repeat(20_000)}));
    let mut http = Http::open(server.address);
    http.send_modern(&call(1, "echo", json!({"x": "y".repeat(5_000)})), &[]);
    assert_eq!(http.reply().status, 200);
    http.send_modern(&big, &[]);
    assert_eq!(http.reply().status, 413);
    assert!(http.try_head().is_none(), "a connection with an unread body is not used again");
    let long = "y".repeat(70_000);
    assert_eq!(Http::open(server.address).request("POST", &[("X-Long", &long)], "{}").status, 431);
    let many: String = (0..150).map(|n| format!("X-{n}: 1\r\n")).collect();
    assert_eq!(raw_status(server.address, &format!("POST /mcp HTTP/1.1\r\nHost: localhost:{port}\r\n{many}\r\n")), Some(431));

    let start = Instant::now();
    assert_eq!(raw_status(server.address, "POST /mcp HT"), Some(408), "half a head");
    let head = format!("POST /mcp HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{{");
    assert_eq!(raw_status(server.address, &head), Some(408), "half a body");
    assert_eq!(raw_status(server.address, ""), None, "an unused connection just closes");
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    // A client that sends a byte now and then does not get more time.
    let mut slow = Http::open(server.address);
    let begun = Instant::now();
    for byte in "POST /mcp HTTP/1.1\r\nHost: localhost\r\n".bytes() {
        if std::io::Write::write_all(slow.reader.get_mut(), &[byte]).is_err() || begun.elapsed() > Duration::from_secs(3) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(begun.elapsed() < Duration::from_secs(3), "{:?}", begun.elapsed());
}

#[test]
fn a_client_that_does_not_read_is_dropped() {
    let server = limited(|l| l.write_timeout = Duration::from_millis(300));
    let big = call(1, "echo", json!({"x": "y".repeat(16 << 20)}));
    let mut stuck = Http::open(server.address);
    stuck.send_modern(&big, &[]);
    std::thread::sleep(Duration::from_millis(1500));
    let start = Instant::now();
    assert_eq!(Http::open(server.address).modern(&call(1, "test_simple_text", json!({})), &[]).status, 200);
    assert!(start.elapsed() < Duration::from_secs(1));
    let mut rest = Vec::new();
    let _ = stuck.reader.get_mut().read_to_end(&mut rest);
    assert!(rest.len() < 16 << 20, "the answer was cut");
}

#[test]
fn connections_are_limited() {
    let server = limited(|l| l.max_connections = 4);
    let list = modern(1, "tools/list", json!({}));
    let mut busy: Vec<Http> = (0..4)
        .map(|n| {
            let mut http = Http::open(server.address);
            http.send_modern(&modern(n, "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}})), &[]);
            http.head();
            http
        })
        .collect();
    assert_eq!(Http::open(server.address).head().status, 503);
    busy.pop();
    std::thread::sleep(Duration::from_millis(300));
    let mut idle = Http::open(server.address);
    assert_eq!(idle.modern(&list, &[]).status, 200);
    // An unused connection makes room for a new one.
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(Http::open(server.address).modern(&list, &[]).status, 200);
}

#[test]
fn sessions_are_limited() {
    let server = limited(|l| l.max_sessions = 3);
    let ids: Vec<String> = (0..5).map(|_| session(server.address, "2025-11-25", json!({})).1).collect();
    let ping = plain(1, "ping", json!({})).to_string();
    let alive: Vec<u16> = ids.iter().map(|id| Http::open(server.address).request("POST", &[("Mcp-Session-Id", id)], &ping).status).collect();
    assert_eq!(alive, [404, 404, 200, 200, 200], "the oldest unused sessions go first");
    let server = limited(|l| l.session_timeout = Duration::from_millis(100));
    let id = session(server.address, "2025-11-25", json!({})).1;
    std::thread::sleep(Duration::from_millis(200));
    session(server.address, "2025-11-25", json!({}));
    assert_eq!(Http::open(server.address).request("POST", &[("Mcp-Session-Id", &id)], &ping).status, 404);
}

#[test]
fn many_calls_at_once() {
    let server = server();
    let address = server.address;
    let start = Instant::now();
    let threads: Vec<_> = (0..100)
        .map(|n| {
            std::thread::spawn(move || {
                let mut http = Http::open(address);
                for round in 0..5 {
                    let id = n * 100 + round;
                    let reply = http.modern(&call(id, "slow_compute", json!({"seconds": 0.05, "label": id.to_string()})), &[]);
                    let answer = reply.answer();
                    assert_eq!(answer["id"], id);
                    assert!(text(&answer).contains(&format!("Computed {id} ")));
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
}

#[test]
fn stops_cleanly() {
    let server = server();
    let address = server.address;
    let mut idle = Http::open(address);
    assert_eq!(idle.modern(&modern(1, "tools/list", json!({})), &[]).status, 200);
    let mut busy = Http::open(address);
    busy.send_modern(&call(9, "slow_compute", json!({"seconds": 60, "label": "x"})), &[]);
    let (mut old, id) = session(address, "2025-11-25", json!({}));
    old.start("POST", &[("Mcp-Session-Id", &id)], &plain(3, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 60}})).to_string());
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    drop(server);
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    let reply = busy.reply();
    assert_eq!((reply.answer()["error"]["code"].as_i64(), &reply.answer()["id"]), (Some(-32603), &json!(9)));
    assert!(idle.try_head().is_none());
    assert!(TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_err(), "the port is free");
    let again = serve_http(host(), HttpOptions { address: address.to_string(), ..HttpOptions::default() });
    assert!(again.is_ok(), "and can be used again at once: {:?}", again.err());
    let _ = old.reader.get_ref().shutdown(Shutdown::Both);
}

#[test]
fn a_task_over_http() {
    let server = server();
    let mut http = Http::open(server.address);
    let able_to = json!({"extensions": {TASKS: {}}});
    let made = http.modern(&able(1, "tools/call", json!({"name": "slow_compute", "arguments": {"seconds": 0.4}}), able_to.clone()), &[]).answer();
    let id = made["result"]["taskId"].as_str().unwrap().to_owned();
    let mut listener = Http::open(server.address);
    listener.send_modern(&able(2, "subscriptions/listen", json!({"notifications": {"taskIds": [id]}}), able_to.clone()), &[]);
    listener.head();
    while listener.event().unwrap().1["params"]["status"] != "completed" {}
    let get = able(3, "tasks/get", json!({"taskId": id}), able_to);
    assert_eq!(http.modern(&get, &[("Mcp-Name", "(none)")]).code(), -32020);
    // The task belongs to whoever knows its id, so another connection can ask for it.
    let done = Http::open(server.address).modern(&get, &[]).answer();
    assert!(done["result"]["result"]["content"][0]["text"].as_str().unwrap().contains("0.4"));
}

/// Answers each caller with what the transport proved about it.
struct Doorman;

impl Host for Doorman {
    fn name(&self) -> (String, String, String) {
        ("doorman".into(), "Doorman".into(), "1".into())
    }
    fn instructions(&self) -> String {
        String::new()
    }
    fn tools(&self) -> Vec<Tool> {
        ["who", "hidden"]
            .iter()
            .map(|name| Tool {
                name: name.to_string(),
                title: name.to_string(),
                description: String::new(),
                input_schema: json!({"type": "object"}),
                output_schema: None,
                annotations: Default::default(),
            })
            .collect()
    }
    fn tools_for(&self, _: Option<&(String, String)>, key: Option<&str>) -> Vec<Tool> {
        self.tools().into_iter().filter(|t| t.name == "who" || key == Some("anna")).collect()
    }
    fn call(&self, name: &str, _: Value, cx: &CallContext) -> ToolResult {
        ToolResult::text(format!("{name} for {}", cx.key.as_deref().unwrap_or("nobody")))
    }
    fn resources(&self) -> Vec<Resource> {
        vec![]
    }
    fn resource_templates(&self) -> Vec<ResourceTemplate> {
        vec![]
    }
    fn read(&self, _: &str) -> Option<(String, ResourceBody)> {
        None
    }
    fn read_for(&self, _: Option<&(String, String)>, key: Option<&str>, uri: &str) -> Option<(String, ResourceBody)> {
        Some(("text/plain".into(), ResourceBody::Text(format!("{uri} for {}", key.unwrap_or("nobody")))))
    }
    fn prompts(&self) -> Vec<Prompt> {
        vec![]
    }
    fn prompt(&self, _: &str, _: &Value) -> Result<Vec<(String, String)>, String> {
        Err("none".into())
    }
}

#[test]
fn each_key_is_its_own_caller() {
    let keys = Keys(Arc::new(|given: &str| match given {
        "key-of-anna" => Some("anna".to_owned()),
        "key-of-ben" => Some("ben".to_owned()),
        _ => None,
    }));
    let server = serve_http(Arc::new(Doorman), HttpOptions { keys: Some(keys.clone()), ..HttpOptions::default() }).unwrap();
    let ask = |bearer: &str, message: &Value| Http::open(server.address).modern(message, &[("Authorization", bearer)]);
    let who = call(1, "who", json!({}));
    assert_eq!(text(&ask("Bearer key-of-anna", &who).answer()), "who for anna");
    assert_eq!(text(&ask("Bearer key-of-ben", &who).answer()), "who for ben");
    for wrong in ["(none)", "Bearer", "Bearer key-of-carl", "Bearer anna", "Basic key-of-anna"] {
        assert_eq!(ask(wrong, &who).status, 401, "{wrong}");
    }
    // The list is the caller's own, and a tool left out of it can still be called by name.
    let names = |bearer: &str| -> Vec<String> {
        ask(bearer, &modern(2, "tools/list", json!({}))).answer()["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!((names("Bearer key-of-anna"), names("Bearer key-of-ben")), (vec!["who".to_owned(), "hidden".to_owned()], vec!["who".to_owned()]));
    assert_eq!(text(&ask("Bearer key-of-ben", &call(3, "hidden", json!({}))).answer()), "hidden for ben");
    let read = ask("Bearer key-of-ben", &modern(4, "resources/read", json!({"uri": "x://1"}))).answer();
    assert_eq!(read["result"]["contents"][0]["text"], "x://1 for ben");
    // A session of an older client belongs to the key that began it.
    let begin = Http::open(server.address).request("POST", &[("Authorization", "Bearer key-of-anna")], &initialize("2025-06-18", json!({})).to_string());
    let session = begin.headers["mcp-session-id"].clone();
    let old = plain(5, "tools/call", json!({"name": "who", "arguments": {}})).to_string();
    let with = |bearer: &str| Http::open(server.address).request("POST", &[("Authorization", bearer), ("Mcp-Session-Id", &session)], &old);
    assert_eq!(text(&with("Bearer key-of-anna").answer()), "who for anna");
    let stolen = with("Bearer key-of-ben");
    assert_eq!(stolen.status, 403, "{}", String::from_utf8_lossy(&stolen.body));
    // With keys, an open address needs no single token, and a token beside the keys still works and proves no name.
    assert!(serve_http(Arc::new(Doorman), HttpOptions { address: "0.0.0.0:0".into(), keys: Some(keys.clone()), ..HttpOptions::default() }).is_ok());
    let both = serve_http(Arc::new(Doorman), HttpOptions { token: Some(TOKEN.into()), keys: Some(keys), ..HttpOptions::default() }).unwrap();
    let given = format!("Bearer {TOKEN}");
    assert_eq!(text(&Http::open(both.address).modern(&who, &[("Authorization", &given)]).answer()), "who for nobody");
}

/// Counts who is here.
#[derive(Default)]
struct Gate(std::sync::Mutex<Vec<String>>);

impl Gate {
    fn note(&self, what: &str, client: Option<&(String, String)>, key: Option<&str>) {
        self.0.lock().unwrap().push(format!("{what} {} {}", client.map_or("nobody", |c| &c.0), key.unwrap_or("-")));
    }

    /// Waits until exactly this was heard.
    fn heard(&self, wanted: &[&str]) {
        let end = Instant::now() + LONG;
        loop {
            let heard = self.0.lock().unwrap().clone();
            if heard == wanted {
                return;
            }
            assert!(heard.len() <= wanted.len() && Instant::now() < end, "{heard:?} and not {wanted:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Host for Gate {
    fn name(&self) -> (String, String, String) {
        Doorman.name()
    }
    fn instructions(&self) -> String {
        String::new()
    }
    fn tools(&self) -> Vec<Tool> {
        Doorman.tools()
    }
    fn call(&self, name: &str, arguments: Value, cx: &CallContext) -> ToolResult {
        Doorman.call(name, arguments, cx)
    }
    fn resources(&self) -> Vec<Resource> {
        vec![]
    }
    fn resource_templates(&self) -> Vec<ResourceTemplate> {
        vec![]
    }
    fn read(&self, _: &str) -> Option<(String, ResourceBody)> {
        None
    }
    fn prompts(&self) -> Vec<Prompt> {
        vec![]
    }
    fn prompt(&self, _: &str, _: &Value) -> Result<Vec<(String, String)>, String> {
        Err("none".into())
    }
    fn arrived(&self, client: Option<&(String, String)>, key: Option<&str>) {
        self.note("+", client, key);
    }
    fn left(&self, client: Option<&(String, String)>, key: Option<&str>) {
        self.note("-", client, key);
    }
}

fn gate(limits: vv_mcp::HttpLimits) -> (Arc<Gate>, vv_mcp::HttpServer) {
    let gate = Arc::new(Gate::default());
    let keys = Keys(Arc::new(|given: &str| Some(given.to_owned())));
    let server = vv_mcp::serve_http_with(gate.clone(), HttpOptions { keys: Some(keys), ..HttpOptions::default() }, limits).unwrap();
    (gate, server)
}

#[test]
fn the_host_hears_who_comes_and_goes() {
    let (gate, server) = gate(vv_mcp::HttpLimits::default());
    let begin = |bearer: &str| Http::open(server.address).request("POST", &[("Authorization", bearer)], &initialize("2025-06-18", json!({})).to_string()).headers["mcp-session-id"].clone();
    // Two connections of one agent are counted, so that the second can end while the first stays.
    let (one, two) = (begin("Bearer anna"), begin("Bearer anna"));
    gate.heard(&["+ test anna", "+ test anna"]);
    let old = plain(5, "tools/call", json!({"name": "who", "arguments": {}})).to_string();
    let with = |method: &str, session: &str, body: &str| Http::open(server.address).request(method, &[("Authorization", "Bearer anna"), ("Mcp-Session-Id", session)], body);
    assert_eq!(text(&with("POST", &one, &old).answer()), "who for anna");
    assert_eq!(with("DELETE", &one, "").status, 204);
    gate.heard(&["+ test anna", "+ test anna", "- test anna"]);
    assert_eq!(with("DELETE", &one, "").status, 404);
    // Whoever is still there when the server stops leaves with it.
    Http::open(server.address).modern(&call(1, "who", json!({})), &[("Authorization", "Bearer ben")]);
    let _ = two;
    drop(server);
    let mut heard = gate.0.lock().unwrap().clone();
    heard.sort();
    assert_eq!(heard, ["+ nobody ben", "+ test anna", "+ test anna", "- nobody ben", "- test anna", "- test anna"]);
}

#[test]
fn a_silent_client_counts_as_gone_and_can_come_back() {
    let short = vv_mcp::HttpLimits { quiet_timeout: Duration::from_millis(300), session_timeout: Duration::from_millis(1500), ..Default::default() };
    let (gate, server) = gate(short);
    let begin = Http::open(server.address).request("POST", &[("Authorization", "Bearer anna")], &initialize("2025-06-18", json!({})).to_string());
    let session = begin.headers["mcp-session-id"].clone();
    let ask = || Http::open(server.address).request("POST", &[("Authorization", "Bearer anna"), ("Mcp-Session-Id", &session)], &plain(5, "tools/call", json!({"name": "who", "arguments": {}})).to_string());
    gate.heard(&["+ test anna", "- test anna"]);
    // The session is still there, and the client is back with its next call.
    assert_eq!(ask().status, 200);
    gate.heard(&["+ test anna", "- test anna", "+ test anna", "- test anna"]);
    // In the end the session is over too, also when no other client comes.
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(ask().status, 404);
    // Without a session: a client that listens stays, and one that stops listening is gone.
    let mut listener = Http::open(server.address);
    listener.send_modern(&modern(1, "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}})), &[("Authorization", "Bearer ben")]);
    listener.head();
    std::thread::sleep(Duration::from_millis(900));
    let before = ["+ test anna", "- test anna", "+ test anna", "- test anna", "+ nobody ben"];
    gate.heard(&before);
    drop(listener);
    gate.heard(&[&before[..], &["- nobody ben"]].concat());
}

#[test]
fn the_end_of_a_pipe_is_heard() {
    for (first, name) in [(initialize("2025-06-18", json!({})), "test"), (modern(1, "tools/list", json!({})), "nobody")] {
        let gate = Arc::new(Gate::default());
        let (input, mut write) = std::io::pipe().unwrap();
        let host = gate.clone();
        let server = std::thread::spawn(move || vv_mcp::serve_streams(host, input, std::io::sink()));
        write.write_all(format!("{first}\n").as_bytes()).unwrap();
        gate.heard(&[&format!("+ {name} -")]);
        drop(write);
        server.join().unwrap().unwrap();
        gate.heard(&[&format!("+ {name} -"), &format!("- {name} -")]);
    }
}
