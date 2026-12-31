use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};

use super::Live;

const GAP: Duration = Duration::from_millis(1500);

static WAITING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn areas(op: &str) -> &'static [&'static str] {
    match op {
        "files.write" | "files.rename" | "files.mkdir" | "files.upload" | "git.undo" | "git.undo_back" | "git.undo_redo" => &["files", "git"],
        "git.commit" | "git.switch" | "git.branch" | "git.push" | "git.worktree_add" | "git.worktree_merge" | "git.worktree_remove" => &["git"],
        _ => &[],
    }
}

pub fn folder(work: &str, path: &str) -> String {
    let inside = path.strip_prefix(work.trim_end_matches('/')).unwrap_or(path);
    inside.split('/').find(|p| !p.is_empty() && *p != ".").unwrap_or_default().to_string()
}

fn first(key: &str) -> bool {
    let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    w.get_or_insert_with(HashSet::new).insert(key.to_string())
}

fn done(key: &str) {
    let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(all) = w.as_mut() {
        all.remove(key);
    }
}

pub fn place(op: &str, ask: &Value, got: &Value) -> Option<String> {
    if op == "files.upload" && got["done"] != true {
        return None;
    }
    ["path", "cwd"].iter().find_map(|k| ask[*k].as_str().filter(|p| !p.is_empty())).map(str::to_string)
}

pub fn changed(at: &Live, op: &str, ask: &Value, got: &Value) {
    let areas = areas(op);
    if areas.is_empty() {
        return;
    }
    let Some(path) = place(op, ask, got) else { return };
    let work = at.server.config.work.to_string_lossy().into_owned();
    let folder = folder(&work, &path);
    for area in areas {
        let key = format!("{}\n{area}\n{folder}", at.me());
        if !first(&key) {
            continue;
        }
        let (hub, who, area, folder) = (at.hub.clone(), at.who.clone(), area.to_string(), folder.clone());
        tokio::spawn(async move {
            tokio::time::sleep(GAP).await;
            done(&key);
            hub.tell(&who, json!({"news": area, "folder": folder}));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_areas_are_found() {
        assert_eq!(folder("/w", "aurora/src/ui/card.rs"), "aurora");
        assert_eq!(folder("/w/", "/w/aurora/notes.md"), "aurora");
        assert_eq!(folder("/w", "./site"), "site");
        assert_eq!(areas("files.write"), ["files", "git"]);
        assert!(areas("files.read").is_empty() && areas("git.changes").is_empty());
        assert_eq!(areas("git.undo_back"), ["files", "git"]);
        let part = json!({"cwd": "/w/aurora", "done": false});
        assert_eq!(place("files.upload", &part, &json!({"done": false})), None);
        assert_eq!(place("files.upload", &part, &json!({"done": true})).as_deref(), Some("/w/aurora"));
        assert_eq!(place("files.write", &json!({"path": "aurora/a.md"}), &json!({})).as_deref(), Some("aurora/a.md"));
        assert_eq!(place("git.undo", &json!({"cwd": "/w/site"}), &json!({})).as_deref(), Some("/w/site"));
    }

    #[test]
    fn many_changes_wait_for_one_push() {
        assert!(first("t\ngit\naurora"));
        assert!(!first("t\ngit\naurora"));
        assert!(first("t\ngit\nsite"));
        done("t\ngit\naurora");
        assert!(first("t\ngit\naurora"));
    }
}
