//! The connections of the built-in AI against the stand-in model. Nothing here leaves this computer.

#[path = "standin/mod.rs"]
mod standin;

use serde_json::{Value, json};
use standin::StandIn;
use std::path::PathBuf;
use std::sync::Arc;
use vv_connect::ai::{self, Abilities, Ask, Book, Connection, LinkOptions, Part, Prices, Protocol, Role, SignIn, State, Stop, Tool, Turn, Usage};
use vv_connect::credentials::Store;

/// A list of connections in a folder of its own, which goes with it.
struct Shelf(Book, PathBuf);

impl std::ops::Deref for Shelf {
    type Target = Book;

    fn deref(&self) -> &Book {
        &self.0
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn book(name: &str) -> Shelf {
    let dir = std::env::temp_dir().join(format!("vv-ai-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Shelf(Book::open(Arc::new(Store::open_with_key_file(dir.clone()))), dir)
}

fn connection(server: &StandIn, protocol: Protocol) -> Connection {
    let mut connection = Connection::new("Stand-in", protocol, server.address());
    connection.model = "standin".into();
    connection.abilities = Abilities { pictures: Some(true), tools: Some(true), context: Some(100_000), output: Some(4000) };
    connection
}

const PIXEL: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAMCAgICAgMCAgIDAwMDBAYEBAQEBAgGBgUGCQgKCgkICQkKDA8MCgsOCwkJDRENDg8QEBEQCgwSExIQEw8QEBD/yQALCAABAAEBAREA/8wABgAQEAX/2gAIAQEAAD8A0s8g/9k=";

fn tools() -> Vec<Tool> {
    vec![Tool { name: "clip.trim".into(), description: "Makes a clip shorter.".into(), schema: json!({"type": "object", "properties": {"clip": {"type": "string"}}}) }]
}

/// A talk in which the model asked for a frame and now has the picture as the result.
fn turns_with_a_picture() -> Vec<Turn> {
    let picture = Part::Picture { mime: "image/jpeg".into(), data: PIXEL.into(), width: 640, height: 360 };
    vec![
        Turn::user("Look at the first frame."),
        Turn { role: Role::Assistant, parts: vec![Part::text("I will look."), Part::Call { id: "c1".into(), tool: "view_frame".into(), input: json!({"time": 0}) }] },
        Turn {
            role: Role::User,
            parts: vec![Part::Result { id: "c1".into(), tool: "view_frame".into(), failed: false, content: vec![picture, Part::text("{\"time\": 0}")] }],
        },
    ]
}

#[test]
fn each_protocol_carries_pictures_tools_and_usage() {
    for protocol in [Protocol::AnthropicMessages, Protocol::ChatCompletions, Protocol::VouyGateway] {
        let script = json!({"key": "right", "turns": [{
            "expect_pictures": 1, "text": "The frame is dark.",
            "calls": [{"tool": "clip_trim", "input": {"clip": "a1"}}], "usage": {"input": 1200, "output": 30, "cached": 400},
        }]});
        let server = StandIn::start(script);
        let book = book(&format!("wire-{}", protocol.id()));
        book.store().set("ai:Stand-in", "right").unwrap();
        let mut link = connection(&server, protocol);
        link.sign_in = SignIn::Key { name: String::new() };
        let (turns, tools) = (turns_with_a_picture(), tools());
        let heard = std::cell::RefCell::new(String::new());
        let asked = Ask { system: "You edit films.", turns: &turns, tools: &tools, kept_from: 0, longest: None };
        let answer = ai::ask(&link, book.store(), &asked, &|words| {
            heard.borrow_mut().push_str(words);
            true
        })
        .unwrap_or_else(|e| panic!("{}: {e}", protocol.id()));
        assert_eq!(answer.stop, Stop::Tools, "{}", protocol.id());
        assert_eq!(answer.text(), "The frame is dark.");
        assert_eq!(*heard.borrow(), "The frame is dark.", "words arrive as they are said");
        let call = answer.parts.iter().find_map(|p| if let Part::Call { tool, input, .. } = p { Some((tool.clone(), input.clone())) } else { None });
        assert_eq!(call, Some(("clip.trim".to_owned(), json!({"clip": "a1"}))), "the real name of the tool comes back");
        assert_eq!(answer.usage, Usage { input: 1200, output: 30, cached_input: 400, requests: 1, ..Usage::default() }, "{}", protocol.id());
        let seen = &server.seen()[0];
        assert_eq!(seen.new_pictures, 1, "{}", protocol.id());
        assert_eq!(seen.tools, ["clip_trim"], "a name every service takes");
        match protocol {
            Protocol::AnthropicMessages => {
                assert_eq!(seen.header("x-api-key"), "right");
                let result = &seen.body["messages"][2]["content"][0];
                assert_eq!(result["type"], "tool_result");
                assert_eq!(result["content"][0]["type"], "image", "the picture is inside the result");
                assert_eq!(result["content"][0]["source"]["media_type"], "image/jpeg");
            }
            Protocol::ChatCompletions => {
                assert_eq!(seen.header("authorization"), "Bearer right");
                assert_eq!(seen.path, "/v1/chat/completions");
                let messages = seen.body["messages"].as_array().unwrap();
                assert_eq!(messages[3]["role"], "tool");
                assert_eq!(messages[4]["role"], "user", "the picture follows its result in a message of the user");
                assert_eq!(messages[4]["content"][1]["type"], "image_url");
            }
            _ => {
                assert_eq!(seen.header("ai-language-model-id"), "standin");
                assert_eq!(seen.path, "/v4/ai/language-model");
                let prompt = seen.body["prompt"].as_array().unwrap();
                assert_eq!(prompt[3]["content"][0]["type"], "tool-result");
                assert_eq!(prompt[4]["content"][1]["type"], "file");
                assert_eq!(seen.body["tools"][0]["inputSchema"]["type"], "object");
            }
        }
    }
}

#[test]
fn a_model_that_cannot_see_is_sent_no_picture() {
    for protocol in [Protocol::AnthropicMessages, Protocol::ChatCompletions, Protocol::VouyGateway] {
        let server = StandIn::start(json!({"turns": [{"text": "ok"}]}));
        let book = book(&format!("blind-{}", protocol.id()));
        let mut link = connection(&server, protocol);
        // Unknown counts as no.
        link.abilities.pictures = None;
        let turns = turns_with_a_picture();
        ai::ask(&link, book.store(), &Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest: None }, &|_| true).unwrap();
        let seen = &server.seen()[0];
        assert_eq!(seen.pictures, 0, "{}", protocol.id());
        assert!(seen.text().contains("cannot see pictures"), "{}", protocol.id());
    }
}

#[test]
fn a_busy_service_is_asked_again_and_a_broken_stream_is_told() {
    let server = StandIn::start(json!({"turns": [{"error": 529}, {"text": "Here I am."}, {"text": "This answer never ends well.", "break": true}, {"error": 500}, {"error": 500}, {"error": 500}, {"error": 500}]}));
    let book = book("faults");
    let link = connection(&server, Protocol::AnthropicMessages);
    let turns = [Turn::user("Hello")];
    let ask = Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest: None };
    let answer = ai::ask(&link, book.store(), &ask, &|_| true).unwrap();
    assert_eq!(answer.text(), "Here I am.");
    assert_eq!(server.seen().len(), 2, "one refusal, then the answer");
    let broken = ai::ask(&link, book.store(), &ask, &|_| true).unwrap_err().to_string();
    assert!(broken.contains("broke off"), "{broken}");
    assert_eq!(server.seen().len(), 3, "an answer that began is never asked for again");
    let down = ai::ask(&link, book.store(), &ask, &|_| true).unwrap_err().to_string();
    assert!(down.contains("problem on its side"), "{down}");
    assert_eq!(server.seen().len(), 7, "it gives up after a few tries");
}

#[test]
fn broken_arguments_come_back_marked_and_a_stop_ends_the_request() {
    let server = StandIn::start(json!({"turns": [{"calls": [{"tool": "clip_trim", "input": {}}], "broken_arguments": true}, {"text": "A long answer.", "slow_ms": 3000}]}));
    let book = book("broken");
    let link = connection(&server, Protocol::ChatCompletions);
    let (turns, tools) = ([Turn::user("Trim it")], tools());
    let ask = Ask { system: "", turns: &turns, tools: &tools, kept_from: 0, longest: None };
    let answer = ai::ask(&link, book.store(), &ask, &|_| true).unwrap();
    let Some(Part::Call { input, .. }) = answer.parts.first() else { panic!("{answer:?}") };
    assert!(input[ai::BROKEN].is_string(), "{input}");
    let started = std::time::Instant::now();
    let stopped = ai::ask(&link, book.store(), &ask, &|_| started.elapsed().as_millis() < 300);
    assert_eq!(stopped.unwrap_err().state, State::Stopped);
    assert!(started.elapsed().as_millis() < 2000, "a stop does not wait for the answer");
}

#[test]
fn a_link_file_becomes_a_connection_and_its_key_leaves_the_file() {
    let server = StandIn::start(json!({"key": "from-the-owner", "models": [{"id": "big", "pictures": true}], "turns": [{"text": "Hi", "usage": {"input": 8, "output": 1}}]}));
    let book = book("link-file");
    let link = json!({
        "name": "My gateway", "protocol": "vouy_gateway", "address": server.address(), "key": "from-the-owner", "model": "big",
        "prices": {"input": 2.0, "output": 10.0},
    });
    std::fs::write(book.link_file(), link.to_string()).unwrap();
    let entry = book.get("My gateway").unwrap();
    assert_eq!(entry.status(), "Not tried yet");
    assert!(!entry.reached(), "a link is not shown as connected before it was reached");
    assert!(entry.ready().unwrap_err().contains("Try the connection first"));
    assert_eq!(server.seen().len() + server.listed(), 0, "taking a link in contacts nobody");
    let file = std::fs::read_to_string(book.link_file()).unwrap();
    assert!(!file.contains("from-the-owner"), "the key does not stay in a plain file: {file}");
    assert_eq!(book.store().get("ai:My gateway").as_deref(), Some("from-the-owner"));
    assert_eq!(entry.connection.prices.input, Some(2.0));

    let tried = book.try_out("My gateway").unwrap();
    assert!(tried.reached(), "{:?}", tried.tried);
    assert_eq!(tried.status(), "Answers");
    assert_eq!(tried.connection.abilities.pictures, Some(true), "the service said that the model can see");
    let said = &tried.tried.as_ref().unwrap().said;
    assert!(said.contains("8 tokens in and 1 out"), "{said}");
    assert_eq!(server.seen().len(), 1, "one smallest request");
    assert!(server.seen()[0].body["maxOutputTokens"].as_u64().is_some_and(|n| n <= 256), "it cannot get long");
    assert!(tried.ready().is_ok(), "the stand-in is on this computer, so it needs no budget");

    // The same file again changes nothing, a changed file is a new connection that was not reached.
    assert!(book.get("My gateway").unwrap().reached());
    let mut changed: Value = serde_json::from_str(&file).unwrap();
    changed["model"] = "other".into();
    std::fs::write(book.link_file(), changed.to_string()).unwrap();
    assert!(!book.get("My gateway").unwrap().reached());
    std::fs::write(book.link_file(), "{not json").unwrap();
    assert!(book.problem().unwrap().contains("not valid JSON"));
}

#[test]
fn trying_tells_a_refused_key_from_no_answer() {
    let server = StandIn::start(json!({"key": "right", "models": [{"id": "one", "pictures": false}, {"id": "two", "pictures": true}], "turns": [{"text": "Hi"}]}));
    let book = book("try");
    let options = LinkOptions { name: Some("Mine".into()), key: Some("wrong".into()), ..LinkOptions::default() };
    let entry = book.link(server.address(), &options).unwrap();
    assert_eq!(entry.connection.protocol, Protocol::ChatCompletions, "an address alone is taken as chat completions");
    assert_eq!(book.try_out("Mine").unwrap().status(), "Key refused");
    assert!(!book.get("Mine").unwrap().reached());
    book.set_key("Mine", "right").unwrap();
    let listed = book.try_out("Mine").unwrap();
    assert_eq!(listed.status(), "Choose a model");
    assert!(listed.tried.unwrap().said.contains("one, two"));
    assert_eq!(server.seen().len(), 0, "no chat request without a model");
    let mut chosen = book.get("Mine").unwrap();
    chosen.connection.model = "two".into();
    book.save(chosen).unwrap();
    let works = book.try_out("Mine").unwrap();
    assert_eq!(works.status(), "Answers");
    assert_eq!(works.connection.abilities.pictures, Some(true));
    assert!(works.connection.local(), "a model on this computer");
    assert!(works.ready().is_ok(), "a local model needs no budget");
    assert_eq!(works.connection.prices, Prices::default(), "prices nobody gave stay unknown");
    assert_eq!(Usage { input: 5000, output: 100, ..Usage::default() }.cost_text(&works.connection.prices), "unknown");

    let address = server.address().to_owned();
    drop(server);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let gone = book.try_out("Mine").unwrap();
    assert_eq!(gone.status(), "Not running", "{:?} at {address}", gone.trouble);
    // It does not show as fine, and the next job finds out for itself whether the program was started again.
    assert!(gone.trouble.is_some() && gone.ready().is_ok());
}

#[test]
fn an_outside_service_gets_nothing_until_a_budget_is_set() {
    let book = book("budget");
    // Written by hand as if it had been reached, since no test may contact a service outside this computer.
    let saved = json!({"version": 1, "connections": [{
        "name": "Far", "protocol": "chat_completions", "address": "https://models.example.com/v1", "model": "m", "origin": "person",
        "tried": {"at": 1, "state": "answers", "said": "It answers."},
    }]});
    std::fs::write(book.link_file().with_file_name("connections.json"), saved.to_string()).unwrap();
    let far = book.get("Far").unwrap();
    assert!(far.reached() && !far.connection.local());
    assert!(far.ready().unwrap_err().contains("no budget yet"));
    let money = ai::Budget { tokens: None, money: Some(1.0) };
    assert!(book.set_limits("Far", Some(money), None, None).unwrap().ready().unwrap_err().contains("prices of Far are unknown"));
    let tokens = ai::Budget { tokens: Some(50_000), money: None };
    let set = book.set_limits("Far", Some(tokens), Some(12), None).unwrap();
    assert!(set.ready().is_ok() && set.reached(), "a budget does not undo what trying found");
    assert_eq!((set.steps(), set.minutes()), (12, ai::book::USUAL_MINUTES));
    let mut moved = set.clone();
    moved.connection.address = "https://other.example.com/v1".into();
    assert!(!book.save(moved).unwrap().reached(), "another address was not reached yet");
}

#[test]
fn cost_is_known_only_with_prices() {
    let usage = Usage { input: 1_000_000, output: 100_000, cached_input: 2_000_000, ..Usage::default() };
    let prices = Prices { input: Some(3.0), output: Some(15.0), cached_input: Some(0.3), ..Prices::default() };
    assert_eq!(usage.cost(&prices), Some(3.0 + 1.5 + 0.6));
    assert_eq!(usage.cost_text(&prices), "about 5.10 USD");
    assert_eq!(usage.cost(&Prices { input: Some(3.0), ..Prices::default() }), None, "half a price list is unknown");
    assert_eq!(ai::picture_tokens(1024, 576), 37 * 21);
}

#[test]
fn nothing_goes_unencrypted_to_another_computer() {
    let book = book("plain");
    let mut link = Connection::new("Far", Protocol::ChatCompletions, "http://models.example.com/v1");
    link.model = "m".into();
    let turns = [Turn::user("Hello")];
    let refused = ai::ask(&link, book.store(), &Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest: None }, &|_| true).unwrap_err().to_string();
    assert!(refused.contains("without encryption"), "{refused}");
    assert!(!link.local());
    assert!(book.link("models.example.com", &LinkOptions::default()).is_err(), "an address needs its scheme");
}

#[test]
fn a_program_or_a_variable_can_sign_in() {
    let server = StandIn::start(json!({"key": "printed", "turns": [{"text": "a"}, {"text": "b"}]}));
    let book = book("sign-in");
    let mut link = connection(&server, Protocol::ChatCompletions);
    link.sign_in = SignIn::Command { command: "sh".into(), args: vec!["-c".into(), "echo printed".into()] };
    let turns = [Turn::user("Hello")];
    let ask = Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest: None };
    assert_eq!(ai::ask(&link, book.store(), &ask, &|_| true).unwrap().text(), "a");
    link.sign_in = SignIn::Env { variable: "VV_AI_TEST_KEY_THAT_IS_NOT_SET".into() };
    let missing = ai::ask(&link, book.store(), &ask, &|_| true).unwrap_err().to_string();
    assert!(missing.contains("VV_AI_TEST_KEY_THAT_IS_NOT_SET"), "{missing}");
    link.sign_in = SignIn::Env { variable: "PATH".into() };
    assert_eq!(ai::ask(&link, book.store(), &ask, &|_| true).unwrap_err().state, State::KeyRefused);
}

#[test]
fn local_servers_say_what_their_models_can_do() {
    let server = StandIn::start(json!({"models": [{"id": "seer", "pictures": true, "context": 32000}], "turns": [{"text": "Hi"}, {"text": "Hi"}]}));
    let book = book("local");
    for (name, protocol) in [("Ollama here", Protocol::Ollama), ("LM Studio here", Protocol::LmStudio)] {
        let options = LinkOptions { name: Some(name.into()), protocol: Some(protocol), ..LinkOptions::default() };
        book.link(server.address(), &options).unwrap();
        let tried = book.try_out(name).unwrap();
        assert_eq!(tried.status(), "Answers", "{:?}", tried.tried);
        assert_eq!(tried.connection.model, "seer", "the only model is taken");
        assert_eq!(tried.connection.abilities.pictures, Some(true));
        assert_eq!(tried.connection.abilities.context, Some(32000), "{name}");
    }
    assert!(book.list().iter().any(|e| e.connection.name == "Anthropic" && e.status() == "Not tried yet"), "what comes with the app is listed, not connected");
}

#[test]
fn a_picture_carries_its_size_so_its_cost_is_known() {
    // The first bytes of a PNG of 640 by 360, and of a JPEG of 1920 by 1080 with a table before its frame header.
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend([0, 0, 2, 128, 0, 0, 1, 104, 8, 2, 0, 0, 0]);
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc4, 0, 5, 0, 0, 0, 0xff, 0xc0, 0, 17, 8];
    jpeg.extend([4, 56, 7, 128, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    assert_eq!(ai::picture_size(&png), Some((640, 360)));
    assert_eq!(ai::picture_size(&jpeg), Some((1920, 1080)));
    assert_eq!(ai::picture_size(b"not a picture"), None);
    let Part::Picture { width, height, mime, data } = Part::picture(&jpeg, "image/jpeg") else { panic!() };
    assert_eq!((width, height, mime.as_str()), (1920, 1080, "image/jpeg"));
    assert!(data.starts_with("/9j/"), "the bytes go as base64: {data}");
    // One token for each patch of 28 by 28, and never more than the most a service takes for one picture.
    assert_eq!(ai::picture_tokens(640, 360), 23 * 13);
    assert_eq!(ai::picture_tokens(1920, 1080), 69 * 39);
    assert_eq!(ai::picture_tokens(8000, 8000), 4784);
    let turn = Turn { role: Role::User, parts: vec![Part::picture(&jpeg, "image/jpeg"), Part::text("x".repeat(700))] };
    assert_eq!(turn.tokens(), 69 * 39 + 200, "pictures count in what a request is expected to need");
}

#[test]
fn only_this_computer_needs_no_budget() {
    for near in ["http://127.0.0.1:11434", "http://localhost:1234/v1", "http://[::1]:8080", "http://[::1]"] {
        assert!(Connection::new("Near", Protocol::ChatCompletions, near).local(), "{near}");
    }
    assert!(Connection::new("Ollama", Protocol::Ollama, "").local(), "the usual address of a server on this computer");
    // Another computer of the same network is not this computer: what goes there has left it.
    for far in ["http://192.168.1.20:11434", "http://10.0.0.5:8080/v1", "http://studio.local:1234", "http://0.0.0.0:1234", "https://models.example.com/v1"] {
        assert!(!Connection::new("Far", Protocol::ChatCompletions, far).local(), "{far}");
    }
    // Written by hand as if it had been reached. No test contacts another computer.
    let book = book("shelf");
    let saved = json!({"version": 1, "connections": [{
        "name": "Shelf", "protocol": "ollama", "address": "http://192.168.1.20:11434", "model": "m", "origin": "person",
        "tried": {"at": 1, "state": "answers", "said": "It answers."},
    }]});
    std::fs::write(book.link_file().with_file_name("connections.json"), saved.to_string()).unwrap();
    let shelf = book.get("Shelf").unwrap();
    assert!(shelf.reached());
    assert!(shelf.ready().unwrap_err().contains("outside this computer and has no budget yet"));
    let tokens = ai::Budget { tokens: Some(100_000), money: None };
    assert!(book.set_limits("Shelf", Some(tokens), None, None).unwrap().ready().is_ok(), "the person's yes is a budget");
}

#[test]
fn a_model_the_service_does_not_have_is_a_choice_to_make() {
    let server = StandIn::start(json!({"key": "right", "strict_models": true, "models": [{"id": "one"}, {"id": "two"}], "turns": [{"text": "Hi"}]}));
    let book = book("ghost");
    let options = LinkOptions { name: Some("Mine".into()), key: Some("right".into()), model: Some("ghost".into()), ..LinkOptions::default() };
    book.link(server.address(), &options).unwrap();
    let tried = book.try_out("Mine").unwrap();
    assert_eq!(tried.status(), "Model not found", "{:?}", tried.tried);
    let said = tried.tried.clone().unwrap().said;
    assert!(said.contains("no model called ghost") && said.contains("one, two"), "{said}");
    assert!(!tried.reached());
    assert_eq!(server.left(), 1, "the request for a model that is not there took no answer of the script");
    let mut chosen = book.get("Mine").unwrap();
    chosen.connection.model = "two".into();
    book.save(chosen).unwrap();
    assert_eq!(book.try_out("Mine").unwrap().status(), "Answers");
}

#[test]
fn an_answer_is_never_asked_longer_than_the_model_can_write() {
    for (protocol, field) in [(Protocol::AnthropicMessages, "max_tokens"), (Protocol::ChatCompletions, "max_tokens"), (Protocol::VouyGateway, "maxOutputTokens")] {
        let server = StandIn::start(json!({"key": "right", "turns": [{"text": "One."}, {"text": "Two."}, {"text": "Three."}]}));
        let book = book(&format!("longest-{}", protocol.id()));
        book.store().set("ai:Stand-in", "right").unwrap();
        let mut link = connection(&server, protocol);
        link.sign_in = SignIn::Key { name: String::new() };
        let turns = [Turn::user("Hello")];
        let ask = |longest| ai::ask(&link, book.store(), &Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest }, &|_| true).unwrap_or_else(|e| panic!("{}: {e}", protocol.id()));
        // The stand-in model writes 4000 tokens at most. The room a budget leaves can be larger than that.
        ask(Some(50_000));
        ask(Some(900));
        let seen = server.seen();
        assert_eq!(seen[0].body[field], 4000, "{}", protocol.id());
        assert_eq!(seen[1].body[field], 900, "{}", protocol.id());
        link.abilities.output = None;
        let ask = |longest| ai::ask(&link, book.store(), &Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest }, &|_| true).unwrap();
        ask(Some(12_000));
        assert_eq!(server.seen()[2].body[field], 12_000, "{}: what nobody knows is not guessed lower", protocol.id());
    }
}
