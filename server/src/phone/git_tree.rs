use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::super::Place;
use super::super::files::{cut_list, secs, worktrees};
use super::{Answer, branch, git, line, nul, run, top};

struct Tree {
    path: PathBuf,
    branch: Option<String>,
}

fn trees(repo: &Path) -> Result<Vec<Tree>, String> {
    let text = git(repo, &["worktree", "list", "--porcelain"])?;
    let mut out: Vec<Tree> = vec![];
    for l in text.lines() {
        if let Some(p) = l.strip_prefix("worktree ") {
            out.push(Tree { path: PathBuf::from(p), branch: None });
        } else if let (Some(b), Some(t)) = (l.strip_prefix("branch refs/heads/"), out.last_mut()) {
            t.branch = Some(b.to_string());
        }
    }
    Ok(out)
}

fn count(dir: &Path, args: &[&str]) -> u64 {
    let mut all = vec!["rev-list", "--count"];
    all.extend(args);
    line(dir, &all).and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn dirty(dir: &Path, extra: &[&str]) -> Result<(Vec<String>, Vec<String>), String> {
    let mut args = vec!["status", "--porcelain", "-z"];
    args.extend(extra);
    let text = git(dir, &args)?;
    let (mut changed, mut ignored) = (vec![], vec![]);
    let mut parts = text.split('\0');
    while let Some(entry) = parts.next() {
        let (Some(code), Some(path)) = (entry.get(..2), entry.get(3..)) else { continue };
        if code == "!!" {
            ignored.push(path.to_string());
            continue;
        }
        changed.push(path.to_string());
        if code.contains(['R', 'C'])
            && let Some(old) = parts.next()
        {
            changed.push(old.to_string());
        }
    }
    Ok((changed, ignored))
}

fn shown(branch: &str, root: &Path) -> String {
    let id = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let b = branch.strip_prefix("vouy/").or_else(|| branch.strip_prefix("vouy-")).unwrap_or(branch);
    b.strip_suffix(&format!("-{id}")).unwrap_or(b).to_string()
}

fn main_of(dir: &Path) -> Result<(Tree, Vec<Tree>), String> {
    let at = top(dir).ok_or("This folder is not a git project.")?;
    let mut all = trees(&at)?;
    if all.is_empty() {
        return Err("This folder is not a git project.".into());
    }
    let main = all.remove(0);
    Ok((main, all))
}

fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

pub fn list(at: &Place, dir: &Path) -> Answer {
    let (main, rest) = main_of(dir)?;
    let base = main.branch.clone().unwrap_or_default();
    let home = worktrees(at).canonicalize().ok();
    let mut rows = vec![];
    for t in rest.iter().filter(|t| t.path.is_dir()) {
        let Some(b) = &t.branch else { continue };
        let ahead = if base.is_empty() { 0 } else { count(&main.path, &[&format!("refs/heads/{b}"), "--not", &format!("refs/heads/{base}")]) };
        let changed = dirty(&t.path, &[]).map_or(0, |d| d.0.len());
        let own = home.as_ref().is_some_and(|h| real(&t.path).starts_with(h));
        let last = line(&t.path, &["log", "-1", "--format=%ct"]).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0).max(secs(std::fs::metadata(&t.path).and_then(|m| m.modified())));
        rows.push(json!({"name": shown(b, &t.path), "branch": b, "path": real(&t.path), "cwd": real(&t.path), "base": base, "ahead": ahead, "changed": changed, "own": own, "last": last}));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r["last"].as_u64().unwrap_or(0)));
    let (rows, cut) = cut_list(rows);
    let name = main.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let changed = dirty(&main.path, &[]).map_or(0, |d| d.0.len());
    Ok(json!({"project": name, "main": {"branch": main.branch, "path": real(&main.path), "changed": changed}, "worktrees": rows, "cut": cut}))
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

fn slug(text: &str, max: usize) -> String {
    let mut out = String::new();
    for word in text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        if !out.is_empty() && out.len() + 1 + word.len() > max {
            break;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(&word.to_ascii_lowercase());
    }
    out.truncate(max);
    out
}

fn new_id() -> String {
    let mut raw = [0u8; 6];
    let _ = getrandom::fill(&mut raw);
    raw.iter().map(|b| b"0123456789abcdefghijklmnopqrstuvwxyz"[(*b % 36) as usize] as char).collect()
}

fn has_ref(dir: &Path, name: &str) -> bool {
    run(dir, &["show-ref", "--verify", "--quiet", name]).is_ok_and(|o| o.code == 0)
}

pub fn add(at: &Place, dir: &Path, title: &str) -> Answer {
    let repo = top(dir).ok_or("This folder isn't a Git repository.")?;
    let prefix = line(dir, &["rev-parse", "--show-prefix"]).unwrap_or_default().trim_end_matches('/').to_string();
    let head = line(dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).ok_or("Make a first commit to use worktrees.")?;
    let base = branch(dir).ok_or("Switch to a branch first, so there is somewhere to merge.")?;
    if !prefix.is_empty() && line(&repo, &["cat-file", "-t", &format!("{head}:{prefix}")]).as_deref() != Some("tree") {
        return Err("Commit this folder first. A worktree only has committed files.".into());
    }
    let name = repo.file_name().map(|n| slug(&n.to_string_lossy(), 24)).filter(|s| !s.is_empty()).unwrap_or_else(|| "project".into());
    let parent = worktrees(at).join(format!("{name}-{:08x}", fnv(&repo.to_string_lossy()) as u32));
    std::fs::create_dir_all(&parent).map_err(|_| "The worktree folder could not be made.".to_string())?;
    let parent = real(&parent);
    let words = Some(slug(title, 32)).filter(|s| !s.is_empty()).unwrap_or_else(|| "task".into());
    let lead = if has_ref(&repo, "refs/heads/vouy") { "vouy-" } else { "vouy/" };
    for _ in 0..20 {
        let id = new_id();
        let b = format!("{lead}{words}-{id}");
        let root = parent.join(&id);
        if root.exists() || has_ref(&repo, &format!("refs/heads/{b}")) {
            continue;
        }
        let rs = root.to_string_lossy().into_owned();
        if let Err(e) = git(&repo, &["worktree", "add", "-q", "--no-track", "-b", &b, &rs, &head]) {
            if root.exists() {
                let _ = run(&repo, &["worktree", "remove", "--force", &rs]);
            }
            if line(&repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).as_deref() == Some(head.as_str()) {
                let _ = run(&repo, &["branch", "-D", &b]);
            }
            return Err(e);
        }
        let mut cwd = root.clone();
        cwd.extend(prefix.split('/').filter(|p| !p.is_empty()));
        return Ok(json!({"path": root, "cwd": cwd, "branch": b, "base": base}));
    }
    Err("Could not find a free branch name.".into())
}

struct Wt {
    repo: PathBuf,
    root: PathBuf,
    branch: String,
    base: String,
}

fn find(dir: &Path) -> Result<Wt, String> {
    let (main, rest) = main_of(dir)?;
    let here = real(&top(dir).ok_or("This folder is not a git project.")?);
    let t = rest.into_iter().find(|t| real(&t.path) == here).ok_or("This is the project folder, not a worktree.")?;
    Ok(Wt { repo: main.path, root: t.path, branch: t.branch.ok_or("The worktree isn't on a branch.")?, base: main.branch.ok_or("The main folder isn't on a branch. Switch it to a branch, then merge.")? })
}

fn path_exists(dir: &Path, name: &str) -> bool {
    line(dir, &["rev-parse", "--git-path", name]).is_some_and(|p| dir.join(p).exists())
}

fn busy(dir: &Path) -> bool {
    ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"].iter().any(|n| path_exists(dir, n)) || line(dir, &["ls-files", "--unmerged"]).is_some()
}

fn commit_pending(w: &Wt, title: &str) -> Result<(), String> {
    git(&w.root, &["add", "-A"])?;
    let staged = run(&w.root, &["diff", "--cached", "--quiet"])?;
    if staged.code == 1 || path_exists(&w.root, "MERGE_HEAD") {
        let first = title.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Update from task");
        git(&w.root, &["commit", "-q", "-m", first])?;
    } else if staged.code != 0 {
        return Err(super::said(&staged.err));
    }
    Ok(())
}

fn overlap(w: &Wt, incoming: &[String]) -> Result<Vec<String>, String> {
    let (dirty, _) = dirty(&w.repo, &["--untracked-files=all"])?;
    let tracked: HashSet<String> = nul(&git(&w.repo, &["ls-tree", "-r", "--name-only", "-z", "HEAD"])?).into_iter().collect();
    let clash = |a: &str, b: &str| a == b || a.strip_prefix(b).is_some_and(|r| r.starts_with('/')) || b.strip_prefix(a).is_some_and(|r| r.starts_with('/'));
    let mut hits = vec![];
    for path in incoming {
        if let Some(d) = dirty.iter().find(|d| clash(path, d.trim_end_matches('/'))) {
            hits.push(d.clone());
        } else if !tracked.contains(path) && w.repo.join(path).symlink_metadata().is_ok() {
            hits.push(path.clone());
        }
    }
    hits.sort();
    hits.dedup();
    Ok(hits)
}

pub fn merge(_at: &Place, dir: &Path, title: &str) -> Answer {
    let w = find(dir)?;
    if busy(&w.repo) {
        return Err("The main folder is in the middle of another merge or rebase. Finish that first.".into());
    }
    commit_pending(&w, title)?;
    let (base, b) = (format!("refs/heads/{}", w.base), format!("refs/heads/{}", w.branch));
    let ahead = count(&w.repo, &[&b, "--not", &base]);
    if ahead == 0 {
        return Ok(json!({"nothing": true}));
    }
    let trial = run(&w.repo, &["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", &base, &b])?;
    let incoming = match trial.code {
        0 | 1 => {
            let mut parts = nul(&trial.out);
            if parts.is_empty() {
                return Err(super::said(&trial.err));
            }
            let tree = parts.remove(0);
            if trial.code == 1 {
                parts.sort();
                parts.dedup();
                return Ok(json!({"conflicts": parts}));
            }
            git(&w.repo, &["diff-tree", "-r", "--no-renames", "--name-only", "-z", &base, &tree])?
        }
        _ => git(&w.repo, &["diff", "--no-renames", "--name-only", "-z", &format!("{base}...{b}")])?,
    };
    let hits = overlap(&w, &nul(&incoming))?;
    if !hits.is_empty() {
        return Ok(json!({"overlap": hits}));
    }
    let out = run(&w.repo, &["-c", "merge.autoStash=false", "merge", "-q", "--ff", "--commit", "--no-squash", "--no-edit", &w.branch])?;
    if out.code == 0 {
        return Ok(json!({"merged": ahead}));
    }
    if path_exists(&w.repo, "MERGE_HEAD") {
        let files = nul(&git(&w.repo, &["diff", "--name-only", "--diff-filter=U", "-z"])?);
        git(&w.repo, &["merge", "--abort"])?;
        if !files.is_empty() {
            return Ok(json!({"conflicts": files}));
        }
    }
    Err(super::said(&out.err))
}

fn check(w: &Wt) -> Result<(Value, bool), String> {
    let b = format!("refs/heads/{}", w.branch);
    let unmerged = count(&w.repo, &[&b, "--not", &format!("refs/heads/{}", w.base)]);
    let (dirt, _) = dirty(&w.root, &["--untracked-files=normal", "--ignore-submodules=none"])?;
    let stray = count(&w.root, &["HEAD", "--not", "--branches", "--tags", "--remotes"]);
    let nested = git(&w.root, &["ls-files", "--stage", "-z"])?.split('\0').any(|l| l.starts_with("160000 "));
    let force = !dirt.is_empty() || stray > 0 || nested;
    Ok((json!({"dirty": dirt, "unmerged": unmerged, "stray": stray}), force))
}

pub fn remove(at: &Place, dir: &Path, sure: &Value) -> Answer {
    let w = find(dir)?;
    let home = worktrees(at).canonicalize().map_err(|_| "Only worktrees Vouy made can be removed here.".to_string())?;
    if !real(&w.root).starts_with(&home) {
        return Err("Only worktrees Vouy made can be removed here.".into());
    }
    let (now, force) = check(&w)?;
    let asks = force || now["unmerged"].as_u64().unwrap_or(0) > 0;
    if asks && *sure != now {
        return Ok(json!({"confirm": now}));
    }
    let root = w.root.to_string_lossy().into_owned();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&root);
    git(&w.repo, &args)?;
    if let Some(parent) = w.root.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    let b = format!("refs/heads/{}", w.branch);
    let merged = has_ref(&w.repo, &b) && run(&w.repo, &["merge-base", "--is-ancestor", &b, &format!("refs/heads/{}", w.base)]).is_ok_and(|o| o.code == 0);
    let gone = merged && run(&w.repo, &["branch", "-d", &w.branch]).is_ok_and(|o| o.code == 0);
    Ok(json!({"removed": true, "branch_gone": gone}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &Path, args: &[&str]) {
        assert!(super::super::cmd(dir).args(args).output().unwrap().status.success(), "{args:?}");
    }

    #[test]
    fn a_worktree_is_made_merged_and_removed() {
        let lab = std::env::temp_dir().join(format!("vouy-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&lab);
        let repo = lab.join("work/aurora");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(lab.join("home")).unwrap();
        let at = Place { home: lab.join("home"), work: lab.join("work") };
        sh(&repo, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "Sam"), ("user.email", "sam@example.com"), ("commit.gpgsign", "false")] {
            sh(&repo, &["config", k, v]);
        }
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        sh(&repo, &["add", "-A"]);
        sh(&repo, &["commit", "-qm", "first"]);
        let made = add(&at, &repo, "Fix the login").unwrap();
        let root = PathBuf::from(made["path"].as_str().unwrap());
        assert!(made["branch"].as_str().unwrap().starts_with("vouy/fix-the-login-"));
        std::fs::write(root.join("b.txt"), "two\n").unwrap();
        let l = list(&at, &repo).unwrap();
        assert_eq!(l["worktrees"][0]["name"], "fix-the-login");
        assert_eq!(l["worktrees"][0]["changed"], 1);
        assert!(remove(&at, &root, &Value::Null).unwrap()["confirm"]["dirty"][0] == "b.txt");
        assert_eq!(merge(&at, &root, "Add b").unwrap()["merged"], 1);
        assert_eq!(std::fs::read_to_string(repo.join("b.txt")).unwrap(), "two\n");
        let gone = remove(&at, &root, &Value::Null).unwrap();
        assert_eq!(gone["branch_gone"], true);
        assert!(!root.exists());
        let _ = std::fs::remove_dir_all(lab);
    }
}
