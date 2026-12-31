use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use super::files::{cut_list, reach, text_of};
use super::{Answer, Live, Place, unknown};

#[path = "git_diff.rs"]
mod diff;
#[path = "git_remote.rs"]
mod remote;
#[path = "git_tree.rs"]
mod tree;
#[path = "git_undo.rs"]
pub mod undo;

pub use diff::changed_count;

pub const LIVE: &[&str] = &["message", "undo", "undo_back", "undo_redo", "mark_begin", "mark_end", "told", "describe", "turns"];

pub struct Out {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Out {
    pub fn ok(self) -> Result<String, String> {
        if self.code == 0 { Ok(self.out) } else { Err(said(&self.err)) }
    }
}

pub fn cmd(dir: &Path) -> Command {
    let mut c = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            c.env_remove(key);
        }
    }
    c.env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").env("GIT_EDITOR", "true").env("LC_ALL", "C");
    c.args(["-c", "core.quotepath=false", "-c", "color.ui=false"]).current_dir(dir).stdin(Stdio::null());
    c
}

pub fn run(dir: &Path, args: &[&str]) -> Result<Out, String> {
    let got = cmd(dir).args(args).output().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "Git is not installed on the server.".to_string() } else { e.to_string() })?;
    Ok(Out { code: got.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&got.stdout).into_owned(), err: String::from_utf8_lossy(&got.stderr).into_owned() })
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    run(dir, args)?.ok()
}

pub fn line(dir: &Path, args: &[&str]) -> Option<String> {
    git(dir, args).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

pub fn said(err: &str) -> String {
    let l = err.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("hint:")).find(|l| l.starts_with("fatal:") || l.starts_with("error:")).or_else(|| err.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with("hint:")));
    let Some(l) = l else { return "Git did not say why it stopped.".into() };
    if l.contains("Please tell me who you are") || l.contains("empty ident") || l.contains("unable to auto-detect email") {
        return "Git does not know a name and email on the server. Set them with git config user.name and user.email.".into();
    }
    let l = super::machine::clean(l.trim_start_matches("fatal:").trim_start_matches("error:").trim());
    let mut s: String = l.chars().take(240).collect();
    if let Some(c) = s.get(..1) {
        s = c.to_uppercase() + &s[1..];
    }
    if !s.ends_with(['.', '?']) {
        s.push('.');
    }
    s
}

pub fn top(dir: &Path) -> Option<PathBuf> {
    line(dir, &["rev-parse", "--show-toplevel"]).map(PathBuf::from)
}

pub fn branch(dir: &Path) -> Option<String> {
    line(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])
}

pub fn head(dir: &Path) -> Option<String> {
    line(dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
}

pub fn nul(text: &str) -> Vec<String> {
    text.split('\0').filter(|s| !s.is_empty()).map(str::to_string).collect()
}

pub fn literal(path: &str) -> String {
    format!(":(literal){path}")
}

pub fn safe_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 200 || name.starts_with('-') || name.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Pick a branch name without spaces.".into());
    }
    Ok(name)
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "changes" => diff::changes(&reach(at, &text_of(ask, "path"))?),
        "diff" => diff::rows(&reach(at, &text_of(ask, "path"))?, &text_of(ask, "file")),
        "describe" => diff::describe(at, &reach(at, &text_of(ask, "path"))?, &files_of(ask)),
        "commit" => commit(&reach(at, &text_of(ask, "path"))?, ask),
        "push" => remote::push(&reach(at, &text_of(ask, "path"))?),
        "pr" => remote::pr(&reach(at, &text_of(ask, "path"))?, ask),
        "branches" => branches(&reach(at, &text_of(ask, "path"))?),
        "switch" => switch(&reach(at, &text_of(ask, "path"))?, &text_of(ask, "name"), false),
        "branch" => switch(&reach(at, &text_of(ask, "path"))?, &text_of(ask, "name"), true),
        "worktrees" => tree::list(at, &reach(at, &text_of(ask, "path"))?),
        "worktree_add" => tree::add(at, &reach(at, &text_of(ask, "path"))?, &text_of(ask, "title")),
        "worktree_merge" => tree::merge(at, &reach(at, &text_of(ask, "path"))?, &text_of(ask, "title")),
        "worktree_remove" => tree::remove(at, &reach(at, &text_of(ask, "path"))?, &ask["sure"]),
        "mark_begin" => undo::begin(at, ask),
        "mark_end" => undo::end(at, ask),
        "told" => undo::told(at, ask),
        "turns" => undo::list(at, ask),
        "undo_back" => undo::back(at, ask),
        "undo_redo" => undo::redo(at, ask),
        _ => Err(unknown()),
    }
}

fn theirs(at: &Live, ask: &Value) -> bool {
    !super::sessions::may_open(&at.server.config.data, &text_of(ask, "session"), &super::crew::kit::owner(&at.who))
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    if matches!(verb, "undo" | "undo_back" | "undo_redo") && theirs(at, ask) {
        return Err("That task is not there anymore.".into());
    }
    match verb {
        "message" => remote::message(at, ask).await,
        "undo" => {
            if at.hub.held_by_other(&text_of(ask, "session"), &at.who) {
                return Err("Someone else is working on this task.".into());
            }
            let mut turns = super::helper(at, "git.turns", ask).await?;
            if let Some(t) = turns.as_object_mut() {
                t.remove("roots");
            }
            Ok(turns)
        }
        "undo_back" | "undo_redo" => {
            let session = text_of(ask, "session");
            if let Some(why) = at.hub.blocks(&session, &at.who) {
                return Err(why);
            }
            let done = undo::held(async {
                let turns = super::helper(at, "git.turns", ask).await?;
                if turns["roots"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|r| at.hub.working_in(r, "")) {
                    return Err("A task is working in this folder. Try again when it finishes.".to_string());
                }
                super::helper(at, &format!("git.{verb}"), ask).await
            })
            .await;
            at.tell("git");
            done
        }
        _ => Err(unknown()),
    }
}

fn files_of(ask: &Value) -> Vec<String> {
    ask["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).filter(|f| !f.is_empty()).map(str::to_string).take(5000).collect()
}

fn commit(dir: &Path, ask: &Value) -> Answer {
    let title = text_of(ask, "title");
    let title = title.trim();
    if title.is_empty() {
        return Err("Write a commit message first.".into());
    }
    if title.lines().count() > 1 || title.len() > 500 {
        return Err("Keep the title to one short line.".into());
    }
    let body = text_of(ask, "body");
    let mut files = files_of(ask);
    if !files.is_empty() {
        let old: Vec<String> = diff::list(dir)?.into_iter().filter(|f| files.contains(&f.path)).filter_map(|f| f.old).collect();
        files.extend(old);
    }
    let mut paths: Vec<String> = files.iter().map(|f| literal(f)).collect();
    if paths.is_empty() {
        paths.push(":/".into());
    }
    let mut add = vec!["add", "-A", "--"];
    add.extend(paths.iter().map(String::as_str));
    git(dir, &add)?;
    let mut args = vec!["commit", "-q", "-m", title];
    if !body.trim().is_empty() {
        args.extend(["-m", body.trim()]);
    }
    if !files.is_empty() {
        args.push("--");
        args.extend(paths.iter().map(String::as_str));
    }
    let done = run(dir, &args)?;
    if done.code != 0 {
        if done.out.contains("nothing to commit") || done.out.contains("no changes added") {
            return Err("There is nothing to commit.".into());
        }
        return Err(said(&done.err));
    }
    let id = line(dir, &["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let count = line(dir, &["diff-tree", "--no-commit-id", "--name-only", "-r", "--root", "HEAD"]).map_or(0, |t| t.lines().count());
    Ok(json!({"commit": id, "title": title, "branch": branch(dir), "files": count}))
}

fn branches(dir: &Path) -> Answer {
    let text = git(dir, &["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)%00%(upstream:short)%00%(upstream:track)%00%(committerdate:unix)%00%(HEAD)", "refs/heads"])?;
    let mut rows = vec![];
    for l in text.lines() {
        let f: Vec<&str> = l.split('\0').collect();
        let [name, up, track, last, here] = f[..] else { continue };
        let num = |word: &str| track.split(|c| c == '[' || c == ']' || c == ',').map(str::trim).find_map(|p| p.strip_prefix(word)).and_then(|n| n.trim().parse::<u64>().ok()).unwrap_or(0);
        rows.push(json!({"name": name, "current": here == "*", "upstream": (!up.is_empty()).then_some(up), "ahead": num("ahead"), "behind": num("behind"), "last": last.parse::<u64>().unwrap_or(0)}));
    }
    let (rows, cut) = cut_list(rows);
    Ok(json!({"current": branch(dir), "branches": rows, "cut": cut}))
}

fn switch(dir: &Path, name: &str, new: bool) -> Answer {
    let name = safe_name(name)?;
    let full = format!("refs/heads/{name}");
    if run(dir, &["check-ref-format", &full])?.code != 0 {
        return Err("That is not a name git accepts for a branch.".into());
    }
    let exists = run(dir, &["show-ref", "--verify", "--quiet", &full])?.code == 0;
    match (new, exists) {
        (true, true) => return Err("A branch with that name already exists.".into()),
        (false, false) => return Err("There is no branch with that name.".into()),
        _ => {}
    }
    let args: &[&str] = if new { &["switch", "-q", "-c", name] } else { &["switch", "-q", name] };
    git(dir, args)?;
    Ok(json!({"current": branch(dir)}))
}

#[cfg(test)]
mod tests {
    #[test]
    fn git_errors_never_carry_a_key() {
        let s = super::said("fatal: unable to access 'https://sam:ghp_abcdefgh12345678@github.com/sam/aurora.git/': The requested URL returned error: 403");
        assert!(!s.contains("ghp_") && !s.contains("sam:") && s.starts_with("Unable to access"), "{s}");
        assert_eq!(super::said("error: failed to push some refs"), "Failed to push some refs.");
        let bare = super::said("fatal: unable to access 'https://0123456789abcdef0123456789abcdef01234567@github.com/sam/aurora.git/': 403");
        assert!(!bare.contains("0123456789abcdef") && bare.contains("github.com"), "{bare}");
    }
}
