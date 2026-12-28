//! Decides who may talk to the server: origin, host, token, and headers that repeat the body.

use super::parse::Head;
use crate::HttpOptions;
use crate::core::Core;
use crate::rpc::{Fault, HEADER_MISMATCH, clip};
use crate::state::{from_base64, same_secret};
use serde_json::{Map, Value};
use std::net::{IpAddr, SocketAddr};

/// Host name and port of an origin such as `http://localhost:3000`.
fn origin_parts(origin: &str) -> Option<(String, u16)> {
    let (scheme, rest) = origin.split_once("://")?;
    let default = match scheme {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    if rest.contains(['/', '@', '?', '#']) {
        return None;
    }
    host_parts(rest, default)
}

fn host_parts(host: &str, default: u16) -> Option<(String, u16)> {
    let (name, port) = match host.rfind(':') {
        Some(at) if !host[at..].contains(']') => (&host[..at], host[at + 1..].parse().ok()?),
        _ => (host, default),
    };
    let valid = name.starts_with('[') && name.ends_with(']') || !name.contains([':', '[', ']']);
    (valid && !name.is_empty()).then(|| (name.trim_end_matches('.').to_ascii_lowercase(), port))
}

fn is_loopback(name: &str) -> bool {
    name == "localhost" || address_of(name).is_some_and(|ip| ip.is_loopback())
}

fn address_of(name: &str) -> Option<IpAddr> {
    name.trim_start_matches('[').trim_end_matches(']').parse().ok()
}

pub fn origin_allowed(origin: &str, options: &HttpOptions) -> bool {
    let plain = |o: &str| o.trim_end_matches('/').to_ascii_lowercase();
    options.allowed_origins.iter().any(|o| o != "*" && plain(o) == plain(origin)) || origin_parts(origin).is_some_and(|(name, _)| is_loopback(&name))
}

/// A page on a foreign name that resolves to this machine still sends that name as the host.
pub fn host_allowed(host: &str, options: &HttpOptions, bound: SocketAddr) -> bool {
    let Some((name, port)) = host_parts(host, 80) else { return false };
    let own = is_loopback(&name) || !bound.ip().is_loopback() && address_of(&name).is_some_and(|ip| bound.ip().is_unspecified() || ip == bound.ip());
    own && port == bound.port() || options.allowed_origins.iter().filter_map(|o| origin_parts(o)).any(|(allowed, _)| allowed == name)
}

pub enum Access {
    /// With the name that [`crate::Keys`] gave to the holder of the token.
    Granted(Option<String>),
    Missing,
    Wrong,
}

pub fn access(head: &Head, options: &HttpOptions) -> Access {
    if options.token.is_none() && options.keys.is_none() {
        return Access::Granted(None);
    }
    let Some(given) = head.get("authorization") else { return Access::Missing };
    let Some(given) = given.split_once(' ').filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer")).map(|(_, given)| given.trim().to_owned()) else {
        return Access::Wrong;
    };
    if let Some(key) = options.keys.as_ref().and_then(|keys| (keys.0)(&given)) {
        return Access::Granted(Some(key));
    }
    match &options.token {
        Some(token) if same_secret(given.as_bytes(), token.as_bytes()) => Access::Granted(None),
        _ => Access::Wrong,
    }
}

/// Undoes the base64 form that clients use for values a header cannot hold.
fn decode(value: &str) -> Option<String> {
    if let Some(inner) = value.strip_prefix("=?base64?").and_then(|v| v.strip_suffix("?=")) {
        return String::from_utf8(from_base64(inner)?).ok();
    }
    value.bytes().all(|b| (0x20..0x7f).contains(&b) || b == b'\t').then(|| value.to_owned())
}

fn mismatch(text: String) -> Fault {
    Fault::new(HEADER_MISMATCH, text)
}

fn expect(head: &Head, name: &str, body: &str) -> Result<(), Fault> {
    let Some(given) = head.get(&name.to_ascii_lowercase()) else {
        return Err(mismatch(format!("The header {name} is missing. It must repeat the value in the body")));
    };
    match decode(&given) {
        Some(value) if value == body => Ok(()),
        Some(value) => Err(mismatch(format!("The header {name} is {} but the body says {}", clip(&value, 100), clip(body, 100)))),
        None => Err(mismatch(format!("The header {name} has characters that are not allowed, or base64 that is not valid"))),
    }
}

/// Checks the version header of a modern request.
pub fn check_version(head: &Head, stated: &str) -> Result<(), Fault> {
    expect(head, "MCP-Protocol-Version", stated)
}

/// Checks the other headers of a modern request against its body.
pub fn check_headers(head: &Head, core: &Core, method: &str, params: &Map<String, Value>) -> Result<(), Fault> {
    let method_header = head.get("mcp-method");
    if method_header.is_none() {
        return Err(mismatch("The header Mcp-Method is missing. It must repeat the method in the body".into()));
    }
    if method_header.as_deref() != Some(method) {
        return Err(mismatch(format!(
            "The header Mcp-Method is {} but the body says {}",
            clip(method_header.as_deref().unwrap_or(""), 100),
            clip(method, 100)
        )));
    }
    let key = match method {
        "tools/call" | "prompts/get" => "name",
        "resources/read" => "uri",
        "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
        _ => return Ok(()),
    };
    // Without the value in the body the request fails later with a clearer message.
    let Some(target) = params.get(key).and_then(Value::as_str) else { return Ok(()) };
    expect(head, "Mcp-Name", target)?;
    if method != "tools/call" {
        return Ok(());
    }
    for param in core.header_params(target) {
        let name = format!("Mcp-Param-{}", param.name);
        let arguments = params.get("arguments");
        let value = arguments.and_then(|a| param.path.iter().try_fold(a, |value, key| value.get(key))).filter(|v| !v.is_null());
        check_param(head, &name, value)?;
    }
    Ok(())
}

fn check_param(head: &Head, name: &str, value: Option<&Value>) -> Result<(), Fault> {
    let given = head.get(&name.to_ascii_lowercase());
    match value {
        None if given.is_some() => Err(mismatch(format!("The header {name} is set but the argument is not"))),
        Some(Value::String(text)) => expect(head, name, text),
        Some(Value::Bool(on)) => expect(head, name, if *on { "true" } else { "false" }),
        Some(Value::Number(number)) => {
            let same = given.as_deref().and_then(decode).and_then(|g| g.trim().parse::<f64>().ok()).is_some_and(|g| Some(g) == number.as_f64());
            if same { Ok(()) } else { expect(head, name, &number.to_string()) }
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(origins: &[&str]) -> HttpOptions {
        HttpOptions { allowed_origins: origins.iter().map(|o| (*o).to_owned()).collect(), ..HttpOptions::default() }
    }

    #[test]
    fn origins() {
        let own = options(&["https://app.example", "*", "tauri://localhost"]);
        for good in [
            "http://localhost",
            "http://localhost:3000",
            "https://127.0.0.1:5",
            "http://[::1]:80",
            "http://127.8.8.8",
            "https://app.example",
            "tauri://localhost",
        ] {
            assert!(origin_allowed(good, &own), "{good}");
        }
        for bad in [
            "null",
            "",
            "http://evil.example",
            "http://localhost.evil.example",
            "http://evil.example/localhost",
            "http://localhost@evil.example",
            "http://127.0.0.1.evil.example",
            "https://app.example.evil",
            "http://app.example",
            "file://localhost",
            "localhost",
            "http://[::1].evil",
            "http://[::2]",
        ] {
            assert!(!origin_allowed(bad, &own), "{bad}");
        }
    }

    #[test]
    fn hosts() {
        let local: SocketAddr = "127.0.0.1:4000".parse().unwrap();
        let own = options(&["https://app.example"]);
        for good in ["localhost:4000", "LOCALHOST:4000", "127.0.0.1:4000", "[::1]:4000", "app.example", "app.example:4000"] {
            assert!(host_allowed(good, &own, local), "{good}");
        }
        for bad in ["evil.example", "evil.example:4000", "localhost", "localhost:4001", "", ":4000", "192.168.1.5:4000", "localhost:4000:1", "::1:4000"] {
            assert!(!host_allowed(bad, &own, local), "{bad}");
        }
        assert!(host_allowed("localhost", &own, "127.0.0.1:80".parse().unwrap()));
        let lan: SocketAddr = "0.0.0.0:4000".parse().unwrap();
        assert!(host_allowed("192.168.1.5:4000", &own, lan) && !host_allowed("evil.example:4000", &own, lan));
    }

    #[test]
    fn header_values() {
        for (header, value) in [
            ("us-west1", "us-west1"),
            ("=?base64?SGVsbG8sIOS4lueVjA==?=", "Hello, 世界"),
            ("=?base64?IHBhZGRlZCA=?=", " padded "),
            ("=?base64?bGluZTEKbGluZTI=?=", "line1\nline2"),
            ("=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?=", "=?base64?literal?="),
            ("=?BASE64?SGVsbG8=?=", "=?BASE64?SGVsbG8=?="),
        ] {
            assert_eq!(decode(header).as_deref(), Some(value));
        }
        for bad in ["=?base64?SGVsbG8?=", "=?base64?SGVs!G8=?=", "=?base64?/w==?=", "caf\u{e9}", "\u{fffd}"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
