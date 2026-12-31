use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::sleep;

pub const ID: &str = "demo";
pub const NOW: i64 = 1_798_710_060;

struct Task {
    session: &'static str,
    cwd: &'static str,
    title: String,
    state: &'static str,
    at: i64,
    log: Vec<Value>,
    ask: Option<Value>,
    more: Value,
}

struct Demo {
    tasks: Vec<Task>,
    to: UnboundedSender<Value>,
    made: u32,
}

fn chunk(kind: &str, text: &str) -> Value {
    json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}})
}

fn tool(id: &str, kind: &str, title: &str, input: Value, output: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "kind": kind, "title": title, "status": "completed", "rawInput": input,
        "content": [{"type": "content", "content": {"type": "text", "text": output}}]})
}

fn login() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "Signing in sends people to the wrong page. Can you fix it?"),
        tool("l1", "read", "Read", json!({"path": "src/auth/login.rs"}), "fn after_login(req: &Req) {"),
        tool("l2", "search", "Search", json!({"query": "after_login"}), "src/auth/login.rs:41"),
        tool("l3", "edit", "Edit", json!({"path": "src/auth/login.rs",
            "old_string": "fn after_login(req: &Req) {\n    let to = \"/\";\n    redirect(to)\n}\n",
            "new_string": "fn after_login(req: &Req) {\n    let to = req.next()\n        .filter(|p| is_local(p))\n        .unwrap_or(\"/\");\n    redirect(to)\n}\n"}), "Saved"),
        tool("l4", "edit", "Edit", json!({"path": "tests/login_redirect.rs", "content": "#[test]\nfn returns_to_the_page() {\n    let r = login(\"/notes/4\");\n    assert_eq!(r.location(), \"/notes/4\");\n}\n\n#[test]\nfn ignores_other_sites() {\n    let r = login(\"https://evil.example\");\n    assert_eq!(r.location(), \"/\");\n}\n"}), "Saved"),
        tool("l5", "execute", "Run", json!({"command": "cargo test login"}), "test returns_to_the_page ... ok\ntest ignores_other_sites ... ok\n\ntest result: ok. 2 passed"),
        chunk("agent_message_chunk", "Fixed. After signing in, people now go back to the page they came from.\n\n- Links to **other sites** are ignored, so nobody can be sent away from your app.\n- I added two tests and both pass."),
    ]
}

fn button() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "Make the save button feel alive and fix the failing test"),
        tool("b1", "execute", "Run", json!({"command": "cargo test save"}), "1 failed"),
        tool("b2", "edit", "Edit", json!({"path": "src/ui/button.rs", "old_string": "    let scale = 1.0;\n", "new_string": "    let scale = spring(if pressed { 0.97 } else { 1.0 });\n    let glow = spring(if pressed { 0.6 } else { 0.0 });\n"}), "Saved"),
        tool("b3", "edit", "Edit", json!({"path": "tests/save.rs", "old_string": "    assert!(saved());\n", "new_string": "    wait_for(saved);\n    assert!(saved());\n"}), "Saved"),
        tool("b4", "execute", "Run", json!({"command": "cargo test save"}), "test result: ok. 6 passed"),
        chunk("agent_message_chunk", "The button now springs when pressed, and the test passes.\n\n```rust\nlet scale = spring(0.97);\n```"),
        chunk("user_message_chunk", "Nice. Now do the same for the cards"),
    ]
}

fn button_rest() -> Vec<Value> {
    vec![
        json!({"sessionUpdate": "plan", "entries": [{"content": "Read the card code", "status": "completed"}, {"content": "Add the spring", "status": "in_progress"}, {"content": "Build and check", "status": "pending"}]}),
        tool("c1", "read", "Read", json!({"path": "src/ui/card.rs"}), "pub struct Card"),
        tool("c2", "edit", "Edit", json!({"path": "src/ui/card.rs", "old_string": "    let lift = 0.0;\n", "new_string": "    let lift = spring(if pressed { 2.0 } else { 0.0 });\n"}), "Saved"),
        json!({"sessionUpdate": "tool_call", "toolCallId": "c3", "kind": "execute", "title": "Run", "status": "in_progress", "rawInput": {"command": "cargo build"}}),
    ]
}

fn release() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "Bump the version, run the tests and push it"),
        tool("r1", "edit", "Edit", json!({"path": "Cargo.toml", "old_string": "version = \"0.4.1\"\n", "new_string": "version = \"0.4.2\"\n"}), "Saved"),
        tool("r2", "execute", "Run", json!({"command": "cargo test"}), "test result: ok. 214 passed"),
        tool("r3", "execute", "Run", json!({"command": "git commit -am 0.4.2"}), "[main 81c02aa] 0.4.2"),
        chunk("agent_message_chunk", "All 214 tests pass. I need your OK to push this to main."),
    ]
}

fn push_ask() -> Value {
    json!({"toolCall": {"toolCallId": "r4", "kind": "execute", "title": "Run", "status": "pending", "rawInput": {"command": "git push origin main"}},
        "options": [
            {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "allow_always", "name": "Allow for this session", "kind": "allow_always"},
            {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
        ]})
}

fn toggle_ask() -> Value {
    json!({"toolCall": {"toolCallId": "p4", "kind": "question", "title": "Should the new page keep the yearly toggle?", "status": "pending", "rawInput": {}},
        "options": [
            {"optionId": "keep", "name": "Keep it", "kind": "allow_once"},
            {"optionId": "drop", "name": "Drop it", "kind": "allow_once"},
        ]})
}

fn options() -> Value {
    json!([
        {"id": "model", "name": "Model", "category": "model", "currentValue": "large", "options": [
            {"value": "large", "name": "Large"}, {"value": "small", "name": "Small"}]},
        {"id": "mode", "name": "Approvals", "category": "mode", "currentValue": "ask", "options": [
            {"value": "ask", "name": "Ask first"}, {"value": "auto", "name": "Auto"}, {"value": "plan", "name": "Plan only"}]},
    ])
}

impl Demo {
    fn say(&self, v: Value) {
        let _ = self.to.send(v);
    }

    fn row(t: &Task) -> Value {
        let mut row = t.more.clone();
        for (k, v) in [
            ("session", json!(t.session)),
            ("run", json!(t.session)),
            ("cwd", json!(t.cwd)),
            ("title", json!(t.title)),
            ("state", json!(t.state)),
            ("ask", t.ask.as_ref().map_or(Value::Null, |a| a["toolCall"].clone())),
            ("epoch", json!(t.at)),
        ] {
            row[k] = v;
        }
        row
    }

    fn add(&mut self, session: &str, u: Value) {
        let Some(t) = self.tasks.iter_mut().find(|t| t.session == session) else { return };
        t.log.push(u.clone());
        let seq = t.log.len();
        self.say(json!({"run": session, "seq": seq, "msg": {"update": u}}));
    }

    fn set(&mut self, session: &str, state: &'static str) {
        let Some(t) = self.tasks.iter_mut().find(|t| t.session == session) else { return };
        t.state = state;
        t.at = crate::core::now();
        let row = Self::row(t);
        self.say(json!({"list": row}));
    }

    fn opened(&self, id: &Value, session: &str) {
        let Some(t) = self.tasks.iter().find(|t| t.session == session) else {
            return self.say(json!({"id": id, "error": "This task closed."}));
        };
        self.say(json!({"id": id, "ok": {"run": t.session, "session": t.session, "cwd": t.cwd, "title": t.title, "reset": true, "state": t.state, "options": options(),
            "commands": [{"name": "review", "description": "Look for mistakes in the changes"}, {"name": "compact", "description": "Shorten what Vouy remembers"}], "cursor": null, "upto": t.log.len()}}));
        for (i, u) in t.log.iter().enumerate() {
            self.say(json!({"run": session, "seq": i + 1, "msg": {"update": u}}));
        }
        if let Some(a) = &t.ask {
            self.say(json!({"run": session, "ask": "demo-ask", "open": true, "msg": a}));
        }
    }
}

async fn speak(demo: &Arc<Mutex<Demo>>, session: &str, text: &str) {
    let mut from = 0;
    while from < text.len() {
        let mut to = (from + 9).min(text.len());
        while !text.is_char_boundary(to) {
            to += 1;
        }
        demo.lock().unwrap_or_else(|e| e.into_inner()).add(session, chunk("agent_message_chunk", &text[from..to]));
        from = to;
        sleep(Duration::from_millis(28)).await;
    }
}

async fn turn(demo: Arc<Mutex<Demo>>, session: String) {
    let with = |f: &mut dyn FnMut(&mut Demo)| f(&mut demo.lock().unwrap_or_else(|e| e.into_inner()));
    sleep(Duration::from_millis(700)).await;
    with(&mut |d| d.add(&session, chunk("agent_thought_chunk", "The person wants to see how a task looks. I'll read the project first.")));
    sleep(Duration::from_millis(1400)).await;
    let n = with_count(&demo, &session);
    let call = |id: usize, kind: &str, input: Value| json!({"sessionUpdate": "tool_call", "toolCallId": format!("d{n}-{id}"), "kind": kind, "title": "Tool", "status": "in_progress", "rawInput": input});
    let done = |id: usize, out: &str| json!({"sessionUpdate": "tool_call_update", "toolCallId": format!("d{n}-{id}"), "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": out}}]});
    for (i, (kind, input, out)) in [
        ("read", json!({"path": "src/main.rs"}), "fn main() {"),
        ("edit", json!({"path": "src/main.rs", "old_string": "    println!(\"Hi\");\n", "new_string": "    println!(\"Hello from your phone\");\n"}), "Saved"),
        ("execute", json!({"command": "cargo run"}), "Hello from your phone"),
    ].into_iter().enumerate() {
        with(&mut |d| d.add(&session, call(i, kind, input.clone())));
        sleep(Duration::from_millis(1100)).await;
        with(&mut |d| d.add(&session, done(i, out)));
    }
    speak(&demo, &session, "Done. This is the demo, so nothing was really changed. With your own server, Vouy works in your project like this:\n\n1. It reads the code it needs.\n2. It makes the change and shows you **every line**.\n3. It asks before it runs a command.").await;
    with(&mut |d| {
        d.say(json!({"run": session, "turn": "end", "stopReason": "end_turn"}));
        d.set(&session, "idle");
    });
}

fn with_count(demo: &Arc<Mutex<Demo>>, session: &str) -> usize {
    demo.lock().unwrap_or_else(|e| e.into_inner()).tasks.iter().find(|t| t.session == session).map_or(0, |t| t.log.len())
}

pub async fn serve(mut from: UnboundedReceiver<String>, to: UnboundedSender<Value>) {
    let task = |session, cwd, title: &str, state, ago, log, more| Task { session, cwd, title: title.into(), state, at: NOW - ago, log, ask: None, more };
    let said = |asked: &str, answer: &str| vec![chunk("user_message_chunk", asked), chunk("agent_message_chunk", answer)];
    let mut all = vec![
        task("release", "/work/aurora", "Release 0.4.2", "waiting", 60, release(), json!({"files": 1})),
        task("pricing", "/work/site", "Pricing pages", "waiting", 140, said("make one pricing page out of the three old ones", "The three pages are one now. Before I finish, I need one answer from you."), json!({"question": true})),
        task("button", "/work/aurora", "Save button", "working", 0, [button(), button_rest()].concat(), json!({"started": NOW - 84, "files": 3, "doing": "Editing card.rs"})),
        task("changes", "/work/aurora", "What changed in aurora", "working", 0, vec![chunk("user_message_chunk", "Tell me what changed in aurora since yesterday")], json!({"started": NOW - 12, "from": "tide", "doing": "Reading the commits"})),
        task("login", "/work/aurora", "Fix the login redirect", "idle", 1500, login(), json!({"files": 3, "added": 28, "removed": 3})),
        task("rain", "/work/umbrella", "Rain charts", "failed", 3600, vec![chunk("user_message_chunk", "add rain charts to the forecast page"), json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "kind": "execute", "title": "Run", "status": "failed", "rawInput": {"command": "npm run build"}, "content": [{"type": "content", "content": {"type": "text", "text": "Cannot find module d3-scale"}}]}), chunk("agent_message_chunk", "The build failed because `d3-scale` isn't installed. Should I install it?")], json!({"why": "Build failed"})),
        task("brief", "/work", "Morning brief", "idle", 6019, said("Brief me on mail and calendar", "Two things need you today, and the afternoon is free."), json!({"from": "tide", "started": NOW - 6060})),
        task("readme", "/work/notes", "Tidy the readme", "idle", 56_000, said("tidy the readme", "The readme is half as long now and starts with how to install it."), json!({"files": 1, "added": 12, "removed": 9})),
        task("settings", "/work/aurora", "Polish the settings", "idle", 70_680, said("polish the settings page", "Every row lines up now, and the page works with large text."), json!({"files": 5, "added": 64, "removed": 41})),
    ];
    all[0].ask = Some(push_ask());
    all[1].ask = Some(toggle_ask());
    let demo = Arc::new(Mutex::new(Demo { tasks: all, to: to.clone(), made: 0 }));
    let mut turns: Vec<tokio::task::JoinHandle<()>> = Vec::new();
    while let Some(line) = from.recv().await {
        let v: Value = serde_json::from_str(&line).unwrap_or_default();
        let (id, run) = (v["id"].clone(), v["run"].as_str().or(v["session"].as_str()).unwrap_or_default().to_string());
        let mut d = demo.lock().unwrap_or_else(|e| e.into_inner());
        let ok = |d: &Demo, ok: Value| d.say(json!({"id": id, "ok": ok}));
        match v["op"].as_str().unwrap_or_default() {
            "list" => {
                let rows: Vec<Value> = d.tasks.iter().map(Demo::row).collect();
                ok(&d, json!({"sessions": rows, "next": null}));
            }
            "folders" => ok(&d, json!({"work": "/work", "folders": ["aurora", "notes", "site", "umbrella"]})),
            "new_folder" => ok(&d, json!({"path": format!("/work/{}", v["name"].as_str().unwrap_or_default())})),
            "open" => d.opened(&id, &run),
            "new" => {
                d.made += 1;
                let session: &'static str = Box::leak(format!("demo-{}", d.made).into_boxed_str());
                let cwd: &'static str = Box::leak(v["cwd"].as_str().unwrap_or("/work/aurora").to_string().into_boxed_str());
                d.tasks.insert(0, Task { session, cwd, title: "New task".into(), state: "idle", at: crate::core::now(), log: vec![], ask: None, more: json!({}) });
                d.opened(&id, session);
            }
            "prompt" => {
                let text: String = v["prompt"].as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect();
                let steer = d.tasks.iter().any(|t| t.session == run && t.state == "working");
                ok(&d, json!({"steer": steer}));
                if let Some(t) = d.tasks.iter_mut().find(|t| t.session == run && t.title == "New task") {
                    t.title = text.lines().next().unwrap_or_default().chars().take(60).collect();
                }
                let mut said = chunk("user_message_chunk", &text);
                said["_meta"] = json!({"vouy": {"key": v["key"], "steering": steer.then_some(true)}});
                d.add(&run, said);
                if !steer {
                    d.say(json!({"run": run, "turn": "start"}));
                    d.set(&run, "working");
                    drop(d);
                    turns.push(tokio::spawn(turn(demo.clone(), run)));
                }
            }
            "answer" => {
                let allowed = v["option"].as_str().is_some_and(|o| o.starts_with("allow"));
                if let Some(t) = d.tasks.iter_mut().find(|t| t.session == run) {
                    t.ask = None;
                }
                ok(&d, json!({"gone": false}));
                d.say(json!({"run": run, "ask": "demo-ask", "open": false}));
                if allowed {
                    d.add(&run, tool("r4", "execute", "Run", json!({"command": "git push origin main"}), "main -> main"));
                    d.add(&run, chunk("agent_message_chunk", "\n\nPushed. Version 0.4.2 is on main."));
                } else {
                    d.add(&run, chunk("agent_message_chunk", "\n\nOK, I did not push it. The commit is still on your server."));
                }
                d.say(json!({"run": run, "turn": "end", "stopReason": "end_turn"}));
                d.set(&run, "idle");
            }
            "stop" => {
                turns.drain(..).for_each(|t| t.abort());
                ok(&d, json!({}));
                if let Some(t) = d.tasks.iter_mut().find(|t| t.session == run) {
                    t.ask = None;
                }
                d.say(json!({"run": run, "ask": "demo-ask", "open": false}));
                d.say(json!({"run": run, "turn": "end", "stopReason": "cancelled"}));
                d.set(&run, "idle");
            }
            "option" => {
                let mut list = options();
                for o in list.as_array_mut().into_iter().flatten().filter(|o| o["id"] == v["config"]) {
                    o["currentValue"] = v["value"].clone();
                }
                ok(&d, json!({}));
                d.say(json!({"run": run, "options": list}));
            }
            "rename" => {
                if let Some(t) = d.tasks.iter_mut().find(|t| t.session == run) {
                    t.title = v["title"].as_str().unwrap_or_default().into();
                }
                ok(&d, json!({}));
                let row = d.tasks.iter().find(|t| t.session == run).map(Demo::row);
                d.say(json!({"list": row}));
            }
            op => match crate::screens::demo(op, &v) {
                Some(Ok(v)) => ok(&d, v),
                Some(Err(why)) => d.say(json!({"id": id, "error": why})),
                None => d.say(json!({"id": id, "error": format!("The demo has no answer for {op}.")})),
            },
        }
    }
    turns.into_iter().for_each(|t| t.abort());
}
