use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Value, json};

use super::store::{self, Task, project};
use crate::phone::{Answer, Place, unknown};

const SHARE: usize = 1 << 20;
const HITS: usize = 50;
const PAGES: usize = 200;

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    let me = ask["_me"].as_str().unwrap_or_default();
    let owners = &ask["_owners"];
    let mine = |id: &str| owners[id].as_str().unwrap_or_default() == me;
    let tasks: Vec<Task> = store::tasks(&at.home).into_iter().filter(|t| mine(&t.id)).collect();
    match verb {
        "pin" => mark(at, &tasks, ask, "pinned_threads").map(|n| json!({"pinned": ask["on"].as_bool().unwrap_or(true), "count": n})),
        "archive" => mark(at, &tasks, ask, "archived_threads").map(|n| json!({"archived": ask["on"].as_bool().unwrap_or(true), "count": n})),
        "delete" => delete(at, &tasks, ask),
        "fork" => fork(at, &tasks, ask),
        "share" => share(at, &tasks, ask),
        "archived" => Ok(archived(at, &tasks, ask["q"].as_str().unwrap_or_default(), store::now())),
        "search" => search(at, &tasks, ask),
        "today" => today(at, &tasks, ask, store::now()),
        "pages" => Ok(pages(at, &tasks)),
        "forget" => store::erase(&at.home, &ids(ask)).map(|n| json!({"deleted": n})),
        "wipe" => wipe(at, ask),
        _ => Err(unknown()),
    }
}

fn ids(ask: &Value) -> Vec<String> {
    let mut v: Vec<String> = ask["sessions"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    if let Some(one) = ask["session"].as_str() {
        v.push(one.to_string());
    }
    v.truncate(500);
    v
}

fn known(tasks: &[Task], ask: &Value) -> Result<Vec<String>, String> {
    let want = ids(ask);
    if want.is_empty() {
        return Err("Say which task.".into());
    }
    let have: HashSet<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
    if want.iter().any(|id| !have.contains(id.as_str())) {
        return Err("That task is not there anymore.".into());
    }
    Ok(want)
}

fn mark(at: &Place, tasks: &[Task], ask: &Value, key: &str) -> Result<usize, String> {
    let ids = known(tasks, ask)?;
    store::set_mark(&at.home, key, &ids, ask["on"].as_bool().unwrap_or(true)).map_err(|_| "That could not be saved.".to_string())?;
    Ok(ids.len())
}

fn delete(at: &Place, tasks: &[Task], ask: &Value) -> Answer {
    let ids = known(tasks, ask)?;
    let n = store::erase(&at.home, &ids)?;
    unmark(&at.home, &ids);
    Ok(json!({"deleted": n}))
}

const OWN: [&str; 7] = ["crew", "flock", "flocks", "flock-phone", "monitors", "tides-runs", "tides-phone"];

fn wipe(at: &Place, ask: &Value) -> Answer {
    let ids: Vec<String> = ask["sessions"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|id| store::safe_id(id)).map(str::to_string).collect();
    let mut n = 0;
    for part in ids.chunks(500) {
        n += store::erase(&at.home, part)?;
    }
    store::strip(&at.home, &ids);
    unmark(&at.home, &ids);
    if let Some(p) = ask["people"].as_str().filter(|p| !p.is_empty()) {
        let _ = std::fs::remove_dir_all(crate::phone::crew::kit::root(&at.home, p));
    }
    let mut memories = 0;
    if ask["own"] == true {
        let vouy = at.home.join(".vouy");
        for d in OWN {
            let _ = std::fs::remove_dir_all(vouy.join(d));
        }
        let _ = std::fs::remove_file(vouy.join("crew.json"));
        if crate::phone::knows::vouy(at).join("vouy.db").exists() {
            let db = crate::phone::knows::memory::db(at)?;
            memories = db.execute("DELETE FROM memories", []).map_err(|_| "Your memories could not be deleted.".to_string())?;
        }
    }
    Ok(json!({"tasks": n, "memories": memories}))
}

fn unmark(home: &Path, ids: &[String]) {
    let _one = store::hold_marks(home);
    let mut v = store::marks(home);
    let mut touched = false;
    for key in ["pinned_threads", "archived_threads"] {
        let set = store::marked(&v, key);
        if ids.iter().any(|id| set.contains(id)) {
            let mut left: Vec<String> = set.into_iter().filter(|id| !ids.contains(id)).collect();
            left.sort();
            v[key] = json!(left);
            touched = true;
        }
    }
    if touched {
        let _ = store::save_marks(home, &v);
    }
}

fn fork(at: &Place, tasks: &[Task], ask: &Value) -> Answer {
    let id = known(tasks, &json!({"session": ask["session"]}))?.remove(0);
    let task = tasks.iter().find(|t| t.id == id).ok_or("That task is not there anymore.")?;
    let engine = ask["_engine"].as_str().filter(|e| !e.is_empty()).ok_or("The engine is not set up.")?;
    let cwd = Path::new(&task.cwd);
    let out = std::process::Command::new(engine)
        .args(["session", "fork", id.as_str(), "--json"])
        .current_dir(if cwd.is_dir() { cwd } else { &at.work })
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|_| "The engine didn't start.".to_string())?;
    let got: Value = String::from_utf8_lossy(&out.stdout).lines().rev().find_map(|l| serde_json::from_str(l).ok()).unwrap_or_default();
    let fresh = got["fork_id"].as_str().filter(|f| store::safe_id(f)).ok_or("The copy could not be made.")?.to_string();
    if let Some(turn) = ask["turn"].as_u64() {
        let path = store::log_path(&at.home, &fresh).ok_or("The copy could not be made.")?;
        let log = std::fs::read_to_string(&path).map_err(|_| "The copy could not be made.".to_string())?;
        let kept = turn.max(1).min(got["history_turns"].as_u64().unwrap_or(u64::MAX));
        match store::keep_turns(&log, kept) {
            Some(cut) => super::super::studio::write_atomic(&path, cut.as_bytes(), None)?,
            None => {
                let _ = store::erase(&at.home, std::slice::from_ref(&fresh));
                return Err("That message is not in this task.".into());
            }
        }
    }
    let title = store::tasks(&at.home).into_iter().find(|t| t.id == fresh).map(|t| t.title).unwrap_or_else(|| task.title.clone());
    Ok(json!({"session": fresh, "cwd": task.cwd, "title": title}))
}

pub fn transcript(title: &str, talk: &[(bool, String, u64)], most: usize) -> (String, bool) {
    let mut text = format!("# {title}\n");
    let mut cut = false;
    for (mine, words, _) in talk {
        let part = format!("\n**{}:** {}\n", if *mine { "You" } else { "Vouy" }, words);
        if text.len() + part.len() > most {
            cut = true;
            break;
        }
        text.push_str(&part);
    }
    (text, cut)
}

fn share(at: &Place, tasks: &[Task], ask: &Value) -> Answer {
    let id = known(tasks, &json!({"session": ask["session"]}))?.remove(0);
    let title = tasks.iter().find(|t| t.id == id).map(|t| t.title.clone()).unwrap_or_default();
    let (text, cut) = transcript(&title, &store::conversation(&at.home, &id), SHARE);
    Ok(json!({"title": title, "text": text, "cut": cut}))
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub fn month_of(t: u64) -> (i64, u32) {
    let days = (t / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m)
}

pub fn archived(at: &Place, tasks: &[Task], q: &str, now: u64) -> Value {
    let marks = store::marks(&at.home);
    let set = store::marked(&marks, "archived_threads");
    let q = q.trim().to_lowercase();
    let mut groups: Vec<(i64, u32, Vec<Value>)> = vec![];
    let this = month_of(now);
    let hits: Vec<&Task> = tasks.iter().filter(|t| set.contains(&t.id) && (q.is_empty() || t.title.to_lowercase().contains(&q))).collect();
    let cut = hits.len() > super::super::studio::MOST_ROWS;
    for t in hits.into_iter().take(super::super::studio::MOST_ROWS) {
        let when = marks["archived_at"][&t.id].as_u64().filter(|_| t.updated == 0).unwrap_or(t.updated);
        let (y, m) = month_of(when);
        let row = json!({"session": t.id, "title": t.title, "project": project(&t.cwd), "cwd": t.cwd, "updated": t.updated});
        match groups.iter_mut().find(|g| g.0 == y && g.1 == m) {
            Some(g) => g.2.push(row),
            None => groups.push((y, m, vec![row])),
        }
    }
    groups.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    let months: Vec<Value> = groups
        .into_iter()
        .map(|(y, m, rows)| {
            let name = MONTHS[(m as usize).saturating_sub(1) % 12];
            let label = if (y, m) == this { "This month".to_string() } else if y == this.0 { name.to_string() } else { format!("{name} {y}") };
            json!({"label": label, "month": format!("{y:04}-{m:02}"), "tasks": rows})
        })
        .collect();
    json!({"months": months, "cut": cut})
}

pub fn snippet(text: &str, at: usize, len: usize) -> String {
    let start = text[..at].char_indices().rev().nth(60).map_or(0, |(i, _)| i);
    let end = text[at + len..].char_indices().nth(80).map_or(text.len(), |(i, _)| at + len + i);
    let body = text[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}{}{}", if start > 0 { "…" } else { "" }, body, if end < text.len() { "…" } else { "" })
}

pub fn find(text: &str, q: &str) -> Option<(usize, usize)> {
    let (mut low, mut from) = (String::new(), Vec::new());
    for (i, c) in text.char_indices() {
        for l in c.to_lowercase() {
            low.push(l);
            from.extend(std::iter::repeat_n((i, i + c.len_utf8()), l.len_utf8()));
        }
    }
    let at = low.find(q)?;
    Some((from.get(at)?.0, from.get(at + q.len().max(1) - 1)?.1))
}

fn search(at: &Place, tasks: &[Task], ask: &Value) -> Answer {
    let q = ask["q"].as_str().unwrap_or_default().trim().to_lowercase();
    if q.chars().count() < 2 || q.chars().count() > 100 {
        return Err("Search for 2 to 100 letters.".into());
    }
    let marks = store::marks(&at.home);
    let archived = store::marked(&marks, "archived_threads");
    let states = &ask["_states"];
    let mut cut = false;
    let hits: Vec<&Task> = tasks.iter().filter(|t| t.title.to_lowercase().contains(&q)).collect();
    cut |= hits.len() > HITS;
    let found: Vec<Value> = hits
        .iter()
        .take(HITS)
        .map(|t| json!({"session": t.id, "title": t.title, "project": project(&t.cwd), "cwd": t.cwd, "updated": t.updated, "state": states[&t.id].as_str().unwrap_or("idle"), "archived": archived.contains(&t.id)}))
        .collect();
    let started = Instant::now();
    let mut messages = vec![];
    for (n, t) in tasks.iter().enumerate() {
        if messages.len() >= HITS || n >= 400 || started.elapsed().as_millis() > 1_500 {
            cut |= n < tasks.len();
            break;
        }
        for (mine, words, ts) in store::conversation(&at.home, &t.id) {
            if let Some((a, b)) = find(&words, &q) {
                messages.push(json!({"session": t.id, "title": t.title, "project": project(&t.cwd), "who": if mine { "you" } else { "vouy" }, "snippet": snippet(&words, a, b - a), "at": ts}));
                if messages.len() >= HITS {
                    break;
                }
            }
        }
    }
    Ok(json!({"tasks": found, "messages": messages, "cut": cut}))
}

fn day(ask: &Value, now: u64) -> Option<std::ops::Range<u64>> {
    let (from, to) = (ask["from"].as_u64()?, ask["to"].as_u64()?);
    (from < to && to - from <= 26 * 3600 && to + 8 * 86_400 > now && from < now + 86_400).then_some(from..to)
}

fn tally(log: impl std::io::BufRead, day: &std::ops::Range<u64>) -> (usize, usize, u64) {
    let (mut said, mut files, mut last) = (0, HashSet::new(), 0);
    for line in log.lines().map_while(Result::ok) {
        if !line.contains("\"type\":\"user\"") && !line.contains("\"type\":\"turn_end\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(ts) = v["ts"].as_u64().map(store::secs).filter(|ts| day.contains(ts)) else { continue };
        match v["type"].as_str() {
            Some("user") if !store::visible(v["data"]["text"].as_str().unwrap_or_default()).is_empty() => said += 1,
            Some("turn_end") => {
                let changed = v["data"]["files"].as_array().into_iter().flatten().filter(|f| matches!(f["action"].as_str(), Some("edit" | "write" | "delete" | "move")) && f["status"] == "success");
                files.extend(changed.filter_map(|f| f["path"].as_str().map(str::to_string)));
            }
            _ => continue,
        }
        last = last.max(ts);
    }
    (said, files.len(), last)
}

fn today(at: &Place, tasks: &[Task], ask: &Value, now: u64) -> Answer {
    let day = day(ask, now).ok_or("Pick one of the last seven days.")?;
    let mut rows: Vec<(u64, Value)> = vec![];
    for t in tasks.iter().filter(|t| t.updated >= day.start) {
        let Some(file) = store::log_path(&at.home, &t.id).and_then(|p| std::fs::File::open(p).ok()) else { continue };
        let (said, files, last) = tally(std::io::BufReader::new(file), &day);
        if said > 0 || files > 0 {
            rows.push((last, json!({"session": t.id, "title": t.title, "project": project(&t.cwd), "messages": said, "files": files, "at": last})));
        }
    }
    rows.sort_by_key(|(last, _)| std::cmp::Reverse(*last));
    let cut = rows.len() > PAGES;
    rows.truncate(PAGES);
    Ok(json!({"tasks": rows.into_iter().map(|(_, v)| v).collect::<Vec<_>>(), "cut": cut}))
}

fn written(home: &Path, id: &str) -> Vec<String> {
    let Some(path) = store::log_path(home, id) else { return vec![] };
    let Some(text) = store::tail(&path, 4 << 20) else { return vec![] };
    let mut out = vec![];
    for line in text.lines().filter(|l| l.contains("\"type\":\"turn_end\"")) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        for f in v["data"]["files"].as_array().into_iter().flatten() {
            let p = f["path"].as_str().unwrap_or_default();
            if matches!(f["action"].as_str(), Some("write" | "edit")) && is_page(Path::new(p)) && !out.iter().any(|o| o == p) {
                out.push(p.to_string());
            }
        }
    }
    out
}

fn is_page(p: &Path) -> bool {
    matches!(super::super::studio::ext(p).as_str(), "md" | "markdown" | "csv" | "tsv")
}

fn allowed(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    let real = path.canonicalize().ok()?;
    roots.iter().any(|r| real.starts_with(r)).then_some(real)
}

pub fn doc_title(text: &str, path: &Path) -> String {
    text.lines()
        .find_map(|l| l.strip_prefix("# ").map(|t| t.trim().to_string()))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().replace(['-', '_'], " ")).unwrap_or_default())
}

pub fn table_facts(text: &str) -> (usize, Option<usize>, Option<String>) {
    let delim = if text.lines().next().is_some_and(|l| l.contains('\t')) { '\t' } else if text.lines().next().is_some_and(|l| l.matches(';').count() > l.matches(',').count()) { ';' } else { ',' };
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head: Vec<String> = lines.next().map(|h| h.split(delim).map(|c| c.trim().trim_matches('"').to_lowercase()).collect()).unwrap_or_default();
    let rows: Vec<&str> = lines.collect();
    let col = head.iter().position(|h| matches!(h.as_str(), "status" | "done" | "state" | "✓" | "check" | "complete" | "completed"));
    let done = col.map(|c| {
        rows.iter()
            .filter(|r| r.split(delim).nth(c).is_some_and(|v| matches!(v.trim().trim_matches('"').to_lowercase().as_str(), "done" | "yes" | "y" | "x" | "true" | "✓" | "✔" | "complete" | "completed" | "finished" | "shipped")))
            .count()
    });
    let group = head.iter().find(|h| matches!(h.as_str(), "owner" | "who" | "assignee" | "assigned to" | "person" | "team" | "group" | "category")).cloned();
    (rows.len(), done, group)
}

fn pages(at: &Place, tasks: &[Task]) -> Value {
    let roots: Vec<PathBuf> = at.work.canonicalize().into_iter().collect();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut found: Vec<(PathBuf, String, String, u64)> = vec![];
    let mine = super::super::studio::made_here(&at.home);
    for (p, v) in mine.as_object().into_iter().flatten() {
        if let Some(real) = allowed(Path::new(p), &roots).filter(|r| seen.insert(r.clone())) {
            let at_time = v["at"].as_u64().unwrap_or(0);
            found.push((real, "You".into(), project_of(&roots, Path::new(p)), at_time));
        }
    }
    for t in tasks.iter().take(PAGES) {
        for p in written(&at.home, &t.id) {
            let full = if Path::new(&p).is_absolute() { PathBuf::from(&p) } else { Path::new(&t.cwd).join(&p) };
            if let Some(real) = allowed(&full, &roots).filter(|r| seen.insert(r.clone())) {
                found.push((real, "Vouy".into(), project(&t.cwd), 0));
            }
        }
        if found.len() >= super::super::studio::MOST_ROWS {
            break;
        }
    }
    let (mut docs, mut tables) = (vec![], vec![]);
    for (path, by, project, at_time) in found {
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        let when = super::super::studio::unix(meta.modified()).max(at_time);
        let text = String::from_utf8_lossy(&super::super::studio::read_bytes(&path, 1 << 20).unwrap_or_default()).into_owned();
        if matches!(super::super::studio::ext(&path).as_str(), "md" | "markdown") {
            docs.push(json!({"path": path, "title": doc_title(&text, &path), "project": project, "by": by, "at": when}));
        } else {
            let (rows, done, group) = table_facts(&text);
            let title = path.file_stem().map(|s| s.to_string_lossy().replace(['-', '_'], " ")).unwrap_or_default();
            tables.push(json!({"path": path, "title": title, "project": project, "by": by, "rows": rows, "done": done, "group": group, "at": when}));
        }
    }
    let newest = |a: &Value, b: &Value| b["at"].as_u64().cmp(&a["at"].as_u64());
    docs.sort_by(newest);
    tables.sort_by(newest);
    json!({"docs": docs, "tables": tables})
}

fn project_of(roots: &[PathBuf], path: &Path) -> String {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    roots.iter().find_map(|r| real.strip_prefix(r).ok()?.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned())).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_snippets_and_tables_read_plainly() {
        assert_eq!(month_of(1_798_712_400), (2026, 12));
        assert_eq!(month_of(1_795_800_000), (2026, 11));
        assert_eq!(month_of(0), (1970, 1));
        let s = snippet(&format!("{}after login people go back{}", "x ".repeat(60), " y".repeat(60)), 120, 5);
        assert!(s.starts_with('…') && s.contains("after login people") && s.ends_with('…'));
        assert_eq!(snippet("login now", 0, 5), "login now");
        let odd = "İstanbul ÉTÉ login";
        let (a, b) = find(odd, "été").unwrap();
        assert_eq!(&odd[a..b], "ÉTÉ");
        assert_eq!(&odd[find(odd, "i̇s").unwrap().0..find(odd, "i̇s").unwrap().1], "İs");
        assert!(snippet(odd, a, b - a).contains("ÉTÉ"));
        assert_eq!(table_facts("Step,Status\nBuild,done\nShip,todo\nTag,x\n"), (3, Some(2), None));
        assert_eq!(table_facts("Bug\tOwner\na\tb\n"), (1, None, Some("owner".into())));
        assert_eq!(doc_title("intro\n# What we decided\n", Path::new("d.md")), "What we decided");
        assert_eq!(doc_title("", Path::new("/a/release-questions.md")), "release questions");
        let (text, cut) = transcript("T", &[(true, "ship it".into(), 0), (false, "Done".into(), 0)], 1 << 20);
        assert_eq!((text.as_str(), cut), ("# T\n\n**You:** ship it\n\n**Vouy:** Done\n", false));
        assert!(transcript("T", &[(true, "x".repeat(100), 0)], 50).1);
    }

    #[test]
    fn a_day_is_the_phones_day_and_only_real_changes_count() {
        let now = 1_798_712_400;
        let ask = |from: u64, to: u64| day(&json!({"from": from, "to": to}), now);
        let here = ask(now - 3600, now + 23 * 3600).unwrap();
        assert_eq!(here, now - 3600..now + 23 * 3600);
        assert!(ask(now - 6 * 86_400, now - 5 * 86_400 + 3600).is_some());
        assert!(ask(now - 9 * 86_400, now - 8 * 86_400).is_none());
        assert!(ask(now - 5 * 86_400, now).is_none());
        assert!(ask(now, now).is_none() && day(&json!({}), now).is_none());
        let file = |p: &str, a: &str, s: &str| json!({"path": p, "action": a, "status": s});
        let log = [
            json!({"type": "user", "ts": 9_000_000_000_000u64, "data": {"text": "too late"}}),
            json!({"type": "user", "ts": now * 1000, "data": {"text": "hello"}}),
            json!({"type": "user", "ts": now * 1000, "data": {"text": "<system-reminder>x</system-reminder>"}}),
            json!({"type": "turn_end", "ts": now * 1000 + 5000, "data": {"files": [file("a", "edit", "success"), file("a", "write", "success"), file("b", "read", "success"), file("c", "edit", "failure")]}}),
        ].iter().map(|v| format!("{v}\n")).collect::<String>();
        assert_eq!(tally(log.as_bytes(), &here), (1, 1, now + 5));
    }

    #[test]
    fn helper_ops_only_touch_your_own_tasks() {
        let home = std::env::temp_dir().join(format!("vouy-tasks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let work = home.join("work");
        std::fs::create_dir_all(work.join("aurora")).unwrap();
        std::fs::create_dir_all(store::root(&home).join("a1")).unwrap();
        let put = |id: &str, title: &str| store::index_line(&json!({"op": "put", "id": id, "role": "root", "workspace": work.join("aurora"), "title": title, "updated": 1_798_712_400_000u64}));
        std::fs::write(store::root(&home).join("index.jsonl"), put("a1", "Fix the login redirect") + &put("b2", "Someone else's")).unwrap();
        std::fs::write(work.join("aurora/steps.csv"), "Step,Status\nBuild,done\n").unwrap();
        let log = [
            json!({"kind": "turn_started", "turn": 1, "ts": 1_798_712_400_000u64}),
            json!({"kind": "item", "type": "user", "data": {"text": "<system-reminder>x</system-reminder>\nplease fix login"}, "ts": 1_798_712_400_000u64}),
            json!({"kind": "item", "type": "turn_end", "data": {"files": [{"path": "steps.csv", "action": "write", "status": "success"}, {"path": "/etc/passwd.md", "action": "write"}]}}),
        ].iter().map(|v| format!("{v}\n")).collect::<String>();
        std::fs::write(store::root(&home).join("a1/log.jsonl"), log).unwrap();
        let at = Place { home: home.clone(), work: work.clone() };
        let me = |v: Value| { let mut v = v; v["_me"] = json!(""); v["_owners"] = json!({"b2": "u9"}); v };
        assert_eq!(answer(&at, "pin", &me(json!({"session": "a1", "on": true}))).unwrap()["pinned"], true);
        assert!(answer(&at, "pin", &me(json!({"session": "b2"}))).is_err());
        assert_eq!(answer(&at, "archive", &me(json!({"sessions": ["a1"], "on": true}))).unwrap()["count"], 1);
        let arch = answer(&at, "archived", &me(json!({"q": "login"}))).unwrap();
        assert_eq!(arch["months"][0]["tasks"][0]["session"], "a1");
        let found = answer(&at, "search", &me(json!({"q": "LOGIN"}))).unwrap();
        assert_eq!(found["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(found["messages"][0]["snippet"], "please fix login");
        assert!(answer(&at, "search", &me(json!({"q": "x"}))).is_err());
        let done = today(&at, &store::tasks(&home).into_iter().filter(|t| t.id == "a1").collect::<Vec<_>>(), &json!({"from": 1_798_675_200u64, "to": 1_798_761_600u64}), 1_798_712_400).unwrap();
        assert_eq!((done["tasks"][0]["title"].as_str(), done["tasks"][0]["messages"].as_u64()), (Some("Fix the login redirect"), Some(1)));
        let now = store::now();
        assert_eq!(answer(&at, "today", &me(json!({"from": now - 86_400, "to": now}))).unwrap()["cut"], false);
        assert!(answer(&at, "today", &me(json!({}))).is_err());
        let shared = answer(&at, "share", &me(json!({"session": "a1"}))).unwrap();
        assert!(shared["text"].as_str().unwrap().contains("**You:** please fix login"));
        let pages = answer(&at, "pages", &me(json!({}))).unwrap();
        assert_eq!(pages["tables"][0]["done"], 1);
        assert_eq!(pages["tables"].as_array().unwrap().len(), 1);
        assert_eq!(answer(&at, "delete", &me(json!({"sessions": ["a1"]}))).unwrap()["deleted"], 1);
        assert!(store::marked(&store::marks(&home), "pinned_threads").is_empty());
        assert!(store::tasks(&home).iter().all(|t| t.id != "a1"));
        let _ = std::fs::remove_dir_all(&home);
    }
    #[test]
    fn wipe_leaves_other_people_alone() {
        let home = std::env::temp_dir().join(format!("vouy-wipe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let work = home.join("work");
        std::fs::create_dir_all(&work).unwrap();
        for id in ["a1", "b2"] {
            std::fs::create_dir_all(store::root(&home).join(id)).unwrap();
        }
        let put = |id: &str| store::index_line(&json!({"op": "put", "id": id, "role": "root", "workspace": work, "title": id, "updated": 1u64}));
        std::fs::write(store::root(&home).join("index.jsonl"), put("a1") + &put("b2")).unwrap();
        let people = home.join(".vouy/people");
        for p in ["ada", "bea"] {
            std::fs::create_dir_all(people.join(p)).unwrap();
            std::fs::write(people.join(p).join("crew.json"), p).unwrap();
        }
        let at = Place { home: home.clone(), work };
        assert!(people.join("ada/crew.json").exists(), "set up");
        for odd in ["", "@@@", "!!"] {
            let got = answer(&at, "wipe", &json!({"sessions": [], "people": odd})).unwrap();
            assert_eq!(got["tasks"], 0);
            assert!(people.join("ada/crew.json").exists() && people.join("bea/crew.json").exists(), "{odd:?} reached others");
        }
        let got = answer(&at, "wipe", &json!({"sessions": ["a1"], "people": "ada"})).unwrap();
        assert_eq!(got["tasks"], 1);
        assert!(!people.join("ada").exists() && people.join("bea/crew.json").exists());
        let index = std::fs::read_to_string(store::root(&home).join("index.jsonl")).unwrap();
        assert!(!index.contains("\"a1\"") && index.contains("\"b2\""));
        assert!(store::root(&home).join("b2").is_dir());
        let _ = std::fs::remove_dir_all(&home);
    }
}
