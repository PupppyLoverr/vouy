use std::sync::Mutex;

use serde_json::{Value, json};

use super::super::Answer;
use crate::demo::NOW;

static FIRST: Mutex<bool> = Mutex::new(true);

const MATES: [(&str, &str, &str, Option<&str>); 6] = [
    ("scout", "Scout", "working", Some("Searching support mail")),
    ("maker", "Maker", "working", Some("Building pricing.html")),
    ("critic", "Critic", "idle", None),
    ("tester", "Tester", "idle", None),
    ("writer", "Writer", "idle", None),
    ("keeper", "Keeper", "idle", None),
];

pub fn answer(_op: &str, _ask: &Value) -> Answer {
    None
}

fn mate(id: &str, name: &str, state: &str, doing: Option<&str>) -> Value {
    let first = *FIRST.lock().unwrap_or_else(|e| e.into_inner());
    json!({"id": format!("crew:{id}"), "name": name, "look": id, "state": state, "doing": doing, "first": first, "ready": true, "unread": 0})
}

pub fn spare(op: &str, ask: &Value) -> Answer {
    let v = match op {
        "team.me" => json!({"name": "Sam", "initial": "S", "color": "#2F5293", "picture": null, "does": "Developer", "use_name": true}),
        "files.projects" => json!({"work": "/work", "projects": [
            {"name": "aurora", "path": "/work/aurora", "git": true, "branch": "main", "last": NOW - 120},
            {"name": "umbrella", "path": "/work/umbrella", "git": true, "branch": "main", "last": NOW - 2400},
            {"name": "site", "path": "/work/site", "git": true, "branch": "pricing", "last": NOW - 3000},
            {"name": "notes", "path": "/work/notes", "git": false, "branch": null, "last": NOW - 86_400},
            {"name": "photos", "path": "/work/photos", "git": false, "branch": null, "last": NOW - 172_800}
        ], "cut": false}),
        "crew.list" => {
            let mates: Vec<Value> = MATES.iter().map(|(id, name, state, doing)| mate(id, name, state, *doing)).collect();
            json!({"mates": mates, "everyone": {"count": 6, "last": null, "unread": 0}, "tasks": 1, "project": "site"})
        }
        "studio.list" => {
            let items: Vec<Value> = ["Budget 2027", "Release notes", "Pricing page", "Poster", "Shelf bracket", "Roadmap"]
                .iter()
                .map(|n| json!({"name": n, "kind": "doc", "path": format!("/work/aurora/{n}"), "at": NOW - 3600}))
                .collect();
            json!({"items": items, "cut": false})
        }
        "sites.list" => json!({"sites": [{"port": 3000, "url": "localhost:3000", "project": "aurora", "cwd": "/work/aurora", "title": "Aurora", "command": "npm run dev", "pid": 4121, "since": NOW - 1140}], "proxy": {"user": "vouy"}}),
        "tides.list" => json!({"tides": [
            {"id": "tide-1", "name": "Morning brief", "running": false, "on": true, "when": "Every day at 8:00"},
            {"id": "tide-2", "name": "What changed in aurora", "running": true, "on": true, "when": "Every day at 9:40"}
        ], "runs": [], "zone": 0, "runner": "server", "cut": false}),
        "flock.list" => json!({"flocks": [{"id": "flock-19a3f-1", "title": "Add card payments to the checkout.", "status": "running", "started": NOW - 600, "parts": 3, "project": "aurora", "lead_name": "Opus 5.5"}]}),
        "flock.get" => json!({"id": "flock-19a3f-1", "title": "Add card payments to the checkout.", "status": "running", "parts": [
            {"id": "payment-form", "name": "Payment form", "state": "working"},
            {"id": "receipts", "name": "Receipts", "state": "done"},
            {"id": "tests", "name": "Tests", "state": "waiting"}
        ], "board": [], "more": false}),
        "knows.memory" => {
            let items: Vec<Value> = (0..12).map(|i| json!({"id": 41 - i, "text": "Ask before pushing to main", "on": true, "from": "said", "at": NOW - 86_400, "project": null})).collect();
            json!({"on": true, "cut": false, "items": items})
        }
        "knows.connectors" => json!({"count": 42, "items": [
            {"name": "github", "title": "GitHub", "state": "ready", "on": true},
            {"name": "gmail", "title": "Gmail", "state": "ready", "on": true}
        ], "popular": []}),
        "usage.get" => json!({"range": "7d", "tokens": 4_200_000, "input": 3_900_000, "output": 300_000, "cost": 11.8, "calls": 412, "tasks": 23, "days": [], "top": 0, "models": [], "cut": false}),
        "crew.edit" => {
            let id = ask.get("mate").and_then(Value::as_str).unwrap_or_default();
            let Some((id, name, state, doing)) = MATES.iter().find(|m| format!("crew:{}", m.0) == id) else {
                return Some(Err("No teammate has that id.".into()));
            };
            if let Some(on) = ask.get("first").and_then(Value::as_bool) {
                *FIRST.lock().unwrap_or_else(|e| e.into_inner()) = on;
            }
            mate(id, name, state, *doing)
        }
        _ => return None,
    };
    Some(Ok(v))
}
