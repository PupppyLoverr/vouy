use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::OnceLock;

use regex::Regex;

fn dir() -> PathBuf {
    crate::config::dir().join("crashes")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

struct ScrubRule {
    re: Regex,
    replacement: &'static str,
}

fn scrub_rules() -> &'static [ScrubRule] {
    static RULES: OnceLock<Vec<ScrubRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let specs: &[(&str, &str)] = &[
            // PEM private key blocks
            (r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----", "[REDACTED:private-key]"),
            // Vault v1 encrypted envelopes
            (r"enc:v1:[A-Za-z0-9_-]{8,}", "[REDACTED:vault]"),
            // OpenAI / Anthropic / OpenRouter / Stripe style sk- keys
            (r"\bsk-(?:proj-|ant-|or-v1-|live-|test-)?[A-Za-z0-9_-]{16,}\b", "[REDACTED:api-key]"),
            // GitHub personal/OAuth/fine-grained tokens
            (r"\b(?:ghp|gho|ghu|ghs|ghr|github_pat)_[A-Za-z0-9_]{16,}\b", "[REDACTED:github-token]"),
            // Google / Gemini API keys
            (r"\bAIza[0-9A-Za-z_-]{30,}\b", "[REDACTED:google-key]"),
            // AWS Access Key IDs
            (r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", "[REDACTED:aws-key]"),
            // Slack tokens
            (r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b", "[REDACTED:slack-token]"),
            // Telegram bot tokens (e.g. 123456789:AA...)
            (r"\b\d{8,12}:[A-Za-z0-9_-]{30,}\b", "[REDACTED:bot-token]"),
            // JWTs (header.payload.signature)
            (r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b", "[REDACTED:jwt]"),
            // Credentials embedded in URLs (http/https/socks5)
            (r"(?i)((?:https?|socks5h?)://[^/\s:@]+:)[^/\s@]+(@)", "${1}[REDACTED]${2}"),
            // HTTP Authorization header values
            (r#"(?i)(authorization["']?\s*[:=]\s*["']?(?:bearer|basic|token)\s+)[^\s"',;}\]]+"#, "${1}[REDACTED]"),
            // Standalone Bearer tokens
            (r"\b([Bb]earer\s+)[A-Za-z0-9._~+/=-]{12,}", "${1}[REDACTED]"),
            // Key-value secret fields in logs, JSON, or env dumps
            (
                r#"(?i)((?:x-api-key|api[-_]?key|access[-_]?token|refresh[-_]?token|client[-_]?secret|auth[-_]?token|bot[-_]?token|password|passwd|secret)["']?\s*[:=]\s*["']?)([^\s"',;}\]\n]{6,})"#,
                "${1}[REDACTED]",
            ),
        ];
        specs
            .iter()
            .filter_map(|(pat, replacement)| Regex::new(pat).ok().map(|re| ScrubRule { re, replacement }))
            .collect()
    })
}

/// Redacts API keys, bearer/OAuth/bot tokens, vault envelopes, URL credentials,
/// and common secret key-value patterns before crash reports are written or read.
pub fn scrub_secrets(input: &str) -> String {
    let mut current = Cow::Borrowed(input);
    for rule in scrub_rules() {
        if let Cow::Owned(replaced) = rule.re.replace_all(&current, rule.replacement) {
            current = Cow::Owned(replaced);
        }
    }
    current.into_owned()
}

fn write_private_text(path: &std::path::Path, text: &str) {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut file) = opts.open(path) {
        let _ = file.write_all(text.as_bytes());
    }
}

pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown".into());
        let raw_report = format!(
            "Vouy {}\n{} {}\nthread: {thread}\nat: {place}\nmessage: {message}\n\n{}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            std::backtrace::Backtrace::force_capture()
        );
        let sanitized = scrub_secrets(&raw_report);
        let _ = std::fs::create_dir_all(dir());
        write_private_text(&dir().join(format!("crash-{}.txt", now_secs())), &sanitized);
        previous(info);
    }));
}

pub fn latest() -> Option<(PathBuf, u64)> {
    let mut list: Vec<(PathBuf, u64)> = std::fs::read_dir(dir())
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let secs = name.strip_prefix("crash-")?.strip_suffix(".txt")?.parse().ok()?;
            Some((e.path(), secs))
        })
        .collect();
    list.sort_by_key(|(_, s)| *s);
    list.pop()
}

pub fn unseen() -> Option<(PathBuf, u64)> {
    let (path, secs) = latest()?;
    let seen = crate::db::pref("crash_seen").and_then(|v| v.as_u64()).unwrap_or(0);
    (secs > seen).then_some((path, secs))
}

pub fn mark_seen(secs: u64) {
    let _ = crate::db::set_pref("crash_seen", serde_json::json!(secs));
}

pub fn read(path: &std::path::Path) -> String {
    scrub_secrets(&std::fs::read_to_string(path).unwrap_or_default())
}

pub fn ago(secs: u64) -> String {
    let d = now_secs().saturating_sub(secs);
    match d {
        0..3600 => crate::tf!("{n} min ago", n = (d / 60).max(1)),
        3600..86400 => crate::tf!("{n} h ago", n = d / 3600),
        _ => crate::tf!("{n} days ago", n = d / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_api_keys_tokens_vault_envelopes_and_credentials() {
        let sample = "\
Vouy 0.1.48
thread: main
at: src/app.rs:42
message: request failed with Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcDEF1234567890
openai=sk-proj-abcdef1234567890ABCDEF1234567890
anthropic=sk-ant-api03-1234567890abcdef1234567890
vault=enc:v1:dGhpcy1pcy1hLXNlYWxlZC12YXVsdC1ibG9i
github=ghp_1234567890abcdefghijklmnopQRSTUV
google=AIzaSyDaGmWKa4JsXZ-HjGw7ISLn_3namBGqeQe
telegram=123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw
proxy=https://alice:superSecretPass@proxy.corp.local:8080/api
json={\"api_key\":\"my-secret-value-99\",\"refresh_token\":\"rt_secret_987654321\"}
Bearer standaloneTokenValue99887766
";
        let scrubbed = scrub_secrets(sample);
        for leaked in [
            "eyJhbGciOiJIUzI1NiJ9",
            "sk-proj-abcdef1234567890ABCDEF1234567890",
            "sk-ant-api03-1234567890abcdef1234567890",
            "enc:v1:dGhpcy1pcy1hLXNlYWxlZC12YXVsdC1ibG9i",
            "ghp_1234567890abcdefghijklmnopQRSTUV",
            "AIzaSyDaGmWKa4JsXZ-HjGw7ISLn_3namBGqeQe",
            "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw",
            "superSecretPass",
            "my-secret-value-99",
            "rt_secret_987654321",
            "standaloneTokenValue99887766",
        ] {
            assert!(!scrubbed.contains(leaked), "secret leaked in crash log: {leaked}\n{scrubbed}");
        }
        // Normal diagnostic metadata must stay readable.
        assert!(scrubbed.contains("thread: main"));
        assert!(scrubbed.contains("at: src/app.rs:42"));
        assert!(scrubbed.contains("proxy.corp.local:8080/api"));
    }

    #[test]
    fn scrubs_pem_private_keys() {
        let pem = "panic: -----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAtest\n-----END RSA PRIVATE KEY-----\ndone";
        let scrubbed = scrub_secrets(pem);
        assert!(!scrubbed.contains("MIIEowIBAAKCAQEAtest"));
        assert!(scrubbed.contains("[REDACTED:private-key]"));
        assert!(scrubbed.contains("done"));
    }
}
