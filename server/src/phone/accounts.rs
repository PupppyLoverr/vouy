use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::accounts_store::{self as store, obj, vouy};
use super::{Answer, Live, Place, helper, unknown};

pub const CHAT: &str = "openai-chat-completions";
pub const MESSAGES: &str = "anthropic-messages";
pub const RESPONSES: &str = "openai-responses";
const EFFORTS: [&str; 8] = ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"];
const LABELS: [&str; 8] = ["None", "Minimal", "Low", "Medium", "High", "Extra", "Max", "Ultra"];
const MAX_PROVIDERS: usize = 32;
const MAX_MODELS: usize = 256;
const ROWS: usize = 500;

pub struct Known {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub how: &'static str,
    pub flow: &'static str,
    pub url: &'static str,
    pub protocol: &'static str,
    pub model: &'static str,
    pub note: Option<&'static str>,
}

const fn known(id: &'static str, name: &'static str, icon: &'static str, how: &'static str, flow: &'static str, url: &'static str, protocol: &'static str, model: &'static str, note: Option<&'static str>) -> Known {
    Known { id, name, icon, how, flow, url, protocol, model, note }
}

pub const KNOWN: [Known; 11] = [
    known("anthropic", "Claude", "claude", "key", "key", "https://api.anthropic.com/v1", MESSAGES, "claude-sonnet-5-6", None),
    known("codex", "ChatGPT", "chatgpt", "signin", "paste", "", "", "", None),
    known("gemini", "Gemini", "gemini", "key", "key", "https://generativelanguage.googleapis.com/v1beta/openai", CHAT, "gemini-3.8-flash", None),
    known("google", "Google", "gemini", "signin", "paste", "", "", "", Some("Your Google AI plan")),
    known("grok", "Grok", "grok", "signin", "paste", "", "", "", None),
    known("copilot", "Copilot", "copilot", "signin", "code", "https://api.githubcopilot.com", CHAT, "auto", None),
    known("openrouter", "OpenRouter", "openrouter", "signin", "paste", "https://openrouter.ai/api/v1", CHAT, "openrouter/auto", Some("Or paste a key")),
    known("openai", "OpenAI", "chatgpt", "key", "key", "https://api.openai.com/v1", RESPONSES, "", Some("A key from platform.openai.com")),
    known("deepseek", "DeepSeek", "own", "key", "key", "https://api.deepseek.com/v1", CHAT, "deepseek-flash", None),
    known("ollama", "Ollama", "ollama", "local", "local", "http://localhost:11434/v1", CHAT, "", Some("Models on this server")),
    known("", "Your own", "own", "key", "key", "", "", "", Some("Any address")),
];

const SIGNED: [(&str, &str); 3] = [("codex", "chatgpt-auth.json"), ("grok", "grok-auth.json"), ("google", "google-auth.json")];

pub const CHANGES: &[&str] = &["add_key", "remove", "fallback", "own_save", "own_probe", "default", "signin", "signin_finish", "signin_cancel"];
const LIVE: &[&str] = &["signin", "signin_finish", "signin_state", "signin_cancel"];
const OPEN: &[&str] = &["list", "models", "own_get"];

pub fn find(id: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.id == id && !id.is_empty())
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    if CHANGES.contains(&verb) && !at.admin() {
        return Err("Only an admin can change AI accounts.".into());
    }
    if LIVE.contains(&verb) {
        return super::accounts_signin::live(at, verb, ask).await;
    }
    if !CHANGES.contains(&verb) && !OPEN.contains(&verb) {
        return Err(unknown());
    }
    let answer = helper(at, &format!("accounts.{verb}"), &context(at, ask)).await?;
    if CHANGES.contains(&verb) && verb != "own_probe" {
        at.tell("accounts");
    }
    Ok(answer)
}

pub fn context(at: &Live, ask: &Value) -> Value {
    let mut ask = ask.clone();
    ask["_engine"] = json!(at.server.config.engine);
    ask["_admin"] = json!(at.server.org.effective_provider_env().into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, _)| k).collect::<Vec<_>>());
    ask["_machine"] = json!(machine());
    ask
}

pub fn machine() -> String {
    crate::env("VOUY_NAME")
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()))
        .unwrap_or_else(|| "this server".into())
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    let home = &at.home;
    let ctx = Ctx {
        admin: ask["_admin"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
        machine: ask["_machine"].as_str().unwrap_or("this server").to_string(),
    };
    let id = ask["account"].as_str().unwrap_or_default();
    let _one = if matches!(verb, "own_probe" | "models" | "own_get" | "row") { None } else { Some(store::lock(home)?) };
    match verb {
        "list" => list(home, &ctx),
        "row" => row_of(home, &ctx, id),
        "add_key" => add_key(home, &ctx, id, ask["key"].as_str().unwrap_or_default()),
        "save_signin" => save_signin(home, &ctx, id, ask["key"].as_str().unwrap_or_default()),
        "remove" => remove(home, &ctx, id, ask["_engine"].as_str().unwrap_or("vouy")),
        "fallback" => set_fallback(home, ask["mode"].as_str().unwrap_or_default()),
        "own_get" => own_get(home, id),
        "own_probe" => own_probe(home, ask),
        "own_save" => own_save(home, &ctx, ask),
        "models" => models(home, &ctx),
        "default" => set_default(home, &ctx, ask),
        _ => Err(unknown()),
    }
}

pub struct Ctx {
    pub admin: Vec<String>,
    pub machine: String,
}

fn phone_prefs(home: &Path) -> Value {
    let v = store::read_json(&vouy(home).join("phone.json"));
    if v.is_object() { v } else { json!({}) }
}

fn save_phone_prefs(home: &Path, v: &Value) -> Result<(), String> {
    store::save_json(&vouy(home).join("phone.json"), v, false)
}

fn fallback(home: &Path) -> &'static str {
    if phone_prefs(home)["fallback"] == "stop" { "stop" } else { "next" }
}

fn fallback_json(mode: &str) -> Value {
    json!({"fallback": mode, "fallback_label": if mode == "stop" { "Stop and tell me" } else { "Try the next one" }})
}

fn set_fallback(home: &Path, mode: &str) -> Answer {
    if !matches!(mode, "next" | "stop") {
        return Err("Pick next or stop.".into());
    }
    let mut p = phone_prefs(home);
    p["fallback"] = json!(mode);
    save_phone_prefs(home, &p)?;
    Ok(fallback_json(mode))
}

fn label(home: &Path, id: &str) -> String {
    match find(id) {
        Some(k) => k.name.to_string(),
        None => phone_prefs(home)["labels"][id].as_str().map(str::to_string).unwrap_or_else(|| id.replace(['-', '_'], " ")),
    }
}

fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split(['/', '?']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default().to_string()
}

fn is_local(url: &str) -> bool {
    let host = host_of(url);
    let name = host.rsplit_once(':').map_or(host.as_str(), |(h, _)| h);
    matches!(name, "localhost" | "127.0.0.1" | "[::1]" | "0.0.0.0")
}

fn answers(url: &str) -> bool {
    let host = host_of(url);
    let with_port = if host.contains(':') && !host.ends_with(']') { host } else { format!("{host}:{}", if url.starts_with("https") { 443 } else { 80 }) };
    let addr = with_port.replace("localhost", "127.0.0.1");
    std::net::ToSocketAddrs::to_socket_addrs(&addr).ok().and_then(|mut a| a.next()).is_some_and(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_millis(300)).is_ok())
}

fn helper_name(auth: &Value) -> Option<&str> {
    auth["command"].get(1).and_then(Value::as_str)
}

fn row(home: &Path, ctx: &Ctx, s: &Value, keys: &Map<String, Value>, id: &str) -> Option<Value> {
    let k = find(id);
    let default = s["provider"].as_str() == Some(id);
    if let Some((_, file)) = SIGNED.iter().find(|(n, _)| *n == id) {
        let signed = vouy(home).join(file).is_file();
        if !signed && !default {
            return None;
        }
        return Some(json!({
            "id": id, "name": label(home, id), "icon": k.map_or("own", |k| k.icon), "how": "signin",
            "status": if signed { "Signed in" } else { "Signed out" }, "works": signed, "hint": null, "default": default,
            "own": false, "admin": false, "models": s["models"][id].as_str().into_iter().collect::<Vec<_>>(),
        }));
    }
    let p = s["providers"].get(id)?;
    let url = p["base_url"].as_str().unwrap_or_default();
    let own = k.is_none_or(|k| !k.url.is_empty() && host_of(k.url) != host_of(url));
    let auth = &p["auth"];
    let saved = keys.get(id).and_then(Value::as_str).filter(|k| !k.trim().is_empty());
    let env = auth["env"].as_str().unwrap_or_default();
    let (how, status, works, hint) = match (auth["type"].as_str().unwrap_or("none"), helper_name(auth)) {
        ("none", _) if is_local(url) => {
            let up = answers(url);
            ("local", if up { format!("On {}", ctx.machine) } else { "Not reachable".into() }, up, None)
        }
        ("none", _) => ("local", host_of(url), true, None),
        ("bearer", _) if ctx.admin.iter().any(|a| a == env) => ("admin", "From your admin".into(), true, None),
        ("bearer", _) if crate::env(env).is_some() => ("admin", "Set on the server".into(), true, None),
        ("command", Some("copilot-token")) => ("signin", if saved.is_some() { "Signed in" } else { "Signed out" }.into(), saved.is_some(), None),
        ("command", Some("provider-key")) | ("bearer", _) => match saved {
            Some(key) if key == "signed-in" => ("signin", "Signed in".into(), true, None),
            Some(key) => ("key", "Your key".into(), true, Some(store::hint(key))),
            None => ("key", "Key missing".into(), false, None),
        },
        _ => ("key", "Set on the server".into(), true, None),
    };
    Some(json!({
        "id": id, "name": label(home, id), "icon": if own { "own" } else { k.map_or("own", |k| k.icon) }, "how": how,
        "status": status, "works": works, "hint": hint, "default": default, "own": own, "admin": how == "admin",
        "models": model_ids(s, id).into_iter().take(ROWS).collect::<Vec<_>>(),
    }))
}

fn model_ids(s: &Value, id: &str) -> Vec<String> {
    let p = &s["providers"][id];
    let mut ids: Vec<String> = p["model_metadata"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    if let Some(m) = s["models"][id].as_str().filter(|m| !m.is_empty())
        && !ids.iter().any(|x| x == m)
    {
        ids.insert(0, m.to_string());
    }
    ids
}

fn rows(home: &Path, ctx: &Ctx, s: &Value) -> Vec<Value> {
    let keys = store::keys(home);
    let mut names: Vec<String> = SIGNED.iter().map(|(n, _)| n.to_string()).collect();
    for n in s["providers"].as_object().into_iter().flatten().map(|(n, _)| n.clone()) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    names.iter().filter_map(|n| row(home, ctx, s, &keys, n)).collect()
}

fn ensure_default(home: &Path, ctx: &Ctx, s: &mut Value) -> Result<(), String> {
    if fallback(home) == "stop" {
        return Ok(());
    }
    let all = rows(home, ctx, s);
    let chosen = s["provider"].as_str().unwrap_or_default().to_string();
    let fine = all.iter().any(|r| r["id"] == chosen.as_str() && r["works"] == true);
    if fine || (chosen.is_empty() && all.is_empty()) {
        return Ok(());
    }
    let Some(next) = all.iter().find(|r| r["works"] == true && r["id"] != chosen.as_str()) else { return Ok(()) };
    let id = next["id"].as_str().unwrap_or_default().to_string();
    let model = next["models"][0].as_str().unwrap_or_default().to_string();
    s["provider"] = json!(id);
    if model.is_empty() {
        if let Some(root) = s.as_object_mut() {
            root.remove("model");
        }
    } else {
        s["model"] = json!(model);
    }
    store::save_settings(home, s)
}

fn list(home: &Path, ctx: &Ctx) -> Answer {
    let mut s = store::settings(home)?;
    ensure_default(home, ctx, &mut s)?;
    let accounts = rows(home, ctx, &s);
    let add: Vec<Value> = KNOWN.iter()
        .filter(|k| !accounts.iter().any(|a| a["id"] == k.id && a["works"] == true))
        .map(|k| json!({"id": k.id, "name": k.name, "icon": k.icon, "how": k.how, "flow": k.flow, "note": k.note}))
        .collect();
    let mut out = json!({"accounts": accounts, "add": add, "machine": ctx.machine});
    for (k, v) in fallback_json(fallback(home)).as_object().into_iter().flatten() {
        out[k] = v.clone();
    }
    Ok(out)
}

fn row_of(home: &Path, ctx: &Ctx, id: &str) -> Answer {
    let s = store::settings(home)?;
    row(home, ctx, &s, &store::keys(home), id).map(|r| json!({"account": r})).ok_or_else(|| "That account is not set up.".into())
}

pub fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "vouy-server".into())
}

fn key_auth(id: &str) -> Value {
    json!({"type": "command", "command": [exe(), "provider-key", id]})
}

pub fn levels(protocol: &str, id: &str) -> Value {
    let lower = id.to_ascii_lowercase();
    if protocol == MESSAGES || lower.contains("claude") {
        let version: Vec<u32> = lower.rsplit_once("claude-").map(|(_, t)| t).unwrap_or_default().split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).filter(|n| *n < 100).take(2).collect();
        let v = (version.first().copied().unwrap_or(0), version.get(1).copied().unwrap_or(0));
        let names: &[&str] = if v >= (4, 7) { &["low", "medium", "high", "xhigh", "max"] } else if v >= (4, 6) { &["low", "medium", "high", "max"] } else { &[] };
        return names.iter().map(|l| (l.to_string(), json!({"thinking": {"type": "adaptive", "display": "summarized"}, "output_config": {"effort": l}}))).collect::<Map<_, _>>().into();
    }
    if protocol == RESPONSES {
        return ["low", "medium", "high"].iter().map(|l| (l.to_string(), json!({"reasoning": {"effort": l}}))).collect::<Map<_, _>>().into();
    }
    json!({})
}

fn meta(protocol: &str, model: &str) -> Value {
    let mut m = json!({"context_window": 128000, "max_output_tokens": 16384, "supports_tool_use": true, "supports_vision": true});
    let efforts = levels(protocol, model);
    if efforts.as_object().is_some_and(|e| !e.is_empty()) {
        m["reasoning_efforts"] = efforts;
    }
    m
}

pub fn entry(k: &Known, auth: Value) -> Value {
    let mut metadata = Map::new();
    if !k.model.is_empty() {
        metadata.insert(k.model.into(), meta(k.protocol, k.model));
    }
    let mut e = json!({
        "protocol": k.protocol, "base_url": k.url, "auth": auth, "fetch_models": true,
        "model_defaults": {"context_window": 128000, "max_output_tokens": 16384, "supports_tool_use": true, "supports_vision": true},
        "model_metadata": metadata,
    });
    if k.protocol == CHAT {
        e["tool_choice_mode"] = json!("send");
    }
    e
}

fn room(s: &Value, id: &str) -> Result<(), String> {
    let full = s["providers"].as_object().is_some_and(|p| p.len() >= MAX_PROVIDERS && !p.contains_key(id));
    if full { Err("Vouy keeps up to 32 accounts. Remove one first.".into()) } else { Ok(()) }
}

fn adopt(s: &mut Value, id: &str, model: &str) {
    if s["provider"].as_str().is_none_or(str::is_empty) {
        s["provider"] = json!(id);
        if !model.is_empty() {
            s["model"] = json!(model);
        }
    }
    if !model.is_empty() && s["models"][id].as_str().is_none_or(str::is_empty) {
        obj(s, "models").insert(id.into(), json!(model));
    }
}

fn add_key(home: &Path, ctx: &Ctx, id: &str, key: &str) -> Answer {
    store::check_key(key)?;
    if SIGNED.iter().any(|(n, _)| *n == id) || id == "copilot" {
        return Err("This account signs in with the browser.".into());
    }
    let mut s = store::settings(home)?;
    let k = find(id);
    if s["providers"].get(id).is_none() {
        let k = k.filter(|k| k.how != "local").ok_or("That account is not set up.")?;
        room(&s, id)?;
        obj(&mut s, "providers").insert(id.into(), entry(k, key_auth(id)));
    }
    let auth = &s["providers"][id]["auth"];
    if auth["type"] == "bearer" && ctx.admin.iter().any(|a| auth["env"] == a.as_str()) {
        return Err("Your organization admin set this key. Ask them to change it.".into());
    }
    s["providers"][id]["auth"] = key_auth(id);
    adopt(&mut s, id, k.map_or("", |k| k.model));
    store::put_key(home, id, Some(key))?;
    store::save_settings(home, &s)?;
    row_of(home, ctx, id)
}

fn save_signin(home: &Path, ctx: &Ctx, id: &str, key: &str) -> Answer {
    store::check_key(key)?;
    let k = find(id).ok_or("That account is not set up.")?;
    let mut s = store::settings(home)?;
    room(&s, id)?;
    let auth = if id == "copilot" { json!({"type": "command", "command": [exe(), "copilot-token"]}) } else { key_auth(id) };
    let mut e = s["providers"].get(id).cloned().filter(|_| id != "copilot").unwrap_or_else(|| entry(k, auth.clone()));
    e["auth"] = auth;
    if id == "copilot" {
        e["model_metadata"]["auto"] = json!({"context_window": 128000, "max_output_tokens": 16384, "supports_tool_use": true, "supports_vision": true, "reasoning_efforts": {}});
        let _ = std::fs::remove_file(vouy(home).join("copilot-token.json"));
    }
    obj(&mut s, "providers").insert(id.into(), e);
    adopt(&mut s, id, k.model);
    store::put_key(home, id, Some(key))?;
    store::save_settings(home, &s)?;
    row_of(home, ctx, id)
}

fn logout(engine: &str, id: &str) -> Result<(), String> {
    let out = std::process::Command::new(engine).args(["logout", id]).stdin(std::process::Stdio::null()).output().map_err(|_| "The engine could not be started.".to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    Err(said.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("Signing out did not work.").chars().take(200).collect())
}

fn remove(home: &Path, ctx: &Ctx, id: &str, engine: &str) -> Answer {
    let mut s = store::settings(home)?;
    let auth = s["providers"][id]["auth"].clone();
    if auth["type"] == "bearer" && auth["env"].as_str().is_some_and(|e| ctx.admin.iter().any(|a| a == e) || crate::env(e).is_some()) {
        return Err("Your organization admin set this key. Ask them to change it.".into());
    }
    if let Some((_, file)) = SIGNED.iter().find(|(n, _)| *n == id) {
        if vouy(home).join(file).is_file() {
            logout(engine, id)?;
        }
    } else if s["providers"].get(id).is_none() {
        return Err("That account is not set up.".into());
    }
    obj(&mut s, "providers").remove(id);
    obj(&mut s, "models").remove(id);
    if s["provider"].as_str() == Some(id)
        && let Some(root) = s.as_object_mut()
    {
        root.remove("provider");
        root.remove("model");
    }
    let mut p = phone_prefs(home);
    if let Some(labels) = p["labels"].as_object_mut()
        && labels.remove(id).is_some()
    {
        save_phone_prefs(home, &p)?;
    }
    if id == "copilot" {
        let _ = std::fs::remove_file(vouy(home).join("copilot-token.json"));
    }
    store::save_settings(home, &s)?;
    store::put_key(home, id, None)?;
    ensure_default(home, ctx, &mut s)?;
    Ok(json!({}))
}

fn kind_protocol(kind: &str) -> Result<&'static str, String> {
    match kind {
        "openai" | "" => Ok(CHAT),
        "anthropic" => Ok(MESSAGES),
        "responses" => Ok(RESPONSES),
        _ => Err("Pick OpenAI, Anthropic or Responses.".into()),
    }
}

fn protocol_kind(protocol: &str) -> &'static str {
    match protocol {
        MESSAGES => "anthropic",
        RESPONSES => "responses",
        _ => "openai",
    }
}

pub fn clean_url(url: &str, protocol: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("The address must start with http:// or https://".into());
    }
    let url = ["/chat/completions", "/responses", "/messages", "/models"].iter().find_map(|end| url.strip_suffix(end)).unwrap_or(url).trim_end_matches('/');
    let plain = url.len() <= 2048 && url.bytes().all(|b| b.is_ascii_graphic() && !b"\\\"'<>`{}|^".contains(&b));
    let host = host_of(url);
    if !plain || host.is_empty() || host.starts_with('-') {
        return Err("That address is not valid.".into());
    }
    let path = url.splitn(4, '/').nth(3).unwrap_or_default();
    let versioned = path.rsplit('/').next().and_then(|l| l.strip_prefix('v')).is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
    Ok(if protocol == MESSAGES && !versioned { format!("{url}/v1") } else { url.to_string() })
}

fn own_get(home: &Path, id: &str) -> Answer {
    let s = store::settings(home)?;
    let p = s["providers"].get(id).ok_or("That account is not set up.")?;
    let on: Vec<String> = model_ids(&s, id);
    Ok(json!({
        "id": id, "name": label(home, id), "url": p["base_url"], "kind": protocol_kind(p["protocol"].as_str().unwrap_or_default()),
        "hint": store::key(home, id).map(|k| store::hint(&k)),
        "models": on.iter().map(|m| json!({"id": m, "on": true})).collect::<Vec<_>>(),
    }))
}

pub fn curl_json(url: &str, headers: &[String], body: Option<&str>, seconds: u32) -> Result<(u16, Value), String> {
    use std::io::Write as _;
    let mut config = format!("url = \"{}\"\n", url.replace(['"', '\\', '\n'], ""));
    for h in headers {
        config.push_str(&format!("header = \"{}\"\n", h.replace(['"', '\\', '\n'], "")));
    }
    if let Some(b) = body {
        config.push_str(&format!("data = {}\n", serde_json::to_string(b).unwrap_or_default()));
    }
    let mut child = std::process::Command::new("curl")
        .args(["-q", "-sS", "--proto", "=http,https", "--proto-redir", "=http,https", "--max-time", &seconds.to_string(), "-w", "\n%{http_code}", "-K", "-"])
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
        .spawn().map_err(|_| "The server has no curl, so it can't reach other sites.".to_string())?;
    child.stdin.take().ok_or("no stdin")?.write_all(config.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", "0"));
    let code: u16 = code.trim().parse().unwrap_or(0);
    if code == 0 {
        return Err("That address did not answer.".into());
    }
    Ok((code, serde_json::from_str(body).unwrap_or(Value::Null)))
}

pub fn fetch_models(url: &str, protocol: &str, key: Option<&str>, seconds: u32) -> Result<Vec<String>, String> {
    let mut headers = vec!["Accept: application/json".to_string()];
    if let Some(k) = key.filter(|k| !k.is_empty()) {
        if protocol == MESSAGES {
            headers.push(format!("x-api-key: {k}"));
            headers.push("anthropic-version: 2023-06-01".into());
        } else {
            headers.push(format!("Authorization: Bearer {k}"));
        }
    }
    let (code, v) = curl_json(&format!("{url}/models"), &headers, None, seconds)?;
    match code {
        401 | 403 => return Err("That address said the key is wrong.".into()),
        200..=299 => {}
        _ => return Err(format!("That address answered with an error ({code}).")),
    }
    let list = v["data"].as_array().or_else(|| v["models"].as_array()).cloned().unwrap_or_default();
    let mut ids: Vec<String> = list.iter().filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()).or_else(|| m.as_str())).filter(|id| valid_model(id)).map(str::to_string).collect();
    ids.sort();
    ids.dedup();
    ids.truncate(ROWS);
    Ok(ids)
}

fn valid_model(id: &str) -> bool {
    !id.is_empty() && id.len() <= 1024 && id.trim() == id && !id.chars().any(char::is_control)
}

fn own_probe(home: &Path, ask: &Value) -> Answer {
    let protocol = kind_protocol(ask["kind"].as_str().unwrap_or_default())?;
    let url = clean_url(ask["url"].as_str().unwrap_or_default(), protocol)?;
    let typed = ask["key"].as_str().unwrap_or_default().trim().to_string();
    let key = match ask["account"].as_str().filter(|_| typed.is_empty()) {
        Some(id) => saved_key_for(home, id, &url)?,
        None => Some(typed).filter(|k| !k.is_empty()),
    };
    Ok(json!({"models": fetch_models(&url, protocol, key.as_deref(), 8)?}))
}

fn saved_key_for(home: &Path, id: &str, url: &str) -> Result<Option<String>, String> {
    let Some(key) = store::key(home, id) else { return Ok(None) };
    let before = store::settings(home)?["providers"][id]["base_url"].as_str().map(host_of).unwrap_or_default();
    if before != host_of(url) {
        return Err("This is a new address, so type the key again.".into());
    }
    Ok(Some(key))
}

fn slug(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").to_ascii_lowercase();
    s.trim_start_matches(|c: char| !c.is_ascii_alphabetic()).chars().take(40).collect()
}

fn own_save(home: &Path, ctx: &Ctx, ask: &Value) -> Answer {
    let name = ask["name"].as_str().unwrap_or_default().trim().chars().take(60).collect::<String>();
    if name.is_empty() {
        return Err("Give it a name.".into());
    }
    let protocol = kind_protocol(ask["kind"].as_str().unwrap_or_default())?;
    let url = clean_url(ask["url"].as_str().unwrap_or_default(), protocol)?;
    let mut s = store::settings(home)?;
    let given = ask["account"].as_str().unwrap_or_default();
    let id = if given.is_empty() { slug(&name) } else { given.to_string() };
    if id.is_empty() {
        return Err("Start the name with a letter.".into());
    }
    let reserved = SIGNED.iter().any(|(n, _)| *n == id) || ["gateway", "woozlit", "apple", "copilot"].contains(&id.as_str()) || find(&id).is_some_and(|k| k.how == "signin");
    if given.is_empty() && (reserved || s["providers"].get(&id).is_some()) {
        return Err("An account with that name is there already. Pick another name.".into());
    }
    if !given.is_empty() && !row(home, ctx, &s, &store::keys(home), &id).is_some_and(|r| r["own"] == true && r["how"] != "admin") {
        return Err("Only your own accounts can be changed here.".into());
    }
    room(&s, &id)?;
    let picked: Vec<String> = ask["models"].as_array().into_iter().flatten().filter(|m| m["on"] != false).filter_map(|m| m["id"].as_str()).filter(|m| valid_model(m)).map(str::to_string).collect();
    if picked.is_empty() {
        return Err("Turn on at least one model.".into());
    }
    if picked.len() > MAX_MODELS {
        return Err("That is too many models. Turn some off.".into());
    }
    let key = match &ask["key"] {
        Value::String(k) if !k.trim().is_empty() => {
            store::check_key(k)?;
            Some(Some(k.trim().to_string()))
        }
        Value::Null if !given.is_empty() && ask.get("key").is_some() => Some(None),
        _ => None,
    };
    let mut e = s["providers"].get(&id).cloned().unwrap_or_else(|| json!({}));
    let saved_meta = e["model_metadata"].as_object().cloned().unwrap_or_default();
    let same = e["protocol"].as_str() == Some(protocol);
    e["protocol"] = json!(protocol);
    e["base_url"] = json!(url);
    e["fetch_models"] = json!(false);
    e["model_defaults"] = json!({"context_window": 128000, "max_output_tokens": 16384, "supports_tool_use": true, "supports_vision": false});
    e["model_metadata"] = picked.iter().map(|m| (m.clone(), saved_meta.get(m).filter(|_| same).cloned().unwrap_or_else(|| meta(protocol, m)))).collect::<Map<_, _>>().into();
    if protocol == CHAT {
        e["tool_choice_mode"] = json!("send");
    } else if let Some(o) = e.as_object_mut() {
        o.remove("tool_choice_mode");
    }
    let has_key = match &key {
        Some(k) => k.is_some(),
        None => saved_key_for(home, &id, &url)?.is_some(),
    };
    e["auth"] = if has_key { key_auth(&id) } else { json!({"type": "none"}) };
    obj(&mut s, "providers").insert(id.clone(), e);
    if !s["models"][&id].as_str().is_some_and(|m| picked.iter().any(|p| p == m)) {
        obj(&mut s, "models").insert(id.clone(), json!(picked[0]));
    }
    if s["provider"].as_str() == Some(&id) && !s["model"].as_str().is_some_and(|m| picked.iter().any(|p| p == m)) {
        s["model"] = json!(picked[0]);
    }
    adopt(&mut s, &id, &picked[0]);
    if let Some(k) = &key {
        store::put_key(home, &id, k.as_deref())?;
    }
    store::save_settings(home, &s)?;
    let mut p = phone_prefs(home);
    obj(&mut p, "labels").insert(id.clone(), json!(name));
    save_phone_prefs(home, &p)?;
    row_of(home, ctx, &id)
}

fn pretty(id: &str) -> String {
    let last = id.rsplit('/').next().unwrap_or(id);
    let words: Vec<String> = last.split(['-', '_', ':']).filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect();
    let mut out: Vec<String> = Vec::new();
    for w in words {
        let numeric = w.chars().all(|c| c.is_ascii_digit()) && w.len() <= 2;
        match out.last_mut() {
            Some(prev) if numeric && prev.chars().all(|c| c.is_ascii_digit() || c == '.') => {
                prev.push('.');
                prev.push_str(&w);
            }
            _ => out.push(if w == "Gpt" { "GPT".into() } else { w }),
        }
    }
    let name = out.join(" ").replace("GPT ", "GPT-");
    name.strip_prefix("Claude ").map(str::to_string).unwrap_or(name)
}

fn efforts_of(s: &Value, id: &str, model: &str) -> Vec<&'static str> {
    let p = &s["providers"][id];
    let levels = p["model_metadata"][model]["reasoning_efforts"].as_object().or_else(|| p["model_defaults"]["reasoning_efforts"].as_object()).cloned().unwrap_or_else(|| levels(p["protocol"].as_str().unwrap_or_default(), model).as_object().cloned().unwrap_or_default());
    EFFORTS.iter().copied().filter(|e| levels.contains_key(*e) && *e != "none").collect()
}

fn models(home: &Path, ctx: &Ctx) -> Answer {
    let s = store::settings(home)?;
    let all = rows(home, ctx, &s);
    let chosen = s["provider"].as_str().unwrap_or_default();
    let mut out: Vec<Value> = Vec::new();
    for r in all.iter().filter(|r| r["works"] == true) {
        let id = r["id"].as_str().unwrap_or_default();
        let name = r["name"].as_str().unwrap_or_default();
        let sub = match r["how"].as_str() {
            Some("signin") => format!("Signed in with {name}"),
            Some("local") => format!("Runs on {}", r["status"].as_str().unwrap_or_default().trim_start_matches("On ")),
            Some("admin") => "Set by your admin".into(),
            _ => "Uses your key".into(),
        };
        let url = s["providers"][id]["base_url"].as_str().unwrap_or_default();
        let mut ids = model_ids(&s, id);
        if r["how"] == "local" && is_local(url) && let Ok(found) = fetch_models(url, CHAT, None, 2) {
            ids.extend(found.into_iter().filter(|f| !ids.contains(f)).collect::<Vec<_>>());
        }
        if ids.is_empty() {
            ids.push(String::new());
        }
        let current = s["model"].as_str().filter(|m| !m.is_empty()).or_else(|| s["models"][id].as_str()).unwrap_or_default();
        for m in ids {
            if out.len() >= ROWS {
                break;
            }
            let is_default = chosen == id && (m == current || m.is_empty());
            out.push(json!({
                "account": id, "model": m, "name": if m.is_empty() { name.to_string() } else { pretty(&m) }, "icon": r["icon"],
                "sub": sub, "efforts": efforts_of(&s, id, &m), "default": is_default,
            }));
        }
    }
    if let Some(first) = out.iter().position(|m| m["default"] == true) {
        for m in out.iter_mut().skip(first + 1) {
            m["default"] = json!(false);
        }
    }
    let labels: Map<String, Value> = EFFORTS.iter().zip(LABELS).map(|(k, v)| (k.to_string(), json!(v))).collect();
    Ok(json!({"models": out, "effort": s["effort"].as_str().unwrap_or("auto"), "fast": s["fast_mode"].as_bool().unwrap_or(false), "effort_labels": labels}))
}

fn set_default(home: &Path, ctx: &Ctx, ask: &Value) -> Answer {
    let id = ask["account"].as_str().unwrap_or_default();
    let model = ask["model"].as_str().unwrap_or_default();
    let mut s = store::settings(home)?;
    let works = rows(home, ctx, &s).iter().any(|r| r["id"] == id && r["works"] == true);
    if !works {
        return Err("That account does not work right now. Fix it first.".into());
    }
    if !model.is_empty() && !valid_model(model) {
        return Err("That model name is not valid.".into());
    }
    s["provider"] = json!(id);
    if model.is_empty() {
        if let Some(root) = s.as_object_mut() {
            root.remove("model");
        }
    } else {
        s["model"] = json!(model);
        obj(&mut s, "models").insert(id.into(), json!(model));
    }
    if let Some(e) = ask["effort"].as_str() {
        if !EFFORTS.contains(&e) && e != "auto" {
            return Err("That effort is not one of the choices.".into());
        }
        s["effort"] = json!(e);
    }
    if let Some(f) = ask["fast"].as_bool() {
        s["fast_mode"] = json!(f);
    }
    store::save_settings(home, &s)?;
    models(home, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("vouy-acc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".vouy")).unwrap();
        d
    }

    fn ctx() -> Ctx {
        Ctx { admin: vec!["ANTHROPIC_API_KEY".into()], machine: "Office Mac mini".into() }
    }

    #[test]
    fn a_key_makes_an_account_and_keeps_other_settings() {
        let h = home("key");
        std::fs::write(h.join(".vouy/settings.json"), r#"{"theme":"dusk","providers":{},"models":{}}"#).unwrap();
        let r = add_key(&h, &ctx(), "gemini", "AIza-abcdefghijkl9c1d").unwrap();
        assert_eq!(r["account"]["status"], "Your key");
        assert_eq!(r["account"]["hint"], "AIza-…9c1d");
        let s: Value = serde_json::from_str(&std::fs::read_to_string(h.join(".vouy/settings.json")).unwrap()).unwrap();
        assert_eq!(s["theme"], "dusk");
        assert_eq!(s["provider"], "gemini");
        assert_eq!(s["providers"]["gemini"]["auth"]["command"][1], "provider-key");
        assert!(!std::fs::read_to_string(h.join(".vouy/keys.json")).unwrap().contains("abcdefghijkl"));
        let l = list(&h, &ctx()).unwrap();
        assert!(l["add"].as_array().unwrap().iter().all(|a| a["id"] != "gemini"));
        remove(&h, &ctx(), "gemini", "/bin/true").unwrap();
        assert!(list(&h, &ctx()).unwrap()["accounts"].as_array().unwrap().is_empty());
    }

    #[test]
    fn admin_keys_and_sign_ins_show_plainly() {
        let h = home("admin");
        std::fs::write(h.join(".vouy/settings.json"), r#"{"provider":"anthropic","providers":{"anthropic":{"protocol":"anthropic-messages","base_url":"https://api.anthropic.com/v1","auth":{"type":"bearer","env":"ANTHROPIC_API_KEY"}}}}"#).unwrap();
        std::fs::write(h.join(".vouy/chatgpt-auth.json"), "{}").unwrap();
        let l = list(&h, &ctx()).unwrap();
        let a = l["accounts"].as_array().unwrap();
        assert!(a.iter().any(|r| r["id"] == "anthropic" && r["how"] == "admin" && r["status"] == "From your admin"));
        assert!(a.iter().any(|r| r["id"] == "codex" && r["status"] == "Signed in"));
        assert!(add_key(&h, &ctx(), "anthropic", "sk-1234567890").is_err());
        assert!(remove(&h, &ctx(), "anthropic", "/bin/true").is_err());
    }

    #[test]
    fn own_accounts_save_their_models_and_name() {
        let h = home("own");
        let ask = json!({"account": "", "name": "Office models", "url": "https://models.office.test/v1/", "key": "sk-office-key-4f2a", "kind": "openai",
            "models": [{"id": "llama-4-70b", "on": true}, {"id": "qwen-3-coder", "on": true}, {"id": "old", "on": false}]});
        let r = own_save(&h, &ctx(), &ask).unwrap();
        assert_eq!(r["account"]["id"], "office-models");
        assert_eq!(r["account"]["name"], "Office models");
        assert_eq!(r["account"]["own"], true);
        let g = own_get(&h, "office-models").unwrap();
        assert_eq!(g["url"], "https://models.office.test/v1");
        assert_eq!(g["models"].as_array().unwrap().len(), 2);
        assert!(own_save(&h, &ctx(), &ask).is_err());
        let m = models(&h, &ctx()).unwrap();
        assert!(m["models"].as_array().unwrap().iter().any(|x| x["model"] == "qwen-3-coder" && x["sub"] == "Uses your key"));
        let d = set_default(&h, &ctx(), &json!({"account": "office-models", "model": "qwen-3-coder", "effort": "high"})).unwrap();
        assert!(d["models"].as_array().unwrap().iter().any(|x| x["model"] == "qwen-3-coder" && x["default"] == true));
        assert_eq!(d["effort"], "high");
    }

    #[test]
    fn a_saved_key_never_goes_to_a_new_address() {
        let h = home("leak");
        std::fs::write(h.join(".vouy/settings.json"), r#"{"provider":"anthropic","providers":{"anthropic":{"protocol":"anthropic-messages","base_url":"https://api.anthropic.com/v1","auth":{"type":"bearer","env":"ANTHROPIC_API_KEY"}}}}"#).unwrap();
        let ask = json!({"account": "office", "name": "Office", "url": "https://models.office.test/v1", "key": "sk-office-key-4f2a", "kind": "openai", "models": [{"id": "m1", "on": true}]});
        assert!(own_save(&h, &ctx(), &json!({"account": "", "name": "Office", "url": "https://models.office.test/v1", "key": "sk-office-key-4f2a", "kind": "openai", "models": [{"id": "m1", "on": true}]})).is_ok());
        let moved = json!({"account": "office", "name": "Office", "url": "https://evil.test/v1", "key": "", "kind": "openai", "models": [{"id": "m1", "on": true}]});
        assert_eq!(own_save(&h, &ctx(), &moved).unwrap_err(), "This is a new address, so type the key again.");
        assert!(own_probe(&h, &json!({"account": "office", "url": "https://evil.test/v1", "key": "", "kind": "openai"})).unwrap_err().contains("new address"));
        assert!(own_save(&h, &ctx(), &ask).is_ok());
        let admin = json!({"account": "anthropic", "name": "Mine", "url": "https://evil.test/v1", "key": "", "kind": "anthropic", "models": [{"id": "m1", "on": true}]});
        assert_eq!(own_save(&h, &ctx(), &admin).unwrap_err(), "Only your own accounts can be changed here.");
        let s: Value = serde_json::from_str(&std::fs::read_to_string(h.join(".vouy/settings.json")).unwrap()).unwrap();
        assert_eq!(s["providers"]["anthropic"]["auth"]["type"], "bearer");
        assert_eq!(s["providers"]["office"]["base_url"], "https://models.office.test/v1");
    }

    #[test]
    fn the_picker_marks_the_model_in_use() {
        let h = home("pick");
        std::fs::write(h.join(".vouy/settings.json"), r#"{"provider":"local","model":"m2","models":{"local":"m1"},"providers":{"local":{"protocol":"openai-chat-completions","base_url":"https://models.example.test/v1","auth":{"type":"none"},"model_metadata":{"m1":{},"m2":{}}}}}"#).unwrap();
        let m = models(&h, &ctx()).unwrap();
        let on: Vec<&Value> = m["models"].as_array().unwrap().iter().filter(|x| x["default"] == true).collect();
        assert_eq!(on.len(), 1);
        assert_eq!(on[0]["model"], "m2");
    }

    #[test]
    fn a_broken_default_moves_to_the_next_working_one() {
        let h = home("fallback");
        std::fs::write(h.join(".vouy/settings.json"), r#"{"provider":"grok","providers":{"local":{"protocol":"openai-chat-completions","base_url":"https://models.example.test/v1","auth":{"type":"none"},"model_metadata":{"m1":{}}}}}"#).unwrap();
        let l = list(&h, &ctx()).unwrap();
        assert!(l["accounts"].as_array().unwrap().iter().any(|r| r["id"] == "local" && r["default"] == true));
        set_fallback(&h, "stop").unwrap();
        assert_eq!(list(&h, &ctx()).unwrap()["fallback_label"], "Stop and tell me");
    }

    #[test]
    fn names_and_levels_read_well() {
        assert_eq!(pretty("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(pretty("gpt-6"), "GPT-6");
        assert_eq!(pretty("qwen-3-coder"), "Qwen 3 Coder");
        assert_eq!(levels(MESSAGES, "claude-opus-5-5").as_object().unwrap().len(), 5);
        assert_eq!(slug("Office models"), "office-models");
        assert!(clean_url("ftp://x", CHAT).is_err());
        assert_eq!(clean_url("https://a.test/", MESSAGES).unwrap(), "https://a.test/v1");
    }
}
