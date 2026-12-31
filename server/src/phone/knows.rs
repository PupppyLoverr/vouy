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

const READS: &[&str] = &["memory", "skills", "skill", "helpers", "helper", "rules", "rule", "hooks", "hook_script", "connectors", "connector_test", "commands"];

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
    if done.is_ok() && !READS.contains(&verb) {
        at.tell("knows");
    }
    done
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "memory" | "memory_add" | "memory_edit" | "memory_set" | "memory_delete" | "memory_all" => memory::answer(at, verb, ask),
        "hooks" | "hook_script" | "hook_trust" | "hook_keep_off" | "hook_set" | "hooks_on" => hooks::answer(at, verb, ask),
        "connectors" | "connector_add" | "connector_test" | "connector_set" | "connector_ask" | "connector_remove" => mcp::answer(at, verb, ask),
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
    locked(&dir, lock, || {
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

pub fn run(mut c: Command) -> Result<String, String> {
    let out = c.output().map_err(|_| "The Vouy engine can't be started on this server.".to_string())?;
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
    std::fs::rename(path, bin.join(format!("{name}.{stamp}"))).map_err(|e| e.to_string())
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
    }
}
