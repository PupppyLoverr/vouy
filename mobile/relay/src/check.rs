use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use serde_json::Value;

pub const MAX_PAYLOAD: usize = 4096;
const SEALED: [&str; 3] = ["epk", "n", "box"];
const ALERT_APS: [&str; 6] = ["alert", "sound", "mutable-content", "category", "interruption-level", "thread-id"];
const LIVE_APS: [&str; 5] = ["timestamp", "event", "content-state", "dismissal-date", "stale-date"];

fn sealed(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    o.get("v").is_none_or(|n| n.as_u64().is_some_and(|n| n < 100))
        && o.keys().all(|k| SEALED.contains(&k.as_str()) || k == "v")
        && SEALED.iter().all(|k| o.get(*k).and_then(Value::as_str).is_some_and(|s| s.len() <= 3500 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))))
}

fn short(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.chars().count() <= 60)
}

fn word(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)))
}

fn number(v: &Value) -> bool {
    v.as_u64().is_some()
}

fn plain_aps(aps: &serde_json::Map<String, Value>) -> bool {
    aps.iter().all(|(k, v)| match k.as_str() {
        "alert" | "content-state" => true,
        "sound" | "category" | "interruption-level" | "thread-id" => word(v),
        "event" => matches!(v.as_str(), Some("update" | "end")),
        _ => number(v),
    })
}

pub fn push(v: &Value, topics: &[String]) -> Result<(), &'static str> {
    let token = v["token"].as_str().unwrap_or_default();
    if token.len() < 32 || token.len() > 200 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("bad token");
    }
    if !matches!(v["env"].as_str(), Some("production" | "sandbox")) {
        return Err("bad env");
    }
    let topic = v["topic"].as_str().unwrap_or_default();
    if topic.is_empty() || topic.len() > 150 || !topic.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)) || (!topics.is_empty() && !topics.iter().any(|t| t == topic)) {
        return Err("topic not allowed");
    }
    let p = &v["payload"];
    if p.to_string().len() > MAX_PAYLOAD {
        return Err("payload too large");
    }
    let aps = p["aps"].as_object().ok_or("no aps")?;
    match v["type"].as_str() {
        Some("alert") => {
            let outer_ok = p.as_object().is_some_and(|o| o.keys().all(|k| k == "aps" || k == "v" || SEALED.contains(&k.as_str())));
            let mut inner = p.clone();
            if let Some(o) = inner.as_object_mut() {
                o.remove("aps");
            }
            if !outer_ok || !sealed(&inner) || !aps.keys().all(|k| ALERT_APS.contains(&k.as_str())) || !plain_aps(aps) {
                return Err("only sealed text may pass");
            }
            let alert = &aps["alert"];
            let plain = alert.as_object().is_some_and(|a| a.keys().all(|k| k == "title" || k == "body") && a.values().all(short)) || short(alert);
            if !plain {
                return Err("only sealed text may pass");
            }
        }
        Some("liveactivity") => {
            let outer_ok = p.as_object().is_some_and(|o| o.len() == 1);
            if !outer_ok || !aps.keys().all(|k| LIVE_APS.contains(&k.as_str())) || !plain_aps(aps) || !aps.get("content-state").is_some_and(sealed) {
                return Err("only sealed text may pass");
            }
        }
        _ => return Err("bad type"),
    }
    Ok(())
}

pub struct Limit {
    per: usize,
    window: Duration,
    seen: HashMap<String, VecDeque<Instant>>,
}

impl Limit {
    pub fn new(per: usize, window: Duration) -> Self {
        Self { per, window, seen: HashMap::new() }
    }

    pub fn allow(&mut self, key: &str) -> bool {
        let now = Instant::now();
        if self.seen.len() > 50_000 {
            let window = self.window;
            self.seen.retain(|_, q| q.back().is_some_and(|t| now.duration_since(*t) < window));
        }
        let q = self.seen.entry(key.to_string()).or_default();
        while q.front().is_some_and(|t| now.duration_since(*t) >= self.window) {
            q.pop_front();
        }
        if q.len() >= self.per {
            return false;
        }
        q.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn alert() -> Value {
        json!({"token": "ab".repeat(32), "env": "production", "topic": "uy.vo.mobile", "type": "alert", "priority": 10,
            "payload": {"aps": {"alert": {"title": "Vouy", "body": "Vouy needs you"}, "mutable-content": 1, "sound": "chime.caf"}, "v": 1, "epk": "AAAA", "n": "BBBB", "box": "Q0NDQw=="}})
    }

    #[test]
    fn only_sealed_messages_pass() {
        let topics = vec!["uy.vo.mobile".to_string()];
        assert!(push(&alert(), &topics).is_ok());
        let mut plain = alert();
        plain["payload"]["title"] = json!("Release 0.4.2 needs you");
        assert!(push(&plain, &topics).is_err());
        let mut long = alert();
        long["payload"]["aps"]["alert"]["body"] = json!("Run git push origin main --force with all the details of the task?");
        assert!(push(&long, &topics).is_err());
        let mut other = alert();
        other["topic"] = json!("com.someone.else");
        assert!(push(&other, &topics).is_err());
        let mut bad = alert();
        bad["token"] = json!("zz");
        assert!(push(&bad, &topics).is_err());
        let live = json!({"token": "ab".repeat(32), "env": "sandbox", "topic": "uy.vo.mobile", "type": "liveactivity",
            "payload": {"aps": {"timestamp": 1, "event": "update", "content-state": {"v": 1, "epk": "AA", "n": "BB", "box": "CC"}}}});
        assert!(push(&live, &topics).is_ok());
        let mut leaky = live.clone();
        leaky["payload"]["aps"]["content-state"]["title"] = json!("secret");
        assert!(push(&leaky, &topics).is_err());
        let mut in_v = alert();
        in_v["payload"]["v"] = json!("Run git push origin main");
        assert!(push(&in_v, &topics).is_err());
        let mut in_sound = alert();
        in_sound["payload"]["aps"]["sound"] = json!("Run git push origin main now please");
        assert!(push(&in_sound, &topics).is_err());
        let mut in_event = live.clone();
        in_event["payload"]["aps"]["event"] = json!("deploy aurora");
        assert!(push(&in_event, &topics).is_err());
        let mut in_stamp = live;
        in_stamp["payload"]["aps"]["timestamp"] = json!("Thursday");
        assert!(push(&in_stamp, &topics).is_err());
    }

    #[test]
    fn limits_count_per_key() {
        let mut l = Limit::new(2, Duration::from_secs(60));
        assert!(l.allow("a") && l.allow("a"));
        assert!(!l.allow("a"));
        assert!(l.allow("b"));
    }
}
