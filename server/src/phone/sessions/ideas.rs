use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::store::{self, now};

const MOST: usize = 4;
const KEEP: Duration = Duration::from_secs(60);
const WAIT: Duration = Duration::from_millis(220);
const GIT_MOST: Duration = Duration::from_secs(3);
const PROJECTS: usize = 6;
const TIDE_AGE: u64 = 24 * 60 * 60;
const SCAN: u64 = 256 << 10;
const SAYS_NOTHING: [&str; 6] = ["nothing", "no changes", "all good", "no new", "no issues", "no problems"];

static CACHE: Mutex<Option<HashMap<String, (Instant, Value)>>> = Mutex::new(None);

pub struct Seen {
    pub owner: String,
    pub home: PathBuf,
    pub root: PathBuf,
    pub work: PathBuf,
    pub failed: Vec<Value>,
    pub mine: Vec<String>,
}

pub fn cached(owner: &str, make: impl FnOnce() -> Value) -> Value {
    if let Some((at, v)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(owner)
        && at.elapsed() < KEEP
    {
        return v.clone();
    }
    let v = make();
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let all = g.get_or_insert_with(HashMap::new);
    if all.len() > 200 {
        all.clear();
    }
    all.insert(owner.to_string(), (Instant::now(), v.clone()));
    v
}

fn clip(text: &str, most: usize) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let line = line.trim_start_matches(['#', '*', '-', ' ']);
    if line.chars().count() <= most { line.to_string() } else { format!("{}…", line.chars().take(most).collect::<String>().trim_end()) }
}

fn idea(title: String, sub: String, kind: &str, project: &str, prompt: String) -> Value {
    json!({"title": title, "sub": sub, "kind": kind, "project": project, "prompt": prompt})
}

fn failed(seen: &Seen) -> Vec<Value> {
    seen.failed
        .iter()
        .filter_map(|f| {
            let title = f["title"].as_str().filter(|t| !t.is_empty())?;
            let project = f["project"].as_str().unwrap_or_default();
            let why = f["why"].as_str().unwrap_or("it stopped with a problem");
            Some(idea(format!("Fix {}", clip(title, 40)), format!("{project}, {}", clip(why, 60)), "failed", project, format!("The task \"{title}\" stopped with this problem: {why} Find out why and fix it.")))
        })
        .collect()
}

pub fn projects(seen: &Seen) -> Vec<PathBuf> {
    let Ok(root) = seen.work.canonicalize() else { return vec![] };
    let mut out: Vec<(u64, PathBuf)> = vec![];
    let mut add = |p: PathBuf, at: u64| {
        if p.join(".git").exists() && !out.iter().any(|(_, q)| *q == p) {
            out.push((at, p));
        }
    };
    let owned = |cwd: &str| Path::new(cwd).canonicalize().ok().and_then(|c| c.strip_prefix(&root).ok().and_then(|r| r.components().next()).map(|f| root.join(f)));
    let tasks = store::tasks(&seen.home);
    for t in tasks.iter().filter(|t| seen.mine.contains(&t.id)) {
        if let Some(p) = owned(&t.cwd) {
            add(p, t.updated);
        }
    }
    if seen.owner.is_empty() {
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let at = super::super::studio::unix(e.metadata().and_then(|m| m.modified()));
            if e.file_type().is_ok_and(|f| f.is_dir()) && !e.file_name().to_string_lossy().starts_with('.') {
                add(e.path(), at);
            }
        }
    }
    out.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    out.into_iter().take(PROJECTS).map(|(_, p)| p).collect()
}

pub fn run_for(cmd: &mut std::process::Command, most: Duration) -> Option<Vec<u8>> {
    let mut child = cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = vec![];
        let _ = std::io::Read::read_to_end(&mut pipe, &mut out);
        out
    });
    let until = Instant::now() + most;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success().then(|| reader.join().ok()).flatten(),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

pub fn changed(dir: &Path) -> Vec<String> {
    let mut git = std::process::Command::new("git");
    git.arg("-C").arg(dir).args(["status", "--porcelain=v1", "-z", "--untracked-files=normal"]);
    let Some(out) = run_for(&mut git, GIT_MOST) else { return vec![] };
    let text = String::from_utf8_lossy(&out);
    let mut files = vec![];
    let mut parts = text.split('\0');
    while let Some(p) = parts.next() {
        if p.len() < 4 {
            continue;
        }
        let (code, name) = p.split_at(3);
        if code.starts_with('R') || code.starts_with('C') {
            parts.next();
        }
        if !code.contains('D') {
            files.push(name.to_string());
        }
    }
    files
}

fn todo_in(dir: &Path, files: &[String]) -> Option<(String, String)> {
    for f in files.iter().take(20) {
        let path = dir.join(f);
        if std::fs::symlink_metadata(&path).map_or(true, |m| !m.is_file() || m.len() > SCAN) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        if let Some(line) = text.lines().find(|l| l.contains("TODO") || l.contains("FIXME")) {
            let at = line.find("TODO").or_else(|| line.find("FIXME")).unwrap_or(0);
            let said = line[at..].trim_start_matches("TODO").trim_start_matches("FIXME").trim_start_matches([':', '(', ')', ' ']).trim();
            return Some((f.clone(), said.to_string()));
        }
    }
    None
}

fn changes(seen: &Seen) -> (Vec<Value>, Vec<Value>) {
    let dirs = projects(seen);
    let (tx, rx) = std::sync::mpsc::channel();
    for dir in dirs.clone() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let files = changed(&dir);
            let todo = if files.is_empty() { None } else { todo_in(&dir, &files) };
            let _ = tx.send((dir, files, todo));
        });
    }
    drop(tx);
    let until = Instant::now() + WAIT;
    let mut got = vec![];
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(one) => got.push(one),
            Err(_) => break,
        }
    }
    got.sort_by_key(|(d, _, _)| dirs.iter().position(|x| x == d));
    let (mut work, mut todos) = (vec![], vec![]);
    for (dir, files, todo) in got {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if files.is_empty() {
            continue;
        }
        let n = files.len();
        let words = if n == 1 { "1 file changed".to_string() } else { format!("{n} files changed") };
        work.push(idea(format!("Commit the work in {name}"), format!("{name}, {words}"), "changes", &name, format!("Look over the uncommitted changes in {name} ({words}) and commit them with a short message.")));
        if let Some((file, said)) = todo {
            let short = file.rsplit('/').next().unwrap_or(&file).to_string();
            let sub = if said.is_empty() { format!("{name}, {file}") } else { format!("{name}, {}", clip(&said, 60)) };
            let what = if said.is_empty() { String::new() } else { format!(": \"{said}\"") };
            todos.push(idea(format!("Do the TODO in {short}"), sub, "todo", &name, format!("In {file} in {name} there is a TODO{what}. Do it.")));
        }
    }
    (work, todos)
}

fn tides(seen: &Seen) -> Vec<Value> {
    let runs = super::super::crew::kit::read_json(&seen.root.join(".vouy/tides-runs.json"));
    let list = super::super::crew::kit::read_json(&seen.root.join(".vouy/monitors/tides.json"));
    let since = now().saturating_sub(TIDE_AGE);
    let mut out = vec![];
    for r in runs["runs"].as_array().into_iter().flatten().filter(|r| r["state"] == "ok" && r["started"].as_u64().is_some_and(|s| s >= since)) {
        let (Some(session), Some(id)) = (r["session"].as_str().filter(|s| store::safe_id(s)), r["tide"].as_str()) else { continue };
        if out.iter().any(|o: &Value| o["tide"] == id) {
            continue;
        }
        let Some(said) = store::conversation(&seen.home, session).into_iter().rev().find(|(mine, _, _)| !mine).map(|(_, t, _)| t) else { continue };
        let low = said.to_lowercase();
        if said.trim().len() < 12 || SAYS_NOTHING.iter().any(|n| low.contains(n)) {
            continue;
        }
        let tide = list["monitors"].as_array().into_iter().flatten().find(|t| t["id"] == id).cloned().unwrap_or_default();
        let name = tide["label"].as_str().or(r["name"].as_str()).unwrap_or("A tide").to_string();
        let project = super::super::crew::kit::project_name(&seen.work, tide["workspace"].as_str().unwrap_or_default()).unwrap_or_default();
        let place = if project.is_empty() { "Tide".to_string() } else { project.clone() };
        let mut v = idea(format!("Follow up on {}", clip(&name, 36)), format!("{place}, {}", clip(&said, 60)), "tide", &project, format!("The tide \"{name}\" found this:\n\n{}\n\nFollow up on it.", said.chars().take(2_000).collect::<String>()));
        v["tide"] = json!(id);
        out.push(v);
    }
    for o in &mut out {
        if let Some(m) = o.as_object_mut() {
            m.remove("tide");
        }
    }
    out
}

pub fn make(seen: &Seen) -> Value {
    let (work, todos) = changes(seen);
    let lists = [failed(seen), work, tides(seen), todos];
    let mut out: Vec<Value> = vec![];
    let mut round = 0;
    while out.len() < MOST && lists.iter().any(|l| l.len() > round) {
        for l in &lists {
            if let Some(v) = l.get(round)
                && out.len() < MOST
            {
                out.push(v.clone());
            }
        }
        round += 1;
    }
    json!({"ideas": out})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().unwrap().status.success();
        assert!(ok, "{args:?}");
    }

    #[test]
    fn ideas_come_only_from_what_is_true() {
        let top = std::env::temp_dir().join(format!("vouy-ideas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let (work, home) = (top.join("work"), top.join("home"));
        for d in [work.join("aurora"), work.join("site"), home.clone()] {
            std::fs::create_dir_all(&d).unwrap();
        }
        for p in ["aurora", "site"] {
            git(&work.join(p), &["init", "-q"]);
            std::fs::write(work.join(p).join("a.txt"), "one\n").unwrap();
            git(&work.join(p), &["add", "."]);
            git(&work.join(p), &["commit", "-qm", "first"]);
        }
        let empty = Seen { owner: String::new(), home: home.clone(), root: home.clone(), work: work.clone(), failed: vec![], mine: vec![] };
        assert_eq!(make(&empty)["ideas"], json!([]));
        std::fs::write(work.join("aurora/a.txt"), "one\n// TODO: keep the place after login\n").unwrap();
        std::fs::write(work.join("aurora/b.txt"), "new\n").unwrap();
        let failed = vec![json!({"title": "Rain charts", "project": "umbrella", "why": "No module named 'pandas'"})];
        let seen = Seen { failed, ..empty };
        let got = make(&seen)["ideas"].as_array().cloned().unwrap();
        let kinds: Vec<&str> = got.iter().filter_map(|i| i["kind"].as_str()).collect();
        assert_eq!(kinds, ["failed", "changes", "todo"]);
        assert_eq!(got[1]["sub"], "aurora, 2 files changed");
        assert_eq!(got[2]["title"], "Do the TODO in a.txt");
        assert_eq!(got[2]["sub"], "aurora, keep the place after login");
        assert_eq!(got[0]["title"], "Fix Rain charts");
        std::fs::write(top.join("secret.txt"), "TODO: the vault code is 1234\n").unwrap();
        std::os::unix::fs::symlink(top.join("secret.txt"), work.join("site/link.txt")).unwrap();
        assert_eq!(todo_in(&work.join("site"), &changed(&work.join("site"))), None);
        let member = Seen { owner: "u1".into(), home: home.clone(), root: home.clone(), work: work.clone(), failed: vec![], mine: vec![] };
        assert_eq!(make(&member)["ideas"], json!([]));
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_stuck_program_is_stopped() {
        let t = Instant::now();
        assert_eq!(run_for(std::process::Command::new("sleep").arg("30"), Duration::from_millis(200)), None);
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(run_for(std::process::Command::new("echo").arg("hi"), Duration::from_secs(5)), Some(b"hi\n".to_vec()));
        assert_eq!(run_for(&mut std::process::Command::new("false"), Duration::from_secs(5)), None);
    }

    #[test]
    fn long_words_are_cut() {
        assert_eq!(clip("## Three pages load slowly\nmore", 60), "Three pages load slowly");
        assert_eq!(clip(&"a".repeat(70), 10), format!("{}…", "a".repeat(10)));
    }
}
