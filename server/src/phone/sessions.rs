use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};

use super::sites::procs;
use super::{Answer, Live, Place, unknown};
use crate::{Server, WsIdentity};

mod ideas;
mod inbox;
pub mod now;
mod side;
mod store;
mod tasks;

pub use inbox::is_question;

const FAILED_FOR: u64 = 2 * 24 * 60 * 60;
const SHELLS: [&str; 6] = ["sh", "bash", "zsh", "dash", "fish", "env"];

static DATA: OnceLock<PathBuf> = OnceLock::new();
static SIDES: OnceLock<side::Sides> = OnceLock::new();
static TURNS: OnceLock<Mutex<HashMap<String, (u64, u64, store::Turn)>>> = OnceLock::new();

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    tasks::answer(at, verb, ask)
}

fn me(who: &WsIdentity) -> String {
    match who {
        WsIdentity::GateKey(_) => String::new(),
        WsIdentity::OrgUser(u) => u.id.clone(),
    }
}

fn sides() -> &'static side::Sides {
    SIDES.get_or_init(|| side::Sides { all: Mutex::default() })
}

fn home(server: &Server) -> PathBuf {
    server.config.home()
}

pub fn opened(data: &Path, session: &str, owner: &str) {
    let _ = DATA.set(data.to_path_buf());
    if inbox::state(data, "owners.json")[session].is_string() {
        return;
    }
    inbox::change(data, "owners.json", |v| v[session] = json!(owner));
}

pub fn may_open(data: &Path, session: &str, owner: &str) -> bool {
    inbox::owner_of(&inbox::state(data, "owners.json"), session) == owner
}

pub fn answered(owner: &str, session: &str, cwd: &str, title: Option<&str>, msg: &Value, option: &str, by: &str) {
    if let Some(data) = DATA.get() {
        inbox::record(data, inbox::answered_line(owner, session, cwd, title, msg, option, by));
    }
}

pub fn ended(owner: &str, session: &str, cwd: &str, title: Option<&str>, got: &Result<Value, String>) {
    let Some(data) = DATA.get().cloned() else { return };
    let (owner, session, cwd, title, got) = (owner.to_string(), session.to_string(), cwd.to_string(), title.map(str::to_string), got.clone());
    tokio::task::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let turn = store::turn_of(&data.join("home"), &session);
        inbox::record(&data, inbox::ended_line(&owner, &session, &cwd, title.as_deref(), &got, &turn));
    });
}

pub fn placeholder(title: &str) -> bool {
    let t = title.trim();
    t.is_empty() || ["untitled", "untitled session", "untitled task", "new task", "new chat"].iter().any(|p| t.eq_ignore_ascii_case(p))
}

pub fn why_of(turn: &store::Turn, began: Option<u64>) -> Option<Option<String>> {
    turn.started.filter(|s| began.is_none_or(|b| *s >= b)).map(|_| turn.why.clone())
}

pub async fn why_failed(server: Arc<Server>, session: String, began: Option<u64>, got: Value) -> Result<Value, String> {
    if got["stopReason"] == "cancelled" {
        return Ok(got);
    }
    let why = tokio::task::spawn_blocking(move || {
        let home = home(&server);
        why_of(&store::turn_of(&home, &session), began).unwrap_or_else(|| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            why_of(&store::turn_of(&home, &session), began).flatten()
        })
    })
    .await
    .ok()
    .flatten();
    why.map_or(Ok(got), Err)
}

pub fn cwd_of(server: &Server, session: &str) -> Option<String> {
    store::tasks(&home(server)).into_iter().find(|t| t.id == session).map(|t| t.cwd)
}

pub fn rows(server: &Server, owner: &str, ids: &[String], live: &[Value]) -> Vec<Value> {
    let tasks = store::tasks(&home(server));
    let mut rows: Vec<Value> = ids
        .iter()
        .filter_map(|id| {
            live.iter().find(|r| r["session"] == id.as_str()).cloned().or_else(|| {
                tasks.iter().find(|t| &t.id == id).map(|t| json!({"session": t.id, "cwd": t.cwd, "title": t.title, "state": "idle", "epoch": t.updated}))
            })
        })
        .collect();
    dress(server, owner, &mut rows);
    rows
}

static FIRST: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn first_cached(home: &Path, id: &str) -> Option<String> {
    let cache = FIRST.get_or_init(Mutex::default);
    if let Some(t) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
        return Some(t.clone());
    }
    let t = store::first_prompt(home, id)?;
    let mut all = cache.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 4_000 {
        all.clear();
    }
    all.insert(id.to_string(), t.clone());
    Some(t)
}

fn turn_cached(home: &Path, id: &str) -> store::Turn {
    let Some(path) = store::log_path(home, id) else { return store::Turn::default() };
    let Ok(meta) = std::fs::metadata(&path) else { return store::Turn::default() };
    let key = (meta.len(), super::studio::unix(meta.modified()));
    let cache = TURNS.get_or_init(Mutex::default);
    if let Some((len, at, t)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(id)
        && (*len, *at) == key
    {
        return t.clone();
    }
    let t = store::turn_of(home, id);
    let mut all = cache.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 4_000 {
        all.clear();
    }
    all.insert(id.to_string(), (key.0, key.1, t.clone()));
    t
}

pub fn dress(server: &Server, owner: &str, rows: &mut Vec<Value>) {
    let data = &server.config.data;
    let owners = inbox::state(data, "owners.json");
    let hidden = inbox::state(data, "side.json");
    let from = inbox::state(data, "from.json");
    now::put(owner, rows);
    let home = home(server);
    let marks = store::marks(&home);
    let (pinned, archived) = (store::marked(&marks, "pinned_threads"), store::marked(&marks, "archived_threads"));
    rows.retain(|r| {
        let id = r["session"].as_str().unwrap_or_default();
        inbox::owner_of(&owners, id) == owner && !hidden[id].is_number() && sides().get(id, owner).is_none()
    });
    for r in rows.iter_mut() {
        let id = r["session"].as_str().unwrap_or_default().to_string();
        let t = turn_cached(&home, &id);
        if r["title"].as_str().is_none_or(placeholder) {
            r["title"] = first_cached(&home, &id).map_or(Value::Null, Value::String);
        }
        r["project"] = json!(store::project(r["cwd"].as_str().unwrap_or_default()));
        r["pinned"] = json!(pinned.contains(&id));
        r["archived"] = json!(archived.contains(&id));
        if r["started"].is_null() {
            r["started"] = json!(t.started);
        }
        r["from"] = from[&id].clone();
        r["files"] = json!(t.files);
        r["added"] = json!(t.added);
        r["removed"] = json!(t.removed);
        r["why"] = json!(t.why.filter(|_| r["state"] != "working"));
    }
}

pub fn owned(server: &Server, owner: &str) -> Vec<String> {
    let owners = inbox::state(&server.config.data, "owners.json");
    let mut ids: Vec<String> = store::tasks(&home(server)).into_iter().map(|t| t.id).filter(|id| inbox::owner_of(&owners, id) == owner).collect();
    ids.extend(owners.as_object().into_iter().flatten().filter(|(id, o)| o.as_str() == Some(owner) && !ids.contains(id)).map(|(id, _)| id.clone()).collect::<Vec<_>>());
    ids
}

pub fn let_go(server: &Server, owner: &str, ids: &[String]) {
    let data = &server.config.data;
    for name in ["owners.json", "from.json", "inbox.json"] {
        inbox::change(data, name, |v| {
            if let Some(o) = v.as_object_mut() {
                o.retain(|id, _| !ids.contains(id));
            }
        });
    }
    inbox::drop_owner(data, owner);
}

fn mine(server: &Server, owner: &str, id: &str) -> bool {
    inbox::owner_of(&inbox::state(&server.config.data, "owners.json"), id) == owner
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    let _ = DATA.set(at.server.config.data.clone());
    let owner = me(&at.who);
    match verb {
        "needs" => needs(at, &owner),
        "ideas" => ideas(at, &owner).await,
        "dismiss" => {
            let id = ask["session"].as_str().filter(|s| store::safe_id(s) && mine(&at.server, &owner, s)).ok_or("That task is not there anymore.")?;
            inbox::change(&at.server.config.data, "inbox.json", |v| v[id] = json!(store::now()));
            Ok(json!({}))
        }
        "history" => {
            let all = inbox::lines(&at.server.config.data);
            Ok(inbox::page(&all, &owner, ask["what"].as_str(), ask["before"].as_u64()))
        }
        "side" => side_chat(at, &owner, ask).await,
        "side_close" => {
            let id = ask["side"].as_str().unwrap_or_default();
            if let Some(s) = sides().get(id, &owner).and_then(|s| sides().take(&s.session)) {
                forget(at.server.clone(), s);
            }
            Ok(json!({}))
        }
        "plan" => plan(at, ask).await,
        "helper_stop" => {
            let helper = ask["helper"].as_str().filter(|h| !h.is_empty()).ok_or("Say which helper.")?;
            let got = at.hub.call(ask["run"].as_str().unwrap_or_default(), &at.who, "_vouy/subagent", json!({"action": "stop", "childId": helper})).await?;
            Ok(json!({"stopped": got["taken"].as_bool().unwrap_or(false)}))
        }
        "program_stop" => {
            let pid = ask["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).ok_or("Say which program.")?;
            let (cwd, engine) = run_of(at, ask)?;
            let stopped = tokio::task::spawn_blocking(move || {
                let all = procs::all();
                programs(&all, engine, &cwd).iter().any(|p| p.pid == pid) && procs::stop(&all, pid)
            })
            .await
            .unwrap_or(false);
            if stopped { Ok(json!({"stopped": true})) } else { Err("That program is not running for this task.".into()) }
        }
        "delete" | "archive" | "pin" | "fork" | "share" | "archived" | "search" | "today" | "pages" => {
            let mut ask = ask.clone();
            let peek = at.hub.peek(&at.who);
            if verb == "delete" {
                let gone: Vec<&str> = ask["sessions"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                if peek.iter().any(|(row, _, _, _)| gone.contains(&row["session"].as_str().unwrap_or_default()) && matches!(row["state"].as_str(), Some("working" | "waiting"))) {
                    return Err("Stop this task before you delete it.".into());
                }
                let closed = gone.iter().filter(|s| at.hub.close(&at.who, s)).count();
                if closed > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
            }
            let states: serde_json::Map<String, Value> = peek.iter().map(|(row, _, _, _)| (row["session"].as_str().unwrap_or_default().to_string(), row["state"].clone())).collect();
            ask["_me"] = json!(owner);
            ask["_owners"] = inbox::state(&at.server.config.data, "owners.json");
            ask["_engine"] = json!(at.server.config.engine);
            ask["_states"] = Value::Object(states);
            let got = super::helper(at, &format!("sessions.{verb}"), &ask).await?;
            if verb == "fork"
                && let Some(id) = got["session"].as_str()
            {
                inbox::change(&at.server.config.data, "owners.json", |v| v[id] = json!(owner));
            }
            if verb == "delete" {
                let gone: Vec<&str> = ask["sessions"].as_array().into_iter().flatten().filter_map(Value::as_str).chain(ask["session"].as_str()).collect();
                for name in ["owners.json", "from.json", "inbox.json"] {
                    inbox::change(&at.server.config.data, name, |v| {
                        if let Some(o) = v.as_object_mut() {
                            o.retain(|id, _| !gone.contains(&id.as_str()));
                        }
                    });
                }
            }
            if matches!(verb, "delete" | "fork") {
                at.tell("sessions");
            }
            if matches!(verb, "archive" | "pin") {
                let owners = &ask["_owners"];
                let ids: Vec<String> = ask["sessions"].as_array().into_iter().flatten().filter_map(Value::as_str).chain(ask["session"].as_str()).filter(|id| inbox::owner_of(owners, id) == owner).map(str::to_string).collect();
                let live: Vec<Value> = peek.into_iter().map(|p| p.0).collect();
                for r in rows(&at.server, &owner, &ids, &live) {
                    at.hub.tell(&at.who, json!({"list": r}));
                }
            }
            Ok(got)
        }
        _ => Err(unknown()),
    }
}

fn needs(at: &Live, owner: &str) -> Answer {
    let mut items = vec![];
    for (row, asks, _, _) in at.hub.peek(&at.who) {
        for (name, msg) in asks {
            let question = inbox::is_question(&msg);
            let tool = &msg["toolCall"];
            let choices: Vec<Value> = msg["options"].as_array().into_iter().flatten().map(|o| json!({"id": o["optionId"], "label": o["name"], "kind": o["kind"]})).collect();
            let what = if question {
                tool["title"].as_str().unwrap_or("A question for you").to_string()
            } else {
                match tool["kind"].as_str() {
                    Some("execute") => "Wants to run".into(),
                    Some("edit") => "Wants to change a file".into(),
                    Some("delete") => "Wants to delete a file".into(),
                    Some("fetch") => "Wants to open a web page".into(),
                    _ => tool["title"].as_str().unwrap_or("Wants to go on").to_string(),
                }
            };
            items.push(json!({
                "kind": if question { "question" } else { "ask" }, "run": row["run"], "session": row["session"], "title": row["title"],
                "project": store::project(row["cwd"].as_str().unwrap_or_default()), "ask": name, "what": what,
                "code": if question { None } else { inbox::code_of(&msg) }, "choices": choices, "reply": question, "at": store::now(),
            }));
        }
    }
    let data = &at.server.config.data;
    let all = inbox::lines(data);
    let since = store::now().saturating_sub(FAILED_FOR);
    items.extend(inbox::failures(&all, owner, &inbox::state(data, "inbox.json"), since).into_iter().take(super::studio::MOST_ROWS));
    Ok(json!({"items": items}))
}

async fn ideas(at: &Live, owner: &str) -> Answer {
    let data = at.server.config.data.clone();
    let since = store::now().saturating_sub(FAILED_FOR);
    let all = inbox::lines(&data);
    let owners = inbox::state(&data, "owners.json");
    let seen = ideas::Seen {
        owner: owner.to_string(),
        home: home(&at.server),
        root: super::crew::kit::root(&home(&at.server), owner),
        work: at.server.config.work.clone(),
        failed: inbox::failures(&all, owner, &inbox::state(&data, "inbox.json"), since),
        mine: owners.as_object().into_iter().flatten().filter(|(_, o)| o.as_str() == Some(owner)).map(|(id, _)| id.clone()).collect(),
    };
    let owner = owner.to_string();
    Ok(tokio::task::spawn_blocking(move || ideas::cached(&owner, || ideas::make(&seen))).await.unwrap_or_else(|_| json!({"ideas": []})))
}

fn forget(server: Arc<Server>, s: Arc<side::Side>) {
    s.close();
    let id = s.session.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let live = Live { server: server.clone(), hub: Arc::new(crate::hub::Hub::new()), who: WsIdentity::GateKey(String::new()) };
        if super::helper(&live, "sessions.forget", &json!({"sessions": [id]})).await.is_ok() {
            inbox::change(&server.config.data, "side.json", |v| {
                if let Some(o) = v.as_object_mut() {
                    o.remove(&id);
                }
            });
        }
    });
}

fn sweep(server: Arc<Server>) {
    static ON: OnceLock<()> = OnceLock::new();
    if ON.set(()).is_err() {
        return;
    }
    tokio::spawn(async move {
        let left: Vec<String> = inbox::state(&server.config.data, "side.json").as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        if !left.is_empty() {
            let live = Live { server: server.clone(), hub: Arc::new(crate::hub::Hub::new()), who: WsIdentity::GateKey(String::new()) };
            if super::helper(&live, "sessions.forget", &json!({"sessions": left})).await.is_ok() {
                inbox::change(&server.config.data, "side.json", |v| *v = json!({}));
            }
        }
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            tick.tick().await;
            for s in sides().quiet() {
                forget(server.clone(), s);
            }
        }
    });
}

async fn side_chat(at: &Live, owner: &str, ask: &Value) -> Answer {
    let text = ask["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or("Write a question first.")?;
    if text.len() > 32 << 10 {
        return Err("That question is too long.".into());
    }
    sweep(at.server.clone());
    if let Some(s) = ask["side"].as_str().and_then(|id| sides().get(id, owner)) {
        let reply = s.ask(text).await?;
        return Ok(json!({"side": s.session, "reply": reply}));
    }
    let task = ask["session"].as_str().filter(|s| store::safe_id(s)).ok_or("Say which task.")?;
    if !mine(&at.server, owner, task) {
        return Err("That task is not there anymore.".into());
    }
    let home = home(&at.server);
    let found = store::tasks(&home).into_iter().find(|t| t.id == task).ok_or("That task is not there anymore.")?;
    let cwd = super::studio::inside(&at.server.config.work, &found.cwd).map_err(|_| "This task's folder can't be opened.".to_string())?;
    if !sides().room() {
        return Err("Too many side chats are open. Close one first.".into());
    }
    let s = side::Side::start(&at.server, owner, &cwd.to_string_lossy()).await?;
    inbox::change(&at.server.config.data, "side.json", |v| v[&s.session] = json!(store::now()));
    sides().put(s.clone());
    let talk = store::conversation(&home, task);
    match s.ask(&side::opening(&talk, &found.title, text)).await {
        Ok(reply) => Ok(json!({"side": s.session, "reply": reply})),
        Err(e) => {
            if let Some(s) = sides().take(&s.session) {
                forget(at.server.clone(), s);
            }
            Err(e)
        }
    }
}

fn run_of(at: &Live, ask: &Value) -> Result<(PathBuf, Option<u32>), String> {
    let run = ask["run"].as_str().unwrap_or_default();
    let (row, _, _, pid) = at.hub.peek(&at.who).into_iter().find(|(row, _, _, _)| row["run"] == run).ok_or("This task closed. Open it again.")?;
    Ok((PathBuf::from(row["cwd"].as_str().unwrap_or_default()), pid))
}

fn bare(command: &str) -> String {
    let words: Vec<&str> = command.split_whitespace().collect();
    let first = words.first().map(|w| w.rsplit('/').next().unwrap_or(w)).unwrap_or_default();
    if SHELLS.contains(&first) && let Some(i) = words.iter().position(|w| w.starts_with('-') && w.contains('c')) {
        return procs::short(&words[i + 1..].join(" "));
    }
    procs::short(command)
}

fn wrapper(command: &str) -> bool {
    let first = command.split_whitespace().next().map(|w| w.rsplit('/').next().unwrap_or(w)).unwrap_or_default();
    SHELLS.contains(&first) || command.contains("__vouy_")
}

pub fn label(all: &[procs::Proc], top: &procs::Proc) -> String {
    let mut line = vec![top.clone()];
    line.extend(procs::below(all, top.pid));
    line.iter().find(|p| !wrapper(&p.command)).map_or_else(|| bare(&top.command), |p| procs::short(&p.command))
}

pub fn programs(all: &[procs::Proc], engine: Option<u32>, cwd: &Path) -> Vec<procs::Proc> {
    let Some(engine) = engine else { return vec![] };
    let Ok(root) = cwd.canonicalize() else { return vec![] };
    let tree = procs::below(all, engine);
    let inside = |p: &procs::Proc| procs::cwd(p.pid).and_then(|c| c.canonicalize().ok()).is_some_and(|c| c.starts_with(&root));
    let kept: Vec<&procs::Proc> = tree.iter().filter(|p| inside(p)).collect();
    kept.iter().filter(|p| !kept.iter().any(|q| q.pid == p.ppid)).map(|p| (*p).clone()).take(super::studio::MOST_ROWS).collect()
}

fn status(s: &str) -> &'static str {
    match s {
        "completed" => "done",
        "in_progress" => "doing",
        _ => "todo",
    }
}

pub fn steps_of(u: &Value) -> Vec<Value> {
    if let Some(entries) = u["entries"].as_array() {
        return entries.iter().map(|e| json!({"text": e["content"], "status": status(e["status"].as_str().unwrap_or_default())})).collect();
    }
    u["rawInput"]["plan"].as_array().into_iter().flatten().map(|e| json!({"text": e["step"].as_str().unwrap_or_default().trim(), "status": status(e["status"].as_str().unwrap_or_default())})).collect()
}

pub fn saved_steps(log: &str) -> Vec<Value> {
    log.lines()
        .rev()
        .filter(|l| l.contains("\"tool_name\":\"update_plan\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find_map(|v| v["data"]["arguments_json"].as_str().and_then(|a| serde_json::from_str::<Value>(a).ok()))
        .map(|args| steps_of(&json!({"rawInput": args})))
        .unwrap_or_default()
}

fn helper_state(a: &Value) -> &'static str {
    match a["state"].as_str().unwrap_or_default() {
        "awaiting_approval" | "awaiting_answer" => "waiting",
        "working" => "working",
        _ if a["lastOutcome"] == "failed" || a["state"] == "interrupted" => "failed",
        _ => "idle",
    }
}

async fn plan(at: &Live, ask: &Value) -> Answer {
    let run = ask["run"].as_str().unwrap_or_default().to_string();
    let (_, _, plan, _) = at.hub.peek(&at.who).into_iter().find(|(row, _, _, _)| row["run"] == run).ok_or("This task closed. Open it again.")?;
    let (cwd, engine) = run_of(at, ask)?;
    let session = at.hub.peek(&at.who).into_iter().find(|(row, _, _, _)| row["run"] == run).and_then(|(row, _, _, _)| row["session"].as_str().map(str::to_string)).unwrap_or_default();
    let steps = match plan.as_ref().map(|p| &p["msg"]["update"]) {
        Some(u) => steps_of(u),
        None => store::log_path(&home(&at.server), &session).and_then(|p| store::tail(&p, store::TAIL)).map(|t| saved_steps(&t)).unwrap_or_default(),
    };
    let agents = at.hub.call(&run, &at.who, "_vouy/subagent", json!({"action": "list"})).await.unwrap_or_default();
    let helpers: Vec<Value> = agents["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let name = a["name"].as_str().filter(|n| !n.is_empty()).or(a["purpose"].as_str()).unwrap_or("Helper");
            let doing = a["approval"].as_str().filter(|n| !n.is_empty()).map(|w| format!("Waits to {w}")).or_else(|| a["activity"].as_str().filter(|n| !n.is_empty()).map(str::to_string));
            json!({"id": a["id"], "name": name, "doing": doing, "state": helper_state(a)})
        })
        .collect();
    let programs = tokio::task::spawn_blocking(move || {
        let all = procs::all();
        let ports = procs::listening();
        programs(&all, engine, &cwd)
            .into_iter()
            .map(|p| {
                let mut tree: Vec<u32> = procs::below(&all, p.pid).iter().map(|k| k.pid).collect();
                tree.push(p.pid);
                let mut open: Vec<u16> = ports.iter().filter(|(_, pid)| tree.contains(pid)).map(|(port, _)| *port).collect();
                open.dedup();
                let url = open.first().map(|port| format!("localhost:{port}"));
                json!({"pid": p.pid, "command": label(&all, &p), "since": p.since, "ports": open, "url": url})
            })
            .collect::<Vec<Value>>()
    })
    .await
    .unwrap_or_default();
    Ok(json!({"steps": steps, "helpers": helpers, "programs": programs}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_turn_is_read_from_its_own_lines() {
        let failed = store::Turn { started: Some(100), why: Some("Invalid request".into()), ..Default::default() };
        assert_eq!(why_of(&failed, Some(100)), Some(Some("Invalid request".into())));
        assert_eq!(why_of(&failed, Some(101)), None);
        assert_eq!(why_of(&failed, None), Some(Some("Invalid request".into())));
        let fine = store::Turn { started: Some(200), ..Default::default() };
        assert_eq!(why_of(&fine, Some(150)), Some(None));
        assert_eq!(why_of(&store::Turn::default(), Some(150)), None);
    }

    #[test]
    fn programs_read_like_what_was_typed() {
        assert_eq!(bare("/bin/bash -c npm run dev"), "npm run dev");
        assert_eq!(bare("bash -lc cd web && vite"), "cd web && vite");
        assert_eq!(bare("/usr/bin/python3 -m http.server 8000"), "python3 -m http.server 8000");
        let ps = [procs::Proc { pid: 2, ppid: 1, since: 0, command: "exe __vouy_foreground_session__ none /bin/bash -c exec".into() }, procs::Proc { pid: 3, ppid: 2, since: 0, command: "/usr/bin/python3 -m http.server 8765".into() }];
        assert_eq!(label(&ps, &ps[0]), "python3 -m http.server 8765");
        assert_eq!(status("in_progress"), "doing");
        let saved = format!("{}\n", json!({"kind": "item", "type": "tool_call", "data": {"tool_name": "update_plan", "arguments_json": "{\"plan\":[{\"step\":\" Read \",\"status\":\"completed\"}]}"}}));
        assert_eq!(saved_steps(&saved), vec![json!({"text": "Read", "status": "done"})]);
        assert_eq!(steps_of(&json!({"entries": [{"content": "A", "status": "pending"}]})), vec![json!({"text": "A", "status": "todo"})]);
        assert_eq!(helper_state(&json!({"state": "awaiting_answer"})), "waiting");
        assert_eq!(helper_state(&json!({"state": "idle", "lastOutcome": "failed"})), "failed");
        assert_eq!(helper_state(&json!({"state": "finished"})), "idle");
    }

    #[test]
    fn members_open_only_their_own_tasks() {
        let data = std::env::temp_dir().join(format!("vouy-owners-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        opened(&data, "s1", "u1");
        opened(&data, "s1", "u2");
        assert!(may_open(&data, "s1", "u1"));
        assert!(!may_open(&data, "s1", "u2"));
        assert!(!may_open(&data, "desk", "u1"));
        assert!(may_open(&data, "desk", ""));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn programs_are_the_task_folders_children_of_the_engine() {
        let dir = std::env::temp_dir().join(format!("vouy-programs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = std::process::Command::new("sh").args(["-c", "sleep 30 & wait"]).current_dir(&dir).spawn().unwrap();
        let me = std::process::id();
        let mut found = vec![];
        for _ in 0..50 {
            found = programs(&procs::all(), Some(me), &dir);
            if found.iter().any(|p| p.pid == child.id()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(found.iter().map(|p| p.pid).collect::<Vec<_>>(), vec![child.id()]);
        assert!(procs::stop(&procs::all(), child.id()));
        let _ = child.wait();
        assert!(programs(&procs::all(), Some(me), &dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
