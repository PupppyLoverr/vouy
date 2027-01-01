use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::time::Instant;

use super::accounts::curl_json;
use super::accounts_store::{now, read_json, save_json};
use super::push_seal::{phone_key, seal};
use super::{Answer, Live, unknown};
use crate::Server;

const NO_RELAY: &str = "Notifications are off on this server. Its owner can set VOUY_PUSH_RELAY.";
const PER_RUN: Duration = Duration::from_secs(5);
const PER_MINUTE: usize = 60;
const DEVICES: usize = 200;
const SHORT: usize = 200;

static FILE: Mutex<()> = Mutex::new(());

fn relay() -> Option<String> {
    crate::env("VOUY_PUSH_RELAY").map(|r| r.trim_end_matches('/').to_string()).filter(|r| r.starts_with("https://") || r.starts_with("http://"))
}

fn path(server: &Server) -> PathBuf {
    server.config.data.join("phone").join("push.json")
}

fn load(server: &Server) -> Value {
    let v = read_json(&path(server));
    if v["devices"].is_object() { v } else { json!({"devices": {}}) }
}

fn store(server: &Server, v: &Value) -> Result<(), String> {
    let p = path(server);
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        let _ = std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    }
    save_json(&p, v, true)
}

fn change(server: &Server, f: impl FnOnce(&mut Value) -> Result<(), String>) -> Result<Value, String> {
    let _one = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load(server);
    f(&mut v)?;
    store(server, &v)?;
    Ok(v)
}

fn defaults() -> Value {
    json!({"ask": true, "done": true, "failed": true, "tides": "problems", "progress": true, "hide": false, "sound": "chime", "quiet": {"on": false, "from": 1320, "to": 420}})
}

fn merged(saved: &Value) -> Value {
    let mut a = defaults();
    for (k, v) in saved.as_object().into_iter().flatten() {
        if a.get(k).is_some() {
            a[k] = v.clone();
        }
    }
    a
}

fn clean_alerts(given: &Value, old: &Value) -> Result<Value, String> {
    let mut a = merged(old);
    for k in ["ask", "done", "failed", "progress", "hide"] {
        if let Some(b) = given[k].as_bool() {
            a[k] = json!(b);
        }
    }
    if let Some(t) = given["tides"].as_str() {
        if !matches!(t, "all" | "problems" | "off") {
            return Err("Pick everything, only problems or off.".into());
        }
        a["tides"] = json!(t);
    }
    if let Some(s) = given["sound"].as_str() {
        if !matches!(s, "chime" | "default" | "none") {
            return Err("That sound is not one of the choices.".into());
        }
        a["sound"] = json!(s);
    }
    if given["quiet"].is_object() {
        let q = &given["quiet"];
        let minute = |k: &str, old: &Value| q[k].as_u64().map_or(Ok(old[k].clone()), |m| if m < 1440 { Ok(json!(m)) } else { Err("Pick a time of day.".to_string()) });
        let old_q = a["quiet"].clone();
        a["quiet"] = json!({"on": q["on"].as_bool().unwrap_or(old_q["on"].as_bool().unwrap_or(false)), "from": minute("from", &old_q)?, "to": minute("to", &old_q)?});
    }
    Ok(a)
}

fn view(v: &Value, device: &str) -> Value {
    let d = &v["devices"][device];
    json!({
        "relay": relay().is_some(), "why": if relay().is_some() { Value::Null } else { json!(NO_RELAY) }, "registered": d["token"].is_string(),
        "alerts": merged(&d["alerts"]),
        "tides_labels": {"all": "Everything", "problems": "Only problems", "off": "Off"},
        "sounds": [{"id": "chime", "name": "Vouy chime"}, {"id": "default", "name": "Phone default"}, {"id": "none", "name": "None"}],
    })
}

fn device_id(ask: &Value) -> Result<String, String> {
    let d = ask["device"].as_str().unwrap_or_default();
    if d.is_empty() || d.len() > 100 || !d.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err("This phone has no id yet. Open the app again.".into());
    }
    Ok(d.to_string())
}

fn hex_token(t: &str) -> Result<String, String> {
    let t = t.trim().to_ascii_lowercase();
    if t.len() < 32 || t.len() > 400 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("The phone's push address is not valid.".into());
    }
    Ok(t)
}

pub fn phone_label(raw: &str) -> Value {
    let ok = !raw.is_empty() && raw.len() <= 64 && raw.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if ok { json!(raw) } else { Value::Null }
}

pub fn forget(server: &Server, device: &str, me: &str) -> Result<bool, String> {
    let mut gone = false;
    change(server, |v| {
        mine(v, device, me)?;
        if let Some(d) = v["devices"].as_object_mut() {
            gone = d.remove(device).is_some();
        }
        Ok(())
    })?;
    Ok(gone)
}

pub fn forget_owner(server: &Server, me: &str) -> Result<usize, String> {
    let mut gone = 0;
    change(server, |v| {
        if let Some(d) = v["devices"].as_object_mut() {
            let before = d.len();
            d.retain(|_, x| x["owner"].as_str().unwrap_or_default() != me);
            gone = before - d.len();
        }
        Ok(())
    })?;
    Ok(gone)
}

fn gate_of(who: &crate::WsIdentity) -> Value {
    match who {
        crate::WsIdentity::GateKey(k) => json!(crate::gate::hash(k.as_bytes())),
        crate::WsIdentity::OrgUser(u) => u.gate.as_ref().map_or(Value::Null, |k| json!(crate::gate::hash(k.as_bytes()))),
    }
}

fn still_let_in(d: &Value, key_known: impl Fn(&str) -> bool, member: impl Fn(&str) -> bool) -> bool {
    match (d["gate"].as_str(), d["owner"].as_str().unwrap_or_default()) {
        (Some(h), o) => key_known(h) && (o.is_empty() || member(o)),
        (None, "") => true,
        (None, o) => member(o),
    }
}

fn let_in(server: &Server, d: &Value) -> bool {
    let members = server.org.snapshot().members;
    still_let_in(d, |h| server.gate.knows_hash(h), |o| members.iter().any(|m| m.id == o && m.enabled))
}

fn mine(v: &Value, device: &str, me: &str) -> Result<(), String> {
    match v["devices"][device]["owner"].as_str() {
        Some(o) if o != me => Err("This phone belongs to someone else on this server.".into()),
        _ => Ok(()),
    }
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    let server = &at.server;
    let me = at.me();
    let device = device_id(ask)?;
    match verb {
        "get" => {
            let v = load(server);
            mine(&v, &device, &me)?;
            Ok(view(&v, &device))
        }
        "register" => {
            let token = hex_token(ask["token"].as_str().unwrap_or_default())?;
            let key = ask["key"].as_str().unwrap_or_default().to_string();
            phone_key(&key)?;
            let env = if ask["env"] == "sandbox" { "sandbox" } else { "production" };
            let topic = ask["topic"].as_str().filter(|t| !t.is_empty() && t.len() < 200 && t.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c))).unwrap_or("uy.vo.mobile").to_string();
            let tz = ask["tz"].as_i64().unwrap_or(0).clamp(-14 * 60, 14 * 60);
            let turns = clock_turns(&ask["turns"]);
            let name: String = ask["name"].as_str().unwrap_or("Phone").chars().filter(|c| !c.is_control()).take(60).collect();
            let here = phone_label(ask["server"].as_str().unwrap_or_default());
            let v = change(server, |v| {
                mine(v, &device, &me)?;
                let old = v["devices"][&device].clone();
                let devices = v["devices"].as_object_mut().ok_or("bad store")?;
                devices.retain(|id, d| id == &device || d["token"].as_str() != Some(token.as_str()));
                if devices.len() >= DEVICES && !devices.contains_key(&device) {
                    return Err("This server has too many phones for notifications.".into());
                }
                devices.insert(device.clone(), json!({
                    "owner": me, "gate": gate_of(&at.who), "token": token, "key": key, "env": env, "topic": topic, "tz": tz, "turns": turns, "name": name, "server": here,
                    "alerts": merged(&old["alerts"]), "activities": old["activities"].as_object().cloned().unwrap_or_default(), "at": now(),
                }));
                Ok(())
            })?;
            Ok(view(&v, &device))
        }
        "set" => {
            let v = change(server, |v| {
                mine(v, &device, &me)?;
                let old = v["devices"][&device]["alerts"].clone();
                let alerts = clean_alerts(&ask["alerts"], &old)?;
                if !v["devices"][&device].is_object() {
                    v["devices"][&device] = json!({"owner": me, "gate": gate_of(&at.who)});
                }
                v["devices"][&device]["alerts"] = alerts;
                Ok(())
            })?;
            Ok(view(&v, &device))
        }
        "activity" => {
            let session = ask["session"].as_str().unwrap_or_default().to_string();
            if session.is_empty() || session.len() > 128 {
                return Err("Which task is this for?".into());
            }
            let token = match ask["token"].as_str() {
                Some(t) => Some(hex_token(t)?),
                None => None,
            };
            change(server, |v| {
                mine(v, &device, &me)?;
                let d = &mut v["devices"][&device];
                if !d["token"].is_string() {
                    return Err("Turn on notifications on this phone first.".into());
                }
                if !d["activities"].is_object() {
                    d["activities"] = json!({});
                }
                let acts = d["activities"].as_object_mut().ok_or("bad store")?;
                match token {
                    Some(t) => acts.insert(session.clone(), json!(t)),
                    None => acts.remove(&session),
                };
                while acts.len() > 16 {
                    let first = acts.keys().next().cloned().unwrap_or_default();
                    acts.remove(&first);
                }
                Ok(())
            })?;
            Ok(json!({}))
        }
        "forget" => {
            forget(server, &device, &me)?;
            Ok(json!({}))
        }
        "test" => {
            let base = relay().ok_or(NO_RELAY)?;
            let v = load(server);
            mine(&v, &device, &me)?;
            let d = v["devices"][&device].clone();
            if !d["token"].is_string() {
                return Err("Turn on notifications on this phone first.".into());
            }
            let note = Note { kind: "done", title: "Notifications work".into(), body: "This is how Vouy reaches you.".into(), task: Value::Null };
            let srv = server.clone();
            let sent = tokio::task::spawn_blocking(move || post(&srv, &base, &device, &d, &note, false)).await.map_err(|e| e.to_string())?;
            sent.map(|()| json!({"sent": true}))
        }
        _ => Err(unknown()),
    }
}

pub struct Note {
    pub kind: &'static str,
    pub title: String,
    pub body: String,
    pub task: Value,
}

fn fallback(kind: &str) -> &'static str {
    match kind {
        "ask" => "Vouy needs you",
        "failed" => "A task failed",
        "tide" => "A tide ran",
        _ => "A task is done",
    }
}

fn clock_turns(given: &Value) -> Vec<Value> {
    let one = |t: &Value| Some(json!([t[0].as_u64()?, t[1].as_i64()?.clamp(-14 * 60, 14 * 60)]));
    given.as_array().into_iter().flatten().filter_map(one).take(8).collect()
}

fn zone_at(d: &Value, at: u64) -> i64 {
    let turned = d["turns"].as_array().into_iter().flatten().rev().find(|t| t[0].as_u64().is_some_and(|from| from <= at));
    turned.and_then(|t| t[1].as_i64()).or_else(|| d["tz"].as_i64()).unwrap_or(0)
}

fn quiet(d: &Value, at: u64) -> bool {
    let q = &merged(&d["alerts"])["quiet"];
    if q["on"] != true {
        return false;
    }
    let local = ((at / 60) as i64 + zone_at(d, at)).rem_euclid(1440) as u64;
    let (from, to) = (q["from"].as_u64().unwrap_or(1320), q["to"].as_u64().unwrap_or(420));
    if from <= to { local >= from && local < to } else { local >= from || local < to }
}

fn wanted(d: &Value, note: &Note) -> bool {
    let a = merged(&d["alerts"]);
    match note.kind {
        "ask" => a["ask"] == true,
        "done" => a["done"] == true,
        "failed" => a["failed"] == true,
        "tide" => a["tides"] == "all",
        "tide_failed" => a["tides"] != "off",
        _ => false,
    }
}

fn payload(d: &Value, note: &Note, hush: bool) -> Result<Value, String> {
    let a = merged(&d["alerts"]);
    let kind = if note.kind == "tide_failed" { "tide" } else { note.kind };
    let at = now();
    let mut plain = if a["hide"] == true {
        json!({"kind": kind, "title": "Vouy needs you", "body": "", "at": at})
    } else {
        let mut p = json!({"kind": kind, "title": note.title, "body": note.body, "at": at});
        for (k, v) in note.task.as_object().into_iter().flatten() {
            p[k] = v.clone();
        }
        p
    };
    plain["server"] = d["server"].clone();
    let key = phone_key(d["key"].as_str().unwrap_or_default())?;
    let mut out = seal(&key, plain.to_string().as_bytes())?;
    let sound = match a["sound"].as_str() {
        _ if hush => Value::Null,
        Some("none") => Value::Null,
        Some("default") => json!("default"),
        _ => json!("chime.caf"),
    };
    let mut aps = json!({"alert": {"title": "Vouy", "body": fallback(kind)}, "mutable-content": 1});
    if !sound.is_null() {
        aps["sound"] = sound;
    }
    if kind == "ask" && a["hide"] != true && note.task["ask"].is_string() && note.task["cut"] != true {
        aps["category"] = json!("ASK");
    }
    if hush {
        aps["interruption-level"] = json!("passive");
    }
    out["aps"] = aps;
    Ok(out)
}

fn post(server: &Server, base: &str, device: &str, d: &Value, note: &Note, hush: bool) -> Result<(), String> {
    let body = json!({
        "token": d["token"], "env": d["env"], "topic": d["topic"], "type": "alert", "priority": if note.kind == "ask" { 10 } else { 5 },
        "payload": payload(d, note, hush)?,
    });
    send(server, base, device, &body)
}

fn send(server: &Server, base: &str, device: &str, body: &Value) -> Result<(), String> {
    let (code, v) = curl_json(&format!("{base}/push"), &["Content-Type: application/json".into()], Some(&body.to_string()), 15).map_err(|_| "The relay did not answer.".to_string())?;
    match code {
        200..=299 => Ok(()),
        410 => {
            let _ = change(server, |s| {
                if let Some(all) = s["devices"].as_object_mut() {
                    all.remove(device);
                }
                Ok(())
            });
            Err("This phone's push address is no longer valid. Open the app to renew it.".into())
        }
        _ => Err(format!("The relay did not take it: {}.", v["error"].as_str().unwrap_or("no reason given").trim_end_matches('.'))),
    }
}

struct Limits {
    runs: HashMap<String, Instant>,
    recent: VecDeque<Instant>,
}

impl Limits {
    fn allow(&mut self, run: &str, kind: &str) -> bool {
        let t = Instant::now();
        while self.recent.front().is_some_and(|f| t.duration_since(*f) > Duration::from_secs(60)) {
            self.recent.pop_front();
        }
        let key = format!("{run}:{kind}");
        let ask = kind == "ask";
        if self.recent.len() >= PER_MINUTE || (!ask && self.runs.get(&key).is_some_and(|l| t.duration_since(*l) < PER_RUN)) {
            return false;
        }
        self.runs.retain(|_, l| t.duration_since(*l) < Duration::from_secs(600));
        self.runs.insert(key, t);
        self.recent.push_back(t);
        true
    }
}

static LIMITS: Mutex<Option<Limits>> = Mutex::new(None);

fn allow(run: &str, kind: &str) -> bool {
    let mut l = LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    l.get_or_insert_with(|| Limits { runs: HashMap::new(), recent: VecDeque::new() }).allow(run, kind)
}

pub fn deliver(server: &Arc<Server>, owner: &str, run: &str, note: Note) {
    let Some(base) = relay() else { return };
    if !allow(run, note.kind) {
        return;
    }
    let server = server.clone();
    let owner = owner.to_string();
    tokio::task::spawn_blocking(move || {
        let v = load(&server);
        for (id, d) in v["devices"].as_object().into_iter().flatten() {
            if d["owner"].as_str() != Some(owner.as_str()) || !d["token"].is_string() || !wanted(d, &note) || !let_in(&server, d) {
                continue;
            }
            let hush = quiet(d, now());
            if hush && note.kind != "ask" {
                continue;
            }
            let _ = post(&server, &base, id, d, &note, hush);
        }
    });
}

fn tide(server: &Arc<Server>, owner: &str, ok: bool, name: &str) {
    let note = Note {
        kind: if ok { "tide" } else { "tide_failed" },
        title: if ok { format!("{name} ran") } else { format!("{name} had a problem") },
        body: String::new(),
        task: json!({"tide": name}),
    };
    deliver(server, owner, &format!("tide:{name}"), note);
}

fn project(cwd: &str) -> String {
    cwd.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string()
}

fn ask_words(tool: &Value) -> (String, bool) {
    let raw = &tool["rawInput"];
    let pick = |k: &str| raw[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    let named = super::tools::asked(tool);
    let (verb, what) = match (named.as_deref(), pick("command"), pick("path"), pick("url")) {
        (Some(w), ..) => ("", w),
        (_, Some(c), _, _) => ("Run", c),
        (_, None, Some(p), _) => ("Change", p),
        (_, None, None, Some(u)) => ("Open", u),
        _ => ("", tool["title"].as_str().unwrap_or("Allow this")),
    };
    let one_line = what.lines().next().unwrap_or_default();
    let cut = one_line.chars().count() > SHORT || what.lines().count() > 1;
    let shown: String = one_line.chars().take(SHORT).collect();
    let text = if verb.is_empty() { format!("{shown}?") } else { format!("{verb} {shown}{}?", if cut { "…" } else { "" }) };
    (text, cut)
}

fn note_for(server: &Server, row: &Value, kind: &'static str) -> Note {
    let title = row["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("A task").to_string();
    let cwd = row["cwd"].as_str().unwrap_or_default();
    let run = row["run"].as_str().unwrap_or_default();
    let mut task = json!({"session": row["session"], "run": run, "cwd": cwd, "project": project(cwd), "cut": false});
    let (title, body) = match kind {
        "ask" => {
            let peek = server.hub.asking(run).map(|p| p.1).unwrap_or(Value::Null);
            let (words, cut) = ask_words(if peek["tool"].is_object() { &peek["tool"] } else { &row["ask"] });
            task["ask"] = peek["ask"].clone();
            task["cut"] = json!(cut);
            task["options"] = json!(peek["options"].as_array().into_iter().flatten().map(|o| json!({"id": o["optionId"], "name": o["name"], "kind": o["kind"]})).collect::<Vec<_>>());
            (format!("{title} needs you"), words)
        }
        "failed" => (format!("{title} stopped"), format!("Something went wrong in {}.", project(cwd))),
        _ => (format!("{title} is done"), format!("Finished in {}.", project(cwd))),
    };
    Note { kind, title, body, task }
}

fn activity(server: &Arc<Server>, owner: &str, row: &Value, state: &str) {
    let Some(base) = relay() else { return };
    let session = row["session"].as_str().unwrap_or_default().to_string();
    let v = load(server);
    let targets: Vec<(String, Value, String)> = v["devices"].as_object().into_iter().flatten()
        .filter(|(_, d)| d["owner"].as_str() == Some(owner) && merged(&d["alerts"])["progress"] == true && let_in(server, d))
        .filter_map(|(id, d)| d["activities"][&session].as_str().map(|t| (id.clone(), d.clone(), t.to_string())))
        .collect();
    if targets.is_empty() {
        return;
    }
    let end = matches!(state, "idle" | "failed");
    let (row, state) = (row.clone(), state.to_string());
    let server = server.clone();
    tokio::task::spawn_blocking(move || {
        for (id, d, token) in targets {
            let Ok(key) = phone_key(d["key"].as_str().unwrap_or_default()) else { continue };
            let plain = live_plain(&d, &row, &state);
            let Ok(sealed) = seal(&key, plain.to_string().as_bytes()) else { continue };
            let mut aps = json!({"timestamp": now(), "event": if end { "end" } else { "update" }, "content-state": sealed});
            if end {
                aps["dismissal-date"] = json!(now() + 15 * 60);
            }
            let body = json!({"token": token, "env": d["env"], "topic": d["topic"], "type": "liveactivity", "priority": 5, "payload": {"aps": aps}});
            if send(&server, &base, &id, &body).is_err() || end {
                let _ = change(&server, |s| {
                    if let Some(a) = s["devices"][&id]["activities"].as_object_mut() {
                        a.remove(&session);
                    }
                    Ok(())
                });
            }
        }
    });
}

fn live_plain(d: &Value, row: &Value, state: &str) -> Value {
    let end = matches!(state, "idle" | "failed");
    let since = row["started"].as_u64().unwrap_or_else(now);
    if merged(&d["alerts"])["hide"] == true {
        return json!({"title": Value::Null, "state": state, "since": since, "doing": Value::Null, "server": d["server"]});
    }
    let doing = row["doing"].as_str().filter(|_| !end).map(|t| t.chars().take(SHORT).collect::<String>());
    json!({"title": row["title"], "state": state, "since": since, "doing": doing, "server": d["server"]})
}

const STEP_GAP: Duration = Duration::from_secs(15);

fn step_due(told: &mut HashMap<String, (String, Instant)>, run: &str, doing: &str, t: Instant) -> bool {
    match told.get(run) {
        Some((was, at)) if was == doing || t.duration_since(*at) < STEP_GAP => false,
        _ if doing.is_empty() => false,
        _ => {
            told.insert(run.to_string(), (doing.to_string(), t));
            true
        }
    }
}

pub async fn watch(server: Arc<Server>, mut news: broadcast::Receiver<(String, Arc<str>)>) {
    let mut last: HashMap<String, String> = HashMap::new();
    let mut told: HashMap<String, (String, Instant)> = HashMap::new();
    loop {
        let (owner, line) = match news.recv().await {
            Ok(m) => m,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return,
        };
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if v["news"] == "tides" && v["done"].is_object() {
            let d = &v["done"];
            tide(&server, &owner, d["ok"] != false, d["name"].as_str().unwrap_or("A tide"));
            continue;
        }
        let row = &v["list"];
        let (Some(run), Some(state)) = (row["run"].as_str(), row["state"].as_str()) else { continue };
        let before = last.insert(run.to_string(), state.to_string());
        if last.len() > 2000 {
            last.clear();
            told.clear();
        }
        if before.as_deref() == Some(state) {
            let doing = row["doing"].as_str().unwrap_or_default().to_string();
            if state == "working" && step_due(&mut told, run, &doing, Instant::now()) {
                activity(&server, &owner, row, state);
            }
            continue;
        }
        told.insert(run.to_string(), (row["doing"].as_str().unwrap_or_default().to_string(), Instant::now()));
        activity(&server, &owner, row, state);
        let kind = match (before.as_deref(), state) {
            (_, "waiting") => "ask",
            (Some("working" | "waiting"), "idle") => "done",
            (_, "failed") => "failed",
            _ => continue,
        };
        if server.hub.asking(run).is_some_and(|p| p.0) {
            continue;
        }
        let note = note_for(&server, row, kind);
        deliver(&server, &owner, run, note);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_follow_the_clocks_when_they_change() {
        let change = 1_805_018_400;
        let turns = clock_turns(&json!([[change, -420], ["bad"], [change + 20_000_000, -480]]));
        assert_eq!(turns.len(), 2);
        let d = json!({"tz": -480, "turns": turns, "alerts": {"quiet": {"on": true, "from": 1320, "to": 420}}});
        assert_eq!((zone_at(&d, change - 1), zone_at(&d, change), zone_at(&d, change + 20_000_000)), (-480, -420, -480));
        let day = change - change % 86400;
        let at = |utc_day: u64, h: u64, m: u64| day + utc_day * 86400 + h * 3600 + m * 60;
        assert!(quiet(&d, at(1, 5, 30)), "half past ten in the evening after the change");
        assert!(!quiet(&d, at(1, 14, 30)), "half past seven in the morning after the change");
    }

    #[test]
    fn quiet_hours_cross_midnight() {
        let d = json!({"tz": 60, "alerts": {"quiet": {"on": true, "from": 1320, "to": 420}}});
        let at = |h: u64, m: u64| (h * 60 + m) * 60;
        assert!(quiet(&d, at(21, 30)));
        assert!(quiet(&d, at(5, 0)));
        assert!(!quiet(&d, at(6, 0)));
        assert!(!quiet(&d, at(12, 0)));
        assert!(!quiet(&json!({"alerts": {}}), at(23, 0)));
    }

    #[test]
    fn asks_read_plainly_and_long_ones_are_marked() {
        let (t, cut) = ask_words(&json!({"kind": "execute", "rawInput": {"command": "git push origin main"}}));
        assert_eq!(t, "Run git push origin main?");
        assert!(!cut);
        let long = "x".repeat(300);
        let (t, cut) = ask_words(&json!({"rawInput": {"command": long}}));
        assert!(cut && t.ends_with("…?"));
        assert!(ask_words(&json!({"rawInput": {"command": "a\nb"}})).1);
        assert_eq!(ask_words(&json!({"kind": "other", "name": "media_generate", "rawInput": {"modality": "image", "prompt": "a red fox"}})).0, "Make this picture: a red fox?");
        assert_eq!(ask_words(&json!({"kind": "other", "name": "document_create", "rawInput": {"output_path": "notes/plan.md"}})).0, "Write this document: notes/plan.md?");
    }

    #[test]
    fn choices_are_checked_and_hidden_details_stay_hidden() {
        let a = clean_alerts(&json!({"done": false, "tides": "all", "quiet": {"on": true, "from": 1380}}), &Value::Null).unwrap();
        assert_eq!(a["done"], false);
        assert_eq!(a["quiet"]["from"], 1380);
        assert_eq!(a["quiet"]["to"], 420);
        assert!(clean_alerts(&json!({"tides": "loud"}), &Value::Null).is_err());
        let rng = ring::rand::SystemRandom::new();
        let phone = ring::agreement::EphemeralPrivateKey::generate(&ring::agreement::X25519, &rng).unwrap();
        let public = phone.compute_public_key().unwrap().as_ref().to_vec();
        use base64::Engine as _;
        let d = json!({"key": base64::engine::general_purpose::STANDARD.encode(&public), "alerts": {"hide": true}, "server": "office"});
        let note = Note { kind: "ask", title: "Release 0.4.2 needs you".into(), body: "Run git push origin main?".into(), task: json!({"ask": "1", "cut": false}) };
        let p = payload(&d, &note, false).unwrap();
        assert_eq!(p["aps"]["alert"]["body"], "Vouy needs you");
        assert!(p["aps"]["category"].is_null());
        assert!(!p.to_string().contains("git push"));
        let shown = json!({"key": d["key"], "alerts": {}, "server": "office"});
        assert_eq!(payload(&shown, &note, false).unwrap()["aps"]["category"], "ASK");
        let plain: Value = serde_json::from_slice(&super::super::push_seal::open(phone, &public, &p).unwrap()).unwrap();
        assert_eq!(plain["title"], "Vouy needs you");
        assert!(plain["ask"].is_null() && plain["session"].is_null() && plain["project"].is_null());
        let done = Note { kind: "done", title: "Release 0.4.2 is done".into(), body: "Finished in aurora.".into(), task: json!({"project": "aurora", "cwd": "/w/aurora"}) };
        let p = payload(&d, &done, false).unwrap();
        assert!(!p.to_string().contains("aurora") && !p.to_string().contains("Release"));
        assert_eq!(p["aps"]["alert"]["body"], "A task is done");
        assert_eq!(plain["server"], "office");
    }

    #[test]
    fn hidden_details_stay_off_the_lock_screen() {
        let row = json!({"title": "Release 0.4.2", "doing": "Editing card.rs", "started": 100, "cwd": "/w/aurora"});
        let shown = live_plain(&json!({"alerts": {}, "server": "office"}), &row, "working");
        assert_eq!(shown["title"], "Release 0.4.2");
        assert_eq!(shown["doing"], "Editing card.rs");
        let hid = live_plain(&json!({"alerts": {"hide": true}, "server": "office"}), &row, "working");
        assert!(hid["title"].is_null() && hid["doing"].is_null());
        assert!(!hid.to_string().contains("Release") && !hid.to_string().contains("aurora") && !hid.to_string().contains("card"));
        assert_eq!(hid["state"], "working");
        assert_eq!(hid["since"], 100);
        assert!(live_plain(&json!({"alerts": {}}), &row, "idle")["doing"].is_null());
    }

    #[test]
    fn steps_reach_the_lock_screen_now_and_then() {
        let mut told = HashMap::new();
        let t = Instant::now();
        assert!(step_due(&mut told, "r", "Reading login.rs", t));
        assert!(!step_due(&mut told, "r", "Editing card.rs", t + Duration::from_secs(3)));
        assert!(!step_due(&mut told, "r", "Reading login.rs", t + Duration::from_secs(30)));
        assert!(step_due(&mut told, "r", "Editing card.rs", t + Duration::from_secs(16)));
        assert!(!step_due(&mut told, "s", "", t));
        assert_eq!(phone_label("a1-b"), json!("a1-b"));
        assert!(phone_label("a b").is_null() && phone_label("").is_null());
    }

    #[test]
    fn a_phone_cut_off_gets_nothing() {
        let known = |h: &str| h == "kept";
        let member = |o: &str| o == "sam";
        assert!(still_let_in(&json!({"owner": "", "gate": "kept"}), known, member));
        assert!(!still_let_in(&json!({"owner": "", "gate": "removed"}), known, member));
        assert!(still_let_in(&json!({"owner": "sam"}), known, member));
        assert!(still_let_in(&json!({"owner": "sam", "gate": "kept"}), known, member));
        assert!(!still_let_in(&json!({"owner": "sam", "gate": "removed"}), known, member));
        assert!(!still_let_in(&json!({"owner": "lee", "gate": "kept"}), known, member));
        assert!(!still_let_in(&json!({"owner": "lee"}), known, member));
        assert!(still_let_in(&json!({"owner": ""}), known, member));
        assert_eq!(gate_of(&crate::WsIdentity::GateKey("k".into())), json!(crate::gate::hash(b"k")));
    }

    #[test]
    fn limits_hold_back_floods() {
        let mut l = Limits { runs: HashMap::new(), recent: VecDeque::new() };
        assert!(l.allow("a", "done"));
        assert!(!l.allow("a", "done"));
        assert!(l.allow("b", "done"));
        assert!(l.allow("a", "ask") && l.allow("a", "ask"));
        assert!(l.allow("a", "failed"));
        for _ in 0..PER_MINUTE {
            l.allow("c", "ask");
        }
        assert!(!l.allow("d", "ask"));
    }
}
