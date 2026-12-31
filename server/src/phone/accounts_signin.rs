use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::time::{Instant, timeout};

use super::accounts::curl_json;
use super::{Answer, Live, helper, unknown};

const LIFE: Duration = Duration::from_secs(10 * 60);
const COPILOT_ID: &str = "Iv1.b507a08c87ecfe98";
const OPENROUTER_PORT: u16 = 3000;

enum Kind {
    Engine { id: String, child: Child, _stdin: ChildStdin, back: String, state: String },
    OpenRouter { verifier: String, state: String },
    Device,
}

#[derive(Clone)]
enum State {
    Waiting,
    Done(Value),
    Failed(String),
}

struct Flow {
    id: String,
    owner: String,
    born: Instant,
    kind: Kind,
    state: Arc<Mutex<State>>,
}

static FLOWS: Mutex<Vec<Flow>> = Mutex::new(Vec::new());

fn flows() -> std::sync::MutexGuard<'static, Vec<Flow>> {
    FLOWS.lock().unwrap_or_else(|e| e.into_inner())
}

fn token(bytes: usize) -> String {
    let mut raw = vec![0u8; bytes];
    let _ = getrandom::fill(&mut raw);
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

fn b64url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn owner(at: &Live) -> String {
    match &at.who {
        crate::WsIdentity::GateKey(_) => String::new(),
        crate::WsIdentity::OrgUser(u) => u.id.clone(),
    }
}

pub fn query(address: &str) -> HashMap<String, String> {
    let q = address.split_once('?').map_or("", |(_, q)| q);
    let q = q.split('#').next().unwrap_or_default();
    crate::org::parse_query(q)
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    flows().retain(|f| f.born.elapsed() < LIFE);
    let flow = ask["flow"].as_str().unwrap_or_default();
    match verb {
        "signin" => start(at, ask["account"].as_str().unwrap_or_default()).await,
        "signin_finish" => finish(at, flow, ask["address"].as_str().unwrap_or_default()).await,
        "signin_state" => state(at, flow),
        "signin_cancel" => {
            let me = owner(at);
            flows().retain(|f| !(f.id == flow && f.owner == me));
            Ok(json!({}))
        }
        _ => Err(unknown()),
    }
}

fn keep(at: &Live, kind: Kind) -> (String, Arc<Mutex<State>>) {
    let id = token(4);
    let state = Arc::new(Mutex::new(State::Waiting));
    let me = owner(at);
    let mut all = flows();
    all.retain(|f| f.owner != me);
    all.push(Flow { id: id.clone(), owner: me, born: Instant::now(), kind, state: state.clone() });
    (id, state)
}

const PASTE: &str = "Sign in on the page. It ends on a page that does not load. Copy its address and paste it here.";

async fn start(at: &Live, id: &str) -> Answer {
    match id {
        "codex" | "grok" | "google" => engine_login(at, id).await,
        "openrouter" => {
            let verifier = b64url(token(32).as_bytes());
            let state = token(12);
            let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
            let url = format!("https://openrouter.ai/auth?callback_url=http%3A%2F%2Flocalhost%3A{OPENROUTER_PORT}%2Fcallback&code_challenge={challenge}&code_challenge_method=S256&state={state}");
            let (flow, _) = keep(at, Kind::OpenRouter { verifier, state });
            Ok(json!({"flow": flow, "url": url, "code": null, "wait": "paste", "say": PASTE}))
        }
        "copilot" => device(at).await,
        _ => Err("This account does not sign in with the browser.".into()),
    }
}

async fn engine_login(at: &Live, id: &str) -> Answer {
    let mut c = at.server.config.command(&at.server.config.engine);
    c.args(["login", id]).env("VOUY_NO_OPEN_BROWSER", "1").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = c.spawn().map_err(|_| "The engine could not be started.".to_string())?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let mut lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).lines();
    let mut stderr = child.stderr.take().ok_or("no stderr")?;
    let found = timeout(Duration::from_secs(20), async {
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(url) = line.split_whitespace().find(|w| w.starts_with("https://")) {
                return Some(url.to_string());
            }
        }
        None
    })
    .await
    .ok()
    .flatten();
    let Some(url) = found else {
        let mut said = String::new();
        let _ = timeout(Duration::from_secs(2), stderr.read_to_string(&mut said)).await;
        let last = said.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("The sign-in did not start.").chars().take(200).collect::<String>();
        return Err(last);
    };
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    tokio::spawn(async move {
        let mut sink = Vec::new();
        let _ = stderr.read_to_end(&mut sink).await;
    });
    let q = query(&url);
    let back = q.get("redirect_uri").cloned().unwrap_or_default();
    let state = q.get("state").cloned().unwrap_or_default();
    if !back.starts_with("http://localhost:") && !back.starts_with("http://127.0.0.1:") {
        return Err("This sign-in can't be finished from a phone.".into());
    }
    let (flow, _) = keep(at, Kind::Engine { id: id.to_string(), child, _stdin: stdin, back, state });
    Ok(json!({"flow": flow, "url": url, "code": null, "wait": "paste", "say": PASTE}))
}

fn take(at: &Live, flow: &str) -> Result<Flow, String> {
    let me = owner(at);
    let mut all = flows();
    let i = all.iter().position(|f| f.id == flow && f.owner == me).ok_or("This sign-in ran out of time. Start again.")?;
    Ok(all.remove(i))
}

async fn finish(at: &Live, flow: &str, address: &str) -> Answer {
    let address = address.trim();
    if address.len() > 8192 {
        return Err("That address is too long.".into());
    }
    let f = take(at, flow)?;
    let q = query(address);
    let wrong = || Err("That address is from another sign-in. Start again.".to_string());
    match f.kind {
        Kind::Engine { id, mut child, _stdin, back, state } => {
            if q.get("state") != Some(&state) || !address.starts_with(&back) {
                return wrong();
            }
            let rest = &address[back.len()..];
            let port = back.trim_start_matches("http://").split('/').next().and_then(|h| h.rsplit(':').next()).and_then(|p| p.parse::<u16>().ok()).ok_or("bad address")?;
            let path = back.trim_start_matches("http://").split_once('/').map_or("/".to_string(), |(_, p)| format!("/{p}"));
            knock(port, &format!("{path}{rest}")).await?;
            let status = timeout(Duration::from_secs(60), child.wait()).await.map_err(|_| "The sign-in did not finish.".to_string())?.map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("The sign-in did not finish. Start again.".into());
            }
            let found = helper(at, "accounts.list", &super::accounts::context(at, &json!({}))).await?;
            at.tell("accounts");
            let account = found["accounts"].as_array().into_iter().flatten().find(|a| a["id"] == id.as_str()).cloned();
            Ok(json!({"account": account}))
        }
        Kind::OpenRouter { verifier, state } => {
            if q.get("state").is_some_and(|s| s != &state) || !address.contains(&format!("localhost:{OPENROUTER_PORT}/callback")) {
                return wrong();
            }
            let code = q.get("code").filter(|c| !c.is_empty()).ok_or("That address has no sign-in code. Copy all of it.")?.clone();
            let body = json!({"code": code, "code_verifier": verifier, "code_challenge_method": "S256"}).to_string();
            let got = tokio::task::spawn_blocking(move || curl_json("https://openrouter.ai/api/v1/auth/keys", &["Content-Type: application/json".into()], Some(&body), 30)).await.map_err(|e| e.to_string())??;
            let key = got.1["key"].as_str().filter(|k| !k.is_empty()).ok_or("OpenRouter did not give a key. Start again.")?.to_string();
            let saved = helper(at, "accounts.save_signin", &super::accounts::context(at, &json!({"account": "openrouter", "key": key}))).await?;
            at.tell("accounts");
            Ok(saved)
        }
        Kind::Device => Err("This sign-in finishes by itself.".into()),
    }
}

async fn knock(port: u16, path: &str) -> Result<(), String> {
    if path.contains(['\r', '\n', ' ']) {
        return Err("That address is not valid.".into());
    }
    let mut s = timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(("127.0.0.1", port))).await.map_err(|_| "The sign-in stopped waiting. Start again.".to_string())?.map_err(|_| "The sign-in stopped waiting. Start again.".to_string())?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    let _ = timeout(Duration::from_secs(30), s.read_to_end(&mut buf)).await;
    Ok(())
}

fn state(at: &Live, flow: &str) -> Answer {
    let me = owner(at);
    let all = flows();
    let f = all.iter().find(|f| f.id == flow && f.owner == me).ok_or("This sign-in ran out of time. Start again.")?;
    let s = f.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(match s {
        State::Waiting => json!({"state": "waiting"}),
        State::Done(account) => json!({"state": "done", "account": account}),
        State::Failed(e) => json!({"state": "failed", "error": e}),
    })
}

fn github(url: &str, body: &str) -> Result<Value, String> {
    curl_json(url, &["Accept: application/json".into(), "User-Agent: Vouy".into(), "Content-Type: application/x-www-form-urlencoded".into()], Some(body), 30).map(|(_, v)| v)
}

async fn device(at: &Live) -> Answer {
    let body = format!("client_id={COPILOT_ID}&scope=read:user");
    let v = tokio::task::spawn_blocking(move || github("https://github.com/login/device/code", &body)).await.map_err(|e| e.to_string())??;
    let code = v["device_code"].as_str().ok_or("GitHub did not start the sign-in.")?.to_string();
    let user = v["user_code"].as_str().unwrap_or_default().to_string();
    let url = v["verification_uri"].as_str().unwrap_or("https://github.com/login/device").to_string();
    let every = v["interval"].as_u64().unwrap_or(5).max(2);
    let (flow, state) = keep(at, Kind::Device);
    let live = Live { server: at.server.clone(), hub: at.hub.clone(), who: at.who.clone() };
    let mine = flow.clone();
    tokio::spawn(async move {
        let end = poll(&code, every, &mine).await.and_then(|k| k);
        if !alive(&mine) {
            return;
        }
        let done = match end {
            Ok(key) => helper(&live, "accounts.save_signin", &super::accounts::context(&live, &json!({"account": "copilot", "key": key}))).await.map(|v| v["account"].clone()),
            Err(e) => Err(e),
        };
        *state.lock().unwrap_or_else(|e| e.into_inner()) = match done {
            Ok(a) => State::Done(a),
            Err(e) => State::Failed(e),
        };
        live.tell("accounts");
    });
    Ok(json!({"flow": flow, "url": url, "code": user, "wait": "auto", "say": "Type this code on the page. This finishes by itself."}))
}

fn alive(flow: &str) -> bool {
    flows().iter().any(|f| f.id == flow && f.born.elapsed() < LIFE)
}

async fn poll(code: &str, every: u64, flow: &str) -> Result<Result<String, String>, String> {
    let body = format!("client_id={COPILOT_ID}&device_code={code}&grant_type=urn:ietf:params:oauth:grant-type:device_code");
    let mut wait = every;
    let start = Instant::now();
    while start.elapsed() < LIFE {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        if !alive(flow) {
            return Ok(Err("The sign-in was stopped.".into()));
        }
        let b = body.clone();
        let v = tokio::task::spawn_blocking(move || github("https://github.com/login/oauth/access_token", &b)).await.map_err(|e| e.to_string())??;
        if let Some(t) = v["access_token"].as_str() {
            return Ok(Ok(t.to_string()));
        }
        match v["error"].as_str() {
            Some("slow_down") => wait += 5,
            Some("expired_token") => return Ok(Err("The code expired. Try again.".into())),
            Some("access_denied") => return Ok(Err("The sign-in was turned down.".into())),
            _ => {}
        }
    }
    Ok(Err("The sign-in ran out of time. Try again.".into()))
}

pub fn copilot_token() -> Result<(), String> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let cache = super::accounts_store::vouy(&home).join("copilot-token.json");
    let now = super::accounts_store::now();
    let headers = [
        format!("Editor-Version: Vouy/{}", env!("CARGO_PKG_VERSION")),
        format!("Editor-Plugin-Version: vouy/{}", env!("CARGO_PKG_VERSION")),
        "Copilot-Integration-Id: vscode-chat".to_string(),
        "Openai-Intent: conversation-agent".to_string(),
        "X-GitHub-Api-Version: 2026-08-01".to_string(),
    ];
    let mut saved = super::accounts_store::read_json(&cache);
    if saved["token"].as_str().is_none() || saved["expires_at"].as_u64().unwrap_or(0) < now + 120 {
        let gh = super::accounts_store::key(&home, "copilot").ok_or("Not signed in to GitHub Copilot. Sign in again in the Vouy app.")?;
        let mut all = vec![format!("Authorization: token {gh}"), "Accept: application/json".into(), "User-Agent: Vouy".into()];
        all.extend(headers.iter().cloned());
        let (_, v) = curl_json("https://api.github.com/copilot_internal/v2/token", &all, None, 30)?;
        let t = v["token"].as_str().ok_or("This GitHub account has no Copilot access.")?;
        saved = json!({"token": t, "expires_at": v["expires_at"].as_u64().unwrap_or(0), "endpoints": v["endpoints"]});
        super::accounts_store::save_json(&cache, &saved, true)?;
    }
    let hdrs: serde_json::Map<String, Value> = headers.iter().filter_map(|h| h.split_once(": ")).map(|(k, v)| (k.to_string(), json!(v))).collect();
    let mut out = json!({"token": saved["token"], "headers": hdrs});
    if let Some(exp) = saved["expires_at"].as_u64().filter(|e| *e > 0) {
        out["expires_at"] = json!(exp);
    }
    println!("{out}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_address_a_sign_in_ends_on() {
        let q = query("http://localhost:1455/auth/callback?code=ab%2Fc&state=xyz#frag");
        assert_eq!(q.get("code").map(String::as_str), Some("ab/c"));
        assert_eq!(q.get("state").map(String::as_str), Some("xyz"));
    }
}
