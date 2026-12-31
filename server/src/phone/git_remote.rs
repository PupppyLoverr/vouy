use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::super::Live;
use super::super::files::text_of;
use super::diff::message_of;
use super::{Answer, branch, line, safe_name, said};

const MISSING: &str = "To open pull requests, sign in to the GitHub CLI on the server with gh auth login, or set GH_TOKEN.";

fn remote_of(dir: &Path) -> Result<String, String> {
    if let Some(up) = line(dir, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"]) {
        return Ok(up.split('/').next().unwrap_or("origin").to_string());
    }
    let all = line(dir, &["remote"]).ok_or("This project has no remote to push to.")?;
    let names: Vec<&str> = all.lines().collect();
    Ok(if names.contains(&"origin") { "origin".into() } else { names[0].to_string() })
}

pub fn push(dir: &Path) -> Answer {
    let name = branch(dir).ok_or("Switch to a branch first, so there is something to push.")?;
    let remote = remote_of(dir)?;
    let tracked = line(dir, &["rev-parse", "--abbrev-ref", "@{upstream}"]).is_some();
    let count = if tracked { line(dir, &["rev-list", "--count", "@{upstream}..HEAD"]) } else { line(dir, &["rev-list", "--count", "HEAD", "--not", "--remotes"]) };
    let count: u64 = count.and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut args = vec!["push", "--porcelain"];
    if !tracked {
        args.extend(["-u", remote.as_str(), "HEAD"]);
    }
    let mut c = super::cmd(dir);
    if line(dir, &["config", "--get", "core.sshCommand"]).is_none() {
        c.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    let got = c.args(&args).output().map_err(|e| e.to_string())?;
    let out = super::Out { code: got.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&got.stdout).into_owned(), err: String::from_utf8_lossy(&got.stderr).into_owned() };
    if out.code != 0 {
        if out.err.contains("Authentication failed") || out.err.contains("could not read Username") || out.err.contains("Permission denied (publickey)") {
            return Err("The server could not sign in to the remote. Set up a key or the GitHub CLI on the server.".into());
        }
        if out.err.contains("[rejected]") || out.err.contains("non-fast-forward") || out.out.contains("[rejected]") {
            return Err("The remote has commits this branch does not have. Pull them first.".into());
        }
        return Err(said(&out.err));
    }
    Ok(json!({"branch": name, "remote": remote, "pushed": count}))
}

fn gh_ready(dir: &Path) -> bool {
    Command::new("gh").args(["auth", "status"]).current_dir(dir).env("GH_PROMPT_DISABLED", "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn number_of(url: &str) -> u64 {
    url.trim_end_matches('/').rsplit('/').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn gh_pr(dir: &Path, title: &str, body: &str, head: &str, base: Option<&str>) -> Answer {
    let mut c = Command::new("gh");
    c.args(["pr", "create", &format!("--title={title}"), &format!("--body={body}"), &format!("--head={head}")]).current_dir(dir).env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1").stdin(Stdio::null());
    if let Some(b) = base {
        c.arg(format!("--base={b}"));
    }
    let out = c.output().map_err(|e| e.to_string())?;
    let (so, se) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let url = so.lines().chain(se.lines()).flat_map(|l| l.split_whitespace()).find(|w| w.starts_with("https://") && w.contains("/pull/")).map(str::to_string);
    match url {
        Some(url) => Ok(json!({"url": url, "number": number_of(&url), "by": "gh", "existing": !out.status.success()})),
        None => Err(said(&se)),
    }
}

pub fn slug(url: &str) -> Option<(String, String)> {
    let rest = url.trim().strip_suffix(".git").unwrap_or(url.trim());
    let rest = rest.split_once("github.com").map(|(_, r)| r.trim_start_matches([':', '/']))?;
    let (owner, repo) = rest.split_once('/')?;
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (ok(owner) && ok(repo) && !repo.contains('/')).then(|| (owner.to_string(), repo.to_string()))
}

fn api_pr(dir: &Path, token: &str, title: &str, body: &str, head: &str, base: Option<&str>) -> Answer {
    let remote = remote_of(dir)?;
    let url = line(dir, &["remote", "get-url", &remote]).unwrap_or_default();
    let (owner, repo) = slug(&url).ok_or("Pull requests can be opened here only for projects on GitHub.")?;
    let base = base.map(str::to_string).or_else(|| line(dir, &["symbolic-ref", "--short", &format!("refs/remotes/{remote}/HEAD")]).and_then(|r| r.split_once('/').map(|(_, b)| b.to_string()))).unwrap_or_else(|| "main".into());
    let data = json!({"title": title, "body": body, "head": head, "base": base}).to_string();
    let mut child = Command::new("curl")
        .args(["-sS", "--max-time", "30", "-X", "POST", "-H", "Accept: application/vnd.github+json", "-H", "User-Agent: Vouy", "-H", "@-", "--data-binary", &data, &format!("https://api.github.com/repos/{owner}/{repo}/pulls")])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| "The server can't reach GitHub: curl is missing.".to_string())?;
    if let Some(mut pipe) = child.stdin.take() {
        use std::io::Write;
        let _ = pipe.write_all(format!("Authorization: Bearer {token}\n").as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "GitHub did not answer.".to_string())?;
    if let Some(url) = v["html_url"].as_str() {
        return Ok(json!({"url": url, "number": v["number"], "by": "api"}));
    }
    let why = v["errors"][0]["message"].as_str().or(v["message"].as_str()).unwrap_or("GitHub refused the pull request.");
    Err(format!("GitHub said: {}", why.trim_end_matches('.')) + ".")
}

fn title_of(dir: &Path, ask: &Value) -> String {
    let title = text_of(ask, "title");
    match title.trim() {
        "" => line(dir, &["log", "-1", "--format=%s"]).unwrap_or_default(),
        t => t.to_string(),
    }
}

pub fn pr(dir: &Path, ask: &Value) -> Answer {
    let title = title_of(dir, ask);
    let title = title.as_str();
    if title.is_empty() {
        return Err("Write a title for the pull request.".into());
    }
    let body = text_of(ask, "body");
    let base = text_of(ask, "base");
    let base = if base.trim().is_empty() { None } else { Some(safe_name(&base)?) };
    let head = branch(dir).ok_or("Switch to a branch first, so there is something to open a pull request for.")?;
    let token = ["GH_TOKEN", "GITHUB_TOKEN"].iter().find_map(|k| std::env::var(k).ok().filter(|t| !t.trim().is_empty()));
    let gh = gh_ready(dir);
    if !gh && token.is_none() {
        return Err(MISSING.into());
    }
    let ahead = line(dir, &["rev-list", "--count", "@{upstream}..HEAD"]);
    if ahead.as_deref() != Some("0") {
        push(dir)?;
    }
    if gh {
        return gh_pr(dir, title, &body, &head, base);
    }
    api_pr(dir, token.as_deref().unwrap_or_default(), title, &body, &head, base)
}

async fn ask_model(at: &Live, prompt: &str, dir: &str, low: bool) -> Result<String, String> {
    let server = &at.server;
    let mut c = server.config.command(&server.config.engine);
    for (k, v) in server.org.effective_provider_env() {
        c.env(k, v);
    }
    c.args(["ask", "--no-save", "--ask"]).env("VOUY_READ_ONLY", "1").current_dir(dir).kill_on_drop(true);
    if low {
        c.args(["--effort", "low"]);
    }
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(prompt.as_bytes()).await;
    }
    let out = tokio::time::timeout(Duration::from_secs(90), child.wait_with_output()).await.map_err(|_| "The model took too long.".to_string())?.map_err(|e| e.to_string())?;
    let text = message_of(&String::from_utf8_lossy(&out.stdout));
    if out.status.success() && !text.is_empty() {
        return Ok(text);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    if low && err.contains("effort is unavailable") {
        return Box::pin(ask_model(at, prompt, dir, false)).await;
    }
    Err(err.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("The model did not answer.").to_string())
}

pub async fn message(at: &Live, ask: &Value) -> Answer {
    let d = super::super::helper(at, "git.describe", ask).await?;
    let (title, body) = (text_of(&d, "title"), text_of(&d, "body"));
    match ask_model(at, &text_of(&d, "prompt"), &text_of(&d, "dir"), true).await {
        Ok(text) => {
            let (t, b) = text.split_once("\n\n").unwrap_or((&text, ""));
            Ok(json!({"title": t.trim(), "body": b.trim(), "by": "model"}))
        }
        Err(_) => Ok(json!({"title": title, "body": body, "by": "changes"})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_remotes_give_owner_and_repo() {
        assert_eq!(slug("git@github.com:sam/aurora.git"), Some(("sam".into(), "aurora".into())));
        assert_eq!(slug("https://github.com/sam/aurora"), Some(("sam".into(), "aurora".into())));
        assert_eq!(slug("https://gitlab.com/sam/aurora"), None);
        assert_eq!(number_of("https://github.com/sam/aurora/pull/42"), 42);
    }

    #[test]
    fn a_pull_request_without_a_title_takes_the_last_commit() {
        let dir = std::env::temp_dir().join(format!("vouy-pr-title-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(title_of(&dir, &json!({})), "");
        let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&dir).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success());
        git(&["init", "-q"]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "Send people back after login"]);
        assert_eq!(title_of(&dir, &json!({"title": "  "})), "Send people back after login");
        assert_eq!(title_of(&dir, &json!({"title": " Mine "})), "Mine");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
