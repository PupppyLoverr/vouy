//! Gives a new server its first model, from the keys in its environment. The
//! file names the variable and never holds the key.

use std::path::Path;

use serde_json::{Value, json};

const CHAT: &str = "openai-chat-completions";

/// Name, address, protocol, variable, first model.
const KNOWN: [(&str, &str, &str, &str, &str); 5] = [
    ("anthropic", "https://api.anthropic.com/v1", "anthropic-messages", "ANTHROPIC_API_KEY", "claude-sonnet-5-6"),
    ("openrouter", "https://openrouter.ai/api/v1", CHAT, "OPENROUTER_API_KEY", "openrouter/auto"),
    ("openai", "https://api.openai.com/v1", "openai-responses", "OPENAI_API_KEY", ""),
    ("deepseek", "https://api.deepseek.com/v1", CHAT, "DEEPSEEK_API_KEY", "deepseek-flash"),
    ("gemini", "https://generativelanguage.googleapis.com/v1beta/openai", CHAT, "GEMINI_API_KEY", "gemini-3.8-flash"),
];

/// Adds what is missing and leaves what the owner set.
fn fill(settings: &mut Value, env: &dyn Fn(&str) -> Option<String>) {
    if !settings.is_object() {
        *settings = json!({});
    }
    if settings["permission_mode"].is_null() {
        settings["permission_mode"] = json!("ask");
    }
    let mut add = |name: &str, url: &str, protocol: &str, var: Option<&str>, model: &str| {
        if settings["providers"][name].is_null() {
            let auth = var.map_or(json!({"type": "none"}), |v| json!({"type": "bearer", "env": v}));
            settings["providers"][name] = json!({
                "protocol": protocol, "base_url": url, "auth": auth, "fetch_models": true,
                "model_defaults": {"context_window": 128000, "max_output_tokens": 16384, "supports_tool_use": true, "supports_vision": true}
            });
        }
        if settings["provider"].is_null() {
            settings["provider"] = json!(name);
            let model = env("VOUY_MODEL").unwrap_or_else(|| model.to_string());
            if !model.is_empty() {
                settings["models"][name] = json!(model);
            }
        }
    };
    if let Some(url) = env("VOUY_PROVIDER_URL") {
        add("custom", &url, CHAT, env("VOUY_PROVIDER_KEY").map(|_| "VOUY_PROVIDER_KEY"), "");
    }
    for (name, url, protocol, var, model) in KNOWN {
        if env(var).is_some() {
            add(name, url, protocol, Some(var), model);
        }
    }
}

pub fn run(home: &Path) -> Result<(), String> {
    let path = home.join(".vouy/settings.json");
    std::fs::create_dir_all(home.join(".vouy")).map_err(|e| format!("{}: {e}", home.display()))?;
    let mut settings = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?,
        Err(_) => json!({}),
    };
    let before = settings.clone();
    fill(&mut settings, &|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()));
    if settings["provider"].is_null() {
        eprintln!("No model yet. Set a key such as ANTHROPIC_API_KEY and start again, or run: vouy login");
    }
    if settings == before {
        return Ok(());
    }
    std::fs::write(&path, serde_json::to_string_pretty(&settings).unwrap_or_default()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_key_picks_the_model_and_is_not_saved() {
        let mut s = json!({});
        fill(&mut s, &|n| (n == "ANTHROPIC_API_KEY" || n == "OPENAI_API_KEY").then(|| "sk-secret".into()));
        assert_eq!((&s["provider"], &s["permission_mode"]), (&json!("anthropic"), &json!("ask")));
        assert!(s["providers"]["openai"].is_object() && !s.to_string().contains("sk-secret"));
    }

    #[test]
    fn what_the_owner_set_stays() {
        let mut s = json!({"provider": "mine", "permission_mode": "auto", "providers": {"openai": {"base_url": "https://proxy.test"}}});
        fill(&mut s, &|n| (n == "OPENAI_API_KEY").then(|| "k".into()));
        assert_eq!((&s["provider"], &s["permission_mode"], &s["providers"]["openai"]["base_url"]), (&json!("mine"), &json!("auto"), &json!("https://proxy.test")));
    }
}
