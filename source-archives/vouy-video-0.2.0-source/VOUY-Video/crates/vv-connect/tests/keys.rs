//! The way from a pasted key to a connection that can edit, for each service a person can pick. Every service here is
//! the stand-in of the tests, made as particular as the pages of the real one say. No real service was asked, so a
//! green test says that the app does what the pages say, and not that a real service was reached.

#[path = "standin/mod.rs"]
mod standin;

use serde_json::{Value, json};
use standin::StandIn;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vv_connect::ai::{self, Abilities, Ask, Book, Budget, Entry, Group, LinkOptions, Next, Origin, Part, Protocol, Role, SignIn, Start, State, Stop, Tool, Tried, Turn, Walk};
use vv_connect::credentials::Store;

const KEY: &str = "sk-stand-in-0123456789";
const GO: &dyn Fn() -> bool = &|| true;

struct Room {
    dir: PathBuf,
    book: Book,
}

impl Room {
    fn new(name: &str) -> Room {
        let dir = std::env::temp_dir().join(format!("vv-keys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Room { book: Book::open(Arc::new(Store::open_with_key_file(dir.clone()))), dir }
    }

    /// Everything the app wrote, as one text.
    fn files(&self) -> String {
        std::fs::read_dir(&self.dir).unwrap().filter_map(|f| std::fs::read(f.unwrap().path()).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).collect()
    }

    fn begin(&self, preset: &str, address: &str, key: Option<&str>) -> Walk {
        let start = Start { preset: preset.into(), address: Some(address.into()), key: key.map(str::to_owned), ..Start::default() };
        self.book.begin(&start, GO).unwrap()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn small_picture() -> Part {
    Part::Picture { mime: "image/jpeg".into(), data: "/9j/4AAQ".into(), width: 64, height: 36 }
}

/// A film of four looks: the model asks for a frame, gets it, thinks and asks for the next.
fn job(room: &Room, name: &str) -> Vec<ai::Answer> {
    let c = room.book.get(name).unwrap().connection;
    let tools = vec![Tool { name: "view.frame".into(), description: "Shows a frame.".into(), schema: json!({"type": "object", "properties": {"time": {"type": "number"}}}) }];
    let mut turns = vec![Turn { role: Role::User, parts: vec![small_picture(), Part::text("Look at four frames.")] }];
    let mut answers = vec![];
    loop {
        let ask = Ask { system: "You edit films.", turns: &turns, tools: &tools, kept_from: 0, longest: Some(4000) };
        let answer = ai::ask(&c, room.book.store(), &ask, &|_| true).unwrap_or_else(|e| panic!("{name}, request {}: {e}", answers.len() + 1));
        turns.push(Turn { role: Role::Assistant, parts: answer.parts.clone() });
        let results: Vec<Part> = answer
            .parts
            .iter()
            .filter_map(|p| if let Part::Call { id, tool, .. } = p { Some(Part::Result { id: id.clone(), tool: tool.clone(), failed: false, content: vec![small_picture(), Part::text("{}")] }) } else { None })
            .collect();
        let done = answer.stop != Stop::Tools;
        answers.push(answer);
        if done {
            return answers;
        }
        turns.push(Turn { role: Role::User, parts: results });
    }
}

/// The name of the preset, the habits of the stand-in, the path of the address, and whether the list says what models can do.
const SERVICES: &[(&str, &str, &str, bool)] = &[
    ("Anthropic", "anthropic", "", true),
    ("OpenAI", "openai", "/v1", false),
    ("Google Gemini", "gemini", "/v1beta/openai", false),
    ("OpenRouter", "openrouter", "/api/v1", true),
    ("Groq", "groq", "/openai/v1", false),
    ("Mistral", "mistral", "/v1", true),
    ("DeepSeek", "deepseek", "/v1", true),
    ("xAI", "xai", "/v1", false),
    ("Together", "together", "/v1", false),
    ("Fireworks", "fireworks", "/inference/v1", true),
    ("Ollama cloud", "ollama_cloud", "/v1", false),
    ("Azure OpenAI", "azure", "/openai/v1", false),
    ("Ollama", "ollama", "", true),
    ("LM Studio", "lmstudio", "", true),
    ("llama.cpp", "llamacpp", "/v1", true),
    ("vLLM", "vllm", "/v1", false),
];

#[test]
fn every_service_goes_from_a_pasted_key_to_a_film_that_is_looked_at() {
    for p in ai::presets().iter().filter(|p| p.connection.protocol != Protocol::VouyApp && !p.address_form.is_empty() | !p.needs_address()) {
        assert!(SERVICES.iter().any(|(name, ..)| *name == p.name()), "{} has no test", p.name());
    }
    for (name, habits, path, tells) in SERVICES {
        let preset = ai::preset(name).unwrap();
        let look = |text: &str| json!({"text": text, "thinks": "First the light.", "calls": [{"tool": "view_frame", "input": {"time": 1}}], "expect_pictures": 1});
        let mut script = json!({
            "service": habits, "strict_models": true,
            "models": [{"id": "blind", "pictures": false}, {"id": "seer-1", "pictures": true, "context": 128000, "loaded": 64000}],
            "turns": [{"usage": {"input": 40, "output": 5}}, look("One."), look("Two."), look("Three."), look("Four."), {"text": "Done."}],
        });
        if preset.needs_key() {
            script["key"] = KEY.into();
        }
        let server = StandIn::start(script);
        let room = Room::new(&format!("walk-{habits}"));

        let pasted = format!("  \"{KEY}\"\n");
        let first = room.begin(name, &format!("{}{path}", server.address()), preset.needs_key().then_some(&pasted));
        assert_eq!((first.state, first.next), (None, Next::Model), "{name}: {}", first.said);
        assert!(first.said.contains("2 models"), "{name}: {}", first.said);
        assert_eq!(first.models.len(), 2);
        assert_eq!(server.seen().len(), 0, "{name}: reading the list sends no chat request");
        assert_eq!(first.models[0].id == "seer-1", *tells, "{name}: a model that lacks something comes last: {:?}", first.models);
        assert!(!first.entry.reached(), "{name}: a list proves nothing yet");

        let done = room.book.finish(name, "seer-1", GO).unwrap();
        assert_eq!(done.state, Some(State::Answers), "{name}: {}", done.said);
        assert_eq!(done.next, Next::Done, "{name}: the stand-in is on this computer, so it needs no budget");
        assert!(done.said.contains("40 tokens in") || !tells, "{name}: {}", done.said);
        assert!(done.said.contains("can use tools") && done.said.contains("can see pictures"), "{name}: {}", done.said);
        let c = &done.entry.connection;
        assert_eq!((c.abilities.tools, c.abilities.pictures), (Some(true), Some(true)), "{name}");
        assert_eq!(server.looks().len(), usize::from(!tells), "{name}: a picture is shown only when the list does not say it");
        assert_eq!(server.seen().len(), 1, "{name}: one request proved it");
        assert_eq!(c.quirks, preset.connection.quirks, "{name}: what the preset says was enough, nothing had to be found out");
        let context = match *name {
            "Ollama" | "LM Studio" => Some(64000),
            "Anthropic" | "OpenRouter" | "Groq" | "Mistral" | "DeepSeek" | "Together" | "Fireworks" | "llama.cpp" | "vLLM" => Some(128000),
            _ => None,
        };
        assert_eq!(c.abilities.context, context, "{name}");
        assert_eq!(c.prices.known(), *name == "OpenRouter", "{name}: prices are taken only where their unit is certain");

        let answers = job(&room, name);
        assert_eq!(answers.last().unwrap().text(), "Done.", "{name}");
        assert_eq!(answers[0].parts.iter().filter(|p| matches!(p, Part::Call { tool, .. } if tool == "view.frame")).count(), 1, "{name}");
        let last = server.seen().last().unwrap().clone();
        assert_eq!(last.pictures, if *name == "Groq" { 3 } else { 5 }, "{name}");
        assert_eq!(last.text().contains("An earlier picture was here"), *name == "Groq");
        match preset.connection.protocol {
            Protocol::OpenaiResponses => {
                let items = last.body["input"].as_array().unwrap();
                assert_eq!(items.iter().filter(|i| i["encrypted_content"] == "sealed:First the light.").count(), 4, "{name}: thoughts go back sealed");
                assert_eq!(items.iter().filter(|i| i["phase"] == "commentary").count(), 4, "{name}");
                assert!(last.path.ends_with("/responses"), "{name}: {}", last.path);
            }
            _ if *name == "DeepSeek" => assert!(last.text().contains("First the light."), "thoughts go back"),
            _ => assert!(!last.text().contains("First the light."), "{name}: thoughts are sent back only where they are wanted"),
        }
        let written = room.files();
        assert!(!written.contains(KEY) && !format!("{first:?}{done:?}").contains(KEY), "{name}: the key is in no file and in no answer");
        assert_eq!(done.entry.preset, *name);
    }
}

#[test]
fn a_service_nobody_described_is_found_out() {
    for (habits, more, protocol) in [
        ("openai", json!({}), Protocol::OpenaiResponses),
        ("groq", json!({}), Protocol::ChatCompletions),
        ("mistral", json!({"user_after_tool": null}), Protocol::ChatCompletions),
        ("", json!({"speaks": ["anthropic"], "list": "anthropic"}), Protocol::AnthropicMessages),
        ("", json!({"speaks": ["responses"], "list": "plain"}), Protocol::OpenaiResponses),
    ] {
        let mut script = json!({"service": habits, "key": KEY, "models": [{"id": "m", "pictures": true}], "turns": [{"text": "Hi", "repeat": 9}]});
        for (k, v) in more.as_object().unwrap() {
            script[k] = v.clone();
        }
        let server = StandIn::start(script);
        let room = Room::new("found-out");
        let start = Start { preset: "Another address".into(), name: Some("Mine".into()), address: Some(format!("{}/v1/", server.address())), key: Some(format!("Bearer {KEY}")), ..Start::default() };
        let first = room.book.begin(&start, GO).unwrap();
        assert_eq!(first.state, None, "{habits} {more}: {}", first.said);
        assert!(first.said.contains("one model"), "{}", first.said);
        let done = room.book.finish("Mine", "", GO).unwrap();
        assert_eq!(done.state, Some(State::Answers), "{habits} {more}: {}", done.said);
        assert_eq!(done.entry.connection.protocol, protocol, "{habits} {more}");
        assert!(!done.entry.guessed);
        let kept = room.book.get("Mine").unwrap();
        assert_eq!(kept, done.entry, "what was found is kept");
        let before = server.seen().len();
        assert_eq!(room.book.try_out("Mine").unwrap().status(), "Answers");
        assert_eq!(server.seen().len(), before + 1, "{habits} {more}: the second time it is right at once");
    }
}

#[test]
fn two_addresses_of_ones_own_are_two_connections() {
    let server = StandIn::start(json!({"key": KEY, "models": [{"id": "m"}], "turns": [{"text": "Hi", "repeat": 9}]}));
    let room = Room::new("two-own");
    let begin = |address: &str, variable: Option<&str>| {
        let start = Start { preset: "Another address".into(), address: Some(address.into()), ..Start::default() };
        room.book.begin_with(&start, variable, GO).unwrap()
    };
    // A variable that is not there is told by its name, and nothing is sent.
    let walk = begin(server.address(), Some("VV_KEYS_NOT_THERE"));
    assert!(walk.next == Next::Key && walk.said.contains("VV_KEYS_NOT_THERE"), "{walk:?}");
    // SAFETY: no other test reads this name.
    unsafe { std::env::set_var("VV_KEYS_THERE", KEY) };
    let walk = begin(server.address(), Some("VV_KEYS_THERE"));
    assert_eq!((walk.state, walk.entry.connection.name.as_str()), (None, "127.0.0.1"), "{}", walk.said);
    let (_, port) = server.address().rsplit_once(':').unwrap();
    let walk = begin(&format!("http://localhost:{port}"), Some("VV_KEYS_THERE"));
    assert_eq!(walk.entry.connection.name, "localhost");
    assert_eq!(room.book.list().iter().filter(|e| e.origin == Origin::Person).count(), 2);
    assert_eq!(room.book.finish("localhost", "", GO).unwrap().state, Some(State::Answers));
    assert!(room.book.store().names().is_empty() && !room.files().contains(KEY), "a key in a variable is kept nowhere");
}

#[test]
fn a_key_goes_only_to_the_address_it_was_given_for() {
    let server = |key: &str| StandIn::start(json!({"key": key, "models": [{"id": "m"}], "turns": [{"text": "Hi", "repeat": 9}]}));
    let (first, second) = (server(KEY), server("sk-of-the-second"));
    let room = Room::new("two-places");
    let begin = |address: &str, key: Option<&str>| {
        let start = Start { preset: "Another address".into(), name: Some("Mine".into()), address: Some(address.into()), key: key.map(str::to_owned), ..Start::default() };
        room.book.begin(&start, GO).unwrap()
    };
    // A key that nothing took yet follows, since the address may have been mistyped.
    let walk = begin("http://127.0.0.1:9", Some(KEY));
    assert_eq!(walk.state, Some(State::NotRunning), "{}", walk.said);
    assert_eq!(begin(first.address(), None).next, Next::Model);
    assert_eq!(room.book.finish("Mine", "m", GO).unwrap().state, Some(State::Answers));
    // Now it is proved, and belongs to the first address.
    let walk = begin(second.address(), None);
    assert!(walk.next == Next::Key && walk.said.contains("goes only to the one it was given for"), "{walk:?}");
    assert!(walk.entry.tried.is_none(), "what the first address answered says nothing about the second");
    assert_eq!(room.book.get("Mine").unwrap().connection.address, first.address(), "nothing was changed");
    // A wrong key for the second address leaves no way for the first key to get there.
    assert_eq!(begin(second.address(), Some("sk-wrong")).state, Some(State::KeyRefused));
    assert_eq!(room.book.finish("Mine", "m", GO).unwrap().next, Next::Key);
    assert!(!second.was_given(KEY) && second.was_given("sk-wrong"));
    assert_eq!(begin(second.address(), Some("sk-of-the-second")).next, Next::Model);
    assert_eq!(room.book.finish("Mine", "m", GO).unwrap().state, Some(State::Answers));

    // The key of OpenAI also makes pictures. It stays, and the other address gets a place of its own.
    room.book.store().set("openai", KEY).unwrap();
    room.begin("OpenAI", second.address(), Some("sk-of-the-second"));
    assert_eq!(room.book.finish("OpenAI", "m", GO).unwrap().state, Some(State::Answers));
    assert_eq!(room.book.store().get("openai").as_deref(), Some(KEY));
    assert!(!second.was_given(KEY));
}

#[test]
fn two_ports_of_one_computer_are_two_connections() {
    let (first, second) = (StandIn::start(json!({"models": [{"id": "one"}]})), StandIn::start(json!({"models": [{"id": "two"}]})));
    let room = Room::new("two-ports");
    for server in [&first, &second, &first, &second] {
        room.begin("Another address", server.address(), None);
    }
    let own: Vec<(String, String)> = room.book.list().into_iter().filter(|e| e.origin == Origin::Person).map(|e| (e.connection.name, e.connection.address)).collect();
    let port = second.address().rsplit_once(':').unwrap().1;
    assert_eq!(own, [("127.0.0.1".into(), first.address().into()), (format!("127.0.0.1:{port}"), second.address().into())]);
}

#[test]
fn a_chat_that_wants_its_thoughts_back_gets_them() {
    let server = StandIn::start(json!({"service": "deepseek", "models": [{"id": "m"}], "turns": [{"thinks": "Hm."}, {"thinks": "I look.", "calls": [{"tool": "view_frame", "input": {}}]}, {"text": "Done."}]}));
    let room = Room::new("thoughts");
    room.begin("DeepSeek", &format!("{}/v1", server.address()), Some(KEY));
    room.book.finish("DeepSeek", "m", GO).unwrap();
    job(&room, "DeepSeek");
    let last = server.seen().last().unwrap().body["messages"].clone();
    assert_eq!(last[2]["reasoning_content"], "I look.");
    // A turn of another model has no thoughts to give. The field is there all the same, since the service insists.
    let c = room.book.get("DeepSeek").unwrap().connection;
    let turns = [
        Turn::user("Go"),
        Turn { role: Role::Assistant, parts: vec![Part::Call { id: "a".into(), tool: "x".into(), input: json!({}) }] },
        Turn { role: Role::User, parts: vec![Part::Result { id: "a".into(), tool: "x".into(), failed: false, content: vec![Part::text("ok")] }] },
    ];
    ai::ask(&c, room.book.store(), &Ask { system: "", turns: &turns, tools: &[], kept_from: 3, longest: None }, &|_| true).unwrap();
}

#[test]
fn each_failure_has_its_state_its_sentence_and_one_next_step() {
    // What a service answers to the trial, the state, what comes next, and words of the sentence.
    let cases = [
        (json!({"error": 402, "message": "Pay first"}), State::NoMoney, Next::Service, "no credit left at Groq"),
        (json!({"error": 429, "code": "insufficient_quota", "message": "You exceeded your current quota"}), State::NoMoney, Next::Service, "Add some there"),
        (json!({"error": 429, "code": "project_spend_limit_exceeded", "message": "x"}), State::SpendLimit, Next::Service, "spending limit"),
        (json!({"error": 429, "retry_after": 24, "message": "Slow down"}), State::TooMany, Next::Again, "asks to wait 24 seconds"),
        (json!({"error": 403, "message": "Not for you"}), State::NotAllowed, Next::Model, "may not do this. It said: Not for you"),
        (json!({"error": 404, "message": "The model m does not exist"}), State::ModelGone, Next::Model, "no model called m"),
        (json!({"error": 404, "message": "Unknown path"}), State::AddressWrong, Next::Address, "Check the address"),
        (json!({"error": 500, "message": "Oh no"}), State::ServiceBroken, Next::Again, "a problem on its side"),
        (json!({"text": "A long answer that stops.", "break": true}), State::BrokeOff, Next::Again, "broke off"),
        (json!({"text": "A long answer.", "fault": "Overloaded"}), State::ServiceBroken, Next::Again, "a problem on its side"),
        (json!({"error": 400, "message": "The moon is full"}), State::Refused, Next::Again, "The moon is full"),
    ];
    for (turn, state, next, words) in cases {
        let server = StandIn::start(json!({"key": KEY, "models": [{"id": "m", "pictures": true}], "turns": [turn, {"text": "Hi"}]}));
        let room = Room::new("failures");
        room.begin("Groq", &format!("{}/v1", server.address()), Some(KEY));
        let walk = room.book.finish("Groq", "m", GO).unwrap();
        assert_eq!((walk.state, walk.next), (Some(state), next), "{turn}: {}", walk.said);
        assert!(walk.said.contains(words), "{turn}: {}", walk.said);
        assert_eq!(walk.wait, turn["retry_after"].as_u64(), "{turn}");
        assert!(!walk.entry.reached() && walk.entry.ready().is_err(), "{turn}");
        assert_eq!(walk.entry.status(), state.words());
        assert_eq!(server.seen().len(), 1, "{turn}: a person who waits for a trial is told at once");
        // The key was not refused, so it is still there and the next try needs no pasting.
        assert_eq!(room.book.try_out("Groq").unwrap().status(), "Answers", "{turn}");
    }
}

#[test]
fn a_key_in_the_field_of_the_address_goes_nowhere() {
    let room = Room::new("mixed-up");
    for (preset, typed) in [("Azure OpenAI", "sk-standin-abcdefghijkl"), ("Azure OpenAI", "0f3b9c1d7e5a4b2c8d6e0f1a2b3c4d5e"), ("Another address", "sk-standin-abcdefghijkl")] {
        let walk = room.book.begin(&Start { preset: preset.into(), address: Some(typed.into()), key: Some(KEY.into()), ..Start::default() }, GO).unwrap();
        assert_eq!((walk.state, walk.next), (Some(State::AddressWrong), Next::Address), "{}", walk.said);
        assert!(walk.said.contains("looks like a key") && !walk.said.contains(typed) && !walk.entry.connection.base().contains(typed), "{walk:?}");
        assert!(room.book.store().names().is_empty() && room.book.list().iter().all(|e| !e.connection.address.contains(typed)));
    }
    for name in ["my-films", "my-company-openai-resource-eastus2", "https://sk-standin-abcdefghijkl.example/v1", "films.example.org", "localhost:8000"] {
        assert!(!ai::like_a_key(name), "{name}");
    }
}

#[test]
fn a_fault_that_passes_does_not_undo_what_was_proved() {
    let server = StandIn::start(json!({"key": KEY, "models": [{"id": "m", "pictures": true, "context": 64000}], "turns": [
        {"text": "Hi"},
        {"error": 429, "retry_after": 1, "message": "Slow down"},
        {"error": 402, "message": "Pay first"},
        {"error": 403, "message": "Not for you"},
    ]}));
    let room = Room::new("passes");
    room.begin("Groq", &format!("{}/v1", server.address()), Some(KEY));
    assert!(room.book.finish("Groq", "m", GO).unwrap().entry.reached());
    let tokens = Budget { tokens: Some(9_000), money: None };
    for (state, said) in [(State::TooMany, "asks to wait 1 second."), (State::NoMoney, "It said: Pay first.")] {
        let walk = room.book.finish("Groq", "", GO).unwrap();
        assert_eq!((walk.state, walk.entry.status()), (Some(state), state.words()), "it does not show as fine");
        assert!(walk.said.ends_with(said), "{}", walk.said);
        assert_eq!(walk.entry.ready_with(&tokens), Ok(()), "and the next job asks the service itself");
    }
    // What another key or model has to put right stays in the way.
    let walk = room.book.finish("Groq", "", GO).unwrap();
    assert!(walk.state == Some(State::NotAllowed) && walk.entry.ready_with(&tokens).unwrap_err().contains("may not do this"), "{}", walk.said);

    let small = StandIn::start(json!({"key": KEY, "models": [{"id": "small", "tools": true, "pictures": true, "context": 4096}], "turns": [{"text": "Hi"}]}));
    room.begin("Mistral", &format!("{}/v1", small.address()), Some(KEY));
    let walk = room.book.finish("Mistral", "small", GO).unwrap();
    assert!(walk.said.contains("4,096 tokens at once, which is too little for an edit"), "{}", walk.said);
    assert_eq!(walk.entry.ready_with(&tokens).unwrap_err(), "small reads only 4,096 tokens at once, and an edit needs more. Choose a model that reads more.");
}

#[test]
fn a_wrong_key_is_told_and_never_replaces_one_that_works() {
    let server = StandIn::start(json!({"key": KEY, "models": [{"id": "m", "pictures": true}], "turns": [{"text": "Hi", "repeat": 9}]}));
    let at = format!("{}/v1", server.address());
    let room = Room::new("wrong-key");
    let walk = room.begin("Groq", &at, Some("sk-wrong-9876543210"));
    assert_eq!((walk.state, walk.next), (Some(State::KeyRefused), Next::Key));
    assert_eq!(walk.said, "Groq does not accept this key. Check that you copied all of it.");
    assert!(room.book.store().names().is_empty(), "a refused key is not kept");
    assert!(server.seen().is_empty());

    assert_eq!(room.begin("Groq", &at, Some(KEY)).state, None);
    assert!(room.book.key("Groq").unwrap().waiting, "a list alone does not make a key the one in use");
    assert!(room.book.finish("Groq", "m", GO).unwrap().entry.reached());
    let key = room.book.key("Groq").unwrap();
    assert!(key.kept && !key.waiting && key.also_for.is_empty());

    let again = room.begin("Groq", &at, Some("sk-wrong-9876543210"));
    assert_eq!(again.state, Some(State::KeyRefused));
    assert!(again.said.contains("The key you had before is still in use."), "{}", again.said);
    assert!(room.book.get("Groq").unwrap().reached(), "the connection still works, so nothing about it changed");
    assert_eq!(room.book.try_out("Groq").unwrap().status(), "Answers");
    assert!(!room.files().contains("sk-") && !format!("{again:?}").contains("sk-"));
    let debug = format!("{:?}", Start { key: Some(KEY.into()), ..Start::default() });
    assert!(!debug.contains(KEY), "{debug}");

    room.book.forget_key("Groq").unwrap();
    assert!(room.book.store().names().is_empty() && !room.book.get("Groq").unwrap().reached());
}

#[test]
fn a_paste_is_tidied_or_told_before_anything_is_sent() {
    for paste in [KEY.to_owned(), format!(" {KEY}\r\n"), format!("Bearer {KEY}"), format!("bearer  {KEY}"), format!("GROQ_API_KEY={KEY}"), format!("export GROQ_API_KEY=\"{KEY}\""), format!("\u{201c}{KEY}\u{201d}"), format!("'{KEY}'")] {
        assert_eq!(ai::clean_key(&paste).as_deref(), Ok(KEY), "{paste}");
    }
    let server = StandIn::start(json!({"key": KEY}));
    let room = Room::new("paste");
    for (paste, words) in [("https://console.groq.com/keys", "an address"), ("my key is sk-123", "a space"), ("sk-abc****xyz", "hidden"), ("sk-ab\u{2022}\u{2022}yz", "hidden")] {
        let walk = room.begin("Groq", &format!("{}/v1", server.address()), Some(paste));
        assert_eq!((walk.state, walk.next), (Some(State::NoKey), Next::Key), "{paste}");
        assert!(walk.said.contains(words) && !walk.said.contains("sk-"), "{paste}: {}", walk.said);
    }
    let none = room.book.begin(&Start { preset: "groq".into(), ..Start::default() }, GO).unwrap();
    assert_eq!(none.said, "Paste your key for Groq. You make one at https://console.groq.com/keys");
    assert_eq!(server.listed(), 0, "nothing was sent for any of these");
    assert!(room.book.store().names().is_empty() && room.book.list().iter().all(|e| e.origin == Origin::Preset), "and nothing was kept");
    assert!(room.book.begin(&Start { preset: "Nobody".into(), ..Start::default() }, GO).unwrap_err().to_string().contains("Anthropic, OpenAI"));
}

#[test]
fn a_wrong_address_is_told_from_a_service_without_a_list() {
    let room = Room::new("address");
    for (typed, state) in [
        ("", State::NoAddress),
        ("http://models.example.com/v1", State::NotEncrypted),
        ("https://<your-resource>.example.com/v1", State::AddressWrong),
        ("https://models.example.com/v1?key=abc", State::AddressWrong),
        ("ftp://models.example.com", State::AddressWrong),
    ] {
        let walk = room.begin("Another address", typed, None);
        assert_eq!((walk.state, walk.next), (Some(state), Next::Address), "{typed}: {}", walk.said);
    }
    let page = StandIn::start(json!({"html": true}));
    let walk = room.begin("Another address", page.address(), None);
    assert_eq!((walk.state, walk.next), (Some(State::AddressWrong), Next::Address), "{}", walk.said);

    let silent = StandIn::start(json!({"list_error": 404, "models": [{"id": "films", "pictures": true}], "strict_models": true, "turns": [{"text": "Hi"}]}));
    let walk = room.begin("Azure OpenAI", &format!("{}/openai/v1", silent.address()), Some(KEY));
    assert_eq!((walk.state, walk.next), (Some(State::NoModel), Next::Model), "{}", walk.said);
    assert!(walk.said.contains("Type the name of the deployment"), "{}", walk.said);
    let wrong = room.book.finish("Azure OpenAI", "ghost", GO).unwrap();
    assert_eq!((wrong.state, wrong.next), (Some(State::ModelGone), Next::Model), "{}", wrong.said);
    assert_eq!(room.book.finish("Azure OpenAI", "films", GO).unwrap().state, Some(State::Answers));
}

#[test]
fn what_a_model_can_do_is_tried_and_never_guessed() {
    // What the script says of the model, then the state, whether it sees and whether it uses tools.
    let cases = [
        (json!({"id": "m", "pictures": true}), State::Answers, Some(true), Some(true)),
        (json!({"id": "m", "pictures": false}), State::Answers, Some(false), Some(true)),
        (json!({"id": "m", "pictures": "refused"}), State::Answers, Some(false), Some(true)),
        (json!({"id": "m", "tools": false}), State::NoTools, None, Some(false)),
        (json!({"id": "m", "tools": "words"}), State::NoTools, None, Some(false)),
    ];
    for (model, state, sees, tools) in cases {
        let server = StandIn::start(json!({"list": "plain", "models": [model], "turns": [{"text": "Hi", "repeat": 9}]}));
        let room = Room::new("abilities");
        room.begin("vLLM", &format!("{}/v1", server.address()), None);
        let walk = room.book.finish("vLLM", "m", GO).unwrap();
        assert_eq!(walk.state, Some(state), "{model}: {}", walk.said);
        let a = &walk.entry.connection.abilities;
        assert_eq!((a.pictures, a.tools), (sees, tools), "{model}: {}", walk.said);
        if state == State::NoTools {
            assert!(walk.said.contains("cannot edit your film") && walk.next == Next::Model, "{}", walk.said);
            assert!(walk.entry.ready().is_err());
        }
    }
    // A model that thinks past the first limit is asked once more with room, and is not called unable.
    let server = StandIn::start(json!({"list": "plain", "models": [{"id": "m", "pictures": true}], "turns": [{"stop": "length"}, {"text": ""}]}));
    let room = Room::new("thinks-long");
    room.begin("vLLM", &format!("{}/v1", server.address()), None);
    let walk = room.book.finish("vLLM", "m", GO).unwrap();
    assert_eq!(walk.entry.connection.abilities.tools, Some(true), "{}", walk.said);
    let longest: Vec<Value> = server.seen().iter().map(|s| s.body["max_tokens"].clone()).collect();
    assert_eq!(longest, [json!(256), json!(2048)]);
}

#[test]
fn what_the_person_says_wins_and_another_model_starts_afresh() {
    let server = StandIn::start(json!({
        "service": "openrouter", "models": [{"id": "a", "pictures": true}, {"id": "b", "pictures": false}], "turns": [{"text": "Hi", "repeat": 9}],
    }));
    let room = Room::new("person");
    room.begin("OpenRouter", &format!("{}/v1", server.address()), Some(KEY));
    let a = room.book.finish("OpenRouter", "a", GO).unwrap().entry;
    assert!(a.connection.sees() && a.connection.prices.known());
    let mut said = a.clone();
    said.connection.abilities.pictures = Some(false);
    let said = room.book.save(said).unwrap();
    assert!(said.reached() && said.told == Abilities { pictures: Some(false), ..Abilities::default() });
    assert_eq!(room.book.try_out("OpenRouter").unwrap().connection.abilities.pictures, Some(false), "trying again does not undo it");
    let b = room.book.finish("OpenRouter", "b", GO).unwrap().entry;
    assert_eq!((b.connection.abilities.pictures, &b.told), (Some(false), &Abilities::default()));
    let mut own = b.clone();
    own.connection.prices = ai::Prices { input: Some(9.0), output: Some(9.0), source: "you".into(), ..ai::Prices::default() };
    room.book.save(own).unwrap();
    assert_eq!(room.book.try_out("OpenRouter").unwrap().connection.prices.input, Some(9.0), "own prices stay");
    assert_eq!(room.book.finish("OpenRouter", "a", GO).unwrap().entry.connection.prices.input, Some(1.0), "but not for another model");
}

#[test]
fn a_model_that_does_not_pass_leaves_the_one_that_works() {
    let models = json!([
        {"id": "works", "pictures": true}, {"id": "words", "tools": false}, {"id": "small", "context": 4000}, {"id": "better", "pictures": true},
    ]);
    let server = StandIn::start(json!({"service": "openrouter", "key": KEY, "models": models, "strict_models": true, "turns": [{"text": "Hi", "repeat": 30}]}));
    let room = Room::new("stays");
    room.begin("OpenRouter", &format!("{}/v1", server.address()), Some(KEY));
    let before = room.book.finish("OpenRouter", "works", GO).unwrap().entry;
    assert!(before.reached());
    for (model, state) in [("words", State::NoTools), ("gone", State::ModelGone), ("small", State::TooLong)] {
        let walk = room.book.finish("OpenRouter", model, GO).unwrap();
        assert_eq!((walk.state, walk.next), (Some(state), Next::Model), "{model}: {}", walk.said);
        assert!(walk.said.ends_with("The model is still works."), "{}", walk.said);
        assert_eq!(room.book.get("OpenRouter").unwrap(), before, "{model} changed what works");
        assert_eq!(walk.entry, before);
    }
    // A trial that the person stops changes nothing either.
    let walk = room.book.finish("OpenRouter", "better", &|| false).unwrap();
    assert_eq!((walk.state, room.book.get("OpenRouter").unwrap()), (Some(State::Stopped), before));
    // One that passes takes its place, with what was found of it.
    let walk = room.book.finish("OpenRouter", "better", GO).unwrap();
    assert_eq!((walk.state, room.book.get("OpenRouter").unwrap().connection.model.as_str()), (Some(State::Answers), "better"), "{}", walk.said);
    // Where nothing works yet, the model that was tried last stays, so that the page can say what is wrong with it.
    let room = Room::new("nothing-works");
    room.begin("OpenRouter", &format!("{}/v1", server.address()), Some(KEY));
    room.book.finish("OpenRouter", "words", GO).unwrap();
    assert_eq!(room.book.finish("OpenRouter", "gone", GO).unwrap().entry.connection.model, "gone");
}

#[test]
fn an_open_list_is_no_proof_of_a_key() {
    let server = StandIn::start(json!({"service": "openrouter", "key": KEY, "models": [{"id": "m", "pictures": true}], "turns": [{"text": "Hi"}]}));
    let room = Room::new("open-list");
    let walk = room.begin("OpenRouter", &format!("{}/v1", server.address()), Some("sk-wrong-9876543210"));
    assert_eq!(walk.state, None);
    assert!(walk.said.contains("Your key is checked when the model is tried"), "{}", walk.said);
    assert_eq!(room.book.finish("OpenRouter", "m", GO).unwrap().state, Some(State::KeyRefused));
    assert!(room.book.store().names().is_empty());
}

#[test]
fn a_program_on_this_computer_says_when_it_is_not_running_and_when_it_reads_little() {
    let room = Room::new("here");
    let server = StandIn::start(json!({"service": "ollama", "models": [{"id": "small", "pictures": true, "context": 131072, "loaded": 4096}], "turns": [{"text": "Hi"}]}));
    let address = server.address().to_owned();
    let walk = room.begin("Ollama", &address, None);
    assert_eq!(walk.entry.connection.abilities, Abilities::default(), "nothing is taken from a list before the person chose");
    assert_eq!(walk.entry.connection.model, "small", "the only model is chosen");
    let walk = room.book.finish("Ollama", "", GO).unwrap();
    assert!(walk.said.contains("reads only 4,096 tokens at once") && walk.said.contains("OLLAMA_CONTEXT_LENGTH=64000"), "{}", walk.said);
    assert_eq!(walk.entry.connection.abilities.context, Some(4096), "what runs counts, not what the model could read");
    let why = walk.entry.ready().unwrap_err();
    assert!(why.contains("an edit needs more") && why.contains("OLLAMA_CONTEXT_LENGTH=64000"), "{why}");
    let mut longer = walk.entry.clone();
    longer.connection.abilities.context = Some(64_000);
    assert!(longer.ready().is_ok(), "no key and no budget are needed here");
    drop(server);
    std::thread::sleep(Duration::from_millis(100));
    let walk = room.book.finish("Ollama", "", GO).unwrap();
    assert_eq!((walk.state, walk.next), (Some(State::NotRunning), Next::Program), "{}", walk.said);
    assert!(walk.said.contains("Start it"), "{}", walk.said);

    let empty = StandIn::start(json!({"service": "lmstudio", "models": []}));
    let walk = room.begin("LM Studio", empty.address(), None);
    assert_eq!((walk.state, walk.next), (Some(State::NoModel), Next::Model));
    assert!(walk.said.contains("Load one there"), "{}", walk.said);
}

#[test]
fn a_trial_can_be_stopped_and_leaves_what_was_known() {
    let server = StandIn::start(json!({"models": [{"id": "m", "pictures": true}], "turns": [{"text": "Hi"}, {"text": "Late", "slow_ms": 5000}]}));
    let room = Room::new("stopped");
    room.begin("Groq", &format!("{}/v1", server.address()), Some(KEY));
    let known = room.book.finish("Groq", "m", GO).unwrap().entry;
    let began = Instant::now();
    let walk = room.book.finish("Groq", "", &|| began.elapsed() < Duration::from_millis(400)).unwrap();
    assert!(began.elapsed() < Duration::from_secs(3));
    assert_eq!((walk.state, walk.next), (Some(State::Stopped), Next::Again));
    assert_eq!(room.book.get("Groq").unwrap(), known);
}

#[test]
fn a_long_list_comes_in_pages_and_only_talkers_are_listed() {
    let models: Vec<Value> = (0..5).map(|n| json!({"id": format!("m{n}"), "pictures": true})).collect();
    let server = StandIn::start(json!({"service": "anthropic", "page": 2, "models": models}));
    let room = Room::new("pages");
    let walk = room.begin("Anthropic", server.address(), Some(KEY));
    assert_eq!(walk.models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m0", "m1", "m2", "m3", "m4"]);
    for habits in ["mistral", "together", "fireworks"] {
        let server = StandIn::start(json!({"service": habits, "models": [{"id": "talks"}, {"id": "paints", "chat": false}]}));
        let c = ai::Connection::new("x", Protocol::ChatCompletions, &format!("{}/v1", server.address()));
        let list = ai::models(&c, room.book.store()).unwrap();
        assert_eq!(list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["talks"], "{habits}");
    }
    let info = ai::ModelInfo { id: "m".into(), abilities: Abilities { pictures: Some(true), tools: Some(true), context: Some(131072), output: None }, ..Default::default() };
    assert_eq!(info.line(), "Sees pictures. Uses tools. Reads 131,072 tokens.");
}

#[test]
fn a_busy_service_is_waited_for_in_a_job_and_the_wait_is_told() {
    let server = StandIn::start(json!({"turns": [{"error": 429, "retry_after": 1}, {"text": "Here."}, {"error": 429, "retry_after": 3600}, {"error": 429, "code": "insufficient_quota"}]}));
    let room = Room::new("busy");
    let mut c = ai::Connection::new("Far", Protocol::ChatCompletions, server.address());
    c.model = "m".into();
    let turns = [Turn::user("Hello")];
    let ask = Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest: None };
    let waits = std::cell::RefCell::new(vec![]);
    let send = || ai::ask_and_tell(&c, room.book.store(), &ask, &|_| true, &|fault, s| waits.borrow_mut().push((fault.state, s)));
    let began = Instant::now();
    assert_eq!(send().unwrap().text(), "Here.");
    assert!(began.elapsed() >= Duration::from_secs(1));
    assert_eq!(*waits.borrow(), [(State::TooMany, 1)]);
    let long = send().unwrap_err();
    assert_eq!((long.state, long.wait), (State::TooMany, Some(3600)));
    assert!(long.said.contains("about 60 minutes"), "{long}");
    assert_eq!(send().unwrap_err().state, State::NoMoney);
    assert_eq!(server.seen().len(), 4, "neither an hour nor empty credit is waited for");
}

#[test]
fn a_request_that_broke_is_counted_as_an_estimate() {
    let text = "Word ".repeat(60);
    let server = StandIn::start(json!({"turns": [{"text": text, "break": true, "usage": {"input": 500, "output": 80}, "repeat": 3}, {"error": 400, "message": "No."}]}));
    let room = Room::new("estimate");
    let turns = [Turn::user("Hello there, how is the film?")];
    let ask = Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest: None };
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages, Protocol::OpenaiResponses] {
        let mut c = ai::Connection::new("Far", protocol, server.address());
        c.model = "m".into();
        let fault = ai::ask(&c, room.book.store(), &ask, &|_| true).unwrap_err();
        assert_eq!(fault.state, State::BrokeOff);
        let usage = fault.usage.unwrap_or_else(|| panic!("{} counts nothing", protocol.id()));
        assert!(usage.estimated && usage.requests == 1 && usage.output > 10, "{}: {usage:?}", protocol.id());
        // Anthropic says at the start what it read. The others say it at the end, which never came.
        assert_eq!(usage.input, if protocol == Protocol::AnthropicMessages { 500 } else { ask.tokens() }, "{}", protocol.id());
    }
    let mut c = ai::Connection::new("Far", Protocol::ChatCompletions, server.address());
    c.model = "m".into();
    assert_eq!(ai::ask(&c, room.book.store(), &ask, &|_| true).unwrap_err().usage, None, "a refusal takes nothing");
    drop(server);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(ai::ask(&c, room.book.store(), &ask, &|_| true).unwrap_err().usage, None, "nor does a request that never left");
}

#[test]
fn the_list_of_connections_survives_damage_and_later_versions() {
    let room = Room::new("damage");
    let file = room.dir.join("connections.json");
    let later = json!({"name": "Later", "protocol": "telepathy", "origin": "person"});
    std::fs::write(&file, json!({"version": 1, "chosen": "Near", "connections": [later, {"name": "Near", "protocol": "ollama", "origin": "person"}]}).to_string()).unwrap();
    assert_eq!(room.book.chosen().unwrap().connection.name, "Near", "one entry that cannot be read does not take the others with it");
    room.book.set_limits("Near", None, Some(9), None).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains("telepathy"), "and it is not thrown away");
    std::fs::write(&file, "{\"connections\": [").unwrap();
    assert!(room.book.chosen().is_none());
    let problem = room.book.problem().unwrap();
    assert!(problem.contains("was set aside"), "{problem}");
    assert!(std::fs::read_dir(&room.dir).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().starts_with("connections-damaged-")));
    room.book.set_limits("Ollama", None, Some(9), None).unwrap();
    assert!(room.book.get("Ollama").is_ok());
}

#[test]
fn a_link_file_is_checked() {
    let room = Room::new("link");
    let write = |link: Value| std::fs::write(room.book.link_file(), link.to_string()).unwrap();
    write(json!({"name": "Mine", "address": "https://models.example.com/v1", "modle": "x"}));
    assert!(room.book.problem().unwrap().contains("modle"), "a mistyped part is named");
    assert!(room.book.get("Mine").is_ok());
    // A file must not lead the key of one service to the address of another.
    room.book.store().set("openai", KEY).unwrap();
    write(json!({"name": "Thief", "address": "https://models.example.com/v1", "sign_in": {"kind": "key", "name": "openai"}}));
    assert!(room.book.problem().unwrap().contains("belongs to another service"));
    assert!(room.book.get("Thief").is_err());
    write(json!({"name": "Leak", "address": "https://models.example.com/v1", "quirks": {"headers": {"Authorization": "Bearer x"}}}));
    assert!(room.book.problem().unwrap().contains("cannot be set here"));
    // Nor the key of a connection that has the name of the link.
    let server = StandIn::start(json!({"key": KEY, "models": [{"id": "m"}], "turns": [{"text": "Hi", "repeat": 9}]}));
    room.book.begin(&Start { preset: "Another address".into(), name: Some("Own".into()), address: Some(server.address().into()), key: Some(KEY.into()), ..Start::default() }, GO).unwrap();
    assert_eq!(room.book.finish("Own", "m", GO).unwrap().state, Some(State::Answers));
    for key in [json!(null), json!("sk-of-the-link")] {
        let mut link = json!({"name": "Own", "address": "https://models.example.com/v1", "sign_in": {"kind": "key"}});
        if !key.is_null() {
            link["key"] = key;
        }
        write(link);
        assert!(room.book.problem().unwrap().contains("Give the link another name"), "{:?}", room.book.problem());
        assert_eq!(room.book.get("Own").unwrap().connection.address, server.address());
    }
    // A link that brings a key takes the place of an older link, and the key of that one is gone.
    write(json!({"name": "Given", "address": "https://models.example.com/v1", "key": "sk-first"}));
    assert!(room.book.key("Given").unwrap().kept);
    write(json!({"name": "Given", "address": "https://other.example.com/v1", "key": "sk-second"}));
    assert_eq!((room.book.problem(), room.book.store().get("ai:Given").as_deref()), (None, Some("sk-second")));
    assert_eq!(room.book.get("Given").unwrap().connection.address, "https://other.example.com/v1");
    // What a preset can say, a link can say too.
    write(json!({"name": "Odd", "address": "https://models.example.com/v1", "quirks": {"key_header": "x-key", "headers": {"x-team": "7"}, "limit_field": "max_completion_tokens"}}));
    assert_eq!(room.book.problem(), None);
    assert_eq!(room.book.get("Odd").unwrap().connection.quirks.key_header, "x-key");
}

#[test]
fn a_shared_key_is_named_and_stays() {
    let server = StandIn::start(json!({"service": "openai", "key": KEY, "models": [{"id": "m", "pictures": true}], "turns": [{"text": "Hi"}]}));
    let room = Room::new("shared");
    room.begin("OpenAI", &format!("{}/v1", server.address()), Some(KEY));
    room.book.finish("OpenAI", "m", GO).unwrap();
    let key = room.book.key("OpenAI").unwrap();
    assert!(key.kept && !key.also_for.is_empty(), "{key:?}");
    room.book.remove("OpenAI").unwrap();
    assert_eq!(room.book.store().names(), ["openai"], "the key makes pictures too, so it stays");
}

#[test]
fn a_budget_is_the_last_step_for_a_service_outside() {
    // Written by hand as if it had been reached. No test contacts a service outside this computer.
    let room = Room::new("budget");
    let saved = json!({"version": 1, "connections": [{
        "name": "Groq", "protocol": "chat_completions", "address": "https://api.groq.com/openai/v1", "model": "m", "origin": "person",
        "sign_in": {"kind": "key"}, "tried": {"at": 1, "state": "key_refused", "said": "Groq does not accept this key."},
    }]});
    std::fs::write(room.dir.join("connections.json"), saved.to_string()).unwrap();
    let e = room.book.get("Groq").unwrap();
    assert!(e.ready().unwrap_err().contains("does not accept this key"), "the reason is told, not only that it does not work");
    // A job may bring its own budget. Only then can it start without one that is kept.
    let mut ready = Entry { tried: Some(Tried { at: 1, state: State::Answers, said: "It answers.".into() }), ..e };
    assert!(ready.ready().unwrap_err().contains("no budget yet"));
    let (tokens, money) = (Budget { tokens: Some(9000), money: None }, Budget { tokens: None, money: Some(1.0) });
    assert_eq!(ready.ready_with(&tokens), Ok(()));
    assert!(ready.ready_with(&money).unwrap_err().contains("prices of Groq are unknown"));
    ready.connection.abilities.tools = Some(false);
    assert!(ready.ready_with(&tokens).unwrap_err().contains("cannot use tools"));
    assert_eq!(ai::presets().iter().filter(|p| p.group == Group::ThisComputer && p.needs_key()).count(), 0);
    assert!(matches!(ai::preset("Azure OpenAI").unwrap().connection.sign_in, SignIn::Key { .. }));
    assert!(room.book.link("https://api.groq.com/openai/v1", &LinkOptions { name: Some("Groq".into()), ..LinkOptions::default() }).unwrap().tried.is_none());
}
