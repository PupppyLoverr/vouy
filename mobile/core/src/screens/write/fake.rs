use serde_json::{Value, json};

use super::super::Answer;
use crate::demo::NOW;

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
            {"title": "Fix CI on main", "sub": "aurora, failing since 9:02", "kind": "ci", "project": "aurora", "prompt": "fix the failing CI on main"},
            {"title": "Answer Noor's 2 comments", "sub": "site, pull request 48", "kind": "review", "project": "site", "prompt": "answer Noor's 2 comments on pull request 48"},
            {"title": "Finish the launch notes", "sub": "aurora, still needs pictures", "kind": "draft", "project": "aurora", "prompt": "finish the launch notes, they still need pictures"}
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
        "sessions.today" => {
            let back = ask["back"].as_i64().unwrap_or(0);
            let now = NOW + ask["zone"].as_i64().unwrap_or(0) * 60;
            let from = NOW - now.rem_euclid(86_400) - back * 86_400;
            let done = [(3, 2), (2, 0), (4, 3), (6, 5), (5, 2), (1, 4), (2, 1)];
            let mut tasks: Vec<Value> = TASKS
                .iter()
                .zip(done)
                .filter(|(t, _)| (from..from + 86_400).contains(&(NOW - t.3)))
                .map(|(t, d)| json!({"session": t.0, "title": t.1, "project": t.2, "messages": d.0, "files": d.1, "at": NOW - t.3}))
                .collect();
            tasks.sort_by_key(|t| std::cmp::Reverse(t["at"].as_i64()));
            json!({"from": from, "tasks": tasks, "cut": false})
        }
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
        "knows.commands" => json!({"items": [
            {"name": "compact", "about": "Shorten the chat", "kind": "vouy", "takes": null, "needs": false, "task": true},
            {"name": "review", "about": "Look for mistakes", "kind": "shortcut", "takes": "what to look at", "needs": false, "task": false},
            {"name": "flock", "about": "Several models, one goal", "kind": "app", "takes": "goal", "needs": false, "task": false},
            {"name": "usage", "about": "Tokens and cost", "kind": "app", "takes": null, "needs": false, "task": false},
            {"name": "doctor", "about": "Check the setup", "kind": "vouy", "takes": "what to check", "needs": false, "task": false},
            {"name": "permissions", "about": "What runs without asking", "kind": "app", "takes": null, "needs": false, "task": false},
            {"name": "ship", "about": "Test, then commit", "kind": "yours", "takes": "note", "needs": false, "task": false},
            {"name": "plan", "about": "Plan first, then do it", "kind": "shortcut", "takes": "what to do", "needs": true, "task": false},
            {"name": "goal", "about": "Keep going until it is done", "kind": "shortcut", "takes": "goal", "needs": true, "task": false},
            {"name": "fix", "about": "Find the cause and fix it", "kind": "shortcut", "takes": "problem", "needs": false, "task": false},
            {"name": "test", "about": "Run the tests or write them", "kind": "shortcut", "takes": "what to test", "needs": false, "task": false},
            {"name": "explain", "about": "Explain code in plain words", "kind": "shortcut", "takes": "file or idea", "needs": false, "task": false},
            {"name": "commit", "about": "Commit the changes", "kind": "shortcut", "takes": "note", "needs": false, "task": false},
            {"name": "pr", "about": "Get a pull request ready", "kind": "shortcut", "takes": "note", "needs": false, "task": false},
            {"name": "retry", "about": "Send the last message to another model", "kind": "app", "takes": null, "needs": false, "task": true},
            {"name": "find", "about": "Search in this task", "kind": "app", "takes": "words", "needs": false, "task": true},
            {"name": "today", "about": "What you did today", "kind": "app", "takes": null, "needs": false, "task": false},
            {"name": "rename", "about": "Give the task a new name", "kind": "vouy", "takes": "new name", "needs": true, "task": true},
            {"name": "status", "about": "How this task is set up", "kind": "vouy", "takes": null, "needs": false, "task": false},
            {"name": "release-notes", "about": "Plain notes from the last commits", "kind": "skill", "takes": null, "needs": false, "task": false}
        ], "cut": false}),
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::write::compose::{Commands, Crew, Models};
    use crate::screens::write::new::Ideas;
    use crate::screens::write::place::Projects;
    use crate::screens::write::search::Hits;

    fn get<T: serde::de::DeserializeOwned>(op: &str, ask: Value) -> T {
        let got = mine(op, &ask).or_else(|| crate::screens::demo(op, &ask));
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
