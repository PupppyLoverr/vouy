use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::time::Duration;

use super::crew::kit::{self, clip, text};
use super::{Answer, Live, Place, unknown};
use crate::Server;

#[path = "tides_when.rs"]
mod when;
#[path = "tides_run.rs"]
mod run;

use when::When;

pub fn schedule(raw: &str) -> Option<(&'static str, String, Vec<u8>, i64)> {
    When::parse(raw).map(|w| w.phone())
}

pub const LIVE: &[&str] = &["list", "new", "edit", "set", "delete", "run", "ask"];
const MAX_TIDES: usize = 16;
const MAX_RUNS: usize = 50;
const SHOWN_RUNS: usize = 20;
const PROMPT_BYTES: usize = 4096;
const NAME_BYTES: usize = 80;
const TICK: Duration = Duration::from_secs(20);

fn tides_file(root: &Path) -> PathBuf {
    root.join(".vouy/monitors/tides.json")
}

fn runs_file(root: &Path) -> PathBuf {
    root.join(".vouy/tides-runs.json")
}

fn more_file(root: &Path) -> PathBuf {
    root.join(".vouy/tides-phone.json")
}

fn cut(s: &str, bytes: usize) -> &str {
    let mut end = s.len().min(bytes);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

struct Store {
    root: PathBuf,
    all: Value,
}

impl Store {
    fn open(root: &Path) -> Self {
        let mut all = kit::read_json(&tides_file(root));
        if !all["monitors"].is_array() {
            all = json!({"next_id": 1, "monitors": []});
        }
        Self { root: root.to_path_buf(), all }
    }

    fn list(&self) -> &Vec<Value> {
        static NONE: Vec<Value> = Vec::new();
        self.all["monitors"].as_array().unwrap_or(&NONE)
    }

    fn list_mut(&mut self) -> &mut Vec<Value> {
        if !self.all["monitors"].is_array() {
            self.all["monitors"] = json!([]);
        }
        self.all["monitors"].as_array_mut().expect("monitors is an array")
    }

    fn find(&mut self, id: &str) -> Result<&mut Value, String> {
        self.list_mut().iter_mut().find(|t| t["id"] == id).ok_or_else(|| "That Tide isn't there anymore.".into())
    }

    fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.all).map_err(|e| e.to_string())?;
        kit::write_atomic(&tides_file(&self.root), &text).map_err(|_| "Could not save the Tides.".to_string())
    }

    fn next_id(&mut self) -> String {
        let by_ids = self.list().iter().filter_map(|t| t["id"].as_str()?.strip_prefix("tide-")?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
        let n = self.all["next_id"].as_u64().unwrap_or(1).max(by_ids);
        self.all["next_id"] = json!(n + 1);
        format!("tide-{n}")
    }
}

fn set_or_drop(t: &mut Value, key: &str, v: Option<Value>) {
    if let Some(o) = t.as_object_mut() {
        match v {
            Some(v) if !v.is_null() => {
                o.insert(key.into(), v);
            }
            _ => {
                o.remove(key);
            }
        }
    }
}

fn more(root: &Path) -> Value {
    let v = kit::read_json(&more_file(root));
    if v.is_object() { v } else { json!({"notify": {}}) }
}

fn runs(root: &Path) -> Vec<Value> {
    kit::read_json(&runs_file(root))["runs"].as_array().cloned().unwrap_or_default()
}

fn save_runs(root: &Path, mut all: Vec<Value>) -> Result<(), String> {
    all.sort_by_key(|r| std::cmp::Reverse(r["started"].as_u64().unwrap_or(0)));
    all.truncate(MAX_RUNS);
    kit::write_atomic(&runs_file(root), &json!({"runs": all}).to_string())
}

fn row(t: &Value, notes: &Value, work: &Path) -> Value {
    let schedule = t["every"].as_str().unwrap_or_default();
    let w = When::parse(schedule);
    let (repeat, at, days, every) = w.as_ref().map(When::phone).unwrap_or(("every", String::new(), vec![], 0));
    let paused = t["paused"] == true;
    let access = kit::access_of(t["access"].as_str().unwrap_or("read"));
    let workspace = t["workspace"].as_str().unwrap_or_default();
    let id = t["id"].as_str().unwrap_or_default();
    json!({
        "id": id,
        "name": t["label"],
        "prompt": t["prompt"],
        "repeat": repeat,
        "at": at,
        "days": days,
        "every": every,
        "when": w.as_ref().map_or_else(|| schedule.to_string(), When::words),
        "on": !paused,
        "running": t["last_status"] == "running",
        "next": if paused { Value::Null } else { json!(t["next_run_ms"].as_i64().map(|ms| ms / 1000)) },
        "project": kit::project_name(work, workspace),
        "access": access,
        "allowed": kit::access_label(access),
        "model": t["model"].as_str().filter(|m| !m.is_empty()),
        "notify": notes["notify"][id].as_bool().unwrap_or(true),
    })
}

fn run_row(r: &Value) -> Value {
    let started = r["started"].as_u64();
    let ended = r["ended"].as_u64();
    let mut v = json!({
        "tide": r["tide"], "name": r["name"], "state": r["state"], "started": started, "ended": ended,
        "seconds": started.zip(ended).map(|(a, b)| b.saturating_sub(a)), "session": r["session"], "by": r["by"],
    });
    if let Some(e) = r["error"].as_str() {
        v["error"] = json!(e);
    }
    v
}

fn all_runs(store: &Store, root: &Path) -> (Vec<Value>, bool) {
    let mut list = runs(root);
    for t in store.list() {
        let (Some(id), Some(last)) = (t["id"].as_str(), t["last_run_ms"].as_u64()) else { continue };
        let at = last / 1000;
        let known = list.iter().any(|r| r["tide"] == id && r["started"].as_u64().is_some_and(|s| s.abs_diff(at) < 90));
        if !known {
            let state = match t["last_status"].as_str() {
                Some("running") => "running",
                Some("failed") => "failed",
                _ => "ok",
            };
            list.push(json!({"tide": id, "name": t["label"], "state": state, "started": at, "ended": null, "session": t["last_session"], "by": "desktop"}));
        }
    }
    list.sort_by_key(|r| std::cmp::Reverse(r["started"].as_u64().unwrap_or(0)));
    let cut = list.len() > SHOWN_RUNS;
    list.truncate(SHOWN_RUNS);
    (list.iter().map(run_row).collect(), cut)
}

struct Fields {
    prompt: Option<String>,
    name: Option<String>,
    when: Option<When>,
    workspace: Option<String>,
    access: Option<&'static str>,
    model: Option<Option<String>>,
    notify: Option<bool>,
}

fn fields(at: &Place, ask: &Value, fresh: bool, home: &Path) -> Result<Fields, String> {
    let has = |k: &str| !ask[k].is_null();
    let prompt = has("prompt").then(|| text(ask, "prompt").trim_start_matches('-').trim().to_string());
    if prompt.as_deref().is_some_and(str::is_empty) || (fresh && prompt.is_none()) {
        return Err("A Tide needs something to do.".into());
    }
    if prompt.as_ref().is_some_and(|p| p.len() > PROMPT_BYTES) {
        return Err("That prompt is too long.".into());
    }
    let schedule_given = ["repeat", "at", "days", "every"].iter().any(|k| has(k));
    let when = if schedule_given || fresh {
        let days: Vec<u8> = ask["days"].as_array().into_iter().flatten().filter_map(|d| d.as_u64()).map(|d| d.min(9) as u8).collect();
        Some(When::from_phone(ask["repeat"].as_str().unwrap_or("daily"), ask["at"].as_str().unwrap_or(""), &days, ask["every"].as_i64().unwrap_or(0))?)
    } else {
        None
    };
    let workspace = if has("project") || has("cwd") {
        let name = ask["project"].as_str().or(ask["cwd"].as_str()).unwrap_or_default();
        Some(if name.is_empty() { home.to_string_lossy().to_string() } else { kit::project(&at.work, name)?.to_string_lossy().to_string() })
    } else if fresh {
        Some(home.to_string_lossy().to_string())
    } else {
        None
    };
    let name = has("name").then(|| text(ask, "name")).filter(|n| !n.is_empty() || !fresh);
    Ok(Fields {
        prompt,
        name,
        when,
        workspace,
        access: (has("access") || fresh).then(|| kit::access_of(ask["access"].as_str().unwrap_or("read"))),
        model: has("model").then(|| ask["model"].as_str().map(str::trim).filter(|m| !m.is_empty() && !m.starts_with('-')).map(str::to_string)),
        notify: ask["notify"].as_bool().or(fresh.then_some(true)),
    })
}

fn apply(t: &mut Value, f: Fields, now: i64, offset: i64) {
    if let Some(p) = &f.prompt {
        t["prompt"] = json!(p);
    }
    let name = f.name.filter(|n| !n.is_empty()).or_else(|| f.prompt.as_ref().filter(|_| t["label"].as_str().is_none_or(str::is_empty)).cloned());
    if let Some(n) = name {
        t["label"] = json!(cut(n.trim(), NAME_BYTES));
    }
    if let Some(w) = f.when {
        t["every"] = json!(w.text());
        if t["paused"] != true {
            t["next_run_ms"] = json!(w.first(now, offset));
        }
    }
    if let Some(ws) = f.workspace {
        t["workspace"] = json!(ws);
    }
    if let Some(a) = f.access {
        t["access"] = json!(a);
    }
    if let Some(m) = f.model {
        set_or_drop(t, "model", m.map(Value::from));
    }
}

fn note(root: &Path, id: &str, notify: Option<bool>) -> Result<Value, String> {
    let mut notes = more(root);
    if let Some(on) = notify {
        if !notes["notify"].is_object() {
            notes["notify"] = json!({});
        }
        notes["notify"][id] = json!(on);
        kit::write_atomic(&more_file(root), &notes.to_string())?;
    }
    Ok(notes)
}

fn create(at: &Place, root: &Path, f: Fields) -> Answer {
    let mut store = Store::open(root);
    if store.list().len() >= MAX_TIDES {
        return Err("Too many Tides. Remove one first.".into());
    }
    let id = store.next_id();
    let notify = f.notify;
    let mut t = json!({"id": id, "label": ""});
    apply(&mut t, f, kit::now_ms() as i64, when::offset());
    store.list_mut().push(t.clone());
    store.save()?;
    let notes = note(root, &id, notify)?;
    Ok(json!({"tide": row(&t, &notes, &at.work)}))
}

fn change(at: &Place, root: &Path, id: &str, how: impl FnOnce(&mut Value)) -> Answer {
    let mut store = Store::open(root);
    let t = store.find(id)?;
    how(t);
    let t = t.clone();
    store.save()?;
    Ok(json!({"tide": row(&t, &more(root), &at.work)}))
}

fn start_run(root: &Path, t: &mut Value, by: &str, now: u64) -> Result<Value, String> {
    t["last_run_ms"] = json!(now);
    t["last_status"] = json!("running");
    let mut list = runs(root);
    let r = json!({"tide": t["id"], "name": t["label"], "state": "running", "started": now / 1000, "ended": null, "session": null, "by": by});
    list.push(r.clone());
    save_runs(root, list)?;
    Ok(json!({"id": t["id"], "name": t["label"], "prompt": t["prompt"], "workspace": t["workspace"], "model": t["model"], "access": kit::access_of(t["access"].as_str().unwrap_or("read")), "started": now / 1000}))
}

fn relay_strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

fn due(root: &Path, standard: bool, days: bool, busy: &[String]) -> Answer {
    let mut store = Store::open(root);
    let now = kit::now_ms() as i64;
    let offset = when::offset();
    let mut out = vec![];
    let mut changed = false;
    for i in 0..store.list().len() {
        let t = &mut store.list_mut()[i];
        if t["paused"] == true || t["prompt"].as_str().is_none_or(str::is_empty) {
            continue;
        }
        let Some(w) = When::parse(t["every"].as_str().unwrap_or_default()) else { continue };
        if (w.engine_knows() && !standard) || (!w.engine_knows() && !days) {
            continue;
        }
        let Some(next) = t["next_run_ms"].as_i64().filter(|n| *n > 0) else {
            t["next_run_ms"] = json!(w.first(now, offset));
            changed = true;
            continue;
        };
        if next > now {
            continue;
        }
        t["next_run_ms"] = json!(w.after(now, next, offset));
        changed = true;
        if t["id"].as_str().is_some_and(|id| busy.iter().any(|b| b == id)) {
            continue;
        }
        let mut t = t.clone();
        out.push(start_run(root, &mut t, "server", now as u64)?);
        store.list_mut()[i] = t;
        changed = true;
    }
    if changed {
        store.save()?;
    }
    Ok(json!({"due": out}))
}

fn finish(root: &Path, ask: &Value) -> Answer {
    let id = text(ask, "id");
    let session = text(ask, "session");
    let ok = ask["ok"] == true;
    let started = ask["started"].as_u64().unwrap_or(0);
    let mut store = Store::open(root);
    if let Ok(t) = store.find(&id) {
        if !session.is_empty() {
            t["last_session"] = json!(session);
        }
        t["last_status"] = json!(if ok { "ok" } else { "failed" });
        store.save()?;
    }
    let mut list = runs(root);
    if let Some(r) = list.iter_mut().find(|r| r["tide"] == id.as_str() && r["started"].as_u64() == Some(started) && r["state"] == "running") {
        r["state"] = json!(if ok { "ok" } else { "failed" });
        r["ended"] = json!(kit::now_s());
        set_or_drop(r, "session", (!session.is_empty()).then(|| json!(session)));
        set_or_drop(r, "error", ask["error"].as_str().map(|e| json!(clip(e, 300))));
    }
    save_runs(root, list)?;
    let notify = more(root)["notify"][&id].as_bool().unwrap_or(true);
    Ok(json!({"notify": notify}))
}

fn settle(root: &Path, standard: bool, days: bool, busy: &[String]) -> Answer {
    let mut store = Store::open(root);
    let mut gone = vec![];
    for t in store.list_mut() {
        let engine = When::parse(t["every"].as_str().unwrap_or_default()).is_none_or(|w| w.engine_knows());
        let mine = t["id"].as_str().is_some_and(|id| busy.iter().any(|b| b == id));
        if t["last_status"] == "running" && !mine && ((engine && standard) || (!engine && days)) {
            t["last_status"] = json!("failed");
            gone.push(t["id"].clone());
        }
    }
    if !gone.is_empty() {
        store.save()?;
        let mut list = runs(root);
        for r in list.iter_mut().filter(|r| r["state"] == "running" && gone.contains(&r["tide"])) {
            r["state"] = json!("failed");
            r["error"] = json!("The runner stopped during this run.");
        }
        save_runs(root, list)?;
    }
    Ok(json!({"settled": gone.len()}))
}

fn home_of(at: &Place, owner: &str) -> PathBuf {
    if owner.is_empty() { at.home.clone() } else { std::fs::canonicalize(&at.work).unwrap_or_else(|_| at.work.clone()) }
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    let owner = kit::me()?;
    let root = kit::root(&at.home, &owner);
    let home = home_of(at, &owner);
    let busy = relay_strings(&ask["busy"]);
    let id = text(ask, "id");
    let _one = hold(&root);
    match verb {
        "list" => {
            let store = Store::open(&root);
            let notes = more(&root);
            let tides: Vec<Value> = store.list().iter().map(|t| row(t, &notes, &at.work)).collect();
            let (runs, cut) = all_runs(&store, &root);
            Ok(json!({"tides": tides, "runs": runs, "zone": when::offset(), "cut": cut}))
        }
        "new" => create(at, &root, fields(at, ask, true, &home)?),
        "ask" => {
            let heard = when::understand(&text(ask, "text"))?;
            let mut a = json!({"prompt": heard.prompt, "project": ask["project"]});
            let (repeat, time, days, every) = heard.when.phone();
            a["repeat"] = json!(repeat);
            a["at"] = json!(time);
            a["days"] = json!(days);
            a["every"] = json!(every);
            let mut got = create(at, &root, fields(at, &a, true, &home)?)?;
            got["heard"] = json!(heard.when.words());
            Ok(got)
        }
        "edit" => {
            let f = fields(at, ask, false, &home)?;
            let notify = f.notify;
            let mut got = change(at, &root, &id, |t| apply(t, f, kit::now_ms() as i64, when::offset()))?;
            if let Some(on) = notify {
                note(&root, &id, Some(on))?;
                got["tide"]["notify"] = json!(on);
            }
            Ok(got)
        }
        "set" => {
            let on = ask["on"].as_bool().ok_or("Say on or off.")?;
            change(at, &root, &id, |t| {
                let was_paused = t["paused"] == true;
                set_or_drop(t, "paused", (!on).then(|| json!(true)));
                if on && was_paused && let Some(w) = When::parse(t["every"].as_str().unwrap_or_default()) {
                    t["next_run_ms"] = json!(w.first(kit::now_ms() as i64, when::offset()));
                }
            })
        }
        "delete" => {
            let mut store = Store::open(&root);
            let before = store.list().len();
            store.list_mut().retain(|t| t["id"] != id.as_str());
            if store.list().len() == before {
                return Err("That Tide isn't there anymore.".into());
            }
            store.save()?;
            Ok(json!({}))
        }
        "begin" => {
            let mut store = Store::open(&root);
            let t = store.find(&id)?;
            if t["last_status"] == "running" {
                return Err("This Tide is running now.".into());
            }
            let mut t2 = t.clone();
            let due = start_run(&root, &mut t2, "server", kit::now_ms())?;
            *store.find(&id)? = t2;
            store.save()?;
            Ok(due)
        }
        "due" => due(&root, ask["standard"] == true, ask["days"] == true, &busy),
        "finish" => finish(&root, ask),
        "settle" => settle(&root, ask["standard"] == true, ask["days"] == true, &busy),
        "touch" => {
            let path = root.join(".vouy").join(text(ask, "name"));
            if !matches!(text(ask, "name").as_str(), "tides.lock" | "tides-days.lock") {
                return Err(unknown());
            }
            std::fs::create_dir_all(root.join(".vouy")).map_err(|e| e.to_string())?;
            std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).map_err(|e| e.to_string())?;
            Ok(json!({}))
        }
        _ => Err(unknown()),
    }
}

fn hold(root: &Path) -> Option<File> {
    let dir = root.join(".vouy");
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("tides-phone.lock")).ok().filter(|f| f.lock().is_ok())
}

static HELD: Mutex<Option<HashMap<PathBuf, File>>> = Mutex::new(None);

fn held(path: &Path) -> bool {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(path))
}

fn free(path: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(path).ok().is_none_or(|f| f.try_lock().is_ok())
}

static RUNNING: Mutex<Option<HashSet<(String, String)>>> = Mutex::new(None);

fn running<T>(f: impl FnOnce(&mut HashSet<(String, String)>) -> T) -> T {
    f(RUNNING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new))
}

fn busy_of(owner: &str) -> Vec<String> {
    running(|r| r.iter().filter(|(o, _)| o == owner).map(|(_, id)| id.clone()).collect())
}

async fn take(server: &Server, owner: &str, root: &Path, name: &str) -> Option<bool> {
    let path = root.join(".vouy").join(name);
    if held(&path) {
        return Some(false);
    }
    if !path.exists() {
        kit::child_as(server, owner, "tides.touch", &json!({"name": name})).await.ok()?;
    }
    let file = std::fs::OpenOptions::new().write(true).open(&path).ok()?;
    file.try_lock().ok()?;
    HELD.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(path, file);
    Some(true)
}

fn roots(server: &Server) -> Vec<(String, PathBuf)> {
    let home = server.config.home();
    let mut out = vec![(String::new(), home.clone())];
    for m in server.org.snapshot().members.iter().filter(|m| m.enabled && !m.id.is_empty()) {
        let root = kit::root(&home, &m.id);
        if root.is_dir() {
            out.push((m.id.clone(), root));
        }
    }
    out
}

pub async fn tick(server: Arc<Server>) {
    let mut every = tokio::time::interval(TICK);
    loop {
        every.tick().await;
        for (owner, root) in roots(&server) {
            if !tides_file(&root).exists() {
                continue;
            }
            let mut ask = json!({"standard": false, "days": false});
            for (name, key) in [("tides.lock", "standard"), ("tides-days.lock", "days")] {
                match take(&server, &owner, &root, name).await {
                    Some(fresh) => {
                        ask[key] = json!(true);
                        if fresh {
                            let mut s = json!({"standard": false, "days": false, "busy": busy_of(&owner)});
                            s[key] = json!(true);
                            let _ = kit::child_as(&server, &owner, "tides.settle", &s).await;
                        }
                    }
                    None => {}
                }
            }
            if ask["standard"] != true && ask["days"] != true {
                continue;
            }
            ask["busy"] = json!(busy_of(&owner));
            let Ok(got) = kit::child_as(&server, &owner, "tides.due", &ask).await else { continue };
            for t in got["due"].as_array().cloned().unwrap_or_default() {
                running(|r| r.insert((owner.clone(), text(&t, "id"))));
                server.hub.tell_owner(&owner, json!({"news": "tides"}));
                tokio::spawn(execute(server.clone(), owner.clone(), t));
            }
        }
    }
}

async fn execute(server: Arc<Server>, owner: String, t: Value) {
    let (session, result) = run::turn(&server, &owner, &t).await;
    running(|r| r.remove(&(owner.clone(), text(&t, "id"))));
    let mut ask = json!({"id": t["id"], "session": session, "ok": result.is_ok(), "started": t["started"]});
    if let Err(e) = &result {
        ask["error"] = json!(e);
    }
    let notify = kit::child_as(&server, &owner, "tides.finish", &ask).await.map(|v| v["notify"] == true).unwrap_or(false);
    let mut news = json!({"news": "tides"});
    if notify {
        let seconds = kit::now_s().saturating_sub(t["started"].as_u64().unwrap_or(0));
        news["done"] = json!({"tide": t["id"], "name": t["name"], "ok": result.is_ok(), "session": session, "seconds": seconds});
    }
    server.hub.tell_owner(&owner, news);
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    let owner = kit::owner(&at.who);
    let mut ask = ask.clone();
    ask["id"] = ask["tide"].clone();
    let ask = &ask;
    match verb {
        "run" => {
            let key = (owner.clone(), text(ask, "id"));
            if !running(|r| r.insert(key.clone())) {
                return Err("This Tide is running now.".into());
            }
            let t = kit::child(at, "tides.begin", ask).await.inspect_err(|_| {
                running(|r| r.remove(&key));
            })?;
            tokio::spawn(execute(at.server.clone(), owner, t.clone()));
            at.tell("tides");
            Ok(json!({"run": {"tide": t["id"], "name": t["name"], "state": "running", "started": t["started"], "ended": null, "seconds": null, "session": null, "by": "server"}}))
        }
        "list" => {
            let mut got = kit::child(at, "tides.list", ask).await?;
            let lock = kit::root(&at.server.config.home(), &owner).join(".vouy/tides.lock");
            got["runner"] = json!(if held(&lock) || free(&lock) { "server" } else { "desktop" });
            Ok(got)
        }
        _ if LIVE.contains(&verb) => {
            let got = kit::child(at, &format!("tides.{verb}"), ask).await?;
            at.tell("tides");
            Ok(got)
        }
        _ => Err(unknown()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(dir: &Path) -> Place {
        std::fs::create_dir_all(dir.join("work/site")).unwrap();
        Place { home: dir.join("home"), work: dir.join("work") }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vouy-tides-{name}-{}-{}", std::process::id(), kit::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_tide_is_made_changed_and_removed_in_the_desktop_file() {
        let dir = temp("store");
        let at = place(&dir);
        let root = at.home.clone();
        let made = create(&at, &root, fields(&at, &json!({"prompt": "Check the open pull requests", "repeat": "weekdays", "at": "09:00", "project": "site"}), true, &at.home).unwrap()).unwrap();
        assert_eq!(made["tide"]["id"], "tide-1");
        assert_eq!(made["tide"]["when"], "Weekdays at 9:00");
        assert_eq!(made["tide"]["project"], "site");
        let saved = kit::read_json(&tides_file(&root));
        assert_eq!(saved["monitors"][0]["every"], "weekdays 09:00");
        assert_eq!(saved["monitors"][0]["label"], "Check the open pull requests");
        assert!(saved["monitors"][0]["next_run_ms"].as_i64().unwrap() > kit::now_ms() as i64);
        let mut raw = saved.clone();
        raw["monitors"][0]["kept"] = json!("yes");
        raw["monitors"].as_array_mut().unwrap().push(json!({"id": "tide-7", "label": "Desk", "every": "2h", "prompt": "x", "paused": true}));
        kit::write_atomic(&tides_file(&root), &raw.to_string()).unwrap();
        let edited = change(&at, &root, "tide-1", |t| apply(t, fields(&at, &json!({"repeat": "every", "every": 7200}), false, &at.home).unwrap(), 0, 0)).unwrap();
        assert_eq!(edited["tide"]["when"], "Every 2 hours");
        let saved = kit::read_json(&tides_file(&root));
        assert_eq!(saved["monitors"][0]["kept"], "yes");
        assert_eq!(saved["monitors"][1]["label"], "Desk");
        let next = create(&at, &root, fields(&at, &json!({"prompt": "again"}), true, &at.home).unwrap()).unwrap();
        assert_eq!(next["tide"]["id"], "tide-8");
        assert!(fields(&at, &json!({"prompt": "x", "project": "../.."}), true, &at.home).is_err());
        assert!(fields(&at, &json!({"prompt": "  "}), true, &at.home).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn due_tides_run_once_and_move_on() {
        let dir = temp("due");
        let at = place(&dir);
        let root = at.home.clone();
        let now = kit::now_ms() as i64;
        let all = json!({"next_id": 3, "monitors": [
            {"id": "tide-1", "label": "A", "every": "1h", "prompt": "a", "next_run_ms": now - 1000, "workspace": "/w"},
            {"id": "tide-2", "label": "B", "every": "weekdays 09:00", "prompt": "b", "next_run_ms": now - 1000},
            {"id": "tide-3", "label": "C", "every": "1h", "prompt": "c", "next_run_ms": now - 1000, "paused": true}
        ]});
        kit::write_atomic(&tides_file(&root), &all.to_string()).unwrap();
        let got = due(&root, true, false, &[]).unwrap();
        assert_eq!(got["due"].as_array().unwrap().len(), 1);
        assert_eq!(got["due"][0]["id"], "tide-1");
        assert!(due(&root, true, false, &[]).unwrap()["due"].as_array().unwrap().is_empty());
        let got = due(&root, false, true, &[]).unwrap();
        assert_eq!(got["due"][0]["id"], "tide-2");
        let saved = kit::read_json(&tides_file(&root));
        assert_eq!(saved["monitors"][0]["last_status"], "running");
        assert!(saved["monitors"][0]["next_run_ms"].as_i64().unwrap() > now);
        let started = got["due"][0]["started"].clone();
        finish(&root, &json!({"id": "tide-2", "session": "s1", "ok": true, "started": started})).unwrap();
        let listed = answer_list(&at, &root);
        let run = listed["runs"].as_array().unwrap().iter().find(|r| r["tide"] == "tide-2").unwrap().clone();
        assert_eq!(run["state"], "ok");
        assert_eq!(run["session"], "s1");
        assert!(run["seconds"].is_u64());
        settle(&root, true, false, &[]).unwrap();
        assert_eq!(kit::read_json(&tides_file(&root))["monitors"][0]["last_status"], "failed");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_tide_the_server_runs_is_not_settled_or_started_twice() {
        let dir = temp("busy");
        let at = place(&dir);
        let root = at.home.clone();
        let now = kit::now_ms() as i64;
        let all = json!({"next_id": 2, "monitors": [{"id": "tide-1", "label": "A", "every": "1m", "prompt": "a", "next_run_ms": now - 1000, "last_status": "running"}]});
        kit::write_atomic(&tides_file(&root), &all.to_string()).unwrap();
        let busy = vec!["tide-1".to_string()];
        assert!(due(&root, true, false, &busy).unwrap()["due"].as_array().unwrap().is_empty());
        let saved = kit::read_json(&tides_file(&root));
        assert!(saved["monitors"][0]["next_run_ms"].as_i64().unwrap() > now);
        assert_eq!(settle(&root, true, false, &busy).unwrap()["settled"], 0);
        assert_eq!(kit::read_json(&tides_file(&root))["monitors"][0]["last_status"], "running");
        assert_eq!(settle(&root, true, false, &[]).unwrap()["settled"], 1);
        let member = home_of(&at, "mem_1");
        let made = create(&at, &root, fields(&at, &json!({"prompt": "x"}), true, &member).unwrap()).unwrap();
        assert_eq!(made["tide"]["project"], Value::Null);
        assert_eq!(kit::read_json(&tides_file(&root))["monitors"][1]["workspace"], json!(std::fs::canonicalize(&at.work).unwrap().to_string_lossy()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn tides_made_at_once_are_all_kept() {
        let dir = temp("many");
        let at = std::sync::Arc::new(place(&dir));
        let all: Vec<_> = (0..6).map(|n| {
            let at = at.clone();
            std::thread::spawn(move || {
                let _one = hold(&at.home);
                create(&at, &at.home, fields(&at, &json!({"prompt": format!("p{n}")}), true, &at.home).unwrap()).unwrap();
            })
        }).collect();
        for t in all {
            t.join().unwrap();
        }
        assert_eq!(Store::open(&at.home).list().len(), 6);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn answer_list(at: &Place, root: &Path) -> Value {
        let store = Store::open(root);
        let (runs, _) = all_runs(&store, root);
        json!({"tides": store.list().iter().map(|t| row(t, &more(root), &at.work)).collect::<Vec<_>>(), "runs": runs})
    }
}
