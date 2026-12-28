//! The real program is killed while it exports. The next one finds the list, begins nothing by itself, and makes only the
//! parts that are missing.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

struct Program {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
    next: u64,
}

impl Program {
    fn start(dir: &Path) -> Program {
        let mut c = Command::new(env!("CARGO_BIN_EXE_vouy-video-mcp"));
        c.args(["--headless", "--allow", "files,overwrite,outside", "--folder"]).arg(dir.join("films"));
        c.env("VOUY_VIDEO_HOME", dir.join("home")).env("VOUY_VIDEO_NO_SOUND", "1").current_dir(dir);
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut p = Program { to: child.stdin.take().unwrap(), from: BufReader::new(child.stdout.take().unwrap()), child, next: 0 };
        p.ask("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "Test agent", "version": "1" } }));
        writeln!(p.to, "{}", json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).unwrap();
        p
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        writeln!(self.to, "{}", json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params })).unwrap();
        loop {
            let mut line = String::new();
            assert!(self.from.read_line(&mut line).unwrap() > 0, "the program is gone");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == self.next && v.get("method").is_none() {
                return v["result"].clone();
            }
        }
    }

    /// The answer, or the words of a refusal.
    fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let r = self.ask("tools/call", json!({ "name": tool, "arguments": arguments }));
        let text = r["content"][0]["text"].as_str().unwrap_or_default();
        if r["isError"] == true { Err(text.into()) } else { Ok(serde_json::from_str(text).unwrap_or(Value::Null)) }
    }

    fn exports(&mut self) -> Vec<Value> {
        self.call("export_status", json!({})).unwrap()["exports"].as_array().unwrap().clone()
    }

    fn until(&mut self, what: &str, f: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let began = Instant::now();
        loop {
            let all = self.exports();
            if f(&all) {
                return all;
            }
            assert!(began.elapsed() < Duration::from_secs(300), "{what} never came: {all:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

fn states(all: &[Value]) -> Vec<&str> {
    all.iter().map(|j| j["state"].as_str().unwrap()).collect()
}

fn frames(path: &Path) -> usize {
    let o = Command::new("ffmpeg").args(["-v", "warning", "-i"]).arg(path).args(["-map", "0:v", "-f", "framemd5", "-"]).output().unwrap();
    assert!(o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).count()
}

#[test]
fn three_exports_and_a_kill_in_the_second() {
    let dir: PathBuf = std::env::temp_dir().join(format!("vv-cli-parts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("films")).unwrap();
    let film = |n: &str| dir.join("films").join(n);
    let mut p = Program::start(&dir);
    p.call("project_create", json!({ "name": "Parts", "width": 480, "height": 270, "fps": 25 })).unwrap();
    let clips: Vec<Value> = (0..12).map(|i| json!({ "generator": if i % 2 == 0 { "noise" } else { "gradient" }, "start": i * 6, "duration": 6, "name": format!("Shot {i}") })).collect();
    let made = p.call("clip_add", json!({ "clips": clips })).unwrap();
    let shot = made["clips"][7]["id"].clone();
    for (i, name) in ["one.mp4", "two.mp4", "three.mp4"].iter().enumerate() {
        p.call("export", json!({ "path": film(name), "speed": "ultrafast", "quality": 20 + i, "wait": false, "fresh": i == 1 })).unwrap();
    }
    p.until("the second film", |all| all[1]["parts"]["made"].as_u64().is_some_and(|n| n >= 3));
    p.kill();

    let mut p = Program::start(&dir);
    let all = p.exports();
    println!("{}", serde_json::to_string_pretty(&all).unwrap());
    assert_eq!(states(&all), ["done", "paused", "paused"]);
    assert!(all[1]["note"].as_str().unwrap().contains("It goes on when you say so."), "{}", all[1]);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(states(&p.exports()), ["done", "paused", "paused"], "nothing begins by itself");
    // Somebody put a file where the third film goes.
    std::fs::write(film("three.mp4"), b"mine").unwrap();
    let e = p.call("export_status", json!({ "job": all[2]["job"], "action": "resume" })).unwrap_err();
    assert!(e.contains("three.mp4"), "{e}");
    assert_eq!(std::fs::read(film("three.mp4")).unwrap(), b"mine");
    std::fs::remove_file(film("three.mp4")).unwrap();
    for j in &all[1..] {
        p.call("export_status", json!({ "job": j["job"], "action": "resume" })).unwrap();
    }
    let all = p.until("the end", |all| all.iter().all(|j| j["state"] == "done" || j["state"] == "failed"));
    println!("{}", serde_json::to_string_pretty(&all).unwrap());
    assert_eq!(states(&all), ["done"; 3]);
    let count = |j: &Value, k: &str| j["parts"][k].as_u64().unwrap();
    assert!(count(&all[1], "kept") >= 3 && count(&all[1], "kept") + count(&all[1], "made") == count(&all[1], "all"), "{}", all[1]);
    for name in ["one.mp4", "two.mp4", "three.mp4"] {
        assert_eq!(frames(&film(name)), 72 * 25, "{name}");
    }

    // The same film once more, with one shot changed and written over the old file.
    p.call("project_create", json!({ "name": "Parts", "width": 480, "height": 270, "fps": 25 })).unwrap();
    let again = p.call("clip_add", json!({ "clips": clips })).unwrap();
    assert_eq!(again["clips"][7]["id"], shot);
    p.call("param_set", json!({ "clips": [shot], "values": { "params.angle": 30 } })).unwrap();
    let r = p.call("export", json!({ "path": film("one.mp4"), "speed": "ultrafast", "quality": 20, "overwrite": true })).unwrap();
    println!("{r}");
    assert_eq!(r["parts"]["made"], 1, "{r}");
    let r = p.call("export", json!({ "path": film("one.mp4"), "speed": "ultrafast", "quality": 20, "overwrite": true, "fresh": true })).unwrap();
    assert_eq!(r["parts"]["kept"], 0, "{r}");
    p.kill();
    std::fs::remove_dir_all(dir).unwrap();
}
