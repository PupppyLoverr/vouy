use std::sync::Mutex;

use serde_json::{Value, json};

use super::super::Answer;
use crate::demo::NOW;

struct State {
    me: Value,
    team: Value,
    accounts: Value,
    models: Value,
    texts: Value,
    push: Value,
    devices: Value,
    own: Value,
    flows: u32,
    home: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub const HOME: &str = "demo-home";

fn acct(id: &str, name: &str, icon: &str, how: &str, status: &str, hint: Option<&str>, models: &[&str]) -> Value {
    json!({"id": id, "name": name, "icon": icon, "how": how, "status": status, "works": true, "hint": hint, "default": id == "anthropic",
        "own": icon == "own", "admin": false, "models": models})
}

fn member(id: &str, name: &str, email: &str, color: &str, label: &str, seen: i64) -> Value {
    let role = if label.contains("dmin") { "admin" } else { "member" };
    let you = label.starts_with("You");
    let initial = name.chars().next().map(String::from).unwrap_or_default();
    json!({"id": id, "name": name, "email": email, "initial": initial, "color": color, "role": role, "state": "active", "you": you, "label": label, "last_seen": seen})
}

fn fresh() -> State {
    State {
        me: json!({"name": "Sam", "initial": "S", "color": "#31518a", "picture": null, "does": "Developer", "use_name": true,
            "team": "Woodlands studio", "role": "admin", "role_label": "Admin", "signin": "Signed in with Google"}),
        team: json!({"org": true, "name": "Woodlands studio", "me": "mem_k2a9", "admin": true,
        "members": [
            member("mem_k2a9", "Sam", "sam@example.com", "#31518a", "You, admin", NOW - 60),
            member("mem_p1x7", "Noor", "noor@example.com", "#7a3f5c", "Member", NOW - 120),
            member("mem_q8c3", "Ines", "ines@example.com", "#3f6b4a", "Member", NOW - 86_400),
            member("mem_t4b0", "Theo", "theo@example.com", "#7a5a2c", "Member", NOW - 8 * 86_400)
        ],
        "seats": 10, "used": 4, "left": 6,
        "features": [
            {"id": "mobile", "name": "The phone app", "on": true},
            {"id": "crew", "name": "Crew", "on": true},
            {"id": "flock", "name": "Flock", "on": false},
            {"id": "tides", "name": "Tides", "on": true}
        ]}),
        accounts: json!({"accounts": [
                acct("anthropic", "Claude", "claude", "signin", "Signed in", None, &["claude-opus-5-5", "claude-sonnet-5-6"]),
                acct("codex", "ChatGPT", "chatgpt", "signin", "Signed in", None, &[]),
                acct("gemini", "Gemini", "gemini", "key", "Your key", Some("AIza…9c1d"), &["gemini-3-pro"]),
                acct("ollama", "Ollama", "ollama", "local", "On Office Mac mini", None, &["qwen-3-coder"])
            ],
            "add": [
                {"id": "grok", "name": "Grok", "icon": "grok", "how": "signin", "flow": "paste", "note": null},
                {"id": "copilot", "name": "Copilot", "icon": "copilot", "how": "signin", "flow": "code", "note": null},
                {"id": "openrouter", "name": "OpenRouter", "icon": "openrouter", "how": "signin", "flow": "paste", "note": null},
                {"id": "", "name": "Your own", "icon": "own", "how": "key", "flow": "key", "note": "Any address"}
            ],
            "fallback": "next", "fallback_label": "Try the next one", "machine": "Office Mac mini"}),
        models: json!({"models": [
                {"account": "anthropic", "model": "claude-opus-5-5", "name": "Opus 5.5", "icon": "claude", "sub": "Signed in with Claude", "efforts": ["low", "medium", "high", "xhigh", "max", "ultra"], "default": true},
                {"account": "codex", "model": "gpt-6", "name": "GPT-6", "icon": "chatgpt", "sub": "Signed in with ChatGPT", "efforts": ["low", "medium", "high"], "default": false},
                {"account": "gemini", "model": "gemini-3-pro", "name": "Gemini 3 Pro", "icon": "gemini", "sub": "Uses your key", "efforts": [], "default": false},
                {"account": "ollama", "model": "qwen-3-coder", "name": "Qwen 3 Coder", "icon": "ollama", "sub": "Runs on Office Mac mini", "efforts": [], "default": false}
            ],
            "effort": "high", "fast": false,
            "effort_labels": {"none": "None", "minimal": "Minimal", "low": "Low", "medium": "Medium", "high": "High", "xhigh": "Extra", "max": "Max", "ultra": "Ultra"}}),
        texts: json!({"bridges": [
                {"id": "telegram", "name": "Telegram", "on": true, "ready": true, "sub": "Only you can use the bot", "why": null, "bot": "aurora_vouy_bot", "senders": 1, "code": null, "error": null},
                {"id": "imessage", "name": "iMessage", "on": false, "ready": false, "sub": "Needs a Mac that stays on", "why": "iMessage works only in the Vouy app on a Mac. This server can't use it.", "bot": null, "senders": 0, "code": null, "error": null},
                {"id": "email", "name": "Email", "on": true, "ready": true, "sub": "Only from sam@example.com", "why": null, "bot": null, "senders": 1, "code": null, "error": null}
            ],
            "may": {"any_model": true, "files": true, "commands": "checked", "commands_label": "After a yes"},
            "projects": ["aurora", "umbrella", "site", "notes"], "project": "aurora"}),
        push: json!({"relay": true, "why": null, "registered": true,
            "alerts": {"ask": true, "done": true, "failed": true, "tides": "problems", "progress": true, "hide": false,
                "sound": "chime", "quiet": {"on": true, "from": 1320, "to": 420}},
            "tides_labels": {"all": "Everything", "problems": "Only problems", "off": "Off"},
            "sounds": [{"id": "chime", "name": "Vouy chime"}, {"id": "default", "name": "Phone default"}, {"id": "none", "name": "None"}]}),
        devices: json!({"items": [
            {"id": "Qm9fZ3Jq3k2s", "name": "Sam's iPhone", "kind": "phone", "since": NOW - 3_000_000, "online": true, "last": NOW - 60, "me": true, "can_remove": true},
            {"id": "aX2b9c1LmQwe", "name": "Sam's MacBook", "kind": "computer", "since": NOW - 4_000_000, "online": true, "last": NOW - 120, "me": false, "can_remove": true},
            {"id": "member:mem_p1x7", "name": "noor@example.com", "kind": "member", "since": null, "online": false, "last": NOW - 3600, "me": false, "can_remove": false}
        ]}),
        own: json!({"id": "office-models", "name": "Office models", "url": "https://models.office.test/v1", "kind": "openai", "hint": "sk-…4f2a",
            "models": [{"id": "llama-4-70b", "on": true}, {"id": "qwen-3-coder", "on": true}]}),
        flows: 0,
        home: true,
    }
}

pub fn reset() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(fresh());
}

pub fn home_shown() -> bool {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(fresh).home
}

pub fn forget_home() {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(fresh).home = false;
}

fn merge(into: &mut Value, from: &Value) {
    if let (Some(a), Some(b)) = (into.as_object_mut(), from.as_object()) {
        for (k, v) in b {
            if v.is_object() && a.get(k).is_some_and(Value::is_object) {
                if let Some(slot) = a.get_mut(k) {
                    merge(slot, v);
                }
            } else {
                a.insert(k.clone(), v.clone());
            }
        }
    }
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

fn label(role: &str, you: bool, on: bool) -> String {
    match (you, role, on) {
        (_, _, false) => "Turned off".into(),
        (true, "admin", _) => "You, admin".into(),
        (true, _, _) => "You".into(),
        (_, "admin", _) => "Admin".into(),
        _ => "Member".into(),
    }
}

fn fallback_label(mode: &str) -> &'static str {
    if mode == "stop" { "Stop and tell me" } else { "Try the next one" }
}

pub fn answer(op: &str, ask: &Value) -> Answer {
    let area = op.split('.').next().unwrap_or_default();
    if !matches!(area, "team" | "accounts" | "texts" | "push" | "machine") {
        return None;
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(fresh);
    let v = match op {
        "team.me" => st.me.clone(),
        "team.me_set" => {
            merge(&mut st.me, ask);
            if let Some(n) = ask["name"].as_str() {
                st.me["initial"] = json!(n.chars().next().map(String::from).unwrap_or_default());
            }
            st.me.clone()
        }
        "team.get" => st.team.clone(),
        "team.invite" => {
            let email = s(ask, "email");
            if !email.contains('@') || !email.contains('.') {
                return Some(Err("Enter a valid email address.".into()));
            }
            let members = st.team["members"].as_array().cloned().unwrap_or_default();
            if members.iter().any(|m| m["email"] == email) {
                return Some(Err("A member with this email already exists.".into()));
            }
            if st.team["left"].as_i64().unwrap_or(0) <= 0 {
                return Some(Err("All 10 seats are taken.".into()));
            }
            let name = ask["name"].as_str().filter(|n| !n.is_empty()).map_or_else(|| email.split('@').next().unwrap_or_default().to_string(), String::from);
            let mut row = member(&format!("mem_{}", members.len() + 1), &name, &email, "#4a5a7a", "Invited", 0);
            row["state"] = json!("invited");
            row["role"] = json!(ask["role"].as_str().unwrap_or("member"));
            if let Some(list) = st.team["members"].as_array_mut() {
                list.push(row.clone());
            }
            let left = st.team["left"].as_i64().unwrap_or(0) - 1;
            st.team["left"] = json!(left);
            st.team["used"] = json!(st.team["used"].as_i64().unwrap_or(0) + 1);
            json!({"member": row, "left": left})
        }
        "team.member" => {
            let id = s(ask, "member");
            let admins = st.team["members"].as_array().map_or(0, |l| l.iter().filter(|m| m["role"] == "admin" && m["state"] != "off").count());
            let Some(m) = st.team["members"].as_array_mut().and_then(|l| l.iter_mut().find(|m| m["id"] == id)) else {
                return Some(Err("That member is gone.".into()));
            };
            let last = m["role"] == "admin" && admins <= 1;
            if last && (ask["role"] == "member" || ask["on"] == false) {
                return Some(Err("You can't turn off or demote the last admin.".into()));
            }
            if let Some(r) = ask["role"].as_str() {
                m["role"] = json!(r);
            }
            if let Some(on) = ask["on"].as_bool() {
                m["state"] = json!(if on { "active" } else { "off" });
            }
            let lab = label(m["role"].as_str().unwrap_or_default(), m["you"] == true, m["state"] != "off");
            m["label"] = json!(lab);
            json!({"member": m.clone()})
        }
        "team.remove" => {
            let id = s(ask, "member");
            if let Some(l) = st.team["members"].as_array_mut() {
                if l.iter().any(|m| m["id"] == id && m["you"] == true) {
                    return Some(Err("You can't remove the last admin.".into()));
                }
                l.retain(|m| m["id"] != id);
            }
            let left = st.team["left"].as_i64().unwrap_or(0) + 1;
            st.team["left"] = json!(left);
            json!({"left": left})
        }
        "team.leave" => {
            let admins = st.team["members"].as_array().map_or(0, |l| l.iter().filter(|m| m["role"] == "admin" && m["state"] != "off").count());
            let me_admin = st.team["members"].as_array().is_some_and(|l| l.iter().any(|m| m["you"] == true && m["role"] == "admin"));
            if me_admin && admins <= 1 {
                return Some(Err("You're the last admin. Make someone else an admin first.".into()));
            }
            json!({"left": true})
        }
        "team.forget" => json!({"tasks": 0, "memories": 0, "phones": 0, "work_stays": false}),
        "team.features" => {
            if let Some(l) = st.team["features"].as_array_mut() {
                for f in l.iter_mut() {
                    if let Some(on) = ask[f["id"].as_str().unwrap_or_default()].as_bool() {
                        f["on"] = json!(on);
                    }
                }
            }
            json!({"features": st.team["features"]})
        }
        "accounts.list" => st.accounts.clone(),
        "accounts.models" => st.models.clone(),
        "accounts.add_key" => {
            let key = s(ask, "key");
            if key.is_empty() || key.chars().any(|c| c.is_whitespace()) {
                return Some(Err("The key has a space or special character in it. Copy it again.".into()));
            }
            let id = s(ask, "account");
            let chars: Vec<char> = key.chars().collect();
            let hint = format!("{}…{}", chars.iter().take(4).collect::<String>(), chars[chars.len().saturating_sub(4)..].iter().collect::<String>());
            let row = add_account(st, &id, "key", "Your key", Some(&hint));
            json!({"account": row})
        }
        "accounts.signin" => {
            st.flows += 1;
            let id = s(ask, "account");
            if id == "copilot" {
                json!({"flow": format!("f{}", st.flows), "url": "https://github.com/login/device", "code": "WDJB-MJHT", "wait": "auto", "say": "Type this code on the page. This finishes by itself."})
            } else {
                json!({"flow": format!("{id}:{}", st.flows), "url": "https://example.com/sign-in", "code": null, "wait": "paste",
                    "say": "Sign in on the page. It ends on a page that does not load. Copy its address and paste it here."})
            }
        }
        "accounts.signin_finish" => {
            let flow = s(ask, "flow");
            let id = flow.split(':').next().unwrap_or_default().to_string();
            if s(ask, "address").is_empty() {
                return Some(Err("That address is from another sign-in. Start again.".into()));
            }
            json!({"account": add_account(st, &id, "signin", "Signed in", None)})
        }
        "accounts.signin_state" => {
            json!({"state": "done", "account": add_account(st, "copilot", "signin", "Signed in", None)})
        }
        "accounts.signin_cancel" => json!({}),
        "accounts.remove" => {
            let id = s(ask, "account");
            let gone = st.accounts["accounts"].as_array().and_then(|l| l.iter().find(|a| a["id"] == id).cloned());
            if let Some(l) = st.accounts["accounts"].as_array_mut() {
                l.retain(|a| a["id"] != id);
            }
            if let (Some(g), Some(add)) = (gone, st.accounts["add"].as_array_mut())
                && g["own"] != true
            {
                add.insert(0, json!({"id": id, "name": g["name"], "icon": g["icon"], "how": g["how"], "flow": if g["how"] == "key" { "key" } else { "paste" }, "note": null}));
            }
            if let Some(l) = st.models["models"].as_array_mut() {
                l.retain(|m| m["account"] != id);
            }
            json!({})
        }
        "accounts.fallback" => {
            let mode = if ask["mode"] == "stop" { "stop" } else { "next" };
            st.accounts["fallback"] = json!(mode);
            st.accounts["fallback_label"] = json!(fallback_label(mode));
            json!({"fallback": mode, "fallback_label": fallback_label(mode)})
        }
        "accounts.own_get" => {
            if ask["account"] == st.own["id"] {
                st.own.clone()
            } else {
                return Some(Err("Only your own accounts can be changed here.".into()));
            }
        }
        "accounts.own_probe" => {
            let url = s(ask, "url");
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Some(Err("That address did not answer.".into()));
            }
            json!({"models": ["llama-4-70b", "qwen-3-coder"]})
        }
        "accounts.own_save" => {
            let name = s(ask, "name");
            let id = if s(ask, "account").is_empty() { name.to_lowercase().replace(' ', "-") } else { s(ask, "account") };
            st.own = json!({"id": id, "name": name, "url": ask["url"], "kind": ask["kind"], "hint": "sk-…4f2a", "models": ask["models"]});
            let mut row = add_account(st, &id, "key", "Your key", Some("sk-…4f2a"));
            row["name"] = json!(name);
            row["icon"] = json!("own");
            row["own"] = json!(true);
            if let Some(a) = st.accounts["accounts"].as_array_mut().and_then(|l| l.iter_mut().find(|a| a["id"] == id)) {
                *a = row.clone();
            }
            json!({"account": row})
        }
        "accounts.default" => {
            let (account, model) = (s(ask, "account"), s(ask, "model"));
            if let Some(l) = st.models["models"].as_array_mut() {
                for m in l.iter_mut() {
                    m["default"] = json!(m["account"] == account && m["model"] == model);
                }
            }
            if let Some(l) = st.accounts["accounts"].as_array_mut() {
                for a in l.iter_mut() {
                    a["default"] = json!(a["id"] == account);
                }
            }
            if let Some(e) = ask["effort"].as_str() {
                st.models["effort"] = json!(e);
            }
            st.models.clone()
        }
        "texts.get" => st.texts.clone(),
        "texts.telegram_on" => {
            set_bridge(st, "telegram", true);
            json!({"bot": "aurora_vouy_bot", "code": null})
        }
        "texts.telegram_off" => {
            set_bridge(st, "telegram", false);
            json!({})
        }
        "texts.email_on" => {
            return Some(Err("Vouy can email you from the app on a Mac, but it can't take tasks by email yet.".into()));
        }
        "texts.imessage_on" => {
            return Some(Err("iMessage works only in the Vouy app on a Mac. This server can't use it.".into()));
        }
        "texts.pair" => json!({"code": "118204"}),
        "texts.senders_clear" => json!({}),
        "texts.may" => {
            merge(&mut st.texts["may"], ask);
            let lab = match st.texts["may"]["commands"].as_str() {
                Some("never") => "Never",
                Some("always") => "Always",
                _ => "After a yes",
            };
            st.texts["may"]["commands_label"] = json!(lab);
            st.texts["may"].clone()
        }
        "texts.use" => {
            st.texts["project"] = ask["project"].clone();
            json!({"project": ask["project"]})
        }
        "push.get" | "push.register" => st.push.clone(),
        "push.set" => {
            merge(&mut st.push["alerts"], &ask["alerts"]);
            st.push.clone()
        }
        "push.test" => json!({"sent": true}),
        "push.forget" | "push.activity" => json!({}),
        "machine.info" => {
            json!({"name": "Office Mac mini", "address": "office.example.com:7332", "version": "0.1.51", "server": "0.1.51", "engine": "0.1.51",
            "latest": "0.1.52", "update_ready": true, "can_update": true, "how": null,
            "devices": st.devices["items"].as_array().map_or(0, Vec::len), "online": 2, "admin": true, "now": NOW})
        }
        "machine.devices" => st.devices.clone(),
        "machine.remove" => {
            let id = s(ask, "device");
            let name = st.devices["items"].as_array().and_then(|l| l.iter().find(|d| d["id"] == id)).map(|d| s(d, "name")).unwrap_or_default();
            if let Some(l) = st.devices["items"].as_array_mut() {
                l.retain(|d| d["id"] != id);
            }
            json!({"removed": name})
        }
        "machine.ping" => json!({"at": NOW * 1000}),
        "machine.leave" => json!({"left": true, "key": true, "push": true}),
        "machine.update" => json!({"from": "0.1.51", "to": "0.1.52", "status": "upgraded"}),
        _ => return None,
    };
    Some(Ok(v))
}

fn set_bridge(st: &mut State, id: &str, on: bool) {
    if let Some(b) = st.texts["bridges"].as_array_mut().and_then(|l| l.iter_mut().find(|b| b["id"] == id)) {
        b["on"] = json!(on);
    }
}

fn add_account(st: &mut State, id: &str, how: &str, status: &str, hint: Option<&str>) -> Value {
    let offer = st.accounts["add"].as_array().and_then(|l| l.iter().find(|a| a["id"] == id).cloned());
    let have = st.accounts["accounts"].as_array().and_then(|l| l.iter().find(|a| a["id"] == id).cloned());
    let base = have.or(offer).unwrap_or_else(|| json!({"id": id, "name": id, "icon": "own"}));
    let mut row = acct(id, base["name"].as_str().unwrap_or(id), base["icon"].as_str().unwrap_or("own"), how, status, hint, &[]);
    row["default"] = json!(base["default"] == true);
    if let Some(l) = st.accounts["add"].as_array_mut() {
        l.retain(|a| a["id"] != id || id.is_empty());
    }
    if let Some(l) = st.accounts["accounts"].as_array_mut() {
        match l.iter_mut().find(|a| a["id"] == id) {
            Some(a) => *a = row.clone(),
            None => l.push(row.clone()),
        }
    }
    row
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_with_odd_letters_is_kept() {
        let got = super::answer("accounts.add_key", &serde_json::json!({"account": "anthropic", "key": "aéééé-b"}));
        assert!(matches!(got, Some(Ok(_))));
    }
}
