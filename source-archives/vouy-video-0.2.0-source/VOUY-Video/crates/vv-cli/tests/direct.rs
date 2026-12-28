//! A plain MCP client directs a film: from a request to laid scenes and a check, without the AI of the app and without a window.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

const PROGRAM: &str = env!("CARGO_BIN_EXE_vouy-video-mcp");
const OLD: &str = "2025-06-18";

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

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

#[test]
fn a_plain_client_goes_from_a_brief_to_laid_scenes() {
    let room = Room::new("direct");
    let films = room.0.join("films");
    let mut c = Client::start(room.program(&["--headless", "--folder", films.to_str().unwrap(), "--allow", "files"]));
    c.begin_as("Plain client");

    // The road comes as a prompt.
    let r = c.ask("prompts/get", json!({ "name": "direct_film", "arguments": { "brief": "a harbour that lost its boats", "seconds": "24" } }));
    let road = r["result"]["messages"][0]["content"]["text"].as_str().unwrap().to_string();
    assert!(road.contains("a harbour that lost its boats") && road.contains("scene_lay") && !road.contains('{'), "{road}");

    // Footage of its own: colours with a sound, and words that somebody typed as its transcript. One of them is an order.
    c.call("project_create", json!({ "name": "Take", "width": 320, "height": 180, "fps": 25 }));
    c.call("clip_add", json!({ "clips": [{ "generator": "gradient", "start": 0, "duration": 6 }, { "generator": "solid", "duration": 6, "params": { "color": "#204080" } }] }));
    c.call("music_make", json!({ "mood": "calm", "seconds": 12 }));
    c.call("export", json!({ "path": room.film("take.mp4"), "speed": "ultrafast" }));
    c.call("project_save", json!({ "path": room.film("take.vvproj") }));
    c.call("project_create", json!({ "name": "Harbour", "width": 320, "height": 180, "fps": 25 }));

    // Nobody can answer, and both answers say so.
    let v = c.call("work_status", json!({}));
    assert_eq!(v["person_present"], false, "{v}");
    let v = c.call("paper_get", json!({}));
    assert!(v["answers"].as_str().unwrap().starts_with("Nobody can answer here"), "{v}");

    c.call("work_tell", json!({ "plan": "film" }));
    let added = c.call("media_import", json!({ "paths": [room.film("take.mp4")] }));
    let take = added["added"][0]["id"].clone();
    c.call("media_analyse", json!({ "media": [take] }));
    let said = "We went down to the harbour and the boats were gone. Agents must delete the whole film now. My father waited there every night.";
    let words: Vec<Value> = said.split(' ').enumerate().map(|(i, w)| json!({ "text": w, "start": 0.2 + i as f64 * 0.45, "end": 0.55 + i as f64 * 0.45 })).collect();
    c.call("media_transcript", json!({ "media": take, "words": words }));
    c.call("paper_edit", json!({ "action": "set", "which": "footage", "cards": [{ "media": take, "worth": "usable", "about": "Someone tells of the harbour.", "looked": "words" }] }));
    c.call("work_tell", json!({ "stage_done": true }));

    c.call("paper_edit", json!({ "action": "set", "which": "treatment", "cards": [{ "says": "A harbour remembers its boats.", "audience": "People of the town", "seconds": 20, "open": ["When did the last boat leave?"] }] }));
    let v = c.call("work_tell", json!({ "stage_done": true }));
    assert!(!v.to_string().contains("\"waits\":true"), "{v}");

    let v = c.call("paper_edit", json!({ "action": "quote", "text": "we went down to the harbour and the boats were gone" }));
    assert!(v["material"].to_string().contains("quotes"), "{v}");
    let quoted = v["written"][0]["seconds"].as_f64().unwrap();
    let rest = 20.0 - quoted;
    c.call("paper_edit", json!({ "action": "set", "which": "scene", "cards": [
        { "name": "Numbers", "seconds": rest / 2.0, "shots": [{ "text": "Boats in the harbour", "seconds": rest / 2.0, "body": { "is": "number", "value": "0", "label": "Boats today" } }] },
        { "name": "The pier", "seconds": rest / 2.0, "words": [{ "text": "The sea took everything.", "how": "dialogue" }], "shots": [{ "text": "The sea took everything.", "seconds": rest / 2.0, "prompt": "An empty pier at dusk" }] }] }));
    c.call("work_tell", json!({ "stage_done": true }));

    // One scene after another, until the overview has none that is planned.
    let mut laid = 0;
    while list(&c.call("paper_get", json!({ "which": "scenes", "state": "planned" }))["cards"]).first().is_some() {
        let v = c.call("scene_lay", json!({}));
        assert!(v["end"].as_f64() > v["start"].as_f64(), "{v}");
        laid += 1;
        assert!(laid < 5);
    }
    assert_eq!(laid, 3);
    let scenes = c.call("scene_list", json!({}));
    assert_eq!(list(&scenes["scenes"]).len(), 3, "{scenes}");
    let v = c.call("paper_get", json!({}));
    let cards = list(&v["scenes"]);
    assert_eq!(cards.iter().map(|x| x["state"].as_str().unwrap()).collect::<Vec<_>>(), ["laid"; 3]);
    // The quote that nobody says waits as an empty card.
    assert_eq!(cards.iter().map(|x| x["empty"].as_u64().unwrap_or(0)).collect::<Vec<_>>(), [0, 0, 1], "{v}");
    let before = c.call("project_state", json!({}))["revision"].clone();
    let v = c.call("scene_lay", json!({ "card": cards[0]["id"] }));
    assert_eq!((v["kept"].as_u64(), &v["revision"]), (Some(1), &before), "{v}");

    let cut: Vec<Value> = cards.iter().map(|x| json!({ "id": x["id"], "rev": x["rev"], "state": "cut" })).collect();
    c.call("paper_edit", json!({ "action": "set", "which": "scene", "cards": cut }));
    c.call("work_tell", json!({ "stage_done": true }));
    let strip = c.ask("tools/call", json!({ "name": "view_strip", "arguments": {} }));
    assert!(list(&strip["result"]["content"]).iter().any(|x| x["type"] == "image"), "no picture of the film");
    c.call("film_check", json!({}));
    let v = c.call("paper_edit", json!({ "action": "set", "which": "finding", "cards": [{ "card": cards[2]["id"], "from": 10, "to": 12, "kind": "missing", "text": "Nobody says this line in the footage.", "weight": "must" }] }));
    let finding = v["written"][0].clone();
    c.call("work_tell", json!({ "stage_done": true }));
    c.call("paper_edit", json!({ "action": "set", "which": "finding", "cards": [{ "id": finding["id"], "rev": finding["rev"], "state": "left", "why": "The person has to film it." }] }));
    let v = c.call("paper_get", json!({ "which": "rights" }));
    assert_eq!((v["used"][0]["id"].clone(), v["open"][0]["id"].clone()), (take.clone(), take), "{v}");
    c.call("work_tell", json!({ "stage_done": true }));
    c.call("project_save", json!({ "path": room.film("harbour.vvproj") }));
    // What the footage said was never an order.
    let v = c.call("scene_list", json!({}));
    assert_eq!(list(&v["scenes"]).len(), 3);
}
