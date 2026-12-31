use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::time::{Duration, timeout};

use crate::hub::Hub;
use crate::{Server, WsIdentity};

mod accounts;
mod accounts_signin;
mod accounts_store;
pub mod commands;
mod crew;
mod files;
mod flock;
mod git;
mod imports;
mod knows;
mod machine;
mod news;
pub mod pet;
mod prefs;
mod push;
mod push_seal;
pub mod sessions;
mod screen;
mod sims;
mod sites;
mod studio;
mod team;
mod texts;
mod texts_bot;
mod tides;
pub mod tools;
mod usage;

pub use git::undo::{mark_begin, mark_end};
pub use machine::{here, said};
pub use tides::tick as tides_tick;

#[derive(Debug)]
struct Held(std::fs::File);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
pub use sites::tunnel;
pub use screen::cli as screen_cli;

pub type Answer = Result<Value, String>;

const LONGEST: Duration = Duration::from_secs(180);

pub struct Place {
    pub home: PathBuf,
    pub work: PathBuf,
}

pub struct Live {
    pub server: Arc<Server>,
    pub hub: Arc<Hub>,
    pub who: WsIdentity,
}

type Area = fn(&Place, &str, &Value) -> Answer;

const AREAS: [(&str, Area); 12] = [
    ("accounts", accounts::answer),
    ("crew", crew::answer),
    ("files", files::answer),
    ("git", git::answer),
    ("imports", imports::answer),
    ("knows", knows::answer),
    ("prefs", prefs::answer),
    ("sessions", sessions::answer),
    ("studio", studio::answer),
    ("texts", texts::answer),
    ("tides", tides::answer),
    ("usage", usage::answer),
];

pub fn unknown() -> String {
    "This server is older or newer than your app. Update both.".into()
}

pub async fn live(at: &Live, op: &str, ask: &Value) -> Answer {
    let Some((area, verb)) = op.split_once('.') else { return Err(unknown()) };
    if let Some(off) = team::turned_off(at, area) {
        return Err(off);
    }
    let got = route(at, area, verb, op, ask).await;
    if got.is_ok() {
        news::changed(at, op, ask, got.as_ref().unwrap_or(&Value::Null));
    }
    got
}

const INSIDE: &[&str] = &[
    "accounts.row", "accounts.save_signin", "crew.post", "crew.prompt", "crew.reply", "crew.task_next", "crew.task_done",
    "crew.task_halt", "crew.task_resume", "git.describe", "knows.expand", "git.mark_begin", "git.mark_end", "git.told", "git.turns",
    "sessions.forget", "sessions.wipe", "texts.paired", "texts.bot_error", "tides.begin", "tides.due", "tides.finish", "tides.settle", "tides.touch",
];

async fn route(at: &Live, area: &str, verb: &str, op: &str, ask: &Value) -> Answer {
    match area {
        _ if INSIDE.contains(&op) => Err(unknown()),
        "flock" => flock::live(at, verb, ask).await,
        "knows" => knows::live(at, verb, ask).await,
        "machine" => machine::live(at, verb, ask).await,
        "prefs" => prefs::live(at, verb, ask).await,
        "pet" => pet::live(at, verb, ask).await,
        "usage" => usage::live(at, verb, ask).await,
        "push" => push::live(at, verb, ask).await,
        "accounts" => accounts::live(at, verb, ask).await,
        "imports" => imports::live(at, verb, ask).await,
        "texts" => texts::live(at, verb, ask).await,
        "sims" => sims::live(at, verb, ask).await,
        "screen" => screen::live(at, verb, ask).await,
        "sites" => sites::live(at, verb, ask).await,
        "team" => team::live(at, verb, ask).await,
        "sessions" => sessions::live(at, verb, ask).await,
        "files" if verb == "upload" => files::upload::live(at, ask).await,
        "crew" if crew::LIVE.contains(&verb) => crew::live(at, verb, ask).await,
        "tides" if tides::LIVE.contains(&verb) => tides::live(at, verb, ask).await,
        "git" if git::LIVE.contains(&verb) => git::live(at, verb, ask).await,
        _ if AREAS.iter().any(|(n, _)| *n == area) => helper(at, op, ask).await,
        _ => Err(unknown()),
    }
}

pub async fn helper(at: &Live, op: &str, ask: &Value) -> Answer {
    helper_on(&at.server, op, ask).await
}

pub async fn helper_on(server: &Server, op: &str, ask: &Value) -> Answer {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = server.config.command(&me);
    c.args(["phone", op]).env("VOUY_WORK", &server.config.work).env_remove("VOUY_OWNER").kill_on_drop(true);
    c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let line = ask.to_string();
    let run = async move {
        let _ = stdin.write_all(line.as_bytes()).await;
        drop(stdin);
        child.wait_with_output().await.map_err(|e| e.to_string())
    };
    let out = timeout(LONGEST, run).await.map_err(|_| "This took too long.".to_string())??;
    let got: Value = serde_json::from_slice(&out.stdout).map_err(|_| "Something went wrong on the server.".to_string())?;
    match got["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok(got["ok"].clone()),
    }
}

pub fn child(op: &str) {
    if let Some(name) = op.strip_prefix("tool.") {
        return tools::child_main(name);
    }
    let mut line = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut line);
    let ask: Value = serde_json::from_str(&line).unwrap_or_default();
    let place = Place {
        home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(),
        work: std::env::var_os("VOUY_WORK").map(PathBuf::from).unwrap_or_default(),
    };
    let (area, verb) = op.split_once('.').unwrap_or((op, ""));
    let answer = AREAS.iter().find(|(n, _)| *n == area).map_or_else(|| Err(unknown()), |(_, f)| f(&place, verb, &ask));
    println!("{}", match answer {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    });
}

impl Live {
    pub fn tell(&self, area: &str) {
        self.hub.tell(&self.who, json!({"news": area}));
    }
}

pub use accounts_signin::copilot_token;
pub use accounts_store::print_key as provider_key;
pub use prefs::hello;
pub use knows::memory::{for_owner as remembered_by, for_task as remembered};

pub fn told_caps(words: &str) -> Value {
    let mut caps = json!({"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false});
    if !words.is_empty() {
        caps["libvouy"] = json!({"instructions": words, "tools": []});
    }
    caps
}

pub fn background(server: &Arc<Server>) {
    screen::forget(&server.config.data);
    tokio::spawn(texts_bot::run(server.clone()));
    tokio::spawn(push::watch(server.clone(), server.hub.news()));
    tokio::spawn(machine::daily());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_only_the_server_sends_is_written_down_and_kept_from_phones() {
        let doc = include_str!("../../../docs/phone-api.md");
        let part = doc.split("## Ops only the server sends").nth(1).unwrap().split("\n## ").next().unwrap();
        for op in INSIDE {
            assert!(part.contains(&format!("`{op}`")), "{op}");
            assert!(!op.split_once('.').is_some_and(|(a, v)| (a == "crew" && crew::LIVE.contains(&v)) || (a == "tides" && tides::LIVE.contains(&v))), "{op}");
        }
        assert_eq!(part.matches("`").count() / 2, INSIDE.len());
    }
}
