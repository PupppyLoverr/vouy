use std::sync::Mutex;

use serde_json::{Value, json};

use super::super::Answer;
use crate::demo::NOW;

struct Kept {
    model: String,
    effort: String,
    fast: bool,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept { model: String::new(), effort: String::new(), fast: false });

const TASKS: [(&str, &str, &str, i64, &str); 7] = [
    ("login", "Fix the login redirect", "aurora", 1500, "idle"),
    ("login-slow", "Slow login on the office network", "aurora", 3 * 86_400 + 4000, "idle"),
    ("release", "Release 0.4.2", "aurora", 60, "waiting"),
    ("pricing", "Pricing pages", "site", 140, "waiting"),
    ("button", "Save button", "aurora", 0, "working"),
    ("rain", "Rain charts", "umbrella", 3600, "failed"),
    ("readme", "Tidy the readme", "notes", 56_000, "idle"),
];

const SAID: [(&str, &str, &str, &str, i64); 3] = [
    ("notes-041", "Release notes for 0.4.1", "aurora", "\u{2026}after login people go back to the page\u{2026}", 9 * 86_400),
    ("pricing", "Pricing pages", "site", "\u{2026}the yearly toggle got a lot of use, about 60% of visitors\u{2026}", 140),
    ("button", "Save button", "aurora", "\u{2026}the button now springs when pressed\u{2026}", 1300),
];

const FILES: [(&str, &str); 8] = [
    ("login.rs", "aurora/src/auth"),
    ("button.rs", "aurora/src/ui"),
    ("card.rs", "aurora/src/ui"),
    ("save.rs", "aurora/tests"),
    ("pricing.html", "site"),
    ("prices.json", "site"),
    ("forecast.ts", "umbrella/src"),
    ("README.md", "notes"),
];

fn has(hay: &str, q: &str) -> bool {
    !q.is_empty() && hay.to_lowercase().contains(q)
}

pub fn mine(op: &str, ask: &Value) -> Answer {
    let q = ask["q"].as_str().unwrap_or_default().trim().to_lowercase();
    Some(Ok(match op {
        "sessions.ideas" => json!({"ideas": [
            {"title": "Fix Rain charts", "sub": "umbrella, No module named 'pandas'", "kind": "failed", "project": "umbrella", "prompt": "The task \"Rain charts\" stopped with this problem: No module named 'pandas' Find out why and fix it."},
            {"title": "Commit the work in aurora", "sub": "aurora, 3 files changed", "kind": "changes", "project": "aurora", "prompt": "Look over the uncommitted changes in aurora (3 files changed) and commit them with a short message."},
            {"title": "Follow up on Look for bugs", "sub": "aurora, The login page loses your place after a refresh", "kind": "tide", "project": "aurora", "prompt": "The tide \"Look for bugs\" found this:\n\nThe login page loses your place after a refresh.\n\nFollow up on it."}
        ]}),
        "sessions.search" => {
            if q.chars().count() < 2 {
                return Some(Err("Type at least 2 letters.".into()));
            }
            let tasks: Vec<Value> = TASKS
                .iter()
                .filter(|t| has(t.1, &q))
                .map(|t| json!({"session": t.0, "title": t.1, "project": t.2, "cwd": format!("/work/{}", t.2), "updated": NOW - t.3, "state": t.4, "archived": false}))
                .collect();
            let messages: Vec<Value> = SAID
                .iter()
                .filter(|m| has(m.3, &q))
                .map(|m| json!({"session": m.0, "title": m.1, "project": m.2, "who": "vouy", "snippet": m.3, "at": NOW - m.4}))
                .collect();
            json!({"tasks": tasks, "messages": messages, "cut": false})
        }
        _ => return None,
    }))
}

pub fn late(op: &str, ask: &Value) -> Answer {
    let q = ask["q"].as_str().unwrap_or_default().trim().to_lowercase();
    Some(Ok(match op {
        "files.find" => {
            let names: Vec<Value> = FILES
                .iter()
                .filter_map(|(name, at)| {
                    let start = name.to_lowercase().find(&q).filter(|_| !q.is_empty())?;
                    let end = start + q.chars().count();
                    Some(json!({"name": name, "path": format!("/work/{at}/{name}"), "where": at, "hit": [start, end]}))
                })
                .collect();
            json!({"q": q, "names": names, "texts": [], "cut": false})
        }
        "accounts.models" => models(),
        "accounts.default" => {
            let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
            k.model = format!("{}/{}", ask["account"].as_str().unwrap_or_default(), ask["model"].as_str().unwrap_or_default());
            if let Some(e) = ask["effort"].as_str() {
                k.effort = e.into();
            }
            if let Some(f) = ask["fast"].as_bool() {
                k.fast = f;
            }
            drop(k);
            models()
        }
        "knows.commands" => json!({"items": [
            {"name": "compact", "about": "Shorten the chat", "kind": "vouy", "takes": null},
            {"name": "review", "about": "Look for mistakes", "kind": "vouy", "takes": "what to look at"},
            {"name": "flock", "about": "Several models, one goal", "kind": "vouy", "takes": "the goal"},
            {"name": "usage", "about": "Tokens and cost", "kind": "vouy", "takes": null},
            {"name": "doctor", "about": "Check the setup", "kind": "vouy", "takes": null},
            {"name": "permissions", "about": "What runs without asking", "kind": "vouy", "takes": null},
            {"name": "release-notes", "about": "Plain notes from the last commits", "kind": "skill", "takes": null}
        ]}),
        "knows.skills" => json!({"count": 5, "cut": false, "items": [
            {"id": "vouy/release-notes", "name": "release-notes", "title": "Release notes", "about": "Plain notes from the last commits", "on": true, "where": "Vouy"},
            {"id": "vouy/phone-check", "name": "phone-check", "title": "Look at it on a phone", "about": "Checks a page at small sizes", "on": true, "where": "Vouy"},
            {"id": "claude/tidy-photos", "name": "tidy-photos", "title": "Tidy photos", "about": "Renames and sorts them", "on": true, "where": "Claude"},
            {"id": "vouy/tests-first", "name": "tests-first", "title": "Write tests first", "about": "A failing test before each fix", "on": true, "where": "Vouy"},
            {"id": "agents/check-links", "name": "check-links", "title": "Check links", "about": "Opens every link on a page", "on": true, "where": "Agents"}
        ]}),
        "crew.list" => {
            let mate = |id: &str, name: &str, job: &str| json!({"id": id, "name": name, "job": job, "ready": true, "state": "idle", "unread": 0});
            json!({"mates": [
                mate("crew:scout", "Scout", "Looks things up"),
                mate("crew:maker", "Maker", "Builds it"),
                mate("crew:critic", "Critic", "Finds what's wrong"),
                mate("crew:tester", "Tester", "Tries it out"),
                mate("crew:writer", "Writer", "Writes it down"),
                mate("crew:keeper", "Keeper", "Remembers decisions")
            ], "everyone": {"count": 6, "last": null, "unread": 0}, "tasks": 1, "project": "site"})
        }
        "crew.send" => {
            let text = ask["text"].as_str().unwrap_or_default();
            if text.trim().is_empty() {
                return Some(Err("There is nothing to send.".into()));
            }
            let to = ask["to"].as_str().unwrap_or("everyone");
            let at = crate::core::now();
            json!({"message": {"id": format!("msg-{at}"), "from": "you", "name": "You", "text": text, "at": at, "reply_to": null, "mentions": [], "steps": null, "card": null},
                "answering": if to == "everyone" { vec!["crew:scout".to_string()] } else { vec![to.to_string()] }})
        }
        "files.projects" => json!({"work": "/work", "projects": [
            {"name": "aurora", "path": "/work/aurora", "git": true, "branch": "main", "last": NOW - 60},
            {"name": "site", "path": "/work/site", "git": true, "branch": "pricing", "last": NOW - 140},
            {"name": "umbrella", "path": "/work/umbrella", "git": true, "branch": "main", "last": NOW - 3600},
            {"name": "notes", "path": "/work/notes", "git": false, "branch": null, "last": NOW - 56_000}
        ], "cut": false}),
        "files.list" => listing(ask["path"].as_str().unwrap_or_default()),
        "sessions.pages" => json!({
            "docs": [{"path": "/work/aurora/notes/decided.md", "title": "What we decided", "project": "aurora", "by": "Vouy", "at": NOW - 60},
                     {"path": "/work/aurora/release-questions.md", "title": "Questions for the release", "project": "aurora", "by": "You", "at": NOW - 310_000}],
            "tables": [{"path": "/work/aurora/bugs.csv", "title": "Bugs to fix", "project": "aurora", "by": "Vouy", "rows": 9, "done": null, "at": NOW - 10_060},
                       {"path": "/work/aurora/release-steps.csv", "title": "Release steps", "project": "aurora", "by": "Vouy", "rows": 14, "done": 6, "at": NOW - 110_060}]}),
        _ => return None,
    }))
}

fn listing(path: &str) -> Value {
    let rel = path.trim_start_matches("/work/").trim_matches('/');
    let item = |name: &str, kind: &str, size: u64, count: u32| json!({"name": name, "kind": kind, "size": size, "count": count, "changed": false});
    let items = match rel {
        "aurora" => vec![item("src", "dir", 0, 2), item("tests", "dir", 0, 2), item("README.md", "file", 3070, 0)],
        "aurora/src" => vec![item("auth", "dir", 0, 1), item("ui", "dir", 0, 3)],
        "aurora/src/auth" => vec![item("login.rs", "file", 2210, 0)],
        "aurora/src/ui" => vec![item("button.rs", "file", 4010, 0), item("card.rs", "file", 612, 0), item("empty.png", "file", 90_112, 0)],
        "aurora/tests" => vec![item("login_redirect.rs", "file", 840, 0), item("save.rs", "file", 1980, 0)],
        "site" => vec![item("pricing.html", "file", 8120, 0), item("prices.json", "file", 512, 0)],
        "umbrella" => vec![item("src", "dir", 0, 1)],
        "umbrella/src" => vec![item("forecast.ts", "file", 5400, 0)],
        "notes" => vec![item("README.md", "file", 1400, 0)],
        _ => vec![],
    };
    let root = rel.split('/').next().unwrap_or_default();
    json!({"path": format!("/work/{rel}"), "project": root, "root": format!("/work/{root}"), "crumbs": rel.split('/').skip(1).collect::<Vec<_>>(), "git": true, "items": items, "cut": false})
}

fn models() -> Value {
    let k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let picked = if k.model.is_empty() { "anthropic/claude-opus-5-5".to_string() } else { k.model.clone() };
    let effort = if k.effort.is_empty() { "high".to_string() } else { k.effort.clone() };
    let one = |account: &str, model: &str, name: &str, icon: &str, sub: &str, efforts: &[&str]| {
        json!({"account": account, "model": model, "name": name, "icon": icon, "sub": sub, "efforts": efforts, "default": format!("{account}/{model}") == picked})
    };
    json!({"models": [
        one("anthropic", "claude-opus-5-5", "Opus 5.5", "claude", "Signed in with Claude", &["low", "medium", "high", "xhigh", "max", "ultra"]),
        one("codex", "gpt-6", "GPT-6", "chatgpt", "Signed in with ChatGPT", &["low", "medium", "high"]),
        one("gemini", "gemini-3-pro", "Gemini 3 Pro", "gemini", "Uses your key", &[]),
        one("ollama", "qwen-3-coder", "Qwen 3 Coder", "ollama", "Runs on Office Mac mini", &[])
    ], "effort": effort, "fast": k.fast,
    "effort_labels": {"none": "None", "minimal": "Minimal", "low": "Low", "medium": "Medium", "high": "High", "xhigh": "Extra", "max": "Max", "ultra": "Ultra"}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::write::compose::{Commands, Crew, Models};
    use crate::screens::write::new::Ideas;
    use crate::screens::write::place::Projects;
    use crate::screens::write::search::Hits;

    fn get<T: serde::de::DeserializeOwned>(op: &str, ask: Value) -> T {
        let got = mine(op, &ask).or_else(|| late(op, &ask));
        let value = got.and_then(Result::ok).unwrap_or_default();
        serde_json::from_value(value).unwrap_or_else(|e| panic!("{op}: {e}"))
    }

    #[test]
    fn answers_fit_the_screens() {
        assert_eq!(get::<Ideas>("sessions.ideas", json!({})).ideas.len(), 3);
        assert!(!get::<Hits>("sessions.search", json!({"q": "login"})).tasks.is_empty());
        assert!(get::<Models>("accounts.models", json!({})).models.len() >= 4);
        assert!(!get::<Commands>("knows.commands", json!({})).items.is_empty());
        assert_eq!(get::<Crew>("crew.list", json!({})).mates.len(), 6);
        assert!(!get::<Projects>("files.projects", json!({})).projects.is_empty());
    }

    #[test]
    fn short_searches_are_refused() {
        assert!(matches!(mine("sessions.search", &json!({"q": "l"})), Some(Err(_))));
    }
}
