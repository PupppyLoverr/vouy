//! Random ids, the bearer token check and the signed state that travels through the client between two rounds of a call.

use crate::rpc::Fault;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

const LIFETIME: u64 = 3600;

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system has no random numbers");
    bytes
}

/// 32 hexadecimal digits from the system's random source.
pub fn random_id() -> String {
    random::<16>().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text).ok()
}

/// Compares digests, so the time does not depend on how much of the token was right.
pub fn same_secret(a: &[u8], b: &[u8]) -> bool {
    let (a, b) = (Sha256::digest(a), Sha256::digest(b));
    std::hint::black_box(a.iter().zip(b.iter()).fold(0u8, |sum, (x, y)| sum | (x ^ y))) == 0
}

/// Signs the state of an unfinished call. The key lives as long as the server.
pub struct Signer {
    key: [u8; 32],
}

impl Signer {
    pub fn new() -> Self {
        Signer { key: random() }
    }

    fn mac(&self, payload: &str) -> Hmac<Sha256> {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.key).expect("any key length works");
        mac.update(payload.as_bytes());
        mac
    }

    /// Packs the answers so far. `call` ties the token to one request.
    pub fn seal(&self, call: &str, answers: &Map<String, Value>) -> String {
        let state = json!({"exp": now() + LIFETIME, "call": call, "answers": answers, "nonce": random_id()});
        let payload = URL_SAFE_NO_PAD.encode(state.to_string());
        let tag = URL_SAFE_NO_PAD.encode(self.mac(&payload).finalize().into_bytes());
        format!("{payload}.{tag}")
    }

    pub fn open(&self, token: &str, call: &str) -> Result<Map<String, Value>, Fault> {
        self.open_at(token, call, now())
    }

    fn open_at(&self, token: &str, call: &str, now: u64) -> Result<Map<String, Value>, Fault> {
        let bad = || Fault::params("requestState is not valid. Send the call again without it");
        let (payload, tag) = token.split_once('.').ok_or_else(bad)?;
        let tag = URL_SAFE_NO_PAD.decode(tag).map_err(|_| bad())?;
        self.mac(payload).verify_slice(&tag).map_err(|_| bad())?;
        let state: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).map_err(|_| bad())?).map_err(|_| bad())?;
        if state["call"] != call {
            return Err(Fault::params("requestState belongs to another call. Repeat the call with the same arguments, or start without it"));
        }
        if state["exp"].as_u64().is_none_or(|end| end < now) {
            return Err(Fault::params("requestState has expired. Send the call again without it"));
        }
        match state {
            Value::Object(mut map) => match map.remove("answers") {
                Some(Value::Object(answers)) => Ok(answers),
                _ => Err(bad()),
            },
            _ => Err(bad()),
        }
    }
}

/// Identifies a request by its method and parameters, whatever the order of the keys.
pub fn call_digest(method: &str, params: &Map<String, Value>) -> String {
    let mut text = String::from(method);
    for (key, value) in sorted(params) {
        if !matches!(key.as_str(), "_meta" | "inputResponses" | "requestState") {
            text.push('\n');
            text.push_str(&Value::from(key.as_str()).to_string());
            canonical(value, &mut text);
        }
    }
    URL_SAFE_NO_PAD.encode(Sha256::digest(text))
}

fn sorted(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by_key(|(key, _)| *key);
    entries
}

fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            out.push('{');
            for (key, value) in sorted(map) {
                out.push_str(&Value::from(key.as_str()).to_string());
                out.push(':');
                canonical(value, out);
                out.push(',');
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for item in items {
                canonical(item, out);
                out.push(',');
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// ISO 8601 in UTC with milliseconds.
pub fn timestamp(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let (seconds, millis) = (since.as_secs(), since.subsec_millis());
    let days = (seconds / 86400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z", seconds / 3600 % 24, seconds / 60 % 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn answers() -> Map<String, Value> {
        json!({"name": {"action": "accept", "content": {"name": "Ada"}}}).as_object().unwrap().clone()
    }

    #[test]
    fn state_round_trip() {
        let signer = Signer::new();
        let token = signer.seal("call-1", &answers());
        assert_eq!(signer.open(&token, "call-1").unwrap(), answers());
        assert_ne!(token, signer.seal("call-1", &answers()), "each token is unique");
    }

    #[test]
    fn state_rejects_changes_other_calls_and_old_tokens() {
        let signer = Signer::new();
        let token = signer.seal("call-1", &answers());
        for at in 0..token.len() {
            let mut bytes = token.clone().into_bytes();
            bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
            let changed = String::from_utf8(bytes).unwrap();
            assert!(signer.open(&changed, "call-1").is_err(), "position {at}");
        }
        assert!(signer.open(&token, "call-2").unwrap_err().message.contains("another call"));
        assert!(Signer::new().open(&token, "call-1").is_err());
        assert!(signer.open_at(&token, "call-1", now() + LIFETIME + 5).unwrap_err().message.contains("expired"));
        for junk in ["", ".", "a.b", "é", &format!("{token}x")] {
            assert!(signer.open(junk, "call-1").is_err());
        }
    }

    #[test]
    fn digest_ignores_key_order_and_the_retry_fields() {
        let map = |text: &str| serde_json::from_str::<Map<String, Value>>(text).unwrap();
        let a = call_digest("tools/call", &map(r#"{"name":"x","arguments":{"a":1,"b":[1,2]},"_meta":{"progressToken":1}}"#));
        let b = call_digest("tools/call", &map(r#"{"requestState":"q","inputResponses":{},"arguments":{"b":[1,2],"a":1},"name":"x"}"#));
        assert_eq!(a, b);
        assert_ne!(a, call_digest("tools/call", &map(r#"{"name":"x","arguments":{"a":2,"b":[1,2]}}"#)));
        assert_ne!(a, call_digest("prompts/get", &map(r#"{"name":"x","arguments":{"a":1,"b":[1,2]}}"#)));
    }

    #[test]
    fn secrets_and_times() {
        assert!(same_secret(b"token", b"token"));
        assert!(!same_secret(b"token", b"tokem") && !same_secret(b"token", b"") && !same_secret(b"token", b"token2"));
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        assert_eq!(timestamp(UNIX_EPOCH + Duration::from_millis(1_798_034_401_250)), "2026-12-23T14:00:01.250Z");
        assert_eq!(timestamp(UNIX_EPOCH + Duration::from_secs(1_709_164_800)), "2024-02-29T00:00:00.000Z");
        assert_eq!(random_id().len(), 32);
    }
}
