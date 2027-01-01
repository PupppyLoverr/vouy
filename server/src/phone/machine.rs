use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::time::timeout;

use super::knows::{now, only_admin};
use super::{Answer, Live, unknown};
use crate::org::OrgBroadcast;
use crate::{Server, WsIdentity};

#[path = "machine_programs.rs"]
mod programs;
pub use programs::{clean, said};

const CDN: &str = "https://vo.uy/agents/files";

struct Seen {
    count: usize,
    last: u64,
    name: String,
    kind: &'static str,
}

static ONLINE: LazyLock<Mutex<HashMap<String, Seen>>> = LazyLock::new(Mutex::default);
static LATEST: LazyLock<Mutex<Option<(Instant, Option<String>)>>> = LazyLock::new(Mutex::default);
static ENGINE: LazyLock<Mutex<Option<(Instant, String)>>> = LazyLock::new(Mutex::default);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn key(who: &WsIdentity) -> String {
    match who {
        WsIdentity::GateKey(k) => crate::gate::hash(k.as_bytes()),
        WsIdentity::OrgUser(u) => format!("member:{}", u.id),
    }
}

pub struct Here(String);

pub fn here(server: &Server, who: &WsIdentity, action: &str) -> Here {
    let id = key(who);
    let name = match who {
        WsIdentity::GateKey(k) => server.gate.device_name(k).unwrap_or_default(),
        WsIdentity::OrgUser(u) => u.email.clone(),
    };
    let kind = match (who, action) {
        (WsIdentity::OrgUser(_), _) => "member",
        (_, "engine") => "computer",
        _ => kind_of(&name),
    };
    let mut all = lock(&ONLINE);
    let seen = all.entry(id.clone()).or_insert(Seen { count: 0, last: 0, name: String::new(), kind });
    seen.count += 1;
    seen.last = now();
    seen.name = name;
    if seen.kind != "computer" {
        seen.kind = kind;
    }
    Here(id)
}

impl Drop for Here {
    fn drop(&mut self) {
        if let Some(s) = lock(&ONLINE).get_mut(&self.0) {
            s.count = s.count.saturating_sub(1);
            s.last = now();
        }
    }
}

fn kind_of(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["iphone", "ipad", "android", "phone", "pixel", "galaxy", "tablet"].iter().any(|w| n.contains(w)) { "phone" } else { "computer" }
}

fn short(file: &Path) -> String {
    file.file_name().and_then(|n| n.to_str()).unwrap_or_default().chars().take(12).collect()
}

fn since(file: &Path) -> Option<u64> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    v["since"].as_u64()
}

fn devices(at: &Live) -> Vec<Value> {
    let me = key(&at.who);
    let boss = at.admin();
    let online = lock(&ONLINE);
    let mut out = Vec::new();
    if boss {
        for (file, name) in at.server.gate.devices() {
            let id = file.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            let seen = online.get(&id);
            out.push(json!({
                "id": short(&file), "name": name, "kind": seen.map_or_else(|| kind_of(&name), |s| s.kind), "since": since(&file),
                "online": seen.is_some_and(|s| s.count > 0), "last": seen.map(|s| s.last), "me": id == me, "can_remove": true,
            }));
        }
    }
    for (id, s) in online.iter().filter(|(id, _)| id.starts_with("member:") && (boss || **id == me)) {
        out.push(json!({"id": id, "name": s.name, "kind": "member", "since": null, "online": s.count > 0, "last": s.last, "me": *id == me, "can_remove": false}));
    }
    out
}

fn name(server: &Server) -> String {
    let worded = |h: &&String| h.chars().any(|c| c.is_ascii_alphabetic()) && !h.starts_with('[') && *h != "localhost";
    super::knows::server_name()
        .or_else(|| server.config.host.as_ref().filter(worded).map(|h| h.split(':').next().unwrap_or_default().to_string()))
        .unwrap_or_else(|| "Vouy server".into())
}

fn address(server: &Server) -> String {
    let c = &server.config;
    match &c.host {
        Some(h) if c.proxied => h.clone(),
        Some(h) if (h.starts_with('[') && h.ends_with(']')) || !h.contains(':') => format!("{h}:{}", c.port()),
        Some(h) => h.clone(),
        None => c.listen.clone(),
    }
}

fn engine_path(server: &Server) -> Option<PathBuf> {
    let e = &server.config.engine;
    if e.components().count() > 1 {
        return e.canonicalize().ok();
    }
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(e)).find(|p| p.is_file()).and_then(|p| p.canonicalize().ok())
}

async fn engine_version(server: &Server) -> String {
    if let Some((t, v)) = lock(&ENGINE).as_ref().filter(|(t, _)| t.elapsed() < Duration::from_secs(60)) {
        let _ = t;
        return v.clone();
    }
    let mut c = server.config.command(&server.config.engine);
    c.arg("--version").kill_on_drop(true);
    let got = timeout(Duration::from_secs(10), c.output()).await.ok().and_then(Result::ok);
    let v = got.map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_start_matches("vouy").trim().trim_start_matches('v').to_string()).filter(|v| !v.is_empty() && v.len() < 40).unwrap_or_default();
    *lock(&ENGINE) = Some((Instant::now(), v.clone()));
    v
}

fn base() -> String {
    crate::env("VOUY_TEST_UPGRADE_BASE_URL").filter(|u| u.starts_with("http://127.0.0.1:") || u.starts_with("http://localhost:")).unwrap_or_else(|| CDN.into())
}

const DAY: Duration = Duration::from_secs(24 * 3600);
const AGAIN: Duration = Duration::from_secs(600);

static CHECKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn due(last: Option<(Instant, bool)>, asked: bool) -> bool {
    last.is_none_or(|(t, known)| t.elapsed() >= DAY || (asked && (!known || t.elapsed() >= AGAIN)))
}

async fn fetch() -> Option<String> {
    let mut c = tokio::process::Command::new("curl");
    c.args(["-fsSL", "--max-time", "5", "--max-filesize", "128"]).arg(format!("{}/latest.txt", base()));
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    let got = timeout(Duration::from_secs(8), c.output()).await.ok().and_then(Result::ok).filter(|o| o.status.success());
    got.map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_start_matches('v').to_string()).filter(|v| !v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')))
}

pub async fn check() -> bool {
    if CHECKING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    let got = fetch().await;
    let mut l = lock(&LATEST);
    let old = l.as_ref().and_then(|(_, v)| v.clone());
    let changed = got.is_some() && got != old;
    *l = Some((Instant::now(), got.or(old)));
    drop(l);
    CHECKING.store(false, std::sync::atomic::Ordering::SeqCst);
    changed
}

pub async fn daily() {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        if due(lock(&LATEST).as_ref().map(|(t, v)| (*t, v.is_some())), false) {
            check().await;
        }
        tokio::time::sleep(Duration::from_secs(3540)).await;
    }
}

fn latest(at: &Live, asked: bool) -> Option<String> {
    let (last, v) = lock(&LATEST).as_ref().map_or((None, None), |(t, v)| (Some((*t, v.is_some())), v.clone()));
    if due(last, asked) {
        let at = Live { server: at.server.clone(), hub: at.hub.clone(), who: at.who.clone() };
        tokio::spawn(async move {
            if check().await {
                at.tell("machine");
            }
        });
    }
    v
}

pub fn newer(latest: &str, current: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.split(['-', '+']).next().unwrap_or_default().split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    let (a, b) = (parts(latest), parts(current));
    !current.is_empty() && (0..a.len().max(b.len())).map(|i| (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0))).find(|(x, y)| x != y).is_some_and(|(x, y)| x > y)
}

fn writable(server: &Server, path: &Path) -> bool {
    let Some(dir) = path.parent() else { return false };
    #[cfg(unix)]
    if let Some(uid) = server.config.user {
        use std::os::unix::fs::MetadataExt;
        let ok = |p: &Path| std::fs::metadata(p).is_ok_and(|m| (m.uid() == uid && m.mode() & 0o200 != 0) || m.mode() & 0o002 != 0);
        return ok(path) && ok(dir) && !read_only(dir);
    }
    let _ = server;
    let probe = dir.join(format!(".vouy-update-check-{}", std::process::id()));
    let fine = std::fs::OpenOptions::new().write(true).open(path).is_ok() && std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    fine
}

fn read_only(dir: &Path) -> bool {
    let probe = dir.join(format!(".vouy-update-check-{}", std::process::id()));
    let ro = std::fs::write(&probe, b"").is_err_and(|e| e.raw_os_error() == Some(30));
    let _ = std::fs::remove_file(&probe);
    ro
}

fn how(path: Option<&Path>) -> String {
    let shown = path.map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    if Path::new("/.dockerenv").exists() || std::env::var_os("container").is_some() {
        "This server runs in Docker, so pull the new image and start it again: docker compose pull, then docker compose up -d.".into()
    } else if shown.contains("/Cellar/") || shown.contains("homebrew") {
        "Vouy came from Homebrew here, so run brew upgrade vouy on the server and start the server again.".into()
    } else {
        "The engine can't replace itself on this server, so install the new Vouy the way you installed it and start the server again.".into()
    }
}

async fn info(at: &Live, ask: &Value) -> Answer {
    let engine = engine_version(&at.server).await;
    let newest = latest(at, ask["check"] == true);
    let path = engine_path(&at.server);
    let can = path.as_deref().is_some_and(|p| writable(&at.server, p));
    let devices = at.server.gate.devices().len();
    let online = lock(&ONLINE).values().filter(|s| s.count > 0).count();
    let version = if engine.is_empty() { env!("CARGO_PKG_VERSION").to_string() } else { engine.clone() };
    Ok(json!({
        "name": name(&at.server), "address": address(&at.server),
        "version": version, "server": env!("CARGO_PKG_VERSION"), "engine": if engine.is_empty() { Value::Null } else { json!(engine) },
        "latest": newest, "update_ready": newest.as_deref().is_some_and(|l| newer(l, &engine)),
        "can_update": can, "how": if can { Value::Null } else { json!(how(path.as_deref())) },
        "devices": devices, "online": online, "admin": at.admin(), "now": now(),
    }))
}

async fn update(at: &Live) -> Answer {
    let path = engine_path(&at.server);
    if !path.as_deref().is_some_and(|p| writable(&at.server, p)) {
        return Err(how(path.as_deref()));
    }
    let before = engine_version(&at.server).await;
    let mut c = at.server.config.command(&at.server.config.engine);
    c.args(["upgrade", "--json"]).kill_on_drop(true);
    let out = timeout(Duration::from_secs(170), c.output()).await.map_err(|_| "The update took too long.".to_string())?.map_err(|_| "The engine can't be started.".to_string())?;
    let v: Value = String::from_utf8_lossy(&out.stdout).lines().rev().find_map(|l| serde_json::from_str(l).ok()).unwrap_or(Value::Null);
    if let Some(e) = v["error"].as_str().or(v["err_message"].as_str()) {
        return Err(format!("The update didn't work: {}.", e.trim_end_matches('.')));
    }
    if !out.status.success() {
        return Err("The update didn't work.".into());
    }
    *lock(&ENGINE) = None;
    let after = engine_version(&at.server).await;
    let status = v["status"].as_str().unwrap_or(if after != before { "upgraded" } else { "up_to_date" });
    at.tell("machine");
    Ok(json!({"from": before, "to": v["latest"].as_str().filter(|s| !s.is_empty()).map_or(after, str::to_string), "status": status}))
}

fn remove(at: &Live, id: &str) -> Answer {
    if id.len() < 8 || id.starts_with("member:") {
        return Err(if id.starts_with("member:") { "Organization members are removed in Team.".into() } else { "That device isn't there anymore.".to_string() });
    }
    let found: Vec<(PathBuf, String)> = at.server.gate.devices().into_iter().filter(|(f, _)| short(f) == id).collect();
    let [(file, name)] = found.as_slice() else { return Err("That device isn't there anymore.".into()) };
    std::fs::remove_file(file).map_err(|_| "That device couldn't be removed.".to_string())?;
    let _ = at.server.org_tx.send(OrgBroadcast { org: at.server.org.snapshot().public_summary_json(), revoked_emails: Vec::new() });
    at.tell("machine");
    Ok(json!({"removed": name}))
}

fn leave(at: &Live, ask: &Value) -> Answer {
    let device = ask["device"].as_str().filter(|d| !d.is_empty());
    let push = match device {
        Some(d) => super::push::forget(&at.server, d, &at.me())?,
        None => false,
    };
    let key = match &at.who {
        WsIdentity::GateKey(k) => at.server.gate.leave(k),
        WsIdentity::OrgUser(u) => u.gate.as_ref().is_some_and(|k| at.server.gate.leave(k)),
    };
    if key {
        at.tell_all("machine");
        let server = at.server.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let _ = server.org_tx.send(OrgBroadcast { org: server.org.snapshot().public_summary_json(), revoked_emails: Vec::new() });
        });
    }
    Ok(json!({"left": true, "key": key, "push": push}))
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    match verb {
        "leave" => leave(at, ask),
        "info" => info(at, ask).await,
        "devices" => Ok(json!({"items": devices(at)})),
        "ping" => Ok(json!({"at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)})),
        "programs" => programs::programs(at).await,
        "program_stop" => programs::stop(at, ask).await,
        "logs" => programs::logs(at, ask).await,
        "remove" if at.admin() => remove(at, ask["device"].as_str().unwrap_or_default()),
        "update" if at.admin() => update(at).await,
        "remove" | "update" => Err(only_admin()),
        _ => Err(unknown()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_are_looked_for_daily_or_when_asked() {
        assert!(due(None, false));
        let now = Instant::now();
        assert!(!due(Some((now, true)), false) && !due(Some((now, true)), true));
        assert!(!due(Some((now, false)), false) && due(Some((now, false)), true));
        if let Some(t) = now.checked_sub(Duration::from_secs(700)) {
            assert!(due(Some((t, true)), true) && !due(Some((t, true)), false));
        }
        if let Some(t) = now.checked_sub(DAY) {
            assert!(due(Some((t, false)), false));
        }
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("0.1.52", "0.1.51"));
        assert!(newer("0.2.0", "0.1.99"));
        assert!(newer("0.1.10", "0.1.9"));
        assert!(!newer("0.1.51", "0.1.51"));
        assert!(!newer("0.1.50", "0.1.51"));
        assert!(!newer("0.1.52", ""));
        assert_eq!(kind_of("Sam's iPhone"), "phone");
        assert_eq!(kind_of("Sam's MacBook"), "computer");
    }
}
