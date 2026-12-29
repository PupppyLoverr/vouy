//! Gives one brief to a real model, with or without the design tools, and
//! writes down what it cost. Never part of the app.
//!
//! `VOUY_BIN=engine VOUY_ROUND=folder VOUY_BRIEF="..." VOUY_MODEL=... cargo test design_round -- --ignored`
//! `VOUY_OLD=file` uses the instructions in that file and hides the new tools.

use crate::engine::{Engine, Incoming};
use futures::StreamExt;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

const NEW: [&str; 2] = ["design_kit", "motion"];

fn old() -> Option<String> { std::env::var("VOUY_OLD").ok().and_then(|p| std::fs::read_to_string(p).ok()) }

pub fn instructions(now: &str) -> String { old().map_or_else(|| now.to_string(), |s| s.trim_end().to_string()) }

pub fn hidden(tool: &str) -> bool { NEW.contains(&tool) && old().is_some() }

#[test]
#[ignore]
fn design_round() {
    let need = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
    let (dir, brief, model) = (PathBuf::from(need("VOUY_ROUND")), need("VOUY_BRIEF"), need("VOUY_MODEL"));
    assert!(!model.to_lowercase().contains("astra"));
    std::fs::create_dir_all(&dir).unwrap();
    let cwd = dir.canonicalize().unwrap().to_string_lossy().to_string();
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    let engine = Engine::spawn(tx).unwrap();
    let (mut tools, mut used, mut said, mut largest, mut asks) = (Vec::<String>::new(), Value::Null, String::new(), 0, Vec::<String>::new());
    let mut sent = Vec::<Value>::new();
    let begun = Instant::now();
    let out = futures::executor::block_on(async {
        engine.initialize(&cwd).await?;
        let v = engine.request("session/new", json!({"cwd": cwd, "mcpServers": []})).await?;
        let sid = v["sessionId"].as_str().unwrap_or_default().to_string();
        let set = |id: &'static str, value: &str| engine.request("session/set_config_option", json!({"sessionId": sid, "configId": id, "value": value}));
        // VOUY_PERMISSION_MODE=ask: never full access, and nothing is saved in the settings.
        set("provider", model.split('/').next().unwrap_or_default()).await?;
        let now = set("model", &model).await?;
        let is = |id: &str| now["configOptions"].as_array().into_iter().flatten().find(|o| o["id"] == id).map(|o| o["currentValue"].clone()).unwrap_or_default();
        if is("mode") != "ask" || is("model") != model.as_str() { return Err(format!("mode {} model {} in {}", is("mode"), is("model"), now.to_string().chars().take(5000).collect::<String>())) }
        let turn = engine.request("session/prompt", json!({"sessionId": sid, "prompt": [{"type": "text", "text": brief}]}));
        futures::pin_mut!(turn);
        loop {
            match futures::future::select(&mut turn, rx.next()).await {
                futures::future::Either::Left((done, _)) => break done,
                futures::future::Either::Right((None, _)) => break Err("The engine left.".to_string()),
                futures::future::Either::Right((Some((_, m)), _)) => match m {
                    Incoming::Exited(tail) => break Err(tail),
                    Incoming::Notification { params, .. } => {
                        let u = &params["update"];
                        match u["sessionUpdate"].as_str().unwrap_or_default() {
                            "tool_call" => tools.push(u["title"].as_str().unwrap_or("?").to_string()),
                            "usage_update" => { largest = largest.max(u["used"].as_u64().unwrap_or(0)); used = u.clone(); }
                            "agent_message_chunk" => said.push_str(u["content"]["text"].as_str().unwrap_or_default()),
                            _ => {}
                        }
                    }
                    Incoming::Request { id, method, params } if method == "session/request_permission" => {
                        // Only work inside the folder is allowed, never commands.
                        let call = &params["toolCall"];
                        let ok = matches!(call["kind"].as_str(), Some("edit" | "read" | "search" | "fetch"))
                            && call["locations"].as_array().is_none_or(|l| l.iter().all(|p| p["path"].as_str().is_none_or(|p| !p.starts_with('/') || p.starts_with(&cwd))));
                        asks.push(format!("{} {} {}", if ok { "yes" } else { "no" }, call["kind"], call["title"]));
                        let want = if ok { "allow_once" } else { "reject_once" };
                        let pick = params["options"].as_array().into_iter().flatten().find(|o| o["kind"] == want).map(|o| o["optionId"].clone());
                        engine.respond(id, match pick { Some(p) => json!({"outcome": {"outcome": "selected", "optionId": p}}), None => json!({"outcome": {"outcome": "cancelled"}}) });
                    }
                    Incoming::Request { id, method, params } if method == "libvouy/tool_call" => {
                        let (name, input) = crate::toolkit::unwrap(params["name"].as_str().unwrap_or(""), &params["input"]).unwrap_or_else(|| (params["name"].as_str().unwrap_or("").to_string(), params["input"].clone()));
                        tools.push(format!("app:{name} {}", input["action"].as_str().unwrap_or("")));
                        if name == "design_kit" { sent.push(input.clone()); }
                        let said = if hidden(&name) || !crate::toolkit::listed(&name) { Err(crate::toolkit::unknown(&name)) }
                            // No window here, for either side.
                            else if name == "preview_audit" { Err("The preview is not available here. Finish without it.".into()) }
                            else { crate::toolkit::run(&name, &input, &cwd) };
                        let (text, failed) = said.map_or_else(|e| (e, true), |t| (t, false));
                        engine.respond(id, json!({"content": text, "isError": failed}));
                    }
                    Incoming::Request { id, .. } => engine.respond_error(id),
                },
            }
        }
    });
    let slop = crate::toolkit::design::slop_check(&dir).unwrap_or_default();
    let note = json!({"seconds": begun.elapsed().as_secs(), "result": out.as_ref().map(Value::clone).unwrap_or_else(|e| json!(e)), "used": used, "largest": largest, "tools": tools, "asks": asks, "sent": sent, "said": said, "slop": slop, "model": model, "old": old().is_some()});
        crate::atelier::settle();
    std::fs::write(dir.with_extension("json"), serde_json::to_string_pretty(&note).unwrap()).unwrap();
    engine.stop();
    out.unwrap();
}
