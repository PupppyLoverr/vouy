//! A session over the MCP server as a client has it: through pipes, one line at a time.

mod common;

use std::io::{BufRead, BufReader, Write};

use base64::Engine;
use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::{export, file, mcp};

struct Client {
    to: Option<std::io::PipeWriter>,
    from: BufReader<std::io::PipeReader>,
    server: Option<std::thread::JoinHandle<()>>,
    id: u64,
}

impl Client {
    fn new(desk: &Desk) -> Self {
        let (their_input, to) = std::io::pipe().unwrap();
        let (from, their_output) = std::io::pipe().unwrap();
        let tools = desk.tools();
        let server = std::thread::spawn(move || mcp::serve(&tools, BufReader::new(their_input), their_output).unwrap());
        Self { to: Some(to), from: BufReader::new(from), server: Some(server), id: 0 }
    }

    fn write(&mut self, line: &str) {
        let to = self.to.as_mut().unwrap();
        to.write_all(line.as_bytes()).unwrap();
        to.write_all(b"\r\n").unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.write(&json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}).to_string());
        let answer = self.read();
        assert_eq!((&answer["jsonrpc"], &answer["id"]), (&json!("2.0"), &json!(self.id)));
        answer
    }

    fn call(&mut self, tool: &str, args: Value) -> Value {
        let answer = self.ask("tools/call", json!({"name": tool, "arguments": args}));
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].clone()
    }

    fn fine(&mut self, tool: &str, args: Value) -> Value {
        let result = self.call(tool, args);
        assert_eq!(result["isError"], false, "{result}");
        let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, result["structuredContent"]);
        text
    }

    fn refused(&mut self, tool: &str, args: Value) -> String {
        let result = self.call(tool, args);
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().into()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // The server ends with its input.
        drop(self.to.take());
        let ended = self.server.take().unwrap().join();
        assert!(std::thread::panicking() || ended.is_ok());
    }
}

#[test]
fn a_session_from_the_first_message_to_a_picture() {
    let desk = Desk::new("session");
    let mut c = Client::new(&desk);
    assert_eq!(c.ask("server/discover", json!({}))["error"]["code"], -32601);
    let hello = c.ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}));
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    c.write("{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}");
    assert_eq!(c.ask("ping", json!({}))["result"], json!({}));

    let listed = c.ask("tools/list", json!({}))["result"]["tools"].clone();
    let names: Vec<&str> = listed.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "design_create",
            "design_import",
            "design_read",
            "design_inspect",
            "design_add",
            "design_update",
            "design_arrange",
            "design_style",
            "design_component",
            "design_variables",
            "design_prototype",
            "design_motion",
            "design_find",
            "design_site",
            "design_guides",
            "design_pages",
            "design_batch",
            "design_undo",
            "design_export",
            "design_export_settings",
            "design_repeat",
            "design_colors",
            "design_arrows",
            "design_export_all",
            "design_diff",
            "design_guide",
            "design_write",
            "design_markup",
            "design_blocks",
            "design_review",
            "design_replicate",
            "design_system",
            "design_compare",
            "design_tokens",
            "design_propose"
        ]
    );
    assert!(listed.as_array().unwrap().iter().all(|t| t["inputSchema"]["type"] == "object" && t["inputSchema"].get("anyOf").is_none()));

    let file = desk.root().join("a.vouydesign");
    c.fine("design_create", json!({"file": file}));
    let steps = json!([
        {"op": "add", "kind": "frame", "as": "f", "w": 120, "h": 80, "fill": "#1E90FF"},
        {"op": "add", "kind": "text", "parent": "$f", "text": "Hi", "x": 10, "y": 10}
    ]);
    let done = c.fine("design_batch", json!({"file": file, "steps": steps}));
    assert_eq!(done["results"].as_array().unwrap().len(), 2);

    c.fine("design_export", json!({"file": file, "to": "a.png"}));
    let shown = c.call("design_export", json!({"file": file, "preview": true}));
    let doc = file::load(&file).unwrap().doc;
    let picture = export::export_png(&doc, doc.pages[0], 1.);
    assert_eq!(std::fs::read(desk.root().join("a.png")).unwrap(), picture);
    assert_eq!(shown["content"][1]["mimeType"], "image/png");
    let sent = base64::engine::general_purpose::STANDARD.decode(shown["content"][1]["data"].as_str().unwrap()).unwrap();
    assert_eq!(sent, picture);
}

#[test]
fn bad_messages_do_not_end_the_session() {
    let desk = Desk::new("bad");
    let mut c = Client::new(&desk);
    c.write("{\"id\": 1, oops");
    assert_eq!(c.read()["error"]["code"], -32700);
    c.write("\u{0}\u{1}");
    assert_eq!(c.read()["error"]["code"], -32700);
    c.write("[1, 2]");
    assert_eq!(c.read()["error"]["code"], -32600);
    c.write("");
    assert_eq!(c.ask("resources/list", json!({}))["error"]["code"], -32601);
    assert_eq!(c.ask("tools/call", json!({"name": "rm"}))["error"]["code"], -32602);
    assert!(c.refused("design_read", json!({})).contains("\"file\" is missing"));
    assert!(c.refused("design_read", json!({"file": "a.vouydesign", "path": "x"})).contains("\"path\" is not a known field"));
    assert!(c.refused("design_read", json!([1])).contains("must be an object"));
    assert_eq!(c.ask("ping", json!({}))["result"], json!({}));
}

#[test]
fn the_server_stays_in_its_folder_and_notices_changes() {
    let desk = Desk::new("scope");
    let outside = desk.dir.join("private.vouydesign");
    std::fs::write(&outside, file::encode(&vouy_design_core::Editor::blank("Private").doc).unwrap()).unwrap();
    let mut c = Client::new(&desk);
    let first = c.fine("design_create", json!({"file": "a.vouydesign"}))["revision"].clone();
    let escapes = [outside.to_str().unwrap().to_string(), "../private.vouydesign".into(), "x/../../private.vouydesign".into()];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, desk.root().join("link.vouydesign")).unwrap();
        std::os::unix::fs::symlink(&desk.dir, desk.root().join("up")).unwrap();
    }
    let links = if cfg!(unix) { vec!["link.vouydesign".to_string(), "up/private.vouydesign".into()] } else { Vec::new() };
    for path in escapes.iter().chain(&links) {
        c.refused("design_read", json!({"file": path}));
        c.refused("design_create", json!({"file": path}));
        c.refused("design_add", json!({"file": path, "kind": "frame"}));
        let picture = path.replace(".vouydesign", ".png");
        if picture != "link.png" {
            c.refused("design_export", json!({"file": "a.vouydesign", "to": picture}));
            c.refused("design_add", json!({"file": "a.vouydesign", "kind": "image", "source": picture}));
        }
    }
    assert_eq!(file::load(&outside).unwrap().doc.name, "Private");

    c.fine("design_add", json!({"file": "a.vouydesign", "kind": "frame", "expect_revision": first}));
    let steps = json!([{"op": "add", "kind": "frame"}]);
    assert!(c.refused("design_batch", json!({"file": "a.vouydesign", "steps": steps, "expect_revision": first})).contains("Read it again"));
    assert_eq!(c.fine("design_read", json!({"file": "a.vouydesign"}))["total"], 1);
}

#[test]
fn the_answers_say_what_looks_different() {
    let desk = Desk::new("notes");
    let mut c = Client::new(&desk);
    c.fine("design_create", json!({"file": "a.vouydesign"}));
    let said = |v: &Value| v["notes"].to_string();
    let geist = c.fine("design_add", json!({"file": "a.vouydesign", "kind": "text", "text": "Hi", "font_family": "Geist Mono"}));
    assert_eq!(geist["notes"], Value::Null);
    let odd = c.fine("design_add", json!({"file": "a.vouydesign", "kind": "text", "text": "Hi", "font_family": "No Such Font"}));
    assert!(said(&odd).contains("No Such Font"), "{odd}");
    for (tool, args) in [("design_read", json!({"file": "a.vouydesign"})), ("design_export", json!({"file": "a.vouydesign", "to": "a.png"}))] {
        let answer = c.fine(tool, args);
        assert!(said(&answer).contains("No Such Font") && !said(&answer).contains("Geist"), "{answer}");
    }
    let mask = r##"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><mask id="m"><rect width="9" height="9" fill="#fff"/><rect width="4" height="9" fill="#777"/></mask><rect width="9" height="9" mask="url(#m)"/></svg>"##;
    std::fs::write(desk.root().join("m.svg"), mask).unwrap();
    let svg = c.fine("design_add", json!({"file": "a.vouydesign", "kind": "svg", "source": "m.svg"}));
    assert!(said(&svg).contains("mask"), "{svg}");
}
