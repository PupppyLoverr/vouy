use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Place, engine, lines, plain_line, project, projects, read_text, run, text, vouy};
use crate::phone::Answer;

const FILES: [&str; 3] = [".vouy/hooks.json", ".claude/settings.json", ".claude/settings.local.json"];

fn neutral(at: &Place) -> Result<PathBuf, String> {
    let dir = vouy(at).join("cache").join("hooks-here");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn hook(at: &Place, cwd: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = engine(at, cwd);
    c.arg("hook").args(args);
    run(c)
}

fn listed(at: &Place, cwd: &Path) -> Result<Value, String> {
    let said = hook(at, cwd, &["list", "--json"])?;
    serde_json::from_str(said.trim()).map_err(|_| "The hook list can't be read.".to_string())
}

fn thing(matcher: &str) -> String {
    let m = matcher.to_ascii_lowercase();
    if m.is_empty() || m == "*" || m == ".*" {
        "step".into()
    } else if ["shell", "bash", "run_command", "exec"].iter().any(|k| m.contains(k)) {
        "command".into()
    } else if ["edit", "write", "patch"].iter().any(|k| m.contains(k)) {
        "edit".into()
    } else {
        format!("use of {matcher}")
    }
}

pub fn when(event: &str, matcher: &str) -> String {
    match event {
        "Stop" => "When a task is done".into(),
        "SubagentStop" => "When a helper is done".into(),
        "PreToolUse" => format!("Before each {}", thing(matcher)),
        "PostToolUse" => format!("After each {}", thing(matcher)),
        "UserPromptSubmit" => "When you send a message".into(),
        "SessionStart" => "When a task starts".into(),
        "SessionEnd" => "When a task ends".into(),
        "Notification" => "When Vouy needs you".into(),
        "PreCompact" => "Before a chat is shortened".into(),
        other => other.into(),
    }
}

fn script(dir: &Path, command: &str) -> Option<(String, PathBuf)> {
    let first = command.split_whitespace().next()?.trim_matches(['"', '\'']);
    if first.starts_with('/') || first.starts_with('-') || !first.contains('/') {
        return None;
    }
    let path = dir.join(first).canonicalize().ok()?;
    let base = dir.canonicalize().ok()?;
    let rel = path.strip_prefix(&base).ok()?.to_string_lossy().into_owned();
    path.is_file().then_some((rel, path))
}

fn row(h: &Value, place: Option<&str>) -> Value {
    let s = |k: &str| h[k].as_str().unwrap_or_default();
    json!({"id": s("id"), "when": when(s("event"), s("matcher")), "event": s("event"), "command": s("command"), "project": place, "on": s("status") != "disabled", "state": s("status")})
}

fn waiting_servers(at: &Place, dir: &Path) -> Vec<String> {
    if !dir.join(".mcp.json").is_file() {
        return Vec::new();
    }
    let mut c = engine(at, dir);
    c.args(["mcp", "list", "--json"]);
    let v: Value = run(c).ok().and_then(|t| serde_json::from_str(t.trim()).ok()).unwrap_or_default();
    v["servers"].as_array().into_iter().flatten().filter(|s| s["source"] == "project" && s["status"] == "waiting_for_approval").filter_map(|s| s["name"].as_str().map(str::to_string)).collect()
}

fn hooked(dir: &Path) -> bool {
    FILES.iter().any(|f| dir.join(f).is_file())
}

fn problems(v: &Value) -> Vec<String> {
    v["problems"].as_array().into_iter().flatten().map(|p| {
        let file = p["file"].as_str().unwrap_or_default().rsplit('/').next().unwrap_or_default().to_string();
        format!("{file}: {}", plain_line(p["message"].as_str().unwrap_or("can't be read")))
    }).collect()
}

fn hooks(at: &Place) -> Result<Value, String> {
    let mine = listed(at, &neutral(at)?)?;
    let mut items: Vec<Value> = mine["hooks"].as_array().into_iter().flatten().filter(|h| h["layer"] == "profile").map(|h| row(h, None)).collect();
    let mut asks = Vec::new();
    let mut trouble = problems(&mine);
    for (name, dir) in projects(at).into_iter().filter(|(_, d)| hooked(d)) {
        let v = match listed(at, &dir) {
            Ok(v) => v,
            Err(e) => {
                trouble.push(format!("{name}: {e}"));
                continue;
            }
        };
        trouble.extend(problems(&v).into_iter().map(|p| format!("{name}, {p}")));
        let mut servers: Option<Vec<String>> = None;
        for h in v["hooks"].as_array().into_iter().flatten().filter(|h| h["layer"] != "profile") {
            if h["status"] == "waiting" {
                let also = servers.get_or_insert_with(|| waiting_servers(at, &dir)).clone();
                let found = script(&dir, h["command"].as_str().unwrap_or_default());
                let count = found.as_ref().and_then(|(_, p)| read_text(p).ok()).map(|(t, _)| lines(&t));
                asks.push(json!({"project": name, "id": h["id"], "when": when(h["event"].as_str().unwrap_or_default(), h["matcher"].as_str().unwrap_or_default()), "event": h["event"], "command": h["command"], "script": found.map(|f| f.0), "lines": count, "servers": also}));
            } else {
                items.push(row(h, Some(&name)));
            }
        }
    }
    trouble.dedup();
    Ok(json!({"on": mine["enabled"].as_bool().unwrap_or(false), "asks": asks, "items": items, "problems": trouble}))
}

fn project_hook(at: &Place, ask: &Value) -> Result<(PathBuf, Value), String> {
    let dir = project(at, text(ask, "project"))?;
    let v = listed(at, &dir)?;
    let h = v["hooks"].as_array().into_iter().flatten().find(|h| h["id"].as_str() == Some(text(ask, "hook"))).cloned().ok_or("That hook isn't there anymore.")?;
    Ok((dir, h))
}

fn safe_id(id: &str) -> Result<&str, String> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("That hook isn't there anymore.".into());
    }
    Ok(id)
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "hooks" => hooks(at),
        "hook_script" => {
            let (dir, h) = project_hook(at, ask)?;
            let (path, file) = script(&dir, h["command"].as_str().unwrap_or_default()).ok_or("This hook runs a command, not a script of the project.")?;
            let (body, cut) = read_text(&file)?;
            Ok(json!({"path": path, "lines": lines(&body), "text": body, "cut": cut}))
        }
        "hook_trust" => {
            let dir = if text(ask, "project").is_empty() { neutral(at)? } else { project(at, text(ask, "project"))? };
            hook(at, &dir, &["trust"]).map(|_| json!({}))
        }
        "hook_keep_off" => {
            let dir = project(at, text(ask, "project"))?;
            let v = listed(at, &dir)?;
            for h in v["hooks"].as_array().into_iter().flatten().filter(|h| h["layer"] != "profile" && h["status"] == "waiting") {
                hook(at, &dir, &["disable", safe_id(h["id"].as_str().unwrap_or_default())?])?;
            }
            Ok(json!({}))
        }
        "hook_set" => {
            let on = ask["on"].as_bool().ok_or("Say whether to turn it on or off.")?;
            let id = safe_id(text(ask, "hook"))?;
            let verb = if on { "enable" } else { "disable" };
            if !text(ask, "project").is_empty() {
                let (dir, _) = project_hook(at, ask)?;
                return hook(at, &dir, &[verb, id]).map(|_| json!({}));
            }
            let mut dirs = vec![neutral(at)?, at.work.clone()];
            dirs.extend(projects(at).into_iter().map(|p| p.1));
            for dir in dirs {
                hook(at, &dir, &[verb, id])?;
            }
            Ok(json!({}))
        }
        "hooks_on" => {
            let on = ask["on"].as_bool().ok_or("Say whether to turn hooks on or off.")?;
            let mut c = engine(at, &neutral(at)?);
            c.args(["config", "set", "experimental.hooks", if on { "true" } else { "false" }]);
            run(c).map(|_| json!({}))
        }
        _ => Err(crate::phone::unknown()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_read_in_plain_words() {
        assert_eq!(when("Stop", ""), "When a task is done");
        assert_eq!(when("PostToolUse", "edit_file"), "After each edit");
        assert_eq!(when("PreToolUse", "shell"), "Before each command");
        assert_eq!(when("PreToolUse", ""), "Before each step");
        let dir = std::env::temp_dir().join(format!("vouy-hooks-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(dir.join("scripts/check.sh"), "#!/bin/sh\necho ok\n").unwrap();
        assert_eq!(script(&dir, "./scripts/check.sh --fast").map(|s| s.0).as_deref(), Some("scripts/check.sh"));
        assert!(script(&dir, "../../etc/passwd").is_none() && script(&dir, "/bin/sh x").is_none() && script(&dir, "cargo fmt").is_none());
        assert!(safe_id("e6e10214a5f7").is_ok() && safe_id("--all").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
