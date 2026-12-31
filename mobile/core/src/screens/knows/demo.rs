use std::sync::{LazyLock, Mutex};

use serde_json::{Value, json};

use super::super::Answer;
use crate::demo::NOW;

const DAY: i64 = 86_400;
const TODAY: i64 = NOW - NOW.rem_euclid(DAY);

struct State {
    memory: Vec<Value>,
    next: i64,
    skills: Vec<Value>,
    helpers: Vec<Value>,
    rules: Vec<(String, String)>,
    hooks: Value,
    connectors: Vec<Value>,
    popular: Vec<Value>,
    archived: Vec<Value>,
    prefs: Value,
    programs: Vec<Value>,
    tools: Vec<Value>,
    pets: Vec<Value>,
}

fn memo(id: i64, text: &str, on: bool, from: &str, at: i64, project: Option<&str>) -> Value {
    json!({"id": id, "text": text, "on": on, "from": from, "at": at, "project": project})
}

fn skill(id: &str, title: &str, about: &str, on: bool, place: &str) -> Value {
    let name = id.split('/').nth(1).unwrap_or(id);
    json!({"id": id, "name": name, "title": title, "about": about, "on": on, "where": place})
}

fn lines(head: &str, n: usize) -> String {
    let body = ["Keep copy short and plain.", "Ask before pushing to main.", "Run the tests before you say it's done.", "Small commits with plain messages.", "No new colours in the design."];
    let mut out = vec![head.to_string()];
    for i in 1..n {
        out.push(format!("- {}", body[i % body.len()]));
    }
    out.join("\n")
}

fn fresh() -> State {
    let everywhere = [
        ("Keep copy short and plain", "said"),
        ("Sam types in lower case", "learned"),
        ("Use pnpm, not npm", "added"),
        ("Commit messages in the present tense", "learned"),
        ("Run the tests before saying it's done", "said"),
        ("Sam works on the Office Mac mini most days", "setup"),
        ("Dates look like 31 December", "added"),
        ("Small pull requests are easier to review", "learned"),
        ("Don't add new colours to a design", "said"),
        ("Times use the 24-hour clock", "added"),
        ("Staging needs the office VPN", "added"),
        ("Write numbers under ten as words", "learned"),
    ];
    let mut memory: Vec<Value> = everywhere.iter().enumerate().map(|(i, (t, f))| memo(i as i64 + 1, t, true, f, TODAY - (i as i64 + 2) * DAY, None)).collect();
    memory.extend([
        memo(41, "Ask before pushing to main", true, "said", TODAY - 3 * DAY + 36_000, Some("aurora")),
        memo(40, "No exclamation marks in copy", true, "learned", TODAY - 4 * DAY, Some("aurora")),
        memo(39, "Tests go in the tests folder", true, "learned", TODAY - 5 * DAY, Some("aurora")),
        memo(38, "Staging is at staging.aurora.test", true, "added", TODAY - 6 * DAY, Some("aurora")),
        memo(31, "Use tabs, not spaces", false, "learned", TODAY - 9 * DAY, Some("aurora")),
        memo(50, "Rain is shown in millimetres", true, "learned", TODAY - 2 * DAY, Some("umbrella")),
        memo(51, "Prices are in euros, with VAT", true, "said", TODAY - 8 * DAY, Some("site")),
    ]);
    let hooks = json!({"on": true,
        "asks": [{"project": "aurora", "id": "e6e10214a5f7", "when": "Before each commit", "event": "PreToolUse", "command": "./scripts/check.sh", "script": "scripts/check.sh", "lines": 9, "servers": []}],
        "items": [
            {"id": "2708bdae0dfa", "when": "When a task is done", "event": "Stop", "command": "paplay done.oga", "project": null, "on": true, "state": "trusted"},
            {"id": "08f91dad29c0", "when": "After each edit", "event": "PostToolUse", "command": "cargo fmt", "project": "aurora", "on": true, "state": "trusted"}
        ],
        "problems": []});
    let connector = |name: &str, title: &str, about: &str, tools: u32, kind: &str, address: Option<&str>| {
        json!({"name": name, "title": title, "about": about, "icon": name, "state": "ready", "tools": tools, "where": "everywhere", "project": null, "kind": kind, "address": address, "on": true, "ask": false, "error": null})
    };
    let popular = |id: &str, title: &str, about: &str, group: &str| json!({"id": id, "title": title, "about": about, "icon": id, "group": group, "can": true});
    let old = |session: &str, title: &str, project: &str, at: i64| json!({"session": session, "title": title, "project": project, "cwd": format!("/work/{project}"), "updated": at});
    let choice = |id: &str, title: &str, about: &str| json!({"id": id, "title": title, "about": about});
    State {
        memory,
        next: 100,
        skills: vec![
            skill("vouy/release-notes", "Release notes", "Plain notes from the last commits", true, "Vouy"),
            skill("vouy/phone-check", "Look at it on a phone", "Checks a page at small sizes", true, "Vouy"),
            skill("claude/tidy-photos", "Tidy photos", "Renames and sorts them", true, "Claude"),
            skill("vouy/tests-first", "Write tests first", "A failing test before each fix", true, "Vouy"),
            skill("agents/check-links", "Check links", "Opens every link on a page", true, "Agents"),
        ],
        helpers: vec![
            json!({"name": "test-writer", "title": "Test writer", "about": "Writes tests for new code", "model": null, "model_title": null, "effort": "high", "where": "yours", "project": null, "working": "aurora", "tools": null, "prompt": "You write tests for code that changed. Put them in the tests folder. Never change the code itself."}),
            json!({"name": "reviewer", "title": "Reviewer", "about": "Reads changes, never edits", "model": null, "model_title": null, "effort": null, "where": "yours", "project": null, "tools": ["read_file", "grep_files"], "prompt": "You review changes. Say what is wrong and why, in plain words. You never edit files."}),
            json!({"name": "translator", "title": "Translator", "about": "Translates copy", "model": "ollama/qwen3-coder", "model_title": "Qwen 3 Coder", "effort": null, "where": "project", "project": "aurora", "tools": null, "prompt": "You translate the app's copy. Keep it short and keep the tone."}),
        ],
        rules: vec![("everywhere/AGENTS.md".into(), lines("# How I like to work", 12)), ("aurora/AGENTS.md".into(), lines("# Aurora", 34))],
        hooks,
        connectors: vec![
            connector("github", "GitHub", "Issues and pull requests", 41, "address", Some("https://api.githubcopilot.com/mcp/")),
            connector("gmail", "Gmail", "Read and write email", 9, "command", None),
        ],
        popular: vec![
            popular("notion", "Notion", "Pages and notes", "Productivity"),
            popular("linear", "Linear", "Issues and plans", "Developer"),
            popular("slack", "Slack", "Messages and channels", "Communication"),
        ],
        archived: vec![
            old("dark-sidebar", "Try a darker sidebar", "aurora", TODAY - 10 * DAY + 50_000),
            old("invoice-date", "Fix the date in invoices", "site", TODAY - 13 * DAY + 40_000),
            old("which-font", "Which font do we use?", "site", TODAY - 19 * DAY + 30_000),
            old("old-app", "Import from the old app", "notes", TODAY - 33 * DAY + 40_000),
            old("logo", "Make the logo smaller", "site", TODAY - 52 * DAY + 40_000),
        ],
        prefs: json!({"can_set": true,
            "ask_before": "ask", "ask_before_title": "Commands and pushes",
            "ask_before_choices": [
                choice("ask", "Commands and pushes", "Asks before it runs a command, pushes or changes files outside the project"),
                choice("auto", "Only risky steps", "A second model checks each step and asks you only about risky ones"),
                choice("full-access", "Nothing", "Never asks")
            ],
            "effort": "high", "effort_title": "High",
            "effort_choices": [choice("auto", "Auto", ""), choice("low", "Low", ""), choice("medium", "Medium", ""), choice("high", "High", ""), choice("xhigh", "Extra high", ""), choice("max", "Max", "")],
            "helpers": 4, "helpers_choices": [4, 8, 16, 32, 50],
            "keep_going": true, "shorten": true, "shorten_at": 65, "shorten_choices": [45, 65, 80],
            "several": false, "computer": true,
            "picture": "openai/gpt-image-1", "picture_title": "GPT Image",
            "picture_choices": [choice("openai/gpt-image-1", "GPT Image", ""), choice("openai/dall-e-3", "DALL-E 3", ""), choice("openrouter/black-forest-labs/flux.2-pro", "Flux 2 Pro", "")],
            "speech": "local/kokoro", "speech_title": "On Office Mac mini",
            "speech_choices": [choice("local/kokoro", "On Office Mac mini", ""), choice("openai/tts-1", "OpenAI", "")]}),
        programs: vec![json!({"pid": 4121, "command": "npm run dev", "since": NOW - 1140, "ports": [3000], "url": "localhost:3000", "project": "aurora", "title": "Save button"})],
        tools: vec![
            json!({"id": "claude", "name": "Claude Code", "chats": 131, "projects": 9, "new": 131, "on": true}),
            json!({"id": "codex", "name": "Codex", "chats": 58, "projects": 4, "new": 58, "on": true}),
            json!({"id": "cursor", "name": "Cursor", "chats": 23, "projects": 23, "new": 23, "on": true}),
            json!({"id": "opencode", "name": "OpenCode", "chats": 12, "projects": 2, "new": 12, "on": false}),
            json!({"id": "gemini", "name": "Gemini CLI", "chats": 9, "projects": 0, "new": 9, "on": false}),
        ],
        pets: vec![json!({"id": "vouy", "name": "Vouy", "look": "vouy", "colour": "white", "talk": "Dry, but kind", "computer": true})],
    }
}

fn first_up(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(fresh()));

pub fn skills_as_designed() {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    for x in s.skills.iter_mut() {
        let id = x["id"].as_str().unwrap_or_default().to_string();
        x["on"] = json!(!matches!(id.as_str(), "vouy/tests-first" | "agents/check-links"));
    }
}

fn text(ask: &Value, key: &str) -> String {
    ask[key].as_str().unwrap_or_default().trim().to_string()
}

fn by<'a>(list: &'a mut [Value], key: &str, id: &str) -> Option<&'a mut Value> {
    list.iter_mut().find(|x| x[key].as_str() == Some(id))
}

fn days(n: usize, scale: f64) -> (Vec<Value>, u64, usize) {
    let week = [400_000u64, 100_000, 200_000, 700_000, 1_200_000, 900_000, 700_000];
    let mut out = Vec::new();
    let mut total = 0;
    for i in 0..n {
        let back = (n - 1 - i) as i64;
        let base = week[6 - back as usize % 7];
        let tokens = if back < 7 { base } else { ((base as f64) * scale * (0.6 + 0.08 * (i % 5) as f64)) as u64 };
        total += tokens;
        out.push(json!({"day": TODAY - back * DAY, "tokens": tokens, "cost": (tokens as f64 * 2.8 / 1e6 * 100.).round() / 100.}));
    }
    let top = out.iter().enumerate().max_by_key(|(_, d)| d["tokens"].as_u64().unwrap_or(0)).map_or(0, |(i, _)| i);
    (out, total, top)
}

fn usage(range: &str) -> Value {
    let (list, total, top) = match range {
        "30d" => days(30, 0.9),
        "all" => days(64, 0.8),
        _ => days(7, 1.),
    };
    let share = |part: f64| ((total as f64) * part) as u64;
    let cost = if range == "7d" { 11.8 } else { (total as f64 * 2.81 / 1e6 * 100.).round() / 100. };
    let money = |part: f64| (cost * part * 100.).round() / 100.;
    json!({"range": range, "tokens": total, "input": share(0.93), "output": share(0.07), "cost": cost, "calls": total / 10_000, "tasks": total / 180_000,
        "days": list, "top": top,
        "models": [
            {"model": "claude-opus-5-5", "title": "Opus 5.5", "provider": "anthropic", "tokens": share(0.69), "cost": money(0.771), "free": false},
            {"model": "gpt-6", "title": "GPT-6", "provider": "openai", "tokens": share(0.238), "cost": money(0.229), "free": false},
            {"model": "qwen3-coder", "title": "Qwen 3 Coder", "provider": "ollama", "tokens": share(0.072), "cost": 0, "free": true}
        ],
        "projects": [
            {"project": "aurora", "tokens": share(0.62), "cost": money(0.63)},
            {"project": "site", "tokens": share(0.24), "cost": money(0.24)},
            {"project": "umbrella", "tokens": share(0.1), "cost": money(0.09)},
            {"project": "notes", "tokens": share(0.04), "cost": money(0.04)}
        ],
        "cut": false})
}

fn month_label(at: i64) -> (String, String) {
    let d = at.div_euclid(DAY);
    let (y, m) = civil(d);
    let (ny, nm) = civil(TODAY.div_euclid(DAY));
    let names = crate::kit::MONTHS;
    let label = if (y, m) == (ny, nm) { "This month".to_string() } else if y == ny { names[(m - 1) as usize].to_string() } else { format!("{} {y}", names[(m - 1) as usize]) };
    (label, format!("{y}-{m:02}"))
}

fn civil(days: i64) -> (i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m)
}

fn archived(s: &State, q: &str) -> Value {
    let q = q.to_lowercase();
    let mut months: Vec<Value> = Vec::new();
    for t in s.archived.iter().filter(|t| q.is_empty() || t["title"].as_str().unwrap_or_default().to_lowercase().contains(&q)) {
        let (label, key) = month_label(t["updated"].as_i64().unwrap_or(0));
        match months.iter_mut().find(|m| m["month"] == key) {
            Some(m) => {
                if let Some(list) = m["tasks"].as_array_mut() {
                    list.push(t.clone());
                }
            }
            None => months.push(json!({"label": label, "month": key, "tasks": [t.clone()]})),
        }
    }
    json!({"months": months, "cut": false})
}

pub fn spare(op: &str, _ask: &Value) -> Answer {
    Some(Ok(match op {
        "machine.info" => json!({"name": "Office Mac mini", "address": "office.example.com:7332", "version": "0.1.51", "server": "0.1.51", "engine": "0.1.51",
            "latest": "0.1.52", "update_ready": true, "can_update": true, "how": null, "devices": 3, "online": 2, "admin": true, "now": NOW}),
        "machine.update" => json!({"from": "0.1.51", "to": "0.1.52", "status": "upgraded"}),
        _ => return None,
    }))
}

pub fn answer(op: &str, ask: &Value) -> Answer {
    let area = op.split('.').next().unwrap_or_default();
    if !matches!(area, "knows" | "usage" | "prefs" | "imports" | "pet") && !matches!(op, "sessions.archived" | "machine.programs" | "machine.program_stop" | "machine.logs" | "machine.info" | "machine.update") {
        return None;
    }
    if op == "knows.commands" {
        return None;
    }
    if op.starts_with("machine.info") || op == "machine.update" {
        return spare(op, ask);
    }
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = &mut *s;
    Some(Ok(match op {
        "knows.memory" => {
            let place = text(ask, "place");
            let project = text(ask, "project");
            let items: Vec<Value> = s
                .memory
                .iter()
                .filter(|m| {
                    let p = m["project"].as_str();
                    match place.as_str() {
                        "project" => p == Some(project.as_str()),
                        "others" => p.is_some_and(|p| p != project),
                        _ => p.is_none(),
                    }
                })
                .cloned()
                .collect();
            json!({"on": true, "cut": false, "items": items})
        }
        "knows.memory_add" => {
            let t = text(ask, "text");
            let low = t.to_lowercase();
            if t.is_empty() {
                return Some(Err("Say what Vouy should remember.".into()));
            }
            if low.contains("sk-") || low.contains("password") || low.contains("token") {
                return Some(Err("Vouy doesn't keep keys, tokens or passwords in memory.".into()));
            }
            s.next += 1;
            let project = ask["project"].as_str();
            let item = memo(s.next, &t, true, "added", NOW, project);
            s.memory.insert(0, item.clone());
            json!({"item": item})
        }
        "knows.memory_edit" | "knows.memory_set" => {
            let id = ask["memory"].as_i64().unwrap_or(0);
            let Some(m) = s.memory.iter_mut().find(|m| m["id"].as_i64() == Some(id)) else { return Some(Err("That memory isn't there anymore.".into())) };
            if op == "knows.memory_set" {
                m["on"] = json!(ask["on"].as_bool().unwrap_or(true));
                json!({})
            } else {
                m["text"] = json!(text(ask, "text"));
                json!({"item": m.clone()})
            }
        }
        "knows.memory_delete" => {
            let id = ask["memory"].as_i64().unwrap_or(0);
            s.memory.retain(|m| m["id"].as_i64() != Some(id));
            json!({})
        }
        "knows.memory_all" => json!({}),
        "knows.skills" => {
            let count = s.skills.iter().filter(|x| x["on"] == true).count();
            json!({"count": count, "total": s.skills.len(), "cut": false, "items": s.skills})
        }
        "knows.skill" => {
            let id = text(ask, "skill");
            let Some(x) = s.skills.iter().find(|x| x["id"] == id.as_str()) else { return Some(Err("That skill isn't there anymore.".into())) };
            let name = x["name"].as_str().unwrap_or_default();
            let about = x["about"].as_str().unwrap_or_default();
            json!({"id": id, "title": x["title"], "about": about, "on": x["on"], "text": format!("---\nname: {name}\ndescription: {about}\n---\n\n1. Read what changed.\n2. Do the work in small steps.\n3. Say what you did in plain words."), "cut": false, "files": 1})
        }
        "knows.skill_set" => {
            let id = text(ask, "skill");
            if let Some(x) = by(&mut s.skills, "id", &id) {
                x["on"] = json!(ask["on"].as_bool().unwrap_or(true));
            }
            json!({"id": id})
        }
        "knows.skill_add" => {
            let from = text(ask, "from");
            let name = from.trim_end_matches('/').rsplit('/').next().unwrap_or_default().trim_end_matches(".git").to_string();
            if name.is_empty() {
                return Some(Err("That isn't a git link or a folder.".into()));
            }
            let title: String = name.replace(['-', '_'], " ");
            let title = first_up(&title);
            s.skills.push(skill(&format!("vouy/{name}"), &title, "Added from your phone", true, "Vouy"));
            json!({"added": [name]})
        }
        "knows.skill_delete" => {
            let id = text(ask, "skill");
            s.skills.retain(|x| x["id"] != id.as_str());
            json!({})
        }
        "knows.helpers" => json!({"cut": false, "items": s.helpers}),
        "knows.helper" => {
            let name = text(ask, "name");
            match s.helpers.iter().find(|h| h["name"] == name.as_str()) {
                Some(h) => h.clone(),
                None => return Some(Err("That helper isn't there anymore.".into())),
            }
        }
        "knows.helper_save" => {
            let name = text(ask, "name");
            let fresh = ask["new"].as_bool().unwrap_or(false);
            let ok = !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') && !matches!(name.as_str(), "main" | "agent");
            if !ok {
                return Some(Err("Use small letters, digits and dashes for the name.".into()));
            }
            let found = s.helpers.iter().position(|h| h["name"] == name.as_str());
            if fresh && found.is_some() {
                return Some(Err("There is a helper with that name already.".into()));
            }
            if fresh && text(ask, "about").is_empty() {
                return Some(Err("Say in a few words what the helper does.".into()));
            }
            let i = match found {
                Some(i) => i,
                None => {
                    let title = name.replace(['-', '_'], " ");
                    let title = first_up(&title);
                    s.helpers.push(json!({"name": name, "title": title, "about": "", "model": null, "model_title": null, "effort": null, "where": "yours", "project": null, "tools": null, "prompt": ""}));
                    s.helpers.len() - 1
                }
            };
            let h = &mut s.helpers[i];
            for key in ["about", "model", "effort", "prompt"] {
                if ask.get(key).is_some() {
                    h[key] = ask[key].clone();
                }
            }
            if ask.get("model").is_some() {
                h["model_title"] = ask["model"].as_str().map_or(Value::Null, |m| json!(m.rsplit('/').next().unwrap_or(m)));
            }
            h.clone()
        }
        "knows.helper_delete" => {
            let name = text(ask, "name");
            s.helpers.retain(|h| h["name"] != name.as_str());
            json!({})
        }
        "knows.rules" => {
            let items: Vec<Value> = s
                .rules
                .iter()
                .map(|(id, body)| {
                    let (place, file) = id.split_once('/').unwrap_or(("everywhere", "AGENTS.md"));
                    json!({"id": id, "place": place, "file": file, "lines": body.lines().count(), "used": file != "CLAUDE.md", "exists": !body.is_empty()})
                })
                .collect();
            json!({"items": items})
        }
        "knows.rule" => {
            let id = text(ask, "rule");
            let body = s.rules.iter().find(|r| r.0 == id).map(|r| r.1.clone()).unwrap_or_default();
            json!({"id": id, "text": body, "lines": body.lines().count(), "cut": false})
        }
        "knows.rule_save" => {
            let (id, body) = (text(ask, "rule"), ask["text"].as_str().unwrap_or_default().to_string());
            let n = body.lines().count();
            match s.rules.iter_mut().find(|r| r.0 == id) {
                Some(r) => r.1 = body,
                None => s.rules.push((id.clone(), body)),
            }
            json!({"id": id, "lines": n})
        }
        "knows.hooks" => s.hooks.clone(),
        "knows.hook_script" => json!({"path": "scripts/check.sh", "text": "#!/bin/sh\nset -e\ncargo fmt --check\ncargo clippy -q -- -D warnings\ncargo test -q\nif git diff --cached --name-only | grep -q '\\.env'; then\n  echo 'Do not commit .env files'; exit 1\nfi\necho ok", "lines": 9, "cut": false}),
        "knows.hook_trust" | "knows.hook_keep_off" => {
            let project = text(ask, "project");
            let trust = op == "knows.hook_trust";
            let asks = s.hooks["asks"].as_array().cloned().unwrap_or_default();
            let (mine, rest): (Vec<Value>, Vec<Value>) = asks.into_iter().partition(|a| a["project"] == project.as_str());
            s.hooks["asks"] = json!(rest);
            if let Some(items) = s.hooks["items"].as_array_mut() {
                for a in mine {
                    items.push(json!({"id": a["id"], "when": a["when"], "event": a["event"], "command": a["command"], "project": a["project"], "on": trust, "state": if trust { "trusted" } else { "disabled" }}));
                }
                if trust && project.is_empty() {
                    for h in items.iter_mut().filter(|h| h["state"] == "waiting") {
                        h["state"] = json!("trusted");
                    }
                }
            }
            json!({})
        }
        "knows.hook_set" => {
            let id = text(ask, "hook");
            if let Some(h) = s.hooks["items"].as_array_mut().and_then(|items| by(items, "id", &id)) {
                let on = ask["on"].as_bool().unwrap_or(true);
                h["on"] = json!(on);
                h["state"] = json!(if on { "trusted" } else { "disabled" });
            }
            json!({})
        }
        "knows.hooks_on" => {
            s.hooks["on"] = json!(ask["on"].as_bool().unwrap_or(true));
            json!({})
        }
        "knows.hook_add" => {
            let command = text(ask, "command");
            if command.is_empty() {
                return Some(Err("Type the command to run.".into()));
            }
            s.next += 1;
            let item = json!({"id": format!("hook{}", s.next), "when": ask["when"], "event": ask["event"], "command": command, "project": ask["project"], "on": true, "state": "trusted"});
            if let Some(items) = s.hooks["items"].as_array_mut() {
                items.push(item.clone());
            }
            json!({"hook": item})
        }
        "knows.connectors" => json!({"count": 42, "items": s.connectors, "popular": s.popular}),
        "knows.catalogue" => {
            let q = text(ask, "q").to_lowercase();
            let mut items: Vec<Value> = s.connectors.iter().map(|c| json!({"id": c["name"], "title": c["title"], "about": c["about"], "icon": c["icon"], "group": "Developer", "can": true, "added": true})).collect();
            items.extend(s.popular.iter().map(|p| { let mut p = p.clone(); p["added"] = json!(false); p }));
            items.retain(|i| q.split_whitespace().all(|w| format!("{} {} {}", i["title"], i["about"], i["group"]).to_lowercase().contains(w)));
            json!({"count": 42, "q": q, "items": items})
        }
        "knows.connect" => {
            let id = text(ask, "connector");
            let Some(i) = s.popular.iter().position(|p| p["id"] == id.as_str()) else { return Some(Err("That connector isn't in the catalogue.".into())) };
            let p = s.popular.remove(i);
            s.connectors.push(json!({"name": id, "title": p["title"], "about": p["about"], "icon": p["icon"], "state": "ready", "tools": 12, "where": "everywhere", "project": null, "kind": "address", "address": format!("https://mcp.{id}.com/mcp"), "on": true, "ask": false, "error": null}));
            json!({"name": id, "url": null, "state": "ready"})
        }
        "knows.login" | "knows.login_finish" => {
            let name = text(ask, "name");
            if let Some(c) = by(&mut s.connectors, "name", &name) {
                c["state"] = json!("ready");
            }
            json!({"name": name, "url": null, "state": "ready"})
        }
        "knows.connector_add" => {
            let title = text(ask, "title");
            let name: String = title.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
            if name.is_empty() {
                return Some(Err("Give it a name.".into()));
            }
            if s.connectors.iter().any(|c| c["name"] == name.as_str()) {
                return Some(Err("There is a connector with that name already.".into()));
            }
            let kind = if ask.get("address").is_some() { "address" } else { "command" };
            let address = ask["address"].as_str().map(str::to_string).or_else(|| ask["command"].as_str().map(str::to_string));
            s.connectors.push(json!({"name": name, "title": title, "about": address, "icon": name, "state": "idle", "tools": 0, "where": if ask["project"].is_null() { "everywhere" } else { "project" }, "project": ask["project"], "kind": kind, "address": ask["address"], "on": true, "ask": ask["ask"].as_bool().unwrap_or(false), "error": null}));
            json!({"name": name, "state": "idle", "needs_login": false})
        }
        "knows.connector_test" => {
            let name = text(ask, "name");
            let Some(c) = by(&mut s.connectors, "name", &name) else { return Some(Err("That connector isn't there anymore.".into())) };
            if c["tools"].as_u64() == Some(0) {
                c["tools"] = json!(6);
            }
            c["state"] = json!("ready");
            json!({"name": name, "state": "ready", "tools": c["tools"], "error": null})
        }
        "knows.connector_set" | "knows.connector_ask" => {
            let name = text(ask, "name");
            let on = ask["on"].as_bool().unwrap_or(true);
            if let Some(c) = by(&mut s.connectors, "name", &name) {
                if op == "knows.connector_set" {
                    c["on"] = json!(on);
                    c["state"] = json!(if on { "ready" } else { "off" });
                } else {
                    c["ask"] = json!(on);
                }
            }
            json!({})
        }
        "knows.connector_remove" => {
            let name = text(ask, "name");
            s.connectors.retain(|c| c["name"] != name.as_str());
            json!({})
        }
        "usage.get" => usage(ask["range"].as_str().unwrap_or("7d")),
        "usage.limits" => json!({"items": [
            {"title": "Claude", "icon": "claude", "used": 0.62, "window": "5-hour window", "resets": TODAY + 14 * 3600},
            {"title": "ChatGPT", "icon": "openai", "used": 0.18, "window": "This week", "resets": TODAY + 4 * DAY}
        ]}),
        "sessions.archived" => archived(s, &text(ask, "q")),
        "prefs.get" => s.prefs.clone(),
        "prefs.set" => {
            let key = text(ask, "key");
            let value = ask["value"].clone();
            if key == "shorten" {
                return Some(Err("Vouy always shortens long chats. You can choose when.".into()));
            }
            if s.prefs.get(&key).is_none() {
                return Some(Err("Vouy doesn't know that setting.".into()));
            }
            for (list, title) in [("ask_before_choices", "ask_before_title"), ("effort_choices", "effort_title"), ("picture_choices", "picture_title"), ("speech_choices", "speech_title")] {
                if list.starts_with(key.as_str())
                    && let Some(found) = s.prefs[list].as_array().and_then(|l| l.iter().find(|c| c["id"] == value)).map(|c| c["title"].clone())
                {
                    s.prefs[title] = found;
                }
            }
            s.prefs[&key] = value;
            s.prefs.clone()
        }
        "machine.programs" => json!({"items": s.programs}),
        "machine.program_stop" => {
            let pid = ask["pid"].as_i64().unwrap_or(0);
            s.programs.retain(|p| p["pid"].as_i64() != Some(pid));
            json!({"stopped": true})
        }
        "machine.logs" if ask["server"] == true => json!({"text": "09:12:03 Vouy server 0.1.51 on 0.0.0.0:7332\n09:12:40 Connected: Sam's iPhone\n09:31:07 Connected: Sam's MacBook", "cut": false}),
        "machine.logs" => json!({"text": "> aurora@0.4.2 dev\n> vite\n\n  VITE v6.2.0  ready in 412 ms\n\n  Local:   http://localhost:3000/\n  press h + enter to show help\n\n09:38:12 page reload src/ui/card.rs\n09:40:55 hmr update /src/ui/button.css", "cut": false}),
        "imports.scan" => json!({"machine": "Office Mac mini", "tools": s.tools, "none": ["Aider"], "running": false}),
        "imports.progress" => json!({"running": false, "tool": null, "done": 0, "total": 0}),
        "imports.bring" => {
            let ids: Vec<String> = ask["tools"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
            let mut brought = 0;
            for t in s.tools.iter_mut().filter(|t| ids.iter().any(|id| t["id"] == id.as_str())) {
                brought += t["new"].as_u64().unwrap_or(0);
                t["new"] = json!(0);
            }
            json!({"brought": brought, "skipped": 0, "projects": if brought > 0 { 13 } else { 0 }})
        }
        "pet.get" => json!({"pets": s.pets, "most": 24}),
        "pet.set" => {
            let (pet, key) = (text(ask, "pet"), text(ask, "key"));
            if !matches!(key.as_str(), "name" | "colour" | "talk" | "computer" | "look") {
                return Some(Err("A pet doesn't have that.".into()));
            }
            if let Some(p) = by(&mut s.pets, "id", &pet) {
                p[&key] = ask["value"].clone();
            }
            json!({})
        }
        "pet.add" => {
            if s.pets.len() >= 24 {
                return Some(Err("That's as many pets as fit.".into()));
            }
            let looks = [("scout", "Scout"), ("maker", "Maker"), ("critic", "Critic"), ("tester", "Tester"), ("writer", "Writer"), ("keeper", "Keeper")];
            let (look, name) = looks[s.pets.len() % looks.len()];
            s.next += 1;
            let pet = json!({"id": format!("pet-{}", s.next), "name": name, "look": look, "colour": "amber", "talk": "", "computer": false});
            s.pets.push(pet.clone());
            json!({"pet": pet})
        }
        "pet.remove" => {
            let pet = text(ask, "pet");
            s.pets.retain(|p| p["id"] != pet.as_str());
            json!({})
        }
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{TODAY, answer, month_label};

    #[test]
    fn months_and_days() {
        assert_eq!(month_label(TODAY).0, "This month");
        assert_eq!(month_label(TODAY - 33 * 86_400).0, "November");
        let v = answer("usage.get", &json!({"range": "7d"})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(v["tokens"], 4_200_000);
        assert_eq!(v["top"], 4);
    }

    #[test]
    fn keys_are_refused() {
        assert!(matches!(answer("knows.memory_add", &json!({"text": "my token is sk-123"})), Some(Err(_))));
        assert!(answer("files.list", &json!({})).is_none());
    }
}
