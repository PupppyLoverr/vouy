use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{Value, json};
use tokio::time::Duration;

use super::{Answer, Live, Place, unknown};

#[path = "crew_kit.rs"]
pub(crate) mod kit;
#[path = "crew_look.rs"]
mod look;
#[path = "crew_relay.rs"]
mod relay;
#[path = "crew_store.rs"]
mod store;

use kit::text;
use store::Crew;

pub const LIVE: &[&str] = &["list", "mate", "chat", "send", "pick", "stop", "new", "edit", "remove", "bring", "away", "looks", "tasks", "task", "task_new", "task_pause", "task_start", "task_stop", "task_tell"];
const CHAT_LONGEST: Duration = Duration::from_secs(10 * 60);
const LEG_LONGEST: Duration = Duration::from_secs(45 * 60);

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    let owner = kit::me()?;
    if let Some(rest) = verb.strip_prefix("flock_") {
        return super::flock::work(&kit::root(&at.home, &owner), &at.work, rest, ask);
    }
    let mut c = Crew::open(&kit::root(&at.home, &owner), &at.work);
    let id = text(ask, "id");
    let live = relay::strings(&ask["live"]);
    let task = |c: &Crew, r: &relay::Relay| {
        let at = c.relays().into_iter().find(|(x, _)| x.id == r.id).map(|(_, t)| t).unwrap_or(0);
        store::task_detail(c, r, at, &live, &c.cast())
    };
    match verb {
        "list" => {
            let mut v = store::list(&c);
            let running = c.relays().iter().filter(|(r, t)| store::task_state(r, *t, &live).0 == "running").count();
            v["tasks"] = json!(running);
            Ok(v)
        }
        "mate" => {
            let (talk, _) = c.talk();
            Ok(store::mate_row(&c, &c.mate(&id)?, &talk))
        }
        "chat" => store::chat(&mut c, ask),
        "post" => store::post(&c, &text(ask, "to"), &with_files(at, ask)?, ask["reply_to"].as_str().filter(|r| !r.is_empty())),
        "pick" => store::pick(&c, ask),
        "prompt" => store::job_prompt(&c, &text(ask, "with"), &text(ask, "message"), &text(ask, "mate")),
        "reply" => store::reply(&c, ask),
        "new" => store::create(&mut c, ask),
        "edit" => store::edit(&mut c, ask),
        "remove" => store::remove(&mut c, &id),
        "bring" => store::bring(&mut c, &id),
        "away" => Ok(store::away(&c)),
        "looks" => Ok(look::choices()),
        "tasks" => {
            let all = c.relays();
            let cut = all.len() > 50;
            let tasks: Vec<Value> = all.iter().take(50).map(|(r, t)| {
                let (state, _) = store::task_state(r, *t, &live);
                let now = r.runner().filter(|_| state == "running").map(|m| m.name.clone());
                json!({"id": r.id, "title": r.heading(), "goal": r.goal, "project": kit::project_name(&c.work, &r.cwd), "state": state, "started": r.created_ms / 1000, "now": now, "people": r.mates.len()})
            }).collect();
            Ok(json!({"tasks": tasks, "cut": cut}))
        }
        "task" => {
            let r = c.relay(&id)?;
            Ok(task(&c, &r))
        }
        "task_new" => {
            let r = store::task_new(&mut c, ask)?;
            Ok(task(&c, &r))
        }
        "task_next" => store::task_next(&mut c, &id),
        "task_done" => store::task_done(&mut c, ask),
        "task_halt" => {
            let r = store::task_halt(&mut c, &id, ask["why"].as_str().unwrap_or("You stopped it."))?;
            Ok(task(&c, &r))
        }
        "task_resume" => {
            let r = store::task_resume(&mut c, &id, &live)?;
            Ok(task(&c, &r))
        }
        "task_tell" => store::task_tell(&mut c, &id, ask["text"].as_str().unwrap_or_default()),
        _ => Err(unknown()),
    }
}

pub fn with_files(at: &Place, ask: &Value) -> Result<String, String> {
    let mut body = ask["text"].as_str().unwrap_or_default().trim_end().to_string();
    let files = ask["files"].as_array().cloned().unwrap_or_default();
    if files.len() > 8 {
        return Err("Send at most 8 files at once.".into());
    }
    for f in files {
        let real = super::files::reach(at, f.as_str().unwrap_or_default())?;
        if !real.is_file() {
            return Err("Only files can be sent.".into());
        }
        if !body.is_empty() {
            body.push(' ');
        }
        body.push('@');
        body.push_str(&real.to_string_lossy());
    }
    Ok(body)
}

#[derive(Clone)]
struct Writer {
    mate: String,
    name: String,
    run: Option<String>,
    doing: Option<String>,
}

#[derive(Default)]
struct Chat {
    round: u64,
    writers: Vec<Writer>,
}

#[derive(Clone, Default)]
struct Leg {
    mate: String,
    run: Option<String>,
    session: Option<String>,
    doing: Option<String>,
    pause: bool,
    stop: bool,
}

#[derive(Default)]
struct Busy {
    chats: HashMap<(String, String), Chat>,
    relays: HashMap<(String, String), Leg>,
}

static BUSY: Mutex<Option<Busy>> = Mutex::new(None);

fn busy<T>(f: impl FnOnce(&mut Busy) -> T) -> T {
    let mut g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Busy::default))
}

fn running(owner: &str) -> Vec<String> {
    busy(|b| b.relays.keys().filter(|(o, _)| o == owner).map(|(_, id)| id.clone()).collect())
}

fn news(at: &Live, key: &str, value: &str) {
    at.hub.tell(&at.who, json!({"news": "crew", key: value}));
}

fn answering(owner: &str, with: &str) -> Value {
    busy(|b| {
        let list = b.chats.get(&(owner.to_string(), with.to_string())).map(|c| c.writers.clone()).unwrap_or_default();
        json!(list.iter().map(|w| json!({"id": w.mate, "name": w.name, "doing": w.doing})).collect::<Vec<_>>())
    })
}

fn overlay(owner: &str, mate: &mut Value) {
    let id = mate["id"].as_str().unwrap_or_default().to_string();
    let doing = busy(|b| {
        let chat = b.chats.iter().filter(|((o, _), _)| o == owner).flat_map(|(_, c)| c.writers.iter()).find(|w| w.mate == id).map(|w| w.doing.clone().unwrap_or_else(|| "Writing an answer".into()));
        chat.or_else(|| b.relays.iter().filter(|((o, _), _)| o == owner).map(|(_, l)| l).find(|l| l.mate == id).map(|l| l.doing.clone().unwrap_or_else(|| "Working on a crew task".into())))
    });
    if let Some(d) = doing {
        mate["state"] = json!("working");
        mate["doing"] = json!(d);
    }
}

fn overlay_task(owner: &str, task: &mut Value) {
    let id = task["id"].as_str().unwrap_or_default().to_string();
    let Some(leg) = busy(|b| b.relays.get(&(owner.to_string(), id)).cloned()) else { return };
    task["session"] = json!(leg.session);
    for p in task["people"].as_array_mut().into_iter().flatten() {
        if p["state"] == "working" && p["id"] == leg.mate.as_str() {
            p["doing"] = json!(leg.doing);
        }
    }
}

fn clone_live(at: &Live) -> Live {
    Live { server: at.server.clone(), hub: at.hub.clone(), who: at.who.clone() }
}

async fn answer_chat(at: Live, sent: Value) {
    let owner = kit::owner(&at.who);
    let with = text(&sent, "with");
    let key = (owner.clone(), with.clone());
    let message = sent["message"]["id"].as_str().unwrap_or_default().to_string();
    let cwd = text(&sent, "cwd");
    let wanted = text(&sent, "model");
    let jobs = sent["jobs"].as_array().cloned().unwrap_or_default();
    let round = busy(|b| {
        let chat = b.chats.entry(key.clone()).or_default();
        chat.round += 1;
        for j in &jobs {
            let mate = text(j, "mate");
            if !chat.writers.iter().any(|w| w.mate == mate) {
                chat.writers.push(Writer { mate, name: text(j, "name"), run: None, doing: None });
            }
        }
        chat.round
    });
    news(&at, "with", &with);
    for j in jobs {
        let mate = text(&j, "mate");
        let still = busy(|b| b.chats.get(&key).is_some_and(|c| c.round == round));
        if !still {
            break;
        }
        let ask = json!({"with": with, "message": message, "mate": mate});
        let mut reply = json!({"with": with, "mate": mate, "reply_to": message});
        match kit::child(&at, "crew.prompt", &ask).await {
            Err(e) => reply["error"] = json!(e),
            Ok(p) => match kit::start(&at, &cwd, if wanted.is_empty() { p["model"].as_str().unwrap_or_default() } else { &wanted }, &format!("{} in the crew chat", text(&j, "name")), &text(&p, "prompt"), "crew").await {
                Err(e) => reply["error"] = json!(e),
                Ok(mut job) => {
                    let run = job.run.clone();
                    busy(|b| {
                        if let Some(w) = b.chats.get_mut(&key).and_then(|c| c.writers.iter_mut().find(|w| w.mate == mate)) {
                            w.run = Some(run.clone());
                        }
                    });
                    let (k2, m2, a2) = (key.clone(), mate.clone(), clone_live(&at));
                    let out = kit::follow(&at, &mut job, "read", CHAT_LONGEST, move |h| {
                        if let kit::Heard::Doing(d) = h {
                            busy(|b| {
                                if let Some(w) = b.chats.get_mut(&k2).and_then(|c| c.writers.iter_mut().find(|w| w.mate == m2)) {
                                    w.doing = Some(d.to_string());
                                }
                            });
                            news(&a2, "with", &k2.1);
                        }
                    })
                    .await;
                    reply["text"] = json!(out.text);
                    reply["steps"] = kit::said_steps(&out.steps).unwrap_or(Value::Null);
                    reply["stopped"] = json!(out.stopped);
                    if let Some(e) = out.error {
                        reply["error"] = json!(e);
                    }
                }
            },
        }
        let _ = kit::child(&at, "crew.reply", &reply).await;
        busy(|b| {
            if let Some(c) = b.chats.get_mut(&key) {
                c.writers.retain(|w| w.mate != mate);
            }
        });
        news(&at, "with", &with);
    }
    busy(|b| {
        if b.chats.get(&key).is_some_and(|c| c.round == round) {
            b.chats.remove(&key);
        }
    });
    news(&at, "with", &with);
}

async fn run_task(at: Live, id: String) {
    let owner = kit::owner(&at.who);
    let key = (owner.clone(), id.clone());
    loop {
        let flags = busy(|b| b.relays.get(&key).map(|l| (l.pause, l.stop)));
        match flags {
            None | Some((_, true)) => break,
            Some((true, _)) => {
                let _ = kit::child(&at, "crew.task_halt", &json!({"id": id, "why": relay::PAUSED})).await;
                break;
            }
            _ => {}
        }
        let Ok(next) = kit::child(&at, "crew.task_next", &json!({"id": id})).await else { break };
        if next["go"] != true {
            break;
        }
        let mate = text(&next, "mate");
        busy(|b| {
            if let Some(l) = b.relays.get_mut(&key) {
                *l = Leg { mate: mate.clone(), pause: l.pause, stop: l.stop, ..Default::default() };
            }
        });
        news(&at, "task", &id);
        let mut done = json!({"id": id});
        if let Some(m) = next["missing"].as_str() {
            done["error"] = json!(m);
        } else {
            let access = kit::access_of(next["access"].as_str().unwrap_or("read"));
            match kit::start(&at, &text(&next, "cwd"), next["model"].as_str().unwrap_or_default(), &text(&next, "title"), &text(&next, "prompt"), "crew").await {
                Err(e) => done["error"] = json!(e),
                Ok(mut job) => {
                    busy(|b| {
                        if let Some(l) = b.relays.get_mut(&key) {
                            l.run = Some(job.run.clone());
                            l.session = Some(job.session.clone());
                        }
                    });
                    if busy(|b| b.relays.get(&key).is_none_or(|l| l.stop)) {
                        let _ = at.hub.halt(&job.run, &at.who);
                    }
                    let (k2, a2, i2) = (key.clone(), clone_live(&at), id.clone());
                    let out = kit::follow(&at, &mut job, access, LEG_LONGEST, move |h| {
                        if let kit::Heard::Doing(d) = h {
                            busy(|b| {
                                if let Some(l) = b.relays.get_mut(&k2) {
                                    l.doing = Some(d.to_string());
                                }
                            });
                            news(&a2, "task", &i2);
                        }
                    })
                    .await;
                    let tools: Vec<Value> = out.steps.iter().map(|s| json!([if s.kind == "execute" { "shell" } else { s.kind.as_str() }, s.title, s.ok.unwrap_or(false)])).collect();
                    done["text"] = json!(out.text);
                    done["tools"] = json!(tools);
                    done["stopped"] = json!(out.stopped);
                    if let Some(e) = out.error {
                        done["error"] = json!(e);
                    }
                }
            }
        }
        if busy(|b| b.relays.get(&key).is_none_or(|l| l.stop)) {
            done["stopped"] = json!(true);
            done.as_object_mut().map(|o| o.remove("error"));
        }
        done["pause"] = json!(busy(|b| b.relays.get(&key).is_some_and(|l| l.pause)));
        let more = kit::child(&at, "crew.task_done", &done).await.map(|v| v["running"] == true).unwrap_or(false);
        news(&at, "with", "everyone");
        if !more {
            break;
        }
    }
    busy(|b| b.relays.remove(&key));
    news(&at, "task", &id);
}

fn start_task(at: &Live, id: &str) -> bool {
    let key = (kit::owner(&at.who), id.to_string());
    let fresh = busy(|b| {
        if b.relays.contains_key(&key) {
            return false;
        }
        b.relays.insert(key, Leg::default());
        true
    });
    if fresh {
        tokio::spawn(run_task(clone_live(at), id.to_string()));
    }
    fresh
}

async fn task_answer(at: &Live, id: &str) -> Answer {
    let owner = kit::owner(&at.who);
    let mut t = kit::child(at, "crew.task", &json!({"id": id, "live": running(&owner)})).await?;
    overlay_task(&owner, &mut t);
    Ok(t)
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    let owner = kit::owner(&at.who);
    let mut ask = ask.clone();
    ask["id"] = match verb {
        "mate" | "edit" | "remove" | "bring" => ask["mate"].clone(),
        "pick" => ask["message"].clone(),
        _ => ask["task"].clone(),
    };
    ask["live"] = json!(running(&owner));
    let id = text(&ask, "id");
    match verb {
        "list" => {
            let mut v = kit::child(at, "crew.list", &ask).await?;
            for m in v["mates"].as_array_mut().into_iter().flatten() {
                overlay(&owner, m);
            }
            Ok(v)
        }
        "mate" | "new" | "edit" | "bring" => {
            let mut v = kit::child(at, &format!("crew.{verb}"), &ask).await?;
            overlay(&owner, &mut v);
            if verb != "mate" {
                news(at, "with", "everyone");
            }
            Ok(v)
        }
        "chat" => {
            let mut v = kit::child(at, "crew.chat", &ask).await?;
            v["answering"] = answering(&owner, &text(&v, "with"));
            Ok(v)
        }
        "send" | "pick" => {
            let sent = if verb == "send" { kit::child(at, "crew.post", &ask).await? } else { kit::child(at, "crew.pick", &ask).await? };
            let mut job = sent.clone();
            job["model"] = ask["model"].clone();
            tokio::spawn(answer_chat(clone_live(at), job));
            Ok(json!({"message": sent["message"], "answering": sent["answering"]}))
        }
        "stop" => {
            let with = text(&ask, "with");
            let runs = busy(|b| {
                let c = b.chats.entry((owner.clone(), with.clone())).or_default();
                c.round += 1;
                std::mem::take(&mut c.writers).into_iter().filter_map(|w| w.run).collect::<Vec<_>>()
            });
            for r in runs {
                let _ = at.hub.halt(&r, &at.who);
            }
            news(at, "with", &with);
            Ok(json!({}))
        }
        "remove" | "looks" | "tasks" | "task_tell" | "away" => {
            let v = kit::child(at, &format!("crew.{verb}"), &ask).await?;
            if verb == "remove" || verb == "task_tell" {
                news(at, "with", "everyone");
            }
            Ok(v)
        }
        "task" => task_answer(at, &id).await,
        "task_new" => {
            let t = kit::child(at, "crew.task_new", &ask).await?;
            let new_id = text(&t, "id");
            start_task(at, &new_id);
            news(at, "task", &new_id);
            task_answer(at, &new_id).await
        }
        "task_pause" => {
            let key = (owner.clone(), id.clone());
            let live_now = busy(|b| b.relays.get_mut(&key).map(|l| l.pause = true).is_some());
            if !live_now {
                kit::child(at, "crew.task_halt", &json!({"id": id, "why": relay::PAUSED})).await?;
            }
            news(at, "task", &id);
            let mut t = task_answer(at, &id).await?;
            if live_now {
                t["pausing"] = json!(true);
            }
            Ok(t)
        }
        "task_start" => {
            let key = (owner.clone(), id.clone());
            let unpaused = busy(|b| b.relays.get_mut(&key).map(|l| l.pause = false).is_some());
            if !unpaused {
                kit::child(at, "crew.task_resume", &ask).await?;
                start_task(at, &id);
            }
            news(at, "task", &id);
            task_answer(at, &id).await
        }
        "task_stop" => {
            let key = (owner.clone(), id.clone());
            let run = busy(|b| b.relays.get_mut(&key).map(|l| {
                l.stop = true;
                l.run.clone()
            }));
            match &run {
                Some(Some(r)) => {
                    let _ = at.hub.halt(r, &at.who);
                }
                Some(None) => {}
                None => {
                    kit::child(at, "crew.task_halt", &json!({"id": id, "why": "You stopped it."})).await?;
                }
            }
            if run.is_some() {
                kit::child(at, "crew.task_halt", &json!({"id": id, "why": "You stopped it."})).await?;
            }
            news(at, "task", &id);
            task_answer(at, &id).await
        }
        _ => Err(unknown()),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sent_files_must_be_in_the_projects() {
        let top = std::env::temp_dir().join(format!("vouy-crew-files-{}", std::process::id()));
        std::fs::create_dir_all(top.join("work/site/.vouy/uploads")).unwrap();
        std::fs::write(top.join("work/site/.vouy/uploads/shot.png"), "x").unwrap();
        let at = Place { home: top.join("home"), work: top.join("work") };
        let real = top.join("work/site/.vouy/uploads/shot.png").canonicalize().unwrap();
        assert_eq!(with_files(&at, &json!({"text": "look ", "files": ["site/.vouy/uploads/shot.png"]})).unwrap(), format!("look @{}", real.display()));
        assert_eq!(with_files(&at, &json!({"text": "hi"})).unwrap(), "hi");
        assert!(with_files(&at, &json!({"text": "x", "files": ["/etc/passwd"]})).is_err());
        assert!(with_files(&at, &json!({"text": "x", "files": ["site"]})).is_err());
        let _ = std::fs::remove_dir_all(&top);
    }
}
