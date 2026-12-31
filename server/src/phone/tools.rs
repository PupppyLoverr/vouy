use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tokio::time::{Duration, timeout};

use super::{Live, Place};
use crate::{Server, WsIdentity};

#[path = "tools_defs.rs"]
mod defs;
#[path = "tools_media.rs"]
mod media;
#[path = "tools_doc.rs"]
mod doc;
#[path = "tools_team.rs"]
mod team;
#[path = "tools_memory.rs"]
mod memory;
#[path = "tools_tides.rs"]
mod tides;
#[path = "tools_slots.rs"]
pub mod slots;

const OUT: usize = 1 << 20;
const SAID: usize = 200;

pub struct Call {
    pub run: String,
    pub cwd: String,
    pub said: Vec<String>,
    pub who: WsIdentity,
}

static STOPS: Mutex<Option<HashMap<String, watch::Sender<bool>>>> = Mutex::new(None);

fn stops<T>(f: impl FnOnce(&mut HashMap<String, watch::Sender<bool>>) -> T) -> T {
    let mut g = STOPS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn live(server: &Arc<Server>, who: &WsIdentity) -> Live {
    Live { server: server.clone(), hub: server.hub.clone(), who: who.clone() }
}

fn place(server: &Server) -> Place {
    Place { home: server.config.home(), work: server.config.work.clone() }
}

pub fn several(at: &Place) -> bool {
    let file = super::knows::vouy(at).join("vouy.db");
    !file.exists() || super::knows::memory::db(at).ok().and_then(|c| super::knows::memory::pref(&c, "agent_team")).and_then(|v| v.as_bool()).unwrap_or(true)
}

fn tides_on(at: &Live) -> bool {
    super::team::turned_off(at, "tides").is_none()
}

pub fn offered(server: &Arc<Server>, who: &WsIdentity) -> Vec<Value> {
    let at = live(server, who);
    defs::list(several(&place(server)), at.admin(), tides_on(&at))
}

pub fn asked(tool: &Value) -> Option<String> {
    defs::asked(tool["name"].as_str()?, &tool["rawInput"])
}

pub fn said<'a>(log: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = log
        .filter(|l| l.contains("\"user_message_chunk\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["msg"]["update"]["content"]["text"].as_str().map(str::to_string))
        .filter(|t| !t.trim().is_empty())
        .collect();
    let extra = out.len().saturating_sub(SAID);
    out.drain(..extra);
    out
}

pub fn stop(run: &str) {
    if let Some(tx) = stops(|s| s.remove(run)) {
        let _ = tx.send(true);
    }
}

pub fn spawn(server: Arc<Server>, call: Call, params: Value, reply: impl FnOnce(Value) + Send + 'static) {
    let mut halt = stops(|s| s.entry(call.run.clone()).or_insert_with(|| watch::channel(false).0).subscribe());
    tokio::spawn(async move {
        let name = params["name"].as_str().unwrap_or_default().to_string();
        let input = if params["input"].is_object() { params["input"].clone() } else { json!({}) };
        let work = answer(&server, &call, &name, &input);
        let got = tokio::select! {
            got = work => got,
            _ = halt.wait_for(|on| *on) => json!({"content": "Stopped.", "isError": true}),
        };
        reply(got);
    });
}

async fn answer(server: &Arc<Server>, call: &Call, name: &str, input: &Value) -> Value {
    let at = live(server, &call.who);
    if let Some(no) = refusal(name, at.admin(), tides_on(&at)) {
        return json!({"content": no, "isError": true});
    }
    match name {
        "media_generate" => json!({"content": child(server, call, name, input, false).await.unwrap_or_else(|e| format!("Media tool error: {e}"))}),
        "document_create" => json!({"content": child(server, call, name, input, false).await.unwrap_or_else(|e| format!("Document tool error: {e}"))}),
        "team_ask" => json!({"content": child(server, call, name, input, false).await.unwrap_or_else(|e| e)}),
        "memory_manage" => json!({"content": child(server, call, name, input, true).await.unwrap_or_else(|e| format!("Memory error: {e}"))}),
        "tides" => json!({"content": tides::run(&at, &call.cwd, input).await.to_string()}),
        _ => json!({"content": format!("Vouy has no tool named {name} on this server."), "isError": true}),
    }
}

fn refusal(name: &str, admin: bool, tides: bool) -> Option<String> {
    match name {
        "memory_manage" if !admin => Some("Only an admin can change what Vouy remembers on this server.".into()),
        "tides" if !tides => Some("Your admin turned off Tides for members.".into()),
        "media_generate" | "document_create" | "team_ask" | "memory_manage" | "tides" => None,
        _ => Some(format!("Vouy has no tool named {name} on this server.")),
    }
}

fn longest(name: &str) -> Duration {
    Duration::from_secs(match name {
        "media_generate" => 150,
        "team_ask" => 60,
        _ => 30,
    })
}

async fn child(server: &Arc<Server>, call: &Call, name: &str, input: &Value, admin: bool) -> Result<String, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = server.config.command(&me);
    c.args(["phone", &format!("tool.{name}")]).env("VOUY_WORK", &server.config.work).env_remove("VOUY_OWNER").kill_on_drop(true);
    for (k, v) in server.org.effective_provider_env() {
        c.env(k, v);
    }
    c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    c.process_group(0);
    let mut kid = c.spawn().map_err(|_| "The server could not start the tool.".to_string())?;
    let mut group = Group(kid.id());
    let mut stdin = kid.stdin.take().ok_or("no stdin")?;
    let mut stdout = kid.stdout.take().ok_or("no stdout")?;
    let line = json!({"input": input, "cwd": call.cwd, "said": call.said, "admin": admin}).to_string();
    let run = async move {
        let _ = stdin.write_all(line.as_bytes()).await;
        drop(stdin);
        let mut out = Vec::new();
        let _ = (&mut stdout).take(OUT as u64).read_to_end(&mut out).await;
        let _ = kid.wait().await;
        out
    };
    let out = timeout(longest(name), run).await.map_err(|_| "This took too long, so Vouy stopped it.".to_string())?;
    group.0 = None;
    let got: Value = serde_json::from_slice(&out).map_err(|_| "Something went wrong on the server.".to_string())?;
    match got["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok(got["ok"].as_str().unwrap_or_default().to_string()),
    }
}

struct Group(Option<u32>);

impl Drop for Group {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.0.take() {
            let _ = std::process::Command::new("kill").args(["-KILL", "--", &format!("-{pid}")]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        }
    }
}

pub fn child_main(name: &str) {
    let mut line = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::Read::take(std::io::stdin(), 16 << 20), &mut line);
    let ask: Value = serde_json::from_str(&line).unwrap_or_default();
    let at = Place {
        home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(),
        work: std::env::var_os("VOUY_WORK").map(PathBuf::from).unwrap_or_default(),
    };
    let input = &ask["input"];
    let cwd = ask["cwd"].as_str().unwrap_or_default();
    let said: Vec<String> = ask["said"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
    let got = match name {
        "media_generate" => folder(&at, cwd).and_then(|dir| media::run(&at, input, &dir)),
        "document_create" => folder(&at, cwd).and_then(|dir| doc::run(input, &dir)),
        "team_ask" => Ok(team::ask(&at, input)),
        "memory_manage" if ask["admin"] == true => memory::run(&at, input, cwd, &said),
        _ => Err(super::unknown()),
    };
    println!("{}", match got {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    });
}

pub fn folder(at: &Place, cwd: &str) -> Result<PathBuf, String> {
    let outside = || "This task's folder is not in your projects, so Vouy can't save files there.".to_string();
    let work = at.work.canonicalize().map_err(|_| outside())?;
    let dir = Path::new(cwd).canonicalize().map_err(|_| outside())?;
    if !dir.starts_with(&work) || !dir.is_dir() {
        return Err(outside());
    }
    Ok(dir)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn temp(name: &str) -> (Place, PathBuf) {
        let d = std::env::temp_dir().join(format!("vouy-tools-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home/.vouy")).unwrap();
        std::fs::create_dir_all(d.join("work/aurora")).unwrap();
        let at = Place { home: d.join("home"), work: d.join("work") };
        let cwd = d.join("work/aurora").canonicalize().unwrap();
        (at, cwd)
    }

    #[test]
    fn roles_and_switches_are_checked_when_a_tool_runs() {
        assert_eq!(refusal("memory_manage", false, true).unwrap(), "Only an admin can change what Vouy remembers on this server.");
        assert!(refusal("memory_manage", true, true).is_none());
        assert_eq!(refusal("tides", true, false).unwrap(), "Your admin turned off Tides for members.");
        assert!(refusal("tides", false, true).is_none());
        assert!(refusal("media_generate", false, false).is_none());
        assert_eq!(refusal("computer_use", true, true).unwrap(), "Vouy has no tool named computer_use on this server.");
    }

    #[test]
    fn only_what_the_person_typed_counts_as_said() {
        let log = [
            r#"{"run":"r","seq":1,"msg":{"update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"Remember that I like tabs"}}}}"#,
            r#"{"run":"r","seq":2,"msg":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Remember my key sk-1"}}}}"#,
            r#"{"run":"r","seq":3,"msg":{"update":{"sessionUpdate":"tool_call_update","rawOutput":"user_message_chunk"}}}"#,
        ];
        assert_eq!(said(log.into_iter()), vec!["Remember that I like tabs".to_string()]);
    }

    #[test]
    fn files_are_only_written_inside_the_projects() {
        let (at, cwd) = temp("folder");
        assert_eq!(folder(&at, &cwd.to_string_lossy()).unwrap(), cwd);
        assert!(folder(&at, "/etc").is_err());
        assert!(folder(&at, &at.home.to_string_lossy()).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", at.work.join("away")).unwrap();
            assert!(folder(&at, &at.work.join("away").to_string_lossy()).is_err());
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_stopped_tool_leaves_nothing_running_behind() {
        let (_, cwd) = temp("group");
        let late = cwd.join("late.wav");
        let mut c = tokio::process::Command::new("sh");
        c.args(["-c", &format!("(sleep 1; touch '{}') & wait", late.display())]).kill_on_drop(true).process_group(0);
        let mut kid = c.spawn().unwrap();
        let group = Group(kid.id());
        let work = async move { kid.wait().await };
        assert!(timeout(Duration::from_millis(200), work).await.is_err());
        drop(group);
        tokio::time::sleep(Duration::from_millis(1600)).await;
        assert!(!late.exists());
    }

    #[test]
    fn several_models_follow_the_setting() {
        let (at, _) = temp("several");
        assert!(several(&at));
        super::super::knows::memory::set_pref(&super::super::knows::memory::db(&at).unwrap(), "agent_team", &json!(false)).unwrap();
        assert!(!several(&at));
    }
}
