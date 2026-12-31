use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::sleep;

pub const ID: &str = "demo";
pub const NOW: i64 = 1_798_710_060;
pub const SCREEN: &str = "/usr/local/bin/vouy-server screen";

struct Task {
    session: &'static str,
    older: usize,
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
    helpers: Vec<Value>,
    programs: Vec<Value>,
}

fn chunk(kind: &str, text: &str) -> Value {
    json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}})
}

fn tool(id: &str, kind: &str, title: &str, input: Value, output: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "kind": kind, "title": title, "status": "completed", "rawInput": input,
        "content": [{"type": "content", "content": {"type": "text", "text": output}}]})
}

fn edit(id: &str, path: &str, old: &str, new: &str) -> Value {
    tool(id, "edit", "Edit", json!({"path": path, "old_string": old, "new_string": new}), "Saved")
}

fn run(id: &str, command: &str, output: &str) -> Value {
    tool(id, "execute", "Run", json!({"command": command}), output)
}

fn read(id: &str, path: &str) -> Value {
    tool(id, "read", "Read", json!({"path": path}), "")
}

fn login() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "after signing in people land on the home page instead of where they were. can you fix it?"),
        read("l1", "src/auth/login.rs"),
        tool("l2", "search", "Search", json!({"query": "after_login"}), "src/auth/login.rs:41"),
        edit("l3", "src/auth/login.rs", "fn after_login(req: &Req) {\n    let to = \"/\";\n    redirect(to)\n}\n", "fn after_login(req: &Req) {\n    let to = req.next()\n        .filter(|p| is_local(p))\n        .unwrap_or(\"/\");\n    redirect(to)\n}\n"),
        edit("l4", "src/auth/mod.rs", "", "pub use login::is_local;\n"),
        tool("l5", "edit", "Edit", json!({"path": "tests/login_redirect.rs", "content": "use aurora::auth::*;\n\n#[test]\nfn returns_to_the_page() {\n    let r = login(\"/notes/4\");\n    assert_eq!(r.location(), \"/notes/4\");\n}\n\n#[test]\nfn ignores_other_sites() {\n    let r = login(\"https://evil.example\");\n    assert_eq!(r.location(), \"/\");\n}\n\n#[test]\nfn ignores_odd_paths() {\n    let r = login(\"//evil.example\");\n    assert_eq!(r.location(), \"/\");\n}\n"}), "Saved"),
        run("l6", "cargo test login", "test returns_to_the_page ... ok\ntest ignores_other_sites ... ok\ntest ignores_odd_paths ... ok\n\ntest result: ok. 3 passed"),
        chunk("agent_message_chunk", "Fixed. After signing in, people now go back to the page they came from.\n\n- Links to **other sites** are ignored, so nobody can be sent away from your app.\n- I added three tests and they all pass."),
    ]
}

fn button_before() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "why does tests/save.rs keep failing?"),
        read("a1", "/work/aurora/tests/save.rs"),
        read("a2", "/work/aurora/button.rs"),
        chunk("agent_message_chunk", "The test looks for the file right after the click, but saving takes about 80 ms. It only passes when the machine is fast."),
    ]
}

fn button_first() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "give the save button a press animation and fix the failing test"),
        read("b1", "/work/aurora/button.rs"),
        run("b2", "cargo test save", "test saves_the_file ... FAILED\n\ntest result: FAILED. 5 passed; 1 failed"),
        edit("b3", "/work/aurora/button.rs", "    let scale = 1.0;\n    draw(scale);\n",
            "    let pressed = button.is_pressed();\n    let scale = spring(if pressed { 0.97 } else { 1.0 })\n        .stiffness(420.0)\n        .damping(28.0);\n    let glow = spring(if pressed { 0.6 } else { 0.0 })\n        .stiffness(300.0)\n        .damping(30.0);\n    draw_glow(glow);\n    draw(scale.value());\n    request_frame_while(scale.moving());\n    request_frame_while(glow.moving());\n"),
        edit("b4", "/work/aurora/tests/save.rs", "    click(\"Save\");\n    assert!(saved());\n",
            "    click_button(\"Save\");\n    let started = Instant::now();\n    while !saved() && started.elapsed() < Duration::from_secs(2) {\n        sleep(Duration::from_millis(10));\n    }\n    assert!(saved(), \"the file was not saved\");\n    assert!(started.elapsed() < Duration::from_millis(500));\n    assert_eq!(saved_text(), \"hello\");\n"),
        run("b5", "cargo test save", "test saves_the_file ... ok\n\ntest result: ok. 6 passed"),
        chunk("agent_message_chunk", "Done. The button shrinks slightly when you press it and springs back. The test failed because it checked before the save had finished, so I made it wait."),
    ]
}

fn button_cards() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "nice, can you do the cards too"),
        json!({"sessionUpdate": "plan", "entries": [{"content": "Read the card code", "status": "completed"}, {"content": "Add the spring", "status": "in_progress"}, {"content": "Build and check on a small screen", "status": "pending"}]}),
        read("c1", "/work/aurora/card.rs"),
        json!({"sessionUpdate": "tool_call", "toolCallId": "c2", "kind": "edit", "title": "Edit", "status": "in_progress", "rawInput": {"path": "/work/aurora/card.rs"}}),
    ]
}

fn change(id: &str, path: &str, line: u32, old: &str, new: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "kind": "edit", "title": "Edit", "status": "completed", "rawInput": {"path": path},
        "locations": [{"path": path, "line": line}], "content": [{"type": "diff", "path": path, "oldText": old, "newText": new}]})
}

fn button_desk() -> Vec<Value> {
    let mut log = [button_before(), button_first(), button_cards()].concat();
    let put = |log: &mut Vec<Value>, id: &str, with: Value| {
        if let Some(u) = log.iter_mut().find(|u| u["toolCallId"] == id) {
            *u = with;
        }
    };
    put(&mut log, "b3", change("b3", "/work/aurora/src/ui/button.rs", 41, "fn draw(&self, f: &mut Frame) {\n    f.scale(1.0);\n    f.text(&self.label);\n}\n",
        "fn draw(&self, f: &mut Frame) {\n    let size = if self.pressed\n        { 0.97 } else { 1.0 };\n    f.scale(spring(size));\n    f.text(&self.label);\n}\n"));
    put(&mut log, "b4", change("b4", "/work/aurora/tests/save.rs", 12, "    click(\"Save\");\n    assert!(saved());\n    close();\n",
        "    click_button(\"Save\");\n    wait_for_save();\n    assert_eq!(text(), \"hello\");\n}\n\nfn wait_for_save() {\n    let started = Instant::now();\n    let most = Duration::from_secs(2);\n    while started.elapsed() < most {\n        if saved() {\n            return;\n        }\n        sleep(Duration::from_millis(10));\n    }\n    panic!(\"not saved\");\n}\n"));
    let last = log.len() - 1;
    log[last]["rawInput"] = json!({"path": "/work/aurora/src/ui/card.rs"});
    log.insert(last, chunk("agent_message_chunk", "The cards use the same spring, so it's one change in `card.rs`. I'm adding it now."));
    log
}

fn button_live() -> Vec<Value> {
    let mut log = [button_before(), button_first()].concat();
    log.truncate(log.len() - 2);
    log.push(json!({"sessionUpdate": "tool_call", "toolCallId": "b5", "kind": "execute", "title": "Run", "status": "in_progress", "rawInput": {"command": "cargo test save"}}));
    log
}

fn release() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "are we ready for 0.4.2?"),
        chunk("agent_message_chunk", "Nearly. The login fix isn't in the changelog yet. I can add it before we tag."),
        chunk("user_message_chunk", "yes add it. bump the version, run the tests and push if they pass"),
        edit("r1", "CHANGELOG.md", "## 0.4.1\n", "## 0.4.2\n\n- After signing in you go back to the page you were on.\n\n## 0.4.1\n"),
        edit("r2", "Cargo.toml", "version = \"0.4.1\"\n", "version = \"0.4.2\"\n"),
        run("r3", "cargo test", "test result: ok. 214 passed"),
        run("r4", "git add CHANGELOG.md Cargo.toml", ""),
        run("r5", "git commit -m \"Release 0.4.2\"", "[main 81c02aa] Release 0.4.2"),
        run("r6", "git log --oneline origin/main..HEAD", "81c02aa Release 0.4.2\n4be19d0 Send people back after login\n2f7a113 Faster save button"),
        chunk("agent_message_chunk", "The changelog has the login fix, the version is 0.4.2 and all 214 tests pass.\nThere are 3 commits to push."),
    ]
}

fn pricing() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "can you merge the two pricing pages into one?"),
        read("p1", "src/pages/pricing.html"),
        read("p2", "src/pages/pricing-old.html"),
        read("p3", "src/styles/pricing.css"),
        read("p4", "src/pages/plans.js"),
        chunk("agent_message_chunk", "I can. They say mostly the same thing, but only the old page has a yearly toggle.\nTwo questions before I start."),
    ]
}

fn push_ask() -> Value {
    json!({"toolCall": {"toolCallId": "r7", "kind": "execute", "title": "Run", "status": "pending", "rawInput": {"command": "git push origin main", "description": "Pushes 3 commits to main on GitHub."}},
        "options": [
            {"optionId": "reject_once", "name": "Don't allow", "kind": "reject_once"},
            {"optionId": "allow_once", "name": "Allow", "kind": "allow_once"},
            {"optionId": "allow_always", "name": "Always allow", "kind": "allow_always"},
        ]})
}

fn ask_id(a: &Value) -> &'static str {
    match a["toolCall"]["toolCallId"].as_str() {
        Some("s1") => "demo-screen-1",
        Some("s2") => "demo-screen-2",
        _ => "demo-ask",
    }
}

fn run_ask(id: &str, command: &str) -> Value {
    json!({"toolCall": {"toolCallId": id, "kind": "execute", "title": "Run", "status": "pending", "rawInput": {"command": command}},
        "options": [
            {"optionId": "reject_once", "name": "Don't allow", "kind": "reject_once"},
            {"optionId": "allow_once", "name": "Allow", "kind": "allow_once"},
            {"optionId": "allow_always", "name": "Always allow", "kind": "allow_always"},
        ]})
}

fn toggle_ask() -> Value {
    json!({"toolCall": {"toolCallId": "p5", "kind": "other", "title": "Two questions", "status": "pending", "rawInput": {"questions": [
            {"question": "Should the new page keep the yearly toggle?", "options": [
                {"label": "Keep it", "description": "Most visitors use it today"},
                {"label": "Show both prices", "description": "No toggle, a longer page"},
                {"label": "Drop it", "description": "Monthly prices only"}]},
            {"question": "What should happen to the old page's address?", "options": [
                {"label": "Send it to the new page", "description": "Old links keep working"},
                {"label": "Remove it", "description": "Old links stop working"}]}]}},
        "options": [
            {"optionId": "q0", "name": "Keep it", "kind": "allow_once"},
            {"optionId": "q1", "name": "Show both prices", "kind": "allow_once"},
            {"optionId": "q2", "name": "Drop it", "kind": "allow_once"},
        ]})
}

fn rain() -> Vec<Value> {
    vec![
        chunk("user_message_chunk", "add rain charts to the forecast page"),
        read("t0", "src/forecast.tsx"),
        json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "kind": "execute", "title": "Run", "status": "failed", "rawInput": {"command": "npm run build"}, "content": [{"type": "content", "content": {"type": "text", "text": "Cannot find module d3-scale"}}]}),
        chunk("agent_message_chunk", "The build failed because `d3-scale` isn't installed. Should I install it?"),
    ]
}

fn big() -> Vec<Value> {
    let mut log = Vec::new();
    for i in 0..1000 {
        log.push(chunk("user_message_chunk", &format!("step {i}: tidy the next part of the code")));
        log.push(chunk("agent_message_chunk", &format!("Part {i} is tidy now.\n\n- I renamed **two** functions.\n- `cargo test` passes.\n\n```rust\nfn part_{i}() -> u32 {{\n    {i}\n}}\n```")));
    }
    log
}

fn options() -> Value {
    json!([
        {"id": "model", "name": "Model", "category": "model", "currentValue": "large", "options": [
            {"value": "large", "name": "Large"}, {"value": "small", "name": "Small"}, {"value": "gemini-3-pro", "name": "Gemini 3 Pro"}]},
        {"id": "mode", "name": "Approvals", "category": "mode", "currentValue": "ask", "options": [
            {"value": "ask", "name": "Ask first"}, {"value": "auto", "name": "Auto"}, {"value": "plan", "name": "Plan only"}]},
    ])
}

pub enum Fed {
    Now(Result<Value, String>),
    After(u64, Result<Value, String>),
    Never,
}

pub type Feed = fn(&str, &Value) -> Option<Fed>;

static FEED: Mutex<Option<Feed>> = Mutex::new(None);

pub fn feed(with: Option<Feed>) {
    *FEED.lock().unwrap_or_else(|e| e.into_inner()) = with;
}

fn fed(op: &str, v: &Value) -> Option<Fed> {
    let f = (*FEED.lock().unwrap_or_else(|e| e.into_inner()))?;
    f(op, v)
}

fn reply(id: &Value, got: Result<Value, String>) -> Value {
    match got {
        Ok(ok) => json!({"id": id, "ok": ok}),
        Err(why) => json!({"id": id, "error": why}),
    }
}

static BIG: AtomicBool = AtomicBool::new(false);
static DESK: AtomicBool = AtomicBool::new(false);
static MADE: AtomicBool = AtomicBool::new(false);

pub fn with_made_task(on: bool) {
    MADE.store(on, Ordering::Relaxed);
}

fn made() -> Vec<Value> {
    let one = |id: &str, modality: &str, path: &str| {
        let mut t = tool(id, "other", "media_generate", json!({"modality": modality}), &json!({"status": "ok", "path": path}).to_string());
        t["name"] = json!("media_generate");
        t
    };
    vec![
        chunk("user_message_chunk", "Draw a fox and say hello"),
        one("m1", "image", "/work/aurora/.vouy-media/a-red-fox-1.png"),
        one("m2", "audio", "/work/aurora/.vouy-media/hello-2.mp3"),
        chunk("agent_message_chunk", "Here they are."),
    ]
}

static LONG: AtomicUsize = AtomicUsize::new(0);

pub fn with_long_answer(bytes: usize) {
    LONG.store(bytes, Ordering::Relaxed);
}

pub fn on_a_desk(on: bool) {
    DESK.store(on, Ordering::Relaxed);
}

pub fn with_big_task(on: bool) {
    BIG.store(on, Ordering::Relaxed);
}

fn day(hour: i64, minute: i64, back: i64) -> i64 {
    NOW - NOW.rem_euclid(86_400) - back * 86_400 + hour * 3600 + minute * 60
}

fn history(what: Option<&str>, before: Option<i64>) -> Value {
    let all = json!([
        {"at": day(9, 32, 0), "session": "release", "title": "Release 0.4.2", "project": "aurora", "what": "allowed", "text": "You allowed", "code": "cargo test", "by": "Sam's iPhone"},
        {"at": day(9, 16, 0), "session": "login", "title": "Fix the login redirect", "project": "aurora", "what": "finished", "text": "Finished, 3 files changed", "code": null, "seconds": 95, "files": 3},
        {"at": day(8, 0, 0), "session": "brief", "title": "Morning brief", "project": "work", "what": "finished", "text": "Finished in 41 seconds", "code": null, "seconds": 41, "files": 0},
        {"at": day(17, 40, 1), "session": "readme", "title": "Tidy the readme", "project": "notes", "what": "denied", "text": "You didn't allow", "code": "git push"},
        {"at": day(14, 3, 1), "session": "settings", "title": "Polish the settings", "project": "aurora", "what": "finished", "text": "Finished, 5 files changed", "code": null, "seconds": 312, "files": 5},
    ]);
    let items: Vec<&Value> = all.as_array().into_iter().flatten().filter(|i| what.is_none_or(|w| i["what"] == w) && before.is_none_or(|b| i["at"].as_i64().unwrap_or(0) < b)).collect();
    json!({"items": items, "more": false})
}

fn pages() -> Value {
    json!({"docs": [
        {"path": "/work/aurora/notes/decided.md", "title": "What we decided", "project": "aurora", "by": "Vouy", "at": day(9, 12, 0)},
        {"path": "/work/aurora/release-questions.md", "title": "Questions for the release", "project": "aurora", "by": "You", "at": day(16, 20, 2)},
    ], "tables": [
        {"path": "/work/aurora/bugs.csv", "title": "Bugs to fix", "project": "aurora", "by": "Vouy", "rows": 9, "done": null, "at": day(9, 5, 0), "group": "owner"},
        {"path": "/work/aurora/release-steps.csv", "title": "Release steps", "project": "aurora", "by": "Vouy", "rows": 14, "done": 6, "group": null, "at": day(8, 50, 0)},
    ]})
}

fn side(text: &str) -> String {
    if text.contains("spring") {
        "It sets how small a card gets while you press it. At 1.0 it stays the same size, and lower numbers shrink it more.\n\nYours is 0.97, which is quite subtle. Try 0.92 if you want people to notice it.".into()
    } else {
        "I read this task again. This is the demo, so I can only tell you what is in it: the button springs when pressed, the test now waits for the save, and the cards are next.".into()
    }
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
        let (log, from) = (t.log.clone(), t.older);
        let cursor = if from > 0 { json!(from) } else { Value::Null };
        self.say(json!({"id": id, "ok": {"run": t.session, "session": t.session, "cwd": t.cwd, "title": t.title, "reset": true, "state": t.state, "options": options(),
            "commands": [{"name": "review", "description": "Look for mistakes in the changes"}, {"name": "compact", "description": "Shorten what Vouy remembers"}], "cursor": cursor, "upto": log.len()}}));
        for (i, u) in log.iter().enumerate().skip(from) {
            self.say(json!({"run": session, "seq": i + 1, "msg": {"update": u}}));
        }
        if let Some(a) = &t.ask {
            self.say(json!({"run": session, "ask": ask_id(a), "open": true, "msg": a}));
        }
    }

    fn older(&self, session: &str, cursor: &Value) -> Value {
        let Some(t) = self.tasks.iter().find(|t| t.session == session) else { return json!({"cursor": null, "updates": []}) };
        let upto = cursor.as_u64().map_or(0, |c| c as usize).min(t.log.len());
        let from = upto.saturating_sub(40);
        let updates: Vec<Value> = t.log[from..upto].iter().map(|u| json!({"update": u})).collect();
        json!({"cursor": if from > 0 { json!(from) } else { Value::Null }, "updates": updates})
    }

    fn list_row(&self, session: &str) {
        if let Some(t) = self.tasks.iter().find(|t| t.session == session) {
            self.say(json!({"list": Self::row(t)}));
        }
    }

    fn needs(&self) -> Value {
        let mut items = Vec::new();
        for t in &self.tasks {
            let project = crate::view::base(t.cwd);
            if let Some(a) = &t.ask {
                let call = &a["toolCall"];
                let question = call["rawInput"]["questions"][0]["question"].as_str();
                let mut choices: Vec<Value> = a["options"].as_array().into_iter().flatten()
                    .filter(|o| o["kind"] != "allow_always")
                    .map(|o| json!({"id": o["optionId"], "label": o["name"], "kind": o["kind"]})).collect();
                if question.is_some() && choices.len() > 2 {
                    choices.remove(1);
                }
                items.push(match question {
                    Some(q) => json!({"kind": "question", "run": t.session, "session": t.session, "title": t.title, "project": project, "ask": "demo-ask", "what": q, "code": null, "choices": choices, "reply": true, "at": t.at}),
                    None => json!({"kind": "ask", "run": t.session, "session": t.session, "title": t.title, "project": project, "ask": "demo-ask", "what": "Wants to run", "code": call["rawInput"]["command"], "choices": choices, "reply": false, "at": t.at}),
                });
            } else if t.state == "failed" && t.more["dismissed"] != true {
                items.push(json!({"kind": "failed", "run": null, "session": t.session, "title": t.title, "project": project, "cwd": t.cwd, "what": t.more["why"].as_str().unwrap_or("Failed"), "why": "d3-scale is missing", "at": t.at,
                    "fix": {"label": "Install it", "prompt": "Install d3-scale and run the build again"}}));
            }
        }
        json!({"items": items})
    }

    fn plan(&self, session: &str) -> Value {
        let Some(t) = self.tasks.iter().find(|t| t.session == session) else { return json!({"steps": [], "helpers": [], "programs": []}) };
        let steps: Vec<Value> = t.log.iter().rev().find(|u| u["sessionUpdate"] == "plan").and_then(|u| u["entries"].as_array()).into_iter().flatten()
            .map(|e| json!({"text": e["content"], "status": match e["status"].as_str() { Some("completed") => "done", Some("in_progress") => "doing", _ => "todo" }})).collect();
        let mine = session == "button";
        json!({"steps": steps, "helpers": if mine { json!(self.helpers) } else { json!([]) }, "programs": if mine { json!(self.programs) } else { json!([]) }})
    }

    fn share(&self, session: &str) -> Value {
        let Some(t) = self.tasks.iter().find(|t| t.session == session) else { return json!({"title": "", "text": "", "cut": false}) };
        let mut text = format!("# {}\n", t.title);
        for u in &t.log {
            let words = u["content"]["text"].as_str().unwrap_or_default();
            match u["sessionUpdate"].as_str() {
                Some("user_message_chunk") => text.push_str(&format!("\n**You:** {words}\n")),
                Some("agent_message_chunk") => text.push_str(&format!("\n**Vouy:** {words}\n")),
                _ => {}
            }
        }
        json!({"title": t.title, "text": text, "cut": false})
    }
}

async fn speak(demo: &Arc<Mutex<Demo>>, session: &str, text: &str) {
    speak_at(demo, session, text, 28).await;
}

async fn speak_at(demo: &Arc<Mutex<Demo>>, session: &str, text: &str, ms: u64) {
    speak_in(demo, session, text, 9, ms).await;
}

async fn speak_in(demo: &Arc<Mutex<Demo>>, session: &str, text: &str, step: usize, ms: u64) {
    let mut from = 0;
    while from < text.len() {
        let mut to = (from + step).min(text.len());
        while !text.is_char_boundary(to) {
            to += 1;
        }
        demo.lock().unwrap_or_else(|e| e.into_inner()).add(session, chunk("agent_message_chunk", &text[from..to]));
        from = to;
        sleep(Duration::from_millis(ms)).await;
    }
}

async fn turn(demo: Arc<Mutex<Demo>>, session: String) {
    let with = |f: &mut dyn FnMut(&mut Demo)| f(&mut demo.lock().unwrap_or_else(|e| e.into_inner()));
    if session == "big" {
        let bytes = LONG.load(Ordering::Relaxed);
        if bytes > 0 {
            let mut long = String::new();
            for i in 0.. {
                if long.len() >= bytes {
                    break;
                }
                long.push_str(&format!("Part {i} of a long answer, with **bold words** and `code` in it, the way a real one reads.\n\n- one point\n- another point\n\n```rust\nfn part_{i}() -> u32 {{\n    {i}\n}}\n```\n\n"));
            }
            speak_in(&demo, &session, &long, 2000, 4).await;
        } else {
            let long = "Here is a longer answer that streams in small pieces, the way a real one does. ".repeat(40);
            speak_at(&demo, &session, &long, 4).await;
        }
        with(&mut |d| {
            d.say(json!({"run": session, "turn": "end", "stopReason": "end_turn"}));
            d.set(&session, "idle");
        });
        return;
    }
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
    let task = |session, cwd, title: &str, state, ago, log, more| Task { session, older: 0, cwd, title: title.into(), state, at: NOW - ago, log, ask: None, more };
    let said = |asked: &str, answer: &str| vec![chunk("user_message_chunk", asked), chunk("agent_message_chunk", answer)];
    let mut all = vec![
        task("release", "/work/aurora", "Release 0.4.2", "waiting", 60, release(), json!({"files": 2})),
        task("pricing", "/work/site", "Pricing pages", "waiting", 140, pricing(), json!({"question": true})),
        task("button", "/work/aurora", "Save button", "working", 0, if DESK.load(Ordering::Relaxed) { button_desk() } else { [button_before(), button_first(), button_cards()].concat() }, json!({"started": NOW - 84, "files": 3, "doing": "Editing card.rs"})),
        task("changes", "/work/aurora", "What changed in aurora", "working", 0, vec![chunk("user_message_chunk", "Tell me what changed in aurora since yesterday")], json!({"started": NOW - 12, "from": "tide", "doing": "Reading the commits"})),
        task("login", "/work/aurora", "Fix the login redirect", "idle", 1500, login(), json!({"files": 3, "added": 28, "removed": 3})),
        task("rain", "/work/umbrella", "Rain charts", "failed", 3600, rain(), json!({"why": "Build failed"})),
        task("brief", "/work", "Morning brief", "idle", 6019, said("Brief me on mail and calendar", "Two things need you today, and the afternoon is free.\n\n- Noor wants a yes on the release notes.\n- Ines moved the design review to 15:00."), json!({"from": "tide", "started": NOW - 6060})),
        task("readme", "/work/notes", "Tidy the readme", "idle", 57_660, said("tidy the readme", "The readme is half as long now and starts with how to install it."), json!({"files": 1, "added": 12, "removed": 9})),
        task("settings", "/work/aurora", "Polish the settings", "idle", 70_680, said("polish the settings page", "Every row lines up now, and the page works with large text."), json!({"files": 5, "added": 64, "removed": 41})),
        task("footer", "/work/site", "Shorter footer", "idle", 350_000, said("make the footer shorter", "It has two links fewer and fits on one line on a phone."), json!({"files": 1, "added": 6, "removed": 14})),
    ];
    all.push(task("live", "/work/aurora", "Save button", "working", 0, button_live(), json!({"archived": true, "started": NOW - 84})));
    all[0].ask = Some(push_ask());
    all[1].ask = Some(toggle_ask());
    all[2].older = button_before().len();
    if BIG.load(Ordering::Relaxed) {
        all.push(task("big", "/work/aurora", "A long task", "idle", 90_000, big(), json!({"archived": true})));
    }
    if MADE.load(Ordering::Relaxed) {
        all.push(task("made", "/work/aurora", "A fox", "idle", 90_000, made(), json!({"archived": true})));
    }
    let helpers = vec![
        json!({"id": "c1", "name": "Checks the tests", "doing": "Running cargo test", "state": "working"}),
        json!({"id": "c2", "name": "Looks for other cards", "doing": "Found 3 places", "state": "idle"}),
    ];
    let programs = vec![json!({"pid": 4121, "command": "npm run dev", "since": day(9, 22, 0), "ports": [3000], "url": "localhost:3000"})];
    let demo = Arc::new(Mutex::new(Demo { tasks: all, to: to.clone(), made: 0, helpers, programs }));
    let mut turns: Vec<tokio::task::JoinHandle<()>> = Vec::new();
    while let Some(line) = from.recv().await {
        let v: Value = serde_json::from_str(&line).unwrap_or_default();
        let (id, run) = (v["id"].clone(), v["run"].as_str().or(v["session"].as_str()).unwrap_or_default().to_string());
        match fed(v["op"].as_str().unwrap_or_default(), &v) {
            Some(Fed::Now(Ok(mut ok))) if ok.get("updates").is_some() => {
                let updates = ok["updates"].take();
                let _ = to.send(json!({"id": id, "ok": ok}));
                for (i, u) in updates.as_array().into_iter().flatten().enumerate() {
                    let _ = to.send(json!({"run": run, "seq": i + 1, "msg": {"update": u}}));
                }
                continue;
            }
            Some(Fed::Now(got)) => {
                let _ = to.send(reply(&id, got));
                continue;
            }
            Some(Fed::After(ms, got)) => {
                let to = to.clone();
                tokio::spawn(async move {
                    sleep(Duration::from_millis(ms)).await;
                    let _ = to.send(reply(&id, got));
                });
                continue;
            }
            Some(Fed::Never) => continue,
            None => {}
        }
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
                d.tasks.insert(0, Task { session, older: 0, cwd, title: "New task".into(), state: "idle", at: crate::core::now(), log: vec![], ask: None, more: json!({}) });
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
                if !steer && text.contains("screen-help.txt:") {
                    d.say(json!({"run": run, "turn": "start"}));
                    d.set(&run, "working");
                    let ask = run_ask("s1", &format!("{SCREEN} click 0.62 0.41"));
                    if let Some(t) = d.tasks.iter_mut().find(|t| t.session == run) {
                        t.ask = Some(ask.clone());
                    }
                    d.say(json!({"run": run, "ask": ask_id(&ask), "open": true, "msg": ask}));
                } else if !steer {
                    d.say(json!({"run": run, "turn": "start"}));
                    d.set(&run, "working");
                    drop(d);
                    turns.push(tokio::spawn(turn(demo.clone(), run)));
                }
            }
            "answer" => {
                let option = v["option"].as_str().unwrap_or_default().to_string();
                let allowed = option.starts_with("allow");
                let question = d.tasks.iter().find(|t| t.session == run).and_then(|t| t.ask.as_ref()).is_some_and(|a| a["toolCall"]["rawInput"]["questions"].is_array());
                let call = d.tasks.iter().find(|t| t.session == run).and_then(|t| t.ask.as_ref()).map(|a| a["toolCall"].clone()).unwrap_or_default();
                if let Some(t) = d.tasks.iter_mut().find(|t| t.session == run) {
                    t.ask = None;
                    t.more["question"] = json!(false);
                }
                ok(&d, json!({"gone": false}));
                d.say(json!({"run": run, "ask": ask_id(&json!({"toolCall": call})), "open": false}));
                if question {
                    let words = option.strip_prefix("__text__:").map(str::to_string);
                    let reply = match words {
                        Some(w) if !w.trim().is_empty() => format!("Got it: {}. I'll merge the pages that way.", w.trim().replace('\n', ", ")),
                        _ => "Thanks. I'll merge the pages now.".to_string(),
                    };
                    d.add(&run, chunk("agent_message_chunk", &format!("\n\n{reply}")));
                } else if call["toolCallId"] == "s1" && allowed {
                    d.add(&run, tool("s1", "execute", "Run", call["rawInput"].clone(), "Done."));
                    let ask = run_ask("s2", "rm -rf build");
                    if let Some(t) = d.tasks.iter_mut().find(|t| t.session == run) {
                        t.ask = Some(ask.clone());
                    }
                    d.say(json!({"run": run, "ask": ask_id(&ask), "open": true, "msg": ask}));
                    continue;
                } else if call["toolCallId"] == "s2" {
                    d.add(&run, chunk("agent_message_chunk", if allowed { "\n\nThe build folder is gone." } else { "\n\nOK, I left the build folder." }));
                } else if allowed {
                    d.add(&run, tool("r7", "execute", "Run", json!({"command": "git push origin main"}), "main -> main"));
                    d.add(&run, chunk("agent_message_chunk", "\n\nPushed. Version 0.4.2 is on main."));
                } else {
                    d.add(&run, chunk("agent_message_chunk", "\n\nOK, I didn't push it. The 3 commits are still on your server."));
                }
                d.say(json!({"run": run, "turn": "end", "stopReason": "end_turn"}));
                d.set(&run, "idle");
            }
            "history" => {
                let page = d.older(&run, &v["cursor"]);
                ok(&d, page);
            }
            "sessions.needs" => {
                let needs = d.needs();
                ok(&d, needs);
            }
            "sessions.history" => ok(&d, history(v["what"].as_str(), v["before"].as_i64())),
            "sessions.pages" => ok(&d, pages()),
            "sessions.plan" => {
                let plan = d.plan(&run);
                ok(&d, plan);
            }
            "sessions.helper_stop" => {
                let helper = v["helper"].clone();
                for h in d.helpers.iter_mut().filter(|h| h["id"] == helper) {
                    h["state"] = json!("idle");
                    h["doing"] = json!("Stopped");
                }
                ok(&d, json!({"stopped": true}));
            }
            "sessions.program_stop" => {
                let pid = v["pid"].clone();
                d.programs.retain(|p| p["pid"] != pid);
                ok(&d, json!({"stopped": true}));
            }
            "sessions.side" => ok(&d, json!({"side": v["side"].as_str().unwrap_or("demo-side"), "reply": side(v["text"].as_str().unwrap_or_default())})),
            "sessions.side_close" => ok(&d, json!({})),
            "sessions.share" => {
                let shared = d.share(&run);
                ok(&d, shared);
            }
            "sessions.pin" | "sessions.archive" | "sessions.dismiss" => {
                let op = v["op"].as_str().unwrap_or_default().trim_start_matches("sessions.").to_string();
                let field = match op.as_str() { "pin" => "pinned", "archive" => "archived", _ => "dismissed" };
                let on = v["on"].as_bool().unwrap_or(true);
                let mut names: Vec<String> = v["sessions"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
                names.extend(v["session"].as_str().map(str::to_string));
                for t in d.tasks.iter_mut().filter(|t| names.iter().any(|n| n == t.session)) {
                    t.more[field] = json!(on);
                }
                ok(&d, json!({field: on, "count": names.len()}));
                for name in &names {
                    d.list_row(name);
                }
            }
            "sessions.delete" => {
                let names: Vec<String> = v["sessions"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
                if d.tasks.iter().any(|t| names.iter().any(|n| n == t.session) && matches!(t.state, "working" | "waiting")) {
                    d.say(json!({"id": id, "error": "Stop this task before you delete it."}));
                } else {
                    let before = d.tasks.len();
                    d.tasks.retain(|t| !names.iter().any(|n| n == t.session));
                    let gone = before - d.tasks.len();
                    ok(&d, json!({"deleted": gone}));
                }
            }
            "sessions.fork" => {
                let Some(t) = d.tasks.iter().find(|t| t.session == run) else {
                    d.say(json!({"id": id, "error": "This task closed."}));
                    continue;
                };
                let (cwd, title, log, more) = (t.cwd, t.title.clone(), t.log.clone(), t.more.clone());
                d.made += 1;
                let session: &'static str = Box::leak(format!("demo-{}", d.made).into_boxed_str());
                d.tasks.insert(0, Task { session, older: 0, cwd, title: title.clone(), state: "idle", at: crate::core::now(), log, ask: None, more: json!({"files": more["files"]}) });
                ok(&d, json!({"session": session, "cwd": cwd, "title": title}));
                d.list_row(session);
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
