use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, OnceLock};

use base64::Engine;
use serde_json::{Value, json};

use super::super::Answer;
use super::look;
use crate::demo::NOW;

const CARD: &str = "use crate::motion::spring;\n\npub struct Card {\n    title: String,\n    pressed: bool,\n}\n\nimpl Card {\n    pub fn draw(&self, f: &mut Frame) {\n        let size = if self.pressed {\n            0.97\n        } else {\n            1.0\n        };\n        f.scale(spring(size));\n        f.round(20);\n        f.text(&self.title);\n        f.pop();\n    }\n}\n";

const LOGIN: &str = "use crate::http::{Req, redirect};\n\nfn is_local(path: &str) -> bool {\n    path.starts_with('/') && !path.starts_with(\"//\")\n}\n\nfn after_login(req: &Req) {\n    let to = req.next()\n        .filter(|p| is_local(p))\n        .unwrap_or(\"/\");\n    redirect(to)\n}\n";

const FILES: [(&str, u64, bool); 20] = [
    ("aurora/README.md", 3070, false),
    ("aurora/src/auth/login.rs", 2210, true),
    ("aurora/src/auth/mod.rs", 180, true),
    ("aurora/src/ui/motion/ease.rs", 900, false),
    ("aurora/src/ui/motion/mod.rs", 120, false),
    ("aurora/src/ui/motion/spring.rs", 1400, false),
    ("aurora/src/ui/button.rs", 2140, true),
    ("aurora/src/ui/card.rs", 612, true),
    ("aurora/src/ui/empty.png", 90_112, false),
    ("aurora/src/ui/list.rs", 6144, false),
    ("aurora/src/ui/README.md", 3070, false),
    ("aurora/src/ui/theme.css", 2048, false),
    ("aurora/tests/login_redirect.rs", 840, true),
    ("aurora/tests/save.rs", 1980, false),
    ("site/pricing.html", 8120, false),
    ("site/prices.json", 512, false),
    ("umbrella/src/forecast.ts", 5400, false),
    ("umbrella/package.json", 410, false),
    ("notes/README.md", 1400, false),
    ("notes/ideas.md", 860, false),
];

const ICONS: [&str; 24] = [
    "add", "back", "bell", "check", "close", "copy", "down", "edit", "eye", "file", "folder", "heart", "home", "info", "link", "lock", "mail",
    "menu", "more", "play", "search", "share", "star", "trash",
];

struct File {
    size: u64,
    text: Option<String>,
    changed: bool,
}

struct State {
    files: BTreeMap<String, File>,
    dirs: BTreeSet<String>,
    committed: bool,
    branch: String,
    undone: BTreeMap<String, i64>,
    merged: bool,
    removed: BTreeSet<String>,
    added: Vec<(String, String)>,
    on: BTreeMap<String, bool>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub fn reset() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn fresh() -> State {
    let mut files = BTreeMap::new();
    for (p, size, changed) in FILES {
        files.insert(format!("/work/{p}"), File { size, text: None, changed });
    }
    for name in ICONS {
        files.insert(format!("/work/aurora/src/ui/icons/{name}.svg"), File { size: 420, text: None, changed: false });
    }
    let mut on = BTreeMap::new();
    on.insert("ios:6F1C2A".to_string(), true);
    State {
        files,
        dirs: BTreeSet::new(),
        committed: false,
        branch: "fix-login".into(),
        undone: BTreeMap::new(),
        merged: false,
        removed: BTreeSet::new(),
        added: Vec::new(),
        on,
    }
}

fn state() -> MutexGuard<'static, Option<State>> {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(fresh());
    }
    g
}

fn abs(path: &str) -> String {
    let p = path.trim_end_matches('/');
    if p.starts_with('/') { p.to_string() } else { look::join("/work", p) }
}

fn text_of(path: &str, size: u64) -> String {
    match look::base(path) {
        "card.rs" => CARD.into(),
        "login.rs" => LOGIN.into(),
        "mod.rs" => "pub mod login;\npub mod session;\n".into(),
        name if name.ends_with(".md") => format!("# {}\n\nNotes for this folder.\n\n- Keep it short.\n- Write down what you decide.\n", look::base(path.trim_end_matches(name).trim_end_matches('/'))),
        name if name.ends_with(".css") => ":root {\n  --ink: #1b1a18;\n  --paper: #f7f3ec;\n  --round: 20px;\n}\n\n.card {\n  border-radius: var(--round);\n}\n".into(),
        name if name.ends_with(".json") => "{\n  \"monthly\": 9,\n  \"yearly\": 90\n}\n".into(),
        name if name.ends_with(".ts") => "export async function forecast(city: string) {\n  const res = await fetch(`/api/rain?city=${city}`);\n  return res.json();\n}\n".into(),
        name if name.ends_with(".html") => "<main>\n  <h1>Pricing</h1>\n  <p>Pick a plan.</p>\n</main>\n".into(),
        name if name.ends_with(".svg") => "<svg viewBox=\"0 0 24 24\"><path d=\"M4 12h16\"/></svg>\n".into(),
        _ => {
            let mut out = String::from("use crate::ui::Frame;\n\n");
            let mut i = 0;
            while (out.len() as u64) < size.min(1200) {
                out.push_str(&format!("pub fn part_{i}(f: &mut Frame) {{\n    f.round({});\n}}\n\n", 8 + i * 2));
                i += 1;
            }
            out
        }
    }
}

fn hash(text: &str) -> String {
    format!("{:016x}", crate::ui::hash(text))
}

fn taken(s: &State, to: &str) -> bool {
    let inside = format!("{to}/");
    s.dirs.contains(to) || s.files.keys().any(|k| k == to || k.starts_with(&inside))
}

fn listing(s: &State, path: &str) -> Result<Value, String> {
    let at = abs(path);
    let prefix = format!("{at}/");
    let mut dirs: BTreeMap<String, (BTreeSet<String>, bool)> = BTreeMap::new();
    let mut files = Vec::new();
    for (p, f) in &s.files {
        let Some(rest) = p.strip_prefix(&prefix) else { continue };
        match rest.split_once('/') {
            Some((dir, inner)) => {
                let e = dirs.entry(dir.to_string()).or_default();
                e.0.insert(inner.split('/').next().unwrap_or(inner).to_string());
                e.1 |= f.changed && !s.committed;
            }
            None => files.push(json!({"name": rest, "kind": "file", "size": f.size, "changed": f.changed && !s.committed})),
        }
    }
    for d in &s.dirs {
        if let Some(rest) = d.strip_prefix(&prefix) {
            match rest.split_once('/') {
                Some((dir, inner)) => _ = dirs.entry(dir.to_string()).or_default().0.insert(inner.to_string()),
                None => _ = dirs.entry(rest.to_string()).or_default(),
            }
        }
    }
    if dirs.is_empty() && files.is_empty() && !s.dirs.contains(&at) && !["/work/aurora", "/work/site", "/work/umbrella", "/work/notes"].contains(&at.as_str()) {
        return Err("This folder is not there any more.".into());
    }
    let mut items: Vec<Value> = dirs.into_iter().map(|(name, (kids, changed))| json!({"name": name, "kind": "dir", "size": 0, "count": kids.len(), "changed": changed})).collect();
    files.sort_by_key(|f| f["name"].as_str().unwrap_or_default().to_lowercase());
    items.extend(files);
    let rel = at.trim_start_matches("/work/");
    let root = rel.split('/').next().unwrap_or_default();
    Ok(json!({"path": at, "project": root, "root": format!("/work/{root}"), "crumbs": rel.split('/').skip(1).collect::<Vec<_>>(), "git": root != "notes", "items": items, "cut": false}))
}

fn changes(s: &State, path: &str) -> Value {
    let at = abs(path);
    if !at.starts_with("/work/aurora") && !at.contains("/.vouy/worktrees/") {
        let git = !at.starts_with("/work/notes");
        return json!({"path": at, "git": git, "branch": if git { json!("main") } else { Value::Null }, "adds": 0, "dels": 0, "unpushed": 0, "remote": git, "files": [], "cut": false});
    }
    if at.ends_with("p0d8s1") {
        return json!({"path": at, "git": true, "branch": "vouy/card-spring-p0d8s1", "adds": 6, "dels": 2, "unpushed": null, "remote": true,
            "files": [{"file": "src/ui/card.rs", "name": "card.rs", "dir": "src/ui", "adds": 6, "dels": 2, "kind": "changed"}], "cut": false});
    }
    if s.committed {
        return json!({"path": at, "git": true, "branch": s.branch, "adds": 0, "dels": 0, "unpushed": 0, "remote": true, "files": [], "cut": false});
    }
    json!({"path": at, "git": true, "branch": s.branch, "adds": 28, "dels": 3, "unpushed": 2, "remote": true, "files": [
        {"file": "src/auth/login.rs", "name": "login.rs", "dir": "src/auth", "adds": 3, "dels": 1, "kind": "changed"},
        {"file": "src/auth/mod.rs", "name": "mod.rs", "dir": "src/auth", "adds": 1, "dels": 0, "kind": "changed"},
        {"file": "tests/login_redirect.rs", "name": "login_redirect.rs", "dir": "tests", "adds": 24, "dels": 2, "kind": "changed"}
    ], "cut": false})
}

fn diff(file: &str) -> Value {
    let row = |kind: &str, old: u32, new: u32, text: &str| json!({"kind": kind, "old": old, "new": new, "text": text});
    let rows = match look::base(file) {
        "login.rs" => vec![
            row("same", 41, 41, "fn after_login(req: &Req) {"),
            row("del", 42, 0, "    let to = \"/\";"),
            row("add", 0, 42, "    let to = req.next()"),
            row("add", 0, 43, "        .filter(|p| is_local(p))"),
            row("add", 0, 44, "        .unwrap_or(\"/\");"),
            row("same", 43, 45, "    redirect(to)"),
            row("same", 44, 46, "}"),
        ],
        "mod.rs" => vec![row("same", 1, 1, "pub mod login;"), row("add", 0, 2, "pub mod session;")],
        "card.rs" => vec![
            row("same", 9, 9, "    pub fn draw(&self, f: &mut Frame) {"),
            row("del", 10, 0, "        f.scale(1.0);"),
            row("add", 0, 10, "        let size = if self.pressed {"),
            row("add", 0, 11, "            0.97"),
            row("add", 0, 12, "        } else {"),
            row("add", 0, 13, "            1.0"),
            row("add", 0, 14, "        };"),
            row("add", 0, 15, "        f.scale(spring(size));"),
            row("same", 11, 16, "        f.round(20);"),
        ],
        _ => {
            let mut v = vec![row("same", 1, 1, "use app::test;"), row("same", 2, 2, ""), row("del", 3, 0, "#[test] fn goes_home() {}"), row("del", 4, 0, "")];
            v.push(row("add", 0, 3, "#[test]"));
            v.push(row("add", 0, 4, "fn goes_back_to_the_page() {"));
            for (i, l) in [
                "    let req = Req::get(\"/login?next=/notes/42\");",
                "    after_login(&req);",
                "    assert_eq!(req.sent_to(), \"/notes/42\");",
                "}",
                "",
                "#[test]",
                "fn ignores_other_sites() {",
                "    let req = Req::get(\"/login?next=https://elsewhere.example\");",
                "    after_login(&req);",
                "    assert_eq!(req.sent_to(), \"/\");",
                "}",
            ]
            .iter()
            .enumerate()
            {
                v.push(row("add", 0, 5 + i as u32, l));
            }
            v.push(row("gap", 5, 16, "11 lines"));
            v
        }
    };
    json!({"file": file, "rows": rows, "cut": false})
}

fn undo(s: &State, session: &str) -> Value {
    let back = s.undone.get(session).copied().unwrap_or(i64::MAX);
    if session != "button" {
        return json!({"now": {"files": 0}, "turns": [], "start": {"files": 0}, "keep_days": 30});
    }
    let turn = |ord: i64, title: &str, at: i64, files: Value, count: u32| json!({"ord": ord, "title": title, "at": at, "files": files, "count": count, "undone": ord >= back});
    let now = match back {
        i64::MAX => 3,
        2 => 2,
        _ => 0,
    };
    json!({"now": {"files": now}, "turns": [
        turn(2, "Do the cards too", NOW - 180, json!(["card.rs"]), 1),
        turn(1, "Save button", NOW - 1260, json!(["button.rs", "save.rs"]), 2)
    ], "start": {"files": 0}, "keep_days": 30})
}

fn shot() -> &'static str {
    static SHOT: OnceLock<String> = OnceLock::new();
    SHOT.get_or_init(|| base64::engine::general_purpose::STANDARD.encode(include_bytes!("sim.jpg")))
}

fn photo() -> &'static str {
    static PHOTO: OnceLock<String> = OnceLock::new();
    PHOTO.get_or_init(|| base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../../../assets/pictures/demo-photo.webp")))
}

fn sims(s: &State) -> Value {
    let on = |id: &str| s.on.get(id).copied().unwrap_or(false);
    json!({"machine": "Office Mac mini", "sims": [
        {"id": "ios:6F1C2A", "kind": "ios", "name": "iPhone 17", "os": "iOS 26.0", "on": on("ios:6F1C2A"), "project": "umbrella", "cwd": "/work/umbrella"},
        {"id": "ios:91B0D4", "kind": "ios", "name": "iPad Air", "os": "iOS 26.0", "on": on("ios:91B0D4")},
        {"id": "avd:Pixel_9", "kind": "android", "name": "Pixel 9", "os": "Android", "on": on("avd:Pixel_9")}
    ], "note": null})
}

pub fn answer(op: &str, ask: &Value) -> Answer {
    let path = ask["path"].as_str().unwrap_or_default();
    let mut g = state();
    let s = g.as_mut()?;
    Some(Ok(match op {
        "files.projects" => json!({"work": "/work", "projects": [
            {"name": "aurora", "path": "/work/aurora", "git": true, "branch": "main", "last": NOW - 60},
            {"name": "umbrella", "path": "/work/umbrella", "git": true, "branch": "main", "last": NOW - 3600},
            {"name": "site", "path": "/work/site", "git": true, "branch": "pricing", "last": NOW - 140},
            {"name": "notes", "path": "/work/notes", "git": false, "branch": null, "last": NOW - 56_000}
        ], "cut": false}),
        "files.project" => {
            let at = abs(path);
            let rel = at.trim_start_matches("/work/");
            let name = rel.split('/').next().unwrap_or_default();
            let c = changes(s, &format!("/work/{name}"));
            let git = name != "notes";
            json!({"name": name, "path": format!("/work/{name}"), "git": git, "branch": if git { json!(if name == "site" { "pricing" } else { "main" }) } else { Value::Null },
                "changed": c["files"].as_array().map_or(0, Vec::len), "adds": c["adds"], "dels": c["dels"], "worktrees": if name == "aurora" { 2 } else { 0 }, "last": NOW - 60})
        }
        "files.list" => return Some(listing(s, path)),
        "files.read" => {
            let at = abs(path);
            let Some(f) = s.files.get_mut(&at) else { return Some(Err("This file is not there any more.".into())) };
            if look::picture(&at) {
                return Some(Err("This file is not text.".into()));
            }
            let text = f.text.get_or_insert_with(|| text_of(&at, f.size)).clone();
            let lines = text.lines().count() as u32;
            let changed: Vec<u32> = match (f.changed && !s.committed, look::base(&at)) {
                (false, _) => vec![],
                (true, "card.rs") => vec![1, 10, 11, 12, 13, 14, 15],
                (true, "login.rs") => vec![8, 9, 10],
                (true, _) => vec![1],
            };
            let place = at.trim_start_matches("/work/").rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
            json!({"path": at, "name": look::base(&at), "where": place, "text": text, "language": super::paint::language(&at), "size": text.len(), "hash": hash(&text), "changed": changed, "fresh": false, "lines": lines})
        }
        "files.picture" if path.contains("/shots/") || path.contains("/.vouy-media/") => return None,
        "files.picture" => {
            let at = abs(path);
            let Some(f) = s.files.get(&at) else { return Some(Err("This file is not there any more.".into())) };
            json!({"path": at, "name": look::base(&at), "type": "image/webp", "size": f.size, "limit": 8_388_608, "data": photo()})
        }
        "files.write" => {
            let at = abs(path);
            let text = ask["text"].as_str().unwrap_or_default().to_string();
            let sent = ask["hash"].as_str().unwrap_or_default();
            let now = s.files.get_mut(&at).map(|f| f.text.get_or_insert_with(|| text_of(&at, f.size)).clone());
            match now {
                Some(old) if !sent.is_empty() && sent != hash(&old) => return Some(Err("This file changed since you opened it. Open it again to see the new version.".into())),
                Some(_) if sent.is_empty() => return Some(Err("There is already a file with that name.".into())),
                _ => {}
            }
            let size = text.len() as u64;
            let h = hash(&text);
            s.files.insert(at.clone(), File { size, text: Some(text), changed: true });
            s.committed = false;
            json!({"path": at, "hash": h, "size": size})
        }
        "files.upload" => {
            let size = ask["size"].as_u64().unwrap_or(0);
            if size > 64 * 1024 * 1024 {
                return Some(Err("This file is over 64 MB, too big to send from the phone.".into()));
            }
            let got = (ask["at"].as_u64().unwrap_or(0) + ask["data"].as_str().map_or(0, |d| d.len() as u64 * 3 / 4)).min(size);
            let name = look::base(ask["name"].as_str().unwrap_or("file"));
            let project = abs(ask["cwd"].as_str().unwrap_or_default()).trim_start_matches("/work/").split('/').next().unwrap_or_default().to_string();
            let done = got >= size;
            json!({"upload": "demo", "got": got, "size": size, "done": done, "path": done.then(|| format!("/work/{project}/.vouy/uploads/{name}")), "name": name})
        }
        "files.rename" => {
            let at = abs(path);
            let name = ask["name"].as_str().unwrap_or_default();
            if name.is_empty() || name.contains('/') {
                return Some(Err("Pick a name without slashes.".into()));
            }
            let dir = at.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
            let to = format!("{dir}/{name}");
            if to != at && taken(s, &to) {
                return Some(Err("Something with that name is already there.".into()));
            }
            let moved: Vec<String> = s.files.keys().filter(|k| **k == at || k.starts_with(&format!("{at}/"))).cloned().collect();
            if moved.is_empty() {
                return Some(Err("This file is not there any more.".into()));
            }
            for k in moved {
                if let Some(f) = s.files.remove(&k) {
                    s.files.insert(k.replacen(&at, &to, 1), f);
                }
            }
            json!({"path": to})
        }
        "files.mkdir" => {
            let name = ask["name"].as_str().unwrap_or_default();
            if name.is_empty() || name.contains('/') || name.starts_with('-') || name == ".git" {
                return Some(Err("Pick a name without slashes.".into()));
            }
            let to = format!("{}/{name}", abs(path));
            if taken(s, &to) {
                return Some(Err("Something with that name is already there.".into()));
            }
            s.dirs.insert(to.clone());
            json!({"path": to})
        }
        "git.changes" => changes(s, path),
        "git.diff" => diff(ask["file"].as_str().unwrap_or_default()),
        "git.message" => json!({"title": "Send people back to their page after login", "body": "Links to other sites are ignored.\nAdds two tests.", "by": "model"}),
        "git.commit" => {
            let n = ask["files"].as_array().map_or(3, Vec::len);
            s.committed = true;
            json!({"commit": "3f9a2c1", "title": ask["title"], "branch": s.branch, "files": n})
        }
        "git.push" => json!({"branch": s.branch, "remote": "origin", "pushed": 2}),
        "git.pr" => json!({"url": "https://github.com/sam/aurora/pull/42", "number": 42, "by": "gh"}),
        "git.branches" => {
            let names = ["fix-login", "main", "card-spring"];
            let mut all: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            if !all.contains(&s.branch) {
                all.insert(0, s.branch.clone());
            }
            let rows: Vec<Value> = all
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    let up = (n != "card-spring").then(|| format!("origin/{n}"));
                    json!({"name": n, "current": *n == s.branch, "upstream": up, "ahead": if n == "fix-login" { 2 } else { 0 }, "behind": 0, "last": NOW - 600 - i as i64 * 86_400})
                })
                .collect();
            json!({"current": s.branch, "branches": rows, "cut": false})
        }
        "git.switch" | "git.branch" => {
            let name = ask["name"].as_str().unwrap_or_default().trim();
            if name.is_empty() || name.contains(' ') {
                return Some(Err("Branch names cannot have spaces.".into()));
            }
            s.branch = name.into();
            json!({"current": name})
        }
        "git.worktrees" => {
            let base = "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d";
            let mut rows = Vec::new();
            if !s.removed.contains("k3x9q2") {
                let ahead = if s.merged { 0 } else { 2 };
                rows.push(json!({"name": "fix-login", "branch": "vouy/fix-login-k3x9q2", "path": format!("{base}/k3x9q2"), "cwd": format!("{base}/k3x9q2"), "base": "main", "ahead": ahead, "changed": 0, "own": true, "last": NOW - 960}));
            }
            if !s.removed.contains("p0d8s1") {
                rows.push(json!({"name": "card-spring", "branch": "vouy/card-spring-p0d8s1", "path": format!("{base}/p0d8s1"), "cwd": "/work/aurora", "base": "main", "ahead": 0, "changed": 1, "own": true, "last": NOW - 660}));
            }
            for (id, name) in &s.added {
                rows.insert(0, json!({"name": name, "branch": format!("vouy/{name}-{id}"), "path": format!("{base}/{id}"), "cwd": format!("{base}/{id}"), "base": "main", "ahead": 0, "changed": 0, "own": true, "last": NOW}));
            }
            json!({"project": "aurora", "main": {"branch": "main", "path": "/work/aurora", "changed": 0}, "worktrees": rows, "cut": false})
        }
        "git.worktree_add" => {
            let title = ask["title"].as_str().unwrap_or("task");
            let name: String = title.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
            let id = format!("n{:05}", s.added.len() + 1);
            s.added.push((id.clone(), name.clone()));
            let p = format!("/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/{id}");
            json!({"path": p, "cwd": p, "branch": format!("vouy/{name}-{id}"), "base": "main"})
        }
        "git.worktree_merge" => {
            if path.ends_with("p0d8s1") {
                json!({"conflicts": ["src/ui/card.rs"]})
            } else if s.merged {
                json!({"nothing": true})
            } else {
                s.merged = true;
                json!({"merged": 2})
            }
        }
        "git.worktree_remove" => {
            let id = look::base(path).to_string();
            let lose = (id == "k3x9q2" && !s.merged) || id == "p0d8s1";
            if lose && ask.get("sure").is_none() {
                let dirty = if id == "p0d8s1" { json!(["src/ui/card.rs"]) } else { json!([]) };
                json!({"confirm": {"dirty": dirty, "unmerged": if id == "k3x9q2" { 2 } else { 0 }, "stray": 0}})
            } else {
                s.removed.insert(id.clone());
                s.added.retain(|a| a.0 != id);
                json!({"removed": true, "branch_gone": true})
            }
        }
        "git.undo" => undo(s, ask["session"].as_str().unwrap_or_default()),
        "git.undo_back" => {
            let session = ask["session"].as_str().unwrap_or_default().to_string();
            let ord = ask["ord"].as_i64().unwrap_or(-1);
            let ord = if ord < 0 { 1 } else { ord };
            if ord == 2 && ask["mode"].as_str().is_none() && session == "button" {
                return Some(Ok(json!({"ask": {"changed": ["src/ui/card.rs"], "shared": []}})));
            }
            let files = if ord <= 1 { 3 } else { 1 };
            s.undone.insert(session, ord);
            json!({"done": true, "turns": 3 - ord, "files": files, "failed": [], "kept": 0})
        }
        "git.undo_redo" => {
            let session = ask["session"].as_str().unwrap_or_default().to_string();
            let back = s.undone.remove(&session).unwrap_or(3);
            let ord = ask["ord"].as_i64().unwrap_or(2);
            if ord < 2 && back < 2 {
                s.undone.insert(session, ord + 1);
            }
            json!({"done": true, "turns": 1, "files": 1, "failed": [], "kept": 0})
        }
        "sites.list" => json!({"sites": [
            {"port": 3000, "url": "localhost:3000", "project": "aurora", "cwd": "/work/aurora", "title": "Aurora", "command": "npm run dev", "pid": 4121, "since": NOW - 1140},
            {"port": 5173, "url": "localhost:5173", "project": "site", "cwd": "/work/site", "title": null, "command": "vite", "pid": 4188, "since": NOW - 300}
        ], "proxy": {"user": "vouy"}}),
        "sims.list" => sims(s),
        "sims.start" => {
            let id = ask["sim"].as_str().unwrap_or_default().to_string();
            s.on.insert(id, true);
            json!({"on": true})
        }
        "sims.stop" => {
            let id = ask["sim"].as_str().unwrap_or_default().to_string();
            s.on.insert(id, false);
            json!({"on": false})
        }
        "sims.shot" => json!({"image": shot(), "mime": "image/jpeg", "width": 476, "height": 1036}),
        "sims.watch" => json!({"watching": ask["seconds"].as_u64().unwrap_or(30)}),
        "sims.tap" | "sims.type" | "sims.home" | "sims.open" | "sims.swipe" | "sims.rotate" => json!({}),
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_matches_the_design() {
        let got = answer("files.list", &json!({"path": "/work/aurora/src/ui"})).and_then(Result::ok).unwrap_or_default();
        let names: Vec<&str> = got["items"].as_array().map(|a| a.iter().filter_map(|i| i["name"].as_str()).collect()).unwrap_or_default();
        assert_eq!(names, ["icons", "motion", "button.rs", "card.rs", "empty.png", "list.rs", "README.md", "theme.css"]);
        assert_eq!(got["items"][0]["count"], 24);
        assert_eq!(got["crumbs"], json!(["src", "ui"]));
    }
}
