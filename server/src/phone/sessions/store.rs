use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const TAIL: u64 = 512 << 10;

#[derive(Clone, Debug, Default)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub updated: u64,
}

pub fn root(home: &Path) -> PathBuf {
    home.join(".vouy/sessions/v2")
}

pub fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

pub fn project(cwd: &str) -> String {
    cwd.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string()
}

pub fn secs(ms: u64) -> u64 {
    if ms > 100_000_000_000 { ms / 1000 } else { ms }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn internal(cwd: &str, title: &str) -> bool {
    cwd.contains("/.vouy/internal") || title.starts_with("INSTANT ") || title.starts_with("You are Glide") || title.starts_with("You are Vouy")
}

pub fn tasks(home: &Path) -> Vec<Task> {
    let Ok(text) = std::fs::read_to_string(root(home).join("index.jsonl")) else { return vec![] };
    let (mut rows, mut gone): (HashMap<String, Task>, HashSet<String>) = (HashMap::new(), HashSet::new());
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let id = v["id"].as_str().unwrap_or_default().to_string();
        if id.is_empty() || v["op"] == "opened" {
            continue;
        }
        if v["op"] == "del" {
            rows.remove(&id);
            gone.insert(id);
            continue;
        }
        if gone.contains(&id) && !id.starts_with("imp-") {
            continue;
        }
        if v["role"].as_str().is_some_and(|r| r != "root") {
            continue;
        }
        let (title, cwd) = (v["title"].as_str().unwrap_or_default().to_string(), v["workspace"].as_str().unwrap_or_default().to_string());
        if internal(&cwd, &title) {
            continue;
        }
        let updated = secs(v["updated"].as_u64().unwrap_or(0));
        rows.insert(id.clone(), Task { id, title, cwd, updated });
    }
    let mut all: Vec<Task> = rows.into_values().collect();
    all.sort_by(|a, b| b.updated.cmp(&a.updated));
    all
}

pub fn log_path(home: &Path, id: &str) -> Option<PathBuf> {
    safe_id(id).then(|| root(home).join(id).join("log.jsonl"))
}

pub fn tail(path: &Path, most: u64) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = len.saturating_sub(most);
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut buf = Vec::new();
    f.take(most).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    Some(if from > 0 { text.split_once('\n').map(|(_, r)| r.to_string()).unwrap_or_default() } else { text })
}

pub fn visible(raw: &str) -> &str {
    let mut text = raw.trim();
    loop {
        let Some(tag) = ["environment_context", "pasted_content", "ide_opened_file", "vouy-command", "system-reminder", "user_instructions"]
            .into_iter()
            .find(|tag| text.strip_prefix('<').and_then(|s| s.strip_prefix(tag)).is_some_and(|t| t.starts_with(['>', ' ', '\n'])))
        else {
            break;
        };
        let Some((_, rest)) = text.split_once(&format!("</{tag}>")) else { return "" };
        text = rest.trim();
    }
    if let Some((_, after)) = text.split_once("## My request:") {
        return after.trim();
    }
    text
}

fn lines_diff(old: &str, new: &str) -> (u64, u64) {
    let mut count: HashMap<&str, i64> = HashMap::new();
    for l in old.lines() {
        *count.entry(l).or_default() += 1;
    }
    let mut added = 0;
    for l in new.lines() {
        match count.get_mut(l) {
            Some(n) if *n > 0 => *n -= 1,
            _ => added += 1,
        }
    }
    (added, count.values().filter(|n| **n > 0).sum::<i64>() as u64)
}

fn changed_by(tool: &str, args: &Value) -> Option<(u64, u64)> {
    match tool {
        "edit_file" => {
            let mut all = vec![(args["old_string"].as_str(), args["new_string"].as_str())];
            all.extend(args["edits"].as_array().into_iter().flatten().map(|e| (e["old_string"].as_str(), e["new_string"].as_str())));
            let (mut a, mut r) = (0, 0);
            for (old, new) in all.into_iter().filter_map(|(o, n)| Some((o?, n?))) {
                let (x, y) = lines_diff(old, new);
                (a, r) = (a + x, r + y);
            }
            Some((a, r))
        }
        "write_file" => Some((args["content"].as_str()?.lines().count() as u64, 0)),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    pub started: Option<u64>,
    pub files: u64,
    pub added: Option<u64>,
    pub removed: Option<u64>,
    pub why: Option<String>,
    pub seconds: Option<u64>,
    pub ended: bool,
    pub hint: Option<String>,
}

fn failure_words(f: &Value) -> Option<String> {
    let words = f.as_str().map(str::to_string).or_else(|| f["message"].as_str().map(str::to_string)).or_else(|| f["kind"].as_str().map(str::to_string))?;
    let line = words.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim().chars().take(200).collect::<String>();
    if line.is_empty() {
        return None;
    }
    if line.contains(char::is_whitespace) {
        return Some(line);
    }
    let words = line.replace(['_', '-'], " ");
    let mut c = words.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect())
}

pub fn last_turn(text: &str) -> Turn {
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().rposition(|l| l.contains("\"kind\":\"turn_started\"")) else { return Turn::default() };
    let mut t = Turn::default();
    let (mut calls, mut results): (HashMap<String, (String, Value)>, HashMap<String, Value>) = (HashMap::new(), HashMap::new());
    let mut files: HashSet<String> = HashSet::new();
    let mut exact = (0u64, 0u64, false);
    for line in &lines[start..] {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["kind"] == "turn_started" {
            t.started = v["ts"].as_u64().map(secs);
            continue;
        }
        let d = &v["data"];
        match v["type"].as_str().unwrap_or_default() {
            "tool_call" => {
                let args = d["arguments_json"].as_str().and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
                calls.insert(d["call_id"].as_str().unwrap_or_default().into(), (d["tool_name"].as_str().unwrap_or_default().into(), args));
            }
            "tool_result" => {
                let p = &d["committed_file_presentation"];
                if let (Some(a), Some(r)) = (p["additions"].as_u64(), p["deletions"].as_u64()) {
                    exact = (exact.0 + a, exact.1 + r, true);
                }
                let out = ["preview", "output"].iter().find_map(|k| d[*k].as_str()).unwrap_or_default();
                t.hint = Some(out.chars().rev().take(2_000).collect::<Vec<_>>().into_iter().rev().collect()).filter(|o: &String| !o.trim().is_empty());
                results.insert(d["call_id"].as_str().unwrap_or_default().into(), d.clone());
            }
            "model_call" => t.why = (d["outcome"] != "completed").then(|| failure_words(&d["failure"])).flatten().or(t.why.filter(|_| d["outcome"] != "completed")),
            "turn_end" => {
                t.ended = true;
                for f in d["files"].as_array().into_iter().flatten() {
                    if matches!(f["action"].as_str(), Some("write" | "edit" | "delete" | "rename" | "copy")) && f["status"].as_str().is_none_or(|s| s == "success") {
                        files.insert(f["path"].as_str().unwrap_or_default().into());
                    }
                }
                let s = &d["turn_summary"];
                t.seconds = s["turn_duration_ms"].as_u64().map(|ms| ms.div_ceil(1000));
            }
            _ => {}
        }
    }
    t.files = files.len() as u64;
    if exact.2 {
        (t.added, t.removed) = (Some(exact.0), Some(exact.1));
    } else {
        let (mut a, mut r, mut any) = (0, 0, false);
        for (id, (tool, args)) in &calls {
            let ok = results.get(id).is_some_and(|res| res["status"].as_str().is_none_or(|s| s == "success"));
            if let Some((x, y)) = changed_by(tool, args).filter(|_| ok) {
                (a, r, any) = (a + x, r + y, true);
            }
        }
        (t.added, t.removed) = if any || t.ended { (Some(a), Some(r)) } else { (None, None) };
    }
    t
}

pub fn turn_of(home: &Path, id: &str) -> Turn {
    log_path(home, id).and_then(|p| tail(&p, TAIL)).map(|t| last_turn(&t)).unwrap_or_default()
}

pub fn marks_path(home: &Path) -> PathBuf {
    home.join(".vouy/tasks.json")
}

pub fn marks(home: &Path) -> Value {
    std::fs::read_to_string(marks_path(home)).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

pub fn marked(v: &Value, key: &str) -> HashSet<String> {
    v[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

pub fn save_marks(home: &Path, v: &Value) -> Result<(), String> {
    let path = marks_path(home);
    std::fs::create_dir_all(home.join(".vouy")).map_err(|e| e.to_string())?;
    super::super::studio::write_atomic(&path, serde_json::to_string_pretty(v).unwrap_or_default().as_bytes(), None)
}

pub fn hold_marks(home: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(home.join(".vouy")).ok()?;
    std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(home.join(".vouy/tasks.lock")).ok().filter(|f| f.lock().is_ok())
}

pub fn set_mark(home: &Path, key: &str, ids: &[String], on: bool) -> Result<(), String> {
    let _one = hold_marks(home);
    let mut v = marks(home);
    let mut set = marked(&v, key);
    for id in ids {
        if on { set.insert(id.clone()) } else { set.remove(id) };
    }
    let mut list: Vec<String> = set.into_iter().collect();
    list.sort();
    v[key] = json!(list);
    if key == "archived_threads" {
        if !v["archived_at"].is_object() {
            v["archived_at"] = json!({});
        }
        for id in ids {
            if on {
                v["archived_at"][id] = json!(now());
            } else if let Some(o) = v["archived_at"].as_object_mut() {
                o.remove(id);
            }
        }
    }
    save_marks(home, &v)
}

fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for b in bytes {
        crc ^= *b as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0x82f6_3b78 } else { crc >> 1 };
        }
    }
    !crc
}

pub fn index_line(body: &Value) -> String {
    let text = body.to_string();
    let open = &text[..text.len() - 1];
    format!("{open},\"crc\":\"{:08x}\"}}\n", crc32c(open.as_bytes()))
}

pub fn erase(home: &Path, ids: &[String]) -> Result<usize, String> {
    let ids: Vec<&String> = ids.iter().filter(|id| safe_id(id)).collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let lines: String = ids.iter().map(|id| index_line(&json!({"op": "del", "id": id, "ts": stamp}))).collect();
    let index = root(home).join("index.jsonl");
    let mut f = std::fs::OpenOptions::new().create(true).read(true).append(true).open(&index).map_err(|_| "The task list could not be changed.".to_string())?;
    let mut lead = String::new();
    if f.metadata().map(|m| m.len()).unwrap_or(0) > 0 {
        let mut last = [0u8; 1];
        if f.seek(SeekFrom::End(-1)).is_ok() && f.read_exact(&mut last).is_ok() && last[0] != b'\n' {
            lead.push('\n');
        }
    }
    f.write_all(format!("{lead}{lines}").as_bytes()).map_err(|_| "The task list could not be changed.".to_string())?;
    for id in &ids {
        let _ = std::fs::remove_dir_all(root(home).join(id));
        for part in ["turns", "phone"] {
            let _ = std::fs::remove_file(home.join(".vouy/checkpoints").join(part).join(format!("{id}.json")));
        }
    }
    Ok(ids.len())
}

pub fn strip(home: &Path, ids: &[String]) {
    let index = root(home).join("index.jsonl");
    for _ in 0..5 {
        let Ok(text) = std::fs::read_to_string(&index) else { return };
        let gone = |l: &str| serde_json::from_str::<Value>(l).is_ok_and(|v| v["id"].as_str().is_some_and(|id| ids.iter().any(|i| i == id)));
        let kept: String = text.lines().filter(|l| !gone(l)).map(|l| format!("{l}\n")).collect();
        if !text.lines().any(gone) {
            return;
        }
        let tmp = index.with_extension(format!("strip{}", std::process::id()));
        if std::fs::write(&tmp, &kept).is_err() {
            return;
        }
        if std::fs::metadata(&index).is_ok_and(|m| m.len() == text.len() as u64) && std::fs::rename(&tmp, &index).is_ok() {
            return;
        }
        let _ = std::fs::remove_file(&tmp);
    }
}

pub fn conversation(home: &Path, id: &str) -> Vec<(bool, String, u64)> {
    let Some(path) = log_path(home, id) else { return vec![] };
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    text.lines()
        .filter(|l| l.contains("\"type\":\"user\"") || l.contains("\"type\":\"assistant\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| {
            let mine = v["type"] == "user";
            let raw = v["data"]["text"].as_str()?;
            let words = if mine { visible(raw) } else { raw }.trim().to_string();
            (!words.is_empty()).then(|| (mine, words, secs(v["ts"].as_u64().unwrap_or(0))))
        })
        .collect()
}

pub fn first_prompt(home: &Path, id: &str) -> Option<String> {
    let mut head = Vec::new();
    std::fs::File::open(log_path(home, id)?).ok()?.take(96 << 10).read_to_end(&mut head).ok()?;
    String::from_utf8_lossy(&head).lines()
        .filter(|l| l.contains("\"type\":\"user\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["data"]["text"].as_str().map(|t| visible(t).lines().next().unwrap_or_default().trim().chars().take(60).collect::<String>()))
        .find(|t| !t.is_empty() && !t.starts_with('<'))
}

pub fn keep_turns(log: &str, turns: u64) -> Option<String> {
    let mut out = String::new();
    let mut seen = 0u64;
    for line in log.split_inclusive('\n') {
        if line.contains("\"kind\":\"turn_started\"") {
            seen += 1;
            if seen > turns {
                return Some(out);
            }
        }
        out.push_str(line);
    }
    (seen >= turns).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vouy-sessions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(root(&d)).unwrap();
        d
    }

    #[test]
    fn pins_made_at_once_are_all_kept() {
        let home = temp("pins");
        let all: Vec<_> = (0..8).map(|n| {
            let home = home.clone();
            std::thread::spawn(move || set_mark(&home, "pinned_threads", &[format!("s{n}")], true).unwrap())
        }).collect();
        for t in all {
            t.join().unwrap();
        }
        assert_eq!(marked(&marks(&home), "pinned_threads").len(), 8);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn the_index_keeps_the_last_word_and_forgets_deleted_tasks() {
        let home = temp("index");
        let put = |id: &str, title: &str, t: u64| index_line(&json!({"op": "put", "id": id, "role": "root", "workspace": "/work/aurora", "title": title, "updated": t}));
        let text = [put("a", "old", 1_000), put("b", "Release 0.4.2", 2_000_000_000_000), put("a", "Fix the login redirect", 1_900_000_000_000), put("c", "x", 5), index_line(&json!({"op": "put", "id": "k", "role": "child", "title": "helper"}))].concat();
        std::fs::write(root(&home).join("index.jsonl"), text).unwrap();
        std::fs::create_dir_all(root(&home).join("c")).unwrap();
        assert_eq!(erase(&home, &["c".into(), "../x".into()]).unwrap(), 1);
        std::fs::write(root(&home).join("index.jsonl"), std::fs::read_to_string(root(&home).join("index.jsonl")).unwrap() + &put("c", "late write", 9)).unwrap();
        let all = tasks(&home);
        assert_eq!(all.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Release 0.4.2", "Fix the login redirect"]);
        assert_eq!(all[0].updated, 2_000_000_000);
        assert!(!root(&home).join("c").exists());
        assert_eq!(index_line(&json!({"op": "del", "id": "a", "ts": 1})), "{\"op\":\"del\",\"id\":\"a\",\"ts\":1,\"crc\":\"%\"}\n".replace('%', &format!("{:08x}", crc32c(b"{\"op\":\"del\",\"id\":\"a\",\"ts\":1"))));
        assert_eq!(crc32c(b"123456789"), 0xe306_9283);
    }

    #[test]
    fn the_last_turn_says_what_it_changed_and_why_it_failed() {
        let line = |v: Value| format!("{v}\n");
        let log = [
            line(json!({"kind": "turn_started", "turn": 1, "ts": 1_000_000})),
            line(json!({"kind": "item", "type": "user", "data": {"text": "old"}})),
            line(json!({"kind": "turn_started", "turn": 2, "ts": 1_798_712_400_000u64})),
            line(json!({"kind": "item", "type": "tool_call", "data": {"call_id": "c1", "tool_name": "edit_file", "arguments_json": "{\"path\":\"a.rs\",\"old_string\":\"a\\nb\",\"new_string\":\"a\\nc\\nd\"}"}})),
            line(json!({"kind": "item", "type": "tool_result", "data": {"call_id": "c1", "status": "success"}})),
            line(json!({"kind": "item", "type": "tool_call", "data": {"call_id": "c2", "tool_name": "write_file", "arguments_json": "{\"path\":\"b.md\",\"content\":\"x\\ny\"}"}})),
            line(json!({"kind": "item", "type": "tool_result", "data": {"call_id": "c2", "status": "error", "preview": "No module named 'yaml'"}})),
            line(json!({"kind": "item", "type": "model_call", "data": {"outcome": "failed", "failure": {"message": "Cannot find module d3-scale\nmore"}}})),
            line(json!({"kind": "item", "type": "turn_end", "data": {"files": [{"path": "a.rs", "action": "edit", "status": "success"}, {"path": "a.rs", "action": "edit", "status": "success"}, {"path": "c.rs", "action": "read"}], "turn_summary": {"turn_duration_ms": 40_200}}})),
        ]
        .concat();
        let t = last_turn(&log);
        assert_eq!(t, Turn { started: Some(1_798_712_400), files: 1, added: Some(2), removed: Some(1), why: Some("Cannot find module d3-scale".into()), seconds: Some(41), ended: true, hint: Some("No module named 'yaml'".into()) });
        let exact = log.clone() + &line(json!({"kind": "item", "type": "tool_result", "data": {"call_id": "c3", "status": "success", "committed_file_presentation": {"additions": 7, "deletions": 3}}}));
        assert_eq!(last_turn(&exact).added, Some(7));
        assert_eq!(keep_turns(&log, 1).unwrap().lines().count(), 2);
        assert_eq!(failure_words(&json!("invalid_request")).as_deref(), Some("Invalid request"));
        assert!(keep_turns(&log, 3).is_none());
        assert_eq!(visible("<system-reminder>x</system-reminder>\nship it"), "ship it");
    }

    #[test]
    fn marks_go_on_and_off() {
        let home = temp("marks");
        set_mark(&home, "archived_threads", &["a".into(), "b".into()], true).unwrap();
        set_mark(&home, "archived_threads", &["a".into()], false).unwrap();
        let v = marks(&home);
        assert_eq!(marked(&v, "archived_threads"), HashSet::from(["b".to_string()]));
        assert!(v["archived_at"]["b"].as_u64().is_some() && v["archived_at"]["a"].is_null());
    }
}
