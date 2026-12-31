use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

use super::accounts_store::now;
use super::texts::{self, call, commands, files, live_code, senders};
use super::{Live, helper};
use crate::{Server, WsIdentity};

const SYSTEM: &str = "You are Vouy, texting the user on Telegram. Talk like a sharp, friendly teammate: direct, warm and short. You work in the project folder on the user's server.";
const LIMIT: usize = 4000;
const STALE: u64 = 120;
const QUEUE: usize = 8;
const TRIES: u32 = 5;
const ALL_TRIES: u32 = 20;
const BUSY: &str = "This bot is already running in another Vouy app. Stop it there first.";

fn owner_live(server: &Arc<Server>) -> Live {
    Live { server: server.clone(), hub: server.hub.clone(), who: WsIdentity::GateKey(String::new()) }
}

async fn api(token: &str, method: &str, body: Value, seconds: u32) -> Result<Value, String> {
    let token = token.to_string();
    let method = method.to_string();
    tokio::task::spawn_blocking(move || call(&token, &method, &body, seconds)).await.map_err(|e| e.to_string())?
}

pub fn incoming(m: &Value, allowed: &[i64], at: u64) -> Option<(i64, String)> {
    let from = m["from"]["id"].as_i64()?;
    let private = m["chat"]["type"] == "private" && m["chat"]["id"].as_i64() == Some(from) && m["from"]["is_bot"] != true;
    let forwarded = m.get("forward_origin").is_some() || m.get("forward_from").is_some() || m.get("forward_date").is_some();
    let fresh = m["date"].as_u64().is_some_and(|d| d + STALE >= at);
    let text = m["text"].as_str().map(str::trim).filter(|t| !t.is_empty())?;
    let first = text.split_whitespace().next().unwrap_or_default();
    let pairing = first == "/start" || first.starts_with("/start@");
    (private && !forwarded && fresh && (allowed.contains(&from) || pairing)).then(|| (from, text.chars().take(8000).collect()))
}

pub fn chunks(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    for line in text.lines() {
        for piece in line.chars().collect::<Vec<_>>().chunks(LIMIT) {
            let piece: String = piece.iter().collect();
            if cur.chars().count() + piece.chars().count() + 1 > LIMIT && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push('\n');
            }
            cur.push_str(&piece);
        }
    }
    if !cur.trim().is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

async fn say(token: &str, chat: i64, text: &str) {
    for part in chunks(text) {
        let _ = api(token, "sendMessage", json!({"chat_id": chat, "text": part}), 20).await;
    }
}

struct Job {
    token: String,
    from: i64,
    folder: PathBuf,
    prompt: String,
    model: Option<String>,
    c: Value,
}

struct Bot {
    server: Arc<Server>,
    jobs: mpsc::Sender<Job>,
    waiting: Arc<AtomicUsize>,
    model: Option<String>,
    tries: HashMap<i64, u32>,
    missed: (String, u32),
}

fn guess(missed: &mut (String, u32), tries: &mut u32, live: Option<&str>, given: &str) -> bool {
    let Some(live) = live else { return false };
    if missed.0 != live {
        *missed = (live.to_string(), 0);
    }
    if *tries >= TRIES || missed.1 >= ALL_TRIES {
        return false;
    }
    if live != given {
        *tries += 1;
        missed.1 += 1;
        return false;
    }
    true
}

fn waiting_words(ahead: usize) -> String {
    if ahead == 1 { "Got it. I'll start once the task before it is done.".into() } else { format!("Got it. I'll start once the {ahead} tasks before it are done.") }
}

fn lock_for(home: &Path, token: &str) -> Result<super::Held, String> {
    let id: String = Sha256::digest(token.as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect();
    let dir = home.join(".vouy");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(format!("telegram-{id}.lock"))).map_err(|e| e.to_string())?;
    f.try_lock().map_err(|_| BUSY.to_string())?;
    Ok(super::Held(f))
}

async fn worker(server: Arc<Server>, mut queue: mpsc::Receiver<Job>, waiting: Arc<AtomicUsize>) {
    while let Some(j) = queue.recv().await {
        let _ = api(&j.token, "sendChatAction", json!({"chat_id": j.from, "action": "typing"}), 10).await;
        let reply = task(&server, &j.c, &j.folder, &j.prompt, j.model.as_deref()).await;
        waiting.fetch_sub(1, Ordering::Relaxed);
        say(&j.token, j.from, &reply).await;
    }
}

async fn note_error(server: &Arc<Server>, last: &mut Option<String>, e: Option<String>) {
    if *last == e {
        return;
    }
    let _ = helper(&owner_live(server), "texts.bot_error", &json!({"error": e})).await;
    owner_live(server).tell_all("texts");
    *last = e;
}

pub async fn run(server: Arc<Server>) {
    let home = server.config.home();
    let (jobs, queue) = mpsc::channel(QUEUE);
    let waiting = Arc::new(AtomicUsize::new(0));
    tokio::spawn(worker(server.clone(), queue, waiting.clone()));
    let mut bot = Bot { server: server.clone(), jobs, waiting, model: None, tries: HashMap::new(), missed: (String::new(), 0) };
    let mut offset = 0i64;
    let mut last_error: Option<String> = None;
    let mut held: Option<(String, super::Held)> = None;
    loop {
        let c = texts::load(&home);
        let token = c["token"].as_str().unwrap_or_default().to_string();
        if c["enabled"] != true || texts::clean_token(&token).is_err() {
            held = None;
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        }
        if held.as_ref().is_none_or(|(t, _)| *t != token) {
            held = None;
            match lock_for(&home, &token) {
                Ok(f) => held = Some((token.clone(), f)),
                Err(e) => {
                    note_error(&server, &mut last_error, Some(e)).await;
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
            }
            offset = 0;
            bot.tries.clear();
            let _ = api(&token, "setMyCommands", json!({"commands": [
                {"command": "projects", "description": "List your projects"},
                {"command": "use", "description": "Switch project"},
                {"command": "models", "description": "Show models"},
                {"command": "model", "description": "Switch model"},
                {"command": "status", "description": "What I'm on"},
                {"command": "help", "description": "Quick tips"},
            ]}), 15).await;
        }
        let got = api(&token, "getUpdates", json!({"timeout": 20, "limit": 10, "offset": offset, "allowed_updates": ["message"]}), 30).await;
        let updates = match got {
            Ok(v) => {
                note_error(&server, &mut last_error, None).await;
                v
            }
            Err(e) => {
                note_error(&server, &mut last_error, Some(e)).await;
                tokio::time::sleep(Duration::from_secs(10)).await;
                continue;
            }
        };
        for u in updates.as_array().into_iter().flatten() {
            offset = offset.max(u["update_id"].as_i64().unwrap_or(0) + 1);
            let c = texts::load(&home);
            let Some((from, text)) = incoming(&u["message"], &senders(&c), now()) else { continue };
            if let Some(r) = handle(&mut bot, &c, &token, from, &text, &u["message"]).await {
                say(&token, from, &r).await;
            }
        }
    }
}

async fn handle(bot: &mut Bot, c: &Value, token: &str, from: i64, text: &str, m: &Value) -> Option<String> {
    let server = &bot.server.clone();
    let allowed = senders(c).contains(&from);
    let work = &server.config.work;
    let list = texts::projects(work);
    let project = c["project"].as_str().filter(|p| list.iter().any(|l| l == p)).map(str::to_string).or_else(|| list.first().cloned());
    let (word, rest) = text.split_once(char::is_whitespace).map_or((text, ""), |(a, b)| (a, b.trim()));
    let word = word.split('@').next().unwrap_or(word);
    if word == "/start" && !rest.is_empty() && !allowed {
        let tries = bot.tries.entry(from).or_default();
        if !guess(&mut bot.missed, tries, live_code(c).as_deref(), rest) {
            return None;
        }
        let name = m["from"]["first_name"].as_str().unwrap_or_default();
        let ok = helper(&owner_live(server), "texts.paired", &json!({"id": from, "name": name, "code": rest})).await.is_ok();
        owner_live(server).tell_all("texts");
        return ok.then(|| "You're in. Text me a task, and I'll work on it in your project.".into());
    }
    if !allowed {
        return None;
    }
    let model = &mut bot.model;
    let any_model = c["all_models"].as_bool().unwrap_or(true);
    let reply = match word {
        "/help" | "/start" => "Text me a task like you'd text a teammate.\n\nPick a project with @name, like \"@site fix the footer\".\n\n/projects  Your projects\n/use NAME  Switch project\n/models    Models\n/model ID  Switch model\n/status    What I'm on".into(),
        "/status" => format!("On {} using {}.", project.as_deref().unwrap_or("no project"), model.as_deref().unwrap_or("the default model")),
        "/projects" if list.is_empty() => "There are no projects on this server yet.".into(),
        "/projects" => format!("Projects (@name or /use name):\n{}", list.iter().map(|p| format!("- {p}{}", if Some(p) == project.as_ref() { " (now)" } else { "" })).collect::<Vec<_>>().join("\n")),
        "/use" => match list.iter().find(|p| p.eq_ignore_ascii_case(rest)) {
            Some(p) => {
                let _ = helper(&owner_live(server), "texts.use", &json!({"project": p})).await;
                format!("Switched to {p}.")
            }
            None => "I didn't find that project. Send /projects to see them.".into(),
        },
        "/models" if !any_model => "Texts use the default model.".into(),
        "/models" => format!("On {}. Send /model ID to switch, or /model default.", model.as_deref().unwrap_or("the default model")),
        "/model" if !any_model => "Texts use the default model. An admin can change that in the app.".into(),
        "/model" if rest == "default" || rest.is_empty() => {
            *model = None;
            "Back on the default model.".into()
        }
        "/model" if rest.len() < 200 && !rest.starts_with('-') && !rest.chars().any(char::is_whitespace) => {
            *model = Some(rest.to_string());
            format!("Switched to {rest}.")
        }
        "/model" => "That model name is not valid.".into(),
        _ => {
            let (tagged, prompt) = match text.strip_prefix('@').and_then(|t| t.split_once(char::is_whitespace).or(Some((t, "")))) {
                Some((name, p)) if list.iter().any(|l| l == name) => (Some(name.to_string()), p.trim().to_string()),
                _ => (None, text.to_string()),
            };
            let folder = tagged.clone().or(project);
            if let Some(t) = &tagged {
                let _ = helper(&owner_live(server), "texts.use", &json!({"project": t})).await;
                if prompt.is_empty() {
                    return Some(format!("On {t} now. What do you need?"));
                }
            }
            let Some(folder) = folder else { return Some("There are no projects on this server yet.".into()) };
            let job = Job { token: token.to_string(), from, folder: work.join(&folder), prompt, model: model.clone(), c: c.clone() };
            let ahead = bot.waiting.load(Ordering::Relaxed);
            if bot.jobs.try_send(job).is_err() {
                return Some("I have too many tasks waiting. Send this again when I reply.".into());
            }
            bot.waiting.fetch_add(1, Ordering::Relaxed);
            if ahead == 0 {
                return None;
            }
            waiting_words(ahead)
        }
    };
    Some(reply)
}

pub fn mode(c: &Value) -> &'static str {
    match (files(c), commands(c)) {
        (false, _) | (_, "never") => "ask",
        (_, "checked") => "auto",
        _ => "full-access",
    }
}

async fn task(server: &Arc<Server>, c: &Value, folder: &std::path::Path, prompt: &str, model: Option<&str>) -> String {
    let mut cmd = server.config.command(&server.config.engine);
    for (k, v) in server.org.effective_provider_env() {
        cmd.env(k, v);
    }
    cmd.current_dir(folder).args(["ask", "--permission-mode", mode(c), "--system", SYSTEM, "--no-color", "--timeout", "300"]);
    if let Some(m) = model {
        cmd.args(["--model", m]);
    }
    cmd.arg("--").arg(prompt).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let out = match cmd.spawn() {
        Ok(child) => tokio::time::timeout(Duration::from_secs(900), child.wait_with_output()).await,
        Err(_) => return "The engine did not start on the server.".into(),
    };
    match out {
        Ok(Ok(o)) if !String::from_utf8_lossy(&o.stdout).trim().is_empty() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Ok(Ok(o)) => {
            let err = String::from_utf8_lossy(&o.stderr);
            let line = err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("The task ended without a reply.");
            format!("That did not work: {}", line.chars().take(300).collect::<String>())
        }
        Ok(Err(_)) => "The task stopped on the server.".into(),
        Err(_) => "That took too long, so I stopped it.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allowed_people_in_private_and_fresh() {
        let mut m = json!({"chat": {"type": "private", "id": 45}, "from": {"id": 45, "is_bot": false}, "date": 100, "text": "fix it"});
        assert_eq!(incoming(&m, &[45], 100).map(|x| x.0), Some(45));
        assert!(incoming(&m, &[46], 100).is_none());
        assert!(incoming(&m, &[45], 400).is_none());
        m["text"] = json!("/start 123456");
        assert!(incoming(&m, &[], 100).is_some());
        m["forward_origin"] = json!({});
        assert!(incoming(&m, &[45], 100).is_none());
        m.as_object_mut().unwrap().remove("forward_origin");
        m["chat"]["type"] = json!("group");
        assert!(incoming(&m, &[45], 100).is_none());
    }

    #[test]
    fn a_pairing_code_can_not_be_guessed_by_many_people() {
        let mut missed = (String::new(), 0);
        for person in 0..ALL_TRIES {
            let mut tries = person % 2;
            assert!(!guess(&mut missed, &mut tries, Some("123456"), "000000"));
        }
        let mut fresh = 0;
        assert!(!guess(&mut missed, &mut fresh, Some("123456"), "123456"));
        assert!(guess(&mut missed, &mut fresh, Some("654321"), "654321"));
        let mut tired = TRIES;
        assert!(!guess(&mut missed, &mut tired, Some("654321"), "654321"));
        assert!(!guess(&mut missed, &mut fresh, None, ""));
    }

    #[test]
    fn one_poller_per_bot() {
        let home = std::env::temp_dir().join(format!("vouy-bot-lock-{}", std::process::id()));
        let first = lock_for(&home, "1:abc").unwrap();
        assert_eq!(lock_for(&home, "1:abc").unwrap_err(), BUSY);
        assert!(lock_for(&home, "2:def").is_ok());
        drop(first);
        assert!(lock_for(&home, "1:abc").is_ok());
        assert_eq!(waiting_words(2), "Got it. I'll start once the 2 tasks before it are done.");
    }

    #[test]
    fn long_replies_are_split_and_modes_follow_the_choices() {
        let long = (0..800).map(|i| format!("line {i} of the answer")).collect::<Vec<_>>().join("\n");
        let parts = chunks(&long);
        assert!(parts.len() > 2 && parts.iter().all(|p| p.chars().count() <= LIMIT));
        assert_eq!(chunks(&"x".repeat(9000)).len(), 3);
        assert_eq!(mode(&json!({"commands": "always", "files": false})), "ask");
        assert_eq!(mode(&json!({"commands": "checked"})), "auto");
        assert_eq!(mode(&json!({"allow_all": true})), "full-access");
        assert_eq!(mode(&json!({})), "ask");
    }
}
