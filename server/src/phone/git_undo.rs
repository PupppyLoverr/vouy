use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use sha2::Digest;

use super::super::Place as Home;
use super::super::files::text_of;
use super::Answer;
use crate::Server;

const MAX_FILE: u64 = 20 * 1024 * 1024;
const MAX_CHANGES: usize = 5_000;
const MAX_LIST: usize = 48 * 1024 * 1024;
const CHUNK: usize = 2_000;
const KEEP: usize = 40;
const KEEP_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const STORE_KB: u64 = 1024 * 1024;
const LINK: &str = "120000";
const EXEC: &str = "100755";
const SUBMODULE: &str = "160000";
const WAIT: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    NoGit,
    Home,
    TooLarge,
    Slow,
    Failed,
}

impl Why {
    fn code(self) -> &'static str {
        match self {
            Why::NoGit => "no-git",
            Why::Home => "home",
            Why::TooLarge => "too-large",
            Why::Slow => "slow",
            Why::Failed => "failed",
        }
    }

    fn parse(code: &str) -> Option<Why> {
        [Why::NoGit, Why::Home, Why::TooLarge, Why::Slow, Why::Failed].into_iter().find(|w| w.code() == code)
    }

    fn text(self) -> &'static str {
        match self {
            Why::NoGit => "Undo needs Git, which is not installed on the server.",
            Why::Home => "Undo is not available in this folder. Open a project folder to use it.",
            Why::TooLarge => "This folder has too many files to save for Undo.",
            Why::Slow => "Undo was still preparing when this turn started.",
            Why::Failed => "Files could not be saved for Undo.",
        }
    }
}

type Res<T> = Result<T, Why>;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Blob {
    pub mode: String,
    pub oid: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Step {
    pub path: String,
    pub from: Option<Blob>,
    pub to: Option<Blob>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Record {
    pub id: String,
    pub ord: usize,
    pub prompt: String,
    pub said: String,
    pub at: u64,
    pub root: PathBuf,
    pub store: PathBuf,
    pub changes: Vec<Step>,
    pub shared: Vec<String>,
    pub skipped: usize,
    pub why: Option<Why>,
    pub undone: Option<Vec<Step>>,
    pub told: Vec<String>,
}

fn blob_json(b: &Option<Blob>) -> Value {
    b.as_ref().map_or(Value::Null, |b| json!([b.mode, b.oid]))
}

fn steps_json(steps: &[Step]) -> Value {
    steps.iter().map(|s| json!([s.path, blob_json(&s.from), blob_json(&s.to)])).collect()
}

fn blob_of(v: &Value) -> Option<Blob> {
    Some(Blob { mode: v[0].as_str()?.into(), oid: v[1].as_str()?.into() })
}

fn steps_of(v: &Value) -> Vec<Step> {
    v.as_array().into_iter().flatten().filter_map(|s| Some(Step { path: s[0].as_str()?.into(), from: blob_of(&s[1]), to: blob_of(&s[2]) })).collect()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

impl Record {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id, "ord": self.ord, "prompt": self.prompt,
            "root": self.root.to_string_lossy(), "store": self.store.file_name().map(|n| n.to_string_lossy().to_string()),
            "changes": steps_json(&self.changes), "shared": self.shared, "skipped": self.skipped,
            "why": self.why.map(Why::code), "undone": self.undone.as_deref().map(steps_json), "told": self.told,
            "said": self.said, "at": self.at,
        })
    }

    fn from_json(base: &Path, v: &Value) -> Option<Record> {
        let store = v["store"].as_str().unwrap_or_default();
        if !store.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        Some(Record {
            id: v["id"].as_str()?.into(),
            ord: v["ord"].as_u64()? as usize,
            prompt: v["prompt"].as_str().unwrap_or_default().into(),
            said: v["said"].as_str().unwrap_or_default().into(),
            at: v["at"].as_u64().unwrap_or(0),
            root: v["root"].as_str().unwrap_or_default().into(),
            store: base.join(store),
            changes: steps_of(&v["changes"]),
            shared: strings(&v["shared"]),
            skipped: v["skipped"].as_u64().unwrap_or(0) as usize,
            why: v["why"].as_str().and_then(Why::parse),
            undone: v["undone"].is_array().then(|| steps_of(&v["undone"])),
            told: strings(&v["told"]),
        })
    }

    pub fn undone_paths(&self) -> Vec<String> {
        self.undone.iter().flatten().map(|s| s.path.clone()).collect()
    }
}

fn base(at: &Home) -> PathBuf {
    at.home.join(".vouy/checkpoints")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn canonical(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn git_cmd(dir: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(dir).env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0").env("GIT_DEFAULT_REF_FORMAT", "files").env("LC_ALL", "C").stderr(Stdio::null());
    cmd
}

fn run(mut cmd: std::process::Command, input: Option<Vec<u8>>, deadline: Instant) -> Res<Vec<u8>> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(Why::Slow);
    }
    cmd.stdout(Stdio::piped()).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Why::NoGit } else { Why::Failed })?;
    if let (Some(mut pipe), Some(input)) = (child.stdin.take(), input) {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&input);
        });
    }
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.take(MAX_LIST as u64 + 1).read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    }
    let got = rx.recv_timeout(left);
    let over = got.as_ref().is_ok_and(|b| b.len() > MAX_LIST);
    if got.is_err() || over {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| Why::Failed)?;
    match got {
        Err(_) => Err(Why::Slow),
        Ok(_) if over => Err(Why::TooLarge),
        Ok(buf) if status.success() => Ok(buf),
        Ok(_) => Err(Why::Failed),
    }
}

fn split_nul(out: &[u8]) -> impl Iterator<Item = &str> {
    out.split(|b| *b == 0).filter(|p| !p.is_empty()).filter_map(|p| std::str::from_utf8(p).ok())
}

fn join_nul<'a>(paths: impl IntoIterator<Item = &'a String>) -> Vec<u8> {
    let mut out = Vec::new();
    for p in paths {
        out.extend_from_slice(p.as_bytes());
        out.push(0);
    }
    out
}

#[derive(Clone, Debug)]
struct Place {
    root: PathBuf,
    cwd: PathBuf,
    store: PathBuf,
    git: bool,
}

struct Snapshot {
    tree: String,
    uncovered: HashSet<String>,
    large: HashMap<String, (u64, Option<SystemTime>)>,
}

impl Place {
    fn resolve(base: &Path, home: &Path, cwd: &Path) -> Res<Place> {
        let cwd = canonical(cwd).ok_or(Why::Failed)?;
        let home = canonical(home);
        let private = canonical(base);
        if cwd.parent().is_none() || home.is_some_and(|h| h.starts_with(&cwd)) || private.is_some_and(|b| overlaps(&b, &cwd)) {
            return Err(Why::Home);
        }
        let soon = || Instant::now() + Duration::from_secs(5);
        let ask = |args: &[&str]| {
            let mut cmd = git_cmd(&cwd);
            cmd.args(args);
            run(cmd, None, soon())
        };
        let mut root = cwd.clone();
        let mut git = false;
        if cwd.ancestors().any(|d| d.join(".git").exists())
            && let Ok(out) = ask(&["rev-parse", "--show-toplevel"])
            && let Some(top) = canonical(Path::new(String::from_utf8_lossy(&out).trim_end_matches(['\r', '\n'])))
            && cwd.starts_with(&top)
            && (top == cwd || ask(&["check-ignore", "-q", "."]).is_err())
        {
            root = top;
            git = true;
        }
        let hash = sha2::Sha256::digest(format!("{}\0{}\0{git}", root.display(), cwd.display()).as_bytes());
        let key: String = hash.iter().take(12).map(|b| format!("{b:02x}")).collect();
        let place = Place { store: base.join(key), root, cwd, git };
        place.prepare(soon())?;
        Ok(place)
    }

    fn prepare(&self, deadline: Instant) -> Res<()> {
        let fail = |_| Why::Failed;
        if !self.store.join("ready").exists() {
            let _ = std::fs::remove_dir_all(&self.store);
            std::fs::create_dir_all(&self.store).map_err(fail)?;
            private_dir(self.store.parent().unwrap_or(&self.store));
            private_dir(&self.store);
            let mut cmd = git_cmd(&self.store);
            cmd.args(["init", "-q", "--bare", "--template=", "."]);
            run(cmd, None, deadline)?;
            let mut extra = String::from("[core]\n\tautocrlf = false\n\tsafecrlf = false\n\tsymlinks = true\n\tlongpaths = true\n\tfsmonitor = false\n\tlooseCompression = 1\n\thooksPath = no-hooks\n[gc]\n\tauto = 0\n[index]\n\tsparse = false\n");
            if self.git {
                let config = |key: &str| {
                    let mut cmd = git_cmd(&self.root);
                    cmd.args(["config", "--get", key]);
                    run(cmd, None, deadline).ok().map(|o| String::from_utf8_lossy(&o).trim().to_string())
                };
                if let Some(v) = config("core.ignorecase").filter(|v| v == "true" || v == "false") {
                    extra.push_str(&format!("[core]\n\tignorecase = {v}\n"));
                }
                let mut cmd = git_cmd(&self.root);
                cmd.args(["rev-parse", "--git-path", "objects"]);
                let sha1 = config("extensions.objectformat").is_none_or(|v| v == "sha1");
                if let Some(objects) = run(cmd, None, deadline).ok().filter(|_| sha1).and_then(|o| canonical(&self.root.join(String::from_utf8_lossy(&o).trim_end_matches(['\r', '\n'])))) {
                    std::fs::create_dir_all(self.store.join("objects/info")).map_err(fail)?;
                    std::fs::write(self.store.join("objects/info/alternates"), format!("{}\n", slashes(&objects))).map_err(fail)?;
                }
            }
            let config = self.store.join("config");
            let old = std::fs::read_to_string(&config).map_err(fail)?;
            std::fs::write(&config, old + &extra).map_err(fail)?;
            std::fs::create_dir_all(self.store.join("info")).map_err(fail)?;
            std::fs::write(self.store.join("info/attributes"), "* -text -eol -ident -filter -working-tree-encoding\n").map_err(fail)?;
            std::fs::write(self.store.join("ready"), "").map_err(fail)?;
        }
        let mut exclude = String::new();
        if self.git {
            let mut cmd = git_cmd(&self.root);
            cmd.args(["rev-parse", "--git-path", "info/exclude"]);
            if let Ok(out) = run(cmd, None, deadline) {
                exclude = std::fs::read_to_string(self.root.join(String::from_utf8_lossy(&out).trim_end_matches(['\r', '\n']))).unwrap_or_default();
            }
        }
        exclude.push_str("\nnode_modules/\n.DS_Store\n.env\n.env.*\n!.env.example\n!.env.sample\n!.env.template\n.vouy-undo-*\n");
        if !self.git {
            exclude.push_str(".venv/\nvenv/\n__pycache__/\ntarget/\n.next/\n.zig-cache/\n");
        }
        std::fs::write(self.store.join("info/exclude"), exclude).map_err(fail)?;
        std::fs::write(self.store.join("used"), "").map_err(fail)
    }

    fn file_limit(&self) -> u64 {
        std::fs::read_to_string(self.store.join("limit")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(MAX_FILE)
    }

    fn cmd(&self, dir: &Path, args: &[&str]) -> std::process::Command {
        let mut cmd = git_cmd(dir);
        cmd.env("GIT_DIR", &self.store).env("GIT_WORK_TREE", &self.root).args(args);
        cmd
    }

    fn git(&self, dir: &Path, args: &[&str], input: Option<Vec<u8>>, deadline: Instant) -> Res<Vec<u8>> {
        let out = run(self.cmd(dir, args), input, deadline);
        if out == Err(Why::Slow) {
            let _ = std::fs::remove_file(self.store.join("index.lock"));
        }
        out
    }

    fn snapshot(&self, deadline: Instant) -> Res<Snapshot> {
        let lock = self.store.join("index.lock");
        if std::fs::metadata(&lock).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() > 60)) {
            let _ = std::fs::remove_file(&lock);
        }
        let listed = self.git(&self.cwd, &["ls-files", "-z", "--full-name", "-m", "-d", "-o", "--exclude-standard", "--", "."], None, deadline)?;
        let ignored = self.git(&self.cwd, &["ls-files", "-z", "--full-name", "-o", "-i", "--exclude-standard", "--directory", "--", "."], None, deadline)?;
        let mut uncovered: HashSet<String> = split_nul(&ignored).map(str::to_string).collect();
        let mut large = HashMap::new();
        let (mut add, mut drop) = (vec![], vec![]);
        let max_files = if self.git { 60_000 } else { 10_000 };
        let max_bytes = 200u64 << 20;
        let mut limit = self.file_limit();
        let mut parents = HashMap::new();
        let mut seen = HashSet::new();
        for path in split_nul(&listed) {
            if !seen.insert(path) {
                continue;
            }
            if path.ends_with('/') {
                uncovered.insert(path.to_string());
                continue;
            }
            match probe(&self.root, path, &mut parents) {
                On::File(meta) => {
                    let seen = (meta.len(), meta.modified().ok());
                    if meta.len() > limit || std::fs::File::open(self.root.join(path)).is_err() {
                        uncovered.insert(path.to_string());
                        large.insert(path.to_string(), seen);
                        drop.push(path.to_string());
                    } else {
                        add.push((path.to_string(), seen));
                    }
                }
                On::Link => add.push((path.to_string(), (0, None))),
                On::Other => {
                    uncovered.insert(path.to_string());
                    drop.push(path.to_string());
                }
                On::Missing | On::Dir => drop.push(path.to_string()),
            }
            if add.len() > max_files {
                return Err(Why::TooLarge);
            }
        }
        if add.iter().map(|(_, s)| s.0).sum::<u64>() > max_bytes {
            let mut sizes: Vec<u64> = add.iter().map(|(_, s)| s.0).collect();
            sizes.sort_unstable();
            let mut total = 0;
            let over = sizes.into_iter().find(|n| {
                total += n;
                total > max_bytes
            });
            limit = over.unwrap_or(limit).saturating_sub(1);
            std::fs::write(self.store.join("limit"), limit.to_string()).map_err(|_| Why::Failed)?;
            add.retain(|(path, seen)| {
                if seen.0 > limit {
                    uncovered.insert(path.clone());
                    large.insert(path.clone(), *seen);
                    drop.push(path.clone());
                }
                seen.0 <= limit
            });
        }
        if !drop.is_empty() {
            self.git(&self.root, &["update-index", "-z", "--force-remove", "--stdin"], Some(join_nul(&drop)), deadline)?;
        }
        for part in add.chunks(CHUNK) {
            self.git(&self.root, &["update-index", "-z", "--add", "--remove", "--replace", "--stdin"], Some(join_nul(part.iter().map(|(p, _)| p))), deadline)?;
        }
        let tree = match self.git(&self.root, &["write-tree"], None, deadline) {
            Ok(out) => String::from_utf8_lossy(&out).trim().to_string(),
            Err(why) => {
                if why == Why::Failed {
                    let _ = std::fs::remove_file(self.store.join("index"));
                }
                return Err(why);
            }
        };
        Ok(Snapshot { tree, uncovered, large })
    }

    fn diff(&self, before: &str, after: &str, deadline: Instant) -> Res<Vec<Step>> {
        if before == after {
            return Ok(vec![]);
        }
        let out = self.git(&self.root, &["diff-tree", "-r", "-z", "--raw", "--no-renames", "--no-abbrev", before, after], None, deadline)?;
        let mut steps = vec![];
        let mut parts = out.split(|b| *b == 0);
        while let (Some(head), Some(path)) = (parts.next(), parts.next()) {
            let head = String::from_utf8_lossy(head);
            let mut f = head.trim_start_matches(':').split(' ');
            let (Some(m1), Some(m2), Some(o1), Some(o2), Ok(path)) = (f.next(), f.next(), f.next(), f.next(), std::str::from_utf8(path)) else { continue };
            if m1 == SUBMODULE || m2 == SUBMODULE {
                continue;
            }
            let side = |mode: &str, oid: &str| (mode != "000000").then(|| Blob { mode: mode.into(), oid: oid.into() });
            steps.push(Step { path: path.to_string(), from: side(m1, o1), to: side(m2, o2) });
        }
        Ok(steps)
    }

    fn pin(&self, name: &str, oid: &str) -> Res<()> {
        let path = self.store.join("refs/vouy").join(name);
        std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(|_| Why::Failed)?;
        std::fs::write(path, format!("{oid}\n")).map_err(|_| Why::Failed)
    }

    fn unpin(&self, name: &str) {
        let path = self.store.join("refs/vouy").join(name);
        let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
    }

    fn kept(&self) -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(self.store.join("refs/vouy/turn")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        ids.sort();
        ids
    }

    fn prune(&self, keep: usize, max_kb: u64) {
        let ids = self.kept();
        let expired = |id: &str| id_ms(id) + KEEP_MS < now_ms();
        let old = ids.iter().filter(|id| expired(id)).count();
        if old == 0 && ids.len() < keep + 10 {
            return;
        }
        let cut = old.max(ids.len().saturating_sub(keep));
        let later = || Instant::now() + Duration::from_secs(60);
        let clean = |gone: &[String]| {
            gone.iter().for_each(|id| self.unpin(&format!("turn/{id}")));
            let _ = self.git(&self.root, &["prune", "--expire=1.hour.ago"], None, later());
        };
        for e in std::fs::read_dir(self.store.join("refs/vouy/open")).into_iter().flatten().flatten() {
            if expired(&e.file_name().to_string_lossy()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        clean(&ids[..cut]);
        let size = || {
            let out = self.git(&self.root, &["count-objects", "-v"], None, later()).unwrap_or_default();
            String::from_utf8_lossy(&out).lines().filter_map(|l| l.strip_prefix("size: ").or(l.strip_prefix("size-pack: ")).and_then(|n| n.trim().parse::<u64>().ok())).sum::<u64>()
        };
        if size() > max_kb {
            let rest = self.kept();
            clean(&rest[..rest.len().div_ceil(2)]);
            if size() > max_kb {
                let _ = std::fs::remove_dir_all(&self.store);
            }
        }
    }
}

fn private_dir(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
}

fn new_id() -> String {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    format!("{:013}-{}-{}", now_ms(), std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

fn id_ms(id: &str) -> u64 {
    id.split('-').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

enum On {
    Missing,
    File(std::fs::Metadata),
    Link,
    Dir,
    Other,
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty() && !path.contains('\0') && Path::new(path).components().all(|c| matches!(c, Component::Normal(n) if !n.eq_ignore_ascii_case(".git")))
}

fn probe(root: &Path, path: &str, parents: &mut HashMap<PathBuf, bool>) -> On {
    if !safe_relative(path) {
        return On::Other;
    }
    let full = root.join(path);
    let rel_parents: Vec<&Path> = Path::new(path).ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()).collect();
    for dir in rel_parents.into_iter().rev() {
        if !*parents.entry(dir.to_path_buf()).or_insert_with(|| std::fs::symlink_metadata(root.join(dir)).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())) {
            return On::Missing;
        }
    }
    match std::fs::symlink_metadata(&full) {
        Ok(m) if m.file_type().is_symlink() => On::Link,
        Ok(m) if m.is_file() => On::File(m),
        Ok(m) if m.is_dir() => On::Dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => On::Missing,
        _ => On::Other,
    }
}

fn look(root: &Path, path: &str) -> On {
    probe(root, path, &mut HashMap::new())
}

fn is_exec(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o100 != 0
}

fn read_now(root: &Path, path: &str) -> Result<Option<(String, Vec<u8>)>, ()> {
    use std::os::unix::ffi::OsStringExt;
    let full = root.join(path);
    match look(root, path) {
        On::Missing | On::Dir => Ok(None),
        On::Link => std::fs::read_link(&full).map(|t| Some((LINK.to_string(), t.into_os_string().into_vec()))).map_err(|_| ()),
        On::File(meta) if meta.len() <= MAX_FILE => std::fs::read(&full).map(|b| Some((if is_exec(&meta) { EXEC } else { "100644" }.to_string(), b))).map_err(|_| ()),
        _ => Err(()),
    }
}

struct Blobs {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Blobs {
    fn open(place: &Place) -> Res<Blobs> {
        let mut child = place.cmd(&place.root, &["cat-file", "--batch"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|_| Why::NoGit)?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(Why::Failed) };
        Ok(Blobs { child, input: Some(input), output: BufReader::new(output) })
    }

    fn get(&mut self, oid: &str) -> Option<Vec<u8>> {
        if oid.is_empty() || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        writeln!(self.input.as_mut()?, "{oid}").ok()?;
        let mut head = String::new();
        self.output.read_line(&mut head).ok()?;
        let mut f = head.split_whitespace().skip(1);
        if f.next()? != "blob" {
            return None;
        }
        let size: usize = f.next()?.parse().ok()?;
        let mut data = vec![0; size + 1];
        self.output.read_exact(&mut data).ok()?;
        data.pop();
        Some(data)
    }
}

impl Drop for Blobs {
    fn drop(&mut self) {
        drop(self.input.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn matches(now: &Option<(String, Vec<u8>)>, want: &Option<Blob>, blobs: &mut Blobs) -> bool {
    match (now, want) {
        (None, None) => true,
        (Some((mode, data)), Some(b)) => *mode == b.mode && blobs.get(&b.oid).as_ref() == Some(data),
        _ => false,
    }
}

fn make_parents(root: &Path, path: &str) -> std::io::Result<()> {
    let mut dir = root.to_path_buf();
    for part in Path::new(path).parent().unwrap_or(Path::new("")).components() {
        dir.push(part);
        match std::fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {}
            Ok(_) => return Err(std::io::ErrorKind::NotADirectory.into()),
            Err(_) => std::fs::create_dir(&dir)?,
        }
    }
    Ok(())
}

fn put(root: &Path, path: &str, mode: &str, data: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if !safe_relative(path) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    make_parents(root, path)?;
    let full = root.join(path);
    if matches!(look(root, path), On::Other | On::Dir) {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    let temp = full.with_file_name(format!(".vouy-undo-{}", new_id()));
    let done = (|| {
        if mode == LINK {
            use std::os::unix::ffi::OsStrExt;
            std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(data), &temp)?;
        } else {
            std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)?.write_all(data)?;
            let old = match look(root, path) {
                On::File(m) => m.permissions().mode() & 0o7777,
                _ => std::fs::metadata(&temp)?.permissions().mode() & 0o7777,
            };
            let bits = if mode == EXEC { old | 0o100 | ((old & 0o044) >> 2) } else { old & !0o111 };
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(bits))?;
        }
        std::fs::rename(&temp, &full)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

fn take_away(root: &Path, path: &str, since_ms: u64) -> std::io::Result<()> {
    match look(root, path) {
        On::Missing => return Ok(()),
        On::File(_) | On::Link => {}
        _ => return Err(std::io::ErrorKind::InvalidInput.into()),
    }
    std::fs::remove_file(root.join(path))?;
    for dir in Path::new(path).ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()) {
        let dir = root.join(dir);
        let made = std::fs::metadata(&dir).and_then(|m| m.created()).ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
        if made.is_none_or(|m| m < since_ms) || std::fs::remove_dir(&dir).is_err() {
            break;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Ask,
    KeepThem,
    Replace,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    Ask { changed: Vec<String>, shared: Vec<String> },
    Done { record: Box<Record>, kept: usize, failed: Vec<String>, files: usize },
    Expired,
    Failed(Why),
}

fn flip_steps(record: &Record) -> Vec<Step> {
    match &record.undone {
        Some(steps) => steps.clone(),
        None => record.changes.iter().map(|s| Step { path: s.path.clone(), from: s.to.clone(), to: s.from.clone() }).collect(),
    }
}

fn place_of(record: &Record) -> Place {
    Place { root: record.root.clone(), cwd: record.root.clone(), store: record.store.clone(), git: false }
}

fn flip(base: &Path, sid: &str, record: &Record, mode: Mode) -> Outcome {
    let redo = record.undone.is_some();
    let steps = flip_steps(record);
    let place = place_of(record);
    if canonical(&place.root).as_ref() != Some(&place.root) {
        return Outcome::Failed(Why::Failed);
    }
    if !place.store.join("refs/vouy/turn").join(&record.id).is_dir() {
        return Outcome::Expired;
    }
    let mut blobs = match Blobs::open(&place) {
        Ok(b) => b,
        Err(why) => return Outcome::Failed(why),
    };
    let mut changed = vec![];
    for s in &steps {
        if s.to.as_ref().is_some_and(|b| blobs.get(&b.oid).is_none()) || s.from.as_ref().is_some_and(|b| blobs.get(&b.oid).is_none()) {
            return Outcome::Expired;
        }
        if !read_now(&place.root, &s.path).is_ok_and(|now| matches(&now, &s.from, &mut blobs)) {
            changed.push(s.path.clone());
        }
    }
    let shared: Vec<String> = if redo { vec![] } else { record.shared.iter().filter(|p| !changed.contains(p)).cloned().collect() };
    if mode == Mode::Ask && !(changed.is_empty() && shared.is_empty()) {
        return Outcome::Ask { changed, shared };
    }
    let hold: HashSet<&String> = if mode == Mode::KeepThem { changed.iter().chain(&shared).collect() } else { HashSet::new() };
    let (mut back, mut failed) = (vec![], vec![]);
    let kept = hold.len();
    let mut order: Vec<&Step> = steps.iter().filter(|s| !hold.contains(&s.path)).collect();
    order.sort_by_key(|s| s.to.is_some());
    let since = id_ms(&record.id);
    for s in order {
        let mut go = || -> Option<Step> {
            let now = read_now(&place.root, &s.path).ok()?;
            let saved = if matches(&now, &s.from, &mut blobs) {
                s.from.clone()
            } else if mode != Mode::Replace {
                return None;
            } else if let Some((mode, data)) = now {
                let out = place.git(&place.root, &["hash-object", "-w", "--no-filters", "--stdin"], Some(data), Instant::now() + Duration::from_secs(30)).ok()?;
                let oid = String::from_utf8_lossy(&out).trim().to_string();
                place.pin(&format!("turn/{}/saved-{oid}", record.id), &oid).ok()?;
                Some(Blob { mode, oid })
            } else {
                None
            };
            match &s.to {
                None => take_away(&place.root, &s.path, since).ok()?,
                Some(b) => put(&place.root, &s.path, &b.mode, &blobs.get(&b.oid)?).ok()?,
            }
            Some(Step { path: s.path.clone(), from: s.to.clone(), to: saved })
        };
        match go() {
            Some(step) => back.push(step),
            None => failed.push(s.path.clone()),
        }
    }
    let files = back.len();
    let mut record = record.clone();
    if !back.is_empty() {
        record.undone = (!redo).then_some(back);
        save(base, sid, &record);
    }
    Outcome::Done { record: Box::new(record), kept, failed, files }
}

fn record_path(base: &Path, sid: &str) -> Option<PathBuf> {
    let ok = !sid.is_empty() && sid.len() < 200 && sid.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    ok.then(|| base.join("turns").join(format!("{sid}.json")))
}

fn read_records(base: &Path, path: &Path) -> BTreeMap<usize, Record> {
    let v: Value = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    v.as_array().into_iter().flatten().filter_map(|r| Record::from_json(base, r)).map(|r| (r.ord, r)).collect()
}

fn write_records(path: &Path, records: &BTreeMap<usize, Record>) {
    if records.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    let Some(dir) = path.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    private_dir(dir);
    let temp = path.with_extension("tmp");
    let list: Value = records.values().map(Record::to_json).collect();
    if std::fs::write(&temp, list.to_string()).is_ok() {
        let _ = std::fs::rename(&temp, path);
    }
}

fn load(base: &Path, sid: &str) -> BTreeMap<usize, Record> {
    let mut records = record_path(base, sid).map(|p| read_records(base, &p)).unwrap_or_default();
    records.retain(|_, r| r.changes.is_empty() || r.store.join("refs/vouy/turn").join(&r.id).is_dir());
    records
}

fn save(base: &Path, sid: &str, record: &Record) {
    let Some(path) = record_path(base, sid) else { return };
    let mut records = read_records(base, &path);
    records.insert(record.ord, record.clone());
    while records.len() > 200 {
        records.pop_first();
    }
    write_records(&path, &records);
}

const NOTE_OPEN: &str = "<system-reminder>\nThe user changed files with Undo or Redo.";
const NOTE_CLOSE: &str = "\n</system-reminder>";

fn note<'a>(records: impl IntoIterator<Item = &'a Record>, cwd: &Path) -> Option<String> {
    use std::collections::BTreeSet;
    let (mut undone, mut redone) = (BTreeSet::new(), BTreeSet::new());
    for r in records {
        let now = r.undone_paths();
        let name = |p: &String| {
            let full = r.root.join(p);
            let text = slashes(full.strip_prefix(cwd).unwrap_or(&full));
            text.chars().map(|c| if c.is_control() || matches!(c, '<' | '>') { '?' } else { c }).collect::<String>()
        };
        undone.extend(now.iter().filter(|p| !r.told.contains(p)).map(name));
        redone.extend(r.told.iter().filter(|p| !now.contains(p)).map(name));
    }
    redone.retain(|p| !undone.contains(p));
    let list = |files: &BTreeSet<String>| {
        const SHOWN: usize = 20;
        let more = files.len().saturating_sub(SHOWN);
        let names = files.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
        if more > 0 { format!("{names}, and {more} more") } else { names }
    };
    let mut text = String::from(NOTE_OPEN);
    if !undone.is_empty() {
        text += &format!(" Your earlier changes to these files were undone, and they are back to their previous content: {}.", list(&undone));
    }
    if !redone.is_empty() {
        text += &format!(" Your earlier changes to these files were undone before and are now back in place: {}.", list(&redone));
    }
    (!undone.is_empty() || !redone.is_empty()).then(|| text + " Read them again before editing." + NOTE_CLOSE)
}

fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn pending(base: &Path, sid: &str) -> Option<PathBuf> {
    record_path(base, sid).map(|p| base.join("phone").join(p.file_name().unwrap_or_default()))
}

fn finish(at: &Home, sid: &str) {
    let base = base(at);
    let Some(file) = pending(&base, sid) else { return };
    let Some(v) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return };
    let _ = std::fs::remove_file(&file);
    let store = text_of(&v, "store");
    if !store.bytes().all(|b| b.is_ascii_alphanumeric()) || store.is_empty() {
        return;
    }
    let place = Place { root: text_of(&v, "root").into(), cwd: text_of(&v, "cwd").into(), store: base.join(store), git: v["git"].as_bool().unwrap_or(false) };
    let id = text_of(&v, "id");
    let tree = text_of(&v, "tree");
    let before: HashSet<String> = strings(&v["uncovered"]).into_iter().collect();
    let large: HashMap<String, (u64, Option<u64>)> = v["large"].as_object().into_iter().flatten().map(|(k, s)| (k.clone(), (s[0].as_u64().unwrap_or(0), s[1].as_u64()))).collect();
    let deadline = Instant::now() + Duration::from_secs(20);
    let made = (|| -> Res<(Vec<Step>, usize)> {
        place.prepare(deadline)?;
        let after = place.snapshot(deadline)?;
        let mut steps = place.diff(&tree, &after.tree, deadline)?;
        let existed = |path: &str| before.contains(path) || path.match_indices('/').any(|(i, _)| before.contains(&path[..=i]));
        steps.retain(|s| match (&s.from, &s.to) {
            (None, _) => !existed(&s.path),
            (_, None) => matches!(look(&place.root, &s.path), On::Missing | On::Dir),
            _ => true,
        });
        if steps.len() > MAX_CHANGES {
            return Err(Why::TooLarge);
        }
        let ms = |t: Option<SystemTime>| t.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
        let on_disk = |p: &str| match look(&place.root, p) {
            On::File(m) => Some((m.len(), ms(m.modified().ok()))),
            _ => None,
        };
        let skipped = large.iter().filter(|(p, seen)| on_disk(p) != Some(**seen)).count() + after.large.keys().filter(|p| !large.contains_key(*p)).count();
        if !steps.is_empty() {
            place.pin(&format!("turn/{id}/before"), &tree)?;
            place.pin(&format!("turn/{id}/after"), &after.tree)?;
        }
        Ok((steps, skipped))
    })();
    place.unpin(&format!("open/{id}"));
    let Ok((steps, skipped)) = made else { return };
    if steps.is_empty() && skipped == 0 {
        return;
    }
    let said = text_of(&v, "said");
    let ord = record_path(&base, sid).map(|p| read_records(&base, &p)).and_then(|r| r.keys().next_back().map(|k| k + 1)).unwrap_or(0);
    let mut record = Record { id, ord, prompt: squeeze(&said).chars().take(80).collect(), said: said.chars().take(200).collect(), at: id_ms(&text_of(&v, "id")) / 1000, root: place.root.clone(), store: place.store.clone(), changes: steps, skipped, ..Default::default() };
    if v["overlapped"].as_bool() == Some(true) {
        record.shared = record.changes.iter().map(|s| s.path.clone()).collect();
    }
    save(&base, sid, &record);
    place.prune(KEEP, STORE_KB);
}

fn drop_pending(at: &Home, sid: &str) {
    let base = base(at);
    let Some(file) = pending(&base, sid) else { return };
    let v: Value = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    let (store, id) = (text_of(&v, "store"), text_of(&v, "id"));
    if !store.is_empty() && store.bytes().all(|b| b.is_ascii_alphanumeric()) && !id.contains(['/', '.']) {
        let _ = std::fs::remove_file(base.join(store).join("refs/vouy/open").join(id));
    }
}

pub fn begin(at: &Home, ask: &Value) -> Answer {
    let sid = text_of(ask, "session");
    let cwd = PathBuf::from(text_of(ask, "cwd"));
    finish(at, &sid);
    let base = base(at);
    let pend = pending(&base, &sid).ok_or("That task is not known.")?;
    let records = load(&base, &sid);
    let real = canonical(&cwd).unwrap_or(cwd.clone());
    let said_note = note(records.values(), &real).filter(|_| ask["command"].as_bool() != Some(true));
    let told: Vec<Value> = records.values().filter(|r| said_note.is_some() && r.undone_paths() != r.told).map(|r| json!([r.id, r.undone_paths()])).collect();
    let deadline = Instant::now() + Duration::from_secs(30);
    let place = Place::resolve(&base, &at.home, &cwd).map_err(|w| w.text().to_string())?;
    let snap = place.snapshot(deadline).map_err(|w| w.text().to_string())?;
    let id = new_id();
    place.pin(&format!("open/{id}"), &snap.tree).map_err(|w| w.text().to_string())?;
    let ms = |t: Option<SystemTime>| t.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
    let large: serde_json::Map<String, Value> = snap.large.iter().map(|(k, (n, t))| (k.clone(), json!([n, ms(*t)]))).collect();
    let v = json!({
        "id": id, "root": place.root, "cwd": place.cwd, "store": place.store.file_name().map(|n| n.to_string_lossy().to_string()),
        "git": place.git, "tree": snap.tree, "uncovered": snap.uncovered, "large": large,
        "said": text_of(ask, "said"), "overlapped": ask["overlapped"].as_bool().unwrap_or(false),
    });
    if let Some(dir) = pend.parent() {
        let _ = std::fs::create_dir_all(dir);
        private_dir(dir);
    }
    let temp = pend.with_extension("tmp");
    std::fs::write(&temp, v.to_string()).and_then(|_| std::fs::rename(&temp, &pend)).map_err(|_| "Files could not be saved for Undo.".to_string())?;
    Ok(json!({"note": said_note, "told": told}))
}

pub fn told(at: &Home, ask: &Value) -> Answer {
    let base = base(at);
    let path = record_path(&base, &text_of(ask, "session")).ok_or("That task is not known.")?;
    let told: Vec<(String, Vec<String>)> = ask["told"].as_array().into_iter().flatten().filter_map(|t| Some((t[0].as_str()?.to_string(), strings(&t[1])))).collect();
    let mut records = read_records(&base, &path);
    for r in records.values_mut() {
        if let Some((_, paths)) = told.iter().find(|(id, _)| *id == r.id) {
            r.told.clone_from(paths);
        }
    }
    if !told.is_empty() {
        write_records(&path, &records);
    }
    Ok(json!({}))
}

pub fn is_command(said: &str) -> bool {
    said.trim().strip_prefix('/').is_some_and(|t| !t.split_whitespace().next().unwrap_or_default().contains('/'))
}

pub fn end(at: &Home, ask: &Value) -> Answer {
    let sid = text_of(ask, "session");
    if ask["drop"].as_bool() == Some(true) {
        drop_pending(at, &sid);
        return Ok(json!({}));
    }
    finish(at, &sid);
    Ok(json!({}))
}

pub fn list(at: &Home, ask: &Value) -> Answer {
    let records = load(&base(at), &text_of(ask, "session"));
    let mut now: HashSet<String> = HashSet::new();
    let mut turns = vec![];
    for r in records.values().rev() {
        let names: Vec<String> = r.changes.iter().map(|s| s.path.rsplit('/').next().unwrap_or(&s.path).to_string()).collect();
        if r.undone.is_none() {
            now.extend(r.changes.iter().map(|s| s.path.clone()));
        }
        let title = if r.said.is_empty() { r.prompt.clone() } else { r.said.lines().next().unwrap_or_default().to_string() };
        let mut t = json!({"ord": r.ord, "title": title, "at": if r.at > 0 { r.at } else { id_ms(&r.id) / 1000 }, "files": names.iter().take(5).collect::<Vec<_>>(), "count": names.len(), "undone": r.undone.is_some()});
        if let Some(why) = r.why {
            t["why"] = json!(why.text());
        }
        turns.push(t);
    }
    let roots: HashSet<String> = records.values().map(|r| slashes(&r.root)).collect();
    Ok(json!({"now": {"files": now.len()}, "turns": turns, "start": {"files": 0}, "keep_days": KEEP_MS / 86_400_000, "roots": roots}))
}

fn mode_of(ask: &Value) -> Mode {
    match ask["mode"].as_str() {
        Some("keep") => Mode::KeepThem,
        Some("replace") => Mode::Replace,
        _ => Mode::Ask,
    }
}

fn precheck(targets: &[&Record]) -> (Vec<String>, Vec<String>) {
    let (mut changed, mut shared, mut seen) = (vec![], vec![], HashSet::new());
    for r in targets {
        let place = place_of(r);
        let Ok(mut blobs) = Blobs::open(&place) else { continue };
        for s in flip_steps(r) {
            if seen.insert(s.path.clone()) && !read_now(&place.root, &s.path).is_ok_and(|now| matches(&now, &s.from, &mut blobs)) {
                changed.push(s.path.clone());
            }
        }
        if r.undone.is_none() {
            shared.extend(r.shared.iter().filter(|p| !changed.contains(p)).cloned());
        }
    }
    shared.sort();
    shared.dedup();
    (changed, shared)
}

fn apply(at: &Home, sid: &str, targets: Vec<&Record>, mode: Mode) -> Answer {
    let base = base(at);
    if mode == Mode::Ask {
        let (changed, shared) = precheck(&targets);
        if !changed.is_empty() || !shared.is_empty() {
            return Ok(json!({"ask": {"changed": changed, "shared": shared}}));
        }
    }
    let (mut turns, mut files, mut kept, mut failed) = (0, 0, 0, vec![]);
    for r in targets {
        match flip(&base, sid, r, if mode == Mode::Ask { Mode::KeepThem } else { mode }) {
            Outcome::Done { kept: k, failed: f, files: n, .. } => {
                turns += usize::from(n > 0);
                files += n;
                kept += k;
                failed.extend(f);
            }
            Outcome::Ask { changed, shared } => return Ok(json!({"ask": {"changed": changed, "shared": shared}})),
            Outcome::Expired if turns == 0 => return Err("These changes are too old to undo.".into()),
            Outcome::Failed(why) if turns == 0 => return Err(why.text().into()),
            _ => break,
        }
    }
    failed.sort();
    failed.dedup();
    Ok(json!({"done": true, "turns": turns, "files": files, "failed": failed, "kept": kept}))
}

pub fn back(at: &Home, ask: &Value) -> Answer {
    let sid = text_of(ask, "session");
    let to = ask["ord"].as_i64().unwrap_or(-1).max(0);
    let records = load(&base(at), &sid);
    let targets: Vec<&Record> = records.values().rev().filter(|r| r.ord as i64 >= to && r.undone.is_none() && !r.changes.is_empty()).collect();
    apply(at, &sid, targets, mode_of(ask))
}

pub fn redo(at: &Home, ask: &Value) -> Answer {
    let sid = text_of(ask, "session");
    let upto = ask["ord"].as_i64().unwrap_or(i64::MAX);
    let records = load(&base(at), &sid);
    let targets: Vec<&Record> = records.values().filter(|r| r.ord as i64 <= upto && r.undone.is_some()).collect();
    apply(at, &sid, targets, mode_of(ask))
}

static MARKS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn mark_begin(server: &Arc<Server>, session: &str, cwd: &str, said: &str) -> Option<String> {
    let overlapped = server.hub.working_in(cwd, session);
    let ask = json!({"session": session, "cwd": cwd, "said": said.chars().take(400).collect::<String>(), "overlapped": overlapped, "command": is_command(said)});
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (bg, sid) = (server.clone(), session.to_string());
    tokio::spawn(async move {
        let _one = MARKS.lock().await;
        let got = super::super::helper_on(&bg, "git.mark_begin", &ask).await;
        if tx.send(got).is_err() {
            let _ = super::super::helper_on(&bg, "git.mark_end", &json!({"session": sid, "drop": true})).await;
        }
    });
    let got = tokio::time::timeout(WAIT, rx).await.ok()?.ok()?.ok()?;
    let note = got["note"].as_str().map(str::to_string)?;
    let (server, ask) = (server.clone(), json!({"session": session, "told": got["told"]}));
    tokio::spawn(async move {
        let _one = MARKS.lock().await;
        let _ = super::super::helper_on(&server, "git.told", &ask).await;
    });
    Some(note)
}

pub async fn held<T>(work: impl std::future::Future<Output = T>) -> T {
    let _one = MARKS.lock().await;
    work.await
}

pub async fn mark_end(server: Arc<Server>, session: String) {
    let _one = MARKS.lock().await;
    let _ = super::super::helper_on(&server, "git.mark_end", &json!({"session": session})).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab(name: &str) -> (PathBuf, Home, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vouy-undo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let project = dir.join("work/aurora");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        (dir.clone(), Home { home: dir.join("home"), work: dir.join("work") }, project)
    }

    fn turn(at: &Home, sid: &str, cwd: &Path, said: &str, edit: impl FnOnce()) {
        begin(at, &json!({"session": sid, "cwd": cwd, "said": said})).unwrap();
        edit();
        end(at, &json!({"session": sid})).unwrap();
    }

    #[test]
    fn turns_go_back_and_come_back() {
        let (dir, at, p) = lab("flip");
        std::fs::write(p.join("src/card.rs"), "old card\n").unwrap();
        turn(&at, "s1", &p, "Save button", || {
            std::fs::write(p.join("src/button.rs"), "button\n").unwrap();
            std::fs::write(p.join("src/save.rs"), "save\n").unwrap();
        });
        turn(&at, "s1", &p, "Do the cards too", || std::fs::write(p.join("src/card.rs"), "new card\n").unwrap());
        let l = list(&at, &json!({"session": "s1"})).unwrap();
        assert_eq!(l["turns"][0]["title"], "Do the cards too");
        assert_eq!(l["turns"][0]["files"][0], "card.rs");
        assert_eq!(l["turns"][1]["count"], 2);
        assert_eq!(l["now"]["files"], 3);
        let done = back(&at, &json!({"session": "s1", "ord": 1})).unwrap();
        assert_eq!(done["turns"], 1);
        assert_eq!(std::fs::read_to_string(p.join("src/card.rs")).unwrap(), "old card\n");
        assert!(p.join("src/button.rs").exists());
        let cmd = begin(&at, &json!({"session": "s1", "cwd": p, "said": "/compact", "command": is_command("/compact")})).unwrap();
        assert!(cmd["note"].is_null() && cmd["told"].as_array().unwrap().is_empty());
        end(&at, &json!({"session": "s1"})).unwrap();
        let note = begin(&at, &json!({"session": "s1", "cwd": p, "said": "next"})).unwrap();
        assert!(note["note"].as_str().unwrap().contains("card.rs"));
        end(&at, &json!({"session": "s1"})).unwrap();
        assert!(begin(&at, &json!({"session": "s1", "cwd": p, "said": "late"})).unwrap()["note"].is_string());
        end(&at, &json!({"session": "s1", "drop": true})).unwrap();
        told(&at, &json!({"session": "s1", "told": note["told"]})).unwrap();
        assert!(begin(&at, &json!({"session": "s1", "cwd": p, "said": "again"})).unwrap()["note"].is_null());
        end(&at, &json!({"session": "s1"})).unwrap();
        assert!(!is_command("/usr/bin is slow") && is_command(" /compact now"));
        std::fs::write(p.join("src/button.rs"), "mine\n").unwrap();
        let asked = back(&at, &json!({"session": "s1", "ord": -1})).unwrap();
        assert_eq!(asked["ask"]["changed"][0], "src/button.rs");
        let kept = back(&at, &json!({"session": "s1", "ord": -1, "mode": "keep"})).unwrap();
        assert_eq!(kept["kept"], 1);
        assert!(!p.join("src/save.rs").exists());
        assert_eq!(std::fs::read_to_string(p.join("src/button.rs")).unwrap(), "mine\n");
        redo(&at, &json!({"session": "s1"})).unwrap();
        assert_eq!(std::fs::read_to_string(p.join("src/card.rs")).unwrap(), "new card\n");
        assert!(p.join("src/save.rs").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn records_keep_the_desktop_format() {
        let base = Path::new("/b");
        let r = Record { id: "0001-1-0".into(), ord: 3, prompt: "Dothecards".into(), said: "Do the cards".into(), root: "/w/a".into(), store: base.join("abc"), ..Default::default() };
        let v = r.to_json();
        assert_eq!(v["store"], "abc");
        assert_eq!(Record::from_json(base, &v), Some(r));
        assert!(record_path(base, "../x").is_none());
    }

    #[test]
    fn a_late_start_leaves_nothing() {
        let (dir, at, p) = lab("late");
        begin(&at, &json!({"session": "s2", "cwd": p, "said": "late"})).unwrap();
        end(&at, &json!({"session": "s2", "drop": true})).unwrap();
        std::fs::write(p.join("x.txt"), "x").unwrap();
        end(&at, &json!({"session": "s2"})).unwrap();
        assert_eq!(list(&at, &json!({"session": "s2"})).unwrap()["turns"].as_array().unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
