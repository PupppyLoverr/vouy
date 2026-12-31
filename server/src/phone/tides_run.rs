use std::process::Stdio;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::time::{Duration, Instant, timeout_at};

use super::kit::{self, text};
use crate::phone::sessions::now;
use crate::Server;

const LONGEST: Duration = Duration::from_secs(30 * 60);
const STEPS: &str = "20";

struct Rpc<'a> {
    server: &'a Server,
    session: String,
    to: ChildStdin,
    from: tokio::io::Lines<BufReader<ChildStdout>>,
    next: u64,
    access: String,
    end: Instant,
}

impl Rpc<'_> {
    async fn send(&mut self, v: Value) -> Result<(), String> {
        let mut line = v.to_string();
        line.push('\n');
        self.to.write_all(line.as_bytes()).await.map_err(|_| "The engine stopped.".to_string())
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await?;
        loop {
            let line = match timeout_at(self.end, self.from.next_line()).await {
                Err(_) => return Err("This took longer than 30 minutes, so it was stopped.".into()),
                Ok(Ok(Some(line))) => line,
                Ok(_) => return Err("The engine stopped.".into()),
            };
            let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
            if let Some(m) = msg["method"].as_str() {
                if !msg["id"].is_null() {
                    let mut reply = json!({"jsonrpc": "2.0", "id": msg["id"]});
                    match self.answer(m, &msg["params"]) {
                        Ok(v) => reply["result"] = v,
                        Err(e) => reply["error"] = e,
                    }
                    self.send(reply).await?;
                } else if m == "session/update" && !self.session.is_empty() {
                    now::step(self.server, &self.session, &msg["params"]["update"]);
                }
                continue;
            }
            if msg["id"].as_u64() == Some(id) {
                return match msg.get("error").filter(|e| !e.is_null()) {
                    Some(e) => Err(kit::clip(e["message"].as_str().unwrap_or("The engine refused."), 300)),
                    None => Ok(msg["result"].clone()),
                };
            }
        }
    }

    fn answer(&self, method: &str, params: &Value) -> Result<Value, Value> {
        if method != "session/request_permission" {
            return Err(json!({"code": -32601, "message": "Not supported here"}));
        }
        let ok = kit::allowed(&self.access, params["toolCall"]["kind"].as_str());
        let want = if ok { "allow_once" } else { "reject_once" };
        let pick = params["options"].as_array().into_iter().flatten().find(|o| o["kind"] == want).and_then(|o| o["optionId"].as_str());
        let outcome = match pick {
            Some(option) => json!({"outcome": "selected", "optionId": option}),
            None => json!({"outcome": "cancelled"}),
        };
        Ok(json!({"outcome": outcome}))
    }
}

pub async fn turn(server: &Server, owner: &str, t: &Value) -> (String, Result<(), String>) {
    let cwd = text(t, "workspace");
    if !std::path::Path::new(&cwd).is_dir() {
        return (String::new(), Err(format!("The folder {cwd} isn't there anymore.")));
    }
    let mut c = server.config.command(&server.config.engine);
    for (k, v) in server.org.effective_provider_env() {
        c.env(k, v);
    }
    if std::env::var_os("VOUY_MAX_AGENT_STEPS").is_none() {
        c.env("VOUY_MAX_AGENT_STEPS", STEPS);
    }
    #[cfg(unix)]
    c.process_group(0);
    c.arg("acp").current_dir(&cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    let mut child = match c.spawn() {
        Ok(child) => child,
        Err(e) => return (String::new(), Err(format!("The engine didn't start: {e}"))),
    };
    let (Some(to), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
        return (String::new(), Err("The engine didn't start.".into()));
    };
    let mut rpc = Rpc { server, session: String::new(), to, from: BufReader::new(out).lines(), next: 1, access: kit::access_of(&text(t, "access")).into(), end: Instant::now() + LONGEST };
    let mut session = String::new();
    let told = crate::phone::remembered_by(server, owner, &cwd).await;
    let result = async {
        rpc.call("initialize", json!({
            "protocolVersion": 1,
            "clientCapabilities": crate::phone::told_caps(&told),
            "clientInfo": {"name": "vouy-server-tides", "title": "Vouy Tides", "version": env!("CARGO_PKG_VERSION")},
        })).await?;
        let made = rpc.call("session/new", json!({"cwd": cwd, "mcpServers": [], "_meta": {"vouy": {"profileMcpServers": true}}})).await?;
        session = made["sessionId"].as_str().ok_or("The engine didn't start a session.")?.to_string();
        let model = text(t, "model");
        let option = made["configOptions"].as_array().into_iter().flatten().find(|c| c["category"] == "model").and_then(|c| c["id"].as_str().map(str::to_string));
        if let (false, Some(option)) = (model.is_empty(), option) {
            let _ = rpc.call("session/set_config_option", json!({"sessionId": session, "configId": option, "value": model})).await;
        }
        let _ = rpc.call("_vouy/session/rename", json!({"sessionId": session, "title": text(t, "name")})).await;
        rpc.session = session.clone();
        now::left(server, owner, &session, &cwd, &text(t, "name"), "tide");
        let got = rpc.call("session/prompt", json!({"sessionId": session, "prompt": [{"type": "text", "text": text(t, "prompt")}]})).await?;
        match got["stopReason"].as_str() {
            Some("refusal") => Err("The model refused this task.".to_string()),
            Some("cancelled") => Err("It was stopped.".to_string()),
            _ => Ok(()),
        }
    }
    .await;
    now::back(server, &session, result.is_ok());
    if result.is_err() && !session.is_empty() {
        let _ = rpc.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}})).await;
    }
    drop(rpc);
    if tokio::time::timeout(Duration::from_secs(5), child.wait()).await.is_err() {
        #[cfg(unix)]
        if let Some(pid) = child.id() {
            let _ = std::process::Command::new("kill").args(["-TERM", &format!("-{pid}")]).status();
        }
        let _ = child.kill().await;
    }
    (session, result)
}
