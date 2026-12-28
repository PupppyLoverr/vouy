//! The Vouy app as the assistant, over the Agent Client Protocol: JSON-RPC, one message per line, with `vouy acp` as a child process.

use super::{Names, Talk, history, model_of, only_chat, schema, write};
use crate::client::{Process, Reply, find_program};
use crate::credentials::Store;
use crate::net;
use crate::providers::desk::{Desk, Pace, no_files};
use crate::providers::{ChatEvent, ChatModel, ChatTool, Job, Output, Provider, ProviderInfo};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub(crate) struct Vouy(pub Desk);

const START: Duration = Duration::from_secs(30);
/// Vouy takes this much text as its instructions, and as the description or the schema of one tool.
const TEXT_LIMIT: usize = 60 << 10;
const RULES: &str = "Use only the tools of the video editor for this work. Commands and file changes outside of it are refused.";

/// A message from Vouy, and where the answer goes when it wants one.
struct Said {
    method: String,
    params: Value,
    reply: Option<Reply>,
}

/// One running `vouy acp`.
struct Line {
    process: Process,
    said: Receiver<Said>,
    next: AtomicU64,
}

impl Line {
    fn open(program: &Path, model: &str) -> Result<Line> {
        // With --ask Vouy asks before it uses its own tools, and here every such question gets a no.
        let mut args = vec!["acp".to_owned(), "--ask".to_owned()];
        if !model.is_empty() {
            args.extend(["--model".to_owned(), model.to_owned()]);
        }
        let (sender, said) = channel();
        let sender = parking_lot::Mutex::new(sender);
        let other = Arc::new(move |method: &str, params: &Value, reply| {
            let _ = sender.lock().send(Said { method: method.to_owned(), params: params.clone(), reply });
        });
        let process = Process::start_other(&program.to_string_lossy(), &args, other)?;
        Ok(Line { process, said, next: AtomicU64::new(1) })
    }

    /// Sends a request and handles what Vouy says until the answer comes.
    fn ask(
        &self,
        method: &str,
        params: Value,
        limit: Option<Duration>,
        take: &mut dyn FnMut(&Said) -> Result<Option<Value>>,
        go: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let who = "Vouy";
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let answer = self.process.begin(id, &message).map_err(|fault| fault.into_error(who))?;
        let started = Instant::now();
        let mut handle = |said: Said| -> Result<()> {
            let value = take(&said)?;
            if let Some(reply) = said.reply {
                reply(value);
            }
            Ok(())
        };
        loop {
            if let Ok(said) = self.said.recv_timeout(Duration::from_millis(10)) {
                handle(said)?;
                continue;
            }
            if let Some(answer) = answer() {
                // Words that came before the answer still count.
                while let Ok(said) = self.said.try_recv() {
                    handle(said)?;
                }
                return answer.map_err(|fault| fault.into_error(who));
            }
            if !go() {
                return Err(ConnectError::Cancelled);
            }
            if limit.is_some_and(|l| started.elapsed() > l) {
                return Err(ConnectError::Unreachable {
                    who: who.into(),
                    reason: "it did not answer in time. Open Vouy once and check that it works there.".into(),
                });
            }
        }
    }

    fn begin(&self, tools: &[Value], go: &dyn Fn() -> bool) -> Result<Value> {
        self.ask(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false, "libvouy": {"tools": tools, "instructions": RULES}},
                "clientInfo": {"name": "vouy-video", "title": "V-O-U-Y VIDEO", "version": env!("CARGO_PKG_VERSION")}
            }),
            Some(START),
            &mut |_| Ok(None),
            go,
        )
    }
}

impl Vouy {
    pub fn new(store: Arc<Store>) -> Self {
        Vouy(Desk { store, id: "vouy", name: "Vouy", base: "", key_url: "https://vo.uy/download", pace: Pace::every(1), takes: no_files })
    }

    /// Where the program is: from the settings, from VOUY_BIN, or in the usual folders.
    pub fn program(store: &Store) -> Option<PathBuf> {
        match store.setting("vouy", "program").or_else(|| std::env::var("VOUY_BIN").ok().filter(|p| !p.is_empty())) {
            Some(own) => find_program(&own),
            None => find_program("vouy"),
        }
    }

    fn open(&self) -> Result<Line> {
        let missing = || ConnectError::Invalid("Vouy was not found. Install it from vo.uy/download, or choose the program in Connections.".into());
        Line::open(&Self::program(&self.0.store).ok_or_else(missing)?, &model_of(&self.0, ""))
    }

    /// An empty folder, so that Vouy does not take some folder of the user for its project.
    fn folder(&self) -> Result<PathBuf> {
        let dir = self.0.store.dir().join("vouy");
        crate::credentials::make_private_dir(&dir).map_err(|e| net::unwritable(&dir, &e))?;
        Ok(dir)
    }
}

/// The answer to a question whether Vouy may use a tool. The tools of the editor ask the user themselves where it matters.
fn permission(params: &Value, names: &Names) -> Value {
    let own = params["toolCall"]["name"].as_str().is_some_and(|name| names.0.iter().any(|(safe, _)| safe == name));
    let kind = if own { "allow_once" } else { "reject_once" };
    let option = params["options"].as_array().into_iter().flatten().find(|o| o["kind"] == kind);
    match option.map(|o| &o["optionId"]) {
        Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

fn within(text: &str, limit: usize) -> &str {
    let end = (0..=limit.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    &text[..end]
}

impl ChatModel for Vouy {
    fn name(&self) -> String {
        format!("Vouy {}", model_of(&self.0, "")).trim().to_owned()
    }

    fn converse(
        &self,
        system: &str,
        messages: &[(String, String)],
        tools: &[ChatTool],
        call: &dyn Fn(&str, &Value) -> (String, bool),
        on: &dyn Fn(ChatEvent) -> bool,
    ) -> Result<String> {
        let (talk, names) = (Talk::new(call, on), Names::new(tools));
        let before = history(messages)?;
        let offered: Vec<Value> =
            names.with(tools).map(|(name, t)| json!({"name": name, "description": within(&t.description, TEXT_LIMIT), "inputSchema": schema(t)})).collect();
        let line = self.open()?;
        line.begin(&offered, &|| talk.go())?;
        let system = system.replace('\0', "");
        if system.len() > TEXT_LIMIT {
            return Err(ConnectError::Invalid("The instructions for the assistant are too long for Vouy.".into()));
        }
        let mut start = json!({"cwd": self.folder()?, "mcpServers": []});
        if !system.trim().is_empty() {
            start["systemPrompt"] = json!([{"type": "text", "text": system}]);
            start["systemPromptMode"] = "append".into();
        }
        let session = line.ask("session/new", start, Some(START), &mut |_| Ok(None), &|| talk.go())?;
        let session = session["sessionId"].as_str().ok_or_else(|| self.0.strange())?.to_owned();

        // Every conversation is a new session, so what was said before goes along as text.
        let (last, earlier) = before.split_last().ok_or_else(|| self.0.strange())?;
        let mut prompt = String::new();
        if !earlier.is_empty() {
            prompt.push_str("What was said before in this conversation:\n\n");
            for (role, text) in earlier {
                prompt.push_str(&format!("{}: {text}\n\n", if *role == "user" { "User" } else { "You" }));
            }
            prompt.push_str("The new message:\n\n");
        }
        prompt.push_str(last.1);

        let mut take = |said: &Said| -> Result<Option<Value>> {
            let params = &said.params;
            match said.method.as_str() {
                "session/update" if params["sessionId"] == session.as_str() => {
                    let update = &params["update"];
                    match update["sessionUpdate"].as_str().unwrap_or("") {
                        "agent_message_chunk" => talk.text(update["content"]["text"].as_str().unwrap_or(""))?,
                        "tool_call" => talk.gap.set(true),
                        _ => {}
                    }
                    Ok(None)
                }
                "libvouy/tool_call" => {
                    let (id, name) = (params["toolCallId"].as_str().unwrap_or(""), params["name"].as_str().unwrap_or(""));
                    if !names.0.iter().any(|(safe, _)| safe == name) {
                        return Ok(Some(json!({"content": format!("There is no tool called {name}."), "isError": true})));
                    }
                    let input = if params["input"].is_object() { params["input"].clone() } else { json!({}) };
                    let (text, is_error) = talk.tool(id, names.real(name), Ok(&input))?;
                    Ok(Some(if is_error { json!({"content": text, "isError": true}) } else { json!({"content": text}) }))
                }
                "session/request_permission" => Ok(Some(permission(params, &names))),
                _ => Ok(None),
            }
        };
        let ask = json!({"sessionId": session, "prompt": [{"type": "text", "text": prompt}]});
        let done = line.ask("session/prompt", ask, None, &mut take, &|| talk.go());
        if matches!(done, Err(ConnectError::Cancelled)) {
            let _ = line.process.send(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}));
        }
        match done?["stopReason"].as_str().unwrap_or("") {
            "cancelled" => Err(ConnectError::Cancelled),
            "refusal" => Err(self.0.remote("the model declined to answer. Change the request, or choose another model in Vouy.")),
            "max_tokens" => talk.cut(),
            "max_turn_requests" => Err(talk.too_many()),
            _ => talk.end(),
        }
    }
}

impl Provider for Vouy {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            credential: String::new(),
            ..self.0.info(
                "The assistant of the Vouy app, with the account and the model you set up there. No key is needed here.",
                &[],
                "This depends on the model you use in Vouy.",
                &only_chat,
            )
        }
    }

    fn check(&self) -> Result<String> {
        let line = self.open()?;
        let about = line.begin(&[], &|| true)?;
        let version = about["agentInfo"]["version"].as_str().map(|v| format!(" {v}")).unwrap_or_default();
        Ok(format!("Vouy{version} answers. Whether its model works shows with the first message."))
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &only_chat).map(|_| ())
    }

    fn copies(&self, _: &Job) -> Result<super::super::Copies> {
        // Text only.
        Ok(Default::default())
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        write(&self.0, self, job, dir, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tools_of_the_editor_are_allowed() {
        let names = Names::new(&[ChatTool { name: "clip.split".into(), description: String::new(), schema: Value::Null }]);
        let options = json!([{"optionId": "a", "kind": "allow_once"}, {"optionId": "b", "kind": "allow_always"}, {"optionId": "c", "kind": "reject_once"}]);
        for (name, id) in [("clip_split", "a"), ("shell", "c"), ("read_file", "c")] {
            assert_eq!(permission(&json!({"toolCall": {"name": name}, "options": options}), &names)["outcome"]["optionId"], id);
        }
        assert_eq!(permission(&json!({"options": options}), &names)["outcome"]["optionId"], "c");
        assert_eq!(permission(&json!({"options": [{"optionId": "q0", "kind": "allow_once"}]}), &names)["outcome"]["outcome"], "cancelled");
        assert_eq!(within("aé", 2), "a");
    }
}
