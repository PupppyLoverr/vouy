use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::sync::broadcast;
use tokio::time::{Duration, Instant, timeout};

use super::super::{Answer, Live, unknown};
use crate::WsIdentity;

const LONGEST: Duration = Duration::from_secs(120);

pub fn owner(who: &WsIdentity) -> String {
    match who {
        WsIdentity::GateKey(_) => String::new(),
        WsIdentity::OrgUser(u) => u.id.clone(),
    }
}

pub fn safe(raw: &str) -> String {
    let s: String = raw.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect();
    if s.is_empty() || s.starts_with('-') { format!("u{s}") } else { s }
}

pub fn root(home: &Path, owner: &str) -> PathBuf {
    if owner.is_empty() { home.to_path_buf() } else { home.join(".vouy/people").join(safe(owner)) }
}

pub fn me() -> Result<String, String> {
    std::env::var("VOUY_OWNER").ok().and_then(|o| o.strip_prefix("o:").map(str::to_string)).ok_or_else(unknown)
}

pub async fn child(at: &Live, op: &str, ask: &Value) -> Answer {
    child_as(&at.server, &owner(&at.who), op, ask).await
}

pub async fn child_as(server: &crate::Server, owner: &str, op: &str, ask: &Value) -> Answer {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = server.config.command(&me);
    c.args(["phone", op]).env("VOUY_WORK", &server.config.work).env("VOUY_OWNER", format!("o:{owner}")).kill_on_drop(true);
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

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn now_s() -> u64 {
    now_ms() / 1000
}

pub fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp{}-{n}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().trim().to_string()
}

pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(4096));
    let mut gap = false;
    for c in s.chars() {
        if c.is_whitespace() || c.is_control() {
            gap = !out.is_empty();
            continue;
        }
        if matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}') {
            continue;
        }
        if std::mem::take(&mut gap) {
            out.push(' ');
        }
        out.push(c);
    }
    out.replace("```", "'''")
}

pub fn project(work: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    let bad = || "That folder is not in your projects.".to_string();
    if name.is_empty() || name.starts_with('-') {
        return Err(bad());
    }
    let base = std::fs::canonicalize(work).map_err(|_| bad())?;
    let asked = if Path::new(name).is_absolute() { PathBuf::from(name) } else { base.join(name) };
    let real = std::fs::canonicalize(&asked).map_err(|_| bad())?;
    if real == base || !real.starts_with(&base) || !real.is_dir() {
        return Err(bad());
    }
    Ok(real)
}

pub fn project_name(work: &Path, cwd: &str) -> Option<String> {
    let base = std::fs::canonicalize(work).ok()?;
    let real = std::fs::canonicalize(cwd).ok()?;
    let rest = real.strip_prefix(&base).ok()?;
    let s = rest.to_string_lossy().to_string();
    (!s.is_empty()).then_some(s)
}

pub fn access_label(access: &str) -> &'static str {
    match access {
        "full" => "Can do anything",
        "edit" => "Can edit files",
        _ => "Only read",
    }
}

pub fn access_of(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "full" => "full",
        "edit" => "edit",
        _ => "read",
    }
}

pub fn allowed(access: &str, kind: Option<&str>) -> bool {
    match access {
        "full" => true,
        "edit" => matches!(kind, Some("read" | "search" | "fetch" | "think" | "edit" | "delete" | "move")),
        _ => matches!(kind, Some("read" | "search" | "fetch" | "think")),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub ok: Option<bool>,
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub text: String,
    pub steps: Vec<Step>,
    pub error: Option<String>,
    pub stopped: bool,
}

pub enum Heard<'a> {
    Doing(&'a str),
    Text,
}

pub struct Job {
    pub run: String,
    pub session: String,
    pub options: Value,
    pub rx: broadcast::Receiver<Arc<str>>,
    _slot: crate::phone::tools::slots::Slot,
}

pub async fn start(at: &Live, cwd: &str, model: &str, title: &str, prompt: &str, from: &str) -> Result<Job, String> {
    let _slot = crate::phone::tools::slots::take(&at.server, &owner(&at.who)).await;
    let (run, session, options, rx) = at.hub.job(&at.server, &at.who, cwd, model, title, prompt).await?;
    crate::phone::sessions::now::came(&at.server.config.data, &session, from);
    Ok(Job { run, session, options, rx, _slot })
}

pub fn model_name(options: &Value, model: &str) -> String {
    let opt = options.as_array().into_iter().flatten().find(|c| c["category"] == "model");
    let Some(opt) = opt else { return model.to_string() };
    let value = if model.is_empty() { opt["currentValue"].as_str().unwrap_or_default() } else { model };
    let named = opt["options"].as_array().into_iter().flatten().find(|o| o["value"] == value).and_then(|o| o["name"].as_str());
    named.unwrap_or(value).to_string()
}

fn chosen(msg: &Value, access: &str) -> Option<String> {
    let ok = allowed(access, msg["toolCall"]["kind"].as_str());
    let want = if ok { "allow_once" } else { "reject_once" };
    let options = msg["options"].as_array()?;
    options.iter().find(|o| o["kind"] == want).or_else(|| options.iter().find(|o| o["kind"].as_str().is_some_and(|k| k.starts_with(if ok { "allow" } else { "reject" })))).and_then(|o| o["optionId"].as_str()).map(str::to_string)
}

pub fn fold(out: &mut Outcome, v: &Value) -> Option<bool> {
    let u = &v["msg"]["update"];
    match u["sessionUpdate"].as_str().unwrap_or_default() {
        "agent_message_chunk" => {
            if let Some(t) = u["content"]["text"].as_str() {
                out.text.push_str(t);
            }
            Some(false)
        }
        "tool_call" => {
            let id = text(u, "toolCallId");
            let step = Step { id: id.clone(), title: clip(&clean(u["title"].as_str().unwrap_or("A step")), 120), kind: text(u, "kind"), ok: None };
            match out.steps.iter_mut().find(|s| s.id == id && !id.is_empty()) {
                Some(s) => *s = step,
                None => out.steps.push(step),
            }
            Some(true)
        }
        "tool_call_update" => {
            let id = text(u, "toolCallId");
            if let Some(s) = out.steps.iter_mut().rev().find(|s| s.id == id) {
                if let Some(t) = u["title"].as_str().filter(|t| !t.is_empty()) {
                    s.title = clip(&clean(t), 120);
                }
                match u["status"].as_str() {
                    Some("completed") => s.ok = Some(true),
                    Some("failed") => s.ok = Some(false),
                    _ => {}
                }
            }
            Some(true)
        }
        _ => None,
    }
}

pub async fn follow(at: &Live, job: &mut Job, access: &str, longest: Duration, mut heard: impl FnMut(Heard<'_>)) -> Outcome {
    let mut out = Outcome::default();
    let end = Instant::now() + longest;
    loop {
        let got = match tokio::time::timeout_at(end, job.rx.recv()).await {
            Ok(Ok(line)) => line,
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(broadcast::error::RecvError::Closed)) => {
                out.error.get_or_insert_with(|| "The engine stopped.".into());
                return out;
            }
            Err(_) => {
                let _ = at.hub.halt(&job.run, &at.who);
                out.error = Some("This took too long, so it was stopped.".into());
                return out;
            }
        };
        let Ok(v) = serde_json::from_str::<Value>(&got) else { continue };
        if v["run"].as_str() != Some(job.run.as_str()) {
            continue;
        }
        if v["ask"].is_string() && v["open"] == true {
            let pick = chosen(&v["msg"], access);
            let name = v["ask"].as_str().unwrap_or_default();
            if let Some(option) = pick {
                let _ = at.hub.decide(&job.run, &at.who, name, &option);
            } else {
                let _ = at.hub.halt(&job.run, &at.who);
            }
            continue;
        }
        if v["turn"] == "end" {
            if let Some(e) = v["error"].as_str() {
                out.error = Some(clip(e, 300));
            }
            out.stopped = v["stopReason"] == "cancelled";
            return out;
        }
        if v["over"] == true {
            out.error = Some(v["error"].as_str().filter(|e| !e.is_empty()).map_or_else(|| "The engine stopped.".to_string(), |e| clip(e, 300)));
            return out;
        }
        match fold(&mut out, &v) {
            Some(true) => {
                let doing = out.steps.last().map(|s| s.title.clone()).unwrap_or_default();
                heard(Heard::Doing(&doing));
            }
            Some(false) => heard(Heard::Text),
            None => {}
        }
    }
}

pub fn said_steps(steps: &[Step]) -> Option<Value> {
    if steps.is_empty() {
        return None;
    }
    let reads = steps.iter().filter(|s| s.kind == "read").count();
    let runs = steps.iter().filter(|s| s.kind == "execute").count();
    let said = if reads == steps.len() {
        if reads == 1 { "Read 1 file".to_string() } else { format!("Read {reads} files") }
    } else if runs == steps.len() {
        if runs == 1 { "Ran 1 check".to_string() } else { format!("Ran {runs} checks") }
    } else if steps.len() == 1 {
        steps[0].title.clone()
    } else {
        format!("{} steps", steps.len())
    };
    let list: Vec<Value> = steps.iter().take(50).map(|s| json!({"title": s.title, "kind": s.kind, "ok": s.ok.unwrap_or(true)})).collect();
    Some(json!({"said": said, "list": list}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_stays_inside_the_work_folder() {
        let dir = std::env::temp_dir().join(format!("vouy-kit-{}", now_ms()));
        let work = dir.join("work");
        std::fs::create_dir_all(work.join("site")).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        assert!(project(&work, "site").is_ok());
        assert!(project(&work, "../outside").is_err());
        assert!(project(&work, "-x").is_err());
        assert!(project(&work, "").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("outside"), work.join("link")).unwrap();
            assert!(project(&work, "link").is_err());
        }
        assert_eq!(project_name(&work, &work.join("site").to_string_lossy()).as_deref(), Some("site"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn people_get_a_home_of_their_own() {
        let home = Path::new("/h");
        assert_eq!(root(home, ""), PathBuf::from("/h"));
        assert_eq!(root(home, "../x"), PathBuf::from("/h/.vouy/people/x"));
        assert_eq!(root(home, "-a"), PathBuf::from("/h/.vouy/people/u-a"));
    }

    #[test]
    fn levels_allow_what_they_say() {
        assert!(allowed("read", Some("read")) && !allowed("read", Some("edit")) && !allowed("read", None));
        assert!(allowed("edit", Some("edit")) && !allowed("edit", Some("execute")));
        assert!(allowed("full", Some("execute")));
        let msg = json!({"toolCall": {"kind": "execute"}, "options": [{"kind": "allow_once", "optionId": "a"}, {"kind": "reject_once", "optionId": "r"}]});
        assert_eq!(chosen(&msg, "read").as_deref(), Some("r"));
        assert_eq!(chosen(&msg, "full").as_deref(), Some("a"));
    }

    #[test]
    fn steps_are_counted_in_words() {
        let s = |k: &str| Step { id: "1".into(), title: "Read a".into(), kind: k.into(), ok: Some(true) };
        assert_eq!(said_steps(&[s("read"), s("read")]).unwrap()["said"], "Read 2 files");
        assert_eq!(said_steps(&[s("execute")]).unwrap()["said"], "Ran 1 check");
        assert!(said_steps(&[]).is_none());
    }
}
