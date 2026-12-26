use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use serde_json::{Value, json};

const REFUSAL: &str = "Verify your account to continue";
const LOAD_CODE_ASSIST: &str = "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist";

struct Ineligible {
    reason: String,
    url: String,
}

fn ineligible(reply: &Value) -> Option<Ineligible> {
    reply["ineligibleTiers"].as_array()?.iter().find_map(|tier| {
        let url = tier["validationUrl"].as_str()?.trim();
        if !url.starts_with("https://") {
            return None;
        }
        let reason = tier["reasonMessage"]
            .as_str()
            .or_else(|| tier["validationErrorMessage"].as_str())
            .unwrap_or(REFUSAL)
            .trim()
            .to_owned();
        Some(Ineligible { reason, url: url.to_owned() })
    })
}

fn token_in(home: &Path) -> Option<String> {
    let dir = home.join("antigravity-acp");
    if let Ok(bytes) = std::fs::read(dir.join("antigravity-oauth-token"))
        && let Ok(doc) = serde_json::from_slice::<Value>(&bytes)
        && let Some(token) = doc["token"]["access_token"].as_str().filter(|token| !token.is_empty())
    {
        return Some(token.to_owned());
    }
    let bytes = std::fs::read(dir.join("acp_token.json")).ok()?;
    let doc: Value = serde_json::from_slice(&bytes).ok()?;
    doc["token"].as_str().filter(|token| !token.is_empty()).map(str::to_owned)
}

fn load_code_assist(token: &str) -> Option<Value> {
    let body = json!({"metadata": {"ideType": "ANTIGRAVITY", "pluginType": "GEMINI"}}).to_string();
    let url = serde_json::to_string(LOAD_CODE_ASSIST).ok()?;
    let auth = serde_json::to_string(&format!("Authorization: Bearer {token}")).ok()?;
    let content_type = serde_json::to_string("Content-Type: application/json").ok()?;
    let data = serde_json::to_string(&body).ok()?;
    let mut child = crate::engine::silent_cmd("curl")
        .args(["-q", "-sS", "--max-time", "10", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    writeln!(
        child.stdin.take()?,
        "url = {url}\nheader = {auth}\nheader = {content_type}\ndata = {data}"
    )
    .ok()?;
    let output = child.wait_with_output().ok()?;
    serde_json::from_slice(&output.stdout).ok()
}

fn message_for_ineligible(found: Ineligible) -> String {
    format!(
        "Google hasn't cleared this account for Antigravity yet (Gemini on the web doesn't ask): {} Verify it at {}, then send again.",
        found.reason.replace("\n\n", " "),
        found.url
    )
}

pub(super) fn explain_refusal() -> Option<String> {
    let home = crate::cli_bridge::antigravity_home();
    let token = token_in(&home)?;
    ineligible(&load_code_assist(&token)?).map(message_for_ineligible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_google_validation_link_for_an_ineligible_account() {
        let url = "https://accounts.google.com/v3/signin/continue?flowName=GlifWebSignIn";
        let reply = json!({
            "ineligibleTiers": [{
                "reasonCode": "VALIDATION_REQUIRED",
                "reasonMessage": "Your current account is not eligible for Antigravity. Verify your account to continue.\n\nTry another personal Google account.",
                "validationErrorMessage": REFUSAL,
                "validationUrl": url,
            }]
        });
        let found = ineligible(&reply).unwrap();
        let message = message_for_ineligible(found);
        assert!(message.contains("not eligible for Antigravity"));
        assert!(message.contains(url));
        assert!(!message.contains("\n\n"));
        assert!(ineligible(&json!({"ineligibleTiers": [{"validationUrl": "http://invalid.test"}]})).is_none());
    }
}
