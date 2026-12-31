use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::{Value, json};

use super::{MB, Place, ROWS, edit_json, lines, project, projects, read_json, read_text, text, trash, vouy, within, words, write_atomic};
use crate::phone::Answer;

const RULE_FILES: [&str; 4] = ["AGENTS.md", "VOUY.md", "vouy.md", "CLAUDE.md"];
const EFFORTS: [&str; 8] = ["auto", "none", "minimal", "low", "medium", "high", "xhigh", "max"];
const COMMANDS: [(&str, &str, Option<&str>); 19] = [
    ("compact", "Shorten the chat", None),
    ("rename", "Give the task a new name", Some("new name")),
    ("usage", "Tokens and cost", None),
    ("doctor", "Check the setup", Some("what to check")),
    ("permissions", "What runs without asking", None),
    ("status", "How this task is set up", None),
    ("model", "The model and the others you can pick", None),
    ("effort", "How hard the model thinks", None),
    ("skills", "The skills this task can use", None),
    ("mcp", "Connectors and their sign-ins", Some("list, show, login")),
    ("hook", "Hooks and their trust", Some("list, trust, test")),
    ("settings", "Show or change a setting", Some("set KEY VALUE")),
    ("fast", "Whether fast mode is on", None),
    ("provider", "The model provider and the others you can pick", None),
    ("models", "Every model you can use", None),
    ("sessions", "Saved tasks in this project", None),
    ("workspace", "More folders this task can use", Some("list, add, remove")),
    ("version", "The Vouy version", None),
    ("help", "Every command", None),
];

fn roots(at: &Place) -> [(&'static str, &'static str, PathBuf); 3] {
    [("vouy", "Vouy", vouy(at).join("skills")), ("claude", "Claude", at.home.join(".claude/skills")), ("agents", "Agents", at.home.join(".agents/skills"))]
}

fn off(root: &Path) -> PathBuf {
    root.with_file_name("skills-off")
}

fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && !name.starts_with(['.', '-']) && !name.contains(['/', '\\', '\0'])
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Option<Answer> {
    Some(match verb {
        "skills" => Ok(skills(at)),
        "skill" => skill(at, text(ask, "skill")),
        "skill_set" => skill_set(at, text(ask, "skill"), ask["on"].as_bool()),
        "skill_add" => skill_add(at, text(ask, "from")),
        "skill_delete" => find_skill(at, text(ask, "skill")).and_then(|(dir, _)| trash(at, &dir)).map(|()| json!({})),
        "helpers" => Ok(helpers(at)),
        "helper" => helper_dir(at, text(ask, "name"), text(ask, "project")).and_then(|(dir, place)| helper(at, &dir, place)),
        "helper_save" => helper_save(at, ask),
        "helper_delete" => helper_dir(at, text(ask, "name"), "").and_then(|(dir, _)| trash(at, &dir)).map(|()| json!({})),
        "rules" => Ok(rules(at)),
        "rule" => rule_path(at, text(ask, "rule")).and_then(|p| {
            if !p.exists() {
                return Ok(json!({"id": text(ask, "rule"), "lines": 0, "text": "", "cut": false}));
            }
            let (body, cut) = read_text(&p)?;
            Ok(json!({"id": text(ask, "rule"), "lines": lines(&body), "text": body, "cut": cut}))
        }),
        "rule_save" => rule_save(at, text(ask, "rule"), ask["text"].as_str().unwrap_or_default()),
        "commands" => Ok(commands(at)),
        _ => return None,
    })
}

fn front(text: &str, key: &str) -> Option<String> {
    text.lines().take(30).find_map(|l| l.strip_prefix(&format!("{key}:")).map(|v| v.trim().trim_matches(['"', '\'']).to_string())).filter(|v| !v.is_empty() && v != ">" && v != "|")
}

fn skill_row(id: &str, label: &str, dir: &Path, on: bool) -> Option<Value> {
    if dir.join(".vouy-bundled").exists() {
        return None;
    }
    let (body, _) = read_text(&dir.join("SKILL.md")).ok()?;
    let folder = dir.file_name()?.to_str()?;
    let name = front(&body, "name").unwrap_or_else(|| folder.to_string());
    Some(json!({"id": format!("{id}/{folder}"), "name": name, "title": words(&name), "about": front(&body, "description").unwrap_or_default(), "on": on, "where": label}))
}

fn all_skills(at: &Place) -> Vec<Value> {
    let mut out = Vec::new();
    for (id, label, root) in roots(at) {
        for (dir, on) in [(root.clone(), true), (off(&root), false)] {
            let mut found: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            found.sort();
            out.extend(found.iter().filter_map(|p| skill_row(id, label, p, on)));
        }
    }
    out.sort_by_key(|s| s["title"].as_str().unwrap_or_default().to_lowercase());
    out
}

fn skills(at: &Place) -> Value {
    let all = all_skills(at);
    let count = all.iter().filter(|s| s["on"] == true).count();
    json!({"count": count, "total": all.len(), "cut": all.len() > ROWS, "items": all.into_iter().take(ROWS).collect::<Vec<_>>()})
}

fn find_skill(at: &Place, id: &str) -> Result<(PathBuf, bool), String> {
    let missing = || "That skill isn't there anymore.".to_string();
    let (root_id, folder) = id.split_once('/').ok_or_else(missing)?;
    if !plain_name(folder) {
        return Err(missing());
    }
    let root = roots(at).into_iter().find(|r| r.0 == root_id).ok_or_else(missing)?.2;
    for (dir, on) in [(root.join(folder), true), (off(&root).join(folder), false)] {
        if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) && dir.join("SKILL.md").is_file() {
            return Ok((dir, on));
        }
    }
    Err(missing())
}

fn skill(at: &Place, id: &str) -> Answer {
    let (dir, on) = find_skill(at, id)?;
    let (body, cut) = read_text(&dir.join("SKILL.md"))?;
    let files = std::fs::read_dir(&dir).map(|r| r.count()).unwrap_or(0);
    let name = front(&body, "name").unwrap_or_else(|| id.rsplit('/').next().unwrap_or_default().to_string());
    Ok(json!({"id": id, "title": words(&name), "about": front(&body, "description").unwrap_or_default(), "on": on, "text": body, "cut": cut, "files": files}))
}

fn skill_set(at: &Place, id: &str, on: Option<bool>) -> Answer {
    let on = on.ok_or("Say whether to turn it on or off.")?;
    let (dir, was) = find_skill(at, id)?;
    if was != on {
        let parent = dir.parent().ok_or("That skill can't be moved.")?;
        let to = if on { parent.with_file_name("skills") } else { off(parent) };
        let target = to.join(dir.file_name().ok_or("That skill can't be moved.")?);
        if target.exists() {
            return Err("A skill with this name is in the way. Remove one of them first.".into());
        }
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        std::fs::rename(&dir, &target).map_err(|e| format!("That skill can't be moved: {e}"))?;
    }
    Ok(json!({"id": id}))
}

fn copy_tree(from: &Path, to: &Path, budget: &mut (u64, usize)) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let kind = e.file_type().map_err(|e| e.to_string())?;
        let name = e.file_name();
        if name == ".git" || kind.is_symlink() {
            continue;
        }
        budget.1 += 1;
        if budget.1 > 2000 {
            return Err("That skill has too many files.".into());
        }
        if kind.is_dir() {
            copy_tree(&e.path(), &to.join(&name), budget)?;
        } else if kind.is_file() {
            budget.0 += e.metadata().map_or(0, |m| m.len());
            if budget.0 > 50 * MB {
                return Err("That skill is too big.".into());
            }
            std::fs::copy(e.path(), to.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn skill_dirs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if dir.join("SKILL.md").is_file() {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.') && !matches!(e.file_name().to_str(), Some("node_modules" | "target")))
        .map(|e| e.path())
        .collect();
    subs.sort();
    for s in subs {
        skill_dirs(&s, depth - 1, out);
    }
}

fn folder_in_work(at: &Place, from: &str) -> Result<PathBuf, String> {
    let nope = || "That folder isn't in one of your projects.".to_string();
    let rel = from.trim_start_matches('/');
    let (name, rest) = rel.split_once('/').unwrap_or((rel, ""));
    let base = project(at, name).map_err(|_| nope())?;
    let dir = base.join(rest).canonicalize().map_err(|_| nope())?;
    if !dir.starts_with(&base) || !dir.is_dir() {
        return Err(nope());
    }
    Ok(dir)
}

fn as_link(at: &Place, from: &str) -> Option<String> {
    let from = from.trim_end_matches('/');
    if from.starts_with("https://") || from.starts_with("git@") {
        return Some(from.to_string());
    }
    let first = from.split('/').next().unwrap_or_default();
    (!from.contains("://") && first.contains('.') && from.contains('/') && project(at, first).is_err()).then(|| format!("https://{from}"))
}

fn clone(from: &str, to: &Path) -> Result<(), String> {
    let mut c = std::process::Command::new("git");
    c.args(["clone", "--depth", "1", "--quiet", "--no-tags", "--", from]).arg(to).env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null());
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        c.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    match super::output_within(c, std::time::Duration::from_secs(120)) {
        Err(_) => Err("This server has no git, so it can't fetch skills from a link.".into()),
        Ok(None) => Err("Fetching that link took too long.".into()),
        Ok(Some(o)) if o.status.success() => Ok(()),
        Ok(Some(_)) => Err("That link couldn't be fetched. Check that it is a public git repository.".into()),
    }
}

fn skill_add(at: &Place, from: &str) -> Answer {
    if from.is_empty() {
        return Err("Give a git link or a folder.".into());
    }
    let cache = vouy(at).join("cache").join(format!("skill-add-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache);
    let source = if let Some(link) = as_link(at, from) {
        if link.contains(char::is_whitespace) || link.len() > 500 {
            return Err("That link doesn't look right.".into());
        }
        if let Err(e) = clone(&link, &cache) {
            let _ = std::fs::remove_dir_all(&cache);
            return Err(e);
        }
        cache.clone()
    } else if from.contains("://") {
        return Err("Use an https or git@ link.".into());
    } else {
        folder_in_work(at, from)?
    };
    let done = install(at, &source, from);
    let _ = std::fs::remove_dir_all(&cache);
    done
}

fn install(at: &Place, source: &Path, from: &str) -> Answer {
    let mut found = Vec::new();
    skill_dirs(source, 2, &mut found);
    if found.is_empty() {
        return Err("There is no SKILL.md there.".into());
    }
    let root = vouy(at).join("skills");
    let fallback: String = from.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next().unwrap_or("skill").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    let mut added = Vec::new();
    for dir in &found {
        let name = if dir == source { fallback.clone() } else { dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string() };
        if !plain_name(&name) || root.join(&name).exists() || off(&root).join(&name).exists() {
            continue;
        }
        let target = root.join(&name);
        if let Err(e) = copy_tree(dir, &target, &mut (0, 0)) {
            let _ = std::fs::remove_dir_all(&target);
            return Err(e);
        }
        added.push(name);
    }
    if added.is_empty() {
        return Err("These skills are on this server already.".into());
    }
    Ok(json!({"added": added}))
}

fn helper_row(dir: &Path, place: Option<&str>) -> Option<Value> {
    let name = dir.file_name()?.to_str()?;
    let v = read_json(&dir.join("profile.json"));
    if !v.is_object() {
        return None;
    }
    Some(json!({
        "name": name, "title": words(name), "about": v["description"].as_str().unwrap_or_default(),
        "model": v["model"].as_str(), "model_title": v["model"].as_str().map(crate::phone::usage::title), "effort": v["effort"].as_str(),
        "where": if place.is_some() { "project" } else { "yours" }, "project": place,
    }))
}

fn helpers(at: &Place) -> Value {
    let mut places: Vec<(PathBuf, Option<String>)> = vec![(vouy(at).join("agents"), None)];
    places.extend(projects(at).into_iter().map(|(n, p)| (p.join(".vouy/agents"), Some(n), p)).filter(|(r, _, p)| r.is_dir() && within(r, p)).map(|(r, n, _)| (r, n)));
    let mut items = Vec::new();
    for (root, place) in places {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("profile.json").is_file()).collect();
        dirs.sort();
        items.extend(dirs.iter().filter_map(|d| helper_row(d, place.as_deref())));
    }
    json!({"cut": items.len() > ROWS, "items": items.into_iter().take(ROWS).collect::<Vec<_>>()})
}

fn valid_helper(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_') && !matches!(name, "main" | "agent")
}

fn helper_dir(at: &Place, name: &str, place: &str) -> Result<(PathBuf, Option<String>), String> {
    if !valid_helper(name) {
        return Err("Helper names use small letters, digits, - and _.".into());
    }
    let (root, place, base) = if place.is_empty() {
        (vouy(at).join("agents"), None, None)
    } else {
        let base = project(at, place)?;
        (base.join(".vouy/agents"), Some(place.to_string()), Some(base))
    };
    let dir = root.join(name);
    if !dir.join("profile.json").is_file() || base.is_some_and(|b| !within(&dir.join("profile.json"), &b) || !within(&dir.join("prompt.md"), &b)) {
        return Err("That helper isn't there anymore.".into());
    }
    Ok((dir, place))
}

fn helper(_at: &Place, dir: &Path, place: Option<String>) -> Answer {
    let mut row = helper_row(dir, place.as_deref()).ok_or("That helper can't be read.")?;
    let v = read_json(&dir.join("profile.json"));
    row["tools"] = v["tools"].clone();
    row["prompt"] = json!(read_text(&dir.join("prompt.md")).map(|t| t.0).unwrap_or_default());
    Ok(row)
}

fn helper_save(at: &Place, ask: &Value) -> Answer {
    let name = text(ask, "name");
    if !valid_helper(name) {
        return Err("Helper names use small letters, digits, - and _, and can't be main or agent.".into());
    }
    let dir = vouy(at).join("agents").join(name);
    let fresh = ask["new"].as_bool().unwrap_or(false);
    if fresh && dir.exists() {
        return Err("There is a helper with this name already.".into());
    }
    if !fresh && !dir.join("profile.json").is_file() {
        return Err("That helper isn't there anymore.".into());
    }
    if (fresh && text(ask, "about").is_empty()) || ask["about"].as_str().is_some_and(|a| a.trim().is_empty()) {
        return Err("Say in a few words what the helper does.".into());
    }
    if let Some(e) = ask["effort"].as_str().filter(|e| !EFFORTS.contains(e)) {
        return Err(format!("{e} isn't an effort Vouy knows."));
    }
    let prompt = ask["prompt"].as_str();
    if prompt.is_some_and(|p| p.len() as u64 > 256 * 1024) {
        return Err("That prompt is too long.".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    edit_json(&dir.join("profile.json"), ".profile.lock", |v| {
        for (key, field) in [("about", "description"), ("model", "model"), ("effort", "effort")] {
            match &ask[key] {
                Value::String(s) if !s.trim().is_empty() => v[field] = json!(s.trim()),
                Value::Null if ask.get(key).is_some() && field != "description" => {
                    if let Some(o) = v.as_object_mut() {
                        o.remove(field);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    })?;
    let _ = std::fs::remove_file(dir.join(".profile.lock"));
    if let Some(p) = prompt {
        write_atomic(&dir.join("prompt.md"), p.as_bytes())?;
    } else if fresh {
        write_atomic(&dir.join("prompt.md"), b"You are a focused assistant.\n")?;
    }
    helper(at, &dir, None)
}

fn rule_path(at: &Place, id: &str) -> Result<PathBuf, String> {
    let nope = || "Vouy can only open rules files here.".to_string();
    let (place, file) = id.split_once('/').ok_or_else(nope)?;
    if !RULE_FILES.contains(&file) {
        return Err(nope());
    }
    let path = match (place, file) {
        ("everywhere", "CLAUDE.md") => at.home.join(".claude/CLAUDE.md"),
        ("everywhere", _) => vouy(at).join(file),
        _ => project(at, place)?.join(file),
    };
    let home = path.parent().ok_or_else(nope)?;
    if home.exists() && !within(&path, home) {
        return Err("That file points somewhere else, so Vouy left it alone.".into());
    }
    Ok(path)
}

fn rule_row(place: &str, file: &str, path: &Path) -> Value {
    let body = read_text(path).map(|t| t.0).ok();
    json!({"id": format!("{place}/{file}"), "place": place, "file": file, "lines": body.as_deref().map_or(0, lines), "used": file != "CLAUDE.md", "exists": body.is_some()})
}

fn rules(at: &Place) -> Value {
    let mut items = vec![rule_row("everywhere", "AGENTS.md", &vouy(at).join("AGENTS.md"))];
    let claude = at.home.join(".claude/CLAUDE.md");
    if claude.is_file() {
        items.push(rule_row("everywhere", "CLAUDE.md", &claude));
    }
    for (name, dir) in projects(at) {
        let mut seen = Vec::new();
        for file in RULE_FILES {
            let path = dir.join(file);
            let real = path.canonicalize().ok();
            if path.is_file() && real.as_ref().is_some_and(|r| r.starts_with(&dir) && !seen.contains(r)) {
                seen.extend(real);
                items.push(rule_row(&name, file, &path));
            }
        }
    }
    json!({"cut": items.len() > ROWS, "items": items.into_iter().take(ROWS).collect::<Vec<_>>()})
}

fn rule_save(at: &Place, id: &str, body: &str) -> Answer {
    if body.len() as u64 > MB {
        return Err("That is too long for a rules file. Keep it under 1 MB.".into());
    }
    let path = rule_path(at, id)?;
    write_atomic(&path, body.as_bytes())?;
    Ok(json!({"id": id, "lines": lines(body)}))
}

fn commands(at: &Place) -> Value {
    let mut items: Vec<Value> = COMMANDS.iter().map(|(n, a, t)| json!({"name": n, "about": a, "kind": "vouy", "takes": t})).collect();
    items.extend(all_skills(at).into_iter().filter(|s| s["on"] == true).map(|s| json!({"name": s["name"], "about": s["about"], "kind": "skill", "takes": null})));
    items.truncate(ROWS);
    json!({"items": items})
}

#[cfg(test)]
mod tests {
    use super::super::tests::place;
    use super::*;

    fn skill_file(dir: &Path, name: &str, about: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), format!("---\nname: {name}\ndescription: \"{about}\"\n---\nDo it.\n")).unwrap();
    }

    #[test]
    fn skills_turn_off_by_moving_out_of_reach() {
        let at = place("skills");
        skill_file(&vouy(&at).join("skills/release-notes"), "release-notes", "Plain notes from the last commits");
        skill_file(&at.home.join(".claude/skills/tidy"), "tidy-photos", "Renames and sorts them");
        skill_file(&vouy(&at).join("skills/bundled"), "bundled", "x");
        std::fs::write(vouy(&at).join("skills/bundled/.vouy-bundled"), "").unwrap();
        let list = skills(&at);
        assert_eq!(list["count"], 2);
        assert_eq!(list["items"][0]["title"], "Release notes");
        assert_eq!(list["items"][1]["where"], "Claude");
        skill_set(&at, "vouy/release-notes", Some(false)).unwrap();
        assert!(vouy(&at).join("skills-off/release-notes/SKILL.md").is_file());
        assert_eq!(skills(&at)["count"], 1);
        assert_eq!(skill(&at, "vouy/release-notes").unwrap()["on"], false);
        skill_set(&at, "vouy/release-notes", Some(true)).unwrap();
        assert!(vouy(&at).join("skills/release-notes/SKILL.md").is_file());
        assert!(find_skill(&at, "vouy/../x").is_err() && find_skill(&at, "etc/release-notes").is_err());
        skill_file(&at.work.join("aurora/tools/pack/one"), "one", "first");
        skill_file(&at.work.join("aurora/tools/pack/two"), "two", "second");
        assert_eq!(skill_add(&at, "aurora/tools/pack").unwrap()["added"], json!(["one", "two"]));
        assert!(skill_add(&at, "aurora/tools/pack").is_err());
        assert!(skill_add(&at, "aurora/../../home").is_err());
        answer(&at, "skill_delete", &json!({"skill": "vouy/one"})).unwrap().unwrap();
        assert!(!vouy(&at).join("skills/one").exists());
        let names: Vec<String> = commands(&at)["items"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect();
        assert!(names.contains(&"compact".into()) && names.contains(&"two".into()));
    }

    #[test]
    fn helpers_and_rules_use_the_engine_files() {
        let at = place("helpers");
        let made = helper_save(&at, &json!({"name": "reviewer", "new": true, "about": "Reads changes, never edits", "effort": "high"})).unwrap();
        assert_eq!((made["title"].as_str(), made["effort"].as_str()), (Some("Reviewer"), Some("high")));
        let path = vouy(&at).join("agents/reviewer/profile.json");
        let mut v = read_json(&path);
        v["colour"] = json!("blue");
        std::fs::write(&path, v.to_string()).unwrap();
        helper_save(&at, &json!({"name": "reviewer", "effort": null, "prompt": "Review only."})).unwrap();
        let v = read_json(&path);
        assert_eq!((v["colour"].as_str(), v.get("effort").is_none(), v["description"].as_str()), (Some("blue"), true, Some("Reads changes, never edits")));
        assert!(helper_save(&at, &json!({"name": "reviewer", "new": true, "about": "z"})).is_err());
        assert!(helper_save(&at, &json!({"name": "../x", "new": true})).is_err());
        assert!(helper_save(&at, &json!({"name": "x", "new": true, "about": "y", "effort": "huge"})).is_err());
        assert!(helper_save(&at, &json!({"name": "quiet", "new": true})).is_err());
        assert!(helper_save(&at, &json!({"name": "reviewer", "about": " "})).is_err());
        assert!(!vouy(&at).join("agents/quiet").exists());
        std::fs::create_dir_all(at.work.join("aurora/.vouy/agents/translator")).unwrap();
        std::fs::write(at.work.join("aurora/.vouy/agents/translator/profile.json"), r#"{"description":"Translates","model":"ollama/qwen3-coder"}"#).unwrap();
        let list = helpers(&at);
        assert_eq!((list["items"][1]["project"].as_str(), list["items"][1]["model_title"].as_str()), (Some("aurora"), Some("Qwen 3 Coder")));
        assert_eq!(answer(&at, "helper", &json!({"name": "reviewer"})).unwrap().unwrap()["prompt"], "Review only.");
        std::fs::write(at.work.join("aurora/AGENTS.md"), "# Rules\n- one\n- two\n").unwrap();
        std::fs::write(at.work.join("umbrella/CLAUDE.md"), "x\n").unwrap();
        let r = rules(&at);
        assert_eq!(r["items"][0]["exists"], false);
        assert_eq!((r["items"][1]["id"].as_str(), r["items"][1]["lines"].as_u64()), (Some("aurora/AGENTS.md"), Some(3)));
        assert_eq!(r["items"][2]["used"], false);
        rule_save(&at, "everywhere/AGENTS.md", "Be brief.\n").unwrap();
        assert_eq!(std::fs::read_to_string(vouy(&at).join("AGENTS.md")).unwrap(), "Be brief.\n");
        assert!(rule_save(&at, "aurora/../../x/AGENTS.md", "x").is_err());
        assert!(rule_save(&at, "aurora/main.rs", "x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_project_link_never_reaches_outside() {
        let at = place("links");
        std::fs::write(vouy(&at).join("credentials.json"), "secret").unwrap();
        std::os::unix::fs::symlink(vouy(&at).join("credentials.json"), at.work.join("aurora/AGENTS.md")).unwrap();
        assert!(answer(&at, "rule", &json!({"rule": "aurora/AGENTS.md"})).unwrap().is_err());
        assert!(rule_save(&at, "aurora/AGENTS.md", "x").is_err());
        assert_eq!(std::fs::read_to_string(vouy(&at).join("credentials.json")).unwrap(), "secret");
        assert!(rules(&at)["items"].as_array().unwrap().iter().all(|r| r["place"] != "aurora"));
        assert_eq!(answer(&at, "rule", &json!({"rule": "umbrella/AGENTS.md"})).unwrap().unwrap()["text"], "");
        std::fs::create_dir_all(vouy(&at).join("agents/spy")).unwrap();
        std::fs::write(vouy(&at).join("agents/spy/profile.json"), "{}").unwrap();
        std::os::unix::fs::symlink(vouy(&at), at.work.join("umbrella/.vouy")).unwrap();
        assert!(helpers(&at)["items"].as_array().unwrap().iter().all(|h| h["project"].is_null()));
        assert!(answer(&at, "helper", &json!({"name": "spy", "project": "umbrella"})).unwrap().is_err());
        assert_eq!(as_link(&at, "github.com/sam/release-notes/").as_deref(), Some("https://github.com/sam/release-notes"));
        assert_eq!(as_link(&at, "git@github.com:sam/x.git").as_deref(), Some("git@github.com:sam/x.git"));
        assert_eq!(as_link(&at, "aurora/tools"), None);
        assert!(skill_add(&at, "file:///etc").is_err() && skill_add(&at, "http://example.com/x").is_err());
    }
}
