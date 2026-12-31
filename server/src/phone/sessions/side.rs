use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Duration, Instant, timeout};

use crate::Server;

const QUIET: Duration = Duration::from_secs(10 * 60);
const ANSWER: Duration = Duration::from_secs(120);
const CONTEXT: usize = 60 << 10;
const SIDES: usize = 8;
const SAFE: [&str; 4] = ["read", "search", "think", "fetch"];

type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Side {
    pub owner: String,
    pub session: String,
    to: mpsc::UnboundedSender<String>,
    pending: Pending,
    next: AtomicU64,
    reply: Arc<Mutex<String>>,
    pub used: Mutex<Instant>,
    busy: tokio::sync::Mutex<()>,
    child: Mutex<Option<tokio::process::Child>>,
}

pub fn decide(msg: &Value) -> Value {
    let kind = msg["toolCall"]["kind"].as_str().unwrap_or_default();
    let question = msg["toolCall"]["_meta"]["vouy"]["question"] == true;
    let want = if SAFE.contains(&kind) && !question { "allow_once" } else { "reject_once" };
    match msg["options"].as_array().into_iter().flatten().find(|o| o["kind"] == want) {
        Some(o) => json!({"outcome": {"outcome": "selected", "optionId": o["optionId"]}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

impl Side {
    async fn call(&self, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
        let id = format!("side-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        lock(&self.pending).insert(id.clone(), tx);
        self.to.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()).map_err(|_| "The side chat stopped.".to_string())?;
        match timeout(wait, rx).await {
            Ok(Ok(got)) => got,
            Ok(Err(_)) => Err("The side chat stopped.".into()),
            Err(_) => Err("The side chat took too long.".into()),
        }
    }

    pub async fn start(server: &Server, owner: &str, cwd: &str) -> Result<Arc<Side>, String> {
        let mut command = server.config.command(&server.config.engine);
        for (k, v) in server.org.effective_provider_env() {
            command.env(k, v);
        }
        command.env("VOUY_PERMISSION_MODE", "ask");
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command.arg("acp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().map_err(|_| "The side chat didn't start.".to_string())?;
        let mut stdin = child.stdin.take().ok_or("The side chat didn't start.")?;
        let mut lines = BufReader::new(child.stdout.take().ok_or("The side chat didn't start.")?).lines();
        let (to, mut from) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(mut line) = from.recv().await {
                line.push('\n');
                if stdin.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
        let pending: Pending = Arc::default();
        let reply: Arc<Mutex<String>> = Arc::default();
        let (answers, words, back) = (pending.clone(), reply.clone(), to.clone());
        tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                let id = v.get("id").filter(|i| !i.is_null()).cloned();
                match (v["method"].as_str(), id) {
                    (Some("session/request_permission"), Some(id)) => {
                        let _ = back.send(json!({"jsonrpc": "2.0", "id": id, "result": decide(&v["params"])}).to_string());
                    }
                    (Some("session/update"), None) => {
                        let u = &v["params"]["update"];
                        if u["sessionUpdate"] == "agent_message_chunk"
                            && let Some(t) = u["content"]["text"].as_str()
                        {
                            let mut w = lock(&words);
                            if w.len() < 1 << 20 {
                                w.push_str(t);
                            }
                        }
                    }
                    (Some(_), Some(id)) => {
                        let _ = back.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Not supported here"}}).to_string());
                    }
                    (None, Some(id)) => {
                        if let Some(tx) = id.as_str().and_then(|i| lock(&answers).remove(i)) {
                            let _ = tx.send(match v.get("error") {
                                Some(e) => Err(e["message"].as_str().unwrap_or("The side chat refused.").to_string()),
                                None => Ok(v["result"].clone()),
                            });
                        }
                    }
                    _ => {}
                }
            }
            lock(&answers).clear();
        });
        let mut side = Side {
            owner: owner.into(),
            session: String::new(),
            to,
            pending,
            next: AtomicU64::new(1),
            reply,
            used: Mutex::new(Instant::now()),
            busy: tokio::sync::Mutex::new(()),
            child: Mutex::new(Some(child)),
        };
        let told = crate::phone::remembered_by(server, owner, cwd).await;
        side.call("initialize", json!({
            "protocolVersion": 1,
            "clientCapabilities": crate::phone::told_caps(&told),
            "clientInfo": {"name": "vouy-server-side", "title": "Vouy side chat", "version": env!("CARGO_PKG_VERSION")},
        }), Duration::from_secs(30)).await?;
        let made = side.call("session/new", json!({"cwd": cwd, "mcpServers": []}), Duration::from_secs(30)).await?;
        side.session = made["sessionId"].as_str().ok_or("The side chat didn't start.")?.to_string();
        let side = Arc::new(side);
        if mode_of(&made).is_some_and(|m| m != "ask") {
            side.close();
            return Err("The side chat could not be kept from changing files, so it did not start.".into());
        }
        Ok(side)
    }

    pub async fn ask(&self, text: &str) -> Result<String, String> {
        let _one = self.busy.lock().await;
        *lock(&self.used) = Instant::now();
        lock(&self.reply).clear();
        let got = self.call("session/prompt", json!({"sessionId": self.session, "prompt": [{"type": "text", "text": text}]}), ANSWER).await;
        *lock(&self.used) = Instant::now();
        if got.is_err() {
            let _ = self.to.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session}}).to_string());
        }
        got?;
        let words = lock(&self.reply).trim().to_string();
        Ok(if words.is_empty() { "No answer came back.".into() } else { words })
    }

    pub fn close(&self) {
        if let Some(mut c) = lock(&self.child).take() {
            let _ = c.start_kill();
        }
    }
}

pub fn mode_of(made: &Value) -> Option<&str> {
    let option = made["configOptions"].as_array().into_iter().flatten().find(|o| o["id"] == "mode");
    option.and_then(|o| o["currentValue"].as_str()).or_else(|| made["modes"]["currentModeId"].as_str())
}

pub fn opening(talk: &[(bool, String, u64)], title: &str, question: &str) -> String {
    let mut lines: Vec<String> = vec![];
    let mut size = 0;
    for (mine, words, _) in talk.iter().rev() {
        let line = format!("{}: {}", if *mine { "Person" } else { "Vouy" }, words);
        size += line.len();
        if size > CONTEXT {
            break;
        }
        lines.push(line);
    }
    lines.reverse();
    format!(
        "This is a side chat about the task \"{title}\". You may read files and search, but do not change anything: no edits, no commands that change files, no installs. Answer briefly and plainly.\n\nThe task so far:\n\n{}\n\nQuestion: {question}",
        lines.join("\n\n")
    )
}

pub struct Sides {
    pub all: Mutex<HashMap<String, Arc<Side>>>,
}

impl Sides {
    pub fn room(&self) -> bool {
        lock(&self.all).len() < SIDES
    }

    pub fn get(&self, id: &str, owner: &str) -> Option<Arc<Side>> {
        lock(&self.all).get(id).filter(|s| s.owner == owner).cloned()
    }

    pub fn put(&self, side: Arc<Side>) {
        lock(&self.all).insert(side.session.clone(), side);
    }

    pub fn take(&self, id: &str) -> Option<Arc<Side>> {
        lock(&self.all).remove(id)
    }

    pub fn quiet(&self) -> Vec<Arc<Side>> {
        let mut all = lock(&self.all);
        let gone: Vec<String> = all.iter().filter(|(_, s)| lock(&s.used).elapsed() > QUIET).map(|(k, _)| k.clone()).collect();
        gone.iter().filter_map(|k| all.remove(k)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_chat_may_read_but_never_change() {
        let opts = json!([{"optionId": "a", "kind": "allow_once"}, {"optionId": "r", "kind": "reject_once"}]);
        let ask = |kind: &str, q: bool| json!({"toolCall": {"kind": kind, "_meta": {"vouy": {"question": q}}}, "options": opts});
        assert_eq!(decide(&ask("read", false))["outcome"]["optionId"], "a");
        assert_eq!(decide(&ask("search", false))["outcome"]["optionId"], "a");
        for k in ["edit", "delete", "move", "execute", "other", "switch_mode", ""] {
            assert_eq!(decide(&ask(k, false))["outcome"]["optionId"], "r", "{k}");
        }
        assert_eq!(decide(&ask("read", true))["outcome"]["optionId"], "r");
        assert_eq!(decide(&json!({"toolCall": {"kind": "edit"}, "options": []}))["outcome"]["outcome"], "cancelled");
        assert_eq!(mode_of(&json!({"configOptions": [{"id": "mode", "currentValue": "ask"}]})), Some("ask"));
        assert_eq!(mode_of(&json!({"configOptions": [{"id": "model"}], "modes": {"currentModeId": "auto"}})), Some("auto"));
        let text = opening(&[(true, "ship it".into(), 0), (false, "Done".into(), 0)], "Release", "why?");
        assert!(text.contains("Person: ship it\n\nVouy: Done") && text.ends_with("Question: why?"));
    }
}
