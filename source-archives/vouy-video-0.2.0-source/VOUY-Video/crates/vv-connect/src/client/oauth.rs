//! Sign-in for remote MCP servers: OAuth 2.1 with PKCE, discovery, registration of this app and a redirect to this computer.

use super::http::check_address;
use crate::credentials::Store;
use crate::net::{self, Request, host_of, origin};
use crate::redact::redact;
use crate::{ConnectError, Result};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the browser page may stay open.
const PATIENCE: Duration = Duration::from_secs(600);

/// A saved sign-in. It belongs to one server and one issuer.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    issuer: String,
    resource: String,
    token_endpoint: String,
    client_id: String,
    client_secret: Option<String>,
    auth_method: String,
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<u64>,
    scope: String,
}

/// This app as an issuer knows it.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct Registered {
    client_id: String,
    client_secret: Option<String>,
    auth_method: String,
    redirect_uri: String,
}

/// The sign-in of the user for one server.
#[derive(Clone)]
pub(crate) struct Login {
    store: Arc<Store>,
    url: String,
    /// Only one renewal at a time, since a refresh token often works once.
    renewing: Arc<Mutex<()>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn saved_name(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or(url);
    format!("signin.{}", url.split_once("://").map_or(url, |(_, rest)| rest).trim_end_matches('/'))
}

fn client_name(host: &str) -> String {
    format!("signin-app.{host}")
}

/// Forgets the sign-in for a server.
pub(crate) fn forget(store: &Store, url: &str) {
    let _ = store.remove(&saved_name(url));
}

/// Saves an app that the user registered by hand, for sign-in services that do not register apps by themselves.
pub(crate) fn set_app(store: &Store, host: &str, id: &str, secret: Option<&str>) -> Result<()> {
    let app = Registered { client_id: id.trim().into(), client_secret: secret.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()), ..Default::default() };
    save(store, &client_name(host), &app)
}

fn save(store: &Store, name: &str, value: &impl Serialize) -> Result<()> {
    let text = serde_json::to_string(value).unwrap_or_default();
    store.set(name, &text).map_err(|e| ConnectError::Invalid(format!("The sign-in could not be saved: {e}.")))
}

impl Login {
    pub fn new(store: Arc<Store>, url: &str) -> Self {
        Login { store, url: url.to_owned(), renewing: Default::default() }
    }

    fn saved(&self) -> Option<Saved> {
        serde_json::from_str(&self.store.get(&saved_name(&self.url))?).ok()
    }

    /// The access token, renewed when it is about to end. None without a sign-in.
    pub fn token(&self, who: &str) -> Result<Option<String>> {
        let Some(saved) = self.saved() else { return Ok(None) };
        if saved.expires_at.is_some_and(|at| at < now() + 60) && saved.refresh_token.is_some() && !self.renew(who, &saved.access_token)? {
            return Ok(None);
        }
        Ok(self.saved().map(|s| s.access_token))
    }

    /// Gets a new access token in place of `used`. False means that the user has to sign in again.
    pub fn renew(&self, who: &str, used: &str) -> Result<bool> {
        let _one = self.renewing.lock();
        let Some(saved) = self.saved() else { return Ok(false) };
        if saved.access_token != used {
            return Ok(true);
        }
        let Some(refresh) = &saved.refresh_token else { return Ok(false) };
        let mut fields = vec![("grant_type", "refresh_token"), ("refresh_token", refresh.as_str()), ("resource", saved.resource.as_str())];
        if !saved.scope.is_empty() {
            fields.push(("scope", saved.scope.as_str()));
        }
        let request = token_request(&saved.token_endpoint, &saved.client_id, saved.client_secret.as_deref(), &saved.auth_method, &fields);
        let reply = net::fetch(who, request, &|| true)?;
        if !reply.head.is_ok() {
            // 4xx means that the refresh token no longer works. Anything else may pass.
            if (400..500).contains(&reply.head.status) && reply.head.status != 429 {
                forget(&self.store, &self.url);
                return Ok(false);
            }
            return Err(net::refused(who, &reply));
        }
        let mut next = read_tokens(who, &reply.json().unwrap_or_default(), &saved)?;
        next.refresh_token = next.refresh_token.or(saved.refresh_token.clone());
        save(&self.store, &saved_name(&self.url), &next)?;
        Ok(true)
    }
}

fn read_tokens(who: &str, answer: &Value, base: &Saved) -> Result<Saved> {
    let bad = |why: &str| ConnectError::Remote { who: who.into(), reason: format!("the sign-in gave no usable token ({why}). Try again.") };
    let token = answer["access_token"].as_str().filter(|t| !t.is_empty()).ok_or_else(|| bad("it is missing"))?;
    if !answer["token_type"].as_str().unwrap_or("bearer").eq_ignore_ascii_case("bearer") {
        return Err(bad("its kind is not supported"));
    }
    let seconds = answer["expires_in"].as_u64().or_else(|| answer["expires_in"].as_str()?.parse().ok());
    Ok(Saved {
        access_token: token.to_owned(),
        refresh_token: answer["refresh_token"].as_str().map(str::to_owned),
        expires_at: seconds.map(|s| now().saturating_add(s)),
        scope: answer["scope"].as_str().unwrap_or(&base.scope).to_owned(),
        ..base.clone()
    })
}

fn token_request(endpoint: &str, id: &str, secret: Option<&str>, method: &str, fields: &[(&str, &str)]) -> Request {
    let mut fields = fields.to_vec();
    let mut basic = None;
    match secret {
        Some(secret) if method == "client_secret_basic" => {
            let pair = format!("{}:{}", net::percent(id), net::percent(secret));
            basic = Some(format!("Basic {}", base64::prelude::BASE64_STANDARD.encode(pair)));
        }
        Some(secret) => fields.extend([("client_id", id), ("client_secret", secret)]),
        None => fields.push(("client_id", id)),
    }
    let request = Request::post(endpoint).urlencoded(&fields).header("Accept", "application/json");
    match basic {
        Some(value) => request.header("Authorization", value),
        None => request,
    }
}

/// Reads the parameters of a `WWW-Authenticate: Bearer` header.
pub(crate) fn challenge(header: &str) -> Vec<(String, String)> {
    let mut found = vec![];
    let mut rest = header.trim();
    while !rest.is_empty() {
        rest = rest.trim_start_matches([' ', ',', '\t']);
        let Some(end) = rest.find(['=', ' ', ',']) else { break };
        let name = &rest[..end];
        if !rest[end..].starts_with('=') {
            rest = &rest[end..];
            continue;
        }
        rest = &rest[end + 1..];
        let mut value = String::new();
        if let Some(quoted) = rest.strip_prefix('"') {
            let mut chars = quoted.char_indices();
            let mut stop = quoted.len();
            while let Some((at, c)) = chars.next() {
                match c {
                    '\\' => value.extend(chars.next().map(|(_, c)| c)),
                    '"' => {
                        stop = at + 1;
                        break;
                    }
                    c => value.push(c),
                }
            }
            rest = &quoted[stop..];
        } else {
            let stop = rest.find([',', ' ']).unwrap_or(rest.len());
            value.push_str(&rest[..stop]);
            rest = &rest[stop..];
        }
        found.push((name.to_ascii_lowercase(), value));
    }
    found
}

/// Addresses in the sign-in must be encrypted. Only a server on this computer may use others on this computer.
fn check_step(server: &str, url: &str) -> Result<()> {
    let nearby = net::is_loopback(&host_of(server));
    if url.starts_with("https://") || (nearby && url.starts_with("http://") && net::is_loopback(&host_of(url))) {
        return Ok(());
    }
    Err(ConnectError::Invalid(format!("The sign-in of {} uses an address without encryption. It was stopped.", host_of(server))))
}

fn get_json(who: &str, server: &str, url: &str, go: &dyn Fn() -> bool) -> Result<Option<Value>> {
    check_step(server, url)?;
    let reply = net::fetch(who, Request::get(url).header("Accept", "application/json"), go)?;
    if reply.head.status >= 500 {
        return Err(net::refused(who, &reply));
    }
    Ok(if reply.head.is_ok() { reply.json().filter(Value::is_object) } else { None })
}

struct Service {
    issuer: String,
    authorize: String,
    token: String,
    register: Option<String>,
    scopes: Vec<String>,
    answers_with_issuer: bool,
    resource: String,
}

/// Finds the sign-in service of a server.
fn discover(who: &str, url: &str, asked: &[(String, String)], go: &dyn Fn() -> bool) -> Result<Service> {
    let (base, _) = origin(url).ok_or_else(|| ConnectError::Invalid("The address of the server is not valid.".into()))?;
    let path = url[url.find("://").map_or(0, |i| i + 3)..].split(['?', '#']).next().unwrap_or("");
    let path = path.find('/').map_or("", |i| path[i..].trim_end_matches('/'));
    let mut places: Vec<String> = asked.iter().filter(|(k, _)| k == "resource_metadata").map(|(_, v)| v.clone()).collect();
    if places.is_empty() {
        if !path.is_empty() {
            places.push(format!("{base}/.well-known/oauth-protected-resource{path}"));
        }
        places.push(format!("{base}/.well-known/oauth-protected-resource"));
    }
    let mut about = None;
    for place in &places {
        about = get_json(who, url, place, go)?;
        if about.is_some() {
            break;
        }
    }
    // Servers from before 2025-06 have no such document. Then the server signs people in itself.
    let (issuers, resource, scopes) = match &about {
        Some(doc) => {
            let resource = doc["resource"].as_str().unwrap_or("").to_owned();
            let fits = origin(&resource).is_some_and(|(o, _)| o == base) && covers(&resource, url);
            if !fits {
                return Err(ConnectError::Invalid(format!("{who} describes the sign-in of a different server. It was stopped.")));
            }
            let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
            (list(&doc["authorization_servers"]), resource, list(&doc["scopes_supported"]))
        }
        None => (vec![base.clone()], url.split(['?', '#']).next().unwrap_or(url).to_owned(), vec![]),
    };
    let issuers = if issuers.is_empty() { vec![base] } else { issuers };
    let mut last = None;
    for issuer in issuers {
        check_step(url, &issuer)?;
        for place in metadata_places(&issuer) {
            let Some(doc) = get_json(who, url, &place, go)? else { continue };
            if doc["issuer"].as_str() != Some(&issuer) {
                last = Some(format!("{who} has a sign-in service that calls itself by another name. It was stopped."));
                continue;
            }
            if !doc["code_challenge_methods_supported"].as_array().is_some_and(|m| m.iter().any(|m| m == "S256")) {
                last = Some(format!("The sign-in service of {who} does not offer the protection (PKCE) that this app requires."));
                continue;
            }
            let (Some(authorize), Some(token)) = (doc["authorization_endpoint"].as_str(), doc["token_endpoint"].as_str()) else { continue };
            let register = doc["registration_endpoint"].as_str();
            for step in [Some(authorize), Some(token), register].into_iter().flatten() {
                check_step(url, step)?;
            }
            let mut scopes = scopes.clone();
            if !scopes.is_empty()
                && doc["scopes_supported"].as_array().is_some_and(|s| s.iter().any(|s| s == "offline_access"))
                && !scopes.iter().any(|s| s == "offline_access")
            {
                scopes.push("offline_access".into());
            }
            return Ok(Service {
                issuer: issuer.clone(),
                authorize: authorize.into(),
                token: token.into(),
                register: register.map(str::to_owned),
                scopes,
                answers_with_issuer: doc["authorization_response_iss_parameter_supported"] == true,
                resource,
            });
        }
    }
    Err(ConnectError::Invalid(last.unwrap_or_else(|| format!("{who} wants a sign-in, but does not say where. If it gives you a key, enter that instead."))))
}

/// Whether `url` is the resource or lies below it.
fn covers(resource: &str, url: &str) -> bool {
    let clean = |s: &str| s.split(['?', '#']).next().unwrap_or(s).trim_end_matches('/').to_owned();
    let (resource, url) = (clean(resource), clean(url));
    let host = |s: &str| origin(s).map(|(o, _)| o.len()).unwrap_or(0).min(s.len());
    let (a, b) = (&resource[host(&resource)..], &url[host(&url)..]);
    b == a || b.strip_prefix(a).is_some_and(|rest| rest.starts_with('/'))
}

fn metadata_places(issuer: &str) -> Vec<String> {
    let Some((base, _)) = origin(issuer) else { return vec![] };
    let path = issuer.get(base.len()..).unwrap_or("").trim_end_matches('/');
    let mut places = vec![format!("{base}/.well-known/oauth-authorization-server{path}"), format!("{base}/.well-known/openid-configuration{path}")];
    if !path.is_empty() {
        places.push(format!("{base}{path}/.well-known/openid-configuration"));
    }
    places
}

/// Signs the user in through the browser and saves the result. `browser` opens an address and returns false when it cannot.
pub(crate) fn sign_in(who: &str, url: &str, header: &str, store: &Store, browser: &dyn Fn(&str) -> bool, go: &dyn Fn() -> bool) -> Result<()> {
    check_address(url)?;
    let asked = challenge(header);
    let service = discover(who, url, &asked, go)?;
    let host = host_of(&service.issuer);
    let known: Option<Registered> = store.get(&client_name(&host)).and_then(|t| serde_json::from_str(&t).ok());
    let failed = |e: std::io::Error| ConnectError::Invalid(format!("The sign-in could not listen for the answer of the browser: {e}."));
    let old_port = known.as_ref().and_then(|k| k.redirect_uri.strip_prefix("http://127.0.0.1:")?.split('/').next()?.parse::<u16>().ok());
    let listener = match old_port.and_then(|p| TcpListener::bind(("127.0.0.1", p)).ok()) {
        Some(l) => l,
        None => TcpListener::bind(("127.0.0.1", 0)).map_err(failed)?,
    };
    listener.set_nonblocking(true).map_err(failed)?;
    let redirect = format!("http://127.0.0.1:{}/callback", listener.local_addr().map_err(failed)?.port());
    let app = match known {
        // One that the user entered has no address of its own.
        Some(k) if k.redirect_uri == redirect || k.redirect_uri.is_empty() => k,
        _ => {
            let place = service.register.as_deref().ok_or_else(|| {
                ConnectError::Invalid(format!("{who} does not accept new apps by itself. Register this app there and enter the client ID in Connections."))
            })?;
            let app = register(who, place, &redirect, &service.scopes, go)?;
            save(store, &client_name(&host), &app)?;
            app
        }
    };

    let verifier = BASE64_URL_SAFE_NO_PAD.encode(net::random::<32>());
    let state = BASE64_URL_SAFE_NO_PAD.encode(net::random::<24>());
    let mut scopes: Vec<String> = asked.iter().filter(|(k, _)| k == "scope").flat_map(|(_, v)| v.split(' ').map(str::to_owned)).collect();
    if scopes.is_empty() {
        scopes = service.scopes.clone();
    } else if let Some(saved) = store.get(&saved_name(url)).and_then(|t| serde_json::from_str::<Saved>(&t).ok()) {
        // When a server asks for more rights, the ones it had stay.
        scopes.extend(saved.scope.split(' ').filter(|s| !s.is_empty()).map(str::to_owned));
    }
    scopes.sort();
    scopes.dedup();
    let scope = scopes.join(" ");
    let digest = challenge_of(&verifier);
    let mut fields = vec![
        ("response_type", "code"),
        ("client_id", &app.client_id),
        ("redirect_uri", &redirect),
        ("code_challenge", &digest),
        ("code_challenge_method", "S256"),
        ("state", &state),
        ("resource", &service.resource),
    ];
    if !scope.is_empty() {
        fields.push(("scope", &scope));
    }
    let query: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={}", net::percent(v))).collect();
    let page = format!("{}{}{}", service.authorize, if service.authorize.contains('?') { '&' } else { '?' }, query.join("&"));
    if !browser(&page) {
        return Err(ConnectError::Invalid("The browser could not be opened for the sign-in.".into()));
    }
    let answer = wait_for_browser(who, &listener, &state, go)?;
    let get = |name: &str| answer.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    match get("iss") {
        Some(iss) if iss != service.issuer => return Err(ConnectError::Invalid("The answer came from another sign-in service. It was stopped.".into())),
        None if service.answers_with_issuer => {
            return Err(ConnectError::Invalid("The answer does not say which sign-in service it is from. It was stopped.".into()));
        }
        _ => {}
    }
    if let Some(error) = get("error") {
        return Err(match error {
            "access_denied" => ConnectError::Refused(format!("The sign-in to {who} was refused in the browser.")),
            _ => ConnectError::Remote {
                who: who.into(),
                reason: redact(&format!("the sign-in failed: {}.", get("error_description").unwrap_or(error).trim_end_matches('.'))),
            },
        });
    }
    let code = get("code").unwrap_or("");
    crate::redact::remember(code);
    let fields = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect.as_str()),
        ("code_verifier", verifier.as_str()),
        ("resource", service.resource.as_str()),
    ];
    let reply = net::fetch(who, token_request(&service.token, &app.client_id, app.client_secret.as_deref(), &app.auth_method, &fields), go)?;
    if !reply.head.is_ok() {
        // The service may have forgotten this app. The next try registers it again.
        if reply.json().is_some_and(|v| v["error"] == "invalid_client") && !app.redirect_uri.is_empty() {
            let _ = store.remove(&client_name(&host));
        }
        let said = net::message_in(&reply.body);
        return Err(ConnectError::Remote { who: who.into(), reason: format!("the sign-in failed at the last step. {said}").trim_end().to_owned() });
    }
    let base = Saved {
        issuer: service.issuer,
        resource: service.resource,
        token_endpoint: service.token,
        client_id: app.client_id,
        client_secret: app.client_secret,
        auth_method: app.auth_method,
        scope,
        ..Default::default()
    };
    save(store, &saved_name(url), &read_tokens(who, &reply.json().unwrap_or_default(), &base)?)
}

fn challenge_of(verifier: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()))
}

fn register(who: &str, place: &str, redirect: &str, scopes: &[String], go: &dyn Fn() -> bool) -> Result<Registered> {
    let mut about = json!({
        "client_name": super::APP_TITLE,
        "application_type": "native",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "client_uri": "https://github.com/mohameodo/vouy",
    });
    if !scopes.is_empty() {
        about["scope"] = scopes.join(" ").into();
    }
    let reply = net::fetch(who, Request::post(place).json(&about).header("Accept", "application/json"), go)?;
    let answer = reply.json().unwrap_or_default();
    match answer["client_id"].as_str().filter(|_| reply.head.is_ok()) {
        Some(id) => {
            let secret = answer["client_secret"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            if let Some(s) = &secret {
                crate::redact::remember(s);
            }
            let fallback = if secret.is_some() { "client_secret_basic" } else { "none" };
            let method = answer["token_endpoint_auth_method"].as_str().unwrap_or(fallback).to_owned();
            Ok(Registered { client_id: id.into(), client_secret: secret, auth_method: method, redirect_uri: redirect.into() })
        }
        None => {
            let said = net::message_in(&reply.body);
            Err(ConnectError::Remote { who: who.into(), reason: format!("this app could not be registered for the sign-in. {said}").trim_end().to_owned() })
        }
    }
}

/// Waits until the browser comes back with an answer that belongs to this sign-in.
fn wait_for_browser(who: &str, listener: &TcpListener, state: &str, go: &dyn Fn() -> bool) -> Result<Vec<(String, String)>> {
    let until = Instant::now() + PATIENCE;
    loop {
        if !go() {
            return Err(ConnectError::Cancelled);
        }
        if Instant::now() > until {
            return Err(ConnectError::Refused(format!("The sign-in to {who} was not finished in the browser. Try again.")));
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(answer) = read_callback(stream, who, state) {
                    return Ok(answer);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn read_callback(mut stream: TcpStream, who: &str, state: &str) -> Option<Vec<(String, String)>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut head = vec![];
    let mut buffer = [0; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 32 << 10 {
        match stream.read(&mut buffer) {
            Ok(n) if n > 0 => head.extend_from_slice(&buffer[..n]),
            _ => break,
        }
    }
    let head = String::from_utf8_lossy(&head);
    let target = head.lines().next().and_then(|l| l.strip_prefix("GET "))?.split(' ').next().unwrap_or("").to_owned();
    let query = target.strip_prefix("/callback?").unwrap_or("");
    let fields: Vec<(String, String)> = query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (net::unpercent(k), net::unpercent(v))).collect();
    let has = |name: &str| fields.iter().any(|(k, _)| k == name);
    let ours = fields.iter().any(|(k, v)| k == "state" && v == state) && (has("code") || has("error"));
    let (status, text) = match (ours, has("error")) {
        (true, false) => ("200 OK", format!("You are signed in to {who}. You can close this page and go back to {}.", super::APP_TITLE)),
        (true, true) => ("200 OK", format!("The sign-in to {who} did not work. You can close this page and go back to {}.", super::APP_TITLE)),
        _ => ("400 Bad Request", "This page belongs to a sign-in that is no longer open.".to_owned()),
    };
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let page = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{}</title><body style=\"font:16px system-ui;max-width:32em;margin:20vh auto;padding:0 1em\"><p>{text}</p></body></html>",
        super::APP_TITLE
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    ours.then_some(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_as_in_the_standard() {
        // RFC 7636, appendix B.
        assert_eq!(challenge_of("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn reads_challenges() {
        let got = challenge(r#"Bearer realm="a, \"b\"", resource_metadata="https://x.test/m?a=b", error=insufficient_scope, scope="read write""#);
        let get = |n: &str| got.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
        assert_eq!(get("realm"), Some("a, \"b\""));
        assert_eq!(get("resource_metadata"), Some("https://x.test/m?a=b"));
        assert_eq!(get("error"), Some("insufficient_scope"));
        assert_eq!(get("scope"), Some("read write"));
        assert!(challenge("Bearer").is_empty() && challenge("").is_empty() && challenge("x=\"open").len() == 1);
    }

    #[test]
    fn places_and_limits() {
        assert_eq!(
            metadata_places("https://a.test/t1"),
            [
                "https://a.test/.well-known/oauth-authorization-server/t1",
                "https://a.test/.well-known/openid-configuration/t1",
                "https://a.test/t1/.well-known/openid-configuration"
            ]
        );
        assert_eq!(metadata_places("https://a.test").len(), 2);
        assert!(covers("https://a.test/mcp", "https://a.test/mcp/x?y"));
        assert!(covers("https://a.test", "https://a.test/mcp"));
        assert!(!covers("https://a.test/mcp", "https://a.test/mcp2"));
        assert!(check_step("https://a.test", "http://127.0.0.1/x").is_err());
        assert!(check_step("https://a.test", "http://b.test/x").is_err());
        assert!(check_step("http://127.0.0.1:1", "http://localhost:2/x").is_ok());
        assert!(check_step("http://127.0.0.1:1", "http://b.test/x").is_err());
    }
}
