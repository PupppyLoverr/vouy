//! Reads and writes server lists in the formats of Claude Desktop, Claude Code, Cursor, VS Code, Windsurf, Zed and Gemini CLI.

use super::http::check_address;
use crate::credentials::Store;
use crate::redact::names_a_secret;
use crate::{ConnectError, Endpoint, Result, Server};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// Reads every server in a text. The notes say what could not be taken over.
pub(crate) fn read(text: &str) -> Result<(Vec<Server>, Vec<String>)> {
    let bad = |why: &str| ConnectError::Invalid(format!("This is not a server list this app can read: {why}."));
    let value: Value = serde_json::from_str(&without_comments(text)).map_err(|e| bad(&format!("line {}, {}", e.line(), reason(&e))))?;
    let top = value.as_object().ok_or_else(|| bad("it must start with {"))?;
    let list = ["mcpServers", "servers", "context_servers", "mcp_servers"].iter().find_map(|k| top.get(*k)).or_else(|| value.pointer("/mcp/servers"));
    let one;
    let list = match list {
        Some(list) => list.as_object().ok_or_else(|| bad("the list of servers is empty"))?,
        // Some pages show only the inner part, or a single server without a name.
        None if is_server(&value) => {
            let command = top.get("command").and_then(Value::as_str).unwrap_or("server");
            let name = top.get("name").and_then(Value::as_str).map(str::to_owned);
            let from_url = address(top).map(super::host_of);
            one = Map::from_iter([(name.or(from_url).unwrap_or_else(|| command.to_owned()), value.clone())]);
            &one
        }
        None if !top.is_empty() && top.values().all(is_server) => top,
        None => return Err(bad("it has no \"mcpServers\"")),
    };
    let (mut servers, mut notes) = (vec![], vec![]);
    for (name, entry) in list {
        match read_server(name, entry, &mut notes) {
            Ok(server) => servers.push(server),
            Err(e) => notes.push(format!("{name} was left out: {e}")),
        }
    }
    for input in top.get("inputs").and_then(Value::as_array).into_iter().flatten() {
        if let Some(id) = input["id"].as_str() {
            notes.push(format!("Enter a value for \"{id}\" in Connections before you connect."));
        }
    }
    if servers.is_empty() {
        return Err(ConnectError::Invalid(if notes.is_empty() { "The list has no servers.".into() } else { notes.join(" ") }));
    }
    Ok((servers, notes))
}

fn reason(e: &serde_json::Error) -> &'static str {
    if e.is_eof() { "it stops in the middle" } else { "it is not valid JSON there" }
}

fn address(entry: &Map<String, Value>) -> Option<&str> {
    ["url", "httpUrl", "serverUrl", "uri"].iter().find_map(|k| entry.get(*k).and_then(Value::as_str)).filter(|u| !u.trim().is_empty())
}

fn is_server(value: &Value) -> bool {
    value.as_object().is_some_and(|m| m.get("command").is_some_and(|c| c.is_string() || c.is_object()) || address(m).is_some())
}

fn texts(value: Option<&Value>) -> BTreeMap<String, String> {
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    value.and_then(Value::as_object).into_iter().flatten().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), text(v))).collect()
}

fn read_server(name: &str, entry: &Value, notes: &mut Vec<String>) -> Result<Server> {
    let map = entry.as_object().ok_or_else(|| ConnectError::Invalid("it is not a server.".into()))?;
    let kind = map.get("type").or(map.get("transport")).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    if kind == "ws" || kind == "websocket" {
        return Err(ConnectError::Invalid("it uses WebSocket, which MCP does not define.".into()));
    }
    // Older Zed files put path, args and env inside "command".
    let nested = map.get("command").and_then(Value::as_object);
    let command = map.get("command").and_then(Value::as_str).or_else(|| nested?.get("path")?.as_str()).filter(|c| !c.trim().is_empty());
    let source = nested.unwrap_or(map);
    let endpoint = match (address(map), command) {
        (Some(url), None) => {
            check_address(url.trim())?;
            let headers = texts(map.get("headers").or(map.get("http_headers")).or(map.get("requestInit").and_then(|r| r.get("headers"))));
            let oauth = !headers.keys().any(|k| k.eq_ignore_ascii_case("authorization") || names_a_secret(k));
            Endpoint::Http { url: url.trim().to_owned(), headers, oauth: map.get("oauth").and_then(Value::as_bool).unwrap_or(oauth) }
        }
        (None, Some(command)) => {
            for (key, what) in [("cwd", "a working folder"), ("envFile", "a file with settings")] {
                if map.contains_key(key) {
                    notes.push(format!("{name} has {what} ({key}), which this app does not use."));
                }
            }
            let args =
                source.get("args").and_then(Value::as_array).into_iter().flatten().map(|a| a.as_str().map_or_else(|| a.to_string(), str::to_owned)).collect();
            Endpoint::Stdio { command: command.trim().to_owned(), args, env: texts(source.get("env")) }
        }
        (Some(_), Some(_)) => return Err(ConnectError::Invalid("it has both a command and an address.".into())),
        (None, None) => return Err(ConnectError::Invalid("it has neither a command nor an address.".into())),
    };
    if ["alwaysAllow", "autoApprove", "allowedTools"].iter().any(|k| map.get(*k).and_then(Value::as_array).is_some_and(|l| !l.is_empty())) {
        notes.push(format!("{name} came with tools that run without asking. They ask here until you allow them."));
    }
    let off = map.get("disabled").and_then(Value::as_bool).unwrap_or(false) || map.get("enabled").and_then(Value::as_bool) == Some(false);
    Ok(Server { name: name.trim().to_owned(), endpoint, enabled: !off, allowed_tools: vec![] })
}

/// Reads this app's own file, where the allowed tools are the user's choice.
pub(crate) fn read_own(text: &str) -> Result<Vec<(Server, Map<String, Value>)>> {
    let value: Value = serde_json::from_str(&without_comments(text))
        .map_err(|e| ConnectError::Invalid(format!("The server list has a mistake in line {}. Correct it or delete the file.", e.line())))?;
    let mut servers = vec![];
    for (name, entry) in value["mcpServers"].as_object().into_iter().flatten() {
        let Ok(mut server) = read_server(name, entry, &mut vec![]) else { continue };
        server.allowed_tools = entry["allowedTools"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
        servers.push((server, entry.as_object().cloned().unwrap_or_default()));
    }
    Ok(servers)
}

/// One entry for the file. Settings of other programs in `old` are kept.
pub(crate) fn entry(server: &Server, old: &Map<String, Value>) -> Map<String, Value> {
    let mut map = old.clone();
    for key in [
        "type",
        "transport",
        "command",
        "args",
        "env",
        "url",
        "httpUrl",
        "serverUrl",
        "uri",
        "headers",
        "http_headers",
        "oauth",
        "disabled",
        "enabled",
        "allowedTools",
    ] {
        map.remove(key);
    }
    let own = match &server.endpoint {
        Endpoint::Stdio { command, args, env } => json!({"type": "stdio", "command": command, "args": args, "env": env}),
        Endpoint::Http { url, headers, oauth } => json!({"type": "http", "url": url, "headers": headers, "oauth": oauth}),
    };
    map.extend(own.as_object().cloned().into_iter().flatten());
    map.insert("enabled".into(), server.enabled.into());
    map.insert("allowedTools".into(), json!(server.allowed_tools));
    map
}

/// Moves keys out of a server entry into the credential store and leaves a reference in their place.
pub(crate) fn hide_keys(server: &mut Server, store: &Store) -> Result<()> {
    let name = server.name.clone();
    let hide = |label: &str, value: &str| -> Result<String> {
        let place = format!("mcp.{name}.{label}");
        store.set(&place, value).map_err(|e| ConnectError::Invalid(format!("The key for {name} could not be saved: {e}.")))?;
        Ok(place)
    };
    let plain = |v: &str| !v.trim().is_empty() && !v.starts_with("credential:") && !v.contains("${");
    match &mut server.endpoint {
        Endpoint::Stdio { args, env, .. } => {
            for (key, value) in env.iter_mut().filter(|(k, v)| names_a_secret(k) && plain(v)) {
                *value = format!("credential:{}", hide(key, value)?);
            }
            let mut flag: Option<String> = None;
            for arg in args.iter_mut() {
                if let Some((name, value)) = arg.clone().split_once('=').filter(|(n, v)| n.starts_with('-') && names_a_secret(n) && plain(v)) {
                    *arg = format!("{name}=${{credential:{}}}", hide(name.trim_start_matches('-'), value)?);
                } else if let Some(name) = flag.take().filter(|_| !arg.starts_with('-') && plain(arg)) {
                    *arg = format!("credential:{}", hide(&name, arg)?);
                } else if arg.starts_with('-') && names_a_secret(arg) {
                    flag = Some(arg.trim_start_matches('-').to_owned());
                }
            }
        }
        Endpoint::Http { url, headers, .. } => {
            for (key, value) in headers.iter_mut().filter(|(k, v)| names_a_secret(k) && plain(v)) {
                // The word before the key stays readable, so that it is clear how the key is sent.
                *value = match value.split_once(' ').filter(|(scheme, key)| scheme.chars().all(|c| c.is_ascii_alphabetic()) && !key.trim().is_empty()) {
                    Some((scheme, secret)) => format!("{scheme} ${{credential:{}}}", hide(key, secret)?),
                    None => format!("credential:{}", hide(key, value)?),
                };
            }
            if let Some((base, query)) = url.clone().split_once('?') {
                let mut parts = vec![];
                for part in query.split('&') {
                    parts.push(match part.split_once('=').filter(|(n, v)| names_a_secret(n) && plain(v)) {
                        Some((name, value)) => format!("{name}=${{credential:{}}}", hide(name, value)?),
                        None => part.to_owned(),
                    });
                }
                *url = format!("{base}?{}", parts.join("&"));
            }
        }
    }
    Ok(())
}

/// Removes comments and trailing commas, which VS Code and Zed allow in their files.
fn without_comments(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}');
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    // Where an open comma stands in `out`, while only spaces followed it.
    let mut comma = None;
    while let Some(c) = chars.next() {
        if quoted {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('/', Some('/')) => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
                continue;
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push(c);
                    }
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                continue;
            }
            _ => {}
        }
        match c {
            '"' => {
                quoted = true;
                comma = None;
            }
            ',' => comma = Some(out.len()),
            '}' | ']' => {
                if let Some(at) = comma.take() {
                    out.remove(at);
                }
            }
            c if c.is_whitespace() => {}
            _ => comma = None,
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint<'a>(servers: &'a [Server], name: &str) -> &'a Endpoint {
        &servers.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name} is missing")).endpoint
    }

    #[test]
    fn every_known_shape() {
        let claude = r#"{"mcpServers": {
            "local": {"type": "stdio", "command": "npx", "args": ["-y", "cc0-library-mcp"], "env": {"LOG": "info", "N": 3}, "cwd": "/x", "autoApprove": ["search"]},
            "remote": {"type": "http", "url": "https://mcp.example.com/mcp", "headers": {"Authorization": "Bearer ${TOKEN:-x}"}},
            "old": {"type": "sse", "url": "https://mcp.example.com/sse", "disabled": true},
            "sockets": {"type": "ws", "url": "wss://x"},
            "open": {"url": "http://mcp.example.com/mcp"}
        }}"#;
        let (servers, notes) = read(claude).unwrap();
        assert_eq!(servers.len(), 3);
        assert!(servers.iter().all(|s| s.allowed_tools.is_empty()));
        match endpoint(&servers, "local") {
            Endpoint::Stdio { command, args, env } => {
                assert_eq!((command.as_str(), args.len(), env["N"].as_str()), ("npx", 2, "3"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(endpoint(&servers, "remote"), Endpoint::Http { oauth: false, headers, .. } if headers["Authorization"] == "Bearer ${TOKEN:-x}"));
        assert!(matches!(endpoint(&servers, "old"), Endpoint::Http { oauth: true, .. }));
        assert!(!servers.iter().find(|s| s.name == "old").unwrap().enabled);
        let notes = notes.join("\n");
        for part in ["sockets was left out", "open was left out", "cwd", "run without asking"] {
            assert!(notes.contains(part), "{part} is missing in {notes}");
        }

        let vscode = r#"{
            // comment, with "quotes"
            "inputs": [{"type": "promptString", "id": "vouy-token", "password": true},],
            "servers": { /* two
            lines */ "a": {"type": "http", "url": "http://127.0.0.1:7777/mcp", "headers": {"Authorization": "Bearer ${input:vouy-token}"}}, },
        }"#;
        let (servers, notes) = read(vscode).unwrap();
        assert!(matches!(endpoint(&servers, "a"), Endpoint::Http { url, .. } if url == "http://127.0.0.1:7777/mcp"));
        assert!(notes[0].contains("vouy-token"));

        for (text, name) in [
            (r#"{"mcpServers": {"w": {"serverUrl": "https://a.test/mcp"}}}"#, "w"),
            (r#"{"mcpServers": {"w": {"httpUrl": "https://a.test/mcp"}}}"#, "w"),
            (r#"{"context_servers": {"z": {"command": {"path": "/bin/x", "args": ["--stdio"]}}}}"#, "z"),
            (r#"{"mcp": {"servers": {"m": {"command": "x"}}}}"#, "m"),
            (r#"{"n": {"command": "x"}}"#, "n"),
            (r#"{"command": "uvx", "args": ["thing"]}"#, "uvx"),
            (r#"{"url": "https://a.test/mcp"}"#, "a.test"),
        ] {
            endpoint(&read(text).unwrap().0, name);
        }
    }

    #[test]
    fn says_what_is_wrong() {
        for (text, part) in [
            ("{\"mcpServers\": ", "stops in the middle"),
            ("{\n\"a\" 1}", "line 2"),
            ("[]", "start with {"),
            ("{\"x\": 1}", "mcpServers"),
            (r#"{"mcpServers": {}}"#, "no servers"),
        ] {
            let e = read(text).unwrap_err().to_string();
            assert!(e.contains(part), "{text}: {e}");
        }
    }

    #[test]
    fn keys_move_to_the_store() {
        let store = Store::open_with_key_file(crate::testing::folder("hide"));
        let text = r#"{"mcpServers": {
            "a": {"command": "x", "args": ["--api-key", "arg-secret-1", "--token=arg-secret-2", "--fast"], "env": {"FAL_KEY": "env-secret-1", "MODE": "x", "B_TOKEN": "${B}"}},
            "b": {"url": "https://a.test/mcp?api_key=url-secret-1&n=2", "headers": {"Authorization": "Key id-1:head-secret-1", "X-Api-Key": "head-secret-2"}}
        }}"#;
        let (mut servers, _) = read(text).unwrap();
        servers.iter_mut().for_each(|s| hide_keys(s, &store).unwrap());
        let shown = servers.iter().map(|s| Value::Object(entry(s, &Map::new())).to_string()).collect::<String>();
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("Key ${credential:mcp.b.Authorization}") && shown.contains("n=2") && shown.contains("\"MODE\":\"x\"") && shown.contains("${B}"));
        assert_eq!(store.get("mcp.a.FAL_KEY").as_deref(), Some("env-secret-1"));
        assert_eq!(store.get("mcp.a.token").as_deref(), Some("arg-secret-2"));
        assert_eq!(store.get("mcp.b.Authorization").as_deref(), Some("id-1:head-secret-1"));
        assert_eq!(store.names().len(), 6);
        let before = servers.clone();
        servers.iter_mut().for_each(|s| hide_keys(s, &store).unwrap());
        assert_eq!(before, servers, "a second save changes nothing");
    }
}
