//! Takes the place of an agent in tests. It speaks ACP, and does what the request spells out after "Do:"
//! as a list of `{"tool": …, "args": …}`. `{"say": …}` answers, `{"sleep": ms}` waits, and `{"ask": …}`
//! asks for permission to use another tool. It is not part of the app.

use std::io::{BufRead, BufReader, Lines, Stdin, StdinLock, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

struct Mcp {
    child: Child,
    to: ChildStdin,
    from: Lines<BufReader<ChildStdout>>,
    next: u64,
}

impl Mcp {
    fn start(server: &Value) -> Option<Self> {
        let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect::<Vec<_>>();
        let env = server["env"].as_array().into_iter().flatten().filter_map(|e| Some((e["name"].as_str()?.to_string(), e["value"].as_str()?.to_string())));
        let mut child =
            Command::new(server["command"].as_str()?).args(list(&server["args"])).envs(env).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        let (to, from) = (child.stdin.take()?, BufReader::new(child.stdout.take()?).lines());
        let mut made = Self { child, to, from, next: 0 };
        made.ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stand-in", "version": "1"}}))?;
        Some(made)
    }

    fn ask(&mut self, method: &str, params: Value) -> Option<Value> {
        self.next += 1;
        writeln!(self.to, "{}", json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params})).ok()?;
        serde_json::from_str(&self.from.next()?.ok()?).ok()
    }
}

fn say(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}").and_then(|()| out.flush());
}

fn update(session: &str, update: Value) {
    say(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}));
}

fn acp(stdin: &Stdin) {
    let mut lines = stdin.lock().lines();
    let mut mcp: Option<Mcp> = None;
    while let Some(Ok(line)) = lines.next() {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = message.get("id").cloned() else { continue };
        let params = &message["params"];
        let result = match message["method"].as_str() {
            Some("initialize") => json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}, "authMethods": []}),
            Some("session/new" | "session/load") => {
                mcp = params["mcpServers"].as_array().and_then(|s| s.first()).and_then(Mcp::start);
                json!({"sessionId": params["sessionId"].as_str().unwrap_or("stand-in-1")})
            }
            Some("session/prompt") => {
                let text: String = params["prompt"].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect();
                follow(&text, params["sessionId"].as_str().unwrap_or_default(), mcp.as_mut(), &mut lines);
                json!({"stopReason": "end_turn"})
            }
            Some(_) => json!({}),
            None => continue,
        };
        say(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
    if let Some(mut mcp) = mcp {
        let _ = mcp.child.kill();
    }
}

fn follow(text: &str, session: &str, mut mcp: Option<&mut Mcp>, lines: &mut Lines<StdinLock<'_>>) {
    let chunk = |t: &str| update(session, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}}));
    let Some(at) = text.find("Do:") else { return chunk("Nothing to do.") };
    let steps: Vec<Value> =
        serde_json::Deserializer::from_str(text[at + 3..].trim_start()).into_iter::<Vec<Value>>().next().and_then(Result::ok).unwrap_or_default();
    for (i, step) in steps.iter().enumerate() {
        if let Some(t) = step["say"].as_str() {
            chunk(t);
        } else if let Some(ms) = step["sleep"].as_u64() {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        } else if let Some(tool) = step["ask"].as_str() {
            let call =
                json!({"toolCallId": format!("ask{i}"), "title": tool, "kind": step["kind"].as_str().unwrap_or("execute"), "rawInput": {"command": tool}});
            let options = json!([{"optionId": "yes", "name": "Yes", "kind": "allow_once"}, {"optionId": "no", "name": "No", "kind": "reject_once"}]);
            say(
                &json!({"jsonrpc": "2.0", "id": format!("p{i}"), "method": "session/request_permission", "params": {"sessionId": session, "toolCall": call, "options": options}}),
            );
            let answer: Value = lines.next().and_then(Result::ok).and_then(|l| serde_json::from_str(&l).ok()).unwrap_or_default();
            chunk(&format!("[{tool}: {}]", answer["result"]["outcome"]["optionId"].as_str().unwrap_or("none")));
        } else if let Some(tool) = step["tool"].as_str() {
            let done = mcp.as_deref_mut().and_then(|m| m.ask("tools/call", json!({"name": tool, "arguments": step["args"]}))).unwrap_or_default();
            if step["show"] == true || done["result"]["isError"] != false {
                let content = done["result"]["content"][0]["text"].as_str().unwrap_or("no answer").to_string();
                chunk(&format!("[{tool}: {content}]"));
            }
        }
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(vouy_design_agents::link::COMMAND) {
        if let Err(e) = vouy_design_agents::link::pump() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    acp(&std::io::stdin());
}
