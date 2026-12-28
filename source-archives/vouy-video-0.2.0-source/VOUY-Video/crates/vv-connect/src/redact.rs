//! Removes keys and tokens from text before it is shown, logged or stored.

use parking_lot::RwLock;
use std::collections::BTreeSet;

const HIDDEN: &str = "[hidden]";
static KNOWN: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

/// Remembers a secret so that every later text loses it, in whatever form it appears.
pub(crate) fn remember(secret: &str) {
    let secret = secret.trim();
    if secret.len() < 6 {
        return;
    }
    let mut known = KNOWN.write();
    known.insert(secret.to_owned());
    for part in secret.split([':', ' ']).filter(|p| p.len() >= 12) {
        known.insert(part.to_owned());
    }
    let encoded = crate::net::percent(secret);
    if encoded != secret {
        known.insert(encoded);
    }
}

/// Remembers what the credential store holds: a plain key, or a sign-in as JSON.
pub(crate) fn remember_stored(value: &str) {
    match serde_json::from_str::<serde_json::Value>(value) {
        Ok(serde_json::Value::Object(map)) => {
            map.iter().filter(|(name, _)| names_a_secret(name)).filter_map(|(_, v)| v.as_str()).for_each(remember);
        }
        _ => remember(value),
    }
}

/// The text without known secrets and without anything that looks like a key, a token or a signed address.
pub fn redact(text: &str) -> String {
    let mut out = text.to_owned();
    {
        let known = KNOWN.read();
        let mut hits: Vec<&String> = known.iter().filter(|s| out.contains(s.as_str())).collect();
        hits.sort_by_key(|s| std::cmp::Reverse(s.len()));
        for secret in hits {
            out = out.replace(secret.as_str(), HIDDEN);
        }
    }
    patterns(&out)
}

const PREFIXES: &[&str] = &[
    "sk-",
    "sk_",
    "key_",
    "xai-",
    "r8_",
    "hf_",
    "ghp_",
    "gho_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "eyJ",
    "whsec_",
    "luma-",
];
const SCHEMES: &[&str] = &["bearer", "basic", "key", "token"];
const NAMES: &[&str] = &[
    "authorization",
    "x-api-key",
    "xi-api-key",
    "x-goog-api-key",
    "x-amz-signature",
    "x-amz-credential",
    "x-amz-security-token",
    "x-goog-signature",
    "x-goog-credential",
    "api_key",
    "api-key",
    "apikey",
    "access_token",
    "refresh_token",
    "id_token",
    "client_secret",
    "code_verifier",
    "password",
    "passwd",
    "secret",
    "signature",
    "token",
    "sig",
    "key",
    "code",
];

fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '+' | '/' | '=' | '%')
}

fn patterns(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // The name of the setting or header just before the current word, if it names a secret.
    let mut after_name = false;
    let mut after_scheme = false;
    while let Some(first) = rest.chars().next() {
        if !word(first) {
            out.push(first);
            if !matches!(first, ' ' | '"' | '\'' | ':' | '\\' | '\t') {
                after_name = false;
                after_scheme = false;
            }
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let end = rest.find(|c: char| !word(c)).unwrap_or(rest.len());
        let (token, tail) = rest.split_at(end);
        rest = tail;
        let lower = token.to_ascii_lowercase();
        if after_name && SCHEMES.contains(&lower.as_str()) {
            out.push_str(token);
            after_scheme = true;
            continue;
        }
        if (after_name && (tail_is_value(&out) || after_scheme)) || (after_scheme && token.len() >= 12) {
            out.push_str(HIDDEN);
            // Keys of the form id:secret.
            if let Some(more) = rest.strip_prefix(':') {
                rest = more.trim_start_matches(word);
            }
            after_name = false;
            after_scheme = false;
            continue;
        }
        after_scheme = matches!(lower.as_str(), "bearer" | "basic") || (lower == "key" && token == "Key");
        if let Some((name, value)) = token.split_once('=')
            && !value.is_empty()
            && NAMES.contains(&name.to_ascii_lowercase().trim_start_matches(['-', '/']))
        {
            out.push_str(name);
            out.push('=');
            out.push_str(HIDDEN);
            continue;
        }
        // "code: 400" is an error and "key: duration" a field, so those count only in addresses.
        after_name = NAMES.contains(&lower.trim_matches('-')) && !matches!(lower.as_str(), "code" | "key" | "sig" | "signature");
        if PREFIXES.iter().any(|p| token.starts_with(p)) && token.len() >= 16 {
            out.push_str(HIDDEN);
        } else {
            out.push_str(token);
        }
    }
    out
}

/// Whether the text so far ends in `name: ` or `"name":"`, so that the next word is a value and not prose.
fn tail_is_value(out: &str) -> bool {
    out.trim_end_matches([' ', '"', '\'', '\\', '\t']).ends_with([':', '='])
}

/// Whether a setting with this name should be kept in the credential store.
pub(crate) fn names_a_secret(name: &str) -> bool {
    let name = name.to_ascii_uppercase().replace('-', "_");
    if ["PUBLIC", "KEYBOARD", "KEYWORD", "MONKEY", "MAX_TOKENS"].iter().any(|s| name.contains(s))
        || ["URL", "ENDPOINT", "METHOD", "TYPE"].iter().any(|s| name.ends_with(s))
    {
        return false;
    }
    ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL", "AUTHORIZATION", "COOKIE"].iter().any(|s| name.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values_go_in_every_form() {
        remember("abc/def+ghi12345");
        let text = redact("sent abc/def+ghi12345 and abc%2Fdef%2Bghi12345");
        assert_eq!(text, "sent [hidden] and [hidden]");
        remember("id-1234567890:secret-0987654321");
        assert!(!redact("only secret-0987654321 here").contains("0987654321"));
    }

    #[test]
    fn looks_like_a_secret() {
        for (from, to) in [
            ("Authorization: Bearer abcdef123456789", "Authorization: Bearer [hidden]"),
            ("authorization: Key 12:34", "authorization: Key [hidden]"),
            ("http://127.0.0.1:9/cb?code=abc&state=x", "http://127.0.0.1:9/cb?code=[hidden]&state=x"),
            (r#"{"code":400,"token":"abc"}"#, r#"{"code":400,"token":"[hidden]"}"#),
            (r#"{"api_key":"zzz111","n":1}"#, r#"{"api_key":"[hidden]","n":1}"#),
            ("https://x.test/a?X-Amz-Signature=deadbeef&b=1", "https://x.test/a?X-Amz-Signature=[hidden]&b=1"),
            ("use sk-ant-abcdefghijklmnop now", "use [hidden] now"),
            ("a key frame and the token count: 12", "a key frame and the token count: 12"),
            ("The key was refused", "The key was refused"),
            ("press key 5 in 10 seconds", "press key 5 in 10 seconds"),
        ] {
            assert_eq!(redact(from), to);
        }
    }

    #[test]
    fn setting_names() {
        for yes in ["FAL_KEY", "Authorization", "GITHUB_TOKEN", "x-api-key", "DB_PASSWORD"] {
            assert!(names_a_secret(yes), "{yes}");
        }
        for no in ["VOUY_LOG", "PATH", "MAX_TOKENS", "KEYBOARD_LAYOUT", "token_endpoint"] {
            assert!(!names_a_secret(no), "{no}");
        }
    }
}
