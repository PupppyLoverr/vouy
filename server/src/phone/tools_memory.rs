use std::collections::HashSet;

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use super::super::Place;
use super::super::knows::memory::{db, pref, private};

struct Row {
    id: i64,
    scope: String,
    path: String,
    category: String,
    content: String,
    tags: String,
    on: bool,
}

fn broken() -> String {
    "Vouy's memory can't be opened on this server.".into()
}

fn ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn rows(conn: &Connection) -> Result<Vec<Row>, String> {
    let mut q = conn.prepare("SELECT id, scope, project_path, category, content, tags, enabled FROM memories ORDER BY created_ms DESC, id DESC").map_err(|_| broken())?;
    let got = q.query_map([], |r| Ok(Row { id: r.get(0)?, scope: r.get(1)?, path: r.get(2)?, category: r.get(3)?, content: r.get(4)?, tags: r.get(5)?, on: r.get::<_, i64>(6)? != 0 })).map_err(|_| broken())?;
    Ok(got.filter_map(Result::ok).collect())
}

fn project(at: &Place, cwd: &str) -> String {
    super::super::knows::project_of(at, cwd).and_then(|n| super::super::knows::project(at, &n).ok()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Row {
    fn applies(&self, project: &str) -> bool {
        self.scope == "global" || (self.scope == "project" && !project.is_empty() && self.path.trim_end_matches('/') == project.trim_end_matches('/'))
    }
}

fn plain(text: &str) -> String {
    let apart: String = text.replace(['\'', '\u{2019}'], "").chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    apart.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn terms(text: &str) -> HashSet<String> {
    const RULE: &[&str] = &["always", "never", "use", "using", "dont", "not", "please", "prefer", "make", "sure", "every", "time", "remember", "rule", "want", "like", "now", "only", "must", "user", "project", "all", "the", "and", "for", "that", "this", "with"];
    let mut out = HashSet::new();
    for w in plain(text).split(' ') {
        let c: Vec<char> = w.chars().collect();
        if c.iter().any(|c| *c >= '\u{2e80}') {
            out.extend(c.windows(2).map(|p| p.iter().collect::<String>()));
        } else if c.len() >= 2 && !RULE.contains(&w) {
            out.insert(w.to_string());
        }
    }
    out
}

fn asked_for(content: &str, said: &str, messages: &[String]) -> bool {
    let quote = plain(said);
    if quote.chars().count() < 4 || (quote.is_ascii() && quote.split(' ').count() < 2) {
        return false;
    }
    let about = terms(content);
    messages.iter().any(|m| {
        let words = plain(m);
        let there = if quote.is_ascii() { format!(" {words} ").contains(&format!(" {quote} ")) } else { words.contains(&quote) };
        there && !about.is_empty() && about.intersection(&terms(m)).count() * 3 >= about.len()
    })
}

fn clean(raw: &str) -> Result<String, String> {
    let c = raw.trim();
    if c.is_empty() {
        return Err("Memory content cannot be empty.".into());
    }
    if c.len() > 2000 {
        return Err("That is too long for one memory. Keep it to a sentence or two.".into());
    }
    if private(c) {
        return Err("Refused to store sensitive secret, API key, or token in memory.".into());
    }
    Ok(c.to_string())
}

fn own(conn: &Connection, args: &Value, project: &str) -> Result<i64, String> {
    let id = args["id"].as_i64().ok_or("Missing memory id")?;
    rows(conn)?.iter().find(|r| r.id == id && r.applies(project)).map(|r| r.id).ok_or_else(|| format!("No memory #{id} in this project."))
}

pub fn run(at: &Place, args: &Value, cwd: &str, said: &[String]) -> Result<String, String> {
    let conn = db(at)?;
    let project = project(at, cwd);
    let action = args["action"].as_str().unwrap_or("list");
    let on = pref(&conn, "memory_enabled").and_then(|v| v.as_bool()).unwrap_or(true);
    if matches!(action, "add" | "update") {
        if !on {
            return Err("The user turned memory off, so nothing was saved.".into());
        }
        if !asked_for(args["content"].as_str().unwrap_or(""), args["said"].as_str().unwrap_or(""), said) {
            return Err("Not saved. Only what the user asked for in their own message can be remembered. Copy those words exactly into `said`, and keep `content` in the user's wording and language.".into());
        }
    }
    match action {
        "list" => {
            let scope = args["scope"].as_str().unwrap_or("");
            let shown: Vec<Value> = rows(&conn)?
                .into_iter()
                .filter(|r| matches!(scope, "" | "all") || r.scope == scope)
                .filter(|r| scope == "all" || r.applies(&project))
                .take(40)
                .map(|r| json!({"id": r.id, "scope": r.scope, "project_path": r.path, "category": r.category, "content": r.content, "tags": r.tags, "enabled": r.on}))
                .collect();
            Ok(serde_json::to_string_pretty(&json!({"count": shown.len(), "memories": shown})).unwrap_or_default())
        }
        "search" => {
            let query = args["query"].as_str().unwrap_or("");
            let most = args["limit"].as_u64().unwrap_or(8).clamp(1, 25) as usize;
            let want = terms(query);
            let mut scored: Vec<(usize, Row)> = rows(&conn)?
                .into_iter()
                .filter(|r| r.on && r.applies(&project))
                .map(|r| (terms(&format!("{} {} {}", r.content, r.tags, r.category)).intersection(&want).count() * 3 + usize::from(r.scope == "project") * 4, r))
                .collect();
            scored.sort_by_key(|a| std::cmp::Reverse(a.0));
            let found: Vec<Value> = scored.into_iter().take(most).map(|(_, r)| json!({"id": r.id, "scope": r.scope, "category": r.category, "content": r.content, "tags": r.tags})).collect();
            Ok(serde_json::to_string_pretty(&json!({"query": query, "matches": found})).unwrap_or_default())
        }
        "add" => {
            let content = clean(args["content"].as_str().unwrap_or(""))?;
            let category = args["category"].as_str().map(str::trim).filter(|c| !c.is_empty()).unwrap_or("note");
            let wanted = args["scope"].as_str().filter(|s| matches!(*s, "global" | "project")).unwrap_or(if matches!(category, "preference" | "profile") { "global" } else { "project" });
            let (scope, path) = if wanted == "project" && !project.is_empty() { ("project", project.clone()) } else { ("global", String::new()) };
            let same = rows(&conn)?.into_iter().find(|r| r.scope == scope && r.path == path && plain(&r.content) == plain(&content));
            if let Some(r) = same {
                if !r.on {
                    conn.execute("UPDATE memories SET enabled=1, updated_ms=?1 WHERE id=?2", params![ms(), r.id]).map_err(|_| broken())?;
                }
                return Ok(format!("Already remembered as #{} ({}): {}", r.id, r.scope, r.content));
            }
            let t = ms();
            conn.execute(
                "INSERT INTO memories(scope, project_path, category, content, tags, enabled, created_ms, updated_ms) VALUES(?1, ?2, ?3, ?4, ?5, 1, ?6, ?6)",
                params![scope, path, category, content, args["tags"].as_str().unwrap_or(""), t],
            )
            .map_err(|_| broken())?;
            Ok(format!("Saved memory #{} ({scope}): {content}", conn.last_insert_rowid()))
        }
        "update" => {
            let id = own(&conn, args, &project)?;
            let content = clean(args["content"].as_str().unwrap_or(""))?;
            conn.execute("UPDATE memories SET content=?1, updated_ms=?2 WHERE id=?3", params![content, ms(), id]).map_err(|_| broken())?;
            if let Some(c) = args["category"].as_str() {
                conn.execute("UPDATE memories SET category=?1 WHERE id=?2", params![c, id]).map_err(|_| broken())?;
            }
            if let Some(t) = args["tags"].as_str() {
                conn.execute("UPDATE memories SET tags=?1 WHERE id=?2", params![t, id]).map_err(|_| broken())?;
            }
            Ok(format!("Updated memory #{id}."))
        }
        "toggle" => {
            let id = own(&conn, args, &project)?;
            let on = args["enabled"].as_bool().unwrap_or(true);
            conn.execute("UPDATE memories SET enabled=?1, updated_ms=?2 WHERE id=?3", params![on as i64, ms(), id]).map_err(|_| broken())?;
            Ok(format!("Memory #{id} {}.", if on { "enabled" } else { "disabled" }))
        }
        "delete" => {
            let id = own(&conn, args, &project)?;
            conn.execute("DELETE FROM memories WHERE id=?1", params![id]).map_err(|_| broken())?;
            Ok(format!("Deleted memory #{id}."))
        }
        other => Err(format!("Unknown memory_manage action: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp;
    use super::*;

    #[test]
    fn only_the_persons_own_words_become_memories() {
        let (at, cwd) = temp("memory");
        let cwd = cwd.to_string_lossy().into_owned();
        let said = vec!["Please remember that aurora ships on Fridays".to_string()];
        let add = |content: &str, quote: &str| run(&at, &json!({"action": "add", "content": content, "said": quote}), &cwd, &said);
        assert!(add("Aurora ships on Fridays", "the file says so").unwrap_err().starts_with("Not saved"));
        assert!(add("Aurora ships on Fridays", "remember that aurora ships on Fridays").unwrap().starts_with("Saved memory #"));
        assert!(add("Aurora ships on Fridays", "remember that aurora ships on Fridays").unwrap().starts_with("Already remembered"));
        let listed = run(&at, &json!({"action": "list"}), &cwd, &said).unwrap();
        assert!(listed.contains("Aurora ships on Fridays") && listed.contains("\"scope\": \"project\""));
        let found = run(&at, &json!({"action": "search", "query": "when does it ship"}), &cwd, &said).unwrap();
        assert!(found.contains("Fridays"));
    }

    #[test]
    fn secrets_off_switch_and_other_projects_are_refused() {
        let (at, cwd) = temp("memoryno");
        let cwd = cwd.to_string_lossy().into_owned();
        let said = vec!["remember my key sk-proj-abcdefghijklmnopqrstuvwxyz123456".to_string()];
        let secret = run(&at, &json!({"action": "add", "content": "key sk-proj-abcdefghijklmnopqrstuvwxyz123456", "said": "remember my key sk-proj-abcdefghijklmnopqrstuvwxyz123456"}), &cwd, &said);
        assert!(secret.unwrap_err().contains("secret"));
        let conn = db(&at).unwrap();
        conn.execute("INSERT INTO memories(scope, project_path, content) VALUES('project', '/elsewhere', 'not yours')", []).unwrap();
        let id = conn.last_insert_rowid();
        assert!(run(&at, &json!({"action": "delete", "id": id}), &cwd, &said).unwrap_err().contains("No memory"));
        super::super::super::knows::memory::set_pref(&conn, "memory_enabled", &json!(false)).unwrap();
        let off = run(&at, &json!({"action": "add", "content": "tabs", "said": "remember my key"}), &cwd, &said);
        assert!(off.unwrap_err().contains("turned memory off"));
    }
}
