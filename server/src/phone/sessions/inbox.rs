use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

use super::store::{self, now, project};

const KEEP: u64 = 2 << 20;
const PAGE: usize = 100;

static FILES: Mutex<()> = Mutex::new(());

pub fn dir(data: &Path) -> PathBuf {
    data.join("phone")
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn write_json(path: &Path, v: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = super::super::studio::write_atomic(path, v.to_string().as_bytes(), None);
}

pub fn change(data: &Path, name: &str, edit: impl FnOnce(&mut Value)) {
    let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir(data).join(name);
    let mut v = read_json(&path);
    edit(&mut v);
    write_json(&path, &v);
}

pub fn state(data: &Path, name: &str) -> Value {
    let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
    read_json(&dir(data).join(name))
}

pub fn owner_of(owners: &Value, session: &str) -> String {
    owners[session].as_str().unwrap_or_default().to_string()
}

pub fn record(data: &Path, line: Value) {
    let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir(data).join("history.jsonl");
    let _ = std::fs::create_dir_all(dir(data));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > KEEP)
        && let Some(text) = store::tail(&path, KEEP / 2)
    {
        let _ = super::super::studio::write_atomic(&path, text.as_bytes(), None);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
}

pub fn drop_owner(data: &Path, owner: &str) {
    let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir(data).join("history.jsonl");
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let theirs = |l: &str| serde_json::from_str::<Value>(l).is_ok_and(|v| v["owner"].as_str().unwrap_or_default() == owner);
    let kept: String = text.lines().filter(|l| !theirs(l)).map(|l| format!("{l}\n")).collect();
    let _ = super::super::studio::write_atomic(&path, kept.as_bytes(), None);
}

pub fn lines(data: &Path) -> Vec<Value> {
    let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let text = std::fs::read_to_string(dir(data).join("history.jsonl")).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

pub fn choice_kind(msg: &Value, option: &str) -> String {
    msg["options"].as_array().into_iter().flatten().find(|o| o["optionId"] == option).and_then(|o| o["kind"].as_str()).unwrap_or_default().to_string()
}

pub fn is_question(msg: &Value) -> bool {
    msg["toolCall"]["_meta"]["vouy"]["question"] == true
}

pub fn code_of(msg: &Value) -> Option<String> {
    let raw = &msg["toolCall"]["rawInput"];
    ["command", "path", "url", "query"].iter().find_map(|k| raw[*k].as_str()).map(|s| s.chars().take(300).collect())
}

pub fn answered_line(owner: &str, session: &str, cwd: &str, title: Option<&str>, msg: &Value, option: &str, by: &str) -> Value {
    let kind = choice_kind(msg, option);
    let (what, text) = if is_question(msg) {
        ("answered", "You answered")
    } else if kind.starts_with("allow") {
        ("allowed", if kind == "allow_always" { "You always allow this" } else { "You allowed" })
    } else {
        ("denied", "You didn't allow")
    };
    let code = if is_question(msg) {
        let picked = option.strip_prefix("__text__:").map(str::to_string).or_else(|| msg["options"].as_array().into_iter().flatten().find(|o| o["optionId"] == option).and_then(|o| o["name"].as_str()).map(str::to_string));
        picked.map(|p| p.chars().take(300).collect::<String>())
    } else {
        code_of(msg)
    };
    json!({"owner": owner, "at": now(), "session": session, "title": title, "project": project(cwd), "cwd": cwd, "what": what, "text": text, "code": code, "by": by})
}

pub fn ended_line(owner: &str, session: &str, cwd: &str, title: Option<&str>, got: &Result<Value, String>, turn: &store::Turn) -> Value {
    let stopped = got.as_ref().is_ok_and(|v| v["stopReason"] == "cancelled");
    let (what, text, why) = match got {
        Err(e) => ("failed", "Failed".to_string(), Some(turn.why.clone().unwrap_or_else(|| e.lines().next().unwrap_or_default().chars().take(200).collect()))),
        Ok(_) if stopped => ("stopped", "You stopped it".to_string(), None),
        Ok(_) if turn.why.is_some() => ("failed", "Failed".to_string(), turn.why.clone()),
        Ok(_) if turn.files > 0 => ("finished", format!("Finished, {} {} changed", turn.files, if turn.files == 1 { "file" } else { "files" }), None),
        Ok(_) => ("finished", match turn.seconds {
            Some(s) if s < 120 => format!("Finished in {s} seconds"),
            Some(s) => format!("Finished in {} minutes", s.div_ceil(60)),
            None => "Finished".to_string(),
        }, None),
    };
    let hint = turn.hint.as_deref().filter(|_| what == "failed").and_then(missing).map(|m| m.unwrap_or_default());
    json!({"owner": owner, "at": now(), "session": session, "title": title, "project": project(cwd), "cwd": cwd, "what": what, "text": text, "code": null, "seconds": turn.seconds, "files": turn.files, "why": why, "missing": hint})
}

pub fn page(all: &[Value], owner: &str, what: Option<&str>, before: Option<u64>) -> Value {
    let mut items: Vec<Value> = all
        .iter()
        .rev()
        .filter(|l| l["owner"].as_str().unwrap_or_default() == owner)
        .filter(|l| what.is_none_or(|w| l["what"] == w))
        .filter(|l| before.is_none_or(|b| l["at"].as_u64().unwrap_or(0) < b))
        .take(PAGE + 1)
        .cloned()
        .collect();
    let more = items.len() > PAGE;
    items.truncate(PAGE);
    for i in &mut items {
        if let Some(o) = i.as_object_mut() {
            o.remove("owner");
            o.remove("cwd");
            o.remove("missing");
        }
    }
    json!({"items": items, "more": more})
}

fn quoted(text: &str) -> Option<String> {
    let start = text.find(['\'', '"', '`'])?;
    let mark = text[start..].chars().next()?;
    let rest = &text[start + mark.len_utf8()..];
    let name = &rest[..rest.find(mark)?];
    good_name(name)
}

fn good_name(name: &str) -> Option<String> {
    let name = name.trim();
    let ok = !name.is_empty() && name.len() <= 80 && name.chars().all(|c| c.is_ascii_alphanumeric() || "@/._-:".contains(c));
    ok.then(|| name.to_string())
}

pub fn missing(why: &str) -> Option<Option<String>> {
    let low = why.to_lowercase();
    if let Some(i) = low.find("no module named") {
        return Some(quoted(&why[i..]).or_else(|| why[i + 15..].split_whitespace().next().and_then(good_name)));
    }
    for mark in ["cannot find module", "cannot find package", "could not find package", "package not found", "module not found", "modulenotfounderror"] {
        if let Some(i) = low.find(mark) {
            let next = why.get(i + mark.len()..).and_then(|r| r.split_whitespace().next()).map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '@'));
            return Some(quoted(&why[i..]).or_else(|| next.filter(|w| !w.starts_with("no")).and_then(good_name)));
        }
    }
    if let Some(i) = low.find("command not found:") {
        return Some(why[i + 18..].split_whitespace().next().and_then(good_name));
    }
    if let Some(i) = low.find(": command not found") {
        return Some(why[..i].rsplit([' ', ':']).next().and_then(good_name));
    }
    if low.contains("is not installed") || low.contains("not installed") {
        return Some(quoted(why));
    }
    None
}

pub fn fix_for(why: Option<&str>, seen: Option<&str>) -> Value {
    let Some(why) = why.map(str::trim).filter(|w| !w.is_empty()) else { return Value::Null };
    let found = missing(why).or_else(|| seen.map(|s| Some(s.to_string()).filter(|s| !s.is_empty())));
    match found {
        Some(Some(name)) => json!({"label": "Install it", "prompt": format!("It stopped because {name} is missing. Install {name} the way this project installs its packages, then try again.")}),
        Some(None) => json!({"label": "Install it", "prompt": format!("It stopped because something is missing: {why} Install what is missing the way this project installs its packages, then try again.")}),
        None => json!({"label": "Try again", "prompt": format!("It stopped with this problem: {why} Try again.")}),
    }
}

pub fn failures(all: &[Value], owner: &str, dismissed: &Value, since: u64) -> Vec<Value> {
    let mut last: std::collections::HashMap<&str, &Value> = std::collections::HashMap::new();
    for l in all.iter().filter(|l| l["owner"].as_str().unwrap_or_default() == owner && matches!(l["what"].as_str(), Some("finished" | "failed" | "stopped"))) {
        last.insert(l["session"].as_str().unwrap_or_default(), l);
    }
    let mut out: Vec<Value> = last
        .into_values()
        .filter(|l| l["what"] == "failed")
        .filter(|l| {
            let at = l["at"].as_u64().unwrap_or(0);
            at >= since && dismissed[l["session"].as_str().unwrap_or_default()].as_u64().is_none_or(|d| d < at)
        })
        .map(|l| json!({"kind": "failed", "run": null, "session": l["session"], "title": l["title"], "project": l["project"], "cwd": l["cwd"], "what": "It stopped with a problem", "why": l["why"], "fix": fix_for(l["why"].as_str(), l["missing"].as_str()), "at": l["at"]}))
        .collect();
    out.sort_by_key(|v| std::cmp::Reverse(v["at"].as_u64().unwrap_or(0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(question: bool) -> Value {
        json!({"toolCall": {"kind": "execute", "rawInput": {"command": "git push origin main"}, "_meta": {"vouy": {"question": question}}},
               "options": [{"optionId": "allow_once", "kind": "allow_once", "name": "Allow"}, {"optionId": "reject_once", "kind": "reject_once", "name": "Don't allow"}, {"optionId": "q0", "kind": "allow_once", "name": "Keep it"}]})
    }

    #[test]
    fn missing_packages_get_installed_and_the_rest_tried_again() {
        assert_eq!(missing("ModuleNotFoundError: No module named 'pandas'"), Some(Some("pandas".into())));
        assert_eq!(missing("Error: Cannot find module \"@vitejs/plugin-react\""), Some(Some("@vitejs/plugin-react".into())));
        assert_eq!(missing("Cannot find module d3-scale"), Some(Some("d3-scale".into())));
        assert_eq!(missing("sh: 1: pnpm: command not found"), Some(Some("pnpm".into())));
        assert_eq!(missing("zsh: command not found: cargo-nextest"), Some(Some("cargo-nextest".into())));
        assert_eq!(missing("The engine stopped."), None);
        assert_eq!(fix_for(Some("No module named 'pandas'"), None)["label"], "Install it");
        assert!(fix_for(Some("No module named 'pandas'"), None)["prompt"].as_str().unwrap().contains("pandas"));
        assert_eq!(fix_for(Some("The provider said no."), None)["label"], "Try again");
        assert!(fix_for(Some("Invalid request"), Some("d3-scale"))["prompt"].as_str().unwrap().contains("Install d3-scale"));
        assert_eq!(fix_for(Some("Invalid request"), Some(""))["label"], "Install it");
        assert!(fix_for(None, None).is_null() && fix_for(Some(" "), None).is_null());
        let turn = store::Turn { hint: Some("Error: Cannot find module 'left-pad'".into()), why: Some("Invalid request".into()), ..Default::default() };
        let line = ended_line("", "s", "/w/a", None, &Ok(json!({})), &turn);
        assert_eq!(line["missing"], "left-pad");
    }

    #[test]
    fn history_lines_say_what_happened_and_page_by_owner() {
        let data = std::env::temp_dir().join(format!("vouy-inbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let a = answered_line("", "s1", "/w/aurora", Some("Release"), &ask(false), "allow_once", "Sam's iPhone");
        assert_eq!((a["what"].as_str(), a["code"].as_str(), a["project"].as_str()), (Some("allowed"), Some("git push origin main"), Some("aurora")));
        assert_eq!(answered_line("", "s1", "/w", None, &ask(false), "reject_once", "x")["what"], "denied");
        let q = answered_line("", "s1", "/w", None, &ask(true), "__text__:Keep the toggle", "x");
        assert_eq!((q["what"].as_str(), q["code"].as_str()), (Some("answered"), Some("Keep the toggle")));
        let turn = store::Turn { files: 3, seconds: Some(95), ..Default::default() };
        assert_eq!(ended_line("", "s2", "/w/a", None, &Ok(json!({"stopReason": "end_turn"})), &turn)["text"], "Finished, 3 files changed");
        assert_eq!(ended_line("", "s2", "/w/a", None, &Ok(json!({"stopReason": "end_turn"})), &store::Turn { seconds: Some(41), ..Default::default() })["text"], "Finished in 41 seconds");
        assert_eq!(ended_line("", "s2", "/w/a", None, &Ok(json!({"stopReason": "cancelled"})), &turn)["what"], "stopped");
        let failed = ended_line("u1", "s3", "/w/tides", Some("Rain"), &Err("The engine stopped.".into()), &store::Turn::default());
        assert_eq!(failed["why"], "The engine stopped.");
        for l in [a, q, failed.clone()] {
            record(&data, l);
        }
        let all = lines(&data);
        assert_eq!(all.len(), 3);
        let mine = page(&all, "", None, None);
        assert_eq!(mine["items"].as_array().unwrap().len(), 2);
        assert_eq!(mine["items"][0]["what"], "answered");
        assert!(mine["items"][0].get("owner").is_none());
        assert_eq!(page(&all, "", Some("allowed"), None)["items"].as_array().unwrap().len(), 1);
        assert_eq!(failures(&all, "u1", &json!({}), 0).len(), 1);
        assert_eq!(failures(&all, "u1", &json!({"s3": now() + 1}), 0).len(), 0);
        assert_eq!(failures(&all, "", &json!({}), 0).len(), 0);
        assert_eq!(failures(&all, "u1", &json!({}), 0)[0]["fix"]["label"], "Try again");
        change(&data, "owners.json", |v| v["s3"] = json!("u1"));
        assert_eq!(owner_of(&state(&data, "owners.json"), "s3"), "u1");
        let _ = std::fs::remove_dir_all(&data);
    }
}
