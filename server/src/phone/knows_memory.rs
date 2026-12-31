use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::{Place, ROWS, project, project_of, text, vouy};
use crate::phone::Answer;

const TABLES: &str = "CREATE TABLE IF NOT EXISTS prefs(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS memories(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scope TEXT NOT NULL DEFAULT 'global',
    project_path TEXT NOT NULL DEFAULT '',
    category TEXT NOT NULL DEFAULT 'note',
    content TEXT NOT NULL,
    tags TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    created_ms INTEGER NOT NULL DEFAULT 0,
    updated_ms INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS memories_scope_project ON memories(scope, project_path);";

struct Row {
    id: i64,
    scope: String,
    path: String,
    category: String,
    content: String,
    tags: String,
    on: bool,
    created: i64,
}

fn broken() -> String {
    "Vouy's memory can't be opened on this server.".into()
}

pub fn db(at: &Place) -> Result<Connection, String> {
    let path = vouy(at).join("vouy.db");
    if !path.exists() {
        std::fs::create_dir_all(vouy(at)).map_err(|_| broken())?;
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        open.open(&path).map_err(|_| broken())?;
    }
    let conn = Connection::open(&path).map_err(|_| broken())?;
    conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(|_| broken())?;
    let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).map_err(|_| broken())?;
    if mode != "wal" {
        let _: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0)).map_err(|_| broken())?;
    }
    let have: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('prefs','memories')", [], |r| r.get(0)).map_err(|_| broken())?;
    if have < 2 {
        conn.execute_batch(TABLES).map_err(|_| broken())?;
    }
    Ok(conn)
}

pub fn pref(conn: &Connection, key: &str) -> Option<Value> {
    let raw: Option<String> = conn.query_row("SELECT value FROM prefs WHERE key=?1", [key], |r| r.get(0)).optional().ok().flatten();
    raw.and_then(|t| serde_json::from_str(&t).ok())
}

pub fn set_pref(conn: &Connection, key: &str, value: &Value) -> Result<(), String> {
    conn.execute("INSERT INTO prefs(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value.to_string()])
        .map(drop)
        .map_err(|_| broken())
}

fn ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn rows(conn: &Connection) -> Result<Vec<Row>, String> {
    let mut q = conn.prepare("SELECT id, scope, project_path, category, content, tags, enabled, created_ms FROM memories ORDER BY created_ms DESC, id DESC").map_err(|_| broken())?;
    let got = q.query_map([], |r| Ok(Row { id: r.get(0)?, scope: r.get(1)?, path: r.get(2)?, category: r.get(3)?, content: r.get(4)?, tags: r.get(5)?, on: r.get::<_, i64>(6)? != 0, created: r.get(7)? }))
        .map_err(|_| broken())?;
    Ok(got.filter_map(Result::ok).collect())
}

fn from(r: &Row) -> &'static str {
    let tags = r.tags.to_ascii_lowercase();
    if tags.split(',').any(|t| t.trim() == "added") {
        "added"
    } else if tags.contains("onboarding") {
        "setup"
    } else if matches!(r.category.as_str(), "preference" | "profile" | "correction") {
        "said"
    } else {
        "learned"
    }
}

fn shown(at: &Place, r: &Row) -> Value {
    let project = (r.scope == "project").then(|| project_of(at, &r.path).unwrap_or_else(|| r.path.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or_default().to_string()));
    json!({"id": r.id, "text": r.content, "on": r.on, "from": from(r), "at": r.created / 1000, "project": project})
}

fn belongs(at: &Place, r: &Row, name: &str) -> bool {
    r.scope == "project" && project_of(at, &r.path).as_deref() == Some(name)
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    let conn = db(at)?;
    match verb {
        "memory" => list(at, &conn, ask),
        "memory_add" => add(at, &conn, text(ask, "text"), text(ask, "project")),
        "memory_edit" => {
            let id = id(ask)?;
            let clean = check(text(ask, "text"))?;
            let n = conn.execute("UPDATE memories SET content=?1, updated_ms=?2 WHERE id=?3", params![clean, ms(), id]).map_err(|_| broken())?;
            if n == 0 {
                return Err(gone());
            }
            one(at, &conn, id)
        }
        "memory_set" => {
            let on = ask["on"].as_bool().ok_or("Say whether to turn it on or off.")?;
            let n = conn.execute("UPDATE memories SET enabled=?1, updated_ms=?2 WHERE id=?3", params![on as i64, ms(), id(ask)?]).map_err(|_| broken())?;
            if n == 0 { Err(gone()) } else { Ok(json!({})) }
        }
        "memory_delete" => {
            let n = conn.execute("DELETE FROM memories WHERE id=?1", params![id(ask)?]).map_err(|_| broken())?;
            if n == 0 { Err(gone()) } else { Ok(json!({})) }
        }
        "memory_told" => Ok(json!({"words": told(at, &conn, text(ask, "cwd"))?})),
        "memory_all" => set_pref(&conn, "memory_enabled", &json!(ask["on"].as_bool().ok_or("Say whether to turn memory on or off.")?)).map(|()| json!({})),
        _ => Err(crate::phone::unknown()),
    }
}

fn told(at: &Place, conn: &Connection, cwd: &str) -> Result<String, String> {
    if pref(conn, "memory_enabled").and_then(|v| v.as_bool()) == Some(false) {
        return Ok(String::new());
    }
    let here = project_of(at, cwd);
    let mut out = String::new();
    for r in rows(conn)?.iter().filter(|r| r.on && (r.scope == "global" || (r.scope == "project" && here.is_some() && project_of(at, &r.path) == here))).take(24) {
        let line = format!("- [{}] {}\n", if r.scope == "project" { "project" } else { "global" }, r.content.replace('\n', " "));
        if out.len() + line.len() > 4000 {
            break;
        }
        out.push_str(&line);
    }
    Ok(if out.is_empty() { out } else { format!("\n\n# Memory\nWhat you remember about this person and this project. Use it when it helps:\n{out}") })
}

pub async fn for_task(server: &crate::Server, who: &crate::WsIdentity, cwd: &str) -> String {
    match who {
        crate::WsIdentity::GateKey(_) => for_owner(server, "", cwd).await,
        crate::WsIdentity::OrgUser(u) => for_owner(server, &u.id, cwd).await,
    }
}

pub async fn for_owner(server: &crate::Server, owner: &str, cwd: &str) -> String {
    let admin = owner.is_empty() || server.org.snapshot().members.iter().any(|m| m.id == owner && m.enabled && m.role == "admin");
    if !admin {
        return String::new();
    }
    let got = crate::phone::helper_on(server, "knows.memory_told", &json!({"cwd": cwd})).await;
    got.ok().and_then(|v| v["words"].as_str().map(str::to_string)).unwrap_or_default()
}

fn gone() -> String {
    "That memory isn't there anymore.".into()
}

fn id(ask: &Value) -> Result<i64, String> {
    ask["memory"].as_i64().ok_or_else(gone)
}

fn one(at: &Place, conn: &Connection, id: i64) -> Answer {
    rows(conn)?.iter().find(|r| r.id == id).map(|r| json!({"item": shown(at, r)})).ok_or_else(gone)
}

fn list(at: &Place, conn: &Connection, ask: &Value) -> Answer {
    let name = text(ask, "project");
    let place = text(ask, "place");
    let all = rows(conn)?;
    let keep: Vec<&Row> = all.iter().filter(|r| match place {
        "project" => belongs(at, r, name),
        "others" => r.scope == "project" && (name.is_empty() || !belongs(at, r, name)),
        _ => r.scope == "global",
    }).collect();
    let on = pref(conn, "memory_enabled").and_then(|v| v.as_bool()).unwrap_or(true);
    let items: Vec<Value> = keep.iter().take(ROWS).map(|r| shown(at, r)).collect();
    Ok(json!({"on": on, "cut": keep.len() > ROWS, "items": items}))
}

fn plain(text: &str) -> String {
    let apart: String = text.replace(['\'', '\u{2019}'], "").chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    apart.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn add(at: &Place, conn: &Connection, raw: &str, name: &str) -> Answer {
    let clean = check(raw)?;
    let (scope, path) = if name.is_empty() { ("global", String::new()) } else { ("project", project(at, name)?.to_string_lossy().into_owned()) };
    let want = plain(&clean);
    let same = rows(conn)?.into_iter().find(|r| (r.scope == "global" || (scope == "project" && belongs(at, r, name))) && plain(&r.content) == want && !want.is_empty());
    if let Some(r) = same {
        if !r.on {
            conn.execute("UPDATE memories SET enabled=1, updated_ms=?1 WHERE id=?2", params![ms(), r.id]).map_err(|_| broken())?;
        }
        return one(at, conn, r.id);
    }
    let t = ms();
    conn.execute(
        "INSERT INTO memories(scope, project_path, category, content, tags, enabled, created_ms, updated_ms) VALUES(?1, ?2, 'note', ?3, 'added', 1, ?4, ?4)",
        params![scope, path, clean, t],
    )
    .map_err(|_| broken())?;
    one(at, conn, conn.last_insert_rowid())
}

fn check(raw: &str) -> Result<String, String> {
    let clean = raw.trim();
    if clean.is_empty() {
        return Err("Write what Vouy should remember.".into());
    }
    if clean.len() > 2000 {
        return Err("That is too long for one memory. Keep it to a sentence or two.".into());
    }
    if private(clean) {
        return Err("Vouy doesn't keep keys, tokens or passwords in memory.".into());
    }
    Ok(clean.to_string())
}

pub fn private(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const MARKS: [&str; 20] = ["-----begin ", "private key", "sk-ant-", "sk-proj-", "sk-live-", "sk-or-v1-", "ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "aiza", "xai-", "xoxb-", "xoxp-", "akia", "bearer eyj", "password=", "api_key=", "secret_key="];
    if MARKS.iter().any(|m| lower.contains(m)) || text.lines().any(keyish) {
        return true;
    }
    let words: Vec<String> = text.split_whitespace().map(|w| w.trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | ',' | '.' | ';' | '(' | ')')).to_string()).collect();
    words.iter().enumerate().any(|(i, w)| {
        if (w.starts_with("sk-") || w.starts_with("rk-") || w.starts_with("pk_live_")) && w.len() >= 24 {
            return true;
        }
        if w.starts_with("eyJ") && w.len() >= 40 && w.matches('.').count() >= 2 {
            return true;
        }
        let low = w.to_lowercase();
        let (name, inline) = low.split_once([':', '=']).unwrap_or((low.as_str(), ""));
        if !["password", "passwort", "passcode", "passphrase", "pwd", "token", "secret", "apikey", "api_key", "api-key", "key", "pin"].contains(&name) {
            return false;
        }
        let next = |n: usize| words.get(i + n).map(|w| w.to_lowercase()).unwrap_or_default();
        let value = if !inline.is_empty() {
            inline.to_string()
        } else if low.ends_with([':', '=']) {
            next(1)
        } else if matches!(next(1).as_str(), "is" | "=" | ":") {
            next(2)
        } else {
            return false;
        };
        value.len() >= 4 && value.chars().any(|c| c.is_ascii_digit()) && !value.contains('/')
    })
}

fn keyish(l: &str) -> bool {
    const STARTS: [(&str, usize); 17] = [
        ("sk-ant-", 30), ("sk-proj-", 30), ("sk-or-v1-", 40), ("sk_live_", 20), ("rk_live_", 20), ("ghp_", 36), ("gho_", 36), ("github_pat_", 40), ("glpat-", 20),
        ("xoxb-", 30), ("xoxp-", 30), ("AKIA", 16), ("AIza", 35), ("npm_", 36), ("hf_", 30), ("SG.", 50), ("whsec_", 24),
    ];
    STARTS.iter().any(|(start, len)| {
        let Some(at) = l.find(start) else { return false };
        if l[..at].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric()) {
            return false;
        }
        let rest: String = l[at + start.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c)).collect();
        rest.len() >= *len && rest.chars().collect::<std::collections::BTreeSet<_>>().len() >= 10
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::place;
    use super::*;

    #[test]
    fn memories_go_where_the_desktop_keeps_them() {
        let at = place("memory");
        let added = answer(&at, "memory_add", &json!({"text": "Staging is at staging.aurora.test", "project": "aurora"})).unwrap();
        let id = added["item"]["id"].as_i64().unwrap();
        assert_eq!(added["item"]["from"], "added");
        assert_eq!(added["item"]["project"], "aurora");
        answer(&at, "memory_add", &json!({"text": "Always answer in English"})).unwrap();
        let again = answer(&at, "memory_add", &json!({"text": "staging is at  staging.aurora.test!", "project": "aurora"})).unwrap();
        assert_eq!(again["item"]["id"].as_i64(), Some(id));
        let conn = db(&at).unwrap();
        conn.execute("INSERT INTO memories(scope, project_path, category, content, tags, enabled, created_ms, updated_ms) VALUES('project', ?1, 'preference', 'Tabs', '', 0, 5, 5)", [at.work.join("umbrella").to_string_lossy().to_string()]).unwrap();
        let mine = answer(&at, "memory", &json!({"place": "project", "project": "aurora"})).unwrap();
        assert_eq!(mine["items"].as_array().unwrap().len(), 1);
        let everywhere = answer(&at, "memory", &json!({"place": "everywhere"})).unwrap();
        assert_eq!(everywhere["items"][0]["text"], "Always answer in English");
        let others = answer(&at, "memory", &json!({"place": "others", "project": "aurora"})).unwrap();
        assert_eq!((others["items"][0]["project"].as_str(), others["items"][0]["on"].as_bool(), others["items"][0]["from"].as_str()), (Some("umbrella"), Some(false), Some("said")));
        answer(&at, "memory_set", &json!({"memory": id, "on": false})).unwrap();
        answer(&at, "memory_edit", &json!({"memory": id, "text": "Staging moved"})).unwrap();
        let changed = answer(&at, "memory", &json!({"place": "project", "project": "aurora"})).unwrap();
        assert_eq!((changed["items"][0]["text"].as_str(), changed["items"][0]["on"].as_bool()), (Some("Staging moved"), Some(false)));
        answer(&at, "memory_delete", &json!({"memory": id})).unwrap();
        assert!(answer(&at, "memory_delete", &json!({"memory": id})).is_err());
        answer(&at, "memory_all", &json!({"on": false})).unwrap();
        assert_eq!(answer(&at, "memory", &json!({})).unwrap()["on"], false);
        assert!(answer(&at, "memory_add", &json!({"text": "my password is hunter22"})).is_err());
        assert!(answer(&at, "memory_add", &json!({"text": "use sk-proj-abcdefghijklmnopqrstuvwxyz1234"})).is_err());
        assert!(answer(&at, "memory_add", &json!({"text": "deploy with npm_a8Fk2LmQ9xZ7pW3vR6tY1uI0oE5sD4gH2jK8"})).is_err());
        assert!(answer(&at, "memory_edit", &json!({"memory": 1, "text": "hf_Qw3rTy8UiOp2AsDfGh5JkLzXcVbNm9QwErTy"})).is_err());
        assert!(answer(&at, "memory_add", &json!({"text": "x", "project": "../home"})).is_err());
    }

    #[test]
    fn a_task_is_told_what_is_remembered_for_its_project() {
        let at = place("told");
        answer(&at, "memory_add", &json!({"text": "Staging is at kestrel", "project": "aurora"})).unwrap();
        answer(&at, "memory_add", &json!({"text": "Ship on Fridays", "project": "umbrella"})).unwrap();
        answer(&at, "memory_add", &json!({"text": "Always answer in English"})).unwrap();
        let off = answer(&at, "memory_add", &json!({"text": "Use tabs", "project": "aurora"})).unwrap();
        answer(&at, "memory_set", &json!({"memory": off["item"]["id"], "on": false})).unwrap();
        let cwd = at.work.join("aurora").join("src").to_string_lossy().to_string();
        let words = answer(&at, "memory_told", &json!({"cwd": cwd})).unwrap()["words"].as_str().unwrap().to_string();
        assert!(words.contains("- [project] Staging is at kestrel") && words.contains("- [global] Always answer in English"), "{words}");
        assert!(!words.contains("Fridays") && !words.contains("tabs"), "{words}");
        answer(&at, "memory_all", &json!({"on": false})).unwrap();
        assert_eq!(answer(&at, "memory_told", &json!({"cwd": cwd})).unwrap()["words"], "");
    }
}
