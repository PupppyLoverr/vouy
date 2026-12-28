#![allow(dead_code)]

pub mod host;

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub const MODERN: &str = "2026-07-28";
pub const LONG: Duration = Duration::from_secs(20);
pub const TASKS: &str = "io.modelcontextprotocol/tasks";

/// A request of the current revision.
pub fn modern(id: impl Into<Value>, method: &str, params: Value) -> Value {
    able(id, method, params, json!({}))
}

/// A request from a client with these capabilities.
pub fn able(id: impl Into<Value>, method: &str, mut params: Value, capabilities: Value) -> Value {
    let mut meta = params.get("_meta").cloned().unwrap_or_else(|| json!({}));
    meta["io.modelcontextprotocol/protocolVersion"] = MODERN.into();
    meta["io.modelcontextprotocol/clientCapabilities"] = capabilities;
    params["_meta"] = meta;
    json!({"jsonrpc": "2.0", "id": id.into(), "method": method, "params": params})
}

pub fn plain(id: impl Into<Value>, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id.into(), "method": method, "params": params})
}

pub fn initialize(version: &str, capabilities: Value) -> Value {
    plain("init", "initialize", json!({"protocolVersion": version, "capabilities": capabilities, "clientInfo": {"name": "test", "version": "1"}}))
}

pub fn text(message: &Value) -> &str {
    message["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("no text in {message}"))
}

/// The example server as a child process.
pub struct Pipe {
    pub child: Child,
    pub input: Option<ChildStdin>,
    lines: Receiver<String>,
    paused: Arc<AtomicBool>,
}

impl Pipe {
    pub fn start() -> Self {
        let name = format!("examples/test_server{}", std::env::consts::EXE_SUFFIX);
        let own = std::env::current_exe().unwrap();
        let path = own.ancestors().map(|dir| dir.join(&name)).find(|p| p.exists());
        let path = path.expect("build the example first: cargo build -p vv-mcp --example test_server");
        let mut child = Command::new(path).arg("stdio").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (send, lines) = channel();
        let paused = Arc::new(AtomicBool::new(false));
        let pause = paused.clone();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                while pause.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Pipe { input: child.stdin.take(), child, lines, paused }
    }

    /// Stops reading what the server sends, or goes on with it.
    pub fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
    }

    /// The memory that the server uses, in kilobytes, where the system says so.
    pub fn memory(&self) -> Option<u64> {
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.child.id())).ok()?;
        status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.trim().trim_end_matches(" kB").parse().ok()
    }

    /// A server after the handshake of an older revision.
    pub fn legacy(version: &str, capabilities: Value) -> Self {
        let mut pipe = Pipe::start();
        let answer = pipe.ask(&initialize(version, capabilities));
        assert_eq!(answer["result"]["protocolVersion"], version);
        pipe.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        pipe
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.input.as_mut().unwrap().write_all(bytes).unwrap();
    }

    pub fn send(&mut self, message: &Value) {
        self.raw(format!("{message}\n").as_bytes());
    }

    pub fn next(&self) -> Value {
        self.within(LONG).expect("no message came")
    }

    pub fn within(&self, limit: Duration) -> Option<Value> {
        match self.lines.recv_timeout(limit) {
            Ok(line) => Some(serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line}"))),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => None,
        }
    }

    /// Sends a request and returns its answer. Messages in between are dropped.
    pub fn ask(&mut self, message: &Value) -> Value {
        self.send(message);
        self.answer(&message["id"])
    }

    pub fn answer(&self, id: &Value) -> Value {
        loop {
            let message = self.next();
            if message["id"] == *id && message.get("method").is_none() {
                return message;
            }
        }
    }

    pub fn code(&mut self, message: &Value) -> i64 {
        let answer = self.ask(message);
        answer["error"]["code"].as_i64().unwrap_or_else(|| panic!("not an error: {answer}"))
    }

    /// Closes the input and returns how long the server took to end, with the messages it still sent.
    pub fn close(mut self) -> (Duration, Vec<Value>) {
        drop(self.input.take());
        let start = Instant::now();
        let mut rest = Vec::new();
        while let Some(message) = self.within(LONG) {
            rest.push(message);
        }
        assert!(self.child.wait().unwrap().success());
        (start.elapsed(), rest)
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// An HTTP connection that speaks bytes, so that nothing is hidden by a client library.
pub struct Http {
    pub reader: BufReader<TcpStream>,
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("not JSON: {self:?}"))
    }

    pub fn is_stream(&self) -> bool {
        self.headers.get("content-type").is_some_and(|t| t == "text/event-stream")
    }

    /// The answer, whichever of the two forms it came in.
    pub fn answer(&self) -> Value {
        if self.is_stream() { events(&self.body).pop().expect("an empty stream").1 } else { self.json() }
    }

    pub fn code(&self) -> i64 {
        self.json()["error"]["code"].as_i64().unwrap_or_else(|| panic!("not an error: {self:?}"))
    }
}

/// The id and data of each event. Events without data are left out.
pub fn events(body: &[u8]) -> Vec<(String, Value)> {
    let field = |event: &str, name: &str| event.lines().find_map(|l| l.strip_prefix(name)).unwrap_or("").trim().to_owned();
    let text = String::from_utf8(body.to_vec()).unwrap();
    text.split("\n\n").filter(|e| !field(e, "data:").is_empty()).map(|e| (field(e, "id:"), serde_json::from_str(&field(e, "data:")).unwrap())).collect()
}

impl Http {
    pub fn open(address: SocketAddr) -> Self {
        let socket = TcpStream::connect(address).unwrap();
        socket.set_read_timeout(Some(LONG)).unwrap();
        Http { reader: BufReader::new(socket) }
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.reader.get_mut().write_all(bytes).unwrap();
    }

    pub fn head(&mut self) -> Reply {
        self.try_head().expect("the connection closed without an answer")
    }

    pub fn try_head(&mut self) -> Option<Reply> {
        let mut line = String::new();
        if self.reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let status = line.split(' ').nth(1).unwrap().parse().unwrap();
        let mut headers = HashMap::new();
        loop {
            line.clear();
            self.reader.read_line(&mut line).ok()?;
            let Some((name, value)) = line.trim_end().split_once(':') else { break };
            headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
        }
        Some(Reply { status, headers, body: vec![] })
    }

    /// One piece of a chunked body. Empty at the end.
    pub fn chunk(&mut self) -> Vec<u8> {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        let size = usize::from_str_radix(line.trim(), 16).unwrap_or_else(|_| panic!("bad chunk size {line:?}"));
        let mut bytes = vec![0; size + 2];
        self.reader.read_exact(&mut bytes).unwrap();
        bytes.truncate(size);
        bytes
    }

    /// The next message on an event stream, without the comments and empty events.
    pub fn event(&mut self) -> Option<(String, Value)> {
        loop {
            let chunk = self.chunk();
            if chunk.is_empty() {
                return None;
            }
            if let Some(event) = events(&chunk).pop() {
                return Some(event);
            }
        }
    }

    pub fn reply(&mut self) -> Reply {
        let mut reply = self.head();
        if reply.headers.contains_key("transfer-encoding") {
            loop {
                let chunk = self.chunk();
                if chunk.is_empty() {
                    break;
                }
                reply.body.extend(chunk);
            }
        } else if let Some(length) = reply.headers.get("content-length") {
            reply.body = vec![0; length.parse().unwrap()];
            self.reader.read_exact(&mut reply.body).unwrap();
        }
        reply
    }

    pub fn request(&mut self, method: &str, headers: &[(&str, &str)], body: &str) -> Reply {
        self.start(method, headers, body);
        self.reply()
    }

    pub fn start(&mut self, method: &str, headers: &[(&str, &str)], body: &str) {
        let port = self.reader.get_ref().peer_addr().unwrap().port();
        let mut out = format!("{method} /mcp HTTP/1.1\r\n");
        let given = |name: &str| headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
        for (name, value) in
            [("Host", format!("localhost:{port}")), ("Content-Type", "application/json".into()), ("Accept", "application/json, text/event-stream".into())]
        {
            if !given(name) {
                out += &format!("{name}: {value}\r\n");
            }
        }
        headers.iter().for_each(|(name, value)| out += &format!("{name}: {value}\r\n"));
        if !given("Content-Length") && !given("Transfer-Encoding") {
            out += &format!("Content-Length: {}\r\n", body.len());
        }
        self.write(format!("{out}\r\n{body}").as_bytes());
    }

    /// Sends a request of the current revision with the headers it needs. `extra` headers replace them.
    pub fn send_modern(&mut self, message: &Value, extra: &[(&str, &str)]) {
        let params = &message["params"];
        let name = params["name"].as_str().or(params["uri"].as_str()).or(params["taskId"].as_str());
        let mut headers = vec![("MCP-Protocol-Version", MODERN), ("Mcp-Method", message["method"].as_str().unwrap())];
        headers.extend(name.map(|n| ("Mcp-Name", n)));
        headers.retain(|(name, _)| !extra.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)));
        headers.extend(extra.iter().filter(|(_, value)| *value != "(none)"));
        self.start("POST", &headers, &message.to_string());
    }

    pub fn modern(&mut self, message: &Value, extra: &[(&str, &str)]) -> Reply {
        self.send_modern(message, extra);
        self.reply()
    }
}
