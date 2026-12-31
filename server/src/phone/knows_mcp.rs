use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::time::timeout;

use super::{Place, edit_json, edit_json_in, engine, plain_line, project, projects, read_json, run, text, vouy};
use crate::WsIdentity;
use crate::phone::{Answer, Live, helper};

struct Item {
    id: &'static str,
    title: &'static str,
    about: &'static str,
    group: &'static str,
    url: &'static str,
}

const fn c(id: &'static str, title: &'static str, about: &'static str, group: &'static str, url: &'static str) -> Item {
    Item { id, title, about, group, url }
}

const CATALOGUE: [Item; 42] = [
    c("github", "GitHub", "Issues and pull requests", "Developer", "https://api.githubcopilot.com/mcp/"),
    c("notion", "Notion", "Pages and notes", "Productivity", "https://mcp.notion.com/mcp"),
    c("linear", "Linear", "Issues and plans", "Developer", "https://mcp.linear.app/mcp"),
    c("slack", "Slack", "Messages and channels", "Communication", "https://mcp.slack.com/mcp"),
    c("figma", "Figma", "Designs and frames", "Design", "https://mcp.figma.com/mcp"),
    c("sentry", "Sentry", "Errors and crashes", "Developer", "https://mcp.sentry.dev/mcp"),
    c("atlassian", "Atlassian", "Jira issues and Confluence pages", "Developer", "https://mcp.atlassian.com/v2/mcp"),
    c("cloudflare", "Cloudflare", "Workers, pages and DNS", "Developer", "https://bindings.mcp.cloudflare.com/mcp"),
    c("canva", "Canva", "Designs and brand kits", "Design", "https://mcp.canva.com/mcp"),
    c("webflow", "Webflow", "Sites and content", "Design", "https://mcp.webflow.com/mcp"),
    c("intercom", "Intercom", "Customer chats", "Communication", "https://mcp.intercom.com/mcp"),
    c("stripe", "Stripe", "Payments and customers", "Business and operations", "https://mcp.stripe.com"),
    c("hubspot", "HubSpot", "Contacts and deals", "Business and operations", "https://mcp.hubspot.com/anthropic"),
    c("asana", "Asana", "Tasks and projects", "Business and operations", "https://mcp.asana.com/v2/mcp"),
    c("supabase", "Supabase", "Databases and auth", "Data", "https://mcp.supabase.com/mcp"),
    c("datadog", "Datadog", "Metrics and logs", "Data", "https://mcp.datadoghq.com/v1/mcp"),
    c("gmail", "Gmail", "Read and write email", "Communication", ""),
    c("gitlab", "GitLab", "Projects and merge requests", "Developer", ""),
    c("jira", "Jira", "Issues and boards", "Developer", ""),
    c("lovable", "Lovable", "Apps it builds", "Developer", ""),
    c("nvidia", "NVIDIA", "Models and tools", "Developer", ""),
    c("21st", "21st.dev", "Interface parts", "Developer", ""),
    c("adobe", "Adobe", "Pictures and documents", "Design", ""),
    c("discord", "Discord", "Servers and channels", "Communication", ""),
    c("telegram", "Telegram", "Chats and bots", "Communication", ""),
    c("whatsapp", "WhatsApp", "Chats", "Communication", ""),
    c("zapier", "Zapier", "Automations", "Business and operations", ""),
    c("shopify", "Shopify", "Shops and orders", "Business and operations", ""),
    c("paperclip", "Paperclip", "Company tasks", "Business and operations", ""),
    c("airtable", "Airtable", "Bases and records", "Data", ""),
    c("googledrive", "Google Drive", "Files and folders", "Productivity", ""),
    c("googlecalendar", "Google Calendar", "Events and invites", "Productivity", ""),
    c("dropbox", "Dropbox", "Files and folders", "Productivity", ""),
    c("box", "Box", "Files and folders", "Productivity", ""),
    c("trello", "Trello", "Boards and cards", "Productivity", ""),
    c("zoom", "Zoom", "Meetings", "Productivity", ""),
    c("airbnb", "Airbnb", "Places to stay", "Travel", ""),
    c("uber", "Uber", "Rides", "Travel", ""),
    c("booking", "Booking", "Hotels", "Travel", ""),
    c("googlemaps", "Google Maps", "Places and routes", "Travel", ""),
    c("spotify", "Spotify", "Music and playlists", "Life", ""),
    c("context7", "Context7", "Docs for code libraries", "Developer", "https://mcp.context7.com/mcp"),
];

pub fn slug(title: &str) -> String {
    let dashed: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    dashed.split_whitespace().collect::<Vec<_>>().join("-").chars().take(40).collect::<String>().trim_end_matches('-').to_string()
}

fn known(name: &str) -> Option<&'static Item> {
    CATALOGUE.iter().find(|i| i.id == name)
}

fn here(at: &Place, p: &str) -> Result<PathBuf, String> {
    if p.is_empty() { Ok(at.work.clone()) } else { project(at, p) }
}

fn mcp(at: &Place, cwd: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = engine(at, cwd);
    c.arg("mcp").args(args);
    run(c)
}

fn listing(at: &Place, cwd: &Path) -> Result<Vec<Value>, String> {
    let said = mcp(at, cwd, &["list", "--json"])?;
    serde_json::from_str::<Value>(said.trim()).ok().and_then(|v| v["servers"].as_array().cloned()).ok_or_else(|| "The connector list can't be read.".to_string())
}

fn listed(at: &Place, cwd: &Path) -> Vec<Value> {
    listing(at, cwd).unwrap_or_default()
}

fn state(s: &Value) -> &'static str {
    match s["status"].as_str().unwrap_or_default() {
        "ready" => "ready",
        "idle" if s["login"] == "saved" || s["tools"].is_u64() => "ready",
        "idle" | "connecting" | "retrying" => "idle",
        "needs_login" => "needs_login",
        "waiting_for_approval" => "waiting",
        "disabled" | "rejected" => "off",
        _ => "failed",
    }
}

fn rule(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') { c } else { '_' }).collect();
    format!("mcp_{}_*", if clean.is_empty() { "server" } else { &clean })
}

fn shown(at: &Place, s: &Value, place: Option<&str>) -> Value {
    let name = s["name"].as_str().unwrap_or_default();
    let file = read_json(Path::new(s["file"].as_str().unwrap_or_default()));
    let entry = &file["mcpServers"][name];
    let ask = read_json(&vouy(at).join("settings.json"))["permission"][rule(name)]["*"] == "ask";
    let item = known(name);
    let address = entry["url"].as_str().map(|u| u.split(['?', '#']).next().unwrap_or_default().to_string());
    let error = s["error"].as_str().or(s["tools_error"].as_str()).map(plain_line);
    json!({
        "name": name, "title": item.map_or(name, |i| i.title), "about": item.map_or_else(|| address.clone().unwrap_or_else(|| entry["command"].as_str().unwrap_or_default().to_string()), |i| i.about.to_string()),
        "icon": item.map(|i| i.id), "state": state(s), "tools": s["tools"].as_u64(), "where": place.unwrap_or("everywhere"), "project": place,
        "kind": if s["transport"] == "http" { "address" } else { "command" }, "address": address,
        "on": entry["enabled"].as_bool() != Some(false) && state(s) != "off", "ask": ask, "error": error,
    })
}

fn connectors(at: &Place) -> Answer {
    let mut items: Vec<Value> = listing(at, &at.work)?.iter().filter(|s| s["source"] != "project").map(|s| shown(at, s, None)).collect();
    for (name, dir) in projects(at).into_iter().filter(|(_, d)| d.join(".mcp.json").is_file()) {
        items.extend(listed(at, &dir).iter().filter(|s| s["source"] == "project").map(|s| shown(at, s, Some(&name))));
    }
    let have: Vec<&str> = items.iter().filter_map(|i| i["name"].as_str()).collect();
    let popular: Vec<Value> = CATALOGUE.iter().filter(|i| !have.contains(&i.id)).map(|i| json!({"id": i.id, "title": i.title, "about": i.about, "icon": i.id, "group": i.group, "can": !i.url.is_empty()})).collect();
    Ok(json!({"count": CATALOGUE.len(), "items": items, "popular": popular}))
}

fn found(q: &str) -> Vec<&'static Item> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut hits: Vec<(&Item, bool)> = CATALOGUE
        .iter()
        .filter(|i| {
            let all = format!("{} {} {} {}", i.id, i.title, i.about, i.group).to_lowercase();
            words.iter().all(|w| all.contains(w.as_str()))
        })
        .map(|i| (i, words.first().is_some_and(|w| i.title.to_lowercase().starts_with(w.as_str()))))
        .collect();
    hits.sort_by_key(|(i, first)| (!first, i.title.to_lowercase()));
    hits.into_iter().map(|(i, _)| i).collect()
}

fn catalogue(at: &Place, ask: &Value) -> Answer {
    let mut have: Vec<String> = listing(at, &at.work)?.iter().filter(|s| s["source"] != "project").filter_map(|s| s["name"].as_str().map(str::to_string)).collect();
    for (_, dir) in projects(at).into_iter().filter(|(_, d)| d.join(".mcp.json").is_file()) {
        have.extend(listed(at, &dir).iter().filter(|s| s["source"] == "project").filter_map(|s| s["name"].as_str().map(str::to_string)));
    }
    let q: String = text(ask, "q").chars().take(100).collect();
    let items: Vec<Value> = found(&q)
        .into_iter()
        .map(|i| json!({"id": i.id, "title": i.title, "about": i.about, "icon": i.id, "group": i.group, "can": !i.url.is_empty(), "added": have.iter().any(|h| h == i.id)}))
        .collect();
    Ok(json!({"count": CATALOGUE.len(), "q": q, "items": items}))
}

fn ask_rule(at: &Place, name: &str, on: bool) -> Result<(), String> {
    let path = vouy(at).join("settings.json");
    if !on && read_json(&path)["permission"][rule(name)].is_null() {
        return Ok(());
    }
    edit_json(&path, "settings.lock", |v| {
        if on {
            if !v["permission"].is_object() {
                v["permission"] = json!({});
            }
            v["permission"][rule(name)] = json!({"*": "ask"});
        } else if let Some(p) = v["permission"].as_object_mut() {
            p.remove(&rule(name));
        }
        Ok(())
    })
}

fn safe_address(a: &str) -> bool {
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"].iter().any(|p| a.starts_with(p));
    (a.starts_with("https://") || local) && a.len() < 2048 && !a.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn add(at: &Place, ask: &Value) -> Answer {
    let name = slug(text(ask, "title"));
    if name.is_empty() {
        return Err("Give the connector a name with letters or digits.".into());
    }
    let place = text(ask, "project");
    let dir = here(at, place)?;
    if listed(at, &dir).iter().any(|s| s["name"] == name.as_str()) {
        return Err("There is a connector with this name already.".into());
    }
    let scope = if place.is_empty() { "--global" } else { "--project" };
    let address = text(ask, "address");
    let command = text(ask, "command");
    let mut args: Vec<String> = vec!["add".into(), scope.into()];
    if !address.is_empty() {
        if !safe_address(address) {
            return Err("Use an https address.".into());
        }
        args.extend(["--no-login".into(), name.clone(), address.into()]);
    } else if !command.is_empty() {
        let extra: Vec<String> = ask["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_string)).collect();
        if extra.len() > 50 || extra.iter().any(|a| a.len() > 1000) || command.len() > 1000 {
            return Err("That command is too long.".into());
        }
        args.extend([name.clone(), "--".into(), command.into()]);
        args.extend(extra);
    } else {
        return Err("Give an address or a command.".into());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    mcp(at, &dir, &refs)?;
    if !place.is_empty() {
        mcp(at, &dir, &["approve", &name])?;
    }
    ask_rule(at, &name, ask["ask"].as_bool().unwrap_or(false))?;
    let st = listed(at, &dir).iter().find(|s| s["name"] == name.as_str()).map(state).unwrap_or("idle");
    Ok(json!({"name": name, "state": st, "needs_login": st == "needs_login" || (!address.is_empty() && st != "ready")}))
}

fn named(at: &Place, ask: &Value) -> Result<(String, PathBuf, Value), String> {
    let name = text(ask, "name");
    if name.is_empty() || name.starts_with('-') || name.len() > 100 {
        return Err("That connector isn't there anymore.".into());
    }
    let dir = here(at, text(ask, "project"))?;
    let found = listed(at, &dir).into_iter().find(|s| s["name"] == name).ok_or("That connector isn't there anymore.")?;
    Ok((name.to_string(), dir, found))
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "connectors" => connectors(at),
        "catalogue" => catalogue(at, ask),
        "connector_add" => add(at, ask),
        "connector_test" => {
            let (name, dir, _) = named(at, ask)?;
            let shown = mcp(at, &dir, &["show", &name, "--json"]);
            let v: Value = shown.as_deref().ok().and_then(|t| serde_json::from_str(t.trim()).ok()).unwrap_or(Value::Null);
            let s = if v["server"].is_object() { v["server"].clone() } else { v.clone() };
            let error = shown.err().or_else(|| s["error"].as_str().map(plain_line));
            let st = if error.is_some() && s["status"].is_null() { "failed" } else { state(&s) };
            Ok(json!({"name": name, "state": st, "tools": s["tools"].as_u64().or_else(|| s["tools"].as_array().map(|t| t.len() as u64)), "error": error}))
        }
        "connector_set" => {
            let on = ask["on"].as_bool().ok_or("Say whether to turn it on or off.")?;
            let (name, _, s) = named(at, ask)?;
            let file = PathBuf::from(s["file"].as_str().unwrap_or_default());
            if !file.is_absolute() || !file.is_file() {
                return Err("That connector's settings can't be found.".into());
            }
            edit_json_in(&file, &vouy(at), "mcp.lock", |v| {
                let entry = v["mcpServers"].get_mut(&name).and_then(Value::as_object_mut).ok_or("That connector isn't there anymore.")?;
                if on {
                    entry.remove("enabled");
                } else {
                    entry.insert("enabled".into(), json!(false));
                }
                Ok(())
            })?;
            Ok(json!({}))
        }
        "connector_ask" => {
            let (name, _, _) = named(at, ask)?;
            ask_rule(at, &name, ask["on"].as_bool().ok_or("Say whether Vouy should ask.")?).map(|()| json!({}))
        }
        "connector_remove" => {
            let (name, dir, s) = named(at, ask)?;
            let scope = if s["source"] == "project" { "--project" } else { "--global" };
            mcp(at, &dir, &["remove", scope, &name])?;
            ask_rule(at, &name, false).map(|()| json!({}))
        }
        _ => Err(crate::phone::unknown()),
    }
}

struct Login {
    child: Child,
    stdin: Option<ChildStdin>,
    out: BufReader<ChildStdout>,
    started: Instant,
}

static LOGINS: LazyLock<Mutex<HashMap<String, Login>>> = LazyLock::new(Mutex::default);
const LOGIN_TIME: Duration = Duration::from_secs(600);

fn owner(who: &WsIdentity) -> String {
    match who {
        WsIdentity::GateKey(_) => String::new(),
        WsIdentity::OrgUser(u) => u.id.clone(),
    }
}

fn take(key: &str) -> Option<Login> {
    let mut all = LOGINS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|_, l| l.started.elapsed() < LOGIN_TIME);
    all.remove(key)
}

fn keep(key: String, login: Login) {
    LOGINS.lock().unwrap_or_else(|e| e.into_inner()).insert(key, login);
    tokio::spawn(async {
        tokio::time::sleep(LOGIN_TIME + Duration::from_secs(1)).await;
        LOGINS.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, l| l.started.elapsed() < LOGIN_TIME);
    });
}

fn no_login_needed(said: &str) -> bool {
    said.contains("couldn't find how to sign in") || said.contains("doesn't need") || said.contains("no login")
}

async fn start(at: &Live, name: &str, place: &str) -> Answer {
    if name.is_empty() || name.starts_with('-') || name.len() > 100 {
        return Err("That connector isn't there anymore.".into());
    }
    let key = format!("{}/{name}", owner(&at.who));
    drop(take(&key));
    let cwd = if place.is_empty() { at.server.config.work.clone() } else { project(&Place { home: at.server.config.home(), work: at.server.config.work.clone() }, place)? };
    let mut c = at.server.config.command(&at.server.config.engine);
    c.args(["mcp", "login", "--no-browser", name]).current_dir(cwd).env("NO_COLOR", "1").kill_on_drop(true);
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|_| "The Vouy engine can't be started on this server.".to_string())?;
    let stdin = child.stdin.take();
    let mut out = BufReader::new(child.stdout.take().ok_or("The sign-in didn't start.")?);
    let mut seen = String::new();
    let found = timeout(Duration::from_secs(30), async {
        let mut line = String::new();
        loop {
            line.clear();
            if out.read_line(&mut line).await.unwrap_or(0) == 0 {
                return None;
            }
            seen.push_str(&line);
            let t = line.trim();
            if t.starts_with("https://") || t.starts_with("http://") {
                return Some(t.to_string());
            }
        }
    })
    .await
    .ok()
    .flatten();
    if let Some(url) = found {
        keep(key, Login { child, stdin, out, started: Instant::now() });
        return Ok(json!({"name": name, "url": url, "state": "needs_login"}));
    }
    let _ = child.start_kill();
    let done = timeout(Duration::from_secs(5), child.wait_with_output()).await.ok().and_then(Result::ok);
    let err = done.as_ref().map(|o| String::from_utf8_lossy(&o.stderr).into_owned()).unwrap_or_default();
    if done.as_ref().is_some_and(|o| o.status.success()) || seen.contains("Signed in") {
        return Ok(json!({"name": name, "url": null, "state": "ready"}));
    }
    if no_login_needed(&err) {
        let test = helper(at, "knows.connector_test", &json!({"name": name, "project": place})).await?;
        if test["state"] == "ready" {
            return Ok(json!({"name": name, "url": null, "state": "ready"}));
        }
        return Err(format!("Vouy couldn't reach {} to sign in. Check that this server can reach it, then try again.", known(name).map_or(name, |i| i.title)));
    }
    Err(err.lines().map(str::trim).rfind(|l| !l.is_empty()).map_or_else(|| "The sign-in didn't start.".to_string(), plain_line))
}

async fn finish(at: &Live, ask: &Value) -> Answer {
    let name = text(ask, "name");
    let mut login = take(&format!("{}/{name}", owner(&at.who))).ok_or("This sign-in ended. Start it again.")?;
    let address = text(ask, "address");
    if !address.is_empty() {
        if address.len() > 4096 || address.chars().any(char::is_control) || !(address.starts_with("http://") || address.starts_with("https://")) {
            return Err("That address doesn't look like the end of a sign-in.".into());
        }
        if let Some(stdin) = login.stdin.as_mut() {
            let _ = stdin.write_all(format!("{address}\n").as_bytes()).await;
            let _ = stdin.flush().await;
        }
    }
    let Ok(status) = timeout(Duration::from_secs(60), login.child.wait()).await else {
        if address.is_empty() {
            login.started = Instant::now();
            keep(format!("{}/{name}", owner(&at.who)), login);
            return Err("The sign-in hasn't come back yet.".into());
        }
        return Err("The sign-in didn't finish. Start it again.".into());
    };
    let mut rest = String::new();
    let _ = timeout(Duration::from_secs(2), login.out.read_to_string(&mut rest)).await;
    let mut err = String::new();
    if let Some(mut e) = login.child.stderr.take() {
        let _ = timeout(Duration::from_secs(2), e.read_to_string(&mut err)).await;
    }
    if status.is_ok_and(|s| s.success()) {
        at.tell("knows");
        return Ok(json!({"name": name, "state": "ready"}));
    }
    Err(err.lines().map(str::trim).rfind(|l| !l.is_empty()).map_or_else(|| "The sign-in didn't work.".to_string(), plain_line))
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    match verb {
        "connect" => {
            let item = known(text(ask, "connector")).ok_or("That connector isn't in the list.")?;
            if item.url.is_empty() {
                return Err(format!("{} can't be connected from here yet. Add it as your own connector if you have its address.", item.title));
            }
            let have = helper(at, "knows.connectors", &json!({})).await?;
            let fresh = !have["items"].as_array().into_iter().flatten().any(|s| s["name"] == item.id);
            if fresh {
                helper(at, "knows.connector_add", &json!({"title": item.id, "address": item.url})).await?;
            }
            let done = start(at, item.id, "").await;
            if fresh && done.is_err() {
                let _ = helper(at, "knows.connector_remove", &json!({"name": item.id})).await;
            }
            done
        }
        "login" => start(at, text(ask, "name"), text(ask, "project")).await,
        "login_finish" => finish(at, ask).await,
        _ => Err(crate::phone::unknown()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connectors_get_plain_names_and_states() {
        assert_eq!(slug("Rain data"), "rain-data");
        assert_eq!(slug("../x"), "x");
        assert_eq!(slug("-rm"), "rm");
        assert_eq!(CATALOGUE.len(), 42);
        assert_eq!(found("").len(), 42);
        assert_eq!(found("no")[0].id, "notion");
        assert!(found("files folders").iter().any(|i| i.id == "dropbox") && found("files folders").iter().all(|i| i.group == "Productivity"));
        assert!(found("travel").iter().any(|i| i.id == "uber"));
        assert!(found("zzzz").is_empty());
        assert!(CATALOGUE.iter().all(|i| slug(i.id) == i.id));
        assert_eq!(state(&json!({"status": "idle", "login": "saved"})), "ready");
        assert_eq!(state(&json!({"status": "idle", "login": null, "tools": null})), "idle");
        assert_eq!(state(&json!({"status": "waiting_for_approval"})), "waiting");
        assert_eq!(state(&json!({"status": "missing_env"})), "failed");
        assert!(safe_address("https://rain.example.com/mcp") && safe_address("http://127.0.0.1:9/mcp"));
        assert!(!safe_address("http://rain.example.com/mcp") && !safe_address("https://a b") && !safe_address("file:///etc/passwd"));
        assert!(no_login_needed("Couldn't sign in to x: vouy couldn't find how to sign in to it."));
    }
}
