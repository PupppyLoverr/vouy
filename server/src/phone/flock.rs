use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio::time::{Duration, Instant};

use super::crew::kit::{self, text};
use super::{Answer, Live, unknown};

#[path = "flock_store.rs"]
mod store;

const PLAN_LONGEST: Duration = Duration::from_secs(10 * 60);
const PART_LONGEST: Duration = Duration::from_secs(45 * 60);
const DOING_GAP: Duration = Duration::from_secs(3);

pub fn work(root: &Path, work_dir: &Path, verb: &str, ask: &Value) -> Answer {
    store::work(root, work_dir, verb, ask)
}

#[derive(Default)]
struct Running {
    stop: bool,
    runs: HashSet<String>,
}

static BUSY: Mutex<Option<HashMap<(String, String), Running>>> = Mutex::new(None);

fn busy<T>(f: impl FnOnce(&mut HashMap<(String, String), Running>) -> T) -> T {
    let mut g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn stopped(key: &(String, String)) -> bool {
    busy(|b| b.get(key).is_none_or(|r| r.stop))
}

fn news(at: &Live, id: &str) {
    at.hub.tell(&at.who, json!({"news": "flock", "id": id}));
}

async fn call(at: &Live, verb: &str, ask: Value) -> Answer {
    kit::child(at, &format!("crew.flock_{verb}"), &ask).await
}

fn names(options: &Value) -> Value {
    let mut out = json!({});
    for c in options.as_array().into_iter().flatten().filter(|c| c["category"] == "model") {
        for o in c["options"].as_array().into_iter().flatten() {
            if let (Some(v), Some(n)) = (o["value"].as_str(), o["name"].as_str()) {
                out[v] = json!(n);
            }
        }
        if let Some(cur) = c["currentValue"].as_str() {
            out[""] = json!(kit::model_name(options, cur));
        }
    }
    out
}

fn clone_live(at: &Live) -> Live {
    Live { server: at.server.clone(), hub: at.hub.clone(), who: at.who.clone() }
}

async fn turn(at: &Live, key: &(String, String), cwd: &str, model: &str, title: &str, prompt: &str, access: &str, longest: Duration, on: impl FnMut(kit::Heard<'_>)) -> (kit::Outcome, Option<(String, Value)>) {
    let mut job = match kit::start(at, cwd, model, title, prompt, "flock").await {
        Ok(j) => j,
        Err(e) => return (kit::Outcome { error: Some(e), ..Default::default() }, None),
    };
    busy(|b| b.get_mut(key).map(|r| r.runs.insert(job.run.clone())));
    if stopped(key) {
        let _ = at.hub.halt(&job.run, &at.who);
    }
    let out = kit::follow(at, &mut job, access, longest, on).await;
    busy(|b| b.get_mut(key).map(|r| r.runs.remove(&job.run)));
    (out, Some((job.session, job.options)))
}

async fn part(at: Live, key: (String, String), pid: String) {
    let id = key.1.clone();
    let p = match call(&at, "part_start", json!({"id": id, "part": pid})).await {
        Ok(p) => p,
        Err(e) => {
            let _ = call(&at, "fail", json!({"id": id, "why": format!("A part could not start: {e}")})).await;
            return;
        }
    };
    news(&at, &id);
    let model = p["model"].as_str().unwrap_or_default().to_string();
    let mut last = Instant::now() - DOING_GAP;
    let (a2, i2, p2) = (clone_live(&at), id.clone(), pid.clone());
    let (out, ran) = turn(&at, &key, &text(&p, "cwd"), &model, &format!("Flock: {}", text(&p, "name")), &text(&p, "prompt"), kit::access_of(&text(&p, "access")), PART_LONGEST, move |h| {
        if let kit::Heard::Doing(d) = h
            && last.elapsed() >= DOING_GAP
        {
            last = Instant::now();
            let (a3, i3, p3, d3) = (clone_live(&a2), i2.clone(), p2.clone(), d.to_string());
            tokio::spawn(async move {
                let _ = call(&a3, "doing", json!({"id": i3, "part": p3, "doing": d3})).await;
                news(&a3, &i3);
            });
        }
    })
    .await;
    let mut end = json!({"id": id, "part": pid, "text": out.text, "stopped": out.stopped || stopped(&key)});
    if let Some(e) = out.error {
        end["error"] = json!(e);
    }
    if let Some((session, options)) = ran {
        end["session"] = json!(session);
        end["model_name"] = json!(kit::model_name(&options, &model));
    }
    let _ = call(&at, "part_end", end).await;
    news(&at, &id);
}

async fn plan(at: &Live, key: &(String, String)) -> bool {
    let id = key.1.clone();
    let Ok(p) = call(at, "plan_prompt", json!({"id": id})).await else { return false };
    let (out, ran) = turn(at, key, &text(&p, "cwd"), p["model"].as_str().unwrap_or_default(), "Flock lead", &text(&p, "prompt"), "read", PLAN_LONGEST, |_| {}).await;
    if let Some(e) = out.error.filter(|_| !stopped(key)) {
        let _ = call(at, "fail", json!({"id": id, "why": format!("The lead could not split the goal: {e}")})).await;
        return false;
    }
    let found = ran.map(|(_, o)| names(&o)).unwrap_or(json!({}));
    call(at, "plan", json!({"id": id, "text": out.text, "names": found})).await.is_ok_and(|v| v["go"] == true)
}

async fn run(at: Live, id: String) {
    let key = (kit::owner(&at.who), id.clone());
    if plan(&at, &key).await {
        news(&at, &id);
        let mut parts: JoinSet<()> = JoinSet::new();
        let mut active: HashMap<tokio::task::Id, String> = HashMap::new();
        loop {
            if stopped(&key) {
                break;
            }
            let Ok(next) = call(&at, "next", json!({"id": id})).await else { break };
            if next["status"] != "running" {
                break;
            }
            let ready: Vec<String> = next["ready"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).filter(|p| !active.values().any(|a| a == p)).collect();
            let one_at_a_time = next["git"] != true;
            for pid in ready {
                if one_at_a_time && !active.is_empty() {
                    break;
                }
                let h = parts.spawn(part(clone_live(&at), key.clone(), pid.clone()));
                active.insert(h.id(), pid);
            }
            if active.is_empty() {
                if next["open"].as_u64().unwrap_or(0) == 0 && next["bad"] != true {
                    let r = call(&at, "result_start", json!({"id": id})).await;
                    news(&at, &id);
                    if let Ok(r) = r {
                        let (out, _) = turn(&at, &key, &text(&r, "cwd"), r["model"].as_str().unwrap_or_default(), "Flock result", &text(&r, "prompt"), "read", PLAN_LONGEST, |_| {}).await;
                        let _ = call(&at, "result_end", json!({"id": id, "text": out.text})).await;
                    }
                } else {
                    let _ = call(&at, "fail", json!({"id": id, "why": "Some parts wait for a part that did not finish."})).await;
                }
                break;
            }
            match parts.join_next_with_id().await {
                Some(Ok((tid, ()))) => {
                    active.remove(&tid);
                }
                Some(Err(e)) => {
                    active.remove(&e.id());
                }
                None => active.clear(),
            }
        }
        let left = busy(|b| b.get_mut(&key).map(|r| {
            r.stop = true;
            r.runs.iter().cloned().collect::<Vec<_>>()
        }));
        for r in left.unwrap_or_default() {
            let _ = at.hub.halt(&r, &at.who);
        }
        while parts.join_next().await.is_some() {}
    }
    busy(|b| b.remove(&key));
    news(&at, &id);
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    let owner = kit::owner(&at.who);
    let mut ask = ask.clone();
    ask["id"] = ask["flock"].clone();
    let ask = &ask;
    let id = text(ask, "id");
    let live: Vec<String> = busy(|b| b.keys().filter(|(o, _)| *o == owner).map(|(_, i)| i.clone()).collect());
    match verb {
        "list" | "get" | "say" | "delete" => {
            let mut ask = ask.clone();
            ask["live"] = json!(live);
            let got = call(at, verb, ask).await?;
            if verb != "list" && verb != "get" {
                news(at, &id);
            }
            if verb == "say" {
                return Ok(json!({"seq": got["seq"]}));
            }
            Ok(got)
        }
        "start" => {
            let mut made = call(at, "new", ask.clone()).await?;
            let new_id = text(&made, "id");
            busy(|b| b.insert((owner, new_id.clone()), Running::default()));
            tokio::spawn(run(clone_live(at), new_id));
            if let Some(o) = made.as_object_mut() {
                o.remove("cwd");
            }
            Ok(made)
        }
        "stop" => {
            let runs = busy(|b| b.get_mut(&(owner.clone(), id.clone())).map(|r| {
                r.stop = true;
                r.runs.iter().cloned().collect::<Vec<_>>()
            }));
            for r in runs.unwrap_or_default() {
                let _ = at.hub.halt(&r, &at.who);
            }
            let got = call(at, "stop", ask.clone()).await?;
            news(at, &id);
            Ok(got)
        }
        "merge" => {
            let got = call(at, "merge", ask.clone()).await?;
            news(at, &id);
            Ok(got)
        }
        _ => Err(unknown()),
    }
}
