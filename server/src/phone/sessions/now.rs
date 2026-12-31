use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};

use super::inbox;
use crate::Server;
use crate::phone::crew::kit::{clean, clip};

#[derive(Clone)]
struct Away {
    owner: String,
    row: Value,
}

static AWAY: OnceLock<Mutex<HashMap<String, Away>>> = OnceLock::new();

fn away<T>(f: impl FnOnce(&mut HashMap<String, Away>) -> T) -> T {
    f(&mut AWAY.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn doing(u: &Value) -> Option<String> {
    if !matches!(u["sessionUpdate"].as_str(), Some("tool_call" | "tool_call_update")) {
        return None;
    }
    let raw = &u["rawInput"];
    let first = |keys: &[&str]| keys.iter().find_map(|k| raw[*k].as_str()).map(clean).filter(|s| !s.is_empty());
    let file = || {
        let path = first(&["path", "file_path"]).or_else(|| u["locations"][0]["path"].as_str().map(clean))?;
        path.trim_end_matches('/').rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).map(str::to_string)
    };
    let (verb, what) = match u["kind"].as_str()? {
        "edit" => ("Editing", file()),
        "read" => ("Reading", file()),
        "delete" => ("Deleting", file()),
        "move" => ("Moving", file()),
        "execute" => ("Running", first(&["command"])),
        "search" => ("Searching for", first(&["pattern", "query"])),
        "fetch" => ("Reading", first(&["url"]).map(|u| u.split("://").last().unwrap_or_default().split('/').next().unwrap_or_default().to_string())),
        _ => return u["title"].as_str().map(|t| clip(&clean(t), 48)).filter(|t| !t.is_empty()),
    };
    what.filter(|w| !w.is_empty()).map(|w| format!("{verb} {}", clip(&w, 40))).or_else(|| u["title"].as_str().map(|t| clip(&clean(t), 48)).filter(|t| !t.is_empty()))
}

pub fn came(data: &Path, session: &str, from: &str) {
    if !session.is_empty() {
        inbox::change(data, "from.json", |v| v[session] = json!(from));
    }
}

fn tell(server: &Server, owner: &str, row: &Value) {
    server.hub.tell_owner(owner, json!({"list": row}));
}

pub fn left(server: &Server, owner: &str, session: &str, cwd: &str, title: &str, from: &str) {
    came(&server.config.data, session, from);
    super::opened(&server.config.data, session, owner);
    let row = json!({"session": session, "run": null, "cwd": cwd, "title": title, "state": "working", "ask": null, "from": from, "started": super::store::now(), "doing": null});
    away(|a| a.insert(session.to_string(), Away { owner: owner.to_string(), row: row.clone() }));
    tell(server, owner, &row);
}

pub fn step(server: &Server, session: &str, u: &Value) {
    let Some(words) = doing(u) else { return };
    let told = away(|a| {
        let one = a.get_mut(session)?;
        (one.row["doing"] != words.as_str()).then(|| {
            one.row["doing"] = json!(words);
            one.clone()
        })
    });
    if let Some(one) = told {
        tell(server, &one.owner, &one.row);
    }
}

pub fn back(server: &Server, session: &str, ok: bool) {
    if let Some(mut one) = away(|a| a.remove(session)) {
        one.row["state"] = json!(if ok { "idle" } else { "failed" });
        one.row["doing"] = Value::Null;
        tell(server, &one.owner, &one.row);
    }
}

pub fn put(owner: &str, rows: &mut Vec<Value>) {
    for (session, one) in away(|a| a.iter().filter(|(_, one)| one.owner == owner).map(|(s, o)| (s.clone(), o.clone())).collect::<Vec<_>>()) {
        match rows.iter_mut().find(|r| r["session"] == session.as_str()) {
            Some(r) => {
                for k in ["state", "started", "doing"] {
                    r[k] = one.row[k].clone();
                }
            }
            None => rows.insert(0, one.row),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_reads_as_a_few_plain_words() {
        let say = |kind: &str, raw: Value| doing(&json!({"sessionUpdate": "tool_call", "kind": kind, "title": "Some tool", "rawInput": raw}));
        assert_eq!(say("edit", json!({"path": "/work/aurora/src/ui/card.rs"})).unwrap(), "Editing card.rs");
        assert_eq!(say("read", json!({"file_path": "docs/plan.md"})).unwrap(), "Reading plan.md");
        assert_eq!(say("execute", json!({"command": "cargo\n  test --all"})).unwrap(), "Running cargo test --all");
        assert_eq!(say("search", json!({"pattern": "fn save"})).unwrap(), "Searching for fn save");
        assert_eq!(say("fetch", json!({"url": "https://docs.rs/tokio/latest"})).unwrap(), "Reading docs.rs");
        assert_eq!(say("other", json!({})).unwrap(), "Some tool");
        assert_eq!(say("edit", json!({})).unwrap(), "Some tool");
        assert_eq!(doing(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "1", "status": "completed"})), None);
        assert_eq!(doing(&json!({"sessionUpdate": "agent_message_chunk", "kind": "edit"})), None);
    }
}
