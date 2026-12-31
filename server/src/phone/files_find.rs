use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::git;
use super::{Answer, Place, TEXT, reach, shown_where};

const NAMES: usize = 50;
const LINES: usize = 100;
const PER_FILE: usize = 5;
const FILES: usize = 50_000;
const LONGEST: Duration = Duration::from_secs(3);
const SKIP: &[&str] = &["node_modules", "target", "dist", "build", ".venv", "venv", "__pycache__", ".next", ".zig-cache", "zig-out"];

struct Rule {
    pat: String,
    dir: bool,
    rooted: bool,
}

fn rules(root: &Path) -> Vec<Rule> {
    let text = std::fs::read_to_string(root.join(".gitignore")).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!')).map(|l| {
        let dir = l.ends_with('/');
        let l = l.trim_end_matches('/');
        let rooted = l.starts_with('/') || l.trim_start_matches('/').contains('/');
        Rule { pat: l.trim_start_matches('/').to_string(), dir, rooted }
    }).collect()
}

pub fn glob(pat: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pat.chars().collect(), text.chars().collect());
    let (mut pi, mut ti, mut star, mut mark): (usize, usize, Option<(usize, bool)>, usize) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            let from = pi;
            while pi < p.len() && p[pi] == '*' {
                pi += 1;
            }
            star = Some((pi, pi - from > 1));
            mark = ti;
        } else if pi < p.len() && (p[pi] == '?' && t[ti] != '/' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some((s, _)) = star.filter(|(_, deep)| *deep || t[mark] != '/') {
            pi = s;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn ignored(rules: &[Rule], rel: &str, is_dir: bool) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    rules.iter().any(|r| (!r.dir || is_dir) && if r.rooted { glob(&r.pat, rel) } else { glob(&r.pat, name) })
}

fn walk(root: &Path, dir: &Path, rules: &[Rule], out: &mut Vec<String>, until: Instant) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if out.len() >= FILES || Instant::now() > until {
            return;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else { continue };
        let p = e.path();
        let rel = super::slashes(p.strip_prefix(root).unwrap_or(&p));
        if name == ".git" || ignored(rules, &rel, kind.is_dir()) {
            continue;
        }
        if kind.is_dir() {
            if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                walk(root, &p, rules, out, until);
            }
        } else if kind.is_file() {
            out.push(rel);
        }
    }
}

fn files_in(scope: &Path, until: Instant) -> Vec<String> {
    if git::top(scope).is_some()
        && let Ok(text) = git::git(scope, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
    {
        let mut all = git::nul(&text);
        all.truncate(FILES);
        return all;
    }
    let mut out = vec![];
    walk(scope, scope, &rules(scope), &mut out, until);
    out
}

pub fn fold(text: &str) -> Vec<char> {
    text.chars().map(|c| {
        let mut low = c.to_lowercase();
        match (low.next(), low.next()) {
            (Some(l), None) => l,
            _ => c,
        }
    }).collect()
}

fn spot(text: &str, q: &str) -> Option<(usize, usize)> {
    let (t, q) = (fold(text), fold(q));
    if q.is_empty() || q.len() > t.len() {
        return None;
    }
    let start = (0..=t.len() - q.len()).find(|&i| t[i..i + q.len()] == q[..])?;
    Some((start, start + q.len()))
}

fn snippet(line: &str, hit: (usize, usize)) -> (String, (usize, usize)) {
    let chars: Vec<char> = line.chars().collect();
    let lead = chars.iter().take_while(|c| c.is_whitespace()).count().min(hit.0);
    let from = lead.max(hit.0.saturating_sub(40));
    let to = chars.len().min(from + 120).max(hit.1.min(chars.len()));
    let mut text: String = chars[from..to].iter().collect();
    let mut shift = from;
    if from > lead {
        text = format!("...{text}");
        shift = from.saturating_sub(3);
    }
    if to < chars.len() {
        text.push_str("...");
    }
    (text.trim_end().to_string(), (hit.0 - shift, hit.1 - shift))
}

fn scopes(at: &Place, path: &str) -> Result<Vec<PathBuf>, String> {
    if !path.trim().is_empty() {
        return Ok(vec![reach(at, path)?]);
    }
    let work = at.work.canonicalize().map_err(|_| "The work folder is missing on the server.".to_string())?;
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&work).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path()).collect();
    dirs.sort();
    Ok(dirs)
}

pub fn find(at: &Place, path: &str, q: &str, text: bool) -> Answer {
    let q: String = fold(q.trim()).into_iter().collect();
    if q.is_empty() {
        return Ok(json!({"q": q, "names": [], "texts": [], "cut": false}));
    }
    if q.len() > 200 {
        return Err("That search is too long.".into());
    }
    let until = Instant::now() + LONGEST;
    let (mut names, mut texts, mut cut): (Vec<(u8, usize, Value)>, Vec<Value>, bool) = (vec![], vec![], false);
    for scope in scopes(at, path)? {
        let files = files_in(&scope, until);
        for rel in &files {
            let full = scope.join(rel);
            let name = rel.rsplit('/').next().unwrap_or(rel);
            if let Some(hit) = spot(name, &q) {
                let rank = if hit.0 == 0 { 0 } else { 1 };
                names.push((rank, rel.len(), json!({"name": name, "path": full, "where": shown_where(at, &full), "hit": [hit.0, hit.1]})));
            }
        }
        if !text {
            continue;
        }
        for rel in files {
            if texts.len() >= LINES || Instant::now() > until {
                cut = true;
                break;
            }
            let full = scope.join(&rel);
            if std::fs::symlink_metadata(&full).map_or(true, |m| !m.is_file() || m.len() > TEXT) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&full) else { continue };
            if bytes.iter().take(8000).any(|b| *b == 0) {
                continue;
            }
            let body = String::from_utf8_lossy(&bytes);
            if !body.to_lowercase().contains(&q) && (body.is_ascii() || !body.lines().any(|l| spot(l, &q).is_some())) {
                continue;
            }
            let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
            let mut found = 0;
            for (i, l) in body.lines().enumerate() {
                let Some(hit) = spot(l, &q) else { continue };
                let (snip, hit) = snippet(l, hit);
                texts.push(json!({"name": name, "path": full, "where": shown_where(at, &full), "line": i + 1, "snippet": snip, "hit": [hit.0, hit.1]}));
                found += 1;
                if found >= PER_FILE || texts.len() >= LINES {
                    break;
                }
            }
        }
    }
    names.sort_by_key(|n| (n.0, n.1));
    cut |= names.len() > NAMES || Instant::now() > until;
    let names: Vec<Value> = names.into_iter().take(NAMES).map(|n| n.2).collect();
    Ok(json!({"q": q, "names": names, "texts": texts, "cut": cut}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_match_like_gitignore() {
        assert!(glob("*.log", "a.log") && !glob("*.log", "a.txt"));
        assert!(glob("build", "build") && glob("src/*.rs", "src/a.rs") && !glob("src/*.rs", "src/x/a.rs"));
        assert!(glob("docs/**/a", "docs/x/y/a"));
        let r = vec![Rule { pat: "secret".into(), dir: true, rooted: false }, Rule { pat: "*.tmp".into(), dir: false, rooted: false }];
        assert!(ignored(&r, "x/secret", true) && !ignored(&r, "x/secret", false) && ignored(&r, "a/b.tmp", false));
    }

    #[test]
    fn snippets_keep_the_hit_in_place() {
        let (s, h) = snippet("    let to = req.next()", spot("    let to = req.next()", "req").unwrap());
        assert_eq!(&s.chars().collect::<Vec<_>>()[h.0..h.1].iter().collect::<String>(), "req");
        let long = format!("{}login{}", "x".repeat(100), "y".repeat(300));
        let (s, h) = snippet(&long, spot(&long, "login").unwrap());
        assert_eq!(&s.chars().collect::<Vec<_>>()[h.0..h.1].iter().collect::<String>(), "login");
    }

    #[test]
    fn finds_names_and_text_outside_git() {
        let dir = std::env::temp_dir().join(format!("vouy-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work/aurora/src/auth")).unwrap();
        std::fs::create_dir_all(dir.join("work/aurora/skip")).unwrap();
        std::fs::write(dir.join("work/aurora/.gitignore"), "skip/\n").unwrap();
        std::fs::write(dir.join("work/aurora/src/auth/login.rs"), "fn a() {}\nfn after_login() {}\n").unwrap();
        std::fs::write(dir.join("work/aurora/skip/login.txt"), "login").unwrap();
        let at = Place { home: dir.join("home"), work: dir.join("work") };
        let v = find(&at, "", "Login", true).unwrap();
        assert_eq!(v["names"].as_array().unwrap().len(), 1);
        assert_eq!(v["names"][0]["where"], "aurora/src/auth");
        assert_eq!(v["texts"][0]["line"], 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn odd_letters_keep_the_hit_in_place() {
        let line = "İİİ let login = 1;";
        let hit = spot(line, &fold("LOGIN").into_iter().collect::<String>()).unwrap();
        let (s, h) = snippet(line, hit);
        assert_eq!(&s.chars().collect::<Vec<_>>()[h.0..h.1].iter().collect::<String>(), "login");
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_project_are_not_read() {
        let dir = std::env::temp_dir().join(format!("vouy-find-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("work/aurora");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(dir.join("secret.txt"), "topsecret key\n").unwrap();
        std::os::unix::fs::symlink(dir.join("secret.txt"), repo.join("notes.txt")).unwrap();
        assert!(git::cmd(&repo).args(["init", "-q"]).status().unwrap().success());
        let at = Place { home: dir.join("home"), work: dir.join("work") };
        let v = find(&at, "aurora", "topsecret", true).unwrap();
        assert_eq!(v["texts"].as_array().unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
