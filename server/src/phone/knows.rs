use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::{Answer, Live, Place, helper, unknown};
use crate::WsIdentity;

#[path = "knows_hooks.rs"]
mod hooks;
#[path = "knows_mcp.rs"]
mod mcp;
#[path = "knows_memory.rs"]
pub mod memory;
#[path = "knows_skills.rs"]
mod skills;

pub const MB: u64 = 1 << 20;
pub const ROWS: usize = 500;

const READS: &[&str] = &["memory", "skills", "skill", "helpers", "helper", "rules", "rule", "hooks", "hook_script", "connectors", "catalogue", "connector_test", "commands"];

pub fn admin(who: &WsIdentity) -> bool {
    match who {
        WsIdentity::GateKey(_) => true,
        WsIdentity::OrgUser(u) => u.role == "admin",
    }
}

pub fn only_admin() -> String {
    "Only an admin can change this.".into()
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    if verb.starts_with("memory") && !admin(&at.who) {
        return Err("Only an admin can see what Vouy remembers on this server.".into());
    }
    if !READS.contains(&verb) && !admin(&at.who) {
        return Err(only_admin());
    }
    let done = match verb {
        "connect" | "login" | "login_finish" => mcp::live(at, verb, ask).await,
        _ => helper(at, &format!("knows.{verb}"), ask).await,
    };
    let done = match (verb, done) {
        ("helpers", Ok(mut v)) => {
            let busy = busy(at).await;
            for item in v["items"].as_array_mut().into_iter().flatten() {
                let name = item["name"].as_str().unwrap_or_default().to_string();
                item["working"] = busy.iter().find(|(n, _)| *n == name).map_or(Value::Null, |(_, p)| json!(p));
            }
            Ok(v)
        }
        (_, d) => d,
    };
    if done.is_ok() && !READS.contains(&verb) {
        at.tell("knows");
    }
    done
}

async fn busy(at: &Live) -> Vec<(String, String)> {
    let asks = at.hub.peek(&at.who).into_iter().filter_map(|(row, _, _, _)| {
        let (run, cwd) = (row["run"].as_str()?.to_string(), row["cwd"].as_str()?.to_string());
        let project = cwd.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
        Some(async move {
            let ask = at.hub.call(&run, &at.who, "_vouy/subagent", json!({"action": "list"}));
            let got = match tokio::time::timeout(Duration::from_secs(2), ask).await {
                Ok(Ok(got)) => got,
                _ => return vec![],
            };
            got["agents"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|a| matches!(a["state"].as_str(), Some("working" | "awaiting_approval" | "awaiting_answer")))
                .filter_map(|a| a["name"].as_str().filter(|n| !n.is_empty()).map(|n| (n.to_string(), project.clone())))
                .collect::<Vec<_>>()
        })
    });
    futures_util::future::join_all(asks).await.into_iter().flatten().collect()
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "memory" | "memory_add" | "memory_edit" | "memory_set" | "memory_delete" | "memory_all" => memory::answer(at, verb, ask),
        "hooks" | "hook_add" | "hook_script" | "hook_trust" | "hook_keep_off" | "hook_set" | "hooks_on" => hooks::answer(at, verb, ask),
        "connectors" | "catalogue" | "connector_add" | "connector_test" | "connector_set" | "connector_ask" | "connector_remove" => mcp::answer(at, verb, ask),
        _ => skills::answer(at, verb, ask).unwrap_or_else(|| Err(unknown())),
    }
}

pub fn vouy(at: &Place) -> PathBuf {
    std::env::var_os("VOUY_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| at.home.join(".vouy"))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn text<'a>(ask: &'a Value, k: &str) -> &'a str {
    ask[k].as_str().unwrap_or_default().trim()
}

fn no_project() -> String {
    "There is no such project on this server.".into()
}

pub fn project(at: &Place, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.len() > 255 || name.starts_with(['.', '-']) || name.contains(['/', '\\', '\0']) {
        return Err(no_project());
    }
    let work = at.work.canonicalize().map_err(|_| no_project())?;
    let dir = work.join(name).canonicalize().map_err(|_| no_project())?;
    if dir.parent() != Some(work.as_path()) || !dir.is_dir() {
        return Err(no_project());
    }
    Ok(dir)
}

pub fn projects(at: &Place) -> Vec<(String, PathBuf)> {
    let mut all: Vec<(String, PathBuf)> = std::fs::read_dir(&at.work).into_iter().flatten().flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            project(at, &name).ok().map(|p| (name, p))
        })
        .collect();
    all.sort();
    all.truncate(ROWS);
    all
}

pub fn within(path: &Path, base: &Path) -> bool {
    let Ok(base) = base.canonicalize() else { return false };
    match path.canonicalize() {
        Ok(real) => real.starts_with(&base),
        Err(_) => std::fs::symlink_metadata(path).is_err() && path.parent().and_then(|p| p.canonicalize().ok()).is_some_and(|p| p.starts_with(&base)),
    }
}

pub fn server_name() -> Option<String> {
    let container = |h: &str| matches!(h.len(), 12 | 64) && h.bytes().all(|b| b.is_ascii_hexdigit());
    crate::env("VOUY_NAME")
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty() && !container(h) && h != "localhost"))
        .map(|n| n.chars().filter(|c| !c.is_control()).take(60).collect())
}

pub fn project_of(at: &Place, path: &str) -> Option<String> {
    let work = at.work.canonicalize().ok()?;
    let rest = Path::new(path).strip_prefix(&work).or_else(|_| Path::new(path).strip_prefix(&at.work)).ok()?;
    rest.components().next().and_then(|c| c.as_os_str().to_str()).map(str::to_string)
}

pub fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

pub fn read_text(path: &Path) -> Result<(String, bool), String> {
    let mut f = File::open(path).map_err(|_| "That file can't be read.".to_string())?;
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(&mut f, MB), &mut raw).map_err(|e| e.to_string())?;
    let cut = f.metadata().is_ok_and(|m| m.len() > MB);
    Ok((String::from_utf8_lossy(&raw).into_owned(), cut))
}

pub fn lines(text: &str) -> usize {
    text.lines().count()
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("That place can't be written.")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        let mode = std::fs::metadata(path).map(|m| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o777).unwrap_or(0o600);
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, mode);
    }
    let wrote = open.open(&tmp).and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()));
    if let Err(e) = wrote.and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Couldn't save {name}: {e}"));
    }
    Ok(())
}

pub fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    text.push('\n');
    write_atomic(path, text.as_bytes())
}

pub fn locked<T>(dir: &Path, lock: &str, job: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let file = open.open(dir.join(lock)).map_err(|e| e.to_string())?;
    let until = Instant::now() + Duration::from_secs(3);
    while file.try_lock().is_err() {
        if Instant::now() > until {
            return Err("Vouy is changing these settings right now. Try again in a moment.".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let done = job();
    let _ = file.unlock();
    done
}

pub fn edit_json(path: &Path, lock: &str, change: impl FnOnce(&mut Value) -> Result<(), String>) -> Result<(), String> {
    let dir = path.parent().ok_or("That place can't be written.")?.to_path_buf();
    edit_json_in(path, &dir, lock, change)
}

pub fn edit_json_in(path: &Path, dir: &Path, lock: &str, change: impl FnOnce(&mut Value) -> Result<(), String>) -> Result<(), String> {
    locked(dir, lock, || {
        let mut v = match std::fs::read_to_string(path) {
            Ok(t) => serde_json::from_str(&t).map_err(|_| format!("{} can't be read, so it was left as it is.", path.file_name().and_then(|n| n.to_str()).unwrap_or("A settings file")))?,
            Err(_) => json!({}),
        };
        if !v.is_object() {
            return Err("A settings file has an unexpected shape, so it was left as it is.".into());
        }
        change(&mut v)?;
        write_json(path, &v)
    })
}

pub fn engine(at: &Place, cwd: &Path) -> Command {
    let program = std::env::var_os("VOUY_ENGINE").filter(|v| !v.is_empty()).unwrap_or_else(|| "vouy".into());
    let mut c = Command::new(program);
    c.current_dir(if cwd.as_os_str().is_empty() { &at.work } else { cwd }).stdin(Stdio::null()).env("NO_COLOR", "1");
    c
}

pub fn output_within(mut c: Command, limit: Duration) -> Result<Option<std::process::Output>, std::io::Error> {
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn()?;
    let pipe = |r: Option<Box<dyn std::io::Read + Send>>| std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = r {
            let _ = std::io::Read::read_to_end(&mut std::io::Read::take(&mut r, 8 * MB), &mut buf);
        }
        buf
    });
    let out = pipe(child.stdout.take().map(|r| Box::new(r) as Box<dyn std::io::Read + Send>));
    let err = pipe(child.stderr.take().map(|r| Box::new(r) as Box<dyn std::io::Read + Send>));
    let until = Instant::now() + limit;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let drained = Instant::now() + Duration::from_secs(2);
    while !(out.is_finished() && err.is_finished()) && Instant::now() < drained {
        std::thread::sleep(Duration::from_millis(5));
    }
    let take = |h: std::thread::JoinHandle<Vec<u8>>| if h.is_finished() { h.join().unwrap_or_default() } else { Vec::new() };
    Ok(Some(std::process::Output { status, stdout: take(out), stderr: take(err) }))
}

pub fn run(c: Command) -> Result<String, String> {
    let out = output_within(c, Duration::from_secs(90))
        .map_err(|_| "The Vouy engine can't be started on this server.".to_string())?
        .ok_or_else(|| "The Vouy engine took too long to answer.".to_string())?;
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(said);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().chain(said.lines()).map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("usage:")).last().unwrap_or("That didn't work.");
    Err(plain_line(line))
}

pub fn plain_line(line: &str) -> String {
    let line = line.trim().trim_start_matches("vouy:").trim();
    let mut s: String = line.chars().filter(|c| !c.is_control()).take(300).collect();
    if !s.ends_with(['.', '?']) {
        s.push('.');
    }
    s
}

pub fn words(name: &str) -> String {
    let spaced: String = name.chars().map(|c| if matches!(c, '-' | '_') { ' ' } else { c }).collect();
    let mut chars = spaced.trim().chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

pub fn trash(at: &Place, path: &Path) -> Result<(), String> {
    let bin = vouy(at).join("trash");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("item");
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    std::fs::rename(path, bin.join(format!("{name}.{stamp}"))).map_err(|_| format!("{name} couldn't be moved to Vouy's trash, so it was left where it is."))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn place(name: &str) -> Place {
        let root = std::env::temp_dir().join(format!("vouy-knows-{name}-{}-{}", std::process::id(), now()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/.vouy")).unwrap();
        std::fs::create_dir_all(root.join("work/aurora")).unwrap();
        std::fs::create_dir_all(root.join("work/umbrella")).unwrap();
        Place { home: root.join("home"), work: root.join("work") }
    }

    #[test]
    fn a_project_is_a_folder_in_the_work_folder_and_nothing_else() {
        let at = place("project");
        assert!(project(&at, "aurora").is_ok());
        for bad in ["", "..", ".", "-x", "aurora/..", "../home", "nope", ".hidden"] {
            assert!(project(&at, bad).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(at.home.clone(), at.work.join("sneaky")).unwrap();
            assert!(project(&at, "sneaky").is_err());
        }
        let names: Vec<String> = projects(&at).into_iter().map(|p| p.0).collect();
        assert_eq!(names, vec!["aurora", "umbrella"]);
        let inside = at.work.join("aurora/src").to_string_lossy().to_string();
        assert_eq!(project_of(&at, &inside).as_deref(), Some("aurora"));
        assert_eq!(project_of(&at, "/elsewhere/x"), None);
    }

    #[test]
    fn a_json_edit_keeps_what_it_does_not_know() {
        let at = place("json");
        let path = vouy(&at).join("settings.json");
        std::fs::write(&path, r#"{"theme":"dark","odd":{"x":1}}"#).unwrap();
        edit_json(&path, "settings.lock", |v| {
            v["effort"] = json!("high");
            Ok(())
        })
        .unwrap();
        let v = read_json(&path);
        assert_eq!((v["theme"].as_str(), v["odd"]["x"].as_i64(), v["effort"].as_str()), (Some("dark"), Some(1), Some("high")));
        std::fs::write(&path, "{broken").unwrap();
        assert!(edit_json(&path, "settings.lock", |_| Ok(())).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{broken");
        assert_eq!(words("release-notes"), "Release notes");
        assert_eq!(plain_line("vouy: no such server"), "no such server.");
        let mut slow = Command::new("sh");
        slow.args(["-c", "echo hi; sleep 5"]);
        let t = Instant::now();
        assert!(output_within(slow, Duration::from_millis(200)).unwrap().is_none() && t.elapsed() < Duration::from_secs(3));
        let mut quick = Command::new("sh");
        quick.args(["-c", "echo hi; (sleep 9 &) ; exit 3"]);
        let t = Instant::now();
        let o = output_within(quick, Duration::from_secs(5)).unwrap().unwrap();
        assert!(o.status.code() == Some(3) && t.elapsed() < Duration::from_secs(4));
    }
}
