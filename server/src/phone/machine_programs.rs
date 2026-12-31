use std::collections::{HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::knows::{now, project_of};
use super::super::sessions;
use super::super::sites::procs::{self, Proc};
use super::super::{Answer, Live, Place};

const KEPT: usize = 400;
const TAIL: u64 = 64 << 10;
const LINES: usize = 200;

static SAID: LazyLock<Mutex<VecDeque<String>>> = LazyLock::new(Mutex::default);

pub fn said(line: String) {
    println!("{line}");
    let stamp = now();
    let clock = format!("{:02}:{:02}:{:02}", stamp / 3600 % 24, stamp / 60 % 60, stamp % 60);
    let mut all = SAID.lock().unwrap_or_else(|e| e.into_inner());
    for l in line.lines().filter(|l| !l.trim().is_empty()) {
        if all.len() >= KEPT {
            all.pop_front();
        }
        all.push_back(format!("{clock} {}", clean(l)));
    }
}

fn secret(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.' | '=' | '/' | ':' | '?' | '&'));
    let lower = w.to_ascii_lowercase();
    if ["sk-", "ghp_", "gho_", "github_pat_", "xox", "ya29.", "akia", "bearer"].iter().any(|p| lower.starts_with(p)) && w.len() > 8 {
        return true;
    }
    if ["key=", "token=", "code=", "secret=", "password=", "auth="].iter().any(|k| lower.contains(k)) || lower.starts_with("vouy://") {
        return true;
    }
    let body = w.rsplit(['=', ':']).next().unwrap_or(w);
    body.len() >= 32 && body.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '/')) && body.chars().any(|c| c.is_ascii_digit()) && body.chars().any(|c| c.is_ascii_alphabetic())
}

fn named_secret(name: &str) -> bool {
    let n: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    !n.is_empty() && ["key", "token", "secret", "password", "passwd", "pwd", "auth", "authorization", "cookie", "credential", "credentials", "bearer"].iter().any(|k| n.ends_with(k))
}

fn userinfo(word: &str) -> Option<String> {
    let at = word.find("://")? + 3;
    let rest = &word[at..];
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let auth = rest[..host_end].rfind('@')?;
    rest[..auth].contains(':').then(|| format!("{}[hidden]@{}", &word[..at], &rest[auth + 1..]))
}

pub fn clean(line: &str) -> String {
    let line: String = line.chars().filter(|c| !c.is_control() || *c == '\t').collect();
    let words: Vec<&str> = line.split(' ').collect();
    let mut out: Vec<String> = Vec::new();
    for (i, word) in words.iter().enumerate() {
        let bare = word.trim_start_matches(|c: char| matches!(c, '"' | '\'' | '{' | '[' | '(' | ','));
        let next = words.get(i + 1).map(|w| w.trim()).unwrap_or_default();
        let lower = bare.to_ascii_lowercase();
        if let Some(cut) = bare.find([':', '=']).filter(|c| named_secret(&bare[..*c]) && !bare[..*c].contains('/')) {
            let head = &word[..word.len() - bare.len() + cut + 1];
            let value = bare[cut + 1..].trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | '}' | ']'));
            if !value.is_empty() {
                out.push(if secret(word) { "[hidden]".to_string() } else { format!("{head}[hidden]") });
                return out.join(" ");
            }
            if !next.is_empty() {
                out.extend([head.to_string(), "[hidden]".to_string()]);
                return out.join(" ");
            }
        } else if named_secret(bare) && !next.is_empty() && (next.starts_with([':', '=']) || lower.starts_with("--") || lower == "bearer" || lower == "basic") {
            out.extend([word.to_string(), "[hidden]".to_string()]);
            return out.join(" ");
        }
        if let Some(u) = userinfo(word) {
            out.push(u);
            continue;
        }
        out.push(if secret(word) { "[hidden]".to_string() } else { word.to_string() });
    }
    out.join(" ")
}

fn owner(at: &Live) -> String {
    match &at.who {
        crate::WsIdentity::GateKey(_) => String::new(),
        crate::WsIdentity::OrgUser(u) => u.id.clone(),
    }
}

pub struct Found {
    pub top: Proc,
    pub session: String,
    pub cwd: String,
    pub title: Option<String>,
}

#[cfg(target_os = "linux")]
fn session_of(pid: u32) -> Option<String> {
    let raw = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    raw.split(|b| *b == 0).find_map(|kv| kv.strip_prefix(b"VOUY_SESSION_ID=")).map(|v| String::from_utf8_lossy(v).into_owned()).filter(|s| !s.is_empty())
}

#[cfg(not(target_os = "linux"))]
fn session_of(_pid: u32) -> Option<String> {
    None
}

fn engine_like(p: &Proc, engine: &str) -> bool {
    let first = p.command.split_whitespace().next().unwrap_or_default();
    let name = first.rsplit('/').next().unwrap_or(first);
    name == engine || name == "vouy" || name == "vouy-server"
}

fn tasks(home: &Path) -> HashMap<String, (String, String)> {
    let mut out = HashMap::new();
    let Ok(text) = std::fs::read_to_string(home.join(".vouy/sessions/v2/index.jsonl")) else { return out };
    for v in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let Some(id) = v["id"].as_str() else { continue };
        let row: &mut (String, String) = out.entry(id.to_string()).or_default();
        if let Some(t) = v["title"].as_str().filter(|t| !t.trim().is_empty()) {
            row.0 = t.to_string();
        }
        if let Some(w) = v["workspace"].as_str().filter(|w| !w.is_empty()) {
            row.1 = w.to_string();
        }
    }
    out
}

pub fn find(all: &[Proc], runs: &[(String, String, String, Option<u32>)], engine: &str, home: &Path, may: impl Fn(&str) -> bool) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for (session, cwd, title, pid) in runs {
        for top in sessions::programs(all, *pid, Path::new(cwd)) {
            out.push(Found { top, session: session.clone(), cwd: cwd.clone(), title: Some(title.clone()).filter(|t| !t.is_empty()) });
        }
    }
    let by_pid: HashMap<u32, &Proc> = all.iter().map(|p| (p.pid, p)).collect();
    let known = tasks(home);
    for p in all {
        if out.len() >= super::super::studio::MOST_ROWS || out.iter().any(|f| f.top.pid == p.pid) || engine_like(p, engine) {
            continue;
        }
        let Some(session) = session_of(p.pid) else { continue };
        let parent = by_pid.get(&p.ppid);
        if parent.is_some_and(|q| !engine_like(q, engine) && session_of(q.pid).as_deref() == Some(session.as_str())) {
            continue;
        }
        if out.iter().any(|f| procs::below(all, f.top.pid).iter().any(|k| k.pid == p.pid)) || !may(&session) {
            continue;
        }
        let (title, cwd) = known.get(&session).cloned().unwrap_or_default();
        let cwd = if cwd.is_empty() { procs::cwd(p.pid).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default() } else { cwd };
        out.push(Found { top: p.clone(), session, cwd, title: Some(title).filter(|t| !t.is_empty()) });
    }
    out
}

fn runs(at: &Live) -> Vec<(String, String, String, Option<u32>)> {
    at.hub
        .peek(&at.who)
        .into_iter()
        .map(|(row, _, _, pid)| (row["session"].as_str().unwrap_or_default().to_string(), row["cwd"].as_str().unwrap_or_default().to_string(), row["title"].as_str().unwrap_or_default().to_string(), pid))
        .collect()
}

fn engine_name(at: &Live) -> String {
    at.server.config.engine.file_name().and_then(|n| n.to_str()).unwrap_or("vouy").to_string()
}

fn mine(at: &Live) -> impl Fn(&str) -> bool + Send + 'static {
    let (data, me, boss) = (at.server.config.data.clone(), owner(at), matches!(at.who, crate::WsIdentity::GateKey(_)));
    move |session: &str| boss || sessions::may_open(&data, session, &me)
}

async fn found(at: &Live) -> (Vec<Proc>, Vec<Found>) {
    let (runs, engine, home, may) = (runs(at), engine_name(at), at.server.config.home(), mine(at));
    tokio::task::spawn_blocking(move || {
        let all = procs::all();
        let got = find(&all, &runs, &engine, &home, may);
        (all, got)
    })
    .await
    .unwrap_or_default()
}

pub async fn programs(at: &Live) -> Answer {
    let place = Place { home: at.server.config.home(), work: at.server.config.work.clone() };
    let (all, got) = found(at).await;
    let ports = tokio::task::spawn_blocking(procs::listening).await.unwrap_or_default();
    let items: Vec<Value> = got
        .iter()
        .map(|f| {
            let mut tree: Vec<u32> = procs::below(&all, f.top.pid).iter().map(|k| k.pid).collect();
            tree.push(f.top.pid);
            let mut open: Vec<u16> = ports.iter().filter(|(_, pid)| tree.contains(pid)).map(|(port, _)| *port).collect();
            open.sort_unstable();
            open.dedup();
            let project = project_of(&place, &f.cwd).or_else(|| Path::new(&f.cwd).file_name().and_then(|n| n.to_str()).map(str::to_string));
            json!({"pid": f.top.pid, "command": sessions::label(&all, &f.top), "since": f.top.since, "ports": open, "url": open.first().map(|p| format!("localhost:{p}")), "project": project, "title": f.title})
        })
        .collect();
    Ok(json!({"items": items}))
}

pub async fn stop(at: &Live, ask: &Value) -> Answer {
    let pid = ask["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).ok_or("Say which program.")?;
    let (all, got) = found(at).await;
    if !got.iter().any(|f| f.top.pid == pid) {
        return Err("That program isn't running anymore, or it isn't one of yours.".into());
    }
    let done = tokio::task::spawn_blocking(move || end(&all, pid, Duration::from_secs(3))).await.unwrap_or(false);
    if !done {
        return Err("That program couldn't be stopped.".into());
    }
    at.tell("machine");
    Ok(json!({"stopped": true}))
}

fn left(tree: &[Proc]) -> Vec<Proc> {
    let now = procs::all();
    tree.iter().filter(|p| now.iter().any(|q| q.pid == p.pid && q.since.abs_diff(p.since) <= 2)).cloned().collect()
}

fn wait_gone(tree: &[Proc], most: Duration) -> Vec<Proc> {
    let until = Instant::now() + most;
    loop {
        let still = left(tree);
        if still.is_empty() || Instant::now() >= until {
            return still;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn signal(how: &str, tree: &[Proc]) {
    if tree.is_empty() {
        return;
    }
    let ids: Vec<String> = tree.iter().map(|p| p.pid.to_string()).collect();
    let _ = Command::new("kill").arg(how).arg("--").args(&ids).stdin(Stdio::null()).stderr(Stdio::null()).status();
}

pub fn end(all: &[Proc], pid: u32, grace: Duration) -> bool {
    let mut tree = procs::below(all, pid);
    tree.extend(all.iter().find(|p| p.pid == pid).cloned());
    let tree = left(&tree);
    signal("-TERM", &tree);
    let still = wait_gone(&tree, grace);
    if still.is_empty() {
        return true;
    }
    signal("-KILL", &left(&still));
    wait_gone(&still, Duration::from_secs(2)).iter().all(|p| p.pid != pid)
}

fn lines_of(text: &str, cut: bool) -> (String, bool) {
    let mut lines: Vec<&str> = text.lines().collect();
    if cut && !lines.is_empty() {
        lines.remove(0);
    }
    let keep = lines.len().saturating_sub(LINES);
    (lines[keep..].iter().map(|l| clean(l)).collect::<Vec<_>>().join("\n"), cut || keep > 0)
}

fn tail(path: &Path) -> Option<(String, bool)> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = len.saturating_sub(TAIL);
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut raw = Vec::new();
    f.take(TAIL).read_to_end(&mut raw).ok()?;
    Some(lines_of(&String::from_utf8_lossy(&raw), from > 0))
}

pub fn replay(mut f: impl Read + Seek) -> Option<(String, bool)> {
    let len = f.seek(SeekFrom::End(0)).ok()?;
    f.seek(SeekFrom::Start(0)).ok()?;
    let mut magic = [0u8; 8];
    f.read_exact(&mut magic).ok()?;
    if &magic != b"FXRPLY01" {
        return None;
    }
    let (mut at, from, mut raw, mut cut) = (8u64, len.saturating_sub(TAIL), Vec::new(), false);
    let mut head = [0u8; 9];
    while at + 9 <= len && f.read_exact(&mut head).is_ok() {
        let size = u64::from_le_bytes(head[1..9].try_into().ok()?);
        if head[0] > 1 || size == 0 || size > 1 << 20 {
            break;
        }
        let end = (at + 9 + size).min(len);
        if end <= from {
            cut = true;
            f.seek(SeekFrom::Start(end)).ok()?;
        } else {
            let skip = from.saturating_sub(at + 9);
            cut |= skip > 0;
            f.seek(SeekFrom::Current(skip as i64)).ok()?;
            let mut part = Vec::new();
            (&mut f).take(end - at - 9 - skip).read_to_end(&mut part).ok()?;
            raw.extend(part);
        }
        at = end;
    }
    Some(lines_of(&String::from_utf8_lossy(&raw), cut))
}

#[cfg(target_os = "linux")]
fn engine_of(all: &[Proc], pid: u32, engine: &str) -> Option<u32> {
    let mut at = pid;
    for _ in 0..16 {
        let p = all.iter().find(|p| p.pid == at)?;
        if engine_like(p, engine) {
            return Some(p.pid);
        }
        at = p.ppid;
    }
    None
}

#[cfg(target_os = "linux")]
fn replay_of(all: &[Proc], top: &Proc, engine: &str) -> Option<(String, bool)> {
    let e = engine_of(all, top.pid, engine)?;
    let latest = std::time::UNIX_EPOCH + std::time::Duration::from_secs(top.since + 3);
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(format!("/proc/{e}/fd"))
        .ok()?
        .flatten()
        .filter(|d| std::fs::read_link(d.path()).is_ok_and(|l| l.to_string_lossy().contains("/.vouy-command-replay-")))
        .filter_map(|d| {
            let m = std::fs::metadata(d.path()).ok()?;
            Some((m.created().or_else(|_| m.modified()).ok()?, d.path()))
        })
        .collect();
    found.sort();
    let pick = found.iter().rev().find(|(t, _)| *t <= latest).or(found.first())?;
    replay(std::fs::File::open(&pick.1).ok()?)
}

pub fn read_log(all: &[Proc], home: &Path, work: &Path, session: &str, top: &Proc, engine: &str) -> Option<(String, bool)> {
    let dir = home.join(".vouy/sessions/v2").join(session);
    let allowed = |p: &Path| super::super::knows::within(p, work) || super::super::knows::within(p, &dir);
    #[cfg(target_os = "linux")]
    {
        let out = std::fs::read_link(format!("/proc/{}/fd/1", top.pid)).ok();
        if let Some(p) = out.filter(|p| p.is_file() && allowed(p)) {
            return tail(&p);
        }
        return replay_of(all, top, engine);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (all, allowed, engine);
        None
    }
}

pub async fn logs(at: &Live, ask: &Value) -> Answer {
    if ask["server"] == true {
        if !at.admin() {
            return Err("Only an admin can read the server's log.".into());
        }
        let all = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let keep = all.len().saturating_sub(LINES);
        return Ok(json!({"text": all.iter().skip(keep).cloned().collect::<Vec<_>>().join("\n"), "cut": keep > 0}));
    }
    let pid = ask["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).ok_or("Say which program.")?;
    let (all, got) = found(at).await;
    let f = got.into_iter().find(|f| f.top.pid == pid).ok_or("That program isn't running anymore, or it isn't one of yours.")?;
    let (home, work, engine) = (at.server.config.home(), at.server.config.work.clone(), engine_name(at));
    let read = tokio::task::spawn_blocking(move || read_log(&all, &home, &work, &f.session, &f.top, &engine)).await.ok().flatten();
    let (text, cut) = read.unwrap_or_default();
    Ok(json!({"text": text, "cut": cut}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_never_reach_a_log() {
        assert_eq!(clean("Connected: Sam's iPhone"), "Connected: Sam's iPhone");
        assert_eq!(clean("key sk-ant-api03-abcdefghijkl here"), "key [hidden] here");
        assert_eq!(clean("Authorization: Bearer abc.def"), "Authorization: [hidden]");
        assert_eq!(clean("open vouy://host:7332/?code=abcd1234"), "open [hidden]");
        assert_eq!(clean("token=xyz"), "[hidden]");
        assert_eq!(clean("id 3f9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a"), "id [hidden]");
        assert_eq!(clean("VITE v6.2.0 ready in 412 ms"), "VITE v6.2.0 ready in 412 ms");
        assert_eq!(clean("  Local:   http://localhost:3000/"), "  Local:   http://localhost:3000/");
        assert_eq!(clean(r#"config {"api_key": "sk-live-abcdefghijklmnop1234", "password": "hunter22"}"#), r#"config {"api_key": [hidden]"#);
        assert_eq!(clean("password: hunter22"), "password: [hidden]");
        assert_eq!(clean("\"password\" : \"hunter22\""), "\"password\" [hidden]");
        assert_eq!(clean("Authorization=Bearer abcdefabcdef"), "Authorization=[hidden]");
        assert_eq!(clean("mysql --password hunter22 -h db"), "mysql --password [hidden]");
        assert_eq!(clean("curl -H 'Authorization: Bearer abc'"), "curl -H 'Authorization: [hidden]");
        assert_eq!(clean("Bearer abc.def"), "Bearer [hidden]");
        assert_eq!(clean("fetch https://sam:pa55word@example.com/x done"), "fetch https://[hidden]@example.com/x done");
        assert_eq!(clean("export OPENAI_API_KEY='sk-proj-zzzz'"), "export [hidden]");
        assert_eq!(clean("GET /api/key: 200"), "GET /api/key: 200");
        assert_eq!(clean("12:27:28 Web Setup Wizard available at https://127.0.0.1:7591/setup"), "12:27:28 Web Setup Wizard available at https://127.0.0.1:7591/setup");
        said("Refused 10.0.0.9".into());
        assert!(SAID.lock().unwrap().back().unwrap().ends_with("Refused 10.0.0.9"));
    }

    #[test]
    fn a_program_log_is_the_engine_replay_of_its_output() {
        let frame = |stream: u8, text: &str| {
            let mut v = vec![stream];
            v.extend((text.len() as u64).to_le_bytes());
            v.extend(text.as_bytes());
            v
        };
        let mut file = b"FXRPLY01".to_vec();
        file.extend(frame(0, "Serving HTTP on 127.0.0.1 port 8000\n"));
        file.extend(frame(1, "GET / 200\n"));
        assert_eq!(replay(std::io::Cursor::new(file.clone())).unwrap(), ("Serving HTTP on 127.0.0.1 port 8000\nGET / 200".to_string(), false));
        for i in 0..4000 {
            file.extend(frame(1, &format!("GET /page/{i} 200\n")));
        }
        let (text, cut) = replay(std::io::Cursor::new(file)).unwrap();
        assert!(cut && text.lines().count() == LINES && text.ends_with("GET /page/3999 200"));
        assert!(replay(std::io::Cursor::new(b"nope".to_vec())).is_none());
        let at = super::super::super::knows::tests::place("proglog");
        let log = at.work.join("aurora/dev.log");
        let long: String = (0..300).map(|i| format!("line {i}\n")).collect();
        std::fs::write(&log, long).unwrap();
        let (text, cut) = tail(&log).unwrap();
        assert!(cut && text.starts_with("line 100") && text.ends_with("line 299"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_that_ignores_stop_is_ended() {
        let mut child = Command::new("sh").args(["-c", "trap '' TERM; sleep 30 & wait; sleep 30"]).spawn().unwrap();
        let pid = child.id();
        std::thread::sleep(Duration::from_millis(300));
        let all = procs::all();
        let kids: Vec<u32> = procs::below(&all, pid).iter().map(|p| p.pid).collect();
        assert!(!kids.is_empty());
        let reaper = std::thread::spawn(move || child.wait());
        assert!(end(&all, pid, Duration::from_millis(400)));
        assert!(reaper.join().is_ok());
        assert!(left(&all.iter().filter(|p| kids.contains(&p.pid)).cloned().collect::<Vec<_>>()).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_reused_process_id_is_left_alone() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        std::thread::sleep(Duration::from_millis(200));
        let now = procs::all().into_iter().find(|p| p.pid == pid).unwrap();
        let old = Proc { since: now.since.saturating_sub(600), ..now };
        assert!(end(&[old], pid, Duration::from_millis(300)));
        std::thread::sleep(Duration::from_millis(200));
        assert!(child.try_wait().unwrap().is_none());
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn programs_come_from_the_asker_tasks_only() {
        let at = super::super::super::knows::tests::place("progs");
        let all = vec![
            Proc { pid: 10, ppid: 1, since: 5, command: "vouy acp".into() },
            Proc { pid: 11, ppid: 10, since: 6, command: "sh -c npm run dev".into() },
        ];
        let got = find(&all, &[], "vouy", &at.home, |_| true);
        assert!(got.iter().all(|f| f.top.pid != 10));
        assert!(engine_like(&all[0], "vouy") && !engine_like(&all[1], "vouy"));
    }
}
