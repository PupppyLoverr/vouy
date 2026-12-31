use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::accounts::curl_json;
use super::accounts_store::{now, read_json, save_json, vouy};
use super::{Answer, Live, Place, helper, unknown};

const CHANGES: &[&str] = &["telegram_on", "telegram_off", "pair", "senders_clear", "may", "use", "imessage_on", "email_on"];
const CODE_LIFE: u64 = 30 * 60;
const MAX_SENDERS: usize = 20;
const IMESSAGE: &str = "iMessage works only in the Vouy app on a Mac. This server can't use it.";
const EMAIL: &str = "Vouy can email you from the app on a Mac, but it can't take tasks by email yet.";

pub fn api_base() -> String {
    crate::env("VOUY_TELEGRAM_API").filter(|u| u.starts_with("http")).unwrap_or_else(|| "https://api.telegram.org".into()).trim_end_matches('/').to_string()
}

pub fn file(home: &Path) -> PathBuf {
    vouy(home).join("telegram.json")
}

pub fn load(home: &Path) -> Value {
    let v = read_json(&file(home));
    if v.is_object() { v } else { json!({}) }
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    if !CHANGES.contains(&verb) && verb != "get" {
        return Err(unknown());
    }
    if CHANGES.contains(&verb) && !at.admin() {
        return Err("Only an admin can change this.".into());
    }
    let mut answer = helper(at, &format!("texts.{verb}"), ask).await?;
    if !at.admin() {
        for_member(&mut answer);
    }
    if CHANGES.contains(&verb) {
        at.tell_all("texts");
    }
    Ok(answer)
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    let home = &at.home;
    match verb {
        "get" => Ok(get(home, &at.work)),
        "telegram_on" => telegram_on(home, ask["token"].as_str()),
        "telegram_off" => edit(home, |c| {
            c["enabled"] = json!(false);
            Ok(json!({}))
        }),
        "pair" => edit(home, |c| {
            if c["senders"].as_array().is_some_and(|s| s.len() >= MAX_SENDERS) {
                return Err("The bot already has 20 people. Clear them first.".into());
            }
            Ok(json!({"code": new_code(c)}))
        }),
        "senders_clear" => edit(home, |c| {
            c["senders"] = json!([]);
            c["owner"] = json!("");
            Ok(json!({}))
        }),
        "may" => edit(home, |c| {
            if let Some(b) = ask["any_model"].as_bool() {
                c["all_models"] = json!(b);
            }
            if let Some(b) = ask["files"].as_bool() {
                c["files"] = json!(b);
            }
            if let Some(m) = ask["commands"].as_str() {
                if !matches!(m, "never" | "checked" | "always") {
                    return Err("Pick never, after a yes, or always.".into());
                }
                c["commands"] = json!(m);
            }
            sync(c);
            Ok(may(c))
        }),
        "use" => {
            let p = ask["project"].as_str().unwrap_or_default().to_string();
            if !projects(&at.work).contains(&p) {
                return Err("That project is not on this server.".into());
            }
            edit(home, |c| {
                c["project"] = json!(p);
                Ok(json!({"project": p}))
            })
        }
        "paired" => paired(home, ask),
        "bot_error" => edit(home, |c| {
            c["error"] = ask["error"].as_str().map_or(Value::Null, |e| json!(e.chars().take(200).collect::<String>()));
            Ok(json!({}))
        }),
        "imessage_on" => Err(IMESSAGE.into()),
        "email_on" => Err(EMAIL.into()),
        _ => Err(unknown()),
    }
}

fn guard(home: &Path) -> Result<std::fs::File, String> {
    std::fs::create_dir_all(vouy(home)).map_err(|e| e.to_string())?;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(vouy(home).join("telegram-phone.lock")).map_err(|e| e.to_string())?;
    f.lock().map_err(|e| e.to_string())?;
    Ok(f)
}

fn edit(home: &Path, f: impl FnOnce(&mut Value) -> Answer) -> Answer {
    let _one = guard(home)?;
    let mut c = load(home);
    let out = f(&mut c)?;
    std::fs::create_dir_all(vouy(home)).map_err(|e| e.to_string())?;
    save_json(&file(home), &c, true)?;
    Ok(out)
}

fn new_code(c: &mut Value) -> String {
    let mut raw = [0u8; 4];
    let _ = getrandom::fill(&mut raw);
    let code = format!("{:06}", u32::from_le_bytes(raw) % 1_000_000);
    c["code"] = json!(code);
    c["code_at"] = json!(now());
    code
}

pub fn commands(c: &Value) -> &str {
    match c["commands"].as_str() {
        Some(m @ ("never" | "checked" | "always")) => m,
        _ if c["allow_all"] == true => "always",
        _ => "never",
    }
}

pub fn files(c: &Value) -> bool {
    c["files"].as_bool().unwrap_or(true)
}

fn sync(c: &mut Value) {
    c["allow_all"] = json!(files(c) && commands(c) == "always");
}

fn may(c: &Value) -> Value {
    let label = match commands(c) {
        "always" => "Always",
        "checked" => "After a yes",
        _ => "Never",
    };
    json!({"any_model": c["all_models"].as_bool().unwrap_or(true), "files": files(c), "commands": commands(c), "commands_label": label})
}

pub fn projects(work: &Path) -> Vec<String> {
    crate::folders(work)["folders"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).take(500).collect()
}

pub fn senders(c: &Value) -> Vec<i64> {
    let mut ids: Vec<i64> = c["senders"].as_array().into_iter().flatten().filter_map(|s| s["id"].as_i64()).collect();
    let owner = c["owner"].as_str().and_then(|o| o.trim().parse().ok()).or_else(|| c["owner"].as_i64());
    if let Some(o) = owner.filter(|o| *o > 0 && !ids.contains(o)) {
        ids.push(o);
    }
    ids
}

pub fn live_code(c: &Value) -> Option<String> {
    c["code"].as_str().filter(|_| c["code_at"].as_u64().is_some_and(|t| now() < t + CODE_LIFE)).map(str::to_string)
}

fn get(home: &Path, work: &Path) -> Value {
    let c = load(home);
    let token = c["token"].as_str().is_some_and(|t| t.contains(':'));
    let on = token && c["enabled"] == true;
    let count = senders(&c).len();
    let sub = match (on, count) {
        (false, _) if token => "Turned off".to_string(),
        (false, _) => "Talk to Vouy from Telegram".to_string(),
        (true, 0) => "Waiting for you to pair".to_string(),
        (true, 1) => "Only you can use the bot".to_string(),
        (true, n) => format!("{n} people can use the bot"),
    };
    let list = projects(work);
    let project = c["project"].as_str().filter(|p| list.iter().any(|l| l == p)).map(str::to_string).or_else(|| list.first().cloned());
    json!({
        "bridges": [
            {"id": "telegram", "name": "Telegram", "on": on, "ready": true, "sub": sub, "why": null, "bot": c["bot"], "senders": count,
             "code": if on { live_code(&c) } else { None }, "error": if on { c["error"].clone() } else { Value::Null }},
            {"id": "imessage", "name": "iMessage", "on": false, "ready": false, "sub": "Needs a Mac that stays on", "why": IMESSAGE, "bot": null, "senders": 0, "code": null, "error": null},
            {"id": "email", "name": "Email", "on": false, "ready": false, "sub": "Needs the Vouy app on a Mac", "why": EMAIL, "bot": null, "senders": 0, "code": null, "error": null},
        ],
        "may": may(&c), "projects": list, "project": project,
    })
}

fn for_member(v: &mut Value) {
    for b in v["bridges"].as_array_mut().into_iter().flatten() {
        b["code"] = Value::Null;
    }
}

pub fn clean_token(t: &str) -> Result<String, String> {
    let t = t.trim();
    let ok = t.len() < 200 && t.contains(':') && t.bytes().all(|c| c.is_ascii_alphanumeric() || b":-_".contains(&c));
    if ok { Ok(t.to_string()) } else { Err("That does not look like a bot token. Copy it again from @BotFather.".into()) }
}

pub fn call(token: &str, method: &str, body: &Value, seconds: u32) -> Result<Value, String> {
    let url = format!("{}/bot{token}/{method}", api_base());
    let (code, v) = curl_json(&url, &["Content-Type: application/json".into()], Some(&body.to_string()), seconds)?;
    if code == 401 || code == 404 {
        return Err("Telegram turned down the token.".into());
    }
    if v["ok"] != true {
        return Err(format!("Telegram said no: {}.", v["description"].as_str().unwrap_or("no reason given").trim_end_matches('.').chars().take(150).collect::<String>()));
    }
    Ok(v["result"].clone())
}

fn telegram_on(home: &Path, given: Option<&str>) -> Answer {
    let c = load(home);
    let token = match given.filter(|t| !t.trim().is_empty()) {
        Some(t) => clean_token(t)?,
        None => c["token"].as_str().map(str::to_string).filter(|t| t.contains(':')).ok_or("Paste the bot token first.")?,
    };
    let me = call(&token, "getMe", &json!({}), 15).map_err(|e| if e.starts_with("Telegram turned down") { "Telegram turned down this token. Copy it again from @BotFather.".to_string() } else { e })?;
    let _one = guard(home)?;
    let mut c = load(home);
    let bot = me["username"].as_str().unwrap_or_default().to_string();
    if c["token"].as_str() != Some(token.as_str()) {
        c["senders"] = json!([]);
        c["owner"] = json!("");
    }
    c["token"] = json!(token);
    c["bot"] = json!(bot);
    c["enabled"] = json!(true);
    c["error"] = Value::Null;
    if c["models"].is_null() {
        c["models"] = json!("");
    }
    if c["all_models"].is_null() {
        c["all_models"] = json!(true);
    }
    sync(&mut c);
    let code = if senders(&c).is_empty() { Some(live_code(&c).unwrap_or_else(|| new_code(&mut c))) } else { None };
    std::fs::create_dir_all(vouy(home)).map_err(|e| e.to_string())?;
    save_json(&file(home), &c, true)?;
    Ok(json!({"bot": bot, "code": code}))
}

fn paired(home: &Path, ask: &Value) -> Answer {
    edit(home, |c| {
        let id = ask["id"].as_i64().filter(|i| *i > 0).ok_or("bad sender")?;
        if live_code(c).as_deref() != ask["code"].as_str() {
            return Err("That code is old.".into());
        }
        let name: String = ask["name"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(60).collect();
        if !c["senders"].is_array() {
            c["senders"] = json!([]);
        }
        if !senders(c).contains(&id)
            && let Some(list) = c["senders"].as_array_mut()
        {
            list.push(json!({"id": id, "name": name}));
        }
        if c["owner"].as_str().is_none_or(str::is_empty) {
            c["owner"] = json!(id.to_string());
        }
        if let Some(o) = c.as_object_mut() {
            o.remove("code");
            o.remove("code_at");
        }
        Ok(json!({}))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> Place {
        let d = std::env::temp_dir().join(format!("vouy-texts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home/.vouy")).unwrap();
        std::fs::create_dir_all(d.join("work/aurora")).unwrap();
        std::fs::create_dir_all(d.join("work/site")).unwrap();
        Place { home: d.join("home"), work: d.join("work") }
    }

    #[test]
    fn keeps_the_desktop_fields_and_pairs_once() {
        let p = place("pair");
        std::fs::write(file(&p.home), r#"{"token":"1:abc","owner":"","models":"","allow_all":false,"all_models":true,"enabled":true,"extra":7}"#).unwrap();
        let code = answer(&p, "pair", &json!({})).unwrap()["code"].as_str().unwrap().to_string();
        assert_eq!(code.len(), 6);
        let mut seen = get(&p.home, &p.work);
        assert_eq!(seen["bridges"][0]["code"], json!(code));
        for_member(&mut seen);
        assert!(seen["bridges"][0]["code"].is_null() && !seen.to_string().contains(&code));
        assert!(answer(&p, "paired", &json!({"id": 45, "name": "Noor", "code": "000000x"})).is_err());
        answer(&p, "paired", &json!({"id": 45, "name": "Noor", "code": code})).unwrap();
        assert!(answer(&p, "paired", &json!({"id": 46, "code": code})).is_err());
        let c = load(&p.home);
        assert_eq!(c["owner"], "45");
        assert_eq!(c["extra"], 7);
        let g = answer(&p, "get", &json!({})).unwrap();
        assert_eq!(g["bridges"][0]["sub"], "Only you can use the bot");
        assert!(!g.to_string().contains("1:abc"));
        assert_eq!(g["projects"], json!(["aurora", "site"]));
    }

    #[test]
    fn what_texts_may_do() {
        let p = place("may");
        let m = answer(&p, "may", &json!({"commands": "always"})).unwrap();
        assert_eq!(m["commands_label"], "Always");
        assert_eq!(load(&p.home)["allow_all"], true);
        answer(&p, "may", &json!({"files": false})).unwrap();
        assert_eq!(load(&p.home)["allow_all"], false);
        assert!(answer(&p, "may", &json!({"commands": "sometimes"})).is_err());
        assert!(answer(&p, "use", &json!({"project": "../etc"})).is_err());
        assert_eq!(answer(&p, "use", &json!({"project": "site"})).unwrap()["project"], "site");
        assert!(answer(&p, "imessage_on", &json!({})).unwrap_err().contains("Mac"));
        assert!(clean_token("abc def").is_err());
    }
}
