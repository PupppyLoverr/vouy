use std::collections::HashSet;

use serde_json::{Value, json};

use super::super::Place;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Chat,
    Messages,
    Gemini,
}

struct Target {
    label: String,
    url: String,
    model: String,
    key: Option<String>,
    kind: Kind,
}

const SYSTEM: &str = "Be concise, accurate, and direct. Focus on the highest-leverage insight.";

fn kind_of(name: &str, url: &str, said: Option<&str>) -> Kind {
    let said = said.unwrap_or_default().to_ascii_lowercase();
    let (name, url) = (name.to_ascii_lowercase(), url.to_ascii_lowercase());
    if said.contains("anthropic") || name == "anthropic" || url.contains("api.anthropic.com") {
        Kind::Messages
    } else if said.contains("gemini") || said.contains("google") || name == "gemini" || name == "google" || url.contains("generativelanguage.googleapis.com") {
        Kind::Gemini
    } else {
        Kind::Chat
    }
}

fn limit(models: &[String]) -> usize {
    models.iter().map(|m| m.trim().to_ascii_lowercase()).filter(|m| !m.is_empty()).collect::<HashSet<_>>().len().clamp(1, 12)
}

fn greeting(prompt: &str) -> bool {
    let norm: String = prompt.trim().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    matches!(norm.trim(), "hi" | "hey" | "hello" | "yo" | "sup" | "thanks" | "thank you" | "ok" | "okay" | "hi there" | "hello there" | "hey there" | "good morning" | "good evening")
}

fn targets(at: &Place, wanted: &[String], most: usize) -> Vec<Target> {
    let settings = super::super::knows::read_json(&super::super::knows::vouy(at).join("settings.json"));
    let keys = super::super::accounts_store::keys(&at.home);
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    let Some(providers) = settings["providers"].as_object() else { return out };
    for (name, p) in providers {
        if out.len() >= most {
            break;
        }
        let Some(url) = p["base_url"].as_str().filter(|u| u.starts_with("http://") || u.starts_with("https://")) else { continue };
        let model = p["model"].as_str().or(settings["models"][name].as_str()).unwrap_or("").to_string();
        if model.is_empty() {
            continue;
        }
        if !wanted.is_empty() && !wanted.iter().any(|r| r.eq_ignore_ascii_case(name) || r.eq_ignore_ascii_case(&model) || r.eq_ignore_ascii_case(&format!("{name}/{model}"))) {
            continue;
        }
        let key = keys.get(name).and_then(Value::as_str).filter(|k| *k != "signed-in").map(str::to_string).or_else(|| p["auth"]["env"].as_str().and_then(|v| std::env::var(v).ok()));
        let local = url.contains("localhost") || url.contains("127.0.0.1");
        if !local && key.as_deref().unwrap_or("").is_empty() {
            continue;
        }
        if !seen.insert((url.trim_end_matches('/').to_string(), model.clone())) {
            continue;
        }
        out.push(Target { label: format!("{name}/{model}"), url: url.trim_end_matches('/').to_string(), model, key, kind: kind_of(name, url, p["protocol"].as_str()) });
    }
    out
}

fn one(t: &Target, prompt: &str) -> Value {
    let key = t.key.as_deref().filter(|k| !k.is_empty());
    let mut headers = vec!["Content-Type: application/json".to_string()];
    let (url, body) = match t.kind {
        Kind::Messages => {
            let url = if t.url.ends_with("/messages") { t.url.clone() } else if t.url.ends_with("/v1") { format!("{}/messages", t.url) } else { format!("{}/v1/messages", t.url) };
            if let Some(k) = key {
                headers.push(format!("x-api-key: {k}"));
                headers.push("anthropic-version: 2023-06-01".into());
            }
            (url, json!({"model": t.model, "max_tokens": 700, "system": SYSTEM, "messages": [{"role": "user", "content": prompt}]}))
        }
        Kind::Gemini => {
            if let Some(k) = key {
                headers.push(format!("x-goog-api-key: {k}"));
            }
            (format!("{}/models/{}:generateContent", t.url, t.model), json!({"contents": [{"parts": [{"text": format!("Be concise and direct.\n\n{prompt}")}]}], "generationConfig": {"maxOutputTokens": 700}}))
        }
        Kind::Chat => {
            let url = if t.url.ends_with("/chat/completions") { t.url.clone() } else { format!("{}/chat/completions", t.url) };
            if let Some(k) = key {
                headers.push(format!("Authorization: Bearer {k}"));
            }
            (url, json!({"model": t.model, "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": prompt}], "max_tokens": 700}))
        }
    };
    let v = match super::super::accounts::curl_json(&url, &headers, Some(&body.to_string()), 35) {
        Ok((_, v)) => v,
        Err(e) => return json!({"model": t.label, "ok": false, "error": e}),
    };
    if let Some(err) = v["error"]["message"].as_str() {
        return json!({"model": t.label, "ok": false, "error": err});
    }
    let text = match t.kind {
        Kind::Messages => v["content"].as_array().map(|a| a.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default(),
        Kind::Gemini => v["candidates"][0]["content"]["parts"][0]["text"].as_str().unwrap_or("").to_string(),
        Kind::Chat => v["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string(),
    };
    if text.trim().is_empty() {
        return json!({"model": t.label, "ok": false, "error": "Provider returned no text"});
    }
    json!({"model": t.label, "ok": true, "answer": text.trim()})
}

pub fn ask(at: &Place, input: &Value) -> String {
    if !super::several(at) {
        return "Ask several models is off. Turn it on on your phone in Settings, How Vouy works.".into();
    }
    let prompt = input["prompt"].as_str().unwrap_or("");
    let models: Vec<String> = input["models"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
    if prompt.trim().is_empty() || greeting(prompt) {
        return "No consultation needed. Reply directly.".into();
    }
    if prompt.chars().count() > 8000 {
        return "Send a focused question under 8,000 characters with only the relevant evidence.".into();
    }
    let all = targets(at, &models, limit(&models));
    if all.is_empty() {
        return "No configured AI models are available for Agent Team. Add one on your phone in Settings, AI accounts.".into();
    }
    let results: Vec<Value> = std::thread::scope(|s| {
        let handles: Vec<_> = all.iter().map(|t| s.spawn(move || one(t, prompt))).collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    json!({"consulted": results.len(), "responses": results}).to_string()
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp;
    use super::*;

    #[test]
    fn asking_is_bounded_and_follows_the_setting() {
        assert_eq!(limit(&[]), 1);
        assert_eq!(limit(&["A".into(), "a".into()]), 1);
        let many: Vec<String> = (0..15).map(|i| format!("m{i}")).collect();
        assert_eq!(limit(&many), 12);
        let (at, _) = temp("team");
        assert_eq!(ask(&at, &json!({"prompt": "hello"})), "No consultation needed. Reply directly.");
        assert!(ask(&at, &json!({"prompt": "x".repeat(8001)})).contains("under 8,000"));
        assert!(ask(&at, &json!({"prompt": "Which cache is better here?"})).contains("Settings, AI accounts"));
        super::super::super::knows::memory::set_pref(&super::super::super::knows::memory::db(&at).unwrap(), "agent_team", &json!(false)).unwrap();
        assert!(ask(&at, &json!({"prompt": "Which cache is better here?"})).contains("Ask several models is off"));
    }

    #[test]
    fn providers_without_a_key_are_skipped() {
        let (at, _) = temp("teamkeys");
        std::fs::write(at.home.join(".vouy/settings.json"), r#"{"providers":{"far":{"base_url":"https://far.test/v1","model":"m1"},"near":{"base_url":"http://127.0.0.1:9/v1"},"bad":{"base_url":"file:///etc","model":"m3"}},"models":{"near":"m2"}}"#).unwrap();
        let got: Vec<String> = targets(&at, &[], 12).into_iter().map(|t| t.label).collect();
        assert_eq!(got, ["near/m2"]);
        assert_eq!(kind_of("x", "https://api.anthropic.com", None), Kind::Messages);
        assert_eq!(kind_of("gemini", "https://g.test", None), Kind::Gemini);
    }
}
