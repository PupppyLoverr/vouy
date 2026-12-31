use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::accounts_store::{read_json, save_json, vouy};
use super::{Answer, Live, Place, helper, unknown};

const PER_TOOL: usize = 200;
const BIG: u64 = 20 << 20;
const TEXT: usize = 200_000;

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Claude,
    Codex,
    Cursor,
    OpenCode,
    Gemini,
    Aider,
}

pub const TOOLS: [Tool; 6] = [Tool::Claude, Tool::Codex, Tool::Cursor, Tool::OpenCode, Tool::Gemini, Tool::Aider];

impl Tool {
    pub fn id(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
            Tool::Cursor => "cursor",
            Tool::OpenCode => "opencode",
            Tool::Gemini => "gemini",
            Tool::Aider => "aider",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Codex => "Codex",
            Tool::Cursor => "Cursor",
            Tool::OpenCode => "OpenCode",
            Tool::Gemini => "Gemini CLI",
            Tool::Aider => "Aider",
        }
    }
}

pub struct Turn {
    pub user: String,
    pub assistant: String,
}

pub struct Chat {
    pub tool: Tool,
    pub key: String,
    pub title: String,
    pub workspace: String,
    pub updated: u64,
    pub turns: Vec<Turn>,
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    if matches!(verb, "bring" | "pick") && !at.admin() {
        return Err("Only an admin can bring chats in.".into());
    }
    let mut ask = ask.clone();
    ask["_machine"] = json!(super::accounts::machine());
    let answer = helper(at, &format!("imports.{verb}"), &ask).await?;
    if verb == "bring" {
        at.tell_all("sessions");
    }
    Ok(answer)
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "scan" => Ok(scan(&at.home, ask["_machine"].as_str().unwrap_or("this server"))),
        "bring" => {
            let ids: Vec<&str> = ask["tools"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let picked: Vec<Tool> = TOOLS.into_iter().filter(|t| ids.contains(&t.id())).collect();
            if picked.is_empty() {
                return Err("Pick at least one tool.".into());
            }
            set_picks(&at.home, |all| {
                for t in TOOLS {
                    all[t.id()] = json!(picked.contains(&t));
                }
            })?;
            bring(&at.home, &at.work, &picked)
        }
        "pick" => {
            let id = ask["tool"].as_str().unwrap_or_default();
            let t = TOOLS.into_iter().find(|t| t.id() == id).ok_or("Vouy can't bring chats from that tool.")?;
            let on = ask["on"].as_bool().ok_or("Say whether to bring it.")?;
            set_picks(&at.home, |all| all[t.id()] = json!(on))?;
            Ok(json!({"tool": t.id(), "on": on}))
        }
        "progress" => Ok(progress(&at.home)),
        _ => Err(unknown()),
    }
}

fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0x82F6_3B78 & mask);
        }
    }
    !crc
}

pub fn session_id(tool: Tool, key: &str) -> String {
    let mut h = Sha256::new();
    h.update(tool.id().as_bytes());
    h.update(b":");
    h.update(key.as_bytes());
    let hex: String = h.finalize().iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("imp-{}-{hex}", tool.id())
}

fn text_of(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.trim().to_string();
    }
    v.as_array().into_iter().flatten().filter_map(|item| {
        if let Some(s) = item.as_str() {
            return Some(s.trim().to_string());
        }
        let t = item["text"].as_str().or_else(|| item["content"].as_str())?;
        (item["type"] != "thinking" && !t.trim().is_empty()).then(|| t.trim().to_string())
    }).collect::<Vec<_>>().join("\n")
}

fn visible(raw: &str) -> &str {
    let mut text = raw.trim();
    let tags = ["environment_context", "environmentcontext", "pasted_content", "pastedcontent", "ide_opened_file", "vouy-command", "system-reminder", "user_instructions"];
    while let Some(tag) = tags.into_iter().find(|tag| text.strip_prefix('<').and_then(|s| s.strip_prefix(tag)).is_some_and(|tail| tail.starts_with(['>', ' ', '\n']))) {
        let Some((_, rest)) = text.split_once(&format!("</{tag}>")) else { return "" };
        text = rest.trim();
    }
    if let Some((_, tail)) = text.split_once("## My request:") {
        return tail.trim();
    }
    if text.starts_with("# AGENTS.md instructions") || text.starts_with("AGENTS.md instructions") {
        return "";
    }
    text
}

fn title(raw: &str, prompt: &str) -> String {
    let t = visible(raw);
    if t.len() >= 2 && t.len() <= 72 && !t.starts_with('{') {
        return t.to_string();
    }
    let line = visible(prompt).lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with(['<', '`', '#'])).unwrap_or("Imported chat");
    let mut out: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        out = out.rsplit_once(' ').map_or(out.clone(), |(a, _)| a.to_string());
        out.push('…');
    }
    out
}

fn walk(root: &Path, ext: &str, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || out.len() >= 5000 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        let p = e.path();
        if kind.is_dir() {
            walk(&p, ext, depth - 1, out);
        } else if kind.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

fn newest(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.sort_by_key(|p| std::cmp::Reverse(mtime(p)));
    files.truncate(PER_TOOL);
    files
}

fn mtime(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

fn read(p: &Path) -> Option<String> {
    let m = std::fs::symlink_metadata(p).ok()?;
    (m.is_file() && m.len() <= BIG).then(|| std::fs::read_to_string(p).ok()).flatten()
}

fn clip(s: String) -> String {
    if s.len() <= TEXT {
        return s;
    }
    let mut end = TEXT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n\n(cut here)", &s[..end])
}

#[derive(Default)]
struct Pairs {
    turns: Vec<Turn>,
    pending: Option<String>,
}

impl Pairs {
    fn user(&mut self, t: String) {
        if let Some(prev) = self.pending.take() {
            self.turns.push(Turn { user: prev, assistant: String::new() });
        }
        self.pending = Some(clip(t));
    }

    fn assistant(&mut self, t: String, join: bool) {
        if let Some(u) = self.pending.take() {
            self.turns.push(Turn { user: u, assistant: clip(t) });
        } else if join && let Some(last) = self.turns.last_mut() {
            if !last.assistant.is_empty() {
                last.assistant.push_str("\n\n");
            }
            last.assistant.push_str(&t);
            last.assistant = clip(std::mem::take(&mut last.assistant));
        }
    }

    fn done(mut self) -> Vec<Turn> {
        if let Some(u) = self.pending.take() {
            self.turns.push(Turn { user: u, assistant: String::new() });
        }
        self.turns
    }
}

fn chat(tool: Tool, path: &Path, raw_title: &str, workspace: String, turns: Vec<Turn>) -> Option<Chat> {
    let first = turns.first()?;
    Some(Chat { tool, key: path.to_string_lossy().into_owned(), title: title(raw_title, &first.user), workspace, updated: mtime(path).max(1), turns })
}

fn claude(home: &Path) -> (Vec<Chat>, Vec<String>) {
    let mut files = vec![];
    walk(&home.join(".claude/projects"), "jsonl", 3, &mut files);
    let (mut chats, mut projects) = (vec![], vec![]);
    for path in newest(files) {
        let Some(raw) = read(&path) else { continue };
        let (mut cwd, mut summary, mut p) = (String::new(), String::new(), Pairs::default());
        for line in raw.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            if cwd.is_empty() && let Some(c) = v["cwd"].as_str().filter(|s| !s.trim().is_empty()) {
                cwd = c.to_string();
            }
            if v["type"] == "summary" && let Some(s) = v["summary"].as_str() {
                summary = s.to_string();
            }
            let role = v["type"].as_str().or_else(|| v["message"]["role"].as_str()).unwrap_or("");
            let text = text_of(&v["message"]["content"]);
            match role {
                _ if text.is_empty() => {}
                "user" => p.user(text),
                "assistant" => p.assistant(text, true),
                _ => {}
            }
        }
        if !cwd.is_empty() {
            projects.push(cwd.clone());
        }
        chats.extend(chat(Tool::Claude, &path, &summary, cwd, p.done()));
    }
    (chats, projects)
}

fn codex(home: &Path) -> (Vec<Chat>, Vec<String>) {
    let mut files = vec![];
    walk(&home.join(".codex/sessions"), "jsonl", 5, &mut files);
    let (mut chats, mut projects) = (vec![], vec![]);
    for path in newest(files) {
        let Some(raw) = read(&path) else { continue };
        let (mut cwd, mut p) = (String::new(), Pairs::default());
        for line in raw.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            match v["type"].as_str() {
                Some("session_meta") => {
                    if let Some(c) = v["payload"]["cwd"].as_str().filter(|s| !s.trim().is_empty()) {
                        cwd = c.to_string();
                    }
                }
                Some("response_item") => {
                    let text = text_of(&v["payload"]["content"]);
                    match v["payload"]["role"].as_str() {
                        _ if text.is_empty() => {}
                        Some("user") => {
                            let t = visible(&text).to_string();
                            if !t.is_empty() {
                                p.user(t);
                            }
                        }
                        Some("assistant") => p.assistant(text, true),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if !cwd.is_empty() {
            projects.push(cwd.clone());
        }
        chats.extend(chat(Tool::Codex, &path, "", cwd, p.done()));
    }
    (chats, projects)
}

fn messages(p: &mut Pairs, list: &[Value], role: &str, users: &[&str], bots: &[&str]) {
    for m in list {
        let kind = m[role].as_str().or_else(|| m["role"].as_str()).unwrap_or("");
        let text = text_of(&m["content"]);
        if text.is_empty() {
            continue;
        }
        if users.contains(&kind) {
            p.user(text);
        } else if bots.contains(&kind) {
            p.assistant(text, false);
        }
    }
}

fn opencode(home: &Path) -> (Vec<Chat>, Vec<String>) {
    let mut files = vec![];
    for root in [".local/share/opencode/storage/session", ".opencode/sessions"] {
        walk(&home.join(root), "json", 4, &mut files);
    }
    let (mut chats, mut projects) = (vec![], vec![]);
    for path in newest(files) {
        let Some(v) = read(&path).and_then(|r| serde_json::from_str::<Value>(&r).ok()) else { continue };
        let cwd = v["directory"].as_str().or_else(|| v["cwd"].as_str()).or_else(|| v["path"]["cwd"].as_str()).unwrap_or_default().to_string();
        if !cwd.is_empty() {
            projects.push(cwd.clone());
        }
        let name = v["title"].as_str().unwrap_or_default();
        let mut p = Pairs::default();
        messages(&mut p, v["messages"].as_array().map_or(&[][..], Vec::as_slice), "role", &["user"], &["assistant"]);
        let mut turns = p.done();
        if turns.is_empty() && !name.is_empty() {
            turns.push(Turn { user: format!("Imported OpenCode session: {name}"), assistant: "Continue working from this imported project context.".into() });
        }
        chats.extend(chat(Tool::OpenCode, &path, name, cwd, turns));
    }
    (chats, projects)
}

fn gemini(home: &Path) -> (Vec<Chat>, Vec<String>) {
    let mut files = vec![];
    walk(&home.join(".gemini/tmp"), "json", 4, &mut files);
    let files = newest(files.into_iter().filter(|p| p.to_string_lossy().contains("chats")).collect());
    let mut chats = vec![];
    for path in files {
        let Some(v) = read(&path).and_then(|r| serde_json::from_str::<Value>(&r).ok()) else { continue };
        let Some(list) = v["messages"].as_array() else { continue };
        let mut p = Pairs::default();
        messages(&mut p, list, "type", &["user"], &["gemini", "model", "assistant"]);
        chats.extend(chat(Tool::Gemini, &path, "", String::new(), p.done()));
    }
    (chats, vec![])
}

fn file_url(raw: &str) -> String {
    let Some(rest) = raw.strip_prefix("file://") else { return raw.to_string() };
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn cursor(home: &Path) -> (Vec<Chat>, Vec<String>) {
    let mut projects = vec![];
    for root in [".config/Cursor/User/workspaceStorage", "Library/Application Support/Cursor/User/workspaceStorage"] {
        let Ok(rd) = std::fs::read_dir(home.join(root)) else { continue };
        for e in rd.flatten().take(PER_TOOL) {
            let Some(v) = read(&e.path().join("workspace.json")).and_then(|r| serde_json::from_str::<Value>(&r).ok()) else { continue };
            if let Some(folder) = v["folder"].as_str() {
                projects.push(file_url(folder));
            }
        }
    }
    (vec![], projects)
}

fn aider(home: &Path, work: &Path) -> (Vec<Chat>, Vec<String>) {
    let mut places = vec![home.join(".aider.chat.history.md")];
    places.extend(super::texts::projects(work).iter().map(|p| work.join(p).join(".aider.chat.history.md")));
    let (mut chats, mut projects) = (vec![], vec![]);
    for path in places {
        let Some(raw) = read(&path) else { continue };
        let (mut turns, mut user, mut answer) = (vec![], String::new(), String::new());
        for line in raw.lines() {
            if let Some(q) = line.strip_prefix("#### ") {
                if !user.is_empty() {
                    turns.push(Turn { user: clip(user.trim().into()), assistant: clip(answer.trim().into()) });
                }
                user = q.to_string();
                answer.clear();
            } else if !user.is_empty() && !line.starts_with("# aider chat started") {
                answer.push_str(line);
                answer.push('\n');
            }
        }
        if !user.is_empty() {
            turns.push(Turn { user: clip(user.trim().into()), assistant: clip(answer.trim().into()) });
        }
        let ws = path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if !turns.is_empty() {
            projects.push(ws.clone());
        }
        chats.extend(chat(Tool::Aider, &path, "", ws, turns));
    }
    (chats, projects)
}

pub fn find(tool: Tool, home: &Path, work: &Path) -> (Vec<Chat>, Vec<String>) {
    match tool {
        Tool::Claude => claude(home),
        Tool::Codex => codex(home),
        Tool::Cursor => cursor(home),
        Tool::OpenCode => opencode(home),
        Tool::Gemini => gemini(home),
        Tool::Aider => aider(home, work),
    }
}

fn root(home: &Path) -> PathBuf {
    vouy(home).join("sessions/v2")
}

fn there(home: &Path, tool: Tool, key: &str) -> bool {
    root(home).join(session_id(tool, key)).join("log.jsonl").is_file()
}

fn inside(work: &Path) -> impl Fn(&str) -> Option<PathBuf> + '_ {
    let base = std::fs::canonicalize(work).unwrap_or_else(|_| work.to_path_buf());
    move |p: &str| std::fs::canonicalize(p).ok().filter(|r| r.starts_with(&base) && r.is_dir())
}

pub fn place(work: &Path, original: &str) -> String {
    if let Some(p) = inside(work)(original) {
        return p.to_string_lossy().into_owned();
    }
    let name = Path::new(original).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let same = super::texts::projects(work).into_iter().find(|p| !name.is_empty() && *p == name);
    same.map_or_else(|| work.to_string_lossy().into_owned(), |p| work.join(p).to_string_lossy().into_owned())
}

fn projects_on_server(work: &Path, found: &[String], chats: &[Chat]) -> usize {
    let check = inside(work);
    let names: HashSet<String> = super::texts::projects(work).into_iter().collect();
    found.iter().map(String::as_str).chain(chats.iter().map(|c| c.workspace.as_str())).filter(|p| !p.is_empty())
        .filter_map(|p| check(p).map(|r| r.to_string_lossy().into_owned()).or_else(|| Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| names.contains(n))))
        .collect::<HashSet<_>>().len()
}

fn scan(home: &Path, machine: &str) -> Value {
    let work = std::env::var_os("VOUY_WORK").map(PathBuf::from).unwrap_or_default();
    let mut tools = vec![];
    let mut none = vec![];
    let picked = picks(home);
    for t in TOOLS {
        let (chats, found) = find(t, home, &work);
        let distinct: HashSet<&String> = found.iter().chain(chats.iter().map(|c| &c.workspace)).filter(|p| !p.is_empty()).collect();
        if chats.is_empty() && distinct.is_empty() {
            none.push(t.name());
            continue;
        }
        let fresh = chats.iter().filter(|c| !there(home, t, &c.key)).count();
        tools.push(json!({"id": t.id(), "name": t.name(), "chats": chats.len(), "projects": distinct.len(), "new": fresh, "on": picked[t.id()].as_bool().unwrap_or(fresh > 0 || (t == Tool::Cursor && !distinct.is_empty())), "picked": picked[t.id()].is_boolean()}));
    }
    json!({"machine": machine, "tools": tools, "none": none, "running": progress(home)["running"]})
}

fn picks_file(home: &Path) -> PathBuf {
    vouy(home).join("phone-import-picks.json")
}

fn picks(home: &Path) -> Value {
    let v = read_json(&picks_file(home));
    if v.is_object() { v } else { json!({}) }
}

fn set_picks(home: &Path, change: impl FnOnce(&mut Value)) -> Result<(), String> {
    super::knows::locked(&vouy(home), ".import-picks.lock", || {
        let mut all = picks(home);
        change(&mut all);
        save_json(&picks_file(home), &all, true)
    })
}

fn progress_file(home: &Path) -> PathBuf {
    vouy(home).join("phone-import.json")
}

fn progress(home: &Path) -> Value {
    let lock = vouy(home).join("phone-import.lock");
    let busy = std::fs::OpenOptions::new().write(true).open(&lock).ok().is_some_and(|f| match f.try_lock() {
        Ok(()) => f.unlock().is_err(),
        Err(_) => true,
    });
    let p = read_json(&progress_file(home));
    if !busy {
        return json!({"running": false, "tool": null, "done": 0, "total": 0});
    }
    json!({"running": true, "tool": p["tool"], "done": p["done"].as_u64().unwrap_or(0), "total": p["total"].as_u64().unwrap_or(0)})
}

fn line(head: &str, rest: &str) -> String {
    let body = format!("{{\"v\":1,{head}{rest}");
    format!("{body},\"crc\":\"{:08x}\"}}\n", crc32c(body.as_bytes()))
}

pub fn write(home: &Path, c: &Chat, workspace: &str) -> Result<String, String> {
    let id = session_id(c.tool, &c.key);
    let dir = root(home).join(&id);
    std::fs::create_dir_all(dir.join("blobs")).map_err(|e| e.to_string())?;
    std::fs::OpenOptions::new().create(true).append(true).open(dir.join("lock")).map_err(|e| e.to_string())?;
    let ts = c.updated;
    let mut seq = 0u64;
    let mut out = String::new();
    let mut add = |rest: String| {
        seq += 1;
        out.push_str(&line(&format!("\"seq\":{seq},\"ts\":{ts},"), &rest));
    };
    add(format!("\"kind\":\"session_created\",\"id\":{},\"workspace\":{},\"role\":\"root\",\"host\":\"app\"", json!(id), json!(workspace)));
    add(r#""kind":"set","key":"prefs","value":{"model":"vouy-import-default","effort":"auto","fast_mode":false}"#.into());
    add(r#""kind":"set","key":"permissions","value":{"schema_version":2,"next_generation":1,"rules":[]}"#.into());
    add(r#""kind":"set","key":"language","value":"und""#.into());
    for (i, t) in c.turns.iter().enumerate() {
        let turn = i + 1;
        add(format!("\"kind\":\"turn_started\",\"turn\":{turn}"));
        add(format!("\"kind\":\"item\",\"turn\":{turn},\"type\":\"user\",\"data\":{{\"text\":{},\"images\":[],\"work_id\":null}}", json!(t.user)));
        if !t.assistant.trim().is_empty() {
            add(format!("\"kind\":\"item\",\"turn\":{turn},\"type\":\"assistant\",\"data\":{{\"text\":{},\"standalone_response\":false}}", json!(t.assistant)));
        }
        add(format!("\"kind\":\"item\",\"turn\":{turn},\"type\":\"turn_end\",\"data\":{{\"files\":[]}}"));
        add(format!("\"kind\":\"turn_committed\",\"turn\":{turn}"));
    }
    add(format!("\"kind\":\"set\",\"key\":\"title\",\"value\":{}", json!(c.title)));
    add("\"kind\":\"closed\"".into());
    let pending = dir.join("import.pending");
    std::fs::write(&pending, out).map_err(|e| e.to_string())?;
    std::fs::rename(pending, dir.join("log.jsonl")).map_err(|e| e.to_string())?;
    let entry = format!("\"op\":\"put\",\"id\":{},\"role\":\"root\",\"host\":\"app\",\"title\":{},\"workspace\":{ws},\"origin\":{ws},\"created\":{ts},\"updated\":{ts},\"turns\":{},\"opened\":[0,0,0,0,0]", json!(id), json!(c.title), c.turns.len(), ws = json!(workspace));
    let body = format!("{{{entry}");
    let index_line = format!("{body},\"crc\":\"{:08x}\"}}\n", crc32c(body.as_bytes()));
    let path = root(home).join("index.jsonl");
    let guard = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(root(home).join("index.lock")).map_err(|e| e.to_string())?;
    guard.lock().map_err(|e| e.to_string())?;
    let ends_clean = std::fs::read(&path).map(|b| b.last().is_none_or(|l| *l == b'\n')).unwrap_or(true);
    let mut index = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| e.to_string())?;
    index.write_all(format!("{}{index_line}", if ends_clean { "" } else { "\n" }).as_bytes()).map_err(|e| e.to_string())?;
    drop(guard);
    Ok(id)
}

fn bring(home: &Path, work: &Path, picked: &[Tool]) -> Answer {
    std::fs::create_dir_all(root(home)).map_err(|e| e.to_string())?;
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(vouy(home).join("phone-import.lock")).map_err(|e| e.to_string())?;
    if lock.try_lock().is_err() {
        return Err("Chats are already being brought. Wait for that to finish.".into());
    }
    let held = super::Held(lock);
    let found: Vec<(Tool, Vec<Chat>, Vec<String>)> = picked.iter().map(|&t| {
        let (c, p) = find(t, home, work);
        (t, c, p)
    }).collect();
    let total: usize = found.iter().map(|f| f.1.len()).sum();
    let (mut done, mut brought, mut skipped, mut places) = (0usize, 0usize, 0usize, 0usize);
    for (tool, chats, projects) in &found {
        places += projects_on_server(work, projects, chats);
        for c in chats {
            if done % 10 == 0 {
                let _ = save_json(&progress_file(home), &json!({"tool": tool.name(), "done": done, "total": total}), false);
            }
            done += 1;
            if there(home, *tool, &c.key) {
                skipped += 1;
                continue;
            }
            write(home, c, &place(work, &c.workspace))?;
            brought += 1;
        }
    }
    let _ = std::fs::remove_file(progress_file(home));
    drop(held);
    Ok(json!({"brought": brought, "skipped": skipped, "projects": places}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(name: &str) -> (PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("vouy-imp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home/.vouy")).unwrap();
        std::fs::create_dir_all(d.join("work/aurora")).unwrap();
        (d.join("home"), d.join("work"))
    }

    #[test]
    fn brings_claude_chats_once_with_a_valid_log() {
        let (home, work) = dirs("claude");
        let proj = home.join(".claude/projects/-x-aurora");
        std::fs::create_dir_all(&proj).unwrap();
        let lines = [
            json!({"type": "user", "cwd": "/somewhere/else/aurora", "message": {"role": "user", "content": "<system-reminder>x</system-reminder>Fix the login test"}}),
            json!({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "thinking", "text": "hm"}, {"type": "text", "text": "Done. It passes now."}]}}),
        ];
        std::fs::write(proj.join("a.jsonl"), lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let s = scan(&home, "box");
        assert_eq!(s["tools"][0]["id"], "claude");
        assert_eq!(s["tools"][0]["new"], 1);
        assert!(s["none"].as_array().unwrap().iter().any(|n| n == "Aider"));
        let r = bring(&home, &work, &[Tool::Claude]).unwrap();
        assert_eq!(r["brought"], 1);
        assert_eq!(r["projects"], 1);
        assert_eq!(bring(&home, &work, &[Tool::Claude]).unwrap()["skipped"], 1);
        let id = session_id(Tool::Claude, &proj.join("a.jsonl").to_string_lossy());
        let log = std::fs::read_to_string(home.join(".vouy/sessions/v2").join(&id).join("log.jsonl")).unwrap();
        for line in log.lines() {
            let (body, crc) = line.rsplit_once(",\"crc\":\"").unwrap();
            assert_eq!(format!("{:08x}", crc32c(body.as_bytes())), &crc[..8]);
        }
        assert!(log.contains("Fix the login test") && !log.contains("\"hm\""));
        assert!(log.contains(&work.join("aurora").canonicalize().unwrap_or(work.join("aurora")).to_string_lossy().to_string()) || log.contains(&work.join("aurora").to_string_lossy().to_string()));
        assert_eq!(progress(&home)["running"], false);
        let place = Place { home: home.clone(), work: work.clone() };
        assert_eq!(answer(&place, "pick", &json!({"tool": "claude", "on": false})).unwrap()["on"], false);
        let again = scan(&home, "box");
        assert_eq!((again["tools"][0]["on"].as_bool(), again["tools"][0]["picked"].as_bool()), (Some(false), Some(true)));
        assert!(answer(&place, "pick", &json!({"tool": "zed", "on": true})).is_err());
        assert!(answer(&place, "pick", &json!({"tool": "claude"})).is_err());
        let racers: Vec<_> = TOOLS.into_iter().map(|t| {
            let place = Place { home: home.clone(), work: work.clone() };
            std::thread::spawn(move || answer(&place, "pick", &json!({"tool": t.id(), "on": false})))
        }).collect();
        assert!(racers.into_iter().all(|r| r.join().is_ok_and(|a| a.is_ok())));
        assert!(TOOLS.iter().all(|t| picks(&home)[t.id()] == false));
        let _ = answer(&place, "bring", &json!({"tools": ["claude"]}));
        assert_eq!(scan(&home, "box")["tools"][0]["on"], true);
    }

    #[test]
    fn small_helpers() {
        assert_eq!(file_url("file:///home/me/my%20app"), "/home/me/my app");
        assert_eq!(title("", "Please refactor the whole payment module so that it uses the new client and retries"), "Please refactor the whole payment module so that it uses…");
        assert_eq!(visible("## My request: hi"), "hi");
        assert!(session_id(Tool::Codex, "k").starts_with("imp-codex-"));
    }
}
