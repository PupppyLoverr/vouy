use std::collections::{HashMap, HashSet, VecDeque};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::AbortHandle;
use tokio::time::{Instant, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, frame::coding::CloseCode};
use tokio_tungstenite::tungstenite::{Bytes, Message};

use crate::{ALONE, PING, SILENT, Server, WsIdentity, env, folders, new_folder, said};

const VERSION: u64 = 1;
const LOG: usize = 8 << 20;
const KEYS: usize = 64;
const RUNS: usize = 16;
const IDLE: Duration = Duration::from_secs(10 * 60);
const LISTER: Duration = Duration::from_secs(60);
const SWEEP: Duration = Duration::from_secs(15);
const CALL: Duration = Duration::from_secs(120);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

type Waiting = Arc<Mutex<Option<HashMap<String, oneshot::Sender<Result<Value, String>>>>>>;

struct Engine {
    to: Mutex<Option<mpsc::UnboundedSender<String>>>,
    waiting: Waiting,
    next: AtomicU64,
    pid: Option<u32>,
}

impl Engine {
    fn start(server: &Server, mut heard: impl FnMut(Option<Value>, String) + Send + 'static) -> Result<Self, String> {
        let mut command = server.config.command(&server.config.engine);
        for (k, v) in server.org.effective_provider_env() {
            command.env(k, v);
        }
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command.arg("acp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The engine didn't start: {e}"))?;
        let pid = child.id();
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        let mut lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).split(b'\n');
        let mut stderr = child.stderr.take().ok_or("no stderr")?;
        let (to, mut from) = mpsc::unbounded_channel::<String>();
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        let last_words = tokio::spawn(async move {
            let (mut kept, mut buf) = (Vec::new(), [0u8; 4096]);
            while let Ok(n @ 1..) = stderr.read(&mut buf).await {
                kept.extend_from_slice(&buf[..n]);
                let extra = kept.len().saturating_sub(4000);
                kept.drain(..extra);
            }
            String::from_utf8_lossy(&kept).lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().chars().take(200).collect::<String>()
        });
        let writer = tokio::spawn(async move {
            while let Some(mut line) = from.recv().await {
                line.push('\n');
                if stdin.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
        let answers = waiting.clone();
        let reader = tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_segment().await {
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                if v["method"].is_string() {
                    heard(Some(v), String::new());
                } else if let Some(tx) = v["id"].as_str().and_then(|id| lock(&answers).as_mut()?.remove(id)) {
                    let _ = tx.send(match v.get("error") {
                        Some(e) => Err(e["message"].as_str().unwrap_or("The engine refused.").to_string()),
                        None => Ok(v["result"].clone()),
                    });
                }
            }
            let words = timeout(Duration::from_secs(2), last_words).await.ok().and_then(Result::ok).unwrap_or_default();
            lock(&answers).take();
            heard(None, words);
        });
        tokio::spawn(async move {
            let _ = writer.await;
            if timeout(Duration::from_secs(10), child.wait()).await.is_err() {
                let _ = child.kill().await;
            }
            let _ = timeout(Duration::from_secs(5), reader).await;
        });
        Ok(Self { to: Mutex::new(Some(to)), waiting, next: AtomicU64::new(1), pid })
    }

    fn write(&self, line: String) -> Result<(), String> {
        lock(&self.to).as_ref().and_then(|t| t.send(line).ok()).ok_or_else(|| "The engine stopped.".to_string())
    }

    fn ask(&self, method: &str, params: Value) -> Result<oneshot::Receiver<Result<Value, String>>, String> {
        let id = format!("hub-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        lock(&self.waiting).as_mut().ok_or("The engine stopped.")?.insert(id.clone(), tx);
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string())?;
        Ok(rx)
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let rx = self.ask(method, params)?;
        match timeout(CALL, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err("The engine stopped.".into()),
            Err(_) => Err("The engine took too long.".into()),
        }
    }

    async fn hello(&self, words: &str, tools: Vec<Value>) -> Result<(), String> {
        let mut caps = json!({"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false, "session": {"notices": {}}, "_meta": {"vouy": {"configOptionUpdates": true}}});
        if !words.is_empty() || !tools.is_empty() {
            caps["libvouy"] = json!({"instructions": words, "tools": tools});
        }
        self.call("initialize", json!({
            "protocolVersion": 1,
            "clientCapabilities": caps,
            "clientInfo": {"name": "vouy-server", "title": "Vouy server", "version": env!("CARGO_PKG_VERSION")},
        })).await.map(drop)
    }

    fn close(&self) {
        lock(&self.to).take();
    }
}

struct Ask {
    engine_id: Value,
    msg: Value,
}

struct Inner {
    session: String,
    cwd: String,
    title: Option<String>,
    log: VecDeque<(u64, Arc<str>)>,
    bytes: usize,
    next: u64,
    asks: HashMap<String, Ask>,
    prompts: HashSet<u64>,
    failed: bool,
    began: Option<u64>,
    doing: Option<String>,
    options: Value,
    commands: Value,
    cursor: Value,
    keys: VecDeque<(String, Value)>,
    by: WsIdentity,
    watchers: usize,
    quiet_since: Instant,
    over: bool,
    answered: VecDeque<(String, String)>,
}

struct Run {
    id: String,
    owner: String,
    engine: Engine,
    inner: Mutex<Inner>,
    out: broadcast::Sender<Arc<str>>,
    news: broadcast::Sender<(String, Arc<str>)>,
    server: Weak<Server>,
    gate: Arc<tokio::sync::Mutex<()>>,
}

impl Inner {
    fn row(&self, run: &str) -> Value {
        let ask = self.asks.values().next().map(|a| {
            let tool = &a.msg["toolCall"];
            let word = |k: &str| tool["rawInput"][k].as_str().map(|t| t.chars().take(200).collect::<String>());
            json!({"kind": tool["kind"], "title": tool["title"], "rawInput": {"command": word("command"), "path": word("path"), "url": word("url")}})
        });
        let question = self.asks.values().next().is_some_and(|a| crate::phone::sessions::is_question(&a.msg));
        json!({"session": self.session, "run": run, "cwd": self.cwd, "title": self.title, "state": self.state(), "ask": ask, "question": question, "started": self.began, "doing": self.doing})
    }

    fn state(&self) -> &'static str {
        if !self.asks.is_empty() {
            "waiting"
        } else if !self.prompts.is_empty() {
            "working"
        } else if self.failed {
            "failed"
        } else {
            "idle"
        }
    }
}

impl Run {
    fn say(&self, v: Value) {
        let _ = self.out.send(v.to_string().into());
    }

    fn row(&self, i: &Inner) {
        let mut row = i.row(&self.id);
        if let (Some(server), "idle" | "failed") = (self.server.upgrade(), i.state()) {
            let mut one = vec![row.clone()];
            crate::phone::sessions::dress(&server, &self.owner, &mut one);
            row = one.pop().unwrap_or(row);
        }
        let row = json!({"list": row});
        let _ = self.news.send((self.owner.clone(), row.to_string().into()));
    }

    fn keep(&self, i: &mut Inner, msg: &Value) {
        let seq = i.next;
        i.next += 1;
        let line: Arc<str> = json!({"run": self.id, "seq": seq, "msg": msg}).to_string().into();
        i.bytes += line.len();
        i.log.push_back((seq, line.clone()));
        while i.bytes > LOG && i.log.len() > 1 {
            if let Some((_, old)) = i.log.pop_front() {
                i.bytes -= old.len();
            }
        }
        let _ = self.out.send(line);
    }

    fn heard(&self, v: Value) {
        let mut i = lock(&self.inner);
        let id = v.get("id").filter(|id| !id.is_null());
        match (v["method"].as_str().unwrap_or_default(), id) {
            ("session/update", None) => {
                let u = &v["params"]["update"];
                let was = (i.title.clone(), i.doing.clone());
                match u["sessionUpdate"].as_str().unwrap_or_default() {
                    "session_info_update" => if let Some(t) = u["title"].as_str().filter(|t| !crate::phone::sessions::placeholder(t)) {
                        i.title = Some(t.to_string());
                    },
                    "config_option_update" => i.options = u["configOptions"].clone(),
                    "available_commands_update" => i.commands = u["availableCommands"].clone(),
                    _ => {}
                }
                self.keep(&mut i, &v["params"]);
                if let Some(words) = crate::phone::sessions::now::doing(u).filter(|_| !i.prompts.is_empty()) {
                    i.doing = Some(words);
                }
                if (&i.title, &i.doing) != (&was.0, &was.1) {
                    self.row(&i);
                }
            }
            ("session/request_permission", Some(id)) => {
                let name = id.as_str().map_or_else(|| id.to_string(), str::to_string);
                self.say(json!({"run": self.id, "ask": name, "open": true, "msg": v["params"]}));
                i.asks.insert(name, Ask { engine_id: id.clone(), msg: v["params"].clone() });
                self.row(&i);
            }
            ("libvouy/tool_call", Some(id)) => {
                let (to, id) = (lock(&self.engine.to).clone(), id.clone());
                let reply = move |result: Value| drop(to.map(|t| t.send(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string())));
                match self.server.upgrade() {
                    Some(server) => {
                        let call = crate::phone::tools::Call { run: self.id.clone(), cwd: i.cwd.clone(), said: crate::phone::tools::said(i.log.iter().map(|l| &*l.1)), who: i.by.clone() };
                        crate::phone::tools::spawn(server, call, v["params"].clone(), reply);
                    }
                    None => reply(json!({"content": "The server is stopping.", "isError": true})),
                }
            }
            (_, Some(id)) => {
                let _ = self.engine.write(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Not supported here"}}).to_string());
            }
            _ => {}
        }
    }

    fn ended(&self, words: String) {
        let mut i = lock(&self.inner);
        i.over = true;
        i.asks.clear();
        i.failed = !i.prompts.is_empty();
        if i.failed {
            self.mark_end(&i);
            crate::phone::sessions::ended(&self.owner, &i.session, &i.cwd, i.title.as_deref(), &Err(words.clone()));
        }
        i.prompts.clear();
        i.doing = None;
        self.say(json!({"run": self.id, "over": true, "error": words}));
        self.row(&i);
    }

    fn prompt(self: &Arc<Self>, key: &str, blocks: &Value, by: WsIdentity) -> Result<Value, String> {
        if !blocks.as_array().is_some_and(|b| !b.is_empty()) {
            return Err("There is nothing to send.".into());
        }
        let mut i = lock(&self.inner);
        if i.over {
            return Err("This task closed. Open it again.".into());
        }
        if let Some((_, answer)) = i.keys.iter().find(|(k, _)| !key.is_empty() && k == key) {
            return Ok(answer.clone());
        }
        let steer = !i.prompts.is_empty();
        if steer && blocks.as_array().is_some_and(|b| b.iter().any(|b| b["type"] != "text")) {
            return Err("Pictures and files can be added once this turn is done.".into());
        }
        let mut params = json!({"sessionId": i.session, "prompt": blocks});
        if steer {
            params["_meta"] = json!({"vouy": {"steer": true}});
        }
        let n = i.next;
        let words: String = blocks.as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
        let pictures = blocks.as_array().into_iter().flatten().filter(|b| b["type"] == "image").count();
        let session = i.session.clone();
        self.keep(&mut i, &json!({"sessionId": session, "update": {
            "sessionUpdate": "user_message_chunk", "messageId": format!("hub-{key}"), "content": {"type": "text", "text": words},
            "_meta": {"vouy": {"key": key, "steering": steer.then_some(true), "pictures": pictures}},
        }}));
        i.prompts.insert(n);
        i.failed = false;
        if !steer {
            i.began = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
            i.doing = None;
        }
        let mine = matches!(by, WsIdentity::GateKey(_));
        i.by = by;
        if i.title.is_none() {
            i.title = words.lines().next().map(|l| l.chars().take(60).collect());
        }
        let answer = json!({"steer": steer});
        i.keys.push_back((key.to_string(), answer.clone()));
        if i.keys.len() > KEYS {
            i.keys.pop_front();
        }
        if !steer {
            self.say(json!({"run": self.id, "turn": "start"}));
        }
        self.row(&i);
        drop(i);
        let (run, held, said, key) = (self.clone(), self.gate.clone().try_lock_owned().ok(), words, key.to_string());
        let (cwd, began) = { let i = lock(&self.inner); (i.cwd.clone(), i.began) };
        tokio::spawn(async move {
            let turn = match held { Some(g) => g, None => run.gate.clone().lock_owned().await };
            if let (Some(server), Some(blocks)) = (run.server.upgrade(), params["prompt"].as_array_mut()) {
                crate::phone::commands::expand(&server, blocks, mine).await;
            }
            if let Some(server) = run.server.upgrade().filter(|_| !steer)
                && let Some(note) = crate::phone::mark_begin(&server, &session, &cwd, &said).await
                && let Some(blocks) = params["prompt"].as_array_mut()
            {
                blocks.insert(0, json!({"type": "text", "text": note}));
            }
            let rx = run.engine.ask("session/prompt", params);
            drop(turn);
            let got = match rx { Ok(rx) => rx.await.unwrap_or_else(|_| Err("The engine stopped.".into())), Err(e) => Err(e) };
            let got = match (got, run.server.upgrade()) {
                (Ok(v), Some(s)) => crate::phone::sessions::why_failed(s, session.clone(), began, v).await,
                (got, _) => got,
            };
            if got.as_ref().is_ok_and(|v| v["_meta"]["vouy"]["steering"] == "dropped") {
                run.say(json!({"run": run.id, "dropped": key}));
            }
            run.turn_over(n, got);
        });
        Ok(answer)
    }

    fn turn_over(&self, n: u64, got: Result<Value, String>) {
        let mut i = lock(&self.inner);
        if !i.prompts.remove(&n) || i.over {
            return;
        }
        if !i.prompts.is_empty() {
            if let Err(e) = got {
                self.say(json!({"run": self.id, "error": e}));
            }
            return;
        }
        for name in std::mem::take(&mut i.asks).into_keys() {
            self.say(json!({"run": self.id, "ask": name, "open": false}));
        }
        i.failed = got.is_err();
        i.doing = None;
        i.quiet_since = Instant::now();
        self.mark_end(&i);
        crate::phone::sessions::ended(&self.owner, &i.session, &i.cwd, i.title.as_deref(), &got);
        self.say(match got {
            Ok(v) => json!({"run": self.id, "turn": "end", "stopReason": v["stopReason"]}),
            Err(e) => json!({"run": self.id, "turn": "end", "error": e}),
        });
        self.row(&i);
    }

    fn mark_end(&self, i: &Inner) {
        let (Some(server), held) = (self.server.upgrade(), self.gate.clone().try_lock_owned().ok()) else { return };
        let (gate, session) = (self.gate.clone(), i.session.clone());
        tokio::spawn(async move {
            let _turn = match held { Some(g) => g, None => gate.lock_owned().await };
            crate::phone::mark_end(server, session).await;
        });
    }

    fn answer(&self, ask: &str, option: &str, name: &str) -> Result<Value, String> {
        let mut i = lock(&self.inner);
        let Some(open) = i.asks.get(ask) else {
            let by = i.answered.iter().find(|(a, _)| a == ask).map(|(_, by)| by.clone());
            return Ok(json!({"gone": true, "by": by}));
        };
        let typed = option.starts_with("__text__:") && open.msg["toolCall"]["_meta"]["vouy"]["question"] == true;
        if !typed && !open.msg["options"].as_array().into_iter().flatten().any(|o| o["optionId"] == option) {
            return Err("That is not one of the choices.".into());
        }
        self.engine.write(json!({"jsonrpc": "2.0", "id": open.engine_id, "result": {"outcome": {"outcome": "selected", "optionId": option}}}).to_string())?;
        crate::phone::sessions::answered(&self.owner, &i.session, &i.cwd, i.title.as_deref(), &open.msg, option, name);
        i.asks.remove(ask);
        i.answered.push_back((ask.to_string(), name.to_string()));
        if i.answered.len() > 20 {
            i.answered.pop_front();
        }
        self.say(json!({"run": self.id, "ask": ask, "open": false, "by": name}));
        self.row(&i);
        Ok(json!({"gone": false}))
    }

    fn stop(&self) -> Result<Value, String> {
        crate::phone::tools::stop(&self.id);
        let mut i = lock(&self.inner);
        for (name, ask) in std::mem::take(&mut i.asks) {
            let _ = self.engine.write(json!({"jsonrpc": "2.0", "id": ask.engine_id, "result": {"outcome": {"outcome": "cancelled"}}}).to_string());
            self.say(json!({"run": self.id, "ask": name, "open": false}));
        }
        self.engine.write(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": i.session}}).to_string())?;
        self.row(&i);
        Ok(json!({}))
    }
}

struct Watch {
    run: Arc<Run>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut i = lock(&self.run.inner);
        i.watchers -= 1;
        i.quiet_since = Instant::now();
    }
}

struct Lister {
    engine: Arc<Engine>,
    used: Instant,
}

pub struct Hub {
    runs: Mutex<HashMap<String, Arc<Run>>>,
    opening: tokio::sync::Mutex<()>,
    lister: tokio::sync::Mutex<Option<Lister>>,
    news: broadcast::Sender<(String, Arc<str>)>,
    limit: usize,
}

impl Hub {
    pub fn new() -> Self {
        Self {
            runs: Mutex::default(),
            opening: tokio::sync::Mutex::new(()),
            lister: tokio::sync::Mutex::new(None),
            news: broadcast::channel(256).0,
            limit: env("VOUY_RUNS").and_then(|v| v.parse().ok()).filter(|n| *n > 0).unwrap_or(RUNS),
        }
    }

    pub fn tell(&self, who: &WsIdentity, news: Value) {
        let _ = self.news.send((owner(who), news.to_string().into()));
    }

    pub fn working_in(&self, cwd: &str, except: &str) -> bool {
        let here = std::path::Path::new(cwd);
        lock(&self.runs).values().any(|r| {
            let i = lock(&r.inner);
            let there = std::path::Path::new(&i.cwd);
            i.session != except && !i.prompts.is_empty() && (here.starts_with(there) || there.starts_with(here))
        })
    }

    pub fn held_by_other(&self, session: &str, who: &WsIdentity) -> bool {
        lock(&self.runs).values().any(|r| r.owner != owner(who) && lock(&r.inner).session == session)
    }

    pub fn blocks(&self, session: &str, who: &WsIdentity) -> Option<String> {
        if self.held_by_other(session, who) {
            return Some("Someone else is working on this task.".into());
        }
        let runs = lock(&self.runs);
        let run = runs.values().find(|r| lock(&r.inner).session == session)?;
        let cwd = lock(&run.inner).cwd.clone();
        drop(runs);
        self.working_in(&cwd, "").then(|| "A task is working in this folder. Try again when it finishes.".into())
    }

    pub fn news(&self) -> broadcast::Receiver<(String, Arc<str>)> {
        self.news.subscribe()
    }

    pub fn asking(&self, run: &str) -> Option<(bool, Value)> {
        let r = lock(&self.runs).get(run).cloned()?;
        let i = lock(&r.inner);
        let ask = i.asks.iter().next().map(|(n, a)| json!({"ask": n, "tool": a.msg["toolCall"], "options": a.msg["options"]}));
        Some((i.watchers > 0, ask.unwrap_or_default()))
    }

    pub fn peek(&self, who: &WsIdentity) -> Vec<(Value, Vec<(String, Value)>, Option<Value>, Option<u32>)> {
        lock(&self.runs).values().filter(|r| r.owner == owner(who)).map(|r| {
            let i = lock(&r.inner);
            let plan = i.log.iter().rev().find(|l| l.1.contains("\"sessionUpdate\":\"plan\"") || (l.1.contains("\"name\":\"update_plan\"") && l.1.contains("\"rawInput\""))).and_then(|l| serde_json::from_str(&l.1).ok());
            (i.row(&r.id), i.asks.iter().map(|(n, a)| (n.clone(), a.msg.clone())).collect(), plan, r.engine.pid)
        }).collect()
    }

    pub async fn call(&self, run: &str, who: &WsIdentity, method: &str, mut params: Value) -> Result<Value, String> {
        let r = self.get(run, &owner(who))?;
        params["sessionId"] = json!(lock(&r.inner).session);
        r.engine.call(method, params).await
    }

    fn get(&self, id: &str, owner: &str) -> Result<Arc<Run>, String> {
        lock(&self.runs).get(id).filter(|r| r.owner == owner).cloned().ok_or_else(|| "This task closed. Open it again.".into())
    }

    pub fn close(&self, who: &WsIdentity, session: &str) -> bool {
        let id = lock(&self.runs).values().find(|r| r.owner == owner(who) && lock(&r.inner).session == session).map(|r| r.id.clone());
        id.inspect(|id| self.drop_run(id)).is_some()
    }

    fn drop_run(&self, id: &str) {
        crate::phone::tools::stop(id);
        if let Some(run) = lock(&self.runs).remove(id) {
            run.engine.close();
        }
    }

    fn make_room(&self) -> Result<(), String> {
        let mut runs = lock(&self.runs);
        if runs.len() < self.limit {
            return Ok(());
        }
        let idle = runs.values()
            .filter_map(|r| {
                let i = lock(&r.inner);
                (i.prompts.is_empty() && i.watchers == 0).then(|| (i.quiet_since, r.id.clone()))
            })
            .min();
        let (_, id) = idle.ok_or("Too many tasks are open on this server. Wait for one to finish.")?;
        crate::phone::tools::stop(&id);
        if let Some(run) = runs.remove(&id) {
            run.engine.close();
        }
        Ok(())
    }

    async fn start(self: &Arc<Self>, server: &Arc<Server>, who: &WsIdentity, session: Option<&str>, cwd: &str) -> Result<Arc<Run>, String> {
        self.make_room()?;
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).map_err(|e| e.to_string())?;
        let id: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        let slot: Arc<std::sync::OnceLock<Weak<Run>>> = Arc::default();
        let (hub, name, early) = (Arc::downgrade(self), id.clone(), Arc::new(Mutex::new(Vec::new())));
        let (at, held) = (slot.clone(), early.clone());
        let engine = Engine::start(server, move |v, words| {
            let run = at.get().and_then(Weak::upgrade);
            match (v, run) {
                (Some(v), Some(run)) => run.heard(v),
                (Some(v), None) => lock(&held).push(v),
                (None, run) => {
                    if let Some(run) = run {
                        run.ended(words);
                    }
                    if let Some(hub) = hub.upgrade() {
                        hub.drop_run(&name);
                    }
                }
            }
        })?;
        let run = Arc::new(Run {
            id: id.clone(),
            owner: owner(who),
            engine,
            inner: Mutex::new(Inner {
                session: session.unwrap_or_default().into(),
                cwd: cwd.into(),
                title: None,
                log: VecDeque::new(),
                bytes: 0,
                next: 1,
                asks: HashMap::new(),
                prompts: HashSet::new(),
                failed: false,
                began: None,
                doing: None,
                options: json!([]),
                commands: json!([]),
                cursor: Value::Null,
                keys: VecDeque::new(),
                by: who.clone(),
                watchers: 0,
                quiet_since: Instant::now(),
                over: false,
                answered: VecDeque::new(),
            }),
            out: broadcast::channel(4096).0,
            news: self.news.clone(),
            server: Arc::downgrade(server),
            gate: Arc::default(),
        });
        let _ = slot.set(Arc::downgrade(&run));
        for v in std::mem::take(&mut *lock(&early)) {
            run.heard(v);
        }
        let opened = async {
            let told = crate::phone::remembered(server, who, cwd).await;
            run.engine.hello(&format!("{}{told}", crate::phone::hello(server, who)), crate::phone::tools::offered(server, who)).await?;
            match session {
                None => run.engine.call("session/new", json!({"cwd": cwd, "mcpServers": [], "_meta": {"vouy": {"profileMcpServers": true}}})).await,
                Some(s) => run.engine.call("session/load", json!({"sessionId": s, "cwd": cwd, "mcpServers": [], "_meta": {"vouy": {"profileMcpServers": true, "historyPages": true}}})).await,
            }
        }
        .await;
        let v = match opened {
            Ok(v) => v,
            Err(e) => {
                run.engine.close();
                return Err(e);
            }
        };
        {
            let mut i = lock(&run.inner);
            if let Some(s) = v["sessionId"].as_str() {
                i.session = s.into();
            }
            if v["configOptions"].is_array() {
                i.options = v["configOptions"].clone();
            }
            i.cursor = v["_meta"]["vouy"]["historyCursor"].clone();
            if i.session.is_empty() || i.over {
                return Err("The engine stopped.".into());
            }
            crate::phone::sessions::opened(&server.config.data, &i.session, &run.owner);
        }
        lock(&self.runs).insert(id, run.clone());
        Ok(run)
    }

    async fn open(self: &Arc<Self>, server: &Arc<Server>, who: &WsIdentity, session: &str, cwd: &str) -> Result<Arc<Run>, String> {
        let _one = self.opening.lock().await;
        if !crate::phone::sessions::may_open(&server.config.data, session, &owner(who)) {
            return Err("This task is not there anymore.".into());
        }
        let found = lock(&self.runs).values().find(|r| lock(&r.inner).session == session).cloned();
        if let Some(run) = found {
            if run.owner != owner(who) {
                return Err("Someone else is working on this task.".into());
            }
            let worn = {
                let i = lock(&run.inner);
                i.over || (i.prompts.is_empty() && i.watchers == 0 && i.log.front().is_some_and(|l| l.0 > 1))
            };
            if !worn {
                return Ok(run);
            }
            self.drop_run(&run.id);
        }
        if server.alone.lock().ok().is_some_and(|g| g.contains(session)) {
            return Err("Your server is still working on this task. Open it again in a moment.".into());
        }
        self.start(server, who, Some(session), cwd).await
    }

    async fn list(&self, server: &Server, who: &WsIdentity, cursor: Option<&str>) -> Result<Value, String> {
        let mut slot = self.lister.lock().await;
        if slot.as_ref().is_none_or(|l| lock(&l.engine.waiting).is_none()) {
            let engine = Arc::new(Engine::start(server, |_, _| {})?);
            engine.hello("", vec![]).await?;
            *slot = Some(Lister { engine, used: Instant::now() });
        }
        let lister = slot.as_mut().ok_or("no engine")?;
        lister.used = Instant::now();
        let mut params = json!({});
        if let Some(c) = cursor {
            params["cursor"] = json!(c);
        }
        let got = lister.engine.call("session/list", params).await?;
        drop(slot);
        let mut live: HashMap<String, Value> = HashMap::new();
        for run in lock(&self.runs).values().filter(|r| r.owner == owner(who)) {
            let i = lock(&run.inner);
            live.insert(i.session.clone(), i.row(&run.id));
        }
        let mut rows: Vec<Value> = Vec::new();
        for s in got["sessions"].as_array().into_iter().flatten() {
            let id = text(s, "sessionId");
            let mut row = live.remove(&id).unwrap_or_else(|| json!({"session": id, "cwd": s["cwd"], "state": "idle"}));
            if !row["title"].is_string() {
                row["title"] = s["title"].clone();
            }
            row["updated"] = s["updatedAt"].clone();
            rows.push(row);
        }
        if cursor.is_none() {
            rows.splice(0..0, live.into_values().filter(|r| r["title"].is_string()));
        }
        crate::phone::sessions::dress(server, &owner(who), &mut rows);
        Ok(json!({"sessions": rows, "next": got["nextCursor"]}))
    }

    async fn rename_saved(&self, server: &Arc<Server>, who: &WsIdentity, ask: &Value) -> Result<Value, String> {
        let (session, title) = (text(ask, "session"), text(ask, "title").trim().to_string());
        if title.is_empty() || title.contains(['\n', '\r']) {
            return Err("Give the task a name on one line.".into());
        }
        if title.chars().count() > 200 {
            return Err("Keep the name under 200 letters.".into());
        }
        let _one = self.opening.lock().await;
        if !crate::phone::sessions::may_open(&server.config.data, &session, &owner(who)) {
            return Err("This task is not there anymore.".into());
        }
        let found = lock(&self.runs).values().find(|r| lock(&r.inner).session == session).cloned();
        if let Some(r) = found {
            if r.owner != owner(who) {
                return Err("Someone else is working on this task.".into());
            }
            r.engine.call("_vouy/session/rename", json!({"sessionId": session, "title": title})).await?;
            let mut i = lock(&r.inner);
            i.title = Some(title);
            r.row(&i);
            return Ok(json!({}));
        }
        if server.alone.lock().ok().is_some_and(|g| g.contains(&session)) {
            return Err("Your server is still working on this task. Try again in a moment.".into());
        }
        let cwd = crate::phone::sessions::cwd_of(server, &session).ok_or("This task is not there anymore.")?;
        let engine = Engine::start(server, |_, _| {})?;
        let done = async {
            engine.hello("", vec![]).await?;
            engine.call("session/load", json!({"sessionId": session, "cwd": cwd, "mcpServers": []})).await?;
            engine.call("_vouy/session/rename", json!({"sessionId": session, "title": title})).await
        }
        .await;
        engine.close();
        done?;
        for r in crate::phone::sessions::rows(server, &owner(who), &[session], &[]) {
            self.tell(who, json!({"list": r}));
        }
        Ok(json!({}))
    }

    pub(crate) async fn job(self: &Arc<Self>, server: &Arc<Server>, who: &WsIdentity, cwd: &str, model: &str, title: &str, text: &str) -> Result<(String, String, Value, broadcast::Receiver<Arc<str>>), String> {
        let run = self.start(server, who, None, cwd).await?;
        let (session, options) = { let i = lock(&run.inner); (i.session.clone(), i.options.clone()) };
        if let Some(c) = options.as_array().into_iter().flatten().find(|c| c["category"] == "model").filter(|_| !model.is_empty()) {
            let _ = run.engine.call("session/set_config_option", json!({"sessionId": session, "configId": c["id"], "value": model})).await;
        }
        let _ = run.engine.call("_vouy/session/rename", json!({"sessionId": session, "title": title})).await;
        lock(&run.inner).title = Some(title.into());
        let rx = run.out.subscribe();
        run.prompt("", &json!([{"type": "text", "text": text}]), who.clone())?;
        Ok((run.id.clone(), session, options, rx))
    }

    pub(crate) fn decide(&self, run: &str, who: &WsIdentity, ask: &str, option: &str) -> Result<Value, String> {
        self.get(run, &owner(who))?.answer(ask, option, "Vouy")
    }

    pub(crate) fn halt(&self, run: &str, who: &WsIdentity) -> Result<Value, String> {
        self.get(run, &owner(who))?.stop()
    }

    pub(crate) fn tell_owner(&self, owner: &str, news: Value) {
        let _ = self.news.send((owner.to_string(), news.to_string().into()));
    }

    pub async fn sweep(self: Arc<Self>, server: Arc<Server>) {
        let mut tick = tokio::time::interval(SWEEP);
        crate::phone::background(&server);
        loop {
            tick.tick().await;
            let gone: Vec<String> = lock(&self.runs).values().filter(|r| {
                let i = lock(&r.inner);
                let quiet = i.watchers == 0 && i.quiet_since.elapsed() > if i.prompts.is_empty() { IDLE } else { ALONE };
                quiet || !allowed(&server, &i.by)
            }).map(|r| r.id.clone()).collect();
            for id in gone {
                self.drop_run(&id);
            }
            let mut slot = self.lister.lock().await;
            if slot.as_ref().is_some_and(|l| l.used.elapsed() > LISTER)
                && let Some(l) = slot.take()
            {
                l.engine.close();
            }
        }
    }
}

fn owner(who: &WsIdentity) -> String {
    match who {
        WsIdentity::GateKey(_) => String::new(),
        WsIdentity::OrgUser(u) => u.id.clone(),
    }
}

fn allowed(server: &Server, who: &WsIdentity) -> bool {
    who.still_valid(server) && (matches!(who, WsIdentity::GateKey(_)) || server.org.snapshot().features.allow_mobile_app)
}

fn provider(server: &Server) -> Value {
    let envs = server.org.effective_provider_env();
    let has = |k: &str| envs.iter().any(|(n, v)| n == k && !v.is_empty()) || env(k).is_some();
    let named: Vec<&str> = [("ANTHROPIC_API_KEY", "Anthropic"), ("OPENAI_API_KEY", "OpenAI"), ("GEMINI_API_KEY", "Google"), ("OPENROUTER_API_KEY", "OpenRouter")]
        .into_iter().filter(|(k, _)| has(k)).map(|(_, n)| n).collect();
    if !named.is_empty() {
        return json!(named.join(", "));
    }
    let url = env("VOUY_PROVIDER_URL").unwrap_or_default();
    match url.split("://").nth(1).and_then(|r| r.split(['/', ':', '?']).next()).filter(|h| !h.is_empty()) {
        Some("localhost" | "127.0.0.1") => json!("local"),
        Some(host) => json!(host.rsplit('@').next()),
        None => Value::Null,
    }
}

fn server_name(server: &Server) -> String {
    env("VOUY_NAME")
        .or_else(|| server.config.host.clone())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()))
        .unwrap_or_else(|| "Vouy server".into())
}

struct Phone {
    server: Arc<Server>,
    hub: Arc<Hub>,
    who: WsIdentity,
    name: String,
    out: mpsc::Sender<Message>,
    fast: mpsc::UnboundedSender<Message>,
    watching: Mutex<HashMap<String, AbortHandle>>,
    slots: Arc<tokio::sync::Semaphore>,
    doing: Mutex<tokio::task::JoinSet<()>>,
}

const AT_ONCE: usize = 24;

static SLOTS: std::sync::LazyLock<Mutex<HashMap<String, Weak<tokio::sync::Semaphore>>>> = std::sync::LazyLock::new(Mutex::default);

fn slots_for(who: &WsIdentity) -> Arc<tokio::sync::Semaphore> {
    let key = match who {
        WsIdentity::GateKey(k) => format!("k:{}", crate::gate::hash(k.as_bytes())),
        WsIdentity::OrgUser(u) => format!("o:{}", u.id),
    };
    let mut all = lock(&SLOTS);
    if let Some(s) = all.get(&key).and_then(Weak::upgrade) {
        return s;
    }
    all.retain(|_, w| w.strong_count() > 0);
    let s = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    all.insert(key, Arc::downgrade(&s));
    s
}

impl Phone {
    fn say(&self, id: &Value, answer: Result<Value, String>) {
        let v = match answer {
            Ok(v) => json!({"id": id, "ok": v}),
            Err(e) => json!({"id": id, "error": e}),
        };
        let _ = self.fast.send(Message::text(v.to_string()));
    }

    fn watch(self: &Arc<Self>, id: &Value, run: Arc<Run>, had: (&str, u64)) {
        let (rx, first, missed, asks, guard) = {
            let mut i = lock(&run.inner);
            i.watchers += 1;
            let guard = Watch { run: run.clone() };
            let oldest = i.log.front().map_or(i.next, |l| l.0);
            let fits = had.0 == run.id && had.1 < i.next && had.1 + 1 >= oldest;
            let missed: Vec<Arc<str>> = i.log.iter().filter(|l| !fits || l.0 > had.1).map(|l| l.1.clone()).collect();
            let asks: Vec<String> = i.asks.iter().map(|(n, a)| json!({"run": run.id, "ask": n, "open": true, "msg": a.msg}).to_string()).collect();
            let first = json!({"id": id, "ok": {
                "run": run.id, "session": i.session, "cwd": i.cwd, "title": i.title, "reset": !fits, "state": i.state(),
                "options": i.options, "commands": i.commands, "cursor": i.cursor, "upto": i.next - 1,
            }});
            (run.out.subscribe(), first, missed, asks, guard)
        };
        let phone = self.clone();
        let task = tokio::spawn(async move {
            let _guard = guard;
            let mut rx = rx;
            let mut lines: Vec<Arc<str>> = vec![first.to_string().into()];
            lines.extend(missed);
            lines.extend(asks.into_iter().map(Into::into));
            for line in lines {
                if phone.out.send(Message::text(&*line)).await.is_err() {
                    return;
                }
            }
            loop {
                match rx.recv().await {
                    Ok(line) => if phone.out.send(Message::text(&*line)).await.is_err() { return },
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let _ = phone.out.send(Message::Close(None)).await;
                        return;
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                }
            }
        });
        if let Some(old) = lock(&self.watching).insert(run.id.clone(), task.abort_handle()) {
            old.abort();
        }
    }

    fn heard(self: &Arc<Self>, ask: Value) {
        let id = ask["id"].clone();
        let run = || self.hub.get(ask["run"].as_str().unwrap_or_default(), &owner(&self.who));
        let quick = match ask["op"].as_str().unwrap_or_default() {
            "prompt" => run().and_then(|r| r.prompt(ask["key"].as_str().unwrap_or_default(), &ask["prompt"], self.who.clone())),
            "stop" => run().and_then(|r| r.stop()),
            "answer" => run().and_then(|r| r.answer(ask["ask"].as_str().unwrap_or_default(), ask["option"].as_str().unwrap_or_default(), &self.name)),
            "leave" => {
                if let Some(t) = lock(&self.watching).remove(ask["run"].as_str().unwrap_or_default()) {
                    t.abort();
                }
                Ok(json!({}))
            }
            "folders" => Ok(folders(&self.server.config.work)),
            _ => {
                let Ok(slot) = self.slots.clone().try_acquire_owned() else {
                    return self.say(&id, Err("Too many requests at once. Wait a moment and try again.".into()));
                };
                let phone = self.clone();
                let mut doing = lock(&self.doing);
                while doing.try_join_next().is_some() {}
                doing.spawn(async move {
                    let _slot = slot;
                    phone.slow(id, ask).await;
                });
                return;
            }
        };
        self.say(&id, quick);
    }

    async fn slow(self: Arc<Self>, id: Value, ask: Value) {
        let (hub, server, who) = (&self.hub, &self.server, &self.who);
        let run = || hub.get(ask["run"].as_str().unwrap_or_default(), &owner(who));
        let cwd = text(&ask, "cwd");
        let answer = match ask["op"].as_str().unwrap_or_default() {
            "list" => hub.list(server, who, ask["cursor"].as_str()).await,
            "new" => match hub.start(server, who, None, &cwd).await {
                Ok(run) => return self.watch(&id, run, ("", 0)),
                Err(e) => Err(e),
            },
            "open" => match hub.open(server, who, ask["session"].as_str().unwrap_or_default(), &cwd).await {
                Ok(run) => return self.watch(&id, run, (ask["run"].as_str().unwrap_or_default(), ask["after"].as_u64().unwrap_or(0))),
                Err(e) => Err(e),
            },
            "option" => match run() {
                Ok(r) => {
                    let session = lock(&r.inner).session.clone();
                    let got = r.engine.call("session/set_config_option", json!({"sessionId": session, "configId": ask["config"], "value": ask["value"]})).await;
                    got.map(|v| {
                        if v["configOptions"].is_array() {
                            lock(&r.inner).options = v["configOptions"].clone();
                            r.say(json!({"run": r.id, "options": v["configOptions"]}));
                        }
                        json!({})
                    })
                }
                Err(e) => Err(e),
            },
            "history" => match run() {
                Ok(r) => {
                    let session = lock(&r.inner).session.clone();
                    r.engine.call("_vouy/session/history", json!({"sessionId": session, "cursor": ask["cursor"]})).await
                }
                Err(e) => Err(e),
            },
            "rename" if ask["run"].is_null() => hub.rename_saved(server, who, &ask).await,
            "rename" => match run() {
                Ok(r) => {
                    let session = lock(&r.inner).session.clone();
                    let title = text(&ask, "title");
                    r.engine.call("_vouy/session/rename", json!({"sessionId": session, "title": title})).await.map(|_| {
                        let mut i = lock(&r.inner);
                        i.title = Some(title);
                        r.row(&i);
                        json!({})
                    })
                }
                Err(e) => Err(e),
            },
            "new_folder" => new_folder(&server.config, ask["name"].as_str().unwrap_or_default()).await,
            op => {
                let live = crate::phone::Live { server: server.clone(), hub: hub.clone(), who: who.clone() };
                crate::phone::live(&live, op, &ask).await
            }
        };
        self.say(&id, answer);
    }
}

pub async fn serve_phone<S: AsyncRead + AsyncWrite + Unpin>(server: Arc<Server>, ws: &mut WebSocketStream<S>, who: WsIdentity) {
    if !allowed(&server, &who) {
        let _ = ws.send(said(Err("The mobile app is turned off by your organization admin.".into()))).await;
        let _ = ws.close(None).await;
        return;
    }
    let hello = json!({"v": VERSION, "server": env!("CARGO_PKG_VERSION"), "name": server_name(&server), "provider": provider(&server), "work": server.config.work});
    if ws.send(said(Ok(hello))).await.is_err() {
        return;
    }
    let (out, mut from) = mpsc::channel::<Message>(256);
    let (fast, mut answers) = mpsc::unbounded_channel::<Message>();
    let name = match &who {
        WsIdentity::GateKey(k) => server.gate.device_name(k).unwrap_or_default(),
        WsIdentity::OrgUser(u) => u.email.clone(),
    };
    let slots = slots_for(&who);
    let phone = Arc::new(Phone { hub: server.hub.clone(), server: server.clone(), who, name, out, fast, watching: Mutex::default(), slots, doing: Mutex::default() });
    let mine = owner(&phone.who);
    let mut news = server.hub.news.subscribe();
    let mut org_rx = server.org_tx.subscribe();
    let mut heard = Instant::now();
    let mut ping = tokio::time::interval_at(Instant::now() + PING, PING);
    let mut cut = false;
    loop {
        tokio::select! {
            got = ws.next() => match got {
                Some(Ok(Message::Text(line))) => {
                    heard = Instant::now();
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        phone.heard(v);
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => heard = Instant::now(),
            },
            Some(m) = answers.recv() => if !matches!(timeout(SILENT, ws.send(m)).await, Ok(Ok(()))) { break },
            Some(m) = from.recv() => {
                let last = matches!(m, Message::Close(_));
                if !matches!(timeout(SILENT, ws.send(m)).await, Ok(Ok(()))) || last {
                    break;
                }
            },
            row = news.recv() => match row {
                Ok((of, row)) if of == mine => if !matches!(timeout(SILENT, ws.send(Message::text(&*row))).await, Ok(Ok(()))) { break },
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            },
            ev = org_rx.recv() => if let Ok(b) = ev
                && (phone.who.is_revoked_by(&server, &b) || !allowed(&server, &phone.who))
            {
                cut = true;
                break;
            },
            _ = ping.tick() => {
                if !allowed(&server, &phone.who) {
                    cut = true;
                    break;
                }
                if heard.elapsed() >= SILENT || !matches!(timeout(SILENT, ws.send(Message::Ping(Bytes::new()))).await, Ok(Ok(()))) {
                    break;
                }
            }
        }
    }
    for (_, task) in lock(&phone.watching).drain() {
        task.abort();
    }
    if cut {
        lock(&phone.doing).abort_all();
    } else {
        lock(&phone.doing).detach_all();
    }
    let _ = timeout(Duration::from_secs(2), async {
        if cut {
            let _ = ws.send(Message::text(json!({"cut": "This app was removed from the server."}).to_string())).await;
            let _ = ws.close(Some(CloseFrame { code: CloseCode::Policy, reason: "Removed".into() })).await;
        } else {
            let _ = ws.close(None).await;
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_share_a_server_and_members_do_not() {
        assert_eq!(owner(&WsIdentity::GateKey("a".into())), owner(&WsIdentity::GateKey("b".into())));
    }

    #[test]
    fn every_link_of_one_phone_shares_its_slots() {
        let first = slots_for(&WsIdentity::GateKey("slots-a".into()));
        let held = first.clone().try_acquire_many_owned(AT_ONCE as u32).unwrap();
        assert!(slots_for(&WsIdentity::GateKey("slots-a".into())).try_acquire_owned().is_err());
        assert!(slots_for(&WsIdentity::GateKey("slots-b".into())).try_acquire_owned().is_ok());
        drop(held);
        assert!(slots_for(&WsIdentity::GateKey("slots-a".into())).try_acquire_owned().is_ok());
    }
}
