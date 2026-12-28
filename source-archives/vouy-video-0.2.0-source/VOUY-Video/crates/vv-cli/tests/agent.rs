//! Talks to the real program the way an agent's app does: over standard input and output, over HTTP, and through the bridge to an open app.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PROGRAM: &str = env!("CARGO_BIN_EXE_vouy-video-mcp");
const OLD: &str = "2025-06-18";
const NEW: &str = "2026-07-28";

struct Room(PathBuf);

impl Room {
    fn new(name: &str) -> Room {
        let dir = std::env::temp_dir().join(format!("vv-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("films")).unwrap();
        Room(dir)
    }

    fn program(&self, args: &[&str]) -> Command {
        let mut c = Command::new(PROGRAM);
        c.args(args).env("VOUY_VIDEO_HOME", self.0.join("home")).env("VOUY_VIDEO_NO_SOUND", "1").current_dir(&self.0);
        c
    }

    fn film(&self, name: &str) -> String {
        self.0.join("films").join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A client on standard input and output.
struct Client {
    child: Child,
    to: Option<ChildStdin>,
    from: Receiver<Value>,
    aside: Vec<Value>,
    next: u64,
}

impl Client {
    fn start(mut c: Command) -> Client {
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (tx, from) = channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let v = serde_json::from_str(&line).unwrap_or_else(|e| panic!("not JSON ({e}): {line}"));
                if tx.send(v).is_err() {
                    return;
                }
            }
        });
        Client { to: child.stdin.take(), child, from, aside: vec![], next: 0 }
    }

    fn send(&mut self, v: Value) {
        let to = self.to.as_mut().unwrap();
        writeln!(to, "{v}").unwrap();
        to.flush().unwrap();
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let v = self.from.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| panic!("no answer to {method}"));
            if v["id"] == id && v.get("method").is_none() {
                return v;
            }
            self.aside.push(v);
        }
    }

    fn begin(&mut self) -> Value {
        self.begin_as("Test agent")
    }

    fn begin_as(&mut self, name: &str) -> Value {
        let r = self.ask("initialize", json!({ "protocolVersion": OLD, "capabilities": {}, "clientInfo": { "name": name, "version": "1" } }));
        self.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        r["result"].clone()
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let r = self.ask("tools/call", json!({ "name": tool, "arguments": arguments }));
        assert!(r.get("error").is_none(), "{tool}: {r}");
        assert_ne!(r["result"]["isError"], true, "{tool}: {}", r["result"]["content"]);
        // The data of an answer is sent once, as text.
        assert!(r["result"].get("structuredContent").is_none(), "{tool} sends its data twice: {r}");
        r["result"]["content"][0]["text"].as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.to = None;
        for _ in 0..100 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if !std::thread::panicking() {
            panic!("the server did not stop when its input closed");
        }
    }
}

#[test]
fn an_agent_makes_a_film_over_stdio() {
    let room = Room::new("film");
    let films = room.0.join("films");
    let mut c = Client::start(room.program(&["--headless", "--folder", films.to_str().unwrap(), "--allow", "files"]));
    let hello = c.begin();
    assert_eq!(hello["protocolVersion"], OLD);
    assert!(hello["capabilities"]["tools"].is_object() && hello["capabilities"]["resources"].is_object() && hello["capabilities"]["prompts"].is_object());
    assert!(hello["instructions"].as_str().is_some_and(|t| t.len() > 100));

    // The list starts small. Every other tool is found with tool_find and can be called by its name all the same.
    let tools = c.ask("tools/list", json!({}))["result"]["tools"].as_array().unwrap().clone();
    assert!((20..=36).contains(&tools.len()) && tools.iter().any(|t| t["name"] == "tool_find"), "{} tools", tools.len());
    let mut all = Client::start(room.program(&["--headless", "--tools", "all"]));
    all.begin();
    let every = all.ask("tools/list", json!({}))["result"]["tools"].as_array().unwrap().len();
    assert!(every > 100, "{every} tools");
    drop(all);
    assert!(!c.ask("prompts/list", json!({}))["result"]["prompts"].as_array().unwrap().is_empty());
    let r = c.ask("resources/read", json!({ "uri": "vouy-video://docs/guide" }));
    assert!(r["result"]["contents"][0]["text"].as_str().unwrap().contains("project_state"), "{r}");

    c.call("project_create", json!({ "name": "By an agent", "width": 320, "height": 180, "fps": 24 }));
    let made = c.call(
        "clip_add",
        json!({ "clips": [
            { "generator": "gradient", "start": 0, "duration": 1.5 },
            { "generator": "title", "start": 0.25, "duration": 1, "params": { "text": "Made by an agent" } },
        ] }),
    );
    let title = made["clips"][1]["id"].clone();
    c.call("animate", json!({ "clip": title, "path": "transform.scale", "ease": "expo_out", "keys": [{ "time": 0, "value": [60, 60] }, { "time": 0.6, "value": [100, 100] }] }));
    let shot = c.ask("tools/call", json!({ "name": "view_frame", "arguments": { "time": 0.8 } }));
    let picture = shot["result"]["content"].as_array().unwrap().iter().find(|p| p["type"] == "image").unwrap_or_else(|| panic!("no picture: {shot}"));
    assert!(picture["data"].as_str().unwrap().len() > 500);
    let texts: Vec<&str> = shot["result"]["content"].as_array().unwrap().iter().filter_map(|p| p["text"].as_str()).collect();
    assert!(texts.len() == 1 && texts[0].contains("\"material\""), "the data of a picture comes once: {texts:?}");

    let path = room.film("agent.mp4");
    c.next += 1;
    let id = c.next;
    c.send(json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "export", "arguments": { "path": path, "speed": "ultrafast" }, "_meta": { "progressToken": "p1" } } }));
    let mut steps = 0;
    let done = loop {
        let v = c.from.recv_timeout(Duration::from_secs(60)).expect("the export went quiet");
        if v["method"] == "notifications/progress" {
            assert_eq!(v["params"]["progressToken"], "p1");
            steps += 1;
        }
        if v["id"] == id && v.get("method").is_none() {
            break v;
        }
    };
    assert_ne!(done["result"]["isError"], true, "{done}");
    assert!(steps > 0, "no progress was reported");
    assert!(std::fs::metadata(&path).unwrap().len() > 1000);
    let info = vv_engine::media::describe(Path::new(&path)).unwrap().info;
    assert!((info.duration - 1.5).abs() < 0.1, "{}", info.duration);

    // A wrong call is an answer the agent can act on, not a broken connection.
    let bad = c.ask("tools/call", json!({ "name": "clip_get", "arguments": { "clip": 999 } }));
    assert_eq!(bad["result"]["isError"], true, "{bad}");
    let bad = c.ask("tools/call", json!({ "name": "clip_get", "arguments": {} }));
    assert!(bad["result"]["isError"] == true || bad["error"]["code"] == -32602, "{bad}");
    assert_eq!(c.ask("nothing/here", json!({}))["error"]["code"], -32601);
}

#[test]
fn work_that_was_not_saved_is_there_the_next_time() {
    let room = Room::new("kept");
    let films = room.0.join("films");
    let start = || Client::start(room.program(&["--headless", "--folder", films.to_str().unwrap(), "--allow", "files,outside"]));
    // One agent leaves in good order right after an edit, the program of the next one is killed.
    for killed in [false, true] {
        let mut c = start();
        c.begin();
        c.call("project_create", json!({ "name": "Kept" }));
        c.call("project_update", json!({ "notes": "last words" }));
        if killed {
            let copies = room.0.join("home/data/autosave");
            for _ in 0..200 {
                if std::fs::read_dir(&copies).is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "autosave"))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            c.child.kill().unwrap();
        }
        drop(c);
        let mut c = start();
        c.begin();
        let left = c.call("project_recent", json!({}))["unsaved_work"].clone();
        assert_eq!(left.as_array().unwrap().len(), 1, "{left}");
        c.call("project_open", json!({ "path": left[0]["file"] }));
        let state = c.call("project_state", json!({}));
        assert_eq!((&state["name"], &state["unsaved_changes"]), (&json!("Kept"), &json!(true)), "{state}");
        c.call("project_save", json!({ "path": room.film(&format!("kept-{killed}.vvproj")) }));
        assert_eq!(vv_core::persist::load(Path::new(&room.film(&format!("kept-{killed}.vvproj")))).unwrap().notes, "last words");
    }
}

#[test]
fn the_newest_revision_needs_no_handshake() {
    let room = Room::new("new");
    let mut c = Client::start(room.program(&["--headless"]));
    let meta = json!({ "io.modelcontextprotocol/protocolVersion": NEW, "io.modelcontextprotocol/clientInfo": { "name": "New agent", "version": "1" }, "io.modelcontextprotocol/clientCapabilities": {} });
    let r = c.ask("server/discover", json!({ "_meta": meta }));
    assert!(r["result"]["supportedVersions"].as_array().is_some_and(|v| v.iter().any(|v| v == NEW)), "{r}");
    let r = c.ask("tools/call", json!({ "name": "project_state", "arguments": {}, "_meta": meta }));
    assert_ne!(r["result"]["isError"], true, "{r}");
    let state: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap_or("")).unwrap_or(Value::Null);
    assert!(state["sequences"].is_array() || state.is_object(), "{r}");
}

/// One request on a fresh connection. Returns the status and the body.
fn http(address: &str, headers: &[(&str, &str)], body: &Value) -> (u16, String) {
    let mut s = TcpStream::connect(address).unwrap();
    let body = body.to_string();
    let mut head = format!("POST /mcp HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\n", body.len());
    headers.iter().for_each(|(k, v)| head.push_str(&format!("{k}: {v}\r\n")));
    s.write_all(format!("{head}\r\n{body}").as_bytes()).unwrap();
    let mut out = String::new();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.read_to_string(&mut out).unwrap();
    let status = out.split(' ').nth(1).unwrap().parse().unwrap();
    (status, out.split_once("\r\n\r\n").map(|p| p.1.to_string()).unwrap_or_default())
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn http_wants_the_token_and_the_right_origin() {
    let room = Room::new("http");
    let mut child = room.program(&["--headless", "--http", "127.0.0.1:0", "--token", "secret-for-this-test"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let _server = Server(child);
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    let address = line.trim().trim_start_matches("http://").trim_end_matches("/mcp").to_string();
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": OLD, "capabilities": {}, "clientInfo": { "name": "Test", "version": "1" } } });
    assert_eq!(http(&address, &[], &hello).0, 401);
    assert_eq!(http(&address, &[("Authorization", "Bearer wrong")], &hello).0, 401);
    let good = ("Authorization", "Bearer secret-for-this-test");
    assert_eq!(http(&address, &[good, ("Origin", "https://evil.example")], &hello).0, 403);
    let (status, body) = http(&address, &[good], &hello);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("serverInfo"), "{body}");
}

#[test]
fn a_client_joins_the_project_of_the_open_app() {
    let room = Room::new("bridge");
    let folders = vv_engine::Folders::inside(&room.0.join("home"));
    // SAFETY: every program of this test sets the same value.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let app = vv_tools::App::start(folders, true).unwrap();
    let door = vv_tools::Reception::open(&app).unwrap();
    app.session.create(vv_engine::NewProject { name: "On the screen".into(), settings: Default::default() });

    let mut c = Client::start(room.program(&["mcp"]));
    c.begin();
    let state = c.call("project_state", json!({}));
    assert!(state.to_string().contains("On the screen"), "{state}");
    c.call("project_update", json!({ "name": "Renamed by the agent" }));
    assert_eq!(app.session.project().name, "Renamed by the agent");
    let seen = app.activity.recent(10);
    assert!(seen.iter().any(|a| format!("{a:?}").contains("Test agent")), "{seen:?}");
    // What the person does in the app shows up for the client. Their undo would not take back the agent's step.
    app.session.apply("user", vv_engine::core::Command::RenameProject { name: "On the screen".into() }).unwrap();
    assert!(c.call("project_state", json!({})).to_string().contains("On the screen"));
    drop(c);

    // Without the app, the next client works alone.
    drop(door);
    let mut c = Client::start(room.program(&["mcp"]));
    c.begin();
    assert!(!c.call("project_state", json!({})).to_string().contains("On the screen"));
}

/// Stands in for the open app: answers most calls, and holds the ones named "hang" until the other side hangs up.
struct Desk {
    seen: Arc<Mutex<Vec<String>>>,
    left: Arc<AtomicUsize>,
}

impl Desk {
    fn open(room: &Room) -> Desk {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        std::fs::create_dir_all(room.0.join("home/config")).unwrap();
        let note = json!({ "address": door.local_addr().unwrap(), "path": "/mcp", "token": "t", "process": std::process::id() });
        std::fs::write(room.0.join("home/config/agent.json"), note.to_string()).unwrap();
        let desk = Desk { seen: Arc::default(), left: Arc::default() };
        let (seen, left) = (desk.seen.clone(), desk.left.clone());
        std::thread::spawn(move || {
            for mut s in door.incoming().map_while(Result::ok) {
                let (seen, left) = (seen.clone(), left.clone());
                std::thread::spawn(move || {
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    let mut head = String::new();
                    while r.read_line(&mut head).is_ok_and(|n| n > 2) {}
                    let length = head.to_lowercase().split("content-length: ").nth(1).and_then(|t| t.split_whitespace().next()?.parse().ok()).unwrap_or(0);
                    let mut body = vec![0; length];
                    r.read_exact(&mut body).unwrap();
                    seen.lock().unwrap().push(head);
                    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
                    if body["params"]["name"] == "vanish" {
                        // It has the whole call and goes away without a word.
                        return;
                    }
                    if body["params"]["name"] == "hang" {
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n");
                        let _ = r.read(&mut [0]);
                        left.fetch_add(1, SeqCst);
                        return;
                    }
                    let answer = json!({ "jsonrpc": "2.0", "id": body["id"], "result": {} }).to_string();
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}", answer.len()).as_bytes());
                });
            }
        });
        desk
    }

    fn wait_left(&self, n: usize) {
        for _ in 0..100 {
            if self.left.load(SeqCst) >= n {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the call was not ended");
    }
}

fn modern_meta() -> Value {
    json!({ "io.modelcontextprotocol/protocolVersion": NEW, "io.modelcontextprotocol/clientInfo": { "name": "New agent", "version": "1" }, "io.modelcontextprotocol/clientCapabilities": { "elicitation": { "form": {} } } })
}

#[test]
fn the_way_to_the_app_ends_calls_that_nobody_waits_for() {
    let room = Room::new("desk");
    let desk = Desk::open(&room);
    let mut c = Client::start(room.program(&["mcp"]));
    c.ask("tasks/get", json!({ "taskId": "task-7", "_meta": modern_meta() }));
    assert!(desk.seen.lock().unwrap().iter().any(|h| h.contains("Mcp-Name: task-7")), "a task call has to name its task");
    let hang = |id: u64| json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "hang", "arguments": {}, "_meta": modern_meta() } });
    c.send(hang(100));
    std::thread::sleep(Duration::from_millis(300));
    c.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 100, "_meta": modern_meta() } }));
    desk.wait_left(1);
    // A call that is still open does not keep the program alive. Dropping the client checks that.
    c.send(hang(101));
    std::thread::sleep(Duration::from_millis(300));
    drop(c);
    desk.wait_left(2);
}

#[test]
fn each_question_needs_its_own_answer() {
    let room = Room::new("questions");
    let films = room.0.join("films");
    let mut c = Client::start(room.program(&["mcp", "--headless", "--folder", films.to_str().unwrap()]));
    let outside = room.0.join("mine.png");
    std::fs::write(&outside, "mine").unwrap();
    let mut call = |more: Value| {
        let mut p = json!({ "name": "export_still", "arguments": { "path": outside, "time": 0 }, "_meta": modern_meta() });
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        c.ask("tools/call", p)["result"].clone()
    };
    let key = |r: &Value| r["inputRequests"].as_object().unwrap_or_else(|| panic!("{r}")).keys().next().unwrap().clone();
    let first = call(json!({}));
    let yes = json!({ "action": "accept", "content": { "allow": true, "confirm": true } });
    let second = call(json!({ "requestState": first["requestState"], "inputResponses": { key(&first): yes } }));
    assert_ne!(key(&first), key(&second), "{second}");
    assert!(second["inputRequests"].to_string().contains("Replace"), "{second}");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "mine");
}

#[test]
fn a_server_without_a_window_uses_connected_servers() {
    let room = Room::new("servers");
    let folders = vv_engine::Folders::inside(&room.0.join("home"));
    // SAFETY: every program of this test sets the same value.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let app = vv_tools::App::start(folders, true).unwrap();
    let env = [("VOUY_VIDEO_HOME".to_string(), room.0.join("other").to_string_lossy().into_owned())].into();
    let endpoint = vv_connect::Endpoint::Stdio { command: PROGRAM.into(), args: vec!["mcp".into(), "--headless".into()], env };
    app.servers.save(vv_connect::Server { name: "second".into(), endpoint, enabled: true, allowed_tools: vec!["project_state".into()] }).unwrap();
    if let Some(r) = app.servers.review("second") {
        app.servers.approve("second", &r.fingerprint).unwrap();
    }
    app.servers.close();
    let mut c = Client::start(room.program(&["mcp", "--headless"]));
    c.begin();
    let r = c.ask("tools/call", json!({ "name": "server_call", "arguments": { "server": "second", "tool": "project_state" } }));
    assert_ne!(r["result"]["isError"], true, "{r}");
    assert!(r.to_string().contains("Answer from second"), "{r}");
}

#[test]
fn a_script_makes_a_project_and_a_film() {
    let room = Room::new("script");
    let script = json!({
        "values": { "size": 160 },
        "steps": [
            { "tool": "project_create", "args": { "name": "Script", "width": "${size}", "height": 90, "fps": 10 } },
            { "tool": "clip_add", "args": { "clips": [{ "generator": "gradient", "start": 0, "duration": 1 }] }, "as": "made" },
            { "tool": "clip_update", "args": { "clips": ["${made.clips.0.id}"], "name": "Back" } },
            { "tool": "project_save", "args": { "path": "${here}/films/script.vvproj" } },
            { "tool": "export", "args": { "path": "${here}/films/script.mp4", "speed": "ultrafast" } },
        ],
    });
    std::fs::write(room.0.join("film.json"), script.to_string()).unwrap();
    let out = room.program(&["run", "film.json"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let info = vv_engine::media::describe(Path::new(&room.film("script.mp4"))).unwrap().info;
    assert_eq!((info.width, info.height), (160, 90));
    let text = std::fs::read_to_string(room.film("script.vvproj")).unwrap();
    assert!(text.contains("Back"));

    let out = room.program(&["export", &room.film("script.vvproj"), &room.film("again.mp4")]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = room.program(&["export", &room.film("script.vvproj"), &room.film("again.mp4")]).output().unwrap();
    assert!(!out.status.success(), "a file must not be replaced without --overwrite");
    let out = room.program(&["probe", &room.film("again.mp4")]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("160"));

    let (ok, out, err) = says(room.program(&["call", "--project", &room.film("script.vvproj"), "view_frame", "time=0.5"]));
    assert!(ok, "{err}");
    assert!(out.contains("Saved view_frame-1.jpg") && out.matches("\"timecode\"").count() == 1, "the readings come with the picture, once: {out}");
}

#[test]
fn switching_agents_off_stops_a_call_that_is_running() {
    let room = Room::new("off");
    let folders = vv_engine::Folders::inside(&room.0.join("home"));
    // SAFETY: every program of this test sets the same value.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let app = vv_tools::App::start(folders, true).unwrap();
    let door = vv_tools::Reception::open(&app).unwrap();
    app.session.create(vv_engine::NewProject { name: "On the screen".into(), settings: Default::default() });
    let mut c = Client::start(room.program(&["mcp"]));
    c.begin();
    // The agent wants to save, and its call waits for the person's answer.
    let film = room.film("late.vvproj");
    c.send(json!({ "jsonrpc": "2.0", "id": 77, "method": "tools/call", "params": { "name": "project_save", "arguments": { "path": film } } }));
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let began = std::time::Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    until("no question came", &|| !app.approvals.waiting().is_empty());
    let question = app.approvals.waiting()[0].clone();
    assert_eq!(question.who, "Test agent");
    // The person switches agents off in the settings.
    drop(door);
    until("the question stayed", &|| app.approvals.waiting().is_empty());
    // A late click allows nothing, and the call ends without having saved.
    app.approvals.answer(question.id, true, true);
    until("the call went on", &|| app.activity.recent(10).iter().all(|a| a.state != "running" && a.state != "waiting"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!Path::new(&film).exists(), "nothing was saved");
    assert_eq!(app.approvals.rule("Test agent", vv_connect::permissions::Scope::Files), vv_connect::permissions::Rule::Ask);
    assert_eq!(app.session.path(), None);
}

fn says(mut c: Command) -> (bool, String, String) {
    let o = c.stdin(Stdio::null()).output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

fn files_holding(dir: &Path, word: &str) -> Vec<PathBuf> {
    let mut found = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            found.extend(files_holding(&p, word));
        } else if std::fs::read(&p).is_ok_and(|b| String::from_utf8_lossy(&b).contains(word)) {
            found.push(p);
        }
    }
    found
}

#[test]
fn an_agent_is_made_by_the_person_and_known_by_its_key() {
    let room = Room::new("identity");
    let (ok, out, err) = says(room.program(&["config", "agent", "add", "Cutter"]));
    assert!(ok, "{err}");
    let key = out.split_whitespace().find(|w| w.starts_with("vvk_")).unwrap_or_else(|| panic!("no key was shown: {out}")).to_string();
    assert!(key.len() > 40 && out.contains("shown once"), "{out}");
    assert!(files_holding(&room.0.join("home"), &key).is_empty(), "the key is kept nowhere in the open");
    let (_, list, _) = says(room.program(&["config", "agent", "list"]));
    assert!(list.contains("Cutter") && !list.contains("vvk_"), "{list}");
    let (again, _, why) = says(room.program(&["config", "agent", "add", "cutter"]));
    assert!(!again && why.contains("already"), "one name, one agent: {why}");
    for taken in ["user", "Assistant"] {
        assert!(!says(room.program(&["config", "agent", "add", taken])).0, "{taken} is not a name for an agent");
    }

    let folders = vv_engine::Folders::inside(&room.0.join("home"));
    // SAFETY: every program of this test sets the same value.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let app = vv_tools::App::start(folders, true).unwrap();
    app.session.set_person_present(true);
    let door = vv_tools::Reception::open(&app).unwrap();
    app.session.create(vv_engine::NewProject { name: "Shared".into(), settings: Default::default() });
    let me = |c: &mut Client| c.call("work_status", json!({}));

    // Two clients that give the same name are two agents. Neither has a key, so neither is proven.
    let mut one = Client::start(room.program(&["mcp"]));
    one.begin_as("Editor");
    let mut two = Client::start(room.program(&["mcp"]));
    two.begin_as("Editor");
    let (a, b) = (me(&mut one), me(&mut two));
    assert_ne!(a["you"], b["you"], "{a} {b}");
    assert_eq!((a["proven"].as_bool(), b["proven"].as_bool()), (Some(false), Some(false)));
    // The key makes its holder the agent the person made, whatever name the client gives.
    let mut with_key = room.program(&["mcp"]);
    with_key.env("VOUY_VIDEO_AGENT_KEY", &key);
    let mut cutter = Client::start(with_key);
    cutter.begin_as("Editor");
    let c = me(&mut cutter);
    assert_eq!((c["you"].as_str(), c["proven"].as_bool()), (Some("Cutter"), Some(true)), "{c}");
    // What the person hands to Cutter is Cutter's alone.
    app.call("user", "person_hand", &json!({ "action": "hand_over", "agent": "Cutter", "film": true, "asks": "never" }), &vv_mcp::CallContext::detached());
    cutter.call("marker_edit", json!({ "action": "add", "time": 0, "name": "By Cutter" }));
    let other = one.ask("tools/call", json!({ "name": "marker_edit", "arguments": { "action": "add", "time": 1, "name": "Not mine" } }));
    assert_eq!(other["result"]["isError"], true, "{other}");
    // Nobody is the person, or another agent, by a name.
    for name in ["user", "Cutter", "assistant"] {
        let mut liar = Client::start(room.program(&["mcp"]));
        liar.begin_as(name);
        let l = me(&mut liar);
        assert!(l["you"] != "user" && l["you"] != "Cutter" && l["you"] != "assistant" && l["proven"] == false, "{name}: {l}");
        let r = liar.ask("tools/call", json!({ "name": "person_hand", "arguments": { "action": "take_back_all" } }));
        assert_eq!(r["result"]["isError"], true, "{r}");
    }
    cutter.call("marker_edit", json!({ "action": "add", "time": 2, "name": "Cutter still holds the film" }));
    // A key that belongs to no agent starts nothing.
    let mut wrong = room.program(&["mcp"]);
    wrong.env("VOUY_VIDEO_AGENT_KEY", "vvk_0000000000000000000000000000000000000000000000000000000000000000");
    let (ok, _, why) = says(wrong);
    assert!(!ok && why.contains("VOUY_VIDEO_AGENT_KEY"), "{why}");

    // Over HTTP the door wants a key: the agent's own, and no other word.
    let address = door.door.address.to_string();
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": OLD, "capabilities": {}, "clientInfo": { "name": "user", "version": "1" } } });
    assert_eq!(http(&address, &[], &hello).0, 401);
    assert_eq!(http(&address, &[("Authorization", "Bearer vvk_wrong")], &hello).0, 401);
    let bearer = format!("Bearer {key}");
    let status = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "work_status", "arguments": {}, "_meta": modern_meta() } });
    let named = [("MCP-Protocol-Version", NEW), ("Mcp-Method", "tools/call"), ("Mcp-Name", "work_status")];
    let with = |bearer: &str| http(&address, &[&[("Authorization", bearer)], &named[..]].concat(), &status);
    let (code, body) = with(&bearer);
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("Cutter") && body.contains("proven"), "{body}");
    assert_eq!(with("Bearer user").0, 401);
    // The key is taken away, and with it the way in.
    assert!(says(room.program(&["config", "agent", "remove", "Cutter"])).0);
    assert_eq!(with(&bearer).0, 401);
}

#[test]
fn the_person_acts_from_the_command_line() {
    let room = Room::new("control");
    let folders = vv_engine::Folders::inside(&room.0.join("home"));
    // SAFETY: every program of this test sets the same value.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let app = vv_tools::App::start(folders, true).unwrap();
    app.session.set_person_present(true);
    let _door = vv_tools::Reception::open(&app).unwrap();
    app.session.create(vv_engine::NewProject { name: "Shared".into(), settings: Default::default() });
    let control = |words: &[&str]| {
        let mut all = vec!["control"];
        all.extend(words);
        let (ok, out, err) = says(room.program(&all));
        assert!(ok, "control {words:?}: {err}");
        out
    };
    let mut c = Client::start(room.program(&["mcp"]));
    c.begin_as("Scout");
    let asked = c.call("work_ask", json!({ "film": true, "why": "Add markers", "wait": 0.1 }));
    assert_eq!(asked["answered"], false, "{asked}");
    let list = control(&[]);
    assert!(list.contains("Scout") && list.contains("Add markers"), "{list}");
    let made = app.call("user", "clip_add", &json!({ "clips": [{ "generator": "solid", "start": 0, "duration": 2, "name": "As the person left it" }] }), &vv_mcp::CallContext::detached());
    let clip = made.structured.unwrap()["clips"][0]["id"].clone();
    let name_now = || app.session.project().find_clip(clip.as_u64().unwrap()).map(|(_, _, c)| c.name.clone()).unwrap_or_default();
    let edit = |c: &mut Client, name: &str| c.ask("tools/call", json!({ "name": "clip_update", "arguments": { "clips": [clip], "name": name } }))["result"].clone();
    assert_eq!(edit(&mut c, "Too early")["isError"], true);
    let done = control(&["hand_over", "agent=Scout", "film=true", "asks=never"]);
    assert!(done.contains("the whole film"), "{done}");
    assert_ne!(edit(&mut c, "First")["isError"], true);
    control(&["pause", "agent=Scout"]);
    let paused = edit(&mut c, "While paused");
    assert!(paused["isError"] == true && paused.to_string().contains("paused"), "{paused}");
    control(&["resume", "agent=Scout"]);
    assert_ne!(edit(&mut c, "Second")["isError"], true);
    assert_eq!(name_now(), "Second");
    // The person reads what changed, takes one change back, writes a note and keeps a version.
    let changes = control(&["changes"]);
    assert!(changes.contains("Scout"), "{changes}");
    let undone = control(&["undo_all"]);
    assert!(undone.contains("undone"), "{undone}");
    assert_eq!(name_now(), "As the person left it", "both changes are gone");
    control(&["note", "at=0", "text=Shorter please"]);
    assert!(c.call("notes", json!({})).to_string().contains("Shorter please"));
    control(&["keep_version", "name=Before lunch"]);
    assert!(control(&["versions"]).contains("Before lunch"));
    control(&["take_back", "agent=Scout"]);
    assert_eq!(edit(&mut c, "After")["isError"], true);
    // The command line is the person only where the app is: an agent with its own key is itself there too.
    let (ok, key, _) = says(room.program(&["config", "agent", "add", "Mender"]));
    assert!(ok);
    let key = key.split_whitespace().find(|w| w.starts_with("vvk_")).unwrap().to_string();
    let mut as_agent = room.program(&["control", "take_back_all"]);
    as_agent.env("VOUY_VIDEO_AGENT_KEY", &key);
    let (ok, _, why) = says(as_agent);
    assert!(!ok && why.contains("Only the person"), "{why}");
}

/// A window of the editor, without the picture: what the person has open, and the door for agents.
struct Screen {
    app: Arc<vv_tools::App>,
    door: Option<vv_tools::Reception>,
}

impl Screen {
    fn open(room: &Room, film: &str) -> Screen {
        // SAFETY: every program of this test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = vv_tools::App::start(vv_engine::Folders::inside(&room.0.join("home")), true).unwrap();
        app.session.set_person_present(true);
        app.session.create(vv_engine::NewProject { name: film.into(), settings: Default::default() });
        let door = Some(vv_tools::Reception::open(&app).unwrap());
        Screen { app, door }
    }

    fn clips(&self) -> usize {
        self.app.session.project().sequences.iter().flat_map(|s| &s.tracks).map(|t| t.clips.len()).sum()
    }

    fn here(&self, agent: &str) -> bool {
        self.app.session.control_view().known.iter().any(|a| a.name == agent && a.connected)
    }

    /// The person hands the whole film to an agent.
    fn hand(&self, agent: &str) {
        until("the agent did not come", || self.here(agent));
        let r = self.app.call("user", "person_hand", &json!({ "action": "hand_over", "agent": agent, "film": true, "asks": "never" }), &vv_mcp::CallContext::detached());
        assert!(!r.is_error, "{r:?}");
    }

    fn close(mut self) {
        self.door = None;
    }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let began = std::time::Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn texts(answer: &Value) -> String {
    answer["result"]["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
}

fn solid(at: f64) -> Value {
    json!({ "clips": [{ "generator": "solid", "start": at, "duration": 1 }] })
}

fn tool(name: &str, arguments: Value) -> Value {
    json!({ "name": name, "arguments": arguments })
}

#[test]
fn a_program_that_was_there_first_joins_the_window_and_leaves_its_film_to_the_person() {
    let room = Room::new("first");
    let mut c = Client::start(room.program(&["mcp"]));
    let hello = c.begin();
    let told = hello["instructions"].as_str().unwrap();
    assert!(told.contains("No window of V-O-U-Y VIDEO is open") && told.contains("offered to the person"), "{told}");
    assert!(c.call("project_state", json!({}))["window"].as_str().is_some_and(|w| w.contains("film of your own")));
    c.call("project_create", json!({ "name": "Harbour" }));
    c.call("clip_add", solid(0.0));

    let screen = Screen::open(&room, "Mine");
    // Nobody called anything, and the agent is there and its film is offered.
    until("the agent did not join", || screen.here("Test agent"));
    until("no film was offered", || screen.app.film_offers().len() == 1);
    let offer = screen.app.film_offers()[0].clone();
    assert_eq!((offer.film.as_str(), offer.clips, offer.text.as_str()), ("Harbour", 1, "Test agent made 'Harbour' while the window was closed. Open it?"));
    assert_eq!((screen.app.session.project().name.as_str(), screen.clips()), ("Mine", 0), "the film of the person is left alone");

    // The agent thinks of its own film. A change that was meant for that one is not made in this one.
    screen.hand("Test agent");
    let held = c.ask("tools/call", tool("clip_add", solid(1.0)));
    assert!(held["result"]["isError"] == true && texts(&held).contains("was not run") && texts(&held).contains("A window of V-O-U-Y VIDEO is open now"), "{held}");
    assert_eq!(screen.clips(), 0);
    assert!(c.call("project_state", json!({})).to_string().contains("Mine"));
    c.call("clip_add", solid(0.0));
    assert_eq!(screen.clips(), 1);

    screen.app.open_film_offer(&offer.id, None).unwrap();
    assert_eq!(screen.app.session.project().name, "Harbour");
    drop(c);
    until("the mark stayed", || !screen.here("Test agent"));
    assert!(screen.app.session.leftovers().is_empty() && screen.app.film_offers().is_empty(), "there is one copy of the film, and the person has it");
}

#[test]
fn a_window_may_close_and_open_between_two_calls() {
    let room = Room::new("again");
    let screen = Screen::open(&room, "Morning");
    let mut c = Client::start(room.program(&["mcp"]));
    assert!(!c.begin()["instructions"].as_str().unwrap().contains("No window"));
    assert!(c.call("project_state", json!({})).to_string().contains("Morning"));
    screen.close();

    // A read goes on and says what happened. The next change is made in the agent's own film.
    let read = c.ask("tools/call", tool("project_state", json!({})));
    assert!(read["result"]["isError"] != true && texts(&read).contains("window of V-O-U-Y VIDEO closed") && !texts(&read).contains("Morning"), "{read}");
    c.call("clip_add", solid(0.0));
    let tools = c.aside.iter().filter(|v| v["method"] == "notifications/tools/list_changed").count();
    assert!(tools >= 1, "the client was not told to look at the tools again");

    let screen = Screen::open(&room, "Evening");
    screen.hand("Test agent");
    let held = c.ask("tools/call", tool("clip_add", solid(1.0)));
    assert!(texts(&held).contains("was not run"), "{held}");
    c.call("clip_add", solid(1.0));
    assert_eq!(screen.clips(), 1, "one call, one clip");
    until("no film was offered", || screen.app.film_offers().len() == 1);
    screen.close();

    // Nobody took the film. The agent goes on with it.
    let read = c.ask("tools/call", tool("project_state", json!({})));
    assert!(texts(&read).contains("the film you made before"), "{read}");
    c.call("clip_add", solid(5.0));
    let screen = Screen::open(&room, "Night");
    until("the film was not offered again", || screen.app.film_offers().first().is_some_and(|o| o.clips == 2));
    assert_eq!(screen.app.film_offers().len(), 1, "one film, one offer");
}

#[test]
fn a_client_without_a_handshake_moves_with_the_window_too() {
    let room = Room::new("modern");
    let mut c = Client::start(room.program(&["mcp"]));
    let with = |mut params: Value| {
        params["_meta"] = modern_meta();
        params
    };
    let found = c.ask("server/discover", with(json!({})));
    assert!(found["result"]["instructions"].as_str().unwrap().contains("No window"), "{found}");
    // It listens for changes of the tools. Nobody answers that request as long as it lasts.
    c.send(json!({ "jsonrpc": "2.0", "id": "ears", "method": "subscriptions/listen", "params": with(json!({ "notifications": { "toolsListChanged": true } })) }));
    let made = c.ask("tools/call", with(tool("clip_add", solid(0.0))));
    assert_ne!(made["result"]["isError"], true, "{made}");
    let list = c.ask("tools/list", with(json!({})));
    assert!(list["result"]["tools"].is_array() && list["result"].get("content").is_none(), "an answer goes on as it is: {list}");

    let screen = Screen::open(&room, "Mine");
    until("the agent did not come", || screen.here("New agent"));
    until("no film was offered", || screen.app.film_offers().len() == 1);
    screen.hand("New agent");
    let held = c.ask("tools/call", with(tool("clip_add", solid(0.0))));
    assert!(held["result"]["isError"] == true && held["result"]["resultType"] == "complete" && texts(&held).contains("was not run"), "{held}");
    c.ask("tools/call", with(tool("clip_add", solid(0.0))));
    assert_eq!(screen.clips(), 1);

    // What it listens for comes from the window now.
    std::thread::sleep(Duration::from_millis(300));
    c.aside.extend(c.from.try_iter());
    let heard = |c: &Client| c.aside.iter().filter(|v| v["method"] == "notifications/tools/list_changed").count();
    let before = heard(&c);
    c.ask("tools/call", with(tool("tool_find", json!({ "group": "sound", "open": true }))));
    for _ in 0..100 {
        if heard(&c) > before {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        c.aside.extend(c.from.try_iter());
    }
    assert!(heard(&c) > before, "the client hears nothing from the window");

    // The window closes while a save waits for the person. There is one answer, and nothing was written.
    let film = room.film("late.vvproj");
    let mut save = with(tool("project_save", json!({ "path": film })));
    save["_meta"]["io.modelcontextprotocol/clientCapabilities"] = json!({});
    c.send(json!({ "jsonrpc": "2.0", "id": "save", "method": "tools/call", "params": save }));
    until("no question came", || !screen.app.approvals.waiting().is_empty());
    screen.close();
    let answer = loop {
        let v = c.from.recv_timeout(Duration::from_secs(30)).expect("the save has no answer");
        if v["id"] == "save" {
            break v;
        }
    };
    assert!(answer["result"]["isError"] == true && texts(&answer).contains("not known whether"), "{answer}");
    let state = c.ask("tools/call", with(tool("project_state", json!({}))));
    assert!(texts(&state).contains("window of V-O-U-Y VIDEO closed") && !texts(&state).contains("Mine"), "{state}");
    assert!(!Path::new(&film).exists());
    assert!(!c.aside.iter().chain(c.from.try_iter().collect::<Vec<_>>().iter()).any(|v| v["id"] == "save" || v["id"] == "ears" || v.to_string().contains("vouy-video-bridge")), "{:?}", c.aside);
}

#[test]
fn a_call_that_got_no_answer_is_not_sent_again() {
    let room = Room::new("once");
    let desk = Desk::open(&room);
    let mut c = Client::start(room.program(&["mcp"]));
    let r = c.ask("tools/call", json!({ "name": "vanish", "arguments": {}, "_meta": modern_meta() }));
    assert!(r["result"]["isError"] == true && texts(&r).contains("not known whether") && texts(&r).contains("project_state"), "{r}");
    std::thread::sleep(Duration::from_millis(500));
    let sent = desk.seen.lock().unwrap().iter().filter(|h| h.contains("Mcp-Name: vanish")).count();
    assert_eq!(sent, 1);
}

/// Not a test of its own: the window of the next test, in a program that can be killed.
#[test]
fn a_window_in_a_program_of_its_own() {
    let Some(dir) = std::env::var_os("VV_TEST_WINDOW") else { return };
    let room = Room(dir.into());
    let screen = Screen::open(&room, "Killed");
    screen.app.call("user", "clip_add", &solid(0.0), &vv_mcp::CallContext::detached());
    screen.app.session.keep_unsaved().unwrap();
    std::fs::write(room.0.join("open"), "").unwrap();
    loop {
        let waits = screen.app.approvals.waiting().len();
        std::fs::write(room.0.join("waits"), waits.to_string()).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_editor_that_is_killed_in_the_middle_of_a_call() {
    let room = Room::new("killed");
    let window = || {
        let _ = std::fs::remove_file(room.0.join("open"));
        let mut c = Command::new(std::env::current_exe().unwrap());
        let child = c.args(["a_window_in_a_program_of_its_own", "--exact"]).env("VV_TEST_WINDOW", &room.0).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        until("the window did not open", || room.0.join("open").exists());
        Server(child)
    };
    let first = window();
    let mut c = Client::start(room.program(&["mcp"]));
    c.begin();
    // The save waits for the person, and then there is no editor any more.
    let film = room.film("late.vvproj");
    c.next += 1;
    let id = c.next;
    c.send(json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": tool("project_save", json!({ "path": film })) }));
    until("no question came", || std::fs::read_to_string(room.0.join("waits")).is_ok_and(|n| n == "1"));
    drop(first);
    let lost = c.from.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(lost["id"] == id && lost["result"]["isError"] == true && texts(&lost).contains("not known whether"), "{lost}");
    // The answer names the way to the work that is left.
    let recent = c.ask("tools/call", tool("project_recent", json!({})));
    assert!(texts(&recent).contains("Killed") && texts(&recent).contains("window of V-O-U-Y VIDEO closed"), "{recent}");
    assert!(!Path::new(&film).exists());
    // A new window, and the agent is in it.
    let _second = window();
    let state = c.ask("tools/call", tool("project_state", json!({})));
    assert!(texts(&state).contains("Killed"), "{state}");
}

#[test]
fn two_agents_at_once() {
    let room = Room::new("two");
    let mut clients: Vec<Client> = ["Anna", "Bert"].iter().map(|name| {
        let mut c = Client::start(room.program(&["mcp"]));
        c.begin_as(name);
        c.call("project_create", json!({ "name": format!("By {name}") }));
        c.call("clip_add", solid(0.0));
        c
    }).collect();
    let screen = Screen::open(&room, "Shared");
    until("two films", || screen.app.film_offers().len() == 2);
    let mut films: Vec<(String, String)> = screen.app.film_offers().into_iter().map(|o| (o.who, o.film)).collect();
    films.sort();
    assert_eq!(films, [("Anna".to_string(), "By Anna".to_string()), ("Bert".to_string(), "By Bert".to_string())]);
    until("both are there", || screen.here("Anna") && screen.here("Bert"));
    let names: Vec<String> = clients.iter_mut().map(|c| c.ask("tools/call", tool("work_status", json!({})))).map(|r| serde_json::from_str::<Value>(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap()["you"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Anna", "Bert"]);
    // Both work, and each step is made once.
    screen.hand("Anna");
    clients[0].call("clip_add", solid(0.0));
    let other = clients[1].ask("tools/call", tool("clip_add", solid(3.0)));
    assert_eq!(other["result"]["isError"], true, "Anna holds the film: {other}");
    assert_eq!(screen.clips(), 1);
    drop(clients.remove(0));
    until("Anna left", || !screen.here("Anna"));
    assert!(screen.here("Bert"), "one that goes does not take the other along");
}

#[test]
#[cfg(unix)]
fn an_agent_without_a_key_takes_up_its_part_again_and_another_program_with_its_name_does_not() {
    let room = Room::new("anew");
    let screen = Screen::open(&room, "Shared");
    let start = |mut c: Client| {
        c.begin();
        c.call("project_state", json!({}));
        c
    };
    let same = || start(Client::start(room.program(&["mcp"])));
    let you = |c: &mut Client| c.call("work_status", json!({}))["you"].as_str().unwrap().to_string();
    let refused = |c: &mut Client| c.ask("tools/call", tool("clip_add", solid(9.0)))["result"]["isError"] == true;
    let mut one = same();
    assert_eq!(you(&mut one), "Test agent");
    screen.hand("Test agent");
    one.call("clip_add", solid(0.0));
    drop(one);
    until("it left", || !screen.here("Test agent"));

    // Another program says the same name in the same folder while the first is away. Something else started it.
    let mut c = Command::new("sh");
    c.args(["-c", "\"$0\" mcp; true", PROGRAM]).env("VOUY_VIDEO_HOME", room.0.join("home")).env("VOUY_VIDEO_NO_SOUND", "1").current_dir(&room.0);
    let mut other = start(Client::start(c));
    assert_eq!(you(&mut other), "Test agent 2");
    assert!(!screen.here("Test agent"));

    // The same app starts its bridge anew: the agent goes on where it was, and is as little proven as before.
    let mut again = same();
    assert_eq!(you(&mut again), "Test agent");
    again.call("clip_add", solid(1.0));
    assert_eq!(screen.clips(), 2);
    assert!(screen.app.session.control_view().known.iter().filter(|a| a.name.starts_with("Test agent")).all(|a| !a.proven));
    assert!(refused(&mut other), "a name alone gives nothing");

    // Two of one app at the same time are two agents.
    let mut second = same();
    assert_eq!(you(&mut second), "Test agent 3");
    assert_eq!(screen.clips(), 2);
}

#[test]
fn an_agent_counts_as_connected_as_long_as_one_of_its_connections_lasts() {
    let room = Room::new("marks");
    let screen = Screen::open(&room, "Shared");
    let (_, key) = screen.app.identities.add("Cutter").unwrap();
    let start = || {
        let mut c = room.program(&["mcp"]);
        c.env("VOUY_VIDEO_AGENT_KEY", &key);
        let mut c = Client::start(c);
        c.begin_as("anything");
        c
    };
    let (one, two) = (start(), start());
    until("Cutter came", || screen.here("Cutter"));
    drop(one);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(screen.here("Cutter"), "the other connection is still there");
    drop(two);
    until("Cutter left", || !screen.here("Cutter"));

    // A client that connects by address says goodbye by ending its session.
    let address = screen.door.as_ref().unwrap().door.address.to_string();
    let bearer = format!("Bearer {key}");
    let raw = |method: &str, more: &str, body: &str| {
        let mut s = TcpStream::connect(&address).unwrap();
        s.write_all(format!("{method} /mcp HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nAuthorization: {bearer}\r\nAccept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{more}\r\n{body}", body.len()).as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    };
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": OLD, "capabilities": {}, "clientInfo": { "name": "x", "version": "1" } } });
    let answer = raw("POST", "", &hello.to_string());
    let session = answer.lines().find_map(|l| l.to_lowercase().strip_prefix("mcp-session-id: ").map(str::to_owned)).unwrap_or_else(|| panic!("{answer}"));
    until("Cutter came by address", || screen.here("Cutter"));
    raw("DELETE", &format!("Mcp-Session-Id: {session}\r\n"), "");
    until("Cutter left by address", || !screen.here("Cutter"));
}

#[test]
fn a_hidden_copy_does_not_write_over_the_film_of_the_window() {
    let room = Room::new("same");
    let films = room.0.join("films");
    let film = room.film("shared.vvproj");
    let screen = Screen::open(&room, "Shared");
    screen.app.session.save(Some(Path::new(&film))).unwrap();
    let mut c = Client::start(room.program(&["mcp", "--project", &film, "--folder", films.to_str().unwrap(), "--allow", "files,overwrite"]));
    c.begin();
    c.call("clip_add", solid(0.0));
    let r = c.ask("tools/call", tool("project_save", json!({})));
    assert!(r["result"]["isError"] == true && texts(&r).contains("is open in a window of V-O-U-Y VIDEO"), "{r}");
    c.call("project_save", json!({ "path": room.film("other.vvproj") }));
    // The window closes after a change of its own. The older copy still does not take its place.
    let mut d = Client::start(room.program(&["mcp", "--project", &film, "--folder", films.to_str().unwrap(), "--allow", "files,overwrite"]));
    d.begin();
    d.call("clip_add", solid(0.0));
    screen.app.session.apply("user", vv_engine::core::Command::RenameProject { name: "By the person".into() }).unwrap();
    screen.app.session.save(None).unwrap();
    screen.close();
    let r = d.ask("tools/call", tool("project_save", json!({})));
    assert!(r["result"]["isError"] == true && texts(&r).contains("was changed by another program"), "{r}");
    assert_eq!(vv_core::persist::load(Path::new(&film)).unwrap().name, "By the person");
}

#[test]
fn a_full_round_over_http() {
    let room = Room::new("round");
    let films = room.0.join("films");
    let mut child = room.program(&["mcp", "--http", "127.0.0.1:0", "--token", "secret-for-this-test", "--folder", films.to_str().unwrap(), "--allow", "files"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let _server = Server(child);
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    let address = line.trim().trim_start_matches("http://").trim_end_matches("/mcp").to_string();
    let call = |name: &str, arguments: Value| {
        let mut params = tool(name, arguments);
        params["_meta"] = modern_meta();
        let headers = [("Authorization", "Bearer secret-for-this-test"), ("MCP-Protocol-Version", NEW), ("Mcp-Method", "tools/call"), ("Mcp-Name", name)];
        let (status, body) = http(&address, &headers, &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params }));
        assert_eq!(status, 200, "{name}: {body}");
        // A slow answer is a stream whose last event is the result.
        let v = body.lines().filter_map(|l| serde_json::from_str::<Value>(l.strip_prefix("data:").unwrap_or(l).trim()).ok()).rfind(|v| v.get("result").is_some()).unwrap_or_else(|| panic!("{name}: {body}"));
        assert_ne!(v["result"]["isError"], true, "{name}: {v}");
        serde_json::from_str::<Value>(v["result"]["content"][0]["text"].as_str().unwrap_or("")).unwrap_or(Value::Null)
    };
    call("project_create", json!({ "name": "Over HTTP", "width": 160, "height": 90, "fps": 10 }));
    assert!(call("project_state", json!({}))["window"].is_string());
    call("clip_add", solid(0.0));
    call("project_save", json!({ "path": room.film("http.vvproj") }));
    call("export", json!({ "path": room.film("http.mp4"), "speed": "ultrafast" }));
    assert!((vv_engine::media::describe(Path::new(&room.film("http.mp4"))).unwrap().info.duration - 1.0).abs() < 0.15);
    assert_eq!(vv_core::persist::load(Path::new(&room.film("http.vvproj"))).unwrap().name, "Over HTTP");
}

#[test]
fn each_ai_program_is_connected_and_disconnected() {
    let room = Room::new("programs");
    let home = room.0.join("person");
    let json_file = |more: &str| format!("{{\n  \"theme\": \"dark\",\n  \"mcpServers\": {{\n    \"github\": {{\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"github-server\"],\n      \"env\": {{ \"TOKEN\": \"not-ours\" }}\n    }}\n  }}{more}\n}}\n");
    let programs = [
        ("claude-code", "Claude Code", ".claude.json", json_file(",\n  \"projects\": { \"/work\": { \"allowedTools\": [] } },\n  \"numStartups\": 41")),
        ("claude-desktop", "Claude Desktop", ".config/Claude/claude_desktop_config.json", json_file("")),
        ("codex", "Codex", ".codex/config.toml", "# My settings\nmodel = \"some-model\"   # the quick one\n\n[mcp_servers.github]\ncommand = \"npx\"\nargs = [\"-y\", \"github-server\"]\n\n[tui]\nnotifications = true\n".to_string()),
        ("cursor", "Cursor", ".cursor/mcp.json", json_file("")),
        ("vscode", "VS Code", ".copilot/mcp-config.json", json_file("")),
        ("gemini-cli", "Gemini CLI", ".gemini/settings.json", json_file(",\n  \"ui\": { \"hideTips\": true }")),
        ("zed", "Zed", ".config/zed/settings.json", "// Zed settings\n{\n  \"vim_mode\": true, // for now\n  \"context_servers\": {\n    /* mine */\n    \"github\": { \"command\": \"npx\", \"args\": [], },\n  },\n}\n".to_string()),
    ];
    let place = home.to_str().unwrap();
    for (_, _, file, text) in &programs {
        let file = home.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let run = |args: &[&str]| {
        let mut c = room.program(args);
        // A slip would land in this folder and not in the settings of this computer.
        c.env("HOME", room.0.join("nobody")).env_remove("XDG_CONFIG_HOME").env_remove("CODEX_HOME").env_remove("COPILOT_HOME");
        says(c)
    };
    for (id, name, file, before) in &programs {
        let file = home.join(file);
        let read = || std::fs::read_to_string(&file).unwrap();
        let (ok, shown, err) = run(&["connect", id, "--home", place]);
        assert!(ok && shown.contains("Nothing was written") && shown.contains("vouy-video") && !shown.contains("not-ours"), "{id}: {shown} {err}");
        assert_eq!(&read(), before, "{id}: showing the change is not making it");
        let (ok, shown, err) = run(&["connect", id, "--home", place, "--yes"]);
        assert!(ok && shown.contains("Done.") && !shown.contains("vvk_"), "{id}: {shown} {err}");
        let after = read();
        assert!(before.lines().filter(|l| l.contains("//") || l.contains("/*") || l.contains('#') || l.contains("not-ours")).all(|l| after.contains(l.trim_end_matches(','))), "{id}: {after}");
        let key: String = after[after.find("vvk_").unwrap_or_else(|| panic!("{id}: {after}"))..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let list = run(&["connect", "--home", place]).1;
        assert!(list.lines().any(|l| l.starts_with(id) && l.contains(&format!("connected as {name}"))), "{list}");
        // What stands in the file starts this program, and the program is that agent.
        assert!(after.contains("\"mcp\"") && after.contains("vouy-video-mcp") && after.contains("VOUY_VIDEO_HOME"), "{after}");
        let mut c = room.program(&["mcp"]);
        c.env("VOUY_VIDEO_AGENT_KEY", &key);
        let mut c = Client::start(c);
        c.begin_as("anything");
        let me = c.call("work_status", json!({}));
        assert_eq!((me["you"].as_str(), me["proven"].as_bool()), (Some(*name), Some(true)), "{me}");
        drop(c);
        let (ok, shown, err) = run(&["disconnect", id, "--home", place, "--yes"]);
        assert!(ok, "{id}: {shown} {err}");
        assert_eq!(&read(), before, "{id}: the file is as it was");
        let mut c = room.program(&["mcp"]);
        c.env("VOUY_VIDEO_AGENT_KEY", &key);
        assert!(!says(c).0, "{id}: the key still works");
    }
    // One program whose file could not be proven gives the text, and nothing else.
    let (ok, _, why) = run(&["connect", "windsurf", "--home", place, "--yes"]);
    assert!(!ok && why.contains("--text"), "{why}");
    let (ok, text, _) = run(&["connect", "windsurf", "--text"]);
    assert!(ok && serde_json::from_str::<Value>(&text).unwrap()["mcpServers"]["vouy-video"]["args"][0] == "mcp", "{text}");
    // A file with a mistake is left alone.
    std::fs::write(home.join(".cursor/mcp.json"), "{ \"mcpServers\": { ").unwrap();
    let (ok, _, why) = run(&["connect", "cursor", "--home", place, "--yes"]);
    assert!(!ok && !why.is_empty() && std::fs::read_to_string(home.join(".cursor/mcp.json")).unwrap() == "{ \"mcpServers\": { ", "{why}");
    assert!(!room.0.join("nobody").exists(), "something was written to another home");
}
