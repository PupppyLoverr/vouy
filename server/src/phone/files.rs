use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::Digest;

use super::git::{self, literal};
use super::{Answer, Place, unknown};

#[path = "files_find.rs"]
mod find;
#[path = "files_upload.rs"]
pub mod upload;

pub const ROWS: usize = 500;
pub const TEXT: u64 = 1 << 20;
pub const PICTURE: u64 = 8 << 20;

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    let path = text_of(ask, "path");
    match verb {
        "projects" => projects(at),
        "project" => project(at, &reach(at, &path)?),
        "list" => list(at, &reach(at, &path)?),
        "read" => read(at, &reach(at, &path)?),
        "picture" => picture(&reach(at, &path)?),
        "write" => write(at, &path, &text_of(ask, "text"), &text_of(ask, "hash")),
        "rename" => rename(at, &entry(at, &path)?, &text_of(ask, "name")),
        "mkdir" => mkdir(at, &reach(at, &path)?, &text_of(ask, "name")),
        "upload" => upload::answer(at, &super::crew::kit::me()?, ask),
        "find" => find::find(at, &path, &text_of(ask, "q"), ask["text"].as_bool() != Some(false)),
        _ => Err(unknown()),
    }
}

pub fn text_of(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

pub fn cut_list(mut rows: Vec<Value>) -> (Vec<Value>, bool) {
    let cut = rows.len() > ROWS;
    rows.truncate(ROWS);
    (rows, cut)
}

pub fn secs(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

pub fn worktrees(at: &Place) -> PathBuf {
    at.home.join(".vouy/worktrees")
}

fn roots(at: &Place) -> Vec<PathBuf> {
    [at.work.clone(), worktrees(at)].into_iter().filter_map(|p| p.canonicalize().ok()).collect()
}

fn inside(at: &Place, real: &Path) -> bool {
    roots(at).iter().any(|r| real.starts_with(r)) && !real.components().any(|c| c.as_os_str() == ".git")
}

fn joined(at: &Place, raw: &str) -> Result<PathBuf, String> {
    if raw.contains('\0') || raw.len() > 4096 {
        return Err("That path is not valid.".into());
    }
    let p = Path::new(raw.trim());
    Ok(if p.is_absolute() { p.to_path_buf() } else { at.work.join(p) })
}

pub fn reach(at: &Place, raw: &str) -> Result<PathBuf, String> {
    let real = joined(at, raw)?.canonicalize().map_err(|_| "That file or folder is not there anymore.".to_string())?;
    if !inside(at, &real) {
        return Err("Only files in your projects can be opened.".into());
    }
    Ok(real)
}

fn entry(at: &Place, raw: &str) -> Result<PathBuf, String> {
    let wanted = joined(at, raw)?;
    let (Some(dir), Some(name)) = (wanted.parent(), wanted.file_name()) else { return reach(at, raw) };
    let real = reach(at, &dir.to_string_lossy())?.join(name);
    if real.symlink_metadata().is_err() {
        return Err("That file or folder is not there anymore.".into());
    }
    if !inside(at, &real) {
        return Err("Only files in your projects can be changed.".into());
    }
    Ok(real)
}

pub fn name_ok(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let bad = name.is_empty() || name.len() > 255 || name == "." || name == ".." || name.eq_ignore_ascii_case(".git") || name.starts_with('-') || name.contains(['/', '\\']) || name.chars().any(char::is_control);
    if bad { Err("Pick a name without slashes.".into()) } else { Ok(name) }
}

fn fresh(at: &Place, dir: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name_ok(name)?;
    if !dir.is_dir() || !inside(at, dir) {
        return Err("Only files in your projects can be changed.".into());
    }
    let to = dir.join(name);
    if to.symlink_metadata().is_ok() {
        return Err("Something with that name is already there.".into());
    }
    Ok(to)
}

pub fn project_of(at: &Place, real: &Path) -> (String, PathBuf) {
    for root in roots(at) {
        let Ok(rest) = real.strip_prefix(&root) else { continue };
        let parts: Vec<Component> = rest.components().collect();
        if root.ends_with(".vouy/worktrees") && parts.len() >= 2 {
            let group = parts[0].as_os_str().to_string_lossy();
            let name = group.rsplit_once('-').map_or(group.to_string(), |(n, _)| n.to_string());
            return (name, root.join(parts[0]).join(parts[1]));
        }
        if let Some(first) = parts.first() {
            return (first.as_os_str().to_string_lossy().into_owned(), root.join(first));
        }
        return (String::new(), root);
    }
    (String::new(), real.to_path_buf())
}

pub fn slashes(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

pub fn shown_where(at: &Place, real: &Path) -> String {
    let (name, root) = project_of(at, real);
    let rest = real.parent().and_then(|p| p.strip_prefix(&root).ok()).map(slashes).unwrap_or_default();
    if rest.is_empty() { name } else { format!("{name}/{rest}") }
}

fn head_of(dir: &Path) -> Option<(String, PathBuf)> {
    let dot = dir.join(".git");
    let gitdir = if dot.is_dir() {
        dot
    } else {
        let t = std::fs::read_to_string(&dot).ok()?;
        let p = PathBuf::from(t.trim().strip_prefix("gitdir:")?.trim());
        if p.is_absolute() { p } else { dir.join(p) }
    };
    let head = std::fs::read_to_string(gitdir.join("HEAD")).ok()?;
    let branch = head.trim().strip_prefix("ref: refs/heads/").map_or_else(|| head.trim().chars().take(7).collect(), str::to_string);
    Some((branch, gitdir))
}

fn about(dir: &Path) -> Value {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let disk = secs(std::fs::metadata(dir).and_then(|m| m.modified()));
    match head_of(dir) {
        Some((branch, gitdir)) => {
            let logged = secs(std::fs::metadata(gitdir.join("logs/HEAD")).and_then(|m| m.modified()));
            let index = secs(std::fs::metadata(gitdir.join("index")).and_then(|m| m.modified()));
            json!({"name": name, "path": dir, "git": true, "branch": branch, "last": disk.max(logged).max(index)})
        }
        None => json!({"name": name, "path": dir, "git": false, "branch": null, "last": disk}),
    }
}

fn projects(at: &Place) -> Answer {
    let work = at.work.canonicalize().map_err(|_| "The work folder is missing on the server.".to_string())?;
    let mut rows: Vec<Value> = std::fs::read_dir(&work).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.') && e.file_name() != "lost+found")
        .map(|e| about(&e.path()))
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r["last"].as_u64().unwrap_or(0)));
    let (rows, cut) = cut_list(rows);
    Ok(json!({"work": work, "projects": rows, "cut": cut}))
}

fn project(at: &Place, real: &Path) -> Answer {
    let (_, root) = project_of(at, real);
    let mut v = about(&root);
    let changes = git::changed_count(&root);
    v["changed"] = json!(changes.0);
    v["adds"] = json!(changes.1);
    v["dels"] = json!(changes.2);
    let trees = git::line(&root, &["worktree", "list", "--porcelain"]).map_or(0, |t| t.lines().filter(|l| l.starts_with("worktree ")).count().saturating_sub(1));
    v["worktrees"] = json!(trees);
    Ok(v)
}

fn changed_here(dir: &Path) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let Some(top) = git::top(dir) else { return out };
    let prefix = dir.strip_prefix(&top).map(slashes).unwrap_or_default();
    let Ok(text) = git::git(dir, &["status", "--porcelain", "-z", "--untracked-files=all", "--", "."]) else { return out };
    let mut parts = text.split('\0');
    while let Some(entry) = parts.next() {
        let (Some(code), Some(path)) = (entry.get(..2), entry.get(3..)) else { continue };
        if code.contains(['R', 'C']) {
            parts.next();
        }
        let rest = if prefix.is_empty() { Some(path) } else { path.strip_prefix(&prefix).and_then(|r| r.strip_prefix('/')) };
        if let Some(first) = rest.and_then(|r| r.split('/').next()).filter(|f| !f.is_empty()) {
            out.insert(first.to_string());
        }
    }
    out
}

fn list(at: &Place, dir: &Path) -> Answer {
    if !dir.is_dir() {
        return Err("That is not a folder.".into());
    }
    let changed = changed_here(dir);
    let mut rows: Vec<(bool, String, Value)> = vec![];
    for e in std::fs::read_dir(dir).map_err(|_| "This folder can't be read.".to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        let Ok(meta) = e.path().symlink_metadata() else { continue };
        let kind = if meta.file_type().is_symlink() { "link" } else if meta.is_dir() { "dir" } else { "file" };
        let mut row = json!({"name": name, "kind": kind, "size": if meta.is_file() { meta.len() } else { 0 }, "changed": changed.contains(&name)});
        if meta.is_dir() {
            row["count"] = json!(std::fs::read_dir(e.path()).map_or(0, |r| r.flatten().filter(|c| c.file_name() != ".git").count()));
        }
        rows.push((!meta.is_dir(), name.to_lowercase(), row));
        if rows.len() > 20_000 {
            break;
        }
    }
    rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let (items, cut) = cut_list(rows.into_iter().map(|r| r.2).collect());
    let (name, root) = project_of(at, dir);
    let crumbs: Vec<String> = dir.strip_prefix(&root).map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    Ok(json!({"path": dir, "project": name, "root": root, "crumbs": crumbs, "git": git::top(dir).is_some(), "items": items, "cut": cut}))
}

pub fn language(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    match (lower.as_str(), ext) {
        ("dockerfile" | "containerfile", _) => "dockerfile",
        ("makefile" | "gnumakefile", _) => "makefile",
        (_, "rs") => "rust",
        (_, "ts" | "tsx" | "mts" | "cts") => "typescript",
        (_, "js" | "jsx" | "mjs" | "cjs") => "javascript",
        (_, "py") => "python",
        (_, "go") => "go",
        (_, "zig") => "zig",
        (_, "swift") => "swift",
        (_, "kt" | "kts") => "kotlin",
        (_, "java") => "java",
        (_, "c" | "h") => "c",
        (_, "cc" | "cpp" | "cxx" | "hpp" | "hh") => "cpp",
        (_, "cs") => "csharp",
        (_, "rb") => "ruby",
        (_, "php") => "php",
        (_, "md" | "markdown") => "markdown",
        (_, "css" | "scss" | "less") => "css",
        (_, "html" | "htm") => "html",
        (_, "json" | "jsonc") => "json",
        (_, "toml") => "toml",
        (_, "yml" | "yaml") => "yaml",
        (_, "xml" | "svg") => "xml",
        (_, "sh" | "bash" | "zsh" | "fish") => "shell",
        (_, "sql") => "sql",
        (_, "lua") => "lua",
        (_, "dart") => "dart",
        (_, "vue") => "vue",
        (_, "svelte") => "svelte",
        _ => "text",
    }
}

pub fn hash(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn hunk_lines(diff: &str) -> Vec<u64> {
    let mut out = vec![];
    for l in diff.lines().filter(|l| l.starts_with("@@ ")) {
        let Some(new) = l.split(' ').find(|w| w.starts_with('+')) else { continue };
        let mut it = new[1..].split(',');
        let start: u64 = it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let len: u64 = it.next().and_then(|n| n.parse().ok()).unwrap_or(1);
        out.extend(start..start + len);
    }
    out
}

fn changed_lines(file: &Path) -> (Vec<u64>, bool) {
    let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else { return (vec![], false) };
    if git::top(dir).is_none() {
        return (vec![], false);
    }
    let name = literal(&name.to_string_lossy());
    let tracked = git::line(dir, &["ls-files", "--", &name]).is_some();
    let head = git::head(dir);
    let Some(head) = head.filter(|_| tracked) else {
        let ignored = !tracked && git::run(dir, &["check-ignore", "-q", "--", &name]).is_ok_and(|o| o.code == 0);
        return (vec![], !ignored);
    };
    let diff = git::git(dir, &["diff", "-U0", "--no-color", "--no-ext-diff", "--no-textconv", &head, "--", &name]).unwrap_or_default();
    (hunk_lines(&diff), false)
}

fn read(at: &Place, file: &Path) -> Answer {
    let meta = std::fs::metadata(file).map_err(|_| "That file is not there anymore.".to_string())?;
    if !meta.is_file() {
        return Err("That is not a file.".into());
    }
    if meta.len() > TEXT {
        return Err("This file is over 1 MB, too big to open here.".into());
    }
    let bytes = std::fs::read(file).map_err(|_| "This file can't be read.".to_string())?;
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return Err("This file is not text.".into());
    }
    let text = String::from_utf8(bytes.clone()).map_err(|_| "This file is not text.".to_string())?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (changed, fresh) = changed_lines(file);
    Ok(json!({"path": file, "name": name, "where": shown_where(at, file), "text": text, "language": language(&name), "size": meta.len(), "hash": hash(&bytes), "changed": changed, "fresh": fresh, "lines": text.lines().count()}))
}

fn picture_type(name: &str) -> Option<&'static str> {
    let ext = name.to_lowercase().rsplit_once('.').map(|(_, e)| e.to_string())?;
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "aiff" => "audio/aiff",
        _ => return None,
    })
}

fn picture(file: &Path) -> Answer {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let kind = picture_type(&name).ok_or("This is not a picture or a PDF.")?;
    let meta = std::fs::metadata(file).map_err(|_| "That file is not there anymore.".to_string())?;
    if !meta.is_file() {
        return Err("That is not a file.".into());
    }
    if meta.len() > PICTURE {
        return Err("This picture is over 8 MB, too big to open here.".into());
    }
    let bytes = std::fs::read(file).map_err(|_| "This file can't be read.".to_string())?;
    Ok(json!({"path": file, "name": name, "type": kind, "size": meta.len(), "limit": PICTURE, "data": base64::engine::general_purpose::STANDARD.encode(bytes)}))
}

fn write(at: &Place, raw: &str, text: &str, was: &str) -> Answer {
    if text.len() as u64 > TEXT {
        return Err("This text is over 1 MB, too big to save here.".into());
    }
    let wanted = joined(at, raw)?;
    let (dir, name) = match (wanted.parent(), wanted.file_name()) {
        (Some(d), Some(n)) => (d.canonicalize().map_err(|_| "That folder is not there anymore.".to_string())?, n.to_string_lossy().into_owned()),
        _ => return Err("That path is not valid.".into()),
    };
    let name = name_ok(&name)?.to_string();
    if !inside(at, &dir) {
        return Err("Only files in your projects can be changed.".into());
    }
    let target = dir.join(&name);
    if target.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        let real = reach(at, &target.to_string_lossy())?;
        return write(at, &real.to_string_lossy(), text, was);
    }
    let _one = std::fs::File::open(&dir).ok().filter(|f| f.lock().is_ok());
    let meta = target.symlink_metadata();
    let mode = match &meta {
        Ok(m) if m.file_type().is_symlink() => return Err("This file was moved or deleted since you opened it.".into()),
        Ok(m) if !m.is_file() => return Err("That is not a file.".into()),
        Ok(m) => {
            let now = std::fs::read(&target).map_err(|_| "This file can't be read.".to_string())?;
            if was.is_empty() {
                return Err("Something with that name is already there.".into());
            }
            if hash(&now) != was {
                return Err("This file changed since you opened it. Open it again to see the new version.".into());
            }
            Some(m.permissions())
        }
        Err(_) if !was.is_empty() => return Err("This file was moved or deleted since you opened it.".into()),
        Err(_) => None,
    };
    let mut raw = [0u8; 6];
    let _ = getrandom::fill(&mut raw);
    let temp = dir.join(format!(".vouy-undo-save-{}", raw.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|_| "The file could not be saved.".to_string())?;
    let done = (|| {
        std::io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()?;
        if let Some(p) = mode {
            std::fs::set_permissions(&temp, p)?;
        }
        std::fs::rename(&temp, &target)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
        return Err("The file could not be saved.".into());
    }
    Ok(json!({"path": target, "hash": hash(text.as_bytes()), "size": text.len()}))
}

fn rename(at: &Place, from: &Path, name: &str) -> Answer {
    let (Some(dir), Some(_)) = (from.parent(), from.file_name()) else { return Err("That can't be renamed.".into()) };
    let trees = worktrees(at).canonicalize().ok();
    let in_trees = trees.as_ref().is_some_and(|t| from.starts_with(t) && from.strip_prefix(t).is_ok_and(|r| r.components().count() <= 2));
    if roots(at).iter().any(|r| r == from) || in_trees {
        return Err("That can't be renamed.".into());
    }
    let to = fresh(at, dir, name)?;
    std::fs::rename(from, &to).map_err(|_| "It could not be renamed.".to_string())?;
    Ok(json!({"path": to}))
}

fn mkdir(at: &Place, dir: &Path, name: &str) -> Answer {
    let to = fresh(at, dir, name)?;
    std::fs::create_dir(&to).map_err(|_| "The folder could not be made.".to_string())?;
    Ok(json!({"path": to}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab(name: &str) -> (PathBuf, Place) {
        let dir = std::env::temp_dir().join(format!("vouy-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work/aurora/src")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let place = Place { home: dir.join("home"), work: dir.join("work") };
        (dir, place)
    }

    #[test]
    fn two_saves_of_the_same_version_do_not_both_win() {
        let (dir, at) = lab("race");
        let at = std::sync::Arc::new(at);
        for round in 0..20 {
            std::fs::write(dir.join("work/aurora/notes.md"), format!("start {round}")).unwrap();
            let was = hash(format!("start {round}").as_bytes());
            let all: Vec<_> = (0..4).map(|n| {
                let (at, was) = (at.clone(), was.clone());
                std::thread::spawn(move || write(&at, "aurora/notes.md", &format!("phone {n}"), &was).is_ok())
            }).collect();
            let won = all.into_iter().filter_map(|t| t.join().ok()).filter(|ok| *ok).count();
            assert_eq!(won, 1, "round {round}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn paths_stay_in_the_work_folder() {
        let (dir, at) = lab("reach");
        std::fs::write(dir.join("secret"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("secret"), dir.join("work/aurora/link")).unwrap();
        assert!(reach(&at, "aurora/src").is_ok());
        assert!(reach(&at, "../secret").is_err());
        assert!(reach(&at, &dir.join("secret").to_string_lossy()).is_err());
        #[cfg(unix)]
        assert!(reach(&at, "aurora/link").is_err());
        std::fs::create_dir_all(dir.join("work/aurora/.git")).unwrap();
        assert!(reach(&at, "aurora/.git").is_err());
        assert!(name_ok("-rf").is_err() && name_ok("a/b").is_err() && name_ok(".git").is_err() && name_ok("card.rs").is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn writes_refuse_a_file_that_changed() {
        let (dir, at) = lab("write");
        let made = write(&at, "aurora/src/card.rs", "one\n", "").unwrap();
        let h = made["hash"].as_str().unwrap().to_string();
        assert!(write(&at, "aurora/src/card.rs", "two\n", "").is_err());
        let next = write(&at, "aurora/src/card.rs", "two\n", &h).unwrap();
        assert!(write(&at, "aurora/src/card.rs", "three\n", &h).unwrap_err().contains("changed"));
        assert!(write(&at, "aurora/src/card.rs", "three\n", next["hash"].as_str().unwrap()).is_ok());
        assert!(write(&at, "../outside.txt", "x", "").is_err());
        assert_eq!(std::fs::read_to_string(dir.join("work/aurora/src/card.rs")).unwrap(), "three\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lists_put_folders_first() {
        let (dir, at) = lab("list");
        std::fs::write(dir.join("work/aurora/b.rs"), "x").unwrap();
        std::fs::write(dir.join("work/aurora/A.md"), "x").unwrap();
        std::fs::create_dir(dir.join("work/aurora/zeta")).unwrap();
        let v = list(&at, &reach(&at, "aurora").unwrap()).unwrap();
        let names: Vec<&str> = v["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["src", "zeta", "A.md", "b.rs"]);
        assert_eq!(v["project"], "aurora");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hunks_give_new_line_numbers() {
        assert_eq!(hunk_lines("@@ -1 +1 @@\n-a\n+b\n@@ -9,0 +10,3 @@\n"), vec![1, 10, 11, 12]);
        assert_eq!(language("card.rs"), "rust");
        assert_eq!(language("Dockerfile"), "dockerfile");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_renamed_not_what_it_points_to() {
        let (dir, at) = lab("relink");
        std::fs::write(dir.join("work/aurora/src/card.rs"), "x").unwrap();
        std::os::unix::fs::symlink("src/card.rs", dir.join("work/aurora/card")).unwrap();
        rename(&at, &entry(&at, "aurora/card").unwrap(), "cards").unwrap();
        assert!(dir.join("work/aurora/src/card.rs").exists());
        assert!(dir.join("work/aurora/cards").symlink_metadata().unwrap().file_type().is_symlink());
        assert!(entry(&at, "../work").is_err() && entry(&at, "aurora/../../x").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
